//! Verus-verified NUI kiwi layout-solver index predicates, LRU eviction, binary
//! search, and candidate deduplication (`managed/Services/Nui/NuiSolver.cs`).

extern crate alloc;

use alloc::vec;
use alloc::vec::Vec;

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

/// Symbols at or past this id stop tracking that solver (`head` is indexed by id).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_SYMBOL: u64 = 1 << 22;

/// Number of LRU solver index slots retained at once.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SLOTS: usize = 8;

/// Symbol pair type when it is a solver-internal dummy (excluded from index).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DUMMY_TYPE: i32 = 4;

/// Compact when node count exceeds this threshold and more than half the nodes are stale.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const COMPACT_THRESHOLD: usize = 1 << 16;

/// Initial capacity of the per-symbol head index table.
pub const INIT_HEAD_CAP: usize = 1024;

/// Initial capacity of the intrusive node pool (`next`/`key`).
pub const INIT_POOL_CAP: usize = 4096;

/// Initial capacity of the per-substitute candidate index scratch list.
pub const INIT_CAND_CAP: usize = 256;

/// Whether a tracked solver should be dropped because symbols hit `MAX_SYMBOL`
/// or a stale rebuild would not amortize its previous rebuild cost.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (sym >= MAX_SYMBOL || (stale && saved < cost)),
))]
pub const fn should_evict_solver(sym: u64, stale: bool, saved: i64, cost: i64) -> bool {
    sym >= MAX_SYMBOL || (stale && saved < cost)
}

/// Whether `Substitute` must fall back to the stock full-tableau walk.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (!tracked || sym_type == DUMMY_TYPE),
))]
pub const fn should_use_stock_walk(tracked: bool, sym_type: i32) -> bool {
    !tracked || sym_type == DUMMY_TYPE
}

/// Whether the intrusive symbol->row node pool has grown sparse enough to compact.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (nodes > COMPACT_THRESHOLD && live <= usize::MAX / 2 && nodes > 2 * live),
))]
pub const fn should_compact(nodes: usize, live: usize) -> bool {
    nodes > COMPACT_THRESHOLD && live <= usize::MAX / 2 && nodes > 2 * live
}

/// Whether a solver's `m_id_tick` read on an empty tableau looks sane for this build layout.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (tick != 0 && tick < MAX_SYMBOL),
))]
pub const fn valid_empty_id_tick(tick: u64) -> bool {
    tick != 0 && tick < MAX_SYMBOL
}

/// Pick the slot with the smallest `used` timestamp (earliest index on ties).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        used.len() > 0,
    ensures
        r < used.len(),
        forall|k: int| 0 <= k < used.len() ==> used[r as int] <= used[k],
))]
pub fn select_lru_slot(used: &[u64]) -> usize {
    let mut best: usize = 0;
    let mut i: usize = 1;
    let n = used.len();
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                n == used@.len(),
                1 <= i <= n,
                best < n,
                forall|k: int| 0 <= k < i ==> used@[best as int] <= used@[k],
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

/// Binary search a `u64` slice assumed ascending, returning `Some(idx)` when `ids[idx] == target`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        match r {
            Some(idx) => idx < ids.len() && ids[idx as int] == target,
            None => true,
        },
        (forall|i: int, j: int| 0 <= i < j < ids.len() ==> ids[i] <= ids[j]) ==> (
            r.is_some() <==> exists|k: int| 0 <= k < ids.len() && ids[k] == target
        ),
))]
pub fn binary_search_u64(ids: &[u64], target: u64) -> Option<usize> {
    let n = ids.len();
    let mut lo: usize = 0;
    let mut hi: usize = n;
    while lo < hi {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                n == ids@.len(),
                lo <= hi <= n,
                (forall|i: int, j: int| 0 <= i < j < n ==> ids@[i] <= ids@[j]) ==> (
                    (forall|i: int| 0 <= i < lo ==> ids@[i] < target)
                    && (forall|j: int| hi <= j < n ==> ids@[j] >= target)
                ),
            ]);
            verus_builtin::decreases(hi - lo);
        });
        let mid = lo + (hi - lo) / 2;
        if ids[mid] < target {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    if lo < n && ids[lo] == target {
        Some(lo)
    } else {
        None
    }
}

