using System;
using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;

namespace CX.Framework;

/// <summary>Frustum plane matching `cx_core::alloy::renderer_scene::SceneCullPlane` (16 bytes).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustSceneCullPlane
{
    public float Nx, Ny, Nz, Offset;
}

/// <summary>Axis-aligned box matching `cx_core::alloy::renderer_scene::SceneBox` (24 bytes).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustSceneBox
{
    public float MinX, MinY, MinZ, MaxX, MaxY, MaxZ;
}

/// <summary>Bounding sphere matching `cx_core::alloy::renderer_scene::SceneSphere` (16 bytes).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustSceneSphere
{
    public float Cx, Cy, Cz, Radius;
}

/// <summary>Rolling audit slice matching `cx_core::alloy::renderer_scene::SceneAuditSliceOut`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustSceneAuditSliceOut
{
    public int From;
    public int To;
    public int NextAt;
    private int _p0;
}

/// <summary>Ownership slot allocation/free step matching `cx_core::alloy::renderer_scene::SceneSlotAllocOut`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustSceneSlotAllocOut
{
    public int Slot;
    public int NewOwnCount;
    public int NewFreeCount;
    public int NewFreeAvail;
    public int NewOwnLive;
    public int SwappedFrom;
    public byte Ok;
    private byte _p0, _p1, _p2;
}

/// <summary>Handle probe outcome matching `cx_core::alloy::renderer_scene::SceneHandleProbeOut`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustSceneHandleProbeOut
{
    public byte Found;
    private byte _p0, _p1, _p2;
    public int Hit;
    public int Free;
}

/// <summary>Handle generation invalidation matching `cx_core::alloy::renderer_scene::SceneHandleGenOut`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustSceneHandleGenOut
{
    public byte Valid;
    private byte _p0, _p1, _p2;
    public uint NewGen;
}

/// <summary>Two-tier matrix motion + teleport outcome matching `cx_core::alloy::renderer_scene::SceneMoveLevelsOut`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustSceneMoveLevelsOut
{
    public byte CasterMoved;
    public byte MoverMoved;
    public byte Teleported;
    public byte NonFinite;
}

/// <summary>Bone cell bounds and bitmask matching `cx_core::alloy::renderer_scene::SceneBoneCellOut`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustSceneBoneCellOut
{
    public int Slot;
    public int Off;
    public int Len;
    public byte Valid;
    private byte _p0, _p1, _p2;
    public ulong CellMask;
}

/// <summary>Previous-frame bone coherence masks matching `cx_core::alloy::renderer_scene::SceneBonePublishOut`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustSceneBonePublishOut
{
    public ulong DiffMask;
    public ulong ChangedMask;
    public ulong CarryMask;
    public ulong NeedSecondMask;
    public byte AnyWrite;
    private byte _p0, _p1, _p2;
    private int _p3;
}

/// <summary>Arvo world-box transform and diff matching `cx_core::alloy::renderer_scene::SceneWorldBoxOut`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustSceneWorldBoxOut
{
    public RustSceneBox BoxOut;
    public byte Changed;
    public byte StaticMoved;
    public byte ValidModelBox;
    private byte _p0;
}

/// <summary>Caster route classification matching `cx_core::alloy::renderer_scene::SceneCasterEvalOut`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustSceneCasterEvalOut
{
    public byte CanCast;
    public byte Opaque;
    public byte Blended;
    public byte Faded;
    public byte EnvAlpha;
    public byte Skinned;
    public byte Coverage;
    private byte _p0;
}

/// <summary>Sanitized mover sphere matching `cx_core::alloy::renderer_scene::SceneMoverSphereOut`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustSceneMoverSphereOut
{
    public float Cx, Cy, Cz, R;
    public byte Degenerate;
    private byte _p0, _p1, _p2;
}

/// <summary>Sky texture/PBR masks and partitioned record slot matching `cx_core::alloy::renderer_scene::SceneSkyMasksOut`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustSceneSkyMasksOut
{
    public int TexMask;
    public int PbrMask;
    public int Srec;
    public byte Valid;
    private byte _p0, _p1, _p2;
}

/// <summary>EnvMap step transition matching `cx_core::alloy::renderer_scene::SceneEnvMapStepOut`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustSceneEnvMapStepOut
{
    public byte Action;
    public byte NextOnFallback;
    public byte NextMissing;
    public byte NextDirty;
}

/// <summary>Texture retire/zero-handle scan summary matching `cx_core::alloy::renderer_scene::SceneRetireScanOut`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustSceneRetireScanOut
{
    public byte Matched;
    private byte _p0, _p1, _p2;
    public int MatchCount;
    public int ZeroedCount;
}

/// <summary>Texture name swap scan summary matching `cx_core::alloy::renderer_scene::SceneSwapScanOut`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustSceneSwapScanOut
{
    public int SwappedCount;
    public byte Overflow;
    private byte _p0, _p1, _p2;
}

/// <summary>Static/dynamic order merge summary matching `cx_core::alloy::renderer_scene::SceneOrderMergeOut`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustSceneOrderMergeOut
{
    public int OrderCount;
    public int DynCount;
}

/// <summary>2D float vector matching `cx_core::alloy::renderer_scene::SceneVec2Out`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustSceneVec2Out
{
    public float X, Y;
}

