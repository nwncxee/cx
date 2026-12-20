//! Placement of server NUI windows: the snap a dragged or resized window takes (the rules CX's own windows
//! follow: an alignment grid, the screen edges, the windows beside it) and the fit of a window that is larger
//! than the screen, whose title bar the engine's own clamp leaves above the top edge, out of reach.
//!
//! nuklear moves a window by adding the frame's pointer delta to its bounds in `nk_panel_begin` and
//! resizes it by adding the delta to its size in `nk_panel_end`, so a snap written into the bounds would be
//! dragged off again by the next delta. [`PlaceTracker`] lets nuklear begin the drag, then takes it over and
//! answers, each frame, the place or the size the pointer and the snap give the window.

use crate::math::scalar::{abs_f32, max_f32, min_f32, round_ties_even_f32};

/// How near, in pixels, an edge pulls: `WindowSnap.EdgeMagnet`.
pub const EDGE_MAGNET: f32 = 12.0;
/// The most neighbour rectangles one drag snaps against.
pub const MAX_SNAP_RECTS: usize = 64;
/// `NK_WINDOW_MOVABLE` and `NK_WINDOW_SCALABLE`.
pub const NK_WIN_MOVABLE: u32 = 0x2;
pub const NK_WIN_SCALABLE: u32 = 0x4;
/// A side shorter than this, in pixels, is no window a player can find or grab.
pub const DEGENERATE_SIDE: f32 = 8.0;
/// The size a window with no usable size is given, before the screen caps it.
pub const FALLBACK_W: f32 = 320.0;
pub const FALLBACK_H: f32 = 200.0;
/// The narrowest and shortest a resize makes a window: nuklear's own default minimum.
pub const RESIZE_FLOOR: f32 = 64.0;
/// How far from a window's bottom-right corner, in pixels, the pointer can be while it holds nuklear's resize grip.
pub const GRIP_REACH: f32 = 48.0;
/// Times a fit is tried on one window before the engine's own size rules are left to stand.
pub const FIT_TRIES: u8 = 3;


#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Default)]
pub struct PlaceRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// The player's snapping settings and the screen they apply on.
#[derive(Copy, Clone, Debug, PartialEq, Default)]
pub struct SnapRules {
    /// Grid pitch in pixels, 0 for no grid; its lines are counted from the screen's centre.
    pub grid_px: f32,
    /// Screen edges and neighbouring windows pull.
    pub edges: bool,
    pub vp_w: f32,
    pub vp_h: f32,
}

impl SnapRules {
    #[inline]
    pub fn any(&self) -> bool {
        self.vp_w > 0.0 && self.vp_h > 0.0 && (self.edges || self.grid_px > 0.0)
    }

    /// Effective rules for one frame: disables grid, edge, and neighbour snapping while
    /// `suppressed` is true while keeping viewport bounds so the window stays clamped on screen.
    #[inline]
    pub const fn effective(self, suppressed: bool) -> Self {
        if suppressed {
            Self { grid_px: 0.0, edges: false, vp_w: self.vp_w, vp_h: self.vp_h }
        } else {
            self
        }
    }
}

#[inline]
fn near(a: f32, b: f32) -> bool {
    abs_f32(a - b) < 0.01
}

#[inline]
fn grid_line(v: f32, centre: f32, px: f32) -> f32 {
    centre + round_ties_even_f32((v - centre) / px) * px
}

#[inline]
fn consider(p: f32, cand: f32, best: &mut f32, snap: &mut f32) {
    let d = abs_f32(p - cand);
    if d < *best {
        *best = d;
        *snap = cand;
    }
}

/// Where the engine itself holds a window of `size` on a screen of `vp`: the near edge first, as
/// `Nui::Window::RenderWindow` clamps with no edge constraint.
#[inline]
fn on_screen(v: f32, size: f32, vp: f32) -> f32 {
    if v < 0.0 {
        0.0
    } else if v > vp - size {
        vp - size
    } else {
        v
    }
}

