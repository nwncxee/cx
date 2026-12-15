using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Numerics;
using CX.Engine;
using CX.Graphics;
using CX.Graphics.Rhi;

namespace CX.Alloy;

/// <summary>The weather's surface terms on Vulkan: the decisions GL's ticks make (when to filter, latch, integrate and
/// re-bake) and the terms each compute or filter stage reads, written into the open capture. The images and the
/// recording are the renderer's (<c>AlloyRenderer.VkWxSurface</c>); what they hold is said back here, so the lit
/// stage's gates read one answer on either backend.</summary>
internal static unsafe partial class Weather
{
    /// <summary>What the Vulkan maps hold, replaced whole with the device.</summary>
    private sealed class WeatherVkState
    {
        public bool EsmValid, ShelValid, NoiseDone, MapFailed, MapWetted;
        /// <summary>The wetness map's side as made; 0 = none.</summary>
        public int MapSize;
        /// <summary>World-space border padding in metres on each side of the playable area (origin is (-MapPad, -MapPad)).</summary>
        public float MapPad;
        /// <summary>The cover bake the filtered copy holds, and the edge knob it was filtered at.</summary>
        public int FilteredBake = -1;
        public float FilteredSoft = float.NaN, FilteredRange = float.NaN;
        public float SnowSoftZ, SnowBaseLift, SnowSlopeLift;
        /// <summary>The whole print field owes an upload: a new image holds nothing.</summary>
        public bool TrackAll = true;
        /// <summary>The rain crowns' gates as last logged (<see cref="CrownGateSay"/>); -1 = none yet.</summary>
        public int CrownGate = -1;
    }

    private static WeatherVkState _vks = new();

    /// <summary>The filtered cover map holds this cover bake, on whichever backend draws.</summary>
    private static bool EsmOk => _vks.EsmValid;

    /// <summary>The shelter cache holds this cover bake.</summary>
    private static bool ShelOk => _vks.ShelValid;

    /// <summary>The wetness map exists at its fit.</summary>
    private static bool MapHeld => _vks.MapSize > 0;

    /// <summary>A new device: its maps hold nothing, and the wetness map latches again.</summary>
    internal static void VkReset() { _vks = new WeatherVkState(); _mapClear = true; }

    /// <summary>The moment pair moved back to device memory and holds nothing: the compare falls back until it filters again.</summary>
    internal static void CoverLostVk() { _vks.EsmValid = false; _vks.FilteredBake = -1; }

    /// <summary>The wetness map moved back and holds nothing: it clears, and the next cover bake scatters into it again.</summary>
    internal static void MapLostVk() { _mapClear = true; _vks.FilteredBake = -1; }

    /// <summary>The shelter cache moved back and holds nothing: it bakes again.</summary>
    internal static void ShelterLostVk() => _vks.ShelValid = false;

    /// <summary>The noise tile moved back and holds nothing: it is owed again.</summary>
    internal static void NoiseLostVk() => _vks.NoiseDone = false;

    /// <summary>Which maps are owed once <paramref name="follow"/> runs over maps held whole, after <paramref name="baseline"/>
    /// latched them; what the Vulkan maps hold comes back as it was.</summary>
    internal static (bool Cover, bool Map, bool Shelter, bool Noise) LostForCheck(Action baseline, Action follow)
    {
        WeatherVkState keep = _vks;
        bool clear = _mapClear;
        try
        {
            _vks = new WeatherVkState();
            baseline();
            _vks = new WeatherVkState { EsmValid = true, ShelValid = true, NoiseDone = true, FilteredBake = 0 };
            _mapClear = false;
            follow();
            return (!_vks.EsmValid && _vks.FilteredBake < 0, _mapClear && _vks.FilteredBake < 0, !_vks.ShelValid, !_vks.NoiseDone);
        }
        finally { _vks = keep; _mapClear = clear; }
    }

