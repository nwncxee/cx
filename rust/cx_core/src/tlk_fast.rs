//! Verus-verified BioWare TLK V3.0 binary table parser, StrRef splitter,
//! single-pass `<Token>` scanner, and single-buffer token expansion planner.
//!
//! Designed for zero-copy lookup over an in-memory `.tlk` byte image with
//! overflow-free entry/string span arithmetic and bounded iterative gender fallback.

extern crate alloc;

use alloc::vec::Vec;

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

/// Size in bytes of the fixed BioWare TLK file header.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TLK_HEADER_BYTES: usize = 20;

/// Entry stride in bytes for TLK V3.0 (includes trailing 4-byte `fSoundLength`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TLK_ENTRY_V30_BYTES: usize = 40;

/// Entry stride in bytes for pre-V3.0 TLK tables (omits trailing `fSoundLength`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TLK_ENTRY_LEGACY_BYTES: usize = 36;

/// Length in bytes of the sound resref field inside each TLK entry.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TLK_SOUND_RESREF_BYTES: usize = 16;

/// Sentinel StrRef indicating an absent/empty string reference.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STRREF_INVALID: u32 = 0xFFFF_FFFF;

/// Bit selecting the alternate/custom talk table (`0x01000000`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CUSTOM_TLK_BIT: u32 = 0x0100_0000;

/// Mask extracting the local index from a custom-TLK StrRef (`0x00FFFFFF`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CUSTOM_TLK_MASK: u32 = 0x00FF_FFFF;

/// TLK entry flag: entry carries string text.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TLK_FLAG_TEXT: u32 = 1;

/// TLK entry flag: entry carries a sound resref.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TLK_FLAG_SOUND: u32 = 2;

/// TLK entry flag: entry carries a valid sound length float.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TLK_FLAG_SOUND_LENGTH: u32 = 4;

/// Male talk table slot index.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GENDER_MALE: u8 = 0;

/// Female talk table slot index.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GENDER_FEMALE: u8 = 1;

/// Upper bound on an in-memory `.tlk` image cached by the fast path (128 MiB).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_TLK_FILE_BYTES: usize = 128 * 1024 * 1024;

/// Upper bound on a single TLK string entry length (16 MiB).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_TLK_STRING_BYTES: u32 = 16 * 1024 * 1024;

/// Default upper bound on single-buffer token expansion output (1 MiB).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_TOKEN_EXPAND_BYTES: usize = 1024 * 1024;

/// Header validation status codes.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TLK_OK: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TLK_ERR_TRUNCATED: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TLK_ERR_BAD_MAGIC: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TLK_ERR_BAD_LAYOUT: u8 = 3;

/// Token scan segment kinds.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SEG_LITERAL: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SEG_ESCAPED_LT: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SEG_TOKEN: u8 = 2;

/// Parsed and bounds-checked BioWare TLK header.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct TlkHeader {
    pub ok: u8,
    pub err: u8,
    pub is_v30: u8,
    pub _pad: u8,
    pub language_id: u32,
    pub string_count: u32,
    pub entries_offset: u32,
    pub entry_stride: u32,
}

/// Decoded metadata for a single TLK entry.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct TlkEntry {
    pub ok: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
    pub flags: u32,
    pub volume_variance: u32,
    pub pitch_variance: u32,
    pub offset_to_string: u32,
    pub string_size: u32,
    pub sound_length_bits: u32,
    pub sound_resref_off: usize,
}

/// Validated byte span of a string inside a TLK image.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct TlkSpan {
    pub ok: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
    pub start: usize,
    pub len: usize,
}

/// Decoded StrRef target (invalid sentinel, base TLK, or custom/alternate TLK).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct StrRefSplit {
    pub invalid: u8,
    pub is_custom: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub index: u32,
}

/// Bounded iterative gender lookup plan (at most 2 probes: female then male).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct GenderPlan {
    pub invalid_gender: u8,
    pub first_gender: u8,
    pub fallback_to_male: u8,
    pub _pad: u8,
}

/// Single segment produced by scanning a TLK string for `<<` escapes and `<Token>` spans.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct TokenSegment {
    pub kind: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
    pub start: usize,
    pub end: usize,
    pub next_pos: usize,
}

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExTlkHeader(TlkHeader);

    #[verifier::external_type_specification]
    pub struct ExTlkEntry(TlkEntry);

    #[verifier::external_type_specification]
    pub struct ExTlkSpan(TlkSpan);

    #[verifier::external_type_specification]
    pub struct ExStrRefSplit(StrRefSplit);

    #[verifier::external_type_specification]
    pub struct ExGenderPlan(GenderPlan);

    #[verifier::external_type_specification]
    pub struct ExTokenSegment(TokenSegment);

    pub open spec fn spec_u32_le(b: Seq<u8>, off: int) -> u32 {
        (b[off] as u32)
            | ((b[off + 1] as u32) << 8u32)
            | ((b[off + 2] as u32) << 16u32)
            | ((b[off + 3] as u32) << 24u32)
    }

    pub open spec fn tlk_header_wf(h: &TlkHeader, file_len: usize) -> bool {
        h.ok == 1u8
            && h.err == TLK_OK
            && TLK_HEADER_BYTES <= file_len
            && file_len <= MAX_TLK_FILE_BYTES
            && (h.is_v30 == 0u8 || h.is_v30 == 1u8)
            && (h.is_v30 == 1u8 ==> h.entry_stride as usize == TLK_ENTRY_V30_BYTES)
            && (h.is_v30 == 0u8 ==> h.entry_stride as usize == TLK_ENTRY_LEGACY_BYTES)
            && (TLK_HEADER_BYTES as int) <= (h.entries_offset as int)
            && (TLK_HEADER_BYTES as int) + (h.string_count as int) * (h.entry_stride as int) <= h.entries_offset as int
            && (h.entries_offset as usize) <= file_len
            && (TLK_HEADER_BYTES as int) + (h.string_count as int) * (h.entry_stride as int) <= file_len as int
    }

    pub open spec fn spec_token_segment_wf(bytes: Seq<u8>, pos: int, r: TokenSegment) -> bool {
        &&& 0 <= pos < bytes.len()
        &&& r.start as int == pos
        &&& r.start <= r.end && r.end <= r.next_pos && r.next_pos <= bytes.len()
        &&& pos < r.next_pos as int
        &&& (r.kind == SEG_LITERAL || r.kind == SEG_ESCAPED_LT || r.kind == SEG_TOKEN)
        &&& ((r.kind == SEG_ESCAPED_LT) <==> (
            bytes[pos] == b'<'
            && pos + 1 < bytes.len()
            && bytes[pos + 1] == b'<'
        ))
        &&& (r.kind == SEG_ESCAPED_LT ==> (
            r.end as int == pos + 1 && r.next_pos as int == pos + 2
        ))
        &&& ((r.kind == SEG_TOKEN) <==> (
            bytes[pos] == b'<'
            && !(pos + 1 < bytes.len() && bytes[pos + 1] == b'<')
            && (exists|k: int| pos < k < bytes.len() && bytes[k] == b'>')
        ))
        &&& (r.kind == SEG_TOKEN ==> (
            r.end == r.next_pos
            && r.end as int >= pos + 2
            && bytes[r.end as int - 1] == b'>'
            && (forall|k: int| pos < k < r.end as int - 1 ==> bytes[k] != b'>')
        ))
        &&& ((r.kind == SEG_LITERAL) <==> (
            bytes[pos] != b'<'
            || (
                !(pos + 1 < bytes.len() && bytes[pos + 1] == b'<')
                && (forall|k: int| pos < k < bytes.len() ==> bytes[k] != b'>')
            )
        ))
        &&& (r.kind == SEG_LITERAL ==> (
            r.end == r.next_pos
            && (bytes[pos] != b'<' ==> (
                (forall|k: int| pos <= k < r.end as int ==> bytes[k] != b'<')
                && (r.end as int == bytes.len() || bytes[r.end as int] == b'<')
            ))
            && (bytes[pos] == b'<' ==> r.end as int == bytes.len())
        ))
    }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        off + 4 <= b.len(),
    ensures
        r == spec_u32_le(b@, off as int),
))]
fn read_u32_le(b: &[u8], off: usize) -> u32 {
    (b[off] as u32)
        | ((b[off + 1] as u32) << 8u32)
        | ((b[off + 2] as u32) << 16u32)
        | ((b[off + 3] as u32) << 24u32)
}

