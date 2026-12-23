//! FFI exports for the game's classic bitmap fonts (`cx_core::ui::bitmap_font`): packing one from its `.txi` and
//! atlas, and drawing a face from the packed bytes.

use alloc::boxed::Box;
use alloc::vec::Vec;

use cx_core::ui::bitmap_font::{
    self, BitmapGlyph, BitmapMetrics, HIGH_SLOTS, Refusal, build, family, is_packed,
};

use crate::{bytes_from_raw, bytes_from_raw_mut};

unsafe fn write_out<T>(out: *mut T, val: T) -> bool {
    if out.is_null() || !out.is_aligned() {
        return false;
    }
    unsafe { *out = val };
    true
}

/// Pack a font; the answer is a handle to its bytes, whose length goes to `out_len`, or null with the
/// refusal's code in `out_refusal`. Release it with [`cxrs_bitmap_font_free`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_bitmap_font_build(
    txi: *const u8,
    txi_len: usize,
    atlas: *const u8,
    atlas_len: usize,
    is_dds: u8,
    high: *const u16,
    out_len: *mut usize,
    out_refusal: *mut u8,
) -> *mut Vec<u8> {
    if high.is_null() || !high.is_aligned() {
        return core::ptr::null_mut();
    }
    let high = unsafe { &*high.cast::<[u16; HIGH_SLOTS]>() };
    let (txi, atlas) = unsafe {
        (
            bytes_from_raw(txi, txi_len),
            bytes_from_raw(atlas, atlas_len),
        )
    };
    match build(txi, atlas, is_dds != 0, high) {
        Ok(font) => {
            if !unsafe { write_out(out_len, font.len()) } {
                return core::ptr::null_mut();
            }
            Box::into_raw(Box::new(font))
        }
        Err(why) => {
            unsafe { write_out(out_refusal, why as u8) };
            core::ptr::null_mut()
        }
    }
}

/// The packed bytes behind a [`cxrs_bitmap_font_build`] handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_bitmap_font_bytes(font: *const Vec<u8>) -> *const u8 {
    unsafe { font.as_ref() }.map_or(core::ptr::null(), |f| f.as_ptr())
}

/// Release a [`cxrs_bitmap_font_build`] handle; null is a no-op.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_bitmap_font_free(font: *mut Vec<u8>) {
    if !font.is_null() {
        drop(unsafe { Box::from_raw(font) });
    }
}

/// CX's own fixed words for a refusal code.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_bitmap_font_refusal_text(code: u8, out_len: *mut usize) -> *const u8 {
    let text = Refusal::text(code);
    unsafe { write_out(out_len, text.len()) };
    text.as_ptr()
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_bitmap_font_is(font: *const u8, len: usize) -> u8 {
    u8::from(is_packed(unsafe { bytes_from_raw(font, len) }))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_bitmap_font_metrics(
    font: *const u8,
    len: usize,
    px: f32,
    out: *mut BitmapMetrics,
) -> u8 {
    match bitmap_font::metrics(unsafe { bytes_from_raw(font, len) }, px) {
        Some(m) => u8::from(unsafe { write_out(out, m) }),
        None => 0,
    }
}

/// One glyph's box, and both its layers when `ink` and `under` hold `cap` >= `w * h` bytes each; 0 when the font
/// has no glyph for `code`. The two buffers must not overlap.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_bitmap_font_glyph(
    font: *const u8,
    len: usize,
    px: f32,
    code: u32,
    ink: *mut u8,
    under: *mut u8,
    cap: usize,
    out: *mut BitmapGlyph,
) -> u8 {
    let font = unsafe { bytes_from_raw(font, len) };
    let (ink, under) = unsafe { (bytes_from_raw_mut(ink, cap), bytes_from_raw_mut(under, cap)) };
    match bitmap_font::glyph(font, px, code, ink, under) {
        Some(g) => u8::from(unsafe { write_out(out, g) }),
        None => 0,
    }
}

/// The name a resref is listed under: `resref` itself, or one of CX's own static names.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_bitmap_font_family(
    resref: *const u8,
    len: usize,
    out_len: *mut usize,
) -> *const u8 {
    let Ok(resref) = core::str::from_utf8(unsafe { bytes_from_raw(resref, len) }) else {
        return core::ptr::null();
    };
    let name = family(resref);
    if !unsafe { write_out(out_len, name.len()) } {
        return core::ptr::null();
    }
    name.as_ptr()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_bitmap_font_source(txi: u8, atlas: u8) -> u8 {
    bitmap_font::source(txi, atlas)
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::ptr;

    #[test]
    fn null_and_short_input_is_refused() {
        let (mut n, mut why) = (0usize, 0u8);
        let high = [0u16; HIGH_SLOTS];
        unsafe {
            let f = cxrs_bitmap_font_build(
                ptr::null(),
                0,
                ptr::null(),
                0,
                0,
                high.as_ptr(),
                &mut n,
                &mut why,
            );
            assert!(f.is_null());
            assert_eq!(why, Refusal::NoGlyphTable as u8);
            let f = cxrs_bitmap_font_build(
                ptr::null(),
                0,
                ptr::null(),
                0,
                0,
                ptr::null(),
                &mut n,
                &mut why,
            );
            assert!(f.is_null());
            assert!(cxrs_bitmap_font_bytes(ptr::null()).is_null());
            cxrs_bitmap_font_free(ptr::null_mut());
            assert_eq!(cxrs_bitmap_font_is(ptr::null(), 0), 0);
            assert_eq!(
                cxrs_bitmap_font_metrics(ptr::null(), 0, 18.0, ptr::null_mut()),
                0
            );
            let mut g = BitmapGlyph::default();
            assert_eq!(
                cxrs_bitmap_font_glyph(
                    ptr::null(),
                    0,
                    18.0,
                    65,
                    ptr::null_mut(),
                    ptr::null_mut(),
                    0,
                    &mut g
                ),
                0
            );
            assert!(cxrs_bitmap_font_family(ptr::null(), 0, ptr::null_mut()).is_null());
        }
    }
}
