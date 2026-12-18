//! The velocity pass's C ABI (`cx_alloy::motion`), for the shim's `MotionVectors`: record a frame's camera
//! velocity (the answer carries the target and the grass's previous clock, which the shim keeps for the frame),
//! roll and revoke the camera history, the stand-down, and the period stats.
//!
//! **Thread:** every export is the game thread's.

use cx_alloy::motion::{self, MOTION, MotionFrame, MotionOut};
use cx_vk::Device;
use cx_vk::error::TextOut;

use super::pass::{bytes_out, dev_in, out_ok};

/// Records the camera velocity into the shared encoder and answers what the shim does next in `*out` (a
/// `cx_alloy::status` code, also returned): splice `out.bytes` with `cxrs_alloy_take` and draw the sweeps over
/// `out.vel` through `out.prev`, load the program, or make room and record again with `last_try`.
/// `cx_alloy::status::FAILED` for a bad argument.
///
/// # Safety
/// `dev` as [`dev_in`]; `frame` readable, `out` writable, both aligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_motion_record(dev: *const Device, frame: *const MotionFrame, out: *mut MotionOut) -> u8 {
    let Some(d) = (unsafe { dev_in(dev) }) else { return cx_alloy::status::FAILED };
    if frame.is_null() || !frame.is_aligned() || !out_ok(out) {
        return cx_alloy::status::FAILED;
    }
    let f = unsafe { frame.read() };
    let mut o = MotionOut::default();
    MOTION.lock().record(d, &f, &mut o);
    unsafe { out.write(o) };
    o.status
}

/// Adopts this frame's camera as the next frame's history, once per frame, in area `epoch`.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_alloy_motion_roll(epoch: u64) {
    MOTION.lock().roll(epoch);
}

/// A world edge or a camera cut: the next frame paints zero motion.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_alloy_motion_revoke() {
    MOTION.lock().revoke();
}

/// 1 when the velocity pass did not build (TAA and FSR sit out until a shader reload).
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_alloy_motion_failed() -> u8 {
    u8::from(MOTION.lock().failed())
}

/// The `[alloy]` period term over `frames` into `buf` (UTF-8, truncated at `cap`); returns the full length.
/// `motion idle` when the pass did not run all period. Starts the counts over.
///
/// # Safety
/// `buf` valid for writes of `cap` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_motion_stats(frames: i32, buf: *mut u8, cap: usize) -> usize {
    let Some(b) = (unsafe { bytes_out(buf, cap) }) else { return 0 };
    let mut t = TextOut::new(b);
    MOTION.lock().stats(frames, &mut t);
    t.total()
}

/// The byte size of a shared struct, for the shim's mirror check: 0 `MotionFrame`, 1 `MotionOut`, 2 the
/// GLSL-side `CxMotionCam` block; 0 for another.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_alloy_motion_abi_size(which: u8) -> usize {
    match which {
        0 => size_of::<MotionFrame>(),
        1 => size_of::<MotionOut>(),
        2 => motion::BLOCK_BYTES,
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bad_pointers_are_refused() {
        let f = MotionFrame::default();
        let mut o = MotionOut::default();
        assert_eq!(unsafe { cxrs_alloy_motion_record(core::ptr::null(), &f, &mut o) }, cx_alloy::status::FAILED);
        assert_eq!(unsafe { cxrs_alloy_motion_stats(1, core::ptr::null_mut(), 4) }, 0);
        assert_eq!(cxrs_alloy_motion_abi_size(0), 168);
        assert_eq!(cxrs_alloy_motion_abi_size(1), 84);
        assert_eq!(cxrs_alloy_motion_abi_size(2), 80);
        assert_eq!(cxrs_alloy_motion_abi_size(3), 0);
    }
}
