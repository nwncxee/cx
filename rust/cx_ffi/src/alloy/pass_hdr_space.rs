//! The HDR colour-space bracket's C ABI (`cx_alloy::hdr_space`), for the shim's `AlloyRenderer.VkHdrSpace*`: arming
//! it (the side its text compiles at) and recording one conversion. The program loads through
//! `cxrs_alloy_program_load` (pass `cx_alloy::PASS_HDR_SPACE`).
//!
//! **Thread:** every export is the game thread's.

use cx_alloy::hdr_space::{HDR_SPACE, HdrSpaceOut};
use cx_vk::Device;
use cx_vk::types::ImageId;

use super::pass::{dev_in, out_ok};

/// Is the bracket there this frame: READY; NEED_PROGRAMS with the side to compile its text at in `out.group`;
/// FAILED (refused for the session, or a bad argument). Also returned.
///
/// # Safety
/// `dev` as [`dev_in`]; `out` writable and aligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_hdr_space_arm(dev: *const Device, max_invocations: u32, out: *mut HdrSpaceOut) -> u8 {
    let Some(d) = (unsafe { dev_in(dev) }) else { return cx_alloy::status::FAILED };
    if !out_ok(out) {
        return cx_alloy::status::FAILED;
    }
    let mut o = HdrSpaceOut::default();
    HDR_SPACE.lock().arm(d, max_invocations, &mut o);
    unsafe { out.write(o) };
    o.status
}

/// Records image `hdr` (`w` x `h`) converted in place, to display space (`to_display` 1) or back: RECORDED with
/// the bytes pending in `out.bytes`, or FAILED. Also returned.
///
/// # Safety
/// As [`cxrs_alloy_hdr_space_arm`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_hdr_space_record(
    dev: *const Device,
    hdr: u32,
    w: i32,
    h: i32,
    to_display: u8,
    out: *mut HdrSpaceOut,
) -> u8 {
    let Some(d) = (unsafe { dev_in(dev) }) else { return cx_alloy::status::FAILED };
    if !out_ok(out) {
        return cx_alloy::status::FAILED;
    }
    let mut o = HdrSpaceOut::default();
    HDR_SPACE.lock().record(d, ImageId(hdr), w, h, to_display != 0, &mut o);
    unsafe { out.write(o) };
    o.status
}

/// The square group side the bracket and the OIT fused resolve are built at on a device running
/// `max_invocations` a group (`cx_core::alloy::pass::hdr_space::group_for`).
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_alloy_hdr_space_group(max_invocations: u32) -> i32 {
    cx_core::alloy::pass::hdr_space::group_for(max_invocations)
}

/// The byte size of `HdrSpaceOut`, for the shim's mirror check.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_alloy_hdr_space_abi_size() -> usize {
    size_of::<HdrSpaceOut>()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bad_pointers_are_refused() {
        let mut o = HdrSpaceOut::default();
        let failed = cx_alloy::status::FAILED;
        let null = core::ptr::null();
        assert_eq!(unsafe { cxrs_alloy_hdr_space_arm(null, 1024, &mut o) }, failed);
        assert_eq!(unsafe { cxrs_alloy_hdr_space_record(null, 7, 8, 8, 1, &mut o) }, failed);
        assert_eq!((cxrs_alloy_hdr_space_group(1024), cxrs_alloy_hdr_space_group(128)), (16, 8));
        assert_eq!(cxrs_alloy_hdr_space_abi_size(), 12);
    }
}
