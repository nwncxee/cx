//! Verus-verified emitter slot table, part reverse-index, coalesced free-list
//! arena allocator, and draw-order sort (`managed/Alloy/Scene/EmitterSim.cs`).
//!
//! Proves:
//! - Part uniqueness across all live slots (no part can ever occupy two slots simultaneously).
//! - Self-healing reverse-index lookup and clean unmapping on reset/forget.
//! - Strictly disjoint `[base, base + cap)` particle arena intervals across all emitters and free spans,
//!   exact pool-entry conservation (`sum(cap) + sum(free) == slot_top <= arena_cap <= max_slots`),
//!   and `live <= cap`.
//! - Not proved: the draw-order sort is `external_body` (core's in-place sort); tests check it against insertion sort.

extern crate alloc;

use alloc::vec;
use alloc::vec::Vec;

use crate::alloy::core::content_pool::{return_free_span, FreeSpan};

#[cfg(verus_keep_ghost)]
use crate::alloy::core::content_pool::{
    disjoint, free_list_wf, interval_in_union, lemma_disjoint_from_union, lemma_free_list_elem,
    lemma_free_list_empty, lemma_free_list_order, lemma_free_list_remove,
    lemma_free_list_update_tail, lemma_free_list_weaken_top, lemma_sum_free_remove,
    lemma_sum_free_update, sum_free,
};

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const INITIAL_EMITTERS: usize = 256;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FIND_FULL: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FIND_HIT: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FIND_NEW: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FIND_RECLAIMED: u8 = 3;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RESERVE_FAIL: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RESERVE_OK: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RESERVE_GREW: u8 = 2;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STALE_FRAMES: i32 = 120;

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FindOutcome {
    pub action: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
    pub slot: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GrowOutcome {
    pub status: u8,
    pub capped: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub arena_cap: u32,
    pub old_base: u32,
    pub old_cap: u32,
    pub old_live: u32,
    pub new_base: u32,
    pub new_cap: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DrawKey {
    pub slot: u32,
    pub dist_ord: u32,
    pub gob: u64,
    pub order: i16,
    pub _pad0: i16,
    pub _pad1: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SlotMeta {
    pub part: i32,
    pub slot_gen: u32,
    pub seen: i32,
    pub base: u32,
    pub cap: u32,
    pub live: u32,
}

#[derive(Debug)]
pub struct EmitterPool {
    pub slots: Vec<SlotMeta>,
    pub tab_n: usize,
    pub max_emitters: usize,
    pub slot_of_part: Vec<u32>,
    pub free: Vec<FreeSpan>,
    pub min_slots: u32,
    pub max_slots: u32,
    pub arena_cap: u32,
    pub slot_top: u32,
    pub frame: i32,
    pub reclaimed: u32,
    pub capped: u32,
}

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExFindOutcome(FindOutcome);

    #[verifier::external_type_specification]
    pub struct ExGrowOutcome(GrowOutcome);

    #[verifier::external_type_specification]
    pub struct ExDrawKey(DrawKey);

    #[verifier::external_type_specification]
    pub struct ExSlotMeta(SlotMeta);

    #[verifier::external_type_specification]
    pub struct ExEmitterPool(EmitterPool);

    pub open spec fn sum_slot_caps(slots: Seq<SlotMeta>, n: int) -> int
        decreases (if n > 0 { n } else { 0 }),
    {
        if n <= 0 { 0 } else { sum_slot_caps(slots, n - 1) + (slots[n - 1].cap as int) }
    }

    pub proof fn lemma_sum_slot_caps_agree(a: Seq<SlotMeta>, b: Seq<SlotMeta>, n: int)
        requires
            0 <= n <= a.len(),
            n <= b.len(),
            forall|k: int| 0 <= k < n ==> a[k].cap == b[k].cap,
        ensures
            sum_slot_caps(a, n) == sum_slot_caps(b, n),
        decreases n,
    {
        if n > 0 {
            lemma_sum_slot_caps_agree(a, b, n - 1);
        }
    }

    pub proof fn lemma_sum_slot_caps_push(slots: Seq<SlotMeta>, n: int, s: SlotMeta)
        requires
            0 <= n <= slots.len(),
        ensures
            sum_slot_caps(slots.push(s), n) == sum_slot_caps(slots, n),
    {
        lemma_sum_slot_caps_agree(slots, slots.push(s), n);
    }

    pub proof fn lemma_sum_slot_caps_update(slots: Seq<SlotMeta>, n: int, s: int, new_slot: SlotMeta)
        requires
            0 <= s < n <= slots.len(),
        ensures
            sum_slot_caps(slots.update(s, new_slot), n) + (slots[s].cap as int)
                == sum_slot_caps(slots, n) + (new_slot.cap as int),
        decreases n,
    {
        if n - 1 == s {
            lemma_sum_slot_caps_agree(slots.update(s, new_slot), slots, s);
        } else {
            lemma_sum_slot_caps_update(slots, n - 1, s, new_slot);
        }
    }

    pub open spec fn slots_disjoint(slots: Seq<SlotMeta>, tab_n: usize) -> bool {
        forall|a: int, b: int|
            0 <= a < tab_n as int && 0 <= b < tab_n as int && a != b
                && slots[a].cap > 0 && slots[b].cap > 0
                ==> disjoint(
                    slots[a].base as int, slots[a].cap as int,
                    slots[b].base as int, slots[b].cap as int,
                )
    }

    pub open spec fn slots_free_disjoint(slots: Seq<SlotMeta>, tab_n: usize, free: Seq<FreeSpan>) -> bool {
        forall|a: int, i: int|
            0 <= a < tab_n as int && 0 <= i < free.len() && slots[a].cap > 0
                ==> disjoint(
                    slots[a].base as int, slots[a].cap as int,
                    free[i].at as int, free[i].len as int,
                )
    }

    pub open spec fn parts_unique(slots: Seq<SlotMeta>, tab_n: usize) -> bool {
        forall|a: int, b: int|
            0 <= a < tab_n as int && 0 <= b < tab_n as int && a != b
                && slots[a].part >= 0
                ==> slots[a].part != slots[b].part
    }

    pub open spec fn emitter_pool_wf(p: &EmitterPool) -> bool {
        p.max_emitters > 0
            && p.max_emitters <= (i32::MAX as usize)
            && p.slots.len() <= p.max_emitters
            && p.tab_n <= p.slots.len()
            && p.min_slots >= 1
            && p.min_slots <= p.max_slots
            && p.max_slots <= 0x4000_0000u32
            && p.arena_cap <= p.max_slots
            && p.slot_top <= p.arena_cap
            && parts_unique(p.slots@, p.tab_n)
            && slots_disjoint(p.slots@, p.tab_n)
            && free_list_wf(p.free@, p.slot_top as int)
            && slots_free_disjoint(p.slots@, p.tab_n, p.free@)
            && sum_slot_caps(p.slots@, p.tab_n as int) + sum_free(p.free@) == p.slot_top as int
            && (forall|i: int| 0 <= i < p.tab_n as int ==>
                p.slots[i].live <= p.slots[i].cap
                    && (p.slots[i].cap == 0 ==> p.slots[i].base == 0)
                    && (p.slots[i].base as int) + (p.slots[i].cap as int) <= (p.slot_top as int))
    }
}

/// Round a wanted particle count up to a power of two, clamped to `[1, max_slots]`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        max_slots >= 1,
        max_slots <= 0x4000_0000u32,
    ensures
        r >= 1,
        r <= max_slots,
))]
pub fn round_block_size(want: i32, max_slots: u32) -> u32 {
    if want <= 1 {
        return 1;
    }
    let clamped: u32 = if (want as u32) > max_slots { max_slots } else { want as u32 };
    let mut p: u32 = 1;
    while p < clamped {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                1 <= p <= max_slots,
                clamped <= max_slots,
                max_slots <= 0x4000_0000u32,
            ]);
            verus_builtin::decreases(if p < clamped { (clamped - p) as int } else { 0int });
        });
        if p > max_slots / 2 {
            return max_slots;
        }
        p = p * 2;
    }
    p
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        max_emitters > 0,
        max_emitters <= (i32::MAX as usize),
        min_slots >= 1,
        min_slots <= max_slots,
        max_slots <= 0x4000_0000u32,
    ensures
        emitter_pool_wf(&r),
        r.tab_n == 0,
        r.arena_cap == 0,
        r.slot_top == 0,
        r.free@.len() == 0,
        r.max_emitters == max_emitters,
        r.max_slots == max_slots,
        r.min_slots == min_slots,
))]
pub fn new_emitter_pool(
    max_emitters: usize,
    max_parts: usize,
    min_slots: u32,
    max_slots: u32,
) -> EmitterPool {
    let blank = SlotMeta {
        part: -1,
        slot_gen: 0,
        seen: 0,
        base: 0,
        cap: 0,
        live: 0,
    };
    let init_slots = if max_emitters < INITIAL_EMITTERS { max_emitters } else { INITIAL_EMITTERS };
    let free: Vec<FreeSpan> = Vec::new();
    #[cfg(verus_keep_ghost)]
    proof! {
        lemma_free_list_empty(0);
    }
    EmitterPool {
        slots: vec![blank; init_slots],
        tab_n: 0,
        max_emitters,
        slot_of_part: vec![0u32; max_parts],
        free,
        min_slots,
        max_slots,
        arena_cap: 0,
        slot_top: 0,
        frame: 0,
        reclaimed: 0,
        capped: 0,
    }
}

