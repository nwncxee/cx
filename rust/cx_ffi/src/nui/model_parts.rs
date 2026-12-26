//! A model view's body overrides (`cx_core::nui::model_parts`).

use cx_core::nui::model_parts::{self, COLORS, PARTS, TableRows};

use crate::host::services::slice_or_empty;

/// Reads a `parts` value into `out`, which must hold exactly [`PARTS`] numbers (-1 = follow the target). 0 when every
/// entry was used, -1 when `out` has another size, else the length of the first problem written to `reason`.
///
/// # Safety
/// The pointers cover their lengths; `out` and `reason` are writable and nothing else holds them.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_nui_model_parts(
    val: *const u8,
    val_len: usize,
    wing_rows: i32,
    tail_rows: i32,
    phenotype_rows: i32,
    out: *mut i32,
    out_len: usize,
    reason: *mut u8,
    cap: usize,
) -> i32 {
    if out_len != PARTS {
        return -1;
    }
    let Some(out) = (unsafe { out.cast::<[i32; PARTS]>().as_mut() }) else {
        return -1;
    };
    let rows = TableRows { wings: wing_rows, tail: tail_rows, phenotype: phenotype_rows };
    let text = core::str::from_utf8(unsafe { slice_or_empty(val, val_len) }).unwrap_or("");
    let why = model_parts::parse_parts(text, rows, out);
    unsafe { say(why.as_deref(), reason, cap) }
}

/// Reads a `colors` value into `out`, which must hold exactly [`COLORS`] numbers, as [`cxrs_nui_model_parts`] does.
///
/// # Safety
/// As [`cxrs_nui_model_parts`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_model_colors(
    val: *const u8,
    val_len: usize,
    out: *mut i32,
    out_len: usize,
    reason: *mut u8,
    cap: usize,
) -> i32 {
    if out_len != COLORS {
        return -1;
    }
    let Some(out) = (unsafe { out.cast::<[i32; COLORS]>().as_mut() }) else {
        return -1;
    };
    let text = core::str::from_utf8(unsafe { slice_or_empty(val, val_len) }).unwrap_or("");
    let why = model_parts::parse_colors(text, out);
    unsafe { say(why.as_deref(), reason, cap) }
}

/// Copies `why` to `dst`, cut to `cap` at a character; its length there, 0 for none.
unsafe fn say(why: Option<&str>, dst: *mut u8, cap: usize) -> i32 {
    let Some(why) = why else {
        return 0;
    };
    if dst.is_null() {
        return 0;
    }
    let mut n = why.len().min(cap);
    while !why.is_char_boundary(n) {
        n -= 1;
    }
    unsafe { core::ptr::copy_nonoverlapping(why.as_ptr(), dst, n) };
    n as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_reason_is_cut_at_a_character_and_a_wrong_size_writes_nothing() {
        let mut out = [5; COLORS];
        let mut why = [0u8; 3];
        let val = "aé=1".as_bytes();
        let n = unsafe { cxrs_nui_model_colors(val.as_ptr(), val.len(), out.as_mut_ptr(), COLORS, why.as_mut_ptr(), 2) };
        assert_eq!((n, &why), (1, b"a\0\0"));
        assert_eq!(out, [-1; COLORS]);
        let n = unsafe { cxrs_nui_model_colors(val.as_ptr(), val.len(), out.as_mut_ptr(), 3, why.as_mut_ptr(), 3) };
        assert_eq!((n, out), (-1, [-1; COLORS]));
    }

    #[test]
    fn parts_cross_the_boundary() {
        let mut out = [5; PARTS];
        let mut why = [0u8; 8];
        let val = b"head=12";
        let n = unsafe {
            cxrs_nui_model_parts(val.as_ptr(), val.len(), -1, -1, -1, out.as_mut_ptr(), PARTS, why.as_mut_ptr(), 8)
        };
        assert_eq!((n, out[19], out[0]), (0, 12, -1));
    }
}
