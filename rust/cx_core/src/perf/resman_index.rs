//! Verus-verified pure `#![no_std]` + `alloc` core for `CExoResMan` unified lookup,
//! override normalization, `CExoKeyTable` hashing, `CExoEncapsulatedFile` bounds validation,
//! and `NWCompressedBuffer` (`NSYC` / `XRES`) header parsing.
//!
//! All data structures and parsers are overflow-checked, loop-bounded, and zero-dependency.

extern crate alloc;

use alloc::vec::Vec;

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

/// Maximum number of significant bytes in an NWN `CResRef` name.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RESREF_MAX_LEN: usize = 16;

/// On-wire / in-memory byte width of an NWN `CResRef` struct (16 chars + NUL terminator).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RESREF_WIRE_LEN: usize = 17;

/// Maximum extension length accepted when building `<resref>.<ext>` override keys.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OVERRIDE_EXT_MAX_LEN: usize = 15;

/// Maximum length of a normalized `<resref>.<ext>` override lookup key (`16 + 1 + 15`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OVERRIDE_KEY_MAX_LEN: usize = RESREF_MAX_LEN + 1 + OVERRIDE_EXT_MAX_LEN;

/// Minimum power-of-two slot capacity for [`ResManFlatIndex`].
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MIN_INDEX_CAPACITY: usize = 16;

/// Maximum power-of-two slot capacity for [`ResManFlatIndex`] (4,194,304 slots).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_INDEX_CAPACITY: usize = 4_194_304;

/// Maximum single read length allowed by [`validate_encap_read`] (256 MiB).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_ENCAP_READ_BYTES: usize = 256usize * 1024 * 1024;

/// Maximum uncompressed payload size accepted by [`parse_nw_compressed_header`] (256 MiB).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_DECOMPRESSED_BYTES: u32 = 256u32 * 1024 * 1024;

/// Fixed `NWCompressedBuffer` common header width in bytes (`magic, version, algo, plain_len`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const NW_COMPRESSED_HEADER_LEN: usize = 16;

/// Fixed `ZlibCompressionProvider` subheader width in bytes (`version`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const NW_ZLIB_SUBHEADER_LEN: usize = 4;

/// Fixed `ZstdCompressionProvider` subheader width in bytes (`version, dict_id`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const NW_ZSTD_SUBHEADER_LEN: usize = 8;

/// Little-endian `'NSYC'` magic used by NWSync storage blobs.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const NSYC_MAGIC: u32 = 0x4359_534E;

/// Little-endian `'XRES'` magic used by compressed ERF/HAK/MOD entries.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const XRES_MAGIC: u32 = 0x5345_5258;

/// Current `NWCompressedBuffer` header version (`3`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const NW_COMPRESSED_VERSION: u32 = 3;

/// `NWCompressedBuffer` algorithm ID: uncompressed raw payload (`NullCompressionProvider`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const NW_ALGO_NONE: u32 = 0;

/// `NWCompressedBuffer` algorithm ID: zlib deflate payload.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const NW_ALGO_ZLIB: u32 = 1;

/// `NWCompressedBuffer` algorithm ID: Zstandard payload (`ZstdCompressionProvider`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const NW_ALGO_ZSTD: u32 = 2;

/// Expected `ZlibCompressionProvider` subheader version (`1`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const NW_ZLIB_SUB_VERSION: u32 = 1;

/// Expected `ZstdCompressionProvider` subheader version (`1`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const NW_ZSTD_SUB_VERSION: u32 = 1;

/// Expected SHA-1 lowercase/uppercase hex string length in bytes.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SHA1_HEX_LEN: usize = 40;

/// Packed, injective, ASCII-lowercased resource lookup key (`<= 16` NUL-padded bytes + `res_type`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub struct ResKey {
    pub name_lo: u64,
    pub name_hi: u64,
    pub res_type: u16,
}

/// Entry stored in [`ResManFlatIndex`] recording the winning table/entry pointers and priority rank.
///
/// Lower `priority_rank` corresponds to an earlier (higher-priority) table in `CExoResMan::m_pKeyTables`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct ResIndexEntry {
    pub table_ptr: usize,
    pub entry_ptr: usize,
    pub priority_rank: u32,
}

/// One slot in the open-addressed [`ResManFlatIndex`] table.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct FlatSlot {
    pub key: ResKey,
    pub entry: ResIndexEntry,
    pub occupied: bool,
}

/// Power-of-two open-addressed flat hash table mapping [`ResKey`] to the winning [`ResIndexEntry`].
#[derive(Clone, Debug)]
pub struct ResManFlatIndex {
    pub epoch: u64,
    pub slots: Vec<FlatSlot>,
    pub mask: usize,
    pub len: usize,
}

/// Exact outcome of inserting `(ResKey, ResIndexEntry)` into [`ResManFlatIndex`].
#[repr(u8)]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum InsertOutcome {
    /// Key was absent and inserted as a new entry (`len` increased by 1).
    Inserted = 0,
    /// Key was already present with a worse `priority_rank` and was replaced (`len` unchanged).
    Upgraded = 1,
    /// Key was already present with an equal or better `priority_rank` (no mutation).
    Shadowed = 2,
    /// Key was absent and the table is saturated at `MAX_INDEX_CAPACITY - 1` (no mutation).
    TableFull = 3,
}

/// Compression algorithm encoded in an `NWCompressedBuffer` header.
#[repr(u8)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub enum NwCompressedAlgo {
    #[default]
    None = 0,
    Zlib = 1,
    Zstd = 2,
}

/// Failure reason returned by [`parse_nw_compressed_header`].
#[repr(u8)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub enum NwCompressedErr {
    #[default]
    TruncatedHeader = 1,
    BadMagic = 2,
    UnsupportedVersion = 3,
    UnsupportedAlgo = 4,
    ZeroOrOversizedOutput = 5,
    TruncatedZstdSubheader = 6,
    UnsupportedZstdSubheader = 7,
    EmptyPayload = 8,
    RawLengthMismatch = 9,
    TruncatedZlibSubheader = 10,
    UnsupportedZlibSubheader = 11,
}

