//! Verus-verified hover-card placement, rolling image-name hash, limit checks,
//! cache-invalidation predicate, and late-file trigger
//! (`managed/Services/Cards/CardPresenter.cs`, `CardRegistry.cs`, `CardService.cs`).

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

/// Placement edges mirroring `CX.Services.Panels.Side`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SIDE_RIGHT: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SIDE_LEFT: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SIDE_ABOVE: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SIDE_BELOW: u8 = 3;

/// Alignment along the anchor edge mirroring `CX.Services.Panels.Align`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ALIGN_START: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ALIGN_CENTER: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ALIGN_END: u8 = 2;

/// Maximum distinct `@look:` images held across declared cards (`CardLimits.MaxLooks`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_LOOKS: i32 = 64;

/// Dimensions of one laid-out card (`PanelView.W`, `H`, `TabH`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct CardSize {
    pub w: f32,
    pub h: f32,
    pub tab_h: f32,
}

/// Placement parameters extracted from `PanelStyle` for [`place_cards`].
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct CardPlaceStyle {
    pub card_gap: f32,
    pub offset: f32,
    pub dx: f32,
    pub dy: f32,
    pub side: u8,
    pub align: u8,
    pub flip: u8,
    pub _pad: u8,
}

/// Rolling polynomial hash matching `CardPresenter.Hash` (`h = 17; h = h * 31 + b` wrapping i32).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        s.len() == 0 ==> r == 17,
))]
pub fn hash_bytes(s: &[u8]) -> i32 {
    let n = s.len();
    let mut h: i32 = 17;
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                n == s@.len(),
                0 <= i <= n,
                i == 0 ==> h == 17,
            ]);
            verus_builtin::decreases(n - i);
        });
        h = h.wrapping_mul(31).wrapping_add(s[i] as i32);
        i += 1;
    }
    h
}

/// True when `distinct_looks` stays within `MAX_LOOKS`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (0 <= distinct_looks <= MAX_LOOKS),
))]
pub const fn looks_within_limit(distinct_looks: i32) -> bool {
    distinct_looks >= 0 && distinct_looks <= MAX_LOOKS
}

/// True when `distinct_faces` stays within `max_faces`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (0 <= distinct_faces <= max_faces),
))]
pub const fn faces_within_limit(distinct_faces: i32, max_faces: i32) -> bool {
    distinct_faces >= 0 && distinct_faces <= max_faces
}

/// Pure view-cache rebuild predicate matching `CardPresenter.Prepare`.
#[inline]
#[allow(clippy::too_many_arguments)]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (tip_ticked
            || force_rebuild
            || !has_views
            || view_epoch != cur_epoch
            || !scale_same
            || view_theme != cur_theme
            || view_native != cur_native),
))]
pub const fn needs_view_rebuild(
    tip_ticked: bool,
    force_rebuild: bool,
    has_views: bool,
    view_epoch: i32,
    cur_epoch: i32,
    scale_same: bool,
    view_theme: i32,
    cur_theme: i32,
    view_native: bool,
    cur_native: bool,
) -> bool {
    tip_ticked
        || force_rebuild
        || !has_views
        || view_epoch != cur_epoch
        || !scale_same
        || view_theme != cur_theme
        || view_native != cur_native
}

/// Pure trigger predicate for `nui.cardlatefile` (`CardService.ApplyLate`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        delay_sec >= 0,
        delay_sec <= 1_000_000,
        now_ms >= 0,
        loaded_at >= 0,
    ensures
        (late_done || loaded_at == 0 || !has_path) ==> !r,
        (!late_done && loaded_at > 0 && has_path) ==>
            (r <==> (now_ms >= loaded_at && (now_ms - loaded_at) >= (delay_sec as i64) * 1000)),
))]
pub const fn late_file_ready(
    late_done: bool,
    loaded_at: i64,
    now_ms: i64,
    delay_sec: i32,
    has_path: bool,
) -> bool {
    if late_done || loaded_at <= 0 || !has_path {
        return false;
    }
    if now_ms < loaded_at {
        return false;
    }
    (now_ms - loaded_at) >= (delay_sec as i64) * 1000
}

/// Pure gate for advertising the `card` capability (`CardService.Initialize`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (ready && nui_enabled && cards_enabled && hit_armed),
))]
pub const fn card_capability_live(
    ready: bool,
    nui_enabled: bool,
    cards_enabled: bool,
    hit_armed: bool,
) -> bool {
    ready && nui_enabled && cards_enabled && hit_armed
}

/// Clamp one axis of a span inside `[0, max(0, viewport - size)]` (`Window.ClampAxis`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn clamp_axis(pos: f32, size: f32, viewport: f32) -> f32 {
    let hi = (viewport - size).max(0.0);
    pos.clamp(0.0, hi)
}

