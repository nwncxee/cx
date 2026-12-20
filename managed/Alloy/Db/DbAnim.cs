using System;
using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Alloy.Mdl;
using CX.Framework;

namespace CX.Alloy.Db;

/// <summary>Per-object animation state: the <c>Gob</c> gate bytes this replaces.</summary>
[Flags]
internal enum ObjAnim : uint
{
    None = 0,
    /// <summary><c>Gob::IsAnimating</c> -- the object's own gate, on at creation.</summary>
    Animating = 1 << 0,
    /// <summary><c>Gob::IsForceAnimated</c> -- exempt from the SCENE's gate.</summary>
    Forced = 1 << 1,
    /// <summary><c>Gob::SetSynchronizeAnimations</c> -- take the step from the attach parent.</summary>
    Sync = 1 << 3,
    /// <summary>The record has been seated by <see cref="DbAnim.ObjectCreated"/>.</summary>
    Seated = 1 << 4,
    /// <summary>Something wrote this object's pose or placement since the last compose.</summary>
    Moved = 1 << 5,
    /// <summary>The composed matrices are current but the SKIN palette taken from them is not: a compose
    /// cleared <see cref="Moved"/> before skinning ran (the pose layer's intermediate compose, a getter's
    /// <see cref="DbAnim.ComposeFor"/> mid-step, or an external pose write). Consumed by
    /// <see cref="DbAnim.Finish"/> or <see cref="DbAnim.Settle"/>.</summary>
    SkinDue = 1 << 6,
    /// <summary>A new object, tree or run has not been posed yet, so the view gate must not hold it at rest.</summary>
    PoseOwed = 1 << 7,
    /// <summary>The intermediate pose-layer compose ran without <c>PlaceChildren</c>, so <c>FinishTail</c>
    /// still owes one child placement pass.</summary>
    ChildrenDue = 1 << 8,
}

/// <summary>The engine's <c>AnimRun+0xc</c> flag bits, as <c>Gob::PlayAnimation</c> @0x49a750 and
/// <c>Gob::Animate</c> @0x49d8c0 use them. Public because the seam passes the game's own int through.</summary>
public static class RunFlags
{
    /// <summary>The run is fading out; its weight ramps down and it is dropped at zero.</summary>
    public const int FadeOut = 0x1;        // not-an-offset: AnimRun+0xc flag bit
    /// <summary>Start at full weight: no fade-in, and the animation's own cross-fade time is not taken.</summary>
    public const int NoFadeIn = 0x2;       // not-an-offset: AnimRun+0xc flag bit
    /// <summary>Loop, firing <c>loop&lt;name&gt;</c> at each wrap.</summary>
    public const int Loop = 0x4;           // not-an-offset: AnimRun+0xc flag bit
    /// <summary>An add-in run: it layers over the queue and does not evict the runs below it.</summary>
    public const int AddIn = 0x8;          // not-an-offset: AnimRun+0xc flag bit
    /// <summary>Take the starting time from the run below this one.</summary>
    public const int InheritTime = 0x10;   // not-an-offset: AnimRun+0xc flag bit
    /// <summary>Queued: this run does not advance until the run below it finishes.</summary>
    public const int Queued = 0x20;        // not-an-offset: AnimRun+0xc flag bit
    /// <summary>Do not look for an existing run of the same animation to reuse.</summary>
    public const int NoReuse = 0x40;       // not-an-offset: PlayAnimation argument bit
    /// <summary>Act only on a run that already exists (and end it); never create one.</summary>
    public const int EndOnly = 0x80;       // not-an-offset: PlayAnimation argument bit
    /// <summary>The trace channel. Nothing in ordinary play sets it and its engine reporter has no DB form, so
    /// a run carrying it is animated normally and the bit is counted (<c>trace</c> on the period line).</summary>
    public const int Trace = 0x100;        // not-an-offset: AnimRun+0xc flag bit
    /// <summary>Fade out NOW rather than ramping (and, on an existing run of the same name, fade that one).</summary>
    public const int FadeNow = 0x200;      // not-an-offset: AnimRun+0xc flag bit
}

/// <summary>The animation runtime, behaviour solvers, dangly and skin poses over <see cref="SceneDb"/>, and the
/// transform step that composes <c>ObjWorld</c>/<c>PartWorld</c>. Game thread. This replaces
/// <c>Scene::Animate</c> + <c>Gob::Animate</c>: the queue advance, the pose walk, the keyframe and lifecycle
/// events, the behaviour solve and the look-at. The one engine-layout object it reads is <c>CAurBehavior</c>.</summary>
public static unsafe partial class DbAnim
{
    /// <summary>Initial run-block table size and runaway sanity ceiling; C# run arrays double on demand up to
    /// <see cref="MaxBlocks"/>, bounding the objects ANIMATING at one instant.</summary>
    private const int InitialBlocks = 512, MaxBlocks = SceneDb.MaxObjects;
    /// <summary>Runs one object may stack. The engine's queue is unbounded; two is the common depth (a pose and
    /// the one fading out of it) and add-ins take the rest. An overflow drops the OLDEST run, is counted and is
    /// said once -- never a quiet hole.</summary>
    private const int MaxRuns = 8;
    /// <summary>The attach chain's runaway guard, and the depth the dependency walk descends.</summary>
    private const int MaxAttach = 8, MaxDepth = 64;
    /// <summary>The engine's <c>sprintf</c> buffer for a lifecycle event name.</summary>
    private const int NameMax = 0x40;   // not-an-offset: the engine's sprintf buffer size

    // ---- per-object state (index-aligned columns; the game thread is the only writer) ----

    private static readonly ObjAnim[] _flags = new ObjAnim[SceneDb.MaxObjects];
    /// <summary>The add-in animation source searched ahead of the object's own model (<c>Gob+0x80</c>).</summary>
    private static readonly ModelDef?[] _addIn = new ModelDef?[SceneDb.MaxObjects];
    /// <summary>The animation-speed multiplier and its linear ramp (the engine's <c>Gob+0x400</c> lerp).</summary>
    private static readonly float[] _speed = new float[SceneDb.MaxObjects];
    private static readonly float[] _speedTo = new float[SceneDb.MaxObjects];
    private static readonly float[] _speedRate = new float[SceneDb.MaxObjects];
    /// <summary>The visual-transform scale an ATTACHED child multiplies in (<c>Gob+0x1c0</c>).</summary>
    private static readonly float[] _visScale = new float[SceneDb.MaxObjects];
    private static readonly float[] _visScaleTo = new float[SceneDb.MaxObjects];
    private static readonly float[] _visScaleRate = new float[SceneDb.MaxObjects];
    /// <summary>Carries a script visual transform (the compose folds the adjusted getters in), and one of its
    /// lerps is still travelling (recompose every frame until it lands).</summary>
    private static readonly bool[] _vt = new bool[SceneDb.MaxObjects], _vtLerp = new bool[SceneDb.MaxObjects];
    [StructLayout(LayoutKind.Sequential)]
    private struct NativeInsertOutcome
    {
        public byte Ok, Overflowed, InsertAt, OldN, NewN, Pad0, Pad1, Pad2;
        public int Block;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct NativeRemoveOutcome
    {
        public byte Ok, OldN, NewN, Pad;
        public int Block, FreedBlock;
    }

