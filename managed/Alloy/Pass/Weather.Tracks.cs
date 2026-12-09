using System;
using System.Diagnostics;
using System.Numerics;
using CX.Engine;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;

namespace CX.Alloy;

/// <summary>Footsteps in the weather: a creature's real foot contact presses a print into lying snow and kicks
/// a splash off ground the rain wet. Prints go into one world-tiling RGBA32F texture the CPU stamps into, only
/// the dirty rows uploaded; splashes ride the rain-splash draw, gated on the GPU by the area wetness map.
/// ponytail: hook and draw share these arrays with no fence -- double-buffer if a render thread ever starts.</summary>
internal static unsafe partial class Weather
{
    /// <summary>Texels across the track texture, and the metres it repeats over: 1.25 cm a texel, fine enough for a
    /// sole's toe and heel to read as shapes rather than blocks. Pinned to
    /// <c>cx_wx_track</c>'s CX_TRACK_SIZE / CX_TRACK_PERIOD_M (<see cref="TrackSelfCheck"/>).</summary>
    internal const int TrackSize = 1024;
    internal const float TrackPeriodM = 12.8f;
    /// <summary>Past the 0..15 budget, beside the other weather tiles (Weather.Shelter's units 23..25).</summary>
    internal const uint TrackUnit = 27;
    /// <summary>The sole, in metres along the heading: a toe lobe ahead of the foot's centre and a heel lobe
    /// behind it, each an ellipse (half-length along, half-width across).</summary>
    private const float ToeAt = 0.05f, ToeLen = 0.085f, ToeWide = 0.05f, HeelAt = -0.07f, HeelLen = 0.05f, HeelWide = 0.04f;
    /// <summary>Where the planted foot sits off the creature's centre: to one side, alternating per creature, and
    /// ahead, since a footfall is the leading foot coming down.</summary>
    private const float FootSide = 0.1f, FootAhead = 0.15f;
    /// <summary>Snow cover under which there is nothing to press a print into.</summary>
    private const float TrackMinSnow = 0.05f;
    /// <summary>Wetness under which a footfall throws nothing (the GPU's own per-point gate is finer).</summary>
    private const float FootMinWet = 0.05f;
    /// <summary>Footfalls the splash draw carries at once; CX_FOOT_MAX in <c>cx_wx_sphead</c>.</summary>
    internal const int FootMax = 16;
    /// <summary>Crowns one footfall throws; CX_FOOT_CROWNS in <c>cx_wx_spmain</c>.</summary>
    internal const int FootCrowns = 4;
    /// <summary>One foot crown's life and the spread of its births, seconds; CX_FOOT_LIFE / CX_FOOT_STAGGER.</summary>
    private const float FootLifeSec = 0.3f, FootStaggerSec = 0.06f;

    internal static Knob<bool> Tracks = null!;
    internal static Knob<float> TrackFill = null!, FootSplash = null!;

    private static TrackTexel[]? _track;
    /// <summary>Stamped texel rows not yet uploaded, in unwrapped texel coordinates; lo &gt; hi = none.</summary>
    private static int _trackLo = int.MaxValue, _trackHi = int.MinValue;
    private static long _trackEpoch = Stopwatch.GetTimestamp();
    /// <summary>Which foot each recent creature put down last and when, direct-mapped by id: a bucket that
    /// changes hands restarts its parity rather than sharing it.</summary>
    private sealed class FootSideState
    {
        public readonly uint[] Id = new uint[SideBuckets];
        public readonly float[] At = new float[SideBuckets];
        public ulong Bits;
        public float LastPrint = float.NegativeInfinity;
        public float MinX = float.PositiveInfinity, MinY = float.PositiveInfinity;
        public float MaxX = float.NegativeInfinity, MaxY = float.NegativeInfinity;

