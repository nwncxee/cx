using System;
using System.Collections.Generic;
using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Alloy.Db;
using CX.Alloy.Mdl;
using CX.Engine;
using CX.Framework;

namespace CX.Alloy;

/// <summary>
/// The particle simulation, Alloy's: the walk, the per-emitter step and the camera-distance sort that replace
/// <c>Scene::DoEmitterBucket</c> @0x476f00 (ADR 0018 states what the engine still owns). Zero allocation per
/// frame -- arenas grown at load edges, spawn and death moving POINTERS inside an emitter's own slice -- and
/// the live slice stays oldest-first, because index-domain fades and the linked types read neighbours.
/// </summary>
internal static unsafe partial class EmitterSim
{
    /// <summary>Emitters tracked at once: initial slot table capacity and safety ceiling; doubles on demand.</summary>
    private const int InitialEmitters = 256;
    private const int MaxEmitters = DbInputs.MaxEmitters;
    /// <summary>Arena growth, in particles: starts here and doubles on demand while recycling released slices
    /// through the Rust coalescing free list instead of wiping live blocks.</summary>
    private const int MinSlots = 4096, MaxSlots = 1 << 30;

    /// <summary>Two turns, the wrap every roll and every random angle is taken modulo. <c>6.2831855f</c> is
    /// the engine's own literal, not <c>MathF.Tau</c> rounded differently.</summary>
    private const float TwoPi = 6.2831855f;
    /// <summary>Gravity, as the engine spells it: <c>mass * -9.81 * dt</c> added to the Z velocity every
    /// step, in every one of the three movers.</summary>
    private const float Gravity = -9.81f;
    /// <summary>The engine's two random quantisations: an angle or a distance is drawn as
    /// <c>rand() % (int)(x * 100)</c> hundredths, and a spawn offset as ten-thousandths.</summary>
    private const float Centi = 0.01f, Deci4 = 0.0001f;
    /// <summary>The floor under a "does this value do anything" test: the engine compares against 0.01
    /// before it divides a range into hundredths, because <c>rand() % 0</c> would trap.</summary>
    private const float Epsilon = 0.01f;
    /// <summary>The full circle, in the hundredths of a radian the spawn's azimuth draw works in
    /// (<c>rand() % 0x274</c> in <c>Particle::randomDirection</c> @0x4ab160 -- 628, i.e. 2π).</summary>
    private const int AzimuthTicks = 628;
    /// <summary>Quarter turn. <c>randomDirection</c>'s cone clamp measures against
    /// <c>cos(HalfPi - coneCap)</c> and folds an out-of-cone direction back through it.</summary>
    private const float HalfPi = 1.5707964f;
    /// <summary>The fallback interpolation rate for an emitter with no lifetime, and the cone clamp's own
    /// iteration ceiling -- the engine's loop is unbounded and can only terminate on float luck.</summary>
    private const int MaxConeFolds = 8;

    // ---- the emitter's update mode, as MdlNodeEmitter::InternalCreateInstance @0x4af5c0 picks it ----
    private const int ModeFountain = 0, ModeSingle = 1, ModeExplosion = 2, ModeLightning = 3;
    // ---- the mover, as PartEmitter::Initialize @0x4aaaa0 picks it ----
    private const int MoveStandard = 0, MoveBezier = 1, MoveGrav = 2;

    /// <summary>Maximum seconds an Explosion emitter defers its one-shot burst while its texture is actively
    /// loading from <see cref="TexRegistry"/>, so short-lived spell explosions do not age out unseen on first cast.</summary>
    internal const float ExplosionTexWaitMax = 0.5f;

    /// <summary>The <c>MdlNodeEmitter</c> flag bits, each one an <c>Is*</c> accessor in the binary
    /// (<c>MdlNodeEmitter</c>'s flag word lists them). Read as a word once per emitter per frame
    /// instead of through eleven virtual calls.</summary>
    private const int FP2P = 1 << 0, FP2PSel = 1 << 1, FWind = 1 << 2,
                      FBounce = 1 << 4, FRandom = 1 << 5, FInherit = 1 << 6, FInheritVel = 1 << 7,
                      FInheritLocal = 1 << 8, FInheritPart = 1 << 10;

    /// <summary>One tracked emitter. The mode, the mover and the chunk verdict are the node's and never
    /// change, so they are resolved once when the slot is taken rather than per frame.</summary>
    private struct Slot
    {
        /// <summary>Slot index in <see cref="_tab"/> and the Verus-verified Rust pool.</summary>
        public int Index;
        /// <summary>The database part this slot belongs to, or -1 for a free slot. <see cref="Gen"/> is what
        /// makes it safe across a recycle.</summary>
        public int Part;
        /// <summary>The <see cref="DbId"/> generation of the object that owned <see cref="Part"/> when the slot
        /// was taken. A part index the database re-tenanted is a different emitter, and inheriting its
        /// population would show a stranger's particles at the new one's place.</summary>
        public uint Gen;
        /// <summary>The simulation state. The slot IS the emitter's memory, so it survives between frames
        /// rather than being stored back into an engine object.</summary>
        public EmitMut Mut;
        /// <summary>DB mode: the emitter texture, acquired when the slot opens and released when it closes.
        /// </summary>
        public uint Tex;
        /// <summary>Seconds spent deferring a pending Explosion detonation while <see cref="Tex"/> is actively
        /// loading, bounded by <see cref="ExplosionTexWaitMax"/>.</summary>
        public float TexWait;
        /// <summary>This emitter's block: <see cref="Base"/> records in the pool and the same number of
        /// entries in the pointer table, <see cref="Live"/> of them live and in order.</summary>
        public int Base, Cap, Live;
        /// <summary>Has <see cref="EmitterSim.Open"/> run for this tenant? A chunk emitter takes no pool block,
        /// so a zero <see cref="Cap"/> cannot stand in for "not resolved yet".</summary>
        public bool Opened;
        public int Mode, Mover;
        /// <summary>The particles are <c>CAurObject</c>s, so this emitter stays the engine's (ADR 0018):
        /// Alloy calls <c>AnimateParticles</c> and <c>RenderNothing</c> on it instead.</summary>
        public bool Chunk;
        /// <summary>True while any record in this slot holds a spawned chunk object in the scene.</summary>
        public bool ChunkActive;
        /// <summary>Frame last seen in the bucket, so a slot an area walked away from can be reclaimed --
        /// an emitter that is merely out of view never destructs.</summary>
        public int Seen;
        /// <summary>Squared camera distance, the sort's primary key.</summary>
        public float Dist;
        /// <summary>The sort's TIEBREAK, both halves of it: the owning Gob (two emitters only tie-break
        /// against each other when they share one) and the model's declared render order. Both are fixed for
        /// the emitter's life, so they are read once when the slot is taken.</summary>
        public IntPtr Gob;
        public short Order;
        /// <summary>Per-emitter random state. Seeded from the pointer so two copies of one effect do not
        /// spawn in lockstep, and advanced only here so a SelfCheck can drive the whole simulation
        /// deterministically.</summary>
        public uint Rng;
    }

    private const byte FindFull = 0, FindHit = 1, FindNew = 2, FindReclaimed = 3;
    private const byte ReserveFail = 0, ReserveOk = 1, ReserveGrew = 2;

    [StructLayout(LayoutKind.Sequential)]
    private struct NativeFindOutcome
    {
        public byte Action, Pad0, Pad1, Pad2;
        public int Slot;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct NativeGrowOutcome
    {
        public byte Status, Capped, Pad0, Pad1;
        public uint ArenaCap, OldBase, OldCap, OldLive, NewBase, NewCap;
    }

    [StructLayout(LayoutKind.Sequential)]
    internal struct NativeDrawKey
    {
        public uint Slot, DistOrd;
        public ulong Gob;
        public short Order, Pad0;
        public uint Pad1;
    }

    [DllImport("cxrs")] private static extern IntPtr cxrs_emitter_pool_new(int maxEmitters, int maxParts, uint minSlots, uint maxSlots);
    [DllImport("cxrs")] private static extern void cxrs_emitter_pool_free(IntPtr p);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_emitter_pool_set_frame(IntPtr p, int frame);
    [DllImport("cxrs"), SuppressGCTransition] private static extern int cxrs_emitter_pool_tab_n(IntPtr p);
    [DllImport("cxrs"), SuppressGCTransition] private static extern int cxrs_emitter_pool_arena_cap(IntPtr p);
    [DllImport("cxrs"), SuppressGCTransition] private static extern int cxrs_emitter_pool_slot_top(IntPtr p);
    [DllImport("cxrs"), SuppressGCTransition] private static extern int cxrs_emitter_pool_map_entry(IntPtr p, int part);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_emitter_pool_set_map_raw(IntPtr p, int part, int val);
    [DllImport("cxrs"), SuppressGCTransition] private static extern int cxrs_emitter_pool_find_db(IntPtr p, int part, uint slotGen, NativeFindOutcome* o);
    [DllImport("cxrs")] private static extern int cxrs_emitter_pool_forget_part(IntPtr p, int part);
    [DllImport("cxrs")] private static extern void cxrs_emitter_pool_reset_slot(IntPtr p, int slot);
    [DllImport("cxrs"), SuppressGCTransition] private static extern byte cxrs_emitter_pool_grow_slot(IntPtr p, int slot, int wantRaw, NativeGrowOutcome* o);
    [DllImport("cxrs"), SuppressGCTransition] private static extern int cxrs_emitter_pool_free_count(IntPtr p);
    [DllImport("cxrs"), SuppressGCTransition] private static extern int cxrs_emitter_pool_sync_arena_cap(IntPtr p, uint cap);
    [DllImport("cxrs")] private static extern byte cxrs_emitter_pool_reserve_arena(IntPtr p, uint want);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_emitter_pool_set_live(IntPtr p, int slot, int live);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_emitter_pool_touch_seen(IntPtr p, int slot);
    [DllImport("cxrs")] private static extern int cxrs_emitter_pool_reclaim_one(IntPtr p);
    [DllImport("cxrs")] private static extern void cxrs_emitter_pool_reset_all(IntPtr p);
    [DllImport("cxrs")] private static extern void cxrs_emitter_pool_seed_slot(IntPtr p, int slot, int part);
    [DllImport("cxrs"), SuppressGCTransition] private static extern uint cxrs_emitter_round_block(int want, uint maxSlots);
    [DllImport("cxrs"), SuppressGCTransition] private static extern uint cxrs_emitter_dist_ord(float dist);
    [DllImport("cxrs"), SuppressGCTransition] private static extern int cxrs_emitter_draw_key_before(NativeDrawKey* a, NativeDrawKey* b);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_emitter_sort_draw_keys(NativeDrawKey* keys, nuint count);
    [DllImport("cxrs"), SuppressGCTransition] internal static extern int cxrs_emitter_order_round_gas(NativeDrawKey* keys, nuint count);

    private readonly struct PartMapView
    {
        public int this[int part]
        {
            get => (uint)part < (uint)_tables.SlotOfPart.Length ? _tables.SlotOfPart[part] : 0;
            set
            {
                if ((uint)part < (uint)_tables.SlotOfPart.Length) _tables.SlotOfPart[part] = value;
                cxrs_emitter_pool_set_map_raw(_emitterPool, part, value);
            }
        }
    }

    private const byte SleepNone = 0, SleepIdle = 1, SleepRate0 = 2,
                       SleepLightningNoTarget = 3, SleepCulled = 4, SleepTrailIdle = 5,
                       SleepFountainWait = 6;

    private struct SleepEntry
    {
        public byte Kind, Mode, RequiresSeed, IsVpr, KnowNotMist, HasRefChild, NeedTarget, WasInView,
                    ExpectHasSlot, HasBirthRate, ExpectChunk, IsEffect, HasWind,
                    TracksMotion, InheritsLocal, InheritsPart, InheritsVel, HadBlock;
        /// <summary>The view plane that last put a culled emitter out of view, tested first next frame.</summary>
        public byte OutPlane;
        public int ExpectSlot, Obj, Node, ObjPartFirst, ObjPartCount, ObjComposeCount, NextFree;
        public ModelDef? Model, ObjModel;
        public long PartMark, PoseClock;
        public uint ObjGen, PartId;
        public float Radius, Growth, WindLen, BirthRate, Spacing;
        public Vector3 Pos, OwnerPos;
    }

    private sealed class TableState
    {
        public Slot[] Tab = new Slot[InitialEmitters];
        public int TabN;
        public int[] Order = new int[InitialEmitters];
        public NativeDrawKey[] DrawKeys = new NativeDrawKey[InitialEmitters];
        public int OrderN;
        public int ArenaCap;
        public readonly int[] SlotOfPart = new int[SceneDb.MaxParts];
        public readonly ushort[] CenMask = new ushort[SceneDb.MaxParts];
        public readonly uint[] CenId = new uint[SceneDb.MaxParts];
        public readonly long[] CenMark = new long[SceneDb.MaxParts];
        public readonly int[] SleepIdxPlus1 = new int[SceneDb.MaxParts];
        public SleepEntry[] Sleep = new SleepEntry[256];
        public int SleepCount, SleepFreeHead = -1;
        public int[] SceneParts = new int[InitialEmitters];
        public int ScenePartCount;
        public uint SceneCacheVal, SceneCacheEmitRev;
        public long SceneCacheSceneClock = -1;
        public int SceneCacheDead, SceneCacheNoScene, SceneCacheOtherScene;
        public bool SceneCacheValid;
        public bool HasStepWind;
        public float StepWind;
    }