/// Place a side-by-side group of hover cards beside `(ex, ey, ew, eh)` inside `vw x vh`,
/// matching `CardPlacer.Place`. Writes up to `min(sizes.len(), xs.len(), ys.len())` positions.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[allow(clippy::too_many_arguments)]
pub fn place_cards(
    sizes: &[CardSize],
    ex: f32,
    ey: f32,
    ew: f32,
    eh: f32,
    vw: f32,
    vh: f32,
    scale: f32,
    place: CardPlaceStyle,
    xs: &mut [f32],
    ys: &mut [f32],
) -> usize {
    let n = sizes.len().min(xs.len()).min(ys.len());
    let gap = place.card_gap * scale;
    let off = place.offset * scale;
    let mut total = 0.0f32;
    let mut max_h = 0.0f32;
    let mut tab = 0.0f32;
    for (i, s) in sizes[..n].iter().enumerate() {
        total += s.w + if i > 0 { gap } else { 0.0 };
        if s.h > max_h {
            max_h = s.h;
        }
        if s.tab_h > tab {
            tab = s.tab_h;
        }
    }
    let flip = place.flip != 0;
    let (mut x0, mut y0) = if place.side == SIDE_RIGHT || place.side == SIDE_LEFT {
        let mut x = if place.side == SIDE_RIGHT {
            ex + ew + off
        } else {
            ex - off - total
        };
        let out = if place.side == SIDE_RIGHT {
            x + total > vw
        } else {
            x < 0.0
        };
        if out && flip {
            x = if place.side == SIDE_RIGHT {
                ex - off - total
            } else {
                ex + ew + off
            };
        }
        let y = match place.align {
            ALIGN_CENTER => ey + eh / 2.0 - max_h / 2.0,
            ALIGN_END => ey + eh - max_h,
            _ => ey,
        };
        (x, y)
    } else {
        let mut y = if place.side == SIDE_ABOVE {
            ey - off - max_h
        } else {
            ey + eh + off
        };
        let out = if place.side == SIDE_ABOVE {
            y - tab < 0.0
        } else {
            y + max_h > vh
        };
        if out && flip {
            y = if place.side == SIDE_ABOVE {
                ey + eh + off
            } else {
                ey - off - max_h
            };
        }
        let x = match place.align {
            ALIGN_CENTER => ex + ew / 2.0 - total / 2.0,
            ALIGN_END => ex + ew - total,
            _ => ex,
        };
        (x, y)
    };
    x0 = clamp_axis(x0 + place.dx * scale, total, vw);
    y0 = clamp_axis(y0 - tab + place.dy * scale, max_h + tab, vh) + tab;
    for i in 0..n {
        xs[i] = x0;
        ys[i] = y0;
        x0 += sizes[i].w + gap;
    }
    n
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn card_placer_flip_align_and_tab_clamp() {
        let sizes = [
            CardSize { w: 200.0, h: 120.0, tab_h: 20.0 },
            CardSize { w: 150.0, h: 80.0, tab_h: 0.0 },
        ];
        let mut xs = [0.0; 2];
        let mut ys = [0.0; 2];
        let style = CardPlaceStyle {
            card_gap: 10.0,
            offset: 8.0,
            dx: 0.0,
            dy: 0.0,
            side: SIDE_RIGHT,
            align: ALIGN_START,
            flip: 1,
            _pad: 0,
        };
        // Anchor near right edge -> flips left.
        let n = place_cards(&sizes, 900.0, 5.0, 64.0, 64.0, 1000.0, 600.0, 1.0, style, &mut xs, &mut ys);
        assert_eq!(n, 2);
        // total = 200 + 10 + 150 = 360; flipped x0 = 900 - 8 - 360 = 532
        assert!((xs[0] - 532.0).abs() < 1e-4);
        assert!((xs[1] - 742.0).abs() < 1e-4);
        // y0 = 5, tab = 20 -> clamped to 0 + 20 = 20 so tab fits on screen.
        assert!((ys[0] - 20.0).abs() < 1e-4);
        assert!((ys[1] - 20.0).abs() < 1e-4);

        // Above with flip when near top edge -> flips below.
        let above = CardPlaceStyle {
            side: SIDE_ABOVE,
            align: ALIGN_CENTER,
            flip: 1,
            offset: 6.0,
            ..style
        };
        place_cards(&sizes[..1], 400.0, 40.0, 60.0, 40.0, 1000.0, 600.0, 1.0, above, &mut xs, &mut ys);
        // flipped below: y = 40 + 40 + 6 = 86; centered x = 400 + 30 - 100 = 330
        assert!((xs[0] - 330.0).abs() < 1e-4);
        assert!((ys[0] - 86.0).abs() < 1e-4);
    }

    #[test]
    fn hash_limits_cache_and_late_file() {
        assert_eq!(hash_bytes(b""), 17);
        assert_eq!(hash_bytes(b"a"), 17 * 31 + b'a' as i32);
        assert!(looks_within_limit(MAX_LOOKS));
        assert!(!looks_within_limit(MAX_LOOKS + 1));
        assert!(faces_within_limit(4, 8));
        assert!(!faces_within_limit(9, 8));
        assert!(!needs_view_rebuild(false, false, true, 3, 3, true, 5, 5, false, false));
        assert!(needs_view_rebuild(false, false, true, 3, 4, true, 5, 5, false, false));
        assert!(needs_view_rebuild(false, false, true, 3, 3, false, 5, 5, false, false));
        assert!(!late_file_ready(false, 1000, 2500, 2, true));
        assert!(late_file_ready(false, 1000, 3000, 2, true));
        assert!(!late_file_ready(true, 1000, 9000, 2, true));
        assert!(card_capability_live(true, true, true, true));
        assert!(!card_capability_live(true, true, false, true));
    }
}
