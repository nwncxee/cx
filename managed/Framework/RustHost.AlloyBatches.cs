using System;
using System.Numerics;
using System.Runtime.InteropServices;

namespace CX.Framework;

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
    public int AdditiveEnd;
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

/// <summary>Static-slot demote transition matching `cx_core::alloy::renderer_batches::DemoteOut`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustDemoteOut
{
    public int Enroll;
    public int Until;
    public byte Strikes;
    private byte _p0, _p1, _p2;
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
    public float AmbientWrap;
    public float Bounce;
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
    private static extern byte cxrs_p19_batches_plan_draw_upload(int ownCap, int maxSkyDraws, int capGpu, byte dirtyAll, int dirtyN, int dirtyBufLen, RustUploadPlanOut* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern float cxrs_p19_batches_encode_feat_w(byte dangly, byte uvSets);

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
        float* cubeDynNear, nuint cubeDynNearLen,
        float* cubeFade, nuint cubeFadeLen,
        float* shade, nuint shadeLen);

    // -----------------------------------------------------------------------
    // Managed Wrappers
    // -----------------------------------------------------------------------

    internal static RustUploadPlanOut P19BatchesPlanDrawUpload(int ownCap, int maxSkyDraws, int capGpu, bool dirtyAll, int dirtyN, int dirtyBufLen)
    {
        RustUploadPlanOut o = default;
        cxrs_p19_batches_plan_draw_upload(ownCap, maxSkyDraws, capGpu, dirtyAll ? (byte)1 : (byte)0, dirtyN, dirtyBufLen, &o);
        return o;
    }

    internal static float P19BatchesEncodeFeatW(bool dangly, bool uvSets)
        => cxrs_p19_batches_encode_feat_w(dangly ? (byte)1 : (byte)0, uvSets ? (byte)1 : (byte)0);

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
        ReadOnlySpan<float> cubeLights, ReadOnlySpan<float> cubeDynPage, ReadOnlySpan<float> cubeDynNear, ReadOnlySpan<float> cubeFade,
        ReadOnlySpan<float> shade)
    {
        fixed (RustPassBlockFillIn* pInp = &inp)
        fixed (float* pVp = sunVp, pTex = sunTexel, pRng = sunRange, pDyn = sunDyn, pRad = sunRadius, pCl = cubeLights, pCdp = cubeDynPage, pCdn = cubeDynNear, pCf = cubeFade, pSh = shade)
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
                pCdn, (nuint)cubeDynNear.Length,
                pCf, (nuint)cubeFade.Length,
                pSh, (nuint)shade.Length) != 0;
        }
    }
}
