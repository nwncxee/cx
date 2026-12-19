//! Order-independent transparency's decisions on Vulkan (`cx_alloy::oit` records the pass; this is what it decides
//! with): the program slots, which composite a frame takes -- the fused compute one, the graphics one, or none --
//! and where the scene colour goes into display space around it. Verus-specified.

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

/// The program slots (`cx_alloy::oit::SLOT_*`, the shim's `RustHost.OitSlot*`): the graphics composite and its
/// reactive-only twin (reflected programs), the fused compute composite, and the foliage lighting stage, scalar and
/// in wave lockstep (compute). A slot's bit in a `NEED_PROGRAMS` answer is `1 << slot`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SLOT_RESOLVE: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SLOT_REACT: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SLOT_COMPOSITE: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SLOT_FOLIAGE: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SLOT_FOLIAGE_WAVE: u8 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SLOTS: usize = 5;

/// The composites: none (nothing drew and no visualiser), the fused compute one, the graphics one.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PATH_NONE: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PATH_FUSED: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PATH_GRAPHICS: u8 = 2;

/// Where the scene colour goes into display space: nowhere, around the batches that sat the pair out alone, or
/// also ahead of the composite (which the shim records before it splices the composite).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DISPLAY_NONE: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DISPLAY_HOSTED: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DISPLAY_FIRST_AND_HOSTED: u8 = 3;

/// Invocations per group per axis of the foliage lighting stage (`cx_oitfol_cs`'s `local_size`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FOLIAGE_GROUP: i32 = 16;

/// The fused compute composite can take the frame: the pair drew, no batch sat it out (the fused stage brackets
/// display space in registers, which the batches drawn after it would not see), and no visualiser shows the pair.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (drew && oit_out == 0 && viz == 0),
))]
pub fn fused_eligible(drew: bool, oit_out: i32, viz: i32) -> bool {
    drew && oit_out == 0 && viz == 0
}

/// The composite a frame takes: none when the pair drew nothing and no visualiser shows it, the fused compute one
/// where it is eligible and its programs are ready (`fused_ok`), otherwise the graphics one.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        (!drew && viz == 0) ==> r == PATH_NONE,
        (drew && oit_out == 0 && viz == 0 && fused_ok) ==> r == PATH_FUSED,
        ((drew || viz != 0) && !(drew && oit_out == 0 && viz == 0 && fused_ok)) ==> r == PATH_GRAPHICS,
))]
pub fn composite(drew: bool, oit_out: i32, viz: i32, fused_ok: bool) -> u8 {
    if !drew && viz == 0 {
        PATH_NONE
    } else if fused_eligible(drew, oit_out, viz) && fused_ok {
        PATH_FUSED
    } else {
        PATH_GRAPHICS
    }
}

/// Where the scene colour goes into display space with blending in display space wanted (`oit_disp`): ahead of a
/// graphics composite that has anything to blend, and back after the batches that sat the pair out; the fused
/// composite brackets in its own registers; with no composite, only around batches that sat the pair out.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        !oit_disp ==> r == DISPLAY_NONE,
        path == PATH_FUSED ==> r == DISPLAY_NONE,
        (oit_disp && path == PATH_GRAPHICS && (drew || oit_out > 0)) ==> r == DISPLAY_FIRST_AND_HOSTED,
        (oit_disp && path == PATH_GRAPHICS && !(drew || oit_out > 0)) ==> r == DISPLAY_NONE,
        (oit_disp && path != PATH_GRAPHICS && path != PATH_FUSED && oit_out > 0) ==> r == DISPLAY_HOSTED,
        (oit_disp && path != PATH_GRAPHICS && path != PATH_FUSED && oit_out <= 0) ==> r == DISPLAY_NONE,
))]
pub fn display(path: u8, oit_disp: bool, drew: bool, oit_out: i32) -> u8 {
    if !oit_disp || path == PATH_FUSED {
        DISPLAY_NONE
    } else if path == PATH_GRAPHICS {
        if drew || oit_out > 0 { DISPLAY_FIRST_AND_HOSTED } else { DISPLAY_NONE }
    } else if oit_out > 0 {
        DISPLAY_HOSTED
    } else {
        DISPLAY_NONE
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_drawn_and_no_visualiser_composites_nothing() {
        for out in [0, 3] {
            assert_eq!(composite(false, out, 0, true), PATH_NONE);
        }
        assert_eq!(composite(false, 0, 2, true), PATH_GRAPHICS, "the visualiser shows the cleared pair");
    }

    #[test]
    fn the_fused_composite_takes_only_an_unbroken_pair_with_its_programs() {
        assert_eq!(composite(true, 0, 0, true), PATH_FUSED);
        assert_eq!(composite(true, 0, 0, false), PATH_GRAPHICS, "its programs refused");
        assert_eq!(composite(true, 1, 0, true), PATH_GRAPHICS, "a batch sat the pair out");
        assert_eq!(composite(true, 0, 1, true), PATH_GRAPHICS, "the visualiser");
        assert!(fused_eligible(true, 0, 0) && !fused_eligible(false, 0, 0));
    }

    /// The bracket as the C# frame drew it: `disp` and `hdrDisplayed` from `VkPasses.cs`'s blended section.
    #[test]
    fn display_space_brackets_as_the_csharp_frame_did() {
        for drew in [false, true] {
            for viz in [0, 1] {
                for out in [0, 2] {
                    for fused_ok in [false, true] {
                        for want in [false, true] {
                            let oit_disp = want && viz == 0;
                            let fused = drew && out == 0 && viz == 0 && fused_ok;
                            let graphics = oit_disp && (drew || out > 0);
                            let (disp, first) = if drew || viz != 0 {
                                if fused { (false, false) } else { (graphics, graphics) }
                            } else {
                                (oit_disp && out > 0, false)
                            };
                            let r = display(composite(drew, out, viz, fused_ok), oit_disp, drew, out);
                            let why = format!("drew {drew} viz {viz} out {out} ok {fused_ok}");
                            assert_eq!((r & 2 != 0, r & 1 != 0), (disp, first), "{why}");
                        }
                    }
                }
            }
        }
    }
}
