//! Verus-verified pure-Rust `C2DA` lookup acceleration structures, ASCII numeric
//! parsers, and generation-tracked pointer registry.
//!
//! Provides O(1) power-of-two case-insensitive ASCII hash tables for column and row
//! labels (preserving vanilla first-match order on duplicates), overflow-free flat
//! cell indexing, exact NWN `C2DA` integer/float parsers, and an LRU-bounded slot
//! registry with generation tracking and O(1) pointer hint dispatch.

extern crate alloc;

use alloc::vec;
use alloc::vec::Vec;

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

/// Maximum row count accepted into a cached `TwoDaIndex`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_2DA_ROWS: usize = 262_144;

/// Maximum column count accepted into a cached `TwoDaIndex`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_2DA_COLS: usize = 4_096;

/// Maximum flattened cell count (`num_rows * num_cols`) pre-parsed per `TwoDaIndex`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_2DA_CELLS: usize = 4_194_304;

/// Maximum packed label byte arena size per `NameHashTable`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_NAME_BYTES: usize = 16_777_216;

/// Minimum bucket count for a `NameHashTable` (power of two).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MIN_HASH_CAP: usize = 4;

/// Maximum bucket count for a `NameHashTable` (power of two, `>= 2 * MAX_2DA_ROWS`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_HASH_CAP: usize = 1_048_576;

/// Maximum single cell or label byte length accepted from live engine memory.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_CELL_STR_BYTES: usize = 65_536;

/// Number of simultaneously resident `C2DA` tables retained in the LRU registry.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const REGISTRY_SLOTS: usize = 256;

/// Power-of-two size of the direct-mapped O(1) pointer hint table.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const REGISTRY_FAST_SIZE: usize = 512;

/// Bitmask for `REGISTRY_FAST_SIZE` (`512 - 1`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const REGISTRY_FAST_MASK: u32 = 511;

/// Token kind returned by [`scan_nwn_float_token`]: non-numeric / zero.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FLOAT_TOK_ZERO: u8 = 0;

/// Token kind returned by [`scan_nwn_float_token`]: decimal mantissa (+ optional exponent).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FLOAT_TOK_NUMBER: u8 = 1;

/// Token kind returned by [`scan_nwn_float_token`]: `inf` / `infinity`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FLOAT_TOK_INF: u8 = 2;

/// Token kind returned by [`scan_nwn_float_token`]: `nan`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FLOAT_TOK_NAN: u8 = 3;

/// Token kind returned by [`scan_nwn_float_token`]: C99 hexadecimal float (`0x`/`0X`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FLOAT_TOK_HEX: u8 = 4;

/// Span of one label stored inside a [`NameHashTable`]'s contiguous byte arena.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NameSpan {
    pub start: usize,
    pub len: usize,
}

/// Open-addressed power-of-two case-insensitive ASCII string hash table.
///
/// Entries are appended in ascending index order (`0, 1, ...`); duplicate keys keep the
/// lowest index so lookups match linear first-match scans.
#[derive(Clone, Debug)]
pub struct NameHashTable {
    pub bytes: Vec<u8>,
    pub spans: Vec<NameSpan>,
    pub buckets: Vec<i32>,
    pub hashes: Vec<u64>,
    /// Hash seed, fixed for the table's lifetime.
    pub seed: u64,
    /// Linear-probe steps spent by successful [`NameHashTable::push_entry`] calls (saturating).
    pub probe_steps: usize,
}

/// Structural fingerprint of a live `C2DA` instance used to detect reloads or pointer reuse.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TwoDaFingerprint {
    pub array_data: usize,
    pub row_label: usize,
    pub col_label: usize,
    pub num_rows: usize,
    pub num_cols: usize,
    pub default_ptr: usize,
    pub default_len: u32,
}

/// Pre-parsed integer cell entry (`valid == false` represents a blank/empty cell).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TwoDaIntCell {
    pub valid: bool,
    pub value: i32,
}

/// Pre-parsed float cell entry storing raw IEEE-754 `f32` bits (`valid == false` represents blank).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TwoDaFloatCell {
    pub valid: bool,
    pub bits: u32,
}

impl TwoDaFloatCell {
    #[inline]
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn value(self) -> f32 {
        f32::from_bits(self.bits)
    }
}

/// Result of scanning an ASCII float prefix matching `strtod` tokenization rules.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FloatToken {
    pub kind: u8,
    pub start: usize,
    pub end: usize,
    pub neg: bool,
    pub has_exp: bool,
    pub digit_count: usize,
}

/// Immutable-after-load cached index for one `C2DA` table.
#[derive(Clone, Debug)]
pub struct TwoDaIndex {
    pub fingerprint: TwoDaFingerprint,
    pub num_rows: usize,
    pub num_cols: usize,
    pub cols: NameHashTable,
    pub rows: NameHashTable,
    pub default_int: i32,
    pub default_float_bits: u32,
    pub has_int_cache: bool,
    pub has_float_cache: bool,
    pub int_cells: Vec<TwoDaIntCell>,
    pub float_cells: Vec<TwoDaFloatCell>,
    /// The name index could not be built for this fingerprint; the entry only records that.
    pub names_failed: bool,
    /// The integer cells (or the integer default) could not be cached for this fingerprint.
    pub int_failed: bool,
    /// The float cells could not be cached for this fingerprint.
    pub float_failed: bool,
}

/// Outcome of [`TwoDaSlotTable::allocate_slot`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SlotAllocResult {
    pub slot: usize,
    pub generation: u64,
    pub evicted: bool,
    pub evicted_ptr: usize,
    pub reused_existing: bool,
}

/// Fixed-capacity LRU slot metadata table keyed by live `C2DA*` pointer with generation tracking.
#[derive(Clone, Debug)]
pub struct TwoDaSlotTable {
    pub ptrs: Vec<usize>,
    pub gens: Vec<u64>,
    pub used: Vec<u64>,
    pub occupied: Vec<bool>,
    pub fast_slot: Vec<i32>,
    pub clock: u64,
    pub next_gen: u64,
    pub live: usize,
}

/// Complete registry pairing [`TwoDaSlotTable`] metadata with cached [`TwoDaIndex`] payloads.
#[derive(Clone, Debug)]
pub struct TwoDaRegistry {
    pub meta: TwoDaSlotTable,
    pub tables: Vec<Option<TwoDaIndex>>,
}

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExNameSpan(NameSpan);

    #[verifier::external_type_specification]
    pub struct ExNameHashTable(NameHashTable);

    #[verifier::external_type_specification]
    pub struct ExTwoDaFingerprint(TwoDaFingerprint);

    #[verifier::external_type_specification]
    pub struct ExTwoDaIntCell(TwoDaIntCell);

    #[verifier::external_type_specification]
    pub struct ExTwoDaFloatCell(TwoDaFloatCell);

    #[verifier::external_type_specification]
    pub struct ExFloatToken(FloatToken);

    #[verifier::external_type_specification]
    pub struct ExTwoDaIndex(TwoDaIndex);

    #[verifier::external_type_specification]
    pub struct ExSlotAllocResult(SlotAllocResult);

    #[verifier::external_type_specification]
    pub struct ExTwoDaSlotTable(TwoDaSlotTable);

    #[verifier::external_type_specification]
    pub struct ExTwoDaRegistry(TwoDaRegistry);

    pub open spec fn spec_ascii_lower(b: u8) -> u8 {
        if 65u8 <= b && b <= 90u8 {
            (b + 32) as u8
        } else {
            b
        }
    }

    pub open spec fn spec_eq_ignore_ascii_case(a: Seq<u8>, b: Seq<u8>) -> bool {
        a.len() == b.len()
            && forall|i: int| 0 <= i < a.len() ==> spec_ascii_lower(a[i]) == spec_ascii_lower(b[i])
    }

    pub open spec fn spec_is_pow2_u32(cap: u32) -> bool {
        cap > 0u32 && (cap & sub(cap, 1u32)) == 0u32
    }

    pub open spec fn spec_is_ascii_ws(b: u8) -> bool {
        b == 32u8 || b == 9u8 || b == 10u8 || b == 13u8 || b == 11u8 || b == 12u8
    }

    pub proof fn lemma_ascii_lower_idempotent(b: u8)
        ensures
            spec_ascii_lower(spec_ascii_lower(b)) == spec_ascii_lower(b),
    {
    }

    pub proof fn lemma_eq_ignore_ascii_case_refl(a: Seq<u8>)
        ensures
            spec_eq_ignore_ascii_case(a, a),
    {
    }

    pub proof fn lemma_eq_ignore_ascii_case_symm(a: Seq<u8>, b: Seq<u8>)
        requires
            spec_eq_ignore_ascii_case(a, b),
        ensures
            spec_eq_ignore_ascii_case(b, a),
    {
    }

    pub proof fn lemma_eq_ignore_ascii_case_trans(a: Seq<u8>, b: Seq<u8>, c: Seq<u8>)
        requires
            spec_eq_ignore_ascii_case(a, b),
            spec_eq_ignore_ascii_case(b, c),
        ensures
            spec_eq_ignore_ascii_case(a, c),
    {
    }

    pub proof fn lemma_pow2_mask_lt(val: u32, cap: u32, mask: u32)
        requires
            cap > 0u32,
            mask == sub(cap, 1u32),
            (cap & mask) == 0u32,
        ensures
            (val & mask) < cap,
    {
        assert((val & mask) < cap) by (bit_vector)
            requires cap > 0u32, mask == sub(cap, 1u32), (cap & mask) == 0u32;
    }

    pub open spec fn count_occupied(occ: Seq<bool>, hi: int) -> int
        decreases if hi > 0 { hi } else { 0 },
    {
        if hi <= 0 {
            0
        } else {
            count_occupied(occ, hi - 1) + if occ[hi - 1] { 1int } else { 0int }
        }
    }

    pub proof fn lemma_count_occupied_bounds(occ: Seq<bool>, hi: int)
        requires
            0 <= hi <= occ.len(),
        ensures
            0 <= count_occupied(occ, hi) <= hi,
        decreases hi,
    {
        if hi > 0 {
            lemma_count_occupied_bounds(occ, hi - 1);
        }
    }

    pub proof fn lemma_count_occupied_all_false(occ: Seq<bool>, hi: int)
        requires
            0 <= hi <= occ.len(),
            forall|k: int| 0 <= k < hi ==> !occ[k],
        ensures
            count_occupied(occ, hi) == 0,
        decreases hi,
    {
        if hi > 0 {
            lemma_count_occupied_all_false(occ, hi - 1);
        }
    }

    pub proof fn lemma_count_occupied_pos(occ: Seq<bool>, hi: int, idx: int)
        requires
            0 <= idx < hi <= occ.len(),
            occ[idx],
        ensures
            count_occupied(occ, hi) >= 1,
        decreases hi,
    {
        lemma_count_occupied_bounds(occ, hi - 1);
        if idx < hi - 1 {
            lemma_count_occupied_pos(occ, hi - 1, idx);
        }
    }

    pub proof fn lemma_count_occupied_lt_if_false(occ: Seq<bool>, hi: int, idx: int)
        requires
            0 <= idx < hi <= occ.len(),
            !occ[idx],
        ensures
            count_occupied(occ, hi) < hi,
        decreases hi,
    {
        lemma_count_occupied_bounds(occ, hi - 1);
        if idx < hi - 1 {
            lemma_count_occupied_lt_if_false(occ, hi - 1, idx);
        }
    }

    pub proof fn lemma_count_occupied_update(occ: Seq<bool>, hi: int, idx: int, val: bool)
        requires
            0 <= idx < hi <= occ.len(),
        ensures
            count_occupied(occ.update(idx, val), hi)
                == count_occupied(occ, hi)
                    + (if val { 1int } else { 0int })
                    - (if occ[idx] { 1int } else { 0int }),
        decreases hi,
    {
        if idx < hi - 1 {
            lemma_count_occupied_update(occ, hi - 1, idx, val);
        } else {
            lemma_count_occupied_eq_prefix(occ.update(idx, val), occ, hi - 1);
        }
    }

    pub proof fn lemma_count_occupied_eq_prefix(a: Seq<bool>, b: Seq<bool>, hi: int)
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

    pub open spec fn spec_mul64(a: u64, b: u64) -> u64 {
        (((a as int) * (b as int)) % ((u64::MAX as int) + 1)) as u64
    }

    pub open spec fn spec_fnv1a_lower_prefix(seed: u64, bytes: Seq<u8>, len: int) -> u64
        decreases if len > 0 { len } else { 0 },
    {
        if len <= 0 {
            0xCBF2_9CE4_8422_2325u64 ^ seed
        } else {
            let prev = spec_fnv1a_lower_prefix(seed, bytes, len - 1);
            let b = spec_ascii_lower(bytes[len - 1]);
            spec_mul64(prev ^ (b as u64), 0x0000_0100_0000_01B3u64)
        }
    }

    pub open spec fn spec_hash_finish(h: u64) -> u64 {
        let x = spec_mul64(h ^ (h >> 32), 0x9E37_79B9_7F4A_7C15u64);
        x ^ (x >> 29)
    }

    pub open spec fn spec_fnv1a_lower(seed: u64, bytes: Seq<u8>) -> u64 {
        spec_hash_finish(spec_fnv1a_lower_prefix(seed, bytes, bytes.len() as int))
    }

    pub proof fn lemma_fnv1a_lower_prefix_case_invariant(seed: u64, a: Seq<u8>, b: Seq<u8>, len: int)
        requires
            0 <= len <= a.len(),
            len <= b.len(),
            forall|i: int| 0 <= i < len ==> spec_ascii_lower(a[i]) == spec_ascii_lower(b[i]),
        ensures
            spec_fnv1a_lower_prefix(seed, a, len) == spec_fnv1a_lower_prefix(seed, b, len),
        decreases len,
    {
        if len > 0 {
            lemma_fnv1a_lower_prefix_case_invariant(seed, a, b, len - 1);
        }
    }

    pub proof fn lemma_fnv1a_lower_case_invariant(seed: u64, a: Seq<u8>, b: Seq<u8>)
        requires
            spec_eq_ignore_ascii_case(a, b),
        ensures
            spec_fnv1a_lower(seed, a) == spec_fnv1a_lower(seed, b),
    {
        lemma_fnv1a_lower_prefix_case_invariant(seed, a, b, a.len() as int);
    }

    pub open spec fn spec_nh_home(h: u64, cap: int) -> int {
        ((h as u32) & sub(cap as u32, 1u32)) as int
    }

    pub open spec fn spec_nh_cyc(start: int, step: int, cap: int) -> int {
        if start + step < cap {
            start + step
        } else {
            start + step - cap
        }
    }

    pub open spec fn spec_nh_dist(start: int, pos: int, cap: int) -> int {
        if pos >= start {
            pos - start
        } else {
            pos + cap - start
        }
    }

    pub proof fn lemma_nh_cyc_surjective(start: int, cap: int, pos: int)
        requires
            cap > 0,
            0 <= start < cap,
            0 <= pos < cap,
        ensures
            0 <= spec_nh_dist(start, pos, cap) < cap,
            spec_nh_cyc(start, spec_nh_dist(start, pos, cap), cap) == pos,
    {
    }

    pub proof fn lemma_pow2_inc_wrap(slot: u32, cap: u32, mask: u32)
        requires
            cap > 0u32,
            cap <= MAX_HASH_CAP as u32,
            mask == sub(cap, 1u32),
            (cap & mask) == 0u32,
            slot < cap,
        ensures
            (add(slot, 1u32) & mask) == (if add(slot, 1u32) < cap { add(slot, 1u32) } else { 0u32 }),
    {
        assert((add(slot, 1u32) & mask) == (if add(slot, 1u32) < cap { add(slot, 1u32) } else { 0u32 }))
            by (bit_vector)
            requires
                cap > 0u32,
                cap <= 1_048_576u32,
                mask == sub(cap, 1u32),
                (cap & mask) == 0u32,
                slot < cap;
    }

    pub open spec fn spec_hex_digit_val(b: u8) -> Option<u8> {
        if b'0' <= b && b <= b'9' {
            Some((b - b'0') as u8)
        } else if b'a' <= b && b <= b'f' {
            Some((b - b'a' + 10) as u8)
        } else if b'A' <= b && b <= b'F' {
            Some((b - b'A' + 10) as u8)
        } else {
            None
        }
    }

    pub open spec fn spec_hex_step(acc: u64, d: u8) -> u64 {
        if acc <= 0x0FFF_FFFFu64 {
            (acc * 16u64 + (d as u64)) as u64
        } else {
            0xFFFF_FFFFu64
        }
    }

    pub open spec fn spec_parse_hex_tail(bytes: Seq<u8>, pos: int, acc: u64) -> u64
        decreases if 0 <= pos && pos < bytes.len() { bytes.len() - pos } else { 0 },
    {
        if pos < 0 || pos >= bytes.len() {
            acc
        } else {
            match spec_hex_digit_val(bytes[pos]) {
                Some(d) => spec_parse_hex_tail(bytes, pos + 1, spec_hex_step(acc, d)),
                None => acc,
            }
        }
    }

    pub open spec fn spec_parse_nwn_hex_u32(bytes: Seq<u8>) -> u32 {
        if bytes.len() < 3 || bytes[0] != b'0' || (bytes[1] != b'x' && bytes[1] != b'X') {
            0u32
        } else {
            spec_parse_hex_tail(bytes, 2, 0u64) as u32
        }
    }

    pub open spec fn spec_skip_ws(bytes: Seq<u8>, pos: int) -> int
        decreases if 0 <= pos && pos < bytes.len() { bytes.len() - pos } else { 0 },
    {
        if pos < 0 || pos >= bytes.len() || !spec_is_ascii_ws(bytes[pos]) {
            pos
        } else {
            spec_skip_ws(bytes, pos + 1)
        }
    }

    pub open spec fn spec_parse_dec_tail(bytes: Seq<u8>, pos: int, acc: u64, limit: u64) -> u64
        decreases if 0 <= pos && pos < bytes.len() { bytes.len() - pos } else { 0 },
    {
        if pos < 0 || pos >= bytes.len() {
            acc
        } else {
            let b = bytes[pos];
            if b < b'0' || b > b'9' {
                acc
            } else {
                let d = (b - b'0') as u64;
                let next = (acc * 10u64 + d) as u64;
                let clamped = if next >= limit { limit } else { next };
                spec_parse_dec_tail(bytes, pos + 1, clamped, limit)
            }
        }
    }

    pub open spec fn spec_parse_nwn_int_decimal(bytes: Seq<u8>) -> i32 {
        let i0 = spec_skip_ws(bytes, 0);
        if i0 >= bytes.len() {
            0i32
        } else {
            let neg = bytes[i0] == b'-';
            let i1 = if bytes[i0] == b'-' || bytes[i0] == b'+' { i0 + 1 } else { i0 };
            let limit: u64 = if neg { 0x8000_0000u64 } else { 0x7FFF_FFFFu64 };
            let acc = spec_parse_dec_tail(bytes, i1, 0u64, limit);
            if neg {
                if acc >= 0x8000_0000u64 { i32::MIN } else { (-(acc as int)) as i32 }
            } else {
                acc as i32
            }
        }
    }

    pub open spec fn spec_is_ascii_digit(b: u8) -> bool {
        b'0' <= b && b <= b'9'
    }

    pub open spec fn spec_count_ascii_digits(bytes: Seq<u8>, lo: int, hi: int) -> int
        decreases if hi > lo { hi - lo } else { 0 },
    {
        if hi <= lo {
            0
        } else {
            spec_count_ascii_digits(bytes, lo, hi - 1)
                + if spec_is_ascii_digit(bytes[hi - 1]) { 1int } else { 0int }
        }
    }

    pub open spec fn spec_count_frac_digits(bytes: Seq<u8>, lo: int, hi: int, seen_dot: bool) -> int
        decreases if hi > lo { hi - lo } else { 0 },
    {
        if hi <= lo {
            0
        } else {
            let b = bytes[lo];
            if b == b'.' {
                spec_count_frac_digits(bytes, lo + 1, hi, true)
            } else if seen_dot && spec_is_ascii_digit(b) {
                1int + spec_count_frac_digits(bytes, lo + 1, hi, true)
            } else {
                spec_count_frac_digits(bytes, lo + 1, hi, seen_dot)
            }
        }
    }

    pub proof fn lemma_count_ascii_digits_bounds(bytes: Seq<u8>, lo: int, hi: int)
        requires
            0 <= lo <= hi <= bytes.len(),
        ensures
            0 <= spec_count_ascii_digits(bytes, lo, hi) <= hi - lo,
        decreases hi - lo,
    {
        if hi > lo {
            lemma_count_ascii_digits_bounds(bytes, lo, hi - 1);
        }
    }

    pub proof fn lemma_count_ascii_digits_split(bytes: Seq<u8>, lo: int, mid: int, hi: int)
        requires
            0 <= lo <= mid <= hi <= bytes.len(),
        ensures
            spec_count_ascii_digits(bytes, lo, hi)
                == spec_count_ascii_digits(bytes, lo, mid) + spec_count_ascii_digits(bytes, mid, hi),
        decreases hi - mid,
    {
        if hi > mid {
            lemma_count_ascii_digits_split(bytes, lo, mid, hi - 1);
        }
    }

    pub proof fn lemma_count_frac_le_digits(bytes: Seq<u8>, lo: int, hi: int, seen_dot: bool)
        requires
            0 <= lo <= hi <= bytes.len(),
        ensures
            0 <= spec_count_frac_digits(bytes, lo, hi, seen_dot)
                <= spec_count_ascii_digits(bytes, lo, hi),
        decreases hi - lo,
    {
        if lo < hi {
            let next_seen = seen_dot || bytes[lo] == b'.';
            lemma_count_frac_le_digits(bytes, lo + 1, hi, next_seen);
            lemma_count_ascii_digits_split(bytes, lo, lo + 1, hi);
            assert(spec_count_ascii_digits(bytes, lo, lo) == 0);
            assert(spec_count_ascii_digits(bytes, lo, lo + 1)
                == spec_count_ascii_digits(bytes, lo, lo)
                    + (if spec_is_ascii_digit(bytes[lo]) { 1int } else { 0int }));
        }
    }

    pub open spec fn spec_max_digits(k: int) -> int
        decreases if k > 0 { k } else { 0 },
    {
        if k <= 0 {
            0
        } else {
            spec_max_digits(k - 1) * 10 + 9
        }
    }

    pub proof fn lemma_max_digits_mono(a: int, b: int)
        requires
            0 <= a <= b,
        ensures
            0 <= spec_max_digits(a) <= spec_max_digits(b),
        decreases a + b,
    {
        if a < b {
            lemma_max_digits_mono(a, b - 1);
        } else if a > 0 {
            lemma_max_digits_mono(a - 1, a - 1);
        }
    }

    pub proof fn lemma_max_digits_15(k: int)
        requires
            0 <= k <= 15,
        ensures
            0 <= spec_max_digits(k) <= 999_999_999_999_999,
            k <= 14 ==> spec_max_digits(k) <= 99_999_999_999_999,
    {
        assert(spec_max_digits(0) == 0);
        assert(spec_max_digits(1) == 9);
        assert(spec_max_digits(2) == 99);
        assert(spec_max_digits(3) == 999);
        assert(spec_max_digits(4) == 9_999);
        assert(spec_max_digits(5) == 99_999);
        assert(spec_max_digits(6) == 999_999);
        assert(spec_max_digits(7) == 9_999_999);
        assert(spec_max_digits(8) == 99_999_999);
        assert(spec_max_digits(9) == 999_999_999);
        assert(spec_max_digits(10) == 9_999_999_999);
        assert(spec_max_digits(11) == 99_999_999_999);
        assert(spec_max_digits(12) == 999_999_999_999);
        assert(spec_max_digits(13) == 9_999_999_999_999);
        assert(spec_max_digits(14) == 99_999_999_999_999);
        assert(spec_max_digits(15) == 999_999_999_999_999);
        if k <= 14 {
            lemma_max_digits_mono(k, 14);
        } else {
            lemma_max_digits_mono(k, 15);
        }
    }

    pub open spec fn spec_slot_lt(used: Seq<u64>, a: int, b: int) -> bool {
        used[a] < used[b] || (used[a] == used[b] && a < b)
    }

    pub open spec fn spec_rank_count(used: Seq<u64>, occ: Seq<bool>, target: int, hi: int) -> int
        decreases if hi > 0 { hi } else { 0 },
    {
        if hi <= 0 {
            0
        } else {
            spec_rank_count(used, occ, target, hi - 1)
                + if occ[hi - 1] && spec_slot_lt(used, hi - 1, target) { 1int } else { 0int }
        }
    }

    pub proof fn lemma_rank_count_bounds(used: Seq<u64>, occ: Seq<bool>, target: int, hi: int)
        requires
            0 <= hi <= used.len(),
            used.len() == occ.len(),
        ensures
            0 <= spec_rank_count(used, occ, target, hi) <= hi,
        decreases hi,
    {
        if hi > 0 {
            lemma_rank_count_bounds(used, occ, target, hi - 1);
        }
    }

    pub proof fn lemma_rank_count_lt_slots(used: Seq<u64>, occ: Seq<bool>, target: int, hi: int)
        requires
            0 <= target < hi <= used.len(),
            used.len() == occ.len(),
        ensures
            spec_rank_count(used, occ, target, hi) < hi,
        decreases hi,
    {
        if hi - 1 > target {
            lemma_rank_count_lt_slots(used, occ, target, hi - 1);
        } else {
            lemma_rank_count_bounds(used, occ, target, hi - 1);
        }
    }

    pub proof fn lemma_rank_count_mono(used: Seq<u64>, occ: Seq<bool>, a: int, b: int, hi: int)
        requires
            0 <= hi <= used.len(),
            used.len() == occ.len(),
            0 <= a < used.len(),
            0 <= b < used.len(),
            occ[a],
            spec_slot_lt(used, a, b),
        ensures
            spec_rank_count(used, occ, a, hi) <= spec_rank_count(used, occ, b, hi),
            a < hi ==> spec_rank_count(used, occ, a, hi) < spec_rank_count(used, occ, b, hi),
        decreases hi,
    {
        if hi > 0 {
            lemma_rank_count_mono(used, occ, a, b, hi - 1);
        }
    }

    pub proof fn lemma_count_occupied_all_true(occ: Seq<bool>, hi: int)
        requires
            0 <= hi <= occ.len(),
            forall|k: int| 0 <= k < hi ==> occ[k],
        ensures
            count_occupied(occ, hi) == hi,
        decreases hi,
    {
        if hi > 0 {
            lemma_count_occupied_all_true(occ, hi - 1);
        }
    }

    impl NameHashTable {
        pub open spec fn entry_seq(&self, idx: int) -> Seq<u8> {
            let sp = self.spans@[idx];
            self.bytes@.subrange(sp.start as int, sp.start as int + sp.len as int)
        }

        pub open spec fn has_key(&self, key: Seq<u8>) -> bool {
            exists|j: int| 0 <= j < self.spans@.len()
                && spec_eq_ignore_ascii_case(#[trigger] self.entry_seq(j), key)
        }

        pub open spec fn is_first_match(&self, key: Seq<u8>, idx: int) -> bool {
            0 <= idx < self.spans@.len()
                && spec_eq_ignore_ascii_case(self.entry_seq(idx), key)
                && forall|j: int| 0 <= j < idx ==> !spec_eq_ignore_ascii_case(#[trigger] self.entry_seq(j), key)
        }

        pub open spec fn entry_in_buckets(&self, i: int) -> bool {
            exists|s: int| 0 <= s < self.buckets@.len()
                && (#[trigger] self.buckets@[s]) >= 0i32
                && spec_eq_ignore_ascii_case(
                    self.entry_seq(self.buckets@[s] as int),
                    self.entry_seq(i),
                )
        }

        pub proof fn lemma_first_match_unique(&self, key: Seq<u8>, a: int, b: int)
            requires
                self.is_first_match(key, a),
                self.is_first_match(key, b),
            ensures
                a == b,
        {
            if a < b {
                assert(!spec_eq_ignore_ascii_case(self.entry_seq(a), key));
            } else if b < a {
                assert(!spec_eq_ignore_ascii_case(self.entry_seq(b), key));
            }
        }

        pub open spec fn wf(&self) -> bool {
            let cap = self.buckets@.len() as int;
            &&& self.buckets@.len() == self.hashes@.len()
            &&& MIN_HASH_CAP <= cap
            &&& cap <= MAX_HASH_CAP
            &&& spec_is_pow2_u32(cap as u32)
            &&& self.spans@.len() <= MAX_2DA_ROWS
            &&& self.bytes@.len() <= MAX_NAME_BYTES
            &&& forall|i: int| 0 <= i < self.spans@.len() ==> {
                let sp = #[trigger] self.spans@[i];
                sp.start <= self.bytes@.len() && sp.len <= self.bytes@.len() - sp.start
            }
            &&& forall|s: int| 0 <= s < cap ==> {
                let b = #[trigger] self.buckets@[s];
                b == -1i32 || (0i32 <= b && (b as int) < self.spans@.len())
            }
            &&& forall|s: int| 0 <= s < cap && (#[trigger] self.buckets@[s]) >= 0i32 ==> {
                let idx = self.buckets@[s] as int;
                let h = spec_fnv1a_lower(self.seed, self.entry_seq(idx));
                let home = spec_nh_home(h, cap);
                let dist = spec_nh_dist(home, s, cap);
                self.hashes@[s] == h
                    && (forall|j: int| 0 <= j < idx ==>
                        !spec_eq_ignore_ascii_case(#[trigger] self.entry_seq(j), self.entry_seq(idx)))
                    && (forall|d: int| 0 <= d < dist ==>
                        self.buckets@[spec_nh_cyc(home, d, cap)] >= 0i32)
            }
            &&& forall|s1: int, s2: int|
                0 <= s1 < cap && 0 <= s2 < cap && s1 != s2
                    && (#[trigger] self.buckets@[s1]) >= 0i32
                    && (#[trigger] self.buckets@[s2]) >= 0i32
                ==> !spec_eq_ignore_ascii_case(
                    self.entry_seq(self.buckets@[s1] as int),
                    self.entry_seq(self.buckets@[s2] as int),
                )
            &&& forall|i: int| 0 <= i < self.spans@.len() ==> (#[trigger] self.entry_in_buckets(i))
        }
    }

    impl TwoDaIndex {
        pub open spec fn wf(&self) -> bool {
            &&& self.num_rows <= MAX_2DA_ROWS
            &&& self.num_cols <= MAX_2DA_COLS
            &&& self.cols.wf()
            &&& self.rows.wf()
            &&& self.cols.spans@.len() == self.num_cols
            &&& self.rows.spans@.len() == self.num_rows
            &&& (self.has_int_cache ==> (
                (self.num_rows as int) * (self.num_cols as int) <= MAX_2DA_CELLS as int
                && self.int_cells@.len() == (self.num_rows as int) * (self.num_cols as int)
            ))
            &&& (self.has_float_cache ==> (
                (self.num_rows as int) * (self.num_cols as int) <= MAX_2DA_CELLS as int
                && self.float_cells@.len() == (self.num_rows as int) * (self.num_cols as int)
                && (forall|k: int| 0 <= k < self.float_cells@.len() ==>
                    (!(#[trigger] self.float_cells@[k]).valid ==> self.float_cells@[k].bits == 0u32))
            ))
        }
    }

    impl TwoDaSlotTable {
        pub open spec fn wf(&self) -> bool {
            &&& self.ptrs@.len() == REGISTRY_SLOTS
            &&& self.gens@.len() == REGISTRY_SLOTS
            &&& self.used@.len() == REGISTRY_SLOTS
            &&& self.occupied@.len() == REGISTRY_SLOTS
            &&& self.fast_slot@.len() == REGISTRY_FAST_SIZE
            &&& self.live <= REGISTRY_SLOTS
            &&& self.live as int == count_occupied(self.occupied@, REGISTRY_SLOTS as int)
            &&& forall|i: int| 0 <= i < REGISTRY_SLOTS ==> (#[trigger] self.used@[i]) <= self.clock
            &&& forall|i: int| 0 <= i < REGISTRY_SLOTS ==> {
                (#[trigger] self.occupied@[i] ==> self.ptrs@[i] != 0)
                && (!self.occupied@[i] ==> self.ptrs@[i] == 0)
            }
            &&& forall|i: int, j: int|
                0 <= i < REGISTRY_SLOTS && 0 <= j < REGISTRY_SLOTS && i != j
                    && self.occupied@[i] && self.occupied@[j]
                ==> self.ptrs@[i] != self.ptrs@[j]
        }
    }

    impl TwoDaRegistry {
        pub open spec fn wf(&self) -> bool {
            &&& self.meta.wf()
            &&& self.tables@.len() == REGISTRY_SLOTS
            &&& forall|i: int| 0 <= i < REGISTRY_SLOTS ==> {
                (#[trigger] self.meta.occupied@[i] ==> match self.tables@[i] {
                    Some(tbl) => tbl.wf(),
                    None => false,
                })
                && (!self.meta.occupied@[i] ==> self.tables@[i].is_none())
            }
        }
    }
}

/// ASCII lowercase fold for one byte (`'A'..='Z' -> 'a'..='z'`, all other bytes unchanged).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == spec_ascii_lower(b),
        (b'A' <= b && b <= b'Z') ==> r == b + 32,
        !(b'A' <= b && b <= b'Z') ==> r == b,
        (b'0' <= b && b <= b'9') ==> r == b,
))]
pub const fn ascii_lower(b: u8) -> u8 {
    if b >= b'A' && b <= b'Z' {
        b + 32
    } else {
        b
    }
}

/// ASCII whitespace predicate matching C `isspace` (`' '`, `'\t'`, `'\n'`, `'\r'`, `0x0b`, `0x0c`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == spec_is_ascii_ws(b),
))]
pub const fn is_ascii_ws(b: u8) -> bool {
    b == b' ' || b == b'\t' || b == b'\n' || b == b'\r' || b == 0x0b || b == 0x0c
}

/// Case-insensitive ASCII byte-slice equality.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == spec_eq_ignore_ascii_case(a@, b@),
))]
pub fn eq_ignore_ascii_case(a: &[u8], b: &[u8]) -> bool {
    let n = a.len();
    if n != b.len() {
        return false;
    }
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n == a@.len(),
                n == b@.len(),
                forall|k: int| 0 <= k < i ==> spec_ascii_lower(a@[k]) == spec_ascii_lower(b@[k]),
            ]);
            verus_builtin::decreases(n - i);
        });
        if ascii_lower(a[i]) != ascii_lower(b[i]) {
            return false;
        }
        i += 1;
    }
    true
}