/// Validated metadata extracted from an `NWCompressedBuffer` header (`NSYC` or `XRES`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct NwCompressedHeader {
    pub magic: u32,
    pub version: u32,
    pub algo: NwCompressedAlgo,
    pub uncompressed_size: u32,
    pub payload_offset: usize,
    pub payload_len: usize,
}

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExResKey(ResKey);

    #[verifier::external_type_specification]
    pub struct ExResIndexEntry(ResIndexEntry);

    #[verifier::external_type_specification]
    pub struct ExFlatSlot(FlatSlot);

    #[verifier::external_type_specification]
    pub struct ExResManFlatIndex(ResManFlatIndex);

    #[verifier::external_type_specification]
    pub struct ExInsertOutcome(InsertOutcome);

    #[verifier::external_type_specification]
    pub struct ExNwCompressedAlgo(NwCompressedAlgo);

    #[verifier::external_type_specification]
    pub struct ExNwCompressedErr(NwCompressedErr);

    #[verifier::external_type_specification]
    pub struct ExNwCompressedHeader(NwCompressedHeader);

    pub open spec fn spec_fold_ascii_lower(b: u8) -> u8 {
        if b'A' <= b && b <= b'Z' {
            (b + 32) as u8
        } else {
            b
        }
    }

    pub open spec fn spec_has_nul_before(s: Seq<u8>, idx: int) -> bool {
        exists|m: int| 0 <= m < idx && m < s.len() && #[trigger] s[m] == 0u8
    }

    pub open spec fn spec_resref_byte(s: Seq<u8>, idx: int) -> u8 {
        if 0 <= idx && idx < RESREF_MAX_LEN as int && idx < s.len()
            && !spec_has_nul_before(s, idx) && s[idx] != 0u8
        {
            spec_fold_ascii_lower(s[idx])
        } else {
            0u8
        }
    }

    pub open spec fn spec_u64_byte(word: u64, idx: int) -> u8 {
        ((word >> ((idx as u64) * 8u64)) & 0xFFu64) as u8
    }

    pub open spec fn spec_key_lane(key: ResKey, idx: int) -> u8 {
        if 0 <= idx && idx < 8 {
            spec_u64_byte(key.name_lo, idx)
        } else if 8 <= idx && idx < 16 {
            spec_u64_byte(key.name_hi, idx - 8)
        } else {
            0u8
        }
    }

    pub open spec fn spec_mul64(a: u64, b: u64) -> u64 {
        (((a as int) * (b as int)) % ((u64::MAX as int) + 1)) as u64
    }

    pub open spec fn spec_mix64(x: u64) -> u64 {
        let a = spec_mul64(x ^ (x >> 30u64), 0xBF58_476D_1CE4_E5B9u64);
        let b = spec_mul64(a ^ (a >> 27u64), 0x94D0_49BB_1331_11EBu64);
        b ^ (b >> 31u64)
    }

    pub open spec fn spec_hash_res_key(key: ResKey) -> u64 {
        let h0 = key.name_lo
            ^ spec_mul64(key.name_hi, 0x9E37_79B9_7F4A_7C15u64)
            ^ spec_mul64(key.res_type as u64, 0x517C_C1B7_2722_0A95u64);
        spec_mix64(h0)
    }

    pub open spec fn spec_hash_index(key: ResKey, mask: usize) -> int {
        (spec_hash_res_key(key) & (mask as u64)) as int
    }

    pub open spec fn spec_cyc_idx(start: int, step: int, cap: int) -> int {
        if start + step < cap {
            start + step
        } else {
            start + step - cap
        }
    }

    pub open spec fn spec_probe_dist(home: int, pos: int, cap: int) -> int {
        if pos >= home {
            pos - home
        } else {
            pos + cap - home
        }
    }

    pub open spec fn spec_probe_slot(slots: Seq<FlatSlot>, start: int, step: int) -> FlatSlot {
        slots[spec_cyc_idx(start, step, slots.len() as int)]
    }

    pub open spec fn spec_slot_reachable(slots: Seq<FlatSlot>, mask: usize, pos: int) -> bool {
        let cap = slots.len() as int;
        let home = spec_hash_index(slots[pos].key, mask);
        let dist = spec_probe_dist(home, pos, cap);
        forall|d: int| 0 <= d < dist ==> (#[trigger] spec_probe_slot(slots, home, d)).occupied
    }

    pub open spec fn count_occupied(slots: Seq<FlatSlot>, hi: int) -> int
        decreases (if hi > 0 { hi } else { 0 }),
    {
        if hi <= 0 {
            0
        } else {
            count_occupied(slots, hi - 1) + if slots[hi - 1].occupied { 1int } else { 0int }
        }
    }

    pub open spec fn spec_contains_key(slots: Seq<FlatSlot>, key: ResKey) -> bool {
        exists|i: int| #![trigger slots[i]] 0 <= i < slots.len() && slots[i].occupied && slots[i].key == key
    }

    pub open spec fn spec_entry_at(slots: Seq<FlatSlot>, key: ResKey, entry: ResIndexEntry) -> bool {
        exists|i: int| #![trigger slots[i]]
            0 <= i < slots.len()
            && slots[i].occupied
            && slots[i].key == key
            && slots[i].entry == entry
    }

    pub open spec fn spec_is_pow2(cap: usize) -> bool {
        cap > 0usize
            && cap <= u32::MAX as usize
            && ((cap as u32) & sub(cap as u32, 1u32)) == 0u32
    }

    pub open spec fn spec_is_ascii_hex(b: u8) -> bool {
        (b'0' <= b && b <= b'9')
            || (b'a' <= b && b <= b'f')
            || (b'A' <= b && b <= b'F')
    }

    pub open spec fn spec_u32_le(b: Seq<u8>, off: int) -> u32 {
        (b[off] as u32)
            | ((b[off + 1] as u32) << 8u32)
            | ((b[off + 2] as u32) << 16u32)
            | ((b[off + 3] as u32) << 24u32)
    }

    pub open spec fn spec_cstr_len_prefix(s: Seq<u8>, lim: int) -> int
        decreases if lim > 0 { lim } else { 0 },
    {
        if lim <= 0 {
            0
        } else {
            let prev = spec_cstr_len_prefix(s, lim - 1);
            if prev == lim - 1 && s[lim - 1] != 0u8 {
                lim
            } else {
                prev
            }
        }
    }

    pub open spec fn spec_cstr_len(s: Seq<u8>, max_len: int) -> int {
        let lim = if s.len() < max_len { s.len() as int } else { max_len };
        spec_cstr_len_prefix(s, lim)
    }

    pub proof fn lemma_cstr_len_char(s: Seq<u8>, lim: int, n: int)
        requires
            0 <= n <= lim <= s.len(),
            forall|k: int| 0 <= k < n ==> s[k] != 0u8,
            n == lim || s[n] == 0u8,
        ensures
            spec_cstr_len_prefix(s, lim) == n,
        decreases lim,
    {
        if lim > n {
            lemma_cstr_len_char(s, lim - 1, n);
        } else if lim > 0 {
            lemma_cstr_len_char(s, lim - 1, lim - 1);
        }
    }

    pub open spec fn index_wf(t: &ResManFlatIndex) -> bool {
        let cap = t.slots@.len() as int;
        &&& MIN_INDEX_CAPACITY as int <= cap <= MAX_INDEX_CAPACITY as int
        &&& spec_is_pow2(t.slots@.len() as usize)
        &&& t.mask as int == cap - 1
        &&& (t.len as int) < cap
        &&& (t.len as int) == count_occupied(t.slots@, cap)
        &&& forall|i: int, j: int| #![trigger t.slots@[i], t.slots@[j]]
            0 <= i < cap && 0 <= j < cap && i != j && t.slots@[i].occupied && t.slots@[j].occupied
                ==> t.slots@[i].key != t.slots@[j].key
        &&& forall|p: int| #![trigger t.slots@[p]]
            0 <= p < cap && t.slots@[p].occupied ==> spec_slot_reachable(t.slots@, t.mask, p)
    }

    pub proof fn lemma_zero_lane(j: int)
        requires
            0 <= j < 8,
        ensures
            spec_u64_byte(0u64, j) == 0u8,
    {
        let ju: u64 = j as u64;
        assert(((0u64 >> (ju * 8u64)) & 0xFFu64) == 0u64) by (bit_vector)
            requires ju < 8u64;
    }

    pub proof fn lemma_or_byte_at_same(acc: u64, b: u8, k: int)
        requires
            0 <= k < 8,
            spec_u64_byte(acc, k) == 0u8,
        ensures
            spec_u64_byte(acc | ((b as u64) << ((k as u64) * 8u64)), k) == b,
    {
        let ku: u64 = k as u64;
        let v: u64 = (acc >> (ku * 8u64)) & 0xFFu64;
        assert(v < 256u64) by (bit_vector)
            requires v == ((acc >> (ku * 8u64)) & 0xFFu64);
        assert(v == 0u64);
        assert((((acc | ((b as u64) << (ku * 8u64))) >> (ku * 8u64)) & 0xFFu64) == (b as u64)) by (bit_vector)
            requires ku < 8u64, ((acc >> (ku * 8u64)) & 0xFFu64) == 0u64;
    }

    pub proof fn lemma_or_byte_at_other(acc: u64, b: u8, k: int, j: int)
        requires
            0 <= k < 8,
            0 <= j < 8,
            j != k,
        ensures
            spec_u64_byte(acc | ((b as u64) << ((k as u64) * 8u64)), j) == spec_u64_byte(acc, j),
    {
        let ku: u64 = k as u64;
        let ju: u64 = j as u64;
        assert((((acc | ((b as u64) << (ku * 8u64))) >> (ju * 8u64)) & 0xFFu64)
            == ((acc >> (ju * 8u64)) & 0xFFu64)) by (bit_vector)
            requires ku < 8u64, ju < 8u64, ju != ku;
    }

    pub proof fn lemma_pack_resref_injective(a: Seq<u8>, b: Seq<u8>, ta: u16, tb: u16, ka: ResKey, kb: ResKey)
        requires
            ka.res_type == ta,
            kb.res_type == tb,
            forall|j: int| 0 <= j < 16 ==> #[trigger] spec_key_lane(ka, j) == spec_resref_byte(a, j),
            forall|j: int| 0 <= j < 16 ==> #[trigger] spec_key_lane(kb, j) == spec_resref_byte(b, j),
            ka == kb,
        ensures
            ta == tb,
            forall|j: int| 0 <= j < 16 ==> spec_resref_byte(a, j) == spec_resref_byte(b, j),
    {
        assert forall|j: int| 0 <= j < 16 implies spec_resref_byte(a, j) == spec_resref_byte(b, j) by {
            assert(spec_key_lane(ka, j) == spec_key_lane(kb, j));
        }
    }

    pub proof fn lemma_count_occupied_bounds(slots: Seq<FlatSlot>, hi: int)
        requires
            0 <= hi <= slots.len(),
        ensures
            0 <= count_occupied(slots, hi) <= hi,
        decreases hi,
    {
        if hi > 0 {
            lemma_count_occupied_bounds(slots, hi - 1);
        }
    }

    pub proof fn lemma_count_occupied_all_empty(slots: Seq<FlatSlot>, hi: int)
        requires
            0 <= hi <= slots.len(),
            forall|k: int| 0 <= k < hi ==> !slots[k].occupied,
        ensures
            count_occupied(slots, hi) == 0,
        decreases hi,
    {
        if hi > 0 {
            lemma_count_occupied_all_empty(slots, hi - 1);
        }
    }

    pub proof fn lemma_count_occupied_update(slots: Seq<FlatSlot>, hi: int, pos: int, val: FlatSlot)
        requires
            0 <= pos < slots.len(),
            0 <= hi <= slots.len(),
        ensures
            pos < hi ==> count_occupied(slots.update(pos, val), hi)
                == count_occupied(slots, hi)
                    + (if val.occupied { 1int } else { 0int })
                    - (if slots[pos].occupied { 1int } else { 0int }),
            pos >= hi ==> count_occupied(slots.update(pos, val), hi) == count_occupied(slots, hi),
        decreases hi,
    {
        if hi > 0 {
            lemma_count_occupied_update(slots, hi - 1, pos, val);
        }
    }

    pub proof fn lemma_count_occupied_lt_implies_empty(slots: Seq<FlatSlot>, hi: int)
        requires
            0 <= hi <= slots.len(),
            count_occupied(slots, hi) < hi,
        ensures
            exists|e: int| #![trigger slots[e]] 0 <= e < hi && !slots[e].occupied,
        decreases hi,
    {
        if hi > 0 {
            if !slots[hi - 1].occupied {
                assert(0 <= hi - 1 < hi && !slots[hi - 1].occupied);
            } else {
                lemma_count_occupied_lt_implies_empty(slots, hi - 1);
            }
        }
    }

    pub proof fn lemma_cyc_surjective(start: int, cap: int, target: int)
        requires
            cap > 0,
            0 <= start < cap,
            0 <= target < cap,
        ensures
            0 <= spec_probe_dist(start, target, cap) < cap,
            spec_cyc_idx(start, spec_probe_dist(start, target, cap), cap) == target,
    {}

    pub proof fn lemma_hash_index_lt_cap(key: ResKey, mask: usize)
        requires
            mask < MAX_INDEX_CAPACITY,
        ensures
            0 <= spec_hash_index(key, mask) <= mask as int,
    {
        let h = spec_hash_res_key(key);
        let m = mask as u64;
        assert((h & m) <= m) by (bit_vector);
    }

    pub proof fn lemma_insert_empty_not_contains(
        old_slots: Seq<FlatSlot>,
        mask: usize,
        start: usize,
        steps: usize,
        idx: usize,
        key: ResKey,
    )
        requires
            MIN_INDEX_CAPACITY as int <= old_slots.len() <= MAX_INDEX_CAPACITY as int,
            mask as int == old_slots.len() - 1,
            forall|p: int| #![trigger old_slots[p]]
                0 <= p < old_slots.len() && old_slots[p].occupied
                ==> spec_slot_reachable(old_slots, mask, p),
            (start as int) < old_slots.len(),
            (start as int) == spec_hash_index(key, mask),
            (steps as int) < old_slots.len(),
            (idx as int) < old_slots.len(),
            (idx as int) == spec_cyc_idx(start as int, steps as int, old_slots.len() as int),
            !old_slots[idx as int].occupied,
            forall|d: int| 0 <= d < steps as int ==> (#[trigger] spec_probe_slot(old_slots, start as int, d)).occupied,
            forall|d: int| 0 <= d < steps as int ==> (#[trigger] spec_probe_slot(old_slots, start as int, d)).key != key,
        ensures
            !spec_contains_key(old_slots, key),
    {
        let cap = old_slots.len() as int;
        if spec_contains_key(old_slots, key) {
            let p = choose|p: int| 0 <= p < cap && old_slots[p].occupied && old_slots[p].key == key;
            assert(spec_slot_reachable(old_slots, mask, p));
            lemma_cyc_surjective(start as int, cap, p);
            let dist = spec_probe_dist(start as int, p, cap);
            if dist < steps as int {
                assert(spec_probe_slot(old_slots, start as int, dist).key != key);
                assert(false);
            } else if dist == steps as int {
                assert(p == idx as int);
                assert(false);
            } else {
                assert(spec_probe_slot(old_slots, start as int, steps as int).occupied);
                assert(old_slots[idx as int].occupied);
                assert(false);
            }
        }
    }

    pub proof fn lemma_insert_empty_reachable(
        old_slots: Seq<FlatSlot>,
        new_slots: Seq<FlatSlot>,
        mask: usize,
        start: usize,
        steps: usize,
        idx: usize,
        key: ResKey,
        entry: ResIndexEntry,
    )
        requires
            MIN_INDEX_CAPACITY as int <= old_slots.len() <= MAX_INDEX_CAPACITY as int,
            mask as int == old_slots.len() - 1,
            forall|p: int| #![trigger old_slots[p]]
                0 <= p < old_slots.len() && old_slots[p].occupied
                ==> spec_slot_reachable(old_slots, mask, p),
            (start as int) < old_slots.len(),
            (start as int) == spec_hash_index(key, mask),
            (steps as int) < old_slots.len(),
            (idx as int) < old_slots.len(),
            (idx as int) == spec_cyc_idx(start as int, steps as int, old_slots.len() as int),
            forall|d: int| 0 <= d < steps as int ==> (#[trigger] spec_probe_slot(old_slots, start as int, d)).occupied,
            new_slots == old_slots.update(idx as int, FlatSlot { key, entry, occupied: true }),
        ensures
            forall|p: int| #![trigger new_slots[p]]
                0 <= p < new_slots.len() && new_slots[p].occupied
                ==> spec_slot_reachable(new_slots, mask, p),
    {
        let cap = old_slots.len() as int;
        assert forall|p: int| #![trigger new_slots[p]]
            0 <= p < cap && new_slots[p].occupied
            implies spec_slot_reachable(new_slots, mask, p) by
        {
            if p == idx as int {
                let home = spec_hash_index(key, mask);
                assert(new_slots[p].key == key);
                assert(home == start as int);
                let dist = spec_probe_dist(home, p, cap);
                assert(dist == steps as int);
                assert forall|d: int| 0 <= d < dist implies (#[trigger] spec_probe_slot(new_slots, home, d)).occupied by {
                    let q = spec_cyc_idx(home, d, cap);
                    assert(spec_probe_slot(old_slots, start as int, d).occupied);
                    assert(old_slots[q].occupied);
                    if q != idx as int {
                        assert(new_slots[q] == old_slots[q]);
                    }
                }
            } else {
                assert(old_slots[p].occupied);
                assert(spec_slot_reachable(old_slots, mask, p));
                let home = spec_hash_index(new_slots[p].key, mask);
                let dist = spec_probe_dist(home, p, cap);
                assert forall|d: int| 0 <= d < dist implies (#[trigger] spec_probe_slot(new_slots, home, d)).occupied by {
                    let q = spec_cyc_idx(home, d, cap);
                    assert(spec_probe_slot(old_slots, home, d).occupied);
                    if q != idx as int {
                        assert(new_slots[q] == old_slots[q]);
                    }
                }
            }
        }
    }

    pub proof fn lemma_insert_empty_entries(
        old_slots: Seq<FlatSlot>,
        new_slots: Seq<FlatSlot>,
        old_len: usize,
        idx: usize,
        key: ResKey,
        entry: ResIndexEntry,
    )
        requires
            MIN_INDEX_CAPACITY as int <= old_slots.len() <= MAX_INDEX_CAPACITY as int,
            (old_len as int) + 1 < old_slots.len(),
            (old_len as int) == count_occupied(old_slots, old_slots.len() as int),
            forall|i: int, j: int| #![trigger old_slots[i], old_slots[j]]
                0 <= i < old_slots.len() && 0 <= j < old_slots.len() && i != j
                    && old_slots[i].occupied && old_slots[j].occupied
                ==> old_slots[i].key != old_slots[j].key,
            (idx as int) < old_slots.len(),
            !old_slots[idx as int].occupied,
            !spec_contains_key(old_slots, key),
            new_slots == old_slots.update(idx as int, FlatSlot { key, entry, occupied: true }),
        ensures
            count_occupied(new_slots, new_slots.len() as int) == (old_len as int) + 1,
            forall|i: int, j: int| #![trigger new_slots[i], new_slots[j]]
                0 <= i < new_slots.len() && 0 <= j < new_slots.len() && i != j
                    && new_slots[i].occupied && new_slots[j].occupied
                ==> new_slots[i].key != new_slots[j].key,
            spec_entry_at(new_slots, key, entry),
            forall|k: ResKey, e: ResIndexEntry|
                #![trigger spec_entry_at(new_slots, k, e)]
                #![trigger spec_entry_at(old_slots, k, e)]
                k != key ==> (spec_entry_at(new_slots, k, e) <==> spec_entry_at(old_slots, k, e)),
    {
        let cap = old_slots.len() as int;
        let new_slot = FlatSlot { key, entry, occupied: true };
        lemma_count_occupied_update(old_slots, cap, idx as int, new_slot);
        assert forall|i: int, j: int| #![trigger new_slots[i], new_slots[j]]
            0 <= i < cap && 0 <= j < cap && i != j && new_slots[i].occupied && new_slots[j].occupied
            implies new_slots[i].key != new_slots[j].key by
        {
            if i == idx as int {
                assert(old_slots[j].occupied);
                if old_slots[j].key == key {
                    assert(spec_contains_key(old_slots, key));
                }
            } else if j == idx as int {
                assert(old_slots[i].occupied);
                if old_slots[i].key == key {
                    assert(spec_contains_key(old_slots, key));
                }
            }
        }
        assert(0 <= (idx as int) && (idx as int) < new_slots.len() && new_slots[idx as int].occupied
            && new_slots[idx as int].key == key && new_slots[idx as int].entry == entry);
        assert forall|k: ResKey, e: ResIndexEntry| k != key
            implies (spec_entry_at(new_slots, k, e) <==> spec_entry_at(old_slots, k, e)) by
        {
            if spec_entry_at(new_slots, k, e) {
                let p = choose|p: int| 0 <= p < cap && new_slots[p].occupied
                    && new_slots[p].key == k && new_slots[p].entry == e;
                assert(p != idx as int);
                assert(old_slots[p] == new_slots[p]);
            }
            if spec_entry_at(old_slots, k, e) {
                let p = choose|p: int| 0 <= p < cap && old_slots[p].occupied
                    && old_slots[p].key == k && old_slots[p].entry == e;
                assert(p != idx as int);
                assert(new_slots[p] == old_slots[p]);
            }
        }
    }

    pub proof fn lemma_insert_replace_slot_ok(
        old_slots: Seq<FlatSlot>,
        new_slots: Seq<FlatSlot>,
        mask: usize,
        old_len: usize,
        idx: usize,
        key: ResKey,
        entry: ResIndexEntry,
    )
        requires
            MIN_INDEX_CAPACITY as int <= old_slots.len() <= MAX_INDEX_CAPACITY as int,
            mask as int == old_slots.len() - 1,
            (old_len as int) < old_slots.len(),
            (old_len as int) == count_occupied(old_slots, old_slots.len() as int),
            forall|i: int, j: int| #![trigger old_slots[i], old_slots[j]]
                0 <= i < old_slots.len() && 0 <= j < old_slots.len() && i != j
                    && old_slots[i].occupied && old_slots[j].occupied
                ==> old_slots[i].key != old_slots[j].key,
            forall|p: int| #![trigger old_slots[p]]
                0 <= p < old_slots.len() && old_slots[p].occupied
                ==> spec_slot_reachable(old_slots, mask, p),
            (idx as int) < old_slots.len(),
            old_slots[idx as int].occupied,
            old_slots[idx as int].key == key,
            new_slots == old_slots.update(idx as int, FlatSlot { key, entry, occupied: true }),
        ensures
            count_occupied(new_slots, new_slots.len() as int) == old_len as int,
            forall|i: int, j: int| #![trigger new_slots[i], new_slots[j]]
                0 <= i < new_slots.len() && 0 <= j < new_slots.len() && i != j
                    && new_slots[i].occupied && new_slots[j].occupied
                ==> new_slots[i].key != new_slots[j].key,
            forall|p: int| #![trigger new_slots[p]]
                0 <= p < new_slots.len() && new_slots[p].occupied
                ==> spec_slot_reachable(new_slots, mask, p),
            spec_entry_at(new_slots, key, entry),
            forall|old_e: ResIndexEntry| #[trigger] spec_entry_at(old_slots, key, old_e)
                ==> old_e == old_slots[idx as int].entry,
            forall|k: ResKey, e: ResIndexEntry|
                #![trigger spec_entry_at(new_slots, k, e)]
                #![trigger spec_entry_at(old_slots, k, e)]
                k != key ==> (spec_entry_at(new_slots, k, e) <==> spec_entry_at(old_slots, k, e)),
    {
        let cap = old_slots.len() as int;
        let new_slot = FlatSlot { key, entry, occupied: true };
        lemma_count_occupied_update(old_slots, cap, idx as int, new_slot);
        assert forall|p: int| #![trigger new_slots[p]]
            0 <= p < cap && new_slots[p].occupied
            implies spec_slot_reachable(new_slots, mask, p) by
        {
            lemma_hash_index_lt_cap(new_slots[p].key, mask);
            assert(old_slots[p].occupied);
            assert(new_slots[p].key == old_slots[p].key);
            assert(spec_slot_reachable(old_slots, mask, p));
            let home = spec_hash_index(new_slots[p].key, mask);
            let dist = spec_probe_dist(home, p, cap);
            assert forall|d: int| 0 <= d < dist implies (#[trigger] spec_probe_slot(new_slots, home, d)).occupied by {
                let q = spec_cyc_idx(home, d, cap);
                assert(spec_probe_slot(old_slots, home, d).occupied);
                if q != idx as int {
                    assert(new_slots[q] == old_slots[q]);
                }
            }
        }
        assert(0 <= (idx as int) && (idx as int) < new_slots.len() && new_slots[idx as int].occupied
            && new_slots[idx as int].key == key && new_slots[idx as int].entry == entry);
        assert forall|old_e: ResIndexEntry| spec_entry_at(old_slots, key, old_e)
            implies old_e == old_slots[idx as int].entry by
        {
            let p = choose|p: int| 0 <= p < cap && old_slots[p].occupied
                && old_slots[p].key == key && old_slots[p].entry == old_e;
            assert(p == idx as int);
        }
        assert forall|k: ResKey, e: ResIndexEntry| k != key
            implies (spec_entry_at(new_slots, k, e) <==> spec_entry_at(old_slots, k, e)) by
        {
            if spec_entry_at(new_slots, k, e) {
                let p = choose|p: int| 0 <= p < cap && new_slots[p].occupied
                    && new_slots[p].key == k && new_slots[p].entry == e;
                assert(p != idx as int);
                assert(old_slots[p] == new_slots[p]);
            }
            if spec_entry_at(old_slots, k, e) {
                let p = choose|p: int| 0 <= p < cap && old_slots[p].occupied
                    && old_slots[p].key == k && old_slots[p].entry == e;
                assert(p != idx as int);
                assert(new_slots[p] == old_slots[p]);
            }
        }
    }
}

/// ASCII uppercase-to-lowercase fold (`A..=Z` -> `a..=z`, all other bytes untouched).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == spec_fold_ascii_lower(b),
        !(b'A' <= r && r <= b'Z'),
        (b == 0u8) <==> (r == 0u8),
))]
pub fn fold_ascii_lower(b: u8) -> u8 {
    if b >= b'A' && b <= b'Z' {
        b + 32
    } else {
        b
    }
}

/// Structural equality helper for [`ResKey`].
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (a == b),
))]
pub fn res_key_eq(a: ResKey, b: ResKey) -> bool {
    a.name_lo == b.name_lo && a.name_hi == b.name_hi && a.res_type == b.res_type
}

/// Pack up to 16 bytes of a `CResRef` (stopping at the first NUL byte) plus `res_type` into a
/// canonical, ASCII-lowercased, zero-padded [`ResKey`].
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(key =>
    ensures
        key.res_type == res_type,
        forall|j: int| 0 <= j < 16 ==> #[trigger] spec_key_lane(key, j) == spec_resref_byte(bytes@, j),
))]
pub fn pack_resref(bytes: &[u8], res_type: u16) -> ResKey {
    let n = bytes.len();
    let limit: usize = if n < RESREF_MAX_LEN { n } else { RESREF_MAX_LEN };
    let mut lo: u64 = 0;
    let mut hi: u64 = 0;
    let mut i: usize = 0;
    let mut hit_nul: bool = false;

    #[cfg(verus_keep_ghost)]
    proof! {
        assert forall|j: int| 0 <= j < 8 implies #[trigger] spec_u64_byte(lo, j) == 0u8 by {
            lemma_zero_lane(j);
        }
        assert forall|k: int| 0 <= k < 8 implies #[trigger] spec_u64_byte(hi, k) == 0u8 by {
            lemma_zero_lane(k);
        }
    }

    while i < limit && !hit_nul {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= limit,
                limit <= RESREF_MAX_LEN,
                limit <= bytes@.len(),
                limit == (if bytes@.len() < RESREF_MAX_LEN as int { bytes@.len() as int } else { RESREF_MAX_LEN as int }),
                !spec_has_nul_before(bytes@, i as int),
                hit_nul ==> (i < limit && bytes@[i as int] == 0u8),
                forall|j: int| 0 <= j < 8 ==>
                    #[trigger] spec_u64_byte(lo, j)
                        == (if j < i as int { spec_resref_byte(bytes@, j) } else { 0u8 }),
                forall|k: int| 0 <= k < 8 ==>
                    #[trigger] spec_u64_byte(hi, k)
                        == (if k + 8 < i as int { spec_resref_byte(bytes@, k + 8) } else { 0u8 }),
            ]);
            verus_builtin::decreases((limit - i) + (if hit_nul { 0usize } else { 1usize }));
        });
        let raw = bytes[i];
        if raw == 0 {
            hit_nul = true;
        } else {
            let b = fold_ascii_lower(raw);
            if i < 8 {
                let prev_lo = lo;
                let shift: u64 = (i as u64) * 8u64;
                lo = prev_lo | ((b as u64) << shift);
                #[cfg(verus_keep_ghost)]
                proof! {
                    assert(spec_u64_byte(prev_lo, i as int) == 0u8);
                    lemma_or_byte_at_same(prev_lo, b, i as int);
                    assert forall|j: int| 0 <= j < 8 implies
                        #[trigger] spec_u64_byte(lo, j)
                            == (if j < (i + 1) as int { spec_resref_byte(bytes@, j) } else { 0u8 }) by
                    {
                        if j == i as int {
                            assert(spec_resref_byte(bytes@, j) == b);
                        } else {
                            lemma_or_byte_at_other(prev_lo, b, i as int, j);
                        }
                    }
                }
            } else {
                let prev_hi = hi;
                let k: usize = i - 8;
                let shift: u64 = (k as u64) * 8u64;
                hi = prev_hi | ((b as u64) << shift);
                #[cfg(verus_keep_ghost)]
                proof! {
                    assert(spec_u64_byte(prev_hi, k as int) == 0u8);
                    lemma_or_byte_at_same(prev_hi, b, k as int);
                    assert forall|j: int| 0 <= j < 8 implies
                        #[trigger] spec_u64_byte(hi, j)
                            == (if j + 8 < (i + 1) as int { spec_resref_byte(bytes@, j + 8) } else { 0u8 }) by
                    {
                        if j == k as int {
                            assert(spec_resref_byte(bytes@, j + 8) == b);
                        } else {
                            lemma_or_byte_at_other(prev_hi, b, k as int, j);
                        }
                    }
                }
            }
            i = i + 1;
        }
    }

    let key = ResKey {
        name_lo: lo,
        name_hi: hi,
        res_type,
    };

    #[cfg(verus_keep_ghost)]
    proof! {
        assert forall|j: int| 0 <= j < 16 implies #[trigger] spec_key_lane(key, j) == spec_resref_byte(bytes@, j) by {
            if j < i as int {
                // Already equals spec_resref_byte(bytes@, j) by loop invariant.
            } else if hit_nul {
                if j == i as int {
                    assert(bytes@[j] == 0u8);
                } else {
                    assert(0 <= i as int && (i as int) < j && (i as int) < bytes@.len() && bytes@[i as int] == 0u8);
                    assert(spec_has_nul_before(bytes@, j));
                }
                assert(spec_resref_byte(bytes@, j) == 0u8);
            } else {
                assert(i == limit);
                assert(j >= bytes@.len());
                assert(spec_resref_byte(bytes@, j) == 0u8);
            }
        }
    }

    key
}

