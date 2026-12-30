using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Numerics;
using CX.Engine;
using CX.Framework;
using CX.Graphics;

namespace CX.Alloy;

/// <summary>The lightmap bake and its read. Every charted static instance gets a rectangle on a 4096x4096
/// page triple -- <b>A</b> irradiance (BC6H), <b>B</b> dominant direction (BC7), <b>C</b> mover shares (2048x2048 RGBA8) --
/// baked page-major, light-major: per (page, light) the shadow is rendered from the STATIC set into one scratch cube, then each
/// rect it reaches is drawn in UV space with the colour pass's own per-light body.</summary>
internal static unsafe partial class LightmapBake
{
    internal const int PageSize = 4096;
    internal const int MaxPages = 32;
    /// <summary>A rect's side is capped at a quarter page: the density scales down past it.</summary>
    private const int MaxRect = PageSize / 2;
    /// <summary>Texels between a rect and its cell's edge: the dilation reaches two, so two rects never bleed.</summary>
    private const int Gutter = 2;
    /// <summary>The compressed planes' block side: every cell, union and upload is whole blocks.</summary>
    internal const int Block = 4;
    /// <summary>Background: 4, not 2 -- a step is about 1 ms wall (the cube), and at 2 a 120-light page was 60
    /// frames of pacing for 0.02 ms of GPU per step, which the refinement waves paid per wave.</summary>
    private const int HoldLightsPerFrame = 32, BackgroundLightsPerFrame = 4;
    /// <summary>Frames the queue must stand still before a page's bake opens: rects enrol as parts do, a
    /// few a frame, and a page finished per trickle is a finish pass and a readback per frame.</summary>
    private const int SettleFrames = 30, HoldSettleFrames = 2;
    internal const uint BindChart = SsboSlots.Chart;
    internal const uint UnitA = 20, UnitB = 21, UnitC = 22;
    /// <summary>Bytes per page texel over the three planes: A (BC6H irradiance) and B (BC7 direction) at one
    /// each, C (RGBA8 mover shares at half resolution 2048x2048, raw: a block would leak one channel's share
    /// into another's) at one per full-res texel (4 bytes per 2x2).</summary>
    internal const int TexelBytes = 3;
    /// <summary>The encoder's work group side, in blocks (<c>cx_bakeenc_c</c>'s <c>local_size</c>).</summary>
    internal const int EncGroup = 8;
    /// <summary>One resident page over its three planes, in MiB.</summary>
    internal const int PageMiB = (int)((long)PageSize * PageSize * TexelBytes >> 20);
    private const int MaxRects = 1 << 16;
    private const int LogCap = 6;

    /// <summary>Raised under the loading screen; the bake then takes the hold's pacing.</summary>
    internal static bool Hold;

    private static ExtenderLog? _log;
    private static readonly StandDown _down = new("LightmapBake");
    /// <summary>The <c>LoadArea</c> chain did not take, so nothing can ever close the static set. Not a
    /// <see cref="StandDown"/>, which <c>ContextLost</c> forgets: a missing symbol does not come back.</summary>
    private static bool _noLoadEdge;
    internal static bool Enabled => Lightmap.G.Master is { V: true } && !_down.Failed && !_noLoadEdge;

    /// <summary>Per ownership slot: the rect it reads, -1 = never seen (enrol on sight), -2 = seen and refused.</summary>
    private static readonly int[] _slotRect = new int[AlloyRenderer.MaxOwned];
    /// <summary>The CxChartBuf mirror, per slot: (page, u0, v0, s) with page -1 for unbaked, then the pick --
    /// the four set indices page C's bytes belong to (-1 = none).</summary>
    internal const int RecFloats = 8;
    private static readonly float[] _rec = new float[AlloyRenderer.MaxOwned * RecFloats];
    /// <summary>Per slot, the rect whose place its record names; -1 = none.</summary>
    private static readonly int[] _recRect = new int[AlloyRenderer.MaxOwned];
    private static int _dirtyLo = int.MaxValue, _dirtyHi = -1;
    /// <summary>Depth steps the scratch depth holds: light l of a page writes (l + 1) / this under GREATER,
    /// so the pushed triangles (<see cref="BakeGs"/>) that overlap along a shared edge add a light ONCE -- the
    /// second fragment on the texel fails the test. The bake stays additive with no clear per light.</summary>
    internal const int BakeDepthSteps = 1 << 16;

    /// <summary>The bake in flight: one page, its rect list and light list, a cursor over the lights.</summary>
    private static int _bakePage = -1, _bakeLight, _bakeSteps;
    private static readonly List<int> _bakeRects = new();
    private static readonly List<int> _bakeLights = new();
    /// <summary>Each page rect's pick, parallel to <see cref="_bakeRects"/>: which channel a light step writes.</summary>
    private static readonly List<Pick> _bakePicks = new();
    private static readonly List<int> _pendingRead = new();
    /// <summary>The readback's page rectangle: the union of the rects that landed, which is what the finish
    /// pass touched and what the PBO holds (one ReadPixels pair, not one per rect).</summary>
    private static int _ux0, _uy0, _uw, _uh;
    /// <summary>The page the readback in flight came off: the blob header carries it, so the area plan can
    /// upload the union whole. Captured with the rectangle -- the bake has moved on by the collect.</summary>
    private static int _uPage;
    /// <summary>Union readback buffers, a small ring: one is handed to the cache thread per landing and comes
    /// back when its last file is written (<see cref="BakeCache.Busy"/>). A landing with no free buffer goes
    /// uncached rather than allocate: a fresh page-sized buffer per landing was gigabytes of garbage a period
    /// and a swap storm.</summary>
    private const int ReadBufs = 4;
    private static readonly byte[][] _readBufs = new byte[ReadBufs][];
    private static long _pageT0;

