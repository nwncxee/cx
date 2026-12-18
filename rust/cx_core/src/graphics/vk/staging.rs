//! Verus-verified staging-ring sub-allocation model.
//!
//! Upload bytes go through host-visible staging blocks. A block is `SPARE` (no submit reads it),
//! `FILLING` (taking copies for the submit being recorded) or `SEALED` (handed to a submit that may
//! still be reading it). Invariant 7: a sub-allocation is only ever cut from the current `FILLING`
//! block, past everything already cut from it, so it never overlaps a range an in-flight submit
//! reads; a block turns `SPARE` again only once its submit's stamp has completed. Every cursor sum
//! is checked, and the in-flight byte tally never underflows.

extern crate alloc;

use alloc::vec::Vec;

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

// named only in the specs
#[cfg(verus_keep_ghost)]
use crate::graphics::vk::backend::types::UPLOAD_ALIGN;
use crate::graphics::vk::backend::transfer::{vk_align_upload_cursor, vk_async_inflight_bytes_sub, vk_staging_spare_idle};

/// Size of a pooled staging block.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STAGING_BLOCK_BYTES: u64 = 8u64 << 20;
/// Host bytes the graphics staging ring may hold at once (`VkBackend.StagingBudget`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STAGING_BUDGET_BYTES: u64 = 256u64 << 20;
/// Idle spare blocks freed per submit.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STAGING_TRIM_PER_SUBMIT: u32 = 1;
/// Largest block or budget the model takes, so every cursor sum stays far from `u64::MAX`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STAGING_SIZE_LIMIT: u64 = 4_611_686_018_427_387_904;

/// No GPU work reads the block; it may be reopened or freed.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BLOCK_SPARE: u8 = 0;
/// Taking copies for the submit being recorded.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BLOCK_FILLING: u8 = 1;
/// Handed to a submit that may still read it.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BLOCK_SEALED: u8 = 2;
/// `StagingModel::current` when no block takes copies.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const NO_BLOCK: usize = usize::MAX;

/// One staging block's bookkeeping; the backend keeps its Vulkan buffer at the same index.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StagingBlockState {
    pub size: u64,
    /// Bytes cut from the block since it was opened.
    pub used: u64,
    pub state: u8,
    /// Timeline value of the submit a `SEALED` block waits on.
    pub stamp: u64,
    /// Submit count when the block last turned `SPARE` (for idle trimming).
    pub spare_at: i64,
}

/// A lane's staging blocks with their states, held and in-flight byte tallies.
#[derive(Debug)]
pub struct StagingModel {
    pub blocks: Vec<StagingBlockState>,
    /// Index of the block new copies are cut from, or `NO_BLOCK`.
    pub current: usize,
    /// Bytes of every block, against `budget`.
    pub held: u64,
    /// Bytes of the `SEALED` blocks.
    pub in_flight: u64,
    pub budget: u64,
}

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExStagingBlockState(StagingBlockState);

    #[verifier::external_type_specification]
    pub struct ExStagingModel(StagingModel);

    pub open spec fn block_wf(b: StagingBlockState) -> bool {
        b.size <= STAGING_SIZE_LIMIT
            && b.used <= b.size
            && (b.used % UPLOAD_ALIGN == 0 || b.used == b.size)
            && b.state <= BLOCK_SEALED
            && (b.state == BLOCK_SPARE ==> b.used == 0)
    }

    pub open spec fn staging_wf(m: &StagingModel) -> bool {
        (forall|i: int| 0 <= i < m.blocks.len() ==> block_wf(#[trigger] m.blocks[i]))
            && (m.current == NO_BLOCK
                || (m.current < m.blocks.len() && m.blocks[m.current as int].state == BLOCK_FILLING))
            && m.budget <= STAGING_SIZE_LIMIT
            && m.held <= m.budget
    }
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        staging_wf(&r),
        r.blocks.len() == 0,
        r.current == NO_BLOCK,
        r.in_flight == 0,
        r.held == 0,
        budget <= STAGING_SIZE_LIMIT ==> r.budget == budget,
))]
pub const fn new_staging_model(budget: u64) -> StagingModel {
    StagingModel {
        blocks: Vec::new(),
        current: NO_BLOCK,
        held: 0,
        in_flight: 0,
        budget: if budget > STAGING_SIZE_LIMIT { STAGING_SIZE_LIMIT } else { budget },
    }
}