/// Returns `true` iff every non-NUL byte in the first `min(bytes.len(), 16)` bytes is pure ASCII (`< 0x80`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        ok == (forall|k: int| #![trigger bytes@[k]]
            0 <= k < 16 && k < bytes@.len() && !spec_has_nul_before(bytes@, k) && bytes@[k] != 0u8
                ==> bytes@[k] < 0x80u8),
))]
pub fn resref_is_pure_ascii(bytes: &[u8]) -> bool {
    let n = bytes.len();
    let limit = if n < RESREF_MAX_LEN { n } else { RESREF_MAX_LEN };
    let mut i: usize = 0;
    while i < limit {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= limit,
                limit <= RESREF_MAX_LEN,
                limit <= bytes@.len(),
                limit == (if bytes@.len() < RESREF_MAX_LEN as int { bytes@.len() as int } else { RESREF_MAX_LEN as int }),
                !spec_has_nul_before(bytes@, i as int),
                forall|k: int| 0 <= k < i as int ==> bytes@[k] < 0x80u8,
            ]);
            verus_builtin::decreases(limit - i);
        });
        let b = bytes[i];
        if b == 0 {
            #[cfg(verus_keep_ghost)]
            proof! {
                assert forall|k: int|
                    0 <= k < 16 && k < bytes@.len() && !spec_has_nul_before(bytes@, k) && bytes@[k] != 0u8
                        implies bytes@[k] < 0x80u8 by
                {
                    if k > i as int {
                        assert(0 <= i as int && (i as int) < k && (i as int) < bytes@.len() && bytes@[i as int] == 0u8);
                        assert(spec_has_nul_before(bytes@, k));
                    }
                }
            }
            return true;
        }
        if b >= 0x80 {
            return false;
        }
        i = i + 1;
    }
    true
}

/// Copy a NUL-terminated `CResRef` (up to 16 chars) into a 17-byte destination buffer,
/// zero-padding all trailing bytes so `dst[16] == 0`. Returns the copied character length (`0..=16`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(len =>
    requires
        old(dst)@.len() >= RESREF_WIRE_LEN,
    ensures
        final(dst)@.len() == old(dst)@.len(),
        len <= RESREF_MAX_LEN,
        len == RESREF_MAX_LEN || len == src@.len() || (len < src@.len() && src@[len as int] == 0u8),
        final(dst)@[RESREF_MAX_LEN as int] == 0u8,
        forall|k: int| 0 <= k < len as int ==> (
            k < src@.len() && final(dst)@[k] == #[trigger] src@[k] && final(dst)@[k] != 0u8
        ),
        forall|k: int| len as int <= k < RESREF_WIRE_LEN as int ==> final(dst)@[k] == 0u8,
        forall|k: int| RESREF_WIRE_LEN as int <= k < final(dst)@.len() ==> final(dst)@[k] == old(dst)@[k],
))]
pub fn copy_resref_wire(src: &[u8], dst: &mut [u8]) -> usize {
    let n = src.len();
    let limit = if n < RESREF_MAX_LEN { n } else { RESREF_MAX_LEN };
    let mut len: usize = 0;
    let mut hit_nul: bool = false;

    while len < limit && !hit_nul {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                len <= limit,
                limit <= RESREF_MAX_LEN,
                limit <= src@.len(),
                limit == (if src@.len() < RESREF_MAX_LEN as int { src@.len() as int } else { RESREF_MAX_LEN as int }),
                hit_nul ==> (len < limit && src@[len as int] == 0u8),
                dst@.len() == old(dst)@.len(),
                dst@.len() >= RESREF_WIRE_LEN,
                forall|k: int| 0 <= k < len as int ==> (
                    k < src@.len() && dst@[k] == #[trigger] src@[k] && dst@[k] != 0u8
                ),
                forall|k: int| RESREF_WIRE_LEN as int <= k < dst@.len() ==> dst@[k] == old(dst)@[k],
            ]);
            verus_builtin::decreases((limit - len) + (if hit_nul { 0usize } else { 1usize }));
        });
        let b = src[len];
        if b == 0 {
            hit_nul = true;
        } else {
            dst[len] = b;
            len = len + 1;
        }
    }

    let mut pad: usize = len;
    while pad < RESREF_WIRE_LEN {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                len <= pad,
                pad <= RESREF_WIRE_LEN,
                len <= RESREF_MAX_LEN,
                len <= src@.len(),
                len == RESREF_MAX_LEN || len == src@.len() || (len < src@.len() && src@[len as int] == 0u8),
                dst@.len() == old(dst)@.len(),
                dst@.len() >= RESREF_WIRE_LEN,
                forall|k: int| 0 <= k < len as int ==> (
                    k < src@.len() && dst@[k] == #[trigger] src@[k] && dst@[k] != 0u8
                ),
                forall|k: int| len as int <= k < pad as int ==> dst@[k] == 0u8,
                forall|k: int| RESREF_WIRE_LEN as int <= k < dst@.len() ==> dst@[k] == old(dst)@[k],
            ]);
            verus_builtin::decreases(RESREF_WIRE_LEN - pad);
        });
        dst[pad] = 0;
        pad = pad + 1;
    }

    len
}

/// Write ASCII-lowercased `src` (stopping at first NUL or byte 16) into `out` with a trailing NUL byte.
/// Returns the non-NUL string length (`0..=16`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(len =>
    requires
        old(out)@.len() >= RESREF_WIRE_LEN,
    ensures
        final(out)@.len() == old(out)@.len(),
        len <= RESREF_MAX_LEN,
        len == RESREF_MAX_LEN || len == src@.len() || (len < src@.len() && src@[len as int] == 0u8),
        final(out)@[len as int] == 0u8,
        forall|k: int| 0 <= k < len as int ==> (
            final(out)@[k] == spec_resref_byte(src@, k)
            && final(out)@[k] != 0u8
            && !(b'A' <= final(out)@[k] && final(out)@[k] <= b'Z')
        ),
        forall|k: int| RESREF_WIRE_LEN as int <= k < final(out)@.len() ==> final(out)@[k] == old(out)@[k],
))]
pub fn format_resref_lower(src: &[u8], out: &mut [u8]) -> usize {
    let n = src.len();
    let limit = if n < RESREF_MAX_LEN { n } else { RESREF_MAX_LEN };
    let mut len: usize = 0;
    let mut hit_nul: bool = false;

    while len < limit && !hit_nul {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                len <= limit,
                limit <= RESREF_MAX_LEN,
                limit <= src@.len(),
                limit == (if src@.len() < RESREF_MAX_LEN as int { src@.len() as int } else { RESREF_MAX_LEN as int }),
                hit_nul ==> (len < limit && src@[len as int] == 0u8),
                out@.len() == old(out)@.len(),
                out@.len() >= RESREF_WIRE_LEN,
                !spec_has_nul_before(src@, len as int),
                forall|k: int| 0 <= k < len as int ==> (
                    out@[k] == spec_resref_byte(src@, k)
                    && out@[k] != 0u8
                    && !(b'A' <= out@[k] && out@[k] <= b'Z')
                ),
                forall|k: int| RESREF_WIRE_LEN as int <= k < out@.len() ==> out@[k] == old(out)@[k],
            ]);
            verus_builtin::decreases((limit - len) + (if hit_nul { 0usize } else { 1usize }));
        });
        let b = src[len];
        if b == 0 {
            hit_nul = true;
        } else {
            out[len] = fold_ascii_lower(b);
            len = len + 1;
        }
    }
    out[len] = 0;
    len
}

/// Normalize an override lookup key `"<resref>.<ext>"` in ASCII lowercase into `out` without allocation.
///
/// Stops `resref` at first NUL or byte 16 and `ext` at first NUL or byte 15.
/// Returns `None` (leaving `out` completely unchanged) if either component is empty or `out` is too small.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    ensures
        final(out)@.len() == old(out)@.len(),
        ({
            let r_n = spec_cstr_len(resref@, RESREF_MAX_LEN as int);
            let e_n = spec_cstr_len(ext@, OVERRIDE_EXT_MAX_LEN as int);
            match res {
                Some(total) =>
                    r_n >= 1
                    && e_n >= 1
                    && total as int == r_n + 1 + e_n
                    && total >= 3
                    && total <= OVERRIDE_KEY_MAX_LEN
                    && total <= final(out)@.len()
                    && (forall|k: int| 0 <= k < r_n ==>
                        final(out)@[k] == spec_fold_ascii_lower(resref@[k]))
                    && final(out)@[r_n] == b'.'
                    && (forall|k: int| 0 <= k < e_n ==>
                        final(out)@[r_n + 1 + k] == spec_fold_ascii_lower(ext@[k]))
                    && (forall|k: int| 0 <= k < total as int ==> (
                        final(out)@[k] != 0u8
                        && !(b'A' <= final(out)@[k] && final(out)@[k] <= b'Z')
                    ))
                    && (forall|k: int| total as int <= k < final(out)@.len() ==>
                        final(out)@[k] == old(out)@[k]),
                None =>
                    final(out)@ == old(out)@
                    && (r_n == 0 || e_n == 0 || r_n + 1 + e_n > old(out)@.len()),
            }
        }),
))]
pub fn normalize_override_key(resref: &[u8], ext: &[u8], out: &mut [u8]) -> Option<usize> {
    let r_lim = if resref.len() < RESREF_MAX_LEN {
        resref.len()
    } else {
        RESREF_MAX_LEN
    };
    let mut r_len: usize = 0;
    let mut r_nul = false;
    while r_len < r_lim && !r_nul {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                r_len <= r_lim,
                r_lim <= RESREF_MAX_LEN,
                r_lim <= resref@.len(),
                r_lim == (if resref@.len() < RESREF_MAX_LEN as int { resref@.len() as int } else { RESREF_MAX_LEN as int }),
                r_nul ==> (r_len < r_lim && resref@[r_len as int] == 0u8),
                forall|k: int| 0 <= k < r_len as int ==> resref@[k] != 0u8,
            ]);
            verus_builtin::decreases((r_lim - r_len) + (if r_nul { 0usize } else { 1usize }));
        });
        if resref[r_len] == 0 {
            r_nul = true;
        } else {
            r_len = r_len + 1;
        }
    }

    let e_lim = if ext.len() < OVERRIDE_EXT_MAX_LEN {
        ext.len()
    } else {
        OVERRIDE_EXT_MAX_LEN
    };
    let mut e_len: usize = 0;
    let mut e_nul = false;
    while e_len < e_lim && !e_nul {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                e_len <= e_lim,
                e_lim <= OVERRIDE_EXT_MAX_LEN,
                e_lim <= ext@.len(),
                e_lim == (if ext@.len() < OVERRIDE_EXT_MAX_LEN as int { ext@.len() as int } else { OVERRIDE_EXT_MAX_LEN as int }),
                e_nul ==> (e_len < e_lim && ext@[e_len as int] == 0u8),
                forall|k: int| 0 <= k < e_len as int ==> ext@[k] != 0u8,
            ]);
            verus_builtin::decreases((e_lim - e_len) + (if e_nul { 0usize } else { 1usize }));
        });
        if ext[e_len] == 0 {
            e_nul = true;
        } else {
            e_len = e_len + 1;
        }
    }

    #[cfg(verus_keep_ghost)]
    proof! {
        lemma_cstr_len_char(resref@, r_lim as int, r_len as int);
        lemma_cstr_len_char(ext@, e_lim as int, e_len as int);
    }

    if r_len == 0 || e_len == 0 {
        return None;
    }
    let total = r_len + 1 + e_len;
    if total > out.len() {
        return None;
    }

    let mut i: usize = 0;
    while i < r_len {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= r_len,
                r_len >= 1,
                r_len <= RESREF_MAX_LEN,
                r_len <= resref@.len(),
                r_len as int == spec_cstr_len(resref@, RESREF_MAX_LEN as int),
                e_len >= 1,
                e_len <= OVERRIDE_EXT_MAX_LEN,
                e_len <= ext@.len(),
                e_len as int == spec_cstr_len(ext@, OVERRIDE_EXT_MAX_LEN as int),
                total == r_len + 1 + e_len,
                total <= out@.len(),
                out@.len() == old(out)@.len(),
                forall|k: int| 0 <= k < r_len as int ==> resref@[k] != 0u8,
                forall|k: int| 0 <= k < e_len as int ==> ext@[k] != 0u8,
                forall|k: int| 0 <= k < i as int ==> (
                    out@[k] == spec_fold_ascii_lower(resref@[k])
                    && out@[k] != 0u8
                    && !(b'A' <= out@[k] && out@[k] <= b'Z')
                ),
                forall|k: int| total as int <= k < out@.len() ==> out@[k] == old(out)@[k],
            ]);
            verus_builtin::decreases(r_len - i);
        });
        out[i] = fold_ascii_lower(resref[i]);
        i = i + 1;
    }

    out[r_len] = b'.';

    let mut j: usize = 0;
    while j < e_len {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                j <= e_len,
                r_len >= 1,
                r_len <= RESREF_MAX_LEN,
                r_len <= resref@.len(),
                r_len as int == spec_cstr_len(resref@, RESREF_MAX_LEN as int),
                e_len >= 1,
                e_len <= OVERRIDE_EXT_MAX_LEN,
                e_len <= ext@.len(),
                e_len as int == spec_cstr_len(ext@, OVERRIDE_EXT_MAX_LEN as int),
                total == r_len + 1 + e_len,
                total <= out@.len(),
                out@.len() == old(out)@.len(),
                forall|k: int| 0 <= k < e_len as int ==> ext@[k] != 0u8,
                forall|k: int| 0 <= k < r_len as int ==> out@[k] == spec_fold_ascii_lower(resref@[k]),
                out@[r_len as int] == b'.',
                forall|k: int| 0 <= k < j as int ==> out@[r_len as int + 1 + k] == spec_fold_ascii_lower(ext@[k]),
                forall|k: int| 0 <= k < (r_len + 1 + j) as int ==> (
                    out@[k] != 0u8 && !(b'A' <= out@[k] && out@[k] <= b'Z')
                ),
                forall|k: int| total as int <= k < out@.len() ==> out@[k] == old(out)@[k],
            ]);
            verus_builtin::decreases(e_len - j);
        });
        out[r_len + 1 + j] = fold_ascii_lower(ext[j]);
        j = j + 1;
    }

    Some(total)
}

/// Validate a 40-byte ASCII hexadecimal SHA-1 string (used to validate manifest table names).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        ok <==> (
            bytes@.len() == SHA1_HEX_LEN
            && forall|k: int| 0 <= k < SHA1_HEX_LEN as int ==> spec_is_ascii_hex(bytes@[k])
        ),
))]
pub fn is_valid_sha1_hex(bytes: &[u8]) -> bool {
    if bytes.len() != SHA1_HEX_LEN {
        return false;
    }
    let mut i: usize = 0;
    while i < SHA1_HEX_LEN {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= SHA1_HEX_LEN,
                bytes@.len() == SHA1_HEX_LEN,
                forall|k: int| 0 <= k < i as int ==> spec_is_ascii_hex(bytes@[k]),
            ]);
            verus_builtin::decreases(SHA1_HEX_LEN - i);
        });
        let b = bytes[i];
        let is_hex = (b >= b'0' && b <= b'9')
            || (b >= b'a' && b <= b'f')
            || (b >= b'A' && b <= b'F');
        if !is_hex {
            #[cfg(verus_keep_ghost)]
            proof! {
                assert(0 <= i as int && (i as int) < SHA1_HEX_LEN as int && !spec_is_ascii_hex(bytes@[i as int]));
            }
            return false;
        }
        i = i + 1;
    }
    true
}

/// Single-byte IEEE 802.3 reflected CRC-32 polynomial step (`0xEDB88320`) matching `CExoKeyTable`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        true,
))]
pub fn crc32_byte_poly(idx: u8) -> u32 {
    let mut c: u32 = idx as u32;
    let mut bit: u32 = 0;
    while bit < 8 {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([bit <= 8]);
            verus_builtin::decreases(8 - bit);
        });
        if (c & 1u32) != 0 {
            c = (c >> 1u32) ^ 0xEDB8_8320u32;
        } else {
            c = c >> 1u32;
        }
        bit = bit + 1;
    }
    c
}

