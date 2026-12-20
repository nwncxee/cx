//! Order-independent transparency's C ABI (`cx_alloy::oit`), for the shim's `AlloyRenderer.VkOit`: arming the
//! composite, recording it (fused compute or one graphics pass with the reactive mask beside), and the foliage's
//! light walk. The programs load through `cxrs_alloy_program_load_reflected` and `cxrs_alloy_program_load` (pass
//! `cx_alloy::PASS_OIT`).
//!
//! **Thread:** every export is the game thread's.

use cx_alloy::deferred::DEFERRED;
use cx_alloy::oit::{FoliageFrame, OIT, OitFrame, OitOut};
use cx_vk::Device;

use super::pass::{dev_in, out_ok};
use super::pass_fog::{FogBindSet, set_in};

/// Checks the graphics composite's pipelines for the frame the shim is about to draw transparency into: READY, the
/// slot to load in `out.need`, or FAILED (the composite refused; the shim draws the pair as before). Also returned.
///
/// # Safety
/// `dev` as [`dev_in`]; `out` writable and aligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_oit_arm(dev: *const Device, out: *mut OitOut) -> u8 {
    let Some(d) = (unsafe { dev_in(dev) }) else { return cx_alloy::status::FAILED };
    if !out_ok(out) {
        return cx_alloy::status::FAILED;
    }
    let mut o = OitOut::default();
    OIT.lock().arm(d, &mut o);
    unsafe { out.write(o) };
    o.status
}

/// Records the composite `*frame` names into the shared encoder; `out` carries the status (also returned), the
/// path taken and the display-space brackets the shim records around it. FAILED for a bad argument.
///
/// # Safety
/// `dev` as [`dev_in`]; `frame` readable, `out` writable, both aligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_oit_resolve(dev: *const Device, frame: *const OitFrame, out: *mut OitOut) -> u8 {
    let Some(d) = (unsafe { dev_in(dev) }) else { return cx_alloy::status::FAILED };
    if frame.is_null() || !frame.is_aligned() || !out_ok(out) {
        return cx_alloy::status::FAILED;
    }
    let f = unsafe { frame.read() };
    let mut o = OitOut::default();
    OIT.lock().resolve(d, &f, &mut o);
    unsafe { out.write(o) };
    o.status
}

/// Records the foliage's light walk: the deferred block for `*frame`'s view, then the stage's dispatch under `*set`.
/// FAILED for a bad argument or with no deferred block made.
///
/// # Safety
/// `dev` as [`dev_in`]; `frame` and `set` (as [`set_in`]) readable, `out` writable, all aligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_oit_foliage(dev: *const Device, frame: *const FoliageFrame, set: *const FogBindSet, out: *mut OitOut) -> u8 {
    let Some(d) = (unsafe { dev_in(dev) }) else { return cx_alloy::status::FAILED };
    let Some(s) = (unsafe { set_in(set) }) else { return cx_alloy::status::FAILED };
    if frame.is_null() || !frame.is_aligned() || !out_ok(out) {
        return cx_alloy::status::FAILED;
    }
    let f = unsafe { frame.read() };
    let mut o = OitOut::default();
    let deferred = DEFERRED.lock();
    OIT.lock().foliage(d, &deferred, &f, &s, &mut o);
    drop(deferred);
    unsafe { out.write(o) };
    o.status
}

/// The byte size of the mirrored struct `which` names, for the shim's mirror check: 0 `OitFrame`, 1
/// `FoliageFrame`, 2 `OitOut`; 0 for another.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_alloy_oit_abi_size(which: u8) -> usize {
    match which {
        0 => size_of::<OitFrame>(),
        1 => size_of::<FoliageFrame>(),
        2 => size_of::<OitOut>(),
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bad_pointers_are_refused() {
        let f = OitFrame::default();
        let g = FoliageFrame::default();
        let null = core::ptr::null();
        let set = FogBindSet { uniforms: null, storage: null, sampled: core::ptr::null(), storage_images: core::ptr::null(), nu: 0, ns: 0, nt: 0, ni: 0 };
        let mut o = OitOut::default();
        let failed = cx_alloy::status::FAILED;
        assert_eq!(unsafe { cxrs_alloy_oit_arm(core::ptr::null(), &mut o) }, failed);
        assert_eq!(unsafe { cxrs_alloy_oit_resolve(core::ptr::null(), &f, &mut o) }, failed);
        assert_eq!(unsafe { cxrs_alloy_oit_foliage(core::ptr::null(), &g, &set, &mut o) }, failed);
        assert_eq!(unsafe { cxrs_alloy_oit_foliage(core::ptr::null(), &g, core::ptr::null(), &mut o) }, failed);
        assert_eq!((cxrs_alloy_oit_abi_size(0), cxrs_alloy_oit_abi_size(1), cxrs_alloy_oit_abi_size(2)), (60, 248, 12));
        assert_eq!(cxrs_alloy_oit_abi_size(3), 0);
    }
}
