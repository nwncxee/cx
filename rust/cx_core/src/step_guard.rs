//! Verified step-guard walk step classifier, polyline cursor validation, animation helpers, and refusal ledger
//! (`managed/Services/Camera/StepGuardService.cs`).

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_STEP: f32 = 4.0;

/// Byte stride of an engine `Vector` (`{ float x, y, z }`) in `CNWCCreature::waypoints`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WAYPOINT_STRIDE: usize = 12;

/// Upper bound on intermediate waypoints walked in one frame step, guarding against corrupted cursors.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_CROSSED_WAYPOINTS: usize = 64;

/// Sentinel `WalkUpdateLocation` passes to `SetLoopingAnimation` on arrival (rejected by `AnimationLooping`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const INVALID_LOOPING_ANIM: u16 = 0x1d3b;

/// `ANIMATION_LOOPING_PAUSE`: guaranteed stationary fallback when `loopingAnimation` is invalid.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const IDLE_ANIM: u16 = 0;

/// Which walkability check `StepGuard` runs on a player's frame step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepTestMode {
    /// Non-driving walk (server-authored path or click-to-move already vetted by `ClientSideWalkCommand`):
    /// test closed/closing doors only via `CNWArea::NoNonWalkPolysInDoors` so tile seams and placeable corners
    /// never false-positive.
    DoorsOnly,
    /// WASD drive (`CNWCCreature::driving != 0`): test full tile/placeable/door walkability via
    /// `CNWCArea::TestDirectLine` at zero radius.
    FullLine,
}

#[cfg(verus_keep_ghost)]
verus! {

#[verifier::external_type_specification]
pub struct ExStepTestMode(StepTestMode);

} // verus!

/// Selects the walkability test mode for a player step.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        (r == StepTestMode::FullLine) <==> driving_before,
        (r == StepTestMode::DoorsOnly) <==> !driving_before,
))]
pub fn step_test_mode(driving_before: bool) -> StepTestMode {
    if driving_before {
        StepTestMode::FullLine
    } else {
        StepTestMode::DoorsOnly
    }
}

/// Exact engine predicate from `CNWCObject::AnimationStationary` (identical on Linux and Windows):
/// returns `false` for locomotion animations `2, 3, 4, 0x4e, 0x4f, 0x54..=0x57` and `true` for all others.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> !(anim == 2
            || anim == 3
            || anim == 4
            || anim == 0x4e
            || anim == 0x4f
            || anim == 0x54
            || anim == 0x55
            || anim == 0x56
            || anim == 0x57),
))]
pub fn is_animation_stationary(anim: u16) -> bool {
    !((anim >= 2 && anim <= 4)
        || (anim >= 0x4e && anim <= 0x4f)
        || (anim >= 0x54 && anim <= 0x57))
}

/// Non-forward drive locomotion animations (`3` walk backwards, `0x4e`/`0x4f` sidestep left/right,
/// `0x54..=0x57` diagonal walk/run) whose travel vector diverges from the creature's facing direction.
///
/// In `CNWCCreature::WalkUpdateLocation` (identical on Linux and Windows), `driving == 0` overwrites
/// `facingTarget` with the waypoint travel direction and rotates the creature sideways/backwards until the
/// walk finishes and `facingTargetB` rotates it back.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (anim == 3
            || anim == 0x4e
            || anim == 0x4f
            || anim == 0x54
            || anim == 0x55
            || anim == 0x56
            || anim == 0x57),
))]
pub fn is_drive_facing_locked_animation(anim: u16) -> bool {
    anim == 3 || (anim >= 0x4e && anim <= 0x4f) || (anim >= 0x54 && anim <= 0x57)
}

/// Chooses the stationary animation to restore when a refused step ends a walk.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        !(r == 2
            || r == 3
            || r == 4
            || r == 0x4e
            || r == 0x4f
            || r == 0x54
            || r == 0x55
            || r == 0x56
            || r == 0x57),
        r != INVALID_LOOPING_ANIM,
))]
pub fn stop_animation(looping_anim: u16) -> u16 {
    if looping_anim != INVALID_LOOPING_ANIM && is_animation_stationary(looping_anim) {
        looping_anim
    } else {
        IDLE_ANIM
    }
}