/// Case-insensitive ASCII equality comparing `buf[start..start + len]` against `key`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        start <= buf.len(),
        len <= buf.len() - start,
    ensures
        r == spec_eq_ignore_ascii_case(buf@.subrange(start as int, (start + len) as int), key@),
))]
pub fn eq_ignore_ascii_case_span(buf: &[u8], start: usize, len: usize, key: &[u8]) -> bool {
    if len != key.len() {
        return false;
    }
    let mut i: usize = 0;
    while i < len {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= len,
                len == key@.len(),
                start <= buf.len(),
                len <= buf.len() - start,
                forall|k: int| 0 <= k < i ==>
                    spec_ascii_lower(buf@[start as int + k]) == spec_ascii_lower(key@[k]),
            ]);
            verus_builtin::decreases(len - i);
        });
        if ascii_lower(buf[start + i]) != ascii_lower(key[i]) {
            #[cfg(verus_keep_ghost)]
            proof! {
                let sub = buf@.subrange(start as int, (start + len) as int);
                assert(sub[i as int] == buf@[start as int + i as int]);
            }
            return false;
        }
        i += 1;
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        let sub = buf@.subrange(start as int, (start + len) as int);
        assert(sub.len() == key@.len());
        assert forall|k: int| 0 <= k < sub.len() implies
            spec_ascii_lower(sub[k]) == spec_ascii_lower(key@[k]) by {
            assert(sub[k] == buf@[start as int + k]);
        }
    }
    true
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

/// 64-bit FNV-1a hash folded to ASCII lowercase, started from `seed` and finished with a
/// multiply-xorshift mix so the bucket bits depend on the whole seed.
///
/// Labels come from the game server; a per-process random `seed` keeps their buckets unpredictable.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == spec_fnv1a_lower(seed, bytes@),
))]
pub fn fnv1a_lower_64_seeded(seed: u64, bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xCBF2_9CE4_8422_2325u64 ^ seed;
    let n = bytes.len();
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n == bytes@.len(),
                h == spec_fnv1a_lower_prefix(seed, bytes@, i as int),
            ]);
            verus_builtin::decreases(n - i);
        });
        let b = ascii_lower(bytes[i]);
        h = mul64_wrap(h ^ (b as u64), 0x0000_0100_0000_01B3u64);
        i += 1;
    }
    let x = mul64_wrap(h ^ (h >> 32), 0x9E37_79B9_7F4A_7C15u64);
    x ^ (x >> 29)
}

/// Checked total cell count `num_rows * num_cols` bounded by `MAX_2DA_ROWS`, `MAX_2DA_COLS`,
/// and `MAX_2DA_CELLS` without integer overflow.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        match r {
            Some(total) => num_rows <= MAX_2DA_ROWS
                && num_cols <= MAX_2DA_COLS
                && total as int == (num_rows as int) * (num_cols as int)
                && total <= MAX_2DA_CELLS,
            None => num_rows > MAX_2DA_ROWS
                || num_cols > MAX_2DA_COLS
                || (num_rows as int) * (num_cols as int) > MAX_2DA_CELLS as int,
        }
))]
pub fn checked_cell_count(num_rows: usize, num_cols: usize) -> Option<usize> {
    if num_rows > MAX_2DA_ROWS || num_cols > MAX_2DA_COLS {
        return None;
    }
    if num_rows == 0 || num_cols == 0 {
        return Some(0);
    }
    if num_rows > MAX_2DA_CELLS / num_cols {
        #[cfg(verus_keep_ghost)]
        proof! {
            assert((num_rows as int) * (num_cols as int) > MAX_2DA_CELLS as int) by (nonlinear_arith)
                requires num_cols >= 1, num_rows > MAX_2DA_CELLS / num_cols;
        }
        return None;
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((num_rows as int) * (num_cols as int) <= MAX_2DA_CELLS as int) by (nonlinear_arith)
            requires num_cols >= 1, num_rows <= MAX_2DA_CELLS / num_cols;
    }
    let total = num_rows * num_cols;
    Some(total)
}

/// Overflow-free row-major flat cell index `row * num_cols + col` strictly bounded by
/// `num_rows * num_cols <= MAX_2DA_CELLS`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        match r {
            Some(idx) => row < num_rows
                && col < num_cols
                && num_rows <= MAX_2DA_ROWS
                && num_cols <= MAX_2DA_COLS
                && (num_rows as int) * (num_cols as int) <= MAX_2DA_CELLS as int
                && idx as int == (row as int) * (num_cols as int) + (col as int)
                && (idx as int) < (num_rows as int) * (num_cols as int)
                && idx < MAX_2DA_CELLS,
            None => row >= num_rows
                || col >= num_cols
                || num_rows > MAX_2DA_ROWS
                || num_cols > MAX_2DA_COLS
                || (num_rows as int) * (num_cols as int) > MAX_2DA_CELLS as int,
        }
))]
pub fn cell_flat_index(
    row: usize,
    col: usize,
    num_rows: usize,
    num_cols: usize,
) -> Option<usize> {
    let total = match checked_cell_count(num_rows, num_cols) {
        Some(t) => t,
        None => return None,
    };
    let _ = total;
    if row >= num_rows || col >= num_cols {
        return None;
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((row as int) * (num_cols as int) + (col as int) < (num_rows as int) * (num_cols as int))
            by (nonlinear_arith)
            requires
                row < num_rows,
                col < num_cols,
                total as int == (num_rows as int) * (num_cols as int),
                total <= MAX_2DA_CELLS;
        assert((row as int) * (num_cols as int) <= total as int) by (nonlinear_arith)
            requires
                row < num_rows,
                col < num_cols,
                total as int == (num_rows as int) * (num_cols as int);
    }
    let idx = row * num_cols + col;
    Some(idx)
}

/// Smallest power-of-two bucket capacity in `[MIN_HASH_CAP, MAX_HASH_CAP]` with load factor `<= 0.5`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        match r {
            Some(cap) => MIN_HASH_CAP <= cap
                && cap <= MAX_HASH_CAP
                && spec_is_pow2_u32(cap as u32)
                && cap >= count
                && (count as int) * 2 <= cap as int,
            None => (count as int) * 2 > MAX_HASH_CAP as int,
        }
))]
pub fn next_pow2_table_cap(count: usize) -> Option<usize> {
    if count > MAX_HASH_CAP / 2 {
        return None;
    }
    let need: u32 = if count <= MIN_HASH_CAP / 2 {
        MIN_HASH_CAP as u32
    } else {
        (count as u32) * 2u32
    };
    let mut cap: u32 = MIN_HASH_CAP as u32;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((cap & sub(cap, 1u32)) == 0u32) by (bit_vector)
            requires cap == 4u32;
    }
    while cap < need {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                MIN_HASH_CAP as u32 <= cap,
                cap <= MAX_HASH_CAP as u32,
                need <= MAX_HASH_CAP as u32,
                (cap & sub(cap, 1u32)) == 0u32,
            ]);
            verus_builtin::decreases(MAX_HASH_CAP as u32 - cap);
        });
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(cap <= 524_288u32) by (bit_vector)
                requires
                    cap >= 4u32,
                    cap < 1_048_576u32,
                    (cap & sub(cap, 1u32)) == 0u32;
        }
        let next: u32 = cap << 1u32;
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(next > cap && next <= 1_048_576u32 && (next & sub(next, 1u32)) == 0u32)
                by (bit_vector)
                requires
                    cap >= 4u32,
                    cap <= 524_288u32,
                    (cap & sub(cap, 1u32)) == 0u32,
                    next == (cap << 1u32);
        }
        cap = next;
    }
    Some(cap as usize)
}

/// Construct an empty [`NameHashTable`] with power-of-two capacity `cap` and hash seed `0`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        MIN_HASH_CAP <= cap,
        cap <= MAX_HASH_CAP,
        spec_is_pow2_u32(cap as u32),
    ensures
        r.wf(),
        r.spans@.len() == 0,
        r.buckets@.len() == cap,
))]
pub fn new_name_hash_table(cap: usize) -> NameHashTable {
    new_name_hash_table_seeded(cap, 0)
}

/// Construct an empty [`NameHashTable`] with power-of-two capacity `cap` hashing with `seed`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        MIN_HASH_CAP <= cap,
        cap <= MAX_HASH_CAP,
        spec_is_pow2_u32(cap as u32),
    ensures
        r.wf(),
        r.spans@.len() == 0,
        r.buckets@.len() == cap,
        r.seed == seed,
))]
pub fn new_name_hash_table_seeded(cap: usize, seed: u64) -> NameHashTable {
    NameHashTable {
        bytes: Vec::new(),
        spans: Vec::new(),
        buckets: vec![-1i32; cap],
        hashes: vec![0u64; cap],
        seed,
        probe_steps: 0,
    }
}

/// Allocate a [`NameHashTable`] sized for `expected_entries` with load factor `<= 0.5`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        match r {
            Some(tbl) => tbl.wf()
                && tbl.spans@.len() == 0
                && (expected_entries as int) * 2 <= tbl.buckets@.len(),
            None => (expected_entries as int) * 2 > MAX_HASH_CAP as int,
        }
))]
pub fn name_hash_table_with_expected(expected_entries: usize) -> Option<NameHashTable> {
    name_hash_table_with_expected_seeded(expected_entries, 0)
}

/// [`name_hash_table_with_expected`] hashing with `seed`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        match r {
            Some(tbl) => tbl.wf()
                && tbl.spans@.len() == 0
                && (expected_entries as int) * 2 <= tbl.buckets@.len()
                && tbl.seed == seed,
            None => (expected_entries as int) * 2 > MAX_HASH_CAP as int,
        }
))]
pub fn name_hash_table_with_expected_seeded(
    expected_entries: usize,
    seed: u64,
) -> Option<NameHashTable> {
    let cap = match next_pow2_table_cap(expected_entries) {
        Some(c) => c,
        None => return None,
    };
    Some(new_name_hash_table_seeded(cap, seed))
}

/// Probe steps allowed per expected entry before a name-index build counts as flooded.
/// Linear probing at load `<= 0.5` averages under two steps per insert.
pub const NAME_PROBE_BUDGET_PER_ENTRY: usize = 16;

/// Flat probe allowance on top of the per-entry budget, so small tables never trip it.
pub const NAME_PROBE_BUDGET_BASE: usize = 1024;

