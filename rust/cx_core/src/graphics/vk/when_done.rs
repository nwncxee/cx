//! Verus-verified WhenDone token ledger.
//!
//! The counting half of invariant 9: every WhenDone token the backend takes is delivered exactly once,
//! as ran (its lane's timeline passed the submit's stamp) or never-ran (the submit was refused or failed,
//! the device was lost, or the device closed). The shell (`cx_vk::device::sync::WhenDoneLedger`) keeps the
//! tokens themselves in one queue per lane plus a done queue and drives this book on every move, so each
//! queue's length is the book's count for it.
//!
//! The book's well-formedness is the exactly-once property in counts: `taken == delivered + live`, where
//! `live` is every token still waiting on a lane or done and not yet drained. A transition only moves tokens
//! between those places (take adds one, drain removes what it delivers), so none is lost or counted twice.

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

/// Lanes a token can wait on: graphics, async compute, transfer.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WHEN_DONE_LANES: usize = 3;

/// Ceiling for the monotone `taken` and `delivered` counters. Reaching it rebases both (see
/// [`WhenDoneBook::take`]); the book is full only with this many tokens live, which no queue can hold.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_TOKENS: u64 = 1_152_921_504_606_846_976;

/// [`WhenDoneBook::take`]: the token waits on its lane.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TAKE_WAITING: u8 = 0;
/// [`WhenDoneBook::take`]: the book is closed; the token is done at once, never-ran.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TAKE_DONE: u8 = 1;
/// [`WhenDoneBook::take`] / [`WhenDoneBook::refuse`]: the book holds `MAX_TOKENS` live tokens and took
/// nothing.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TAKE_FULL: u8 = 2;

/// Where every WhenDone token is, in counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WhenDoneBook {
    /// Tokens taken since the last rebase.
    pub taken: u64,
    /// Tokens delivered (drained) since the last rebase.
    pub delivered: u64,
    /// Tokens waiting on each lane's timeline.
    pub waiting: [u64; WHEN_DONE_LANES],
    /// Tokens done (ran or never-ran) and not yet drained.
    pub done: u64,
    /// The device closed: nothing waits any more, and a token taken now is done at once.
    pub closed: bool,
}

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExWhenDoneBook(WhenDoneBook);

    pub open spec fn book_waiting(b: &WhenDoneBook) -> int {
        b.waiting[0] as int + b.waiting[1] as int + b.waiting[2] as int
    }

    pub open spec fn book_live(b: &WhenDoneBook) -> int {
        book_waiting(b) + b.done as int
    }

    pub open spec fn book_wf(b: &WhenDoneBook) -> bool {
        b.taken <= MAX_TOKENS
            && b.taken as int == b.delivered as int + book_live(b)
            && (b.closed ==> book_waiting(b) == 0)
    }
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        book_wf(&r),
        r.taken == 0,
        r.delivered == 0,
        book_live(&r) == 0,
        !r.closed,
))]
pub fn new_when_done_book() -> WhenDoneBook {
    WhenDoneBook {
        taken: 0,
        delivered: 0,
        waiting: [0; WHEN_DONE_LANES],
        done: 0,
        closed: false,
    }
}

impl WhenDoneBook {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn new() -> Self {
        new_when_done_book()
    }