/// Split a NWN StrRef into invalid sentinel, base-table index, or alternate/custom-table index.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        (r.invalid == 1u8) <==> (strref == STRREF_INVALID),
        r.invalid == 1u8 ==> (r.is_custom == 0u8 && r.index == 0u32),
        r.invalid == 0u8 ==> (
            ((r.is_custom == 1u8) <==> ((strref & CUSTOM_TLK_BIT) != 0u32))
            && (r.is_custom == 1u8 ==> (r.index == (strref & CUSTOM_TLK_MASK) && r.index < CUSTOM_TLK_BIT))
            && (r.is_custom == 0u8 ==> (r.index == strref && (strref & CUSTOM_TLK_BIT) == 0u32))
        ),
))]
pub fn split_strref(strref: u32) -> StrRefSplit {
    if strref == STRREF_INVALID {
        return StrRefSplit {
            invalid: 1,
            is_custom: 0,
            _pad0: 0,
            _pad1: 0,
            index: 0,
        };
    }
    if (strref & CUSTOM_TLK_BIT) != 0 {
        let idx = strref & CUSTOM_TLK_MASK;
        #[cfg(verus_keep_ghost)]
        proof! {
            assert((strref & 0x00FF_FFFFu32) < 0x0100_0000u32) by (bit_vector);
        }
        StrRefSplit {
            invalid: 0,
            is_custom: 1,
            _pad0: 0,
            _pad1: 0,
            index: idx,
        }
    } else {
        StrRefSplit {
            invalid: 0,
            is_custom: 0,
            _pad0: 0,
            _pad1: 0,
            index: strref,
        }
    }
}

/// Plan gender lookup order iteratively (male -> male only; female -> female then male; >1 -> invalid).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        (r.invalid_gender == 1u8) <==> (gender > GENDER_FEMALE),
        gender == GENDER_MALE ==> (r.first_gender == GENDER_MALE && r.fallback_to_male == 0u8),
        gender == GENDER_FEMALE ==> (r.first_gender == GENDER_FEMALE && r.fallback_to_male == 1u8),
        gender > GENDER_FEMALE ==> (r.first_gender == 0u8 && r.fallback_to_male == 0u8),
))]
pub fn plan_gender_lookup(gender: u8) -> GenderPlan {
    if gender == GENDER_MALE {
        GenderPlan {
            invalid_gender: 0,
            first_gender: GENDER_MALE,
            fallback_to_male: 0,
            _pad: 0,
        }
    } else if gender == GENDER_FEMALE {
        GenderPlan {
            invalid_gender: 0,
            first_gender: GENDER_FEMALE,
            fallback_to_male: 1,
            _pad: 0,
        }
    } else {
        GenderPlan {
            invalid_gender: 1,
            first_gender: 0,
            fallback_to_male: 0,
            _pad: 0,
        }
    }
}

/// Parse and validate a BioWare TLK header from an in-memory `.tlk` byte slice.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(h =>
    ensures
        (h.ok == 1u8) <==> (
            raw@.len() >= TLK_HEADER_BYTES
            && raw@.len() <= MAX_TLK_FILE_BYTES
            && raw@[0] == b'T' && raw@[1] == b'L' && raw@[2] == b'K' && raw@[3] == b' '
            && ({
                let is_v30_b = raw@[4] == b'V' && raw@[5] == b'3' && raw@[6] == b'.' && raw@[7] == b'0';
                let stride = if is_v30_b { TLK_ENTRY_V30_BYTES as int } else { TLK_ENTRY_LEGACY_BYTES as int };
                let sc = spec_u32_le(raw@, 12);
                let eo = spec_u32_le(raw@, 16);
                TLK_HEADER_BYTES as int <= eo as int
                    && (eo as int) <= raw@.len()
                    && (TLK_HEADER_BYTES as int) + (sc as int) * stride <= eo as int
            })
        ),
        h.ok == 1u8 ==> (
            tlk_header_wf(&h, raw.len())
            && ((h.is_v30 == 1u8) <==> (raw@[4] == b'V' && raw@[5] == b'3' && raw@[6] == b'.' && raw@[7] == b'0'))
            && h.language_id == spec_u32_le(raw@, 8)
            && h.string_count == spec_u32_le(raw@, 12)
            && h.entries_offset == spec_u32_le(raw@, 16)
        ),
))]
pub fn parse_tlk_header(raw: &[u8]) -> TlkHeader {
    let mut h = TlkHeader {
        ok: 0,
        err: TLK_ERR_TRUNCATED,
        is_v30: 0,
        _pad: 0,
        language_id: 0,
        string_count: 0,
        entries_offset: 0,
        entry_stride: 0,
    };
    if raw.len() < TLK_HEADER_BYTES || raw.len() > MAX_TLK_FILE_BYTES {
        return h;
    }
    if raw[0] != b'T' || raw[1] != b'L' || raw[2] != b'K' || raw[3] != b' ' {
        h.err = TLK_ERR_BAD_MAGIC;
        return h;
    }
    let is_v30: u8 = if raw[4] == b'V' && raw[5] == b'3' && raw[6] == b'.' && raw[7] == b'0' {
        1
    } else {
        0
    };
    let entry_stride: u32 = if is_v30 == 1 {
        TLK_ENTRY_V30_BYTES as u32
    } else {
        TLK_ENTRY_LEGACY_BYTES as u32
    };
    let language_id = read_u32_le(raw, 8);
    let string_count = read_u32_le(raw, 12);
    let entries_offset = read_u32_le(raw, 16);

    let entries_off_u = entries_offset as usize;
    if entries_off_u < TLK_HEADER_BYTES || entries_off_u > raw.len() {
        h.err = TLK_ERR_BAD_LAYOUT;
        return h;
    }

    // String data region must not overlap the header or the entry table.
    let table_space = entries_off_u - TLK_HEADER_BYTES;
    let stride_u = entry_stride as usize;
    let count_u = string_count as usize;
    if count_u > table_space / stride_u {
        #[cfg(verus_keep_ghost)]
        proof! {
            assert((count_u as int) * (stride_u as int) > table_space as int) by (nonlinear_arith)
                requires stride_u >= 1, count_u > table_space / stride_u;
        }
        h.err = TLK_ERR_BAD_LAYOUT;
        return h;
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((count_u as int) * (stride_u as int) <= table_space as int) by (nonlinear_arith)
            requires stride_u >= 1, count_u <= table_space / stride_u;
    }

    h.ok = 1;
    h.err = TLK_OK;
    h.is_v30 = is_v30;
    h.language_id = language_id;
    h.string_count = string_count;
    h.entries_offset = entries_offset;
    h.entry_stride = entry_stride;
    h
}

impl TlkHeader {
    /// Parse and validate a BioWare TLK header from `raw`.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn parse(raw: &[u8]) -> TlkHeader {
        parse_tlk_header(raw)
    }
}

