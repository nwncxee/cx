//! The animations that run: how long each is and when its marks are.
//!
//! C# states one when somebody is to play it, and has its name by the same row. Whoever plays a row holds it. One that nobody holds is kept for the
//! next who plays it, and there are never more than [`KEPT`] of those: the one that was let go longest ago makes room.

use alloc::boxed::Box;
use alloc::vec::Vec;

/// A town of creatures and all it wears plays some hundreds.
pub(super) const KEPT: usize = if cfg!(miri) { 8 } else { 8192 };

const NONE: u32 = u32::MAX;

#[derive(Debug, Default)]
pub struct Clip {
    pub length: f32,
    /// How long it takes to fade in.
    pub trans: f32,
    /// What the pose step knows it by, or knew it by last.
    pub pose: u64,
    pub times: Box<[f32]>,
    /// How many runs and jobs hold it.
    pub(super) users: u32,
    /// The ones that were let go before it and after it, when nobody holds it.
    older: u32,
    newer: u32,
}

#[derive(Default)]
pub struct Clips {
    rows: Vec<Clip>,
    /// Of those that nobody holds.
    oldest: Option<u32>,
    newest: Option<u32>,
    unheld: usize,
    /// By how many all of them are held.
    held: usize,
}

impl Clips {
    pub fn len(&self) -> usize {
        self.rows.len()
    }

    pub fn get(&self, c: i32) -> Option<&Clip> {
        self.rows.get(usize::try_from(c).ok()?)
    }

    pub fn get_mut(&mut self, c: i32) -> Option<&mut Clip> {
        self.rows.get_mut(usize::try_from(c).ok()?)
    }

    /// States an animation, in the row it has when `row` is one. The row it has from now on.
    pub fn state(&mut self, row: i32, length: f32, trans: f32, times: &[f32]) -> i32 {
        let row = match u32::try_from(row).ok().filter(|&r| (r as usize) < self.rows.len()) {
            Some(r) => r,
            None if self.unheld >= KEPT => {
                let Some(r) = self.oldest else { return -1 };
                // (it is the newest that nobody holds)
                self.unlink(r);
                self.link(r);
                self.rows[r as usize].pose = 0;
                r
            }
            None => {
                self.rows.push(Clip { older: NONE, newer: NONE, ..Clip::default() });
                let r = self.rows.len() as u32 - 1;
                self.link(r);
                r
            }
        };
        let c = &mut self.rows[row as usize];
        (c.length, c.trans) = (length, trans);
        c.times = times.into();
        row as i32
    }

    pub(super) fn hold(&mut self, c: i32) {
        let Some(r) = self.get_mut(c) else { return };
        r.users += 1;
        let first = r.users == 1;
        self.held += 1;
        if first {
            self.unlink(c as u32);
        }
    }

    pub(super) fn let_go(&mut self, c: i32) {
        let Some(r) = self.get_mut(c) else { return };
        let last = r.users == 1;
        let one = u32::from(r.users != 0);
        r.users -= one;
        self.held -= one as usize;
        if last {
            self.link(c as u32);
        }
    }

    fn link(&mut self, r: u32) {
        let last = self.newest.replace(r);
        match last {
            Some(l) => self.rows[l as usize].newer = r,
            None => self.oldest = Some(r),
        }
        let c = &mut self.rows[r as usize];
        (c.older, c.newer) = (last.unwrap_or(NONE), NONE);
        self.unheld += 1;
    }

    fn unlink(&mut self, r: u32) {
        let c = &mut self.rows[r as usize];
        let (older, newer) = (core::mem::replace(&mut c.older, NONE), core::mem::replace(&mut c.newer, NONE));
        match self.rows.get_mut(older as usize) {
            Some(o) => o.newer = newer,
            None => self.oldest = (newer != NONE).then_some(newer),
        }
        match self.rows.get_mut(newer as usize) {
            Some(n) => n.older = older,
            None => self.newest = (older != NONE).then_some(older),
        }
        self.unheld -= 1;
    }

    pub(super) fn held(&self) -> usize {
        self.held
    }

    #[cfg(test)]
    pub(super) fn users(&self) -> usize {
        self.rows.iter().map(|c| c.users as usize).sum()
    }

    #[cfg(test)]
    pub(super) fn unheld(&self) -> usize {
        self.unheld
    }
}
