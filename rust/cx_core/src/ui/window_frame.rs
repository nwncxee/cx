//! The window frame every CX window shares: the move/resize grab (press, a click-or-drag threshold, motion,
//! release, cancel), the snap a placed window takes (the alignment grid, the screen edges, the windows beside
//! it), and the open fade. The snap is a bit-exact port of the chat window's former `SnapRect`/`SnapToRects` and the
//! grid/edge resize of `ChatWindow.MouseMove`; the fade is the spellbook's open fade.
//!
//! The frame also carries the geometry the hand-rolled windows each wrote for themselves: resize zones (corner
//! grips and side bands, [`zone_edges`]), per-axis resize modes with floors and caps ([`resize_axis`], the dialog's
//! grid resize among them), a margin-aware clamp ([`clamp_span`]) and the minimap's square corner resize
//! ([`square_target`], [`square_fit`]).
//!
//! The grab, and which grip or band a pointer takes ([`grip_pick`], [`band_edges`]), are verified integer logic.
//! The float geometry stays external to Verus and is pinned by tests against the C# arithmetic it replaces (C#
//! `Math.Round` rounds ties to even).

use crate::math::scalar::{abs_f32, clamp_f32, max_f32, min_f32, round_ties_even_f32};
use crate::nui::window_place::PlaceRect;
use crate::ui::modifiers::KMOD_SHIFT;

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

/// No grab.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GRAB_NONE: u8 = 0;
/// Pressed, not yet past the drag threshold: a release now is a click.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GRAB_PENDING: u8 = 1;
/// Moving the window.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GRAB_MOVE: u8 = 2;
/// Resizing the window by the edges in [`FrameGrab::edges`].
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GRAB_RESIZE: u8 = 3;

/// Resize edges, as a bit mask.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const EDGE_LEFT: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const EDGE_TOP: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const EDGE_RIGHT: u8 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const EDGE_BOTTOM: u8 = 8;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const EDGE_ALL: u8 = 15;

/// What a motion asks of the window: nothing, place it from the pointer, or the grab was dropped.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STEP_IDLE: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STEP_APPLY: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STEP_CANCELLED: u8 = 2;

/// How a release ended the grab: no grab, a click (never passed the threshold), a move, a resize.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RELEASE_NONE: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RELEASE_CLICK: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RELEASE_MOVED: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RELEASE_RESIZED: u8 = 3;

/// How near, in pixels, a screen edge or a neighbour's edge pulls: `WindowSnap.EdgeMagnet`.
pub const EDGE_MAGNET: f32 = 12.0;

/// One window's grab. Mirrored by `RustUiFrameGrab` in C#.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FrameGrab {
    pub kind: u8,
    /// The resize edges; for a pending grab, the edges it resizes by once it passes the threshold (0 = move).
    pub edges: u8,
}

/// The live snapping settings and the screen they apply on: the `ChatWindow` statics `SnapPx`, `SnapCX`, `SnapCY`,
/// `EdgeThresh`, `EdgeVpW`, `EdgeVpH`, in that order. Mirrored by `RustUiSnapSettings` in C#.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SnapSettings {
    /// Grid pitch in pixels, 0 for no grid.
    pub grid_px: f32,
    /// The grid's anchor on each axis (the screen's centre).
    pub centre_x: f32,
    pub centre_y: f32,
    /// Edge magnet in pixels, 0 for no edge snap.
    pub edge_thresh: f32,
    pub vp_w: f32,
    pub vp_h: f32,
}

#[cfg(verus_keep_ghost)]
verus! {

#[verifier::external_type_specification]
pub struct ExFrameGrab(FrameGrab);

/// A grab is well formed when its kind is known, its edges are a mask of the four edges, a move or no grab
/// holds no edges, and a resize holds at least one.
pub open spec fn grab_well_formed(g: FrameGrab) -> bool {
    g.kind <= GRAB_RESIZE
        && g.edges <= EDGE_ALL
        && ((g.kind == GRAB_NONE || g.kind == GRAB_MOVE) ==> g.edges == 0)
        && (g.kind == GRAB_RESIZE ==> g.edges != 0)
}

/// The window is being placed (moved or resized), as opposed to idle or a click candidate.
pub open spec fn grab_placing(g: FrameGrab) -> bool {
    g.kind == GRAB_MOVE || g.kind == GRAB_RESIZE
}

} // verus!

impl FrameGrab {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub const fn new() -> Self {
        Self { kind: GRAB_NONE, edges: 0 }
    }

    /// True from a press until its release or cancel.
    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        ensures r == (self.kind != GRAB_NONE),
    ))]
    pub fn active(&self) -> bool {
        self.kind != GRAB_NONE
    }

    /// True while the window is being moved or resized (the grid overlay shows).
    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        ensures r == grab_placing(*self),
    ))]
    pub fn placing(&self) -> bool {
        self.kind == GRAB_MOVE || self.kind == GRAB_RESIZE
    }

    /// A press on the frame: `edges` 0 moves, else resizes by those edges (bits above the four are dropped).
    /// `pending` makes it a click candidate that becomes a move or resize past the drag threshold; a locked
    /// frame takes no immediate grab but still takes a click candidate. Answers whether a grab was taken.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        ensures
            grab_well_formed(*final(self)),
            r == (final(self).kind != GRAB_NONE),
            pending ==> final(self).kind == GRAB_PENDING && final(self).edges == edges % 16,
            (!pending && locked) ==> final(self).kind == GRAB_NONE && final(self).edges == 0,
            (!pending && !locked && edges % 16 == 0) ==> final(self).kind == GRAB_MOVE,
            (!pending && !locked && edges % 16 != 0)
                ==> final(self).kind == GRAB_RESIZE && final(self).edges == edges % 16,
            locked ==> !grab_placing(*final(self)),
    ))]
    pub fn press(&mut self, edges: u8, locked: bool, pending: bool) -> bool {
        let e = edges % 16;
        if pending {
            self.kind = GRAB_PENDING;
            self.edges = e;
        } else if locked {
            self.kind = GRAB_NONE;
            self.edges = 0;
        } else if e == 0 {
            self.kind = GRAB_MOVE;
            self.edges = 0;
        } else {
            self.kind = GRAB_RESIZE;
            self.edges = e;
        }
        self.kind != GRAB_NONE
    }

    /// A pointer motion. `passed` says the pointer is past the drag threshold (see [`drag_passed`]). A pending
    /// grab past it becomes a move or a resize unless the frame is locked; a placing grab applies, or on a lock
    /// holds still (or is dropped when `cancel_on_lock`).
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        ensures
            grab_well_formed(*old(self)) ==> grab_well_formed(*final(self)),
            r == STEP_IDLE || r == STEP_APPLY || r == STEP_CANCELLED,
            r == STEP_APPLY ==> grab_placing(*final(self)) && !locked,
            r == STEP_CANCELLED ==> final(self).kind == GRAB_NONE && final(self).edges == 0,
            old(self).kind == GRAB_NONE
                ==> r == STEP_IDLE && final(self).kind == GRAB_NONE
                    && final(self).edges == old(self).edges,
            (old(self).kind == GRAB_PENDING && !(passed && !locked))
                ==> r == STEP_IDLE && final(self).kind == GRAB_PENDING
                    && final(self).edges == old(self).edges,
            (old(self).kind == GRAB_PENDING && passed && !locked)
                ==> r == STEP_APPLY && final(self).edges == old(self).edges
                    && final(self).kind == (if old(self).edges == 0 { GRAB_MOVE } else { GRAB_RESIZE }),
            (grab_placing(*old(self)) && !locked)
                ==> r == STEP_APPLY && final(self).kind == old(self).kind
                    && final(self).edges == old(self).edges,
            (grab_placing(*old(self)) && locked && cancel_on_lock) ==> r == STEP_CANCELLED,
            (grab_placing(*old(self)) && locked && !cancel_on_lock)
                ==> r == STEP_IDLE && final(self).kind == old(self).kind
                    && final(self).edges == old(self).edges,
    ))]
    pub fn motion(&mut self, passed: bool, locked: bool, cancel_on_lock: bool) -> u8 {
        if self.kind == GRAB_PENDING {
            if passed && !locked {
                self.kind = if self.edges == 0 { GRAB_MOVE } else { GRAB_RESIZE };
                return STEP_APPLY;
            }
            return STEP_IDLE;
        }
        if self.kind == GRAB_MOVE || self.kind == GRAB_RESIZE {
            if !locked {
                return STEP_APPLY;
            }
            if cancel_on_lock {
                self.kind = GRAB_NONE;
                self.edges = 0;
                return STEP_CANCELLED;
            }
            return STEP_IDLE;
        }
        STEP_IDLE
    }

    /// The release: always ends the grab, and says how it ended.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        ensures
            final(self).kind == GRAB_NONE && final(self).edges == 0,
            grab_well_formed(*final(self)),
            old(self).kind == GRAB_PENDING ==> r == RELEASE_CLICK,
            old(self).kind == GRAB_MOVE ==> r == RELEASE_MOVED,
            old(self).kind == GRAB_RESIZE ==> r == RELEASE_RESIZED,
            (old(self).kind != GRAB_PENDING && old(self).kind != GRAB_MOVE
                && old(self).kind != GRAB_RESIZE) ==> r == RELEASE_NONE,
    ))]
    pub fn release(&mut self) -> u8 {
        let r = if self.kind == GRAB_PENDING {
            RELEASE_CLICK
        } else if self.kind == GRAB_MOVE {
            RELEASE_MOVED
        } else if self.kind == GRAB_RESIZE {
            RELEASE_RESIZED
        } else {
            RELEASE_NONE
        };
        self.kind = GRAB_NONE;
        self.edges = 0;
        r
    }

    /// Drops the grab with no outcome (focus lost, window closed, lock). Answers whether there was one, so a
    /// second cancel answers false.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        ensures
            final(self).kind == GRAB_NONE && final(self).edges == 0,
            grab_well_formed(*final(self)),
            r == (old(self).kind != GRAB_NONE),
    ))]
    pub fn cancel(&mut self) -> bool {
        let was = self.kind != GRAB_NONE;
        self.kind = GRAB_NONE;
        self.edges = 0;
        was
    }
}