impl StagingModel {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub const fn new(budget: u64) -> Self {
        new_staging_model(budget)
    }

    /// Cuts `len` bytes from the current block and returns their offset: the range starts past
    /// everything cut before, ends inside the block, and is `UPLOAD_ALIGN`-aligned. `None` (and no
    /// change) when no block is open or it lacks room; a `SEALED` block is never cut from.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            staging_wf(old(self)),
        ensures
            staging_wf(final(self)),
            final(self).blocks.len() == old(self).blocks.len(),
            final(self).current == old(self).current,
            final(self).held == old(self).held,
            final(self).in_flight == old(self).in_flight,
            forall|i: int| 0 <= i < old(self).blocks.len() && i != old(self).current as int
                ==> final(self).blocks[i] == old(self).blocks[i],
            r.is_none() ==> final(self).blocks@ == old(self).blocks@,
            r.is_some() ==> (
                len > 0
                    && old(self).current != NO_BLOCK
                    && old(self).blocks[old(self).current as int].state == BLOCK_FILLING
                    && final(self).blocks[old(self).current as int].state == BLOCK_FILLING
                    && r.unwrap() >= old(self).blocks[old(self).current as int].used
                    && r.unwrap() + len <= old(self).blocks[old(self).current as int].size
                    && final(self).blocks[old(self).current as int].used >= r.unwrap() + len
                    && r.unwrap() % UPLOAD_ALIGN == 0
            ),
    ))]
    pub fn place(&mut self, len: u64) -> Option<u64> {
        if len == 0 || self.current == NO_BLOCK || self.current >= self.blocks.len() {
            return None;
        }
        let c = self.current;
        let mut b = self.blocks[c];
        let at = b.used;
        if len > b.size - at {
            return None;
        }
        let end = at + len;
        let next = vk_align_upload_cursor(at, len);
        b.used = if next >= end && next <= b.size { next } else { b.size };
        self.blocks[c] = b;
        Some(at)
    }

    /// Reopens spare block `i` as the current block. `false` (and no change) unless it is `SPARE`.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            staging_wf(old(self)),
        ensures
            staging_wf(final(self)),
            final(self).blocks.len() == old(self).blocks.len(),
            final(self).held == old(self).held,
            final(self).in_flight == old(self).in_flight,
            r == (i < old(self).blocks.len() && old(self).blocks[i as int].state == BLOCK_SPARE),
            r ==> final(self).current == i && final(self).blocks[i as int].used == 0,
            forall|k: int| 0 <= k < old(self).blocks.len() && k != i as int
                ==> final(self).blocks[k] == old(self).blocks[k],
            !r ==> final(self).blocks@ == old(self).blocks@ && final(self).current == old(self).current,
    ))]
    pub fn open(&mut self, i: usize) -> bool {
        if i >= self.blocks.len() || self.blocks[i].state != BLOCK_SPARE {
            return false;
        }
        let mut b = self.blocks[i];
        b.state = BLOCK_FILLING;
        b.used = 0;
        self.blocks[i] = b;
        self.current = i;
        true
    }

    /// Adds a new block of `size` bytes as the current block, at the returned index. `None` (and
    /// no change) when it is empty, too large, or would take the lane past its budget.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            staging_wf(old(self)),
        ensures
            staging_wf(final(self)),
            final(self).in_flight == old(self).in_flight,
            r.is_none() ==> final(self).blocks@ == old(self).blocks@
                && final(self).held == old(self).held
                && final(self).current == old(self).current,
            r.is_some() ==> (
                r.unwrap() == old(self).blocks.len()
                    && final(self).blocks.len() == old(self).blocks.len() + 1
                    && final(self).current == r.unwrap()
                    && final(self).held == old(self).held + size
                    && final(self).blocks[r.unwrap() as int].size == size
                    && (forall|k: int| 0 <= k < old(self).blocks.len()
                        ==> final(self).blocks[k] == old(self).blocks[k])
            ),
    ))]
    pub fn add_block(&mut self, size: u64) -> Option<usize> {
        if size == 0 || size > STAGING_SIZE_LIMIT || size > self.budget - self.held {
            return None;
        }
        let i = self.blocks.len();
        self.blocks.push(StagingBlockState {
            size,
            used: 0,
            state: BLOCK_FILLING,
            stamp: 0,
            spare_at: 0,
        });
        self.held = self.held + size;
        self.current = i;
        Some(i)
    }

    /// Hands every `FILLING` block to the submit stamped `stamp`; no block stays open.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            staging_wf(old(self)),
        ensures
            staging_wf(final(self)),
            final(self).current == NO_BLOCK,
            final(self).held == old(self).held,
            final(self).in_flight >= old(self).in_flight,
            final(self).blocks.len() == old(self).blocks.len(),
            forall|i: int| 0 <= i < old(self).blocks.len() && old(self).blocks[i].state == BLOCK_FILLING
                ==> final(self).blocks[i].state == BLOCK_SEALED && final(self).blocks[i].stamp == stamp
                    && final(self).blocks[i].size == old(self).blocks[i].size,
            forall|i: int| 0 <= i < old(self).blocks.len() && old(self).blocks[i].state != BLOCK_FILLING
                ==> final(self).blocks[i] == old(self).blocks[i],
    ))]
    pub fn seal(&mut self, stamp: u64) {
        self.current = NO_BLOCK;
        let mut i: usize = 0;
        while i < self.blocks.len() {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    staging_wf(self),
                    self.current == NO_BLOCK,
                    self.held == old(self).held,
                    self.budget == old(self).budget,
                    self.in_flight >= old(self).in_flight,
                    self.blocks.len() == old(self).blocks.len(),
                    i <= self.blocks.len(),
                    forall|k: int| 0 <= k < i && old(self).blocks[k].state == BLOCK_FILLING
                        ==> self.blocks[k].state == BLOCK_SEALED && self.blocks[k].stamp == stamp
                            && self.blocks[k].size == old(self).blocks[k].size,
                    forall|k: int| 0 <= k < i && old(self).blocks[k].state != BLOCK_FILLING
                        ==> self.blocks[k] == old(self).blocks[k],
                    forall|k: int| i <= k < self.blocks.len() ==> self.blocks[k] == old(self).blocks[k],
                ]);
                verus_builtin::decreases(self.blocks.len() - i);
            });
            let mut b = self.blocks[i];
            if b.state == BLOCK_FILLING {
                b.state = BLOCK_SEALED;
                b.stamp = stamp;
                self.blocks[i] = b;
                self.in_flight = if self.in_flight > u64::MAX - b.size {
                    u64::MAX
                } else {
                    self.in_flight + b.size
                };
            }
            i += 1;
        }
    }

    /// Returns every `SEALED` block whose submit has completed (`stamp <= completed`) to `SPARE`,
    /// stamped idle-since `now`; returns how many. The in-flight tally only ever falls, never below 0.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            staging_wf(old(self)),
        ensures
            staging_wf(final(self)),
            final(self).current == old(self).current,
            final(self).held == old(self).held,
            final(self).in_flight <= old(self).in_flight,
            final(self).blocks.len() == old(self).blocks.len(),
            r as int <= old(self).blocks.len(),
            forall|i: int| 0 <= i < old(self).blocks.len() && old(self).blocks[i].state == BLOCK_SEALED
                && old(self).blocks[i].stamp <= completed
                ==> final(self).blocks[i].state == BLOCK_SPARE,
            forall|i: int| 0 <= i < old(self).blocks.len() && !(old(self).blocks[i].state == BLOCK_SEALED
                && old(self).blocks[i].stamp <= completed)
                ==> final(self).blocks[i] == old(self).blocks[i],
    ))]
    pub fn release(&mut self, completed: u64, now: i64) -> usize {
        let mut n: usize = 0;
        let mut i: usize = 0;
        while i < self.blocks.len() {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    staging_wf(self),
                    self.current == old(self).current,
                    self.held == old(self).held,
                    self.budget == old(self).budget,
                    self.in_flight <= old(self).in_flight,
                    self.blocks.len() == old(self).blocks.len(),
                    i <= self.blocks.len(),
                    n <= i,
                    forall|k: int| 0 <= k < i && old(self).blocks[k].state == BLOCK_SEALED
                        && old(self).blocks[k].stamp <= completed
                        ==> self.blocks[k].state == BLOCK_SPARE,
                    forall|k: int| 0 <= k < i && !(old(self).blocks[k].state == BLOCK_SEALED
                        && old(self).blocks[k].stamp <= completed)
                        ==> self.blocks[k] == old(self).blocks[k],
                    forall|k: int| i <= k < self.blocks.len() ==> self.blocks[k] == old(self).blocks[k],
                ]);
                verus_builtin::decreases(self.blocks.len() - i);
            });
            let mut b = self.blocks[i];
            if b.state == BLOCK_SEALED && b.stamp <= completed {
                b.state = BLOCK_SPARE;
                b.used = 0;
                b.spare_at = now;
                self.blocks[i] = b;
                self.in_flight = vk_async_inflight_bytes_sub(self.in_flight, b.size);
                n += 1;
            }
            i += 1;
        }
        n
    }

    /// Returns every `FILLING` block to `SPARE` (their submit was never handed to a queue).
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            staging_wf(old(self)),
        ensures
            staging_wf(final(self)),
            final(self).current == NO_BLOCK,
            final(self).held == old(self).held,
            final(self).in_flight == old(self).in_flight,
            final(self).blocks.len() == old(self).blocks.len(),
            forall|i: int| 0 <= i < old(self).blocks.len() && old(self).blocks[i].state != BLOCK_FILLING
                ==> final(self).blocks[i] == old(self).blocks[i],
            forall|i: int| 0 <= i < old(self).blocks.len() && old(self).blocks[i].state == BLOCK_FILLING
                ==> final(self).blocks[i].state == BLOCK_SPARE,
    ))]
    pub fn unwind(&mut self, now: i64) {
        self.current = NO_BLOCK;
        let mut i: usize = 0;
        while i < self.blocks.len() {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    staging_wf(self),
                    self.current == NO_BLOCK,
                    self.held == old(self).held,
                    self.budget == old(self).budget,
                    self.in_flight == old(self).in_flight,
                    self.blocks.len() == old(self).blocks.len(),
                    i <= self.blocks.len(),
                    forall|k: int| 0 <= k < i && old(self).blocks[k].state != BLOCK_FILLING
                        ==> self.blocks[k] == old(self).blocks[k],
                    forall|k: int| 0 <= k < i && old(self).blocks[k].state == BLOCK_FILLING
                        ==> self.blocks[k].state == BLOCK_SPARE,
                    forall|k: int| i <= k < self.blocks.len() ==> self.blocks[k] == old(self).blocks[k],
                ]);
                verus_builtin::decreases(self.blocks.len() - i);
            });
            let mut b = self.blocks[i];
            if b.state == BLOCK_FILLING {
                b.state = BLOCK_SPARE;
                b.used = 0;
                b.spare_at = now;
                self.blocks[i] = b;
            }
            i += 1;
        }
    }

    /// Drops spare block `i` from the model (the backend frees its buffer); later blocks shift down
    /// one index. `None` (and no change) unless it is `SPARE` -- a block a submit reads is never freed.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            staging_wf(old(self)),
        ensures
            staging_wf(final(self)),
            final(self).in_flight == old(self).in_flight,
            r.is_some() ==> (
                i < old(self).blocks.len()
                    && old(self).blocks[i as int].state == BLOCK_SPARE
                    && r.unwrap() == old(self).blocks[i as int]
                    && final(self).blocks@ == old(self).blocks@.remove(i as int)
            ),
            r.is_none() ==> final(self).blocks@ == old(self).blocks@
                && final(self).current == old(self).current
                && final(self).held == old(self).held,
    ))]
    pub fn remove(&mut self, i: usize) -> Option<StagingBlockState> {
        if i >= self.blocks.len() || self.blocks[i].state != BLOCK_SPARE {
            return None;
        }
        let b = self.blocks.remove(i);
        if self.current != NO_BLOCK && self.current > i {
            self.current = self.current - 1;
        }
        self.held = if self.held >= b.size { self.held - b.size } else { 0 };
        #[cfg(verus_keep_ghost)]
        proof! {
            assert forall|k: int| 0 <= k < self.blocks.len() implies block_wf(#[trigger] self.blocks[k]) by {
                if k < i as int {
                    assert(self.blocks[k] == old(self).blocks[k]);
                } else {
                    assert(self.blocks[k] == old(self).blocks[k + 1]);
                }
            }
            if self.current != NO_BLOCK {
                if (self.current as int) < (i as int) {
                    assert(self.blocks[self.current as int] == old(self).blocks[self.current as int]);
                } else {
                    assert(self.blocks[self.current as int] == old(self).blocks[self.current as int + 1]);
                }
            }
        }
        Some(b)
    }

    /// The spare block of at least `len` bytes that turned spare last (the warmest in cache).
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            staging_wf(self),
        ensures
            r.is_some() ==> r.unwrap() < self.blocks.len()
                && self.blocks[r.unwrap() as int].state == BLOCK_SPARE
                && self.blocks[r.unwrap() as int].size >= len,
    ))]
    pub fn newest_spare_fitting(&self, len: u64) -> Option<usize> {
        let mut best: Option<usize> = None;
        let mut i: usize = 0;
        while i < self.blocks.len() {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    i <= self.blocks.len(),
                    best.is_some() ==> best.unwrap() < self.blocks.len()
                        && self.blocks[best.unwrap() as int].state == BLOCK_SPARE
                        && self.blocks[best.unwrap() as int].size >= len,
                ]);
                verus_builtin::decreases(self.blocks.len() - i);
            });
            let b = self.blocks[i];
            if b.state == BLOCK_SPARE && b.size >= len {
                let take = match best {
                    Some(j) => self.blocks[j].spare_at <= b.spare_at,
                    None => true,
                };
                if take {
                    best = Some(i);
                }
            }
            i += 1;
        }
        best
    }

    /// The `SEALED` block of at least `len` bytes whose submit finishes first, with its stamp.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            staging_wf(self),
        ensures
            r.is_some() ==> r.unwrap().0 < self.blocks.len()
                && self.blocks[r.unwrap().0 as int].state == BLOCK_SEALED
                && self.blocks[r.unwrap().0 as int].size >= len
                && self.blocks[r.unwrap().0 as int].stamp == r.unwrap().1,
    ))]
    pub fn oldest_sealed_fitting(&self, len: u64) -> Option<(usize, u64)> {
        let mut best: Option<(usize, u64)> = None;
        let mut i: usize = 0;
        while i < self.blocks.len() {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    i <= self.blocks.len(),
                    best.is_some() ==> best.unwrap().0 < self.blocks.len()
                        && self.blocks[best.unwrap().0 as int].state == BLOCK_SEALED
                        && self.blocks[best.unwrap().0 as int].size >= len
                        && self.blocks[best.unwrap().0 as int].stamp == best.unwrap().1,
                ]);
                verus_builtin::decreases(self.blocks.len() - i);
            });
            let b = self.blocks[i];
            if b.state == BLOCK_SEALED && b.size >= len {
                let take = match best {
                    Some((_, s)) => b.stamp < s,
                    None => true,
                };
                if take {
                    best = Some((i, b.stamp));
                }
            }
            i += 1;
        }
        best
    }

    /// The spare block idle longest, to free when the budget is short.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            staging_wf(self),
        ensures
            r.is_some() ==> r.unwrap() < self.blocks.len()
                && self.blocks[r.unwrap() as int].state == BLOCK_SPARE,
    ))]
    pub fn oldest_spare(&self) -> Option<usize> {
        let mut best: Option<usize> = None;
        let mut i: usize = 0;
        while i < self.blocks.len() {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    i <= self.blocks.len(),
                    best.is_some() ==> best.unwrap() < self.blocks.len()
                        && self.blocks[best.unwrap() as int].state == BLOCK_SPARE,
                ]);
                verus_builtin::decreases(self.blocks.len() - i);
            });
            let b = self.blocks[i];
            if b.state == BLOCK_SPARE {
                let take = match best {
                    Some(j) => b.spare_at < self.blocks[j].spare_at,
                    None => true,
                };
                if take {
                    best = Some(i);
                }
            }
            i += 1;
        }
        best
    }

    /// A spare block idle for at least `STAGING_IDLE_SUBMITS` submits as of `now`.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            staging_wf(self),
        ensures
            r.is_some() ==> r.unwrap() < self.blocks.len()
                && self.blocks[r.unwrap() as int].state == BLOCK_SPARE,
    ))]
    pub fn idle_spare(&self, now: i64) -> Option<usize> {
        let mut i: usize = 0;
        while i < self.blocks.len() {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([i <= self.blocks.len()]);
                verus_builtin::decreases(self.blocks.len() - i);
            });
            let b = self.blocks[i];
            if b.state == BLOCK_SPARE && vk_staging_spare_idle(now, b.spare_at) {
                return Some(i);
            }
            i += 1;
        }
        None
    }

    /// A spare block idle for at least `STAGING_IDLE_SUBMITS` submits as of `now` whose size is not
    /// `keep_size`: what a trim may free while the lane keeps its one block of that size.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            staging_wf(self),
        ensures
            r.is_some() ==> r.unwrap() < self.blocks.len()
                && self.blocks[r.unwrap() as int].state == BLOCK_SPARE
                && self.blocks[r.unwrap() as int].size != keep_size,
    ))]
    pub fn idle_spare_except(&self, now: i64, keep_size: u64) -> Option<usize> {
        let mut i: usize = 0;
        while i < self.blocks.len() {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([i <= self.blocks.len()]);
                verus_builtin::decreases(self.blocks.len() - i);
            });
            let b = self.blocks[i];
            if b.state == BLOCK_SPARE && b.size != keep_size && vk_staging_spare_idle(now, b.spare_at) {
                return Some(i);
            }
            i += 1;
        }
        None
    }

    /// How many blocks, in any state, are `size` bytes.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            staging_wf(self),
        ensures
            r <= self.blocks.len(),
    ))]
    pub fn count_sized(&self, size: u64) -> usize {
        let mut n: usize = 0;
        let mut i: usize = 0;
        while i < self.blocks.len() {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([i <= self.blocks.len(), n <= i]);
                verus_builtin::decreases(self.blocks.len() - i);
            });
            let b = self.blocks[i];
            if b.size == size {
                n += 1;
            }
            i += 1;
        }
        n
    }

    /// Forgets every block, whatever its state (the backend frees their buffers): only once no
    /// submit can still read one, which the caller answers for. The budget stays.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            staging_wf(old(self)),
        ensures
            staging_wf(final(self)),
            final(self).blocks.len() == 0,
            final(self).current == NO_BLOCK,
            final(self).held == 0,
            final(self).in_flight == 0,
            final(self).budget == old(self).budget,
    ))]
    pub fn clear(&mut self) {
        self.blocks.clear();
        self.current = NO_BLOCK;
        self.held = 0;
        self.in_flight = 0;
    }

    /// Moves the budget to `budget`, held between what the blocks already hold and the size limit: a
    /// ring taken past its budget comes back under it only as its blocks are freed.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            staging_wf(old(self)),
        ensures
            staging_wf(final(self)),
            final(self).blocks@ == old(self).blocks@,
            final(self).current == old(self).current,
            final(self).held == old(self).held,
            final(self).in_flight == old(self).in_flight,
            final(self).budget >= old(self).held,
            old(self).held <= budget && budget <= STAGING_SIZE_LIMIT ==> final(self).budget == budget,
    ))]
    pub fn set_budget(&mut self, budget: u64) {
        let capped = if budget > STAGING_SIZE_LIMIT { STAGING_SIZE_LIMIT } else { budget };
        self.budget = if capped < self.held { self.held } else { capped };
    }

    /// Count and bytes of the blocks in `state` (bytes saturate).
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            staging_wf(self),
        ensures
            r.0 <= self.blocks.len(),
    ))]
    pub fn tally(&self, state: u8) -> (usize, u64) {
        let mut n: usize = 0;
        let mut bytes: u64 = 0;
        let mut i: usize = 0;
        while i < self.blocks.len() {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([i <= self.blocks.len(), n <= i]);
                verus_builtin::decreases(self.blocks.len() - i);
            });
            let b = self.blocks[i];
            if b.state == state {
                n += 1;
                bytes = if bytes > u64::MAX - b.size { u64::MAX } else { bytes + b.size };
            }
            i += 1;
        }
        (n, bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIB: u64 = 1 << 20;

    fn sealed_bytes(m: &StagingModel) -> u64 {
        m.tally(BLOCK_SEALED).1
    }

    #[test]
    fn cuts_are_aligned_disjoint_and_inside_the_block() {
        let mut m = StagingModel::new(STAGING_BUDGET_BYTES);
        assert_eq!(m.place(4), None);
        let b = m.add_block(STAGING_BLOCK_BYTES).unwrap();
        let a = m.place(5).unwrap();
        let c = m.place(16).unwrap();
        let d = m.place(1).unwrap();
        assert_eq!((a, c, d), (0, 16, 32));
        assert_eq!(m.blocks[b].used, 48);
        assert_eq!(m.place(0), None);
        assert_eq!(m.place(STAGING_BLOCK_BYTES), None);
        assert_eq!(m.blocks[b].used, 48);
    }

    #[test]
    fn an_unaligned_block_fills_to_its_end() {
        let mut m = StagingModel::new(STAGING_BUDGET_BYTES);
        m.add_block(40).unwrap();
        assert_eq!(m.place(30), Some(0));
        assert_eq!(m.blocks[0].used, 32);
        assert_eq!(m.place(8), Some(32));
        assert_eq!(m.blocks[0].used, 40);
        assert_eq!(m.place(1), None);
    }

    #[test]
    fn a_sealed_block_is_never_cut_from_until_released() {
        let mut m = StagingModel::new(STAGING_BUDGET_BYTES);
        m.add_block(STAGING_BLOCK_BYTES).unwrap();
        m.place(MIB).unwrap();
        m.seal(7);
        assert_eq!(m.current, NO_BLOCK);
        assert_eq!(m.place(16), None);
        assert!(!m.open(0));
        assert_eq!(m.remove(0), None);
        assert_eq!(m.in_flight, STAGING_BLOCK_BYTES);
        assert_eq!(m.oldest_sealed_fitting(MIB), Some((0, 7)));
        assert_eq!(m.release(6, 1), 0);
        assert_eq!(m.release(7, 2), 1);
        assert_eq!(m.in_flight, 0);
        assert_eq!(sealed_bytes(&m), 0);
        assert!(m.open(0));
        assert_eq!(m.place(16), Some(0));
    }

    #[test]
    fn budget_bounds_the_held_bytes() {
        let mut m = StagingModel::new(3 * STAGING_BLOCK_BYTES);
        assert!(m.add_block(STAGING_BLOCK_BYTES).is_some());
        assert!(m.add_block(2 * STAGING_BLOCK_BYTES).is_some());
        assert_eq!(m.add_block(1), None);
        m.seal(1);
        m.release(1, 0);
        assert_eq!(m.remove(0).map(|b| b.size), Some(STAGING_BLOCK_BYTES));
        assert_eq!(m.held, 2 * STAGING_BLOCK_BYTES);
        assert!(m.add_block(STAGING_BLOCK_BYTES).is_some());
    }

    #[test]
    fn a_raised_budget_takes_one_more_block_and_comes_back_as_blocks_are_freed() {
        let mut m = StagingModel::new(2 * STAGING_BLOCK_BYTES);
        m.add_block(2 * STAGING_BLOCK_BYTES).unwrap();
        // every byte of the budget is filling for the submit being recorded: nothing to wait out
        assert_eq!(m.place(2 * STAGING_BLOCK_BYTES), Some(0));
        assert_eq!(m.add_block(STAGING_BLOCK_BYTES), None);
        assert_eq!(m.oldest_sealed_fitting(16), None);
        m.set_budget(m.held + STAGING_BLOCK_BYTES);
        assert_eq!(m.add_block(STAGING_BLOCK_BYTES), Some(1));
        assert_eq!(m.place(16), Some(0));
        // the budget never drops under what is held
        m.set_budget(2 * STAGING_BLOCK_BYTES);
        assert_eq!((m.held, m.budget), (3 * STAGING_BLOCK_BYTES, 3 * STAGING_BLOCK_BYTES));
        m.seal(1);
        m.release(1, 0);
        assert_eq!(m.remove(1).map(|b| b.size), Some(STAGING_BLOCK_BYTES));
        m.set_budget(2 * STAGING_BLOCK_BYTES);
        assert_eq!((m.held, m.budget), (2 * STAGING_BLOCK_BYTES, 2 * STAGING_BLOCK_BYTES));
        m.set_budget(u64::MAX);
        assert_eq!(m.budget, STAGING_SIZE_LIMIT);
    }

    #[test]
    fn in_flight_tracks_the_sealed_blocks() {
        let mut m = StagingModel::new(STAGING_BUDGET_BYTES);
        m.add_block(STAGING_BLOCK_BYTES).unwrap();
        m.seal(1);
        m.add_block(2 * STAGING_BLOCK_BYTES).unwrap();
        m.seal(2);
        assert_eq!(m.in_flight, sealed_bytes(&m));
        m.release(1, 10);
        assert_eq!(m.in_flight, sealed_bytes(&m));
        m.release(2, 11);
        assert_eq!(m.in_flight, 0);
        assert_eq!(m.newest_spare_fitting(1), Some(1));
        assert_eq!(m.oldest_spare(), Some(0));
        assert_eq!(m.idle_spare(10 + 119), None);
        assert_eq!(m.idle_spare(10 + 120), Some(0));
    }

    #[test]
    fn the_trim_spares_the_kept_size_and_counts_it() {
        let mut m = StagingModel::new(STAGING_BUDGET_BYTES);
        m.add_block(STAGING_BLOCK_BYTES).unwrap();
        m.seal(1);
        m.add_block(2 * STAGING_BLOCK_BYTES).unwrap();
        m.seal(2);
        assert_eq!(m.count_sized(STAGING_BLOCK_BYTES), 1);
        assert_eq!(m.count_sized(2 * STAGING_BLOCK_BYTES), 1);
        assert_eq!(m.count_sized(1), 0);
        m.release(2, 10);
        // both are spare and idle: the plain search takes the first, the excepting one skips its size
        assert_eq!(m.idle_spare(10 + 120), Some(0));
        assert_eq!(m.idle_spare_except(10 + 120, STAGING_BLOCK_BYTES), Some(1));
        assert_eq!(m.idle_spare_except(10 + 120, 2 * STAGING_BLOCK_BYTES), Some(0));
        assert_eq!(m.idle_spare_except(10 + 119, STAGING_BLOCK_BYTES), None);
        m.remove(1).unwrap();
        assert_eq!(m.idle_spare_except(10 + 120, STAGING_BLOCK_BYTES), None);
    }

    #[test]
    fn clear_forgets_every_block_and_keeps_the_budget() {
        let mut m = StagingModel::new(3 * STAGING_BLOCK_BYTES);
        m.add_block(STAGING_BLOCK_BYTES).unwrap();
        m.seal(4);
        m.add_block(STAGING_BLOCK_BYTES).unwrap();
        m.clear();
        assert!(m.blocks.is_empty());
        assert_eq!((m.current, m.held, m.in_flight), (NO_BLOCK, 0, 0));
        assert_eq!(m.budget, 3 * STAGING_BLOCK_BYTES);
        assert_eq!(m.place(16), None);
        assert_eq!(m.add_block(3 * STAGING_BLOCK_BYTES), Some(0));
    }

    #[test]
    fn a_new_model_is_empty_at_compile_time() {
        const M: StagingModel = new_staging_model(STAGING_BUDGET_BYTES);
        assert!(M.blocks.is_empty());
        assert_eq!((M.current, M.held, M.in_flight, M.budget), (NO_BLOCK, 0, 0, STAGING_BUDGET_BYTES));
        assert_eq!(new_staging_model(u64::MAX).budget, STAGING_SIZE_LIMIT);
    }

    #[test]
    fn remove_keeps_the_current_index_on_its_block() {
        let mut m = StagingModel::new(STAGING_BUDGET_BYTES);
        m.add_block(STAGING_BLOCK_BYTES).unwrap();
        m.seal(1);
        m.release(1, 0);
        m.add_block(STAGING_BLOCK_BYTES).unwrap();
        assert_eq!(m.current, 1);
        m.remove(0).unwrap();
        assert_eq!(m.current, 0);
        assert_eq!(m.blocks[0].state, BLOCK_FILLING);
        m.unwind(3);
        assert_eq!(m.current, NO_BLOCK);
        assert_eq!(m.blocks[0].state, BLOCK_SPARE);
    }
}