/// The top-left a dragged window takes: the grid, then the screen edges, then a neighbour's edge (which wins),
/// kept where the engine would keep it.
pub fn snap_move(r: PlaceRect, rules: &SnapRules, others: &[PlaceRect]) -> (f32, f32) {
    let (mut x, mut y) = (r.x, r.y);
    if rules.grid_px > 0.0 {
        x = grid_line(x, rules.vp_w * 0.5, rules.grid_px);
        y = grid_line(y, rules.vp_h * 0.5, rules.grid_px);
    }
    if rules.edges {
        let m = EDGE_MAGNET;
        if abs_f32(x) < m {
            x = 0.0;
        } else if abs_f32(x + r.w - rules.vp_w) < m {
            x = rules.vp_w - r.w;
        }
        if abs_f32(y) < m {
            y = 0.0;
        } else if abs_f32(y + r.h - rules.vp_h) < m {
            y = rules.vp_h - r.h;
        }
        let (mut best_dx, mut sx) = (m, x);
        let (mut best_dy, mut sy) = (m, y);
        for o in others {
            if y < o.y + o.h + m && o.y < y + r.h + m {
                consider(x, o.x - r.w, &mut best_dx, &mut sx);
                consider(x, o.x + o.w, &mut best_dx, &mut sx);
                consider(x, o.x, &mut best_dx, &mut sx);
                consider(x, o.x + o.w - r.w, &mut best_dx, &mut sx);
            }
            if x < o.x + o.w + m && o.x < x + r.w + m {
                consider(y, o.y - r.h, &mut best_dy, &mut sy);
                consider(y, o.y + o.h, &mut best_dy, &mut sy);
                consider(y, o.y, &mut best_dy, &mut sy);
                consider(y, o.y + o.h - r.h, &mut best_dy, &mut sy);
            }
        }
        x = sx;
        y = sy;
    }
    (on_screen(x, r.w, rules.vp_w), on_screen(y, r.h, rules.vp_h))
}

/// The length one side of a resized window takes: its far edge on the grid, or on the screen's edge when near.
pub fn snap_side(origin: f32, len: f32, vp: f32, rules: &SnapRules) -> f32 {
    let mut out = len;
    if rules.grid_px > 0.0 {
        out = grid_line(origin + len, vp * 0.5, rules.grid_px) - origin;
    }
    if rules.edges && abs_f32(origin + out - vp) < EDGE_MAGNET {
        out = vp - origin;
    }
    max_f32(out, min_f32(len, RESIZE_FLOOR))
}

/// The rectangle a window should have instead, when it has no usable size or is larger than the screen.
/// The place is left alone unless it is no number: the engine brings a window that fits back on screen itself.
///
/// A window of a usable width and no height at all is one the server hid: it keeps the window built, so it can
/// show it again without sending it again, and gives it no height below the screen's edge. It is left hidden.
pub fn fit_to_screen(r: PlaceRect, vp_w: f32, vp_h: f32) -> Option<PlaceRect> {
    if !(vp_w > 0.0 && vp_h > 0.0) || (r.h == 0.0 && r.w >= DEGENERATE_SIDE) {
        return None;
    }
    let mut o = r;
    if !(o.w.is_finite() && o.w >= DEGENERATE_SIDE) {
        o.w = FALLBACK_W;
    }
    if !(o.h.is_finite() && o.h >= DEGENERATE_SIDE) {
        o.h = FALLBACK_H;
    }
    o.w = min_f32(o.w, vp_w);
    o.h = min_f32(o.h, vp_h);
    if !o.x.is_finite() {
        o.x = (vp_w - o.w) * 0.5;
    }
    if !o.y.is_finite() {
        o.y = (vp_h - o.h) * 0.5;
    }
    let same = o.x == r.x && o.y == r.y && o.w == r.w && o.h == r.h;
    if same { None } else { Some(o) }
}

