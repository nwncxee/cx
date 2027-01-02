//! The matrices of cloth that swings by joints. It has two or three, seldom more than sixteen, and a palette is 64: so a slot is cut into cells of a power
//! of two, and a part has one of them.

use alloc::vec::Vec;

use super::Hung;
use crate::alloy::db::anim::{dangly_cell_class, dangly_cell_for, dangly_page_cell_count, dangly_page_cell_offset};
use crate::alloy::db::skins::{BONES, OWNER};
use crate::alloy::db::steps::World;
use crate::alloy::db::transforms::{Mat, Rows};

/// 1, 2, 4 and so on to 64, the first of which nobody takes.
pub const KINDS: usize = 7;

const ONE: Mat = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];

/// A part's own run of matrices: the first of them among all there are, and how many.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Cell {
    pub at: i32,
    pub n: i32,
}

pub struct Cells {
    /// Those nobody has, by their size.
    free: [Vec<i32>; KINDS],
    /// The slots that were cut.
    pub pages: Vec<i32>,
    pub live: i32,
    pub high: i32,
    /// See [`super::View::reaches`].
    pub reach: Rows<f32>,
}

/// The `n` matrices from `at` on, where they are solved; fewer at the end of a slot, none when there is no room for it.
pub fn matrices<'a>(w: &'a World, at: i32, n: i32) -> &'a mut [Mat] {
    let (Ok(at), Ok(n)) = (usize::try_from(at), usize::try_from(n)) else { return &mut [] };
    if n == 0 {
        return &mut [];
    }
    let off = at % BONES;
    w.poses().solve(at / BONES).map_or(&mut [], |p| &mut p.as_matrices()[off..(off + n).min(BONES)])
}

impl Cells {
    pub fn new(parts: usize) -> Self {
        Self { free: Default::default(), pages: Vec::new(), live: 0, high: 0, reach: Rows::new(parts) }
    }

    /// How many lie free, by their size.
    pub fn spare(&self) -> [i32; KINDS] {
        core::array::from_fn(|k| self.free[k].len() as i32)
    }

    /// The first matrix of a cell for `bones`. What a part has already it keeps when it is as large. `None` when the joints are more than a palette has,
    /// or there is no slot to be had: `quiet` says whether one may be taken.
    pub fn take(&mut self, w: &World, p: usize, h: &mut Hung, bones: usize, reach: f32, quiet: bool) -> Option<i32> {
        let size = dangly_cell_for(i32::try_from(bones).unwrap_or(0));
        if size == 0 {
            return None;
        }
        if h.cell.n == size as i32 {
            self.reach[p] = reach;
            return Some(h.cell.at);
        }
        self.give(w, p, h);
        let free = &mut self.free[dangly_cell_class(size).min(KINDS - 1)];
        if free.is_empty() {
            let slot = if quiet { w.poses().take(OWNER)? as i32 } else { return None };
            self.pages.push(slot);
            // (the first of them is taken first)
            free.extend((0..dangly_page_cell_count(size)).rev().map(|k| dangly_page_cell_offset(slot, size, k)));
        }
        let &at = free.last()?;
        let to = matrices(w, at, size as i32);
        if to.len() != size {
            return None;
        }
        // whoever had it before left his own, and a bone that no joint moves rests
        to.fill(ONE);
        free.pop();
        h.cell = Cell { at, n: size as i32 };
        self.reach[p] = reach;
        self.live += 1;
        self.high = self.high.max(self.live);
        Some(at)
    }

    /// The cell of part `p` is for the next. Its slot stays taken: the shadows compare what lies in it with what they drew last.
    pub fn give(&mut self, w: &World, p: usize, h: &mut Hung) {
        if h.cell.n == 0 {
            return;
        }
        self.free[dangly_cell_class(h.cell.n as usize).min(KINDS - 1)].push(h.cell.at);
        h.cell = Cell::default();
        self.reach[p] = 0.0;
        self.live -= 1;
        w.put_bone_base(p, -1);
    }

    /// Every slot goes back; nobody may have a cell any more.
    pub fn lose(&mut self, w: &World) {
        for slot in self.pages.drain(..) {
            if let Ok(slot) = usize::try_from(slot)
                && w.poses().owner_of(slot) == OWNER
            {
                w.poses().give(slot);
            }
        }
        self.free.iter_mut().for_each(Vec::clear);
        (self.live, self.high) = (0, 0);
    }
}
