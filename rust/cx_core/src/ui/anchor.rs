//! 9-point screen anchors for persistent HUD widgets, chat windows, and movable native panels.
//!
//! Each concrete anchor (`0..=8`) decomposes into a 1D horizontal and vertical alignment
//! (`AXIS_START`, `AXIS_CENTER`, `AXIS_END`). A window stores its signed pixel offset relative
//! to that reference point on each axis so resizing the game viewport keeps it pinned to its
//! corner, edge, or centre instead of drifting relative to top-left.
//!
//! The discrete/integer helpers are Verus-verified; the exact `f32` helpers stay external and are
//! covered by unit tests.

use crate::math::scalar::clamp_f32;
use crate::ui::host::{PLACEMENT_RECT_MAX, clamp_axis_f32, clamp_axis_i32};

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

#[cfg(verus_keep_ghost)]
verus! {
/// Spec mirror of 1D symmetric-thirds anchor detection for `detect_axis_anchor_i32`/`detect_anchor_i32`.
pub open spec fn spec_detect_axis_anchor(pos: int, size: int, vp: int) -> u8 {
    if vp <= size || pos <= 0 {
        AXIS_START
    } else if pos >= vp - size {
        AXIS_END
    } else if pos * 3 < vp - size {
        AXIS_START
    } else if pos * 3 > 2 * (vp - size) {
        AXIS_END
    } else {
        AXIS_CENTER
    }
}
}

/// Anchor to the start edge (left / top) of an axis.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const AXIS_START: u8 = 0;
/// Anchor to the centre of an axis.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const AXIS_CENTER: u8 = 1;
/// Anchor to the end edge (right / bottom) of an axis.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const AXIS_END: u8 = 2;

/// Concrete 9-point screen anchor discriminants (`row * 3 + col`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ANCHOR_TOP_LEFT: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ANCHOR_TOP_CENTER: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ANCHOR_TOP_RIGHT: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ANCHOR_MIDDLE_LEFT: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ANCHOR_CENTER: u8 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ANCHOR_MIDDLE_RIGHT: u8 = 5;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ANCHOR_BOTTOM_LEFT: u8 = 6;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ANCHOR_BOTTOM_CENTER: u8 = 7;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ANCHOR_BOTTOM_RIGHT: u8 = 8;
/// Sentinel indicating no anchor has been captured yet.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ANCHOR_NONE: u8 = 255;

/// User-selectable anchor mode discriminants (`0` = auto-detect, `1..=9` = explicit concrete anchor).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ANCHOR_MODE_AUTO: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ANCHOR_MODE_TOP_LEFT: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ANCHOR_MODE_TOP_CENTER: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ANCHOR_MODE_TOP_RIGHT: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ANCHOR_MODE_MIDDLE_LEFT: u8 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ANCHOR_MODE_CENTER: u8 = 5;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ANCHOR_MODE_MIDDLE_RIGHT: u8 = 6;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ANCHOR_MODE_BOTTOM_LEFT: u8 = 7;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ANCHOR_MODE_BOTTOM_CENTER: u8 = 8;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ANCHOR_MODE_BOTTOM_RIGHT: u8 = 9;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ANCHOR_MODE_MAX: u8 = 9;

/// Horizontal axis alignment (`0..=2`) of a concrete anchor `0..=8`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        anchor <= ANCHOR_BOTTOM_RIGHT,
    ensures
        r <= AXIS_END,
        r as int == (anchor as int) % 3,
))]
pub const fn anchor_h(anchor: u8) -> u8 {
    anchor % 3
}

/// Vertical axis alignment (`0..=2`) of a concrete anchor `0..=8`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        anchor <= ANCHOR_BOTTOM_RIGHT,
    ensures
        r <= AXIS_END,
        r as int == (anchor as int) / 3,
))]
pub const fn anchor_v(anchor: u8) -> u8 {
    anchor / 3
}

/// Compose a concrete anchor `0..=8` from horizontal and vertical axis alignments `0..=2`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        h <= AXIS_END,
        v <= AXIS_END,
    ensures
        r <= ANCHOR_BOTTOM_RIGHT,
        r as int == (v as int) * 3 + (h as int),
        r % 3 == h,
        r / 3 == v,
))]
pub const fn anchor_from_hv(h: u8, v: u8) -> u8 {
    v * 3 + h
}

