using System;
using System.Diagnostics;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Engine;
using CX.Framework;
using CX.Graphics;

namespace CX.Alloy;

/// <summary>Footsteps on snow, soft terrain surfaces (terrain snow, sand, dirt, mud), and <c>CxFootprints</c>-forced
/// materials, plus splashes off rain-wet ground. Prints go into one world-tiling RGBA32F texture the CPU stamps into
/// with packed tile/kind tags and foot world height; splashes ride the rain-splash draw, gated on the GPU by the area
/// wetness map. ponytail: hook and draw share these arrays with no fence -- double-buffer if a render thread ever starts.</summary>
internal static unsafe partial class Weather
{
    /// <summary>Surface kind packed into <see cref="TrackTexel.Tag"/> (bits 20..22); matches <c>CX_TRACK_*</c> in <c>cx_wx_track.glsl</c>.</summary>
    internal enum PrintKind : byte
    {
        WeatherSnow = 0,
        Snow = 1,
        Sand = 2,
        Dirt = 3,
        Mud = 4,
        None = 255,
    }

    /// <summary>Texels across the track texture, and the metres it repeats over: 1.25 cm a texel. Pinned to
    /// <c>cx_wx_track</c>'s CX_TRACK_SIZE / CX_TRACK_PERIOD_M (<see cref="TrackSelfCheck"/>).</summary>
    internal const int TrackSize = 1024;
    internal const float TrackPeriodM = 12.8f;
    /// <summary>Bit-packing constants for <see cref="TrackTexel.Tag"/>, pinned to <c>cx_wx_track.glsl</c>.</summary>
    internal const int TrackTileBias = 512, TrackTileMask = 1023, TrackKindShift = 20, TrackKindMask = 7;
    /// <summary>Vertical tolerance (metres) between a fragment and a stamped foot height; pinned to <c>CX_TRACK_Z_TOL</c>.</summary>
    internal const float TrackZTol = 0.75f;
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
    /// <summary>The world box of prints pressed close together in time, first to last.</summary>
    private struct PrintBound
    {
        public float MinX, MinY, MaxX, MaxY, FirstAt, LastAt;
    }

    /// <summary>The world boxes of the prints still showing, merged by when they were pressed: a ring in the order of one
    /// clock. A print lasts <c>life</c> of that clock.</summary>
    private sealed class PrintBounds
    {
        public const int Cap = 64;
        public readonly PrintBound[] Ring = new PrintBound[Cap];
        public int Head, Count;
        /// <summary>When the newest print was pressed.</summary>
        public float Last = float.NegativeInfinity;

        /// <summary>Takes a new print's box in, one within <paramref name="minSpan"/> or a 48th of a life of the newest box's
        /// first joining it. Allocates nothing.</summary>
        public void Record(float minX, float minY, float maxX, float maxY, float now, float life, float minSpan)
        {
            Last = float.IsFinite(Last) ? MathF.Max(Last, now) : now;
            while (Count > 0)
            {
                ref readonly PrintBound head = ref Ring[Head];
                if (now < head.LastAt || now - head.LastAt < life) break;
                Head = (Head + 1) % Cap;
                Count--;
            }
            float span = MathF.Max(life * (1f / 48f), minSpan);
            if (Count > 0)
            {
                ref PrintBound tail = ref Ring[(Head + Count - 1) % Cap];
                if (now >= tail.FirstAt && now - tail.FirstAt < span)
                {
                    tail.MinX = MathF.Min(tail.MinX, minX);
                    tail.MinY = MathF.Min(tail.MinY, minY);
                    tail.MaxX = MathF.Max(tail.MaxX, maxX);
                    tail.MaxY = MathF.Max(tail.MaxY, maxY);
                    if (now > tail.LastAt) tail.LastAt = now;
                    return;
                }
            }
            if (Count == Cap)
            {
                int nextHead = (Head + 1) % Cap;
                ref readonly PrintBound old = ref Ring[Head];
                ref PrintBound dst = ref Ring[nextHead];
                dst.MinX = MathF.Min(dst.MinX, old.MinX);
                dst.MinY = MathF.Min(dst.MinY, old.MinY);
                dst.MaxX = MathF.Max(dst.MaxX, old.MaxX);
                dst.MaxY = MathF.Max(dst.MaxY, old.MaxY);
                dst.FirstAt = MathF.Min(dst.FirstAt, old.FirstAt);
                dst.LastAt = MathF.Max(dst.LastAt, old.LastAt);
                Head = nextHead;
                Count--;
            }
            Ring[(Head + Count) % Cap] = new PrintBound
            {
                MinX = minX, MinY = minY, MaxX = maxX, MaxY = maxY,
                FirstAt = now, LastAt = now,
            };
            Count++;
        }

        /// <summary>Whether any print still shows at <paramref name="now"/>.</summary>
        public bool Live(float now, float life) => float.IsFinite(Last) && now >= Last && now - Last < life;

        /// <summary>Widens <paramref name="box"/> (min xy, max xy) by every box whose prints still show.</summary>
        public void Widen(ref Vector4 box, float now, float life)
        {
            for (int i = 0; i < Count; i++)
            {
                ref readonly PrintBound b = ref Ring[(Head + i) % Cap];
                if (now < b.FirstAt || now - b.LastAt >= life) continue;
                box = new(MathF.Min(box.X, b.MinX), MathF.Min(box.Y, b.MinY), MathF.Max(box.Z, b.MaxX), MathF.Max(box.W, b.MaxY));
            }
        }

