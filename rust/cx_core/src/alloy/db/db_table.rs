extern crate alloc;

use alloc::vec;
use alloc::vec::Vec;

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_CAPACITY: usize = 1_048_576;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const INDEX_MASK: u32 = 0xF_FFFF;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GEN_MASK: u32 = 0xFFF;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LIVE_BIT: u32 = 0x8000_0000;
/// On a dead slot that was freed under its last generation: it is never handed out again, because the generations would
/// start over and an id somebody kept from the first tenant would name the new one.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SPENT_BIT: u32 = 0x4000_0000;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RANGE_CLASSES: usize = 17;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DIRTY_CREATED: u32 = 128;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DIRTY_DESTROYED: u32 = 256;

/// Verified core generation-checked handle table, unified single-slot + power-of-two range
/// allocator, and deduplicated dirty list for `SceneDb.DbTable`.
#[derive(Clone, Debug)]
pub struct DbTable {
    pub cap: usize,
    pub slot_gen: Vec<u32>,
    pub free_list: Vec<usize>,
    pub in_free: Vec<bool>,
    pub high: usize,
    pub live: usize,
    pub range_free: Vec<Vec<usize>>,
    pub range_cap: Vec<u32>,
    pub range_in_use: Vec<bool>,
    pub range_in_bin: Vec<bool>,
    pub chunk_owner: Vec<u32>,
    pub range_held: usize,
    pub dirty: Vec<u32>,
    pub dirty_list: Vec<usize>,
    pub dirty_n: usize,
    pub mark_at: Vec<i64>,
    pub mark_clock: i64,
    pub takes: i32,
    /// The last generation a slot is handed out under: [`GEN_MASK`], or less in a test that runs out of them.
    pub gen_last: u32,
    /// Slots taken out of use, those of a run that holds a spent one included.
    pub retired: usize,
}

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExDbTable(DbTable);

    pub open spec fn spec_is_live(g: u32) -> bool {
        (g & LIVE_BIT) != 0u32
    }

    pub open spec fn spec_is_spent(g: u32) -> bool {
        (g & SPENT_BIT) != 0u32
    }

    pub open spec fn spec_pow2(c: int) -> int
        decreases c,
    {
        if c <= 0 {
            1
        } else {
            2 * spec_pow2(c - 1)
        }
    }

    pub proof fn lemma_pow2_bounds(c: int)
        requires
            0 <= c < RANGE_CLASSES as int,
        ensures
            1 <= spec_pow2(c) <= 65536,
    {
        reveal_with_fuel(spec_pow2, 18);
    }

    pub proof fn lemma_pow2_mono(a: int, b: int)
        requires
            0 <= a <= b,
        ensures
            spec_pow2(a) <= spec_pow2(b),
        decreases b - a,
    {
        if a < b {
            lemma_pow2_mono(a, b - 1);
            assert(spec_pow2(b - 1) >= 1) by {
                lemma_pow2_pos(b - 1);
            }
        }
    }

    pub proof fn lemma_pow2_pos(c: int)
        ensures
            spec_pow2(c) >= 1,
        decreases c,
    {
        if c > 0 {
            lemma_pow2_pos(c - 1);
        }
    }

    pub proof fn lemma_pow2_inj(a: int, b: int)
        requires
            0 <= a,
            0 <= b,
            spec_pow2(a) == spec_pow2(b),
        ensures
            a == b,
    {
        if a < b {
            lemma_pow2_mono(a + 1, b);
            lemma_pow2_pos(a);
            assert(spec_pow2(a + 1) == 2 * spec_pow2(a));
            assert(false);
        } else if b < a {
            lemma_pow2_mono(b + 1, a);
            lemma_pow2_pos(b);
            assert(spec_pow2(b + 1) == 2 * spec_pow2(b));
            assert(false);
        }
    }

    pub open spec fn count_live(slot_gen: Seq<u32>, lo: int, hi: int) -> int
        decreases if hi > lo { hi - lo } else { 0 },
    {
        if hi <= lo {
            0
        } else {
            count_live(slot_gen, lo, hi - 1) + if spec_is_live(slot_gen[hi - 1]) { 1int } else { 0int }
        }
    }

    pub proof fn lemma_count_live_bounds(slot_gen: Seq<u32>, lo: int, hi: int)
        requires
            0 <= lo <= hi <= slot_gen.len(),
        ensures
            0 <= count_live(slot_gen, lo, hi) <= hi - lo,
        decreases hi - lo,
    {
        if hi > lo {
            lemma_count_live_bounds(slot_gen, lo, hi - 1);
        }
    }

    pub proof fn lemma_count_live_zero(slot_gen: Seq<u32>, lo: int, hi: int)
        requires
            0 <= lo <= hi <= slot_gen.len(),
            forall|i: int| lo <= i < hi ==> !spec_is_live(slot_gen[i]),
        ensures
            count_live(slot_gen, lo, hi) == 0,
        decreases hi - lo,
    {
        if hi > lo {
            lemma_count_live_zero(slot_gen, lo, hi - 1);
        }
    }

    pub proof fn lemma_count_live_ext(g1: Seq<u32>, g2: Seq<u32>, lo: int, hi: int)
        requires
            0 <= lo <= hi <= g1.len(),
            hi <= g2.len(),
            forall|i: int| lo <= i < hi ==> spec_is_live(g1[i]) == spec_is_live(g2[i]),
        ensures
            count_live(g1, lo, hi) == count_live(g2, lo, hi),
        decreases hi - lo,
    {
        if hi > lo {
            lemma_count_live_ext(g1, g2, lo, hi - 1);
        }
    }

    pub proof fn lemma_count_live_update(slot_gen: Seq<u32>, lo: int, hi: int, idx: int, val: u32)
        requires
            0 <= lo <= idx < hi <= slot_gen.len(),
        ensures
            count_live(slot_gen.update(idx, val), lo, hi)
                == count_live(slot_gen, lo, hi)
                    + (if spec_is_live(val) { 1int } else { 0int })
                    - (if spec_is_live(slot_gen[idx]) { 1int } else { 0int }),
        decreases hi - lo,
    {
        if idx == hi - 1 {
            lemma_count_live_ext(slot_gen.update(idx, val), slot_gen, lo, hi - 1);
        } else {
            lemma_count_live_update(slot_gen, lo, hi - 1, idx, val);
        }
    }

    pub proof fn lemma_count_live_split(slot_gen: Seq<u32>, lo: int, mid: int, hi: int)
        requires
            0 <= lo <= mid <= hi <= slot_gen.len(),
        ensures
            count_live(slot_gen, lo, hi) == count_live(slot_gen, lo, mid) + count_live(slot_gen, mid, hi),
        decreases hi - mid,
    {
        if hi > mid {
            lemma_count_live_split(slot_gen, lo, mid, hi - 1);
        }
    }

    pub proof fn lemma_count_live_singleton(slot_gen: Seq<u32>, idx: int)
        requires
            0 <= idx < slot_gen.len(),
        ensures
            count_live(slot_gen, idx, idx + 1) == if spec_is_live(slot_gen[idx]) { 1int } else { 0int },
    {
        assert(count_live(slot_gen, idx, idx) == 0);
    }

    pub open spec fn sum_range_held(rcap: Seq<u32>, in_use: Seq<bool>, lo: int, hi: int) -> int
        decreases if hi > lo { hi - lo } else { 0 },
    {
        if hi <= lo {
            0
        } else {
            sum_range_held(rcap, in_use, lo, hi - 1)
                + if in_use[hi - 1] { rcap[hi - 1] as int } else { 0int }
        }
    }

    pub proof fn lemma_sum_range_held_nonneg(rcap: Seq<u32>, in_use: Seq<bool>, lo: int, hi: int)
        requires
            0 <= lo <= hi <= rcap.len(),
            hi <= in_use.len(),
        ensures
            sum_range_held(rcap, in_use, lo, hi) >= 0,
        decreases hi - lo,
    {
        if hi > lo {
            lemma_sum_range_held_nonneg(rcap, in_use, lo, hi - 1);
        }
    }

    pub proof fn lemma_sum_range_held_zero(rcap: Seq<u32>, in_use: Seq<bool>, lo: int, hi: int)
        requires
            0 <= lo <= hi <= rcap.len(),
            hi <= in_use.len(),
            forall|i: int| lo <= i < hi ==> !in_use[i],
        ensures
            sum_range_held(rcap, in_use, lo, hi) == 0,
        decreases hi - lo,
    {
        if hi > lo {
            lemma_sum_range_held_zero(rcap, in_use, lo, hi - 1);
        }
    }

    pub proof fn lemma_sum_range_held_ext(
        c1: Seq<u32>, u1: Seq<bool>,
        c2: Seq<u32>, u2: Seq<bool>,
        lo: int, hi: int,
    )
        requires
            0 <= lo <= hi <= c1.len(),
            hi <= u1.len(),
            hi <= c2.len(),
            hi <= u2.len(),
            forall|i: int| lo <= i < hi ==> c1[i] == c2[i] && u1[i] == u2[i],
        ensures
            sum_range_held(c1, u1, lo, hi) == sum_range_held(c2, u2, lo, hi),
        decreases hi - lo,
    {
        if hi > lo {
            lemma_sum_range_held_ext(c1, u1, c2, u2, lo, hi - 1);
        }
    }

    pub proof fn lemma_sum_range_held_update(
        rcap: Seq<u32>, in_use: Seq<bool>, lo: int, hi: int, idx: int, new_cap: u32, new_use: bool,
    )
        requires
            0 <= lo <= idx < hi <= rcap.len(),
            hi <= in_use.len(),
        ensures
            sum_range_held(rcap.update(idx, new_cap), in_use.update(idx, new_use), lo, hi)
                == sum_range_held(rcap, in_use, lo, hi)
                    + (if new_use { new_cap as int } else { 0int })
                    - (if in_use[idx] { rcap[idx] as int } else { 0int }),
        decreases hi - lo,
    {
        if idx == hi - 1 {
            lemma_sum_range_held_ext(
                rcap.update(idx, new_cap), in_use.update(idx, new_use),
                rcap, in_use, lo, hi - 1,
            );
        } else {
            lemma_sum_range_held_update(rcap, in_use, lo, hi - 1, idx, new_cap, new_use);
        }
    }

    pub proof fn lemma_sum_range_held_split(rcap: Seq<u32>, in_use: Seq<bool>, lo: int, mid: int, hi: int)
        requires
            0 <= lo <= mid <= hi <= rcap.len(),
            hi <= in_use.len(),
        ensures
            sum_range_held(rcap, in_use, lo, hi)
                == sum_range_held(rcap, in_use, lo, mid) + sum_range_held(rcap, in_use, mid, hi),
        decreases hi - mid,
    {
        if hi > mid {
            lemma_sum_range_held_split(rcap, in_use, lo, mid, hi - 1);
        }
    }

    pub proof fn lemma_sum_range_held_singleton(rcap: Seq<u32>, in_use: Seq<bool>, idx: int)
        requires
            0 <= idx < rcap.len(),
            idx < in_use.len(),
        ensures
            sum_range_held(rcap, in_use, idx, idx + 1)
                == if in_use[idx] { rcap[idx] as int } else { 0int },
    {
        assert(sum_range_held(rcap, in_use, idx, idx) == 0);
    }

    /// Every in-use chunk covers `rcap[h]` distinct slots inside `1..high`, so the sum of their
    /// capacities never exceeds `high - 1` (and therefore never overflows `usize`).
    pub proof fn lemma_sum_range_held_le_span(
        rcap: Seq<u32>, in_use: Seq<bool>, owner: Seq<u32>, lo: int, hi: int,
    )
        requires
            1 <= lo <= hi <= rcap.len(),
            hi <= in_use.len(),
            hi <= owner.len(),
            forall|h: int| lo <= h < hi && in_use[h] ==> (
                rcap[h] > 0
                && h + (rcap[h] as int) <= hi
                && forall|j: int| h <= j < h + (rcap[h] as int) ==> owner[j] as int == h
            ),
            forall|i: int| lo <= i < hi ==> (
                owner[i] == 0
                || (lo <= (owner[i] as int) <= i && (owner[i] as int) < hi)
            ),
        ensures
            sum_range_held(rcap, in_use, lo, hi) <= hi - lo,
    {
        lemma_sum_range_held_set_bound(rcap, in_use, owner, lo, hi, hi);
    }

    proof fn lemma_sum_range_held_set_bound(
        rcap: Seq<u32>, in_use: Seq<bool>, owner: Seq<u32>, lo: int, cur: int, hi: int,
    )
        requires
            1 <= lo <= cur <= hi <= rcap.len(),
            hi <= in_use.len(),
            hi <= owner.len(),
            forall|h: int| lo <= h < cur && in_use[h] ==> (
                rcap[h] > 0
                && h + (rcap[h] as int) <= hi
                && forall|j: int| h <= j < h + (rcap[h] as int) ==> owner[j] as int == h
            ),
        ensures
            ({
                let used: Set<int> = vstd::set_lib::set_int_range(lo, hi).filter(|x: int|
                    lo <= (owner[x] as int) < cur
                    && in_use[owner[x] as int]
                    && (owner[x] as int) <= x < (owner[x] as int) + (rcap[owner[x] as int] as int)
                );
                sum_range_held(rcap, in_use, lo, cur) == used.len() as int
                    && used.len() as int <= hi - lo
            }),
        decreases cur - lo,
    {
        let s_all: Set<int> = vstd::set_lib::set_int_range(lo, hi);
        vstd::set_lib::lemma_int_range(lo, hi);
        let used: Set<int> = s_all.filter(|x: int|
            lo <= (owner[x] as int) < cur
            && in_use[owner[x] as int]
            && (owner[x] as int) <= x < (owner[x] as int) + (rcap[owner[x] as int] as int)
        );
        assert(used.subset_of(s_all));
        vstd::set_lib::lemma_len_subset(used, s_all);
        if cur == lo {
            assert(used =~= Set::<int>::empty());
        } else {
            let h = cur - 1;
            lemma_sum_range_held_set_bound(rcap, in_use, owner, lo, h, hi);
            let prev: Set<int> = s_all.filter(|x: int|
                lo <= (owner[x] as int) < h
                && in_use[owner[x] as int]
                && (owner[x] as int) <= x < (owner[x] as int) + (rcap[owner[x] as int] as int)
            );
            if !in_use[h] {
                assert(used =~= prev);
            } else {
                let chunk: Set<int> = vstd::set_lib::set_int_range(h, h + (rcap[h] as int));
                vstd::set_lib::lemma_int_range(h, h + (rcap[h] as int));
                assert(chunk.len() == rcap[h] as nat);
                assert(prev.disjoint(chunk)) by {
                    assert forall|x: int| !(prev.contains(x) && chunk.contains(x)) by {
                        if chunk.contains(x) {
                            assert(owner[x] as int == h);
                        }
                    }
                }
                assert(used =~= prev.union(chunk)) by {
                    assert forall|x: int| used.contains(x) <==> prev.union(chunk).contains(x) by {
                        if chunk.contains(x) {
                            assert(owner[x] as int == h);
                            assert(lo <= x < hi);
                        }
                    }
                }
                vstd::set_lib::lemma_set_disjoint_lens(prev, chunk);
            }
        }
    }

    /// Pigeonhole for the dirty list: if `dirty_list[0..n]` are distinct elements of `0..cap`
    /// and `i < cap` is not in `dirty_list[0..n]`, then `n < cap`.
    pub proof fn lemma_distinct_seq_has_room(seq: Seq<usize>, n: int, cap: int, missing: int)
        requires
            0 <= n <= seq.len(),
            0 <= missing < cap,
            forall|k: int| 0 <= k < n ==> (seq[k] as int) < cap && (seq[k] as int) != missing,
            forall|a: int, b: int| 0 <= a < b < n ==> seq[a] != seq[b],
        ensures
            n < cap,
    {
        let full: Set<int> = vstd::set_lib::set_int_range(0, cap);
        vstd::set_lib::lemma_int_range(0, cap);
        lemma_seq_prefix_set_len(seq, n, cap);
        let img: Set<int> = full.filter(|x: int| exists|k: int| 0 <= k < n && seq[k] as int == x);
        assert(img.subset_of(full.remove(missing))) by {
            assert forall|x: int| img.contains(x) implies full.remove(missing).contains(x) by {
                let k = choose|k: int| 0 <= k < n && seq[k] as int == x;
                assert((seq[k] as int) < cap && (seq[k] as int) != missing);
            }
        }
        vstd::set_lib::lemma_len_subset(img, full.remove(missing));
        assert(full.contains(missing));
        assert(full.remove(missing).len() == (cap - 1) as nat);
    }

    proof fn lemma_seq_prefix_set_len(seq: Seq<usize>, n: int, cap: int)
        requires
            0 <= n <= seq.len(),
            forall|k: int| 0 <= k < n ==> (seq[k] as int) < cap,
            forall|a: int, b: int| 0 <= a < b < n ==> seq[a] != seq[b],
        ensures
            ({
                let img: Set<int> = vstd::set_lib::set_int_range(0, cap).filter(
                    |x: int| exists|k: int| 0 <= k < n && seq[k] as int == x
                );
                img.len() == n as nat
            }),
        decreases n,
    {
        let full: Set<int> = vstd::set_lib::set_int_range(0, cap);
        let img: Set<int> = full.filter(|x: int| exists|k: int| 0 <= k < n && seq[k] as int == x);
        if n == 0 {
            assert(img =~= Set::<int>::empty());
        } else {
            lemma_seq_prefix_set_len(seq, n - 1, cap);
            let prev: Set<int> = full.filter(|x: int| exists|k: int| 0 <= k < n - 1 && seq[k] as int == x);
            let last = seq[n - 1] as int;
            assert(!prev.contains(last)) by {
                if prev.contains(last) {
                    let k = choose|k: int| 0 <= k < n - 1 && seq[k] as int == last;
                    assert(seq[k] == seq[n - 1]);
                }
            }
            assert(img =~= prev.insert(last)) by {
                assert forall|x: int| img.contains(x) <==> prev.insert(last).contains(x) by {
                    if img.contains(x) {
                        let k = choose|k: int| 0 <= k < n && seq[k] as int == x;
                        if k == n - 1 {
                            assert(x == last);
                        } else {
                            assert(prev.contains(x));
                        }
                    } else if prev.insert(last).contains(x) {
                        if x == last {
                            assert(seq[n - 1] as int == x);
                            assert(full.contains(x));
                        } else {
                            let k = choose|k: int| 0 <= k < n - 1 && seq[k] as int == x;
                            assert(0 <= k < n && seq[k] as int == x);
                        }
                    }
                }
            }
        }
    }

    pub open spec fn lengths_wf(t: &DbTable) -> bool {
        1 <= t.cap <= MAX_CAPACITY
        && 1 <= t.high <= t.cap
        && t.slot_gen@.len() == t.cap as int
        && t.in_free@.len() == t.cap as int
        && t.range_free@.len() == RANGE_CLASSES as int
        && t.range_cap@.len() == t.cap as int
        && t.range_in_use@.len() == t.cap as int
        && t.range_in_bin@.len() == t.cap as int
        && t.chunk_owner@.len() == t.cap as int
        && t.dirty@.len() == t.cap as int
        && t.dirty_list@.len() == t.cap as int
        && t.dirty_n <= t.cap
        && t.mark_at@.len() == t.cap as int
        && 2 <= t.gen_last <= GEN_MASK
        && !spec_is_live(t.slot_gen@[0])
        && !t.in_free@[0]
        && t.chunk_owner@[0] == 0u32
        && t.range_cap@[0] == 0u32
        && !t.range_in_use@[0]
        && !t.range_in_bin@[0]
    }

    #[verifier::opaque]
    pub open spec fn dirty_wf(cap: int, dirty: Seq<u32>, dirty_list: Seq<usize>, dirty_n: int) -> bool {
        dirty.len() == cap
        && dirty_list.len() == cap
        && 0 <= dirty_n <= cap
        && (forall|k: int| 0 <= k < dirty_n ==>
            (#[trigger] dirty_list[k] as int) < cap
            && dirty[dirty_list[k] as int] != 0u32)
        && (forall|a: int, b: int| 0 <= a < b < dirty_n ==>
            dirty_list[a] != dirty_list[b])
        && (forall|i: int| 0 <= i < cap && (#[trigger] dirty[i]) != 0u32 ==>
            exists|k: int| 0 <= k < dirty_n && dirty_list[k] as int == i)
    }

    #[verifier::opaque]
    pub open spec fn free_list_wf(cap: int, high: int, free_list: Seq<usize>, in_free: Seq<bool>) -> bool {
        in_free.len() == cap
        && (forall|k: int| 0 <= k < free_list.len() ==> {
            let idx = #[trigger] free_list[k] as int;
            1 <= idx < high && in_free[idx]
        })
        && (forall|a: int, b: int| 0 <= a < b < free_list.len() ==>
            free_list[a] != free_list[b])
        && (forall|i: int| 1 <= i < high && (#[trigger] in_free[i]) ==>
            exists|k: int| 0 <= k < free_list.len() && free_list[k] as int == i)
    }

    #[verifier::opaque]
    pub open spec fn range_bins_wf(
        cap: int,
        high: int,
        range_free: Seq<Vec<usize>>,
        range_cap: Seq<u32>,
        range_in_use: Seq<bool>,
        range_in_bin: Seq<bool>,
    ) -> bool {
        range_free.len() == RANGE_CLASSES as int
        && range_cap.len() == cap
        && range_in_use.len() == cap
        && range_in_bin.len() == cap
        && (forall|c: int, k: int|
            0 <= c < RANGE_CLASSES as int && 0 <= k < range_free[c]@.len() ==> {
                let h = (#[trigger] range_free[c]@[k]) as int;
                1 <= h < high
                && h + spec_pow2(c) <= high
                && range_cap[h] as int == spec_pow2(c)
                && range_in_bin[h]
                && !range_in_use[h]
            })
        && (forall|c: int, a: int, b: int|
            0 <= c < RANGE_CLASSES as int && 0 <= a < b < range_free[c]@.len() ==>
                range_free[c]@[a] != range_free[c]@[b])
        && (forall|h: int| 1 <= h < high && (#[trigger] range_in_bin[h]) ==>
            exists|c: int, k: int|
                0 <= c < RANGE_CLASSES as int
                && 0 <= k < range_free[c]@.len()
                && range_free[c]@[k] as int == h
                && range_cap[h] as int == spec_pow2(c))
    }

    #[verifier::opaque]
    pub open spec fn slots_wf(
        cap: int,
        high: int,
        slot_gen: Seq<u32>,
        in_free: Seq<bool>,
        chunk_owner: Seq<u32>,
        range_cap: Seq<u32>,
        range_in_use: Seq<bool>,
        range_in_bin: Seq<bool>,
    ) -> bool {
        slot_gen.len() == cap
        && in_free.len() == cap
        && chunk_owner.len() == cap
        && range_cap.len() == cap
        && range_in_use.len() == cap
        && range_in_bin.len() == cap
        && 1 <= high <= cap
        && (forall|i: int|
            #![trigger slot_gen[i]]
            #![trigger chunk_owner[i]]
            high <= i < cap ==>
                !spec_is_live(slot_gen[i])
                && !in_free[i]
                && chunk_owner[i] == 0u32
                && range_cap[i] == 0u32
                && !range_in_use[i]
                && !range_in_bin[i])
        && (forall|i: int| 1 <= i < high && (#[trigger] chunk_owner[i]) == 0u32 ==>
            range_cap[i] == 0u32
            && !range_in_use[i]
            && !range_in_bin[i]
            && (spec_is_live(slot_gen[i]) ==> !in_free[i])
            && (spec_is_live(slot_gen[i]) || in_free[i] || spec_is_spent(slot_gen[i])))
        && (forall|i: int| 1 <= i < high && (#[trigger] chunk_owner[i]) != 0u32 ==> {
            let h = chunk_owner[i] as int;
            1 <= h <= i < high
            && range_cap[h] > 0u32
            && h + (range_cap[h] as int) <= high
            && i < h + (range_cap[h] as int)
            && (exists|c: int| 0 <= c < RANGE_CLASSES as int && range_cap[h] as int == spec_pow2(c))
            && !(range_in_use[h] && range_in_bin[h])
            && !in_free[i]
            && (i != h ==> range_cap[i] == 0u32 && !range_in_use[i] && !range_in_bin[i])
            && (range_in_bin[h] ==> !spec_is_live(slot_gen[i]))
        })
        && (forall|h: int| 1 <= h < high && (#[trigger] range_cap[h]) > 0u32 ==> {
            let ccap = range_cap[h] as int;
            h + ccap <= high
            && chunk_owner[h] as int == h
            && (forall|j: int| h <= j < h + ccap ==> (#[trigger] chunk_owner[j]) as int == h)
        })
    }

    pub open spec fn db_table_wf(t: &DbTable) -> bool {
        lengths_wf(t)
        && dirty_wf(t.cap as int, t.dirty@, t.dirty_list@, t.dirty_n as int)
        && free_list_wf(t.cap as int, t.high as int, t.free_list@, t.in_free@)
        && range_bins_wf(t.cap as int, t.high as int, t.range_free@, t.range_cap@, t.range_in_use@, t.range_in_bin@)
        && slots_wf(t.cap as int, t.high as int, t.slot_gen@, t.in_free@, t.chunk_owner@, t.range_cap@, t.range_in_use@, t.range_in_bin@)
        && t.live as int == count_live(t.slot_gen@, 1, t.high as int)
        && t.range_held as int == sum_range_held(t.range_cap@, t.range_in_use@, 1, t.high as int)
    }

    /// A run's slot may change its generation word, and live unless its run is in a bin.
    pub proof fn lemma_slots_wf_set_gen(
        cap: int,
        high: int,
        slot_gen: Seq<u32>,
        in_free: Seq<bool>,
        owner: Seq<u32>,
        rcap: Seq<u32>,
        in_use: Seq<bool>,
        in_bin: Seq<bool>,
        idx: int,
        val: u32,
    )
        requires
            slots_wf(cap, high, slot_gen, in_free, owner, rcap, in_use, in_bin),
            1 <= idx < high,
            owner[idx] != 0u32,
            spec_is_live(val) ==> !in_bin[owner[idx] as int],
        ensures
            slots_wf(cap, high, slot_gen.update(idx, val), in_free, owner, rcap, in_use, in_bin),
    {
        reveal(slots_wf);
        let new_gen = slot_gen.update(idx, val);
        assert forall|i: int| high <= i < cap implies
            !spec_is_live(#[trigger] new_gen[i])
            && !in_free[i]
            && owner[i] == 0u32
            && rcap[i] == 0u32
            && !in_use[i]
            && !in_bin[i] by {
            assert(new_gen[i] == slot_gen[i]);
        }
        assert forall|i: int| 1 <= i < high && (#[trigger] owner[i]) == 0u32 implies
            rcap[i] == 0u32
            && !in_use[i]
            && !in_bin[i]
            && (spec_is_live(new_gen[i]) ==> !in_free[i])
            && (spec_is_live(new_gen[i]) || in_free[i] || spec_is_spent(new_gen[i])) by {
            assert(new_gen[i] == slot_gen[i]);
        }
        assert forall|i: int| 1 <= i < high && (#[trigger] owner[i]) != 0u32 && in_bin[owner[i] as int] implies
            !spec_is_live(new_gen[i]) by {
            if i != idx {
                assert(new_gen[i] == slot_gen[i]);
            }
        }
    }

    /// Dropping a dead top chunk `[h, old_high)` preserves `slots_wf` for the prefix `1..h`.
    pub proof fn lemma_slots_wf_drop_top_chunk(
        cap: int,
        old_high: int,
        h: int,
        chunk_cap: int,
        slot_gen: Seq<u32>,
        in_free: Seq<bool>,
        old_owner: Seq<u32>,
        old_rcap: Seq<u32>,
        old_use: Seq<bool>,
        old_bin: Seq<bool>,
    )
        requires
            slots_wf(cap, old_high, slot_gen, in_free, old_owner, old_rcap, old_use, old_bin),
            1 <= h < old_high,
            chunk_cap > 0,
            h + chunk_cap == old_high,
            old_rcap[h] as int == chunk_cap,
            forall|x: int| h <= x < old_high ==> !spec_is_live(#[trigger] slot_gen[x]),
        ensures
            ({
                let new_owner = old_owner.subrange(0, h).add(Seq::new((cap - h) as nat, |_i: int| 0u32));
                let new_rcap = old_rcap.update(h, 0u32);
                let new_use = old_use.update(h, false);
                let new_bin = old_bin.update(h, false);
                slots_wf(cap, h, slot_gen, in_free, new_owner, new_rcap, new_use, new_bin)
                && (forall|x: int| h <= x < old_high ==> !#[trigger] in_free[x])
                && (forall|x: int| h <= x < old_high ==> (#[trigger] old_owner[x]) as int == h)
                && (forall|x: int| h <= x < old_high ==> (#[trigger] new_rcap[x]) == 0u32)
                && (forall|x: int| h <= x < old_high ==> !#[trigger] new_use[x])
                && (forall|x: int| h <= x < old_high ==> !#[trigger] new_bin[x])
                && (forall|x: int| old_high <= x < cap ==> (#[trigger] old_owner[x]) == 0u32)
            }),
    {
        reveal(slots_wf);
        let new_owner = old_owner.subrange(0, h).add(Seq::new((cap - h) as nat, |_i: int| 0u32));
        let new_rcap = old_rcap.update(h, 0u32);
        let new_use = old_use.update(h, false);
        let new_bin = old_bin.update(h, false);
        assert(old_owner[h] as int == h);
        assert forall|x: int| h <= x < old_high implies
            old_owner[x] as int == h
            && !in_free[x]
            && new_rcap[x] == 0u32
            && !new_use[x]
            && !new_bin[x] by {
            assert(old_owner[x] as int == h);
        }
        assert forall|x: int| h <= x < cap implies
            !spec_is_live(#[trigger] slot_gen[x])
            && !in_free[x]
            && new_owner[x] == 0u32
            && new_rcap[x] == 0u32
            && !new_use[x]
            && !new_bin[x] by {
            if x < old_high {
                assert(old_owner[x] as int == h);
            }
        }
        assert forall|i: int| 1 <= i < h && (#[trigger] new_owner[i]) != 0u32 implies {
            let h2 = new_owner[i] as int;
            1 <= h2 <= i < h
            && new_rcap[h2] > 0u32
            && h2 + (new_rcap[h2] as int) <= h
            && i < h2 + (new_rcap[h2] as int)
            && (exists|c2: int| 0 <= c2 < RANGE_CLASSES as int && new_rcap[h2] as int == spec_pow2(c2))
            && !(new_use[h2] && new_bin[h2])
            && !in_free[i]
            && (i != h2 ==> new_rcap[i] == 0u32 && !new_use[i] && !new_bin[i])
            && (new_bin[h2] ==> !spec_is_live(slot_gen[i]))
        } by {
            let h2 = new_owner[i] as int;
            assert(old_owner[i] as int == h2);
            if h2 + (old_rcap[h2] as int) > h {
                assert(old_owner[h] as int == h2);
            }
        }
        assert forall|h2: int| 1 <= h2 < h && (#[trigger] new_rcap[h2]) > 0u32 implies {
            let ccap = new_rcap[h2] as int;
            h2 + ccap <= h
            && new_owner[h2] as int == h2
            && (forall|j2: int| h2 <= j2 < h2 + ccap ==> (#[trigger] new_owner[j2]) as int == h2)
        } by {
            let ccap = old_rcap[h2] as int;
            if h2 + ccap > h {
                assert(old_owner[h] as int == h2);
            }
        }
    }
}

/// Exact power of two for size class `c in 0..RANGE_CLASSES`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        c < RANGE_CLASSES,
    ensures
        r as int == spec_pow2(c as int),
        1 <= r <= 65536,
))]
pub fn pow2(c: usize) -> usize {
    let r = match c {
        0 => 1,
        1 => 2,
        2 => 4,
        3 => 8,
        4 => 16,
        5 => 32,
        6 => 64,
        7 => 128,
        8 => 256,
        9 => 512,
        10 => 1024,
        11 => 2048,
        12 => 4096,
        13 => 8192,
        14 => 16384,
        15 => 32768,
        16 => 65536,
        _ => 0,
    };
    #[cfg(verus_keep_ghost)]
    proof! {
        reveal_with_fuel(spec_pow2, 18);
    }
    r
}

/// Smallest size class `c` such that `2^c >= n`, or `RANGE_CLASSES` if `n > 65536`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <= RANGE_CLASSES,
        r < RANGE_CLASSES ==> n as int <= spec_pow2(r as int),
        r > 0 ==> spec_pow2((r - 1) as int) < n as int,
        r == RANGE_CLASSES <==> n > 65536,
))]
pub fn class_of(n: usize) -> usize {
    let mut c: usize = 0;
    while c < RANGE_CLASSES && pow2(c) < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                c <= RANGE_CLASSES,
                c > 0 ==> spec_pow2((c - 1) as int) < n as int,
            ]);
            verus_builtin::decreases(RANGE_CLASSES - c);
        });
        c += 1;
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        reveal_with_fuel(spec_pow2, 18);
    }
    c
}

/// Compose a `DbId` (`(slot_gen & 0xFFF) << 20 | index`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        index < MAX_CAPACITY,
    ensures
        (r & INDEX_MASK) == index as u32,
        (r >> 20u32) == (gen_word & GEN_MASK),
        index > 0 ==> r != 0u32,
))]
pub fn make_db_id(index: usize, gen_word: u32) -> u32 {
    let idx = index as u32;
    let g = (gen_word & 0xFFFu32) << 20u32;
    let r = g | idx;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((r & 0xF_FFFFu32) == idx) by (bit_vector)
            requires idx < 0x10_0000u32, g == ((gen_word & 0xFFFu32) << 20u32), r == (g | idx);
        assert((r >> 20u32) == (gen_word & 0xFFFu32)) by (bit_vector)
            requires idx < 0x10_0000u32, g == ((gen_word & 0xFFFu32) << 20u32), r == (g | idx);
        assert(idx > 0u32 ==> r != 0u32) by (bit_vector)
            requires idx < 0x10_0000u32, g == ((gen_word & 0xFFFu32) << 20u32), r == (g | idx);
    }
    r
}

/// Set the live bit while keeping the 12-bit generation intact.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        spec_is_live(r),
        (r & GEN_MASK) == (g & GEN_MASK),
))]
pub fn set_live(g: u32) -> u32 {
    let r = g | 0x8000_0000u32;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((r & 0x8000_0000u32) != 0u32 && (r & 0xFFFu32) == (g & 0xFFFu32)) by (bit_vector)
            requires r == (g | 0x8000_0000u32);
    }
    r
}

/// Set the live bit and bump generation `0 -> 1` (used by `AllocRange`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        spec_is_live(r),
        1u32 <= (r & GEN_MASK) && (r & GEN_MASK) <= 4095u32,
))]
pub fn set_live_nonzero_gen(g: u32) -> u32 {
    let g1 = g | 0x8000_0000u32;
    let r = if (g1 & 0xFFFu32) == 0u32 { g1 | 1u32 } else { g1 };
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((r & 0x8000_0000u32) != 0u32 && 1u32 <= (r & 0xFFFu32) && (r & 0xFFFu32) <= 4095u32) by (bit_vector)
            requires g1 == (g | 0x8000_0000u32), r == if (g1 & 0xFFFu32) == 0u32 { g1 | 1u32 } else { g1 };
    }
    r
}