impl NameHashTable {
    /// Allocate a [`NameHashTable`] sized for `expected_entries` with load factor `<= 0.5`.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn with_expected(expected_entries: usize) -> Option<NameHashTable> {
        name_hash_table_with_expected(expected_entries)
    }

    /// [`NameHashTable::with_expected`] hashing with `seed`.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn with_expected_seeded(expected_entries: usize, seed: u64) -> Option<NameHashTable> {
        name_hash_table_with_expected_seeded(expected_entries, seed)
    }

    /// True once inserts have spent more probe steps than a table sized for `expected_entries`
    /// honest labels needs; the caller then abandons the build (colliding labels make it quadratic).
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn probe_budget_exceeded(&self, expected_entries: usize) -> bool {
        let budget = expected_entries
            .saturating_mul(NAME_PROBE_BUDGET_PER_ENTRY)
            .saturating_add(NAME_PROBE_BUDGET_BASE);
        self.probe_steps > budget
    }

    /// Number of logical entries registered in the table.
    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            self.wf(),
        ensures
            r == self.spans@.len(),
    ))]
    pub fn len(&self) -> usize {
        self.spans.len()
    }

    /// True when no entries have been added.
    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            self.wf(),
        ensures
            r == (self.spans@.len() == 0),
    ))]
    pub fn is_empty(&self) -> bool {
        self.spans.is_empty()
    }

    /// Probe `self.buckets` for `name` (hash `h`), returning `(is_dup, slot, steps)`:
    /// - if `is_dup`, `slot < cap` holds an existing case-insensitive match for `name`;
    /// - if `!is_dup && slot < cap`, `slot` is the first empty bucket at distance `steps` from home
    ///   and `!self.has_key(name@)`;
    /// - if `!is_dup && slot == cap`, the table is full.
    #[cfg_attr(verus_keep_ghost, verifier::spinoff_prover)]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            self.wf(),
            h == spec_fnv1a_lower(self.seed, name@),
        ensures
            ({
                let is_dup = r.0;
                let slot = r.1;
                let steps = r.2;
                let cap = self.buckets@.len();
                let home = spec_nh_home(h, cap as int);
                slot <= cap
                    && steps <= cap
                    && (is_dup ==> ({
                        let dup_idx = self.buckets@[slot as int];
                        slot < cap
                            && dup_idx >= 0i32
                            && spec_eq_ignore_ascii_case(self.entry_seq(dup_idx as int), name@)
                    }))
                    && ((!is_dup && slot < cap) ==> (
                        steps < cap
                            && slot as int == spec_nh_cyc(home, steps as int, cap as int)
                            && self.buckets@[slot as int] < 0i32
                            && !self.has_key(name@)
                            && (forall|d: int| #![trigger spec_nh_cyc(home, d, cap as int)]
                                0 <= d < steps as int ==>
                                    self.buckets@[spec_nh_cyc(home, d, cap as int)] >= 0i32)
                    ))
            }),
    ))]
    fn probe_insert_slot(&self, name: &[u8], h: u64) -> (bool, usize, usize) {
        let cap = self.buckets.len();
        let cap_u32 = cap as u32;
        let mask = cap_u32 - 1u32;
        let start_u32 = (h as u32) & mask;
        let _ = start_u32;
        #[cfg(verus_keep_ghost)]
        proof! {
            lemma_pow2_mask_lt(h as u32, cap_u32, mask);
        }

        let mut slot_u32 = start_u32;
        let mut target_slot: usize = cap;
        let mut dup_slot: usize = cap;
        let mut is_dup = false;
        let mut steps: usize = 0;
        while steps < cap && !is_dup && target_slot == cap {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    self.wf(),
                    cap == self.buckets@.len(),
                    cap_u32 == cap as u32,
                    mask == sub(cap_u32, 1u32),
                    h == spec_fnv1a_lower(self.seed, name@),
                    (start_u32 as usize) < cap,
                    start_u32 as int == spec_nh_home(h, cap as int),
                    (slot_u32 as usize) < cap,
                    steps <= cap,
                    steps < cap ==> slot_u32 as int == spec_nh_cyc(start_u32 as int, steps as int, cap as int),
                    target_slot <= cap,
                    dup_slot <= cap,
                    !(is_dup && target_slot < cap),
                    target_slot < cap ==> (
                        steps < cap
                        && target_slot as int == spec_nh_cyc(start_u32 as int, steps as int, cap as int)
                        && self.buckets@[target_slot as int] < 0i32
                    ),
                    is_dup ==> ({
                        let dup_idx = self.buckets@[dup_slot as int];
                        dup_slot < cap
                            && dup_idx >= 0i32
                            && spec_eq_ignore_ascii_case(self.entry_seq(dup_idx as int), name@)
                    }),
                    forall|d: int| #![trigger spec_nh_cyc(start_u32 as int, d, cap as int)]
                        0 <= d < steps as int ==> ({
                            let q = spec_nh_cyc(start_u32 as int, d, cap as int);
                            self.buckets@[q] >= 0i32
                                && !spec_eq_ignore_ascii_case(self.entry_seq(self.buckets@[q] as int), name@)
                        }),
                ]);
                verus_builtin::decreases(
                    (cap - steps) + (if !is_dup && target_slot == cap { 1usize } else { 0usize })
                );
            });
            let slot = slot_u32 as usize;
            let b = self.buckets[slot];
            if b < 0 {
                target_slot = slot;
            } else {
                let mut matched = false;
                if self.hashes[slot] == h {
                    let existing = b as usize;
                    let sp = self.spans[existing];
                    if eq_ignore_ascii_case_span(self.bytes.as_slice(), sp.start, sp.len, name) {
                        matched = true;
                    }
                } else {
                    #[cfg(verus_keep_ghost)]
                    proof! {
                        if spec_eq_ignore_ascii_case(self.entry_seq(b as int), name@) {
                            lemma_fnv1a_lower_case_invariant(self.seed, self.entry_seq(b as int), name@);
                        }
                    }
                }
                if matched {
                    dup_slot = slot;
                    is_dup = true;
                } else {
                    let next_raw = slot_u32 + 1u32;
                    let next_slot = next_raw & mask;
                    #[cfg(verus_keep_ghost)]
                    proof! {
                        lemma_pow2_mask_lt(next_raw, cap_u32, mask);
                        lemma_pow2_inc_wrap(slot_u32, cap_u32, mask);
                        if steps + 1 < cap {
                            assert(next_slot as int == spec_nh_cyc(start_u32 as int, (steps + 1) as int, cap as int));
                        }
                    }
                    slot_u32 = next_slot;
                    steps += 1;
                }
            }
        }

        if is_dup {
            return (true, dup_slot, steps);
        }
        if target_slot >= cap {
            return (false, cap, steps);
        }

        #[cfg(verus_keep_ghost)]
        proof! {
            assert(!self.has_key(name@)) by {
                if self.has_key(name@) {
                    let i = choose|i: int| 0 <= i < self.spans@.len()
                        && spec_eq_ignore_ascii_case(self.entry_seq(i), name@);
                    assert(self.entry_in_buckets(i));
                    let s = choose|s: int| 0 <= s < cap as int
                        && self.buckets@[s] >= 0i32
                        && spec_eq_ignore_ascii_case(
                            self.entry_seq(self.buckets@[s] as int),
                            self.entry_seq(i),
                        );
                    let bidx = self.buckets@[s] as int;
                    lemma_eq_ignore_ascii_case_trans(
                        self.entry_seq(bidx),
                        self.entry_seq(i),
                        name@,
                    );
                    lemma_fnv1a_lower_case_invariant(self.seed, self.entry_seq(bidx), name@);
                    lemma_nh_cyc_surjective(start_u32 as int, cap as int, s);
                    let dist = spec_nh_dist(start_u32 as int, s, cap as int);
                    if dist < steps as int {
                        assert(spec_nh_cyc(start_u32 as int, dist, cap as int) == s);
                        assert(!spec_eq_ignore_ascii_case(self.entry_seq(bidx), name@));
                    } else if dist == steps as int {
                        assert(s == target_slot as int);
                        assert(self.buckets@[s] < 0i32);
                    } else {
                        assert(0 <= steps as int && (steps as int) < dist);
                        assert(self.buckets@[spec_nh_cyc(start_u32 as int, steps as int, cap as int)] >= 0i32);
                    }
                }
            }
        }
        (false, target_slot, steps)
    }

    /// Append the next sequential label (`index = old_len`) and index it in the bucket array.
    ///
    /// If a case-insensitively equal label was already inserted at an earlier index, the
    /// existing bucket entry is preserved to maintain vanilla first-match lookup order.
    /// Returns `false` (leaving `self` unchanged) if capacity or byte-arena bounds would be exceeded.
    #[cfg_attr(verus_keep_ghost, verifier::spinoff_prover)]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            old(self).wf(),
        ensures
            final(self).wf(),
            r ==> (
                final(self).spans@.len() == old(self).spans@.len() + 1
                && final(self).entry_seq(old(self).spans@.len() as int) =~= name@
                && (forall|j: int| 0 <= j < old(self).spans@.len() ==>
                    final(self).entry_seq(j) =~= old(self).entry_seq(j))
            ),
            !r ==> (
                final(self).spans@ == old(self).spans@
                && final(self).bytes@ == old(self).bytes@
                && final(self).buckets@ == old(self).buckets@
                && final(self).hashes@ == old(self).hashes@
            ),
    ))]
    pub fn push_entry(&mut self, name: &[u8]) -> bool {
        if self.spans.len() >= MAX_2DA_ROWS || name.len() > MAX_NAME_BYTES - self.bytes.len() {
            return false;
        }

        let cap = self.buckets.len();
        let cap_u32 = cap as u32;
        let mask = cap_u32 - 1u32;
        let h = fnv1a_lower_64_seeded(self.seed, name);
        let start_u32 = (h as u32) & mask;
        let _ = start_u32;
        #[cfg(verus_keep_ghost)]
        proof! {
            lemma_pow2_mask_lt(h as u32, cap_u32, mask);
        }

        let (is_dup, slot, steps) = self.probe_insert_slot(name, h);
        if !is_dup && slot >= cap {
            return false;
        }
        self.probe_steps = if steps <= usize::MAX - self.probe_steps {
            self.probe_steps + steps
        } else {
            usize::MAX
        };
        let target_slot = slot;
        let dup_slot = slot;

        let start = self.bytes.len();
        let entry_idx = self.spans.len();
        let nlen = name.len();
        let mut k: usize = 0;
        while k < nlen {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    k <= nlen,
                    nlen == name@.len(),
                    self.bytes@.len() == start + k,
                    start == old(self).bytes@.len(),
                    start + nlen <= MAX_NAME_BYTES,
                    entry_idx == old(self).spans@.len(),
                    entry_idx < MAX_2DA_ROWS,
                    cap == old(self).buckets@.len(),
                    h == spec_fnv1a_lower(self.seed, name@),
                    (start_u32 as usize) < cap,
                    start_u32 as int == spec_nh_home(h, cap as int),
                    self.spans@ == old(self).spans@,
                    self.buckets@ == old(self).buckets@,
                    self.hashes@ == old(self).hashes@,
                    self.seed == old(self).seed,
                    old(self).wf(),
                    is_dup ==> ({
                        let dup_idx = old(self).buckets@[dup_slot as int];
                        dup_slot < cap
                            && dup_idx >= 0i32
                            && spec_eq_ignore_ascii_case(
                                old(self).entry_seq(dup_idx as int),
                                name@,
                            )
                    }),
                    !is_dup ==> (
                        target_slot < cap
                        && old(self).buckets@[target_slot as int] < 0i32
                        && steps < cap
                        && target_slot as int == spec_nh_cyc(start_u32 as int, steps as int, cap as int)
                        && !old(self).has_key(name@)
                        && forall|d: int| 0 <= d < steps as int ==>
                            old(self).buckets@[spec_nh_cyc(start_u32 as int, d, cap as int)] >= 0i32
                    ),
                    forall|p: int| 0 <= p < start as int ==> self.bytes@[p] == old(self).bytes@[p],
                    forall|p: int| 0 <= p < k as int ==> self.bytes@[start as int + p] == name@[p],
                ]);
                verus_builtin::decreases(nlen - k);
            });
            self.bytes.push(name[k]);
            k += 1;
        }
        self.spans.push(NameSpan { start, len: nlen });

        let _ = dup_slot;
        if !is_dup {
            self.buckets[target_slot] = entry_idx as i32;
            self.hashes[target_slot] = h;
        }

        #[cfg(verus_keep_ghost)]
        proof! {
            assert(self.entry_seq(entry_idx as int) =~= name@);
            assert forall|j: int| 0 <= j < old(self).spans@.len() implies
                #[trigger] self.entry_seq(j) =~= old(self).entry_seq(j) by {
                let sp = old(self).spans@[j];
                assert(self.spans@[j] == sp);
            }
            if is_dup {
                assert forall|s: int| 0 <= s < cap as int && (#[trigger] self.buckets@[s]) >= 0i32 implies {
                    let idx = self.buckets@[s] as int;
                    let hh = spec_fnv1a_lower(self.seed, self.entry_seq(idx));
                    let home = spec_nh_home(hh, cap as int);
                    let dist = spec_nh_dist(home, s, cap as int);
                    self.hashes@[s] == hh
                        && (forall|j: int| 0 <= j < idx ==>
                            !spec_eq_ignore_ascii_case(#[trigger] self.entry_seq(j), self.entry_seq(idx)))
                        && (forall|d: int| 0 <= d < dist ==>
                            self.buckets@[spec_nh_cyc(home, d, cap as int)] >= 0i32)
                } by {
                    let idx = self.buckets@[s] as int;
                    assert(self.entry_seq(idx) == old(self).entry_seq(idx));
                    assert forall|j: int| 0 <= j < idx implies
                        !spec_eq_ignore_ascii_case(#[trigger] self.entry_seq(j), self.entry_seq(idx)) by {
                        assert(self.entry_seq(j) == old(self).entry_seq(j));
                    }
                }
                assert forall|s1: int, s2: int|
                    0 <= s1 < cap as int && 0 <= s2 < cap as int && s1 != s2
                        && (#[trigger] self.buckets@[s1]) >= 0i32
                        && (#[trigger] self.buckets@[s2]) >= 0i32
                    implies !spec_eq_ignore_ascii_case(
                        self.entry_seq(self.buckets@[s1] as int),
                        self.entry_seq(self.buckets@[s2] as int),
                    ) by {
                    assert(self.entry_seq(self.buckets@[s1] as int) == old(self).entry_seq(old(self).buckets@[s1] as int));
                    assert(self.entry_seq(self.buckets@[s2] as int) == old(self).entry_seq(old(self).buckets@[s2] as int));
                }
                assert forall|i: int| 0 <= i < self.spans@.len() implies (#[trigger] self.entry_in_buckets(i)) by {
                    if i < entry_idx as int {
                        assert(old(self).entry_in_buckets(i));
                        let s = choose|s: int| 0 <= s < cap as int
                            && old(self).buckets@[s] >= 0i32
                            && spec_eq_ignore_ascii_case(
                                old(self).entry_seq(old(self).buckets@[s] as int),
                                old(self).entry_seq(i),
                            );
                        assert(self.buckets@[s] == old(self).buckets@[s]);
                        assert(self.entry_seq(self.buckets@[s] as int) == old(self).entry_seq(old(self).buckets@[s] as int));
                        assert(self.entry_seq(i) == old(self).entry_seq(i));
                    } else {
                        assert(0 <= dup_slot as int && (dup_slot as int) < cap as int
                            && self.buckets@[dup_slot as int] >= 0i32
                            && self.entry_seq(self.buckets@[dup_slot as int] as int)
                                == old(self).entry_seq(old(self).buckets@[dup_slot as int] as int)
                            && spec_eq_ignore_ascii_case(
                                self.entry_seq(self.buckets@[dup_slot as int] as int),
                                self.entry_seq(i),
                            ));
                    }
                }
            } else {
                assert forall|s: int| 0 <= s < cap as int && (#[trigger] self.buckets@[s]) >= 0i32 implies {
                    let idx = self.buckets@[s] as int;
                    let hh = spec_fnv1a_lower(self.seed, self.entry_seq(idx));
                    let home = spec_nh_home(hh, cap as int);
                    let dist = spec_nh_dist(home, s, cap as int);
                    self.hashes@[s] == hh
                        && (forall|j: int| 0 <= j < idx ==>
                            !spec_eq_ignore_ascii_case(#[trigger] self.entry_seq(j), self.entry_seq(idx)))
                        && (forall|d: int| 0 <= d < dist ==>
                            self.buckets@[spec_nh_cyc(home, d, cap as int)] >= 0i32)
                } by {
                    if s == target_slot as int {
                        assert(self.entry_seq(entry_idx as int) == name@);
                        let hh = spec_fnv1a_lower(self.seed, self.entry_seq(entry_idx as int));
                        let home = spec_nh_home(hh, cap as int);
                        let dist = spec_nh_dist(home, s, cap as int);
                        assert(hh == h);
                        assert(home == start_u32 as int);
                        assert(dist == steps as int);
                        assert forall|j: int| 0 <= j < entry_idx as int implies
                            !spec_eq_ignore_ascii_case(#[trigger] self.entry_seq(j), self.entry_seq(entry_idx as int)) by {
                            assert(self.entry_seq(j) == old(self).entry_seq(j));
                            if spec_eq_ignore_ascii_case(old(self).entry_seq(j), name@) {
                                assert(old(self).has_key(name@));
                            }
                        }
                        assert forall|d: int| 0 <= d < dist implies
                            self.buckets@[spec_nh_cyc(home, d, cap as int)] >= 0i32 by {
                            let q = spec_nh_cyc(home, d, cap as int);
                            assert(old(self).buckets@[q] >= 0i32);
                        }
                    } else {
                        let idx = self.buckets@[s] as int;
                        assert(old(self).buckets@[s] == self.buckets@[s]);
                        assert(self.entry_seq(idx) == old(self).entry_seq(idx));
                        let hh = spec_fnv1a_lower(self.seed, self.entry_seq(idx));
                        lemma_pow2_mask_lt(hh as u32, cap as u32, sub(cap as u32, 1u32));
                        let home = spec_nh_home(hh, cap as int);
                        let dist = spec_nh_dist(home, s, cap as int);
                        assert forall|j: int| 0 <= j < idx implies
                            !spec_eq_ignore_ascii_case(#[trigger] self.entry_seq(j), self.entry_seq(idx)) by {
                            assert(self.entry_seq(j) == old(self).entry_seq(j));
                        }
                        assert forall|d: int| 0 <= d < dist implies
                            self.buckets@[spec_nh_cyc(home, d, cap as int)] >= 0i32 by {
                            let q = spec_nh_cyc(home, d, cap as int);
                            assert(old(self).buckets@[q] >= 0i32);
                        }
                    }
                }
                assert forall|s1: int, s2: int|
                    0 <= s1 < cap as int && 0 <= s2 < cap as int && s1 != s2
                        && (#[trigger] self.buckets@[s1]) >= 0i32
                        && (#[trigger] self.buckets@[s2]) >= 0i32
                    implies !spec_eq_ignore_ascii_case(
                        self.entry_seq(self.buckets@[s1] as int),
                        self.entry_seq(self.buckets@[s2] as int),
                    ) by {
                    if s1 == target_slot as int {
                        let b2 = old(self).buckets@[s2] as int;
                        assert(self.entry_seq(b2) == old(self).entry_seq(b2));
                        if spec_eq_ignore_ascii_case(name@, old(self).entry_seq(b2)) {
                            lemma_eq_ignore_ascii_case_symm(name@, old(self).entry_seq(b2));
                            assert(old(self).has_key(name@));
                        }
                    } else if s2 == target_slot as int {
                        let b1 = old(self).buckets@[s1] as int;
                        assert(self.entry_seq(b1) == old(self).entry_seq(b1));
                        if spec_eq_ignore_ascii_case(old(self).entry_seq(b1), name@) {
                            assert(old(self).has_key(name@));
                        }
                    } else {
                        assert(self.entry_seq(self.buckets@[s1] as int) == old(self).entry_seq(old(self).buckets@[s1] as int));
                        assert(self.entry_seq(self.buckets@[s2] as int) == old(self).entry_seq(old(self).buckets@[s2] as int));
                    }
                }
                assert forall|i: int| 0 <= i < self.spans@.len() implies (#[trigger] self.entry_in_buckets(i)) by {
                    if i < entry_idx as int {
                        assert(old(self).entry_in_buckets(i));
                        let s = choose|s: int| 0 <= s < cap as int
                            && old(self).buckets@[s] >= 0i32
                            && spec_eq_ignore_ascii_case(
                                old(self).entry_seq(old(self).buckets@[s] as int),
                                old(self).entry_seq(i),
                            );
                        assert(s != target_slot as int);
                        assert(self.buckets@[s] == old(self).buckets@[s]);
                        assert(self.entry_seq(self.buckets@[s] as int) == old(self).entry_seq(old(self).buckets@[s] as int));
                        assert(self.entry_seq(i) == old(self).entry_seq(i));
                    } else {
                        lemma_eq_ignore_ascii_case_refl(self.entry_seq(entry_idx as int));
                        assert(0 <= target_slot as int && (target_slot as int) < cap as int
                            && self.buckets@[target_slot as int] == entry_idx as i32
                            && spec_eq_ignore_ascii_case(
                                self.entry_seq(self.buckets@[target_slot as int] as int),
                                self.entry_seq(i),
                            ));
                    }
                }
            }
        }
        true
    }

    /// Look up `key` case-insensitively in bounded probes (`<= cap`).
    ///
    /// Guarantees complete, deterministic first-match resolution: returns `Some(idx)` iff
    /// `idx` is the lowest index matching `key` ASCII case-insensitively, and `None` iff
    /// no entry in `0..self.len()` matches `key`.
    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            self.wf(),
        ensures
            match r {
                Some(idx) => self.is_first_match(key@, idx as int),
                None => !self.has_key(key@),
            }
    ))]
    pub fn lookup(&self, key: &[u8]) -> Option<usize> {
        let cap = self.buckets.len();
        let cap_u32 = cap as u32;
        let mask = cap_u32 - 1u32;
        let h = fnv1a_lower_64_seeded(self.seed, key);
        let start_u32 = (h as u32) & mask;
        let _ = start_u32;
        #[cfg(verus_keep_ghost)]
        proof! {
            lemma_pow2_mask_lt(h as u32, cap_u32, mask);
        }

        let mut slot_u32 = start_u32;
        let mut steps: usize = 0;
        while steps < cap {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    self.wf(),
                    cap == self.buckets@.len(),
                    cap_u32 == cap as u32,
                    mask == sub(cap_u32, 1u32),
                    h == spec_fnv1a_lower(self.seed, key@),
                    (start_u32 as usize) < cap,
                    start_u32 as int == spec_nh_home(h, cap as int),
                    (slot_u32 as usize) < cap,
                    steps <= cap,
                    steps < cap ==> slot_u32 as int == spec_nh_cyc(start_u32 as int, steps as int, cap as int),
                    forall|d: int| #![trigger spec_nh_cyc(start_u32 as int, d, cap as int)]
                        0 <= d < steps as int ==> ({
                            let q = spec_nh_cyc(start_u32 as int, d, cap as int);
                            self.buckets@[q] >= 0i32
                                && !spec_eq_ignore_ascii_case(self.entry_seq(self.buckets@[q] as int), key@)
                        }),
                ]);
                verus_builtin::decreases(cap - steps);
            });
            let slot = slot_u32 as usize;
            let b = self.buckets[slot];
            if b < 0 {
                #[cfg(verus_keep_ghost)]
                proof! {
                    if self.has_key(key@) {
                        let i = choose|i: int| 0 <= i < self.spans@.len()
                            && spec_eq_ignore_ascii_case(self.entry_seq(i), key@);
                        assert(self.entry_in_buckets(i));
                        let s = choose|s: int| 0 <= s < cap as int
                            && self.buckets@[s] >= 0i32
                            && spec_eq_ignore_ascii_case(
                                self.entry_seq(self.buckets@[s] as int),
                                self.entry_seq(i),
                            );
                        let bidx = self.buckets@[s] as int;
                        lemma_eq_ignore_ascii_case_trans(self.entry_seq(bidx), self.entry_seq(i), key@);
                        lemma_fnv1a_lower_case_invariant(self.seed, self.entry_seq(bidx), key@);
                        lemma_nh_cyc_surjective(start_u32 as int, cap as int, s);
                        let dist = spec_nh_dist(start_u32 as int, s, cap as int);
                        if dist < steps as int {
                            assert(spec_nh_cyc(start_u32 as int, dist, cap as int) == s);
                            assert(!spec_eq_ignore_ascii_case(self.entry_seq(bidx), key@));
                        } else if dist == steps as int {
                            assert(s == slot as int);
                            assert(self.buckets@[s] < 0i32);
                        } else {
                            assert(0 <= steps as int && (steps as int) < dist);
                            assert(self.buckets@[spec_nh_cyc(start_u32 as int, steps as int, cap as int)] >= 0i32);
                        }
                    }
                }
                return None;
            }
            if self.hashes[slot] == h {
                let idx = b as usize;
                let sp = self.spans[idx];
                if eq_ignore_ascii_case_span(self.bytes.as_slice(), sp.start, sp.len, key) {
                    #[cfg(verus_keep_ghost)]
                    proof! {
                        assert forall|j: int| 0 <= j < idx as int implies
                            !spec_eq_ignore_ascii_case(#[trigger] self.entry_seq(j), key@) by {
                            if spec_eq_ignore_ascii_case(self.entry_seq(j), key@) {
                                lemma_eq_ignore_ascii_case_symm(self.entry_seq(idx as int), key@);
                                lemma_eq_ignore_ascii_case_trans(
                                    self.entry_seq(j),
                                    key@,
                                    self.entry_seq(idx as int),
                                );
                            }
                        }
                    }
                    return Some(idx);
                }
            } else {
                #[cfg(verus_keep_ghost)]
                proof! {
                    if spec_eq_ignore_ascii_case(self.entry_seq(b as int), key@) {
                        lemma_fnv1a_lower_case_invariant(self.seed, self.entry_seq(b as int), key@);
                    }
                }
            }
            let next_raw = slot_u32 + 1u32;
            let next_slot = next_raw & mask;
            #[cfg(verus_keep_ghost)]
            proof! {
                lemma_pow2_mask_lt(next_raw, cap_u32, mask);
                lemma_pow2_inc_wrap(slot_u32, cap_u32, mask);
                if steps + 1 < cap {
                    assert(next_slot as int == spec_nh_cyc(start_u32 as int, (steps + 1) as int, cap as int));
                }
            }
            slot_u32 = next_slot;
            steps += 1;
        }
        #[cfg(verus_keep_ghost)]
        proof! {
            if self.has_key(key@) {
                let i = choose|i: int| 0 <= i < self.spans@.len()
                    && spec_eq_ignore_ascii_case(self.entry_seq(i), key@);
                assert(self.entry_in_buckets(i));
                let s = choose|s: int| 0 <= s < cap as int
                    && self.buckets@[s] >= 0i32
                    && spec_eq_ignore_ascii_case(
                        self.entry_seq(self.buckets@[s] as int),
                        self.entry_seq(i),
                    );
                let bidx = self.buckets@[s] as int;
                lemma_eq_ignore_ascii_case_trans(self.entry_seq(bidx), self.entry_seq(i), key@);
                lemma_fnv1a_lower_case_invariant(self.seed, self.entry_seq(bidx), key@);
                lemma_nh_cyc_surjective(start_u32 as int, cap as int, s);
                let dist = spec_nh_dist(start_u32 as int, s, cap as int);
                assert(spec_nh_cyc(start_u32 as int, dist, cap as int) == s);
                assert(!spec_eq_ignore_ascii_case(self.entry_seq(bidx), key@));
            }
        }
        None
    }
}

/// Convert one ASCII hex character to its value `0..16`, or `None`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == spec_hex_digit_val(b),
        (b'0' <= b && b <= b'9') <==> (match r { Some(v) => v <= 9u8, None => false }),
        ((b'a' <= b && b <= b'f') || (b'A' <= b && b <= b'F'))
            <==> (match r { Some(v) => 10u8 <= v && v <= 15u8, None => false }),
        r.is_some() <==> (
            (b'0' <= b && b <= b'9')
            || (b'a' <= b && b <= b'f')
            || (b'A' <= b && b <= b'F')
        ),
))]
pub const fn hex_digit_val(b: u8) -> Option<u8> {
    if b >= b'0' && b <= b'9' {
        Some(b - b'0')
    } else if b >= b'a' && b <= b'f' {
        Some(b - b'a' + 10)
    } else if b >= b'A' && b <= b'F' {
        Some(b - b'A' + 10)
    } else {
        None
    }
}

/// Parse an unsigned 32-bit hex literal prefixed with `"0x"` / `"0X"` (`len >= 3`),
/// matching `C2DA::GetINTEntry`'s `sscanf("%x")` branch without overflow.
///
/// If no hex digit follows `"0x"`, returns `0` (matching C `sscanf("%x")` consuming `'0'`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == spec_parse_nwn_hex_u32(bytes@),
        (bytes@.len() < 3 || bytes@[0] != b'0' || (bytes@[1] != b'x' && bytes@[1] != b'X')) ==> r == 0u32,
        (bytes@.len() >= 3 && bytes@[0] == b'0' && (bytes@[1] == b'x' || bytes@[1] == b'X')
            && spec_hex_digit_val(bytes@[2]).is_none()) ==> r == 0u32,
))]
pub fn parse_nwn_hex_u32(bytes: &[u8]) -> u32 {
    let n = bytes.len();
    if n < 3 || bytes[0] != b'0' || (bytes[1] != b'x' && bytes[1] != b'X') {
        return 0;
    }
    let mut i: usize = 2;
    let mut acc: u64 = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                2 <= i <= n,
                n == bytes@.len(),
                n >= 3,
                bytes@[0] == b'0',
                bytes@[1] == b'x' || bytes@[1] == b'X',
                acc <= 0xFFFF_FFFFu64,
                spec_parse_hex_tail(bytes@, i as int, acc) == spec_parse_hex_tail(bytes@, 2, 0u64),
            ]);
            verus_builtin::decreases(n - i);
        });
        let d = match hex_digit_val(bytes[i]) {
            Some(v) => v,
            None => return acc as u32,
        };
        if acc <= 0x0FFF_FFFFu64 {
            acc = acc * 16u64 + (d as u64);
        } else {
            acc = 0xFFFF_FFFFu64;
        }
        i += 1;
    }
    acc as u32
}

