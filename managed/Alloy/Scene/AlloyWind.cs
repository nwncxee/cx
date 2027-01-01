using System;
using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Engine;
using CX.Framework;

namespace CX.Alloy;

/// <summary>
/// Alloy's wind: its own clock, noise-field pair, point-source list and evaluation, ported from
/// <c>WindManager</c>'s <c>updateTimer</c> @0x491200, <c>GetGlobalWind</c> @0x490ab0,
/// <c>pointSourceWindVector</c> @0x4907d0 and <c>fillNoiseField</c> @0x490e20. The engine's manager is still read
/// each tick for the game's TUNING (base <c>+0x20</c>, deviation <c>+0x848</c>/<c>+0x84c</c>, period <c>+0x858</c>).
/// </summary>
internal static unsafe partial class AlloyWind
{
    /// <summary>The noise field is 16x16 (<c>fillNoiseField</c>'s <c>float (*)[16]</c>) and every lookup is
    /// masked into it, so a position cannot leave the field.</summary>
    private const int Dim = 16, Cells = Dim * Dim, Mask = Dim - 1;
    /// <summary>Live point sources Alloy holds (28 bytes each) -- a ceiling, not vanilla's growing
    /// <c>CExoArrayList</c>: <c>Gob::Animate</c> registers one per MOVED creature per frame with a life of
    /// <c>magnitude(delta)</c>, roughly three frames at 60 fps, so this is a thousand simultaneous movers. Over
    /// it the newest is dropped and counted, never a silent grow; <see cref="PointWind"/> walks it per sample.</summary>
    private const int MaxSources = 4096;
    /// <summary>Fallbacks for the tuning fields when the Scene has no WindManager to read them from. The
    /// default ctor's values @0x491b90: 130.0 yaw, 0.0 pitch, 0.5 s period.</summary>
    private const float DefaultMaxYaw = 130f, DefaultMaxPitch = 0f, DefaultPeriod = 0.5f;

    private static ExtenderLog? _log;
    private static IntPtr _origAdd;
    private static WindUpdateTimerFn _origTimer;
    private static float* _dt;
    /// <summary>The present counter, and the one the clock last advanced on. Their difference is the whole of
    /// "did a world frame tick me this frame".</summary>
    private static int _frameSeq, _tickedSeq = -1;
    private static long _lateTicks;
    private static float _accum, _period = DefaultPeriod;
    private static ulong _rng = 0x9e3779b97f4a7c15ul;
    private static long _expired, _swaps, _ticks;

    [InlineArray(Cells)] internal struct Field { private float _first; }
    [InlineArray(MaxSources)] internal struct Gusts { private RustP18WindSourceRec _first; }

    /// <summary>The wind as it blows now, which the cloth reads in Rust (<c>cx_core::alloy::db::cloths::Wind</c>) and adds the gusts of whoever
    /// moves to.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct Blows
    {
        public Field Field0, Field1;
        public Gusts Gusts;
        /// <summary>Which of the two fields is A.</summary>
        public int First;
        public int Count;
        public float T, MaxYaw, MaxPitch;
        public Vector3 Base;
        public long Added, Dropped;
    }

    /// <summary>Where that lies for as long as the process.</summary>
    internal static readonly Blows* Air = Still();

    private static Blows* Still()
    {
        var air = (Blows*)NativeMemory.AllocZeroed((nuint)sizeof(Blows));
        (air->MaxYaw, air->MaxPitch) = (DefaultMaxYaw, DefaultMaxPitch);
        return air;
    }

    private static Span<RustP18WindSourceRec> _src => Air->Gusts;
    private static Span<float> _fieldA => *(Air->First == 0 ? &Air->Field0 : &Air->Field1);
    private static Span<float> _fieldB => *(Air->First == 0 ? &Air->Field1 : &Air->Field0);
    private static ref int _count => ref Air->Count;
    private static ref float _t => ref Air->T;
    private static ref float _maxYaw => ref Air->MaxYaw;
    private static ref float _maxPitch => ref Air->MaxPitch;
    private static ref Vector3 _base => ref Air->Base;
    private static ref long _added => ref Air->Added;
    private static ref long _dropped => ref Air->Dropped;
    private static bool _armed, _said;

    /// <summary>Alloy's wind is driving. Off (or unarmed) sends every reader back to
    /// <c>Scene::GetWindVector</c>.</summary>
    internal static bool Owned => _armed && ViewKnobs.Wind.V;

