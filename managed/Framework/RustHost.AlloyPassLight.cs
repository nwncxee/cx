using System;
using System.Numerics;
using System.Runtime.InteropServices;
using System.Text;

namespace CX.Framework;

/// <summary>Dynamic cube bake candidate matching `cx_core::alloy::pass::lighting::CasterDynBakeInput`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustCasterDynBakeInput
{
    public int Rank;
    public int Slot;
    public int Page;
    public int BakeMask;
    public byte Forced;
    public byte Valid;
    private byte _p0, _p1;
}

/// <summary>Indirect draw command matching `cx_core::alloy::pass::lighting::CasterDrawCmd`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustCasterDrawCmd
{
    public uint Count;
    public uint InstanceCount;
    public uint FirstIndex;
    public uint BaseVertex;
    public uint BaseInstance;
}

/// <summary>Admit mover classification matching `cx_core::alloy::pass::lighting::CasterAdmitOut`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustCasterAdmitOut
{
    public byte Mover;
    public byte MoverReason;
    public byte DynNow;
    public byte StaticEvent;
    public byte HeldStill;
    public byte NewMoveHits;
    private byte _p0, _p1;
    public int NewDynStamp;
}

/// <summary>Combined-mode transition outcome matching `cx_core::alloy::pass::lighting::CasterCombinedOut`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustCasterCombinedOut
{
    public byte Combined;
    public byte ForceRekey;
    private byte _p0, _p1;
}

/// <summary>Staging identity snapshot matching `cx_core::alloy::pass::lighting::CasterStagingStamp`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustCasterStagingStamp
{
    public int Frame;
    public int LiveGen;
    public int Epoch;
    public int Collect;
    public int ListVer;
    public int Draws;
    public int Live;
    public byte Valid;
    private byte _p0, _p1, _p2;
}

/// <summary>Telemetry snapshot matching `cx_core::alloy::pass::lighting::CasterTelemetrySnapshot`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustCasterTelemetrySnapshot
{
    public byte Armed;
    private byte _p0, _p1, _p2;
    public int FrameSeq;
    public int CascadeStamp;
    public int CubeStamp;
    public int CoverStamp;
    public int DynPagesUsed;
    public long Why0, Why1, Why2, Why3, Why4, Why5;
    public long CubeDynSkipped;
    public long SunDynSkipped;
    public long CubeDynBakedFaces;
    public long CubeDynBakedPages;
}

