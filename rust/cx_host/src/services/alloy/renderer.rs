//! Live pure-Rust `RustService` backing `CX.Alloy.AlloyRenderer` (closing the last non-test
//! `IExtenderService` in CX!), plus runtime state owners for `ScreenOwner`, `PresentTarget`,
//! `StaleAudit`, `RspShim`, `/alloy bench`, VRAM sampling, target latch, and acoustic area tracking.
//!
//! All mutable state lives inside a single `LazyGlobal<SpinMutex<AlloyRendererState>>` lifetime
//! owner plus one `AtomicPtr<c_void>` `PostPresent` callback slot (zero loose top-level statics).

use core::ffi::c_void;
use core::sync::atomic::AtomicPtr;

use cx_core::alloy::renderer_host::{
    BENCH_ACT_BEGIN_MEASURE, BENCH_ACT_LOG_AND_FINISH, BENCH_ACT_LOG_AND_NEXT,
    BenchFinishOut, BenchStepOut, BenchTopSavingsOut, CLEAR_ACT_SWALLOW, EndFrameEdgeIn,
    PRESENT_ACT_RESIZE, PresentEnsurePlan, PresentStatsOut, RENDERER_BENCH_MAX_STEPS,
    RENDERER_STEP_TRACE_FRAMES, RSP_ACT_SWALLOW,
    RendererEndFrameOut, RendererTelemetrySnapshot, RspPeriodOut, STAND_NONE, ScreenStatsOut,
    StaleAuditStatsOut, StaleAuditTickOut, TARGET_LATCH_CACHED, TARGET_LATCH_DRIFT,
    TARGET_LATCH_RELATCHED, TargetExtentOut, VramSampleOut, VramSnapshotPod, bench_arm_valid,
    bench_compute_metrics, bench_elapsed_minutes, bench_tick_step, bench_top_savings,
    present_target_plan_ensure, renderer_eval_end_frame_edges, renderer_float_extent_to_i32,
    renderer_period_cadence_step, renderer_probe_light_settle, renderer_resolve_target_extents,
    renderer_sanitize_f32, renderer_step_frame_seq, renderer_step_pass_gen,
    renderer_step_trace_verdict, renderer_target_should_self_check, renderer_viewport_pixels,
    renderer_vram_cadence_step, renderer_vram_free_kib, renderer_vram_kib, rsp_shim_draw_action,
    rsp_shim_period_step, screen_owner_clear_action, screen_owner_owned,
    stale_audit_should_log_slot, stale_audit_tick_step,
};

use crate::platform::sync::{LazyGlobal, SpinMutex};
use crate::runtime::service::{HostContext, RustService};
use crate::services::{read_trampoline, store_opt_fn};

/// `FramePhase.PostPresent` index in `FrameHost`.
pub const PHASE_POST_PRESENT: usize = 2;

/// `FrameHost` priority for `"AlloyRenderer.endFrame"` (`AlloyRenderer.cs:286`).
pub const RENDERER_END_FRAME_PRIORITY: i32 = 20;

/// Managed callback executed at `PostPresent` (priority 20) to run `AlloyRenderer.EndFrame`.
pub type EndFrameCb = unsafe extern "C" fn();

/// Single lifetime owner for all `AlloyRenderer` + `ScreenOwner` + `PresentTarget` +
/// `StaleAudit` + `RspShim` + `/alloy bench` + VRAM + acoustic host runtime state.
struct AlloyRendererState {
    // --- Service & Frame lifecycle ---
    service_initialized: bool,
    armed: bool,
    stand_reason: u8,
    pass_gen: i32,
    frame_seq: i32,
    capacity_spill: i32,
    db_no_draw_n: i64,
    said_lit_terms: bool,

    // --- EndFrame edge tracking ---
    was_available: bool,
    was_in_module: bool,
    has_content_edge: bool,
    last_content_edge: i64,
    last_content_in_module: bool,

    // --- Capture / Planar / Mirror / Eye / Probe settle ---
    capturing: bool,
    planar: bool,
    mirror_z: f32,
    eye_pos: [f32; 3],
    probe_light_was: [f32; 3],

    // --- Step trace (`alloy.gpudebug`) ---
    step_trace_left: i32,
    step_trace_frame: i32,

    // --- Target latch ---
    target_valid: bool,
    target_vp_w_bits: u32,
    target_vp_h_bits: u32,
    target_ui_scale_bits: u32,
    target_scene: usize,
    target_vp: [i32; 4],
    target_srgb: bool,

    // --- VRAM sampling ---
    vram_probed: bool,
    vram_free_kib: i32,
    vram_total_kib: i32,
    vram_skip: i32,

    // --- Period cadence ---
    logged_once: bool,
    period_frames: i32,
    last_pixels: i32,

    // --- `/alloy bench` state machine ---
    bench_active: bool,
    bench_step: i32,
    bench_total: i32,
    bench_frame: i32,
    bench_settle: i32,
    bench_measure: i32,
    bench_t0: i64,
    bench_start: i64,
    bench_hot0: i64,
    bench_sph0: i64,
    bench_eng0: i64,
    bench_mov0: i64,
    bench_base_ms: f64,
    bench_saved: [f64; RENDERER_BENCH_MAX_STEPS],

    // --- Acoustic area-tracking state ---
    acoustic_area_epoch: i32,
    acoustic_last_slots: i32,
    acoustic_stable_polls: i32,
    acoustic_last_tris: i32,
    acoustic_gather_count: i64,

    // --- `ScreenOwner` ownership & telemetry ---
    screen_armed: bool,
    screen_engine_frame: bool,
    screen_said_live: bool,
    screen_vk_presents: i64,
    screen_vk_refused: i64,
    screen_vk_blank: i64,
    screen_clears_swallowed: i64,
    screen_clears_passed: i64,
    screen_clear_rgba: [f32; 4],

    // --- `PresentTarget` selection & hand-back state ---
    present_w: i32,
    present_h: i32,
    present_composed: bool,
    present_announced: bool,
    present_hand_backs: i64,

    // --- `StaleAudit` counters ---
    stale_frame: i64,
    stale_audits: i64,
    stale_mismatch: i64,
    stale_parts: i64,