impl SnapSettings {
    /// Snapping off: what the settings hold before the first frame and off-module.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub const fn off() -> Self {
        Self { grid_px: 0.0, centre_x: 0.0, centre_y: 0.0, edge_thresh: 0.0, vp_w: 0.0, vp_h: 0.0 }
    }
}

/// True when a Shift modifier is held in `sdl_mods`, temporarily disabling UI snapping
/// (grid, screen-edge, and neighbour pull) for the duration of a drag.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures r == ((sdl_mods & KMOD_SHIFT) != 0),
))]
pub const fn snap_suppressed(sdl_mods: i32) -> bool {
    (sdl_mods & KMOD_SHIFT) != 0
}

/// Resolves snap suppression from a tri-state test override (`-1` = read `sdl_mods`,
/// `0` = force off, `> 0` = force on).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        override_mode == 0 ==> !r,
        override_mode > 0 ==> r,
        override_mode < 0 ==> r == ((sdl_mods & KMOD_SHIFT) != 0),
))]
pub const fn resolve_snap_suppressed(override_mode: i8, sdl_mods: i32) -> bool {
    if override_mode < 0 {
        snap_suppressed(sdl_mods)
    } else {
        override_mode != 0
    }
}

/// Effective snapping settings for one drag or resize step: zeroes `grid_px` and `edge_thresh`
/// while `suppressed` is true, leaving anchor and viewport dimensions intact.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub const fn effective_snap_settings(s: SnapSettings, suppressed: bool) -> SnapSettings {
    if suppressed {
        SnapSettings { grid_px: 0.0, edge_thresh: 0.0, ..s }
    } else {
        s
    }
}

/// The per-frame refresh of the settings from the `ui.snap`, `ui.gridpx` and `ui.edgesnap` knobs and the
/// viewport, formerly in `QuickbarService.Tick`, value for value: a setting that turns off keeps its other
/// fields, and the grid does not wait for a known viewport (its lines are then anchored at 0), as there.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn sync_snap_settings(
    s: &mut SnapSettings,
    grid_on: bool,
    grid_px: i32,
    edge_on: bool,
    vp_w: i32,
    vp_h: i32,
) {
    if grid_on && grid_px > 0 {
        s.grid_px = grid_px as f32;
        s.centre_x = vp_w as f32 / 2.0;
        s.centre_y = vp_h as f32 / 2.0;
    } else {
        s.grid_px = 0.0;
    }
    if edge_on && vp_w > 0 {
        s.edge_thresh = EDGE_MAGNET;
        s.vp_w = vp_w as f32;
        s.vp_h = vp_h as f32;
    } else {
        s.edge_thresh = 0.0;
    }
}

/// The grid line nearest `v`, the lines counted from `centre` every `px` (the chat window's former `SnapX`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn grid_line(v: f32, centre: f32, px: f32) -> f32 {
    centre + round_ties_even_f32((v - centre) / px) * px
}

/// The grid and screen-edge snap of a window's top-left (`WindowSnap.SnapRect`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn snap_rect(s: &SnapSettings, x: f32, y: f32, w: f32, h: f32) -> (f32, f32) {
    let (mut x, mut y) = (x, y);
    if s.grid_px > 0.0 {
        x = grid_line(x, s.centre_x, s.grid_px);
        y = grid_line(y, s.centre_y, s.grid_px);
    }
    if s.edge_thresh > 0.0 {
        if abs_f32(x) < s.edge_thresh {
            x = 0.0;
        } else if abs_f32(x + w - s.vp_w) < s.edge_thresh {
            x = s.vp_w - w;
        }
        if abs_f32(y) < s.edge_thresh {
            y = 0.0;
        } else if abs_f32(y + h - s.vp_h) < s.edge_thresh {
            y = s.vp_h - h;
        }
    }
    (x, y)
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn consider(p: f32, cand: f32, best: &mut f32, snap: &mut f32) {
    let d = abs_f32(p - cand);
    if d < *best {
        *best = d;
        *snap = cand;
    }
}

/// Pulls a window's top-left flush against the nearest neighbour edge within [`EDGE_MAGNET`], per axis, when the
/// windows sit beside each other on that axis (`WindowSnap.SnapToRects`). The first of equally near candidates
/// wins, so the order of `others` matters.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn snap_to_rects(x: f32, y: f32, w: f32, h: f32, others: &[PlaceRect]) -> (f32, f32) {
    let m = EDGE_MAGNET;
    let (mut best_dx, mut sx) = (m, x);
    let (mut best_dy, mut sy) = (m, y);
    for o in others {
        if y < o.y + o.h + m && o.y < y + h + m {
            consider(x, o.x - w, &mut best_dx, &mut sx);
            consider(x, o.x + o.w, &mut best_dx, &mut sx);
            consider(x, o.x, &mut best_dx, &mut sx);
            consider(x, o.x + o.w - w, &mut best_dx, &mut sx);
        }
        if x < o.x + o.w + m && o.x < x + w + m {
            consider(y, o.y - h, &mut best_dy, &mut sy);
            consider(y, o.y + o.h, &mut best_dy, &mut sy);
            consider(y, o.y, &mut best_dy, &mut sy);
            consider(y, o.y + o.h - h, &mut best_dy, &mut sy);
        }
    }
    (sx, sy)
}

/// A moved window's top-left: the grid, then the screen edges, then (with edge snap on) a neighbour's edge,
/// which wins. The chat window's move, which every snapping CX window repeats.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn snap_move(
    s: &SnapSettings,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    others: &[PlaceRect],
) -> (f32, f32) {
    let (x, y) = snap_rect(s, x, y, w, h);
    if s.edge_thresh > 0.0 { snap_to_rects(x, y, w, h, others) } else { (x, y) }
}