/// Parse a signed base-10 integer matching `strtol(s, NULL, 10)` semantics, clamping
/// out-of-range values cleanly to `i32::MIN..=i32::MAX` without overflow.
///
/// Used both for non-hex `C2DA::GetINTEntry` cells and for `m_sDefaultValue` fallback.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == spec_parse_nwn_int_decimal(bytes@),
        spec_skip_ws(bytes@, 0) >= bytes@.len() ==> r == 0i32,
        (spec_skip_ws(bytes@, 0) < bytes@.len() && bytes@[spec_skip_ws(bytes@, 0)] == b'-') ==> r <= 0i32,
        (spec_skip_ws(bytes@, 0) < bytes@.len() && bytes@[spec_skip_ws(bytes@, 0)] != b'-') ==> r >= 0i32,
))]
pub fn parse_nwn_int_decimal(bytes: &[u8]) -> i32 {
    let n = bytes.len();
    let mut i: usize = 0;
    while i < n && is_ascii_ws(bytes[i]) {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n == bytes@.len(),
                spec_skip_ws(bytes@, i as int) == spec_skip_ws(bytes@, 0),
                forall|k: int| 0 <= k < i as int ==> spec_is_ascii_ws(bytes@[k]),
            ]);
            verus_builtin::decreases(n - i);
        });
        i += 1;
    }
    if i >= n {
        return 0;
    }
    let start_ws = i;
    let _ = start_ws;
    let mut neg = false;
    if bytes[i] == b'-' {
        neg = true;
        i += 1;
    } else if bytes[i] == b'+' {
        i += 1;
    }
    let start_digits = i;
    let _ = start_digits;
    let limit: u64 = if neg {
        0x8000_0000u64
    } else {
        0x7FFF_FFFFu64
    };
    let mut acc: u64 = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                start_ws < n,
                start_ws as int == spec_skip_ws(bytes@, 0),
                neg == (bytes@[start_ws as int] == b'-'),
                start_digits as int == (if bytes@[start_ws as int] == b'-' || bytes@[start_ws as int] == b'+' {
                    (start_ws as int) + 1
                } else {
                    start_ws as int
                }),
                start_digits <= i <= n,
                n == bytes@.len(),
                acc <= limit,
                limit == (if neg { 0x8000_0000u64 } else { 0x7FFF_FFFFu64 }),
                spec_parse_dec_tail(bytes@, i as int, acc, limit)
                    == spec_parse_dec_tail(bytes@, start_digits as int, 0u64, limit),
            ]);
            verus_builtin::decreases(n - i);
        });
        let b = bytes[i];
        if b < b'0' || b > b'9' {
            return if neg {
                if acc >= 0x8000_0000u64 {
                    i32::MIN
                } else {
                    -(acc as i32)
                }
            } else {
                acc as i32
            };
        }
        let d = (b - b'0') as u64;
        let next = acc * 10u64 + d;
        acc = if next >= limit { limit } else { next };
        i += 1;
    }
    if neg {
        if acc >= 0x8000_0000u64 {
            i32::MIN
        } else {
            -(acc as i32)
        }
    } else {
        acc as i32
    }
}

/// Parse a `C2DA` cell as an integer matching `C2DA::GetINTEntry`.
///
/// Returns `None` for empty/blank cells (`len == 0`, including `"****"` stripped on load)
/// and `Some(val)` for any non-empty cell (`"0x"`/`"0X"` hex when `len >= 3`, else base-10).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.is_none() <==> bytes@.len() == 0,
        r == if bytes@.len() == 0 {
            None
        } else if bytes@.len() >= 3 && bytes@[0] == b'0' && (bytes@[1] == b'x' || bytes@[1] == b'X') {
            Some(spec_parse_nwn_hex_u32(bytes@) as i32)
        } else {
            Some(spec_parse_nwn_int_decimal(bytes@))
        },
))]
pub fn parse_nwn_int(bytes: &[u8]) -> Option<i32> {
    let n = bytes.len();
    if n == 0 {
        return None;
    }
    if n >= 3 && bytes[0] == b'0' && (bytes[1] == b'x' || bytes[1] == b'X') {
        Some(parse_nwn_hex_u32(bytes) as i32)
    } else {
        Some(parse_nwn_int_decimal(bytes))
    }
}

/// Parse a `C2DA` cell into a flat [`TwoDaIntCell`].
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.valid <==> bytes@.len() > 0,
        !r.valid ==> r.value == 0i32,
))]
pub fn parse_nwn_int_cell(bytes: &[u8]) -> TwoDaIntCell {
    match parse_nwn_int(bytes) {
        Some(value) => TwoDaIntCell { valid: true, value },
        None => TwoDaIntCell {
            valid: false,
            value: 0,
        },
    }
}

/// Scan an ASCII floating-point prefix matching C99 `strtod` tokenization rules.
///
/// Guarantees `start <= end <= bytes.len()`, bounded loop termination, and that for
/// `FLOAT_TOK_NUMBER` / `FLOAT_TOK_HEX`, `bytes[start..end]` contains at least one
/// significand digit and an optional well-formed exponent (`e`/`E` or `p`/`P` + optional
/// sign + at least one decimal digit).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.start <= r.end,
        r.end <= bytes@.len(),
        r.kind <= FLOAT_TOK_HEX,
        (r.kind == FLOAT_TOK_NUMBER || r.kind == FLOAT_TOK_HEX) ==> r.digit_count >= 1 && r.start < r.end,
        (r.kind == FLOAT_TOK_NUMBER && !r.has_exp) ==> (
            r.digit_count as int == spec_count_ascii_digits(bytes@, r.start as int, r.end as int)
            && spec_count_frac_digits(bytes@, r.start as int, r.end as int, false) <= r.digit_count as int
            && forall|k: int| r.start as int <= k < r.end as int ==> (
                spec_is_ascii_digit(bytes@[k]) || bytes@[k] == b'.'
            )
        ),
        bytes@.len() == 0 ==> r.kind == FLOAT_TOK_ZERO,
))]
pub fn scan_nwn_float_token(bytes: &[u8]) -> FloatToken {
    let n = bytes.len();
    let mut i: usize = 0;
    while i < n && is_ascii_ws(bytes[i]) {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([i <= n, n == bytes@.len()]);
            verus_builtin::decreases(n - i);
        });
        i += 1;
    }
    if i >= n {
        return FloatToken {
            kind: FLOAT_TOK_ZERO,
            start: 0,
            end: 0,
            neg: false,
            has_exp: false,
            digit_count: 0,
        };
    }
    let mut neg = false;
    if bytes[i] == b'-' {
        neg = true;
        i += 1;
    } else if bytes[i] == b'+' {
        i += 1;
    }
    if i >= n {
        return FloatToken {
            kind: FLOAT_TOK_ZERO,
            start: 0,
            end: 0,
            neg: false,
            has_exp: false,
            digit_count: 0,
        };
    }

    if n - i >= 3 {
        let c0 = ascii_lower(bytes[i]);
        let c1 = ascii_lower(bytes[i + 1]);
        let c2 = ascii_lower(bytes[i + 2]);
        if c0 == b'i' && c1 == b'n' && c2 == b'f' {
            return FloatToken {
                kind: FLOAT_TOK_INF,
                start: i,
                end: i + 3,
                neg,
                has_exp: false,
                digit_count: 0,
            };
        }
        if c0 == b'n' && c1 == b'a' && c2 == b'n' {
            return FloatToken {
                kind: FLOAT_TOK_NAN,
                start: i,
                end: i + 3,
                neg,
                has_exp: false,
                digit_count: 0,
            };
        }
    }

    // C99 hexadecimal floating-point literal: `0x`/`0X` followed by at least one hex digit
    // (before or after optional `.`) and optional binary exponent `[pP][+-]?[0-9]+`.
    // When no hex digit follows `0x` (e.g. `"-0xZZ"`), fall through to the decimal path so
    // the leading `0` is consumed with sign preserved, matching C99 `strtod`.
    if n - i >= 2 && bytes[i] == b'0' && (bytes[i + 1] == b'x' || bytes[i + 1] == b'X') {
        let hex_start = i + 2;
        let mut h = hex_start;
        let mut hex_digits: usize = 0;
        while h < n && hex_digit_val(bytes[h]).is_some() {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    hex_start <= h <= n,
                    n == bytes@.len(),
                    hex_digits == h - hex_start,
                    hex_digits <= h - hex_start,
                ]);
                verus_builtin::decreases(n - h);
            });
            hex_digits += 1;
            h += 1;
        }
        if h < n && bytes[h] == b'.' {
            h += 1;
            while h < n && hex_digit_val(bytes[h]).is_some() {
                #[cfg(verus_keep_ghost)]
                verus_builtin_macros::verus_proof_expr!({
                    verus_builtin::invariant([
                        hex_start < h <= n,
                        n == bytes@.len(),
                        hex_digits <= h - hex_start,
                    ]);
                    verus_builtin::decreases(n - h);
                });
                hex_digits += 1;
                h += 1;
            }
        }
        if hex_digits > 0 {
            let mut hex_end = h;
            let mut hex_has_exp = false;
            if h < n && (bytes[h] == b'p' || bytes[h] == b'P') {
                let mut j = h + 1;
                if j < n && (bytes[j] == b'+' || bytes[j] == b'-') {
                    j += 1;
                }
                let exp_start = j;
                while j < n && bytes[j] >= b'0' && bytes[j] <= b'9' {
                    #[cfg(verus_keep_ghost)]
                    verus_builtin_macros::verus_proof_expr!({
                        verus_builtin::invariant([
                            hex_start < hex_end < exp_start <= j <= n,
                            n == bytes@.len(),
                        ]);
                        verus_builtin::decreases(n - j);
                    });
                    j += 1;
                }
                if j > exp_start {
                    hex_has_exp = true;
                    hex_end = j;
                }
            }
            return FloatToken {
                kind: FLOAT_TOK_HEX,
                start: hex_start,
                end: hex_end,
                neg,
                has_exp: hex_has_exp,
                digit_count: hex_digits,
            };
        }
    }

    let num_start = i;
    let mut digit_count: usize = 0;
    while i < n && bytes[i] >= b'0' && bytes[i] <= b'9' {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                num_start <= i <= n,
                n == bytes@.len(),
                digit_count == i - num_start,
                digit_count <= i - num_start,
                digit_count as int == spec_count_ascii_digits(bytes@, num_start as int, i as int),
                forall|k: int| num_start as int <= k < i as int ==> spec_is_ascii_digit(bytes@[k]),
            ]);
            verus_builtin::decreases(n - i);
        });
        digit_count += 1;
        i += 1;
    }
    if i < n && bytes[i] == b'.' {
        i += 1;
        while i < n && bytes[i] >= b'0' && bytes[i] <= b'9' {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    num_start < i <= n,
                    n == bytes@.len(),
                    digit_count <= i - num_start,
                    digit_count as int == spec_count_ascii_digits(bytes@, num_start as int, i as int),
                    forall|k: int| num_start as int <= k < i as int ==> (
                        spec_is_ascii_digit(bytes@[k]) || bytes@[k] == b'.'
                    ),
                ]);
                verus_builtin::decreases(n - i);
            });
            digit_count += 1;
            i += 1;
        }
    }
    if digit_count == 0 {
        return FloatToken {
            kind: FLOAT_TOK_ZERO,
            start: 0,
            end: 0,
            neg: false,
            has_exp: false,
            digit_count: 0,
        };
    }

    let mut num_end = i;
    let mut has_exp = false;
    if i < n && (bytes[i] == b'e' || bytes[i] == b'E') {
        let mut j = i + 1;
        if j < n && (bytes[j] == b'+' || bytes[j] == b'-') {
            j += 1;
        }
        let exp_start = j;
        while j < n && bytes[j] >= b'0' && bytes[j] <= b'9' {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    num_start < num_end < exp_start <= j <= n,
                    n == bytes@.len(),
                ]);
                verus_builtin::decreases(n - j);
            });
            j += 1;
        }
        if j > exp_start {
            has_exp = true;
            num_end = j;
        }
    }

    #[cfg(verus_keep_ghost)]
    proof! {
        if !has_exp {
            lemma_count_frac_le_digits(bytes@, num_start as int, num_end as int, false);
        }
    }

    FloatToken {
        kind: FLOAT_TOK_NUMBER,
        start: num_start,
        end: num_end,
        neg,
        has_exp,
        digit_count,
    }
}

/// Exact IEEE-754 binary64 parser for the body of a `FLOAT_TOK_HEX` token (post-`0x`/`0X`),
/// using round-to-nearest-even across normal and subnormal ranges.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn parse_hex_float_f64(bytes: &[u8], neg: bool) -> f64 {
    let mut sig: u64 = 0;
    let mut sig_nibbles: u32 = 0;
    let mut sticky = false;
    let mut seen_dot = false;
    let mut bin_exp: i64 = 0;
    let mut idx: usize = 0;

    while idx < bytes.len() {
        let b = bytes[idx];
        if b == b'.' {
            seen_dot = true;
            idx += 1;
            continue;
        }
        if b == b'p' || b == b'P' {
            idx += 1;
            break;
        }
        let Some(d) = hex_digit_val(b) else {
            break;
        };
        if sig_nibbles == 0 {
            if d == 0 {
                if seen_dot {
                    bin_exp = bin_exp.saturating_sub(4);
                }
            } else {
                sig = d as u64;
                sig_nibbles = 1;
                if seen_dot {
                    bin_exp = bin_exp.saturating_sub(4);
                }
            }
        } else if sig_nibbles < 15 {
            sig = (sig << 4) | (d as u64);
            sig_nibbles += 1;
            if seen_dot {
                bin_exp = bin_exp.saturating_sub(4);
            }
        } else {
            if d != 0 {
                sticky = true;
            }
            if !seen_dot {
                bin_exp = bin_exp.saturating_add(4);
            }
        }
        idx += 1;
    }

    let sign_bit: u64 = if neg { 1u64 << 63 } else { 0 };
    if sig == 0 {
        return f64::from_bits(sign_bit);
    }

    let mut exp_neg = false;
    let mut exp_mag: i64 = 0;
    if idx < bytes.len() {
        if bytes[idx] == b'-' {
            exp_neg = true;
            idx += 1;
        } else if bytes[idx] == b'+' {
            idx += 1;
        }
        while idx < bytes.len() {
            let b = bytes[idx];
            if b < b'0' || b > b'9' {
                break;
            }
            if exp_mag < 1_000_000_000_000i64 {
                exp_mag = exp_mag * 10 + (b - b'0') as i64;
            }
            idx += 1;
        }
    }

    let total_exp = if exp_neg {
        bin_exp.saturating_sub(exp_mag)
    } else {
        bin_exp.saturating_add(exp_mag)
    };

    let bit_len = 64 - sig.leading_zeros();
    let unbiased_exp = total_exp.saturating_add((bit_len as i64) - 1);
    if unbiased_exp > 1023 {
        return f64::from_bits(sign_bit | (0x7FFu64 << 52));
    }
    if unbiased_exp < -1075 {
        return f64::from_bits(sign_bit);
    }

    let shift: i32 = if unbiased_exp >= -1022 {
        (bit_len as i32) - 53
    } else {
        (bit_len as i32) - 53 + (-1022 - (unbiased_exp as i32))
    };

    let mut mant: u64 = if shift <= 0 {
        sig << ((-shift) as u32)
    } else if shift < 64 {
        let s = shift as u32;
        let mut q = sig >> s;
        let rem = sig & ((1u64 << s) - 1);
        let half = 1u64 << (s - 1);
        if rem > half || (rem == half && (sticky || (q & 1) != 0)) {
            q += 1;
        }
        q
    } else {
        0
    };

    if unbiased_exp >= -1022 {
        let mut biased = (unbiased_exp + 1023) as u64;
        if mant >= (1u64 << 53) {
            mant >>= 1;
            biased += 1;
        }
        if biased >= 2047 {
            f64::from_bits(sign_bit | (0x7FFu64 << 52))
        } else {
            f64::from_bits(sign_bit | (biased << 52) | (mant & ((1u64 << 52) - 1)))
        }
    } else if mant >= (1u64 << 52) {
        f64::from_bits(sign_bit | (1u64 << 52))
    } else {
        f64::from_bits(sign_bit | mant)
    }
}

/// Exact powers of ten representable without rounding error in IEEE-754 `f64` (`10^0..=10^15`).
const POW10_F64: [f64; 16] = [
    1.0,
    10.0,
    100.0,
    1_000.0,
    10_000.0,
    100_000.0,
    1_000_000.0,
    10_000_000.0,
    100_000_000.0,
    1_000_000_000.0,
    10_000_000_000.0,
    100_000_000_000.0,
    1_000_000_000_000.0,
    10_000_000_000_000.0,
    100_000_000_000_000.0,
    1_000_000_000_000_000.0,
];

/// Overflow-free verified accumulator for fast-path `<= 15`-digit decimal float mantissas,
/// proving `frac_digits <= digit_count <= 15` so `POW10_F64[frac_digits]` is always in bounds.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        start <= end,
        end <= bytes@.len(),
        digit_count <= 15,
        digit_count as int == spec_count_ascii_digits(bytes@, start as int, end as int),
    ensures
        r.1 <= digit_count,
        r.1 <= 15,
        r.1 as int == spec_count_frac_digits(bytes@, start as int, end as int, false),
))]
fn parse_dec_mantissa_and_frac(
    bytes: &[u8],
    start: usize,
    end: usize,
    digit_count: usize,
) -> (u64, usize) {
    let mut mantissa: u64 = 0;
    let mut frac_digits: usize = 0;
    let mut seen_digits: usize = 0;
    let mut seen_dot = false;
    let mut idx = start;
    while idx < end {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                start <= idx && idx <= end && end <= bytes@.len(),
                digit_count <= 15,
                digit_count as int == spec_count_ascii_digits(bytes@, start as int, end as int),
                seen_digits as int == spec_count_ascii_digits(bytes@, start as int, idx as int),
                seen_digits <= digit_count,
                frac_digits <= seen_digits,
                mantissa as int <= spec_max_digits(seen_digits as int),
                (frac_digits as int) + spec_count_frac_digits(bytes@, idx as int, end as int, seen_dot)
                    == spec_count_frac_digits(bytes@, start as int, end as int, false),
            ]);
            verus_builtin::decreases(end - idx);
        });
        let b = bytes[idx];
        if b == b'.' {
            seen_dot = true;
        } else if b >= b'0' && b <= b'9' {
            #[cfg(verus_keep_ghost)]
            proof! {
                lemma_count_ascii_digits_split(bytes@, start as int, (idx + 1) as int, end as int);
                lemma_count_ascii_digits_bounds(bytes@, (idx + 1) as int, end as int);
                assert(seen_digits < digit_count);
                lemma_max_digits_15(seen_digits as int);
                lemma_max_digits_15((seen_digits + 1) as int);
            }
            mantissa = mantissa * 10u64 + (b - b'0') as u64;
            seen_digits += 1;
            if seen_dot {
                frac_digits += 1;
            }
        }
        idx += 1;
    }
    let _ = (digit_count, seen_digits);
    (mantissa, frac_digits)
}

/// Parse an ASCII floating-point string into IEEE-754 `f32` bits matching `(float)strtod(s, NULL)`.
///
/// Uses [`scan_nwn_float_token`] for bounds-verified tokenization, exact IEEE-754 binary64
/// parsing for C99 hex floats, a fast exact `u64 -> f64` path for decimal values up to 15 digits
/// without exponents, and `core`'s exact `f64` parser for scientific notation and high-precision
/// or extreme-exponent inputs.
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        bytes@.len() == 0 ==> r == 0u32,
))]
pub fn parse_nwn_float_strtod_bits(bytes: &[u8]) -> u32 {
    let tok = scan_nwn_float_token(bytes);
    match tok.kind {
        FLOAT_TOK_ZERO => 0.0f32.to_bits(),
        FLOAT_TOK_INF => {
            let v = if tok.neg {
                f32::NEG_INFINITY
            } else {
                f32::INFINITY
            };
            v.to_bits()
        }
        FLOAT_TOK_NAN => {
            let v = if tok.neg { -f32::NAN } else { f32::NAN };
            v.to_bits()
        }
        FLOAT_TOK_HEX => {
            let val_f64 = parse_hex_float_f64(&bytes[tok.start..tok.end], tok.neg);
            (val_f64 as f32).to_bits()
        }
        FLOAT_TOK_NUMBER => {
            if !tok.has_exp && tok.digit_count <= 15 {
                let (mantissa, frac_digits) =
                    parse_dec_mantissa_and_frac(bytes, tok.start, tok.end, tok.digit_count);
                let val_f64 = (mantissa as f64) / POW10_F64[frac_digits];
                let signed = if tok.neg { -val_f64 } else { val_f64 };
                return (signed as f32).to_bits();
            }
            match core::str::from_utf8(&bytes[tok.start..tok.end]) {
                Ok(s) => match s.parse::<f64>() {
                    Ok(v) => {
                        let signed = if tok.neg { -v } else { v };
                        (signed as f32).to_bits()
                    }
                    Err(_) => 0.0f32.to_bits(),
                },
                Err(_) => 0.0f32.to_bits(),
            }
        }
        _ => 0.0f32.to_bits(),
    }
}

/// Parse an ASCII floating-point string into `f32` matching `(float)strtod(s, NULL)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn parse_nwn_float_strtod(bytes: &[u8]) -> f32 {
    f32::from_bits(parse_nwn_float_strtod_bits(bytes))
}

/// Parse a `C2DA` cell as a float matching `C2DA::GetFLOATEntry`.
///
/// Returns `None` for empty/blank cells (`len == 0`) and `Some(val)` for non-empty cells.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn parse_nwn_float(bytes: &[u8]) -> Option<f32> {
    if bytes.is_empty() {
        None
    } else {
        Some(parse_nwn_float_strtod(bytes))
    }
}

/// Parse a `C2DA` cell into a flat [`TwoDaFloatCell`].
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.valid <==> bytes@.len() > 0,
        !r.valid ==> r.bits == 0u32,
))]
pub fn parse_nwn_float_cell(bytes: &[u8]) -> TwoDaFloatCell {
    if bytes.is_empty() {
        TwoDaFloatCell {
            valid: false,
            bits: 0u32,
        }
    } else {
        TwoDaFloatCell {
            valid: true,
            bits: parse_nwn_float_strtod_bits(bytes),
        }
    }
}

/// Construct a [`TwoDaIndex`] skeleton with verified row/column hash tables and pre-parsed
/// default fallback values; typed flat cell caches are attached lazily on first int/float query.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        num_rows <= MAX_2DA_ROWS,
        num_cols <= MAX_2DA_COLS,
        cols.wf(),
        rows.wf(),
        cols.spans@.len() == num_cols,
        rows.spans@.len() == num_rows,
    ensures
        r.wf(),
        !r.has_int_cache,
        !r.has_float_cache,
))]
pub fn new_twoda_index(
    fingerprint: TwoDaFingerprint,
    num_rows: usize,
    num_cols: usize,
    cols: NameHashTable,
    rows: NameHashTable,
    default_int: i32,
    default_float_bits: u32,
) -> TwoDaIndex {
    TwoDaIndex {
        fingerprint,
        num_rows,
        num_cols,
        cols,
        rows,
        default_int,
        default_float_bits,
        has_int_cache: false,
        has_float_cache: false,
        int_cells: Vec::new(),
        float_cells: Vec::new(),
        names_failed: false,
        int_failed: false,
        float_failed: false,
    }
}