    private static readonly IntPtr _emitterPool = cxrs_emitter_pool_new(MaxEmitters, SceneDb.MaxParts, MinSlots, MaxSlots);
    private static readonly TableState _tables = new();
    private static Slot[] _tab => _tables.Tab;
    private static int _tabN { get => _tables.TabN; set => _tables.TabN = value; }
    private static int[] _order => _tables.Order;
    private static int _orderN { get => _tables.OrderN; set => _tables.OrderN = value; }
    /// <summary>Slot index by part, plus one, mirrored in <see cref="TableState.SlotOfPart"/> and backed by the
    /// Verus-verified Rust emitter pool.</summary>
    private static readonly PartMapView _slotOfPart = default;

    private static float StepWindLength() => _tables.HasStepWind ? _tables.StepWind : AlloyWind.Base.Length();

    private static byte* _pool;
    private static NativeBuffer<IntPtr> _ptrs;

    private static ExtenderLog? _log;
    private static EngineList _bucket;
    private static float* _dt;
    private static PartGetWorldFn _getWorld;
    private static AnimateParticlesFn _animate;
    private static RenderNothingFn _renderNothing;
    private static IntPtr* _currentCamera;

    /// <summary>Resolved and ready to take the walk? <see cref="RspShim"/> chains <see cref="Missing"/> into
    /// its own stand-down list, so a false here takes the WHOLE Alloy path with it rather than leaving an
    /// Alloy frame with the engine's emitter code running inside it.</summary>
    internal static bool Armed { get; private set; }
    /// <summary>The first symbol that did not resolve, or null. Read by <see cref="RspShim.Install"/>, the
    /// way <see cref="DoorFade"/> is.</summary>
    internal static string? Missing { get; private set; }

    private static int _resets;
    private static int _frame;
    private static int _emitters, _particles, _spawned, _died, _chunk, _p2pNoTarget,
                       _capped, _reclaimed, _full, _foreign;
    /// <summary>The largest block any emitter's own parameters asked for this period, and births actually
    /// LOST to a full block -- the pair that says whether our ceiling costs a visible particle.</summary>
    private static int _capPeak, _capLost;
    private static bool _capSaid;

    /// <summary>Births a full block refused. EVERY one of them: the engine has no per-emitter ceiling
    /// (<c>operator new</c> on an empty recycle list, <c>FountainEmitter::Update</c> @0x4b1c70), so a refusal
    /// here is always a particle vanilla would have drawn. Loud once, counted after.</summary>
    private static void CapLost(int n)
    {
        if (n <= 0) return;
        _capLost += n;
        if (_capSaid) return;
        _capSaid = true;
        _log?.Always($"EmitterSim: an emitter's block is full and it is losing births -- {n} on this step. Its "
                   + $"parameters asked for {_capPeak} particles against the {MaxSlots}-particle arena; vanilla "
                   + "has no ceiling at all. Widen Want if the burst is what overran the block it was sized "
                   + "for. Counted, not repeated, from here on");
    }

    /// <summary>Clamp a birth burst to what the block can still hold, counting what that costs.</summary>
    private static int Room(ref Slot slot, int births)
    {
        RustP18EmitRoomOut rm = RustHost.P18SceneEmitRoom(slot.Cap, slot.Live, births);
        if (rm.Lost > 0) CapLost(rm.Lost);
        return rm.Admitted;
    }

    internal static void Install(ExtenderLog log, HookService hooks)
    {
        _log = log;
        _bucket = new EngineList(Native.Sym(SymbolMap.EmitterBucket));
        _dt = (float*)Native.Sym(SymbolMap.DeltaT);
        _currentCamera = (IntPtr*)Native.Sym(SymbolMap.CurrentCamera);
        _getWorld = EngineFn.PartGetWorld;
        _animate = EngineFn.AnimateParticles;
        _renderNothing = EngineFn.RenderNothing;
        AurXform.Resolve();

        // Item 7 of the standards review: this used to name CurrentScene for an unresolved CAMERA.
        // CX-104: emitterbucket is NOT on this list any more. The population is SceneParts' registry, and the
        // bucket is kept resolved only for the /buckets emitters 0 A/B and the validator -- so a global that
        // does not resolve no longer stands the whole Alloy path down over a list nothing reads.
        Missing = _dt == null ? SymbolMap.DeltaT
                : _currentCamera == null ? SymbolMap.CurrentCamera
                : _getWorld == null ? SymbolMap.PartGetWorld
                : _animate == null ? SymbolMap.AnimateParticles
                : _renderNothing == null ? SymbolMap.RenderNothing
                : !AurXform.Ready ? AurXform.Missing : null;
        if (Missing != null)
        {
            log.Always($"EmitterSim: {Missing} did not resolve -- the owned simulation cannot run, so the "
                     + "whole Alloy path stands down (RspShim chains this) and the engine renders the frame. "
                     + "Handing the walk back mid-frame is not on offer: that would put the engine's emitter "
                     + "code back inside an Alloy frame, which is what CX-81 tier 1 removes");
            return;
        }
        Armed = true;
        log.Info($"EmitterSim: armed and {(Enabled.V ? "ON" : "IDLE")} -- Scene::DoEmitterBucket replaced "
               + "(/emitsim enabled 0 freezes every particle; nothing else steps them)");
    }

    // ---- the walk ------------------------------------------------------------------------------------

    /// <summary>The same walk over the scene database: the population is <see cref="DbInputs"/>'s emitter
    /// table, the parameters are the parsed model's blended with the animation channels, and the per-emitter
    /// state lives in the slot. Runs once per FRAME, not once per view -- <paramref name="frame"/> is the
    /// feed's own counter, so a second world view re-enrols the same particles instead of stepping them twice.
    /// </summary>
    internal static void StepDb(DbId scene, int frame)
    {
        if (!Armed || !Enabled.V || _dt == null) return;
        long tEmit = FrameZones.Now;
        bool stepping = frame != _dbFrame;
        _dbFrame = frame;
        if (stepping) _frame++;
        cxrs_emitter_pool_set_frame(_emitterPool, _frame);
        float dt = stepping ? *_dt : 0f;
        if (stepping) { _dtSum += dt; _steps++; }
        // The engine's gate is Scene::IsAnimating @0x55e000, whose whole body is the cached byte at
        // Scene+0xb9 that Scene::Animate writes. Its DB twin is SceneDb.SceneAnimating, and beside it sits
        // SceneAnimOn -- the Enable/DisableAnimations switch, which is a different flag. TODAY NEITHER IS
        // TRUE for a DB world scene: nothing writes the first at all, and the second reads false (measured,
        // see UngatedOnce). Holding on that would freeze every particle in the world for the whole session,
        // so the step runs and the period line names which gate answered.
        bool animating = DbScene.IsAnimating(scene) || DbAnim.IsSceneAnimating(scene);
        if (!animating && stepping) { animating = true; _ungated++; UngatedOnce(scene); }
        Vector3 eye = FrameInputs.HasCamera ? FrameInputs.CameraPos : Vector3.Zero;
        _eye = eye; _hasEye = FrameInputs.HasCamera;
        bool cull = BuildViewPlanes();

        _chunks.DeferDepth++;
        float stepWind = AlloyWind.Base.Length();
        _tables.StepWind = stepWind;
        _tables.HasStepWind = true;
        try
        {
            _tables.OrderN = 0;
            _inView = 0; _outOfView = 0;
            _dbAnim = animating; _dbScene = scene.Value;
            _dbDisabled = 0; _dbNoDef = 0;
            _dbRMin = float.MaxValue; _dbRMax = 0f;
            bool airOn = AirScene.On();
            EnsureSceneCache(scene);
            _dbDead = _tables.SceneCacheDead;
            _dbNoScene = _tables.SceneCacheNoScene;
            _dbOtherScene = _tables.SceneCacheOtherScene;
            int count = _tables.ScenePartCount;
            int[] sceneParts = _tables.SceneParts;
            uint wantScene = scene.Value;
            Emitter e = default;
            for (int k = 0; k < count; k++)
            {
                int part = sceneParts[k];
                if (!SceneDb.Parts.LiveAt(part)) { _dbDead++; _tables.SceneCacheValid = false; continue; }
                DbId obj = SceneDb.PartObj[part];
                if (!SceneDb.Objects.Valid(obj) || SceneDb.ObjScene[obj.Index].Value != wantScene)
                {
                    if (SceneDb.Objects.Valid(obj) && SceneDb.ObjScene[obj.Index].IsNull) _dbNoScene++;
                    else _dbOtherScene++;
                    _tables.SceneCacheValid = false;
                    continue;
                }
                if (!SceneDb.ObjVisible[obj.Index]) { _dbDisabled++; Census(part, "disabled"); continue; }
                if (TrySleepSkip(part, obj, cull, stepping, animating, airOn, stepWind, dt))
                    continue;
                ref Matrix4x4 pw = ref SceneDb.PartWorld[part];
                var pos = new Vector3(pw.M41, pw.M42, pw.M43);
                if (!CullDbFast(part, obj, pos, out EmitterPre pre))
                { _dbNoDef++; Census(part, "no-def"); continue; }
                float radius = pre.Radius;
                if (radius < _dbRMin) _dbRMin = radius;
                if (radius > _dbRMax) _dbRMax = radius;
                bool inView = !cull || InView(pre.Pos, radius);
                bool dump = _dbDumped < DbDumpMax || (pre.Mode == ModeLightning && _dbBoltDumped++ < DbDumpMax);
                if (!inView)
                {
                    _outOfView++;
                    bool told = dump && FillDbFromPre(in pre, ref e);
                    if (told) DumpDb(in e, false, eye);
                    if (Census(part, "culled") && (told || FillDbFromPre(in pre, ref e))) CensusParams(in e);
                    if (stepping && animating && !dump)
                        TryEnrollCulledSleep(part, in pre, airOn, stepWind);
                    continue;
                }
                int mapVal = (uint)part < (uint)_tables.SlotOfPart.Length ? _tables.SlotOfPart[part] : 0;
                int existSlot = mapVal - 1;
                bool hasSlot = (uint)existSlot < (uint)_tabN && _tab[existSlot].Part == part && _tab[existSlot].Gen == obj.Gen;
                bool hasLive = hasSlot && (_tab[existSlot].Live > 0 || _tab[existSlot].ChunkActive);
                if (!dump && !hasLive && (!hasSlot || (_tab[existSlot].Opened && _tab[existSlot].Chunk == pre.Def.IsChunk))
                    && TrySkipIdleDb(part, in pre, hasSlot, existSlot, stepping, animating, dt, ref e, out byte sleepKind))
                {
                    if (sleepKind != SleepNone)
                        EnrollSleep(part, in pre, sleepKind, inView: true, hasSlot, existSlot, airOn, stepWind);
                    continue;
                }
                if (dump)
                {
                    FillDbFromPre(in pre, ref e);
                    DumpDb(in e, true, eye);
                }
                else
                {
                    FillDbForSim(in pre, ref e);
                }
                _inView++;
                int s = hasSlot ? existSlot : FindDb(part, obj.Gen);
                if (s < 0) { _full++; continue; }
                ref Slot slot = ref _tab[s];
                if (!slot.Opened && !Open(ref slot, in e)) { Reset(s); _full++; continue; }
                if (slot.Part < 0) continue;
                slot.Seen = _frame;
                cxrs_emitter_pool_touch_seen(_emitterPool, s);
                e.M = slot.Mut;

                if (slot.Chunk)
                {
                    if (stepping && animating) Advance(ref slot, ref e, IntPtr.Zero, dt);
                    else if (stepping) _held++;
                    if (slot.Part < 0) continue;
                    slot.Mut = e.M;
                    ChunkSync(ref slot, in e);
                    _chunk++;
                    continue;
                }
                int fade0 = _fadeExit, rate0 = _rate0;
                if (stepping && animating) StepOne(ref slot, ref e, dt);
                else if (stepping) _held++;
                if (slot.Part < 0) continue;
                slot.Mut = e.M;
                if (slot.Live <= 0)
                {
                    string verdict = _fadeExit != fade0 ? "faded" : _rate0 != rate0 ? "rate0" : "empty";
                    if (Census(part, verdict))
                    {
                        if (!dump) { int dt0 = DbTargets; FillDbFromPre(in pre, ref e); DbTargets = dt0; }
                        CensusParams(in e);
                    }
                    if (stepping && animating && _fadeExit == fade0 && _rate0 == rate0) _idle++;
                    continue;
                }
                // The pass declines an emitter whose texture is not drawable, so "live" is only said once it is.
                bool drawable = TexNameOf(ref slot) != 0;
                if (Census(part, drawable ? "live" : "no-texture"))
                {
                    if (!dump) { int dt0 = DbTargets; FillDbFromPre(in pre, ref e); DbTargets = dt0; }
                    CensusParams(in e);
                }
                if (!drawable) NoteNoTexture(ref slot);

                slot.Dist = (eye - e.OwnerPos).LengthSquared();
                if (_tables.OrderN >= _tables.Order.Length) EnsureTabCapacity(_tables.OrderN + 1);
                if (_tables.OrderN < _tables.Order.Length) _tables.Order[_tables.OrderN++] = s;
                _emitters++;
                _particles += slot.Live;
            }
            SortDrawOrder();
            for (int i = 0; i < _tables.OrderN; i++)
            {
                int s = _tables.Order[i];
                if ((uint)s >= (uint)_tables.TabN) continue;
                ref Slot slot = ref _tab[s];
                if (slot.Part < 0 || slot.Live <= 0) continue;
                EnrollSlot(ref slot, TexNameOf(ref slot));
            }
            if (stepping) Reclaim();
        }
        finally
        {
            _tables.HasStepWind = false;
            _chunks.DeferDepth--;
            FlushChunkDestroys();
        }
        FrameZones.Add(FrameZones.Zone.Emit, tEmit);
    }