    private const byte EnterOk = 0, EnterCycle = 1, EnterDeep = 2;

    [DllImport("cxrs")] private static extern IntPtr cxrs_anim_pool_new(int maxObjects, int maxBlocks, int maxRuns);
    [DllImport("cxrs"), SuppressGCTransition] private static extern int cxrs_anim_pool_block_of(IntPtr p, int obj);
    [DllImport("cxrs"), SuppressGCTransition] private static extern int cxrs_anim_pool_give_block(IntPtr p, int obj);
    [DllImport("cxrs"), SuppressGCTransition] private static extern byte cxrs_anim_pool_insert(IntPtr p, int obj, int k, NativeInsertOutcome* o);
    [DllImport("cxrs"), SuppressGCTransition] private static extern byte cxrs_anim_pool_remove(IntPtr p, int obj, int k, NativeRemoveOutcome* o);
    [DllImport("cxrs")] private static extern IntPtr cxrs_attach_guard_new(int maxObjects, int maxDepth);
    [DllImport("cxrs"), SuppressGCTransition] private static extern byte cxrs_attach_guard_enter(IntPtr g, int obj);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_attach_guard_leave(IntPtr g, int obj);
    [DllImport("cxrs"), SuppressGCTransition] private static extern byte cxrs_attach_guard_in_snap(IntPtr g, int obj);
    [DllImport("cxrs")] private static extern IntPtr cxrs_dirty_cursor_new(int maxObjects);
    [DllImport("cxrs"), SuppressGCTransition] private static extern int cxrs_dirty_cursor_begin_obj(IntPtr c, int takes);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_dirty_cursor_set_obj(IntPtr c, int upTo);
    [DllImport("cxrs"), SuppressGCTransition] private static extern int cxrs_dirty_cursor_begin_part(IntPtr c, int takes);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_dirty_cursor_set_part(IntPtr c, int upTo);
    [DllImport("cxrs"), SuppressGCTransition] private static extern byte cxrs_dirty_cursor_part_is_newer(IntPtr c, int obj, long markAt);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_dirty_cursor_set_part_clock(IntPtr c, int obj, long clock);

    private readonly struct BlockView { public int this[int i] => cxrs_anim_pool_block_of(_animPool, i); }

    /// <summary>Verus-verified animation run-block allocator and queue-length tracker.</summary>
    private static readonly IntPtr _animPool = cxrs_anim_pool_new(SceneDb.MaxObjects, MaxBlocks, MaxRuns);
    private static readonly BlockView _block = default;
    private static readonly byte[] _runN = new byte[SceneDb.MaxObjects];
    /// <summary>The frame this object was last animated and last composed, so a second visit in one frame is
    /// the engine's own double-step refusal and an on-demand compose is free.</summary>
    private static readonly int[] _animAt = new int[SceneDb.MaxObjects];
    private static readonly int[] _composeAt = new int[SceneDb.MaxObjects];

    // ---- the run pool ----

    private sealed class RunPoolState
    {
        public AnimDef?[] Anim = new AnimDef?[InitialBlocks * MaxRuns];
        public float[] Rate = new float[InitialBlocks * MaxRuns];
        public float[] Prev = new float[InitialBlocks * MaxRuns];
        public float[] Time = new float[InitialBlocks * MaxRuns];
        public float[] Blend = new float[InitialBlocks * MaxRuns];
        public float[] Fade = new float[InitialBlocks * MaxRuns];
        public float[] PosScale = new float[InitialBlocks * MaxRuns];
        public int[] Flags = new int[InitialBlocks * MaxRuns];
        public byte[] Done = new byte[InitialBlocks * MaxRuns];

        public void EnsureBlocks(int blocks)
        {
            int want = blocks * MaxRuns;
            if (want <= Anim.Length) return;
            int cap = Anim.Length, limit = MaxBlocks * MaxRuns;
            while (cap < want && cap < limit) cap = Math.Min(limit, cap * 2);
            Array.Resize(ref Anim, cap);
            Array.Resize(ref Rate, cap);
            Array.Resize(ref Prev, cap);
            Array.Resize(ref Time, cap);
            Array.Resize(ref Blend, cap);
            Array.Resize(ref Fade, cap);
            Array.Resize(ref PosScale, cap);
            Array.Resize(ref Flags, cap);
            Array.Resize(ref Done, cap);
        }
    }

    private static readonly RunPoolState _runPool = new();
    private static AnimDef?[] _rAnim => _runPool.Anim;
    private static float[] _rRate => _runPool.Rate;
    private static float[] _rPrev => _runPool.Prev;
    private static float[] _rTime => _runPool.Time;
    private static float[] _rBlend => _runPool.Blend;
    private static float[] _rFade => _runPool.Fade;
    private static float[] _rPosScale => _runPool.PosScale;
    private static int[] _rFlags => _runPool.Flags;
    private static byte[] _rDone => _runPool.Done;

    private static ExtenderLog? _log;
    private static int _frame = 1;

    /// <summary>Per-scene animation pass serials (<c>Scene+0x1b8</c>) and active game-side behavior dispatch
    /// depth so cross-scene dependencies and dispatched <c>CAurBehavior</c> controls respect the target's own
    /// scene pass instead of double-stepping it.</summary>
    private sealed class AnimSerialState
    {
        public readonly int[] SceneFrame = new int[SceneDb.MaxScenes];
        public int BehaviorDepth;
    }

    private static readonly AnimSerialState _serial = new();

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    private static int NextPass() => _frame = RustHost.P18DbAnimNextPass(_frame);

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    private static int AdvanceScenePass(DbId scene)
    {
        int p = NextPass();
        if (SceneDb.Scenes.Valid(scene)) _serial.SceneFrame[scene.Index] = p;
        return p;
    }

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    private static int ScenePassOf(int objIndex)
    {
        DbId sc = SceneDb.ObjScene[objIndex];
        if (!SceneDb.Scenes.Valid(sc)) return 0;
        int si = sc.Index;
        int p = _serial.SceneFrame[si];
        if (p == 0) _serial.SceneFrame[si] = p = NextPass();
        return p;
    }

