using System;
using System.Numerics;
using System.Runtime.InteropServices;

namespace CX.Framework;

[StructLayout(LayoutKind.Sequential)]
internal struct RustP18SkinTailPlan
{
    public byte FillTail, _p0, _p1, _p2;
    public uint FillStart, FillCount;
    public int NextTailSlot;
    public uint NextTailLimit;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustP18WallBudgetPlan
{
    public byte Allowed, Rolled, _p0, _p1, _p2, _p3, _p4, _p5;
    public long NextWindowAt, NextSpent;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustP18StitchPackResult
{
    public uint Written, ClampedIndices;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustP18AnimRampOut
{
    public float Value, Rate;
    public byte Changed, _p0, _p1, _p2;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustP18AnimVisScaleOut
{
    public float Value, Target, Rate;
    public byte Immediate, _p0, _p1, _p2;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustP18AnimRebindOut
{
    public float Time, Prev;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustP18AnimAdvancePhase
{
    public float Prev, Time, Weight, Blend;
    public byte Done, WrapEvent, NeedStartQueued, RemoveAndDone;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustP18AnimWeightRampOut
{
    public float Weight, Blend;
    public byte Crossfaded, EvictOlder, _p0, _p1;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustP18LookAtLimits
{
    public float YawLimit, PitchLimit, MaxDist;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustP18LookAtAnglesOut
{
    public float Yaw, Pitch;
    public byte Valid, _p0, _p1, _p2;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustP18LookAtFadeOut
{
    public float Weight;
    public byte Finished, _p0, _p1, _p2;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustP18BehaviorPoseOut
{
    public Vector3 Pos;
    public Quaternion Rot;
    public byte Changed, _p0, _p1, _p2;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustP18WeaveNormalOut
{
    public byte Changed, OverOneDeg, _p0, _p1;
    public float AngleDeg;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustP18DanglyFadeOut
{
    public float NextLeft, MoveDist;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustP18DynMorphPlan
{
    public int PosFrame, UvFrame;
    public float PosAlpha, UvAlpha;
    public byte LerpPos, LerpUv, _p0, _p1;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustP18RateRankCutoffs
{
    public float Rank1MaxSq, Rank2MaxSq, Rank4MaxSq;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustP18RateStepOut
{
    public float StepDt, NextHeld;
    public byte Action, _p0, _p1, _p2;
}

/// <summary>Phase 18 Slice 2 (<c>alloy_db_anim</c>) thin P/Invoke bridge for Verus-verified <c>DbAnim*</c>
/// animation run queue, pose sampling, look-at, behavior, skin/weave/stitch, dangly/LOD/morph, and event/rate cores.</summary>
public static unsafe partial class RustHost
{
    internal const byte P18RateActRun = 0;
    internal const byte P18RateActDefer = 1;
    internal const byte P18RateActRunChargeOverdue = 2;

    // ---- 1. Pose, Runs, LookAt & Behavior (`cxrs_p18_db_anim_run_*`, `pose_*`, `lookat_*`, `beh_*`) ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern int cxrs_p18_db_anim_run_slot_index(nuint block, nuint k);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern int cxrs_p18_db_anim_run_next_pass(int curFrame);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_anim_run_gates_allow(byte sceneValid, byte sceneAnimOn, uint objFlags);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern int cxrs_p18_db_anim_run_current_index(int* flagsPtr, nuint count);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern int cxrs_p18_db_anim_run_insert_index(int* flagsPtr, nuint count, int newFlags);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_anim_run_is_settled(int* flagsPtr, byte* hasAnimPtr, byte* blendFullPtr, nuint count);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_anim_run_ramp_step(float cur, float target, float rate, float dt, RustP18AnimRampOut* outRamp);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_anim_run_vis_scale_setup(float cur, float scale, float over, RustP18AnimVisScaleOut* outVis);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern float cxrs_p18_db_anim_run_clamp_fade(float fadeTime, float clipLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern float cxrs_p18_db_anim_run_play_init_time(float speed, float clipLen, float fade);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_anim_run_rebind_time(float curTime, float curPrev, float newLen, byte isLoop, RustP18AnimRebindOut* outRebind);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_anim_run_advance_phase1(float time, float rate, float blend, int flags, byte done, float dt, float clipLen, RustP18AnimAdvancePhase* outPhase);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_anim_run_advance_fade_decrement(float blend, float fade, float dt, RustP18AnimAdvancePhase* outPhase);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_anim_run_weight_ramp(float w, float blend, float fade, float dt, byte done, int flags, RustP18AnimWeightRampOut* outRamp);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_anim_pose_controller_holds(nuint n, nuint cols, byte bezier, nuint valuesLen, nuint minCols);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_anim_pose_build_inverse(int* nodeMapPtr, nuint nodeMapLen, int* invOutPtr, nuint invOutLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_anim_pose_control_dispatch(int ctlType, byte partKind);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern float cxrs_p18_db_anim_pose_bezier_f32(float p0, float outT, float p3, float inT, float t);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern float cxrs_p18_db_anim_pose_sample_float(float* timesPtr, nuint timesLen, float* valuesPtr, nuint valuesLen, nuint cols, byte bezier, float t);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_anim_pose_sample_vec3(float* timesPtr, nuint timesLen, float* valuesPtr, nuint valuesLen, nuint cols, byte bezier, float t, Vector3* outVec);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_anim_pose_sample_quat(float* timesPtr, nuint timesLen, float* valuesPtr, nuint valuesLen, nuint cols, byte bezier, float t, Quaternion* outQuat);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern float cxrs_p18_db_anim_pose_blend_scalar(float was, float target, float w);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_anim_pose_blend_vec3(Vector3* was, Vector3* target, float w, Vector3* outVec);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_anim_pose_blend_quat(Quaternion* was, Quaternion* target, float w, Quaternion* outQuat);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_anim_lookat_sanitize_limits(float yawDeg, float pitchDeg, float maxDist, RustP18LookAtLimits* outLim);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern float cxrs_p18_db_anim_lookat_ease(float dt);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_anim_lookat_angles(float dx, float dy, float dz, RustP18LookAtAnglesOut* outAng);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_anim_lookat_step_rot(Quaternion* curRot, float yawDeg, float pitchDeg, float yawLim, float pitchLim, float ease, Quaternion* outRot);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_anim_lookat_fade_step(float weight, float dt, RustP18LookAtFadeOut* outFade);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_anim_beh_is_attach_family(int kind);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_anim_beh_is_cross_scene_attach(int kind);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_anim_beh_depth_ok(int depth);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_anim_beh_navigate_step(Vector3* pos, Quaternion* rot, float yawRate, float pitchRate, float forward, float strafe, float dt, RustP18BehaviorPoseOut* outPose);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_anim_beh_on_a_stick_step(Vector3* cam, Vector3* tgt, float height, float stick, float gain, float pitch, int mode, Vector3* dir, float dt, RustP18BehaviorPoseOut* outPose);

    internal static int P18DbAnimNextPass(int curFrame) => cxrs_p18_db_anim_run_next_pass(curFrame);

    internal static bool P18DbAnimGatesAllow(bool sceneValid, bool sceneAnimOn, uint objFlags)
        => cxrs_p18_db_anim_run_gates_allow(sceneValid ? (byte)1 : (byte)0, sceneAnimOn ? (byte)1 : (byte)0, objFlags) != 0;

    internal static RustP18AnimRampOut P18DbAnimRampStep(float cur, float target, float rate, float dt)
    {
        RustP18AnimRampOut r = default;
        cxrs_p18_db_anim_run_ramp_step(cur, target, rate, dt, &r);
        return r;
    }

    internal static RustP18AnimVisScaleOut P18DbAnimVisScaleSetup(float cur, float scale, float over)
    {
        RustP18AnimVisScaleOut r = default;
        cxrs_p18_db_anim_run_vis_scale_setup(cur, scale, over, &r);
        return r;
    }

    internal static float P18DbAnimClampFade(float fadeTime, float clipLen)
        => cxrs_p18_db_anim_run_clamp_fade(fadeTime, clipLen);

    internal static float P18DbAnimPlayInitTime(float speed, float clipLen, float fade)
        => cxrs_p18_db_anim_run_play_init_time(speed, clipLen, fade);

    internal static RustP18AnimRebindOut P18DbAnimRebindTime(float curTime, float curPrev, float newLen, bool isLoop)
    {
        RustP18AnimRebindOut r = default;
        cxrs_p18_db_anim_run_rebind_time(curTime, curPrev, newLen, isLoop ? (byte)1 : (byte)0, &r);
        return r;
    }

    internal static RustP18AnimAdvancePhase P18DbAnimAdvancePhase1(float time, float rate, float blend, int flags, byte done, float dt, float clipLen)
    {
        RustP18AnimAdvancePhase r = default;
        cxrs_p18_db_anim_run_advance_phase1(time, rate, blend, flags, done, dt, clipLen, &r);
        return r;
    }

    internal static RustP18AnimAdvancePhase P18DbAnimAdvanceFadeDecrement(float blend, float fade, float dt)
    {
        RustP18AnimAdvancePhase r = default;
        cxrs_p18_db_anim_run_advance_fade_decrement(blend, fade, dt, &r);
        return r;
    }

    internal static RustP18AnimWeightRampOut P18DbAnimWeightRamp(float w, float blend, float fade, float dt, byte done, int flags)
    {
        RustP18AnimWeightRampOut r = default;
        cxrs_p18_db_anim_run_weight_ramp(w, blend, fade, dt, done, flags, &r);
        return r;
    }

    internal static bool P18DbAnimControllerHolds(int n, int cols, bool bezier, int valuesLen, int minCols)
        => n >= 0 && cols >= 0 && valuesLen >= 0 && minCols >= 0
        && cxrs_p18_db_anim_pose_controller_holds((nuint)n, (nuint)cols, bezier ? (byte)1 : (byte)0, (nuint)valuesLen, (nuint)minCols) != 0;

    internal static void P18DbAnimBuildInverse(ReadOnlySpan<int> nodeMap, Span<int> invOut)
    {
        fixed (int* mp = nodeMap)
        fixed (int* ip = invOut)
            cxrs_p18_db_anim_pose_build_inverse(mp, (nuint)nodeMap.Length, ip, (nuint)invOut.Length);
    }

    internal static float P18DbAnimBezier(float p0, float outT, float p3, float inT, float t)
        => cxrs_p18_db_anim_pose_bezier_f32(p0, outT, p3, inT, t);

    internal static float P18DbAnimBlendScalar(float was, float target, float w)
        => cxrs_p18_db_anim_pose_blend_scalar(was, target, w);

    internal static Vector3 P18DbAnimBlendVec3(Vector3 was, Vector3 target, float w)
    {
        Vector3 r = default;
        cxrs_p18_db_anim_pose_blend_vec3(&was, &target, w, &r);
        return r;
    }

    internal static Quaternion P18DbAnimBlendQuat(Quaternion was, Quaternion target, float w)
    {
        Quaternion r = default;
        cxrs_p18_db_anim_pose_blend_quat(&was, &target, w, &r);
        return r;
    }

    internal static RustP18LookAtLimits P18DbAnimLookAtLimits(float yawDeg, float pitchDeg, float maxDist)
    {
        RustP18LookAtLimits r = default;
        cxrs_p18_db_anim_lookat_sanitize_limits(yawDeg, pitchDeg, maxDist, &r);
        return r;
    }

    internal static float P18DbAnimLookAtEase(float dt) => cxrs_p18_db_anim_lookat_ease(dt);

    internal static bool P18DbAnimLookAtAngles(Vector3 d, out float yaw, out float pitch)
    {
        RustP18LookAtAnglesOut r = default;
        if (cxrs_p18_db_anim_lookat_angles(d.X, d.Y, d.Z, &r) == 0 || r.Valid == 0)
        {
            yaw = 0f; pitch = 0f;
            return false;
        }
        yaw = r.Yaw; pitch = r.Pitch;
        return true;
    }

    internal static Quaternion P18DbAnimLookAtStepRot(Quaternion curRot, float yawDeg, float pitchDeg, float yawLim, float pitchLim, float ease)
    {
        Quaternion r = default;
        cxrs_p18_db_anim_lookat_step_rot(&curRot, yawDeg, pitchDeg, yawLim, pitchLim, ease, &r);
        return r;
    }

    internal static RustP18LookAtFadeOut P18DbAnimLookAtFadeStep(float weight, float dt)
    {
        RustP18LookAtFadeOut r = default;
        cxrs_p18_db_anim_lookat_fade_step(weight, dt, &r);
        return r;
    }

    internal static bool P18DbAnimBehIsAttachFamily(int kind) => cxrs_p18_db_anim_beh_is_attach_family(kind) != 0;

    internal static bool P18DbAnimBehIsCrossSceneAttach(int kind) => cxrs_p18_db_anim_beh_is_cross_scene_attach(kind) != 0;

    internal static RustP18BehaviorPoseOut P18DbAnimBehNavigate(Vector3 pos, Quaternion rot, float yawRate, float pitchRate, float forward, float strafe, float dt)
    {
        RustP18BehaviorPoseOut r = default;
        cxrs_p18_db_anim_beh_navigate_step(&pos, &rot, yawRate, pitchRate, forward, strafe, dt, &r);
        return r;
    }

    internal static RustP18BehaviorPoseOut P18DbAnimBehOnAStick(Vector3 cam, Vector3 tgt, float height, float stick, float gain, float pitch, int mode, Vector3 dir, float dt)
    {
        RustP18BehaviorPoseOut r = default;
        cxrs_p18_db_anim_beh_on_a_stick_step(&cam, &tgt, height, stick, gain, pitch, mode, &dir, dt, &r);
        return r;
    }

    // ---- 2. Weave, Skin, SkinNames & Stitch (`cxrs_p18_db_anim_skin_*`, `stitch_*`, `weave_*`) ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern int cxrs_p18_db_anim_skin_slot_count(int* mapPtr, nuint mapLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern int cxrs_p18_db_anim_skin_palette_limit(int slots);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern int cxrs_p18_db_anim_skin_part_bone_slot(int partBoneBase);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern int cxrs_p18_db_anim_skin_bone_base_from_slot(int slot);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_anim_skin_palette_tail_plan(uint limit, int slot, byte freshSlot, int tailSlot, uint tailLimit, RustP18SkinTailPlan* outPlan);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_anim_skin_build_slot_nodes(int* mapPtr, nuint mapLen, int* outPtr, nuint outLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern int cxrs_p18_db_anim_skin_map_node(int* mapPtr, nuint mapLen, int slot);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_anim_skin_name_is_root(byte* namePtr, nuint nameLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_anim_skin_name_eq_ci(byte* aPtr, nuint aLen, byte* bPtr, nuint bLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern ulong cxrs_p18_db_anim_skin_name_hash_ci(byte* namePtr, nuint nameLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_anim_skin_store_affine(Matrix4x4* src, Matrix4x4* outMat);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_anim_stitch_can_accept(nuint partCount, nuint vertCount);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern uint cxrs_p18_db_anim_stitch_part_mask_bit(nuint partIdx);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern uint cxrs_p18_db_anim_stitch_pair_key(nuint a, nuint b);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern long cxrs_p18_db_anim_stitch_cell_key_i64(int ix, int iy, int iz);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern long cxrs_p18_db_anim_stitch_cell_key_f32(float px, float py, float pz, float dx, float dy, float dz);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_anim_stitch_slot_budget_can_add(nuint currentCount);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_anim_stitch_pack_bone_indices(ushort* idxPtr, nuint idxLen, uint* outPtr, nuint outLen, RustP18StitchPackResult* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern int cxrs_p18_db_anim_weave_normalize_influences(Vector4* weights, ushort* boneIndices4, int* bonePartsPtr, nuint bonePartsLen, byte validNameMask, ushort* outSlots4, float* outWeights4);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_anim_weave_matrix_near(Matrix4x4* a, Matrix4x4* b);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_anim_weave_normal_changed(Vector3* nv, Vector3* nAvg, RustP18WeaveNormalOut* outNrm);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_anim_weave_reortho_tangent(Vector3* nLocal, Vector4* tAuth, Vector4* outTan);

    internal static int P18DbAnimSkinSlotCount(ReadOnlySpan<int> map)
    {
        fixed (int* p = map)
            return cxrs_p18_db_anim_skin_slot_count(p, (nuint)map.Length);
    }

    internal static int P18DbAnimSkinPaletteLimit(int slots) => cxrs_p18_db_anim_skin_palette_limit(slots);

    internal static RustP18SkinTailPlan P18DbAnimSkinTailPlan(int limit, int slot, bool freshSlot, int tailSlot, int tailLimit)
    {
        RustP18SkinTailPlan p = default;
        cxrs_p18_db_anim_skin_palette_tail_plan(
            (uint)Math.Max(0, limit), slot, freshSlot ? (byte)1 : (byte)0,
            tailSlot, (uint)Math.Max(0, tailLimit), &p);
        return p;
    }

    internal static void P18DbAnimSkinBuildSlotNodes(ReadOnlySpan<int> map, Span<int> outNodes)
    {
        fixed (int* mp = map)
        fixed (int* op = outNodes)
            cxrs_p18_db_anim_skin_build_slot_nodes(mp, (nuint)map.Length, op, (nuint)outNodes.Length);
    }

    internal static int P18DbAnimSkinMapNode(ReadOnlySpan<int> map, int slot)
    {
        fixed (int* p = map)
            return cxrs_p18_db_anim_skin_map_node(p, (nuint)map.Length, slot);
    }

    internal static Matrix4x4 P18DbAnimSkinStoreAffine(in Matrix4x4 w)
    {
        Matrix4x4 src = w, dst = default;
        cxrs_p18_db_anim_skin_store_affine(&src, &dst);
        return dst;
    }

    internal static long P18DbAnimStitchCellKey(Vector3 p, float dx, float dy, float dz)
        => cxrs_p18_db_anim_stitch_cell_key_f32(p.X, p.Y, p.Z, dx, dy, dz);

    internal static uint P18DbAnimStitchPairKey(int a, int b)
        => (a >= 0 && b >= 0) ? cxrs_p18_db_anim_stitch_pair_key((nuint)a, (nuint)b) : uint.MaxValue;

    internal static RustP18StitchPackResult P18DbAnimStitchPackBones(ReadOnlySpan<ushort> indices, Span<uint> outPacked)
    {
        RustP18StitchPackResult r = default;
        fixed (ushort* ip = indices)
        fixed (uint* op = outPacked)
            cxrs_p18_db_anim_stitch_pack_bone_indices(ip, (nuint)indices.Length, op, (nuint)outPacked.Length, &r);
        return r;
    }

    internal static bool P18DbAnimWeaveMatrixNear(in Matrix4x4 a, in Matrix4x4 b)
    {
        Matrix4x4 ma = a, mb = b;
        return cxrs_p18_db_anim_weave_matrix_near(&ma, &mb) != 0;
    }

    internal static RustP18WeaveNormalOut P18DbAnimWeaveNormalChanged(Vector3 nv, Vector3 nAvg)
    {
        RustP18WeaveNormalOut r = default;
        cxrs_p18_db_anim_weave_normal_changed(&nv, &nAvg, &r);
        return r;
    }

    internal static Vector4 P18DbAnimWeaveReorthoTangent(Vector3 nLocal, Vector4 tAuth)
    {
        Vector4 r = default;
        cxrs_p18_db_anim_weave_reortho_tangent(&nLocal, &tAuth, &r);
        return r;
    }

    // ---- 3. Dangly, LOD, ViewGate & Dyn (`cxrs_p18_db_anim_dangly_*`, `lod_*`, `viewgate_*`, `dyn_*`) ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_anim_dangly_choose_path(byte cls, byte hasRig, byte autoMotion, byte kindOn, byte skinning, byte posed);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern int cxrs_p18_db_anim_dangly_cell_for(int bones);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern int cxrs_p18_db_anim_dangly_cell_class(nuint cell);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern float cxrs_p18_db_anim_dangly_reach(byte isShear, float arm, float cone, float* jointCapsPtr, nuint jointCapsLen, float cage);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_anim_dangly_posed_check(Quaternion* partRot, Quaternion* restRot, Vector3* partPos, Vector3* restPos);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_anim_dangly_near_rest(Vector3* curPtr, nuint curLen, Vector3* restPtr, nuint restLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_anim_dangly_fade_step(float left, float dt, Vector3* excessPtr, nuint excessLen, Vector3* dstPtr, nuint dstLen, RustP18DanglyFadeOut* outFade);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_anim_dangly_mean_wind(byte windy, byte interior, float baseX, float baseY, float breeze, float clock, float speedPerUnit, Vector3* outWind);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern uint cxrs_p18_db_anim_dangly_body_hash_mix(uint h, uint v);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_anim_dangly_wall_source_ok(byte isModel, byte visible, byte isCreature, byte attached, byte classification);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_anim_dangly_wall_budget_check(long now, long windowAt, long spent, long windowTicks, long budgetTicks, RustP18WallBudgetPlan* outPlan);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_anim_dangly_wall_pose_held(Matrix4x4* a, Matrix4x4* b);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_anim_dangly_sphere_touches(Vector4* s, Vector3* lo, Vector3* hi);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_anim_dangly_part_box_touches(Vector3* bmin, Vector3* bmax, Matrix4x4* w, Vector3* lo, Vector3* hi);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_anim_lod_levels(byte hasLevel1, byte hasLevel2);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_anim_lod_clamp(int want, byte levels, byte enabled);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern int cxrs_p18_db_anim_lod_choose(float d2, float near, float far, int cur, byte enabled, float scaleFactor, float hyst, byte hasAlternate);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern float cxrs_p18_db_anim_viewgate_sun_run(float longestShadow, float radius, float sunZ);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern ulong cxrs_p18_db_anim_dyn_splitmix64(ulong z);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern nuint cxrs_p18_db_anim_dyn_next_list_cap(nuint cur, nuint maxParts);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_anim_dyn_morph_plan(float t, float period, int vf, int tf, RustP18DynMorphPlan* outPlan);

    internal static byte P18DbAnimDanglyChoosePath(byte cls, bool hasRig, bool autoMotion, bool kindOn, bool skinning, bool posed)
        => cxrs_p18_db_anim_dangly_choose_path(
            cls, hasRig ? (byte)1 : (byte)0, autoMotion ? (byte)1 : (byte)0,
            kindOn ? (byte)1 : (byte)0, skinning ? (byte)1 : (byte)0, posed ? (byte)1 : (byte)0);

    internal static int P18DbAnimDanglyCellFor(int bones) => cxrs_p18_db_anim_dangly_cell_for(bones);

    internal static float P18DbAnimDanglyReach(bool isShear, float arm, float cone, ReadOnlySpan<float> jointCaps, float cage)
    {
        fixed (float* cp = jointCaps)
            return cxrs_p18_db_anim_dangly_reach(isShear ? (byte)1 : (byte)0, arm, cone, cp, (nuint)jointCaps.Length, cage);
    }

    internal static bool P18DbAnimDanglyPosedCheck(Quaternion partRot, Quaternion restRot, Vector3 partPos, Vector3 restPos)
        => cxrs_p18_db_anim_dangly_posed_check(&partRot, &restRot, &partPos, &restPos) != 0;

    internal static bool P18DbAnimDanglyNearRest(ReadOnlySpan<Vector3> cur, ReadOnlySpan<Vector3> rest)
    {
        fixed (Vector3* cp = cur)
        fixed (Vector3* rp = rest)
            return cxrs_p18_db_anim_dangly_near_rest(cp, (nuint)cur.Length, rp, (nuint)rest.Length) != 0;
    }

    internal static RustP18DanglyFadeOut P18DbAnimDanglyFadeStep(float left, float dt, ReadOnlySpan<Vector3> excess, Span<Vector3> dst)
    {
        RustP18DanglyFadeOut r = default;
        fixed (Vector3* ep = excess)
        fixed (Vector3* dp = dst)
            cxrs_p18_db_anim_dangly_fade_step(left, dt, ep, (nuint)excess.Length, dp, (nuint)dst.Length, &r);
        return r;
    }

    internal static Vector3 P18DbAnimDanglyMeanWind(bool windy, bool interior, float baseX, float baseY, float breeze, float clock, float speedPerUnit)
    {
        Vector3 r = default;
        cxrs_p18_db_anim_dangly_mean_wind(windy ? (byte)1 : (byte)0, interior ? (byte)1 : (byte)0, baseX, baseY, breeze, clock, speedPerUnit, &r);
        return r;
    }

    internal static uint P18DbAnimDanglyBodyHashMix(uint h, uint v) => cxrs_p18_db_anim_dangly_body_hash_mix(h, v);

    internal static bool P18DbAnimDanglyWallSourceOk(bool isModel, bool visible, bool isCreature, bool attached, byte cls)
        => cxrs_p18_db_anim_dangly_wall_source_ok(
            isModel ? (byte)1 : (byte)0, visible ? (byte)1 : (byte)0,
            isCreature ? (byte)1 : (byte)0, attached ? (byte)1 : (byte)0, cls) != 0;

    internal static RustP18WallBudgetPlan P18DbAnimDanglyWallBudgetCheck(long now, long windowAt, long spent, long windowTicks, long budgetTicks)
    {
        RustP18WallBudgetPlan r = default;
        cxrs_p18_db_anim_dangly_wall_budget_check(now, windowAt, spent, windowTicks, budgetTicks, &r);
        return r;
    }

    internal static bool P18DbAnimDanglyWallPoseHeld(in Matrix4x4 a, in Matrix4x4 b)
    {
        Matrix4x4 ma = a, mb = b;
        return cxrs_p18_db_anim_dangly_wall_pose_held(&ma, &mb) != 0;
    }

    internal static bool P18DbAnimDanglySphereTouches(Vector4 s, Vector3 lo, Vector3 hi)
        => cxrs_p18_db_anim_dangly_sphere_touches(&s, &lo, &hi) != 0;

    internal static bool P18DbAnimDanglyPartBoxTouches(Vector3 bmin, Vector3 bmax, in Matrix4x4 w, Vector3 lo, Vector3 hi)
    {
        Matrix4x4 mw = w;
        return cxrs_p18_db_anim_dangly_part_box_touches(&bmin, &bmax, &mw, &lo, &hi) != 0;
    }

    internal static byte P18DbAnimLodLevels(bool hasLevel1, bool hasLevel2)
        => cxrs_p18_db_anim_lod_levels(hasLevel1 ? (byte)1 : (byte)0, hasLevel2 ? (byte)1 : (byte)0);

    internal static byte P18DbAnimLodClamp(int want, byte levels, bool enabled)
        => cxrs_p18_db_anim_lod_clamp(want, levels, enabled ? (byte)1 : (byte)0);

    internal static int P18DbAnimLodChoose(float d2, float near, float far, int cur, bool enabled, float scaleFactor, float hyst, bool hasAlternate)
        => cxrs_p18_db_anim_lod_choose(d2, near, far, cur, enabled ? (byte)1 : (byte)0, scaleFactor, hyst, hasAlternate ? (byte)1 : (byte)0);

    internal static float P18DbAnimViewGateSunRun(float longestShadow, float radius, float sunZ)
        => cxrs_p18_db_anim_viewgate_sun_run(longestShadow, radius, sunZ);

    internal static ulong P18DbAnimDynSplitMix64(ulong z) => cxrs_p18_db_anim_dyn_splitmix64(z);

    internal static RustP18DynMorphPlan P18DbAnimDynMorphPlan(float t, float period, int vf, int tf)
    {
        RustP18DynMorphPlan r = default;
        cxrs_p18_db_anim_dyn_morph_plan(t, period, vf, tf, &r);
        return r;
    }

    // ---- 4. Events, Rate & Census (`cxrs_p18_db_anim_event_*`, `rate_*`, `census_*`) ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_anim_event_depth_ok(int depth);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_anim_event_names_can_intern(nuint count);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern nuint cxrs_p18_db_anim_event_name_clamp_len(nuint len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern nuint cxrs_p18_db_anim_event_collect_window(float* timesPtr, nuint timesLen, float from, float to, byte reverse, uint* outPtr, nuint outCap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern uint cxrs_p18_db_anim_rate_stride(int band);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_anim_rate_phase_due(int pass, int rootIdx, int band);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_anim_rate_rests_dangly(byte rateOn, byte band);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern float cxrs_p18_db_anim_rate_crowd_scale(int activeCreatures);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_anim_rate_compute_rank_cutoffs(float* distSqPtr, nuint len, RustP18RateRankCutoffs* outCuts);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern int cxrs_p18_db_anim_rate_choose_band3(float dist, float near, float far, int cur);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern int cxrs_p18_db_anim_rate_choose_band4(float dist, float near, float far, float veryFar, int cur);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern int cxrs_p18_db_anim_rate_choose_rank_band(float distSq, float r1, float r2, float r4, int cur);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern int cxrs_p18_db_anim_rate_choose_effective_band(float dist, float near, float far, float veryFar, float rankDistSq, float r1, float r2, float r4, byte isCreature, byte isPlayer, int cur);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_anim_rate_step_time(float dt, float held, int band, int due, int pass, int rootIdx, byte overdueSamePass, int overdueFlushes, RustP18RateStepOut* outStep);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern int cxrs_p18_db_anim_census_cause_index(int cause);

    internal static bool P18DbAnimEventDepthOk(int depth) => cxrs_p18_db_anim_event_depth_ok(depth) != 0;

    internal static int P18DbAnimEventCollectWindow(ReadOnlySpan<float> times, float from, float to, bool reverse, Span<uint> outIndices)
    {
        fixed (float* tp = times)
        fixed (uint* op = outIndices)
            return unchecked((int)cxrs_p18_db_anim_event_collect_window(tp, (nuint)times.Length, from, to, reverse ? (byte)1 : (byte)0, op, (nuint)outIndices.Length));
    }

    internal static float P18DbAnimRateCrowdScale(int activeCreatures) => cxrs_p18_db_anim_rate_crowd_scale(activeCreatures);

    internal static RustP18RateRankCutoffs P18DbAnimRateComputeRankCutoffs(Span<float> distSq)
    {
        RustP18RateRankCutoffs r = default;
        fixed (float* dp = distSq)
            cxrs_p18_db_anim_rate_compute_rank_cutoffs(dp, (nuint)distSq.Length, &r);
        return r;
    }

    internal static int P18DbAnimRateChooseBand3(float dist, float near, float far, int cur)
        => cxrs_p18_db_anim_rate_choose_band3(dist, near, far, cur);

    internal static int P18DbAnimRateChooseBand4(float dist, float near, float far, float veryFar, int cur)
        => cxrs_p18_db_anim_rate_choose_band4(dist, near, far, veryFar, cur);

    internal static int P18DbAnimRateChooseRankBand(float distSq, float r1, float r2, float r4, int cur)
        => cxrs_p18_db_anim_rate_choose_rank_band(distSq, r1, r2, r4, cur);

    internal static int P18DbAnimRateChooseEffectiveBand(
        float dist, float near, float far, float veryFar,
        float rankDistSq, float r1, float r2, float r4,
        bool isCreature, bool isPlayer, int cur)
        => cxrs_p18_db_anim_rate_choose_effective_band(
            dist, near, far, veryFar, rankDistSq, r1, r2, r4,
            isCreature ? (byte)1 : (byte)0, isPlayer ? (byte)1 : (byte)0, cur);

    internal static RustP18RateStepOut P18DbAnimRateStepTime(
        float dt, float held, int band, int due, int pass, int rootIdx, bool overdueSamePass, int overdueFlushes)
    {
        RustP18RateStepOut r = default;
        cxrs_p18_db_anim_rate_step_time(dt, held, band, due, pass, rootIdx, overdueSamePass ? (byte)1 : (byte)0, overdueFlushes, &r);
        return r;
    }

    internal static bool P18DbAnimRateRestsDangly(bool rateOn, byte band)
        => cxrs_p18_db_anim_rate_rests_dangly(rateOn ? (byte)1 : (byte)0, band) != 0;
}