    /// <summary>The surface terms are wanted this frame on Vulkan: active outdoors, and in interior-flagged areas
    /// whenever scripted weather, residual wetness/snow, a pending wetness-map clear, or weather debug viz is active.</summary>
    internal static bool SurfacesVk => !_off && Enabled.V
        && (!FrameInputs.Interior || (CurrentKind != Kind.None && Density > 0f)
            || _wet > 0f || _snow > 0f || _puddle > 0f || _vks.MapWetted || Viz.V != 0);

    /// <summary>Footprints can upload this frame on Vulkan, outdoors or indoors (terrain snow, sand, dirt, mud, or CxFootprints).</summary>
    internal static bool TracksActiveVk => !_off && Enabled.V && Tracks.V;

    /// <summary>The cover bake to filter, or -1 when the held copy is current: a new bake, or the edge knob moved.
    /// <paramref name="size"/> is the map's side and <paramref name="layer"/> the sun-array layer it rides.</summary>
    internal static int CoverToFilterVk(out int size, out int layer)
    {
        size = CasterPass.CoverMapSize; layer = CasterPass.CoverLayer;
        if (!Cover.V || !CasterPass.CoverFresh || size <= 0) return -1;
        int bake = CasterPass.CoverBakes;
        return bake != _vks.FilteredBake || CoverSoft.V != _vks.FilteredSoft || CoverRange.V != _vks.FilteredRange ? bake : -1;
    }

    /// <summary>The bimodal snow field's side for a <paramref name="mapSize"/> cover map.</summary>
    internal static int EsmSizeFor(int mapSize) => Math.Min(mapSize, SnowFieldMax);

    /// <summary>Pass 0 (4x4 downsample) uniforms for <c>cx_wx_snowdn_c</c>.</summary>
    internal static void WriteSnowDownVk(Dictionary<string, int> n, int size)
    {
        LooseBlock.Set(Member(n, "uSize"), [size, size]);
        LooseBlock.Set(Member(n, "uGap"), SnowGapM / (CoverDepthRadii * MathF.Max(CoverRange.V, 1f)));
    }

    /// <summary>Pass 1/2 separable bimodal Gaussian blur uniforms for <c>cx_wx_snowblur_c</c>.</summary>
    internal static void WriteSnowBlurVk(Dictionary<string, int> n, int size, bool horizontal)
    {
        float radius = MathF.Max(CoverRange.V, 1f);
        float sigmaM = MathF.Max(CoverSoft.V * SnowSigmaShare, SnowSigmaMinM);
        float texM = (2f * radius) / Math.Max(size, 1);
        float sigmaTex = sigmaM / Math.Max(texM, 1e-4f);
        int stride = Math.Max(1, (int)MathF.Ceiling(sigmaTex / 5.0f));
        float sigmaStep = sigmaTex / stride;
        int r = Math.Clamp((int)MathF.Ceiling(2.4f * sigmaStep), 2, 12);
        float inv2s2 = 0.5f / MathF.Max(sigmaStep * sigmaStep, 0.25f);
        float gap = SnowGapM / (CoverDepthRadii * radius);
        ReadOnlySpan<int> axis = horizontal ? [stride, 0] : [0, stride];
        LooseBlock.Set(Member(n, "uSize"), [size, size]);
        LooseBlock.Set(Member(n, "uAxis"), axis);
        LooseBlock.Set(Member(n, "uParams"), [inv2s2, (float)r, gap, 0f]);
    }

    /// <summary>The bake <paramref name="bake"/> was filtered (<paramref name="ok"/>) on Vulkan: the lit and grass stages'
    /// snow field terms follow it.</summary>
    internal static void FilteredVk(int bake, bool ok)
    {
        _vks.FilteredBake = bake; _vks.FilteredSoft = CoverSoft.V; _vks.FilteredRange = CoverRange.V;
        _vks.EsmValid = ok; _vks.ShelValid = false;
        if (!ok) return;
        EsmTerms(MathF.Max(CoverRange.V, 1f));
        _coverMapSize = CasterPass.CoverMapSize;
        EsmBakes++;
    }