impl TwoDaIndex {
    /// Attach a flat row-major integer cell cache whose length matches `num_rows * num_cols`.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            old(self).wf(),
        ensures
            final(self).wf(),
            r ==> final(self).has_int_cache,
            !r ==> final(self).has_int_cache == old(self).has_int_cache,
    ))]
    pub fn attach_int_cells(&mut self, cells: Vec<TwoDaIntCell>) -> bool {
        match checked_cell_count(self.num_rows, self.num_cols) {
            Some(total) => {
                if cells.len() == total {
                    self.int_cells = cells;
                    self.has_int_cache = true;
                    true
                } else {
                    false
                }
            }
            None => false,
        }
    }

    /// Attach a flat row-major float cell cache whose length matches `num_rows * num_cols`.
    ///
    /// Any blank cell (`!cell.valid`) with non-zero bits is sanitized to `0` so the
    /// `GetFLOATEntry(row_label, col_idx)` overload never exposes stale bits on blank cells.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            old(self).wf(),
        ensures
            final(self).wf(),
            r ==> final(self).has_float_cache,
            !r ==> final(self).has_float_cache == old(self).has_float_cache,
    ))]
    pub fn attach_float_cells(&mut self, mut cells: Vec<TwoDaFloatCell>) -> bool {
        match checked_cell_count(self.num_rows, self.num_cols) {
            Some(total) => {
                if cells.len() == total {
                    let mut i: usize = 0;
                    while i < total {
                        #[cfg(verus_keep_ghost)]
                        verus_builtin_macros::verus_proof_expr!({
                            verus_builtin::invariant([
                                i <= total,
                                cells@.len() == total,
                                forall|k: int| 0 <= k < i as int ==> (
                                    !(#[trigger] cells@[k]).valid ==> cells@[k].bits == 0u32
                                ),
                            ]);
                            verus_builtin::decreases(total - i);
                        });
                        if !cells[i].valid && cells[i].bits != 0 {
                            cells[i] = TwoDaFloatCell {
                                valid: false,
                                bits: 0u32,
                            };
                        }
                        i += 1;
                    }
                    self.float_cells = cells;
                    self.has_float_cache = true;
                    true
                } else {
                    false
                }
            }
            None => false,
        }
    }

    /// O(1) case-insensitive column label lookup (`C2DA::GetColumnIndex`).
    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            self.wf(),
        ensures
            match r {
                Some(c) => c < self.num_cols
                    && self.cols.is_first_match(name@, c as int),
                None => !self.cols.has_key(name@),
            }
    ))]
    pub fn col_index(&self, name: &[u8]) -> Option<usize> {
        self.cols.lookup(name)
    }

    /// O(1) case-insensitive row label lookup (`C2DA::GetRowIndex`).
    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            self.wf(),
        ensures
            match r {
                Some(row) => row < self.num_rows
                    && self.rows.is_first_match(name@, row as int),
                None => !self.rows.has_key(name@),
            }
    ))]
    pub fn row_index(&self, name: &[u8]) -> Option<usize> {
        self.rows.lookup(name)
    }

    /// Cached lookup for `C2DA::GetINTEntry(int, int, int*)`.
    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            self.wf(),
        ensures
            (row < 0 || col < 0 || (row as int) >= (self.num_rows as int) || (col as int) >= (self.num_cols as int))
                ==> (!r.0 && r.1 == self.default_int),
            (row >= 0 && col >= 0 && (row as int) < (self.num_rows as int) && (col as int) < (self.num_cols as int)
                && !self.has_int_cache)
                ==> (!r.0 && r.1 == 0i32),
            (row >= 0 && col >= 0 && (row as int) < (self.num_rows as int) && (col as int) < (self.num_cols as int)
                && self.has_int_cache)
                ==> (r.0 == self.int_cells@[(row as int) * (self.num_cols as int) + (col as int)].valid
                     && r.1 == self.int_cells@[(row as int) * (self.num_cols as int) + (col as int)].value),
    ))]
    pub fn get_int_by_indices(&self, row: i32, col: i32) -> (bool, i32) {
        if row < 0 || col < 0 {
            return (false, self.default_int);
        }
        let ru = row as usize;
        let cu = col as usize;
        if ru >= self.num_rows || cu >= self.num_cols {
            return (false, self.default_int);
        }
        if !self.has_int_cache {
            return (false, 0);
        }
        match cell_flat_index(ru, cu, self.num_rows, self.num_cols) {
            Some(idx) => {
                if idx >= self.int_cells.len() {
                    return (false, 0);
                }
                let cell = self.int_cells[idx];
                (cell.valid, cell.value)
            }
            None => (false, self.default_int),
        }
    }

    /// Cached lookup for `C2DA::GetINTEntry(int, CExoString const&, int*)`.
    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            self.wf(),
        ensures
            (!self.cols.has_key(col_name@) || row < 0 || (row as int) >= (self.num_rows as int))
                ==> (!r.0 && r.1 == self.default_int),
            forall|ci: int|
                #[trigger] self.cols.is_first_match(col_name@, ci)
                && row >= 0 && (row as int) < (self.num_rows as int)
                ==> (
                    if self.has_int_cache {
                        r.0 == self.int_cells@[(row as int) * (self.num_cols as int) + ci].valid
                        && r.1 == self.int_cells@[(row as int) * (self.num_cols as int) + ci].value
                    } else {
                        !r.0 && r.1 == 0i32
                    }
                ),
    ))]
    pub fn get_int_by_row_col_name(&self, row: i32, col_name: &[u8]) -> (bool, i32) {
        let col = match self.col_index(col_name) {
            Some(c) => c,
            None => return (false, self.default_int),
        };
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(self.cols.has_key(col_name@));
        }
        let res = self.get_int_by_indices(row, col as i32);
        #[cfg(verus_keep_ghost)]
        proof! {
            assert forall|ci: int|
                self.cols.is_first_match(col_name@, ci)
                && row >= 0 && (row as int) < (self.num_rows as int)
                implies (
                    if self.has_int_cache {
                        res.0 == self.int_cells@[(row as int) * (self.num_cols as int) + ci].valid
                        && res.1 == self.int_cells@[(row as int) * (self.num_cols as int) + ci].value
                    } else {
                        !res.0 && res.1 == 0i32
                    }
                ) by {
                self.cols.lemma_first_match_unique(col_name@, ci, col as int);
            }
        }
        res
    }

    /// Cached lookup for `C2DA::GetINTEntry(CExoString const&, CExoString const&, int*)`.
    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            self.wf(),
        ensures
            (!self.rows.has_key(row_name@) || !self.cols.has_key(col_name@))
                ==> (!r.0 && r.1 == self.default_int),
            forall|ri: int, ci: int|
                #[trigger] self.rows.is_first_match(row_name@, ri)
                && #[trigger] self.cols.is_first_match(col_name@, ci)
                ==> (
                    if self.has_int_cache {
                        r.0 == self.int_cells@[ri * (self.num_cols as int) + ci].valid
                        && r.1 == self.int_cells@[ri * (self.num_cols as int) + ci].value
                    } else {
                        !r.0 && r.1 == 0i32
                    }
                ),
    ))]
    pub fn get_int_by_labels(&self, row_name: &[u8], col_name: &[u8]) -> (bool, i32) {
        let row = match self.row_index(row_name) {
            Some(ri) => ri,
            None => return (false, self.default_int),
        };
        let col = match self.col_index(col_name) {
            Some(ci) => ci,
            None => return (false, self.default_int),
        };
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(self.rows.has_key(row_name@));
            assert(self.cols.has_key(col_name@));
        }
        let res = self.get_int_by_indices(row as i32, col as i32);
        #[cfg(verus_keep_ghost)]
        proof! {
            assert forall|ri: int, ci: int|
                self.rows.is_first_match(row_name@, ri)
                && self.cols.is_first_match(col_name@, ci)
                implies (
                    if self.has_int_cache {
                        res.0 == self.int_cells@[ri * (self.num_cols as int) + ci].valid
                        && res.1 == self.int_cells@[ri * (self.num_cols as int) + ci].value
                    } else {
                        !res.0 && res.1 == 0i32
                    }
                ) by {
                self.rows.lemma_first_match_unique(row_name@, ri, row as int);
                self.cols.lemma_first_match_unique(col_name@, ci, col as int);
            }
        }
        res
    }

    /// Cached lookup for `C2DA::GetINTEntry(CExoString const&, int, int*)`.
    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            self.wf(),
        ensures
            (!self.rows.has_key(row_name@) || col < 0 || (col as int) >= (self.num_cols as int))
                ==> (!r.0 && r.1 == self.default_int),
            forall|ri: int|
                #[trigger] self.rows.is_first_match(row_name@, ri)
                && col >= 0 && (col as int) < (self.num_cols as int)
                ==> (
                    if self.has_int_cache {
                        r.0 == self.int_cells@[ri * (self.num_cols as int) + (col as int)].valid
                        && r.1 == self.int_cells@[ri * (self.num_cols as int) + (col as int)].value
                    } else {
                        !r.0 && r.1 == 0i32
                    }
                ),
    ))]
    pub fn get_int_by_row_name_col(&self, row_name: &[u8], col: i32) -> (bool, i32) {
        let row = match self.row_index(row_name) {
            Some(ri) => ri,
            None => return (false, self.default_int),
        };
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(self.rows.has_key(row_name@));
        }
        let res = self.get_int_by_indices(row as i32, col);
        #[cfg(verus_keep_ghost)]
        proof! {
            assert forall|ri: int|
                self.rows.is_first_match(row_name@, ri)
                && col >= 0 && (col as int) < (self.num_cols as int)
                implies (
                    if self.has_int_cache {
                        res.0 == self.int_cells@[ri * (self.num_cols as int) + (col as int)].valid
                        && res.1 == self.int_cells@[ri * (self.num_cols as int) + (col as int)].value
                    } else {
                        !res.0 && res.1 == 0i32
                    }
                ) by {
                self.rows.lemma_first_match_unique(row_name@, ri, row as int);
            }
        }
        res
    }

    /// Cached lookup for `C2DA::GetFLOATEntry(int, int, float*)`, returning raw `f32` bits.
    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            self.wf(),
        ensures
            (row < 0 || col < 0 || (row as int) >= (self.num_rows as int) || (col as int) >= (self.num_cols as int))
                ==> (!r.0 && r.1 == self.default_float_bits),
            (row >= 0 && col >= 0 && (row as int) < (self.num_rows as int) && (col as int) < (self.num_cols as int)
                && !self.has_float_cache)
                ==> (!r.0 && r.1 == 0u32),
            (row >= 0 && col >= 0 && (row as int) < (self.num_rows as int) && (col as int) < (self.num_cols as int)
                && self.has_float_cache)
                ==> (r.0 == self.float_cells@[(row as int) * (self.num_cols as int) + (col as int)].valid
                     && r.1 == self.float_cells@[(row as int) * (self.num_cols as int) + (col as int)].bits),
    ))]
    pub fn get_float_bits_by_indices(&self, row: i32, col: i32) -> (bool, u32) {
        if row < 0 || col < 0 {
            return (false, self.default_float_bits);
        }
        let ru = row as usize;
        let cu = col as usize;
        if ru >= self.num_rows || cu >= self.num_cols {
            return (false, self.default_float_bits);
        }
        if !self.has_float_cache {
            return (false, 0);
        }
        match cell_flat_index(ru, cu, self.num_rows, self.num_cols) {
            Some(idx) => {
                if idx >= self.float_cells.len() {
                    return (false, 0);
                }
                let cell = self.float_cells[idx];
                (cell.valid, cell.bits)
            }
            None => (false, self.default_float_bits),
        }
    }

    /// Cached lookup for `C2DA::GetFLOATEntry(int, CExoString const&, float*)`, returning raw `f32` bits.
    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            self.wf(),
        ensures
            (!self.cols.has_key(col_name@) || row < 0 || (row as int) >= (self.num_rows as int))
                ==> (!r.0 && r.1 == self.default_float_bits),
            forall|ci: int|
                #[trigger] self.cols.is_first_match(col_name@, ci)
                && row >= 0 && (row as int) < (self.num_rows as int)
                ==> (
                    if self.has_float_cache {
                        r.0 == self.float_cells@[(row as int) * (self.num_cols as int) + ci].valid
                        && r.1 == self.float_cells@[(row as int) * (self.num_cols as int) + ci].bits
                    } else {
                        !r.0 && r.1 == 0u32
                    }
                ),
    ))]
    pub fn get_float_bits_by_row_col_name(&self, row: i32, col_name: &[u8]) -> (bool, u32) {
        let col = match self.col_index(col_name) {
            Some(c) => c,
            None => return (false, self.default_float_bits),
        };
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(self.cols.has_key(col_name@));
        }
        let res = self.get_float_bits_by_indices(row, col as i32);
        #[cfg(verus_keep_ghost)]
        proof! {
            assert forall|ci: int|
                self.cols.is_first_match(col_name@, ci)
                && row >= 0 && (row as int) < (self.num_rows as int)
                implies (
                    if self.has_float_cache {
                        res.0 == self.float_cells@[(row as int) * (self.num_cols as int) + ci].valid
                        && res.1 == self.float_cells@[(row as int) * (self.num_cols as int) + ci].bits
                    } else {
                        !res.0 && res.1 == 0u32
                    }
                ) by {
                self.cols.lemma_first_match_unique(col_name@, ci, col as int);
            }
        }
        res
    }

    /// Cached lookup for `C2DA::GetFLOATEntry(CExoString const&, CExoString const&, float*)`,
    /// returning raw `f32` bits.
    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            self.wf(),
        ensures
            (!self.rows.has_key(row_name@) || !self.cols.has_key(col_name@))
                ==> (!r.0 && r.1 == self.default_float_bits),
            forall|ri: int, ci: int|
                #[trigger] self.rows.is_first_match(row_name@, ri)
                && #[trigger] self.cols.is_first_match(col_name@, ci)
                ==> (
                    if self.has_float_cache {
                        r.0 == self.float_cells@[ri * (self.num_cols as int) + ci].valid
                        && r.1 == self.float_cells@[ri * (self.num_cols as int) + ci].bits
                    } else {
                        !r.0 && r.1 == 0u32
                    }
                ),
    ))]
    pub fn get_float_bits_by_labels(&self, row_name: &[u8], col_name: &[u8]) -> (bool, u32) {
        let row = match self.row_index(row_name) {
            Some(ri) => ri,
            None => return (false, self.default_float_bits),
        };
        let col = match self.col_index(col_name) {
            Some(ci) => ci,
            None => return (false, self.default_float_bits),
        };
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(self.rows.has_key(row_name@));
            assert(self.cols.has_key(col_name@));
        }
        let res = self.get_float_bits_by_indices(row as i32, col as i32);
        #[cfg(verus_keep_ghost)]
        proof! {
            assert forall|ri: int, ci: int|
                self.rows.is_first_match(row_name@, ri)
                && self.cols.is_first_match(col_name@, ci)
                implies (
                    if self.has_float_cache {
                        res.0 == self.float_cells@[ri * (self.num_cols as int) + ci].valid
                        && res.1 == self.float_cells@[ri * (self.num_cols as int) + ci].bits
                    } else {
                        !res.0 && res.1 == 0u32
                    }
                ) by {
                self.rows.lemma_first_match_unique(row_name@, ri, row as int);
                self.cols.lemma_first_match_unique(col_name@, ci, col as int);
            }
        }
        res
    }

    /// Cached lookup for `C2DA::GetFLOATEntry(CExoString const&, int, float*)`, returning raw `f32` bits.
    ///
    /// Preserves vanilla parity for this overload: any in-bounds cell (including a blank cell,
    /// whose `bits` are guaranteed `0.0f32`) yields `(true, if cell.valid { cell.bits } else { 0 })`,
    /// while out-of-bounds yields `(false, default_float_bits)`.
    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            self.wf(),
        ensures
            (!self.rows.has_key(row_name@) || col < 0 || (col as int) >= (self.num_cols as int))
                ==> (!r.0 && r.1 == self.default_float_bits),
            forall|ri: int|
                #[trigger] self.rows.is_first_match(row_name@, ri)
                && col >= 0 && (col as int) < (self.num_cols as int)
                ==> (
                    if self.has_float_cache {
                        r.0
                        && r.1 == (if self.float_cells@[ri * (self.num_cols as int) + (col as int)].valid {
                            self.float_cells@[ri * (self.num_cols as int) + (col as int)].bits
                        } else {
                            0u32
                        })
                        && r.1 == self.float_cells@[ri * (self.num_cols as int) + (col as int)].bits
                    } else {
                        !r.0 && r.1 == 0u32
                    }
                ),
    ))]
    pub fn get_float_bits_by_row_name_col(&self, row_name: &[u8], col: i32) -> (bool, u32) {
        let row = match self.row_index(row_name) {
            Some(ri) => ri,
            None => return (false, self.default_float_bits),
        };
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(self.rows.has_key(row_name@));
        }
        if col < 0 {
            return (false, self.default_float_bits);
        }
        let cu = col as usize;
        if cu >= self.num_cols {
            return (false, self.default_float_bits);
        }
        if !self.has_float_cache {
            return (false, 0);
        }
        match cell_flat_index(row, cu, self.num_rows, self.num_cols) {
            Some(idx) => {
                if idx >= self.float_cells.len() {
                    return (false, 0);
                }
                let cell = self.float_cells[idx];
                let res = (true, if cell.valid { cell.bits } else { 0u32 });
                #[cfg(verus_keep_ghost)]
                proof! {
                    assert forall|ri: int|
                        self.rows.is_first_match(row_name@, ri)
                        && col >= 0 && (col as int) < (self.num_cols as int)
                        implies (
                            res.0
                            && res.1 == (if self.float_cells@[ri * (self.num_cols as int) + (col as int)].valid {
                                self.float_cells@[ri * (self.num_cols as int) + (col as int)].bits
                            } else {
                                0u32
                            })
                            && res.1 == self.float_cells@[ri * (self.num_cols as int) + (col as int)].bits
                        ) by {
                        self.rows.lemma_first_match_unique(row_name@, ri, row as int);
                        assert(!self.float_cells@[idx as int].valid ==> self.float_cells@[idx as int].bits == 0u32);
                    }
                }
                res
            }
            None => (false, self.default_float_bits),
        }
    }

    #[inline]
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn get_float_by_indices(&self, row: i32, col: i32) -> (bool, f32) {
        let (ok, bits) = self.get_float_bits_by_indices(row, col);
        (ok, f32::from_bits(bits))
    }

    #[inline]
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn get_float_by_row_col_name(&self, row: i32, col_name: &[u8]) -> (bool, f32) {
        let (ok, bits) = self.get_float_bits_by_row_col_name(row, col_name);
        (ok, f32::from_bits(bits))
    }

    #[inline]
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn get_float_by_labels(&self, row_name: &[u8], col_name: &[u8]) -> (bool, f32) {
        let (ok, bits) = self.get_float_bits_by_labels(row_name, col_name);
        (ok, f32::from_bits(bits))
    }

    #[inline]
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn get_float_by_row_name_col(&self, row_name: &[u8], col: i32) -> (bool, f32) {
        let (ok, bits) = self.get_float_bits_by_row_name_col(row_name, col);
        (ok, f32::from_bits(bits))
    }
}

/// Direct-mapped pointer hint bucket (`0..REGISTRY_FAST_SIZE`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r < REGISTRY_FAST_SIZE,
))]
pub fn ptr_fast_bucket(ptr: usize) -> usize {
    let p64 = ptr as u64;
    let mixed = (p64 >> 4u64) ^ (p64 >> 13u64);
    let b32 = (mixed as u32) & REGISTRY_FAST_MASK;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(((mixed as u32) & 511u32) < 512u32) by (bit_vector);
    }
    b32 as usize
}

/// Select the slot with the smallest LRU timestamp (earliest index on ties).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        used.len() > 0,
    ensures
        r < used.len(),
        forall|k: int| 0 <= k < used.len() ==> used[r as int] <= used[k],
        forall|k: int| 0 <= k < r as int ==> used[r as int] < used[k],
))]
pub fn select_lru_slot(used: &[u64]) -> usize {
    let n = used.len();
    let mut best: usize = 0;
    let mut i: usize = 1;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                n == used@.len(),
                1 <= i <= n,
                best < i,
                forall|k: int| 0 <= k < i ==> used@[best as int] <= used@[k],
                forall|k: int| 0 <= k < best as int ==> used@[best as int] < used@[k],
            ]);
            verus_builtin::decreases(n - i);
        });
        if used[i] < used[best] {
            best = i;
        }
        i += 1;
    }
    best
}

/// Construct an empty [`TwoDaSlotTable`].
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.wf(),
        r.live == 0,
        forall|i: int| 0 <= i < REGISTRY_SLOTS ==> !r.occupied@[i],
))]
pub fn new_slot_table() -> TwoDaSlotTable {
    let tbl = TwoDaSlotTable {
        ptrs: vec![0usize; REGISTRY_SLOTS],
        gens: vec![0u64; REGISTRY_SLOTS],
        used: vec![0u64; REGISTRY_SLOTS],
        occupied: vec![false; REGISTRY_SLOTS],
        fast_slot: vec![-1i32; REGISTRY_FAST_SIZE],
        clock: 0,
        next_gen: 0,
        live: 0,
    };
    #[cfg(verus_keep_ghost)]
    proof! {
        lemma_count_occupied_all_false(tbl.occupied@, REGISTRY_SLOTS as int);
    }
    tbl
}

impl TwoDaSlotTable {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn new() -> Self {
        new_slot_table()
    }

