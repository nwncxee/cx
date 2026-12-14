extern crate alloc;

use alloc::vec::Vec;

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_MODELS: usize = 65536;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_CHAIN: i32 = 64;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_CHAIN_TRIES: i32 = 3;
/// Upper clamp per model footprint (1 TiB), ensuring sums over `MAX_MODELS` never overflow `i64`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_MODEL_BYTES: i64 = 1_099_511_627_776;

/// Outcome of `ModelTable::del_ref` / `drop_loader_ref`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DelRefOutcome {
    pub valid: u8,
    pub over_release: u8,
    pub became_idle: u8,
    pub should_evict: u8,
}

/// Outcome of `ModelTable::evict_slot`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EvictOutcome {
    pub evicted: u8,
    pub super_slot: i32,
}

/// Outcome of `ModelTable::begin_chain`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BeginChainOutcome {
    /// 0 = already chained/chaining (skip), 1 = proceed to acquire super, 2 = chain-cap hit (cut).
    pub action: u8,
}

/// Outcome of `ModelTable::link_super`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LinkSuperOutcome {
    pub linked: u8,
    pub cycle: u8,
    pub depth: i32,
}

/// O(1) intrusive doubly-linked idle LRU over model slot indices `0..cap`.
#[derive(Clone, Debug)]
pub struct ModelLru {
    pub prev: Vec<i32>,
    pub next: Vec<i32>,
    pub in_lru: Vec<bool>,
    pub head: i32,
    pub tail: i32,
}

