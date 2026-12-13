using System;
using System.Runtime.InteropServices;
using System.Text;

namespace CX.Framework;

/// <summary>NV hardware latency timing accumulator matching <c>cx_core::vk_backend_core::NvTimingAccum</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustP16VkNvTimingAccum
{
    public ulong LastPresentId;
    public ulong RenderUsSum;
    public ulong QueueUsSum;
    public int SampleCount;
    private int _pad;
}

/// <summary>NV render-submit bracket plan matching <c>cx_core::vk_backend_core::BeginRenderSubmitPlan</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustP16VkBeginRenderSubmitPlan
{
    public ulong SimEndId;
    public ulong NewFrameId;
    public byte EmitSimEnd;
    public byte EmitRenderStart;
    public byte NewInSim;
    public byte NewInRender;
    private byte _p0, _p1, _p2, _p3;
}

/// <summary>Pre-present marker plan matching <c>cx_core::vk_backend_core::BeforePresentPlan</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustP16VkBeforePresentPlan
{
    public ulong PresentId;
    public ulong NewFrameId;
    public byte Action;
    public byte NewAmdInputSent;
    private byte _p0, _p1, _p2, _p3, _p4, _p5;
}

/// <summary>Post-present state update plan matching <c>cx_core::vk_backend_core::AfterPresentPlan</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustP16VkAfterPresentPlan
{
    public ulong NewLastPresentId;
    public int NewPollTick;
    public byte Presented;
    public byte EmitPresentEnd;
    public byte PollTimings;
    private byte _pad;
}

/// <summary>Low-latency sleep plan matching <c>cx_core::vk_backend_core::SleepPlan</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustP16VkSleepPlan
{
    public ulong NewFrameId;
    public ulong NextSleepVal;
    public byte Action;
    private byte _p0, _p1, _p2, _p3, _p4, _p5, _p6;
}

/// <summary>NV sleep mode change result matching <c>cx_core::vk_backend_core::NvModeApplied</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustP16VkNvModeApplied
{
    public ulong NewMinPresentId;
    public int NewAppliedMode;
    public byte ResetTimings;
    private byte _p0, _p1, _p2;
}

/// <summary>Swapchain surface extent plan matching <c>cx_core::vk_backend_core::SurfaceExtentPlan</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustP16VkSurfaceExtentPlan
{
    public uint Width;
    public uint Height;
    public byte Dictated;
    public byte Empty;
    private byte _p0, _p1;
}

/// <summary>Top-down flipped scissor rows matching <c>cx_core::vk_backend_core::FlipRowsResult</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustP16VkFlipRowsResult
{
    public int Y;
    public int H;
}

/// <summary>Resize settle/wobble debounce state matching <c>cx_core::vk_backend_core::SizeSettleState</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustP16VkSizeSettleState
{
    public int WantA;
    public int WantB;
    public int WantC;
    public int WantD;
    public int Held;
    private int _pad;
}

/// <summary>VRAM heap cap distribution result matching <c>cx_core::vk_backend_core::HeapLimitResult</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustP16VkHeapLimitResult
{
    public long CardBytes;
    public byte Applied;
    private byte _p0, _p1, _p2, _p3, _p4, _p5, _p6;
}

/// <summary>Pass timestamp state matching <c>cx_core::vk_backend_core::PassTsState</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustP16VkPassTsState
{
    public int PairCount;
    public int Depth;
    public byte Active;
    private byte _p0, _p1, _p2;
}

/// <summary>Frame upload/translation peak state matching <c>cx_core::vk_backend_core::FramePeakState</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustP16VkFramePeakState
{
    public long FrameBytesMark;
    public long FrameTicksMark;
    public long PeakBytes;
    public long PeakTicks;
}

/// <summary>Pass timestamp command action matching <c>cx_core::vk_backend_core::PassTsAction</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustP16VkPassTsAction
{
    public uint QueryIndex;
    public byte Emit;
    private byte _p0, _p1, _p2;
}

/// <summary>FNV-1a 64-bit hash and trimmed length matching <c>cx_core::vk_backend_core::Fnv64TrimResult</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustP16VkFnv64TrimResult
{
    public ulong Hash;
    public nuint TrimmedLen;
}

/// <summary>Pipeline tally increment plan matching <c>cx_core::vk_backend_core::TallyRecordPlan</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustP16VkTallyRecordPlan
{
    public byte IncHeld;
    public byte IncFeatHeld;
    public byte IncFeatFrame;
    public byte IncFrame;
    public byte IncMaterial;
    public byte IncAfterLift;
    public byte PushMissed;
    public byte IncOthersAfterLift;
    public byte PushOthers;
    private byte _p0, _p1, _p2;
}

/// <summary>Transfer->graphics handover scope matching <c>cx_core::vk_backend_core::HandoverScope</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustP16VkHandoverScope
{
    public ulong SrcStage;
    public ulong SrcAccess;
    public ulong DstStage;
    public ulong DstAccess;
}

/// <summary>Destination copy extent matching <c>cx_core::vk_backend_core::CopyDstExtent</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustP16VkCopyDstExtent
{
    public int W;
    public int H;
}

