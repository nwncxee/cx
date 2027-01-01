using System;
using System.Numerics;
using System.Runtime.InteropServices;

namespace CX.Framework;

[StructLayout(LayoutKind.Sequential)]
internal struct RustP18StitchPackResult
{
    public uint Written, ClampedIndices;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustP18AnimVisScaleOut
{
    public float Value, Target, Rate;
    public byte Immediate, _p0, _p1, _p2;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustP18LookAtAnglesOut
{
    public float Yaw, Pitch;
    public byte Valid, _p0, _p1, _p2;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustP18BehaviorPoseOut
{
    public Vector3 Pos;
    public Quaternion Rot;
    public byte Changed, _p0, _p1, _p2;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustP18RateRankCutoffs
{
    public float Rank1MaxSq, Rank2MaxSq, Rank4MaxSq;
}

/// <summary>Phase 18 Slice 2 (<c>alloy_db_anim</c>) thin P/Invoke bridge for Verus-verified <c>DbAnim*</c>
/// animation run queue, look-at, behavior, stitch, LOD, and event/rate cores.</summary>
public static unsafe partial class RustHost
{
    // ---- 1. Pose, Runs, LookAt & Behavior (`cxrs_p18_db_anim_run_*`, `pose_*`, `lookat_*`, `beh_*`) ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_anim_run_vis_scale_setup(float cur, float scale, float over, RustP18AnimVisScaleOut* outVis);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_anim_lookat_angles(float dx, float dy, float dz, RustP18LookAtAnglesOut* outAng);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_anim_beh_is_attach_family(int kind);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_anim_beh_is_cross_scene_attach(int kind);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_anim_beh_navigate_step(Vector3* pos, Quaternion* rot, float yawRate, float pitchRate, float forward, float strafe, float dt, RustP18BehaviorPoseOut* outPose);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_anim_beh_on_a_stick_step(Vector3* cam, Vector3* tgt, float height, float stick, float gain, float pitch, int mode, Vector3* dir, float dt, RustP18BehaviorPoseOut* outPose);

    internal static RustP18AnimVisScaleOut P18DbAnimVisScaleSetup(float cur, float scale, float over)
    {
        RustP18AnimVisScaleOut r = default;
        cxrs_p18_db_anim_run_vis_scale_setup(cur, scale, over, &r);
        return r;
    }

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

    // ---- 2. Stitch (`cxrs_p18_db_anim_stitch_pack_bone_indices`) ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_anim_stitch_pack_bone_indices(ushort* idxPtr, nuint idxLen, uint* outPtr, nuint outLen, RustP18StitchPackResult* outRes);

    internal static RustP18StitchPackResult P18DbAnimStitchPackBones(ReadOnlySpan<ushort> indices, Span<uint> outPacked)
    {
        RustP18StitchPackResult r = default;
        fixed (ushort* ip = indices)
        fixed (uint* op = outPacked)
            cxrs_p18_db_anim_stitch_pack_bone_indices(ip, (nuint)indices.Length, op, (nuint)outPacked.Length, &r);
        return r;
    }

    // ---- 3. LOD & Dyn (`cxrs_p18_db_anim_lod_*`, `dyn_*`) ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_anim_lod_levels(byte hasLevel1, byte hasLevel2);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern ulong cxrs_p18_db_anim_dyn_splitmix64(ulong z);

    internal static byte P18DbAnimLodLevels(bool hasLevel1, bool hasLevel2)
        => cxrs_p18_db_anim_lod_levels(hasLevel1 ? (byte)1 : (byte)0, hasLevel2 ? (byte)1 : (byte)0);

    internal static ulong P18DbAnimDynSplitMix64(ulong z) => cxrs_p18_db_anim_dyn_splitmix64(z);

    // ---- 4. Events, Rate & Census (`cxrs_p18_db_anim_event_*`, `rate_*`, `census_*`) ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_anim_event_depth_ok(int depth);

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

    internal static bool P18DbAnimEventDepthOk(int depth) => cxrs_p18_db_anim_event_depth_ok(depth) != 0;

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
}
