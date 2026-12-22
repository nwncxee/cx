using System;
using System.Numerics;
using System.Runtime.InteropServices;

namespace CX.Framework;

/// <summary>12-term batch-cut key matching `cx_core::alloy::renderer_batches::BatchCutKeyPod`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustBatchCutKey
{
    public long GobKey;
    public int Vao;
    public int Tex;
    public int Feat;
    public int Cls;
    public int Blend;
    public uint Mode;
    public byte Lit;
    public byte Dis;
    public byte NoCull;
    public byte A2c;
    public byte Decal;
    private byte _p0, _p1, _p2;
}

/// <summary>Cut decision matching `cx_core::alloy::renderer_batches::BatchCutDecision`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustBatchCutDecision
{
    public byte ShouldCut;
    public byte CullOnlyCut;
    public byte CensusBucket;
    private byte _p0;
    public ushort ReasonMask;
    private ushort _p1;
}

/// <summary>Class &amp; OIT boundaries matching `cx_core::alloy::renderer_batches::BatchBoundariesOut`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustBatchBoundariesOut
{
    public int CutoutStart;
    public int OpaqueEnd;
    public int BlendEnd;
    public int WaterEnd;
    public int A2cStart;
    public int OitFrom;
    public int OitTo;
    private int _p0;
}

/// <summary>Per-frame record diff inputs matching `cx_core::alloy::renderer_batches::RecordFrameStatePod`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustRecordFrameState
{
    public Matrix4x4 Model;
    public float Dissolve;
    public float Alpha;
    public float AmbR, AmbG, AmbB;
    public float DifR, DifG, DifB;
    public float EmiR, EmiG, EmiB;
    public float Slots;
    public float FeatX, FeatY;
    public byte HasModel;
    public byte Lit;
    private byte _p0, _p1;
}

/// <summary>Static-watch radix entry matching `cx_core::alloy::renderer_batches::StaticWatchPod`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustStaticWatch
{
    public int Slot;
    public int Part;
    public byte DissolveLt1;
    public byte CanCut;
    private byte _p0, _p1;
}

/// <summary>Per-LOD triangle counts matching `cx_core::alloy::renderer_batches::LodTrisOut`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustLodTrisOut
{
    public int Lod0;
    public int Lod1;
    public int Lod2;
    private int _p0;
}

/// <summary>Estimated GPU LOD matching `cx_core::alloy::renderer_batches::GpuLodEstOut`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustGpuLodEstOut
{
    public int Level;
    public int Count;
}

/// <summary>Static-slot demote transition matching `cx_core::alloy::renderer_batches::DemoteOut`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustDemoteOut
{
    public int Enroll;
    public int Until;
    public byte Strikes;
    private byte _p0, _p1, _p2;
}

/// <summary>Static-slot cooling transition matching `cx_core::alloy::renderer_batches::CoolingOut`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustCoolingOut
{
    public int Enroll;
    public int Until;
    public byte Cooling;
    public byte Strikes;
    private byte _p0, _p1;
}

/// <summary>Draw upload decision matching `cx_core::alloy::renderer_batches::UploadPlanOut`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustUploadPlanOut
{
    public int Cap;
    public int NewCapGpu;
    public int DirtyCount;
    public byte Whole;
    private byte _p0, _p1, _p2;
}

/// <summary>Contiguous dirty-record span matching `cx_core::alloy::renderer_batches::DirtySpanPod`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustDirtySpan
{
    public int Start;
    public int Count;
}

/// <summary>Upload tracker matching `cx_core::alloy::renderer_batches::RecordUploadTrackerPod`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustRecordUploadTracker
{
    public long Whole0, Whole1, Whole2, Whole3, Whole4, Whole5, Whole6, Whole7, Whole8, Whole9;
    public long WholeBytes;
    public long Deltas;
    public long DeltaRuns;
    public long DeltaBytes;
    public long Marks;
    public int Pending;
    public int MarksMax;
    public byte Why;
    private byte _p0, _p1, _p2, _p3, _p4, _p5, _p6;
}

