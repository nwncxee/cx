//! Shared constants, `#[repr(C)]` ABI-safe POD structs, and Verus external type specifications
//! for `cx_core::alloy::renderer_host` (`AlloyRenderer`, `ScreenOwner`, `PresentTarget`,
//! `StaleAudit`, `RspShim`).

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

// ===========================================================================
// 1. Renderer Host Constants
// ===========================================================================

/// Frames before the first `[alloy]` period line (`AlloyRenderer.FirstLogAt`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RENDERER_FIRST_LOG_AT: i32 = 120;

/// Steady-state frames between `[alloy]` / `[rspshim]` period lines (`AlloyRenderer.LogEvery`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RENDERER_LOG_EVERY: i32 = 900;

/// World frames traced under `alloy.gpudebug=1` (`AlloyRenderer.StepTraceFrames`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RENDERER_STEP_TRACE_FRAMES: i32 = 5;

/// Frames between VRAM free-budget resamples (`AlloyRenderer.VramSampleEvery`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RENDERER_VRAM_SAMPLE_EVERY: i32 = 60;

/// Maximum safe framebuffer extent per axis (prevents overflow in `w * h` and bogus driver sizes).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RENDERER_MAX_TARGET_EXTENT: i32 = 32_768;

/// Maximum wind point-source uniforms staged into `CxEngine` (`AlloyRenderer.MaxWindUniforms`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RENDERER_MAX_WIND_UNIFORMS: i32 = 128;

/// Batch-cut census terms (`AlloyRenderer.Counters.CutTermCount`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RENDERER_CUT_TERM_COUNT: usize = 11;

/// Draw classes (`AlloyClasses.Count`: Opaque, Cutout, Blended, Water, Additive).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RENDERER_CLASS_COUNT: usize = 5;

/// Default `/alloy bench` warmup frames per step (`AlloyRenderer.BenchSettle`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RENDERER_BENCH_SETTLE: i32 = 45;

/// Default `/alloy bench` measured frames per step (`AlloyRenderer.BenchMeasure`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RENDERER_BENCH_MEASURE: i32 = 150;

/// Maximum steps supported by the `/alloy bench` state machine.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RENDERER_BENCH_MAX_STEPS: usize = 64;

/// Maximum individual stale parts logged before going quiet (`AlloyRenderer.StaleAuditNamed`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RENDERER_STALE_AUDIT_NAMED: i64 = 24;

/// `RspShim` swallow chain priority (`RspShim.SwallowPriority`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RENDERER_RSP_SWALLOW_PRIORITY: i32 = 20;

/// `RspShim` bottom counter priority (`RspShim.BottomPriority`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RENDERER_RSP_BOTTOM_PRIORITY: i32 = -100;

/// Minimum / maximum render scale (`PostChain.MinScale` .. `PostChain.MaxScale`).
pub const RENDERER_SCALE_MIN: f32 = 0.25;
pub const RENDERER_SCALE_MAX: f32 = 2.0;

/// Squared frame-to-frame area-light delta below which fade-in is settled (`1e-4^2`).
pub const RENDERER_PROBE_SETTLE_EPS_SQ: f32 = 1e-8;

/// Brightest channel floor below which a domeless area is still fading in (`1e-3`).
pub const RENDERER_PROBE_DARK_FLOOR: f32 = 1e-3;

/// Wall frame-time delta threshold (ms) below which a `/alloy bench` step counts as a saving.
pub const RENDERER_BENCH_SAVING_THRESH: f64 = -0.05;

// ===========================================================================
// 2. Discriminants
// ===========================================================================

/// Renderer stand-down reason codes (in ADR 0010 report priority order).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STAND_NONE: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STAND_OPTED_OUT: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STAND_NO_SEAM: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STAND_SELFCHECK_FAIL: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STAND_MISSING_SYMS: u8 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STAND_DEVICE_LOST: u8 = 5;

/// `/alloy bench` tick action codes.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BENCH_ACT_IDLE: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BENCH_ACT_SETTLING: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BENCH_ACT_BEGIN_MEASURE: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BENCH_ACT_MEASURING: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BENCH_ACT_LOG_AND_NEXT: u8 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BENCH_ACT_LOG_AND_FINISH: u8 = 5;

/// `PresentTarget.Ensure` action codes.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PRESENT_ACT_NOOP: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PRESENT_ACT_INVALID: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PRESENT_ACT_RESIZE: u8 = 2;

/// `ScreenOwner.OnClear` action codes.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CLEAR_ACT_PASS: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CLEAR_ACT_SWALLOW: u8 = 1;

