using System;
using System.Collections.Generic;
using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Alloy.Db;
using CX.Alloy.Mdl;
using CX.Alloy.Seam;
using CX.Engine;
using CX.Framework;
using CX.Services.Camera;
using static CX.Services.Anim.PoseMath;

namespace CX.Services.Anim;

/// <summary>
/// The procedural pose layer. Delegates runtime pose execution to Rust (<c>cx_host::services::pose</c>), chaining
/// <c>Gob::Animate</c> or riding <c>DbAnim</c>'s step through <see cref="RustHost.PoseDbVtable"/> callbacks: after the
/// engine has posed a humanoid creature the modules correct it in order -- <see cref="FootPlacement"/>,
/// <see cref="Stride"/>, <see cref="UpperBody"/>, <see cref="Follow"/> -- over an animation layer of
/// <see cref="Transition"/> and <see cref="Diagonal"/>; only <see cref="Stride.Pre"/> runs first. <b>Hot</b>, no allocation.
/// </summary>
public sealed unsafe class PoseService : IExtenderService
{
    /// <summary>Part-tree recursion guard: a cycle in a torn tree must not blow the stack. Real trees are ~6 deep.</summary>
    private const int MaxDepth = 64;
    /// <summary>World units/s of travel under which the path has no heading to turn (standing, turning on the spot).</summary>
    internal const float MinTravel = 0.3f;

    /// <summary>Animations whose name starts with one of these (NUL-separated) get no correction: sitting,
    /// lying, knockdown and getting up, death, kneeling emotes, mounting, flying in/out and the module-defined
    /// customs. Every stock creature animation was listed to pick them.</summary>
    private static ReadOnlySpan<byte> Denied =>
        "sit\0standup\0kd\0ckd\0dead\0cdead\0die\0gu\0cgu\0getlow\0getmid\0cgetmid\0kneel\0meditate\0worship\0mount\0custom\0appear\0cappear\0disappear\0cdisappear\0"u8;

    /// <summary>The parts the layer writes, found each frame by the body's <see cref="RigMap"/> names (equipment swaps
    /// rebuild parts). The stock names are carried by 257 of 663 stock a_/c_ models, every rest orientation identity, so
    /// a bone's rest frame is the model's -- +X right, +Y forward, +Z up; a content rig's rests are taken to be the same.
    /// A gob without all six leg parts is skipped whole.</summary>
    internal struct Bones
    {
        public const int Count = 16;
        public IntPtr RThigh, RShin, RFoot, LThigh, LShin, LFoot, Torso, Neck, Head, Pelvis, RBicep, RForearm, RHand, LBicep, LForearm, LHand;
        /// <summary>By <see cref="BoneIndex"/>: r-thigh, r-shin, r-foot, l-thigh, l-shin, l-foot, torso, neck, head,
        /// pelvis, r-bicep, r-forearm, r-hand, l-bicep, l-forearm, l-hand.</summary>
        public IntPtr this[int i]
        {
            readonly get => i switch { 0 => RThigh, 1 => RShin, 2 => RFoot, 3 => LThigh, 4 => LShin, 5 => LFoot, 6 => Torso, 7 => Neck,
                                       8 => Head, 9 => Pelvis, 10 => RBicep, 11 => RForearm, 12 => RHand, 13 => LBicep, 14 => LForearm, _ => LHand };
            set { switch (i) { case 0: RThigh = value; break; case 1: RShin = value; break; case 2: RFoot = value; break;
                               case 3: LThigh = value; break; case 4: LShin = value; break; case 5: LFoot = value; break;
                               case 6: Torso = value; break; case 7: Neck = value; break; case 8: Head = value; break;
                               case 9: Pelvis = value; break; case 10: RBicep = value; break; case 11: RForearm = value; break;
                               case 12: RHand = value; break; case 13: LBicep = value; break; case 14: LForearm = value; break;
                               default: LHand = value; break; } }
        }
        public readonly bool Legs => RThigh != 0 && RShin != 0 && RFoot != 0 && LThigh != 0 && LShin != 0 && LFoot != 0;
    }

    /// <summary>One corrected gob: the engine's own values for everything written (root pos + the bones'
    /// rotations, w-first) and every module's springs. Keyed by gob AND root part so a recycled address never
    /// restores.</summary>
    internal struct Slot
    {
        public IntPtr Gob, Root;
        public long Stamp;
        public bool Applied;
        public Vector3 RootPos, LastPos;
        /// <summary>Measured motion: horizontal ground speed (world units/s), forward acceleration, yaw and its rate
        /// (rad/s, positive = left), and the signed walkmesh rise per unit of travel. Fwd/Right are the last
        /// horizontal axes, for a hit that arrives between frames.</summary>
        public float Speed, Accel, Yaw, YawRate, Slope;
        /// <summary>The turn rate of the TRAVEL (rad/s, positive = left) and the heading it was last measured at:
        /// what a body's sideways acceleration comes from. The facing's own rate is not -- the engine swings a
        /// walker's facing round in a few frames at a waypoint, and leaning and swinging the arms off that read
        /// every click as a hairpin taken at a sprint.</summary>
        public float PathRate, TravelYaw;
        public bool TravelKnown;
        public Vector3 Fwd, Right;
        /// <summary>Measured horizontal velocity (world units/s), averaged like the speed: which way a walk-back drifts.</summary>
        public Vector2 Vel;
        /// <summary><see cref="Diagonal"/>: whether the body has hips to turn, and <see cref="Swaps"/>'s last answer
        /// (the diagonal it plays is the straight cycle).</summary>
        public bool Hips, Swapped;
        /// <summary><see cref="Transition"/>: last frame's anim id, whether a blend runs and seconds into it, and per bone
        /// (<see cref="BoneIndex"/> order) the animation layer's last output (w-first) with its angular velocity
        /// (rad/s, parent frame), the old movement being carried on with its velocity, and the part each came from.</summary>
        public int LastAnim;
        public bool Blending;
        public float BlendT;
        public BoneQuats Out;
        public BoneVecs Spin;
        public BoneQuats Src;
        public BoneVecs SrcSpin;
        public BoneParts OutParts;
        /// <summary><see cref="FootPlacement.Weight"/>'s stairs grade and the moving hold timer.</summary>
        public float Grade, Moving;
        /// <summary><see cref="Anim.Gait"/>: the engine's own locomotion, read rather than measured. <c>Gait</c> is
        /// where the movement comes from; <c>GaitSpeed</c> and <c>GaitAccel</c> are the exact ground speed and
        /// acceleration (world units per second, per second squared) from the speed factor and rate over the engine's
        /// whole-millisecond clock; <c>Starting</c> the frame one begins; <c>GaitPhase</c>/<c>GaitCycle</c> the driven cycle's 0..1 position and length in seconds.</summary>
        public GaitMode Gait;
        public float GaitSpeed, GaitAccel, GaitPhase, GaitCycle;
        public bool Starting;
        /// <summary>Last frame's reading, for the edges: the speed factor, the animation id, and whether there was a
        /// reading at all.</summary>
        public float GaitFactor;
        public int GaitAnim;
        public bool GaitSeen;
        /// <summary><see cref="Anim.Weight"/>: the acceleration every weight cue reads -- the engine's own
        /// exact one on a path or a drive, and the measured <see cref="Accel"/> where there is no path at all
        /// (world units per second squared, signed).</summary>
        public float Cue;
        /// <summary>The leg solve's own state (<see cref="Legs"/>).</summary>
        public LegState Leg;
        /// <summary>Foot placement: which slope is re-cast this frame.</summary>
        public int Phase;
        /// <summary>Each foot's cached floor cast (<see cref="FootPlacement.FootCast"/>), and where a swinging one lands.</summary>
        public FootPlacement.FootCast R, L, NextR, NextL;
        /// <summary>Stride: locomoting last frame, the rate multiplier <see cref="StrideWarp"/> paced for the next frame,
        /// and each run's engine and written rate.</summary>
        public bool Loco;
        public float RateNext;
        public RunRates Rates;
        /// <summary><see cref="StrideWarp"/>: the clip the plants were last timed by, and the walk run last put in step,
        /// so it is seeded once.</summary>
        public AnimDef? PlantClip;
        public long Seeded;
        /// <summary><see cref="Skating"/>: playing a combat shuffle the engine never paces.</summary>
        public bool Shuffling;
        /// <summary>Footfall: the seconds since the last step played.</summary>
        public float SinceStep;
        /// <summary><see cref="StrideWarp"/>: a foot planted this frame; the walk playing has no footstep events of its own.</summary>
        public bool Touchdown, Unvoiced;
        /// <summary>Upper body: the lean, aim and flinch springs, (R, F) radians.</summary>
        public Vector2 Lean, LeanV, Hit, HitV;
        public float AimPitch, AimV, AimW, AimWV;
        /// <summary>The look share's spring: the head's turn past the deadzone, (yaw, pitch) radians.</summary>
        public Vector2 Look, LookV;
        /// <summary><see cref="Follow"/>: the torso's turn off the animation as last measured and the frame before
        /// (rotation vectors, model frame) and whether both are measurements since the last reset, the spin it last drove
        /// with, each arm's lag behind the torso and its rate (rotation vectors, model frame), and the fade with its spring
        /// velocity; the steadied head's orientation in the heading frame, its spring's rate, and whether it is one.</summary>
        public Vector3 TorsoFix, TorsoFixWas, TorsoSpin, ArmR, ArmRV, ArmL, ArmLV, HeadV;
        public Quaternion HeadQ;
        public bool FixKnown, HeadKnown;
        public float FollowW, FollowWV;
        /// <summary>The engine's rotations, w-first, in <see cref="BoneIndex"/> order (4 floats each), and the
        /// parts they came from: a rotation is restored only onto the same part.</summary>
        public BoneQuats Rot;
        public BoneParts Parts;
    }