    /// Makes room for one more `taken`: at the ceiling, drops what was already delivered from both counters
    /// (the live count is unchanged). False when the book is full of live tokens.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            book_wf(old(self)),
        ensures
            book_wf(final(self)),
            r ==> final(self).taken < MAX_TOKENS,
            !r ==> final(self).taken == MAX_TOKENS && final(self).delivered == 0,
            final(self).waiting == old(self).waiting,
            final(self).done == old(self).done,
            final(self).closed == old(self).closed,
            final(self).taken as int - final(self).delivered as int
                == old(self).taken as int - old(self).delivered as int,
    ))]
    fn room(&mut self) -> bool {
        if self.taken < MAX_TOKENS {
            return true;
        }
        if self.delivered == 0 {
            return false;
        }
        self.taken = self.taken - self.delivered;
        self.delivered = 0;
        true
    }

    /// Takes one token for a submit on `lane`: [`TAKE_WAITING`] counts it waiting there, [`TAKE_DONE`]
    /// (closed) counts it done never-ran, [`TAKE_FULL`] took nothing.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            book_wf(old(self)),
            lane < WHEN_DONE_LANES,
        ensures
            book_wf(final(self)),
            r == TAKE_WAITING || r == TAKE_DONE || r == TAKE_FULL,
            r == TAKE_WAITING ==> !old(self).closed
                && final(self).waiting[lane as int] == old(self).waiting[lane as int] + 1
                && final(self).done == old(self).done,
            r == TAKE_DONE ==> old(self).closed
                && final(self).done == old(self).done + 1
                && final(self).waiting == old(self).waiting,
            r == TAKE_FULL ==> final(self).done == old(self).done && final(self).waiting == old(self).waiting,
            r != TAKE_FULL ==> book_live(final(self)) == book_live(old(self)) + 1,
            final(self).closed == old(self).closed,
    ))]
    pub fn take(&mut self, lane: usize) -> u8 {
        if !self.room() {
            return TAKE_FULL;
        }
        self.taken = self.taken + 1;
        if self.closed {
            self.done = self.done + 1;
            return TAKE_DONE;
        }
        if lane == 0 {
            self.waiting[0] = self.waiting[0] + 1;
        } else if lane == 1 {
            self.waiting[1] = self.waiting[1] + 1;
        } else {
            self.waiting[2] = self.waiting[2] + 1;
        }
        TAKE_WAITING
    }

    /// Takes one token whose submit was refused before it reached a queue: done at once, never-ran. False
    /// when full (took nothing).
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            book_wf(old(self)),
        ensures
            book_wf(final(self)),
            r ==> final(self).done == old(self).done + 1,
            !r ==> final(self).done == old(self).done,
            final(self).waiting == old(self).waiting,
            final(self).closed == old(self).closed,
    ))]
    pub fn refuse(&mut self) -> bool {
        if !self.room() {
            return false;
        }
        self.taken = self.taken + 1;
        self.done = self.done + 1;
        true
    }

    /// One token waiting on `lane` is done (its stamp passed: ran).
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            book_wf(old(self)),
            lane < WHEN_DONE_LANES,
            old(self).waiting[lane as int] > 0,
        ensures
            book_wf(final(self)),
            final(self).waiting[lane as int] == old(self).waiting[lane as int] - 1,
            final(self).done == old(self).done + 1,
            book_live(final(self)) == book_live(old(self)),
            final(self).taken == old(self).taken,
            final(self).delivered == old(self).delivered,
            final(self).closed == old(self).closed,
    ))]
    pub fn fire(&mut self, lane: usize) {
        if lane == 0 {
            self.waiting[0] = self.waiting[0] - 1;
        } else if lane == 1 {
            self.waiting[1] = self.waiting[1] - 1;
        } else {
            self.waiting[2] = self.waiting[2] - 1;
        }
        self.done = self.done + 1;
    }

    /// Every waiting token is done, never-ran (device lost). Returns how many moved.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            book_wf(old(self)),
        ensures
            book_wf(final(self)),
            r as int == book_waiting(old(self)),
            book_waiting(final(self)) == 0,
            final(self).done as int == old(self).done as int + r as int,
            book_live(final(self)) == book_live(old(self)),
            final(self).closed == old(self).closed,
    ))]
    pub fn fail_all(&mut self) -> u64 {
        let n = self.waiting[0] + self.waiting[1] + self.waiting[2];
        self.waiting = [0; WHEN_DONE_LANES];
        self.done = self.done + n;
        n
    }

    /// Closes the book: every waiting token is done never-ran, and every later take is done at once.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            book_wf(old(self)),
        ensures
            book_wf(final(self)),
            final(self).closed,
            book_waiting(final(self)) == 0,
            r as int == book_waiting(old(self)),
            book_live(final(self)) == book_live(old(self)),
    ))]
    pub fn close(&mut self) -> u64 {
        let n = self.fail_all();
        self.closed = true;
        n
    }

    /// Delivers up to `n` done tokens; returns how many (never more than are done).
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            book_wf(old(self)),
        ensures
            book_wf(final(self)),
            r <= n,
            r <= old(self).done,
            (n <= old(self).done) ==> r == n,
            final(self).done == old(self).done - r,
            final(self).delivered == old(self).delivered + r,
            final(self).waiting == old(self).waiting,
            final(self).closed == old(self).closed,
    ))]
    pub fn drain(&mut self, n: u64) -> u64 {
        let m = if n <= self.done { n } else { self.done };
        self.done = self.done - m;
        self.delivered = self.delivered + m;
        m
    }

    /// Tokens not yet delivered (waiting or done).
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            book_wf(self),
        ensures
            r as int == book_live(self),
    ))]
    pub fn live(&self) -> u64 {
        self.waiting[0] + self.waiting[1] + self.waiting[2] + self.done
    }

    /// Tokens waiting on `lane`.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            lane < WHEN_DONE_LANES,
        ensures
            r == self.waiting[lane as int],
    ))]
    pub fn waiting_on(&self, lane: usize) -> u64 {
        self.waiting[lane]
    }
}