    // --- `RspShim` state & counters ---
    rsp_armed: bool,
    rsp_last_ref_tex: i32,
    rsp_swallowed: i64,
    rsp_passed: i64,
    rsp_frames: i64,
}

impl AlloyRendererState {
    const fn new() -> Self {
        Self {
            service_initialized: false,
            armed: false,
            stand_reason: STAND_NONE,
            pass_gen: 0,
            frame_seq: 0,
            capacity_spill: 0,
            db_no_draw_n: 0,
            said_lit_terms: false,

            was_available: false,
            was_in_module: false,
            has_content_edge: false,
            last_content_edge: 0,
            last_content_in_module: false,

            capturing: false,
            planar: false,
            mirror_z: 0.0,
            eye_pos: [0.0; 3],
            probe_light_was: [0.0; 3],

            step_trace_left: RENDERER_STEP_TRACE_FRAMES,
            step_trace_frame: -1,

            target_valid: false,
            target_vp_w_bits: (-1.0f32).to_bits(),
            target_vp_h_bits: (-1.0f32).to_bits(),
            target_ui_scale_bits: (-1.0f32).to_bits(),
            target_scene: 0,
            target_vp: [0; 4],
            target_srgb: false,

            vram_probed: false,
            vram_free_kib: 0,
            vram_total_kib: 0,
            vram_skip: 0,

            logged_once: false,
            period_frames: 0,
            last_pixels: 0,

            bench_active: false,
            bench_step: 0,
            bench_total: 0,
            bench_frame: 0,
            bench_settle: 0,
            bench_measure: 0,
            bench_t0: 0,
            bench_start: 0,
            bench_hot0: 0,
            bench_sph0: 0,
            bench_eng0: 0,
            bench_mov0: 0,
            bench_base_ms: 0.0,
            bench_saved: [0.0; RENDERER_BENCH_MAX_STEPS],

            acoustic_area_epoch: -1,
            acoustic_last_slots: -1,
            acoustic_stable_polls: 0,
            acoustic_last_tris: 0,
            acoustic_gather_count: 0,

            screen_armed: false,
            screen_engine_frame: false,
            screen_said_live: false,
            screen_vk_presents: 0,
            screen_vk_refused: 0,
            screen_vk_blank: 0,
            screen_clears_swallowed: 0,
            screen_clears_passed: 0,
            screen_clear_rgba: [0.0, 0.0, 0.0, 1.0],

            present_w: 0,
            present_h: 0,
            present_composed: false,
            present_announced: false,
            present_hand_backs: 0,

            stale_frame: 0,
            stale_audits: 0,
            stale_mismatch: 0,
            stale_parts: 0,

            rsp_armed: false,
            rsp_last_ref_tex: 0,
            rsp_swallowed: 0,
            rsp_passed: 0,
            rsp_frames: 0,
        }
    }

    fn reset_target_latch(&mut self) {
        self.target_valid = false;
        self.target_vp_w_bits = (-1.0f32).to_bits();
        self.target_vp_h_bits = (-1.0f32).to_bits();
        self.target_ui_scale_bits = (-1.0f32).to_bits();
        self.target_scene = 0;
        self.target_vp = [0; 4];
        self.target_srgb = false;
    }

    fn reset_context_lost(&mut self) {
        self.capturing = false;
        self.planar = false;
        self.mirror_z = 0.0;
        self.probe_light_was = [0.0; 3];
        self.step_trace_left = RENDERER_STEP_TRACE_FRAMES;
        self.step_trace_frame = -1;
        self.reset_target_latch();
    }

    fn snapshot(&self) -> RendererTelemetrySnapshot {
        RendererTelemetrySnapshot {
            stale_audits: self.stale_audits,
            stale_mismatch: self.stale_mismatch,
            present_hand_backs: self.present_hand_backs,
            screen_presents: self.screen_vk_presents,
            rsp_swallowed: self.rsp_swallowed,
            rsp_passed: self.rsp_passed,
            db_no_draw_n: self.db_no_draw_n,
            acoustic_gather_count: self.acoustic_gather_count,
            frame_seq: self.frame_seq,
            pass_gen: self.pass_gen,
            period_frames: self.period_frames,
            last_pixels: self.last_pixels,
            bench_step: self.bench_step,
            bench_total: self.bench_total,
            vram_free_kib: self.vram_free_kib,
            vram_total_kib: self.vram_total_kib,
            acoustic_slots: self.acoustic_last_slots,
            acoustic_tris: self.acoustic_last_tris,
            present_w: self.present_w,
            present_h: self.present_h,
            mirror_z: self.mirror_z,
            capacity_spill: self.capacity_spill,
            armed: u8::from(self.armed),
            stand_reason: self.stand_reason,
            capturing: u8::from(self.capturing),
            planar: u8::from(self.planar),
            logged_once: u8::from(self.logged_once),
            bench_active: u8::from(self.bench_active),
            vram_probed: u8::from(self.vram_probed),
            rsp_armed: u8::from(self.rsp_armed),
        }
    }
}

static STATE: LazyGlobal<SpinMutex<AlloyRendererState>> = LazyGlobal::new();
static END_FRAME_CB: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

#[inline]
fn state_lock() -> &'static SpinMutex<AlloyRendererState> {
    STATE.get_or_init(|| SpinMutex::new(AlloyRendererState::new()))
}

unsafe extern "C" fn on_end_frame(_ctx: usize) {
    if let Some(cb) = unsafe { read_trampoline::<EndFrameCb>(&END_FRAME_CB) } {
        unsafe { cb() };
    }
}

/// Live pure-Rust `RustService` backing `CX.Alloy.AlloyRenderer` (the final `IExtenderService`).
pub struct AlloyRendererRustService;

impl RustService for AlloyRendererRustService {
    fn name(&self) -> &'static str {
        "AlloyRenderer"
    }

    fn initialize(&mut self, ctx: &mut HostContext<'_>) -> Result<(), &'static str> {
        let ok = ctx.frames.register_native(
            PHASE_POST_PRESENT,
            RENDERER_END_FRAME_PRIORITY,
            on_end_frame,
            0,
            "AlloyRenderer.endFrame",
        );
        if !ok {
            return Err("AlloyRenderer: FrameHost already sealed");
        }
        state_lock().lock().service_initialized = true;
        ctx.log
            .info("AlloyRenderer: Rust host service initialized (PostPresent hook registered)");
        Ok(())
    }
}