/// Read entry `index` from a validated TLK image without arithmetic overflow.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        tlk_header_wf(h, raw.len()),
    ensures
        (index < h.string_count) <==> (r.ok == 1u8),
        r.ok == 1u8 ==> ({
            let off = (TLK_HEADER_BYTES as int) + (index as int) * (h.entry_stride as int);
            off + (h.entry_stride as int) <= (h.entries_offset as int)
                && r.sound_resref_off as int == off + 4
                && r.sound_resref_off + TLK_SOUND_RESREF_BYTES <= raw.len()
                && r.flags == spec_u32_le(raw@, off)
                && r.volume_variance == spec_u32_le(raw@, off + 20)
                && r.pitch_variance == spec_u32_le(raw@, off + 24)
                && r.offset_to_string == spec_u32_le(raw@, off + 28)
                && r.string_size == spec_u32_le(raw@, off + 32)
                && r.sound_length_bits == (if h.is_v30 == 1u8 { spec_u32_le(raw@, off + 36) } else { 0u32 })
        }),
))]
pub fn parse_tlk_entry(raw: &[u8], h: &TlkHeader, index: u32) -> TlkEntry {
    if index >= h.string_count {
        return TlkEntry {
            ok: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
            flags: 0,
            volume_variance: 0,
            pitch_variance: 0,
            offset_to_string: 0,
            string_size: 0,
            sound_length_bits: 0,
            sound_resref_off: 0,
        };
    }

    let idx_u = index as usize;
    let stride_u = h.entry_stride as usize;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(
            (idx_u as int) * (stride_u as int) + (stride_u as int)
                <= (h.string_count as int) * (stride_u as int)
        ) by (nonlinear_arith)
            requires
                idx_u < h.string_count as usize,
                stride_u == TLK_ENTRY_V30_BYTES || stride_u == TLK_ENTRY_LEGACY_BYTES;
    }

    let off = TLK_HEADER_BYTES + idx_u * stride_u;
    let flags = read_u32_le(raw, off);
    let sound_resref_off = off + 4;
    let volume_variance = read_u32_le(raw, off + 20);
    let pitch_variance = read_u32_le(raw, off + 24);
    let offset_to_string = read_u32_le(raw, off + 28);
    let string_size = read_u32_le(raw, off + 32);
    let sound_length_bits = if h.is_v30 == 1 {
        read_u32_le(raw, off + 36)
    } else {
        0
    };

    TlkEntry {
        ok: 1,
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
        flags,
        volume_variance,
        pitch_variance,
        offset_to_string,
        string_size,
        sound_length_bits,
        sound_resref_off,
    }
}

/// Compute and bounds-check the string byte span `entries_offset + offset_to_string .. + string_size`
/// using subtraction-guarded arithmetic with zero `u32`/`u64`/`usize` wraparound.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        tlk_header_wf(h, file_len),
    ensures
        (r.ok == 1u8) <==> (
            string_size <= MAX_TLK_STRING_BYTES
            && (h.entries_offset as int) + (offset_to_string as int) + (string_size as int) <= file_len as int
        ),
        r.ok == 1u8 ==> (
            r.start == (h.entries_offset as usize) + (offset_to_string as usize)
            && r.len == string_size as usize
            && r.start + r.len <= file_len
            && r.len <= MAX_TLK_STRING_BYTES as usize
        ),
))]
pub fn tlk_string_span(
    h: &TlkHeader,
    file_len: usize,
    offset_to_string: u32,
    string_size: u32,
) -> TlkSpan {
    if string_size > MAX_TLK_STRING_BYTES {
        return TlkSpan {
            ok: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
            start: 0,
            len: 0,
        };
    }
    let base = h.entries_offset as usize;
    let rem_after_base = file_len - base;
    let rel = offset_to_string as usize;
    if rel > rem_after_base {
        return TlkSpan {
            ok: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
            start: 0,
            len: 0,
        };
    }
    let start = base + rel;
    let rem_after_start = rem_after_base - rel;
    let len = string_size as usize;
    if len > rem_after_start {
        return TlkSpan {
            ok: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
            start: 0,
            len: 0,
        };
    }
    TlkSpan {
        ok: 1,
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
        start,
        len,
    }
}

impl TlkEntry {
    /// Validate this entry's text byte span against `h` and `file_len`.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            tlk_header_wf(h, file_len),
        ensures
            (r.ok == 1u8) <==> (
                self.string_size <= MAX_TLK_STRING_BYTES
                && (h.entries_offset as int) + (self.offset_to_string as int) + (self.string_size as int) <= file_len as int
            ),
            r.ok == 1u8 ==> (
                r.start == (h.entries_offset as usize) + (self.offset_to_string as usize)
                && r.len == self.string_size as usize
                && r.start + r.len <= file_len
            ),
    ))]
    pub fn string_span(&self, h: &TlkHeader, file_len: usize) -> TlkSpan {
        tlk_string_span(h, file_len, self.offset_to_string, self.string_size)
    }

    /// Decode `sound_length_bits` as IEEE-754 `f32`, or `0.0` if `TLK_FLAG_SOUND_LENGTH` is unset.
    #[inline]
    #[cfg_attr(verus_keep_ghost, verifier::external_body)]
    pub fn sound_length(&self) -> f32 {
        if (self.flags & TLK_FLAG_SOUND_LENGTH) != 0 {
            f32::from_bits(self.sound_length_bits)
        } else {
            0.0
        }
    }
}

/// Fast single-pass scan returning `true` iff `bytes` contains at least one `'<'` token introducer.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (exists|i: int| 0 <= i < bytes@.len() && bytes@[i] == b'<'),
))]
pub fn needs_token_parse(bytes: &[u8]) -> bool {
    let n = bytes.len();
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n == bytes@.len(),
                forall|k: int| 0 <= k < i as int ==> bytes@[k] != b'<',
            ]);
            verus_builtin::decreases(n - i);
        });
        if bytes[i] == b'<' {
            #[cfg(verus_keep_ghost)]
            proof! {
                assert(0 <= i as int && (i as int) < bytes@.len() && bytes@[i as int] == b'<');
            }
            return true;
        }
        i = i + 1;
    }
    false
}

/// Advance one segment through `bytes` starting at `pos`:
/// - `<<` -> `SEG_ESCAPED_LT` emitting a single `'<'` and advancing by 2
/// - `<...>` -> `SEG_TOKEN` covering the full bracketed token
/// - literal text (including an unterminated trailing `<`) -> `SEG_LITERAL`
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        pos < bytes.len(),
    ensures
        spec_token_segment_wf(bytes@, pos as int, r),
))]
pub fn scan_next_token_segment(bytes: &[u8], pos: usize) -> TokenSegment {
    let n = bytes.len();
    if bytes[pos] == b'<' {
        if pos + 1 < n && bytes[pos + 1] == b'<' {
            return TokenSegment {
                kind: SEG_ESCAPED_LT,
                _pad0: 0,
                _pad1: 0,
                _pad2: 0,
                start: pos,
                end: pos + 1,
                next_pos: pos + 2,
            };
        }
        let mut j = pos + 1;
        while j < n && bytes[j] != b'>' {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    pos < j && j <= n,
                    n == bytes@.len(),
                    forall|k: int| pos < k < j as int ==> bytes@[k] != b'>',
                ]);
                verus_builtin::decreases(n - j);
            });
            j = j + 1;
        }
        if j < n && bytes[j] == b'>' {
            #[cfg(verus_keep_ghost)]
            proof! {
                assert(pos < j as int && (j as int) < bytes@.len() && bytes@[j as int] == b'>');
            }
            return TokenSegment {
                kind: SEG_TOKEN,
                _pad0: 0,
                _pad1: 0,
                _pad2: 0,
                start: pos,
                end: j + 1,
                next_pos: j + 1,
            };
        }
        return TokenSegment {
            kind: SEG_LITERAL,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
            start: pos,
            end: n,
            next_pos: n,
        };
    }

    let mut j = pos + 1;
    while j < n && bytes[j] != b'<' {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                pos < j && j <= n,
                n == bytes@.len(),
                forall|k: int| pos <= k < j as int ==> bytes@[k] != b'<',
            ]);
            verus_builtin::decreases(n - j);
        });
        j = j + 1;
    }
    TokenSegment {
        kind: SEG_LITERAL,
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
        start: pos,
        end: j,
        next_pos: j,
    }
}