    internal static void Attach(ExtenderLog log)
    {
        _log = log;
        ViewKnobs.Touch();
        _dt = (float*)Native.Sym(SymbolMap.DeltaT);
        if (_dt == null) log.Always("AlloyWind: DeltaT unresolved -- CX's wind clock cannot advance, so the wind "
                                    + "stays the ENGINE's (view.wind is ignored)");
        Fill(_fieldA);
        Fill(_fieldB);
    }

    internal static void Install(ExtenderLog log, HookService hooks)
    {
        _log = log;
        if (!EngineLayout.Require(log, "AlloyWind", "WindManager", "Scene")) return;
        _origAdd = hooks.Install(SymbolMap.AddPointSourceWind,
            OperatingSystem.IsWindows()
                ? (IntPtr)(delegate* unmanaged<IntPtr, AurXform.V3*, float, float, float, void>)&OnAddWin
                : (IntPtr)(delegate* unmanaged<AurXform.V3, IntPtr, float, float, float, void>)&OnAddSysV);
        if (_origAdd == IntPtr.Zero)
        {
            // CX-45: say it once, loudly, and stand the feature down rather than run a wind field with no
            // gusts in it -- which would look like "the wind stopped working" with nothing in the log.
            log.Always("AlloyWind: WindManager::AddPointSourceWind did not hook -- CX cannot see the engine's "
                       + "gusts, so the wind stays the ENGINE's (Scene::GetWindVector per sample)");
            return;
        }
        if (_dt == null) return;
        _origTimer = hooks.InstallWindUpdateTimer(&OnUpdateTimer);
        if (_origTimer == null)
        {
            // CX-45: without the engine's own clock site the age would only run on Alloy frames, and the gust
            // hook does not wait for those. Rather than ship a list that pins at its cap, stand down.
            log.Always("AlloyWind: WindManager::updateTimer did not hook -- CX's wind clock has no per-world-frame "
                       + "site, so the wind stays the ENGINE's (Scene::GetWindVector per sample)");
            return;
        }
        _armed = true;
        log.Info("AlloyWind: armed -- CX's own wind clock, noise field and point-source list "
                 + "(view.wind 0 hands it back to WindManager)");
    }

    // ---- the population ---------------------------------------------------------------------------------

    /// <summary>A gust, SysV: a by-value <c>Vector</c> is classified into xmm0 (x, y) + xmm1 (z) with
    /// <c>this</c> in rdi, so the engine's <c>(Vector, float, float, float)</c> member reaches us as
    /// <c>(pos, this, radius, life, strength)</c>. Cold: a handful per frame at most.</summary>
    [UnmanagedCallersOnly]
    private static void OnAddSysV(AurXform.V3 pos, IntPtr wm, float radius, float life, float strength)
    {
        Add(new Vector3(pos.X, pos.Y, pos.Z), radius, life, strength);
        ((delegate* unmanaged<AurXform.V3, IntPtr, float, float, float, void>)_origAdd)(pos, wm, radius, life, strength);
    }

    /// <summary>The same gust, Win64: a 12-byte by-value <c>Vector</c> argument arrives as a POINTER and
    /// <c>this</c> is rcx, so the order is <c>(this, &amp;pos, radius, life, strength)</c>.</summary>
    [UnmanagedCallersOnly]
    private static void OnAddWin(IntPtr wm, AurXform.V3* pos, float radius, float life, float strength)
    {
        if (pos != null) Add(new Vector3(pos->X, pos->Y, pos->Z), radius, life, strength);
        ((delegate* unmanaged<IntPtr, AurXform.V3*, float, float, float, void>)_origAdd)(wm, pos, radius, life, strength);
    }

    /// <summary>A gust raised by CX itself, for the paths where the engine's <c>AddPointSourceWind</c> is
    /// never called: CX owns <c>Gob::Animate</c> and the particle step, so a moved creature's gust and a
    /// detonation's go straight into this list. Hot-adjacent (a handful per frame) and allocation-free.</summary>
    internal static void AddGust(Vector3 pos, float radius, float life, float strength)
    {
        if (_armed) Add(pos, radius, life, strength);
    }

