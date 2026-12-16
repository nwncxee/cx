//! Phase 19 Slice 3 (`AlloyRendererHost`) C ABI exports and Miri alignment/aliasing tests for:
//! - `cx_core::alloy::renderer_host`: Verus-verified frame/pass clocks, stand-down/edge machine,
//!   period cadence, div-by-zero-safe metrics, `/alloy bench` state machine, `ScreenOwner`,
//!   `PresentTarget`, `StaleAudit`, `RspShim`, VRAM sampling, coverage rect, and acoustic filters
//! - `cx_host::services::alloy::renderer`: live `AlloyRendererRustService` (closing the last
//!   non-test `IExtenderService`) and consolidated `AlloyRendererState` owner
//!
//! All multi-field struct outputs are returned via `*mut Out` out-pointers for Win64 ABI safety.

use core::mem::size_of;

use cx_core::alloy::renderer_host::{
    BenchFinishOut, BenchStepOut, BenchTickVerdict, BenchTopSavingsOut, CoverageRectOut,
    EndFrameEdgeIn, EndFrameEdgeOut, PeriodCadenceOut, PresentEnsurePlan, PresentStatsOut,
    ProbeSettleOut, RendererEndFrameOut, RendererTelemetrySnapshot, RspPeriodOut, ScreenStatsOut,
    StaleAuditStatsOut, StaleAuditTickOut, TargetExtentOut, VramSampleOut, VramSnapshotPod,
    acoustic_tri_passes, bench_arm_valid, bench_tick_step, bench_top_savings,
    present_target_plan_ensure, renderer_clamp_coverage_rect, renderer_clamp_extent,
    renderer_clamp_wind_count, renderer_draws_per_batch, renderer_eval_end_frame_edges,
    renderer_frame_refusal_allowed, renderer_per_frame_rate, renderer_period_cadence_step,
    renderer_probe_light_settle, renderer_resolve_target_extents, renderer_safe_div_i64,
    renderer_sanitize_f32, renderer_scale_render_size, renderer_stand_down_can_arm,
    renderer_step_frame_seq, renderer_step_pass_gen, renderer_viewport_pixels,
    renderer_vram_free_kib, renderer_vram_kib, rsp_shim_draw_action, rsp_shim_invariants_ok,
    rsp_shim_period_step, screen_owner_clear_action, screen_owner_owned,
    stale_audit_floats_differ, stale_audit_mirror_limit, stale_audit_should_log_slot,
    stale_audit_slot_in_bounds, stale_audit_tick_step,
};
use cx_host::runtime::frame::FrameHost;
use cx_host::runtime::hooks::HookManager;
use cx_host::services::alloy::renderer::{
    AlloyRendererRustService, EndFrameCb, renderer_acoustic_note_gather,
    renderer_acoustic_note_slots, renderer_bench_arm, renderer_bench_finish,
    renderer_bench_is_active, renderer_check_content_edge, renderer_context_lost,
    renderer_end_frame_step, renderer_eye_pos, renderer_frame_seq, renderer_is_armed,
    renderer_note_db_no_draw, renderer_pass_gen, renderer_present_commit_resize,
    renderer_present_context_lost, renderer_present_hand_back, renderer_present_mark_composed,
    renderer_present_plan_ensure, renderer_present_stats, renderer_probe_settle_host,
    renderer_rsp_count_passed, renderer_rsp_count_swallowed, renderer_rsp_is_armed,
    renderer_rsp_on_draw, renderer_rsp_period, renderer_rsp_set_armed, renderer_screen_engine_frame,
    renderer_screen_is_armed, renderer_screen_is_owned, renderer_screen_note_present,
    renderer_screen_on_clear, renderer_screen_set_armed, renderer_screen_set_clear_color,
    renderer_screen_set_engine_frame, renderer_screen_stats, renderer_service_initialized,
    renderer_set_armed, renderer_set_capacity_spill, renderer_set_capture_mode,
    renderer_set_end_frame_callback, renderer_set_eye_pos, renderer_set_frame_seq,
    renderer_set_last_pixels, renderer_set_pass_gen, renderer_snapshot, renderer_stale_audit_finish,
    renderer_stale_audit_note_mismatch, renderer_stale_audit_stats, renderer_stale_audit_tick,
    renderer_step_pass_gen_host, renderer_step_trace_check, renderer_take_said_lit_terms,
    renderer_target_forget, renderer_target_latch_step, renderer_vram_begin_sample,
    renderer_vram_commit_sample, renderer_vram_restore, renderer_vram_snapshot,
};