    /// <summary>Hand one stepped emitter's particles to the draw pass, drawn with texture name <paramref name="tex"/>.</summary>
    private static void EnrollSlot(ref Slot slot, uint tex)
    {
        fixed (IntPtr* block = _ptrs.Span[slot.Base..])
            Particles.Enroll(IntPtr.Zero, slot.Part, tex, IntPtr.Zero, block, slot.Live, slot.Cap);
    }

    /// <summary>The feed frame the DB walk last stepped on, so two world views of one frame do not advance the
    /// simulation twice.</summary>
    private static int _dbFrame = -1;

    /// <summary>The DB walk's own verdict counts, for the period line. "No particles in DB mode" has five
    /// different causes and only the split says which: a dead table entry, a disabled part or invisible
    /// object, an emitter belonging to another scene's view, a part whose model has no emitter declaration,
    /// and the cull.</summary>
    private static int _dbDead, _dbDisabled, _dbOtherScene, _dbNoScene, _dbNoDef;
    private static bool _dbAnim;
    private static uint _dbScene;
    private static float _dbRMin, _dbRMax;
    private static bool _saidHeld;

    /// <summary>Steps taken with NEITHER scene animate column answering. Counted every frame and named once:
    /// this is a real departure from the engine's rule, and the moment seam-anim writes
    /// <see cref="SceneDb.SceneAnimating"/> it stops happening by itself.</summary>
    private static int _ungated;

    /// <summary>The DB twin of <c>/emitsim dump</c>, taken once at boot: every emitter this scene holds, with
    /// the parameters that decide whether it draws anything at all. "No flames" has a different fix for each
    /// of mode, birth rate, lifespan and texture, and no counter can tell them apart.</summary>
    private const int DbDumpMax = 12;
    private static int _dbDumped;

    /// <summary>Maintain a dense list of emitters attached to <paramref name="scene"/>, rebuilt only when
    /// emitter registration or scene membership changes so detached <c>no-scene</c> emitters cost zero per frame.</summary>
    private static void EnsureSceneCache(DbId scene)
    {
        TableState t = _tables;
        uint emitRev = DbInputs.EmitterRev;
        long sceneClock = SceneDb.Scenes.MarkClock;
        uint want = scene.Value;
        if (t.SceneCacheValid
            && t.SceneCacheVal == want
            && t.SceneCacheEmitRev == emitRev
            && t.SceneCacheSceneClock == sceneClock)
            return;

        ReadOnlySpan<int> parts = DbInputs.EmitterParts;
        int count = parts.Length;
        if (t.SceneParts.Length < count)
        {
            int cap = t.SceneParts.Length;
            while (cap < count && cap < MaxEmitters) cap = Math.Min(MaxEmitters, cap * 2);
            if (cap > t.SceneParts.Length) t.SceneParts = new int[cap];
        }
        int n = 0, dead = 0, noScene = 0, otherScene = 0;
        for (int k = 0; k < count; k++)
        {
            int p = parts[k];
            if (!SceneDb.Parts.LiveAt(p)) { dead++; continue; }
            DbId obj = SceneDb.PartObj[p];
            if (!SceneDb.Objects.Valid(obj))
            {
                otherScene++;
                if (_cenNoScene < 8 && Census(p, "other-scene")) _cenNoScene++;
                DumpSkipped(p, obj, scene);
                continue;
            }
            DbId objScene = SceneDb.ObjScene[obj.Index];
            if (objScene.Value != want)
            {
                if (objScene.IsNull) noScene++;
                else otherScene++;
                if (_cenNoScene < 8 && Census(p, objScene.IsNull ? "no-scene" : "other-scene")) _cenNoScene++;
                DumpSkipped(p, obj, scene);
                continue;
            }
            if (n < t.SceneParts.Length) t.SceneParts[n++] = p;
        }
        t.ScenePartCount = n;
        t.SceneCacheVal = want;
        t.SceneCacheEmitRev = emitRev;
        t.SceneCacheSceneClock = sceneClock;
        t.SceneCacheDead = dead;
        t.SceneCacheNoScene = noScene;
        t.SceneCacheOtherScene = otherScene;
        t.SceneCacheValid = true;
    }

    private static void WakeSleep(int part)
    {
        if ((uint)part >= (uint)_tables.SleepIdxPlus1.Length) return;
        int sidx = _tables.SleepIdxPlus1[part] - 1;
        if (sidx < 0) return;
        _tables.SleepIdxPlus1[part] = 0;
        _tables.Sleep[sidx] = default;
        _tables.Sleep[sidx].NextFree = _tables.SleepFreeHead;
        _tables.SleepFreeHead = sidx;
    }

    /// <summary>Matches <c>PartEmitter::AnimateParticles</c> @0x5ac660: an emitter pauses while its tile or
    /// static placeable is roof-faded (<see cref="SceneDb.PartFade"/>) or veiled by fog of war
    /// (<see cref="SceneDb.PartReveal"/>).</summary>
    private static bool IsPartFaded(int part) => SceneDb.PartFade[part] < 1f || SceneDb.PartReveal[part] < 1f;

    private static bool TrySleepSkip(int part, DbId obj, bool cull, bool stepping, bool animating,
                                     bool airOn, float stepWind, float dt)
    {
        if ((uint)part >= (uint)_tables.SleepIdxPlus1.Length) return false;
        int sidx = _tables.SleepIdxPlus1[part] - 1;
        if (sidx < 0) return false;

        int o = obj.Index;
        ref SleepEntry sl = ref _tables.Sleep[sidx];
        if (!stepping || !animating
            || sl.Obj != o || sl.ObjGen != obj.Gen
            || sl.PartId != SceneDb.Parts.IdAt(part).Value
            || _dbDumped < DbDumpMax || (sl.Mode == ModeLightning && _dbBoltDumped < DbDumpMax)
            || !ReferenceEquals(SceneDb.PartModel[part], sl.Model)
            || SceneDb.PartNode[part] != sl.Node
            || !ReferenceEquals(SceneDb.ObjModel[o], sl.ObjModel))
        {
            WakeSleep(part);
            return false;
        }

        // Dedicated fast path for out-of-view emitters: StepDb culls before checking fade, detonate,
        // live slot particles, or motion tracking, so culled emitters stay asleep until they re-enter view.
        if (sl.Kind == SleepCulled)
        {
            if (sl.IsEffect == 0)
            {
                if (sl.HasWind != 0 && stepWind != sl.WindLen)
                { WakeSleep(part); return false; }
                if (sl.NeedTarget != 0
                    && (SceneDb.ObjPartFirst[o] != sl.ObjPartFirst || SceneDb.ObjPartCount[o] != sl.ObjPartCount
                        || (sl.HasRefChild != 0 && TargetObj(part, o, out _))))
                { WakeSleep(part); return false; }
                if (sl.ExpectChunk != 0)
                {
                    int cmv = (uint)part < (uint)_tables.SlotOfPart.Length ? _tables.SlotOfPart[part] : 0;
                    int ces = cmv - 1;
                    if ((uint)ces < (uint)_tabN && _tab[ces].Part == part && _tab[ces].Gen == obj.Gen
                        && (_tab[ces].Live > 0 || _tab[ces].ChunkActive))
                    { WakeSleep(part); return false; }
                }
                int cblk = DbEmitterChannels.BlockOf(part);
                if (cblk >= 0)
                {
                    long mark = SceneDb.Parts.MarkAt(part);
                    if (sl.HadBlock == 0 || mark != sl.PartMark)
                    {
                        sl.Growth = ReachGrowth(o);
                        sl.Radius = ViewRadiusFromBlock(sl.Model!.Nodes[sl.Node], cblk, sl.HasWind != 0 ? stepWind : 0f, sl.Growth);
                        sl.PartMark = mark;
                        sl.HadBlock = 1;
                    }
                }
                else if (sl.HadBlock != 0)
                { WakeSleep(part); return false; }
            }
            int cCompose = DbAnim.ComposeCount[o];
            long cPose = SceneDb.PartPoseClock[part];
            Vector3 cPos;
            if (cCompose == sl.ObjComposeCount && cPose == sl.PoseClock)
            {
                cPos = sl.Pos;
            }
            else
            {
                // The object grew while its emitter slept: the radius is too small for it. The slack keeps a turning
                // object's rounding from waking it.
                if (sl.IsEffect == 0 && ReachGrowth(o) > sl.Growth * 1.01f) { WakeSleep(part); return false; }
                ref Matrix4x4 pw = ref SceneDb.PartWorld[part];
                cPos = new Vector3(pw.M41, pw.M42, pw.M43);
                sl.Pos = cPos;
                sl.ObjComposeCount = cCompose;
                sl.PoseClock = cPose;
            }
            if (!cull || (_viewPlanes[sl.OutPlane].SignedDistance(cPos) >= -sl.Radius
                          && InView(cPos, sl.Radius, out sl.OutPlane)))
            {
                WakeSleep(part);
                return false;
            }
            if (sl.Radius < _dbRMin) _dbRMin = sl.Radius;
            if (sl.Radius > _dbRMax) _dbRMax = sl.Radius;
            _outOfView++;
            return true;
        }

        if (IsPartFaded(part)
            || SceneDb.PartDetonate[part] != 0
            || (sl.HasWind != 0 && sl.IsEffect == 0 && stepWind != sl.WindLen))
        {
            WakeSleep(part);
            return false;
        }

        int blk = DbEmitterChannels.BlockOf(part);
        if (blk >= 0)
        {
            switch (sl.Kind)
            {
                case SleepRate0:
                    if ((int)DbEmitterChannels.At(blk, _chBlock[ChBirthRate]).X > 0)
                    { WakeSleep(part); return false; }
                    break;
                case SleepIdle:
                    if (sl.Mode == ModeExplosion)
                    {
                        if (DbEmitterChannels.At(blk, _chBlock[ChDetonate]).X != 0f)
                        { WakeSleep(part); return false; }
                    }
                    else if (sl.Mode == ModeSingle)
                    {
                        if ((int)DbEmitterChannels.At(blk, _chBlock[ChBirthRate]).X != 0)
                        { WakeSleep(part); return false; }
                    }
                    else if (sl.Mode == ModeLightning)
                    {
                        if ((int)DbEmitterChannels.At(blk, _chBlock[ChBirthRate]).X > 0)
                        { WakeSleep(part); return false; }
                    }
                    break;
                case SleepLightningNoTarget:
                    if ((int)DbEmitterChannels.At(blk, _chBlock[ChBirthRate]).X <= 0)
                    { WakeSleep(part); return false; }
                    break;
                case SleepTrailIdle:
                case SleepFountainWait:
                    if (DbEmitterChannels.At(blk, _chBlock[ChBirthRate]).X != sl.BirthRate)
                    { WakeSleep(part); return false; }
                    break;
            }
        }
        else if (sl.HadBlock != 0)
        {
            WakeSleep(part);
            return false;
        }

        if (sl.Mode == ModeLightning || sl.HasRefChild != 0)
        {
            if (SceneDb.ObjPartFirst[o] != sl.ObjPartFirst || SceneDb.ObjPartCount[o] != sl.ObjPartCount
                || (sl.HasRefChild != 0 && TargetObj(part, o, out _)))
            {
                WakeSleep(part);
                return false;
            }
        }

        int mapVal = (uint)part < (uint)_tables.SlotOfPart.Length ? _tables.SlotOfPart[part] : 0;
        int existSlot = mapVal - 1;
        bool hasSlot = (uint)existSlot < (uint)_tabN && _tab[existSlot].Part == part && _tab[existSlot].Gen == obj.Gen;
        if (hasSlot != (sl.ExpectHasSlot != 0)
            || (hasSlot && (existSlot != sl.ExpectSlot || !_tab[existSlot].Opened
                            || _tab[existSlot].Chunk != (sl.ExpectChunk != 0)
                            || _tab[existSlot].Live > 0 || _tab[existSlot].ChunkActive)))
        {
            WakeSleep(part);
            return false;
        }

        int objCompose = DbAnim.ComposeCount[o];
        long poseClock = SceneDb.PartPoseClock[part];
        bool posChanged = objCompose != sl.ObjComposeCount || poseClock != sl.PoseClock;
        Vector3 pos;
        float d2 = 0f;
        if (!posChanged)
        {
            pos = sl.Pos;
        }
        else
        {
            ref Matrix4x4 pw = ref SceneDb.PartWorld[part];
            pos = new Vector3(pw.M41, pw.M42, pw.M43);
            d2 = Vector3.DistanceSquared(pos, sl.Pos);
        }

        bool inView = !cull || InView(pos, sl.Radius);
        if (!inView)
        {
            // Transitioning out of view wakes once so StepDb immediately re-enrolls the emitter in SleepCulled.
            WakeSleep(part);
            return false;
        }

        if ((airOn && sl.KnowNotMist == 0)
            || (sl.WasInView == 0 && !CensusAlreadyStamped(part, sl.Kind == SleepRate0 ? "rate0" : "empty")))
        {
            WakeSleep(part);
            return false;
        }

        if (sl.Kind == SleepTrailIdle)
        {
            ref Slot tr = ref _tab[existSlot];
            Vector3 ownerPos = sl.InheritsLocal != 0 ? SceneDb.ObjWorld[o].Translation : sl.OwnerPos;
            bool ownerMoved = sl.InheritsLocal != 0 && Vector3.DistanceSquared(ownerPos, sl.OwnerPos) > 1e-12f;
            if (posChanged || ownerMoved)
            {
                if (sl.InheritsVel != 0)
                { WakeSleep(part); return false; }
                if (d2 > 1e-12f || ownerMoved)
                {
                    Vector3 prevPos = sl.InheritsLocal != 0 ? tr.Mut.Pos + (ownerPos - tr.Mut.PrevWorldPos) : tr.Mut.Pos;
                    Vector3 lead = pos - prevPos + tr.Mut.P2pLeftover;
                    if ((int)(sl.BirthRate * lead.Length()) > 0)
                    { WakeSleep(part); return false; }
                    tr.Mut.PrevPos = prevPos;
                    tr.Mut.Pos = pos;
                    tr.Mut.P2pLeftover = lead;
                    if (sl.InheritsLocal != 0) tr.Mut.PrevWorldPos = ownerPos;
                    else if (sl.InheritsPart != 0) tr.Mut.PrevWorldPos = pos;
                }
                sl.Pos = pos;
                sl.OwnerPos = ownerPos;
                sl.ObjComposeCount = objCompose;
                sl.PoseClock = poseClock;
            }
            tr.Mut.Birthing = 1;
            if (_frame - tr.Seen >= 32)
            {
                tr.Seen = _frame;
                cxrs_emitter_pool_touch_seen(_emitterPool, existSlot);
            }
            if (sl.Radius < _dbRMin) _dbRMin = sl.Radius;
            if (sl.Radius > _dbRMax) _dbRMax = sl.Radius;
            sl.WasInView = 1;
            _inView++;
            _idle++;
            return true;
        }

        if (sl.Kind == SleepFountainWait)
        {
            ref Slot fn = ref _tab[existSlot];
            float acc = fn.Mut.SpawnAcc + dt;
            if (acc >= sl.Spacing)
            {
                WakeSleep(part);
                return false;
            }
            fn.Mut.SpawnAcc = acc;
            fn.Mut.Birthing = 1;
            Vector3 ownerPos = sl.InheritsLocal != 0 ? SceneDb.ObjWorld[o].Translation : sl.OwnerPos;
            if (posChanged || (sl.InheritsLocal != 0 && Vector3.DistanceSquared(ownerPos, sl.OwnerPos) > 1e-12f))
            {
                fn.Mut.PrevPos = sl.InheritsLocal != 0 ? fn.Mut.Pos + (ownerPos - fn.Mut.PrevWorldPos) : fn.Mut.Pos;
                fn.Mut.Pos = pos;
                if (sl.InheritsLocal != 0) fn.Mut.PrevWorldPos = ownerPos;
                else if (sl.InheritsPart != 0) fn.Mut.PrevWorldPos = pos;
                sl.Pos = pos;
                sl.OwnerPos = ownerPos;
                sl.ObjComposeCount = objCompose;
                sl.PoseClock = poseClock;
            }
            if (_frame - fn.Seen >= 32)
            {
                fn.Seen = _frame;
                cxrs_emitter_pool_touch_seen(_emitterPool, existSlot);
            }
            if (sl.Radius < _dbRMin) _dbRMin = sl.Radius;
            if (sl.Radius > _dbRMax) _dbRMax = sl.Radius;
            sl.WasInView = 1;
            _inView++;
            _idle++;
            return true;
        }

        if (sl.RequiresSeed != 0)
        {
            if (sl.IsVpr != 0)
            {
                if (d2 > 1e-4f || !hasSlot || _tab[existSlot].Mut.Seeded == 0
                    || Vector3.DistanceSquared(pos, _tab[existSlot].Mut.Pos) > 1e-4f)
                { WakeSleep(part); return false; }
            }
            else if (posChanged)
            {
                float maxStep = 7.5f * dt;
                if (dt > 1e-4f && d2 > maxStep * maxStep && d2 <= 36f)
                { WakeSleep(part); return false; }
                sl.Pos = pos;
                sl.ObjComposeCount = objCompose;
                sl.PoseClock = poseClock;
                if (hasSlot)
                {
                    _tab[existSlot].Mut.PrevPos = pos;
                    _tab[existSlot].Mut.Pos = pos;
                }
            }
        }
        else if (posChanged)
        {
            sl.Pos = pos;
            sl.ObjComposeCount = objCompose;
            sl.PoseClock = poseClock;
            if (hasSlot && sl.TracksMotion != 0 && d2 > 1e-6f)
                _tab[existSlot].Mut.Seeded = 0;
        }

        if (sl.Radius < _dbRMin) _dbRMin = sl.Radius;
        if (sl.Radius > _dbRMax) _dbRMax = sl.Radius;
        sl.WasInView = 1;
        if (hasSlot)
        {
            if (sl.Mode == ModeExplosion)
            {
                _tab[existSlot].Mut.ModeClock = 0f;
                _tab[existSlot].Mut.FastSteps = 0;
            }
            if (sl.RequiresSeed != 0 && _frame - _tab[existSlot].Seen >= 32)
            {
                _tab[existSlot].Seen = _frame;
                cxrs_emitter_pool_touch_seen(_emitterPool, existSlot);
            }
        }
        _inView++;
        if (sl.Kind == SleepRate0) _rate0++;
        else
        {
            _idle++;
            if (sl.Kind == SleepLightningNoTarget) _p2pNoTarget++;
        }
        return true;
    }

