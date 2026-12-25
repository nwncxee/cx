//! A grid of world tiles that knows what lies in a frustum: [`UniformGridState`]'s chains, a box around everything each cell was
//! filed with, and the frustum's queries. The scene database files its objects in one, the draw seats their still parts in another
//! (`managed/Alloy/Scene/UniformGrid.cs`).

use alloc::vec;
use alloc::vec::Vec;

use super::uniform_grid::{CELL_NONE, GRID_CELLS, UniformGridState};
use crate::alloy::scene::area_grid_cell_i64;

/// One tile of an area a cell. The grid wraps, so any place has a cell.
pub const CELL_SIZE: f32 = crate::alloy::scene::AREA_GRID_CELL_SIZE;
/// Entries from which a query copies whole cells out of a packed list. Below it a walk of the chains is as fast.
pub const PACKED_FROM: usize = 2048;
/// Entries from which a cell that lies all inside is worth telling apart from one the frustum cuts.
const WHOLE_FROM: u32 = 4;

/// What is outside is where `normal . p + offset` is below zero.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Plane {
    pub normal: [f32; 3],
    pub offset: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Bounds {
    pub min: [f32; 3],
    pub max: [f32; 3],
}

/// Why an entry was filed nowhere: it is in no query, so what it stands for is not drawn.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    /// Its id is past what the grid was made for.
    PastEnd = 1,
    /// It moves, and the grid was made for none that do.
    NoMovers = 2,
}

/// What a grid holds.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    pub filed: i32,
    pub unboxed: i32,
    pub movers: i32,
    /// Cells with an entry.
    pub occupied: i32,
    /// Filings refused since the grid was made.
    pub refused: i32,
}

/// Where an entry was filed, and where its box is now.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Filing {
    /// Its cell, or below 0 for one that is in none.
    pub filed: i32,
    pub now: i32,
    /// Does the cell's box still cover the entry's?
    pub covered: u8,
}

/// A run of [`Packed::ids`], the entries of one cell.
#[derive(Clone, Copy)]
struct Run {
    cell: u32,
    start: u32,
    count: u32,
}

impl Run {
    /// Copies the run to `at` on. Where the next goes.
    fn copy(&self, ids: &[i32], into: &mut [i32], at: usize) -> usize {
        let from = &ids[self.start as usize..][..self.count as usize];
        into[at..at + from.len()].copy_from_slice(from);
        at + from.len()
    }
}

/// Every cell's entries behind one another, as they were at one state of the grid.
#[derive(Default)]
struct Packed {
    ids: Vec<i32>,
    runs: Vec<Run>,
    /// Runs the frustum cuts, of the query that is asked.
    cut: Vec<u32>,
    stands: bool,
}

pub struct BoxGrid {
    chains: UniformGridState,
    /// Around everything a cell was filed with since it was last empty.
    boxes: Vec<Bounds>,
    refused: i32,
    packed: Packed,
}

/// The cell a place falls in.
#[inline]
pub fn cell(x: f32, y: f32) -> i32 {
    // the floor, as .NET makes an int of it: no number is 0, and one past the end is the end
    let tile = |v: f32| {
        let at = v / CELL_SIZE;
        let whole = at as i32;
        i64::from(whole.saturating_sub((at < whole as f32).into()))
    };
    area_grid_cell_i64(tile(x), tile(y))
}

/// The side of `b` that `p` looks to, or away from, on one axis.
fn corner(p: &Plane, b: &Bounds, far: bool, slack: f32) -> f32 {
    let mut at = [0.0; 3];
    for k in 0..3 {
        at[k] = if (p.normal[k] >= 0.0) == far { b.max[k] + slack } else { b.min[k] - slack };
    }
    p.normal[0] * at[0] + p.normal[1] * at[1] + p.normal[2] * at[2] + p.offset
}

/// Does `b`, grown by `slack`, reach inside all of `planes`? A box or a plane of no number does.
pub fn reaches(planes: &[Plane; 6], b: &Bounds, slack: f32) -> bool {
    !planes.iter().any(|p| corner(p, b, true, slack) < 0.0)
}

/// Is all of `b` inside all of `planes`? One of no number is not.
fn encloses(planes: &[Plane; 6], b: &Bounds, slack: f32) -> bool {
    planes.iter().all(|p| corner(p, b, false, 0.0) >= 0.0) && slack >= 0.0
}

impl BoxGrid {
    pub fn new(capacity: usize, movers: bool) -> Self {
        Self {
            chains: UniformGridState::new(capacity, movers),
            boxes: vec![Bounds::default(); GRID_CELLS],
            refused: 0,
            packed: Packed::default(),
        }
    }

    pub fn counts(&self) -> Counts {
        let c = &self.chains;
        Counts {
            filed: c.filed as i32,
            unboxed: c.unboxed_n as i32,
            movers: c.mover_n as i32,
            occupied: c.occupied as i32,
            refused: self.refused,
        }
    }

    /// Nothing is filed any more.
    pub fn begin(&mut self) {
        self.packed.stands = false;
        self.chains.begin();
    }

    fn refuse(&mut self, why: Refused) -> Result<(), Refused> {
        self.refused = self.refused.saturating_add(1);
        Err(why)
    }

    /// Files `id` by its box, at the cell its least corner falls in.
    pub fn add(&mut self, id: i32, b: &Bounds) -> Result<(), Refused> {
        self.link(id, cell(b.min[0], b.min[1]), b)
    }