        /// <summary>Clears recorded footfalls and print bounds in place without allocating on the weather hook path.</summary>
        public void Reset()
        {
            Array.Clear(Id);
            Array.Clear(At);
            Bits = 0;
            LastPrint = float.NegativeInfinity;
            MinX = float.PositiveInfinity; MinY = float.PositiveInfinity;
            MaxX = float.NegativeInfinity; MaxY = float.NegativeInfinity;
        }
    }
    private static FootSideState _side = new();
    private const int SideBuckets = 64;
    /// <summary>Seconds under which a creature's second footstep is the same footfall: the stock walk and run carry
    /// each <c>snd_footstep</c> event twice at one time, and a sprint steps every ~0.25 s.</summary>
    private const float SameStepSec = 0.12f;
    /// <summary>Metres from the camera's follow target a print may land: past it, it could only take a texel from
    /// a print nearer the player.</summary>
    private const float TrackRangeM = 24f;
    /// <summary>xyz where a wet foot came down, w when (<see cref="TrackNow"/>'s clock); a ring.</summary>
    private static readonly Vector4[] _foot = new Vector4[FootMax];
    private static readonly Vector4[] _footLive = new Vector4[FootMax];
    private static int _footNext, _prints, _footSplashes;

    private static void DeclareTrackKnobs()
    {
        G.Section("Footsteps");
        Tracks = G.Toggle("tracks", "Footprints in snow", true, Tier.Advanced,
                          help: "Presses footprints into snow where creatures walk, which gradually fill back in over time.").AllowServer();
        FootSplash = G.Slider("footsplash", "Footstep splashes", 0f, 1f, 0.05f, 0.8f, tier: Tier.Advanced,
                              help: "Kicks up water splashes when creatures step through rain-wet ground or puddles. 0 turns splashes off.").AllowServer();
        G.Section("");
        TrackFill = G.Slider("trackfill", "Footprint refill time", 10f, 1800f, 10f, 240f, "s", Tier.ChatOnly,
                             help: "Seconds a footprint takes to fill back in.").AllowServer();
    }

    /// <summary>Seconds since the area edge: the clock prints and foot splashes are stamped in.</summary>
    private static float TrackNow => (float)((Stopwatch.GetTimestamp() - _trackEpoch) / (double)Stopwatch.Frequency);

    /// <summary>A foot coming down at a creature at <paramref name="p"/> facing <paramref name="facing"/>: a print
    /// while snow lies and a splash while the ground is wet, both only under open sky: a print has no height, so one
    /// pressed under a roof would show on the roof's snow. Split from the engine read so the self-check can drive it.</summary>
    private static void FootDown(Vector3 p, Vector2 facing, uint id, float now, bool open, in PrintShape shape)
    {
        if (!float.IsFinite(p.X) || !float.IsFinite(p.Y) || !float.IsFinite(p.Z)) return;
        Vector2 h = Heading(facing);
        if (!Footfall(id, now, out bool right)) return;
        Vector2 at = new Vector2(p.X, p.Y) + h * FootAhead + new Vector2(h.Y, -h.X) * (right ? FootSide : -FootSide);
        if (open && PressInto(at, h, now, in shape)) _prints++;
        StridePoint(id, new Vector2(p.X, p.Y), now, open, MathF.Max(shape.ToeWide, shape.HeelWide), 0f);
        if (open) ThrowSplash(new Vector3(at, p.Z), now);
    }

    /// <summary>The unit heading <paramref name="facing"/> points along; +y when it points nowhere.</summary>
    private static Vector2 Heading(Vector2 facing) => facing.LengthSquared() > 1e-6f ? Vector2.Normalize(facing) : Vector2.UnitY;

    /// <summary>Whether creature <paramref name="id"/>'s step at <paramref name="now"/> is a new footfall, and which
    /// side it comes down on: a second event inside <see cref="SameStepSec"/> is the same one.</summary>
    private static bool Footfall(uint id, float now, out bool right)
    {
        int bit = (int)(id % SideBuckets);
        FootSideState fs = _side;
        right = false;
        if (fs.Id[bit] != id) { fs.Id[bit] = id; fs.Bits &= ~(1UL << bit); }
        else if (now - fs.At[bit] < SameStepSec) return false;
        fs.At[bit] = now;
        fs.Bits ^= 1UL << bit;
        right = ((fs.Bits >> bit) & 1) != 0;
        return true;
    }