/// Partition `bytes` in a single linear pass into literal runs, escaped `<<` markers, and `<Token>` spans.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
    ensures
        out@.len() <= bytes@.len(),
        (out@.len() == 0) <==> (bytes@.len() == 0),
        out@.len() > 0 ==> (
            out@[0].start == 0
            && out@[out@.len() - 1].next_pos == bytes@.len()
        ),
        forall|k: int| 0 <= k < out@.len() ==> (
            spec_token_segment_wf(bytes@, (#[trigger] out@[k]).start as int, out@[k])
        ),
        forall|k: int| 0 <= k < out@.len() - 1 ==> (
            (#[trigger] out@[k]).next_pos == out@[k + 1].start
        ),
))]
pub fn plan_token_segments(bytes: &[u8]) -> Vec<TokenSegment> {
    let n = bytes.len();
    let mut out: Vec<TokenSegment> = Vec::new();
    let mut pos: usize = 0;
    while pos < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                pos <= n,
                n == bytes@.len(),
                out@.len() <= pos,
                (out@.len() == 0) <==> (pos == 0),
                out@.len() > 0 ==> (
                    out@[0].start == 0
                    && out@[out@.len() - 1].next_pos == pos
                ),
                forall|k: int| 0 <= k < out@.len() ==> (
                    spec_token_segment_wf(bytes@, (#[trigger] out@[k]).start as int, out@[k])
                ),
                forall|k: int| 0 <= k < out@.len() - 1 ==> (
                    (#[trigger] out@[k]).next_pos == out@[k + 1].start
                ),
            ]);
            verus_builtin::decreases(n - pos);
        });
        let seg = scan_next_token_segment(bytes, pos);
        out.push(seg);
        pos = seg.next_pos;
        #[cfg(verus_keep_ghost)]
        proof! {
            let m = out@.len();
            assert(out@[m - 1] == seg);
            assert(out@[m - 1].next_pos == pos);
            if m == 1 {
                assert(out@[0].start == 0);
            } else {
                assert(out@[m - 2].next_pos == out@[m - 1].start);
            }
        }
    }
    out
}

/// Token resolution directive for [`expand_tokens_single_buf`].
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum TokenAction<'a> {
    /// Substitute the token with the given replacement bytes.
    Replace(&'a [u8]),
    /// Keep the original `<Token>` bytes verbatim.
    KeepLiteral,
    /// Suppress output starting at this token (mirrors `m_bRemove = 1`).
    SuppressOn,
    /// Resume output after this token (mirrors `m_bRemove = 0`).
    SuppressOff,
}

/// Single-buffer streaming O(N + output_len) token expansion avoiding repeated quadratic
/// concatenation and avoiding upfront `Vec<TokenSegment>` materialization.
///
/// Streams directly over [`scan_next_token_segment`] and aborts immediately when output
/// would exceed `max_out`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn expand_tokens_single_buf<'a, F>(
    bytes: &[u8],
    max_out: usize,
    mut resolve: F,
) -> Option<Vec<u8>>
where
    F: FnMut(&[u8]) -> TokenAction<'a>,
{
    let n = bytes.len();
    let mut out = Vec::new();
    let mut suppress = false;
    let mut pos = 0usize;

    while pos < n {
        let seg = scan_next_token_segment(bytes, pos);
        pos = seg.next_pos;
        match seg.kind {
            SEG_LITERAL => {
                if !suppress {
                    let piece = &bytes[seg.start..seg.end];
                    if piece.len() > max_out.saturating_sub(out.len()) {
                        return None;
                    }
                    if out.is_empty() && seg.end == n {
                        out.reserve_exact(piece.len());
                    }
                    out.extend_from_slice(piece);
                }
            }
            SEG_ESCAPED_LT => {
                if !suppress {
                    if out.len() >= max_out {
                        return None;
                    }
                    out.push(b'<');
                }
            }
            SEG_TOKEN => {
                let tok = &bytes[seg.start..seg.end];
                match resolve(tok) {
                    TokenAction::Replace(rep) => {
                        if !suppress {
                            if rep.len() > max_out.saturating_sub(out.len()) {
                                return None;
                            }
                            out.extend_from_slice(rep);
                        }
                    }
                    TokenAction::KeepLiteral => {
                        if !suppress {
                            if tok.len() > max_out.saturating_sub(out.len()) {
                                return None;
                            }
                            out.extend_from_slice(tok);
                        }
                    }
                    TokenAction::SuppressOn => {
                        suppress = true;
                    }
                    TokenAction::SuppressOff => {
                        suppress = false;
                    }
                }
            }
            _ => {}
        }
    }
    Some(out)
}

/// Borrowed result of looking up one entry inside a cached [`TlkImage`].
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct TlkRecord<'a> {
    pub flags: u32,
    pub text: &'a [u8],
    pub sound_resref: &'a [u8],
    pub sound_length: f32,
    pub needs_parse: bool,
}

/// Outcome of looking up an index in a single [`TlkImage`].
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum TlkLookup<'a> {
    Found(TlkRecord<'a>),
    OutOfRange,
    BadSpan,
}

/// Outcome of resolving an index across `(male, female)` tables with bounded 1-step gender fallback.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum TlkPairLookup<'a> {
    Found {
        record: TlkRecord<'a>,
        fell_back_to_male: bool,
    },
    MissingTable,
    OutOfRange {
        fell_back_to_male: bool,
    },
    BadSpan,
    InvalidGender,
}

/// Owned in-memory `.tlk` image with a pre-validated header for zero-I/O lookups.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[derive(Clone, Debug)]
pub struct TlkImage {
    data: Vec<u8>,
    header: TlkHeader,
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
impl TlkImage {
    /// Validate and adopt a `.tlk` byte buffer. Returns `None` if header/table bounds fail.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn from_bytes(data: Vec<u8>) -> Option<Self> {
        let header = parse_tlk_header(&data);
        if header.ok != 1 {
            return None;
        }
        Some(Self { data, header })
    }

    #[inline]
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn header(&self) -> &TlkHeader {
        &self.header
    }

    #[inline]
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn string_count(&self) -> u32 {
        self.header.string_count
    }

    #[inline]
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn len_bytes(&self) -> usize {
        self.data.len()
    }

    /// Look up local entry `index` inside this TLK image.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn lookup(&self, index: u32) -> TlkLookup<'_> {
        let entry = parse_tlk_entry(&self.data, &self.header, index);
        if entry.ok != 1 {
            return TlkLookup::OutOfRange;
        }

        let sound_resref = if (entry.flags & TLK_FLAG_SOUND) != 0 {
            &self.data[entry.sound_resref_off..entry.sound_resref_off + TLK_SOUND_RESREF_BYTES]
        } else {
            &[]
        };
        let sound_length = entry.sound_length();

        if (entry.flags & TLK_FLAG_TEXT) == 0 {
            return TlkLookup::Found(TlkRecord {
                flags: entry.flags,
                text: &[],
                sound_resref,
                sound_length,
                needs_parse: false,
            });
        }
        if entry.string_size == 0 {
            return TlkLookup::BadSpan;
        }

        let span = entry.string_span(&self.header, self.data.len());
        if span.ok != 1 {
            return TlkLookup::BadSpan;
        }
        let text = &self.data[span.start..span.start + span.len];
        let needs_parse = needs_token_parse(text);
        TlkLookup::Found(TlkRecord {
            flags: entry.flags,
            text,
            sound_resref,
            sound_length,
            needs_parse,
        })
    }
}

