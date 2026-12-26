//! Looks for a seat, a part or an object of the grid that the others do not know of: a share of each a frame, after its fold. It
//! counts and changes nothing. In a sound session every count is 0, since the fold leaves nobody out; one that is not is a surface
//! that shows another's record, one that is never drawn, or a table that fills with what nobody let go of.

use super::{Fold, Of, Scene, drawn};
use crate::alloy::db::box_grid::BoxGrid;
use crate::alloy::db::seats::Seats;

/// Calls one pass takes.
pub const SHARES: usize = 64;

/// What is counted, in the order of [`NAMES`].
#[derive(Clone, Copy)]
pub(super) enum Kind {
    Seat,
    Tenant,
    Part,
    Unseated,
    Free,
    Lost,
    Ghost,
    Unfiled,
}

pub const KINDS: usize = 8;

/// What a report calls each count.
pub const NAMES: [&str; KINDS] = [
    "seats out of order",
    "seats of dead parts",
    "parts in a seat not theirs",
    "parts nobody seats",
    "free seats taken",
    "seats neither free nor taken",
    "dead objects in the grid",
    "objects in no grid",
];

#[derive(Default)]
pub struct SeatAudit {
    turn: usize,
    found: [i32; KINDS],
    last: [i32; KINDS],
    passes: i64,
}

impl SeatAudit {
    /// Walks one share, and closes the pass after the last; answers the passes finished.
    pub fn step(&mut self, seats: &Seats, fold: &Fold, grid: &BoxGrid, db: &impl Scene) -> i64 {
        let turn = self.turn;
        let share = |n: usize| n * turn / SHARES..n * (turn + 1) / SHARES;
        let mut wrong = |kind: Kind, is: bool| self.found[kind as usize] += i32::from(is);

        for i in share(seats.high()) {
            wrong(Kind::Seat, seats.wrong(db, i, i + 1).is_some());
            let part = usize::try_from(seats.tenant(i).0).ok().filter(|&p| p < seats.parts());
            wrong(Kind::Tenant, part.is_some_and(|p| !db.lives(Of::Parts, p)));
        }
        for k in share(seats.books().free.load(core::sync::atomic::Ordering::Relaxed).max(0) as usize) {
            wrong(Kind::Free, !seats.is_free(k));
        }
        for p in share(db.high(Of::Parts).min(seats.parts())) {
            if !db.lives(Of::Parts, p) {
                continue;
            }
            if db.seat_of(p) >= 0 {
                wrong(Kind::Part, seats.held(db, p).is_none());
            } else {
                wrong(Kind::Unseated, db.recipe_of(p) >= 0 && !fold.stands[p] && drawn(db, p));
            }
        }
        for o in share(db.high(Of::Objects)) {
            let lives = db.lives(Of::Objects, o);
            wrong(if lives { Kind::Unfiled } else { Kind::Ghost }, lives != grid.has(o as i32));
        }

        self.turn += 1;
        if self.turn == SHARES {
            self.found[Kind::Lost as usize] = seats.lost().abs();
            self.turn = 0;
            self.passes += 1;
            self.last = core::mem::take(&mut self.found);
        }
        self.passes
    }

    /// What the last finished pass found of the `k`th kind, and what that is called; `None` past the last.
    pub fn found(&self, k: usize) -> Option<(&'static str, i32)> {
        Some((*NAMES.get(k)?, self.last[k]))
    }
}