/// Compute `CExoKeyTable::Hash(resref, res_type)` for ASCII `CResRef` bytes without locale overhead.
///
/// Returns `None` when `capacity == 0`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    ensures
        match res {
            Some(h) => capacity > 0 && h < capacity,
            None => capacity == 0,
        },
))]
pub fn keytable_crc32_hash(bytes: &[u8], res_type: u16, capacity: u32) -> Option<u32> {
    if capacity == 0 {
        return None;
    }
    let n = bytes.len();
    let limit = if n < RESREF_MAX_LEN { n } else { RESREF_MAX_LEN };
    let mut crc: u32 = 0;
    let mut i: usize = 0;
    let mut hit_nul: bool = false;

    while i < limit && !hit_nul {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= limit,
                limit <= RESREF_MAX_LEN,
                limit <= bytes@.len(),
            ]);
            verus_builtin::decreases((limit - i) + (if hit_nul { 0usize } else { 1usize }));
        });
        let raw = bytes[i];
        if raw == 0 {
            hit_nul = true;
        } else {
            let lower = fold_ascii_lower(raw) as u32;
            let sum: u32 = (res_type as u32) + lower;
            let idx: u8 = ((sum ^ crc) & 0xFFu32) as u8;
            crc = (crc >> 8u32) ^ crc32_byte_poly(idx);
            i = i + 1;
        }
    }

    Some(crc % capacity)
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

/// 64-bit SplitMix avalanche hash for [`ResKey`].
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == spec_hash_res_key(key),
))]
pub fn hash_res_key_u64(key: ResKey) -> u64 {
    let h0 = key.name_lo
        ^ mul64_wrap(key.name_hi, 0x9E37_79B9_7F4A_7C15u64)
        ^ mul64_wrap(key.res_type as u64, 0x517C_C1B7_2722_0A95u64);
    let a = mul64_wrap(h0 ^ (h0 >> 30u64), 0xBF58_476D_1CE4_E5B9u64);
    let b = mul64_wrap(a ^ (a >> 27u64), 0x94D0_49BB_1331_11EBu64);
    b ^ (b >> 31u64)
}

/// Mask [`ResKey`] hash into `0..=mask`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        mask < MAX_INDEX_CAPACITY,
    ensures
        r <= mask,
        r as int == spec_hash_index(key, mask),
))]
pub fn hash_res_key(key: ResKey, mask: usize) -> usize {
    let h = hash_res_key_u64(key);
    let m: u64 = mask as u64;
    let idx64: u64 = h & m;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((h & m) <= m) by (bit_vector);
    }
    idx64 as usize
}

/// Round `min_capacity` up to a power-of-two slot count clamped to `[MIN_INDEX_CAPACITY, MAX_INDEX_CAPACITY]`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(cap =>
    ensures
        MIN_INDEX_CAPACITY <= cap <= MAX_INDEX_CAPACITY,
        spec_is_pow2(cap),
        min_capacity <= MAX_INDEX_CAPACITY ==> cap >= min_capacity,
))]
pub fn next_pow2_capacity(min_capacity: usize) -> usize {
    let target: u32 = if min_capacity > MAX_INDEX_CAPACITY {
        MAX_INDEX_CAPACITY as u32
    } else {
        min_capacity as u32
    };
    let mut cap: u32 = MIN_INDEX_CAPACITY as u32;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((cap & sub(cap, 1u32)) == 0u32) by (bit_vector)
            requires cap == 16u32;
    }
    while cap < target && cap < MAX_INDEX_CAPACITY as u32 {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                (MIN_INDEX_CAPACITY as u32) <= cap && cap <= (MAX_INDEX_CAPACITY as u32),
                target <= MAX_INDEX_CAPACITY as u32,
                (cap & sub(cap, 1u32)) == 0u32,
            ]);
            verus_builtin::decreases((MAX_INDEX_CAPACITY as u32) - cap);
        });
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(cap <= 2_097_152u32) by (bit_vector)
                requires
                    cap >= 16u32,
                    cap < 4_194_304u32,
                    (cap & sub(cap, 1u32)) == 0u32;
        }
        let next: u32 = cap << 1u32;
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(next > cap && next <= 4_194_304u32 && (next & sub(next, 1u32)) == 0u32)
                by (bit_vector)
                requires
                    cap >= 16u32,
                    cap <= 2_097_152u32,
                    (cap & sub(cap, 1u32)) == 0u32,
                    next == (cap << 1u32);
        }
        cap = next;
    }
    cap as usize
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(s =>
    ensures
        !s.occupied,
))]
fn empty_flat_slot() -> FlatSlot {
    FlatSlot {
        key: ResKey {
            name_lo: 0,
            name_hi: 0,
            res_type: 0,
        },
        entry: ResIndexEntry {
            table_ptr: 0,
            entry_ptr: 0,
            priority_rank: 0,
        },
        occupied: false,
    }
}

/// Construct an empty [`ResManFlatIndex`] with power-of-two capacity at least `min_capacity`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(idx =>
    ensures
        index_wf(&idx),
        idx.len == 0,
        idx.epoch == epoch,
        min_capacity <= MAX_INDEX_CAPACITY ==> idx.slots@.len() >= min_capacity,
))]
pub fn new_flat_index(min_capacity: usize, epoch: u64) -> ResManFlatIndex {
    let cap = next_pow2_capacity(min_capacity);
    let mut slots: Vec<FlatSlot> = Vec::with_capacity(cap);
    let mut i: usize = 0;
    while i < cap {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= cap,
                MIN_INDEX_CAPACITY <= cap <= MAX_INDEX_CAPACITY,
                spec_is_pow2(cap),
                slots@.len() == i,
                forall|k: int| 0 <= k < i as int ==> !slots@[k].occupied,
            ]);
            verus_builtin::decreases(cap - i);
        });
        slots.push(empty_flat_slot());
        i = i + 1;
    }

    #[cfg(verus_keep_ghost)]
    proof! {
        lemma_count_occupied_all_empty(slots@, cap as int);
    }

    ResManFlatIndex {
        epoch,
        slots,
        mask: cap - 1,
        len: 0,
    }
}

