//! Verus-verified BioWare GFF V3.2 binary parser (`managed/Framework/Gff.cs`).
//!
//! Validates the 56-byte header and all six table extents with overflow-free arithmetic,
//! and resolves struct, field, label, field-index, list-index, and string/resref spans
//! without `u32` wraparound or OOB indexing.

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const HEADER_BYTES: usize = 56;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STRUCT_BYTES: usize = 12;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FIELD_BYTES: usize = 12;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LABEL_BYTES: usize = 16;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ERR_OK: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ERR_NOT_V32: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ERR_HEADER_WORD: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ERR_BLOCK_PAST_FILE: u8 = 3;

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct GffHeader {
    pub structs: i32,
    pub struct_count: i32,
    pub fields: i32,
    pub field_count: i32,
    pub labels: i32,
    pub label_count: i32,
    pub data: i32,
    pub data_len: i32,
    pub field_idx: i32,
    pub field_idx_len: i32,
    pub list_idx: i32,
    pub list_idx_len: i32,
    pub err: u8,
    pub err_field: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub err_val: u64,
    pub err_len: i64,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct GffStructInfo {
    pub ok: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
    pub struct_type: u32,
    pub data_or_offset: u32,
    pub field_count: u32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct GffFieldInfo {
    pub ok: u8,
    /// 1 = field past block, 2 = label past block, 3 = field index past block.
    pub err_code: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub field_type: u32,
    pub label_off: i32,
    pub data_or_offset: u32,
    pub bad_index: u32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct GffSpan {
    pub ok: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
    pub at: i32,
    pub len: i32,
    pub raw_len: u32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct GffListInfo {
    pub ok: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
    pub count: u32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct GffListItem {
    pub ok: u8,
    /// 1 = list index past block, 2 = struct index past block.
    pub err_code: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub struct_index: u32,
}

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExGffHeader(GffHeader);

    #[verifier::external_type_specification]
    pub struct ExGffStructInfo(GffStructInfo);

    #[verifier::external_type_specification]
    pub struct ExGffFieldInfo(GffFieldInfo);

    #[verifier::external_type_specification]
    pub struct ExGffSpan(GffSpan);

    #[verifier::external_type_specification]
    pub struct ExGffListInfo(GffListInfo);

    #[verifier::external_type_specification]
    pub struct ExGffListItem(GffListItem);

    pub open spec fn gff_header_wf(h: &GffHeader, file_len: usize) -> bool {
        h.err == ERR_OK
            && HEADER_BYTES <= file_len
            && file_len <= i32::MAX as usize
            && 0 <= h.structs && 0 <= h.struct_count
            && (h.structs as int) + (h.struct_count as int) * (STRUCT_BYTES as int) <= file_len as int
            && 0 <= h.fields && 0 <= h.field_count
            && (h.fields as int) + (h.field_count as int) * (FIELD_BYTES as int) <= file_len as int
            && 0 <= h.labels && 0 <= h.label_count
            && (h.labels as int) + (h.label_count as int) * (LABEL_BYTES as int) <= file_len as int
            && 0 <= h.data && 0 <= h.data_len
            && (h.data as int) + (h.data_len as int) <= file_len as int
            && 0 <= h.field_idx && 0 <= h.field_idx_len
            && (h.field_idx as int) + (h.field_idx_len as int) <= file_len as int
            && 0 <= h.list_idx && 0 <= h.list_idx_len
            && (h.list_idx as int) + (h.list_idx_len as int) <= file_len as int
    }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        off + 4 <= b.len(),
    ensures
        true,
))]
fn read_u32_le(b: &[u8], off: usize) -> u32 {
    (b[off] as u32)
        | ((b[off + 1] as u32) << 8)
        | ((b[off + 2] as u32) << 16)
        | ((b[off + 3] as u32) << 24)
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (off >= 0 && count >= 0
            && (off as int) + (count as int) * (stride as int) <= file_len as int),
))]
fn block_fits(off: i32, count: i32, stride: usize, file_len: usize) -> bool {
    if off < 0 || count < 0 {
        return false;
    }
    let off_u = off as usize;
    let count_u = count as usize;
    if off_u > file_len {
        return false;
    }
    let rem = file_len - off_u;
    if stride == 0 {
        return true;
    }
    let ok = count_u <= rem / stride;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((count_u <= rem / stride) <==> ((count_u as int) * (stride as int) <= rem as int)) by (nonlinear_arith)
            requires stride >= 1, count_u >= 0, rem >= 0;
    }
    ok
}