    /// Find the live slot matching `c2da_ptr` via the O(1) hint table with full scan fallback.
    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            self.wf(),
        ensures
            match r {
                Some(s) => s < REGISTRY_SLOTS
                    && self.occupied@[s as int]
                    && self.ptrs@[s as int] == c2da_ptr
                    && c2da_ptr != 0,
                None => forall|i: int| 0 <= i < REGISTRY_SLOTS ==>
                    !(self.occupied@[i] && self.ptrs@[i] == c2da_ptr),
            }
    ))]
    pub fn find(&self, c2da_ptr: usize) -> Option<usize> {
        if c2da_ptr == 0 {
            return None;
        }
        let b = ptr_fast_bucket(c2da_ptr);
        let hint = self.fast_slot[b];
        if hint >= 0 && (hint as usize) < REGISTRY_SLOTS {
            let s = hint as usize;
            if self.occupied[s] && self.ptrs[s] == c2da_ptr {
                return Some(s);
            }
        }
        let mut i: usize = 0;
        while i < REGISTRY_SLOTS {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    self.wf(),
                    i <= REGISTRY_SLOTS,
                    c2da_ptr != 0,
                    forall|k: int| 0 <= k < i ==> !(self.occupied@[k] && self.ptrs@[k] == c2da_ptr),
                ]);
                verus_builtin::decreases(REGISTRY_SLOTS - i);
            });
            if self.occupied[i] && self.ptrs[i] == c2da_ptr {
                return Some(i);
            }
            i += 1;
        }
        None
    }

    /// Advance the monotonic LRU clock. When `clock == u64::MAX`, re-ranks all occupied slots
    /// into `1..=k` (preserving strict `(used[i], i)` ordering) before advancing `clock` to
    /// `k + 1` so LRU order is never inverted.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            old(self).wf(),
        ensures
            final(self).wf(),
            final(self).occupied@ == old(self).occupied@,
            final(self).ptrs@ == old(self).ptrs@,
            final(self).gens@ == old(self).gens@,
            final(self).fast_slot@ == old(self).fast_slot@,
            final(self).next_gen == old(self).next_gen,
            final(self).live == old(self).live,
            r == final(self).clock,
            r >= 1u64,
            forall|i: int| 0 <= i < REGISTRY_SLOTS ==> (#[trigger] final(self).used@[i]) < final(self).clock,
            forall|a: int, b: int|
                0 <= a < REGISTRY_SLOTS && 0 <= b < REGISTRY_SLOTS
                    && old(self).occupied@[a] && old(self).occupied@[b]
                    && spec_slot_lt(old(self).used@, a, b)
                ==> spec_slot_lt(final(self).used@, a, b),
    ))]
    fn advance_clock(&mut self) -> u64 {
        if self.clock < u64::MAX {
            self.clock = self.clock + 1u64;
            return self.clock;
        }
        let mut new_used = vec![0u64; REGISTRY_SLOTS];
        let mut max_rank: u64 = 0;
        let mut i: usize = 0;
        while i < REGISTRY_SLOTS {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    i <= REGISTRY_SLOTS,
                    self.wf(),
                    self.occupied@ == old(self).occupied@,
                    self.used@ == old(self).used@,
                    self.ptrs@ == old(self).ptrs@,
                    self.gens@ == old(self).gens@,
                    self.fast_slot@ == old(self).fast_slot@,
                    self.next_gen == old(self).next_gen,
                    self.live == old(self).live,
                    new_used@.len() == REGISTRY_SLOTS,
                    max_rank <= REGISTRY_SLOTS as u64,
                    forall|k: int| 0 <= k < REGISTRY_SLOTS ==> new_used@[k] <= max_rank,
                    forall|k: int| i as int <= k < REGISTRY_SLOTS ==> new_used@[k] == 0u64,
                    forall|k: int| 0 <= k < i as int && old(self).occupied@[k] ==>
                        new_used@[k] as int == 1 + spec_rank_count(old(self).used@, old(self).occupied@, k, REGISTRY_SLOTS as int),
                    forall|k: int| 0 <= k < i as int && !old(self).occupied@[k] ==> new_used@[k] == 0u64,
                ]);
                verus_builtin::decreases(REGISTRY_SLOTS - i);
            });
            if self.occupied[i] {
                let mut cnt: usize = 0;
                let mut j: usize = 0;
                let ui = self.used[i];
                while j < REGISTRY_SLOTS {
                    #[cfg(verus_keep_ghost)]
                    verus_builtin_macros::verus_proof_expr!({
                        verus_builtin::invariant([
                            j <= REGISTRY_SLOTS,
                            i < REGISTRY_SLOTS,
                            cnt <= j,
                            ui == self.used@[i as int],
                            self.wf(),
                            self.occupied@ == old(self).occupied@,
                            self.used@ == old(self).used@,
                            cnt as int == spec_rank_count(self.used@, self.occupied@, i as int, j as int),
                        ]);
                        verus_builtin::decreases(REGISTRY_SLOTS - j);
                    });
                    if self.occupied[j] && (self.used[j] < ui || (self.used[j] == ui && j < i)) {
                        cnt += 1;
                    }
                    j += 1;
                }
                #[cfg(verus_keep_ghost)]
                proof! {
                    lemma_rank_count_lt_slots(self.used@, self.occupied@, i as int, REGISTRY_SLOTS as int);
                }
                let rank = (cnt as u64) + 1u64;
                new_used[i] = rank;
                if rank > max_rank {
                    max_rank = rank;
                }
            }
            i += 1;
        }
        self.used = new_used;
        self.clock = max_rank + 1u64;
        #[cfg(verus_keep_ghost)]
        proof! {
            assert forall|a: int, b: int|
                0 <= a < REGISTRY_SLOTS && 0 <= b < REGISTRY_SLOTS
                    && old(self).occupied@[a] && old(self).occupied@[b]
                    && spec_slot_lt(old(self).used@, a, b)
                implies spec_slot_lt(self.used@, a, b) by {
                lemma_rank_count_mono(old(self).used@, old(self).occupied@, a, b, REGISTRY_SLOTS as int);
                assert(self.used@[a] < self.used@[b]);
            }
        }
        self.clock
    }

    /// Refresh LRU timestamp and direct-mapped hint bucket for an occupied slot.
    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            old(self).wf(),
            slot < REGISTRY_SLOTS,
            old(self).occupied@[slot as int],
        ensures
            final(self).wf(),
            final(self).occupied@ == old(self).occupied@,
            final(self).ptrs@ == old(self).ptrs@,
            final(self).gens@ == old(self).gens@,
            final(self).live == old(self).live,
            final(self).used@[slot as int] == final(self).clock,
            forall|k: int| 0 <= k < REGISTRY_SLOTS && k != slot as int ==>
                final(self).used@[k] < final(self).clock,
    ))]
    pub fn touch(&mut self, slot: usize) {
        let now = self.advance_clock();
        self.used[slot] = now;
        let b = ptr_fast_bucket(self.ptrs[slot]);
        self.fast_slot[b] = slot as i32;
    }

    /// Evict any entry matching `c2da_ptr`, bumping its slot generation.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            old(self).wf(),
        ensures
            final(self).wf(),
            forall|i: int| 0 <= i < REGISTRY_SLOTS ==>
                !(final(self).occupied@[i] && final(self).ptrs@[i] == c2da_ptr),
            match r {
                Some(s) => s < REGISTRY_SLOTS
                    && old(self).occupied@[s as int]
                    && old(self).ptrs@[s as int] == c2da_ptr
                    && final(self).occupied@ == old(self).occupied@.update(s as int, false)
                    && final(self).live + 1 == old(self).live,
                None => final(self).live == old(self).live
                    && final(self).occupied@ == old(self).occupied@,
            }
    ))]
    pub fn invalidate(&mut self, c2da_ptr: usize) -> Option<usize> {
        let s = match self.find(c2da_ptr) {
            Some(idx) => idx,
            None => return None,
        };
        #[cfg(verus_keep_ghost)]
        proof! {
            lemma_count_occupied_pos(self.occupied@, REGISTRY_SLOTS as int, s as int);
            lemma_count_occupied_update(self.occupied@, REGISTRY_SLOTS as int, s as int, false);
        }
        self.occupied[s] = false;
        self.ptrs[s] = 0;
        self.used[s] = 0;
        self.next_gen = if self.next_gen == u64::MAX {
            1u64
        } else {
            self.next_gen + 1u64
        };
        self.gens[s] = self.next_gen;
        let b = ptr_fast_bucket(c2da_ptr);
        if self.fast_slot[b] == s as i32 {
            self.fast_slot[b] = -1;
        }
        self.live -= 1;
        #[cfg(verus_keep_ghost)]
        proof! {
            assert forall|i: int| 0 <= i < REGISTRY_SLOTS implies
                !(self.occupied@[i] && self.ptrs@[i] == c2da_ptr) by {
                if i != s as int && self.occupied@[i] {
                    assert(old(self).occupied@[i] && old(self).occupied@[s as int]);
                    assert(old(self).ptrs@[i] != old(self).ptrs@[s as int]);
                }
            }
        }
        Some(s)
    }

    /// Clear all slots and hint buckets while advancing every slot generation.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            old(self).wf(),
        ensures
            final(self).wf(),
            final(self).live == 0,
            forall|i: int| 0 <= i < REGISTRY_SLOTS ==> !final(self).occupied@[i],
    ))]
    pub fn clear_all(&mut self) {
        let mut i: usize = 0;
        while i < REGISTRY_SLOTS {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    i <= REGISTRY_SLOTS,
                    self.ptrs@.len() == REGISTRY_SLOTS,
                    self.gens@.len() == REGISTRY_SLOTS,
                    self.used@.len() == REGISTRY_SLOTS,
                    self.occupied@.len() == REGISTRY_SLOTS,
                    self.fast_slot@.len() == REGISTRY_FAST_SIZE,
                    forall|k: int| 0 <= k < REGISTRY_SLOTS ==> self.used@[k] <= self.clock,
                    forall|k: int| 0 <= k < i ==> !self.occupied@[k] && self.ptrs@[k] == 0,
                ]);
                verus_builtin::decreases(REGISTRY_SLOTS - i);
            });
            self.occupied[i] = false;
            self.ptrs[i] = 0;
            self.used[i] = 0;
            self.next_gen = if self.next_gen == u64::MAX {
                1u64
            } else {
                self.next_gen + 1u64
            };
            self.gens[i] = self.next_gen;
            i += 1;
        }
        let mut b: usize = 0;
        while b < REGISTRY_FAST_SIZE {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    b <= REGISTRY_FAST_SIZE,
                    self.ptrs@.len() == REGISTRY_SLOTS,
                    self.gens@.len() == REGISTRY_SLOTS,
                    self.used@.len() == REGISTRY_SLOTS,
                    self.occupied@.len() == REGISTRY_SLOTS,
                    self.fast_slot@.len() == REGISTRY_FAST_SIZE,
                    forall|k: int| 0 <= k < REGISTRY_SLOTS ==> self.used@[k] <= self.clock,
                    forall|k: int| 0 <= k < REGISTRY_SLOTS ==>
                        !self.occupied@[k] && self.ptrs@[k] == 0,
                ]);
                verus_builtin::decreases(REGISTRY_FAST_SIZE - b);
            });
            self.fast_slot[b] = -1;
            b += 1;
        }
        self.live = 0;
        #[cfg(verus_keep_ghost)]
        proof! {
            lemma_count_occupied_all_false(self.occupied@, REGISTRY_SLOTS as int);
        }
    }

    /// Allocate or reuse a slot for `c2da_ptr`, evicting the LRU victim when full.
    ///
    /// Returns a non-mutating sentinel (`slot == REGISTRY_SLOTS`, `generation == 0`) if `c2da_ptr == 0`.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            old(self).wf(),
        ensures
            final(self).wf(),
            c2da_ptr == 0 ==> (
                r.slot == REGISTRY_SLOTS
                && r.generation == 0u64
                && !r.evicted
                && r.evicted_ptr == 0
                && !r.reused_existing
                && final(self).occupied@ == old(self).occupied@
                && final(self).ptrs@ == old(self).ptrs@
                && final(self).gens@ == old(self).gens@
                && final(self).used@ == old(self).used@
                && final(self).live == old(self).live
            ),
            c2da_ptr != 0 ==> (
                r.slot < REGISTRY_SLOTS
                && final(self).occupied@ == old(self).occupied@.update(r.slot as int, true)
                && final(self).occupied@[r.slot as int]
                && final(self).ptrs@ == old(self).ptrs@.update(r.slot as int, c2da_ptr)
                && final(self).gens@ == old(self).gens@.update(r.slot as int, r.generation)
                && final(self).used@[r.slot as int] == final(self).clock
                && (forall|k: int| 0 <= k < REGISTRY_SLOTS && k != r.slot as int ==>
                    final(self).used@[k] < final(self).clock)
                && ((exists|s: int| 0 <= s < REGISTRY_SLOTS
                    && old(self).occupied@[s] && old(self).ptrs@[s] == c2da_ptr) <==> r.reused_existing)
                && (r.reused_existing ==> (
                    old(self).occupied@[r.slot as int]
                    && old(self).ptrs@[r.slot as int] == c2da_ptr
                    && !r.evicted
                    && r.evicted_ptr == 0
                    && final(self).live == old(self).live
                ))
                && ((!r.reused_existing && !r.evicted) <==> (
                    !(exists|s: int| 0 <= s < REGISTRY_SLOTS
                        && old(self).occupied@[s] && old(self).ptrs@[s] == c2da_ptr)
                    && old(self).live < REGISTRY_SLOTS
                ))
                && ((!r.reused_existing && !r.evicted) ==> (
                    !old(self).occupied@[r.slot as int]
                    && r.evicted_ptr == 0
                    && final(self).live == old(self).live + 1
                    && (forall|k: int| 0 <= k < r.slot as int ==> old(self).occupied@[k])
                ))
                && (r.evicted <==> (
                    !(exists|s: int| 0 <= s < REGISTRY_SLOTS
                        && old(self).occupied@[s] && old(self).ptrs@[s] == c2da_ptr)
                    && old(self).live == REGISTRY_SLOTS
                ))
                && (r.evicted ==> (
                    old(self).occupied@[r.slot as int]
                    && r.evicted_ptr == old(self).ptrs@[r.slot as int]
                    && r.evicted_ptr != 0
                    && final(self).live == REGISTRY_SLOTS
                    && (forall|k: int| #![trigger old(self).used@[k]]
                        0 <= k < REGISTRY_SLOTS ==>
                            old(self).used@[r.slot as int] <= old(self).used@[k])
                    && (forall|k: int| #![trigger old(self).used@[k]]
                        0 <= k < r.slot as int ==>
                            old(self).used@[r.slot as int] < old(self).used@[k])
                ))
            ),
    ))]
    pub fn allocate_slot(&mut self, c2da_ptr: usize) -> SlotAllocResult {
        if c2da_ptr == 0 {
            return SlotAllocResult {
                slot: REGISTRY_SLOTS,
                generation: 0,
                evicted: false,
                evicted_ptr: 0,
                reused_existing: false,
            };
        }

        if let Some(s) = self.find(c2da_ptr) {
            let now = self.advance_clock();
            self.next_gen = if self.next_gen == u64::MAX {
                1u64
            } else {
                self.next_gen + 1u64
            };
            self.used[s] = now;
            self.gens[s] = self.next_gen;
            let b = ptr_fast_bucket(c2da_ptr);
            self.fast_slot[b] = s as i32;
            #[cfg(verus_keep_ghost)]
            proof! {
                assert(self.occupied@ =~= old(self).occupied@.update(s as int, true));
                assert(self.ptrs@ =~= old(self).ptrs@.update(s as int, c2da_ptr));
                assert(0 <= s as int && (s as int) < REGISTRY_SLOTS
                    && old(self).occupied@[s as int] && old(self).ptrs@[s as int] == c2da_ptr);
            }
            return SlotAllocResult {
                slot: s,
                generation: self.next_gen,
                evicted: false,
                evicted_ptr: 0,
                reused_existing: true,
            };
        }

        let mut free_slot: usize = REGISTRY_SLOTS;
        let mut i: usize = 0;
        while i < REGISTRY_SLOTS && free_slot == REGISTRY_SLOTS {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    self.wf(),
                    self.occupied@ == old(self).occupied@,
                    self.ptrs@ == old(self).ptrs@,
                    self.gens@ == old(self).gens@,
                    self.used@ == old(self).used@,
                    self.live == old(self).live,
                    i <= REGISTRY_SLOTS,
                    c2da_ptr != 0,
                    forall|k: int| 0 <= k < REGISTRY_SLOTS ==>
                        !(self.occupied@[k] && self.ptrs@[k] == c2da_ptr),
                    free_slot == REGISTRY_SLOTS
                        ==> forall|k: int| 0 <= k < i ==> self.occupied@[k],
                    free_slot <= REGISTRY_SLOTS,
                    free_slot < REGISTRY_SLOTS
                        ==> (!self.occupied@[free_slot as int]
                            && forall|k: int| 0 <= k < free_slot as int ==> self.occupied@[k]),
                ]);
                verus_builtin::decreases(
                    (REGISTRY_SLOTS - i) + (if free_slot == REGISTRY_SLOTS { 1usize } else { 0usize })
                );
            });
            if !self.occupied[i] {
                free_slot = i;
            } else {
                i += 1;
            }
        }

        if free_slot < REGISTRY_SLOTS {
            #[cfg(verus_keep_ghost)]
            proof! {
                lemma_count_occupied_lt_if_false(
                    self.occupied@,
                    REGISTRY_SLOTS as int,
                    free_slot as int,
                );
                lemma_count_occupied_update(
                    self.occupied@,
                    REGISTRY_SLOTS as int,
                    free_slot as int,
                    true,
                );
            }
            let now = self.advance_clock();
            self.next_gen = if self.next_gen == u64::MAX {
                1u64
            } else {
                self.next_gen + 1u64
            };
            self.occupied[free_slot] = true;
            self.ptrs[free_slot] = c2da_ptr;
            self.used[free_slot] = now;
            self.gens[free_slot] = self.next_gen;
            let b = ptr_fast_bucket(c2da_ptr);
            self.fast_slot[b] = free_slot as i32;
            self.live += 1;
            return SlotAllocResult {
                slot: free_slot,
                generation: self.next_gen,
                evicted: false,
                evicted_ptr: 0,
                reused_existing: false,
            };
        }

        #[cfg(verus_keep_ghost)]
        proof! {
            lemma_count_occupied_all_true(self.occupied@, REGISTRY_SLOTS as int);
        }
        let used_slice = self.used.as_slice();
        let victim = select_lru_slot(used_slice);
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(used_slice@ == old(self).used@);
            assert forall|k: int| #![trigger old(self).used@[k]]
                0 <= k < REGISTRY_SLOTS
                implies old(self).used@[victim as int] <= old(self).used@[k]
            by {
                assert(used_slice@[k] == old(self).used@[k]);
            }
            assert forall|k: int| #![trigger old(self).used@[k]]
                0 <= k < victim as int
                implies old(self).used@[victim as int] < old(self).used@[k]
            by {
                assert(used_slice@[k] == old(self).used@[k]);
            }
            assert(old(self).occupied@[victim as int]);
            assert(old(self).ptrs@[victim as int] != 0);
        }
        let old_ptr = self.ptrs[victim];
        let old_b = ptr_fast_bucket(old_ptr);
        if self.fast_slot[old_b] == victim as i32 {
            self.fast_slot[old_b] = -1;
        }
        let now = self.advance_clock();
        self.next_gen = if self.next_gen == u64::MAX {
            1u64
        } else {
            self.next_gen + 1u64
        };
        self.ptrs[victim] = c2da_ptr;
        self.used[victim] = now;
        self.gens[victim] = self.next_gen;
        let b = ptr_fast_bucket(c2da_ptr);
        self.fast_slot[b] = victim as i32;
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(self.occupied@ =~= old(self).occupied@.update(victim as int, true));
            assert(self.ptrs@ =~= old(self).ptrs@.update(victim as int, c2da_ptr));
            assert(self.gens@ =~= old(self).gens@.update(victim as int, self.next_gen));
        }
        SlotAllocResult {
            slot: victim,
            generation: self.next_gen,
            evicted: true,
            evicted_ptr: old_ptr,
            reused_existing: false,
        }
    }

    /// Checked variant of [`Self::allocate_slot`] returning `None` when `c2da_ptr == 0`.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            old(self).wf(),
        ensures
            final(self).wf(),
            match r {
                Some(res) => c2da_ptr != 0
                    && res.slot < REGISTRY_SLOTS
                    && final(self).occupied@[res.slot as int]
                    && final(self).ptrs@[res.slot as int] == c2da_ptr,
                None => c2da_ptr == 0
                    && final(self).occupied@ == old(self).occupied@
                    && final(self).ptrs@ == old(self).ptrs@
                    && final(self).live == old(self).live,
            }
    ))]
    pub fn try_allocate_slot(&mut self, c2da_ptr: usize) -> Option<SlotAllocResult> {
        if c2da_ptr == 0 {
            return None;
        }
        Some(self.allocate_slot(c2da_ptr))
    }
}

impl Default for TwoDaSlotTable {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn default() -> Self {
        Self::new()
    }
}

/// Construct an empty [`TwoDaRegistry`].
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.wf(),
        r.meta.live == 0,
))]
pub fn new_twoda_registry() -> TwoDaRegistry {
    let meta = new_slot_table();
    let mut tables: Vec<Option<TwoDaIndex>> = Vec::with_capacity(REGISTRY_SLOTS);
    let mut i: usize = 0;
    while i < REGISTRY_SLOTS {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= REGISTRY_SLOTS,
                tables@.len() == i,
                forall|k: int| 0 <= k < i ==> tables@[k].is_none(),
            ]);
            verus_builtin::decreases(REGISTRY_SLOTS - i);
        });
        tables.push(None);
        i += 1;
    }
    TwoDaRegistry { meta, tables }
}

impl TwoDaRegistry {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn new() -> Self {
        new_twoda_registry()
    }

    /// Insert or replace the cached [`TwoDaIndex`] for `c2da_ptr`.
    ///
    /// Rejects `c2da_ptr == 0` cleanly without mutating the registry, returning a sentinel
    /// `SlotAllocResult` (`slot == REGISTRY_SLOTS`, `generation == 0`).
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            old(self).wf(),
            index.wf(),
        ensures
            final(self).wf(),
            c2da_ptr == 0 ==> (
                r.slot == REGISTRY_SLOTS
                && r.generation == 0u64
                && !r.evicted
                && !r.reused_existing
                && final(self).meta.occupied@ == old(self).meta.occupied@
                && final(self).meta.ptrs@ == old(self).meta.ptrs@
                && final(self).meta.live == old(self).meta.live
                && final(self).tables@ == old(self).tables@
            ),
            c2da_ptr != 0 ==> (
                r.slot < REGISTRY_SLOTS
                && final(self).meta.occupied@[r.slot as int]
                && final(self).meta.ptrs@[r.slot as int] == c2da_ptr
                && final(self).tables@ == old(self).tables@.update(r.slot as int, Some(index))
            ),
    ))]
    pub fn insert(&mut self, c2da_ptr: usize, index: TwoDaIndex) -> SlotAllocResult {
        if c2da_ptr == 0 {
            return SlotAllocResult {
                slot: REGISTRY_SLOTS,
                generation: 0,
                evicted: false,
                evicted_ptr: 0,
                reused_existing: false,
            };
        }
        let res = self.meta.allocate_slot(c2da_ptr);
        if res.slot < REGISTRY_SLOTS {
            self.tables[res.slot] = Some(index);
        }
        res
    }

    /// Checked variant of [`Self::insert`] returning `None` when `c2da_ptr == 0`.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            old(self).wf(),
            index.wf(),
        ensures
            final(self).wf(),
            match r {
                Some(res) => c2da_ptr != 0
                    && res.slot < REGISTRY_SLOTS
                    && final(self).meta.occupied@[res.slot as int]
                    && final(self).meta.ptrs@[res.slot as int] == c2da_ptr,
                None => c2da_ptr == 0
                    && final(self).meta.live == old(self).meta.live
                    && final(self).tables@ == old(self).tables@,
            }
    ))]
    pub fn try_insert(&mut self, c2da_ptr: usize, index: TwoDaIndex) -> Option<SlotAllocResult> {
        if c2da_ptr == 0 {
            return None;
        }
        Some(self.insert(c2da_ptr, index))
    }

    /// Evict any cached [`TwoDaIndex`] for `c2da_ptr`. Returns `true` if one was present.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            old(self).wf(),
        ensures
            final(self).wf(),
            forall|i: int| 0 <= i < REGISTRY_SLOTS ==>
                !(final(self).meta.occupied@[i] && final(self).meta.ptrs@[i] == c2da_ptr),
    ))]
    pub fn invalidate(&mut self, c2da_ptr: usize) -> bool {
        match self.meta.invalidate(c2da_ptr) {
            Some(s) => {
                self.tables[s] = None;
                true
            }
            None => false,
        }
    }

    /// Drop all cached tables and reset slot metadata.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            old(self).wf(),
        ensures
            final(self).wf(),
            final(self).meta.live == 0,
    ))]
    pub fn clear(&mut self) {
        self.meta.clear_all();
        let mut i: usize = 0;
        while i < REGISTRY_SLOTS {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    i <= REGISTRY_SLOTS,
                    self.meta.wf(),
                    self.meta.live == 0,
                    self.tables@.len() == REGISTRY_SLOTS,
                    forall|k: int| 0 <= k < REGISTRY_SLOTS ==> !self.meta.occupied@[k],
                    forall|k: int| 0 <= k < i ==> self.tables@[k].is_none(),
                ]);
                verus_builtin::decreases(REGISTRY_SLOTS - i);
            });
            self.tables[i] = None;
            i += 1;
        }
    }

    /// Number of currently cached `C2DA` tables.
    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            self.wf(),
        ensures
            r == self.meta.live,
            r <= REGISTRY_SLOTS,
    ))]
    pub fn live_count(&self) -> usize {
        self.meta.live
    }

    /// Look up `c2da_ptr` and touch its LRU timestamp on hit, returning a shared reference.
    #[inline]
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn get_touch(&mut self, c2da_ptr: usize) -> Option<&TwoDaIndex> {
        let slot = self.meta.find(c2da_ptr)?;
        self.meta.touch(slot);
        self.tables[slot].as_ref()
    }

    /// Look up `c2da_ptr` and touch its LRU timestamp on hit, returning a mutable reference.
    #[inline]
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn get_touch_mut(&mut self, c2da_ptr: usize) -> Option<&mut TwoDaIndex> {
        let slot = self.meta.find(c2da_ptr)?;
        self.meta.touch(slot);
        self.tables[slot].as_mut()
    }
}

impl Default for TwoDaRegistry {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Independent reference oracle for ASCII case-insensitive equality.
    fn oracle_eq_icase(a: &[u8], b: &[u8]) -> bool {
        if a.len() != b.len() {
            return false;
        }
        a.iter()
            .zip(b.iter())
            .all(|(&x, &y)| x.to_ascii_lowercase() == y.to_ascii_lowercase())
    }

    /// Independent linear first-match scan oracle matching vanilla `C2DA::GetColumnIndex`/`GetRowIndex`.
    fn oracle_linear_find(labels: &[&[u8]], key: &[u8]) -> Option<usize> {
        labels.iter().position(|&lbl| oracle_eq_icase(lbl, key))
    }

    /// Independent reference parser matching vanilla `C2DA::GetINTEntry` semantics.
    fn oracle_nwn_int(bytes: &[u8]) -> Option<i32> {
        if bytes.is_empty() {
            return None;
        }
        if bytes.len() >= 3 && bytes[0] == b'0' && (bytes[1] == b'x' || bytes[1] == b'X') {
            let mut acc: u64 = 0;
            for &b in &bytes[2..] {
                let d = match b {
                    b'0'..=b'9' => (b - b'0') as u64,
                    b'a'..=b'f' => (b - b'a' + 10) as u64,
                    b'A'..=b'F' => (b - b'A' + 10) as u64,
                    _ => break,
                };
                acc = if acc <= 0x0FFF_FFFF {
                    (acc << 4) | d
                } else {
                    0xFFFF_FFFF
                };
            }
            return Some((acc as u32) as i32);
        }
        let s_end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
        let trimmed = &bytes[..s_end];
        let mut idx = 0;
        while idx < trimmed.len()
            && matches!(trimmed[idx], b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c)
        {
            idx += 1;
        }
        if idx >= trimmed.len() {
            return Some(0);
        }
        let mut neg = false;
        if trimmed[idx] == b'-' {
            neg = true;
            idx += 1;
        } else if trimmed[idx] == b'+' {
            idx += 1;
        }
        let mut acc: i128 = 0;
        while idx < trimmed.len() && trimmed[idx].is_ascii_digit() {
            acc = acc * 10 + (trimmed[idx] - b'0') as i128;
            if acc > 0x8000_0000 {
                acc = 0x8000_0000;
            }
            idx += 1;
        }
        let val = if neg {
            (-acc).clamp(i32::MIN as i128, i32::MAX as i128) as i32
        } else {
            acc.clamp(i32::MIN as i128, i32::MAX as i128) as i32
        };
        Some(val)
    }

    #[test]
    fn ascii_lower_and_icase_exhaustive() {
        for b in 0u8..=255u8 {
            assert_eq!(ascii_lower(b), b.to_ascii_lowercase());
            assert_eq!(ascii_lower(ascii_lower(b)), ascii_lower(b));
        }
        let pairs: &[(&[u8], &[u8])] = &[
            (b"", b""),
            (b"LABEL", b"label"),
            (b"FootstepType", b"FOOTSTEPTYPE"),
            (b"Action0", b"action0"),
            (b"0xFF", b"0Xff"),
            (b"abc", b"abcd"),
            (b"a_b-1", b"A_B-1"),
            (&[0xC0, b'A'], &[0xC0, b'a']),
            (&[0xC0, b'A'], &[0xE0, b'a']),
        ];
        for &(a, b) in pairs {
            assert_eq!(eq_ignore_ascii_case(a, b), oracle_eq_icase(a, b));
            assert_eq!(eq_ignore_ascii_case(a, b), eq_ignore_ascii_case(b, a));
        }
    }

