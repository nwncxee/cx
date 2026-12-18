//! The camera history's frame-order decisions (`cx_alloy::motion` holds the matrices; this is what it decides
//! with): when this frame's clean camera becomes the next frame's previous one, when the field's previous camera
//! and world clock are taken, and which clock a late sweep evaluates last frame's sway at. Verus-specified.

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

/// The wrap `CxClock` applies to the world clock: across it last frame's number is the larger one.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CLOCK_WRAP: i32 = 3_600_000;

/// Does the queued camera roll into the history: one is queued, and it is not the frame that rolled last (a second
/// armed pass in one frame must not roll it twice).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures r == (has_pending && (!has_last || pending_seq != last_seq)),
))]
pub fn rolls(has_pending: bool, has_last: bool, last_seq: i32, pending_seq: i32) -> bool {
    has_pending && (!has_last || pending_seq != last_seq)
}

/// Is this the field's first note this frame: the camera and clock it reprojects against are taken once, before
/// the roll advances the camera.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures r == (!has_seq || seq != last_seq),
))]
pub fn field_takes(has_seq: bool, last_seq: i32, seq: i32) -> bool {
    !has_seq || seq != last_seq
}

/// The world clock last frame's field stood at: the kept clock, or this frame's own on the first frame and on the
/// frame the clock wraps (a zero sway step rather than a whole period).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        !has_clock ==> r == clock,
        (r == clock || r == prev),
))]
pub fn field_prev_clock(has_clock: bool, prev: i32, clock: i32) -> i32 {
    let p = if has_clock { prev } else { clock };
    if clock % CLOCK_WRAP < p % CLOCK_WRAP { clock } else { p }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rolls_once_per_frame() {
        assert!(rolls(true, false, 0, 3));
        assert!(rolls(true, true, 2, 3));
        assert!(!rolls(true, true, 3, 3));
        assert!(!rolls(false, false, 0, 3));
    }

    #[test]
    fn field_clock_steps_zero_on_reset_and_wrap() {
        assert_eq!(field_prev_clock(false, 0, 1000), 1000);
        assert_eq!(field_prev_clock(true, 1000, 1040), 1000);
        assert_eq!(field_prev_clock(true, 1080, 3_600_040), 3_600_040);
        assert_eq!(field_prev_clock(true, 3_599_990, 3_600_040), 3_600_040);
        assert!(field_takes(false, 0, 0));
        assert!(!field_takes(true, 2, 2));
        assert!(field_takes(true, 2, 3));
    }
}