    /// <summary>Period counters.</summary>
    private static int _landed, _landedHits, _pending, _refused, _pastCap, _bakeSkips, _uncached, _logLeft = LogCap;
    private static double _pageMs, _pageMsN;
    private static bool _rekeyPending;
    private static long _drewBaked, _drewNoRect, _drewRefused, _drewPending, _drewLandedUnbaked;
    private static int _frame, _queuedAt, _newAt;
    /// <summary>Area-wide density halvings (0..<see cref="MaxAreaHalve"/>): an area whose rects would not fit the
    /// page cap at the knob's density is baked at a half, a quarter ... of it -- every rect, not the last ones
    /// packed (run 28: a 16k-part area landed 5.9k rects and refused 35k past the cap, viz 43 all magenta).
    /// Decided at Pack from the demand the settle window gathered; a later overflow bumps it and repacks.</summary>
    private static int _areaHalve;
    private const int MaxAreaHalve = 4;
    /// <summary>Shelf packing lands about this share of a page's texels.</summary>
    private const float PackShare = 0.8f;
    /// <summary>Texel area (with gutters) of every rect placed so far this area.</summary>
    private static long _placedArea;
    /// <summary>The per-area "known differences" line went out with this area's first page.</summary>
    private static bool _knownLogged;

    private sealed class EnrolEpochState
    {
        public int Gen = 1;
        public int WinGen = 1;
        public bool LastWinOn;
        public Vector3 LastWinC;
        public float LastWinRadius = float.NaN;
    }
    private static readonly EnrolEpochState _enrolEpoch = new();

    private static void TouchEnrolEpoch() => _enrolEpoch.Gen++;

    private static void SyncWinEpoch()
    {
        EnrolEpochState e = _enrolEpoch;
        float radius = Lightmap.Window.V;
        if (_win.On != e.LastWinOn || radius != e.LastWinRadius
            || (_win.On && Vector3.DistanceSquared(_win.C, e.LastWinC) > 1e-4f))
        {
            e.LastWinOn = _win.On;
            e.LastWinC = _win.C;
            e.LastWinRadius = radius;
            e.WinGen++;
        }
    }

    internal static bool CanSkipEnrolBatch(int cachedGen, int cachedWinGen, bool cachedCanEnrol, bool anyUnenrolled)
    {
        bool canEnrol = Enabled && SetHash != 0 && !AreaAwaited;
        if (cachedGen != _enrolEpoch.Gen || cachedCanEnrol != canEnrol) return false;
        if (!anyUnenrolled || !canEnrol) return true;
        SyncWinEpoch();
        return cachedWinGen == _enrolEpoch.WinGen;
    }

    internal static void CaptureEnrolEpoch(out int gen, out int winGen, out bool canEnrol)
    {
        SyncWinEpoch();
        gen = _enrolEpoch.Gen;
        winGen = _enrolEpoch.WinGen;
        canEnrol = Enabled && SetHash != 0 && !AreaAwaited;
    }

    internal static void SnapshotCensus(out long baked, out long noRect, out long refused, out long pending, out long landedUnbaked)
    {
        baked = _drewBaked; noRect = _drewNoRect; refused = _drewRefused;
        pending = _drewPending; landedUnbaked = _drewLandedUnbaked;
    }

    internal static void AddCachedCensus(int baked, int noRect, int refused, int pending, int landedUnbaked)
    {
        _drewBaked += baked; _drewNoRect += noRect; _drewRefused += refused;
        _drewPending += pending; _drewLandedUnbaked += landedUnbaked;
    }

    internal static void Attach(ExtenderLog log)
    {
        _log = log;
        Array.Fill(_slotRect, -1);
        Array.Fill(_rec, -1f);
        Array.Fill(_recRect, -1);
        TouchEnrolEpoch();
        _cache.Attach(log);
    }

    /// <summary>The GLSL the lit stage composes for its read: the record buffer by ownership slot, the
    /// page arrays and the decode, the buffer on <see cref="BindChart"/>; the sampler units are
    /// <see cref="UnitA"/>/<see cref="UnitB"/>. A content override that never declares the buffer simply never
    /// reads the lightmap.</summary>
    internal static string ChartBufDecl => ShaderSource.Get("cx_chartbuf.glsl");

    /// <summary>The light walk's <c>uLmMovers</c>: 0 = a baked receiver skips static lights outright, 1 = a hot
    /// one takes its mover's shadow back out of the baked term, 2 = the ray test alone (the
    /// <c>lightmap.movertaps</c> diagnostic). The deferred pass reads the lanes off the G-buffer and binds no
    /// pages, so it needs this one number on its own.</summary>
    internal static int MoverMode => !Lightmap.Movers.V ? 0 : Lightmap.MoverTaps.V ? 1 : 2;

