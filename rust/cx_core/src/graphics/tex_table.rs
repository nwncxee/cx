extern crate alloc;

use alloc::vec;
use alloc::vec::Vec;

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
#[cfg(not(miri))]
pub const MAX_SLOTS: usize = 16384; // slot 0 reserved null
/// Miri goes over all the lent memory at every read of it: at full size one test took minutes.
#[cfg(miri)]
pub const MAX_SLOTS: usize = 512;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const HASH_SIZE: usize = 65536;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const HASH_MASK: usize = 65535;
pub const INDEX_BITS: u32 = 20;
pub const INDEX_MASK: u32 = (1u32 << INDEX_BITS) - 1;
pub const GEN_MASK: u32 = 0xFFF;
pub const CELL_MASK: u64 = 0xFFFF;
pub const MAX_CELLS: u32 = 65536;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STATE_FREE: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STATE_LOADING: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STATE_RESIDENT: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STATE_FAILED: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STATE_IDLE: u8 = 4;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PEND_NONE: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PEND_WAITING: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PEND_FLIGHT: u8 = 2;

/// Outcome of `TexTable::acquire_hit`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AcquireHitOutcome {
    pub tex_id: u32,
    pub offer: u8,
    pub need_remint: u8,
    pub serial_bumped: u8,
    pub resurrected: u8,
}

/// Outcome of `TexTable::acquire_new`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AcquireNewOutcome {
    pub tex_id: u32,
    pub slot: i32,
    pub ok: u8,
}

/// Outcome of `TexTable::release`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReleaseOutcome {
    pub valid: u8,
    pub retired: u8,
    pub became_idle: u8,
    pub drop_handle: u8,
    pub drop_name: u8,
    pub slot: i32,
}

/// Outcome of `TexTable::land`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LandOutcome {
    pub accepted: u8,
    pub reject_dup: u8,
    pub replaced_preview: u8,
    pub drop_old_handle: u8,
    pub became_resident: u8,
    pub slot: i32,
}

/// Outcome of `TexTable::land_preview`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PreviewOutcome {
    pub accepted: u8,
    pub drop_new_handle: u8,
    pub drop_new_name: u8,
    pub kept_handle: u8,
    pub slot: i32,
}

/// Outcome of `TexTable::fail`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FailOutcome {
    pub valid: u8,
    pub retired: u8,
    pub drop_handle: u8,
    pub drop_name: u8,
}

/// Outcome of `TexTable::retire`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RetireOutcome {
    pub retired: u8,
    pub drop_handle: u8,
    pub drop_name: u8,
}

/// Outcome of `TexTable::reset_slot`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResetOutcome {
    pub retired: u8,
    pub reloaded: u8,
    pub drop_handle: u8,
    pub drop_name: u8,
    pub enqueue_waiting: u8,
}

/// Outcome of `TexTable::context_lost_slot`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ContextLostOutcome {
    pub touched: u8,
    pub retired: u8,
    pub reloaded: u8,
}

/// ASCII lowercase fold for a single byte, using unsigned arithmetic so digits `'0'..'9'` are never touched.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        (b'A' <= b && b <= b'Z') ==> r == b + 32,
        !(b'A' <= b && b <= b'Z') ==> r == b,
        (b'0' <= b && b <= b'9') ==> r == b,
))]
pub fn ascii_lower(b: u8) -> u8 {
    if b >= b'A' && b <= b'Z' {
        b + 32
    } else {
        b
    }
}

/// Pack `(slot, gen)` into a `TexId` (`low 20 bits = slot`, `high 12 bits = gen & 0xFFF`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        slot < 16384,
    ensures
        (r & 0xFFFFFu32) == slot as u32,
        (r >> 20) == (gen_val & 0xFFFu32),
        gen_val <= 4095 ==> (r >> 20) == gen_val,
        slot > 0 ==> r != 0,
))]
pub fn make_tex_id(slot: usize, gen_val: u32) -> u32 {
    let idx: u32 = slot as u32;
    let g: u32 = (gen_val & 0xFFFu32) << 20u32;
    let r: u32 = g | idx;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((r & 0xFFFFFu32) == idx) by (bit_vector)
            requires idx < 16384u32, g == ((gen_val & 0xFFFu32) << 20u32), r == (g | idx);
        assert((r >> 20u32) == (gen_val & 0xFFFu32)) by (bit_vector)
            requires idx < 16384u32, g == ((gen_val & 0xFFFu32) << 20u32), r == (g | idx);
        assert(gen_val <= 4095u32 ==> (r >> 20u32) == gen_val) by (bit_vector)
            requires idx < 16384u32, g == ((gen_val & 0xFFFu32) << 20u32), r == (g | idx);
        assert(idx > 0u32 ==> r != 0u32) by (bit_vector)
            requires idx < 16384u32, g == ((gen_val & 0xFFFu32) << 20u32), r == (g | idx);
    }
    r
}

/// The last generation a slot can have.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LAST_GEN: u32 = 4095;

/// Next non-zero 12-bit generation (`1..=4095`), strictly different from `g & 0xFFF`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        g <= 4095,
    ensures
        1 <= r <= 4095,
        r != g,
        (r & 0xFFFu32) == r,
))]
pub fn next_gen(g: u32) -> u32 {
    let g1: u32 = g + 1u32;
    let n: u32 = g1 & 0xFFFu32;
    let r: u32 = if n == 0 { 1 } else { n };
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(1u32 <= r && r <= 4095u32 && r != g && (r & 0xFFFu32) == r) by (bit_vector)
            requires g <= 4095u32, g1 == add(g, 1u32), n == (g1 & 0xFFFu32), r == if n == 0u32 { 1u32 } else { n };
    }
    r
}

/// FNV-1a 64-bit hash over lower-cased UTF-16 code units (`char`s), with `cell` in the low 16 bits.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        (r & 0xFFFFu64) == ((cell as u32 as u64) & 0xFFFFu64),
))]
pub fn key_of_utf16(chars: &[u16], cell: i32) -> u64 {
    let mut h: u64 = 0xCBF2_9CE4_8422_2325u64;
    let n = chars.len();
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([i <= n, n == chars@.len()]);
            verus_builtin::decreases(n - i);
        });
        let mut c = chars[i] as u32;
        if c >= 65 && c <= 90 {
            c += 32;
        }
        h = (h ^ (c as u64)).wrapping_mul(0x0000_0100_0000_01B3u64);
        i += 1;
    }
    let lo = (cell as u32 as u64) & 0xFFFFu64;
    let hi = h & !0xFFFFu64;
    let out = hi | lo;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((out & 0xFFFFu64) == lo) by (bit_vector)
            requires lo == ((cell as u32 as u64) & 0xFFFFu64), hi == (h & !0xFFFFu64), out == (hi | lo);
    }
    out
}

/// Initial hash bucket for a 64-bit key (`(key ^ (key >> 32)) & 0xFFFF`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r < 65536,
))]
pub fn hash_bucket(key: u64) -> usize {
    let b = ((key ^ (key >> 32u64)) & 0xFFFFu64) as usize;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(((key ^ (key >> 32u64)) & 0xFFFFu64) < 65536u64) by (bit_vector);
    }
    b
}

/// Take a slot out of bucket `bucket`. It leaves a tombstone, since a search for another key may pass through; but where
/// the next bucket is empty no search goes on, so the whole run of tombstones that ends here is empty again.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    requires
        old(hash)@.len() == 65536,
        bucket < 65536,
    ensures
        final(hash)@.len() == 65536,
        final(hash)@[bucket as int] == 0 || final(hash)@[bucket as int] == -1,
        forall|k: int| 0 <= k < 65536 && k != bucket ==> (
            #[trigger] final(hash)@[k] == old(hash)@[k]
            || (old(hash)@[k] == -1 && final(hash)@[k] == 0)
        ),
))]
fn clear_bucket(hash: &mut Vec<i32>, bucket: usize) {
    let next = if bucket + 1 == HASH_SIZE { 0 } else { bucket + 1 };
    if hash[next] != 0 {
        hash[bucket] = -1;
        return;
    }
    hash[bucket] = 0;
    let mut b = if bucket == 0 { HASH_SIZE - 1 } else { bucket - 1 };
    let mut left = HASH_SIZE;
    while left > 0 && hash[b] == -1 {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                b < 65536,
                bucket < 65536,
                hash@.len() == 65536,
                old(hash)@.len() == 65536,
                hash@[bucket as int] == 0,
                forall|k: int| 0 <= k < 65536 && k != bucket ==> (
                    #[trigger] hash@[k] == old(hash)@[k] || (old(hash)@[k] == -1 && hash@[k] == 0)
                ),
            ]);
            verus_builtin::decreases(left);
        });
        hash[b] = 0;
        b = if b == 0 { HASH_SIZE - 1 } else { b - 1 };
        left -= 1;
    }
}

/// Doubly-linked O(1) Idle LRU over slot indices `1..MAX_SLOTS`.
#[derive(Clone, Debug)]
pub struct IdleLru {
    pub prev: Vec<i32>,
    pub next: Vec<i32>,
    pub in_list: Vec<bool>,
    pub head: i32,
    pub tail: i32,
}