/// Parse and validate a GFF V3.2 header and verify all six section bounds lie within `raw`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(h =>
    ensures
        h.err == ERR_OK ==> gff_header_wf(&h, raw.len()),
))]
pub fn parse_gff_header(raw: &[u8]) -> GffHeader {
    let mut h = GffHeader {
        structs: 0,
        struct_count: 0,
        fields: 0,
        field_count: 0,
        labels: 0,
        label_count: 0,
        data: 0,
        data_len: 0,
        field_idx: 0,
        field_idx_len: 0,
        list_idx: 0,
        list_idx_len: 0,
        err: ERR_OK,
        err_field: 0,
        _pad0: 0,
        _pad1: 0,
        err_val: 0,
        err_len: 0,
    };
    if raw.len() < HEADER_BYTES
        || raw.len() > i32::MAX as usize
        || raw[4] != b'V'
        || raw[5] != b'3'
        || raw[6] != b'.'
        || raw[7] != b'2'
    {
        h.err = ERR_NOT_V32;
        return h;
    }

    let mut words = [0i32; 12];
    let mut idx: usize = 0;
    while idx < 12 {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                idx <= 12,
                raw.len() >= HEADER_BYTES,
                forall|k: int| 0 <= k < idx as int ==> words[k] >= 0,
            ]);
            verus_builtin::decreases(12 - idx);
        });
        let at = 8 + idx * 4;
        let v = read_u32_le(raw, at);
        if v > i32::MAX as u32 {
            h.err = ERR_HEADER_WORD;
            h.err_field = at as u8;
            h.err_val = v as u64;
            return h;
        }
        words[idx] = v as i32;
        idx = idx + 1;
    }

    h.structs = words[0];
    h.struct_count = words[1];
    h.fields = words[2];
    h.field_count = words[3];
    h.labels = words[4];
    h.label_count = words[5];
    h.data = words[6];
    h.data_len = words[7];
    h.field_idx = words[8];
    h.field_idx_len = words[9];
    h.list_idx = words[10];
    h.list_idx_len = words[11];

    if !block_fits(h.structs, h.struct_count, STRUCT_BYTES, raw.len()) {
        h.err = ERR_BLOCK_PAST_FILE;
        h.err_val = h.structs as u64;
        h.err_len = (h.struct_count as i64) * (STRUCT_BYTES as i64);
        return h;
    }
    if !block_fits(h.fields, h.field_count, FIELD_BYTES, raw.len()) {
        h.err = ERR_BLOCK_PAST_FILE;
        h.err_val = h.fields as u64;
        h.err_len = (h.field_count as i64) * (FIELD_BYTES as i64);
        return h;
    }
    if !block_fits(h.labels, h.label_count, LABEL_BYTES, raw.len()) {
        h.err = ERR_BLOCK_PAST_FILE;
        h.err_val = h.labels as u64;
        h.err_len = (h.label_count as i64) * (LABEL_BYTES as i64);
        return h;
    }
    if !block_fits(h.data, h.data_len, 1, raw.len()) {
        h.err = ERR_BLOCK_PAST_FILE;
        h.err_val = h.data as u64;
        h.err_len = h.data_len as i64;
        return h;
    }
    if !block_fits(h.field_idx, h.field_idx_len, 1, raw.len()) {
        h.err = ERR_BLOCK_PAST_FILE;
        h.err_val = h.field_idx as u64;
        h.err_len = h.field_idx_len as i64;
        return h;
    }
    if !block_fits(h.list_idx, h.list_idx_len, 1, raw.len()) {
        h.err = ERR_BLOCK_PAST_FILE;
        h.err_val = h.list_idx as u64;
        h.err_len = h.list_idx_len as i64;
        return h;
    }
    h.err = ERR_OK;
    h
}

