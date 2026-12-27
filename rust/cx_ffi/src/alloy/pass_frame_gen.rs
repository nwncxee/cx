//! Frame generation's C ABI (`cx_alloy::frame_gen`), for the shim's `FrameGen`.
//!
//! **Thread:** every export is the game thread's.

use cx_alloy::frame_gen::{FRAME_GEN, FrameGenFrame};

/// The frame's half of frame generation, its bytes left pending for the shim's `CommandList.AppendRust`: the byte count,
/// or 0 when nothing was recorded.
///
/// # Safety
/// `f` null, or readable and aligned.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_frame_gen_record(f: *const FrameGenFrame) -> i32 {
    if f.is_null() || !f.is_aligned() {
        return 0;
    }
    let f = unsafe { *f };
    FRAME_GEN.lock().record(&f).and_then(|n| i32::try_from(n).ok()).unwrap_or(0)
}

/// World edge, a camera cut or context loss: the next frame starts the history over.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_alloy_frame_gen_revoke() {
    FRAME_GEN.lock().revoke();
}

/// The byte size of `FrameGenFrame`, for the shim's mirror check.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_alloy_frame_gen_abi_size() -> usize {
    size_of::<FrameGenFrame>()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bad_pointer_records_nothing() {
        assert_eq!(unsafe { cxrs_alloy_frame_gen_record(core::ptr::null()) }, 0);
        assert_eq!(cxrs_alloy_frame_gen_abi_size(), 48);
    }
}