impl ResManFlatIndex {
    /// Construct a new empty index with power-of-two capacity at least `min_capacity`.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn with_capacity_and_epoch(min_capacity: usize, epoch: u64) -> Self {
        new_flat_index(min_capacity, epoch)
    }

    /// Current cached generation epoch.
    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        ensures
            r == self.epoch,
    ))]
    pub fn epoch(&self) -> u64 {
        self.epoch
    }

    /// Number of distinct [`ResKey`] entries stored.
    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        ensures
            r == self.len,
    ))]
    pub fn len(&self) -> usize {
        self.len
    }

    /// Returns `true` when zero entries are stored.
    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        ensures
            r == (self.len == 0),
    ))]
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Total slot capacity of the open-addressed table.
    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        ensures
            r == self.slots@.len(),
    ))]
    pub fn capacity(&self) -> usize {
        self.slots.len()
    }

    /// Clear all slots in-place and advance the stored epoch without reallocating.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            index_wf(old(self)),
        ensures
            index_wf(final(self)),
            final(self).len == 0,
            final(self).epoch == new_epoch,
            final(self).slots@.len() == old(self).slots@.len(),
            forall|k: ResKey| !spec_contains_key(final(self).slots@, k),
    ))]
    pub fn clear_with_epoch(&mut self, new_epoch: u64) {
        let cap = self.slots.len();
        let mut i: usize = 0;
        while i < cap {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    i <= cap,
                    cap == self.slots@.len(),
                    MIN_INDEX_CAPACITY <= cap <= MAX_INDEX_CAPACITY,
                    spec_is_pow2(cap),
                    self.mask == cap - 1,
                    forall|k: int| 0 <= k < i as int ==> !self.slots@[k].occupied,
                ]);
                verus_builtin::decreases(cap - i);
            });
            self.slots[i] = empty_flat_slot();
            i = i + 1;
        }
        self.len = 0;
        self.epoch = new_epoch;

        #[cfg(verus_keep_ghost)]
        proof! {
            lemma_count_occupied_all_empty(self.slots@, cap as int);
        }
    }

    /// Look up `key` in O(1) expected time, returning the winning [`ResIndexEntry`] if present.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
        requires
            index_wf(self),
        ensures
            match res {
                Some(e) => spec_entry_at(self.slots@, key, e),
                None => !spec_contains_key(self.slots@, key),
            },
    ))]
    pub fn lookup(&self, key: ResKey) -> Option<ResIndexEntry> {
        let cap = self.slots.len();
        let start = hash_res_key(key, self.mask);
        let mut idx = start;
        let mut steps: usize = 0;

        while steps < cap {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    index_wf(self),
                    cap == self.slots@.len(),
                    steps <= cap,
                    start < cap,
                    start as int == spec_hash_index(key, self.mask),
                    idx < cap,
                    idx as int == spec_cyc_idx(start as int, steps as int, cap as int),
                    forall|d: int| 0 <= d < steps as int ==> (#[trigger] spec_probe_slot(self.slots@, start as int, d)).occupied,
                    forall|d: int| 0 <= d < steps as int ==> (#[trigger] spec_probe_slot(self.slots@, start as int, d)).key != key,
                ]);
                verus_builtin::decreases(cap - steps);
            });

            let slot = self.slots[idx];
            if !slot.occupied {
                #[cfg(verus_keep_ghost)]
                proof! {
                    assert(!spec_contains_key(self.slots@, key)) by {
                        if spec_contains_key(self.slots@, key) {
                            let p = choose|p: int| 0 <= p < cap as int && self.slots@[p].occupied && self.slots@[p].key == key;
                            assert(spec_slot_reachable(self.slots@, self.mask, p));
                            lemma_cyc_surjective(start as int, cap as int, p);
                            let dist = spec_probe_dist(start as int, p, cap as int);
                            if dist < steps as int {
                                assert(spec_probe_slot(self.slots@, start as int, dist).key != key);
                                assert(false);
                            } else if dist == steps as int {
                                assert(p == idx as int);
                                assert(false);
                            } else {
                                assert(spec_probe_slot(self.slots@, start as int, steps as int).occupied);
                                assert(self.slots@[idx as int].occupied);
                                assert(false);
                            }
                        }
                    }
                }
                return None;
            }
            if res_key_eq(slot.key, key) {
                #[cfg(verus_keep_ghost)]
                proof! {
                    assert(0 <= idx as int && (idx as int) < self.slots@.len());
                    assert(self.slots@[idx as int].occupied && self.slots@[idx as int].key == key && self.slots@[idx as int].entry == slot.entry);
                }
                return Some(slot.entry);
            }
            let next = idx + 1;
            idx = if next == cap { 0 } else { next };
            steps = steps + 1;
        }

        #[cfg(verus_keep_ghost)]
        proof! {
            assert(!spec_contains_key(self.slots@, key)) by {
                if spec_contains_key(self.slots@, key) {
                    let p = choose|p: int| 0 <= p < cap as int && self.slots@[p].occupied && self.slots@[p].key == key;
                    lemma_cyc_surjective(start as int, cap as int, p);
                    let dist = spec_probe_dist(start as int, p, cap as int);
                    assert(spec_probe_slot(self.slots@, start as int, dist).key != key);
                    assert(false);
                }
            }
        }
        None
    }

    /// Insert `entry` for `key` without resizing.
    ///
    /// Preserves NWN priority shadowing: an existing entry with `old.priority_rank <= entry.priority_rank`
    /// is never overwritten; a strictly lower `priority_rank` replaces the existing entry.
    /// Returns `true` if the table was updated (new insertion or priority upgrade).
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(updated =>
        requires
            index_wf(old(self)),
            (old(self).len as int) + 1 < old(self).slots@.len(),
        ensures
            index_wf(final(self)),
            final(self).epoch == old(self).epoch,
            final(self).slots@.len() == old(self).slots@.len(),
            final(self).mask == old(self).mask,
            old(self).len <= final(self).len <= old(self).len + 1,
            forall|old_e: ResIndexEntry| #[trigger] spec_entry_at(old(self).slots@, key, old_e) ==> (
                if entry.priority_rank < old_e.priority_rank {
                    spec_entry_at(final(self).slots@, key, entry)
                    && updated
                    && final(self).len == old(self).len
                } else {
                    spec_entry_at(final(self).slots@, key, old_e)
                    && !updated
                    && final(self).len == old(self).len
                }
            ),
            !spec_contains_key(old(self).slots@, key) ==> (
                spec_entry_at(final(self).slots@, key, entry)
                && updated
                && final(self).len == old(self).len + 1
            ),
            forall|k: ResKey, e: ResIndexEntry|
                #![trigger spec_entry_at(final(self).slots@, k, e)]
                #![trigger spec_entry_at(old(self).slots@, k, e)]
                k != key ==> (spec_entry_at(final(self).slots@, k, e) <==> spec_entry_at(old(self).slots@, k, e)),
    ))]
    pub fn insert_no_grow(&mut self, key: ResKey, entry: ResIndexEntry) -> bool {
        let cap = self.slots.len();
        let start = hash_res_key(key, self.mask);
        let mut idx = start;
        let mut steps: usize = 0;

        while steps < cap {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    index_wf(self),
                    self.slots@ == old(self).slots@,
                    self.len == old(self).len,
                    self.mask == old(self).mask,
                    self.epoch == old(self).epoch,
                    cap == self.slots@.len(),
                    (self.len as int) + 1 < cap as int,
                    steps <= cap,
                    start < cap,
                    start as int == spec_hash_index(key, self.mask),
                    idx < cap,
                    idx as int == spec_cyc_idx(start as int, steps as int, cap as int),
                    forall|d: int| 0 <= d < steps as int ==> (#[trigger] spec_probe_slot(self.slots@, start as int, d)).occupied,
                    forall|d: int| 0 <= d < steps as int ==> (#[trigger] spec_probe_slot(self.slots@, start as int, d)).key != key,
                ]);
                verus_builtin::decreases(cap - steps);
            });

            let slot = self.slots[idx];
            if !slot.occupied {
                let new_slot = FlatSlot {
                    key,
                    entry,
                    occupied: true,
                };
                self.slots[idx] = new_slot;
                self.len = self.len + 1;

                #[cfg(verus_keep_ghost)]
                proof! {
                    lemma_insert_empty_not_contains(
                        old(self).slots@,
                        self.mask,
                        start,
                        steps,
                        idx,
                        key,
                    );
                    lemma_insert_empty_reachable(
                        old(self).slots@,
                        self.slots@,
                        self.mask,
                        start,
                        steps,
                        idx,
                        key,
                        entry,
                    );
                    lemma_insert_empty_entries(
                        old(self).slots@,
                        self.slots@,
                        old(self).len,
                        idx,
                        key,
                        entry,
                    );
                }
                return true;
            }

            if res_key_eq(slot.key, key) {
                if entry.priority_rank < slot.entry.priority_rank {
                    let new_slot = FlatSlot {
                        key,
                        entry,
                        occupied: true,
                    };
                    self.slots[idx] = new_slot;

                    #[cfg(verus_keep_ghost)]
                    proof! {
                        lemma_insert_replace_slot_ok(
                            old(self).slots@,
                            self.slots@,
                            self.mask,
                            old(self).len,
                            idx,
                            key,
                            entry,
                        );
                    }
                    return true;
                } else {
                    #[cfg(verus_keep_ghost)]
                    proof! {
                        assert forall|old_e: ResIndexEntry| spec_entry_at(old(self).slots@, key, old_e)
                            implies old_e == slot.entry by
                        {
                            let p = choose|p: int| 0 <= p < cap as int && old(self).slots@[p].occupied
                                && old(self).slots@[p].key == key && old(self).slots@[p].entry == old_e;
                            assert(p == idx as int);
                        }
                    }
                    return false;
                }
            }

            let next = idx + 1;
            idx = if next == cap { 0 } else { next };
            steps = steps + 1;
        }

        #[cfg(verus_keep_ghost)]
        proof! {
            lemma_count_occupied_lt_implies_empty(self.slots@, cap as int);
            let e = choose|e: int| 0 <= e < cap as int && !self.slots@[e].occupied;
            lemma_cyc_surjective(start as int, cap as int, e);
            let d = spec_probe_dist(start as int, e, cap as int);
            assert(spec_probe_slot(self.slots@, start as int, d).occupied);
            assert(self.slots@[e].occupied);
            assert(false);
        }
        false
    }

    /// Double the backing table capacity and rehash all live entries while preserving every mapping.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            index_wf(old(self)),
            old(self).slots@.len() * 2 <= MAX_INDEX_CAPACITY,
        ensures
            index_wf(final(self)),
            final(self).epoch == old(self).epoch,
            final(self).slots@.len() == old(self).slots@.len() * 2,
            final(self).len == old(self).len,
            (final(self).len as int) + 1 < final(self).slots@.len(),
            forall|k: ResKey, e: ResIndexEntry|
                #![trigger spec_entry_at(final(self).slots@, k, e)]
                #![trigger spec_entry_at(old(self).slots@, k, e)]
                spec_entry_at(final(self).slots@, k, e) <==> spec_entry_at(old(self).slots@, k, e),
    ))]
    pub fn grow(&mut self) {
        let old_cap = self.slots.len();
        let old_cap_u32: u32 = old_cap as u32;
        let new_cap_u32: u32 = old_cap_u32 + old_cap_u32;
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(new_cap_u32 == add(old_cap_u32, old_cap_u32));
            assert((new_cap_u32 & sub(new_cap_u32, 1u32)) == 0u32) by (bit_vector)
                requires
                    old_cap_u32 >= 16u32,
                    old_cap_u32 <= 2_097_152u32,
                    (old_cap_u32 & sub(old_cap_u32, 1u32)) == 0u32,
                    new_cap_u32 == add(old_cap_u32, old_cap_u32);
        }
        let new_cap = new_cap_u32 as usize;
        let mut exact_slots: Vec<FlatSlot> = Vec::with_capacity(new_cap);
        let mut z: usize = 0;
        while z < new_cap {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    z <= new_cap,
                    MIN_INDEX_CAPACITY <= new_cap <= MAX_INDEX_CAPACITY,
                    spec_is_pow2(new_cap),
                    exact_slots@.len() == z,
                    forall|k: int| 0 <= k < z as int ==> !exact_slots@[k].occupied,
                ]);
                verus_builtin::decreases(new_cap - z);
            });
            exact_slots.push(empty_flat_slot());
            z = z + 1;
        }
        #[cfg(verus_keep_ghost)]
        proof! {
            lemma_count_occupied_all_empty(exact_slots@, new_cap as int);
        }
        let mut next = ResManFlatIndex {
            epoch: self.epoch,
            slots: exact_slots,
            mask: new_cap - 1,
            len: 0,
        };

        let mut i: usize = 0;
        while i < old_cap {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    index_wf(self),
                    index_wf(&next),
                    old_cap == self.slots@.len(),
                    new_cap == old_cap * 2,
                    next.slots@.len() == new_cap,
                    next.epoch == self.epoch,
                    i <= old_cap,
                    next.len as int == count_occupied(self.slots@, i as int),
                    forall|k: ResKey, e: ResIndexEntry|
                        #![trigger spec_entry_at(next.slots@, k, e)]
                        spec_entry_at(next.slots@, k, e) <==> (
                            exists|j: int| #![trigger self.slots@[j]]
                                0 <= j < i as int
                                && self.slots@[j].occupied
                                && self.slots@[j].key == k
                                && self.slots@[j].entry == e
                        ),
                ]);
                verus_builtin::decreases(old_cap - i);
            });

            #[cfg(verus_keep_ghost)]
            proof! {
                lemma_count_occupied_bounds(self.slots@, i as int);
            }

            let slot = self.slots[i];
            if slot.occupied {
                #[cfg(verus_keep_ghost)]
                proof! {
                    assert(!spec_contains_key(next.slots@, slot.key)) by {
                        if spec_contains_key(next.slots@, slot.key) {
                            let p = choose|p: int| 0 <= p < next.slots@.len() && next.slots@[p].occupied
                                && next.slots@[p].key == slot.key;
                            let e = next.slots@[p].entry;
                            assert(spec_entry_at(next.slots@, slot.key, e));
                            let j = choose|j: int| 0 <= j < i as int && self.slots@[j].occupied
                                && self.slots@[j].key == slot.key && self.slots@[j].entry == e;
                            assert(j != i as int);
                            assert(self.slots@[j].key != self.slots@[i as int].key);
                            assert(false);
                        }
                    }
                    assert((next.len as int) + 1 < next.slots@.len());
                }
                let _ = next.insert_no_grow(slot.key, slot.entry);
                #[cfg(verus_keep_ghost)]
                proof! {
                    assert forall|k: ResKey, e: ResIndexEntry|
                        spec_entry_at(next.slots@, k, e) <==> (
                            exists|j: int| #![trigger self.slots@[j]]
                                0 <= j < (i + 1) as int
                                && self.slots@[j].occupied
                                && self.slots@[j].key == k
                                && self.slots@[j].entry == e
                        ) by
                    {
                        if k == slot.key {
                            if spec_entry_at(next.slots@, k, e) {
                                let p = choose|p: int| 0 <= p < next.slots@.len() && next.slots@[p].occupied
                                    && next.slots@[p].key == k && next.slots@[p].entry == e;
                                let p2 = choose|p2: int| 0 <= p2 < next.slots@.len() && next.slots@[p2].occupied
                                    && next.slots@[p2].key == k && next.slots@[p2].entry == slot.entry;
                                assert(p == p2);
                                assert(e == slot.entry);
                                assert(0 <= (i as int) && (i as int) < (i + 1) as int && self.slots@[i as int].occupied
                                    && self.slots@[i as int].key == k && self.slots@[i as int].entry == e);
                            }
                            if exists|j: int| 0 <= j < (i + 1) as int && self.slots@[j].occupied
                                && self.slots@[j].key == k && self.slots@[j].entry == e
                            {
                                let j = choose|j: int| 0 <= j < (i + 1) as int && self.slots@[j].occupied
                                    && self.slots@[j].key == k && self.slots@[j].entry == e;
                                assert(j == i as int);
                                assert(e == slot.entry);
                                assert(spec_entry_at(next.slots@, k, e));
                            }
                        } else {
                            if exists|j: int| 0 <= j < (i + 1) as int && self.slots@[j].occupied
                                && self.slots@[j].key == k && self.slots@[j].entry == e
                            {
                                let j = choose|j: int| 0 <= j < (i + 1) as int && self.slots@[j].occupied
                                    && self.slots@[j].key == k && self.slots@[j].entry == e;
                                assert(j < i as int);
                            }
                        }
                    }
                }
            } else {
                #[cfg(verus_keep_ghost)]
                proof! {
                    assert forall|k: ResKey, e: ResIndexEntry|
                        spec_entry_at(next.slots@, k, e) <==> (
                            exists|j: int| #![trigger self.slots@[j]]
                                0 <= j < (i + 1) as int
                                && self.slots@[j].occupied
                                && self.slots@[j].key == k
                                && self.slots@[j].entry == e
                        ) by
                    {
                        if exists|j: int| 0 <= j < (i + 1) as int && self.slots@[j].occupied
                            && self.slots@[j].key == k && self.slots@[j].entry == e
                        {
                            let j = choose|j: int| 0 <= j < (i + 1) as int && self.slots@[j].occupied
                                && self.slots@[j].key == k && self.slots@[j].entry == e;
                            assert(j < i as int);
                        }
                    }
                }
            }
            i = i + 1;
        }

        #[cfg(verus_keep_ghost)]
        proof! {
            assert(next.len == self.len);
            assert((next.len as int) + 1 < next.slots@.len());
        }
        *self = next;
    }

    /// Insert `entry` for `key`, probing for an existing entry BEFORE checking the 75% growth
    /// threshold so shadowed duplicates and priority upgrades never trigger an unnecessary 2x grow.
    ///
    /// Returns [`InsertOutcome`] distinguishing `Inserted`, `Upgraded`, `Shadowed`, and `TableFull`.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(outcome =>
        requires
            index_wf(old(self)),
        ensures
            index_wf(final(self)),
            final(self).epoch == old(self).epoch,
            forall|old_e: ResIndexEntry| #[trigger] spec_entry_at(old(self).slots@, key, old_e) ==> (
                final(self).slots@.len() == old(self).slots@.len()
                && final(self).len == old(self).len
                && if entry.priority_rank < old_e.priority_rank {
                    outcome == InsertOutcome::Upgraded
                    && spec_entry_at(final(self).slots@, key, entry)
                } else {
                    outcome == InsertOutcome::Shadowed
                    && final(self).slots@ == old(self).slots@
                    && spec_entry_at(final(self).slots@, key, old_e)
                }
            ),
            !spec_contains_key(old(self).slots@, key) ==> (
                if (old(self).len as int) + 1 < MAX_INDEX_CAPACITY as int {
                    outcome == InsertOutcome::Inserted
                    && spec_entry_at(final(self).slots@, key, entry)
                    && final(self).len == old(self).len + 1
                } else {
                    outcome == InsertOutcome::TableFull
                    && final(self).slots@ == old(self).slots@
                    && final(self).len == old(self).len
                }
            ),
            forall|k: ResKey, e: ResIndexEntry|
                #![trigger spec_entry_at(final(self).slots@, k, e)]
                #![trigger spec_entry_at(old(self).slots@, k, e)]
                k != key ==> (spec_entry_at(final(self).slots@, k, e) <==> spec_entry_at(old(self).slots@, k, e)),
    ))]
    pub fn insert_checked(&mut self, key: ResKey, entry: ResIndexEntry) -> InsertOutcome {
        let cap = self.slots.len();
        let start = hash_res_key(key, self.mask);
        let mut idx = start;
        let mut steps: usize = 0;

        while steps < cap {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    index_wf(self),
                    self.slots@ == old(self).slots@,
                    self.len == old(self).len,
                    self.mask == old(self).mask,
                    self.epoch == old(self).epoch,
                    cap == self.slots@.len(),
                    steps <= cap,
                    start < cap,
                    start as int == spec_hash_index(key, self.mask),
                    idx < cap,
                    idx as int == spec_cyc_idx(start as int, steps as int, cap as int),
                    forall|d: int| 0 <= d < steps as int ==> (#[trigger] spec_probe_slot(self.slots@, start as int, d)).occupied,
                    forall|d: int| 0 <= d < steps as int ==> (#[trigger] spec_probe_slot(self.slots@, start as int, d)).key != key,
                ]);
                verus_builtin::decreases(cap - steps);
            });

            let slot = self.slots[idx];
            if !slot.occupied {
                #[cfg(verus_keep_ghost)]
                proof! {
                    lemma_insert_empty_not_contains(
                        old(self).slots@,
                        self.mask,
                        start,
                        steps,
                        idx,
                        key,
                    );
                }
                if (self.len * 4 >= cap * 3 || self.len + 1 >= cap) && cap <= MAX_INDEX_CAPACITY / 2 {
                    self.grow();
                    #[cfg(verus_keep_ghost)]
                    proof! {
                        assert(!spec_contains_key(self.slots@, key)) by {
                            if spec_contains_key(self.slots@, key) {
                                let p = choose|p: int| 0 <= p < self.slots@.len() && self.slots@[p].occupied && self.slots@[p].key == key;
                                let e = self.slots@[p].entry;
                                assert(spec_entry_at(self.slots@, key, e));
                                assert(spec_entry_at(old(self).slots@, key, e));
                            }
                        }
                    }
                    let _ = self.insert_no_grow(key, entry);
                    return InsertOutcome::Inserted;
                }
                if self.len + 1 < cap {
                    let new_slot = FlatSlot {
                        key,
                        entry,
                        occupied: true,
                    };
                    self.slots[idx] = new_slot;
                    self.len = self.len + 1;
                    #[cfg(verus_keep_ghost)]
                    proof! {
                        lemma_insert_empty_reachable(
                            old(self).slots@,
                            self.slots@,
                            self.mask,
                            start,
                            steps,
                            idx,
                            key,
                            entry,
                        );
                        lemma_insert_empty_entries(
                            old(self).slots@,
                            self.slots@,
                            old(self).len,
                            idx,
                            key,
                            entry,
                        );
                    }
                    return InsertOutcome::Inserted;
                }
                #[cfg(verus_keep_ghost)]
                proof! {
                    let c32: u32 = cap as u32;
                    assert(c32 == 4_194_304u32) by (bit_vector)
                        requires
                            c32 > 2_097_152u32,
                            c32 <= 4_194_304u32,
                            (c32 & sub(c32, 1u32)) == 0u32;
                }
                return InsertOutcome::TableFull;
            }

            if res_key_eq(slot.key, key) {
                if entry.priority_rank < slot.entry.priority_rank {
                    let new_slot = FlatSlot {
                        key,
                        entry,
                        occupied: true,
                    };
                    self.slots[idx] = new_slot;
                    #[cfg(verus_keep_ghost)]
                    proof! {
                        assert(spec_contains_key(old(self).slots@, key)) by {
                            assert(0 <= idx as int && (idx as int) < cap as int
                                && old(self).slots@[idx as int].occupied
                                && old(self).slots@[idx as int].key == key);
                        }
                        lemma_insert_replace_slot_ok(
                            old(self).slots@,
                            self.slots@,
                            self.mask,
                            old(self).len,
                            idx,
                            key,
                            entry,
                        );
                    }
                    return InsertOutcome::Upgraded;
                } else {
                    #[cfg(verus_keep_ghost)]
                    proof! {
                        assert(spec_contains_key(old(self).slots@, key)) by {
                            assert(0 <= idx as int && (idx as int) < cap as int
                                && old(self).slots@[idx as int].occupied
                                && old(self).slots@[idx as int].key == key);
                        }
                        assert forall|old_e: ResIndexEntry| spec_entry_at(old(self).slots@, key, old_e)
                            implies old_e == slot.entry by
                        {
                            let p = choose|p: int| 0 <= p < cap as int && old(self).slots@[p].occupied
                                && old(self).slots@[p].key == key && old(self).slots@[p].entry == old_e;
                            assert(p == idx as int);
                        }
                    }
                    return InsertOutcome::Shadowed;
                }
            }

            let next = idx + 1;
            idx = if next == cap { 0 } else { next };
            steps = steps + 1;
        }

        #[cfg(verus_keep_ghost)]
        proof! {
            lemma_count_occupied_lt_implies_empty(self.slots@, cap as int);
            let e = choose|e: int| 0 <= e < cap as int && !self.slots@[e].occupied;
            lemma_cyc_surjective(start as int, cap as int, e);
            let d = spec_probe_dist(start as int, e, cap as int);
            assert(spec_probe_slot(self.slots@, start as int, d).occupied);
            assert(self.slots@[e].occupied);
            assert(false);
        }
        InsertOutcome::TableFull
    }

    /// Insert `entry` for `key`, growing automatically at 75% load factor up to [`MAX_INDEX_CAPACITY`].
    ///
    /// Preserves exact NWN priority shadowing: an existing key with `old.priority_rank <= entry.priority_rank`
    /// is never overwritten (and never triggers growth), while a strictly lower `priority_rank` replaces it.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(updated =>
        requires
            index_wf(old(self)),
        ensures
            index_wf(final(self)),
            final(self).epoch == old(self).epoch,
            forall|old_e: ResIndexEntry| #[trigger] spec_entry_at(old(self).slots@, key, old_e) ==> (
                final(self).slots@.len() == old(self).slots@.len()
                && final(self).len == old(self).len
                && if entry.priority_rank < old_e.priority_rank {
                    spec_entry_at(final(self).slots@, key, entry) && updated
                } else {
                    spec_entry_at(final(self).slots@, key, old_e) && !updated
                }
            ),
            !spec_contains_key(old(self).slots@, key) ==> (
                if (old(self).len as int) + 1 < MAX_INDEX_CAPACITY as int {
                    updated
                    && spec_entry_at(final(self).slots@, key, entry)
                    && final(self).len == old(self).len + 1
                } else {
                    !updated
                    && final(self).slots@ == old(self).slots@
                    && final(self).len == old(self).len
                }
            ),
            forall|k: ResKey, e: ResIndexEntry|
                #![trigger spec_entry_at(final(self).slots@, k, e)]
                #![trigger spec_entry_at(old(self).slots@, k, e)]
                k != key ==> (spec_entry_at(final(self).slots@, k, e) <==> spec_entry_at(old(self).slots@, k, e)),
    ))]
    pub fn insert(&mut self, key: ResKey, entry: ResIndexEntry) -> bool {
        match self.insert_checked(key, entry) {
            InsertOutcome::Inserted => true,
            InsertOutcome::Upgraded => true,
            InsertOutcome::Shadowed => false,
            InsertOutcome::TableFull => false,
        }
    }
}

impl Default for ResManFlatIndex {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn default() -> Self {
        new_flat_index(MIN_INDEX_CAPACITY, 0)
    }
}

/// Validate an encapsulated archive read range `(entry_offset, min(entry_size, req_size))` against
/// `file_size` and [`MAX_ENCAP_READ_BYTES`] with overflow-free arithmetic.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    ensures
        match res {
            Some((off, len)) =>
                off == entry_offset as u64
                && len as int == (if req_size < entry_size { req_size as int } else { entry_size as int })
                && len <= req_size as usize
                && len <= entry_size as usize
                && len <= MAX_ENCAP_READ_BYTES
                && (off as int) + (len as int) <= file_size as int
                && (off as int) + (entry_size as int) <= file_size as int,
            None =>
                (entry_offset as int) > file_size as int
                || (entry_offset as int) + (entry_size as int) > file_size as int
                || ((if req_size < entry_size { req_size } else { entry_size }) as int) > MAX_ENCAP_READ_BYTES as int,
        },
))]
pub fn validate_encap_read(
    file_size: u64,
    entry_offset: u32,
    entry_size: u32,
    req_size: u32,
) -> Option<(u64, usize)> {
    let off: u64 = entry_offset as u64;
    let entry_len: u64 = entry_size as u64;
    if off > file_size {
        return None;
    }
    if entry_len > file_size - off {
        return None;
    }
    let to_read_u32: u32 = if req_size < entry_size {
        req_size
    } else {
        entry_size
    };
    let to_read_u64: u64 = to_read_u32 as u64;
    if to_read_u64 > MAX_ENCAP_READ_BYTES as u64 {
        return None;
    }
    Some((off, to_read_u64 as usize))
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        off + 4 <= buf@.len(),
    ensures
        r == spec_u32_le(buf@, off as int),
))]
fn read_u32_le(buf: &[u8], off: usize) -> u32 {
    (buf[off] as u32)
        | ((buf[off + 1] as u32) << 8u32)
        | ((buf[off + 2] as u32) << 16u32)
        | ((buf[off + 3] as u32) << 24u32)
}