/// Map an anchor mode (`1..=9`) to its concrete anchor (`0..=8`), or `None` for Auto/invalid.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        (mode >= ANCHOR_MODE_TOP_LEFT && mode <= ANCHOR_MODE_MAX)
            ==> (r.is_some() && r.unwrap() == (mode - 1) && r.unwrap() <= ANCHOR_BOTTOM_RIGHT),
        (mode == ANCHOR_MODE_AUTO || mode > ANCHOR_MODE_MAX) ==> r.is_none(),
))]
pub const fn anchor_mode_explicit(mode: u8) -> Option<u8> {
    if mode >= ANCHOR_MODE_TOP_LEFT && mode <= ANCHOR_MODE_MAX {
        Some(mode - 1)
    } else {
        None
    }
}

/// Detect the nearest 1D axis anchor by splitting travel slack `L = vp - size` into symmetric thirds.
/// Windows filling or exceeding the viewport (`vp <= size`) report `AXIS_START`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        0 <= size <= PLACEMENT_RECT_MAX,
        0 <= vp <= PLACEMENT_RECT_MAX,
        -PLACEMENT_RECT_MAX <= pos <= PLACEMENT_RECT_MAX,
    ensures
        r <= AXIS_END,
        vp <= size ==> r == AXIS_START,
        (vp > size && pos <= 0) ==> r == AXIS_START,
        (vp > size && pos >= vp - size) ==> r == AXIS_END,
        (vp > size && 0 < pos && pos < vp - size && pos * 3 < vp - size) ==> r == AXIS_START,
        (vp > size && 0 < pos && pos < vp - size && pos * 3 > 2 * (vp - size)) ==> r == AXIS_END,
        (vp > size && 0 < pos && pos < vp - size && pos * 3 >= vp - size && pos * 3 <= 2 * (vp - size))
            ==> r == AXIS_CENTER,
        r == spec_detect_axis_anchor(pos as int, size as int, vp as int),
))]
pub const fn detect_axis_anchor_i32(pos: i32, size: i32, vp: i32) -> u8 {
    if vp <= size {
        return AXIS_START;
    }
    let slack = vp - size;
    if pos <= 0 {
        return AXIS_START;
    }
    if pos >= slack {
        return AXIS_END;
    }
    let scaled = pos * 3;
    if scaled < slack {
        AXIS_START
    } else if scaled > slack * 2 {
        AXIS_END
    } else {
        AXIS_CENTER
    }
}

/// Detect the nearest 9-point screen anchor for `(x, y, w, h)` in viewport `vw x vh`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        0 <= w <= PLACEMENT_RECT_MAX,
        0 <= h <= PLACEMENT_RECT_MAX,
        0 <= vw <= PLACEMENT_RECT_MAX,
        0 <= vh <= PLACEMENT_RECT_MAX,
        -PLACEMENT_RECT_MAX <= x <= PLACEMENT_RECT_MAX,
        -PLACEMENT_RECT_MAX <= y <= PLACEMENT_RECT_MAX,
    ensures
        r <= ANCHOR_BOTTOM_RIGHT,
        r % 3 == spec_detect_axis_anchor(x as int, w as int, vw as int),
        r / 3 == spec_detect_axis_anchor(y as int, h as int, vh as int),
))]
pub const fn detect_anchor_i32(x: i32, y: i32, w: i32, h: i32, vw: i32, vh: i32) -> u8 {
    let ax = detect_axis_anchor_i32(x, w, vw);
    let ay = detect_axis_anchor_i32(y, h, vh);
    anchor_from_hv(ax, ay)
}

/// Reference coordinate along one axis for `axis_anchor` in `0..=2`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        axis_anchor <= AXIS_END,
        0 <= size <= PLACEMENT_RECT_MAX,
        0 <= vp <= PLACEMENT_RECT_MAX,
    ensures
        -PLACEMENT_RECT_MAX <= r <= PLACEMENT_RECT_MAX,
        axis_anchor == AXIS_START ==> r == 0,
        (axis_anchor == AXIS_CENTER && vp >= size) ==> r == (vp - size) / 2,
        (axis_anchor == AXIS_CENTER && vp < size) ==> r == -((size - vp) / 2),
        axis_anchor == AXIS_END ==> r == vp - size,
))]
pub const fn axis_ref_i32(axis_anchor: u8, size: i32, vp: i32) -> i32 {
    if axis_anchor == AXIS_CENTER {
        if vp >= size {
            (vp - size) / 2
        } else {
            -((size - vp) / 2)
        }
    } else if axis_anchor == AXIS_END {
        vp - size
    } else {
        0
    }
}