    private static void TryEnrollCulledSleep(int part, in EmitterPre pre, bool airOn, float stepWind)
    {
        if (pre.HasTarget) return;
        int mapVal = (uint)part < (uint)_tables.SlotOfPart.Length ? _tables.SlotOfPart[part] : 0;
        int existSlot = mapVal - 1;
        bool hasSlot = (uint)existSlot < (uint)_tabN && _tab[existSlot].Part == part && _tab[existSlot].Gen == pre.Obj.Gen;
        if (pre.Def.IsChunk && hasSlot && (_tab[existSlot].Live > 0 || _tab[existSlot].ChunkActive))
            return;
        EnrollSleep(part, in pre, SleepCulled, inView: false, hasSlot, existSlot, airOn, stepWind);
    }

    private static void EnrollSleep(int part, in EmitterPre pre, byte kind, bool inView,
                                    bool hasSlot, int existSlot, bool airOn, float stepWind)
    {
        if ((uint)part >= (uint)_tables.SleepIdxPlus1.Length) return;
        if (kind != SleepCulled && (SceneDb.PartDetonate[part] != 0 || IsPartFaded(part)))
            return;
        string verdict = !inView ? "culled" : kind == SleepRate0 ? "rate0" : "empty";
        if (!CensusAlreadyStamped(part, verdict)) return;

        bool knowNotMist = pre.Def.IsChunk;
        if (!knowNotMist && kind != SleepCulled)
        {
            if (pre.Def.TryGetKnownMist(pre.Model, pre.Node.Name, out bool isMist))
            {
                if (isMist && (airOn || inView)) return;
                knowNotMist = !isMist;
            }
            else if (inView && airOn)
            {
                return;
            }
        }

        int sidx = _tables.SleepIdxPlus1[part] - 1;
        if (sidx < 0)
        {
            if (_tables.SleepFreeHead >= 0)
            {
                sidx = _tables.SleepFreeHead;
                _tables.SleepFreeHead = _tables.Sleep[sidx].NextFree;
            }
            else
            {
                if (_tables.SleepCount == _tables.Sleep.Length)
                    Array.Resize(ref _tables.Sleep, _tables.Sleep.Length * 2);
                sidx = _tables.SleepCount++;
            }
            _tables.SleepIdxPlus1[part] = sidx + 1;
        }

        int objIdx = pre.Obj.Index;
        int flags = (int)pre.Def.Flags;
        bool tracksMotion = pre.Def.SpawnType != 0 || (flags & (FInheritVel | FInheritLocal | FInheritPart)) != 0;
        bool requiresSeed = pre.Mode == ModeExplosion && pre.Def.BlastRadius > 0f;
        bool isVpr = requiresSeed && pre.Model.Name.StartsWith("vpr_", StringComparison.OrdinalIgnoreCase);
        bool needTarget = (flags & FP2P) != 0 || pre.Mode == ModeLightning;
        _tables.Sleep[sidx] = new SleepEntry
        {
            Kind = kind,
            Mode = (byte)pre.Mode,
            RequiresSeed = (byte)(requiresSeed ? 1 : 0),
            IsVpr = (byte)(isVpr ? 1 : 0),
            KnowNotMist = (byte)(knowNotMist ? 1 : 0),
            HasRefChild = (byte)(pre.HasRefChild ? 1 : 0),
            NeedTarget = (byte)(needTarget ? 1 : 0),
            WasInView = (byte)(inView ? 1 : 0),
            ExpectHasSlot = (byte)(hasSlot ? 1 : 0),
            HasBirthRate = (byte)((int)pre.BirthRate > 0 ? 1 : 0),
            ExpectChunk = (byte)(pre.Def.IsChunk ? 1 : 0),
            IsEffect = (byte)(pre.IsEffect ? 1 : 0),
            HasWind = (byte)((flags & FWind) != 0 ? 1 : 0),
            TracksMotion = (byte)(tracksMotion ? 1 : 0),
            InheritsLocal = (byte)((flags & FInheritLocal) != 0 ? 1 : 0),
            InheritsPart = (byte)((flags & FInheritPart) != 0 ? 1 : 0),
            InheritsVel = (byte)((flags & FInheritVel) != 0 ? 1 : 0),
            HadBlock = (byte)(pre.Block >= 0 ? 1 : 0),
            ExpectSlot = hasSlot ? existSlot : -1,
            Obj = objIdx,
            Node = SceneDb.PartNode[part],
            ObjPartFirst = SceneDb.ObjPartFirst[objIdx],
            ObjPartCount = SceneDb.ObjPartCount[objIdx],
            ObjComposeCount = DbAnim.ComposeCount[objIdx],
            Model = pre.Model,
            ObjModel = SceneDb.ObjModel[objIdx],
            ObjGen = pre.Obj.Gen,
            PartId = SceneDb.Parts.IdAt(part).Value,
            PartMark = SceneDb.Parts.MarkAt(part),
            PoseClock = SceneDb.PartPoseClock[part],
            Radius = pre.Radius,
            Growth = ReachGrowth(objIdx),
            WindLen = stepWind,
            BirthRate = pre.BirthRate,
            Spacing = pre.BirthRate > 0f ? 1f / pre.BirthRate : 0f,
            Pos = pre.Pos,
            OwnerPos = SceneDb.ObjWorld[objIdx].Translation,
        };
    }

