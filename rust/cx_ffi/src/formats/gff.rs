use cx_core::formats::gff::{
    gff_data_span, gff_field, gff_list_count, gff_list_item, gff_struct, gff_struct_field,
    gff_text_span, parse_gff_header, GffFieldInfo, GffHeader, GffListInfo, GffListItem, GffSpan,
    GffStructInfo, ERR_OK,
};

use crate::bytes_from_raw;

fn header_valid_for_len(h: &GffHeader, file_len: usize) -> bool {
    if h.err != ERR_OK || file_len < cx_core::formats::gff::HEADER_BYTES || file_len > i32::MAX as usize {
        return false;
    }
    let ok = |off: i32, cnt: i32, stride: usize| -> bool {
        if off < 0 || cnt < 0 {
            return false;
        }
        let o = off as usize;
        let c = cnt as usize;
        o <= file_len && c <= (file_len - o) / stride
    };
    ok(h.structs, h.struct_count, cx_core::formats::gff::STRUCT_BYTES)
        && ok(h.fields, h.field_count, cx_core::formats::gff::FIELD_BYTES)
        && ok(h.labels, h.label_count, cx_core::formats::gff::LABEL_BYTES)
        && ok(h.data, h.data_len, 1)
        && ok(h.field_idx, h.field_idx_len, 1)
        && ok(h.list_idx, h.list_idx_len, 1)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_gff_parse_header(
    raw: *const u8,
    raw_len: usize,
    out_hdr: *mut GffHeader,
) -> u8 {
    let slice = unsafe { bytes_from_raw(raw, raw_len) };
    let hdr = parse_gff_header(slice);
    if !out_hdr.is_null() {
        unsafe { *out_hdr = hdr; }
    }
    hdr.err
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_gff_struct(
    raw: *const u8,
    raw_len: usize,
    hdr: *const GffHeader,
    index: u32,
    out_info: *mut GffStructInfo,
) -> u8 {
    let slice = unsafe { bytes_from_raw(raw, raw_len) };
    let res = if hdr.is_null() {
        GffStructInfo::default()
    } else {
        let h = unsafe { &*hdr };
        if !header_valid_for_len(h, slice.len()) {
            GffStructInfo::default()
        } else {
            gff_struct(slice, h, index)
        }
    };
    if !out_info.is_null() {
        unsafe { *out_info = res; }
    }
    res.ok
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_gff_field(
    raw: *const u8,
    raw_len: usize,
    hdr: *const GffHeader,
    field_idx: u32,
    out_info: *mut GffFieldInfo,
) -> u8 {
    let slice = unsafe { bytes_from_raw(raw, raw_len) };
    let res = if hdr.is_null() {
        GffFieldInfo::default()
    } else {
        let h = unsafe { &*hdr };
        if !header_valid_for_len(h, slice.len()) {
            GffFieldInfo::default()
        } else {
            gff_field(slice, h, field_idx)
        }
    };
    if !out_info.is_null() {
        unsafe { *out_info = res; }
    }
    res.ok
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_gff_struct_field(
    raw: *const u8,
    raw_len: usize,
    hdr: *const GffHeader,
    data_or_offset: u32,
    field_count: u32,
    k: u32,
    out_info: *mut GffFieldInfo,
) -> u8 {
    let slice = unsafe { bytes_from_raw(raw, raw_len) };
    let res = if hdr.is_null() {
        GffFieldInfo::default()
    } else {
        let h = unsafe { &*hdr };
        if !header_valid_for_len(h, slice.len()) {
            GffFieldInfo::default()
        } else {
            gff_struct_field(slice, h, data_or_offset, field_count, k)
        }
    };
    if !out_info.is_null() {
        unsafe { *out_info = res; }
    }
    res.ok
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_gff_data_span(
    raw_len: usize,
    hdr: *const GffHeader,
    offset: u32,
    len: i32,
    out_span: *mut GffSpan,
) -> u8 {
    let res = if hdr.is_null() {
        GffSpan::default()
    } else {
        let h = unsafe { &*hdr };
        if !header_valid_for_len(h, raw_len) {
            GffSpan::default()
        } else {
            gff_data_span(h, raw_len, offset, len)
        }
    };
    if !out_span.is_null() {
        unsafe { *out_span = res; }
    }
    res.ok
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_gff_text_span(
    raw: *const u8,
    raw_len: usize,
    hdr: *const GffHeader,
    offset: u32,
    is_resref: u8,
    out_span: *mut GffSpan,
) -> u8 {
    let slice = unsafe { bytes_from_raw(raw, raw_len) };
    let res = if hdr.is_null() {
        GffSpan::default()
    } else {
        let h = unsafe { &*hdr };
        if !header_valid_for_len(h, slice.len()) {
            GffSpan::default()
        } else {
            gff_text_span(slice, h, offset, is_resref != 0)
        }
    };
    if !out_span.is_null() {
        unsafe { *out_span = res; }
    }
    res.ok
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_gff_list_count(
    raw: *const u8,
    raw_len: usize,
    hdr: *const GffHeader,
    list_byte_off: u32,
    out_info: *mut GffListInfo,
) -> u8 {
    let slice = unsafe { bytes_from_raw(raw, raw_len) };
    let res = if hdr.is_null() {
        GffListInfo::default()
    } else {
        let h = unsafe { &*hdr };
        if !header_valid_for_len(h, slice.len()) {
            GffListInfo::default()
        } else {
            gff_list_count(slice, h, list_byte_off)
        }
    };
    if !out_info.is_null() {
        unsafe { *out_info = res; }
    }
    res.ok
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_gff_list_item(
    raw: *const u8,
    raw_len: usize,
    hdr: *const GffHeader,
    list_byte_off: u32,
    k: u32,
    out_item: *mut GffListItem,
) -> u8 {
    let slice = unsafe { bytes_from_raw(raw, raw_len) };
    let res = if hdr.is_null() {
        GffListItem::default()
    } else {
        let h = unsafe { &*hdr };
        if !header_valid_for_len(h, slice.len()) {
            GffListItem::default()
        } else {
            gff_list_item(slice, h, list_byte_off, k)
        }
    };
    if !out_item.is_null() {
        unsafe { *out_item = res; }
    }
    res.ok
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ffi_gff_null_and_empty_safe() {
        unsafe {
            let mut h = GffHeader::default();
            assert_ne!(cxrs_gff_parse_header(core::ptr::null(), 0, &mut h), ERR_OK);
            let mut si = GffStructInfo::default();
            assert_eq!(cxrs_gff_struct(core::ptr::null(), 0, &h, 0, &mut si), 0);
        }
    }
}