/// Resolve `index` across optional `(male, female)` TLK images with strictly bounded fallback
/// (`female -> male`, at most 2 probes, never recursive).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn resolve_tlk_pair<'a>(
    male: Option<&'a TlkImage>,
    female: Option<&'a TlkImage>,
    gender: u8,
    index: u32,
) -> TlkPairLookup<'a> {
    let plan = plan_gender_lookup(gender);
    if plan.invalid_gender != 0 {
        return TlkPairLookup::InvalidGender;
    }

    let primary = if plan.first_gender == GENDER_FEMALE {
        female
    } else {
        male
    };

    if let Some(img) = primary {
        match img.lookup(index) {
            TlkLookup::Found(record) => {
                return TlkPairLookup::Found {
                    record,
                    fell_back_to_male: false,
                };
            }
            TlkLookup::BadSpan => return TlkPairLookup::BadSpan,
            TlkLookup::OutOfRange => {
                if plan.fallback_to_male == 0 {
                    return TlkPairLookup::OutOfRange {
                        fell_back_to_male: false,
                    };
                }
            }
        }
    } else {
        return TlkPairLookup::MissingTable;
    }

    // Single bounded fallback step from female -> male.
    match male {
        Some(img) => match img.lookup(index) {
            TlkLookup::Found(record) => TlkPairLookup::Found {
                record,
                fell_back_to_male: true,
            },
            TlkLookup::OutOfRange => TlkPairLookup::OutOfRange {
                fell_back_to_male: true,
            },
            TlkLookup::BadSpan => TlkPairLookup::BadSpan,
        },
        None => TlkPairLookup::MissingTable,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    fn build_tlk_v30(entries: &[(u32, &[u8], &[u8], f32)]) -> Vec<u8> {
        let count = entries.len() as u32;
        let entries_offset = (TLK_HEADER_BYTES + entries.len() * TLK_ENTRY_V30_BYTES) as u32;
        let mut strings = Vec::new();
        let mut raw = Vec::new();
        raw.extend_from_slice(b"TLK V3.0");
        raw.extend_from_slice(&0u32.to_le_bytes()); // language_id
        raw.extend_from_slice(&count.to_le_bytes());
        raw.extend_from_slice(&entries_offset.to_le_bytes());

        for &(flags, text, sound, snd_len) in entries {
            let rel_off = strings.len() as u32;
            let sz = text.len() as u32;
            strings.extend_from_slice(text);

            raw.extend_from_slice(&flags.to_le_bytes());
            let mut sbuf = [0u8; 16];
            let slen = sound.len().min(16);
            sbuf[..slen].copy_from_slice(&sound[..slen]);
            raw.extend_from_slice(&sbuf);
            raw.extend_from_slice(&0u32.to_le_bytes()); // volume variance
            raw.extend_from_slice(&0u32.to_le_bytes()); // pitch variance
            raw.extend_from_slice(&rel_off.to_le_bytes());
            raw.extend_from_slice(&sz.to_le_bytes());
            raw.extend_from_slice(&snd_len.to_bits().to_le_bytes());
        }
        raw.extend_from_slice(&strings);
        raw
    }

    #[test]
    fn split_strref_handles_invalid_base_and_custom() {
        let inv = split_strref(STRREF_INVALID);
        assert_eq!(inv.invalid, 1);
        assert_eq!(inv.is_custom, 0);
        assert_eq!(inv.index, 0);

        let base = split_strref(42);
        assert_eq!(base.invalid, 0);
        assert_eq!(base.is_custom, 0);
        assert_eq!(base.index, 42);

        let custom = split_strref(CUSTOM_TLK_BIT | 0x0012_3456);
        assert_eq!(custom.invalid, 0);
        assert_eq!(custom.is_custom, 1);
        assert_eq!(custom.index, 0x0012_3456);
        assert!(custom.index < CUSTOM_TLK_BIT);

        let high_custom = split_strref(0x0300_0007);
        assert_eq!(high_custom.invalid, 0);
        assert_eq!(high_custom.is_custom, 1);
        assert_eq!(high_custom.index, 7);
    }

    #[test]
    fn parse_and_lookup_v30_image() {
        let raw = build_tlk_v30(&[
            (TLK_FLAG_TEXT, b"Plain dialog line", b"", 0.0),
            (
                TLK_FLAG_TEXT | TLK_FLAG_SOUND | TLK_FLAG_SOUND_LENGTH,
                b"Hello <FirstName>!",
                b"vo_greet01",
                2.5,
            ),
            (TLK_FLAG_SOUND, b"", b"snd_only", 0.0),
        ]);
        let img = TlkImage::from_bytes(raw).expect("valid TLK");
        assert_eq!(img.string_count(), 3);

        let TlkLookup::Found(r0) = img.lookup(0) else {
            panic!("entry 0 missing");
        };
        assert_eq!(r0.text, b"Plain dialog line");
        assert!(!r0.needs_parse);
        assert!(r0.sound_resref.is_empty());
        assert_eq!(r0.sound_length, 0.0);

        let TlkLookup::Found(r1) = img.lookup(1) else {
            panic!("entry 1 missing");
        };
        assert_eq!(r1.text, b"Hello <FirstName>!");
        assert!(r1.needs_parse);
        assert_eq!(&r1.sound_resref[..10], b"vo_greet01");
        assert_eq!(r1.sound_length, 2.5);

        let TlkLookup::Found(r2) = img.lookup(2) else {
            panic!("entry 2 missing");
        };
        assert!(r2.text.is_empty());
        assert!(!r2.needs_parse);
        assert_eq!(&r2.sound_resref[..8], b"snd_only");

        assert_eq!(img.lookup(3), TlkLookup::OutOfRange);
    }

    #[test]
    fn rejects_wrapped_header_and_string_spans() {
        // Entry table count that would overflow u32 when multiplied by 40
        let mut bad_hdr = vec![0u8; 64];
        bad_hdr[..8].copy_from_slice(b"TLK V3.0");
        bad_hdr[12..16].copy_from_slice(&0x0666_6667u32.to_le_bytes());
        bad_hdr[16..20].copy_from_slice(&20u32.to_le_bytes());
        assert_eq!(parse_tlk_header(&bad_hdr).ok, 0);

        // Valid header, but entry string offset + size wraps u32
        let mut raw = build_tlk_v30(&[(TLK_FLAG_TEXT, b"abc", b"", 0.0)]);
        let h = parse_tlk_header(&raw);
        assert_eq!(h.ok, 1);
        assert_eq!(tlk_string_span(&h, raw.len(), u32::MAX - 4, 16).ok, 0);
        assert_eq!(tlk_string_span(&h, raw.len(), 0, u32::MAX).ok, 0);
        assert_eq!(tlk_string_span(&h, raw.len(), 0, MAX_TLK_STRING_BYTES + 1).ok, 0);

        // Corrupt entry offset inside image bytes -> BadSpan
        let entry_str_off_pos = TLK_HEADER_BYTES + 28;
        raw[entry_str_off_pos..entry_str_off_pos + 4]
            .copy_from_slice(&(u32::MAX - 2).to_le_bytes());
        let img = TlkImage::from_bytes(raw).expect("header still valid");
        assert_eq!(img.lookup(0), TlkLookup::BadSpan);
    }

    #[test]
    fn gender_fallback_is_bounded_female_to_male() {
        let male = TlkImage::from_bytes(build_tlk_v30(&[
            (TLK_FLAG_TEXT, b"Male0", b"", 0.0),
            (TLK_FLAG_TEXT, b"Male1", b"", 0.0),
        ]))
        .unwrap();
        let female = TlkImage::from_bytes(build_tlk_v30(&[(TLK_FLAG_TEXT, b"Female0", b"", 0.0)]))
            .unwrap();

        match resolve_tlk_pair(Some(&male), Some(&female), GENDER_FEMALE, 0) {
            TlkPairLookup::Found {
                record,
                fell_back_to_male,
            } => {
                assert_eq!(record.text, b"Female0");
                assert!(!fell_back_to_male);
            }
            other => panic!("unexpected: {other:?}"),
        }

        match resolve_tlk_pair(Some(&male), Some(&female), GENDER_FEMALE, 1) {
            TlkPairLookup::Found {
                record,
                fell_back_to_male,
            } => {
                assert_eq!(record.text, b"Male1");
                assert!(fell_back_to_male);
            }
            other => panic!("unexpected: {other:?}"),
        }

        assert_eq!(
            resolve_tlk_pair(Some(&male), Some(&female), 2, 0),
            TlkPairLookup::InvalidGender
        );
    }

    #[test]
    fn token_scanner_and_single_buf_expansion() {
        assert!(!needs_token_parse(b""));
        assert!(!needs_token_parse(b"Normal string without angle bracket"));
        assert!(needs_token_parse(b"Hello <FirstName>"));
        assert!(needs_token_parse(b"Escaped << bracket"));

        let expanded = expand_tokens_single_buf(
            b"Hi << <FirstName>!<Drop>hidden<EndDrop> <Unknown><unterminated",
            256,
            |tok| match tok {
                b"<FirstName>" => TokenAction::Replace(b"Aribeth"),
                b"<Drop>" => TokenAction::SuppressOn,
                b"<EndDrop>" => TokenAction::SuppressOff,
                _ => TokenAction::KeepLiteral,
            },
        )
        .expect("fits cap");
        assert_eq!(expanded, b"Hi < Aribeth! <Unknown><unterminated");

        // Cap enforcement stops expansion cleanly
        let capped = expand_tokens_single_buf(b"<A><A><A>", 4, |_| TokenAction::Replace(b"12345"));
        assert!(capped.is_none());
    }
}