    /// <summary>Clear a destroyed scene's animation pass serial.</summary>
    internal static void SceneDestroyed(DbId scene)
    {
        if ((uint)scene.Index < (uint)_serial.SceneFrame.Length) _serial.SceneFrame[scene.Index] = 0;
    }
    /// <summary>The dirty count the hit test was last folded at: the fold is per FRAME, and Animate is per
    /// scene. A shrink means the consumer took the list, so the next fold is due.</summary>
    private static long _foldedAt = -1;
    private static int _foldSkipped;

    /// <summary>Per-period counters. Each refusal is a hole in a pose, so each has its own count rather than a
    /// shared "errors".</summary>
    private static int _objects, _skipped, _runs, _crossfades, _dropped, _lookAts, _posed, _controllers;
    private static int _queueFull, _unbound, _noBlock, _bezier, _morphs, _traced;

    /// <summary>The animation clock the GAME handed this period, summed. NOT the global <c>DeltaT</c> the particle
    /// sim reads (the pause-frozen timer at <c>CClientExoAppInternal+0x50</c>): the <c>Animate</c> slot's dt comes
    /// from <c>CClientAIMaster::UpdateState</c> @0xa91c30 via the timer at <c>+0x60</c>, snapshotted
    /// unconditionally. So animation time with no particle time is a PAUSED game, and neither is no game update.</summary>
    private static float _periodDt;
    /// <inheritdoc cref="_periodDt"/>
    private static int _periodCalls;

    /// <summary>Bind the log, from the <c>dbanim</c> pass entry's attach -- so a refusal from this runtime
    /// reaches <c>cx.log</c> from the first frame of the session.</summary>
    public static void Bind(ExtenderLog log) => _log = log;

    /// <summary>Compact dense set of objects with active animation work (runs, behaviors, look-at, ramps,
    /// dangly/skin, or pending wind/mist position flush), replacing the per-frame full-scene walk.</summary>
    private sealed class ActiveObjState
    {
        public int[] Objects = new int[256];
        public int Count;
        public readonly int[] Pos = new int[SceneDb.MaxObjects];
        public int DirtyTakes = -1, DirtyUpTo;
    }

    private sealed class SettleFoldState
    {
        public long Clock = -1, Composes = -1;
    }

    private static readonly ActiveObjState _active = new();
    private static readonly SettleFoldState _foldStamp = new();

    /// <summary>The named-bone layer's per-object tree generation, bumped when the object's part range rebuilds.</summary>
    internal static int TreeGenOf(DbId obj) => SceneDb.Objects.Valid(obj) ? _named.TreeGen[obj.Index] : -1;

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    private static void ActiveAdd(int i)
    {
        ActiveObjState st = _active;
        if ((uint)i >= SceneDb.MaxObjects || st.Pos[i] != 0) return;
        if (st.Count >= st.Objects.Length)
            Array.Resize(ref st.Objects, Math.Min(SceneDb.MaxObjects, st.Objects.Length * 2));
        int idx = st.Count++;
        st.Objects[idx] = i;
        st.Pos[i] = idx + 1;
    }

    private static void ActiveRemove(int i)
    {
        ActiveObjState st = _active;
        int p1 = (uint)i < SceneDb.MaxObjects ? st.Pos[i] : 0;
        if (p1 != 0) ActiveRemoveAt(p1 - 1);
    }

    private static void ActiveRemoveAt(int idx)
    {
        ActiveObjState st = _active;
        int i = st.Objects[idx];
        int last = --st.Count;
        if (idx != last)
        {
            int moved = st.Objects[last];
            st.Objects[idx] = moved;
            st.Pos[moved] = idx + 1;
        }
        st.Pos[i] = 0;
    }

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    private static bool IsRootCreature(int i)
        => (SceneDb.ObjFlags[i] & ObjFlag.Creature) != 0 && !Grafted(i)
        && SceneDb.ObjAttachTo[i].IsNull && SceneDb.RiderParent(i).IsNull;

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    private static bool NeedsActive(int i)
        => !Idle(i)
        || ((SceneDb.ObjSeamFlags[i] & (uint)SeamFlag.Wind) != 0 && SceneDb.ObjSeamPrevPos[i] != SceneDb.ObjWorld[i].Translation)
        || (IsRootCreature(i) && SceneDb.ObjMistPrev[i] != SceneDb.ObjWorld[i].Translation);

    private static void ActivePollDirty()
    {
        DbTable objs = SceneDb.Objects;
        ActiveObjState st = _active;
        int takes = objs.DirtyTakes;
        if (takes != st.DirtyTakes) { st.DirtyTakes = takes; st.DirtyUpTo = 0; }
        int n = objs.DirtyCount;
        for (int k = st.DirtyUpTo; k < n; k++)
        {
            int i = objs.DirtyIndex(k);
            if (!objs.LiveAt(i)) continue;
            if (NeedsActive(i)) ActiveAdd(i);
        }
        st.DirtyUpTo = n;
    }