    /// <summary>The staging loop's one call per charted draw: a slot the bake has not seen enrols -- its key
    /// is computed against the settled static set and it either shares a landed rect, joins a rect's queue or
    /// takes a new one. Before the set settles nothing enrols (the slot is re-offered next frame).</summary>
    internal static void Enrol(int i, int vao, int item)
    {
        // the per-frame census of what viz 43 shows: a charted draw is baked, or unbaked for one of four reasons
        if (HasRecord(i)) _drewBaked++;
        else if (_slotRect[i] == -1) _drewNoRect++;
        else if (_slotRect[i] == -2) _drewRefused++;
        else if (_rects[_slotRect[i]].State == RState.Landed) _drewLandedUnbaked++;
        else _drewPending++;
        // a plan answer still due: a rect minted now refuses the whole plan (the sweep picks the slot up after)
        if (_slotRect[i] != -1 || !Enabled || SetHash == 0 || AreaAwaited) return;
        Enrol(i, vao, item, Baseline);
    }

    /// <summary>Enrol at a tier: the baseline from the sweep and the staging loop, a finer one from
    /// <see cref="RefineSweep"/>. The slot's record is left as it is -- a refining slot keeps reading its baseline
    /// rect until the fine one lands, and a slot falling back to its landed baseline takes it at once. When
    /// <paramref name="coarsenNew"/> is set (during <see cref="Rekey"/>), an unchanged key still keeps its existing
    /// fine rect, while a changed key far behind the player re-bakes at its current distance tier.</summary>
    private static void Enrol(int i, int vao, int item, int tier, bool coarsenNew = false)
    {
        if (!Surface.Of(i, vao, item, out Surface at)) return;
        if (_win.On && !InWindow(at.C, at.R, _win.C, Lightmap.Window.V)) return;
        int halved = tier + _areaHalve;
        (int rw, int rh, float s) = at.Size(halved);
        if (rw <= 0 || rh <= 0) { _slotRect[i] = -2; TouchEnrolEpoch(); return; }
        ulong key0 = BakeKey(at.Content, at.Model, at.C, at.R, at.Density), key = Halve(key0, halved);
        LogKeySample(at.Content, at.Model, at.C, at.R, key);
        int ri = RectOf(key0, tier);
        if (ri >= 0)
        {
            AttachSlot(i, ri);
            return;
        }
        if (coarsenNew && _win.On)
        {
            int distTier = Math.Min(Math.Max(tier, DesiredTier((at.C - _win.C).Length())), Baseline);
            if (distTier != tier)
            {
                tier = distTier;
                halved = tier + _areaHalve;
                (rw, rh, s) = at.Size(halved);
                if (rw <= 0 || rh <= 0) { _slotRect[i] = -2; TouchEnrolEpoch(); return; }
                key = Halve(key0, halved);
                ri = RectOf(key0, tier);
                if (ri >= 0)
                {
                    AttachSlot(i, ri);
                    return;
                }
            }
        }
        if (_free.Count == 0 && _rectN == MaxRects) { _slotRect[i] = -2; _refused++; TouchEnrolEpoch(); return; }
        ri = NewRect();
        _rects[ri] = new Rect { Key = key, Key0 = key0, Slot = i, Vao = vao, Item = item, Page = -1, W = rw, H = rh, S = s, C = at.C, R = at.R, State = RState.Packing, Content = at.Content, Halved = halved, Tier = tier };
        (_owners[ri] ??= new List<int>(2)).Clear();
        _owners[ri]!.Add(i);
        _byKey[key] = ri;
        _slotRect[i] = ri;
        TouchEnrolEpoch();
        if (_toPack.Count == 0) _round.From = _frame;
        _toPack.Add(ri); _newAt = _frame; if (_areaAdopted) _areaNew++;
        Enrolled(minted: true);
    }

    /// <summary>A charted surface where it stands: what its rect holds, and how large that is.</summary>
    private struct Surface
    {
        internal ulong Content;
        internal Matrix4x4 Model;
        internal Vector3 C; internal float R;
        internal int Density;
        private int _w, _h;
        private float _scale;

        /// <summary>The surface in slot <paramref name="i"/>. False = it has no chart, or no place.</summary>
        internal static bool Of(int i, int vao, int item, out Surface at)
        {
            at = default;
            if (!MeshChart.Atlas(vao, item, out at._w, out at._h, out at.Content, out Vector3 bmin, out Vector3 bmax)) return false;
            if (!AlloyRenderer.SlotPlacement(i, out _, out _, out at.Model)) return false;
            // the instance's world sphere off the CHART's bounds: the engine's part bbox is unpopulated on tile
            // parts (min == max), and a light reaches what the mesh actually spans
            at._scale = MathF.Max(new Vector3(at.Model.M11, at.Model.M12, at.Model.M13).Length(), 1e-3f);
            at.C = Vector3.Transform((bmin + bmax) * 0.5f, at.Model);
            at.R = (bmax - bmin).Length() * 0.5f * at._scale;
            at.Density = RectDensity(Lightmap.Density.V, FrameInputs.Interior, AlloyRenderer.TileSlot(i));
            return true;
        }

        /// <summary>The sides of its rect at the density halved so many times, and the texels of that to one of its chart.</summary>
        internal readonly (int W, int H, float S) Size(int halved)
        {
            float s = Density / MeshChart.AtlasTexelsPerUnit * _scale / (1 << halved);
            (int w, int h) = ((int)MathF.Ceiling(_w * s), (int)MathF.Ceiling(_h * s));
            if (w <= MaxRect && h <= MaxRect) return (w, h, s);
            s *= (float)MaxRect / Math.Max(w, h);
            return ((int)MathF.Ceiling(_w * s), (int)MathF.Ceiling(_h * s), s);
        }
    }