/// Validates a creature's waypoint cursor transition across one `WalkUpdateLocation` call and returns
/// `(start_idx, len)` of intermediate waypoints crossed (`waypoints[start_idx .. start_idx + len]`).
/// Returns `(0, 0)` whenever the array changed, was empty, misaligned, or did not advance.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.1 <= MAX_CROSSED_WAYPOINTS,
        r.1 > 0 ==> (base_before != 0
            && base_after == base_before
            && count_after == count_before
            && r.0 + r.1 <= count_before as usize),
))]
pub fn crossed_waypoint_range(
    base_before: usize,
    count_before: u16,
    cursor_before: usize,
    base_after: usize,
    count_after: u16,
    cursor_after: usize,
) -> (usize, usize) {
    if base_before == 0 || base_after != base_before || count_before == 0 || count_after != count_before {
        return (0, 0);
    }
    if cursor_before < base_before || cursor_after <= cursor_before {
        return (0, 0);
    }
    let off_before = cursor_before - base_before;
    let off_after = cursor_after - base_before;
    if off_before % WAYPOINT_STRIDE != 0 || off_after % WAYPOINT_STRIDE != 0 {
        return (0, 0);
    }
    let idx_before = off_before / WAYPOINT_STRIDE;
    let idx_after = off_after / WAYPOINT_STRIDE;
    let count = count_before as usize;
    if idx_before >= count || idx_after > count || idx_after <= idx_before {
        return (0, 0);
    }
    let crossed = idx_after - idx_before;
    let capped = if crossed <= MAX_CROSSED_WAYPOINTS {
        crossed
    } else {
        MAX_CROSSED_WAYPOINTS
    };
    (idx_before, capped)
}

/// True when `CNWCCreature::driving` is stale and must be cleared before a server update so stops and
/// click-to-move paths are not dropped by the drive sequence-echo gate.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (creature_driving && (!any_drive_input || free_cam_active)),
))]
pub fn should_clear_stale_driving(
    creature_driving: bool,
    any_drive_input: bool,
    free_cam_active: bool,
) -> bool {
    creature_driving && (!any_drive_input || free_cam_active)
}

/// Desired `CNWCCreature::driving` state after `HandleServerToPlayerCreatureUpdate_Update` finishes.
///
/// While a drive key is held (outside free camera), leaves the engine's post-update flag untouched.
/// When no drive key is held (or free camera is active), `on_creature_update` cleared `driving` on entry so
/// the sequence-echo gate cannot drop stops or click-to-move paths; after the update, `driving` stays clear
/// unless the creature still has active waypoints in a non-forward drive animation (`3`, `0x4e`, `0x4f`,
/// `0x54..=0x57`) that came from a drive (`was_driving || driving_after`). Preserving `driving` across that
/// tail prevents `WalkUpdateLocation` from turning the creature into its sidestep/backpedal travel vector.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        (any_drive_input && !free_cam_active) ==> (r == driving_after),
        (!any_drive_input || free_cam_active) ==> (r <==> (
            (was_driving || driving_after)
            && has_waypoints_after
            && (anim_after == 3
                || anim_after == 0x4e
                || anim_after == 0x4f
                || anim_after == 0x54
                || anim_after == 0x55
                || anim_after == 0x56
                || anim_after == 0x57)
        )),
))]
pub fn post_update_driving(
    was_driving: bool,
    driving_after: bool,
    any_drive_input: bool,
    free_cam_active: bool,
    anim_after: u16,
    has_waypoints_after: bool,
) -> bool {
    if any_drive_input && !free_cam_active {
        driving_after
    } else {
        (was_driving || driving_after)
            && has_waypoints_after
            && is_drive_facing_locked_animation(anim_after)
    }
}

/// True when a desired-position change moved strictly between `(0, MAX_STEP)` in the XY plane.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn is_step_2d(ax: f32, ay: f32, bx: f32, by: f32) -> bool {
    let dx = bx - ax;
    let dy = by - ay;
    let d2 = dx * dx + dy * dy;
    d2 > 0.0 && d2 < MAX_STEP * MAX_STEP
}