#[cfg(test)]
mod edge_case_tests {
    use super::*;

    fn build_tlk_raw(magic: &[u8; 8], entries: &[(u32, &[u8], &[u8], f32)]) -> Vec<u8> {
        let is_v30 = &magic[4..8] == b"V3.0";
        let stride = if is_v30 {
            TLK_ENTRY_V30_BYTES
        } else {
            TLK_ENTRY_LEGACY_BYTES
        };
        let count = entries.len() as u32;
        let entries_offset = (TLK_HEADER_BYTES + entries.len() * stride) as u32;
        let mut strings = Vec::new();
        let mut raw = Vec::new();
        raw.extend_from_slice(magic);
        raw.extend_from_slice(&0u32.to_le_bytes()); // language_id
        raw.extend_from_slice(&count.to_le_bytes());
        raw.extend_from_slice(&entries_offset.to_le_bytes());

        for &(flags, text, sound, snd_len) in entries {
            let rel_off = strings.len() as u32;
            let sz = text.len() as u32;
            strings.extend_from_slice(text);

            raw.extend_from_slice(&flags.to_le_bytes());
            let mut sbuf = [0u8; 16];
            let slen = sound.len().min(16);
            sbuf[..slen].copy_from_slice(&sound[..slen]);
            raw.extend_from_slice(&sbuf);
            raw.extend_from_slice(&0u32.to_le_bytes()); // volume variance
            raw.extend_from_slice(&0u32.to_le_bytes()); // pitch variance
            raw.extend_from_slice(&rel_off.to_le_bytes());
            raw.extend_from_slice(&sz.to_le_bytes());
            if is_v30 {
                raw.extend_from_slice(&snd_len.to_bits().to_le_bytes());
            }
        }
        raw.extend_from_slice(&strings);
        raw
    }

    #[test]
    fn flag_text_with_zero_size_returns_bad_span_without_male_fallback() {
        let male = TlkImage::from_bytes(build_tlk_raw(
            b"TLK V3.0",
            &[(TLK_FLAG_TEXT, b"MaleFallback", b"", 0.0)],
        ))
        .unwrap();
        let female = TlkImage::from_bytes(build_tlk_raw(
            b"TLK V3.0",
            &[(TLK_FLAG_TEXT | TLK_FLAG_SOUND, b"", b"vo_empty", 1.25)],
        ))
        .unwrap();

        assert_eq!(female.lookup(0), TlkLookup::BadSpan);
        // Must return BadSpan without falling back to male, matching engine failure path.
        assert_eq!(
            resolve_tlk_pair(Some(&male), Some(&female), GENDER_FEMALE, 0),
            TlkPairLookup::BadSpan
        );
    }

    #[test]
    fn missing_female_table_returns_missing_table_without_male_fallback() {
        let male = TlkImage::from_bytes(build_tlk_raw(
            b"TLK V3.0",
            &[(TLK_FLAG_TEXT, b"MaleOnly", b"", 0.0)],
        ))
        .unwrap();
        assert_eq!(
            resolve_tlk_pair(Some(&male), None, GENDER_FEMALE, 0),
            TlkPairLookup::MissingTable
        );
        assert_eq!(
            resolve_tlk_pair(None, None, GENDER_MALE, 0),
            TlkPairLookup::MissingTable
        );
    }

    #[test]
    fn sound_only_and_sound_length_flag_semantics() {
        let raw = build_tlk_raw(
            b"TLK V3.0",
            &[
                // No TLK_FLAG_TEXT, has sound + sound length -> Found with empty text and sound.
                (TLK_FLAG_SOUND | TLK_FLAG_SOUND_LENGTH, b"", b"vo_sfx", 3.5),
                // TLK_FLAG_SOUND_LENGTH unset even though raw float bytes are non-zero -> 0.0.
                (TLK_FLAG_TEXT | TLK_FLAG_SOUND, b"Hello", b"vo_hello", 9.25),
            ],
        );
        let img = TlkImage::from_bytes(raw).unwrap();
        let TlkLookup::Found(r0) = img.lookup(0) else {
            panic!("entry 0 missing");
        };
        assert!(r0.text.is_empty());
        assert!(!r0.needs_parse);
        assert_eq!(&r0.sound_resref[..6], b"vo_sfx");
        assert_eq!(r0.sound_length, 3.5);

        let TlkLookup::Found(r1) = img.lookup(1) else {
            panic!("entry 1 missing");
        };
        assert_eq!(r1.text, b"Hello");
        assert_eq!(r1.sound_length, 0.0);
    }

    #[test]
    fn legacy_36_byte_tlk_entries_parse_correctly() {
        let raw = build_tlk_raw(
            b"TLK V2.0",
            &[
                (TLK_FLAG_TEXT, b"FirstLegacy", b"", 0.0),
                (
                    TLK_FLAG_TEXT | TLK_FLAG_SOUND | TLK_FLAG_SOUND_LENGTH,
                    b"Second<Tag>",
                    b"legacy_vo",
                    0.0,
                ),
            ],
        );
        let h = parse_tlk_header(&raw);
        assert_eq!(h.ok, 1);
        assert_eq!(h.is_v30, 0);
        assert_eq!(h.entry_stride, TLK_ENTRY_LEGACY_BYTES as u32);

        let img = TlkImage::from_bytes(raw).expect("valid legacy TLK");
        let TlkLookup::Found(r0) = img.lookup(0) else {
            panic!("legacy entry 0 missing");
        };
        assert_eq!(r0.text, b"FirstLegacy");
        assert_eq!(r0.sound_length, 0.0);

        let TlkLookup::Found(r1) = img.lookup(1) else {
            panic!("legacy entry 1 missing");
        };
        assert_eq!(r1.text, b"Second<Tag>");
        assert!(r1.needs_parse);
        assert_eq!(&r1.sound_resref[..9], b"legacy_vo");
        assert_eq!(r1.sound_length, 0.0);
    }

    #[test]
    fn strref_and_header_boundary_validation() {
        // StrRef boundary values around bit 24 (0x0100_0000) and STRREF_INVALID.
        assert_eq!(split_strref(0).is_custom, 0);
        assert_eq!(split_strref(0).index, 0);
        assert_eq!(split_strref(0x00FF_FFFF).is_custom, 0);
        assert_eq!(split_strref(0x00FF_FFFF).index, 0x00FF_FFFF);
        assert_eq!(split_strref(0x0100_0000).is_custom, 1);
        assert_eq!(split_strref(0x0100_0000).index, 0);
        assert_eq!(split_strref(0x01FF_FFFF).is_custom, 1);
        assert_eq!(split_strref(0x01FF_FFFF).index, 0x00FF_FFFF);
        assert_eq!(split_strref(0x0200_0000).is_custom, 0);
        assert_eq!(split_strref(0x0200_0000).index, 0x0200_0000);
        assert_eq!(split_strref(0xFFFF_FFFE).invalid, 0);
        assert_eq!(split_strref(0xFFFF_FFFE).is_custom, 1);
        assert_eq!(split_strref(0xFFFF_FFFE).index, 0x00FF_FFFE);
        assert_eq!(split_strref(STRREF_INVALID).invalid, 1);

        // Gender plan exhaustive boundaries.
        assert_eq!(plan_gender_lookup(0).invalid_gender, 0);
        assert_eq!(plan_gender_lookup(1).fallback_to_male, 1);
        assert_eq!(plan_gender_lookup(2).invalid_gender, 1);
        assert_eq!(plan_gender_lookup(u8::MAX).invalid_gender, 1);

        // Header truncated / bad magic / entries_offset past EOF.
        assert_eq!(parse_tlk_header(&[]).err, TLK_ERR_TRUNCATED);
        assert_eq!(parse_tlk_header(&[0u8; 19]).err, TLK_ERR_TRUNCATED);
        let mut bad_magic = [0u8; 20];
        bad_magic[..8].copy_from_slice(b"GFF V3.2");
        assert_eq!(parse_tlk_header(&bad_magic).err, TLK_ERR_BAD_MAGIC);

        let mut past_eof = [0u8; 20];
        past_eof[..8].copy_from_slice(b"TLK V3.0");
        past_eof[16..20].copy_from_slice(&21u32.to_le_bytes());
        assert_eq!(parse_tlk_header(&past_eof).err, TLK_ERR_BAD_LAYOUT);
    }