/// Verified core slot table & lifecycle state machine for `TexRegistry`.
#[derive(Clone, Debug)]
pub struct TexTable {
    pub state: Vec<u8>,
    pub slot_gen: Vec<u32>,
    pub refs: Vec<i32>,
    pub bytes: Vec<i64>,
    pub has_name: Vec<bool>,
    pub has_handle: Vec<bool>,
    pub preview: Vec<bool>,
    pub detached: Vec<bool>,
    pub pend: Vec<u8>,
    pub image_revision: Vec<u32>,
    pub retry_at: Vec<i64>,
    pub key: Vec<u64>,
    pub cell: Vec<i32>,
    pub slot_bucket: Vec<i32>,
    pub hash: Vec<i32>,
    pub free_list: Vec<usize>,
    pub in_free: Vec<bool>,
    pub idle: IdleLru,
    pub high: usize,
    pub live: usize,
    pub resident_bytes: i64,
    pub idle_bytes: i64,
    pub peak_bytes: i64,
    pub table_serial: i32,
}

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExAcquireHitOutcome(AcquireHitOutcome);
    #[verifier::external_type_specification]
    pub struct ExAcquireNewOutcome(AcquireNewOutcome);
    #[verifier::external_type_specification]
    pub struct ExReleaseOutcome(ReleaseOutcome);
    #[verifier::external_type_specification]
    pub struct ExLandOutcome(LandOutcome);
    #[verifier::external_type_specification]
    pub struct ExPreviewOutcome(PreviewOutcome);
    #[verifier::external_type_specification]
    pub struct ExFailOutcome(FailOutcome);
    #[verifier::external_type_specification]
    pub struct ExRetireOutcome(RetireOutcome);
    #[verifier::external_type_specification]
    pub struct ExResetOutcome(ResetOutcome);
    #[verifier::external_type_specification]
    pub struct ExContextLostOutcome(ContextLostOutcome);
    #[verifier::external_type_specification]
    pub struct ExIdleLru(IdleLru);
    #[verifier::external_type_specification]
    pub struct ExTexTable(TexTable);

    pub spec const SPEC_MAX_SLOTS: int = 16384;
    pub spec const SPEC_HASH_SIZE: int = 65536;

    pub open spec fn lru_matches_seq(lru: &IdleLru, seq: Seq<int>, pos: Map<int, int>) -> bool {
        &&& lru.prev@.len() == SPEC_MAX_SLOTS
        &&& lru.next@.len() == SPEC_MAX_SLOTS
        &&& lru.in_list@.len() == SPEC_MAX_SLOTS
        &&& (seq.len() == 0 ==> lru.head == -1 && lru.tail == -1)
        &&& (seq.len() > 0 ==> lru.head == seq[0] && lru.tail == seq[seq.len() - 1])
        &&& forall|k: int| 0 <= k < seq.len() ==> {
            let s = #[trigger] seq[k];
            &&& 1 <= s < SPEC_MAX_SLOTS
            &&& lru.in_list@[s]
            &&& pos.dom().contains(s)
            &&& pos[s] == k
        }
        &&& forall|s: int| 0 <= s < SPEC_MAX_SLOTS && #[trigger] lru.in_list@[s] ==> {
            &&& pos.dom().contains(s)
            &&& 0 <= pos[s] < seq.len()
            &&& seq[pos[s]] == s
        }
        &&& forall|s: int| 0 <= s < SPEC_MAX_SLOTS && !#[trigger] lru.in_list@[s] ==>
            lru.prev@[s] == -1 && lru.next@[s] == -1
        &&& lru_links_wf(lru, seq)
    }

    #[verifier::opaque]
    pub open spec fn lru_links_wf(lru: &IdleLru, seq: Seq<int>) -> bool {
        forall|k: int| 0 <= k < seq.len() ==> {
            let s = #[trigger] seq[k];
            &&& lru.prev@[s] == (if k == 0 { -1int } else { seq[k - 1] })
            &&& lru.next@[s] == (if k == seq.len() - 1 { -1int } else { seq[k + 1] })
        }
    }

    pub proof fn lemma_lru_links_at(lru: &IdleLru, seq: Seq<int>, k: int)
        requires
            lru_links_wf(lru, seq),
            0 <= k < seq.len(),
        ensures
            lru.prev@[seq[k]] == (if k == 0 { -1int } else { seq[k - 1] }),
            lru.next@[seq[k]] == (if k == seq.len() - 1 { -1int } else { seq[k + 1] }),
    {
        reveal(lru_links_wf);
    }

    #[verifier::opaque]
    pub open spec fn lru_wf(lru: &IdleLru) -> bool {
        &&& lru.prev@.len() == SPEC_MAX_SLOTS
        &&& lru.next@.len() == SPEC_MAX_SLOTS
        &&& lru.in_list@.len() == SPEC_MAX_SLOTS
        &&& exists|seq: Seq<int>, pos: Map<int, int>| lru_matches_seq(lru, seq, pos)
    }

    pub proof fn lemma_lru_head_in_list(lru: &IdleLru)
        requires
            lru_wf(lru),
            lru.head >= 0,
        ensures
            1 <= lru.head < SPEC_MAX_SLOTS,
            lru.in_list@[lru.head as int],
    {
        reveal(lru_wf);
        let (seq, pos) = choose|seq: Seq<int>, pos: Map<int, int>| lru_matches_seq(lru, seq, pos);
        assert(seq.len() > 0);
        let s0 = seq[0];
        assert(s0 == lru.head as int);
        assert(lru.in_list@[s0]);
    }

    pub proof fn lemma_lru_empty_iff(lru: &IdleLru, s: int)
        requires
            lru_wf(lru),
            0 <= s < SPEC_MAX_SLOTS,
            lru.in_list@[s],
        ensures
            lru.head >= 1,
            lru.tail >= 1,
    {
        reveal(lru_wf);
        let (seq, pos) = choose|seq: Seq<int>, pos: Map<int, int>| lru_matches_seq(lru, seq, pos);
        assert(0 <= pos[s] < seq.len());
        assert(seq.len() > 0);
        let s0 = seq[0];
        let sl = seq[seq.len() - 1];
        assert(1 <= s0 < SPEC_MAX_SLOTS);
        assert(1 <= sl < SPEC_MAX_SLOTS);
    }

    /// Slot `s` satisfies all per-slot lifecycle invariants.
    pub open spec fn slot_wf(t: &TexTable, s: int) -> bool {
        &&& t.slot_gen@[s] <= 4095
        &&& t.refs@[s] >= 0
        &&& t.bytes@[s] >= 0
        &&& t.state@[s] <= 4
        &&& t.pend@[s] <= 2
        &&& (s == 0 ==> t.state@[0] == 0 && !t.in_free@[0] && !t.idle.in_list@[0] && t.slot_bucket@[0] == -1 && t.bytes@[0] == 0)
        &&& (s >= t.high as int ==> t.state@[s] == 0 && !t.in_free@[s])
        &&& (1 <= s < t.high as int ==> (t.in_free@[s] ==> t.state@[s] == 0))
        &&& (t.state@[s] == 0 ==> (
            t.refs@[s] == 0
            && !t.idle.in_list@[s]
            && t.bytes@[s] == 0
            && !t.has_name@[s]
            && !t.has_handle@[s]
            && !t.preview@[s]
            && !t.detached@[s]
            && t.pend@[s] == 0
            && t.slot_bucket@[s] == -1
        ))
        &&& (t.state@[s] == 4 ==> (
            t.refs@[s] == 0
            && t.idle.in_list@[s]
            && !t.detached@[s]
            && !t.has_handle@[s]
        ))
        &&& (t.state@[s] == 2 ==> (
            t.refs@[s] > 0
            && !t.idle.in_list@[s]
            && t.has_name@[s]
            && !t.preview@[s]
        ))
        &&& (t.state@[s] == 1 ==> (
            t.refs@[s] > 0
            && !t.idle.in_list@[s]
        ))
        &&& (t.state@[s] == 3 ==> (
            t.refs@[s] > 0
            && !t.idle.in_list@[s]
        ))
        &&& (t.detached@[s] ==> (
            t.state@[s] != 0
            && t.state@[s] != 4
            && t.slot_bucket@[s] == -1
        ))
        &&& (t.state@[s] != 0 && !t.detached@[s] ==> (
            0 <= t.slot_bucket@[s] < SPEC_HASH_SIZE
            && t.hash@[t.slot_bucket@[s] as int] == s
        ))
        &&& (t.slot_bucket@[s] != -1 ==> (
            0 <= t.slot_bucket@[s] < SPEC_HASH_SIZE
            && t.state@[s] != 0
            && !t.detached@[s]
            && t.hash@[t.slot_bucket@[s] as int] == s
        ))
    }

    pub open spec fn free_list_slots_wf(t: &TexTable) -> bool {
        &&& forall|k: int| 0 <= k < t.free_list@.len() ==> (
            1 <= t.free_list@[k] < t.high as int
            && t.in_free@[t.free_list@[k] as int]
            && t.state@[t.free_list@[k] as int] == 0
        )
        &&& forall|k1: int, k2: int| 0 <= k1 < k2 < t.free_list@.len() ==>
            t.free_list@[k1] != t.free_list@[k2]
    }

    pub open spec fn hash_table_wf(t: &TexTable) -> bool {
        &&& t.hash@.len() == SPEC_HASH_SIZE
        &&& forall|b: int| 0 <= b < SPEC_HASH_SIZE ==> (
            t.hash@[b] == -1
            || t.hash@[b] == 0
            || (1 <= t.hash@[b] < t.high as int
                && t.state@[t.hash@[b] as int] != 0
                && !t.detached@[t.hash@[b] as int]
                && t.slot_bucket@[t.hash@[b] as int] == b)
        )
    }

    pub open spec fn count_live_in(state: Seq<u8>, lo: int, hi: int) -> int
        decreases hi - lo,
    {
        if hi <= lo {
            0
        } else {
            count_live_in(state, lo, hi - 1) + if state[hi - 1] != 0 { 1int } else { 0int }
        }
    }

    pub open spec fn sum_resident_bytes(state: Seq<u8>, bytes: Seq<i64>, hi: int) -> int
        decreases hi,
    {
        if hi <= 1 {
            0
        } else {
            sum_resident_bytes(state, bytes, hi - 1)
                + if state[hi - 1] != 0 && state[hi - 1] != 4 { bytes[hi - 1] as int } else { 0int }
        }
    }

    pub open spec fn sum_idle_bytes(state: Seq<u8>, bytes: Seq<i64>, hi: int) -> int
        decreases hi,
    {
        if hi <= 1 {
            0
        } else {
            sum_idle_bytes(state, bytes, hi - 1)
                + if state[hi - 1] == 4 { bytes[hi - 1] as int } else { 0int }
        }
    }

    pub proof fn lemma_sum_bytes_eq_prefix(
        s1: Seq<u8>, b1: Seq<i64>, s2: Seq<u8>, b2: Seq<i64>, hi: int,
    )
        requires
            1 <= hi <= s1.len(),
            hi <= b1.len(),
            hi <= s2.len(),
            hi <= b2.len(),
            forall|k: int| 1 <= k < hi ==> s1[k] == s2[k] && b1[k] == b2[k],
        ensures
            sum_resident_bytes(s1, b1, hi) == sum_resident_bytes(s2, b2, hi),
            sum_idle_bytes(s1, b1, hi) == sum_idle_bytes(s2, b2, hi),
        decreases hi,
    {
        if hi > 1 {
            lemma_sum_bytes_eq_prefix(s1, b1, s2, b2, hi - 1);
        }
    }

    pub proof fn lemma_sum_bytes_update(
        state: Seq<u8>, bytes: Seq<i64>, hi: int, s: int, new_st: u8, new_b: i64,
    )
        requires
            1 <= s < hi,
            hi <= state.len(),
            hi <= bytes.len(),
        ensures
            sum_resident_bytes(state.update(s, new_st), bytes.update(s, new_b), hi)
                == sum_resident_bytes(state, bytes, hi)
                   - (if state[s] != 0 && state[s] != 4 { bytes[s] as int } else { 0int })
                   + (if new_st != 0 && new_st != 4 { new_b as int } else { 0int }),
            sum_idle_bytes(state.update(s, new_st), bytes.update(s, new_b), hi)
                == sum_idle_bytes(state, bytes, hi)
                   - (if state[s] == 4 { bytes[s] as int } else { 0int })
                   + (if new_st == 4 { new_b as int } else { 0int }),
        decreases hi - s,
    {
        if hi - 1 > s {
            lemma_sum_bytes_update(state, bytes, hi - 1, s, new_st, new_b);
        } else {
            lemma_sum_bytes_eq_prefix(state.update(s, new_st), bytes.update(s, new_b), state, bytes, s);
        }
    }

    pub proof fn lemma_sum_bytes_elem_le(state: Seq<u8>, bytes: Seq<i64>, hi: int, s: int)
        requires
            1 <= s < hi,
            hi <= state.len(),
            hi <= bytes.len(),
            forall|k: int| 0 <= k < hi ==> bytes[k] >= 0,
        ensures
            state[s] == 4 ==> bytes[s] as int <= sum_idle_bytes(state, bytes, hi),
            state[s] != 0 && state[s] != 4 ==> bytes[s] as int <= sum_resident_bytes(state, bytes, hi),
        decreases hi - s,
    {
        if hi - 1 > s {
            lemma_sum_bytes_elem_le(state, bytes, hi - 1, s);
        } else {
            lemma_sum_bytes_nonneg(state, bytes, s);
        }
    }

    pub proof fn lemma_sum_bytes_nonneg(state: Seq<u8>, bytes: Seq<i64>, hi: int)
        requires
            1 <= hi <= state.len(),
            hi <= bytes.len(),
            forall|s: int| 0 <= s < hi ==> bytes[s] >= 0,
        ensures
            sum_resident_bytes(state, bytes, hi) >= 0,
            sum_idle_bytes(state, bytes, hi) >= 0,
        decreases hi,
    {
        if hi > 1 {
            lemma_sum_bytes_nonneg(state, bytes, hi - 1);
        }
    }

    pub proof fn lemma_sum_bytes_all_free_tail(state: Seq<u8>, bytes: Seq<i64>, mark: int, high: int)
        requires
            1 <= mark <= high,
            high <= state.len(),
            high <= bytes.len(),
            forall|s: int| mark <= s < high ==> state[s] == 0,
        ensures
            sum_resident_bytes(state, bytes, high) == sum_resident_bytes(state, bytes, mark),
            sum_idle_bytes(state, bytes, high) == sum_idle_bytes(state, bytes, mark),
        decreases high - mark,
    {
        if high > mark {
            lemma_sum_bytes_all_free_tail(state, bytes, mark, high - 1);
        }
    }

    pub proof fn lemma_count_live_eq_prefix(s1: Seq<u8>, s2: Seq<u8>, hi: int)
        requires
            1 <= hi <= s1.len(),
            hi <= s2.len(),
            forall|k: int| 1 <= k < hi ==> s1[k] == s2[k],
        ensures
            count_live_in(s1, 1, hi) == count_live_in(s2, 1, hi),
        decreases hi,
    {
        if hi > 1 {
            lemma_count_live_eq_prefix(s1, s2, hi - 1);
        }
    }

    pub proof fn lemma_count_live_pos(state: Seq<u8>, hi: int, s: int)
        requires
            1 <= s < hi,
            hi <= state.len(),
            state[s] != 0,
        ensures
            count_live_in(state, 1, hi) >= 1,
        decreases hi - s,
    {
        if hi - 1 > s {
            lemma_count_live_pos(state, hi - 1, s);
        } else {
            lemma_count_live_nonneg(state, s);
        }
    }

    pub proof fn lemma_count_live_nonneg(state: Seq<u8>, hi: int)
        requires
            1 <= hi <= state.len(),
        ensures
            count_live_in(state, 1, hi) >= 0,
        decreases hi,
    {
        if hi > 1 {
            lemma_count_live_nonneg(state, hi - 1);
        }
    }

    pub proof fn lemma_count_live_update(state: Seq<u8>, hi: int, s: int, new_st: u8)
        requires
            1 <= s < hi,
            hi <= state.len(),
        ensures
            count_live_in(state.update(s, new_st), 1, hi)
                == count_live_in(state, 1, hi)
                   - (if state[s] != 0 { 1int } else { 0int })
                   + (if new_st != 0 { 1int } else { 0int }),
        decreases hi - s,
    {
        if hi - 1 > s {
            lemma_count_live_update(state, hi - 1, s, new_st);
        } else {
            lemma_count_live_eq_prefix(state.update(s, new_st), state, s);
        }
    }

    pub proof fn lemma_count_live_all_free_tail(state: Seq<u8>, mark: int, high: int)
        requires
            1 <= mark <= high,
            high <= state.len(),
            forall|s: int| mark <= s < high ==> state[s] == 0,
        ensures
            count_live_in(state, 1, high) == count_live_in(state, 1, mark),
        decreases high - mark,
    {
        if high > mark {
            lemma_count_live_all_free_tail(state, mark, high - 1);
        }
    }

    pub open spec fn in_prefix(fl: Seq<usize>, k: int, s: usize) -> bool {
        exists|m: int| 0 <= m < k && #[trigger] fl[m] == s
    }

    pub open spec fn tex_id_valid(t: &TexTable, id: u32) -> bool {
        let idx = (id & 0xFFFFFu32) as int;
        let g = (id >> 20u32);
        1 <= idx < t.high as int && t.state@[idx] != 0 && t.slot_gen@[idx] == g
    }

    impl TexTable {
        pub open spec fn wf(&self) -> bool {
            &&& self.state@.len() == SPEC_MAX_SLOTS
            &&& self.slot_gen@.len() == SPEC_MAX_SLOTS
            &&& self.refs@.len() == SPEC_MAX_SLOTS
            &&& self.bytes@.len() == SPEC_MAX_SLOTS
            &&& self.has_name@.len() == SPEC_MAX_SLOTS
            &&& self.has_handle@.len() == SPEC_MAX_SLOTS
            &&& self.preview@.len() == SPEC_MAX_SLOTS
            &&& self.detached@.len() == SPEC_MAX_SLOTS
            &&& self.pend@.len() == SPEC_MAX_SLOTS
            &&& self.image_revision@.len() == SPEC_MAX_SLOTS
            &&& self.retry_at@.len() == SPEC_MAX_SLOTS
            &&& self.key@.len() == SPEC_MAX_SLOTS
            &&& self.cell@.len() == SPEC_MAX_SLOTS
            &&& self.slot_bucket@.len() == SPEC_MAX_SLOTS
            &&& self.in_free@.len() == SPEC_MAX_SLOTS
            &&& self.idle.in_list@.len() == SPEC_MAX_SLOTS
            &&& 1 <= self.high <= SPEC_MAX_SLOTS
            &&& lru_wf(&self.idle)
            &&& forall|s: int|
                #![trigger self.state@[s]]
                #![trigger self.slot_gen@[s]]
                #![trigger self.refs@[s]]
                #![trigger self.bytes@[s]]
                #![trigger self.has_name@[s]]
                #![trigger self.has_handle@[s]]
                #![trigger self.preview@[s]]
                #![trigger self.detached@[s]]
                #![trigger self.pend@[s]]
                #![trigger self.slot_bucket@[s]]
                #![trigger self.in_free@[s]]
                #![trigger self.idle.in_list@[s]]
                0 <= s < SPEC_MAX_SLOTS ==> slot_wf(self, s)
            &&& free_list_slots_wf(self)
            &&& hash_table_wf(self)
            &&& self.live as int == count_live_in(self.state@, 1, self.high as int)
            &&& self.live as int + self.free_list@.len() <= self.high as int - 1
            &&& self.resident_bytes >= 0
            &&& self.idle_bytes >= 0
            &&& self.resident_bytes as int + self.idle_bytes as int <= i64::MAX as int
            &&& self.resident_bytes as int == sum_resident_bytes(self.state@, self.bytes@, self.high as int)
            &&& self.idle_bytes as int == sum_idle_bytes(self.state@, self.bytes@, self.high as int)
        }
    }
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        lru_wf(&r),
        r.in_list@.len() == SPEC_MAX_SLOTS,
        r.head == -1,
        r.tail == -1,
))]
pub fn new_idle_lru() -> IdleLru {
    let lru = IdleLru {
        prev: vec![-1i32; MAX_SLOTS],
        next: vec![-1i32; MAX_SLOTS],
        in_list: vec![false; MAX_SLOTS],
        head: -1,
        tail: -1,
    };
    #[cfg(verus_keep_ghost)]
    proof! {
        reveal(lru_wf);
        reveal(lru_links_wf);
        assert(lru_matches_seq(&lru, Seq::empty(), Map::empty()));
    }
    lru
}

