//! Verus-verified animation run-queue block allocator, attach-chain cycle/depth guard,
//! and dirty-tail compose cursor (`managed/Alloy/Db/DbAnim.Runs.cs`, `DbXform.cs`, `DbXform.Attach.cs`).

extern crate alloc;

use alloc::vec;
use alloc::vec::Vec;

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_BLOCKS: usize = 65_536;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_RUNS: u8 = 8;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_ATTACH_SNAP: usize = 256;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ENTER_OK: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ENTER_CYCLE: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ENTER_DEEP: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ENTER_OOB: u8 = 3;

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InsertOutcome {
    pub ok: u8,
    pub overflowed: u8,
    pub insert_at: u8,
    pub old_n: u8,
    pub new_n: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
    pub block: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RemoveOutcome {
    pub ok: u8,
    pub old_n: u8,
    pub new_n: u8,
    pub _pad: u8,
    pub block: i32,
    pub freed_block: i32,
}

#[derive(Debug)]
pub struct RunBlockPool {
    pub block_of: Vec<i32>,
    pub run_n: Vec<u8>,
    pub free: Vec<u32>,
    pub block_high: usize,
    pub max_blocks: usize,
    pub max_runs: u8,
    pub no_block: u32,
    pub queue_full: u32,
}

#[derive(Debug)]
pub struct AttachGuard {
    pub in_snap: Vec<bool>,
    pub snap_depth: usize,
    pub max_depth: usize,
    pub cycles: u64,
    pub deeps: u64,
}

#[derive(Debug)]
pub struct DirtyCursor {
    pub dirty_up_to: i32,
    pub dirty_takes: i32,
    pub part_dirty_up_to: i32,
    pub part_dirty_takes: i32,
    pub part_clock: Vec<i64>,
}

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExInsertOutcome(InsertOutcome);

    #[verifier::external_type_specification]
    pub struct ExRemoveOutcome(RemoveOutcome);

    #[verifier::external_type_specification]
    pub struct ExRunBlockPool(RunBlockPool);

    #[verifier::external_type_specification]
    pub struct ExAttachGuard(AttachGuard);

    #[verifier::external_type_specification]
    pub struct ExDirtyCursor(DirtyCursor);

    pub open spec fn count_held(block_of: Seq<i32>, n: int) -> nat
        decreases n,
    {
        if n <= 0 {
            0nat
        } else {
            count_held(block_of, n - 1) + if block_of[n - 1] >= 0 { 1nat } else { 0nat }
        }
    }

    pub open spec fn free_u32_distinct(free: Seq<u32>) -> bool {
        forall|a: int, b: int|
            0 <= a < free.len() && 0 <= b < free.len() && a != b
                ==> free[a] != free[b]
    }

    pub open spec fn run_pool_wf(p: &RunBlockPool) -> bool {
        p.block_of.len() == p.run_n.len()
            && p.max_blocks > 0
            && p.max_blocks <= MAX_BLOCKS
            && p.max_runs > 0
            && p.max_runs <= MAX_RUNS
            && p.block_high <= p.max_blocks
            && (forall|i: int| 0 <= i < p.block_of.len() as int ==>
                (p.block_of[i] < 0 ==> (p.block_of[i] == -1 && p.run_n[i] == 0))
                    && (p.block_of[i] >= 0 ==> (
                        (p.block_of[i] as usize) < p.block_high
                            && p.run_n[i] <= p.max_runs
                    )))
            && (forall|i: int, j: int|
                0 <= i < p.block_of.len() as int
                    && 0 <= j < p.block_of.len() as int
                    && i != j
                    && p.block_of[i] >= 0
                    ==> p.block_of[i] != p.block_of[j])
            && free_u32_distinct(p.free@)
            && (forall|k: int| 0 <= k < p.free.len() as int ==>
                (p.free[k] as usize) < p.block_high
                    && (forall|i: int| 0 <= i < p.block_of.len() as int ==>
                        p.block_of[i] != p.free[k] as i32))
            && count_held(p.block_of@, p.block_of.len() as int) + p.free.len() as nat == p.block_high as nat
    }

    pub open spec fn count_bool(s: Seq<bool>, n: int) -> nat
        decreases n,
    {
        if n <= 0 {
            0nat
        } else {
            count_bool(s, n - 1) + if s[n - 1] { 1nat } else { 0nat }
        }
    }

    pub open spec fn attach_guard_wf(g: &AttachGuard) -> bool {
        g.snap_depth <= g.max_depth
            && g.snap_depth as nat == count_bool(g.in_snap@, g.in_snap.len() as int)
    }

    pub open spec fn dirty_cursor_wf(c: &DirtyCursor) -> bool {
        c.dirty_up_to >= 0 && c.part_dirty_up_to >= 0
    }

    proof fn lemma_count_held_zero(s: Seq<i32>, n: int)
        requires
            0 <= n <= s.len(),
            forall|k: int| 0 <= k < n ==> s[k] < 0,
        ensures
            count_held(s, n) == 0nat,
        decreases n,
    {
        if n > 0 {
            lemma_count_held_zero(s, n - 1);
        }
    }

    proof fn lemma_count_held_eq(a: Seq<i32>, b: Seq<i32>, n: int)
        requires
            0 <= n <= a.len(),
            n <= b.len(),
            forall|k: int| 0 <= k < n ==> a[k] == b[k],
        ensures
            count_held(a, n) == count_held(b, n),
        decreases n,
    {
        if n > 0 {
            lemma_count_held_eq(a, b, n - 1);
        }
    }

    proof fn lemma_count_held_set_nonneg(a: Seq<i32>, b: Seq<i32>, n: int, idx: int)
        requires
            0 <= idx < n <= a.len(),
            n <= b.len(),
            a[idx] < 0,
            b[idx] >= 0,
            forall|k: int| 0 <= k < n && k != idx ==> a[k] == b[k],
        ensures
            count_held(b, n) == count_held(a, n) + 1,
        decreases n,
    {
        if n - 1 == idx {
            lemma_count_held_eq(a, b, n - 1);
        } else {
            lemma_count_held_set_nonneg(a, b, n - 1, idx);
        }
    }

    proof fn lemma_count_held_set_neg(a: Seq<i32>, b: Seq<i32>, n: int, idx: int)
        requires
            0 <= idx < n <= a.len(),
            n <= b.len(),
            a[idx] >= 0,
            b[idx] < 0,
            forall|k: int| 0 <= k < n && k != idx ==> a[k] == b[k],
        ensures
            count_held(b, n) + 1 == count_held(a, n),
        decreases n,
    {
        if n - 1 == idx {
            lemma_count_held_eq(a, b, n - 1);
        } else {
            lemma_count_held_set_neg(a, b, n - 1, idx);
        }
    }

    proof fn lemma_count_bool_zero(s: Seq<bool>, n: int)
        requires
            0 <= n <= s.len(),
            forall|k: int| 0 <= k < n ==> !s[k],
        ensures
            count_bool(s, n) == 0nat,
        decreases n,
    {
        if n > 0 {
            lemma_count_bool_zero(s, n - 1);
        }
    }

    proof fn lemma_count_bool_eq(a: Seq<bool>, b: Seq<bool>, n: int)
        requires
            0 <= n <= a.len(),
            n <= b.len(),
            forall|k: int| 0 <= k < n ==> a[k] == b[k],
        ensures
            count_bool(a, n) == count_bool(b, n),
        decreases n,
    {
        if n > 0 {
            lemma_count_bool_eq(a, b, n - 1);
        }
    }

    proof fn lemma_count_bool_flip_true(a: Seq<bool>, b: Seq<bool>, n: int, idx: int)
        requires
            0 <= idx < n <= a.len(),
            n <= b.len(),
            !a[idx],
            b[idx],
            forall|k: int| 0 <= k < n && k != idx ==> a[k] == b[k],
        ensures
            count_bool(b, n) == count_bool(a, n) + 1,
        decreases n,
    {
        if n - 1 == idx {
            lemma_count_bool_eq(a, b, n - 1);
        } else {
            lemma_count_bool_flip_true(a, b, n - 1, idx);
        }
    }

    proof fn lemma_count_bool_flip_false(a: Seq<bool>, b: Seq<bool>, n: int, idx: int)
        requires
            0 <= idx < n <= a.len(),
            n <= b.len(),
            a[idx],
            !b[idx],
            forall|k: int| 0 <= k < n && k != idx ==> a[k] == b[k],
        ensures
            count_bool(b, n) + 1 == count_bool(a, n),
        decreases n,
    {
        if n - 1 == idx {
            lemma_count_bool_eq(a, b, n - 1);
        } else {
            lemma_count_bool_flip_false(a, b, n - 1, idx);
        }
    }
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        max_blocks > 0,
        max_blocks <= MAX_BLOCKS,
        max_runs > 0,
        max_runs <= MAX_RUNS,
    ensures
        run_pool_wf(&r),
        r.block_of.len() == max_objects,
        r.block_high == 0,
        r.free.len() == 0,
))]
pub fn new_run_block_pool(max_objects: usize, max_blocks: usize, max_runs: u8) -> RunBlockPool {
    let p = RunBlockPool {
        block_of: vec![-1i32; max_objects],
        run_n: vec![0u8; max_objects],
        free: Vec::new(),
        block_high: 0,
        max_blocks,
        max_runs,
        no_block: 0,
        queue_full: 0,
    };
    #[cfg(verus_keep_ghost)]
    proof! {
        lemma_count_held_zero(p.block_of@, p.block_of.len() as int);
    }
    p
}