    /// <summary>One rotation per bone, in <see cref="BoneIndex"/> order.</summary>
    [InlineArray(Bones.Count)]
    internal struct BoneQuats
    {
        private Quat _bone;
    }

    /// <summary>One vector per bone, in <see cref="BoneIndex"/> order.</summary>
    [InlineArray(Bones.Count)]
    internal struct BoneVecs
    {
        private Vector3 _bone;
    }

    /// <summary>The engine part each bone came from, in <see cref="BoneIndex"/> order.</summary>
    [InlineArray(Bones.Count)]
    internal struct BoneParts
    {
        private long _bone;
    }

    /// <summary>What <see cref="Stride"/> remembers of one run it paced: its id, the engine's rate and the rate it wrote.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct RunRate
    {
        public long Id;
        public float Engine, Written;
    }

    /// <summary>The runs <see cref="Stride"/> tracks on one body.</summary>
    [InlineArray(Stride.TrackedRuns)]
    internal struct RunRates
    {
        private RunRate _run;
    }

    public void Initialize(ExtenderLog log, HookService hooks)
    {
        _ = AnimKnobs.G;
        SelfCheckGuard.Run("Pose.SelfCheck", log, () => SelfCheck(log));
        bool db = CX.Alloy.Renderer.On;
        PoseRig.Db = db;
        RigMap.Init(log);
        GaitClips.Init(log);
        SceneRay.Init();
        RustHost.PoseDbVtable vtbl = BuildDbVtable(db);
        if (!RustHost.AnimPoseInit(hooks, db, in vtbl)) return;
        if (db)
        {
            DbAnim.PoseBefore = &DbBefore;
            DbAnim.PoseAfter = &DbAfter;
        }
        UpperBody.Install(log, hooks);
        Footfall.Install(log, hooks);
        Diagonal.Install(log, hooks);
        string mode = db ? "riding DbAnim's step" : "chained Gob::Animate";
        log.Info($"Pose: {mode} (blend {On(AnimKnobs.Blend.V)}, diagonal {On(AnimKnobs.Diagonal.V)}, pivot {On(AnimKnobs.Pivot.V)}, footik {On(AnimKnobs.FootIk.V)}, stride {On(AnimKnobs.Stride.V)}, footsteps {On(AnimKnobs.Footsteps.V)}, lookbody {On(AnimKnobs.LookBody.V)}, follow {On(AnimKnobs.Follow.V)}, lean {AnimKnobs.Lean.V:0}%, mass {On(AnimKnobs.Mass.V)}, aim {On(AnimKnobs.Aim.V)}, hitreact {AnimKnobs.Hit.V:0}%)");
    }

    private static string On(bool b) => b ? "on" : "off";

    private static RustHost.PoseDbVtable BuildDbVtable(bool db)
    {
        RustHost.PoseDbVtable v = new() { RecordFrame = &DbRecordFrame };
        if (!db) return v;
        v.ObjectShell = &DbObjectShell;
        v.Root = &DbRoot;
        v.FindBones = &DbFindBones;
        v.World = &DbWorld;
        v.LocalRot = &DbLocalRot;
        v.SetLocalRot = &DbSetLocalRot;
        v.Pos = &DbPos;
        v.SetPos = &DbSetPos;
        v.Parent = &DbParent;
        v.Scale = &DbScale;
        v.Position = &DbPosition;
        v.InView = &DbInView;
        v.InScene = &DbInScene;
        v.LookingAt = &DbLookingAt;
        v.TakeWrote = &DbTakeWrote;
        v.RunCount = &DbRunCount;
        v.RunInfo = &DbRunInfo;
        v.RunSetRate = &DbRunSetRate;
        v.RunSetClock = &DbRunSetClock;
        v.RunSameName = &DbRunSameName;
        v.StrideGather = &DbStrideGather;
        v.SettleStance = &DbSettleStance;
        v.RootChildren = &DbRootChildren;
        v.AttachedToRoot = &DbAttachedToRoot;
        return v;
    }

    private static bool DbBefore(DbId obj, float dt) => RustHost.AnimPoseDbBefore(obj.Value, dt);
    private static bool DbAfter(DbId obj, float dt) => RustHost.AnimPoseDbAfter(obj.Value, dt);

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static nint DbObjectShell(uint objId) => Facade.ObjectShell(new DbId(objId));

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static nint DbRoot(nint gob) => PoseRig.Root(gob);

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static int DbRootChildren(nint gob, nint* outParts, int cap)
        => PoseRig.RootChildren(PoseRig.Obj(gob), outParts, cap);

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static byte DbAttachedToRoot(nint gob, nint body, float* outScale)
    {
        if (!PoseRig.AttachedToRoot(PoseRig.Obj(gob), PoseRig.Obj(body), gob, body, out float scale)) return 0;
        if (outScale != null) *outScale = scale;
        return 1;
    }

    private const int BoneCacheSlots = 1024;
    private const int BoneCacheMask = BoneCacheSlots - 1;

    private struct BoneCacheEntry
    {
        public uint ObjId;
        public int TreeGen, First, Count;
        public BoneParts Pats;
        public BoneParts Bones;
    }

    private sealed class BoneCacheState
    {
        public readonly BoneCacheEntry[] Entries = new BoneCacheEntry[BoneCacheSlots];
    }