impl EmitterPool {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn new(max_emitters: usize, max_parts: usize, min_slots: u32, max_slots: u32) -> Self {
        let me = if max_emitters == 0 {
            1
        } else if max_emitters > i32::MAX as usize {
            i32::MAX as usize
        } else {
            max_emitters
        };
        let ms_max = if max_slots == 0 {
            4096
        } else if max_slots > 0x4000_0000 {
            0x4000_0000
        } else {
            max_slots
        };
        let ms_min = if min_slots == 0 {
            1
        } else if min_slots > ms_max {
            ms_max
        } else {
            min_slots
        };
        new_emitter_pool(me, max_parts, ms_min, ms_max)
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            emitter_pool_wf(old(self)),
        ensures
            emitter_pool_wf(final(self)),
            final(self).slots@ == old(self).slots@,
            final(self).free@ == old(self).free@,
            final(self).tab_n == old(self).tab_n,
            final(self).arena_cap == old(self).arena_cap,
            final(self).slot_top == old(self).slot_top,
            final(self).slot_of_part.len() == old(self).slot_of_part.len(),
    ))]
    fn unmap_part(&mut self, part: i32, s: usize) {
        if part >= 0 && (part as usize) < self.slot_of_part.len() {
            let p = part as usize;
            if self.slot_of_part[p] == (s as u32).wrapping_add(1) {
                self.slot_of_part[p] = 0;
            }
        }
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            emitter_pool_wf(old(self)),
        ensures
            emitter_pool_wf(final(self)),
            final(self).slots@ == old(self).slots@,
            final(self).free@ == old(self).free@,
            final(self).tab_n == old(self).tab_n,
            final(self).arena_cap == old(self).arena_cap,
            final(self).slot_top == old(self).slot_top,
            final(self).slot_of_part.len() == old(self).slot_of_part.len(),
            part >= 0 && (part as usize) < final(self).slot_of_part.len()
                ==> final(self).slot_of_part[part as int] == (s as u32).wrapping_add(1),
    ))]
    fn map_part(&mut self, part: i32, s: usize) {
        if part >= 0 && (part as usize) < self.slot_of_part.len() {
            self.slot_of_part[part as usize] = (s as u32).wrapping_add(1);
        }
    }

    /// Grow `slots` by doubling up to `max_emitters` so `slots.len() >= min_len`.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            emitter_pool_wf(old(self)),
            min_len <= old(self).max_emitters,
        ensures
            emitter_pool_wf(final(self)),
            final(self).slots@.len() >= min_len,
            final(self).tab_n == old(self).tab_n,
            final(self).arena_cap == old(self).arena_cap,
            final(self).slot_top == old(self).slot_top,
            final(self).free@ == old(self).free@,
            final(self).slot_of_part@ == old(self).slot_of_part@,
            forall|k: int| 0 <= k < final(self).tab_n as int ==>
                final(self).slots[k] == old(self).slots[k],
    ))]
    pub fn ensure_slots(&mut self, min_len: usize) {
        if self.slots.len() >= min_len {
            return;
        }
        let max_e = self.max_emitters;
        let mut target = if self.slots.len() < INITIAL_EMITTERS {
            INITIAL_EMITTERS
        } else {
            self.slots.len()
        };
        if target > max_e {
            target = max_e;
        }
        while target < min_len {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    target >= 1,
                    target <= max_e,
                    min_len <= max_e,
                ]);
                verus_builtin::decreases(max_e - target);
            });
            if target >= max_e / 2 {
                target = max_e;
            } else {
                target *= 2;
            }
        }
        let blank = SlotMeta {
            part: -1,
            slot_gen: 0,
            seen: 0,
            base: 0,
            cap: 0,
            live: 0,
        };
        while self.slots.len() < target {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    emitter_pool_wf(self),
                    target <= self.max_emitters,
                    target >= min_len,
                    self.slots@.len() >= old(self).slots@.len(),
                    self.tab_n == old(self).tab_n,
                    self.max_emitters == old(self).max_emitters,
                    self.min_slots == old(self).min_slots,
                    self.max_slots == old(self).max_slots,
                    self.arena_cap == old(self).arena_cap,
                    self.slot_top == old(self).slot_top,
                    self.free@ == old(self).free@,
                    self.slot_of_part@ == old(self).slot_of_part@,
                    forall|k: int| 0 <= k < self.tab_n as int ==>
                        self.slots@[k] == old(self).slots@[k],
                ]);
                verus_builtin::decreases(target - self.slots@.len());
            });
            #[cfg(verus_keep_ghost)]
            proof! {
                lemma_sum_slot_caps_push(self.slots@, self.tab_n as int, blank);
                let next_slots = self.slots@.push(blank);
                assert(parts_unique(next_slots, self.tab_n));
                assert(slots_disjoint(next_slots, self.tab_n));
                assert(slots_free_disjoint(next_slots, self.tab_n, self.free@));
            }
            self.slots.push(blank);
        }
    }

    /// Return a previously detached `[at, at + len)` span to `self.free`, coalescing and shrinking `slot_top`.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            old(self).max_emitters > 0,
            old(self).max_emitters <= (i32::MAX as usize),
            old(self).slots@.len() <= old(self).max_emitters,
            old(self).tab_n <= old(self).slots@.len(),
            old(self).min_slots >= 1,
            old(self).min_slots <= old(self).max_slots,
            old(self).max_slots <= 0x4000_0000u32,
            old(self).arena_cap <= old(self).max_slots,
            old(self).slot_top <= old(self).arena_cap,
            parts_unique(old(self).slots@, old(self).tab_n),
            slots_disjoint(old(self).slots@, old(self).tab_n),
            free_list_wf(old(self).free@, old(self).slot_top as int),
            slots_free_disjoint(old(self).slots@, old(self).tab_n, old(self).free@),
            forall|i: int| 0 <= i < old(self).tab_n as int ==>
                old(self).slots[i].live <= old(self).slots[i].cap
                    && (old(self).slots[i].cap == 0 ==> old(self).slots[i].base == 0)
                    && (old(self).slots[i].base as int) + (old(self).slots[i].cap as int) <= (old(self).slot_top as int),
            len > 0,
            (at as int) + (len as int) <= (old(self).slot_top as int),
            forall|a: int| 0 <= a < old(self).tab_n as int && old(self).slots[a].cap > 0 ==>
                disjoint(old(self).slots[a].base as int, old(self).slots[a].cap as int, at as int, len as int),
            forall|i: int| 0 <= i < old(self).free@.len() ==>
                disjoint(old(self).free@[i].at as int, old(self).free@[i].len as int, at as int, len as int),
            sum_slot_caps(old(self).slots@, old(self).tab_n as int) + sum_free(old(self).free@) + (len as int)
                == old(self).slot_top as int,
        ensures
            emitter_pool_wf(final(self)),
            final(self).slots@ == old(self).slots@,
            final(self).tab_n == old(self).tab_n,
            final(self).arena_cap == old(self).arena_cap,
            final(self).slot_top <= old(self).slot_top,
            final(self).slot_of_part@ == old(self).slot_of_part@,
            final(self).capped == old(self).capped,
    ))]
    fn release_detached_span(&mut self, at: u32, len: u32) {
        return_free_span(&mut self.free, &mut self.slot_top, at, len);
        #[cfg(verus_keep_ghost)]
        proof! {
            assert forall|a: int, k: int|
                0 <= a < self.tab_n as int && 0 <= k < self.free@.len() && self.slots[a].cap > 0
            implies
                disjoint(self.slots[a].base as int, self.slots[a].cap as int,
                    self.free@[k].at as int, self.free@[k].len as int)
            by {
                lemma_free_list_elem(self.free@, self.slot_top as int, k);
                lemma_disjoint_from_union(
                    self.slots[a].base as int, self.slots[a].cap as int,
                    self.free@[k].at as int, self.free@[k].len as int,
                    old(self).free@, at as int, len as int,
                );
            };
            if (self.slot_top as int) < (old(self).slot_top as int) {
                assert forall|a: int| 0 <= a < self.tab_n as int implies
                    (self.slots[a].base as int) + (self.slots[a].cap as int) <= (self.slot_top as int)
                by {
                    if self.slots[a].cap > 0 {
                        lemma_disjoint_from_union(
                            self.slots[a].base as int, self.slots[a].cap as int,
                            self.slot_top as int, (old(self).slot_top as int) - (self.slot_top as int),
                            old(self).free@, at as int, len as int,
                        );
                    }
                };
            }
        }
    }

    /// Clear slot `s` (leaving its tombstone free, returning any particle block, and unmapping its old part).
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            emitter_pool_wf(old(self)),
            s < old(self).tab_n,
        ensures
            emitter_pool_wf(final(self)),
            final(self).tab_n == old(self).tab_n,
            final(self).arena_cap == old(self).arena_cap,
            final(self).slot_top <= old(self).slot_top,
            final(self).slot_of_part.len() == old(self).slot_of_part.len(),
            final(self).slots[s as int].part == -1,
            final(self).slots[s as int].cap == 0,
            final(self).slots[s as int].live == 0,
            final(self).slots[s as int].base == 0,
            forall|k: int| 0 <= k < final(self).tab_n as int && k != s as int ==>
                final(self).slots[k] == old(self).slots[k],
    ))]
    pub fn reset_slot(&mut self, s: usize) {
        let old_slot = self.slots[s];
        if old_slot.part >= 0 {
            self.unmap_part(old_slot.part, s);
        }
        let blank = SlotMeta {
            part: -1,
            slot_gen: 0,
            seen: self.frame,
            base: 0,
            cap: 0,
            live: 0,
        };
        self.slots[s] = blank;
        #[cfg(verus_keep_ghost)]
        proof! {
            lemma_sum_slot_caps_update(old(self).slots@, self.tab_n as int, s as int, blank);
        }
        if old_slot.cap > 0 {
            #[cfg(verus_keep_ghost)]
            proof! {
                assert forall|i: int| 0 <= i < self.free@.len() implies
                    disjoint(self.free@[i].at as int, self.free@[i].len as int,
                        old_slot.base as int, old_slot.cap as int)
                by {
                    assert(disjoint(old(self).slots@[s as int].base as int, old(self).slots@[s as int].cap as int,
                        old(self).free@[i].at as int, old(self).free@[i].len as int));
                };
            }
            self.release_detached_span(old_slot.base, old_slot.cap);
        }
    }

    /// Seat `(part, slot_gen)` into slot `chosen` (caller ensures no other slot holds `part`).
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            emitter_pool_wf(old(self)),
            part >= 0,
            chosen < old(self).tab_n,
            forall|k: int| 0 <= k < old(self).tab_n as int && k != chosen as int ==>
                old(self).slots[k].part != part,
        ensures
            emitter_pool_wf(final(self)),
            r.action == action,
            r.slot == chosen as i32,
            r.slot >= 0,
            (r.slot as usize) < final(self).tab_n,
            final(self).slots[r.slot as int].part == part,
            final(self).slots[r.slot as int].slot_gen == slot_gen,
            ((part as usize) < final(self).slot_of_part.len()
                ==> final(self).slot_of_part[part as int] == (r.slot as u32).wrapping_add(1)),
    ))]
    fn seat_slot(&mut self, chosen: usize, part: i32, slot_gen: u32, action: u8) -> FindOutcome {
        self.reset_slot(chosen);
        #[cfg(verus_keep_ghost)]
        proof! {
            let zero_slot = SlotMeta { part: -1i32, slot_gen: 0u32, seen: 0i32, base: 0u32, cap: 0u32, live: 0u32 };
            lemma_sum_slot_caps_agree(
                self.slots@,
                old(self).slots@.update(chosen as int, zero_slot),
                self.tab_n as int,
            );
        }
        self.slots[chosen] = SlotMeta {
            part,
            slot_gen,
            seen: self.frame,
            base: 0,
            cap: 0,
            live: 0,
        };
        #[cfg(verus_keep_ghost)]
        proof! {
            let zero_slot = SlotMeta { part: -1i32, slot_gen: 0u32, seen: 0i32, base: 0u32, cap: 0u32, live: 0u32 };
            lemma_sum_slot_caps_agree(
                old(self).slots@.update(chosen as int, zero_slot),
                self.slots@,
                self.tab_n as int,
            );
            assert(parts_unique(self.slots@, self.tab_n));
            assert(slots_disjoint(self.slots@, self.tab_n));
            assert(slots_free_disjoint(self.slots@, self.tab_n, self.free@));
            assert(emitter_pool_wf(self));
        }
        self.map_part(part, chosen);
        FindOutcome { action, _pad0: 0, _pad1: 0, _pad2: 0, slot: chosen as i32 }
    }

    /// Look up or allocate a slot for `(part, slot_gen)`.
    ///
    /// Guarantees part uniqueness across all live slots and heals drifted reverse-map entries.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            emitter_pool_wf(old(self)),
            part >= 0,
        ensures
            emitter_pool_wf(final(self)),
            r.action == FIND_FULL ==> r.slot == -1,
            r.action != FIND_FULL ==> (
                r.slot >= 0
                    && (r.slot as usize) < final(self).tab_n
                    && final(self).slots[r.slot as int].part == part
                    && final(self).slots[r.slot as int].slot_gen == slot_gen
                    && ((part as usize) < final(self).slot_of_part.len()
                        ==> final(self).slot_of_part[part as int] == (r.slot as u32).wrapping_add(1))
            ),
    ))]
    pub fn find_db(&mut self, part: i32, slot_gen: u32) -> FindOutcome {
        let mapped: i32 = if (part as usize) < self.slot_of_part.len() {
            let v = self.slot_of_part[part as usize];
            if v == 0 || ((v - 1) as usize) >= self.tab_n { -1 } else { (v - 1) as i32 }
        } else {
            -1
        };

        if mapped >= 0 && (mapped as usize) < self.tab_n && self.slots[mapped as usize].part == part {
            let at = mapped as usize;
            if self.slots[at].slot_gen == slot_gen {
                return FindOutcome { action: FIND_HIT, _pad0: 0, _pad1: 0, _pad2: 0, slot: mapped };
            }
            #[cfg(verus_keep_ghost)]
            proof! {
                assert(parts_unique(self.slots@, self.tab_n));
                assert forall|k: int| 0 <= k < self.tab_n as int && k != at as int implies
                    self.slots[k].part != part
                by {
                    assert(self.slots[at as int].part == part);
                };
            }
            return self.seat_slot(at, part, slot_gen, FIND_NEW);
        }

        let mut free: i32 = -1;
        let mut stale: i32 = -1;
        let mut oldest: i32 = i32::MAX;
        let mut i: usize = 0;
        while i < self.tab_n {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    emitter_pool_wf(self),
                    part >= 0,
                    self.tab_n == old(self).tab_n,
                    self.slots@ == old(self).slots@,
                    i <= self.tab_n,
                    free == -1 || (0 <= free && (free as usize) < i && self.slots[free as int].part < 0),
                    stale == -1 || (0 <= stale && (stale as usize) < i && self.slots[stale as int].part >= 0),
                    forall|k: int| 0 <= k < i as int ==> self.slots[k].part != part,
                ]);
                verus_builtin::decreases(self.tab_n - i);
            });
            let sp = self.slots[i].part;
            if sp == part {
                if self.slots[i].slot_gen == slot_gen {
                    self.map_part(part, i);
                    return FindOutcome { action: FIND_HIT, _pad0: 0, _pad1: 0, _pad2: 0, slot: i as i32 };
                }
                #[cfg(verus_keep_ghost)]
                proof! {
                    assert(parts_unique(self.slots@, self.tab_n));
                    assert forall|k: int| 0 <= k < self.tab_n as int && k != i as int implies
                        self.slots[k].part != part
                    by {
                        assert(self.slots[i as int].part == part);
                    };
                }
                return self.seat_slot(i, part, slot_gen, FIND_NEW);
            }
            if sp < 0 {
                if free < 0 {
                    free = i as i32;
                }
            } else if self.slots[i].seen < oldest {
                oldest = self.slots[i].seen;
                stale = i as i32;
            }
            i += 1;
        }

        if free >= 0 {
            return self.seat_slot(free as usize, part, slot_gen, FIND_NEW);
        }
        if self.tab_n < self.max_emitters {
            let s = self.tab_n;
            self.ensure_slots(s + 1);
            let blank = SlotMeta {
                part: -1,
                slot_gen: 0,
                seen: self.frame,
                base: 0,
                cap: 0,
                live: 0,
            };
            self.slots[s] = blank;
            self.tab_n += 1;
            #[cfg(verus_keep_ghost)]
            proof! {
                assert(s <= old(self).slots@.len());
                assert forall|k: int| 0 <= k < s as int implies
                    self.slots@[k].cap == old(self).slots@[k].cap by {};
                lemma_sum_slot_caps_agree(old(self).slots@, self.slots@, s as int);
                assert(sum_slot_caps(self.slots@, (s as int) + 1) == sum_slot_caps(self.slots@, s as int));
                assert(parts_unique(self.slots@, self.tab_n));
                assert(slots_disjoint(self.slots@, self.tab_n));
                assert(slots_free_disjoint(self.slots@, self.tab_n, self.free@));
                assert(emitter_pool_wf(self));
            }
            return self.seat_slot(s, part, slot_gen, FIND_NEW);
        }
        if stale >= 0 && (oldest as i64) < (self.frame as i64) - 1 {
            self.reclaimed = self.reclaimed.saturating_add(1);
            return self.seat_slot(stale as usize, part, slot_gen, FIND_RECLAIMED);
        }
        FindOutcome { action: FIND_FULL, _pad0: 0, _pad1: 0, _pad2: 0, slot: -1 }
    }

    /// Release any slot currently holding `part` (fast-path map lookup + fallback scan).
    /// Returns the cleared slot index, or `-1` if `part` had no slot.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            emitter_pool_wf(old(self)),
            part >= 0,
        ensures
            emitter_pool_wf(final(self)),
            forall|k: int| 0 <= k < final(self).tab_n as int ==> final(self).slots[k].part != part,
    ))]
    pub fn forget_part(&mut self, part: i32) -> i32 {
        if (part as usize) < self.slot_of_part.len() {
            let v = self.slot_of_part[part as usize];
            if v > 0 {
                let at = (v - 1) as usize;
                if at < self.tab_n && self.slots[at].part == part {
                    #[cfg(verus_keep_ghost)]
                    proof! {
                        assert(parts_unique(self.slots@, self.tab_n));
                        assert forall|k: int| 0 <= k < self.tab_n as int && k != at as int implies
                            self.slots[k].part != part
                        by {
                            assert(self.slots[at as int].part == part);
                        };
                    }
                    self.reset_slot(at);
                    return at as i32;
                }
            }
        }
        let mut i: usize = 0;
        while i < self.tab_n {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    emitter_pool_wf(self),
                    part >= 0,
                    i <= self.tab_n,
                    forall|k: int| 0 <= k < i as int ==> self.slots[k].part != part,
                ]);
                verus_builtin::decreases(self.tab_n - i);
            });
            if self.slots[i].part == part {
                #[cfg(verus_keep_ghost)]
                proof! {
                    assert(parts_unique(self.slots@, self.tab_n));
                    assert forall|k: int| 0 <= k < self.tab_n as int && k != i as int implies
                        self.slots[k].part != part
                    by {
                        assert(self.slots[i as int].part == part);
                    };
                }
                self.reset_slot(i);
                return i as i32;
            }
            i += 1;
        }
        -1
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires emitter_pool_wf(self),
        ensures r == self.free@.len(),
    ))]
    pub fn free_count(&self) -> usize {
        self.free.len()
    }

    /// Update `arena_cap` to match the host allocation if `cap >= slot_top` (OOM rollback helper).
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            emitter_pool_wf(old(self)),
            cap <= old(self).max_slots,
        ensures
            emitter_pool_wf(final(self)),
            r ==> final(self).arena_cap == cap,
    ))]
    pub fn sync_arena_cap(&mut self, cap: u32) -> bool {
        if cap < self.slot_top {
            return false;
        }
        self.arena_cap = cap;
        true
    }

    /// Ensure the arena has room for `want` additional particles at `slot_top`, growing host cap
    /// without discarding live particles. Returns `RESERVE_OK`, `RESERVE_GREW`, or `RESERVE_FAIL`.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            emitter_pool_wf(old(self)),
            want <= old(self).max_slots,
        ensures
            emitter_pool_wf(final(self)),
            r != RESERVE_FAIL ==> (want as int) <= (final(self).arena_cap as int) - (final(self).slot_top as int),
            final(self).slot_top == old(self).slot_top,
    ))]
    pub fn reserve_arena(&mut self, want: u32) -> u8 {
        if want <= self.arena_cap - self.slot_top {
            return RESERVE_OK;
        }
        if (want as u64) > (self.max_slots as u64) - (self.slot_top as u64) {
            return RESERVE_FAIL;
        }
        let need_u64: u64 = (self.slot_top as u64) + (want as u64);
        let mut cap: u32 = if self.arena_cap > 0 { self.arena_cap } else { self.min_slots };
        while (cap as u64) < need_u64 && cap < self.max_slots {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    emitter_pool_wf(self),
                    cap >= 1,
                    cap <= self.max_slots,
                    self.max_slots <= 0x4000_0000u32,
                ]);
                verus_builtin::decreases((self.max_slots - cap) as int);
            });
            if cap > self.max_slots / 2 {
                cap = self.max_slots;
            } else {
                cap = cap * 2;
            }
        }
        if cap < self.slot_top + want {
            return RESERVE_FAIL;
        }
        self.arena_cap = cap;
        RESERVE_GREW
    }

    /// Install newly allocated `(at, want)` onto slot `s`, releasing any old block `(old_base, old_cap)` cleanly.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            old(self).max_emitters > 0,
            old(self).max_emitters <= (i32::MAX as usize),
            old(self).slots@.len() <= old(self).max_emitters,
            old(self).tab_n <= old(self).slots@.len(),
            old(self).min_slots >= 1,
            old(self).min_slots <= old(self).max_slots,
            old(self).max_slots <= 0x4000_0000u32,
            old(self).arena_cap <= old(self).max_slots,
            old(self).slot_top <= old(self).arena_cap,
            parts_unique(old(self).slots@, old(self).tab_n),
            slots_disjoint(old(self).slots@, old(self).tab_n),
            free_list_wf(old(self).free@, old(self).slot_top as int),
            slots_free_disjoint(old(self).slots@, old(self).tab_n, old(self).free@),
            forall|i: int| 0 <= i < old(self).tab_n as int ==>
                old(self).slots[i].live <= old(self).slots[i].cap
                    && (old(self).slots[i].cap == 0 ==> old(self).slots[i].base == 0)
                    && (old(self).slots[i].base as int) + (old(self).slots[i].cap as int) <= (old(self).slot_top as int),
            s < old(self).tab_n,
            want >= 1,
            want <= old(self).max_slots,
            old(self).slots[s as int].cap < want,
            (at as int) + (want as int) <= (old(self).slot_top as int),
            forall|a: int| 0 <= a < old(self).tab_n as int && old(self).slots[a].cap > 0 ==>
                disjoint(old(self).slots[a].base as int, old(self).slots[a].cap as int, at as int, want as int),
            forall|k: int| 0 <= k < old(self).free@.len() ==>
                disjoint(at as int, want as int, old(self).free@[k].at as int, old(self).free@[k].len as int),
            sum_slot_caps(old(self).slots@, old(self).tab_n as int) + sum_free(old(self).free@) + (want as int)
                == old(self).slot_top as int,
        ensures
            emitter_pool_wf(final(self)),
            r.status == status,
            r.status != RESERVE_FAIL ==> (
                final(self).slots[s as int].base == r.new_base
                    && final(self).slots[s as int].cap == r.new_cap
                    && final(self).slots[s as int].live == r.old_live
                    && final(self).slots[s as int].live <= r.new_cap
                    && r.old_live <= r.old_cap
                    && (r.old_cap > 0 && r.old_base == r.new_base ==> r.old_cap == r.new_cap)
                    && (r.old_cap > 0 && r.old_cap != r.new_cap ==>
                        disjoint(r.old_base as int, r.old_cap as int, r.new_base as int, r.new_cap as int))
                    && (r.new_base as int) + (r.new_cap as int) <= (final(self).slot_top as int)
                    && final(self).slot_top <= final(self).arena_cap
                    && final(self).arena_cap == r.arena_cap
            ),
    ))]
    fn install_grown_slot(&mut self, s: usize, want: u32, at: u32, status: u8, capped: u8) -> GrowOutcome {
        let cur = self.slots[s];
        let old_base = cur.base;
        let old_cap = cur.cap;
        let had = cur.live;
        let new_slot = SlotMeta {
            part: cur.part,
            slot_gen: cur.slot_gen,
            seen: cur.seen,
            base: at,
            cap: want,
            live: had,
        };
        self.slots[s] = new_slot;
        #[cfg(verus_keep_ghost)]
        proof! {
            lemma_sum_slot_caps_update(old(self).slots@, self.tab_n as int, s as int, new_slot);
            assert(parts_unique(self.slots@, self.tab_n));
            assert forall|a: int, b: int|
                0 <= a < self.tab_n as int && 0 <= b < self.tab_n as int && a != b
                    && self.slots[a].cap > 0 && self.slots[b].cap > 0
            implies
                disjoint(
                    self.slots[a].base as int, self.slots[a].cap as int,
                    self.slots[b].base as int, self.slots[b].cap as int,
                )
            by {
                if a == s as int {
                    assert(disjoint(old(self).slots@[b].base as int, old(self).slots@[b].cap as int, at as int, want as int));
                } else if b == s as int {
                    assert(disjoint(old(self).slots@[a].base as int, old(self).slots@[a].cap as int, at as int, want as int));
                }
            };
            assert(slots_disjoint(self.slots@, self.tab_n));
            assert(slots_free_disjoint(self.slots@, self.tab_n, self.free@));
            if old_cap > 0 {
                assert(disjoint(at as int, want as int, old_base as int, old_cap as int));
                assert forall|i: int| 0 <= i < self.free@.len() implies
                    disjoint(self.free@[i].at as int, self.free@[i].len as int, old_base as int, old_cap as int)
                by {
                    assert(disjoint(old_base as int, old_cap as int,
                        self.free@[i].at as int, self.free@[i].len as int));
                };
            }
        }
        if old_cap > 0 {
            self.release_detached_span(old_base, old_cap);
        }
        GrowOutcome {
            status,
            capped,
            _pad0: 0,
            _pad1: 0,
            arena_cap: self.arena_cap,
            old_base,
            old_cap,
            old_live: had,
            new_base: at,
            new_cap: want,
        }
    }

    /// Ensure slot `s` holds a block of at least `round_block_size(want)` particles, reusing a
    /// coalesced free span or growing the arena without dropping existing blocks.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            emitter_pool_wf(old(self)),
            s < old(self).tab_n,
        ensures
            emitter_pool_wf(final(self)),
            r.status != RESERVE_FAIL ==> (
                final(self).slots[s as int].base == r.new_base
                    && final(self).slots[s as int].cap == r.new_cap
                    && final(self).slots[s as int].live == r.old_live
                    && final(self).slots[s as int].live <= r.new_cap
                    && r.old_live <= r.old_cap
                    && (r.old_cap > 0 && r.old_base == r.new_base ==> r.old_cap == r.new_cap)
                    && (r.old_cap > 0 && r.old_cap != r.new_cap ==>
                        disjoint(r.old_base as int, r.old_cap as int, r.new_base as int, r.new_cap as int))
                    && (r.new_base as int) + (r.new_cap as int) <= (final(self).slot_top as int)
                    && final(self).slot_top <= final(self).arena_cap
                    && final(self).arena_cap == r.arena_cap
            ),
    ))]
    pub fn grow_slot(&mut self, s: usize, want_raw: i32) -> GrowOutcome {
        let mut capped: u8 = 0;
        let clamped_want: i32 = if want_raw > (self.max_slots as i32) {
            self.capped = self.capped.saturating_add(1);
            capped = 1;
            self.max_slots as i32
        } else {
            want_raw
        };
        let want = round_block_size(clamped_want, self.max_slots);
        let cur = self.slots[s];
        if cur.cap >= want {
            return GrowOutcome {
                status: RESERVE_OK,
                capped,
                _pad0: 0,
                _pad1: 0,
                arena_cap: self.arena_cap,
                old_base: cur.base,
                old_cap: cur.cap,
                old_live: cur.live,
                new_base: cur.base,
                new_cap: cur.cap,
            };
        }

        let old_base = cur.base;
        let old_cap = cur.cap;
        let had = cur.live;

        let n_free = self.free.len();
        let mut fi: usize = 0;
        while fi < n_free {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    emitter_pool_wf(self),
                    s < self.tab_n,
                    cur == self.slots[s as int],
                    cur.cap < want,
                    old_base == cur.base,
                    old_cap == cur.cap,
                    had == cur.live,
                    1 <= want <= self.max_slots,
                    n_free == self.free@.len(),
                    fi <= n_free,
                    self.slot_top == old(self).slot_top,
                    self.free@ == old(self).free@,
                    self.slots@ == old(self).slots@,
                ]);
                verus_builtin::decreases(n_free - fi);
            });
            let f = self.free[fi];
            if f.len >= want {
                let at = f.at;
                #[cfg(verus_keep_ghost)]
                proof! {
                    lemma_free_list_elem(self.free@, self.slot_top as int, fi as int);
                    assert forall|a: int| 0 <= a < self.tab_n as int && self.slots[a].cap > 0 implies
                        disjoint(self.slots[a].base as int, self.slots[a].cap as int, at as int, want as int)
                    by {
                        assert(disjoint(self.slots[a].base as int, self.slots[a].cap as int,
                            old(self).free@[fi as int].at as int, old(self).free@[fi as int].len as int));
                    };
                }
                if f.len == want {
                    #[cfg(verus_keep_ghost)]
                    proof! {
                        lemma_sum_free_remove(self.free@, fi as int);
                        lemma_free_list_remove(self.free@, self.slot_top as int, fi as int);
                    }
                    self.free.remove(fi);
                    #[cfg(verus_keep_ghost)]
                    proof! {
                        assert forall|k: int| 0 <= k < self.free@.len() implies
                            disjoint(at as int, want as int, self.free@[k].at as int, self.free@[k].len as int)
                        by {
                            let ok = if k < fi as int { k } else { k + 1 };
                            assert(self.free@[k] == old(self).free@[ok]);
                            if ok < fi as int {
                                lemma_free_list_order(old(self).free@, old(self).slot_top as int, ok, fi as int);
                            } else {
                                lemma_free_list_order(old(self).free@, old(self).slot_top as int, fi as int, ok);
                            }
                        };
                        assert forall|a: int, k: int|
                            0 <= a < self.tab_n as int && 0 <= k < self.free@.len() && self.slots[a].cap > 0
                        implies
                            disjoint(self.slots[a].base as int, self.slots[a].cap as int,
                                self.free@[k].at as int, self.free@[k].len as int)
                        by {
                            let ok = if k < fi as int { k } else { k + 1 };
                            assert(self.free@[k] == old(self).free@[ok]);
                        };
                    }
                } else {
                    let rem = FreeSpan { at: f.at + want, len: f.len - want };
                    #[cfg(verus_keep_ghost)]
                    proof! {
                        lemma_sum_free_update(self.free@, fi as int, rem);
                        lemma_free_list_update_tail(self.free@, self.slot_top as int, fi as int, rem);
                    }
                    self.free[fi] = rem;
                    #[cfg(verus_keep_ghost)]
                    proof! {
                        assert forall|k: int| 0 <= k < self.free@.len() implies
                            disjoint(at as int, want as int, self.free@[k].at as int, self.free@[k].len as int)
                        by {
                            if k < fi as int {
                                assert(self.free@[k] == old(self).free@[k]);
                                lemma_free_list_order(old(self).free@, old(self).slot_top as int, k, fi as int);
                            } else if k > fi as int {
                                assert(self.free@[k] == old(self).free@[k]);
                                lemma_free_list_order(old(self).free@, old(self).slot_top as int, fi as int, k);
                            }
                        };
                        assert forall|a: int, k: int|
                            0 <= a < self.tab_n as int && 0 <= k < self.free@.len() && self.slots[a].cap > 0
                        implies
                            disjoint(self.slots[a].base as int, self.slots[a].cap as int,
                                self.free@[k].at as int, self.free@[k].len as int)
                        by {
                            if k == fi as int {
                                assert(disjoint(self.slots[a].base as int, self.slots[a].cap as int,
                                    old(self).free@[fi as int].at as int, old(self).free@[fi as int].len as int));
                            } else {
                                assert(self.free@[k] == old(self).free@[k]);
                            }
                        };
                    }
                }
                return self.install_grown_slot(s, want, at, RESERVE_OK, capped);
            }
            fi += 1;
        }

        let status: u8;
        if want <= self.arena_cap - self.slot_top {
            status = RESERVE_OK;
        } else {
            if (want as u64) > (self.max_slots as u64) - (self.slot_top as u64) {
                return GrowOutcome {
                    status: RESERVE_FAIL,
                    capped,
                    _pad0: 0,
                    _pad1: 0,
                    arena_cap: self.arena_cap,
                    old_base,
                    old_cap,
                    old_live: had,
                    new_base: 0,
                    new_cap: 0,
                };
            }
            let need_u64: u64 = (self.slot_top as u64) + (want as u64);
            let mut cap: u32 = if self.arena_cap > 0 { self.arena_cap } else { self.min_slots };
            while (cap as u64) < need_u64 && cap < self.max_slots {
                #[cfg(verus_keep_ghost)]
                verus_builtin_macros::verus_proof_expr!({
                    verus_builtin::invariant([
                        emitter_pool_wf(self),
                        cap >= 1,
                        cap <= self.max_slots,
                        self.max_slots <= 0x4000_0000u32,
                        self.slot_top == old(self).slot_top,
                        self.free@ == old(self).free@,
                        self.slots@ == old(self).slots@,
                    ]);
                    verus_builtin::decreases((self.max_slots - cap) as int);
                });
                if cap > self.max_slots / 2 {
                    cap = self.max_slots;
                } else {
                    cap = cap * 2;
                }
            }
            if cap < self.slot_top + want {
                return GrowOutcome {
                    status: RESERVE_FAIL,
                    capped,
                    _pad0: 0,
                    _pad1: 0,
                    arena_cap: self.arena_cap,
                    old_base,
                    old_cap,
                    old_live: had,
                    new_base: 0,
                    new_cap: 0,
                };
            }
            self.arena_cap = cap;
            status = RESERVE_GREW;
        }
        let at = self.slot_top;
        self.slot_top = at + want;
        #[cfg(verus_keep_ghost)]
        proof! {
            lemma_free_list_weaken_top(self.free@, old(self).slot_top as int, self.slot_top as int);
            assert forall|k: int| 0 <= k < self.free@.len() implies
                disjoint(at as int, want as int, self.free@[k].at as int, self.free@[k].len as int)
            by {
                lemma_free_list_elem(self.free@, old(self).slot_top as int, k);
            };
        }
        self.install_grown_slot(s, want, at, status, capped)
    }

    /// Update a slot's `live` count, clamped to `slots[s].cap`.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            emitter_pool_wf(old(self)),
            s < old(self).tab_n,
        ensures
            emitter_pool_wf(final(self)),
            final(self).slots[s as int].live <= final(self).slots[s as int].cap,
    ))]
    pub fn set_live(&mut self, s: usize, live: u32) {
        let cur = self.slots[s];
        let clamped = if live > cur.cap { cur.cap } else { live };
        self.slots[s] = SlotMeta {
            part: cur.part,
            slot_gen: cur.slot_gen,
            seen: cur.seen,
            base: cur.base,
            cap: cur.cap,
            live: clamped,
        };
        #[cfg(verus_keep_ghost)]
        proof! {
            lemma_sum_slot_caps_agree(old(self).slots@, self.slots@, self.tab_n as int);
        }
    }

    /// Stamp `seen = self.frame` on slot `s`.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            emitter_pool_wf(old(self)),
            s < old(self).tab_n,
        ensures
            emitter_pool_wf(final(self)),
    ))]
    pub fn touch_seen(&mut self, s: usize) {
        let cur = self.slots[s];
        self.slots[s] = SlotMeta {
            part: cur.part,
            slot_gen: cur.slot_gen,
            seen: self.frame,
            base: cur.base,
            cap: cur.cap,
            live: cur.live,
        };
        #[cfg(verus_keep_ghost)]
        proof! {
            lemma_sum_slot_caps_agree(old(self).slots@, self.slots@, self.tab_n as int);
        }
    }

    /// Amortised stale-slot reclaim: inspects slot `frame % tab_n` and returns its index if reclaimed, else `-1`.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            emitter_pool_wf(old(self)),
        ensures
            emitter_pool_wf(final(self)),
            r >= 0 ==> (r as usize) < final(self).tab_n && final(self).slots[r as int].part == -1,
    ))]
    pub fn reclaim_one(&mut self) -> i32 {
        if self.tab_n == 0 || self.frame < 0 {
            return -1;
        }
        let i = (self.frame as usize) % self.tab_n;
        if self.slots[i].part >= 0 && (self.slots[i].seen as i64) < (self.frame as i64) - (STALE_FRAMES as i64) {
            self.reset_slot(i);
            return i as i32;
        }
        -1
    }

    /// Clear all slots, free spans, and reverse-map entries on area transition or context loss.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            emitter_pool_wf(old(self)),
        ensures
            emitter_pool_wf(final(self)),
            final(self).tab_n == 0,
            final(self).slot_top == 0,
            final(self).free@.len() == 0,
    ))]
    pub fn reset_all(&mut self) {
        let mut i: usize = 0;
        while i < self.tab_n {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    emitter_pool_wf(self),
                    i <= self.tab_n,
                ]);
                verus_builtin::decreases(self.tab_n - i);
            });
            self.reset_slot(i);
            i += 1;
        }
        self.tab_n = 0;
        self.slot_top = 0;
        self.free.clear();
        #[cfg(verus_keep_ghost)]
        proof! {
            lemma_free_list_empty(0);
        }
    }

    /// Self-check seam: overwrite `slot_of_part[part]` to test self-healing lookup without breaking `parts_unique`.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            emitter_pool_wf(old(self)),
        ensures
            emitter_pool_wf(final(self)),
    ))]
    pub fn set_map_raw(&mut self, part: usize, val: u32) {
        if part < self.slot_of_part.len() {
            self.slot_of_part[part] = val;
        }
    }
}