use crate::host::services::init_rust_service;
use crate::ranges_disjoint;

#[inline]
fn mut_ptr_ok<T>(p: *mut T) -> bool {
    !p.is_null() && p.is_aligned()
}

#[inline]
fn const_ptr_ok<T>(p: *const T) -> bool {
    !p.is_null() && p.is_aligned()
}

#[inline]
unsafe fn slice_from_raw<'a, T>(ptr: *const T, len: usize) -> Option<&'a [T]> {
    if len == 0 {
        return Some(&[]);
    }
    let elem = size_of::<T>();
    if ptr.is_null() || !ptr.is_aligned() || elem == 0 || len > (isize::MAX as usize) / elem {
        return None;
    }
    Some(unsafe { core::slice::from_raw_parts(ptr, len) })
}

#[inline]
unsafe fn opt_fn<T: Copy>(addr: usize) -> Option<T> {
    if addr == 0 || size_of::<T>() != size_of::<usize>() {
        None
    } else {
        let p = core::ptr::with_exposed_provenance::<()>(addr);
        Some(unsafe { core::mem::transmute_copy::<*const (), T>(&p) })
    }
}

// ===========================================================================
// 1. AlloyRendererRustService Lifecycle & Clocks
// ===========================================================================

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_renderer_init(
    hooks: *mut HookManager,
    frames: *mut FrameHost,
    end_frame_cb: usize,
) -> u8 {
    if !mut_ptr_ok(hooks) || !mut_ptr_ok(frames) {
        return 0;
    }
    renderer_set_end_frame_callback(unsafe { opt_fn::<EndFrameCb>(end_frame_cb) });
    let mut svc = AlloyRendererRustService;
    unsafe { init_rust_service(&mut svc, hooks, frames) }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_renderer_service_initialized() -> u8 {
    u8::from(renderer_service_initialized())
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_renderer_is_armed() -> u8 {
    u8::from(renderer_is_armed())
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_renderer_set_armed(armed: u8, stand_reason: u8) {
    renderer_set_armed(armed != 0, stand_reason);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_renderer_step_pass_gen() -> i32 {
    renderer_step_pass_gen_host()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_renderer_pass_gen() -> i32 {
    renderer_pass_gen()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_renderer_set_pass_gen(generation: i32) {
    renderer_set_pass_gen(generation);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_renderer_frame_seq() -> i32 {
    renderer_frame_seq()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_renderer_set_frame_seq(seq: i32) {
    renderer_set_frame_seq(seq);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_renderer_set_capture_mode(
    capturing: u8,
    planar: u8,
    mirror_z: f32,
) -> f32 {
    renderer_set_capture_mode(capturing != 0, planar != 0, mirror_z)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_renderer_set_eye_pos(x: f32, y: f32, z: f32) -> u8 {
    u8::from(renderer_set_eye_pos(x, y, z))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_renderer_eye_pos(out_xyz: *mut f32) -> u8 {
    if !mut_ptr_ok(out_xyz) {
        return 0;
    }
    let e = renderer_eye_pos();
    unsafe {
        *out_xyz.add(0) = e[0];
        *out_xyz.add(1) = e[1];
        *out_xyz.add(2) = e[2];
    }
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_renderer_take_said_lit_terms() -> u8 {
    u8::from(renderer_take_said_lit_terms())
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_renderer_set_last_pixels(pixels: i32) {
    renderer_set_last_pixels(pixels);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_renderer_note_db_no_draw() -> i64 {
    renderer_note_db_no_draw()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_renderer_set_capacity_spill(spill: i32) {
    renderer_set_capacity_spill(spill);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_renderer_context_lost() {
    renderer_context_lost();
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_renderer_step_trace_check(debug: u8) -> u8 {
    u8::from(renderer_step_trace_check(debug != 0))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_renderer_probe_settle(
    lx: f32,
    ly: f32,
    lz: f32,
    has_sky: u8,
) -> u8 {
    u8::from(renderer_probe_settle_host(lx, ly, lz, has_sky != 0))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_renderer_snapshot(
    out_snap: *mut RendererTelemetrySnapshot,
) -> u8 {
    if !mut_ptr_ok(out_snap) {
        return 0;
    }
    unsafe { *out_snap = renderer_snapshot() };
    1
}

// ===========================================================================
// 2. Batched EndFrame & Content-Edge Checks
// ===========================================================================

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_p19_renderer_end_frame_step(
    available: u8,
    in_module: u8,
    content_edge: i64,
    now_ticks: i64,
    freq: i64,
    hot_slots: i64,
    hot_spheres: i64,
    hot_engulf: i64,
    mover_frames: i64,
    out_frame: *mut RendererEndFrameOut,
    out_bench: *mut BenchStepOut,
) -> u8 {
    if !mut_ptr_ok(out_frame) || !mut_ptr_ok(out_bench) {
        return 0;
    }
    if !ranges_disjoint(out_frame, 1, out_bench, 1) {
        return 0;
    }
    let (ef, bench) = renderer_end_frame_step(
        available != 0,
        in_module != 0,
        content_edge,
        now_ticks,
        freq,
        hot_slots,
        hot_spheres,
        hot_engulf,
        mover_frames,
    );
    unsafe {
        *out_frame = ef;
        *out_bench = bench;
    }
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_renderer_check_content_edge(content_edge: i64, in_module: u8) -> u8 {
    u8::from(renderer_check_content_edge(content_edge, in_module != 0))
}

// ===========================================================================
// 3. Target Latch, VRAM Sampling & `/alloy bench`
// ===========================================================================

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_renderer_target_forget() {
    renderer_target_forget();
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_p19_renderer_target_latch_step(
    cam_w: f32,
    cam_h: f32,
    ui_scale: f32,
    scene: usize,
    screen_w: i32,
    screen_h: i32,
    has_screen: u8,
    out_ext: *mut TargetExtentOut,
) -> u8 {
    if !mut_ptr_ok(out_ext) {
        return 0xFF;
    }
    let (status, ext) = renderer_target_latch_step(
        cam_w,
        cam_h,
        ui_scale,
        scene,
        screen_w,
        screen_h,
        has_screen != 0,
    );
    unsafe { *out_ext = ext };
    status
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_renderer_vram_begin_sample() -> u8 {
    u8::from(renderer_vram_begin_sample())
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_renderer_vram_commit_sample(
    usage: i64,
    budget: i64,
    size: i64,
    out_res: *mut VramSampleOut,
) -> u8 {
    if !mut_ptr_ok(out_res) {
        return 0;
    }
    unsafe { *out_res = renderer_vram_commit_sample(usage, budget, size) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_renderer_vram_snapshot(out_snap: *mut VramSnapshotPod) -> u8 {
    if !mut_ptr_ok(out_snap) {
        return 0;
    }
    unsafe { *out_snap = renderer_vram_snapshot() };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_renderer_vram_restore(snap: *const VramSnapshotPod) -> u8 {
    if !const_ptr_ok(snap) {
        return 0;
    }
    renderer_vram_restore(unsafe { *snap });
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_renderer_bench_is_active() -> u8 {
    u8::from(renderer_bench_is_active())
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_renderer_bench_arm(
    total_steps: i32,
    settle: i32,
    measure: i32,
    start_ticks: i64,
) -> u8 {
    u8::from(renderer_bench_arm(total_steps, settle, measure, start_ticks))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_renderer_bench_finish(
    now_ticks: i64,
    freq: i64,
    out_fin: *mut BenchFinishOut,
) -> u8 {
    if !mut_ptr_ok(out_fin) {
        return 0;
    }
    unsafe { *out_fin = renderer_bench_finish(now_ticks, freq) };
    1
}

// ===========================================================================
// 4. `ScreenOwner`, `PresentTarget`, `StaleAudit`, `RspShim`, Acoustic
// ===========================================================================

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_renderer_screen_set_armed(armed: u8) {
    renderer_screen_set_armed(armed != 0);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_renderer_screen_is_armed() -> u8 {
    u8::from(renderer_screen_is_armed())
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_renderer_screen_is_owned(renderer_on: u8, pump_available: u8) -> u8 {
    u8::from(renderer_screen_is_owned(renderer_on != 0, pump_available != 0))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_renderer_screen_engine_frame() -> u8 {
    u8::from(renderer_screen_engine_frame())
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_renderer_screen_set_engine_frame(v: u8) {
    renderer_screen_set_engine_frame(v != 0);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_renderer_screen_on_clear(
    renderer_on: u8,
    pump_available: u8,
    draw_fbo: u32,
    default_fbo: u32,
) -> u8 {
    renderer_screen_on_clear(renderer_on != 0, pump_available != 0, draw_fbo, default_fbo)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_renderer_screen_set_clear_color(
    r: f32,
    g: f32,
    b: f32,
    a: f32,
    out_rgba: *mut f32,
) -> u8 {
    if !out_rgba.is_null() && !out_rgba.is_aligned() {
        return 0;
    }
    let clean = renderer_screen_set_clear_color(r, g, b, a);
    if !out_rgba.is_null() {
        unsafe {
            *out_rgba.add(0) = clean[0];
            *out_rgba.add(1) = clean[1];
            *out_rgba.add(2) = clean[2];
            *out_rgba.add(3) = clean[3];
        }
    }
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_renderer_screen_note_present(kind: u8) -> u8 {
    u8::from(renderer_screen_note_present(kind))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_renderer_screen_stats(out_stats: *mut ScreenStatsOut) -> u8 {
    if !mut_ptr_ok(out_stats) {
        return 0;
    }
    unsafe { *out_stats = renderer_screen_stats() };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_renderer_present_plan_ensure(
    req_w: i32,
    req_h: i32,
    out_plan: *mut PresentEnsurePlan,
) -> u8 {
    if !mut_ptr_ok(out_plan) {
        return 0;
    }
    unsafe { *out_plan = renderer_present_plan_ensure(req_w, req_h) };
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_renderer_present_commit_resize(w: i32, h: i32) -> u8 {
    u8::from(renderer_present_commit_resize(w, h))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_renderer_present_mark_composed() {
    renderer_present_mark_composed();
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_renderer_present_hand_back(only_if_composed: u8) -> u8 {
    u8::from(renderer_present_hand_back(only_if_composed != 0))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_renderer_present_context_lost() {
    renderer_present_context_lost();
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_renderer_present_stats(out_stats: *mut PresentStatsOut) -> u8 {
    if !mut_ptr_ok(out_stats) {
        return 0;
    }
    unsafe { *out_stats = renderer_present_stats() };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_renderer_stale_audit_tick(
    period: i32,
    out_tick: *mut StaleAuditTickOut,
) -> u8 {
    if !mut_ptr_ok(out_tick) {
        return 0;
    }
    unsafe { *out_tick = renderer_stale_audit_tick(period) };
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_renderer_stale_audit_note_mismatch(already_said: u8) -> u8 {
    u8::from(renderer_stale_audit_note_mismatch(already_said != 0))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_renderer_stale_audit_finish(
    parts: i64,
    out_stats: *mut StaleAuditStatsOut,
) -> u8 {
    if !mut_ptr_ok(out_stats) {
        return 0;
    }
    unsafe { *out_stats = renderer_stale_audit_finish(parts) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_renderer_stale_audit_stats(
    out_stats: *mut StaleAuditStatsOut,
) -> u8 {
    if !mut_ptr_ok(out_stats) {
        return 0;
    }
    unsafe { *out_stats = renderer_stale_audit_stats() };
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_renderer_rsp_set_armed(armed: u8) {
    renderer_rsp_set_armed(armed != 0);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_renderer_rsp_is_armed() -> u8 {
    u8::from(renderer_rsp_is_armed())
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_renderer_rsp_on_draw() -> u8 {
    renderer_rsp_on_draw()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_renderer_rsp_count_swallowed() {
    renderer_rsp_count_swallowed();
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_renderer_rsp_count_passed() {
    renderer_rsp_count_passed();
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_renderer_rsp_period(
    borrowed: i32,
    out_period: *mut RspPeriodOut,
) -> u8 {
    if !mut_ptr_ok(out_period) {
        return 0;
    }
    unsafe { *out_period = renderer_rsp_period(borrowed) };
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_renderer_acoustic_note_slots(area_epoch: i32, static_slots: i32) -> i32 {
    renderer_acoustic_note_slots(area_epoch, static_slots)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_renderer_acoustic_note_gather(area_epoch: i32, tris: i32) {
    renderer_acoustic_note_gather(area_epoch, tris);
}

// ===========================================================================
// 5. Pure Verus-Verified `cx_core` Exports (Direct Self-Check & Pure Helpers)
// ===========================================================================

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_renderer_pure_step_frame_seq(cur: i32) -> i32 {
    renderer_step_frame_seq(cur)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_renderer_pure_step_pass_gen(cur: i32) -> i32 {
    renderer_step_pass_gen(cur)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_renderer_pure_stand_down_can_arm(
    opted_out: u8,
    seam_on: u8,
    checks_ok: u8,
    syms_ok: u8,
) -> u8 {
    renderer_stand_down_can_arm(opted_out != 0, seam_on != 0, checks_ok != 0, syms_ok != 0)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_renderer_pure_frame_refusal_allowed(
    in_frame_start: u8,
    already_failed: u8,
) -> u8 {
    u8::from(renderer_frame_refusal_allowed(
        in_frame_start != 0,
        already_failed != 0,
    ))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_renderer_pure_eval_edges(
    input: *const EndFrameEdgeIn,
    out_edges: *mut EndFrameEdgeOut,
) -> u8 {
    if !const_ptr_ok(input) || !mut_ptr_ok(out_edges) {
        return 0;
    }
    if !ranges_disjoint(input, 1, out_edges, 1) {
        return 0;
    }
    unsafe { *out_edges = renderer_eval_end_frame_edges(*input) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_renderer_pure_period_cadence(
    cur_frames: i32,
    logged_once: u8,
    out_cadence: *mut PeriodCadenceOut,
) -> u8 {
    if !mut_ptr_ok(out_cadence) {
        return 0;
    }
    unsafe { *out_cadence = renderer_period_cadence_step(cur_frames, logged_once != 0) };
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_renderer_pure_safe_div_i64(num: i64, denom: i64) -> i64 {
    renderer_safe_div_i64(num, denom)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_renderer_pure_per_frame_rate(total: i64, frames: i32) -> f32 {
    renderer_per_frame_rate(total, frames)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_renderer_pure_draws_per_batch(draws: i64, batches: i64) -> f32 {
    renderer_draws_per_batch(draws, batches)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_renderer_pure_viewport_pixels(w: i32, h: i32) -> i32 {
    renderer_viewport_pixels(w, h)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_renderer_pure_clamp_extent(v: i32) -> i32 {
    renderer_clamp_extent(v)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_renderer_pure_scale_render_size(display: i32, scale: f32) -> i32 {
    renderer_scale_render_size(display, scale)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_renderer_pure_sanitize_f32(v: f32, fallback: f32) -> f32 {
    renderer_sanitize_f32(v, fallback)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_renderer_pure_clamp_wind_count(count: i32) -> i32 {
    renderer_clamp_wind_count(count)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_renderer_pure_vram_kib(bytes: i64) -> i32 {
    renderer_vram_kib(bytes)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_renderer_pure_vram_free_kib(budget: i64, usage: i64) -> i32 {
    renderer_vram_free_kib(budget, usage)
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_p19_renderer_pure_clamp_coverage_rect(
    vx: i32,
    vy: i32,
    vw: i32,
    vh: i32,
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
    out_rect: *mut CoverageRectOut,
) -> u8 {
    if !mut_ptr_ok(out_rect) {
        return 0;
    }
    unsafe { *out_rect = renderer_clamp_coverage_rect(vx, vy, vw, vh, x0, y0, x1, y1) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_renderer_pure_resolve_target_extents(
    cam_w: i32,
    cam_h: i32,
    screen_w: i32,
    screen_h: i32,
    has_screen: u8,
    out_ext: *mut TargetExtentOut,
) -> u8 {
    if !mut_ptr_ok(out_ext) {
        return 0;
    }
    unsafe {
        *out_ext = renderer_resolve_target_extents(cam_w, cam_h, screen_w, screen_h, has_screen != 0);
    }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_renderer_pure_present_plan(
    cur_w: i32,
    cur_h: i32,
    req_w: i32,
    req_h: i32,
    out_plan: *mut PresentEnsurePlan,
) -> u8 {
    if !mut_ptr_ok(out_plan) {
        return 0;
    }
    unsafe { *out_plan = present_target_plan_ensure(cur_w, cur_h, req_w, req_h) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_renderer_pure_probe_settle(
    lx: f32,
    ly: f32,
    lz: f32,
    was_x: f32,
    was_y: f32,
    was_z: f32,
    has_sky: u8,
    out_res: *mut ProbeSettleOut,
) -> u8 {
    if !mut_ptr_ok(out_res) {
        return 0;
    }
    unsafe {
        *out_res = renderer_probe_light_settle(lx, ly, lz, was_x, was_y, was_z, has_sky != 0);
    }
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_renderer_pure_bench_arm_valid(
    total_steps: i32,
    settle: i32,
    measure: i32,
) -> u8 {
    u8::from(bench_arm_valid(total_steps, settle, measure))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_renderer_pure_bench_tick(
    active: u8,
    step: i32,
    total_steps: i32,
    frame: i32,
    settle: i32,
    measure: i32,
    out_verdict: *mut BenchTickVerdict,
) -> u8 {
    if !mut_ptr_ok(out_verdict) {
        return 0;
    }
    unsafe {
        *out_verdict = bench_tick_step(active != 0, step, total_steps, frame, settle, measure);
    }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_renderer_pure_bench_top_savings(
    saved_ptr: *const f64,
    saved_len: usize,
    out_top: *mut BenchTopSavingsOut,
) -> u8 {
    if !mut_ptr_ok(out_top) {
        return 0;
    }
    let Some(slice) = (unsafe { slice_from_raw(saved_ptr, saved_len) }) else {
        return 0;
    };
    if !ranges_disjoint(saved_ptr, saved_len, out_top, 1) {
        return 0;
    }
    unsafe { *out_top = bench_top_savings(slice, saved_len) };
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_renderer_pure_stale_mirror_limit(
    cap: i32,
    dst_len: usize,
    src_len: usize,
) -> usize {
    stale_audit_mirror_limit(cap, dst_len, src_len)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_renderer_pure_stale_slot_in_bounds(slot: i32, limit: usize) -> u8 {
    u8::from(stale_audit_slot_in_bounds(slot, limit))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_renderer_pure_stale_should_log(
    already_said: u8,
    total_mismatch: i64,
) -> u8 {
    u8::from(stale_audit_should_log_slot(already_said != 0, total_mismatch))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_renderer_pure_stale_floats_differ(cpu: f32, gpu: f32) -> u8 {
    u8::from(stale_audit_floats_differ(cpu, gpu))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_renderer_pure_stale_tick(
    period: i32,
    cur_frame: i64,
    out_tick: *mut StaleAuditTickOut,
) -> u8 {
    if !mut_ptr_ok(out_tick) {
        return 0;
    }
    unsafe { *out_tick = stale_audit_tick_step(period, cur_frame) };
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_renderer_pure_rsp_invariants_ok(
    swallow_prio: i32,
    draw_stats_prio: i32,
    bin_slot: i32,
    emitter_slot: i32,
) -> u8 {
    u8::from(rsp_shim_invariants_ok(
        swallow_prio,
        draw_stats_prio,
        bin_slot,
        emitter_slot,
    ))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_renderer_pure_rsp_draw_action(armed: u8, engine_frame: u8) -> u8 {
    rsp_shim_draw_action(armed != 0, engine_frame != 0)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_renderer_pure_rsp_period(
    cur_frames: i64,
    swallowed: i64,
    passed: i64,
    borrowed: i32,
    last_ref_tex: i32,
    out_period: *mut RspPeriodOut,
) -> u8 {
    if !mut_ptr_ok(out_period) {
        return 0;
    }
    unsafe {
        *out_period = rsp_shim_period_step(cur_frames, swallowed, passed, borrowed, last_ref_tex);
    }
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_renderer_pure_screen_owned(
    armed: u8,
    renderer_on: u8,
    pump_available: u8,
) -> u8 {
    u8::from(screen_owner_owned(
        armed != 0,
        renderer_on != 0,
        pump_available != 0,
    ))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_renderer_pure_screen_clear_action(
    owned: u8,
    engine_frame: u8,
    draw_fbo: u32,
    default_fbo: u32,
) -> u8 {
    screen_owner_clear_action(owned != 0, engine_frame != 0, draw_fbo, default_fbo)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_renderer_pure_acoustic_tri_passes(area: f32, min_area: f32) -> u8 {
    u8::from(acoustic_tri_passes(area, min_area))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::MisalignedBuf;
    use cx_core::alloy::renderer_host::{
        BENCH_ACT_LOG_AND_NEXT, CLEAR_ACT_SWALLOW, PRESENT_ACT_RESIZE, RENDERER_FIRST_LOG_AT,
        RSP_ACT_SWALLOW, STAND_NONE, STAND_OPTED_OUT,
    };

    #[test]
    fn miri_null_alignment_and_aliasing_guards() {
        let mut mis = MisalignedBuf::<256>::zeroed();
        unsafe {
            // Null & misaligned out-pointers rejected cleanly.
            assert_eq!(
                cxrs_p19_renderer_init(core::ptr::null_mut(), core::ptr::null_mut(), 0),
                0
            );
            assert_eq!(cxrs_p19_renderer_snapshot(core::ptr::null_mut()), 0);
            assert_eq!(
                cxrs_p19_renderer_snapshot(mis.mut_ptr::<RendererTelemetrySnapshot>()),
                0
            );
            assert_eq!(cxrs_p19_renderer_eye_pos(core::ptr::null_mut()), 0);
            assert_eq!(cxrs_p19_renderer_eye_pos(mis.mut_ptr::<f32>()), 0);

            assert_eq!(
                cxrs_p19_renderer_end_frame_step(
                    1,
                    1,
                    0,
                    0,
                    1000,
                    0,
                    0,
                    0,
                    0,
                    core::ptr::null_mut(),
                    core::ptr::null_mut()
                ),
                0
            );
            assert_eq!(
                cxrs_p19_renderer_end_frame_step(
                    1,
                    1,
                    0,
                    0,
                    1000,
                    0,
                    0,
                    0,
                    0,
                    mis.mut_ptr::<RendererEndFrameOut>(),
                    core::ptr::null_mut()
                ),
                0
            );

            // Overlapping pointers rejected cleanly by ranges_disjoint.
            let mut raw = [0u64; 16];
            let base = raw.as_mut_ptr();
            let p_ef = base.cast::<RendererEndFrameOut>();
            let p_b = base.cast::<BenchStepOut>();
            assert_eq!(
                cxrs_p19_renderer_end_frame_step(1, 1, 0, 0, 1000, 0, 0, 0, 0, p_ef, p_b),
                0
            );

            let p_in = base.cast::<EndFrameEdgeIn>().cast_const();
            let p_out = base.cast::<EndFrameEdgeOut>();
            assert_eq!(cxrs_p19_renderer_pure_eval_edges(p_in, p_out), 0);

            let p_saved = base.cast::<f64>().cast_const();
            let p_top = base.cast::<BenchTopSavingsOut>();
            assert_eq!(cxrs_p19_renderer_pure_bench_top_savings(p_saved, 4, p_top), 0);

            // Misaligned pure outputs rejected cleanly.
            assert_eq!(
                cxrs_p19_renderer_pure_period_cadence(0, 0, mis.mut_ptr::<PeriodCadenceOut>()),
                0
            );
            assert_eq!(
                cxrs_p19_renderer_pure_present_plan(0, 0, 1920, 1080, mis.mut_ptr::<PresentEnsurePlan>()),
                0
            );
            assert_eq!(
                cxrs_p19_renderer_pure_clamp_coverage_rect(
                    0,
                    0,
                    100,
                    100,
                    0,
                    0,
                    50,
                    50,
                    mis.mut_ptr::<CoverageRectOut>()
                ),
                0
            );
            assert_eq!(cxrs_p19_renderer_vram_restore(core::ptr::null()), 0);
            assert_eq!(
                cxrs_p19_renderer_vram_restore(mis.ptr::<VramSnapshotPod>()),
                0
            );
            assert_eq!(
                cxrs_p19_renderer_screen_set_clear_color(0.1, 0.2, 0.3, 1.0, mis.mut_ptr::<f32>()),
                0
            );
        }
    }

    #[test]
    fn miri_round_trip_ffi_calls() {
        unsafe {
            assert_eq!(cxrs_p19_renderer_pure_step_frame_seq(i32::MAX), 1);
            assert_eq!(cxrs_p19_renderer_pure_step_pass_gen(0), 1);
            assert_eq!(
                cxrs_p19_renderer_pure_stand_down_can_arm(1, 1, 1, 1),
                STAND_OPTED_OUT
            );
            assert_eq!(
                cxrs_p19_renderer_pure_stand_down_can_arm(0, 1, 1, 1),
                STAND_NONE
            );

            let mut cad = PeriodCadenceOut::default();
            assert_eq!(
                cxrs_p19_renderer_pure_period_cadence(RENDERER_FIRST_LOG_AT - 1, 0, &mut cad),
                1
            );
            assert_eq!((cad.should_report, cad.report_frames), (1, RENDERER_FIRST_LOG_AT));

            let mut plan = PresentEnsurePlan::default();
            assert_eq!(
                cxrs_p19_renderer_pure_present_plan(0, 0, 1920, 1080, &mut plan),
                1
            );
            assert_eq!((plan.action, plan.clamped_w, plan.clamped_h), (PRESENT_ACT_RESIZE, 1920, 1080));

            let mut v = BenchTickVerdict::default();
            assert_eq!(
                cxrs_p19_renderer_pure_bench_tick(1, 0, 3, 4, 2, 3, &mut v),
                1
            );
            assert_eq!((v.action, v.completed_step, v.next_step), (BENCH_ACT_LOG_AND_NEXT, 0, 1));

            // Zero-length slice with null pointer succeeds cleanly (C# empty ReadOnlySpan).
            let mut top = BenchTopSavingsOut::default();
            assert_eq!(
                cxrs_p19_renderer_pure_bench_top_savings(core::ptr::null(), 0, &mut top),
                1
            );
            assert_eq!(top.count, 0);

            let saved = [0.0f64, f64::NAN, -2.5, -0.8];
            assert_eq!(
                cxrs_p19_renderer_pure_bench_top_savings(saved.as_ptr(), saved.len(), &mut top),
                1
            );
            assert_eq!((top.count, top.idx0, top.idx1), (2, 2, 3));

            assert_eq!(cxrs_p19_renderer_pure_screen_clear_action(1, 0, 0, 0), CLEAR_ACT_SWALLOW);
            assert_eq!(cxrs_p19_renderer_pure_rsp_draw_action(1, 0), RSP_ACT_SWALLOW);
            assert_eq!(cxrs_p19_renderer_pure_acoustic_tri_passes(f32::NAN, 0.01), 0);
            assert_eq!(cxrs_p19_renderer_pure_acoustic_tri_passes(0.5, 0.01), 1);
            assert_eq!(cxrs_p19_renderer_pure_stale_floats_differ(f32::NAN, f32::NAN), 0);
            assert_eq!(cxrs_p19_renderer_pure_stale_mirror_limit(-1, 10, 10), 0);

            // Live host FFI round-trip.
            let mut rgba = [0.0f32; 4];
            assert_eq!(
                cxrs_p19_renderer_screen_set_clear_color(f32::NAN, 0.5, 0.25, 1.0, rgba.as_mut_ptr()),
                1
            );
            assert_eq!(rgba, [0.0, 0.5, 0.25, 1.0]);

            let mut snap = RendererTelemetrySnapshot::default();
            assert_eq!(cxrs_p19_renderer_snapshot(&mut snap), 1);
        }
    }
}
