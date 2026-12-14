use alloc::boxed::Box;
use alloc::vec::Vec;
use cx_core::alloy::pass::bake_cache::{
    encode_cxlp_header_table, parse_cxlp, union_offset, BakeEntry, BakeHeader, ERR_TRUNCATION,
    PAGE_SIZE,
};

use crate::{bytes_from_raw, bytes_from_raw_mut};

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_bake_parse_cxlp(
    raw: *const u8,
    raw_len: usize,
    validate_union: u8,
    out_hdr: *mut BakeHeader,
) -> *mut Vec<BakeEntry> {
    let slice = unsafe { bytes_from_raw(raw, raw_len) };
    if slice.len() > i32::MAX as usize {
        if !out_hdr.is_null() {
            unsafe {
                *out_hdr = BakeHeader { err: ERR_TRUNCATION, ..BakeHeader::default() };
            }
        }
        return core::ptr::null_mut();
    }
    let (hdr, entries) = parse_cxlp(slice, validate_union != 0);
    if !out_hdr.is_null() {
        unsafe { *out_hdr = hdr; }
    }
    if hdr.err != 0 {
        return core::ptr::null_mut();
    }
    Box::into_raw(Box::new(entries))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_bake_entries_ptr(v: *const Vec<BakeEntry>) -> *const BakeEntry {
    if v.is_null() { core::ptr::null() } else { unsafe { (*v).as_ptr() } }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_bake_entries_free(v: *mut Vec<BakeEntry>) {
    if !v.is_null() {
        unsafe { drop(Box::from_raw(v)); }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_bake_encode_cxlp(
    page: i32,
    x0: i32,
    y0: i32,
    uw: i32,
    uh: i32,
    entries: *const BakeEntry,
    entry_count: usize,
    out: *mut u8,
    out_cap: usize,
) -> i64 {
    let slice = if entry_count == 0 || entries.is_null() {
        &[]
    } else {
        unsafe { core::slice::from_raw_parts(entries, entry_count) }
    };
    let dst = unsafe { bytes_from_raw_mut(out, out_cap) };
    match encode_cxlp_header_table(page, x0, y0, uw, uh, slice, dst) {
        Some(n) => n as i64,
        None => -1,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_bake_union_offset(plane: i32, x: i32, y: i32, uw: i32, uh: i32) -> i64 {
    if plane < 0 || plane > 2 || uw < 0 || uh < 0 || uw > PAGE_SIZE || uh > PAGE_SIZE || x < 0 || y < 0 || x > uw || y > uh {
        return -1;
    }
    union_offset(plane, x, y, uw, uh)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ffi_bake_cxlp_roundtrip() {
        unsafe {
            let e = [BakeEntry { key: 0x1234, x: 8, y: 4, w: 16, h: 8 }];
            let mut buf = [0u8; 32 + 24];
            let n = cxrs_bake_encode_cxlp(3, 512, 256, 32, 16, e.as_ptr(), 1, buf.as_mut_ptr(), buf.len());
            assert_eq!(n, 56);
            let mut hdr = BakeHeader::default();
            let v = cxrs_bake_parse_cxlp(buf.as_ptr(), buf.len(), 1, &mut hdr);
            assert!(!v.is_null());
            assert_eq!(hdr.err, 0);
            assert_eq!((*cxrs_bake_entries_ptr(v)).key, 0x1234);
            cxrs_bake_entries_free(v);
            assert_eq!(cxrs_bake_union_offset(2, 8, 4, 32, 16), 1024 + 144);
        }
    }
}