/// One side of a window resized by its far (right or bottom) edge: the length the press began with plus the
/// pointer's travel, its far edge on the grid when the grid is on, at least `min_len`, and flush with the
/// screen edge when within the magnet. `axis` 0 is x, else y. The chat window's resize.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn snap_far(
    s: &SnapSettings,
    axis: u8,
    origin: f32,
    start_len: f32,
    delta: f32,
    min_len: f32,
) -> f32 {
    let (centre, vp) = if axis == 0 { (s.centre_x, s.vp_w) } else { (s.centre_y, s.vp_h) };
    let mut len = if s.grid_px > 0.0 {
        max_f32(min_len, grid_line(origin + start_len + delta, centre, s.grid_px) - origin)
    } else {
        max_f32(min_len, start_len + delta)
    };
    if s.edge_thresh > 0.0 && abs_f32(origin + len - vp) < s.edge_thresh {
        len = max_f32(min_len, vp - origin);
    }
    len
}

/// Pulls the resized edges in `edges` (`EDGE_*` mask) flush against the nearest neighbour edge within
/// [`EDGE_MAGNET`] when the windows sit beside each other on the perpendicular axis, respecting `[min, max]`
/// size bounds. Both axes read the same pre-snap `(x, y, w, h)` so diagonal corner resizes are symmetric.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[allow(clippy::too_many_arguments)]
pub fn snap_resize_to_rects(
    edges: u8,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    min_w: f32,
    max_w: f32,
    min_h: f32,
    max_h: f32,
    others: &[PlaceRect],
) -> (f32, f32, f32, f32) {
    let m = EDGE_MAGNET;
    let right = x + w;
    let bottom = y + h;
    let (mut nx, mut ny, mut nw, mut nh) = (x, y, w, h);

    if edges & EDGE_RIGHT != 0 {
        let (lo, hi) = (x + min_w, x + max_w);
        let (mut best, mut snap) = (m, right);
        for o in others {
            if y < o.y + o.h + m && o.y < bottom + m {
                let c0 = o.x;
                if c0 >= lo && c0 <= hi {
                    consider(right, c0, &mut best, &mut snap);
                }
                let c1 = o.x + o.w;
                if c1 >= lo && c1 <= hi {
                    consider(right, c1, &mut best, &mut snap);
                }
            }
        }
        nw = snap - x;
    } else if edges & EDGE_LEFT != 0 {
        let (lo, hi) = (right - max_w, right - min_w);
        let (mut best, mut snap) = (m, x);
        for o in others {
            if y < o.y + o.h + m && o.y < bottom + m {
                let c0 = o.x;
                if c0 >= lo && c0 <= hi {
                    consider(x, c0, &mut best, &mut snap);
                }
                let c1 = o.x + o.w;
                if c1 >= lo && c1 <= hi {
                    consider(x, c1, &mut best, &mut snap);
                }
            }
        }
        nx = snap;
        nw = right - snap;
    }

    if edges & EDGE_BOTTOM != 0 {
        let (lo, hi) = (y + min_h, y + max_h);
        let (mut best, mut snap) = (m, bottom);
        for o in others {
            if x < o.x + o.w + m && o.x < right + m {
                let c0 = o.y;
                if c0 >= lo && c0 <= hi {
                    consider(bottom, c0, &mut best, &mut snap);
                }
                let c1 = o.y + o.h;
                if c1 >= lo && c1 <= hi {
                    consider(bottom, c1, &mut best, &mut snap);
                }
            }
        }
        nh = snap - y;
    } else if edges & EDGE_TOP != 0 {
        let (lo, hi) = (bottom - max_h, bottom - min_h);
        let (mut best, mut snap) = (m, y);
        for o in others {
            if x < o.x + o.w + m && o.x < right + m {
                let c0 = o.y;
                if c0 >= lo && c0 <= hi {
                    consider(y, c0, &mut best, &mut snap);
                }
                let c1 = o.y + o.h;
                if c1 >= lo && c1 <= hi {
                    consider(y, c1, &mut best, &mut snap);
                }
            }
        }
        ny = snap;
        nh = bottom - snap;
    }

    (nx, ny, nw, nh)
}

/// Whether a pointer `(dx, dy)` from its press is past a drag `threshold` (radial): at it counts when
/// `inclusive` (the chat tab drag), only beyond it otherwise (the minimap).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn drag_passed(dx: f32, dy: f32, threshold: f32, inclusive: bool) -> bool {
    let d2 = dx * dx + dy * dy;
    let t2 = threshold * threshold;
    if inclusive {
        // C#'s `d2 < t2` holds the press, so anything else (NaN included) passes.
        !matches!(d2.partial_cmp(&t2), Some(core::cmp::Ordering::Less))
    } else {
        d2 > t2
    }
}

/// `SpellChrome.EaseOutCubic`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn ease_out_cubic(t: f32) -> f32 {
    let u = 1.0 - clamp_f32(t, 0.0, 1.0);
    1.0 - u * u * u
}

/// The open fade `elapsed` seconds into a fade of `dur` seconds (already scaled by `ui.motion`): the eased
/// alpha and whether the fade still runs. A finished fade, or none, is fully open.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn open_fade(elapsed: f64, dur: f32) -> (f32, bool) {
    if dur > 0.0 && elapsed < dur as f64 {
        (ease_out_cubic((elapsed / dur as f64) as f32), true)
    } else {
        (1.0, false)
    }
}

/// Grip corners, as a bit mask: which corners of a frame's zone region take a two-edge corner grab. They are
/// tried in this order, bottom-right first (the one grip round 1's frame and the chat window offer).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GRIP_BOTTOM_RIGHT: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GRIP_BOTTOM_LEFT: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GRIP_TOP_RIGHT: u8 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GRIP_TOP_LEFT: u8 = 8;

/// How one axis of a resize lands: free (the floor and the cap only), the chat window's far-edge snap (grid,
/// floor, screen edge; a near edge stays free), or the dialog's grid (either edge on the grid, no screen-edge
/// magnet, a near edge kept on screen).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RESIZE_FREE: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RESIZE_FAR_SNAP: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RESIZE_GRID: u8 = 2;

/// Where a frame's resize zones sit and how deep they are, for [`zone_edges`]. Mirrored by
/// `RustUiFrameZones` in C#.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FrameZones {
    /// The region the zones are measured from (the window, or the part of it that resizes).
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    /// A corner grip's reach in px from its corner on each axis; 0 for no grips.
    pub grip: f32,
    /// A side band's depth in px; 0 for no bands.
    pub edge: f32,
    /// The edges a resize may move (`EDGE_*` mask); 0 offers nothing.
    pub allowed: u8,
    /// The corners that grip (`GRIP_*` mask); a corner grips only when both its edges are allowed.
    pub grips: u8,
    /// 1: a near (left or top) zone counts its own boundary (`<=`), as the dialog's do; else it stops short (`<`).
    pub inclusive: u8,
    /// 1: a point outside the region (its boundary counts as inside) takes no zone, as the dialog's and the chat
    /// grip's.
    pub bounded: u8,
}

#[cfg(verus_keep_ghost)]
verus! {

#[verifier::external_type_specification]
pub struct ExFrameZones(FrameZones);

/// The horizontal side band a pointer takes: the near (left) band first, a band the frame does not resize by
/// never taking it.
pub open spec fn band_h_spec(near: bool, far: bool, allow_l: bool, allow_r: bool) -> int {
    if near && allow_l { EDGE_LEFT as int } else if far && allow_r { EDGE_RIGHT as int } else { 0 }
}

/// The vertical side band a pointer takes, the top band first.
pub open spec fn band_v_spec(near: bool, far: bool, allow_t: bool, allow_b: bool) -> int {
    if near && allow_t { EDGE_TOP as int } else if far && allow_b { EDGE_BOTTOM as int } else { 0 }
}

} // verus!

