//! The textures that move: one whose `.txi` cuts it into cells and runs through them, by the engine's own step, and one
//! that ripples. The slot owns the picture; a step hands out its address, to be worked on without the registry's lock by the
//! one thread that also empties slots, before it does so again.

use super::shared::Cell;
use super::{TexSlots, slot_of};
use crate::alloy::assets::tables::tex_registry::txi_cycle_step;
use crate::graphics::tex_motion::{Held, Ripple, Sheet};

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
    sheet: Held<Sheet>,
}

/// A slot whose cell moved on: the image to write the cell into, and the sheet it is cut from.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct FlipbookStep {
    pub sheet: *mut Sheet,
    pub slot: i32,
    pub name: u32,
    pub frame: i32,
}

/// A ripple whose clock ticked: what it owes, and the image a warp goes into.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct RippleDue {
    pub ripple: *mut Ripple,
    pub slot: i32,
    pub name: u32,
    pub wave: i32,
    pub warp: i32,
}

impl TexSlots {
    /// The slot's image is one cell of a running grid. False when the image is not the one the slot wants, and the sheet
    /// goes with it.
    pub fn file_flipbook(&mut self, id: u32, revision: u32, grid: FlipbookGrid, sheet: Held<Sheet>) -> bool {
        if !self.current(id, revision) {
            return false;
        }
        let i = slot_of(id);
        self.book.flipbooks[i] = Some(Flipbook { grid, acc: 0.0, frame: 0, sheet });
        self.lent.flipbook[i].set(1);
        if !self.book.cycling.contains(&(i as i32)) {
            self.book.cycling.push(i as i32);
        }
        self.settle();
        true
    }

    /// The slot's image ripples. False as [`file_flipbook`](Self::file_flipbook) says.
    pub fn file_ripple(&mut self, id: u32, revision: u32, ripple: Held<Ripple>) -> bool {
        if !self.current(id, revision) {
            return false;
        }
        let i = slot_of(id);
        self.book.ripples[i] = Some(ripple);
        self.lent.ripple[i].set(1);
        if !self.book.rippling.contains(&(i as i32)) {
            self.book.rippling.push(i as i32);
        }
        true
    }

    pub(super) fn end_motion(&mut self, i: usize) {
        self.book.flipbooks[i] = None;
        self.book.ripples[i] = None;
        self.lent.flipbook[i].set(0);
        self.lent.ripple[i].set(0);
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
                return Some(FlipbookStep { sheet: f.sheet.at(), slot, name, frame: f.frame });
            }
        }
        None
    }

    /// Slots that may ripple, where a walk of [`next_ripple`](Self::next_ripple) starts.
    pub fn rippling(&self) -> i32 {
        self.book.rippling.len() as i32
    }

    /// Moves the clocks of the ripples below place `*at` on by `dt` seconds until one owes something. A slot nobody
    /// references stands still.
    pub fn next_ripple(&mut self, at: &mut i32, dt: f32) -> Option<RippleDue> {
        while *at > 0 {
            *at -= 1;
            let k = *at as usize;
            let Some(&slot) = self.book.rippling.get(k) else { continue };
            let Some(held) = &self.book.ripples[slot as usize] else {
                self.book.rippling.remove(k);
                continue;
            };
            let ripple = held.at();
            let name = self.live_name(slot as usize);
            if name == 0 {
                continue;
            }
            // SAFETY: the slot owns it, and the thread that steps ripples is the one in this call.
            let due = unsafe { (*ripple).tick(dt) };
            if due.wave || due.warp {
                return Some(RippleDue { ripple, slot, name, wave: due.wave.into(), warp: due.warp.into() });
            }
        }
        None
    }

    /// Ripples that run now, and slot `i`'s.
    pub fn ripples_running(&self) -> i32 {
        let runs = |i: &&i32| self.book.ripples[**i as usize].is_some() && self.live_name(**i as usize) != 0;
        self.book.rippling.iter().filter(runs).count() as i32
    }

    pub fn ripple_at(&self, i: usize) -> *mut Ripple {
        self.book.ripples[i].as_ref().map_or(core::ptr::null_mut(), Held::at)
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