/// Binary search an ascending `usize` slice (`_cand[0..k]` in `Covered`), returning whether `target` is present.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        (forall|i: int, j: int| 0 <= i < j < sorted.len() ==> sorted[i] <= sorted[j]) ==> (
            r <==> exists|k: int| 0 <= k < sorted.len() && sorted[k] == target
        ),
))]
pub fn binary_search_usize(sorted: &[usize], target: usize) -> bool {
    let n = sorted.len();
    let mut lo: usize = 0;
    let mut hi: usize = n;
    while lo < hi {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                n == sorted@.len(),
                lo <= hi <= n,
                (forall|i: int, j: int| 0 <= i < j < n ==> sorted@[i] <= sorted@[j]) ==> (
                    (forall|i: int| 0 <= i < lo ==> sorted@[i] < target)
                    && (forall|j: int| hi <= j < n ==> sorted@[j] >= target)
                ),
            ]);
            verus_builtin::decreases(hi - lo);
        });
        let mid = lo + (hi - lo) / 2;
        if sorted[mid] < target {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    lo < n && sorted[lo] == target
}

/// Deduplicate a non-decreasing slice in place into `v[0..u]`, returning `u`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(u =>
    requires
        forall|i: int, j: int| 0 <= i < j < old(v).len() ==> old(v)[i] <= old(v)[j],
    ensures
        final(v).len() == old(v).len(),
        u <= final(v).len(),
        final(v).len() == 0 ==> u == 0,
        final(v).len() > 0 ==> (u >= 1 && final(v)[0] == old(v)[0]),
        forall|a: int, b: int| 0 <= a < b < u ==> final(v)[a] < final(v)[b],
))]
pub fn dedup_sorted_prefix(v: &mut [usize]) -> usize {
    let n = v.len();
    if n == 0 {
        return 0;
    }
    let mut u: usize = 1;
    let mut i: usize = 1;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                n == old(v)@.len(),
                n == v@.len(),
                1 <= u <= i <= n,
                v@[0] == old(v)@[0],
                forall|a: int, b: int| 0 <= a < b < u ==> v@[a] < v@[b],
                forall|p: int| i <= p < n ==> v@[p] == old(v)@[p],
            ]);
            verus_builtin::decreases(n - i);
        });
        let cur = v[i];
        let prev = v[u - 1];
        if cur > prev {
            v[u] = cur;
            u += 1;
        }
        i += 1;
    }
    u
}

/// Per-solver symbol-to-tableau-row intrusive hash/array index.
#[derive(Clone, Debug)]
pub struct NuiSolverIndex {
    pub solver: usize,
    pub used: u64,
    pub stale: bool,
    pub compact: bool,
    pub head: Vec<i32>,
    pub next: Vec<i32>,
    pub key: Vec<u64>,
    pub nodes: usize,
    pub max_sym: usize,
    pub live: usize,
    pub saved: i64,
    pub cost: i64,
}

impl NuiSolverIndex {
    pub fn new() -> Self {
        Self {
            solver: 0,
            used: 0,
            stale: false,
            compact: false,
            head: vec![-1; INIT_HEAD_CAP],
            next: vec![0; INIT_POOL_CAP],
            key: vec![0; INIT_POOL_CAP],
            nodes: 0,
            max_sym: 0,
            live: 0,
            saved: 0,
            cost: 0,
        }
    }

    pub fn reset(&mut self) {
        let end = self.max_sym.saturating_add(1).min(self.head.len());
        self.head[..end].fill(-1);
        self.nodes = 0;
        self.max_sym = 0;
        self.live = 0;
        self.stale = false;
        self.compact = false;
        self.saved = 0;
        self.cost = 0;
    }

    pub fn clear_head(&mut self, sym: u64) {
        if sym < self.head.len() as u64 {
            self.head[sym as usize] = -1;
        }
    }

    #[inline]
    pub fn head_of(&self, sym: u64) -> i32 {
        if sym < self.head.len() as u64 {
            self.head[sym as usize]
        } else {
            -1
        }
    }

    #[inline]
    pub fn next_of(&self, node: usize) -> i32 {
        if node < self.next.len() {
            self.next[node]
        } else {
            -1
        }
    }

