//! Looks for a batch, or what is kept of a pass, that speaks of somebody who is gone: a share of the draws a frame, and of the parts
//! and objects that are watched, behind the frame's first pass. It counts and changes nothing. In a sound session every count is 0; one that is
//! not is a surface drawn from another mesh's place, one that is drawn for a part that is gone, or a pass kept for what was handed on.

use core::sync::atomic::Ordering::Relaxed;

use super::keep::Turn;
use super::{ARENA_FORMAT, Batches, Pass, flags};
use crate::alloy::db::recipes::SharedView;

/// Calls one walk takes.
pub const SHARES: usize = 256;

/// What is counted, in the order of [`NAMES`].
#[derive(Clone, Copy)]
enum Kind {
    Empty,
    Dead,
    Gone,
    Torn,
    Batch,
    Watch,
    Owner,
    Mask,
}

pub const KINDS: usize = 8;

/// What a report calls each count.
pub const NAMES: [&str; KINDS] = [
    "draws of empty seats",
    "draws of parts whose object is gone",
    "draws of a mesh nobody has",
    "draws from another mesh's place",
    "draws in a batch of another format",
    "kept parts in another's seat",
    "kept objects that are gone",
    "kept seats nobody watches",
];

#[derive(Default)]
pub(super) struct Audit {
    frame: i32,
    turn: usize,
    found: [i32; KINDS],
    last: [i32; KINDS],
    walks: i64,
}

fn share(n: usize, turn: usize) -> core::ops::Range<usize> {
    n * turn / SHARES..n * (turn + 1) / SHARES
}

impl Batches {
    /// Walks one share behind the first pass of a frame, and closes the walk after the last; answers the walks finished. A pass
    /// whose worker hung is none to look at.
    ///
    /// # Safety
    /// As [`Self::build`], for the pass that was just built; `recipes` is of the recipes the seats name.
    pub unsafe fn audit(&mut self, p: &Pass, recipes: &SharedView) -> i64 {
        // SAFETY: as said.
        let frame = unsafe { (*p.stage).frame };
        if frame != self.audit.frame {
            self.audit.frame = frame;
            // SAFETY: as said.
            unsafe { self.audit_share(p, recipes) };
        }
        self.audit.walks
    }

    /// Walks all of the pass at once, for a check, and closes the walk.
    ///
    /// # Safety
    /// As [`Self::audit`].
    pub unsafe fn audit_all(&mut self, p: &Pass, recipes: &SharedView) {
        (self.audit.turn, self.audit.found) = (0, [0; KINDS]);
        for _ in 0..SHARES {
            // SAFETY: as said.
            unsafe { self.audit_share(p, recipes) };
        }
    }

    unsafe fn audit_share(&mut self, p: &Pass, recipes: &SharedView) {
        if p.has(flags::HUNG) {
            return;
        }
        let turn = self.audit.turn;
        let mut found = [0; KINDS];
        let mut wrong = |kind: Kind, is: bool| found[kind as usize] += i32::from(is);
        for n in share(self.last.count, turn) {
            let (i, source) = (self.slot[n] as usize, self.source[n]);
            // SAFETY: a slot that was drawn is one of the tables, and a recipe is compared with how many there are.
            unsafe {
                let Some(part) = self.part_of(i) else {
                    wrong(Kind::Empty, true);
                    continue;
                };
                wrong(Kind::Dead, self.object_of(part).is_none());
                let recipe = (*self.seats.recipe.add(i)).load(Relaxed);
                let Some(recipe) = usize::try_from(recipe).ok().filter(|&r| r < self.seats.recipes.max(0) as usize) else { continue };
                let range = (*recipes.range.add(recipe)).load(Relaxed);
                let Some(runs) = self.runs(range) else {
                    wrong(Kind::Gone, source.index_count > 0);
                    continue;
                };
                let base = source.base_vertex as i32;
                let copy = self.chart.get(range as usize & (self.chart.len().max(1) - 1)).filter(|c| c.sig == runs.sig);
                let charted = || copy.and_then(|c| self.runs(c.range)).is_some_and(|c| c.base == base);
                wrong(Kind::Torn, runs.base != base && !charted());
                let format = (*self.arena).row(range as usize).format(range as u32) as i32;
                wrong(Kind::Batch, self.batch[source.batch as usize].vao != ARENA_FORMAT | format);
            }
        }
        if let Turn::Again(k) | Turn::Taking { kept: k, .. } = self.desk.turn {
            let k = &self.kept[k];
            let (watched, owners) = k.watched();
            for w in &watched[share(watched.len(), turn)] {
                // SAFETY: a slot that was routed is one of the tables.
                wrong(Kind::Watch, unsafe { (*self.seats.part.add(w.slot as usize)).load(Relaxed) } != w.part);
            }
            for o in &owners[share(owners.len(), turn)] {
                // SAFETY: the scene's table of objects.
                wrong(Kind::Owner, unsafe { !(*self.scene.db.objects).valid(o.id) });
            }
            if turn == 0 && !watched.is_empty() {
                wrong(Kind::Mask, k.seats() != watched.len());
            }
        }
        let a = &mut self.audit;
        a.found.iter_mut().zip(found).for_each(|(to, n)| *to += n);
        a.turn += 1;
        if a.turn == SHARES {
            (a.turn, a.walks) = (0, a.walks + 1);
            a.last = core::mem::take(&mut a.found);
        }
    }

    /// What the last finished walk found of the `k`th kind, and what that is called; `None` past the last.
    pub fn audited(&self, k: usize) -> Option<(&'static str, i32)> {
        Some((*NAMES.get(k)?, self.audit.last[k]))
    }
}
