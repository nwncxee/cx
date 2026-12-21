//! The environment probe's filter decisions on Vulkan (`cx_alloy::probe` owns the cubes and records the filter):
//! the chain's length, each level's dispatch grid, and which level of the capture the box chain reads and writes.
//! Verus-specified.

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

use super::cull::level_side;
use super::ssr::levels;

/// The three program slots (`cx_alloy::probe`, the shim's `RustHost.ProbeSlot*`): `cx_probe_box_c`,
/// `cx_probe_ggx` and `cx_probe_sh`, each compute.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SLOT_BOX: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SLOT_GGX: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SLOT_SH: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SLOTS: u8 = 3;

/// The SH9 block's bytes: nine vec4 and the capture origin (`cx_probe_sh`'s `CxProbeShOut`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SH_BYTES: i32 = 10 * 16;

/// The cube's faces, each level's dispatch depth.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FACES: i32 = 6;

/// The box chain's and the prefilter's workgroup side (their `local_size_x/y`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GROUP: i32 = 8;

/// Levels in a `size`-square chain down to one texel (C# `EnvProbe.MipsOf`): the bit length of the side, 1 for
/// none.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        1 <= r && r <= 32,
        size <= 1 ==> r == 1,
))]
pub fn mips_of(size: i32) -> i32 {
    levels(size, size)
}

/// Workgroups covering one side of a chain level `side` texels wide (`cull::level_side` of the chain's side),
/// [`GROUP`] to a group: never 0, as a level is never below one texel.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r >= 1,
        side <= 1 ==> r == 1,
        side > 0 ==> (r * 8 >= side && (r - 1) * 8 < side),
))]
pub fn level_groups(side: i32) -> i32 {
    if side <= 1 {
        return 1;
    }
    side / GROUP + if side % GROUP == 0 { 0 } else { 1 }
}

/// Workgroups covering level `mip` of a `size`-square chain along one side (C#'s `(max(size >> mip, 1) + 7) / 8`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        0 <= mip && mip < 32,
    ensures
        r >= 1,
))]
pub fn chain_groups(size: i32, mip: i32) -> i32 {
    level_groups(level_side(size, mip))
}

/// The capture level the box chain's storage image at `binding` names while it builds level `mip`: binding 0 is
/// the level written, any other the level below it, which it reads.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        1 <= mip,
    ensures
        binding == 0 ==> r == mip,
        binding != 0 ==> r == mip - 1,
        0 <= r,
))]
pub fn box_level(binding: u32, mip: i32) -> i32 {
    if binding == 0 { mip } else { mip - 1 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chain_runs_down_to_one_texel() {
        assert_eq!((mips_of(128), mips_of(256), mips_of(64)), (8, 9, 7));
        assert_eq!((mips_of(1), mips_of(0), mips_of(-4)), (1, 1, 1));
        assert_eq!(mips_of(100), 7, "a side that is not a power of two counts its bit length");
    }

    #[test]
    fn each_level_takes_8x8_groups_and_never_none() {
        assert_eq!(chain_groups(128, 0), 16);
        assert_eq!(chain_groups(128, 3), 2);
        assert_eq!(chain_groups(128, 4), 1);
        assert_eq!(chain_groups(128, 7), 1);
        assert_eq!(chain_groups(128, 31), 1);
        assert_eq!(chain_groups(100, 0), 13);
        assert_eq!(chain_groups(0, 0), 1);
        assert_eq!((level_groups(9), level_groups(8), level_groups(-1)), (2, 1, 1));
    }

    #[test]
    fn the_box_chain_writes_its_level_and_reads_the_one_below() {
        assert_eq!((box_level(0, 3), box_level(1, 3)), (3, 2));
        assert_eq!(box_level(1, 1), 0);
    }

    #[test]
    fn the_sh_block_is_nine_vec4_and_the_origin() {
        assert_eq!(SH_BYTES, 160);
        assert_eq!((SLOT_BOX, SLOT_GGX, SLOT_SH, SLOTS), (0, 1, 2, 3));
    }
}