/// Verified core table, sorted ASCII case-insensitive index, O(1) intrusive idle LRU,
/// refcount/loader/detached lifecycle, exact byte accounting, and supermodel chain guard
/// for `ModelCache`.
#[derive(Clone, Debug)]
pub struct ModelTable {
    pub live: Vec<bool>,
    pub names: Vec<Vec<u8>>,
    pub refs: Vec<i32>,
    pub bytes: Vec<i64>,
    pub loader: Vec<bool>,
    pub loader_at: Vec<i64>,
    pub detached: Vec<bool>,
    pub chained: Vec<bool>,
    pub chaining: Vec<bool>,
    pub chain_tries: Vec<i32>,
    pub depth: Vec<i32>,
    pub super_slot: Vec<i32>,
    pub lru: ModelLru,
    pub sorted: Vec<usize>,
    pub free_slots: Vec<usize>,
    pub total_bytes: i64,
    pub idle_bytes: i64,
    pub loaders: i32,
    pub chaining_depth: i32,
}

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExDelRefOutcome(DelRefOutcome);
    #[verifier::external_type_specification]
    pub struct ExEvictOutcome(EvictOutcome);
    #[verifier::external_type_specification]
    pub struct ExBeginChainOutcome(BeginChainOutcome);
    #[verifier::external_type_specification]
    pub struct ExLinkSuperOutcome(LinkSuperOutcome);
    #[verifier::external_type_specification]
    pub struct ExModelLru(ModelLru);
    #[verifier::external_type_specification]
    pub struct ExModelTable(ModelTable);

    pub open spec fn lower_ascii(b: u8) -> int {
        if 65u8 <= b && b <= 90u8 {
            (b as int) + 32
        } else {
            b as int
        }
    }

    pub open spec fn spec_strcasecmp_from(a: Seq<u8>, b: Seq<u8>, i: int) -> int
        decreases if i < a.len() && i < b.len() { a.len() - i } else { 0 },
    {
        if i >= a.len() || i >= b.len() {
            if a.len() == b.len() {
                0
            } else if a.len() < b.len() {
                -1
            } else {
                1
            }
        } else {
            let ca = lower_ascii(a[i]);
            let cb = lower_ascii(b[i]);
            if ca != cb {
                if ca < cb { -1 } else { 1 }
            } else {
                spec_strcasecmp_from(a, b, i + 1)
            }
        }
    }

    pub open spec fn spec_strcasecmp(a: Seq<u8>, b: Seq<u8>) -> int {
        spec_strcasecmp_from(a, b, 0)
    }

    pub proof fn lemma_strcasecmp_from_refl(a: Seq<u8>, i: int)
        requires
            0 <= i <= a.len(),
        ensures
            spec_strcasecmp_from(a, a, i) == 0,
        decreases a.len() - i,
    {
        if i < a.len() {
            lemma_strcasecmp_from_refl(a, i + 1);
        }
    }

    pub proof fn lemma_strcasecmp_from_antisym(a: Seq<u8>, b: Seq<u8>, i: int)
        requires
            0 <= i,
        ensures
            spec_strcasecmp_from(a, b, i) == -spec_strcasecmp_from(b, a, i),
        decreases if i < a.len() && i < b.len() { a.len() - i } else { 0 },
    {
        if i < a.len() && i < b.len() {
            let ca = lower_ascii(a[i]);
            let cb = lower_ascii(b[i]);
            if ca == cb {
                lemma_strcasecmp_from_antisym(a, b, i + 1);
            }
        }
    }

    pub proof fn lemma_strcasecmp_from_trans(a: Seq<u8>, b: Seq<u8>, c: Seq<u8>, i: int)
        requires
            0 <= i,
        ensures
            spec_strcasecmp_from(a, b, i) < 0 && spec_strcasecmp_from(b, c, i) < 0 ==> spec_strcasecmp_from(a, c, i) < 0,
            spec_strcasecmp_from(a, b, i) < 0 && spec_strcasecmp_from(b, c, i) == 0 ==> spec_strcasecmp_from(a, c, i) < 0,
            spec_strcasecmp_from(a, b, i) == 0 && spec_strcasecmp_from(b, c, i) < 0 ==> spec_strcasecmp_from(a, c, i) < 0,
            spec_strcasecmp_from(a, b, i) == 0 && spec_strcasecmp_from(b, c, i) == 0 ==> spec_strcasecmp_from(a, c, i) == 0,
        decreases if i < a.len() && i < b.len() { a.len() - i } else { 0 },
    {
        if i < a.len() && i < b.len() && i < c.len() {
            let ca = lower_ascii(a[i]);
            let cb = lower_ascii(b[i]);
            let cc = lower_ascii(c[i]);
            if ca == cb && cb == cc {
                lemma_strcasecmp_from_trans(a, b, c, i + 1);
            }
        }
    }

    pub proof fn lemma_strcasecmp_order(a: Seq<u8>, b: Seq<u8>, c: Seq<u8>)
        ensures
            spec_strcasecmp(a, a) == 0,
            spec_strcasecmp(a, b) == -spec_strcasecmp(b, a),
            spec_strcasecmp(a, b) < 0 && spec_strcasecmp(b, c) < 0 ==> spec_strcasecmp(a, c) < 0,
            spec_strcasecmp(a, b) < 0 && spec_strcasecmp(b, c) == 0 ==> spec_strcasecmp(a, c) < 0,
            spec_strcasecmp(a, b) == 0 && spec_strcasecmp(b, c) < 0 ==> spec_strcasecmp(a, c) < 0,
            spec_strcasecmp(a, b) == 0 && spec_strcasecmp(b, c) == 0 ==> spec_strcasecmp(a, c) == 0,
    {
        lemma_strcasecmp_from_refl(a, 0);
        lemma_strcasecmp_from_antisym(a, b, 0);
        lemma_strcasecmp_from_trans(a, b, c, 0);
    }

    pub open spec fn sum_flag_bytes(flag: Seq<bool>, bytes: Seq<i64>, n: int) -> int
        decreases if n > 0 { n } else { 0 },
    {
        if n <= 0 {
            0
        } else {
            sum_flag_bytes(flag, bytes, n - 1) + if flag[n - 1] { bytes[n - 1] as int } else { 0int }
        }
    }

    pub proof fn lemma_sum_flag_bytes_bounds(flag: Seq<bool>, bytes: Seq<i64>, n: int)
        requires
            0 <= n <= flag.len(),
            n <= bytes.len(),
            forall|i: int| 0 <= i < n && flag[i] ==> 0 <= bytes[i] <= MAX_MODEL_BYTES,
        ensures
            0 <= sum_flag_bytes(flag, bytes, n) <= n * (MAX_MODEL_BYTES as int),
        decreases n,
    {
        if n > 0 {
            lemma_sum_flag_bytes_bounds(flag, bytes, n - 1);
        }
    }

    pub proof fn lemma_sum_flag_bytes_le(f1: Seq<bool>, f2: Seq<bool>, bytes: Seq<i64>, n: int)
        requires
            0 <= n <= f1.len(),
            n <= f2.len(),
            n <= bytes.len(),
            forall|i: int| 0 <= i < n && f1[i] ==> f2[i],
            forall|i: int| 0 <= i < n && f2[i] ==> bytes[i] >= 0,
        ensures
            sum_flag_bytes(f1, bytes, n) <= sum_flag_bytes(f2, bytes, n),
        decreases n,
    {
        if n > 0 {
            lemma_sum_flag_bytes_le(f1, f2, bytes, n - 1);
        }
    }

    pub proof fn lemma_sum_flag_bytes_ext(
        f1: Seq<bool>, b1: Seq<i64>,
        f2: Seq<bool>, b2: Seq<i64>,
        n: int,
    )
        requires
            0 <= n <= f1.len(),
            n <= b1.len(),
            n <= f2.len(),
            n <= b2.len(),
            forall|i: int| 0 <= i < n ==> f1[i] == f2[i] && (f1[i] ==> b1[i] == b2[i]),
        ensures
            sum_flag_bytes(f1, b1, n) == sum_flag_bytes(f2, b2, n),
        decreases n,
    {
        if n > 0 {
            lemma_sum_flag_bytes_ext(f1, b1, f2, b2, n - 1);
        }
    }

    pub proof fn lemma_sum_flag_bytes_update(
        flag: Seq<bool>, bytes: Seq<i64>, n: int, idx: int, nf: bool, nb: i64,
    )
        requires
            0 <= idx < n <= flag.len(),
            n <= bytes.len(),
        ensures
            sum_flag_bytes(flag.update(idx, nf), bytes.update(idx, nb), n)
                == sum_flag_bytes(flag, bytes, n)
                    + (if nf { nb as int } else { 0int })
                    - (if flag[idx] { bytes[idx] as int } else { 0int }),
        decreases n,
    {
        if idx == n - 1 {
            lemma_sum_flag_bytes_ext(
                flag.update(idx, nf), bytes.update(idx, nb),
                flag, bytes, n - 1,
            );
        } else {
            lemma_sum_flag_bytes_update(flag, bytes, n - 1, idx, nf, nb);
        }
    }

    pub proof fn lemma_sum_flag_bytes_push(flag: Seq<bool>, bytes: Seq<i64>, nf: bool, nb: i64)
        requires
            flag.len() == bytes.len(),
        ensures
            sum_flag_bytes(flag.push(nf), bytes.push(nb), (flag.len() as int) + 1)
                == sum_flag_bytes(flag, bytes, flag.len() as int) + (if nf { nb as int } else { 0int }),
    {
        lemma_sum_flag_bytes_ext(flag.push(nf), bytes.push(nb), flag, bytes, flag.len() as int);
    }

    pub proof fn lemma_sum_flag_bytes_ge_elem(flag: Seq<bool>, bytes: Seq<i64>, n: int, idx: int)
        requires
            0 <= idx < n <= flag.len(),
            n <= bytes.len(),
            flag[idx],
            forall|i: int| 0 <= i < n && flag[i] ==> bytes[i] >= 0,
        ensures
            sum_flag_bytes(flag, bytes, n) >= bytes[idx] as int,
        decreases n,
    {
        if idx == n - 1 {
            lemma_sum_flag_bytes_nonneg(flag, bytes, n - 1);
        } else {
            lemma_sum_flag_bytes_ge_elem(flag, bytes, n - 1, idx);
        }
    }

    pub proof fn lemma_sum_flag_bytes_nonneg(flag: Seq<bool>, bytes: Seq<i64>, n: int)
        requires
            0 <= n <= flag.len(),
            n <= bytes.len(),
            forall|i: int| 0 <= i < n && flag[i] ==> bytes[i] >= 0,
        ensures
            sum_flag_bytes(flag, bytes, n) >= 0,
        decreases n,
    {
        if n > 0 {
            lemma_sum_flag_bytes_nonneg(flag, bytes, n - 1);
        }
    }

    pub open spec fn count_loaders(live: Seq<bool>, loader: Seq<bool>, n: int) -> int
        decreases if n > 0 { n } else { 0 },
    {
        if n <= 0 {
            0
        } else {
            count_loaders(live, loader, n - 1) + if live[n - 1] && loader[n - 1] { 1int } else { 0int }
        }
    }

    pub proof fn lemma_count_loaders_bounds(live: Seq<bool>, loader: Seq<bool>, n: int)
        requires
            0 <= n <= live.len(),
            n <= loader.len(),
        ensures
            0 <= count_loaders(live, loader, n) <= n,
        decreases n,
    {
        if n > 0 {
            lemma_count_loaders_bounds(live, loader, n - 1);
        }
    }

    pub proof fn lemma_count_loaders_ext(
        l1: Seq<bool>, d1: Seq<bool>,
        l2: Seq<bool>, d2: Seq<bool>,
        n: int,
    )
        requires
            0 <= n <= l1.len(),
            n <= d1.len(),
            n <= l2.len(),
            n <= d2.len(),
            forall|i: int| 0 <= i < n ==> (l1[i] && d1[i]) == (l2[i] && d2[i]),
        ensures
            count_loaders(l1, d1, n) == count_loaders(l2, d2, n),
        decreases n,
    {
        if n > 0 {
            lemma_count_loaders_ext(l1, d1, l2, d2, n - 1);
        }
    }

    pub proof fn lemma_count_loaders_update(
        live: Seq<bool>, loader: Seq<bool>, n: int, idx: int, nl: bool, nd: bool,
    )
        requires
            0 <= idx < n <= live.len(),
            n <= loader.len(),
        ensures
            count_loaders(live.update(idx, nl), loader.update(idx, nd), n)
                == count_loaders(live, loader, n)
                    + (if nl && nd { 1int } else { 0int })
                    - (if live[idx] && loader[idx] { 1int } else { 0int }),
        decreases n,
    {
        if idx == n - 1 {
            lemma_count_loaders_ext(
                live.update(idx, nl), loader.update(idx, nd),
                live, loader, n - 1,
            );
        } else {
            lemma_count_loaders_update(live, loader, n - 1, idx, nl, nd);
        }
    }

    pub proof fn lemma_count_loaders_push(live: Seq<bool>, loader: Seq<bool>, nl: bool, nd: bool)
        requires
            live.len() == loader.len(),
        ensures
            count_loaders(live.push(nl), loader.push(nd), (live.len() as int) + 1)
                == count_loaders(live, loader, live.len() as int) + (if nl && nd { 1int } else { 0int }),
    {
        lemma_count_loaders_ext(live.push(nl), loader.push(nd), live, loader, live.len() as int);
    }

    pub proof fn lemma_count_loaders_ge_one(live: Seq<bool>, loader: Seq<bool>, n: int, idx: int)
        requires
            0 <= idx < n <= live.len(),
            n <= loader.len(),
            live[idx] && loader[idx],
        ensures
            count_loaders(live, loader, n) >= 1,
        decreases n,
    {
        if idx == n - 1 {
            lemma_count_loaders_bounds(live, loader, n - 1);
        } else {
            lemma_count_loaders_ge_one(live, loader, n - 1, idx);
        }
    }

    #[verifier::opaque]
    pub open spec fn lru_adj_wf(prev: Seq<i32>, next: Seq<i32>, order: Seq<int>) -> bool {
        forall|k: int| 0 <= k < order.len() ==> {
            let s = #[trigger] order[k];
            prev[s] == (if k == 0 { -1int } else { order[k - 1] })
            && next[s] == (if k + 1 == order.len() { -1int } else { order[k + 1] })
        }
    }

    pub proof fn lemma_lru_adj_at(prev: Seq<i32>, next: Seq<i32>, order: Seq<int>, k: int)
        requires
            lru_adj_wf(prev, next, order),
            0 <= k < order.len(),
        ensures
            prev[order[k]] == (if k == 0 { -1int } else { order[k - 1] }),
            next[order[k]] == (if k + 1 == order.len() { -1int } else { order[k + 1] }),
    {
        reveal(lru_adj_wf);
    }

    pub open spec fn lru_links_wf(
        cap: int,
        prev: Seq<i32>,
        next: Seq<i32>,
        in_lru: Seq<bool>,
        head: i32,
        tail: i32,
        order: Seq<int>,
        pos: Map<int, int>,
    ) -> bool {
        prev.len() == cap
        && next.len() == cap
        && in_lru.len() == cap
        && cap <= MAX_MODELS as int
        && (forall|k: int| 0 <= k < order.len() ==> {
            let s = #[trigger] order[k];
            0 <= s < cap && in_lru[s] && pos.dom().contains(s) && pos[s] == k
        })
        && (forall|s: int| 0 <= s < cap && (#[trigger] in_lru[s]) ==>
            pos.dom().contains(s) && 0 <= pos[s] < order.len() && order[pos[s]] == s)
        && (forall|s: int| 0 <= s < cap && !(#[trigger] in_lru[s]) ==>
            prev[s] == -1 && next[s] == -1)
        && (order.len() == 0 ==> head == -1 && tail == -1)
        && (order.len() > 0 ==>
            head as int == order[0]
            && tail as int == order[order.len() - 1])
        && lru_adj_wf(prev, next, order)
    }

    #[verifier::opaque]
    pub open spec fn lru_wf(l: &ModelLru) -> bool {
        exists|order: Seq<int>, pos: Map<int, int>|
            #[trigger] lru_links_wf(l.prev@.len() as int, l.prev@, l.next@, l.in_lru@, l.head, l.tail, order, pos)
    }

    pub open spec fn lengths_wf(t: &ModelTable) -> bool {
        let cap = t.live@.len();
        cap <= MAX_MODELS as int
        && t.sorted@.len() <= MAX_MODELS as int
        && t.names@.len() == cap
        && t.refs@.len() == cap
        && t.bytes@.len() == cap
        && t.loader@.len() == cap
        && t.loader_at@.len() == cap
        && t.detached@.len() == cap
        && t.chained@.len() == cap
        && t.chaining@.len() == cap
        && t.chain_tries@.len() == cap
        && t.depth@.len() == cap
        && t.super_slot@.len() == cap
        && t.lru.prev@.len() == cap
        && t.lru.next@.len() == cap
        && t.lru.in_lru@.len() == cap
        && 0 <= t.chaining_depth <= MAX_CHAIN
    }

    #[verifier::opaque]
    pub open spec fn sorted_wf(
        names: Seq<Vec<u8>>,
        live: Seq<bool>,
        detached: Seq<bool>,
        sorted: Seq<usize>,
    ) -> bool {
        let cap = live.len();
        names.len() == cap
        && detached.len() == cap
        && (forall|k: int| 0 <= k < sorted.len() ==> {
            let s = (#[trigger] sorted[k]) as int;
            0 <= s < cap && live[s] && !detached[s]
        })
        && (forall|a: int, b: int| 0 <= a < b < sorted.len() ==>
            spec_strcasecmp(names[sorted[a] as int]@, names[sorted[b] as int]@) < 0)
        && (forall|s: int| 0 <= s < cap && (#[trigger] live[s]) && !detached[s] ==>
            exists|k: int| 0 <= k < sorted.len() && sorted[k] as int == s)
    }

    #[verifier::opaque]
    pub open spec fn free_slots_wf(cap: int, live: Seq<bool>, free_slots: Seq<usize>) -> bool {
        live.len() == cap
        && (forall|k: int| 0 <= k < free_slots.len() ==> {
            let s = (#[trigger] free_slots[k]) as int;
            0 <= s < cap && !live[s]
        })
        && (forall|a: int, b: int| 0 <= a < b < free_slots.len() ==>
            free_slots[a] != free_slots[b])
        && (forall|s: int| 0 <= s < cap && !(#[trigger] live[s]) ==>
            exists|k: int| 0 <= k < free_slots.len() && free_slots[k] as int == s)
    }

    #[verifier::opaque]
    pub open spec fn slots_wf(
        cap: int,
        live: Seq<bool>,
        refs: Seq<i32>,
        bytes: Seq<i64>,
        loader: Seq<bool>,
        detached: Seq<bool>,
        in_lru: Seq<bool>,
        chain_tries: Seq<i32>,
        depth: Seq<i32>,
        super_slot: Seq<i32>,
    ) -> bool {
        live.len() == cap
        && refs.len() == cap
        && bytes.len() == cap
        && loader.len() == cap
        && detached.len() == cap
        && in_lru.len() == cap
        && chain_tries.len() == cap
        && depth.len() == cap
        && super_slot.len() == cap
        && (forall|s: int| 0 <= s < cap && !(#[trigger] live[s]) ==>
            refs[s] == 0
            && bytes[s] == 0
            && !loader[s]
            && !detached[s]
            && !in_lru[s]
            && chain_tries[s] == 0
            && depth[s] == 0
            && super_slot[s] == -1)
        && (forall|s: int| 0 <= s < cap && (#[trigger] live[s]) ==>
            refs[s] >= 0
            && 0 <= bytes[s] <= MAX_MODEL_BYTES
            && (loader[s] ==> refs[s] >= 1)
            && (in_lru[s] <==> (refs[s] == 0 && !detached[s]))
            && 0 <= chain_tries[s] <= MAX_CHAIN_TRIES
            && 0 <= depth[s] <= MAX_CHAIN
            && (super_slot[s] == -1 || (0 <= super_slot[s] < cap)))
    }

    pub open spec fn model_table_wf(t: &ModelTable) -> bool {
        let cap = t.live@.len() as int;
        lengths_wf(t)
        && sorted_wf(t.names@, t.live@, t.detached@, t.sorted@)
        && free_slots_wf(cap, t.live@, t.free_slots@)
        && lru_wf(&t.lru)
        && slots_wf(cap, t.live@, t.refs@, t.bytes@, t.loader@, t.detached@, t.lru.in_lru@, t.chain_tries@, t.depth@, t.super_slot@)
        && t.total_bytes as int == sum_flag_bytes(t.live@, t.bytes@, cap)
        && t.idle_bytes as int == sum_flag_bytes(t.lru.in_lru@, t.bytes@, cap)
        && 0 <= t.idle_bytes <= t.total_bytes
        && t.loaders as int == count_loaders(t.live@, t.loader@, cap)
    }

    proof fn lemma_sorted_insert_wf(
        old_names: Seq<Vec<u8>>,
        new_names: Seq<Vec<u8>>,
        old_live: Seq<bool>,
        new_live: Seq<bool>,
        old_detached: Seq<bool>,
        new_detached: Seq<bool>,
        old_sorted: Seq<usize>,
        new_sorted: Seq<usize>,
        slot: int,
        pos: int,
    )
        requires
            sorted_wf(old_names, old_live, old_detached, old_sorted),
            0 <= pos <= old_sorted.len(),
            0 <= slot < new_live.len(),
            new_live.len() <= MAX_MODELS as int,
            new_live.len() == new_names.len() && new_live.len() == new_detached.len(),
            old_live.len() <= new_live.len(),
            slot >= old_live.len() || !old_live[slot],
            new_live[slot] && !new_detached[slot],
            forall|s: int| 0 <= s < old_live.len() && s != slot ==> (
                new_live[s] == old_live[s]
                && new_detached[s] == old_detached[s]
                && new_names[s] == old_names[s]
            ),
            forall|s: int| old_live.len() <= s < new_live.len() && s != slot ==> !new_live[s],
            new_sorted == old_sorted.insert(pos, slot as usize),
            forall|k: int| 0 <= k < pos ==>
                spec_strcasecmp(old_names[old_sorted[k] as int]@, new_names[slot]@) < 0,
            forall|k: int| pos <= k < old_sorted.len() ==>
                spec_strcasecmp(new_names[slot]@, old_names[old_sorted[k] as int]@) < 0,
        ensures
            sorted_wf(new_names, new_live, new_detached, new_sorted),
    {
        reveal(sorted_wf);
        let cap = new_live.len() as int;
        assert forall|k: int| 0 <= k < new_sorted.len() implies {
            let s = (#[trigger] new_sorted[k]) as int;
            0 <= s < cap && new_live[s] && !new_detached[s]
        } by {
            if k < pos {
                assert(new_sorted[k] == old_sorted[k]);
                assert(old_sorted[k] as int != slot);
            } else if k > pos {
                assert(new_sorted[k] == old_sorted[k - 1]);
                assert(old_sorted[k - 1] as int != slot);
            }
        }
        assert forall|a: int, b: int| 0 <= a < b < new_sorted.len() implies
            spec_strcasecmp(new_names[new_sorted[a] as int]@, new_names[new_sorted[b] as int]@) < 0 by {
            if a == pos {
                assert(new_sorted[b] == old_sorted[b - 1]);
                assert(old_sorted[b - 1] as int != slot);
            } else if b == pos {
                assert(new_sorted[a] == old_sorted[a]);
                assert(old_sorted[a] as int != slot);
            } else if b < pos {
                assert(new_sorted[a] == old_sorted[a] && new_sorted[b] == old_sorted[b]);
                assert(old_sorted[a] as int != slot && old_sorted[b] as int != slot);
            } else if a > pos {
                assert(new_sorted[a] == old_sorted[a - 1] && new_sorted[b] == old_sorted[b - 1]);
                assert(old_sorted[a - 1] as int != slot && old_sorted[b - 1] as int != slot);
            } else {
                assert(new_sorted[a] == old_sorted[a] && new_sorted[b] == old_sorted[b - 1]);
                assert(old_sorted[a] as int != slot && old_sorted[b - 1] as int != slot);
            }
        }
        assert forall|s: int| 0 <= s < cap && (#[trigger] new_live[s]) && !new_detached[s] implies
            exists|k: int| 0 <= k < new_sorted.len() && new_sorted[k] as int == s by {
            if s == slot {
                assert(0 <= pos < new_sorted.len() && new_sorted[pos] as int == slot);
            } else {
                assert(s < old_live.len() && old_live[s] && !old_detached[s]);
                let ok = choose|k: int| 0 <= k < old_sorted.len() && old_sorted[k] as int == s;
                let nk = if ok < pos { ok } else { ok + 1 };
                assert(0 <= nk < new_sorted.len() && new_sorted[nk] as int == s);
            }
        }
    }
}

/// ASCII `strcasecmp`: lower-case `'A'..='Z'` byte-by-byte and compare (`-1`, `0`, `1`).
/// Matches `ModelCache.Strcasecmp` (where `'_'` = 0x5F sorts below `'a'` = 0x61).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r as int == spec_strcasecmp(a@, b@),
        r == -1 || r == 0 || r == 1,
))]
pub fn strcasecmp_ascii(a: &[u8], b: &[u8]) -> i32 {
    let n = if a.len() < b.len() { a.len() } else { b.len() };
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n == if a@.len() < b@.len() { a@.len() } else { b@.len() },
                spec_strcasecmp(a@, b@) == spec_strcasecmp_from(a@, b@, i as int),
            ]);
            verus_builtin::decreases(n - i);
        });
        let ba = a[i];
        let bb = b[i];
        let ca: u8 = if ba >= 65 && ba <= 90 { ba + 32 } else { ba };
        let cb: u8 = if bb >= 65 && bb <= 90 { bb + 32 } else { bb };
        if ca != cb {
            return if ca < cb { -1 } else { 1 };
        }
        i += 1;
    }
    if a.len() == b.len() {
        0
    } else if a.len() < b.len() {
        -1
    } else {
        1
    }
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(l =>
    ensures
        lru_wf(&l),
        l.prev@.len() == 0,
        l.next@.len() == 0,
        l.in_lru@.len() == 0,
        l.head == -1,
        l.tail == -1,
))]
pub fn new_model_lru() -> ModelLru {
    let l = ModelLru {
        prev: Vec::new(),
        next: Vec::new(),
        in_lru: Vec::new(),
        head: -1,
        tail: -1,
    };
    #[cfg(verus_keep_ghost)]
    proof! {
        reveal(lru_wf);
        reveal(lru_adj_wf);
        assert(lru_links_wf(l.prev@.len() as int, l.prev@, l.next@, l.in_lru@, l.head, l.tail, Seq::empty(), Map::empty()));
    }
    l
}