/// Read struct record `index` from a validated GFF header.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        gff_header_wf(h, raw.len()),
    ensures
        (index < h.struct_count as u32) <==> (r.ok == 1u8),
))]
pub fn gff_struct(raw: &[u8], h: &GffHeader, index: u32) -> GffStructInfo {
    if index >= h.struct_count as u32 {
        return GffStructInfo {
            ok: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
            struct_type: 0,
            data_or_offset: 0,
            field_count: 0,
        };
    }
    let idx_u = index as usize;
    let at = (h.structs as usize) + idx_u * STRUCT_BYTES;
    GffStructInfo {
        ok: 1,
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
        struct_type: read_u32_le(raw, at),
        data_or_offset: read_u32_le(raw, at + 4),
        field_count: read_u32_le(raw, at + 8),
    }
}

/// Resolve field `field_idx` (validated against `h.field_count` and `h.label_count`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        gff_header_wf(h, raw.len()),
    ensures
        r.ok == 1u8 ==> (
            0 <= r.label_off
            && (r.label_off as usize) + LABEL_BYTES <= raw.len()
        ),
))]
pub fn gff_field(raw: &[u8], h: &GffHeader, field_idx: u32) -> GffFieldInfo {
    if field_idx >= h.field_count as u32 {
        return GffFieldInfo {
            ok: 0,
            err_code: 1,
            _pad0: 0,
            _pad1: 0,
            field_type: 0,
            label_off: 0,
            data_or_offset: 0,
            bad_index: field_idx,
        };
    }
    let fi_u = field_idx as usize;
    let at = (h.fields as usize) + fi_u * FIELD_BYTES;
    let ftype = read_u32_le(raw, at);
    let label = read_u32_le(raw, at + 4);
    let data = read_u32_le(raw, at + 8);
    if label >= h.label_count as u32 {
        return GffFieldInfo {
            ok: 0,
            err_code: 2,
            _pad0: 0,
            _pad1: 0,
            field_type: ftype,
            label_off: 0,
            data_or_offset: data,
            bad_index: label,
        };
    }
    let lbl_u = label as usize;
    let label_off = (h.labels as usize) + lbl_u * LABEL_BYTES;
    GffFieldInfo {
        ok: 1,
        err_code: 0,
        _pad0: 0,
        _pad1: 0,
        field_type: ftype,
        label_off: label_off as i32,
        data_or_offset: data,
        bad_index: 0,
    }
}

/// Resolve the `k`-th field of a struct with `(data_or_offset, field_count)`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        gff_header_wf(h, raw.len()),
    ensures
        r.ok == 1u8 ==> (
            0 <= r.label_off
            && (r.label_off as usize) + LABEL_BYTES <= raw.len()
        ),
))]
pub fn gff_struct_field(
    raw: &[u8],
    h: &GffHeader,
    data_or_offset: u32,
    field_count: u32,
    k: u32,
) -> GffFieldInfo {
    if k >= field_count {
        return GffFieldInfo {
            ok: 0,
            err_code: 3,
            _pad0: 0,
            _pad1: 0,
            field_type: 0,
            label_off: 0,
            data_or_offset: 0,
            bad_index: k,
        };
    }
    if field_count == 1 {
        return gff_field(raw, h, data_or_offset);
    }
    let bo = data_or_offset as usize;
    let fidx_len = h.field_idx_len as usize;
    if bo > fidx_len {
        return GffFieldInfo {
            ok: 0,
            err_code: 3,
            _pad0: 0,
            _pad1: 0,
            field_type: 0,
            label_off: 0,
            data_or_offset: 0,
            bad_index: data_or_offset,
        };
    }
    let rem = fidx_len - bo;
    let k_u = k as usize;
    if rem < 4 || k_u > (rem - 4) / 4 {
        return GffFieldInfo {
            ok: 0,
            err_code: 3,
            _pad0: 0,
            _pad1: 0,
            field_type: 0,
            label_off: 0,
            data_or_offset: 0,
            bad_index: k,
        };
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((k_u as int) * 4 + 4 <= rem as int) by (nonlinear_arith)
            requires rem >= 4, k_u <= (rem - 4) / 4;
    }
    let at = (h.field_idx as usize) + bo + k_u * 4;
    let fi = read_u32_le(raw, at);
    gff_field(raw, h, fi)
}

