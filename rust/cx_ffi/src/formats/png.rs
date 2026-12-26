//! A PNG's pixels (`cx_core::formats::png`): bridge for `managed/Framework/RustHost.Png.cs`.

use cx_core::formats::png;

use crate::bytes_from_raw;

/// The size the picture is read at to be drawn `want` pixels long. False when it is no PNG this reads.
///
/// # Safety
/// `file` must be valid for `len` bytes, `w` and `h` writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_png_size(file: *const u8, len: usize, want: u32, w: *mut u32, h: *mut u32) -> u8 {
    let Some((pw, ph)) = png::size_for(unsafe { bytes_from_raw(file, len) }, want as usize) else {
        return 0;
    };
    unsafe {
        w.write(pw as u32);
        h.write(ph as u32);
    }
    1
}

/// The picture's pixels, bottom row first, into `out`. False, and nothing written, unless it is a whole PNG of `count` pixels.
///
/// # Safety
/// `file` must be valid for `len` bytes and `out` for `count` pixels.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_png_read(file: *const u8, len: usize, want: u32, out: *mut u32, count: usize) -> u8 {
    match png::decode_for(unsafe { bytes_from_raw(file, len) }, want as usize) {
        Some(px) if px.len() == count => {
            unsafe { core::ptr::copy_nonoverlapping(px.as_ptr(), out, count) };
            1
        }
        _ => 0,
    }
}