    /// <summary>Presses <paramref name="shape"/> at <paramref name="at"/> while snow lies and the spot is in range of the
    /// camera's follow target; true when it was pressed.</summary>
    private static bool PressInto(Vector2 at, Vector2 h, float now, in PrintShape shape)
    {
        Vector2 focus = FrameInputs.HasFocus ? new Vector2(FrameInputs.Focus.X, FrameInputs.Focus.Y) : at;
        if (_track == null || !Tracks.V || _snow <= TrackMinSnow || SnowStrength.V <= 0f || Vector2.Distance(at, focus) >= TrackRangeM) return false;
        Print(_track, at, h, now, 1f / TrackFill.V, focus, ref _trackLo, ref _trackHi, in shape);
        float pad = shape.Reach + 0.10f;
        _side.MinX = MathF.Min(_side.MinX, at.X - pad);
        _side.MinY = MathF.Min(_side.MinY, at.Y - pad);
        _side.MaxX = MathF.Max(_side.MaxX, at.X + pad);
        _side.MaxY = MathF.Max(_side.MaxY, at.Y + pad);
        _side.LastPrint = now;
        return true;
    }

    /// <summary>Throws a footfall's splash at <paramref name="at"/> while the ground shows wet.</summary>
    private static void ThrowSplash(Vector3 at, float now)
    {
        if (FootSplash.V <= 0f || WetShown <= FootMinWet) return;
        _foot[_footNext] = new Vector4(at, now);
        _footNext = (_footNext + 1) % FootMax;
    }

    /// <summary>A print's outline: a toe lobe and a heel lobe, each an ellipse centred <c>At</c> metres along the
    /// heading, <c>Len</c> long and <c>Wide</c> across (half-sizes). A pad is both lobes on one centre.</summary>
    internal readonly record struct PrintShape(float ToeAt, float ToeLen, float ToeWide, float HeelAt, float HeelLen, float HeelWide)
    {
        /// <summary>Metres from the centre past which no lobe reaches.</summary>
        public float Reach => MathF.Max(MathF.Max(ToeAt + ToeLen, HeelLen - HeelAt), MathF.Max(ToeWide, HeelWide));
        /// <summary>A pad <paramref name="len"/> long and <paramref name="wide"/> across (half-sizes), on the foot's centre.</summary>
        public static PrintShape Pad(float len, float wide) => new(0f, len, wide, 0f, len, wide);
        /// <summary>This shape <paramref name="k"/> times its size, about the same centre.</summary>
        public PrintShape Scaled(float k) => new(ToeAt * k, ToeLen * k, ToeWide * k, HeelAt * k, HeelLen * k, HeelWide * k);
    }

    /// <summary>A human sole, toe and heel: the stamp a creature with no foot geometry presses.</summary>
    private static readonly PrintShape HumanSole = new(ToeAt, ToeLen, ToeWide, HeelAt, HeelLen, HeelWide);
    /// <summary>A medium creature's hoof mark: a short pad a little longer than it is wide.</summary>
    private static readonly PrintShape HoofMark = PrintShape.Pad(0.06f, 0.05f);
    /// <summary>A medium creature's round pad, the stamp of a footstep type that is neither hoof nor normal.</summary>
    private static readonly PrintShape RoundPadMark = PrintShape.Pad(0.09f, 0.09f);
    /// <summary>footstepsounds.2da rows whose stand-in stamp is a sole, and those whose stamp is a hoof mark.</summary>
    private const int FootNormal = 0, FootHoof = 4, FootHorse = 17;
    /// <summary>A stamp's scale per appearance.2da SIZECATEGORY, tiny (1) to huge (5); an unread size (0) is medium.</summary>
    private static ReadOnlySpan<float> SizeScale => [1f, 0.6f, 0.8f, 1f, 1.25f, 1.5f];