        public void Reset()
        {
            Last = float.NegativeInfinity;
            Head = Count = 0;
        }
    }

    /// <summary>Which foot each recent creature put down last, when and where, direct-mapped by id: a bucket that
    /// changes hands restarts its parity rather than sharing it. And the prints that still show: those in soft ground go by
    /// <see cref="TrackNow"/>, those in lying snow by <see cref="SnowFill"/>.</summary>
    private sealed class FootSideState
    {
        public readonly uint[] Id = new uint[SideBuckets];
        public readonly float[] At = new float[SideBuckets];
        public readonly Vector2[] Pos = new Vector2[SideBuckets];
        public ulong Bits;
        public readonly PrintBounds Ground = new(), Snow = new();
        /// <summary>How many times over the snow fallen on this area's prints would have filled one: the clock prints in
        /// lying snow are stamped in. It stands still while no snow falls.</summary>
        public double SnowFill;

        /// <summary>Clears recorded footfalls and print bounds in place without allocating on the weather hook path.</summary>
        public void Reset()
        {
            Array.Clear(Id);
            Array.Clear(At);
            Array.Clear(Pos);
            Bits = 0;
            Ground.Reset();
            Snow.Reset();
            SnowFill = 0.0;
        }
    }
    private static FootSideState _side = new();
    private const int SideBuckets = 64;
    /// <summary>Seconds under which a creature's second footstep is the same footfall: the stock walk and run carry
    /// each <c>snd_footstep</c> event twice at one time, and a sprint steps every ~0.25 s.</summary>
    private const float SameStepSec = 0.12f;
    /// <summary>Seconds past which two steps are not one walk, so the ground between them gives no pace.</summary>
    private const float StrideMaxSec = 1.5f;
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
        Tracks = G.Toggle("tracks", "Footprints", true, Tier.Advanced,
                          help: "Presses footprints into snow, sand, dirt, and mud where creatures walk, which gradually fade over time.").AllowServer();
        FootSplash = G.Slider("footsplash", "Footstep splashes", 0f, 1f, 0.05f, 0.8f, tier: Tier.Advanced,
                              help: "Kicks up water splashes when creatures step through rain-wet ground or puddles. 0 turns splashes off.").AllowServer();
        G.Section("");
        TrackFill = G.Slider("trackfill", "Footprint refill time", 10f, 1800f, 10f, 240f, "s", Tier.ChatOnly,
                             help: "Seconds a footprint in sand, dirt or mud takes to fade. Footprints in lying snow fill in this time under the heaviest snowfall, slower in lighter snow, and stay when none falls until the snow melts.").AllowServer();
    }

    /// <summary>Seconds since the area edge: the clock prints and foot splashes are stamped in.</summary>
    private static float TrackNow => HeldInputs.S.TrackNow > 0f ? HeldInputs.S.TrackNow : (float)((Stopwatch.GetTimestamp() - _trackEpoch) / (double)Stopwatch.Frequency);

    /// <summary>Per-row <c>surfacemat.2da</c> footprint classification cache, keyed by the live <c>C2DA*</c> pointer
    /// so custom module tables are honoured with zero per-footstep allocations.</summary>
    private sealed class SurfaceMatCacheState
    {
        public const int Cap = 64;
        public IntPtr Table, ColLabel, ColName, ColSound;
        public readonly byte[] Known = new byte[Cap];
        public readonly PrintKind[] Kind = new PrintKind[Cap];

        public void Reset(IntPtr table)
        {
            Table = table;
            Array.Clear(Known);
        }
    }
    private static readonly SurfaceMatCacheState _surfCache = new();

    /// <summary>Classify a <c>surfacemat.2da</c> row from its <c>Label</c>, <c>Name</c> and <c>Sound</c> text.</summary>
    internal static PrintKind ClassifySurfaceText(ReadOnlySpan<char> label, ReadOnlySpan<char> name, ReadOnlySpan<char> sound)
        => (PrintKind)RustHost.P18EnvTrackClassifySurfaceText(label, name, sound);

    /// <summary>Stock <c>surfacemat.2da</c> fallback used only when the live 2DA table is unreachable.</summary>
    private static PrintKind StockSurfacePrintKind(int surface)
        => (PrintKind)RustHost.P18EnvTrackStockSurfaceKind(surface);

    /// <summary>Footprint kind for <c>surfacemat.2da</c> row <paramref name="surface"/>, read from the live table when
    /// reachable (cached per row, zero allocation) so custom <c>surfacemat.2da</c> layouts never conflict.</summary>
    internal static PrintKind SurfacePrintKind(int surface)
    {
        if (surface < 0) return PrintKind.None;
        IntPtr tables = _wetArmed ? StepTables() : IntPtr.Zero;
        IntPtr surf2da = tables == IntPtr.Zero || EngineLayout.TwoDimSurfaceMat == 0 ? IntPtr.Zero : new CTwoDimArrays(tables).SurfaceMat;
        if (surf2da == IntPtr.Zero) return StockSurfacePrintKind(surface);
        if (_surfCache.Table != surf2da) _surfCache.Reset(surf2da);
        if ((uint)surface < SurfaceMatCacheState.Cap && _surfCache.Known[surface] != 0)
            return _surfCache.Kind[surface];
        Span<char> lblBuf = stackalloc char[64], nameBuf = stackalloc char[64], sndBuf = stackalloc char[16];
        int nLbl = ReadCellChars(surf2da, surface, _surfCache.ColLabel, lblBuf);
        int nName = ReadCellChars(surf2da, surface, _surfCache.ColName, nameBuf);
        int nSnd = ReadCellChars(surf2da, surface, _surfCache.ColSound, sndBuf);
        PrintKind kind = ClassifySurfaceText(lblBuf[..nLbl], nameBuf[..nName], sndBuf[..nSnd]);
        if ((uint)surface < SurfaceMatCacheState.Cap)
        {
            _surfCache.Kind[surface] = kind;
            _surfCache.Known[surface] = 1;
        }
        return kind;
    }

    /// <summary>Resolve which footprint kind (if any) a footfall stamps, combining material <c>CxFootprints</c>
    /// overrides, lying weather snow, and soft <c>surfacemat.2da</c> terrain surfaces.</summary>
    internal static PrintKind ResolvePrintKind(bool open, int surface, FootprintMode mtrOverride)
    {
        if (mtrOverride == FootprintMode.Off) return PrintKind.None;
        bool weatherSnow = !_off && Enabled.V && open && _snow > TrackMinSnow && SnowStrength.V > 0f;
        PrintKind surfKind = SurfacePrintKind(surface);
        return (PrintKind)RustHost.P18EnvTrackResolvePrintKind(weatherSnow, (byte)surfKind, (byte)mtrOverride);
    }

    /// <summary>Walkmesh surface row directly under <paramref name="footPos"/>, or <paramref name="fallback"/> when no
    /// live area is attached (self-checks).</summary>
    internal static int SurfaceAt(IntPtr areaPtr, Vector3 footPos, int fallback)
    {
        if (areaPtr == IntPtr.Zero || !_wetArmed) return fallback;
        Vec3 v = new() { X = footPos.X, Y = footPos.Y, Z = footPos.Z };
        return EngineFn.AreaGetSurfaceMaterial(areaPtr, VectorArg.Of(&v));
    }

    /// <summary>A foot coming down at a creature at <paramref name="p"/> facing <paramref name="facing"/>: a print on
    /// lying snow, soft ground, or a <c>CxFootprints</c>-forced material, and a splash while rain-wet under open sky.
    /// Split from the engine read so self-checks can drive it directly.</summary>
    private static void FootDown(Vector3 p, Vector2 facing, uint id, float now, bool open, in PrintShape shape,
                                 int surface = -1, IntPtr areaPtr = default)
    {
        if (!float.IsFinite(p.X) || !float.IsFinite(p.Y) || !float.IsFinite(p.Z)) return;
        Vector2 h = Heading(facing);
        if (!Footfall(id, p, now, out bool right, out float speed)) return;
        Vector2 at = new Vector2(p.X, p.Y) + h * FootAhead + new Vector2(h.Y, -h.X) * (right ? FootSide : -FootSide);
        Vector3 footPos = new(at, p.Z);
        SpillFoot kindOf = shape.HeelAt == 0f ? SpillFoot.Pad : right ? SpillFoot.Right : SpillFoot.Left;
        Spills.Step(id, right ? 0 : 1, kindOf, footPos, h, shape.Reach, MathF.Max(shape.ToeWide, shape.HeelWide));
        int surf = SurfaceAt(areaPtr, footPos, surface);
        PrintKind kind = ResolvePrintKind(open, surf, AlloyRenderer.FootprintOverrideAt(footPos));
        bool weatherOn = !_off && Enabled.V;
        if (weatherOn && kind != PrintKind.None && PressInto(at, p.Z, h, now, in shape, kind)) _prints++;
        if (kind == PrintKind.Dirt || kind == PrintKind.Sand) ThrowDust(footPos, h, kind, open, shape.Reach / HumanSole.Reach);
        else if (weatherOn && kind == PrintKind.WeatherSnow) ThrowClods(footPos, h, open, shape.Reach / HumanSole.Reach, speed);
        if (weatherOn && open) ThrowSplash(footPos, now);
    }

    /// <summary>The unit heading <paramref name="facing"/> points along; +y when it points nowhere.</summary>
    private static Vector2 Heading(Vector2 facing) => facing.LengthSquared() > 1e-6f ? Vector2.Normalize(facing) : Vector2.UnitY;

    /// <summary>Whether creature <paramref name="id"/>'s step at <paramref name="p"/> and <paramref name="now"/> is a new
    /// footfall, which side it comes down on, and the metres a second walked since the last one (0 when it is the first of a
    /// walk): a second event inside <see cref="SameStepSec"/> is the same footfall.</summary>
    private static bool Footfall(uint id, Vector3 p, float now, out bool right, out float speed)
    {
        int bit = RustHost.P18EnvFootSideBucket(id);
        FootSideState fs = _side;
        var at = new Vector2(p.X, p.Y);
        right = false;
        speed = 0f;
        float since = now - fs.At[bit];
        if (fs.Id[bit] != id) { fs.Id[bit] = id; fs.Bits &= ~(1UL << bit); }
        else if (since < SameStepSec) return false;
        else if (since < StrideMaxSec) speed = Vector2.Distance(at, fs.Pos[bit]) / since;
        fs.At[bit] = now;
        fs.Pos[bit] = at;
        fs.Bits ^= 1UL << bit;
        right = ((fs.Bits >> bit) & 1) != 0;
        return true;
    }

    /// <summary>Whether a foot at <paramref name="at"/> may press a print of <paramref name="kind"/>: tracks are on and it is in
    /// range of the camera's follow target, <paramref name="focus"/>.</summary>
    private static bool TakesPrint(Vector2 at, PrintKind kind, out Vector2 focus)
    {
        focus = FrameInputs.HasFocus ? new Vector2(FrameInputs.Focus.X, FrameInputs.Focus.Y) : at;
        return _track != null && Tracks.V && kind != PrintKind.None && Vector2.Distance(at, focus) < TrackRangeM;
    }

    /// <summary>Presses <paramref name="shape"/> of <paramref name="kind"/> at <paramref name="at"/> and height
    /// <paramref name="footZ"/>; false where no print is taken.</summary>
    private static bool PressInto(Vector2 at, float footZ, Vector2 h, float now, in PrintShape shape, PrintKind kind)
    {
        if (!TakesPrint(at, kind, out Vector2 focus)) return false;
        float fill = MathF.Max(TrackFill.V, 1e-3f);
        float r = Print(_track!, at, h, now, 1f / fill, focus, ref _trackLo, ref _trackHi, in shape, footZ, kind);
        if (r <= 0f) return false;
        if (kind == PrintKind.WeatherSnow) _side.Snow.Record(at.X - r, at.Y - r, at.X + r, at.Y + r, SnowFillNow, 1f, 0f);
        else _side.Ground.Record(at.X - r, at.Y - r, at.X + r, at.Y + r, now, fill, 0.25f);
        return true;
    }

    /// <summary>Presses a rasterized ground-contact depth grid spanning unwrapped texels <c>[gx0..gx0+w)</c> by
    /// <c>[gy0..gy0+h)</c>, a foot that reaches <paramref name="reach"/> metres from <paramref name="at"/> and points along
    /// <paramref name="dir"/>, at height <paramref name="footZ"/>; false where no print is taken.</summary>
    private static bool PressRaster(int gx0, int gy0, int w, int h, ReadOnlySpan<float> grid,
                                    Vector2 at, Vector2 dir, float reach, float footZ, float now, PrintKind kind)
    {
        if (w <= 0 || h <= 0 || !TakesPrint(at, kind, out Vector2 focus)) return false;
        float fill = MathF.Max(TrackFill.V, 1e-3f);
        RustP18TrackClock clock = TrackClock(now, 1f / fill);
        if (kind == PrintKind.WeatherSnow)
        {
            float r = RustHost.P18EnvTrackPressSnow(Texels(_track!), SnowFoot(at, dir, focus, reach, footZ), gx0, gy0, w, h, grid, clock,
                                                    ref _trackLo, ref _trackHi);
            if (r <= 0f) return false;
            _side.Snow.Record(at.X - r, at.Y - r, at.X + r, at.Y + r, SnowFillNow, 1f, 0f);
            return true;
        }
        const float tpm = TrackSize / TrackPeriodM;
        bool stamped = false;
        for (int ry = 0; ry < h; ry++)
        {
            int gy = gy0 + ry;
            int row = ry * w;
            for (int rx = 0; rx < w; rx++)
            {
                float d = grid[row + rx];
                if (d <= 0.01f) continue;
                stamped |= RustHost.P18EnvTrackStampTexel(Texels(_track!), gx0 + rx, gy, d, clock, focus, footZ, (byte)kind, ref _trackLo, ref _trackHi);
            }
        }
        if (!stamped) return false;
        StampHaloBox(_track!, gx0, gy0, gx0 + w - 1, gy0 + h - 1, now, ref _trackLo, ref _trackHi);
        const float pad = 0.10f;
        _side.Ground.Record(gx0 / tpm - pad, gy0 / tpm - pad, (gx0 + w) / tpm + pad, (gy0 + h) / tpm + pad, now, fill, 0.25f);
        return true;
    }

    private static Span<RustP18TrackTexel> Texels(TrackTexel[] t) => MemoryMarshal.Cast<TrackTexel, RustP18TrackTexel>(t.AsSpan());

    /// <summary>The clocks a print is stamped and read by at <paramref name="now"/>, soft ground filling at
    /// <paramref name="rate"/> a second.</summary>
    private static RustP18TrackClock TrackClock(float now, float rate) => new() { Now = now, Rate = rate, SnowFill = SnowFillNow };

    /// <summary>Throws a footfall's splash at <paramref name="at"/> while the ground shows wet.</summary>
    private static void ThrowSplash(Vector3 at, float now)
    {
        if (FootSplash.V <= 0f || WetShown <= FootMinWet) return;
        _foot[_footNext] = new Vector4(at, now);
        _footNext = RustHost.P18EnvFootRingNext(_footNext);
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
    /// <paramref name="h"/> (unit): toe and heel lobes smoothly joined across the arch, beveled over the outer 60%.</summary>
    internal static float PrintDepth(Vector2 rel, Vector2 h, in PrintShape shape)
        => RustHost.P18EnvTrackPrintDepth(rel, h, ShapePod(in shape));

    private static RustP18PrintShape ShapePod(in PrintShape shape) => new()
    {
        ToeAt = shape.ToeAt, ToeLen = shape.ToeLen, ToeWide = shape.ToeWide,
        HeelAt = shape.HeelAt, HeelLen = shape.HeelLen, HeelWide = shape.HeelWide,
    };

    /// <summary>Pack tile repeat (<paramref name="tx"/>, <paramref name="ty"/>) and <paramref name="kind"/> into one
    /// exact float32 tag matching <c>cx_wx_track.glsl</c>.</summary>
    internal static float PackTag(int tx, int ty, PrintKind kind)
        => RustHost.P18EnvTrackPackTagF32(tx, ty, (byte)kind);

    /// <summary>Unpack <see cref="TrackTexel.Tag"/> back into tile repeat and surface kind.</summary>
    internal static void UnpackTag(float tagFloat, out int tx, out int ty, out PrintKind kind)
    {
        RustP18TrackTagUnpacked u = RustHost.P18EnvTrackUnpackTagF32(tagFloat);
        tx = u.Tx;
        ty = u.Ty;
        kind = (PrintKind)u.Kind;
    }

    /// <summary>Stamp one print of <paramref name="shape"/> into <paramref name="t"/>. A texel of the same tile repeat
    /// and height layer takes it where it is at least as deep as what the texel still shows; one holding another repeat
    /// or height layer takes it only when that print has faded or lies farther from <paramref name="focus"/>, so a step
    /// one period away never erases the trail at the player's feet. A print in lying snow treads the ground round it too. The
    /// rows touched widen <paramref name="lo"/>..<paramref name="hi"/>. Returns the metres round <paramref name="at"/> that may
    /// have changed, 0 for none.</summary>
    internal static float Print(TrackTexel[] t, Vector2 at, Vector2 h, float now, float rate, Vector2 focus, ref int lo, ref int hi,
                               in PrintShape shape, float footZ = 0f, PrintKind kind = PrintKind.WeatherSnow)
    {
        RustP18TrackClock clock = TrackClock(now, rate);
        if (kind == PrintKind.WeatherSnow)
            return RustHost.P18EnvTrackPressSnow(Texels(t), SnowFoot(at, h, focus, shape.Reach, footZ), ShapePod(in shape), clock, ref lo, ref hi);
        int pLo = int.MaxValue, pHi = int.MinValue;
        RustHost.P18EnvTrackPrintShape(Texels(t), at, h, clock, focus, ShapePod(in shape), footZ, (byte)kind, ref pLo, ref pHi);
        float reach = shape.Reach + 0.10f;
        if (pLo > pHi) return reach;
        const float tpm = TrackSize / TrackPeriodM;
        float cxF = MathF.Floor(at.X * tpm);
        if (float.IsFinite(cxF) && MathF.Abs(cxF) <= 5e5f)
        {
            int cx = (int)cxF;
            int r = (int)MathF.Min(MathF.Ceiling(shape.Reach * tpm) + 1f, 256f);
            StampHaloBox(t, cx - r, pLo, cx + r, pHi, now, ref pLo, ref pHi);
        }
        if (pLo < lo) lo = pLo;
        if (pHi > hi) hi = pHi;
        return reach;
    }

    /// <summary>Marks a 1-texel sentinel halo (<c>Depth = -1</c>) around every texel stamped at <paramref name="now"/>
    /// inside <c>[x0..x1] x [y0..y1]</c>, only into untouched (<c>Depth == 0</c>) neighbors so real depth is never
    /// overwritten. Lets <c>CxTrack</c> early-out after one center fetch with zero 3x3 B-spline edge clipping.</summary>
    private static void StampHaloBox(TrackTexel[] t, int x0, int y0, int x1, int y1, float now, ref int lo, ref int hi)
    {
        const int mask = TrackSize - 1;
        for (int gy = y0; gy <= y1; gy++)
        {
            int ly = gy & mask;
            int row = ly * TrackSize;
            for (int gx = x0; gx <= x1; gx++)
            {
                int lx = gx & mask;
                ref readonly TrackTexel e = ref t[row + lx];
                if (!(e.Depth > 0f) || e.Stamp != now) continue;
                for (int dy = -1; dy <= 1; dy++)
                {
                    int ngy = gy + dy;
                    int nrow = ((ly + dy) & mask) * TrackSize;
                    for (int dx = -1; dx <= 1; dx++)
                    {
                        if (dx == 0 && dy == 0) continue;
                        ref TrackTexel n = ref t[nrow + ((lx + dx) & mask)];
                        if (n.Depth == 0f)
                        {
                            n.Depth = -1f;
                            if (ngy < lo) lo = ngy;
                            if (ngy > hi) hi = ngy;
                        }
                    }
                }
            }
        }
    }

    /// <summary>What texel <paramref name="e"/> shows to a point in tile (<paramref name="tx"/>, <paramref name="ty"/>)
    /// at height <paramref name="worldZ"/>: <c>CxTrackTexel</c>'s read, on the CPU.</summary>
    private static float TexelShows(in TrackTexel e, int tx, int ty, float worldZ, float now, float rate)
        => RustHost.P18EnvTrackTexelShows(
            new RustP18TrackTexel { Depth = e.Depth, Stamp = e.Stamp, Tag = e.Tag, FootZ = e.FootZ },
            tx, ty, worldZ, TrackClock(now, rate));

    private static int FloorDiv(int g) => RustHost.P18EnvTrackFloorDiv(g);

    /// <summary>Single 2D-to-1D texel lookup inside the repeating <see cref="TrackSize"/>² track field.</summary>
    private static ref TrackTexel TexelAt(TrackTexel[] t, int gx, int gy, int tx, int ty)
        => ref t[(gy - ty * TrackSize) * TrackSize + gx - tx * TrackSize];

    /// <summary>The print depth a point shows, nearest texel: the self-check's read of what the stage will see.</summary>
    private static float TrackAt(TrackTexel[] t, Vector2 p, float now, float rate, float worldZ = 0f)
    {
        const float tpm = TrackSize / TrackPeriodM;
        int gx = (int)MathF.Floor(p.X * tpm), gy = (int)MathF.Floor(p.Y * tpm), tx = FloorDiv(gx), ty = FloorDiv(gy);
        return TexelShows(in TexelAt(t, gx, gy, tx, ty), tx, ty, worldZ, now, rate);
    }

    /// <summary>The print kind stored at <paramref name="p"/> (nearest texel), or <see cref="PrintKind.None"/> when nothing shows there.</summary>
    private static PrintKind TrackKindAt(TrackTexel[] t, Vector2 p, float now, float rate, float worldZ = 0f)
    {
        const float tpm = TrackSize / TrackPeriodM;
        int gx = (int)MathF.Floor(p.X * tpm), gy = (int)MathF.Floor(p.Y * tpm), tx = FloorDiv(gx), ty = FloorDiv(gy);
        ref TrackTexel e = ref TexelAt(t, gx, gy, tx, ty);
        if (TexelShows(in e, tx, ty, worldZ, now, rate) <= 0f) return PrintKind.None;
        UnpackTag(e.Tag, out _, out _, out PrintKind kind);
        return kind;
    }

    /// <summary>Per lit bind: the print field is allocated once tracks are active, never inside the footstep hook.
    /// Nothing stamped reads as no print through <c>uWxRun.w</c>.</summary>
    private static void BindTracks()
    {
        if (_track == null && Tracks.V && !_off && Enabled.V) _track = new TrackTexel[TrackSize * TrackSize];
    }

    /// <summary><c>uWxRun.zw</c>: the stamp clock now, and the refill rate (0 = no live prints to read). With prints in lying
    /// snow alone the clock stands past the last one in soft ground, so a lit block is not refilled every frame for it.</summary>
    private static Vector2 TrackUniform(bool on) => TrackUniformAt(on, TrackNow);

    private static Vector2 TrackUniformAt(bool on, float now)
    {
        float fill = MathF.Max(TrackFill.V, 1e-3f);
        if (!on || !Tracks.V || _track == null) return default;
        PrintBounds ground = _side.Ground;
        if (ground.Live(now, fill)) return new(now, 1f / fill);
        if (!_side.Snow.Live(SnowFillNow, 1f)) return default;
        return new(float.IsFinite(ground.Last) ? ground.Last + 1.01f * fill : 0f, 1f / fill);
    }

    /// <summary><c>uTrackBounds</c>: world-XY AABB enclosing all active footprints, or an inverted empty box
    /// (<c>min &gt; max</c>) when none are active so distant snow fragments skip the 4 track texel fetches.</summary>
    private static Vector4 TrackBoundsUniform(bool on) => TrackBoundsUniformAt(on, TrackNow);

    private static Vector4 TrackBoundsUniformAt(bool on, float now)
    {
        var box = new Vector4(float.PositiveInfinity, float.PositiveInfinity, float.NegativeInfinity, float.NegativeInfinity);
        if (on && Tracks.V && _track != null)
        {
            _side.Ground.Widen(ref box, now, MathF.Max(TrackFill.V, 1e-3f));
            _side.Snow.Widen(ref box, SnowFillNow, 1f);
        }
        return box.X <= box.Z ? box : new(1f, 1f, -1f, -1f);
    }

    /// <summary>The footfalls still throwing water, compacted into <see cref="_footLive"/> with w = their age.</summary>
    private static int FootLive(float now)
        => RustHost.P18EnvTrackFootLive(_foot, now, FootSplash.V > 0f, _footLive);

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
        Print(t, at, h, 10f, 0.01f, at, ref lo, ref hi, in HumanSole, kind: PrintKind.Sand);
        check.Expect(TrackAt(t, at + h * ToeAt, 10f, 0.01f) > 0.8f && TrackAt(t, at + new Vector2(TrackPeriodM, 0f), 10f, 0.01f) == 0f,
          "a print reads back where it was pressed and not one tile period away");
        check.Expect(TrackAt(t, at + h * ToeAt, 60f, 0.01f) is > 0.3f and < 0.6f && TrackAt(t, at + h * ToeAt, 111f, 0.01f) == 0f,
          "a print fills back in over the refill time");
        check.Expect(lo <= (int)MathF.Floor(at.Y * TrackSize / TrackPeriodM) && hi >= lo && hi - lo < 16,
          $"only the print's own rows are marked for upload ({lo}..{hi})");
        int haloCount = 0;
        const float checkTpm = TrackSize / TrackPeriodM;
        int atGx = (int)MathF.Floor(at.X * checkTpm), atGy = (int)MathF.Floor(at.Y * checkTpm);
        for (int dy = -12; dy <= 12; dy++)
            for (int dx = -16; dx <= 16; dx++)
            {
                TrackTexel txel = t[((atGy + dy) & (TrackSize - 1)) * TrackSize + ((atGx + dx) & (TrackSize - 1))];
                if (txel.Depth == -1f) haloCount++;
            }
        check.Expect(haloCount > 0 && TrackAt(t, at + side * 0.08f, 10f, 0.01f) == 0f,
          $"a stamped print rings itself with a -1 sentinel halo ({haloCount} texels) that still reads 0 depth");
        Print(t, new Vector2(0.02f, 0.02f), h, 10f, 0.01f, new Vector2(0.02f, 0.02f), ref lo, ref hi, in HumanSole, kind: PrintKind.Sand);
        check.Expect(TrackAt(t, new Vector2(-0.04f, 0.02f), 10f, 0.01f) > 0.5f,
          "a print straddling the tile edge lands on both sides of it");
        int lo2 = int.MaxValue, hi2 = int.MinValue;
        Print(t, at + new Vector2(TrackPeriodM, 0f), h, 11f, 0.01f, at, ref lo2, ref hi2, in HumanSole, kind: PrintKind.Sand);
        check.Expect(TrackAt(t, at + h * ToeAt, 11f, 0.01f) > 0.8f && hi2 < lo2,
          "a step one period away does not take the texels of a live print nearer the player");
        Print(t, at + new Vector2(TrackPeriodM, 0f), h, 11f, 0.01f, at + new Vector2(TrackPeriodM, 0f), ref lo2, ref hi2, in HumanSole, kind: PrintKind.Sand);
        check.Expect(TrackAt(t, at + new Vector2(TrackPeriodM, 0f) + h * ToeAt, 11f, 0.01f) > 0.8f,
          "...but does once the player stands nearer it");
        check.Expect(TrackLib.Contains($"const int CX_TRACK_SIZE = {TrackSize};") && GlslConst(TrackLib, "CX_TRACK_PERIOD_M") == TrackPeriodM
          && TrackLib.Contains($"const int CX_TRACK_TILE_BIAS = {TrackTileBias};")
          && TrackLib.Contains($"const int CX_TRACK_TILE_MASK = {TrackTileMask};")
          && TrackLib.Contains($"const int CX_TRACK_KIND_SHIFT = {TrackKindShift};")
          && GlslConst(TrackLib, "CX_TRACK_Z_TOL") == TrackZTol
          && TrackLib.Contains($"layout(binding = {TrackUnit}) uniform sampler2D uWxTrack;"),
          "the stage reads the track texture at the size, period, tag packing, z tolerance and unit it is stamped at");

        // Packed tag round-trip through float32 across signed tiles and every PrintKind
        bool tagOk = true;
        foreach (int tx in (int[])[-128, -1, 0, 1, 255])
            foreach (int ty in (int[])[-128, -1, 0, 1, 255])
                foreach (PrintKind k in (PrintKind[])[PrintKind.WeatherSnow, PrintKind.Snow, PrintKind.Sand, PrintKind.Dirt, PrintKind.Mud])
                {
                    UnpackTag(PackTag(tx, ty, k), out int ux, out int uy, out PrintKind uk);
                    tagOk &= ux == tx && uy == ty && uk == k;
                }
        check.Expect(tagOk, "packed tile and print-kind tags round-trip cleanly through float32");

        // Vertical Z isolation: prints at ground level never bleed onto a roof or deck above/below
        var tz = new TrackTexel[TrackSize * TrackSize];
        int zlo = int.MaxValue, zhi = int.MinValue;
        Print(tz, at, h, 10f, 0.01f, at, ref zlo, ref zhi, in HumanSole, footZ: 0f, kind: PrintKind.Sand);
        check.Expect(TrackAt(tz, at + h * ToeAt, 10f, 0.01f, worldZ: 0.2f) > 0.8f
          && TrackKindAt(tz, at + h * ToeAt, 10f, 0.01f, worldZ: 0.2f) == PrintKind.Sand
          && TrackAt(tz, at + h * ToeAt, 10f, 0.01f, worldZ: 3.0f) == 0f
          && TrackAt(tz, at + h * ToeAt, 10f, 0.01f, worldZ: -3.0f) == 0f,
          "a print reads back near its foot height and never bleeds onto a roof or floor above or below");

        // Dynamic surfacemat.2da classification (stock and custom rows)
        check.Expect(ClassifySurfaceText("Snow", "Snow", "SW") == PrintKind.Snow
          && ClassifySurfaceText("DeepSnow", "****", "SW") == PrintKind.Snow
          && ClassifySurfaceText("GlacierSnow", "****", "ST") == PrintKind.Snow
          && ClassifySurfaceText("Sand", "Sand", "SD") == PrintKind.Sand
          && ClassifySurfaceText("WetSand", "****", "WT") == PrintKind.Sand
          && ClassifySurfaceText("Mud", "****", "WT") == PrintKind.Mud
          && ClassifySurfaceText("MuddyRoad", "****", "DT") == PrintKind.Mud
          && ClassifySurfaceText("Dirt", "Dirt", "DT") == PrintKind.Dirt
          && ClassifySurfaceText("Stone", "Stone", "ST") == PrintKind.None
          && ClassifySurfaceText("Grass", "Grass", "GR") == PrintKind.None
          && ClassifySurfaceText("Ice", "Stone", "ST") == PrintKind.None
          && ClassifySurfaceText("Water", "Water", "WT") == PrintKind.None,
          "surfacemat classification recognises stock and custom snow, sand, mud and dirt without colliding with hard/water rows");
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
        FootDown(new Vector3(20f, 20f, 0f), h, 7, 1f, false, in HumanSole, surface: 20);
        Vector4 tbLive = TrackBoundsUniformAt(true, 1.5f);
        Vector4 tbExpired = TrackBoundsUniformAt(true, 1f + TrackFill.Default);
        check.Expect(TrackUniformAt(true, 1.5f).Y > 0f && TrackUniformAt(true, 1f + TrackFill.Default) == default
          && tbLive.X < 20f + FootAhead + ToeAt && tbLive.Z > 20f + FootAhead + ToeAt
          && tbExpired.X > tbExpired.Z,
          "after a print stamps, the print uniform and enclosing AABB activate until it finishes refilling");
        // Tight active bounds: once an earlier print bucket expires, uTrackBounds shrinks to the newer live print alone.
        FootDown(new Vector3(36f, 36f, 0f), h, 8, 100f, false, in HumanSole, surface: 20);
        Vector4 tbBoth = TrackBoundsUniformAt(true, 150f);
        Vector4 tbTight = TrackBoundsUniformAt(true, 1f + TrackFill.Default + 1f);
        check.Expect(tbBoth.X < 21f && tbBoth.Z > 36f && tbTight.X > 35f && tbTight.Z > 36f && tbTight.Y > 35f,
          $"uTrackBounds shrinks around active prints once older buckets refill (both={tbBoth}, tight={tbTight})");
        _track = new TrackTexel[TrackSize * TrackSize];
        _side = new FootSideState();
        _snow = 1f;
        FootDown(new Vector3(20f, 20f, 0f), h, 7, 1f, true, in HumanSole);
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

        // Soft terrain surfaces (sand, dirt, mud, terrain snow) leave prints without weather snow and even under cover/indoors
        _snow = 0f; _wet = 0f;
        _track = new TrackTexel[TrackSize * TrackSize];
        _side = new FootSideState();
        FootDown(new Vector3(10f, 10f, 0f), h, 31, 6f, false, in HumanSole, surface: 20);
        FootDown(new Vector3(12f, 10f, 0f), h, 32, 6f, false, in HumanSole, surface: 1);
        FootDown(new Vector3(14f, 10f, 0f), h, 33, 6f, false, in HumanSole, surface: 13);
        FootDown(new Vector3(16f, 10f, 0f), h, 34, 6f, false, in HumanSole, surface: 19);
        FootDown(new Vector3(18f, 10f, 0f), h, 35, 6f, false, in HumanSole, surface: 4);
        check.Expect(TrackKindAt(_track, new Vector2(10f + FootAhead + ToeAt, 10f - FootSide), 6f, 0.01f) == PrintKind.Sand
          && TrackKindAt(_track, new Vector2(12f + FootAhead + ToeAt, 10f - FootSide), 6f, 0.01f) == PrintKind.Dirt
          && TrackKindAt(_track, new Vector2(14f + FootAhead + ToeAt, 10f - FootSide), 6f, 0.01f) == PrintKind.Mud
          && TrackKindAt(_track, new Vector2(16f + FootAhead + ToeAt, 10f - FootSide), 6f, 0.01f) == PrintKind.Snow
          && TrackAt(_track, new Vector2(18f + FootAhead + ToeAt, 10f - FootSide), 6f, 0.01f) == 0f,
          "sand, dirt, mud and terrain snow stamp their own print kind with no weather snow (even sheltered), while stone stays clear");

        // ResolvePrintKind precedence across CxFootprints MTR overrides, weather snow, and soft surfaces
        _snow = 1f;
        check.Expect(ResolvePrintKind(true, 4, FootprintMode.Off) == PrintKind.None
          && ResolvePrintKind(true, 20, FootprintMode.Off) == PrintKind.None
          && ResolvePrintKind(true, 4, FootprintMode.Auto) == PrintKind.WeatherSnow
          && ResolvePrintKind(true, 19, FootprintMode.Auto) == PrintKind.Snow
          && ResolvePrintKind(false, 4, FootprintMode.On) == PrintKind.Sand
          && ResolvePrintKind(false, 4, FootprintMode.Snow) == PrintKind.Snow
          && ResolvePrintKind(false, 4, FootprintMode.Dirt) == PrintKind.Dirt
          && ResolvePrintKind(false, 4, FootprintMode.Mud) == PrintKind.Mud,
          "ResolvePrintKind honours CxFootprints off/on/typed overrides, terrain snow over weather snow, and stone fallback");

        // TrackRowSpans: maps unwrapped dirty row ranges (including negative rows and seam wraps) into 0..TrackSize upload spans
        TrackRowSpans(10, 5, false, TrackSize, out int ey0, out int eh0, out int ey1, out int eh1);
        TrackRowSpans(10, 25, false, TrackSize, out int iy0, out int ih0, out int iy1, out int ih1);
        TrackRowSpans(-10, -2, false, TrackSize, out int ny0, out int nh0, out int ny1, out int nh1);
        TrackRowSpans(-5, 4, false, TrackSize, out int wy0, out int wh0, out int wy1, out int wh1);
        TrackRowSpans(TrackSize - 4, TrackSize + 6, false, TrackSize, out int sy0, out int sh0, out int sy1, out int sh1);
        TrackRowSpans(10, 20, true, TrackSize, out int ay0, out int ah0, out int ay1, out int ah1);
        TrackRowSpans(0, TrackSize + 10, false, TrackSize, out int fy0, out int fh0, out int fy1, out int fh1);
        check.Expect(eh0 == 0 && eh1 == 0
          && iy0 == 10 && ih0 == 16 && ih1 == 0
          && ny0 == TrackSize - 10 && nh0 == 9 && nh1 == 0
          && wy0 == TrackSize - 5 && wh0 == 5 && wy1 == 0 && wh1 == 5
          && sy0 == TrackSize - 4 && sh0 == 4 && sy1 == 0 && sh1 == 7
          && ay0 == 0 && ah0 == TrackSize && ah1 == 0
          && fy0 == 0 && fh0 == TrackSize && fh1 == 0,
          "TrackRowSpans wraps empty, interior, negative, seam-crossing and full-field dirty ranges accurately");

        _track = track; _snow = snow; _wet = wet; Enabled.V = en; _side = sides; _footNext = next; _prints = prints;
        Array.Copy(foot, _foot, FootMax);
        Tracks.V = tr; TrackFill.V = fill; FootSplash.V = fs; WetStrength.V = ws; SnowStrength.V = ss;
    }
}
