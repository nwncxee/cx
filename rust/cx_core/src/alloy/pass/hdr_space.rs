//! The HDR colour-space bracket's decisions on Vulkan (`cx_alloy::hdr_space` records it): the workgroup side
//! `cx_hdrspace_cs` is built at, and the direction its push word names. Verus-specified.

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

/// The one program slot (`cx_alloy::hdr_space`, the shim's `RustHost.HdrSpaceSlot`): `cx_hdrspace_cs`, compute.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SLOT_SPACE: u8 = 0;

/// The wide and the narrow square workgroup sides.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GROUP_WIDE: i32 = 16;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GROUP_NARROW: i32 = 8;

/// The square workgroup side `cx_hdrspace_cs` is built at (its `CX_HDRSPACE_GROUP`), and the OIT fused resolve
/// with it: 16x16 where the device runs 256 invocations a group, else 8x8.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        max_invocations >= 256 ==> r == GROUP_WIDE,
        max_invocations < 256 ==> r == GROUP_NARROW,
        r * r <= 256,
))]
pub fn group_for(max_invocations: u32) -> i32 {
    if max_invocations >= 256 { GROUP_WIDE } else { GROUP_NARROW }
}

/// The push word: 1 encodes linear HDR to display space, 0 decodes it back.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        to_display ==> r == 1,
        !to_display ==> r == 0,
))]
pub fn push_word(to_display: bool) -> i32 {
    if to_display { 1 } else { 0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_device_seating_256_invocations_takes_the_wide_tile() {
        assert_eq!((group_for(1024), group_for(256)), (16, 16));
        assert_eq!((group_for(255), group_for(128), group_for(0)), (8, 8, 8));
    }

    #[test]
    fn the_push_word_names_the_direction() {
        assert_eq!((push_word(true), push_word(false)), (1, 0));
    }
}
