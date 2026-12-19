//! The highlight's full-screen draws on Vulkan (`cx_alloy::highlight` records them): the outline mask resolved over
//! frames and laid over the screen as a fill and a dilated outline, the glow layer resolved over frames on an FSR
//! frame, and the area-transition highlight. Their program slots, the outline's width, the history each resolve keeps,
//! and the staged trigger outlines' layout. Verus-specified.

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

/// The composite (`cx_hilitecomp_f`): the resolved mask's fill and dilated outline over the screen.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SLOT_COMP: u8 = 0;
/// The resolve over frames (`cx_hiliteres_f`), shared by the outline mask and the glow layer.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SLOT_RESOLVE: u8 = 1;
/// The area-transition highlight (`cx_hilitetrig_f`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SLOT_TRIG: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SLOTS: u8 = 3;

/// The outline's width in display pixels, as GL draws it at any render scale.
pub const OUTLINE_PX: f32 = 5.0;

/// The share of last frame's resolved mask (or glow) each pixel keeps.
pub const HISTORY_KEEP: f32 = 0.9;

/// Highlighted triggers a frame, and outline points across all of them (C# `TriggerHighlight`, which stages them).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_TRIGGERS: i32 = 8;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_POINTS: i32 = 512;
/// The staged storage buffer, in vec4s: `MAX_TRIGGERS` headers, then as many colours, then the points (`CX_TRIG_MAX`
/// in `cx_hilitetrig_f`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const POINT_BASE: i32 = 2 * MAX_TRIGGERS;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VEC4S: i32 = POINT_BASE + MAX_POINTS;
/// The storage binding `cx_hilitetrig_f` reads the outlines at (`SsboSlots.Trig`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BIND_TRIG: u32 = 8;

/// The outline's radius in mask texels: [`OUTLINE_PX`] display pixels, scaled by the mask's share of the display.
/// A display with no width takes the display-pixel width.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn outline_texels(mask_w: i32, display_w: i32) -> f32 {
    if display_w <= 0 { OUTLINE_PX } else { OUTLINE_PX * mask_w as f32 / display_w as f32 }
}

/// The share of the history a resolve keeps: none when there is no history to reproject.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn keep(had: bool) -> f32 {
    if had { HISTORY_KEEP } else { 0.0 }
}

/// Does the glow's history carry into frame `seq`? Only when it was written on the frame just before (`last`; below 0
/// when it holds nothing) and nothing reset it: a frame between with no glow leaves it stale.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (!reset && last >= 0 && last + 1 == seq),
))]
pub fn glow_had(reset: bool, last: i64, seq: i64) -> bool {
    !reset && last >= 0 && seq > last && seq - last == 1
}

/// Which of a history pair this frame writes (`cur`'s own) and which it reads (the other).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.0 < 2 && r.1 < 2,
        r.0 != r.1,
        r.0 == (cur % 2) as usize,
))]
pub fn hist_pair(cur: u8) -> (usize, usize) {
    if cur % 2 == 0 { (0, 1) } else { (1, 0) }
}

/// The staged bytes the trigger highlight writes and binds for `points` outline points: the headers and colours, then
/// the points, never past the buffer.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        POINT_BASE * 16 <= r <= VEC4S * 16,
        r % 16 == 0,
        0 <= points <= MAX_POINTS ==> r == (POINT_BASE + points) * 16,
))]
pub fn trig_bytes(points: i32) -> i32 {
    let p = if points < 0 { 0 } else if points > MAX_POINTS { MAX_POINTS } else { points };
    (POINT_BASE + p) * 16
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_outline_is_five_display_pixels_at_any_render_scale() {
        assert_eq!(outline_texels(2560, 2560), 5.0);
        assert_eq!(outline_texels(1280, 2560), 2.5);
        assert_eq!(outline_texels(640, 0), OUTLINE_PX);
    }

    #[test]
    fn a_resolve_with_no_history_keeps_none() {
        assert_eq!((keep(true), keep(false)), (0.9, 0.0));
    }

    #[test]
    fn the_glow_history_carries_only_from_the_frame_before() {
        assert!(glow_had(false, 41, 42));
        assert!(!glow_had(true, 41, 42), "a reset drops it");
        assert!(!glow_had(false, 40, 42), "a frame between with no glow");
        assert!(!glow_had(false, 42, 42), "a second resolve on one frame");
        assert!(!glow_had(false, -1, 0), "nothing held: the first frame stands alone");
    }

    #[test]
    fn a_history_pair_alternates() {
        assert_eq!((hist_pair(0), hist_pair(1), hist_pair(2)), ((0, 1), (1, 0), (0, 1)));
    }

    #[test]
    fn the_trigger_stage_holds_its_headers_and_points_within_the_buffer() {
        assert_eq!(VEC4S, 528);
        assert_eq!(trig_bytes(0), 16 * 16);
        assert_eq!(trig_bytes(4), 20 * 16);
        assert_eq!(trig_bytes(MAX_POINTS + 1), VEC4S * 16);
        assert_eq!(trig_bytes(-3), 16 * 16);
    }
}
