//! The bloom chain's C ABI (`cx_alloy::bloom`), for the shim's `PostChainVk`: the frame's levels, and the chain
//! recorded into them, as compute where the shim asks for it and as the fragment stages' draws otherwise.
//!
//! **Thread:** every export is the game thread's.

use cx_alloy::bloom::{BLOOM, BloomFrame, BloomOut};
use cx_vk::Device;

use super::pass::{dev_in, out_ok};

/// Makes the frame's levels and, with `frame.compute`, records the chain into the shared encoder; answers what the
/// shim does next in `*out` (a `cx_alloy::status` code, also returned): splice `out.bytes` with `cxrs_alloy_take`
/// (the chain as compute when `out.computed`, else as the fragment stages' draws); load the programs `out.need`
/// names (the compute one built with `out.group`); or make room and record again with `last_try`. `cx_alloy::status::FAILED` for a bad argument.
///
/// # Safety
/// `dev` as [`dev_in`]; `frame` readable, `out` writable, both aligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_bloom_record(dev: *const Device, frame: *const BloomFrame, out: *mut BloomOut) -> u8 {
    let Some(d) = (unsafe { dev_in(dev) }) else { return cx_alloy::status::FAILED };
    if frame.is_null() || !frame.is_aligned() || !out_ok(out) {
        return cx_alloy::status::FAILED;
    }
    let f = unsafe { frame.read() };
    let mut o = BloomOut::default();
    BLOOM.lock().record(d, &f, &mut o);
    unsafe { out.write(o) };
    o.status
}

/// The byte size of a shared struct, for the shim's mirror check: 0 `BloomFrame`, 1 `BloomOut`; 0 for another.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_alloy_bloom_abi_size(which: u8) -> usize {
    match which {
        0 => size_of::<BloomFrame>(),
        1 => size_of::<BloomOut>(),
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bad_pointers_are_refused() {
        let f = BloomFrame::default();
        let mut o = BloomOut::default();
        assert_eq!(unsafe { cxrs_alloy_bloom_record(core::ptr::null(), &f, &mut o) }, cx_alloy::status::FAILED);
        assert_eq!(cxrs_alloy_bloom_abi_size(0), 56);
        assert_eq!(cxrs_alloy_bloom_abi_size(1), 96);
        assert_eq!(cxrs_alloy_bloom_abi_size(2), 0);
    }
}
