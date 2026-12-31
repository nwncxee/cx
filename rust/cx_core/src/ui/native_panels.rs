//! Movable native engine panels (`CGuiPanel`), viewport-clipped bounds projection,
//! `Camera::UpscaleViewport` screen-offset math, snapping (both directions with CX and
//! server NUI windows), height-handle snapping (`CGuiDragBar`), and placement persistence.
//!
//! Pure `#![no_std]` + `alloc` domain logic; engine pointers and hooks live in
//! `cx_host::services::ui::native_panels`.

use alloc::string::String;
use alloc::vec::Vec;

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

use crate::math::scalar::{abs_f32, clamp_f32, max_f32, min_f32, round_ties_even_f32};
use crate::nui::window_place::PlaceRect;
use crate::ui::anchor::{
    ANCHOR_BOTTOM_RIGHT, ANCHOR_MODE_AUTO, ANCHOR_NONE, anchor_capture_f32, anchor_code,
    anchor_resolve_f32, parse_anchor_code,
};
use crate::ui::window_frame::{EDGE_MAGNET, SnapSettings, drag_passed, grid_line, snap_move};

/// Maximum open native panels tracked in one frame.
pub const MAX_PANELS: usize = 64;
/// Maximum GUI scenes accumulated in one frame.
pub const MAX_SCENES: usize = 128;
/// Maximum saved panel placements kept in memory and persisted to `ui.nativepos`.
pub const MAX_SAVED: usize = 64;
/// Maximum snap neighbour rectangles gathered for a native drag or height-handle drag.
pub const MAX_NEIGHBOURS: usize = 160;
/// Maximum ASCII byte length of a normalized panel key.
pub const KEY_MAX: usize = 48;
/// Pointer travel (px) before a plain left-drag on a panel frame engages movement.
pub const DRAG_DEADZONE: f32 = 4.0;
/// Minimum panel width/height (px) to be treated as a real visible panel.
pub const MIN_PANEL_SIDE: f32 = 8.0;
/// Panels covering at least this fraction of both screen axes are treated as fullscreen backdrops.
pub const FULLSCREEN_RATIO: f32 = 0.90;

/// Minimum panel height (at 1.0x GUI scale) enforced when dragging a bottom-edge `CGuiResizeBar`
/// (Character Sheet, DM Chooser, DM Creator) upward so the handle can never pass into the header
/// or above the top of the window.
pub const MIN_RESIZE_BAR_HEIGHT: f32 = 200.0;
/// Minimum chat window height (at 1.0x GUI scale) enforced when dragging a top-edge chat drag bar.
pub const MIN_CHAT_DRAG_HEIGHT: f32 = 60.0;

/// Compact stack-allocated key identifying a native panel across close/reopen (its primary
/// `CSceneView` name with any leading `sceneGUI_` stripped).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct PanelKey {
    pub bytes: [u8; KEY_MAX],
    pub len: u8,
}

impl Default for PanelKey {
    fn default() -> Self {
        Self::empty()
    }
}

impl PanelKey {
    #[inline]
    pub const fn empty() -> Self {
        Self { bytes: [0; KEY_MAX], len: 0 }
    }

    #[inline]
    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }

    #[inline]
    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes[..self.len as usize]
    }

    /// Normalizes a `sceneGUI_*` or `CSceneView` name into a stable persistence key.
    pub fn from_scene_name(raw: &[u8]) -> Self {
        let trimmed = strip_scene_gui_prefix(trim_nul(raw));
        let mut out = Self::empty();
        let mut n = 0usize;
        for &b in trimmed {
            if n >= KEY_MAX {
                break;
            }
            if b < 0x20 || b > 0x7e {
                continue;
            }
            // Keep persistence delimiters unambiguous.
            let c = if b == b',' || b == b';' || b == b'=' || b == b' ' { b'_' } else { b };
            out.bytes[n] = c;
            n += 1;
        }
        out.len = n as u8;
        out
    }
}

#[inline]
pub fn trim_nul(raw: &[u8]) -> &[u8] {
    let mut end = 0;
    while end < raw.len() && raw[end] != 0 {
        end += 1;
    }
    &raw[..end]
}

#[inline]
pub fn strip_scene_gui_prefix(name: &[u8]) -> &[u8] {
    const PFX: &[u8] = b"sceneGUI_";
    if name.len() >= PFX.len() && &name[..PFX.len()] == PFX {
        &name[PFX.len()..]
    } else {
        name
    }
}

#[inline]
fn starts_with_ignore_ascii(hay: &[u8], pfx: &[u8]) -> bool {
    if hay.len() < pfx.len() {
        return false;
    }
    let mut i = 0;
    while i < pfx.len() {
        if !hay[i].eq_ignore_ascii_case(&pfx[i]) {
            return false;
        }
        i += 1;
    }
    true
}

