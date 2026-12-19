//! The fluid effects' decisions (`cx_alloy::fluid_fx` records them; this is what it decides with): the two steps
//! the pass records, each at its own point of the frame -- the splash particles drawn indirect after the water and
//! the underwater lens drawn over the whole frame late in it -- whether a step draws, and what it draws. Verus-specified.

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

/// The splash and drip particles: strips the particle stage counts into the command buffer, drawn indirect over the
/// scene colour, the reactive mask and the scene depth.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STEP_SPLASH: u8 = 1;
/// The underwater lens: one fullscreen triangle over the scene colour and the reactive mask, no depth.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STEP_LENS: u8 = 2;

/// The vertices of the lens's one triangle, which covers the whole frame.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LENS_VERTS: i32 = 3;

/// The indirect commands the splash draws from the head of its command buffer: one, which the particle stage fills.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SPLASH_DRAWS: i32 = 1;

/// Whether `step` names one of the pass's steps.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (step == 1u8 || step == 2u8),
))]
pub fn known(step: u8) -> bool {
    step == STEP_SPLASH || step == STEP_LENS
}

/// Whether a step draws this frame: a known one, over a frame that is not empty, with its program held and its loose
/// block staged (a negative offset is none staged).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == ((step == 1u8 || step == 2u8) && w > 0 && h > 0 && prog != 0 && loose_at >= 0),
))]
pub fn draws(step: u8, w: i32, h: i32, prog: u64, loose_at: i32) -> bool {
    known(step) && w > 0 && h > 0 && prog != 0 && loose_at >= 0
}

/// Whether a step draws over the scene depth: the splash tests against it (and never writes it); the lens covers the
/// whole frame untested.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (step == 1u8),
))]
pub fn depth_tested(step: u8) -> bool {
    step == STEP_SPLASH
}

/// Whether a step keeps the scene colour under it: the splash blends over it; the lens reads the snapshot's copy and
/// writes every texel, so what was there is not loaded.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (step != 2u8),
))]
pub fn loads_colour(step: u8) -> bool {
    step != STEP_LENS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_step_draws_only_with_a_frame_a_program_and_a_block() {
        assert!(draws(STEP_SPLASH, 32, 32, 7, 0));
        assert!(draws(STEP_LENS, 1, 1, 7, 256));
        assert!(!draws(0, 32, 32, 7, 0));
        assert!(!draws(3, 32, 32, 7, 0));
        assert!(!draws(STEP_SPLASH, 0, 32, 7, 0));
        assert!(!draws(STEP_LENS, 32, -1, 7, 0));
        assert!(!draws(STEP_SPLASH, 32, 32, 0, 0));
        assert!(!draws(STEP_LENS, 32, 32, 7, -1));
    }

    #[test]
    fn only_the_splash_tests_depth_and_only_the_lens_drops_the_colour() {
        assert!(depth_tested(STEP_SPLASH) && !depth_tested(STEP_LENS));
        assert!(loads_colour(STEP_SPLASH) && !loads_colour(STEP_LENS));
        assert!(known(STEP_SPLASH) && known(STEP_LENS) && !known(0));
    }
}
