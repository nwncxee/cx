using System;
using System.Collections.Generic;
using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Alloy.Mdl;
using CX.Framework;
using CX.Services.Anim;

namespace CX.Alloy.Db;

/// <summary>What an animated object does in a frame, whose half in Rust is <c>cx_core::alloy::db::steps</c>: what it keeps of each object and of what
/// runs on it, the calls, and what is done here in the middle of one. A call comes back whenever the game is to hear of something or only C# has the
/// answer, and goes on after it; meanwhile any of them may be made again.</summary>
public static unsafe partial class DbAnim
{
    /// <summary>What the step reads of an object before anything else, in one cache line.</summary>
    [StructLayout(LayoutKind.Sequential)]
    private struct StepRow
    {
        public byte RunN;
        /// <summary>Its tree holds a dangly part, a skinned one, a light.</summary>
        public bool Dangly, Skin;
        public StepLight Light;
        public byte Band;
        /// <summary>Its boundaries are owed a stitch.</summary>
        public bool Stitch;
        public StepLooks Look;
        public bool Behaves;
        /// <summary>Its place among those who are stepped and its block of runs, one more than it is; 0 for none.</summary>
        public uint ActiveAt, BlockAt;
        /// <summary>The walk it was last stepped in, so that a second visit in one frame is the engine's own double-step refusal.</summary>
        public int AnimAt;
        /// <summary>The animation-speed multiplier and its linear ramp (the engine's <c>Gob+0x400</c> lerp), and where the visual scale goes.</summary>
        public float Speed, SpeedTo, SpeedRate, VisTo, VisRate;
        public int Due, Overdue;
        public float Held;
        /// <summary>The rows of the models it shows from afar.</summary>
        public uint Far1, Far2;
        public bool Queued;
        public byte Pad0;
        /// <summary>Which of the cloaks that swing by themselves it is; Rust's own.</summary>
        public ushort Cloak;
    }

    [Flags]
    private enum StepLight : byte
    {
        None = 0, Has = 1,
        /// <summary>Its model says that one of them changes.</summary>
        Moves = 1 << 1,
    }

    [Flags]
    private enum StepLooks : byte { None = 0, Active = 1, Ending = 1 << 1 }

