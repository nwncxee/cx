#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

use super::mdl_tokens::{icase_at_3, icase_at_4, icase_at_5, mdl_cstr_len, mdl_scan_int, mdl_word_at};
use super::types::*;

// ===========================================================================
// 4. MaterialExtraSlots Lexer, Parameter Parser & Slot-Mask Validator
// ===========================================================================

/// Parse one `.mtr` line for extender-owned extra texture slots (`texture11..texture14 <resref>`).
/// Formally guarantees `slot_idx < MTR_EXTRA_COUNT`, `slot_num < MTR_ENV_SLOT` (never collides with
/// frozen `EnvSlot = 64`), `name_len <= MTR_NAME_MAX`, and `name_start + name_len <= line.len()`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
    ensures
        out.matched == 0 || out.matched == 1,
        out.matched != 0 ==> (
            (out.slot_idx as u32) < MTR_EXTRA_COUNT
            && out.slot_num == MTR_EXTRA_FIRST + (out.slot_idx as u32)
            && out.slot_num < MTR_ENV_SLOT
            && out.name_len <= MTR_NAME_MAX
            && out.name_start + out.name_len <= line.len()
        ),
))]
pub fn mtr_parse_extra_texture_line(line: &[u8]) -> MtrExtraSlotParse {
    let empty = MtrExtraSlotParse {
        matched: 0,
        slot_idx: 0,
        _pad: [0; 2],
        slot_num: 0,
        name_start: 0,
        name_len: 0,
    };
    let limit = mdl_cstr_len(line);
    let mut p: usize = 0;
    while p < limit && (line[p] == b' ' || line[p] == b'\t') {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                p <= limit && limit <= line.len(),
            ]);
            verus_builtin::decreases(limit - p);
        });
        p += 1;
    }
    // Match "texture" (7 bytes), case-insensitive ASCII.
    if limit - p < 7
        || !icase_at_4(line, p, limit, b't', b'e', b'x', b't')
        || !icase_at_3(line, p + 4, limit, b'u', b'r', b'e')
    {
        return empty;
    }
    p += 7;
    let mut n: u32 = 0;
    let mut digits: usize = 0;
    while digits < 3 && p < limit && line[p] >= b'0' && line[p] <= b'9' {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                digits <= 3,
                p <= limit && limit <= line.len(),
                digits == 0 ==> n == 0,
                digits == 1 ==> n <= 9,
                digits == 2 ==> n <= 99,
                digits == 3 ==> n <= 999,
            ]);
            verus_builtin::decreases(3 - digits);
        });
        n = n * 10 + ((line[p] - b'0') as u32);
        p += 1;
        digits += 1;
    }
    if digits == 0 {
        return empty;
    }
    if p < limit && line[p] != b' ' && line[p] != b'\t' && line[p] != b'\r' && line[p] != b'\n' {
        return empty;
    }
    if n < MTR_EXTRA_FIRST || n >= MTR_EXTRA_FIRST + MTR_EXTRA_COUNT {
        return empty;
    }
    let slot_idx = (n - MTR_EXTRA_FIRST) as u8;
    while p < limit && (line[p] == b' ' || line[p] == b'\t') {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                p <= limit && limit <= line.len(),
            ]);
            verus_builtin::decreases(limit - p);
        });
        p += 1;
    }
    let name_start = p;
    let mut len: usize = 0;
    while len < MTR_NAME_MAX && p < limit && line[p] > b' ' {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                len <= MTR_NAME_MAX,
                p == name_start + len,
                p <= limit && limit <= line.len(),
            ]);
            verus_builtin::decreases(MTR_NAME_MAX - len);
        });
        len += 1;
        p += 1;
    }
    MtrExtraSlotParse {
        matched: 1,
        slot_idx,
        _pad: [0; 2],
        slot_num: n,
        name_start,
        name_len: len,
    }
}

/// Parse `.mtr` CX integer parameter declarations:
/// `parameter int CxSnowCover <int>` and `parameter int CxRainWetness <int>`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
    ensures
        out.kind == MTR_PARAM_NONE
            || out.kind == MTR_PARAM_CX_SNOW_COVER
            || out.kind == MTR_PARAM_CX_RAIN_WETNESS,
))]
pub fn mtr_parse_cx_parameter_line(line: &[u8]) -> MtrParamParse {
    let empty = MtrParamParse {
        kind: MTR_PARAM_NONE,
        _pad: [0; 3],
        value: 0,
    };
    let w0 = mdl_word_at(line, 0);
    if w0.found == 0
        || (w0.end - w0.start) != 9
        || !icase_at_5(line, w0.start, w0.end, b'p', b'a', b'r', b'a', b'm')
        || !icase_at_4(line, w0.start + 5, w0.end, b'e', b't', b'e', b'r')
    {
        return empty;
    }
    let w1 = mdl_word_at(line, 1);
    if w1.found == 0
        || (w1.end - w1.start) != 3
        || !icase_at_3(line, w1.start, w1.end, b'i', b'n', b't')
    {
        return empty;
    }
    let w2 = mdl_word_at(line, 2);
    if w2.found == 0 {
        return empty;
    }
    let name_len = w2.end - w2.start;
    let kind = if name_len == 11
        && icase_at_4(line, w2.start, w2.end, b'c', b'x', b's', b'n')
        && icase_at_4(line, w2.start + 4, w2.end, b'o', b'w', b'c', b'o')
        && icase_at_3(line, w2.start + 8, w2.end, b'v', b'e', b'r')
    {
        MTR_PARAM_CX_SNOW_COVER
    } else if name_len == 13
        && icase_at_4(line, w2.start, w2.end, b'c', b'x', b'r', b'a')
        && icase_at_5(line, w2.start + 4, w2.end, b'i', b'n', b'w', b'e', b't')
        && icase_at_4(line, w2.start + 9, w2.end, b'n', b'e', b's', b's')
    {
        MTR_PARAM_CX_RAIN_WETNESS
    } else {
        return empty;
    };
    let val = mdl_scan_int(line, w2.end, 0);
    if val.matched == 0 {
        return empty;
    }
    MtrParamParse {
        kind,
        _pad: [0; 3],
        value: val.value,
    }
}

