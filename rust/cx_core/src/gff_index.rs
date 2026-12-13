//! Verus-verified lazy open-addressed label index and overflow-free table
//! offset validation for `CResGFF::GetFieldByLabel`.
//!
//! Small structs (`field_count < GFF_INDEX_THRESHOLD`) stay on an inline
//! 2x`u64` linear scan, while larger read-only structs build a power-of-two
//! linear-probing index that preserves exact first-match determinism on
//! duplicate labels.

extern crate alloc;

use alloc::vec;
use alloc::vec::Vec;

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

/// Length in bytes of a fixed GFF field label slot (`[u8; 16]`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GFF_LABEL_BYTES: usize = 16;

/// Byte stride of a GFF struct record (`type`, `data_or_offset`, `field_count`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GFF_STRUCT_BYTES: usize = 12;

/// Byte stride of a GFF field record (`type`, `label_index`, `data_or_offset`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GFF_FIELD_BYTES: usize = 12;

/// Sentinel returned by `CResGFF::GetFieldByLabel` when a label is not present.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GFF_NOT_FOUND: u32 = 0xFFFF_FFFF;

/// Minimum field count in a struct before constructing a lazy hash index.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GFF_INDEX_THRESHOLD: u32 = 8;

/// Maximum fields indexed in one hash table (`cap <= 131072`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GFF_MAX_INDEX_FIELDS: u32 = 65_536;

/// Minimum hash table capacity (power of two).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GFF_MIN_CAP: usize = 16;

/// Maximum hash table capacity (`2 * GFF_MAX_INDEX_FIELDS`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GFF_MAX_CAP: usize = 131_072;

/// Default bounded capacity of the host-side LRU struct index cache.
pub const GFF_CACHE_MAX_ENTRIES: usize = 128;