#[inline]
fn eq_ignore_ascii(a: &[u8], b: &[u8]) -> bool {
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

/// True for overlay, transient, world-projected, menu, or preview GUI scenes that must
/// neither be dragged nor exported as snap neighbours.
pub fn is_excluded_scene_name(raw: &[u8]) -> bool {
    let s = strip_scene_gui_prefix(trim_nul(raw));
    if s.is_empty() {
        return true;
    }
    eq_ignore_ascii(s, b"Overlay")
        || eq_ignore_ascii(s, b"MouseOverlay")
        || eq_ignore_ascii(s, b"InGame")
        || eq_ignore_ascii(s, b"GUI_EMPTY")
        || eq_ignore_ascii(s, b"PNL_MAINMENU")
        || eq_ignore_ascii(s, b"PNL_PRE_BLACK")
        || eq_ignore_ascii(s, b"PNL_PRE_PLAYMOD")
        || eq_ignore_ascii(s, b"PNL_FOG")
        || eq_ignore_ascii(s, b"PNL_CON_PRTL_INF")
        || starts_with_ignore_ascii(s, b"PNL_BUBBLE")
        || starts_with_ignore_ascii(s, b"PNL_QUICKCHAT")
        || starts_with_ignore_ascii(s, b"PNL_CONNECTSTAT")
        || starts_with_ignore_ascii(s, b"PNL_SCREENFADE")
        || starts_with_ignore_ascii(s, b"PNL_SRV_LST")
        || starts_with_ignore_ascii(s, b"pnl_chr_genm")
        || starts_with_ignore_ascii(s, b"guiModelView")
}

/// True for the scene of a stock window the player opens to work in: conversation, inventory, shop, character sheet,
/// journal, spellbook, examine, barter, area map, level up. A list of what counts, so a HUD panel it does not know
/// (chat, quickbar, compass, party bar) is never taken for one.
pub fn is_window_scene_name(raw: &[u8]) -> bool {
    let s = strip_scene_gui_prefix(trim_nul(raw));
    eq_ignore_ascii(s, b"PNL_DIALOG")
        || eq_ignore_ascii(s, b"PNL_STORE")
        || eq_ignore_ascii(s, b"PNL_BARTER")
        || starts_with_ignore_ascii(s, b"PNL_INV")
        || starts_with_ignore_ascii(s, b"PNL_CHRSHT")
        || starts_with_ignore_ascii(s, b"PNL_SPELLBOOK")
        || starts_with_ignore_ascii(s, b"PNL_SPELLMEMORIZ")
        || starts_with_ignore_ascii(s, b"PNL_JNL")
        || starts_with_ignore_ascii(s, b"PNL_EXAM")
        || starts_with_ignore_ascii(s, b"PNL_MAPGEN")
        || starts_with_ignore_ascii(s, b"PNL_LVLUP")
}

/// True when `r` covers virtually the whole screen (fade panels, modal dimmers).
#[inline]
pub fn is_fullscreen_rect(r: PlaceRect, vp_w: f32, vp_h: f32) -> bool {
    vp_w > 0.0 && vp_h > 0.0 && r.w >= vp_w * FULLSCREEN_RATIO && r.h >= vp_h * FULLSCREEN_RATIO
}

/// True when `r` is finite and large enough to represent a real drawn panel.
#[inline]
pub fn is_valid_panel_rect(r: PlaceRect) -> bool {
    r.x.is_finite()
        && r.y.is_finite()
        && r.w.is_finite()
        && r.h.is_finite()
        && r.w >= MIN_PANEL_SIDE
        && r.h >= MIN_PANEL_SIDE
}

/// Union of two top-down screen rectangles (ignores empty/non-finite inputs).
#[inline]
pub fn union_rect(a: Option<PlaceRect>, b: PlaceRect) -> Option<PlaceRect> {
    if !b.x.is_finite() || !b.y.is_finite() || !b.w.is_finite() || !b.h.is_finite() || b.w <= 0.0 || b.h <= 0.0 {
        return a;
    }
    match a {
        None => Some(b),
        Some(cur) => {
            let x0 = min_f32(cur.x, b.x);
            let y0 = min_f32(cur.y, b.y);
            let x1 = max_f32(cur.x + cur.w, b.x + b.w);
            let y1 = max_f32(cur.y + cur.h, b.y + b.h);
            Some(PlaceRect { x: x0, y: y0, w: x1 - x0, h: y1 - y0 })
        }
    }
}

/// Projects a local-space AABB `[min, max]` through a row-major `mvp` matrix (`Matrix4x4`
/// layout: `[m11,m12,m13,m14, m21,..., m41,m42,m43,m44]`) into **unshifted** top-down screen
/// pixels by subtracting the exact `(applied_dx, applied_dy_gl)` that produced `mvp`, then
/// clipping against the unshifted camera viewport `base_vp` and the screen `[0..screen_w, 0..screen_h]`.
///
/// Measuring unshifted `base_rect` directly eliminates any 1-frame feedback loop, edge-clipping
/// drift, stationary jitter, or double-subtraction across pause/ESC transitions.
#[allow(clippy::too_many_arguments)]
pub fn project_box_to_base_screen(
    mvp: &[f32; 16],
    lo: [f32; 3],
    hi: [f32; 3],
    vx: f32,
    vy: f32,
    vw: f32,
    vh: f32,
    applied_dx: f32,
    applied_dy_gl: f32,
    base_vp: [f32; 4],
    screen_w: f32,
    screen_h: f32,
) -> Option<PlaceRect> {
    if vw <= 0.0 || vh <= 0.0 || screen_w <= 0.0 || screen_h <= 0.0 {
        return None;
    }
    let xs = [lo[0], hi[0]];
    let ys = [lo[1], hi[1]];
    let zs = [lo[2], hi[2]];
    let (mut min_px, mut max_px) = (f32::INFINITY, f32::NEG_INFINITY);
    let (mut min_py, mut max_py) = (f32::INFINITY, f32::NEG_INFINITY);
    let mut any = false;
    for &x in &xs {
        for &y in &ys {
            for &z in &zs {
                let cx = x * mvp[0] + y * mvp[4] + z * mvp[8] + mvp[12];
                let cy = x * mvp[1] + y * mvp[5] + z * mvp[9] + mvp[13];
                let cw = x * mvp[3] + y * mvp[7] + z * mvp[11] + mvp[15];
                if !cw.is_finite() || abs_f32(cw) < 1e-6 {
                    continue;
                }
                let nx = cx / cw;
                let ny = cy / cw;
                if !nx.is_finite() || !ny.is_finite() {
                    continue;
                }
                let px = vx + (nx * 0.5 + 0.5) * vw - applied_dx;
                let py_gl = vy + (ny * 0.5 + 0.5) * vh - applied_dy_gl;
                min_px = min_f32(min_px, px);
                max_px = max_f32(max_px, px);
                min_py = min_f32(min_py, py_gl);
                max_py = max_f32(max_py, py_gl);
                any = true;
            }
        }
    }
    if !any {
        return None;
    }
    let (bvx, bvy, bvw, bvh) = if base_vp[2] > 0.0 && base_vp[3] > 0.0 {
        (base_vp[0], base_vp[1], base_vp[2], base_vp[3])
    } else {
        (0.0, 0.0, screen_w, screen_h)
    };
    let clip_x0 = max_f32(bvx, 0.0);
    let clip_x1 = min_f32(bvx + bvw, screen_w);
    let clip_y0 = max_f32(bvy, 0.0);
    let clip_y1 = min_f32(bvy + bvh, screen_h);
    let x0 = max_f32(min_px, clip_x0);
    let x1 = min_f32(max_px, clip_x1);
    let y0_gl = max_f32(min_py, clip_y0);
    let y1_gl = min_f32(max_py, clip_y1);
    if x1 <= x0 || y1_gl <= y0_gl {
        return None;
    }
    Some(PlaceRect { x: x0, y: screen_h - y1_gl, w: x1 - x0, h: y1_gl - y0_gl })
}

/// Projects a local-space AABB `[min, max]` through an unshifted `mvp` matrix into top-down
/// screen pixels, clipped against `(vx, vy, vw, vh)` and the screen `[0..screen_w, 0..screen_h]`.
#[allow(clippy::too_many_arguments)]
pub fn project_box_to_screen(
    mvp: &[f32; 16],
    lo: [f32; 3],
    hi: [f32; 3],
    vx: f32,
    vy: f32,
    vw: f32,
    vh: f32,
    screen_w: f32,
    screen_h: f32,
) -> Option<PlaceRect> {
    project_box_to_base_screen(mvp, lo, hi, vx, vy, vw, vh, 0.0, 0.0, [vx, vy, vw, vh], screen_w, screen_h)
}

/// Applies a panel's screen-space shift `(dx_px, dy_gl_px)` (final screen pixels, +X right,
/// +Y up in GL coords) to `Camera::UpscaleViewport`'s 10-float output `out`, initializing
/// identity from `vp`/`cam_vp` when `orig_valid` is false.
///
/// Works identically for full-screen GUI cameras (`cam_vp.w == 0 && cam_vp.h == 0`) and
/// sub-viewport GUI cameras (`Viewport_Compass`, `Viewport_Partybar`, `*_ResizebarViewport`,
/// `PNL_CHRSHT`, `ViewPort_ChatWindow`, `guiViewport`, etc.) at any UI scale, keeping draw
/// (`out[0..4]`, `out[5..7]`) and hit-testing (`out[7..9]`) in exact 1:1 lockstep while
/// keeping `out[0] >= 0` and `out[1] >= 0` for Vulkan scissor validity.
pub fn apply_upscale_offset(
    vp: [f32; 4],
    cam_vp: [f32; 4],
    orig_valid: bool,
    out: &mut [f32; 10],
    dx_px: f32,
    dy_gl_px: f32,
) -> bool {
    if !dx_px.is_finite() || !dy_gl_px.is_finite() || (abs_f32(dx_px) < 0.01 && abs_f32(dy_gl_px) < 0.01) {
        return orig_valid;
    }
    let has_sub_vp = cam_vp[2] != 0.0 || cam_vp[3] != 0.0;
    if !orig_valid {
        if has_sub_vp {
            out[0] = cam_vp[0];
            out[1] = cam_vp[1];
            out[2] = cam_vp[2];
            out[3] = cam_vp[3];
        } else {
            out[0] = vp[0];
            out[1] = vp[1];
            out[2] = vp[2];
            out[3] = vp[3];
        }
        out[4] = 1.0;
        out[5] = 0.0;
        out[6] = 0.0;
        out[7] = 0.0;
        out[8] = 0.0;
        out[9] = 1.0;
    }
    let s = if out[9].is_finite() && out[9] > 0.0 { out[9] } else { 1.0 };
    if out[4] < 1.0 || out[4] > 7.0 {
        out[4] = 1.0;
    }
    if has_sub_vp {
        let new_x = out[0] + dx_px;
        let new_y = out[1] + dy_gl_px;
        if new_x < 0.0 {
            out[5] -= new_x / s;
            out[2] = max_f32(0.0, out[2] + new_x);
            out[0] = 0.0;
        } else {
            out[0] = new_x;
        }
        if new_y < 0.0 {
            out[6] -= new_y / s;
            out[3] = max_f32(0.0, out[3] + new_y);
            out[1] = 0.0;
        } else {
            out[1] = new_y;
        }
        out[7] -= dx_px / s;
        out[8] -= dy_gl_px / s;
    } else {
        out[5] -= dx_px / s;
        out[6] -= dy_gl_px / s;
        out[7] -= dx_px / s;
        out[8] -= dy_gl_px / s;
    }
    true
}

/// Snaps a single horizontal edge `raw_y` (top-down screen px) of a panel spanning `[x, x + w]`
/// against the alignment grid, screen top/bottom edges, and neighbour rects' top and bottom edges.
pub fn snap_edge_y(s: &SnapSettings, x: f32, w: f32, raw_y: f32, others: &[PlaceRect]) -> f32 {
    let mut y = raw_y;
    if s.grid_px > 0.0 {
        y = grid_line(y, s.centre_y, s.grid_px);
    }
    if s.edge_thresh > 0.0 {
        if abs_f32(y) < s.edge_thresh {
            y = 0.0;
        } else if abs_f32(y - s.vp_h) < s.edge_thresh {
            y = s.vp_h;
        }
        let m = EDGE_MAGNET;
        let (mut best_dy, mut sy) = (m, y);
        for o in others {
            if x < o.x + o.w + m && o.x < x + w + m {
                let d_top = abs_f32(y - o.y);
                if d_top < best_dy {
                    best_dy = d_top;
                    sy = o.y;
                }
                let bot = o.y + o.h;
                let d_bot = abs_f32(y - bot);
                if d_bot < best_dy {
                    best_dy = d_bot;
                    sy = bot;
                }
            }
        }
        y = sy;
    }
    y
}

/// Keeps a panel of `(w, h)` on screen `(vp_w, vp_h)`.
#[inline]
pub fn clamp_panel_pos(x: f32, y: f32, w: f32, h: f32, vp_w: f32, vp_h: f32) -> (f32, f32) {
    let max_x = max_f32(0.0, vp_w - w);
    let max_y = max_f32(0.0, vp_h - h);
    (clamp_f32(x, 0.0, max_x), clamp_f32(y, 0.0, max_y))
}

/// Saved user placement for one native panel key.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct SavedPlacement {
    pub key: PanelKey,
    /// Desired top-left in top-down screen pixels.
    pub want_x: f32,
    pub want_y: f32,
    /// Last applied screen offset `(dx_px, dy_gl_px)` at `(last_vp_w, last_vp_h, last_scale)`,
    /// reused on frame 0 when a closed panel reopens under the same screen geometry.
    pub cached_dx: f32,
    pub cached_dy_gl: f32,
    pub last_vp_w: i32,
    pub last_vp_h: i32,
    pub last_scale_milli: i32,
    /// Concrete 9-point anchor (`ANCHOR_TOP_LEFT..=ANCHOR_BOTTOM_RIGHT`) or `ANCHOR_NONE` for legacy entries.
    pub anchor: u8,
    pub off_x: f32,
    pub off_y: f32,
}

impl Default for SavedPlacement {
    fn default() -> Self {
        Self {
            key: PanelKey::empty(),
            want_x: 0.0,
            want_y: 0.0,
            cached_dx: 0.0,
            cached_dy_gl: 0.0,
            last_vp_w: 0,
            last_vp_h: 0,
            last_scale_milli: 0,
            anchor: ANCHOR_NONE,
            off_x: 0.0,
            off_y: 0.0,
        }
    }
}