    private static void Add(Vector3 pos, float radius, float life, float strength)
    {
        if (!RustHost.P18SceneWindSourceValid(pos, radius, life, strength)) return;   // a source with no reach, no life, or non-finite parameters is never sampled
        if (_count >= MaxSources)
        {
            _dropped++;
            return;
        }
        ref RustP18WindSourceRec s = ref _src[_count++];
        s.Pos = pos; s.Radius = radius; s.Life = life; s.Strength = strength; s.Duration = life;
        _added++;
    }

    /// <summary>The live gusts as the engine's <c>SetUniforms</c> hands them to a stage under the
    /// <c>windPointSources*</c> names: at most <paramref name="pos"/>'s length, in list order, the remaining life
    /// floored at 0. Returns how many were written.</summary>
    internal static int PointSources(Span<Vector3> pos, Span<float> radius, Span<float> duration, Span<float> intensity,
                                     Span<float> remaining)
    {
        int n = Math.Min(_count, pos.Length);
        for (int i = 0; i < n; i++)
        {
            ref RustP18WindSourceRec s = ref _src[i];
            pos[i] = s.Pos; radius[i] = s.Radius; duration[i] = s.Duration; intensity[i] = s.Strength;
            remaining[i] = Math.Max(s.Life, 0f);
        }
        return n;
    }

    // ---- the clock --------------------------------------------------------------------------------------

    /// <summary>The engine's own clock site: <c>Scene::Render</c> @0x476520, once per WORLD frame, ahead of
    /// <c>AddPartsToDrawBuckets</c> and so ahead of every wind sampler. Cold. The original is NOT optional --
    /// <c>updateTimer</c> alone expires a <c>PointSourceWind</c> (remaining life at <c>+0x14</c>) while
    /// <c>Gob::Animate</c> @0x49dc91 adds one per moved creature per frame, so skipping it grows that list.</summary>
    [UnmanagedCallersOnly]
    private static void OnUpdateTimer(IntPtr windManager, float dt)
    {
        Tick(windManager, dt);
        _origTimer(windManager, dt);
    }

    /// <summary>One present, from <see cref="AlloyRenderer.EndFrame"/>. A frame with no world
    /// <c>Scene::Render</c> never reached <see cref="OnUpdateTimer"/>, so the age runs here instead: unaged,
    /// the table pins at its cap and the field freezes. Exactly one of the two runs per frame.</summary>
    internal static void NewFrame()
    {
        if (_armed && _tickedSeq != _frameSeq) { _lateTicks++; Tick(IntPtr.Zero, _dt != null ? *_dt : 0f); }
        _frameSeq++;
    }

    /// <summary>The port of <c>WindManager::updateTimer</c>: advance the blend, swap and refill the field pair
    /// when the period elapses, and age the point sources out. Allocates nothing.
    /// <para><paramref name="windManager"/> is the manager the four TUNING fields are read off, or zero to
    /// keep the last ones (which is the <see cref="NewFrame"/> path: no world scene, no manager).</para></summary>
    internal static void Tick(IntPtr windManager, float dt)
    {
        if (!_armed) return;
        _tickedSeq = _frameSeq;
        _ticks++;
        if (_dropped != 0 && !_said)
        {
            _said = true;
            _log?.Always($"AlloyWind: more than {MaxSources} live wind sources -- the newest are NOT FELT (totals on /view)");
        }
        ReadTuning(windManager);
        if (!float.IsFinite(dt) || dt < 0f) dt = 0f;
        RustP18WindClockOut clk = RustHost.P18SceneWindClockTick(_accum, _period, dt);
        if (clk.Swapped != 0)
        {
            // The engine swaps the pair and refills the one that just became B, so A is the field the last
            // period converged ON and the blend runs 0 -> 1 into fresh noise with no discontinuity.
            Air->First ^= 1;
            Fill(_fieldB);
            _swaps++;
        }
        _accum = clk.Accum;
        _t = clk.T;
        for (int i = 0; i < _count; )
        {
            _src[i].Life -= dt;
            if (_src[i].Life < 0f)
            {
                // Order-preserving compaction, as the engine's own memmove is: a later source must not jump
                // ahead of an earlier one, because the sum is float addition and the order is visible in it.
                for (int j = i + 1; j < _count; j++) _src[j - 1] = _src[j];
                _count--;
                _expired++;
            }
            else i++;
        }
    }