/// Install or clear the managed `PostPresent` callback for `AlloyRendererRustService`.
pub fn renderer_set_end_frame_callback(cb: Option<EndFrameCb>) {
    store_opt_fn(&END_FRAME_CB, cb);
}

// ===========================================================================
// 1. Service Arming, Stand-Down & Clocks
// ===========================================================================

#[inline]
pub fn renderer_service_initialized() -> bool {
    state_lock().lock().service_initialized
}

#[inline]
pub fn renderer_is_armed() -> bool {
    state_lock().lock().armed
}

#[inline]
pub fn renderer_set_armed(armed: bool, stand_reason: u8) {
    let mut s = state_lock().lock();
    s.armed = armed;
    s.stand_reason = stand_reason;
}

#[inline]
pub fn renderer_step_pass_gen_host() -> i32 {
    let mut s = state_lock().lock();
    s.pass_gen = renderer_step_pass_gen(s.pass_gen);
    s.pass_gen
}

#[inline]
pub fn renderer_pass_gen() -> i32 {
    state_lock().lock().pass_gen
}

#[inline]
pub fn renderer_set_pass_gen(generation: i32) {
    state_lock().lock().pass_gen = generation;
}

#[inline]
pub fn renderer_frame_seq() -> i32 {
    state_lock().lock().frame_seq
}

#[inline]
pub fn renderer_set_frame_seq(seq: i32) {
    state_lock().lock().frame_seq = seq;
}

#[inline]
pub fn renderer_set_capture_mode(capturing: bool, planar: bool, mirror_z: f32) -> f32 {
    let clean_z = renderer_sanitize_f32(mirror_z, 0.0);
    let mut s = state_lock().lock();
    s.capturing = capturing;
    s.planar = planar;
    s.mirror_z = clean_z;
    clean_z
}

#[inline]
pub fn renderer_set_eye_pos(x: f32, y: f32, z: f32) -> bool {
    if !x.is_finite() || !y.is_finite() || !z.is_finite() {
        return false;
    }
    let mut s = state_lock().lock();
    s.eye_pos = [x, y, z];
    true
}

#[inline]
pub fn renderer_eye_pos() -> [f32; 3] {
    state_lock().lock().eye_pos
}

#[inline]
pub fn renderer_take_said_lit_terms() -> bool {
    let mut s = state_lock().lock();
    if s.said_lit_terms {
        false
    } else {
        s.said_lit_terms = true;
        true
    }
}

#[inline]
pub fn renderer_set_last_pixels(pixels: i32) {
    state_lock().lock().last_pixels = if pixels < 0 { 0 } else { pixels };
}

#[inline]
pub fn renderer_note_db_no_draw() -> i64 {
    let mut s = state_lock().lock();
    s.db_no_draw_n = s.db_no_draw_n.saturating_add(1);
    s.db_no_draw_n
}

#[inline]
pub fn renderer_set_capacity_spill(spill: i32) {
    state_lock().lock().capacity_spill = if spill < 0 { 0 } else { spill };
}

#[inline]
pub fn renderer_context_lost() {
    state_lock().lock().reset_context_lost();
}

#[inline]
pub fn renderer_step_trace_check(debug: bool) -> bool {
    let mut s = state_lock().lock();
    let v = renderer_step_trace_verdict(debug, s.frame_seq, s.step_trace_frame, s.step_trace_left);
    s.step_trace_left = v.next_frames_left;
    s.step_trace_frame = v.next_last_frame;
    v.should_log != 0
}

#[inline]
pub fn renderer_probe_settle_host(lx: f32, ly: f32, lz: f32, has_sky: bool) -> bool {
    let mut s = state_lock().lock();
    let out = renderer_probe_light_settle(
        lx,
        ly,
        lz,
        s.probe_light_was[0],
        s.probe_light_was[1],
        s.probe_light_was[2],
        has_sky,
    );
    s.probe_light_was = [out.next_x, out.next_y, out.next_z];
    out.settled != 0
}

// ===========================================================================
// 2. Batched EndFrame Hot Path (Single Lock Per Presented Frame)
// ===========================================================================

