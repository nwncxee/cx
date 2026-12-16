using System;
using System.Runtime.InteropServices;

namespace CX.Framework;

/// <summary>Inputs to the EndFrame edge detector matching `cx_core::alloy::renderer_host::EndFrameEdgeIn`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustRendererEndFrameEdgeIn
{
    public long ContentEdge;
    public long PrevContentEdge;
    public byte Available;
    public byte InModule;
    public byte WasAvailable;
    public byte WasInModule;
    public byte HasContentEdge;
    public byte PrevContentInModule;
    private byte _p0, _p1;
}

/// <summary>Outputs of the EndFrame edge detector matching `cx_core::alloy::renderer_host::EndFrameEdgeOut`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustRendererEndFrameEdgeOut
{
    public long NextContentEdge;
    public byte NextWasAvailable;
    public byte NextWasInModule;
    public byte DeviceLostEdge;
    public byte RevokeDeviceLost;
    public byte ModuleUnloadEdge;
    public byte ContentEdgeChanged;
    public byte NextHasContentEdge;
    public byte NextContentInModule;
}

/// <summary>Period cadence step matching `cx_core::alloy::renderer_host::PeriodCadenceOut`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustRendererPeriodCadenceOut
{
    public int NextFrames;
    public int ReportFrames;
    public byte ShouldReport;
    public byte NextLoggedOnce;
    private byte _p0, _p1;
}

/// <summary>Clamped target extents matching `cx_core::alloy::renderer_host::TargetExtentOut`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustRendererTargetExtentOut
{
    public int Width;
    public int Height;
    public int RenderW;
    public int RenderH;
    public int Pixels;
    public byte Valid;
    private byte _p0, _p1, _p2;
}

/// <summary>PresentTarget ensure plan matching `cx_core::alloy::renderer_host::PresentEnsurePlan`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustRendererPresentEnsurePlan
{
    public int ClampedW;
    public int ClampedH;
    public byte Action;
    private byte _p0, _p1, _p2;
}

/// <summary>Clamped coverage scissor rect matching `cx_core::alloy::renderer_host::CoverageRectOut`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustRendererCoverageRectOut
{
    public int X;
    public int Y;
    public int W;
    public int H;
}

/// <summary>VRAM sample commit output matching `cx_core::alloy::renderer_host::VramSampleOut`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustRendererVramSampleOut
{
    public int FreeKib;
    public int TotalKib;
    public byte FirstProbe;
    public byte Sampled;
    private byte _p0, _p1;
}

/// <summary>VRAM snapshot POD matching `cx_core::alloy::renderer_host::VramSnapshotPod`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustRendererVramSnapshotPod
{
    public int FreeKib;
    public int TotalKib;
    public int Skip;
    public byte Probed;
    private byte _p0, _p1, _p2;
}

/// <summary>Probe settle output matching `cx_core::alloy::renderer_host::ProbeSettleOut`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustRendererProbeSettleOut
{
    public float NextX;
    public float NextY;
    public float NextZ;
    public byte Settled;
    public byte Sanitized;
    private byte _p0, _p1;
}

/// <summary>Pure bench tick verdict matching `cx_core::alloy::renderer_host::BenchTickVerdict`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustRendererBenchTickVerdict
{
    public int CompletedStep;
    public int NextStep;
    public int NextFrame;
    public byte Action;
    public byte NextActive;
    private byte _p0, _p1;
}

/// <summary>Full bench step output matching `cx_core::alloy::renderer_host::BenchStepOut`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustRendererBenchStepOut
{
    public double FrameMs;
    public double Fps;
    public double DeltaMs;
    public double HotPerFrame;
    public double SphPerFrame;
    public double EngPerFrame;
    public double MovPerFrame;
    public int CompletedStep;
    public int NextStep;
    public int NextFrame;
    public byte Action;
    private byte _p0, _p1, _p2;
}