    #[test]
    fn token_scanner_and_expander_boundary_cases() {
        // Embedded NUL before '<' still marks needs_token_parse.
        assert!(needs_token_parse(b"abc\0<FirstName>"));
        // Consecutive escaped '<<' pairs and trailing bare '<'.
        let out = expand_tokens_single_buf(b"<<<<<", 16, |_| TokenAction::KeepLiteral)
            .expect("fits");
        assert_eq!(out, b"<<<");

        // Exact max_out boundary: fits at exact length, returns None at length - 1.
        let exact = expand_tokens_single_buf(b"<X>!", 5, |_| TokenAction::Replace(b"1234"));
        assert_eq!(exact.as_deref(), Some(b"1234!".as_slice()));
        let too_small = expand_tokens_single_buf(b"<X>!", 4, |_| TokenAction::Replace(b"1234"));
        assert!(too_small.is_none());

        // Plain no-token string exceeding max_out returns None.
        assert!(expand_tokens_single_buf(b"12345", 4, |_| TokenAction::KeepLiteral).is_none());
        assert_eq!(
            expand_tokens_single_buf(b"1234", 4, |_| TokenAction::KeepLiteral).as_deref(),
            Some(b"1234".as_slice())
        );

        // SuppressOn drops escaped '<<', replacements, and trailing unterminated '<'.
        let suppressed = expand_tokens_single_buf(b"a<OFF><<b<X>c<unterm", 32, |tok| match tok {
            b"<OFF>" => TokenAction::SuppressOn,
            b"<X>" => TokenAction::Replace(b"NO"),
            _ => TokenAction::KeepLiteral,
        })
        .unwrap();
        assert_eq!(suppressed, b"a");
    }