    /// <summary>Advance every animated object of <paramref name="scene"/> by <paramref name="dt"/> seconds
    /// (the CAurScene <c>Animate</c> slot), then compose the world matrices of what moved.</summary>
    public static void Animate(DbId scene, float dt)
    {
        if (!SceneDb.Scenes.Valid(scene)) return;
        long t0 = FrameZones.Now, hit0 = FrameZones.Ticks(FrameZones.Zone.HitFoldAi);
        AdvanceScenePass(scene);
        // No _poseGen bump: Animate runs once per SCENE (~8 a frame), and a bump here recomposed every dirty
        // object at each one (24k part composes a frame for ~94 that stepped). A step marks Moved, which
        // Stale() honours under any generation. CX-188: nothing bumps it in a live frame any more -- Settle's
        // once-a-frame bump was the same mistake one level up (see DbXform._poseGen).
        // Only the world scene resets the dirty-tail cursor in Animate; GUI panel animates advance from the tail
        // without re-walking the global dirty list 8x a frame (Settle resets the cursor at the frame boundary).
        int si = scene.Index;
        bool world = SceneDb.SceneIsWorld[si];
        if (world) _dirtyUpTo = 0;
        _danglyDt = dt;
        _periodDt += dt; _periodCalls++;
        if (world) _census.WorldAnimates++; else _census.PanelAnimates++;
        ActivePollDirty();
        RateBegin(si);
        StitchBeginFrame(world);
        try
        {
            ActiveObjState active = _active;
            for (int k = active.Count - 1; k >= 0; k--)
            {
                if (k >= active.Count) continue;
                int i = active.Objects[k];
                if (!SceneDb.Objects.LiveAt(i)) { ActiveRemoveAt(k); continue; }
                if (SceneDb.ObjScene[i].Value != scene.Value) continue;
                DbId obj = SceneDb.Objects.IdAt(i);
                bool alive = StepObject(obj, dt, 0);
                if (!alive || !SceneDb.Objects.Valid(obj) || !NeedsActive(i))
                {
                    if (k < active.Count && active.Objects[k] == i) ActiveRemoveAt(k);
                    else ActiveRemove(i);
                }
            }
        }
        finally { StitchEndFrame(); }
        if (!world)
        {
            DbList? members = SceneDb.SceneObjects[si];
            if (members != null) StepLineModels(members);
        }
        RateEnd();
        DanglyDrain();
        LodChoose(si);
        long tCompose = FrameZones.Now;
        ComposePending();
        FrameZones.Add(FrameZones.Zone.AnimCompose, tCompose);
        FlushSkinDue();
        // After the world matrices and before anything consumes the dirty list: the hit test's bounds and its
        // index are folded from the same change set (CONTRACTS, the hit stream). Non-world GUI panel scenes
        // defer their dirty-object fold to Settle() (or on-demand HitFeed.Sync() on hit checks) so 1 moving UI
        // element does not re-walk the world's dirty entries 7x per frame.
        if (world)
        {
            DbTable objs = SceneDb.Objects;
            long dirtyNow = objs.DirtyMark, clockNow = objs.MarkClock, composes = _composeIdle.TotalComposes;
            if (dirtyNow != _foldedAt || clockNow != _foldStamp.Clock || composes != _foldStamp.Composes)
            {
                _foldedAt = dirtyNow;
                _foldStamp.Clock = clockNow;
                _foldStamp.Composes = composes;
                long tHit = FrameZones.Now;
                HitFeed.Fold();
                FrameZones.Add(FrameZones.Zone.HitFoldAi, tHit);
            }
            else _foldSkipped++;
        }
        else _foldSkipped++;
        // Net of the fold, which has its own bracket in the same (Ai) zone: counting it in both would make the
        // two nested numbers add up to more than the Animate slot actually costs.
        FrameZones.Add(FrameZones.Zone.Anim, t0, FrameZones.Ticks(FrameZones.Zone.HitFoldAi) - hit0);
    }

    /// <summary>The frame boundary's last compose, just before the dirty lists are taken: an object created or
    /// moved after the frame's last scene animate (the main menu rebuilt as a NUI window closes) would otherwise
    /// leave the list uncomposed and keep its slot's previous tenant's world matrix.</summary>
    public static void Settle()
    {
        long t = FrameZones.Now, hit0 = FrameZones.Ticks(FrameZones.Zone.HitFold);
        // The WHOLE list, as Animate walks it: an object already on it, behind the cursor, that moved again is
        // not re-appended, so a tail walk would miss it. Skip reset + re-walk when neither objects nor part
        // pose/tree clocks moved since the last completed compose.
        if (!ComposeIsSettled())
        {
            _dirtyUpTo = 0;
            _partDirtyUpTo = 0;
            ComposePending();
        }
        FlushSkinDue();
        DbTable objs = SceneDb.Objects;
        long objMark = objs.DirtyMark, objClock = objs.MarkClock, composes = _composeIdle.TotalComposes;
        if (objMark != _foldedAt || objClock != _foldStamp.Clock || composes != _foldStamp.Composes)
        {
            _foldedAt = objMark;
            _foldStamp.Clock = objClock;
            _foldStamp.Composes = composes;
            long tHit = FrameZones.Now;
            HitFeed.Fold();
            FrameZones.Add(FrameZones.Zone.HitFold, tHit);
        }
        else _foldSkipped++;
        FrameZones.Add(FrameZones.Zone.Settle, t, FrameZones.Ticks(FrameZones.Zone.HitFold) - hit0);
    }

    /// <summary>The models riding a panel text's visible lines, stepped by zero as <c>StringGob::Render</c>
    /// @0x5933a0 steps each before drawing it. They are in no scene, so the walk never reaches them, and a
    /// chat portrait's hover highlight is an animation only this step applies.</summary>
    private static void StepLineModels(DbList members)
    {
        for (int k = 0; k < members.Count; k++)
        {
            QuadList? lines = SceneDb.ObjVisible[members[k].Index] ? TextObjects.Of(members[k])?.PublishedQuads : null;
            if (lines == null) continue;
            for (int j = 0; j < lines.AttachedCount; j++) StepObject(lines.Attached[j].Model, 0f, 0);
        }
    }

    /// <summary><c>Gob::Animate(float)</c> on one object: respects the target's per-scene frame serial when
    /// reached as a dependency from a dispatched engine behaviour (<c>CAurBehaviorCrossSceneAttach</c>,
    /// <c>CAurBehaviorSubwindow</c>, <c>CAurBehavior::Control</c>), and forces a single step when called from
    /// outside behaviour dispatch (<c>CAurObject::AnimateExternal</c>, camera animate).</summary>
    private static void AnimateFromSeam(DbId obj, float dt)
    {
        int bd = _serial.BehaviorDepth;
        if (bd > 0)
        {
            // Clear BehaviorDepth across the nested StepObject so an event callback inside it can still
            // issue a genuine CAurObject::AnimateExternal while sibling dependencies in Control stay guarded.
            _serial.BehaviorDepth = 0;
            try { StepObject(obj, dt, bd); }
            finally { _serial.BehaviorDepth = bd; }
            return;
        }
        AnimateOneExternal(obj, dt);
    }