    /// Files `id` as one whose box nobody knows: every query answers it.
    pub fn add_unboxed(&mut self, id: i32) -> Result<(), Refused> {
        self.packed.stands = false;
        if self.chains.add_unboxed(id).status == 0 { Ok(()) } else { self.refuse(Refused::PastEnd) }
    }

    // Inlined, so the place stays in registers: handed over in memory it is written as three numbers and read back as one wide one,
    // which has to wait for the writes.
    /// Files `id` by its sphere, at the cell its centre falls in, or again where it was filed elsewhere. One that is not still is
    /// answered by every query, and so is one of no size.
    #[inline]
    pub fn file(&mut self, id: i32, centre: [f32; 3], radius: f32, still: bool) -> Result<(), Refused> {
        if !still {
            self.packed.stands = false;
            return match self.chains.file_mover(id).status {
                0 => Ok(()),
                1 => self.refuse(Refused::PastEnd),
                _ => self.refuse(Refused::NoMovers),
            };
        }
        if !(radius > 0.0) {
            return self.add_unboxed(id);
        }
        let b = Bounds { min: centre.map(|v| v - radius), max: centre.map(|v| v + radius) };
        self.link(id, cell(centre[0], centre[1]), &b)
    }

    #[inline]
    fn link(&mut self, id: i32, cell: i32, b: &Bounds) -> Result<(), Refused> {
        self.packed.stands = false;
        match self.chains.link(id, cell).status {
            0 => return self.refuse(Refused::PastEnd),
            2 => self.boxes[cell as usize] = *b,
            _ => {
                let u = &mut self.boxes[cell as usize];
                for k in 0..3 {
                    if b.min[k] < u.min[k] {
                        u.min[k] = b.min[k];
                    }
                    if b.max[k] > u.max[k] {
                        u.max[k] = b.max[k];
                    }
                }
            }
        }
        Ok(())
    }

    pub fn remove(&mut self, id: i32) {
        self.packed.stands = false;
        self.chains.remove(id);
    }

    /// Whether `id` is filed at all, in a cell or among those every query answers.
    pub fn has(&self, id: i32) -> bool {
        self.chains.cell_of(id) != CELL_NONE
    }

    pub fn filing(&self, id: i32, b: &Bounds) -> Filing {
        let (filed, now) = (self.chains.cell_of(id), cell(b.min[0], b.min[1]));
        let covered = self.boxes.get(filed as usize).is_some_and(|u| (0..3).all(|k| b.min[k] >= u.min[k] && b.max[k] <= u.max[k]));
        Filing { filed, now, covered: covered.into() }
    }

    /// Writes from `n` on every entry that no box or sphere bounds, then those of every cell that reaches inside `planes`; `slack`
    /// grows the cells, so one about to come into view is answered a frame early. As many as fit; where the next would go.
    pub fn query(&self, planes: &[Plane; 6], slack: f32, into: &mut [i32], n: usize) -> usize {
        if n >= into.len() {
            return n;
        }
        let mut n = self.chains.collect_always(into, n);
        for (c, b) in self.boxes.iter().enumerate() {
            if n >= into.len() {
                break;
            }
            if self.chains.head[c] >= 0 && reaches(planes, b, slack) {
                n = self.chains.collect_cell(c as i32, into, n);
            }
        }
        n
    }

    /// As [`Self::query`], in another order where many are filed and none moves: first every cell that lies all inside, whose
    /// entries need no test of their own. Answers where those end, then where the next would go.
    pub fn query_packed(&mut self, planes: &[Plane; 6], slack: f32, into: &mut [i32], n: usize) -> (usize, usize) {
        let (filed, unboxed) = (self.chains.filed, self.chains.unboxed_n);
        let fits = n.checked_add(filed).and_then(|n| n.checked_add(unboxed)).is_some_and(|n| n <= into.len());
        if filed < PACKED_FROM || self.chains.mover_n != 0 || !fits || !(self.packed.stands || self.pack()) {
            return (n, self.query(planes, slack, into, n));
        }
        let Packed { ids, runs, cut, .. } = &mut self.packed;
        let mut whole = n;
        cut.clear();
        for (j, run) in runs.iter().enumerate() {
            let b = &self.boxes[run.cell as usize];
            if !reaches(planes, b, slack) {
                continue;
            }
            if run.count < WHOLE_FROM || !encloses(planes, b, slack) {
                cut.push(j as u32);
            } else {
                whole = run.copy(ids, into, whole);
            }
        }
        let mut at = self.chains.collect_always(into, whole);
        for j in cut.iter() {
            at = runs[*j as usize].copy(ids, into, at);
        }
        (whole, at)
    }

    fn pack(&mut self) -> bool {
        let Self { chains, packed, .. } = self;
        packed.ids.resize(chains.cell_of.len(), 0);
        packed.runs.clear();
        packed.runs.reserve(GRID_CELLS);
        packed.cut.reserve(GRID_CELLS);
        let mut n = 0;
        for c in (0..GRID_CELLS).filter(|c| chains.head[*c] >= 0) {
            let start = n;
            n = chains.collect_cell(c as i32, &mut packed.ids, start);
            packed.runs.push(Run { cell: c as u32, start: start as u32, count: (n - start) as u32 });
        }
        packed.stands = n == chains.filed;
        packed.stands
    }
}

#[cfg(test)]
mod tests;