impl ModelLru {
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            lru_wf(old(self)),
            old(self).prev@.len() < MAX_MODELS,
        ensures
            lru_wf(final(self)),
            final(self).prev@.len() == old(self).prev@.len() + 1,
            final(self).next@.len() == old(self).next@.len() + 1,
            final(self).in_lru@ == old(self).in_lru@.push(false),
            final(self).head == old(self).head,
            final(self).tail == old(self).tail,
    ))]
    pub fn grow_one(&mut self) {
        self.prev.push(-1);
        self.next.push(-1);
        self.in_lru.push(false);
        #[cfg(verus_keep_ghost)]
        proof! {
            reveal(lru_wf);
            let (ord, pmap) = choose|order: Seq<int>, pos: Map<int, int>|
                lru_links_wf(
                    old(self).prev@.len() as int, old(self).prev@, old(self).next@,
                    old(self).in_lru@, old(self).head, old(self).tail, order, pos,
                );
            assert(lru_links_wf(
                self.prev@.len() as int, self.prev@, self.next@,
                self.in_lru@, self.head, self.tail, ord, pmap,
            )) by {
                reveal(lru_adj_wf);
            }
        }
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            lru_wf(old(self)),
            slot < old(self).prev@.len(),
            !old(self).in_lru@[slot as int],
        ensures
            lru_wf(final(self)),
            final(self).prev@.len() == old(self).prev@.len(),
            final(self).next@.len() == old(self).next@.len(),
            final(self).in_lru@ == old(self).in_lru@.update(slot as int, true),
            final(self).tail == slot as i32,
            final(self).head >= 0,
    ))]
    pub fn push_mru(&mut self, slot: usize) {
        let old_tail = self.tail;
        #[cfg(verus_keep_ghost)]
        proof! {
            reveal(lru_wf);
            let (seq, _pos) = choose|order: Seq<int>, pos: Map<int, int>|
                lru_links_wf(
                    old(self).prev@.len() as int, old(self).prev@, old(self).next@,
                    old(self).in_lru@, old(self).head, old(self).tail, order, pos,
                );
            if old_tail >= 0 {
                assert(seq.len() > 0 && old_tail as int == seq[seq.len() - 1]);
                assert(0 <= old_tail < self.prev@.len() as i32);
            }
        }
        self.next[slot] = -1;
        self.prev[slot] = old_tail;
        if old_tail >= 0 {
            self.next[old_tail as usize] = slot as i32;
        } else {
            self.head = slot as i32;
        }
        self.tail = slot as i32;
        self.in_lru[slot] = true;
        #[cfg(verus_keep_ghost)]
        proof! {
            reveal(lru_wf);
            let (seq, pos) = choose|order: Seq<int>, pos: Map<int, int>|
                lru_links_wf(
                    old(self).prev@.len() as int, old(self).prev@, old(self).next@,
                    old(self).in_lru@, old(self).head, old(self).tail, order, pos,
                );
            let seq2 = seq.push(slot as int);
            let pos2 = pos.insert(slot as int, seq.len() as int);
            assert(lru_adj_wf(self.prev@, self.next@, seq2)) by {
                reveal(lru_adj_wf);
                assert forall|k: int| 0 <= k < seq2.len() implies {
                    let e = #[trigger] seq2[k];
                    self.prev@[e] == (if k == 0 { -1int } else { seq2[k - 1] })
                    && self.next@[e] == (if k + 1 == seq2.len() { -1int } else { seq2[k + 1] })
                } by {
                    if k < seq.len() {
                        let e = seq[k];
                        assert(seq2[k] == e && old(self).in_lru@[e] && e != slot as int);
                        lemma_lru_adj_at(old(self).prev@, old(self).next@, seq, k);
                        if k + 1 < seq.len() {
                            assert(pos[e] == k && pos[seq[seq.len() - 1]] == seq.len() - 1);
                            assert(e != seq[seq.len() - 1]);
                        }
                    } else if seq.len() > 0 {
                        assert(old_tail as int == seq[seq.len() - 1]);
                    }
                }
            }
            assert(lru_links_wf(
                self.prev@.len() as int, self.prev@, self.next@,
                self.in_lru@, self.head, self.tail, seq2, pos2,
            )) by {
                assert forall|k: int| 0 <= k < seq2.len() implies {
                    let e = #[trigger] seq2[k];
                    0 <= e < self.prev@.len() as int && self.in_lru@[e] && pos2.dom().contains(e) && pos2[e] == k
                } by {
                    if k < seq.len() {
                        let e = seq[k];
                        assert(seq2[k] == e && old(self).in_lru@[e] && e != slot as int);
                    }
                }
                assert forall|s: int| 0 <= s < self.prev@.len() as int && (#[trigger] self.in_lru@[s]) implies
                    pos2.dom().contains(s) && 0 <= pos2[s] < seq2.len() && seq2[pos2[s]] == s by {
                    if s != slot as int {
                        assert(old(self).in_lru@[s] && seq[pos[s]] == s);
                    }
                }
                assert forall|s: int| 0 <= s < self.prev@.len() as int && !(#[trigger] self.in_lru@[s]) implies
                    self.prev@[s] == -1 && self.next@[s] == -1 by {
                    assert(s != slot as int && !old(self).in_lru@[s]);
                    if old_tail >= 0 {
                        assert(old(self).in_lru@[old_tail as int] && s != old_tail as int);
                    }
                }
            }
        }
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            lru_wf(old(self)),
            slot < old(self).prev@.len(),
            old(self).in_lru@[slot as int],
        ensures
            lru_wf(final(self)),
            final(self).prev@.len() == old(self).prev@.len(),
            final(self).next@.len() == old(self).next@.len(),
            final(self).in_lru@ == old(self).in_lru@.update(slot as int, false),
    ))]
    pub fn remove(&mut self, slot: usize) {
        #[cfg(verus_keep_ghost)]
        proof! {
            reveal(lru_wf);
            let (seq, pos) = choose|order: Seq<int>, pos: Map<int, int>|
                lru_links_wf(
                    old(self).prev@.len() as int, old(self).prev@, old(self).next@,
                    old(self).in_lru@, old(self).head, old(self).tail, order, pos,
                );
            let idx = pos[slot as int];
            assert(0 <= idx < seq.len() && seq[idx] == slot as int);
            lemma_lru_adj_at(old(self).prev@, old(self).next@, seq, idx);
            if idx > 0 {
                assert(self.prev@[slot as int] as int == seq[idx - 1]);
                assert(0 <= seq[idx - 1] < self.prev@.len() as int);
            } else {
                assert(self.prev@[slot as int] == -1);
            }
            if idx + 1 < seq.len() {
                assert(self.next@[slot as int] as int == seq[idx + 1]);
                assert(0 <= seq[idx + 1] < self.prev@.len() as int);
            } else {
                assert(self.next@[slot as int] == -1);
            }
        }
        let p = self.prev[slot];
        let n = self.next[slot];
        if p >= 0 {
            self.next[p as usize] = n;
        } else {
            self.head = n;
        }
        if n >= 0 {
            self.prev[n as usize] = p;
        } else {
            self.tail = p;
        }
        self.prev[slot] = -1;
        self.next[slot] = -1;
        self.in_lru[slot] = false;
        #[cfg(verus_keep_ghost)]
        proof! {
            lemma_lru_after_remove(old(self), self, slot as int, p as int, n as int);
        }
    }
}

