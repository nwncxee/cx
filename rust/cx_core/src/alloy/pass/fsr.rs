//! FSR 3.1's frame terms (`cx_alloy::fsr` records the upscale; this is what it decides with): the jitter in render
//! pixels, the frame time FSR takes, when the history starts over, and when the exposure image is written. The
//! integer and boolean decisions are Verus-specified; the float terms are plain functions with tests.

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

use crate::math::scalar::min_f32;

/// The frame time FSR takes while the engine's clock is unresolved, in milliseconds.
pub const FALLBACK_MS: f32 = 16.7;
/// The longest frame FSR is told of, in milliseconds: a hitch past it would wash the history out.
pub const LONGEST_MS: f32 = 100.0;

/// A jitter of `ndc` (NDC units) along a `size`-texel side, in render pixels. Alloy's targets hold rows bottom-up,
/// the way NDC y runs, so both axes take it with no flip.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn pixel_jitter(ndc: f32, size: i32) -> f32 {
    ndc * size as f32 * 0.5
}

/// The frame time FSR takes: the game's frame `delta_s` seconds, never past [`LONGEST_MS`], and [`FALLBACK_MS`]
/// while the engine's clock is not `ready`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn frame_ms(ready: bool, delta_s: f32) -> f32 {
    if ready { min_f32(delta_s * 1000.0, LONGEST_MS) } else { FALLBACK_MS }
}

/// Does this dispatch start FSR's history over: the first after an area edge (a new `epoch` of the area clock) or a
/// revoke (`taken` 0, which no epoch is), and none after it in the same area.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> taken != epoch,
))]
pub fn resets(taken: u64, epoch: u64) -> bool {
    taken != epoch
}

/// Is the exposure image written this frame: never written yet, its contents lost to a move back into device memory,
/// or `post.exposure` changed since (`set` NaN before the first).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn exposure_due(set: f32, now: f32, moved: bool) -> bool {
    moved || set != now
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jitter_is_half_a_side_per_ndc_unit() {
        assert_eq!(pixel_jitter(0.01, 1000), 5.0);
        assert_eq!(pixel_jitter(-0.002, 500), -0.5);
    }

    #[test]
    fn frame_time_is_held_under_a_hitch_and_guessed_before_the_clock() {
        assert!((frame_ms(true, 0.0166) - 16.6).abs() < 1e-4);
        assert_eq!(frame_ms(true, 0.5), LONGEST_MS);
        assert_eq!(frame_ms(false, 0.5), FALLBACK_MS);
    }

    #[test]
    fn the_history_starts_over_once_an_area() {
        assert!(resets(0, 7));
        assert!(!resets(7, 7));
        assert!(resets(7, 8));
    }

    #[test]
    fn exposure_is_written_on_change_or_loss() {
        assert!(exposure_due(f32::NAN, 1.0, false));
        assert!(!exposure_due(1.0, 1.0, false));
        assert!(exposure_due(1.0, 1.0, true));
        assert!(exposure_due(1.0, 1.5, false));
    }
}