/// Clear the live bit and advance the 12-bit generation, or mark the slot spent when `last` was its generation.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        2 <= last <= GEN_MASK,
    ensures
        !spec_is_live(r),
        spec_is_spent(r) <==> (g & GEN_MASK) >= last,
        !spec_is_spent(r) ==> (r & GEN_MASK) == (g & GEN_MASK) + 1,
))]
pub fn bump_dead(g: u32, last: u32) -> u32 {
    let low = g & 0xFFFu32;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(low <= 0xFFFu32) by (bit_vector)
            requires low == (g & 0xFFFu32);
    }
    if low >= last {
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(((low | 0x4000_0000u32) & 0x8000_0000u32) == 0u32 && ((low | 0x4000_0000u32) & 0x4000_0000u32) != 0u32) by (bit_vector)
                requires low <= 0xFFFu32;
        }
        return low | SPENT_BIT;
    }
    let r = low + 1u32;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((r & 0x8000_0000u32) == 0u32 && (r & 0x4000_0000u32) == 0u32 && (r & 0xFFFu32) == r) by (bit_vector)
            requires r <= 0xFFFu32;
    }
    r
}

/// Construct a new empty `DbTable` of capacity `cap` (`1 <= cap <= MAX_CAPACITY`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(t =>
    requires
        1 <= cap <= MAX_CAPACITY,
    ensures
        db_table_wf(&t),
        t.cap == cap,
        t.high == 1,
        t.live == 0,
        t.range_held == 0,
        t.dirty_n == 0,
))]
pub fn new_db_table(cap: usize) -> DbTable {
    let mut range_free: Vec<Vec<usize>> = Vec::new();
    let mut c: usize = 0;
    while c < RANGE_CLASSES {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                c <= RANGE_CLASSES,
                range_free@.len() == c as int,
                forall|j: int| 0 <= j < c as int ==> range_free@[j]@.len() == 0,
            ]);
            verus_builtin::decreases(RANGE_CLASSES - c);
        });
        range_free.push(Vec::new());
        c += 1;
    }
    let t = DbTable {
        cap,
        slot_gen: vec![0u32; cap],
        free_list: Vec::new(),
        in_free: vec![false; cap],
        high: 1,
        live: 0,
        range_free,
        range_cap: vec![0u32; cap],
        range_in_use: vec![false; cap],
        range_in_bin: vec![false; cap],
        chunk_owner: vec![0u32; cap],
        range_held: 0,
        dirty: vec![0u32; cap],
        dirty_list: vec![0usize; cap],
        dirty_n: 0,
        mark_at: vec![0i64; cap],
        mark_clock: 0,
        takes: 0,
        gen_last: GEN_MASK,
        retired: 0,
    };
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(!spec_is_live(0u32)) by (bit_vector);
        reveal(dirty_wf);
        reveal(free_list_wf);
        reveal(range_bins_wf);
        reveal(slots_wf);
    }
    t
}

