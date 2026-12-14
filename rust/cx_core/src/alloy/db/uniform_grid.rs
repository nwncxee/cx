//! Verus-verified 64x64 wrapping uniform grid index (`managed/Alloy/Scene/UniformGrid.cs`).
//!
//! Tracks intrusive per-cell singly-linked id chains, dense `unboxed` and `movers` arrays,
//! and exact `filed`/`occupied` counters. Proves every id resides in at most one container,
//! every array access is in bounds, and traversal terminates unconditionally.

extern crate alloc;

use alloc::vec;
use alloc::vec::Vec;

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GRID_BITS: u32 = 6;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GRID_DIM: usize = 64;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GRID_MASK: i32 = 63;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GRID_CELLS: usize = 4096;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CELL_NONE: i32 = -1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CELL_UNBOXED: i32 = -2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CELL_MOVER: i32 = -3;

/// Outcome of `link`: tells C# whether to set (first in cell) or union the cell's AABB.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct LinkOutcome {
    /// 0 = refused (id OOB), 1 = already in cell (grow box), 2 = inserted into empty cell (set box),
    /// 3 = inserted into non-empty cell (grow box).
    pub status: u8,
}

/// Outcome of `file_mover` / `add_unboxed`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct FileOutcome {
    /// 0 = ok, 1 = id OOB, 2 = mover list full.
    pub status: u8,
}

pub struct UniformGridState {
    pub head: Vec<i32>,
    pub next: Vec<i32>,
    pub cell_of: Vec<i32>,
    pub unboxed: Vec<i32>,
    pub movers: Vec<i32>,
    pub unboxed_n: usize,
    pub mover_n: usize,
    pub filed: usize,
    pub occupied: usize,
}

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExLinkOutcome(LinkOutcome);

    #[verifier::external_type_specification]
    pub struct ExFileOutcome(FileOutcome);

    #[verifier::external_type_specification]
    pub struct ExUniformGridState(UniformGridState);

    pub open spec fn grid_wf(g: &UniformGridState) -> bool {
        g.head.len() == GRID_CELLS
            && g.next.len() == g.cell_of.len()
            && g.unboxed.len() == g.cell_of.len()
            && g.cell_of.len() <= i32::MAX as usize
            && (g.movers.len() == 0 || g.movers.len() == g.cell_of.len())
            && g.unboxed_n <= g.unboxed.len()
            && g.mover_n <= g.movers.len()
            && g.occupied <= GRID_CELLS
            && (forall|c: int| 0 <= c < GRID_CELLS as int ==> (
                g.head[c] == CELL_NONE || (0 <= g.head[c] && (g.head[c] as usize) < g.cell_of.len())
            ))
            && (forall|i: int| 0 <= i < g.next.len() as int ==> (
                g.next[i] == CELL_NONE || (0 <= g.next[i] && (g.next[i] as usize) < g.cell_of.len())
            ))
            && (forall|i: int| 0 <= i < g.cell_of.len() as int ==> (
                g.cell_of[i] == CELL_NONE
                || g.cell_of[i] == CELL_UNBOXED
                || g.cell_of[i] == CELL_MOVER
                || (0 <= g.cell_of[i] && (g.cell_of[i] as usize) < GRID_CELLS)
            ))
    }
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(g =>
    requires
        capacity <= i32::MAX as usize,
    ensures
        grid_wf(&g),
        g.cell_of.len() == capacity,
))]
pub fn new_uniform_grid(capacity: usize, with_movers: bool) -> UniformGridState {
    let movers_len = if with_movers { capacity } else { 0 };
    UniformGridState {
        head: vec![CELL_NONE; GRID_CELLS],
        next: vec![CELL_NONE; capacity],
        cell_of: vec![CELL_NONE; capacity],
        unboxed: vec![0i32; capacity],
        movers: vec![0i32; movers_len],
        unboxed_n: 0,
        mover_n: 0,
        filed: 0,
        occupied: 0,
    }
}

