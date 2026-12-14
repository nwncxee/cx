//! Phase 12 Slice 4 FFI exports: NuiSolver, FrameProbe, DrawStats, EngineZones + ResSources,
//! ModelZones, and SceneWalk.

use alloc::boxed::Box;

use cx_core::perf::cores::{ModelZonesSnap, SceneWalkDecision, decide_scene_walk, nearest_rank, res_source_bucket};
use cx_host::engine::builds;
use cx_host::engine::engine_gen::LayoutId;
use cx_host::runtime::frame::FrameHost;
use cx_host::runtime::hooks::HookManager;
use cx_host::services::perf::draw_stats;
use cx_host::services::perf::engine_zones::{self, ResSourcesSnap};
use cx_host::services::perf::frame_probe;
use cx_host::services::perf::model_zones;
use cx_host::services::nui::fast_solver as nui_fast_solver;
use cx_host::services::nui::fast_solver::{KiwiCallbacks, NuiFastSolverStatus};
use cx_host::services::nui::solver as nui_solver;
use cx_host::services::nui::solver::{NoticeCb, NuiSolverStatus, SelfCheckCtx};
use cx_host::services::perf::scene_walk;

use crate::host::services::with_ffi_host_ctx;

#[inline]
unsafe fn opt_fn<T: Copy>(addr: usize) -> Option<T> {
    if addr == 0 || core::mem::size_of::<T>() != core::mem::size_of::<usize>() {
        None
    } else {
        let p = core::ptr::with_exposed_provenance::<()>(addr);
        Some(unsafe { core::mem::transmute_copy::<*const (), T>(&p) })
    }
}