    /// <summary>The stand-in stamp of a creature whose body gives no feet: chosen by its footstep type, sized by its
    /// size category.</summary>
    private static PrintShape Stamp(in StepFacts s)
    {
        int type = s.OwnType != -1 ? s.OwnType : s.AppearanceType;
        float k = SizeScale[Math.Clamp(s.Size, 0, SizeScale.Length - 1)];
        PrintShape shape = type switch { FootNormal => HumanSole, FootHoof or FootHorse => HoofMark, _ => RoundPadMark };
        return shape.Scaled(k);
    }

    /// <summary><paramref name="shape"/>'s depth, 0..1, at <paramref name="rel"/> metres from the foot's centre along heading
    /// <paramref name="h"/> (unit): the deeper of the toe and heel lobes, soft over their outer half.</summary>
    internal static float PrintDepth(Vector2 rel, Vector2 h, in PrintShape shape)
    {
        float along = Vector2.Dot(rel, h), across = h.Y * rel.X - h.X * rel.Y;
        return MathF.Max(Lobe(along - shape.ToeAt, across, shape.ToeLen, shape.ToeWide),
                         Lobe(along - shape.HeelAt, across, shape.HeelLen, shape.HeelWide));
        static float Lobe(float a, float c, float len, float wide)
        {
            float r = MathF.Sqrt(a * a / (len * len) + c * c / (wide * wide));
            float t = Math.Clamp((r - 0.55f) / 0.45f, 0f, 1f);
            return 1f - t * t * (3f - 2f * t);
        }
    }

    /// <summary>Stamp one print of <paramref name="shape"/> into <paramref name="t"/>. A texel of the same tile repeat takes it where it is
    /// at least as deep as what the texel still shows; one holding another repeat's print takes it only when
    /// that print has faded or lies farther from <paramref name="focus"/>, so a step one period away never
    /// erases the trail at the player's feet. The rows touched widen <paramref name="lo"/>..<paramref name="hi"/>.</summary>
    internal static void Print(TrackTexel[] t, Vector2 at, Vector2 h, float now, float rate, Vector2 focus, ref int lo, ref int hi, in PrintShape shape)
    {
        const float tpm = TrackSize / TrackPeriodM;
        int cx = (int)MathF.Floor(at.X * tpm), cy = (int)MathF.Floor(at.Y * tpm);
        int r = (int)MathF.Ceiling(shape.Reach * tpm) + 1;
        for (int gy = cy - r; gy <= cy + r; gy++)
        for (int gx = cx - r; gx <= cx + r; gx++)
        {
            float d = PrintDepth(new Vector2((gx + 0.5f) / tpm, (gy + 0.5f) / tpm) - at, h, in shape);
            if (d <= 0.01f) continue;
            int tx = FloorDiv(gx), ty = FloorDiv(gy);
            ref TrackTexel e = ref t[(gy - ty * TrackSize) * TrackSize + gx - tx * TrackSize];
            if (d < TexelShows(in e, tx, ty, now, rate)) continue;
            if ((e.TileX != tx || e.TileY != ty) && TexelShows(in e, (int)e.TileX, (int)e.TileY, now, rate) > 0f)
            {
                Vector2 held = new(((int)e.TileX * TrackSize + gx - tx * TrackSize + 0.5f) / tpm,
                                   ((int)e.TileY * TrackSize + gy - ty * TrackSize + 0.5f) / tpm);
                Vector2 mine = new((gx + 0.5f) / tpm, (gy + 0.5f) / tpm);
                if (Vector2.DistanceSquared(held, focus) <= Vector2.DistanceSquared(mine, focus)) continue;
            }
            e = new TrackTexel { Depth = d, Stamp = now, TileX = tx, TileY = ty };
            lo = Math.Min(lo, gy); hi = Math.Max(hi, gy);
        }
    }

