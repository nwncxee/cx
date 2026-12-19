//! The highlight's C ABI (`cx_alloy::highlight`), for the shim's highlight composite, glow resolve and trigger
//! highlight: arming the mask and its history, then each full-screen draw, recorded into the shared encoder. The
//! programs load through `cxrs_alloy_program_load_reflected` (pass `cx_alloy::PASS_HIGHLIGHT`).
//!
//! **Thread:** every export is the game thread's.

use cx_alloy::highlight::{HIGHLIGHT, HlFrame, HlOut};
use cx_vk::Device;

use super::pass::{dev_in, out_ok};

/// Runs the step `frame.op` names; answers what the shim does next in `*out` (a `cx_alloy::status` code, also
/// returned): splice `out.bytes` with `cxrs_alloy_take`, load the programs in `out.need`, or make room and run it
/// again with `last_try`. `stage` holds the trigger highlight's outlines (`stage_len` bytes; null when 0).
/// `cx_alloy::status::FAILED` for a bad argument.
///
/// # Safety
/// `dev` as [`dev_in`]; `frame` readable, `out` writable, both aligned; `stage` readable for `stage_len` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_highlight_record(
    dev: *const Device,
    frame: *const HlFrame,
    stage: *const u8,
    stage_len: usize,
    out: *mut HlOut,
) -> u8 {
    let Some(d) = (unsafe { dev_in(dev) }) else { return cx_alloy::status::FAILED };
    if frame.is_null() || !frame.is_aligned() || !out_ok(out) || (stage.is_null() && stage_len != 0) {
        return cx_alloy::status::FAILED;
    }
    let f = unsafe { frame.read() };
    let staged: &[u8] = if stage_len == 0 { &[] } else { unsafe { core::slice::from_raw_parts(stage, stage_len) } };
    let mut o = HlOut::default();
    HIGHLIGHT.lock().record(d, &f, staged, &mut o);
    unsafe { out.write(o) };
    o.status
}

/// The byte size of `HlFrame`, for the shim's mirror check.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_alloy_highlight_abi_size() -> usize {
    size_of::<HlFrame>()
}

/// The byte size of `HlOut`, for the shim's mirror check.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_alloy_highlight_out_size() -> usize {
    size_of::<HlOut>()
}

/// The share of last frame's resolved mask each frame keeps (`cx_core::alloy::pass::highlight::HISTORY_KEEP`), for the
/// shim's resolve golden.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_alloy_highlight_keep() -> f32 {
    cx_core::alloy::pass::highlight::HISTORY_KEEP
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bad_pointers_are_refused() {
        let f = HlFrame::default();
        let mut o = HlOut::default();
        let (null, none) = (core::ptr::null(), core::ptr::null());
        assert_eq!(unsafe { cxrs_alloy_highlight_record(null, &f, none, 0, &mut o) }, cx_alloy::status::FAILED);
        assert_eq!(unsafe { cxrs_alloy_highlight_record(null, &f, none, 0, core::ptr::null_mut()) }, cx_alloy::status::FAILED);
        assert_eq!(unsafe { cxrs_alloy_highlight_record(null, &f, none, 4, &mut o) }, cx_alloy::status::FAILED);
        assert_eq!((cxrs_alloy_highlight_abi_size(), cxrs_alloy_highlight_out_size()), (296, 16));
        assert_eq!(cxrs_alloy_highlight_keep(), 0.9);
    }
}
