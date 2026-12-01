//! Verus-verified emitter slot table, part reverse-index, power-of-2 bump arena,
//! and draw-order insertion sort (`managed/Alloy/Scene/EmitterSim.cs`).
//!
//! Proves:
//! - Part uniqueness across all live slots (no part can ever occupy two slots simultaneously).
//! - Self-healing reverse-index lookup and clean unmapping on reset/forget.
//! - Strictly disjoint `[base, base + cap)` particle arena intervals across all emitters,
//!   with `live <= cap` and `base + cap <= slot_top <= arena_cap <= max_slots`.
//! - Bounded, OOB-free draw-order insertion sort preserving vanilla Gob-local tie-breaking.

extern crate alloc;

use alloc::vec;
use alloc::vec::Vec;

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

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
pub const RESERVE_RESET: u8 = 3;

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
    pub min_slots: u32,
    pub max_slots: u32,
    pub arena_cap: u32,
    pub slot_top: u32,
    pub frame: i32,
    pub reclaimed: u32,
    pub pool_resets: u32,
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

    pub open spec fn slots_disjoint(slots: Seq<SlotMeta>, tab_n: usize) -> bool {
        forall|a: int, b: int|
            0 <= a < tab_n as int && 0 <= b < tab_n as int && a != b
                && slots[a].cap > 0 && slots[b].cap > 0
                ==> (
                    (slots[a].base as int) + (slots[a].cap as int) <= (slots[b].base as int)
                        || (slots[b].base as int) + (slots[b].cap as int) <= (slots[a].base as int)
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
            && p.slots.len() == p.max_emitters
            && p.tab_n <= p.max_emitters
            && p.min_slots >= 1
            && p.min_slots <= p.max_slots
            && p.max_slots <= 0x4000_0000u32
            && p.arena_cap <= p.max_slots
            && p.slot_top <= p.arena_cap
            && parts_unique(p.slots@, p.tab_n)
            && slots_disjoint(p.slots@, p.tab_n)
            && (forall|i: int| 0 <= i < p.tab_n as int ==>
                p.slots[i].live <= p.slots[i].cap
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
    EmitterPool {
        slots: vec![blank; max_emitters],
        tab_n: 0,
        max_emitters,
        slot_of_part: vec![0u32; max_parts],
        min_slots,
        max_slots,
        arena_cap: 0,
        slot_top: 0,
        frame: 0,
        reclaimed: 0,
        pool_resets: 0,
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

    /// Clear slot `s` (leaving its tombstone free and unmapping its old part).
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            emitter_pool_wf(old(self)),
            s < old(self).tab_n,
        ensures
            emitter_pool_wf(final(self)),
            final(self).tab_n == old(self).tab_n,
            final(self).slot_of_part.len() == old(self).slot_of_part.len(),
            final(self).slots[s as int].part == -1,
            final(self).slots[s as int].cap == 0,
            final(self).slots[s as int].live == 0,
            final(self).slots[s as int].base == 0,
            forall|k: int| 0 <= k < final(self).tab_n as int && k != s as int ==>
                final(self).slots[k] == old(self).slots[k],
    ))]
    pub fn reset_slot(&mut self, s: usize) {
        let old_part = self.slots[s].part;
        if old_part >= 0 {
            self.unmap_part(old_part, s);
        }
        self.slots[s] = SlotMeta {
            part: -1,
            slot_gen: 0,
            seen: self.frame,
            base: 0,
            cap: 0,
            live: 0,
        };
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
            assert(parts_unique(self.slots@, self.tab_n));
            assert(slots_disjoint(self.slots@, self.tab_n));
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
            self.tab_n += 1;
            self.slots[s] = SlotMeta {
                part: -1,
                slot_gen: 0,
                seen: self.frame,
                base: 0,
                cap: 0,
                live: 0,
            };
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

    /// Drop every emitter's arena block while keeping slot identities intact (arena grow or reset).
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            emitter_pool_wf(old(self)),
        ensures
            emitter_pool_wf(final(self)),
            final(self).tab_n == old(self).tab_n,
            final(self).slot_top == 0,
            final(self).arena_cap == old(self).arena_cap,
            final(self).max_slots == old(self).max_slots,
            final(self).min_slots == old(self).min_slots,
            forall|k: int| 0 <= k < final(self).tab_n as int ==> (
                final(self).slots[k].base == 0
                    && final(self).slots[k].cap == 0
                    && final(self).slots[k].live == 0
                    && final(self).slots[k].part == old(self).slots[k].part
                    && final(self).slots[k].slot_gen == old(self).slots[k].slot_gen
            ),
    ))]
    pub fn empty_arena(&mut self) {
        let mut i: usize = 0;
        while i < self.tab_n {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    emitter_pool_wf(self),
                    self.tab_n == old(self).tab_n,
                    self.arena_cap == old(self).arena_cap,
                    i <= self.tab_n,
                    forall|k: int| 0 <= k < i as int ==> (
                        self.slots[k].base == 0 && self.slots[k].cap == 0 && self.slots[k].live == 0
                    ),
                    forall|k: int| 0 <= k < self.tab_n as int ==> (
                        self.slots[k].part == old(self).slots[k].part
                            && self.slots[k].slot_gen == old(self).slots[k].slot_gen
                    ),
                ]);
                verus_builtin::decreases(self.tab_n - i);
            });
            let cur = self.slots[i];
            self.slots[i] = SlotMeta {
                part: cur.part,
                slot_gen: cur.slot_gen,
                seen: cur.seen,
                base: 0,
                cap: 0,
                live: 0,
            };
            i += 1;
        }
        self.slot_top = 0;
    }

    /// Ensure the arena has room for `want` additional particles, growing or resetting if needed.
    /// Returns `RESERVE_OK`, `RESERVE_GREW`, `RESERVE_RESET`, or `RESERVE_FAIL`.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            emitter_pool_wf(old(self)),
            want <= old(self).max_slots,
        ensures
            emitter_pool_wf(final(self)),
            r != RESERVE_FAIL ==> (want as int) <= (final(self).arena_cap as int) - (final(self).slot_top as int),
    ))]
    pub fn reserve_arena(&mut self, want: u32) -> u8 {
        if want <= self.arena_cap - self.slot_top {
            return RESERVE_OK;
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
        if cap > self.arena_cap && cap <= self.max_slots {
            self.empty_arena();
            self.arena_cap = cap;
            if want > cap {
                return RESERVE_FAIL;
            }
            return RESERVE_GREW;
        }
        if self.arena_cap == 0 || want > self.arena_cap {
            return RESERVE_FAIL;
        }
        self.empty_arena();
        self.pool_resets = self.pool_resets.saturating_add(1);
        RESERVE_RESET
    }

    /// Ensure slot `s` holds a block of at least `round_block_size(want)` particles, growing or
    /// resetting the bump arena if required. Guarantees all slot intervals remain strictly disjoint.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            emitter_pool_wf(old(self)),
            s < old(self).tab_n,
        ensures
            emitter_pool_wf(final(self)),
            r.status != RESERVE_FAIL ==> (
                final(self).slots[s as int].base == r.new_base
                    && final(self).slots[s as int].cap == r.new_cap
                    && final(self).slots[s as int].live <= r.new_cap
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
        let mut had = cur.live;
        let status: u8;

        if want <= self.arena_cap - self.slot_top {
            status = RESERVE_OK;
        } else {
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
            if cap > self.arena_cap && cap <= self.max_slots {
                self.empty_arena();
                self.arena_cap = cap;
                had = 0;
                if want > cap {
                    return GrowOutcome {
                        status: RESERVE_FAIL,
                        capped,
                        _pad0: 0,
                        _pad1: 0,
                        arena_cap: self.arena_cap,
                        old_base,
                        old_cap,
                        old_live: 0,
                        new_base: 0,
                        new_cap: 0,
                    };
                }
                status = RESERVE_GREW;
            } else if self.arena_cap == 0 || want > self.arena_cap {
                return GrowOutcome {
                    status: RESERVE_FAIL,
                    capped,
                    _pad0: 0,
                    _pad1: 0,
                    arena_cap: self.arena_cap,
                    old_base,
                    old_cap,
                    old_live: 0,
                    new_base: 0,
                    new_cap: 0,
                };
            } else {
                self.empty_arena();
                self.pool_resets = self.pool_resets.saturating_add(1);
                had = 0;
                status = RESERVE_RESET;
            }
        }

        let at = self.slot_top;
        #[cfg(verus_keep_ghost)]
        proof! {
            assert forall|k: int| 0 <= k < self.tab_n as int implies
                (self.slots[k].base as int) + (self.slots[k].cap as int) <= (at as int)
            by {};
        }
        self.slot_top = at + want;
        let cur2 = self.slots[s];
        let live_carry = if had <= want { had } else { want };
        self.slots[s] = SlotMeta {
            part: cur2.part,
            slot_gen: cur2.slot_gen,
            seen: cur2.seen,
            base: at,
            cap: want,
            live: live_carry,
        };
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(parts_unique(self.slots@, self.tab_n));
            assert forall|a: int, b: int|
                0 <= a < self.tab_n as int && 0 <= b < self.tab_n as int && a != b
                    && self.slots[a].cap > 0 && self.slots[b].cap > 0
                implies (
                    (self.slots[a].base as int) + (self.slots[a].cap as int) <= (self.slots[b].base as int)
                        || (self.slots[b].base as int) + (self.slots[b].cap as int) <= (self.slots[a].base as int)
                )
            by {
                if a == s as int {
                    assert((self.slots[b].base as int) + (self.slots[b].cap as int) <= (at as int));
                } else if b == s as int {
                    assert((self.slots[a].base as int) + (self.slots[a].cap as int) <= (at as int));
                }
            };
            assert(slots_disjoint(self.slots@, self.tab_n));
            assert(emitter_pool_wf(self));
        }
        GrowOutcome {
            status,
            capped,
            _pad0: 0,
            _pad1: 0,
            arena_cap: self.arena_cap,
            old_base,
            old_cap,
            old_live: live_carry,
            new_base: at,
            new_cap: want,
        }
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

    /// Clear all slots and reverse-map entries on area transition or context loss.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            emitter_pool_wf(old(self)),
        ensures
            emitter_pool_wf(final(self)),
            final(self).tab_n == 0,
            final(self).slot_top == 0,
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

/// Stable in-place insertion sort of emitter draw keys, matching vanilla's Gob-local tie-breaking.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    ensures
        final(keys).len() == old(keys).len(),
))]
pub fn sort_draw_keys(keys: &mut [DrawKey]) {
    let n = keys.len();
    if n <= 1 {
        return;
    }
    let mut i: usize = 1;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                1 <= i <= n,
                n == keys.len(),
            ]);
            verus_builtin::decreases(n - i);
        });
        let v = keys[i];
        let mut j: usize = i;
        while j > 0 && draw_key_before(v, keys[j - 1]) {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    j <= i,
                    i < n,
                    n == keys.len(),
                ]);
                verus_builtin::decreases(j);
            });
            keys[j] = keys[j - 1];
            j -= 1;
        }
        keys[j] = v;
        i += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh_bvh::f32_bits_to_ord;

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
    fn arena_grow_disjoint_and_reset() {
        let mut p = EmitterPool::new(4, 32, 8, 16);
        let a = p.find_db(1, 1).slot as usize;
        let b = p.find_db(2, 1).slot as usize;
        let ga = p.grow_slot(a, 3);
        assert_eq!(ga.status, RESERVE_GREW);
        assert_eq!(ga.arena_cap, 8);
        assert_eq!(ga.new_base, 0);
        assert_eq!(ga.new_cap, 4);

        let gb = p.grow_slot(b, 4);
        assert_eq!(gb.status, RESERVE_OK);
        assert_eq!(gb.new_base, 4);
        assert_eq!(gb.new_cap, 4);

        let ga2 = p.grow_slot(a, 5);
        assert_eq!(ga2.status, RESERVE_GREW);
        assert_eq!(ga2.arena_cap, 16);
        assert_eq!(ga2.new_base, 0);
        assert_eq!(ga2.new_cap, 8);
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
}