/// Compute the bitmask bit for an extender-owned extra texture slot, proving:
/// - `slot_num` is in `MTR_EXTRA_FIRST..MTR_EXTRA_FIRST + MTR_EXTRA_COUNT` (`11..=14`)
/// - `slot_num < MTR_ENV_SLOT` (`64`), guaranteeing zero collision with frozen `EnvSlot = 64` and zero shift UB
/// - resulting bit lies strictly within `MTR_EXTRA_VALID_MASK`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(bit =>
    ensures
        bit.is_some() <==> (MTR_EXTRA_FIRST <= slot_num && slot_num < MTR_EXTRA_FIRST + MTR_EXTRA_COUNT),
        slot_num >= MTR_ENV_SLOT ==> bit.is_none(),
        slot_num < MTR_EXTRA_FIRST ==> bit.is_none(),
        bit.is_some() ==> (bit.unwrap() != 0 && (bit.unwrap() & !MTR_EXTRA_VALID_MASK) == 0),
))]
pub const fn mtr_slot_bit_checked(slot_num: u32) -> Option<u64> {
    if slot_num < MTR_EXTRA_FIRST || slot_num >= MTR_EXTRA_FIRST + MTR_EXTRA_COUNT {
        return None;
    }
    let b = 1u64 << slot_num;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((1u64 << slot_num) != 0 && ((1u64 << slot_num) & !0x7800u64) == 0) by (bit_vector)
            requires 11u32 <= slot_num && slot_num < 15u32;
    }
    Some(b)
}

/// Add a validated extra-slot bit into `mask`, refusing if `mask` already has invalid bits or `slot_num` is out of range.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    ensures
        res.is_some() <==> (
            (mask & !MTR_EXTRA_VALID_MASK) == 0
                && MTR_EXTRA_FIRST <= slot_num
                && slot_num < MTR_EXTRA_FIRST + MTR_EXTRA_COUNT
        ),
        res.is_some() ==> ((res.unwrap() & !MTR_EXTRA_VALID_MASK) == 0),
        slot_num >= MTR_ENV_SLOT ==> res.is_none(),
))]
pub const fn mtr_slot_mask_add(mask: u64, slot_num: u32) -> Option<u64> {
    if (mask & !MTR_EXTRA_VALID_MASK) != 0 {
        return None;
    }
    match mtr_slot_bit_checked(slot_num) {
        Some(b) => {
            let next = mask | b;
            #[cfg(verus_keep_ghost)]
            proof! {
                assert(((mask | b) & !0x7800u64) == 0) by (bit_vector)
                    requires (mask & !0x7800u64) == 0, (b & !0x7800u64) == 0;
            }
            Some(next)
        }
        None => None,
    }
}

/// Check whether `mask` contains only valid extender-owned extra slots (`11..=14`), never engine slots or `EnvSlot`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        ok == ((mask & !MTR_EXTRA_VALID_MASK) == 0),
))]
pub const fn mtr_slot_mask_valid(mask: u64) -> bool {
    (mask & !MTR_EXTRA_VALID_MASK) == 0
}

#[cfg(verus_keep_ghost)]
verus! {
    /// Proof that extender extra texture slots `11..=14` never collide with frozen `ENV_SLOT = 64`
    /// or engine slots `0..=10`, and that `mtr_slot_mask_add` preserves `mtr_slot_mask_valid`.
    pub fn prove_mtr_extra_slots_disjoint_from_env_slot() {
        assert(MTR_EXTRA_FIRST + MTR_EXTRA_COUNT <= MTR_ENV_SLOT);
        let b11 = mtr_slot_bit_checked(11);
        let b14 = mtr_slot_bit_checked(14);
        let b10 = mtr_slot_bit_checked(10);
        let b15 = mtr_slot_bit_checked(15);
        let b64 = mtr_slot_bit_checked(MTR_ENV_SLOT);
        assert(b11.is_some());
        assert(b14.is_some());
        assert(b10.is_none());
        assert(b15.is_none());
        assert(b64.is_none());
        assert((0u64 & !0x7800u64) == 0u64) by (bit_vector);
        let m1 = mtr_slot_mask_add(0, 11);
        assert(m1.is_some());
        let ok1 = mtr_slot_mask_valid(m1.unwrap());
        assert(ok1);
        let m2 = mtr_slot_mask_add(m1.unwrap(), MTR_ENV_SLOT);
        assert(m2.is_none());
    }
}
