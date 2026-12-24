//! Textures that failed for a reason that passes: when each is read again, and that it is, whoever holds it. Each refusal
//! costs the read and the decode of a whole file, so the wait doubles while nothing changes, and starts anew where the next
//! try has a better chance.

use super::*;
use crate::graphics::tex_table::{PEND_NONE, make_tex_id};

/// The wait after a first refusal, in milliseconds.
pub const RETRY_FIRST_MS: i64 = 1000;
/// The longest wait.
pub const RETRY_MOST_MS: i64 = 60_000;

/// The wait of a file already refused `tries` times.
fn wait_ms(tries: u8) -> i64 {
    (RETRY_FIRST_MS << tries.min(6)).min(RETRY_MOST_MS)
}

/// The wait of a file that could not be read for now.
pub const UNREAD_MS: i64 = 1000;

/// Why a load failed, as far as it decides when the file is read again.
#[repr(u8)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Failure {
    /// The file is not there or is no picture: it is never read again.
    ForGood,
    /// There was no memory for it. A try costs the whole read and decode, so the wait grows.
    NoRoom,
    /// Its store was locked. A try costs next to nothing, and the store may be free at any time: the wait is short, and
    /// the same each time.
    Unread,
}

impl Failure {
    /// The one of that number; one that is none of them never loads again.
    pub fn of(n: u8) -> Self {
        match n {
            1 => Self::NoRoom,
            2 => Self::Unread,
            _ => Self::ForGood,
        }
    }
}

/// How many textures one frame asks for again at most: each costs the game thread a lookup and a worker a whole file.
pub const AGAIN_PER_FRAME: usize = 8;
/// The least time between two words to the settled records that a texture came back after all, in milliseconds. Each has
/// every record look its textures up again.
const TELL_MS: i64 = 250;

/// The slots whose present file could not be loaded for now and has not loaded since. They read as failed all that time,
/// also while their next load is on its way, so what is drawn in their place does not come and go with every try.
pub(super) struct Refused {
    /// How often in a row for want of room, for each slot.
    tries: Vec<u8>,
    /// Slots with any.
    tried: usize,
    /// Per slot its place in `slots` and one more, 0 for none.
    place: Vec<u32>,
    slots: Vec<u32>,
    /// The slot was asked for again and its failure is news.
    asked: Vec<bool>,
    /// No slot is due before.
    soonest: i64,
    /// Where the next walk goes on, so that no slot is passed over for ever.
    pub(super) at: usize,
    /// A texture came back that records had given up on, and when they may be told next.
    back: bool,
    tell_at: i64,
}

impl Refused {
    pub(super) fn new() -> Self {
        Self {
            tries: alloc::vec![0; MAX_SLOTS],
            tried: 0,
            place: alloc::vec![0; MAX_SLOTS],
            slots: Vec::new(),
            asked: alloc::vec![false; MAX_SLOTS],
            soonest: i64::MAX,
            at: 0,
            back: false,
            tell_at: i64::MIN,
        }
    }

    /// Slot `i` failed at `now_ms`: when it is due, 0 for never.
    pub(super) fn due(&mut self, i: usize, why: Failure, now_ms: i64) -> i64 {
        let had = self.tries[i];
        let (tries, wait) = match why {
            Failure::ForGood => {
                self.forget(i);
                return 0;
            }
            Failure::NoRoom => (had.saturating_add(1), wait_ms(had)),
            Failure::Unread => (0, UNREAD_MS),
        };
        if self.place[i] == 0 {
            self.slots.push(i as u32);
            self.place[i] = self.slots.len() as u32;
        }
        self.tried = self.tried + usize::from(tries != 0) - usize::from(had != 0);
        self.tries[i] = tries;
        let due = now_ms + wait;
        self.soonest = self.soonest.min(due);
        due
    }

    /// Slot `i` loaded, or is another file's.
    pub(super) fn forget(&mut self, i: usize) {
        self.asked[i] = false;
        self.tried -= usize::from(self.tries[i] != 0);
        self.tries[i] = 0;
        if let Some(k) = (core::mem::take(&mut self.place[i]) as usize).checked_sub(1) {
            self.slots.swap_remove(k);
            if let Some(&moved) = self.slots.get(k) {
                self.place[moved as usize] = k as u32 + 1;
            }
        }
    }