    /// <summary>The bimodal height transition, base lift and slope compensation, in cover depth units.</summary>
    private static void EsmTerms(float radius)
    {
        float depthRange = CoverDepthRadii * radius;
        float sigmaM = MathF.Max(CoverSoft.V * SnowSigmaShare, SnowSigmaMinM);
        _vks.SnowSoftZ = SnowSoftZM / depthRange;
        _vks.SnowBaseLift = SnowBaseLiftM / depthRange;
        _vks.SnowSlopeLift = sigmaM * SnowSlopeLiftScale / depthRange;
    }

    /// <summary>The wetness map's step this frame: 0 nothing, 1 clear,
    /// 2 integrate over <paramref name="dt"/>. <paramref name="size"/> is the side the map must have.</summary>
    internal static int MapStepVk(out int size, out float dt)
    {
        size = 0; dt = 0f;
        if (!Map.V || _vks.MapFailed || !SurfacesVk) return 0;
        bool rainActive = (!_arr.AwaitingPlacement && CurrentKind == Kind.Rain && Density > 0f) || _wet > 0f || _puddle > 0f || Viz.V == 4;
        if (rainActive) _vks.MapWetted = true;
        if (_vks.MapSize == 0 && !rainActive) return 0;
        if (!_vks.MapWetted && !rainActive) return 0;
        float pad = Db.TileBuild.BorderPadM;
        Vector2 ext = FrameInputs.AreaExtent;
        Vector2 span = ext.X > 0f && ext.Y > 0f ? new Vector2(ext.X + 2f * pad, ext.Y + 2f * pad) : default;
        size = MapFit(span, MapRes.V, out float tpm);
        if (size <= 0) return 0;
        if (_vks.MapSize != size || _vks.MapPad != pad)
        {
            _vks.MapSize = size; _vks.MapPad = pad; _mapClear = true;
            _log?.Info($"Weather: wetness map {size}x{size} RGBA32F on Vulkan over {span.X:F0}x{span.Y:F0} m (pad {pad:F0} m, {tpm:F2} texels/m)");
        }
        _mapTpm = tpm;
        if (_mapArea != FrameInputs.AreaPtr) _mapClear = true;
        long now = Stopwatch.GetTimestamp();
        if (_mapClear)
        {
            _mapClear = false; _mapArea = FrameInputs.AreaPtr; _mapTicks = now; _vks.MapWetted = rainActive;
            return 1;
        }
        if (++_mapFrame < MapCadence.V) return 0;
        _mapFrame = 0;
        dt = MathF.Min((float)(now - _mapTicks) / Stopwatch.Frequency, 0.25f * MapCadence.V);
        _mapTicks = now;
        return dt > 0f ? 2 : 0;
    }

    /// <summary>The device refused the map's image: the map stands down for the session, said once.</summary>
    internal static void MapRefusedVk()
    {
        _vks.MapFailed = true; _vks.MapSize = 0;
        _log?.Always("Weather: the Vulkan wetness map was REFUSED (logged above) -- wetness falls back to the per-fragment estimate");
    }

    /// <summary>The integrate stage's terms, <see cref="Integrate"/>'s on GL.</summary>
    internal static void WriteIntegrateVk(Dictionary<string, int> n, float dt, bool clear)
    {
        int size = _vks.MapSize;
        LooseBlock.Set(Member(n, "uMapSize"), [size, size]);
        bool rain = !_arr.AwaitingPlacement && CurrentKind == Kind.Rain && Density > 0f;
        float soak = rain ? Density / MathF.Max(AccumSec.V, 1e-3f) : 0f;
        float dry = 1f / MathF.Max(DrySec.V, 1e-3f);
        float mode = clear ? -1f : _mapArrive && !_arr.PendingArrive && rain && Arrive.V ? 1f : 0f;
        if (mode > 0f) _mapArrive = false;
        LooseBlock.Set(Member(n, "uStep"), [dt, soak, dry, mode]);
        LooseBlock.Set(Member(n, "uFill"), [PuddleThreshold.V, 1f / MathF.Max(AccumSec.V, 1e-3f), 0.5f / MathF.Max(DrySec.V, 1e-3f), 0f]);
        _mapTicksDone++;
    }

