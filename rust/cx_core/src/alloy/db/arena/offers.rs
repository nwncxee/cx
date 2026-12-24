//! Which ranges the lightmap charter is still to be offered: once a mesh, when a part the bake may take first draws it.

use core::sync::atomic::Ordering::{Relaxed, Release};

use super::Arena;
use super::store::Space;

impl<S: Space> Arena<S> {
    fn mark(&mut self, range: i32, mark: impl FnOnce(&mut super::Range)) {
        let Some(seat) = self.seat_or_count(range) else { return };
        let r = &mut self.ranges[seat];
        let was = r.offerable();
        mark(r);
        self.shared.unoffered.fetch_add(i32::from(r.offerable()) - i32::from(was), Release);
    }

    /// A part the bake may take draws `range`.
    pub fn want_bake(&mut self, range: i32) {
        self.mark(range, |r| r.bake = true);
    }
    /// The charter has `range`.
    pub fn mark_offered(&mut self, range: i32) {
        self.mark(range, |r| r.offered = true);
    }
    /// The charter needs `range` no more, if it still is the mesh of signature `sig`: it may be offered again.
    pub fn return_offer(&mut self, range: i32, sig: u64) {
        if self.seat(range).is_some_and(|seat| self.sig(seat) == sig) {
            self.mark(range, |r| r.offered &= r.charted);
        }
    }
    /// The charter holds nothing: all but its own output may be offered again.
    pub fn clear_offers(&mut self) {
        let mut waiting = 0;
        for seat in (1..self.book.high()).filter(|s| self.book.is_live(*s)) {
            let r = &mut self.ranges[seat];
            r.offered = r.charted;
            waiting += i32::from(r.offerable());
        }
        self.shared.unoffered.store(waiting, Release);
    }
    /// The next range to offer from seat `cursor` on, around the end. `cursor` moves past it, and back to 0 where there is none.
    pub fn next_offer(&mut self, cursor: &mut i32) -> Option<i32> {
        let n = self.book.high();
        let from = usize::try_from(*cursor).ok().filter(|c| *c < n).unwrap_or(0);
        let next = (from..n).chain(0..from).find(|s| self.book.is_live(*s) && self.ranges[*s].offerable());
        *cursor = next.map_or(0, |s| s as i32 + 1);
        if next.is_none() {
            self.shared.unoffered.store(0, Release);
        }
        next.map(|s| self.id(s))
    }
    /// A static batch draws `range` from here on.
    pub fn mark_static(&mut self, range: i32) {
        let Some(seat) = self.seat_or_count(range) else { return };
        if !core::mem::replace(&mut self.ranges[seat].fixed, true) {
            self.publish(seat);
        }
    }
    pub fn unoffered(&self) -> i32 {
        self.shared.unoffered.load(Relaxed)
    }
}