/// Batched per-present `EndFrame` transition:
/// 1. Advances `/alloy bench` tick (if active)
/// 2. Clears any leaked `capturing`/`planar` flags across frame boundaries
/// 3. If armed: steps `frame_seq`, evaluates device-loss/module-unload/content edges,
///    and advances the `[alloy]` period cadence (`FirstLogAt = 120`, `LogEvery = 900`).
#[allow(clippy::too_many_arguments)]
pub fn renderer_end_frame_step(
    available: bool,
    in_module: bool,
    content_edge: i64,
    now_ticks: i64,
    freq: i64,
    hot_slots: i64,
    hot_spheres: i64,
    hot_engulf: i64,
    mover_frames: i64,
) -> (RendererEndFrameOut, BenchStepOut) {
    let mut s = state_lock().lock();

    // 1. `/alloy bench` tick (runs even before `_armed` check, matching C# EndFrame order).
    let bench_out = if s.bench_active {
        let v = bench_tick_step(
            s.bench_active,
            s.bench_step,
            s.bench_total,
            s.bench_frame,
            s.bench_settle,
            s.bench_measure,
        );
        s.bench_frame = v.next_frame;
        s.bench_step = v.next_step;
        s.bench_active = v.next_active != 0;
        match v.action {
            BENCH_ACT_BEGIN_MEASURE => {
                s.bench_t0 = now_ticks;
                s.bench_hot0 = hot_slots;
                s.bench_sph0 = hot_spheres;
                s.bench_eng0 = hot_engulf;
                s.bench_mov0 = mover_frames;
                BenchStepOut {
                    completed_step: v.completed_step,
                    next_step: v.next_step,
                    next_frame: v.next_frame,
                    action: v.action,
                    ..Default::default()
                }
            }
            BENCH_ACT_LOG_AND_NEXT | BENCH_ACT_LOG_AND_FINISH => {
                let m = bench_compute_metrics(
                    v,
                    now_ticks,
                    s.bench_t0,
                    freq,
                    s.bench_measure,
                    s.bench_base_ms,
                    hot_slots.saturating_sub(s.bench_hot0),
                    hot_spheres.saturating_sub(s.bench_sph0),
                    hot_engulf.saturating_sub(s.bench_eng0),
                    mover_frames.saturating_sub(s.bench_mov0),
                );
                if v.completed_step == 0 {
                    s.bench_base_ms = m.frame_ms;
                }
                let idx = v.completed_step as usize;
                if idx < RENDERER_BENCH_MAX_STEPS {
                    s.bench_saved[idx] = m.delta_ms;
                }
                m
            }
            _ => BenchStepOut {
                completed_step: v.completed_step,
                next_step: v.next_step,
                next_frame: v.next_frame,
                action: v.action,
                ..Default::default()
            },
        }
    } else {
        BenchStepOut::default()
    };

    // 2. Post-present safety invariant: no probe/planar capture can remain open after present.
    s.capturing = false;
    s.planar = false;
    s.mirror_z = 0.0;

    if !s.armed {
        return (
            RendererEndFrameOut {
                frame_seq: s.frame_seq,
                report_frames: 0,
                bench_completed_step: bench_out.completed_step,
                bench_next_step: bench_out.next_step,
                armed: 0,
                device_lost_edge: 0,
                revoke_device_lost: 0,
                module_unload_edge: 0,
                content_edge_changed: 0,
                should_report: 0,
                bench_action: bench_out.action,
                _pad0: 0,
            },
            bench_out,
        );
    }

    // 3. Monotonic frame sequence & lifecycle edges.
    s.frame_seq = renderer_step_frame_seq(s.frame_seq);
    let edges = renderer_eval_end_frame_edges(EndFrameEdgeIn {
        content_edge,
        prev_content_edge: s.last_content_edge,
        available: u8::from(available),
        in_module: u8::from(in_module),
        was_available: u8::from(s.was_available),
        was_in_module: u8::from(s.was_in_module),
        has_content_edge: u8::from(s.has_content_edge),
        prev_content_in_module: u8::from(s.last_content_in_module),
        _pad0: 0,
        _pad1: 0,
    });
    s.was_available = edges.next_was_available != 0;
    s.was_in_module = edges.next_was_in_module != 0;
    s.has_content_edge = edges.next_has_content_edge != 0;
    s.last_content_edge = edges.next_content_edge;
    s.last_content_in_module = edges.next_content_in_module != 0;

    // 4. Period cadence (`FirstLogAt = 120`, then `LogEvery = 900`).
    let cadence = renderer_period_cadence_step(s.period_frames, s.logged_once);
    s.period_frames = cadence.next_frames;
    s.logged_once = cadence.next_logged_once != 0;

    (
        RendererEndFrameOut {
            frame_seq: s.frame_seq,
            report_frames: cadence.report_frames,
            bench_completed_step: bench_out.completed_step,
            bench_next_step: bench_out.next_step,
            armed: 1,
            device_lost_edge: edges.device_lost_edge,
            revoke_device_lost: edges.revoke_device_lost,
            module_unload_edge: edges.module_unload_edge,
            content_edge_changed: edges.content_edge_changed,
            should_report: cadence.should_report,
            bench_action: bench_out.action,
            _pad0: 0,
        },
        bench_out,
    )
}

/// Check `NwSyncReader.ContentEdge` + `inModule` outside `EndFrame` (e.g. inside `BeginOwnedFrame`).
#[inline]
pub fn renderer_check_content_edge(content_edge: i64, in_module: bool) -> bool {
    let mut s = state_lock().lock();
    if !s.has_content_edge {
        s.has_content_edge = true;
        s.last_content_edge = content_edge;
        s.last_content_in_module = in_module;
        return false;
    }
    if s.last_content_edge == content_edge && s.last_content_in_module == in_module {
        return false;
    }
    s.last_content_edge = content_edge;
    s.last_content_in_module = in_module;
    true
}

// ===========================================================================
// 3. Target Latch & VRAM Sampling
// ===========================================================================

#[inline]
pub fn renderer_target_forget() {
    state_lock().lock().reset_target_latch();
}

/// Evaluate the target latch generation key (NaN-safe bit comparison!), periodic drift check,
/// and clamped target extents in one lock.
/// Returns `TARGET_LATCH_CACHED`, `TARGET_LATCH_RELATCHED`, or `TARGET_LATCH_DRIFT`.
#[allow(clippy::too_many_arguments)]
pub fn renderer_target_latch_step(
    cam_w: f32,
    cam_h: f32,
    ui_scale: f32,
    scene: usize,
    screen_w: i32,
    screen_h: i32,
    has_screen: bool,
) -> (u8, TargetExtentOut) {
    let clean_w = renderer_sanitize_f32(cam_w, 0.0);
    let clean_h = renderer_sanitize_f32(cam_h, 0.0);
    let clean_ui = renderer_sanitize_f32(ui_scale, 1.0);
    let wb = clean_w.to_bits();
    let hb = clean_h.to_bits();
    let ub = clean_ui.to_bits();

    let mut s = state_lock().lock();
    let gen_changed = !s.target_valid
        || s.target_vp_w_bits != wb
        || s.target_vp_h_bits != hb
        || s.target_ui_scale_bits != ub
        || s.target_scene != scene;

    if gen_changed {
        let ext = renderer_resolve_target_extents(
            renderer_float_extent_to_i32(clean_w),
            renderer_float_extent_to_i32(clean_h),
            screen_w,
            screen_h,
            has_screen,
        );
        s.target_vp_w_bits = wb;
        s.target_vp_h_bits = hb;
        s.target_ui_scale_bits = ub;
        s.target_scene = scene;
        s.target_vp = [0, 0, ext.width, ext.height];
        s.target_srgb = false;
        s.target_valid = true;
        s.last_pixels = ext.pixels;
        return (TARGET_LATCH_RELATCHED, ext);
    }

    if renderer_target_should_self_check(s.frame_seq) {
        let now = renderer_resolve_target_extents(
            renderer_float_extent_to_i32(clean_w),
            renderer_float_extent_to_i32(clean_h),
            screen_w,
            screen_h,
            has_screen,
        );
        if now.width != s.target_vp[2] || now.height != s.target_vp[3] || s.target_srgb {
            s.target_vp = [0, 0, now.width, now.height];
            s.target_srgb = false;
            s.last_pixels = now.pixels;
            return (TARGET_LATCH_DRIFT, now);
        }
    }

    let w = s.target_vp[2];
    let h = s.target_vp[3];
    let pixels = renderer_viewport_pixels(w, h);
    (
        TARGET_LATCH_CACHED,
        TargetExtentOut {
            width: w,
            height: h,
            render_w: w,
            render_h: h,
            pixels,
            valid: u8::from(w > 0 && h > 0),
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
        },
    )
}

