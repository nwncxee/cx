using System;
using System.Numerics;
using System.Runtime.InteropServices;
using System.Text;

namespace CX.Framework;

/// <summary>Hold-step verdict matching `cx_core::alloy::pass::lighting::LmHoldEvalOut`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustLmHoldEvalOut
{
    public byte ShouldRelease;
    public byte Reason;
    private byte _p0, _p1;
}

/// <summary>An area's change to baked light, matching `cx_core::alloy::pass::lighting::LmShow`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustLmShow
{
    /// <summary>When the baseline was last not in yet: the caller's clock in milliseconds, and the frame.</summary>
    public long BusyMs;
    public int BusyFrame;
    public byte Open;
    private byte _p0, _p1, _p2;
}

/// <summary>Light ordering counts matching `cx_core::alloy::pass::lighting::LightOrderOut`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustLightOrderOut
{
    public int Kept;
    public int CubeCount;
}

/// <summary>The light volume's verdict for one frame, matching `cx_core::alloy::pass::lighting::LightVolumeOut`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustLightVolumeOut
{
    /// <summary>World corner of texel (0, 0, 0), and the cell edge in metres.</summary>
    public Vector3 Origin;
    public float Cell;
    public int Width, Height, Depth;
    /// <summary>Lights left at the front of the order (walked) and moved to its back (in the volume).</summary>
    public int Live, Baked;
    /// <summary>Changes whenever the baked set or its grid does.</summary>
    public uint Generation;
}

/// <summary>LUT policy selection matching `cx_core::alloy::pass::lighting::LutPolicyChoice`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustLutPolicyChoice
{
    public byte SourceCode;
    public byte InvalidEnforced;
    public byte HasLut;
    private byte _p0;
}

/// <summary>Validated light attenuation pair matching `cx_core::alloy::pass::lighting::LightAttenPair`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustLightAttenPair
{
    public byte Valid;
    private byte _p0, _p1, _p2;
    public float Mi;
    public float Ff;
}

/// <summary>Extracted perspective parameters matching `cx_core::alloy::pass::lighting::LightPerspectiveOut`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustLightPerspectiveOut
{
    public byte Valid;
    private byte _p0, _p1, _p2;
    public float P00;
    public float P11;
    public float Near;
    public float Far;
}

/// <summary>Volumetric fog medium matching `cx_core::alloy::pass::lighting::FogMediumOut`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustFogMediumOut
{
    public float Haze;
    public float Wall;
    public float Start;
    public float End;
}

/// <summary>Volumetric fog sun-share vector matching `cx_core::alloy::pass::lighting::FogSunShareOut`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustFogSunShareOut
{
    public float X, Y, Z, W;
}

/// <summary>3D float vector out-struct matching `cx_core::alloy::pass::lighting::Vec3Out`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustVec3Out
{
    public float X, Y, Z;
}

public static unsafe partial class RustHost
{
    // =======================================================================
    // 1. CasterPass / CasterGather
    // =======================================================================

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern int cxrs_p18_pass_light_caster_local_cube_pages_sized(int used, int held, int limit, int faceSize);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern int cxrs_p18_pass_light_caster_local_cube_pages_for_heap(int used, int held, int limit, int faceSize, long heapMib);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern int cxrs_p18_pass_light_caster_gather_tri_word(int groups, int level);