/// Resolve a byte span `[offset..offset + len)` inside the GFF field-data block.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        gff_header_wf(h, _file_len),
    ensures
        r.ok == 1u8 ==> (
            0 <= r.at && 0 <= r.len
            && (r.at as usize) + (r.len as usize) <= _file_len
        ),
))]
pub fn gff_data_span(h: &GffHeader, _file_len: usize, offset: u32, len: i32) -> GffSpan {
    if len < 0 {
        return GffSpan { ok: 0, _pad0: 0, _pad1: 0, _pad2: 0, at: 0, len: 0, raw_len: 0 };
    }
    let off_u = offset as usize;
    let len_u = len as usize;
    let dlen = h.data_len as usize;
    if off_u > dlen || len_u > dlen - off_u {
        return GffSpan { ok: 0, _pad0: 0, _pad1: 0, _pad2: 0, at: 0, len: 0, raw_len: 0 };
    }
    let at = (h.data as usize) + off_u;
    GffSpan {
        ok: 1,
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
        at: at as i32,
        len,
        raw_len: len as u32,
    }
}

/// Resolve an `ExoString` (4-byte LE length prefix) or `ResRef` (1-byte length prefix)
/// inside the GFF field-data block without `u32` wraparound.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        gff_header_wf(h, raw.len()),
    ensures
        r.ok == 1u8 ==> (
            0 <= r.at && 0 <= r.len
            && (r.at as usize) + (r.len as usize) <= raw.len()
        ),
))]
pub fn gff_text_span(raw: &[u8], h: &GffHeader, offset: u32, is_resref: bool) -> GffSpan {
    let off_u = offset as usize;
    let dlen = h.data_len as usize;
    if is_resref {
        if off_u >= dlen {
            return GffSpan { ok: 0, _pad0: 0, _pad1: 0, _pad2: 0, at: 0, len: 0, raw_len: 0 };
        }
        let head = (h.data as usize) + off_u;
        let slen = raw[head] as usize;
        if slen > dlen - off_u - 1 {
            return GffSpan { ok: 0, _pad0: 0, _pad1: 0, _pad2: 0, at: 0, len: 0, raw_len: slen as u32 };
        }
        GffSpan {
            ok: 1,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
            at: (head + 1) as i32,
            len: slen as i32,
            raw_len: slen as u32,
        }
    } else {
        if off_u > dlen || 4 > dlen - off_u {
            return GffSpan { ok: 0, _pad0: 0, _pad1: 0, _pad2: 0, at: 0, len: 0, raw_len: 0 };
        }
        let head = (h.data as usize) + off_u;
        let slen_u32 = read_u32_le(raw, head);
        if slen_u32 > i32::MAX as u32 {
            return GffSpan { ok: 0, _pad0: 0, _pad1: 0, _pad2: 0, at: 0, len: 0, raw_len: slen_u32 };
        }
        let slen = slen_u32 as usize;
        if slen > dlen - off_u - 4 {
            return GffSpan { ok: 0, _pad0: 0, _pad1: 0, _pad2: 0, at: 0, len: 0, raw_len: slen_u32 };
        }
        GffSpan {
            ok: 1,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
            at: (head + 4) as i32,
            len: slen as i32,
            raw_len: slen_u32,
        }
    }
}

/// Read the element count of a GFF list at `list_byte_off`, verifying all `count` struct indices fit.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        gff_header_wf(h, raw.len()),
    ensures
        r.ok == 1u8 ==> (
            (list_byte_off as int) + 4 + (r.count as int) * 4 <= h.list_idx_len as int
        ),
))]
pub fn gff_list_count(raw: &[u8], h: &GffHeader, list_byte_off: u32) -> GffListInfo {
    let bo = list_byte_off as usize;
    let llen = h.list_idx_len as usize;
    if bo > llen || 4 > llen - bo {
        return GffListInfo { ok: 0, _pad0: 0, _pad1: 0, _pad2: 0, count: 0 };
    }
    let at = (h.list_idx as usize) + bo;
    let count = read_u32_le(raw, at);
    let rem = llen - bo - 4;
    if (count as usize) > rem / 4 {
        return GffListInfo { ok: 0, _pad0: 0, _pad1: 0, _pad2: 0, count };
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((count as int) * 4 <= rem as int) by (nonlinear_arith)
            requires (count as usize) <= rem / 4;
    }
    GffListInfo { ok: 1, _pad0: 0, _pad1: 0, _pad2: 0, count }
}

