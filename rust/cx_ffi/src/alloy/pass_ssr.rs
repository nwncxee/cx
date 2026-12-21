//! Screen-space reflections' C ABI (`cx_alloy::ssr`), for the shim's `AlloyRenderer.VkSsr`: arming the pass ahead
//! of the colour pass (the record pair it attaches), the planar mirror's targets, and recording the frame's two
//! parts: the dry scan ahead of the mirror, the chains and the three stages after it. A scan's completion lands
//! through `cxrs_alloy_ssr_landed`. The programs load through `cxrs_alloy_program_load` and
//! `cxrs_alloy_program_load_reflected` (pass `cx_alloy::PASS_SSR`).
//!
//! **Thread:** every export is the game thread's.

use cx_alloy::ssr::{SSR, SsrArm, SsrFrame, SsrOut, SsrState};
use cx_vk::Device;

use super::pass::{dev_in, out_ok};

/// One call of `which` on the pass with `*input` read; FAILED (also in `out` when writable) for a bad argument.
unsafe fn call<T: Copy>(
    dev: *const Device,
    input: *const T,
    out: *mut SsrOut,
    which: fn(&mut SsrState, &Device, &T, &mut SsrOut),
) -> u8 {
    let Some(d) = (unsafe { dev_in(dev) }) else { return cx_alloy::status::FAILED };
    if input.is_null() || !input.is_aligned() || !out_ok(out) {
        return cx_alloy::status::FAILED;
    }
    let f = unsafe { input.read() };
    let mut o = SsrOut::default();
    which(&mut SSR.lock(), d, &f, &mut o);
    unsafe { out.write(o) };
    o.status
}

/// Arms the pass for this frame ahead of the colour pass: READY with the record pair, IDLE (off, a debug view, a
/// capture), the slots to load in `out.need` (the dry scan's text at `out.dry_group`), NEED_ROOM, or FAILED
/// (stood down, or this frame's targets refused). Also returned.
///
/// # Safety
/// `dev` as [`dev_in`]; `arm` readable, `out` writable, both aligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_ssr_arm(dev: *const Device, arm: *const SsrArm, out: *mut SsrOut) -> u8 {
    unsafe { call(dev, arm, out, SsrState::arm) }
}

/// The planar mirror's targets at 1/`div` of the `vw` x `vh` viewport: READY with them in `out`, NEED_ROOM, or
/// FAILED (refused: the mirror sits the session out; or the pass is not armed). Also returned.
///
/// # Safety
/// `dev` as [`dev_in`]; `out` writable and aligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_ssr_planar(dev: *const Device, vw: i32, vh: i32, div: i32, last_try: u8, out: *mut SsrOut) -> u8 {
    let Some(d) = (unsafe { dev_in(dev) }) else { return cx_alloy::status::FAILED };
    if !out_ok(out) {
        return cx_alloy::status::FAILED;
    }
    let mut o = SsrOut::default();
    SSR.lock().planar(d, vw, vh, div, last_try != 0, &mut o);
    unsafe { out.write(o) };
    o.status
}

/// Begins the frame after the deferred walk: READY, with the dry scan's recording in `out.bytes` and its callback
/// word in `out.dry_arg` when one is due; IDLE when the pass was not armed.
///
/// # Safety
/// `dev` as [`dev_in`]; `frame` readable, `out` writable, both aligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_ssr_begin(dev: *const Device, frame: *const SsrFrame, out: *mut SsrOut) -> u8 {
    unsafe { call(dev, frame, out, SsrState::begin) }
}

/// Records the chains, the trace, the resolve and the temporal stage after the planar mirror: RECORDED, IDLE (not
/// begun, or the view is dry), NEED_ROOM, or FAILED.
///
/// # Safety
/// As [`cxrs_alloy_ssr_begin`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_ssr_record(dev: *const Device, frame: *const SsrFrame, out: *mut SsrOut) -> u8 {
    unsafe { call(dev, frame, out, SsrState::record) }
}

/// A dry scan's completion: `arg` its callback word, `read` 1 when its frame ran and its readback slot was read,
/// `hit` the word read.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_alloy_ssr_landed(arg: i32, read: u8, hit: u32) {
    SSR.lock().landed(arg, read != 0, hit);
}

/// Drops the history and the dry ring's answers (the world edge, a camera cut).
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_alloy_ssr_revoke() {
    SSR.lock().revoke();
}

/// The byte size of the mirrored struct `which` names, for the shim's mirror check: 0 `SsrArm`, 1 `SsrFrame`,
/// 2 `SsrOut`; 0 for another.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_alloy_ssr_abi_size(which: u8) -> usize {
    match which {
        0 => size_of::<SsrArm>(),
        1 => size_of::<SsrFrame>(),
        2 => size_of::<SsrOut>(),
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bad_pointers_are_refused() {
        let (a, f) = (SsrArm::default(), SsrFrame::default());
        let mut o = SsrOut::default();
        let failed = cx_alloy::status::FAILED;
        let null = core::ptr::null();
        assert_eq!(unsafe { cxrs_alloy_ssr_arm(null, &a, &mut o) }, failed);
        assert_eq!(unsafe { cxrs_alloy_ssr_planar(null, 8, 8, 2, 1, &mut o) }, failed);
        assert_eq!(unsafe { cxrs_alloy_ssr_begin(null, &f, &mut o) }, failed);
        assert_eq!(unsafe { cxrs_alloy_ssr_record(null, &f, &mut o) }, failed);
        assert_eq!((cxrs_alloy_ssr_abi_size(0), cxrs_alloy_ssr_abi_size(1), cxrs_alloy_ssr_abi_size(2)), (28, 280, 52));
        assert_eq!(cxrs_alloy_ssr_abi_size(3), 0);
    }
}
