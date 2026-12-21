//! The water snapshot's decisions (`cx_alloy::water` records them; this is what it decides with): which halves of
//! the scene a snapshot copies, whether the water class takes one this frame, and when the pair is made again.
//! Verus-specified.

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

/// What a snapshot does, one bit each: copy the scene colour, copy the scene depth, and hand what it copied over
/// for sampling after.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const COPY_COLOUR: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const COPY_DEPTH: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const READ: u8 = 4;
/// The water class's own snapshot: both halves, handed over (the splashes, the fluid tiles and the content
/// shaders all read them).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CLASS: u8 = 7;

/// Stock water draws only with its program built and `solid_noise` mirrored: the wave field is that texture at four
/// scales, and without it the waves have no amplitude.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (stock_prog && noise),
))]
pub fn noise_ready(stock_prog: bool, noise: bool) -> bool {
    stock_prog && noise
}

/// Whether the class takes its snapshot this frame: a hosted `sample_framebuffer 2` content batch reads it whatever
/// the noise, stock water only when it draws.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (any_hosted || noise_ready),
))]
pub fn takes(any_hosted: bool, noise_ready: bool) -> bool {
    any_hosted || noise_ready
}

/// Whether a frame says, once, that stock water sits out for want of `solid_noise`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (any_stock && !noise),
))]
pub fn noise_missing(any_stock: bool, noise: bool) -> bool {
    any_stock && !noise
}

/// Whether the pair is made again for a `w` x `h` frame: a size it does not hold, or a half missing.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (!held || have_w != w || have_h != h),
))]
pub fn remake(held: bool, have_w: i32, have_h: i32, w: i32, h: i32) -> bool {
    !held || have_w != w || have_h != h
}

/// The images a snapshot hands over for sampling: the halves it copied, none without `READ`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <= 2,
        mode & READ == 0 ==> r == 0,
        mode & READ != 0 ==> r == (if mode & COPY_COLOUR != 0 { 1u32 } else { 0u32 }) + (if mode & COPY_DEPTH != 0 { 1u32 } else { 0u32 }),
))]
pub fn reads(mode: u8) -> u32 {
    if mode & READ == 0 {
        return 0;
    }
    let c: u32 = if mode & COPY_COLOUR != 0 { 1 } else { 0 };
    let d: u32 = if mode & COPY_DEPTH != 0 { 1 } else { 0 };
    c + d
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stock_water_needs_both_its_program_and_the_noise() {
        assert!(!noise_ready(false, true));
        assert!(!noise_ready(true, false));
        assert!(noise_ready(true, true));
    }

    #[test]
    fn hosted_content_takes_the_snapshot_without_noise() {
        assert!(takes(true, false));
        assert!(takes(false, true));
        assert!(!takes(false, false));
    }

    #[test]
    fn the_noise_line_is_for_stock_water_only() {
        assert!(noise_missing(true, false));
        assert!(!noise_missing(false, false));
        assert!(!noise_missing(true, true));
    }

    #[test]
    fn the_pair_is_made_again_only_for_a_new_size_or_a_missing_half() {
        assert!(remake(false, 64, 64, 64, 64));
        assert!(remake(true, 64, 64, 64, 32));
        assert!(remake(true, 64, 64, 32, 64));
        assert!(!remake(true, 64, 64, 64, 64));
    }

    #[test]
    fn only_a_read_hands_the_copies_over() {
        assert_eq!(reads(CLASS), 2);
        assert_eq!(reads(COPY_DEPTH | READ), 1);
        assert_eq!(reads(COPY_COLOUR | COPY_DEPTH), 0);
        assert_eq!(reads(READ), 0);
    }
}