/// <summary>Chunk bounds matching `cx_core::alloy::renderer_batches::ChunkRangeOut`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustChunkRangeOut
{
    public int From;
    public int To;
}

/// <summary>3D float vector matching `cx_core::alloy::renderer_batches::Vec3Pod`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustBatchesVec3
{
    public float X, Y, Z;
}

/// <summary>4D float vector matching `cx_core::alloy::renderer_batches::Vec4Pod`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustBatchesVec4
{
    public float X, Y, Z, W;
}

/// <summary>Bulk inputs for `FillPassBlock` matching `cx_core::alloy::renderer_batches::PassBlockFillIn`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustPassBlockFillIn
{
    public Vector3 AreaAmbient;
    public float AmbientScale;
    public Vector3 AreaDiffuse;
    public float SunScale;
    public Vector3 AreaDiffuseDir;
    public float DefaultAmbient;
    public Vector3 StormAmbientTint;
    public float StormSunDim;
    public Vector3 StormFlashAmbient;
    public float SunWorldBias;
    public Vector3 StormFlashDiffuse;
    public float LocalFloor;
    public Vector3 SunFocus;
    public float ShadowSource;
    public float ShadowTaps;
    public float ShadowDist;
    public float SunPenumScale;
    public float SearchTaps;
    public float LodScale;
    public float ShadowDiscPx;
    public float ShadowSoft;
    public float ShadowNearWorld;
    public float ShadowCap;
    public float ShBudget;
    public float LightFloor;
    public float FullModel;
    public float CubeNearPlane;
    public float CubeFaceSize;
    public float ProbeMips;
    public float ProbeGain;
    public float AreaExtentX;
    public float AreaExtentY;
    public float FarDist;
    public float SrgbGamma;
    public int FrameSeq;
    public int CascadeCount;
    public int CubeCount;
    public byte HasAreaAmbient;
    public byte HasAreaDiffuse;
    public byte Capturing;
    public byte CascadesFresh;
    public byte CubesFresh;
    public byte RawSearch;
    public byte TaaLive;
    public byte ProbeLive;
    public byte SceneEnv;
    public byte HasBorder;
    public byte BorderFade;
    public byte BorderIndoors;
}