/// Parse and validate an `NWCompressedBuffer` header (`NSYC` or `XRES`), enforcing version,
/// algorithm framing, payload slice bounds, and an upper bound on the declared uncompressed size.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    ensures
        match res {
            Ok(h) =>
                buf@.len() >= NW_COMPRESSED_HEADER_LEN
                && h.magic == spec_u32_le(buf@, 0)
                && h.magic == expected_magic
                && h.version == spec_u32_le(buf@, 4)
                && h.version == NW_COMPRESSED_VERSION
                && h.uncompressed_size == spec_u32_le(buf@, 12)
                && h.uncompressed_size > 0
                && h.uncompressed_size <= max_uncompressed
                && h.uncompressed_size <= MAX_DECOMPRESSED_BYTES
                && h.payload_offset <= buf@.len()
                && h.payload_offset + h.payload_len == buf@.len()
                && h.payload_len > 0
                && ((h.algo == NwCompressedAlgo::None) <==> (spec_u32_le(buf@, 8) == NW_ALGO_NONE))
                && ((h.algo == NwCompressedAlgo::Zlib) <==> (spec_u32_le(buf@, 8) == NW_ALGO_ZLIB))
                && ((h.algo == NwCompressedAlgo::Zstd) <==> (spec_u32_le(buf@, 8) == NW_ALGO_ZSTD))
                && (h.algo == NwCompressedAlgo::None ==> (
                    h.payload_offset == NW_COMPRESSED_HEADER_LEN
                    && h.payload_len == h.uncompressed_size as usize
                ))
                && (h.algo == NwCompressedAlgo::Zlib ==> (
                    h.payload_offset == NW_COMPRESSED_HEADER_LEN + NW_ZLIB_SUBHEADER_LEN
                    && spec_u32_le(buf@, NW_COMPRESSED_HEADER_LEN as int) == NW_ZLIB_SUB_VERSION
                ))
                && (h.algo == NwCompressedAlgo::Zstd ==> (
                    h.payload_offset == NW_COMPRESSED_HEADER_LEN + NW_ZSTD_SUBHEADER_LEN
                    && spec_u32_le(buf@, NW_COMPRESSED_HEADER_LEN as int) == NW_ZSTD_SUB_VERSION
                    && spec_u32_le(buf@, (NW_COMPRESSED_HEADER_LEN + 4) as int) == 0u32
                )),
            Err(e) =>
                (e == NwCompressedErr::TruncatedHeader ==> buf@.len() < NW_COMPRESSED_HEADER_LEN)
                && (e == NwCompressedErr::BadMagic ==> (
                    buf@.len() >= NW_COMPRESSED_HEADER_LEN && spec_u32_le(buf@, 0) != expected_magic
                ))
                && (e == NwCompressedErr::UnsupportedVersion ==> (
                    buf@.len() >= NW_COMPRESSED_HEADER_LEN && spec_u32_le(buf@, 4) != NW_COMPRESSED_VERSION
                ))
                && (e == NwCompressedErr::ZeroOrOversizedOutput ==> (
                    buf@.len() >= NW_COMPRESSED_HEADER_LEN
                    && (spec_u32_le(buf@, 12) == 0u32
                        || spec_u32_le(buf@, 12) > max_uncompressed
                        || spec_u32_le(buf@, 12) > MAX_DECOMPRESSED_BYTES)
                ))
                && (e == NwCompressedErr::UnsupportedAlgo ==> (
                    buf@.len() >= NW_COMPRESSED_HEADER_LEN
                    && spec_u32_le(buf@, 8) != NW_ALGO_NONE
                    && spec_u32_le(buf@, 8) != NW_ALGO_ZLIB
                    && spec_u32_le(buf@, 8) != NW_ALGO_ZSTD
                ))
                && (e == NwCompressedErr::TruncatedZlibSubheader ==> (
                    buf@.len() < NW_COMPRESSED_HEADER_LEN + NW_ZLIB_SUBHEADER_LEN
                ))
                && (e == NwCompressedErr::UnsupportedZlibSubheader ==> (
                    buf@.len() >= NW_COMPRESSED_HEADER_LEN + NW_ZLIB_SUBHEADER_LEN
                    && spec_u32_le(buf@, NW_COMPRESSED_HEADER_LEN as int) != NW_ZLIB_SUB_VERSION
                ))
                && (e == NwCompressedErr::TruncatedZstdSubheader ==> (
                    buf@.len() < NW_COMPRESSED_HEADER_LEN + NW_ZSTD_SUBHEADER_LEN
                ))
                && (e == NwCompressedErr::UnsupportedZstdSubheader ==> (
                    buf@.len() >= NW_COMPRESSED_HEADER_LEN + NW_ZSTD_SUBHEADER_LEN
                    && (spec_u32_le(buf@, NW_COMPRESSED_HEADER_LEN as int) != NW_ZSTD_SUB_VERSION
                        || spec_u32_le(buf@, (NW_COMPRESSED_HEADER_LEN + 4) as int) != 0u32)
                ))
                && (e == NwCompressedErr::EmptyPayload ==> (
                    buf@.len() >= NW_COMPRESSED_HEADER_LEN
                    && (
                        (spec_u32_le(buf@, 8) == NW_ALGO_NONE && buf@.len() == NW_COMPRESSED_HEADER_LEN)
                        || (spec_u32_le(buf@, 8) == NW_ALGO_ZLIB && buf@.len() == NW_COMPRESSED_HEADER_LEN + NW_ZLIB_SUBHEADER_LEN)
                        || (spec_u32_le(buf@, 8) == NW_ALGO_ZSTD && buf@.len() == NW_COMPRESSED_HEADER_LEN + NW_ZSTD_SUBHEADER_LEN)
                    )
                ))
                && (e == NwCompressedErr::RawLengthMismatch ==> (
                    buf@.len() >= NW_COMPRESSED_HEADER_LEN
                    && spec_u32_le(buf@, 8) == NW_ALGO_NONE
                    && buf@.len() - NW_COMPRESSED_HEADER_LEN != spec_u32_le(buf@, 12) as usize
                )),
        },
))]
pub fn parse_nw_compressed_header(
    buf: &[u8],
    expected_magic: u32,
    max_uncompressed: u32,
) -> Result<NwCompressedHeader, NwCompressedErr> {
    if buf.len() < NW_COMPRESSED_HEADER_LEN {
        return Err(NwCompressedErr::TruncatedHeader);
    }
    let magic = read_u32_le(buf, 0);
    if magic != expected_magic {
        return Err(NwCompressedErr::BadMagic);
    }
    let version = read_u32_le(buf, 4);
    if version != NW_COMPRESSED_VERSION {
        return Err(NwCompressedErr::UnsupportedVersion);
    }
    let algo_raw = read_u32_le(buf, 8);
    let uncompressed_size = read_u32_le(buf, 12);
    let cap = if max_uncompressed <= MAX_DECOMPRESSED_BYTES {
        max_uncompressed
    } else {
        MAX_DECOMPRESSED_BYTES
    };
    if uncompressed_size == 0 || uncompressed_size > cap {
        return Err(NwCompressedErr::ZeroOrOversizedOutput);
    }

    if algo_raw == NW_ALGO_NONE {
        let payload_offset = NW_COMPRESSED_HEADER_LEN;
        let payload_len = buf.len() - payload_offset;
        if payload_len == 0 {
            return Err(NwCompressedErr::EmptyPayload);
        }
        if payload_len != uncompressed_size as usize {
            return Err(NwCompressedErr::RawLengthMismatch);
        }
        Ok(NwCompressedHeader {
            magic,
            version,
            algo: NwCompressedAlgo::None,
            uncompressed_size,
            payload_offset,
            payload_len,
        })
    } else if algo_raw == NW_ALGO_ZLIB {
        let sub_end = NW_COMPRESSED_HEADER_LEN + NW_ZLIB_SUBHEADER_LEN;
        if buf.len() < sub_end {
            return Err(NwCompressedErr::TruncatedZlibSubheader);
        }
        let zlib_ver = read_u32_le(buf, NW_COMPRESSED_HEADER_LEN);
        if zlib_ver != NW_ZLIB_SUB_VERSION {
            return Err(NwCompressedErr::UnsupportedZlibSubheader);
        }
        let payload_len = buf.len() - sub_end;
        if payload_len == 0 {
            return Err(NwCompressedErr::EmptyPayload);
        }
        Ok(NwCompressedHeader {
            magic,
            version,
            algo: NwCompressedAlgo::Zlib,
            uncompressed_size,
            payload_offset: sub_end,
            payload_len,
        })
    } else if algo_raw == NW_ALGO_ZSTD {
        let sub_end = NW_COMPRESSED_HEADER_LEN + NW_ZSTD_SUBHEADER_LEN;
        if buf.len() < sub_end {
            return Err(NwCompressedErr::TruncatedZstdSubheader);
        }
        let zstd_ver = read_u32_le(buf, NW_COMPRESSED_HEADER_LEN);
        let dict_id = read_u32_le(buf, NW_COMPRESSED_HEADER_LEN + 4);
        if zstd_ver != NW_ZSTD_SUB_VERSION || dict_id != 0 {
            return Err(NwCompressedErr::UnsupportedZstdSubheader);
        }
        let payload_len = buf.len() - sub_end;
        if payload_len == 0 {
            return Err(NwCompressedErr::EmptyPayload);
        }
        Ok(NwCompressedHeader {
            magic,
            version,
            algo: NwCompressedAlgo::Zstd,
            uncompressed_size,
            payload_offset: sub_end,
            payload_len,
        })
    } else {
        Err(NwCompressedErr::UnsupportedAlgo)
    }
}

#[cfg(test)]
mod tests {
    extern crate std;

    use alloc::collections::BTreeMap;
    use alloc::vec;
    use alloc::vec::Vec;

    use super::*;

    fn reference_crc32_table() -> [u32; 256] {
        let mut tbl = [0u32; 256];
        for i in 0..256usize {
            let mut c = i as u32;
            for _ in 0..8 {
                c = if (c & 1) != 0 {
                    (c >> 1) ^ 0xEDB8_8320
                } else {
                    c >> 1
                };
            }
            tbl[i] = c;
        }
        tbl
    }

    fn reference_keytable_hash(name: &[u8], res_type: u16, cap: u32) -> u32 {
        let tbl = reference_crc32_table();
        let mut crc = 0u32;
        for &b in name.iter().take(16) {
            if b == 0 {
                break;
            }
            let lo = b.to_ascii_lowercase() as u32;
            let idx = ((res_type as u32).wrapping_add(lo) ^ crc) & 0xFF;
            crc = (crc >> 8) ^ tbl[idx as usize];
        }
        crc % cap
    }

    #[test]
    fn pack_resref_case_nul_padding_and_injectivity() {
        let a = pack_resref(b"NW_Default01\0GARBAGE", 2002);
        let b = pack_resref(b"nw_default01", 2002);
        let c = pack_resref(b"NW_DEFAULT01\0\0\0\0EXTRA", 2002);
        assert_eq!(a, b);
        assert_eq!(b, c);

        // Distinct types must not collide.
        let d = pack_resref(b"nw_default01", 2003);
        assert_ne!(a, d);

        // Truncates strictly at 16 bytes even without NUL.
        let long1 = pack_resref(b"0123456789ABCDEFxxxx", 3);
        let long2 = pack_resref(b"0123456789abcdefyyyy", 3);
        assert_eq!(long1, long2);

        // Empty / NUL-leading packs to zero lanes.
        let empty1 = pack_resref(b"", 3);
        let empty2 = pack_resref(b"\0ABC", 3);
        assert_eq!(empty1, empty2);
        assert_eq!(empty1.name_lo, 0);
        assert_eq!(empty1.name_hi, 0);
        assert_eq!(empty1.res_type, 3);

        // Verify byte layout in lo/hi lanes.
        let exact = pack_resref(b"0123456789abcdef", 7);
        assert_eq!(exact.name_lo.to_le_bytes(), *b"01234567");
        assert_eq!(exact.name_hi.to_le_bytes(), *b"89abcdef");
    }

    #[test]
    fn resref_ascii_classifier_stops_at_nul_and_16() {
        assert!(resref_is_pure_ascii(b"hello_world"));
        assert!(resref_is_pure_ascii(b"ok\0\xFF\xFE"));
        assert!(resref_is_pure_ascii(b"0123456789abcdef\xFF"));
        assert!(!resref_is_pure_ascii(b"bad\x80name"));
        assert!(!resref_is_pure_ascii(b"\xFF"));
    }

    #[test]
    fn copy_resref_wire_and_format_lower_zero_pad() {
        let mut dst = [0xAAu8; 20];
        let n = copy_resref_wire(b"AbC_12\0zzz", &mut dst);
        assert_eq!(n, 6);
        assert_eq!(&dst[..6], b"AbC_12");
        assert!(dst[6..17].iter().all(|&b| b == 0));
        assert_eq!(dst[17], 0xAA);

        let mut dst16 = [0xFFu8; 17];
        let n16 = copy_resref_wire(b"0123456789ABCDEFextra", &mut dst16);
        assert_eq!(n16, 16);
        assert_eq!(&dst16[..16], b"0123456789ABCDEF");
        assert_eq!(dst16[16], 0);

        let mut lo_buf = [0xCCu8; 17];
        let ln = format_resref_lower(b"MiXeD_09\0tail", &mut lo_buf);
        assert_eq!(ln, 8);
        assert_eq!(&lo_buf[..9], b"mixed_09\0");
    }

    #[test]
    fn keytable_crc32_matches_reference_and_guards_zero_cap() {
        assert_eq!(keytable_crc32_hash(b"test", 3, 0), None);
        let cases: &[(&[u8], u16, u32)] = &[
            (b"", 3, 97),
            (b"PLC_Torch01", 2002, 1021),
            (b"plc_torch01\0ignored", 2002, 1021),
            (b"0123456789ABCDEFoverflow", 2069, 65521),
            (b"C_DRAGON_RED", 2002, 1),
            (b"gui_panel", 3, 131_071),
        ];
        for &(name, ty, cap) in cases {
            let expected = reference_keytable_hash(name, ty, cap);
            assert_eq!(keytable_crc32_hash(name, ty, cap), Some(expected));
        }
    }

    #[test]
    fn normalize_override_key_cases() {
        let mut out = [0u8; OVERRIDE_KEY_MAX_LEN];
        let n = normalize_override_key(b"C_Goblin01\0xxx", b"MDL\0yyy", &mut out).unwrap();
        assert_eq!(&out[..n], b"c_goblin01.mdl");

        let mut exact = [0u8; 32];
        let n2 = normalize_override_key(b"0123456789ABCDEFzzz", b"0123456789ABCDEzzz", &mut exact)
            .unwrap();
        assert_eq!(n2, 32);
        assert_eq!(&exact[..n2], b"0123456789abcdef.0123456789abcde");

        assert_eq!(normalize_override_key(b"", b"mdl", &mut out), None);
        assert_eq!(normalize_override_key(b"\0abc", b"mdl", &mut out), None);
        assert_eq!(normalize_override_key(b"abc", b"", &mut out), None);
        let mut small = [0u8; 4];
        assert_eq!(normalize_override_key(b"abcd", b"mdl", &mut small), None);
    }

    #[test]
    fn sha1_hex_validation() {
        assert!(is_valid_sha1_hex(b"0123456789abcdefABCDEF0123456789abcdef01"));
        assert!(!is_valid_sha1_hex(b"0123456789abcdef"));
        assert!(!is_valid_sha1_hex(b"0123456789abcdefABCDEF0123456789abcdef0g"));
    }

    #[test]
    fn flat_index_matches_btreemap_oracle_with_priority_shadowing_and_growth() {
        let mut idx = ResManFlatIndex::with_capacity_and_epoch(16, 1);
        let mut oracle: BTreeMap<ResKey, ResIndexEntry> = BTreeMap::new();

        // Deterministic PRNG (xorshift64) over 2,000 operations with repeated keys and varying priorities.
        let mut state: u64 = 0xD1B5_4A32_D192_ED03;
        let mut next_u64 = || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };

        for step in 0..2_000u32 {
            let id = (next_u64() % 300) as u32;
            let ty = (next_u64() % 5) as u16;
            let mut raw = [0u8; 16];
            raw[0] = b'r';
            raw[1] = b'_';
            raw[2] = b'a' + ((id % 26) as u8);
            raw[3] = b'A' + (((id / 26) % 26) as u8);
            raw[4] = b'0' + ((id % 10) as u8);
            let key = pack_resref(&raw, ty);
            let rank = (next_u64() % 40) as u32;
            let entry = ResIndexEntry {
                table_ptr: 0x1000 + (rank as usize) * 0x100,
                entry_ptr: 0x10_0000 + (step as usize) * 0x38,
                priority_rank: rank,
            };

            let updated = idx.insert(key, entry);
            match oracle.get(&key).copied() {
                Some(old) if rank < old.priority_rank => {
                    assert!(updated);
                    oracle.insert(key, entry);
                }
                Some(_) => {
                    assert!(!updated);
                }
                None => {
                    assert!(updated);
                    oracle.insert(key, entry);
                }
            }

            assert_eq!(idx.len(), oracle.len());
            assert_eq!(idx.lookup(key), oracle.get(&key).copied());
        }

        // Verify all keys and non-existent probes.
        for (&k, &expected) in &oracle {
            assert_eq!(idx.lookup(k), Some(expected));
        }
        let missing = pack_resref(b"definitely_miss", 9999);
        assert_eq!(idx.lookup(missing), None);