/// The corner grab of the first grip the pointer is in, tried bottom-right, bottom-left, top-right, top-left:
/// the two edges that corner moves, or 0 for none.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <= EDGE_ALL,
        br ==> r == EDGE_RIGHT + EDGE_BOTTOM,
        (!br && bl) ==> r == EDGE_LEFT + EDGE_BOTTOM,
        (!br && !bl && tr) ==> r == EDGE_RIGHT + EDGE_TOP,
        (!br && !bl && !tr && tl) ==> r == EDGE_LEFT + EDGE_TOP,
        (r == 0) == (!br && !bl && !tr && !tl),
))]
pub const fn grip_pick(br: bool, bl: bool, tr: bool, tl: bool) -> u8 {
    if br {
        EDGE_RIGHT + EDGE_BOTTOM
    } else if bl {
        EDGE_LEFT + EDGE_BOTTOM
    } else if tr {
        EDGE_RIGHT + EDGE_TOP
    } else if tl {
        EDGE_LEFT + EDGE_TOP
    } else {
        0
    }
}

/// The side bands under a pointer: on each axis the near band first, then the far one, a band the frame does
/// not resize by never taking the pointer (so a narrow window's disallowed near band cannot hide its far one).
/// Left and right never come together, nor top and bottom.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r as int == band_h_spec(near_x, far_x, allow_l, allow_r) + band_v_spec(near_y, far_y, allow_t, allow_b),
        r <= EDGE_ALL,
        (r == 0) == (!(near_x && allow_l) && !(far_x && allow_r) && !(near_y && allow_t) && !(far_y && allow_b)),
))]
#[allow(clippy::too_many_arguments)]
pub const fn band_edges(
    near_x: bool,
    far_x: bool,
    near_y: bool,
    far_y: bool,
    allow_l: bool,
    allow_t: bool,
    allow_r: bool,
    allow_b: bool,
) -> u8 {
    let h = if near_x && allow_l {
        EDGE_LEFT
    } else if far_x && allow_r {
        EDGE_RIGHT
    } else {
        0
    };
    let v = if near_y && allow_t {
        EDGE_TOP
    } else if far_y && allow_b {
        EDGE_BOTTOM
    } else {
        0
    };
    h + v
}

/// The resize edges under a pointer, 0 for none: a grip corner first ([`grip_pick`]'s order), then the side
/// bands ([`band_edges`]). Far zones count their boundary (`>=`); near zones do when [`FrameZones::inclusive`]
/// is set. With round 1's settings (`grips` bottom-right, `inclusive` and `bounded` 0, no bands) this is
/// round 1's `WindowFrame.EdgesAt`, value for value.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn zone_edges(z: &FrameZones, px: f32, py: f32) -> u8 {
    let allowed = z.allowed % 16;
    if allowed == 0 {
        return 0;
    }
    let (x0, y0) = (z.x, z.y);
    let (x1, y1) = (z.x + z.w, z.y + z.h);
    if z.bounded != 0 && (px < x0 || px > x1 || py < y0 || py > y1) {
        return 0;
    }
    let incl = z.inclusive != 0;
    let near = |p: f32, lim: f32| if incl { p <= lim } else { p < lim };
    let (al, at, ar, ab) = (
        allowed & EDGE_LEFT != 0,
        allowed & EDGE_TOP != 0,
        allowed & EDGE_RIGHT != 0,
        allowed & EDGE_BOTTOM != 0,
    );
    let g = z.grip;
    if g > 0.0 {
        let (gl, gr) = (near(px, x0 + g), px >= x1 - g);
        let (gt, gb) = (near(py, y0 + g), py >= y1 - g);
        let corner = grip_pick(
            z.grips & GRIP_BOTTOM_RIGHT != 0 && ar && ab && gr && gb,
            z.grips & GRIP_BOTTOM_LEFT != 0 && al && ab && gl && gb,
            z.grips & GRIP_TOP_RIGHT != 0 && ar && at && gr && gt,
            z.grips & GRIP_TOP_LEFT != 0 && al && at && gl && gt,
        );
        if corner != 0 {
            return corner;
        }
    }
    let e = z.edge;
    if e <= 0.0 {
        return 0;
    }
    band_edges(near(px, x0 + e), px >= x1 - e, near(py, y0 + e), py >= y1 - e, al, at, ar, ab)
}

/// A resize's floor and cap: with `min_bounded_by_max` the floor gives way to a smaller cap (the quickcast
/// window: `min = Min(min, max)`), else the cap gives way to the floor (the full map: `max = Max(min, max)`).
/// Either way `min <= max` after, so a clamp between them is well formed.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn size_bounds(min: f32, max: f32, min_bounded_by_max: bool) -> (f32, f32) {
    if min_bounded_by_max { (min_f32(min, max), max) } else { (min, max_f32(min, max)) }
}

/// One axis of a resize by one edge: the far (right or bottom) edge when `far`, else the near one, which moves
/// the window's position and keeps the opposite edge still. `origin` and `start_len` are the axis as the press
/// found it, `delta` the pointer's travel since; answers the new position and length. `axis` 0 is x, else y
/// (it picks the grid anchor). `max_len` is `f32::INFINITY` for no cap. See [`RESIZE_FREE`] for the modes;
/// [`RESIZE_FAR_SNAP`] on the far edge is [`snap_far`], then the cap.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[allow(clippy::too_many_arguments)]
pub fn resize_axis(
    s: &SnapSettings,
    axis: u8,
    mode: u8,
    far: bool,
    origin: f32,
    start_len: f32,
    delta: f32,
    min_len: f32,
    max_len: f32,
) -> (f32, f32) {
    let (centre, sp) = (if axis == 0 { s.centre_x } else { s.centre_y }, s.grid_px);
    if far {
        let len = if mode == RESIZE_FAR_SNAP {
            min_f32(snap_far(s, axis, origin, start_len, delta, min_len), max_len)
        } else if mode == RESIZE_GRID {
            // DialogService's right and bottom edges: the floor, then the far edge on the grid, floored again.
            let mut len = max_f32(min_len, start_len + delta);
            if sp > 0.0 {
                len = max_f32(min_len, grid_line(origin + len, centre, sp) - origin);
            }
            min_f32(len, max_len)
        } else {
            clamp_f32(start_len + delta, min_len, max_len)
        };
        return (origin, len);
    }
    let right = origin + start_len;
    if mode == RESIZE_GRID {
        // DialogService's left edge: on the grid, never past the floor, never off the screen's left.
        let mut nx = min_f32(right - min_len, origin + delta);
        if sp > 0.0 {
            nx = grid_line(nx, centre, sp);
            nx = min_f32(right - min_len, nx);
        }
        nx = max_f32(nx, right - max_len);
        if nx < 0.0 {
            nx = 0.0;
        }
        return (nx, right - nx);
    }
    let len = clamp_f32(start_len - delta, min_len, max_len);
    (right - len, len)
}

/// Keeps one axis of a window inside a span: `pos` clamped so the window, with `lo` px kept clear before it and
/// `hi` after (an outer frame the window draws around itself), stays within `[start, start + len]`; a window too
/// big for the span sits at its start. With no margins and a span from 0 this is `Window.ClampAxis`; with the
/// minimap's margins it is its drag clamp.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn clamp_span(pos: f32, size: f32, lo: f32, hi: f32, start: f32, len: f32) -> f32 {
    let min = start + lo;
    clamp_f32(pos, min, max_f32(min, start + len - size - hi))
}

/// The corner a corner grip anchors on one axis: past the far side and its margin when the grip is on the near
/// side (`near_grip`), else before the near side and its margin. `MinimapWindow`'s resize anchor.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn anchor_of(pos: f32, len: f32, lo: f32, hi: f32, near_grip: bool) -> f32 {
    if near_grip { pos + len + hi } else { pos - lo }
}

/// The position that puts a window of `len` and its margins against an [`anchor_of`] anchor.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn place_from_anchor(anchor: f32, len: f32, lo: f32, hi: f32, near_grip: bool) -> f32 {
    if near_grip { anchor - len - hi } else { anchor + lo }
}

