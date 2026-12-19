//! The water snapshot's C ABI (`cx_alloy::water`), for the shim's water stages: record a snapshot of the scene
//! colour and depth (the class's own, gated; or a drip, waterfall or underwater frame's), and the samplers alone.
//!
//! **Thread:** every export is the game thread's.

use cx_alloy::water::{WATER, WaterFrame, WaterOut};
use cx_vk::Device;

use super::pass::{dev_in, out_ok};

/// Records the snapshot `*frame` asks for into the shared encoder and answers in `*out` (a `cx_alloy::status`
/// code, also returned): splice `out.bytes` with `cxrs_alloy_take`, sit the class out, or make room and record
/// again with `last_try`. `cx_alloy::status::FAILED` for a bad argument.
///
/// # Safety
/// `dev` as [`dev_in`]; `frame` readable, `out` writable, both aligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_water_record(dev: *const Device, frame: *const WaterFrame, out: *mut WaterOut) -> u8 {
    let Some(d) = (unsafe { dev_in(dev) }) else { return cx_alloy::status::FAILED };
    if frame.is_null() || !frame.is_aligned() || !out_ok(out) {
        return cx_alloy::status::FAILED;
    }
    let f = unsafe { frame.read() };
    let mut o = WaterOut::default();
    WATER.lock().record(d, &f, &mut o);
    unsafe { out.write(o) };
    o.status
}

/// The two samplers alone into `*out` (`cx_alloy::status::READY`, or `FAILED` while one is refused or for a bad
/// argument).
///
/// # Safety
/// `dev` as [`dev_in`]; `out` writable and aligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_water_samplers(dev: *const Device, out: *mut WaterOut) -> u8 {
    let Some(d) = (unsafe { dev_in(dev) }) else { return cx_alloy::status::FAILED };
    if !out_ok(out) {
        return cx_alloy::status::FAILED;
    }
    let mut o = WaterOut::default();
    WATER.lock().samplers(d, &mut o);
    unsafe { out.write(o) };
    o.status
}

/// The byte size of a shared struct, for the shim's mirror check: 0 `WaterFrame`, 1 `WaterOut`; 0 for another.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_alloy_water_abi_size(which: u8) -> usize {
    match which {
        0 => size_of::<WaterFrame>(),
        1 => size_of::<WaterOut>(),
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bad_pointers_are_refused() {
        let f = WaterFrame::default();
        let mut o = WaterOut::default();
        assert_eq!(unsafe { cxrs_alloy_water_record(core::ptr::null(), &f, &mut o) }, cx_alloy::status::FAILED);
        assert_eq!(unsafe { cxrs_alloy_water_samplers(core::ptr::null(), &mut o) }, cx_alloy::status::FAILED);
        assert_eq!(cxrs_alloy_water_abi_size(0), 24);
        assert_eq!(cxrs_alloy_water_abi_size(1), 24);
        assert_eq!(cxrs_alloy_water_abi_size(2), 0);
    }
}
