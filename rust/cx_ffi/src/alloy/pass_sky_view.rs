//! The sky-visibility bake's C ABI (`cx_alloy::sky_view`), for the shim's `AlloyRenderer.VkSkyView`: record a bake,
//! read the map, revoke it, and follow its move-backs. The program loads through `cxrs_prog_load` (pass
//! `cx_alloy::PASS_SKY_VIEW`).
//!
//! **Thread:** every export is the game thread's.

use cx_alloy::sky_view::{MapTrack, SKY_VIEW, SkyFrame, SkyOut};
use cx_vk::Device;
use cx_vk::types::ImageId;

use super::pass::{dev_in, out_ok};

/// Records the bake off `frame.depth` into the shared encoder and answers what the shim does next in `*out` (a
/// `cx_alloy::status` code, also returned). `cx_alloy::status::FAILED` for a bad argument.
///
/// # Safety
/// `dev` as [`dev_in`]; `frame` readable, `out` writable, both aligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_sky_view_record(dev: *const Device, frame: *const SkyFrame, out: *mut SkyOut) -> u8 {
    let Some(d) = (unsafe { dev_in(dev) }) else { return cx_alloy::status::FAILED };
    if frame.is_null() || !frame.is_aligned() || !out_ok(out) {
        return cx_alloy::status::FAILED;
    }
    let f = unsafe { frame.read() };
    let mut o = SkyOut::default();
    SKY_VIEW.lock().record(d, &f, &mut o);
    unsafe { out.write(o) };
    o.status
}

/// The baked map's id, or 0 until a bake landed for the area being drawn.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_alloy_sky_view_map() -> u32 {
    SKY_VIEW.lock().map().0
}

/// The map describes an area that has gone.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_alloy_sky_view_revoke() {
    SKY_VIEW.lock().revoke();
}

/// The map's move-back follow on `dev`: 1 when it lost its contents (the shim owes the overhead view again).
///
/// # Safety
/// `dev` as [`dev_in`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_sky_view_follow(dev: *const Device) -> u8 {
    let Some(d) = (unsafe { dev_in(dev) }) else { return 0 };
    u8::from(SKY_VIEW.lock().follow(d))
}

/// One follow of `map` on caller-held state (`*seen`, `*valid`): the move-back golden drives the pass's own
/// check with it. 1 when the map lost its contents.
///
/// # Safety
/// `dev` as [`dev_in`]; `seen` and `valid` writable and aligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_sky_view_track_follow(dev: *const Device, map: u32, seen: *mut i32, valid: *mut u8) -> u8 {
    let Some(d) = (unsafe { dev_in(dev) }) else { return 0 };
    if !out_ok(seen) || !out_ok(valid) {
        return 0;
    }
    let mut t = MapTrack { seen: unsafe { seen.read() }, valid: unsafe { valid.read() } != 0 };
    let lost = t.follow(d, ImageId(map));
    unsafe {
        seen.write(t.seen);
        valid.write(u8::from(t.valid));
    }
    u8::from(lost)
}

/// The byte size of a shared struct, for the shim's mirror check: 0 `SkyFrame`, 1 `SkyOut`; 0 for another.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_alloy_sky_view_abi_size(which: u8) -> usize {
    match which {
        0 => size_of::<SkyFrame>(),
        1 => size_of::<SkyOut>(),
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bad_pointers_are_refused() {
        let f = SkyFrame::default();
        let mut o = SkyOut::default();
        assert_eq!(unsafe { cxrs_alloy_sky_view_record(core::ptr::null(), &f, &mut o) }, cx_alloy::status::FAILED);
        assert_eq!(unsafe { cxrs_alloy_sky_view_follow(core::ptr::null()) }, 0);
    }

    #[test]
    fn the_mirrors_have_their_sizes() {
        assert_eq!(cxrs_alloy_sky_view_abi_size(0), 28);
        assert_eq!(cxrs_alloy_sky_view_abi_size(1), 12);
        assert_eq!(cxrs_alloy_sky_view_abi_size(2), 0);
    }
}