/// One frame of the focused window, read once per frame while the frame's windows are being built.
#[derive(Copy, Clone, Debug, PartialEq, Default)]
pub struct PlaceFrame {
    /// The focused window's identity, 0 when no server window has the focus.
    pub win: usize,
    pub flags: u32,
    pub bounds: PlaceRect,
    pub left_down: bool,
    /// The pointer's motion this frame, and where it is now.
    pub delta: (f32, f32),
    pub pointer: (f32, f32),
    /// Where the held press began, as nuklear has carried it along with the window it drags.
    pub clicked: (f32, f32),
}

/// What to write into the focused window.
#[derive(Copy, Clone, Debug, PartialEq, Default)]
pub struct PlaceStep {
    pub pos: Option<(f32, f32)>,
    pub size: Option<(f32, f32)>,
    /// Park the press position off screen, so nuklear's own move and resize stand down while this one places.
    pub park_click: bool,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
pub enum PlaceKind {
    #[default]
    Idle,
    Move,
    Resize,
}

/// Follows the one window a pointer can drag at a time. It lets nuklear begin a move or a resize, since only
/// nuklear knows the press landed on the title bar or the grip, then takes the drag over and places the window
/// from the pointer itself: nuklear adds each frame's delta to whatever the bounds hold, so a snapped value
/// left in them would be dragged off again.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct PlaceTracker {
    kind: PlaceKind,
    win: usize,
    /// The window's bounds as this tracker left them last frame.
    prev: PlaceRect,
    prev_down: bool,
    prev_delta: (f32, f32),
    /// Moving: the pointer's offset from the window's top-left. Resizing: the bottom-right's from the pointer.
    grab: (f32, f32),
}

impl Default for PlaceTracker {
    fn default() -> Self {
        Self::new()
    }
}

#[inline]
fn near2(a: (f32, f32), b: (f32, f32)) -> bool {
    near(a.0, b.0) && near(a.1, b.1)
}

impl PlaceTracker {
    pub const fn new() -> Self {
        Self {
            kind: PlaceKind::Idle,
            win: 0,
            prev: PlaceRect { x: 0.0, y: 0.0, w: 0.0, h: 0.0 },
            prev_down: false,
            prev_delta: (0.0, 0.0),
            grab: (0.0, 0.0),
        }
    }

    #[inline]
    pub fn kind(&self) -> PlaceKind {
        self.kind
    }

    /// The window being placed, 0 when none is.
    #[inline]
    pub fn placing(&self) -> usize {
        if self.kind == PlaceKind::Idle { 0 } else { self.win }
    }

    pub fn reset(&mut self) {
        *self = Self::new();
    }

    /// Reads what nuklear did to the focused window since the last frame. True when it has just begun to move
    /// or resize it and the drag is taken over: the moment to gather the rectangles it snaps against.
    pub fn observe(&mut self, f: &PlaceFrame) -> bool {
        let same = f.win != 0 && f.win == self.win;
        if self.kind != PlaceKind::Idle {
            if !same || !f.left_down {
                self.kind = PlaceKind::Idle;
            }
            return false;
        }
        if !same || !self.prev_down || !f.left_down {
            return false;
        }
        let (b, p) = (f.bounds, self.prev);
        let step = (b.x - p.x, b.y - p.y);
        let grew = (b.w - p.w, b.h - p.h);
        let moved = step != (0.0, 0.0);
        let sized = grew != (0.0, 0.0);
        if moved && !sized && (f.flags & NK_WIN_MOVABLE) != 0 {
            // The window's builder runs inside its own begin, so the step seen is this frame's delta when the
            // focused window is the frame's first, and last frame's when it is not.
            let by_pointer = near2(step, f.delta) || near2(step, self.prev_delta);
            let grab = (f.clicked.0 - b.x, f.clicked.1 - b.y);
            let on_window = grab.0 >= 0.0 && grab.0 <= b.w && grab.1 >= 0.0 && grab.1 <= b.h;
            if by_pointer && on_window {
                self.kind = PlaceKind::Move;
                self.grab = grab;
                return true;
            }
        } else if sized && !moved && (f.flags & NK_WIN_SCALABLE) != 0 {
            // A resize is applied in the window's end, after its builder: always last frame's delta.
            let by_pointer = (grew.0 == 0.0 || near(grew.0, self.prev_delta.0))
                && (grew.1 == 0.0 || near(grew.1, self.prev_delta.1));
            let was = (f.pointer.0 - f.delta.0, f.pointer.1 - f.delta.1);
            let grab = (b.x + b.w - was.0, b.y + b.h - was.1);
            let on_grip = abs_f32(grab.0) <= GRIP_REACH && abs_f32(grab.1) <= GRIP_REACH;
            if by_pointer && on_grip {
                self.kind = PlaceKind::Resize;
                self.grab = grab;
                return true;
            }
        }
        false
    }