/// Read the `k`-th struct index of a GFF list at `list_byte_off` and verify it is `< h.struct_count`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        gff_header_wf(h, raw.len()),
    ensures
        r.ok == 1u8 ==> r.struct_index < h.struct_count as u32,
))]
pub fn gff_list_item(raw: &[u8], h: &GffHeader, list_byte_off: u32, k: u32) -> GffListItem {
    let bo = list_byte_off as usize;
    let llen = h.list_idx_len as usize;
    if bo > llen || 8 > llen - bo {
        return GffListItem { ok: 0, err_code: 1, _pad0: 0, _pad1: 0, struct_index: 0 };
    }
    let rem = llen - bo - 4;
    let k_u = k as usize;
    if k_u > (rem - 4) / 4 {
        return GffListItem { ok: 0, err_code: 1, _pad0: 0, _pad1: 0, struct_index: 0 };
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((k_u as int) * 4 + 4 <= rem as int) by (nonlinear_arith)
            requires rem >= 4, k_u <= (rem - 4) / 4;
    }
    let at = (h.list_idx as usize) + bo + 4 + k_u * 4;
    let sidx = read_u32_le(raw, at);
    if sidx >= h.struct_count as u32 {
        return GffListItem { ok: 0, err_code: 2, _pad0: 0, _pad1: 0, struct_index: sidx };
    }
    GffListItem { ok: 1, err_code: 0, _pad0: 0, _pad1: 0, struct_index: sidx }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    fn w32(b: &mut [u8], at: usize, v: u32) {
        b[at..at + 4].copy_from_slice(&v.to_le_bytes());
    }

    #[test]
    fn parse_valid_and_reject_wrapped_offsets() {
        // Minimal valid GFF V3.2: 1 struct (1 field), 1 field (ExoString at data off 0), 1 label, data = "hi"
        let mut b = vec![0u8; 56 + 12 + 12 + 16 + 6];
        b[0..4].copy_from_slice(b"ARE ");
        b[4..8].copy_from_slice(b"V3.2");
        w32(&mut b, 8, 56); w32(&mut b, 12, 1);   // structs
        w32(&mut b, 16, 68); w32(&mut b, 20, 1);  // fields
        w32(&mut b, 24, 80); w32(&mut b, 28, 1);  // labels
        w32(&mut b, 32, 96); w32(&mut b, 36, 6);  // data
        w32(&mut b, 40, 102); w32(&mut b, 44, 0); // field_idx
        w32(&mut b, 48, 102); w32(&mut b, 52, 0); // list_idx
        // struct 0: type = 0xFFFFFFFF, data = 0, field_count = 1
        w32(&mut b, 56, 0xFFFF_FFFF); w32(&mut b, 60, 0); w32(&mut b, 64, 1);
        // field 0: type = ExoString(10), label = 0, data = 0
        w32(&mut b, 68, 10); w32(&mut b, 72, 0); w32(&mut b, 76, 0);
        b[80..84].copy_from_slice(b"Name");
        w32(&mut b, 96, 2); b[100] = b'h'; b[101] = b'i';

        let h = parse_gff_header(&b);
        assert_eq!(h.err, ERR_OK);
        let s = gff_struct(&b, &h, 0);
        assert_eq!(s.ok, 1);
        assert_eq!(s.field_count, 1);
        let f = gff_struct_field(&b, &h, s.data_or_offset, s.field_count, 0);
        assert_eq!(f.ok, 1);
        assert_eq!(f.label_off, 80);
        let txt = gff_text_span(&b, &h, f.data_or_offset, false);
        assert_eq!(txt.ok, 1);
        assert_eq!(&b[txt.at as usize..(txt.at + txt.len) as usize], b"hi");

        // Wraparound attempts refused cleanly (old C# `_d + 4` / `_d + 1` wrapped in uint!)
        assert_eq!(gff_text_span(&b, &h, u32::MAX - 2, false).ok, 0);
        assert_eq!(gff_text_span(&b, &h, u32::MAX, true).ok, 0);
        assert_eq!(gff_list_count(&b, &h, u32::MAX).ok, 0);
        assert_eq!(gff_struct(&b, &h, 1).ok, 0);
    }
}