    private static void AttachSlot(int i, int ri)
    {
        _slotRect[i] = ri;
        TouchEnrolEpoch();
        (_owners[ri] ??= new List<int>(2)).Add(i);
        if (_rects[ri].Slot < 0) _rects[ri].Slot = i;
        if (_rects[ri].State == RState.Landed) WriteRecord(i, ri);
        if (_rects[ri].Adopted && !_rects[ri].Claimed) Claimed(ri);
        Enrolled(minted: false);   // CX-54: a standing rect is not an arrival -- see Enrolled
    }

    /// <summary>Slot <paramref name="i"/>'s record: its page (below 0 = none), its place on that, its scale and its four mover lights.</summary>
    private static ReadOnlySpan<float> RecordOf(int i) => _rec.AsSpan(i * RecFloats, RecFloats);

    /// <summary>Does slot <paramref name="i"/>'s record name a page?</summary>
    private static bool HasRecord(int i) => RecordOf(i)[0] >= 0f;

    /// <summary>Diagnostic: does this slot have a baked lightmap record? A class-1 part with none is
    /// lit by nothing if the live loop also passes it over, which is what a black tile looks like.</summary>
    internal static bool HasRecordForSelfCheck(int i)
        => (uint)i < (uint)_slotRect.Length && HasRecord(i);

    /// <summary>Gives slot <paramref name="i"/> a baked record of no rect, as one that enrolled and landed has.</summary>
    internal static void RecordForCheck(int i) => SetRecord(i, 0f, 0f, 0f, 1f, Pick.None);

    /// <summary>A slot was vacated (or the table wiped): its record reads unbaked from the next upload.</summary>
    internal static void Vacate(int i)
    {
        if ((uint)i >= (uint)_slotRect.Length) return;
        int ri = _slotRect[i];
        _slotRect[i] = -1;
        if (ri != -1) TouchEnrolEpoch();
        if (ri >= 0) Disown(ri, i);
        if (HasRecord(i)) SetRecord(i, -1f, 0f, 0f, 0f, Pick.None);
    }

    /// <summary>Retire a queued rect that cannot be drawn: its readers forget it and enrol again next frame.</summary>
    private static void Drop(int ri)
    {
        _pending--; _refused++;
        var o = _owners[ri];
        if (o != null && o.Count > 0) { for (int k = 0; k < o.Count; k++) _slotRect[o[k]] = -1; o.Clear(); TouchEnrolEpoch(); }
        Kill(ri);
    }

    /// <summary>A rect is dead: unkeyed, unowned, its place and its entry free. The owners are the caller's to re-point, and so
    /// are the records that name it.</summary>
    private static void Kill(int ri)
    {
        ref Rect r = ref _rects[ri];
        Unplace(ref r);
        r.State = RState.PastCap; r.Slot = -1;
        _byKey.Remove(r.Key);
        _free.Push(ri);
        _queue.Gen++;
    }

    private static void Disown(int ri, int i)
    {
        var o = _owners[ri];
        if (o != null) o.Remove(i);
        if (_rects[ri].Slot == i) _rects[ri].Slot = o != null && o.Count > 0 ? o[0] : -1;
    }

    /// <summary>The bake key: the chart, the density, the placement at 1 cm / 1e-3, the touching static lights
    /// and the shadow look. The placement is the record's matrix AND the world centre: a tile part's vertices
    /// sit in world space under an identity matrix, so without the centre every placement of one tile model
    /// would share a bake as well as a chart.</summary>
    private static ulong BakeKey(ulong content, in Matrix4x4 m, Vector3 c, float r, int density)
    {
        ulong h = Mix(FnvOffset, (long)content);
        h = Mix(h, density);
        h = Mix(h, Q(c.X, 0.01f)); h = Mix(h, Q(c.Y, 0.01f)); h = Mix(h, Q(c.Z, 0.01f));
        h = Mix(h, Q(m.M41, 0.01f)); h = Mix(h, Q(m.M42, 0.01f)); h = Mix(h, Q(m.M43, 0.01f));
        h = Mix(h, Q(m.M11, 1e-3f)); h = Mix(h, Q(m.M12, 1e-3f)); h = Mix(h, Q(m.M13, 1e-3f));
        h = Mix(h, Q(m.M21, 1e-3f)); h = Mix(h, Q(m.M22, 1e-3f)); h = Mix(h, Q(m.M23, 1e-3f));
        h = Mix(h, Q(m.M31, 1e-3f)); h = Mix(h, Q(m.M32, 1e-3f)); h = Mix(h, Q(m.M33, 1e-3f));
        h = Mix(h, (long)TouchingLights(c, r));
        return Mix(h, (long)ShadowLook());
    }

    /// <summary>Bumped whenever the baked texel payload or bake-time shadow filtering changes.</summary>
    private const long BakeLookVersion = 5;

