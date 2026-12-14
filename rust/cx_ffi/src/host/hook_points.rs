//! C ABI exports for named hook points (ADR-0066, `managed/Services/Plugins/HookPoints.cs`).

use core::ffi::c_void;

use cx_host::runtime::frame::FrameHost;
use cx_host::runtime::hook_points;

use crate::bytes_from_raw;

#[inline]
fn mut_ptr_ok<T>(p: *mut T) -> bool {
    !p.is_null() && p.is_aligned()
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_hp_find(name_ptr: *const u8, name_len: usize) -> i32 {
    hook_points::find(unsafe { bytes_from_raw(name_ptr, name_len) })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_hp_declare(name_ptr: *const u8, name_len: usize) -> i32 {
    hook_points::declare(unsafe { bytes_from_raw(name_ptr, name_len) })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_hp_declare_host(name_ptr: *const u8, name_len: usize) -> i32 {
    hook_points::declare_host(unsafe { bytes_from_raw(name_ptr, name_len) })
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_hp_extension_fires(point: i32) -> u8 {
    u8::from(hook_points::extension_fires(point))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_hp_on(
    point: i32,
    phase: i32,
    fn_addr: usize,
    user: usize,
    owner: i32,
) -> i32 {
    hook_points::on(point, phase, fn_addr, user, owner)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_hp_revoke(owner: i32) -> i32 {
    hook_points::revoke(owner)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_hp_close(frames: *mut FrameHost) -> u8 {
    let fh = if mut_ptr_ok(frames) {
        Some(unsafe { &mut *frames })
    } else {
        None
    };
    u8::from(hook_points::close(fh))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_hp_closed() -> u8 {
    u8::from(hook_points::closed())
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_hp_hooked(point: i32) -> u8 {
    u8::from(hook_points::hooked(point))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_hp_before(point: i32, ctx: *mut c_void) -> u8 {
    u8::from(hook_points::before(point, ctx))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_hp_after(point: i32, ctx: *mut c_void) {
    hook_points::after(point, ctx);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_hp_reset_for_selfcheck() -> u8 {
    u8::from(hook_points::reset_for_selfcheck())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::MisalignedBuf;
    use core::sync::atomic::{AtomicI32, Ordering};
    use cx_core::framework::hook_points::{FRAME_START, PHASE_AFTER, PHASE_BEFORE, REFUSED_CLOSED};

    static FRAME_CALLS: AtomicI32 = AtomicI32::new(0);

    unsafe extern "C" fn count_cb(_user: *mut c_void, ctx: *mut c_void) -> i32 {
        FRAME_CALLS.fetch_add(1, Ordering::Relaxed);
        if !ctx.is_null() {
            let fctx = unsafe { &*(ctx.cast::<hook_points::FrameCtx>()) };
            assert!(fctx.frame >= 1);
            assert!(fctx.dt >= 0.0);
        }
        0
    }

    #[test]
    fn ffi_handles_null_and_misaligned_safely_and_roundtrips() {
        assert_eq!(cxrs_hp_reset_for_selfcheck(), 1);
        assert_eq!(unsafe { cxrs_hp_find(core::ptr::null(), 0) }, -1);
        let name = b"ffi.point";
        let p = unsafe { cxrs_hp_declare(name.as_ptr(), name.len()) };
        assert!(p >= 3);
        assert_eq!(unsafe { cxrs_hp_find(name.as_ptr(), name.len()) }, p);
        assert_eq!(cxrs_hp_extension_fires(p), 1);
        assert_eq!(cxrs_hp_extension_fires(FRAME_START), 0);
        assert_eq!(cxrs_hp_hooked(p), 0);

        let cb = count_cb as *const () as usize;
        assert_eq!(cxrs_hp_on(p, PHASE_BEFORE, cb, 0, 1), 0);
        assert_eq!(cxrs_hp_hooked(p), 1);

        // Misaligned FrameHost pointer is rejected safely without UB.
        let mut mis = MisalignedBuf::<256>::zeroed();
        assert_eq!(unsafe { cxrs_hp_close(mis.mut_ptr::<FrameHost>()) }, 0);
        assert_eq!(cxrs_hp_closed(), 1);
        assert_eq!(cxrs_hp_on(p, PHASE_AFTER, cb, 0, 1), REFUSED_CLOSED);
        assert_eq!(cxrs_hp_reset_for_selfcheck(), 1);
        assert_eq!(cxrs_hp_closed(), 0);

        // End-to-end frame wiring via FrameHost (run last since frames_wired latches for the process).
        FRAME_CALLS.store(0, Ordering::Relaxed);
        assert_eq!(cxrs_hp_on(FRAME_START, PHASE_AFTER, cb, 0, 1), 0);
        let mut fh = FrameHost::new();
        assert_eq!(unsafe { cxrs_hp_close(&mut fh) }, 1);
        assert_eq!(fh.ordered_names(0), vec!["hooks.frame.start"]);
        assert_eq!(fh.ordered_names(1), vec!["hooks.frame.prepresent"]);
        assert_eq!(fh.ordered_names(2), vec!["hooks.frame.postpresent"]);
        fh.seal();
        fh.run_phase(0, None);
        assert_eq!(FRAME_CALLS.load(Ordering::Relaxed), 1);
        assert_eq!(cxrs_hp_reset_for_selfcheck(), 0);
    }
}