    #[inline]
    pub fn key_of(&self, node: usize) -> u64 {
        if node < self.key.len() {
            self.key[node]
        } else {
            0
        }
    }

    pub fn add(&mut self, sym: u64, key: u64) {
        if sym >= MAX_SYMBOL {
            self.solver = 0;
            return;
        }
        let s = sym as usize;
        if s >= self.head.len() {
            let new_len = (self.head.len().saturating_mul(2)).max(s + 1);
            self.head.resize(new_len, -1);
        }
        if self.nodes == self.next.len() {
            let new_len = self.nodes.saturating_mul(2).max(1);
            self.next.resize(new_len, 0);
            self.key.resize(new_len, 0);
        }
        let node = self.nodes;
        self.nodes += 1;
        self.key[node] = key;
        self.next[node] = self.head[s];
        self.head[s] = node as i32;
        if s > self.max_sym {
            self.max_sym = s;
        }
    }
}

impl Default for NuiSolverIndex {
    fn default() -> Self {
        Self::new()
    }
}

/// Sort `cand` ascending and deduplicate in place.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn sort_and_dedup_candidates(cand: &mut Vec<usize>) {
    if cand.len() < 2 {
        return;
    }
    cand.sort_unstable();
    let u = dedup_sorted_prefix(cand.as_mut_slice());
    cand.truncate(u);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn predicates_and_lru() {
        assert!(should_evict_solver(MAX_SYMBOL, false, 10, 1));
        assert!(!should_evict_solver(MAX_SYMBOL - 1, false, 0, 10));
        assert!(should_evict_solver(10, true, 5, 10));
        assert!(!should_evict_solver(10, true, 10, 10));

        assert!(should_use_stock_walk(false, 0));
        assert!(should_use_stock_walk(true, DUMMY_TYPE));
        assert!(!should_use_stock_walk(true, 1));

        assert!(!should_compact(COMPACT_THRESHOLD, 0));
        assert!(should_compact(COMPACT_THRESHOLD + 1, 1000));
        assert!(!should_compact(COMPACT_THRESHOLD + 1, COMPACT_THRESHOLD));

        assert!(!valid_empty_id_tick(0));
        assert!(valid_empty_id_tick(1));
        assert!(!valid_empty_id_tick(MAX_SYMBOL));

        assert_eq!(select_lru_slot(&[50, 10, 20, 10, 30]), 1);
    }

    #[test]
    fn binary_search_and_dedup() {
        let ids = [3u64, 5, 7, 9];
        assert_eq!(binary_search_u64(&ids, 5), Some(1));
        assert_eq!(binary_search_u64(&ids, 9), Some(3));
        assert_eq!(binary_search_u64(&ids, 6), None);
        assert_eq!(binary_search_u64(&[], 1), None);

        assert!(binary_search_usize(&[0, 2, 5, 9], 5));
        assert!(!binary_search_usize(&[0, 2, 5, 9], 4));

        let mut cand = vec![7, 2, 7, 1, 2, 9, 1];
        sort_and_dedup_candidates(&mut cand);
        assert_eq!(cand, vec![1, 2, 7, 9]);

        let mut empty: Vec<usize> = Vec::new();
        sort_and_dedup_candidates(&mut empty);
        assert!(empty.is_empty());
    }

    #[test]
    fn index_add_reset_and_max_sym_evict() {
        let mut ix = NuiSolverIndex::new();
        ix.solver = 0x1234;
        ix.add(3, 5);
        ix.add(3, 7);
        ix.add(2000, 9);
        assert_eq!(ix.nodes, 3);
        assert_eq!(ix.max_sym, 2000);
        let h3 = ix.head_of(3) as usize;
        assert_eq!(ix.key_of(h3), 7);
        let next3 = ix.next_of(h3) as usize;
        assert_eq!(ix.key_of(next3), 5);
        assert_eq!(ix.next_of(next3), -1);

        ix.reset();
        assert_eq!(ix.head_of(3), -1);
        assert_eq!(ix.head_of(2000), -1);
        assert_eq!(ix.nodes, 0);

        ix.add(MAX_SYMBOL, 1);
        assert_eq!(ix.solver, 0);
    }
}
