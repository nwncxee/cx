//! Verus-verified MeshArena range table, refcount conservation, sorted content-dedup index,
//! deduplicated dynamic-dirty queue, and GPU timeline-stamped placement retirement queue. [`super::arena`] is its one
//! user and holds all that is not proved here.

extern crate alloc;

use alloc::vec;
use alloc::vec::Vec;

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_RANGES: usize = 1_048_576;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DYN_DIRTY_CAP: usize = 4096;
/// The last generation a slot is handed out with: an id is `slot | generation << 20` and stays a positive `i32`, also
/// with one added. A slot that has had it is given up, so no id ever names a second tenant. At two billion loads that is
/// out of reach.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LAST_GENERATION: u32 = 2046;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RELEASE_NOT_LIVE: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RELEASE_LIVE: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RELEASE_ZERO: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RELEASE_OVER: u8 = 3;

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ParkedPlacement {
    pub stamp: i64,
    pub va: u64,
    pub ia0: u64,
    pub ia1: u64,
    pub ia2: u64,
    pub fmt: u8,
    pub _pad: [u8; 7],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ParkOutcome {
    /// `1` if the placement can be given back to VMA immediately (nothing in flight).
    pub immediate: u8,
    /// `1` if the caller must issue a `VkAskPassed(stamp, ask_gen)` callback.
    pub need_ask: u8,
    pub _pad: [u8; 2],
    pub ask_gen: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FlightAsk {
    pub ask_gen: i32,
    pub stamp: i64,
}

#[derive(Debug)]
pub struct FlightQueue {
    pub by_hand: bool,
    pub now_stamp: i64,
    pub done_stamp: i64,
    pub asked_stamp: i64,
    pub ask_gen: i32,
    pub parked: Vec<ParkedPlacement>,
    pub asks: Vec<FlightAsk>,
}

#[derive(Debug)]
pub struct ArenaBook {
    pub live: Vec<bool>,
    pub refs: Vec<u32>,
    pub slot_gen: Vec<u32>,
    pub content: Vec<u64>,
    pub content2: Vec<u64>,
    pub n_verts: Vec<u32>,
    pub n_indices: Vec<u32>,
    pub in_content: Vec<bool>,
    pub in_pending_free: Vec<bool>,
    pub in_dyn_dirty: Vec<bool>,
    pub free_list: Vec<u32>,
    /// [`LAST_GENERATION`], or less for a test.
    pub last_gen: u32,
    pub pending_free: Vec<u32>,
    pub dyn_dirty: Vec<u32>,
    pub content_keys: Vec<u64>,
    pub content_ids: Vec<u32>,
    pub high: usize,
    pub live_count: usize,
    pub total_refs: u64,
    pub over_released: u32,
    pub collisions: u32,
    pub dyn_overflow: u32,
    pub flight: FlightQueue,
}

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExParkedPlacement(ParkedPlacement);

    #[verifier::external_type_specification]
    pub struct ExParkOutcome(ParkOutcome);

    #[verifier::external_type_specification]
    pub struct ExFlightAsk(FlightAsk);

    #[verifier::external_type_specification]
    pub struct ExFlightQueue(FlightQueue);

    #[verifier::external_type_specification]
    pub struct ExArenaBook(ArenaBook);

    pub open spec fn flight_wf(f: &FlightQueue) -> bool {
        (forall|i: int, j: int|
            0 <= i < j < f.asks@.len() ==>
                f.asks@[i].ask_gen < f.asks@[j].ask_gen
                && f.asks@[i].stamp < f.asks@[j].stamp)
        && (forall|i: int|
            0 <= i < f.asks@.len() ==>
                f.asks@[i].ask_gen <= f.ask_gen
                && f.asks@[i].stamp <= f.asked_stamp)
    }

    pub open spec fn vec_distinct_u32(v: Seq<u32>) -> bool {
        forall|i: int, j: int| 0 <= i < v.len() && 0 <= j < v.len() && i != j ==> v[i] != v[j]
    }

    pub open spec fn seq_has_u32(v: Seq<u32>, x: u32) -> bool {
        exists|i: int| 0 <= i < v.len() && v[i] == x
    }

    pub open spec fn count_bool(v: Seq<bool>, n: int) -> int
        decreases n,
    {
        if n <= 0 {
            0
        } else {
            count_bool(v, n - 1) + if v[n - 1] { 1int } else { 0int }
        }
    }

    pub open spec fn sum_live_refs(live: Seq<bool>, refs: Seq<u32>, n: int) -> int
        decreases n,
    {
        if n <= 0 {
            0
        } else {
            sum_live_refs(live, refs, n - 1) + if live[n - 1] { refs[n - 1] as int } else { 0int }
        }
    }

    proof fn lemma_count_bool_bounds(v: Seq<bool>, n: int)
        requires
            0 <= n <= v.len(),
        ensures
            0 <= count_bool(v, n) <= n,
        decreases n,
    {
        if n > 0 {
            lemma_count_bool_bounds(v, n - 1);
        }
    }

    proof fn lemma_count_bool_eq(a: Seq<bool>, b: Seq<bool>, n: int)
        requires
            0 <= n <= a.len(),
            n <= b.len(),
            forall|i: int| 0 <= i < n ==> a[i] == b[i],
        ensures
            count_bool(a, n) == count_bool(b, n),
        decreases n,
    {
        if n > 0 {
            lemma_count_bool_eq(a, b, n - 1);
        }
    }

    proof fn lemma_count_bool_update(v: Seq<bool>, n: int, idx: int, nv: bool)
        requires
            0 <= idx < n <= v.len(),
        ensures
            count_bool(v.update(idx, nv), n)
                == count_bool(v, n)
                    + (if nv { 1int } else { 0int })
                    - (if v[idx] { 1int } else { 0int }),
        decreases n,
    {
        if n - 1 == idx {
            lemma_count_bool_eq(v.update(idx, nv), v, n - 1);
        } else {
            lemma_count_bool_update(v, n - 1, idx, nv);
        }
    }

    proof fn lemma_count_bool_elem_pos(v: Seq<bool>, n: int, idx: int)
        requires
            0 <= idx < n <= v.len(),
            v[idx],
        ensures
            count_bool(v, n) >= 1,
        decreases n,
    {
        if idx < n - 1 {
            lemma_count_bool_elem_pos(v, n - 1, idx);
        } else {
            lemma_count_bool_bounds(v, n - 1);
        }
    }

    proof fn lemma_sum_live_refs_nonneg(live: Seq<bool>, refs: Seq<u32>, n: int)
        requires
            0 <= n <= live.len(),
            n <= refs.len(),
        ensures
            sum_live_refs(live, refs, n) >= 0,
        decreases n,
    {
        if n > 0 {
            lemma_sum_live_refs_nonneg(live, refs, n - 1);
        }
    }

    proof fn lemma_sum_live_refs_eq(
        l1: Seq<bool>, r1: Seq<u32>,
        l2: Seq<bool>, r2: Seq<u32>,
        n: int,
    )
        requires
            0 <= n <= l1.len(),
            n <= r1.len(),
            n <= l2.len(),
            n <= r2.len(),
            forall|i: int| 0 <= i < n ==> l1[i] == l2[i] && (l1[i] ==> r1[i] == r2[i]),
        ensures
            sum_live_refs(l1, r1, n) == sum_live_refs(l2, r2, n),
        decreases n,
    {
        if n > 0 {
            lemma_sum_live_refs_eq(l1, r1, l2, r2, n - 1);
        }
    }

    proof fn lemma_sum_live_refs_update_refs(live: Seq<bool>, refs: Seq<u32>, n: int, idx: int, nr: u32)
        requires
            0 <= idx < n <= live.len(),
            n <= refs.len(),
            live[idx],
        ensures
            sum_live_refs(live, refs.update(idx, nr), n)
                == sum_live_refs(live, refs, n) + nr as int - refs[idx] as int,
        decreases n,
    {
        if n - 1 == idx {
            lemma_sum_live_refs_eq(live, refs.update(idx, nr), live, refs, n - 1);
        } else {
            lemma_sum_live_refs_update_refs(live, refs, n - 1, idx, nr);
        }
    }

    proof fn lemma_sum_live_refs_update_live(
        live: Seq<bool>,
        refs: Seq<u32>,
        n: int,
        idx: int,
        nl: bool,
        nr: u32,
    )
        requires
            0 <= idx < n <= live.len(),
            n <= refs.len(),
        ensures
            sum_live_refs(live.update(idx, nl), refs.update(idx, nr), n)
                == sum_live_refs(live, refs, n)
                    + (if nl { nr as int } else { 0int })
                    - (if live[idx] { refs[idx] as int } else { 0int }),
        decreases n,
    {
        if n - 1 == idx {
            lemma_sum_live_refs_eq(
                live.update(idx, nl),
                refs.update(idx, nr),
                live,
                refs,
                n - 1,
            );
        } else {
            lemma_sum_live_refs_update_live(live, refs, n - 1, idx, nl, nr);
        }
    }

    proof fn lemma_sum_live_refs_elem_le(live: Seq<bool>, refs: Seq<u32>, n: int, idx: int)
        requires
            0 <= idx < n <= live.len(),
            n <= refs.len(),
            live[idx],
        ensures
            refs[idx] as int <= sum_live_refs(live, refs, n),
        decreases n,
    {
        if idx == n - 1 {
            lemma_sum_live_refs_nonneg(live, refs, n - 1);
        } else {
            lemma_sum_live_refs_elem_le(live, refs, n - 1, idx);
        }
    }

    #[verifier::opaque]
    pub open spec fn slots_wf(
        high: usize,
        live: Seq<bool>,
        refs: Seq<u32>,
        slot_gen: Seq<u32>,
        content: Seq<u64>,
        content2: Seq<u64>,
        n_verts: Seq<u32>,
        n_indices: Seq<u32>,
        in_content: Seq<bool>,
        in_pending_free: Seq<bool>,
        in_dyn_dirty: Seq<bool>,
    ) -> bool {
        1 <= high <= MAX_RANGES
            && live.len() == high
            && refs.len() == high
            && slot_gen.len() == high
            && content.len() == high
            && content2.len() == high
            && n_verts.len() == high
            && n_indices.len() == high
            && in_content.len() == high
            && in_pending_free.len() == high
            && in_dyn_dirty.len() == high
            && !live[0]
            && refs[0] == 0
            && !in_content[0]
            && !in_pending_free[0]
            && !in_dyn_dirty[0]
            && (forall|r: int| 1 <= r < high as int ==> {
                !live[r] ==> (refs[r] == 0 && !in_content[r] && !in_dyn_dirty[r])
            })
    }

    #[verifier::opaque]
    pub open spec fn free_list_wf(
        high: usize,
        live: Seq<bool>,
        free_list: Seq<u32>,
        slot_gen: Seq<u32>,
        last_gen: u32,
    ) -> bool {
        live.len() == high
            && 1 <= high <= MAX_RANGES
            && vec_distinct_u32(free_list)
            && (forall|i: int| 0 <= i < free_list.len() ==> {
                let r = (#[trigger] free_list[i]) as int;
                1 <= r < high as int && !live[r]
            })
            && (forall|r: int| 1 <= r < high as int && !live[r] ==>
                slot_gen[r] >= last_gen || seq_has_u32(free_list, r as u32))
    }

    #[verifier::opaque]
    pub open spec fn flag_list_wf(
        high: usize,
        list: Seq<u32>,
        flags: Seq<bool>,
    ) -> bool {
        flags.len() == high
            && 1 <= high <= MAX_RANGES
            && vec_distinct_u32(list)
            && (forall|i: int| 0 <= i < list.len() ==> {
                let r = (#[trigger] list[i]) as int;
                1 <= r < high as int && flags[r]
            })
            && (forall|r: int| 1 <= r < high as int && flags[r] ==>
                exists|i: int| 0 <= i < list.len() && list[i] as int == r)
    }

    #[verifier::opaque]
    pub open spec fn content_index_wf(
        high: usize,
        live: Seq<bool>,
        content: Seq<u64>,
        in_content: Seq<bool>,
        keys: Seq<u64>,
        ids: Seq<u32>,
    ) -> bool {
        live.len() == high
            && content.len() == high
            && in_content.len() == high
            && keys.len() == ids.len()
            && 1 <= high <= MAX_RANGES
            && (forall|i: int, j: int| 0 <= i < j < keys.len() ==> keys[i] < keys[j])
            && (forall|i: int| 0 <= i < ids.len() ==> {
                let r = (#[trigger] ids[i]) as int;
                1 <= r < high as int
                    && live[r]
                    && in_content[r]
                    && content[r] == keys[i]
            })
            && (forall|i: int, j: int| 0 <= i < j < ids.len() ==> ids[i] != ids[j])
            && (forall|r: int| 1 <= r < high as int && in_content[r] ==>
                exists|i: int| 0 <= i < ids.len() && ids[i] as int == r && keys[i] == content[r])
    }

    pub open spec fn arena_book_wf(b: &ArenaBook) -> bool {
        slots_wf(
            b.high,
            b.live@,
            b.refs@,
            b.slot_gen@,
            b.content@,
            b.content2@,
            b.n_verts@,
            b.n_indices@,
            b.in_content@,
            b.in_pending_free@,
            b.in_dyn_dirty@,
        )
            && free_list_wf(b.high, b.live@, b.free_list@, b.slot_gen@, b.last_gen)
            && flag_list_wf(b.high, b.pending_free@, b.in_pending_free@)
            && flag_list_wf(b.high, b.dyn_dirty@, b.in_dyn_dirty@)
            && b.dyn_dirty@.len() <= DYN_DIRTY_CAP
            && content_index_wf(
                b.high,
                b.live@,
                b.content@,
                b.in_content@,
                b.content_keys@,
                b.content_ids@,
            )
            && b.live_count as int == count_bool(b.live@, b.high as int)
            && b.total_refs as int == sum_live_refs(b.live@, b.refs@, b.high as int)
            && flight_wf(&b.flight)
    }
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(f =>
    ensures
        flight_wf(&f),
        f.parked@.len() == 0,
        f.asks@.len() == 0,
))]
pub fn new_flight_queue() -> FlightQueue {
    FlightQueue {
        by_hand: false,
        now_stamp: 0,
        done_stamp: -1,
        asked_stamp: -1,
        ask_gen: 0,
        parked: Vec::new(),
        asks: Vec::new(),
    }
}

impl FlightQueue {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn new() -> Self {
        new_flight_queue()
    }

    pub fn parked_len(&self) -> usize { self.parked.len() }
    pub fn by_hand(&self) -> bool { self.by_hand }
    pub fn now_stamp(&self) -> i64 { self.now_stamp }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires flight_wf(old(self)),
        ensures flight_wf(final(self)),
    ))]
    pub fn set_by_hand(&mut self, now: i64, done: i64) {
        self.by_hand = true;
        self.now_stamp = now;
        self.done_stamp = done;
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires flight_wf(old(self)),
        ensures
            flight_wf(final(self)),
            final(self).asks@.len() == 0,
    ))]
    pub fn clear_asks(&mut self) {
        self.asks.clear();
        self.asked_stamp = -1;
    }

    /// Park a freed range's placements against `stamp`.
    /// Returns `immediate == 1` if safe to give back right away (nothing in flight);
    /// otherwise parks it and sets `need_ask == 1` when a new timeline callback must be registered.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
        requires
            flight_wf(old(self)),
        ensures
            flight_wf(final(self)),
            out.immediate == 1u8 ==> final(self).parked@ == old(self).parked@,
            out.immediate == 0u8 ==> (
                final(self).parked@.len() == old(self).parked@.len() + 1
                && final(self).parked@[old(self).parked@.len() as int].stamp == stamp
            ),
    ))]
    pub fn park(
        &mut self,
        stamp: i64,
        fmt: u8,
        va: u64,
        ia0: u64,
        ia1: u64,
        ia2: u64,
    ) -> ParkOutcome {
        if stamp < 0 || (self.by_hand && stamp <= self.done_stamp) {
            return ParkOutcome {
                immediate: 1,
                need_ask: 0,
                _pad: [0; 2],
                ask_gen: 0,
            };
        }
        self.parked.push(ParkedPlacement {
            stamp,
            va,
            ia0,
            ia1,
            ia2,
            fmt,
            _pad: [0; 7],
        });
        if stamp <= self.asked_stamp || self.by_hand || self.ask_gen == i32::MAX {
            return ParkOutcome {
                immediate: 0,
                need_ask: 0,
                _pad: [0; 2],
                ask_gen: 0,
            };
        }
        self.asked_stamp = stamp;
        self.ask_gen = self.ask_gen + 1;
        let g = self.ask_gen;
        self.asks.push(FlightAsk { ask_gen: g, stamp });
        ParkOutcome {
            immediate: 0,
            need_ask: 1,
            _pad: [0; 2],
            ask_gen: g,
        }
    }

    /// Asks for all that is parked in one, when no ask is on its way: the last was refused. `stamp` is what something freed
    /// now waits for, and so late enough for everything freed before. The new ask, 0 where there is none.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(g =>
        requires
            flight_wf(old(self)),
        ensures
            flight_wf(final(self)),
            final(self).parked@.len() == old(self).parked@.len(),
            forall|k: int| 0 <= k < final(self).parked@.len() ==> final(self).parked@[k].stamp <= stamp,
            g != 0 ==> final(self).asks@.len() == 1 && final(self).asks@[0].stamp == stamp,
    ))]
    fn ask_all(&mut self, stamp: i64) -> i32 {
        let len = self.parked.len();
        let mut i: usize = 0;
        while i < len {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    i <= len,
                    len == self.parked@.len(),
                    len == old(self).parked@.len(),
                    self.asks@ == old(self).asks@,
                    self.ask_gen == old(self).ask_gen,
                    self.asked_stamp == old(self).asked_stamp,
                    flight_wf(self),
                    forall|k: int| 0 <= k < i as int ==> self.parked@[k].stamp <= stamp,
                ]);
                verus_builtin::decreases(len - i);
            });
            if self.parked[i].stamp > stamp {
                let mut p = self.parked[i];
                p.stamp = stamp;
                self.parked[i] = p;
            }
            i += 1;
        }
        if len == 0 || !self.asks.is_empty() || self.ask_gen == i32::MAX {
            return 0;
        }
        self.asked_stamp = stamp;
        self.ask_gen = self.ask_gen + 1;
        self.asks.push(FlightAsk { ask_gen: self.ask_gen, stamp });
        self.ask_gen
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn ask_again(&mut self, stamp: i64) -> Option<i32> {
        if self.by_hand || !self.asks.is_empty() {
            return None;
        }
        Some(self.ask_all(stamp)).filter(|g| *g != 0)
    }

    /// Resolve a backend `OnFlightPassed(gen, ran)` callback.
    /// Returns `true` and writes the resolved `done` stamp when `gen` matched a live ask;
    /// stale/reset asks return `false`.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(matched =>
        requires
            flight_wf(old(self)),
        ensures
            flight_wf(final(self)),
            !matched ==> final(self).asks@ == old(self).asks@,
    ))]
    pub fn resolve_ask(&mut self, ask_gen: i32, ran: bool, stamp_out: &mut i64) -> bool {
        let len = self.asks.len();
        let mut at: usize = 0;
        let mut found = false;
        while at < len && !found {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    at <= len,
                    len == self.asks@.len(),
                    self.asks@ == old(self).asks@,
                    flight_wf(self),
                    found ==> (at < len && self.asks@[at as int].ask_gen == ask_gen),
                ]);
                verus_builtin::decreases((len - at, if found { 0int } else { 1int }));
            });
            if self.asks[at].ask_gen == ask_gen {
                found = true;
            } else {
                at += 1;
            }
        }
        if !found {
            *stamp_out = -1;
            return false;
        }
        let stamp = if ran { self.asks[at].stamp } else { i64::MAX };
        let drop_n = at + 1;
        let mut kept: Vec<FlightAsk> = Vec::with_capacity(len - drop_n);
        let mut i = drop_n;
        while i < len {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    drop_n <= i <= len,
                    len == self.asks@.len(),
                    kept@.len() == (i - drop_n) as int,
                    forall|k: int| 0 <= k < kept@.len() ==> kept@[k] == self.asks@[drop_n as int + k],
                    flight_wf(self),
                ]);
                verus_builtin::decreases(len - i);
            });
            kept.push(self.asks[i]);
            i += 1;
        }
        self.asks = kept;
        *stamp_out = stamp;
        true
    }

    /// Reclaim placements whose `stamp <= done` into `out` (up to `out.len()`), keeping all
    /// still-in-flight placements (`stamp > done`) and any overflow safely parked.
    ///
    /// Proves GPU-safe reclamation:
    /// - Every emitted placement has `stamp <= done`.
    /// - Exact conservation: `written + final(parked).len() == old(parked).len()`.
    /// - When `written < out.len()`, NO placement with `stamp <= done` remains parked.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(written =>
        requires
            flight_wf(old(self)),
        ensures
            flight_wf(final(self)),
            written <= old(out)@.len(),
            written + final(self).parked@.len() == old(self).parked@.len(),
            forall|k: int| 0 <= k < written as int ==> final(out)@[k].stamp <= done,
            written < old(out)@.len() ==>
                forall|k: int| 0 <= k < final(self).parked@.len() ==> final(self).parked@[k].stamp > done,
    ))]
    pub fn reclaim_up_to(&mut self, done: i64, out: &mut [ParkedPlacement]) -> usize {
        let len = self.parked.len();
        let cap = out.len();
        let mut written: usize = 0;
        let mut kept: Vec<ParkedPlacement> = Vec::new();
        let mut i: usize = 0;
        while i < len {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    i <= len,
                    len == self.parked@.len(),
                    self.parked@ == old(self).parked@,
                    written <= cap,
                    cap == out@.len(),
                    cap == old(out)@.len(),
                    written + kept@.len() == i,
                    flight_wf(self),
                    forall|k: int| 0 <= k < written as int ==> out@[k].stamp <= done,
                    written < cap ==>
                        forall|k: int| 0 <= k < kept@.len() ==> kept@[k].stamp > done,
                ]);
                verus_builtin::decreases(len - i);
            });
            let p = self.parked[i];
            if p.stamp <= done && written < cap {
                out[written] = p;
                written += 1;
            } else {
                kept.push(p);
            }
            i += 1;
        }
        self.parked = kept;
        written
    }
}