    /// <summary>Every dial the bake stage reads: a change to any of them is a different look, so a different key.</summary>
    private static ulong ShadowLook()
    {
        ulong h = Mix(FnvOffset, BakeLookVersion);
        h = Mix(h, VramLadder.CubeNamed);
        // the floor KNOB, not AlloyLights.ShadowFloor: that is the knob scaled by the area ambient, which
        // drifts -- keyed at 1e-3 it moved every session's keys off the last one's files (0 of 7426 hit, run 7)
        h = Mix(h, Q(AlloyLights.ShadowSoft, 0.01f)); h = Mix(h, Q(Shadows.Floor.V, 1e-3f));
        h = Mix(h, Q(AlloyLights.ShadowNearWorld, 0.01f)); h = Mix(h, Q(AlloyLights.ShadowSource, 1e-3f));
        h = Mix(h, Q(Lightmap.Gi.V, 1e-2f));
        Vector2 at = AlloyLights.Atten;
        h = Mix(h, Q(at.X, 1e-3f)); h = Mix(h, Q(at.Y, 1e-3f));
        h = Mix(h, Q(Lighting.Gain.V, 1e-3f)); h = Mix(h, Q(Lighting.Radius.V, 1e-3f)); h = Mix(h, Q(Lighting.Falloff.V, 1e-3f));
        h = Mix(h, Q(Lighting.Hot.V, 1e-3f)); h = Mix(h, Q(Lighting.HotSize.V, 1e-3f));
        h = Mix(h, Q(Lighting.Wrap.V, 1e-3f)); h = Mix(h, Q(Lighting.WrapNdl.V, 1e-3f)); h = Mix(h, Q(Lighting.Sss.V, 1e-3f));
        h = Mix(h, Q(AlloyLights.ReachUniform, 1e-3f));
        return h;
    }

    /// <summary>Slot <paramref name="i"/>'s record from here on: a place on a page and the rect it is of, or none.</summary>
    private static void SetRecord(int i, float page, float x, float y, float s, Pick pick, int ri = -1)
    {
        if (_recRect[i] >= 0) _rects[_recRect[i]].Records--;
        if (ri >= 0) _rects[ri].Records++;
        _recRect[i] = ri;
        int o = i * RecFloats;
        _rec[o] = page; _rec[o + 1] = x; _rec[o + 2] = y; _rec[o + 3] = s;
        _rec[o + 4] = pick.L0; _rec[o + 5] = pick.L1; _rec[o + 6] = pick.L2; _rec[o + 7] = pick.L3;
        TouchEnrolEpoch();
        if (i < _dirtyLo) _dirtyLo = i;
        if (i > _dirtyHi) _dirtyHi = i;
    }

    private static void WriteRecord(int i, int ri)
    {
        ref Rect r = ref _rects[ri];
        SetRecord(i, r.Page, r.X, r.Y, r.S, PickOf(r.C, r.R), ri);
    }

    /// <summary>A rect's four mover lights (<see cref="PickLights"/>), by value.</summary>
    private struct Pick
    {
        internal int L0, L1, L2, L3;
        internal static readonly Pick None = new() { L0 = -1, L1 = -1, L2 = -1, L3 = -1 };
        internal readonly int ChannelOf(int l) => l == L0 ? 0 : l == L1 ? 1 : l == L2 ? 2 : l == L3 ? 3 : Channels;
    }

    private static Pick PickOf(Vector3 c, float r)
    {
        Span<int> p = stackalloc int[Channels];
        PickLights(c, r, p);
        return new Pick { L0 = p[0], L1 = p[1], L2 = p[2], L3 = p[3] };
    }

    /// <summary>A rect landed: every slot reading it takes the page.</summary>
    private static void Land(int ri, bool hit)
    {
        _rects[ri].State = RState.Landed;
        _rects[ri].Alone = _rects[ri].Tier < Baseline;
        TouchEnrolEpoch();
        _landed++; if (hit) _landedHits++;
        if (Held && _firstLandT == 0) _firstLandT = Stopwatch.GetTimestamp();
        var o = _owners[ri];
        if (o != null) for (int k = 0; k < o.Count; k++) WriteRecord(o[k], ri);
    }

    private static void UploadRecords()
    {
        VkUploadRecords();
    }

    /// <summary>One fenced PBO readback of a block-aligned page region and the rects it holds:
    /// <paramref name="rects"/> becomes the blob's table at the collect. A page bake reads what it just encoded;
    /// <see cref="AreaSnap"/> reads a resident page back whole, off the same one-at-a-time fence.</summary>
    private static void QueueReadback(int page, int x0, int y0, int w, int h, List<int> rects)
    {
        if (RustHost.P18PassLightLmValidateReadbackBytes(w, h) <= 0 || rects.Count == 0) return;
        VkQueueReadback(page, x0, y0, w, h);
        if (!_vkb.ReadQueued) return;
        _ux0 = x0; _uy0 = y0; _uw = w; _uh = h; _uPage = page;
        _pendingRead.Clear(); _pendingRead.AddRange(rects);
    }

    private static long _uDone;
    private static int _uBuf;
    /// <summary>No readback is in flight at all: no fence pending, no copy still draining the map, and no
    /// landing stashed behind one.</summary>
    private static bool ReadbackIdle => !Fenced && !Draining && _defW == 0;

    /// <summary>A page landed while a readback was still draining: its region waits here and is queued the
    /// moment the PBO is free, so the slicing never turns a landing into a cache miss. One slot -- a second
    /// landing inside one window drops the older stash, counted uncached as it would have been before.</summary>
    private static int _defPage, _defX0, _defY0, _defW, _defH;
    private static readonly List<int> _defRects = new();

    private static void StashReadback(int page, int x0, int y0, int w, int h, List<int> rects)
    {
        if (_defW > 0) _uncached += _defRects.Count;
        _defPage = page; _defX0 = x0; _defY0 = y0; _defW = w; _defH = h;
        _defRects.Clear(); _defRects.AddRange(rects);
    }