/// Resolve one axis position from its anchor alignment and signed offset, clamped inside `[0, max(0, vp - size)]`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        axis_anchor <= AXIS_END,
        0 <= size <= PLACEMENT_RECT_MAX,
        0 <= vp <= PLACEMENT_RECT_MAX,
        -PLACEMENT_RECT_MAX <= offset <= PLACEMENT_RECT_MAX,
    ensures
        0 <= r,
        size <= vp ==> r + size <= vp,
        size > vp ==> r == 0,
))]
pub const fn resolve_axis_clamped_i32(axis_anchor: u8, offset: i32, size: i32, vp: i32) -> i32 {
    let raw = axis_ref_i32(axis_anchor, size, vp) + offset;
    clamp_axis_i32(raw, size, vp)
}

// ---------------------------------------------------------------------------
// Exact f32 runtime API and anchor code formatting / parsing
// ---------------------------------------------------------------------------

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn finite_or_zero(v: f32) -> f32 {
    if v.is_finite() { v } else { 0.0 }
}

/// Detect the nearest 1D axis anchor for a floating-point position and size inside `vp`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn detect_axis_anchor_f32(pos: f32, size: f32, vp: f32) -> u8 {
    let p = finite_or_zero(pos);
    let s = finite_or_zero(size);
    let v = finite_or_zero(vp);
    if v <= s {
        return AXIS_START;
    }
    let slack = v - s;
    if p <= 0.0 {
        return AXIS_START;
    }
    if p >= slack {
        return AXIS_END;
    }
    let scaled = p * 3.0;
    if scaled < slack {
        AXIS_START
    } else if scaled > slack * 2.0 {
        AXIS_END
    } else {
        AXIS_CENTER
    }
}

/// Detect the nearest 9-point screen anchor for `(x, y, w, h)` in viewport `vw x vh`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn detect_anchor_f32(x: f32, y: f32, w: f32, h: f32, vw: f32, vh: f32) -> u8 {
    anchor_from_hv(detect_axis_anchor_f32(x, w, vw), detect_axis_anchor_f32(y, h, vh))
}

/// Reference coordinate along one axis for `axis_anchor` in `0..=2`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn axis_ref_f32(axis_anchor: u8, size: f32, vp: f32) -> f32 {
    let s = finite_or_zero(size);
    let v = finite_or_zero(vp);
    match axis_anchor {
        AXIS_CENTER => (v - s) * 0.5,
        AXIS_END => v - s,
        _ => 0.0,
    }
}

/// Capture `(anchor, offset_x, offset_y)` for `(x, y, w, h)` in viewport `vw x vh` under `mode`.
/// Non-finite inputs sanitize to `0.0`, and offsets clamp to `[-PLACEMENT_RECT_MAX, PLACEMENT_RECT_MAX]`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn anchor_capture_f32(
    mode: u8,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    vw: f32,
    vh: f32,
) -> (u8, f32, f32) {
    let sx = finite_or_zero(x);
    let sy = finite_or_zero(y);
    let sw = finite_or_zero(w);
    let sh = finite_or_zero(h);
    let svw = finite_or_zero(vw);
    let svh = finite_or_zero(vh);
    let anchor = anchor_mode_explicit(mode).unwrap_or_else(|| detect_anchor_f32(sx, sy, sw, sh, svw, svh));
    let lim = PLACEMENT_RECT_MAX as f32;
    let ox = clamp_f32(sx - axis_ref_f32(anchor_h(anchor), sw, svw), -lim, lim);
    let oy = clamp_f32(sy - axis_ref_f32(anchor_v(anchor), sh, svh), -lim, lim);
    (anchor, ox, oy)
}

/// Resolve screen `(x, y)` from concrete `anchor` and signed pixel offsets `(ox, oy)`.
/// Falls back to `ANCHOR_TOP_LEFT` when `anchor > ANCHOR_BOTTOM_RIGHT`.
/// Clamps to `[0, max(0, vp - size)]` when `clamp` is true and viewport dimensions are positive.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[allow(clippy::too_many_arguments)]
pub fn anchor_resolve_f32(
    anchor: u8,
    ox: f32,
    oy: f32,
    w: f32,
    h: f32,
    vw: f32,
    vh: f32,
    clamp: bool,
) -> (f32, f32) {
    let a = if anchor <= ANCHOR_BOTTOM_RIGHT { anchor } else { ANCHOR_TOP_LEFT };
    let sw = finite_or_zero(w);
    let sh = finite_or_zero(h);
    let svw = finite_or_zero(vw);
    let svh = finite_or_zero(vh);
    let sox = finite_or_zero(ox);
    let soy = finite_or_zero(oy);
    let rx = axis_ref_f32(anchor_h(a), sw, svw) + sox;
    let ry = axis_ref_f32(anchor_v(a), sh, svh) + soy;
    if clamp && svw > 0.0 && svh > 0.0 {
        (clamp_axis_f32(rx, sw, svw), clamp_axis_f32(ry, sh, svh))
    } else {
        (rx, ry)
    }
}