#[cfg(verus_keep_ghost)]
verus! {
    proof fn lemma_lru_adj_after_remove(
        old_lru: &ModelLru,
        new_lru: &ModelLru,
        seq: Seq<int>,
        idx: int,
        slot: int,
        p: int,
        n: int,
    )
        requires
            lru_adj_wf(old_lru.prev@, old_lru.next@, seq),
            0 <= idx < seq.len(),
            seq[idx] == slot,
            p == (if idx == 0 { -1int } else { seq[idx - 1] }),
            n == (if idx + 1 == seq.len() { -1int } else { seq[idx + 1] }),
            forall|a: int, b: int| 0 <= a < b < seq.len() ==> #[trigger] seq[a] != #[trigger] seq[b],
            forall|k: int| 0 <= k < seq.len() ==> 0 <= #[trigger] seq[k] < old_lru.prev@.len(),
            new_lru.prev@.len() == old_lru.prev@.len(),
            new_lru.next@.len() == old_lru.next@.len(),
            p >= 0 ==> new_lru.next@[p] == n,
            n >= 0 ==> new_lru.prev@[n] == p,
            forall|x: int| 0 <= x < old_lru.prev@.len() && x != slot && x != n ==>
                #[trigger] new_lru.prev@[x] == old_lru.prev@[x],
            forall|x: int| 0 <= x < old_lru.prev@.len() && x != slot && x != p ==>
                #[trigger] new_lru.next@[x] == old_lru.next@[x],
        ensures
            lru_adj_wf(new_lru.prev@, new_lru.next@, seq.remove(idx)),
    {
        reveal(lru_adj_wf);
        let seq2 = seq.remove(idx);
        assert forall|k: int| 0 <= k < seq2.len() implies {
            let e = #[trigger] seq2[k];
            new_lru.prev@[e] == (if k == 0 { -1int } else { seq2[k - 1] })
            && new_lru.next@[e] == (if k + 1 == seq2.len() { -1int } else { seq2[k + 1] })
        } by {
            let ok = if k < idx { k } else { k + 1 };
            let e = seq[ok];
            assert(seq2[k] == e && ok != idx);
            if ok < idx { assert(seq[ok] != seq[idx]); } else { assert(seq[idx] != seq[ok]); }
            lemma_lru_adj_at(old_lru.prev@, old_lru.next@, seq, ok);
            if k == idx {
                assert(ok == idx + 1 && e == n);
                if k > 0 { assert(seq2[k - 1] == seq[idx - 1] && p == seq[idx - 1]); }
            } else {
                if n >= 0 {
                    if ok < idx + 1 { assert(seq[ok] != seq[idx + 1]); } else { assert(seq[idx + 1] != seq[ok]); }
                }
                if k > 0 { assert(seq2[k - 1] == seq[ok - 1]); }
            }
            if k + 1 == idx {
                assert(ok == idx - 1 && e == p);
                if k + 1 < seq2.len() { assert(seq2[k + 1] == seq[idx + 1] && n == seq[idx + 1]); }
            } else {
                if p >= 0 {
                    if ok < idx - 1 { assert(seq[ok] != seq[idx - 1]); } else { assert(seq[idx - 1] != seq[ok]); }
                }
                if k + 1 < seq2.len() { assert(seq2[k + 1] == seq[ok + 1]); }
            }
        }
    }

    proof fn lemma_lru_after_remove(
        old_lru: &ModelLru,
        new_lru: &ModelLru,
        slot: int,
        p: int,
        n: int,
    )
        requires
            lru_wf(old_lru),
            0 <= slot < old_lru.prev@.len(),
            old_lru.in_lru@[slot],
            p == old_lru.prev@[slot] as int,
            n == old_lru.next@[slot] as int,
            new_lru.prev@.len() == old_lru.prev@.len(),
            new_lru.next@.len() == old_lru.next@.len(),
            new_lru.in_lru@ == old_lru.in_lru@.update(slot, false),
            new_lru.prev@[slot] == -1,
            new_lru.next@[slot] == -1,
            p >= 0 ==> new_lru.next@[p] == n && new_lru.head == old_lru.head,
            p < 0 ==> new_lru.head == n,
            n >= 0 ==> new_lru.prev@[n] == p && new_lru.tail == old_lru.tail,
            n < 0 ==> new_lru.tail == p,
            forall|x: int| 0 <= x < old_lru.prev@.len() && x != slot && x != n ==>
                #[trigger] new_lru.prev@[x] == old_lru.prev@[x],
            forall|x: int| 0 <= x < old_lru.prev@.len() && x != slot && x != p ==>
                #[trigger] new_lru.next@[x] == old_lru.next@[x],
        ensures
            lru_wf(new_lru),
    {
        reveal(lru_wf);
        let cap = old_lru.prev@.len() as int;
        let (seq, pos) = choose|order: Seq<int>, pos: Map<int, int>|
            lru_links_wf(cap, old_lru.prev@, old_lru.next@, old_lru.in_lru@, old_lru.head, old_lru.tail, order, pos);
        let idx = pos[slot];
        assert(0 <= idx < seq.len() && seq[idx] == slot);
        lemma_lru_adj_at(old_lru.prev@, old_lru.next@, seq, idx);
        assert forall|a: int, b: int| 0 <= a < b < seq.len() implies #[trigger] seq[a] != #[trigger] seq[b] by {
            assert(pos[seq[a]] == a && pos[seq[b]] == b);
        }
        lemma_lru_adj_after_remove(old_lru, new_lru, seq, idx, slot, p, n);
        let seq2 = seq.remove(idx);
        let pos2 = Map::new(
            pos.dom().remove(slot),
            |x: int| if pos[x] < idx { pos[x] } else { pos[x] - 1 },
        );
        assert(lru_links_wf(cap, new_lru.prev@, new_lru.next@, new_lru.in_lru@, new_lru.head, new_lru.tail, seq2, pos2)) by {
            if seq2.len() > 0 {
                if idx == 0 {
                    assert(seq2[0] == seq[1] && n == seq[1] && new_lru.head == n);
                } else {
                    assert(seq2[0] == seq[0] && p >= 0 && new_lru.head == old_lru.head);
                }
                if idx + 1 == seq.len() {
                    assert(seq2[seq2.len() - 1] == seq[idx - 1] && p == seq[idx - 1] && new_lru.tail == p);
                } else {
                    assert(seq2[seq2.len() - 1] == seq[seq.len() - 1] && n >= 0 && new_lru.tail == old_lru.tail);
                }
            }
            assert forall|k: int| 0 <= k < seq2.len() implies {
                let e = #[trigger] seq2[k];
                0 <= e < cap && new_lru.in_lru@[e] && pos2.dom().contains(e) && pos2[e] == k
            } by {
                let ok = if k < idx { k } else { k + 1 };
                let e = seq[ok];
                assert(seq2[k] == e && pos[e] == ok && e != slot);
            }
            assert forall|s: int| 0 <= s < cap && (#[trigger] new_lru.in_lru@[s]) implies
                pos2.dom().contains(s) && 0 <= pos2[s] < seq2.len() && seq2[pos2[s]] == s by {
                assert(s != slot && old_lru.in_lru@[s] && pos[s] != idx);
            }
            assert forall|s: int| 0 <= s < cap && !(#[trigger] new_lru.in_lru@[s]) implies
                new_lru.prev@[s] == -1 && new_lru.next@[s] == -1 by {
                if s != slot {
                    assert(!old_lru.in_lru@[s]);
                    if p >= 0 { assert(old_lru.in_lru@[p] && s != p); }
                    if n >= 0 { assert(old_lru.in_lru@[n] && s != n); }
                }
            }
        }
    }
}

/// Construct a fresh, empty `ModelTable`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(t =>
    ensures
        model_table_wf(&t),
        t.sorted@.len() == 0,
        t.total_bytes == 0,
        t.idle_bytes == 0,
        t.loaders == 0,
))]
pub fn new_model_table() -> ModelTable {
    let t = ModelTable {
        live: Vec::new(),
        names: Vec::new(),
        refs: Vec::new(),
        bytes: Vec::new(),
        loader: Vec::new(),
        loader_at: Vec::new(),
        detached: Vec::new(),
        chained: Vec::new(),
        chaining: Vec::new(),
        chain_tries: Vec::new(),
        depth: Vec::new(),
        super_slot: Vec::new(),
        lru: new_model_lru(),
        sorted: Vec::new(),
        free_slots: Vec::new(),
        total_bytes: 0,
        idle_bytes: 0,
        loaders: 0,
        chaining_depth: 0,
    };
    #[cfg(verus_keep_ghost)]
    proof! {
        reveal(sorted_wf);
        reveal(free_slots_wf);
        reveal(slots_wf);
    }
    t
}

impl ModelTable {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn new() -> Self {
        new_model_table()
    }

