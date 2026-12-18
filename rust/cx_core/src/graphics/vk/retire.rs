//! Verus-verified retire-past-submit queue model.
//!
//! A GPU object the CPU is done with is freed only once every submit that may still read it has
//! completed (invariant 3). The backend keeps one FIFO per queue lane; each entry carries the lane's
//! timeline value it must wait out. [`RetireLane::admit`] holds every lane monotone, so the entries
//! ready at a completed value are exactly a prefix ([`ready_prefix`]): draining it frees nothing
//! early and leaves nothing ready behind.

extern crate alloc;

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

/// Bookkeeping for one lane's retire FIFO: the newest admitted stamp and the push/free tallies.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RetireLane {
    /// Stamp of the newest admitted entry; every later entry is held to at least this.
    pub last: u64,
    /// Entries admitted so far.
    pub pushed: u64,
    /// Entries freed so far; never more than `pushed`.
    pub freed: u64,
}

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExRetireLane(RetireLane);

    pub open spec fn retire_lane_wf(l: RetireLane) -> bool {
        l.freed <= l.pushed
    }

    /// Non-decreasing: the order `admit` keeps a lane's stamps in.
    pub open spec fn stamps_sorted(s: Seq<u64>) -> bool {
        forall|i: int, j: int| 0 <= i <= j < s.len() ==> s[i] <= s[j]
    }

    pub proof fn lemma_sorted_tail_pending(s: Seq<u64>, r: int, completed: u64)
        requires
            stamps_sorted(s),
            0 <= r < s.len(),
            s[r] > completed,
        ensures
            forall|j: int| r <= j < s.len() ==> s[j] > completed,
    {
        assert forall|j: int| r <= j < s.len() implies s[j] > completed by {
            assert(s[r] <= s[j]);
        }
    }
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        retire_lane_wf(r),
        r.last == 0,
        r.pushed == 0,
        r.freed == 0,
))]
pub const fn new_retire_lane() -> RetireLane {
    RetireLane {
        last: 0,
        pushed: 0,
        freed: 0,
    }
}

impl RetireLane {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub const fn new() -> Self {
        new_retire_lane()
    }

    /// Admits one entry asked to wait for `stamp` and returns the stamp it is held to: never
    /// earlier than `stamp` (nothing frees before its own submit) and never earlier than an entry
    /// admitted before it (the lane stays sorted, so its ready entries are a prefix).
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            retire_lane_wf(*old(self)),
        ensures
            retire_lane_wf(*final(self)),
            r >= stamp,
            r >= old(self).last,
            r == stamp || r == old(self).last,
            final(self).last == r,
            final(self).freed == old(self).freed,
            old(self).pushed < u64::MAX ==> final(self).pushed == old(self).pushed + 1,
            old(self).pushed == u64::MAX ==> final(self).pushed == u64::MAX,
    ))]
    pub fn admit(&mut self, stamp: u64) -> u64 {
        let held = if stamp > self.last { stamp } else { self.last };
        self.last = held;
        if self.pushed < u64::MAX {
            self.pushed += 1;
        }
        held
    }

    /// Records `n` entries freed. Refuses (and changes nothing) when that would free more than
    /// were admitted, so the outstanding count never underflows.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            retire_lane_wf(*old(self)),
        ensures
            retire_lane_wf(*final(self)),
            r == (n <= old(self).pushed - old(self).freed),
            r ==> final(self).freed == old(self).freed + n,
            !r ==> final(self).freed == old(self).freed,
            final(self).pushed == old(self).pushed,
            final(self).last == old(self).last,
    ))]
    pub fn note_freed(&mut self, n: u64) -> bool {
        if n > self.pushed - self.freed {
            return false;
        }
        self.freed += n;
        true
    }

    /// Entries admitted and not yet freed.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            retire_lane_wf(*self),
        ensures
            r == self.pushed - self.freed,
    ))]
    pub const fn outstanding(&self) -> u64 {
        self.pushed - self.freed
    }
}

#[cfg(not(verus_keep_ghost))]
impl Default for RetireLane {
    fn default() -> Self {
        Self::new()
    }
}

/// How many leading entries of a lane are ready at `completed`: every entry before the answer
/// has completed, the entry at it (if any) has not, and, the lane being sorted, nothing after it
/// has either -- draining exactly this prefix frees nothing early and leaves nothing ready.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <= stamps.len(),
        forall|i: int| 0 <= i < r ==> stamps[i] <= completed,
        r < stamps.len() ==> stamps[r as int] > completed,
        stamps_sorted(stamps@) ==> (forall|j: int| r <= j < stamps.len() ==> stamps[j] > completed),
))]
pub fn ready_prefix(stamps: &[u64], completed: u64) -> usize {
    let mut i: usize = 0;
    while i < stamps.len() && stamps[i] <= completed {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= stamps.len(),
                forall|k: int| 0 <= k < i ==> stamps[k] <= completed,
            ]);
            verus_builtin::decreases(stamps.len() - i);
        });
        i += 1;
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        if stamps_sorted(stamps@) && i < stamps.len() {
            lemma_sorted_tail_pending(stamps@, i as int, completed);
        }
    }
    i
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn admit_never_moves_a_stamp_earlier() {
        let mut lane = RetireLane::new();
        assert_eq!(lane.admit(5), 5);
        assert_eq!(lane.admit(3), 5);
        assert_eq!(lane.admit(9), 9);
        assert_eq!(lane.last, 9);
        assert_eq!(lane.outstanding(), 3);
    }

    #[test]
    fn ready_prefix_is_exact_on_a_sorted_lane() {
        let stamps = [1u64, 2, 2, 4, 7];
        assert_eq!(ready_prefix(&stamps, 0), 0);
        assert_eq!(ready_prefix(&stamps, 2), 3);
        assert_eq!(ready_prefix(&stamps, 6), 4);
        assert_eq!(ready_prefix(&stamps, 7), 5);
        assert_eq!(ready_prefix(&[], 9), 0);
    }

    #[test]
    fn ready_prefix_stops_at_the_first_pending_entry() {
        // Unsorted input (never produced by admit): the prefix still frees only completed entries.
        let stamps = [1u64, 8, 2];
        assert_eq!(ready_prefix(&stamps, 5), 1);
    }

    #[test]
    fn note_freed_refuses_more_than_outstanding() {
        let mut lane = RetireLane::new();
        lane.admit(1);
        lane.admit(2);
        assert!(!lane.note_freed(3));
        assert_eq!(lane.freed, 0);
        assert!(lane.note_freed(2));
        assert_eq!(lane.outstanding(), 0);
        assert!(!lane.note_freed(1));
    }
}