    /// <summary>What texel <paramref name="e"/> shows to a point in tile (<paramref name="tx"/>, <paramref name="ty"/>):
    /// <c>CxTrackTexel</c>'s read, on the CPU.</summary>
    private static float TexelShows(in TrackTexel e, int tx, int ty, float now, float rate)
        => e.TileX != tx || e.TileY != ty ? 0f : e.Depth * Math.Clamp(1f - (now - e.Stamp) * rate, 0f, 1f);

    private static int FloorDiv(int g) => (int)MathF.Floor(g / (float)TrackSize);

    /// <summary>The print depth a point shows, nearest texel: the self-check's read of what the stage will see.</summary>
    private static float TrackAt(TrackTexel[] t, Vector2 p, float now, float rate)
    {
        const float tpm = TrackSize / TrackPeriodM;
        int gx = (int)MathF.Floor(p.X * tpm), gy = (int)MathF.Floor(p.Y * tpm), tx = FloorDiv(gx), ty = FloorDiv(gy);
        return TexelShows(in t[(gy - ty * TrackSize) * TrackSize + gx - tx * TrackSize], tx, ty, now, rate);
    }

    /// <summary>Per lit bind: the print field is allocated on the first snowy bind, never inside the footstep
    /// hook. Nothing was ever pressed reads as no print through <c>uWxRun.w</c>.</summary>
    private static void BindTracks()
    {
        if (_track == null && Tracks.V && _snow > TrackMinSnow) _track = new TrackTexel[TrackSize * TrackSize];
    }

    /// <summary><c>uWxRun.zw</c>: the stamp clock now, and the refill rate (0 = no live prints to read).</summary>
    private static Vector2 TrackUniform(bool on) => TrackUniformAt(on, TrackNow);

    private static Vector2 TrackUniformAt(bool on, float now)
    {
        float fill = MathF.Max(TrackFill.V, 1e-3f);
        return on && Tracks.V && _track != null && float.IsFinite(_side.LastPrint) && now >= _side.LastPrint && now - _side.LastPrint < fill
            ? new(now, 1f / fill) : default;
    }

    /// <summary>The water stage's footprint reads: <c>uWxRun.zw</c> as <see cref="UploadLit"/> sets them (xy, the lit
    /// stage's run-off and shore terms, are 0 there) and <c>uTrackBounds</c>.</summary>
    internal static void UploadTracks(int locRun, int locBounds, bool capturing)
    {
        bool on = !capturing && !_off && Enabled.V;
        Vector2 tk = TrackUniform(on);
        if (locRun >= 0) LooseBlock.Set(locRun, 0f, 0f, tk.X, tk.Y);
        if (locBounds >= 0) LooseBlock.Set(locBounds, TrackBoundsUniform(on));
    }

    /// <summary><c>uTrackBounds</c>: world-XY AABB enclosing all active footprints, or an inverted empty box
    /// (<c>min &gt; max</c>) when none are active so distant snow fragments skip the 4 track texel fetches.</summary>
    private static Vector4 TrackBoundsUniform(bool on) => TrackBoundsUniformAt(on, TrackNow);

    private static Vector4 TrackBoundsUniformAt(bool on, float now)
    {
        float fill = MathF.Max(TrackFill.V, 1e-3f);
        if (!on || !Tracks.V || _track == null || !float.IsFinite(_side.LastPrint) || now < _side.LastPrint || !float.IsFinite(_side.MinX))
            return new(1f, 1f, -1f, -1f);
        if (now - _side.LastPrint >= fill)
        {
            _side.MinX = float.PositiveInfinity; _side.MinY = float.PositiveInfinity;
            _side.MaxX = float.NegativeInfinity; _side.MaxY = float.NegativeInfinity;
            return new(1f, 1f, -1f, -1f);
        }
        return new(_side.MinX, _side.MinY, _side.MaxX, _side.MaxY);
    }