/// Binary search `keys` (strictly ascending) for `target`.
/// Returns `(found, pos)`: if `found`, `keys[pos] == target`; else `pos` is the insertion index.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    requires
        forall|i: int, j: int| 0 <= i < j < keys@.len() ==> keys@[i] < keys@[j],
    ensures
        res.1 <= keys@.len(),
        res.0 ==> (res.1 < keys@.len() && keys@[res.1 as int] == target),
        !res.0 ==> (
            (forall|i: int| 0 <= i < res.1 as int ==> keys@[i] < target)
            && (forall|i: int| res.1 as int <= i < keys@.len() ==> target < keys@[i])
            && (forall|i: int| 0 <= i < keys@.len() ==> keys@[i] != target)
        ),
))]
fn bsearch_u64(keys: &Vec<u64>, target: u64) -> (bool, usize) {
    let mut lo: usize = 0;
    let mut hi: usize = keys.len();
    while lo < hi {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                lo <= hi <= keys@.len(),
                forall|i: int, j: int| 0 <= i < j < keys@.len() ==> keys@[i] < keys@[j],
                forall|i: int| 0 <= i < lo as int ==> keys@[i] < target,
                forall|i: int| hi as int <= i < keys@.len() ==> target < keys@[i],
            ]);
            verus_builtin::decreases(hi - lo);
        });
        let mid = lo + (hi - lo) / 2;
        let k = keys[mid];
        if k == target {
            return (true, mid);
        } else if k < target {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    (false, lo)
}