impl RunBlockPool {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn new(max_objects: usize, max_blocks: usize, max_runs: u8) -> Self {
        let mb = if max_blocks == 0 {
            1
        } else if max_blocks > MAX_BLOCKS {
            MAX_BLOCKS
        } else {
            max_blocks
        };
        let mr = if max_runs == 0 {
            1
        } else if max_runs > MAX_RUNS {
            MAX_RUNS
        } else {
            max_runs
        };
        new_run_block_pool(max_objects, mb, mr)
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            run_pool_wf(self),
        ensures
            obj >= self.block_of.len() ==> r == -1,
            obj < self.block_of.len() ==> r == self.block_of[obj as int],
    ))]
    pub fn block_of(&self, obj: usize) -> i32 {
        if obj >= self.block_of.len() {
            -1
        } else {
            self.block_of[obj]
        }
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            run_pool_wf(self),
        ensures
            obj >= self.run_n.len() ==> r == 0,
            obj < self.run_n.len() ==> (r == self.run_n[obj as int] && r <= self.max_runs),
    ))]
    pub fn run_count(&self, obj: usize) -> u8 {
        if obj >= self.run_n.len() {
            0
        } else {
            self.run_n[obj]
        }
    }

    /// Take (or return the existing) run block for `obj`, or `-1` when all `max_blocks` are held.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            run_pool_wf(old(self)),
        ensures
            run_pool_wf(final(self)),
            r < 0 ==> (
                obj >= old(self).block_of.len()
                    || (old(self).block_of[obj as int] < 0
                        && old(self).free.len() == 0
                        && old(self).block_high == old(self).max_blocks)
            ),
            r >= 0 ==> (
                obj < final(self).block_of.len()
                    && final(self).block_of[obj as int] == r
                    && (r as usize) < final(self).block_high
                    && (r as usize) < final(self).max_blocks
            ),
    ))]
    pub fn take_block(&mut self, obj: usize) -> i32 {
        if obj >= self.block_of.len() {
            return -1;
        }
        let existing = self.block_of[obj];
        if existing >= 0 {
            return existing;
        }
        let b: i32;
        if let Some(reused) = self.free.pop() {
            b = reused as i32;
            self.block_of[obj] = b;
            self.run_n[obj] = 0;
            #[cfg(verus_keep_ghost)]
            proof! {
                lemma_count_held_set_nonneg(old(self).block_of@, self.block_of@, self.block_of.len() as int, obj as int);
                assert forall|k: int| 0 <= k < self.free.len() as int implies
                    (self.free[k] as usize) < self.block_high
                        && (forall|i: int| 0 <= i < self.block_of.len() as int ==>
                            self.block_of[i] != self.free[k] as i32)
                by {
                    assert(self.free[k] == old(self).free[k]);
                    assert(self.free[k] != reused);
                };
            }
            return b;
        }
        if self.block_high < self.max_blocks {
            b = self.block_high as i32;
            self.block_high += 1;
            self.block_of[obj] = b;
            self.run_n[obj] = 0;
            #[cfg(verus_keep_ghost)]
            proof! {
                lemma_count_held_set_nonneg(old(self).block_of@, self.block_of@, self.block_of.len() as int, obj as int);
            }
            return b;
        }
        self.no_block = self.no_block.saturating_add(1);
        -1
    }

    /// Release `obj`'s run block back to the LIFO free stack, returning the released block index or `-1`.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            run_pool_wf(old(self)),
        ensures
            run_pool_wf(final(self)),
            final(self).block_of.len() == old(self).block_of.len(),
            final(self).max_blocks == old(self).max_blocks,
            final(self).max_runs == old(self).max_runs,
            obj < final(self).block_of.len() ==> (final(self).block_of[obj as int] == -1 && final(self).run_n[obj as int] == 0),
            (obj < old(self).block_of.len() && old(self).block_of[obj as int] >= 0) ==> r == old(self).block_of[obj as int],
            r >= 0 ==> (
                obj < old(self).block_of.len()
                    && old(self).block_of[obj as int] == r
                    && (r as usize) < final(self).block_high
            ),
    ))]
    pub fn give_block(&mut self, obj: usize) -> i32 {
        if obj >= self.block_of.len() {
            return -1;
        }
        let b = self.block_of[obj];
        if b < 0 {
            self.run_n[obj] = 0;
            return -1;
        }
        self.block_of[obj] = -1;
        self.run_n[obj] = 0;
        self.free.push(b as u32);
        #[cfg(verus_keep_ghost)]
        proof! {
            lemma_count_held_set_neg(old(self).block_of@, self.block_of@, self.block_of.len() as int, obj as int);
            assert forall|i: int| 0 <= i < self.block_of.len() as int implies
                self.block_of[i] != b
            by {
                if i != obj as int {
                    assert(old(self).block_of[i] != b);
                }
            };
        }
        b
    }

    /// Open a run slot at position `k` for `obj`, dropping the oldest run if already at `max_runs`.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            run_pool_wf(old(self)),
        ensures
            run_pool_wf(final(self)),
            r.ok == 0 || r.ok == 1,
            r.ok == 1 ==> (
                obj < final(self).block_of.len()
                    && r.block >= 0
                    && (r.block as usize) < final(self).max_blocks
                    && r.block == final(self).block_of[obj as int]
                    && r.new_n == final(self).run_n[obj as int]
                    && r.old_n < final(self).max_runs
                    && r.new_n == r.old_n + 1
                    && r.insert_at <= r.old_n
            ),
    ))]
    pub fn insert(&mut self, obj: usize, k: usize) -> InsertOutcome {
        let block = self.take_block(obj);
        if block < 0 {
            return InsertOutcome {
                ok: 0,
                overflowed: 0,
                insert_at: 0,
                old_n: 0,
                new_n: 0,
                _pad0: 0,
                _pad1: 0,
                _pad2: 0,
                block: -1,
            };
        }
        let mut n = self.run_n[obj];
        let mut overflowed: u8 = 0;
        if n >= self.max_runs {
            self.queue_full = self.queue_full.saturating_add(1);
            n = self.max_runs - 1;
            overflowed = 1;
        }
        let insert_at: u8 = if k > (n as usize) { n } else { k as u8 };
        let new_n = n + 1;
        self.run_n[obj] = new_n;
        InsertOutcome {
            ok: 1,
            overflowed,
            insert_at,
            old_n: n,
            new_n,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
            block,
        }
    }

    /// Remove run `k` from `obj`, automatically returning its block to the free list when `new_n == 0`.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            run_pool_wf(old(self)),
        ensures
            run_pool_wf(final(self)),
            r.ok == 0 || r.ok == 1,
            r.ok == 1 ==> (
                obj < final(self).block_of.len()
                    && r.block >= 0
                    && (r.block as usize) < final(self).max_blocks
                    && r.old_n >= 1
                    && (k as u8) < r.old_n
                    && r.new_n + 1 == r.old_n
                    && r.new_n == final(self).run_n[obj as int]
                    && (r.new_n == 0 ==> (final(self).block_of[obj as int] == -1 && r.freed_block == r.block))
                    && (r.new_n > 0 ==> (final(self).block_of[obj as int] == r.block && r.freed_block == -1))
            ),
    ))]
    pub fn remove(&mut self, obj: usize, k: usize) -> RemoveOutcome {
        let none = RemoveOutcome {
            ok: 0,
            old_n: 0,
            new_n: 0,
            _pad: 0,
            block: -1,
            freed_block: -1,
        };
        if obj >= self.block_of.len() {
            return none;
        }
        let block = self.block_of[obj];
        let old_n = self.run_n[obj];
        if block < 0 || k >= (old_n as usize) {
            return none;
        }
        let new_n = old_n - 1;
        self.run_n[obj] = new_n;
        let freed_block = if new_n == 0 {
            self.give_block(obj)
        } else {
            -1
        };
        RemoveOutcome {
            ok: 1,
            old_n,
            new_n,
            _pad: 0,
            block,
            freed_block,
        }
    }
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        attach_guard_wf(&r),
        r.in_snap.len() == max_objects,
        r.snap_depth == 0,
))]
pub fn new_attach_guard(max_objects: usize, max_depth: usize) -> AttachGuard {
    let g = AttachGuard {
        in_snap: vec![false; max_objects],
        snap_depth: 0,
        max_depth,
        cycles: 0,
        deeps: 0,
    };
    #[cfg(verus_keep_ghost)]
    proof! {
        lemma_count_bool_zero(g.in_snap@, g.in_snap.len() as int);
    }
    g
}

