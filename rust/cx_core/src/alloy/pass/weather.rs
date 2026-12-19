//! The precipitation cull's integer decisions (`cx_alloy::weather` records it; this is what it decides with): the
//! command words each frame's cull starts from, its workgroups, the period its commands are read back on, and when the
//! record cap is said to have bound; and the fall step a cull streaks its drops by. Verus-specified, bar the float.

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

/// The most survivors one command keeps (`CX_WX_REC_CAP` in `cx_wx_cull`): a ceiling on the drops drawn, not on
/// the field. A frame that would keep more draws an arbitrary subset.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const REC_CAP: u32 = 1 << 17;

/// The first record the roof drips take: past the most the fall can keep.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DRIP_BASE: u32 = REC_CAP;

/// The command buffer's words: two four-word draw commands (the fall's, then the drips'), then what each wanted
/// before the cap.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CMD_WORDS: usize = 10;

/// Lattice points one cull workgroup walks (`local_size_x` of `cx_wx_cull`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GROUP: i32 = 64;

/// How often, in frames that culled, the commands are read back to see whether the cap bound.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SAMPLE_PERIOD: u32 = 30;

/// The words every frame's cull starts from: each command draws a four-vertex strip per kept record, none kept yet,
/// the fall's records from 0 and the drips' from [`DRIP_BASE`], and nothing wanted.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r[0] == 4 && r[1] == 0 && r[2] == 0 && r[3] == 0,
        r[4] == 4 && r[5] == 0 && r[6] == 0 && r[7] == DRIP_BASE,
        r[8] == 0 && r[9] == 0,
))]
pub fn cmd_reset() -> [u32; CMD_WORDS] {
    [4, 0, 0, 0, 4, 0, 0, DRIP_BASE, 0, 0]
}

/// The culls counted after one more, kept in `1..=i32::MAX` so the count stays a nonzero sample generation the
/// shim's completion callback carries as an `int`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        1 <= r && r <= i32::MAX as u32,
        (frames < i32::MAX as u32) ==> r == frames + 1,
))]
pub fn next_frame(frames: u32) -> u32 {
    if frames < i32::MAX as u32 { frames + 1 } else { 1 }
}

/// Whether the cull counted as `frames` copies its commands back: every [`SAMPLE_PERIOD`]th, and only while no
/// earlier copy (`in_flight`, 0 = none) is still to land.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (frames % SAMPLE_PERIOD == 0 && in_flight == 0),
))]
pub fn sample_due(frames: u32, in_flight: u32) -> bool {
    frames % SAMPLE_PERIOD == 0 && in_flight == 0
}

/// The most survivors either command wanted in a landed sample (words 8 and 9).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r >= fall && r >= drips,
        r == fall || r == drips,
))]
pub fn wanted(fall: u32, drips: u32) -> u32 {
    if fall >= drips { fall } else { drips }
}

/// Whether a sample that wanted `wanted` survivors is the first to find the cap binding, which is said once.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (!logged && wanted > REC_CAP),
))]
pub fn cap_says(wanted: u32, logged: bool) -> bool {
    !logged && wanted > REC_CAP
}

/// Metres the field fell between two culls at speed 1: the phase's move from `last` to `now` across its `wrap`;
/// 0 unless a cull ran last frame (`had`) and runs now (`culls`), so a drop that just appeared does not streak, and
/// 0 for a move past half the wrap (a jump, not a fall) or a phase that is not finite.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn fall_step(now: f64, last: f64, wrap: f64, had: bool, culls: bool) -> f32 {
    if !(now.is_finite() && last.is_finite() && wrap.is_finite()) {
        return 0.0;
    }
    let mut d = now - last;
    if d < 0.0 {
        d += wrap;
    }
    if had && culls && d < wrap * 0.5 { d as f32 } else { 0.0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_cull_starts_from_two_empty_strip_commands() {
        let w = cmd_reset();
        assert_eq!(w, [4, 0, 0, 0, 4, 0, 0, REC_CAP, 0, 0]);
        assert_eq!(DRIP_BASE, 131_072);
    }

    #[test]
    fn the_count_wraps_to_one_never_zero() {
        assert_eq!(next_frame(0), 1);
        assert_eq!(next_frame(29), 30);
        assert_eq!(next_frame(i32::MAX as u32 - 1), i32::MAX as u32);
        assert_eq!(next_frame(i32::MAX as u32), 1);
        assert_eq!(next_frame(u32::MAX), 1);
    }

    #[test]
    fn a_sample_every_thirtieth_cull_and_one_at_a_time() {
        assert!(sample_due(30, 0));
        assert!(sample_due(60, 0));
        assert!(!sample_due(31, 0));
        assert!(!sample_due(60, 30), "the copy taken at 30 has not landed");
    }

    #[test]
    fn the_cap_is_said_once_when_either_command_wanted_past_it() {
        assert_eq!(wanted(5, 9), 9);
        assert_eq!(wanted(9, 5), 9);
        assert!(!cap_says(REC_CAP, false), "exactly the cap kept everything");
        assert!(cap_says(REC_CAP + 1, false));
        assert!(!cap_says(REC_CAP + 1, true));
    }

    #[test]
    fn the_fall_step_crosses_the_wrap_and_skips_a_fresh_or_jumped_field() {
        assert_eq!(fall_step(3.5, 3.0, 100.0, true, true), 0.5);
        assert_eq!(fall_step(0.25, 99.75, 100.0, true, true), 0.5, "across the wrap");
        assert_eq!(fall_step(3.5, 3.0, 100.0, false, true), 0.0, "no cull last frame");
        assert_eq!(fall_step(3.5, 3.0, 100.0, true, false), 0.0, "no cull now");
        assert_eq!(fall_step(60.0, 3.0, 100.0, true, true), 0.0, "a jump past half the wrap");
        assert_eq!(fall_step(f64::NAN, 3.0, 100.0, true, true), 0.0);
    }
}