/// A square resize's first step (the minimap): the side the press began with plus the pointer's larger travel
/// away from the anchored corner, between `min` and `max`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn square_target(start: f32, dx: f32, dy: f32, grip_left: bool, grip_top: bool, min: f32, max: f32) -> f32 {
    let sx = if grip_left { -dx } else { dx };
    let sy = if grip_top { -dy } else { dy };
    let delta = if abs_f32(sx) >= abs_f32(sy) { sx } else { sy };
    clamp_f32(start + delta, min, max)
}

/// A square resize's fit (the minimap): `next` capped so the window, its `pad_w`/`pad_h` margins and the
/// `extra_h` strip under it fit between the anchor (`ax`, `ay`) and the viewport (`vw`, `vh`) on the side
/// the grip faces, then pulled flush with a screen edge within the magnet of [`SnapSettings`].
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[allow(clippy::too_many_arguments)]
pub fn square_fit(
    s: &SnapSettings,
    next: f32,
    ax: f32,
    ay: f32,
    grip_left: bool,
    grip_top: bool,
    pad_w: f32,
    pad_h: f32,
    extra_h: f32,
    min: f32,
    max: f32,
    vw: f32,
    vh: f32,
) -> f32 {
    let avail_w = (if grip_left { ax } else { vw - ax }) - pad_w;
    let avail_h = (if grip_top { ay } else { vh - ay }) - extra_h - pad_h;
    let max_px = max_f32(min, min_f32(max, min_f32(avail_w, avail_h)));
    let mut next = clamp_f32(next, min, max_px);
    let t = s.edge_thresh;
    if t > 0.0 {
        if grip_left {
            if abs_f32(ax - (next + pad_w)) < t {
                next = clamp_f32(ax - pad_w, min, max_px);
            }
        } else if abs_f32(ax + next + pad_w - s.vp_w) < t {
            next = clamp_f32(s.vp_w - ax - pad_w, min, max_px);
        }
        if grip_top {
            if abs_f32(ay - (next + extra_h + pad_h)) < t {
                next = clamp_f32(ay - extra_h - pad_h, min, max_px);
            }
        } else if abs_f32(ay + next + extra_h + pad_h - s.vp_h) < t {
            next = clamp_f32(s.vp_h - ay - extra_h - pad_h, min, max_px);
        }
    }
    next
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(x: f32, y: f32, w: f32, h: f32) -> PlaceRect {
        PlaceRect { x, y, w, h }
    }

    const SCREEN: SnapSettings = SnapSettings {
        grid_px: 0.0,
        centre_x: 960.0,
        centre_y: 540.0,
        edge_thresh: 0.0,
        vp_w: 1920.0,
        vp_h: 1080.0,
    };

    #[test]
    fn grid_line_rounds_ties_to_even_like_csharp_math_round() {
        assert_eq!(grid_line(103.0, 960.0, 16.0), 96.0); // -53.5625 -> -54
        assert_eq!(grid_line(968.0, 960.0, 16.0), 960.0); // 0.5 -> 0
        assert_eq!(grid_line(984.0, 960.0, 16.0), 992.0); // 1.5 -> 2
        assert_eq!(grid_line(936.0, 960.0, 16.0), 928.0); // -1.5 -> -2
    }

    #[test]
    fn snap_rect_grid_then_strict_edges() {
        let mut s = SCREEN;
        s.edge_thresh = EDGE_MAGNET;
        assert_eq!(snap_rect(&s, 5.0, 1000.0, 100.0, 70.0), (0.0, 1010.0));
        // At the magnet's reach is outside it.
        assert_eq!(snap_rect(&s, 12.0, 500.0, 100.0, 70.0), (12.0, 500.0));
        assert_eq!(snap_rect(&s, 1815.0, -11.5, 100.0, 70.0), (1820.0, 0.0));
        s.grid_px = 16.0;
        assert_eq!(snap_rect(&s, 103.0, 545.0, 100.0, 70.0), (96.0, 540.0));
        let off = SnapSettings::off();
        assert_eq!(snap_rect(&off, 3.0, 4.0, 10.0, 10.0), (3.0, 4.0));
    }

    #[test]
    fn snap_to_rects_pulls_flush_and_first_equal_candidate_wins() {
        let beside = [r(0.0, 90.0, 200.0, 80.0)];
        assert_eq!(snap_to_rects(205.0, 100.0, 100.0, 50.0, &beside), (200.0, 90.0));
        let both = [r(0.0, 0.0, 100.0, 10.0), r(106.0, 0.0, 50.0, 10.0)];
        assert_eq!(snap_to_rects(103.0, 0.0, 10.0, 10.0, &both), (100.0, 0.0));
        // Diagonally apart: neither axis overlaps, nothing pulls.
        let far = [r(0.0, 0.0, 100.0, 100.0)];
        assert_eq!(snap_to_rects(500.0, 500.0, 10.0, 10.0, &far), (500.0, 500.0));
        assert_eq!(snap_to_rects(7.0, 8.0, 1.0, 1.0, &[]), (7.0, 8.0));
    }

    #[test]
    fn snap_move_rect_pull_only_with_edge_snap() {
        let rects = [r(0.0, 90.0, 200.0, 80.0)];
        assert_eq!(snap_move(&SCREEN, 205.0, 100.0, 100.0, 50.0, &rects), (205.0, 100.0));
        let mut s = SCREEN;
        s.edge_thresh = EDGE_MAGNET;
        assert_eq!(snap_move(&s, 205.0, 100.0, 100.0, 50.0, &rects), (200.0, 90.0));
    }

    #[test]
    fn snap_move_matches_window_place_when_on_screen() {
        use crate::nui::window_place::{SnapRules, snap_move as nui_move};
        let rules = SnapRules { grid_px: 16.0, edges: true, vp_w: 1920.0, vp_h: 1080.0 };
        let mut s = SCREEN;
        s.grid_px = 16.0;
        s.edge_thresh = EDGE_MAGNET;
        let rects = [r(0.0, 90.0, 200.0, 80.0), r(600.0, 600.0, 300.0, 200.0)];
        for &(x, y) in &[(205.0f32, 100.0f32), (103.0, 545.0), (905.0, 611.0), (1500.0, 700.0)] {
            let nui = nui_move(r(x, y, 100.0, 50.0), &rules, &rects);
            assert_eq!(snap_move(&s, x, y, 100.0, 50.0, &rects), nui, "at ({x}, {y})");
        }
    }

    #[test]
    fn snap_far_grid_floor_and_edge() {
        let mut s = SCREEN;
        assert_eq!(snap_far(&s, 0, 100.0, 300.0, 5.5, 200.0), 305.5);
        assert_eq!(snap_far(&s, 0, 100.0, 300.0, -150.0, 200.0), 200.0);
        s.grid_px = 16.0;
        assert_eq!(snap_far(&s, 0, 100.0, 300.0, 5.5, 200.0), 300.0); // far edge 405.5 -> 400
        s.grid_px = 0.0;
        s.edge_thresh = EDGE_MAGNET;
        assert_eq!(snap_far(&s, 0, 1500.0, 400.0, 15.0, 200.0), 420.0);
        assert_eq!(snap_far(&s, 1, 1000.0, 70.0, 3.0, 50.0), 80.0);
    }

    #[test]
    fn drag_threshold_inclusive_and_strict() {
        assert!(!drag_passed(3.0, 4.0, 5.0, false));
        assert!(drag_passed(3.0, 4.0, 5.0, true));
        assert!(drag_passed(3.0, 4.1, 5.0, false));
        assert!(!drag_passed(3.0, 3.0, 6.0, true));
    }

    #[test]
    fn ease_and_open_fade_match_spellbook() {
        assert_eq!(ease_out_cubic(0.5), 0.875);
        assert_eq!(ease_out_cubic(-1.0), 0.0);
        assert_eq!(ease_out_cubic(2.0), 1.0);
        let dur = 0.12f32;
        assert_eq!(open_fade(0.06, dur), (ease_out_cubic((0.06f64 / dur as f64) as f32), true));
        assert_eq!(open_fade(0.12, dur), (1.0, false)); // 0.12 (f64) is past 0.12f32 widened
        assert_eq!(open_fade(0.0, dur), (0.0, true));
        assert_eq!(open_fade(0.05, 0.0), (1.0, false));
    }

    #[test]
    fn sync_matches_quickbar_tick() {
        let mut s = SnapSettings::off();
        sync_snap_settings(&mut s, true, 16, true, 1920, 1080);
        let mut want = SCREEN;
        want.grid_px = 16.0;
        want.edge_thresh = EDGE_MAGNET;
        assert_eq!(s, want);
        sync_snap_settings(&mut s, false, 16, false, 1280, 720);
        // Turning off keeps the anchor and the screen, as QuickbarService.Tick did.
        assert_eq!(s, SCREEN);
        sync_snap_settings(&mut s, true, 0, true, 0, 0);
        assert_eq!((s.grid_px, s.edge_thresh), (0.0, 0.0));
        // No viewport yet: the grid still turns on, anchored at 0; the edges stay off.
        sync_snap_settings(&mut s, true, 25, true, 0, 0);
        assert_eq!((s.grid_px, s.centre_x, s.centre_y, s.edge_thresh), (25.0, 0.0, 0.0, 0.0));
        sync_snap_settings(&mut s, true, 10, true, 1281, 721);
        assert_eq!((s.centre_x, s.centre_y), (640.5, 360.5));
    }

    #[test]
    fn grab_press_lock_and_mask() {
        let mut g = FrameGrab::new();
        assert!(!g.press(0, true, false));
        assert_eq!(g, FrameGrab::new());
        assert!(g.press(0, false, false));
        assert_eq!(g, FrameGrab { kind: GRAB_MOVE, edges: 0 });
        assert!(g.press(0x10 | EDGE_RIGHT | EDGE_BOTTOM, false, false));
        assert_eq!(g, FrameGrab { kind: GRAB_RESIZE, edges: EDGE_RIGHT | EDGE_BOTTOM });
        assert!(g.press(EDGE_LEFT, true, true));
        assert_eq!(g, FrameGrab { kind: GRAB_PENDING, edges: EDGE_LEFT });
    }

    #[test]
    fn grab_pending_becomes_click_or_drag() {
        let mut g = FrameGrab::new();
        g.press(0, false, true);
        assert_eq!(g.motion(false, false, false), STEP_IDLE);
        assert!(!g.placing());
        assert_eq!(g.release(), RELEASE_CLICK);
        assert!(!g.active());

        g.press(0, false, true);
        // Locked: the minimap's click survives a long drag.
        assert_eq!(g.motion(true, true, false), STEP_IDLE);
        assert_eq!(g.release(), RELEASE_CLICK);

        g.press(EDGE_RIGHT, false, true);
        assert_eq!(g.motion(true, false, false), STEP_APPLY);
        assert_eq!(g.kind, GRAB_RESIZE);
        // Placing does not fall back under the threshold.
        assert_eq!(g.motion(false, false, false), STEP_APPLY);
        assert_eq!(g.release(), RELEASE_RESIZED);
    }

    #[test]
    fn grab_lock_mid_drag_holds_or_cancels() {
        let mut g = FrameGrab::new();
        g.press(0, false, false);
        assert_eq!(g.motion(true, true, false), STEP_IDLE);
        assert!(g.placing());
        assert_eq!(g.release(), RELEASE_MOVED);
        g.press(0, false, false);
        assert_eq!(g.motion(true, true, true), STEP_CANCELLED);
        assert_eq!(g.release(), RELEASE_NONE);
        g.press(EDGE_BOTTOM, false, false);
        assert!(g.cancel());
        assert!(!g.cancel());
        assert_eq!(g.motion(true, false, false), STEP_IDLE);
    }

    fn zones(x: f32, y: f32, w: f32, h: f32, grip: f32, edge: f32, allowed: u8) -> FrameZones {
        FrameZones { x, y, w, h, grip, edge, allowed, grips: GRIP_BOTTOM_RIGHT, inclusive: 0, bounded: 0 }
    }

    #[test]
    fn grip_pick_order_and_band_exclusion() {
        assert_eq!(grip_pick(true, true, true, true), EDGE_RIGHT | EDGE_BOTTOM);
        assert_eq!(grip_pick(false, true, true, false), EDGE_LEFT | EDGE_BOTTOM);
        assert_eq!(grip_pick(false, false, false, true), EDGE_LEFT | EDGE_TOP);
        assert_eq!(grip_pick(false, false, false, false), 0);
        // Near wins over far; a disallowed near band does not hide the far one.
        assert_eq!(band_edges(true, true, false, false, true, true, true, true), EDGE_LEFT);
        assert_eq!(band_edges(true, true, false, false, false, true, true, true), EDGE_RIGHT);
        assert_eq!(band_edges(false, true, true, true, true, false, true, true), EDGE_RIGHT | EDGE_BOTTOM);
    }

    #[test]
    fn zone_edges_round_one_default() {
        // Round 1's WindowFrame.EdgesAt at scale 1: a 12 px grip at the bottom-right, no bands, R|B allowed.
        let z = zones(100.0, 100.0, 200.0, 150.0, 12.0, 0.0, EDGE_RIGHT | EDGE_BOTTOM);
        assert_eq!(zone_edges(&z, 295.0, 245.0), EDGE_RIGHT | EDGE_BOTTOM);
        assert_eq!(zone_edges(&z, 288.0, 238.0), EDGE_RIGHT | EDGE_BOTTOM); // the reach itself counts
        assert_eq!(zone_edges(&z, 287.9, 245.0), 0);
        assert_eq!(zone_edges(&z, 500.0, 500.0), EDGE_RIGHT | EDGE_BOTTOM); // not bounded, as round 1
        assert_eq!(zone_edges(&zones(100.0, 100.0, 200.0, 150.0, 12.0, 0.0, 0), 295.0, 245.0), 0);
    }

    #[test]
    fn zone_edges_quickcast_grip_and_bands() {
        // QuickcastWindow: window (100,100,300,200), corner 12 px, right/bottom bands 8 px, unscaled.
        let z = zones(100.0, 100.0, 300.0, 200.0, 12.0, 8.0, EDGE_RIGHT | EDGE_BOTTOM);
        assert_eq!(zone_edges(&z, 390.0, 290.0), EDGE_RIGHT | EDGE_BOTTOM);
        assert_eq!(zone_edges(&z, 395.0, 150.0), EDGE_RIGHT);
        assert_eq!(zone_edges(&z, 391.9, 150.0), 0);
        assert_eq!(zone_edges(&z, 200.0, 292.0), EDGE_BOTTOM);
        assert_eq!(zone_edges(&z, 105.0, 105.0), 0); // no left or top band
    }

    #[test]
    fn zone_edges_dialog_body_inclusive_bounded() {
        // DialogService.ResizeHit: body (100,200)-(500,500), grip 16, edge 6, grips BR then BL, L|R|B.
        let z = FrameZones {
            grips: GRIP_BOTTOM_RIGHT | GRIP_BOTTOM_LEFT,
            inclusive: 1,
            bounded: 1,
            ..zones(100.0, 200.0, 400.0, 300.0, 16.0, 6.0, EDGE_LEFT | EDGE_RIGHT | EDGE_BOTTOM)
        };
        assert_eq!(zone_edges(&z, 490.0, 495.0), EDGE_RIGHT | EDGE_BOTTOM);
        assert_eq!(zone_edges(&z, 116.0, 484.0), EDGE_LEFT | EDGE_BOTTOM);
        assert_eq!(zone_edges(&z, 106.0, 300.0), EDGE_LEFT);
        assert_eq!(zone_edges(&z, 494.0, 300.0), EDGE_RIGHT);
        assert_eq!(zone_edges(&z, 300.0, 494.0), EDGE_BOTTOM);
        assert_eq!(zone_edges(&z, 300.0, 205.0), 0); // no top band
        assert_eq!(zone_edges(&z, 500.5, 300.0), 0); // outside the body
        assert_eq!(zone_edges(&z, 500.0, 500.0), EDGE_RIGHT | EDGE_BOTTOM); // its boundary is inside
        let strict = FrameZones { inclusive: 0, ..z };
        assert_eq!(zone_edges(&strict, 106.0, 300.0), 0);
    }

    #[test]
    fn size_bounds_quickcast_and_map() {
        // Quickcast: max = Max(80, Min(vw-16, vw-X)) at vw 200, X 100 is 100; the 150 floor gives way.
        assert_eq!(size_bounds(150.0, 100.0, true), (100.0, 100.0));
        // Full map at X 1700 on 1920: vw-X 220 is under the 380 floor; the cap gives way.
        assert_eq!(size_bounds(380.0, 220.0, false), (380.0, 380.0));
        assert_eq!(size_bounds(150.0, 900.0, true), (150.0, 900.0));
    }

    #[test]
    fn resize_axis_free_matches_round_one_and_caps() {
        let s = SCREEN;
        let inf = f32::INFINITY;
        // Round 1's far edge: Math.Max(MinW, start + dx).
        assert_eq!(resize_axis(&s, 0, RESIZE_FREE, true, 100.0, 200.0, 10.0, 50.0, inf), (100.0, 210.0));
        assert_eq!(resize_axis(&s, 0, RESIZE_FREE, true, 100.0, 200.0, -400.0, 50.0, inf), (100.0, 50.0));
        // Round 1's near edge: the far edge stays at 300.
        assert_eq!(resize_axis(&s, 0, RESIZE_FREE, false, 100.0, 200.0, 30.0, 50.0, inf), (130.0, 170.0));
        assert_eq!(resize_axis(&s, 0, RESIZE_FREE, false, 100.0, 200.0, 190.0, 50.0, inf), (250.0, 50.0));
        // Quickcast: Clamp(300 + 1000, 150, 900).
        assert_eq!(resize_axis(&s, 0, RESIZE_FREE, true, 100.0, 300.0, 1000.0, 150.0, 900.0), (100.0, 900.0));
        // The chat far-edge snap is snap_far, the cap a no-op at infinity; its near edge stays free.
        let mut g = SCREEN;
        g.grid_px = 16.0;
        assert_eq!(resize_axis(&g, 0, RESIZE_FAR_SNAP, true, 100.0, 300.0, 3.5, 50.0, inf), (100.0, 300.0));
        assert_eq!(resize_axis(&g, 0, RESIZE_FAR_SNAP, false, 100.0, 300.0, 3.5, 50.0, inf), (103.5, 296.5));
    }

    #[test]
    fn resize_axis_grid_matches_dialog() {
        let mut s = SCREEN;
        s.grid_px = 16.0;
        let inf = f32::INFINITY;
        // Right edge +23.5 from x 100, width 400, floor 300: far edge 523.5 -> line 528.
        assert_eq!(resize_axis(&s, 0, RESIZE_GRID, true, 100.0, 400.0, 23.5, 300.0, inf), (100.0, 428.0));
        // Right edge -200: floored to 300 first; its far edge 400 is a line.
        assert_eq!(resize_axis(&s, 0, RESIZE_GRID, true, 100.0, 400.0, -200.0, 300.0, inf), (100.0, 300.0));
        // Left edge +37: 137 -> line 144, short of the floor's 200.
        assert_eq!(resize_axis(&s, 0, RESIZE_GRID, false, 100.0, 400.0, 37.0, 300.0, inf), (144.0, 356.0));
        // Left edge -150: -50 -> line -48 -> kept on screen at 0.
        assert_eq!(resize_axis(&s, 0, RESIZE_GRID, false, 100.0, 400.0, -150.0, 300.0, inf), (0.0, 500.0));
        // Bottom (axis 1, lines from y 540): y 200, max height 280 + 3 -> far edge 483 -> line 476.
        assert_eq!(resize_axis(&s, 1, RESIZE_GRID, true, 200.0, 280.0, 3.0, 120.0, inf), (200.0, 276.0));
        // Grid off: the floor only.
        assert_eq!(resize_axis(&SCREEN, 0, RESIZE_GRID, true, 100.0, 400.0, 23.5, 300.0, inf), (100.0, 423.5));
    }

    #[test]
    fn clamp_span_is_clamp_axis_and_minimap_margins() {
        // Window.ClampAxis: clamp(pos, 0, max(0, vp - size)).
        assert_eq!(clamp_span(850.0, 200.0, 0.0, 0.0, 0.0, 800.0), 600.0);
        assert_eq!(clamp_span(-5.0, 200.0, 0.0, 0.0, 0.0, 800.0), 0.0);
        assert_eq!(clamp_span(50.0, 900.0, 0.0, 0.0, 0.0, 800.0), 0.0);
        // Minimap: Clamp(ox + L, L, Max(L, vw - Size - R)) with 4 px margins, 200 px on 1920.
        assert_eq!(clamp_span(1850.0, 200.0, 4.0, 4.0, 0.0, 1920.0), 1716.0);
        assert_eq!(clamp_span(1.0, 200.0, 4.0, 4.0, 0.0, 1920.0), 4.0);
    }

    #[test]
    fn square_resize_matches_minimap() {
        // Minimap at (1700,40), side 200, a 20 px pill strip, 4 px margins: the grip faces inward (bottom-left),
        // so the top-right corner anchors at (1904, 36).
        let (ax, ay) = (anchor_of(1700.0, 200.0, 4.0, 4.0, true), anchor_of(40.0, 220.0, 4.0, 4.0, false));
        assert_eq!((ax, ay), (1904.0, 36.0));
        let next = square_target(200.0, -50.0, 10.0, true, false, 100.0, 400.0);
        assert_eq!(next, 250.0);
        let mut s = SCREEN;
        s.edge_thresh = EDGE_MAGNET;
        let fit = square_fit(&s, next, ax, ay, true, false, 8.0, 8.0, 20.0, 100.0, 400.0, 1920.0, 1080.0);
        assert_eq!(fit, 250.0);
        assert_eq!(place_from_anchor(ax, fit, 4.0, 4.0, true), 1650.0);
        assert_eq!(place_from_anchor(ay, fit + 20.0, 4.0, 4.0, false), 40.0);
        // The vertical travel wins when larger; the 400 cap holds.
        assert_eq!(square_target(200.0, 5.0, 300.0, false, false, 100.0, 400.0), 400.0);
        // A bottom-right grip at (100,40) on a 2000x2000 viewport with the snap screen 1920 wide: 1810 is within
        // the magnet of the screen's right edge, so the side becomes 1920 - 96 - 8 = 1816.
        let ax = anchor_of(100.0, 200.0, 4.0, 4.0, false);
        let fit = square_fit(&s, 1810.0, ax, 36.0, false, false, 8.0, 8.0, 20.0, 100.0, 2000.0, 2000.0, 2000.0);
        assert_eq!(fit, 1816.0);
        // The room to the viewport's side caps it: 2000 - 96 - 8 = 1896.
        let fit = square_fit(&SCREEN, 1950.0, ax, 36.0, false, false, 8.0, 8.0, 20.0, 100.0, 2000.0, 2000.0, 2000.0);
        assert_eq!(fit, 1896.0);
    }

    #[test]
    fn snap_far_respects_min_len_near_screen_edge() {
        let mut s = SCREEN;
        s.edge_thresh = EDGE_MAGNET;
        // Origin 1800 on 1920 wide with min_len 200: screen edge 1920 is 120 px away (< min_len).
        assert_eq!(snap_far(&s, 0, 1800.0, 200.0, -75.0, 200.0), 200.0);
    }

    #[test]
    fn snap_resize_to_rects_handles_diagonal_near_bounds_and_ties() {
        let inf = f32::INFINITY;
        // Stacked chat windows: lower at (0, 780, 520, 300), upper dragged to (0, 400, 514, 375).
        // Bottom-right diagonal resize snaps right edge to 520 and bottom edge flush to 780.
        let lower = [PlaceRect { x: 0.0, y: 780.0, w: 520.0, h: 300.0 }];
        assert_eq!(
            snap_resize_to_rects(EDGE_RIGHT | EDGE_BOTTOM, 0.0, 400.0, 514.0, 375.0, 200.0, inf, 120.0, inf, &lower),
            (0.0, 400.0, 520.0, 380.0)
        );
        // Horizontal adjacency to quickbar: right edge snaps flush to quickbar left edge.
        let qbar = [PlaceRect { x: 600.0, y: 1000.0, w: 800.0, h: 40.0 }];
        assert_eq!(
            snap_resize_to_rects(EDGE_RIGHT, 100.0, 740.0, 494.0, 300.0, 200.0, inf, 120.0, inf, &qbar),
            (100.0, 740.0, 500.0, 300.0)
        );
        // Near-edge (left + top) resize keeps opposite corner anchored at (600, 500).
        let top_left_nb = [
            PlaceRect { x: 200.0, y: 100.0, w: 50.0, h: 400.0 },
            PlaceRect { x: 200.0, y: 100.0, w: 400.0, h: 50.0 },
        ];
        assert_eq!(
            snap_resize_to_rects(EDGE_LEFT | EDGE_TOP, 256.0, 155.0, 344.0, 345.0, 100.0, inf, 100.0, inf, &top_left_nb),
            (250.0, 150.0, 350.0, 350.0)
        );
        // Unreachable candidate behind min_w is ignored and does not shadow a valid candidate.
        let bounded = [
            PlaceRect { x: 295.0, y: 0.0, w: 10.0, h: 300.0 }, // left=295 < x+min_w=300 (rejected); right=305 valid (5 px from 300)
            PlaceRect { x: 309.0, y: 0.0, w: 10.0, h: 300.0 }, // 9 px from 300
        ];
        assert_eq!(
            snap_resize_to_rects(EDGE_RIGHT, 100.0, 0.0, 200.0, 200.0, 200.0, inf, 100.0, inf, &bounded),
            (100.0, 0.0, 205.0, 200.0)
        );
        // Max cap rejects candidate beyond x + max_w.
        let capped = [PlaceRect { x: 355.0, y: 0.0, w: 50.0, h: 200.0 }];
        assert_eq!(
            snap_resize_to_rects(EDGE_RIGHT, 100.0, 0.0, 250.0, 200.0, 100.0, 250.0, 100.0, inf, &capped),
            (100.0, 0.0, 250.0, 200.0)
        );
        // Non-overlapping perpendicular neighbour does not pull.
        let far = [PlaceRect { x: 520.0, y: 900.0, w: 200.0, h: 100.0 }];
        assert_eq!(
            snap_resize_to_rects(EDGE_RIGHT, 0.0, 0.0, 515.0, 300.0, 200.0, inf, 120.0, inf, &far),
            (0.0, 0.0, 515.0, 300.0)
        );
        // Equal distance tie breaks toward the first rect in others.
        let tied = [
            PlaceRect { x: 405.0, y: 0.0, w: 10.0, h: 200.0 },
            PlaceRect { x: 395.0, y: 0.0, w: 10.0, h: 200.0 },
        ];
        assert_eq!(
            snap_resize_to_rects(EDGE_RIGHT, 100.0, 0.0, 300.0, 200.0, 100.0, inf, 100.0, inf, &tied),
            (100.0, 0.0, 305.0, 200.0)
        );
    }

    #[test]
    fn snap_suppressed_matches_shift_bits_and_override() {
        assert!(!snap_suppressed(0x0000));
        assert!(snap_suppressed(0x0001)); // LShift
        assert!(snap_suppressed(0x0002)); // RShift
        assert!(snap_suppressed(0x0003)); // both
        assert!(!snap_suppressed(0x00C0)); // Ctrl
        assert!(!snap_suppressed(0x0100)); // LAlt
        assert!(snap_suppressed(0x0101)); // Shift + LAlt

        assert!(!resolve_snap_suppressed(-1, 0x0000));
        assert!(resolve_snap_suppressed(-1, 0x0001));
        assert!(!resolve_snap_suppressed(0, 0x0003));
        assert!(resolve_snap_suppressed(1, 0x0000));
    }

    #[test]
    fn effective_snap_settings_disables_snapping_and_keeps_bounds() {
        let s = SnapSettings {
            grid_px: 16.0,
            centre_x: 960.0,
            centre_y: 540.0,
            edge_thresh: EDGE_MAGNET,
            vp_w: 1920.0,
            vp_h: 1080.0,
        };
        assert_eq!(effective_snap_settings(s, false), s);
        let eff = effective_snap_settings(s, true);
        assert_eq!(
            eff,
            SnapSettings {
                grid_px: 0.0,
                centre_x: 960.0,
                centre_y: 540.0,
                edge_thresh: 0.0,
                vp_w: 1920.0,
                vp_h: 1080.0,
            }
        );

        let rects = [r(0.0, 90.0, 200.0, 80.0)];
        // Normal settings snap to neighbour/edge/grid; effective(true) preserves raw coordinates.
        assert_eq!(snap_move(&s, 205.0, 100.0, 100.0, 50.0, &rects), (200.0, 90.0));
        assert_eq!(snap_move(&eff, 205.0, 100.0, 100.0, 50.0, &rects), (205.0, 100.0));
        assert_eq!(snap_rect(&s, 5.0, 545.0, 100.0, 70.0), (0.0, 540.0));
        assert_eq!(snap_rect(&eff, 5.0, 545.0, 100.0, 70.0), (5.0, 545.0));

        // Far-edge snap disabled while floor remains enforced.
        assert_eq!(snap_far(&s, 0, 1500.0, 400.0, 15.0, 200.0), 420.0);
        assert_eq!(snap_far(&eff, 0, 1500.0, 400.0, 15.0, 200.0), 415.0);
        assert_eq!(snap_far(&eff, 0, 100.0, 300.0, -150.0, 200.0), 200.0);

        let inf = f32::INFINITY;
        // RESIZE_FAR_SNAP disabled while floor/cap remain enforced.
        assert_eq!(resize_axis(&s, 0, RESIZE_FAR_SNAP, true, 100.0, 300.0, 3.5, 50.0, inf), (100.0, 300.0));
        assert_eq!(resize_axis(&eff, 0, RESIZE_FAR_SNAP, true, 100.0, 300.0, 3.5, 50.0, inf), (100.0, 303.5));
        assert_eq!(resize_axis(&eff, 0, RESIZE_FAR_SNAP, true, 100.0, 300.0, 500.0, 50.0, 400.0), (100.0, 400.0));

        // RESIZE_GRID (far and near edges) disabled while floor and left >= 0 clamp remain enforced.
        assert_eq!(resize_axis(&s, 0, RESIZE_GRID, true, 100.0, 400.0, 23.5, 300.0, inf), (100.0, 428.0));
        assert_eq!(resize_axis(&eff, 0, RESIZE_GRID, true, 100.0, 400.0, 23.5, 300.0, inf), (100.0, 423.5));
        assert_eq!(resize_axis(&s, 0, RESIZE_GRID, false, 100.0, 400.0, 37.0, 300.0, inf), (144.0, 356.0));
        assert_eq!(resize_axis(&eff, 0, RESIZE_GRID, false, 100.0, 400.0, 37.0, 300.0, inf), (137.0, 363.0));
        assert_eq!(resize_axis(&eff, 0, RESIZE_GRID, false, 100.0, 400.0, -150.0, 300.0, inf), (0.0, 500.0));

        // square_fit skips edge magnet while preserving viewport fit cap.
        let ax = anchor_of(100.0, 200.0, 4.0, 4.0, false);
        assert_eq!(square_fit(&s, 1810.0, ax, 36.0, false, false, 8.0, 8.0, 20.0, 100.0, 2000.0, 2000.0, 2000.0), 1816.0);
        assert_eq!(square_fit(&eff, 1810.0, ax, 36.0, false, false, 8.0, 8.0, 20.0, 100.0, 2000.0, 2000.0, 2000.0), 1810.0);
        assert_eq!(square_fit(&eff, 1950.0, ax, 36.0, false, false, 8.0, 8.0, 20.0, 100.0, 2000.0, 2000.0, 2000.0), 1896.0);
    }
}
