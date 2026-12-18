//! The post chain's pure sizes (`cx_core::alloy::pass::post`), for the shim's `PostChain`: the render size a
//! display extent takes at the render scale, and the frame's projection jitter.
//!
//! **Thread:** any; nothing here holds state.

use cx_core::alloy::pass::post::{jitter, lod_bias, render_size};

/// `display` at the render `scale`, rounded half to even, never below one pixel.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_alloy_post_render_size(display: i32, scale: f32) -> i32 {
    render_size(display, scale)
}

/// The texture LOD bias at render `scale`: `log2(scale)` below 1, else 0.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_alloy_post_lod_bias(scale: f32) -> f32 {
    lod_bias(scale)
}

/// Frame `seq`'s projection jitter in NDC for a `w` x `h` render over `phases` frames, into `*jx` and `*jy`;
/// a null or misaligned pointer is left unwritten.
///
/// # Safety
/// `jx` and `jy` writable, or null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_post_jitter(seq: i32, w: i32, h: i32, phases: i32, jx: *mut f32, jy: *mut f32) {
    if jx.is_null() || jy.is_null() || !jx.is_aligned() || !jy.is_aligned() {
        return;
    }
    let (x, y) = jitter(seq, w, h, phases);
    unsafe {
        jx.write(x);
        jy.write(y);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_exports_answer_the_core() {
        assert_eq!(cxrs_alloy_post_render_size(2560, 0.67), 1715);
        assert_eq!(cxrs_alloy_post_render_size(1, 0.25), 1);
        assert_eq!(cxrs_alloy_post_lod_bias(0.5), lod_bias(0.5));
        let (mut x, mut y) = (0.0f32, 0.0f32);
        unsafe { cxrs_alloy_post_jitter(3, 1000, 500, 8, &mut x, &mut y) };
        assert_eq!((x, y), jitter(3, 1000, 500, 8));
        unsafe { cxrs_alloy_post_jitter(3, 1000, 500, 8, core::ptr::null_mut(), &mut y) };
    }
}