    /// <summary>One object advanced outside any scene walk (<c>CAurObject::AnimateExternal</c> @0x53a560).
    /// The engine brackets the <c>Gob::Animate</c> call with the scene's external-animate counter; in DB mode
    /// forcing this object's own stamp lets it advance once without invalidating siblings in its scene.</summary>
    private static void AnimateOneExternal(DbId obj, float dt)
    {
        if (!SceneDb.Objects.Valid(obj)) return;
        long t0 = FrameZones.Now;
        // The engine's AnimateExternal bumps the scene's counter either side of the Gob::Animate call, which
        // is exactly "let this one object step again". Forcing its own stamp says that without giving every
        // OTHER object a second step this frame.
        _animAt[obj.Index] = 0;
        _dangly.WindFrame = -1;
        // The game asked for this step, possibly from inside the walk, and the gate would swallow it.
        bool gate = _view.On, rate = _rate.On, worldActive = _rate.WorldActive;
        _view.On = false;
        _rate.On = false;
        _rate.WorldActive = false;
        try
        {
            StepObject(obj, dt, 0);
        }
        finally
        {
            _view.On = gate;
            _rate.On = rate;
            _rate.WorldActive = worldActive;
        }
        long tCompose = FrameZones.Now;
        ComposePending();
        FrameZones.Add(FrameZones.Zone.AnimCompose, tCompose);
        FlushSkinDue();
        FrameZones.Add(FrameZones.Zone.Anim, t0);
    }

    // ================= one object =================

    /// <summary>One object's whole animate step, in the engine's order (<c>Gob::Animate</c> @0x49d8c0): the
    /// frame-serial guard, the behaviour solve, the gates, the look-at, the queue advance (pose then events per
    /// run), the part walk and the compose. <paramref name="depth"/> bounds the dependency recursion the base
    /// behaviour solve makes. False = the object died under something this step ran.</summary>
    private static bool StepObject(DbId obj, float dt, int depth)
    {
        if (!SceneDb.Objects.Valid(obj)) return false;
        int i = obj.Index;
        // The engine's frame-serial guard (Gob+0x458 against its OWN Scene+0x1b8): an object reached twice
        // in one pass of its scene -- by the walk, a same-scene dependency, or a cross-scene GUI attachment
        // running in another scene -- advances once. Un-scened objects have no scene serial and always step.
        int pass = ScenePassOf(i);
        if (pass != 0 && _animAt[i] == pass) { _skipped++; return true; }
        MovedGust(i);
        MovedMist(i);
        if (Idle(i)) { _idle++; return true; }
        if (pass != 0) _animAt[i] = pass;
        _objects++;
        CensusStep(i);

        bool held = OffView(i);
        if (!held && _rate.WorldActive && (SceneDb.ObjFlags[i] & ObjFlag.Creature) != 0 && SceneDb.ObjAttachTo[i].IsNull)
            RateRecordCreature(i);
        bool settlingLight = LightmapBake.SettlingClose && _view.HasLight[i] && !SettledIndex(i);
        byte prevBand = _rate.Band[i];
        float step = (held || settlingLight) ? dt : RateStep(i, dt);
        if (step < 0f)
        {
            // Near-crowd 1/2 objects still run PartWalk so cloaks stay smooth; far/low-rank 1/4 and 1/8
            // objects skip PartWalk on deferred frames (except on the single frame leaving band <= 1 so
            // DanglyDropRig/DanglyDropStock settles cloaks to rest immediately instead of freezing mid-swing).
            if (_rate.Band[i] <= 1 || prevBand <= 1) PartWalk(obj);
            return true;
        }
        dt = step;

        Ramp(i, dt);

        // BEFORE the pose and before any event: an attachment is solved against the transform its parent had
        // at the end of the previous frame, and the base solver animates each dependency first.
        if (!BehaviorControl(obj, dt, depth)) return false;
        if (!SceneDb.Objects.Valid(obj)) return false;

        if (!Gates(obj)) { Finish(obj); return true; }
        if (held)
        {
            _census.WorldStepsHeld++;
            RateForget(i);
            FinishTail(obj);
            return true;
        }

        // the pose layer puts its last corrections back BEFORE the pose: a crossfade blends from the column
        bool layer = PoseLayer(i);
        if (layer && PoseBefore(obj, dt)) Moved(i);
        int n = _runN[i];
        if (n != 0 && !StartQueued(obj, n - 1)) return false;
        if (!Advance(obj, SyncDt(i, dt), _runN[i])) return false;
        _flags[i] &= ~ObjAnim.PoseOwed;
        // AFTER the queue: the engine's look-at is an add-in run at index 0, so it is the LAST thing to write
        // the head's pose. Before the advance it would be overwritten by the animation's own head track at
        // weight 1 and the head would never turn.
        if (!LookAtStep(obj, dt)) return false;
        if (layer && SceneDb.Objects.Valid(obj))
        {
            if (SceneDb.ObjAttachTo[i].IsNull)
            {
                // Skip PlaceChildren on this intermediate compose so FinishTail runs PlaceChildren once.
                // ComposeIndexCore transfers Moved to SkinDue whenever skinning is owed, including when an
                // animation event callback calls ComposeFor earlier in this step.
                ComposeAsNoChildren(ComposeCause.Stepped, i);
                if (PoseAfter(obj, dt)) Moved(i);
            }
            else
            {
                // Attached items only read local bone rotations and ObjWorld in PoseAfter, so skip the
                // intermediate part-tree compose unless this object has never composed once.
                if (_composeAt[i] == 0) ComposeAsNoChildren(ComposeCause.Stepped, i);
                if (PoseAfter(obj, dt)) Moved(i);
            }
        }
        Finish(obj);
        return true;
    }

    /// <summary>
    /// Has this record anything to do at all? A scene's member list is walked every frame and in a settled area
    /// nearly every member has no run queue, behaviour, look-at, ramp or dangly part, so this test is what makes
    /// stepping them free. Every term is a transition something else already records, so nothing needs
    /// invalidating; <see cref="ObjAnim.Moved"/> is deliberately NOT one -- a moved object composes from the dirty list.
    /// </summary>
    private static bool Idle(int i)
        => _runN[i] == 0 && _behavior[i] == 0 && !_lookAt[i].Active
        && _speedRate[i] <= 0f && _visScaleRate[i] <= 0f && !_vtLerp[i]
        && !_hasDangly[i]
        && (!_hasSkin[i] || (Grafted(i) && (_flags[i] & (ObjAnim.Moved | ObjAnim.SkinDue | ObjAnim.PoseOwed)) == 0))
        && !_stitch.Due[i];

    private static int _idle;