/// Step VRAM sampling cadence without calling Vulkan unless due.
#[inline]
pub fn renderer_vram_begin_sample() -> bool {
    let mut s = state_lock().lock();
    let c = renderer_vram_cadence_step(s.vram_probed, s.vram_skip);
    s.vram_skip = c.next_skip;
    c.should_sample != 0
}

/// Commit a Vulkan device-local budget reading into `AlloyRendererState`.
#[inline]
pub fn renderer_vram_commit_sample(usage: i64, budget: i64, size: i64) -> VramSampleOut {
    let free_kib = renderer_vram_free_kib(budget, usage);
    let total_kib = renderer_vram_kib(size);
    let mut s = state_lock().lock();
    s.vram_free_kib = free_kib;
    let first = !s.vram_probed;
    if first {
        s.vram_probed = true;
        s.vram_total_kib = total_kib;
    }
    VramSampleOut {
        free_kib,
        total_kib: s.vram_total_kib,
        first_probe: u8::from(first),
        sampled: 1,
        _pad0: 0,
        _pad1: 0,
    }
}

#[inline]
pub fn renderer_vram_snapshot() -> VramSnapshotPod {
    let s = state_lock().lock();
    VramSnapshotPod {
        free_kib: s.vram_free_kib,
        total_kib: s.vram_total_kib,
        skip: s.vram_skip,
        probed: u8::from(s.vram_probed),
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
    }
}

#[inline]
pub fn renderer_vram_restore(snap: VramSnapshotPod) {
    let mut s = state_lock().lock();
    s.vram_free_kib = if snap.free_kib < 0 { 0 } else { snap.free_kib };
    s.vram_total_kib = if snap.total_kib < 0 { 0 } else { snap.total_kib };
    s.vram_skip = if snap.skip < 0 { 0 } else { snap.skip };
    s.vram_probed = snap.probed != 0;
}

// ===========================================================================
// 4. `/alloy bench` Host Control
// ===========================================================================

#[inline]
pub fn renderer_bench_is_active() -> bool {
    state_lock().lock().bench_active
}

pub fn renderer_bench_arm(total_steps: i32, settle: i32, measure: i32, start_ticks: i64) -> bool {
    if !bench_arm_valid(total_steps, settle, measure) {
        return false;
    }
    let mut s = state_lock().lock();
    if s.bench_active {
        return false;
    }
    s.bench_active = true;
    s.bench_step = 0;
    s.bench_total = total_steps;
    s.bench_frame = 0;
    s.bench_settle = settle;
    s.bench_measure = measure;
    s.bench_t0 = start_ticks;
    s.bench_start = start_ticks;
    s.bench_hot0 = 0;
    s.bench_sph0 = 0;
    s.bench_eng0 = 0;
    s.bench_mov0 = 0;
    s.bench_base_ms = 0.0;
    s.bench_saved = [0.0; RENDERER_BENCH_MAX_STEPS];
    true
}

pub fn renderer_bench_finish(now_ticks: i64, freq: i64) -> BenchFinishOut {
    let mut s = state_lock().lock();
    let step = s.bench_step;
    let total = s.bench_total;
    let mins = bench_elapsed_minutes(now_ticks, s.bench_start, freq);
    let count = if total < 0 {
        0
    } else {
        (total as usize).min(RENDERER_BENCH_MAX_STEPS)
    };
    let top: BenchTopSavingsOut = bench_top_savings(&s.bench_saved, count);
    s.bench_active = false;
    s.bench_frame = 0;
    BenchFinishOut {
        mins,
        top,
        step,
        total,
    }
}

// ===========================================================================
// 5. `ScreenOwner` Host State
// ===========================================================================

#[inline]
pub fn renderer_screen_set_armed(armed: bool) {
    state_lock().lock().screen_armed = armed;
}

#[inline]
pub fn renderer_screen_is_armed() -> bool {
    state_lock().lock().screen_armed
}

#[inline]
pub fn renderer_screen_is_owned(renderer_on: bool, pump_available: bool) -> bool {
    let armed = state_lock().lock().screen_armed;
    screen_owner_owned(armed, renderer_on, pump_available)
}

#[inline]
pub fn renderer_screen_engine_frame() -> bool {
    state_lock().lock().screen_engine_frame
}

#[inline]
pub fn renderer_screen_set_engine_frame(v: bool) {
    state_lock().lock().screen_engine_frame = v;
}

/// Batched hot-path `ScreenOwner.OnClear` classification + counter increment in one lock.
#[inline]
pub fn renderer_screen_on_clear(
    renderer_on: bool,
    pump_available: bool,
    draw_fbo: u32,
    default_fbo: u32,
) -> u8 {
    let mut s = state_lock().lock();
    let owned = screen_owner_owned(s.screen_armed, renderer_on, pump_available);
    let act = screen_owner_clear_action(owned, s.screen_engine_frame, draw_fbo, default_fbo);
    if act == CLEAR_ACT_SWALLOW {
        s.screen_clears_swallowed = s.screen_clears_swallowed.saturating_add(1);
    } else {
        s.screen_clears_passed = s.screen_clears_passed.saturating_add(1);
    }
    act
}