    /// <summary>Fast-path skip for in-view empty emitters guaranteed to leave <c>Live == 0</c> without spawning,
    /// feeding ground mist directly from <see cref="EmitterPre"/> or skipping idle emitters without
    /// <see cref="FillDbFromPre"/>, <see cref="FindDb"/>, and <see cref="Open"/>.</summary>
    private static bool TrySkipIdleDb(int part, in EmitterPre pre, bool hasSlot, int existSlot,
                                      bool stepping, bool animating, float dt, ref Emitter e, out byte sleepKind)
    {
        sleepKind = SleepNone;
        if (stepping && animating)
        {
            if (!pre.Def.IsChunk && AirScene.On())
            {
                if (!pre.Def.TryGetKnownMist(pre.Model, pre.Node.Name, out bool isMist))
                {
                    isMist = MistEmitters.Matches(pre.Model.Name, pre.Node.Name);
                    pre.Def.RememberMist(pre.Model, pre.Node.Name, isMist);
                }
                if (isMist && MistEmitters.TakeMatched(pre.Pos, pre.Radius))
                {
                    if (hasSlot)
                    {
                        _tab[existSlot].Seen = _frame;
                        cxrs_emitter_pool_touch_seen(_emitterPool, existSlot);
                    }
                    _inView++; _idle++;
                    if (Census(part, "empty") && FillDbFromPre(in pre, ref e)) CensusParams(in e);
                    return true;
                }
            }
            if (IsPartFaded(part))
            {
                _inView++; _fadeExit++;
                if (Census(part, "faded") && FillDbFromPre(in pre, ref e)) CensusParams(in e);
                return true;
            }
            switch (pre.Mode)
            {
                case ModeExplosion:
                    if (pre.Detonate) return false;
                    if (pre.Def.BlastRadius > 0f)
                    {
                        if (!hasSlot || _tab[existSlot].Mut.Seeded == 0)
                            return false;
                        float d2 = Vector3.DistanceSquared(pre.Pos, _tab[existSlot].Mut.Pos);
                        bool isVpr = pre.Model.Name.StartsWith("vpr_", StringComparison.OrdinalIgnoreCase);
                        if (isVpr)
                        {
                            if (d2 > 1e-4f) return false;
                        }
                        else
                        {
                            float maxStep = 7.5f * dt;
                            if (dt > 1e-4f && d2 > maxStep * maxStep && d2 <= 36f)
                                return false;
                            _tab[existSlot].Mut.PrevPos = pre.Pos;
                            _tab[existSlot].Mut.Pos = pre.Pos;
                        }
                    }
                    if (hasSlot)
                    {
                        _tab[existSlot].Mut.ModeClock = 0f;
                        _tab[existSlot].Mut.FastSteps = 0;
                    }
                    _inView++; _idle++;
                    sleepKind = SleepIdle;
                    if (Census(part, "empty") && FillDbFromPre(in pre, ref e)) CensusParams(in e);
                    return true;
                case ModeSingle:
                    if ((int)pre.BirthRate != 0) return false;
                    _inView++; _idle++;
                    sleepKind = SleepIdle;
                    if (Census(part, "empty") && FillDbFromPre(in pre, ref e)) CensusParams(in e);
                    return true;
                case ModeFountain:
                    if ((int)pre.BirthRate <= 0)
                    {
                        _inView++; _rate0++;
                        sleepKind = SleepRate0;
                        if (Census(part, "rate0") && FillDbFromPre(in pre, ref e)) CensusParams(in e);
                        return true;
                    }
                    if (hasSlot)
                    {
                        ref Slot fslot = ref _tab[existSlot];
                        int flags = (int)pre.Def.Flags;
                        if (!fslot.Chunk && fslot.Opened && fslot.Mut.Seeded != 0 && fslot.Mover == MoveStandard)
                        {
                            bool inhLocal = (flags & FInheritLocal) != 0;
                            bool inhVel = (flags & FInheritVel) != 0;
                            if (pre.Def.SpawnType != 0)
                            {
                                Vector3 ownerPos = inhLocal ? SceneDb.ObjWorld[pre.Obj.Index].Translation : Vector3.Zero;
                                bool stationary = Vector3.DistanceSquared(pre.Pos, fslot.Mut.Pos) <= 1e-12f
                                    && (!inhLocal || Vector3.DistanceSquared(ownerPos, fslot.Mut.PrevWorldPos) <= 1e-12f);
                                if (stationary)
                                {
                                    if ((int)(pre.BirthRate * fslot.Mut.P2pLeftover.Length()) == 0)
                                    {
                                        fslot.Mut.Birthing = 1;
                                        if (_frame - fslot.Seen >= 32)
                                        {
                                            fslot.Seen = _frame;
                                            cxrs_emitter_pool_touch_seen(_emitterPool, existSlot);
                                        }
                                        _inView++; _idle++;
                                        sleepKind = SleepTrailIdle;
                                        if (Census(part, "empty") && FillDbFromPre(in pre, ref e)) CensusParams(in e);
                                        return true;
                                    }
                                }
                                else if (!inhVel)
                                {
                                    Vector3 prevPos = inhLocal ? fslot.Mut.Pos + (ownerPos - fslot.Mut.PrevWorldPos) : fslot.Mut.Pos;
                                    Vector3 lead = pre.Pos - prevPos + fslot.Mut.P2pLeftover;
                                    if ((int)(pre.BirthRate * lead.Length()) == 0)
                                    {
                                        fslot.Mut.PrevPos = prevPos;
                                        fslot.Mut.Pos = pre.Pos;
                                        fslot.Mut.P2pLeftover = lead;
                                        if (inhLocal) fslot.Mut.PrevWorldPos = ownerPos;
                                        else if ((flags & FInheritPart) != 0) fslot.Mut.PrevWorldPos = pre.Pos;
                                        fslot.Mut.Birthing = 1;
                                        if (_frame - fslot.Seen >= 32)
                                        {
                                            fslot.Seen = _frame;
                                            cxrs_emitter_pool_touch_seen(_emitterPool, existSlot);
                                        }
                                        _inView++; _idle++;
                                        sleepKind = SleepTrailIdle;
                                        if (Census(part, "empty") && FillDbFromPre(in pre, ref e)) CensusParams(in e);
                                        return true;
                                    }
                                }
                            }
                            else if (!inhVel)
                            {
                                float acc = fslot.Mut.SpawnAcc + dt;
                                float spacing = 1f / pre.BirthRate;
                                if (acc < spacing)
                                {
                                    Vector3 ownerPos = inhLocal ? SceneDb.ObjWorld[pre.Obj.Index].Translation : Vector3.Zero;
                                    fslot.Mut.SpawnAcc = acc;
                                    fslot.Mut.Birthing = 1;
                                    fslot.Mut.PrevPos = inhLocal ? fslot.Mut.Pos + (ownerPos - fslot.Mut.PrevWorldPos) : fslot.Mut.Pos;
                                    fslot.Mut.Pos = pre.Pos;
                                    if (inhLocal) fslot.Mut.PrevWorldPos = ownerPos;
                                    else if ((flags & FInheritPart) != 0) fslot.Mut.PrevWorldPos = pre.Pos;
                                    if (_frame - fslot.Seen >= 32)
                                    {
                                        fslot.Seen = _frame;
                                        cxrs_emitter_pool_touch_seen(_emitterPool, existSlot);
                                    }
                                    _inView++; _idle++;
                                    sleepKind = SleepFountainWait;
                                    if (Census(part, "empty") && FillDbFromPre(in pre, ref e)) CensusParams(in e);
                                    return true;
                                }
                            }
                        }
                    }
                    return false;
                case ModeLightning:
                    if ((int)pre.BirthRate > 0 && pre.HasTarget) return false;
                    if (!pre.HasTarget && (int)pre.BirthRate > 0) _p2pNoTarget++;
                    _inView++; _idle++;
                    sleepKind = pre.HasTarget || (int)pre.BirthRate <= 0 ? SleepIdle : SleepLightningNoTarget;
                    if (Census(part, "empty") && FillDbFromPre(in pre, ref e)) CensusParams(in e);
                    return true;
                default:
                    return false;
            }
        }
        _inView++;
        if (stepping) _held++;
        if (hasSlot)
        {
            _tab[existSlot].Seen = _frame;
            cxrs_emitter_pool_touch_seen(_emitterPool, existSlot);
        }
        if (Census(part, "empty") && FillDbFromPre(in pre, ref e)) CensusParams(in e);
        return true;
    }

    /// <summary>Distinct (model node, verdict) pairs the walk names once each, so an emitter that appears
    /// LATER -- a torch equipped into a hand, a VFX played on a creature -- still leaves a line after the boot
    /// dump's budget is spent. Keyed by the parsed model's identity and the verdict's literal, so a repeat
    /// costs an allocation-free reference-equality hash probe.</summary>
    private const int CensusMax = 256;

    private readonly struct CensusKey(ModelDef? model, int node, string verdict)
    {
        public readonly ModelDef? Model = model;
        public readonly int Node = node;
        public readonly string Verdict = verdict;
    }

    private sealed class CensusKeyComparer : IEqualityComparer<CensusKey>
    {
        public static readonly CensusKeyComparer Instance = new();
        public bool Equals(CensusKey x, CensusKey y)
            => ReferenceEquals(x.Model, y.Model) && x.Node == y.Node && ReferenceEquals(x.Verdict, y.Verdict);
        public int GetHashCode(CensusKey obj)
            => HashCode.Combine(RuntimeHelpers.GetHashCode(obj.Model), obj.Node, RuntimeHelpers.GetHashCode(obj.Verdict));
    }

    private static readonly HashSet<CensusKey> _cenSeen = new(CensusMax, CensusKeyComparer.Instance);
    private static int _cenNoScene;

    private static ushort CensusBit(string verdict) => verdict switch
    {
        "disabled" => 1 << 0,
        "no-scene" => 1 << 1,
        "other-scene" => 1 << 2,
        "no-def" => 1 << 3,
        "culled" => 1 << 4,
        "faded" => 1 << 5,
        "rate0" => 1 << 6,
        "empty" => 1 << 7,
        "live" => 1 << 8,
        "no-texture" => 1 << 9,
        _ => 0,
    };

    private static bool CensusAlreadyStamped(int part, string verdict)
    {
        if (_cenSeen.Count >= CensusMax) return true;
        ushort bit = CensusBit(verdict);
        return bit != 0
            && (uint)part < (uint)_tables.CenMask.Length
            && _tables.CenId[part] == SceneDb.Parts.IdAt(part).Value
            && _tables.CenMark[part] == SceneDb.Parts.MarkAt(part)
            && (_tables.CenMask[part] & bit) != 0;
    }

    /// <summary>Say once what the walk decided about this part. <paramref name="verdict"/> must be a literal,
    /// so the repeat test is a bitset guard before probing the hash set.</summary>
    private static bool Census(int part, string verdict)
    {
        if (_cenSeen.Count >= CensusMax || !SceneDb.Parts.LiveAt(part)) return false;
        ushort bit = CensusBit(verdict);
        if (bit != 0 && (uint)part < (uint)_tables.CenMask.Length)
        {
            uint idVal = SceneDb.Parts.IdAt(part).Value;
            long mark = SceneDb.Parts.MarkAt(part);
            if (_tables.CenId[part] == idVal && _tables.CenMark[part] == mark)
            {
                if ((_tables.CenMask[part] & bit) != 0) return false;
            }
            else
            {
                _tables.CenId[part] = idVal;
                _tables.CenMark[part] = mark;
                _tables.CenMask[part] = 0;
            }
            _tables.CenMask[part] |= bit;
        }
        ModelDef? m = SceneDb.PartModel[part];
        int n = SceneDb.PartNode[part];
        if (!_cenSeen.Add(new CensusKey(m, n, verdict))) return false;
        string node = m != null && (uint)n < (uint)m.Nodes.Length ? m.Nodes[n].Name : "?";
        _log?.Info($"EmitterSim: [db census] {m?.Name ?? "?"}/{node} part={part} obj={SceneDb.PartObj[part].Value} -> {verdict}");
        return true;
    }

    /// <summary>The parameter half of a census line, for a verdict <see cref="Census"/> has already accepted --
    /// the split exists because the CULLED verdict now fills its snapshot only once the verdict is known to be
    /// worth a line.</summary>
    private static void CensusParams(in Emitter e)
    {
        _log?.Info($"EmitterSim: [db census] ...rate={e.BirthRate:F2} life={e.Life:F2} mode={e.Mode} "
                   + $"type={e.Type} size={e.SizeStartX:F2} alpha={e.AlphaStart:F2}->{e.AlphaEnd:F2} "
                   + $"vel={e.Velocity:F2} faded={e.Faded} loop={e.Loop} chunk={e.Chunk} trail={e.Trail} "
                   + $"keyed={(DbEmitterChannels.BlockOf(e.Part) >= 0 ? 1 : 0)} "
                   + $"at=({e.WorldPos.X:F1},{e.WorldPos.Y:F1},{e.WorldPos.Z:F1})");
    }

    /// <summary>The first few DISTINCT objects the per-view scene filter drops, with the attachment chain
    /// each one hangs from and every hop's scene. The count alone cannot say whether a dropped emitter is the
    /// game's unattached prototype stock or a VFX whose scene never propagated down an attach chain; the
    /// chain says which.</summary>
    private static void DumpSkipped(int part, DbId obj, DbId scene)
    {
        if (_dbSkipDumped >= DbDumpMax) return;
        for (int k = 0; k < _dbSkipSeenN; k++) if (_dbSkipSeen[k] == obj.Value) return;
        if (_dbSkipSeenN < _dbSkipSeen.Length) _dbSkipSeen[_dbSkipSeenN++] = obj.Value;
        _dbSkipDumped++;
        ModelDef? m = SceneDb.PartModel[part];
        string chain = "";
        DbId at = obj;
        for (int hop = 0; hop < 6 && SceneDb.Objects.Valid(at); hop++)
        {
            chain += $" <- {SceneDb.ObjSeamModelName[at.Index] ?? "?"}#{at.Value}"
                   + $"[scene={SceneDb.ObjScene[at.Index].Value}]";
            DbId up = SceneDb.ObjAttachTo[at.Index];
            if (up.IsNull || up.Value == at.Value) break;
            at = up;
        }
        _log?.Info($"EmitterSim: [db skip] {m?.Name ?? "?"} part={part} walkscene={scene.Value}{chain}");
    }