    /// <summary>The scatter's terms for this cover bake, <see cref="MapScatter"/>'s on GL; false when the bake's window
    /// misses the map. <paramref name="x0"/>/<paramref name="y0"/> and the size are the dispatch rect in texels.</summary>
    internal static bool WriteScatterVk(Dictionary<string, int> n, out int x0, out int y0, out int w, out int h)
    {
        x0 = y0 = w = h = 0;
        if (!Map.V || !MapLive || !Matrix4x4.Invert(CasterPass.CoverVp, out Matrix4x4 inv)) return false;
        Vector2 c = new(CasterPass.CoverCentre.X, CasterPass.CoverCentre.Y);
        float reach = CoverRange.V * MapRectSlack;
        int size = _vks.MapSize;
        float ox = -_vks.MapPad, oy = -_vks.MapPad;
        x0 = Math.Max((int)MathF.Floor((c.X - reach - ox) * _mapTpm), 0); y0 = Math.Max((int)MathF.Floor((c.Y - reach - oy) * _mapTpm), 0);
        int x1 = Math.Min((int)MathF.Ceiling((c.X + reach - ox) * _mapTpm), size), y1 = Math.Min((int)MathF.Ceiling((c.Y + reach - oy) * _mapTpm), size);
        w = x1 - x0; h = y1 - y0;
        if (w <= 0 || h <= 0) return false;
        LooseBlock.Set(Member(n, "uCoverVp"), CasterPass.CoverVp);
        LooseBlock.Set(Member(n, "uCoverVpInv"), inv);
        LooseBlock.Set(Member(n, "uMapXf"), [ox, oy, _mapTpm, CasterPass.CoverCentre.Z]);
        LooseBlock.Set(Member(n, "uMapSize"), [size, size]);
        LooseBlock.Set(Member(n, "uRectMin"), [x0, y0]);
        LooseBlock.Set(Member(n, "uBasin"), [Basin.V, MathF.Max(PuddleDepth.V * 4f, 0.05f)]);
        _mapScatters++;
        return true;
    }

    /// <summary>The shelter cache's side for a <paramref name="mapSize"/> cover map, or 0 while the cache is off.</summary>
    internal static int ShelterSizeVk(int mapSize) => ShelterCache.V ? Math.Min(mapSize, ShelterSizeMax) : 0;

    private static Vector4 ShelterBakeParams(bool snowNeed)
    {
        Vector4 p = ShelterParams();
        if (snowNeed && SnowPile.V > 0f)
            p.W = SnowPileWidth.V * 0.5f / MathF.Max(CoverRange.V, 1f);
        return p;
    }

    /// <summary>Does the held rain/snow shelter cache want a re-bake: needed while rain/wetness, snow, or shelter viz is active.</summary>
    internal static bool ShelterStaleVk
    {
        get
        {
            bool rainNeed = CurrentKind == Kind.Rain || _wet > 0f || Viz.V == 2;
            bool snowNeed = CurrentKind == Kind.Snow || _snow > 0f;
            return ShelterCache.V && _vks.EsmValid && (rainNeed || snowNeed)
                && (!_vks.ShelValid || ShelterBakeParams(snowNeed) != _shelBaked);
        }
    }

