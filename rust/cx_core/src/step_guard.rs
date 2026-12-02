//! Verified step-guard walk step classifier and refusal ledger (`managed/Services/Camera/StepGuardService.cs`).

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_STEP: f32 = 4.0;

/// True when a desired-position change moved strictly between `(0, MAX_STEP)` in the XY plane.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn is_step_2d(ax: f32, ay: f32, bx: f32, by: f32) -> bool {
    let dx = bx - ax;
    let dy = by - ay;
    let d2 = dx * dx + dy * dy;
    d2 > 0.0 && d2 < MAX_STEP * MAX_STEP
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StepLedger {
    pub live: bool,
    pub probe_ok: bool,
    pub steps: u64,
    pub walk_refusals: u64,
    pub drive_refusals: u64,
    pub next_sample_ms: u64,
}

#[cfg(verus_keep_ghost)]
verus! {

#[verifier::external_type_specification]
pub struct ExStepLedger(StepLedger);

} // verus!

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        !r.live && !r.probe_ok && r.steps == 0 && r.walk_refusals == 0 && r.drive_refusals == 0 && r.next_sample_ms == 0,
))]
pub fn step_ledger_new() -> StepLedger {
    StepLedger {
        live: false,
        probe_ok: false,
        steps: 0,
        walk_refusals: 0,
        drive_refusals: 0,
        next_sample_ms: 0,
    }
}

impl StepLedger {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub const fn new() -> Self {
        Self {
            live: false,
            probe_ok: false,
            steps: 0,
            walk_refusals: 0,
            drive_refusals: 0,
            next_sample_ms: 0,
        }
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        ensures
            r <==> !old(self).live,
            final(self).live,
            !old(self).live ==> final(self).probe_ok == probe_ok,
            old(self).live ==> final(self).probe_ok == old(self).probe_ok,
            final(self).steps == old(self).steps,
            final(self).walk_refusals == old(self).walk_refusals,
            final(self).drive_refusals == old(self).drive_refusals,
            final(self).next_sample_ms == old(self).next_sample_ms,
    ))]
    pub fn mark_first_step(&mut self, probe_ok: bool) -> bool {
        if self.live {
            return false;
        }
        self.live = true;
        self.probe_ok = probe_ok;
        true
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        ensures
            final(self).live == old(self).live,
            final(self).probe_ok == old(self).probe_ok,
            final(self).steps == if old(self).steps < u64::MAX { (old(self).steps + 1) as u64 } else { u64::MAX },
            final(self).walk_refusals == old(self).walk_refusals,
            final(self).drive_refusals == old(self).drive_refusals,
            final(self).next_sample_ms == old(self).next_sample_ms,
    ))]
    pub fn record_pass(&mut self) {
        if self.steps < u64::MAX {
            self.steps += 1;
        }
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        ensures
            final(self).live == old(self).live,
            final(self).probe_ok == old(self).probe_ok,
            final(self).steps == old(self).steps,
            driving ==> final(self).drive_refusals == if old(self).drive_refusals < u64::MAX { (old(self).drive_refusals + 1) as u64 } else { u64::MAX },
            driving ==> final(self).walk_refusals == old(self).walk_refusals,
            !driving ==> final(self).walk_refusals == if old(self).walk_refusals < u64::MAX { (old(self).walk_refusals + 1) as u64 } else { u64::MAX },
            !driving ==> final(self).drive_refusals == old(self).drive_refusals,
            final(self).next_sample_ms == old(self).next_sample_ms,
    ))]
    pub fn record_refusal(&mut self, driving: bool) {
        if driving {
            if self.drive_refusals < u64::MAX {
                self.drive_refusals += 1;
            }
        } else if self.walk_refusals < u64::MAX {
            self.walk_refusals += 1;
        }
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        ensures
            r <==> now_ms >= old(self).next_sample_ms,
            !r ==> *final(self) == *old(self),
            r ==> (final(self).live == old(self).live
                && final(self).probe_ok == old(self).probe_ok
                && final(self).steps == old(self).steps
                && final(self).walk_refusals == old(self).walk_refusals
                && final(self).drive_refusals == old(self).drive_refusals
                && final(self).next_sample_ms == if now_ms <= u64::MAX - period_ms { (now_ms + period_ms) as u64 } else { u64::MAX }),
    ))]
    pub fn due_sample(&mut self, now_ms: u64, period_ms: u64) -> bool {
        if now_ms < self.next_sample_ms {
            return false;
        }
        self.next_sample_ms = if now_ms <= u64::MAX - period_ms {
            now_ms + period_ms
        } else {
            u64::MAX
        };
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn step_classifier_and_ledger_match_selfcheck() {
        assert!(!is_step_2d(1.0, 2.0, 1.0, 2.0));
        assert!(is_step_2d(1.0, 2.0, 1.05, 2.0));
        assert!(is_step_2d(0.0, 0.0, 2.8, 2.8));
        assert!(!is_step_2d(0.0, 0.0, 4.0, 0.0));
        assert!(!is_step_2d(0.0, 0.0, 50.0, 50.0));

        let mut l = step_ledger_new();
        assert!(l.mark_first_step(true));
        assert!(!l.mark_first_step(false));
        assert!(l.probe_ok);
        l.record_pass();
        l.record_refusal(false);
        l.record_refusal(true);
        assert_eq!((l.steps, l.walk_refusals, l.drive_refusals), (1, 1, 1));
        assert!(l.due_sample(100, 1000));
        assert!(!l.due_sample(500, 1000));
        assert!(l.due_sample(1100, 1000));
    }
}