    private static readonly uint[] _dbSkipSeen = new uint[DbDumpMax];
    private static int _dbSkipSeenN;
    private static int _dbSkipDumped, _dbBoltDumped;

    private static void DumpDb(in Emitter e, bool inView, Vector3 eye)
    {
        _dbDumped++;
        ModelDef? m = SceneDb.PartModel[e.Part];
        int n = SceneDb.PartNode[e.Part];
        string node = m != null && (uint)n < (uint)m.Nodes.Length ? m.Nodes[n].Name : "?";
        string tex = m != null && (uint)n < (uint)m.Nodes.Length ? m.Nodes[n].Emitter?.Texture ?? "" : "";
        _log?.Info($"EmitterSim: [db] {m?.Name ?? "?"}/{node} part={e.Part} obj={e.Obj.Value} "
                   + $"mode={e.Mode} type={e.Type} blend={e.Blend} rate={e.BirthRate:F2} life={e.Life:F2} "
                   + $"vel={e.Velocity:F2} size={e.SizeStartX:F2} tex=\"{tex}\" r={e.ViewRadius:F2} "
                   + $"at=({e.WorldPos.X:F1},{e.WorldPos.Y:F1},{e.WorldPos.Z:F1}) "
                   + $"d={(eye - e.WorldPos).Length():F1} inview={inView} "
                   + $"target={(e.HasTarget ? $"({e.TargetPos.X:F1},{e.TargetPos.Y:F1},{e.TargetPos.Z:F1})" : "NONE")}");
    }

    private static void UngatedOnce(DbId scene)
    {
        if (_saidHeld) return;
        _saidHeld = true;
        _log?.Info($"EmitterSim: scene {scene.Value} says it is NOT animating -- SceneDb.SceneAnimating["
                   + $"{scene.Index}] is false (nothing in the client writes it yet) and SceneAnimOn is "
                   + $"{SceneDb.SceneAnimOn[scene.Index]} (valid={SceneDb.Scenes.Valid(scene)}). The engine's "
                   + "rule would HOLD every particle in this scene, which would freeze the world's flames for "
                   + "the whole session, so the simulation steps anyway and counts it (UNGATED= on the "
                   + "[emitsim] line). It stops counting the moment the scene's Animate step writes the "
                   + "column -- DbScene.SetAnimating exists and has no caller.");
    }

    private const byte ChunkInScene = 1, ChunkBorn = 2;

    /// <summary>DB mode: the chunk object bound to each pool record (by record index) and its per-record flags.
    /// The engine's <c>ChunkyParticle+0x78</c>: the record keeps its gob across death and rebirth.</summary>
    private sealed class ChunkTableState
    {
        public DbId[] Obj = Array.Empty<DbId>();
        public byte[] Flags = Array.Empty<byte>();
        public readonly System.Collections.Generic.List<DbId> PendingDestroy = new();
        public int DeferDepth;
        public bool Flushing;
    }
    private static readonly ChunkTableState _chunks = new();

    private static void MarkChunkBorn(IntPtr rec)
    {
        EnsureChunkTable();
        int r = RecIndex(rec);
        if ((uint)r < (uint)_chunks.Flags.Length) _chunks.Flags[r] |= ChunkBorn;
    }

    private static int RecIndex(IntPtr rec) => (int)(((byte*)rec - _pool) / EngineLayout.ParticleStride);

    /// <summary>Bind, place and show an object for every live particle of a DB chunk emitter, and take the dead
    /// records' objects out of the scene. The live slice is <c>[0, Live)</c>; the rest of the block is the free
    /// list (<see cref="Kill"/>), so a record past <c>Live</c> is a dead particle.</summary>
    private static void ChunkSync(ref Slot slot, in Emitter e)
    {
        if (e.ChunkName == null || e.ChunkName.Length == 0 || slot.Cap <= 0) return;
        if (slot.Live == 0 && !slot.ChunkActive) return;
        EnsureChunkTable();
        bool spin = e.Spin != 0f;
        bool anyActive = false;
        for (int i = 0; i < slot.Cap; i++)
        {
            IntPtr rec = _ptrs[slot.Base + i];
            int r = RecIndex(rec);
            if ((uint)r >= (uint)_chunks.Obj.Length) continue;
            DbId id = _chunks.Obj[r];
            bool valid = SceneDb.Objects.Valid(id);
            if (i >= slot.Live)
            {
                if (valid && (_chunks.Flags[r] & ChunkInScene) != 0)
                    DbInputs.ChunkScene?.Invoke(id, default);
                if (!valid && !id.IsNull) _chunks.Obj[r] = default;
                _chunks.Flags[r] = 0;
                continue;
            }
            Particle p = new(rec);
            bool setRot = spin && p.Splat == 0;
            Quaternion rot = Quaternion.Identity;
            if (setRot)
            {
                // RenderNothing's spin: axis Particle+0x4c, half-angle roll/2 -- CreateFromAxisAngle's own form.
                Vector3 axis = p.SplatNormal;
                if (axis.LengthSquared() > 1e-12f) rot = Quaternion.CreateFromAxisAngle(Vector3.Normalize(axis), p.Roll);
            }
            if (!valid)
            {
                id = DbInputs.SpawnChunk(e.Scene, e.ChunkName, Matrix4x4.CreateFromQuaternion(rot) * Matrix4x4.CreateTranslation(p.Pos));
                if (id.IsNull) { _chunkRefused++; continue; }
                _chunks.Obj[r] = id;
                _chunks.Flags[r] = ChunkInScene;
                _chunkSpawned++;
                anyActive = true;
                // ChunkyParticle::initialize (Linux @0x5abed0, Windows RVA 0x663d0): Fountain and Explosion
                // initialize every born chunk with ScaleObject(scale, 0) and PlayAnimation("impact", 1.0f,
                // FadeOut, 0.0f); SingleEmitter constructs ChunkyParticle without calling initialize.
                if (slot.Mode != ModeSingle) DbInputs.InitChunk(id, e.Scene, e.Scale);
                continue;
            }
            bool inScene = (_chunks.Flags[r] & ChunkInScene) != 0;
            bool born = (_chunks.Flags[r] & ChunkBorn) != 0;
            if (!inScene || born)
            {
                // ExplosionEmitter::Update passes 1.0f on its recycle branch in vanilla, while
                // FountainEmitter::Update passes the owner's adjusted scale on both fresh and recycled births.
                // Applying e.Scale uniformly avoids shrinking later bursts on scaled explosion emitters.
                if (slot.Mode != ModeSingle) DbInputs.InitChunk(id, e.Scene, e.Scale);
                else if (!inScene) DbInputs.ChunkScene?.Invoke(id, e.Scene);
                _chunks.Flags[r] = ChunkInScene;
            }
            anyActive = true;
            DbInputs.ChunkPlace?.Invoke(id, p.Pos, rot, setRot);
        }
        slot.ChunkActive = anyActive;
    }

    private static void EnsureChunkTable()
    {
        if (_chunks.Obj.Length >= _ptrs.Length) return;
        Array.Resize(ref _chunks.Obj, _ptrs.Length);
        Array.Resize(ref _chunks.Flags, _ptrs.Length);
    }

    /// <summary>Detach chunk objects bound to pointer-table entries <c>[from, from + n)</c> and queue them
    /// for deferred destruction so child emitter parts cannot invalidate live simulation state mid-step.</summary>
    private static void FreeChunks(int from, int n)
    {
        if (_chunks.Obj.Length == 0 || _ptrs.Length == 0) return;
        for (int k = from; k < from + n && k < _ptrs.Length; k++)
        {
            IntPtr p = _ptrs[k];
            if (p == IntPtr.Zero) continue;
            int r = RecIndex(p);
            if ((uint)r >= (uint)_chunks.Obj.Length || _chunks.Obj[r].IsNull) continue;
            DbId id = _chunks.Obj[r];
            _chunks.Obj[r] = default; _chunks.Flags[r] = 0;
            if (SceneDb.Objects.Valid(id)) _chunks.PendingDestroy.Add(id);
        }
    }

    /// <summary>Detach every bound chunk object on area/table reset and queue for destruction.</summary>
    private static void FreeAllChunks()
    {
        for (int r = 0; r < _chunks.Obj.Length; r++)
        {
            if (_chunks.Obj[r].IsNull) continue;
            DbId id = _chunks.Obj[r];
            _chunks.Obj[r] = default; _chunks.Flags[r] = 0;
            if (SceneDb.Objects.Valid(id)) _chunks.PendingDestroy.Add(id);
        }
    }

    private static void FlushChunkDestroys()
    {
        if (_chunks.DeferDepth > 0 || _chunks.Flushing || _chunks.PendingDestroy.Count == 0) return;
        _chunks.Flushing = true;
        try
        {
            for (int i = 0; i < _chunks.PendingDestroy.Count; i++)
            {
                DbId id = _chunks.PendingDestroy[i];
                if (SceneDb.Objects.Valid(id)) DbInputs.ChunkDestroy?.Invoke(id);
            }
            _chunks.PendingDestroy.Clear();
        }
        finally
        {
            _chunks.Flushing = false;
        }
    }

    private static void ClearPtrs(int from, int n)
    {
        if (n <= 0 || from < 0 || from >= _ptrs.Length) return;
        int len = Math.Min(n, _ptrs.Length - from);
        _ptrs.Span.Slice(from, len).Clear();
    }

    /// <summary><see cref="Grow"/> copied <paramref name="had"/> live records to the block at
    /// <paramref name="to"/>: their objects move with them, and the old block's dead records free theirs.</summary>
    private static void MoveChunks(int from, int had, int oldCap, int to)
    {
        EnsureChunkTable();
        for (int i = 0; i < had; i++)
        {
            int a = RecIndex(_ptrs[from + i]), b = RecIndex(_ptrs[to + i]);
            if ((uint)a >= (uint)_chunks.Obj.Length || (uint)b >= (uint)_chunks.Obj.Length) continue;
            _chunks.Obj[b] = _chunks.Obj[a]; _chunks.Flags[b] = _chunks.Flags[a];
            _chunks.Obj[a] = default; _chunks.Flags[a] = 0;
        }
        if (oldCap > had) FreeChunks(from + had, oldCap - had);
    }

    private static int _chunkSpawned, _chunkRefused;

    private static int _inView, _outOfView;
    /// <summary>The silent exits, period totals, disjoint: the tile-fade exit, a fountain whose birth rate truncates
    /// to 0, and a stepped emitter left empty for neither reason; beside them the emitters held (in view, the scene
    /// not animating -- drawn, not stepped) and the chunk emitters whose engine-side list holds anything after their
    /// step. A flame that never shows is one of these.</summary>
    private static int _held, _idle, _fadeExit, _rate0, _chunkLive;

    /// <summary>Six inward-facing camera planes, rebuilt once per <see cref="StepDb"/>. False = no camera to
    /// build them from, and every registered emitter is stepped -- an instrument that cannot see may not hide
    /// the world.</summary>
    private static readonly CullPlane[] _viewPlanes = new CullPlane[6];
    /// <summary>The viewer the emission cone clamps against (<c>Particle::randomDirection</c> @0x4ab160): the
    /// frame's own camera, as the walk resolved it.</summary>
    private static Vector3 _eye;
    private static bool _hasEye;
    private static bool BuildViewPlanes()
    {
        if (!FrameInputs.HasCamera || !FrameInputs.HasPerspective) return false;
        ShadowMath.ReceiverPlanes(FrameInputs.CameraPos, FrameInputs.SceneCamFwd, FrameInputs.CamFovy,
                                  FrameInputs.CamAspect, FrameInputs.CamNear, FrameInputs.CamFar, 0f, _viewPlanes);
        return true;
    }

    /// <summary>The engine's own emitter cull, <c>PartOutside(PartEmitter*, List&lt;Plane&gt;&amp;)</c>
    /// @0x47a290: the emitter's WORLD position (taken fresh by the snapshot rather than off last frame's cached
    /// <c>PartEmitter+0x1e8</c>) against its own view radius, one sphere-vs-plane test per plane. Finer than the
    /// engine's, which also required the emitter's whole BSP node to be in the frustum.</summary>
    private static bool InView(Vector3 pos, float r) => InView(pos, r, out _);

    /// <inheritdoc cref="InView(Vector3, float)"/>
    private static bool InView(Vector3 pos, float r, out byte outPlane)
    {
        for (outPlane = 0; outPlane < 6; outPlane++)
            if (_viewPlanes[outPlane].SignedDistance(pos) < -r) return false;
        outPlane = 0;
        return true;
    }