    /// <summary>The shelter stage's terms over a <paramref name="size"/>-texel cache, <see cref="ShelterBake"/>'s on GL.</summary>
    internal static bool WriteShelterVk(Dictionary<string, int> n, int size)
    {
        if (!Matrix4x4.Invert(CasterPass.CoverVp, out Matrix4x4 inv)) return false;
        bool snowNeed = CurrentKind == Kind.Snow || _snow > 0f;
        Vector4 p = ShelterBakeParams(snowNeed);
        LooseBlock.Set(Member(n, "uCoverVp"), CasterPass.CoverVp);
        LooseBlock.Set(Member(n, "uCoverVpInv"), inv);
        LooseBlock.Set(Member(n, "uSize"), [size, size]);
        LooseBlock.Set(Member(n, "uEdge"), [p.X, p.Y, p.Z, p.W]);
        LooseBlock.Set(Member(n, "uHollow"), HollowStepM / (CoverDepthRadii * MathF.Max(CoverRange.V, 1f)));
        _shelBaked = p;
        return true;
    }

    /// <summary>The cache was baked: the lit stage may read it.</summary>
    internal static void ShelteredVk() { _vks.ShelValid = true; _shelBakes++; }

    /// <summary>The noise tile's side and whether it is still owed.</summary>
    internal static int NoiseSizeVk => NoiseSize;
    internal static bool NoiseOwedVk => !_vks.NoiseDone;
    internal static void NoiseDoneVk() => _vks.NoiseDone = true;

    internal static void WriteNoiseVk(Dictionary<string, int> n) => LooseBlock.Set(Member(n, "uSize"), NoiseSize);

    /// <summary>This frame's ripple rate, 0 while nothing rings; the tile's side.</summary>
    internal static float RippleRateVk => SplashRate(false);
    internal static int RippleSizeVk => RippleSize;

    internal static void WriteRippleVk(Dictionary<string, int> n, float rate)
    {
        LooseBlock.Set(Member(n, "uTimeOfDay"), AlloyRenderer.TimeOfDay);
        LooseBlock.Set(Member(n, "uSize"), RippleSize);
        LooseBlock.Set(Member(n, "uRate"), rate);
        _ripBakes++;
    }

    /// <summary>Whether any print rows (or a full clear) wait to upload into the Vulkan print field.</summary>
    internal static bool TrackPendingVk => _track != null && (_vks.TrackAll || _trackHi >= _trackLo);

    /// <summary>Claims the dirty row spans of the print field for Vulkan upload (up to two wrapped ranges in
    /// <c>0..TrackSize</c>), or returns empty when nothing changed since the last frame.</summary>
    internal static ReadOnlySpan<TrackTexel> TakeTrackDirtyVk(bool fresh, out int y0, out int h0, out int y1, out int h1)
    {
        y0 = h0 = y1 = h1 = 0;
        if (_track == null) return default;
        bool all = fresh || _vks.TrackAll;
        TrackRowSpans(_trackLo, _trackHi, all, TrackSize, out y0, out h0, out y1, out h1);
        if (h0 == 0) return default;
        _vks.TrackAll = false; _trackLo = int.MaxValue; _trackHi = int.MinValue;
        return _track;
    }

    /// <summary>Maps unwrapped dirty row range <paramref name="lo"/>..<paramref name="hi"/> (or <paramref name="all"/>)
    /// into up to two wrapped contiguous row spans inside <c>0..<paramref name="size"/></c>.</summary>
    internal static void TrackRowSpans(int lo, int hi, bool all, int size, out int y0, out int h0, out int y1, out int h1)
    {
        y0 = h0 = y1 = h1 = 0;
        if (size <= 0) return;
        if (all) { y0 = 0; h0 = size; return; }
        if (hi < lo) return;
        long count = (long)hi - lo + 1;
        if (count >= size) { y0 = 0; h0 = size; return; }
        int start = lo % size;
        if (start < 0) start += size;
        int n = (int)count;
        int first = Math.Min(n, size - start);
        y0 = start; h0 = first;
        if (n > first) { y1 = 0; h1 = n - first; }
    }

    /// <summary>The print field's side.</summary>
    internal static int TrackSizeVk => TrackSize;

    /// <summary>A stage's member index for <paramref name="name"/>, or -1 where it declares none.</summary>
    private static int Member(Dictionary<string, int> n, string name) => n.TryGetValue(name, out int i) ? i : -1;
}
