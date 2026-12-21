//! The SSAO pass's integer and frame-order decisions (`cx_alloy::ssao` records the pass; this is what it decides
//! with): the visibility extent under `post.halfres`, the compute grid, when a view is the frame's first, when the
//! accumulator runs and when its history carries on from the frame before. Verus-specified; the float terms of the
//! block (radius cap, history weight) live with the recorder.

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

/// The half-depth copy's workgroup side (`local_size_x/y` of the compute stage the shim compiles).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GROUP_SIDE: i32 = 8;

/// The accumulator's noise rotates over this many frames (`Frame` in the block is `seq & (NOISE_FRAMES - 1)`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const NOISE_FRAMES: i32 = 64;

/// One side of the visibility target: the frame's, or half of it rounded up under `post.halfres`. Written as
/// `src / 2 + src % 2` so a side near `i32::MAX` cannot overflow, which `(src + 1) / 2` would.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        !half ==> r == src,
        (half && src > 0) ==> (r > 0 && r <= src && r * 2 >= src && r * 2 - src <= 1),
        (half && src <= 0) ==> r <= 0,
))]
pub fn target_side(src: i32, half: bool) -> i32 {
    if !half || src <= 0 {
        return if half { 0 } else { src };
    }
    src / 2 + src % 2
}

/// Workgroups covering `n` texels along one side, `GROUP_SIDE` to a group; 0 for an empty side.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        n <= 0 ==> r == 0,
        n > 0 ==> (r > 0 && r * 8 >= n && (r - 1) * 8 < n),
))]
pub fn groups(n: i32) -> i32 {
    if n <= 0 {
        return 0;
    }
    n / GROUP_SIDE + if n % GROUP_SIDE == 0 { 0 } else { 1 }
}

/// Is this the frame's first world view: a frame records the pass once per view, and only the first moves the
/// history on.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures r == (prev_seq != seq),
))]
pub fn first_view_of_frame(prev_seq: i32, seq: i32) -> bool {
    prev_seq != seq
}

/// Does the pass record at all: not stood down, wanted (the game's option and `ao.on`), and over a depth the
/// prepass filled this frame.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures r == (!failed && active && depth_filled && !depth_null),
))]
pub fn should_run(failed: bool, active: bool, depth_filled: bool, depth_null: bool) -> bool {
    !failed && active && depth_filled && !depth_null
}

/// Does the accumulator run this view: it built, the view-projection inverts (so the history reprojects), and
/// this is the frame's first view (a second view would blend one frame twice).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures r == (has_program && reprojects && first),
))]
pub fn accumulates(has_program: bool, reprojects: bool, first: bool) -> bool {
    has_program && reprojects && first
}

/// Does this frame blend with the history rather than start it: it accumulates, the history was kept, and it is
/// exactly one frame old. `prev_seq + 1 == seq` is compared without the `+ 1`, so `prev_seq == i32::MAX` cannot
/// overflow.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures r == (accumulating && history_valid && (prev_seq as int) + 1 == (seq as int)),
))]
pub fn history_continues(accumulating: bool, history_valid: bool, prev_seq: i32, seq: i32) -> bool {
    accumulating && history_valid && seq > i32::MIN && prev_seq == seq - 1
}

/// The block's `Frame`: the noise rotation the accumulator averages over (`seq` modulo [`NOISE_FRAMES`], kept
/// non-negative by the mask), 0 for a single-frame estimate.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        0 <= r && r < 64,
        !accumulating ==> r == 0,
))]
pub fn noise_frame(accumulating: bool, seq: i32) -> i32 {
    if !accumulating {
        return 0;
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(0 <= (seq & 63i32) && (seq & 63i32) < 64) by (bit_vector);
    }
    seq & 63
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn target_side_halves_rounding_up() {
        assert_eq!(target_side(1919, false), 1919);
        assert_eq!(target_side(1919, true), 960);
        assert_eq!(target_side(1920, true), 960);
        assert_eq!(target_side(1, true), 1);
        assert_eq!(target_side(i32::MAX, true), 1 << 30);
        assert_eq!(target_side(0, true), 0);
        assert_eq!(target_side(-4, true), 0);
        assert_eq!(target_side(-4, false), -4);
    }

    #[test]
    fn groups_cover_the_side() {
        assert_eq!(groups(0), 0);
        assert_eq!(groups(1), 1);
        assert_eq!(groups(8), 1);
        assert_eq!(groups(9), 2);
        assert_eq!(groups(960), 120);
        assert_eq!(groups(i32::MAX), i32::MAX / 8 + 1);
    }

    #[test]
    fn history_continues_only_from_the_frame_before() {
        assert!(history_continues(true, true, 41, 42));
        assert!(!history_continues(true, true, 40, 42));
        assert!(!history_continues(true, false, 41, 42));
        assert!(!history_continues(false, true, 41, 42));
        assert!(!history_continues(true, true, i32::MAX, i32::MIN));
        assert!(!history_continues(true, true, -2, i32::MIN));
    }

    #[test]
    fn frame_order_decisions() {
        assert!(first_view_of_frame(-2, 0));
        assert!(!first_view_of_frame(7, 7));
        assert!(accumulates(true, true, true));
        assert!(!accumulates(true, true, false));
        assert!(!accumulates(true, false, true));
        assert!(should_run(false, true, true, false));
        assert!(!should_run(true, true, true, false));
        assert!(!should_run(false, true, true, true));
        assert_eq!(noise_frame(true, 130), 2);
        assert_eq!(noise_frame(true, -1), 63);
        assert_eq!(noise_frame(false, 130), 0);
    }
}