    #[test]
    fn flat_index_and_pow2_bounds() {
        assert_eq!(checked_cell_count(0, 0), Some(0));
        assert_eq!(checked_cell_count(100, 0), Some(0));
        assert_eq!(checked_cell_count(100, 50), Some(5000));
        assert_eq!(checked_cell_count(MAX_2DA_ROWS + 1, 1), None);
        assert_eq!(checked_cell_count(1, MAX_2DA_COLS + 1), None);
        assert_eq!(checked_cell_count(MAX_2DA_ROWS, MAX_2DA_COLS), None);
        assert_eq!(checked_cell_count(1024, 4096), Some(MAX_2DA_CELLS));
        assert_eq!(checked_cell_count(1025, 4096), None);

        assert_eq!(cell_flat_index(0, 0, 10, 5), Some(0));
        assert_eq!(cell_flat_index(9, 4, 10, 5), Some(49));
        assert_eq!(cell_flat_index(10, 0, 10, 5), None);
        assert_eq!(cell_flat_index(0, 5, 10, 5), None);
        assert_eq!(cell_flat_index(0, 0, 0, 5), None);

        assert_eq!(next_pow2_table_cap(0), Some(4));
        assert_eq!(next_pow2_table_cap(1), Some(4));
        assert_eq!(next_pow2_table_cap(2), Some(4));
        assert_eq!(next_pow2_table_cap(3), Some(8));
        assert_eq!(next_pow2_table_cap(4), Some(8));
        assert_eq!(next_pow2_table_cap(5), Some(16));
        assert_eq!(next_pow2_table_cap(MAX_HASH_CAP / 2), Some(MAX_HASH_CAP));
        assert_eq!(next_pow2_table_cap(MAX_HASH_CAP / 2 + 1), None);
    }

    #[test]
    fn hash_table_first_match_duplicates_and_empty_labels() {
        let labels: &[&[u8]] = &[
            b"LABEL",
            b"FootstepType",
            b"",
            b"footsteptype", // duplicate (different case) -> must resolve to 1!
            b"SizeCategory",
            b"", // duplicate empty -> must resolve to 2!
            b"LABEL", // duplicate -> must resolve to 0!
            b"WalkDist",
        ];
        let mut tbl = NameHashTable::with_expected(labels.len()).unwrap();
        for &lbl in labels {
            assert!(tbl.push_entry(lbl));
        }
        assert_eq!(tbl.len(), labels.len());

        let queries: &[&[u8]] = &[
            b"label",
            b"LABEL",
            b"FootstepType",
            b"FOOTSTEPTYPE",
            b"",
            b"sizecategory",
            b"WALKDIST",
            b"missing",
            b"LABEL2",
        ];
        for &q in queries {
            assert_eq!(tbl.lookup(q), oracle_linear_find(labels, q));
        }
    }

    #[test]
    fn hash_table_full_table_terminates() {
        // Deliberately fill every bucket (no -1 empty slot) to confirm termination without loop.
        let mut tbl = new_name_hash_table(4);
        assert!(tbl.push_entry(b"a"));
        assert!(tbl.push_entry(b"b"));
        assert!(tbl.push_entry(b"c"));
        assert!(tbl.push_entry(b"d"));
        // 5th distinct entry cannot fit in 4 buckets -> returns false cleanly.
        assert!(!tbl.push_entry(b"e"));
        assert_eq!(tbl.lookup(b"A"), Some(0));
        assert_eq!(tbl.lookup(b"D"), Some(3));
        assert_eq!(tbl.lookup(b"not_present"), None);
    }

    #[test]
    fn int_parser_matches_vanilla_and_clamps_overflow() {
        let cases: &[(&[u8], Option<i32>)] = &[
            (b"", None),
            (b"0", Some(0)),
            (b"-0", Some(0)),
            (b"+0", Some(0)),
            (b"42", Some(42)),
            (b"   \t\n\r+123abc", Some(123)),
            (b"  -987.65", Some(-987)),
            (b"abc", Some(0)),
            (b"-", Some(0)),
            (b"+", Some(0)),
            (b"   ", Some(0)),
            (b"0x", Some(0)),     // len == 2 -> decimal strtol("0x") == 0
            (b"0x0", Some(0)),
            (b"0x1a", Some(0x1a)),
            (b"0XFF", Some(0xff)),
            (b"0x7FFFFFFF", Some(i32::MAX)),
            (b"0x80000000", Some(i32::MIN)),
            (b"0xFFFFFFFF", Some(-1)),
            (b"0x000000000010", Some(16)),
            (b"0xZZZ", Some(0)),  // matches sscanf("%x") consuming '0'
            (b" 0x10", Some(0)),  // leading space prevents hex branch -> decimal strtol(" 0x10") == 0!
            (b"-0x10", Some(0)),  // leading '-' prevents hex branch -> decimal strtol("-0x10") == 0!
            (b"2147483647", Some(i32::MAX)),
            (b"-2147483648", Some(i32::MIN)),
            (b"99999999999999999999999", Some(i32::MAX)),
            (b"-99999999999999999999999", Some(i32::MIN)),
            (b"123\0456", Some(123)),
            (b"0x12\034", Some(0x12)),
        ];
        for &(input, expected) in cases {
            assert_eq!(parse_nwn_int(input), expected, "input={input:?}");
            assert_eq!(parse_nwn_int(input), oracle_nwn_int(input), "oracle={input:?}");
            let cell = parse_nwn_int_cell(input);
            match expected {
                Some(v) => assert_eq!(cell, TwoDaIntCell { valid: true, value: v }),
                None => assert_eq!(cell, TwoDaIntCell { valid: false, value: 0 }),
            }
        }
        // Default value always uses base-10 strtol (never 0x hex).
        assert_eq!(parse_nwn_int_decimal(b"0x10"), 0);
        assert_eq!(parse_nwn_int_decimal(b"-1"), -1);
    }

    #[test]
    fn float_parser_matches_strtod_semantics() {
        assert_eq!(parse_nwn_float(b""), None);
        assert_eq!(parse_nwn_float(b"0"), Some(0.0));
        assert_eq!(parse_nwn_float(b"0.0"), Some(0.0));
        let neg_zero = parse_nwn_float(b"-0.0").unwrap();
        assert_eq!(neg_zero.to_bits(), (-0.0f32).to_bits());
        assert_eq!(parse_nwn_float(b"   \t+1.5"), Some(1.5));
        assert_eq!(parse_nwn_float(b" -2.25xyz"), Some(-2.25));
        assert_eq!(parse_nwn_float(b".5"), Some(0.5));
        assert_eq!(parse_nwn_float(b"-.5"), Some(-0.5));
        assert_eq!(parse_nwn_float(b"5."), Some(5.0));
        assert_eq!(parse_nwn_float(b"1.25e2"), Some(125.0));
        assert_eq!(parse_nwn_float(b"1.25E-2"), Some(0.0125));
        assert_eq!(parse_nwn_float(b"1.5e+"), Some(1.5)); // incomplete exponent ignored
        assert_eq!(parse_nwn_float(b"1.5ex"), Some(1.5));
        assert_eq!(parse_nwn_float(b"abc"), Some(0.0));
        assert_eq!(parse_nwn_float(b"."), Some(0.0));
        assert_eq!(parse_nwn_float(b"-."), Some(0.0));
        assert_eq!(parse_nwn_float(b"1.5\099"), Some(1.5));
        assert_eq!(parse_nwn_float(b"1e500"), Some(f32::INFINITY));
        assert_eq!(parse_nwn_float(b"-1e500"), Some(f32::NEG_INFINITY));
        assert_eq!(parse_nwn_float(b"1e-500"), Some(0.0));
        assert_eq!(parse_nwn_float(b"inf"), Some(f32::INFINITY));
        assert_eq!(parse_nwn_float(b"-Infinity"), Some(f32::NEG_INFINITY));
        assert!(parse_nwn_float(b"NaN").unwrap().is_nan());
        // High precision (>15 digits) falls back to exact f64 parser.
        assert_eq!(
            parse_nwn_float(b"0.1234567890123456789"),
            Some(0.1234567890123456789_f64 as f32)
        );
    }

    #[test]
    fn twoda_index_queries_and_fourth_float_overload_quirk() {
        let mut cols = NameHashTable::with_expected(3).unwrap();
        assert!(cols.push_entry(b"LABEL"));
        assert!(cols.push_entry(b"INTVAL"));
        assert!(cols.push_entry(b"FLTVAL"));

        let mut rows = NameHashTable::with_expected(2).unwrap();
        assert!(rows.push_entry(b"0"));
        assert!(rows.push_entry(b"1"));

        let fp = TwoDaFingerprint {
            array_data: 0x1000,
            row_label: 0x2000,
            col_label: 0x3000,
            num_rows: 2,
            num_cols: 3,
            default_ptr: 0x4000,
            default_len: 2,
        };
        let mut idx = new_twoda_index(
            fp,
            2,
            3,
            cols,
            rows,
            -7,
            (-3.5f32).to_bits(),
        );
        let int_cells = vec![
            parse_nwn_int_cell(b"Row0"),
            parse_nwn_int_cell(b"0x2A"),
            parse_nwn_int_cell(b""),
            parse_nwn_int_cell(b"Row1"),
            parse_nwn_int_cell(b""),
            parse_nwn_int_cell(b"-9"),
        ];
        let float_cells = vec![
            parse_nwn_float_cell(b"Row0"),
            parse_nwn_float_cell(b"1.5"),
            parse_nwn_float_cell(b""),
            parse_nwn_float_cell(b"Row1"),
            parse_nwn_float_cell(b""),
            parse_nwn_float_cell(b"2.25"),
        ];
        assert!(idx.attach_int_cells(int_cells));
        assert!(idx.attach_float_cells(float_cells));

        // Valid cells
        assert_eq!(idx.get_int_by_indices(0, 1), (true, 42));
        assert_eq!(idx.get_int_by_row_col_name(0, b"intval"), (true, 42));
        assert_eq!(idx.get_int_by_labels(b"0", b"INTVAL"), (true, 42));
        assert_eq!(idx.get_int_by_row_name_col(b"1", 2), (true, -9));

        // Blank cells -> (false, 0) for all GetINTEntry and first 3 GetFLOATEntry overloads
        assert_eq!(idx.get_int_by_indices(1, 1), (false, 0));
        assert_eq!(idx.get_float_by_indices(0, 2), (false, 0.0));
        assert_eq!(idx.get_float_by_row_col_name(0, b"fltval"), (false, 0.0));
        assert_eq!(idx.get_float_by_labels(b"0", b"FLTVAL"), (false, 0.0));

        // 4th GetFLOATEntry(row_label, col_idx) vanilla quirk: blank in-bounds yields (true, 0.0)
        assert_eq!(idx.get_float_by_row_name_col(b"0", 2), (true, 0.0));
        assert_eq!(idx.get_float_by_row_name_col(b"1", 2), (true, 2.25));

        // Out-of-bounds / missing label -> (false, default_value)
        assert_eq!(idx.get_int_by_indices(-1, 0), (false, -7));
        assert_eq!(idx.get_int_by_indices(2, 0), (false, -7));
        assert_eq!(idx.get_int_by_row_col_name(0, b"nope"), (false, -7));
        assert_eq!(idx.get_float_by_indices(99, 0), (false, -3.5));
        assert_eq!(idx.get_float_by_row_name_col(b"missing", 0), (false, -3.5));
        assert_eq!(idx.get_float_by_row_name_col(b"0", 99), (false, -3.5));
    }

    #[test]
    fn registry_lru_eviction_and_invalidation() {
        let mut reg = TwoDaRegistry::new();
        let make_idx = |tag: usize| {
            let cols = NameHashTable::with_expected(1).unwrap();
            let rows = NameHashTable::with_expected(1).unwrap();
            let fp = TwoDaFingerprint {
                array_data: tag,
                ..TwoDaFingerprint::default()
            };
            new_twoda_index(fp, 0, 0, cols, rows, 0, 0)
        };

        // Fill all REGISTRY_SLOTS entries.
        for i in 1..=REGISTRY_SLOTS {
            let ptr = i * 0x100;
            let res = reg.insert(ptr, make_idx(i));
            assert!(!res.evicted);
            assert!(!res.reused_existing);
        }
        assert_eq!(reg.live_count(), REGISTRY_SLOTS);

        // Touch slot 0 (`ptr = 0x100`) so `ptr = 0x200` becomes LRU victim.
        assert_eq!(reg.get_touch(0x100).unwrap().fingerprint.array_data, 1);

        // Insert one more -> must evict `0x200`.
        let extra_ptr = (REGISTRY_SLOTS + 1) * 0x100;
        let ev = reg.insert(extra_ptr, make_idx(REGISTRY_SLOTS + 1));
        assert!(ev.evicted);
        assert_eq!(ev.evicted_ptr, 0x200);
        assert!(reg.get_touch(0x200).is_none());
        assert!(reg.get_touch(0x100).is_some());
        assert!(reg.get_touch(extra_ptr).is_some());

        // Invalidate removes entry completely and allows fresh reuse.
        assert!(reg.invalidate(0x100));
        assert!(!reg.invalidate(0x100));
        assert!(reg.get_touch(0x100).is_none());
        assert_eq!(reg.live_count(), REGISTRY_SLOTS - 1);

        reg.clear();
        assert_eq!(reg.live_count(), 0);
        assert!(reg.get_touch(extra_ptr).is_none());
    }
}

#[cfg(test)]
mod edge_case_tests {
    use super::*;

    #[test]
    fn hex_float_parsing_matches_c99_strtod() {
        // Basic integers, fractions, signs, leading whitespace, and binary exponents.
        let exact_cases: &[(&[u8], f32)] = &[
            (b"0x0", 0.0),
            (b"0X0.0p+99999", 0.0),
            (b"0x10", 16.0),
            (b"0Xff", 255.0),
            (b"  \t+0x1.8p+1", 3.0),
            (b"-0x1p-2", -0.25),
            (b"0x.8", 0.5),
            (b"0x.08", 0.03125),
            (b"0x1.p4", 16.0),
            (b"0x1.8p+", 1.5), // incomplete exponent ignored
            (b"0x1.8p-", 1.5),
            (b"0x1.8px", 1.5),
            (b"0x1.4p+3xyz", 10.0),
            (b"0x000000000000000001.8p+1", 3.0),
            (b"0x0.0001p+16", 1.0),
            (b"0x1.fffffep+127", f32::MAX),
            (b"-0x1.fffffep+127", f32::MIN),
            (b"0x1p-149", f32::from_bits(1)), // smallest f32 subnormal
            (b"0x1p-150", 0.0),              // exact halfway to f32 min subnormal -> ties to 0
            (b"0x1.0001p-150", f32::from_bits(1)), // just above halfway -> rounds up to min subnormal
            (b"0x1p+128", f32::INFINITY),
            (b"-0x1p+128", f32::NEG_INFINITY),
            (b"0x1p+100000000000000", f32::INFINITY),
            (b"-0x1p+100000000000000", f32::NEG_INFINITY),
            (b"0x1p-100000000000000", 0.0),
            // No hex digits after 0x -> backtracks to decimal 0.
            (b"0x", 0.0),
            (b"0xZZ", 0.0),
            (b"0x.", 0.0),
            (b"0x.p1", 0.0),
        ];
        for &(input, expected) in exact_cases {
            let got = parse_nwn_float_strtod(input);
            assert_eq!(
                got.to_bits(),
                expected.to_bits(),
                "input={:?} got={} expected={}",
                input,
                got,
                expected
            );
        }

        // Negative zero preserved on signed zero hex floats and backtracked `-0xZZ`.
        for &neg_zero_in in &[
            &b"-0x0"[..],
            &b"-0x0.0p+99999"[..],
            &b"-0x0.0p-99999"[..],
            &b"-0xZZ"[..],
            &b"-0x."[..],
            &b"-0x1p-1000"[..],
        ] {
            let bits = parse_nwn_float_strtod_bits(neg_zero_in);
            assert_eq!(bits, (-0.0f32).to_bits(), "input={neg_zero_in:?}");
        }

        // Binary64 round-to-nearest-even directly via internal helper.
        assert_eq!(
            parse_hex_float_f64(b"1.00000000000008p0", false).to_bits(),
            1.0f64.to_bits()
        ); // exact tie, even LSB -> rounds down
        assert_eq!(
            parse_hex_float_f64(b"1.00000000000008001p0", false).to_bits(),
            1.0f64.to_bits() + 1
        ); // sticky bit breaks tie -> rounds up
        assert_eq!(
            parse_hex_float_f64(b"1.00000000000018p0", false).to_bits(),
            1.0f64.to_bits() + 2
        ); // exact tie, odd LSB -> rounds up to even
        assert_eq!(
            parse_hex_float_f64(b"1.fffffffffffff8p+1023", false),
            f64::INFINITY
        ); // carry-out overflow to +inf
        assert_eq!(
            parse_hex_float_f64(b"1p-1074", false).to_bits(),
            1u64
        ); // smallest f64 subnormal
        assert_eq!(
            parse_hex_float_f64(b"1p-1075", false).to_bits(),
            0u64
        ); // exact tie to even -> 0
        assert_eq!(
            parse_hex_float_f64(b"1.0000000000000001p-1075", false).to_bits(),
            1u64
        ); // sticky > halfway -> smallest f64 subnormal
        assert_eq!(
            parse_hex_float_f64(b"0.fffffffffffffc0p-1022", false).to_bits(),
            1u64 << 52
        ); // subnormal-to-normal carry-out -> smallest normal f64
        // Over 15 integer hex digits (tests `!seen_dot` exponent accumulation + sticky).
        assert_eq!(
            parse_hex_float_f64(b"10000000000000000", false),
            18_446_744_073_709_551_616.0_f64
        );
    }

    #[test]
    fn decimal_int_and_float_extreme_boundaries() {
        // Integer boundary checks: 0, 1, i32::MIN, i32::MAX, u32::MAX, overflows, NUL, whitespace.
        assert_eq!(parse_nwn_int(b"0"), Some(0));
        assert_eq!(parse_nwn_int(b"1"), Some(1));
        assert_eq!(parse_nwn_int(b"-1"), Some(-1));
        assert_eq!(parse_nwn_int(b"2147483647"), Some(i32::MAX));
        assert_eq!(parse_nwn_int(b"2147483648"), Some(i32::MAX));
        assert_eq!(parse_nwn_int(b"-2147483648"), Some(i32::MIN));
        assert_eq!(parse_nwn_int(b"-2147483649"), Some(i32::MIN));
        assert_eq!(parse_nwn_int(b"4294967295"), Some(i32::MAX));
        assert_eq!(parse_nwn_int(b"0x00000000"), Some(0));
        assert_eq!(parse_nwn_int(b"0x00000001"), Some(1));
        assert_eq!(parse_nwn_int(b"0x7fffffff"), Some(i32::MAX));
        assert_eq!(parse_nwn_int(b"0x80000000"), Some(i32::MIN));
        assert_eq!(parse_nwn_int(b"0xffffffff"), Some(-1));
        assert_eq!(parse_nwn_int(b"0x100000000"), Some(-1)); // saturates to u32::MAX as i32
        assert_eq!(parse_nwn_int(b"0x123456789ABCDEF"), Some(-1));
        assert_eq!(parse_nwn_int(b"\x0b\x0c  -42"), Some(-42));
        assert_eq!(parse_nwn_int(b"\0"), Some(0)); // non-empty slice starting with NUL -> 0

        // Decimal float 15-digit vs 16-digit parser boundary, signed NaN, signed Inf, -0.0.
        assert_eq!(
            parse_nwn_float_strtod_bits(b"123456789012345"),
            (123456789012345.0_f64 as f32).to_bits()
        );
        assert_eq!(
            parse_nwn_float_strtod_bits(b"1234567890123456"),
            (1234567890123456.0_f64 as f32).to_bits()
        );
        assert_eq!(
            parse_nwn_float_strtod_bits(b"-0"),
            (-0.0_f32).to_bits()
        );
        assert_eq!(
            parse_nwn_float_strtod_bits(b"+0.0"),
            (0.0_f32).to_bits()
        );
        assert!(parse_nwn_float_strtod(b"-NaN").is_nan());
        assert_eq!(parse_nwn_float_strtod_bits(b"-NaN") >> 31, 1);
        assert_eq!(parse_nwn_float_strtod(b"+INF"), f32::INFINITY);
        assert_eq!(parse_nwn_float_strtod(b"  -iNfInItY"), f32::NEG_INFINITY);
        assert_eq!(parse_nwn_float_strtod_bits(b"   "), 0.0_f32.to_bits());
        assert_eq!(parse_nwn_float_strtod_bits(b"+"), 0.0_f32.to_bits());
        assert_eq!(parse_nwn_float_strtod_bits(b"-"), 0.0_f32.to_bits());
        assert_eq!(parse_nwn_float_strtod(b"1.401298464e-45"), f32::from_bits(1));
    }

    #[test]
    fn checked_bounds_and_name_hash_table_edge_cases() {
        assert_eq!(checked_cell_count(usize::MAX, 1), None);
        assert_eq!(checked_cell_count(1, usize::MAX), None);
        assert_eq!(checked_cell_count(usize::MAX, usize::MAX), None);
        assert_eq!(cell_flat_index(usize::MAX, 0, 10, 10), None);
        assert_eq!(cell_flat_index(0, usize::MAX, 10, 10), None);
        assert_eq!(next_pow2_table_cap(usize::MAX), None);

        // Non-ASCII bytes (0x80..=0xFF) are NOT case-folded (only ASCII A..=Z).
        let mut tbl = NameHashTable::with_expected(16).unwrap();
        let high_a = [0xC0u8, b'A', 0xFF];
        let high_b = [0xE0u8, b'a', 0xFF];
        let high_a_lower = [0xC0u8, b'a', 0xFF];
        assert!(tbl.push_entry(&high_a));
        assert!(tbl.push_entry(&high_b));
        assert_eq!(tbl.lookup(&high_a_lower), Some(0));
        assert_eq!(tbl.lookup(&high_b), Some(1));

        // Embedded NULs are distinct in NameHashTable byte-exact comparison.
        assert!(tbl.push_entry(b"a\0x"));
        assert!(tbl.push_entry(b"a\0y"));
        assert_eq!(tbl.lookup(b"A\0X"), Some(2));
        assert_eq!(tbl.lookup(b"A\0Y"), Some(3));
        assert_eq!(tbl.lookup(b"a"), None);

        // Duplicate entry when table is already completely full still succeeds and preserves
        // first-match index without needing a new bucket.
        let mut full = new_name_hash_table(4);
        assert!(full.push_entry(b"k0"));
        assert!(full.push_entry(b"k1"));
        assert!(full.push_entry(b"k2"));
        assert!(full.push_entry(b"k3"));
        assert!(full.push_entry(b"K0"));
        assert_eq!(full.len(), 5);
        assert_eq!(full.lookup(b"k0"), Some(0));
        assert!(!full.push_entry(b"k4"));

        // Over-limit single label rejected cleanly without mutating table (skipped under Miri to avoid a 16 MiB allocation).
        #[cfg(not(miri))]
        {
            let mut small = NameHashTable::with_expected(2).unwrap();
            let oversized = vec![b'x'; MAX_NAME_BYTES + 1];
            assert!(!small.push_entry(&oversized));
            assert_eq!(small.len(), 0);
        }
    }

    #[test]
    fn slot_table_clock_and_gen_wraparound_and_hint_collisions() {
        let mut slots = TwoDaSlotTable::new();
        // Force clock and next_gen near u64::MAX to verify wrapping arithmetic preserves invariants.
        slots.clock = u64::MAX - 1;
        slots.next_gen = u64::MAX - 1;

        let r1 = slots.allocate_slot(0x1000);
        assert_eq!(r1.generation, u64::MAX);
        let r2 = slots.allocate_slot(0x2000);
        assert_eq!(r2.generation, 1); // wraps cleanly to 1 (never 0)
        // Clock normalization re-ranks occupied slot r1 -> 1 and assigns r2 -> 2 (never inverts LRU!).
        assert_eq!(slots.clock, 2);
        assert_eq!(slots.used[r1.slot], 1);
        assert_eq!(slots.used[r2.slot], 2);
        assert!(slots.used[r1.slot] < slots.used[r2.slot]);
        assert_eq!(slots.find(0x1000), Some(r1.slot));
        assert_eq!(slots.find(0x2000), Some(r2.slot));

        // Same pointer re-allocated reuses the same slot without bumping live count.
        let r1_again = slots.allocate_slot(0x1000);
        assert!(r1_again.reused_existing);
        assert_eq!(r1_again.slot, r1.slot);
        assert_eq!(slots.live, 2);

        // Two pointers mapping to the exact same direct-mapped hint bucket still resolve
        // unambiguously via linear fallback.
        let p1 = 0x1000usize;
        let h1 = ptr_fast_bucket(p1);
        let mut p2 = p1 + 0x10;
        while ptr_fast_bucket(p2) != h1 {
            p2 += 0x10;
        }
        let a = slots.allocate_slot(p1);
        let b = slots.allocate_slot(p2);
        assert_ne!(a.slot, b.slot);
        assert_eq!(slots.find(p1), Some(a.slot));
        assert_eq!(slots.find(p2), Some(b.slot));
        assert_eq!(slots.invalidate(p1), Some(a.slot));
        assert_eq!(slots.find(p1), None);
        assert_eq!(slots.find(p2), Some(b.slot));
    }