/// Swap-remove `val` from a distinct `Vec<u32>`, returning `true` iff removed.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(removed =>
    requires
        vec_distinct_u32(old(v)@),
    ensures
        vec_distinct_u32(final(v)@),
        forall|i: int| 0 <= i < final(v)@.len() ==> final(v)@[i] != val,
        forall|x: u32| seq_has_u32(final(v)@, x)
            <==> (seq_has_u32(old(v)@, x) && x != val),
        removed <==> seq_has_u32(old(v)@, val),
        final(v)@.len() == old(v)@.len() - if removed { 1int } else { 0int },
))]
fn vec_swap_remove_u32(v: &mut Vec<u32>, val: u32) -> bool {
    let len = v.len();
    let mut idx: usize = 0;
    let mut found = false;
    while idx < len && !found {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                idx <= len,
                len == v@.len(),
                v@ == old(v)@,
                vec_distinct_u32(v@),
                !found ==> forall|j: int| 0 <= j < idx as int ==> v@[j] != val,
                found ==> (idx < len && v@[idx as int] == val),
            ]);
            verus_builtin::decreases((len - idx, if found { 0int } else { 1int }));
        });
        if v[idx] == val {
            found = true;
        } else {
            idx += 1;
        }
    }
    if !found {
        return false;
    }
    let last = v.pop();
    if idx < v.len() {
        if let Some(lv) = last {
            v[idx] = lv;
        }
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        let ov = old(v)@;
        assert(vec_distinct_u32(v@)) by {
            assert forall|i: int, j: int|
                0 <= i < v@.len() && 0 <= j < v@.len() && i != j
                implies v@[i] != v@[j] by {
                let oi = if i == idx as int { ov.len() - 1 } else { i };
                let oj = if j == idx as int { ov.len() - 1 } else { j };
                assert(0 <= oi < ov.len() && 0 <= oj < ov.len() && oi != oj);
                assert(v@[i] == ov[oi] && v@[j] == ov[oj]);
            };
        };
        assert forall|i: int| 0 <= i < v@.len() implies v@[i] != val by {
            let oi = if i == idx as int { ov.len() - 1 } else { i };
            assert(oi != idx as int && v@[i] == ov[oi]);
        };
        assert forall|x: u32|
            seq_has_u32(v@, x) <==> (seq_has_u32(ov, x) && x != val) by {
            if seq_has_u32(v@, x) {
                let i = choose|i: int| 0 <= i < v@.len() && v@[i] == x;
                let oi = if i == idx as int { ov.len() - 1 } else { i };
                assert(0 <= oi < ov.len() && ov[oi] == x && oi != idx as int);
            }
            if seq_has_u32(ov, x) && x != val {
                let oi = choose|i: int| 0 <= i < ov.len() && ov[i] == x;
                assert(oi != idx as int);
                if oi == ov.len() - 1 {
                    assert(idx < v@.len() && v@[idx as int] == x);
                } else {
                    assert(oi < v@.len() && v@[oi] == x);
                }
            }
        };
    }
    true
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(b =>
    ensures
        arena_book_wf(&b),
        b.high == 1,
        b.live_count == 0,
        b.total_refs == 0,
        b.flight.parked@.len() == 0,
))]
pub fn new_arena_book() -> ArenaBook {
    let b = ArenaBook {
        live: vec![false; 1],
        refs: vec![0u32; 1],
        slot_gen: vec![0u32; 1],
        content: vec![0u64; 1],
        content2: vec![0u64; 1],
        n_verts: vec![0u32; 1],
        n_indices: vec![0u32; 1],
        in_content: vec![false; 1],
        in_pending_free: vec![false; 1],
        in_dyn_dirty: vec![false; 1],
        free_list: Vec::new(),
        last_gen: LAST_GENERATION,
        pending_free: Vec::new(),
        dyn_dirty: Vec::new(),
        content_keys: Vec::new(),
        content_ids: Vec::new(),
        high: 1,
        live_count: 0,
        total_refs: 0,
        over_released: 0,
        collisions: 0,
        dyn_overflow: 0,
        flight: new_flight_queue(),
    };
    #[cfg(verus_keep_ghost)]
    proof! {
        reveal(slots_wf);
        reveal(free_list_wf);
        reveal(flag_list_wf);
        reveal(content_index_wf);
        assert(count_bool(b.live@, 0) == 0 && count_bool(b.live@, 1) == 0);
        assert(sum_live_refs(b.live@, b.refs@, 0) == 0 && sum_live_refs(b.live@, b.refs@, 1) == 0);
    }
    b
}