    /// <summary>Drop the stashed rects that no longer describe the pixels the stash would read -- one the pack
    /// has killed, re-landed or moved to another page -- and count them uncached; returns what is left.
    /// Without this a blob carries the NEW tenant's key over the OLD tenant's pixels, which the next session
    /// adopts as a bake: a permanently wrong-lit surface. <see cref="GiveUp"/> is the live path.</summary>
    private static int StashValid()
    {
        for (int k = _defRects.Count - 1; k >= 0; k--)
        {
            int ri = _defRects[k];
            if ((uint)ri < (uint)_rectN && _rects[ri].Page == _defPage && _rects[ri].State == RState.Landed) continue;
            _defRects.RemoveAt(k); _uncached++;
        }
        return _defRects.Count;
    }

    /// <summary>Queue the stashed landing now the PBO is free, of the rects that still hold their place on the
    /// page (<see cref="StashValid"/>).</summary>
    private static void IssueStashed()
    {
        if (_defW == 0 || Fenced || Draining) return;
        if (StashValid() == 0) { _defW = 0; return; }
        QueueReadback(_defPage, _defX0, _defY0, _defW, _defH, _defRects);
        if (!Fenced) _uncached += _defRects.Count;
        _defW = 0; _defRects.Clear();
    }

    /// <summary>A landed readback's copy-out, one slice a frame, until the last slice hands it to the cache thread.</summary>
    private static void CollectReadback()
    {
        if (Draining) CopySlice();
    }

    /// <summary>A fenced readback's submit finished: it is copied out over as many frames as its slice budget takes,
    /// into a free ring buffer, or dropped as uncached when every one is busy.</summary>
    private static void StartCopyOut()
    {
        _vkb.ReadQueued = false;
        long total = (long)_uw * _uh * TexelBytes;
        int b = -1;
        for (int i = 0; i < ReadBufs && b < 0; i++) if (_cache.Busy[i] == 0) b = i;
        if (b < 0) { _uncached += _pendingRead.Count; _pendingRead.Clear(); _uSnap = false; return; }
        // uninitialized: zeroing an array whose every byte is about to be overwritten is pure cost. NOT pinned
        // -- these grow to 48 MiB and the pinned heap is never compacted, so four of them growing in place
        // would leave holes there for the session.
        if (_readBufs[b] == null || _readBufs[b]!.Length < total)
            _readBufs[b] = GC.AllocateUninitializedArray<byte>((int)Math.Max(total, 1 << 20));
        _vkb.Draining = true; _uDone = 0; _uBuf = b;
    }

    /// <summary>A quiet moment after a load: the readback ring's idle arrays go, each up to a page's bytes. The next
    /// landing allocates its own again.</summary>
    internal static void ReleaseIdleReads()
    {
        _cache.ReleaseIdle();
        if (_vkb.ReadQueued || _vkb.Draining) return;
        for (int i = 0; i < ReadBufs; i++) if (_cache.Busy[i] == 0) _readBufs[i] = null!;
    }

    /// <summary>Pure: how far a sliced copy stands after one slice -- never past the total.</summary>
    private static long SliceEnd(long done, long total, long per) => RustHost.P18PassLightLmSliceEnd(done, total, per);

    /// <summary>One frame's share of a copy: the budget, whatever the union's size. Under the hold the backdrop
    /// hides a far bigger one.</summary>
    private static long CopyPer(bool hold) => RustHost.P18PassLightLmCopyPer(hold);

    /// <summary>One frame's slice of the open map's copy; the last one unmaps and files the blob.</summary>
    private static void CopySlice()
    {
        long total = (long)_uw * _uh * TexelBytes;
        long end = SliceEnd(_uDone, total, CopyPer(Hold));
        if (!VkReadSlice(_uDone, end)) { _vkb.Draining = false; _uncached += _pendingRead.Count; _pendingRead.Clear(); _uSnap = false; return; }
        _uDone = end;
        if (_uDone < total) return;
        _vkb.Draining = false;
        var table = new BakeCache.Entry[_pendingRead.Count];   // cold: one per page bake
        for (int k = 0; k < _pendingRead.Count; k++)
        {
            ref Rect r = ref _rects[_pendingRead[k]];
            table[k] = new BakeCache.Entry { Key = r.Key, X = r.X - _ux0, Y = r.Y - _uy0, W = r.W, H = r.H };
            r.Unioned = true;
        }
        AreaUnionBaked(_cache.Save(_readBufs[_uBuf]!, _uBuf, _uPage, _ux0, _uy0, _uw, _uh, table), _uPage, _ux0, _uy0, _uw, _uh);
        _pendingRead.Clear(); _uSnap = false;
    }

    /// <summary>The map and the stash go with the pages: a copy in flight and a landing waiting behind it are
    /// both abandoned, and their rects go uncached.</summary>
    private static void AbortReadback()
    {
        if (_defW > 0) { _uncached += _defRects.Count; _defW = 0; _defRects.Clear(); }
        if (!Draining) return;
        _vkb.Draining = false; _uDone = 0; _uncached += _pendingRead.Count;
    }