/// Short persistence code (`"tl"`..`"br"`) for a concrete anchor, or `""` when invalid.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub const fn anchor_code(anchor: u8) -> &'static str {
    match anchor {
        ANCHOR_TOP_LEFT => "tl",
        ANCHOR_TOP_CENTER => "tc",
        ANCHOR_TOP_RIGHT => "tr",
        ANCHOR_MIDDLE_LEFT => "ml",
        ANCHOR_CENTER => "c",
        ANCHOR_MIDDLE_RIGHT => "mr",
        ANCHOR_BOTTOM_LEFT => "bl",
        ANCHOR_BOTTOM_CENTER => "bc",
        ANCHOR_BOTTOM_RIGHT => "br",
        _ => "",
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn eq_ci(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut i = 0;
    while i < a.len() {
        if !a[i].eq_ignore_ascii_case(&b[i]) {
            return false;
        }
        i += 1;
    }
    true
}

/// Parse a short code (`"tl"`..`"br"`) or full name (`"top-left"`..`"bottom-right"`) into a concrete anchor.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn parse_anchor_code(s: &str) -> Option<u8> {
    let b = s.trim().as_bytes();
    if eq_ci(b, b"tl") || eq_ci(b, b"top-left") || eq_ci(b, b"topleft") || eq_ci(b, b"top_left") {
        Some(ANCHOR_TOP_LEFT)
    } else if eq_ci(b, b"tc")
        || eq_ci(b, b"top-center")
        || eq_ci(b, b"top-centre")
        || eq_ci(b, b"topcenter")
        || eq_ci(b, b"topcentre")
        || eq_ci(b, b"top_center")
        || eq_ci(b, b"top_centre")
    {
        Some(ANCHOR_TOP_CENTER)
    } else if eq_ci(b, b"tr") || eq_ci(b, b"top-right") || eq_ci(b, b"topright") || eq_ci(b, b"top_right") {
        Some(ANCHOR_TOP_RIGHT)
    } else if eq_ci(b, b"ml")
        || eq_ci(b, b"middle-left")
        || eq_ci(b, b"mid-left")
        || eq_ci(b, b"middleleft")
        || eq_ci(b, b"middle_left")
    {
        Some(ANCHOR_MIDDLE_LEFT)
    } else if eq_ci(b, b"c") || eq_ci(b, b"center") || eq_ci(b, b"centre") || eq_ci(b, b"middle") {
        Some(ANCHOR_CENTER)
    } else if eq_ci(b, b"mr")
        || eq_ci(b, b"middle-right")
        || eq_ci(b, b"mid-right")
        || eq_ci(b, b"middleright")
        || eq_ci(b, b"middle_right")
    {
        Some(ANCHOR_MIDDLE_RIGHT)
    } else if eq_ci(b, b"bl")
        || eq_ci(b, b"bottom-left")
        || eq_ci(b, b"bottomleft")
        || eq_ci(b, b"bottom_left")
    {
        Some(ANCHOR_BOTTOM_LEFT)
    } else if eq_ci(b, b"bc")
        || eq_ci(b, b"bottom-center")
        || eq_ci(b, b"bottom-centre")
        || eq_ci(b, b"bottomcenter")
        || eq_ci(b, b"bottomcentre")
        || eq_ci(b, b"bottom_center")
        || eq_ci(b, b"bottom_centre")
    {
        Some(ANCHOR_BOTTOM_CENTER)
    } else if eq_ci(b, b"br")
        || eq_ci(b, b"bottom-right")
        || eq_ci(b, b"bottomright")
        || eq_ci(b, b"bottom_right")
    {
        Some(ANCHOR_BOTTOM_RIGHT)
    } else {
        None
    }
}