    /// <summary><c>Gob::Animate</c>'s point-source gust @0x59dc66: a wind-enabled object that MOVED since its last
    /// step registers one source at its new position -- radius 1.0, life the distance moved, strength the object's
    /// own <c>Gob+0x1a0</c>. This term is the whole of the felt wind. It also stamps the previous position
    /// <c>Gob::GetPreviousPosition</c> answers. Hot, once per member per frame: flag test first, no allocation.</summary>
    private static void MovedGust(int i)
    {
        if ((SceneDb.ObjSeamFlags[i] & (uint)SeamFlag.Wind) == 0) return;
        Vector3 now = SceneDb.ObjWorld[i].Translation;
        Vector3 was = SceneDb.ObjSeamPrevPos[i];
        SceneDb.ObjSeamPrevPos[i] = now;
        // The engine's "no previous position yet" sentinel, which Gob::Gob seeds all three words with.
        if (was.X == SceneDb.NoPrevPos || was == now) return;
        if (!CX.Alloy.AlloyWind.Owned) return;
        Vector3 d = now - was;
        CX.Alloy.AlloyWind.AddGust(now, GustRadius, d.Length(), SceneDb.ObjSeamWind[i]);
        _gusts++;
    }

    /// <summary>A root creature that moved since its last step parts the ground mist and the air's dust, wind-enabled or not.
    /// Attached creature pieces (heads, helmets, cloaks, robes, VFXes) are skipped so they never emit extra wakes at head height.
    /// Hot, once per member per frame.</summary>
    internal static void MovedMist(int i)
    {
        if (!IsRootCreature(i)) return;
        Vector3 now = SceneDb.ObjWorld[i].Translation, was = SceneDb.ObjMistPrev[i];
        SceneDb.ObjMistPrev[i] = now;
        if (was == now) return;
        CX.Alloy.GroundMist.Part(was, now);
        CX.Alloy.WorldImpulses.WalkerWake(was, now);
        CX.Alloy.AirScene.OnPart(was, now);
    }

    /// <summary>The radius <c>Gob::Animate</c>'s gust call site passes.</summary>
    private const float GustRadius = 1f;

    private static long _gusts;

    /// <summary>Per object, scanned once per part range: does it hold a dangly part, and does it hold a
    /// skinned one? Both were a scan of the whole range on EVERY step before.</summary>
    private static readonly bool[] _hasDangly = new bool[SceneDb.MaxObjects];
    private static readonly bool[] _hasSkin = new bool[SceneDb.MaxObjects];

    /// <summary>Re-derive the two tree facts. Called wherever the part range changes -- creation, a tree
    /// swap -- and nowhere else.</summary>
    private static void ScanTree(int i)
    {
        bool dangly = false, skin = false, light = false;
        int first = SceneDb.ObjPartFirst[i], n = SceneDb.ObjPartCount[i];
        for (int k = 0; k < n; k++)
        {
            int p = first + k;
            ModelDef? m = SceneDb.PartModel[p];
            if (m == null) continue;
            int node = SceneDb.PartNode[p];
            if ((uint)node >= (uint)m.Nodes.Length) continue;
            NodeDef nd = m.Nodes[node];
            if (nd.Kind == NodeKind.Dangly) dangly = true;
            if (nd.Kind == NodeKind.Light) light = true;
            if (nd.Skin != null) skin = true;
        }
        _hasDangly[i] = dangly;
        _hasSkin[i] = skin;
        _view.HasLight[i] = light;
        _flags[i] |= ObjAnim.PoseOwed;
        if (dangly || skin) ActiveAdd(i);
        // The new tree owes a stitch and a palette, and the step tail is the only thing that pays them: a
        // reduced-rate object must not wear the old tree's skin for three more frames.
        RateForget(i);
    }

    /// <summary>The three animate gates, in the engine's order: the scene's unless the object is
    /// force-animated, then the object's own.</summary>
    private static bool Gates(DbId obj)
    {
        int i = obj.Index;
        DbId scene = SceneDb.ObjScene[i];
        bool valid = SceneDb.Scenes.Valid(scene);
        return RustHost.P18DbAnimGatesAllow(valid, valid && SceneGate(scene), (uint)_flags[i]);
    }

    /// <summary>The time a synchronised object advances by: its attach parent's own rate, so a head, a cloak
    /// and a held weapon stay on the body's frame (<c>Gob::SetSynchronizeAnimations</c>).</summary>
    private static float SyncDt(int i, float dt)
    {
        if ((_flags[i] & ObjAnim.Sync) == 0) return dt;
        DbId p = SceneDb.ObjAttachTo[i];
        return SceneDb.Objects.Valid(p) ? dt * _speed[p.Index] : dt;
    }

    /// <summary>The two linear ramps that stand in for the engine's <c>LerpFloat</c> pair.</summary>
    private static void Ramp(int i, float dt)
    {
        if (_speedRate[i] > 0f)
        {
            RustP18AnimRampOut r = RustHost.P18DbAnimRampStep(_speed[i], _speedTo[i], _speedRate[i], dt);
            _speed[i] = r.Value;
            _speedRate[i] = r.Rate;
        }
        if (_visScaleRate[i] > 0f)
        {
            RustP18AnimRampOut r = RustHost.P18DbAnimRampStep(_visScale[i], _visScaleTo[i], _visScaleRate[i], dt);
            _visScale[i] = r.Value;
            _visScaleRate[i] = r.Rate;
            if (r.Changed != 0)
            {
                _anchor.VisScaleSeq++;
                Moved(i);
            }
        }
        if (_vtLerp[i]) Moved(i);
    }

    /// <summary>The tail of a step: the part walk (which is where the dangly solve hangs) and the compose, so a
    /// getter right after this answers from a current matrix.</summary>
    private static void Finish(DbId obj)
    {
        PartWalk(obj);
        FinishTail(obj);
    }

    /// <summary>The compose and skin a step owes for what moved it. An object the view gate holds pays only this:
    /// the engine's held object stops short of its part walk too, so a cloak does not swing out of view.</summary>
    private static void FinishTail(DbId obj)
    {
        int i = obj.Index;
        ObjAnim f = _flags[i];
        bool stitchDue = _stitch.Due[i];
        if ((f & (ObjAnim.Moved | ObjAnim.SkinDue | ObjAnim.ChildrenDue)) == 0 && !stitchDue) return;
        // Only when the matrices are actually out of date: ObjAnim.SkinDue says they are current and only the
        // palette is owed (CX-188, the double compose).
        if ((f & ObjAnim.Moved) != 0)
        {
            long tCompose = FrameZones.Now;
            ComposeAs(ComposeCause.Stepped, i);
            FrameZones.Add(FrameZones.Zone.AnimCompose, tCompose);
        }
        else
        {
            if ((f & ObjAnim.SkinDue) != 0) _skinOnly++;
            if ((f & ObjAnim.ChildrenDue) != 0)
            {
                _flags[i] &= ~ObjAnim.ChildrenDue;
                PlaceChildren(i);
            }
        }
        bool skinOwed = (f & (ObjAnim.Moved | ObjAnim.SkinDue)) != 0;
        if (!skinOwed && !stitchDue) return;
        _flags[i] &= ~ObjAnim.SkinDue;
        // Before the palettes, because a stitch replaces the skin a palette is solved against. Rest-pose
        // work, so it is owed once per tree change and never per frame.
        bool stitched = stitchDue && StitchIfDue(obj);
        if (!skinOwed && !stitched) return;
        // Last, because a palette is composed world matrices read back: the pose, then the compose, then the
        // skin. The engine reached the same order by accident -- it solved inside the draw.
        SkinObject(obj);
        SkinPieces(obj, 0);
    }