/// Open-addressed linear-probing index mapping packed 16-byte GFF labels
/// `(lo: u64, hi: u64)` to their first local field index (`0..field_count`).
#[derive(Clone, Debug)]
pub struct GffLabelIndex {
    pub cap: usize,
    pub mask: usize,
    pub keys_lo: Vec<u64>,
    pub keys_hi: Vec<u64>,
    pub vals: Vec<u32>,
    pub len: usize,
    pub field_count: u32,
}

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExGffLabelIndex(GffLabelIndex);

    /// Effective byte at index `idx` (`0..16`) of a NUL-terminated, zero-padded GFF label.
    pub open spec fn spec_effective_byte(bytes: Seq<u8>, idx: int) -> u8 {
        if 0 <= idx && idx < bytes.len() && idx < 16
            && (forall|k: int| 0 <= k <= idx ==> bytes[k] != 0u8)
        {
            bytes[idx]
        } else {
            0u8
        }
    }

    pub open spec fn spec_pack_8(
        b0: u8, b1: u8, b2: u8, b3: u8, b4: u8, b5: u8, b6: u8, b7: u8,
    ) -> u64 {
        (b0 as u64)
            | ((b1 as u64) << 8u64)
            | ((b2 as u64) << 16u64)
            | ((b3 as u64) << 24u64)
            | ((b4 as u64) << 32u64)
            | ((b5 as u64) << 40u64)
            | ((b6 as u64) << 48u64)
            | ((b7 as u64) << 56u64)
    }

    pub open spec fn spec_pack_label(bytes: Seq<u8>) -> (u64, u64) {
        (
            spec_pack_8(
                spec_effective_byte(bytes, 0),
                spec_effective_byte(bytes, 1),
                spec_effective_byte(bytes, 2),
                spec_effective_byte(bytes, 3),
                spec_effective_byte(bytes, 4),
                spec_effective_byte(bytes, 5),
                spec_effective_byte(bytes, 6),
                spec_effective_byte(bytes, 7),
            ),
            spec_pack_8(
                spec_effective_byte(bytes, 8),
                spec_effective_byte(bytes, 9),
                spec_effective_byte(bytes, 10),
                spec_effective_byte(bytes, 11),
                spec_effective_byte(bytes, 12),
                spec_effective_byte(bytes, 13),
                spec_effective_byte(bytes, 14),
                spec_effective_byte(bytes, 15),
            ),
        )
    }

    pub open spec fn spec_byte_of_u64(v: u64, k: int) -> u8 {
        if k == 0 {
            (v & 0xFFu64) as u8
        } else if k == 1 {
            ((v >> 8u64) & 0xFFu64) as u8
        } else if k == 2 {
            ((v >> 16u64) & 0xFFu64) as u8
        } else if k == 3 {
            ((v >> 24u64) & 0xFFu64) as u8
        } else if k == 4 {
            ((v >> 32u64) & 0xFFu64) as u8
        } else if k == 5 {
            ((v >> 40u64) & 0xFFu64) as u8
        } else if k == 6 {
            ((v >> 48u64) & 0xFFu64) as u8
        } else {
            ((v >> 56u64) & 0xFFu64) as u8
        }
    }

    pub proof fn lemma_pack_8_bytes(
        b0: u8, b1: u8, b2: u8, b3: u8, b4: u8, b5: u8, b6: u8, b7: u8,
    )
        ensures ({
            let v = spec_pack_8(b0, b1, b2, b3, b4, b5, b6, b7);
            spec_byte_of_u64(v, 0) == b0
                && spec_byte_of_u64(v, 1) == b1
                && spec_byte_of_u64(v, 2) == b2
                && spec_byte_of_u64(v, 3) == b3
                && spec_byte_of_u64(v, 4) == b4
                && spec_byte_of_u64(v, 5) == b5
                && spec_byte_of_u64(v, 6) == b6
                && spec_byte_of_u64(v, 7) == b7
        }),
    {
        let v = spec_pack_8(b0, b1, b2, b3, b4, b5, b6, b7);
        assert(
            (v & 0xFFu64) as u8 == b0
                && ((v >> 8u64) & 0xFFu64) as u8 == b1
                && ((v >> 16u64) & 0xFFu64) as u8 == b2
                && ((v >> 24u64) & 0xFFu64) as u8 == b3
                && ((v >> 32u64) & 0xFFu64) as u8 == b4
                && ((v >> 40u64) & 0xFFu64) as u8 == b5
                && ((v >> 48u64) & 0xFFu64) as u8 == b6
                && ((v >> 56u64) & 0xFFu64) as u8 == b7
        ) by (bit_vector)
            requires
                v == ((b0 as u64)
                    | ((b1 as u64) << 8u64)
                    | ((b2 as u64) << 16u64)
                    | ((b3 as u64) << 24u64)
                    | ((b4 as u64) << 32u64)
                    | ((b5 as u64) << 40u64)
                    | ((b6 as u64) << 48u64)
                    | ((b7 as u64) << 56u64));
    }

    pub proof fn lemma_pack_label_injective(a: Seq<u8>, b: Seq<u8>)
        requires
            spec_pack_label(a) == spec_pack_label(b),
        ensures
            forall|k: int| 0 <= k < 16 ==> spec_effective_byte(a, k) == spec_effective_byte(b, k),
    {
        lemma_pack_8_bytes(
            spec_effective_byte(a, 0),
            spec_effective_byte(a, 1),
            spec_effective_byte(a, 2),
            spec_effective_byte(a, 3),
            spec_effective_byte(a, 4),
            spec_effective_byte(a, 5),
            spec_effective_byte(a, 6),
            spec_effective_byte(a, 7),
        );
        lemma_pack_8_bytes(
            spec_effective_byte(a, 8),
            spec_effective_byte(a, 9),
            spec_effective_byte(a, 10),
            spec_effective_byte(a, 11),
            spec_effective_byte(a, 12),
            spec_effective_byte(a, 13),
            spec_effective_byte(a, 14),
            spec_effective_byte(a, 15),
        );
        lemma_pack_8_bytes(
            spec_effective_byte(b, 0),
            spec_effective_byte(b, 1),
            spec_effective_byte(b, 2),
            spec_effective_byte(b, 3),
            spec_effective_byte(b, 4),
            spec_effective_byte(b, 5),
            spec_effective_byte(b, 6),
            spec_effective_byte(b, 7),
        );
        lemma_pack_8_bytes(
            spec_effective_byte(b, 8),
            spec_effective_byte(b, 9),
            spec_effective_byte(b, 10),
            spec_effective_byte(b, 11),
            spec_effective_byte(b, 12),
            spec_effective_byte(b, 13),
            spec_effective_byte(b, 14),
            spec_effective_byte(b, 15),
        );
        assert forall|k: int| 0 <= k < 16 implies spec_effective_byte(a, k) == spec_effective_byte(b, k) by {
            if k < 8 {
                assert(spec_byte_of_u64(spec_pack_label(a).0, k) == spec_byte_of_u64(spec_pack_label(b).0, k));
            } else {
                assert(spec_byte_of_u64(spec_pack_label(a).1, k - 8) == spec_byte_of_u64(spec_pack_label(b).1, k - 8));
            }
        }
    }

    pub open spec fn spec_is_pow2(cap: usize) -> bool {
        cap > 0usize
            && cap <= u32::MAX as usize
            && ((cap as u32) & sub(cap as u32, 1u32)) == 0u32
    }

    pub open spec fn spec_mul64(a: u64, b: u64) -> u64 {
        (((a as int) * (b as int)) % ((u64::MAX as int) + 1)) as u64
    }

    pub open spec fn spec_splitmix64(x: u64) -> u64 {
        let a = spec_mul64(x ^ (x >> 30u64), 0xBF58_476D_1CE4_E5B9u64);
        let b = spec_mul64(a ^ (a >> 27u64), 0x94D0_49BB_1331_11EBu64);
        b ^ (b >> 31u64)
    }

    pub open spec fn spec_mix_u64(lo: u64, hi: u64) -> u64 {
        let h0 = lo ^ spec_mul64(hi ^ (hi >> 32u64), 0x9E37_79B9_7F4A_7C15u64);
        spec_splitmix64(h0)
    }

    pub open spec fn spec_hash_slot(lo: u64, hi: u64, mask: usize) -> int {
        ((spec_mix_u64(lo, hi) & (mask as u64)) as usize) as int
    }

    pub open spec fn spec_probe_slot(start: int, step: int, cap: int) -> int {
        if start + step < cap {
            start + step
        } else {
            start + step - cap
        }
    }

    pub open spec fn spec_probe_dist(start: int, slot: int, cap: int) -> int {
        if slot >= start {
            slot - start
        } else {
            cap - start + slot
        }
    }

    pub open spec fn count_occupied(vals: Seq<u32>, hi: int) -> int
        decreases if hi > 0 { hi } else { 0 },
    {
        if hi <= 0 {
            0
        } else {
            count_occupied(vals, hi - 1) + if vals[hi - 1] != GFF_NOT_FOUND { 1int } else { 0int }
        }
    }

    pub proof fn lemma_count_occupied_all_empty(vals: Seq<u32>, hi: int)
        requires
            0 <= hi <= vals.len(),
            forall|k: int| 0 <= k < hi ==> vals[k] == GFF_NOT_FOUND,
        ensures
            count_occupied(vals, hi) == 0,
        decreases hi,
    {
        if hi > 0 {
            lemma_count_occupied_all_empty(vals, hi - 1);
        }
    }

    pub proof fn lemma_count_occupied_insert(vals: Seq<u32>, hi: int, idx: int, new_v: u32)
        requires
            0 <= idx < hi,
            hi <= vals.len(),
            vals[idx] == GFF_NOT_FOUND,
            new_v != GFF_NOT_FOUND,
        ensures
            count_occupied(vals.update(idx, new_v), hi) == count_occupied(vals, hi) + 1,
        decreases hi - idx,
    {
        if hi - 1 > idx {
            lemma_count_occupied_insert(vals, hi - 1, idx, new_v);
        } else {
            lemma_count_occupied_eq_prefix(vals.update(idx, new_v), vals, idx);
        }
    }

    pub proof fn lemma_count_occupied_eq_prefix(a: Seq<u32>, b: Seq<u32>, hi: int)
        requires
            0 <= hi <= a.len(),
            hi <= b.len(),
            forall|k: int| 0 <= k < hi ==> a[k] == b[k],
        ensures
            count_occupied(a, hi) == count_occupied(b, hi),
        decreases hi,
    {
        if hi > 0 {
            lemma_count_occupied_eq_prefix(a, b, hi - 1);
        }
    }

    pub proof fn lemma_has_empty_slot(vals: Seq<u32>, hi: int)
        requires
            0 <= hi <= vals.len(),
            count_occupied(vals, hi) < hi,
        ensures
            exists|e: int| 0 <= e < hi && vals[e] == GFF_NOT_FOUND,
        decreases hi,
    {
        if hi > 0 {
            if vals[hi - 1] == GFF_NOT_FOUND {
                assert(0 <= hi - 1 && hi - 1 < hi && vals[hi - 1] == GFF_NOT_FOUND);
            } else {
                lemma_has_empty_slot(vals, hi - 1);
            }
        }
    }

    pub open spec fn index_wf(t: &GffLabelIndex) -> bool {
        t.cap >= GFF_MIN_CAP
            && t.cap <= GFF_MAX_CAP
            && spec_is_pow2(t.cap)
            && t.mask == t.cap - 1
            && t.keys_lo@.len() == t.cap
            && t.keys_hi@.len() == t.cap
            && t.vals@.len() == t.cap
            && t.len < t.cap
            && (t.len as int) == count_occupied(t.vals@, t.cap as int)
            // Distinct keys across all occupied slots
            && (forall|i: int, j: int|
                0 <= i < t.cap as int && 0 <= j < t.cap as int && i != j
                && (#[trigger] t.vals@[i]) != GFF_NOT_FOUND
                && (#[trigger] t.vals@[j]) != GFF_NOT_FOUND
                ==> (t.keys_lo@[i] != t.keys_lo@[j] || t.keys_hi@[i] != t.keys_hi@[j]))
            // Linear-probing chain invariant: no empty hole between an entry's hash bucket and its slot
            && (forall|i: int|
                0 <= i < t.cap as int && (#[trigger] t.vals@[i]) != GFF_NOT_FOUND ==> {
                    let h = spec_hash_slot(t.keys_lo@[i], t.keys_hi@[i], t.mask);
                    let d = spec_probe_dist(h, i, t.cap as int);
                    0 <= h && h < t.cap as int
                        && (forall|s: int| 0 <= s < d ==>
                            t.vals@[spec_probe_slot(h, s, t.cap as int)] != GFF_NOT_FOUND)
                })
    }

    pub open spec fn index_has_key(t: &GffLabelIndex, lo: u64, hi: u64) -> bool {
        exists|i: int| 0 <= i < t.cap as int
            && t.vals@[i] != GFF_NOT_FOUND
            && t.keys_lo@[i] == lo
            && t.keys_hi@[i] == hi
    }

    pub open spec fn index_binds(t: &GffLabelIndex, lo: u64, hi: u64, val: u32) -> bool {
        exists|i: int| 0 <= i < t.cap as int
            && t.vals@[i] == val
            && val != GFF_NOT_FOUND
            && t.keys_lo@[i] == lo
            && t.keys_hi@[i] == hi
    }
}

/// Pack a NUL-terminated or fixed-width GFF label slice (up to 16 bytes) into two
/// little-endian `u64` words, stopping at the first NUL byte and zero-padding the remainder.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == spec_pack_label(bytes@),
        forall|k: int| 0 <= k < 8 ==> spec_byte_of_u64(r.0, k) == spec_effective_byte(bytes@, k),
        forall|k: int| 0 <= k < 8 ==> spec_byte_of_u64(r.1, k) == spec_effective_byte(bytes@, k + 8),
))]
pub fn pack_gff_label(bytes: &[u8]) -> (u64, u64) {
    let mut buf = [0u8; 16];
    let max_len = if bytes.len() < 16 { bytes.len() } else { 16 };
    let mut i: usize = 0;
    while i < max_len && bytes[i] != 0 {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= max_len,
                max_len <= 16,
                max_len <= bytes@.len(),
                max_len == if bytes@.len() < 16 { bytes@.len() as int } else { 16int },
                forall|k: int| 0 <= k < i as int ==> (bytes@[k] != 0u8 && buf@[k] == bytes@[k]),
                forall|k: int| i as int <= k < 16 ==> buf@[k] == 0u8,
            ]);
            verus_builtin::decreases(max_len - i);
        });
        buf[i] = bytes[i];
        i = i + 1;
    }

    let lo = (buf[0] as u64)
        | ((buf[1] as u64) << 8u64)
        | ((buf[2] as u64) << 16u64)
        | ((buf[3] as u64) << 24u64)
        | ((buf[4] as u64) << 32u64)
        | ((buf[5] as u64) << 40u64)
        | ((buf[6] as u64) << 48u64)
        | ((buf[7] as u64) << 56u64);
    let hi = (buf[8] as u64)
        | ((buf[9] as u64) << 8u64)
        | ((buf[10] as u64) << 16u64)
        | ((buf[11] as u64) << 24u64)
        | ((buf[12] as u64) << 32u64)
        | ((buf[13] as u64) << 40u64)
        | ((buf[14] as u64) << 48u64)
        | ((buf[15] as u64) << 56u64);

    #[cfg(verus_keep_ghost)]
    proof! {
        assert forall|k: int| 0 <= k < 16 implies buf@[k] == spec_effective_byte(bytes@, k) by {
            if k < i as int {
                assert(buf@[k] == bytes@[k]);
            } else {
                assert(buf@[k] == 0u8);
                if i < max_len {
                    assert(bytes@[i as int] == 0u8);
                    assert(0 <= i as int && i as int <= k);
                }
            }
        }
        assert(buf@[0] == spec_effective_byte(bytes@, 0));
        assert(buf@[1] == spec_effective_byte(bytes@, 1));
        assert(buf@[2] == spec_effective_byte(bytes@, 2));
        assert(buf@[3] == spec_effective_byte(bytes@, 3));
        assert(buf@[4] == spec_effective_byte(bytes@, 4));
        assert(buf@[5] == spec_effective_byte(bytes@, 5));
        assert(buf@[6] == spec_effective_byte(bytes@, 6));
        assert(buf@[7] == spec_effective_byte(bytes@, 7));
        assert(buf@[8] == spec_effective_byte(bytes@, 8));
        assert(buf@[9] == spec_effective_byte(bytes@, 9));
        assert(buf@[10] == spec_effective_byte(bytes@, 10));
        assert(buf@[11] == spec_effective_byte(bytes@, 11));
        assert(buf@[12] == spec_effective_byte(bytes@, 12));
        assert(buf@[13] == spec_effective_byte(bytes@, 13));
        assert(buf@[14] == spec_effective_byte(bytes@, 14));
        assert(buf@[15] == spec_effective_byte(bytes@, 15));
        assert(lo == spec_pack_label(bytes@).0 && hi == spec_pack_label(bytes@).1);
        lemma_pack_8_bytes(buf[0], buf[1], buf[2], buf[3], buf[4], buf[5], buf[6], buf[7]);
        lemma_pack_8_bytes(buf[8], buf[9], buf[10], buf[11], buf[12], buf[13], buf[14], buf[15]);
    }

    (lo, hi)
}

/// Validate a struct's field-indices byte offset for `local_idx` (`field_count > 1`)
/// with zero `u32` or `usize` overflow.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        match r {
            Some(off) => {
                local_idx < field_count
                    && off == (data_or_offset as usize) + (local_idx as usize) * 4
                    && off + 4 <= field_indices_bytes as usize
                    && (data_or_offset as int) + (local_idx as int) * 4 + 4 <= field_indices_bytes as int
            }
            None => {
                local_idx >= field_count
                    || (data_or_offset as int) + (local_idx as int) * 4 + 4 > field_indices_bytes as int
            }
        },
))]
pub fn gff_field_index_byte_offset(
    data_or_offset: u32,
    field_count: u32,
    field_indices_bytes: u32,
    local_idx: u32,
) -> Option<usize> {
    if local_idx >= field_count {
        return None;
    }
    let base = data_or_offset as usize;
    let total = field_indices_bytes as usize;
    if base > total {
        return None;
    }
    let rem = total - base;
    if rem < 4 {
        return None;
    }
    let idx_u = local_idx as usize;
    if idx_u > (rem - 4) / 4 {
        #[cfg(verus_keep_ghost)]
        proof! {
            assert((idx_u as int) * 4 + 4 > rem as int) by (nonlinear_arith)
                requires rem >= 4, idx_u > (rem - 4) / 4;
        }
        return None;
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((idx_u as int) * 4 + 4 <= rem as int) by (nonlinear_arith)
            requires rem >= 4, idx_u <= (rem - 4) / 4;
    }
    Some(base + idx_u * 4)
}