/// Parse an anchor mode (`"auto"` or any concrete anchor code/name) into `ANCHOR_MODE_*`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn parse_anchor_mode(s: &str) -> Option<u8> {
    let t = s.trim();
    if eq_ci(t.as_bytes(), b"auto") {
        Some(ANCHOR_MODE_AUTO)
    } else {
        parse_anchor_code(t).map(|a| a + 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detect_all_nine_zones_and_degenerate() {
        let (vw, vh, w, h) = (1920.0, 1080.0, 300.0, 200.0);
        // slack_x = 1620 (thirds at 540, 1080); slack_y = 880 (thirds at 293.3, 586.6)
        assert_eq!(detect_anchor_f32(0.0, 0.0, w, h, vw, vh), ANCHOR_TOP_LEFT);
        assert_eq!(detect_anchor_f32(810.0, 0.0, w, h, vw, vh), ANCHOR_TOP_CENTER);
        assert_eq!(detect_anchor_f32(1620.0, 0.0, w, h, vw, vh), ANCHOR_TOP_RIGHT);
        assert_eq!(detect_anchor_f32(0.0, 440.0, w, h, vw, vh), ANCHOR_MIDDLE_LEFT);
        assert_eq!(detect_anchor_f32(810.0, 440.0, w, h, vw, vh), ANCHOR_CENTER);
        assert_eq!(detect_anchor_f32(1620.0, 440.0, w, h, vw, vh), ANCHOR_MIDDLE_RIGHT);
        assert_eq!(detect_anchor_f32(0.0, 880.0, w, h, vw, vh), ANCHOR_BOTTOM_LEFT);
        assert_eq!(detect_anchor_f32(810.0, 880.0, w, h, vw, vh), ANCHOR_BOTTOM_CENTER);
        assert_eq!(detect_anchor_f32(1620.0, 880.0, w, h, vw, vh), ANCHOR_BOTTOM_RIGHT);

        // Degenerate viewport smaller than window defaults to TopLeft.
        assert_eq!(detect_anchor_f32(20.0, 30.0, 500.0, 400.0, 400.0, 300.0), ANCHOR_TOP_LEFT);
        assert_eq!(detect_anchor_i32(20, 30, 500, 400, 400, 300), ANCHOR_TOP_LEFT);

        // Symmetric thirds boundary checks in integer version.
        assert_eq!(detect_axis_anchor_i32(539, 300, 1920), AXIS_START);
        assert_eq!(detect_axis_anchor_i32(540, 300, 1920), AXIS_CENTER);
        assert_eq!(detect_axis_anchor_i32(1080, 300, 1920), AXIS_CENTER);
        assert_eq!(detect_axis_anchor_i32(1081, 300, 1920), AXIS_END);
    }

    #[test]
    fn capture_and_resolve_roundtrip_across_resizes() {
        for anchor in 0..=8u8 {
            let mode = anchor + 1;
            let (vw, vh, w, h) = (1920.0, 1080.0, 420.0, 260.0);
            let rx = axis_ref_f32(anchor_h(anchor), w, vw) + if anchor_h(anchor) == AXIS_END { -12.0 } else { 12.0 };
            let ry = axis_ref_f32(anchor_v(anchor), h, vh) + if anchor_v(anchor) == AXIS_END { -8.0 } else { 8.0 };
            let (got_a, ox, oy) = anchor_capture_f32(mode, rx, ry, w, h, vw, vh);
            assert_eq!(got_a, anchor);
            let (x0, y0) = anchor_resolve_f32(got_a, ox, oy, w, h, vw, vh, true);
            assert_eq!((x0, y0), (rx, ry));

            // Resize up, shrink (clamped), and restore exactly.
            let (xg, yg) = anchor_resolve_f32(got_a, ox, oy, w, h, 2560.0, 1440.0, true);
            assert_eq!(xg, axis_ref_f32(anchor_h(anchor), w, 2560.0) + ox);
            assert_eq!(yg, axis_ref_f32(anchor_v(anchor), h, 1440.0) + oy);
            let (xs, ys) = anchor_resolve_f32(got_a, ox, oy, w, h, 400.0, 250.0, true);
            assert_eq!((xs, ys), (0.0, 0.0));
            let (xr, yr) = anchor_resolve_f32(got_a, ox, oy, w, h, vw, vh, true);
            assert_eq!((xr, yr), (rx, ry));
        }
    }

    #[test]
    fn stacked_bottom_left_windows_stay_flush_across_resize() {
        let (w, h1, h2) = (520.0, 300.0, 240.0);
        // Main at bottom-left flush, Window 2 explicitly anchored bottom-left stacked immediately above Main.
        let (a1, ox1, oy1) = anchor_capture_f32(ANCHOR_MODE_AUTO, 0.0, 1080.0 - h1, w, h1, 1920.0, 1080.0);
        let (a2, ox2, oy2) = anchor_capture_f32(ANCHOR_MODE_BOTTOM_LEFT, 0.0, 1080.0 - h1 - h2, w, h2, 1920.0, 1080.0);
        assert_eq!((a1, a2), (ANCHOR_BOTTOM_LEFT, ANCHOR_BOTTOM_LEFT));
        assert_eq!((ox1, oy1), (0.0, 0.0));
        assert_eq!((ox2, oy2), (0.0, -h1));

        for &(vw, vh) in &[(2560.0, 1440.0), (1280.0, 720.0), (1920.0, 1080.0)] {
            let (x1, y1) = anchor_resolve_f32(a1, ox1, oy1, w, h1, vw, vh, true);
            let (x2, y2) = anchor_resolve_f32(a2, ox2, oy2, w, h2, vw, vh, true);
            assert_eq!(x1, 0.0);
            assert_eq!(x2, 0.0);
            assert_eq!(y1 + h1, vh);
            assert_eq!(y2 + h2, y1);
        }

        // Shorter stacked pair auto-detects BottomLeft for both (y2=640 > 2/3 * (1080-200) = 586.7).
        let (auto_a1, _, _) = anchor_capture_f32(ANCHOR_MODE_AUTO, 0.0, 1080.0 - 240.0, w, 240.0, 1920.0, 1080.0);
        let (auto_a2, _, auto_oy2) = anchor_capture_f32(ANCHOR_MODE_AUTO, 0.0, 1080.0 - 240.0 - 200.0, w, 200.0, 1920.0, 1080.0);
        assert_eq!((auto_a1, auto_a2, auto_oy2), (ANCHOR_BOTTOM_LEFT, ANCHOR_BOTTOM_LEFT, -240.0));
    }

    #[test]
    fn size_growth_keeps_right_and_bottom_edges_flush() {
        let (a, ox, oy) = anchor_capture_f32(ANCHOR_MODE_BOTTOM_RIGHT, 1700.0, 860.0, 210.0, 210.0, 1920.0, 1080.0);
        assert_eq!((a, ox, oy), (ANCHOR_BOTTOM_RIGHT, -10.0, -10.0));
        let (x, y) = anchor_resolve_f32(a, ox, oy, 300.0, 300.0, 1920.0, 1080.0, true);
        assert_eq!((x + 300.0, y + 300.0), (1910.0, 1070.0));
    }

    #[test]
    fn non_finite_inputs_sanitize_and_invalid_anchor_falls_back() {
        let (a, ox, oy) = anchor_capture_f32(ANCHOR_MODE_AUTO, f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 100.0, 1280.0, 720.0);
        assert_eq!(a, ANCHOR_TOP_LEFT);
        assert_eq!((ox, oy), (0.0, 0.0));
        let (rx, ry) = anchor_resolve_f32(ANCHOR_NONE, 40.0, 50.0, 200.0, 100.0, 1280.0, 720.0, true);
        assert_eq!((rx, ry), (40.0, 50.0));
        let (ux, uy) = anchor_resolve_f32(ANCHOR_BOTTOM_RIGHT, 20.0, 30.0, 200.0, 100.0, 1280.0, 720.0, false);
        assert_eq!((ux, uy), (1100.0, 650.0));
    }

    #[test]
    fn codes_and_modes_roundtrip() {
        for a in 0..=8u8 {
            let code = anchor_code(a);
            assert!(!code.is_empty());
            assert_eq!(parse_anchor_code(code), Some(a));
            assert_eq!(parse_anchor_mode(code), Some(a + 1));
        }
        assert_eq!(anchor_code(ANCHOR_NONE), "");
        assert_eq!(parse_anchor_mode("auto"), Some(ANCHOR_MODE_AUTO));
        assert_eq!(parse_anchor_mode("Bottom-Left"), Some(ANCHOR_MODE_BOTTOM_LEFT));
        assert_eq!(parse_anchor_code("Centre"), Some(ANCHOR_CENTER));
        assert_eq!(parse_anchor_code("invalid"), None);
        assert_eq!(parse_anchor_mode(""), None);
    }
}