    /// <summary>The engine's own draw order (cx_core <c>sort_draw_keys</c>, O(n log n), the same result as vanilla's
    /// stable insertion): ASCENDING squared camera distance and, on Gob-local ties, ascending <c>MdlNodeEmitter</c>
    /// render order. Allocation-free.</summary>
    private static void SortDrawOrder()
    {
        TableState t = _tables;
        int n = t.OrderN;
        if (n <= 1) return;
        EnsureTabCapacity(n);
        for (int i = 0; i < n; i++)
        {
            int s = t.Order[i];
            t.DrawKeys[i] = new NativeDrawKey
            {
                Slot = (uint)s,
                DistOrd = cxrs_emitter_dist_ord(_tab[s].Dist),
                Gob = (ulong)_tab[s].Gob,
                Order = _tab[s].Order,
            };
        }
        fixed (NativeDrawKey* ptr = t.DrawKeys)
            cxrs_emitter_sort_draw_keys(ptr, (nuint)n);
        for (int i = 0; i < n; i++) t.Order[i] = (int)t.DrawKeys[i].Slot;
    }

    /// <summary>What the emitter of <paramref name="part"/> is sorted by, as <paramref name="slot"/> of another table.</summary>
    internal static NativeDrawKey DrawKeyOf(int part, int slot)
    {
        int s = _slotOfPart[part] - 1;
        return s < 0 ? new NativeDrawKey { Slot = (uint)slot }
            : new NativeDrawKey { Slot = (uint)slot, DistOrd = cxrs_emitter_dist_ord(_tab[s].Dist), Gob = (ulong)_tab[s].Gob, Order = _tab[s].Order };
    }

    private static bool Before(int a, int b)
    {
        NativeDrawKey ka = new()
        {
            Slot = (uint)a,
            DistOrd = cxrs_emitter_dist_ord(_tab[a].Dist),
            Gob = (ulong)(nuint)_tab[a].Gob,
            Order = _tab[a].Order,
        };
        NativeDrawKey kb = new()
        {
            Slot = (uint)b,
            DistOrd = cxrs_emitter_dist_ord(_tab[b].Dist),
            Gob = (ulong)(nuint)_tab[b].Gob,
            Order = _tab[b].Order,
        };
        return cxrs_emitter_draw_key_before(&ka, &kb) != 0;
    }

    private static void EnsureTabCapacity(int minCap)
    {
        TableState t = _tables;
        if (minCap <= t.Tab.Length) return;
        int cap = t.Tab.Length;
        while (cap < minCap && cap < MaxEmitters) cap = Math.Min(MaxEmitters, cap * 2);
        if (cap <= t.Tab.Length) return;
        var nextTab = new Slot[cap];
        if (t.TabN > 0) Array.Copy(t.Tab, nextTab, Math.Min(t.TabN, t.Tab.Length));
        t.Tab = nextTab;
        if (t.Order.Length < cap)
        {
            var nextOrder = new int[cap];
            if (t.OrderN > 0) Array.Copy(t.Order, nextOrder, Math.Min(t.OrderN, t.Order.Length));
            t.Order = nextOrder;
            t.DrawKeys = new NativeDrawKey[cap];
        }
    }

    /// <summary>The same search over DATABASE keys, backed by the Verus-verified Rust slot table.
    /// <paramref name="gen"/> is the owning object's handle generation so a re-tenanted part takes a fresh slot.</summary>
    private static int FindDb(int part, uint gen)
    {
        NativeFindOutcome fo;
        int s = cxrs_emitter_pool_find_db(_emitterPool, part, gen, &fo);
        if (fo.Action == FindFull || s < 0) return -1;
        int tabN = cxrs_emitter_pool_tab_n(_emitterPool);
        EnsureTabCapacity(Math.Max(tabN, s + 1));
        _tabN = tabN;
        if (fo.Action == FindHit)
        {
            if ((uint)part < (uint)_tables.SlotOfPart.Length) _tables.SlotOfPart[part] = s + 1;
            return s;
        }
        if (fo.Action == FindReclaimed) _reclaimed++;
        int oldPart = _tab[s].Part;
        if ((uint)oldPart < (uint)_tables.SlotOfPart.Length && _tables.SlotOfPart[oldPart] == s + 1)
            _tables.SlotOfPart[oldPart] = 0;
        if (_tab[s].Cap > 0)
        {
            if (_tab[s].Chunk) FreeChunks(_tab[s].Base, _tab[s].Cap);
            ClearPtrs(_tab[s].Base, _tab[s].Cap);
        }
        Close(s);
        _tab[s] = default;
        _tab[s].Index = s;
        _tab[s].Part = part;
        _tab[s].Gen = gen;
        _tab[s].Seen = _frame;
        _tab[s].Rng = Mix((uint)part * 0x9e3779b9u + gen + 1u);
        if ((uint)part < (uint)_tables.SlotOfPart.Length) _tables.SlotOfPart[part] = s + 1;
        FlushChunkDestroys();
        return s;
    }

    /// <summary>Blank a slot for a new tenant, keeping nothing of the old one's.</summary>
    private static void Reset(int s)
    {
        int oldPart = _tab[s].Part;
        if ((uint)oldPart < (uint)_tables.SlotOfPart.Length && _tables.SlotOfPart[oldPart] == s + 1)
            _tables.SlotOfPart[oldPart] = 0;
        if (_tab[s].Cap > 0)
        {
            if (_tab[s].Chunk) FreeChunks(_tab[s].Base, _tab[s].Cap);
            ClearPtrs(_tab[s].Base, _tab[s].Cap);
        }
        Close(s);
        cxrs_emitter_pool_reset_slot(_emitterPool, s);
        _tab[s] = default;
        _tab[s].Index = s;
        _tab[s].Part = -1;
        _tab[s].Seen = _frame;
        FlushChunkDestroys();
    }

    /// <summary>Release what a slot OWNS outside the pool -- today the DB-mode emitter texture. The particles
    /// themselves live in the arena, which is a bump allocator and reclaims only wholesale.</summary>
    private static void Close(int s)
    {
        if (_tab[s].Tex != 0) { TexRegistry.Release(new TexId(_tab[s].Tex)); _tab[s].Tex = 0; }
    }

    /// <summary>Resolve everything about the emitter that comes from its model and never changes, and take
    /// its pool block. False leaves the slot unusable and the emitter undrawn this frame.</summary>
    private static bool Open(ref Slot slot, in Emitter e)
    {
        slot.Opened = true;
        slot.Gob = (IntPtr)(nint)e.Obj.Value;
        slot.Order = e.RenderOrder;
        slot.Mode = e.Mode;
        slot.Mover = RustHost.P18SceneEmitSelectMover(e.Flags);
        slot.Chunk = e.Chunk;
        // Start async texture decode as soon as the slot opens rather than waiting until after the first spawn.
        if (!slot.Chunk && slot.Part >= 0) TexOf(ref slot, slot.Part);
        // A chunk emitter with no part behind it has nothing to simulate from; the pool runs the rest.
        if (slot.Chunk && slot.Part < 0) return true;
        // dt 0: the steady-state size. Advance grows again with the frame's own dt before the first birth,
        // so the burst headroom is in place before anything can ask for it.
        return Grow(ref slot, in e, 0f);
    }

    private static bool Is(Span<byte> s, string lit)
    {
        for (int i = 0; i < lit.Length; i++)
            if (i >= s.Length || s[i] != (byte)lit[i]) return false;
        return s.Length <= lit.Length || s[lit.Length] == 0;
    }

    /// <summary>xorshift32. The engine uses <c>rand()</c>; this does not, on purpose -- a per-emitter stream
    /// keeps the SelfChecks deterministic and keeps the simulation off a global the engine also draws from.
    /// </summary>
    private static uint Mix(uint x)
    {
        x ^= x << 13; x ^= x >> 17; x ^= x << 5;
        return x == 0 ? 0x1234567u : x;
    }

    /// <summary><c>rand() % n</c>, the engine's own quantiser, with the trap it does not have: <c>n</c> at or
    /// below zero yields zero rather than dividing by it.</summary>
    private static int Rnd(ref uint st, int n)
    {
        st = Mix(st);
        return n <= 0 ? 0 : (int)(st % (uint)n);
    }

    private static bool Coin(ref uint st) { st = Mix(st); return (st & 1) != 0; }

    // ---- the pool ------------------------------------------------------------------------------------

    /// <summary>The block one emitter's parameters can fill THIS step: its standing population plus the
    /// largest burst its mode can add in one step.</summary>
    private static int Want(int mode, float rate, float life, float dt)
        => RustHost.P18SceneEmitWant(mode, rate, life, dt);

    /// <summary>Power-of-two block size clamped to <c>[1, MaxSlots]</c>, backed by the Verus-verified pool.</summary>
    private static int Block(int want) => (int)cxrs_emitter_round_block(want, MaxSlots);

    /// <summary>Ensure the arena has room for <paramref name="want"/> additional particles, growing the host
    /// buffer in place so live slots, particles, and chunks survive.</summary>
    private static bool Reserve(int want)
    {
        if (want < 0) want = 0;
        byte status = cxrs_emitter_pool_reserve_arena(_emitterPool, (uint)want);
        if (status == ReserveFail) return false;
        if (ApplyArenaStatus(status, cxrs_emitter_pool_arena_cap(_emitterPool))) return true;
        cxrs_emitter_pool_sync_arena_cap(_emitterPool, (uint)_tables.ArenaCap);
        return false;
    }

    private static bool GrowArenaHost(int newCap)
    {
        int oldCap = _tables.ArenaCap;
        if (newCap <= oldCap && _pool != null && _ptrs.Length >= newCap) return true;
        if (!_ptrs.Grow(newCap)) return false;
        byte* newPool = (byte*)NativeMemory.AllocZeroed((nuint)newCap, (nuint)EngineLayout.ParticleStride);
        if (_pool != null && oldCap > 0)
        {
            int keep = Math.Min(oldCap, newCap);
            NativeMemory.Copy(_pool, newPool, (nuint)keep * (nuint)EngineLayout.ParticleStride);
            Span<IntPtr> ptrs = _ptrs.Span;
            var newRecords = new Particle((IntPtr)newPool);
            int scan = Math.Min(ptrs.Length, keep);
            for (int k = 0; k < scan; k++)
            {
                IntPtr p = ptrs[k];
                if (p == IntPtr.Zero) continue;
                int r = RecIndex(p);
                ptrs[k] = (uint)r < (uint)keep ? newRecords[r].Ptr : IntPtr.Zero;
            }
            NativeMemory.Free(_pool);
        }
        else if (_pool != null)
        {
            NativeMemory.Free(_pool);
        }
        _pool = newPool;
        _tables.ArenaCap = newCap;
        Particles.InvalidatePtrs();
        _log?.Info($"EmitterSim: the particle arena grew to {newCap} particles "
                 + $"({(long)newCap * EngineLayout.ParticleStride >> 20} MiB)");
        return true;
    }

    private static bool ApplyArenaStatus(byte status, int cap)
    {
        if (status == ReserveGrew) return GrowArenaHost(cap);
        return true;
    }

    /// <summary>Give this emitter a block big enough for the population its parameters imply, reusing coalesced
    /// free spans or growing the arena without dropping existing blocks.</summary>
    private static bool Grow(ref Slot slot, in Emitter e, float dt)
    {
        float rate = e.BirthRate, life = e.Life;
        int want = Want(slot.Mode, rate, life, dt);
        if (slot.Mode == ModeFountain)
        {
            if (e.Trail)
            {
                if (rate > 0f)
                {
                    // A trail's population follows how far it moves, not its rate x life: room for this frame's births.
                    float raw = rate * (e.M.Pos - e.M.PrevPos + e.M.P2pLeftover).Length();
                    int stepNeed = float.IsFinite(raw) ? (int)MathF.Min(MaxSlots, MathF.Max(0f, raw)) : MaxSlots;
                    want = Math.Max(want, Math.Min(MaxSlots, slot.Live + 1 + stepNeed));
                }
            }
            else if (rate > 0f)
            {
                // Account for already-live particles (e.g. immortal life < 0, frame-time spikes, or carried SpawnAcc)
                // plus this step's whole birth burst so Room() never drops births vanilla would have drawn.
                float raw = (e.M.SpawnAcc + dt) * rate;
                int stepNeed = float.IsFinite(raw) ? (int)MathF.Min(MaxSlots, MathF.Max(0f, raw)) : MaxSlots;
                want = Math.Max(want, Math.Min(MaxSlots, slot.Live + stepNeed));
            }
        }
        else if (slot.Mode == ModeExplosion && e.Detonate && rate > 0f)
        {
            int burstNeed = float.IsFinite(rate) ? (int)MathF.Min(MaxSlots, rate) : MaxSlots;
            want = Math.Max(want, Math.Min(MaxSlots, slot.Live + burstNeed));
        }
        if (want > _capPeak) _capPeak = want;
        if (slot.Cap > 0 && want <= slot.Cap && want <= MaxSlots) return true;

        cxrs_emitter_pool_set_live(_emitterPool, slot.Index, slot.Live);
        NativeGrowOutcome go;
        byte status = cxrs_emitter_pool_grow_slot(_emitterPool, slot.Index, want, &go);
        if (go.Capped != 0) _capped++;
        if (status == ReserveFail) return false;
        if (status == ReserveOk && (int)go.NewCap == slot.Cap && (int)go.NewBase == slot.Base) return true;
        if (!ApplyArenaStatus(status, (int)go.ArenaCap))
        {
            int idx = slot.Index;
            int oldPart = slot.Part;
            if ((uint)oldPart < (uint)_tables.SlotOfPart.Length && _tables.SlotOfPart[oldPart] == idx + 1)
                _tables.SlotOfPart[oldPart] = 0;
            if (slot.Cap > 0)
            {
                if (slot.Chunk) FreeChunks(slot.Base, slot.Cap);
                ClearPtrs(slot.Base, slot.Cap);
            }
            Close(idx);
            cxrs_emitter_pool_reset_slot(_emitterPool, idx);
            cxrs_emitter_pool_sync_arena_cap(_emitterPool, (uint)_tables.ArenaCap);
            slot = default;
            slot.Index = idx;
            slot.Part = -1;
            slot.Seen = _frame;
            FlushChunkDestroys();
            return false;
        }

        int at = (int)go.NewBase, newCap = (int)go.NewCap, had = (int)go.OldLive, from = (int)go.OldBase, oldCap = (int)go.OldCap;
        Span<IntPtr> all = _ptrs.Span;
        Span<IntPtr> pt = all.Slice(at, newCap);
        var records = new Particle((IntPtr)_pool);
        for (int i = 0; i < newCap; i++) pt[i] = records[at + i].Ptr;
        for (int i = 0; i < had; i++)
            NativeMemory.Copy((void*)all[from + i], (void*)pt[i], (nuint)EngineLayout.ParticleStride);
        if (slot.Chunk && oldCap > 0) MoveChunks(from, had, oldCap, at);
        if (oldCap > 0) ClearPtrs(from, oldCap);
        slot.Base = at; slot.Cap = newCap; slot.Live = had;
        FlushChunkDestroys();
        return true;
    }