    private static readonly BoneCacheState _boneCache = new();

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static void DbFindBones(nint gob, byte** rigPtrs16, nint* outBones16)
    {
        if (rigPtrs16 == null || outBones16 == null) return;
        for (int b = 0; b < Bones.Count; b++) outBones16[b] = 0;
        DbId o = PoseRig.Obj(gob);
        if (o.IsNull) return;
        int first = SceneDb.ObjPartFirst[o.Index], n = SceneDb.ObjPartCount[o.Index];
        int treeGen = DbAnim.TreeGenOf(o);
        ref BoneCacheEntry ce = ref _boneCache.Entries[o.Index & BoneCacheMask];
        if (ce.ObjId == o.Value && ce.TreeGen == treeGen && ce.First == first && ce.Count == n)
        {
            bool sameRig = true;
            for (int b = 0; b < Bones.Count; b++)
            {
                if (ce.Pats[b] != (long)(nint)rigPtrs16[b]) { sameRig = false; break; }
            }
            if (sameRig)
            {
                for (int b = 0; b < Bones.Count; b++) outBones16[b] = (nint)ce.Bones[b];
                return;
            }
        }
        byte* name = stackalloc byte[32];
        for (int p = first; p < first + n; p++)
        {
            ModelDef? m = SceneDb.PartModel[p];
            int node = SceneDb.PartNode[p];
            if (m == null || (uint)node >= (uint)m.Nodes.Length) continue;
            string s = m.Nodes[node].Name;
            if (s.Length > 31) continue;
            for (int k = 0; k < s.Length; k++) name[k] = (byte)s[k];
            name[s.Length] = 0;
            for (int b = 0; b < Bones.Count; b++)
            {
                byte* pat = rigPtrs16[b];
                if (pat == null || *pat == 0 || outBones16[b] != 0) continue;
                int idx = 0;
                while (pat[idx] != 0 && Lower(name[idx]) == Lower(pat[idx])) idx++;
                if (pat[idx] == 0 && name[idx] == 0)
                {
                    outBones16[b] = PoseRig.Handle(p);
                    break;
                }
            }
        }
        ce.ObjId = o.Value;
        ce.TreeGen = treeGen;
        ce.First = first;
        ce.Count = n;
        for (int b = 0; b < Bones.Count; b++)
        {
            ce.Pats[b] = (long)(nint)rigPtrs16[b];
            ce.Bones[b] = (long)outBones16[b];
        }
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static void DbWorld(nint part, float* outPos3, float* outRotXyzw4)
    {
        if (outPos3 == null || outRotXyzw4 == null) return;
        DbAnim.PoseWorld(PoseRig.Index(part), out Vector3 pos, out Quaternion rot);
        *(Vector3*)outPos3 = pos;
        *(Quaternion*)outRotXyzw4 = rot;
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static void DbLocalRot(nint part, float* outRotXyzw4)
    {
        if (outRotXyzw4 != null) *(Quaternion*)outRotXyzw4 = SceneDb.PartRot[PoseRig.Index(part)];
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static void DbSetLocalRot(nint part, float* rotXyzw4)
    {
        if (rotXyzw4 != null) PoseRig.SetLocal(part, *(Quaternion*)rotXyzw4);
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static void DbPos(nint part, float* outPos3)
    {
        if (outPos3 != null) *(Vector3*)outPos3 = SceneDb.PartPos[PoseRig.Index(part)];
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static void DbSetPos(nint part, float* pos3)
    {
        if (pos3 != null) PoseRig.SetPos(part, *(Vector3*)pos3);
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static nint DbParent(nint part)
    {
        int up = SceneDb.PartParent[PoseRig.Index(part)];
        return up < 0 ? 0 : PoseRig.Handle(up);
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static float DbScale(nint gob)
    {
        DbId o = PoseRig.Obj(gob);
        return o.IsNull ? 0f : ObjectBridge.ObjectAdjustedScale?.Invoke(o) ?? SceneDb.ObjScale[o.Index];
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static void DbPosition(nint gob, float* outPos3)
    {
        if (outPos3 == null) return;
        DbId o = PoseRig.Obj(gob);
        *(Vector3*)outPos3 = o.IsNull ? default : SceneDb.ObjPos[o.Index];
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static byte DbInView(nint gob) => (byte)(!PoseRig.Obj(gob).IsNull ? 1 : 0);

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static byte DbInScene(nint gob, nint scene)
    {
        DbId o = PoseRig.Obj(gob), s = Facade.SceneId(scene);
        return (byte)(!o.IsNull && !s.IsNull && SceneDb.ObjScene[o.Index].Value == s.Value ? 1 : 0);
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static byte DbLookingAt(nint gob) => (byte)(DbAnim.LookingAt(PoseRig.Obj(gob)) ? 1 : 0);

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static byte DbTakeWrote() => (byte)(PoseRig.TakeWrote() ? 1 : 0);

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static int DbRunCount(nint gob) => DbAnim.RunCount(PoseRig.Obj(gob));

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static byte DbRunInfo(
        nint gob, int idx, float* outRate, float* outTime, float* outBlend, float* outBlendTime,
        uint* outFlags, float* outLength, long* outId, byte* outDenied)
    {
        RunRef r = PoseRig.Run(gob, idx);
        if (r.IsNull) return 0;
        *outRate = r.Rate;
        *outTime = r.Time;
        *outBlend = r.Blend;
        *outBlendTime = r.BlendTime;
        *outFlags = r.Flags;
        *outLength = r.Length;
        *outId = r.Id;
        *outDenied = (byte)(r.Denied ? 1 : 0);
        return 1;
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static void DbRunSetRate(nint gob, int idx, float rate)
    {
        RunRef r = PoseRig.Run(gob, idx);
        if (!r.IsNull) r.Rate = rate;
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static void DbRunSetClock(
        nint gob, int idx, byte setTime, float time, byte setBlend, float blend, float blendTime)
    {
        RunRef r = PoseRig.Run(gob, idx);
        if (r.IsNull) return;
        if (setTime != 0) r.Time = time;
        if (setBlend != 0)
        {
            r.Blend = blend;
            r.BlendTime = blendTime;
        }
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static byte DbRunSameName(nint gobA, int idxA, nint gobB, int idxB)
        => (byte)(PoseRig.Run(gobA, idxA).SameName(PoseRig.Run(gobB, idxB)) ? 1 : 0);

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static void DbStrideGather(
        nint gob, nint* bones16, byte paced, float groundScale, float* mr3, float* ml3,
        void* rates4, long* seeded, nuint* plantClip, void* outWalk, int* outMatched, int* outStarted)
    {
        if (bones16 == null || mr3 == null || ml3 == null || rates4 == null
            || seeded == null || plantClip == null || outWalk == null || outMatched == null || outStarted == null) return;
        Bones bones = default;
        for (int i = 0; i < Bones.Count; i++) bones[i] = bones16[i];
        var rp = (RunRate*)rates4;
        Span<RunRate> rates = stackalloc RunRate[Stride.TrackedRuns];
        for (int i = 0; i < Stride.TrackedRuns; i++) rates[i] = rp[i];
        StrideWarp.GatherRaw(gob, bones, paced != 0, groundScale, *(Vector3*)mr3, *(Vector3*)ml3, rates,
            ref *seeded, ref *plantClip, out *(LegWalk*)outWalk, out *outMatched, out *outStarted);
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static byte DbSettleStance(
        nint gob, nint rFoot, nint lFoot, float* legsXyzw4, float* origin3, float scale, float* outR3, float* outL3)
    {
        if (legsXyzw4 == null || origin3 == null || outR3 == null || outL3 == null) return 0;
        Bones bones = default;
        bones.RFoot = rFoot;
        bones.LFoot = lFoot;
        bool ok = Settle.Stance(gob, bones, *(Quaternion*)legsXyzw4, *(Vector3*)origin3, scale, out Vector3 sr, out Vector3 sl);
        *(Vector3*)outR3 = sr;
        *(Vector3*)outL3 = sl;
        return (byte)(ok ? 1 : 0);
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static void DbRecordFrame(nint gob, void* frame)
    {
        if (frame != null) LegRecorder.Frame(gob, in *(LegFrame*)frame);
    }

    /// <summary>Whether <see cref="Diagonal"/> swaps <paramref name="gob"/>'s diagonal for the straight cycle.</summary>
    internal static bool Swaps(IntPtr gob) => RustHost.AnimPoseSwaps(gob);

    /// <summary>One pass over the part tree, matching every bone name at once (first match wins).</summary>
    internal static void FindBones(IntPtr part, byte[][] rig, ref Bones bones, int depth)
    {
        if (depth > MaxDepth) return;
        IntPtr node = new Part(part).Node.Ptr;
        int bone = node == IntPtr.Zero ? -1 : BoneIndex(new MdlNode(node).Chars, rig);
        if (bone >= 0 && bones[bone] == IntPtr.Zero) bones[bone] = part;
        IntPtr* kids = (IntPtr*)new Part(part).Children;
        int n = new Part(part).ChildCount;
        for (int i = 0; i < n && kids != null; i++)
            if (kids[i] != IntPtr.Zero) FindBones(kids[i], rig, ref bones, depth + 1);
    }

    /// <summary>The bone <paramref name="name"/> is in <paramref name="rig"/>, whole and case-insensitive: 0..5 for r-thigh,
    /// r-shin, r-foot, l-thigh, l-shin, l-foot, 6 torso, 7 neck, 8 head, 9 pelvis, 10..15 for r-bicep, r-forearm, r-hand,
    /// l-bicep, l-forearm, l-hand; -1 for none.</summary>
    internal static int BoneIndex(byte* name, byte[][] rig)
    {
        for (int i = 0; i < Bones.Count; i++)
            if (rig[i].Length > 0 && NameIs(name, rig[i])) return i;
        return -1;
    }

    /// <summary>ASCII case-insensitive compare of a C string against a lowercase NUL-terminated name.</summary>
    private static bool NameIs(byte* s, ReadOnlySpan<byte> lit)
    {
        for (int i = 0; i < lit.Length; i++)
            if (Lower(s[i]) != lit[i]) return false;
        return true;
    }

    internal static byte Lower(byte c) => c is >= (byte)'A' and <= (byte)'Z' ? (byte)(c | 0x20) : c;

    internal static bool IsDenied(byte* name)
    {
        ReadOnlySpan<byte> list = Denied;
        while (list.Length > 0)
        {
            int end = list.IndexOf((byte)0);
            ReadOnlySpan<byte> prefix = list[..end];
            int i = 0;
            while (i < prefix.Length && Lower(name[i]) == prefix[i]) i++;
            if (i == prefix.Length) return true;
            list = list[(end + 1)..];
        }
        return false;
    }

    /// <summary>The creature animation ids that walk or run (the chase drivers' test, <see cref="ObjAnimation"/>).</summary>
    internal static bool IsLocomotion(int anim) => anim is 2 or 3 or 4 or 0x4e or 0x4f or >= 0x54 and <= 0x57;

    private static void Restore(ref Slot s, in Bones bones)
    {
        PoseRig.SetPos(s.Root, s.RootPos);
        for (int i = 0; i < Bones.Count; i++)
            if (bones[i] != IntPtr.Zero && bones[i] == (IntPtr)s.Parts[i]) PoseRig.SetLocal(bones[i], s.Rot[i]);
    }

    private static void Save(ref Slot s, IntPtr root, in Bones bones)
    {
        s.RootPos = PoseRig.Pos(root);
        for (int i = 0; i < Bones.Count; i++)
        {
            s.Parts[i] = (long)bones[i];
            if (bones[i] != IntPtr.Zero) s.Rot[i] = PoseRig.Local(bones[i]);
        }
    }

    /// <summary>Eases the measured motion, backed by Rust (<c>cx_core::legs_core::pose_motion</c>).</summary>
    internal static void Motion(ref Slot s, Vector3 moved, Vector3 fwdH, bool snap, float dt)
        => RustHost.AnimPoseMotion(moved, fwdH, snap, dt,
            ref s.Speed, ref s.Accel, ref s.Yaw, ref s.YawRate,
            ref s.Slope, ref s.PathRate, ref s.TravelYaw, ref s.TravelKnown, ref s.Vel);

    /// <summary>The path turn, not the facing's: a facing snapped 90 degrees over 0.1 s on a straight 4 m/s walk
    /// leaves <see cref="Slot.PathRate"/> near 0, and a 0.5 rad/s curve settles near 0.5.</summary>
    private static bool PathTurnCheck()
    {
        const float dt = 1f / 60f;
        Slot s = default;
        float worst = 0f;
        for (int i = 0; i < 60; i++)
        {
            float yaw = i < 30 ? 0f : MathF.Min(1f, (i - 30) * dt / 0.1f) * MathF.PI / 2f;
            Motion(ref s, new Vector3(0f, 4f * dt, 0f), new Vector3(-MathF.Sin(yaw), MathF.Cos(yaw), 0f), i == 0, dt);
            worst = MathF.Max(worst, MathF.Abs(s.PathRate));
        }
        bool straight = worst < 0.05f && MathF.Abs(UpperBody.LeanTarget(s.Speed, s.PathRate, 0f, 0f, true, UpperBody.Ahead).Y) < 0.01f;
        Slot c = default;
        for (int i = 0; i < 180; i++)
        {
            float h = 0.5f * i * dt;
            Motion(ref c, new Vector3(-MathF.Sin(h), MathF.Cos(h), 0f) * (4f * dt), new Vector3(-MathF.Sin(h), MathF.Cos(h), 0f), i == 0, dt);
        }
        return straight && MathF.Abs(c.PathRate - 0.5f) < 0.05f;
    }

    /// <summary>Starts a flinch on <paramref name="gob"/>: <paramref name="peak"/> radians toward <paramref name="push"/>.</summary>
    internal static void Kick(IntPtr gob, Vector3 push, float peak) => RustHost.AnimPoseKick(gob, push, peak);

    /// <summary>A creature's Gob, through the engine's own accessor: <c>GetModel(0xff, 1)</c>.</summary>
    internal static IntPtr GobOf(IntPtr creature) => creature == IntPtr.Zero ? IntPtr.Zero : RustHost.AnimPoseGobOf(creature);

    /// <summary>Moves one ankle by <paramref name="delta"/> world units: two-bone IK in world space, written back as
    /// locals. The foot keeps its animated world orientation, turned <paramref name="yaw"/> radians about the world
    /// vertical and then by <paramref name="tilt"/>. A chain whose parents are not thigh-&gt;shin-&gt;foot is left alone.</summary>
    private static void Leg(IntPtr thigh, IntPtr shin, IntPtr foot, Vector3 delta, Vector3 fwd, Quaternion tilt, float yaw = 0f)
    {
        bool moves = delta.LengthSquared() >= FootPlacement.MinLift * FootPlacement.MinLift;
        bool turns = MathF.Abs(yaw) >= FootPlacement.MinLift;
        if (!moves && !turns && tilt.IsIdentity) return;
        IntPtr hip = PoseRig.Parent(thigh);
        if (hip == IntPtr.Zero || PoseRig.Parent(shin) != thigh || PoseRig.Parent(foot) != shin) return;
        World(shin, out Vector3 k, out Quaternion qs);
        World(foot, out Vector3 a, out Quaternion qf);
        if (moves)
        {
            World(hip, out _, out Quaternion qp);
            World(thigh, out Vector3 h, out Quaternion qt);
            if (TwoBone(h, k, a, a + delta, fwd, out Quaternion r1, out Quaternion r2))
            {
                Quaternion qt2 = Quaternion.Normalize(r1 * qt);
                qs = Quaternion.Normalize(r2 * r1 * qs);
                SetLocal(thigh, Quaternion.Conjugate(qp) * qt2);
                SetLocal(shin, Quaternion.Conjugate(qt2) * qs);
            }
        }
        if (turns) tilt *= Quaternion.CreateFromAxisAngle(Vector3.UnitZ, yaw);
        SetLocal(foot, Quaternion.Conjugate(qs) * tilt * qf);
    }

    /// <summary>The period clause from Rust; resets its counters -- one caller, once per period.</summary>
    internal static string Stats(int frames)
    {
        (int walks, int others) = GaitClips.Count;
        return RustHost.AnimPoseStats(frames, walks, others);
    }

    /// <summary>The <c>/anim</c> status line: the pose layer that post-processes the animations.</summary>
    internal static string Report() => RustHost.AnimPoseReport();

    /// <summary>The pure parts off-device: bone names, the animation gate, the springs, the two-bone solve, the clip
    /// sampler, the gait analysis and the stride warp, and the signs of lean, aim and flinch.</summary>
    public static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "Pose.SelfCheck");
        byte[][] st = RigMap.Stock;
        fixed (byte* a = "RThigh_g\0"u8, b = "lfoot_g\0"u8, c = "rthigh_g01\0"u8, d = "Torso_g\0"u8, e = "neck_g\0"u8, g = "head_g\0"u8)
            check.Expect(BoneIndex(a, st) == 0 && BoneIndex(b, st) == 5 && BoneIndex(c, st) == -1 && BoneIndex(d, st) == 6
                         && BoneIndex(e, st) == 7 && BoneIndex(g, st) == 8,
                         "bone names match whole and case-insensitive");
        fixed (byte* a = "sitdown\0"u8, b = "ckdbckps\0"u8, c = "pause1\0"u8, d = "cwalkf\0"u8, e = "gustandb\0"u8, f = "greeting\0"u8)
            check.Expect(IsDenied(a) && IsDenied(b) && IsDenied(e) && !IsDenied(c) && !IsDenied(d) && !IsDenied(f),
                         "sitting, knockdown and getting up are gated; standing, walking and greeting are not");

        float x = 0f, v = 0f, peak = 0f;
        for (int i = 0; i < 120; i++) { Smooth(ref x, ref v, 0.3f, 1f / 60f, 0.12f); peak = MathF.Max(peak, x); }
        float y = 0f, w = 0f;
        Smooth(ref y, ref w, 0.3f, 0.5f, 0.12f);
        check.Expect(MathF.Abs(x - 0.3f) < 1e-3f && peak <= 0.3f + 1e-4f && y > 0f && y <= 0.3f,
                     "the spring settles on its target without overshoot, and a hitch-sized dt stays bounded");

        Vector3 h = new(0f, 0f, 1f), k = new(0f, 0.05f, 0.5f), an = new(0f, 0f, 0f), t = new(0f, 0f, 0.2f);
        bool ok = TwoBone(h, k, an, t, Vector3.UnitY, out Quaternion r1, out Quaternion r2);
        Vector3 k2 = h + Vector3.Transform(k - h, r1);
        Vector3 a2 = k2 + Vector3.Transform(Vector3.Transform(an - k, r1), r2);
        check.Expect(ok && Vector3.Distance(a2, t) < 1e-3f, "the ankle reaches the lifted target");
        check.Expect(MathF.Abs(Vector3.Distance(h, k2) - Vector3.Distance(h, k)) < 1e-4f
                     && MathF.Abs(Vector3.Distance(k2, a2) - Vector3.Distance(k, an)) < 1e-4f, "bone lengths are kept");
        check.Expect(k2.Y > k.Y, "the knee bends forward");
        ok = TwoBone(h, new Vector3(0.05f, 0f, 0.5f), an, t, Vector3.UnitY, out r1, out _);
        Vector3 k3 = h + Vector3.Transform(new Vector3(0.05f, 0f, -0.5f), r1);
        check.Expect(ok && k3.Y > 0.1f && MathF.Abs(k3.X) < 0.06f, "a leg splayed sideways still bends its knee forward, not further out");
        ok = TwoBone(h, new Vector3(0f, 0f, 0.5f), an, t, Vector3.UnitY, out r1, out _);
        check.Expect(ok && Vector3.Transform(new Vector3(0f, 0f, -0.5f), r1).Y > 0.1f, "a straight leg bends its knee forward");
        t = new Vector3(0.1f, 0.15f, 0.05f);
        ok = TwoBone(h, k, an, t, Vector3.UnitY, out r1, out r2);
        k2 = h + Vector3.Transform(k - h, r1);
        a2 = k2 + Vector3.Transform(Vector3.Transform(an - k, r1), r2);
        check.Expect(ok && Vector3.Distance(a2, t) < 1e-3f, "the ankle reaches a target moved sideways and forward (a locked foot)");
        Vector3 kx = new(0.12f, 0.03f, 0.5f);
        ok = TwoBone(h, kx, an, an, Vector3.UnitY, out r1, out r2);
        bool still = ok && Vector3.Distance(h + Vector3.Transform(kx - h, r1), kx) < 1e-4f;
        TwoBone(h, kx, an, an + new Vector3(0f, 0.002f, 0f), Vector3.UnitY, out r1, out _);
        Vector3 kSmall = h + Vector3.Transform(kx - h, r1);
        check.Expect(still && Vector3.Distance(kSmall, kx) < 0.01f,
                     "a knee bent sideways (legs crossing) stays in its own plane: no move returns it exactly, a tiny move barely shifts it");
        check.Expect(Soften(0.5f, 0.6f, 1f) == 0.5f && Soften(0.99f, 0.8f, 1f) < 0.99f && Soften(5f, 0.8f, 1f) <= 1f
                     && Soften(0.97f, 0.97f, 1f) == 0.97f,
                     "soft IK eases a stretch into full reach, never past it, and leaves an unmoved ankle alone");

        float gr = 0f, mv = 0f, dt60 = 1f / 60f, wUp = 1f, wFlat = 0f, wStop = 0f;
        bool steady = true;
        for (int i = 0; i < 30; i++)
        {
            wUp = FootPlacement.Weight(ref gr, ref mv, (i & 1) == 0 ? new Vector3(0.08f, 0f, 0.05f) : Vector3.Zero, dt60, 1f);
            if (i > 10 && wUp != FootPlacement.StairWeight) steady = false;
        }
        for (int i = 0; i < 20; i++) wStop = FootPlacement.Weight(ref gr, ref mv, Vector3.Zero, dt60, 1f);
        float gf = 0f, mf = 0f;
        for (int i = 0; i < 30; i++) wFlat = FootPlacement.Weight(ref gf, ref mf, new Vector3(0.04f, 0f, 0f), dt60, 1f);
        check.Expect(steady && wStop == 1f && wFlat == 1f,
                     "walking a stair-steep walkmesh (position advancing every other frame) holds the stairs weight without flicker; stopping on it, or walking a flat platform, is full placement");
        check.Expect(MathF.Abs(FootPlacement.SwingTarget(0f, 0.2f, 0.5f) - 0.15f) < 1e-5f && FootPlacement.SwingTarget(0f, 0.2f, 0f) == 0f
                     && MathF.Abs(FootPlacement.SwingTarget(0f, 0.2f, 1f) - 0.2f) < 1e-5f && FootPlacement.SwingTarget(0.2f, 0f, 0.5f) == 0.2f
                     && MathF.Abs(FootPlacement.SwingTarget(0.2f, 0f, 0.75f) - 0.1f) < 1e-5f && MathF.Abs(FootPlacement.SwingTarget(0.2f, 0f, 1f)) < 1e-5f,
                     "a swinging foot heading for a step up is three quarters of the way up at mid-swing and on it at landing; one heading down holds the floor under it through the first half and is down at landing");
        Vector3 toe = Vector3.Transform(Vector3.UnitY, FootPlacement.FootTilt(Vector3.UnitY, Vector3.UnitX, 0.5f, 0f));
        Vector3 sole = Vector3.Transform(Vector3.UnitX, FootPlacement.FootTilt(Vector3.UnitY, Vector3.UnitX, 0f, -0.3f));
        check.Expect(MathF.Abs(toe.Z / toe.Y - 0.5f) < 1e-3f && MathF.Abs(sole.Z / sole.X + 0.3f) < 1e-3f
                     && FootPlacement.FootTilt(Vector3.UnitY, Vector3.UnitX, 0f, 0f).IsIdentity,
                     "a tilted foot lies on the slope: toe up a rise, sideways down a fall, untouched on the flat");


        Vector3 turned = Vector3.Transform(Vector3.UnitY, UpperBody.Turn(Vector3.UnitZ, Vector3.UnitX, 0.3f, 0.2f));
        check.Expect(turned.X < -0.2f && turned.Z > 0.1f,
                     "look share: a positive yaw turns the chest left (as the head's own yaw reads), a positive pitch raises it");
        Vector2 left = UpperBody.LeanTarget(4f, 1f, 0f, 0f, true, UpperBody.Ahead), speedUp = UpperBody.LeanTarget(2f, 0f, 3f, 0f, true, UpperBody.Ahead);
        Vector3 topL = Vector3.Transform(Vector3.UnitZ, Tip(Vector3.UnitX, Vector3.UnitY, left.X, left.Y));
        Vector3 topA = Vector3.Transform(Vector3.UnitZ, Tip(Vector3.UnitX, Vector3.UnitY, speedUp.X, speedUp.Y));
        check.Expect(topL.X < -0.05f && topA.Y > 0.03f, "lean: a left turn tips the top left, speeding up tips it forward");
        UpperBodyLeanCheck.Run(log);
        Vector3 chest = Vector3.Transform(Vector3.UnitY, Tip(Vector3.UnitX, Vector3.UnitY, 20f * MathF.PI / 180f, 0f));
        check.Expect(chest.Z > 0.3f, "aim: a positive pitch (target above) raises the chest's forward");
        Vector2 hx = Vector2.Zero, hv = UpperBody.Launch(-Vector3.UnitY, Vector3.UnitY, Vector3.UnitX, 0.14f);
        float hitPeak = 0f;
        for (int i = 0; i < 120; i++)
        {
            Wobble(ref hx, ref hv, 2f * MathF.PI * 2.5f, 0.4f, dt60);
            Vector3 top = Vector3.Transform(Vector3.UnitZ, Tip(Vector3.UnitX, Vector3.UnitY, hx.X, hx.Y));
            if (i == 5 && !(top.Y < 0f)) hitPeak = -1f;
            if (hitPeak >= 0f) hitPeak = MathF.Max(hitPeak, hx.Length());
        }
        check.Expect(hitPeak > 0.12f && hitPeak < 0.16f && hx.Length() < 0.01f,
                     "flinch: a blow from the front tips the top back, peaks at its magnitude and settles");
        check.Expect(Skating.SelfCheck(), "the combat shuffle is paced by the gap it still has to close over the countdown it has left, and a spent countdown falls back to the measured step");
        check.Expect(SampleCheck(), "clip sampler: a thigh keyed from rest to a quarter turn puts its ankle, half way, where the leg worked by hand puts it, and an unkeyed leg stays at rest");
        check.Expect(GaitClip.SelfCheck(), "gait analysis: a synthetic walk reads its 1.5 units/s stance speed, its travel direction, 60 % contact per foot a half cycle apart and its swing progress; a crawl and a swim are refused as not upright, a float as off the ground and a stand as no stride");
        check.Expect(Settle.SelfCheck(), "stops and turns through the feet: the settle step's arc leaves the ground and lands back on it, a run caught mid-stride steps both feet at once onto their stance spots and holds them there through the fade, the weighted foot does not move through the crossfade and only the other one lifts, a foot left a foot's width from its stance spot takes a second step and one left nearer does not; a standing turn steps round foot by foot, the turning side first, and ends on the stance");
        check.Expect(StrideWarp.SelfCheck(), "stride warp: the pace splits as the square root between rate and stride and the rate takes what the stride cannot, never under half the engine's rate, so a body held to a crawl by a wall keeps stepping; a walk driven from half to twice its pace never slides a planted foot nor jumps a drawn one, and a foot on the ground moves only lifted");
        check.Expect(Legs.FootCheck(), "foot hold: a landed foot keeps its world point and heading; past its hold, its twist or the leg's reach it is let go and steps, lifted, onto the animation; a swing eases its lift-off offset out before it lands");
        check.Expect(Stride.SelfCheck(), "an attachment whose clip runs another length than its body's keeps its own clock, so it never loops at the body's end; one of the body's length takes the body's time less the lead, wrapping only a loop");
        check.Expect(Footfall.SelfCheck(), "a footstep plays once per planted foot, a double within a sprint's gap merged");
        check.Expect(Gait.SelfCheck(), "gait: the acceleration is positive up the ramp, zero in cruise and negative through the ease");
        fixed (byte* a = "pelvis_g\0"u8, b = "Lbicep_g\0"u8, c = "rforearm_g\0"u8, d = "lhand_g\0"u8, e = "lhand\0"u8, g = "Lshoulder_g\0"u8)
            check.Expect(BoneIndex(a, st) == 9 && BoneIndex(b, st) == 13 && BoneIndex(c, st) == 11 && BoneIndex(d, st) == 15
                         && BoneIndex(e, st) == -1 && BoneIndex(g, st) == -1,
                         "the hips and arms match by their _g bone names only");
        check.Expect(Transition.SelfCheck(), "movement changes: the old movement carries on and crossfades into the new one, continuous where it starts, a reversal slows through zero instead of flipping");
        check.Expect(Mass.SelfCheck(), "mass: a start, a stop and the bottom of a drop dip the pelvis and it settles back a little past neutral; steady walking and a steady descent carry no dip; the chest's lean overshoots a step by under a fifth");
        check.Expect(Diagonal.SelfCheck(), "diagonals: the sideways diagonal plays the straight walk or run, turned so it faces the travel; walking back diagonally leads with its back; the hips come round over one step of the gait, without overshoot, and a swapped diagonal is no movement change");
        check.Expect(Legs.SelfCheck(), "leg core: a walk stepped at its own pace on flat ground draws every ankle where it is animated and leaves the pelvis where it is: no correction");
        check.Expect(Legs.PelvisCheck(), "pelvis: a leg reaches a target past its stretch by the drop the leg triangle gives, never past its cap; a long stride's drop comes and goes each step, back up before the next and gone once the stride is");
        Legs.Examples(log);
        check.Expect(Diagonal.LagCheck(), "heading changes: the hips keep their world heading as the facing turns, never past the twist cap, and come round without overshoot; a steady bend trails by a bounded lag");
        check.Expect(PathTurnCheck(), "a walker whose FACING swings round at a waypoint while its travel goes straight on reads no path turn and leans by nothing; a steady curve reads its own rate");
        check.Expect(Follow.SelfCheck(), "follow-through: a turn on the spot swings the arms behind, then they swing through; a stop swings them forward; either settles to a tenth of its swing within 1.2 s, the lag is capped, and an action eases it out; the neck keeps a shake off the head but not the sway, and carries it along past its cap");
        check.Expect(Weight.SelfCheck(), "weight cues: a cruise on a path loads nothing; the engine's ramp and a drive's ease each dip the pelvis by the rate's worth of load and pitch the lean into the travel and none out of it; a drive at full speed carries no cue at all, a body off any path falls back to the measured acceleration, and no cue passes the running stop's");
        string[] stockNodes = ["root", "rthigh_g", "rshin_g", "rfoot_g", "lthigh_g", "lshin_g", "lfoot_g"];
        string[] ownNodes = ["root", "Bip_R_Thigh", "Bip_R_Calf", "Bip_R_Foot", "Bip_L_Thigh", "Bip_L_Calf", "Bip_L_Foot"];
        check.Expect(DbRigCheck(stockNodes, st, out bool legs) && legs, "DB rig: the bones are found by node name in a SceneDb part range, a lifted ankle's IK reads its own writes back through the world chain, a foot turned about the vertical turns where it stands, and the restore puts the animation's values back -- root height and every bone");
        check.Expect(RigMapCheck(out byte[][] mapped), "rig map: a supermodel's row names the limbs, a blank cell names no bone, the appearance names the head, and a chain with no row keeps the stock names");
        check.Expect(DbRigCheck(ownNodes, mapped, out legs) && legs && DbRigCheck(ownNodes, st, out bool unmapped) && !unmapped,
                     "rig map: a skeleton with its own bone names gets foot IK when the map names its legs, and none on the stock names alone");
        check.Expect(GroundAnchorCheck(),
                     "ground anchor: dipping the body moves root children and root-attached equip without sinking a root-attached ground effect below the walkmesh, while a raised floor still lifts it");
        check.Expect(LegsLayoutCheck(), "leg ABI layouts match Rust #[repr(C)] structs");
        log.Info(check.Ok ? "Pose.SelfCheck: passed" : "Pose.SelfCheck: FAILED");
    }

    private static bool LegsLayoutCheck()
    {
        var r = RustHost.AnimLegsLayout();
        LegFrame f = default;
        LegPose p = default;
        LegState s = default;
        int offWalk = (int)Unsafe.ByteOffset(ref Unsafe.As<LegFrame, byte>(ref f), ref Unsafe.As<LegWalk, byte>(ref f.Walk));
        int offFloorR = (int)Unsafe.ByteOffset(ref Unsafe.As<LegFrame, byte>(ref f), ref Unsafe.As<FootFloor, byte>(ref f.FloorR));
        int offYawR = (int)Unsafe.ByteOffset(ref Unsafe.As<LegPose, byte>(ref p), ref Unsafe.As<float, byte>(ref p.YawR));
        int offFootingR = (int)Unsafe.ByteOffset(ref Unsafe.As<LegState, byte>(ref s), ref Unsafe.As<Footing, byte>(ref s.FootingR));
        int offSettleStage = (int)Unsafe.ByteOffset(ref Unsafe.As<LegState, byte>(ref s), ref s.SettleStage);
        int offClimbA = (int)Unsafe.ByteOffset(ref Unsafe.As<LegState, byte>(ref s), ref Unsafe.As<float, byte>(ref s.ClimbA));
        return Unsafe.SizeOf<LegKnobs>() == r.LegKnobsSize
               && Unsafe.SizeOf<FloorSample>() == r.FloorSampleSize
               && Unsafe.SizeOf<FootFloor>() == r.FootFloorSize
               && Unsafe.SizeOf<LegWalk>() == r.LegWalkSize
               && Unsafe.SizeOf<LegFrame>() == r.LegFrameSize
               && Unsafe.SizeOf<StrideWarp.Ahead>() == r.AheadSize
               && Unsafe.SizeOf<LegPose>() == r.LegPoseSize
               && Unsafe.SizeOf<Footing>() == r.FootingSize
               && Unsafe.SizeOf<HoldLimits>() == r.HoldLimitsSize
               && Unsafe.SizeOf<LegState>() == r.LegStateSize
               && Unsafe.SizeOf<FootPlacement.Feet>() == r.FeetSize
               && Unsafe.SizeOf<GaitClipRaw>() == 736
               && Unsafe.SizeOf<RunRate>() == 16
               && offWalk == r.FrameWalkOff
               && offFloorR == r.FrameFloorROff
               && offYawR == r.PoseYawROff
               && offFootingR == r.StateFootingROff
               && offSettleStage == r.StateSettleStageOff
               && offClimbA == r.StateClimbAOff;
    }

    /// <summary>A hand-written rig map row, as the engine's 2DA hands its cells over (bone order, blank as empty),
    /// against hand-written names: what <paramref name="rig"/>, the map's rig for a model whose supermodel has the
    /// row, must match and must not.</summary>
    private static bool RigMapCheck(out byte[][] rig)
    {
        var rows = new Dictionary<string, string[]>(StringComparer.OrdinalIgnoreCase)
        {
            ["cx_pose_skel"] = ["Bip_R_Thigh", "Bip_R_Calf", "Bip_R_Foot", "Bip_L_Thigh", "Bip_L_Calf", "Bip_L_Foot", "Bip_Spine", "", "", "",
                                "", "", "", "", "", ""],
        };
        rig = RigMap.Build(["cx_pose_kid", "CX_POSE_SKEL"], "Wolf_head", rows);
        byte[][] none = RigMap.Build(["cx_pose_kid"], "head_g", rows);
        fixed (byte* thigh = "BIP_R_THIGH\0"u8, foot = "bip_r_foot\0"u8, spine = "bip_spine\0"u8, head = "wolf_head\0"u8, stock = "rthigh_g\0"u8)
            return BoneIndex(thigh, rig) == 0 && BoneIndex(foot, rig) == 2 && BoneIndex(spine, rig) == 6
                   && BoneIndex(head, rig) == 8 && BoneIndex(stock, rig) == -1 && rig[7].Length == 0 && rig[9].Length == 0
                   && BoneIndex(stock, none) == 0 && BoneIndex(thigh, none) == -1;
    }

    /// <summary>A seven-node biped leg rig in a fresh scene-database object, parts built and the object matrix composed:
    /// a root, and per side a thigh at (±0.1, 0, 1) with a shin 0.5 below it (0.02 forward) and a foot 0.5 below that.</summary>
    private static DbId TestRig(string[] names)
    {
        var m = new CX.Alloy.Mdl.ModelDef { Name = "cx_pose_rig", AnimScale = 1f, BMin = new Vector3(-1f), BMax = new Vector3(1f) };
        int[] parent = [-1, 0, 1, 2, 0, 4, 5];
        Vector3[] at = [Vector3.Zero, new(0.1f, 0f, 1f), new(0f, 0.02f, -0.5f), new(0f, 0f, -0.5f),
                        new(-0.1f, 0f, 1f), new(0f, 0.02f, -0.5f), new(0f, 0f, -0.5f)];
        m.Nodes = new CX.Alloy.Mdl.NodeDef[names.Length];
        for (int i = 0; i < names.Length; i++)
        {
            int kids = 0;
            for (int k = 0; k < names.Length; k++) if (parent[k] == i) kids++;
            var c = new int[kids];
            for (int k = 0, j = 0; k < names.Length; k++) if (parent[k] == i) c[j++] = k;
            m.Nodes[i] = new CX.Alloy.Mdl.NodeDef { Name = names[i], Index = i, Parent = parent[i], Children = c,
                                                    Kind = CX.Alloy.Mdl.NodeKind.Dummy, Position = at[i] };
            m.NodeByName[names[i]] = i;
        }
        DbId obj = SceneDb.Objects.Alloc();
        if (obj.IsNull) return obj;
        int o = obj.Index;
        SceneDb.ObjModel[o] = m;
        SceneDb.ObjPos[o] = new Vector3(3f, 4f, 5f);
        SceneDb.ObjRot[o] = Quaternion.CreateFromAxisAngle(Vector3.UnitZ, 0.7f);
        SceneDb.ObjScale[o] = 1f;
        SceneDb.ObjAttachTo[o] = default;
        DbAnim.ObjectCreated(obj);
        if (CX.Alloy.Db.PartTree.Build(obj, m)) DbAnim.PartGetWorld(SceneDb.ObjPartFirst[o], out _, out _);
        else { FreeRig(obj); return default; }
        return obj;
    }

    private static void FreeRig(DbId obj)
    {
        DbAnim.ObjectRetired(obj);
        CX.Alloy.Db.PartTree.Free(obj);
        SceneDb.Objects.Free(obj);
    }

    /// <summary>The cold clip sampler against a leg worked by hand: an animation turning <see cref="TestRig"/>'s right
    /// thigh from rest to 90° about X over 1 s puts the right ankle, at 0.5 s, at (0.1, 0.721249, 0.307035) -- the shin
    /// and foot, 1.0 below the thigh and 0.02 forward, turned 45° -- while the unkeyed left ankle stays at (-0.1, 0.02, 0).</summary>
    private static bool SampleCheck()
    {
        DbId obj = TestRig(["root", "rthigh_g", "rshin_g", "rfoot_g", "lthigh_g", "lshin_g", "lfoot_g"]);
        if (obj.IsNull) return false;
        try
        {
            float h = MathF.Sqrt(0.5f);
            var swing = new CX.Alloy.Mdl.ControllerTrack { Type = CX.Alloy.Mdl.Ctl.Orientation, Columns = 4, Times = [0f, 1f],
                                                           Values = [0f, 0f, 0f, 1f, h, 0f, 0f, h] };
            var anim = new CX.Alloy.Mdl.AnimDef { Name = "cx_swing", Length = 1f, Nodes =
            [
                new CX.Alloy.Mdl.AnimNode { Name = "root" },
                new CX.Alloy.Mdl.AnimNode { Name = "rthigh_g", Parent = 0, Controllers = [swing] },
            ] };
            int first = SceneDb.ObjPartFirst[obj.Index];
            Vector3 r = DbAnim.SampledPos(first + 3, anim, 0.5f, 1f), l = DbAnim.SampledPos(first + 6, anim, 0.5f, 1f);
            return Vector3.Distance(r, new Vector3(0.1f, 0.721249f, 0.307035f)) < 1e-4f
                   && Vector3.Distance(l, new Vector3(-0.1f, 0.02f, 0f)) < 1e-4f;
        }
        finally { FreeRig(obj); }
    }

    /// <summary>The layer over a synthetic SceneDb leg pair (root, then thigh -> shin -> foot each side, named
    /// <paramref name="names"/>) found by <paramref name="rig"/>: what DB mode's step drives, a foot turned 0.5 rad about the
    /// world vertical where it stands. <paramref name="legs"/> says the rig found all six; with fewer there is nothing to
    /// drive, and it passes. Leaves the table as it found it.</summary>
    private static bool DbRigCheck(string[] names, byte[][] rig, out bool legs)
    {
        legs = false;
        DbId obj = TestRig(names);
        if (obj.IsNull) return false;
        int o = obj.Index;
        bool db = PoseRig.Db, ok = false;
        PoseRig.Db = true;
        try
        {
            int first = SceneDb.ObjPartFirst[o];
            Bones b = default;
            PoseRig.FindBones(obj, rig, ref b);
            legs = b.Legs;
            if (!legs) return true;
            IntPtr root = PoseRig.Handle(first);
            ok = PoseRig.Index(b.RFoot) == first + 3 && PoseRig.Index(b.LThigh) == first + 4;
            PoseRig.World(b.RFoot, out Vector3 foot0, out _);
            DbAnim.PartGetWorld(first + 3, out Vector3 composed, out _);
            ok &= Vector3.Distance(foot0, composed) < 1e-4f;
            Slot s = default;
            Save(ref s, root, b);
            s.Root = root;
            Quaternion shin0 = PoseRig.Local(b.RShin);
            PoseRig.TakeWrote();
            PoseRig.SetPos(root, new Vector3(0f, 0f, 0.05f));
            Leg(b.RThigh, b.RShin, b.RFoot, new Vector3(0f, 0f, 0.1f), Vector3.UnitY, Quaternion.Identity);
            PoseRig.World(b.RFoot, out Vector3 foot1, out _);
            ok &= PoseRig.TakeWrote() && MathF.Abs(foot1.Z - foot0.Z - 0.15f) < 2e-3f
                  && Quaternion.Dot(PoseRig.Local(b.RShin), shin0) < 0.9999f;
            PoseRig.World(b.LFoot, out Vector3 left0, out Quaternion turn0);
            Leg(b.LThigh, b.LShin, b.LFoot, Vector3.Zero, Vector3.UnitY, Quaternion.Identity, 0.5f);
            PoseRig.World(b.LFoot, out Vector3 left1, out Quaternion turn1);
            ok &= Vector3.Distance(left0, left1) < 1e-4f
                  && MathF.Abs(Quaternion.Dot(turn1, Quaternion.CreateFromAxisAngle(Vector3.UnitZ, 0.5f) * turn0)) > 0.9999f;
            Restore(ref s, b);
            PoseRig.World(b.RFoot, out Vector3 foot2, out _);
            ok &= Vector3.Distance(foot2, foot0) < 1e-4f && PoseRig.Pos(root) == Vector3.Zero
                  && MathF.Abs(MathF.Abs(Quaternion.Dot(PoseRig.Local(b.RShin), shin0)) - 1f) < 1e-6f;
            return ok;
        }
        finally
        {
            PoseRig.Db = db;
            PoseRig.TakeWrote();
            FreeRig(obj);
        }
    }

    /// <summary>Root-vs-child split over synthetic <see cref="SceneDb"/> objects: flat dips keep a root-attached
    /// ground effect at floor level while moving limbs, root-attached equipment and bone-attached parts together;
    /// a raised floor lifts the ground effect without letting body dips drag it back down.</summary>
    private static bool GroundAnchorCheck()
    {
        DbId body = TestRig(["root", "rthigh_g", "rshin_g", "rfoot_g", "lthigh_g", "lshin_g", "lfoot_g"]);
        DbId fx = TestRig(["root"]);
        DbId cloak = TestRig(["root", "cloak_g"]);
        DbId wing = TestRig(["root"]);
        if (body.IsNull || fx.IsNull || cloak.IsNull || wing.IsNull)
        {
            if (!wing.IsNull) FreeRig(wing);
            if (!cloak.IsNull) FreeRig(cloak);
            if (!fx.IsNull) FreeRig(fx);
            if (!body.IsNull) FreeRig(body);
            return false;
        }
        bool db = PoseRig.Db;
        PoseRig.Db = true;
        try
        {
            int bodyFirst = SceneDb.ObjPartFirst[body.Index];
            SceneDb.SetAttachTo(fx.Index, body);
            SceneDb.SetAttachPart(fx.Index, bodyFirst);
            SceneDb.ObjAttachMode[fx.Index] = SceneDb.AttachNoOrientation;
            SceneDb.SetAttachTo(cloak.Index, body);
            SceneDb.SetAttachPart(cloak.Index, bodyFirst);
            SceneDb.ObjAttachMode[cloak.Index] = 0;
            SceneDb.SetAttachTo(wing.Index, body);
            SceneDb.SetAttachPart(wing.Index, bodyFirst + 1);
            SceneDb.ObjAttachMode[wing.Index] = 0;

            int fxPart = SceneDb.ObjPartFirst[fx.Index];
            int cloakPart = SceneDb.ObjPartFirst[cloak.Index];
            int wingPart = SceneDb.ObjPartFirst[wing.Index];
            DbAnim.PartGetWorld(bodyFirst, out _, out _);
            DbAnim.PartGetWorld(bodyFirst + 3, out Vector3 foot0, out _);
            DbAnim.PartGetWorld(fxPart, out Vector3 fx0, out _);
            DbAnim.PartGetWorld(cloakPart, out Vector3 cloak0, out _);
            DbAnim.PartGetWorld(wingPart, out Vector3 wing0, out _);

            nint* kids = stackalloc nint[8];
            int kc = PoseRig.RootChildren(body, kids, 8);
            bool attachedCloak = PoseRig.AttachedToRoot(cloak, body, 0, 0, out float cloakScale);
            bool ok = kc == 2
                      && kids[0] == PoseRig.Handle(bodyFirst + 1)
                      && kids[1] == PoseRig.Handle(bodyFirst + 4)
                      && attachedCloak
                      && MathF.Abs(cloakScale - 1f) < 1e-4f
                      && !PoseRig.AttachedToRoot(wing, body, 0, 0, out _);
            if (!ok) return false;

            Vector3 kid0Rest = PoseRig.Pos(kids[0]), kid1Rest = PoseRig.Pos(kids[1]);
            nint bodyRoot = PoseRig.Handle(bodyFirst), cloakRoot = PoseRig.Handle(cloakPart);

            // Flat-ground body dip (-0.06 m): root stays at walkmesh (0), limbs + cloak + wing dip -0.06 m.
            PoseRig.SetPos(kids[0], kid0Rest + new Vector3(0f, 0f, -0.06f));
            PoseRig.SetPos(kids[1], kid1Rest + new Vector3(0f, 0f, -0.06f));
            PoseRig.SetPos(cloakRoot, new Vector3(0f, 0f, -0.06f / cloakScale));
            DbAnim.PartGetWorld(bodyFirst + 3, out Vector3 foot1, out _);
            DbAnim.PartGetWorld(fxPart, out Vector3 fx1, out _);
            DbAnim.PartGetWorld(cloakPart, out Vector3 cloak1, out _);
            DbAnim.PartGetWorld(wingPart, out Vector3 wing1, out _);
            ok &= MathF.Abs(fx1.Z - fx0.Z) < 1e-4f
                  && MathF.Abs((foot1.Z - foot0.Z) + 0.06f) < 1e-4f
                  && MathF.Abs((cloak1.Z - cloak0.Z) + 0.06f) < 1e-4f
                  && MathF.Abs((wing1.Z - wing0.Z) + 0.06f) < 1e-4f;

            // Raised floor (+0.15 m) with dip (-0.06 m -> net +0.09 m): root lifts +0.15 m, children dip -0.06 m.
            PoseRig.SetPos(bodyRoot, new Vector3(0f, 0f, 0.15f));
            DbAnim.PartGetWorld(bodyFirst + 3, out Vector3 foot2, out _);
            DbAnim.PartGetWorld(fxPart, out Vector3 fx2, out _);
            DbAnim.PartGetWorld(cloakPart, out Vector3 cloak2, out _);
            DbAnim.PartGetWorld(wingPart, out Vector3 wing2, out _);
            ok &= MathF.Abs((fx2.Z - fx0.Z) - 0.15f) < 1e-4f
                  && MathF.Abs((foot2.Z - foot0.Z) - 0.09f) < 1e-4f
                  && MathF.Abs((cloak2.Z - cloak0.Z) - 0.09f) < 1e-4f
                  && MathF.Abs((wing2.Z - wing0.Z) - 0.09f) < 1e-4f;

            // Clean restore.
            PoseRig.SetPos(bodyRoot, Vector3.Zero);
            PoseRig.SetPos(kids[0], kid0Rest);
            PoseRig.SetPos(kids[1], kid1Rest);
            PoseRig.SetPos(cloakRoot, Vector3.Zero);
            DbAnim.PartGetWorld(bodyFirst + 3, out Vector3 foot3, out _);
            DbAnim.PartGetWorld(fxPart, out Vector3 fx3, out _);
            DbAnim.PartGetWorld(cloakPart, out Vector3 cloak3, out _);
            DbAnim.PartGetWorld(wingPart, out Vector3 wing3, out _);
            ok &= Vector3.Distance(fx3, fx0) < 1e-4f
                  && Vector3.Distance(foot3, foot0) < 1e-4f
                  && Vector3.Distance(cloak3, cloak0) < 1e-4f
                  && Vector3.Distance(wing3, wing0) < 1e-4f;
            return ok;
        }
        finally
        {
            PoseRig.Db = db;
            PoseRig.TakeWrote();
            SceneDb.SetAttachTo(wing.Index, default); SceneDb.SetAttachPart(wing.Index, -1); SceneDb.ObjAttachMode[wing.Index] = 0;
            SceneDb.SetAttachTo(cloak.Index, default); SceneDb.SetAttachPart(cloak.Index, -1); SceneDb.ObjAttachMode[cloak.Index] = 0;
            SceneDb.SetAttachTo(fx.Index, default); SceneDb.SetAttachPart(fx.Index, -1); SceneDb.ObjAttachMode[fx.Index] = 0;
            FreeRig(wing);
            FreeRig(cloak);
            FreeRig(fx);
            FreeRig(body);
        }
    }
}