    #[test]
    fn twoda_index_attach_mismatch_and_boundary_indices() {
        let mut cols = NameHashTable::with_expected(2).unwrap();
        assert!(cols.push_entry(b"A"));
        assert!(cols.push_entry(b"B"));
        let mut rows = NameHashTable::with_expected(2).unwrap();
        assert!(rows.push_entry(b"0"));
        assert!(rows.push_entry(b"1"));
        let fp = TwoDaFingerprint {
            array_data: 0x1000,
            row_label: 0x2000,
            col_label: 0x3000,
            num_rows: 2,
            num_cols: 2,
            default_ptr: 0,
            default_len: 0,
        };
        let mut idx = new_twoda_index(fp, 2, 2, cols, rows, 11, (2.5f32).to_bits());

        // Mismatched cell counts rejected without setting `has_*_cache`.
        assert!(!idx.attach_int_cells(vec![TwoDaIntCell::default(); 3]));
        assert!(!idx.has_int_cache);
        assert!(!idx.attach_float_cells(vec![TwoDaFloatCell::default(); 5]));
        assert!(!idx.has_float_cache);

        // Attach exact 2x2 blank cell grids and verify boundary indices + blank/OOB semantics.
        assert!(idx.attach_int_cells(vec![TwoDaIntCell::default(); 4]));
        assert!(idx.has_int_cache);
        assert!(idx.attach_float_cells(vec![TwoDaFloatCell::default(); 4]));
        assert!(idx.has_float_cache);

        assert_eq!(idx.get_int_by_indices(0, 0), (false, 0));
        assert_eq!(idx.get_int_by_indices(2, 0), (false, 11));
        assert_eq!(idx.get_float_by_indices(0, 0), (false, 0.0));
        assert_eq!(idx.get_float_by_row_name_col(b"0", 0), (true, 0.0));
        assert_eq!(idx.get_float_by_row_name_col(b"0", 2), (false, 2.5));
        assert_eq!(idx.get_int_by_indices(i32::MIN, 0), (false, 11));
        assert_eq!(idx.get_int_by_indices(0, i32::MAX), (false, 11));
        assert_eq!(idx.get_float_by_indices(i32::MIN, 0), (false, 2.5));
        assert_eq!(idx.get_float_by_indices(0, i32::MAX), (false, 2.5));
    }

    #[test]
    fn randomized_name_hash_table_differential_with_forced_collisions() {
        let oracle_find = |labels: &[Vec<u8>], q: &[u8]| -> Option<usize> {
            labels.iter().position(|lbl| {
                lbl.len() == q.len()
                    && lbl
                        .iter()
                        .zip(q.iter())
                        .all(|(&a, &b)| a.to_ascii_lowercase() == b.to_ascii_lowercase())
            })
        };

        // 1. Forced home-bucket collisions on slot `cap - 1 = 15` (forcing wraparound 15 -> 0 -> 1...).
        let cap = 16usize;
        let mask = (cap - 1) as u32;
        let mut forced: Vec<Vec<u8>> = Vec::new();
        let mut nonce: u32 = 0;
        while forced.len() < 10 {
            let cand = alloc::format!("col_{nonce}").into_bytes();
            if ((fnv1a_lower_64_seeded(0, &cand) as u32) & mask) == mask {
                forced.push(cand);
            }
            nonce += 1;
        }
        // Interleave mixed-case duplicates to verify first-match determinism across wraparound chains.
        let mut labels_forced = forced.clone();
        labels_forced.push(forced[0].to_ascii_uppercase());
        labels_forced.push(forced[5].to_ascii_uppercase());
        labels_forced.push(forced[9].to_ascii_uppercase());

        let mut tbl_forced = new_name_hash_table(cap);
        for lbl in &labels_forced {
            assert!(tbl_forced.push_entry(lbl));
        }
        for lbl in &labels_forced {
            assert_eq!(tbl_forced.lookup(lbl), oracle_find(&labels_forced, lbl));
            let upper = lbl.to_ascii_uppercase();
            assert_eq!(tbl_forced.lookup(&upper), oracle_find(&labels_forced, &upper));
        }
        assert_eq!(tbl_forced.lookup(b"col_never_inserted"), None);

        // 2. Randomized differential test with mixed-case duplicates, embedded NULs, non-ASCII, empty strings.
        let mut state: u64 = 0xD1B5_4A32_D192_ED03;
        let mut next_u64 = || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };

        let sizes: &[usize] = if cfg!(miri) { &[4, 16, 32] } else { &[4, 16, 64, 120] };
        for &count in sizes {
            let mut labels: Vec<Vec<u8>> = Vec::with_capacity(count);
            labels.push(b"".to_vec());
            labels.push(b"Alpha".to_vec());
            labels.push(b"ALPHA".to_vec());
            labels.push(b"nul\0one".to_vec());
            labels.push(b"NUL\0TWO".to_vec());
            labels.push(vec![0xC0, b'A', 0xFF]);
            labels.push(vec![0xE0, b'a', 0xFF]);

            while labels.len() < count {
                if next_u64() % 4 == 0 && !labels.is_empty() {
                    let pick = (next_u64() as usize) % labels.len();
                    let mut dup = labels[pick].clone();
                    for b in &mut dup {
                        if b.is_ascii_alphabetic() && next_u64() % 2 == 0 {
                            *b ^= 0x20;
                        }
                    }
                    labels.push(dup);
                } else {
                    let len = (next_u64() % 12) as usize;
                    let mut s = Vec::with_capacity(len);
                    for _ in 0..len {
                        let r = (next_u64() % 40) as u8;
                        let b = if r == 0 {
                            0u8
                        } else if r < 14 {
                            b'a' + (r - 1)
                        } else if r < 27 {
                            b'A' + (r - 14)
                        } else if r < 35 {
                            b'0' + (r - 27)
                        } else {
                            0x80 + (r - 35) * 16
                        };
                        s.push(b);
                    }
                    labels.push(s);
                }
            }

            let mut tbl = NameHashTable::with_expected(labels.len()).unwrap();
            for lbl in &labels {
                assert!(tbl.push_entry(lbl));
            }
            assert_eq!(tbl.len(), labels.len());

            for lbl in &labels {
                assert_eq!(tbl.lookup(lbl), oracle_find(&labels, lbl));
                let mut flipped = lbl.clone();
                for b in &mut flipped {
                    if b.is_ascii_alphabetic() {
                        *b ^= 0x20;
                    }
                }
                assert_eq!(tbl.lookup(&flipped), oracle_find(&labels, &flipped));
            }
            for probe in 0..32u32 {
                let q = alloc::format!("__miss_{probe}__").into_bytes();
                assert_eq!(tbl.lookup(&q), oracle_find(&labels, &q));
            }
        }
    }

    /// Clean-room decimal `strtod` oracle (independent tokenizer + Rust's exact `f64::from_str`).
    fn oracle_decimal_strtod_f32_bits(bytes: &[u8]) -> u32 {
        let mut i = 0usize;
        while i < bytes.len() && matches!(bytes[i], b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c) {
            i += 1;
        }
        if i >= bytes.len() {
            return 0.0f32.to_bits();
        }
        let mut neg = false;
        if bytes[i] == b'-' {
            neg = true;
            i += 1;
        } else if bytes[i] == b'+' {
            i += 1;
        }
        let start = i;
        let mut digits = 0usize;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            digits += 1;
            i += 1;
        }
        if i < bytes.len() && bytes[i] == b'.' {
            i += 1;
            while i < bytes.len() && bytes[i].is_ascii_digit() {
                digits += 1;
                i += 1;
            }
        }
        if digits == 0 {
            return 0.0f32.to_bits();
        }
        let mut end = i;
        if i < bytes.len() && (bytes[i] == b'e' || bytes[i] == b'E') {
            let mut j = i + 1;
            if j < bytes.len() && (bytes[j] == b'+' || bytes[j] == b'-') {
                j += 1;
            }
            let exp_start = j;
            while j < bytes.len() && bytes[j].is_ascii_digit() {
                j += 1;
            }
            if j > exp_start {
                end = j;
            }
        }
        let s = core::str::from_utf8(&bytes[start..end]).unwrap();
        let v: f64 = s.parse().unwrap();
        let signed = if neg { -v } else { v };
        (signed as f32).to_bits()
    }

    #[test]
    fn randomized_decimal_float_fuzz_matches_cleanroom_strtod_oracle() {
        let mut state: u64 = 0xFEDC_BA98_7654_3211;
        let mut next_u64 = || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };

        let ws_opts: &[&[u8]] = &[b"", b" ", b"\t\n\r\x0b\x0c"];
        let sign_opts: &[&[u8]] = &[b"", b"+", b"-"];
        let exp_opts: &[&[u8]] = &[
            b"",
            b"e0",
            b"E+5",
            b"e-5",
            b"e+38",
            b"E-45",
            b"e+310",
            b"e-330",
        ];
        let tail_opts: &[&[u8]] = &[b"", b"xyz", b"\099", b"e+", b"e-", b"e", b".5", b"..1"];

        let cases = if cfg!(miri) { 120usize } else { 600usize };
        for case in 0..cases {
            let mut buf = Vec::new();
            buf.extend_from_slice(ws_opts[(next_u64() as usize) % ws_opts.len()]);
            buf.extend_from_slice(sign_opts[(next_u64() as usize) % sign_opts.len()]);

            // Vary total digits across 1..=25 (crossing the 15-digit fast-path boundary!).
            let total_digits = 1 + (case % 25);
            let dot_mode = next_u64() % 4;
            let (int_digits, frac_digits, has_dot) = match dot_mode {
                0 => (total_digits, 0, false),         // integer only
                1 => (0, total_digits, true),          // leading dot (.ddd)
                2 => (total_digits, 0, true),          // trailing dot (ddd.)
                _ => {
                    let split = 1 + ((next_u64() as usize) % total_digits);
                    (split, total_digits - split, true)
                }
            };
            // Avoid generating `0x`/`0X` hex float prefix when testing decimal floats.
            for idx in 0..int_digits {
                let d = if idx == 0 && next_u64() % 5 == 0 {
                    b'0'
                } else {
                    b'0' + ((next_u64() % 10) as u8)
                };
                buf.push(d);
            }
            if has_dot {
                buf.push(b'.');
            }
            for _ in 0..frac_digits {
                buf.push(b'0' + ((next_u64() % 10) as u8));
            }
            buf.extend_from_slice(exp_opts[(next_u64() as usize) % exp_opts.len()]);
            buf.extend_from_slice(tail_opts[(next_u64() as usize) % tail_opts.len()]);

            let got = parse_nwn_float_strtod_bits(&buf);
            let exp = oracle_decimal_strtod_f32_bits(&buf);
            assert_eq!(
                got, exp,
                "decimal float mismatch case={case} input={:?} got={:#010x} exp={:#010x}",
                buf, got, exp
            );
        }
    }

    #[test]
    fn randomized_registry_differential_against_vec_lru_and_clock_wraparound() {
        let mut reg = TwoDaRegistry::new();
        // Clean-room LRU oracle: index 0 = oldest (LRU), back = newest (MRU).
        let mut oracle: Vec<(usize, usize)> = Vec::new();

        let make_idx = |tag: usize| {
            let cols = NameHashTable::with_expected(1).unwrap();
            let rows = NameHashTable::with_expected(1).unwrap();
            let fp = TwoDaFingerprint {
                array_data: tag,
                ..TwoDaFingerprint::default()
            };
            new_twoda_index(fp, 0, 0, cols, rows, 0, 0)
        };

        // Pre-fill all REGISTRY_SLOTS entries so evictions exercise full-table LRU immediately.
        for i in 1..=REGISTRY_SLOTS {
            let ptr = i * 0x100;
            let res = reg.insert(ptr, make_idx(i));
            assert!(!res.evicted);
            assert!(!res.reused_existing);
            oracle.push((ptr, i));
        }
        assert_eq!(reg.live_count(), REGISTRY_SLOTS);

        let mut state: u64 = 0x2468_ACE1_1357_9BDF;
        let ops = if cfg!(miri) { 100usize } else { 300usize };
        for step in 0..ops {
            // Force clock near/at u64::MAX multiple times while all 256 slots are active!
            if step == 20 || step == 75 {
                reg.meta.clock = u64::MAX;
            } else if step == 45 {
                reg.meta.clock = u64::MAX - 2;
            }

            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;

            let ptr_id = 1 + ((state as usize) % (REGISTRY_SLOTS + 40));
            let ptr = ptr_id * 0x100;
            match ((state >> 32) as usize) % 10 {
                0..=4 => {
                    let tag = 10_000 + step;
                    let res = reg.insert(ptr, make_idx(tag));
                    if let Some(pos) = oracle.iter().position(|&(p, _)| p == ptr) {
                        assert!(res.reused_existing, "step={step}");
                        assert!(!res.evicted, "step={step}");
                        oracle.remove(pos);
                        oracle.push((ptr, tag));
                    } else if oracle.len() == REGISTRY_SLOTS {
                        let (ev_ptr, _) = oracle.remove(0);
                        assert!(res.evicted, "step={step}");
                        assert!(!res.reused_existing, "step={step}");
                        assert_eq!(res.evicted_ptr, ev_ptr, "wrong LRU victim at step={step}");
                        oracle.push((ptr, tag));
                    } else {
                        assert!(!res.evicted, "step={step}");
                        assert!(!res.reused_existing, "step={step}");
                        oracle.push((ptr, tag));
                    }
                }
                5..=8 => {
                    let got = reg.get_touch(ptr).map(|t| t.fingerprint.array_data);
                    let exp = if let Some(pos) = oracle.iter().position(|&(p, _)| p == ptr) {
                        let pair = oracle.remove(pos);
                        oracle.push(pair);
                        Some(pair.1)
                    } else {
                        None
                    };
                    assert_eq!(got, exp, "get_touch mismatch step={step}");
                }
                _ => {
                    let got = reg.invalidate(ptr);
                    let exp = if let Some(pos) = oracle.iter().position(|&(p, _)| p == ptr) {
                        oracle.remove(pos);
                        true
                    } else {
                        false
                    };
                    assert_eq!(got, exp, "invalidate mismatch step={step}");
                }
            }
            assert_eq!(reg.live_count(), oracle.len(), "live_count mismatch step={step}");
        }
    }

    #[test]
    fn adversarial_parser_inputs_null_ptr_unattached_and_blank_cell_sanitization() {
        // 1. Adversarial parser inputs (UTF-8 BOM, quotes, CRLF, malformed 0x forms).
        assert_eq!(parse_nwn_int(b"\xEF\xBB\xBF123"), Some(0));
        assert_eq!(parse_nwn_float(b"\xEF\xBB\xBF123"), Some(0.0));
        assert_eq!(parse_nwn_int(b"\"42\""), Some(0));
        assert_eq!(parse_nwn_float(b"\"42\""), Some(0.0));
        assert_eq!(parse_nwn_int(b"\r\n42\r\n"), Some(42));
        assert_eq!(parse_nwn_float(b"\r\n42.5\r\n"), Some(42.5));
        assert_eq!(parse_nwn_int(b"0x+1"), Some(0));
        assert_eq!(parse_nwn_float(b"0x+1"), Some(0.0));
        assert_eq!(parse_nwn_int(b"+0x10"), Some(0));
        assert_eq!(parse_nwn_float(b"+0x10"), Some(16.0));
        assert_eq!(parse_nwn_int(b"0x\0FF"), Some(0));
        assert_eq!(parse_nwn_float(b"0x\0FF"), Some(0.0));

        // 2. Runtime c2da_ptr == 0 guards on TwoDaSlotTable and TwoDaRegistry.
        let mut slots = TwoDaSlotTable::new();
        let zero_alloc = slots.allocate_slot(0);
        assert_eq!(zero_alloc.slot, REGISTRY_SLOTS);
        assert_eq!(zero_alloc.generation, 0);
        assert!(!zero_alloc.evicted);
        assert!(!zero_alloc.reused_existing);
        assert_eq!(slots.live, 0);
        assert_eq!(slots.try_allocate_slot(0), None);
        assert!(slots.occupied.iter().all(|&o| !o));

        let mut reg = TwoDaRegistry::new();
        let mk_empty_idx = || {
            let cols = NameHashTable::with_expected(2).unwrap();
            let rows = NameHashTable::with_expected(2).unwrap();
            new_twoda_index(TwoDaFingerprint::default(), 0, 0, cols, rows, 0, 0)
        };
        let zero_reg = reg.insert(0, mk_empty_idx());
        assert_eq!(zero_reg.slot, REGISTRY_SLOTS);
        assert_eq!(zero_reg.generation, 0);
        assert_eq!(reg.live_count(), 0);
        assert!(reg.try_insert(0, mk_empty_idx()).is_none());
        assert_eq!(reg.live_count(), 0);

        // 3. Unattached TwoDaIndex must NEVER OOB-panic on any get_* method!
        let mut cols = NameHashTable::with_expected(2).unwrap();
        assert!(cols.push_entry(b"A"));
        assert!(cols.push_entry(b"B"));
        let mut rows = NameHashTable::with_expected(2).unwrap();
        assert!(rows.push_entry(b"0"));
        assert!(rows.push_entry(b"1"));
        let mut unattached = new_twoda_index(
            TwoDaFingerprint::default(),
            2,
            2,
            cols,
            rows,
            -99,
            (-4.25f32).to_bits(),
        );
        // In-bounds queries on unattached index return (false, 0) without panicking.
        assert_eq!(unattached.get_int_by_indices(0, 0), (false, 0));
        assert_eq!(unattached.get_int_by_row_col_name(0, b"a"), (false, 0));
        assert_eq!(unattached.get_int_by_labels(b"0", b"B"), (false, 0));
        assert_eq!(unattached.get_int_by_row_name_col(b"1", 1), (false, 0));
        assert_eq!(unattached.get_float_bits_by_indices(0, 0), (false, 0));
        assert_eq!(unattached.get_float_bits_by_row_col_name(0, b"a"), (false, 0));
        assert_eq!(unattached.get_float_bits_by_labels(b"0", b"B"), (false, 0));
        assert_eq!(unattached.get_float_bits_by_row_name_col(b"1", 1), (false, 0));
        // OOB / missing label queries still return (false, default).
        assert_eq!(unattached.get_int_by_indices(-1, 0), (false, -99));
        assert_eq!(unattached.get_int_by_labels(b"missing", b"A"), (false, -99));
        assert_eq!(
            unattached.get_float_bits_by_row_name_col(b"0", 99),
            (false, (-4.25f32).to_bits())
        );

        // 4. Blank-cell non-zero-bits sanitization in attach_float_cells AND defense-in-depth in 4th overload.
        let dirty_cells = vec![
            TwoDaFloatCell {
                valid: false,
                bits: (1.0f32).to_bits(), // dirty stale non-zero bits on blank cell!
            },
            TwoDaFloatCell {
                valid: true,
                bits: (2.5f32).to_bits(),
            },
            TwoDaFloatCell {
                valid: false,
                bits: 0xDEAD_BEEFu32,
            },
            TwoDaFloatCell {
                valid: true,
                bits: (-0.5f32).to_bits(),
            },
        ];
        assert!(unattached.attach_float_cells(dirty_cells));
        assert_eq!(unattached.float_cells[0].bits, 0);
        assert_eq!(unattached.float_cells[2].bits, 0);
        assert_eq!(unattached.get_float_bits_by_row_name_col(b"0", 0), (true, 0));
        assert_eq!(unattached.get_float_bits_by_indices(0, 0), (false, 0));
        assert_eq!(
            unattached.get_float_bits_by_row_name_col(b"0", 1),
            (true, (2.5f32).to_bits())
        );
        // Defense-in-depth even if a caller manually mutates float_cells after attach:
        unattached.float_cells[0].bits = 0x7F80_0001;
        assert_eq!(unattached.get_float_bits_by_row_name_col(b"0", 0), (true, 0));
    }

    #[test]
    fn seeded_hash_keeps_case_insensitive_first_match_for_any_seed() {
        let labels: [&[u8]; 7] = [b"Alpha", b"", b"beta", b"ALPHA", b"Gamma", b"", b"BETA"];
        let seeds = [0u64, 1, 0x9E37_79B9_7F4A_7C15, u64::MAX];
        for &seed in &seeds {
            let mut tbl = NameHashTable::with_expected_seeded(labels.len(), seed).unwrap();
            assert_eq!(tbl.seed, seed);
            for lbl in labels {
                assert!(tbl.push_entry(lbl));
            }
            assert_eq!(tbl.lookup(b"alpha"), Some(0));
            assert_eq!(tbl.lookup(b""), Some(1));
            assert_eq!(tbl.lookup(b"BeTa"), Some(2));
            assert_eq!(tbl.lookup(b"gamma"), Some(4));
            assert_eq!(tbl.lookup(b"delta"), None);
            assert_eq!(
                fnv1a_lower_64_seeded(seed, b"FootstepType"),
                fnv1a_lower_64_seeded(seed, b"footsteptype")
            );
        }
        // The seed changes where a label lands.
        let differing = (0u32..64)
            .filter(|i| {
                let lbl = alloc::format!("row_{i}").into_bytes();
                (fnv1a_lower_64_seeded(1, &lbl) & 0xFFFF) != (fnv1a_lower_64_seeded(2, &lbl) & 0xFFFF)
            })
            .count();
        assert!(differing >= 60, "differing={differing}");
    }

    #[test]
    fn colliding_labels_exhaust_probe_budget_only_under_the_seed_they_target() {
        const COUNT: usize = 128;
        let known_seed = 0x0123_4567_89AB_CDEFu64;
        let mut flooded = NameHashTable::with_expected_seeded(COUNT, known_seed).unwrap();
        let mask = (flooded.buckets.len() - 1) as u32;

        // Labels chosen (knowing the seed) to share one home bucket.
        let mut labels: Vec<Vec<u8>> = Vec::new();
        let mut nonce: u32 = 0;
        while labels.len() < COUNT {
            let cand = alloc::format!("r{nonce}").into_bytes();
            if ((fnv1a_lower_64_seeded(known_seed, &cand) as u32) & mask) == 7 {
                labels.push(cand);
            }
            nonce += 1;
        }

        let mut tripped_at = None;
        for (i, lbl) in labels.iter().enumerate() {
            assert!(flooded.push_entry(lbl));
            if tripped_at.is_none() && flooded.probe_budget_exceeded(COUNT) {
                tripped_at = Some(i);
            }
        }
        // COUNT * (COUNT - 1) / 2 steps in total; the budget trips well before the end.
        assert_eq!(flooded.probe_steps, COUNT * (COUNT - 1) / 2);
        assert!(tripped_at.is_some_and(|i| i < COUNT - 1), "tripped_at={tripped_at:?}");
        // Lookups stay correct even in the flooded table.
        assert_eq!(flooded.lookup(&labels[COUNT - 1]), Some(COUNT - 1));

        // The same labels under a seed the attacker did not know spread out.
        let mut other = NameHashTable::with_expected_seeded(COUNT, known_seed ^ 0x5555_5555_5555_5555).unwrap();
        for lbl in &labels {
            assert!(other.push_entry(lbl));
        }
        assert!(!other.probe_budget_exceeded(COUNT));
        assert!(other.probe_steps < COUNT * NAME_PROBE_BUDGET_PER_ENTRY);
    }

    #[test]
    fn honest_labels_stay_far_inside_probe_budget() {
        let count = if cfg!(miri) { 300usize } else { 50_000usize };
        for &seed in &[0u64, 0xDEAD_BEEF_0BAD_F00D, u64::MAX] {
            let mut numeric = NameHashTable::with_expected_seeded(count, seed).unwrap();
            let mut named = NameHashTable::with_expected_seeded(count, seed).unwrap();
            for i in 0..count {
                assert!(numeric.push_entry(alloc::format!("{i}").as_bytes()));
                // Every other label repeats an earlier one, as duplicate-heavy tables do.
                assert!(named.push_entry(alloc::format!("Row_{}", i / 2).as_bytes()));
            }
            assert!(numeric.probe_steps < count * 4, "seed={seed:#x} steps={}", numeric.probe_steps);
            assert!(named.probe_steps < count * 4, "seed={seed:#x} steps={}", named.probe_steps);
            assert!(!numeric.probe_budget_exceeded(count));
            assert!(!named.probe_budget_exceeded(count));
        }
    }
}