        // Epoch clear resets all keys while keeping capacity.
        let cap_before = idx.capacity();
        idx.clear_with_epoch(42);
        assert_eq!(idx.epoch(), 42);
        assert_eq!(idx.len(), 0);
        assert!(idx.is_empty());
        assert_eq!(idx.capacity(), cap_before);
        for &k in oracle.keys() {
            assert_eq!(idx.lookup(k), None);
        }
    }

    #[test]
    fn flat_index_same_rank_does_not_overwrite_first_entry() {
        let mut idx = ResManFlatIndex::with_capacity_and_epoch(16, 7);
        let k = pack_resref(b"dup_res", 2002);
        let first = ResIndexEntry {
            table_ptr: 0x1000,
            entry_ptr: 0x2000,
            priority_rank: 5,
        };
        let second_same = ResIndexEntry {
            table_ptr: 0x1000,
            entry_ptr: 0x2038,
            priority_rank: 5,
        };
        let worse = ResIndexEntry {
            table_ptr: 0x3000,
            entry_ptr: 0x4000,
            priority_rank: 6,
        };
        let better = ResIndexEntry {
            table_ptr: 0x0500,
            entry_ptr: 0x0600,
            priority_rank: 2,
        };
        assert!(idx.insert(k, first));
        assert!(!idx.insert(k, second_same));
        assert_eq!(idx.lookup(k), Some(first));
        assert!(!idx.insert(k, worse));
        assert_eq!(idx.lookup(k), Some(first));
        assert!(idx.insert(k, better));
        assert_eq!(idx.lookup(k), Some(better));
    }

    #[test]
    fn validate_encap_read_bounds_and_overflow_cases() {
        // Normal full read.
        assert_eq!(validate_encap_read(1024, 100, 200, 500), Some((100, 200)));
        // Truncated request.
        assert_eq!(validate_encap_read(1024, 100, 200, 64), Some((100, 64)));
        // Exact boundary at EOF.
        assert_eq!(validate_encap_read(300, 100, 200, 200), Some((100, 200)));
        // Zero-length read at valid offset.
        assert_eq!(validate_encap_read(300, 300, 0, 100), Some((300, 0)));
        // Entry past EOF.
        assert_eq!(validate_encap_read(299, 100, 200, 200), None);
        // Offset past EOF.
        assert_eq!(validate_encap_read(50, 100, 0, 10), None);
        // u32::MAX + u32::MAX must never wrap around.
        assert_eq!(
            validate_encap_read(1024, u32::MAX, u32::MAX, 16),
            None
        );
        // File > 4 GiB with valid u32 offset + u32 size.
        assert_eq!(
            validate_encap_read(u64::from(u32::MAX) + 4096, u32::MAX, 1024, 1024),
            Some((u64::from(u32::MAX), 1024))
        );
        // Exceeds MAX_ENCAP_READ_BYTES cap.
        let huge = (MAX_ENCAP_READ_BYTES as u32) + 1;
        assert_eq!(validate_encap_read(u64::MAX, 0, huge, huge), None);
        // Entry size exceeds cap, but requested size within cap and entry inside file.
        assert_eq!(
            validate_encap_read(u64::MAX, 0, huge, 4096),
            Some((0, 4096))
        );
    }

    fn build_header(magic: u32, ver: u32, algo: u32, plain: u32, tail: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(16 + tail.len());
        out.extend_from_slice(&magic.to_le_bytes());
        out.extend_from_slice(&ver.to_le_bytes());
        out.extend_from_slice(&algo.to_le_bytes());
        out.extend_from_slice(&plain.to_le_bytes());
        out.extend_from_slice(tail);
        out
    }

    #[test]
    fn parse_nw_compressed_header_all_algorithms_and_errors() {
        // Valid Zstd NSYC blob.
        let mut ztail = Vec::new();
        ztail.extend_from_slice(&1u32.to_le_bytes());
        ztail.extend_from_slice(&0u32.to_le_bytes());
        ztail.extend_from_slice(&[0x28, 0xB5, 0x2F, 0xFD, 0x00]);
        let zbuf = build_header(NSYC_MAGIC, 3, NW_ALGO_ZSTD, 4096, &ztail);
        let zh = parse_nw_compressed_header(&zbuf, NSYC_MAGIC, MAX_DECOMPRESSED_BYTES).unwrap();
        assert_eq!(zh.algo, NwCompressedAlgo::Zstd);
        assert_eq!(zh.uncompressed_size, 4096);
        assert_eq!(zh.payload_offset, 24);
        assert_eq!(zh.payload_len, 5);

        // Valid uncompressed None blob.
        let rbuf = build_header(XRES_MAGIC, 3, NW_ALGO_NONE, 4, b"TEST");
        let rh = parse_nw_compressed_header(&rbuf, XRES_MAGIC, MAX_DECOMPRESSED_BYTES).unwrap();
        assert_eq!(rh.algo, NwCompressedAlgo::None);
        assert_eq!(rh.payload_offset, 16);
        assert_eq!(rh.payload_len, 4);

        // Raw length mismatch rejected.
        let bad_raw = build_header(NSYC_MAGIC, 3, NW_ALGO_NONE, 10, b"SHORT");
        assert_eq!(
            parse_nw_compressed_header(&bad_raw, NSYC_MAGIC, MAX_DECOMPRESSED_BYTES),
            Err(NwCompressedErr::RawLengthMismatch)
        );

        // Valid Zlib blob (4-byte subheader version = 1 + deflate stream).
        let mut zltail = Vec::new();
        zltail.extend_from_slice(&1u32.to_le_bytes());
        zltail.extend_from_slice(&[0x78, 0x9C, 0x03]);
        let zlbuf = build_header(NSYC_MAGIC, 3, NW_ALGO_ZLIB, 128, &zltail);
        let zlh = parse_nw_compressed_header(&zlbuf, NSYC_MAGIC, MAX_DECOMPRESSED_BYTES).unwrap();
        assert_eq!(zlh.algo, NwCompressedAlgo::Zlib);
        assert_eq!(zlh.payload_offset, 20);
        assert_eq!(zlh.payload_len, 3);

        // Error paths: truncated, magic, version, algo, zero/oversized, zstd subheader, empty payload.
        assert_eq!(
            parse_nw_compressed_header(&[0u8; 15], NSYC_MAGIC, MAX_DECOMPRESSED_BYTES),
            Err(NwCompressedErr::TruncatedHeader)
        );
        assert_eq!(
            parse_nw_compressed_header(&zbuf, XRES_MAGIC, MAX_DECOMPRESSED_BYTES),
            Err(NwCompressedErr::BadMagic)
        );
        let bad_ver = build_header(NSYC_MAGIC, 2, NW_ALGO_NONE, 4, b"TEST");
        assert_eq!(
            parse_nw_compressed_header(&bad_ver, NSYC_MAGIC, MAX_DECOMPRESSED_BYTES),
            Err(NwCompressedErr::UnsupportedVersion)
        );
        let bad_algo = build_header(NSYC_MAGIC, 3, 99, 4, b"TEST");
        assert_eq!(
            parse_nw_compressed_header(&bad_algo, NSYC_MAGIC, MAX_DECOMPRESSED_BYTES),
            Err(NwCompressedErr::UnsupportedAlgo)
        );
        let zero_out = build_header(NSYC_MAGIC, 3, NW_ALGO_ZSTD, 0, &ztail);
        assert_eq!(
            parse_nw_compressed_header(&zero_out, NSYC_MAGIC, MAX_DECOMPRESSED_BYTES),
            Err(NwCompressedErr::ZeroOrOversizedOutput)
        );
        let oversized_out = build_header(NSYC_MAGIC, 3, NW_ALGO_ZSTD, u32::MAX, &ztail);
        assert_eq!(
            parse_nw_compressed_header(&oversized_out, NSYC_MAGIC, MAX_DECOMPRESSED_BYTES),
            Err(NwCompressedErr::ZeroOrOversizedOutput)
        );
        let custom_cap = build_header(NSYC_MAGIC, 3, NW_ALGO_ZSTD, 4096, &ztail);
        assert_eq!(
            parse_nw_compressed_header(&custom_cap, NSYC_MAGIC, 1024),
            Err(NwCompressedErr::ZeroOrOversizedOutput)
        );
        let trunc_zstd = build_header(NSYC_MAGIC, 3, NW_ALGO_ZSTD, 128, &[1, 0, 0, 0]);
        assert_eq!(
            parse_nw_compressed_header(&trunc_zstd, NSYC_MAGIC, MAX_DECOMPRESSED_BYTES),
            Err(NwCompressedErr::TruncatedZstdSubheader)
        );
        let mut dict_tail = vec![0u8; 10];
        dict_tail[0] = 1;
        dict_tail[4] = 7; // non-zero dict_id
        let bad_dict = build_header(NSYC_MAGIC, 3, NW_ALGO_ZSTD, 128, &dict_tail);
        assert_eq!(
            parse_nw_compressed_header(&bad_dict, NSYC_MAGIC, MAX_DECOMPRESSED_BYTES),
            Err(NwCompressedErr::UnsupportedZstdSubheader)
        );
        let empty_zstd = build_header(NSYC_MAGIC, 3, NW_ALGO_ZSTD, 128, &[1, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(
            parse_nw_compressed_header(&empty_zstd, NSYC_MAGIC, MAX_DECOMPRESSED_BYTES),
            Err(NwCompressedErr::EmptyPayload)
        );
    }
}

#[cfg(test)]
mod edge_case_tests {
    use alloc::collections::BTreeMap;
    use alloc::vec;
    use alloc::vec::Vec;

    use super::*;

    fn build_header(magic: u32, ver: u32, algo: u32, plain: u32, tail: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(16 + tail.len());
        out.extend_from_slice(&magic.to_le_bytes());
        out.extend_from_slice(&ver.to_le_bytes());
        out.extend_from_slice(&algo.to_le_bytes());
        out.extend_from_slice(&plain.to_le_bytes());
        out.extend_from_slice(tail);
        out
    }

    /// Independent bit-by-bit IEEE-802.3 CRC32 (no lookup table) matching `CExoKeyTable::FindKey`.
    fn bitwise_keytable_hash(name: &[u8], res_type: u16, cap: u32) -> u32 {
        let mut crc: u32 = 0;
        for &b in name.iter().take(16) {
            if b == 0 {
                break;
            }
            let lo = if b.is_ascii_uppercase() { b + 32 } else { b };
            let byte_in = ((res_type as u32).wrapping_add(lo as u32) ^ crc) & 0xFF;
            let mut poly = byte_in;
            for _ in 0..8 {
                if (poly & 1) != 0 {
                    poly = (poly >> 1) ^ 0xEDB8_8320;
                } else {
                    poly >>= 1;
                }
            }
            crc = (crc >> 8) ^ poly;
        }
        crc % cap
    }

    #[test]
    fn keytable_hash_matches_independent_bitwise_oracle_and_boundaries() {
        // Empty input produces crc == 0 regardless of res_type.
        assert_eq!(keytable_crc32_hash(b"", u16::MAX, 997), Some(0));
        assert_eq!(keytable_crc32_hash(b"\0abc", 2002, 997), Some(0));
        assert_eq!(keytable_crc32_hash(b"a", 0, 0), None);
        assert_eq!(keytable_crc32_hash(b"a", 0, 1), Some(0));

        // Hand-verified single-byte vector: res_type = 0, byte = 0x01.
        // Bitwise CRC32 of byte 0x01 under polynomial 0xEDB88320 is 0x77073096.
        assert_eq!(
            keytable_crc32_hash(&[0x01], 0, u32::MAX),
            Some(0x7707_3096u32 % u32::MAX)
        );
        // Uppercase/lowercase equivalence and 16-byte truncation.
        assert_eq!(
            keytable_crc32_hash(b"A_B_C_D_E_F_G_H_TRAILING", 2069, u32::MAX),
            keytable_crc32_hash(b"a_b_c_d_e_f_g_h_other", 2069, u32::MAX)
        );

        let vectors: &[(&[u8], u16, u32)] = &[
            (b"x", 0, 17),
            (b"x", u16::MAX, 17),
            (b"0123456789abcdef", 2002, 65537),
            (b"0123456789ABCDEFextra", 2002, 65537),
            (&[0x80, 0xFF, b'Z', 0x7F], 10, 1009),
            (b"nw_default\0tail", 2029, u32::MAX),
        ];
        for &(name, ty, cap) in vectors {
            assert_eq!(
                keytable_crc32_hash(name, ty, cap),
                Some(bitwise_keytable_hash(name, ty, cap))
            );
        }
    }

    #[test]
    fn flat_index_collision_chains_wraparound_and_multi_table_oracle() {
        // Construct keys that collide on home bucket `(cap - 1)` in a 16-slot table to force
        // wraparound probing from slot 15 -> 0 -> 1 -> ...
        let cap: usize = 16;
        let mask: usize = cap - 1;
        let mut wrap_keys: Vec<ResKey> = Vec::new();
        let mut probe_id: u32 = 0;
        while wrap_keys.len() < 8 {
            let mut raw = [0u8; 16];
            raw[0] = b'w';
            raw[1] = b'0' + ((probe_id % 10) as u8);
            raw[2] = b'a' + (((probe_id / 10) % 26) as u8);
            raw[3] = b'a' + (((probe_id / 260) % 26) as u8);
            let k = pack_resref(&raw, (probe_id % 7) as u16);
            if hash_res_key(k, mask) == mask && !wrap_keys.contains(&k) {
                wrap_keys.push(k);
            }
            probe_id += 1;
        }

        let mut idx = ResManFlatIndex::with_capacity_and_epoch(cap, 1);
        for (i, &k) in wrap_keys.iter().enumerate() {
            let e = ResIndexEntry {
                table_ptr: 0x1000 + i * 0x10,
                entry_ptr: 0x2000 + i * 0x38,
                priority_rank: i as u32,
            };
            assert!(idx.insert(k, e));
        }
        for (i, &k) in wrap_keys.iter().enumerate() {
            assert_eq!(
                idx.lookup(k),
                Some(ResIndexEntry {
                    table_ptr: 0x1000 + i * 0x10,
                    entry_ptr: 0x2000 + i * 0x38,
                    priority_rank: i as u32,
                })
            );
        }

        // Independent linear multi-table shadowing oracle: table 0 has highest priority,
        // table 2 has lowest. Lower index wins; within the same table first slot wins.
        let table0: &[(&[u8], u16, usize)] = &[
            (b"hero", 2002, 0xA001),
            (b"HERO", 2002, 0xA002), // duplicate in same table -> ignored
            (b"only_hi", 3, 0xA003),
        ];
        let table1: &[(&[u8], u16, usize)] = &[
            (b"hero", 2002, 0xB001), // shadowed by table0
            (b"mid_res", 2002, 0xB002),
            (b"shared", 2029, 0xB003),
        ];
        let table2: &[(&[u8], u16, usize)] = &[
            (b"shared", 2029, 0xC001), // shadowed by table1
            (b"base_only", 3, 0xC002),
        ];
        let all_tables = [table0, table1, table2];

        // Insert in reverse priority order to also verify better-rank overwrite.
        let mut flat = ResManFlatIndex::with_capacity_and_epoch(16, 9);
        let mut expected: BTreeMap<ResKey, ResIndexEntry> = BTreeMap::new();
        for (rank, tbl) in all_tables.iter().enumerate().rev() {
            for &(name, ty, ptr) in *tbl {
                let k = pack_resref(name, ty);
                let e = ResIndexEntry {
                    table_ptr: 0x1000 * (rank + 1),
                    entry_ptr: ptr,
                    priority_rank: rank as u32,
                };
                flat.insert(k, e);
            }
        }
        for (rank, tbl) in all_tables.iter().enumerate() {
            for &(name, ty, ptr) in *tbl {
                let k = pack_resref(name, ty);
                expected.entry(k).or_insert(ResIndexEntry {
                    table_ptr: 0x1000 * (rank + 1),
                    entry_ptr: ptr,
                    priority_rank: rank as u32,
                });
            }
        }
        assert_eq!(flat.len(), expected.len());
        for (&k, &v) in &expected {
            assert_eq!(flat.lookup(k), Some(v));
        }

        // Default trait & capacity clamping at boundaries.
        let def = ResManFlatIndex::default();
        assert!(def.is_empty());
        assert_eq!(def.capacity(), MIN_INDEX_CAPACITY);
        let tiny = ResManFlatIndex::with_capacity_and_epoch(0, 3);
        assert_eq!(tiny.capacity(), MIN_INDEX_CAPACITY);
        assert_eq!(tiny.epoch(), 3);
    }

    #[test]
    fn resref_wire_format_and_override_key_boundaries() {
        // Empty input zero-fills all 17 bytes.
        let mut dst = [0x55u8; 17];
        assert_eq!(copy_resref_wire(b"", &mut dst), 0);
        assert_eq!(dst, [0u8; 17]);

        // Leading NUL zero-fills all 17 bytes.
        let mut dst2 = [0x77u8; 17];
        assert_eq!(copy_resref_wire(b"\0ABCDEF", &mut dst2), 0);
        assert_eq!(dst2, [0u8; 17]);

        // Exact 16-byte input leaves byte 16 as NUL.
        let mut lo = [0xEEu8; 17];
        assert_eq!(format_resref_lower(b"ABCDEFGHIJKLMNOP", &mut lo), 16);
        assert_eq!(&lo[..16], b"abcdefghijklmnop");
        assert_eq!(lo[16], 0);

        // Non-ASCII bytes preserved unchanged by fold_ascii_lower.
        for b in 0u8..=255u8 {
            let expected = if b.is_ascii_uppercase() { b + 32 } else { b };
            assert_eq!(fold_ascii_lower(b), expected);
        }

        // Override key exact buffer-length fit vs 1-byte-too-short rejection.
        let mut fit = [0u8; 5];
        assert_eq!(normalize_override_key(b"a", b"mdl", &mut fit), Some(5));
        assert_eq!(&fit, b"a.mdl");
        let mut short = [0u8; 4];
        assert_eq!(normalize_override_key(b"a", b"mdl", &mut short), None);
        assert_eq!(normalize_override_key(b"a", b"\0mdl", &mut fit), None);

        // SHA-1 validator rejects 39, 41, NUL, and non-hex ASCII boundaries ('/', ':', '@', 'G', '`', 'g').
        assert!(!is_valid_sha1_hex(&[b'0'; 39]));
        assert!(!is_valid_sha1_hex(&[b'0'; 41]));
        for bad in [b'/', b':', b'@', b'G', b'`', b'g', 0u8, 0x80u8] {
            let mut s = [b'a'; 40];
            s[20] = bad;
            assert!(!is_valid_sha1_hex(&s), "bad byte={bad:#x}");
        }
    }

    #[test]
    fn encap_read_integer_boundaries_and_overflow_rejection() {
        assert_eq!(validate_encap_read(0, 0, 0, 0), Some((0, 0)));
        assert_eq!(validate_encap_read(0, 0, 0, u32::MAX), Some((0, 0)));
        assert_eq!(validate_encap_read(0, 0, 1, 1), None);
        assert_eq!(validate_encap_read(0, 1, 0, 0), None);
        assert_eq!(
            validate_encap_read(
                u64::from(u32::MAX) + u64::from(u32::MAX),
                u32::MAX,
                u32::MAX,
                MAX_ENCAP_READ_BYTES as u32
            ),
            Some((u64::from(u32::MAX), MAX_ENCAP_READ_BYTES))
        );
        assert_eq!(
            validate_encap_read(
                u64::from(u32::MAX) + u64::from(u32::MAX) - 1,
                u32::MAX,
                u32::MAX,
                1
            ),
            None
        );
        assert_eq!(
            validate_encap_read(
                u64::MAX,
                0,
                MAX_ENCAP_READ_BYTES as u32,
                MAX_ENCAP_READ_BYTES as u32
            ),
            Some((0, MAX_ENCAP_READ_BYTES))
        );
        assert_eq!(
            validate_encap_read(
                u64::MAX,
                0,
                (MAX_ENCAP_READ_BYTES as u32) + 1,
                (MAX_ENCAP_READ_BYTES as u32) + 1
            ),
            None
        );
        assert_eq!(
            validate_encap_read(
                u64::MAX,
                i32::MAX as u32,
                i32::MAX as u32,
                1
            ),
            Some((i32::MAX as u64, 1))
        );
    }

    #[test]
    fn parse_nw_compressed_header_zlib_subheader_and_all_error_boundaries() {
        // Zlib truncated subheader (0..=3 extra bytes after 16-byte common header).
        for sub_len in 0..4usize {
            let buf = build_header(NSYC_MAGIC, 3, NW_ALGO_ZLIB, 64, &vec![1u8; sub_len]);
            assert_eq!(
                parse_nw_compressed_header(&buf, NSYC_MAGIC, MAX_DECOMPRESSED_BYTES),
                Err(NwCompressedErr::TruncatedZlibSubheader)
            );
        }
        // Zlib unsupported subheader versions (0 and 2).
        for bad_ver in [0u32, 2u32, u32::MAX] {
            let mut tail = Vec::new();
            tail.extend_from_slice(&bad_ver.to_le_bytes());
            tail.extend_from_slice(&[0x78, 0x9C]);
            let buf = build_header(XRES_MAGIC, 3, NW_ALGO_ZLIB, 64, &tail);
            assert_eq!(
                parse_nw_compressed_header(&buf, XRES_MAGIC, MAX_DECOMPRESSED_BYTES),
                Err(NwCompressedErr::UnsupportedZlibSubheader)
            );
        }
        // Zlib valid subheader but empty payload.
        let empty_zlib = build_header(NSYC_MAGIC, 3, NW_ALGO_ZLIB, 64, &1u32.to_le_bytes());
        assert_eq!(
            parse_nw_compressed_header(&empty_zlib, NSYC_MAGIC, MAX_DECOMPRESSED_BYTES),
            Err(NwCompressedErr::EmptyPayload)
        );
        // None empty payload & excess payload length mismatch.
        let empty_raw = build_header(NSYC_MAGIC, 3, NW_ALGO_NONE, 4, &[]);
        assert_eq!(
            parse_nw_compressed_header(&empty_raw, NSYC_MAGIC, MAX_DECOMPRESSED_BYTES),
            Err(NwCompressedErr::EmptyPayload)
        );
        let extra_raw = build_header(NSYC_MAGIC, 3, NW_ALGO_NONE, 4, b"12345");
        assert_eq!(
            parse_nw_compressed_header(&extra_raw, NSYC_MAGIC, MAX_DECOMPRESSED_BYTES),
            Err(NwCompressedErr::RawLengthMismatch)
        );
        // Zstd bad subheader version (0 and 2) with dict_id == 0.
        for bad_zver in [0u32, 2u32] {
            let mut tail = Vec::new();
            tail.extend_from_slice(&bad_zver.to_le_bytes());
            tail.extend_from_slice(&0u32.to_le_bytes());
            tail.push(0x28);
            let buf = build_header(NSYC_MAGIC, 3, NW_ALGO_ZSTD, 32, &tail);
            assert_eq!(
                parse_nw_compressed_header(&buf, NSYC_MAGIC, MAX_DECOMPRESSED_BYTES),
                Err(NwCompressedErr::UnsupportedZstdSubheader)
            );
        }
        // Exact `MAX_DECOMPRESSED_BYTES` accepted even when caller passes `u32::MAX`,
        // while `MAX_DECOMPRESSED_BYTES + 1` is always rejected.
        let ztail = [1, 0, 0, 0, 0, 0, 0, 0, 0x28];
        let at_cap = build_header(NSYC_MAGIC, 3, NW_ALGO_ZSTD, MAX_DECOMPRESSED_BYTES, &ztail);
        let ok = parse_nw_compressed_header(&at_cap, NSYC_MAGIC, u32::MAX).unwrap();
        assert_eq!(ok.uncompressed_size, MAX_DECOMPRESSED_BYTES);
        assert_eq!(ok.payload_offset, 24);
        assert_eq!(ok.payload_len, 1);

        let over_cap = build_header(
            NSYC_MAGIC,
            3,
            NW_ALGO_ZSTD,
            MAX_DECOMPRESSED_BYTES + 1,
            &ztail,
        );
        assert_eq!(
            parse_nw_compressed_header(&over_cap, NSYC_MAGIC, u32::MAX),
            Err(NwCompressedErr::ZeroOrOversizedOutput)
        );
        // `max_uncompressed == 0` rejects every output size.
        let small_valid = build_header(NSYC_MAGIC, 3, NW_ALGO_ZSTD, 1, &ztail);
        assert_eq!(
            parse_nw_compressed_header(&small_valid, NSYC_MAGIC, 0),
            Err(NwCompressedErr::ZeroOrOversizedOutput)
        );
    }

    /// Independent LSB-first bit-by-bit reflected IEEE-802.3 CRC-32 shift register
    /// (zero lookup tables, zero calls to `crc32_byte_poly`).
    fn independent_reflected_crc32(init: u32, bytes: &[u8]) -> u32 {
        let mut crc = init;
        for &b in bytes {
            crc ^= b as u32;
            for _ in 0..8 {
                let lsb = crc & 1;
                crc >>= 1;
                if lsb != 0 {
                    crc ^= 0xEDB8_8320;
                }
            }
        }
        crc
    }

    #[test]
    fn keytable_crc32_multi_byte_golden_vectors_against_standard_reflected_crc32() {
        // First anchor our independent shift-register oracle against the canonical IEEE-802.3
        // CRC-32 check value ("123456789" -> 0xCBF43926 with init/xorout = 0xFFFF_FFFF).
        assert_eq!(
            independent_reflected_crc32(0xFFFF_FFFF, b"123456789") ^ 0xFFFF_FFFF,
            0xCBF4_3926
        );

        // Algebraically derived multi-byte golden chain with res_type = 0 (uninverted CRC-32):
        // [0x80] -> 7 zero shifts + 1 XOR = 0xEDB8_8320
        // [0x80, 0x20] -> low byte 0x20 cancels 0x20, 8 zero shifts = 0x00ED_B883
        // [0x80, 0x20, 0x83] -> 0x0000_EDB8
        // [0x80, 0x20, 0x83, 0xB8] -> 0x0000_00ED
        // [0x80, 0x20, 0x83, 0xB8, 0xED] -> 0x0000_0000
        // [0x80, 0x20, 0x83, 0xB8, 0xED, 0x80] -> 0xEDB8_8320
        let golden_chain: &[(&[u8], u32)] = &[
            (&[0x80], 0xEDB8_8320),
            (&[0x80, 0x20], 0x00ED_B883),
            (&[0x80, 0x20, 0x83], 0x0000_EDB8),
            (&[0x80, 0x20, 0x83, 0xB8], 0x0000_00ED),
            (&[0x80, 0x20, 0x83, 0xB8, 0xED], 0x0000_0000),
            (&[0x80, 0x20, 0x83, 0xB8, 0xED, 0x80], 0xEDB8_8320),
            (&[0x40], 0x76DC_4190),
            (&[0x40, 0x90], 0x0076_DC41),
        ];
        for &(input, expected_crc) in golden_chain {
            assert_eq!(independent_reflected_crc32(0, input), expected_crc);
            assert_eq!(
                keytable_crc32_hash(input, 0, u32::MAX),
                Some(expected_crc % u32::MAX),
                "golden chain mismatch for {input:x?}"
            );
        }

        // Multi-byte ASCII vectors with res_type = 0 verified against independent shift register.
        let ascii_vectors: &[&[u8]] = &[
            b"123456789",
            b"nw_default01",
            b"PLC_Torch01",
            b"0123456789abcdef",
            b"C_DRAGON_RED",
            b"a",
            b"ab",
            b"abc",
        ];
        for &raw in ascii_vectors {
            let lowered: Vec<u8> = raw
                .iter()
                .take(16)
                .take_while(|&&b| b != 0)
                .map(|b| b.to_ascii_lowercase())
                .collect();
            let expected_crc = independent_reflected_crc32(0, &lowered);
            assert_eq!(
                keytable_crc32_hash(raw, 0, u32::MAX),
                Some(expected_crc % u32::MAX),
                "multi-byte res_type=0 mismatch for {raw:?}"
            );
            for &cap in &[1u32, 17, 1021, 65521] {
                assert_eq!(
                    keytable_crc32_hash(raw, 0, cap),
                    Some(expected_crc % cap)
                );
            }
        }
    }

    #[test]
    fn next_pow2_capacity_boundary_matrix() {
        let matrix: &[(usize, usize)] = &[
            (0, MIN_INDEX_CAPACITY),
            (1, MIN_INDEX_CAPACITY),
            (15, MIN_INDEX_CAPACITY),
            (16, MIN_INDEX_CAPACITY),
            (17, 32),
            (32, 32),
            (33, 64),
            (1 << 21, 1 << 21),
            ((1 << 21) + 1, 1 << 22),
            (1 << 22, 1 << 22),
            ((1 << 22) + 1, 1 << 22),
            (usize::MAX, MAX_INDEX_CAPACITY),
        ];
        for &(input, expected) in matrix {
            let got = next_pow2_capacity(input);
            assert_eq!(got, expected, "next_pow2_capacity({input})");
            assert!(got.is_power_of_two());
            assert!(got >= MIN_INDEX_CAPACITY && got <= MAX_INDEX_CAPACITY);
        }
    }

    #[test]
    fn insert_no_grow_to_cap_minus_one_and_shadowed_duplicate_no_grow_at_75_percent() {
        // 1. Fill a 16-slot table all the way to `cap - 1 = 15` via `insert_no_grow`.
        let mut exact = ResManFlatIndex::with_capacity_and_epoch(16, 1);
        assert_eq!(exact.capacity(), 16);
        let mut keys = Vec::new();
        for i in 0..15u32 {
            let name = [b'k', b'_', b'a' + (i as u8)];
            let k = pack_resref(&name, 2002);
            let e = ResIndexEntry {
                table_ptr: 0x1000,
                entry_ptr: 0x2000 + (i as usize) * 0x40,
                priority_rank: 10,
            };
            assert!(exact.insert_no_grow(k, e));
            keys.push((k, e));
        }
        assert_eq!(exact.len(), 15);
        assert_eq!(exact.capacity(), 16);
        for &(k, e) in &keys {
            assert_eq!(exact.lookup(k), Some(e));
        }
        assert_eq!(exact.lookup(pack_resref(b"absent", 2002)), None);

        // 2. Shadowed duplicates and priority upgrades at >= 75% load MUST NOT grow the table!
        let mut tbl = ResManFlatIndex::with_capacity_and_epoch(16, 2);
        assert_eq!(tbl.capacity(), 16);
        for i in 0..12u32 {
            // 12 / 16 == 75% load factor!
            let k = pack_resref(&[b'd', b'_', b'a' + (i as u8)], 3);
            let e = ResIndexEntry {
                table_ptr: 0x1000,
                entry_ptr: 0x3000 + (i as usize) * 0x10,
                priority_rank: 5,
            };
            assert_eq!(tbl.insert_checked(k, e), InsertOutcome::Inserted);
        }
        assert_eq!(tbl.len(), 12);
        assert_eq!(tbl.capacity(), 16);

        // Re-inserting all 12 keys with equal or worse rank returns Shadowed and keeps cap == 16!
        for i in 0..12u32 {
            let k = pack_resref(&[b'd', b'_', b'a' + (i as u8)], 3);
            let same = ResIndexEntry {
                table_ptr: 0x9000,
                entry_ptr: 0x9999,
                priority_rank: 5,
            };
            let worse = ResIndexEntry {
                table_ptr: 0x9000,
                entry_ptr: 0x9999,
                priority_rank: 99,
            };
            assert_eq!(tbl.insert_checked(k, same), InsertOutcome::Shadowed);
            assert_eq!(tbl.insert_checked(k, worse), InsertOutcome::Shadowed);
            assert!(!tbl.insert(k, worse));
            assert_eq!(tbl.capacity(), 16, "shadowed duplicate triggered premature grow!");
        }
        assert_eq!(tbl.len(), 12);

        // Upgrading an existing key at 75% load returns Upgraded and STILL keeps cap == 16!
        let up_key = pack_resref(b"d_a", 3);
        let better = ResIndexEntry {
            table_ptr: 0x0100,
            entry_ptr: 0x0200,
            priority_rank: 1,
        };
        assert_eq!(tbl.insert_checked(up_key, better), InsertOutcome::Upgraded);
        assert_eq!(tbl.capacity(), 16, "in-place upgrade triggered premature grow!");
        assert_eq!(tbl.len(), 12);
        assert_eq!(tbl.lookup(up_key), Some(better));

        // Inserting a genuinely new 13th key at 75% load now grows 16 -> 32!
        let fresh_key = pack_resref(b"fresh_13", 3);
        let fresh_entry = ResIndexEntry {
            table_ptr: 0x5000,
            entry_ptr: 0x6000,
            priority_rank: 4,
        };
        assert_eq!(tbl.insert_checked(fresh_key, fresh_entry), InsertOutcome::Inserted);
        assert_eq!(tbl.capacity(), 32);
        assert_eq!(tbl.len(), 13);
        assert_eq!(tbl.lookup(fresh_key), Some(fresh_entry));
        assert_eq!(tbl.lookup(up_key), Some(better));
    }

    #[test]
    fn insert_checked_distinguishes_table_full_from_shadowed_and_upgraded() {
        // Test saturated MAX_INDEX_CAPACITY boundary (skip the 192 MiB Vec under Miri).
        #[cfg(not(miri))]
        {
            let mut full = ResManFlatIndex::with_capacity_and_epoch(MAX_INDEX_CAPACITY, 5);
            assert_eq!(full.capacity(), MAX_INDEX_CAPACITY);

            let k1 = pack_resref(b"sat_existing", 2002);
            let e1 = ResIndexEntry {
                table_ptr: 0x1000,
                entry_ptr: 0x2000,
                priority_rank: 10,
            };
            assert_eq!(full.insert_checked(k1, e1), InsertOutcome::Inserted);

            // Pick a distinct key whose home slot differs from k1 so its probe hits an empty slot.
            let mut k2 = pack_resref(b"sat_new_0", 2002);
            let h1 = hash_res_key(k1, full.mask);
            let mut n = 1u8;
            while hash_res_key(k2, full.mask) == h1 {
                k2 = pack_resref(&[b's', b'a', b't', b'_', b'0' + n], 2002);
                n += 1;
            }

            // Simulate a full table (`len == MAX_INDEX_CAPACITY - 1`).
            full.len = MAX_INDEX_CAPACITY - 1;

            // Existing key still returns Shadowed / Upgraded cleanly.
            let worse = ResIndexEntry { priority_rank: 20, ..e1 };
            assert_eq!(full.insert_checked(k1, worse), InsertOutcome::Shadowed);
            assert_eq!(full.len(), MAX_INDEX_CAPACITY - 1);

            let better = ResIndexEntry {
                table_ptr: 0x0500,
                entry_ptr: 0x0600,
                priority_rank: 2,
            };
            assert_eq!(full.insert_checked(k1, better), InsertOutcome::Upgraded);
            assert_eq!(full.lookup(k1), Some(better));
            assert_eq!(full.len(), MAX_INDEX_CAPACITY - 1);

            // Absent key returns TableFull (distinct from Shadowed!) without mutating table.
            let e2 = ResIndexEntry {
                table_ptr: 0x7000,
                entry_ptr: 0x8000,
                priority_rank: 0,
            };
            assert_eq!(full.insert_checked(k2, e2), InsertOutcome::TableFull);
            assert_eq!(full.lookup(k2), None);
            assert_eq!(full.len(), MAX_INDEX_CAPACITY - 1);
        }
    }

    #[test]
    fn normalize_override_key_none_leaves_out_unchanged_and_preserves_tail() {
        let sentinel = [0xA5u8; 32];
        let mut out = sentinel;

        // Every None path must leave `out` byte-for-byte unchanged.
        assert_eq!(normalize_override_key(b"", b"mdl", &mut out), None);
        assert_eq!(out, sentinel);
        assert_eq!(normalize_override_key(b"\0abc", b"mdl", &mut out), None);
        assert_eq!(out, sentinel);
        assert_eq!(normalize_override_key(b"abc", b"", &mut out), None);
        assert_eq!(out, sentinel);
        assert_eq!(normalize_override_key(b"abc", b"\0mdl", &mut out), None);
        assert_eq!(out, sentinel);

        let mut short = [0x5Au8; 6];
        assert_eq!(normalize_override_key(b"abc", b"mdl", &mut short), None);
        assert_eq!(short, [0x5Au8; 6]);
        let mut empty_out: [u8; 0] = [];
        assert_eq!(normalize_override_key(b"a", b"b", &mut empty_out), None);

        // Some(n) writes exact lowercased bytes to 0..n and leaves n.. untouched.
        let mut buf = [0xC3u8; 20];
        let n = normalize_override_key(b"AbC_1\0TAIL", b"MdL\0EXT", &mut buf).unwrap();
        assert_eq!(n, 9);
        assert_eq!(&buf[..n], b"abc_1.mdl");
        assert!(buf[n..].iter().all(|&b| b == 0xC3));
    }
}