/// <summary>Top-3 bench savings matching `cx_core::alloy::renderer_host::BenchTopSavingsOut`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustRendererBenchTopSavingsOut
{
    public double Val0;
    public double Val1;
    public double Val2;
    public int Count;
    public int Idx0;
    public int Idx1;
    public int Idx2;
}

/// <summary>Bench finish output matching `cx_core::alloy::renderer_host::BenchFinishOut`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustRendererBenchFinishOut
{
    public double Mins;
    public RustRendererBenchTopSavingsOut Top;
    public int Step;
    public int Total;
}

/// <summary>StaleAudit tick verdict matching `cx_core::alloy::renderer_host::StaleAuditTickOut`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustRendererStaleAuditTickOut
{
    public long NextFrame;
    public byte ShouldAudit;
    private byte _p0, _p1, _p2, _p3, _p4, _p5, _p6;
}

/// <summary>StaleAudit stats matching `cx_core::alloy::renderer_host::StaleAuditStatsOut`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustRendererStaleAuditStatsOut
{
    public long Audits;
    public long Mismatch;
    public long Parts;
    public long Frame;
}

/// <summary>RspShim period output matching `cx_core::alloy::renderer_host::RspPeriodOut`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustRendererRspPeriodOut
{
    public long Frames;
    public long SwallowedPerFrame;
    public long Passed;
    public int BorrowedDelta;
    public byte ShouldReport;
    private byte _p0, _p1, _p2;
}

/// <summary>Batched EndFrame step output matching `cx_core::alloy::renderer_host::RendererEndFrameOut`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustRendererEndFrameOut
{
    public int FrameSeq;
    public int ReportFrames;
    public int BenchCompletedStep;
    public int BenchNextStep;
    public byte Armed;
    public byte DeviceLostEdge;
    public byte RevokeDeviceLost;
    public byte ModuleUnloadEdge;
    public byte ContentEdgeChanged;
    public byte ShouldReport;
    public byte BenchAction;
    private byte _p0;
}

/// <summary>ScreenOwner stats matching `cx_core::alloy::renderer_host::ScreenStatsOut`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustRendererScreenStatsOut
{
    public long Presents;
    public long Refused;
    public long Blank;
    public long Swallowed;
    public long Passed;
    public float ClearR;
    public float ClearG;
    public float ClearB;
    public float ClearA;
    public byte Armed;
    public byte EngineFrame;
    public byte SaidLive;
    private byte _p0, _p1, _p2, _p3, _p4;
}

/// <summary>PresentTarget stats matching `cx_core::alloy::renderer_host::PresentStatsOut`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustRendererPresentStatsOut
{
    public long HandBacks;
    public int Width;
    public int Height;
    public byte Composed;
    public byte Announced;
    private byte _p0, _p1, _p2, _p3, _p4, _p5;
}

/// <summary>Full renderer telemetry snapshot matching `cx_core::alloy::renderer_host::RendererTelemetrySnapshot`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustRendererTelemetrySnapshot
{
    public long StaleAudits;
    public long StaleMismatch;
    public long PresentHandBacks;
    public long ScreenPresents;
    public long RspSwallowed;
    public long RspPassed;
    public long DbNoDrawN;
    public long AcousticGatherCount;
    public int FrameSeq;
    public int PassGen;
    public int PeriodFrames;
    public int LastPixels;
    public int BenchStep;
    public int BenchTotal;
    public int VramFreeKib;
    public int VramTotalKib;
    public int AcousticSlots;
    public int AcousticTris;
    public int PresentW;
    public int PresentH;
    public float MirrorZ;
    public int CapacitySpill;
    public byte Armed;
    public byte StandReason;
    public byte Capturing;
    public byte Planar;
    public byte LoggedOnce;
    public byte BenchActive;
    public byte VramProbed;
    public byte RspArmed;
}

public static unsafe partial class RustHost
{
    // --- Discriminants matching `cx_core::alloy::renderer_host::types` ---
    internal const byte P19StandNone = 0;
    internal const byte P19StandOptedOut = 1;
    internal const byte P19StandNoSeam = 2;
    internal const byte P19StandSelfCheckFail = 3;
    internal const byte P19StandMissingSyms = 4;
    internal const byte P19StandDeviceLost = 5;