    /// <summary>The four numbers the GAME owns -- see the class remarks. No manager in hand keeps the last
    /// ones rather than collapsing the wind to nothing.</summary>
    private static void ReadTuning(IntPtr wm)
    {
        if (wm == IntPtr.Zero) return;
        var m = new WindManager(wm);
        _base = m.BaseWind;
        _maxYaw = m.MaxYaw;
        _maxPitch = m.MaxPitch;
        float p = m.Period;
        _period = p > 0f ? p : DefaultPeriod;
    }

    /// <summary>Sync the four game-owned tuning fields from the active scene's <c>WindManager</c> at the
    /// frame fold, since Alloy bypasses <c>Scene::Render</c> where <c>WindManager::updateTimer</c> ran.</summary>
    internal static void SyncTuning(IntPtr wm) => ReadTuning(wm);

    // ---- the field --------------------------------------------------------------------------------------

    /// <summary><c>WindManager::fillNoiseField</c> @0x490e20: five octaves, block sizes 16, 8, 4, 2, 1, one
    /// draw per block added to every cell of it, amplitude <c>rand() % (500 / (16 / step)) / 1000</c>; sums to
    /// roughly [0, 0.97], mean near 0.48. DIFFERENCE from vanilla: the draws are Alloy's own splitmix64, so the
    /// field is a different field of the same shape and the engine's global PRNG sequence is left alone.</summary>
    private static void Fill(Span<float> f) => RustHost.P18SceneWindFillField(ref _rng, f);

    /// <summary>The blended field at a cell, the one expression <c>GetGlobalWind</c> repeats three times.</summary>
    private static float N(int ix, int iy)
    {
        int i = (ix & Mask) * Dim + (iy & Mask);
        return (1f - _t) * _fieldA[i] + _t * _fieldB[i];
    }

    /// <summary>The area's base wind as the game tuned it, engine units: an area set to weak wind blows 1, a
    /// strong one 2, along the engine's fixed (1, 1, 0) diagonal.</summary>
    internal static Vector3 Base => _base;

    /// <summary>The point sources alone at <paramref name="at"/>: the push moving creatures and detonations give
    /// the air there, engine units.</summary>
    internal static Vector3 Point(Vector3 at) => PointWind(at);

    /// <summary>The cell a coordinate falls in: <c>abs((int)v * 4) &amp; 15</c>, truncating toward zero the
    /// way the engine's cvttss2si does. The <c>abs</c> means a position and its mirror share a cell.</summary>
    private static int Cell(float v) => RustHost.P18SceneWindCell(v);

    // ---- the evaluation ---------------------------------------------------------------------------------

    /// <summary>The port of <c>WindManager::GetGlobalWind</c>: the point sources at <paramref name="at"/>, plus
    /// the base wind scaled by <c>dt * noise</c>, the sum rotated by a spatially-varying yaw/pitch pair. HOT --
    /// per particle, per dangly vertex -- and allocation-free. The engine's asymmetry is kept: the BASE term is
    /// a displacement over <paramref name="dt"/>, the point-source term is not.</summary>
    internal static Vector3 Wind(Vector3 at, float dt)
        => RustHost.P18SceneWindEval(at, dt, _fieldA, _fieldB, _t, _base, _maxYaw, _maxPitch, _src[.._count]);

    /// <summary>What <see cref="Wind"/> takes the wind from, for whoever asks at many places at once.</summary>
    internal readonly ref struct Blowing
    {
        internal readonly ReadOnlySpan<float> A = _fieldA, B = _fieldB;
        internal readonly ReadOnlySpan<RustP18WindSourceRec> Sources = _src[.._count];
        internal readonly float T = _t, MaxYaw = _maxYaw, MaxPitch = _maxPitch;
        internal readonly Vector3 Base = _base;
        public Blowing() { }
    }

    /// <summary><c>WindManager::pointSourceWindVector</c> @0x4907d0: every source whose sphere contains
    /// <paramref name="at"/> pushes away from itself, linearly to nothing at its own radius.</summary>
    private static Vector3 PointWind(Vector3 at) => RustHost.P18SceneWindPoint(at, _src[.._count]);

    /// <summary>Drop every source and restart the clock: a module or area edge, where the gobs that
    /// registered them are gone.</summary>
    internal static void Revoke()
    {
        _count = 0;
        _accum = 0f;
        _t = 0f;
    }