    /// <summary>Tombstone slots nothing has walked for a while, so an area the camera left stops holding pool
    /// blocks. Cheap and amortised: one slot per frame at most.</summary>
    private static void Reclaim()
    {
        int i = cxrs_emitter_pool_reclaim_one(_emitterPool);
        if (i < 0) return;
        int oldPart = _tab[i].Part;
        if ((uint)oldPart < (uint)_tables.SlotOfPart.Length && _tables.SlotOfPart[oldPart] == i + 1)
            _tables.SlotOfPart[oldPart] = 0;
        if (_tab[i].Cap > 0)
        {
            if (_tab[i].Chunk) FreeChunks(_tab[i].Base, _tab[i].Cap);
            ClearPtrs(_tab[i].Base, _tab[i].Cap);
        }
        Close(i);
        _tab[i] = default;
        _tab[i].Index = i;
        _tab[i].Part = -1;
        _tab[i].Seen = _frame;
        FlushChunkDestroys();
    }

    /// <summary>A DATABASE part died (<c>DbInputs.PartDestroyed</c>, which the feed's own fold drives off
    /// <see cref="Dirty.Destroyed"/>). The slot holds this emitter's whole memory and its texture reference,
    /// so both go here rather than waiting for the stale sweep.</summary>
    internal static void ForgetDbPart(int part)
    {
        WakeSleep(part);
        _tables.SceneCacheValid = false;
        if ((uint)part < (uint)_tables.CenMask.Length) _tables.CenMask[part] = 0;
        Particles.ForgetPart(part);
        int s = cxrs_emitter_pool_forget_part(_emitterPool, part);
        if ((uint)part < (uint)_tables.SlotOfPart.Length) _tables.SlotOfPart[part] = 0;
        if (s < 0) return;
        int oldPart = _tab[s].Part;
        if ((uint)oldPart < (uint)_tables.SlotOfPart.Length && _tables.SlotOfPart[oldPart] == s + 1)
            _tables.SlotOfPart[oldPart] = 0;
        if (_tab[s].Cap > 0)
        {
            if (_tab[s].Chunk) FreeChunks(_tab[s].Base, _tab[s].Cap);
            ClearPtrs(_tab[s].Base, _tab[s].Cap);
        }
        Close(s);
        _tab[s] = default;
        _tab[s].Index = s;
        _tab[s].Part = -1;
        _tab[s].Seen = _frame;
        FlushChunkDestroys();
    }

    /// <summary>The DB-mode emitter texture for this slot, acquiring it on first use. <c>TexKind.Auto</c>, like
    /// every other registry acquisition: a particle atlas ships as DDS or TGA and the registry decides which.
    /// </summary>
    private static uint TexOf(ref Slot slot, int part)
    {
        if (slot.Tex != 0) return slot.Tex;
        string? name = TexNamed(part);
        if (string.IsNullOrEmpty(name)) return 0;
        TexId id = TexRegistry.Acquire(name);
        slot.Tex = id.Value;
        return slot.Tex;
    }

    /// <summary>The texture the emitter of <paramref name="part"/> draws with, or null, also while its material is on its way. The
    /// name an emitter gives is a material's too: <c>Material::LoadTextures</c> @0x5c76d0 reads the <c>.mtr</c> of that name, whose
    /// <c>texture0</c> then takes the place of the texture; <see cref="AlloyRenderer.PictureTexture"/> goes ahead of it, as on a mesh.</summary>
    internal static string? TexNamed(int part)
    {
        ModelDef? model = (uint)part < (uint)SceneDb.PartModel.Length ? SceneDb.PartModel[part] : null;
        int n = model != null ? SceneDb.PartNode[part] : -1;
        string? name = model != null && (uint)n < (uint)model.Nodes.Length ? model.Nodes[n].Emitter?.Texture : null;
        if (string.IsNullOrEmpty(name)) return null;
        MtrDef? mtr = MtrDef.Resolve(name);
        if (mtr == null && MtrDef.Pending(name)) return null;
        return DrawRecipe.States(mtr, AlloyRenderer.PictureTexture) ? mtr.Textures[AlloyRenderer.PictureTexture]
             : DrawRecipe.States(mtr, 0) ? mtr.Textures[0] : name;
    }

    /// <summary>The GL name this slot's emitter draws with, or 0 -- the pass declines an emitter whose texture
    /// has not arrived rather than drawing a white quad over the scene. The registry marks its dependents
    /// dirty at arrival, so "not yet" resolves itself on a later frame.</summary>
    private static uint TexNameOf(ref Slot slot)
    {
        uint v = TexOf(ref slot, slot.Part);
        if (v == 0) return 0;
        TexRegistry.TryDrawable(new TexId(v), out uint name, out _);
        return name;
    }

    /// <summary>Area transition or context loss: every emitter pointer this table holds belongs to Parts the
    /// unload frees.</summary>
    internal static void Reset()
    {
        _resets++;
        FreeAllChunks();
        ClearPtrs(0, _ptrs.Length);
        for (int i = 0; i < _tabN; i++)
        {
            Close(i);
            _tab[i] = default; _tab[i].Index = i; _tab[i].Part = -1;
        }
        cxrs_emitter_pool_reset_all(_emitterPool);
        cxrs_emitter_pool_set_frame(_emitterPool, _frame);
        Array.Clear(_tables.SlotOfPart, 0, _tables.SlotOfPart.Length);
        Array.Clear(_tables.SleepIdxPlus1, 0, _tables.SleepIdxPlus1.Length);
        _tables.SleepCount = 0;
        _tables.SleepFreeHead = -1;
        _tables.SceneCacheValid = false;
        _tables.ScenePartCount = 0;
        _tabN = 0; _tables.OrderN = 0; _dbFrame = -1;
        // Same reason InvalidatePtrs() protects against stale raw pointers: Particles holds a raw Particle*
        // per captured emitter, and Reset drops every slot's memory at once.
        Particles.Forget();
        FlushChunkDestroys();
    }

    /// <summary>Stats for the period line.</summary>
    internal static string Stats(int frames)
    {
        if (!Armed) return string.Empty;
        int f = frames > 0 ? frames : 1;
        // Per frame, as floats: integer division read "em=0 parts=0" for an emitter that was live on a
        // third of the frames, which is indistinguishable from a simulation that is not running.
        string s = $"[emitsim] em={(float)_emitters / f:F1} parts={(float)_particles / f:F1} "
                 + $"born={_spawned} died={_died} dt={_dtSum:F2}s over {_steps} step(s)"
                 + (_steps > 0 && _dtSum <= 0f ? " (PAUSED -- vanilla freezes its particles here too)" : "");
        if (_chunk != 0) s += $" chunk={_chunk} (with engine particles {_chunkLive})";
        s += $" silent exits/frame: fade={(float)_fadeExit / f:F1} rate0={(float)_rate0 / f:F1} other-empty={(float)_idle / f:F1}"
           + $" (held, drawn but not stepped: {(float)_held / f:F1})";
        if (_p2pNoTarget != 0) s += $" p2p-untargeted={_p2pNoTarget}";
        // CX-188: IN VIEW, and the clause says so. The target walk is part of the full snapshot, which the
        // walk now takes only for an emitter it keeps -- so this counts the targeted emitters that were
        // stepped, not every targeted emitter in the area. A counter whose population changed under it and
        // kept its old name is a counter that lies.
        if (DbTargets != 0) s += $" p2p-targeted={DbTargets} (in view; the target walk is part of the fill)";
        // Per frame, like em= and parts= beside it: a period total here read as an alarm (523) for what is
        // half an emitter a frame. The peak is the demand one emitter's parameters implied; CAP-LOST is
        // births actually dropped, which is the part that is a bug -- vanilla has no ceiling to drop them at.
        if (_capped != 0) s += $" capped={(float)_capped / f:F2}/frame (wanted up to {_capPeak}, arena {MaxSlots})";
        if (_capLost != 0) s += $" CAP-LOST={_capLost} births VANILLA WOULD HAVE DRAWN";
        int freeSpans = cxrs_emitter_pool_free_count(_emitterPool);
        if (freeSpans != 0) s += $" free-spans={freeSpans}";
        if (_reclaimed != 0) s += $" reclaimed={_reclaimed}";
        if (_full != 0) s += $" table-full={_full}";
        if (_foreign != 0) s += $" foreign-scene={_foreign}";
        // CX-104: where the population came from, and how much of it the owned cull kept. A zero culled count
        // in a big area means the cull is not running (no camera), not that everything is on screen.
        s += $" src=db({DbInputs.EmitterCount}) scene={_dbScene} anim={(_dbAnim ? 1 : 0)}"
             + $" inview={_inView} culled={_outOfView}"
             + $" (skipped: dead={_dbDead} disabled={_dbDisabled} no-scene={_dbNoScene} other-scene={_dbOtherScene} no-def={_dbNoDef};"
             + $" radius {(_dbRMin == float.MaxValue ? 0f : _dbRMin):F2}..{_dbRMax:F2})";
        // CX-120: what DB mode cannot do yet, counted rather than assumed. Each one is a visible difference.
        if (_chunkSpawned != 0 || _chunkRefused != 0)
            s += $" chunk-spawned={_chunkSpawned}"
               + (_chunkRefused != 0 ? $" CHUNK-SPAWN-REFUSED={_chunkRefused}" : "");
        if (_bounce.Hits != 0 || _bounce.Casts != 0)
            s += $" bounce={_bounce.Hits}/{_bounce.Casts} (landed={_bounce.Landed})";
        if (_ungated != 0) s += $" UNGATED={(float)_ungated / f:F1}/frame (no scene animate column is written)";
        // Every revoke drops every emitter's particles AND Particles' capture table. One per area edge is
        // expected; one per frame means nothing ever accumulates and the period line would otherwise read
        // like an emitter that births and never lives.
        if (_resets != 0) s += $" TABLE-RESETS={_resets}";
        if (_windRefused != 0) s += $" NO-WIND={_windRefused} (Alloy's wind field is not armed)";
        if (_gustRefused != 0) s += $" NO-GUST={_gustRefused} (a detonation moved no air)";
        return s;
    }

    /// <summary>The period's own close. The counters this line reports belong to the PERIOD, so they are
    /// cleared where every other pass clears its own (<c>AlloyRenderer.EndFrame</c>, right after the report)
    /// rather than as a side effect of formatting the line -- which left them at the mercy of how many times,
    /// and whether, the line was built.</summary>
    internal static void ResetPeriod()
    {
        _emitters = 0; _particles = 0; _spawned = 0; _died = 0; _chunk = 0;
        DbTargets = 0;
        _p2pNoTarget = 0; _capped = 0; _reclaimed = 0; _full = 0; _foreign = 0;
        _capPeak = 0; _capLost = 0;
        _held = 0; _idle = 0; _fadeExit = 0; _rate0 = 0; _chunkLive = 0;
        _chunkSpawned = 0; _chunkRefused = 0; _windRefused = 0; _gustRefused = 0; _ungated = 0; _resets = 0;
        _bounce.Casts = 0; _bounce.Hits = 0; _bounce.Landed = 0;
        _dtSum = 0f; _steps = 0;
    }

    /// <summary>Seconds the simulation actually advanced this period, and the steps it took them in. A period
    /// that births and kills nothing while particles sit on screen has no TIME in it, which no other number
    /// can tell apart from a simulation that is not running. A zero over a non-zero step count means the game
    /// is PAUSED: the engine's <c>DeltaT</c> stops advancing while <c>GetActivePauseState</c> is non-zero.</summary>
    private static float _dtSum;
    private static int _steps;
}