/// <summary>Image copy region bounds check matching <c>cx_core::vk_backend_core::ImageRegionCheck</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustP16VkImageRegionCheck
{
    public int Lw;
    public int Lh;
    public int Ld;
    public int EffLayers;
    public byte Code;
    private byte _p0, _p1, _p2;
}

/// <summary>Depth range clamp/validation result matching <c>cx_core::vk_backend_core::DepthRangeF32</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustP16VkDepthRangeF32
{
    public float Min;
    public float Max;
    public byte Valid;
    private byte _p0, _p1, _p2;
}

/// <summary>Clamped FSR dispatch parameters matching <c>cx_core::vk_backend_core::FsrClampedParams</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustP16VkFsrClampedParams
{
    public float JitterX;
    public float JitterY;
    public float FrameMs;
    public float FovY;
    public float Sharpness;
    public float ReactiveScale;
}

/// <summary>
/// Phase 16 Slice 4 managed-to-Rust bridge for <c>VkBackend</c> state machines, schedulers,
/// residency/memory/cache gates, timing/tally/stall/depth-range, transfer/copy/readback, and FFX planning
/// (<c>rust/cx_ffi/src/vk_backend_p16.rs</c>).
/// </summary>
public static unsafe partial class RustHost
{
    // ---- Constants mirroring cx_core::vk_backend_core ----

    internal const byte P16VkLatSyncNop = 0;
    internal const byte P16VkLatSyncMarkSwapStale = 1;
    internal const byte P16VkLatSyncApplyNvMode = 2;
    internal const byte P16VkLatSyncSendAmdOff = 3;

    internal const byte P16VkLatBeforeNone = 0;
    internal const byte P16VkLatBeforeAmdPresent = 1;
    internal const byte P16VkLatBeforeNvPresentStart = 2;

    internal const byte P16VkLatSleepNop = 0;
    internal const byte P16VkLatSleepNvSimOnly = 1;
    internal const byte P16VkLatSleepNvSleepAndSim = 2;
    internal const byte P16VkLatSleepAmdInput = 3;

    internal const byte P16VkSurfaceOk = 0;
    internal const byte P16VkSurfaceNoColorAttachment = 1;
    internal const byte P16VkSurfaceNoTransferDst = 2;

    internal const byte P16VkPresentOk = 0;
    internal const byte P16VkPresentStale = 1;
    internal const byte P16VkPresentFault = 2;

    internal const byte P16VkOverflowRefuse = 0;
    internal const byte P16VkOverflowSystemRam = 1;

    internal const byte P16VkHoldTransNone = 0;
    internal const byte P16VkHoldTransLift = 1;
    internal const byte P16VkHoldTransEnter = 2;
    internal const byte P16VkHoldTransEnterAndClose = 3;

    internal const byte P16VkStallTransfer = 0;
    internal const byte P16VkStallAsync = 1;
    internal const byte P16VkStallAcquire = 2;
    internal const byte P16VkStallGpu = 3;

    internal const byte P16VkCopySizeOk = 0;
    internal const byte P16VkCopySizeBlockVsTexel = 1;
    internal const byte P16VkCopySizeDiffBlocks = 2;
    internal const byte P16VkCopySizeDiffTexels = 3;

    internal const byte P16VkRegionOk = 0;
    internal const byte P16VkRegionBadMip = 1;
    internal const byte P16VkRegionBadSlice = 2;
    internal const byte P16VkRegionBadLayer = 3;
    internal const byte P16VkRegionBadXy = 4;

    internal const byte P16VkWhenDoneKeep = 0;
    internal const byte P16VkWhenDoneFireRan = 1;
    internal const byte P16VkWhenDoneFireNeverRan = 2;

    internal const byte P16VkFfxReadyRefused = 0;
    internal const byte P16VkFfxReadyKeep = 1;
    internal const byte P16VkFfxReadyNeedCreate = 2;
    internal const byte P16VkFfxReadyNeedReplace = 3;

    internal const byte P16VkDofOk = 0;
    internal const byte P16VkDofNoSubgroupOps = 1;
    internal const byte P16VkDofNoLinearDepth = 2;