    /// What to write this frame, and the state the next frame's `observe` reads.
    pub fn plan(&mut self, f: &PlaceFrame, rules: &SnapRules, others: &[PlaceRect]) -> PlaceStep {
        let mut out = PlaceStep::default();
        let mut left = f.bounds;
        match self.kind {
            PlaceKind::Idle => {}
            PlaceKind::Move => {
                let at = PlaceRect {
                    x: f.pointer.0 - self.grab.0,
                    y: f.pointer.1 - self.grab.1,
                    w: left.w,
                    h: left.h,
                };
                let (x, y) = snap_move(at, rules, others);
                out.pos = Some((x, y));
                out.park_click = true;
                left.x = x;
                left.y = y;
            }
            PlaceKind::Resize => {
                let w = max_f32(f.pointer.0 + self.grab.0 - left.x, RESIZE_FLOOR);
                let h = max_f32(f.pointer.1 + self.grab.1 - left.y, RESIZE_FLOOR);
                let w = snap_side(left.x, w, rules.vp_w, rules);
                let h = snap_side(left.y, h, rules.vp_h, rules);
                out.size = Some((w, h));
                out.park_click = true;
                left.w = w;
                left.h = h;
            }
        }
        self.win = f.win;
        self.prev = left;
        self.prev_down = f.left_down;
        self.prev_delta = f.delta;
        out
    }
}

/// Remembers the windows a fit did not hold on, so a size the server pins is not fought every frame.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct FitLedger {
    wins: [usize; Self::SLOTS],
    tries: [u8; Self::SLOTS],
    next: usize,
}

impl Default for FitLedger {
    fn default() -> Self {
        Self::new()
    }
}

impl FitLedger {
    pub const SLOTS: usize = 16;

    pub const fn new() -> Self {
        Self { wins: [0; Self::SLOTS], tries: [0; Self::SLOTS], next: 0 }
    }

    /// Counts one fit of `win`; false once it has been tried `FIT_TRIES` times running.
    pub fn allow(&mut self, win: usize) -> bool {
        for i in 0..Self::SLOTS {
            if self.wins[i] == win {
                if self.tries[i] >= FIT_TRIES {
                    return false;
                }
                self.tries[i] += 1;
                return true;
            }
        }
        let i = self.next;
        self.next = (self.next + 1) % Self::SLOTS;
        self.wins[i] = win;
        self.tries[i] = 1;
        true
    }

