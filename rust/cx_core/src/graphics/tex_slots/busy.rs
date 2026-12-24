//! Loads that found their store locked: each waits a little longer than the last, and the slot goes on loading.

use super::shared::Cell;
use super::{TexSlots, slot_of};
use crate::graphics::tex_table::{PEND_NONE, STATE_LOADING};

pub const MAX_ATTEMPTS: u8 = 5;
const DELAY_MS: i64 = 100;

pub(super) struct BusyRetry {
    pub(super) id: u32,
    pub(super) revision: u32,
    pub(super) due_ms: i64,
}

/// A slot whose wait is over.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct BusyDue {
    pub id: u32,
    pub urgent: u8,
}

impl TexSlots {
    /// The slot is no longer waiting for a busy store.
    pub fn end_busy(&self, i: usize) {
        self.lent.busy[i].set(0);
        self.lent.busy_urgent[i].set(0);
        self.lent.attempts[i].set(0);
    }

    /// Lets the load wait and be offered again. False when the image is not wanted or it was tried often enough. A
    /// second result for a wait already on costs no attempt.
    pub fn wait_busy(&mut self, id: u32, revision: u32, urgent: bool, now_ms: i64) -> bool {
        let i = slot_of(id);
        if !self.current(id, revision) || self.book.table.state[i] != STATE_LOADING {
            return false;
        }
        let s = &*self.lent;
        if s.busy[i].get() != 0 {
            if urgent {
                s.busy_urgent[i].set(1);
            }
        } else {
            let attempts = s.attempts[i].get();
            if attempts >= MAX_ATTEMPTS {
                return false;
            }
            s.attempts[i].set(attempts + 1);
            s.busy[i].set(1);
            s.busy_urgent[i].set(u8::from(urgent));
            let due_ms = now_ms + DELAY_MS * i64::from(attempts + 1);
            self.book.busy.push(BusyRetry { id, revision, due_ms });
        }
        self.book.table.pend[i] = PEND_NONE;
        self.publish(i);
        true
    }

    pub fn busy_waiting(&self) -> i32 {
        self.book.busy.len() as i32
    }

    /// The next load below place `*at` whose wait is over and whose slot still wants it. A walk starts at
    /// [`busy_waiting`](Self::busy_waiting) and goes down.
    pub fn next_busy(&mut self, at: &mut i32, now_ms: i64) -> Option<BusyDue> {
        while *at > 0 {
            *at -= 1;
            let k = *at as usize;
            if self.book.busy.get(k).is_none_or(|e| now_ms < e.due_ms) {
                continue;
            }
            let e = self.book.busy.swap_remove(k);
            // The slot was given to another, or reset: its flags are of that one's wait.
            if !self.current(e.id, e.revision) {
                continue;
            }
            let i = slot_of(e.id);
            let urgent = self.lent.busy_urgent[i].get();
            self.lent.busy[i].set(0);
            self.lent.busy_urgent[i].set(0);
            if self.book.table.state[i] == STATE_LOADING {
                return Some(BusyDue { id: e.id, urgent });
            }
            self.lent.attempts[i].set(0);
        }
        None
    }
}