    /// Whether slot `i`'s failure answers a load it was asked again for, and that question is over.
    pub(super) fn take_asked(&mut self, i: usize) -> bool {
        core::mem::take(&mut self.asked[i])
    }

    pub(super) fn is_asked(&self, i: usize) -> bool {
        self.asked[i]
    }

    pub(super) fn came_back(&mut self) {
        self.back = true;
    }
}

impl TexSlots {
    /// There may be room now: every refused texture waits as after its first refusal, counted from its last. None is
    /// tried more often than that, however often this is called.
    pub fn refused_anew(&mut self) {
        let Book { table, refused, .. } = &mut self.book;
        if refused.tried == 0 {
            return;
        }
        for &i in &refused.slots {
            let i = i as usize;
            let Some(last) = refused.tries[i].checked_sub(1) else { continue };
            refused.tries[i] = 0;
            if table.state[i] == STATE_FAILED {
                table.retry_at[i] -= wait_ms(last) - RETRY_FIRST_MS;
                refused.soonest = refused.soonest.min(table.retry_at[i]);
            }
        }
        refused.tried = 0;
    }

    /// Slot `i` failed in a way that passes, so it is still to come.
    fn comes_back_at(&self, i: usize) -> bool {
        self.book.table.state[i] == STATE_FAILED && self.book.table.retry_at[i] != 0
    }

    pub fn comes_back(&self, id: u32) -> bool {
        self.valid(id) && self.comes_back_at(slot_of(id))
    }

    /// Is another load of the failed slot `i` queued or under way?
    fn on_its_way(&self, i: usize) -> bool {
        self.book.table.pend[i] != PEND_NONE || self.lent.urgent[i].get() != 0
    }

    /// Somebody wants a failed texture first. False while its wait lasts, and for one that never loads; else the caller
    /// loads it. The slot reads as failed until its image is here.
    pub fn retry_failed(&mut self, id: u32, now_ms: i64) -> bool {
        let i = slot_of(id);
        if !self.comes_back(id) || !self.on_its_way(i) && now_ms < self.book.table.retry_at[i] {
            return false;
        }
        self.book.refused.asked[i] = true;
        true
    }

    /// Once a frame: the held textures whose wait is over, up to `out`'s length, for the caller to load as
    /// [`retry_failed`](Self::retry_failed) says. A frame before the soonest is due looks at none. The records that had
    /// settled on a stand-in hear here that their texture came back.
    pub fn next_again(&mut self, now_ms: i64, out: &mut [u32]) -> usize {
        if self.book.refused.back && now_ms >= self.book.refused.tell_at {
            self.book.refused.back = false;
            self.book.refused.tell_at = now_ms + TELL_MS;
            self.invalidate();
        }
        if now_ms < self.book.refused.soonest {
            return 0;
        }
        let (mut n, mut soonest) = (0, i64::MAX);
        for _ in 0..self.book.refused.slots.len() {
            let r = &self.book.refused;
            let at = if r.at < r.slots.len() { r.at } else { 0 };
            let i = r.slots[at] as usize;
            // One that loads is looked at again in a while, should its load be lost.
            let due = if self.comes_back_at(i) && !self.on_its_way(i) { self.book.table.retry_at[i] } else { now_ms + RETRY_FIRST_MS };
            if due > now_ms {
                soonest = soonest.min(due);
            } else if let Some(to) = out.get_mut(n) {
                *to = make_tex_id(i, self.book.table.slot_gen[i]);
                self.book.refused.asked[i] = true;
                soonest = soonest.min(now_ms + RETRY_FIRST_MS);
                n += 1;
            } else {
                return n;
            }
            self.book.refused.at = at + 1;
        }
        self.book.refused.soonest = soonest;
        n
    }

    #[cfg(test)]
    pub(super) fn refused_now(&self) -> usize {
        self.book.refused.tried
    }
}