    [StructLayout(LayoutKind.Sequential)]
    private struct StepAsk
    {
        public uint Id;
        public int Clip, Which;
        public float Dt;
        public int Yes;
        public float Yaw, Pitch;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct StepTold
    {
        public Told What;
        public int Obj;
        public uint On;
        public float Value;
        public Vector3 Was, Now;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct StepHead
    {
        public StepTold* Told;
        public StepRun* Runs;
        public int ToldN, RunsN, Out, Depth, Frame;
        /// <summary>The moment, which is said before each call and each answer.</summary>
        public bool Settling;
        public StepLayer Layer;
        public bool Curved, Eased, Driven, Cloaks;
        public byte Pad0, Pad1;
        public StepAsk Ask;
        public int Objects, Skipped, Idle, RunsDone, Crossfades, Dropped, LookAts, QueueFull, NoBlock, Traced, SkinOnly, WorldWalks, PanelWalks, WorldSteps, WorldHeld, ClipsN, CloaksSwung;
        /// <summary>The area's wind in metres a second and the time its gusts go by, for the cloaks of the world.</summary>
        public Vector3 Air;
        public float AirClock;
    }

    /// <summary>Whether somebody corrects poses: nobody, somebody who has nothing to correct, somebody who is asked.</summary>
    private enum StepLayer : byte { None, Rests, Asks }

    /// <summary>An animation that runs on an object: the engine's <c>AnimRun</c>.</summary>
    [StructLayout(LayoutKind.Sequential)]
    private struct StepRun
    {
        public int Clip, Flags;
        public float Rate, Prev, Time, Blend, Fade, PosScale;
        public byte Done, Pad0, Pad1, Pad2;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct StepLook
    {
        public DbId Target, At, Head;
        public float YawLimit, PitchLimit, MaxDist;
        /// <summary>Where the eased head is: the generated track's first key, carried between steps.</summary>
        public Quaternion Rot;
        /// <summary>The look's share over the animation's head pose while it fades out after the end.</summary>
        public float Weight;
        /// <summary>An aim handed in for the next step (<see cref="LookAtAim"/>), in degrees.</summary>
        public int Aimed;
        public float AimYaw, AimPitch;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct StepRate
    {
        public Vector3 Eye, Origin;
        public bool On, WorldActive;
        public byte Pad0, Pad1;
        public int Pass, WorldPass, OverdueFlushes, Player;
        public uint LastScene;
        public int Seen, LastSeen, Ranked;
        public float CrowdScale, Rank1, Rank2, Rank4, Dist;
        public int Mid, Far, VeryFar, Deferred, Rigid, Walls, NoCamera;
        public fixed float Ranks[256];
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct StepInput
    {
        public DbId Scene;
        public float Dt, Dist;
        public Vector3 Eye;
        public bool EyeKnown, LooksKnown, Levels;
        public byte Pad0;
        public int Player;
        public float Interface, LevelReach, LevelBand;
        public XformLooks Looks;
        public int LitN;
        public Vector3* LitPos;
        public float* LitReach;
        public Vector3 LitFocus;
        public float LitFar;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct StepPlay
    {
        public float Speed, Fade;
        public int Flags, Reuse, Clip;
        public float Scale;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct StepView
    {
        public StepHead* Head;
        public StepRow* Rows;
        public StepLook* Looks;
        public StepRate* Rate;
        public int* Passes;
    }

    /// <summary>What a call comes back for. From <see cref="Pose"/> and <see cref="Xform"/> on it is a <see cref="PoseAsk"/> and an <see cref="Asked"/>.</summary>
    private enum StepAsks { Nothing, Event, Behaviour, Before, After, Cloth, Aim, Sewn, Lines, Told, Bones, Pose = 16, Xform = 32 }

    /// <summary>Which share of a step <see cref="cxrs_steps_part"/> does.</summary>
    private enum StepPart { Advance, Look, Finish, Pose, Marks }

    /// <summary><see cref="StepAsk.Which"/> of an event from which on it is one of the animation's own.</summary>
    private const int EventKey = 3;

    [DllImport("cxrs")] private static extern IntPtr cxrs_steps_new(IntPtr xforms, IntPtr poser, IntPtr skins, IntPtr poses, StepView* view, int* layout, int n);
    [DllImport("cxrs")] private static extern StepAsks cxrs_steps_animate(IntPtr t, StepInput* by);
    [DllImport("cxrs")] private static extern StepAsks cxrs_steps_answered(IntPtr t);
    [DllImport("cxrs")] private static extern void cxrs_steps_drop_to(IntPtr t, int depth);
    [DllImport("cxrs")] private static extern StepAsks cxrs_steps_step(IntPtr t, DbId id, float dt, int depth);
    [DllImport("cxrs")] private static extern StepAsks cxrs_steps_part(IntPtr t, DbId id, float dt, StepPart which);
    [DllImport("cxrs")] private static extern StepAsks cxrs_steps_alone(IntPtr t, DbId id, float dt, float gui);
    [DllImport("cxrs")] private static extern StepAsks cxrs_steps_play(IntPtr t, DbId id, StepPlay* of);
    [DllImport("cxrs")] private static extern StepAsks cxrs_steps_compose(IntPtr t, int i, ComposeCause why, How way);
    [DllImport("cxrs")] private static extern StepAsks cxrs_steps_pending(IntPtr t, float gui, uint then);
    [DllImport("cxrs")] private static extern StepAsks cxrs_steps_settle(IntPtr t, float gui);
    [DllImport("cxrs")] private static extern int cxrs_steps_clip(IntPtr t, int row, float length, float trans, float* times, int n);
    [DllImport("cxrs")] private static extern void cxrs_steps_stop(IntPtr t, int i);
    [DllImport("cxrs")] private static extern void cxrs_steps_rebind(IntPtr t, int i, int k, int clip, float scale);
    [DllImport("cxrs")] private static extern void cxrs_steps_audit(IntPtr t);
    [DllImport("cxrs")] private static extern int cxrs_steps_audited(IntPtr t, int k, byte** name, int* len);
    [DllImport("cxrs"), SuppressGCTransition] private static extern byte cxrs_steps_is_settled(IntPtr t, int i);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_steps_moved(IntPtr t, int i);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_steps_active(IntPtr t, int i, byte on);
    [DllImport("cxrs"), SuppressGCTransition] private static extern int cxrs_steps_active_at(IntPtr t, int k);
    [DllImport("cxrs"), SuppressGCTransition] private static extern int cxrs_steps_skins_owed(IntPtr t);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_steps_look_again(IntPtr t);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_steps_seat(IntPtr t, int i);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_steps_scanned(IntPtr t, int i, byte dangly, byte skin, StepLight light);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_steps_pass(IntPtr t, int scene);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_steps_look_clear(IntPtr t, int i);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_steps_look_begin(IntPtr t, int i, DbId target, DbId head, DbId at, float yaw, float pitch, float dist);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_steps_look_end(IntPtr t, int i);

    private static IntPtr OpenSteps(IntPtr xforms, IntPtr poser, IntPtr skins, IntPtr poses, out StepView view)
    {
        StepRow r; StepAsk a; StepTold t; StepHead h; StepRun n; StepLook l; StepRate e; StepInput i; StepPlay p; StepView v;
        ReadOnlySpan<int> layout =
        [
            sizeof(StepRow), Lies(&r, &r.RunN), Lies(&r, &r.Dangly), Lies(&r, &r.Skin), Lies(&r, &r.Light), Lies(&r, &r.Band), Lies(&r, &r.Stitch), Lies(&r, &r.Look), Lies(&r, &r.Behaves),
            Lies(&r, &r.ActiveAt), Lies(&r, &r.BlockAt), Lies(&r, &r.AnimAt), Lies(&r, &r.Speed), Lies(&r, &r.SpeedTo), Lies(&r, &r.SpeedRate), Lies(&r, &r.VisTo), Lies(&r, &r.VisRate),
            Lies(&r, &r.Due), Lies(&r, &r.Overdue), Lies(&r, &r.Held), Lies(&r, &r.Far1), Lies(&r, &r.Queued), Lies(&r, &r.Pad0), Lies(&r, &r.Cloak),
            sizeof(StepAsk), Lies(&a, &a.Id), Lies(&a, &a.Clip), Lies(&a, &a.Which), Lies(&a, &a.Dt), Lies(&a, &a.Yes), Lies(&a, &a.Yaw), Lies(&a, &a.Pitch),
            sizeof(StepTold), Lies(&t, &t.What), Lies(&t, &t.Obj), Lies(&t, &t.On), Lies(&t, &t.Value), Lies(&t, &t.Was), Lies(&t, &t.Now),
            sizeof(StepHead), Lies(&h, &h.Told), Lies(&h, &h.Runs), Lies(&h, &h.ToldN), Lies(&h, &h.RunsN), Lies(&h, &h.Out), Lies(&h, &h.Depth), Lies(&h, &h.Frame), Lies(&h, &h.Settling),
            Lies(&h, &h.Layer), Lies(&h, &h.Curved), Lies(&h, &h.Eased), Lies(&h, &h.Driven), Lies(&h, &h.Cloaks), Lies(&h, &h.Pad0), Lies(&h, &h.Ask), Lies(&h, &h.Objects), Lies(&h, &h.Skipped), Lies(&h,
            &h.Idle), Lies(&h, &h.RunsDone), Lies(&h, &h.Crossfades), Lies(&h, &h.Dropped), Lies(&h, &h.LookAts), Lies(&h, &h.QueueFull), Lies(&h, &h.NoBlock), Lies(&h, &h.Traced), Lies(&h,
            &h.SkinOnly), Lies(&h, &h.WorldWalks), Lies(&h, &h.PanelWalks), Lies(&h, &h.WorldSteps), Lies(&h, &h.WorldHeld), Lies(&h, &h.ClipsN), Lies(&h,
            &h.CloaksSwung), Lies(&h, &h.Air), Lies(&h, &h.AirClock),
            sizeof(StepRun), Lies(&n, &n.Clip), Lies(&n, &n.Flags), Lies(&n, &n.Rate), Lies(&n, &n.Prev), Lies(&n, &n.Time), Lies(&n, &n.Blend), Lies(&n, &n.Fade), Lies(&n, &n.PosScale),
            Lies(&n, &n.Done), Lies(&n, &n.Pad0),
            sizeof(StepLook), Lies(&l, &l.Target), Lies(&l, &l.At), Lies(&l, &l.Head), Lies(&l, &l.YawLimit), Lies(&l, &l.PitchLimit), Lies(&l, &l.MaxDist), Lies(&l, &l.Rot), Lies(&l,
            &l.Weight), Lies(&l, &l.Aimed), Lies(&l, &l.AimYaw), Lies(&l, &l.AimPitch),
            sizeof(StepRate), Lies(&e, &e.Eye), Lies(&e, &e.Origin), Lies(&e, &e.On), Lies(&e, &e.WorldActive), Lies(&e, &e.Pad0), Lies(&e, &e.Pass), Lies(&e, &e.WorldPass), Lies(&e,
            &e.OverdueFlushes), Lies(&e, &e.Player), Lies(&e, &e.LastScene), Lies(&e, &e.Seen), Lies(&e, &e.LastSeen), Lies(&e, &e.Ranked), Lies(&e, &e.CrowdScale), Lies(&e, &e.Rank1),
            Lies(&e, &e.Dist), Lies(&e, &e.Mid), Lies(&e, &e.Far), Lies(&e, &e.VeryFar), Lies(&e, &e.Deferred), Lies(&e, &e.Rigid), Lies(&e, &e.Walls), Lies(&e, &e.NoCamera), Lies(&e,
            e.Ranks),
            sizeof(StepInput), Lies(&i, &i.Scene), Lies(&i, &i.Dt), Lies(&i, &i.Dist), Lies(&i, &i.Eye), Lies(&i, &i.EyeKnown), Lies(&i, &i.LooksKnown), Lies(&i, &i.Levels), Lies(&i,
            &i.Pad0), Lies(&i, &i.Player), Lies(&i, &i.Interface), Lies(&i, &i.LevelReach), Lies(&i, &i.LevelBand), Lies(&i, &i.Looks), Lies(&i, &i.LitN), Lies(&i, &i.LitPos), Lies(&i,
            &i.LitReach), Lies(&i, &i.LitFocus), Lies(&i, &i.LitFar),
            sizeof(StepPlay), Lies(&p, &p.Speed), Lies(&p, &p.Fade), Lies(&p, &p.Flags), Lies(&p, &p.Reuse), Lies(&p, &p.Clip), Lies(&p, &p.Scale),
            sizeof(StepView), Lies(&v, &v.Head), Lies(&v, &v.Rows), Lies(&v, &v.Looks), Lies(&v, &v.Rate), Lies(&v, &v.Passes),
        ];
        static int Lies(void* whole, void* field) => StructPlace.At(whole, field);
        IntPtr made;
        fixed (StepView* to = &view) fixed (int* at = layout) made = cxrs_steps_new(xforms, poser, skins, poses, to, at, layout.Length);
        if (made == IntPtr.Zero) throw new InvalidOperationException("the step's structs are not Rust's");
        return made;
    }

    // ---- a call, and what is done in the middle of it ----

    /// <summary>What Rust goes by and only C# knows, as it is now.</summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    private static void SayMoment()
    {
        StepHead* h = _steps.Head;
        h->Settling = LightmapBake.SettlingClose;
        h->Layer = PoseBefore == null ? StepLayer.None : Layer.Rests != null && Layer.Rests() ? StepLayer.Rests : StepLayer.Asks;
        h->Curved = AnimKnobs.Curves.V;
        h->Eased = AnimKnobs.Crossfade.V;
        h->Driven = ChannelSink != null;
        h->Cloaks = Dangly.Cloak.V && Dangly.Enabled.V;
        if (h->Cloaks)
        {
            (h->AirClock, Vector3 mean) = DanglyHoistedWind(windy: true);
            h->Air = mean * Dangly.WindGain.V;
        }
        _skinView->Quiet = StagePool.Quiet;
    }

    /// <summary>Goes through with a call that came back with <paramref name="what"/> and was begun with <paramref name="depth"/> jobs under way. What
    /// it answers in the end.</summary>
    private static int Heard(StepAsks what, int depth)
    {
        StepHead* h = _steps.Head;
        bool done = false;
        try
        {
            while (true)
            {
                int said = h->Out;
                for (int k = 0; k < h->ToldN; k++) Do(in h->Told[k]);
                if (_skinView->ToldN != 0) HearSkins();
                if ((h->QueueFull | h->NoBlock) != 0) SayFull();
                if (what == StepAsks.Nothing) { done = true; return said; }
                Answer(what, h->Ask);
                SayMoment();
                what = cxrs_steps_answered(_stepper);
            }
        }
        finally { if (!done) cxrs_steps_drop_to(_stepper, depth); }
    }

    private static void Answer(StepAsks what, StepAsk a)
    {
        ref StepAsk to = ref _steps.Head->Ask;
        var obj = new DbId(a.Id);
        bool yes = false;
        switch (what)
        {
            case StepAsks.Event: Hears(obj, a.Which, a.Clip); break;
            case StepAsks.Behaviour: yes = BehaviorControl(obj, a.Dt, a.Which); break;
            case StepAsks.Before: yes = PoseBefore != null && PoseBefore(obj, a.Dt); break;
            case StepAsks.After: yes = PoseAfter != null && PoseAfter(obj, a.Dt); break;
            case StepAsks.Cloth: PartWalk(obj); break;
            case StepAsks.Aim:
                yes = Aims(obj.Index, a.Clip, a.Which, out float yaw, out float pitch);
                (to.Yaw, to.Pitch) = (yaw, pitch);
                break;
            case StepAsks.Sewn: PublishSewn(); break;
            case StepAsks.Bones: StateBones(new SkinNeed { Model = a.Id, Part = a.Clip, Obj = a.Which }); break;
            case StepAsks.Lines: if (SceneDb.SceneObjects[obj.Index] is { } members) StepLineModels(members); break;
            case >= StepAsks.Xform: Answer((Asked)(what - StepAsks.Xform), ref _head->Ask); break;
            case >= StepAsks.Pose: AnswerPose((PoseAsk)(what - StepAsks.Pose), _posing->Request.Obj, ClipAt(a.Clip)!, ref _posing->Question); break;
        }
        to.Yes = yes ? 1 : 0;
    }

    /// <summary>What came of a call besides its answer. None of it may step, play or compose anything.</summary>
    private static void Do(in StepTold e)
    {
        int i = e.Obj;
        switch (e.What)
        {
            case Told.Gust: Gust(i, e.Was, e.Now); break;
            case Told.Mist: Wakes(e.Was, e.Now); break;
            // Asked again here: the one before may have been the same object's, and left it without a box to carry (or with one that is no number).
            case Told.Carried: if (HitFeed.Armed && SceneDb.HitObjSphereR[i] > 0f) HitFeed.RefreshCarried(i); break;
            case Told.Lost: ReportLostAnchor(i, new DbId(e.On)); break;
            case Told.Rooted: ReportRooted(i, new DbId(e.On)); break;
            case Told.Ring: ReportDeep(i, "closes a CYCLE"); break;
            case Told.Deep: ReportDeep(i, $"is deeper than {MaxAttachSnap} hops"); break;
            case Told.Vanished: VanishedGraft(i, e.Value); break;
        }
    }

    private sealed class FullState { internal bool Queue, Blocks; }
    private static readonly FullState _fullSaid = new();

    /// <summary>Says once a period that a run was dropped or refused for want of room.</summary>
    [MethodImpl(MethodImplOptions.NoInlining)]
    private static void SayFull()
    {
        if (_noBlock != 0 && !_fullSaid.Blocks)
        {
            _fullSaid.Blocks = true;
            _log?.Always($"DbAnim: all {MaxBlocks} animation run blocks are taken -- this object will not "
                       + "animate. Raise DbAnim.MaxBlocks; counted as REFUSED play(s) on [dbanim].");
        }
        if (_queueFull != 0 && !_fullSaid.Queue)
        {
            _fullSaid.Queue = true;
            _log?.Always($"DbAnim: an object was told to play more than {MaxRuns} animations at once -- the oldest ADD-IN "
                       + "ended early to make room for the newest (without one, the oldest of all). The game heard of its end, and "
                       + "what waited for it began. "
                       + "Counted on [dbanim] as queue overflow(s).");
        }
    }

    /// <summary>What the last whole walk through the objects and parts found that plays and is not stepped, is held by nobody who plays it, or has a
    /// skin that is another's, by kind; the kinds it found none of are left out. Every eighth frame's end looks at a share of them, and 4096 frames at
    /// all of them.</summary>
    internal static string StepsAudited()
    {
        var said = new System.Text.StringBuilder();
        byte* name;
        int len;
        for (int k = 0, found; (found = cxrs_steps_audited(_stepper, k, &name, &len)) >= 0; k++)
            if (found != 0) said.Append(said.Length == 0 ? " " : ", ").Append(System.Text.Encoding.UTF8.GetString(name, len)).Append(' ').Append(found);
        return said.ToString();
    }

    /// <summary>As <see cref="StepsAudited"/>, of all of them as they are now, for a check.</summary>
    internal static string StepsAuditedNow() { cxrs_steps_audit(_stepper); return StepsAudited(); }

    // ---- the animations that run, whom Rust knows by their rows ----

    private sealed class ClipState
    {
        internal AnimDef?[] Of = new AnimDef?[1024];
        internal AnimNames?[] Names = new AnimNames?[1024];
    }
    private static readonly ClipState _clips = new();

    private static AnimDef? ClipAt(int row) => (uint)row < (uint)_clips.Of.Length ? _clips.Of[row] : null;

    /// <summary>The row of <paramref name="anim"/>, stated when it has none. Whoever takes it has it play before another is stated.</summary>
    private static int ClipOf(AnimDef anim)
    {
        int row = anim.ClipRow - 1;
        return row >= 0 && ReferenceEquals(ClipAt(row), anim) ? row : StateClip(anim, -1);
    }

    private static int StateClip(AnimDef anim, int row)
    {
        var times = new float[anim.Events.Length];
        for (int k = 0; k < times.Length; k++) times[k] = anim.Events[k].Time;
        fixed (float* at = times) row = cxrs_steps_clip(_stepper, row, anim.Length, anim.TransTime, at, times.Length);
        if (row < 0) return row;
        if (row >= _clips.Of.Length)
        {
            int room = Math.Max(row + 1, _clips.Of.Length * 2);
            Array.Resize(ref _clips.Of, room);
            Array.Resize(ref _clips.Names, room);
        }
        if (_clips.Names[row] is { } names) names.Of = null;
        _clips.Of[row] = anim;
        anim.ClipRow = row + 1;
        return row;
    }

    // ---- what the rest of the runtime and the checks read and write of it by name ----

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    private static ref StepRun Run(int s)
    {
        StepHead* h = _steps.Head;
        if ((uint)s >= (uint)h->RunsN) LentColumn.Outside(s, h->RunsN);
        return ref h->Runs[s];
    }

    private readonly struct RunAnims { public AnimDef? this[int s] => ClipAt(Run(s).Clip); }
    private readonly struct RunRates { public ref float this[int s] => ref Run(s).Rate; }
    private readonly struct RunPrevs { public ref float this[int s] => ref Run(s).Prev; }
    private readonly struct RunTimes { public ref float this[int s] => ref Run(s).Time; }
    private readonly struct RunBlends { public ref float this[int s] => ref Run(s).Blend; }
    private readonly struct RunFades { public ref float this[int s] => ref Run(s).Fade; }
    private readonly struct RunScales { public ref float this[int s] => ref Run(s).PosScale; }
    private readonly struct RunFlagWords { public ref int this[int s] => ref Run(s).Flags; }
    private readonly struct RunDones { public ref byte this[int s] => ref Run(s).Done; }
    private static readonly RunAnims _rAnim = default;
    private static readonly RunRates _rRate = default;
    private static readonly RunPrevs _rPrev = default;
    private static readonly RunTimes _rTime = default;
    private static readonly RunBlends _rBlend = default;
    private static readonly RunFades _rFade = default;
    private static readonly RunScales _rPosScale = default;
    private static readonly RunFlagWords _rFlags = default;
    private static readonly RunDones _rDone = default;

    private readonly struct RunCounts { public ref readonly byte this[int i] => ref _stepRows[i].RunN; }
    private readonly struct RunBlocks { public int this[int i] => (int)_stepRows[i].BlockAt - 1; }
    private readonly struct Visits { public ref int this[int i] => ref _stepRows[i].AnimAt; }
    private readonly struct Speeds { public ref float this[int i] => ref _stepRows[i].Speed; }
    private readonly struct SpeedsTo { public ref float this[int i] => ref _stepRows[i].SpeedTo; }
    private readonly struct SpeedRates { public ref float this[int i] => ref _stepRows[i].SpeedRate; }
    private readonly struct VisScalesTo { public ref float this[int i] => ref _stepRows[i].VisTo; }
    private readonly struct VisScaleRates { public ref float this[int i] => ref _stepRows[i].VisRate; }
    private readonly struct DanglyTrees { public ref bool this[int i] => ref _stepRows[i].Dangly; }
    private readonly struct SkinTrees { public ref bool this[int i] => ref _stepRows[i].Skin; }
    private readonly struct Stitches { public ref bool this[int i] => ref _stepRows[i].Stitch; }
    private static readonly RunCounts _runN = default;
    private static readonly RunBlocks _block = default;
    private static readonly Visits _animAt = default;
    private static readonly Speeds _speed = default;
    private static readonly SpeedsTo _speedTo = default;
    private static readonly SpeedRates _speedRate = default;
    private static readonly VisScalesTo _visScaleTo = default;
    private static readonly VisScaleRates _visScaleRate = default;
    private static readonly DanglyTrees _hasDangly = default;
    private static readonly SkinTrees _hasSkin = default;

    private static ref int _frame => ref _steps.Head->Frame;
    // counted there, and said and begun anew by the period's line
    private static ref int _objects => ref _steps.Head->Objects;
    private static ref int _skipped => ref _steps.Head->Skipped;
    private static ref int _idle => ref _steps.Head->Idle;
    private static ref int _runs => ref _steps.Head->RunsDone;
    private static ref int _crossfades => ref _steps.Head->Crossfades;
    private static ref int _dropped => ref _steps.Head->Dropped;
    private static ref int _lookAts => ref _steps.Head->LookAts;
    private static ref int _queueFull => ref _steps.Head->QueueFull;
    private static ref int _noBlock => ref _steps.Head->NoBlock;
    private static ref int _traced => ref _steps.Head->Traced;
    /// <summary>Steps whose tail re-skinned from matrices that were already current -- the compose
    /// <see cref="ObjAnim.SkinDue"/> replaced. On the period line because a drop to zero would mean the
    /// separation stopped working and the double compose is back.</summary>
    private static ref int _skinOnly => ref _steps.Head->SkinOnly;

    private static void ActiveAdd(int i) => cxrs_steps_active(_stepper, i, 1);
    private static void ActiveRemove(int i) => cxrs_steps_active(_stepper, i, 0);

    /// <summary>Who is stepped, in the order they lie in, the last of them first to go; for checks.</summary>
    private static List<int> ActiveForCheck()
    {
        var them = new List<int>();
        for (int at; (at = cxrs_steps_active_at(_stepper, them.Count)) >= 0;) them.Add(at);
        return them;
    }

    // ---- one share of a step, for checks ----

    /// <summary>One share of <paramref name="obj"/>'s step. False when the object is gone after it.</summary>
    private static bool Part(DbId obj, float dt, StepPart which)
    {
        int depth = _steps.Head->Depth;
        SayMoment();
        return Heard(cxrs_steps_part(_stepper, obj, dt, which), depth) != 0;
    }

    /// <summary>What runs on <paramref name="obj"/> goes on by <paramref name="dt"/>: the queue advance alone.</summary>
    private static bool Advance(DbId obj, float dt) => Part(obj, dt, StepPart.Advance);
    private static bool LookAtStep(DbId obj, float dt) => Part(obj, dt, StepPart.Look);
    /// <summary>What a step owes after the pose: cloth, matrices, skins.</summary>
    private static void Finish(DbId obj) => Part(obj, 0f, StepPart.Finish);

    /// <summary>Poses <paramref name="obj"/> by the newest animation that runs on it, as far as it is, at weight <paramref name="w"/>. True when
    /// anything of its parts changed.</summary>
    private static bool Pose(DbId obj, float w) { Part(obj, w, StepPart.Pose); return _posing->Wrote != 0; }

    /// <summary>Has <paramref name="obj"/> hear the events of <paramref name="anim"/> that lie on the way <paramref name="from"/> one time
    /// <paramref name="to"/> another, which it plays for as long as that takes. False when the object is gone after it.</summary>
    private static bool FireEvents(DbId obj, AnimDef anim, float from, float to, bool reverse)
    {
        if (!SceneDb.Objects.Valid(obj)) return false;
        var play = new StepPlay { Speed = 1f, Flags = RunFlags.AddIn | RunFlags.NoFadeIn, Reuse = -1, Clip = ClipOf(anim), Scale = 1f };
        int depth = _steps.Head->Depth;
        Heard(cxrs_steps_play(_stepper, obj, &play), depth);
        int i = obj.Index, s = Slot(i, 0);
        (_rPrev[s], _rTime[s], _rRate[s]) = (from, to, reverse ? -1f : 1f);
        bool lives = Part(obj, 0f, StepPart.Marks) && SceneDb.Objects.Valid(obj);
        for (int k = 0; lives && k < _runN[i]; k++)
            if (ReferenceEquals(_rAnim[Slot(i, k)], anim) && _rPrev[Slot(i, k)] == from) { cxrs_steps_rebind(_stepper, i, k, -1, 1f); break; }
        return lives;
    }

    /// <summary>Steps object <paramref name="i"/> by no time at all, so that wind, mist and air hear where it went.</summary>
    internal static void StirsForCheck(int i)
    {
        _animAt[i] = 0;
        StepObject(SceneDb.Objects.IdAt(i), 0f, 0);
    }
}