impl AttachGuard {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn new(max_objects: usize, max_depth: usize) -> Self {
        new_attach_guard(max_objects, max_depth)
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            attach_guard_wf(old(self)),
        ensures
            attach_guard_wf(final(self)),
            r == ENTER_OK ==> (
                obj < final(self).in_snap.len()
                    && !old(self).in_snap[obj as int]
                    && final(self).in_snap[obj as int]
                    && final(self).snap_depth == old(self).snap_depth + 1
                    && final(self).snap_depth <= final(self).max_depth
            ),
            r != ENTER_OK ==> (
                final(self).snap_depth == old(self).snap_depth
                    && final(self).in_snap@ == old(self).in_snap@
            ),
    ))]
    pub fn enter(&mut self, obj: usize) -> u8 {
        if obj >= self.in_snap.len() {
            return ENTER_OOB;
        }
        if self.in_snap[obj] {
            self.cycles = self.cycles.saturating_add(1);
            return ENTER_CYCLE;
        }
        if self.snap_depth >= self.max_depth {
            self.deeps = self.deeps.saturating_add(1);
            return ENTER_DEEP;
        }
        self.in_snap[obj] = true;
        self.snap_depth += 1;
        #[cfg(verus_keep_ghost)]
        proof! {
            lemma_count_bool_flip_true(old(self).in_snap@, self.in_snap@, self.in_snap.len() as int, obj as int);
        }
        ENTER_OK
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            attach_guard_wf(old(self)),
        ensures
            attach_guard_wf(final(self)),
            obj < final(self).in_snap.len() ==> !final(self).in_snap[obj as int],
    ))]
    pub fn leave(&mut self, obj: usize) {
        if obj >= self.in_snap.len() || !self.in_snap[obj] {
            return;
        }
        self.in_snap[obj] = false;
        #[cfg(verus_keep_ghost)]
        proof! {
            lemma_count_bool_flip_false(old(self).in_snap@, self.in_snap@, self.in_snap.len() as int, obj as int);
        }
        self.snap_depth -= 1;
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            attach_guard_wf(self),
        ensures
            obj >= self.in_snap.len() ==> !r,
            obj < self.in_snap.len() ==> r == self.in_snap[obj as int],
    ))]
    pub fn is_in_snap(&self, obj: usize) -> bool {
        obj < self.in_snap.len() && self.in_snap[obj]
    }
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        dirty_cursor_wf(&r),
        r.part_clock.len() == max_objects,
))]
pub fn new_dirty_cursor(max_objects: usize) -> DirtyCursor {
    DirtyCursor {
        dirty_up_to: 0,
        dirty_takes: 0,
        part_dirty_up_to: 0,
        part_dirty_takes: 0,
        part_clock: vec![-1i64; max_objects],
    }
}