    // ---- 1. Latency ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p16_vk_pick_low_latency(
        uint vendorId, byte hasNvExt, byte hasPresentIdExt, byte hasPresentIdFeature, byte hasAmdExt, byte hasAmdFeature);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern ulong cxrs_p16_vk_next_present_id(ulong frameId, ulong lastPresentId);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern ulong cxrs_p16_vk_next_submit_present_id(ulong frameId, ulong lastSubmitId);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern uint cxrs_p16_vk_min_interval_us(uint maxFps);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p16_vk_accumulate_nv_timing(
        ulong presentId, ulong simStartUs, ulong renderSubmitEndUs, ulong gpuStartUs, ulong gpuEndUs,
        ulong minPresentId, RustP16VkNvTimingAccum* acc);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p16_vk_latency_sync_plan(
        byte kind, byte enabled, byte hasSwapchain, byte swapchainArmed, int appliedMode);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p16_vk_latency_nv_mode_applied(
        int appliedMode, byte enabled, ulong frameId, RustP16VkNvModeApplied* outPlan);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p16_vk_latency_begin_render_submit(
        byte nvSwapArmed, byte inSim, byte inRender, ulong frameId, ulong lastPresentId, RustP16VkBeginRenderSubmitPlan* outPlan);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p16_vk_latency_before_present(
        byte kind, byte enabled, byte amdInputSent, byte nvSwapArmed, ulong frameId, ulong lastPresentId, RustP16VkBeforePresentPlan* outPlan);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p16_vk_latency_after_present(
        byte nvSwapArmed, byte canTimings, ulong presentId, int vkResult, ulong lastPresentId, int pollTick, RustP16VkAfterPresentPlan* outPlan);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p16_vk_latency_sleep_plan(
        byte kind, byte lowLatency, byte swapReady, byte swapchainArmed, byte nvSleepActive, byte presentedSinceSleep,
        ulong frameId, ulong lastPresentId, ulong sleepVal, RustP16VkSleepPlan* outPlan);

    internal static byte P16VkPickLowLatency(uint vendorId, bool hasNvExt, bool hasPresentIdExt, bool hasPresentIdFeature, bool hasAmdExt, bool hasAmdFeature)
        => cxrs_p16_vk_pick_low_latency(vendorId, hasNvExt ? (byte)1 : (byte)0, hasPresentIdExt ? (byte)1 : (byte)0,
            hasPresentIdFeature ? (byte)1 : (byte)0, hasAmdExt ? (byte)1 : (byte)0, hasAmdFeature ? (byte)1 : (byte)0);

    internal static ulong P16VkNextPresentId(ulong frameId, ulong lastPresentId)
        => cxrs_p16_vk_next_present_id(frameId, lastPresentId);

    internal static ulong P16VkNextSubmitPresentId(ulong frameId, ulong lastSubmitId)
        => cxrs_p16_vk_next_submit_present_id(frameId, lastSubmitId);

    internal static uint P16VkMinIntervalUs(uint maxFps) => cxrs_p16_vk_min_interval_us(maxFps);

    internal static bool P16VkAccumulateNvTiming(
        ulong presentId, ulong simStartUs, ulong renderSubmitEndUs, ulong gpuStartUs, ulong gpuEndUs,
        ulong minPresentId, ref RustP16VkNvTimingAccum acc)
    {
        fixed (RustP16VkNvTimingAccum* p = &acc)
            return cxrs_p16_vk_accumulate_nv_timing(presentId, simStartUs, renderSubmitEndUs, gpuStartUs, gpuEndUs, minPresentId, p) != 0;
    }

    internal static byte P16VkLatencySyncPlan(byte kind, bool enabled, bool hasSwapchain, bool swapchainArmed, int appliedMode)
        => cxrs_p16_vk_latency_sync_plan(kind, enabled ? (byte)1 : (byte)0, hasSwapchain ? (byte)1 : (byte)0, swapchainArmed ? (byte)1 : (byte)0, appliedMode);

    internal static RustP16VkNvModeApplied P16VkLatencyNvModeApplied(int appliedMode, bool enabled, ulong frameId)
    {
        RustP16VkNvModeApplied res = default;
        cxrs_p16_vk_latency_nv_mode_applied(appliedMode, enabled ? (byte)1 : (byte)0, frameId, &res);
        return res;
    }

    internal static RustP16VkBeginRenderSubmitPlan P16VkLatencyBeginRenderSubmit(bool nvSwapArmed, bool inSim, bool inRender, ulong frameId, ulong lastPresentId)
    {
        RustP16VkBeginRenderSubmitPlan res = default;
        cxrs_p16_vk_latency_begin_render_submit(nvSwapArmed ? (byte)1 : (byte)0, inSim ? (byte)1 : (byte)0, inRender ? (byte)1 : (byte)0, frameId, lastPresentId, &res);
        return res;
    }

    internal static RustP16VkBeforePresentPlan P16VkLatencyBeforePresent(byte kind, bool enabled, bool amdInputSent, bool nvSwapArmed, ulong frameId, ulong lastPresentId)
    {
        RustP16VkBeforePresentPlan res = default;
        cxrs_p16_vk_latency_before_present(kind, enabled ? (byte)1 : (byte)0, amdInputSent ? (byte)1 : (byte)0, nvSwapArmed ? (byte)1 : (byte)0, frameId, lastPresentId, &res);
        return res;
    }

    internal static RustP16VkAfterPresentPlan P16VkLatencyAfterPresent(bool nvSwapArmed, bool canTimings, ulong presentId, int vkResult, ulong lastPresentId, int pollTick)
    {
        RustP16VkAfterPresentPlan res = default;
        cxrs_p16_vk_latency_after_present(nvSwapArmed ? (byte)1 : (byte)0, canTimings ? (byte)1 : (byte)0, presentId, vkResult, lastPresentId, pollTick, &res);
        return res;
    }

    internal static RustP16VkSleepPlan P16VkLatencySleepPlan(
        byte kind, bool lowLatency, bool swapReady, bool swapchainArmed, bool nvSleepActive, bool presentedSinceSleep,
        ulong frameId, ulong lastPresentId, ulong sleepVal)
    {
        RustP16VkSleepPlan res = default;
        cxrs_p16_vk_latency_sleep_plan(kind, lowLatency ? (byte)1 : (byte)0, swapReady ? (byte)1 : (byte)0,
            swapchainArmed ? (byte)1 : (byte)0, nvSleepActive ? (byte)1 : (byte)0, presentedSinceSleep ? (byte)1 : (byte)0,
            frameId, lastPresentId, sleepVal, &res);
        return res;
    }

    // ---- 2. Present, Swapchain, Resize & Screen ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern int cxrs_p16_vk_present_mode_for_interval(int interval);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern int cxrs_p16_vk_select_present_mode(int want, byte hasWant, byte hasMailbox);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p16_vk_create_refusal_holds(int vkResult, int waits);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p16_vk_chain_fits(
        byte live, byte stale, byte dictated, int haveMode, int haveW, int haveH, int wantMode, int wantW, int wantH);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p16_vk_surface_extent(
        uint curW, uint curH, uint minW, uint minH, uint maxW, uint maxH, int wantW, int wantH, RustP16VkSurfaceExtentPlan* outPlan);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern uint cxrs_p16_vk_swapchain_image_count(uint minImageCount, uint maxImageCount, uint desired);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p16_vk_surface_refusal(uint usageFlags);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p16_vk_present_result_action(int vkResult);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p16_vk_surface_format_ok(int vkFormat, int colorSpace);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p16_vk_flip_rows(int height, int y, int h, RustP16VkFlipRowsResult* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p16_vk_size_settle_step(RustP16VkSizeSettleState* state, int a, int b, int c, int d);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern void cxrs_p16_vk_size_settle_clear(RustP16VkSizeSettleState* state);

    internal static int P16VkPresentModeForInterval(int interval) => cxrs_p16_vk_present_mode_for_interval(interval);

    internal static int P16VkSelectPresentMode(int want, bool hasWant, bool hasMailbox)
        => cxrs_p16_vk_select_present_mode(want, hasWant ? (byte)1 : (byte)0, hasMailbox ? (byte)1 : (byte)0);

    internal static bool P16VkCreateRefusalHolds(int vkResult, int waits)
        => cxrs_p16_vk_create_refusal_holds(vkResult, waits) != 0;

    internal static bool P16VkChainFits(bool live, bool stale, bool dictated, int haveMode, int haveW, int haveH, int wantMode, int wantW, int wantH)
        => cxrs_p16_vk_chain_fits(live ? (byte)1 : (byte)0, stale ? (byte)1 : (byte)0, dictated ? (byte)1 : (byte)0,
            haveMode, haveW, haveH, wantMode, wantW, wantH) != 0;

    internal static RustP16VkSurfaceExtentPlan P16VkSurfaceExtent(
        uint curW, uint curH, uint minW, uint minH, uint maxW, uint maxH, int wantW, int wantH)
    {
        RustP16VkSurfaceExtentPlan res = default;
        cxrs_p16_vk_surface_extent(curW, curH, minW, minH, maxW, maxH, wantW, wantH, &res);
        return res;
    }

    internal static uint P16VkSwapchainImageCount(uint minImageCount, uint maxImageCount, uint desired)
        => cxrs_p16_vk_swapchain_image_count(minImageCount, maxImageCount, desired);

    internal static byte P16VkSurfaceRefusal(uint usageFlags) => cxrs_p16_vk_surface_refusal(usageFlags);

    internal static byte P16VkPresentResultAction(int vkResult) => cxrs_p16_vk_present_result_action(vkResult);

    internal static bool P16VkSurfaceFormatOk(int vkFormat, int colorSpace)
        => cxrs_p16_vk_surface_format_ok(vkFormat, colorSpace) != 0;

    internal static RustP16VkFlipRowsResult P16VkFlipRows(int height, int y, int h)
    {
        RustP16VkFlipRowsResult res = default;
        cxrs_p16_vk_flip_rows(height, y, h, &res);
        return res;
    }

    internal static bool P16VkSizeSettleStep(ref RustP16VkSizeSettleState state, int a, int b, int c, int d)
    {
        fixed (RustP16VkSizeSettleState* p = &state)
            return cxrs_p16_vk_size_settle_step(p, a, b, c, d) != 0;
    }

    internal static void P16VkSizeSettleClear(ref RustP16VkSizeSettleState state)
    {
        fixed (RustP16VkSizeSettleState* p = &state)
            cxrs_p16_vk_size_settle_clear(p);
    }

    // ---- 3. Residency, Memory & Pipeline Cache ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p16_vk_image_is_high_priority(ushort imageUse);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p16_vk_buffer_is_high_priority(byte memoryKind);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p16_vk_image_overflow_policy(ushort imageUse);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p16_vk_buffer_overflow_policy(byte bufferUse);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p16_vk_is_no_room_result(int vkResult);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p16_vk_room_to_move_back(long deviceBlockBytes, long deviceLocalSize);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p16_vk_should_try_move_back(
        byte hasSpilled, long frame, long nextMoveBack, long deviceBlockBytes, long deviceLocalSize);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern long cxrs_p16_vk_next_move_back_frame(long frame);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p16_vk_is_unified_memory(uint* typeFlags, nuint count);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p16_vk_has_lazy_memory(uint* typeFlags, nuint count);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern long cxrs_p16_vk_image_bytes(byte kind, byte fmt, int w, int h, int d, int mips, int layers, int samples);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p16_vk_compute_heap_limits(
        long capMib, ulong* heapSizes, uint* heapFlags, nuint heapCount, ulong* outLimits, nuint outCap, RustP16VkHeapLimitResult* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern int cxrs_p16_vk_largest_device_local_heap(ulong* heapSizes, uint* heapFlags, nuint heapCount);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern nuint cxrs_p16_vk_normalize_owner_label(byte* labelPtr, nuint labelLen, byte* outPtr, nuint outCap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p16_vk_pipeline_cache_can_start_save(byte dirty, byte hasCache, byte wait, byte writerAlive);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p16_vk_pipeline_cache_size_valid(nuint dataSize);

    internal static bool P16VkImageIsHighPriority(ushort imageUse) => cxrs_p16_vk_image_is_high_priority(imageUse) != 0;

    internal static bool P16VkBufferIsHighPriority(byte memoryKind) => cxrs_p16_vk_buffer_is_high_priority(memoryKind) != 0;

    internal static byte P16VkImageOverflowPolicy(ushort imageUse) => cxrs_p16_vk_image_overflow_policy(imageUse);

    internal static byte P16VkBufferOverflowPolicy(byte bufferUse) => cxrs_p16_vk_buffer_overflow_policy(bufferUse);

    internal static bool P16VkIsNoRoomResult(int vkResult) => cxrs_p16_vk_is_no_room_result(vkResult) != 0;

    internal static bool P16VkRoomToMoveBack(long deviceBlockBytes, long deviceLocalSize)
        => cxrs_p16_vk_room_to_move_back(deviceBlockBytes, deviceLocalSize) != 0;

    internal static bool P16VkShouldTryMoveBack(bool hasSpilled, long frame, long nextMoveBack, long deviceBlockBytes, long deviceLocalSize)
        => cxrs_p16_vk_should_try_move_back(hasSpilled ? (byte)1 : (byte)0, frame, nextMoveBack, deviceBlockBytes, deviceLocalSize) != 0;

    internal static long P16VkNextMoveBackFrame(long frame) => cxrs_p16_vk_next_move_back_frame(frame);

    internal static bool P16VkIsUnifiedMemory(ReadOnlySpan<uint> typeFlags)
    {
        fixed (uint* p = typeFlags)
            return cxrs_p16_vk_is_unified_memory(p, (nuint)typeFlags.Length) != 0;
    }

    internal static bool P16VkHasLazyMemory(ReadOnlySpan<uint> typeFlags)
    {
        fixed (uint* p = typeFlags)
            return cxrs_p16_vk_has_lazy_memory(p, (nuint)typeFlags.Length) != 0;
    }

    internal static long P16VkImageBytes(byte kind, byte fmt, int w, int h, int d, int mips, int layers, int samples)
        => cxrs_p16_vk_image_bytes(kind, fmt, w, h, d, mips, layers, samples);

    internal static RustP16VkHeapLimitResult P16VkComputeHeapLimits(
        long capMib, ReadOnlySpan<ulong> heapSizes, ReadOnlySpan<uint> heapFlags, ulong* outLimits, int outCap)
    {
        RustP16VkHeapLimitResult res = default;
        fixed (ulong* sp = heapSizes)
        fixed (uint* fp = heapFlags)
            cxrs_p16_vk_compute_heap_limits(capMib, sp, fp, (nuint)heapSizes.Length, outLimits, (nuint)outCap, &res);
        return res;
    }

    internal static int P16VkLargestDeviceLocalHeap(ReadOnlySpan<ulong> heapSizes, ReadOnlySpan<uint> heapFlags)
    {
        fixed (ulong* sp = heapSizes)
        fixed (uint* fp = heapFlags)
            return cxrs_p16_vk_largest_device_local_heap(sp, fp, (nuint)heapSizes.Length);
    }

    internal static string P16VkNormalizeOwnerLabel(string label)
    {
        if (string.IsNullOrEmpty(label)) return "";
        byte[] src = Encoding.UTF8.GetBytes(label);
        byte[] dst = new byte[Math.Max(src.Length, 4)];
        int written;
        fixed (byte* sp = src)
        fixed (byte* dp = dst)
            written = (int)cxrs_p16_vk_normalize_owner_label(sp, (nuint)src.Length, dp, (nuint)dst.Length);
        return written == 0 ? "" : Encoding.UTF8.GetString(dst, 0, written);
    }

    internal static bool P16VkPipelineCacheCanStartSave(bool dirty, bool hasCache, bool wait, bool writerAlive)
        => cxrs_p16_vk_pipeline_cache_can_start_save(dirty ? (byte)1 : (byte)0, hasCache ? (byte)1 : (byte)0,
            wait ? (byte)1 : (byte)0, writerAlive ? (byte)1 : (byte)0) != 0;

    internal static bool P16VkPipelineCacheSizeValid(nuint dataSize)
        => cxrs_p16_vk_pipeline_cache_size_valid(dataSize) != 0;

    // ---- 4. Timing, Tally, Stall & DepthRange ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern double cxrs_p16_vk_timestamp_delta_ms(ulong begin, ulong end, double tickNs);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern double cxrs_p16_vk_ticks_to_ms(long ticks, long freq);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p16_vk_pass_ts_begin(int passSlot, byte passTiming, RustP16VkPassTsState* state, RustP16VkPassTsAction* outAct);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p16_vk_pass_ts_end(int passSlot, RustP16VkPassTsState* state, RustP16VkPassTsAction* outAct);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p16_vk_pass_ts_close_pending(int passSlot, RustP16VkPassTsState* state, RustP16VkPassTsAction* outAct);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p16_vk_fnv1a_64_trim_nul(byte* ptr, nuint len, RustP16VkFnv64TrimResult* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p16_vk_update_frame_peaks(long inlineBytes, long stagedBytes, long translateTicks, RustP16VkFramePeakState* state);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern int cxrs_p16_vk_tally_feature_of(byte* ptr, nuint len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p16_vk_tally_hold_transition(byte wasUnderHold, byte newUnderHold, byte hasLiftedAt);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p16_vk_tally_record_pipeline(
        byte underHold, byte inWindow, byte material, int feat, int missedCount, int othersCount, RustP16VkTallyRecordPlan* outPlan);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p16_vk_stall_verdict(long transferWait, long asyncWait, byte acquire, long asyncDone, long transferDone);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p16_vk_stall_note_pending(long value, long after, long done);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern long cxrs_p16_vk_stall_ring_start(long count, long ringCap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p16_vk_depth_range_clamp(float minD, float maxD, RustP16VkDepthRangeF32* outRes);

    internal static double P16VkTimestampDeltaMs(ulong begin, ulong end, double tickNs)
        => cxrs_p16_vk_timestamp_delta_ms(begin, end, tickNs);

    internal static double P16VkTicksToMs(long ticks, long freq)
        => cxrs_p16_vk_ticks_to_ms(ticks, freq);

    internal static RustP16VkPassTsAction P16VkPassTsBegin(int passSlot, bool passTiming, ref RustP16VkPassTsState state)
    {
        RustP16VkPassTsAction act = default;
        fixed (RustP16VkPassTsState* p = &state)
            cxrs_p16_vk_pass_ts_begin(passSlot, passTiming ? (byte)1 : (byte)0, p, &act);
        return act;
    }

    internal static RustP16VkPassTsAction P16VkPassTsEnd(int passSlot, ref RustP16VkPassTsState state)
    {
        RustP16VkPassTsAction act = default;
        fixed (RustP16VkPassTsState* p = &state)
            cxrs_p16_vk_pass_ts_end(passSlot, p, &act);
        return act;
    }

    internal static RustP16VkPassTsAction P16VkPassTsClosePending(int passSlot, ref RustP16VkPassTsState state)
    {
        RustP16VkPassTsAction act = default;
        fixed (RustP16VkPassTsState* p = &state)
            cxrs_p16_vk_pass_ts_close_pending(passSlot, p, &act);
        return act;
    }

    internal static RustP16VkFnv64TrimResult P16VkFnv1a64TrimNul(ReadOnlySpan<byte> bytes)
    {
        RustP16VkFnv64TrimResult res = default;
        fixed (byte* p = bytes)
            cxrs_p16_vk_fnv1a_64_trim_nul(p, (nuint)bytes.Length, &res);
        return res;
    }

    internal static void P16VkUpdateFramePeaks(long inlineBytes, long stagedBytes, long translateTicks, ref RustP16VkFramePeakState state)
    {
        fixed (RustP16VkFramePeakState* p = &state)
            cxrs_p16_vk_update_frame_peaks(inlineBytes, stagedBytes, translateTicks, p);
    }

    internal static int P16VkTallyFeatureOf(string what)
    {
        if (string.IsNullOrEmpty(what)) return -1;
        Span<byte> stack = stackalloc byte[64];
        int len = Encoding.UTF8.GetBytes(what.AsSpan(0, Math.Min(what.Length, 20)), stack);
        fixed (byte* p = stack)
            return cxrs_p16_vk_tally_feature_of(p, (nuint)len);
    }

    internal static byte P16VkTallyHoldTransition(bool wasUnderHold, bool newUnderHold, bool hasLiftedAt)
        => cxrs_p16_vk_tally_hold_transition(wasUnderHold ? (byte)1 : (byte)0, newUnderHold ? (byte)1 : (byte)0, hasLiftedAt ? (byte)1 : (byte)0);

    internal static RustP16VkTallyRecordPlan P16VkTallyRecordPipeline(
        bool underHold, bool inWindow, bool material, int feat, int missedCount, int othersCount)
    {
        RustP16VkTallyRecordPlan plan = default;
        cxrs_p16_vk_tally_record_pipeline(underHold ? (byte)1 : (byte)0, inWindow ? (byte)1 : (byte)0,
            material ? (byte)1 : (byte)0, feat, missedCount, othersCount, &plan);
        return plan;
    }

    internal static byte P16VkStallVerdict(long transferWait, long asyncWait, bool acquire, long asyncDone, long transferDone)
        => cxrs_p16_vk_stall_verdict(transferWait, asyncWait, acquire ? (byte)1 : (byte)0, asyncDone, transferDone);

    internal static bool P16VkStallNotePending(long value, long after, long done)
        => cxrs_p16_vk_stall_note_pending(value, after, done) != 0;

    internal static long P16VkStallRingStart(long count, long ringCap)
        => cxrs_p16_vk_stall_ring_start(count, ringCap);

    internal static RustP16VkDepthRangeF32 P16VkDepthRangeClamp(float minD, float maxD)
    {
        RustP16VkDepthRangeF32 res = default;
        cxrs_p16_vk_depth_range_clamp(minD, maxD, &res);
        return res;
    }

    // ---- 5. Transfer, Copy & Readback ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p16_vk_has_async_staging_room(
        byte hasTransfer, nuint inFlightCount, nuint openBlockCount, ulong inFlightBytes, ulong openBytes, long wantBytes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern ulong cxrs_p16_vk_align_upload_cursor(ulong at, ulong len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p16_vk_async_upload_image_eligible(byte hasGroup, ushort imageUse, byte fmt, uint layout);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p16_vk_first_fill_eligible(
        byte isMips, byte isBuffer, byte bufFound, long bufEpoch, byte bufMemory,
        byte imgMipped, byte imgFound, uint imgLayout, ushort imgUse, byte imgFmt);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p16_vk_staging_spare_idle(long submits, long spareAt);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern ulong cxrs_p16_vk_async_inflight_bytes_sub(ulong inFlight, ulong blockBytes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p16_vk_handover_barrier_scope(
        byte acquire, uint settledLayout, ulong shaderStages, ulong meshStages, RustP16VkHandoverScope* outScope);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p16_vk_copy_size_mismatch(byte srcFmt, byte dstFmt);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p16_vk_copy_dst_extent(byte srcFmt, byte dstFmt, int w, int h, RustP16VkCopyDstExtent* outExt);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p16_vk_image_region_inside(
        byte kind, int imgW, int imgH, int imgD, int mips, int layers, int mip, int x, int y, int z, int w, int h, int d,
        RustP16VkImageRegionCheck* outCheck);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p16_vk_covers_whole_mip(
        byte kind, int imgW, int imgH, int imgD, int mip, int x, int y, int z, int w, int h, int d);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p16_vk_needs_full_alias_init(byte hasGroup, uint groupOwner, uint memberId, uint layout);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p16_vk_blit_filter_is_linear(byte requestedLinear, byte srcFmt);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p16_vk_clear_depth_layers_valid(int firstLayer, int layerCount, int totalLayers);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p16_vk_read_mapped_valid(byte memoryKind, long offset, long dstLen, long bufBytes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p16_vk_copy_buf_range_valid(long srcOffset, long dstOffset, long bytes, long srcBytes, long dstBytes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern long cxrs_p16_vk_when_done_stamp(byte ran, byte onAsyncLane, long submits);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p16_vk_when_done_decision(long at, long completed);

    internal static bool P16VkHasAsyncStagingRoom(
        bool hasTransfer, int inFlightCount, int openBlockCount, ulong inFlightBytes, ulong openBytes, long wantBytes)
        => cxrs_p16_vk_has_async_staging_room(hasTransfer ? (byte)1 : (byte)0,
            (nuint)Math.Max(inFlightCount, 0), (nuint)Math.Max(openBlockCount, 0), inFlightBytes, openBytes, wantBytes) != 0;

    internal static ulong P16VkAlignUploadCursor(ulong at, ulong len) => cxrs_p16_vk_align_upload_cursor(at, len);

    internal static bool P16VkAsyncUploadImageEligible(bool hasGroup, ushort imageUse, byte fmt, uint layout)
        => cxrs_p16_vk_async_upload_image_eligible(hasGroup ? (byte)1 : (byte)0, imageUse, fmt, layout) != 0;

    internal static bool P16VkFirstFillEligible(
        bool isMips, bool isBuffer, bool bufFound, long bufEpoch, byte bufMemory,
        bool imgMipped, bool imgFound, uint imgLayout, ushort imgUse, byte imgFmt)
        => cxrs_p16_vk_first_fill_eligible(isMips ? (byte)1 : (byte)0, isBuffer ? (byte)1 : (byte)0,
            bufFound ? (byte)1 : (byte)0, bufEpoch, bufMemory, imgMipped ? (byte)1 : (byte)0,
            imgFound ? (byte)1 : (byte)0, imgLayout, imgUse, imgFmt) != 0;

    internal static bool P16VkStagingSpareIdle(long submits, long spareAt)
        => cxrs_p16_vk_staging_spare_idle(submits, spareAt) != 0;

    internal static ulong P16VkAsyncInflightBytesSub(ulong inFlight, ulong blockBytes)
        => cxrs_p16_vk_async_inflight_bytes_sub(inFlight, blockBytes);

    internal static RustP16VkHandoverScope P16VkHandoverBarrierScope(bool acquire, uint settledLayout, ulong shaderStages, ulong meshStages)
    {
        RustP16VkHandoverScope scope = default;
        cxrs_p16_vk_handover_barrier_scope(acquire ? (byte)1 : (byte)0, settledLayout, shaderStages, meshStages, &scope);
        return scope;
    }

    internal static byte P16VkCopySizeMismatch(byte srcFmt, byte dstFmt) => cxrs_p16_vk_copy_size_mismatch(srcFmt, dstFmt);

    internal static RustP16VkCopyDstExtent P16VkCopyDstExtent(byte srcFmt, byte dstFmt, int w, int h)
    {
        RustP16VkCopyDstExtent ext = default;
        cxrs_p16_vk_copy_dst_extent(srcFmt, dstFmt, w, h, &ext);
        return ext;
    }

    internal static RustP16VkImageRegionCheck P16VkImageRegionInside(
        byte kind, int imgW, int imgH, int imgD, int mips, int layers, int mip, int x, int y, int z, int w, int h, int d)
    {
        RustP16VkImageRegionCheck chk = default;
        cxrs_p16_vk_image_region_inside(kind, imgW, imgH, imgD, mips, layers, mip, x, y, z, w, h, d, &chk);
        return chk;
    }

    internal static bool P16VkCoversWholeMip(
        byte kind, int imgW, int imgH, int imgD, int mip, int x, int y, int z, int w, int h, int d)
        => cxrs_p16_vk_covers_whole_mip(kind, imgW, imgH, imgD, mip, x, y, z, w, h, d) != 0;

    internal static bool P16VkNeedsFullAliasInit(bool hasGroup, uint groupOwner, uint memberId, uint layout)
        => cxrs_p16_vk_needs_full_alias_init(hasGroup ? (byte)1 : (byte)0, groupOwner, memberId, layout) != 0;

    internal static bool P16VkBlitFilterIsLinear(bool requestedLinear, byte srcFmt)
        => cxrs_p16_vk_blit_filter_is_linear(requestedLinear ? (byte)1 : (byte)0, srcFmt) != 0;

    internal static bool P16VkClearDepthLayersValid(int firstLayer, int layerCount, int totalLayers)
        => cxrs_p16_vk_clear_depth_layers_valid(firstLayer, layerCount, totalLayers) != 0;

    internal static bool P16VkReadMappedValid(byte memoryKind, long offset, long dstLen, long bufBytes)
        => cxrs_p16_vk_read_mapped_valid(memoryKind, offset, dstLen, bufBytes) != 0;

    internal static bool P16VkCopyBufRangeValid(long srcOffset, long dstOffset, long bytes, long srcBytes, long dstBytes)
        => cxrs_p16_vk_copy_buf_range_valid(srcOffset, dstOffset, bytes, srcBytes, dstBytes) != 0;

    internal static long P16VkWhenDoneStamp(bool ran, bool onAsyncLane, long submits)
        => cxrs_p16_vk_when_done_stamp(ran ? (byte)1 : (byte)0, onAsyncLane ? (byte)1 : (byte)0, submits);

    internal static byte P16VkWhenDoneDecision(long at, long completed)
        => cxrs_p16_vk_when_done_decision(at, completed);

    // ---- 6. Upscale (FSR 3.1) & DoF ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p16_vk_fsr_prewarm_allowed(
        int maxW, int maxH, int dispW, int dispH, byte hasCtx, byte hasRefusal, byte hasWarmThread);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p16_vk_ffx_ready_decision(
        byte hasRefusal, byte hasCtx, int curA, int curB, int curC, int curD, int wantA, int wantB, int wantC, int wantD);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p16_vk_fsr_warm_matches(
        byte hasCtx, int warmMaxW, int warmMaxH, int warmDispW, int warmDispH,
        int wantMaxW, int wantMaxH, int wantDispW, int wantDispH);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern int cxrs_p16_vk_ffx_ring_slot(long dispatches, int ringLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p16_vk_dof_refusal(byte waves, byte linearDepth);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p16_vk_dof_subgroup_caps_ok(uint subgroupOps, uint subgroupStages);

    internal static bool P16VkFsrPrewarmAllowed(int maxW, int maxH, int dispW, int dispH, bool hasCtx, bool hasRefusal, bool hasWarmThread)
        => cxrs_p16_vk_fsr_prewarm_allowed(maxW, maxH, dispW, dispH, hasCtx ? (byte)1 : (byte)0,
            hasRefusal ? (byte)1 : (byte)0, hasWarmThread ? (byte)1 : (byte)0) != 0;

    internal static byte P16VkFfxReadyDecision(
        bool hasRefusal, bool hasCtx, int curA, int curB, int curC, int curD, int wantA, int wantB, int wantC, int wantD)
        => cxrs_p16_vk_ffx_ready_decision(hasRefusal ? (byte)1 : (byte)0, hasCtx ? (byte)1 : (byte)0,
            curA, curB, curC, curD, wantA, wantB, wantC, wantD);

    internal static bool P16VkFsrWarmMatches(
        bool hasCtx, int warmMaxW, int warmMaxH, int warmDispW, int warmDispH,
        int wantMaxW, int wantMaxH, int wantDispW, int wantDispH)
        => cxrs_p16_vk_fsr_warm_matches(hasCtx ? (byte)1 : (byte)0,
            warmMaxW, warmMaxH, warmDispW, warmDispH, wantMaxW, wantMaxH, wantDispW, wantDispH) != 0;

    internal static int P16VkFfxRingSlot(long dispatches, int ringLen)
        => cxrs_p16_vk_ffx_ring_slot(dispatches, ringLen);

    internal static byte P16VkDofRefusal(bool waves, bool linearDepth)
        => cxrs_p16_vk_dof_refusal(waves ? (byte)1 : (byte)0, linearDepth ? (byte)1 : (byte)0);

    internal static bool P16VkDofSubgroupCapsOk(uint subgroupOps, uint subgroupStages)
        => cxrs_p16_vk_dof_subgroup_caps_ok(subgroupOps, subgroupStages) != 0;
}