/// Sanitize and latch the engine's `glClearColor` into `AlloyRendererState`.
#[inline]
pub fn renderer_screen_set_clear_color(r: f32, g: f32, b: f32, a: f32) -> [f32; 4] {
    let clean = [
        renderer_sanitize_f32(r, 0.0),
        renderer_sanitize_f32(g, 0.0),
        renderer_sanitize_f32(b, 0.0),
        renderer_sanitize_f32(a, 1.0),
    ];
    state_lock().lock().screen_clear_rgba = clean;
    clean
}

/// Record one Vulkan present outcome (`kind`: 0 = success, 1 = blank/pre-screen, 2 = refused).
/// Returns `true` iff this is the first occurrence that should emit the one-shot log line.
#[inline]
pub fn renderer_screen_note_present(kind: u8) -> bool {
    let mut s = state_lock().lock();
    match kind {
        0 => {
            s.screen_vk_presents = s.screen_vk_presents.saturating_add(1);
            if !s.screen_said_live {
                s.screen_said_live = true;
                true
            } else {
                false
            }
        }
        1 => {
            let first = s.screen_vk_blank == 0;
            s.screen_vk_blank = s.screen_vk_blank.saturating_add(1);
            first
        }
        _ => {
            s.screen_vk_refused = s.screen_vk_refused.saturating_add(1);
            false
        }
    }
}

#[inline]
pub fn renderer_screen_stats() -> ScreenStatsOut {
    let s = state_lock().lock();
    ScreenStatsOut {
        presents: s.screen_vk_presents,
        refused: s.screen_vk_refused,
        blank: s.screen_vk_blank,
        swallowed: s.screen_clears_swallowed,
        passed: s.screen_clears_passed,
        clear_r: s.screen_clear_rgba[0],
        clear_g: s.screen_clear_rgba[1],
        clear_b: s.screen_clear_rgba[2],
        clear_a: s.screen_clear_rgba[3],
        armed: u8::from(s.screen_armed),
        engine_frame: u8::from(s.screen_engine_frame),
        said_live: u8::from(s.screen_said_live),
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
        _pad3: 0,
        _pad4: 0,
    }
}

// ===========================================================================
// 6. `PresentTarget` Host State
// ===========================================================================

#[inline]
pub fn renderer_present_plan_ensure(req_w: i32, req_h: i32) -> PresentEnsurePlan {
    let s = state_lock().lock();
    present_target_plan_ensure(s.present_w, s.present_h, req_w, req_h)
}

/// Commit `(w, h)` strictly AFTER `vk.Resize(w, h)` succeeds; returns `true` on first announcement.
#[inline]
pub fn renderer_present_commit_resize(w: i32, h: i32) -> bool {
    let mut s = state_lock().lock();
    let plan = present_target_plan_ensure(0, 0, w, h);
    if plan.action != PRESENT_ACT_RESIZE {
        return false;
    }
    s.present_w = plan.clamped_w;
    s.present_h = plan.clamped_h;
    if !s.present_announced {
        s.present_announced = true;
        true
    } else {
        false
    }
}

#[inline]
pub fn renderer_present_mark_composed() {
    state_lock().lock().present_composed = true;
}

#[inline]
pub fn renderer_present_hand_back(only_if_composed: bool) -> bool {
    let mut s = state_lock().lock();
    if only_if_composed && !s.present_composed {
        return false;
    }
    s.present_composed = false;
    s.present_hand_backs = s.present_hand_backs.saturating_add(1);
    true
}

#[inline]
pub fn renderer_present_context_lost() {
    let mut s = state_lock().lock();
    s.present_w = 0;
    s.present_h = 0;
    s.present_composed = false;
    s.present_announced = false;
    s.present_hand_backs = 0;
}

#[inline]
pub fn renderer_present_stats() -> PresentStatsOut {
    let s = state_lock().lock();
    PresentStatsOut {
        hand_backs: s.present_hand_backs,
        width: s.present_w,
        height: s.present_h,
        composed: u8::from(s.present_composed),
        announced: u8::from(s.present_announced),
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
        _pad3: 0,
        _pad4: 0,
        _pad5: 0,
    }
}

// ===========================================================================
// 7. `StaleAudit`, `RspShim` & Acoustic Host State
// ===========================================================================

#[inline]
pub fn renderer_stale_audit_tick(period: i32) -> StaleAuditTickOut {
    let mut s = state_lock().lock();
    let out = stale_audit_tick_step(period, s.stale_frame);
    s.stale_frame = out.next_frame;
    if out.should_audit != 0 {
        s.stale_audits = s.stale_audits.saturating_add(1);
    }
    out
}

#[inline]
pub fn renderer_stale_audit_note_mismatch(already_said: bool) -> bool {
    let mut s = state_lock().lock();
    s.stale_mismatch = s.stale_mismatch.saturating_add(1);
    stale_audit_should_log_slot(already_said, s.stale_mismatch)
}

#[inline]
pub fn renderer_stale_audit_finish(parts: i64) -> StaleAuditStatsOut {
    let mut s = state_lock().lock();
    s.stale_parts = if parts < 0 { 0 } else { parts };
    StaleAuditStatsOut {
        audits: s.stale_audits,
        mismatch: s.stale_mismatch,
        parts: s.stale_parts,
        frame: s.stale_frame,
    }
}

#[inline]
pub fn renderer_stale_audit_stats() -> StaleAuditStatsOut {
    let s = state_lock().lock();
    StaleAuditStatsOut {
        audits: s.stale_audits,
        mismatch: s.stale_mismatch,
        parts: s.stale_parts,
        frame: s.stale_frame,
    }
}

#[inline]
pub fn renderer_rsp_set_armed(armed: bool) {
    state_lock().lock().rsp_armed = armed;
}

#[inline]
pub fn renderer_rsp_is_armed() -> bool {
    state_lock().lock().rsp_armed
}

/// Batched hot-path draw funnel classification (`RspShim.OnVdoDraw` / `OnStreamDraw`).
/// Increments `rsp_swallowed` on swallow in the same lock acquisition.
#[inline]
pub fn renderer_rsp_on_draw() -> u8 {
    let mut s = state_lock().lock();
    let act = rsp_shim_draw_action(s.rsp_armed, s.screen_engine_frame);
    if act == RSP_ACT_SWALLOW {
        s.rsp_swallowed = s.rsp_swallowed.saturating_add(1);
    }
    act
}