/// Vanilla emitter draw-order comparator: ascending squared distance, then Gob-local ascending render order.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        true,
))]
pub fn draw_key_before(a: DrawKey, b: DrawKey) -> bool {
    if a.dist_ord != b.dist_ord {
        return a.dist_ord < b.dist_ord;
    }
    if a.gob == 0 || a.gob != b.gob {
        return false;
    }
    a.order < b.order
}

/// Sorts emitter draw keys into exactly the order a stable insertion sort under [`draw_key_before`] gives,
/// in O(n log n) and in place. That comparator is not a strict weak order (equal-distance keys of different Gobs
/// are incomparable), so the order is built in two steps that reproduce what insertion does: a stable sort by
/// distance, then a stable sort by render order inside each maximal run of adjacent keys that share both distance
/// and a non-zero Gob. Insertion never moves a key past one of another Gob at its own distance, so nothing crosses
/// a run boundary. Each key's input index rides in `_pad1` as the stability tie-break and is zeroed again on exit.
/// A hostile scene can fill the table (up to 1 << 19 slots), which made the old insertion sort quadratic.
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    ensures
        final(keys).len() == old(keys).len(),
))]
pub fn sort_draw_keys(keys: &mut [DrawKey]) {
    let n = keys.len();
    if n <= 1 {
        return;
    }
    for (i, k) in keys.iter_mut().enumerate() {
        k._pad1 = i as u32;
    }
    keys.sort_unstable_by_key(|k| (k.dist_ord, k._pad1));
    let mut start = 0;
    while start < n {
        let head = keys[start];
        let mut end = start + 1;
        if head.gob != 0 {
            while end < n && keys[end].dist_ord == head.dist_ord && keys[end].gob == head.gob {
                end += 1;
            }
            if end - start > 1 {
                keys[start..end].sort_unstable_by_key(|k| (k.order, k._pad1));
            }
        }
        start = end;
    }
    for k in keys.iter_mut() {
        k._pad1 = 0;
    }
}

