//! The alpha-to-coverage layer's decisions on Vulkan (`cx_alloy::cover` records the pass; this is what it decides
//! with): the program slots, the multisample count the layer runs at, whether a frame runs it, and when an idle
//! layer gives its targets back. Verus-specified.

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

/// The program slots (`cx_alloy::cover::SLOT_*`, the shim's `RustHost.CoverSlot*`): the depth seed and the resolve,
/// both reflected full-screen programs. A slot's bit in a `NEED_PROGRAMS` answer is `1 << slot`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SLOT_SEED: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SLOT_RESOLVE: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SLOTS: usize = 2;

/// Frames with no coverage tail before the multisampled pair goes, as GL's layer frees its own.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const IDLE_FRAMES: i32 = 600;

/// What a frame does with the layer: nothing at all (a capture: the idle count does not move either), count an
/// idle frame (no tail, or the knob is off), or run it.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ARM_SKIP: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ARM_IDLE: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ARM_RUN: u8 = 2;

/// The sample count the layer runs at: the knob's `requested` count halved until the device's `limit` takes it;
/// 0 (no layer) when either is below 2 or halving leaves less than 2.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        (requested < 2 || limit < 2) ==> r == 0,
        (requested >= 2 && limit >= requested) ==> r == requested,
        r == 0 || (2 <= r && r <= limit && r <= requested),
))]
pub fn cover_samples(requested: i32, limit: i32) -> i32 {
    if requested < 2 || limit < 2 {
        return 0;
    }
    let mut r = requested;
    while r > limit {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([2 <= limit, 1 <= r, r <= requested, limit >= requested ==> r == requested]);
            verus_builtin::decreases(r);
        });
        r /= 2;
    }
    if r >= 2 { r } else { 0 }
}

/// What a frame does with the layer: a capture skips it outright; a frame with no coverage tail (`has_tail`) or
/// with the knob off (`knob`) counts as idle; otherwise it runs.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        capturing ==> r == ARM_SKIP,
        (!capturing && !(has_tail && knob)) ==> r == ARM_IDLE,
        (!capturing && has_tail && knob) ==> r == ARM_RUN,
))]
pub fn arm(capturing: bool, has_tail: bool, knob: bool) -> u8 {
    if capturing {
        ARM_SKIP
    } else if !has_tail || !knob {
        ARM_IDLE
    } else {
        ARM_RUN
    }
}

/// The idle count after one more idle frame with the targets held (`held`): it only counts while there is something
/// to give back, and stops at [`IDLE_FRAMES`].
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        !held ==> r == idling,
        (held && idling < IDLE_FRAMES) ==> r == idling + 1,
        (held && idling >= IDLE_FRAMES) ==> r == idling,
))]
pub fn idle_tick(idling: i32, held: bool) -> i32 {
    if held && idling < IDLE_FRAMES { idling + 1 } else { idling }
}

/// The held targets go back after [`IDLE_FRAMES`] idle frames.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (held && idling >= IDLE_FRAMES),
))]
pub fn idle_release(idling: i32, held: bool) -> bool {
    held && idling >= IDLE_FRAMES
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn samples_halve_to_the_limit() {
        assert_eq!(cover_samples(0, 8), 0);
        assert_eq!(cover_samples(1, 8), 0);
        assert_eq!(cover_samples(4, 1), 0);
        assert_eq!(cover_samples(4, 0), 0);
        assert_eq!(cover_samples(2, 8), 2);
        assert_eq!(cover_samples(4, 8), 4);
        assert_eq!(cover_samples(8, 8), 8);
        assert_eq!(cover_samples(8, 4), 4);
        assert_eq!(cover_samples(8, 2), 2);
        assert_eq!(cover_samples(4, 2), 2);
        assert_eq!(cover_samples(3, 2), 0);
        assert_eq!(cover_samples(i32::MAX, 2), 0);
        assert_eq!(cover_samples(i32::MAX, i32::MAX), i32::MAX);
    }

    #[test]
    fn a_capture_skips_and_no_tail_idles() {
        assert_eq!(arm(true, true, true), ARM_SKIP);
        assert_eq!(arm(true, false, false), ARM_SKIP);
        assert_eq!(arm(false, false, true), ARM_IDLE);
        assert_eq!(arm(false, true, false), ARM_IDLE);
        assert_eq!(arm(false, true, true), ARM_RUN);
    }

    #[test]
    fn idle_counts_only_while_held_and_releases_at_the_limit() {
        assert_eq!(idle_tick(5, false), 5);
        assert_eq!(idle_tick(5, true), 6);
        assert_eq!(idle_tick(IDLE_FRAMES, true), IDLE_FRAMES);
        let mut n = 0;
        let mut frames = 0;
        while !idle_release(n, true) {
            n = idle_tick(n, true);
            frames += 1;
        }
        assert_eq!(frames, IDLE_FRAMES);
        assert!(!idle_release(IDLE_FRAMES, false));
    }
}