    /// Clear every resident and detached slot back to an empty table.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        ensures
            model_table_wf(final(self)),
            final(self).sorted@.len() == 0,
            final(self).total_bytes == 0,
            final(self).idle_bytes == 0,
            final(self).loaders == 0,
    ))]
    pub fn clear(&mut self) {
        *self = new_model_table();
    }

    /// Binary search over `sorted[lo..=hi]` (inclusive bounds, matching `BinarySearchModel`).
    /// Returns the index into `sorted`, or `-1` if absent.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            model_table_wf(self),
        ensures
            r == -1 || (
                0 <= r < self.sorted@.len() as i32
                && lo <= r <= hi
                && spec_strcasecmp(name@, self.names@[self.sorted@[r as int] as int]@) == 0
            ),
            (lo >= 0 && hi < self.sorted@.len() as i32 && r == -1) ==> (
                forall|k: int| lo as int <= k <= hi as int ==>
                    spec_strcasecmp(name@, self.names@[self.sorted@[k] as int]@) != 0
            ),
    ))]
    pub fn binary_search(&self, name: &[u8], lo: i32, hi: i32) -> i32 {
        if lo < 0 || hi < lo || self.sorted.is_empty() {
            return -1;
        }
        let max_hi = (self.sorted.len() - 1) as i32;
        let bound_hi = if hi > max_hi { max_hi } else { hi };
        let mut l = lo;
        let mut r = bound_hi;
        if l > r {
            return -1;
        }
        while l <= r {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    model_table_wf(self),
                    lo <= l,
                    0 <= l,
                    r <= bound_hi,
                    bound_hi == if hi > (self.sorted@.len() - 1) as i32 { (self.sorted@.len() - 1) as i32 } else { hi },
                    bound_hi < self.sorted@.len() as i32,
                    l <= r + 1,
                    forall|k: int| lo as int <= k < l as int ==>
                        spec_strcasecmp(self.names@[self.sorted@[k] as int]@, name@) < 0,
                    forall|k: int| (r as int) < k <= bound_hi as int ==>
                        spec_strcasecmp(name@, self.names@[self.sorted@[k] as int]@) < 0,
                ]);
                verus_builtin::decreases(r - l + 1);
            });
            let mid = l + (r - l) / 2;
            #[cfg(verus_keep_ghost)]
            proof! {
                reveal(sorted_wf);
            }
            let slot = self.sorted[mid as usize];
            let cmp = strcasecmp_ascii(name, &self.names[slot]);
            if cmp == 0 {
                return mid;
            }
            #[cfg(verus_keep_ghost)]
            proof! {
                reveal(sorted_wf);
                if cmp < 0 {
                    assert forall|k: int| mid as int <= k <= bound_hi as int implies
                        spec_strcasecmp(name@, self.names@[self.sorted@[k] as int]@) < 0 by {
                        if k > mid as int {
                            lemma_strcasecmp_order(name@, self.names@[self.sorted@[mid as int] as int]@, self.names@[self.sorted@[k] as int]@);
                        }
                    }
                } else {
                    lemma_strcasecmp_order(self.names@[self.sorted@[mid as int] as int]@, name@, name@);
                    assert(spec_strcasecmp(self.names@[self.sorted@[mid as int] as int]@, name@) < 0);
                    assert forall|k: int| lo as int <= k <= mid as int implies
                        spec_strcasecmp(self.names@[self.sorted@[k] as int]@, name@) < 0 by {
                        if k < mid as int {
                            lemma_strcasecmp_order(self.names@[self.sorted@[k] as int]@, self.names@[self.sorted@[mid as int] as int]@, name@);
                        }
                    }
                }
            }
            if cmp < 0 {
                if mid == 0 {
                    return -1;
                }
                r = mid - 1;
            } else {
                l = mid + 1;
            }
        }
        #[cfg(verus_keep_ghost)]
        proof! {
            if lo >= 0 && hi < self.sorted@.len() as i32 {
                assert(bound_hi == hi);
                assert forall|k: int| lo as int <= k <= hi as int implies
                    spec_strcasecmp(name@, self.names@[self.sorted@[k] as int]@) != 0 by {
                    if k < l as int {
                        lemma_strcasecmp_order(self.names@[self.sorted@[k] as int]@, name@, name@);
                    }
                }
            }
        }
        -1
    }

    /// Find the sorted insertion index `pos` for `name` (or `-1` if `name` is already present).
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(pos =>
        requires
            model_table_wf(self),
        ensures
            pos == -1 || (
                0 <= pos <= self.sorted@.len() as i32
                && (forall|k: int| 0 <= k < pos as int ==>
                    spec_strcasecmp(self.names@[self.sorted@[k] as int]@, name@) < 0)
                && (forall|k: int| pos as int <= k < self.sorted@.len() ==>
                    spec_strcasecmp(name@, self.names@[self.sorted@[k] as int]@) < 0)
            ),
    ))]
    fn find_insert_pos(&self, name: &[u8]) -> i32 {
        let len = self.sorted.len();
        let mut lo: usize = 0;
        let mut hi: usize = len;
        while lo < hi {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    model_table_wf(self),
                    lo <= hi <= len,
                    len == self.sorted@.len(),
                    forall|k: int| 0 <= k < lo as int ==>
                        spec_strcasecmp(self.names@[self.sorted@[k] as int]@, name@) < 0,
                    forall|k: int| hi as int <= k < len as int ==>
                        spec_strcasecmp(name@, self.names@[self.sorted@[k] as int]@) < 0,
                ]);
                verus_builtin::decreases(hi - lo);
            });
            let mid = lo + (hi - lo) / 2;
            #[cfg(verus_keep_ghost)]
            proof! {
                reveal(sorted_wf);
            }
            let slot = self.sorted[mid];
            let cmp = strcasecmp_ascii(name, &self.names[slot]);
            if cmp == 0 {
                return -1;
            }
            #[cfg(verus_keep_ghost)]
            proof! {
                reveal(sorted_wf);
                if cmp < 0 {
                    assert forall|k: int| mid as int <= k < len as int implies
                        spec_strcasecmp(name@, self.names@[self.sorted@[k] as int]@) < 0 by {
                        if k > mid as int {
                            lemma_strcasecmp_order(name@, self.names@[self.sorted@[mid as int] as int]@, self.names@[self.sorted@[k] as int]@);
                        }
                    }
                } else {
                    lemma_strcasecmp_order(self.names@[self.sorted@[mid as int] as int]@, name@, name@);
                    assert forall|k: int| 0 <= k <= mid as int implies
                        spec_strcasecmp(self.names@[self.sorted@[k] as int]@, name@) < 0 by {
                        if k < mid as int {
                            lemma_strcasecmp_order(self.names@[self.sorted@[k] as int]@, self.names@[self.sorted@[mid as int] as int]@, name@);
                        }
                    }
                }
            }
            if cmp < 0 {
                hi = mid;
            } else {
                lo = mid + 1;
            }
        }
        lo as i32
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(slot =>
        requires
            model_table_wf(old(self)),
            old(self).sorted@.len() < MAX_MODELS,
            old(self).free_slots@.len() > 0,
            0 <= bytes <= MAX_MODEL_BYTES,
            pos <= old(self).sorted@.len(),
            forall|k: int| 0 <= k < pos as int ==>
                spec_strcasecmp(old(self).names@[old(self).sorted@[k] as int]@, name@) < 0,
            forall|k: int| pos as int <= k < old(self).sorted@.len() ==>
                spec_strcasecmp(name@, old(self).names@[old(self).sorted@[k] as int]@) < 0,
        ensures
            model_table_wf(final(self)),
            slot < final(self).live@.len(),
            final(self).live@[slot as int],
            final(self).refs@[slot as int] == 1,
            final(self).loader@[slot as int],
            !final(self).detached@[slot as int],
            !final(self).lru.in_lru@[slot as int],
            final(self).total_bytes == old(self).total_bytes + bytes,
            final(self).idle_bytes == old(self).idle_bytes,
            final(self).loaders == old(self).loaders + 1,
            final(self).sorted@.len() == old(self).sorted@.len() + 1,
    ))]
    fn insert_into_free_slot(&mut self, pos: usize, name: Vec<u8>, bytes: i64, drip: i64) -> usize {
        let slot = match self.free_slots.pop() {
            Some(s) => s,
            None => 0,
        };
        #[cfg(verus_keep_ghost)]
        proof! {
            let cap = self.live@.len() as int;
            assert(slot < cap && !self.live@[slot as int]) by {
                reveal(free_slots_wf);
                let last_k = self.free_slots@.len() as int;
                assert(old(self).free_slots@[last_k] == slot);
            }
            assert(!self.loader@[slot as int] && !self.lru.in_lru@[slot as int]
                && self.refs@[slot as int] == 0 && self.bytes@[slot as int] == 0) by {
                reveal(slots_wf);
            }
            assert(self.total_bytes as int + bytes as int <= cap * (MAX_MODEL_BYTES as int)
                && sum_flag_bytes(self.live@.update(slot as int, true), self.bytes@.update(slot as int, bytes), cap)
                    == self.total_bytes as int + bytes as int
                && self.idle_bytes as int == sum_flag_bytes(self.lru.in_lru@, self.bytes@.update(slot as int, bytes), cap)
                && self.loaders as int + 1 <= cap
                && count_loaders(self.live@.update(slot as int, true), self.loader@.update(slot as int, true), cap)
                    == self.loaders as int + 1) by {
                reveal(slots_wf);
                lemma_sum_flag_bytes_update(self.live@, self.bytes@, cap, slot as int, true, bytes);
                lemma_sum_flag_bytes_bounds(self.live@.update(slot as int, true), self.bytes@.update(slot as int, bytes), cap);
                lemma_sum_flag_bytes_ext(self.lru.in_lru@, self.bytes@, self.lru.in_lru@, self.bytes@.update(slot as int, bytes), cap);
                lemma_count_loaders_update(self.live@, self.loader@, cap, slot as int, true, true);
                lemma_count_loaders_bounds(self.live@.update(slot as int, true), self.loader@.update(slot as int, true), cap);
            }
        }
        self.live[slot] = true;
        self.names[slot] = name;
        self.refs[slot] = 1;
        self.bytes[slot] = bytes;
        self.loader[slot] = true;
        self.loader_at[slot] = drip;
        self.detached[slot] = false;
        self.chained[slot] = false;
        self.chaining[slot] = false;
        self.chain_tries[slot] = 0;
        self.depth[slot] = 0;
        self.super_slot[slot] = -1;
        self.sorted.insert(pos, slot);
        self.total_bytes += bytes;
        self.loaders += 1;
        #[cfg(verus_keep_ghost)]
        proof! {
            let cap = self.live@.len() as int;
            lemma_sorted_insert_wf(
                old(self).names@, self.names@,
                old(self).live@, self.live@,
                old(self).detached@, self.detached@,
                old(self).sorted@, self.sorted@,
                slot as int, pos as int,
            );
            assert(free_slots_wf(cap, self.live@, self.free_slots@)) by {
                reveal(free_slots_wf);
                assert forall|s: int| 0 <= s < cap && !(#[trigger] self.live@[s]) implies
                    exists|k: int| 0 <= k < self.free_slots@.len() && self.free_slots@[k] as int == s by {
                    assert(s != slot as int);
                    let k = choose|k: int| 0 <= k < old(self).free_slots@.len() && old(self).free_slots@[k] as int == s;
                    assert(0 <= k < self.free_slots@.len() && self.free_slots@[k] as int == s);
                }
            }
            assert(slots_wf(cap, self.live@, self.refs@, self.bytes@, self.loader@, self.detached@, self.lru.in_lru@, self.chain_tries@, self.depth@, self.super_slot@)) by {
                reveal(slots_wf);
            }
        }
        slot
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(slot =>
        requires
            model_table_wf(old(self)),
            old(self).sorted@.len() < MAX_MODELS,
            old(self).live@.len() < MAX_MODELS,
            0 <= bytes <= MAX_MODEL_BYTES,
            pos <= old(self).sorted@.len(),
            forall|k: int| 0 <= k < pos as int ==>
                spec_strcasecmp(old(self).names@[old(self).sorted@[k] as int]@, name@) < 0,
            forall|k: int| pos as int <= k < old(self).sorted@.len() ==>
                spec_strcasecmp(name@, old(self).names@[old(self).sorted@[k] as int]@) < 0,
        ensures
            model_table_wf(final(self)),
            slot < final(self).live@.len(),
            final(self).live@[slot as int],
            final(self).refs@[slot as int] == 1,
            final(self).loader@[slot as int],
            !final(self).detached@[slot as int],
            !final(self).lru.in_lru@[slot as int],
            final(self).total_bytes == old(self).total_bytes + bytes,
            final(self).idle_bytes == old(self).idle_bytes,
            final(self).loaders == old(self).loaders + 1,
            final(self).sorted@.len() == old(self).sorted@.len() + 1,
    ))]
    fn insert_into_new_slot(&mut self, pos: usize, name: Vec<u8>, bytes: i64, drip: i64) -> usize {
        let slot = self.live.len();
        #[cfg(verus_keep_ghost)]
        proof! {
            let cap = self.live@.len() as int;
            assert(self.total_bytes as int + bytes as int <= (cap + 1) * (MAX_MODEL_BYTES as int)
                && sum_flag_bytes(self.live@.push(true), self.bytes@.push(bytes), cap + 1)
                    == self.total_bytes as int + bytes as int
                && sum_flag_bytes(self.lru.in_lru@.push(false), self.bytes@.push(bytes), cap + 1) == self.idle_bytes as int
                && self.loaders as int + 1 <= cap + 1
                && count_loaders(self.live@.push(true), self.loader@.push(true), cap + 1) == self.loaders as int + 1) by {
                reveal(slots_wf);
                lemma_sum_flag_bytes_push(self.live@, self.bytes@, true, bytes);
                lemma_sum_flag_bytes_bounds(self.live@.push(true), self.bytes@.push(bytes), cap + 1);
                lemma_sum_flag_bytes_push(self.lru.in_lru@, self.bytes@, false, bytes);
                lemma_count_loaders_push(self.live@, self.loader@, true, true);
                lemma_count_loaders_bounds(self.live@.push(true), self.loader@.push(true), cap + 1);
            }
        }
        self.live.push(true);
        self.names.push(name);
        self.refs.push(1);
        self.bytes.push(bytes);
        self.loader.push(true);
        self.loader_at.push(drip);
        self.detached.push(false);
        self.chained.push(false);
        self.chaining.push(false);
        self.chain_tries.push(0);
        self.depth.push(0);
        self.super_slot.push(-1);
        self.lru.grow_one();
        self.sorted.insert(pos, slot);
        self.total_bytes += bytes;
        self.loaders += 1;
        #[cfg(verus_keep_ghost)]
        proof! {
            let cap = self.live@.len() as int;
            lemma_sorted_insert_wf(
                old(self).names@, self.names@,
                old(self).live@, self.live@,
                old(self).detached@, self.detached@,
                old(self).sorted@, self.sorted@,
                slot as int, pos as int,
            );
            assert(free_slots_wf(cap, self.live@, self.free_slots@)) by {
                reveal(free_slots_wf);
            }
            assert(slots_wf(cap, self.live@, self.refs@, self.bytes@, self.loader@, self.detached@, self.lru.in_lru@, self.chain_tries@, self.depth@, self.super_slot@)) by {
                reveal(slots_wf);
            }
        }
        slot
    }

    /// Insert a newly parsed model under `name` (taking 1 loader ref at `drip`).
    /// Returns the allocated `slot_id` (`>= 0`), or `-1` if `name` is already resident or table is full.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            model_table_wf(old(self)),
            0 <= bytes <= MAX_MODEL_BYTES,
        ensures
            model_table_wf(final(self)),
            r == -1 ==> (
                final(self).sorted@ == old(self).sorted@
                && final(self).total_bytes == old(self).total_bytes
                && final(self).idle_bytes == old(self).idle_bytes
                && final(self).loaders == old(self).loaders
            ),
            r >= 0 ==> (
                (r as int) < final(self).live@.len()
                && final(self).live@[r as int]
                && final(self).refs@[r as int] == 1
                && final(self).loader@[r as int]
                && !final(self).detached@[r as int]
                && !final(self).lru.in_lru@[r as int]
                && final(self).total_bytes == old(self).total_bytes + bytes
                && final(self).idle_bytes == old(self).idle_bytes
                && final(self).loaders == old(self).loaders + 1
                && final(self).sorted@.len() == old(self).sorted@.len() + 1
            ),
    ))]
    pub fn insert_model(&mut self, name: Vec<u8>, bytes: i64, drip: i64) -> i32 {
        if self.sorted.len() >= MAX_MODELS {
            return -1;
        }
        let pos_i32 = self.find_insert_pos(&name);
        if pos_i32 < 0 {
            return -1;
        }
        let pos = pos_i32 as usize;
        let slot = if !self.free_slots.is_empty() {
            self.insert_into_free_slot(pos, name, bytes, drip)
        } else {
            if self.live.len() >= MAX_MODELS {
                return -1;
            }
            self.insert_into_new_slot(pos, name, bytes, drip)
        };
        slot as i32
    }

    /// Take over the slot's loader reference if present; otherwise increment `refs` (leaving LRU if idle).
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            model_table_wf(old(self)),
            slot < old(self).live@.len(),
            old(self).live@[slot as int],
            old(self).refs@[slot as int] < i32::MAX,
        ensures
            model_table_wf(final(self)),
            final(self).live@ == old(self).live@,
            final(self).sorted@ == old(self).sorted@,
            final(self).total_bytes == old(self).total_bytes,
            !final(self).loader@[slot as int],
            final(self).refs@[slot as int] >= 1,
            !final(self).lru.in_lru@[slot as int],
    ))]
    pub fn acquire_slot_ref(&mut self, slot: usize) {
        #[cfg(verus_keep_ghost)]
        proof! {
            reveal(slots_wf);
        }
        if self.loader[slot] {
            #[cfg(verus_keep_ghost)]
            proof! {
                let cap = self.live@.len() as int;
                lemma_count_loaders_ge_one(self.live@, self.loader@, cap, slot as int);
                lemma_count_loaders_update(self.live@, self.loader@, cap, slot as int, true, false);
                assert(self.live@.update(slot as int, true) =~= self.live@);
            }
            self.loader[slot] = false;
            self.loaders -= 1;
            #[cfg(verus_keep_ghost)]
            proof! {
                reveal(slots_wf);
            }
        } else {
            self.add_ref(slot);
        }
    }

    /// Increment `refs[slot]` (removing from `ModelLru` and subtracting from `idle_bytes` if it was idle).
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            model_table_wf(old(self)),
            slot < old(self).live@.len(),
            old(self).live@[slot as int],
            old(self).refs@[slot as int] < i32::MAX,
        ensures
            model_table_wf(final(self)),
            final(self).live@ == old(self).live@,
            final(self).sorted@ == old(self).sorted@,
            final(self).loader@ == old(self).loader@,
            final(self).total_bytes == old(self).total_bytes,
            final(self).loaders == old(self).loaders,
            final(self).refs@[slot as int] == old(self).refs@[slot as int] + 1,
            final(self).refs@[slot as int] >= 1,
            !final(self).lru.in_lru@[slot as int],
    ))]
    pub fn add_ref(&mut self, slot: usize) {
        #[cfg(verus_keep_ghost)]
        proof! {
            reveal(slots_wf);
        }
        let was_refs = self.refs[slot];
        if was_refs == 0 && self.lru.in_lru[slot] {
            let b = self.bytes[slot];
            #[cfg(verus_keep_ghost)]
            proof! {
                let cap = self.live@.len() as int;
                assert forall|i: int| 0 <= i < cap && self.lru.in_lru@[i] implies self.bytes@[i] >= 0 by {
                    let _ = self.live@[i];
                }
                lemma_sum_flag_bytes_ge_elem(self.lru.in_lru@, self.bytes@, cap, slot as int);
                lemma_sum_flag_bytes_update(self.lru.in_lru@, self.bytes@, cap, slot as int, false, b);
                assert(self.bytes@.update(slot as int, b) =~= self.bytes@);
            }
            self.lru.remove(slot);
            self.idle_bytes -= b;
            #[cfg(verus_keep_ghost)]
            proof! {
                let cap = self.live@.len() as int;
                assert forall|i: int| 0 <= i < cap && self.lru.in_lru@[i] implies self.bytes@[i] >= 0 by {
                    reveal(slots_wf);
                    assert(i != slot as int && old(self).lru.in_lru@[i]);
                    let _ = old(self).live@[i];
                }
                lemma_sum_flag_bytes_nonneg(self.lru.in_lru@, self.bytes@, cap);
            }
        }
        self.refs[slot] = was_refs + 1;
        #[cfg(verus_keep_ghost)]
        proof! {
            let cap = self.live@.len() as int;
            assert(slots_wf(cap, self.live@, self.refs@, self.bytes@, self.loader@, self.detached@, self.lru.in_lru@, self.chain_tries@, self.depth@, self.super_slot@)) by {
                reveal(slots_wf);
            }
            assert(0 <= self.idle_bytes <= self.total_bytes) by {
                reveal(slots_wf);
                assert forall|i: int| 0 <= i < cap && self.lru.in_lru@[i] implies self.live@[i] by {
                    let _ = self.live@[i];
                }
                lemma_sum_flag_bytes_le(self.lru.in_lru@, self.live@, self.bytes@, cap);
            }
        }
    }

    /// Decrement `refs[slot]`. If `refs == 0`, reports `over_release = 1` without mutating.
    /// If `refs` drops to `0` and `detached`, reports `should_evict = 1`; else pushes to `ModelLru`.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
        requires
            model_table_wf(old(self)),
        ensures
            model_table_wf(final(self)),
            final(self).live@ == old(self).live@,
            final(self).sorted@ == old(self).sorted@,
            final(self).total_bytes == old(self).total_bytes,
            (slot < old(self).live@.len() && !old(self).loader@[slot as int]) ==> (
                final(self).loader@ == old(self).loader@
                && final(self).loaders == old(self).loaders
            ),
            (slot >= old(self).live@.len() || !old(self).live@[slot as int]) ==> out.valid == 0u8,
            (slot < old(self).live@.len() && old(self).live@[slot as int] && old(self).refs@[slot as int] == 0) ==>
                (out.valid == 1u8 && out.over_release == 1u8 && final(self).refs@[slot as int] == 0),
            (slot < old(self).live@.len() && old(self).live@[slot as int] && old(self).refs@[slot as int] > 0) ==> (
                out.valid == 1u8
                && out.over_release == 0u8
                && final(self).refs@[slot as int] == old(self).refs@[slot as int] - 1
                && (final(self).refs@[slot as int] == 0 && old(self).detached@[slot as int] ==> out.should_evict == 1u8)
                && (final(self).refs@[slot as int] == 0 && !old(self).detached@[slot as int] ==>
                    out.became_idle == 1u8 && final(self).lru.in_lru@[slot as int])
            ),
    ))]
    pub fn del_ref(&mut self, slot: usize) -> DelRefOutcome {
        if slot >= self.live.len() || !self.live[slot] {
            return DelRefOutcome {
                valid: 0,
                over_release: 0,
                became_idle: 0,
                should_evict: 0,
            };
        }
        #[cfg(verus_keep_ghost)]
        proof! {
            reveal(slots_wf);
        }
        let r = self.refs[slot];
        if r == 0 {
            return DelRefOutcome {
                valid: 1,
                over_release: 1,
                became_idle: 0,
                should_evict: 0,
            };
        }
        let nr = r - 1;
        if nr == 0 && self.loader[slot] {
            #[cfg(verus_keep_ghost)]
            proof! {
                let cap = self.live@.len() as int;
                lemma_count_loaders_ge_one(self.live@, self.loader@, cap, slot as int);
                lemma_count_loaders_update(self.live@, self.loader@, cap, slot as int, true, false);
                assert(self.live@.update(slot as int, true) =~= self.live@);
            }
            self.loader[slot] = false;
            self.loaders -= 1;
        }
        self.refs[slot] = nr;
        if nr == 0 {
            if self.detached[slot] {
                return DelRefOutcome {
                    valid: 1,
                    over_release: 0,
                    became_idle: 0,
                    should_evict: 1,
                };
            }
            let b = self.bytes[slot];
            #[cfg(verus_keep_ghost)]
            proof! {
                let cap = self.live@.len() as int;
                assert(!self.lru.in_lru@[slot as int] && 0 <= b <= MAX_MODEL_BYTES);
                let new_lru = self.lru.in_lru@.update(slot as int, true);
                lemma_sum_flag_bytes_update(self.lru.in_lru@, self.bytes@, cap, slot as int, true, b);
                assert(self.bytes@.update(slot as int, b) =~= self.bytes@);
                assert forall|i: int| 0 <= i < cap && new_lru[i] implies self.live@[i] by {
                    if i != slot as int { let _ = self.live@[i]; }
                }
                lemma_sum_flag_bytes_le(new_lru, self.live@, self.bytes@, cap);
                assert(self.idle_bytes as int + b as int <= self.total_bytes as int);
            }
            self.lru.push_mru(slot);
            self.idle_bytes += b;
            #[cfg(verus_keep_ghost)]
            proof! {
                let cap = self.live@.len() as int;
                assert(self.idle_bytes as int == sum_flag_bytes(self.lru.in_lru@, self.bytes@, cap));
                assert(0 <= self.idle_bytes <= self.total_bytes);
            }
            return DelRefOutcome {
                valid: 1,
                over_release: 0,
                became_idle: 1,
                should_evict: 0,
            };
        }
        DelRefOutcome {
            valid: 1,
            over_release: 0,
            became_idle: 0,
            should_evict: 0,
        }
    }

    /// Drop a slot's loader reference and call `del_ref`.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
        requires
            model_table_wf(old(self)),
            slot < old(self).live@.len(),
            old(self).live@[slot as int],
            old(self).loader@[slot as int],
        ensures
            model_table_wf(final(self)),
            !final(self).loader@[slot as int],
            final(self).loaders + 1 == old(self).loaders,
            out.valid == 1u8,
            out.over_release == 0u8,
    ))]
    pub fn drop_loader_ref(&mut self, slot: usize) -> DelRefOutcome {
        #[cfg(verus_keep_ghost)]
        proof! {
            let cap = self.live@.len() as int;
            reveal(slots_wf);
            assert(self.refs@[slot as int] >= 1);
            lemma_count_loaders_ge_one(self.live@, self.loader@, cap, slot as int);
            lemma_count_loaders_update(self.live@, self.loader@, cap, slot as int, true, false);
            assert(self.live@.update(slot as int, true) =~= self.live@);
        }
        self.loader[slot] = false;
        self.loaders -= 1;
        #[cfg(verus_keep_ghost)]
        proof! {
            reveal(slots_wf);
        }
        self.del_ref(slot)
    }

    /// Find the first slot in `sorted` with `loader == true` whose age `drip - loader_at >= grace`,
    /// or `-1` if none.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            model_table_wf(self),
        ensures
            r == -1 || (
                0 <= r < self.live@.len() as i32
                && self.live@[r as int]
                && self.loader@[r as int]
            ),
    ))]
    pub fn find_expired_loader(&self, drip: i64, grace: i64) -> i32 {
        if self.loaders == 0 {
            return -1;
        }
        let n = self.sorted.len();
        let mut i: usize = 0;
        while i < n {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    model_table_wf(self),
                    i <= n,
                    n == self.sorted@.len(),
                ]);
                verus_builtin::decreases(n - i);
            });
            #[cfg(verus_keep_ghost)]
            proof! {
                reveal(sorted_wf);
            }
            let s = self.sorted[i];
            if self.loader[s] && drip.wrapping_sub(self.loader_at[s]) >= grace {
                return s as i32;
            }
            i += 1;
        }
        -1
    }

    /// Detach a held slot at a module edge: removes it from `sorted` and marks `detached = true`
    /// so no lookup finds it and its last `del_ref` evicts it immediately.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
        requires
            model_table_wf(old(self)),
            sorted_idx < old(self).sorted@.len(),
        ensures
            model_table_wf(final(self)),
            ok ==> (
                final(self).sorted@.len() + 1 == old(self).sorted@.len()
                && final(self).detached@[old(self).sorted@[sorted_idx as int] as int]
                && final(self).total_bytes == old(self).total_bytes
            ),
    ))]
    pub fn detach_at(&mut self, sorted_idx: usize) -> bool {
        #[cfg(verus_keep_ghost)]
        proof! {
            reveal(sorted_wf);
            reveal(slots_wf);
        }
        let slot = self.sorted[sorted_idx];
        if self.refs[slot] == 0 {
            return false;
        }
        self.sorted.remove(sorted_idx);
        self.detached[slot] = true;
        #[cfg(verus_keep_ghost)]
        proof! {
            let cap = self.live@.len() as int;
            assert(sorted_wf(self.names@, self.live@, self.detached@, self.sorted@)) by {
                reveal(sorted_wf);
                assert forall|k: int| 0 <= k < self.sorted@.len() implies {
                    let s = (#[trigger] self.sorted@[k]) as int;
                    0 <= s < cap && self.live@[s] && !self.detached@[s]
                } by {
                    let ok_idx = if k < sorted_idx as int { k } else { k + 1 };
                    assert(self.sorted@[k] == old(self).sorted@[ok_idx]);
                    assert(self.sorted@[k] != slot) by {
                        if ok_idx < sorted_idx as int {
                            lemma_strcasecmp_order(self.names@[self.sorted@[k] as int]@, self.names@[slot as int]@, self.names@[slot as int]@);
                        } else {
                            lemma_strcasecmp_order(self.names@[slot as int]@, self.names@[self.sorted@[k] as int]@, self.names@[slot as int]@);
                        }
                    }
                }
                assert forall|a: int, b: int| 0 <= a < b < self.sorted@.len() implies
                    spec_strcasecmp(self.names@[self.sorted@[a] as int]@, self.names@[self.sorted@[b] as int]@) < 0 by {
                    let oa = if a < sorted_idx as int { a } else { a + 1 };
                    let ob = if b < sorted_idx as int { b } else { b + 1 };
                    assert(oa < ob);
                    assert(self.sorted@[a] == old(self).sorted@[oa] && self.sorted@[b] == old(self).sorted@[ob]);
                }
                assert forall|s: int| 0 <= s < cap && (#[trigger] self.live@[s]) && !self.detached@[s] implies
                    exists|k: int| 0 <= k < self.sorted@.len() && self.sorted@[k] as int == s by {
                    assert(s != slot as int);
                    let ok_idx = choose|k: int| 0 <= k < old(self).sorted@.len() && old(self).sorted@[k] as int == s;
                    assert(ok_idx != sorted_idx as int);
                    let nk = if ok_idx < sorted_idx as int { ok_idx } else { ok_idx - 1 };
                    assert(0 <= nk < self.sorted@.len() && self.sorted@[nk] as int == s);
                }
            }
            assert(slots_wf(cap, self.live@, self.refs@, self.bytes@, self.loader@, self.detached@, self.lru.in_lru@, self.chain_tries@, self.depth@, self.super_slot@)) by {
                reveal(slots_wf);
            }
        }
        true
    }

    /// Find `slot`'s index in `sorted` (O(log n) via its own name, or `-1` if detached).
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(idx =>
        requires
            model_table_wf(self),
            slot < self.live@.len(),
            self.live@[slot as int],
        ensures
            self.detached@[slot as int] ==> idx == -1,
            !self.detached@[slot as int] ==> (
                0 <= idx < self.sorted@.len() as i32
                && self.sorted@[idx as int] == slot
            ),
    ))]
    fn sorted_index_of(&self, slot: usize) -> i32 {
        if self.detached[slot] {
            return -1;
        }
        let len = self.sorted.len();
        #[cfg(verus_keep_ghost)]
        proof! {
            reveal(sorted_wf);
            let k = choose|k: int| 0 <= k < self.sorted@.len() && self.sorted@[k] as int == slot as int;
            assert(len > 0);
        }
        let idx = self.binary_search(&self.names[slot], 0, (len - 1) as i32);
        #[cfg(verus_keep_ghost)]
        proof! {
            reveal(sorted_wf);
            let k = choose|k: int| 0 <= k < self.sorted@.len() && self.sorted@[k] as int == slot as int;
            lemma_strcasecmp_order(self.names@[slot as int]@, self.names@[slot as int]@, self.names@[slot as int]@);
            assert(idx >= 0);
            if idx as int != k {
                if (idx as int) < k {
                    assert(spec_strcasecmp(self.names@[self.sorted@[idx as int] as int]@, self.names@[slot as int]@) < 0);
                    lemma_strcasecmp_order(self.names@[slot as int]@, self.names@[self.sorted@[idx as int] as int]@, self.names@[slot as int]@);
                    assert(false);
                } else {
                    assert(spec_strcasecmp(self.names@[slot as int]@, self.names@[self.sorted@[idx as int] as int]@) < 0);
                    assert(false);
                }
            }
        }
        idx
    }

    /// Evict a live slot (removing it from `sorted` if not detached, from `ModelLru` if idle,
    /// adjusting `total_bytes`, `idle_bytes`, `loaders`, and returning its `super_slot` if any).
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
        requires
            model_table_wf(old(self)),
        ensures
            model_table_wf(final(self)),
            (slot >= old(self).live@.len() || !old(self).live@[slot as int]) ==> (
                out.evicted == 0u8 && out.super_slot == -1
            ),
            (slot < old(self).live@.len() && old(self).live@[slot as int]) ==> (
                out.evicted == 1u8
                && !final(self).live@[slot as int]
                && !final(self).lru.in_lru@[slot as int]
                && final(self).total_bytes == old(self).total_bytes - old(self).bytes@[slot as int]
                && (old(self).lru.in_lru@[slot as int] ==> final(self).idle_bytes == old(self).idle_bytes - old(self).bytes@[slot as int])
                && (!old(self).lru.in_lru@[slot as int] ==> final(self).idle_bytes == old(self).idle_bytes)
            ),
    ))]
    pub fn evict_slot(&mut self, slot: usize) -> EvictOutcome {
        if slot >= self.live.len() || !self.live[slot] {
            return EvictOutcome {
                evicted: 0,
                super_slot: -1,
            };
        }
        let sorted_idx = self.sorted_index_of(slot);
        if sorted_idx >= 0 {
            self.sorted.remove(sorted_idx as usize);
        }
        let b = self.bytes[slot];
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(0 <= b <= MAX_MODEL_BYTES) by {
                reveal(slots_wf);
            }
        }
        if self.lru.in_lru[slot] {
            #[cfg(verus_keep_ghost)]
            proof! {
                let cap = self.live@.len() as int;
                assert forall|i: int| 0 <= i < cap && self.lru.in_lru@[i] implies self.bytes@[i] >= 0 by {
                    reveal(slots_wf);
                    let _ = self.live@[i];
                }
                lemma_sum_flag_bytes_ge_elem(self.lru.in_lru@, self.bytes@, cap, slot as int);
                lemma_sum_flag_bytes_update(self.lru.in_lru@, self.bytes@, cap, slot as int, false, b);
                assert(self.bytes@.update(slot as int, b) =~= self.bytes@);
            }
            self.lru.remove(slot);
            self.idle_bytes -= b;
            #[cfg(verus_keep_ghost)]
            proof! {
                let cap = self.live@.len() as int;
                assert forall|i: int| 0 <= i < cap && self.lru.in_lru@[i] implies self.bytes@[i] >= 0 by {
                    reveal(slots_wf);
                    assert(i != slot as int && old(self).lru.in_lru@[i]);
                    let _ = old(self).live@[i];
                }
                lemma_sum_flag_bytes_nonneg(self.lru.in_lru@, self.bytes@, cap);
            }
        }
        if self.loader[slot] {
            #[cfg(verus_keep_ghost)]
            proof! {
                let cap = self.live@.len() as int;
                lemma_count_loaders_ge_one(self.live@, self.loader@, cap, slot as int);
                lemma_count_loaders_update(self.live@, self.loader@, cap, slot as int, true, false);
                assert(self.live@.update(slot as int, true) =~= self.live@);
            }
            self.loader[slot] = false;
            self.loaders -= 1;
        }
        #[cfg(verus_keep_ghost)]
        proof! {
            let cap = self.live@.len() as int;
            assert(0 <= b <= self.total_bytes
                && sum_flag_bytes(self.live@.update(slot as int, false), self.bytes@.update(slot as int, 0i64), cap)
                    == (self.total_bytes as int) - (b as int)
                && self.idle_bytes as int == sum_flag_bytes(self.lru.in_lru@, self.bytes@.update(slot as int, 0i64), cap)
                && 0 <= self.idle_bytes as int <= (self.total_bytes as int) - (b as int)
                && self.loaders as int == count_loaders(self.live@.update(slot as int, false), self.loader@, cap)
            ) by {
                reveal(slots_wf);
                assert forall|i: int| 0 <= i < cap && self.lru.in_lru@[i] implies self.live@.update(slot as int, false)[i] by {
                    assert(i != slot as int);
                    let _ = self.live@[i];
                }
                lemma_sum_flag_bytes_ge_elem(self.live@, self.bytes@, cap, slot as int);
                lemma_sum_flag_bytes_update(self.live@, self.bytes@, cap, slot as int, false, 0i64);
                lemma_sum_flag_bytes_ext(
                    self.lru.in_lru@, self.bytes@,
                    self.lru.in_lru@, self.bytes@.update(slot as int, 0i64),
                    cap,
                );
                lemma_sum_flag_bytes_le(self.lru.in_lru@, self.live@.update(slot as int, false), self.bytes@.update(slot as int, 0i64), cap);
                lemma_count_loaders_update(self.live@, self.loader@, cap, slot as int, false, false);
                assert(self.loader@.update(slot as int, false) =~= self.loader@);
            }
        }
        let sup = self.super_slot[slot];
        self.live[slot] = false;
        self.names[slot] = Vec::new();
        self.refs[slot] = 0;
        self.bytes[slot] = 0;
        self.loader_at[slot] = 0;
        self.detached[slot] = false;
        self.chained[slot] = false;
        self.chaining[slot] = false;
        self.chain_tries[slot] = 0;
        self.depth[slot] = 0;
        self.super_slot[slot] = -1;
        self.total_bytes -= b;
        self.free_slots.push(slot);

        #[cfg(verus_keep_ghost)]
        proof! {
            let cap = self.live@.len() as int;
            assert(sorted_wf(self.names@, self.live@, self.detached@, self.sorted@)) by {
                reveal(sorted_wf);
                if sorted_idx >= 0 {
                    assert forall|k: int| 0 <= k < self.sorted@.len() implies {
                        let s = (#[trigger] self.sorted@[k]) as int;
                        0 <= s < cap && self.live@[s] && !self.detached@[s]
                    } by {
                        let ok_idx = if k < sorted_idx as int { k } else { k + 1 };
                        assert(self.sorted@[k] == old(self).sorted@[ok_idx]);
                        assert(self.sorted@[k] != slot) by {
                            if ok_idx < sorted_idx as int {
                                lemma_strcasecmp_order(old(self).names@[self.sorted@[k] as int]@, old(self).names@[slot as int]@, old(self).names@[slot as int]@);
                            } else {
                                lemma_strcasecmp_order(old(self).names@[slot as int]@, old(self).names@[self.sorted@[k] as int]@, old(self).names@[slot as int]@);
                            }
                        }
                    }
                    assert forall|a: int, b2: int| 0 <= a < b2 < self.sorted@.len() implies
                        spec_strcasecmp(self.names@[self.sorted@[a] as int]@, self.names@[self.sorted@[b2] as int]@) < 0 by {
                        let oa = if a < sorted_idx as int { a } else { a + 1 };
                        let ob = if b2 < sorted_idx as int { b2 } else { b2 + 1 };
                        assert(self.sorted@[a] == old(self).sorted@[oa] && self.sorted@[b2] == old(self).sorted@[ob]);
                        assert(self.sorted@[a] != slot && self.sorted@[b2] != slot);
                    }
                    assert forall|s: int| 0 <= s < cap && (#[trigger] self.live@[s]) && !self.detached@[s] implies
                        exists|k: int| 0 <= k < self.sorted@.len() && self.sorted@[k] as int == s by {
                        assert(s != slot as int);
                        let ok_idx = choose|k: int| 0 <= k < old(self).sorted@.len() && old(self).sorted@[k] as int == s;
                        assert(ok_idx != sorted_idx as int);
                        let nk = if ok_idx < sorted_idx as int { ok_idx } else { ok_idx - 1 };
                        assert(0 <= nk < self.sorted@.len() && self.sorted@[nk] as int == s);
                    }
                } else {
                    assert(old(self).detached@[slot as int]);
                    assert forall|k: int| 0 <= k < self.sorted@.len() implies self.sorted@[k] != slot by {
                        assert(!old(self).detached@[self.sorted@[k] as int]);
                    }
                }
            }
            assert(free_slots_wf(cap, self.live@, self.free_slots@)) by {
                reveal(free_slots_wf);
                assert forall|a: int, b2: int| 0 <= a < b2 < self.free_slots@.len() implies
                    self.free_slots@[a] != self.free_slots@[b2] by {
                    if b2 == self.free_slots@.len() - 1 {
                        assert(!old(self).live@[old(self).free_slots@[a] as int]);
                        assert(old(self).live@[slot as int]);
                    }
                }
                assert forall|s: int| 0 <= s < cap && !(#[trigger] self.live@[s]) implies
                    exists|k: int| 0 <= k < self.free_slots@.len() && self.free_slots@[k] as int == s by {
                    if s == slot as int {
                        let k = self.free_slots@.len() - 1;
                        assert(self.free_slots@[k] as int == slot as int);
                    } else {
                        let k = choose|k: int| 0 <= k < old(self).free_slots@.len() && old(self).free_slots@[k] as int == s;
                        assert(0 <= k < self.free_slots@.len() && self.free_slots@[k] as int == s);
                    }
                }
            }
            assert(slots_wf(cap, self.live@, self.refs@, self.bytes@, self.loader@, self.detached@, self.lru.in_lru@, self.chain_tries@, self.depth@, self.super_slot@)) by {
                reveal(slots_wf);
            }
        }
        let valid_sup = if sup >= 0 && (sup as usize) < self.live.len() && self.live[sup as usize] {
            sup
        } else {
            -1
        };
        EvictOutcome {
            evicted: 1,
            super_slot: valid_sup,
        }
    }

    /// Return the least-recently-used idle slot (tail of `ModelLru`), or `-1` if no model is idle.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            model_table_wf(self),
        ensures
            r == -1 || (
                0 <= r < self.live@.len() as i32
                && self.live@[r as int]
                && self.lru.in_lru@[r as int]
                && self.refs@[r as int] == 0
                && !self.detached@[r as int]
            ),
    ))]
    pub fn lru_victim(&self) -> i32 {
        #[cfg(verus_keep_ghost)]
        proof! {
            reveal(lru_wf);
            reveal(slots_wf);
        }
        self.lru.head
    }

    /// Begin supermodel chain resolution on `slot`.
    /// Returns action: `0` = already chained/chaining, `1` = proceed (marked chaining, depth+1),
    /// `2` = chain-cap hit (`>= MAX_CHAIN`, latched chained).
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
        requires
            model_table_wf(old(self)),
            slot < old(self).live@.len(),
            old(self).live@[slot as int],
        ensures
            model_table_wf(final(self)),
            out.action == 0u8 || out.action == 1u8 || out.action == 2u8,
            out.action == 1u8 ==> (
                final(self).chaining@[slot as int]
                && final(self).chaining_depth == old(self).chaining_depth + 1
                && final(self).chaining_depth <= MAX_CHAIN
            ),
            out.action == 2u8 ==> final(self).chained@[slot as int],
    ))]
    pub fn begin_chain(&mut self, slot: usize) -> BeginChainOutcome {
        if self.chained[slot] || self.chaining[slot] {
            return BeginChainOutcome { action: 0 };
        }
        if self.chaining_depth >= MAX_CHAIN {
            self.chained[slot] = true;
            return BeginChainOutcome { action: 2 };
        }
        self.chaining[slot] = true;
        self.chaining_depth += 1;
        BeginChainOutcome { action: 1 }
    }

    /// Finish the recursive-acquire bracket started by `begin_chain` returning `1`.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            model_table_wf(old(self)),
            slot < old(self).live@.len(),
            old(self).chaining_depth > 0,
        ensures
            model_table_wf(final(self)),
            !final(self).chaining@[slot as int],
            final(self).chaining_depth + 1 == old(self).chaining_depth,
    ))]
    pub fn end_chain_guard(&mut self, slot: usize) {
        self.chaining_depth -= 1;
        self.chaining[slot] = false;
    }

    /// Mark `slot` as chained with no supermodel (`depth = 0`).
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            model_table_wf(old(self)),
            slot < old(self).live@.len(),
            old(self).live@[slot as int],
        ensures
            model_table_wf(final(self)),
            final(self).chained@[slot as int],
            final(self).depth@[slot as int] == 0,
    ))]
    pub fn mark_chain_root(&mut self, slot: usize) {
        self.chained[slot] = true;
        self.depth[slot] = 0;
        #[cfg(verus_keep_ghost)]
        proof! {
            reveal(slots_wf);
        }
    }

    /// Record a failed supermodel load for `slot`; latches `chained = true` at `MAX_CHAIN_TRIES`.
    /// Returns `true` if latched.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(latched =>
        requires
            model_table_wf(old(self)),
            slot < old(self).live@.len(),
            old(self).live@[slot as int],
        ensures
            model_table_wf(final(self)),
            latched == final(self).chained@[slot as int],
    ))]
    pub fn record_chain_miss(&mut self, slot: usize) -> bool {
        #[cfg(verus_keep_ghost)]
        proof! {
            reveal(slots_wf);
        }
        if self.chain_tries[slot] < MAX_CHAIN_TRIES {
            self.chain_tries[slot] += 1;
        }
        if self.chain_tries[slot] >= MAX_CHAIN_TRIES {
            self.chained[slot] = true;
        }
        #[cfg(verus_keep_ghost)]
        proof! {
            reveal(slots_wf);
        }
        self.chained[slot]
    }

    /// Walk up `super_slot` links from `from` (bounded by `MAX_CHAIN` hops) to test whether
    /// `target` is reachable.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            model_table_wf(self),
            from < self.live@.len(),
            target < self.live@.len(),
        ensures
            from == target ==> r,
    ))]
    pub fn reaches(&self, from: usize, target: usize) -> bool {
        let mut cur: i32 = from as i32;
        let mut hops: i32 = 0;
        while hops < MAX_CHAIN && cur >= 0 {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    model_table_wf(self),
                    from < self.live@.len(),
                    0 <= hops <= MAX_CHAIN,
                    cur == -1 || (0 <= cur < self.live@.len() as i32),
                    hops == 0 ==> cur == from as i32,
                    hops > 0 ==> from != target,
                ]);
                verus_builtin::decreases(MAX_CHAIN - hops);
            });
            if cur as usize == target {
                return true;
            }
            if !self.live[cur as usize] {
                return false;
            }
            #[cfg(verus_keep_ghost)]
            proof! {
                reveal(slots_wf);
            }
            cur = self.super_slot[cur as usize];
            hops += 1;
        }
        false
    }

    /// Link `slot` to `sup_slot` if it does not close a cycle (`sup == slot || reaches(sup, slot)`).
    /// Always latches `chained = true`.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
        requires
            model_table_wf(old(self)),
            slot < old(self).live@.len(),
            old(self).live@[slot as int],
            sup_slot < old(self).live@.len(),
            old(self).live@[sup_slot as int],
        ensures
            model_table_wf(final(self)),
            final(self).chained@[slot as int],
            slot == sup_slot ==> (out.cycle == 1u8 && out.linked == 0u8),
            out.linked == 1u8 ==> (
                out.cycle == 0u8
                && final(self).super_slot@[slot as int] == sup_slot as i32
                && 1 <= out.depth <= MAX_CHAIN
            ),
    ))]
    pub fn link_super(&mut self, slot: usize, sup_slot: usize) -> LinkSuperOutcome {
        if sup_slot == slot || self.reaches(sup_slot, slot) {
            self.chained[slot] = true;
            return LinkSuperOutcome {
                linked: 0,
                cycle: 1,
                depth: self.depth[slot],
            };
        }
        #[cfg(verus_keep_ghost)]
        proof! {
            reveal(slots_wf);
        }
        let up_depth = self.depth[sup_slot];
        let d = if up_depth < MAX_CHAIN {
            up_depth + 1
        } else {
            MAX_CHAIN
        };
        self.super_slot[slot] = sup_slot as i32;
        self.depth[slot] = d;
        self.chained[slot] = true;
        #[cfg(verus_keep_ghost)]
        proof! {
            reveal(slots_wf);
        }
        LinkSuperOutcome {
            linked: 1,
            cycle: 0,
            depth: d,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strcasecmp_matches_engine_order() {
        assert_eq!(strcasecmp_ascii(b"A_b", b"a_B"), 0);
        assert_eq!(strcasecmp_ascii(b"ab", b"abc"), -1);
        assert_eq!(strcasecmp_ascii(b"abc", b"ab"), 1);
        // '_' (0x5f) sorts below lowercase letters (0x61..0x7a).
        assert_eq!(strcasecmp_ascii(b"a_b", b"ab"), -1);
    }

    #[test]
    fn sorted_insert_lru_detach_and_cycle_guard() {
        let mut t = ModelTable::new();
        let names = ["c_wolf", "a_ba", "zzz", "c_badger", "a_fa", "m_mid"];
        for (idx, n) in names.iter().enumerate() {
            let s = t.insert_model(n.as_bytes().to_vec(), 1000, idx as i64);
            assert!(s >= 0);
            t.acquire_slot_ref(s as usize);
        }
        assert_eq!(t.sorted.len(), names.len());
        assert_eq!(t.total_bytes, 6000);
        assert_eq!(t.idle_bytes, 0);
        assert_eq!(t.loaders, 0);
        for i in 1..t.sorted.len() {
            assert!(strcasecmp_ascii(&t.names[t.sorted[i - 1]], &t.names[t.sorted[i]]) < 0);
        }
        assert!(t.binary_search(b"C_WOLF", 0, (t.sorted.len() - 1) as i32) >= 0);
        assert_eq!(t.binary_search(b"no_such", 0, (t.sorted.len() - 1) as i32), -1);

        // Release first two -> enter idle LRU.
        let s0 = t.sorted[0];
        let s1 = t.sorted[1];
        assert_eq!(t.del_ref(s0).became_idle, 1);
        assert_eq!(t.del_ref(s1).became_idle, 1);
        assert_eq!(t.idle_bytes, 2000);
        assert_eq!(t.lru_victim(), s0 as i32);

        // Evict LRU victim s0.
        let ev = t.evict_slot(s0);
        assert_eq!(ev.evicted, 1);
        assert_eq!(t.idle_bytes, 1000);
        assert_eq!(t.total_bytes, 5000);

        // Supermodel link + cycle rejection.
        let child = t.sorted[1];
        let sup = t.sorted[2];
        let lk = t.link_super(child, sup);
        assert_eq!((lk.linked, lk.cycle, lk.depth), (1, 0, 1));
        let cyc = t.link_super(sup, child);
        assert_eq!((cyc.linked, cyc.cycle), (0, 1));
    }
}