    /// <summary>Once per area: every term of the key, so two sessions' logs say which one moved when the
    /// second misses the first's files. The rect sampled is the LOWEST key of the area, not the first one
    /// enrolled -- enrolment order moves with a streamed texture, so two runs sampled different rects and the
    /// A/B could not tell a moved key term from a moved sample. Held until the hold's close.</summary>
    private static bool _keyReported;
    private static bool _keyHave;
    private static ulong _keyContent, _keyKey;
    private static Matrix4x4 _keyM;
    private static Vector3 _keyC;
    private static float _keyR;

    /// <summary>Whether <paramref name="key"/> replaces the area's sample. Pure: first one in, then strictly
    /// lower keys.</summary>
    private static bool KeySampleBeats(bool have, ulong held, ulong key) => RustHost.P18PassLightLmKeySampleBeats(have, held, key);

    private static void LogKeySample(ulong content, in Matrix4x4 m, Vector3 c, float r, ulong key)
    {
        if (_keyReported || !KeySampleBeats(_keyHave, _keyKey, key)) return;
        _keyHave = true;
        _keyContent = content; _keyM = m; _keyC = c; _keyR = r; _keyKey = key;
    }

    /// <summary>Emit the area's key sample, once. Called at the hold's close and again on the world edge, so a
    /// run with the hold off still writes the line.</summary>
    private static void FlushKeySample()
    {
        if (_keyReported || !_keyHave) return;
        _keyReported = true;
        Vector3 c = _keyC; float r = _keyR;
        int n = 0; for (int i = 0; i < _setN; i++) if (Touches(i, c, r)) n++;
        Vector2 at = AlloyLights.Atten;
        _log?.Info($"LightmapBake: key sample (lowest key of the area) -- content {_keyContent:x16} at ({c.X:F2},{c.Y:F2},{c.Z:F2}) r {r:F2} m41 ({_keyM.M41:F2},{_keyM.M42:F2},{_keyM.M43:F2}) density {Lightmap.Density.V}"
                   + $" touching {n} of {_setN} static lights = {TouchingLights(c, r):x16}, look {ShadowLook():x16} (cube {VramLadder.CubeNamed}, soft {AlloyLights.ShadowSoft:F3}, floor {AlloyLights.ShadowFloor:F4}, near {AlloyLights.ShadowNearWorld:F3}, atten {at.X:F4}/{at.Y:F4}, reach {AlloyLights.ReachUniform:F3})"
                   + $" -> key {_keyKey:x16}");
    }

    /// <summary>Cache answers: a hit's cell is uploaded straight out of its blob's union (C row-strided, A and B
    /// a block row a call) into the resident pages at the packed offset and lands; a miss queues the rect.
    /// Hits uploaded per frame, in bytes: 1282 re-keyed rects answered in one frame was a 795 ms frame of
    /// TexSubImage3D (run 21). Under the hold the backdrop hides the hitch, so a page lands in four frames.</summary>
    private const long AdoptBytesPerFrame = 8L << 20, HoldAdoptBytesPerFrame = 32L << 20;
    private const double AdoptBudgetMs = 2.0;
    private static void Adopt()
    {
        if (_vkb.PagesClearFrame) return;
        long uploaded = 0, budget = Hold ? HoldAdoptBytesPerFrame : AdoptBytesPerFrame;
        long t0 = Held ? Stopwatch.GetTimestamp() : 0;
        long deadline = Hold ? long.MaxValue : Stopwatch.GetTimestamp() + (long)(AdoptBudgetMs * Stopwatch.Frequency / 1000.0);
        int adopted = 0;
        while (uploaded < budget && (adopted == 0 || Stopwatch.GetTimestamp() < deadline)
               && _cache.TryTake(out int ri, out ulong key, out BakeCache.UnionBuf? union, out int x, out int y, out int uw, out int uh))
        {
            try
            {
                StampProbe();
                // the key guards a stale answer: a Revoke between the probe and the answer re-numbers the rects
                if (ri >= _rectN || _rects[ri].State != RState.Probing || _rects[ri].Key != key) continue;
                ref Rect r = ref _rects[ri];
                if (union == null) { Queue(ri); continue; }
                CellOf(r, out int cx, out int cy, out int cw, out int ch);
                if (r.Page >= Layers && !VkEnsurePages(r.Page + 1, exact: false)) { Queue(ri); continue; }
                int ux = x - Gutter, uy = y - Gutter;
                uploaded += (long)cw * ch * TexelBytes;
                VkUpload(union.Span, r.Page, cx, cy, cw, ch, ux, uy, uw, uh);
                Land(ri, true); _pending--; adopted++;
            }
            finally { union?.Release(); }
        }
        if (t0 != 0) StampAdopt(Stopwatch.GetTimestamp() - t0, adopted, uploaded, uploaded >= budget);
    }

    /// <summary>The world edge: every rect, record and page assignment describes an area that is gone. The
    /// GL names stay (the pages are re-packed from zero), the cache thread's queue is drained.</summary>
    internal static void Revoke() => Revoke(keepPages: false);