    /// Clean-room character-by-character token-expansion oracle (does not call `scan_next_token_segment`).
    fn oracle_expand_char_by_char<'a, F>(
        bytes: &[u8],
        max_out: usize,
        mut resolve: F,
    ) -> Option<Vec<u8>>
    where
        F: FnMut(&[u8]) -> TokenAction<'a>,
    {
        let mut out = Vec::new();
        let mut suppress = false;
        let mut i = 0usize;
        while i < bytes.len() {
            if bytes[i] == b'<' {
                if i + 1 < bytes.len() && bytes[i + 1] == b'<' {
                    if !suppress {
                        if out.len() >= max_out {
                            return None;
                        }
                        out.push(b'<');
                    }
                    i += 2;
                    continue;
                }
                if let Some(rel_gt) = bytes[i + 1..].iter().position(|&b| b == b'>') {
                    let end = i + 1 + rel_gt + 1;
                    let tok = &bytes[i..end];
                    match resolve(tok) {
                        TokenAction::Replace(rep) => {
                            if !suppress {
                                if rep.len() > max_out.saturating_sub(out.len()) {
                                    return None;
                                }
                                out.extend_from_slice(rep);
                            }
                        }
                        TokenAction::KeepLiteral => {
                            if !suppress {
                                if tok.len() > max_out.saturating_sub(out.len()) {
                                    return None;
                                }
                                out.extend_from_slice(tok);
                            }
                        }
                        TokenAction::SuppressOn => suppress = true,
                        TokenAction::SuppressOff => suppress = false,
                    }
                    i = end;
                } else {
                    if !suppress {
                        let tail = &bytes[i..];
                        if tail.len() > max_out.saturating_sub(out.len()) {
                            return None;
                        }
                        out.extend_from_slice(tail);
                    }
                    break;
                }
            } else {
                if !suppress {
                    if out.len() >= max_out {
                        return None;
                    }
                    out.push(bytes[i]);
                }
                i += 1;
            }
        }
        Some(out)
    }

    #[test]
    fn token_expansion_fuzz_matches_independent_char_oracle() {
        let resolver = |tok: &[u8]| match tok {
            b"<T>" => TokenAction::Replace(b"REPLACED"),
            b"<>" => TokenAction::Replace(b"!"),
            b"<a<T>" => TokenAction::Replace(b"[NESTED]"),
            b"<ON>" => TokenAction::SuppressOn,
            b"<OFF>" => TokenAction::SuppressOff,
            _ => TokenAction::KeepLiteral,
        };

        // Explicit tricky grammar cases tested across EVERY max_out in 0..=64.
        let explicit: &[&[u8]] = &[
            b"",
            b"<",
            b">",
            b"<<",
            b"<<<",
            b"<<<<",
            b"<>",
            b"<T>",
            b"<a<T>",
            b"<<T>",
            b"<<<T>",
            b"<ON>drop<T><<drop<OFF>keep<T>",
            b"pre\0<T>\0<<\0<unclosed",
            b"<ON>12345678901234567890<OFF>",
            b"<a<T>><><OFF>x<ON>y",
        ];
        for &input in explicit {
            // Also verify `plan_token_segments` exact partition coverage.
            let plan = plan_token_segments(input);
            assert_eq!(plan.is_empty(), input.is_empty());
            assert!(plan.len() <= input.len());
            if !plan.is_empty() {
                assert_eq!(plan[0].start, 0);
                assert_eq!(plan.last().unwrap().next_pos, input.len());
                for w in plan.windows(2) {
                    assert_eq!(w[0].next_pos, w[1].start);
                }
            }
            for max_out in 0..=64usize {
                let got = expand_tokens_single_buf(input, max_out, resolver);
                let exp = oracle_expand_char_by_char(input, max_out, resolver);
                assert_eq!(got, exp, "explicit input={input:?} max_out={max_out}");
            }
        }

        // Deterministic PRNG fuzz combining grammar fragments across max_out in 0..=64.
        let frags: &[&[u8]] = &[
            b"<",
            b">",
            b"<<",
            b"<<<",
            b"<>",
            b"<T>",
            b"<a<T>",
            b"<ON>",
            b"<OFF>",
            b"<UNK>",
            b"x",
            b"\0",
            b"ab",
        ];
        let mut state: u64 = 0xA5A5_1234_5678_9ABDu64;
        let cases = if cfg!(miri) { 80usize } else { 300usize };
        for case in 0..cases {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            let n_frags = 1 + ((state as usize) % 10);
            let mut input = Vec::new();
            for _ in 0..n_frags {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                input.extend_from_slice(frags[(state as usize) % frags.len()]);
            }
            for &max_out in &[0usize, 1, 4, 8, 16, 32, 64, (case % 65)] {
                let got = expand_tokens_single_buf(&input, max_out, resolver);
                let exp = oracle_expand_char_by_char(&input, max_out, resolver);
                assert_eq!(got, exp, "fuzz case={case} max_out={max_out} input={input:?}");
            }
        }
    }

    #[test]
    fn resolve_tlk_pair_full_2d_outcome_matrix() {
        let male_found = TlkImage::from_bytes(build_tlk_raw(
            b"TLK V3.0",
            &[(TLK_FLAG_TEXT, b"MaleStr", b"", 0.0)],
        ))
        .unwrap();
        let female_found = TlkImage::from_bytes(build_tlk_raw(
            b"TLK V3.0",
            &[(TLK_FLAG_TEXT, b"FemaleStr", b"", 0.0)],
        ))
        .unwrap();
        let oor_img = TlkImage::from_bytes(build_tlk_raw(b"TLK V3.0", &[])).unwrap();
        let bad_img = TlkImage::from_bytes(build_tlk_raw(
            b"TLK V3.0",
            &[(TLK_FLAG_TEXT, b"", b"", 0.0)],
        ))
        .unwrap();

        #[derive(Copy, Clone, Debug)]
        enum Kind {
            None,
            Found,
            OutOfRange,
            BadSpan,
        }
        let all = [Kind::None, Kind::Found, Kind::OutOfRange, Kind::BadSpan];

        let select = |k: Kind, is_female: bool| -> Option<&TlkImage> {
            match k {
                Kind::None => None,
                Kind::Found => Some(if is_female { &female_found } else { &male_found }),
                Kind::OutOfRange => Some(&oor_img),
                Kind::BadSpan => Some(&bad_img),
            }
        };

        for &m_kind in &all {
            for &f_kind in &all {
                for gender in 0..=2u8 {
                    let res = resolve_tlk_pair(
                        select(m_kind, false),
                        select(f_kind, true),
                        gender,
                        0,
                    );
                    match gender {
                        2 => assert_eq!(res, TlkPairLookup::InvalidGender),
                        0 => match m_kind {
                            Kind::None => assert_eq!(res, TlkPairLookup::MissingTable),
                            Kind::OutOfRange => assert_eq!(
                                res,
                                TlkPairLookup::OutOfRange {
                                    fell_back_to_male: false
                                }
                            ),
                            Kind::BadSpan => assert_eq!(res, TlkPairLookup::BadSpan),
                            Kind::Found => match res {
                                TlkPairLookup::Found {
                                    record,
                                    fell_back_to_male,
                                } => {
                                    assert_eq!(record.text, b"MaleStr");
                                    assert!(!fell_back_to_male);
                                }
                                other => panic!("unexpected male found: {other:?}"),
                            },
                        },
                        1 => match f_kind {
                            Kind::None => assert_eq!(res, TlkPairLookup::MissingTable),
                            Kind::BadSpan => assert_eq!(res, TlkPairLookup::BadSpan),
                            Kind::Found => match res {
                                TlkPairLookup::Found {
                                    record,
                                    fell_back_to_male,
                                } => {
                                    assert_eq!(record.text, b"FemaleStr");
                                    assert!(!fell_back_to_male);
                                }
                                other => panic!("unexpected female found: {other:?}"),
                            },
                            Kind::OutOfRange => match m_kind {
                                Kind::None => assert_eq!(res, TlkPairLookup::MissingTable),
                                Kind::BadSpan => assert_eq!(res, TlkPairLookup::BadSpan),
                                Kind::OutOfRange => assert_eq!(
                                    res,
                                    TlkPairLookup::OutOfRange {
                                        fell_back_to_male: true
                                    }
                                ),
                                Kind::Found => match res {
                                    TlkPairLookup::Found {
                                        record,
                                        fell_back_to_male,
                                    } => {
                                        assert_eq!(record.text, b"MaleStr");
                                        assert!(fell_back_to_male);
                                    }
                                    other => panic!("unexpected fallback found: {other:?}"),
                                },
                            },
                        },
                        _ => unreachable!(),
                    }
                }
            }
        }
    }

    #[test]
    fn header_entry_overlap_shared_spans_and_adversarial_stream_bound() {
        // 1. Header/entry-table overlap rejection: entries_offset must be >= 20 + count * stride.
        let mut hdr_zero = alloc::vec![0u8; 64];
        hdr_zero[..8].copy_from_slice(b"TLK V3.0");
        hdr_zero[12..16].copy_from_slice(&1u32.to_le_bytes()); // string_count = 1
        hdr_zero[16..20].copy_from_slice(&0u32.to_le_bytes()); // entries_offset = 0 (overlaps header!)
        let h0 = parse_tlk_header(&hdr_zero);
        assert_eq!(h0.ok, 0);
        assert_eq!(h0.err, TLK_ERR_BAD_LAYOUT);
        assert!(TlkImage::from_bytes(hdr_zero.clone()).is_none());

        // entries_offset = 19 with string_count = 0 still overlaps header -> rejected.
        hdr_zero[12..16].copy_from_slice(&0u32.to_le_bytes());
        hdr_zero[16..20].copy_from_slice(&19u32.to_le_bytes());
        assert_eq!(parse_tlk_header(&hdr_zero).err, TLK_ERR_BAD_LAYOUT);

        // entries_offset = 20 with string_count = 0 is valid.
        hdr_zero[16..20].copy_from_slice(&20u32.to_le_bytes());
        assert_eq!(parse_tlk_header(&hdr_zero).ok, 1);

        // entries_offset = 59 with string_count = 1 (V3.0 stride 40 => needs >= 60) -> rejected!
        hdr_zero[12..16].copy_from_slice(&1u32.to_le_bytes());
        hdr_zero[16..20].copy_from_slice(&59u32.to_le_bytes());
        assert_eq!(parse_tlk_header(&hdr_zero).err, TLK_ERR_BAD_LAYOUT);

        // entries_offset = 60 with string_count = 1 -> accepted!
        hdr_zero[16..20].copy_from_slice(&60u32.to_le_bytes());
        assert_eq!(parse_tlk_header(&hdr_zero).ok, 1);

        // Legacy V2.0 (stride 36 => 20 + 36 = 56): 55 rejected, 56 accepted.
        let mut legacy = alloc::vec![0u8; 64];
        legacy[..8].copy_from_slice(b"TLK V2.0");
        legacy[12..16].copy_from_slice(&1u32.to_le_bytes());
        legacy[16..20].copy_from_slice(&55u32.to_le_bytes());
        assert_eq!(parse_tlk_header(&legacy).err, TLK_ERR_BAD_LAYOUT);
        legacy[16..20].copy_from_slice(&56u32.to_le_bytes());
        assert_eq!(parse_tlk_header(&legacy).ok, 1);

        // 2. Shared/overlapping string spans and exact EOF boundary.
        let count = 4u32;
        let entries_off = (TLK_HEADER_BYTES + (count as usize) * TLK_ENTRY_V30_BYTES) as u32;
        let mut img_bytes = Vec::new();
        img_bytes.extend_from_slice(b"TLK V3.0");
        img_bytes.extend_from_slice(&0u32.to_le_bytes());
        img_bytes.extend_from_slice(&count.to_le_bytes());
        img_bytes.extend_from_slice(&entries_off.to_le_bytes());
        let spans: [(u32, u32); 4] = [
            (0, 5), // "Hello"
            (1, 4), // "ello" (overlapping suffix)
            (3, 2), // "lo" (exact EOF)
            (3, 3), // 1 byte past EOF -> BadSpan
        ];
        for (rel, sz) in spans {
            img_bytes.extend_from_slice(&TLK_FLAG_TEXT.to_le_bytes());
            img_bytes.extend_from_slice(&[0u8; 16]);
            img_bytes.extend_from_slice(&0u32.to_le_bytes());
            img_bytes.extend_from_slice(&0u32.to_le_bytes());
            img_bytes.extend_from_slice(&rel.to_le_bytes());
            img_bytes.extend_from_slice(&sz.to_le_bytes());
            img_bytes.extend_from_slice(&0u32.to_le_bytes());
        }
        img_bytes.extend_from_slice(b"Hello");

        let img = TlkImage::from_bytes(img_bytes).expect("valid shared-span TLK");
        match img.lookup(0) {
            TlkLookup::Found(r) => assert_eq!(r.text, b"Hello"),
            other => panic!("unexpected entry 0: {other:?}"),
        }
        match img.lookup(1) {
            TlkLookup::Found(r) => assert_eq!(r.text, b"ello"),
            other => panic!("unexpected entry 1: {other:?}"),
        }
        match img.lookup(2) {
            TlkLookup::Found(r) => assert_eq!(r.text, b"lo"),
            other => panic!("unexpected entry 2: {other:?}"),
        }
        assert_eq!(img.lookup(3), TlkLookup::BadSpan);

        // 3. Adversarial 256 KiB `<<<<...` with small `max_out = 16`: streaming must abort
        //    immediately after emitting 16 `<` bytes (34 bytes scanned), never reaching offset 1000!
        let mut huge = alloc::vec![b'<'; 256 * 1024];
        huge[1000..1006].copy_from_slice(b"<BOOM>");
        let mut resolver_calls = 0usize;
        let res = expand_tokens_single_buf(&huge, 16, |_| {
            resolver_calls += 1;
            TokenAction::KeepLiteral
        });
        assert!(res.is_none());
        assert_eq!(
            resolver_calls, 0,
            "streaming expander must short-circuit before scanning past max_out"
        );
    }
}