/// True when a polyline sub-segment has non-degenerate horizontal length (`> 1e-5 m`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn is_substep_2d(ax: f32, ay: f32, bx: f32, by: f32) -> bool {
    let dx = bx - ax;
    let dy = by - ay;
    dx * dx + dy * dy > 1e-10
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

        assert!(!is_substep_2d(1.0, 2.0, 1.0, 2.0));
        assert!(!is_substep_2d(1.0, 2.0, 1.000001, 2.0));
        assert!(is_substep_2d(1.0, 2.0, 1.001, 2.0));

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

    #[test]
    fn test_mode_and_animation_helpers() {
        assert_eq!(step_test_mode(false), StepTestMode::DoorsOnly);
        assert_eq!(step_test_mode(true), StepTestMode::FullLine);

        for anim in [2u16, 3, 4, 0x4e, 0x4f, 0x54, 0x55, 0x56, 0x57] {
            assert!(!is_animation_stationary(anim), "anim {anim:#x} should be locomotion");
            assert_eq!(stop_animation(anim), IDLE_ANIM);
        }
        for anim in [3u16, 0x4e, 0x4f, 0x54, 0x55, 0x56, 0x57] {
            assert!(
                is_drive_facing_locked_animation(anim),
                "anim {anim:#x} should lock facing during drive"
            );
        }
        for anim in [0u16, 1, 2, 4, 5, 0x22, 0x4d, 0x50, 0x53, 0x58] {
            assert!(
                !is_drive_facing_locked_animation(anim),
                "anim {anim:#x} should not lock facing"
            );
        }
        for anim in [0u16, 1, 5, 0x22, 0x4d, 0x50, 0x53, 0x58] {
            assert!(is_animation_stationary(anim), "anim {anim:#x} should be stationary");
            assert_eq!(stop_animation(anim), anim);
        }
        assert_eq!(stop_animation(INVALID_LOOPING_ANIM), IDLE_ANIM);
    }

    #[test]
    fn crossed_waypoint_range_validates_bounds_and_alignment() {
        let base = 0x1000usize;
        // Same cursor: no intermediate corners crossed.
        assert_eq!(crossed_waypoint_range(base, 4, base, base, 4, base), (0, 0));
        // Crossed wp[0] and now heading to wp[1].
        assert_eq!(
            crossed_waypoint_range(base, 4, base, base, 4, base + WAYPOINT_STRIDE),
            (0, 1)
        );
        // Crossed wp[1] and wp[2] during a frame hitch, now at wp[3].
        assert_eq!(
            crossed_waypoint_range(
                base,
                4,
                base + WAYPOINT_STRIDE,
                base,
                4,
                base + 3 * WAYPOINT_STRIDE
            ),
            (1, 2)
        );
        // Array reallocated or count changed -> reject.
        assert_eq!(
            crossed_waypoint_range(base, 4, base, base + 0x100, 4, base + 0x100 + WAYPOINT_STRIDE),
            (0, 0)
        );
        assert_eq!(
            crossed_waypoint_range(base, 4, base, base, 3, base + WAYPOINT_STRIDE),
            (0, 0)
        );
        // Misaligned or out of range -> reject.
        assert_eq!(
            crossed_waypoint_range(base, 4, base + 4, base, 4, base + WAYPOINT_STRIDE),
            (0, 0)
        );
        assert_eq!(
            crossed_waypoint_range(base, 4, base, base, 4, base + 5 * WAYPOINT_STRIDE),
            (0, 0)
        );
        // Capped at MAX_CROSSED_WAYPOINTS.
        assert_eq!(
            crossed_waypoint_range(base, 200, base, base, 200, base + 100 * WAYPOINT_STRIDE),
            (0, MAX_CROSSED_WAYPOINTS)
        );
    }

    #[test]
    fn stale_driving_clear_predicate() {
        assert!(!should_clear_stale_driving(false, false, false));
        assert!(!should_clear_stale_driving(true, true, false));
        assert!(should_clear_stale_driving(true, false, false));
        assert!(should_clear_stale_driving(true, true, true));
        assert!(should_clear_stale_driving(true, false, true));
    }

    #[test]
    fn post_update_driving_preserves_sidestep_and_clears_stops_and_forward_walks() {
        // Active drive input (outside free cam): keep engine's post-update value unchanged.
        assert!(post_update_driving(false, true, true, false, 4, true));
        assert!(!post_update_driving(true, false, true, false, 0x4f, true));

        // Key released mid-sidestep/diagonal/backpedal:
        // - Non-movement or smooth-arrival update (was_driving=true, driving_after=false): restore driving.
        for anim in [3u16, 0x4e, 0x4f, 0x54, 0x55, 0x56, 0x57] {
            assert!(post_update_driving(true, false, false, false, anim, true));
            // Late in-flight drive update (was_driving=false, driving_after=true): keep driving.
            assert!(post_update_driving(false, true, false, false, anim, true));
            // Same in free cam so photo mode does not spin the character mid-sidestep.
            assert!(post_update_driving(true, false, true, true, anim, true));
            // No remaining waypoints: clear driving.
            assert!(!post_update_driving(true, true, false, false, anim, false));
            // Non-driving walk (e.g., short click-to-move reverse step): never turn driving on.
            assert!(!post_update_driving(false, false, false, false, anim, true));
        }

        // Stationary stop or forward walk/run (click-to-move or late forward drive): clear driving.
        for anim in [0u16, 1, 2, 4] {
            assert!(!post_update_driving(true, true, false, false, anim, true));
            assert!(!post_update_driving(true, false, false, false, anim, true));
            assert!(!post_update_driving(false, true, false, false, anim, true));
            assert!(!post_update_driving(true, true, false, false, anim, false));
        }
    }
}