#[inline]
pub fn renderer_rsp_count_swallowed() {
    let mut s = state_lock().lock();
    s.rsp_swallowed = s.rsp_swallowed.saturating_add(1);
}

#[inline]
pub fn renderer_rsp_count_passed() {
    let mut s = state_lock().lock();
    s.rsp_passed = s.rsp_passed.saturating_add(1);
}

#[inline]
pub fn renderer_rsp_period(borrowed: i32) -> RspPeriodOut {
    let mut s = state_lock().lock();
    let out = rsp_shim_period_step(
        s.rsp_frames,
        s.rsp_swallowed,
        s.rsp_passed,
        borrowed,
        s.rsp_last_ref_tex,
    );
    if out.should_report != 0 {
        s.rsp_last_ref_tex = borrowed;
        s.rsp_swallowed = 0;
        s.rsp_passed = 0;
        s.rsp_frames = 0;
    } else {
        s.rsp_frames = out.frames;
    }
    out
}

/// Track static acoustic slot settle across area epochs; returns consecutive stable poll count.
#[inline]
pub fn renderer_acoustic_note_slots(area_epoch: i32, static_slots: i32) -> i32 {
    let clamped = if static_slots < 0 { 0 } else { static_slots };
    let mut s = state_lock().lock();
    if s.acoustic_area_epoch != area_epoch || s.acoustic_last_slots != clamped {
        s.acoustic_area_epoch = area_epoch;
        s.acoustic_last_slots = clamped;
        s.acoustic_stable_polls = 1;
    } else {
        s.acoustic_stable_polls = s.acoustic_stable_polls.saturating_add(1);
    }
    s.acoustic_stable_polls
}

#[inline]
pub fn renderer_acoustic_note_gather(area_epoch: i32, tris: i32) {
    let mut s = state_lock().lock();
    s.acoustic_area_epoch = area_epoch;
    s.acoustic_last_tris = if tris < 0 { 0 } else { tris };
    s.acoustic_gather_count = s.acoustic_gather_count.saturating_add(1);
}

#[inline]
pub fn renderer_snapshot() -> RendererTelemetrySnapshot {
    state_lock().lock().snapshot()
}

