use alloc::boxed::Box;
use alloc::vec::Vec;
use cx_core::formats::var_font::{
    decode_composite_glyph, decode_gvar_deltas, decode_gvar_points, decode_simple_glyph,
    sfnt_count, sfnt_font_offset, sfnt_header_params, sfnt_table_checksum, sfnt_table_dir,
    sfnt_glyph_points, sfnt_refusal_glyph, sfnt_local_stb_refusal, sfnt_refusal_text, sfnt_validate_untrusted_font, CompositePart, SfntHeaderParams, SfntTableRec, SimpleGlyphOut,
};

use crate::bytes_from_raw;

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_sfnt_count(b: *const u8, len: usize) -> i32 {
    let slice = unsafe { bytes_from_raw(b, len) };
    sfnt_count(slice)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_sfnt_validate_for_stb(b: *const u8, len: usize, index: i32) -> u8 {
    let slice = unsafe { bytes_from_raw(b, len) };
    u8::from(sfnt_local_stb_refusal(slice, index) == 0)
}

/// 0 when `cxrs_sfnt_validate_for_stb` would pass the font, else the code of the step that refuses it. Both are the
/// UI atlas bake's check of a font on the player's own machine (`sfnt_local_stb_refusal`).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_sfnt_stb_refusal(b: *const u8, len: usize, index: i32) -> u32 {
    let slice = unsafe { bytes_from_raw(b, len) };
    sfnt_local_stb_refusal(slice, index)
}

/// The words for a `cxrs_sfnt_stb_refusal` code: static UTF-8, `len` bytes, not NUL-terminated.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_sfnt_refusal_text(code: u32, len: *mut usize) -> *const u8 {
    let text = sfnt_refusal_text(code);
    if !len.is_null() {
        unsafe { *len = text.len() };
    }
    text.as_ptr()
}