    /// `win` needed no fit this frame: what was tried on it held, or the address now names another window.
    pub fn settled(&mut self, win: usize) {
        for i in 0..Self::SLOTS {
            if self.wins[i] == win {
                self.wins[i] = 0;
                self.tries[i] = 0;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const VP: SnapRules = SnapRules { grid_px: 0.0, edges: true, vp_w: 1920.0, vp_h: 1080.0 };
    const GRID: SnapRules = SnapRules { grid_px: 50.0, edges: false, vp_w: 1920.0, vp_h: 1080.0 };
    const WIN: usize = 0x1000;

    fn rect(x: f32, y: f32, w: f32, h: f32) -> PlaceRect {
        PlaceRect { x, y, w, h }
    }

    #[test]
    fn move_snaps_to_screen_edges_and_neighbours() {
        assert_eq!(snap_move(rect(7.0, 500.0, 300.0, 200.0), &VP, &[]), (0.0, 500.0));
        assert_eq!(snap_move(rect(1625.0, 885.0, 300.0, 200.0), &VP, &[]), (1620.0, 880.0));
        assert_eq!(snap_move(rect(40.0, 500.0, 300.0, 200.0), &VP, &[]), (40.0, 500.0));
        let other = [rect(600.0, 300.0, 400.0, 300.0)];
        // Right edge to the neighbour's left, and tops aligned.
        assert_eq!(snap_move(rect(295.0, 306.0, 300.0, 200.0), &VP, &other), (300.0, 300.0));
        // Diagonally away from it: no pull.
        assert_eq!(snap_move(rect(295.0, 700.0, 300.0, 200.0), &VP, &other), (295.0, 700.0));
    }

    #[test]
    fn move_snaps_to_the_grid_from_the_screen_centre() {
        // Lines sit at 960 + 50k and 540 + 50k.
        assert_eq!(snap_move(rect(118.0, 262.0, 300.0, 200.0), &GRID, &[]), (110.0, 240.0));
    }

    #[test]
    fn move_stays_where_the_engine_would_hold_it() {
        assert_eq!(snap_move(rect(-80.0, 1000.0, 300.0, 200.0), &VP, &[]), (0.0, 880.0));
        let off = SnapRules { edges: false, ..VP };
        assert_eq!(snap_move(rect(-80.0, 1000.0, 300.0, 200.0), &off, &[]), (0.0, 880.0));
    }

    #[test]
    fn resize_side_snaps_far_edge() {
        assert_eq!(snap_side(100.0, 317.0, 1920.0, &GRID), 310.0);
        assert_eq!(snap_side(1500.0, 412.0, 1920.0, &VP), 420.0);
        assert_eq!(snap_side(1500.0, 300.0, 1920.0, &VP), 300.0);
        // A grid line behind the window's own origin never collapses it.
        assert_eq!(snap_side(100.0, 70.0, 1920.0, &SnapRules { grid_px: 200.0, ..GRID }), 64.0);
        assert_eq!(snap_side(100.0, 20.0, 1920.0, &SnapRules { grid_px: 200.0, ..GRID }), 60.0);
    }

    #[test]
    fn fit_shrinks_what_is_larger_than_the_screen() {
        assert_eq!(fit_to_screen(rect(10.0, 10.0, 800.0, 600.0), 1920.0, 1080.0), None);
        assert_eq!(
            fit_to_screen(rect(10.0, -420.0, 800.0, 1500.0), 1920.0, 1080.0),
            Some(rect(10.0, -420.0, 800.0, 1080.0))
        );
        assert_eq!(
            fit_to_screen(rect(0.0, 0.0, 2500.0, 600.0), 1920.0, 1080.0),
            Some(rect(0.0, 0.0, 1920.0, 600.0))
        );
    }

    #[test]
    fn fit_leaves_a_window_the_server_hid() {
        assert_eq!(fit_to_screen(rect(300.0, 1080.0, 660.0, 0.0), 1920.0, 1080.0), None);
        assert_eq!(fit_to_screen(rect(300.0, 100_056.0, 660.0, 0.0), 1920.0, 1080.0), None);
        // Shown again taller than the screen, it is fitted like any other.
        assert_eq!(
            fit_to_screen(rect(300.0, 56.0, 660.0, 1200.0), 1920.0, 1080.0),
            Some(rect(300.0, 56.0, 660.0, 1080.0))
        );
    }

    #[test]
    fn fit_repairs_sizes_and_places_that_are_no_window() {
        assert_eq!(
            fit_to_screen(rect(50.0, 60.0, 0.0, -3.0), 1920.0, 1080.0),
            Some(rect(50.0, 60.0, FALLBACK_W, FALLBACK_H))
        );
        assert_eq!(
            fit_to_screen(rect(f32::NAN, f32::INFINITY, f32::NAN, 400.0), 1920.0, 1080.0),
            Some(rect(800.0, 340.0, FALLBACK_W, 400.0))
        );
        assert_eq!(fit_to_screen(rect(0.0, 0.0, 0.0, 0.0), 0.0, 0.0), None);
    }

    /// A window as nuklear drags it by its title bar: the bounds and the press position take each delta.
    struct Sim {
        b: PlaceRect,
        pointer: (f32, f32),
        clicked: (f32, f32),
        down: bool,
        t: PlaceTracker,
    }

    impl Sim {
        fn press(b: PlaceRect, at: (f32, f32)) -> Self {
            let mut s = Self { b, pointer: at, clicked: at, down: true, t: PlaceTracker::new() };
            s.pass((0.0, 0.0), &VP, &[]);
            s
        }

        fn frame(&self, delta: (f32, f32)) -> PlaceFrame {
            PlaceFrame {
                win: WIN,
                flags: NK_WIN_MOVABLE | NK_WIN_SCALABLE,
                bounds: self.b,
                left_down: self.down,
                delta,
                pointer: self.pointer,
                clicked: self.clicked,
            }
        }

        /// The tracker's pass for a frame whose pointer already moved by `delta`; applies what it answers.
        fn pass(&mut self, delta: (f32, f32), rules: &SnapRules, others: &[PlaceRect]) -> (bool, PlaceStep) {
            let f = self.frame(delta);
            let began = self.t.observe(&f);
            let s = self.t.plan(&f, rules, others);
            if let Some((x, y)) = s.pos {
                self.b.x = x;
                self.b.y = y;
            }
            if let Some((w, h)) = s.size {
                self.b.w = w;
                self.b.h = h;
            }
            if s.park_click {
                self.clicked = (-32768.0, -32768.0);
            }
            (began, s)
        }

        fn in_title(&self) -> bool {
            self.down
                && self.clicked.0 >= self.b.x
                && self.clicked.0 <= self.b.x + self.b.w
                && self.clicked.1 >= self.b.y
                && self.clicked.1 <= self.b.y + 30.0
        }

        /// The pointer moves, then the focused window is built first in the frame: nuklear drags it in its
        /// begin, and the pass runs after.
        fn drag_first(&mut self, d: (f32, f32), rules: &SnapRules, others: &[PlaceRect]) -> (bool, PlaceStep) {
            self.pointer = (self.pointer.0 + d.0, self.pointer.1 + d.1);
            if self.in_title() {
                self.b.x += d.0;
                self.b.y += d.1;
                self.clicked = (self.clicked.0 + d.0, self.clicked.1 + d.1);
            }
            self.pass(d, rules, others)
        }

        /// The same frame when another server window is built first: the pass runs before nuklear's drag.
        fn drag_later(&mut self, d: (f32, f32), rules: &SnapRules, others: &[PlaceRect]) -> (bool, PlaceStep) {
            self.pointer = (self.pointer.0 + d.0, self.pointer.1 + d.1);
            let r = self.pass(d, rules, others);
            if self.in_title() {
                self.b.x += d.0;
                self.b.y += d.1;
                self.clicked = (self.clicked.0 + d.0, self.clicked.1 + d.1);
            }
            r
        }
    }

    #[test]
    fn a_drag_is_taken_over_and_lands_on_the_edge() {
        let mut s = Sim::press(rect(40.0, 300.0, 300.0, 200.0), (150.0, 310.0));
        // nuklear's first dragged frame is seen and taken over; the window is where the pointer put it.
        let (began, step) = s.drag_first((-10.0, 0.0), &VP, &[]);
        assert!(began && step.park_click);
        assert_eq!((s.t.kind(), s.b.x), (PlaceKind::Move, 30.0));
        // 20 px more would be x = 10: inside the magnet, so the edge.
        s.drag_first((-20.0, 0.0), &VP, &[]);
        assert_eq!(s.b.x, 0.0);
        // Back 1 px (unsnapped 11): held. Back 10 more (21): free, exactly under the pointer again.
        s.drag_first((1.0, 0.0), &VP, &[]);
        assert_eq!(s.b.x, 0.0);
        s.drag_first((10.0, 0.0), &VP, &[]);
        assert_eq!((s.b.x, s.b.y), (21.0, 300.0));
        // Released: nothing more is written.
        s.down = false;
        let (_, step) = s.drag_first((5.0, 0.0), &VP, &[]);
        assert_eq!((step, s.t.kind(), s.t.placing()), (PlaceStep::default(), PlaceKind::Idle, 0));
    }

    #[test]
    fn a_drag_snaps_whichever_window_the_frame_builds_first() {
        let other = [rect(20.0, 20.0, 340.0, 600.0)];
        let mut s = Sim::press(rect(400.0, 20.0, 220.0, 240.0), (510.0, 32.0));
        assert!(!s.drag_later((-10.0, 0.0), &VP, &other).0);
        // Seen one frame late, taken over with this frame's motion already counted.
        assert!(s.drag_later((-10.0, 0.0), &VP, &other).0);
        assert_eq!(s.b.x, 380.0);
        s.drag_later((-13.0, 2.0), &VP, &other);
        // 367 is 7 px off the neighbour's right edge, and 22 is 2 px off its top.
        assert_eq!((s.b.x, s.b.y), (360.0, 20.0));
    }

    #[test]
    fn a_window_the_server_moves_is_not_a_drag() {
        let mut s = Sim::press(rect(400.0, 300.0, 300.0, 200.0), (450.0, 400.0));
        // The press is held on the window's body while a geometry bind moves it 200 px.
        s.b.x = 600.0;
        s.pointer.0 += 2.0;
        let (began, step) = s.pass((2.0, 0.0), &VP, &[]);
        assert!(!began);
        assert_eq!(step, PlaceStep::default());
        // Nor is one that moved by the pointer's step while the press sits outside it.
        let mut s = Sim::press(rect(400.0, 300.0, 300.0, 200.0), (100.0, 100.0));
        s.b.x += 5.0;
        s.pointer.0 += 5.0;
        assert!(!s.pass((5.0, 0.0), &VP, &[]).0);
    }

    #[test]
    fn a_resize_is_taken_over_and_snaps_its_far_edges() {
        // The grip is pressed 6 px inside the corner at (400, 317).
        let mut s = Sim::press(rect(100.0, 100.0, 300.0, 217.0), (394.0, 311.0));
        // nuklear's end grows the window by the frame's delta; the next frame's pass sees it.
        s.pointer.0 += 6.0;
        s.pass((6.0, 0.0), &GRID, &[]);
        s.b.w += 6.0;
        s.pointer.0 += 2.0;
        let (began, step) = s.pass((2.0, 0.0), &GRID, &[]);
        assert!(began && step.park_click);
        assert_eq!(s.t.kind(), PlaceKind::Resize);
        // The corner follows the pointer to (408, 317): the lines at 410 and 340 are nearest.
        assert_eq!((s.b.w, s.b.h), (310.0, 240.0));
        s.pointer = (s.pointer.0 + 30.0, s.pointer.1 + 40.0);
        s.pass((30.0, 40.0), &GRID, &[]);
        assert_eq!((s.b.w, s.b.h), (360.0, 240.0));
        // Dragged past its own origin, it stops at the floor.
        s.pointer = (0.0, 0.0);
        s.pass((-438.0, -357.0), &VP, &[]);
        assert_eq!((s.b.w, s.b.h), (RESIZE_FLOOR, RESIZE_FLOOR));
    }

    #[test]
    fn a_window_resized_away_from_its_grip_is_left_alone() {
        let mut s = Sim::press(rect(100.0, 100.0, 300.0, 200.0), (150.0, 150.0));
        s.pointer.0 += 6.0;
        s.pass((6.0, 0.0), &VP, &[]);
        s.b.w += 6.0;
        assert!(!s.pass((0.0, 0.0), &VP, &[]).0);
    }

    #[test]
    fn a_fit_the_engine_undoes_is_given_up() {
        let mut l = FitLedger::new();
        for _ in 0..FIT_TRIES {
            assert!(l.allow(WIN));
        }
        assert!(!l.allow(WIN));
        assert!(!l.allow(WIN));
        // Seen fitting the screen again, it is forgotten and may be fitted afresh.
        l.settled(WIN);
        for _ in 0..FIT_TRIES {
            assert!(l.allow(WIN));
        }
        assert!(!l.allow(WIN));
    }

    #[test]
    fn suppressed_drag_and_resize_skip_snapping_and_toggle_mid_drag() {
        let rules = SnapRules { grid_px: 50.0, edges: true, vp_w: 1920.0, vp_h: 1080.0 };
        let other = [rect(600.0, 300.0, 400.0, 300.0)];

        // Suppressed drag skips edge, grid, and neighbour snapping while keeping screen clamp.
        let mut s = Sim::press(rect(40.0, 300.0, 300.0, 200.0), (150.0, 310.0));
        let (began, step) = s.drag_first((-33.0, 6.0), &rules.effective(true), &other);
        assert!(began && step.park_click);
        assert_eq!((s.b.x, s.b.y), (7.0, 306.0));
        // Drag past left edge still clamps to 0.
        s.drag_first((-50.0, 0.0), &rules.effective(true), &other);
        assert_eq!((s.b.x, s.b.y), (0.0, 306.0));

        // Toggle mid-drag at stationary pointer position near neighbour/edge.
        let mut t = Sim::press(rect(330.0, 300.0, 300.0, 200.0), (400.0, 310.0));
        t.drag_first((-35.0, 6.0), &rules.effective(false), &other);
        assert_eq!((t.b.x, t.b.y), (300.0, 300.0)); // snapped to neighbour
        t.drag_first((0.0, 0.0), &rules.effective(true), &other);
        assert_eq!((t.b.x, t.b.y), (295.0, 306.0)); // suppressed: exact pointer position
        assert_eq!(t.t.kind(), PlaceKind::Move);
        t.drag_first((0.0, 0.0), &rules.effective(false), &other);
        assert_eq!((t.b.x, t.b.y), (300.0, 300.0)); // released Shift: snapped again

        // Suppressed resize skips grid and screen-edge snapping while respecting RESIZE_FLOOR.
        let mut r = Sim::press(rect(100.0, 100.0, 300.0, 217.0), (394.0, 311.0));
        r.pointer.0 += 6.0;
        r.pass((6.0, 0.0), &rules.effective(true), &[]);
        r.b.w += 6.0;
        r.pointer.0 += 2.0;
        let (began, step) = r.pass((2.0, 0.0), &rules.effective(true), &[]);
        assert!(began && step.park_click);
        assert_eq!(r.t.kind(), PlaceKind::Resize);
        assert_eq!((r.b.w, r.b.h), (308.0, 217.0));
        // Near right edge (1920): raw width = 1814 -> stays 1814 instead of snapping to 1820.
        r.pointer.0 = 1908.0;
        r.pass((1506.0, 0.0), &rules.effective(true), &[]);
        assert_eq!(r.b.w, 1814.0);
        // Past origin: clamped to RESIZE_FLOOR.
        r.pointer = (0.0, 0.0);
        r.pass((-1908.0, -311.0), &rules.effective(true), &[]);
        assert_eq!((r.b.w, r.b.h), (RESIZE_FLOOR, RESIZE_FLOOR));
    }
}