/// Snapshot of one open native panel for the current frame.
#[derive(Copy, Clone, Debug, PartialEq, Default)]
pub struct LivePanel {
    pub panel_ptr: isize,
    pub key: PanelKey,
    /// Current screen rectangle (top-down px, including current offset).
    pub rect: PlaceRect,
    /// Unshifted engine screen rectangle (top-down px, before our offset).
    pub base_rect: PlaceRect,
    /// Active screen offset (+X right, +Y up in GL coords).
    pub dx_px: f32,
    pub dy_gl_px: f32,
    pub has_rect: bool,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum DragKind {
    None,
    Pending,
    Dragging,
}

#[derive(Copy, Clone, Debug, PartialEq)]
pub struct PanelDrag {
    pub kind: DragKind,
    pub panel_ptr: isize,
    pub key: PanelKey,
    pub press_x: f32,
    pub press_y: f32,
    pub start_rect: PlaceRect,
    pub base_rect: PlaceRect,
    pub current_x: f32,
    pub current_y: f32,
    pub last_px: f32,
    pub last_py: f32,
    pub moved: bool,
    pub neighbours: [PlaceRect; MAX_NEIGHBOURS],
    pub neighbour_count: usize,
}

impl PanelDrag {
    pub const fn new() -> Self {
        Self {
            kind: DragKind::None,
            panel_ptr: 0,
            key: PanelKey::empty(),
            press_x: 0.0,
            press_y: 0.0,
            start_rect: PlaceRect { x: 0.0, y: 0.0, w: 0.0, h: 0.0 },
            base_rect: PlaceRect { x: 0.0, y: 0.0, w: 0.0, h: 0.0 },
            current_x: 0.0,
            current_y: 0.0,
            last_px: 0.0,
            last_py: 0.0,
            moved: false,
            neighbours: [PlaceRect { x: 0.0, y: 0.0, w: 0.0, h: 0.0 }; MAX_NEIGHBOURS],
            neighbour_count: 0,
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq)]
pub struct HeightDrag {
    pub active: bool,
    pub bar_ptr: isize,
    pub panel_ptr: isize,
    pub key: PanelKey,
    /// True when the bar moves the panel's top edge (chat windows); false for bottom edge (char sheet, DM chooser/creator).
    pub is_top_edge: bool,
    pub press_top_y: f32,
    pub start_rect: PlaceRect,
    pub frozen_dx: f32,
    pub frozen_dy_gl: f32,
    pub neighbours: [PlaceRect; MAX_NEIGHBOURS],
    pub neighbour_count: usize,
}

impl HeightDrag {
    pub const fn new() -> Self {
        Self {
            active: false,
            bar_ptr: 0,
            panel_ptr: 0,
            key: PanelKey::empty(),
            is_top_edge: false,
            press_top_y: 0.0,
            start_rect: PlaceRect { x: 0.0, y: 0.0, w: 0.0, h: 0.0 },
            frozen_dx: 0.0,
            frozen_dy_gl: 0.0,
            neighbours: [PlaceRect { x: 0.0, y: 0.0, w: 0.0, h: 0.0 }; MAX_NEIGHBOURS],
            neighbour_count: 0,
        }
    }
}

/// Core state machine for native panel placement, dragging, height-handle snapping, and persistence.
pub struct NativePanelManager {
    pub saved: [SavedPlacement; MAX_SAVED],
    pub saved_count: usize,
    pub live: [LivePanel; MAX_PANELS],
    pub live_count: usize,
    pub drag: PanelDrag,
    pub height: HeightDrag,
}

impl Default for NativePanelManager {
    fn default() -> Self {
        Self::new()
    }
}

impl NativePanelManager {
    pub const fn new() -> Self {
        Self {
            saved: [SavedPlacement {
                key: PanelKey::empty(),
                want_x: 0.0,
                want_y: 0.0,
                cached_dx: 0.0,
                cached_dy_gl: 0.0,
                last_vp_w: 0,
                last_vp_h: 0,
                last_scale_milli: 0,
                anchor: ANCHOR_NONE,
                off_x: 0.0,
                off_y: 0.0,
            }; MAX_SAVED],
            saved_count: 0,
            live: [LivePanel {
                panel_ptr: 0,
                key: PanelKey::empty(),
                rect: PlaceRect { x: 0.0, y: 0.0, w: 0.0, h: 0.0 },
                base_rect: PlaceRect { x: 0.0, y: 0.0, w: 0.0, h: 0.0 },
                dx_px: 0.0,
                dy_gl_px: 0.0,
                has_rect: false,
            }; MAX_PANELS],
            live_count: 0,
            drag: PanelDrag::new(),
            height: HeightDrag::new(),
        }
    }

    #[inline]
    pub fn is_dragging(&self) -> bool {
        self.drag.kind == DragKind::Dragging
    }

    #[inline]
    pub fn is_placing(&self) -> bool {
        self.drag.kind == DragKind::Dragging || self.height.active
    }

    #[inline]
    pub fn has_any_offset(&self) -> bool {
        if self.drag.kind == DragKind::Dragging {
            return true;
        }
        if self.saved_count > 0 {
            return true;
        }
        let mut i = 0;
        while i < self.live_count {
            let p = &self.live[i];
            if abs_f32(p.dx_px) >= 0.01 || abs_f32(p.dy_gl_px) >= 0.01 {
                return true;
            }
            i += 1;
        }
        false
    }

    pub fn find_saved(&self, key: &PanelKey) -> Option<usize> {
        if key.is_empty() {
            return None;
        }
        for i in 0..self.saved_count {
            if self.saved[i].key == *key {
                return Some(i);
            }
        }
        None
    }

    pub fn find_live_by_ptr(&self, panel_ptr: isize) -> Option<usize> {
        if panel_ptr == 0 {
            return None;
        }
        for i in 0..self.live_count {
            if self.live[i].panel_ptr == panel_ptr {
                return Some(i);
            }
        }
        None
    }