#[cfg(not(verus_keep_ghost))]
impl Default for WhenDoneBook {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The executable mirror of `book_wf`.
    fn wf(b: &WhenDoneBook) -> bool {
        let live = b.waiting[0] as u128 + b.waiting[1] as u128 + b.waiting[2] as u128 + b.done as u128;
        b.taken <= MAX_TOKENS
            && b.taken as u128 == b.delivered as u128 + live
            && (!b.closed || b.waiting == [0; WHEN_DONE_LANES])
    }

    #[test]
    fn take_fire_drain_delivers_each_once() {
        let mut b = WhenDoneBook::new();
        assert_eq!(b.take(0), TAKE_WAITING);
        assert_eq!(b.take(1), TAKE_WAITING);
        assert_eq!(b.take(2), TAKE_WAITING);
        assert!(wf(&b));
        assert_eq!(b.live(), 3);
        b.fire(1);
        assert_eq!(b.waiting_on(1), 0);
        assert_eq!(b.done, 1);
        assert!(wf(&b));
        assert_eq!(b.drain(5), 1);
        assert_eq!(b.drain(5), 0);
        assert_eq!(b.live(), 2);
        assert!(wf(&b));
        b.fire(0);
        b.fire(2);
        assert_eq!(b.drain(2), 2);
        assert_eq!(b.live(), 0);
        assert_eq!(b.taken, b.delivered);
        assert!(wf(&b));
    }

    #[test]
    fn refusal_is_done_at_once() {
        let mut b = WhenDoneBook::new();
        assert!(b.refuse());
        assert!(b.refuse());
        assert_eq!(b.done, 2);
        assert_eq!(b.waiting, [0; WHEN_DONE_LANES]);
        assert!(wf(&b));
        assert_eq!(b.drain(1), 1);
        assert_eq!(b.drain(1), 1);
        assert_eq!(b.live(), 0);
    }

    #[test]
    fn device_loss_fails_every_waiting_token() {
        let mut b = WhenDoneBook::new();
        for lane in 0..WHEN_DONE_LANES {
            assert_eq!(b.take(lane), TAKE_WAITING);
            assert_eq!(b.take(lane), TAKE_WAITING);
        }
        b.fire(0);
        assert_eq!(b.fail_all(), 5);
        assert_eq!(b.done, 6);
        assert!(wf(&b));
        assert_eq!(b.drain(u64::MAX), 6);
        assert_eq!(b.taken, b.delivered);
    }

    #[test]
    fn close_fails_waiting_and_later_takes() {
        let mut b = WhenDoneBook::new();
        assert_eq!(b.take(2), TAKE_WAITING);
        assert_eq!(b.close(), 1);
        assert!(b.closed);
        assert!(wf(&b));
        assert_eq!(b.take(0), TAKE_DONE);
        assert_eq!(b.waiting, [0; WHEN_DONE_LANES]);
        assert_eq!(b.done, 2);
        assert!(b.refuse());
        assert!(wf(&b));
        assert_eq!(b.drain(10), 3);
        assert_eq!(b.taken, b.delivered);
    }

    #[test]
    fn ceiling_rebases_and_full_takes_nothing() {
        let mut b = WhenDoneBook::new();
        b.taken = MAX_TOKENS;
        b.delivered = MAX_TOKENS - 1;
        b.waiting[0] = 1;
        assert!(wf(&b));
        assert_eq!(b.take(1), TAKE_WAITING);
        assert_eq!(b.taken, 2);
        assert_eq!(b.delivered, 0);
        assert!(wf(&b));

        let mut full = WhenDoneBook::new();
        full.taken = MAX_TOKENS;
        full.done = MAX_TOKENS;
        assert!(wf(&full));
        assert_eq!(full.take(0), TAKE_FULL);
        assert!(!full.refuse());
        assert_eq!(full.done, MAX_TOKENS);
        assert!(wf(&full));
    }

    #[test]
    fn drain_never_exceeds_done() {
        let mut b = WhenDoneBook::new();
        assert_eq!(b.drain(3), 0);
        assert_eq!(b.take(0), TAKE_WAITING);
        assert_eq!(b.drain(3), 0);
        b.fire(0);
        assert_eq!(b.drain(0), 0);
        assert_eq!(b.drain(3), 1);
        assert!(wf(&b));
    }
}