impl DirtyCursor {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn new(max_objects: usize) -> Self {
        new_dirty_cursor(max_objects)
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            dirty_cursor_wf(old(self)),
        ensures
            dirty_cursor_wf(final(self)),
            r >= 0,
            takes != old(self).dirty_takes ==> (r == 0 && final(self).dirty_takes == takes),
    ))]
    pub fn begin_obj_walk(&mut self, takes: i32) -> i32 {
        if takes != self.dirty_takes {
            self.dirty_takes = takes;
            self.dirty_up_to = 0;
        }
        self.dirty_up_to
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            dirty_cursor_wf(old(self)),
        ensures
            dirty_cursor_wf(final(self)),
            final(self).dirty_up_to == (if up_to < 0 { 0 } else { up_to }),
    ))]
    pub fn set_obj_up_to(&mut self, up_to: i32) {
        self.dirty_up_to = if up_to < 0 { 0 } else { up_to };
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            dirty_cursor_wf(old(self)),
        ensures
            dirty_cursor_wf(final(self)),
            r >= 0,
            takes != old(self).part_dirty_takes ==> (r == 0 && final(self).part_dirty_takes == takes),
    ))]
    pub fn begin_part_walk(&mut self, takes: i32) -> i32 {
        if takes != self.part_dirty_takes {
            self.part_dirty_takes = takes;
            self.part_dirty_up_to = 0;
        }
        self.part_dirty_up_to
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            dirty_cursor_wf(old(self)),
        ensures
            dirty_cursor_wf(final(self)),
            final(self).part_dirty_up_to == (if up_to < 0 { 0 } else { up_to }),
    ))]
    pub fn set_part_up_to(&mut self, up_to: i32) {
        self.part_dirty_up_to = if up_to < 0 { 0 } else { up_to };
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            dirty_cursor_wf(self),
        ensures
            obj >= self.part_clock.len() ==> !r,
            obj < self.part_clock.len() ==> r == (mark_at > self.part_clock[obj as int]),
    ))]
    pub fn part_is_newer(&self, obj: usize, mark_at: i64) -> bool {
        obj < self.part_clock.len() && mark_at > self.part_clock[obj]
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            dirty_cursor_wf(old(self)),
        ensures
            dirty_cursor_wf(final(self)),
            obj < final(self).part_clock.len() ==> final(self).part_clock[obj as int] == clock,
    ))]
    pub fn set_part_clock(&mut self, obj: usize, clock: i64) {
        if obj < self.part_clock.len() {
            self.part_clock[obj] = clock;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn block_allocation_isolation_and_lifo_reuse() {
        let mut p = RunBlockPool::new(16, 4, 8);
        assert_eq!(p.block_of(1), -1);
        let r1 = p.insert(1, 0);
        assert_eq!(r1.ok, 1);
        assert_eq!(r1.block, 0);
        assert_eq!(p.block_of(2), -1);

        let r2 = p.insert(2, 0);
        assert_eq!(r2.ok, 1);
        assert_eq!(r2.block, 1);

        let rem = p.remove(1, 0);
        assert_eq!(rem.ok, 1);
        assert_eq!(rem.new_n, 0);
        assert_eq!(rem.freed_block, 0);
        assert_eq!(p.block_of(1), -1);

        let r3 = p.insert(3, 0);
        assert_eq!(r3.ok, 1);
        assert_eq!(r3.block, 0);
        assert_ne!(r3.block, p.block_of(2));
    }

    #[test]
    fn queue_overflow_clamps_insert_position() {
        let mut p = RunBlockPool::new(4, 4, 4);
        for k in 0..4 {
            let r = p.insert(1, k);
            assert_eq!(r.ok, 1);
            assert_eq!(r.overflowed, 0);
        }
        let ov = p.insert(1, 4);
        assert_eq!(ov.ok, 1);
        assert_eq!(ov.overflowed, 1);
        assert_eq!(ov.insert_at, 3);
        assert_eq!(ov.new_n, 4);
        assert_eq!(p.queue_full, 1);
    }

    #[test]
    fn attach_guard_catches_cycles_and_depth() {
        let mut g = AttachGuard::new(8, 2);
        assert_eq!(g.enter(1), ENTER_OK);
        assert_eq!(g.enter(1), ENTER_CYCLE);
        assert_eq!(g.enter(2), ENTER_OK);
        assert_eq!(g.enter(3), ENTER_DEEP);
        assert_eq!(g.cycles, 1);
        assert_eq!(g.deeps, 1);
        g.leave(2);
        g.leave(1);
        assert_eq!(g.snap_depth, 0);
    }

    #[test]
    fn pool_scales_past_old_4096_limit() {
        let mut p = RunBlockPool::new(8192, MAX_BLOCKS, 8);
        for obj in 0..5000usize {
            let r = p.insert(obj, 0);
            assert_eq!(r.ok, 1);
            assert_eq!(r.block, obj as i32);
        }
        assert_eq!(p.block_high, 5000);
        for obj in 0..5000usize {
            let rem = p.remove(obj, 0);
            assert_eq!(rem.ok, 1);
            assert_eq!(rem.freed_block, obj as i32);
        }
        assert_eq!(p.free.len(), 5000);
    }
}