impl IdleLru {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn new() -> IdleLru {
        new_idle_lru()
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            lru_wf(old(self)),
            1 <= slot < SPEC_MAX_SLOTS,
            !old(self).in_list@[slot as int],
        ensures
            lru_wf(final(self)),
            final(self).in_list@.len() == SPEC_MAX_SLOTS,
            final(self).in_list@ == old(self).in_list@.update(slot as int, true),
            final(self).tail == slot as i32,
            old(self).head == -1 ==> final(self).head == slot as i32,
            old(self).head != -1 ==> final(self).head == old(self).head,
    ))]
    pub fn push_back(&mut self, slot: usize) {
        #[cfg(verus_keep_ghost)]
        proof! {
            reveal(lru_wf);
            let (seq, pos) = choose|seq: Seq<int>, pos: Map<int, int>| lru_matches_seq(old(self), seq, pos);
            if self.tail >= 0 {
                assert(seq.len() > 0);
                let last = seq[seq.len() - 1];
                assert(self.tail == last);
                assert(1 <= last < SPEC_MAX_SLOTS);
            }
        }
        let s = slot as i32;
        self.next[slot] = -1;
        self.prev[slot] = self.tail;
        if self.tail >= 0 {
            let t = self.tail as usize;
            self.next[t] = s;
        } else {
            self.head = s;
        }
        self.tail = s;
        self.in_list[slot] = true;
        #[cfg(verus_keep_ghost)]
        proof! {
            let (seq, pos) = choose|seq: Seq<int>, pos: Map<int, int>| lru_matches_seq(old(self), seq, pos);
            let seq2 = seq.push(slot as int);
            let pos2 = pos.insert(slot as int, seq.len() as int);
            assert(lru_links_wf(self, seq2)) by {
                reveal(lru_links_wf);
                assert forall|k: int| 0 <= k < seq2.len() implies {
                    let e = #[trigger] seq2[k];
                    &&& self.prev@[e] == (if k == 0 { -1int } else { seq2[k - 1] })
                    &&& self.next@[e] == (if k == seq2.len() - 1 { -1int } else { seq2[k + 1] })
                } by {
                    if k < seq.len() {
                        let e = seq[k];
                        assert(seq2[k] == e);
                        assert(old(self).in_list@[e]);
                        assert(e != slot as int);
                        if k < seq.len() - 1 {
                            assert(pos[e] == k && pos[seq[seq.len() - 1]] == seq.len() - 1);
                            assert(e != seq[seq.len() - 1]);
                        }
                    }
                }
            }
            assert(lru_matches_seq(self, seq2, pos2)) by {
                assert forall|k: int| 0 <= k < seq2.len() implies {
                    let e = #[trigger] seq2[k];
                    &&& 1 <= e < SPEC_MAX_SLOTS
                    &&& self.in_list@[e]
                    &&& pos2.dom().contains(e)
                    &&& pos2[e] == k
                } by {
                    if k < seq.len() {
                        let e = seq[k];
                        assert(seq2[k] == e && old(self).in_list@[e] && e != slot as int);
                    }
                }
            }
        }
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            lru_wf(old(self)),
            1 <= slot < SPEC_MAX_SLOTS,
            old(self).in_list@[slot as int],
        ensures
            lru_wf(final(self)),
            final(self).in_list@.len() == SPEC_MAX_SLOTS,
            final(self).in_list@ == old(self).in_list@.update(slot as int, false),
    ))]
    pub fn unlink(&mut self, slot: usize) {
        #[cfg(verus_keep_ghost)]
        proof! {
            reveal(lru_wf);
            let (seq, pos) = choose|seq: Seq<int>, pos: Map<int, int>| lru_matches_seq(old(self), seq, pos);
            let idx = pos[slot as int];
            assert(seq[idx] == slot as int);
            lemma_lru_links_at(old(self), seq, idx);
            if idx > 0 {
                let ps = seq[idx - 1];
                assert(self.prev@[slot as int] == ps);
                assert(1 <= ps < SPEC_MAX_SLOTS);
            }
            if idx + 1 < seq.len() {
                let ns = seq[idx + 1];
                assert(self.next@[slot as int] == ns);
                assert(1 <= ns < SPEC_MAX_SLOTS);
            }
        }
        let p = self.prev[slot];
        let n = self.next[slot];
        if p >= 0 {
            self.next[p as usize] = n;
        } else if self.head == slot as i32 {
            self.head = n;
        }
        if n >= 0 {
            self.prev[n as usize] = p;
        } else if self.tail == slot as i32 {
            self.tail = p;
        }
        self.prev[slot] = -1;
        self.next[slot] = -1;
        self.in_list[slot] = false;
        #[cfg(verus_keep_ghost)]
        proof! {
            lemma_lru_after_unlink(old(self), self, slot as int, p as int, n as int);
        }
    }
}