    internal const byte P19BenchActIdle = 0;
    internal const byte P19BenchActSettling = 1;
    internal const byte P19BenchActBeginMeasure = 2;
    internal const byte P19BenchActMeasuring = 3;
    internal const byte P19BenchActLogAndNext = 4;
    internal const byte P19BenchActLogAndFinish = 5;

    internal const byte P19PresentActNoop = 0;
    internal const byte P19PresentActInvalid = 1;
    internal const byte P19PresentActResize = 2;

    internal const byte P19ClearActPass = 0;
    internal const byte P19ClearActSwallow = 1;

    internal const byte P19RspActPass = 0;
    internal const byte P19RspActSwallow = 1;

    internal const byte P19TargetLatchCached = 0;
    internal const byte P19TargetLatchRelatched = 1;
    internal const byte P19TargetLatchDrift = 2;

    // =======================================================================
    // 1. AlloyRendererRustService Lifecycle & Clocks
    // =======================================================================

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p19_renderer_init(nint hooks, nint frames, nuint endFrameCb);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p19_renderer_service_initialized();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p19_renderer_is_armed();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern void cxrs_p19_renderer_set_armed(byte armed, byte standReason);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern int cxrs_p19_renderer_step_pass_gen();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern int cxrs_p19_renderer_pass_gen();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern void cxrs_p19_renderer_set_pass_gen(int gen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern int cxrs_p19_renderer_frame_seq();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern void cxrs_p19_renderer_set_frame_seq(int seq);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern float cxrs_p19_renderer_set_capture_mode(byte capturing, byte planar, float mirrorZ);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p19_renderer_set_eye_pos(float x, float y, float z);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p19_renderer_take_said_lit_terms();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern void cxrs_p19_renderer_set_last_pixels(int pixels);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern long cxrs_p19_renderer_note_db_no_draw();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern void cxrs_p19_renderer_set_capacity_spill(int spill);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern void cxrs_p19_renderer_context_lost();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p19_renderer_step_trace_check(byte debug);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p19_renderer_probe_settle(float lx, float ly, float lz, byte hasSky);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p19_renderer_snapshot(RustRendererTelemetrySnapshot* outSnap);

    // =======================================================================
    // 2. Batched EndFrame, Content Edge, Target Latch, VRAM & Bench
    // =======================================================================

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p19_renderer_end_frame_step(
        byte available, byte inModule, long contentEdge,
        long nowTicks, long freq, long hotSlots, long hotSpheres, long hotEngulf, long moverFrames,
        RustRendererEndFrameOut* outFrame, RustRendererBenchStepOut* outBench);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p19_renderer_check_content_edge(long contentEdge, byte inModule);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern void cxrs_p19_renderer_target_forget();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p19_renderer_target_latch_step(
        float camW, float camH, float uiScale, nuint scene,
        int screenW, int screenH, byte hasScreen, RustRendererTargetExtentOut* outExt);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p19_renderer_vram_begin_sample();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p19_renderer_vram_commit_sample(
        long usage, long budget, long size, RustRendererVramSampleOut* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p19_renderer_vram_snapshot(RustRendererVramSnapshotPod* outSnap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p19_renderer_vram_restore(RustRendererVramSnapshotPod* snap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p19_renderer_bench_is_active();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p19_renderer_bench_arm(int totalSteps, int settle, int measure, long startTicks);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p19_renderer_bench_finish(long nowTicks, long freq, RustRendererBenchFinishOut* outFin);

    // =======================================================================
    // 3. ScreenOwner, PresentTarget, StaleAudit, RspShim & Acoustic
    // =======================================================================

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern void cxrs_p19_renderer_screen_set_armed(byte armed);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p19_renderer_screen_is_armed();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p19_renderer_screen_is_owned(byte rendererOn, byte pumpAvailable);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p19_renderer_screen_engine_frame();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern void cxrs_p19_renderer_screen_set_engine_frame(byte v);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p19_renderer_screen_on_clear(
        byte rendererOn, byte pumpAvailable, uint drawFbo, uint defaultFbo);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p19_renderer_screen_set_clear_color(
        float r, float g, float b, float a, float* outRgba);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p19_renderer_screen_note_present(byte kind);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p19_renderer_screen_stats(RustRendererScreenStatsOut* outStats);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p19_renderer_present_plan_ensure(
        int reqW, int reqH, RustRendererPresentEnsurePlan* outPlan);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p19_renderer_present_commit_resize(int w, int h);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern void cxrs_p19_renderer_present_mark_composed();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p19_renderer_present_hand_back(byte onlyIfComposed);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern void cxrs_p19_renderer_present_context_lost();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p19_renderer_present_stats(RustRendererPresentStatsOut* outStats);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p19_renderer_stale_audit_tick(int period, RustRendererStaleAuditTickOut* outTick);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p19_renderer_stale_audit_note_mismatch(byte alreadySaid);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p19_renderer_stale_audit_finish(long parts, RustRendererStaleAuditStatsOut* outStats);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p19_renderer_stale_audit_stats(RustRendererStaleAuditStatsOut* outStats);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern void cxrs_p19_renderer_rsp_set_armed(byte armed);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p19_renderer_rsp_is_armed();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p19_renderer_rsp_on_draw();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern void cxrs_p19_renderer_rsp_count_swallowed();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern void cxrs_p19_renderer_rsp_count_passed();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p19_renderer_rsp_period(int borrowed, RustRendererRspPeriodOut* outPeriod);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern int cxrs_p19_renderer_acoustic_note_slots(int areaEpoch, int staticSlots);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern void cxrs_p19_renderer_acoustic_note_gather(int areaEpoch, int tris);

    // =======================================================================
    // 4. Pure Verus-Verified Helpers
    // =======================================================================

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern float cxrs_p19_renderer_pure_per_frame_rate(long total, int frames);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern float cxrs_p19_renderer_pure_draws_per_batch(long draws, long batches);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern int cxrs_p19_renderer_pure_viewport_pixels(int w, int h);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern float cxrs_p19_renderer_pure_sanitize_f32(float v, float fallback);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern int cxrs_p19_renderer_pure_clamp_wind_count(int count);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p19_renderer_pure_clamp_coverage_rect(
        int vx, int vy, int vw, int vh, int x0, int y0, int x1, int y1, RustRendererCoverageRectOut* outRect);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern nuint cxrs_p19_renderer_pure_stale_mirror_limit(int cap, nuint dstLen, nuint srcLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p19_renderer_pure_stale_floats_differ(float cpu, float gpu);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p19_renderer_pure_rsp_invariants_ok(
        int swallowPrio, int drawStatsPrio, int binSlot, int emitterSlot);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p19_renderer_pure_acoustic_tri_passes(float area, float minArea);

    // =======================================================================
    // Managed Wrappers (`P19Renderer*`)
    // =======================================================================

    internal static bool P19RendererInit(HookService hooks, nint endFrameCb)
        => cxrs_p19_renderer_init(hooks.RustHandle, FrameRegistry.Global.RustHandle, unchecked((nuint)endFrameCb)) != 0;

    internal static bool P19RendererServiceInitialized() => cxrs_p19_renderer_service_initialized() != 0;
    internal static bool P19RendererIsArmed() => cxrs_p19_renderer_is_armed() != 0;

    internal static void P19RendererSetArmed(bool armed, byte standReason = P19StandNone)
        => cxrs_p19_renderer_set_armed(armed ? (byte)1 : (byte)0, standReason);

    internal static int P19RendererStepPassGen() => cxrs_p19_renderer_step_pass_gen();
    internal static int P19RendererPassGen() => cxrs_p19_renderer_pass_gen();
    internal static void P19RendererSetPassGen(int gen) => cxrs_p19_renderer_set_pass_gen(gen);
    internal static int P19RendererFrameSeq() => cxrs_p19_renderer_frame_seq();
    internal static void P19RendererSetFrameSeq(int seq) => cxrs_p19_renderer_set_frame_seq(seq);

    internal static float P19RendererSetCaptureMode(bool capturing, bool planar, float mirrorZ)
        => cxrs_p19_renderer_set_capture_mode(capturing ? (byte)1 : (byte)0, planar ? (byte)1 : (byte)0, mirrorZ);

    internal static bool P19RendererSetEyePos(float x, float y, float z)
        => cxrs_p19_renderer_set_eye_pos(x, y, z) != 0;

    internal static bool P19RendererTakeSaidLitTerms() => cxrs_p19_renderer_take_said_lit_terms() != 0;
    internal static void P19RendererSetLastPixels(int pixels) => cxrs_p19_renderer_set_last_pixels(pixels);
    internal static long P19RendererNoteDbNoDraw() => cxrs_p19_renderer_note_db_no_draw();
    internal static void P19RendererSetCapacitySpill(int spill) => cxrs_p19_renderer_set_capacity_spill(spill);
    internal static void P19RendererContextLost() => cxrs_p19_renderer_context_lost();

    internal static bool P19RendererStepTraceCheck(bool debug)
        => cxrs_p19_renderer_step_trace_check(debug ? (byte)1 : (byte)0) != 0;

    internal static bool P19RendererProbeSettle(float lx, float ly, float lz, bool hasSky)
        => cxrs_p19_renderer_probe_settle(lx, ly, lz, hasSky ? (byte)1 : (byte)0) != 0;

    internal static RustRendererTelemetrySnapshot P19RendererSnapshot()
    {
        RustRendererTelemetrySnapshot s = default;
        cxrs_p19_renderer_snapshot(&s);
        return s;
    }

    internal static bool P19RendererEndFrameStep(
        bool available, bool inModule, long contentEdge,
        long nowTicks, long freq, long hotSlots, long hotSpheres, long hotEngulf, long moverFrames,
        out RustRendererEndFrameOut frame, out RustRendererBenchStepOut bench)
    {
        RustRendererEndFrameOut f = default;
        RustRendererBenchStepOut b = default;
        bool ok = cxrs_p19_renderer_end_frame_step(
            available ? (byte)1 : (byte)0,
            inModule ? (byte)1 : (byte)0,
            contentEdge, nowTicks, freq, hotSlots, hotSpheres, hotEngulf, moverFrames,
            &f, &b) != 0;
        frame = f;
        bench = b;
        return ok;
    }

    internal static bool P19RendererCheckContentEdge(long contentEdge, bool inModule)
        => cxrs_p19_renderer_check_content_edge(contentEdge, inModule ? (byte)1 : (byte)0) != 0;

    internal static void P19RendererTargetForget() => cxrs_p19_renderer_target_forget();

    internal static byte P19RendererTargetLatchStep(
        float camW, float camH, float uiScale, nint scene,
        int screenW, int screenH, bool hasScreen, out RustRendererTargetExtentOut ext)
    {
        RustRendererTargetExtentOut local = default;
        byte st = cxrs_p19_renderer_target_latch_step(
            camW, camH, uiScale, unchecked((nuint)scene),
            screenW, screenH, hasScreen ? (byte)1 : (byte)0, &local);
        ext = local;
        return st;
    }

    internal static bool P19RendererVramBeginSample() => cxrs_p19_renderer_vram_begin_sample() != 0;

    internal static RustRendererVramSampleOut P19RendererVramCommitSample(long usage, long budget, long size)
    {
        RustRendererVramSampleOut res = default;
        cxrs_p19_renderer_vram_commit_sample(usage, budget, size, &res);
        return res;
    }

    internal static RustRendererVramSnapshotPod P19RendererVramSnapshot()
    {
        RustRendererVramSnapshotPod snap = default;
        cxrs_p19_renderer_vram_snapshot(&snap);
        return snap;
    }

    internal static void P19RendererVramRestore(in RustRendererVramSnapshotPod snap)
    {
        RustRendererVramSnapshotPod local = snap;
        cxrs_p19_renderer_vram_restore(&local);
    }

    internal static bool P19RendererBenchIsActive() => cxrs_p19_renderer_bench_is_active() != 0;

    internal static bool P19RendererBenchArm(int totalSteps, int settle, int measure, long startTicks)
        => cxrs_p19_renderer_bench_arm(totalSteps, settle, measure, startTicks) != 0;

    internal static RustRendererBenchFinishOut P19RendererBenchFinish(long nowTicks, long freq)
    {
        RustRendererBenchFinishOut fin = default;
        cxrs_p19_renderer_bench_finish(nowTicks, freq, &fin);
        return fin;
    }

    internal static void P19RendererScreenSetArmed(bool armed)
        => cxrs_p19_renderer_screen_set_armed(armed ? (byte)1 : (byte)0);

    internal static bool P19RendererScreenIsArmed() => cxrs_p19_renderer_screen_is_armed() != 0;

    internal static bool P19RendererScreenIsOwned(bool rendererOn, bool pumpAvailable)
        => cxrs_p19_renderer_screen_is_owned(rendererOn ? (byte)1 : (byte)0, pumpAvailable ? (byte)1 : (byte)0) != 0;

    internal static bool P19RendererScreenEngineFrame() => cxrs_p19_renderer_screen_engine_frame() != 0;

    internal static void P19RendererScreenSetEngineFrame(bool v)
        => cxrs_p19_renderer_screen_set_engine_frame(v ? (byte)1 : (byte)0);

    internal static byte P19RendererScreenOnClear(bool rendererOn, bool pumpAvailable, uint drawFbo, uint defaultFbo)
        => cxrs_p19_renderer_screen_on_clear(
            rendererOn ? (byte)1 : (byte)0, pumpAvailable ? (byte)1 : (byte)0, drawFbo, defaultFbo);

    internal static void P19RendererScreenSetClearColor(float r, float g, float b, float a, float[] dstRgba)
    {
        float* buf = stackalloc float[4];
        if (cxrs_p19_renderer_screen_set_clear_color(r, g, b, a, buf) != 0 && dstRgba.Length >= 4)
        {
            dstRgba[0] = buf[0];
            dstRgba[1] = buf[1];
            dstRgba[2] = buf[2];
            dstRgba[3] = buf[3];
        }
    }

    internal static bool P19RendererScreenNotePresent(byte kind)
        => cxrs_p19_renderer_screen_note_present(kind) != 0;

    internal static RustRendererScreenStatsOut P19RendererScreenStats()
    {
        RustRendererScreenStatsOut s = default;
        cxrs_p19_renderer_screen_stats(&s);
        return s;
    }

    internal static RustRendererPresentEnsurePlan P19RendererPresentPlanEnsure(int reqW, int reqH)
    {
        RustRendererPresentEnsurePlan plan = default;
        cxrs_p19_renderer_present_plan_ensure(reqW, reqH, &plan);
        return plan;
    }

    internal static bool P19RendererPresentCommitResize(int w, int h)
        => cxrs_p19_renderer_present_commit_resize(w, h) != 0;

    internal static void P19RendererPresentMarkComposed() => cxrs_p19_renderer_present_mark_composed();

    internal static bool P19RendererPresentHandBack(bool onlyIfComposed)
        => cxrs_p19_renderer_present_hand_back(onlyIfComposed ? (byte)1 : (byte)0) != 0;

    internal static void P19RendererPresentContextLost() => cxrs_p19_renderer_present_context_lost();

    internal static RustRendererPresentStatsOut P19RendererPresentStats()
    {
        RustRendererPresentStatsOut s = default;
        cxrs_p19_renderer_present_stats(&s);
        return s;
    }

    internal static RustRendererStaleAuditTickOut P19RendererStaleAuditTick(int period)
    {
        RustRendererStaleAuditTickOut t = default;
        cxrs_p19_renderer_stale_audit_tick(period, &t);
        return t;
    }

    internal static bool P19RendererStaleAuditNoteMismatch(bool alreadySaid)
        => cxrs_p19_renderer_stale_audit_note_mismatch(alreadySaid ? (byte)1 : (byte)0) != 0;

    internal static RustRendererStaleAuditStatsOut P19RendererStaleAuditFinish(long parts)
    {
        RustRendererStaleAuditStatsOut s = default;
        cxrs_p19_renderer_stale_audit_finish(parts, &s);
        return s;
    }

    internal static RustRendererStaleAuditStatsOut P19RendererStaleAuditStats()
    {
        RustRendererStaleAuditStatsOut s = default;
        cxrs_p19_renderer_stale_audit_stats(&s);
        return s;
    }

    internal static void P19RendererRspSetArmed(bool armed)
        => cxrs_p19_renderer_rsp_set_armed(armed ? (byte)1 : (byte)0);

    internal static bool P19RendererRspIsArmed() => cxrs_p19_renderer_rsp_is_armed() != 0;
    internal static byte P19RendererRspOnDraw() => cxrs_p19_renderer_rsp_on_draw();
    internal static void P19RendererRspCountSwallowed() => cxrs_p19_renderer_rsp_count_swallowed();
    internal static void P19RendererRspCountPassed() => cxrs_p19_renderer_rsp_count_passed();

    internal static RustRendererRspPeriodOut P19RendererRspPeriod(int borrowed)
    {
        RustRendererRspPeriodOut p = default;
        cxrs_p19_renderer_rsp_period(borrowed, &p);
        return p;
    }

    internal static int P19RendererAcousticNoteSlots(int areaEpoch, int staticSlots)
        => cxrs_p19_renderer_acoustic_note_slots(areaEpoch, staticSlots);

    internal static void P19RendererAcousticNoteGather(int areaEpoch, int tris)
        => cxrs_p19_renderer_acoustic_note_gather(areaEpoch, tris);

    internal static float P19RendererPerFrameRate(long total, int frames)
        => cxrs_p19_renderer_pure_per_frame_rate(total, frames);

    internal static float P19RendererDrawsPerBatch(long draws, long batches)
        => cxrs_p19_renderer_pure_draws_per_batch(draws, batches);

    internal static int P19RendererViewportPixels(int w, int h)
        => cxrs_p19_renderer_pure_viewport_pixels(w, h);

    internal static float P19RendererSanitizeF32(float v, float fallback)
        => cxrs_p19_renderer_pure_sanitize_f32(v, fallback);

    internal static int P19RendererClampWindCount(int count)
        => cxrs_p19_renderer_pure_clamp_wind_count(count);

    internal static RustRendererCoverageRectOut P19RendererClampCoverageRect(
        int vx, int vy, int vw, int vh, int x0, int y0, int x1, int y1)
    {
        RustRendererCoverageRectOut r = default;
        cxrs_p19_renderer_pure_clamp_coverage_rect(vx, vy, vw, vh, x0, y0, x1, y1, &r);
        return r;
    }

    internal static int P19RendererStaleMirrorLimit(int cap, int dstLen, int srcLen)
    {
        if (cap <= 0 || dstLen <= 0 || srcLen <= 0) return 0;
        return unchecked((int)cxrs_p19_renderer_pure_stale_mirror_limit(cap, (nuint)dstLen, (nuint)srcLen));
    }

    internal static bool P19RendererStaleFloatsDiffer(float cpu, float gpu)
        => cxrs_p19_renderer_pure_stale_floats_differ(cpu, gpu) != 0;

    internal static bool P19RendererRspInvariantsOk(int swallowPrio, int drawStatsPrio, int binSlot, int emitterSlot)
        => cxrs_p19_renderer_pure_rsp_invariants_ok(swallowPrio, drawStatsPrio, binSlot, emitterSlot) != 0;

    internal static bool P19RendererAcousticTriPasses(float area, float minArea)
        => cxrs_p19_renderer_pure_acoustic_tri_passes(area, minArea) != 0;
}