/// The glyph a `cxrs_sfnt_stb_refusal` code is about, or -1.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_sfnt_refusal_glyph(code: u32) -> i32 {
    sfnt_refusal_glyph(code)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_sfnt_validate_untrusted_for_stb(b: *const u8, len: usize) -> u8 {
    let slice = unsafe { bytes_from_raw(b, len) };
    u8::from(sfnt_validate_untrusted_font(slice))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_sfnt_glyph_points(b: *const u8, len: usize, index: i32, glyph: u32) -> u32 {
    let slice = unsafe { bytes_from_raw(b, len) };
    sfnt_glyph_points(slice, index, glyph)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_sfnt_font_offset(b: *const u8, len: usize, index: i32) -> i64 {
    let slice = unsafe { bytes_from_raw(b, len) };
    match sfnt_font_offset(slice, index) {
        Some(v) => v as i64,
        None => -1,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_sfnt_tables_new(
    b: *const u8,
    len: usize,
    index: i32,
    out_len: *mut usize,
) -> *mut Vec<SfntTableRec> {
    let slice = unsafe { bytes_from_raw(b, len) };
    if slice.len() > i32::MAX as usize {
        if !out_len.is_null() {
            unsafe { *out_len = 0; }
        }
        return core::ptr::null_mut();
    }
    match sfnt_table_dir(slice, index) {
        Some(v) => {
            if !out_len.is_null() {
                unsafe { *out_len = v.len(); }
            }
            Box::into_raw(Box::new(v))
        }
        None => {
            if !out_len.is_null() {
                unsafe { *out_len = 0; }
            }
            core::ptr::null_mut()
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_sfnt_tables_ptr(v: *const Vec<SfntTableRec>) -> *const SfntTableRec {
    if v.is_null() { core::ptr::null() } else { unsafe { (*v).as_ptr() } }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_sfnt_tables_free(v: *mut Vec<SfntTableRec>) {
    if !v.is_null() {
        unsafe { drop(Box::from_raw(v)); }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_gvar_points_new(
    b: *const u8,
    len: usize,
    start_p: usize,
    out_next_p: *mut usize,
    out_is_all: *mut u8,
    out_len: *mut usize,
) -> *mut Vec<i32> {
    let slice = unsafe { bytes_from_raw(b, len) };
    match decode_gvar_points(slice, start_p) {
        Some((is_all, next_p, pts)) => {
            if !out_next_p.is_null() { unsafe { *out_next_p = next_p; } }
            if !out_is_all.is_null() { unsafe { *out_is_all = u8::from(is_all); } }
            if !out_len.is_null() { unsafe { *out_len = pts.len(); } }
            Box::into_raw(Box::new(pts))
        }
        None => {
            if !out_len.is_null() { unsafe { *out_len = 0; } }
            core::ptr::null_mut()
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_gvar_deltas_new(
    b: *const u8,
    len: usize,
    start_p: usize,
    n: usize,
    out_next_p: *mut usize,
) -> *mut Vec<i32> {
    let slice = unsafe { bytes_from_raw(b, len) };
    match decode_gvar_deltas(slice, start_p, n) {
        Some((next_p, deltas)) => {
            if !out_next_p.is_null() { unsafe { *out_next_p = next_p; } }
            Box::into_raw(Box::new(deltas))
        }
        None => core::ptr::null_mut(),
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_i32_vec_ptr(v: *const Vec<i32>) -> *const i32 {
    if v.is_null() { core::ptr::null() } else { unsafe { (*v).as_ptr() } }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_i32_vec_free(v: *mut Vec<i32>) {
    if !v.is_null() {
        unsafe { drop(Box::from_raw(v)); }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_glyf_simple_new(
    b: *const u8,
    len: usize,
    at: usize,
    contours: i32,
    out_pts: *mut usize,
) -> *mut SimpleGlyphOut {
    let slice = unsafe { bytes_from_raw(b, len) };
    match decode_simple_glyph(slice, at, contours) {
        Some(g) => {
            if !out_pts.is_null() { unsafe { *out_pts = g.xs.len(); } }
            Box::into_raw(Box::new(g))
        }
        None => {
            if !out_pts.is_null() { unsafe { *out_pts = 0; } }
            core::ptr::null_mut()
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_glyf_simple_ends(g: *const SimpleGlyphOut) -> *const i32 {
    if g.is_null() { core::ptr::null() } else { unsafe { (*g).ends.as_ptr() } }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_glyf_simple_xs(g: *const SimpleGlyphOut) -> *const i32 {
    if g.is_null() { core::ptr::null() } else { unsafe { (*g).xs.as_ptr() } }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_glyf_simple_ys(g: *const SimpleGlyphOut) -> *const i32 {
    if g.is_null() { core::ptr::null() } else { unsafe { (*g).ys.as_ptr() } }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_glyf_simple_on(g: *const SimpleGlyphOut) -> *const u8 {
    if g.is_null() { core::ptr::null() } else { unsafe { (*g).on_curve.as_ptr() } }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_glyf_simple_free(g: *mut SimpleGlyphOut) {
    if !g.is_null() {
        unsafe { drop(Box::from_raw(g)); }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_glyf_composite_new(
    b: *const u8,
    len: usize,
    start_p: usize,
    out_len: *mut usize,
) -> *mut Vec<CompositePart> {
    let slice = unsafe { bytes_from_raw(b, len) };
    if slice.len() > i32::MAX as usize {
        if !out_len.is_null() { unsafe { *out_len = 0; } }
        return core::ptr::null_mut();
    }
    match decode_composite_glyph(slice, start_p) {
        Some(v) => {
            if !out_len.is_null() { unsafe { *out_len = v.len(); } }
            Box::into_raw(Box::new(v))
        }
        None => {
            if !out_len.is_null() { unsafe { *out_len = 0; } }
            core::ptr::null_mut()
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_glyf_composite_ptr(v: *const Vec<CompositePart>) -> *const CompositePart {
    if v.is_null() { core::ptr::null() } else { unsafe { (*v).as_ptr() } }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_glyf_composite_free(v: *mut Vec<CompositePart>) {
    if !v.is_null() {
        unsafe { drop(Box::from_raw(v)); }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_sfnt_checksum(table: *const u8, len: usize) -> u32 {
    let slice = unsafe { bytes_from_raw(table, len) };
    sfnt_table_checksum(slice)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_sfnt_header_params(num_tables: u16, out: *mut SfntHeaderParams) -> u8 {
    if num_tables == 0 || num_tables > 4095 {
        return 0;
    }
    let p = sfnt_header_params(num_tables);
    if !out.is_null() {
        unsafe { *out = p; }
    }
    1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ffi_var_font_null_safe() {
        unsafe {
            assert_eq!(cxrs_sfnt_count(core::ptr::null(), 0), 0);
            assert_eq!(cxrs_sfnt_font_offset(core::ptr::null(), 0, 0), -1);
            let mut n = 0usize;
            assert!(cxrs_sfnt_tables_new(core::ptr::null(), 0, 0, &mut n).is_null());
            assert_eq!(cxrs_sfnt_checksum(core::ptr::null(), 0), 0);
            let mut hp = SfntHeaderParams::default();
            assert_eq!(cxrs_sfnt_header_params(12, &mut hp), 1);
            assert_eq!(hp.entry_selector, 3);
        }
    }
}