/// How many effects with a ball of gas in them [`order_round_gas`] orders by, the nearest; those past them are as any other.
const GAS_EFFECTS: usize = 32;

/// The order around balls of gas, which hide what is behind them as nothing else among the particles does. `keys` come in the
/// engine's order, nearest first, with `_pad0` not 0 on an emitter of gas. The effects (one Gob's emitters) that have one are
/// drawn whole, from far to near and each in its own order, and every other emitter between them where it stands, in the order
/// it came in. `_pad0` leaves as 1 on what has such an effect before it. False, and nothing changed, where there is no gas.
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    ensures
        final(keys).len() == old(keys).len(),
))]
pub fn order_round_gas(keys: &mut [DrawKey]) -> bool {
    let (mut gas, mut n) = ([(0u32, 0u64); GAS_EFFECTS], 0);
    for (i, k) in keys.iter().enumerate() {
        // an emitter of no Gob is an effect of its own
        let of = if k.gob == 0 { !(i as u64) } else { k.gob };
        if k._pad0 != 0 && n < GAS_EFFECTS && !gas[..n].iter().any(|g| g.1 == of) {
            gas[n] = (k.dist_ord, of);
            n += 1;
        }
    }
    if n == 0 {
        return false;
    }
    // they came nearest first
    let gas = &gas[..n];
    let last = 2 * n as u32 - 1;
    for (i, k) in keys.iter_mut().enumerate() {
        let of = if k.gob == 0 { !(i as u64) } else { k.gob };
        let rank = match gas.iter().position(|g| g.1 == of) {
            Some(at) => 2 * (n - at) as u32 - 1,
            None => 2 * gas.iter().filter(|g| g.0 >= k.dist_ord).count() as u32,
        };
        k.dist_ord = rank;
        k._pad0 = (rank < last) as i16;
        k._pad1 = i as u32;
    }
    keys.sort_unstable_by_key(|k| (k.dist_ord, k._pad1));
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::alloy::db::mesh_bvh::f32_bits_to_ord;

    #[test]
    fn gas_hides_what_is_behind_it() {
        let key = |slot, dist: f32, gob, gas| DrawKey { slot, dist_ord: f32_bits_to_ord(dist.to_bits()), gob, order: 0, _pad0: gas, _pad1: 0 };
        // nearest first, as the engine has them: a torch, a ball's three emitters, a brazier's two, a far ball, a far torch
        let came = [key(0, 1.0, 9, 0), key(1, 4.0, 5, 0), key(2, 4.0, 5, 1), key(3, 4.0, 5, 0), key(4, 9.0, 6, 0), key(5, 9.0, 6, 0), key(6, 16.0, 0, 1), key(7, 25.0, 0, 0)];
        let mut keys = came;
        assert!(order_round_gas(&mut keys));
        assert_eq!(keys.map(|k| k.slot), [7, 6, 4, 5, 1, 2, 3, 0], "far to near around the balls");
        assert_eq!(keys.map(|k| k._pad0), [1, 1, 1, 1, 0, 0, 0, 0], "what the near ball is before");
        let mut keys = came.map(|k| DrawKey { _pad0: 0, ..k });
        let was = keys;
        assert!(!order_round_gas(&mut keys));
        assert_eq!(keys, was, "without gas the engine's order stands");
        // more of them than are told apart: the nearest are, and nothing is lost
        let mut keys: Vec<DrawKey> = (0..100).map(|i| key(i, i as f32, 100 + i as u64, 1)).collect();
        assert!(order_round_gas(&mut keys));
        assert_eq!((keys[0].slot, keys[99].slot, keys[99]._pad0), (32, 0, 0));
        keys.sort_by_key(|k| k.slot);
        assert!(keys.iter().enumerate().all(|(i, k)| k.slot == i as u32));
    }

    #[test]
    fn find_heal_retenant_and_forget() {
        let mut p = EmitterPool::new(4, 32, 8, 64);
        p.frame = 10;
        let r1 = p.find_db(5, 1);
        assert_eq!(r1.action, FIND_NEW);
        assert_eq!(r1.slot, 0);
        assert_eq!(p.slot_of_part[5], 1);

        let r2 = p.find_db(5, 1);
        assert_eq!(r2.action, FIND_HIT);
        assert_eq!(r2.slot, 0);

        p.set_map_raw(5, 0);
        let r3 = p.find_db(5, 1);
        assert_eq!(r3.action, FIND_HIT);
        assert_eq!(r3.slot, 0);
        assert_eq!(p.slot_of_part[5], 1);

        let r4 = p.find_db(5, 2);
        assert_eq!(r4.action, FIND_NEW);
        assert_eq!(r4.slot, 0);
        assert_eq!(p.slots[0].slot_gen, 2);

        assert_eq!(p.forget_part(5), 0);
        assert_eq!(p.slot_of_part[5], 0);
        assert_eq!(p.slots[0].part, -1);
    }

    #[test]
    fn arena_grow_preserves_slots_coalesces_and_reuses() {
        let mut p = EmitterPool::new(8, 32, 8, 32);
        let a = p.find_db(1, 1).slot as usize;
        let b = p.find_db(2, 1).slot as usize;
        let ga = p.grow_slot(a, 3);
        assert_eq!(ga.status, RESERVE_GREW);
        assert_eq!(ga.arena_cap, 8);
        assert_eq!(ga.new_base, 0);
        assert_eq!(ga.new_cap, 4);
        p.set_live(a, 2);

        let gb = p.grow_slot(b, 4);
        assert_eq!(gb.status, RESERVE_OK);
        assert_eq!(gb.new_base, 4);
        assert_eq!(gb.new_cap, 4);
        p.set_live(b, 3);

        // Growing `a` beyond 8 doubles `arena_cap` to 16 WITHOUT wiping `b` or `a.live`.
        let ga2 = p.grow_slot(a, 5);
        assert_eq!(ga2.status, RESERVE_GREW);
        assert_eq!(ga2.arena_cap, 16);
        assert_eq!(ga2.old_base, 0);
        assert_eq!(ga2.old_cap, 4);
        assert_eq!(ga2.old_live, 2);
        assert_eq!(ga2.new_base, 8);
        assert_eq!(ga2.new_cap, 8);
        assert_eq!(p.slots[a].live, 2);
        assert_eq!(p.slots[b].base, 4);
        assert_eq!(p.slots[b].cap, 4);
        assert_eq!(p.slots[b].live, 3);
        assert_eq!(p.free, vec![FreeSpan { at: 0, len: 4 }]);

        // New emitter `c` reuses `free[0]` without bumping `slot_top`.
        let c = p.find_db(3, 1).slot as usize;
        let gc = p.grow_slot(c, 4);
        assert_eq!(gc.status, RESERVE_OK);
        assert_eq!(gc.new_base, 0);
        assert_eq!(gc.new_cap, 4);
        assert!(p.free.is_empty());

        // Growing `b` from 4 -> 8 allocates at 16..24 (`RESERVE_GREW` to 32) and frees `4..8`.
        let gb2 = p.grow_slot(b, 8);
        assert_eq!(gb2.status, RESERVE_GREW);
        assert_eq!(gb2.arena_cap, 32);
        assert_eq!(gb2.new_base, 16);
        assert_eq!(p.free, vec![FreeSpan { at: 4, len: 4 }]);

        // Releasing `c` (0..4) coalesces with `4..8` into `0..8`; forgetting `b` (top) shrinks `slot_top`.
        assert_eq!(p.forget_part(3), c as i32);
        assert_eq!(p.free, vec![FreeSpan { at: 0, len: 8 }]);
        assert_eq!(p.forget_part(2), b as i32);
        assert_eq!(p.slot_top, 16);
        assert_eq!(p.forget_part(1), a as i32);
        assert_eq!(p.slot_top, 0);
        assert!(p.free.is_empty());
    }

    #[test]
    fn slots_grow_dynamically_past_initial_and_reclaim_frees_block() {
        let mut p = EmitterPool::new(1024, 1024, 8, 65536);
        assert_eq!(p.slots.len(), INITIAL_EMITTERS);
        p.frame = 1;
        for part in 0..300 {
            let fo = p.find_db(part, 1);
            assert_eq!(fo.action, FIND_NEW);
            assert_eq!(fo.slot, part);
        }
        assert!(p.slots.len() >= 300);
        assert_eq!(p.tab_n, 300);

        let r0 = p.grow_slot(0, 4);
        assert_eq!(r0.new_base, 0);
        assert_eq!(p.grow_slot(1, 4).new_base, 4);
        // Advance far enough that slot 0 is stale while frame % tab_n == 0.
        p.frame = 300;
        let rec = p.reclaim_one();
        assert_eq!(rec, 0);
        assert_eq!(p.slots[0].part, -1);
        assert_eq!(p.slots[0].cap, 0);
        assert_eq!(p.free, vec![FreeSpan { at: 0, len: 4 }]);
    }

    #[test]
    fn draw_order_sorts_distance_and_gob_local_order() {
        let mut keys = [
            DrawKey { slot: 0, dist_ord: f32_bits_to_ord(9.0f32.to_bits()), gob: 0, order: 0, _pad0: 0, _pad1: 0 },
            DrawKey { slot: 1, dist_ord: f32_bits_to_ord(1.0f32.to_bits()), gob: 0, order: 0, _pad0: 0, _pad1: 0 },
            DrawKey { slot: 2, dist_ord: f32_bits_to_ord(5.0f32.to_bits()), gob: 0x1000, order: 7, _pad0: 0, _pad1: 0 },
            DrawKey { slot: 3, dist_ord: f32_bits_to_ord(5.0f32.to_bits()), gob: 0x1000, order: 2, _pad0: 0, _pad1: 0 },
        ];
        sort_draw_keys(&mut keys);
        assert_eq!([keys[0].slot, keys[1].slot, keys[2].slot, keys[3].slot], [1, 3, 2, 0]);
    }

    /// The quadratic stable insertion sort that `sort_draw_keys` must reproduce exactly.
    fn insertion_reference(keys: &mut [DrawKey]) {
        for i in 1..keys.len() {
            let v = keys[i];
            let mut j = i;
            while j > 0 && draw_key_before(v, keys[j - 1]) {
                keys[j] = keys[j - 1];
                j -= 1;
            }
            keys[j] = v;
        }
    }

    #[test]
    fn draw_order_matches_insertion_sort_on_random_ties() {
        let mut seed: u64 = 0x9e37_79b9_7f4a_7c15;
        let mut next = move |m: u64| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed % m
        };
        for _ in 0..4000 {
            let n = next(48) as usize;
            let mut keys: Vec<DrawKey> = (0..n)
                .map(|i| DrawKey {
                    slot: i as u32,
                    dist_ord: next(4) as u32,
                    gob: next(3) * 0x1000,
                    order: next(4) as i16 - 1,
                    _pad0: 0,
                    _pad1: 0,
                })
                .collect();
            let mut want = keys.clone();
            insertion_reference(&mut want);
            sort_draw_keys(&mut keys);
            assert_eq!(keys, want);
        }
    }

    #[test]
    fn draw_order_scales_to_a_full_table() {
        let n = 1usize << 19;
        let mut keys: Vec<DrawKey> = (0..n)
            .map(|i| DrawKey { slot: i as u32, dist_ord: 7, gob: 0x1000, order: (999 - i % 1000) as i16, _pad0: 0, _pad1: 0 })
            .collect();
        sort_draw_keys(&mut keys);
        assert!(keys.windows(2).all(|w| (w[0].order, w[0].slot) < (w[1].order, w[1].slot)));
        assert!(keys.iter().all(|k| k._pad1 == 0));
    }
}
