//! What moved since a reader last asked: slots whose draw class may differ, and casters whose mask does.

use alloc::vec::Vec;

use super::shared::Cell;
use super::{TexSlots, slot_of};
use crate::graphics::tex_coverage::COV_OPAQUE;
use crate::graphics::tex_table::{MAX_SLOTS, make_tex_id};
use core::sync::atomic::Ordering;

/// Slots listed before the answer is "all of them".
const LISTED: usize = 256;

/// The slots whose coverage or `.txi` class words moved, each once.
pub(super) struct CoverageChanges {
    slots: Vec<i32>,
    noted: Vec<bool>,
    full: bool,
}

impl CoverageChanges {
    pub(super) fn new() -> Self {
        Self { slots: Vec::with_capacity(LISTED), noted: alloc::vec![false; MAX_SLOTS], full: false }
    }

    /// How many are listed, or -1 when there were too many to list.
    pub(super) fn pending(&self) -> i32 {
        if self.full { -1 } else { self.slots.len() as i32 }
    }

    pub(super) fn slots(&self) -> &[i32] {
        &self.slots
    }

    fn note(&mut self, i: usize) {
        if self.full || self.noted[i] && self.slots.len() < LISTED {
            return;
        }
        if self.slots.len() >= LISTED {
            self.clear();
            self.full = true;
            return;
        }
        self.noted[i] = true;
        self.slots.push(i as i32);
    }

    fn clear(&mut self) {
        for i in self.slots.drain(..) {
            self.noted[i as usize] = false;
        }
    }
}

impl TexSlots {
    /// Slot `i`'s class may differ. The columns were written before.
    pub(super) fn note_coverage(&mut self, i: usize) {
        let s = &self.lent.head.coverage_serial;
        s.store(s.get().wrapping_add(1), Ordering::Release);
        self.book.coverage.note(i);
    }

    /// The listed slots, up to `out`'s length, or -1 for all of them; either way the list starts over.
    pub fn take_coverage(&mut self, out: &mut [i32]) -> i32 {
        let c = &mut self.book.coverage;
        let n = if core::mem::take(&mut c.full) {
            -1
        } else {
            for (to, i) in out.iter_mut().zip(&c.slots) {
                *to = *i;
            }
            c.slots.len().min(out.len()) as i32
        };
        c.clear();
        self.settle();
        n
    }

    // ---- casters ----

    /// Slot `i` landed or failed: a caster that watches it masks with something else now.
    pub(super) fn mask_settled(&mut self, i: usize) {
        if self.lent.mask_watch[i].get() != 0 {
            self.lent.mask_watch[i].set(0);
            self.lent.head.mask_landed.set(1);
        }
    }

    fn note_stream(&mut self, id: u32) {
        let noted = &mut self.book.stream_noted[slot_of(id)];
        if id != 0 && *noted != id {
            *noted = id;
            self.book.stream.push(id);
        }
    }

    /// Whether the whole image's arrival reaches the watching casters: always for watch 2, else when it takes a
    /// preview's place or its alpha cuts.
    pub(super) fn stream_landed(&mut self, i: usize, id: u32, had_preview: bool, coverage: u8, env_map: bool) {
        let w = self.lent.stream_watch[i].get();
        self.lent.stream_watch[i].set(0);
        if w == 2 || w != 0 && (had_preview || coverage != COV_OPAQUE && !env_map) {
            self.note_stream(id);
        }
    }

    /// A preview keeps the watch: the whole image is still to come.
    pub(super) fn stream_preview(&mut self, i: usize, id: u32, coverage: u8) {
        let w = self.lent.stream_watch[i].get();
        if w == 2 || w != 0 && coverage != COV_OPAQUE {
            self.note_stream(id);
        }
    }

    /// Watch 2 hears of it without a preview too: what cast nothing while it loaded is drawn from now on.
    pub(super) fn stream_failed(&mut self, i: usize, had_preview: bool) {
        let id = make_tex_id(i, self.book.table.slot_gen[i]);
        let w = self.lent.stream_watch[i].get();
        self.lent.stream_watch[i].set(0);
        if w == 2 || w != 0 && had_preview {
            self.note_stream(id);
        }
    }

    /// The ids whose arrival moved a mask, up to `out`'s length, oldest first.
    pub fn take_stream(&mut self, out: &mut [u32]) -> usize {
        let n = out.len().min(self.book.stream.len());
        for (to, id) in out.iter_mut().zip(self.book.stream.drain(..n)) {
            self.book.stream_noted[slot_of(id)] = 0;
            *to = id;
        }
        self.settle();
        n
    }
}
