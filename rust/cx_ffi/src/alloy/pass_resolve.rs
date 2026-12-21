//! The post chain's resolve's C ABI (`cx_alloy::resolve`), for the shim's `PostChainVk`: one frame's resolve
//! recorded into the shared encoder. Its stage loads through `cxrs_alloy_program_load_reflected` (pass
//! `cx_alloy::PASS_RESOLVE`).
//!
//! **Thread:** every export is the game thread's.

use cx_alloy::resolve::{RESOLVE, ResolveFrame, ResolveOut, ResolvePush};
use cx_vk::Device;

use super::pass::{dev_in, out_ok};

/// Records the resolve of `*frame` into the shared encoder; answers what the shim does next in `*out` (a
/// `cx_alloy::status` code, also returned): splice `out.bytes` with `cxrs_alloy_take`, load the stage, or make room and
/// record again with `last_try`. `cx_alloy::status::FAILED` for a bad argument.
///
/// # Safety
/// `dev` as [`dev_in`]; `frame` readable, `out` writable, both aligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_resolve_record(dev: *const Device, frame: *const ResolveFrame, out: *mut ResolveOut) -> u8 {
    let Some(d) = (unsafe { dev_in(dev) }) else { return cx_alloy::status::FAILED };
    if frame.is_null() || !frame.is_aligned() || !out_ok(out) {
        return cx_alloy::status::FAILED;
    }
    let f = unsafe { frame.read() };
    let mut o = ResolveOut::default();
    RESOLVE.lock().record(d, &f, &mut o);
    unsafe { out.write(o) };
    o.status
}

/// The byte size of a shared struct, for the shim's mirror check: 0 `ResolveFrame`, 1 `ResolveOut`, 2
/// `ResolvePush`, 3 `cx_alloy::post::PostImages`; 0 for another.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_alloy_resolve_abi_size(which: u8) -> usize {
    match which {
        0 => size_of::<ResolveFrame>(),
        1 => size_of::<ResolveOut>(),
        2 => size_of::<ResolvePush>(),
        3 => size_of::<cx_alloy::post::PostImages>(),
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bad_pointers_are_refused() {
        let f = ResolveFrame::default();
        let mut o = ResolveOut::default();
        assert_eq!(unsafe { cxrs_alloy_resolve_record(core::ptr::null(), &f, &mut o) }, cx_alloy::status::FAILED);
        assert_eq!([0u8, 1, 2, 3, 4].map(|w| cxrs_alloy_resolve_abi_size(w)), [448, 12, 60, 96, 0]);
    }
}
