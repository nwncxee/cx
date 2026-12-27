//! Looks for a batch, or what is kept of a pass, that speaks of somebody who is gone: a share of the draws a frame, and of the parts
//! and objects that are watched, behind one of the frame's kept passes, which take turns. It counts and changes nothing. In a sound
//! session every count is 0; one that is not is a surface drawn from another mesh's place, one that is drawn for a part that is gone, or a
//! pass kept for what was handed on.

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

/// How far the walk through one kept pass is.
#[derive(Clone, Copy, Default)]
struct Walk {
    turn: usize,
    found: [i32; KINDS],
    last: [i32; KINDS],
}

#[derive(Default)]
pub(super) struct Audit {
    frame: i32,
    walk: [Walk; 2],
    /// The kept pass whose share is due in this frame.
    due: usize,
    /// A second pass was kept in this frame.
    second: bool,
    walks: i64,
}

#[cfg(test)]
impl Audit {
    pub(super) fn walks(&self) -> i64 {
        self.walks
    }
}

fn share(n: usize, turn: usize) -> core::ops::Range<usize> {
    n * turn / SHARES..n * (turn + 1) / SHARES
}

impl Batches {
    /// Walks one share a frame, behind the pass whose turn it is, and closes the walk through that one after its last; answers the walks
    /// finished. The second has a turn when the frame before had one. A pass whose worker hung is none to look at, and neither is one that
    /// is not kept.
    ///
    /// # Safety
    /// As [`Self::build`], for the pass that was just built; `recipes` is of the recipes the seats name.
    pub unsafe fn audit(&mut self, p: &Pass, recipes: &SharedView) -> i64 {
        // SAFETY: as said. The stage's pass would be an older one where nothing was staged.
        let frame = unsafe { (*p.route).frame };
        let a = &mut self.audit;
        if frame != a.frame {
            (a.frame, a.due, a.second) = (frame, usize::from(a.second && a.due == 0), false);
        }
        a.second |= p.kept == 1;
        if p.kept == a.due as i32 {
            // SAFETY: as said.
            unsafe { self.audit_share(p, recipes, p.kept as usize) };
        }
        self.audit.walks
    }

    /// Walks all of the pass at once, for a check, and closes the walk.
    ///
    /// # Safety
    /// As [`Self::audit`].
    pub unsafe fn audit_all(&mut self, p: &Pass, recipes: &SharedView) {
        let k = usize::from(p.kept == 1);
        (self.audit.walk[k].turn, self.audit.walk[k].found) = (0, [0; KINDS]);
        for _ in 0..SHARES {
            // SAFETY: as said.
            unsafe { self.audit_share(p, recipes, k) };
        }
    }

    /// # Safety
    /// As [`Self::audit`].
    unsafe fn audit_share(&mut self, p: &Pass, recipes: &SharedView, walk: usize) {
        if p.has(flags::HUNG) {
            return;
        }
        let turn = self.audit.walk[walk].turn;
        let mut found = [0; KINDS];
        let mut wrong = |kind: Kind, is: bool| found[kind as usize] += i32::from(is);
        for n in share(self.last.count, turn) {
            let (i, source) = (self.slot[n] as usize, self.source[n]);
            // SAFETY: a slot is compared with how many there are, and a recipe is compared with how many there are.
            unsafe {
                let Some(part) = (i < self.slots).then(|| self.part_of(i)).flatten() else {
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
                wrong(Kind::Batch, self.batch.get(source.batch as usize).is_none_or(|b| b.vao != ARENA_FORMAT | format));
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
        let w = &mut self.audit.walk[walk];
        w.found.iter_mut().zip(found).for_each(|(to, n)| *to += n);
        w.turn += 1;
        if w.turn == SHARES {
            *w = Walk { last: w.found, ..Walk::default() };
            self.audit.walks += 1;
        }
    }

    /// What the last finished walk through each kept pass found of the `k`th kind, and what that is called; `None` past the last.
    pub fn audited(&self, k: usize) -> Option<(&'static str, i32)> {
        Some((*NAMES.get(k)?, self.audit.walk[0].last[k] + self.audit.walk[1].last[k]))
    }
}