/// <summary>Hold-step verdict matching `cx_core::alloy::pass::lighting::LmHoldEvalOut`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustLmHoldEvalOut
{
    public byte ShouldRelease;
    public byte Reason;
    private byte _p0, _p1;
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

/// <summary>Fog tile-mask summary matching `cx_core::alloy::pass::lighting::FogTileMaskOut`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustFogTileMaskOut
{
    public int W;
    public int H;
    public byte Any;
    private byte _p0, _p1, _p2;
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

/// <summary>Volumetric fog bank shape matching `cx_core::alloy::pass::lighting::FogBankOut`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustFogBankOut
{
    public float Floor;
    public float Scale;
    public float Height;
    public float Top;
}

/// <summary>Fog cull reach terms matching `cx_core::alloy::pass::lighting::FogCullReachOut`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustFogCullReachOut
{
    public float Base;
    public float Span;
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

/// <summary>Parsed `.cube` header matching `cx_core::alloy::pass::lighting::LutCubeHeaderOut`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustLutCubeHeaderOut
{
    public byte Err;
    private byte _p0, _p1, _p2;
    public int Size;
    public int EntryCount;
    public int ErrLine;
    public float DomMinX, DomMinY, DomMinZ;
    public float DomMaxX, DomMaxY, DomMaxZ;
    public float ScaleX, ScaleY, ScaleZ;
    public float BiasX, BiasY, BiasZ;
}

/// <summary>POD crossfade state matching `cx_core::alloy::pass::lighting::LutFadeStatePod`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustLutFadeStatePod
{
    public ulong CurId;
    public ulong PrevId;
    public ulong LastWantId;
    public double LastSec;
    public float CurStartW;
    public float CurTargetW;
    public float PrevStartW;
    public float LastWantStrength;
    public float Elapsed;
    public float Duration;
    public byte HasTarget;
    public byte HasTime;
    private byte _p0, _p1, _p2, _p3, _p4, _p5;
}

/// <summary>LUT crossfade output matching `cx_core::alloy::pass::lighting::LutFadeStepOut`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustLutFadeStepOut
{
    public ulong CurId;
    public ulong PrevId;
    public float CurW;
    public float PrevW;
}

public static unsafe partial class RustHost
{
    // =======================================================================
    // 1. CasterPassRustService & CasterPass / CasterGather
    // =======================================================================

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p18_pass_light_caster_init(nint hooks, nint frames);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_light_caster_is_armed();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern void cxrs_p18_pass_light_caster_configure_pool(int dynPagesCap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern int cxrs_p18_pass_light_caster_tick_frame();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern int cxrs_p18_pass_light_caster_frame_seq();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern void cxrs_p18_pass_light_caster_set_frame_seq(int seq);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern void cxrs_p18_pass_light_caster_mark_cascade_fresh();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern void cxrs_p18_pass_light_caster_mark_cube_fresh();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern void cxrs_p18_pass_light_caster_mark_cover_fresh();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_light_caster_cascades_fresh();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_light_caster_cubes_fresh();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern nuint cxrs_p18_pass_light_caster_charge_bake(int family, byte invalidate, byte keyChanged);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern void cxrs_p18_pass_light_caster_add_dyn_telemetry(long cubeSkipped, long sunSkipped, long dynFaces, long dynPages);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_light_caster_snapshot(RustCasterTelemetrySnapshot* outSnap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_light_caster_take_period_telemetry(RustCasterTelemetrySnapshot* outSnap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern int cxrs_p18_pass_light_caster_claim_or_release_dyn_page(int slot, byte split, byte hasDyn, byte off);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_light_caster_combined_transition_slot(int slot, byte split, byte hasDyn, int page, byte off, RustCasterCombinedOut* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern void cxrs_p18_pass_light_caster_free_cube_slot(int slot);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern void cxrs_p18_pass_light_caster_reset_area();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_light_caster_view_stale(byte invalidate, byte keyChanged, byte hadMover, byte hasMover);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_light_caster_degrade_counts(byte invalidate, byte keyChanged, byte staticEvent);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern nuint cxrs_p18_pass_light_caster_charge_bake_index(int family, byte invalidate, byte keyChanged);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_light_caster_should_consume_invalidate(byte flushed, byte sunRan, byte sunScanned, byte cubeRan, byte cubeScanned, byte coverRan, byte skyRan);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_light_caster_dyn_cadence_holds(int rank, int dynFull, int frameSeq, int slot);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_light_caster_sun_dyn_cadence_holds(int cascade, int sunFull, int frameSeq, byte sameFit, byte grass, byte noEvent);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_light_caster_static_cap_holds(int staticCap, int staticBaked, byte baked, byte slotChanged, byte invalidate, byte heldRun);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_light_caster_combined_transition(byte split, byte hasDyn, int page, byte off, byte prevCombined, RustCasterCombinedOut* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern int cxrs_p18_pass_light_caster_drain_reserve(int fadeFrames, int fadeSlots, int cubeLights);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern int cxrs_p18_pass_light_caster_local_cube_pages(int used, int held, int limit);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern int cxrs_p18_pass_light_caster_local_cube_pages_sized(int used, int held, int limit, int faceSize);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern int cxrs_p18_pass_light_caster_local_cube_pages_for_heap(int used, int held, int limit, int faceSize, long heapMib);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern int cxrs_p18_pass_light_caster_static_event_prefix(
        int* eventsPtr, nuint eventsLen, nuint count, nuint firstFresh, byte* dynPtr, nuint dynLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_light_caster_reuse_sun_tail(
        byte clean, byte combined, byte keyChanged, byte hadMover, byte hasMover);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_light_caster_reuse_cube_tail(
        byte clean, byte combined, byte keyChanged, byte hadMover, byte hasMover,
        byte heldOrInactive, byte identicalKey, int slotLastBakeFrame, int frameSeq);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_light_caster_sun_motion_continuous(
        byte invalidate, byte baked, byte fitValid, byte shifted,
        int prevFrame, int frameSeq, int prevSize, int size,
        byte prevUpX, byte upX, byte sameRadius);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_light_caster_within_sun_texel(
        float prevX, float prevY, float prevZ, float liveX, float liveY, float liveZ,
        float radius, float margin, int size);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern void cxrs_p18_pass_light_caster_mark_vk_flushed(int frameSeq);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern void cxrs_p18_pass_light_caster_mark_vk_flush_failed();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern void cxrs_p18_pass_light_caster_mark_cube_static_baked(int slot, int frameSeq);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern void cxrs_p18_pass_light_caster_clear_cube_baked();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern int cxrs_p18_pass_light_caster_cube_last_bake_frame(int slot);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_light_caster_commit_frame_stamps(
        byte flushed, byte refreshed, byte sunOk, byte cubeOk,
        byte hasStaticEvents, byte stableSource, RustCasterStagingStamp* cur);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_light_caster_prev_sun_matches(RustCasterStagingStamp* cur);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_light_caster_prev_cube_matches(RustCasterStagingStamp* cur);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_light_caster_last_split_matches(RustCasterStagingStamp* cur);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern int cxrs_p18_pass_light_caster_select_dyn_bakes(
        RustCasterDynBakeInput* candsPtr, nuint candsLen,
        byte* heldPtr, nuint heldLen,
        int dynFull, int frameSeq, int bakeCap, int nearRanks, int holdMax,
        byte* actionsPtr, nuint actionsLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_light_caster_admit_classify(
        byte isDanglySlot, byte skinnedIn, byte appeared, byte recMoved, byte dangly, byte creature,
        int frameSeq, int dynHold, int prevDynStamp, byte prevMoveHits,
        RustCasterAdmitOut* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_light_caster_validate_indirect_cmd(
        RustCasterDrawCmd* cmd, uint maxIndices, uint maxSlots, byte layered, uint maxViews);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern int cxrs_p18_pass_light_caster_gather_tri_word(int groups, int level);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_light_caster_gather_src_uints(nuint drawN, nuint* outUints);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_light_caster_gather_cmd_bytes(nuint cmdCount, nuint* outBytes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern long cxrs_p18_pass_light_caster_batch_key(int stage, int cut, int vao, int prim, int payload);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern int cxrs_p18_pass_light_caster_stage_of_key(long key);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern int cxrs_p18_pass_light_caster_clear_runs(
        int* layersPtr, nuint layersLen, int* outFirstPtr, int* outCountPtr, nuint outCap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_light_caster_in_fit(
        float dx, float dy, float dz, float r, float dirX, float dirY, float dirZ, float reach, float along);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_light_caster_face_culls(float dSq, float t, float r);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern int cxrs_p18_pass_light_caster_faces_of(
        float px, float py, float pz, float far, float cx, float cy, float cz, float r);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_light_caster_face_bit_set(int mask, int face);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_light_caster_cube_key_changed(
        byte baked, nuint keyId, float kpx, float kpy, float kpz, float keyFar,
        nuint id, float px, float py, float pz, float far);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern float cxrs_p18_pass_light_caster_cube_bake_far(
        byte baked, nuint keyId, float keyFar, nuint id, float far);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern float cxrs_p18_pass_light_caster_hot_pad(float d, int cubeDynSize);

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
        byte capReached, byte enabled, byte silentHold, byte silentCapReached,
        RustLmHoldEvalOut* outRes);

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
    private static extern byte cxrs_p18_pass_light_lights_is_static_word(int w);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern int cxrs_p18_pass_light_lights_decode_slot(int w);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern int cxrs_p18_pass_light_lights_decode_set_index(int w);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern int cxrs_p18_pass_light_lights_cluster_index(int x, int y, int z);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_light_lights_bounds_ok(int vpW, int vpH);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern int cxrs_p18_pass_light_lights_cluster_dispatch_groups(int clusterCount);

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
    private static extern float cxrs_p18_pass_light_lights_overbright_k(float maxc, float overbrightScale);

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
    private static extern byte cxrs_p18_pass_light_fog_tile_mask_build(
        nuint count, byte* livePtr, byte* isBorderPtr, int* gxPtr, int* gyPtr, byte* foggedPtr, byte* blankPtr,
        uint* rowsPtr, nuint rowsLen, RustFogTileMaskOut* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_light_fog_outside_dark(
        nuint count, byte* livePtr, byte* isBorderPtr, int* gxPtr, int* gyPtr, byte* blankPtr,
        byte interior, RustFogTileMaskOut* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern float cxrs_p18_pass_light_fog_zoom(float eyeToPlayer);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern float cxrs_p18_pass_light_fog_wall_span(float s, float e);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_light_fog_medium_for(
        byte on, float start, float end, float far, float haze, float eyeToPlayer, float intensity,
        RustFogMediumOut* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_light_fog_bank_for(float top, byte on, float end, RustFogBankOut* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_light_fog_cull_reach(
        byte on, float start, float end, float haze, float eyeToPlayer, float intensity, RustFogCullReachOut* outRes);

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
    private static extern byte cxrs_p18_pass_light_fog_jitter(long frame, RustVec3Out* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_light_scene_fog_is_black_sky(float x, float y, float z);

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
    private static extern int cxrs_p18_pass_light_lut_cube_texel_count(int size);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern int cxrs_p18_pass_light_lut_cube_float_count(int size);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern int cxrs_p18_pass_light_lut_hald_cube_size(int w, int h);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_light_lut_tga_is_strip(int w, int h);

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

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p18_pass_light_lut_parse_cube(
        byte* rawPtr, nuint rawLen, float* outRgbPtr, nuint outRgbLen, RustLutCubeHeaderOut* outHdr);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    [SuppressGCTransition]
    private static extern byte cxrs_p18_pass_light_lut_step_fade(
        RustLutFadeStatePod* state, ulong wantId, float wantStrength, float fadeSec, double nowSec,
        RustLutFadeStepOut* outStep);

    // =======================================================================
    // Managed Wrappers
    // =======================================================================

    // ---- CasterPassRustService & CasterPass / CasterGather ----

    internal static bool P18PassLightCasterInit(HookService hooks)
        => cxrs_p18_pass_light_caster_init(hooks.RustHandle, FrameRegistry.Global.RustHandle) != 0;

    internal static bool P18PassLightCasterIsArmed() => cxrs_p18_pass_light_caster_is_armed() != 0;
    internal static void P18PassLightCasterConfigurePool(int dynPagesCap) => cxrs_p18_pass_light_caster_configure_pool(dynPagesCap);
    internal static int P18PassLightCasterTickFrame() => cxrs_p18_pass_light_caster_tick_frame();
    internal static int P18PassLightCasterFrameSeq() => cxrs_p18_pass_light_caster_frame_seq();
    internal static void P18PassLightCasterSetFrameSeq(int seq) => cxrs_p18_pass_light_caster_set_frame_seq(seq);
    internal static void P18PassLightCasterMarkCascadeFresh() => cxrs_p18_pass_light_caster_mark_cascade_fresh();
    internal static void P18PassLightCasterMarkCubeFresh() => cxrs_p18_pass_light_caster_mark_cube_fresh();
    internal static void P18PassLightCasterMarkCoverFresh() => cxrs_p18_pass_light_caster_mark_cover_fresh();
    internal static bool P18PassLightCasterCascadesFresh() => cxrs_p18_pass_light_caster_cascades_fresh() != 0;
    internal static bool P18PassLightCasterCubesFresh() => cxrs_p18_pass_light_caster_cubes_fresh() != 0;

    internal static int P18PassLightCasterChargeBake(int family, bool invalidate, bool keyChanged)
        => unchecked((int)cxrs_p18_pass_light_caster_charge_bake(family, invalidate ? (byte)1 : (byte)0, keyChanged ? (byte)1 : (byte)0));

    internal static void P18PassLightCasterAddDynTelemetry(long cubeSkipped, long sunSkipped, long dynFaces, long dynPages)
        => cxrs_p18_pass_light_caster_add_dyn_telemetry(cubeSkipped, sunSkipped, dynFaces, dynPages);

    internal static RustCasterTelemetrySnapshot P18PassLightCasterSnapshot()
    {
        RustCasterTelemetrySnapshot s = default;
        cxrs_p18_pass_light_caster_snapshot(&s);
        return s;
    }

    internal static RustCasterTelemetrySnapshot P18PassLightCasterTakePeriodTelemetry()
    {
        RustCasterTelemetrySnapshot s = default;
        cxrs_p18_pass_light_caster_take_period_telemetry(&s);
        return s;
    }

    internal static int P18PassLightCasterClaimOrReleaseDynPage(int slot, bool split, bool hasDyn, bool off)
        => cxrs_p18_pass_light_caster_claim_or_release_dyn_page(slot, split ? (byte)1 : (byte)0, hasDyn ? (byte)1 : (byte)0, off ? (byte)1 : (byte)0);

    internal static RustCasterCombinedOut P18PassLightCasterCombinedTransitionSlot(int slot, bool split, bool hasDyn, int page, bool off)
    {
        RustCasterCombinedOut o = default;
        cxrs_p18_pass_light_caster_combined_transition_slot(slot, split ? (byte)1 : (byte)0, hasDyn ? (byte)1 : (byte)0, page, off ? (byte)1 : (byte)0, &o);
        return o;
    }

    internal static void P18PassLightCasterFreeCubeSlot(int slot) => cxrs_p18_pass_light_caster_free_cube_slot(slot);
    internal static void P18PassLightCasterResetArea() => cxrs_p18_pass_light_caster_reset_area();

    internal static bool P18PassLightCasterViewStale(bool invalidate, bool keyChanged, bool hadMover, bool hasMover)
        => cxrs_p18_pass_light_caster_view_stale(
            invalidate ? (byte)1 : (byte)0, keyChanged ? (byte)1 : (byte)0,
            hadMover ? (byte)1 : (byte)0, hasMover ? (byte)1 : (byte)0) != 0;

    internal static bool P18PassLightCasterDegradeCounts(bool invalidate, bool keyChanged, bool staticEvent)
        => cxrs_p18_pass_light_caster_degrade_counts(
            invalidate ? (byte)1 : (byte)0, keyChanged ? (byte)1 : (byte)0,
            staticEvent ? (byte)1 : (byte)0) != 0;

    internal static int P18PassLightCasterChargeBakeIndex(int family, bool invalidate, bool keyChanged)
        => unchecked((int)cxrs_p18_pass_light_caster_charge_bake_index(family, invalidate ? (byte)1 : (byte)0, keyChanged ? (byte)1 : (byte)0));

    internal static bool P18PassLightCasterShouldConsumeInvalidate(
        bool flushed, bool sunRan, bool sunScanned, bool cubeRan, bool cubeScanned, bool coverRan, bool skyRan)
        => cxrs_p18_pass_light_caster_should_consume_invalidate(
            flushed ? (byte)1 : (byte)0, sunRan ? (byte)1 : (byte)0, sunScanned ? (byte)1 : (byte)0,
            cubeRan ? (byte)1 : (byte)0, cubeScanned ? (byte)1 : (byte)0,
            coverRan ? (byte)1 : (byte)0, skyRan ? (byte)1 : (byte)0) != 0;

    internal static bool P18PassLightCasterDynCadenceHolds(int rank, int dynFull, int frameSeq, int slot)
        => cxrs_p18_pass_light_caster_dyn_cadence_holds(rank, dynFull, frameSeq, slot) != 0;

    internal static bool P18PassLightCasterSunDynCadenceHolds(int cascade, int sunFull, int frameSeq, bool sameFit, bool grass, bool noEvent)
        => cxrs_p18_pass_light_caster_sun_dyn_cadence_holds(
            cascade, sunFull, frameSeq,
            sameFit ? (byte)1 : (byte)0, grass ? (byte)1 : (byte)0, noEvent ? (byte)1 : (byte)0) != 0;

    internal static bool P18PassLightCasterStaticCapHolds(int staticCap, int staticBaked, bool baked, bool slotChanged, bool invalidate, byte heldRun)
        => cxrs_p18_pass_light_caster_static_cap_holds(
            staticCap, staticBaked, baked ? (byte)1 : (byte)0,
            slotChanged ? (byte)1 : (byte)0, invalidate ? (byte)1 : (byte)0, heldRun) != 0;

    internal static RustCasterCombinedOut P18PassLightCasterCombinedTransition(bool split, bool hasDyn, int page, bool off, bool prevCombined)
    {
        RustCasterCombinedOut o = default;
        cxrs_p18_pass_light_caster_combined_transition(
            split ? (byte)1 : (byte)0, hasDyn ? (byte)1 : (byte)0, page,
            off ? (byte)1 : (byte)0, prevCombined ? (byte)1 : (byte)0, &o);
        return o;
    }

    internal static int P18PassLightCasterDrainReserve(int fadeFrames, int fadeSlots, int cubeLights)
        => cxrs_p18_pass_light_caster_drain_reserve(fadeFrames, fadeSlots, cubeLights);

    internal static int P18PassLightCasterLocalCubePages(int used, int held, int limit)
        => cxrs_p18_pass_light_caster_local_cube_pages(used, held, limit);

    internal static int P18PassLightCasterLocalCubePagesSized(int used, int held, int limit, int faceSize)
        => cxrs_p18_pass_light_caster_local_cube_pages_sized(used, held, limit, faceSize);

    internal static int P18PassLightCasterLocalCubePagesForHeap(int used, int held, int limit, int faceSize, long heapMib)
        => cxrs_p18_pass_light_caster_local_cube_pages_for_heap(used, held, limit, faceSize, heapMib);

    internal static int P18PassLightCasterStaticEventPrefix(Span<int> events, int count, int firstFresh, ReadOnlySpan<bool> dynamicSet)
    {
        if (count <= firstFresh || count <= 0) return count;
        ReadOnlySpan<byte> dynBytes = MemoryMarshal.AsBytes(dynamicSet);
        fixed (int* ep = events)
        fixed (byte* dp = dynBytes)
        {
            int end = cxrs_p18_pass_light_caster_static_event_prefix(
                ep, (nuint)events.Length, (nuint)count, (nuint)firstFresh, dp, (nuint)dynBytes.Length);
            return end < 0 ? count : end;
        }
    }

    internal static bool P18PassLightCasterReuseSunTail(bool clean, bool combined, bool keyChanged, bool hadMover, bool hasMover)
        => cxrs_p18_pass_light_caster_reuse_sun_tail(
            clean ? (byte)1 : (byte)0, combined ? (byte)1 : (byte)0,
            keyChanged ? (byte)1 : (byte)0, hadMover ? (byte)1 : (byte)0, hasMover ? (byte)1 : (byte)0) != 0;

    internal static bool P18PassLightCasterReuseCubeTail(
        bool clean, bool combined, bool keyChanged, bool hadMover, bool hasMover,
        bool heldOrInactive, bool identicalKey, int slotLastBakeFrame, int frameSeq)
        => cxrs_p18_pass_light_caster_reuse_cube_tail(
            clean ? (byte)1 : (byte)0, combined ? (byte)1 : (byte)0,
            keyChanged ? (byte)1 : (byte)0, hadMover ? (byte)1 : (byte)0, hasMover ? (byte)1 : (byte)0,
            heldOrInactive ? (byte)1 : (byte)0, identicalKey ? (byte)1 : (byte)0,
            slotLastBakeFrame, frameSeq) != 0;

    internal static bool P18PassLightCasterSunMotionContinuous(
        bool invalidate, bool baked, bool fitValid, bool shifted,
        int prevFrame, int frameSeq, int prevSize, int size,
        bool prevUpX, bool upX, bool sameRadius)
        => cxrs_p18_pass_light_caster_sun_motion_continuous(
            invalidate ? (byte)1 : (byte)0, baked ? (byte)1 : (byte)0,
            fitValid ? (byte)1 : (byte)0, shifted ? (byte)1 : (byte)0,
            prevFrame, frameSeq, prevSize, size,
            prevUpX ? (byte)1 : (byte)0, upX ? (byte)1 : (byte)0, sameRadius ? (byte)1 : (byte)0) != 0;

    internal static bool P18PassLightCasterWithinSunTexel(Vector3 prev, Vector3 live, float radius, float margin, int size)
        => cxrs_p18_pass_light_caster_within_sun_texel(prev.X, prev.Y, prev.Z, live.X, live.Y, live.Z, radius, margin, size) != 0;

    internal static void P18PassLightCasterMarkVkFlushed(int frameSeq)
        => cxrs_p18_pass_light_caster_mark_vk_flushed(frameSeq);

    internal static void P18PassLightCasterMarkVkFlushFailed()
        => cxrs_p18_pass_light_caster_mark_vk_flush_failed();

    internal static void P18PassLightCasterMarkCubeStaticBaked(int slot, int frameSeq)
        => cxrs_p18_pass_light_caster_mark_cube_static_baked(slot, frameSeq);

    internal static void P18PassLightCasterClearCubeBaked()
        => cxrs_p18_pass_light_caster_clear_cube_baked();

    internal static int P18PassLightCasterCubeLastBakeFrame(int slot)
        => cxrs_p18_pass_light_caster_cube_last_bake_frame(slot);

    internal static void P18PassLightCasterCommitFrameStamps(
        bool flushed, bool refreshed, bool sunOk, bool cubeOk,
        bool hasStaticEvents, bool stableSource, in RustCasterStagingStamp cur)
    {
        fixed (RustCasterStagingStamp* p = &cur)
        {
            cxrs_p18_pass_light_caster_commit_frame_stamps(
                flushed ? (byte)1 : (byte)0, refreshed ? (byte)1 : (byte)0,
                sunOk ? (byte)1 : (byte)0, cubeOk ? (byte)1 : (byte)0,
                hasStaticEvents ? (byte)1 : (byte)0, stableSource ? (byte)1 : (byte)0, p);
        }
    }

    internal static bool P18PassLightCasterPrevSunMatches(in RustCasterStagingStamp cur)
    {
        fixed (RustCasterStagingStamp* p = &cur)
            return cxrs_p18_pass_light_caster_prev_sun_matches(p) != 0;
    }

    internal static bool P18PassLightCasterPrevCubeMatches(in RustCasterStagingStamp cur)
    {
        fixed (RustCasterStagingStamp* p = &cur)
            return cxrs_p18_pass_light_caster_prev_cube_matches(p) != 0;
    }

    internal static bool P18PassLightCasterLastSplitMatches(in RustCasterStagingStamp cur)
    {
        fixed (RustCasterStagingStamp* p = &cur)
            return cxrs_p18_pass_light_caster_last_split_matches(p) != 0;
    }

    internal static int P18PassLightCasterSelectDynBakes(
        ReadOnlySpan<RustCasterDynBakeInput> cands, ReadOnlySpan<byte> held,
        int dynFull, int frameSeq, int bakeCap, int nearRanks, int holdMax,
        Span<byte> actions)
    {
        if (cands.Length == 0) return 0;
        fixed (RustCasterDynBakeInput* cp = cands)
        fixed (byte* hp = held)
        fixed (byte* ap = actions)
        {
            int n = cxrs_p18_pass_light_caster_select_dyn_bakes(
                cp, (nuint)cands.Length, hp, (nuint)held.Length,
                dynFull, frameSeq, bakeCap, nearRanks, holdMax,
                ap, (nuint)actions.Length);
            return n < 0 ? 0 : n;
        }
    }

    internal static RustCasterAdmitOut P18PassLightCasterAdmitClassify(
        bool isDanglySlot, bool skinnedIn, bool appeared, bool recMoved, bool dangly, bool creature,
        int frameSeq, int dynHold, int prevDynStamp, byte prevMoveHits)
    {
        RustCasterAdmitOut o = default;
        cxrs_p18_pass_light_caster_admit_classify(
            isDanglySlot ? (byte)1 : (byte)0, skinnedIn ? (byte)1 : (byte)0,
            appeared ? (byte)1 : (byte)0, recMoved ? (byte)1 : (byte)0,
            dangly ? (byte)1 : (byte)0, creature ? (byte)1 : (byte)0,
            frameSeq, dynHold, prevDynStamp, prevMoveHits, &o);
        return o;
    }

    internal static bool P18PassLightCasterValidateIndirectCmd(in RustCasterDrawCmd cmd, uint maxIndices, uint maxSlots, bool layered, uint maxViews)
    {
        RustCasterDrawCmd copy = cmd;
        return cxrs_p18_pass_light_caster_validate_indirect_cmd(&copy, maxIndices, maxSlots, layered ? (byte)1 : (byte)0, maxViews) != 0;
    }

    internal static int P18PassLightCasterGatherTriWord(int groups, int level)
        => cxrs_p18_pass_light_caster_gather_tri_word(groups, level);

    internal static bool P18PassLightCasterGatherSrcUints(nuint drawN, out nuint uints)
    {
        nuint v = 0;
        bool ok = cxrs_p18_pass_light_caster_gather_src_uints(drawN, &v) != 0;
        uints = v;
        return ok;
    }

    internal static bool P18PassLightCasterGatherCmdBytes(nuint cmdCount, out nuint bytes)
    {
        nuint v = 0;
        bool ok = cxrs_p18_pass_light_caster_gather_cmd_bytes(cmdCount, &v) != 0;
        bytes = v;
        return ok;
    }

    internal static long P18PassLightCasterBatchKey(int stage, int cut, int vao, int prim, int payload)
        => cxrs_p18_pass_light_caster_batch_key(stage, cut, vao, prim, payload);

    internal static int P18PassLightCasterStageOfKey(long key)
        => cxrs_p18_pass_light_caster_stage_of_key(key);

    internal static bool P18PassLightCasterInFit(float dx, float dy, float dz, float r, Vector3 dir, float reach, float along)
        => cxrs_p18_pass_light_caster_in_fit(dx, dy, dz, r, dir.X, dir.Y, dir.Z, reach, along) != 0;

    internal static bool P18PassLightCasterFaceCulls(float dSq, float t, float r)
        => cxrs_p18_pass_light_caster_face_culls(dSq, t, r) != 0;

    internal static int P18PassLightCasterFacesOf(Vector3 p, float far, float cx, float cy, float cz, float r)
        => cxrs_p18_pass_light_caster_faces_of(p.X, p.Y, p.Z, far, cx, cy, cz, r);

    internal static bool P18PassLightCasterFaceBitSet(int mask, int face)
        => cxrs_p18_pass_light_caster_face_bit_set(mask, face) != 0;

    internal static bool P18PassLightCasterCubeKeyChanged(bool baked, nuint keyId, Vector3 keyPos, float keyFar, nuint id, Vector3 pos, float far)
        => cxrs_p18_pass_light_caster_cube_key_changed(
            baked ? (byte)1 : (byte)0, keyId, keyPos.X, keyPos.Y, keyPos.Z, keyFar,
            id, pos.X, pos.Y, pos.Z, far) != 0;

    internal static float P18PassLightCasterCubeBakeFar(bool baked, nuint keyId, float keyFar, nuint id, float far)
        => cxrs_p18_pass_light_caster_cube_bake_far(baked ? (byte)1 : (byte)0, keyId, keyFar, id, far);

    internal static float P18PassLightCasterHotPad(float d, int cubeDynSize)
        => cxrs_p18_pass_light_caster_hot_pad(d, cubeDynSize);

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
        bool capReached, bool enabled, bool silentHold, bool silentCapReached)
    {
        RustLmHoldEvalOut o = default;
        cxrs_p18_pass_light_lm_hold_step_verdict(
            baselineIn ? (byte)1 : (byte)0, idleUnderHold ? (byte)1 : (byte)0,
            idleOut ? (byte)1 : (byte)0, noRectSource ? (byte)1 : (byte)0,
            capReached ? (byte)1 : (byte)0, enabled ? (byte)1 : (byte)0,
            silentHold ? (byte)1 : (byte)0, silentCapReached ? (byte)1 : (byte)0, &o);
        return o;
    }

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

    internal static bool P18PassLightLightsIsStaticWord(int w) => cxrs_p18_pass_light_lights_is_static_word(w) != 0;
    internal static int P18PassLightLightsDecodeSlot(int w) => cxrs_p18_pass_light_lights_decode_slot(w);
    internal static int P18PassLightLightsDecodeSetIndex(int w) => cxrs_p18_pass_light_lights_decode_set_index(w);
    internal static int P18PassLightLightsClusterIndex(int x, int y, int z) => cxrs_p18_pass_light_lights_cluster_index(x, y, z);
    internal static bool P18PassLightLightsBoundsOk(int vpW, int vpH) => cxrs_p18_pass_light_lights_bounds_ok(vpW, vpH) != 0;
    internal static int P18PassLightLightsClusterDispatchGroups(int clusterCount) => cxrs_p18_pass_light_lights_cluster_dispatch_groups(clusterCount);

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

    internal static float P18PassLightLightsOverbrightK(float maxc, float overbrightScale)
        => cxrs_p18_pass_light_lights_overbright_k(maxc, overbrightScale);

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

    internal static float P18PassLightFogZoom(float eyeToPlayer) => cxrs_p18_pass_light_fog_zoom(eyeToPlayer);
    internal static float P18PassLightFogWallSpan(float s, float e) => cxrs_p18_pass_light_fog_wall_span(s, e);

    internal static RustFogMediumOut P18PassLightFogMediumFor(bool on, float start, float end, float far, float haze, float eyeToPlayer, float intensity)
    {
        RustFogMediumOut o = default;
        cxrs_p18_pass_light_fog_medium_for(on ? (byte)1 : (byte)0, start, end, far, haze, eyeToPlayer, intensity, &o);
        return o;
    }

    internal static RustFogBankOut P18PassLightFogBankFor(float top, bool on, float end)
    {
        RustFogBankOut o = default;
        cxrs_p18_pass_light_fog_bank_for(top, on ? (byte)1 : (byte)0, end, &o);
        return o;
    }

    internal static RustFogCullReachOut P18PassLightFogCullReach(bool on, float start, float end, float haze, float eyeToPlayer, float intensity)
    {
        RustFogCullReachOut o = default;
        cxrs_p18_pass_light_fog_cull_reach(on ? (byte)1 : (byte)0, start, end, haze, eyeToPlayer, intensity, &o);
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

    internal static Vector3 P18PassLightFogJitter(long frame)
    {
        RustVec3Out o = default;
        cxrs_p18_pass_light_fog_jitter(frame, &o);
        return new Vector3(o.X, o.Y, o.Z);
    }

    internal static bool P18PassLightSceneFogIsBlackSky(Vector3 c)
        => cxrs_p18_pass_light_scene_fog_is_black_sky(c.X, c.Y, c.Z) != 0;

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

    internal static int P18PassLightLutCubeTexelCount(int size) => cxrs_p18_pass_light_lut_cube_texel_count(size);
    internal static int P18PassLightLutCubeFloatCount(int size) => cxrs_p18_pass_light_lut_cube_float_count(size);
    internal static int P18PassLightLutHaldCubeSize(int w, int h) => cxrs_p18_pass_light_lut_hald_cube_size(w, h);
    internal static bool P18PassLightLutTgaIsStrip(int w, int h) => cxrs_p18_pass_light_lut_tga_is_strip(w, h) != 0;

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

    internal static RustLutCubeHeaderOut P18PassLightLutParseCubeHeader(ReadOnlySpan<byte> raw)
    {
        RustLutCubeHeaderOut h = default;
        fixed (byte* p = raw)
            cxrs_p18_pass_light_lut_parse_cube(p, (nuint)raw.Length, null, 0, &h);
        return h;
    }

    internal static RustLutCubeHeaderOut P18PassLightLutParseCube(ReadOnlySpan<byte> raw, Span<float> outRgb)
    {
        RustLutCubeHeaderOut h = default;
        fixed (byte* p = raw)
        fixed (float* rp = outRgb)
            cxrs_p18_pass_light_lut_parse_cube(p, (nuint)raw.Length, rp, (nuint)outRgb.Length, &h);
        return h;
    }

    internal static RustLutFadeStepOut P18PassLightLutStepFade(
        ref RustLutFadeStatePod state, ulong wantId, float wantStrength, float fadeSec, double nowSec)
    {
        RustLutFadeStepOut o = default;
        fixed (RustLutFadeStatePod* sp = &state)
            cxrs_p18_pass_light_lut_step_fade(sp, wantId, wantStrength, fadeSec, nowSec, &o);
        return o;
    }
}