impl ArenaBook {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn new() -> Self {
        new_arena_book()
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires arena_book_wf(old(self)),
        ensures
            arena_book_wf(final(self)),
            final(self).high == 1,
            final(self).live_count == 0,
            final(self).total_refs == 0,
            final(self).flight.parked@.len() == 0,
    ))]
    pub fn reset(&mut self) {
        let last_gen = self.last_gen;
        *self = new_arena_book();
        self.last_gen = last_gen;
        #[cfg(verus_keep_ghost)]
        proof! {
            reveal(slots_wf);
            reveal(free_list_wf);
        }
    }

    pub fn high(&self) -> usize { self.high }
    pub fn live_count(&self) -> usize { self.live_count }
    /// Slots given up, each past its last generation.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn retired(&self) -> usize { self.high - 1 - self.live_count - self.free_list.len() }
    pub fn total_refs(&self) -> u64 { self.total_refs }
    pub fn over_released(&self) -> u32 { self.over_released }
    pub fn collisions(&self) -> u32 { self.collisions }
    pub fn dyn_overflow(&self) -> u32 { self.dyn_overflow }
    pub fn reset_dyn_overflow(&mut self) { self.dyn_overflow = 0; }
    pub fn pending_free_len(&self) -> usize { self.pending_free.len() }
    pub fn dyn_dirty_len(&self) -> usize { self.dyn_dirty.len() }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
        requires arena_book_wf(self),
        ensures ok <==> (1 <= id < self.high && self.live@[id as int]),
    ))]
    pub fn is_live(&self, id: usize) -> bool {
        #[cfg(verus_keep_ghost)]
        proof! { reveal(slots_wf); }
        id >= 1 && id < self.high && self.live[id]
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires arena_book_wf(self),
        ensures r == if 1 <= id < self.high && self.live@[id as int] { self.refs@[id as int] } else { 0u32 },
    ))]
    pub fn refs_of(&self, id: usize) -> u32 {
        #[cfg(verus_keep_ghost)]
        proof! { reveal(slots_wf); }
        if id >= 1 && id < self.high && self.live[id] { self.refs[id] } else { 0 }
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(g =>
        requires arena_book_wf(self),
        ensures g == if id < self.high { self.slot_gen@[id as int] } else { 0u32 },
    ))]
    pub fn gen_of(&self, id: usize) -> u32 {
        #[cfg(verus_keep_ghost)]
        proof! { reveal(slots_wf); }
        if id < self.high { self.slot_gen[id] } else { 0 }
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(c =>
        requires arena_book_wf(self),
    ))]
    pub fn content_of(&self, id: usize) -> u64 {
        #[cfg(verus_keep_ghost)]
        proof! { reveal(slots_wf); }
        if id < self.high { self.content[id] } else { 0 }
    }

    /// Look up live range by primary hash `c1` (checking `(c2, n_verts, n_indices)`).
    /// Returns live `id >= 1` on exact match; `0` on miss (and bumps `collisions` if `c1`
    /// matched a live range with differing secondary hash or counts).
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(id =>
        requires
            arena_book_wf(old(self)),
        ensures
            arena_book_wf(final(self)),
            id == 0u32 || (
                1 <= (id as usize) < final(self).high
                && final(self).live@[id as int]
                && final(self).content@[id as int] == c1
                && final(self).content2@[id as int] == c2
                && final(self).n_verts@[id as int] == n_verts
                && final(self).n_indices@[id as int] == n_indices
            ),
    ))]
    pub fn lookup_content(&mut self, c1: u64, c2: u64, n_verts: u32, n_indices: u32) -> u32 {
        #[cfg(verus_keep_ghost)]
        proof! {
            reveal(slots_wf);
            reveal(content_index_wf);
        }
        let (found, pos) = bsearch_u64(&self.content_keys, c1);
        if !found {
            return 0;
        }
        let r = self.content_ids[pos] as usize;
        if self.content2[r] == c2 && self.n_verts[r] == n_verts && self.n_indices[r] == n_indices {
            r as u32
        } else {
            self.collisions = self.collisions.saturating_add(1);
            0
        }
    }

    /// Look up live range by primary key `c1` alone (used by `AcquireDynamic`).
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(id =>
        requires
            arena_book_wf(self),
        ensures
            id == 0u32 || (
                1 <= (id as usize) < self.high
                && self.live@[id as int]
                && self.content@[id as int] == c1
            ),
    ))]
    pub fn lookup_key(&self, c1: u64) -> u32 {
        #[cfg(verus_keep_ghost)]
        proof! {
            reveal(slots_wf);
            reveal(content_index_wf);
        }
        let (found, pos) = bsearch_u64(&self.content_keys, c1);
        if !found { 0 } else { self.content_ids[pos] }
    }

    /// Increment refcount on live range `id`. Returns `true` iff `id` was live and did not overflow.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
        requires
            arena_book_wf(old(self)),
        ensures
            arena_book_wf(final(self)),
            ok ==> (
                1 <= id < final(self).high
                && final(self).live@[id as int]
                && final(self).refs@[id as int] == old(self).refs@[id as int] + 1
                && final(self).total_refs == old(self).total_refs + 1
            ),
    ))]
    pub fn add_ref(&mut self, id: usize) -> bool {
        #[cfg(verus_keep_ghost)]
        proof! { reveal(slots_wf); }
        if id < 1 || id >= self.high || !self.live[id] {
            return false;
        }
        if self.refs[id] == u32::MAX || self.total_refs == u64::MAX {
            return false;
        }
        let next_r = self.refs[id] + 1;
        self.refs[id] = next_r;
        self.total_refs = self.total_refs + 1;
        #[cfg(verus_keep_ghost)]
        proof! {
            reveal(slots_wf);
            lemma_sum_live_refs_update_refs(old(self).live@, old(self).refs@, self.high as int, id as int, next_r);
        }
        true
    }

    /// Allocate a new live range slot (`refs = 1`, not yet registered in `content_index`).
    /// Returns `0` when the table has reached `MAX_RANGES` or `total_refs` would overflow.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(id =>
        requires
            arena_book_wf(old(self)),
        ensures
            arena_book_wf(final(self)),
            id == 0u32 || (
                1 <= (id as usize) < final(self).high
                && final(self).live@[id as int]
                && final(self).refs@[id as int] == 1u32
                && !final(self).in_content@[id as int]
                && final(self).live_count == old(self).live_count + 1
                && final(self).total_refs == old(self).total_refs + 1
            ),
    ))]
    pub fn alloc_slot(&mut self) -> u32 {
        if self.total_refs == u64::MAX {
            return 0;
        }
        if let Some(id_u32) = self.free_list.pop() {
            let id = id_u32 as usize;
            #[cfg(verus_keep_ghost)]
            proof! {
                reveal(slots_wf);
                reveal(free_list_wf);
                assert(old(self).free_list@[old(self).free_list@.len() - 1] == id_u32);
                assert(1 <= id < self.high && !old(self).live@[id as int]);
                lemma_count_bool_bounds(old(self).live@, self.high as int);
            }
            self.live[id] = true;
            self.refs[id] = 1;
            self.slot_gen[id] = self.slot_gen[id].wrapping_add(1);
            self.content[id] = 0;
            self.content2[id] = 0;
            self.n_verts[id] = 0;
            self.n_indices[id] = 0;
            self.live_count = self.live_count + 1;
            self.total_refs = self.total_refs + 1;
            #[cfg(verus_keep_ghost)]
            proof! {
                reveal(slots_wf);
                reveal(free_list_wf);
                reveal(flag_list_wf);
                reveal(content_index_wf);
                let of = old(self).free_list@;
                assert(self.free_list@ =~= of.subrange(0, of.len() - 1));
                lemma_count_bool_update(old(self).live@, self.high as int, id as int, true);
                lemma_sum_live_refs_update_live(old(self).live@, old(self).refs@, self.high as int, id as int, true, 1u32);
                assert forall|i: int| 0 <= i < self.free_list@.len() implies {
                    let r = (#[trigger] self.free_list@[i]) as int;
                    1 <= r < self.high as int && !self.live@[r]
                } by {
                    assert(self.free_list@[i] == of[i]);
                    assert(of[i] != of[of.len() - 1]);
                };
                assert forall|r: int| 1 <= r < self.high as int && !self.live@[r] implies
                    self.slot_gen@[r] >= self.last_gen || seq_has_u32(self.free_list@, r as u32) by {
                    assert(r != id as int);
                    assert(self.slot_gen@[r] == old(self).slot_gen@[r]);
                    if self.slot_gen@[r] < self.last_gen {
                        assert(seq_has_u32(of, r as u32));
                        let i = choose|i: int| 0 <= i < of.len() && of[i] == r as u32;
                        assert(i < of.len() - 1 && self.free_list@[i] == of[i]);
                    }
                };
                assert forall|i: int| 0 <= i < self.content_ids@.len() implies {
                    let r = (#[trigger] self.content_ids@[i]) as int;
                    1 <= r < self.high as int
                        && self.live@[r]
                        && self.in_content@[r]
                        && self.content@[r] == self.content_keys@[i]
                } by {
                    let r = self.content_ids@[i] as int;
                    assert(old(self).live@[r]);
                    assert(r != id as int);
                };
            }
            id_u32
        } else if self.high < MAX_RANGES {
            let id = self.high;
            #[cfg(verus_keep_ghost)]
            proof! {
                reveal(slots_wf);
                lemma_count_bool_bounds(old(self).live@, old(self).high as int);
            }
            self.live.push(true);
            self.refs.push(1);
            self.slot_gen.push(0);
            self.content.push(0);
            self.content2.push(0);
            self.n_verts.push(0);
            self.n_indices.push(0);
            self.in_content.push(false);
            self.in_pending_free.push(false);
            self.in_dyn_dirty.push(false);
            self.high = id + 1;
            self.live_count = self.live_count + 1;
            self.total_refs = self.total_refs + 1;
            #[cfg(verus_keep_ghost)]
            proof! {
                reveal(slots_wf);
                reveal(free_list_wf);
                reveal(flag_list_wf);
                reveal(content_index_wf);
                lemma_count_bool_eq(self.live@, old(self).live@, old(self).high as int);
                lemma_sum_live_refs_eq(
                    self.live@, self.refs@, old(self).live@, old(self).refs@, old(self).high as int,
                );
                assert forall|r: int| 1 <= r < self.high as int && !self.live@[r] implies
                    self.slot_gen@[r] >= self.last_gen || seq_has_u32(self.free_list@, r as u32) by {
                    assert(r < old(self).high as int);
                    assert(!old(self).live@[r] && self.slot_gen@[r] == old(self).slot_gen@[r]);
                };
                assert forall|r: int| 1 <= r < self.high as int && self.in_pending_free@[r] implies
                    exists|i: int| 0 <= i < self.pending_free@.len() && self.pending_free@[i] as int == r by {
                    assert(r < old(self).high as int);
                    let i = choose|i: int| 0 <= i < old(self).pending_free@.len() && old(self).pending_free@[i] as int == r;
                    assert(self.pending_free@[i] as int == r);
                };
                assert forall|r: int| 1 <= r < self.high as int && self.in_dyn_dirty@[r] implies
                    exists|i: int| 0 <= i < self.dyn_dirty@.len() && self.dyn_dirty@[i] as int == r by {
                    assert(r < old(self).high as int);
                    let i = choose|i: int| 0 <= i < old(self).dyn_dirty@.len() && old(self).dyn_dirty@[i] as int == r;
                    assert(self.dyn_dirty@[i] as int == r);
                };
                assert forall|r: int| 1 <= r < self.high as int && self.in_content@[r] implies
                    exists|i: int| 0 <= i < self.content_ids@.len() && self.content_ids@[i] as int == r && self.content_keys@[i] == self.content@[r] by {
                    assert(r < old(self).high as int);
                    let i = choose|i: int| 0 <= i < old(self).content_ids@.len() && old(self).content_ids@[i] as int == r && old(self).content_keys@[i] == old(self).content@[r];
                    assert(self.content_ids@[i] as int == r && self.content_keys@[i] == self.content@[r]);
                };
            }
            id as u32
        } else {
            0
        }
    }

    /// Abort a freshly allocated slot (not registered in `content_index`, `refs == 1`, not in `dyn_dirty`)
    /// when element placement fails before commit.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            arena_book_wf(old(self)),
            1 <= id < old(self).high,
            old(self).live@[id as int],
            old(self).refs@[id as int] == 1u32,
            !old(self).in_content@[id as int],
            !old(self).in_dyn_dirty@[id as int],
        ensures
            arena_book_wf(final(self)),
            !final(self).live@[id as int],
            final(self).live_count == old(self).live_count - 1,
            final(self).total_refs == old(self).total_refs - 1,
    ))]
    pub fn abort_slot(&mut self, id: usize) {
        #[cfg(verus_keep_ghost)]
        proof! {
            reveal(slots_wf);
            reveal(free_list_wf);
            lemma_count_bool_elem_pos(old(self).live@, self.high as int, id as int);
            lemma_sum_live_refs_elem_le(old(self).live@, old(self).refs@, self.high as int, id as int);
            assert forall|i: int| 0 <= i < old(self).free_list@.len() implies old(self).free_list@[i] as int != id as int by {
                assert(!old(self).live@[old(self).free_list@[i] as int]);
            };
        }
        self.live[id] = false;
        self.refs[id] = 0;
        self.live_count = self.live_count - 1;
        self.total_refs = self.total_refs - 1;
        if self.slot_gen[id] < self.last_gen {
            self.free_list.push(id as u32);
        }
        #[cfg(verus_keep_ghost)]
        proof! {
            reveal(slots_wf);
            reveal(free_list_wf);
            reveal(flag_list_wf);
            reveal(content_index_wf);
            let of = old(self).free_list@;
            lemma_count_bool_update(old(self).live@, self.high as int, id as int, false);
            lemma_sum_live_refs_update_live(old(self).live@, old(self).refs@, self.high as int, id as int, false, 0u32);
            assert(vec_distinct_u32(self.free_list@)) by {
                assert forall|i: int, j: int|
                    0 <= i < self.free_list@.len() && 0 <= j < self.free_list@.len() && i != j
                    implies self.free_list@[i] != self.free_list@[j] by {
                    if i == of.len() {
                        assert(of[j] as int != id as int);
                    } else if j == of.len() {
                        assert(of[i] as int != id as int);
                    } else {
                        assert(of[i] != of[j]);
                    }
                };
            };
            assert forall|r: int| 1 <= r < self.high as int && !self.live@[r] implies
                self.slot_gen@[r] >= self.last_gen || seq_has_u32(self.free_list@, r as u32) by {
                assert(self.slot_gen@[r] == old(self).slot_gen@[r]);
                if self.slot_gen@[r] < self.last_gen {
                    if r == id as int {
                        assert(self.free_list@[of.len() as int] == r as u32);
                    } else {
                        assert(seq_has_u32(of, r as u32));
                        let i = choose|i: int| 0 <= i < of.len() && of[i] == r as u32;
                        assert(self.free_list@[i] == r as u32);
                    }
                }
            };
            assert forall|i: int| 0 <= i < self.content_ids@.len() implies {
                let r = (#[trigger] self.content_ids@[i]) as int;
                1 <= r < self.high as int && self.live@[r] && self.in_content@[r] && self.content@[r] == self.content_keys@[i]
            } by {
                let r = self.content_ids@[i] as int;
                assert(old(self).in_content@[r]);
                assert(r != id as int);
            };
        }
    }

    /// Register live slot `id` (not yet in `content_index`) under `(c1, c2, n_verts, n_indices)`.
    /// If `c1` already maps to another live slot (64-bit hash collision), supersedes that mapping cleanly.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            arena_book_wf(old(self)),
            1 <= id < old(self).high,
            old(self).live@[id as int],
            !old(self).in_content@[id as int],
        ensures
            arena_book_wf(final(self)),
            final(self).in_content@[id as int],
            final(self).content@[id as int] == c1,
            final(self).content2@[id as int] == c2,
            final(self).n_verts@[id as int] == n_verts,
            final(self).n_indices@[id as int] == n_indices,
    ))]
    pub fn commit_content(&mut self, id: usize, c1: u64, c2: u64, n_verts: u32, n_indices: u32) {
        #[cfg(verus_keep_ghost)]
        proof! {
            reveal(slots_wf);
            reveal(content_index_wf);
        }
        self.content[id] = c1;
        self.content2[id] = c2;
        self.n_verts[id] = n_verts;
        self.n_indices[id] = n_indices;

        let (found, pos) = bsearch_u64(&self.content_keys, c1);
        if found {
            let prev = self.content_ids[pos] as usize;
            #[cfg(verus_keep_ghost)]
            proof! {
                assert(1 <= prev < self.high && old(self).in_content@[prev as int]);
                assert(prev != id);
            }
            self.in_content[prev] = false;
            self.content_ids[pos] = id as u32;
            self.in_content[id] = true;
            #[cfg(verus_keep_ghost)]
            proof! {
                reveal(slots_wf);
                reveal(content_index_wf);
                assert forall|i: int, j: int|
                    0 <= i < j < self.content_ids@.len() implies self.content_ids@[i] != self.content_ids@[j] by {
                    if i == pos as int {
                        assert(old(self).in_content@[old(self).content_ids@[j] as int]);
                        assert(old(self).content_ids@[j] as int != id as int);
                    } else if j == pos as int {
                        assert(old(self).in_content@[old(self).content_ids@[i] as int]);
                        assert(old(self).content_ids@[i] as int != id as int);
                    } else {
                        assert(old(self).content_ids@[i] != old(self).content_ids@[j]);
                    }
                };
                assert forall|i: int| 0 <= i < self.content_ids@.len() implies {
                    let r = (#[trigger] self.content_ids@[i]) as int;
                    1 <= r < self.high as int
                        && self.live@[r]
                        && self.in_content@[r]
                        && self.content@[r] == self.content_keys@[i]
                } by {
                    if i != pos as int {
                        let r = self.content_ids@[i] as int;
                        assert(old(self).content_ids@[i] != old(self).content_ids@[pos as int]);
                        assert(r != prev as int && r != id as int);
                    }
                };
                assert forall|r: int| 1 <= r < self.high as int && self.in_content@[r] implies
                    exists|i: int| 0 <= i < self.content_ids@.len()
                        && self.content_ids@[i] as int == r && self.content_keys@[i] == self.content@[r] by {
                    if r == id as int {
                        assert(self.content_ids@[pos as int] as int == id as int && self.content_keys@[pos as int] == c1);
                    } else {
                        assert(r != prev as int && old(self).in_content@[r]);
                        let i = choose|i: int| 0 <= i < old(self).content_ids@.len()
                            && old(self).content_ids@[i] as int == r && old(self).content_keys@[i] == old(self).content@[r];
                        assert(i != pos as int);
                        assert(self.content_ids@[i] as int == r && self.content_keys@[i] == self.content@[r]);
                    }
                };
            }
        } else {
            let len = self.content_keys.len();
            self.content_keys.push(c1);
            self.content_ids.push(id as u32);
            let mut k = len;
            while k > pos {
                #[cfg(verus_keep_ghost)]
                verus_builtin_macros::verus_proof_expr!({
                    verus_builtin::invariant([
                        pos <= k <= len,
                        len == old(self).content_keys@.len(),
                        self.content_keys@.len() == len + 1,
                        self.content_ids@.len() == len + 1,
                        forall|i: int| 0 <= i < k as int ==>
                            self.content_keys@[i] == old(self).content_keys@[i]
                            && self.content_ids@[i] == old(self).content_ids@[i],
                        forall|i: int| (k as int) + 1 <= i < (len as int) + 1 ==>
                            self.content_keys@[i] == old(self).content_keys@[i - 1]
                            && self.content_ids@[i] == old(self).content_ids@[i - 1],
                    ]);
                    verus_builtin::decreases(k - pos);
                });
                let prev_k = self.content_keys[k - 1];
                let prev_id = self.content_ids[k - 1];
                self.content_keys[k] = prev_k;
                self.content_ids[k] = prev_id;
                k -= 1;
            }
            self.content_keys[pos] = c1;
            self.content_ids[pos] = id as u32;
            self.in_content[id] = true;
            #[cfg(verus_keep_ghost)]
            proof! {
                reveal(slots_wf);
                reveal(content_index_wf);
                let ok = old(self).content_keys@;
                let oi = old(self).content_ids@;
                assert forall|i: int, j: int|
                    0 <= i < j < self.content_keys@.len() implies self.content_keys@[i] < self.content_keys@[j] by {
                    if j < pos as int {
                        assert(self.content_keys@[i] == ok[i] && self.content_keys@[j] == ok[j]);
                    } else if j == pos as int {
                        assert(self.content_keys@[i] == ok[i]);
                    } else if i == pos as int {
                        assert(self.content_keys@[j] == ok[j - 1]);
                    } else if i < pos as int {
                        assert(self.content_keys@[i] == ok[i] && self.content_keys@[j] == ok[j - 1]);
                    } else {
                        assert(self.content_keys@[i] == ok[i - 1] && self.content_keys@[j] == ok[j - 1]);
                    }
                };
                assert forall|i: int, j: int|
                    0 <= i < j < self.content_ids@.len() implies self.content_ids@[i] != self.content_ids@[j] by {
                    if i == pos as int {
                        assert(self.content_ids@[j] == oi[j - 1]);
                        assert(old(self).in_content@[oi[j - 1] as int]);
                    } else if j == pos as int {
                        assert(self.content_ids@[i] == oi[i]);
                        assert(old(self).in_content@[oi[i] as int]);
                    } else {
                        let ai = if i < pos as int { i } else { i - 1 };
                        let aj = if j < pos as int { j } else { j - 1 };
                        assert(ai < aj && self.content_ids@[i] == oi[ai] && self.content_ids@[j] == oi[aj]);
                    }
                };
                assert forall|i: int| 0 <= i < self.content_ids@.len() implies {
                    let r = (#[trigger] self.content_ids@[i]) as int;
                    1 <= r < self.high as int
                        && self.live@[r]
                        && self.in_content@[r]
                        && self.content@[r] == self.content_keys@[i]
                } by {
                    if i != pos as int {
                        let ai = if i < pos as int { i } else { i - 1 };
                        assert(self.content_ids@[i] == oi[ai] && self.content_keys@[i] == ok[ai]);
                        let r = oi[ai] as int;
                        assert(r != id as int);
                    }
                };
                assert forall|r: int| 1 <= r < self.high as int && self.in_content@[r] implies
                    exists|i: int| 0 <= i < self.content_ids@.len()
                        && self.content_ids@[i] as int == r && self.content_keys@[i] == self.content@[r] by {
                    if r == id as int {
                        assert(self.content_ids@[pos as int] as int == id as int && self.content_keys@[pos as int] == c1);
                    } else {
                        assert(old(self).in_content@[r]);
                        let ai = choose|i: int| 0 <= i < oi.len() && oi[i] as int == r && ok[i] == old(self).content@[r];
                        let ni = if ai < pos as int { ai } else { ai + 1 };
                        assert(0 <= ni < self.content_ids@.len() && self.content_ids@[ni] as int == r && self.content_keys@[ni] == self.content@[r]);
                    }
                };
            }
        }
    }

    /// Remove `id`'s entry from `content_index` if `in_content[id]`.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            arena_book_wf(old(self)),
            1 <= id < old(self).high,
        ensures
            arena_book_wf(final(self)),
            !final(self).in_content@[id as int],
            final(self).live@ == old(self).live@,
            final(self).refs@ == old(self).refs@,
            final(self).high == old(self).high,
            final(self).live_count == old(self).live_count,
            final(self).total_refs == old(self).total_refs,
            final(self).pending_free@ == old(self).pending_free@,
            final(self).in_pending_free@ == old(self).in_pending_free@,
            final(self).dyn_dirty@ == old(self).dyn_dirty@,
            final(self).in_dyn_dirty@ == old(self).in_dyn_dirty@,
            final(self).free_list@ == old(self).free_list@,
            final(self).slot_gen@ == old(self).slot_gen@,
            final(self).last_gen == old(self).last_gen,
    ))]
    fn unmap_content(&mut self, id: usize) {
        #[cfg(verus_keep_ghost)]
        proof! {
            reveal(slots_wf);
            reveal(content_index_wf);
        }
        if !self.in_content[id] {
            return;
        }
        let key = self.content[id];
        let (found, pos) = bsearch_u64(&self.content_keys, key);
        #[cfg(verus_keep_ghost)]
        proof! {
            let k = choose|k: int| 0 <= k < self.content_ids@.len()
                && self.content_ids@[k] as int == id as int
                && self.content_keys@[k] == key;
            assert(found);
            assert(self.content_keys@[pos as int] == self.content_keys@[k]);
            if (pos as int) != k {
                if (pos as int) < k {
                    assert(self.content_keys@[pos as int] < self.content_keys@[k]);
                } else {
                    assert(self.content_keys@[k] < self.content_keys@[pos as int]);
                }
                assert(false);
            }
            assert(self.content_ids@[pos as int] as int == id as int);
        }
        if !found {
            return;
        }
        let len = self.content_keys.len();
        let mut k = pos;
        while k + 1 < len {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    pos <= k < len,
                    len == old(self).content_keys@.len(),
                    self.content_keys@.len() == len,
                    self.content_ids@.len() == len,
                    forall|i: int| 0 <= i < pos as int ==>
                        self.content_keys@[i] == old(self).content_keys@[i]
                        && self.content_ids@[i] == old(self).content_ids@[i],
                    forall|i: int| pos as int <= i < k as int ==>
                        self.content_keys@[i] == old(self).content_keys@[i + 1]
                        && self.content_ids@[i] == old(self).content_ids@[i + 1],
                    forall|i: int| k as int + 1 <= i < len as int ==>
                        self.content_keys@[i] == old(self).content_keys@[i]
                        && self.content_ids@[i] == old(self).content_ids@[i],
                ]);
                verus_builtin::decreases(len - 1 - k);
            });
            let nk = self.content_keys[k + 1];
            let ni = self.content_ids[k + 1];
            self.content_keys[k] = nk;
            self.content_ids[k] = ni;
            k += 1;
        }
        let _ = self.content_keys.pop();
        let _ = self.content_ids.pop();
        self.in_content[id] = false;
        #[cfg(verus_keep_ghost)]
        proof! {
            reveal(slots_wf);
            reveal(content_index_wf);
            let ok = old(self).content_keys@;
            let oi = old(self).content_ids@;
            assert forall|i: int, j: int|
                0 <= i < j < self.content_keys@.len() implies self.content_keys@[i] < self.content_keys@[j] by {
                let ai = if i < pos as int { i } else { i + 1 };
                let aj = if j < pos as int { j } else { j + 1 };
                assert(ai < aj && self.content_keys@[i] == ok[ai] && self.content_keys@[j] == ok[aj]);
            };
            assert forall|i: int, j: int|
                0 <= i < j < self.content_ids@.len() implies self.content_ids@[i] != self.content_ids@[j] by {
                let ai = if i < pos as int { i } else { i + 1 };
                let aj = if j < pos as int { j } else { j + 1 };
                assert(ai < aj && self.content_ids@[i] == oi[ai] && self.content_ids@[j] == oi[aj]);
            };
            assert forall|i: int| 0 <= i < self.content_ids@.len() implies {
                let r = (#[trigger] self.content_ids@[i]) as int;
                1 <= r < self.high as int
                    && self.live@[r]
                    && self.in_content@[r]
                    && self.content@[r] == self.content_keys@[i]
            } by {
                let ai = if i < pos as int { i } else { i + 1 };
                assert(ai != pos as int && self.content_ids@[i] == oi[ai] && self.content_keys@[i] == ok[ai]);
                assert(oi[ai] != oi[pos as int]);
            };
            assert forall|r: int| 1 <= r < self.high as int && self.in_content@[r] implies
                exists|i: int| 0 <= i < self.content_ids@.len()
                    && self.content_ids@[i] as int == r && self.content_keys@[i] == self.content@[r] by {
                assert(r != id as int && old(self).in_content@[r]);
                let ai = choose|i: int| 0 <= i < oi.len() && oi[i] as int == r && ok[i] == old(self).content@[r];
                assert(ai != pos as int);
                let ni = if ai < pos as int { ai } else { ai - 1 };
                assert(0 <= ni < self.content_ids@.len() && self.content_ids@[ni] as int == r && self.content_keys@[ni] == self.content@[r]);
            };
        }
    }

    /// Push `id` onto `pending_free` if not already queued.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            arena_book_wf(old(self)),
            1 <= id < old(self).high,
        ensures
            arena_book_wf(final(self)),
            final(self).in_pending_free@[id as int],
            final(self).live@ == old(self).live@,
            final(self).refs@ == old(self).refs@,
            final(self).high == old(self).high,
            final(self).live_count == old(self).live_count,
            final(self).total_refs == old(self).total_refs,
    ))]
    fn enqueue_pending_free(&mut self, id: usize) {
        #[cfg(verus_keep_ghost)]
        proof! {
            reveal(slots_wf);
            reveal(flag_list_wf);
        }
        if self.in_pending_free[id] {
            return;
        }
        self.in_pending_free[id] = true;
        self.pending_free.push(id as u32);
        #[cfg(verus_keep_ghost)]
        proof! {
            reveal(slots_wf);
            reveal(flag_list_wf);
            let op = old(self).pending_free@;
            assert forall|i: int| 0 <= i < op.len() implies op[i] as int != id as int by {
                assert(old(self).in_pending_free@[op[i] as int]);
            };
            assert(vec_distinct_u32(self.pending_free@)) by {
                assert forall|i: int, j: int|
                    0 <= i < self.pending_free@.len() && 0 <= j < self.pending_free@.len() && i != j
                    implies self.pending_free@[i] != self.pending_free@[j] by {
                    if i == op.len() {
                        assert(op[j] as int != id as int);
                    } else if j == op.len() {
                        assert(op[i] as int != id as int);
                    } else {
                        assert(op[i] != op[j]);
                    }
                };
            };
            assert forall|r: int| 1 <= r < self.high as int && self.in_pending_free@[r] implies
                exists|i: int| 0 <= i < self.pending_free@.len() && self.pending_free@[i] as int == r by {
                if r == id as int {
                    assert(self.pending_free@[op.len() as int] as int == id as int);
                } else {
                    let i = choose|i: int| 0 <= i < op.len() && op[i] as int == r;
                    assert(self.pending_free@[i] as int == r);
                }
            };
        }
    }

    /// Release one reference on `id`. If refs drops to 0 (or was already 0), queues `id` in `pending_free`.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(outcome =>
        requires
            arena_book_wf(old(self)),
        ensures
            arena_book_wf(final(self)),
            outcome == RELEASE_NOT_LIVE || outcome == RELEASE_LIVE
                || outcome == RELEASE_ZERO || outcome == RELEASE_OVER,
            (outcome == RELEASE_LIVE || outcome == RELEASE_ZERO) ==>
                final(self).total_refs == old(self).total_refs - 1,
            (outcome == RELEASE_ZERO || outcome == RELEASE_OVER) ==>
                (1 <= id < final(self).high && final(self).in_pending_free@[id as int]),
    ))]
    pub fn release(&mut self, id: usize) -> u8 {
        #[cfg(verus_keep_ghost)]
        proof! { reveal(slots_wf); }
        if id < 1 || id >= self.high || !self.live[id] {
            return RELEASE_NOT_LIVE;
        }
        let cur = self.refs[id];
        if cur == 0 {
            self.over_released = self.over_released.saturating_add(1);
            self.enqueue_pending_free(id);
            return RELEASE_OVER;
        }
        let next_r = cur - 1;
        #[cfg(verus_keep_ghost)]
        proof! {
            lemma_sum_live_refs_elem_le(old(self).live@, old(self).refs@, self.high as int, id as int);
        }
        self.refs[id] = next_r;
        self.total_refs = self.total_refs - 1;
        #[cfg(verus_keep_ghost)]
        proof! {
            reveal(slots_wf);
            lemma_sum_live_refs_update_refs(old(self).live@, old(self).refs@, self.high as int, id as int, next_r);
        }
        if next_r == 0 {
            self.enqueue_pending_free(id);
            RELEASE_ZERO
        } else {
            RELEASE_LIVE
        }
    }

    /// Remove `id` from `dyn_dirty` if queued.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            arena_book_wf(old(self)),
            1 <= id < old(self).high,
        ensures
            arena_book_wf(final(self)),
            !final(self).in_dyn_dirty@[id as int],
            final(self).live@ == old(self).live@,
            final(self).refs@ == old(self).refs@,
            final(self).in_content@ == old(self).in_content@,
            final(self).high == old(self).high,
            final(self).live_count == old(self).live_count,
            final(self).total_refs == old(self).total_refs,
            final(self).pending_free@ == old(self).pending_free@,
            final(self).in_pending_free@ == old(self).in_pending_free@,
            final(self).free_list@ == old(self).free_list@,
            final(self).slot_gen@ == old(self).slot_gen@,
            final(self).last_gen == old(self).last_gen,
    ))]
    fn dequeue_dyn_dirty(&mut self, id: usize) {
        #[cfg(verus_keep_ghost)]
        proof! {
            reveal(slots_wf);
            reveal(flag_list_wf);
        }
        if !self.in_dyn_dirty[id] {
            return;
        }
        let _ = vec_swap_remove_u32(&mut self.dyn_dirty, id as u32);
        self.in_dyn_dirty[id] = false;
        #[cfg(verus_keep_ghost)]
        proof! {
            reveal(slots_wf);
            reveal(flag_list_wf);
            let od = old(self).dyn_dirty@;
            assert forall|i: int| 0 <= i < self.dyn_dirty@.len() implies {
                let r = (#[trigger] self.dyn_dirty@[i]) as int;
                1 <= r < self.high as int && self.in_dyn_dirty@[r]
            } by {
                let x = self.dyn_dirty@[i];
                assert(seq_has_u32(self.dyn_dirty@, x));
                assert(seq_has_u32(od, x));
                let k = choose|k: int| 0 <= k < od.len() && od[k] == x;
                assert(od[k] as int == x as int);
                assert(x as int != id as int);
            };
            assert forall|r: int| 1 <= r < self.high as int && self.in_dyn_dirty@[r] implies
                exists|i: int| 0 <= i < self.dyn_dirty@.len() && self.dyn_dirty@[i] as int == r by {
                assert(r != id as int && old(self).in_dyn_dirty@[r]);
                let k = choose|k: int| 0 <= k < od.len() && od[k] as int == r;
                assert(od[k] == r as u32);
                assert(seq_has_u32(od, r as u32));
                assert(seq_has_u32(self.dyn_dirty@, r as u32));
            };
        }
    }

    /// Pop and free one zero-ref range from `pending_free`. Returns freed `id >= 1`, or `0` if none freed.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(freed_id =>
        requires
            arena_book_wf(old(self)),
            old(self).pending_free@.len() > 0,
        ensures
            arena_book_wf(final(self)),
            final(self).high == old(self).high,
            final(self).pending_free@.len() == old(self).pending_free@.len() - 1,
            freed_id == 0u32 || (
                1 <= (freed_id as usize) < final(self).high
                && !final(self).live@[freed_id as int]
                && !final(self).in_content@[freed_id as int]
                && !final(self).in_dyn_dirty@[freed_id as int]
            ),
    ))]
    fn pop_one_pending_free(&mut self) -> u32 {
        let id_u32 = match self.pending_free.pop() {
            Some(v) => v,
            None => return 0,
        };
        let id = id_u32 as usize;
        #[cfg(verus_keep_ghost)]
        proof! {
            reveal(slots_wf);
            reveal(flag_list_wf);
            let op = old(self).pending_free@;
            assert(op[op.len() - 1] == id_u32);
            assert(1 <= id < self.high && old(self).in_pending_free@[id as int]);
        }
        self.in_pending_free[id] = false;
        #[cfg(verus_keep_ghost)]
        proof! {
            reveal(slots_wf);
            reveal(flag_list_wf);
            let op = old(self).pending_free@;
            assert(self.pending_free@ =~= op.subrange(0, op.len() - 1));
            assert forall|i: int| 0 <= i < self.pending_free@.len() implies {
                let r = (#[trigger] self.pending_free@[i]) as int;
                1 <= r < self.high as int && self.in_pending_free@[r]
            } by {
                assert(self.pending_free@[i] == op[i]);
                assert(op[i] != op[op.len() - 1]);
            };
            assert forall|r: int| 1 <= r < self.high as int && self.in_pending_free@[r] implies
                exists|i: int| 0 <= i < self.pending_free@.len() && self.pending_free@[i] as int == r by {
                assert(r != id as int);
                let i = choose|i: int| 0 <= i < op.len() && op[i] as int == r;
                assert(i < op.len() - 1 && self.pending_free@[i] == op[i]);
            };
        }
        if !self.live[id] || self.refs[id] > 0 {
            return 0;
        }
        self.unmap_content(id);
        self.dequeue_dyn_dirty(id);
        #[cfg(verus_keep_ghost)]
        proof! {
            reveal(slots_wf);
            reveal(free_list_wf);
            lemma_count_bool_elem_pos(self.live@, self.high as int, id as int);
            assert forall|i: int| 0 <= i < self.free_list@.len() implies self.free_list@[i] as int != id as int by {
                assert(!self.live@[self.free_list@[i] as int]);
            };
        }
        let ghost_before_live = ();
        let _ = ghost_before_live;
        self.free_zero_ref_live(id);
        id_u32
    }

    /// Helper: finalize freeing a live slot `id` with `refs == 0`, `!in_content`, `!in_dyn_dirty`.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            arena_book_wf(old(self)),
            1 <= id < old(self).high,
            old(self).live@[id as int],
            old(self).refs@[id as int] == 0u32,
            !old(self).in_content@[id as int],
            !old(self).in_dyn_dirty@[id as int],
        ensures
            arena_book_wf(final(self)),
            !final(self).live@[id as int],
            !final(self).in_content@[id as int],
            !final(self).in_dyn_dirty@[id as int],
            final(self).pending_free@ == old(self).pending_free@,
            final(self).in_pending_free@ == old(self).in_pending_free@,
            final(self).high == old(self).high,
    ))]
    fn free_zero_ref_live(&mut self, id: usize) {
        #[cfg(verus_keep_ghost)]
        proof! {
            reveal(slots_wf);
            reveal(free_list_wf);
            lemma_count_bool_elem_pos(old(self).live@, self.high as int, id as int);
            assert forall|i: int| 0 <= i < old(self).free_list@.len() implies old(self).free_list@[i] as int != id as int by {
                assert(!old(self).live@[old(self).free_list@[i] as int]);
            };
        }
        self.live[id] = false;
        self.live_count = self.live_count - 1;
        if self.slot_gen[id] < self.last_gen {
            self.free_list.push(id as u32);
        }
        #[cfg(verus_keep_ghost)]
        proof! {
            reveal(slots_wf);
            reveal(free_list_wf);
            reveal(flag_list_wf);
            reveal(content_index_wf);
            let of = old(self).free_list@;
            lemma_count_bool_update(old(self).live@, self.high as int, id as int, false);
            lemma_sum_live_refs_update_live(old(self).live@, old(self).refs@, self.high as int, id as int, false, 0u32);
            assert(self.refs@ =~= old(self).refs@.update(id as int, 0u32));
            assert(vec_distinct_u32(self.free_list@)) by {
                assert forall|i: int, j: int|
                    0 <= i < self.free_list@.len() && 0 <= j < self.free_list@.len() && i != j
                    implies self.free_list@[i] != self.free_list@[j] by {
                    if i == of.len() {
                        assert(of[j] as int != id as int);
                    } else if j == of.len() {
                        assert(of[i] as int != id as int);
                    } else {
                        assert(of[i] != of[j]);
                    }
                };
            };
            assert forall|r: int| 1 <= r < self.high as int && !self.live@[r] implies
                self.slot_gen@[r] >= self.last_gen || seq_has_u32(self.free_list@, r as u32) by {
                assert(self.slot_gen@[r] == old(self).slot_gen@[r]);
                if self.slot_gen@[r] < self.last_gen {
                    if r == id as int {
                        assert(self.free_list@[of.len() as int] == r as u32);
                    } else {
                        assert(seq_has_u32(of, r as u32));
                        let i = choose|i: int| 0 <= i < of.len() && of[i] == r as u32;
                        assert(self.free_list@[i] == r as u32);
                    }
                }
            };
            assert forall|i: int| 0 <= i < self.content_ids@.len() implies {
                let r = (#[trigger] self.content_ids@[i]) as int;
                1 <= r < self.high as int && self.live@[r] && self.in_content@[r] && self.content@[r] == self.content_keys@[i]
            } by {
                let r = self.content_ids@[i] as int;
                assert(old(self).in_content@[r]);
                assert(r != id as int);
            };
        }
    }

    /// Drain pending zero-ref ranges into `out` (up to `out.len()`), unmapping their content keys,
    /// removing them from `dyn_dirty`, and returning their slots to `free_list`.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(written =>
        requires
            arena_book_wf(old(self)),
        ensures
            arena_book_wf(final(self)),
            written <= old(out)@.len(),
            forall|k: int| 0 <= k < written as int ==>
                1 <= ((#[trigger] final(out)@[k]) as usize) < final(self).high,
    ))]
    pub fn drain_frees(&mut self, out: &mut [u32]) -> usize {
        let cap = out.len();
        let mut written: usize = 0;
        while written < cap && !self.pending_free.is_empty() {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    written <= cap,
                    cap == out@.len(),
                    cap == old(out)@.len(),
                    arena_book_wf(self),
                    forall|k: int| 0 <= k < written as int ==>
                        1 <= ((#[trigger] out@[k]) as usize) < self.high,
                ]);
                verus_builtin::decreases(self.pending_free@.len());
            });
            let id = self.pop_one_pending_free();
            if id != 0 {
                out[written] = id;
                written += 1;
            }
        }
        written
    }

    /// Enqueue live range `id` into the bounded deduplicated `dyn_dirty` list.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
        requires
            arena_book_wf(old(self)),
        ensures
            arena_book_wf(final(self)),
            ok ==> (1 <= id < final(self).high && final(self).in_dyn_dirty@[id as int]),
    ))]
    pub fn enqueue_dyn_dirty(&mut self, id: usize) -> bool {
        #[cfg(verus_keep_ghost)]
        proof! {
            reveal(slots_wf);
            reveal(flag_list_wf);
        }
        if id < 1 || id >= self.high || !self.live[id] {
            return false;
        }
        if self.in_dyn_dirty[id] {
            return true;
        }
        if self.dyn_dirty.len() >= DYN_DIRTY_CAP {
            self.dyn_overflow = self.dyn_overflow.saturating_add(1);
            return false;
        }
        self.in_dyn_dirty[id] = true;
        self.dyn_dirty.push(id as u32);
        #[cfg(verus_keep_ghost)]
        proof! {
            reveal(slots_wf);
            reveal(flag_list_wf);
            let od = old(self).dyn_dirty@;
            assert forall|i: int| 0 <= i < od.len() implies od[i] as int != id as int by {
                assert(old(self).in_dyn_dirty@[od[i] as int]);
            };
            assert(vec_distinct_u32(self.dyn_dirty@)) by {
                assert forall|i: int, j: int|
                    0 <= i < self.dyn_dirty@.len() && 0 <= j < self.dyn_dirty@.len() && i != j
                    implies self.dyn_dirty@[i] != self.dyn_dirty@[j] by {
                    if i == od.len() {
                        assert(od[j] as int != id as int);
                    } else if j == od.len() {
                        assert(od[i] as int != id as int);
                    } else {
                        assert(od[i] != od[j]);
                    }
                };
            };
            assert forall|r: int| 1 <= r < self.high as int && self.in_dyn_dirty@[r] implies
                exists|i: int| 0 <= i < self.dyn_dirty@.len() && self.dyn_dirty@[i] as int == r by {
                if r == id as int {
                    assert(self.dyn_dirty@[od.len() as int] as int == id as int);
                } else {
                    let i = choose|i: int| 0 <= i < od.len() && od[i] as int == r;
                    assert(self.dyn_dirty@[i] as int == r);
                }
            };
        }
        true
    }

    /// Drain all queued `dyn_dirty` range ids into `out` (up to `out.len()`) and clear the queue.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(written =>
        requires
            arena_book_wf(old(self)),
        ensures
            arena_book_wf(final(self)),
            final(self).dyn_dirty@.len() == 0,
            written <= old(out)@.len(),
            forall|k: int| 0 <= k < written as int ==>
                1 <= ((#[trigger] final(out)@[k]) as usize) < final(self).high,
    ))]
    pub fn drain_dyn_dirty(&mut self, out: &mut [u32]) -> usize {
        #[cfg(verus_keep_ghost)]
        proof! {
            reveal(slots_wf);
            reveal(flag_list_wf);
        }
        let len = self.dyn_dirty.len();
        let cap = out.len();
        let mut written: usize = 0;
        let mut i: usize = 0;
        while i < len {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    i <= len,
                    len == old(self).dyn_dirty@.len(),
                    self.dyn_dirty@ == old(self).dyn_dirty@,
                    written <= i,
                    written <= cap,
                    cap == out@.len(),
                    cap == old(out)@.len(),
                    self.high == old(self).high,
                    self.live@ == old(self).live@,
                    self.refs@ == old(self).refs@,
                    self.slot_gen@ == old(self).slot_gen@,
                    self.content@ == old(self).content@,
                    self.content2@ == old(self).content2@,
                    self.n_verts@ == old(self).n_verts@,
                    self.n_indices@ == old(self).n_indices@,
                    self.in_content@ == old(self).in_content@,
                    self.in_pending_free@ == old(self).in_pending_free@,
                    self.free_list@ == old(self).free_list@,
                    self.pending_free@ == old(self).pending_free@,
                    self.content_keys@ == old(self).content_keys@,
                    self.content_ids@ == old(self).content_ids@,
                    self.live_count == old(self).live_count,
                    self.total_refs == old(self).total_refs,
                    self.in_dyn_dirty@.len() == self.high,
                    1 <= self.high <= MAX_RANGES,
                    arena_book_wf(old(self)),
                    flight_wf(&self.flight),
                    forall|j: int| 0 <= j < i as int ==> !self.in_dyn_dirty@[old(self).dyn_dirty@[j] as int],
                    forall|s: int| 0 <= s < self.high as int ==> {
                        (forall|j: int| 0 <= j < i as int ==> old(self).dyn_dirty@[j] as int != s)
                            ==> self.in_dyn_dirty@[s] == old(self).in_dyn_dirty@[s]
                    },
                    forall|k: int| 0 <= k < written as int ==> 1 <= ((#[trigger] out@[k]) as usize) < self.high,
                ]);
                verus_builtin::decreases(len - i);
            });
            let id_u32 = self.dyn_dirty[i];
            let id = id_u32 as usize;
            #[cfg(verus_keep_ghost)]
            proof! {
                reveal(flag_list_wf);
                assert(1 <= id < self.high);
            }
            self.in_dyn_dirty[id] = false;
            if written < cap {
                out[written] = id_u32;
                written += 1;
            }
            i += 1;
        }
        self.dyn_dirty.clear();
        #[cfg(verus_keep_ghost)]
        proof! {
            reveal(slots_wf);
            reveal(flag_list_wf);
            let od = old(self).dyn_dirty@;
            assert forall|s: int| 0 <= s < self.high as int implies !self.in_dyn_dirty@[s] by {
                if old(self).in_dyn_dirty@[s] {
                    assert(1 <= s < self.high as int);
                    let j = choose|j: int| 0 <= j < od.len() && od[j] as int == s;
                    assert(!self.in_dyn_dirty@[s]);
                } else if self.in_dyn_dirty@[s] {
                    assert(false);
                }
            };
        }
        written
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arena_book_alloc_dedup_collision_and_free() {
        let mut b = ArenaBook::new();
        let id1 = b.alloc_slot();
        assert_eq!(id1, 1);
        b.commit_content(1, 0xAAAA, 0x1111, 100, 300);
        assert_eq!(b.lookup_content(0xAAAA, 0x1111, 100, 300), 1);
        assert_eq!(b.live_count(), 1);
        assert_eq!(b.total_refs(), 1);

        // Collision on primary key c1 with different c2 bumps collisions and allows second range.
        assert_eq!(b.lookup_content(0xAAAA, 0x2222, 100, 300), 0);
        assert_eq!(b.collisions(), 1);
        let id2 = b.alloc_slot();
        assert_eq!(id2, 2);
        b.commit_content(2, 0xAAAA, 0x2222, 100, 300);
        assert_eq!(b.lookup_content(0xAAAA, 0x2222, 100, 300), 2);

        // Freeing id1 does NOT unmap id2's content entry.
        assert_eq!(b.release(1), RELEASE_ZERO);
        let mut freed = [0u32; 4];
        assert_eq!(b.drain_frees(&mut freed), 1);
        assert_eq!(freed[0], 1);
        assert_eq!(b.lookup_content(0xAAAA, 0x2222, 100, 300), 2);
        assert_eq!(b.live_count(), 1);

        // Recycling slot 1 bumps generation to 1.
        let id3 = b.alloc_slot();
        assert_eq!(id3, 1);
        assert_eq!(b.gen_of(1), 1);
    }

    #[test]
    fn flight_queue_respects_timeline_stamps() {
        let mut f = FlightQueue::new();
        f.set_by_hand(7, 6);
        let p = f.park(7, 0, 10, 20, 0, 0);
        assert_eq!(p.immediate, 0);
        assert_eq!(f.parked_len(), 1);

        let mut out = [ParkedPlacement {
            stamp: 0, va: 0, ia0: 0, ia1: 0, ia2: 0, fmt: 0, _pad: [0; 7],
        }; 4];
        // Stamp 6 < 7: nothing reclaimed yet.
        assert_eq!(f.reclaim_up_to(6, &mut out), 0);
        assert_eq!(f.parked_len(), 1);

        // Stamp 7 passes: reclaimed!
        assert_eq!(f.reclaim_up_to(7, &mut out), 1);
        assert_eq!(out[0].va, 10);
        assert_eq!(f.parked_len(), 0);
    }
}