/// Validate that all `field_count` field-index entries of a multi-field struct lie within
/// `field_indices_bytes` with zero `u32`/`usize` overflow.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (
            field_count <= 1u32
            || (data_or_offset as int) + (field_count as int) * 4 <= field_indices_bytes as int
        ),
))]
pub fn gff_field_indices_span_valid(
    data_or_offset: u32,
    field_count: u32,
    field_indices_bytes: u32,
) -> bool {
    if field_count <= 1 {
        return true;
    }
    let base = data_or_offset as usize;
    let total = field_indices_bytes as usize;
    if base > total {
        return false;
    }
    let rem = total - base;
    let cnt = field_count as usize;
    let ok = cnt <= rem / 4;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((cnt <= rem / 4) <==> ((cnt as int) * 4 <= rem as int)) by (nonlinear_arith)
            requires cnt >= 0, rem >= 0;
    }
    ok
}

/// Validate that all `field_count` field-index entries of a multi-field struct lie within
/// `field_indices_bytes` and that `data_or_offset` is 4-byte aligned when `field_count > 1`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (
            field_count <= 1u32
            || (
                (data_or_offset as int) % 4 == 0
                && (data_or_offset as int) + (field_count as int) * 4 <= field_indices_bytes as int
            )
        ),
))]
pub fn gff_field_indices_span_aligned(
    data_or_offset: u32,
    field_count: u32,
    field_indices_bytes: u32,
) -> bool {
    if field_count <= 1 {
        return true;
    }
    if data_or_offset % 4 != 0 {
        return false;
    }
    gff_field_indices_span_valid(data_or_offset, field_count, field_indices_bytes)
}

/// Validate a struct index against `struct_count` and compute its overflow-free byte offset.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        match r {
            Some(off) => {
                struct_idx < struct_count
                    && (struct_count as int) * (GFF_STRUCT_BYTES as int) <= usize::MAX as int
                    && off == (struct_idx as usize) * GFF_STRUCT_BYTES
                    && off + GFF_STRUCT_BYTES <= (struct_count as usize) * GFF_STRUCT_BYTES
            }
            None => {
                struct_idx >= struct_count
                    || (struct_count as int) * (GFF_STRUCT_BYTES as int) > usize::MAX as int
            }
        },
))]
pub fn gff_struct_byte_offset(struct_idx: u32, struct_count: u32) -> Option<usize> {
    if struct_idx >= struct_count {
        return None;
    }
    let cnt = struct_count as usize;
    if cnt > usize::MAX / GFF_STRUCT_BYTES {
        #[cfg(verus_keep_ghost)]
        proof! {
            assert((cnt as int) * (GFF_STRUCT_BYTES as int) > usize::MAX as int) by (nonlinear_arith)
                requires cnt > usize::MAX / GFF_STRUCT_BYTES;
        }
        return None;
    }
    let idx = struct_idx as usize;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(
            (cnt as int) * (GFF_STRUCT_BYTES as int) <= usize::MAX as int
                && (idx as int) * (GFF_STRUCT_BYTES as int) + (GFF_STRUCT_BYTES as int)
                    <= (cnt as int) * (GFF_STRUCT_BYTES as int)
        ) by (nonlinear_arith)
            requires idx < cnt, cnt <= usize::MAX / GFF_STRUCT_BYTES;
    }
    Some(idx * GFF_STRUCT_BYTES)
}

/// Validate a field index against `field_count` and compute its overflow-free byte offset.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        match r {
            Some(off) => {
                field_idx < total_fields
                    && (total_fields as int) * (GFF_FIELD_BYTES as int) <= usize::MAX as int
                    && off == (field_idx as usize) * GFF_FIELD_BYTES
                    && off + GFF_FIELD_BYTES <= (total_fields as usize) * GFF_FIELD_BYTES
            }
            None => {
                field_idx >= total_fields
                    || (total_fields as int) * (GFF_FIELD_BYTES as int) > usize::MAX as int
            }
        },
))]
pub fn gff_field_byte_offset(field_idx: u32, total_fields: u32) -> Option<usize> {
    if field_idx >= total_fields {
        return None;
    }
    let cnt = total_fields as usize;
    if cnt > usize::MAX / GFF_FIELD_BYTES {
        #[cfg(verus_keep_ghost)]
        proof! {
            assert((cnt as int) * (GFF_FIELD_BYTES as int) > usize::MAX as int) by (nonlinear_arith)
                requires cnt > usize::MAX / GFF_FIELD_BYTES;
        }
        return None;
    }
    let idx = field_idx as usize;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(
            (cnt as int) * (GFF_FIELD_BYTES as int) <= usize::MAX as int
                && (idx as int) * (GFF_FIELD_BYTES as int) + (GFF_FIELD_BYTES as int)
                    <= (cnt as int) * (GFF_FIELD_BYTES as int)
        ) by (nonlinear_arith)
            requires idx < cnt, cnt <= usize::MAX / GFF_FIELD_BYTES;
    }
    Some(idx * GFF_FIELD_BYTES)
}

/// Validate a label index against `total_labels` and compute its overflow-free byte offset.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        match r {
            Some(off) => {
                label_idx < total_labels
                    && (total_labels as int) * (GFF_LABEL_BYTES as int) <= usize::MAX as int
                    && off == (label_idx as usize) * GFF_LABEL_BYTES
                    && off + GFF_LABEL_BYTES <= (total_labels as usize) * GFF_LABEL_BYTES
            }
            None => {
                label_idx >= total_labels
                    || (total_labels as int) * (GFF_LABEL_BYTES as int) > usize::MAX as int
            }
        },
))]
pub fn gff_label_byte_offset(label_idx: u32, total_labels: u32) -> Option<usize> {
    if label_idx >= total_labels {
        return None;
    }
    let cnt = total_labels as usize;
    if cnt > usize::MAX / GFF_LABEL_BYTES {
        #[cfg(verus_keep_ghost)]
        proof! {
            assert((cnt as int) * (GFF_LABEL_BYTES as int) > usize::MAX as int) by (nonlinear_arith)
                requires cnt > usize::MAX / GFF_LABEL_BYTES;
        }
        return None;
    }
    let idx = label_idx as usize;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(
            (cnt as int) * (GFF_LABEL_BYTES as int) <= usize::MAX as int
                && (idx as int) * (GFF_LABEL_BYTES as int) + (GFF_LABEL_BYTES as int)
                    <= (cnt as int) * (GFF_LABEL_BYTES as int)
        ) by (nonlinear_arith)
            requires idx < cnt, cnt <= usize::MAX / GFF_LABEL_BYTES;
    }
    Some(idx * GFF_LABEL_BYTES)
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == spec_mul64(a, b),
))]
fn mul64_wrap(a: u64, b: u64) -> u64 {
    let a128: u128 = a as u128;
    let b128: u128 = b as u128;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((a128 as int) * (b128 as int) <= u128::MAX as int) by (nonlinear_arith)
            requires 0 <= a128 <= u64::MAX as u128, 0 <= b128 <= u64::MAX as u128;
    }
    let prod: u128 = a128 * b128;
    let rem: u128 = prod % 0x1_0000_0000_0000_0000u128;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(0x1_0000_0000_0000_0000u128 as int == (u64::MAX as int) + 1);
    }
    rem as u64
}

/// Compute SplitMix64 hash bucket slot `< cap` for packed 16-byte label `(lo, hi)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(slot =>
    requires
        cap >= GFF_MIN_CAP,
        cap <= GFF_MAX_CAP,
        mask == cap - 1,
    ensures
        slot < cap,
        slot as int == spec_hash_slot(lo, hi, mask),
))]
pub fn gff_label_hash_slot(lo: u64, hi: u64, cap: usize, mask: usize) -> usize {
    let _ = cap;
    let h0 = lo ^ mul64_wrap(hi ^ (hi >> 32u64), 0x9E37_79B9_7F4A_7C15u64);
    let a = mul64_wrap(h0 ^ (h0 >> 30u64), 0xBF58_476D_1CE4_E5B9u64);
    let b = mul64_wrap(a ^ (a >> 27u64), 0x94D0_49BB_1331_11EBu64);
    let m = b ^ (b >> 31u64);
    let mask64 = mask as u64;
    let masked = m & mask64;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((m & mask64) <= mask64) by (bit_vector);
    }
    masked as usize
}

/// Choose a power-of-two capacity in `[GFF_MIN_CAP, GFF_MAX_CAP]` strictly exceeding `field_count`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(cap =>
    requires
        field_count <= GFF_MAX_INDEX_FIELDS,
    ensures
        cap >= GFF_MIN_CAP,
        cap <= GFF_MAX_CAP,
        spec_is_pow2(cap),
        cap >= (field_count as usize) * 2,
        cap > field_count as usize,
))]
pub fn choose_index_capacity(field_count: u32) -> usize {
    let target: u32 = field_count * 2u32;
    let mut cap: u32 = GFF_MIN_CAP as u32;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((cap & sub(cap, 1u32)) == 0u32) by (bit_vector)
            requires cap == 16u32;
    }
    while cap < target && cap < GFF_MAX_CAP as u32 {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                (GFF_MIN_CAP as u32) <= cap && cap <= (GFF_MAX_CAP as u32),
                target == field_count * 2u32,
                target <= GFF_MAX_CAP as u32,
                (cap & sub(cap, 1u32)) == 0u32,
            ]);
            verus_builtin::decreases((GFF_MAX_CAP as u32) - cap);
        });
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(cap <= 65_536u32) by (bit_vector)
                requires
                    cap >= 16u32,
                    cap < 131_072u32,
                    (cap & sub(cap, 1u32)) == 0u32;
        }
        let next: u32 = cap << 1u32;
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(next > cap && next <= 131_072u32 && (next & sub(next, 1u32)) == 0u32)
                by (bit_vector)
                requires
                    cap >= 16u32,
                    cap <= 65_536u32,
                    (cap & sub(cap, 1u32)) == 0u32,
                    next == (cap << 1u32);
        }
        cap = next;
    }
    cap as usize
}