// ---- NuiSolver ----

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_solver_init(
    hooks: *mut HookManager,
    frames: *mut FrameHost,
    notice_cb: usize,
) -> u8 {
    let cb = unsafe { opt_fn::<NoticeCb>(notice_cb) };
    unsafe { with_ffi_host_ctx(hooks, frames, |ctx| nui_solver::init(ctx, cb)) }
        .map(u8::from)
        .unwrap_or(0)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_nui_solver_mark_broken() {
    nui_solver::mark_broken();
    nui_fast_solver::mark_broken();
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_nui_solver_is_broken() -> u8 {
    u8::from(nui_solver::is_broken() || nui_fast_solver::is_broken())
}

// ---- NuiFastSolver (pure-Rust Cassowary engine) ----

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_fast_solver_callbacks(out: *mut KiwiCallbacks) {
    if !out.is_null() {
        unsafe { core::ptr::write_unaligned(out, nui_fast_solver::callbacks()) };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_fast_solver_init(
    hooks: *mut HookManager,
    frames: *mut FrameHost,
    notice_cb: usize,
    thunks: *const usize,
    out_origs: *mut usize,
) -> u8 {
    if thunks.is_null() || out_origs.is_null() {
        return 0;
    }
    let cb = unsafe { opt_fn::<NoticeCb>(notice_cb) };
    let th = unsafe { core::ptr::read_unaligned(thunks.cast::<[usize; 5]>()) };
    let mut origs = [0usize; 5];
    let ok = unsafe {
        with_ffi_host_ctx(hooks, frames, |ctx| {
            nui_fast_solver::init(ctx, cb, &th, &mut origs)
        })
    }
    .unwrap_or(false);
    // Written on failure too: a thunk that was prepared before a later hook failed must still
    // get its trampoline (`cx_kiwi_set_origs`), or it would drop the engine's call.
    unsafe { core::ptr::write_unaligned(out_origs.cast::<[usize; 5]>(), origs) };
    u8::from(ok)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_fast_solver_status(out: *mut NuiFastSolverStatus) {
    if !out.is_null() {
        unsafe { core::ptr::write_unaligned(out, nui_fast_solver::status_and_reset()) };
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_nui_solver_before_optimize_ptr() -> usize {
    nui_solver::before_optimize_ptr()
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_solver_status(out: *mut NuiSolverStatus) {
    if !out.is_null() {
        unsafe { *out = nui_solver::status_and_reset() };
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_nui_solver_sc_new() -> *mut SelfCheckCtx {
    Box::into_raw(Box::new(SelfCheckCtx::new()))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_solver_sc_free(ctx: *mut SelfCheckCtx) {
    if !ctx.is_null() {
        drop(unsafe { Box::from_raw(ctx) });
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_solver_sc_rebuild(
    ctx: *mut SelfCheckCtx,
    begin: isize,
    end: isize,
) {
    if let Some(c) = unsafe { ctx.as_mut() } {
        let stride = builds::offset(LayoutId::KiwiPairStride);
        unsafe { nui_solver::rebuild_index(&mut c.ix, begin, end, stride) };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_solver_sc_collect(
    ctx: *mut SelfCheckCtx,
    sym: u64,
    begin: isize,
    count: i32,
    art: u64,
    out_cand: *mut i32,
    out_cap: i32,
) -> i32 {
    let Some(c) = (unsafe { ctx.as_mut() }) else {
        return 0;
    };
    let stride = builds::offset(LayoutId::KiwiPairStride);
    let n = if count < 0 { 0usize } else { count as usize };
    let k = unsafe { nui_solver::collect_candidates(&c.ix, &mut c.cand, sym, begin, n, art, stride) };
    if !out_cand.is_null() && out_cap > 0 {
        let copy_n = k.min(out_cap as usize);
        for i in 0..copy_n {
            unsafe { *out_cand.add(i) = c.cand[i] as i32 };
        }
    }
    k as i32
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_solver_sc_clear_sym(ctx: *mut SelfCheckCtx, sym: u64) {
    if let Some(c) = unsafe { ctx.as_mut() } {
        c.ix.clear_head(sym);
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_solver_sc_add(ctx: *mut SelfCheckCtx, sym: u64, key: u64) {
    if let Some(c) = unsafe { ctx.as_mut() } {
        c.ix.add(sym, key);
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_solver_sc_covered(
    ctx: *mut SelfCheckCtx,
    sym: u64,
    begin: isize,
    count: i32,
    k: i32,
) -> u8 {
    let Some(c) = (unsafe { ctx.as_ref() }) else {
        return 0;
    };
    let stride = builds::offset(LayoutId::KiwiPairStride);
    let n = if count < 0 { 0usize } else { count as usize };
    let kk = if k < 0 { 0usize } else { (k as usize).min(c.cand.len()) };
    let missed = unsafe { nui_solver::check_covered(&c.cand[..kk], sym, begin, n, stride) };
    u8::from(missed.is_none())
}

// ---- FrameProbe ----

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_frame_probe_is_on() -> u8 {
    u8::from(frame_probe::is_on())
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_frame_probe_lap(t: *mut i64, running: u8) {
    if let Some(slot) = unsafe { t.as_mut() } {
        frame_probe::lap(slot, running != 0);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_frame_probe_frame(dt: i64) {
    frame_probe::frame(dt);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_frame_probe_nearest(
    sorted: *const i64,
    len: i32,
    n: i32,
    pct: i32,
) -> i64 {
    if sorted.is_null() || len <= 0 || n <= 0 {
        return 0;
    }
    let slice = unsafe { core::slice::from_raw_parts(sorted, len as usize) };
    let count = (n as usize).min(slice.len());
    nearest_rank(slice, count, pct)
}

// ---- DrawStats ----

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_draw_stats_init(
    hooks: *mut HookManager,
    frames: *mut FrameHost,
    arm: u8,
) -> u8 {
    unsafe { with_ffi_host_ctx(hooks, frames, |ctx| draw_stats::init(ctx, arm != 0)) }
        .map(u8::from)
        .unwrap_or(0)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_draw_stats_enabled() -> u8 {
    u8::from(draw_stats::enabled())
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_draw_stats_end_frame() {
    draw_stats::end_frame();
}

// ---- EngineZones & ResSources ----

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_engine_zones_init(
    hooks: *mut HookManager,
    frames: *mut FrameHost,
    boot_enabled: u8,
) {
    unsafe { with_ffi_host_ctx(hooks, frames, |ctx| engine_zones::init(ctx, boot_enabled != 0)) };
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_engine_zones_demand_ticks() -> i64 {
    engine_zones::demand_ticks()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_engine_zones_demand_mdl_ticks() -> i64 {
    engine_zones::demand_mdl_ticks()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_engine_zones_demand_other_ticks() -> i64 {
    engine_zones::demand_other_ticks()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_engine_zones_demand_calls() -> i64 {
    engine_zones::demand_calls()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_engine_zones_demand_tex_ticks() -> i64 {
    engine_zones::demand_tex_ticks()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_engine_zones_foreground_io_active() -> u8 {
    u8::from(engine_zones::foreground_io_active())
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_res_sources_bucket(kind: i32) -> i32 {
    res_source_bucket(kind) as i32
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_res_sources_note(kind: i32, texture: u8) {
    engine_zones::res_sources_note(kind, texture != 0);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_res_sources_reset() {
    engine_zones::res_sources_reset();
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_res_sources_snapshot(out: *mut ResSourcesSnap) {
    if !out.is_null() {
        unsafe { *out = engine_zones::res_sources_snapshot() };
    }
}

// ---- ModelZones ----

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_model_zones_init(
    hooks: *mut HookManager,
    frames: *mut FrameHost,
) -> u8 {
    unsafe { with_ffi_host_ctx(hooks, frames, model_zones::init) }
        .map(u8::from)
        .unwrap_or(0)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_model_zones_is_armed() -> u8 {
    u8::from(model_zones::is_armed())
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_model_zones_set_in_transition(active: u8) {
    model_zones::set_in_transition(active != 0);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_model_zones_mark_load_start() {
    model_zones::mark_load_start();
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_model_zones_mark_load_end() {
    model_zones::mark_load_end();
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_model_zones_load_delta(out: *mut ModelZonesSnap) -> u8 {
    let (armed, snap) = model_zones::load_delta();
    if !out.is_null() {
        unsafe { *out = snap };
    }
    u8::from(armed)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_model_zones_after_delta(out: *mut ModelZonesSnap) -> u8 {
    let (armed, snap) = model_zones::after_delta();
    if !out.is_null() {
        unsafe { *out = snap };
    }
    u8::from(armed)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_model_zones_selfcheck_close(
    child_read: i64,
    child_elapsed: i64,
    child_tex: i64,
    parent_read: i64,
    parent_elapsed: i64,
    parent_self_tex: i64,
    out_child_parse: *mut i64,
    out_outer_parse: *mut i64,
    out_snap: *mut ModelZonesSnap,
) {
    let (cp, op, snap) = model_zones::selfcheck_nested_close(
        child_read,
        child_elapsed,
        child_tex,
        parent_read,
        parent_elapsed,
        parent_self_tex,
    );
    if !out_child_parse.is_null() {
        unsafe { *out_child_parse = cp };
    }
    if !out_outer_parse.is_null() {
        unsafe { *out_outer_parse = op };
    }
    if !out_snap.is_null() {
        unsafe { *out_snap = snap };
    }
}

// ---- SceneWalk ----

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_scene_walk_init(
    hooks: *mut HookManager,
    frames: *mut FrameHost,
    skip_boot: i32,
    timed_boot: u8,
) {
    unsafe {
        with_ffi_host_ctx(hooks, frames, |ctx| {
            scene_walk::init(ctx, skip_boot, timed_boot != 0);
        })
    };
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_scene_walk_set_alloy(active: u8) {
    scene_walk::set_alloy_active(active != 0);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_scene_walk_decide(skip: i32) -> SceneWalkDecision {
    decide_scene_walk(skip)
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::ptr::null_mut;

    #[test]
    fn miri_safe_null_guards_and_roundtrips() {
        unsafe {
            assert_eq!(cxrs_nui_solver_init(null_mut(), null_mut(), 0), 0);
            cxrs_nui_solver_status(null_mut());
            let mut cbs = KiwiCallbacks::default();
            cxrs_nui_fast_solver_callbacks(&mut cbs);
            assert_ne!(cbs.add_cn, 0);
            assert_ne!(cbs.rem_cn, 0);
            assert_ne!(cbs.add_edit, 0);
            assert_ne!(cbs.rem_edit, 0);
            assert_ne!(cbs.suggest, 0);
            assert_ne!(cbs.post_check, 0);
            assert_eq!(
                cxrs_nui_fast_solver_init(null_mut(), null_mut(), 0, core::ptr::null(), null_mut()),
                0
            );
            cxrs_nui_fast_solver_status(null_mut());
            let sc = cxrs_nui_solver_sc_new();
            assert!(!sc.is_null());
            cxrs_nui_solver_sc_add(sc, 3, 5);
            cxrs_nui_solver_sc_clear_sym(sc, 3);
            cxrs_nui_solver_sc_free(sc);

            let mut t = 0i64;
            cxrs_frame_probe_lap(&mut t, 1);
            assert_eq!(t, 0);
            cxrs_frame_probe_frame(100);
            let arr = [2i64, 4, 6, 8, 1000];
            assert_eq!(cxrs_frame_probe_nearest(arr.as_ptr(), 5, 5, 50), 6);
            assert_eq!(cxrs_frame_probe_nearest(core::ptr::null(), 0, 0, 50), 0);

            assert_eq!(cxrs_draw_stats_init(null_mut(), null_mut(), 0), 0);
            cxrs_draw_stats_end_frame();

            cxrs_engine_zones_init(null_mut(), null_mut(), 0);
            cxrs_res_sources_reset();
            cxrs_res_sources_note(1, 1);
            cxrs_res_sources_note(5, 0);
            let mut rs = ResSourcesSnap::default();
            cxrs_res_sources_snapshot(&mut rs);
            assert_eq!(rs.tex1, 1);
            assert_eq!(rs.rest4, 1);
            cxrs_res_sources_reset();

            assert_eq!(cxrs_model_zones_init(null_mut(), null_mut()), 0);
            let mut cp = 0i64;
            let mut op = 0i64;
            let mut mz = ModelZonesSnap::default();
            cxrs_model_zones_selfcheck_close(10, 40, 5, 30, 100, 20, &mut cp, &mut op, &mut mz);
            assert_eq!(cp, 25);
            assert_eq!(op, 10);
            assert_eq!(mz.parse, 35);

            cxrs_scene_walk_init(null_mut(), null_mut(), 3, 1);
            cxrs_scene_walk_set_alloy(0);
            let d = cxrs_scene_walk_decide(3);
            assert_eq!(d.skip_bsp, 1);
            assert_eq!(d.skip_buckets, 1);
            assert_eq!(d.cadence, 0);
        }
    }

    #[test]
    fn nui_fast_solver_ffi_null_guards_callbacks_unaligned_and_broken_miri_safe() {
        use cx_host::services::nui::fast_solver::{CX_KIWI_CALL_ORIG, KiwiReplay};

        type PtrCb = unsafe extern "C" fn(usize, usize, *mut KiwiReplay) -> i32;
        type PtrF64Cb = unsafe extern "C" fn(usize, usize, f64, *mut KiwiReplay) -> i32;
        type PostCheckCb = unsafe extern "C" fn(usize);

        unsafe {
            // Null output guard on callbacks
            cxrs_nui_fast_solver_callbacks(null_mut());

            // Unaligned output pointer on callbacks (exercises write_unaligned under Miri)
            let mut raw_cb_buf = [0u8; core::mem::size_of::<KiwiCallbacks>() + 1];
            let unaligned_cb_ptr = raw_cb_buf.as_mut_ptr().add(1).cast::<KiwiCallbacks>();
            cxrs_nui_fast_solver_callbacks(unaligned_cb_ptr);
            let cbs = core::ptr::read_unaligned(unaligned_cb_ptr);
            assert_ne!(cbs.add_cn, 0);
            assert_ne!(cbs.rem_cn, 0);
            assert_ne!(cbs.add_edit, 0);
            assert_ne!(cbs.rem_edit, 0);
            assert_ne!(cbs.suggest, 0);
            assert_ne!(cbs.post_check, 0);

            // Invoke all 6 callback pointers with null arguments
            let add_cn: PtrCb = opt_fn(cbs.add_cn).expect("add_cn fn");
            let rem_cn: PtrCb = opt_fn(cbs.rem_cn).expect("rem_cn fn");
            let add_edit: PtrF64Cb = opt_fn(cbs.add_edit).expect("add_edit fn");
            let rem_edit: PtrCb = opt_fn(cbs.rem_edit).expect("rem_edit fn");
            let suggest: PtrF64Cb = opt_fn(cbs.suggest).expect("suggest fn");
            let post_check: PostCheckCb = opt_fn(cbs.post_check).expect("post_check fn");

            assert_eq!(add_cn(0, 0, null_mut()), CX_KIWI_CALL_ORIG);
            assert_eq!(rem_cn(0, 0, null_mut()), CX_KIWI_CALL_ORIG);
            assert_eq!(add_edit(0, 0, 100.0, null_mut()), CX_KIWI_CALL_ORIG);
            assert_eq!(rem_edit(0, 0, null_mut()), CX_KIWI_CALL_ORIG);
            assert_eq!(suggest(0, 0, 42.0, null_mut()), CX_KIWI_CALL_ORIG);
            post_check(0);

            // Null-pointer guards return before touching out_origs.
            let thunks = [0x10usize, 0x20, 0x30, 0x40, 0x50];
            let mut origs = [0xAAusize; 5];
            assert_eq!(
                cxrs_nui_fast_solver_init(null_mut(), null_mut(), 0, thunks.as_ptr(), null_mut()),
                0
            );
            assert_eq!(
                cxrs_nui_fast_solver_init(
                    null_mut(),
                    null_mut(),
                    0,
                    core::ptr::null(),
                    origs.as_mut_ptr(),
                ),
                0
            );
            assert_eq!(origs, [0xAAusize; 5]);
            assert_eq!(
                cxrs_nui_fast_solver_init(
                    null_mut(),
                    null_mut(),
                    0,
                    thunks.as_ptr(),
                    origs.as_mut_ptr(),
                ),
                0
            );
            // A failed init still reports its trampolines (none prepared here), so the caller can
            // always hand them to cx_kiwi_set_origs and a prepared thunk never lacks its original.
            assert_eq!(origs, [0usize; 5]);

            // Unaligned thunks/origs buffers on init
            let mut raw_th = [0u8; core::mem::size_of::<[usize; 5]>() + 1];
            let mut raw_og = [0x55u8; core::mem::size_of::<[usize; 5]>() + 1];
            core::ptr::write_unaligned(raw_th.as_mut_ptr().add(1).cast::<[usize; 5]>(), thunks);
            assert_eq!(
                cxrs_nui_fast_solver_init(
                    null_mut(),
                    null_mut(),
                    0,
                    raw_th.as_ptr().add(1).cast::<usize>(),
                    raw_og.as_mut_ptr().add(1).cast::<usize>(),
                ),
                0
            );
            assert_eq!(raw_og[0], 0x55);
            assert!(raw_og[1..].iter().all(|&b| b == 0));

            // Non-null status (including unaligned) + reset semantics
            let mut st = NuiFastSolverStatus {
                active: 9,
                broken: 9,
                constraints: 99,
                folded_pins: 99,
                folded_consts: 99,
                deduped_eqs: 99,
                suggests: 99,
                fallbacks: 99,
            };
            cxrs_nui_fast_solver_status(&mut st);
            assert_eq!(st.active, 0);
            assert_eq!(st.constraints, 0);
            assert_eq!(st.folded_pins, 0);
            assert_eq!(st.folded_consts, 0);
            assert_eq!(st.deduped_eqs, 0);
            assert_eq!(st.suggests, 0);
            assert_eq!(st.fallbacks, 0);

            let mut raw_st_buf = [0xFFu8; core::mem::size_of::<NuiFastSolverStatus>() + 1];
            let unaligned_st_ptr = raw_st_buf.as_mut_ptr().add(1).cast::<NuiFastSolverStatus>();
            cxrs_nui_fast_solver_status(unaligned_st_ptr);
            let st2 = core::ptr::read_unaligned(unaligned_st_ptr);
            assert_eq!(st2.constraints, 0);
            assert_eq!(st2.fallbacks, 0);

            // mark_broken / is_broken roundtrip propagates to status.broken
            cxrs_nui_solver_mark_broken();
            assert_eq!(cxrs_nui_solver_is_broken(), 1);
            let mut st3 = NuiFastSolverStatus::default();
            cxrs_nui_fast_solver_status(&mut st3);
            assert_eq!(st3.broken, 1);
        }
    }
}
