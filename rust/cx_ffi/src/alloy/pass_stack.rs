//! The post stack's stages' C ABI (`cx_alloy::stack`), for the shim's `PostStack` and `SmaaStage`: one stage
//! draw recorded into the shared encoder. The stages load through `cxrs_alloy_program_load_reflected` (pass
//! `cx_alloy::PASS_STACK`).
//!
//! **Thread:** every export is the game thread's.

use cx_alloy::resolve::ResolveOut;
use cx_alloy::stack::{STACK, StageFrame};
use cx_vk::Device;

use super::pass::{dev_in, out_ok};

/// Records the stage draw `*frame` names into the shared encoder; answers what the shim does next in `*out` (a
/// `cx_alloy::status` code, also returned): splice `out.bytes` with `cxrs_alloy_take`, load the stage, or make room
/// and record again with `last_try`. `cx_alloy::status::FAILED` for a bad argument.
///
/// # Safety
/// `dev` as [`dev_in`]; `frame` readable, `out` writable, both aligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_stack_record(dev: *const Device, frame: *const StageFrame, out: *mut ResolveOut) -> u8 {
    let Some(d) = (unsafe { dev_in(dev) }) else { return cx_alloy::status::FAILED };
    if frame.is_null() || !frame.is_aligned() || !out_ok(out) {
        return cx_alloy::status::FAILED;
    }
    let f = unsafe { frame.read() };
    let mut o = ResolveOut::default();
    STACK.lock().record(d, &f, &mut o);
    unsafe { out.write(o) };
    o.status
}

/// 1 when the program in stage slot `slot` declares the loose member `name` (`len` UTF-8 bytes), else 0. Cold: once
/// per load.
///
/// # Safety
/// `dev` as [`dev_in`]; `name` readable for `len` bytes, or null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_stack_declares(dev: *const Device, slot: u8, name: *const u8, len: usize) -> u8 {
    let Some(d) = (unsafe { dev_in(dev) }) else { return 0 };
    if name.is_null() {
        return 0;
    }
    let Ok(n) = core::str::from_utf8(unsafe { core::slice::from_raw_parts(name, len) }) else { return 0 };
    u8::from(STACK.lock().declares(cx_alloy::device::PassDevice::key(d), slot, n))
}

/// The byte size of `StageFrame`, for the shim's mirror check.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_alloy_stack_abi_size() -> usize {
    size_of::<StageFrame>()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bad_pointers_are_refused() {
        let f = StageFrame::default();
        let mut o = ResolveOut::default();
        assert_eq!(unsafe { cxrs_alloy_stack_record(core::ptr::null(), &f, &mut o) }, cx_alloy::status::FAILED);
        assert_eq!(cxrs_alloy_stack_abi_size(), 272);
    }
}
