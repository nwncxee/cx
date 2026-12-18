//! The sky-visibility bake's integer decisions (`cx_alloy::sky_view` records the bake; this is what it decides
//! with): the map's side, the dispatch grid, and whether a loose member the shim reflected out of the stage's
//! SPIR-V lies inside the block the pass uploads. Verus-specified.

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

/// The map's side, in texels (C# `SkyView.MapSize`): one size for every area, the fit is the area's own extent.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAP_SIZE: i32 = 1024;

/// The bake's workgroup side, `cx_skybake`'s `local_size_x/y` (C# `SkyView.Group`, pinned by its self-check).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GROUP: i32 = 8;

/// The largest loose block the pass uploads, in bytes: the shipped stage's is 32.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BLOCK_CAP: i32 = 256;

/// Workgroups covering `n` texels along one side, `GROUP` to a group; 0 for an empty side.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        n <= 0 ==> r == 0,
        n > 0 ==> (r > 0 && r * 8 >= n && (r - 1) * 8 < n),
))]
pub fn groups(n: i32) -> i32 {
    if n <= 0 {
        return 0;
    }
    n / GROUP + if n % GROUP == 0 { 0 } else { 1 }
}

/// Does a `size`-byte member at byte `at` lie whole inside a `bytes`-byte block? A member the stage does not
/// declare reflects as `at < 0`: false, so its write is skipped. Written as `at <= bytes - size` so no sum can
/// overflow.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures r == (at >= 0 && size >= 0 && bytes >= 0 && (at as int) + (size as int) <= (bytes as int)),
))]
pub fn member_fits(at: i32, size: i32, bytes: i32) -> bool {
    at >= 0 && size >= 0 && bytes >= 0 && at <= bytes - size
}

/// Can the pass upload a loose block of `bytes`: within [`BLOCK_CAP`] and a whole number of words (an update
/// is word-sized). 0 is a stage that declares no loose block.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures r == (bytes >= 0 && bytes <= 256 && bytes % 4 == 0),
))]
pub fn block_fits(bytes: i32) -> bool {
    bytes >= 0 && bytes <= BLOCK_CAP && bytes % 4 == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_map_takes_128_groups_a_side() {
        assert_eq!(groups(MAP_SIZE), 128);
        assert_eq!(groups(0), 0);
        assert_eq!(groups(-3), 0);
        assert_eq!(groups(9), 2);
        assert_eq!(groups(i32::MAX), i32::MAX / 8 + 1);
    }

    #[test]
    fn a_member_fits_only_whole() {
        assert!(member_fits(0, 8, 32));
        assert!(member_fits(24, 8, 32));
        assert!(!member_fits(28, 8, 32), "a member running past the block");
        assert!(!member_fits(-1, 8, 32), "an undeclared member");
        assert!(!member_fits(i32::MAX, 8, i32::MAX), "no overflow at the top");
        assert!(!member_fits(0, 8, 0), "no block");
    }

    #[test]
    fn a_block_fits_within_the_cap_in_words() {
        assert!(block_fits(0) && block_fits(32) && block_fits(BLOCK_CAP));
        assert!(!block_fits(BLOCK_CAP + 4) && !block_fits(30) && !block_fits(-4));
    }
}
