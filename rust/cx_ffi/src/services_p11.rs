//! Phase 11 service and codec FFI entry points exported by `libcxrs`.

use cx_core::camera_drive::{forward_slots, heading_deg, slew, tenths};
use cx_core::light_trace::{due_fog, due_scalar, due_triple, fog_kept, minor_code, moved_v3};
use cx_core::load_bar::{advance, combine, hit_skip};
use cx_core::server_ping::{build_probe, match_reply, parse_endpoint};
use cx_core::step_guard::is_step_2d;
use cx_host::frame::FrameHost;
use cx_host::hooks::HookManager;
use cx_host::services::camera_drive::{
    CameraDriveCtx, CameraDriveRustService, CameraDriveStats, ReadCtxCb, set_read_ctx_cb,
    stats as camera_drive_stats,
};
use cx_host::services::client_exit::{
    ClientExitRustService, CrashQuittingCb, CrashSetOrigCb, QuitCb, configure as exit_configure,
};
use cx_host::services::hotkey_server_link::{
    ArmSetCb, HotkeyServerLinkRustService, PolicyApplyCb, PresentTokenCb,
    set_callbacks as server_link_callbacks,
};
use cx_host::services::light_trace::{
    LightTraceRustService, ReadAlloyCb, configure as light_trace_configure,
    set_enabled as light_trace_set_enabled, status_snapshot as light_trace_status,
};
use cx_host::services::load_bar::{
    HoldHookedCb, LoadBarRustService, bake_step, end as load_bar_end, engine_status, live_bar,
    orig_addr, set_hold_hooked_cb, snapshot as load_bar_snapshot,
};
use cx_host::services::prompt_command::{
    DispatchCb, KnowsCb, PromptCommandRustService, echo as prompt_echo,
    set_callbacks as prompt_callbacks,
};
use cx_host::services::step_guard::{
    StepGuardRustService, StepLogEnabledCb, ledger as step_guard_ledger, set_step_log_cb,
};

use crate::services::{init_rust_service, slice_or_empty};