#[cfg(verus_keep_ghost)]
verus! {
    pub proof fn lemma_lru_links_after_unlink(
        old_lru: &IdleLru,
        new_lru: &IdleLru,
        seq: Seq<int>,
        idx: int,
        slot: int,
        p: int,
        n: int,
    )
        requires
            lru_links_wf(old_lru, seq),
            0 <= idx < seq.len(),
            seq[idx] == slot,
            p == (if idx == 0 { -1int } else { seq[idx - 1] }),
            n == (if idx == seq.len() - 1 { -1int } else { seq[idx + 1] }),
            forall|i: int, j: int| 0 <= i < j < seq.len() ==> #[trigger] seq[i] != #[trigger] seq[j],
            forall|k: int| 0 <= k < seq.len() ==> 1 <= #[trigger] seq[k] < SPEC_MAX_SLOTS,
            new_lru.prev@.len() == SPEC_MAX_SLOTS,
            new_lru.next@.len() == SPEC_MAX_SLOTS,
            p >= 0 ==> new_lru.next@[p] == n,
            n >= 0 ==> new_lru.prev@[n] == p,
            forall|x: int| 0 <= x < SPEC_MAX_SLOTS && x != slot && x != n ==> #[trigger] new_lru.prev@[x] == old_lru.prev@[x],
            forall|x: int| 0 <= x < SPEC_MAX_SLOTS && x != slot && x != p ==> #[trigger] new_lru.next@[x] == old_lru.next@[x],
        ensures
            lru_links_wf(new_lru, seq.remove(idx)),
    {
        let seq2 = seq.remove(idx);
        assert forall|k: int| 0 <= k < seq2.len() implies {
            let e = #[trigger] seq2[k];
            &&& new_lru.prev@[e] == (if k == 0 { -1int } else { seq2[k - 1] })
            &&& new_lru.next@[e] == (if k == seq2.len() - 1 { -1int } else { seq2[k + 1] })
        } by {
            let ok = if k < idx { k } else { k + 1 };
            let e = seq[ok];
            assert(seq2[k] == e);
            lemma_lru_links_at(old_lru, seq, ok);
            assert(e != slot);
            if idx > 0 && ok != idx - 1 {
                assert(e != p);
            }
            if idx + 1 < seq.len() && ok != idx + 1 {
                assert(e != n);
            }
            if k > 0 {
                let op = if k - 1 < idx { k - 1 } else { k };
                assert(seq2[k - 1] == seq[op]);
            }
            if k + 1 < seq2.len() {
                let on = if k + 1 < idx { k + 1 } else { k + 2 };
                assert(seq2[k + 1] == seq[on]);
            }
        }
        reveal(lru_links_wf);
    }

    pub proof fn lemma_lru_after_unlink(old_lru: &IdleLru, new_lru: &IdleLru, slot: int, p: int, n: int)
        requires
            lru_wf(old_lru),
            1 <= slot < SPEC_MAX_SLOTS,
            old_lru.in_list@[slot],
            p == old_lru.prev@[slot],
            n == old_lru.next@[slot],
            new_lru.prev@.len() == SPEC_MAX_SLOTS,
            new_lru.next@.len() == SPEC_MAX_SLOTS,
            new_lru.in_list@ == old_lru.in_list@.update(slot, false),
            new_lru.head as int == (if p >= 0 { old_lru.head as int } else if old_lru.head == slot { n } else { old_lru.head as int }),
            new_lru.tail as int == (if n >= 0 { old_lru.tail as int } else if old_lru.tail == slot { p } else { old_lru.tail as int }),
            new_lru.prev@[slot] == -1,
            new_lru.next@[slot] == -1,
            p >= 0 ==> new_lru.next@[p] == n,
            n >= 0 ==> new_lru.prev@[n] == p,
            forall|x: int| 0 <= x < SPEC_MAX_SLOTS && x != slot && x != n ==> #[trigger] new_lru.prev@[x] == old_lru.prev@[x],
            forall|x: int| 0 <= x < SPEC_MAX_SLOTS && x != slot && x != p ==> #[trigger] new_lru.next@[x] == old_lru.next@[x],
        ensures
            lru_wf(new_lru),
    {
        reveal(lru_wf);
        let (seq, pos) = choose|seq: Seq<int>, pos: Map<int, int>| lru_matches_seq(old_lru, seq, pos);
        let idx = pos[slot];
        assert(seq[idx] == slot);
        lemma_lru_links_at(old_lru, seq, idx);
        assert forall|i: int, j: int| 0 <= i < j < seq.len() implies #[trigger] seq[i] != #[trigger] seq[j] by {
            assert(pos[seq[i]] == i && pos[seq[j]] == j);
        }
        let seq2 = seq.remove(idx);
        let pos2 = Map::new(
            pos.dom().remove(slot),
            |x: int| if pos[x] < idx { pos[x] } else { pos[x] - 1 },
        );
        lemma_lru_links_after_unlink(old_lru, new_lru, seq, idx, slot, p, n);
        assert(seq2.len() == seq.len() - 1);
        if seq2.len() > 0 {
            assert(seq2[0] == if idx == 0 { seq[1] } else { seq[0] });
            assert(seq2[seq2.len() - 1] == if idx == seq.len() - 1 { seq[seq.len() - 2] } else { seq[seq.len() - 1] });
        }
        assert forall|k: int| 0 <= k < seq2.len() implies {
            let e = #[trigger] seq2[k];
            &&& 1 <= e < SPEC_MAX_SLOTS
            &&& new_lru.in_list@[e]
            &&& pos2.dom().contains(e)
            &&& pos2[e] == k
        } by {
            let ok = if k < idx { k } else { k + 1 };
            let e = seq[ok];
            assert(seq2[k] == e && pos[e] == ok && e != slot);
        }
        assert forall|s: int| 0 <= s < SPEC_MAX_SLOTS && #[trigger] new_lru.in_list@[s] implies {
            &&& pos2.dom().contains(s)
            &&& 0 <= pos2[s] < seq2.len()
            &&& seq2[pos2[s]] == s
        } by {
            assert(s != slot && old_lru.in_list@[s]);
            let k = pos[s];
            assert(k != idx && seq[k] == s);
            let k2 = pos2[s];
            assert(seq2[k2] == seq[k]);
        }
        assert(lru_matches_seq(new_lru, seq2, pos2));
    }
}

impl Default for IdleLru {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn default() -> Self {
        Self::new()
    }
}

impl Default for TexTable {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn default() -> Self {
        Self::new()
    }
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.wf(),
        r.high == 1,
        r.live == 0,
        r.resident_bytes == 0,
        r.idle_bytes == 0,
))]
pub fn new_tex_table() -> TexTable {
    let t = TexTable {
        state: vec![STATE_FREE; MAX_SLOTS],
        slot_gen: vec![0u32; MAX_SLOTS],
        refs: vec![0i32; MAX_SLOTS],
        bytes: vec![0i64; MAX_SLOTS],
        has_name: vec![false; MAX_SLOTS],
        has_handle: vec![false; MAX_SLOTS],
        preview: vec![false; MAX_SLOTS],
        detached: vec![false; MAX_SLOTS],
        pend: vec![PEND_NONE; MAX_SLOTS],
        image_revision: vec![0u32; MAX_SLOTS],
        retry_at: vec![0i64; MAX_SLOTS],
        key: vec![0u64; MAX_SLOTS],
        cell: vec![0i32; MAX_SLOTS],
        slot_bucket: vec![-1i32; MAX_SLOTS],
        hash: vec![0i32; HASH_SIZE],
        free_list: Vec::new(),
        in_free: vec![false; MAX_SLOTS],
        idle: new_idle_lru(),
        high: 1,
        live: 0,
        resident_bytes: 0,
        idle_bytes: 0,
        peak_bytes: 0,
        table_serial: 1,
    };
    #[cfg(verus_keep_ghost)]
    proof! {
        reveal(lru_wf);
    }
    t
}