#[cfg(test)]
pub fn reset_for_test() {
    *state_lock().lock() = AlloyRendererState::new();
    store_opt_fn::<EndFrameCb>(&END_FRAME_CB, None);
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::string::String;
    use cx_core::alloy::renderer_host::{
        BENCH_ACT_MEASURING, BENCH_ACT_SETTLING, CLEAR_ACT_PASS, PRESENT_ACT_NOOP,
        RENDERER_FIRST_LOG_AT, RENDERER_LOG_EVERY, RSP_ACT_PASS,
    };

    use crate::platform::image::ImageIdentity;
    use crate::runtime::hooks::FunchookApi;
    use crate::runtime::log::NullLogSink;
    use crate::runtime::service::HostRuntime;

    fn test_runtime() -> HostRuntime {
        let id = ImageIdentity {
            key: String::from(if cfg!(target_os = "windows") {
                "29431F05E0F2461A8BECCFC9E80D8F271"
            } else {
                "3e2500a82e0c32008d24c3e74bbff3021da5e1b7"
            }),
            image_lo: 0x0040_0000,
            image_hi: 0x0400_0000,
            pe_stamp: 0x68E4_08BC,
            base: 0x0040_0000,
        };
        HostRuntime::with_sources(
            &[(
                "builds/test.tsv",
                "name\t8193.37-17\nlinux\t3e2500a82e0c32008d24c3e74bbff3021da5e1b7\nwindows\t29431F05E0F2461A8BECCFC9E80D8F271\n",
            )],
            id,
            FunchookApi::default(),
        )
    }

    static TEST_LOCK: SpinMutex<()> = SpinMutex::new(());

    #[test]
    fn renderer_service_lifecycle_edges_cadence_and_bench() {
        let _guard = TEST_LOCK.lock();
        reset_for_test();
        let mut rt = test_runtime();
        let mut svc = AlloyRendererRustService;
        let mut svcs: [&mut dyn RustService; 1] = [&mut svc];
        assert_eq!(rt.init_services(&mut svcs, &NullLogSink), 1);
        assert_eq!(rt.frames.ordered_names(PHASE_POST_PRESENT), ["AlloyRenderer.endFrame"]);

        // Before arming, EndFrame still runs bench but does not tick frame_seq.
        let (ef0, _) = renderer_end_frame_step(true, true, 1, 100, 1000, 0, 0, 0, 0);
        assert_eq!(ef0.armed, 0);
        assert_eq!(ef0.frame_seq, 0);

        renderer_set_armed(true, STAND_NONE);
        assert!(renderer_is_armed());
        assert_eq!(renderer_step_pass_gen_host(), 1);
        assert_eq!(renderer_step_pass_gen_host(), 2);

        // First 120 frames fire the initial period report cleanly.
        let mut fired_at = 0;
        for f in 1..=RENDERER_FIRST_LOG_AT {
            let (ef, _) = renderer_end_frame_step(true, true, 10, f as i64 * 16, 1000, 0, 0, 0, 0);
            assert_eq!(ef.frame_seq, f);
            if ef.should_report != 0 {
                fired_at = f;
                assert_eq!(ef.report_frames, RENDERER_FIRST_LOG_AT);
            }
        }
        assert_eq!(fired_at, RENDERER_FIRST_LOG_AT);

        // Device loss & module unload edges fire strictly on falling edge.
        let (ef_lost, _) = renderer_end_frame_step(false, false, 10, 5000, 1000, 0, 0, 0, 0);
        assert_eq!(ef_lost.device_lost_edge, 1);
        assert_eq!(ef_lost.revoke_device_lost, 1);
        assert_eq!(ef_lost.module_unload_edge, 1);
        assert_eq!(ef_lost.content_edge_changed, 1);

        let (ef_lost2, _) = renderer_end_frame_step(false, false, 10, 5016, 1000, 0, 0, 0, 0);
        assert_eq!(ef_lost2.device_lost_edge, 0);
        assert_eq!(ef_lost2.revoke_device_lost, 1);
        assert_eq!(ef_lost2.module_unload_edge, 0);
        assert_eq!(ef_lost2.content_edge_changed, 0);

        // Bench state machine: 2 steps, settle=2, measure=2.
        assert!(renderer_bench_arm(2, 2, 2, 10_000));
        assert!(renderer_bench_is_active());
        let (_, b1) = renderer_end_frame_step(true, true, 10, 10_010, 1000, 0, 0, 0, 0);
        assert_eq!(b1.action, BENCH_ACT_SETTLING);
        let (_, b2) = renderer_end_frame_step(true, true, 10, 10_020, 1000, 10, 20, 5, 30);
        assert_eq!(b2.action, BENCH_ACT_BEGIN_MEASURE);
        let (_, b3) = renderer_end_frame_step(true, true, 10, 10_040, 1000, 12, 22, 6, 32);
        assert_eq!(b3.action, BENCH_ACT_MEASURING);
        let (_, b4) = renderer_end_frame_step(true, true, 10, 10_060, 1000, 14, 24, 7, 34);
        assert_eq!(b4.action, BENCH_ACT_LOG_AND_NEXT);
        assert!((b4.frame_ms - 20.0).abs() < 1e-6);
        assert!((b4.fps - 50.0).abs() < 1e-6);

        // Step 1 finishes faster (10 ms/frame -> -10 ms saving).
        let _ = renderer_end_frame_step(true, true, 10, 10_070, 1000, 0, 0, 0, 0);
        let _ = renderer_end_frame_step(true, true, 10, 10_080, 1000, 0, 0, 0, 0);
        let _ = renderer_end_frame_step(true, true, 10, 10_090, 1000, 0, 0, 0, 0);
        let (_, b_end) = renderer_end_frame_step(true, true, 10, 10_100, 1000, 0, 0, 0, 0);
        assert_eq!(b_end.action, BENCH_ACT_LOG_AND_FINISH);
        assert!(!renderer_bench_is_active());
        let fin = renderer_bench_finish(10_100, 1000);
        assert_eq!(fin.top.count, 1);
        assert_eq!(fin.top.idx0, 1);
        assert!((fin.top.val0 - (-10.0)).abs() < 1e-6);

        reset_for_test();
    }

    #[test]
    fn screen_present_target_stale_rsp_and_acoustic_state() {
        let _guard = TEST_LOCK.lock();
        reset_for_test();

        // ScreenOwner clear & clear-color NaN sanitization.
        renderer_screen_set_armed(true);
        assert_eq!(renderer_screen_on_clear(true, true, 0, 0), CLEAR_ACT_SWALLOW);
        renderer_screen_set_engine_frame(true);
        assert_eq!(renderer_screen_on_clear(true, true, 0, 0), CLEAR_ACT_PASS);
        renderer_screen_set_engine_frame(false);
        let clean = renderer_screen_set_clear_color(f32::NAN, 0.25, f32::INFINITY, 1.0);
        assert_eq!(clean, [0.0, 0.25, 0.0, 1.0]);
        assert!(renderer_screen_note_present(0));
        assert!(!renderer_screen_note_present(0));
        let ss = renderer_screen_stats();
        assert_eq!((ss.presents, ss.swallowed, ss.passed), (2, 1, 1));

        // PresentTarget only commits dimensions on explicit commit (fixes resize-failure lie).
        let p0 = renderer_present_plan_ensure(1920, 1080);
        assert_eq!(p0.action, PRESENT_ACT_RESIZE);
        assert_eq!(renderer_present_stats().width, 0);
        assert!(renderer_present_commit_resize(1920, 1080));
        assert!(!renderer_present_commit_resize(1920, 1080));
        assert_eq!(renderer_present_plan_ensure(1920, 1080).action, PRESENT_ACT_NOOP);
        renderer_present_mark_composed();
        assert!(renderer_present_hand_back(true));
        assert!(!renderer_present_hand_back(true));
        assert_eq!(renderer_present_stats().hand_backs, 1);

        // Target latch handles NaN without infinite re-latching!
        let (st1, e1) = renderer_target_latch_step(f32::NAN, f32::NAN, f32::NAN, 1, 1280, 720, true);
        assert_eq!(st1, TARGET_LATCH_RELATCHED);
        assert_eq!((e1.width, e1.height), (1280, 720));
        renderer_set_frame_seq(1);
        let (st2, _) = renderer_target_latch_step(f32::NAN, f32::NAN, f32::NAN, 1, 1280, 720, true);
        assert_eq!(st2, TARGET_LATCH_CACHED);

        // RspShim hot-path draw classification & period.
        renderer_rsp_set_armed(true);
        assert_eq!(renderer_rsp_on_draw(), RSP_ACT_SWALLOW);
        renderer_screen_set_engine_frame(true);
        assert_eq!(renderer_rsp_on_draw(), RSP_ACT_PASS);
        renderer_screen_set_engine_frame(false);
        for _ in 0..(RENDERER_LOG_EVERY - 1) {
            assert_eq!(renderer_rsp_period(5).should_report, 0);
        }
        let rp = renderer_rsp_period(5);
        assert_eq!(rp.should_report, 1);
        assert_eq!(rp.borrowed_delta, 5);

        // StaleAudit & Acoustic tracking.
        let sa = renderer_stale_audit_tick(1);
        assert_eq!(sa.should_audit, 1);
        assert!(renderer_stale_audit_note_mismatch(false));
        let st_done = renderer_stale_audit_finish(42);
        assert_eq!((st_done.audits, st_done.mismatch, st_done.parts), (1, 1, 42));

        assert_eq!(renderer_acoustic_note_slots(3, 500), 1);
        assert_eq!(renderer_acoustic_note_slots(3, 500), 2);
        assert_eq!(renderer_acoustic_note_slots(4, 500), 1);
        renderer_acoustic_note_gather(4, 1234);
        let snap = renderer_snapshot();
        assert_eq!((snap.acoustic_slots, snap.acoustic_tris, snap.acoustic_gather_count), (500, 1234, 1));

        reset_for_test();
    }
}