    #[allow(clippy::too_many_arguments)]
    pub fn upsert_saved_anchored(
        &mut self,
        key: PanelKey,
        want_x: f32,
        want_y: f32,
        dx_px: f32,
        dy_gl_px: f32,
        vp_w: i32,
        vp_h: i32,
        scale_milli: i32,
        anchor: u8,
        off_x: f32,
        off_y: f32,
    ) {
        if key.is_empty() || !want_x.is_finite() || !want_y.is_finite() {
            return;
        }
        let rec = SavedPlacement {
            key,
            want_x,
            want_y,
            cached_dx: dx_px,
            cached_dy_gl: dy_gl_px,
            last_vp_w: vp_w,
            last_vp_h: vp_h,
            last_scale_milli: scale_milli,
            anchor: if anchor <= ANCHOR_BOTTOM_RIGHT { anchor } else { ANCHOR_NONE },
            off_x: if off_x.is_finite() { off_x } else { 0.0 },
            off_y: if off_y.is_finite() { off_y } else { 0.0 },
        };
        if let Some(i) = self.find_saved(&key) {
            self.saved[i] = rec;
        } else if self.saved_count < MAX_SAVED {
            self.saved[self.saved_count] = rec;
            self.saved_count += 1;
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn upsert_saved(
        &mut self,
        key: PanelKey,
        want_x: f32,
        want_y: f32,
        dx_px: f32,
        dy_gl_px: f32,
        vp_w: i32,
        vp_h: i32,
        scale_milli: i32,
    ) {
        self.upsert_saved_anchored(
            key,
            want_x,
            want_y,
            dx_px,
            dy_gl_px,
            vp_w,
            vp_h,
            scale_milli,
            ANCHOR_NONE,
            0.0,
            0.0,
        );
    }

    pub fn clear_live(&mut self) {
        self.live_count = 0;
        self.drag.kind = DragKind::None;
        self.height.active = false;
    }

    pub fn reset_all(&mut self) {
        self.saved_count = 0;
        self.clear_live_offsets();
    }

    /// Cancels any active drag and zeroes live screen offsets so every native panel immediately
    /// returns to its engine default spot, while preserving `saved` (`ui.nativepos`) for re-enabling.
    pub fn clear_live_offsets(&mut self) {
        self.drag.kind = DragKind::None;
        self.height.active = false;
        for i in 0..self.live_count {
            let p = &mut self.live[i];
            p.dx_px = 0.0;
            p.dy_gl_px = 0.0;
            p.rect = p.base_rect;
        }
    }

    /// Updates the live panel table from this frame's active panels and their measured
    /// (drawn, viewport-clipped) screen rects. Computes `(dx_px, dy_gl_px)` for each panel so
    /// moved panels hold their saved position across reopen, `Reposition()`, resolution, and
    /// UI scale changes.
    pub fn sync_frame(
        &mut self,
        panels: &[(isize, PanelKey, Option<PlaceRect>)],
        vp_w: i32,
        vp_h: i32,
        scale_milli: i32,
    ) {
        let prev_live = self.live;
        let prev_count = self.live_count;
        let vwf = vp_w.max(0) as f32;
        let vhf = vp_h.max(0) as f32;

        let mut next_count = 0usize;
        for &(panel_ptr, key, measured) in panels {
            if next_count >= MAX_PANELS || panel_ptr == 0 || key.is_empty() {
                continue;
            }
            // Look up the offset that was actually applied when `measured` was rendered.
            let (prev_dx, prev_dy_gl, prev_base, prev_has) = prev_live[..prev_count]
                .iter()
                .find(|p| p.panel_ptr == panel_ptr)
                .map(|p| (p.dx_px, p.dy_gl_px, p.base_rect, p.has_rect))
                .unwrap_or_else(|| {
                    // Brand-new (reopened) panel: reuse cached offset on frame 0 if screen geometry matches.
                    if let Some(si) = self.find_saved(&key) {
                        let s = self.saved[si];
                        if s.last_vp_w == vp_w && s.last_vp_h == vp_h && s.last_scale_milli == scale_milli {
                            return (s.cached_dx, s.cached_dy_gl, PlaceRect::default(), false);
                        }
                    }
                    (0.0, 0.0, PlaceRect::default(), false)
                });

            let (has_rect, base_rect) = match measured {
                Some(r) if is_valid_panel_rect(r) && !is_fullscreen_rect(r, vwf, vhf) => {
                    // `r` is already in unshifted screen coordinates. Suppress <=1.5px hover/animation
                    // wobble on steady frames so moved panels never jitter while stationary.
                    if prev_has
                        && abs_f32(r.x - prev_base.x) < 1.5
                        && abs_f32(r.y - prev_base.y) < 1.5
                        && abs_f32(r.w - prev_base.w) < 1.5
                        && abs_f32(r.h - prev_base.h) < 1.5
                    {
                        (true, prev_base)
                    } else {
                        (true, r)
                    }
                }
                _ if prev_has => (true, prev_base),
                _ => (false, PlaceRect::default()),
            };

            let (dx_px, dy_gl_px) = if self.drag.kind == DragKind::Dragging && self.drag.panel_ptr == panel_ptr {
                // Keep `self.drag.base_rect` frozen during an active drag so transient hover/tooltip
                // changes never pull the dragged window out from under the cursor.
                let dx = round_ties_even_f32(self.drag.current_x - self.drag.base_rect.x);
                let dy_top = round_ties_even_f32(self.drag.current_y - self.drag.base_rect.y);
                (dx, -dy_top)
            } else if self.height.active && self.height.panel_ptr == panel_ptr {
                // Freeze panel translation while its native height handle is actively resizing it.
                (self.height.frozen_dx, self.height.frozen_dy_gl)
            } else if let Some(si) = self.find_saved(&key) {
                if has_rect && vwf > 0.0 && vhf > 0.0 {
                    let mut s = self.saved[si];
                    if s.anchor > ANCHOR_BOTTOM_RIGHT {
                        let (a, ox, oy) = anchor_capture_f32(
                            ANCHOR_MODE_AUTO,
                            s.want_x,
                            s.want_y,
                            base_rect.w,
                            base_rect.h,
                            vwf,
                            vhf,
                        );
                        s.anchor = a;
                        s.off_x = ox;
                        s.off_y = oy;
                        self.saved[si].anchor = a;
                        self.saved[si].off_x = ox;
                        self.saved[si].off_y = oy;
                    }
                    let (cx, cy) = anchor_resolve_f32(
                        s.anchor,
                        s.off_x,
                        s.off_y,
                        base_rect.w,
                        base_rect.h,
                        vwf,
                        vhf,
                        true,
                    );
                    let dx = round_ties_even_f32(cx - base_rect.x);
                    let dy_gl = -round_ties_even_f32(cy - base_rect.y);
                    self.saved[si].want_x = cx;
                    self.saved[si].want_y = cy;
                    self.saved[si].cached_dx = dx;
                    self.saved[si].cached_dy_gl = dy_gl;
                    self.saved[si].last_vp_w = vp_w;
                    self.saved[si].last_vp_h = vp_h;
                    self.saved[si].last_scale_milli = scale_milli;
                    (dx, dy_gl)
                } else {
                    (prev_dx, prev_dy_gl)
                }
            } else {
                (0.0, 0.0)
            };

            let rect = if has_rect {
                PlaceRect { x: base_rect.x + dx_px, y: base_rect.y - dy_gl_px, w: base_rect.w, h: base_rect.h }
            } else {
                PlaceRect::default()
            };

            self.live[next_count] = LivePanel { panel_ptr, key, rect, base_rect, dx_px, dy_gl_px, has_rect };
            next_count += 1;
        }
        self.live_count = next_count;

        // If the panel being dragged closed underneath us, cancel the drag.
        if self.drag.kind != DragKind::None && self.find_live_by_ptr(self.drag.panel_ptr).is_none() {
            self.drag.kind = DragKind::None;
        }
        if self.height.active && self.find_live_by_ptr(self.height.panel_ptr).is_none() {
            self.height.active = false;
        }
    }

    /// Arms a pending move on `panel_ptr` at top-down pointer `(px, py)`.
    pub fn arm_pending(&mut self, panel_ptr: isize, px: f32, py: f32) -> bool {
        let Some(idx) = self.find_live_by_ptr(panel_ptr) else {
            return false;
        };
        let p = self.live[idx];
        if !p.has_rect {
            return false;
        }
        self.drag.kind = DragKind::Pending;
        self.drag.panel_ptr = p.panel_ptr;
        self.drag.key = p.key;
        self.drag.press_x = px;
        self.drag.press_y = py;
        self.drag.start_rect = p.rect;
        self.drag.base_rect = p.base_rect;
        self.drag.current_x = p.rect.x;
        self.drag.current_y = p.rect.y;
        self.drag.last_px = px;
        self.drag.last_py = py;
        self.drag.moved = false;
        self.drag.neighbour_count = 0;
        true
    }

    /// Starts an immediate drag on a specific `panel_ptr` (e.g. from `CGuiMan::hit_object()`).
    pub fn start_immediate_panel(&mut self, panel_ptr: isize, px: f32, py: f32) -> Option<isize> {
        let idx = self.find_live_by_ptr(panel_ptr)?;
        let p = self.live[idx];
        if !p.has_rect {
            return None;
        }
        self.drag.kind = DragKind::Dragging;
        self.drag.panel_ptr = p.panel_ptr;
        self.drag.key = p.key;
        self.drag.press_x = px;
        self.drag.press_y = py;
        self.drag.start_rect = p.rect;
        self.drag.base_rect = p.base_rect;
        self.drag.current_x = p.rect.x;
        self.drag.current_y = p.rect.y;
        self.drag.last_px = px;
        self.drag.last_py = py;
        self.drag.moved = false;
        self.drag.neighbour_count = 0;
        Some(p.panel_ptr)
    }

    /// Starts an immediate drag (e.g. Alt+Left-Drag) on the topmost live panel containing `(px, py)`.
    pub fn start_immediate_at(&mut self, px: f32, py: f32) -> Option<isize> {
        // Walk in reverse so panels later in the active list (drawn on top) win.
        for i in (0..self.live_count).rev() {
            let p = self.live[i];
            if p.has_rect
                && px >= p.rect.x
                && px <= p.rect.x + p.rect.w
                && py >= p.rect.y
                && py <= p.rect.y + p.rect.h
            {
                self.drag.kind = DragKind::Dragging;
                self.drag.panel_ptr = p.panel_ptr;
                self.drag.key = p.key;
                self.drag.press_x = px;
                self.drag.press_y = py;
                self.drag.start_rect = p.rect;
                self.drag.base_rect = p.base_rect;
                self.drag.current_x = p.rect.x;
                self.drag.current_y = p.rect.y;
                self.drag.last_px = px;
                self.drag.last_py = py;
                self.drag.moved = false;
                self.drag.neighbour_count = 0;
                return Some(p.panel_ptr);
            }
        }
        None
    }

    /// Sets the gathered snap neighbours for the active drag.
    pub fn set_drag_neighbours(&mut self, rects: &[PlaceRect]) {
        let n = rects.len().min(MAX_NEIGHBOURS);
        self.drag.neighbours[..n].copy_from_slice(&rects[..n]);
        self.drag.neighbour_count = n;
    }

    /// Advances a pending or active drag on pointer motion `(px, py)`.
    /// Returns `(promoted_to_dragging, moved)` so the caller gathers neighbours once on promotion.
    pub fn on_pointer_move(&mut self, px: f32, py: f32) -> (bool, bool) {
        let mut promoted = false;
        if self.drag.kind == DragKind::Pending {
            if !drag_passed(px - self.drag.press_x, py - self.drag.press_y, DRAG_DEADZONE, true) {
                return (false, false);
            }
            self.drag.kind = DragKind::Dragging;
            promoted = true;
        }
        if self.drag.kind != DragKind::Dragging {
            return (false, false);
        }
        (promoted, true)
    }

    /// Applies the drag step after neighbours have been gathered (if `promoted` was true).
    pub fn apply_drag_step(&mut self, px: f32, py: f32, snap: &SnapSettings, vp_w: f32, vp_h: f32) {
        if self.drag.kind != DragKind::Dragging {
            return;
        }
        self.drag.last_px = px;
        self.drag.last_py = py;
        self.drag.moved = true;
        let raw_x = self.drag.start_rect.x + (px - self.drag.press_x);
        let raw_y = self.drag.start_rect.y + (py - self.drag.press_y);
        let (sx, sy) = snap_move(
            snap,
            raw_x,
            raw_y,
            self.drag.start_rect.w,
            self.drag.start_rect.h,
            &self.drag.neighbours[..self.drag.neighbour_count],
        );
        let (cx, cy) = clamp_panel_pos(sx, sy, self.drag.start_rect.w, self.drag.start_rect.h, vp_w, vp_h);
        let cx = round_ties_even_f32(cx);
        let cy = round_ties_even_f32(cy);
        self.drag.current_x = cx;
        self.drag.current_y = cy;
        let dx = round_ties_even_f32(cx - self.drag.base_rect.x);
        let dy_gl = -round_ties_even_f32(cy - self.drag.base_rect.y);
        if let Some(i) = self.find_live_by_ptr(self.drag.panel_ptr) {
            self.live[i].dx_px = dx;
            self.live[i].dy_gl_px = dy_gl;
            self.live[i].rect.x = cx;
            self.live[i].rect.y = cy;
        }
    }

    /// Re-applies the active drag step at the last pointer position (e.g. when Shift changes mid-drag).
    /// Returns `false` if no drag is active or no motion has been applied yet.
    pub fn reapply_drag_step(&mut self, snap: &SnapSettings, vp_w: f32, vp_h: f32) -> bool {
        if self.drag.kind != DragKind::Dragging || !self.drag.moved {
            return false;
        }
        self.apply_drag_step(self.drag.last_px, self.drag.last_py, snap, vp_w, vp_h);
        true
    }

    /// Completes or cancels the current panel drag. Returns `true` if a move completed and
    /// placements should be persisted.
    pub fn end_drag(&mut self, vp_w: i32, vp_h: i32, scale_milli: i32) -> bool {
        let was_dragging = self.drag.kind == DragKind::Dragging;
        self.drag.kind = DragKind::None;
        if !was_dragging {
            return false;
        }
        let dx = self.drag.current_x - self.drag.base_rect.x;
        let dy_gl = -(self.drag.current_y - self.drag.base_rect.y);
        let (anchor, off_x, off_y) = if vp_w > 0
            && vp_h > 0
            && self.drag.start_rect.w > 0.0
            && self.drag.start_rect.h > 0.0
        {
            anchor_capture_f32(
                ANCHOR_MODE_AUTO,
                self.drag.current_x,
                self.drag.current_y,
                self.drag.start_rect.w,
                self.drag.start_rect.h,
                vp_w as f32,
                vp_h as f32,
            )
        } else {
            (ANCHOR_NONE, 0.0, 0.0)
        };
        self.upsert_saved_anchored(
            self.drag.key,
            self.drag.current_x,
            self.drag.current_y,
            dx,
            dy_gl,
            vp_w,
            vp_h,
            scale_milli,
            anchor,
            off_x,
            off_y,
        );
        true
    }

    pub fn cancel_drag(&mut self) {
        self.drag.kind = DragKind::None;
    }

    /// Begins tracking a native `CGuiDragBar` height handle.
    pub fn begin_height_drag(
        &mut self,
        bar_ptr: isize,
        panel_ptr: isize,
        is_top_edge: bool,
        press_top_y: f32,
        neighbours: &[PlaceRect],
    ) -> bool {
        let Some(idx) = self.find_live_by_ptr(panel_ptr) else {
            return false;
        };
        let p = self.live[idx];
        if !p.has_rect {
            return false;
        }
        self.drag.kind = DragKind::None;
        let n = neighbours.len().min(MAX_NEIGHBOURS);
        self.height.active = true;
        self.height.bar_ptr = bar_ptr;
        self.height.panel_ptr = panel_ptr;
        self.height.key = p.key;
        self.height.is_top_edge = is_top_edge;
        self.height.press_top_y = press_top_y;
        self.height.start_rect = p.rect;
        self.height.frozen_dx = p.dx_px;
        self.height.frozen_dy_gl = p.dy_gl_px;
        self.height.neighbours[..n].copy_from_slice(&neighbours[..n]);
        self.height.neighbour_count = n;
        true
    }

    /// Computes the clamped and snapped pointer delta in top-down screen pixels
    /// (`target_edge - raw_edge`) for an active height-handle drag. Always clamps within valid
    /// panel and screen bounds so neither bottom-edge resize bars (`CGuiResizeBar`) nor top-edge
    /// chat drag bars can be dragged above the top of the panel or screen.
    pub fn height_drag_snap_delta_top(
        &self,
        bar_ptr: isize,
        raw_top_y: f32,
        snap: &SnapSettings,
        vp_h: f32,
        gui_scale: f32,
    ) -> f32 {
        if !self.height.active || self.height.bar_ptr != bar_ptr {
            return 0.0;
        }
        let s = if gui_scale.is_finite() && gui_scale > 0.05 { gui_scale } else { 1.0 };
        let travel = raw_top_y - self.height.press_top_y;
        let start_edge = if self.height.is_top_edge {
            self.height.start_rect.y
        } else {
            self.height.start_rect.y + self.height.start_rect.h
        };
        let raw_edge = start_edge + travel;
        let max_vp = if vp_h.is_finite() && vp_h > 0.0 { vp_h } else { raw_edge.max(0.0) };
        let (min_edge, max_edge) = if self.height.is_top_edge {
            let bot = self.height.start_rect.y + self.height.start_rect.h;
            let min_h = min_f32(self.height.start_rect.h, MIN_CHAT_DRAG_HEIGHT * s);
            (0.0, clamp_f32(bot - min_h, 0.0, max_vp))
        } else {
            let min_h = min_f32(self.height.start_rect.h, MIN_RESIZE_BAR_HEIGHT * s);
            (clamp_f32(self.height.start_rect.y + min_h, 0.0, max_vp), max_vp)
        };
        let clamped_raw = clamp_f32(raw_edge, min_edge, max_edge);
        let snapped_edge = snap_edge_y(
            snap,
            self.height.start_rect.x,
            self.height.start_rect.w,
            clamped_raw,
            &self.height.neighbours[..self.height.neighbour_count],
        );
        let final_edge = clamp_f32(snapped_edge, min_edge, max_edge);
        final_edge - raw_edge
    }

    /// Finishes an active height-handle drag. If the panel had a saved placement and its top
    /// edge moved (chat window), updates the saved `want_y` so the new height is preserved.
    pub fn end_height_drag(&mut self, bar_ptr: isize, vp_w: i32, vp_h: i32, scale_milli: i32) -> bool {
        if !self.height.active || self.height.bar_ptr != bar_ptr {
            return false;
        }
        let panel_ptr = self.height.panel_ptr;
        let key = self.height.key;
        let is_top = self.height.is_top_edge;
        self.height.active = false;
        if is_top
            && let Some(si) = self.find_saved(&key)
            && let Some(li) = self.find_live_by_ptr(panel_ptr)
        {
            let p = self.live[li];
            if p.has_rect {
                let (anchor, off_x, off_y) = if vp_w > 0 && vp_h > 0 && p.rect.w > 0.0 && p.rect.h > 0.0 {
                    anchor_capture_f32(
                        ANCHOR_MODE_AUTO,
                        p.rect.x,
                        p.rect.y,
                        p.rect.w,
                        p.rect.h,
                        vp_w as f32,
                        vp_h as f32,
                    )
                } else {
                    (ANCHOR_NONE, 0.0, 0.0)
                };
                self.saved[si].want_x = p.rect.x;
                self.saved[si].want_y = p.rect.y;
                self.saved[si].cached_dx = p.dx_px;
                self.saved[si].cached_dy_gl = p.dy_gl_px;
                self.saved[si].last_vp_w = vp_w;
                self.saved[si].last_vp_h = vp_h;
                self.saved[si].last_scale_milli = scale_milli;
                self.saved[si].anchor = anchor;
                self.saved[si].off_x = off_x;
                self.saved[si].off_y = off_y;
                return true;
            }
        }
        false
    }

    /// Collects the rectangles of all shown native panels, excluding `skip_panel_ptr`.
    pub fn collect_rects(&self, skip_panel_ptr: isize, out: &mut [PlaceRect]) -> usize {
        let mut n = 0usize;
        for i in 0..self.live_count {
            if n >= out.len() {
                break;
            }
            let p = self.live[i];
            if p.panel_ptr != skip_panel_ptr && p.has_rect && is_valid_panel_rect(p.rect) {
                out[n] = p.rect;
                n += 1;
            }
        }
        n
    }

    /// Returns the active screen offset `(dx_px, dy_gl_px)` for `panel_ptr`, if non-zero.
    pub fn offset_for_panel(&self, panel_ptr: isize) -> Option<(f32, f32)> {
        let idx = self.find_live_by_ptr(panel_ptr)?;
        let p = self.live[idx];
        if abs_f32(p.dx_px) >= 0.01 || abs_f32(p.dy_gl_px) >= 0.01 {
            Some((p.dx_px, p.dy_gl_px))
        } else {
            None
        }
    }

    /// Encodes all saved placements into `key=x,y,anchor,ox,oy;...` (or legacy `key=x,y`) for `ui.nativepos`.
    pub fn encode_saved(&self) -> String {
        let mut out = String::new();
        for i in 0..self.saved_count {
            let s = &self.saved[i];
            if s.key.is_empty() {
                continue;
            }
            if !out.is_empty() {
                out.push(';');
            }
            if let Ok(k) = core::str::from_utf8(s.key.as_bytes()) {
                use core::fmt::Write;
                let x = round_ties_even_f32(s.want_x) as i32;
                let y = round_ties_even_f32(s.want_y) as i32;
                if s.anchor <= ANCHOR_BOTTOM_RIGHT {
                    let code = anchor_code(s.anchor);
                    let ox = round_ties_even_f32(s.off_x) as i32;
                    let oy = round_ties_even_f32(s.off_y) as i32;
                    let _ = write!(out, "{k}={x},{y},{code},{ox},{oy}");
                } else {
                    let _ = write!(out, "{k}={x},{y}");
                }
            }
        }
        out
    }

    /// Loads saved placements from `key=x,y[,anchor,ox,oy];...` (`ui.nativepos`).
    pub fn decode_saved(&mut self, text: &str) {
        self.saved_count = 0;
        for part in text.split(';') {
            let part = part.trim();
            if part.is_empty() {
                continue;
            }
            let Some((k, coords)) = part.split_once('=') else {
                continue;
            };
            let mut it = coords.split(',');
            let (Some(xs), Some(ys)) = (it.next(), it.next()) else {
                continue;
            };
            let (Ok(x), Ok(y)) = (xs.trim().parse::<f32>(), ys.trim().parse::<f32>()) else {
                continue;
            };
            if !x.is_finite() || !y.is_finite() {
                continue;
            }
            let (anchor, off_x, off_y) = match (it.next(), it.next(), it.next(), it.next()) {
                (Some(cs), Some(oxs), Some(oys), None) => {
                    match (parse_anchor_code(cs), oxs.trim().parse::<f32>(), oys.trim().parse::<f32>()) {
                        (Some(a), Ok(ox), Ok(oy)) if ox.is_finite() && oy.is_finite() => (a, ox, oy),
                        _ => (ANCHOR_NONE, 0.0, 0.0),
                    }
                }
                _ => (ANCHOR_NONE, 0.0, 0.0),
            };
            let key = PanelKey::from_scene_name(k.trim().as_bytes());
            if !key.is_empty() {
                self.upsert_saved_anchored(key, x, y, 0.0, 0.0, 0, 0, 0, anchor, off_x, off_y);
            }
        }
    }

    /// Lists open panels for diagnostics/tests.
    pub fn live_panels_vec(&self) -> Vec<LivePanel> {
        self.live[..self.live_count].to_vec()
    }
}

/// Target kind returned by [`pick_l_mouse_down_target`].
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CLICK_TARGET_NONE: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CLICK_TARGET_CAPTOR: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CLICK_TARGET_PASSIVE: u8 = 2;

/// Decide which live `CGuiObject*` (if any) may arm a native panel drag after
/// `CGuiMan::HandleLMouseDown` returns `1`.
///
/// If `had_captor` was true before `HandleLMouseDown` ran (for example a DM or spell targeting
/// cursor such as `dm_givegold`), `CGuiMan::HandleLMouseDown` dispatches straight to the captor
/// and never runs `GuiObjectHitCheck`, so this click must never arm a panel drag even if the
/// captor released itself during the callback. Otherwise only pointers cleared by
/// `CGuiMan::CleanupDanglingPointers` (`m_pMouseCapture` and `m_pHitObject`) are returned.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.0 == CLICK_TARGET_NONE || r.0 == CLICK_TARGET_CAPTOR || r.0 == CLICK_TARGET_PASSIVE,
        had_captor ==> (r.0 == CLICK_TARGET_NONE && r.1 == 0),
        (!had_captor && post_captor != 0) ==> (r.0 == CLICK_TARGET_CAPTOR && r.1 == post_captor),
        (!had_captor && post_captor == 0 && hit_obj != 0) ==> (r.0 == CLICK_TARGET_PASSIVE && r.1 == hit_obj),
        (!had_captor && post_captor == 0 && hit_obj == 0) ==> (r.0 == CLICK_TARGET_NONE && r.1 == 0),
        r.0 != CLICK_TARGET_NONE ==> r.1 != 0,
))]
pub const fn pick_l_mouse_down_target(
    had_captor: bool,
    post_captor: isize,
    hit_obj: isize,
) -> (u8, isize) {
    if had_captor {
        return (CLICK_TARGET_NONE, 0);
    }
    if post_captor != 0 {
        return (CLICK_TARGET_CAPTOR, post_captor);
    }
    if hit_obj != 0 {
        return (CLICK_TARGET_PASSIVE, hit_obj);
    }
    (CLICK_TARGET_NONE, 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::window_frame::sync_snap_settings;

    fn near(a: f32, b: f32) -> bool {
        abs_f32(a - b) < 1e-3
    }

    fn snap_on(vp_w: i32, vp_h: i32, grid_px: i32) -> SnapSettings {
        let mut s = SnapSettings::off();
        sync_snap_settings(&mut s, grid_px > 0, grid_px, true, vp_w, vp_h);
        s
    }

    #[test]
    fn key_normalization_and_exclusions() {
        let k = PanelKey::from_scene_name(b"sceneGUI_PNL_INV\0extra");
        assert_eq!(k.as_bytes(), b"PNL_INV");
        assert!(is_excluded_scene_name(b"sceneGUI_Overlay"));
        assert!(is_excluded_scene_name(b"sceneGUI_MouseOverlay"));
        assert!(is_excluded_scene_name(b"sceneGUI_PNL_BUBBLE32_300"));
        assert!(is_excluded_scene_name(b"sceneGUI_PNL_QUICKCHAT"));
        assert!(is_excluded_scene_name(b"sceneGUI_InGame"));
        assert!(!is_excluded_scene_name(b"sceneGUI_PNL_INV"));
        assert!(!is_excluded_scene_name(b"sceneGUI_PNL_CHRSHT"));
        assert!(!is_excluded_scene_name(b"sceneGUI_Viewport_Compass"));
        assert!(!is_excluded_scene_name(b"sceneGUI_Viewport_Partybar"));
        for w in [
            &b"sceneGUI_PNL_DIALOG"[..], b"sceneGUI_PNL_INV", b"sceneGUI_pnl_store", b"PNL_CHRSHT2", b"PNL_JNL_PANEL",
            b"PNL_SPELLBOOK", b"PNL_EXAM_ITEM", b"PNL_BARTER\0junk",
        ] {
            assert!(is_window_scene_name(w));
        }
        for hud in [
            &b"sceneGUI_PNL_CHAT"[..], b"PNL_QUICK_BAR", b"PNL_COMPASS", b"PNL_PARTY_BAR", b"PNL_STATUS", b"PNL_IG_PLR_STATE",
            b"PNL_ACTIONQUEUE", b"PNL_FLOATYTEXT", b"PNL_DM_TASKBAR", b"sceneGUI_InGame", b"",
        ] {
            assert!(!is_window_scene_name(hud));
        }
    }

    #[test]
    fn upscale_offset_fullscreen_scale_1_and_1_5() {
        let vp = [0.0, 0.0, 1280.0, 720.0];
        let cam_vp = [0.0; 4];

        // Scale 1.0: orig_valid = false, shift (+120, -40)
        let mut out = [0.0; 10];
        assert!(apply_upscale_offset(vp, cam_vp, false, &mut out, 120.0, -40.0));
        assert!(near(out[4], 1.0) && near(out[9], 1.0));
        assert!(near(out[5], -120.0) && near(out[6], 40.0));
        assert!(near(out[7], -120.0) && near(out[8], 40.0));

        // Verify draw and pick lockstep at scale 1.5
        let mut out15 = [0.0, 240.0, 1280.0 / 1.5, 720.0 / 1.5, 5.0, 0.0, 240.0, 0.0, 240.0, 1.5];
        let orig_off_x = out15[5];
        let orig_pick_x = out15[7];
        assert!(apply_upscale_offset(vp, cam_vp, true, &mut out15, 150.0, -75.0));
        // A scene point at X=1.0 (100px unscaled) draws at (100 - off_x)*1.5:
        let sx_before = (100.0 - orig_off_x) * 1.5;
        let sx_after = (100.0 - out15[5]) * 1.5;
        assert!(near(sx_after - sx_before, 150.0));
        // Picking at sx_after yields the exact same unscaled X:
        let pick_before = sx_before / 1.5 + orig_pick_x;
        let pick_after = sx_after / 1.5 + out15[7];
        assert!(near(pick_after, pick_before));
    }

    #[test]
    fn upscale_offset_subviewport_positive_and_negative() {
        let vp = [0.0, 0.0, 1280.0, 720.0];
        // Compass viewport at (1200, 56, 80, 75), scale 1.0, moved (-500, +200)
        let cam_vp = [1200.0, 56.0, 80.0, 75.0];
        let mut out = [0.0; 10];
        assert!(apply_upscale_offset(vp, cam_vp, false, &mut out, -500.0, 200.0));
        assert!(near(out[0], 700.0) && near(out[1], 256.0));
        assert!(near(out[2], 80.0) && near(out[3], 75.0));
        assert!(near(out[7], 500.0) && near(out[8], -200.0));

        // CharSheet resizebar viewport at (0, 200, 8192, 400), scale 1.0, moved LEFT (-100, 0)
        let cs_vp = [0.0, 200.0, 8192.0, 400.0];
        let mut cs_out = [0.0; 10];
        assert!(apply_upscale_offset(vp, cs_vp, false, &mut cs_out, -100.0, 0.0));
        // Clamped to x=0 with shift folded into out[5], keeping Vulkan scissor >= 0
        assert!(near(cs_out[0], 0.0));
        assert!(near(cs_out[2], 8092.0));
        assert!(near(cs_out[5], 100.0));
        assert!(near(cs_out[7], 100.0));
        // Vertex at X=4.0 (400px) draws at 0 + (400 - 100)*1 = 300px (shifted -100px!)
        let drawn_x = cs_out[0] + (400.0 - cs_out[5]) * cs_out[9];
        assert!(near(drawn_x, 300.0));
    }

    #[test]
    fn project_box_clips_to_viewport() {
        // Identity ortho covering 1280x720 with viewport clipped to y_gl in [200, 600]
        // NDC x in [-1,1] maps to vx..vx+vw; test an unclipped box extending outside viewport.
        let mvp = [
            1.0, 0.0, 0.0, 0.0,
            0.0, 1.0, 0.0, 0.0,
            0.0, 0.0, 1.0, 0.0,
            0.0, 0.0, 0.0, 1.0,
        ];
        // Box spanning NDC [-2, 2] on Y -> clipped to viewport [200..600] -> top-down [120..520]
        let r = project_box_to_screen(&mvp, [-0.5, -2.0, 0.0], [0.5, 2.0, 0.0], 0.0, 200.0, 400.0, 400.0, 1280.0, 720.0)
            .expect("visible");
        assert!(near(r.x, 100.0) && near(r.w, 200.0));
        assert!(near(r.y, 120.0) && near(r.h, 400.0));
    }

    #[test]
    fn drag_snaps_to_edge_grid_and_neighbour_and_persists_across_reposition() {
        let mut mgr = NativePanelManager::new();
        let inv_key = PanelKey::from_scene_name(b"sceneGUI_PNL_INV");
        let inv_ptr = 0x1000isize;
        let base_inv = PlaceRect { x: 0.0, y: 0.0, w: 360.0, h: 480.0 };
        mgr.sync_frame(&[(inv_ptr, inv_key, Some(base_inv))], 1280, 720, 1000);

        let snap = snap_on(1280, 720, 0);
        assert!(mgr.arm_pending(inv_ptr, 100.0, 20.0));
        // Below deadzone: still pending
        let (prom, moved) = mgr.on_pointer_move(102.0, 21.0);
        assert!(!prom && !moved);

        // Past deadzone: promote to Dragging, set a CX window neighbour at x=600, y=100
        let (prom, moved) = mgr.on_pointer_move(110.0, 20.0);
        assert!(prom && moved);
        mgr.set_drag_neighbours(&[PlaceRect { x: 600.0, y: 100.0, w: 300.0, h: 400.0 }]);

        // Drag to 6px away from neighbour's left edge (600 - 360 = 240; raw_x = 234 -> snaps to 240)
        // and 5px from neighbour's top edge (raw_y = 105 -> snaps to 100)
        mgr.apply_drag_step(100.0 + 234.0, 20.0 + 105.0, &snap, 1280.0, 720.0);
        let (dx, dy_gl) = mgr.offset_for_panel(inv_ptr).expect("offset");
        assert!(near(dx, 240.0) && near(dy_gl, -100.0));
        assert!(mgr.end_drag(1280, 720, 1000));

        // Now simulate the game's RepositionActivePopups moving Inventory's base rect to x=840!
        // `sync_frame` receives the unshifted base rect directly from `project_box_to_base_screen`.
        let repositioned_base = PlaceRect { x: 840.0, y: 0.0, w: 360.0, h: 480.0 };
        mgr.sync_frame(&[(inv_ptr, inv_key, Some(repositioned_base))], 1280, 720, 1000);
        // Panel stays at (240, 100) by adjusting dx to 240 - 840 = -600!
        let (dx2, dy_gl2) = mgr.offset_for_panel(inv_ptr).expect("offset");
        assert!(near(dx2, -600.0) && near(dy_gl2, -100.0));

        // Now simulate resolution shrinking to 800x600: (240, 100) still fits, keep it;
        // if saved at x=1000, shrinking clamps it to 800 - 360 = 440.
        let encoded = mgr.encode_saved();
        assert_eq!(encoded, "PNL_INV=240,100,ml,240,-20");
        let mut mgr2 = NativePanelManager::new();
        mgr2.decode_saved(&encoded);
        assert_eq!(mgr2.saved_count, 1);
        assert!(near(mgr2.saved[0].want_x, 240.0) && near(mgr2.saved[0].want_y, 100.0));
        assert_eq!(mgr2.saved[0].anchor, 3);
        assert!(near(mgr2.saved[0].off_x, 240.0) && near(mgr2.saved[0].off_y, -20.0));
    }

    #[test]
    fn anchored_native_panel_tracks_viewport_resizes_and_decodes_legacy() {
        let mut mgr = NativePanelManager::new();
        let key = PanelKey::from_scene_name(b"sceneGUI_PNL_CHAT");
        let ptr = 0x4000isize;
        let base = PlaceRect { x: 0.0, y: 520.0, w: 400.0, h: 200.0 };
        mgr.sync_frame(&[(ptr, key, Some(base))], 1280, 720, 1000);
        assert_eq!(mgr.start_immediate_panel(ptr, 200.0, 620.0), Some(ptr));
        let snap = SnapSettings::off();
        // Move to bottom-right with 20px right / 10px bottom inset: (860, 510)
        mgr.apply_drag_step(200.0 + 860.0, 620.0 - 10.0, &snap, 1280.0, 720.0);
        assert!(mgr.end_drag(1280, 720, 1000));
        let encoded = mgr.encode_saved();
        assert_eq!(encoded, "PNL_CHAT=860,510,br,-20,-10");

        // Decode into a fresh manager and resize 1280x720 -> 1920x1080 -> 800x600 -> 1280x720.
        let mut mgr2 = NativePanelManager::new();
        mgr2.decode_saved(&encoded);
        mgr2.sync_frame(&[(ptr, key, Some(base))], 1920, 1080, 1000);
        assert!(near(mgr2.live[0].rect.x, 1500.0) && near(mgr2.live[0].rect.y, 870.0));
        mgr2.sync_frame(&[(ptr, key, Some(base))], 300, 150, 1000);
        assert!(near(mgr2.live[0].rect.x, 0.0) && near(mgr2.live[0].rect.y, 0.0));
        mgr2.sync_frame(&[(ptr, key, Some(base))], 1280, 720, 1000);
        assert!(near(mgr2.live[0].rect.x, 860.0) && near(mgr2.live[0].rect.y, 510.0));

        // Legacy 2-field entry lazily captures anchor on first valid frame.
        let mut legacy = NativePanelManager::new();
        legacy.decode_saved("PNL_CHAT=0,520");
        assert_eq!(legacy.saved[0].anchor, ANCHOR_NONE);
        legacy.sync_frame(&[(ptr, key, Some(base))], 1280, 720, 1000);
        assert_eq!(legacy.saved[0].anchor, 6); // BottomLeft
        legacy.sync_frame(&[(ptr, key, Some(base))], 1920, 1080, 1000);
        assert!(near(legacy.live[0].rect.x, 0.0) && near(legacy.live[0].rect.y, 880.0));
    }

    #[test]
    fn height_handle_snaps_to_neighbour_grid_and_screen() {
        let mut mgr = NativePanelManager::new();
        let cs_key = PanelKey::from_scene_name(b"sceneGUI_PNL_CHRSHT");
        let cs_ptr = 0x2000isize;
        let bar_ptr = 0x2670isize;
        let cs_rect = PlaceRect { x: 100.0, y: 50.0, w: 360.0, h: 300.0 };
        mgr.sync_frame(&[(cs_ptr, cs_key, Some(cs_rect))], 1280, 720, 1000);

        let neighbours = [PlaceRect { x: 460.0, y: 400.0, w: 300.0, h: 200.0 }];
        assert!(mgr.begin_height_drag(bar_ptr, cs_ptr, false, 350.0, &neighbours));

        let snap = snap_on(1280, 720, 0);
        // Dragging bottom edge from 350 to 394 (6px from neighbour top 400) snaps to 400 (+6 delta)
        let d = mgr.height_drag_snap_delta_top(bar_ptr, 394.0, &snap, 720.0, 1.0);
        assert!(near(d, 6.0));

        // Dragging bottom edge to 714 (6px from screen bottom 720) snaps to 720 (+6 delta)
        let d_edge = mgr.height_drag_snap_delta_top(bar_ptr, 714.0, &snap, 720.0, 1.0);
        assert!(near(d_edge, 6.0));

        // Grid snap (50px pitch centered at 360 -> lines at 360, 410, 460...)
        let snap_grid = snap_on(1280, 720, 50);
        let d_grid = mgr.height_drag_snap_delta_top(bar_ptr, 456.0, &snap_grid, 720.0, 1.0);
        assert!(near(d_grid, 4.0));
    }

    #[test]
    fn height_handle_clamps_above_window_top_and_screen_top() {
        let mut mgr = NativePanelManager::new();
        let cs_key = PanelKey::from_scene_name(b"sceneGUI_PNL_CHRSHT");
        let cs_ptr = 0x2000isize;
        let bar_ptr = 0x2670isize;
        // Character Sheet moved down to y=200..668 (h=468) at 1.0x scale.
        let cs_rect = PlaceRect { x: 100.0, y: 200.0, w: 360.0, h: 468.0 };
        mgr.sync_frame(&[(cs_ptr, cs_key, Some(cs_rect))], 1280, 720, 1000);
        assert!(mgr.begin_height_drag(bar_ptr, cs_ptr, false, 668.0, &[]));

        let snap_off = SnapSettings::off();
        // Dragging bottom handle way above the top of the Character Sheet (to y=20) clamps to y=200+200=400.
        let d_up = mgr.height_drag_snap_delta_top(bar_ptr, 20.0, &snap_off, 720.0, 1.0);
        assert!(near(20.0 + d_up, 400.0));
        // Dragging bottom handle past screen bottom (y=800) clamps to 720.
        let d_down = mgr.height_drag_snap_delta_top(bar_ptr, 800.0, &snap_off, 720.0, 1.0);
        assert!(near(800.0 + d_down, 720.0));

        // Top-edge chat drag bar moved up to y=150..350 cannot be dragged above y=0 (screen top).
        let chat_key = PanelKey::from_scene_name(b"sceneGUI_PNL_CHAT");
        let chat_ptr = 0x2100isize;
        let chat_bar = 0x2770isize;
        let chat_rect = PlaceRect { x: 0.0, y: 150.0, w: 720.0, h: 200.0 };
        mgr.sync_frame(&[(chat_ptr, chat_key, Some(chat_rect))], 1280, 720, 1000);
        assert!(mgr.begin_height_drag(chat_bar, chat_ptr, true, 150.0, &[]));
        let d_chat_up = mgr.height_drag_snap_delta_top(chat_bar, -80.0, &snap_off, 720.0, 1.0);
        assert!(near(-80.0 + d_chat_up, 0.0));
        // Cannot invert below bottom - min height (350 - 60 = 290).
        let d_chat_down = mgr.height_drag_snap_delta_top(chat_bar, 400.0, &snap_off, 720.0, 1.0);
        assert!(near(400.0 + d_chat_down, 290.0));
    }

    #[test]
    fn clear_live_offsets_returns_panels_to_origin_and_preserves_saved() {
        let mut mgr = NativePanelManager::new();
        let pb_key = PanelKey::from_scene_name(b"sceneGUI_Viewport_Partybar");
        let pb_ptr = 0x5000isize;
        let pb_base = PlaceRect { x: 1200.0, y: 0.0, w: 79.0, h: 183.0 };
        mgr.sync_frame(&[(pb_ptr, pb_key, Some(pb_base))], 1280, 720, 1000);
        mgr.upsert_saved(pb_key, 950.0, 480.0, -250.0, -480.0, 1280, 720, 1000);
        mgr.sync_frame(&[(pb_ptr, pb_key, Some(pb_base))], 1280, 720, 1000);
        assert!(mgr.offset_for_panel(pb_ptr).is_some());

        mgr.clear_live_offsets();
        assert!(mgr.offset_for_panel(pb_ptr).is_none());
        assert!(near(mgr.live[0].rect.x, 1200.0) && near(mgr.live[0].rect.y, 0.0));
        assert_eq!(mgr.saved_count, 1);

        // Re-enabling (next sync_frame) restores saved placement.
        mgr.sync_frame(&[(pb_ptr, pb_key, Some(pb_base))], 1280, 720, 1000);
        let (dx, dy_gl) = mgr.offset_for_panel(pb_ptr).expect("restored");
        assert!(near(dx, -250.0) && near(dy_gl, -480.0));
    }

    #[test]
    fn start_immediate_panel_prefers_hit_panel_over_overlapping_background() {
        let mut mgr = NativePanelManager::new();
        let qb_key = PanelKey::from_scene_name(b"sceneGUI_PNL_QUICK_BAR");
        let chat_key = PanelKey::from_scene_name(b"sceneGUI_PNL_CHAT");
        let qb_ptr = 0x3000isize;
        let chat_ptr = 0x4000isize;
        mgr.sync_frame(
            &[
                (qb_ptr, qb_key, Some(PlaceRect { x: 240.0, y: 685.0, w: 800.0, h: 35.0 })),
                (chat_ptr, chat_key, Some(PlaceRect { x: 0.0, y: 586.0, w: 720.0, h: 134.0 })),
            ],
            1280,
            720,
            1000,
        );
        // Without hit_object hint, reverse order hits chat_ptr first:
        assert_eq!(mgr.start_immediate_at(640.0, 695.0), Some(chat_ptr));
        mgr.cancel_drag();
        // With hit_object hint pointing to quickbar, quickbar wins:
        assert_eq!(mgr.start_immediate_panel(qb_ptr, 640.0, 695.0), Some(qb_ptr));
        assert!(mgr.is_dragging());
    }

    #[test]
    fn upscale_offset_preserves_render_pick_lockstep_at_scaled_gui() {
        let vp = [0.0, 0.0, 1920.0, 1080.0];
        let full = [0.0, 0.0, 0.0, 0.0];
        // Simulated UpscaleViewport output at 1.5x scale (mode=3, scale=1.5).
        let mut out = [0.0, 0.0, 1920.0, 1080.0, 3.0, 10.0, 20.0, 10.0, 20.0, 1.5];
        assert!(apply_upscale_offset(vp, full, true, &mut out, 150.0, -75.0));
        // Render shift: (-OffX' - (-OffX)) * s = (+150/1.5) * 1.5 = +150px
        assert!(near((10.0 - out[5]) * out[9], 150.0));
        assert!(near((20.0 - out[6]) * out[9], -75.0));
        // Pick shift: clicking at (px + 150) / 1.5 + PickX' == px / 1.5 + PickX
        let px = 300.0f32;
        let orig_sx = px / 1.5 + 10.0;
        let moved_sx = (px + 150.0) / out[9] + out[7];
        assert!(near(orig_sx, moved_sx));

        // Sub-viewport at 1.5x scale shifted left past x=0 (clamps out[0] to 0, folds remainder into out[5]).
        let sub = [60.0, 90.0, 300.0, 200.0];
        let mut sout = [60.0, 90.0, 450.0, 300.0, 3.0, 0.0, 0.0, 0.0, 0.0, 1.5];
        assert!(apply_upscale_offset(vp, sub, true, &mut sout, -90.0, 30.0));
        assert!(near(sout[0], 0.0));
        assert!(near(sout[2], 420.0));
        assert!(near(sout[5], 20.0)); // +30 / 1.5 = 20
        assert!(near(sout[1], 120.0));
        assert!(near(sout[7], 60.0)); // -(-90) / 1.5 = +60
        assert!(near(sout[8], -20.0)); // -30 / 1.5 = -20
    }

    #[test]
    fn stationary_panel_and_esc_resume_never_jitter_or_double_subtract() {
        let mut mgr = NativePanelManager::new();
        let pb_key = PanelKey::from_scene_name(b"sceneGUI_Viewport_Partybar");
        let pb_ptr = 0x5000isize;
        let pb_base = PlaceRect { x: 1200.0, y: 0.0, w: 79.0, h: 183.0 };
        mgr.sync_frame(&[(pb_ptr, pb_key, Some(pb_base))], 1280, 720, 1000);

        // Move portrait from top-right (1200, 0) to bottom-right (1030, 537).
        assert_eq!(mgr.start_immediate_panel(pb_ptr, 1240.0, 50.0), Some(pb_ptr));
        let snap = snap_on(1280, 720, 0);
        mgr.apply_drag_step(1240.0 - 170.0, 50.0 + 537.0, &snap, 1280.0, 720.0);
        assert!(mgr.end_drag(1280, 720, 1000));
        let (dx0, dy0) = mgr.offset_for_panel(pb_ptr).expect("offset");
        assert!(near(dx0, -170.0) && near(dy0, -537.0));

        // 10 stationary frames with small <=1px hover/animation wobble: offset must stay rock-solid.
        for f in 0..10 {
            let jitter = if f % 2 == 0 { 0.7 } else { -0.7 };
            let wobbly = PlaceRect { x: 1200.0 + jitter, y: 0.0, w: 79.0 - jitter, h: 183.0 };
            mgr.sync_frame(&[(pb_ptr, pb_key, Some(wobbly))], 1280, 720, 1000);
            let (dx, dy) = mgr.offset_for_panel(pb_ptr).expect("offset");
            assert!(near(dx, -170.0) && near(dy, -537.0));
        }

        // Simulate ESC menu -> cancel drag -> return to game: must never double-subtract!
        mgr.cancel_drag();
        mgr.sync_frame(&[(pb_ptr, pb_key, Some(pb_base))], 1280, 720, 1000);
        let (dx_after, dy_after) = mgr.offset_for_panel(pb_ptr).expect("offset");
        assert!(near(dx_after, -170.0) && near(dy_after, -537.0));
        assert!(near(mgr.live[0].rect.x, 1030.0) && near(mgr.live[0].rect.y, 537.0));
    }

    #[test]
    fn project_box_to_base_screen_recovers_exact_unshifted_partybar_rect() {
        // Partybar moved by (-170, -537) has shifted viewport (0, 0, 1110, 183),
        // with portrait projected into shifted screen X=[1030..1109], GL Y=[0..183].
        // Build an ortho MVP mapping local X=[0..1] -> NDC for [1030..1109] in vw=1110,
        // local Y=[0..1] -> NDC [-1..1] in vh=183.
        let nx0 = 2.0 * (1030.0 / 1110.0) - 1.0;
        let nx1 = 2.0 * (1109.0 / 1110.0) - 1.0;
        let mvp = [
            nx1 - nx0, 0.0, 0.0, 0.0,
            0.0, 2.0, 0.0, 0.0,
            0.0, 0.0, 1.0, 0.0,
            nx0, -1.0, 0.0, 1.0,
        ];
        let base = project_box_to_base_screen(
            &mvp,
            [0.0, 0.0, 0.0],
            [1.0, 1.0, 0.0],
            0.0,
            0.0,
            1110.0,
            183.0,
            -170.0,
            -537.0,
            [0.0, 131.0, 1280.0, 589.0],
            1280.0,
            720.0,
        )
        .expect("visible");
        assert!(near(base.x, 1200.0) && near(base.w, 79.0));
        assert!(near(base.y, 0.0) && near(base.h, 183.0));
    }

    #[test]
    fn l_mouse_down_target_skips_preexisting_captor_and_destroyed_hit() {
        // DM/spell targeting cursor (e.g. dm_givegold) was capturing before the press and released
        // capture during HandleLMouseDown: never arm a panel drag even if hit_obj is non-zero.
        assert_eq!(pick_l_mouse_down_target(true, 0, 0x1234), (CLICK_TARGET_NONE, 0));
        assert_eq!(pick_l_mouse_down_target(true, 0x2000, 0x1234), (CLICK_TARGET_NONE, 0));

        // Self-destroying widget cleared m_pHitObject via CleanupDanglingPointers -> None.
        assert_eq!(pick_l_mouse_down_target(false, 0, 0), (CLICK_TARGET_NONE, 0));

        // Fresh capture acquired on this press (e.g. CPanelAreaMap) -> Captor.
        assert_eq!(pick_l_mouse_down_target(false, 0x2000, 0x1000), (CLICK_TARGET_CAPTOR, 0x2000));

        // Plain click on a live non-capturing control/frame -> PassiveCandidate(hit_obj).
        assert_eq!(pick_l_mouse_down_target(false, 0, 0x1000), (CLICK_TARGET_PASSIVE, 0x1000));
    }

    #[test]
    fn shift_suppressed_drag_and_height_handle_skip_snapping_and_reapply() {
        use crate::ui::window_frame::effective_snap_settings;

        let mut mgr = NativePanelManager::new();
        let inv_key = PanelKey::from_scene_name(b"sceneGUI_PNL_INV");
        let inv_ptr = 0x1000isize;
        mgr.sync_frame(&[(inv_ptr, inv_key, Some(PlaceRect { x: 0.0, y: 0.0, w: 360.0, h: 480.0 }))], 1280, 720, 1000);
        assert_eq!(mgr.start_immediate_panel(inv_ptr, 100.0, 20.0), Some(inv_ptr));
        mgr.set_drag_neighbours(&[PlaceRect { x: 600.0, y: 100.0, w: 300.0, h: 400.0 }]);

        let snap = snap_on(1280, 720, 50);
        let unsnapped = effective_snap_settings(snap, true);
        // Before any motion, reapply is a no-op.
        assert!(!mgr.reapply_drag_step(&unsnapped, 1280.0, 720.0));

        // Raw target (234, 105) is near neighbour (240, 100) and grid lines.
        mgr.apply_drag_step(334.0, 125.0, &unsnapped, 1280.0, 720.0);
        assert!(near(mgr.drag.current_x, 234.0) && near(mgr.drag.current_y, 105.0));

        // Release Shift without moving pointer -> snaps to neighbour (240, 100).
        assert!(mgr.reapply_drag_step(&snap, 1280.0, 720.0));
        assert!(near(mgr.drag.current_x, 240.0) && near(mgr.drag.current_y, 100.0));

        // Press Shift again without moving pointer -> returns to raw (234, 105).
        assert!(mgr.reapply_drag_step(&unsnapped, 1280.0, 720.0));
        assert!(near(mgr.drag.current_x, 234.0) && near(mgr.drag.current_y, 105.0));

        // Viewport clamp still holds when suppressed.
        mgr.apply_drag_step(100.0 - 50.0, 20.0 - 50.0, &unsnapped, 1280.0, 720.0);
        assert!(near(mgr.drag.current_x, 0.0) && near(mgr.drag.current_y, 0.0));
        mgr.cancel_drag();

        // Height handle ignores neighbour, edge, and grid snapping while keeping min-height/screen clamps.
        let cs_key = PanelKey::from_scene_name(b"sceneGUI_PNL_CHRSHT");
        let cs_ptr = 0x2000isize;
        let bar_ptr = 0x2670isize;
        mgr.sync_frame(&[(cs_ptr, cs_key, Some(PlaceRect { x: 100.0, y: 50.0, w: 360.0, h: 300.0 }))], 1280, 720, 1000);
        let neighbours = [PlaceRect { x: 460.0, y: 400.0, w: 300.0, h: 200.0 }];
        assert!(mgr.begin_height_drag(bar_ptr, cs_ptr, false, 350.0, &neighbours));
        assert!(near(mgr.height_drag_snap_delta_top(bar_ptr, 394.0, &unsnapped, 720.0, 1.0), 0.0));
        assert!(near(mgr.height_drag_snap_delta_top(bar_ptr, 714.0, &unsnapped, 720.0, 1.0), 0.0));
        assert!(near(mgr.height_drag_snap_delta_top(bar_ptr, 456.0, &unsnapped, 720.0, 1.0), 0.0));
        // Min-height (50 + 200 = 250) and viewport bottom (720) clamps remain active.
        assert!(near(20.0 + mgr.height_drag_snap_delta_top(bar_ptr, 20.0, &unsnapped, 720.0, 1.0), 250.0));
        assert!(near(800.0 + mgr.height_drag_snap_delta_top(bar_ptr, 800.0, &unsnapped, 720.0, 1.0), 720.0));
    }
}