    // =======================================================================
    // 2. LightmapBake
    // =======================================================================

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_light_lm_hold_can_follow(byte loadedHooked, byte enabled, int holdSeconds);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_light_lm_cover_input(byte covering, byte kind, byte pressSpent);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_light_lm_baseline_ready(byte bakeReady, byte texturesIn);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_light_lm_claims_in(byte silentHold, int areaClaimed, int areaBase);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_light_lm_drained(int frame, int quietFrom, int windowFrames, float since, float windowSeconds);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_light_lm_idle_out(int presents, float since);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern float cxrs_p18_pass_light_lm_hold_cap_seconds(int holdSeconds);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_light_lm_hold_step_verdict(
        byte baselineIn, byte idleUnderHold, byte idleOut, byte noRectSource,
        byte capReached, byte enabled, byte silentHold, byte silentCapReached, byte waits, byte hardCapReached,
        RustLmHoldEvalOut* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern int cxrs_p18_pass_light_lm_pack_ring(float dist, int tier, int baseline);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern void cxrs_p18_pass_light_lm_show_step(
        RustLmShow* s, int landed, int coming, byte detailIn, int frame, long nowMs, int sweepFrames);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_light_lm_few(int some, int all);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern float cxrs_p18_pass_light_lm_bake_fraction(int phase, int n, int m);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern int cxrs_p18_pass_light_lm_band_rows(int w, int h, int row);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern long cxrs_p18_pass_light_lm_slice_end(long done, long total, long per);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern long cxrs_p18_pass_light_lm_copy_per(byte hold);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern int cxrs_p18_pass_light_lm_rect_density(int knob, byte interior, byte tile);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_light_lm_key_sample_beats(byte have, ulong held, ulong key);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_light_lm_union_places(
        int uPage, int uX0, int uY0, int eX, int eY, int eW, int eH,
        int rPage, int rX, int rY, int rW, int rH);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_light_lm_validate_area_union(int page, int layers, int x0, int y0, int w, int h);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern long cxrs_p18_pass_light_lm_validate_readback_bytes(int w, int h);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_light_lm_is_blob_name(byte* ptr, nuint len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern int cxrs_p18_pass_light_lm_tier_radius_scale(int tier);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern int cxrs_p18_pass_light_lm_desired_tier(float dist, float near, int baseline);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_light_lm_in_window(float cx, float cy, float cz, float r, float ox, float oy, float oz, float radius);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_light_lm_held_wait_continues(int heldStill, byte collectDue, int waitFrames, int dynHoldFrames);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern int cxrs_p18_pass_light_lm_dominant_phase(long* ticksPtr, nuint ticksLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_light_lm_drift_can_reclose(byte freshRemoval, int closes, int removalCloses);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_light_lm_pack_over_budget(long elapsedTicks, long frequency, byte hold);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern ulong cxrs_p18_pass_light_lm_fnv1a_mix(ulong h, long v);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern ulong cxrs_p18_pass_light_lm_halve_key(ulong key0, int halved);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern long cxrs_p18_pass_light_lm_quantize(float v, float step);

    // =======================================================================
    // 3. AlloyLights
    // =======================================================================

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern int cxrs_p18_pass_light_lights_effective_bin_cap(int configured, int lightCount, int prevAdaptive, int clusterCap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern int cxrs_p18_pass_light_lights_pack_slot_word(int slot, byte isStatic, byte isAmbient, int setIndex);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_light_lights_bounds_ok(int vpW, int vpH);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_light_lights_latch_atten(float minIntensity, float maxIntensity, float cutoffMult, RustLightAttenPair* outPair);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern float cxrs_p18_pass_light_lights_sss_k(float w);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern float cxrs_p18_pass_light_lights_day_dim(byte interior, byte hasAreaDiffuse, float dx, float dy, float dz, float dayLow, float dayHigh, float daylight);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern float cxrs_p18_pass_light_lights_sphere_alpha(float alpha, float radius, float dist);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern float cxrs_p18_pass_light_lights_sphere_energy(float alpha, float alphaP);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern float cxrs_p18_pass_light_lights_sphere_peak(float alpha, float alphaP);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_light_lights_try_perspective(float m11, float m22, float m33, float m34, float m43, RustLightPerspectiveOut* outPersp);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_light_lights_order(
        nuint count, Vector4* posRangesPtr, Vector3* colorsPtr, int* slotsPtr, byte* ambientsPtr,
        float fx, float fy, float fz,
        int* outOrderPtr, float* scratchKeysPtr, RustLightOrderOut* outCounts);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_light_volume_step(
        nuint count, ulong* idsPtr, Vector4* posRangesPtr, Vector3* colorsPtr, byte* ambientsPtr,
        float reach, byte enabled, int* orderPtr, nuint orderLen, RustLightVolumeOut* outVolume);

    // =======================================================================
    // 4. FogVolume, FogVolume.TileMask & SceneFog
    // =======================================================================

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_light_fog_runs(byte raining, byte vfogOn);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_light_fog_tile_mask_set_bit(uint* rowsPtr, nuint rowsLen, int gx, int gy);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_light_fog_medium_for(
        byte on, float start, float end, float far, float haze, float eyeToPlayer, float intensity,
        RustFogMediumOut* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern float cxrs_p18_pass_light_fog_far_view(float far, byte vfogOn, byte on, float farView, float eyeToPlayer);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern float cxrs_p18_pass_light_fog_opaque_distance(
        byte on, float start, float end, float haze, float eyeToPlayer, float intensity);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_light_fog_ambient(
        byte fogOn, float fx, float fy, float fz, byte haveSky, float sx, float sy, float sz,
        float ax, float ay, float az, float skyMix, RustVec3Out* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_light_fog_sun_share(
        byte interior, byte blind, byte haveDiffuse, float dx, float dy, float dz,
        float sunScale, float day, float strength, RustFogSunShareOut* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern float cxrs_p18_pass_light_scene_fog_effective_start(
        float start, float end, byte radial, byte hasAreaAmount, float fogAmount, float density);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern float cxrs_p18_pass_light_scene_fog_opaque_distance(
        byte vfogOn, byte on, float start, float end, float haze, float heightK, float cullZ, float eyeToPlayer, float intensity);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern float cxrs_p18_pass_light_scene_fog_far_for_fog(
        float far, byte originPlayer, byte vfogOn, byte on, float start, float end, float haze, float heightK, float cullZ, float eyeToPlayer, float intensity);

    // =======================================================================
    // 5. LutFormat, LutPass & LutPolicy
    // =======================================================================

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern nuint cxrs_p18_pass_light_lut_sanitize_resref(byte* rawPtr, nuint rawLen, byte* outPtr, nuint outCap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_light_lut_is_none(byte* rawPtr, nuint rawLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_light_lut_policy_select(
        byte enabled, byte hasPolicyArea, byte policyAreaHasResref,
        byte knobEnforced, byte knobIsNone, byte knobValidResref,
        byte hasTableArea, byte tableAreaHasResref,
        byte hasTableWildcard, byte tableWildcardHasResref,
        RustLutPolicyChoice* outChoice);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_light_lut_policy_can_insert(byte exists, nuint count);

    // =======================================================================
    // Managed Wrappers
    // =======================================================================

    // ---- CasterPass / CasterGather ----

    internal static int P18PassLightCasterLocalCubePagesSized(int used, int held, int limit, int faceSize)
        => cxrs_p18_pass_light_caster_local_cube_pages_sized(used, held, limit, faceSize);

    internal static int P18PassLightCasterLocalCubePagesForHeap(int used, int held, int limit, int faceSize, long heapMib)
        => cxrs_p18_pass_light_caster_local_cube_pages_for_heap(used, held, limit, faceSize, heapMib);

    internal static int P18PassLightCasterGatherTriWord(int groups, int level)
        => cxrs_p18_pass_light_caster_gather_tri_word(groups, level);

    // ---- LightmapBake ----

    internal static bool P18PassLightLmHoldCanFollow(bool loadedHooked, bool enabled, int holdSeconds)
        => cxrs_p18_pass_light_lm_hold_can_follow(
            loadedHooked ? (byte)1 : (byte)0, enabled ? (byte)1 : (byte)0, holdSeconds) != 0;

    /// <summary>Input kinds and verdict bits of <c>cx_core</c>'s <c>lm_cover_input</c> (<c>LM_COVER_*</c>).</summary>
    internal const byte LmCoverKey = 0, LmCoverEscape = 1, LmCoverPress = 2, LmCoverRelease = 3;
    internal const byte LmCoverLift = 1, LmCoverSpend = 2;

    internal static byte P18PassLightLmCoverInput(bool covering, byte kind, bool pressSpent)
        => cxrs_p18_pass_light_lm_cover_input(covering ? (byte)1 : (byte)0, kind, pressSpent ? (byte)1 : (byte)0);

    internal static bool P18PassLightLmBaselineReady(bool bakeReady, bool texturesIn)
        => cxrs_p18_pass_light_lm_baseline_ready(bakeReady ? (byte)1 : (byte)0, texturesIn ? (byte)1 : (byte)0) != 0;

    internal static bool P18PassLightLmClaimsIn(bool silentHold, int areaClaimed, int areaBase)
        => cxrs_p18_pass_light_lm_claims_in(silentHold ? (byte)1 : (byte)0, areaClaimed, areaBase) != 0;

    internal static bool P18PassLightLmDrained(int frame, int quietFrom, int windowFrames, float since, float windowSeconds)
        => cxrs_p18_pass_light_lm_drained(frame, quietFrom, windowFrames, since, windowSeconds) != 0;

    internal static bool P18PassLightLmIdleOut(int presents, float since)
        => cxrs_p18_pass_light_lm_idle_out(presents, since) != 0;

    internal static float P18PassLightLmHoldCapSeconds(int holdSeconds)
        => cxrs_p18_pass_light_lm_hold_cap_seconds(holdSeconds);

    internal static RustLmHoldEvalOut P18PassLightLmHoldStepVerdict(
        bool baselineIn, bool idleUnderHold, bool idleOut, bool noRectSource,
        bool capReached, bool enabled, bool silentHold, bool silentCapReached, bool waits, bool hardCapReached)
    {
        RustLmHoldEvalOut o = default;
        cxrs_p18_pass_light_lm_hold_step_verdict(
            baselineIn ? (byte)1 : (byte)0, idleUnderHold ? (byte)1 : (byte)0,
            idleOut ? (byte)1 : (byte)0, noRectSource ? (byte)1 : (byte)0,
            capReached ? (byte)1 : (byte)0, enabled ? (byte)1 : (byte)0,
            silentHold ? (byte)1 : (byte)0, silentCapReached ? (byte)1 : (byte)0,
            waits ? (byte)1 : (byte)0, hardCapReached ? (byte)1 : (byte)0, &o);
        return o;
    }

    internal static int P18PassLightLmPackRing(float dist, int tier, int baseline)
        => cxrs_p18_pass_light_lm_pack_ring(dist, tier, baseline);

    internal static RustLmShow P18PassLightLmShowStep(RustLmShow s, int landed, int coming, bool detailIn, int frame, long nowMs, int sweepFrames)
    {
        cxrs_p18_pass_light_lm_show_step(&s, landed, coming, detailIn ? (byte)1 : (byte)0, frame, nowMs, sweepFrames);
        return s;
    }

    internal static bool P18PassLightLmFew(int some, int all) => cxrs_p18_pass_light_lm_few(some, all) != 0;

    internal static float P18PassLightLmBakeFraction(int phase, int n, int m)
        => cxrs_p18_pass_light_lm_bake_fraction(phase, n, m);

    internal static int P18PassLightLmBandRows(int w, int h, int row)
        => cxrs_p18_pass_light_lm_band_rows(w, h, row);

    internal static long P18PassLightLmSliceEnd(long done, long total, long per)
        => cxrs_p18_pass_light_lm_slice_end(done, total, per);

    internal static long P18PassLightLmCopyPer(bool hold)
        => cxrs_p18_pass_light_lm_copy_per(hold ? (byte)1 : (byte)0);

    internal static int P18PassLightLmRectDensity(int knob, bool interior, bool tile)
        => cxrs_p18_pass_light_lm_rect_density(knob, interior ? (byte)1 : (byte)0, tile ? (byte)1 : (byte)0);

    internal static bool P18PassLightLmKeySampleBeats(bool have, ulong held, ulong key)
        => cxrs_p18_pass_light_lm_key_sample_beats(have ? (byte)1 : (byte)0, held, key) != 0;

    internal static bool P18PassLightLmUnionPlaces(int uPage, int uX0, int uY0, int eX, int eY, int eW, int eH, int rPage, int rX, int rY, int rW, int rH)
        => cxrs_p18_pass_light_lm_union_places(uPage, uX0, uY0, eX, eY, eW, eH, rPage, rX, rY, rW, rH) != 0;

    internal static bool P18PassLightLmValidateAreaUnion(int page, int layers, int x0, int y0, int w, int h)
        => cxrs_p18_pass_light_lm_validate_area_union(page, layers, x0, y0, w, h) != 0;

    internal static long P18PassLightLmValidateReadbackBytes(int w, int h)
        => cxrs_p18_pass_light_lm_validate_readback_bytes(w, h);

    internal static bool P18PassLightLmIsBlobName(string? name)
    {
        if (string.IsNullOrEmpty(name) || name.Length != 20) return false;
        Span<byte> buf = stackalloc byte[20];
        for (int i = 0; i < 20; i++)
        {
            char c = name[i];
            if (c > 0x7F) return false;
            buf[i] = (byte)c;
        }
        fixed (byte* p = buf)
            return cxrs_p18_pass_light_lm_is_blob_name(p, 20) != 0;
    }

    internal static int P18PassLightLmTierRadiusScale(int tier) => cxrs_p18_pass_light_lm_tier_radius_scale(tier);
    internal static int P18PassLightLmDesiredTier(float dist, float near, int baseline) => cxrs_p18_pass_light_lm_desired_tier(dist, near, baseline);

    internal static bool P18PassLightLmInWindow(Vector3 c, float r, Vector3 origin, float radius)
        => cxrs_p18_pass_light_lm_in_window(c.X, c.Y, c.Z, r, origin.X, origin.Y, origin.Z, radius) != 0;

    internal static bool P18PassLightLmHeldWaitContinues(int heldStill, bool collectDue, int waitFrames, int dynHoldFrames)
        => cxrs_p18_pass_light_lm_held_wait_continues(heldStill, collectDue ? (byte)1 : (byte)0, waitFrames, dynHoldFrames) != 0;

    internal static int P18PassLightLmDominantPhase(ReadOnlySpan<long> ticks)
    {
        if (ticks.Length == 0) return 0;
        fixed (long* p = ticks)
            return cxrs_p18_pass_light_lm_dominant_phase(p, (nuint)ticks.Length);
    }

    internal static bool P18PassLightLmDriftCanReclose(bool freshRemoval, int closes, int removalCloses)
        => cxrs_p18_pass_light_lm_drift_can_reclose(freshRemoval ? (byte)1 : (byte)0, closes, removalCloses) != 0;

    internal static bool P18PassLightLmPackOverBudget(long elapsedTicks, long frequency, bool hold)
        => cxrs_p18_pass_light_lm_pack_over_budget(elapsedTicks, frequency, hold ? (byte)1 : (byte)0) != 0;

    internal static ulong P18PassLightLmFnv1aMix(ulong h, long v) => cxrs_p18_pass_light_lm_fnv1a_mix(h, v);
    internal static ulong P18PassLightLmHalveKey(ulong key0, int halved) => cxrs_p18_pass_light_lm_halve_key(key0, halved);
    internal static long P18PassLightLmQuantize(float v, float step) => cxrs_p18_pass_light_lm_quantize(v, step);

    // ---- AlloyLights ----

    internal static int P18PassLightLightsEffectiveBinCap(int configured, int lightCount, int prevAdaptive, int clusterCap)
        => cxrs_p18_pass_light_lights_effective_bin_cap(configured, lightCount, prevAdaptive, clusterCap);

    internal static int P18PassLightLightsPackSlotWord(int slot, bool isStatic, bool isAmbient, int setIndex)
        => cxrs_p18_pass_light_lights_pack_slot_word(slot, isStatic ? (byte)1 : (byte)0, isAmbient ? (byte)1 : (byte)0, setIndex);

    internal static bool P18PassLightLightsBoundsOk(int vpW, int vpH) => cxrs_p18_pass_light_lights_bounds_ok(vpW, vpH) != 0;

    internal static RustLightAttenPair P18PassLightLightsLatchAtten(float minIntensity, float maxIntensity, float cutoffMult)
    {
        RustLightAttenPair o = default;
        cxrs_p18_pass_light_lights_latch_atten(minIntensity, maxIntensity, cutoffMult, &o);
        return o;
    }

    internal static float P18PassLightLightsSssK(float w) => cxrs_p18_pass_light_lights_sss_k(w);

    internal static float P18PassLightLightsDayDim(bool interior, bool hasAreaDiffuse, Vector3 diffuse, float dayLow, float dayHigh, float daylight)
        => cxrs_p18_pass_light_lights_day_dim(
            interior ? (byte)1 : (byte)0, hasAreaDiffuse ? (byte)1 : (byte)0,
            diffuse.X, diffuse.Y, diffuse.Z, dayLow, dayHigh, daylight);

    internal static float P18PassLightLightsSphereAlpha(float alpha, float radius, float dist)
        => cxrs_p18_pass_light_lights_sphere_alpha(alpha, radius, dist);

    internal static float P18PassLightLightsSphereEnergy(float alpha, float alphaP)
        => cxrs_p18_pass_light_lights_sphere_energy(alpha, alphaP);

    internal static float P18PassLightLightsSpherePeak(float alpha, float alphaP)
        => cxrs_p18_pass_light_lights_sphere_peak(alpha, alphaP);

    internal static RustLightPerspectiveOut P18PassLightLightsTryPerspective(float m11, float m22, float m33, float m34, float m43)
    {
        RustLightPerspectiveOut o = default;
        cxrs_p18_pass_light_lights_try_perspective(m11, m22, m33, m34, m43, &o);
        return o;
    }

    internal static RustLightOrderOut P18PassLightLightsOrder(
        int count, ReadOnlySpan<Vector4> posRanges, ReadOnlySpan<Vector3> colors,
        ReadOnlySpan<int> slots, ReadOnlySpan<byte> ambients, Vector3 focus,
        Span<int> outOrder, Span<float> scratchKeys)
    {
        if (count <= 0) return default;
        RustLightOrderOut o = default;
        fixed (Vector4* pp = posRanges)
        fixed (Vector3* cp = colors)
        fixed (int* sp = slots)
        fixed (byte* ap = ambients)
        fixed (int* op = outOrder)
        fixed (float* kp = scratchKeys)
        {
            cxrs_p18_pass_light_lights_order(
                (nuint)count, pp, cp, sp, ap, focus.X, focus.Y, focus.Z, op, kp, &o);
        }
        return o;
    }

    /// <summary>Step the light volume's baked set over this frame's lights and move the baked ones to the back of
    /// <paramref name="order"/>. <paramref name="reach"/> is the share of a light's radius that lights (0 = all of it).</summary>
    internal static RustLightVolumeOut LightVolumeStep(
        ReadOnlySpan<IntPtr> ids, ReadOnlySpan<Vector4> posRanges, ReadOnlySpan<Vector3> colors,
        ReadOnlySpan<byte> ambients, float reach, bool enabled, Span<int> order)
    {
        int count = Math.Min(Math.Min(ids.Length, posRanges.Length), Math.Min(colors.Length, ambients.Length));
        RustLightVolumeOut o = default;
        fixed (IntPtr* ip = ids)
        fixed (Vector4* pp = posRanges)
        fixed (Vector3* cp = colors)
        fixed (byte* ap = ambients)
        fixed (int* op = order)
        {
            if (cxrs_light_volume_step((nuint)count, (ulong*)ip, pp, cp, ap, reach, enabled ? (byte)1 : (byte)0,
                                       op, (nuint)order.Length, &o) == 0)
                o = new RustLightVolumeOut { Live = order.Length };
        }
        return o;
    }

    // ---- FogVolume, FogVolume.TileMask & SceneFog ----

    internal static bool P18PassLightFogRuns(bool raining, bool vfogOn)
        => cxrs_p18_pass_light_fog_runs(raining ? (byte)1 : (byte)0, vfogOn ? (byte)1 : (byte)0) != 0;

    internal static bool P18PassLightFogTileMaskSetBit(Span<uint> rows, int gx, int gy)
    {
        if (rows.Length == 0) return false;
        fixed (uint* p = rows)
            return cxrs_p18_pass_light_fog_tile_mask_set_bit(p, (nuint)rows.Length, gx, gy) != 0;
    }

    internal static RustFogMediumOut P18PassLightFogMediumFor(bool on, float start, float end, float far, float haze, float eyeToPlayer, float intensity)
    {
        RustFogMediumOut o = default;
        cxrs_p18_pass_light_fog_medium_for(on ? (byte)1 : (byte)0, start, end, far, haze, eyeToPlayer, intensity, &o);
        return o;
    }

    internal static float P18PassLightFogFarView(float far, bool vfogOn, bool on, float farView, float eyeToPlayer)
        => cxrs_p18_pass_light_fog_far_view(far, vfogOn ? (byte)1 : (byte)0, on ? (byte)1 : (byte)0, farView, eyeToPlayer);

    internal static float P18PassLightFogOpaqueDistance(bool on, float start, float end, float haze, float eyeToPlayer, float intensity)
        => cxrs_p18_pass_light_fog_opaque_distance(on ? (byte)1 : (byte)0, start, end, haze, eyeToPlayer, intensity);

    internal static Vector3 P18PassLightFogAmbient(bool fogOn, Vector3 fogCol, bool haveSky, Vector3 skyCol, Vector3 areaAmb, float skyMix)
    {
        RustVec3Out o = default;
        cxrs_p18_pass_light_fog_ambient(
            fogOn ? (byte)1 : (byte)0, fogCol.X, fogCol.Y, fogCol.Z,
            haveSky ? (byte)1 : (byte)0, skyCol.X, skyCol.Y, skyCol.Z,
            areaAmb.X, areaAmb.Y, areaAmb.Z, skyMix, &o);
        return new Vector3(o.X, o.Y, o.Z);
    }

    internal static Vector4 P18PassLightFogSunShare(bool interior, bool blind, bool haveDiffuse, Vector3 diffuse, float sunScale, float day, float strength)
    {
        RustFogSunShareOut o = default;
        cxrs_p18_pass_light_fog_sun_share(
            interior ? (byte)1 : (byte)0, blind ? (byte)1 : (byte)0,
            haveDiffuse ? (byte)1 : (byte)0, diffuse.X, diffuse.Y, diffuse.Z,
            sunScale, day, strength, &o);
        return new Vector4(o.X, o.Y, o.Z, o.W);
    }

    internal static float P18PassLightSceneFogEffectiveStart(float start, float end, bool radial, bool hasAreaAmount, float fogAmount, float density)
        => cxrs_p18_pass_light_scene_fog_effective_start(
            start, end, radial ? (byte)1 : (byte)0, hasAreaAmount ? (byte)1 : (byte)0, fogAmount, density);

    internal static float P18PassLightSceneFogOpaqueDistance(bool vfogOn, bool on, float start, float end, float haze, float heightK, float cullZ, float eyeToPlayer, float intensity)
        => cxrs_p18_pass_light_scene_fog_opaque_distance(
            vfogOn ? (byte)1 : (byte)0, on ? (byte)1 : (byte)0, start, end, haze, heightK, cullZ, eyeToPlayer, intensity);

    internal static float P18PassLightSceneFogFarForFog(float far, bool originPlayer, bool vfogOn, bool on, float start, float end, float haze, float heightK, float cullZ, float eyeToPlayer, float intensity)
        => cxrs_p18_pass_light_scene_fog_far_for_fog(
            far, originPlayer ? (byte)1 : (byte)0, vfogOn ? (byte)1 : (byte)0,
            on ? (byte)1 : (byte)0, start, end, haze, heightK, cullZ, eyeToPlayer, intensity);

    // ---- LutFormat, LutPass & LutPolicy ----

    internal static string? P18PassLightLutSanitizeResRef(string? raw)
    {
        if (string.IsNullOrEmpty(raw)) return null;
        int maxBytes = Encoding.UTF8.GetMaxByteCount(raw.Length);
        byte[]? rented = maxBytes > 128 ? new byte[maxBytes] : null;
        Span<byte> src = rented is not null ? rented : stackalloc byte[maxBytes];
        int srcLen = Encoding.UTF8.GetBytes(raw.AsSpan(), src);
        Span<byte> dst = stackalloc byte[16];
        nuint outLen;
        fixed (byte* sp = src)
        fixed (byte* dp = dst)
            outLen = cxrs_p18_pass_light_lut_sanitize_resref(sp, (nuint)srcLen, dp, 16);
        return outLen == 0 ? null : Encoding.ASCII.GetString(dst[..(int)outLen]);
    }

    internal static bool P18PassLightLutIsNone(string? raw)
    {
        if (string.IsNullOrEmpty(raw)) return false;
        int maxBytes = Encoding.UTF8.GetMaxByteCount(raw.Length);
        byte[]? rented = maxBytes > 128 ? new byte[maxBytes] : null;
        Span<byte> src = rented is not null ? rented : stackalloc byte[maxBytes];
        int srcLen = Encoding.UTF8.GetBytes(raw.AsSpan(), src);
        fixed (byte* sp = src)
            return cxrs_p18_pass_light_lut_is_none(sp, (nuint)srcLen) != 0;
    }

    internal static RustLutPolicyChoice P18PassLightLutPolicySelect(
        bool enabled, bool hasPolicyArea, bool policyAreaHasResref,
        bool knobEnforced, bool knobIsNone, bool knobValidResref,
        bool hasTableArea, bool tableAreaHasResref,
        bool hasTableWildcard, bool tableWildcardHasResref)
    {
        RustLutPolicyChoice o = default;
        cxrs_p18_pass_light_lut_policy_select(
            enabled ? (byte)1 : (byte)0,
            hasPolicyArea ? (byte)1 : (byte)0, policyAreaHasResref ? (byte)1 : (byte)0,
            knobEnforced ? (byte)1 : (byte)0, knobIsNone ? (byte)1 : (byte)0, knobValidResref ? (byte)1 : (byte)0,
            hasTableArea ? (byte)1 : (byte)0, tableAreaHasResref ? (byte)1 : (byte)0,
            hasTableWildcard ? (byte)1 : (byte)0, tableWildcardHasResref ? (byte)1 : (byte)0,
            &o);
        return o;
    }

    internal static bool P18PassLightLutPolicyCanInsert(bool exists, int count)
        => count >= 0 && cxrs_p18_pass_light_lut_policy_can_insert(exists ? (byte)1 : (byte)0, (nuint)count) != 0;
}