impl TexTable {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn new() -> TexTable {
        new_tex_table()
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            self.wf(),
        ensures
            r <==> tex_id_valid(self, id),
            r ==> (
                1 <= ((id & 0xFFFFFu32) as int) < self.high as int
                && self.state@[(id & 0xFFFFFu32) as int] != 0
            ),
    ))]
    pub fn valid(&self, id: u32) -> bool {
        let idx = (id & 0xFFFFFu32) as usize;
        let g = id >> 20u32;
        idx != 0 && idx < self.high && self.state[idx] != STATE_FREE && self.slot_gen[idx] == g
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            self.wf(),
        ensures
            r <==> (tex_id_valid(self, id) && self.image_revision@[(id & 0xFFFFFu32) as int] == revision),
    ))]
    pub fn current_image(&self, id: u32, revision: u32) -> bool {
        if !self.valid(id) {
            return false;
        }
        let idx = (id & 0xFFFFFu32) as usize;
        self.image_revision[idx] == revision
    }

    /// Check arrival `(id, revision)` and clear `pend` if still current.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            old(self).wf(),
        ensures
            final(self).wf(),
            r <==> (tex_id_valid(old(self), id) && old(self).image_revision@[(id & 0xFFFFFu32) as int] == revision),
            r ==> final(self).pend@[(id & 0xFFFFFu32) as int] == 0,
    ))]
    pub fn check_arrival(&mut self, id: u32, revision: u32) -> bool {
        if !self.current_image(id, revision) {
            return false;
        }
        let idx = (id & 0xFFFFFu32) as usize;
        self.pend[idx] = PEND_NONE;
        true
    }

    /// Take slot `slot` out of the open-addressed name index (writing tombstone `-1`, never `0`).
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            old(self).wf(),
            1 <= slot < old(self).high,
            old(self).state@[slot as int] != 0,
            old(self).state@[slot as int] != 4,
            !old(self).detached@[slot as int],
        ensures
            final(self).wf(),
            final(self).detached@[slot as int],
            final(self).slot_bucket@[slot as int] == -1,
            final(self).hash@[old(self).slot_bucket@[slot as int] as int] <= 0,
    ))]
    pub fn detach(&mut self, slot: usize) {
        let b = self.slot_bucket[slot];
        if b >= 0 {
            self.slot_bucket[slot] = -1;
            clear_bucket(&mut self.hash, b as usize);
        }
        self.detached[slot] = true;
    }

    /// Drop a slot's bindless handle flag and bump `table_serial` if it had one.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(dropped =>
        requires
            old(self).wf(),
            1 <= slot < old(self).high,
            old(self).state@[slot as int] != 0,
        ensures
            final(self).wf(),
            !final(self).has_handle@[slot as int],
            dropped <==> old(self).has_handle@[slot as int],
            dropped ==> final(self).table_serial == old(self).table_serial.wrapping_add(1),
            final(self).high == old(self).high,
            final(self).state@ == old(self).state@,
            final(self).slot_gen@ == old(self).slot_gen@,
            final(self).refs@ == old(self).refs@,
            final(self).bytes@ == old(self).bytes@,
            final(self).has_name@ == old(self).has_name@,
            final(self).preview@ == old(self).preview@,
            final(self).detached@ == old(self).detached@,
            final(self).pend@ == old(self).pend@,
            final(self).image_revision@ == old(self).image_revision@,
            final(self).retry_at@ == old(self).retry_at@,
            final(self).slot_bucket@ == old(self).slot_bucket@,
            final(self).hash@ == old(self).hash@,
            final(self).free_list@ == old(self).free_list@,
            final(self).in_free@ == old(self).in_free@,
            final(self).idle == old(self).idle,
            final(self).live == old(self).live,
            final(self).resident_bytes == old(self).resident_bytes,
            final(self).idle_bytes == old(self).idle_bytes,
            final(self).peak_bytes == old(self).peak_bytes,
    ))]
    pub fn drop_handle(&mut self, slot: usize) -> bool {
        if !self.has_handle[slot] {
            return false;
        }
        self.has_handle[slot] = false;
        self.table_serial = self.table_serial.wrapping_add(1);
        true
    }

    /// Bump `table_serial` for a change to what a slot answers that this table does not hold itself: a `.txi`
    /// blend or decal word filed on a slot, or a slot's discovered kind. The serial is the one stamp readers memo
    /// on, so a change the table cannot see still has to move it here rather than in a copy of it. Returns the
    /// new serial.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            old(self).wf(),
        ensures
            final(self).wf(),
            final(self).table_serial == old(self).table_serial.wrapping_add(1),
            final(self).table_serial != old(self).table_serial,
            r == final(self).table_serial,
            final(self).high == old(self).high,
            final(self).state@ == old(self).state@,
            final(self).slot_gen@ == old(self).slot_gen@,
            final(self).refs@ == old(self).refs@,
            final(self).bytes@ == old(self).bytes@,
            final(self).has_name@ == old(self).has_name@,
            final(self).has_handle@ == old(self).has_handle@,
            final(self).preview@ == old(self).preview@,
            final(self).detached@ == old(self).detached@,
            final(self).pend@ == old(self).pend@,
            final(self).image_revision@ == old(self).image_revision@,
            final(self).retry_at@ == old(self).retry_at@,
            final(self).key@ == old(self).key@,
            final(self).cell@ == old(self).cell@,
            final(self).slot_bucket@ == old(self).slot_bucket@,
            final(self).hash@ == old(self).hash@,
            final(self).free_list@ == old(self).free_list@,
            final(self).in_free@ == old(self).in_free@,
            final(self).idle == old(self).idle,
            final(self).live == old(self).live,
            final(self).resident_bytes == old(self).resident_bytes,
            final(self).idle_bytes == old(self).idle_bytes,
            final(self).peak_bytes == old(self).peak_bytes,
    ))]
    pub fn bump_serial(&mut self) -> i32 {
        self.table_serial = self.table_serial.wrapping_add(1);
        self.table_serial
    }

    /// Retire slot `slot`: unlink if idle, remove from hash index, advance generation
    /// (invalidating every outstanding `TexId`), return slot to `free_list`, bump `table_serial`. A slot whose generations
    /// ran out stays off the list for good: its first ids would be good again.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
        requires
            old(self).wf(),
            1 <= slot < old(self).high,
            old(self).state@[slot as int] != 0,
        ensures
            final(self).wf(),
            out.retired == 1,
            out.drop_handle == (if old(self).has_handle@[slot as int] { 1u8 } else { 0u8 }),
            out.drop_name == (if old(self).has_name@[slot as int] { 1u8 } else { 0u8 }),
            final(self).high == old(self).high,
            final(self).state@[slot as int] == 0,
            !final(self).idle.in_list@[slot as int],
            final(self).slot_gen@[slot as int] != old(self).slot_gen@[slot as int],
            final(self).live == old(self).live - 1,
            final(self).free_list@.len() == old(self).free_list@.len() + (if old(self).slot_gen@[slot as int] < 4095 { 1int } else { 0int }),
            final(self).table_serial != old(self).table_serial,
            forall|b: int| 0 <= b < SPEC_HASH_SIZE && old(self).hash@[b] <= 0 ==> final(self).hash@[b] <= 0,
            // Every previously valid TexId to `slot` is now invalid.
            forall|id: u32| (id & 0xFFFFFu32) == slot as u32 ==> !tex_id_valid(final(self), id),
    ))]
    pub fn retire(&mut self, slot: usize) -> RetireOutcome {
        let had_handle = self.has_handle[slot];
        let had_name = self.has_name[slot];
        let old_state = self.state[slot];
        let old_bytes = self.bytes[slot];

        self.has_handle[slot] = false;
        self.has_name[slot] = false;
        self.preview[slot] = false;

        #[cfg(verus_keep_ghost)]
        proof! {
            lemma_sum_bytes_elem_le(self.state@, self.bytes@, self.high as int, slot as int);
            lemma_count_live_pos(self.state@, self.high as int, slot as int);
        }
        if old_state == STATE_IDLE {
            self.idle.unlink(slot);
            self.idle_bytes -= old_bytes;
        } else {
            self.resident_bytes -= old_bytes;
        }

        let b = self.slot_bucket[slot];
        if b >= 0 {
            self.slot_bucket[slot] = -1;
            clear_bucket(&mut self.hash, b as usize);
        }
        self.detached[slot] = false;

        #[cfg(verus_keep_ghost)]
        proof! {
            lemma_sum_bytes_update(self.state@, self.bytes@, self.high as int, slot as int, STATE_FREE, 0);
            lemma_count_live_update(self.state@, self.high as int, slot as int, STATE_FREE);
            lemma_sum_bytes_nonneg(self.state@.update(slot as int, STATE_FREE), self.bytes@.update(slot as int, 0), self.high as int);
            assert forall|k: int| 0 <= k < self.free_list@.len() implies self.free_list@[k] != slot by {
                assert(self.in_free@[self.free_list@[k] as int]);
                assert(!self.in_free@[slot as int]);
            }
        }

        let worn = self.slot_gen[slot] >= LAST_GEN;
        self.slot_gen[slot] = next_gen(self.slot_gen[slot]);
        self.state[slot] = STATE_FREE;
        self.bytes[slot] = 0;
        self.refs[slot] = 0;
        self.pend[slot] = PEND_NONE;
        self.retry_at[slot] = 0;
        self.live -= 1;
        if !worn {
            self.in_free[slot] = true;
            self.free_list.push(slot);
        }
        self.table_serial = self.table_serial.wrapping_add(1);

        RetireOutcome {
            retired: 1,
            drop_handle: if had_handle { 1 } else { 0 },
            drop_name: if had_name { 1 } else { 0 },
        }
    }

    /// Handle a hash-table hit during `Acquire`: bump refcount, resurrect idle slot if needed,
    /// request re-offer on nameless/preview non-in-flight or retry-eligible failed slot.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
        requires
            old(self).wf(),
            1 <= slot < old(self).high,
            old(self).state@[slot as int] != 0,
            old(self).refs@[slot as int] < i32::MAX,
        ensures
            final(self).wf(),
            final(self).refs@[slot as int] == old(self).refs@[slot as int] + 1,
            !final(self).idle.in_list@[slot as int],
            final(self).state@[slot as int] != 0 && final(self).state@[slot as int] != 4,
            tex_id_valid(final(self), out.tex_id),
            // Forever-white prevention: nameless/preview non-failed non-in-flight MUST re-offer.
            ((!old(self).has_name@[slot as int] || old(self).preview@[slot as int])
                && old(self).state@[slot as int] != 3
                && old(self).pend@[slot as int] == 0) ==> out.offer == 1 && final(self).state@[slot as int] == 1,
            // Idle resurrection with a GL name but dropped handle MUST request remint.
            (old(self).state@[slot as int] == 4 && old(self).has_name@[slot as int] && !old(self).has_handle@[slot as int])
                ==> out.need_remint == 1,
    ))]
    pub fn acquire_hit(&mut self, slot: usize, now_ms: i64) -> AcquireHitOutcome {
        let mut offer: u8 = 0;
        let mut need_remint: u8 = 0;
        let mut serial_bumped: u8 = 0;
        let mut resurrected: u8 = 0;

        let prev_refs = self.refs[slot];
        self.refs[slot] = prev_refs + 1;

        if prev_refs == 0 && self.state[slot] == STATE_IDLE {
            resurrected = 1;
            self.idle.unlink(slot);
            let b = self.bytes[slot];
            let new_st = if self.has_name[slot] && !self.preview[slot] {
                STATE_RESIDENT
            } else {
                STATE_LOADING
            };
            #[cfg(verus_keep_ghost)]
            proof! {
                assert(self.bytes@.update(slot as int, b) =~= self.bytes@);
                lemma_sum_bytes_elem_le(self.state@, self.bytes@, self.high as int, slot as int);
                lemma_sum_bytes_update(self.state@, self.bytes@, self.high as int, slot as int, new_st, b);
                lemma_count_live_update(self.state@, self.high as int, slot as int, new_st);
                lemma_sum_bytes_nonneg(self.state@.update(slot as int, new_st), self.bytes@, self.high as int);
            }
            self.idle_bytes -= b;
            self.resident_bytes += b;
            self.state[slot] = new_st;
            if self.has_name[slot] && !self.has_handle[slot] {
                need_remint = 1;
            }
            self.table_serial = self.table_serial.wrapping_add(1);
            serial_bumped = 1;
        }

        if (!self.has_name[slot] || self.preview[slot])
            && self.state[slot] != STATE_FAILED
            && self.pend[slot] == PEND_NONE
        {
            #[cfg(verus_keep_ghost)]
            proof! {
                assert(self.bytes@.update(slot as int, self.bytes@[slot as int]) =~= self.bytes@);
                lemma_sum_bytes_update(self.state@, self.bytes@, self.high as int, slot as int, STATE_LOADING, self.bytes@[slot as int]);
                lemma_count_live_update(self.state@, self.high as int, slot as int, STATE_LOADING);
            }
            self.state[slot] = STATE_LOADING;
            offer = 1;
            self.table_serial = self.table_serial.wrapping_add(1);
            serial_bumped = 1;
        } else if self.state[slot] == STATE_FAILED
            && self.retry_at[slot] != 0
            && now_ms >= self.retry_at[slot]
            && self.pend[slot] == PEND_NONE
        {
            #[cfg(verus_keep_ghost)]
            proof! {
                assert(self.bytes@.update(slot as int, self.bytes@[slot as int]) =~= self.bytes@);
                lemma_sum_bytes_update(self.state@, self.bytes@, self.high as int, slot as int, STATE_LOADING, self.bytes@[slot as int]);
                lemma_count_live_update(self.state@, self.high as int, slot as int, STATE_LOADING);
            }
            self.state[slot] = STATE_LOADING;
            self.retry_at[slot] = 0;
            offer = 1;
            self.table_serial = self.table_serial.wrapping_add(1);
            serial_bumped = 1;
        }

        AcquireHitOutcome {
            tex_id: make_tex_id(slot, self.slot_gen[slot]),
            offer,
            need_remint,
            serial_bumped,
            resurrected,
        }
    }

    /// Retire the oldest idle slot when no other is left, and answer it. A bucket found before is stale after: what goes
    /// may empty buckets in front of it.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
        requires
            old(self).wf(),
        ensures
            final(self).wf(),
            out.is_some() ==> final(self).live == old(self).live - 1,
            out.is_none() ==> final(self).high == old(self).high && final(self).live == old(self).live,
    ))]
    pub fn make_room(&mut self) -> Option<usize> {
        if self.free_list.is_empty() && self.high >= MAX_SLOTS && self.idle.head >= 0 {
            #[cfg(verus_keep_ghost)]
            proof! {
                lemma_lru_head_in_list(&self.idle);
            }
            let victim = self.idle.head as usize;
            self.retire(victim);
            return Some(victim);
        }
        None
    }

    /// Allocate a brand-new slot for `(key, cell)` into hash bucket `bucket`; none when every slot is in use.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
        requires
            old(self).wf(),
            bucket < 65536,
            old(self).hash@[bucket as int] <= 0,
        ensures
            final(self).wf(),
            out.ok == 1 ==> (
                1 <= out.slot < final(self).high as i32
                && tex_id_valid(final(self), out.tex_id)
                && final(self).state@[out.slot as int] == 1
                && final(self).refs@[out.slot as int] == 1
                && final(self).hash@[bucket as int] == out.slot
                && final(self).slot_bucket@[out.slot as int] == bucket as i32
            ),
    ))]
    pub fn acquire_new(&mut self, key: u64, cell: i32, bucket: usize) -> AcquireNewOutcome {
        let slot: usize;
        if let Some(s) = self.free_list.pop() {
            slot = s;
            self.in_free[slot] = false;
            #[cfg(verus_keep_ghost)]
            proof! {
                assert(self.bytes@.update(slot as int, 0) =~= self.bytes@);
                lemma_sum_bytes_update(self.state@, self.bytes@, self.high as int, slot as int, STATE_LOADING, 0);
                lemma_count_live_update(self.state@, self.high as int, slot as int, STATE_LOADING);
            }
        } else if self.high < MAX_SLOTS {
            slot = self.high;
            self.high += 1;
            #[cfg(verus_keep_ghost)]
            proof! {
                assert(self.bytes@[slot as int] == 0);
                assert(self.bytes@.update(slot as int, 0) =~= self.bytes@);
                lemma_sum_bytes_update(self.state@, self.bytes@, self.high as int, slot as int, STATE_LOADING, 0);
                lemma_count_live_update(self.state@, self.high as int, slot as int, STATE_LOADING);
            }
        } else {
            return AcquireNewOutcome {
                tex_id: 0,
                slot: -1,
                ok: 0,
            };
        }

        self.key[slot] = key;
        self.cell[slot] = cell;
        self.state[slot] = STATE_LOADING;
        self.refs[slot] = 1;
        self.image_revision[slot] = 0;
        self.has_name[slot] = false;
        self.has_handle[slot] = false;
        self.bytes[slot] = 0;
        self.preview[slot] = false;
        self.detached[slot] = false;
        self.pend[slot] = PEND_NONE;
        self.retry_at[slot] = 0;
        self.slot_bucket[slot] = bucket as i32;
        self.hash[bucket] = slot as i32;
        self.live += 1;
        self.table_serial = self.table_serial.wrapping_add(1);

        AcquireNewOutcome {
            tex_id: make_tex_id(slot, self.slot_gen[slot]),
            slot: slot as i32,
            ok: 1,
        }
    }

    /// Release one reference to `id`. Last reference retires a Failed/Detached slot, or parks it Idle on the LRU.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
        requires
            old(self).wf(),
        ensures
            final(self).wf(),
            !tex_id_valid(old(self), id) ==> out.valid == 0,
            out.retired == 1 ==> !tex_id_valid(final(self), id),
            out.became_idle == 1 ==> (
                final(self).state@[out.slot as int] == 4
                && final(self).idle.in_list@[out.slot as int]
                && !final(self).has_handle@[out.slot as int]
            ),
    ))]
    pub fn release(&mut self, id: u32) -> ReleaseOutcome {
        if !self.valid(id) {
            return ReleaseOutcome {
                valid: 0,
                retired: 0,
                became_idle: 0,
                drop_handle: 0,
                drop_name: 0,
                slot: -1,
            };
        }
        let slot = (id & 0xFFFFFu32) as usize;
        if self.refs[slot] > 1 {
            self.refs[slot] -= 1;
            return ReleaseOutcome {
                valid: 1,
                retired: 0,
                became_idle: 0,
                drop_handle: 0,
                drop_name: 0,
                slot: slot as i32,
            };
        }
        // Already 0 (Idle) -> clamp at 0 and keep Idle; or 1 -> 0.
        if self.state[slot] == STATE_IDLE {
            self.refs[slot] = 0;
            return ReleaseOutcome {
                valid: 1,
                retired: 0,
                became_idle: 0,
                drop_handle: 0,
                drop_name: 0,
                slot: slot as i32,
            };
        }
        if self.state[slot] == STATE_FAILED || self.detached[slot] {
            let r = self.retire(slot);
            return ReleaseOutcome {
                valid: 1,
                retired: 1,
                became_idle: 0,
                drop_handle: r.drop_handle,
                drop_name: r.drop_name,
                slot: slot as i32,
            };
        }
        let dropped = self.drop_handle(slot);
        self.refs[slot] = 0;

        let b = self.bytes[slot];
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(self.bytes@.update(slot as int, b) =~= self.bytes@);
            lemma_sum_bytes_elem_le(self.state@, self.bytes@, self.high as int, slot as int);
            lemma_sum_bytes_update(self.state@, self.bytes@, self.high as int, slot as int, STATE_IDLE, b);
            lemma_count_live_update(self.state@, self.high as int, slot as int, STATE_IDLE);
            lemma_sum_bytes_nonneg(self.state@.update(slot as int, STATE_IDLE), self.bytes@, self.high as int);
        }
        self.state[slot] = STATE_IDLE;
        self.resident_bytes -= b;
        self.idle_bytes += b;
        self.idle.push_back(slot);
        ReleaseOutcome {
            valid: 1,
            retired: 0,
            became_idle: 1,
            drop_handle: if dropped { 1 } else { 0 },
            drop_name: 0,
            slot: slot as i32,
        }
    }

    /// Land a full uploaded texture on `id`: replaces preview if present, rejects duplicate non-preview upload,
    /// avoids double-linking an already-Idle slot, and updates resident/idle byte totals.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
        requires
            old(self).wf(),
            bytes >= 0,
            old(self).resident_bytes + old(self).idle_bytes <= i64::MAX - bytes,
        ensures
            final(self).wf(),
            out.accepted == 1 ==> (
                final(self).has_name@[out.slot as int]
                && !final(self).preview@[out.slot as int]
                && final(self).bytes@[out.slot as int] == bytes
                && (final(self).refs@[out.slot as int] > 0 ==> final(self).state@[out.slot as int] == 2)
                && (final(self).refs@[out.slot as int] == 0 ==> final(self).state@[out.slot as int] == 4 && final(self).idle.in_list@[out.slot as int])
            ),
    ))]
    pub fn land(&mut self, id: u32, bytes: i64, has_handle: bool) -> LandOutcome {
        if !self.valid(id) {
            return LandOutcome {
                accepted: 0,
                reject_dup: 0,
                replaced_preview: 0,
                drop_old_handle: 0,
                became_resident: 0,
                slot: -1,
            };
        }
        let slot = (id & 0xFFFFFu32) as usize;
        let mut replaced_preview: u8 = 0;
        let mut drop_old_handle: u8 = 0;

        if self.has_name[slot] {
            if !self.preview[slot] {
                return LandOutcome {
                    accepted: 0,
                    reject_dup: 1,
                    replaced_preview: 0,
                    drop_old_handle: 0,
                    became_resident: 0,
                    slot: slot as i32,
                };
            }
            if self.drop_handle(slot) {
                drop_old_handle = 1;
            }
            self.has_name[slot] = false;
            self.preview[slot] = false;
            replaced_preview = 1;
        }

        let old_state = self.state[slot];
        let old_bytes = self.bytes[slot];
        #[cfg(verus_keep_ghost)]
        proof! {
            lemma_sum_bytes_elem_le(self.state@, self.bytes@, self.high as int, slot as int);
        }
        if old_state == STATE_IDLE {
            self.idle.unlink(slot);
            self.idle_bytes -= old_bytes;
        } else {
            self.resident_bytes -= old_bytes;
        }

        let new_state = if self.refs[slot] > 0 {
            STATE_RESIDENT
        } else {
            STATE_IDLE
        };
        // An idle slot must never keep a resident bindless handle.
        let keep_handle = has_handle && self.refs[slot] > 0;

        #[cfg(verus_keep_ghost)]
        proof! {
            lemma_sum_bytes_update(self.state@, self.bytes@, self.high as int, slot as int, new_state, bytes);
            lemma_count_live_update(self.state@, self.high as int, slot as int, new_state);
            lemma_sum_bytes_nonneg(self.state@.update(slot as int, new_state), self.bytes@.update(slot as int, bytes), self.high as int);
        }

        self.has_name[slot] = true;
        self.has_handle[slot] = keep_handle;
        self.preview[slot] = false;
        self.bytes[slot] = bytes;
        self.state[slot] = new_state;
        if new_state == STATE_RESIDENT {
            self.resident_bytes += bytes;
        } else {
            self.idle_bytes += bytes;
            self.idle.push_back(slot);
        }
        let total = self.resident_bytes + self.idle_bytes;
        if total > self.peak_bytes {
            self.peak_bytes = total;
        }
        self.table_serial = self.table_serial.wrapping_add(1);

        LandOutcome {
            accepted: 1,
            reject_dup: 0,
            replaced_preview,
            drop_old_handle,
            became_resident: if new_state == STATE_RESIDENT { 1 } else { 0 },
            slot: slot as i32,
        }
    }

    /// Land a progressive preview tail while leaving the slot `Loading` (or `Idle` without a handle).
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
        requires
            old(self).wf(),
        ensures
            final(self).wf(),
            out.accepted == 1 ==> (
                final(self).has_name@[out.slot as int]
                && final(self).preview@[out.slot as int]
                && (final(self).refs@[out.slot as int] == 0 ==> !final(self).has_handle@[out.slot as int])
            ),
    ))]
    pub fn land_preview(&mut self, id: u32, has_handle: bool) -> PreviewOutcome {
        if !self.valid(id) {
            return PreviewOutcome {
                accepted: 0,
                drop_new_handle: if has_handle { 1 } else { 0 },
                drop_new_name: 1,
                kept_handle: 0,
                slot: -1,
            };
        }
        let slot = (id & 0xFFFFFu32) as usize;
        if self.has_name[slot] {
            return PreviewOutcome {
                accepted: 0,
                drop_new_handle: if has_handle { 1 } else { 0 },
                drop_new_name: 1,
                kept_handle: 0,
                slot: slot as i32,
            };
        }
        let keep_handle = has_handle && self.refs[slot] > 0;
        let drop_new_handle = has_handle && !keep_handle;
        self.has_name[slot] = true;
        self.has_handle[slot] = keep_handle;
        self.preview[slot] = true;
        self.table_serial = self.table_serial.wrapping_add(1);
        PreviewOutcome {
            accepted: 1,
            drop_new_handle: if drop_new_handle { 1 } else { 0 },
            drop_new_name: 0,
            kept_handle: if keep_handle { 1 } else { 0 },
            slot: slot as i32,
        }
    }

    /// Record load failure on `slot`: retires immediately if `Idle` (so Failed never stays on the LRU!).
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
        requires
            old(self).wf(),
            1 <= slot < old(self).high,
        ensures
            final(self).wf(),
            old(self).state@[slot as int] == 4 ==> out.retired == 1 && !final(self).idle.in_list@[slot as int],
            (old(self).state@[slot as int] != 0 && old(self).state@[slot as int] != 4)
                ==> final(self).state@[slot as int] == 3 && !final(self).idle.in_list@[slot as int],
    ))]
    pub fn fail(&mut self, slot: usize, retry_at: i64) -> FailOutcome {
        if self.state[slot] == STATE_FREE {
            return FailOutcome {
                valid: 0,
                retired: 0,
                drop_handle: 0,
                drop_name: 0,
            };
        }
        self.retry_at[slot] = retry_at;
        self.pend[slot] = PEND_NONE;
        self.table_serial = self.table_serial.wrapping_add(1);
        if self.state[slot] == STATE_IDLE {
            let r = self.retire(slot);
            return FailOutcome {
                valid: 1,
                retired: 1,
                drop_handle: r.drop_handle,
                drop_name: r.drop_name,
            };
        }
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(self.bytes@.update(slot as int, self.bytes@[slot as int]) =~= self.bytes@);
            lemma_sum_bytes_update(self.state@, self.bytes@, self.high as int, slot as int, STATE_FAILED, self.bytes@[slot as int]);
            lemma_count_live_update(self.state@, self.high as int, slot as int, STATE_FAILED);
        }
        self.state[slot] = STATE_FAILED;
        FailOutcome {
            valid: 1,
            retired: 0,
            drop_handle: 0,
            drop_name: 0,
        }
    }

    /// Resurrect an already-held retry-eligible `Failed` slot back to `Loading` once `retry_at` has
    /// elapsed, without changing `refs` (used by live GUI urgent promotion and sync loads so mounted
    /// portraits/panels recover after transient load-burst failures instead of staying invisible).
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            old(self).wf(),
        ensures
            final(self).wf(),
            r == 0 || r == 1,
            r == 1 ==> (
                tex_id_valid(old(self), id)
                && old(self).state@[(id & 0xFFFFFu32) as int] == 3
                && final(self).state@[(id & 0xFFFFFu32) as int] == 1
                && final(self).retry_at@[(id & 0xFFFFFu32) as int] == 0
                && final(self).refs@[(id & 0xFFFFFu32) as int] == old(self).refs@[(id & 0xFFFFFu32) as int]
            ),
    ))]
    pub fn retry_failed(&mut self, id: u32, now_ms: i64) -> u8 {
        if !self.valid(id) {
            return 0;
        }
        let slot = (id & 0xFFFFFu32) as usize;
        if self.state[slot] != STATE_FAILED
            || self.retry_at[slot] == 0
            || now_ms < self.retry_at[slot]
            || self.pend[slot] != PEND_NONE
        {
            return 0;
        }
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(self.bytes@.update(slot as int, self.bytes@[slot as int]) =~= self.bytes@);
            lemma_sum_bytes_update(
                self.state@,
                self.bytes@,
                self.high as int,
                slot as int,
                STATE_LOADING,
                self.bytes@[slot as int],
            );
            lemma_count_live_update(self.state@, self.high as int, slot as int, STATE_LOADING);
        }
        self.state[slot] = STATE_LOADING;
        self.retry_at[slot] = 0;
        self.table_serial = self.table_serial.wrapping_add(1);
        1
    }

    /// Apply a runtime override reset to `slot`: retires if unreferenced, else bumps `image_revision`
    /// and returns slot to `Loading`/`PEND_WAITING` so obsolete in-flight uploads are fenced off.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
        requires
            old(self).wf(),
            1 <= slot < old(self).high,
            old(self).state@[slot as int] != 0,
        ensures
            final(self).wf(),
            old(self).refs@[slot as int] == 0 ==> out.retired == 1 && final(self).state@[slot as int] == 0,
            old(self).refs@[slot as int] > 0 ==> (
                out.reloaded == 1
                && final(self).state@[slot as int] == 1
                && !final(self).has_name@[slot as int]
                && !final(self).has_handle@[slot as int]
                && final(self).bytes@[slot as int] == 0
                && final(self).image_revision@[slot as int] == old(self).image_revision@[slot as int].wrapping_add(1)
            ),
    ))]
    pub fn reset_slot(&mut self, slot: usize) -> ResetOutcome {
        if self.refs[slot] == 0 {
            let r = self.retire(slot);
            return ResetOutcome {
                retired: 1,
                reloaded: 0,
                drop_handle: r.drop_handle,
                drop_name: r.drop_name,
                enqueue_waiting: 0,
            };
        }
        self.image_revision[slot] = self.image_revision[slot].wrapping_add(1);
        let dropped_handle = self.drop_handle(slot);
        let had_name = self.has_name[slot];
        let old_bytes = self.bytes[slot];
        #[cfg(verus_keep_ghost)]
        proof! {
            lemma_sum_bytes_elem_le(self.state@, self.bytes@, self.high as int, slot as int);
            lemma_sum_bytes_update(self.state@, self.bytes@, self.high as int, slot as int, STATE_LOADING, 0);
            lemma_count_live_update(self.state@, self.high as int, slot as int, STATE_LOADING);
            lemma_sum_bytes_nonneg(self.state@.update(slot as int, STATE_LOADING), self.bytes@.update(slot as int, 0), self.high as int);
        }
        self.resident_bytes -= old_bytes;
        self.has_name[slot] = false;
        self.bytes[slot] = 0;
        self.preview[slot] = false;
        self.retry_at[slot] = 0;
        self.state[slot] = STATE_LOADING;
        let enqueue = if self.pend[slot] != PEND_WAITING {
            self.pend[slot] = PEND_WAITING;
            1u8
        } else {
            0u8
        };
        self.table_serial = self.table_serial.wrapping_add(1);
        ResetOutcome {
            retired: 0,
            reloaded: 1,
            drop_handle: if dropped_handle { 1 } else { 0 },
            drop_name: if had_name { 1 } else { 0 },
            enqueue_waiting: enqueue,
        }
    }

    /// Context-loss transition for one slot: forgets device name/handle; retires if unreferenced, else reloads.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
        requires
            old(self).wf(),
            1 <= slot < old(self).high,
        ensures
            final(self).wf(),
            old(self).state@[slot as int] != 0 && old(self).refs@[slot as int] == 0 ==> out.retired == 1 && final(self).state@[slot as int] == 0,
            old(self).state@[slot as int] != 0 && old(self).refs@[slot as int] > 0 ==> (
                out.reloaded == 1
                && final(self).state@[slot as int] == 1
                && !final(self).has_name@[slot as int]
                && !final(self).has_handle@[slot as int]
                && final(self).bytes@[slot as int] == 0
                && final(self).pend@[slot as int] == 1
            ),
    ))]
    pub fn context_lost_slot(&mut self, slot: usize) -> ContextLostOutcome {
        if self.state[slot] == STATE_FREE {
            return ContextLostOutcome {
                touched: 0,
                retired: 0,
                reloaded: 0,
            };
        }
        self.has_handle[slot] = false;
        self.has_name[slot] = false;
        self.preview[slot] = false;
        self.table_serial = self.table_serial.wrapping_add(1);
        if self.refs[slot] <= 0 {
            self.retire(slot);
            return ContextLostOutcome {
                touched: 1,
                retired: 1,
                reloaded: 0,
            };
        }
        let old_bytes = self.bytes[slot];
        #[cfg(verus_keep_ghost)]
        proof! {
            lemma_sum_bytes_elem_le(self.state@, self.bytes@, self.high as int, slot as int);
            lemma_sum_bytes_update(self.state@, self.bytes@, self.high as int, slot as int, STATE_LOADING, 0);
            lemma_count_live_update(self.state@, self.high as int, slot as int, STATE_LOADING);
            lemma_sum_bytes_nonneg(self.state@.update(slot as int, STATE_LOADING), self.bytes@.update(slot as int, 0), self.high as int);
        }
        self.resident_bytes -= old_bytes;
        self.bytes[slot] = 0;
        self.state[slot] = STATE_LOADING;
        self.pend[slot] = PEND_WAITING;
        ContextLostOutcome {
            touched: 1,
            retired: 0,
            reloaded: 1,
        }
    }

    /// Publish a sampler-cloned replacement image if the slot is still live, still holds the same image, and has refs > 0.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
        requires
            old(self).wf(),
            1 <= slot < old(self).high,
        ensures
            final(self).wf(),
            ok ==> (
                old(self).state@[slot as int] != 0
                && old(self).refs@[slot as int] > 0
                && final(self).has_name@[slot as int]
                && final(self).has_handle@[slot as int] == has_fresh_handle
            ),
    ))]
    pub fn publish_clone(&mut self, slot: usize, same_name: bool, has_fresh_handle: bool) -> bool {
        if self.state[slot] == STATE_FREE || !same_name || self.refs[slot] == 0 {
            return false;
        }
        self.has_name[slot] = true;
        self.has_handle[slot] = has_fresh_handle;
        self.table_serial = self.table_serial.wrapping_add(1);
        true
    }

    /// Did slot `slot` run out of generations? It holds nothing and is not to be had.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            self.wf(),
            slot < self.high,
    ))]
    pub fn worn(&self, slot: usize) -> bool {
        self.state[slot] == STATE_FREE && !self.in_free[slot]
    }

    /// Rewind `high` back to `mark` if every slot in `mark..high` is `Free` and none worn, purging `>= mark` entries from `free_list`.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
        requires
            old(self).wf(),
        ensures
            final(self).wf(),
            ok ==> final(self).high == mark,
            ok ==> forall|k: int| 0 <= k < final(self).free_list@.len() ==> final(self).free_list@[k] < mark,
            !ok ==> final(self).high == old(self).high,
    ))]
    pub fn rewind_to(&mut self, mark: usize) -> bool {
        if mark < 1 || mark > self.high {
            return false;
        }
        let mut i = mark;
        while i < self.high {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    mark <= i <= self.high,
                    1 <= mark <= self.high,
                    self.wf(),
                    forall|s: int| mark as int <= s < i as int ==> self.state@[s] == 0,
                ]);
                verus_builtin::decreases(self.high - i);
            });
            if self.state[i] != STATE_FREE || !self.in_free[i] {
                return false;
            }
            i += 1;
        }

        let mut kept: Vec<usize> = Vec::new();
        let n = self.free_list.len();
        let mut k: usize = 0;
        while k < n {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    k <= n,
                    n == self.free_list@.len(),
                    self.wf(),
                    1 <= mark <= self.high,
                    forall|s: int| mark as int <= s < self.high as int ==> self.state@[s] == 0,
                    forall|j: int| 0 <= j < kept@.len() ==> (
                        1 <= kept@[j] < mark as int
                        && self.in_free@[kept@[j] as int]
                        && self.state@[kept@[j] as int] == 0
                    ),
                    forall|j1: int, j2: int| 0 <= j1 < j2 < kept@.len() ==> kept@[j1] != kept@[j2],
                    forall|j: int| 0 <= j < kept@.len() ==> in_prefix(self.free_list@, k as int, #[trigger] kept@[j]),
                ]);
                verus_builtin::decreases(n - k);
            });
            let s = self.free_list[k];
            if s < mark {
                #[cfg(verus_keep_ghost)]
                proof! {
                    assert forall|j: int| 0 <= j < kept@.len() implies kept@[j] != s by {
                        assert(in_prefix(self.free_list@, k as int, kept@[j]));
                        let m = choose|m: int| 0 <= m < k as int && self.free_list@[m] == kept@[j];
                        assert(m < k as int);
                        assert(self.free_list@[m] != self.free_list@[k as int]);
                    }
                    assert(in_prefix(self.free_list@, (k + 1) as int, s)) by {
                        assert(self.free_list@[k as int] == s);
                    }
                }
                kept.push(s);
            }
            k += 1;
        }

        // Clear `in_free` for slots in `mark..self.high`.
        let mut j = mark;
        while j < self.high {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    mark <= j <= self.high,
                    1 <= mark <= self.high,
                    self.high <= SPEC_MAX_SLOTS,
                    self.in_free@.len() == SPEC_MAX_SLOTS,
                    forall|s: int| 0 <= s < mark as int ==> self.in_free@[s] == old(self).in_free@[s],
                    forall|s: int| mark as int <= s < j as int ==> !self.in_free@[s],
                    forall|s: int| self.high as int <= s < SPEC_MAX_SLOTS ==> !self.in_free@[s],
                    self.state@ == old(self).state@,
                    self.slot_gen@ == old(self).slot_gen@,
                    self.refs@ == old(self).refs@,
                    self.bytes@ == old(self).bytes@,
                    self.has_name@ == old(self).has_name@,
                    self.has_handle@ == old(self).has_handle@,
                    self.preview@ == old(self).preview@,
                    self.detached@ == old(self).detached@,
                    self.pend@ == old(self).pend@,
                    self.image_revision@ == old(self).image_revision@,
                    self.retry_at@ == old(self).retry_at@,
                    self.key@ == old(self).key@,
                    self.cell@ == old(self).cell@,
                    self.slot_bucket@ == old(self).slot_bucket@,
                    self.hash@ == old(self).hash@,
                    lru_wf(&self.idle),
                    self.idle.in_list@ == old(self).idle.in_list@,
                    self.high == old(self).high,
                    self.live == old(self).live,
                    self.resident_bytes == old(self).resident_bytes,
                    self.idle_bytes == old(self).idle_bytes,
                    self.peak_bytes == old(self).peak_bytes,
                    self.table_serial == old(self).table_serial,
                ]);
                verus_builtin::decreases(self.high - j);
            });
            self.in_free[j] = false;
            j += 1;
        }

        #[cfg(verus_keep_ghost)]
        proof! {
            lemma_sum_bytes_all_free_tail(self.state@, self.bytes@, mark as int, self.high as int);
            lemma_count_live_all_free_tail(self.state@, mark as int, self.high as int);
            lemma_kept_len_bound(self.state@, kept@, mark as int, self.live as int);
        }

        self.free_list = kept;
        self.high = mark;
        true
    }

    /// True when fewer than `want` open slots (never-used, free, or idle with `refs == 0`) remain.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            self.wf(),
            want >= 0,
        ensures
            (SPEC_MAX_SLOTS - self.high as int) >= want as int ==> !r,
    ))]
    pub fn slots_short(&self, want: i32) -> bool {
        let mut open = (MAX_SLOTS - self.high) as i32;
        if open >= want {
            return false;
        }
        let mut i: usize = 1;
        while i < self.high && open < want {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    1 <= i <= self.high,
                    self.wf(),
                    0 <= open <= want,
                    open <= (MAX_SLOTS - self.high + i - 1) as i32,
                ]);
                verus_builtin::decreases(self.high - i);
            });
            if self.refs[i] == 0 && !self.worn(i) {
                open += 1;
            }
            i += 1;
        }
        open < want
    }
}