public static unsafe partial class RustHost
{
    // =======================================================================
    // Phase 19 Slice 1: AlloyBatches (`cxrs_p19_batches_*`)
    // =======================================================================

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern int cxrs_p19_batches_sort_key_of(byte noCull, byte lit, int vao);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern int cxrs_p19_batches_feat_prim_key_of(int feat, int prim, int featCeiling);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern uint cxrs_p19_batches_blend_tie_of(int transparencyHint, int part);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern int cxrs_p19_batches_oit_state_rank_of(int wash, byte lit, byte noCull, int vao, int feat);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern ulong cxrs_p19_batches_blend_rank_of(byte decal, byte free, byte oitOut, int gob, byte dis, int rank);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern ulong cxrs_p19_batches_blend_comp(ulong rank, int pos, byte dis);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern int cxrs_p19_batches_comp_pos(ulong comp);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_batches_comp_dis(ulong comp);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern int cxrs_p19_batches_oc_bucket(byte cls, byte dis, byte a2c);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern int cxrs_p19_batches_pack_blend_key(byte wash, byte clsBlends, byte src, byte dst);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_batches_merges_textures(byte lit, byte cls, byte unlitByHandle);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_batches_oit_grouped(float objAlpha, byte decal, byte washSplits);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern float cxrs_p19_batches_ghost_curve(float a, float layers);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_batches_should_split_draws(byte hasAfterStaticBlend, byte hasStaticBlend, int lastDynOc, int lastStaticOc, byte hasDecals);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_batches_estimate_gpu_lod(int lvl, int c0, int c1, int c2, RustGpuLodEstOut* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_batches_demote_static_step(int curEnroll, byte curStrikes, int slotEnroll, int frameSeq, RustDemoteOut* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_batches_cooling_static_step(int curEnroll, int curUntil, byte curStrikes, int slotEnroll, int frameSeq, byte changed, RustCoolingOut* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_batches_compute_boundaries(byte* gCls, byte* gA2c, byte* gDecal, byte* gSitsOitOut, nuint len, byte orderFree, RustBatchBoundariesOut* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_batches_stage_chunk_bounds(int routed, int worker, int chunks, RustChunkRangeOut* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_batches_sort_blended_bulk(
        int* idx, float* key, float* alpha, uint* tie, nuint len,
        ulong* scratchComp, int* scratchIdx, float* scratchKey, float* scratchAlpha, uint* scratchTie);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_batches_sort_u64_keys(ulong* data, ulong* work, nuint len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_batches_order_watch_radix(void* src, void* dst, ulong* work, nuint len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_batches_classify_cut(int curGroups, RustBatchCutKey* prev, RustBatchCutKey* next, byte sameSlots, RustBatchCutDecision* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_batches_apply_cut_census(long* counts, nuint len, ushort mask);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_batches_add_cut_census(long* dst, long* src, nuint len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_batches_diff_cut_census(long* outCounts, long* cur, long* baseCounts, nuint len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_batches_rebase_cull_src_and_tris(void* src, int* dCount, byte* dLvl, nuint len, int g0, int d0, RustLodTrisOut* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_batches_relocate_cull_src(void* src, void* dst, nuint len, int g0, int d0, byte batchOnly);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_batches_offset_i32_slice(int* src, int* dst, nuint len, int delta);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern int cxrs_p19_batches_ao_why(byte prepassed, int g, int opaqueEnd, byte cls, byte outOfPrepass, byte dis);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_batches_world_content_variant(byte deferred, byte hostedDeferred, byte blendForward, byte altersAlpha, byte opaqueForward, byte forwardOnly, byte coveragePass);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_batches_skip_plain_blended_fallback(byte hostedDeferred, byte altersAlpha, byte mayMove, byte splitRan);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_batches_sits_oit_out(byte blendedAlphaHost, int src, int dst);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_batches_splits_solid(byte wash, byte washSplits, byte twin, byte decal, int src, int dst, byte unhostedAlpha);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern uint cxrs_p19_batches_blend_gl(int aurora);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_batches_plan_draw_upload(int ownCap, int maxSkyDraws, int capGpu, byte dirtyAll, int dirtyN, int dirtyBufLen, RustUploadPlanOut* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_batches_coalesce_dirty_spans(int* dirty, nuint dirtyLen, int cap, int maxGap, RustDirtySpan* outSpans, nuint outCap, nuint* outWritten);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern float cxrs_p19_batches_encode_feat_w(byte dangly, byte uvSets);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_batches_mat4_moved(float* a, float* b, float step);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_batches_write_per_frame(void* rec, RustRecordFrameState* state, byte roll, byte fresh);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_batches_param_ext2_get_orm(float ext2Y);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_batches_param_ext2_get_footprints(float ext2Y);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern float cxrs_p19_batches_param_ext2_set_orm(float ext2Y, byte on);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern float cxrs_p19_batches_param_ext2_set_footprints(float ext2Y, byte mode);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_batches_param_parse_footprint_value(float v);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_batches_param_row_set(void* row, byte name, float v);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_batches_record_upload_claim(byte curWhy, byte why);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern int cxrs_p19_batches_record_upload_note_marks(int pending, int n);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_batches_record_upload_note_whole(RustRecordUploadTracker* state, long bytes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_batches_record_upload_note_delta(RustRecordUploadTracker* state, int runs, long bytes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_batches_record_upload_reset_period(RustRecordUploadTracker* state);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_batches_linearize_fog_color(RustBatchesVec3* src, byte capturing, RustBatchesVec3* stormTint, RustBatchesVec3* stormFlash, float srgbGamma, RustBatchesVec4* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_batches_pack_fog(byte fogOn, float intensity, float start, float end, RustBatchesVec4* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_batches_vanilla_border_color(byte hasDiffuse, RustBatchesVec3* linearDiffuse, float srgbGamma, RustBatchesVec3* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_batches_pack_pixel_params(int vpW, int vpH, RustBatchesVec3* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p19_batches_fill_pass_block(
        byte* blk, nuint blkLen, RustPassBlockFillIn* inp,
        float* sunVp, nuint sunVpLen,
        float* sunTexel, nuint sunTexelLen,
        float* sunRange, nuint sunRangeLen,
        float* sunDyn, nuint sunDynLen,
        float* sunRadius, nuint sunRadiusLen,
        float* cubeLights, nuint cubeLightsLen,
        float* cubeDynPage, nuint cubeDynPageLen,
        float* cubeFade, nuint cubeFadeLen,
        float* shade, nuint shadeLen);

    // -----------------------------------------------------------------------
    // Managed Wrappers
    // -----------------------------------------------------------------------

    internal static int P19BatchesSortKeyOf(bool noCull, bool lit, int vao)
        => cxrs_p19_batches_sort_key_of(noCull ? (byte)1 : (byte)0, lit ? (byte)1 : (byte)0, vao);

    internal static int P19BatchesFeatPrimKeyOf(int feat, int prim, int featCeiling)
        => cxrs_p19_batches_feat_prim_key_of(feat, prim, featCeiling);

    internal static uint P19BatchesBlendTieOf(int transparencyHint, int part)
        => cxrs_p19_batches_blend_tie_of(transparencyHint, part);

    internal static int P19BatchesOitStateRankOf(int wash, bool lit, bool noCull, int vao, int feat)
        => cxrs_p19_batches_oit_state_rank_of(wash, lit ? (byte)1 : (byte)0, noCull ? (byte)1 : (byte)0, vao, feat);

    internal static ulong P19BatchesBlendRankOf(bool decal, bool free, bool oitOut, int gob, bool dis, int rank)
        => cxrs_p19_batches_blend_rank_of(decal ? (byte)1 : (byte)0, free ? (byte)1 : (byte)0, oitOut ? (byte)1 : (byte)0, gob, dis ? (byte)1 : (byte)0, rank);

    internal static ulong P19BatchesBlendComp(ulong rank, int pos, bool dis)
        => cxrs_p19_batches_blend_comp(rank, pos, dis ? (byte)1 : (byte)0);

    internal static int P19BatchesCompPos(ulong comp)
        => cxrs_p19_batches_comp_pos(comp);

    internal static bool P19BatchesCompDis(ulong comp)
        => cxrs_p19_batches_comp_dis(comp) != 0;

    internal static int P19BatchesOcBucket(byte cls, bool dis, bool a2c)
        => cxrs_p19_batches_oc_bucket(cls, dis ? (byte)1 : (byte)0, a2c ? (byte)1 : (byte)0);

    internal static int P19BatchesPackBlendKey(byte wash, bool clsBlends, byte src, byte dst)
        => cxrs_p19_batches_pack_blend_key(wash, clsBlends ? (byte)1 : (byte)0, src, dst);

    internal static bool P19BatchesMergesTextures(bool lit, int cls, bool unlitByHandle)
        => cxrs_p19_batches_merges_textures(lit ? (byte)1 : (byte)0, (byte)cls, unlitByHandle ? (byte)1 : (byte)0) != 0;

    internal static bool P19BatchesOitGrouped(float objAlpha, bool decal, bool washSplits)
        => cxrs_p19_batches_oit_grouped(objAlpha, decal ? (byte)1 : (byte)0, washSplits ? (byte)1 : (byte)0) != 0;

    internal static float P19BatchesGhostCurve(float a, float layers)
        => cxrs_p19_batches_ghost_curve(a, layers);

    internal static bool P19BatchesShouldSplitDraws(bool hasAfterStaticBlend, bool hasStaticBlend, int lastDynOc, int lastStaticOc, bool hasDecals)
        => cxrs_p19_batches_should_split_draws(hasAfterStaticBlend ? (byte)1 : (byte)0, hasStaticBlend ? (byte)1 : (byte)0, lastDynOc, lastStaticOc, hasDecals ? (byte)1 : (byte)0) != 0;

    internal static RustGpuLodEstOut P19BatchesEstimateGpuLod(int lvl, int c0, int c1, int c2)
    {
        RustGpuLodEstOut o = default;
        cxrs_p19_batches_estimate_gpu_lod(lvl, c0, c1, c2, &o);
        return o;
    }

    internal static RustDemoteOut P19BatchesDemoteStaticStep(int curEnroll, byte curStrikes, int slotEnroll, int frameSeq)
    {
        RustDemoteOut o = default;
        cxrs_p19_batches_demote_static_step(curEnroll, curStrikes, slotEnroll, frameSeq, &o);
        return o;
    }

    internal static RustCoolingOut P19BatchesCoolingStaticStep(int curEnroll, int curUntil, byte curStrikes, int slotEnroll, int frameSeq, bool changed)
    {
        RustCoolingOut o = default;
        cxrs_p19_batches_cooling_static_step(curEnroll, curUntil, curStrikes, slotEnroll, frameSeq, changed ? (byte)1 : (byte)0, &o);
        return o;
    }

    internal static RustBatchBoundariesOut P19BatchesComputeBoundaries(
        ReadOnlySpan<byte> gCls, ReadOnlySpan<byte> gA2c, ReadOnlySpan<byte> gDecal, ReadOnlySpan<byte> gSitsOitOut, bool orderFree)
    {
        RustBatchBoundariesOut o = default;
        fixed (byte* pCls = gCls, pA2c = gA2c, pDec = gDecal, pSits = gSitsOitOut)
            cxrs_p19_batches_compute_boundaries(pCls, pA2c, pDec, pSits, (nuint)gCls.Length, orderFree ? (byte)1 : (byte)0, &o);
        return o;
    }

    internal static RustChunkRangeOut P19BatchesStageChunkBounds(int routed, int worker, int chunks)
    {
        RustChunkRangeOut o = default;
        cxrs_p19_batches_stage_chunk_bounds(routed, worker, chunks, &o);
        return o;
    }

    internal static void P19BatchesSortBlendedBulk(
        Span<int> idx, Span<float> key, Span<float> alpha, Span<uint> tie, bool hasTie,
        Span<ulong> scratchComp, Span<int> scratchIdx, Span<float> scratchKey, Span<float> scratchAlpha, Span<uint> scratchTie)
    {
        fixed (int* pIdx = idx, pSi = scratchIdx)
        fixed (float* pKey = key, pAl = alpha, pSk = scratchKey, pSa = scratchAlpha)
        fixed (ulong* pSc = scratchComp)
        fixed (uint* pTie = tie, pSt = scratchTie)
        {
            cxrs_p19_batches_sort_blended_bulk(
                pIdx, pKey, pAl, hasTie ? pTie : null, (nuint)idx.Length,
                pSc, pSi, pSk, pSa, hasTie ? pSt : null);
        }
    }

    internal static void P19BatchesSortU64Keys(Span<ulong> data, Span<ulong> work)
    {
        fixed (ulong* pData = data, pWork = work)
            cxrs_p19_batches_sort_u64_keys(pData, work.Length >= data.Length ? pWork : null, (nuint)data.Length);
    }

    internal static void P19BatchesOrderWatchRadix(void* src, void* dst, Span<ulong> work, int count)
    {
        if (count <= 0) return;
        fixed (ulong* pWork = work)
            cxrs_p19_batches_order_watch_radix(src, dst, pWork, (nuint)count);
    }

    internal static RustBatchCutDecision P19BatchesClassifyCut(int curGroups, in RustBatchCutKey prev, in RustBatchCutKey next, bool sameSlots)
    {
        RustBatchCutDecision o = default;
        fixed (RustBatchCutKey* pPrev = &prev, pNext = &next)
            cxrs_p19_batches_classify_cut(curGroups, pPrev, pNext, sameSlots ? (byte)1 : (byte)0, &o);
        return o;
    }

    internal static void P19BatchesApplyCutCensus(Span<long> counts, ushort mask)
    {
        fixed (long* p = counts)
            cxrs_p19_batches_apply_cut_census(p, (nuint)counts.Length, mask);
    }

    internal static void P19BatchesAddCutCensus(Span<long> dst, ReadOnlySpan<long> src)
    {
        fixed (long* pDst = dst, pSrc = src)
            cxrs_p19_batches_add_cut_census(pDst, pSrc, (nuint)Math.Min(dst.Length, src.Length));
    }

    internal static void P19BatchesDiffCutCensus(Span<long> outCounts, ReadOnlySpan<long> cur, ReadOnlySpan<long> baseCounts)
    {
        int len = Math.Min(outCounts.Length, Math.Min(cur.Length, baseCounts.Length));
        fixed (long* pOut = outCounts, pCur = cur, pBase = baseCounts)
            cxrs_p19_batches_diff_cut_census(pOut, pCur, pBase, (nuint)len);
    }

    internal static RustLodTrisOut P19BatchesRebaseCullSrcAndTris(void* src, ReadOnlySpan<int> dCount, ReadOnlySpan<byte> dLvl, int count, int g0, int d0)
    {
        RustLodTrisOut o = default;
        if (count <= 0) return o;
        fixed (int* pCnt = dCount)
        fixed (byte* pLvl = dLvl)
            cxrs_p19_batches_rebase_cull_src_and_tris(src, pCnt, pLvl, (nuint)count, g0, d0, &o);
        return o;
    }

    internal static void P19BatchesRelocateCullSrc(void* src, void* dst, int count, int g0, int d0, bool batchOnly)
    {
        if (count <= 0) return;
        cxrs_p19_batches_relocate_cull_src(src, dst, (nuint)count, g0, d0, batchOnly ? (byte)1 : (byte)0);
    }

    internal static void P19BatchesOffsetI32Slice(ReadOnlySpan<int> src, Span<int> dst, int delta)
    {
        int n = Math.Min(src.Length, dst.Length);
        if (n <= 0) return;
        fixed (int* pSrc = src, pDst = dst)
            cxrs_p19_batches_offset_i32_slice(pSrc, pDst, (nuint)n, delta);
    }

    internal static int P19BatchesAoWhy(bool prepassed, int g, int opaqueEnd, byte cls, bool outOfPrepass, bool dis)
        => cxrs_p19_batches_ao_why(prepassed ? (byte)1 : (byte)0, g, opaqueEnd, cls, outOfPrepass ? (byte)1 : (byte)0, dis ? (byte)1 : (byte)0);

    internal static byte P19BatchesWorldContentVariant(bool deferred, bool hostedDeferred, bool blendForward, bool altersAlpha, bool opaqueForward, bool forwardOnly, bool coveragePass)
        => cxrs_p19_batches_world_content_variant(
            deferred ? (byte)1 : (byte)0, hostedDeferred ? (byte)1 : (byte)0,
            blendForward ? (byte)1 : (byte)0, altersAlpha ? (byte)1 : (byte)0,
            opaqueForward ? (byte)1 : (byte)0, forwardOnly ? (byte)1 : (byte)0,
            coveragePass ? (byte)1 : (byte)0);

    internal static bool P19BatchesSkipPlainBlendedFallback(bool hostedDeferred, bool altersAlpha, bool mayMove, bool splitRan)
        => cxrs_p19_batches_skip_plain_blended_fallback(
            hostedDeferred ? (byte)1 : (byte)0, altersAlpha ? (byte)1 : (byte)0,
            mayMove ? (byte)1 : (byte)0, splitRan ? (byte)1 : (byte)0) != 0;

    internal static bool P19BatchesSitsOitOut(bool blendedAlphaHost, int src, int dst)
        => cxrs_p19_batches_sits_oit_out(blendedAlphaHost ? (byte)1 : (byte)0, src, dst) != 0;

    internal static bool P19BatchesSplitsSolid(byte wash, bool washSplits, bool twin, bool decal, int src, int dst, bool unhostedAlpha)
        => cxrs_p19_batches_splits_solid(
            wash, washSplits ? (byte)1 : (byte)0, twin ? (byte)1 : (byte)0, decal ? (byte)1 : (byte)0,
            src, dst, unhostedAlpha ? (byte)1 : (byte)0) != 0;

    internal static uint P19BatchesBlendGl(int aurora)
        => cxrs_p19_batches_blend_gl(aurora);

    internal static RustUploadPlanOut P19BatchesPlanDrawUpload(int ownCap, int maxSkyDraws, int capGpu, bool dirtyAll, int dirtyN, int dirtyBufLen)
    {
        RustUploadPlanOut o = default;
        cxrs_p19_batches_plan_draw_upload(ownCap, maxSkyDraws, capGpu, dirtyAll ? (byte)1 : (byte)0, dirtyN, dirtyBufLen, &o);
        return o;
    }

    internal static int P19BatchesCoalesceDirtySpans(Span<int> dirty, int cap, int maxGap, Span<RustDirtySpan> outSpans)
    {
        nuint written = 0;
        fixed (int* pDirty = dirty)
        fixed (RustDirtySpan* pOut = outSpans)
            cxrs_p19_batches_coalesce_dirty_spans(pDirty, (nuint)dirty.Length, cap, maxGap, pOut, (nuint)outSpans.Length, &written);
        return (int)written;
    }

    internal static float P19BatchesEncodeFeatW(bool dangly, bool uvSets)
        => cxrs_p19_batches_encode_feat_w(dangly ? (byte)1 : (byte)0, uvSets ? (byte)1 : (byte)0);

    internal static bool P19BatchesMat4Moved(in Matrix4x4 a, in Matrix4x4 b, float step)
    {
        fixed (Matrix4x4* pa = &a, pb = &b)
            return cxrs_p19_batches_mat4_moved((float*)pa, (float*)pb, step) != 0;
    }

    internal static bool P19BatchesWritePerFrame(void* rec, in RustRecordFrameState state, bool roll, bool fresh)
    {
        fixed (RustRecordFrameState* ps = &state)
            return cxrs_p19_batches_write_per_frame(rec, ps, roll ? (byte)1 : (byte)0, fresh ? (byte)1 : (byte)0) != 0;
    }

    internal static bool P19BatchesParamExt2GetOrm(float ext2Y)
        => cxrs_p19_batches_param_ext2_get_orm(ext2Y) != 0;

    internal static byte P19BatchesParamExt2GetFootprints(float ext2Y)
        => cxrs_p19_batches_param_ext2_get_footprints(ext2Y);

    internal static float P19BatchesParamExt2SetOrm(float ext2Y, bool on)
        => cxrs_p19_batches_param_ext2_set_orm(ext2Y, on ? (byte)1 : (byte)0);

    internal static float P19BatchesParamExt2SetFootprints(float ext2Y, byte mode)
        => cxrs_p19_batches_param_ext2_set_footprints(ext2Y, mode);

    internal static byte P19BatchesParamParseFootprintValue(float v)
        => cxrs_p19_batches_param_parse_footprint_value(v);

    internal static void P19BatchesParamRowSet(void* row, byte name, float v)
        => cxrs_p19_batches_param_row_set(row, name, v);

    internal static byte P19BatchesRecordUploadClaim(byte curWhy, byte why)
        => cxrs_p19_batches_record_upload_claim(curWhy, why);

    internal static int P19BatchesRecordUploadNoteMarks(int pending, int n)
        => cxrs_p19_batches_record_upload_note_marks(pending, n);

    internal static void P19BatchesRecordUploadNoteWhole(ref RustRecordUploadTracker state, long bytes)
    {
        fixed (RustRecordUploadTracker* ps = &state)
            cxrs_p19_batches_record_upload_note_whole(ps, bytes);
    }

    internal static void P19BatchesRecordUploadNoteDelta(ref RustRecordUploadTracker state, int runs, long bytes)
    {
        fixed (RustRecordUploadTracker* ps = &state)
            cxrs_p19_batches_record_upload_note_delta(ps, runs, bytes);
    }

    internal static void P19BatchesRecordUploadResetPeriod(ref RustRecordUploadTracker state)
    {
        fixed (RustRecordUploadTracker* ps = &state)
            cxrs_p19_batches_record_upload_reset_period(ps);
    }

    internal static Vector4 P19BatchesLinearizeFogColor(Vector3 src, bool capturing, Vector3 stormTint, Vector3 stormFlash, float srgbGamma)
    {
        RustBatchesVec3 s = new() { X = src.X, Y = src.Y, Z = src.Z };
        RustBatchesVec3 t = new() { X = stormTint.X, Y = stormTint.Y, Z = stormTint.Z };
        RustBatchesVec3 f = new() { X = stormFlash.X, Y = stormFlash.Y, Z = stormFlash.Z };
        RustBatchesVec4 o = default;
        cxrs_p19_batches_linearize_fog_color(&s, capturing ? (byte)1 : (byte)0, &t, &f, srgbGamma, &o);
        return new Vector4(o.X, o.Y, o.Z, o.W);
    }

    internal static Vector4 P19BatchesPackFog(bool fogOn, float intensity, float start, float end)
    {
        RustBatchesVec4 o = default;
        cxrs_p19_batches_pack_fog(fogOn ? (byte)1 : (byte)0, intensity, start, end, &o);
        return new Vector4(o.X, o.Y, o.Z, o.W);
    }

    internal static Vector3 P19BatchesVanillaBorderColor(bool hasDiffuse, Vector3 linearDiffuse, float srgbGamma)
    {
        RustBatchesVec3 d = new() { X = linearDiffuse.X, Y = linearDiffuse.Y, Z = linearDiffuse.Z };
        RustBatchesVec3 o = default;
        cxrs_p19_batches_vanilla_border_color(hasDiffuse ? (byte)1 : (byte)0, &d, srgbGamma, &o);
        return new Vector3(o.X, o.Y, o.Z);
    }

    internal static Vector3 P19BatchesPackPixelParams(int vpW, int vpH)
    {
        RustBatchesVec3 o = default;
        cxrs_p19_batches_pack_pixel_params(vpW, vpH, &o);
        return new Vector3(o.X, o.Y, o.Z);
    }

    internal static bool P19BatchesFillPassBlock(
        byte* blk, int blkLen, in RustPassBlockFillIn inp,
        ReadOnlySpan<float> sunVp, ReadOnlySpan<float> sunTexel, ReadOnlySpan<float> sunRange,
        ReadOnlySpan<float> sunDyn, ReadOnlySpan<float> sunRadius,
        ReadOnlySpan<float> cubeLights, ReadOnlySpan<float> cubeDynPage, ReadOnlySpan<float> cubeFade,
        ReadOnlySpan<float> shade)
    {
        fixed (RustPassBlockFillIn* pInp = &inp)
        fixed (float* pVp = sunVp, pTex = sunTexel, pRng = sunRange, pDyn = sunDyn, pRad = sunRadius, pCl = cubeLights, pCdp = cubeDynPage, pCf = cubeFade, pSh = shade)
        {
            return cxrs_p19_batches_fill_pass_block(
                blk, (nuint)blkLen, pInp,
                pVp, (nuint)sunVp.Length,
                pTex, (nuint)sunTexel.Length,
                pRng, (nuint)sunRange.Length,
                pDyn, (nuint)sunDyn.Length,
                pRad, (nuint)sunRadius.Length,
                pCl, (nuint)cubeLights.Length,
                pCdp, (nuint)cubeDynPage.Length,
                pCf, (nuint)cubeFade.Length,
                pSh, (nuint)shade.Length) != 0;
        }
    }
}