    internal static string Describe()
    {
        if (!_armed) return "engine's (AddPointSourceWind unhooked)";
        if (!ViewKnobs.Wind.V) return "off -- Scene::GetWindVector per sample";
        string s = $"on, {_count} sources (t {_t:F2}, period {_period:F2}, {_swaps} fields)";
        if (_base != Vector3.Zero) s += $", base ({_base.X:F2},{_base.Y:F2},{_base.Z:F2})";
        if (_lateTicks > 0) s += $", {_lateTicks} aged at the present (no world frame)";
        if (_dropped > 0) s += $", {_dropped} NOT FELT over the {MaxSources} cap";
        return s;
    }

    internal static string Stats(int frames)
        => _armed && ViewKnobs.Wind.V ? $"wind {_count} src {_added}+/{_expired}- {_swaps}f" : "";

    // ---- off-device -------------------------------------------------------------------------------------

    /// <summary>Pins the port to numbers derived from the disassembly, over Alloy's own state only: no engine
    /// memory, no hook, no GL. Leaves the class as it found it.</summary>
    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "AlloyWind.SelfCheck");
        // Save and restore: run-demo runs this inside a live service graph.
        float sAccum = _accum, sT = _t, sPeriod = _period, sYaw = _maxYaw, sPitch = _maxPitch;
        Vector3 sBase = _base;
        ulong sRng = _rng;
        // The source table is not saved: the check WRITES entries into it, so restoring a count would hand the
        // live list synthetic gusts. It runs at Initialize, before any gob has registered one, and the list
        // refills itself from the hook within a frame either way.
        _count = 0;

        // ---- the field -----------------------------------------------------------------------------------
        _rng = 1;
        Fill(_fieldA);
        float lo = float.MaxValue, hi = float.MinValue, mean = 0f;
        for (int i = 0; i < Cells; i++) { float v = _fieldA[i]; if (v < lo) lo = v; if (v > hi) hi = v; mean += v; }
        mean /= Cells;
        // The five octaves sum at most 500+250+125+62+31 over /1000.
        check.Expect(lo >= 0f && hi <= 0.968f, "the noise field lands in [0, 0.968], the octave sum's own ceiling");
        check.Expect(mean > 0.2f && mean < 0.8f, "...and averages near the middle of it");
        // The coarsest octave is ONE draw over the whole field, so no two cells can differ by more than the
        // four finer octaves can produce. Catches a transposed or mis-strided block walk.
        check.Expect(hi - lo <= 0.469f, "the 16x16 octave is one draw for every cell");
        _rng = 1;
        Fill(_fieldB);
        bool same = true;
        for (int i = 0; i < Cells; i++) if (_fieldA[i] != _fieldB[i]) { same = false; break; }
        check.Expect(same, "the field is a pure function of the seed");

        // ---- the cell lookup -----------------------------------------------------------------------------
        check.Expect(Cell(3.7f) == 12, "a coordinate maps to abs((int)v * 4) & 15, truncating toward zero");
        check.Expect(Cell(-3.7f) == 12, "...and its mirror shares the cell");
        check.Expect(Cell(4f) == 0, "4 units wraps the 16-cell field");
        check.Expect(Cell(0f) == 0, "the origin is cell 0");

        // ---- the point sources ---------------------------------------------------------------------------
        _count = 0;
        _base = Vector3.Zero; _maxYaw = 0f; _maxPitch = 0f;
        Add(new Vector3(0f, 0f, 0f), 10f, 1f, 2f);
        check.Expect(_count == 1, "a gust with reach and life is taken");
        Vector3 w = Wind(new Vector3(5f, 0f, 0f), 0f);
        // ((r - len) * strength) / r = ((10-5) * 2) / 10 = 1, along +X: away from the source.
        check.Expect(MathF.Abs(w.X - 1f) < 1e-5f && MathF.Abs(w.Y) < 1e-6f && MathF.Abs(w.Z) < 1e-6f,
                     "a point source pushes AWAY from itself at (r-d)*s/r");
        check.Expect(Wind(new Vector3(9.9f, 0f, 0f), 0f).X < 0.03f, "...tapering to nothing at its radius");
        check.Expect(Wind(new Vector3(11f, 0f, 0f), 0f) == Vector3.Zero, "a sample past the radius feels nothing");
        // Inside the axis box but outside the sphere: 9^2 + 9^2 = 162 >= 100.
        check.Expect(Wind(new Vector3(9f, 9f, 0f), 0f) == Vector3.Zero, "the box test is a prefilter, the sphere decides");
        check.Expect(Wind(Vector3.Zero, 0f) == Vector3.Zero, "a sample AT a source has no direction and is skipped");

        // ---- the base term -------------------------------------------------------------------------------
        _count = 0;
        _base = new Vector3(1f, 0f, 0f);
        _t = 0f;
        _rng = 1; Fill(_fieldA);
        float n0 = N(Cell(0f), Cell(0f));
        Vector3 b = Wind(Vector3.Zero, 0.5f);
        check.Expect(MathF.Abs(b.X - 0.5f * n0) < 1e-5f, "the base wind is a DISPLACEMENT: base * dt * noise");
        check.Expect(Wind(Vector3.Zero, 0f) == Vector3.Zero, "...so a zero step feels no base wind");

        // ---- the rotation --------------------------------------------------------------------------------
        _maxYaw = MathF.PI / 4f;   // a quarter turn, because the engine's quaternion doubles the angle
        _base = new Vector3(1f, 0f, 0f);
        // Force the yaw sample to a known value by flattening both fields: 2*0.5 - 1 == 0 kills the term.
        _fieldA.Fill(0.5f); _fieldB.Fill(0.5f);
        Vector3 flat = Wind(Vector3.Zero, 1f);
        check.Expect(MathF.Abs(flat.X - 0.5f) < 1e-5f && MathF.Abs(flat.Y) < 1e-5f,
                     "a mid-field noise value means no deviation at all (2n-1 == 0)");
        _fieldA.Fill(1f); _fieldB.Fill(1f);
        // n == 1 zeroes the (1-n) factor as well, so the yaw term vanishes and the base term is base*dt.
        check.Expect(MathF.Abs(Wind(Vector3.Zero, 1f).X - 1f) < 1e-5f,
                     "a saturated field has no yaw deviation either -- the (1-n) factor");
        _fieldA.Fill(0f); _fieldB.Fill(0f);
        // n == 0: (2*0-1) * (1-0) * (pi/4) = -pi/4, and the quaternion turns by twice that = -pi/2 about +Z.
        _count = 0; _maxPitch = 0f;
        Add(new Vector3(-1f, 0f, 0f), 10f, 1f, 1f);   // a source due -X pushes +X before rotation
        Vector3 turned = Wind(Vector3.Zero, 0f);
        check.Expect(MathF.Abs(turned.Y + 0.9f) < 0.05f && MathF.Abs(turned.X) < 0.05f,
                     "the yaw quaternion turns by TWICE the angle, about +Z");

        // ---- ageing --------------------------------------------------------------------------------------
        _count = 0;
        Add(Vector3.Zero, 10f, 0.1f, 1f);
        _armed = true; _period = 1f;
        Tick(IntPtr.Zero, 0.05f);
        check.Expect(_count == 1, "a source with life left survives the tick");
        Tick(IntPtr.Zero, 0.05f);
        check.Expect(_count == 1, "life exactly 0 is still alive -- the engine tests < 0");
        Tick(IntPtr.Zero, 0.05f);
        check.Expect(_count == 0, "...and goes on the next tick");

        // ---- the clock -----------------------------------------------------------------------------------
        _accum = 0f; _period = 0.5f; long swaps0 = _swaps;
        Tick(IntPtr.Zero, 0.2f);
        check.Expect(MathF.Abs(_t - 0.4f) < 1e-5f, "the blend is accum/period");
        Tick(IntPtr.Zero, 0.2f);
        check.Expect(MathF.Abs(_t - 0.8f) < 1e-5f && _swaps == swaps0, "...and does not swap before the period");
        Tick(IntPtr.Zero, 0.2f);
        check.Expect(_t == 0f && _swaps == swaps0 + 1, "past the period the pair swaps and the blend restarts");

        _accum = sAccum; _t = sT; _period = sPeriod; _maxYaw = sYaw; _maxPitch = sPitch;
        _base = sBase; _count = 0; _rng = sRng;
        _armed = _origAdd != IntPtr.Zero && _origTimer != null;
        Fill(_fieldA); Fill(_fieldB);
        log.Info(check.Ok ? "AlloyWind.SelfCheck: passed (noise field, cell lookup, point sources, rotation, clock)"
                          : "AlloyWind.SelfCheck: FAILED");
    }
}
