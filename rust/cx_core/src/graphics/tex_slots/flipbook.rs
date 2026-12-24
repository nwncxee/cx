//! A texture whose `.txi` cuts it into cells and runs through them: which cell shows, by the engine's own step.

use super::shared::Cell;
use super::{TexSlots, slot_of};
use crate::alloy::assets::tables::tex_registry::txi_cycle_step;

/// The grid and its pace.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct FlipbookGrid {
    pub num_x: i32,
    pub num_y: i32,
    pub fps: f32,
}

pub(super) struct Flipbook {
    grid: FlipbookGrid,
    acc: f32,
    frame: i32,
}

/// A slot whose cell moved on: the image to write the cell into.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct FlipbookStep {
    pub slot: i32,
    pub name: u32,
    pub frame: i32,
}

impl TexSlots {
    /// The slot's image is one cell of a running grid. False when the image is not the one the slot wants.
    pub fn file_flipbook(&mut self, id: u32, revision: u32, grid: FlipbookGrid) -> bool {
        if !self.current(id, revision) {
            return false;
        }
        let i = slot_of(id);
        self.book.flipbooks[i] = Some(Flipbook { grid, acc: 0.0, frame: 0 });
        self.lent.flipbook[i].set(1);
        if !self.book.cycling.contains(&(i as i32)) {
            self.book.cycling.push(i as i32);
        }
        self.settle();
        true
    }

    pub(super) fn end_flipbook(&mut self, i: usize) {
        self.book.flipbooks[i] = None;
        self.lent.flipbook[i].set(0);
    }

    /// Steps the flipbooks below place `*at` by `dt` seconds until one shows another cell. A walk starts at
    /// [`Head::cycling`](super::shared::Head::cycling) and goes down; a slot nobody references stands still.
    pub fn next_flipbook(&mut self, at: &mut i32, dt: f32) -> Option<FlipbookStep> {
        while *at > 0 {
            *at -= 1;
            let k = *at as usize;
            let Some(&slot) = self.book.cycling.get(k) else { continue };
            let name = self.live_name(slot as usize);
            let Some(f) = &mut self.book.flipbooks[slot as usize] else {
                self.book.cycling.remove(k);
                self.settle();
                continue;
            };
            if name == 0 {
                continue;
            }
            let step = txi_cycle_step(f.acc, dt, f.grid.fps, f.frame, f.grid.num_x, f.grid.num_y);
            (f.acc, f.frame) = (step.next_acc, step.next_frame);
            if step.stepped != 0 {
                return Some(FlipbookStep { slot, name, frame: f.frame });
            }
        }
        None
    }

    /// Flipbooks that run now, and slot `i`'s cell and clock.
    pub fn flipbooks_running(&self) -> i32 {
        let runs = |i: &&i32| self.book.flipbooks[**i as usize].is_some() && self.live_name(**i as usize) != 0;
        self.book.cycling.iter().filter(runs).count() as i32
    }

    pub fn flipbook_at(&self, i: usize) -> Option<(i32, f32)> {
        self.book.flipbooks[i].as_ref().map(|f| (f.frame, f.acc))
    }
}