/// <summary>3D float vector matching `cx_core::alloy::renderer_scene::SceneVec3Out`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustSceneVec3Out
{
    public float X, Y, Z;
}

public static unsafe partial class RustHost
{
    private const int P19SceneGateRowBytes = 32;
    private const int P19SceneBoxBytes = 24;
    private const int P19SceneSphereBytes = 16;
    private const int P19ScenePlaneBytes = 16;
    private const int P19SceneBoneMatrices = 64;

    // =======================================================================
    // 1. Slot Masks, Ownership Table, Order Sort & Bulk Scans
    // =======================================================================

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern uint cxrs_p19_scene_slot_bit(int s);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern uint cxrs_p19_scene_pal_slot_bit(int k);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern uint cxrs_p19_scene_compose_slot_mask(
        uint mapBits05, byte env, byte ao, byte noShadow, uint palBits03,
        uint silhouette, byte noSnow, byte noWet, byte border);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern uint cxrs_p19_scene_toggle_env_slot(uint slots, byte env);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern int cxrs_p19_scene_clamp_slot_mask_f32(int raw);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern int cxrs_p19_scene_next_record_own_cap(int ownCount, int currentCap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern int cxrs_p19_scene_sky_record_slot(int recOwnCap, int skyN);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p19_scene_alloc_slot_step(
        int ownCount, int freeCount, int freeAvail, int ownLive,
        int* freeSlots, nuint freeSlotsLen, RustSceneSlotAllocOut* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p19_scene_free_slot_step(
        int slot, int ownCount, int freeCount, int ownLive,
        int* freeSlots, nuint freeSlotsLen, RustSceneSlotAllocOut* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern ulong cxrs_p19_scene_pack_order_key(
        int slot, byte cls, int wash, int sortKey, int featPrim, int texKey);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p19_scene_radix_sort_order_keys(
        ulong* keysA, ulong* keysB, nuint live, ulong diff, byte full64);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p19_scene_merge_static_and_dyn_order(
        ulong* staticKeys, nuint staticN, ulong* dynKeys, nuint dynN,
        int* order, nuint orderLen, int* orderRank, nuint rankLen,
        int* dynList, nuint dynListLen, int* clsCount, int* clsStart, int* clsEnd,
        RustSceneOrderMergeOut* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p19_scene_ascii_name_eq_64(
        byte* rec, nuint recLen, byte* name, nuint nameLen);

    // =======================================================================
    // 2. Open-Addressed Handle Table, Generation & Bulk Scans
    // =======================================================================

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern int cxrs_p19_scene_handle_slot(int tid);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p19_scene_handle_probe(
        int* hTid, nuint len, int tid, RustSceneHandleProbeOut* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern ulong cxrs_p19_scene_handle_drop(
        int* hTid, ulong* hVal, nuint len, int tid);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern uint cxrs_p19_scene_handle_gen_advance(uint curGen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p19_scene_handle_gen_is_valid(uint slotGen, uint handleGen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p19_scene_handle_gen_invalidate(
        uint slotGen, uint priorHandleGen, RustSceneHandleGenOut* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p19_scene_scan_swap_tids(
        nuint ownCount, int oldName, int newName,
        int* recTid, nuint recTidLen, int* recTidS, nuint recTidSLen,
        byte* recSwapped, nuint recSwappedLen, int* swapSlots, nuint swapSlotsLen,
        nuint swapN, byte overflow, RustSceneSwapScanOut* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p19_scene_scan_retire_tids(
        nuint ownCount, int* names, nuint namesLen,
        int* recTid, nuint recTidLen, int* recTidS, nuint recTidSLen,
        byte* gates, nuint gatesLen, int* recTexStamp, nuint stampLen,
        RustSceneRetireScanOut* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p19_scene_scan_zero_handles(
        nuint ownCount, uint* handles, nuint handlesLen,
        uint* dTexH, nuint dTexHLen, byte* gates, nuint gatesLen,
        int* recTexStamp, nuint stampLen, int* outDirtySlots, nuint dirtyCap,
        RustSceneRetireScanOut* outRes);

    // =======================================================================
    // 3. Route, Visibility, Casters, DbStage, DbPass, DbSky, EnvMap
    // =======================================================================

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern int cxrs_p19_scene_vis_verdict(byte full, byte drifted);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p19_scene_audit_slice(int count, int at, RustSceneAuditSliceOut* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p19_scene_has_valid_box(RustSceneBox* b);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p19_scene_box_in_frustum(RustSceneCullPlane* planes, RustSceneBox* b, float slack);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p19_scene_sphere_in_frustum(RustSceneCullPlane* planes, RustSceneSphere* s, float extra);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p19_scene_vis_drifted(
        float eyeX, float eyeY, float eyeZ, RustSceneCullPlane* passPlanes, RustSceneCullPlane* visPlanes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p19_scene_route_wanted(
        byte fullPoll, byte frustumOk, int recEpoch,
        byte* gate, RustSceneSphere* sphere, RustSceneCullPlane* planes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p19_scene_sort_visible(
        int* vis, int* tmp, nuint n, int* orderRank, nuint rankLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern nuint cxrs_p19_scene_cut_visible_classes(
        int* vis, nuint n, int* orderRank, nuint rankLen, int* clsEnd, int* visStart, int* visEnd);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern nuint cxrs_p19_scene_sort_cut_mark_visible(
        int* vis, int* tmp, nuint n, int* orderRank, nuint rankLen,
        int* clsEnd, int* visStart, int* visEnd, int* visMark, nuint markLen, int markGen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern nuint cxrs_p19_scene_trim_visible_batch(
        int* vis, nuint from, nuint n, RustSceneCullPlane* planes, float slack,
        RustSceneBox* boxes, nuint boxesLen, RustSceneSphere* spheres, nuint spheresLen,
        byte* oMx, nuint mxLen, int* oDbPart, nuint partLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p19_scene_world_box_transform_diff(
        RustSceneBox* modelBox, float* mat, RustSceneBox* prevBox, byte isTileOrStatic,
        RustSceneWorldBoxOut* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern int cxrs_p19_scene_rec_why_from_flags(
        byte modelMoved, byte prevDiff, byte dissolveDiff, byte alphaDiff,
        byte ambDiff, byte difDiff, byte emiDiff, byte slotsDiff,
        byte featDiff, byte stale, byte revealMoved, byte wetMoved);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern int cxrs_p19_scene_caster_vao_id(byte isDb, int arenaFmt, int oVao);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p19_scene_is_arena_vao(int vao);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern int cxrs_p19_scene_caster_content_eligible(
        byte hasDeferred, byte isForwardOnly, byte cuts, byte setsAlpha,
        byte ownDepth, byte hasCastProg0, byte hasCastProg1, byte blended, int feat);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p19_scene_caster_classify(
        byte triLive, byte cls, byte castOk, byte castFaded, int slotMask, int bone,
        byte a2c, byte hasCovSource, int contentFeat, byte checkCastOk, RustSceneCasterEvalOut* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p19_scene_slot_rec_moved(int recMovedAt, int recFrame, int frameSeq);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p19_scene_slot_dangly_moving(byte isDangly, int movedAt, int frameSeq);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p19_scene_dangly_accumulate(float* acc, float dist, float still);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p19_scene_mover_sphere_sanitize(
        RustSceneSphere* s, RustSceneMoverSphereOut* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern float cxrs_p19_scene_caster_frame_radius(float r, float slack);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p19_scene_sky_unit_masks(
        uint* unitNames, int recOwnCap, int skyN, RustSceneSkyMasksOut* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern long cxrs_p19_scene_sky_state_key(uint sceneVal, int validSlots, int roles, byte skyOff);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p19_scene_sky_park_offset(
        float fx, float fy, float fz, float ox, float oy, float oz, RustSceneVec3Out* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p19_scene_select_pass_wind(
        byte owned, float baseX, float baseY, float areaX, float areaY, RustSceneVec2Out* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p19_scene_envmap_copy_resref(byte* src, nuint srcLen, byte* dst);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern int cxrs_p19_scene_envmap_resref_len(byte* buf);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p19_scene_envmap_same_resref(byte* a, byte* b);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p19_scene_envmap_step_decision(
        byte armed, byte dirty, byte missing, byte onFallback, byte texFinal, byte wantedEmpty,
        RustSceneEnvMapStepOut* outRes);

    // =======================================================================
    // 4. Bones & Motion
    // =======================================================================

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern int cxrs_p19_scene_next_bone_cap(int want, int curCap, int initCap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern int cxrs_p19_scene_bone_offset_floats(int slot);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern int cxrs_p19_scene_bone_slot_from_index(int boneIdx, int boneSlots);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p19_scene_bone_cell_range(
        int at, int count, int stageLen, RustSceneBoneCellOut* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern int cxrs_p19_scene_bone_bit_words(int cap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern int cxrs_p19_scene_next_dangly_prev_cap(int curUsed, int addVerts, int curCap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern int cxrs_p19_scene_alloc_bone_slot_pop_free(ulong* freeBits, nuint wordsLen, int boneTop);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p19_scene_palette_moved(uint* now, uint* prev);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p19_scene_copy_bone_mask(uint* dst, uint* src, ulong mask);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p19_scene_bone_publish_slot(
        uint* now, uint* prev, uint* dstPrev, uint* dstCurr,
        byte isFresh, byte rolled, byte catchup, ulong seedMask, ulong pendingSecond,
        RustSceneBonePublishOut* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p19_scene_matrix_moved(float* a, float* b, float step);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p19_scene_move_levels(float* was, float* now, RustSceneMoveLevelsOut* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p19_scene_mover_joins(
        int cls, byte ownDepth, byte ownVertex, byte hosted, byte blendDepth);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p19_scene_mover_depth_kind(int cls, byte ownCoverage);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p19_scene_slot_mover_now(
        int mvMovedAt, int frameSeq, byte posed, byte poseMoved, byte dangly, byte hasMx);

    // =======================================================================
    // 5. Managed Wrappers (`P19Scene*`)
    // =======================================================================

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static int P19SceneSlotBit(int s) => (int)cxrs_p19_scene_slot_bit(s);

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static int P19ScenePalSlotBit(int k) => (int)cxrs_p19_scene_pal_slot_bit(k);

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static int P19SceneToggleEnvSlot(int slots, bool env)
        => (int)cxrs_p19_scene_toggle_env_slot((uint)slots, env ? (byte)1 : (byte)0);

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static int P19SceneClampSlotMaskF32(int raw) => cxrs_p19_scene_clamp_slot_mask_f32(raw);

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static int P19SceneNextRecordOwnCap(int ownCount, int currentCap)
        => cxrs_p19_scene_next_record_own_cap(ownCount, currentCap);

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static int P19SceneSkyRecordSlot(int recOwnCap, int skyN)
        => cxrs_p19_scene_sky_record_slot(recOwnCap, skyN);

    internal static RustSceneSlotAllocOut P19SceneAllocSlotStep(
        int ownCount, int freeCount, int freeAvail, int ownLive, Span<int> freeSlots)
    {
        RustSceneSlotAllocOut res = default;
        fixed (int* p = freeSlots)
            cxrs_p19_scene_alloc_slot_step(ownCount, freeCount, freeAvail, ownLive, p, (nuint)freeSlots.Length, &res);
        return res;
    }

    internal static RustSceneSlotAllocOut P19SceneFreeSlotStep(
        int slot, int ownCount, int freeCount, int ownLive, Span<int> freeSlots)
    {
        RustSceneSlotAllocOut res = default;
        fixed (int* p = freeSlots)
            cxrs_p19_scene_free_slot_step(slot, ownCount, freeCount, ownLive, p, (nuint)freeSlots.Length, &res);
        return res;
    }

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static ulong P19ScenePackOrderKey(int slot, byte cls, int wash, int sortKey, int featPrim, int texKey)
        => cxrs_p19_scene_pack_order_key(slot, cls, wash, sortKey, featPrim, texKey);

    internal static bool P19SceneRadixSortOrderKeys(Span<ulong> keysA, Span<ulong> keysB, int live, ulong diff, bool full64)
    {
        if (live <= 1) return false;
        fixed (ulong* pa = keysA)
        fixed (ulong* pb = keysB)
            return cxrs_p19_scene_radix_sort_order_keys(pa, pb, (nuint)live, diff, full64 ? (byte)1 : (byte)0) == 1;
    }

    internal static RustSceneOrderMergeOut P19SceneMergeStaticAndDynOrder(
        ReadOnlySpan<ulong> staticKeys, ReadOnlySpan<ulong> dynKeys,
        Span<int> order, Span<int> orderRank, Span<int> dynList,
        ReadOnlySpan<int> clsCount, Span<int> clsStart, Span<int> clsEnd)
    {
        RustSceneOrderMergeOut res = default;
        fixed (ulong* ps = staticKeys)
        fixed (ulong* pd = dynKeys)
        fixed (int* po = order)
        fixed (int* pr = orderRank)
        fixed (int* pl = dynList)
        fixed (int* pcc = clsCount)
        fixed (int* pcs = clsStart)
        fixed (int* pce = clsEnd)
            cxrs_p19_scene_merge_static_and_dyn_order(
                ps, (nuint)staticKeys.Length, pd, (nuint)dynKeys.Length,
                po, (nuint)order.Length, pr, (nuint)orderRank.Length,
                pl, (nuint)dynList.Length, pcc, pcs, pce, &res);
        return res;
    }

    internal static bool P19SceneAsciiNameEq64(byte* rec, string name)
    {
        if (rec == null || name.Length >= 64) return false;
        Span<byte> buf = stackalloc byte[64];
        for (int i = 0; i < name.Length; i++) buf[i] = (byte)name[i];
        fixed (byte* pn = buf)
            return cxrs_p19_scene_ascii_name_eq_64(rec, 64, pn, (nuint)name.Length) != 0;
    }

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static int P19SceneHandleSlot(int tid) => cxrs_p19_scene_handle_slot(tid);

    internal static RustSceneHandleProbeOut P19SceneHandleProbe(ReadOnlySpan<int> hTid, int tid)
    {
        RustSceneHandleProbeOut res = default;
        fixed (int* p = hTid)
            cxrs_p19_scene_handle_probe(p, (nuint)hTid.Length, tid, &res);
        return res;
    }

    internal static ulong P19SceneHandleDrop(Span<int> hTid, Span<ulong> hVal, int tid)
    {
        fixed (int* pt = hTid)
        fixed (ulong* pv = hVal)
            return cxrs_p19_scene_handle_drop(pt, pv, (nuint)hTid.Length, tid);
    }

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static uint P19SceneHandleGenAdvance(uint curGen) => cxrs_p19_scene_handle_gen_advance(curGen);

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static bool P19SceneHandleGenIsValid(uint slotGen, uint handleGen)
        => cxrs_p19_scene_handle_gen_is_valid(slotGen, handleGen) != 0;

    internal static RustSceneSwapScanOut P19SceneScanSwapTids(
        int ownCount, int oldName, int newName,
        Span<int> recTid, Span<int> recTidS, Span<bool> recSwapped,
        Span<int> swapSlots, int swapN, bool overflow)
    {
        RustSceneSwapScanOut res = default;
        if (ownCount <= 0) return new RustSceneSwapScanOut { SwappedCount = swapN, Overflow = overflow ? (byte)1 : (byte)0 };
        Span<byte> swappedBytes = MemoryMarshal.Cast<bool, byte>(recSwapped);
        fixed (int* prt = recTid)
        fixed (int* prts = recTidS)
        fixed (byte* psw = swappedBytes)
        fixed (int* pss = swapSlots)
            cxrs_p19_scene_scan_swap_tids(
                (nuint)ownCount, oldName, newName,
                prt, (nuint)recTid.Length, prts, (nuint)recTidS.Length,
                psw, (nuint)swappedBytes.Length, pss, (nuint)swapSlots.Length,
                (nuint)Math.Max(0, swapN), overflow ? (byte)1 : (byte)0, &res);
        return res;
    }

    internal static RustSceneRetireScanOut P19SceneScanRetireTids(
        int ownCount, ReadOnlySpan<int> names,
        ReadOnlySpan<int> recTid, ReadOnlySpan<int> recTidS,
        Span<byte> gateBytes, Span<int> recTexStamp)
    {
        RustSceneRetireScanOut res = default;
        if (ownCount <= 0 || names.IsEmpty) return res;
        fixed (int* pn = names)
        fixed (int* prt = recTid)
        fixed (int* prts = recTidS)
        fixed (byte* pg = gateBytes)
        fixed (int* pst = recTexStamp)
            cxrs_p19_scene_scan_retire_tids(
                (nuint)ownCount, pn, (nuint)names.Length,
                prt, (nuint)recTid.Length, prts, (nuint)recTidS.Length,
                pg, (nuint)(gateBytes.Length / P19SceneGateRowBytes),
                pst, (nuint)recTexStamp.Length, &res);
        return res;
    }

    internal static RustSceneRetireScanOut P19SceneScanZeroHandles(
        int ownCount, ReadOnlySpan<uint> handles,
        Span<uint> dTexHFlat, Span<byte> gateBytes, Span<int> recTexStamp,
        Span<int> outDirtySlots)
    {
        RustSceneRetireScanOut res = default;
        if (ownCount <= 0 || handles.IsEmpty) return res;
        fixed (uint* ph = handles)
        fixed (uint* pdt = dTexHFlat)
        fixed (byte* pg = gateBytes)
        fixed (int* pst = recTexStamp)
        fixed (int* pds = outDirtySlots)
            cxrs_p19_scene_scan_zero_handles(
                (nuint)ownCount, ph, (nuint)handles.Length,
                pdt, (nuint)dTexHFlat.Length,
                pg, (nuint)(gateBytes.Length / P19SceneGateRowBytes),
                pst, (nuint)recTexStamp.Length,
                pds, (nuint)outDirtySlots.Length, &res);
        return res;
    }

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static int P19SceneVisVerdict(bool full, bool drifted)
        => cxrs_p19_scene_vis_verdict(full ? (byte)1 : (byte)0, drifted ? (byte)1 : (byte)0);

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static RustSceneAuditSliceOut P19SceneAuditSlice(int count, int at)
    {
        RustSceneAuditSliceOut res = default;
        cxrs_p19_scene_audit_slice(count, at, &res);
        return res;
    }

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static bool P19SceneHasValidBox(ReadOnlySpan<byte> boxBytes)
    {
        if (boxBytes.Length < P19SceneBoxBytes) return false;
        fixed (byte* pb = boxBytes)
            return cxrs_p19_scene_has_valid_box((RustSceneBox*)pb) != 0;
    }

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static bool P19SceneSphereInFrustum(ReadOnlySpan<byte> planesBytes, ReadOnlySpan<byte> sphereBytes, float extra)
    {
        if (planesBytes.Length < 6 * P19ScenePlaneBytes || sphereBytes.Length < P19SceneSphereBytes) return true;
        fixed (byte* pp = planesBytes)
        fixed (byte* ps = sphereBytes)
            return cxrs_p19_scene_sphere_in_frustum((RustSceneCullPlane*)pp, (RustSceneSphere*)ps, extra) != 0;
    }

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static bool P19SceneVisDrifted(Vector3 eye, ReadOnlySpan<byte> passPlanesBytes, ReadOnlySpan<byte> visPlanesBytes)
    {
        if (passPlanesBytes.Length < 6 * P19ScenePlaneBytes || visPlanesBytes.Length < 6 * P19ScenePlaneBytes) return true;
        fixed (byte* pp = passPlanesBytes)
        fixed (byte* vp = visPlanesBytes)
            return cxrs_p19_scene_vis_drifted(eye.X, eye.Y, eye.Z, (RustSceneCullPlane*)pp, (RustSceneCullPlane*)vp) != 0;
    }

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static byte P19SceneRouteWanted(
        bool fullPoll, bool frustumOk, int recEpoch,
        ReadOnlySpan<byte> gateBytes, ReadOnlySpan<byte> sphereBytes, ReadOnlySpan<byte> planesBytes)
    {
        if (gateBytes.Length < P19SceneGateRowBytes || sphereBytes.Length < P19SceneSphereBytes || planesBytes.Length < 6 * P19ScenePlaneBytes)
            return 1;
        fixed (byte* pg = gateBytes)
        fixed (byte* ps = sphereBytes)
        fixed (byte* pp = planesBytes)
            return cxrs_p19_scene_route_wanted(
                fullPoll ? (byte)1 : (byte)0, frustumOk ? (byte)1 : (byte)0, recEpoch,
                pg, (RustSceneSphere*)ps, (RustSceneCullPlane*)pp);
    }

    internal static void P19SceneSortVisible(Span<int> vis, Span<int> tmp, int n, ReadOnlySpan<int> orderRank)
    {
        if (n <= 1) return;
        fixed (int* pv = vis)
        fixed (int* pt = tmp)
        fixed (int* pr = orderRank)
            cxrs_p19_scene_sort_visible(pv, pt, (nuint)n, pr, (nuint)orderRank.Length);
    }

    internal static int P19SceneCutVisibleClasses(
        ReadOnlySpan<int> vis, int n, ReadOnlySpan<int> orderRank,
        ReadOnlySpan<int> clsEnd, Span<int> visStart, Span<int> visEnd)
    {
        fixed (int* pv = vis)
        fixed (int* pr = orderRank)
        fixed (int* pce = clsEnd)
        fixed (int* pvs = visStart)
        fixed (int* pve = visEnd)
            return (int)cxrs_p19_scene_cut_visible_classes(pv, (nuint)Math.Max(0, n), pr, (nuint)orderRank.Length, pce, pvs, pve);
    }

    internal static int P19SceneSortCutAndMarkVisible(
        Span<int> vis, Span<int> tmp, int n, ReadOnlySpan<int> orderRank,
        ReadOnlySpan<int> clsEnd, Span<int> visStart, Span<int> visEnd,
        Span<int> visMark, int markGen)
    {
        fixed (int* pv = vis)
        fixed (int* pt = tmp)
        fixed (int* pr = orderRank)
        fixed (int* pce = clsEnd)
        fixed (int* pvs = visStart)
        fixed (int* pve = visEnd)
        fixed (int* pvm = visMark)
            return (int)cxrs_p19_scene_sort_cut_mark_visible(
                pv, pt, (nuint)Math.Max(0, n), pr, (nuint)orderRank.Length,
                pce, pvs, pve, pvm, (nuint)visMark.Length, markGen);
    }

    internal static int P19SceneTrimVisibleBatch(
        Span<int> vis, int from, int n, ReadOnlySpan<byte> planesBytes, float slack,
        ReadOnlySpan<byte> boxesBytes, ReadOnlySpan<byte> spheresBytes,
        ReadOnlySpan<bool> oMx, ReadOnlySpan<int> oDbPart)
    {
        if (from >= n || n <= 0 || planesBytes.Length < 6 * P19ScenePlaneBytes) return n;
        ReadOnlySpan<byte> mxBytes = MemoryMarshal.Cast<bool, byte>(oMx);
        fixed (int* pv = vis)
        fixed (byte* pp = planesBytes)
        fixed (byte* pb = boxesBytes)
        fixed (byte* ps = spheresBytes)
        fixed (byte* pmx = mxBytes)
        fixed (int* ppt = oDbPart)
            return (int)cxrs_p19_scene_trim_visible_batch(
                pv, (nuint)Math.Max(0, from), (nuint)n, (RustSceneCullPlane*)pp, slack,
                (RustSceneBox*)pb, (nuint)(boxesBytes.Length / P19SceneBoxBytes),
                (RustSceneSphere*)ps, (nuint)(spheresBytes.Length / P19SceneSphereBytes),
                pmx, (nuint)mxBytes.Length, ppt, (nuint)oDbPart.Length);
    }

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static RustSceneWorldBoxOut P19SceneWorldBoxTransformDiff(
        ReadOnlySpan<byte> modelBoxBytes, in Matrix4x4 mat, ReadOnlySpan<byte> prevBoxBytes, bool isTileOrStatic)
    {
        RustSceneWorldBoxOut res = default;
        if (modelBoxBytes.Length < P19SceneBoxBytes || prevBoxBytes.Length < P19SceneBoxBytes) return res;
        fixed (byte* pmb = modelBoxBytes)
        fixed (byte* ppb = prevBoxBytes)
        fixed (Matrix4x4* pm = &mat)
            cxrs_p19_scene_world_box_transform_diff(
                (RustSceneBox*)pmb, (float*)pm, (RustSceneBox*)ppb,
                isTileOrStatic ? (byte)1 : (byte)0, &res);
        return res;
    }

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static int P19SceneRecWhyFromFlags(
        bool modelMoved, bool prevDiff, bool dissolveDiff, bool alphaDiff,
        bool ambDiff, bool difDiff, bool emiDiff, bool slotsDiff,
        bool featDiff, bool stale, bool revealMoved, bool wetMoved)
        => cxrs_p19_scene_rec_why_from_flags(
            modelMoved ? (byte)1 : (byte)0, prevDiff ? (byte)1 : (byte)0,
            dissolveDiff ? (byte)1 : (byte)0, alphaDiff ? (byte)1 : (byte)0,
            ambDiff ? (byte)1 : (byte)0, difDiff ? (byte)1 : (byte)0,
            emiDiff ? (byte)1 : (byte)0, slotsDiff ? (byte)1 : (byte)0,
            featDiff ? (byte)1 : (byte)0, stale ? (byte)1 : (byte)0,
            revealMoved ? (byte)1 : (byte)0, wetMoved ? (byte)1 : (byte)0);

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static int P19SceneCasterVaoId(bool isDb, int arenaFmt, int oVao)
        => cxrs_p19_scene_caster_vao_id(isDb ? (byte)1 : (byte)0, arenaFmt, oVao);

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static bool P19SceneIsArenaVao(int vao) => cxrs_p19_scene_is_arena_vao(vao) != 0;

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static int P19SceneCasterContentEligible(
        bool hasDeferred, bool isForwardOnly, bool cuts, bool setsAlpha,
        bool ownDepth, bool hasCastProg0, bool hasCastProg1, bool blended, int feat)
        => cxrs_p19_scene_caster_content_eligible(
            hasDeferred ? (byte)1 : (byte)0, isForwardOnly ? (byte)1 : (byte)0,
            cuts ? (byte)1 : (byte)0, setsAlpha ? (byte)1 : (byte)0,
            ownDepth ? (byte)1 : (byte)0, hasCastProg0 ? (byte)1 : (byte)0,
            hasCastProg1 ? (byte)1 : (byte)0, blended ? (byte)1 : (byte)0, feat);

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static RustSceneCasterEvalOut P19SceneCasterClassify(
        bool triLive, byte cls, bool castOk, bool castFaded, int slotMask, int bone,
        bool a2c, bool hasCovSource, int contentFeat, bool checkCastOk)
    {
        RustSceneCasterEvalOut res = default;
        cxrs_p19_scene_caster_classify(
            triLive ? (byte)1 : (byte)0, cls, castOk ? (byte)1 : (byte)0, castFaded ? (byte)1 : (byte)0,
            slotMask, bone, a2c ? (byte)1 : (byte)0, hasCovSource ? (byte)1 : (byte)0,
            contentFeat, checkCastOk ? (byte)1 : (byte)0, &res);
        return res;
    }

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static bool P19SceneSlotRecMoved(int recMovedAt, int recFrame, int frameSeq)
        => cxrs_p19_scene_slot_rec_moved(recMovedAt, recFrame, frameSeq) != 0;

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static bool P19SceneSlotDanglyMoving(bool isDangly, int movedAt, int frameSeq)
        => cxrs_p19_scene_slot_dangly_moving(isDangly ? (byte)1 : (byte)0, movedAt, frameSeq) != 0;

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static bool P19SceneDanglyAccumulate(ref float acc, float dist, float still)
    {
        fixed (float* pa = &acc)
            return cxrs_p19_scene_dangly_accumulate(pa, dist, still) != 0;
    }

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static RustSceneMoverSphereOut P19SceneMoverSphereSanitize(ReadOnlySpan<byte> sphereBytes)
    {
        RustSceneMoverSphereOut res = default;
        if (sphereBytes.Length < P19SceneSphereBytes) return res;
        fixed (byte* ps = sphereBytes)
            cxrs_p19_scene_mover_sphere_sanitize((RustSceneSphere*)ps, &res);
        return res;
    }

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static float P19SceneCasterFrameRadius(float r, float slack)
        => cxrs_p19_scene_caster_frame_radius(r, slack);

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static RustSceneSkyMasksOut P19SceneSkyUnitMasks(ReadOnlySpan<uint> unitNames, int recOwnCap, int skyN)
    {
        RustSceneSkyMasksOut res = default;
        if (unitNames.Length < 11) return res;
        fixed (uint* pu = unitNames)
            cxrs_p19_scene_sky_unit_masks(pu, recOwnCap, skyN, &res);
        return res;
    }

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static long P19SceneSkyStateKey(uint sceneVal, int validSlots, int roles, bool skyOff)
        => cxrs_p19_scene_sky_state_key(sceneVal, validSlots, roles, skyOff ? (byte)1 : (byte)0);

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static Vector3 P19SceneSkyParkOffset(Vector3 focus, Vector3 objPos)
    {
        RustSceneVec3Out res = default;
        cxrs_p19_scene_sky_park_offset(focus.X, focus.Y, focus.Z, objPos.X, objPos.Y, objPos.Z, &res);
        return new Vector3(res.X, res.Y, res.Z);
    }

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static Vector2 P19SceneSelectPassWind(bool owned, Vector2 baseWind, Vector2 areaWind)
    {
        RustSceneVec2Out res = default;
        cxrs_p19_scene_select_pass_wind(
            owned ? (byte)1 : (byte)0, baseWind.X, baseWind.Y, areaWind.X, areaWind.Y, &res);
        return new Vector2(res.X, res.Y);
    }

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static void P19SceneEnvMapCopyResref(byte* src, int srcLen, byte* dst)
        => cxrs_p19_scene_envmap_copy_resref(src, src != null && srcLen > 0 ? (nuint)srcLen : 0, dst);

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static int P19SceneEnvMapResrefLen(byte* buf) => cxrs_p19_scene_envmap_resref_len(buf);

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static bool P19SceneEnvMapSameResref(byte* a, byte* b)
        => cxrs_p19_scene_envmap_same_resref(a, b) != 0;

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static RustSceneEnvMapStepOut P19SceneEnvMapStepDecision(
        bool armed, bool dirty, bool missing, bool onFallback, bool texFinal, bool wantedEmpty)
    {
        RustSceneEnvMapStepOut res = default;
        cxrs_p19_scene_envmap_step_decision(
            armed ? (byte)1 : (byte)0, dirty ? (byte)1 : (byte)0,
            missing ? (byte)1 : (byte)0, onFallback ? (byte)1 : (byte)0,
            texFinal ? (byte)1 : (byte)0, wantedEmpty ? (byte)1 : (byte)0, &res);
        return res;
    }

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static int P19SceneNextBoneCap(int want, int curCap, int initCap)
        => cxrs_p19_scene_next_bone_cap(want, curCap, initCap);

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static int P19SceneBoneOffsetFloats(int slot) => cxrs_p19_scene_bone_offset_floats(slot);

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static int P19SceneBoneSlotFromIndex(int boneIdx, int boneSlots)
        => cxrs_p19_scene_bone_slot_from_index(boneIdx, boneSlots);

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static RustSceneBoneCellOut P19SceneBoneCellRange(int at, int count, int stageLen)
    {
        RustSceneBoneCellOut res = default;
        cxrs_p19_scene_bone_cell_range(at, count, stageLen, &res);
        return res;
    }

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static int P19SceneBoneBitWords(int cap) => cxrs_p19_scene_bone_bit_words(cap);

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static int P19SceneNextDanglyPrevCap(int curUsed, int addVerts, int curCap)
        => cxrs_p19_scene_next_dangly_prev_cap(curUsed, addVerts, curCap);

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static int P19SceneAllocBoneSlotPopFree(Span<ulong> freeBits, int boneTop)
    {
        fixed (ulong* p = freeBits)
            return cxrs_p19_scene_alloc_bone_slot_pop_free(p, (nuint)freeBits.Length, boneTop);
    }

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static bool P19ScenePaletteMoved(ReadOnlySpan<Matrix4x4> now, ReadOnlySpan<Matrix4x4> prev)
    {
        if (now.Length < P19SceneBoneMatrices || prev.Length < P19SceneBoneMatrices) return false;
        fixed (Matrix4x4* pn = now)
        fixed (Matrix4x4* pp = prev)
            return cxrs_p19_scene_palette_moved((uint*)pn, (uint*)pp) != 0;
    }

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static void P19SceneCopyBoneMask(Span<Matrix4x4> dst, ReadOnlySpan<Matrix4x4> src, ulong mask)
    {
        if (dst.Length < P19SceneBoneMatrices || src.Length < P19SceneBoneMatrices || mask == 0) return;
        fixed (Matrix4x4* pd = dst)
        fixed (Matrix4x4* ps = src)
            cxrs_p19_scene_copy_bone_mask((uint*)pd, (uint*)ps, mask);
    }

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static RustSceneBonePublishOut P19SceneBonePublishSlot(
        ReadOnlySpan<Matrix4x4> now, Span<Matrix4x4> prev, Span<Matrix4x4> dstPrev, Span<Matrix4x4> dstCurr,
        bool isFresh, bool rolled, bool catchup, ulong seedMask, ulong pendingSecond)
    {
        RustSceneBonePublishOut res = default;
        if (now.Length < P19SceneBoneMatrices || prev.Length < P19SceneBoneMatrices
            || dstPrev.Length < P19SceneBoneMatrices || dstCurr.Length < P19SceneBoneMatrices)
            return res;
        fixed (Matrix4x4* pn = now)
        fixed (Matrix4x4* pp = prev)
        fixed (Matrix4x4* pdp = dstPrev)
        fixed (Matrix4x4* pdc = dstCurr)
            cxrs_p19_scene_bone_publish_slot(
                (uint*)pn, (uint*)pp, (uint*)pdp, (uint*)pdc,
                isFresh ? (byte)1 : (byte)0, rolled ? (byte)1 : (byte)0,
                catchup ? (byte)1 : (byte)0, seedMask, pendingSecond, &res);
        return res;
    }

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static bool P19SceneMatrixMoved(in Matrix4x4 a, in Matrix4x4 b, float step)
    {
        fixed (Matrix4x4* pa = &a)
        fixed (Matrix4x4* pb = &b)
            return cxrs_p19_scene_matrix_moved((float*)pa, (float*)pb, step) != 0;
    }

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static RustSceneMoveLevelsOut P19SceneMoveLevels(in Matrix4x4 was, in Matrix4x4 now)
    {
        RustSceneMoveLevelsOut res = default;
        fixed (Matrix4x4* pw = &was)
        fixed (Matrix4x4* pn = &now)
            cxrs_p19_scene_move_levels((float*)pw, (float*)pn, &res);
        return res;
    }

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static bool P19SceneMoverJoins(int cls, bool ownDepth, bool ownVertex, bool hosted, bool blendDepth)
        => cxrs_p19_scene_mover_joins(
            cls, ownDepth ? (byte)1 : (byte)0, ownVertex ? (byte)1 : (byte)0,
            hosted ? (byte)1 : (byte)0, blendDepth ? (byte)1 : (byte)0) != 0;

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static byte P19SceneMoverDepthKind(int cls, bool ownCoverage)
        => cxrs_p19_scene_mover_depth_kind(cls, ownCoverage ? (byte)1 : (byte)0);

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static bool P19SceneSlotMoverNow(
        int mvMovedAt, int frameSeq, bool posed, bool poseMoved, bool dangly, bool hasMx)
        => cxrs_p19_scene_slot_mover_now(
            mvMovedAt, frameSeq, posed ? (byte)1 : (byte)0,
            poseMoved ? (byte)1 : (byte)0, dangly ? (byte)1 : (byte)0, hasMx ? (byte)1 : (byte)0) != 0;
}