#[cfg(verus_keep_ghost)]
verus! {
    /// Count of free slots in `[1, hi)` plus live slots in `[1, hi)` equals `hi - 1`.
    pub proof fn lemma_count_live_plus_free(state: Seq<u8>, hi: int)
        requires
            1 <= hi <= state.len(),
        ensures
            count_live_in(state, 1, hi) <= hi - 1,
        decreases hi,
    {
        if hi > 1 {
            lemma_count_live_plus_free(state, hi - 1);
        }
    }

    pub open spec fn count_in_seq_below(s: Seq<usize>, limit: int) -> int
        decreases s.len(),
    {
        if s.len() == 0 {
            0
        } else {
            count_in_seq_below(s.drop_last(), limit) + if (s.last() as int) < limit { 1int } else { 0int }
        }
    }

    pub proof fn lemma_nodup_free_bound(state: Seq<u8>, kept: Seq<usize>, mark: int)
        requires
            1 <= mark <= state.len(),
            forall|j: int| 0 <= j < kept.len() ==> 1 <= (kept[j] as int) < mark && state[kept[j] as int] == 0,
            forall|j1: int, j2: int| 0 <= j1 < j2 < kept.len() ==> kept[j1] != kept[j2],
        ensures
            count_live_in(state, 1, mark) + kept.len() <= mark - 1,
        decreases kept.len(),
    {
        if kept.len() == 0 {
            lemma_count_live_plus_free(state, mark);
        } else {
            let last = kept.last() as int;
            let rest = kept.drop_last();
            let state2 = state.update(last, 1u8);
            lemma_count_live_update(state, mark, last, 1u8);
            assert forall|j: int| 0 <= j < rest.len() implies 1 <= (rest[j] as int) < mark && state2[rest[j] as int] == 0 by {
                assert(kept[j] != kept[kept.len() - 1]);
            }
            lemma_nodup_free_bound(state2, rest, mark);
        }
    }

    pub proof fn lemma_kept_len_bound(state: Seq<u8>, kept: Seq<usize>, mark: int, live: int)
        requires
            1 <= mark <= state.len(),
            live == count_live_in(state, 1, mark),
            forall|j: int| 0 <= j < kept.len() ==> 1 <= (kept[j] as int) < mark && state[kept[j] as int] == 0,
            forall|j1: int, j2: int| 0 <= j1 < j2 < kept.len() ==> kept[j1] != kept[j2],
        ensures
            live + kept.len() <= mark - 1,
    {
        lemma_nodup_free_bound(state, kept, mark);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key_ascii(s: &str, cell: i32) -> u64 {
        let u16s: Vec<u16> = s.encode_utf16().collect();
        key_of_utf16(&u16s, cell)
    }

    #[test]
    fn key_case_folds_without_corrupting_digits_or_anagrams() {
        assert_ne!(key_ascii("tex_core_0145_d", 0), key_ascii("tex_core_0154_d", 0));
        assert_eq!(key_ascii("TEX_CORE_0145_D", 0), key_ascii("tex_core_0145_d", 0));
        assert_ne!(key_ascii("a", 1), key_ascii("a", 0));
        for d in b'0'..=b'9' {
            assert_eq!(ascii_lower(d), d);
        }
        assert_eq!(ascii_lower(b'A'), b'a');
        assert_eq!(ascii_lower(b'Z'), b'z');
    }

    #[test]
    fn lifecycle_eviction_reset_and_rewind() {
        let mut t = TexTable::new();
        let k1 = key_ascii("tex_a", 0);
        let b1 = hash_bucket(k1);
        let a = t.acquire_new(k1, 0, b1);
        assert_eq!(a.ok, 1);
        assert!(t.valid(a.tex_id));

        // Hit while still Loading & not in flight re-offers (forever-white fix).
        let h = t.acquire_hit(a.slot as usize, 0);
        assert_eq!(h.offer, 1);
        assert_eq!(t.refs[a.slot as usize], 2);

        // Land full chain.
        let l = t.land(a.tex_id, 4096, true);
        assert_eq!(l.accepted, 1);
        assert_eq!(t.resident_bytes, 4096);
        assert_eq!(t.idle_bytes, 0);

        // Release twice -> Idle, handle dropped, bytes moved to idle.
        let r1 = t.release(a.tex_id);
        assert_eq!(r1.became_idle, 0);
        let r2 = t.release(a.tex_id);
        assert_eq!(r2.became_idle, 1);
        assert_eq!(r2.drop_handle, 1);
        assert_eq!(t.resident_bytes, 0);
        assert_eq!(t.idle_bytes, 4096);

        // Re-acquire idle -> resurrected warm & requests remint.
        let h2 = t.acquire_hit(a.slot as usize, 0);
        assert_eq!(h2.resurrected, 1);
        assert_eq!(h2.need_remint, 1);
        assert_eq!(t.resident_bytes, 4096);
        assert_eq!(t.idle_bytes, 0);

        // Reset live slot bumps revision so stale arrival is rejected.
        let old_rev = t.image_revision[a.slot as usize];
        let rst = t.reset_slot(a.slot as usize);
        assert_eq!(rst.reloaded, 1);
        assert!(!t.check_arrival(a.tex_id, old_rev));
        assert!(t.check_arrival(a.tex_id, t.image_revision[a.slot as usize]));

        // Retire invalidates handle and rewind reclaims watermark.
        let ret = t.retire(a.slot as usize);
        assert_eq!(ret.retired, 1);
        assert!(!t.valid(a.tex_id));
        assert!(t.rewind_to(1));
        assert_eq!(t.high, 1);
        assert!(t.free_list.is_empty());
    }

    #[test]
    fn retry_failed_resurrects_held_slot_only_when_due() {
        let mut t = TexTable::new();
        let k = key_ascii("po_hu_m_01_m", 0);
        let b = hash_bucket(k);
        let a = t.acquire_new(k, 0, b);
        assert_eq!(a.ok, 1);
        let s = a.slot as usize;

        // Non-retryable failure (retry_at == 0) never resurrects.
        let f0 = t.fail(s, 0);
        assert_eq!(f0.valid, 1);
        assert_eq!(t.state[s], STATE_FAILED);
        assert_eq!(t.retry_failed(a.tex_id, 10_000), 0);
        assert_eq!(t.state[s], STATE_FAILED);

        // Retryable failure resurrects only once now_ms >= retry_at, without bumping refs.
        let _ = t.fail(s, 5_000);
        assert_eq!(t.state[s], STATE_FAILED);
        assert_eq!(t.retry_failed(a.tex_id, 4_999), 0);
        assert_eq!(t.state[s], STATE_FAILED);
        assert_eq!(t.retry_failed(a.tex_id, 5_000), 1);
        assert_eq!(t.state[s], STATE_LOADING);
        assert_eq!(t.retry_at[s], 0);
        assert_eq!(t.refs[s], 1);

        // Already Loading -> no-op.
        assert_eq!(t.retry_failed(a.tex_id, 6_000), 0);
    }

    /// Every field but the serial, as one comparable value.
    fn all_but_serial(t: &TexTable) -> TexTable {
        let mut c = t.clone();
        c.table_serial = 0;
        c
    }

    fn same_table(a: &TexTable, b: &TexTable) -> bool {
        a.state == b.state
            && a.slot_gen == b.slot_gen
            && a.refs == b.refs
            && a.bytes == b.bytes
            && a.has_name == b.has_name
            && a.has_handle == b.has_handle
            && a.preview == b.preview
            && a.detached == b.detached
            && a.pend == b.pend
            && a.image_revision == b.image_revision
            && a.retry_at == b.retry_at
            && a.key == b.key
            && a.cell == b.cell
            && a.slot_bucket == b.slot_bucket
            && a.hash == b.hash
            && a.free_list == b.free_list
            && a.in_free == b.in_free
            && a.idle.prev == b.idle.prev
            && a.idle.next == b.idle.next
            && a.idle.in_list == b.idle.in_list
            && a.idle.head == b.idle.head
            && a.idle.tail == b.idle.tail
            && a.high == b.high
            && a.live == b.live
            && a.resident_bytes == b.resident_bytes
            && a.idle_bytes == b.idle_bytes
            && a.peak_bytes == b.peak_bytes
            && a.table_serial == b.table_serial
    }

    #[test]
    fn bump_serial_moves_the_serial_by_one_and_nothing_else() {
        let mut t = TexTable::new();
        let k = key_ascii("tex_txi", 0);
        let a = t.acquire_new(k, 0, hash_bucket(k));
        assert_eq!(a.ok, 1);
        assert_eq!(t.land(a.tex_id, 256, true).accepted, 1);
        let before = t.clone();
        let r = t.bump_serial();
        assert_eq!(t.table_serial, before.table_serial + 1);
        assert_eq!(r, t.table_serial);
        assert!(same_table(&all_but_serial(&t), &all_but_serial(&before)));
    }

    #[test]
    fn bump_serial_wraps_like_every_other_transition() {
        let mut t = TexTable::new();
        t.table_serial = i32::MAX;
        assert_eq!(t.bump_serial(), i32::MIN);
        assert_eq!(t.table_serial, i32::MIN);
    }

    /// The fault the transition exists for: a bump kept outside the table was followed by the table's own next
    /// serial, which repeated it. Through the table, a bump and any later transition each show a serial never
    /// shown since the starting stamp.
    #[test]
    fn bump_then_transition_never_repeats_a_shown_serial() {
        let mut t = TexTable::new();
        let mut seen = vec![t.table_serial];
        let k = key_ascii("tex_txi_then_land", 0);
        let a = t.acquire_new(k, 0, hash_bucket(k));
        assert_eq!(a.ok, 1);
        assert!(!seen.contains(&t.table_serial));
        seen.push(t.table_serial);
        for _ in 0..3 {
            t.bump_serial();
            assert!(!seen.contains(&t.table_serial));
            seen.push(t.table_serial);
        }
        assert_eq!(t.land(a.tex_id, 64, true).accepted, 1);
        assert!(!seen.contains(&t.table_serial), "a transition after a bump repeated serial {}", t.table_serial);
        seen.push(t.table_serial);
        assert!(t.drop_handle(a.slot as usize));
        assert!(!seen.contains(&t.table_serial));
    }
}
