//! The post chain's own programs' C ABI (`cx_alloy::post_aux`), for the shim's `PostStack`: one draw of TAA's
//! accumulator, the FSR or DoF sky coverage, or the bare-sky fog, recorded into the shared encoder. The programs load
//! through `cxrs_prog_load` (pass `cx_alloy::PASS_POST_AUX`).
//!
//! **Thread:** every export is the game thread's.

use cx_alloy::post_aux::{AuxFrame, POST_AUX};
use cx_alloy::resolve::ResolveOut;
use cx_vk::Device;

use super::pass::{dev_in, out_ok};

/// Records the draw `*frame` names into the shared encoder; answers what the shim does next in `*out` (a
/// `cx_alloy::status` code, also returned): splice `out.bytes` with `cxrs_alloy_take`, load the program in
/// `out.need`, or make room and record again with `last_try`. `cx_alloy::status::FAILED` for a bad argument.
///
/// # Safety
/// `dev` as [`dev_in`]; `frame` readable, `out` writable, both aligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_post_aux_record(dev: *const Device, frame: *const AuxFrame, out: *mut ResolveOut) -> u8 {
    let Some(d) = (unsafe { dev_in(dev) }) else { return cx_alloy::status::FAILED };
    if frame.is_null() || !frame.is_aligned() || !out_ok(out) {
        return cx_alloy::status::FAILED;
    }
    let f = unsafe { frame.read() };
    let mut o = ResolveOut::default();
    POST_AUX.lock().record(d, &f, &mut o);
    unsafe { out.write(o) };
    o.status
}

/// Whether the program in `slot` can draw into one `fmt` target now (`cx_alloy::post_aux::AuxState::ready`): 0, 1 when
/// its refusal stands, 2 when the device builds its pipeline again.
///
/// # Safety
/// `dev` as [`dev_in`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_post_aux_ready(dev: *const Device, slot: u8, fmt: u8) -> u8 {
    let Some(d) = (unsafe { dev_in(dev) }) else { return cx_alloy::reflect::SKIP_STANDS };
    POST_AUX.lock().ready(d, slot, fmt)
}

/// The byte size of `AuxFrame`, for the shim's mirror check.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_alloy_post_aux_abi_size() -> usize {
    size_of::<AuxFrame>()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bad_pointers_are_refused() {
        let f = AuxFrame::default();
        let mut o = ResolveOut::default();
        assert_eq!(unsafe { cxrs_alloy_post_aux_record(core::ptr::null(), &f, &mut o) }, cx_alloy::status::FAILED);
        assert_eq!(unsafe { cxrs_alloy_post_aux_record(core::ptr::null(), &f, core::ptr::null_mut()) }, cx_alloy::status::FAILED);
        assert_eq!(unsafe { cxrs_alloy_post_aux_ready(core::ptr::null(), 0, 1) }, cx_alloy::reflect::SKIP_STANDS);
        assert_eq!(cxrs_alloy_post_aux_abi_size(), 272);
    }
}