    /// <summary>The footfalls still throwing water, compacted into <see cref="_footLive"/> with w = their age.</summary>
    private static int FootLive(float now)
    {
        int n = 0;
        if (FootSplash.V <= 0f) return 0;
        foreach (Vector4 f in _foot)
        {
            float age = now - f.W;
            if (age >= 0f && age < FootLifeSec + FootStaggerSec) _footLive[n++] = new Vector4(f.X, f.Y, f.Z, age);
        }
        return n;
    }

    /// <summary>The area edge: its prints and its splashes stay behind, and the clock restarts.</summary>
    private static void TrackReset()
    {
        if (_track != null) Array.Clear(_track);
        _vks.TrackAll = true; _trackLo = int.MaxValue; _trackHi = int.MinValue;
        _trackEpoch = Stopwatch.GetTimestamp();
        _side.Reset();
        Array.Fill(_foot, new Vector4(0f, 0f, 0f, float.NegativeInfinity));
    }

    private static string TrackStats() => $", {_prints} prints, {_footSplashes} foot splashes{WetStepStats()}";

    /// <summary>The library the lit splice reads the prints through.</summary>
    internal static string TrackLib => ShaderSource.Get("cx_wx_track.glsl");

    /// <summary>A print is shaped like a sole and lies along the heading; it is read back only in its own tile
    /// repeat and fades out over the refill time; consecutive steps alternate feet, a doubled event counting as
    /// one; a dry or snowless footfall leaves nothing; and the GLSL sizes are the C# ones.</summary>
    private static void TrackSelfCheck(Checker check)
    {
        Vector2 h = Vector2.UnitX, side = new(0f, -1f);
        check.Expect(PrintDepth(new Vector2(ToeAt, 0f), h, in HumanSole) > 0.99f && PrintDepth(new Vector2(HeelAt, 0f), h, in HumanSole) > 0.99f
          && PrintDepth(side * 0.08f, h, in HumanSole) == 0f && PrintDepth(h * 0.12f, h, in HumanSole) > 0f,
          "a print is a sole: deep at toe and heel, longer along the heading than across it");
        float arch = 1f;
        for (float a = HeelAt; a <= ToeAt; a += 0.001f) arch = MathF.Min(arch, PrintDepth(h * a, h, in HumanSole));
        check.Expect(arch > 0.1f, $"a sole is one print: its arch between heel and toe is pressed ({arch:F3} at its shallowest)");
        check.Expect(Stamp(new StepFacts(default, h, 1, true, FootNormal, FootHoof, 3, false, default)) == HumanSole,
          "a creature's own footstep type picks its stamp over its appearance's");
        check.Expect(Stamp(new StepFacts(default, h, 1, true, -1, FootHoof, 3, false, default)) == HoofMark
          && Stamp(new StepFacts(default, h, 1, true, -1, FootHorse, 3, false, default)) == HoofMark,
          "a medium hoof or horse type stamps the hoof mark, not the round pad");
        check.Expect(Stamp(new StepFacts(default, h, 1, true, -1, FootNormal, 3, false, default)) == HumanSole,
          "a medium normal walker stamps today's sole at its own size");
        var t = new TrackTexel[TrackSize * TrackSize];
        int lo = int.MaxValue, hi = int.MinValue;
        Vector2 at = new(5.03f, 7.01f);
        Print(t, at, h, 10f, 0.01f, at, ref lo, ref hi, in HumanSole);
        check.Expect(TrackAt(t, at + h * ToeAt, 10f, 0.01f) > 0.8f && TrackAt(t, at + new Vector2(TrackPeriodM, 0f), 10f, 0.01f) == 0f,
          "a print reads back where it was pressed and not one tile period away");
        check.Expect(TrackAt(t, at + h * ToeAt, 60f, 0.01f) is > 0.3f and < 0.6f && TrackAt(t, at + h * ToeAt, 111f, 0.01f) == 0f,
          "a print fills back in over the refill time");
        check.Expect(lo <= (int)MathF.Floor(at.Y * TrackSize / TrackPeriodM) && hi >= lo && hi - lo < 32,
          $"only the print's own rows are marked for upload ({lo}..{hi})");
        Print(t, new Vector2(0.02f, 0.02f), h, 10f, 0.01f, new Vector2(0.02f, 0.02f), ref lo, ref hi, in HumanSole);
        check.Expect(TrackAt(t, new Vector2(-0.04f, 0.02f), 10f, 0.01f) > 0.5f,
          "a print straddling the tile edge lands on both sides of it");
        int lo2 = int.MaxValue, hi2 = int.MinValue;
        Print(t, at + new Vector2(TrackPeriodM, 0f), h, 11f, 0.01f, at, ref lo2, ref hi2, in HumanSole);
        check.Expect(TrackAt(t, at + h * ToeAt, 11f, 0.01f) > 0.8f && hi2 < lo2,
          "a step one period away does not take the texels of a live print nearer the player");
        Print(t, at + new Vector2(TrackPeriodM, 0f), h, 11f, 0.01f, at + new Vector2(TrackPeriodM, 0f), ref lo2, ref hi2, in HumanSole);
        check.Expect(TrackAt(t, at + new Vector2(TrackPeriodM, 0f) + h * ToeAt, 11f, 0.01f) > 0.8f,
          "...but does once the player stands nearer it");
        PressSelfCheck(check);
        check.Expect(TrackLib.Contains($"const int CX_TRACK_SIZE = {TrackSize};") && GlslConst(TrackLib, "CX_TRACK_PERIOD_M") == TrackPeriodM
          && TrackLib.Contains($"layout(binding = {TrackUnit}) uniform sampler2D uWxTrack;"),
          "the stage reads the track texture at the size, period and unit it is stamped at");
        check.Expect((DrySurfaces & (1UL << 6)) == 0 && (DrySurfaces & (1UL << 11)) == 0 && (DrySurfaces & (1UL << 17)) == 0
          && (DrySurfaces & (1UL << 19)) == 0 && (DrySurfaces & (1UL << 9)) == 0 && (DrySurfaces & (1UL << 1)) != 0 && (DrySurfaces & (1UL << 4)) != 0,
          "a wet step replaces only dry-sounding ground: never water, puddles, deep water, snow or carpet");
        string v = SplashVs;
        check.Expect(v.Contains($"const int CX_FOOT_MAX = {FootMax};") && v.Contains($"const int CX_FOOT_CROWNS = {FootCrowns};")
          && GlslConst(v, "CX_FOOT_LIFE") == FootLifeSec && GlslConst(v, "CX_FOOT_STAGGER") == FootStaggerSec,
          "the foot crowns live as long in the stage as the CPU keeps them");

        TrackTexel[]? track = _track; float snow = _snow, wet = _wet; bool en = Enabled.V; FootSideState sides = _side;
        Vector4[] foot = (Vector4[])_foot.Clone(); int next = _footNext, prints = _prints;
        // the player's cx.cfg is live here: pin every knob the path reads to its declared default
        bool tr = Tracks.V; float fill = TrackFill.V, fs = FootSplash.V, ws = WetStrength.V, ss = SnowStrength.V;
        Tracks.V = true; TrackFill.V = TrackFill.Default; FootSplash.V = FootSplash.Default; WetStrength.V = 1f; SnowStrength.V = 1f;
        _track = null; Enabled.V = true; _side = new FootSideState(); _snow = 0f; _wet = 0f; Array.Fill(_foot, new Vector4(0f, 0f, 0f, float.NegativeInfinity));
        _track = new TrackTexel[TrackSize * TrackSize];
        check.Expect(TrackUniformAt(true, 1f) == default && TrackBoundsUniformAt(true, 1f).X > TrackBoundsUniformAt(true, 1f).Z,
          "with no prints stamped, the print uniform and bounds stay inactive so the stage skips CxTrack");
        FootDown(new Vector3(20f, 20f, 0f), h, 7, 0.5f, true, in HumanSole);
        check.Expect(TrackAt(_track, new Vector2(20f + FootAhead + ToeAt, 20f - FootSide), 1f, 0.01f) == 0f
          && TrackAt(_track, new Vector2(20f + FootAhead + ToeAt, 20f + FootSide), 1f, 0.01f) == 0f && FootLive(0.6f) == 0,
          "a footfall on dry, bare ground leaves no print and throws no water");
        _snow = 1f;
        FootDown(new Vector3(20f, 20f, 0f), h, 7, 1f, true, in HumanSole);
        Vector4 tbLive = TrackBoundsUniformAt(true, 1.5f);
        Vector4 tbExpired = TrackBoundsUniformAt(true, 1f + TrackFill.Default);
        check.Expect(TrackUniformAt(true, 1.5f).Y > 0f && TrackUniformAt(true, 1f + TrackFill.Default) == default
          && tbLive.X < 20f + FootAhead + ToeAt && tbLive.Z > 20f + FootAhead + ToeAt
          && tbExpired.X > tbExpired.Z,
          "after a print stamps, the print uniform and enclosing AABB activate until it finishes refilling");
        Vector2 first = Vector2.Zero;
        for (float y = -0.2f; y <= 0.2f; y += 0.025f)
            if (_track != null && TrackAt(_track, new Vector2(20f + FootAhead + ToeAt, 20f + y), 1f, 0.01f) > 0.5f) first = new Vector2(0f, y);
        FootDown(new Vector3(20f, 22f, 0f), h, 7, 1.5f, true, in HumanSole);
        Vector2 second = Vector2.Zero;
        for (float y = -0.2f; y <= 0.2f; y += 0.025f)
            if (_track != null && TrackAt(_track, new Vector2(20f + FootAhead + ToeAt, 22f + y), 1.5f, 0.01f) > 0.5f) second = new Vector2(0f, y);
        check.Expect(first.Y * second.Y < 0f, $"one creature's steps alternate feet (offsets {first.Y:F3} then {second.Y:F3})");
        FootDown(new Vector3(24f, 20f, 0f), h, 7, 2.5f, true, in HumanSole);
        FootDown(new Vector3(24f, 20f, 0f), h, 7, 2.5f, true, in HumanSole);
        FootDown(new Vector3(24f, 22f, 0f), h, 7, 3f, true, in HumanSole);
        int doubledSides = 0;
        float doubled = 0f, after = 0f;
        for (float y = -0.2f; y <= 0.2f; y += 0.025f)
        {
            if (_track == null) break;
            if (TrackAt(_track, new Vector2(24f + FootAhead + ToeAt, 20f + y), 3f, 0.01f) > 0.5f)
            {
                if (doubled == 0f || MathF.Sign(y) != MathF.Sign(doubled)) doubledSides++;
                doubled = y;
            }
            if (TrackAt(_track, new Vector2(24f + FootAhead + ToeAt, 22f + y), 3f, 0.01f) > 0.5f) after = y;
        }
        check.Expect(doubledSides == 1 && doubled * after < 0f,
          $"a footstep event the animation carries twice is one footfall: one foot down ({doubledSides} sides), and the next step on the other ({doubled:F3} then {after:F3})");
        _snow = 0f; _wet = 1f;
        FootDown(new Vector3(20f, 20f, 0f), h, 7, 4f, false, in HumanSole);
        check.Expect(FootLive(4.1f) == 0, "a wet footfall under shelter throws nothing");
        FootDown(new Vector3(20f, 20f, 0f), h, 7, 5f, true, in HumanSole);
        int live = FootLive(5.1f), gone = FootLive(5f + FootLifeSec + FootStaggerSec + 0.01f);
        check.Expect(live == 1 && gone == 0, $"a wet footfall throws one splash for its life and then none ({live}, {gone})");
        _track = track; _snow = snow; _wet = wet; Enabled.V = en; _side = sides; _footNext = next; _prints = prints;
        Array.Copy(foot, _foot, FootMax);
        Tracks.V = tr; TrackFill.V = fill; FootSplash.V = fs; WetStrength.V = ws; SnowStrength.V = ss;
    }
}