/// `RspShim` draw-funnel action codes.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RSP_ACT_PASS: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RSP_ACT_SWALLOW: u8 = 1;

/// Target latch evaluation status codes.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TARGET_LATCH_CACHED: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TARGET_LATCH_RELATCHED: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TARGET_LATCH_DRIFT: u8 = 2;

// ===========================================================================
// 3. `#[repr(C)]` POD Structs (Explicit Padding, Strict Alignment)
// ===========================================================================

/// Inputs to the `EndFrame` lifecycle edge detector.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct EndFrameEdgeIn {
    pub content_edge: i64,
    pub prev_content_edge: i64,
    pub available: u8,
    pub in_module: u8,
    pub was_available: u8,
    pub was_in_module: u8,
    pub has_content_edge: u8,
    pub prev_content_in_module: u8,
    pub _pad0: u8,
    pub _pad1: u8,
}

/// Outputs of the `EndFrame` lifecycle edge detector.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct EndFrameEdgeOut {
    pub next_content_edge: i64,
    pub next_was_available: u8,
    pub next_was_in_module: u8,
    pub device_lost_edge: u8,
    pub revoke_device_lost: u8,
    pub module_unload_edge: u8,
    pub content_edge_changed: u8,
    pub next_has_content_edge: u8,
    pub next_content_in_module: u8,
}

/// Output of one `[alloy]` period cadence tick.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct PeriodCadenceOut {
    pub next_frames: i32,
    pub report_frames: i32,
    pub should_report: u8,
    pub next_logged_once: u8,
    pub _pad0: u8,
    pub _pad1: u8,
}

/// Output of one `alloy.gpudebug` step-trace check.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct StepTraceVerdict {
    pub next_frames_left: i32,
    pub next_last_frame: i32,
    pub should_log: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
}

/// Resolved & clamped target and render viewport extents.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct TargetExtentOut {
    pub width: i32,
    pub height: i32,
    pub render_w: i32,
    pub render_h: i32,
    pub pixels: i32,
    pub valid: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
}

/// Action plan for `PresentTarget.Ensure`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct PresentEnsurePlan {
    pub clamped_w: i32,
    pub clamped_h: i32,
    pub action: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
}

/// Clamped viewport-space coverage scissor rectangle.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct CoverageRectOut {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

/// Cadence decision for `AlloyRenderer.SampleVram`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct VramCadenceOut {
    pub next_skip: i32,
    pub should_sample: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
}

/// Clamped KiB VRAM sample output.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct VramSampleOut {
    pub free_kib: i32,
    pub total_kib: i32,
    pub first_probe: u8,
    pub sampled: u8,
    pub _pad0: u8,
    pub _pad1: u8,
}

/// Serializable VRAM state snapshot (used by `WithVramOf<T>` save/restore).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct VramSnapshotPod {
    pub free_kib: i32,
    pub total_kib: i32,
    pub skip: i32,
    pub probed: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
}

/// Output of `ProbeLightSettled` (NaN-safe area light fade-in detection).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct ProbeSettleOut {
    pub next_x: f32,
    pub next_y: f32,
    pub next_z: f32,
    pub settled: u8,
    pub sanitized: u8,
    pub _pad0: u8,
    pub _pad1: u8,
}

/// Pure integer state transition verdict for `/alloy bench` (Verus-verified).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct BenchTickVerdict {
    pub completed_step: i32,
    pub next_step: i32,
    pub next_frame: i32,
    pub action: u8,
    pub next_active: u8,
    pub _pad0: u8,
    pub _pad1: u8,
}

/// Full `/alloy bench` step tick output including safe timing/FPS averages.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct BenchStepOut {
    pub frame_ms: f64,
    pub fps: f64,
    pub delta_ms: f64,
    pub hot_per_frame: f64,
    pub sph_per_frame: f64,
    pub eng_per_frame: f64,
    pub mov_per_frame: f64,
    pub completed_step: i32,
    pub next_step: i32,
    pub next_frame: i32,
    pub action: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
}

/// Top-3 wall frame-time savings indices and deltas (non-mutating, NaN-safe).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct BenchTopSavingsOut {
    pub val0: f64,
    pub val1: f64,
    pub val2: f64,
    pub count: i32,
    pub idx0: i32,
    pub idx1: i32,
    pub idx2: i32,
}