impl DbTable {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn new(cap: usize) -> Self {
        let clamped = if cap < 1 {
            1
        } else if cap > MAX_CAPACITY {
            MAX_CAPACITY
        } else {
            cap
        };
        new_db_table(clamped)
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            db_table_wf(self),
        ensures
            r <==> ({
                let idx = (id & INDEX_MASK) as int;
                let g = (id >> 20u32);
                idx != 0 && idx < self.cap as int && spec_is_live(self.slot_gen@[idx]) && (self.slot_gen@[idx] & GEN_MASK) == g
            }),
    ))]
    pub fn valid(&self, id: u32) -> bool {
        let i = (id & INDEX_MASK) as usize;
        if i == 0 || i >= self.cap {
            return false;
        }
        let g = self.slot_gen[i];
        (g & LIVE_BIT) != 0u32 && (g & GEN_MASK) == (id >> 20u32)
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            db_table_wf(self),
            i < self.cap,
        ensures
            r == spec_is_live(self.slot_gen@[i as int]),
    ))]
    pub fn live_at(&self, i: usize) -> bool {
        (self.slot_gen[i] & LIVE_BIT) != 0u32
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            db_table_wf(self),
            i < self.cap,
        ensures
            (r & INDEX_MASK) == i as u32,
            (r >> 20u32) == (self.slot_gen@[i as int] & GEN_MASK),
    ))]
    pub fn id_at(&self, i: usize) -> u32 {
        make_db_id(i, self.slot_gen[i])
    }

    /// OR `d` into slot `i`'s dirty bits; on the clean -> dirty transition, append `i` once to
    /// `dirty_list` (provably never overflowing `cap`).
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            db_table_wf(old(self)),
            i < old(self).cap,
            d != 0u32,
        ensures
            db_table_wf(final(self)),
            final(self).cap == old(self).cap,
            final(self).high == old(self).high,
            final(self).live == old(self).live,
            final(self).range_held == old(self).range_held,
            final(self).slot_gen@ == old(self).slot_gen@,
            final(self).free_list@ == old(self).free_list@,
            final(self).in_free@ == old(self).in_free@,
            final(self).range_free@ == old(self).range_free@,
            final(self).range_cap@ == old(self).range_cap@,
            final(self).range_in_use@ == old(self).range_in_use@,
            final(self).range_in_bin@ == old(self).range_in_bin@,
            final(self).chunk_owner@ == old(self).chunk_owner@,
            final(self).dirty@[i as int] == (old(self).dirty@[i as int] | d),
            final(self).dirty@[i as int] != 0u32,
            final(self).takes == old(self).takes,
    ))]
    pub fn mark(&mut self, i: usize, d: u32) {
        let cur_d = self.dirty[i];
        let next_d = cur_d | d;
        #[cfg(verus_keep_ghost)]
        proof! {
            reveal(dirty_wf);
            assert(next_d != 0u32) by (bit_vector)
                requires d != 0u32, next_d == (cur_d | d);
        }
        if cur_d == 0u32 {
            #[cfg(verus_keep_ghost)]
            proof! {
                lemma_distinct_seq_has_room(self.dirty_list@, self.dirty_n as int, self.cap as int, i as int);
            }
            let pos = self.dirty_n;
            self.dirty_list[pos] = i;
            self.dirty_n = pos + 1;
        }
        self.dirty[i] = next_d;
        self.mark_clock = self.mark_clock.wrapping_add(1);
        self.mark_at[i] = self.mark_clock;
        #[cfg(verus_keep_ghost)]
        proof! {
            reveal(dirty_wf);
            assert forall|a: int, b: int| 0 <= a < b < self.dirty_n as int implies
                self.dirty_list@[a] != self.dirty_list@[b] by {
                if old(self).dirty@[i as int] == 0u32 && b == old(self).dirty_n as int {
                    assert(old(self).dirty@[old(self).dirty_list@[a] as int] != 0u32);
                    assert(self.dirty_list@[b] == i);
                }
            }
            assert forall|j: int| 0 <= j < self.cap as int && self.dirty@[j] != 0u32 implies
                exists|k: int| 0 <= k < self.dirty_n as int && self.dirty_list@[k] as int == j by {
                if j == i as int {
                    if old(self).dirty@[i as int] == 0u32 {
                        let k = old(self).dirty_n as int;
                        assert(0 <= k < self.dirty_n as int && self.dirty_list@[k] as int == i as int);
                    } else {
                        let k = choose|k: int| 0 <= k < old(self).dirty_n as int && old(self).dirty_list@[k] as int == j;
                        assert(0 <= k < self.dirty_n as int && self.dirty_list@[k] as int == j);
                    }
                } else {
                    let k = choose|k: int| 0 <= k < old(self).dirty_n as int && old(self).dirty_list@[k] as int == j;
                    assert(0 <= k < self.dirty_n as int && self.dirty_list@[k] as int == j);
                }
            }
        }
    }

    /// Clear all dirty bits in O(`dirty_n`) and prove every slot in `0..cap` is now clean.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            db_table_wf(old(self)),
        ensures
            db_table_wf(final(self)),
            final(self).dirty_n == 0,
            forall|i: int| 0 <= i < final(self).cap as int ==> final(self).dirty@[i] == 0u32,
            final(self).cap == old(self).cap,
            final(self).high == old(self).high,
            final(self).live == old(self).live,
            final(self).range_held == old(self).range_held,
            final(self).slot_gen@ == old(self).slot_gen@,
    ))]
    pub fn take_dirty(&mut self) {
        #[cfg(verus_keep_ghost)]
        proof! {
            reveal(dirty_wf);
        }
        let n = self.dirty_n;
        let mut k: usize = 0;
        while k < n {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    k <= n,
                    n == self.dirty_n,
                    n <= self.cap,
                    lengths_wf(self),
                    free_list_wf(self.cap as int, self.high as int, self.free_list@, self.in_free@),
                    range_bins_wf(self.cap as int, self.high as int, self.range_free@, self.range_cap@, self.range_in_use@, self.range_in_bin@),
                    slots_wf(self.cap as int, self.high as int, self.slot_gen@, self.in_free@, self.chunk_owner@, self.range_cap@, self.range_in_use@, self.range_in_bin@),
                    self.cap == old(self).cap,
                    self.high == old(self).high,
                    self.live == old(self).live,
                    self.range_held == old(self).range_held,
                    self.slot_gen@ == old(self).slot_gen@,
                    self.range_cap@ == old(self).range_cap@,
                    self.range_in_use@ == old(self).range_in_use@,
                    self.dirty@.len() == self.cap as int,
                    self.dirty_list@.len() == self.cap as int,
                    self.dirty_list@ == old(self).dirty_list@,
                    forall|j: int| 0 <= j < n as int ==> (self.dirty_list@[j] as int) < self.cap as int,
                    forall|a: int, b: int| 0 <= a < b < n as int ==> self.dirty_list@[a] != self.dirty_list@[b],
                    forall|i: int| 0 <= i < self.cap as int && self.dirty@[i] != 0u32 ==>
                        exists|j: int| k as int <= j < n as int && self.dirty_list@[j] as int == i,
                ]);
                verus_builtin::decreases(n - k);
            });
            let idx = self.dirty_list[k];
            self.dirty[idx] = 0u32;
            #[cfg(verus_keep_ghost)]
            proof! {
                assert forall|i: int| 0 <= i < self.cap as int && self.dirty@[i] != 0u32 implies
                    exists|j: int| (k as int) + 1 <= j < n as int && self.dirty_list@[j] as int == i by {
                    assert(i != idx as int);
                    let j = choose|j: int| k as int <= j < n as int && self.dirty_list@[j] as int == i;
                    assert(j != k as int);
                    assert((k as int) + 1 <= j < n as int && self.dirty_list@[j] as int == i);
                }
            }
            k += 1;
        }
        self.dirty_n = 0;
        self.takes = self.takes.wrapping_add(1);
        #[cfg(verus_keep_ghost)]
        proof! {
            reveal(dirty_wf);
        }
    }

    /// Allocate one single slot (reusing LIFO free list or bumping `high`), or return `0` when full.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            db_table_wf(old(self)),
        ensures
            db_table_wf(final(self)),
            final(self).cap == old(self).cap,
            r == 0u32 ==> (
                final(self).live == old(self).live
                && final(self).high == old(self).high
                && old(self).free_list@.len() == 0
                && old(self).high == old(self).cap
            ),
            r != 0u32 ==> ({
                let i = (r & INDEX_MASK) as int;
                1 <= i < final(self).high as int
                && !spec_is_live(old(self).slot_gen@[i])
                && spec_is_live(final(self).slot_gen@[i])
                && final(self).chunk_owner@[i] == 0u32
                && (final(self).slot_gen@[i] & GEN_MASK) == (r >> 20u32)
                && final(self).live == old(self).live + 1
            }),
    ))]
    pub fn alloc(&mut self) -> u32 {
        #[cfg(verus_keep_ghost)]
        proof! {
            reveal(free_list_wf);
            reveal(slots_wf);
            reveal(range_bins_wf);
        }
        let i: usize;
        if !self.free_list.is_empty() {
            let slot = match self.free_list.pop() {
                Some(s) => s,
                None => return 0u32,
            };
            i = slot;
            #[cfg(verus_keep_ghost)]
            proof! {
                let last_k = self.free_list@.len() as int;
                assert(old(self).free_list@[last_k] == i);
                assert(1 <= i < self.high);
                assert(old(self).in_free@[i as int]);
                assert(old(self).chunk_owner@[i as int] == 0u32);
                assert(!spec_is_live(old(self).slot_gen@[i as int]));
            }
            self.in_free[i] = false;
            let ng = set_live(self.slot_gen[i]);
            #[cfg(verus_keep_ghost)]
            proof! {
                lemma_count_live_update(self.slot_gen@, 1, self.high as int, i as int, ng);
                lemma_count_live_bounds(self.slot_gen@, 1, self.high as int);
            }
            self.slot_gen[i] = ng;
            self.live += 1;
            #[cfg(verus_keep_ghost)]
            proof! {
                assert forall|idx: int| 1 <= idx < self.high as int && self.in_free@[idx] implies
                    exists|k: int| 0 <= k < self.free_list@.len() && self.free_list@[k] as int == idx by {
                    assert(idx != i as int);
                    let k = choose|k: int| 0 <= k < old(self).free_list@.len() && old(self).free_list@[k] as int == idx;
                    assert(k != self.free_list@.len() as int);
                    assert(0 <= k < self.free_list@.len() && self.free_list@[k] as int == idx);
                }
            }
        } else if self.high < self.cap {
            i = self.high;
            let old_high = self.high;
            let new_high = old_high + 1;
            #[cfg(verus_keep_ghost)]
            proof! {
                assert(!spec_is_live(self.slot_gen@[i as int]));
                assert(!self.in_free@[i as int]);
                assert(self.chunk_owner@[i as int] == 0u32);
                assert(self.range_cap@[i as int] == 0u32);
                assert(!self.range_in_use@[i as int]);
                assert(!self.range_in_bin@[i as int]);
            }
            let ng = set_live(self.slot_gen[i]);
            #[cfg(verus_keep_ghost)]
            proof! {
                lemma_count_live_ext(self.slot_gen@.update(i as int, ng), self.slot_gen@, 1, old_high as int);
                lemma_count_live_bounds(self.slot_gen@, 1, old_high as int);
                lemma_count_live_singleton(self.slot_gen@.update(i as int, ng), i as int);
                lemma_count_live_split(self.slot_gen@.update(i as int, ng), 1, old_high as int, new_high as int);
                lemma_sum_range_held_singleton(self.range_cap@, self.range_in_use@, i as int);
                lemma_sum_range_held_split(self.range_cap@, self.range_in_use@, 1, old_high as int, new_high as int);
            }
            self.slot_gen[i] = ng;
            self.high = new_high;
            self.live += 1;
        } else {
            return 0u32;
        }
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(db_table_wf(self));
        }
        self.mark(i, DIRTY_CREATED);
        make_db_id(i, self.slot_gen[i])
    }

    /// Free a live slot by `DbId`; one that has had its last generation is retired instead. Stale handles are no-ops. Slots belonging to a range chunk
    /// are invalidated without entering the single-slot free list, preventing aliasing.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            db_table_wf(old(self)),
        ensures
            db_table_wf(final(self)),
            final(self).cap == old(self).cap,
            final(self).high == old(self).high,
            final(self).range_held == old(self).range_held,
            ({
                let idx = (id & INDEX_MASK) as int;
                let g = id >> 20u32;
                let was_valid = idx != 0 && idx < old(self).cap as int
                    && spec_is_live(old(self).slot_gen@[idx]) && (old(self).slot_gen@[idx] & GEN_MASK) == g;
                if was_valid {
                    !spec_is_live(final(self).slot_gen@[idx])
                    && ((final(self).slot_gen@[idx] & GEN_MASK) != g || spec_is_spent(final(self).slot_gen@[idx]))
                    && final(self).live + 1 == old(self).live
                } else {
                    final(self).live == old(self).live
                    && final(self).slot_gen@ == old(self).slot_gen@
                }
            }),
    ))]
    pub fn free(&mut self, id: u32) {
        if !self.valid(id) {
            return;
        }
        #[cfg(verus_keep_ghost)]
        proof! {
            reveal(free_list_wf);
            reveal(slots_wf);
            reveal(range_bins_wf);
        }
        let i = (id & INDEX_MASK) as usize;
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(1 <= i < self.high);
            assert(spec_is_live(self.slot_gen@[i as int]));
            let _ = self.chunk_owner@[i as int];
            assert(!self.in_free@[i as int]);
            lemma_count_live_split(self.slot_gen@, 1, i as int, self.high as int);
            lemma_count_live_bounds(self.slot_gen@, 1, i as int);
            lemma_count_live_split(self.slot_gen@, i as int, i as int + 1, self.high as int);
            lemma_count_live_bounds(self.slot_gen@, i as int + 1, self.high as int);
            lemma_count_live_singleton(self.slot_gen@, i as int);
            assert(self.live >= 1);
        }
        let ng = bump_dead(self.slot_gen[i], self.gen_last);
        #[cfg(verus_keep_ghost)]
        proof! {
            lemma_count_live_update(self.slot_gen@, 1, self.high as int, i as int, ng);
        }
        self.slot_gen[i] = ng;
        self.live -= 1;
        if self.chunk_owner[i] == 0u32 && (ng & SPENT_BIT) != 0u32 {
            self.retired = self.retired.wrapping_add(1);
        } else if self.chunk_owner[i] == 0u32 {
            #[cfg(verus_keep_ghost)]
            proof! {
                assert forall|k: int| 0 <= k < self.free_list@.len() implies self.free_list@[k] != i by {
                    if self.free_list@[k] == i {
                        assert(self.in_free@[i as int]);
                    }
                }
            }
            self.in_free[i] = true;
            self.free_list.push(i);
            #[cfg(verus_keep_ghost)]
            proof! {
                assert forall|idx: int| 1 <= idx < self.high as int && self.in_free@[idx] implies
                    exists|k: int| 0 <= k < self.free_list@.len() && self.free_list@[k] as int == idx by {
                    if idx == i as int {
                        let k = self.free_list@.len() - 1;
                        assert(self.free_list@[k] as int == i as int);
                    } else {
                        let k = choose|k: int| 0 <= k < old(self).free_list@.len() && old(self).free_list@[k] as int == idx;
                        assert(0 <= k < self.free_list@.len() && self.free_list@[k] as int == idx);
                    }
                }
            }
        }
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(db_table_wf(self));
        }
        self.mark(i, DIRTY_DESTROYED);
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(first =>
        requires
            db_table_wf(old(self)),
            c < RANGE_CLASSES,
            chunk_cap as int == spec_pow2(c as int),
            old(self).range_free@[c as int]@.len() > 0,
        ensures
            db_table_wf(final(self)),
            final(self).cap == old(self).cap,
            final(self).high == old(self).high,
            final(self).live == old(self).live,
            final(self).slot_gen@ == old(self).slot_gen@,
            1 <= first,
            first + chunk_cap <= final(self).high,
            final(self).range_cap@[first as int] as int == chunk_cap as int,
            final(self).range_in_use@[first as int],
            !final(self).range_in_bin@[first as int],
            final(self).range_held as int == old(self).range_held as int + chunk_cap as int,
            forall|x: int| first as int <= x < (first as int) + (chunk_cap as int) ==>
                (#[trigger] final(self).chunk_owner@[x]) as int == first as int,
            forall|x: int| first as int <= x < (first as int) + (chunk_cap as int) ==>
                !spec_is_live(#[trigger] final(self).slot_gen@[x]),
    ))]
    fn alloc_range_from_bin(&mut self, c: usize, chunk_cap: usize) -> usize {
        let first = match self.range_free[c].pop() {
            Some(h) => h,
            None => 0,
        };
        #[cfg(verus_keep_ghost)]
        proof! {
            lemma_pow2_bounds(c as int);
            assert(1 <= first < self.high
                && first + chunk_cap <= self.high
                && self.range_cap@[first as int] as int == chunk_cap as int
                && self.range_in_bin@[first as int]
                && !self.range_in_use@[first as int]
            ) by {
                reveal(range_bins_wf);
                let last_k = self.range_free@[c as int]@.len() as int;
                assert(old(self).range_free@[c as int]@[last_k] == first);
            }
            assert(forall|x: int| first as int <= x < (first as int) + (chunk_cap as int) ==>
                (#[trigger] old(self).chunk_owner@[x]) as int == first as int && !spec_is_live(old(self).slot_gen@[x])
            ) by {
                reveal(slots_wf);
                assert(old(self).range_cap@[first as int] > 0u32);
                assert(old(self).chunk_owner@[first as int] as int == first as int);
                assert forall|x: int| first as int <= x < (first as int) + (chunk_cap as int) implies
                    (#[trigger] old(self).chunk_owner@[x]) as int == first as int && !spec_is_live(old(self).slot_gen@[x]) by {
                    assert(old(self).chunk_owner@[x] as int == first as int);
                }
            }
            let new_use = self.range_in_use@.update(first as int, true);
            assert(sum_range_held(self.range_cap@, new_use, 1, self.high as int) == self.range_held as int + chunk_cap as int
                && self.range_held as int + chunk_cap as int <= (self.high as int) - 1) by {
                reveal(slots_wf);
                lemma_sum_range_held_update(
                    self.range_cap@, self.range_in_use@, 1, self.high as int,
                    first as int, self.range_cap@[first as int], true,
                );
                assert(self.range_cap@.update(first as int, self.range_cap@[first as int]) =~= self.range_cap@);
                assert forall|h2: int| 1 <= h2 < self.high as int && new_use[h2] implies (
                    self.range_cap@[h2] > 0u32
                    && h2 + (self.range_cap@[h2] as int) <= self.high as int
                    && forall|j: int| h2 <= j < h2 + (self.range_cap@[h2] as int) ==> self.chunk_owner@[j] as int == h2
                ) by {
                    if h2 != first as int {
                        let _ = self.chunk_owner@[h2];
                        assert(self.chunk_owner@[h2] as int == h2);
                    }
                }
                lemma_sum_range_held_le_span(self.range_cap@, new_use, self.chunk_owner@, 1, self.high as int);
            }
        }
        self.range_in_bin[first] = false;
        self.range_in_use[first] = true;
        self.range_held += chunk_cap;
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(range_bins_wf(self.cap as int, self.high as int, self.range_free@, self.range_cap@, self.range_in_use@, self.range_in_bin@)) by {
                reveal(range_bins_wf);
                assert forall|c2: int, k2: int|
                    0 <= c2 < RANGE_CLASSES as int && 0 <= k2 < self.range_free@[c2]@.len() implies ({
                        let h2 = (#[trigger] self.range_free@[c2]@[k2]) as int;
                        1 <= h2 < self.high as int
                        && h2 + spec_pow2(c2) <= self.high as int
                        && self.range_cap@[h2] as int == spec_pow2(c2)
                        && self.range_in_bin@[h2]
                        && !self.range_in_use@[h2]
                    }) by {
                    let h2 = self.range_free@[c2]@[k2] as int;
                    assert(old(self).range_free@[c2]@[k2] as int == h2);
                    if h2 == first as int {
                        if c2 == c as int {
                            let last_k = self.range_free@[c as int]@.len() as int;
                            assert(k2 < last_k);
                            assert(old(self).range_free@[c as int]@[k2] != old(self).range_free@[c as int]@[last_k]);
                        } else {
                            lemma_pow2_inj(c2, c as int);
                        }
                    }
                }
                assert forall|h2: int| 1 <= h2 < self.high as int && (#[trigger] self.range_in_bin@[h2]) implies
                    exists|c2: int, k2: int|
                        0 <= c2 < RANGE_CLASSES as int
                        && 0 <= k2 < self.range_free@[c2]@.len()
                        && self.range_free@[c2]@[k2] as int == h2
                        && self.range_cap@[h2] as int == spec_pow2(c2) by {
                    assert(h2 != first as int);
                    let (c2, k2) = choose|c2: int, k2: int|
                        0 <= c2 < RANGE_CLASSES as int
                        && 0 <= k2 < old(self).range_free@[c2]@.len()
                        && old(self).range_free@[c2]@[k2] as int == h2
                        && old(self).range_cap@[h2] as int == spec_pow2(c2);
                    if c2 == c as int {
                        assert(k2 < self.range_free@[c2]@.len());
                    }
                    assert(0 <= k2 < self.range_free@[c2]@.len() && self.range_free@[c2]@[k2] as int == h2);
                }
            }
            assert(slots_wf(self.cap as int, self.high as int, self.slot_gen@, self.in_free@, self.chunk_owner@, self.range_cap@, self.range_in_use@, self.range_in_bin@)) by {
                reveal(slots_wf);
                assert(self.chunk_owner@[first as int] as int == first as int);
            }
            assert forall|x: int| first as int <= x < (first as int) + (chunk_cap as int) implies
                (#[trigger] self.chunk_owner@[x]) as int == first as int by {
                assert(old(self).chunk_owner@[x] as int == first as int);
            }
            assert forall|x: int| first as int <= x < (first as int) + (chunk_cap as int) implies
                !spec_is_live(#[trigger] self.slot_gen@[x]) by {
                assert(old(self).chunk_owner@[x] as int == first as int);
            }
        }
        first
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(first =>
        requires
            db_table_wf(old(self)),
            c < RANGE_CLASSES,
            chunk_cap as int == spec_pow2(c as int),
            chunk_cap <= old(self).cap - old(self).high,
        ensures
            db_table_wf(final(self)),
            final(self).cap == old(self).cap,
            final(self).high == old(self).high + chunk_cap,
            final(self).live == old(self).live,
            final(self).slot_gen@ == old(self).slot_gen@,
            first == old(self).high,
            1 <= first,
            first + chunk_cap == final(self).high,
            final(self).range_cap@[first as int] as int == chunk_cap as int,
            final(self).range_in_use@[first as int],
            !final(self).range_in_bin@[first as int],
            final(self).range_held as int == old(self).range_held as int + chunk_cap as int,
            forall|x: int| first as int <= x < (first as int) + (chunk_cap as int) ==>
                final(self).chunk_owner@[x] as int == first as int && !spec_is_live(final(self).slot_gen@[x]),
    ))]
    #[allow(unused_variables)]
    fn alloc_range_from_high(&mut self, c: usize, chunk_cap: usize) -> usize {
        let first = self.high;
        let new_high = first + chunk_cap;
        #[cfg(verus_keep_ghost)]
        proof! {
            lemma_pow2_bounds(c as int);
            assert(first < self.cap);
            assert(forall|x: int| first as int <= x < self.cap as int ==>
                !spec_is_live(#[trigger] old(self).slot_gen@[x])
                && !old(self).in_free@[x]
                && old(self).chunk_owner@[x] == 0u32
                && old(self).range_cap@[x] == 0u32
                && !old(self).range_in_use@[x]
                && !old(self).range_in_bin@[x]
            ) by {
                reveal(slots_wf);
            }
            assert forall|x: int| first as int <= x < self.cap as int implies self.chunk_owner@[x] == 0u32 by {
                let _ = old(self).slot_gen@[x];
            }
            let _ = old(self).slot_gen@[first as int];
            assert(!old(self).range_in_bin@[first as int]);
        }
        self.range_cap[first] = chunk_cap as u32;
        self.range_in_use[first] = true;
        let mut j: usize = first;
        while j < new_high {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    1 <= first <= j <= new_high,
                    first == old(self).high,
                    new_high == first + chunk_cap,
                    new_high <= self.cap,
                    1 <= self.cap <= MAX_CAPACITY,
                    c < RANGE_CLASSES,
                    chunk_cap as int == spec_pow2(c as int),
                    1 <= chunk_cap <= 65536,
                    self.cap == old(self).cap,
                    self.high == old(self).high,
                    self.live == old(self).live,
                    self.range_held == old(self).range_held,
                    self.slot_gen@ == old(self).slot_gen@,
                    self.free_list@ == old(self).free_list@,
                    self.in_free@ == old(self).in_free@,
                    self.range_free@ == old(self).range_free@,
                    self.range_cap@ == old(self).range_cap@.update(first as int, chunk_cap as u32),
                    self.range_in_use@ == old(self).range_in_use@.update(first as int, true),
                    self.range_in_bin@ == old(self).range_in_bin@,
                    !self.range_in_bin@[first as int],
                    self.dirty@ == old(self).dirty@,
                    self.dirty_list@ == old(self).dirty_list@,
                    self.dirty_n == old(self).dirty_n,
                    self.mark_at@ == old(self).mark_at@,
                    dirty_wf(self.cap as int, self.dirty@, self.dirty_list@, self.dirty_n as int),
                    self.chunk_owner@.len() == self.cap as int,
                    forall|x: int| 0 <= x < first as int ==> self.chunk_owner@[x] == old(self).chunk_owner@[x],
                    forall|x: int| first as int <= x < j as int ==> self.chunk_owner@[x] == first as u32,
                    forall|x: int| j as int <= x < self.cap as int ==> self.chunk_owner@[x] == 0u32,
                    forall|x: int| first as int <= x < self.cap as int ==>
                        !spec_is_live(#[trigger] old(self).slot_gen@[x])
                        && !old(self).in_free@[x]
                        && old(self).range_cap@[x] == 0u32
                        && !old(self).range_in_use@[x]
                        && !old(self).range_in_bin@[x],
                ]);
                verus_builtin::decreases(new_high - j);
            });
            self.chunk_owner[j] = first as u32;
            j += 1;
        }
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(self.live as int == count_live(self.slot_gen@, 1, new_high as int)
                && self.range_held as int + chunk_cap as int == sum_range_held(self.range_cap@, self.range_in_use@, 1, new_high as int)
                && self.range_held as int + chunk_cap as int <= (new_high as int) - 1) by {
                reveal(slots_wf);
                assert forall|i: int| first as int + 1 <= i < new_high as int implies !self.range_in_use@[i] by {
                    let _ = old(self).slot_gen@[i];
                }
                assert forall|i: int| first as int <= i < new_high as int implies !spec_is_live(self.slot_gen@[i]) by {
                    let _ = old(self).slot_gen@[i];
                }
                lemma_count_live_zero(self.slot_gen@, first as int, new_high as int);
                lemma_count_live_split(self.slot_gen@, 1, first as int, new_high as int);
                lemma_sum_range_held_ext(
                    self.range_cap@, self.range_in_use@,
                    old(self).range_cap@, old(self).range_in_use@,
                    1, first as int,
                );
                lemma_sum_range_held_zero(self.range_cap@, self.range_in_use@, first as int + 1, new_high as int);
                lemma_sum_range_held_split(self.range_cap@, self.range_in_use@, 1, first as int, new_high as int);
                lemma_sum_range_held_split(self.range_cap@, self.range_in_use@, first as int, first as int + 1, new_high as int);
                lemma_sum_range_held_singleton(self.range_cap@, self.range_in_use@, first as int);
                assert forall|h2: int| 1 <= h2 < new_high as int && self.range_in_use@[h2] implies (
                    self.range_cap@[h2] > 0u32
                    && h2 + (self.range_cap@[h2] as int) <= new_high as int
                    && forall|j2: int| h2 <= j2 < h2 + (self.range_cap@[h2] as int) ==> self.chunk_owner@[j2] as int == h2
                ) by {
                    if h2 != first as int {
                        assert(h2 < first as int);
                        let _ = old(self).chunk_owner@[h2];
                        assert(old(self).chunk_owner@[h2] as int == h2);
                    }
                }
                lemma_sum_range_held_le_span(self.range_cap@, self.range_in_use@, self.chunk_owner@, 1, new_high as int);
            }
        }
        self.high = new_high;
        self.range_held += chunk_cap;
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(free_list_wf(self.cap as int, self.high as int, self.free_list@, self.in_free@)) by {
                reveal(free_list_wf);
                assert forall|i: int| first as int <= i < new_high as int implies !self.in_free@[i] by {
                    let _ = old(self).slot_gen@[i];
                }
            }
            assert(range_bins_wf(self.cap as int, self.high as int, self.range_free@, self.range_cap@, self.range_in_use@, self.range_in_bin@)) by {
                reveal(range_bins_wf);
                assert forall|h2: int| first as int <= h2 < new_high as int implies !self.range_in_bin@[h2] by {
                    let _ = old(self).slot_gen@[h2];
                }
            }
            assert(slots_wf(self.cap as int, self.high as int, self.slot_gen@, self.in_free@, self.chunk_owner@, self.range_cap@, self.range_in_use@, self.range_in_bin@)) by {
                reveal(slots_wf);
                assert(self.range_cap@[first as int] as int == spec_pow2(c as int));
                let _ = old(self).slot_gen@[first as int];
                assert(!self.range_in_bin@[first as int]);
                assert forall|i: int| first as int <= i < self.cap as int implies
                    !spec_is_live(self.slot_gen@[i]) && !self.in_free@[i] && !self.range_in_bin@[i]
                    && (i != first as int ==> self.range_cap@[i] == 0u32 && !self.range_in_use@[i]) by {
                    let _ = old(self).slot_gen@[i];
                }
                assert forall|i: int| 1 <= i < new_high as int && (#[trigger] self.chunk_owner@[i]) != 0u32 implies {
                    let h = self.chunk_owner@[i] as int;
                    1 <= h <= i < new_high as int
                    && self.range_cap@[h] > 0u32
                    && h + (self.range_cap@[h] as int) <= new_high as int
                    && i < h + (self.range_cap@[h] as int)
                    && (exists|c2: int| 0 <= c2 < RANGE_CLASSES as int && self.range_cap@[h] as int == spec_pow2(c2))
                    && !(self.range_in_use@[h] && self.range_in_bin@[h])
                    && !self.in_free@[i]
                    && (i != h ==> self.range_cap@[i] == 0u32 && !self.range_in_use@[i] && !self.range_in_bin@[i])
                    && (self.range_in_bin@[h] ==> !spec_is_live(self.slot_gen@[i]))
                } by {
                    if i >= first as int {
                        assert(self.chunk_owner@[i] as int == first as int);
                        assert(0 <= c < RANGE_CLASSES && self.range_cap@[first as int] as int == spec_pow2(c as int));
                    } else {
                        assert(old(self).chunk_owner@[i] == self.chunk_owner@[i]);
                    }
                }
            }
        }
        first
    }

    /// Allocate `count` contiguous live slots from a power-of-two chunk (size-class bin or `high`).
    /// Returns `Some(first)` on success, or `None` when refused (count invalid, past max class, or full).
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            db_table_wf(old(self)),
        ensures
            db_table_wf(final(self)),
            final(self).cap == old(self).cap,
            match r {
                None => final(self).live == old(self).live && final(self).range_held == old(self).range_held,
                Some(first) => {
                    let c = class_of_spec(count as int);
                    let chunk_cap = spec_pow2(c);
                    count > 0
                    && c < RANGE_CLASSES as int
                    && 1 <= first as int
                    && (first as int) + chunk_cap <= final(self).high as int
                    && final(self).range_cap@[first as int] as int == chunk_cap
                    && final(self).range_in_use@[first as int]
                    && final(self).live == old(self).live + count
                    && final(self).range_held as int == old(self).range_held as int + chunk_cap
                    && (forall|j: int| first as int <= j < (first as int) + (count as int) ==>
                        !spec_is_live(old(self).slot_gen@[j])
                        && spec_is_live(final(self).slot_gen@[j])
                        && final(self).chunk_owner@[j] as int == first as int)
                    && (forall|j: int| (first as int) + (count as int) <= j < (first as int) + chunk_cap ==>
                        !spec_is_live(final(self).slot_gen@[j])
                        && final(self).chunk_owner@[j] as int == first as int)
                }
            },
    ))]
    pub fn alloc_range(&mut self, count: usize) -> Option<usize> {
        if count == 0 {
            return None;
        }
        let c = class_of(count);
        if c >= RANGE_CLASSES {
            return None;
        }
        let chunk_cap = pow2(c);
        #[cfg(verus_keep_ghost)]
        proof! {
            lemma_class_of_spec_eq(count as int, c as int);
        }
        let first = if !self.range_free[c].is_empty() {
            self.alloc_range_from_bin(c, chunk_cap)
        } else {
            if chunk_cap > self.cap - self.high {
                return None;
            }
            self.alloc_range_from_high(c, chunk_cap)
        };
        #[cfg(verus_keep_ghost)]
        proof! {
            assert forall|x: int| first as int <= x < (first as int) + (chunk_cap as int) implies
                !spec_is_live(self.slot_gen@[x]) && !spec_is_live(old(self).slot_gen@[x]) by {
                let _ = self.chunk_owner@[x];
            }
        }

        let mut idx: usize = first;
        let end = first + count;
        while idx < end {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    db_table_wf(self),
                    1 <= first,
                    first <= idx <= end,
                    end == first + count,
                    end <= first + chunk_cap,
                    first + chunk_cap <= self.high,
                    self.cap == old(self).cap,
                    self.range_cap@[first as int] as int == chunk_cap as int,
                    self.range_in_use@[first as int],
                    !self.range_in_bin@[first as int],
                    self.range_held as int == old(self).range_held as int + chunk_cap as int,
                    self.live as int == old(self).live as int + (idx as int - first as int),
                    forall|x: int| first as int <= x < (first as int) + (chunk_cap as int) ==> self.chunk_owner@[x] as int == first as int,
                    forall|x: int| first as int <= x < idx as int ==> spec_is_live(self.slot_gen@[x]),
                    forall|x: int| idx as int <= x < (first as int) + (chunk_cap as int) ==> !spec_is_live(self.slot_gen@[x]),
                    forall|x: int| first as int <= x < (first as int) + (chunk_cap as int) ==> !spec_is_live(old(self).slot_gen@[x]),
                ]);
                verus_builtin::decreases(end - idx);
            });
            #[cfg(verus_keep_ghost)]
            proof! {
                lemma_count_live_split(self.slot_gen@, 1, idx as int, self.high as int);
                lemma_count_live_split(self.slot_gen@, idx as int, idx as int + 1, self.high as int);
                lemma_count_live_bounds(self.slot_gen@, 1, idx as int);
                lemma_count_live_bounds(self.slot_gen@, idx as int + 1, self.high as int);
                lemma_count_live_singleton(self.slot_gen@, idx as int);
                assert(self.live < self.high);
            }
            let ng = set_live_nonzero_gen(self.slot_gen[idx]);
            #[cfg(verus_keep_ghost)]
            proof! {
                lemma_count_live_update(self.slot_gen@, 1, self.high as int, idx as int, ng);
                assert(self.chunk_owner@[idx as int] as int == first as int);
                lemma_slots_wf_set_gen(self.cap as int, self.high as int, self.slot_gen@, self.in_free@, self.chunk_owner@, self.range_cap@, self.range_in_use@, self.range_in_bin@, idx as int, ng);
            }
            self.slot_gen[idx] = ng;
            self.live += 1;
            self.mark(idx, DIRTY_CREATED);
            idx += 1;
        }
        Some(first)
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            db_table_wf(old(self)),
            1 <= first < old(self).high,
            old(self).range_in_use@[first as int],
            chunk_cap == old(self).range_cap@[first as int] as usize,
        ensures
            db_table_wf(final(self)),
            final(self).cap == old(self).cap,
            final(self).high == old(self).high,
            final(self).free_list@ == old(self).free_list@,
            final(self).in_free@ == old(self).in_free@,
            final(self).range_free@ == old(self).range_free@,
            final(self).range_cap@ == old(self).range_cap@,
            final(self).range_in_use@ == old(self).range_in_use@,
            final(self).range_in_bin@ == old(self).range_in_bin@,
            final(self).chunk_owner@ == old(self).chunk_owner@,
            final(self).range_held == old(self).range_held,
            forall|j: int| 0 <= j < first as int ==> final(self).slot_gen@[j] == old(self).slot_gen@[j],
            forall|j: int| first as int <= j < (first as int) + (chunk_cap as int) ==> !spec_is_live(final(self).slot_gen@[j]),
            forall|j: int| (first as int) + (chunk_cap as int) <= j < final(self).cap as int ==> final(self).slot_gen@[j] == old(self).slot_gen@[j],
    ))]
    fn clear_range_live(&mut self, first: usize, chunk_cap: usize) {
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(chunk_cap > 0 && first + chunk_cap <= self.high
                && (forall|x: int| first as int <= x < (first as int) + (chunk_cap as int) ==>
                    self.chunk_owner@[x] as int == first as int)) by {
                reveal(slots_wf);
                let _ = self.chunk_owner@[first as int];
                assert(self.chunk_owner@[first as int] as int == first as int);
            }
        }
        let end = first + chunk_cap;
        let mut idx: usize = first;
        while idx < end {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    db_table_wf(self),
                    1 <= first <= idx <= end,
                    end == first + chunk_cap,
                    end <= self.high,
                    self.cap == old(self).cap,
                    self.high == old(self).high,
                    self.free_list@ == old(self).free_list@,
                    self.in_free@ == old(self).in_free@,
                    self.range_free@ == old(self).range_free@,
                    self.range_cap@ == old(self).range_cap@,
                    self.range_in_use@ == old(self).range_in_use@,
                    self.range_in_bin@ == old(self).range_in_bin@,
                    self.chunk_owner@ == old(self).chunk_owner@,
                    self.range_held == old(self).range_held,
                    self.range_cap@[first as int] as usize == chunk_cap,
                    self.range_in_use@[first as int],
                    forall|x: int| first as int <= x < end as int ==> self.chunk_owner@[x] as int == first as int,
                    forall|j: int| 0 <= j < first as int ==> self.slot_gen@[j] == old(self).slot_gen@[j],
                    forall|j: int| first as int <= j < idx as int ==> !spec_is_live(self.slot_gen@[j]),
                    forall|j: int| end as int <= j < self.cap as int ==> self.slot_gen@[j] == old(self).slot_gen@[j],
                ]);
                verus_builtin::decreases(end - idx);
            });
            if (self.slot_gen[idx] & LIVE_BIT) != 0u32 {
                #[cfg(verus_keep_ghost)]
                proof! {
                    lemma_count_live_split(self.slot_gen@, 1, idx as int, self.high as int);
                    lemma_count_live_split(self.slot_gen@, idx as int, idx as int + 1, self.high as int);
                    lemma_count_live_bounds(self.slot_gen@, 1, idx as int);
                    lemma_count_live_bounds(self.slot_gen@, idx as int + 1, self.high as int);
                    lemma_count_live_singleton(self.slot_gen@, idx as int);
                    assert(self.live >= 1);
                }
                self.mark(idx, DIRTY_DESTROYED);
                let ng = bump_dead(self.slot_gen[idx], self.gen_last);
                #[cfg(verus_keep_ghost)]
                proof! {
                    lemma_count_live_update(self.slot_gen@, 1, self.high as int, idx as int, ng);
                    assert(self.chunk_owner@[idx as int] as int == first as int);
                    lemma_slots_wf_set_gen(self.cap as int, self.high as int, self.slot_gen@, self.in_free@, self.chunk_owner@, self.range_cap@, self.range_in_use@, self.range_in_bin@, idx as int, ng);
                }
                self.slot_gen[idx] = ng;
                self.live -= 1;
            }
            idx += 1;
        }
    }

    /// Shrink `high` from `h + chunk_cap` down to `h` for a dead top chunk whose `range_cap[h]`,
    /// `range_in_use[h]`, and `range_in_bin[h]` have already been cleared.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            lengths_wf(old(self)),
            dirty_wf(old(self).cap as int, old(self).dirty@, old(self).dirty_list@, old(self).dirty_n as int),
            free_list_wf(old(self).cap as int, old(self).high as int, old(self).free_list@, old(self).in_free@),
            range_bins_wf(old(self).cap as int, old(self).high as int, old(self).range_free@, old(self).range_cap@, old(self).range_in_use@, old(self).range_in_bin@),
            1 <= h < old(self).high,
            chunk_cap > 0,
            h + chunk_cap == old(self).high,
            old(self).live as int == count_live(old(self).slot_gen@, 1, old(self).high as int),
            old(self).range_held as int == sum_range_held(old(self).range_cap@, old(self).range_in_use@, 1, old(self).high as int),
            // Old chunk `[h, high)` is dead, cleared of cap/use/bin, and owns all slots in `h..high`.
            forall|x: int| h as int <= x < old(self).high as int ==> !spec_is_live(#[trigger] old(self).slot_gen@[x]),
            forall|x: int| h as int <= x < old(self).high as int ==> !#[trigger] old(self).in_free@[x],
            forall|x: int| h as int <= x < old(self).high as int ==> (#[trigger] old(self).chunk_owner@[x]) as int == h as int,
            forall|x: int| h as int <= x < old(self).high as int ==> (#[trigger] old(self).range_cap@[x]) == 0u32,
            forall|x: int| h as int <= x < old(self).high as int ==> !#[trigger] old(self).range_in_use@[x],
            forall|x: int| h as int <= x < old(self).high as int ==> !#[trigger] old(self).range_in_bin@[x],
            // Tail `high..cap` has `chunk_owner == 0`.
            forall|x: int| old(self).high as int <= x < old(self).cap as int ==> (#[trigger] old(self).chunk_owner@[x]) == 0u32,
            // Prefix `1..h` satisfies `slots_wf` relative to `h`.
            slots_wf(old(self).cap as int, h as int,
                old(self).slot_gen@, old(self).in_free@,
                old(self).chunk_owner@.subrange(0, h as int).add(Seq::new((old(self).cap - h) as nat, |_i: int| 0u32)),
                old(self).range_cap@, old(self).range_in_use@, old(self).range_in_bin@),
        ensures
            db_table_wf(final(self)),
            final(self).cap == old(self).cap,
            final(self).high == h,
            final(self).live == old(self).live,
            final(self).range_held == old(self).range_held,
            final(self).slot_gen@ == old(self).slot_gen@,
            final(self).range_free@ == old(self).range_free@,
            final(self).range_in_use@ == old(self).range_in_use@,
    ))]
    #[allow(unused_variables)]
    fn shrink_top_dead_chunk(&mut self, h: usize, chunk_cap: usize) {
        let end = self.high;
        let mut j: usize = h;
        while j < end {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    1 <= h <= j <= end,
                    end == h + chunk_cap,
                    end == self.high,
                    end <= self.cap,
                    1 <= self.cap <= MAX_CAPACITY,
                    self.cap == old(self).cap,
                    self.high == old(self).high,
                    self.live == old(self).live,
                    self.range_held == old(self).range_held,
                    self.slot_gen@ == old(self).slot_gen@,
                    self.free_list@ == old(self).free_list@,
                    self.in_free@ == old(self).in_free@,
                    self.range_free@ == old(self).range_free@,
                    self.range_cap@ == old(self).range_cap@,
                    self.range_in_use@ == old(self).range_in_use@,
                    self.range_in_bin@ == old(self).range_in_bin@,
                    self.dirty@ == old(self).dirty@,
                    self.dirty_list@ == old(self).dirty_list@,
                    self.dirty_n == old(self).dirty_n,
                    self.mark_at@ == old(self).mark_at@,
                    self.gen_last == old(self).gen_last,
                    self.chunk_owner@.len() == self.cap as int,
                    forall|x: int| 0 <= x < h as int ==> self.chunk_owner@[x] == old(self).chunk_owner@[x],
                    forall|x: int| h as int <= x < j as int ==> self.chunk_owner@[x] == 0u32,
                    forall|x: int| j as int <= x < end as int ==> self.chunk_owner@[x] as int == h as int,
                    forall|x: int| end as int <= x < self.cap as int ==> self.chunk_owner@[x] == 0u32,
                ]);
                verus_builtin::decreases(end - j);
            });
            self.chunk_owner[j] = 0u32;
            j += 1;
        }
        self.high = h;
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(self.chunk_owner@ =~=
                old(self).chunk_owner@.subrange(0, h as int).add(Seq::new((old(self).cap - h) as nat, |_i: int| 0u32)));
            assert(self.live as int == count_live(self.slot_gen@, 1, h as int)
                && self.range_held as int == sum_range_held(self.range_cap@, self.range_in_use@, 1, h as int)) by {
                lemma_count_live_zero(self.slot_gen@, h as int, end as int);
                lemma_count_live_split(self.slot_gen@, 1, h as int, end as int);
                lemma_sum_range_held_zero(self.range_cap@, self.range_in_use@, h as int, end as int);
                lemma_sum_range_held_split(self.range_cap@, self.range_in_use@, 1, h as int, end as int);
            }
            assert(free_list_wf(self.cap as int, h as int, self.free_list@, self.in_free@)) by {
                reveal(free_list_wf);
                assert forall|k: int| 0 <= k < self.free_list@.len() implies
                    1 <= (#[trigger] self.free_list@[k] as int) < h as int by {
                    let s = self.free_list@[k] as int;
                    assert(old(self).in_free@[s]);
                    if s >= h as int {
                        assert(!old(self).in_free@[s]);
                    }
                }
            }
            assert(range_bins_wf(self.cap as int, h as int, self.range_free@, self.range_cap@, self.range_in_use@, self.range_in_bin@)) by {
                reveal(range_bins_wf);
                reveal(slots_wf);
                assert forall|c2: int, k2: int|
                    0 <= c2 < RANGE_CLASSES as int && 0 <= k2 < self.range_free@[c2]@.len() implies ({
                        let h2 = (#[trigger] self.range_free@[c2]@[k2]) as int;
                        1 <= h2 < h as int
                        && h2 + spec_pow2(c2) <= h as int
                        && self.range_cap@[h2] as int == spec_pow2(c2)
                        && self.range_in_bin@[h2]
                        && !self.range_in_use@[h2]
                    }) by {
                    let h2 = self.range_free@[c2]@[k2] as int;
                    assert(old(self).range_in_bin@[h2]);
                    assert(h2 < h as int);
                    assert(self.range_cap@[h2] as int == spec_pow2(c2));
                }
            }
        }
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            first <= end <= self.slot_gen@.len(),
    ))]
    fn any_spent(&self, first: usize, end: usize) -> bool {
        let mut i = first;
        while i < end {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([first <= i <= end, end <= self.slot_gen@.len()]);
                verus_builtin::decreases(end - i);
            });
            if (self.slot_gen[i] & SPENT_BIT) != 0u32 {
                return true;
            }
            i += 1;
        }
        false
    }

    /// Release an active range chunk allocated at `first`. Ignores invalid or already-free heads.
    /// Clears every live slot in `[first, first + cap)`, advances their generations, marks them
    /// destroyed, and returns the chunk either to `high` (if touching top) or to its size-class bin. A chunk with a spent
    /// slot goes to neither: it is retired where it stands.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            db_table_wf(old(self)),
        ensures
            db_table_wf(final(self)),
            final(self).cap == old(self).cap,
            (first == 0 || first >= old(self).high || !old(self).range_in_use@[first as int]) ==> (
                final(self).live == old(self).live
                && final(self).range_held == old(self).range_held
                && final(self).high == old(self).high
                && final(self).slot_gen@ == old(self).slot_gen@
            ),
            (1 <= first && first < old(self).high && old(self).range_in_use@[first as int]) ==> ({
                let c_cap = old(self).range_cap@[first as int] as int;
                final(self).range_held as int + c_cap == old(self).range_held as int
                && !final(self).range_in_use@[first as int]
                && (forall|j: int| first as int <= j < (first as int) + c_cap ==>
                    !spec_is_live(final(self).slot_gen@[j]))
            }),
    ))]
    pub fn free_range(&mut self, first: usize) {
        if first == 0 || first >= self.high || !self.range_in_use[first] {
            return;
        }
        let chunk_cap = self.range_cap[first] as usize;
        self.clear_range_live(first, chunk_cap);
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(chunk_cap > 0 && first + chunk_cap <= self.high
                && (exists|c: int| 0 <= c < RANGE_CLASSES as int && chunk_cap as int == spec_pow2(c))
                && !self.range_in_bin@[first as int]
                && (forall|x: int| first as int <= x < (first as int) + (chunk_cap as int) ==>
                    self.chunk_owner@[x] as int == first as int && !self.in_free@[x]
                    && (x != first as int ==> self.range_cap@[x] == 0u32 && !self.range_in_use@[x] && !self.range_in_bin@[x]))
                && (forall|x: int| self.high as int <= x < self.cap as int ==>
                    !spec_is_live(self.slot_gen@[x])
                    && !self.in_free@[x]
                    && self.chunk_owner@[x] == 0u32
                    && self.range_cap@[x] == 0u32
                    && !self.range_in_use@[x]
                    && !self.range_in_bin@[x])
            ) by {
                reveal(slots_wf);
                let _ = self.chunk_owner@[first as int];
                assert(self.chunk_owner@[first as int] as int == first as int);
                assert forall|x: int| first as int <= x < (first as int) + (chunk_cap as int) implies
                    self.chunk_owner@[x] as int == first as int && !self.in_free@[x]
                    && (x != first as int ==> self.range_cap@[x] == 0u32 && !self.range_in_use@[x] && !self.range_in_bin@[x]) by {
                    assert(self.chunk_owner@[x] as int == first as int);
                }
                assert forall|x: int| self.high as int <= x < self.cap as int implies
                    !spec_is_live(self.slot_gen@[x])
                    && !self.in_free@[x]
                    && self.chunk_owner@[x] == 0u32
                    && self.range_cap@[x] == 0u32
                    && !self.range_in_use@[x]
                    && !self.range_in_bin@[x] by {
                    let _ = self.slot_gen@[x];
                }
            }
            assert(self.range_held >= chunk_cap
                && sum_range_held(self.range_cap@, self.range_in_use@.update(first as int, false), 1, self.high as int)
                    == (self.range_held as int) - (chunk_cap as int)) by {
                lemma_sum_range_held_split(self.range_cap@, self.range_in_use@, 1, first as int, self.high as int);
                lemma_sum_range_held_split(self.range_cap@, self.range_in_use@, first as int, first as int + 1, self.high as int);
                lemma_sum_range_held_nonneg(self.range_cap@, self.range_in_use@, 1, first as int);
                lemma_sum_range_held_nonneg(self.range_cap@, self.range_in_use@, first as int + 1, self.high as int);
                lemma_sum_range_held_singleton(self.range_cap@, self.range_in_use@, first as int);
                lemma_sum_range_held_update(
                    self.range_cap@, self.range_in_use@, 1, self.high as int,
                    first as int, self.range_cap@[first as int], false,
                );
                assert(self.range_cap@.update(first as int, self.range_cap@[first as int]) =~= self.range_cap@);
            }
        }
        let end = first + chunk_cap;
        self.range_in_use[first] = false;
        self.range_held -= chunk_cap;

        if self.any_spent(first, end) {
            self.retired = self.retired.wrapping_add(chunk_cap);
            #[cfg(verus_keep_ghost)]
            proof! {
                assert(range_bins_wf(self.cap as int, self.high as int, self.range_free@, self.range_cap@, self.range_in_use@, self.range_in_bin@)) by {
                    reveal(range_bins_wf);
                }
                assert(slots_wf(self.cap as int, self.high as int, self.slot_gen@, self.in_free@, self.chunk_owner@, self.range_cap@, self.range_in_use@, self.range_in_bin@)) by {
                    reveal(slots_wf);
                }
            }
        } else if end == self.high {
            #[cfg(verus_keep_ghost)]
            proof! {
                lemma_sum_range_held_update(
                    self.range_cap@, self.range_in_use@, 1, self.high as int,
                    first as int, 0u32, false,
                );
                assert(self.range_in_use@.update(first as int, false) =~= self.range_in_use@);
                lemma_slots_wf_drop_top_chunk(
                    self.cap as int, self.high as int, first as int, chunk_cap as int,
                    self.slot_gen@, self.in_free@, self.chunk_owner@,
                    old(self).range_cap@, old(self).range_in_use@, old(self).range_in_bin@,
                );
                assert(old(self).range_in_bin@.update(first as int, false) =~= self.range_in_bin@);
            }
            self.range_cap[first] = 0u32;
            #[cfg(verus_keep_ghost)]
            proof! {
                assert(range_bins_wf(self.cap as int, self.high as int, self.range_free@, self.range_cap@, self.range_in_use@, self.range_in_bin@)) by {
                    reveal(range_bins_wf);
                }
            }
            self.shrink_top_dead_chunk(first, chunk_cap);
        } else {
            let c = class_of(chunk_cap);
            #[cfg(verus_keep_ghost)]
            proof! {
                let c_ex = choose|ce: int| 0 <= ce < RANGE_CLASSES as int && chunk_cap as int == spec_pow2(ce);
                lemma_pow2_bounds(c_ex);
                assert(c < RANGE_CLASSES);
                if c as int > c_ex {
                    lemma_pow2_mono(c_ex, (c as int) - 1);
                    assert(false);
                }
                if (c as int) < c_ex {
                    lemma_pow2_mono((c as int) + 1, c_ex);
                    lemma_pow2_pos(c as int);
                    assert(false);
                }
                assert(c as int == c_ex);
                assert(spec_pow2(c as int) == chunk_cap as int);
            }
            self.range_in_bin[first] = true;
            self.range_free[c].push(first);
            #[cfg(verus_keep_ghost)]
            proof! {
                assert(range_bins_wf(self.cap as int, self.high as int, self.range_free@, self.range_cap@, self.range_in_use@, self.range_in_bin@)) by {
                    reveal(range_bins_wf);
                    assert forall|a: int, b: int| 0 <= a < b < self.range_free@[c as int]@.len() implies
                        self.range_free@[c as int]@[a] != self.range_free@[c as int]@[b] by {
                        if b == self.range_free@[c as int]@.len() - 1 {
                            assert(old(self).range_in_bin@[old(self).range_free@[c as int]@[a] as int]);
                            assert(!old(self).range_in_bin@[first as int]);
                        }
                    }
                    assert forall|h2: int| 1 <= h2 < self.high as int && (#[trigger] self.range_in_bin@[h2]) implies
                        exists|c2: int, k2: int|
                            0 <= c2 < RANGE_CLASSES as int
                            && 0 <= k2 < self.range_free@[c2]@.len()
                            && self.range_free@[c2]@[k2] as int == h2
                            && self.range_cap@[h2] as int == spec_pow2(c2) by {
                        if h2 == first as int {
                            let k2 = self.range_free@[c as int]@.len() - 1;
                            assert(0 <= c < RANGE_CLASSES && 0 <= k2 < self.range_free@[c as int]@.len()
                                && self.range_free@[c as int]@[k2] as int == first as int);
                        } else {
                            let (c2, k2) = choose|c2: int, k2: int|
                                0 <= c2 < RANGE_CLASSES as int
                                && 0 <= k2 < old(self).range_free@[c2]@.len()
                                && old(self).range_free@[c2]@[k2] as int == h2
                                && old(self).range_cap@[h2] as int == spec_pow2(c2);
                            assert(0 <= k2 < self.range_free@[c2]@.len() && self.range_free@[c2]@[k2] as int == h2);
                        }
                    }
                }
                assert(slots_wf(self.cap as int, self.high as int, self.slot_gen@, self.in_free@, self.chunk_owner@, self.range_cap@, self.range_in_use@, self.range_in_bin@)) by {
                    reveal(slots_wf);
                }
            }
        }
    }

    /// Reclaim any free range chunks touching `high`, repeatedly, lowering `high` without moving
    /// any live slots.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            db_table_wf(old(self)),
        ensures
            db_table_wf(final(self)),
            final(self).cap == old(self).cap,
            final(self).high <= old(self).high,
            final(self).live == old(self).live,
            final(self).range_held == old(self).range_held,
            final(self).slot_gen@ == old(self).slot_gen@,
    ))]
    pub fn trim_ranges(&mut self) {
        let mut again = true;
        while again {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    db_table_wf(self),
                    self.cap == old(self).cap,
                    self.high <= old(self).high,
                    self.live == old(self).live,
                    self.range_held == old(self).range_held,
                    self.slot_gen@ == old(self).slot_gen@,
                ]);
                verus_builtin::decreases((self.high, if again { 1int } else { 0int }));
            });
            again = false;
            #[allow(unused_variables)]
            let prev_high = self.high;
            let mut c: usize = 0;
            while c < RANGE_CLASSES {
                #[cfg(verus_keep_ghost)]
                verus_builtin_macros::verus_proof_expr!({
                    verus_builtin::invariant([
                        db_table_wf(self),
                        c <= RANGE_CLASSES,
                        self.cap == old(self).cap,
                        self.high <= prev_high,
                        prev_high <= old(self).high,
                        self.live == old(self).live,
                        self.range_held == old(self).range_held,
                        self.slot_gen@ == old(self).slot_gen@,
                        again ==> self.high < prev_high,
                    ]);
                    verus_builtin::decreases(RANGE_CLASSES - c);
                });
                let chunk_cap = pow2(c);
                let mut k: usize = self.range_free[c].len();
                while k > 0 {
                    #[cfg(verus_keep_ghost)]
                    verus_builtin_macros::verus_proof_expr!({
                        verus_builtin::invariant([
                            db_table_wf(self),
                            c < RANGE_CLASSES,
                            k <= self.range_free@[c as int]@.len(),
                            chunk_cap as int == spec_pow2(c as int),
                            self.cap == old(self).cap,
                            self.high <= prev_high,
                            prev_high <= old(self).high,
                            self.live == old(self).live,
                            self.range_held == old(self).range_held,
                            self.slot_gen@ == old(self).slot_gen@,
                            again ==> self.high < prev_high,
                        ]);
                        verus_builtin::decreases(k);
                    });
                    k -= 1;
                    let h = self.range_free[c][k];
                    #[cfg(verus_keep_ghost)]
                    proof! {
                        reveal(range_bins_wf);
                        assert(1 <= h && h + chunk_cap <= self.high);
                    }
                    if h + chunk_cap == self.high {
                        self.reclaim_top_bin_chunk(c, k, h, chunk_cap);
                        again = true;
                        if k > self.range_free[c].len() {
                            k = self.range_free[c].len();
                        }
                    }
                }
                c += 1;
            }
        }
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            db_table_wf(old(self)),
            c < RANGE_CLASSES,
            k < old(self).range_free@[c as int]@.len(),
            old(self).range_free@[c as int]@[k as int] == h,
            chunk_cap as int == spec_pow2(c as int),
            h + chunk_cap == old(self).high,
        ensures
            db_table_wf(final(self)),
            final(self).cap == old(self).cap,
            final(self).high == h,
            final(self).high < old(self).high,
            final(self).live == old(self).live,
            final(self).range_held == old(self).range_held,
            final(self).slot_gen@ == old(self).slot_gen@,
            final(self).range_free@[c as int]@.len() + 1 == old(self).range_free@[c as int]@.len(),
    ))]
    fn reclaim_top_bin_chunk(&mut self, c: usize, k: usize, h: usize, chunk_cap: usize) {
        #[cfg(verus_keep_ghost)]
        proof! {
            lemma_pow2_bounds(c as int);
            assert(1 <= h < self.high
                && chunk_cap > 0
                && self.range_in_bin@[h as int]
                && !self.range_in_use@[h as int]
                && self.range_cap@[h as int] as int == chunk_cap as int
                && (forall|x: int| h as int <= x < self.high as int ==> !spec_is_live(#[trigger] self.slot_gen@[x]))
            ) by {
                reveal(slots_wf);
                reveal(range_bins_wf);
                assert(self.range_cap@[h as int] > 0u32);
                assert forall|x: int| h as int <= x < self.high as int implies !spec_is_live(#[trigger] self.slot_gen@[x]) by {
                    assert(self.chunk_owner@[x] as int == h as int);
                }
            }
            lemma_slots_wf_drop_top_chunk(
                self.cap as int, self.high as int, h as int, chunk_cap as int,
                self.slot_gen@, self.in_free@, self.chunk_owner@,
                self.range_cap@, self.range_in_use@, self.range_in_bin@,
            );
            lemma_sum_range_held_update(
                self.range_cap@, self.range_in_use@, 1, self.high as int,
                h as int, 0u32, false,
            );
            assert(self.range_in_use@.update(h as int, false) =~= self.range_in_use@);
        }
        let last_idx = self.range_free[c].len() - 1;
        let last_val = self.range_free[c][last_idx];
        self.range_free[c][k] = last_val;
        self.range_free[c].pop();
        self.range_in_bin[h] = false;
        self.range_cap[h] = 0u32;

        #[cfg(verus_keep_ghost)]
        proof! {
            assert(range_bins_wf(self.cap as int, self.high as int, self.range_free@, self.range_cap@, self.range_in_use@, self.range_in_bin@)) by {
                reveal(range_bins_wf);
                assert forall|c2: int, k2: int|
                    0 <= c2 < RANGE_CLASSES as int && 0 <= k2 < self.range_free@[c2]@.len() implies ({
                        let h2 = (#[trigger] self.range_free@[c2]@[k2]) as int;
                        1 <= h2 < self.high as int
                        && h2 + spec_pow2(c2) <= self.high as int
                        && self.range_cap@[h2] as int == spec_pow2(c2)
                        && self.range_in_bin@[h2]
                        && !self.range_in_use@[h2]
                    }) by {
                    let h2 = self.range_free@[c2]@[k2] as int;
                    let old_k2: int = if c2 == c as int && k2 == k as int { last_idx as int } else { k2 };
                    assert(old(self).range_free@[c2]@[old_k2] as int == h2);
                    assert(h2 != h as int) by {
                        if c2 == c as int {
                            assert(old_k2 != k as int);
                        } else if h2 == h as int {
                            lemma_pow2_inj(c2, c as int);
                        }
                    }
                }
                assert forall|c2: int, a: int, b: int|
                    0 <= c2 < RANGE_CLASSES as int && 0 <= a < b < self.range_free@[c2]@.len() implies
                        self.range_free@[c2]@[a] != self.range_free@[c2]@[b] by {
                    if c2 == c as int {
                        let oa: int = if a == k as int { last_idx as int } else { a };
                        let ob: int = if b == k as int { last_idx as int } else { b };
                        assert(oa != ob);
                        assert(old(self).range_free@[c2]@[oa] != old(self).range_free@[c2]@[ob]);
                    }
                }
                assert forall|h2: int| 1 <= h2 < self.high as int && (#[trigger] self.range_in_bin@[h2]) implies
                    exists|c2: int, k2: int|
                        0 <= c2 < RANGE_CLASSES as int
                        && 0 <= k2 < self.range_free@[c2]@.len()
                        && self.range_free@[c2]@[k2] as int == h2
                        && self.range_cap@[h2] as int == spec_pow2(c2) by {
                    let (c2, ok) = choose|c2: int, ok: int|
                        0 <= c2 < RANGE_CLASSES as int
                        && 0 <= ok < old(self).range_free@[c2]@.len()
                        && old(self).range_free@[c2]@[ok] as int == h2
                        && old(self).range_cap@[h2] as int == spec_pow2(c2);
                    if c2 == c as int {
                        assert(ok != k as int);
                        let k2: int = if ok == last_idx as int { k as int } else { ok };
                        assert(0 <= k2 < self.range_free@[c2]@.len() && self.range_free@[c2]@[k2] as int == h2);
                    } else {
                        assert(0 <= ok < self.range_free@[c2]@.len() && self.range_free@[c2]@[ok] as int == h2);
                    }
                }
            }
        }
        self.shrink_top_dead_chunk(h, chunk_cap);
    }
}

#[cfg(verus_keep_ghost)]
verus! {
    pub open spec fn class_of_spec(n: int) -> int {
        class_of_rec(n, 0)
    }

    pub open spec fn class_of_rec(n: int, c: int) -> int
        decreases if c < RANGE_CLASSES as int { (RANGE_CLASSES as int) - c } else { 0 },
    {
        if c >= RANGE_CLASSES as int {
            RANGE_CLASSES as int
        } else if spec_pow2(c) >= n {
            c
        } else {
            class_of_rec(n, c + 1)
        }
    }

    pub proof fn lemma_class_of_spec_eq(n: int, c: int)
        requires
            0 <= c <= RANGE_CLASSES as int,
            c < RANGE_CLASSES as int ==> n <= spec_pow2(c),
            c > 0 ==> spec_pow2(c - 1) < n,
            c == RANGE_CLASSES as int <==> n > 65536,
        ensures
            class_of_spec(n) == c,
    {
        lemma_class_of_rec_eq(n, 0, c);
    }

    proof fn lemma_class_of_rec_eq(n: int, cur: int, target: int)
        requires
            0 <= cur <= target <= RANGE_CLASSES as int,
            target < RANGE_CLASSES as int ==> n <= spec_pow2(target),
            target > 0 ==> spec_pow2(target - 1) < n,
        ensures
            class_of_rec(n, cur) == target,
        decreases target - cur,
    {
        if cur == target {
        } else {
            lemma_pow2_mono(cur, target - 1);
            assert(spec_pow2(cur) < n);
            lemma_class_of_rec_eq(n, cur + 1, target);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alloc_free_lifo_and_generation_invalidation() {
        let mut t = DbTable::new(16);
        let a = t.alloc();
        let b = t.alloc();
        assert!(t.valid(a) && t.valid(b));
        assert_eq!(a & INDEX_MASK, 1);
        assert_eq!(b & INDEX_MASK, 2);
        assert_eq!(t.live, 2);
        assert_eq!(t.dirty_n, 2);
        t.take_dirty();
        assert_eq!(t.dirty_n, 0);

        t.free(a);
        assert!(!t.valid(a));
        assert_eq!(t.live, 1);
        assert_eq!(t.dirty_n, 1);

        // LIFO reuse gets index 1 with a strictly bumped generation; old handle stays dead.
        let a2 = t.alloc();
        assert_eq!(a2 & INDEX_MASK, 1);
        assert_ne!(a2, a);
        assert!(t.valid(a2));
        assert!(!t.valid(a));
    }

    #[test]
    fn mixed_single_and_range_never_overlap() {
        let mut t = DbTable::new(256);
        let mut single_ids = Vec::new();
        for _ in 0..16 {
            let id = t.alloc();
            assert_ne!(id, 0);
            single_ids.push(id);
        }
        let r1 = t.alloc_range(3).unwrap();
        assert_eq!(r1, 17);
        assert_eq!(t.range_held, 4);
        assert_eq!(t.live, 19);
        assert_eq!(t.high, 21);

        let s = t.alloc();
        assert_eq!(s & INDEX_MASK, 21);

        let r2 = t.alloc_range(5).unwrap();
        assert_eq!(r2, 22);
        assert_eq!(t.range_held, 12);
        assert_eq!(t.high, 30);

        // Free top chunk r2 -> returns straight to high.
        t.free_range(r2);
        assert_eq!(t.high, 22);
        assert_eq!(t.range_held, 4);

        // Free non-top chunk r1 -> goes to bin 2 (size 4), reused on next alloc_range(4).
        t.free_range(r1);
        assert_eq!(t.range_held, 0);
        let r1_again = t.alloc_range(4).unwrap();
        assert_eq!(r1_again, r1);

        // Single-slot free on a range slot invalidates it without pushing to single-slot free list.
        let elem_id = t.id_at(r1_again);
        t.free(elem_id);
        assert!(!t.valid(elem_id));
        let next_s = t.alloc();
        assert_ne!(next_s & INDEX_MASK, r1_again as u32);

        // Double free_range is a safe no-op.
        t.free_range(r1_again);
        t.free_range(r1_again);
        assert_eq!(t.range_held, 0);
        assert_eq!(t.high, 23);

        // TrimRanges reclaims free chunks touching high.
        let r3 = t.alloc_range(4).unwrap(); // reuses r1 (17)
        let r4 = t.alloc_range(2).unwrap(); // at 23..25
        let r5 = t.alloc_range(2).unwrap(); // at 25..27
        t.free_range(r4); // non-top -> bin
        t.free_range(r5); // top -> high becomes 25
        t.trim_ranges(); // reclaims r4 -> high becomes 23
        assert_eq!(t.high, 23);
        t.free_range(r3);
        for id in single_ids {
            assert!(t.valid(id));
        }
    }
}
