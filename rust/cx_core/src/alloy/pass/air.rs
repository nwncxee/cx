//! The air pass's decisions (`cx_alloy::air` records them; this is what it decides with): which of its steps a
//! frame records, how many images the lift reads after the march, and the march's workgroup side. Verus-specified.

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

/// Texels one workgroup of the dust march covers along each side (`local_size_x` and `local_size_y` of
/// `cx_airdust_cs`, the deferred path's group).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GROUP: i32 = 16;

/// The steps a frame records, one bit each: the dust march and its lift onto the scene, the wind ribbons and the
/// air particles.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STEP_DUST: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STEP_RIBBONS: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STEP_PARTS: u8 = 4;

/// The steps of a frame whose dust stands (`dust`) with `ribbons` ribbons and `parts` particles packed: each list
/// draws only when it holds one. Zero records nothing, not even the arena's upload.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r < 8,
        r == (if dust { 1u8 } else { 0u8 }) + (if ribbons > 0 { 2u8 } else { 0u8 }) + (if parts > 0 { 4u8 } else { 0u8 }),
))]
pub fn steps(dust: bool, ribbons: i32, parts: i32) -> u8 {
    let d: u8 = if dust { STEP_DUST } else { 0 };
    let r: u8 = if ribbons > 0 { STEP_RIBBONS } else { 0 };
    let p: u8 = if parts > 0 { STEP_PARTS } else { 0 };
    d + r + p
}

/// The images the lift and the draws read after the march, handed over for sampling before the render pass: the
/// march's colour and depth, and the scene depth too when it was not copied out (the copy hands itself over).
/// None without the march.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        !dust ==> r == 0,
        dust ==> r == (if depth_copied { 2u32 } else { 3u32 }),
))]
pub fn reads(dust: bool, depth_copied: bool) -> u32 {
    if !dust {
        0
    } else if depth_copied {
        2
    } else {
        3
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_list_draws_only_when_it_holds_one() {
        assert_eq!(steps(false, 0, 0), 0);
        assert_eq!(steps(true, 0, 0), STEP_DUST);
        assert_eq!(steps(false, 3, -1), STEP_RIBBONS);
        assert_eq!(steps(true, 1, 2048), STEP_DUST | STEP_RIBBONS | STEP_PARTS);
    }

    #[test]
    fn the_scene_depth_is_read_only_when_not_copied() {
        assert_eq!(reads(false, false), 0);
        assert_eq!(reads(true, true), 2);
        assert_eq!(reads(true, false), 3);
    }
}
