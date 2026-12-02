//! Phase 11 service and codec FFI entry points exported by `libcxrs`.

use cx_core::load_bar::{advance, combine, hit_skip};
use cx_core::server_ping::{build_probe, match_reply, parse_endpoint};
use cx_host::frame::FrameHost;
use cx_host::hooks::HookManager;
use cx_host::services::client_exit::{
    ClientExitRustService, CrashQuittingCb, CrashSetOrigCb, QuitCb, configure as exit_configure,
};
use cx_host::services::hotkey_server_link::{
    ArmSetCb, HotkeyServerLinkRustService, PolicyApplyCb, PresentTokenCb,
    set_callbacks as server_link_callbacks,
};
use cx_host::services::load_bar::{
    HoldHookedCb, LoadBarRustService, bake_step, end as load_bar_end, engine_status, live_bar,
    orig_addr, set_hold_hooked_cb, snapshot as load_bar_snapshot,
};
use cx_host::services::prompt_command::{
    DispatchCb, KnowsCb, PromptCommandRustService, echo as prompt_echo,
    set_callbacks as prompt_callbacks,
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
}
