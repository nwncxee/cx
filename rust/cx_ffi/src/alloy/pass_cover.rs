//! The alpha-to-coverage layer's C ABI (`cx_alloy::cover`), for the shim's `AlloyRenderer.VkCover`: arming the
//! layer for a frame (the pair and both pipelines), warming its pipelines ahead, and recording the run's three
//! parts: the reads ahead of the pair's pass, the depth seed inside it, the resolve after it. The programs load
//! through `cxrs_alloy_program_load_reflected` (pass `cx_alloy::PASS_COVER`).
//!
//! **Thread:** every export is the game thread's.

use cx_alloy::cover::{COVER, CoverArm, CoverFrame, CoverOut, CoverState};
use cx_vk::Device;

use super::pass::{dev_in, out_ok};

/// One call of `which` on the layer with `*arm` or `*frame` read; FAILED (also in `out` when writable) for a bad
/// argument.
unsafe fn call<T: Copy>(
    dev: *const Device,
    input: *const T,
    out: *mut CoverOut,
    which: fn(&mut CoverState, &Device, &T, &mut CoverOut),
) -> u8 {
    let Some(d) = (unsafe { dev_in(dev) }) else { return cx_alloy::status::FAILED };
    if input.is_null() || !input.is_aligned() || !out_ok(out) {
        return cx_alloy::status::FAILED;
    }
    let f = unsafe { input.read() };
    let mut o = CoverOut::default();
    which(&mut COVER.lock(), d, &f, &mut o);
    unsafe { out.write(o) };
    o.status
}

/// Arms the layer for this frame: READY with the pair and the sample count, IDLE (no tail, the knob off, a capture),
/// the slots to load in `out.need`, NEED_ROOM for the pair, or FAILED (stood down; the tail draws cut). Also
/// returned.
///
/// # Safety
/// `dev` as [`dev_in`]; `arm` readable, `out` writable, both aligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_cover_arm(dev: *const Device, arm: *const CoverArm, out: *mut CoverOut) -> u8 {
    unsafe { call(dev, arm, out, CoverState::arm) }
}

/// Builds the layer's pipelines ahead of the first frame with a tail: READY, IDLE (nothing to warm), the slots to
/// load in `out.need`, or FAILED (the frame still tries once).
///
/// # Safety
/// As [`cxrs_alloy_cover_arm`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_cover_warm(dev: *const Device, arm: *const CoverArm, out: *mut CoverOut) -> u8 {
    unsafe { call(dev, arm, out, CoverState::warm) }
}

/// Records what goes ahead of the pair's pass into the shared encoder (the blocks, the scene depth's read).
///
/// # Safety
/// `dev` as [`dev_in`]; `frame` readable, `out` writable, both aligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_cover_reads(dev: *const Device, frame: *const CoverFrame, out: *mut CoverOut) -> u8 {
    unsafe { call(dev, frame, out, CoverState::reads) }
}

/// Records the depth seed the shim splices into the pair's pass ahead of the tail's batches.
///
/// # Safety
/// As [`cxrs_alloy_cover_reads`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_cover_seed(dev: *const Device, frame: *const CoverFrame, out: *mut CoverOut) -> u8 {
    unsafe { call(dev, frame, out, CoverState::seed) }
}

/// Records the resolve, a pass of its own over the scene colour, the reactive mask and the scene depth.
///
/// # Safety
/// As [`cxrs_alloy_cover_reads`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_cover_resolve(dev: *const Device, frame: *const CoverFrame, out: *mut CoverOut) -> u8 {
    unsafe { call(dev, frame, out, CoverState::resolve) }
}

/// The byte size of the mirrored struct `which` names, for the shim's mirror check: 0 `CoverArm`, 1 `CoverFrame`,
/// 2 `CoverOut`; 0 for another.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_alloy_cover_abi_size(which: u8) -> usize {
    match which {
        0 => size_of::<CoverArm>(),
        1 => size_of::<CoverFrame>(),
        2 => size_of::<CoverOut>(),
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bad_pointers_are_refused() {
        let (a, f) = (CoverArm::default(), CoverFrame::default());
        let mut o = CoverOut::default();
        let failed = cx_alloy::status::FAILED;
        let null = core::ptr::null();
        assert_eq!(unsafe { cxrs_alloy_cover_arm(null, &a, &mut o) }, failed);
        assert_eq!(unsafe { cxrs_alloy_cover_warm(null, &a, &mut o) }, failed);
        assert_eq!(unsafe { cxrs_alloy_cover_reads(null, &f, &mut o) }, failed);
        assert_eq!(unsafe { cxrs_alloy_cover_seed(null, &f, &mut o) }, failed);
        assert_eq!(unsafe { cxrs_alloy_cover_resolve(null, &f, &mut o) }, failed);
        assert_eq!((cxrs_alloy_cover_abi_size(0), cxrs_alloy_cover_abi_size(1), cxrs_alloy_cover_abi_size(2)), (20, 56, 24));
        assert_eq!(cxrs_alloy_cover_abi_size(3), 0);
    }
}