/// Output of finishing or aborting a `/alloy bench` run.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct BenchFinishOut {
    pub mins: f64,
    pub top: BenchTopSavingsOut,
    pub step: i32,
    pub total: i32,
}

/// Output of one `StaleAuditTick` cadence step.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct StaleAuditTickOut {
    pub next_frame: i64,
    pub should_audit: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
    pub _pad3: u8,
    pub _pad4: u8,
    pub _pad5: u8,
    pub _pad6: u8,
}

/// Snapshot of `StaleAudit` counters.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct StaleAuditStatsOut {
    pub audits: i64,
    pub mismatch: i64,
    pub parts: i64,
    pub frame: i64,
}

/// Output of one `RspShim.Period` cadence step.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct RspPeriodOut {
    pub frames: i64,
    pub swallowed_per_frame: i64,
    pub passed: i64,
    pub borrowed_delta: i32,
    pub should_report: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
}

/// Batched output of the single per-frame `EndFrame` Rust call.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct RendererEndFrameOut {
    pub frame_seq: i32,
    pub report_frames: i32,
    pub bench_completed_step: i32,
    pub bench_next_step: i32,
    pub armed: u8,
    pub device_lost_edge: u8,
    pub revoke_device_lost: u8,
    pub module_unload_edge: u8,
    pub content_edge_changed: u8,
    pub should_report: u8,
    pub bench_action: u8,
    pub _pad0: u8,
}

/// Snapshot of `ScreenOwner` telemetry & clear color.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct ScreenStatsOut {
    pub presents: i64,
    pub refused: i64,
    pub blank: i64,
    pub swallowed: i64,
    pub passed: i64,
    pub clear_r: f32,
    pub clear_g: f32,
    pub clear_b: f32,
    pub clear_a: f32,
    pub armed: u8,
    pub engine_frame: u8,
    pub said_live: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
    pub _pad3: u8,
    pub _pad4: u8,
}

/// Snapshot of `PresentTarget` state.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct PresentStatsOut {
    pub hand_backs: i64,
    pub width: i32,
    pub height: i32,
    pub composed: u8,
    pub announced: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
    pub _pad3: u8,
    pub _pad4: u8,
    pub _pad5: u8,
}

/// Full telemetry snapshot of `AlloyRendererRustService`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct RendererTelemetrySnapshot {
    pub stale_audits: i64,
    pub stale_mismatch: i64,
    pub present_hand_backs: i64,
    pub screen_presents: i64,
    pub rsp_swallowed: i64,
    pub rsp_passed: i64,
    pub db_no_draw_n: i64,
    pub acoustic_gather_count: i64,
    pub frame_seq: i32,
    pub pass_gen: i32,
    pub period_frames: i32,
    pub last_pixels: i32,
    pub bench_step: i32,
    pub bench_total: i32,
    pub vram_free_kib: i32,
    pub vram_total_kib: i32,
    pub acoustic_slots: i32,
    pub acoustic_tris: i32,
    pub present_w: i32,
    pub present_h: i32,
    pub mirror_z: f32,
    pub capacity_spill: i32,
    pub armed: u8,
    pub stand_reason: u8,
    pub capturing: u8,
    pub planar: u8,
    pub logged_once: u8,
    pub bench_active: u8,
    pub vram_probed: u8,
    pub rsp_armed: u8,
}

// ===========================================================================
// 4. Verus External Type Specifications
// ===========================================================================

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExEndFrameEdgeIn(EndFrameEdgeIn);

    #[verifier::external_type_specification]
    pub struct ExEndFrameEdgeOut(EndFrameEdgeOut);

    #[verifier::external_type_specification]
    pub struct ExPeriodCadenceOut(PeriodCadenceOut);

    #[verifier::external_type_specification]
    pub struct ExStepTraceVerdict(StepTraceVerdict);

    #[verifier::external_type_specification]
    pub struct ExTargetExtentOut(TargetExtentOut);

    #[verifier::external_type_specification]
    pub struct ExPresentEnsurePlan(PresentEnsurePlan);

    #[verifier::external_type_specification]
    pub struct ExCoverageRectOut(CoverageRectOut);

    #[verifier::external_type_specification]
    pub struct ExVramCadenceOut(VramCadenceOut);

    #[verifier::external_type_specification]
    pub struct ExBenchTickVerdict(BenchTickVerdict);

    #[verifier::external_type_specification]
    pub struct ExStaleAuditTickOut(StaleAuditTickOut);

    #[verifier::external_type_specification]
    pub struct ExRspPeriodOut(RspPeriodOut);
}