#[inline]
pub(crate) unsafe fn fn_from_usize<T: Copy>(addr: usize) -> Option<T> {
    if addr == 0 || core::mem::size_of::<T>() != core::mem::size_of::<*const ()>() {
        return None;
    }
    let fp = core::ptr::with_exposed_provenance::<()>(addr);
    Some(unsafe { core::mem::transmute_copy::<*const (), T>(&fp) })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_hotkey_server_link_init(
    hooks: *mut HookManager,
    frames: *mut FrameHost,
    present_token_cb: usize,
    arm_set_cb: usize,
    policy_apply_cb: usize,
) -> u8 {
    server_link_callbacks(
        unsafe { fn_from_usize::<PresentTokenCb>(present_token_cb) },
        unsafe { fn_from_usize::<ArmSetCb>(arm_set_cb) },
        unsafe { fn_from_usize::<PolicyApplyCb>(policy_apply_cb) },
    );
    let mut svc = HotkeyServerLinkRustService;
    unsafe { init_rust_service(&mut svc, hooks, frames) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_prompt_command_init(
    hooks: *mut HookManager,
    frames: *mut FrameHost,
    knows_cb: usize,
    dispatch_cb: usize,
) -> u8 {
    prompt_callbacks(
        unsafe { fn_from_usize::<KnowsCb>(knows_cb) },
        unsafe { fn_from_usize::<DispatchCb>(dispatch_cb) },
    );
    let mut svc = PromptCommandRustService;
    unsafe { init_rust_service(&mut svc, hooks, frames) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_prompt_echo(ptr: *const u8, len: usize) {
    prompt_echo(unsafe { slice_or_empty(ptr, len) });
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_client_exit_init(
    hooks: *mut HookManager,
    frames: *mut FrameHost,
    on_quit_cb: usize,
    crash_thunk_addr: usize,
    crash_set_orig_cb: usize,
    crash_quitting_cb: usize,
) -> u8 {
    exit_configure(
        unsafe { fn_from_usize::<QuitCb>(on_quit_cb) },
        crash_thunk_addr,
        unsafe { fn_from_usize::<CrashSetOrigCb>(crash_set_orig_cb) },
        unsafe { fn_from_usize::<CrashQuittingCb>(crash_quitting_cb) },
    );
    let mut svc = ClientExitRustService;
    unsafe { init_rust_service(&mut svc, hooks, frames) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_load_bar_init(
    hooks: *mut HookManager,
    frames: *mut FrameHost,
    renderer_on: u8,
    hold_hooked_cb: usize,
) -> u8 {
    set_hold_hooked_cb(unsafe { fn_from_usize::<HoldHookedCb>(hold_hooked_cb) });
    let mut svc = LoadBarRustService {
        renderer_on: renderer_on != 0,
    };
    unsafe { init_rust_service(&mut svc, hooks, frames) }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_load_bar_combine(
    engine01: f32,
    bake01: f32,
    engine_ran: u8,
    bake_phase: u8,
) -> f32 {
    combine(engine01, bake01, engine_ran != 0, bake_phase != 0)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_load_bar_advance(shown: f32, target: f32) -> f32 {
    advance(shown, target)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_load_bar_hit_skip(
    x: f32,
    y: f32,
    skip_open: u8,
    x0: f32,
    x1: f32,
    y0: f32,
    y1: f32,
) -> u8 {
    u8::from(hit_skip(x, y, skip_open != 0, x0, x1, y0, y1))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_load_bar_live_bar() -> isize {
    live_bar()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_load_bar_orig() -> isize {
    orig_addr()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_load_bar_engine_status(
    bar: isize,
    percent: f32,
    hold_can_follow: u8,
) -> f32 {
    engine_status(bar, percent, hold_can_follow != 0)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_load_bar_bake_step(fraction: f32, skip_open: u8) -> f32 {
    bake_step(fraction, skip_open != 0)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_load_bar_end() {
    load_bar_end();
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_load_bar_state(
    out_bake: *mut u8,
    out_skip_open: *mut u8,
    out_shown: *mut f32,
) {
    let st = load_bar_snapshot();
    if !out_bake.is_null() {
        unsafe { *out_bake = u8::from(st.bake) };
    }
    if !out_skip_open.is_null() {
        unsafe { *out_skip_open = u8::from(st.skip_open) };
    }
    if !out_shown.is_null() {
        unsafe { *out_shown = st.shown };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_server_ping_parse_endpoint(ptr: *const u8, len: usize) -> u64 {
    parse_endpoint(unsafe { slice_or_empty(ptr, len) })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_server_ping_build_probe(
    tag: u32,
    out_buf: *mut u8,
    cap: usize,
) -> usize {
    let probe = build_probe(tag);
    if !out_buf.is_null() && cap >= probe.len() {
        unsafe { core::ptr::copy_nonoverlapping(probe.as_ptr(), out_buf, probe.len()) };
    }
    probe.len()
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_server_ping_match_reply(
    ptr: *const u8,
    len: usize,
    tag: u32,
) -> u8 {
    u8::from(match_reply(unsafe { slice_or_empty(ptr, len) }, tag))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_step_guard_init(
    hooks: *mut HookManager,
    frames: *mut FrameHost,
    step_log_cb: usize,
) -> u8 {
    set_step_log_cb(unsafe { fn_from_usize::<StepLogEnabledCb>(step_log_cb) });
    let mut svc = StepGuardRustService;
    unsafe { init_rust_service(&mut svc, hooks, frames) }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_step_guard_is_step(ax: f32, ay: f32, bx: f32, by: f32) -> u8 {
    u8::from(is_step_2d(ax, ay, bx, by))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_step_guard_stats(
    out_live: *mut u8,
    out_probe_ok: *mut u8,
    out_steps: *mut u64,
    out_walk: *mut u64,
    out_drive: *mut u64,
) {
    let l = step_guard_ledger();
    if !out_live.is_null() {
        unsafe { *out_live = u8::from(l.live) };
    }
    if !out_probe_ok.is_null() {
        unsafe { *out_probe_ok = u8::from(l.probe_ok) };
    }
    if !out_steps.is_null() {
        unsafe { *out_steps = l.steps };
    }
    if !out_walk.is_null() {
        unsafe { *out_walk = l.walk_refusals };
    }
    if !out_drive.is_null() {
        unsafe { *out_drive = l.drive_refusals };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_light_trace_init(
    hooks: *mut HookManager,
    frames: *mut FrameHost,
    enabled: u8,
    read_alloy_cb: usize,
) -> u8 {
    light_trace_configure(
        enabled != 0,
        unsafe { fn_from_usize::<ReadAlloyCb>(read_alloy_cb) },
    );
    let mut svc = LightTraceRustService;
    unsafe { init_rust_service(&mut svc, hooks, frames) }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_light_trace_set_enabled(on: u8, log_edge: u8) {
    light_trace_set_enabled(on != 0, log_edge != 0);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_light_trace_status(
    out_armed: *mut u8,
    out_lines: *mut u64,
    why_buf: *mut u8,
    why_cap: usize,
) -> usize {
    let (armed, lines, why) = light_trace_status();
    if !out_armed.is_null() {
        unsafe { *out_armed = u8::from(armed) };
    }
    if !out_lines.is_null() {
        unsafe { *out_lines = lines };
    }
    let bytes = why.as_bytes();
    if !why_buf.is_null() && why_cap > 0 {
        let n = bytes.len().min(why_cap);
        unsafe { core::ptr::copy_nonoverlapping(bytes.as_ptr(), why_buf, n) };
    }
    bytes.len()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_light_trace_minor_code(minor: u8) -> u8 {
    minor_code(minor)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_light_trace_due_triple(
    now_ms: i64,
    last_ms: i64,
    last_9f: *const f32,
    next_9f: *const f32,
) -> u8 {
    if last_9f.is_null() || next_9f.is_null() {
        return 0;
    }
    let a = unsafe { core::slice::from_raw_parts(last_9f, 9) };
    let b = unsafe { core::slice::from_raw_parts(next_9f, 9) };
    u8::from(due_triple(
        now_ms,
        last_ms,
        [a[0], a[1], a[2]],
        [a[3], a[4], a[5]],
        [a[6], a[7], a[8]],
        [b[0], b[1], b[2]],
        [b[3], b[4], b[5]],
        [b[6], b[7], b[8]],
    ))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_light_trace_due_scalar(
    now_ms: i64,
    last_ms: i64,
    last: f32,
    next: f32,
    eps: f32,
) -> u8 {
    u8::from(due_scalar(now_ms, last_ms, last, next, eps))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_light_trace_due_fog(
    now_ms: i64,
    last_ms: i64,
    last_n: f32,
    next_n: f32,
    lr: f32,
    lg: f32,
    lb: f32,
    nr: f32,
    ng: f32,
    nb: f32,
) -> u8 {
    u8::from(due_fog(now_ms, last_ms, last_n, next_n, [lr, lg, lb], [nr, ng, nb]))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_light_trace_moved(
    ax: f32,
    ay: f32,
    az: f32,
    bx: f32,
    by: f32,
    bz: f32,
    eps: f32,
) -> u8 {
    u8::from(moved_v3(ax, ay, az, bx, by, bz, eps))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_light_trace_fog_kept(x: f32, y: f32, z: f32) -> u8 {
    u8::from(fog_kept(x, y, z))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_camera_drive_init(
    hooks: *mut HookManager,
    frames: *mut FrameHost,
    read_ctx_cb: usize,
) -> u8 {
    let _ = core::mem::size_of::<CameraDriveCtx>();
    set_read_ctx_cb(unsafe { fn_from_usize::<ReadCtxCb>(read_ctx_cb) });
    let mut svc = CameraDriveRustService;
    unsafe { init_rust_service(&mut svc, hooks, frames) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_camera_drive_stats(out: *mut CameraDriveStats) {
    if !out.is_null() {
        unsafe { *out = camera_drive_stats() };
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_camera_drive_heading(rx: f32, ry: f32, f: f32, s: f32) -> f32 {
    heading_deg(rx, ry, f, s)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_camera_drive_slew(from: f32, to: f32, rate: f32, dt: f32) -> f32 {
    slew(from, to, rate, dt)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_camera_drive_tenths(deg: f32) -> i32 {
    tenths(deg)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_camera_drive_forward_slots(
    face: u8,
    f_pos: u8,
    run: i32,
    walk: i32,
    out_run: *mut i32,
    out_walk: *mut i32,
) {
    let (r, w) = forward_slots(face != 0, f_pos != 0, run, walk);
    if !out_run.is_null() {
        unsafe { *out_run = r };
    }
    if !out_walk.is_null() {
        unsafe { *out_walk = w };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slice2_ffi_is_null_safe_and_miri_clean() {
        unsafe {
            assert_eq!(cxrs_hotkey_server_link_init(core::ptr::null_mut(), core::ptr::null_mut(), 0, 0, 0), 0);
            assert_eq!(cxrs_prompt_command_init(core::ptr::null_mut(), core::ptr::null_mut(), 0, 0), 0);
            cxrs_prompt_echo(core::ptr::null(), 0);
            assert_eq!(cxrs_client_exit_init(core::ptr::null_mut(), core::ptr::null_mut(), 0, 0, 0, 0), 0);
            assert_eq!(cxrs_load_bar_init(core::ptr::null_mut(), core::ptr::null_mut(), 1, 0), 0);

            assert_eq!(cxrs_load_bar_combine(1.0, 0.0, 1, 0), 0.65);
            assert_eq!(cxrs_load_bar_advance(0.4, 0.2), 0.4);
            assert_eq!(cxrs_load_bar_hit_skip(5.0, 5.0, 0, 0.0, 10.0, 0.0, 10.0), 0);
            assert_eq!(cxrs_load_bar_hit_skip(5.0, 5.0, 1, 0.0, 10.0, 0.0, 10.0), 1);
            assert_eq!(cxrs_load_bar_engine_status(0, 42.0, 1), 42.0);
            let _ = cxrs_load_bar_bake_step(0.5, 1);
            let mut bake = 0u8;
            let mut skip = 0u8;
            let mut shown = 0.0f32;
            cxrs_load_bar_state(&mut bake, &mut skip, &mut shown);
            assert_eq!((bake, skip), (1, 1));
            cxrs_load_bar_end();
            cxrs_load_bar_state(core::ptr::null_mut(), core::ptr::null_mut(), core::ptr::null_mut());

            assert_eq!(cxrs_server_ping_parse_endpoint(core::ptr::null(), 0), 0);
            let ep = b"10.1.2.3:5121";
            let packed = cxrs_server_ping_parse_endpoint(ep.as_ptr(), ep.len());
            assert_eq!(packed, ((10u64 << 40) | (1u64 << 32) | (2u64 << 24) | (3u64 << 16)) | 5121);
            assert_eq!(cxrs_server_ping_build_probe(0x1122_3344, core::ptr::null_mut(), 0), 11);
            let mut probe = [0u8; 11];
            assert_eq!(cxrs_server_ping_build_probe(0x1122_3344, probe.as_mut_ptr(), probe.len()), 11);
            probe[3] = b'R';
            assert_eq!(cxrs_server_ping_match_reply(probe.as_ptr(), probe.len(), 0x1122_3344), 1);
            assert_eq!(cxrs_server_ping_match_reply(core::ptr::null(), 0, 0), 0);
        }
    }

    #[test]
    fn slice3_ffi_is_null_safe_and_miri_clean() {
        unsafe {
            assert_eq!(cxrs_step_guard_init(core::ptr::null_mut(), core::ptr::null_mut(), 0), 0);
            cxrs_step_guard_stats(
                core::ptr::null_mut(),
                core::ptr::null_mut(),
                core::ptr::null_mut(),
                core::ptr::null_mut(),
                core::ptr::null_mut(),
            );
            let mut live = 1u8;
            let mut probe = 1u8;
            let mut steps = 9u64;
            let mut walk = 9u64;
            let mut drive = 9u64;
            cxrs_step_guard_stats(&mut live, &mut probe, &mut steps, &mut walk, &mut drive);
            assert_eq!((live, probe, steps, walk, drive), (0, 0, 0, 0, 0));
            assert_eq!(cxrs_step_guard_is_step(0.0, 0.0, 0.0, 0.0), 0);
            assert_eq!(cxrs_step_guard_is_step(1.0, 2.0, 1.05, 2.0), 1);

            assert_eq!(cxrs_light_trace_init(core::ptr::null_mut(), core::ptr::null_mut(), 0, 0), 0);
            cxrs_light_trace_set_enabled(0, 0);
            cxrs_light_trace_status(core::ptr::null_mut(), core::ptr::null_mut(), core::ptr::null_mut(), 0);
            let mut armed = 1u8;
            let mut lines = 99u64;
            let mut why_buf = [0u8; 64];
            let why_len = cxrs_light_trace_status(&mut armed, &mut lines, why_buf.as_mut_ptr(), why_buf.len());
            assert_eq!(armed, 0);
            assert!(why_len > 0);
            assert_eq!(cxrs_light_trace_minor_code(0x09), 5);
            assert_eq!(cxrs_light_trace_due_triple(0, 0, core::ptr::null(), core::ptr::null()), 0);
            let z = [0.0f32; 9];
            let m = [0.05f32, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
            assert_eq!(cxrs_light_trace_due_triple(1000, 0, z.as_ptr(), m.as_ptr()), 1);
            assert_eq!(cxrs_light_trace_due_scalar(1000, 0, 0.0, 0.02, 0.01), 1);
            assert_eq!(cxrs_light_trace_due_fog(1000, 0, 10.0, 11.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0), 1);
            assert_eq!(cxrs_light_trace_moved(0.0, 0.0, 0.0, 0.1, 0.0, 0.0, 0.01), 1);
            assert_eq!(cxrs_light_trace_fog_kept(-1e7, -1e7, -1e7), 1);

            assert_eq!(cxrs_camera_drive_init(core::ptr::null_mut(), core::ptr::null_mut(), 0), 0);
            cxrs_camera_drive_stats(core::ptr::null_mut());
            let mut stats = CameraDriveStats::default();
            cxrs_camera_drive_stats(&mut stats);
            assert_eq!(cxrs_camera_drive_tenths(cxrs_camera_drive_heading(1.0, 0.0, 1.0, 0.0)), 900);
            assert_eq!(cxrs_camera_drive_tenths(cxrs_camera_drive_slew(350.0, 10.0, 540.0, 0.01)), 3554);
            cxrs_camera_drive_forward_slots(0, 0, 0, 0, core::ptr::null_mut(), core::ptr::null_mut());
            let mut r = 0i32;
            let mut w = 0i32;
            cxrs_camera_drive_forward_slots(0, 0, 0, 0, &mut r, &mut w);
            assert_eq!((r, w), (1, 0));
        }
    }
}