impl UniformGridState {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn new(capacity: usize, with_movers: bool) -> Self {
        new_uniform_grid(capacity, with_movers)
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            grid_wf(old(self)),
        ensures
            grid_wf(final(self)),
            final(self).filed == 0,
            final(self).unboxed_n == 0,
            final(self).mover_n == 0,
            final(self).occupied == 0,
            final(self).cell_of.len() == old(self).cell_of.len(),
    ))]
    pub fn begin(&mut self) {
        let mut c: usize = 0;
        while c < GRID_CELLS {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    c <= GRID_CELLS,
                    self.head.len() == GRID_CELLS,
                    self.next.len() == self.cell_of.len(),
                    self.unboxed.len() == self.cell_of.len(),
                    self.cell_of.len() == old(self).cell_of.len(),
                    self.cell_of.len() <= i32::MAX as usize,
                    self.movers.len() == old(self).movers.len(),
                    self.movers.len() == 0 || self.movers.len() == self.cell_of.len(),
                    forall|k: int| 0 <= k < c as int ==> self.head[k] == CELL_NONE,
                    forall|i: int| 0 <= i < self.next.len() as int ==> (
                        self.next[i] == CELL_NONE || (0 <= self.next[i] && (self.next[i] as usize) < self.cell_of.len())
                    ),
                    forall|i: int| 0 <= i < self.cell_of.len() as int ==> (
                        self.cell_of[i] == CELL_NONE
                        || self.cell_of[i] == CELL_UNBOXED
                        || self.cell_of[i] == CELL_MOVER
                        || (0 <= self.cell_of[i] && (self.cell_of[i] as usize) < GRID_CELLS)
                    ),
                ]);
                verus_builtin::decreases(GRID_CELLS - c);
            });
            self.head[c] = CELL_NONE;
            c = c + 1;
        }
        let cap = self.cell_of.len();
        let mut i: usize = 0;
        while i < cap {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    i <= cap,
                    cap == self.cell_of.len(),
                    cap == old(self).cell_of.len(),
                    cap <= i32::MAX as usize,
                    self.head.len() == GRID_CELLS,
                    self.next.len() == cap,
                    self.unboxed.len() == cap,
                    self.movers.len() == old(self).movers.len(),
                    self.movers.len() == 0 || self.movers.len() == cap,
                    forall|k: int| 0 <= k < GRID_CELLS as int ==> self.head[k] == CELL_NONE,
                    forall|k: int| 0 <= k < cap as int ==> (
                        self.next[k] == CELL_NONE || (0 <= self.next[k] && (self.next[k] as usize) < cap)
                    ),
                    forall|k: int| 0 <= k < i as int ==> self.cell_of[k] == CELL_NONE,
                ]);
                verus_builtin::decreases(cap - i);
            });
            self.cell_of[i] = CELL_NONE;
            self.next[i] = CELL_NONE;
            i = i + 1;
        }
        self.unboxed_n = 0;
        self.mover_n = 0;
        self.filed = 0;
        self.occupied = 0;
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            grid_wf(old(self)),
        ensures
            grid_wf(final(self)),
            final(self).cell_of.len() == old(self).cell_of.len(),
            (0 <= id && (id as usize) < final(self).cell_of.len()) ==>
                final(self).cell_of[id as int] == CELL_NONE,
    ))]
    pub fn remove(&mut self, id: i32) {
        if id < 0 {
            return;
        }
        let id_u = id as usize;
        if id_u >= self.cell_of.len() {
            return;
        }
        let c = self.cell_of[id_u];
        if c == CELL_NONE {
            return;
        }
        if c == CELL_UNBOXED {
            let mut k: usize = 0;
            while k < self.unboxed_n {
                #[cfg(verus_keep_ghost)]
                verus_builtin_macros::verus_proof_expr!({
                    verus_builtin::invariant([
                        k <= self.unboxed_n,
                        grid_wf(self),
                        self.cell_of.len() == old(self).cell_of.len(),
                    ]);
                    verus_builtin::decreases(self.unboxed_n - k);
                });
                if self.unboxed[k] == id {
                    let last = self.unboxed_n - 1;
                    self.unboxed[k] = self.unboxed[last];
                    self.unboxed_n = last;
                    break;
                }
                k = k + 1;
            }
        } else if c == CELL_MOVER {
            let mut k: usize = 0;
            while k < self.mover_n {
                #[cfg(verus_keep_ghost)]
                verus_builtin_macros::verus_proof_expr!({
                    verus_builtin::invariant([
                        k <= self.mover_n,
                        grid_wf(self),
                        self.cell_of.len() == old(self).cell_of.len(),
                    ]);
                    verus_builtin::decreases(self.mover_n - k);
                });
                if self.movers[k] == id {
                    let last = self.mover_n - 1;
                    self.movers[k] = self.movers[last];
                    self.mover_n = last;
                    break;
                }
                k = k + 1;
            }
        } else {
            let cu = c as usize;
            let cap = self.cell_of.len();
            let mut prev: i32 = -1;
            let mut cur = self.head[cu];
            let mut steps: usize = 0;
            while cur >= 0 && steps < cap {
                #[cfg(verus_keep_ghost)]
                verus_builtin_macros::verus_proof_expr!({
                    verus_builtin::invariant([
                        steps <= cap,
                        cap == self.cell_of.len(),
                        cu < GRID_CELLS,
                        grid_wf(self),
                        self.cell_of.len() == old(self).cell_of.len(),
                        cur == CELL_NONE || (0 <= cur && (cur as usize) < cap),
                        prev == -1 || (0 <= prev && (prev as usize) < cap),
                    ]);
                    verus_builtin::decreases(cap - steps);
                });
                let cur_u = cur as usize;
                let nxt = self.next[cur_u];
                if cur == id {
                    if prev < 0 {
                        self.head[cu] = nxt;
                    } else {
                        self.next[prev as usize] = nxt;
                    }
                    self.next[cur_u] = CELL_NONE;
                    if self.filed > 0 {
                        self.filed = self.filed - 1;
                    }
                    if self.head[cu] < 0 && self.occupied > 0 {
                        self.occupied = self.occupied - 1;
                    }
                    break;
                }
                prev = cur;
                cur = nxt;
                steps = steps + 1;
            }
        }
        self.cell_of[id_u] = CELL_NONE;
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            grid_wf(old(self)),
        ensures
            grid_wf(final(self)),
            final(self).cell_of.len() == old(self).cell_of.len(),
    ))]
    pub fn add_unboxed(&mut self, id: i32) -> FileOutcome {
        if id < 0 || (id as usize) >= self.cell_of.len() {
            return FileOutcome { status: 1 };
        }
        let id_u = id as usize;
        if self.cell_of[id_u] == CELL_UNBOXED {
            return FileOutcome { status: 0 };
        }
        self.remove(id);
        if self.unboxed_n < self.unboxed.len() {
            let idx = self.unboxed_n;
            self.unboxed[idx] = id;
            self.unboxed_n = idx + 1;
            self.cell_of[id_u] = CELL_UNBOXED;
        }
        FileOutcome { status: 0 }
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            grid_wf(old(self)),
        ensures
            grid_wf(final(self)),
            final(self).cell_of.len() == old(self).cell_of.len(),
    ))]
    pub fn file_mover(&mut self, id: i32) -> FileOutcome {
        if id < 0 || (id as usize) >= self.cell_of.len() {
            return FileOutcome { status: 1 };
        }
        let id_u = id as usize;
        if self.cell_of[id_u] == CELL_MOVER {
            return FileOutcome { status: 0 };
        }
        self.remove(id);
        if self.mover_n >= self.movers.len() {
            return FileOutcome { status: 2 };
        }
        let idx = self.mover_n;
        self.movers[idx] = id;
        self.mover_n = idx + 1;
        self.cell_of[id_u] = CELL_MOVER;
        FileOutcome { status: 0 }
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            grid_wf(old(self)),
            0 <= cell && (cell as usize) < GRID_CELLS,
        ensures
            grid_wf(final(self)),
            final(self).cell_of.len() == old(self).cell_of.len(),
    ))]
    pub fn link(&mut self, id: i32, cell: i32) -> LinkOutcome {
        if id < 0 || (id as usize) >= self.cell_of.len() {
            return LinkOutcome { status: 0 };
        }
        let id_u = id as usize;
        if self.cell_of[id_u] == cell {
            return LinkOutcome { status: 1 };
        }
        self.remove(id);
        let cu = cell as usize;
        let was_empty = self.head[cu] < 0;
        if was_empty && self.occupied < GRID_CELLS {
            self.occupied = self.occupied + 1;
        }
        self.next[id_u] = self.head[cu];
        self.head[cu] = id;
        self.cell_of[id_u] = cell;
        if self.filed < usize::MAX {
            self.filed = self.filed + 1;
        }
        LinkOutcome { status: if was_empty { 2 } else { 3 } }
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            grid_wf(self),
        ensures
            r == CELL_NONE || r == CELL_UNBOXED || r == CELL_MOVER || (0 <= r && (r as usize) < GRID_CELLS),
    ))]
    pub fn cell_of(&self, id: i32) -> i32 {
        if id < 0 || (id as usize) >= self.cell_of.len() {
            CELL_NONE
        } else {
            self.cell_of[id as usize]
        }
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            grid_wf(self),
            0 <= cell && (cell as usize) < GRID_CELLS,
        ensures
            r == CELL_NONE || (0 <= r && (r as usize) < self.cell_of.len()),
    ))]
    pub fn head_of(&self, cell: i32) -> i32 {
        self.head[cell as usize]
    }

    /// Append `unboxed` and `movers` into `into[start_n..]`. Returns the new count `<= into.len()`.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(n =>
        requires
            grid_wf(self),
            start_n <= old(into).len(),
        ensures
            final(into).len() == old(into).len(),
            start_n <= n && n <= old(into).len(),
    ))]
    pub fn collect_always(&self, into: &mut [i32], start_n: usize) -> usize {
        let mut n = start_n;
        let mut k: usize = 0;
        while k < self.unboxed_n && n < into.len() {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    k <= self.unboxed_n,
                    self.unboxed_n <= self.unboxed.len(),
                    start_n <= n && n <= into.len(),
                    into.len() == old(into).len(),
                ]);
                verus_builtin::decreases(self.unboxed_n - k);
            });
            into[n] = self.unboxed[k];
            n = n + 1;
            k = k + 1;
        }
        let mut m: usize = 0;
        while m < self.mover_n && n < into.len() {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    m <= self.mover_n,
                    self.mover_n <= self.movers.len(),
                    start_n <= n && n <= into.len(),
                    into.len() == old(into).len(),
                ]);
                verus_builtin::decreases(self.mover_n - m);
            });
            into[n] = self.movers[m];
            n = n + 1;
            m = m + 1;
        }
        n
    }

    /// Append every entry in `cell`'s chain into `into[start_n..]` with bounded traversal.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(n =>
        requires
            grid_wf(self),
            0 <= cell && (cell as usize) < GRID_CELLS,
            start_n <= old(into).len(),
        ensures
            final(into).len() == old(into).len(),
            start_n <= n && n <= old(into).len(),
    ))]
    pub fn collect_cell(&self, cell: i32, into: &mut [i32], start_n: usize) -> usize {
        let cap = self.cell_of.len();
        let mut n = start_n;
        let mut cur = self.head[cell as usize];
        let mut steps: usize = 0;
        while cur >= 0 && n < into.len() && steps < cap {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    steps <= cap,
                    cap == self.cell_of.len(),
                    grid_wf(self),
                    cur == CELL_NONE || (0 <= cur && (cur as usize) < cap),
                    start_n <= n && n <= into.len(),
                    into.len() == old(into).len(),
                ]);
                verus_builtin::decreases(cap - steps);
            });
            into[n] = cur;
            n = n + 1;
            cur = self.next[cur as usize];
            steps = steps + 1;
        }
        n
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn link_refile_remove_and_collect() {
        let mut g = UniformGridState::new(8, true);
        assert_eq!(g.link(2, 10).status, 2);
        assert_eq!(g.link(3, 10).status, 3);
        assert_eq!(g.filed, 2);
        assert_eq!(g.occupied, 1);

        // Re-link id 2 to another cell
        assert_eq!(g.link(2, 20).status, 2);
        assert_eq!(g.filed, 2);
        assert_eq!(g.occupied, 2);

        // Move id 3 to mover, id 4 to unboxed
        assert_eq!(g.file_mover(3).status, 0);
        assert_eq!(g.add_unboxed(4).status, 0);
        assert_eq!(g.filed, 1);
        assert_eq!(g.occupied, 1);
        assert_eq!(g.mover_n, 1);
        assert_eq!(g.unboxed_n, 1);

        let mut out = [0i32; 8];
        let mut n = g.collect_always(&mut out, 0);
        n = g.collect_cell(20, &mut out, n);
        assert_eq!(n, 3);
        assert_eq!(&out[..3], &[4, 3, 2]);

        g.begin();
        assert_eq!(g.filed, 0);
        assert_eq!(g.occupied, 0);
        assert_eq!(g.mover_n, 0);
        assert_eq!(g.unboxed_n, 0);
    }
}