    /// <summary>Steps whose tail re-skinned from matrices that were already current -- the compose
    /// <see cref="ObjAnim.SkinDue"/> replaced. On the period line because a drop to zero would mean the
    /// separation stopped working and the double compose is back.</summary>
    private static int _skinOnly;

    /// <summary>Note that this object's placement or pose changed, for the change-driven compose and for
    /// seam-feed's record rewrite.</summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    private static void Moved(int i)
    {
        _flags[i] |= ObjAnim.Moved;
        SceneDb.Objects.Mark(i, Dirty.Xform);
        if (NeedsActive(i)) ActiveAdd(i);
    }

    /// <summary>A part's pose was written from outside the runtime (<c>Gob::SetPartPosition</c> and kin): the
    /// next getter recomposes even inside a pass that already composed the object -- staleness reads only the
    /// object's own placement, so <c>CGuiEditScroll::SetHeightByAnchor</c> @0x693a10, which moves "text1"
    /// and reads it back in one breath, got the old corner and a box of the old height.</summary>
    public static void PoseWritten(DbId obj)
    {
        if (SceneDb.Objects.Valid(obj)) Moved(obj.Index);
    }

    // ================= state setters (the API's bodies) =================

    private static void OnCreate(DbId obj)
    {
        if (!SceneDb.Objects.Valid(obj)) return;
        int i = obj.Index;
        // EVERY per-object column, because this index may be a recycled one: a leftover LOD level makes the
        // feed refuse every part of the new object (an INVISIBLE object with no error anywhere), and a
        // leftover compose stamp or placement makes its first matrix a stale one.
        _flags[i] = ObjAnim.Animating | ObjAnim.Seated;
        _addIn[i] = null;
        _speed[i] = 1f; _speedTo[i] = 1f; _speedRate[i] = 0f;
        _visScale[i] = 1f; _visScaleTo[i] = 1f; _visScaleRate[i] = 0f;
        _vt[i] = false; _vtLerp[i] = false;
        ClearQueue(i);
        _animAt[i] = 0;
        _composeAt[i] = 0;
        _partPoseComposed[i] = 0;
        cxrs_dirty_cursor_set_part_clock(_dirtyCursor, i, -1);
        ClearBehavior(i);
        _behaveRan[i] = false;
        _dispSaid[i] = 0;
        _hasKids[i] = false;
        _attachParent[i] = default;
        ForgetKids(i);
        LodForget(i);
        _lodNear[i] = 0f; _lodFar[i] = 0f;
        _fromPos[i] = new Vector3(float.NaN);
        _fromRot[i] = default;
        _fromScale[i] = float.NaN;
        LookAtClear(i);
        ScanTree(i);
        Moved(i);
    }

    private static void OnRetire(DbId obj)
    {
        if (obj.IsNull) return;
        int i = obj.Index;
        // FIRST, while the record and the facade are both still readable: the death edge. Gob::~Gob raises
        // "Dying" before it tears anything down, and an object attached to this one may have to go with it.
        ObjectDying(obj);
        if (!SceneDb.Objects.Valid(obj)) return;
        ClearQueue(i);
        LookAtClear(i);
        int first = SceneDb.ObjPartFirst[i], n = SceneDb.ObjPartCount[i];
        for (int k = 0; k < n; k++) Unskin(first + k);
        DanglyForget(obj);
        StitchForget(obj);
        // A grafted piece is going, and its neighbour's boundary ring is unified with vertices that will not
        // exist: the composition it leaves behind is owed a new stitch.
        StitchDue(SceneDb.ObjAttachTo[i]);
        LodForget(i);
        // The engine's own order: ~CAurBehaviorAttach calls Gob::RemoveAttachment @0x43f8f0, so a dying object
        // is off its parent's carry list before the slot can be re-tenanted.
        ForgetKids(i);
        ClearBehavior(i);
        _flags[i] = ObjAnim.None;
        _addIn[i] = null;
        _partPoseComposed[i] = 0;
        ActiveRemove(i);
    }

    /// <summary>Clear a destroyed text object's animation/compose state without raising <see cref="ObjectDying"/>
    /// after its shell facade was detached.</summary>
    internal static void TextObjectDestroyed(DbId obj)
    {
        if (!SceneDb.Objects.Valid(obj)) return;
        int i = obj.Index;
        ForgetKids(i);
        ClearBehavior(i);
        _flags[i] = ObjAnim.None;
        _composeAt[i] = 0;
        _partPoseComposed[i] = 0;
        _attachParent[i] = default;
        _hasKids[i] = false;
        ActiveRemove(i);
    }

    private static void OnTreeChanged(DbId obj)
    {
        if (!SceneDb.Objects.Valid(obj)) return;
        int i = obj.Index;
        // The part range is re-tenanted, so everything keyed on a PART index has to go with it: a dynamic
        // vertex buffer sized for the old mesh, its arena range and recipe, and the bone slots. A re-equip
        // (a robe for a cloak) is exactly this, and keeping the old buffer is a heap overflow the next time
        // the dangly solve writes its vertex count.
        int first = SceneDb.ObjPartFirst[i], n = SceneDb.ObjPartCount[i];
        for (int k = 0; k < n; k++) Unskin(first + k);
        DanglyForget(obj);
        // ...and the part boundaries this composition had healed are a composition that no longer exists:
        // the stitched geometry goes back and the whole creature is owed a new one.
        StitchForget(obj);
        StitchDue(obj);
        // The look-at holds PART indices on both ends; the engine drops its whole LookAtAnimation when the
        // tree goes, and so must this.
        LookAtClear(i);
        // Every bone table resolved against this range holds PART indices into it, and those are about to
        // name other nodes -- a grafted piece's table included, which this edge does not reach.
        TreeBumped(obj);
        // The per-(model, animation) bindings are the model cache's and are keyed on the model, so a tree
        // built from the same model re-uses them and one from another model gets its own.
        ScanTree(i);
        // Every object RIDING this one holds an absolute index into the range that just changed. Re-resolve
        // each by the node name it was attached to, across the whole composition as its first attach did, or
        // a rider silently stops being placed and keeps the world matrix it last had.
        Reanchor(obj);
        AnchorBumpParts(first, n);
        AnchorForget(i);
        Moved(i);
        SceneDb.Objects.Mark(i, Dirty.Tree);
    }