/// Construct an empty, well-formed [`GffLabelIndex`] sized for up to `field_count` fields.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        field_count <= GFF_MAX_INDEX_FIELDS,
    ensures
        index_wf(&r),
        r.len == 0,
        r.field_count == field_count,
        r.cap > field_count as usize,
        forall|lo: u64, hi: u64| !index_has_key(&r, lo, hi),
))]
pub fn new_gff_label_index(field_count: u32) -> GffLabelIndex {
    let cap = choose_index_capacity(field_count);
    let vals = vec![GFF_NOT_FOUND; cap];
    #[cfg(verus_keep_ghost)]
    proof! {
        lemma_count_occupied_all_empty(vals@, cap as int);
    }
    GffLabelIndex {
        cap,
        mask: cap - 1,
        keys_lo: vec![0u64; cap],
        keys_hi: vec![0u64; cap],
        vals,
        len: 0,
        field_count,
    }
}

impl GffLabelIndex {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn with_capacity_for(field_count: u32) -> Option<Self> {
        if field_count > GFF_MAX_INDEX_FIELDS {
            return None;
        }
        Some(new_gff_label_index(field_count))
    }

    /// Insert `(lo, hi) -> local_idx` if not already present (first-match wins, preserving
    /// exact linear-scan order when duplicate labels exist).
    /// Returns `true` if inserted, `false` if `local_idx == GFF_NOT_FOUND`, `(lo, hi)` was
    /// already bound, or table has no spare slot.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(inserted =>
        requires
            index_wf(old(self)),
        ensures
            index_wf(final(self)),
            final(self).cap == old(self).cap,
            final(self).mask == old(self).mask,
            final(self).field_count == old(self).field_count,
            local_idx == GFF_NOT_FOUND ==> !inserted,
            !inserted ==> (
                final(self).len == old(self).len
                && final(self).vals@ == old(self).vals@
                && final(self).keys_lo@ == old(self).keys_lo@
                && final(self).keys_hi@ == old(self).keys_hi@
            ),
            // Existing bindings are NEVER overwritten (first-match determinism!)
            forall|klo: u64, khi: u64, v: u32|
                index_binds(old(self), klo, khi, v) ==> index_binds(final(self), klo, khi, v),
            // Reverse frame condition for all other keys
            forall|klo: u64, khi: u64|
                (klo != lo || khi != hi) ==> (index_has_key(final(self), klo, khi) <==> index_has_key(old(self), klo, khi)),
            forall|klo: u64, khi: u64, v: u32|
                (klo != lo || khi != hi) ==> (index_binds(final(self), klo, khi, v) <==> index_binds(old(self), klo, khi, v)),
            // If inserted, (lo, hi) was absent before, is now bound to local_idx, and len increased by 1
            inserted ==> (
                local_idx != GFF_NOT_FOUND
                && !index_has_key(old(self), lo, hi)
                && index_binds(final(self), lo, hi, local_idx)
                && final(self).len == old(self).len + 1
            ),
            // If local_idx is valid, table had spare capacity, and (lo, hi) was absent, insertion succeeds
            (local_idx != GFF_NOT_FOUND && old(self).len + 1 < old(self).cap && !index_has_key(old(self), lo, hi)) ==> inserted,
    ))]
    pub fn insert_first(&mut self, lo: u64, hi: u64, local_idx: u32) -> bool {
        if local_idx == GFF_NOT_FOUND || self.len + 1 >= self.cap {
            return false;
        }
        let start = gff_label_hash_slot(lo, hi, self.cap, self.mask);
        let mut slot = start;
        let mut step: usize = 0;

        #[cfg(verus_keep_ghost)]
        proof! {
            lemma_has_empty_slot(self.vals@, self.cap as int);
        }

        while step < self.cap {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    index_wf(self),
                    local_idx != GFF_NOT_FOUND,
                    self.cap == old(self).cap,
                    self.mask == old(self).mask,
                    self.len == old(self).len,
                    self.vals@ == old(self).vals@,
                    self.keys_lo@ == old(self).keys_lo@,
                    self.keys_hi@ == old(self).keys_hi@,
                    self.field_count == old(self).field_count,
                    self.len + 1 < self.cap,
                    start < self.cap,
                    start as int == spec_hash_slot(lo, hi, self.mask),
                    step <= self.cap,
                    slot < self.cap,
                    step < self.cap ==> slot as int == spec_probe_slot(start as int, step as int, self.cap as int),
                    forall|s: int| 0 <= s < step as int ==> (
                        self.vals@[spec_probe_slot(start as int, s, self.cap as int)] != GFF_NOT_FOUND
                        && (self.keys_lo@[spec_probe_slot(start as int, s, self.cap as int)] != lo
                            || self.keys_hi@[spec_probe_slot(start as int, s, self.cap as int)] != hi)
                    ),
                ]);
                verus_builtin::decreases(self.cap - step);
            });

            if self.vals[slot] == GFF_NOT_FOUND {
                #[cfg(verus_keep_ghost)]
                proof! {
                    // Prove (lo, hi) does not exist anywhere in old(self) using probe_chain_wf
                    assert(!index_has_key(old(self), lo, hi)) by {
                        if index_has_key(old(self), lo, hi) {
                            let i = choose|i: int| 0 <= i < self.cap as int
                                && self.vals@[i] != GFF_NOT_FOUND
                                && self.keys_lo@[i] == lo
                                && self.keys_hi@[i] == hi;
                            let d = spec_probe_dist(start as int, i, self.cap as int);
                            assert(spec_probe_slot(start as int, d, self.cap as int) == i);
                            if d < step as int {
                                assert(self.keys_lo@[i] != lo || self.keys_hi@[i] != hi);
                            } else if d == step as int {
                                assert(i == slot as int);
                                assert(self.vals@[i] == GFF_NOT_FOUND);
                            } else {
                                assert(0 <= step as int && (step as int) < d);
                                assert(self.vals@[spec_probe_slot(start as int, step as int, self.cap as int)] != GFF_NOT_FOUND);
                            }
                        }
                    }
                    lemma_count_occupied_insert(self.vals@, self.cap as int, slot as int, local_idx);
                }

                self.keys_lo[slot] = lo;
                self.keys_hi[slot] = hi;
                self.vals[slot] = local_idx;
                self.len = self.len + 1;

                #[cfg(verus_keep_ghost)]
                proof! {
                    assert(index_binds(self, lo, hi, local_idx)) by {
                        assert(0 <= slot as int && (slot as int) < self.cap as int
                            && self.vals@[slot as int] == local_idx
                            && self.keys_lo@[slot as int] == lo
                            && self.keys_hi@[slot as int] == hi);
                    }
                    assert forall|klo: u64, khi: u64, v: u32|
                        index_binds(old(self), klo, khi, v) implies index_binds(self, klo, khi, v) by {
                        let i = choose|i: int| 0 <= i < old(self).cap as int
                            && old(self).vals@[i] == v
                            && v != GFF_NOT_FOUND
                            && old(self).keys_lo@[i] == klo
                            && old(self).keys_hi@[i] == khi;
                        assert(i != slot as int);
                        assert(self.vals@[i] == v && self.keys_lo@[i] == klo && self.keys_hi@[i] == khi);
                    }
                    assert forall|klo: u64, khi: u64|
                        (klo != lo || khi != hi) implies
                            (index_has_key(self, klo, khi) <==> index_has_key(old(self), klo, khi)) by {
                        if index_has_key(self, klo, khi) {
                            let i = choose|i: int| 0 <= i < self.cap as int
                                && self.vals@[i] != GFF_NOT_FOUND
                                && self.keys_lo@[i] == klo
                                && self.keys_hi@[i] == khi;
                            assert(i != slot as int);
                            assert(old(self).vals@[i] != GFF_NOT_FOUND
                                && old(self).keys_lo@[i] == klo
                                && old(self).keys_hi@[i] == khi);
                        }
                        if index_has_key(old(self), klo, khi) {
                            let i = choose|i: int| 0 <= i < old(self).cap as int
                                && old(self).vals@[i] != GFF_NOT_FOUND
                                && old(self).keys_lo@[i] == klo
                                && old(self).keys_hi@[i] == khi;
                            assert(i != slot as int);
                            assert(self.vals@[i] != GFF_NOT_FOUND
                                && self.keys_lo@[i] == klo
                                && self.keys_hi@[i] == khi);
                        }
                    }
                    assert forall|klo: u64, khi: u64, v: u32|
                        (klo != lo || khi != hi) implies
                            (index_binds(self, klo, khi, v) <==> index_binds(old(self), klo, khi, v)) by {
                        if index_binds(self, klo, khi, v) {
                            let i = choose|i: int| 0 <= i < self.cap as int
                                && self.vals@[i] == v
                                && v != GFF_NOT_FOUND
                                && self.keys_lo@[i] == klo
                                && self.keys_hi@[i] == khi;
                            assert(i != slot as int);
                            assert(old(self).vals@[i] == v
                                && old(self).keys_lo@[i] == klo
                                && old(self).keys_hi@[i] == khi);
                        }
                    }
                    assert forall|i: int, j: int|
                        0 <= i < self.cap as int && 0 <= j < self.cap as int && i != j
                        && (#[trigger] self.vals@[i]) != GFF_NOT_FOUND
                        && (#[trigger] self.vals@[j]) != GFF_NOT_FOUND
                        implies (self.keys_lo@[i] != self.keys_lo@[j] || self.keys_hi@[i] != self.keys_hi@[j]) by {
                        if i == slot as int {
                            assert(old(self).vals@[j] != GFF_NOT_FOUND);
                            if old(self).keys_lo@[j] == lo && old(self).keys_hi@[j] == hi {
                                assert(index_has_key(old(self), lo, hi));
                            }
                        } else if j == slot as int {
                            assert(old(self).vals@[i] != GFF_NOT_FOUND);
                            if old(self).keys_lo@[i] == lo && old(self).keys_hi@[i] == hi {
                                assert(index_has_key(old(self), lo, hi));
                            }
                        } else {
                            assert(old(self).vals@[i] != GFF_NOT_FOUND && old(self).vals@[j] != GFF_NOT_FOUND);
                        }
                    }
                    assert forall|i: int|
                        0 <= i < self.cap as int && (#[trigger] self.vals@[i]) != GFF_NOT_FOUND implies {
                            let h = spec_hash_slot(self.keys_lo@[i], self.keys_hi@[i], self.mask);
                            let d = spec_probe_dist(h, i, self.cap as int);
                            0 <= h && h < self.cap as int
                                && (forall|s: int| 0 <= s < d ==>
                                    self.vals@[spec_probe_slot(h, s, self.cap as int)] != GFF_NOT_FOUND)
                        } by {
                        if i == slot as int {
                            let h = spec_hash_slot(lo, hi, self.mask);
                            let d = spec_probe_dist(h, slot as int, self.cap as int);
                            assert(h == start as int);
                            assert(d == step as int);
                            assert forall|s: int| 0 <= s < d implies
                                self.vals@[spec_probe_slot(h, s, self.cap as int)] != GFF_NOT_FOUND by {
                                let ps = spec_probe_slot(h, s, self.cap as int);
                                assert(old(self).vals@[ps] != GFF_NOT_FOUND);
                            }
                        } else {
                            let h = spec_hash_slot(old(self).keys_lo@[i], old(self).keys_hi@[i], self.mask);
                            let d = spec_probe_dist(h, i, self.cap as int);
                            assert(old(self).vals@[i] != GFF_NOT_FOUND);
                            assert forall|s: int| 0 <= s < d implies
                                self.vals@[spec_probe_slot(h, s, self.cap as int)] != GFF_NOT_FOUND by {
                                let ps = spec_probe_slot(h, s, self.cap as int);
                                assert(old(self).vals@[ps] != GFF_NOT_FOUND);
                            }
                        }
                    }
                }
                return true;
            }

            if self.keys_lo[slot] == lo && self.keys_hi[slot] == hi {
                #[cfg(verus_keep_ghost)]
                proof! {
                    assert(index_has_key(old(self), lo, hi)) by {
                        assert(0 <= slot as int && (slot as int) < self.cap as int
                            && self.vals@[slot as int] != GFF_NOT_FOUND
                            && self.keys_lo@[slot as int] == lo
                            && self.keys_hi@[slot as int] == hi);
                    }
                }
                return false;
            }

            let next_slot = if slot + 1 < self.cap { slot + 1 } else { 0 };
            #[cfg(verus_keep_ghost)]
            proof! {
                if step + 1 < self.cap {
                    assert(next_slot as int == spec_probe_slot(start as int, (step + 1) as int, self.cap as int));
                }
            }
            slot = next_slot;
            step = step + 1;
        }

        // Unreachable when `self.len < self.cap`, since at least one empty slot exists.
        #[cfg(verus_keep_ghost)]
        proof! {
            let e = choose|e: int| 0 <= e < self.cap as int && self.vals@[e] == GFF_NOT_FOUND;
            let d = spec_probe_dist(start as int, e, self.cap as int);
            assert(0 <= d && d < self.cap as int);
            assert(spec_probe_slot(start as int, d, self.cap as int) == e);
            assert(self.vals@[e] != GFF_NOT_FOUND);
        }
        false
    }

    /// Look up packed label `(lo, hi)`, returning the first bound local field index or `GFF_NOT_FOUND`.
    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            index_wf(self),
        ensures
            r != GFF_NOT_FOUND ==> index_binds(self, lo, hi, r),
            r == GFF_NOT_FOUND <==> !index_has_key(self, lo, hi),
    ))]
    pub fn lookup_packed(&self, lo: u64, hi: u64) -> u32 {
        let start = gff_label_hash_slot(lo, hi, self.cap, self.mask);
        let mut slot = start;
        let mut step: usize = 0;

        while step < self.cap {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    index_wf(self),
                    start < self.cap,
                    start as int == spec_hash_slot(lo, hi, self.mask),
                    step <= self.cap,
                    slot < self.cap,
                    step < self.cap ==> slot as int == spec_probe_slot(start as int, step as int, self.cap as int),
                    forall|s: int| 0 <= s < step as int ==> (
                        self.vals@[spec_probe_slot(start as int, s, self.cap as int)] != GFF_NOT_FOUND
                        && (self.keys_lo@[spec_probe_slot(start as int, s, self.cap as int)] != lo
                            || self.keys_hi@[spec_probe_slot(start as int, s, self.cap as int)] != hi)
                    ),
                ]);
                verus_builtin::decreases(self.cap - step);
            });

            let v = self.vals[slot];
            if v == GFF_NOT_FOUND {
                #[cfg(verus_keep_ghost)]
                proof! {
                    if index_has_key(self, lo, hi) {
                        let i = choose|i: int| 0 <= i < self.cap as int
                            && self.vals@[i] != GFF_NOT_FOUND
                            && self.keys_lo@[i] == lo
                            && self.keys_hi@[i] == hi;
                        let d = spec_probe_dist(start as int, i, self.cap as int);
                        assert(spec_probe_slot(start as int, d, self.cap as int) == i);
                        if d < step as int {
                            assert(self.keys_lo@[i] != lo || self.keys_hi@[i] != hi);
                        } else if d == step as int {
                            assert(i == slot as int);
                            assert(self.vals@[i] == GFF_NOT_FOUND);
                        } else {
                            assert(0 <= step as int && (step as int) < d);
                            assert(self.vals@[spec_probe_slot(start as int, step as int, self.cap as int)] != GFF_NOT_FOUND);
                        }
                    }
                }
                return GFF_NOT_FOUND;
            }
            if self.keys_lo[slot] == lo && self.keys_hi[slot] == hi {
                #[cfg(verus_keep_ghost)]
                proof! {
                    assert(0 <= slot as int && (slot as int) < self.cap as int
                        && self.vals@[slot as int] == v
                        && v != GFF_NOT_FOUND
                        && self.keys_lo@[slot as int] == lo
                        && self.keys_hi@[slot as int] == hi);
                }
                return v;
            }
            let next_slot = if slot + 1 < self.cap { slot + 1 } else { 0 };
            #[cfg(verus_keep_ghost)]
            proof! {
                if step + 1 < self.cap {
                    assert(next_slot as int == spec_probe_slot(start as int, (step + 1) as int, self.cap as int));
                }
            }
            slot = next_slot;
            step = step + 1;
        }

        #[cfg(verus_keep_ghost)]
        proof! {
            if index_has_key(self, lo, hi) {
                let i = choose|i: int| 0 <= i < self.cap as int
                    && self.vals@[i] != GFF_NOT_FOUND
                    && self.keys_lo@[i] == lo
                    && self.keys_hi@[i] == hi;
                let d = spec_probe_dist(start as int, i, self.cap as int);
                assert(0 <= d && d < self.cap as int);
                assert(spec_probe_slot(start as int, d, self.cap as int) == i);
                assert(self.keys_lo@[i] != lo || self.keys_hi@[i] != hi);
            }
        }
        GFF_NOT_FOUND
    }

    /// Convenience lookup taking raw label bytes (NUL-terminated or up to 16 bytes).
    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            index_wf(self),
        ensures
            r != GFF_NOT_FOUND ==> index_binds(self, spec_pack_label(label@).0, spec_pack_label(label@).1, r),
            r == GFF_NOT_FOUND <==> !index_has_key(self, spec_pack_label(label@).0, spec_pack_label(label@).1),
    ))]
    pub fn lookup_bytes(&self, label: &[u8]) -> u32 {
        let (lo, hi) = pack_gff_label(label);
        self.lookup_packed(lo, hi)
    }
}