    /// <summary>As <see cref="Revoke()"/>. With <paramref name="keepPages"/> the same area is baked again at once, and a card short of
    /// memory may not give the pages a second time.</summary>
    private static void Revoke(bool keepPages)
    {
        DropHold();
        FlushKeySample();
        // CX-56: the last chance to write this area's plan. The hold's release writes it when there is a hold;
        // with lightmap.hold 0, or after a skip the background bake then finished, this edge is the only one.
        AreaWrite(BaselineIn);
        AreaForget();
        _areaHalve = 0;
        Repack();
        if (_areaEdge && _vkb.Layers > 0) _vkb.AreaEdgeHeldMib = (long)_vkb.Layers * PageMiB;
        if (_vkb.Layers > 0 && !keepPages) VkFreePages();
        _vkb.PoolWaits = false;   // the next area asks for its own pages at once, whatever the last one was refused
        _landed = _landedHits = _refused = _pastCap = _bakeSkips = _uncached = 0; _pageMs = 0; _pageMsN = 0;
        _logLeft = LogCap; _knownLogged = false; _keyReported = false; _keyHave = false; _keyKey = 0;
        // CX-56: _loadArmed is deliberately untouched -- it says the CURRENT area's lights are all spawned,
        // which a revoke does not change, so the set this reopens re-closes on the very next walk.
        SetHash = 0; _setN = 0; _stN = 0; _seen.Clear(); _seenPtr.Clear(); Reopen(); _rekeyPending = false;
    }

    /// <summary>The context is gone: forget every name; the next frame rebuilds and re-packs.</summary>
    internal static void ContextLost()
    {
        AbortReadback();   // the copy in flight is abandoned, but its rects still count
        _down.Forget();
        Revoke();
    }

    internal static string Describe()
        => !Lightmap.G.Master!.V ? "" : _noLoadEdge ? "bake OFF: CNWCArea::LoadArea did not resolve, so nothing can close the static set"
         : _down.Failed ? $"bake FAILED: {_down.Reason}"
         : (LoadRefusals > 0 ? $"bake: {LoadRefusals} area load(s) the engine refused; " : "bake: ")
           + $"pages {PagesUsed}/{Layers}, {_landed} rects landed ({_landedHits} from cache), {_pending} pending, {_pastCap} past the cap; "
           + $"static lights {CensusStatic} dynamic {CensusDynamic}";

    /// <summary>One clause of the Alloy period line.</summary>
    internal static string Stats(int frames)
    {
        if (!Enabled || (_rectN == 0 && CensusStatic == 0)) { PhaseReset(); return ""; }
        frames = Math.Max(frames, 1);
        string s = $"lightmap pages {PagesUsed}/{Layers}, bakes {_landed} landed ({_landedHits} cached) / {_pending} pending / {_refused + _pastCap} refused"
                   + (_pastCap > 0 ? $" ({_pastCap} past the cap)" : "") + (Shown || _landed == 0 ? "" : ", the area NOT shown baked yet") + $", static {CensusStatic} of {CensusStatic + CensusDynamic} lights skipped on baked surfaces"
                   + (_pageMsN > 0 ? $", {_pageMs / _pageMsN:F0} ms wall per page" : "")
                   + (_bakeSkips > 0 ? $", {_bakeSkips} steps skipped (no gather)" : "")
                   + (_cache.Stale > 0 ? $", {_cache.Stale} stale bake blobs dropped" : "")
                   + (_uncached > 0 ? $", {_uncached} landed uncached (readback busy)" : "")
                   + TierStats()
                   + $", charted draws/frame {_drewBaked / frames} baked / {_drewNoRect / frames} no rect / {_drewPending / frames} pending / {_drewRefused / frames} refused"
                   + (_drewLandedUnbaked > 0 ? $" / {_drewLandedUnbaked / frames} LANDED BUT UNBAKED" : "")
                   + $", census static {CensusStatic} dynamic {CensusDynamic}"
                   + $", alloc bake {_allocRun >> 20} MiB / cache thread {_cache.Allocated >> 20} MiB" 
                   + (_areaKey != 0 ? $", area cache {(_areaAdopted ? "hit" : "miss")} ({_areaAdoptedRects} adopted, {_areaNew} new)" : "")
                   + (_areaKeyless + _areaLate + _areaDrift > 0 ? $", area cache refused {_areaKeyless} keyless / {_areaLate} late / {_areaDrift} drifted" : "")
                   + (_areaSnapped + _areaSnapLost + _areaSnapCapped > 0 ? $", area plan pages read back whole {_areaSnapped} ({_areaSnapLost} lost to the edge, {_areaSnapCapped} plan(s) past the union cap)" : "")
                   + PhaseStats()
                   + (_cslEdges > 0 ? $", {_cslEdges} ComputeStaticLighting edges" : "");
        _drewBaked = _drewNoRect = _drewRefused = _drewPending = _drewLandedUnbaked = 0;
        _bakeSkips = 0; _allocRun = 0; _evicted = _turn.TurnedAway = 0; _cache.Allocated = 0; _cslEdges = 0; _bakeSteps = 0; _pageMs = 0; _pageMsN = 0;
        return s;
    }

    /// <summary>Landed rects per tier, and those the pool had no room for. Cold: once a period.</summary>
    private static string TierStats()
    {
        if (Baseline == 0) return "";
        Span<int> per = stackalloc int[MaxTiers]; per.Clear();
        for (int ri = 0; ri < _rectN; ri++) if (_rects[ri].State == RState.Landed) per[_rects[ri].Tier]++;
        var sb = new System.Text.StringBuilder(", tiers");
        for (int t = 0; t <= Baseline; t++) sb.Append(t == 0 ? " " : " / ").Append(per[t]);
        sb.Append(" rects landed");
        if (_evicted > 0) sb.Append($", {_evicted} evicted");
        if (_turn.TurnedAway > 0) sb.Append($", {_turn.TurnedAway} of detail turned away");
        return sb.ToString();
    }

}