    /// <inheritdoc cref="OnTreeChanged"/>
    private static void Reanchor(DbId parent)
    {
        int high = SceneDb.Objects.High;
        for (int c = 1; c < high; c++)
        {
            if (!SceneDb.Objects.LiveAt(c)) continue;
            if (SceneDb.ObjAttachTo[c].Value != parent.Value) continue;
            string? name = SceneDb.ObjAttachNode[c];
            if (name == null) continue;   // attached to the root, or to a part whose node had no name
            int now = CX.Alloy.Seam.ObjectSlots.PartByName(parent, name);
            if (now == SceneDb.ObjAttachPart[c]) continue;
            SceneDb.ObjAttachPart[c] = now;
            AnchorForget(c);
            _reanchored++;
            SceneDb.Objects.Mark(c, Dirty.Xform);
        }
    }

    private static int _reanchored;

    private static bool Flag(DbId obj, ObjAnim f)
        => SceneDb.Objects.Valid(obj) && (_flags[obj.Index] & f) != 0;

    private static void SetFlag(DbId obj, ObjAnim f, bool on)
    {
        if (!SceneDb.Objects.Valid(obj)) return;
        if (on) _flags[obj.Index] |= f; else _flags[obj.Index] &= ~f;
    }

    private static void SetSync(DbId obj, bool on) => SetFlag(obj, ObjAnim.Sync, on);

    private static void SetVisScale(DbId obj, float scale, float over)
    {
        if (!SceneDb.Objects.Valid(obj)) return;
        int i = obj.Index;
        RustP18AnimVisScaleOut v = RustHost.P18DbAnimVisScaleSetup(_visScale[i], scale, over);
        _visScale[i] = v.Value;
        _visScaleTo[i] = v.Target;
        _visScaleRate[i] = v.Rate;
        if (v.Immediate == 0) ActiveAdd(i);
        else { _anchor.VisScaleSeq++; Moved(i); }
    }

    /// <summary>The scene's animate gate is seam-scene's own column (<see cref="SceneDb.SceneAnimOn"/>, set
    /// true at creation as <c>Scene::Scene</c> leaves it); these two are the <c>CAurScene</c> slots' bodies
    /// over it, so there is one gate and not two that can disagree.</summary>
    private static void SetSceneGate(DbId scene, bool on)
    {
        if (!SceneDb.Scenes.Valid(scene)) return;
        SceneDb.SceneAnimOn[scene.Index] = on;
    }

    /// <inheritdoc cref="SetSceneGate"/>
    private static bool SceneGate(DbId scene)
        => SceneDb.Scenes.Valid(scene) && SceneDb.SceneAnimOn[scene.Index];

    /// <summary>The period line: what moved, what was refused, and why. In a still scene the compose counts read
    /// 0, which makes the change-driven claim checkable from a running session.</summary>
    public static string Period(int frames)
    {
        if (!Renderer.On) return "";
        var (cObj, cParts) = TakeComposeCounts();
        string s = $"[dbanim] {frames} frame(s): clock {_periodDt:F2}s over {_periodCalls} animate(s), "
                 + $"{_objects} object step(s), {_skipped} double-step(s) refused, "
                 + $"{_runs} run(s), {_posed} part pose(s) over {_controllers} controller(s), "
                 + $"{_crossfades} crossfade step(s), {_dropped} run(s) dropped, {_lookAts} look-at step(s), "
                 + $"{_morphs} animmesh morph(s), {_bezier} bezier sample(s), {_idle} idle record(s) skipped, "
                 + $"{_skinOnly} skin-only tail(s) (compose already current), "
                 + $"{_foldSkipped} redundant hit fold(s) skipped"
                 + $" | compose {cObj} object(s)/{cParts} part(s)"
                 + $" | events: {EventPeriod()} | behaviours: {BehaviorPeriod()} | skin: {SkinPeriod()}"
                 + $" | {LodPeriod()}, {_litWrites} light track write(s)"
                 + (_litUncarried != 0 ? $" ({_litUncarried} with no column)" : "")
                 + $" | {DanglyPeriod(frames)}"
                 + $" | {RatePeriod(frames)}"
                 + $" | {_gusts} moved-object gust(s)";
        if (_unbound != 0) s += $", {_unbound} UNBOUND animation node(s) -- no part of that name";
        if (_queueFull != 0) s += $", {_queueFull} queue overflow(s) -- oldest run dropped";
        if (_noBlock != 0) s += $", {_noBlock} REFUSED play(s) -- no run block left";
        if (_traced != 0) s += $", {_traced} trace-flagged run(s) (no DB trace channel)";
        if (_uvMorphs != 0) s += $", {_uvMorphs} uv morph(s)";
        if (_offChannel != 0) s += $", {_offChannel} light/emitter track(s) sampled by NOBODY (set DbAnim.ChannelSink)";
        if (_dynFull != 0) s += $", {_dynFull} part(s) past the dynamic-buffer ceiling (drawing rest geometry)";
        if (_lookAtNoHead != 0) s += $", {_lookAtNoHead} look-at(s) with no head part";
        if (_reanchored != 0) s += $", {_reanchored} rider(s) re-anchored after a tree change";
        int pieces = TakeComposedPieces();
        if (pieces != 0) s += $", {pieces} appended piece(s) posed with the object they are grafted onto";
        s += CensusPeriod();
        _gusts = 0;
        _objects = _skipped = _runs = _crossfades = _dropped = _lookAts = _posed = _controllers = 0;
        _unbound = _queueFull = _noBlock = _bezier = _morphs = _traced = 0;
        _uvMorphs = _offChannel = _dynFull = _lookAtNoHead = _idle = _foldSkipped = _reanchored = _skinOnly = 0;
        _periodDt = 0f; _periodCalls = 0;
        // The said-once flags go with them: a session that fixed the cause should be able to say so again.
        _events = new();
        _solved = _dispatched = _unresolvedPart = _noSync = _noDestroy = 0;
        _skinned = _skinNoBind = _skinNoSlot = _litWrites = _litUncarried = 0;
        return s;
    }
}
