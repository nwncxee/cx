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
    /// <summary>The intermediate pose-layer compose ran without what the object carries, so <c>FinishTail</c>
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
    /// <summary>Run blocks there is room for at first, and at most: a block each for those that ANIMATE at one instant, in memory that doubles on demand.</summary>
    private const int InitialBlocks = 512, MaxBlocks = SceneDb.MaxObjects;
    /// <summary>The runs of a block, and how many one object may stack. The engine's queue is unbounded; two is the common depth (a pose and
    /// the one fading out of it), and from the ninth on an object has the room of eight blocks. Where even that is full the oldest ADD-IN makes
    /// room, or the oldest of all when there is none, as if it had ended; it is counted and said once -- never a quiet hole.</summary>
    private const int BlockRuns = 8, MaxRuns = 64;
    /// <summary>The attach chain's runaway guard, and the depth the dependency walk descends.</summary>
    private const int MaxAttach = 8, MaxDepth = 64;
    /// <summary>The engine's <c>sprintf</c> buffer for a lifecycle event name.</summary>
    private const int NameMax = 0x40;   // not-an-offset: the engine's sprintf buffer size

    // what the step keeps of an object is in DbAnim.Steps.cs, and what the transform step does in DbXform.Native.cs

    /// <summary>The add-in animation source searched ahead of the object's own model (<c>Gob+0x80</c>).</summary>
    private static readonly ModelDef?[] _addIn = new ModelDef?[SceneDb.MaxObjects];
    private static ExtenderLog? _log;

    /// <summary>Per-scene animation pass serials (<c>Scene+0x1b8</c>) and active game-side behavior dispatch
    /// depth so cross-scene dependencies and dispatched <c>CAurBehavior</c> controls respect the target's own
    /// scene pass instead of double-stepping it.</summary>
    private sealed class AnimSerialState
    {
        public static Col<int> SceneFrame => new(_steps.Passes, SceneDb.MaxScenes);
        public int BehaviorDepth;
    }

    private static readonly AnimSerialState _serial = new();

    /// <summary>Clear a destroyed scene's animation pass serial.</summary>
    internal static void SceneDestroyed(DbId scene)
    {
        if ((uint)scene.Index < (uint)AnimSerialState.SceneFrame.Length) AnimSerialState.SceneFrame[scene.Index] = 0;
    }
    /// <summary>The dirty count the hit test was last folded at: the fold is per FRAME, and Animate is per
    /// scene. A shrink means the consumer took the list, so the next fold is due.</summary>
    private static long _foldedAt = -1;
    private static int _foldSkipped;

    /// <summary>Per-period counters. Each refusal is a hole in a pose, so each has its own count rather than a
    /// shared "errors".</summary>
    private static int _morphs;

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

    private sealed class SettleFoldState
    {
        public long Clock = -1, Composes = -1;
    }

    private static readonly SettleFoldState _foldStamp = new();

    /// <summary>The named-bone layer's per-object tree generation, bumped when the object's part range rebuilds.</summary>
    internal static int TreeGenOf(DbId obj) => SceneDb.Objects.Valid(obj) ? _skinView->Trees[obj.Index] : -1;

    /// <summary>Advance every animated object of <paramref name="scene"/> by <paramref name="dt"/> seconds
    /// (the CAurScene <c>Animate</c> slot), then compose the world matrices of what moved.</summary>
    public static void Animate(DbId scene, float dt)
    {
        if (!SceneDb.Scenes.Valid(scene)) return;
        long t0 = FrameZones.Now, hit0 = FrameZones.Ticks(FrameZones.Zone.HitFoldAi);
        bool world = SceneDb.SceneIsWorld[scene.Index];
        _danglyDt = dt;
        _periodDt += dt; _periodCalls++;
        Walk(scene, world, dt);
        DanglyDrain();
        // After the world matrices and before anything consumes the dirty list: the hit test's bounds and its
        // index are folded from the same change set (CONTRACTS, the hit stream). Non-world GUI panel scenes
        // defer their dirty-object fold to Settle() (or on-demand HitFeed.Sync() on hit checks) so 1 moving UI
        // element does not re-walk the world's dirty entries 7x per frame.
        if (world)
        {
            DbTable objs = SceneDb.Objects;
            long dirtyNow = objs.DirtyMark, clockNow = objs.MarkClock, composes = TotalComposes;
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
        int depth = _steps.Head->Depth;
        _skinView->Quiet = StagePool.Quiet;
        Heard(cxrs_steps_settle(_stepper, GuiScaleNow()), depth);
        DbTable objs = SceneDb.Objects;
        long objMark = objs.DirtyMark, objClock = objs.MarkClock, composes = TotalComposes;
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
        // OTHER object a second step this frame. The game asked for this step, possibly from inside the walk, so
        // neither the gate nor the rate has a say in it.
        _dangly.WindFrame = -1;
        int depth = _steps.Head->Depth;
        SayMoment();
        Heard(cxrs_steps_alone(_stepper, obj, dt, GuiScaleNow()), depth);
        FrameZones.Add(FrameZones.Zone.Anim, t0);
    }

    // ================= one object =================

    /// <summary>One object's whole animate step, in the engine's order (<c>Gob::Animate</c> @0x49d8c0): the
    /// frame-serial guard, the behaviour solve, the gates, the queue advance (pose then events per run), the
    /// look-at, the part walk and the compose. <paramref name="depth"/> bounds the dependency recursion the base
    /// behaviour solve makes. False = the object died under something this step ran.</summary>
    private static bool StepObject(DbId obj, float dt, int depth)
    {
        int jobs = _steps.Head->Depth;
        SayMoment();
        return Heard(cxrs_steps_step(_stepper, obj, dt, depth), jobs) != 0;
    }

    /// <summary><c>Gob::Animate</c>'s point-source gust @0x59dc66: a wind-enabled object that MOVED since its last
    /// step registers one source at its new position -- radius 1.0, life the distance moved, strength the object's
    /// own <c>Gob+0x1a0</c>. This term is the whole of the felt wind.</summary>
    private static void Gust(int i, Vector3 was, Vector3 now)
    {
        if (!CX.Alloy.AlloyWind.Owned) return;
        CX.Alloy.AlloyWind.AddGust(now, GustRadius, (now - was).Length(), SceneDb.ObjSeamWind[i]);
        _gusts++;
    }

    /// <summary>A root creature that moved since its last step parts the ground mist and the air's dust, wind-enabled or not.
    /// Attached creature pieces (heads, helmets, cloaks, robes, VFXes) are left out so they never emit extra wakes at head height.</summary>
    private static void Wakes(Vector3 was, Vector3 now)
    {
        CX.Alloy.GroundMist.Part(was, now);
        CX.Alloy.WorldImpulses.WalkerWake(was, now);
        CX.Alloy.AirScene.OnPart(was, now);
    }

    /// <summary>The radius <c>Gob::Animate</c>'s gust call site passes.</summary>
    private const float GustRadius = 1f;

    private static long _gusts;

    /// <summary>Re-derive what the step goes by of the tree: whether it holds a dangly part, a skinned one or a light, and the models it
    /// shows from afar. Called wherever the part range changes -- creation, a tree swap -- and nowhere else.</summary>
    private static void ScanTree(int i)
    {
        bool dangly = false, skin = false;
        StepLight light = StepLight.None;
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
            if (nd.Kind == NodeKind.Light) light |= nd.LitKeyed ? StepLight.Has | StepLight.Moves : StepLight.Has;
            if (nd.Skin != null) skin = true;
        }
        ref StepRow r = ref _stepRows[i];
        (r.Far1, r.Far2) = (SceneDb.ObjSeamLodModel1[i]?.EmitterRow ?? 0, SceneDb.ObjSeamLodModel2[i]?.EmitterRow ?? 0);
        // The new tree owes a stitch and a palette, and the step tail is the only thing that pays them: a
        // reduced-rate object must not wear the old tree's skin for three more frames.
        cxrs_steps_scanned(_stepper, i, dangly ? (byte)1 : (byte)0, skin ? (byte)1 : (byte)0, light);
    }

    /// <summary>Note that this object's placement or pose changed, for the change-driven compose and for
    /// seam-feed's record rewrite.</summary>
    private static void Moved(int i) => cxrs_steps_moved(_stepper, i);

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
        cxrs_xforms_seat(_xforms, i);
        _flags[i] = ObjAnim.Animating | ObjAnim.Seated;
        _addIn[i] = null;
        cxrs_steps_seat(_stepper, i);
        ClearBehavior(i);
        _dispSaid[i] = 0;
        _attachParent[i] = default;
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
        cxrs_steps_stop(_stepper, i);
        LookAtClear(i);
        int first = SceneDb.ObjPartFirst[i], n = SceneDb.ObjPartCount[i];
        for (int k = 0; k < n; k++) Unskin(first + k);
        DanglyForget(obj);
        StitchForget(obj);
        // A grafted piece is going, and its neighbour's boundary ring is unified with vertices that will not
        // exist: the composition it leaves behind is owed a new stitch.
        StitchDue(SceneDb.ObjAttachTo[i]);
        // The engine's own order: ~CAurBehaviorAttach calls Gob::RemoveAttachment @0x43f8f0, so a dying object
        // is off its parent's carry list before the slot can be re-tenanted.
        cxrs_xforms_let_go(_xforms, i);
        ClearBehavior(i);
        _flags[i] = ObjAnim.None;
        _addIn[i] = null;
        _rows[i].PartsAt = 0;
        // Last, for two that are attached to each other are each other's to stitch. Whoever has the row next need not say that it is new: a
        // camera and a tile's stand-in do not, and would be taken for cloth.
        cxrs_steps_seat(_stepper, i);
        ActiveRemove(i);
    }

    /// <summary>Clear a destroyed text object's animation/compose state without raising <see cref="ObjectDying"/>
    /// after its shell facade was detached.</summary>
    internal static void TextObjectDestroyed(DbId obj)
    {
        if (!SceneDb.Objects.Valid(obj)) return;
        int i = obj.Index;
        cxrs_xforms_let_go(_xforms, i);
        cxrs_steps_seat(_stepper, i);
        ClearBehavior(i);
        ref XformRow r = ref _rows[i];
        (r.Flags, r.ComposedAt, r.PartsAt, r.Carried) = (ObjAnim.None, 0, 0, 0);
        _attachParent[i] = default;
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
        cxrs_xforms_new_tree(_xforms, i, first, n);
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
            // (its own nodes and those of what hangs on it were not there when it was first attached)
            int now = CX.Alloy.Seam.ObjectSlots.PartByName(parent, name, SceneDb.Objects.IdAt(c));
            if (now == SceneDb.ObjAttachPart[c]) continue;
            SceneDb.ObjAttachPart[c] = now;
            _rows[c].SnapTo = 0;
            _reanchored++;
            SceneDb.Objects.Mark(c, Dirty.Xform);
        }
    }

    /// <summary>Whether <paramref name="piece"/> of what <paramref name="on"/> wears is <paramref name="who"/>, or is put on a part of that, by however
    /// many others.</summary>
    internal static bool HangsOn(DbId piece, DbId who, DbId on) => cxrs_xforms_hangs_on(_xforms, piece.Value, who.Index, on.Value) != 0;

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
        else { _head->Scales++; Moved(i); }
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
        if (_queueFull != 0) s += $", {_queueFull} queue overflow(s) -- an animation ended early to make room for a newer one";
        if (_noBlock != 0) s += $", {_noBlock} REFUSED play(s) -- no run block left";
        if (_traced != 0) s += $", {_traced} trace-flagged run(s) (no DB trace channel)";
        if (_uvMorphs != 0) s += $", {_uvMorphs} uv morph(s)";
        if (_offChannel != 0) s += $", {_offChannel} light/emitter track(s) sampled by NOBODY (set DbAnim.ChannelSink)";
        if (_dynFull != 0) s += $", {_dynFull} part(s) past the dynamic-buffer ceiling (drawing rest geometry)";
        if (_lookAtNoHead != 0) s += $", {_lookAtNoHead} look-at(s) with no head part";
        if (_reanchored != 0) s += $", {_reanchored} rider(s) re-anchored after a tree change";
        if (_graftPosed != 0) s += $", {_graftPosed} appended piece(s) posed with the object they are grafted onto";
        PoseHeld held = PosesHeld;
        s += $" | {held.Anims} animation(s) held for {held.Fits} model(s) in {held.Bytes >> 10} KB, {held.Stated} stated and {held.Gone} let go since the start";
        s += CensusPeriod();
        _gusts = 0;
        _objects = _skipped = _runs = _crossfades = _dropped = _lookAts = _posed = _controllers = _graftPosed = 0;
        _unbound = _queueFull = _noBlock = _bezier = _morphs = _traced = 0;
        (_fullSaid.Queue, _fullSaid.Blocks) = (false, false);
        _uvMorphs = _offChannel = _dynFull = _lookAtNoHead = _idle = _foldSkipped = _reanchored = _skinOnly = 0;
        _periodDt = 0f; _periodCalls = 0;
        // The said-once flags go with them: a session that fixed the cause should be able to say so again.
        _events = new();
        _solved = _dispatched = _unresolvedPart = _noSync = _noDestroy = 0;
        _skinned = _skinNoBind = _skinNoSlot = _litWrites = _litUncarried = 0;
        return s;
    }
}