/// Cache key tying a lazy struct index to both the `CResGFF*` instance and its live table pointers.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct GffStructKey {
    pub gff_ptr: usize,
    pub header_ptr: usize,
    pub fields_ptr: usize,
    pub labels_ptr: usize,
    pub field_indices_ptr: usize,
    pub struct_data_offset: u32,
    pub field_count: u32,
}

/// Outcome of [`GffIndexCache::probe`].
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum GffCacheProbe {
    /// No entry for the struct.
    Miss,
    /// The struct was refused an index ([`GffIndexCache::insert_rejected`]).
    Rejected,
    /// The struct's index answered: a local field index or `GFF_NOT_FOUND`.
    Hit(u32),
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[derive(Clone, Debug)]
struct GffCacheEntry {
    key: GffStructKey,
    /// `None` remembers a struct whose index build was abandoned, so it is not rebuilt.
    index: Option<GffLabelIndex>,
    last_used: u64,
}

/// Bounded LRU cache of lazy [`GffLabelIndex`] tables across active `CResGFF` instances.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[derive(Clone, Debug)]
pub struct GffIndexCache {
    entries: Vec<GffCacheEntry>,
    max_entries: usize,
    clock: u64,
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
impl GffIndexCache {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub const fn new(max_entries: usize) -> Self {
        Self {
            entries: Vec::new(),
            max_entries,
            clock: 0,
        }
    }

    #[inline]
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    #[inline]
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Advance the monotonic LRU clock, re-ranking existing timestamps into `1..=entries.len()`
    /// before `u64::MAX` would wrap so LRU order is never inverted.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn next_timestamp(&mut self) -> u64 {
        if self.clock == u64::MAX {
            let n = self.entries.len();
            let mut order: Vec<usize> = (0..n).collect();
            order.sort_by(|&a, &b| {
                self.entries[a]
                    .last_used
                    .cmp(&self.entries[b].last_used)
                    .then_with(|| a.cmp(&b))
            });
            for (rank, &idx) in order.iter().enumerate() {
                self.entries[idx].last_used = (rank as u64) + 1;
            }
            self.clock = n as u64;
        }
        self.clock += 1;
        self.clock
    }

    /// Look `(lo, hi)` up in the entry cached for `key`, telling a missing entry from a
    /// struct that was refused an index.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn probe(&mut self, key: GffStructKey, lo: u64, hi: u64) -> GffCacheProbe {
        let mut i = 0;
        while i < self.entries.len() {
            if self.entries[i].key == key {
                let now = self.next_timestamp();
                self.entries[i].last_used = now;
                return match &self.entries[i].index {
                    Some(index) => GffCacheProbe::Hit(index.lookup_packed(lo, hi)),
                    None => GffCacheProbe::Rejected,
                };
            }
            i += 1;
        }
        GffCacheProbe::Miss
    }

    /// [`Self::probe`] reduced to the index's answer (`None` for a miss or a rejected struct).
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn lookup(&mut self, key: GffStructKey, lo: u64, hi: u64) -> Option<u32> {
        match self.probe(key, lo, hi) {
            GffCacheProbe::Hit(v) => Some(v),
            GffCacheProbe::Miss | GffCacheProbe::Rejected => None,
        }
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn insert(&mut self, key: GffStructKey, index: GffLabelIndex) {
        self.insert_entry(key, Some(index));
    }

    /// Remember that `key` must not be indexed; the entry takes an LRU slot like any other.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn insert_rejected(&mut self, key: GffStructKey) {
        self.insert_entry(key, None);
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn insert_entry(&mut self, key: GffStructKey, index: Option<GffLabelIndex>) {
        if self.max_entries == 0 {
            return;
        }
        let now = self.next_timestamp();

        let mut i = 0;
        while i < self.entries.len() {
            if self.entries[i].key == key {
                self.entries[i].index = index;
                self.entries[i].last_used = now;
                return;
            }
            i += 1;
        }

        if self.entries.len() < self.max_entries {
            self.entries.push(GffCacheEntry {
                key,
                index,
                last_used: now,
            });
            return;
        }

        // Evict least-recently-used slot
        let mut victim = 0usize;
        let mut oldest = self.entries[0].last_used;
        let mut j = 1usize;
        while j < self.entries.len() {
            if self.entries[j].last_used < oldest {
                oldest = self.entries[j].last_used;
                victim = j;
            }
            j += 1;
        }
        self.entries[victim] = GffCacheEntry {
            key,
            index,
            last_used: now,
        };
    }

    /// Evict all cached struct indices belonging to `gff_ptr`.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn invalidate_gff(&mut self, gff_ptr: usize) {
        let mut i = 0;
        while i < self.entries.len() {
            if self.entries[i].key.gff_ptr == gff_ptr {
                self.entries.swap_remove(i);
            } else {
                i += 1;
            }
        }
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn clear(&mut self) {
        self.entries.clear();
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
impl Default for GffIndexCache {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn default() -> Self {
        Self::new(GFF_CACHE_MAX_ENTRIES)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pack_label_stops_at_nul_and_zero_pads() {
        let (a_lo, a_hi) = pack_gff_label(b"Tag\0GARBAGE_AFTER_NUL");
        let (b_lo, b_hi) = pack_gff_label(b"Tag");
        assert_eq!((a_lo, a_hi), (b_lo, b_hi));
        assert_eq!(a_hi, 0);

        // Exactly 16 non-NUL bytes (truncated at 16)
        let (c_lo, c_hi) = pack_gff_label(b"0123456789ABCDEFextra");
        let (d_lo, d_hi) = pack_gff_label(b"0123456789ABCDEF");
        assert_eq!((c_lo, c_hi), (d_lo, d_hi));
        assert_ne!(c_hi, 0);

        assert_eq!(pack_gff_label(b""), (0, 0));
        assert_eq!(pack_gff_label(b"\0abc"), (0, 0));
    }

    #[test]
    fn offset_validators_reject_u32_wraparound() {
        assert_eq!(gff_field_index_byte_offset(0, 10, 40, 9), Some(36));
        assert_eq!(gff_field_index_byte_offset(0, 10, 40, 10), None);
        assert_eq!(gff_field_index_byte_offset(u32::MAX - 2, 10, u32::MAX, 0), None);
        assert_eq!(gff_field_index_byte_offset(4, 2, 8, 1), None);
        assert!(gff_field_indices_span_valid(0, 1, 0));
        assert!(gff_field_indices_span_valid(0, 10, 40));
        assert!(!gff_field_indices_span_valid(u32::MAX - 4, 4, u32::MAX));
        assert_eq!(gff_struct_byte_offset(0, 1), Some(0));
        assert_eq!(gff_struct_byte_offset(1, 1), None);
        assert_eq!(gff_field_byte_offset(2, 3), Some(24));
        assert_eq!(gff_label_byte_offset(5, 6), Some(80));
    }

    #[test]
    fn label_index_preserves_first_match_on_duplicates_and_handles_collisions() {
        let mut idx = GffLabelIndex::with_capacity_for(32).unwrap();
        let (t_lo, t_hi) = pack_gff_label(b"TemplateResRef");
        let (tag_lo, tag_hi) = pack_gff_label(b"Tag");

        assert!(idx.insert_first(t_lo, t_hi, 2));
        // Duplicate must NOT overwrite earlier local index 2
        assert!(!idx.insert_first(t_lo, t_hi, 9));
        assert!(idx.insert_first(tag_lo, tag_hi, 5));

        assert_eq!(idx.lookup_bytes(b"TemplateResRef"), 2);
        assert_eq!(idx.lookup_bytes(b"TemplateResRef\0ignored"), 2);
        assert_eq!(idx.lookup_bytes(b"Tag"), 5);
        assert_eq!(idx.lookup_bytes(b"Missing"), GFF_NOT_FOUND);

        // Stress insert 24 distinct labels to exercise linear probing chains
        for i in 0..24u32 {
            let label = [b'F', b'i', b'e', b'l', b'd', b'_', b'A' + (i as u8), 0];
            let (lo, hi) = pack_gff_label(&label);
            assert!(idx.insert_first(lo, hi, 100 + i));
        }
        for i in 0..24u32 {
            let label = [b'F', b'i', b'e', b'l', b'd', b'_', b'A' + (i as u8), 0];
            assert_eq!(idx.lookup_bytes(&label), 100 + i);
        }
    }

    #[test]
    fn cache_lru_eviction_and_gff_invalidation() {
        let mut cache = GffIndexCache::new(2);
        let mk_key = |gff: usize, off: u32| GffStructKey {
            gff_ptr: gff,
            header_ptr: 0x100,
            fields_ptr: 0x200,
            labels_ptr: 0x300,
            field_indices_ptr: 0x400,
            struct_data_offset: off,
            field_count: 10,
        };
        let mk_idx = |name: &[u8], val: u32| {
            let mut idx = GffLabelIndex::with_capacity_for(10).unwrap();
            let (lo, hi) = pack_gff_label(name);
            idx.insert_first(lo, hi, val);
            idx
        };

        let k1 = mk_key(1, 0);
        let k2 = mk_key(1, 40);
        let k3 = mk_key(2, 0);

        cache.insert(k1, mk_idx(b"Alpha", 1));
        cache.insert(k2, mk_idx(b"Beta", 2));
        // Touch k1 so k2 becomes LRU
        let (a_lo, a_hi) = pack_gff_label(b"Alpha");
        assert_eq!(cache.lookup(k1, a_lo, a_hi), Some(1));

        // Insert k3 -> evicts k2, keeps k1 and k3
        cache.insert(k3, mk_idx(b"Gamma", 3));
        assert_eq!(cache.len(), 2);
        let (b_lo, b_hi) = pack_gff_label(b"Beta");
        let (g_lo, g_hi) = pack_gff_label(b"Gamma");
        assert_eq!(cache.lookup(k2, b_lo, b_hi), None);
        assert_eq!(cache.lookup(k1, a_lo, a_hi), Some(1));
        assert_eq!(cache.lookup(k3, g_lo, g_hi), Some(3));

        // Invalidating gff 1 removes k1 but leaves k3 intact
        cache.invalidate_gff(1);
        assert_eq!(cache.len(), 1);
        assert_eq!(cache.lookup(k1, a_lo, a_hi), None);
        assert_eq!(cache.lookup(k3, g_lo, g_hi), Some(3));
    }

    #[test]
    fn cache_remembers_rejected_struct_and_replaces_it_on_insert() {
        let key = |n: usize| GffStructKey {
            gff_ptr: 0x1000,
            header_ptr: 0x2000,
            fields_ptr: 0x3000,
            labels_ptr: 0x4000,
            field_indices_ptr: 0x5000,
            struct_data_offset: (n * 64) as u32,
            field_count: 16,
        };
        let (lo, hi) = pack_gff_label(b"Tag");
        let mut cache = GffIndexCache::new(2);
        assert_eq!(cache.probe(key(0), lo, hi), GffCacheProbe::Miss);

        cache.insert_rejected(key(0));
        assert_eq!(cache.len(), 1);
        assert_eq!(cache.probe(key(0), lo, hi), GffCacheProbe::Rejected);
        assert_eq!(cache.lookup(key(0), lo, hi), None);

        // A rejected entry is an ordinary LRU entry: other keys miss, and it is evicted in turn.
        let mut idx = GffLabelIndex::with_capacity_for(16).unwrap();
        assert!(idx.insert_first(lo, hi, 3));
        cache.insert(key(1), idx.clone());
        assert_eq!(cache.probe(key(1), lo, hi), GffCacheProbe::Hit(3));
        assert_eq!(cache.probe(key(0), lo, hi), GffCacheProbe::Rejected);
        cache.insert(key(2), idx.clone());
        assert_eq!(cache.len(), 2);
        assert_eq!(cache.probe(key(1), lo, hi), GffCacheProbe::Miss);
        assert_eq!(cache.probe(key(0), lo, hi), GffCacheProbe::Rejected);

        // Inserting an index under a rejected key replaces the mark.
        cache.insert(key(0), idx);
        assert_eq!(cache.probe(key(0), lo, hi), GffCacheProbe::Hit(3));

        cache.insert_rejected(key(2));
        cache.invalidate_gff(0x1000);
        assert!(cache.is_empty());
    }
}

#[cfg(test)]
mod edge_case_tests {
    use super::*;

    #[test]
    fn pack_gff_label_exact_little_endian_oracle() {
        assert_eq!(pack_gff_label(b""), (0, 0));
        assert_eq!(pack_gff_label(b"A"), (0x0000_0000_0000_0041u64, 0u64));
        assert_eq!(
            pack_gff_label(b"ABCDEFGH"),
            (0x4847_4645_4443_4241u64, 0u64)
        );
        assert_eq!(
            pack_gff_label(b"0123456789ABCDEF"),
            (0x3736_3534_3332_3130u64, 0x4645_4443_4241_3938u64)
        );
        assert_eq!(
            pack_gff_label(b"0123456789ABCDEFXYZ"),
            (0x3736_3534_3332_3130u64, 0x4645_4443_4241_3938u64)
        );
        // High-bit non-ASCII bytes and interior NUL truncation.
        assert_eq!(
            pack_gff_label(&[0x80, 0xFF, 0x01, 0xFE, 0x00, 0x99, 0xAA]),
            (0x0000_0000_FE01_FF80u64, 0u64)
        );
    }

    #[test]
    fn offset_validators_exhaustive_boundaries() {
        assert_eq!(gff_field_index_byte_offset(0, 0, 0, 0), None);
        assert_eq!(gff_field_index_byte_offset(0, 1, 3, 0), None);
        assert_eq!(gff_field_index_byte_offset(0, 1, 4, 0), Some(0));
        assert_eq!(gff_field_index_byte_offset(u32::MAX, 1, u32::MAX, 0), None);
        assert_eq!(gff_field_index_byte_offset(u32::MAX - 4, 2, u32::MAX, 0), Some((u32::MAX - 4) as usize));
        assert_eq!(gff_field_index_byte_offset(u32::MAX - 4, 2, u32::MAX, 1), None);
        assert_eq!(gff_field_index_byte_offset(100, 2, 50, 0), None);

        assert!(gff_field_indices_span_valid(u32::MAX, 0, 0));
        assert!(gff_field_indices_span_valid(u32::MAX, 1, 0));
        assert!(!gff_field_indices_span_valid(0, 2, 7));
        assert!(gff_field_indices_span_valid(0, 2, 8));
        assert!(!gff_field_indices_span_valid(u32::MAX - 7, 2, u32::MAX));
        assert!(gff_field_indices_span_valid(u32::MAX - 8, 2, u32::MAX));

        assert_eq!(gff_struct_byte_offset(0, 0), None);
        assert_eq!(gff_struct_byte_offset(u32::MAX, u32::MAX), None);
        assert_eq!(gff_field_byte_offset(0, 0), None);
        assert_eq!(gff_field_byte_offset(u32::MAX, u32::MAX), None);
        assert_eq!(gff_label_byte_offset(0, 0), None);
        assert_eq!(gff_label_byte_offset(u32::MAX, u32::MAX), None);
    }

    #[test]
    fn label_index_fills_to_cap_minus_one_with_wraparound_probes() {
        // Capacity 16 holds at most 15 entries (keeps >= 1 empty terminator slot).
        let mut idx = GffLabelIndex::with_capacity_for(8).unwrap();
        assert_eq!(idx.cap, GFF_MIN_CAP);

        // Insert 15 distinct keys whose hash buckets wrap around slot 15 -> 0.
        let mut inserted_keys = Vec::new();
        for i in 0..(GFF_MIN_CAP - 1) as u32 {
            let lo = 0x1000_0000u64 + (i as u64);
            let hi = (i as u64) << 16;
            assert!(idx.insert_first(lo, hi, i), "failed at i={i}");
            // Duplicate insert must fail and preserve first value.
            assert!(!idx.insert_first(lo, hi, i + 100));
            inserted_keys.push((lo, hi, i));
        }
        assert_eq!(idx.len, GFF_MIN_CAP - 1);

        // 16th distinct key is cleanly refused (len + 1 >= cap) without infinite probing.
        assert!(!idx.insert_first(0x9999_9999u64, 0x8888_8888u64, 999));

        // Every inserted key resolves to its first value; absent key returns GFF_NOT_FOUND.
        for &(lo, hi, expected) in &inserted_keys {
            assert_eq!(idx.lookup_packed(lo, hi), expected);
        }
        assert_eq!(idx.lookup_packed(0x9999_9999u64, 0x8888_8888u64), GFF_NOT_FOUND);
    }

    #[test]
    fn choose_capacity_and_cache_edge_cases() {
        assert_eq!(choose_index_capacity(0), GFF_MIN_CAP);
        assert_eq!(choose_index_capacity(1), GFF_MIN_CAP);
        assert_eq!(choose_index_capacity(8), GFF_MIN_CAP);
        assert_eq!(choose_index_capacity(9), 32);
        assert_eq!(choose_index_capacity(GFF_MAX_INDEX_FIELDS), GFF_MAX_CAP);
        assert!(GffLabelIndex::with_capacity_for(GFF_MAX_INDEX_FIELDS + 1).is_none());

        let mk_key = |gff: usize, off: u32| GffStructKey {
            gff_ptr: gff,
            header_ptr: 0x100,
            fields_ptr: 0x200,
            labels_ptr: 0x300,
            field_indices_ptr: 0x400,
            struct_data_offset: off,
            field_count: 10,
        };
        let mk_idx = |name: &[u8], val: u32| {
            let mut idx = GffLabelIndex::with_capacity_for(10).unwrap();
            let (lo, hi) = pack_gff_label(name);
            idx.insert_first(lo, hi, val);
            idx
        };

        // Zero-capacity cache drops inserts cleanly.
        let mut zero = GffIndexCache::new(0);
        zero.insert(mk_key(1, 0), mk_idx(b"A", 0));
        assert!(zero.is_empty());

        // Single-entry cache evicts on second key and updates in-place on same key.
        let mut one = GffIndexCache::new(1);
        let k1 = mk_key(1, 0);
        let k2 = mk_key(1, 40);
        one.insert(k1, mk_idx(b"A", 1));
        one.insert(k1, mk_idx(b"A", 7));
        let (a_lo, a_hi) = pack_gff_label(b"A");
        assert_eq!(one.len(), 1);
        assert_eq!(one.lookup(k1, a_lo, a_hi), Some(7));
        one.insert(k2, mk_idx(b"B", 2));
        assert_eq!(one.len(), 1);
        assert_eq!(one.lookup(k1, a_lo, a_hi), None);

        // invalidate_gff removes ALL structs for a GFF even when adjacent entries swap-remove.
        let mut multi = GffIndexCache::new(4);
        multi.insert(mk_key(10, 0), mk_idx(b"A", 1));
        multi.insert(mk_key(10, 40), mk_idx(b"A", 2));
        multi.insert(mk_key(20, 0), mk_idx(b"A", 3));
        multi.insert(mk_key(10, 80), mk_idx(b"A", 4));
        multi.invalidate_gff(10);
        assert_eq!(multi.len(), 1);
        assert_eq!(multi.lookup(mk_key(20, 0), a_lo, a_hi), Some(3));
        multi.clear();
        assert!(multi.is_empty());
    }

    #[test]
    fn hash_mixer_distributes_similar_labels_and_every_byte_position() {
        use alloc::collections::BTreeSet;

        for &cap in &[16usize, 64, 256] {
            let mask = cap - 1;
            let min_10 = if cap == 16 { 4 } else { 6 };
            let min_24 = if cap == 16 { 8 } else if cap == 64 { 14 } else { 16 };
            let min_16 = if cap == 16 { 4 } else if cap == 64 { 6 } else { 8 };

            // `Var0..Var9` differ ONLY at byte 3 (previously collapsed to 1 bucket!).
            let mut var_buckets = BTreeSet::new();
            for d in 0..10u8 {
                let lbl = [b'V', b'a', b'r', b'0' + d];
                let (lo, hi) = pack_gff_label(&lbl);
                var_buckets.insert(gff_label_hash_slot(lo, hi, cap, mask));
            }
            assert!(
                var_buckets.len() >= min_10,
                "Var0..Var9 clustered in cap={cap}: only {} buckets",
                var_buckets.len()
            );

            // `Mod_Var0..Mod_Var9` differ ONLY at byte 7 (top byte of `lo`).
            let mut mod_buckets = BTreeSet::new();
            for d in 0..10u8 {
                let lbl = [b'M', b'o', b'd', b'_', b'V', b'a', b'r', b'0' + d];
                let (lo, hi) = pack_gff_label(&lbl);
                mod_buckets.insert(gff_label_hash_slot(lo, hi, cap, mask));
            }
            assert!(
                mod_buckets.len() >= min_10,
                "Mod_Var0..Mod_Var9 clustered in cap={cap}: only {} buckets",
                mod_buckets.len()
            );

            // `Field_A..Field_X` (24 labels differing at byte 6).
            let mut field_buckets = BTreeSet::new();
            for i in 0..24u8 {
                let lbl = [b'F', b'i', b'e', b'l', b'd', b'_', b'A' + i];
                let (lo, hi) = pack_gff_label(&lbl);
                field_buckets.insert(gff_label_hash_slot(lo, hi, cap, mask));
            }
            assert!(
                field_buckets.len() >= min_24,
                "Field_A..Field_X clustered in cap={cap}: only {} buckets",
                field_buckets.len()
            );

            // Varying every single byte position 0..16 in a 16-byte label must spread across buckets.
            for pos in 0..16usize {
                let mut pos_buckets = BTreeSet::new();
                for delta in 0..16u8 {
                    let mut lbl = [b'a'; 16];
                    lbl[pos] = b'a' + delta;
                    let (lo, hi) = pack_gff_label(&lbl);
                    pos_buckets.insert(gff_label_hash_slot(lo, hi, cap, mask));
                }
                assert!(
                    pos_buckets.len() >= min_16,
                    "byte pos={pos} poorly mixed in cap={cap}: only {} buckets",
                    pos_buckets.len()
                );
            }
        }
    }

    /// Clean-room linear scan oracle over raw label slices (case-sensitive, NUL-terminated, max 16 bytes).
    fn linear_scan_raw_labels(fields: &[Vec<u8>], query: &[u8]) -> u32 {
        fn norm16(s: &[u8]) -> [u8; 16] {
            let mut out = [0u8; 16];
            for (i, &b) in s.iter().take(16).enumerate() {
                if b == 0 {
                    break;
                }
                out[i] = b;
            }
            out
        }
        let target = norm16(query);
        for (idx, f) in fields.iter().enumerate() {
            if norm16(f) == target {
                return idx as u32;
            }
        }
        GFF_NOT_FOUND
    }

    #[test]
    fn randomized_differential_oracle_against_linear_scan() {
        let mut state: u64 = 0xCAFE_BABE_1234_5679;
        let mut next_u64 = || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };

        let counts: &[u32] = if cfg!(miri) {
            &[8, 16, 64]
        } else {
            &[8, 16, 64, 256, 512]
        };

        for &field_count in counts {
            let mut fields: Vec<Vec<u8>> = Vec::with_capacity(field_count as usize);
            // Seed explicit adversarial edge labels first.
            fields.push(b"Tag".to_vec());
            fields.push(b"tag".to_vec()); // case-sensitive -> distinct!
            fields.push(b"Tag\0TRAILING".to_vec()); // duplicate of index 0 -> index 0 must win!
            fields.push(b"".to_vec()); // empty label
            fields.push(b"\0ignored".to_vec()); // duplicate of empty label at index 3!
            fields.push(b"0123456789abcdef_EXTRA_1".to_vec());
            fields.push(b"0123456789abcdef_EXTRA_2".to_vec()); // duplicate after 16-byte truncation -> index 5 wins!
            fields.push(b"0123456789abcdeF".to_vec()); // differs in case at byte 15 -> distinct!

            while fields.len() < field_count as usize {
                let kind = next_u64() % 5;
                if kind == 0 && !fields.is_empty() {
                    // Duplicate an earlier field with optional trailing NUL garbage.
                    let pick = (next_u64() as usize) % fields.len();
                    let mut dup = fields[pick].clone();
                    if dup.len() < 16 {
                        dup.push(0);
                        dup.push(b'Z');
                    }
                    fields.push(dup);
                } else {
                    let len = (next_u64() % 22) as usize;
                    let mut lbl = Vec::with_capacity(len);
                    for _ in 0..len {
                        let r = (next_u64() % 30) as u8;
                        let b = if r == 0 {
                            0u8
                        } else if r < 14 {
                            b'a' + (r - 1)
                        } else if r < 27 {
                            b'A' + (r - 14)
                        } else {
                            b'0' + (r - 27)
                        };
                        lbl.push(b);
                    }
                    fields.push(lbl);
                }
            }

            let mut idx = GffLabelIndex::with_capacity_for(field_count).unwrap();
            assert!(idx.cap.is_power_of_two());
            assert!(idx.cap >= (field_count as usize) * 2 || idx.cap == GFF_MAX_CAP);

            for (i, f) in fields.iter().enumerate() {
                let (lo, hi) = pack_gff_label(f);
                let _ = idx.insert_first(lo, hi, i as u32);
            }

            // Query every inserted label, its NUL-truncated / extended variants, and random absent keys.
            for f in &fields {
                assert_eq!(
                    idx.lookup_bytes(f),
                    linear_scan_raw_labels(&fields, f),
                    "mismatch for field_count={field_count} f={f:?}"
                );
            }
            for probe in 0..64u32 {
                let q = [
                    b'Q',
                    b'_',
                    b'A' + ((probe % 26) as u8),
                    b'0' + (((probe / 26) % 10) as u8),
                    b'z',
                ];
                assert_eq!(idx.lookup_bytes(&q), linear_scan_raw_labels(&fields, &q));
            }
            assert_eq!(idx.lookup_bytes(b"Tag"), 0);
            assert_eq!(idx.lookup_bytes(b"tag"), 1);
            assert_eq!(idx.lookup_bytes(b""), 3);
            assert_eq!(idx.lookup_bytes(b"0123456789abcdef"), 5);
            assert_eq!(idx.lookup_bytes(b"0123456789abcdeF"), 7);
        }
    }

    #[test]
    fn explicit_cap_minus_one_wraparound_chain_not_found_guard_and_alignment() {
        // Brute-force 7 distinct keys all hashing to slot `cap - 1` (15) in a cap=16 table.
        let cap = GFF_MIN_CAP;
        let mask = cap - 1;
        let mut chain_keys: Vec<(u64, u64)> = Vec::new();
        let mut nonce: u64 = 1;
        while chain_keys.len() < 7 {
            let lo = nonce.wrapping_mul(0x0101_0101_0101_0101);
            let hi = nonce << 8;
            if gff_label_hash_slot(lo, hi, cap, mask) == mask && !chain_keys.contains(&(lo, hi)) {
                chain_keys.push((lo, hi));
            }
            nonce += 1;
        }

        let mut idx = GffLabelIndex::with_capacity_for(8).unwrap();
        assert_eq!(idx.cap, cap);

        // Runtime guard: inserting GFF_NOT_FOUND must return false without mutating table state!
        let (bad_lo, bad_hi) = chain_keys[0];
        assert!(!idx.insert_first(bad_lo, bad_hi, GFF_NOT_FOUND));
        assert_eq!(idx.len, 0);
        assert_eq!(idx.lookup_packed(bad_lo, bad_hi), GFF_NOT_FOUND);

        // Insert first 6 keys -> must wrap slots 15 -> 0 -> 1 -> 2 -> 3 -> 4!
        for (i, &(lo, hi)) in chain_keys[..6].iter().enumerate() {
            assert!(idx.insert_first(lo, hi, (i as u32) + 10));
            assert!(!idx.insert_first(lo, hi, GFF_NOT_FOUND));
        }
        assert_eq!(idx.len, 6);
        assert_eq!(idx.vals[15], 10);
        assert_eq!(idx.vals[0], 11);
        assert_eq!(idx.vals[1], 12);
        assert_eq!(idx.vals[2], 13);
        assert_eq!(idx.vals[3], 14);
        assert_eq!(idx.vals[4], 15);
        assert_eq!(idx.vals[5], GFF_NOT_FOUND);

        for (i, &(lo, hi)) in chain_keys[..6].iter().enumerate() {
            assert_eq!(idx.lookup_packed(lo, hi), (i as u32) + 10);
        }
        // 7th colliding key must probe across wraparound and terminate cleanly at slot 5.
        assert_eq!(idx.lookup_packed(chain_keys[6].0, chain_keys[6].1), GFF_NOT_FOUND);

        // Alignment helper tests.
        assert!(gff_field_indices_span_aligned(3, 0, 0));
        assert!(gff_field_indices_span_aligned(3, 1, 0));
        assert!(gff_field_indices_span_aligned(0, 2, 8));
        assert!(gff_field_indices_span_aligned(4, 2, 12));
        assert!(!gff_field_indices_span_aligned(1, 2, 12));
        assert!(!gff_field_indices_span_aligned(2, 2, 12));
        assert!(!gff_field_indices_span_aligned(3, 2, 12));
        assert!(!gff_field_indices_span_aligned(4, 2, 11));
        assert!(!gff_field_indices_span_aligned(u32::MAX - 3, 2, u32::MAX));
    }

    #[test]
    fn randomized_cache_differential_against_vec_lru_and_clock_wraparound() {
        const CAP: usize = 6;
        let mut cache = GffIndexCache::new(CAP);
        // Clean-room LRU oracle: index 0 is least recently used, back is most recently used.
        let mut oracle: Vec<(GffStructKey, u32)> = Vec::new();

        let mk_key = |gff: usize, off: u32| GffStructKey {
            gff_ptr: gff,
            header_ptr: 0x100,
            fields_ptr: 0x200,
            labels_ptr: 0x300,
            field_indices_ptr: 0x400,
            struct_data_offset: off,
            field_count: 10,
        };
        let (lbl_lo, lbl_hi) = pack_gff_label(b"Target");
        let mk_idx = |val: u32| {
            let mut idx = GffLabelIndex::with_capacity_for(10).unwrap();
            idx.insert_first(lbl_lo, lbl_hi, val);
            idx
        };

        let keys: Vec<GffStructKey> = (0..12usize)
            .map(|i| mk_key(1 + (i % 3), ((i / 3) as u32) * 40))
            .collect();

        let mut state: u64 = 0x1357_9BDF_2468_ACE1;
        let ops = if cfg!(miri) { 180usize } else { 400usize };
        for step in 0..ops {
            // Deliberately force clock near/at u64::MAX multiple times during the run!
            if step == 40 || step == 120 || step == 250 {
                cache.clock = u64::MAX;
            } else if step == 80 {
                cache.clock = u64::MAX - 1;
            }

            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            let k = keys[(state as usize) % keys.len()];
            match ((state >> 32) as usize) % 10 {
                0..=4 => {
                    let val = (step as u32) + 1;
                    cache.insert(k, mk_idx(val));
                    if let Some(pos) = oracle.iter().position(|(ok, _)| *ok == k) {
                        oracle.remove(pos);
                    } else if oracle.len() == CAP {
                        oracle.remove(0);
                    }
                    oracle.push((k, val));
                }
                5..=7 => {
                    let got = cache.lookup(k, lbl_lo, lbl_hi);
                    let exp = if let Some(pos) = oracle.iter().position(|(ok, _)| *ok == k) {
                        let pair = oracle.remove(pos);
                        oracle.push(pair);
                        Some(pair.1)
                    } else {
                        None
                    };
                    assert_eq!(got, exp, "lookup mismatch at step={step}");
                }
                8 => {
                    let gff = 1 + (((state >> 48) as usize) % 3);
                    cache.invalidate_gff(gff);
                    oracle.retain(|(ok, _)| ok.gff_ptr != gff);
                }
                _ => {
                    cache.clear();
                    oracle.clear();
                }
            }
            assert_eq!(cache.len(), oracle.len(), "len mismatch at step={step}");
            assert_eq!(cache.is_empty(), oracle.is_empty());
        }

        // Explicit clock == u64::MAX wraparound non-inversion test:
        // Fill 2-slot cache [k0 (older), k1 (newer)], set clock = u64::MAX, touch k0,
        // then insert k2 -> MUST evict k1 (NOT k0!).
        let mut wrap = GffIndexCache::new(2);
        wrap.insert(keys[0], mk_idx(100));
        wrap.insert(keys[1], mk_idx(200));
        wrap.clock = u64::MAX;
        assert_eq!(wrap.lookup(keys[0], lbl_lo, lbl_hi), Some(100));
        wrap.insert(keys[2], mk_idx(300));
        assert_eq!(wrap.lookup(keys[0], lbl_lo, lbl_hi), Some(100));
        assert_eq!(wrap.lookup(keys[2], lbl_lo, lbl_hi), Some(300));
        assert_eq!(wrap.lookup(keys[1], lbl_lo, lbl_hi), None);
    }
}
