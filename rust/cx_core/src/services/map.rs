//! Pure `#![no_std]` area-map and minimap math, tile-discovery choreography,
//! breadcrumb trail ring buffer, and rim-indicator projection (`managed/Services/Map/`).

use crate::math::{abs_f32, atan2_f32, ceil_f32, clamp_f32, cos_f32, max_f32, sin_f32, sqrt_f32};

/// NWN tile width and height in world metres.
pub const TILE_METERS: f32 = 10.0;
/// Maximum area width or height in tiles (`32 x 32` is the NWN engine limit).
pub const MAX_AREA_DIM: usize = 32;
/// Maximum tile count in one area (`32 * 32`).
pub const MAX_AREA_TILES: usize = MAX_AREA_DIM * MAX_AREA_DIM;
/// Maximum concurrent radial discovery shockwave rings.
pub const MAX_WAVE_RINGS: usize = 4;
/// Maximum breadcrumb trail samples kept for the current area.
pub const MAX_TRAIL_POINTS: usize = 128;

/// Tile discovery animation mode (`map.anim` knob).
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum AnimStyle {
    Off = 0,
    Fade = 1,
    Wave = 2,
}

impl AnimStyle {
    #[inline]
    pub const fn from_u8(v: u8) -> Self {
        match v {
            0 => Self::Off,
            1 => Self::Fade,
            _ => Self::Wave,
        }
    }
}

/// Affine 2D transform between NWN world coordinates `(wx, wy)` (X east, Y north)
/// and top-left y-down UI screen pixels `(sx, sy)`, supporting arbitrary rotation.
#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct MapTransform {
    pub center_wx: f32,
    pub center_wy: f32,
    pub view_cx: f32,
    pub view_cy: f32,
    pub px_per_meter: f32,
    pub cos_rot: f32,
    pub sin_rot: f32,
}

impl MapTransform {
    /// Construct a transform centered at world `(center_wx, center_wy)` and screen `(view_cx, view_cy)`.
    /// `rot_rad` rotates the map clockwise on screen (`0` = North-Up).
    #[inline]
    pub fn new(
        center_wx: f32,
        center_wy: f32,
        view_cx: f32,
        view_cy: f32,
        px_per_meter: f32,
        rot_rad: f32,
    ) -> Self {
        Self {
            center_wx,
            center_wy,
            view_cx,
            view_cy,
            px_per_meter: if px_per_meter > 1e-4 { px_per_meter } else { 1.0 },
            cos_rot: cos_f32(rot_rad),
            sin_rot: sin_f32(rot_rad),
        }
    }

    /// Project a world position `(wx, wy)` into screen pixels `(sx, sy)`.
    #[inline]
    pub fn world_to_screen(&self, wx: f32, wy: f32) -> (f32, f32) {
        let dx = (wx - self.center_wx) * self.px_per_meter;
        let dy = -(wy - self.center_wy) * self.px_per_meter;
        let sx = self.view_cx + dx * self.cos_rot - dy * self.sin_rot;
        let sy = self.view_cy + dx * self.sin_rot + dy * self.cos_rot;
        (sx, sy)
    }

    /// Unproject a screen pixel `(sx, sy)` back into world coordinates `(wx, wy)`.
    #[inline]
    pub fn screen_to_world(&self, sx: f32, sy: f32) -> (f32, f32) {
        let rx = sx - self.view_cx;
        let ry = sy - self.view_cy;
        let dx = rx * self.cos_rot + ry * self.sin_rot;
        let dy = -rx * self.sin_rot + ry * self.cos_rot;
        let inv = 1.0 / self.px_per_meter;
        (self.center_wx + dx * inv, self.center_wy - dy * inv)
    }
}

/// UV coordinates for one tile quad's four world corners in order:
/// `0 = TL (0, 10)`, `1 = TR (10, 10)`, `2 = BR (10, 0)`, `3 = BL (0, 0)`.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct TileUvs {
    pub u0: f32,
    pub v0: f32,
    pub u1: f32,
    pub v1: f32,
    pub u2: f32,
    pub v2: f32,
    pub u3: f32,
    pub v3: f32,
}

/// Compute tile minimap-icon UVs matching `CNWTile::RotateRealToCanonical` and
/// `CPanelAreaMap::RefreshDisplay` (`YawPitchRoll(ori * 90, 0, 0)`), for NWN's bottom-up textures
/// (`v = 1` top/North, `v = 0` bottom/South).
#[inline]
pub const fn tile_uvs(orientation: u8) -> TileUvs {
    match orientation & 3 {
        0 => TileUvs {
            u0: 0.0, v0: 1.0,
            u1: 1.0, v1: 1.0,
            u2: 1.0, v2: 0.0,
            u3: 0.0, v3: 0.0,
        },
        1 => TileUvs {
            u0: 1.0, v0: 1.0,
            u1: 1.0, v1: 0.0,
            u2: 0.0, v2: 0.0,
            u3: 0.0, v3: 1.0,
        },
        2 => TileUvs {
            u0: 1.0, v0: 0.0,
            u1: 0.0, v1: 0.0,
            u2: 0.0, v2: 1.0,
            u3: 1.0, v3: 1.0,
        },
        _ => TileUvs {
            u0: 0.0, v0: 0.0,
            u1: 0.0, v1: 1.0,
            u2: 1.0, v2: 1.0,
            u3: 1.0, v3: 0.0,
        },
    }
}

/// Per-tile animated draw parameters produced by [`ExploreAnimator::sample`].
#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct TileVisual {
    /// Tile opacity in `[0, 1]`.
    pub alpha: f32,
    /// Tile scale around its center in `(0, 1.04]`.
    pub scale: f32,
    /// Warm discovery highlight intensity in `[0, 1]` (additive / overlay wash).
    pub glow: f32,
    /// Non-zero when the tile should be drawn this frame.
    pub visible: u8,
    pub _pad: [u8; 3],
}

/// Expanding radial discovery shockwave ring emitted on multi-tile / mass reveals.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct WaveRing {
    pub origin_wx: f32,
    pub origin_wy: f32,
    pub radius_m: f32,
    pub width_m: f32,
    pub alpha: f32,
}

#[derive(Copy, Clone, Debug, Default)]
struct ActiveRing {
    active: bool,
    origin_wx: f32,
    origin_wy: f32,
    start_sec: f64,
    duration_s: f32,
    max_radius_m: f32,
}

/// Clamped minimap edge indicator result.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct EdgeIndicator {
    pub x: f32,
    pub y: f32,
    /// Outward direction angle in radians (`atan2(dy, dx)` in y-down screen coordinates).
    pub angle: f32,
    /// Non-zero if the target lay outside the viewport and was clamped to the rim.
    pub clamped: u8,
    pub _pad: [u8; 3],
}

/// Clamp an off-screen screen-space point `(sx, sy)` onto a circular or rectangular minimap rim.
pub fn project_edge_indicator(
    sx: f32,
    sy: f32,
    cx: f32,
    cy: f32,
    half_w: f32,
    half_h: f32,
    is_circle: bool,
    inset: f32,
) -> EdgeIndicator {
    let dx = sx - cx;
    let dy = sy - cy;
    let hx = (half_w - inset).max(4.0);
    let hy = (half_h - inset).max(4.0);
    if is_circle {
        let r = hx.min(hy);
        let d2 = dx * dx + dy * dy;
        if d2 <= r * r {
            return EdgeIndicator {
                x: sx,
                y: sy,
                angle: 0.0,
                clamped: 0,
                _pad: [0; 3],
            };
        }
        let d = sqrt_f32(d2).max(1e-5);
        let nx = dx / d;
        let ny = dy / d;
        EdgeIndicator {
            x: cx + nx * r,
            y: cy + ny * r,
            angle: atan2_f32(ny, nx),
            clamped: 1,
            _pad: [0; 3],
        }
    } else {
        if abs_f32(dx) <= hx && abs_f32(dy) <= hy {
            return EdgeIndicator {
                x: sx,
                y: sy,
                angle: 0.0,
                clamped: 0,
                _pad: [0; 3],
            };
        }
        let tx = if abs_f32(dx) > 1e-5 { hx / abs_f32(dx) } else { 1e9 };
        let ty = if abs_f32(dy) > 1e-5 { hy / abs_f32(dy) } else { 1e9 };
        let t = if tx < ty { tx } else { ty };
        EdgeIndicator {
            x: cx + dx * t,
            y: cy + dy * t,
            angle: atan2_f32(dy, dx),
            clamped: 1,
            _pad: [0; 3],
        }
    }
}

/// Outer visual protrusion beyond the minimap's nominal `(X, Y, Size, TotalH)` frame
/// (orbiting rim micro-buttons and N/E/S/W compass badges), in screen pixels.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct MinimapMargins {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

/// Angles in degrees of the circular minimap's orbiting rim micro-buttons (`M`, `+`, `-`, `P`, `R`).
const CIRCLE_MICRO_DEGS: [f32; 5] = [-38.0, -12.0, 14.0, 142.0, 168.0];
const CIRCLE_BEZEL_INSET: f32 = 6.0;
const CIRCLE_MIN_INNER_R: f32 = 20.0;
const CIRCLE_COMPASS_OFFSET: f32 = 3.0;
const CIRCLE_NORTH_BADGE_R: f32 = 7.8;
const CIRCLE_MICRO_ORBIT_INSET: f32 = 1.0;
const CIRCLE_MICRO_R: f32 = 10.5;
const SQUARE_NORTH_INSET: f32 = 2.0;
const SQUARE_NORTH_BADGE_R: f32 = 7.5;
const BADGE_RIM_EXTRA: f32 = 1.0;
const INFO_PILL_SPAN: f32 = 22.0 + 3.0;

/// Compute the integer-pixel outer margins by which drawn minimap rim controls
/// (compass badges and circular rim micro-buttons) extend past `(X, Y, Size, TotalH)`.
/// Snapping and viewport clamping use these margins so rim controls sit flush against
/// screen edges and neighbour windows instead of clipping into them.
pub fn minimap_outer_margins(
    size: f32,
    scale: f32,
    is_circle: bool,
    label_above: bool,
    rotate: bool,
) -> MinimapMargins {
    if !size.is_finite() || !scale.is_finite() || size <= 0.0 || scale <= 0.0 {
        return MinimapMargins::default();
    }

    let pill_span = INFO_PILL_SPAN * scale;
    if is_circle {
        let outer_r = size * 0.5;
        let inner_r = max_f32(CIRCLE_MIN_INNER_R, outer_r - CIRCLE_BEZEL_INSET * scale);
        let compass_ring_r = inner_r + CIRCLE_COMPASS_OFFSET * scale;
        let compass_bleed = max_f32(
            0.0,
            compass_ring_r + CIRCLE_NORTH_BADGE_R * scale + BADGE_RIM_EXTRA - outer_r,
        );

        let orbit = outer_r - CIRCLE_MICRO_ORBIT_INSET * scale;
        let br = CIRCLE_MICRO_R * scale;
        let deg_to_rad = core::f32::consts::PI / 180.0;
        let mut micro_left = 0.0f32;
        let mut micro_right = 0.0f32;
        let mut micro_top = 0.0f32;
        let mut micro_bottom = 0.0f32;
        for &deg in &CIRCLE_MICRO_DEGS {
            let rad = deg * deg_to_rad;
            let dx = cos_f32(rad) * orbit;
            let dy = sin_f32(rad) * orbit;
            micro_left = max_f32(micro_left, -dx + br - outer_r);
            micro_right = max_f32(micro_right, dx + br - outer_r);
            micro_top = max_f32(micro_top, -dy + br - outer_r);
            micro_bottom = max_f32(micro_bottom, dy + br - outer_r);
        }

        let raw_top = max_f32(compass_bleed, micro_top);
        let raw_bottom = max_f32(compass_bleed, micro_bottom);
        let left = ceil_f32(max_f32(compass_bleed, micro_left));
        let right = ceil_f32(max_f32(compass_bleed, micro_right));
        let top = if label_above {
            ceil_f32(max_f32(0.0, raw_top - pill_span))
        } else {
            ceil_f32(raw_top)
        };
        let bottom = if label_above {
            ceil_f32(raw_bottom)
        } else {
            ceil_f32(max_f32(0.0, raw_bottom - pill_span))
        };
        MinimapMargins {
            left,
            top,
            right,
            bottom,
        }
    } else {
        let sq_north = max_f32(
            0.0,
            SQUARE_NORTH_BADGE_R * scale + BADGE_RIM_EXTRA - SQUARE_NORTH_INSET * scale,
        );
        let side = if rotate { ceil_f32(sq_north) } else { 0.0 };
        let top = if label_above {
            ceil_f32(max_f32(0.0, sq_north - pill_span))
        } else {
            ceil_f32(sq_north)
        };
        let bottom = if rotate && label_above {
            ceil_f32(sq_north)
        } else {
            0.0
        };
        MinimapMargins {
            left: side,
            top,
            right: side,
            bottom,
        }
    }
}

/// What [`minimap_area_view`] places: the player and the area in world metres, the viewport in screen pixels.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct MinimapViewInput {
    pub player_wx: f32,
    pub player_wy: f32,
    pub area_w: f32,
    pub area_h: f32,
    pub half_w: f32,
    pub half_h: f32,
    /// Strip along the viewport's rim that the area's edge and the player's arrow stay clear of.
    pub inset: f32,
    /// The zoom the player chose, and the closest one that fitting a small area may use.
    pub px_per_meter: f32,
    pub max_px_per_meter: f32,
    /// Map rotation as in [`MapTransform::new`]; read only when `rotates` is set.
    pub rot_rad: f32,
    pub is_circle: u8,
    pub rotates: u8,
    pub _pad: [u8; 2],
}

/// The world point at the middle of the minimap, and its zoom.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct MinimapView {
    pub center_wx: f32,
    pub center_wy: f32,
    pub px_per_meter: f32,
}

const MINIMAP_VIEW_MIN_HALF: f32 = 4.0;

/// The minimap view that stays inside the area: it follows the player until the area's edge meets the rim, and
/// centers the area along an axis the whole of it fits on. The zoom never goes out past the whole area.
///
/// Where a round or turned viewport would lose a player standing in the area's corner, the view moves past the edge
/// just far enough to keep them on it. Without a usable area the view is centered on the player.
pub fn minimap_area_view(v: &MinimapViewInput) -> MinimapView {
    let on_player = MinimapView {
        center_wx: v.player_wx,
        center_wy: v.player_wy,
        px_per_meter: v.px_per_meter,
    };
    let finite = [
        v.player_wx, v.player_wy, v.area_w, v.area_h, v.half_w, v.half_h, v.inset, v.px_per_meter,
        v.max_px_per_meter, v.rot_rad,
    ]
    .iter()
    .all(|x| x.is_finite());
    if !finite || v.area_w <= 0.0 || v.area_h <= 0.0 || v.px_per_meter <= 0.0 {
        return on_player;
    }

    let is_circle = v.is_circle != 0;
    let rotates = v.rotates != 0;
    let half_w = max_f32(v.half_w - v.inset, MINIMAP_VIEW_MIN_HALF);
    let half_h = max_f32(v.half_h - v.inset, MINIMAP_VIEW_MIN_HALF);
    let radius = if half_w < half_h { half_w } else { half_h };

    // A view that turns fits the area's diagonal, so the zoom holds still while the camera orbits.
    let fit = if is_circle || rotates {
        2.0 * radius / sqrt_f32(v.area_w * v.area_w + v.area_h * v.area_h)
    } else {
        let fit_w = 2.0 * half_w / v.area_w;
        let fit_h = 2.0 * half_h / v.area_h;
        if fit_w < fit_h { fit_w } else { fit_h }
    };
    let fit = if fit < v.max_px_per_meter { fit } else { v.max_px_per_meter };
    let ppm = max_f32(v.px_per_meter, fit);

    let rot = if rotates { v.rot_rad } else { 0.0 };
    let (cos, sin) = (cos_f32(rot), sin_f32(rot));
    let (reach_x, reach_y) = if is_circle {
        (radius / ppm, radius / ppm)
    } else {
        let (c, s) = (abs_f32(cos), abs_f32(sin));
        ((half_w * c + half_h * s) / ppm, (half_w * s + half_h * c) / ppm)
    };
    let hold = |player: f32, reach: f32, area: f32| {
        if reach * 2.0 >= area { area * 0.5 } else { clamp_f32(player, reach, area - reach) }
    };
    let mut center_wx = hold(v.player_wx, reach_x, v.area_w);
    let mut center_wy = hold(v.player_wy, reach_y, v.area_h);

    let dx = v.player_wx - center_wx;
    let dy = v.player_wy - center_wy;
    let sx = (dx * cos + dy * sin) * ppm;
    let sy = (dx * sin - dy * cos) * ppm;
    let past_rim = if is_circle {
        sqrt_f32(sx * sx + sy * sy) / radius
    } else {
        max_f32(abs_f32(sx) / half_w, abs_f32(sy) / half_h)
    };
    if past_rim > 1.0 {
        center_wx = v.player_wx - dx / past_rim;
        center_wy = v.player_wy - dy / past_rim;
    }
    MinimapView { center_wx, center_wy, px_per_meter: ppm }
}

/// Computed horizontal text layout for the minimap info pill (area name + optional coords/clock).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct MinimapPillLayout {
    pub name_x: f32,
    pub name_clip_x: f32,
    pub right_x: f32,
    pub right_clip_x: f32,
    pub draw_name: u8,
    pub draw_right: u8,
    pub _pad: [u8; 2],
}

const PILL_INSET: f32 = 6.0;
const PILL_GRIP_PAD: f32 = 14.0;
const PILL_MIN_TEXT_W: f32 = 12.0;
const PILL_GAP: f32 = 6.0;
const PILL_RIGHT_CLIP_SLOP: f32 = 2.0;

/// Lay out the minimap info pill's title (`name_w`) and optional right-side readout (`right_w`,
/// coords and/or clock) inside `[px0, px1]`.
///
/// When right-side text is drawn, the title is left-aligned beside it. When nothing else joins
/// the title (coords and clock are off or cannot fit), the title centers inside the pill while
/// clearing any visible resize grip only as much as needed, falling back to left-aligned clipping
/// when the title exceeds the available width.
pub fn minimap_pill_layout(
    px0: f32,
    px1: f32,
    scale: f32,
    grip_in_pill: bool,
    grip_left: bool,
    name_w: f32,
    right_w: f32,
) -> MinimapPillLayout {
    if !px0.is_finite() || !px1.is_finite() || !scale.is_finite() || scale <= 0.0 || px1 <= px0 {
        return MinimapPillLayout::default();
    }
    let name_w = if name_w.is_finite() && name_w > 0.0 { name_w } else { 0.0 };
    let right_w = if right_w.is_finite() && right_w > 0.0 { right_w } else { 0.0 };

    let left_pad = if grip_in_pill && grip_left { PILL_GRIP_PAD * scale } else { 0.0 };
    let right_pad = if grip_in_pill && !grip_left { PILL_GRIP_PAD * scale } else { 0.0 };
    let left_edge = px0 + PILL_INSET * scale + left_pad;
    let right_edge = px1 - PILL_INSET * scale - right_pad;
    let min_span = PILL_MIN_TEXT_W * scale;

    let draw_right = right_w > 0.0 && (right_edge - right_w) > (left_edge + min_span);
    let (right_x, right_clip_x) = if draw_right {
        (right_edge - right_w, right_edge + PILL_RIGHT_CLIP_SLOP * scale)
    } else {
        (0.0, 0.0)
    };

    let name_clip_x = if draw_right {
        right_edge - right_w - PILL_GAP * scale
    } else {
        right_edge
    };
    let draw_name = name_clip_x > (left_edge + min_span);
    let name_x = if !draw_name {
        0.0
    } else if draw_right {
        left_edge
    } else {
        let avail = name_clip_x - left_edge;
        if name_w < avail {
            let centered = (px0 + px1 - name_w) * 0.5;
            clamp_f32(centered, left_edge, name_clip_x - name_w)
        } else {
            left_edge
        }
    };

    MinimapPillLayout {
        name_x,
        name_clip_x: if draw_name { name_clip_x } else { 0.0 },
        right_x,
        right_clip_x,
        draw_name: u8::from(draw_name),
        draw_right: u8::from(draw_right),
        _pad: [0; 2],
    }
}

/// Deterministic tile hash in `[0, 1]` used to feather wavefront timings organically.
#[inline]
fn tile_jitter(tx: usize, ty: usize) -> f32 {
    let mut h = (tx as u32).wrapping_mul(374_761_393) ^ (ty as u32).wrapping_mul(668_265_263);
    h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
    h ^= h >> 16;
    (h & 0xFFFF) as f32 / 65535.0
}

#[inline]
fn ease_out_cubic(t: f32) -> f32 {
    let u = 1.0 - clamp_f32(t, 0.0, 1.0);
    1.0 - u * u * u
}

#[inline]
fn ease_out_back_soft(t: f32) -> f32 {
    let u = clamp_f32(t, 0.0, 1.0) - 1.0;
    let c1 = 1.05;
    let c3 = c1 + 1.0;
    1.0 + c3 * u * u * u + c1 * u * u
}

/// Stateful per-area tile exploration tracker & choreography engine.
///
/// Tracks `0 -> 1` (discovery) and `1 -> 0` (fog-out) transitions across up to `32 x 32` tiles
/// with zero heap allocations after creation. Small walking discoveries get a snappy ink-bloom;
/// mass discoveries (`ExploreAreaForPlayer`, scroll reveals, etc.) get an organic radial wavefront
/// sweep from the player with adaptive duration (`0.55..1.35s`) and an expanding warm shimmer ring.
pub struct ExploreAnimator {
    area_id: u32,
    width: usize,
    height: usize,
    initialized: bool,
    explored: [u8; MAX_AREA_TILES],
    anim_start: [f64; MAX_AREA_TILES],
    anim_dur: [f32; MAX_AREA_TILES],
    /// `+1` = revealing, `-1` = hiding, `0` = steady.
    anim_dir: [i8; MAX_AREA_TILES],
    /// `1` when spawned by a mass wave (gets stronger warm highlight), `0` for normal walk.
    anim_mass: [u8; MAX_AREA_TILES],
    rings: [ActiveRing; MAX_WAVE_RINGS],
    ring_cursor: usize,
    /// Tiles discovered in the most recent sync call (diagnostic / test oracle).
    pub last_discovered: u32,
    /// Tiles un-explored in the most recent sync call.
    pub last_hidden: u32,
}

impl ExploreAnimator {
    pub fn new() -> Self {
        Self {
            area_id: 0,
            width: 0,
            height: 0,
            initialized: false,
            explored: [0; MAX_AREA_TILES],
            anim_start: [-1.0; MAX_AREA_TILES],
            anim_dur: [0.0; MAX_AREA_TILES],
            anim_dir: [0; MAX_AREA_TILES],
            anim_mass: [0; MAX_AREA_TILES],
            rings: [ActiveRing::default(); MAX_WAVE_RINGS],
            ring_cursor: 0,
            last_discovered: 0,
            last_hidden: 0,
        }
    }

    pub fn reset(&mut self) {
        self.area_id = 0;
        self.width = 0;
        self.height = 0;
        self.initialized = false;
        self.explored.fill(0);
        self.anim_start.fill(-1.0);
        self.anim_dur.fill(0.0);
        self.anim_dir.fill(0);
        self.anim_mass.fill(0);
        self.rings = [ActiveRing::default(); MAX_WAVE_RINGS];
        self.last_discovered = 0;
        self.last_hidden = 0;
    }

    /// Synchronize the live engine explored grid (`0` or non-zero per tile, row-major `ty * w + tx`).
    ///
    /// On an area change (or first frame), initializes the baseline cleanly without falsely
    /// animating already-explored tiles. Subsequent frame deltas trigger discovery / fog-out animations.
    pub fn sync(
        &mut self,
        area_id: u32,
        width: usize,
        height: usize,
        bits: &[u8],
        player_wx: f32,
        player_wy: f32,
        now_sec: f64,
        style: AnimStyle,
    ) -> u32 {
        let w = width.min(MAX_AREA_DIM);
        let h = height.min(MAX_AREA_DIM);
        let count = (w * h).min(bits.len()).min(MAX_AREA_TILES);
        self.last_discovered = 0;
        self.last_hidden = 0;

        if area_id == 0 || w == 0 || h == 0 || count == 0 {
            self.reset();
            return 0;
        }

        // New area or area resize: establish steady baseline immediately.
        if !self.initialized || self.area_id != area_id || self.width != w || self.height != h {
            self.reset();
            self.area_id = area_id;
            self.width = w;
            self.height = h;
            self.initialized = true;
            for i in 0..count {
                self.explored[i] = if bits[i] != 0 { 1 } else { 0 };
            }
            return 0;
        }

        // First pass: detect all newly discovered and newly hidden tiles in this frame.
        let mut gained_idx = [0u16; MAX_AREA_TILES];
        let mut gained_n = 0usize;
        let mut lost_idx = [0u16; MAX_AREA_TILES];
        let mut lost_n = 0usize;

        for i in 0..count {
            let cur = if bits[i] != 0 { 1u8 } else { 0u8 };
            let prev = self.explored[i];
            if cur != prev {
                self.explored[i] = cur;
                if cur == 1 {
                    gained_idx[gained_n] = i as u16;
                    gained_n += 1;
                } else {
                    lost_idx[lost_n] = i as u16;
                    lost_n += 1;
                }
            }
        }

        self.last_discovered = gained_n as u32;
        self.last_hidden = lost_n as u32;

        if style == AnimStyle::Off {
            for &idx_u16 in &gained_idx[..gained_n] {
                let i = idx_u16 as usize;
                self.anim_dir[i] = 0;
                self.anim_start[i] = -1.0;
            }
            for &idx_u16 in &lost_idx[..lost_n] {
                let i = idx_u16 as usize;
                self.anim_dir[i] = 0;
                self.anim_start[i] = -1.0;
            }
            return gained_n as u32;
        }

        // Schedule newly discovered tiles.
        if gained_n > 0 {
            let is_mass = gained_n >= 9;
            // Choose wave origin: player position when inside area, else batch centroid.
            let area_w_m = w as f32 * TILE_METERS;
            let area_h_m = h as f32 * TILE_METERS;
            let (orig_x, orig_y) = if player_wx >= 0.0
                && player_wx <= area_w_m
                && player_wy >= 0.0
                && player_wy <= area_h_m
            {
                (player_wx, player_wy)
            } else {
                let mut sx = 0.0f32;
                let mut sy = 0.0f32;
                for &idx_u16 in &gained_idx[..gained_n] {
                    let i = idx_u16 as usize;
                    sx += ((i % w) as f32 + 0.5) * TILE_METERS;
                    sy += ((i / w) as f32 + 0.5) * TILE_METERS;
                }
                let inv = 1.0 / gained_n as f32;
                (sx * inv, sy * inv)
            };

            // Measure radial span of this batch in tiles.
            let mut min_dist_t = f32::MAX;
            let mut max_dist_t = 0.0f32;
            for &idx_u16 in &gained_idx[..gained_n] {
                let i = idx_u16 as usize;
                let tx = i % w;
                let ty = i / w;
                let dx = ((tx as f32 + 0.5) * TILE_METERS - orig_x) / TILE_METERS;
                let dy = ((ty as f32 + 0.5) * TILE_METERS - orig_y) / TILE_METERS;
                let d = sqrt_f32(dx * dx + dy * dy);
                if d < min_dist_t {
                    min_dist_t = d;
                }
                if d > max_dist_t {
                    max_dist_t = d;
                }
            }
            let span_t = (max_dist_t - min_dist_t).max(0.01);

            // Adaptive sweep: brisk for small rooms, sweeping and dramatic for huge areas.
            let sweep_s = if is_mass {
                let base = clamp_f32(0.45 + span_t * 0.045, 0.55, 1.35);
                if style == AnimStyle::Fade { base * 0.72 } else { base }
            } else if gained_n > 1 {
                clamp_f32(0.04 * (gained_n as f32 - 1.0), 0.04, 0.14)
            } else {
                0.0
            };

            let tile_dur = if is_mass {
                if style == AnimStyle::Fade { 0.32 } else { 0.38 }
            } else if style == AnimStyle::Fade {
                0.28
            } else {
                0.34
            };
            let jitter_s = if is_mass && style == AnimStyle::Wave { 0.07 } else { 0.02 };

            for &idx_u16 in &gained_idx[..gained_n] {
                let i = idx_u16 as usize;
                let tx = i % w;
                let ty = i / w;
                let dx = ((tx as f32 + 0.5) * TILE_METERS - orig_x) / TILE_METERS;
                let dy = ((ty as f32 + 0.5) * TILE_METERS - orig_y) / TILE_METERS;
                let d = sqrt_f32(dx * dx + dy * dy);
                let frac = if sweep_s > 0.0 {
                    clamp_f32((d - min_dist_t) / span_t, 0.0, 1.0)
                } else {
                    0.0
                };
                let delay = frac * sweep_s + tile_jitter(tx, ty) * jitter_s;
                self.anim_start[i] = now_sec + delay as f64;
                self.anim_dur[i] = tile_dur;
                self.anim_dir[i] = 1;
                self.anim_mass[i] = if is_mass { 1 } else { 0 };
            }

            // Emit an expanding wavefront shockwave ring on mass reveals in Wave mode.
            if is_mass && style == AnimStyle::Wave {
                let slot = self.ring_cursor % MAX_WAVE_RINGS;
                self.ring_cursor = self.ring_cursor.wrapping_add(1);
                self.rings[slot] = ActiveRing {
                    active: true,
                    origin_wx: orig_x,
                    origin_wy: orig_y,
                    start_sec: now_sec,
                    duration_s: sweep_s + 0.28,
                    max_radius_m: (max_dist_t + 1.5) * TILE_METERS,
                };
            }
        }

        // Schedule fog-out (un-explored) transitions.
        if lost_n > 0 {
            let is_mass_lost = lost_n >= 9;
            let dur = if is_mass_lost { 0.45 } else { 0.36 };
            for &idx_u16 in &lost_idx[..lost_n] {
                let i = idx_u16 as usize;
                let tx = i % w;
                let ty = i / w;
                let delay = if is_mass_lost {
                    tile_jitter(tx, ty) * 0.22
                } else {
                    0.0
                };
                self.anim_start[i] = now_sec + delay as f64;
                self.anim_dur[i] = dur;
                self.anim_dir[i] = -1;
                self.anim_mass[i] = 0;
            }
        }

        gained_n as u32
    }

    /// Evaluate per-tile visual state and active wavefront rings at `now_sec`.
    /// Returns `(active_tile_anims, emitted_ring_count)`.
    pub fn sample(
        &mut self,
        now_sec: f64,
        style: AnimStyle,
        out_tiles: &mut [TileVisual],
        out_rings: &mut [WaveRing],
    ) -> (usize, usize) {
        let count = (self.width * self.height).min(out_tiles.len()).min(MAX_AREA_TILES);
        let mut active_anims = 0usize;

        for i in 0..count {
            let dir = self.anim_dir[i];
            if dir == 0 {
                let exp = self.explored[i] != 0;
                out_tiles[i] = TileVisual {
                    alpha: if exp { 1.0 } else { 0.0 },
                    scale: 1.0,
                    glow: 0.0,
                    visible: if exp { 1 } else { 0 },
                    _pad: [0; 3],
                };
                continue;
            }

            let start = self.anim_start[i];
            let dur = self.anim_dur[i].max(0.01);
            let elapsed = (now_sec - start) as f32;

            if dir > 0 {
                if elapsed < 0.0 {
                    // Waiting for the wavefront to arrive at this tile.
                    active_anims += 1;
                    out_tiles[i] = TileVisual {
                        alpha: 0.0,
                        scale: 0.88,
                        glow: 0.0,
                        visible: 0,
                        _pad: [0; 3],
                    };
                } else if elapsed >= dur {
                    // Finished discovering.
                    self.anim_dir[i] = 0;
                    self.anim_start[i] = -1.0;
                    out_tiles[i] = TileVisual {
                        alpha: 1.0,
                        scale: 1.0,
                        glow: 0.0,
                        visible: 1,
                        _pad: [0; 3],
                    };
                } else {
                    active_anims += 1;
                    let t = clamp_f32(elapsed / dur, 0.0, 1.0);
                    let alpha = ease_out_cubic(t);
                    let scale = if style == AnimStyle::Wave {
                        0.86 + 0.14 * ease_out_back_soft(t)
                    } else {
                        1.0
                    };
                    // Warm golden shimmer peaking near t=0.32 and tapering smoothly to 0.
                    let peak = if self.anim_mass[i] != 0 { 0.72 } else { 0.48 };
                    let rise = clamp_f32(t / 0.30, 0.0, 1.0);
                    let fall = clamp_f32((1.0 - t) / 0.70, 0.0, 1.0);
                    let glow = peak * rise * fall * fall;
                    out_tiles[i] = TileVisual {
                        alpha,
                        scale,
                        glow,
                        visible: 1,
                        _pad: [0; 3],
                    };
                }
            } else {
                // Fog-out (`1 -> 0`)
                if elapsed < 0.0 {
                    active_anims += 1;
                    out_tiles[i] = TileVisual {
                        alpha: 1.0,
                        scale: 1.0,
                        glow: 0.0,
                        visible: 1,
                        _pad: [0; 3],
                    };
                } else if elapsed >= dur {
                    self.anim_dir[i] = 0;
                    self.anim_start[i] = -1.0;
                    out_tiles[i] = TileVisual {
                        alpha: 0.0,
                        scale: 1.0,
                        glow: 0.0,
                        visible: 0,
                        _pad: [0; 3],
                    };
                } else {
                    active_anims += 1;
                    let t = clamp_f32(elapsed / dur, 0.0, 1.0);
                    let rem = 1.0 - ease_out_cubic(t);
                    out_tiles[i] = TileVisual {
                        alpha: rem,
                        scale: if style == AnimStyle::Wave { 0.94 + 0.06 * rem } else { 1.0 },
                        glow: 0.0,
                        visible: 1,
                        _pad: [0; 3],
                    };
                }
            }
        }

        let mut ring_n = 0usize;
        for r in &mut self.rings {
            if !r.active {
                continue;
            }
            let elapsed = (now_sec - r.start_sec) as f32;
            if elapsed < 0.0 {
                continue;
            }
            let dur = r.duration_s.max(0.05);
            if elapsed >= dur {
                r.active = false;
                continue;
            }
            let t = clamp_f32(elapsed / dur, 0.0, 1.0);
            let prog = ease_out_cubic(t);
            let fade_in = clamp_f32(t / 0.12, 0.0, 1.0);
            let fade_out = 1.0 - t;
            if ring_n < out_rings.len() {
                out_rings[ring_n] = WaveRing {
                    origin_wx: r.origin_wx,
                    origin_wy: r.origin_wy,
                    radius_m: prog * r.max_radius_m,
                    width_m: 10.0 + 10.0 * (1.0 - t),
                    alpha: 0.55 * fade_in * fade_out * fade_out,
                };
                ring_n += 1;
            }
        }

        (active_anims, ring_n)
    }

    /// Number of explored tiles currently tracked.
    pub fn explored_count(&self) -> usize {
        let count = (self.width * self.height).min(MAX_AREA_TILES);
        let mut n = 0usize;
        for i in 0..count {
            if self.explored[i] != 0 {
                n += 1;
            }
        }
        n
    }
}

impl Default for ExploreAnimator {
    fn default() -> Self {
        Self::new()
    }
}

/// One breadcrumb trail vertex in world space.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct TrailPoint {
    pub wx: f32,
    pub wy: f32,
    /// Non-zero when a teleport / discontinuity occurred right before this vertex.
    pub break_before: u8,
    pub _pad: [u8; 3],
}

/// Bounded ring buffer of player breadcrumb positions for the current area.
pub struct TrailRing {
    area_id: u32,
    pts: [TrailPoint; MAX_TRAIL_POINTS],
    head: usize,
    len: usize,
}

impl TrailRing {
    pub fn new() -> Self {
        Self {
            area_id: 0,
            pts: [TrailPoint::default(); MAX_TRAIL_POINTS],
            head: 0,
            len: 0,
        }
    }

    pub fn clear(&mut self) {
        self.area_id = 0;
        self.head = 0;
        self.len = 0;
    }

    /// Push the player's current world coordinate. Clears automatically on area change,
    /// inserts a segment break on teleports (> `35m`), and deduplicates moves smaller than `min_step_m`.
    pub fn push(&mut self, area_id: u32, wx: f32, wy: f32, min_step_m: f32) {
        if area_id == 0 {
            self.clear();
            return;
        }
        if self.area_id != area_id {
            self.clear();
            self.area_id = area_id;
        }
        let step = min_step_m.max(0.5);
        let mut break_before = 0u8;
        if self.len > 0 {
            let last_idx = (self.head + self.len - 1) % MAX_TRAIL_POINTS;
            let last = self.pts[last_idx];
            let dx = wx - last.wx;
            let dy = wy - last.wy;
            let d2 = dx * dx + dy * dy;
            if d2 < step * step {
                return;
            }
            if d2 > 35.0 * 35.0 {
                break_before = 1;
            }
        }
        let pt = TrailPoint {
            wx,
            wy,
            break_before,
            _pad: [0; 3],
        };
        if self.len < MAX_TRAIL_POINTS {
            let idx = (self.head + self.len) % MAX_TRAIL_POINTS;
            self.pts[idx] = pt;
            self.len += 1;
        } else {
            self.pts[self.head] = pt;
            self.head = (self.head + 1) % MAX_TRAIL_POINTS;
        }
    }

    /// Copy points oldest-to-newest into `out`, returning the number written.
    pub fn copy_out(&self, out: &mut [TrailPoint]) -> usize {
        let n = self.len.min(out.len());
        let skip = self.len - n;
        for i in 0..n {
            let idx = (self.head + skip + i) % MAX_TRAIL_POINTS;
            out[i] = self.pts[idx];
        }
        n
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
}

impl Default for TrailRing {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::f32::consts::FRAC_PI_2;

    #[test]
    fn world_screen_roundtrip_north_up_and_rotated() {
        for &rot in &[0.0f32, FRAC_PI_2, -FRAC_PI_2, 1.2345, -2.71] {
            let xf = MapTransform::new(45.0, 62.5, 400.0, 300.0, 4.5, rot);
            for &(wx, wy) in &[(45.0, 62.5), (10.0, 20.0), (120.0, 5.5), (0.0, 160.0)] {
                let (sx, sy) = xf.world_to_screen(wx, wy);
                let (rx, ry) = xf.screen_to_world(sx, sy);
                assert!((rx - wx).abs() < 1e-3, "rot={rot} wx={wx} rx={rx}");
                assert!((ry - wy).abs() < 1e-3, "rot={rot} wy={wy} ry={ry}");
            }
        }
    }

    #[test]
    fn rotated_map_places_east_up_when_rot_minus_90() {
        // Camera looking East (+X) uses rot = -90 deg: East maps to Up (screen -Y), North maps to Left (-X).
        let xf = MapTransform::new(50.0, 50.0, 200.0, 200.0, 2.0, -FRAC_PI_2);
        let (ex, ey) = xf.world_to_screen(60.0, 50.0);
        assert!((ex - 200.0).abs() < 1e-3 && (ey - 180.0).abs() < 1e-3);
        let (nx, ny) = xf.world_to_screen(50.0, 60.0);
        assert!((nx - 180.0).abs() < 1e-3 && (ny - 200.0).abs() < 1e-3);
    }

    #[test]
    fn tile_uvs_cover_all_four_orientations_bijectively() {
        for ori in 0..4u8 {
            let uv = tile_uvs(ori);
            let pts = [(uv.u0, uv.v0), (uv.u1, uv.v1), (uv.u2, uv.v2), (uv.u3, uv.v3)];
            // Each orientation visits all 4 unit-square corners exactly once.
            for expected in [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)] {
                assert!(pts.contains(&expected), "ori {ori} missing {expected:?}");
            }
        }
        // ori=1 (90 CCW) maps world TL (0,10) -> (1,1) and TR (10,10) -> (1,0).
        let uv1 = tile_uvs(1);
        assert_eq!((uv1.u0, uv1.v0, uv1.u1, uv1.v1), (1.0, 1.0, 1.0, 0.0));
    }

    #[test]
    fn initial_area_enter_does_not_animate_existing_explored_tiles() {
        let mut anim = ExploreAnimator::new();
        let bits = [1u8; 16];
        let gained = anim.sync(100, 4, 4, &bits, 20.0, 20.0, 10.0, AnimStyle::Wave);
        assert_eq!(gained, 0);
        let mut vis = [TileVisual::default(); 16];
        let mut rings = [WaveRing::default(); 4];
        let (active, ring_n) = anim.sample(10.0, AnimStyle::Wave, &mut vis, &mut rings);
        assert_eq!(active, 0);
        assert_eq!(ring_n, 0);
        assert!(vis.iter().all(|v| v.visible == 1 && (v.alpha - 1.0).abs() < 1e-5));
    }

    #[test]
    fn single_tile_discovery_blooms_and_settles() {
        let mut anim = ExploreAnimator::new();
        let mut bits = [0u8; 16];
        anim.sync(42, 4, 4, &bits, 5.0, 5.0, 1.0, AnimStyle::Wave);

        bits[5] = 1;
        let gained = anim.sync(42, 4, 4, &bits, 15.0, 15.0, 2.0, AnimStyle::Wave);
        assert_eq!(gained, 1);

        let mut vis = [TileVisual::default(); 16];
        let mut rings = [WaveRing::default(); 4];
        let (active_mid, ring_n) = anim.sample(2.14, AnimStyle::Wave, &mut vis, &mut rings);
        assert_eq!(active_mid, 1);
        assert_eq!(ring_n, 0); // single tile does not emit a mass wave ring
        assert!(vis[5].visible == 1 && vis[5].alpha > 0.1 && vis[5].alpha < 1.0 && vis[5].glow > 0.05);

        let (active_end, _) = anim.sample(3.0, AnimStyle::Wave, &mut vis, &mut rings);
        assert_eq!(active_end, 0);
        assert_eq!(vis[5].visible, 1);
        assert!((vis[5].alpha - 1.0).abs() < 1e-5);
        assert!((vis[5].glow).abs() < 1e-5);
    }

    #[test]
    fn mass_discovery_creates_radial_wavefront_and_ring() {
        let mut anim = ExploreAnimator::new();
        let mut bits = [0u8; 64]; // 8x8 area
        anim.sync(77, 8, 8, &bits, 5.0, 5.0, 10.0, AnimStyle::Wave);

        // Explore the entire 8x8 area at once (ExploreAreaForPlayer).
        bits.fill(1);
        let gained = anim.sync(77, 8, 8, &bits, 5.0, 5.0, 11.0, AnimStyle::Wave);
        assert_eq!(gained, 64);

        let mut vis = [TileVisual::default(); 64];
        let mut rings = [WaveRing::default(); 4];

        // Shortly after start: near corner (0,0) is already revealing while far corner (7,7) awaits the wave.
        let (active_early, ring_n) = anim.sample(11.15, AnimStyle::Wave, &mut vis, &mut rings);
        assert!(active_early > 0);
        assert_eq!(ring_n, 1);
        assert!(rings[0].radius_m > 0.0 && rings[0].alpha > 0.0);
        assert_eq!(vis[0].visible, 1);
        assert_eq!(vis[63].visible, 0);

        // After full sweep + tile bloom: everything settled cleanly at alpha=1, no active rings.
        let (active_done, ring_done) = anim.sample(14.0, AnimStyle::Wave, &mut vis, &mut rings);
        assert_eq!(active_done, 0);
        assert_eq!(ring_done, 0);
        assert!(vis.iter().all(|v| v.visible == 1 && (v.alpha - 1.0).abs() < 1e-5));
    }

    #[test]
    fn fog_out_fades_back_to_hidden() {
        let mut anim = ExploreAnimator::new();
        let mut bits = [1u8; 16];
        anim.sync(5, 4, 4, &bits, 10.0, 10.0, 1.0, AnimStyle::Wave);
        bits[3] = 0;
        anim.sync(5, 4, 4, &bits, 10.0, 10.0, 2.0, AnimStyle::Wave);

        let mut vis = [TileVisual::default(); 16];
        let mut rings = [WaveRing::default(); 4];
        let (a_mid, _) = anim.sample(2.15, AnimStyle::Wave, &mut vis, &mut rings);
        assert_eq!(a_mid, 1);
        assert!(vis[3].visible == 1 && vis[3].alpha > 0.0 && vis[3].alpha < 1.0);

        let (a_end, _) = anim.sample(3.0, AnimStyle::Wave, &mut vis, &mut rings);
        assert_eq!(a_end, 0);
        assert_eq!(vis[3].visible, 0);
    }

    #[test]
    fn edge_indicators_clamp_circle_and_square_accurately() {
        let inside = project_edge_indicator(110.0, 100.0, 100.0, 100.0, 50.0, 50.0, true, 6.0);
        assert_eq!(inside.clamped, 0);

        let circ = project_edge_indicator(300.0, 100.0, 100.0, 100.0, 50.0, 50.0, true, 6.0);
        assert_eq!(circ.clamped, 1);
        assert!((circ.x - 144.0).abs() < 1e-3 && (circ.y - 100.0).abs() < 1e-3);

        let sq = project_edge_indicator(300.0, 200.0, 100.0, 100.0, 50.0, 50.0, false, 6.0);
        assert_eq!(sq.clamped, 1);
        assert!((sq.x - 144.0).abs() < 1e-3 && (sq.y - 122.0).abs() < 1e-3);
    }

    #[test]
    fn trail_ring_dedups_breaks_on_teleport_and_wraps() {
        let mut tr = TrailRing::new();
        tr.push(1, 0.0, 0.0, 2.5);
        tr.push(1, 1.0, 0.0, 2.5); // too close
        assert_eq!(tr.len(), 1);
        tr.push(1, 5.0, 0.0, 2.5);
        assert_eq!(tr.len(), 2);
        tr.push(1, 80.0, 0.0, 2.5); // teleport > 35m
        let mut out = [TrailPoint::default(); 8];
        let n = tr.copy_out(&mut out);
        assert_eq!(n, 3);
        assert_eq!(out[2].break_before, 1);

        // Area switch clears trail
        tr.push(2, 10.0, 10.0, 2.5);
        assert_eq!(tr.len(), 1);

        // Ring buffer wraps cleanly at MAX_TRAIL_POINTS
        for k in 1..=(MAX_TRAIL_POINTS + 20) {
            tr.push(2, 10.0 + k as f32 * 3.0, 10.0, 2.5);
        }
        assert_eq!(tr.len(), MAX_TRAIL_POINTS);
        let mut big = [TrailPoint::default(); MAX_TRAIL_POINTS];
        assert_eq!(tr.copy_out(&mut big), MAX_TRAIL_POINTS);
        assert!(big[MAX_TRAIL_POINTS - 1].wx > big[0].wx);
    }

    #[test]
    fn minimap_outer_margins_cover_circle_rim_controls_and_leave_label_side_flush() {
        for &scale in &[1.0f32, 1.25, 1.5] {
            for &design_size in &[140.0f32, 210.0, 360.0] {
                let size = design_size * scale;
                let outer_r = size * 0.5;
                let inner_r = max_f32(20.0, outer_r - 6.0 * scale);
                let compass_ring_r = inner_r + 3.0 * scale;
                let orbit = outer_r - 1.0 * scale;
                let br = 10.5 * scale;
                let pill_span = 25.0 * scale;

                // Circle with label below: top and sides reserve clearance, bottom stays flush with info pill.
                let below = minimap_outer_margins(size, scale, true, false, false);
                assert_eq!(below.bottom, 0.0);
                assert!(below.top >= compass_ring_r + 7.8 * scale + 1.0 - outer_r - 1e-4);
                assert_eq!(below.left, below.right);
                for &deg in &CIRCLE_MICRO_DEGS {
                    let rad = deg * core::f32::consts::PI / 180.0;
                    let dx = cos_f32(rad) * orbit;
                    let dy = sin_f32(rad) * orbit;
                    assert!(outer_r + dx + br <= size + below.right + 1e-4);
                    assert!(outer_r + dx - br >= -below.left - 1e-4);
                    assert!(outer_r + dy - br >= -below.top - 1e-4);
                    assert!(outer_r + dy + br <= size + pill_span + below.bottom + 1e-4);
                }

                // Circle with label above: top stays flush with info pill, bottom reserves compass clearance.
                let above = minimap_outer_margins(size, scale, true, true, false);
                assert_eq!(above.top, 0.0);
                assert_eq!(above.bottom, below.top);
                assert_eq!(above.left, below.left);
                assert_eq!(above.right, below.right);
            }
        }
    }

    #[test]
    fn minimap_outer_margins_handle_square_modes_and_invalid_inputs() {
        // Square North-Up with label below: only top N badge protrudes.
        let sq_below = minimap_outer_margins(210.0, 1.0, false, false, false);
        assert_eq!(sq_below, MinimapMargins { left: 0.0, top: 7.0, right: 0.0, bottom: 0.0 });

        // Square North-Up with label above: pill sits above the square, covering top N badge.
        let sq_above = minimap_outer_margins(210.0, 1.0, false, true, false);
        assert_eq!(sq_above, MinimapMargins::default());

        // Square rotating: N badge can orbit sides and the non-pill vertical edge.
        let sq_rot_below = minimap_outer_margins(210.0, 1.0, false, false, true);
        assert_eq!(sq_rot_below, MinimapMargins { left: 7.0, top: 7.0, right: 7.0, bottom: 0.0 });
        let sq_rot_above = minimap_outer_margins(210.0, 1.0, false, true, true);
        assert_eq!(sq_rot_above, MinimapMargins { left: 7.0, top: 0.0, right: 7.0, bottom: 7.0 });

        // Non-positive or non-finite inputs return zero margins safely.
        assert_eq!(minimap_outer_margins(0.0, 1.0, true, false, false), MinimapMargins::default());
        assert_eq!(minimap_outer_margins(210.0, 0.0, true, false, false), MinimapMargins::default());
        assert_eq!(minimap_outer_margins(f32::NAN, 1.0, true, false, false), MinimapMargins::default());
    }

    /// A 200 px minimap at 2 px/m with a 10 px inset: 45 m from its middle to where the area may end.
    fn view_input(player: (f32, f32), area: (f32, f32)) -> MinimapViewInput {
        MinimapViewInput {
            player_wx: player.0,
            player_wy: player.1,
            area_w: area.0,
            area_h: area.1,
            half_w: 100.0,
            half_h: 100.0,
            inset: 10.0,
            px_per_meter: 2.0,
            max_px_per_meter: 8.0,
            ..MinimapViewInput::default()
        }
    }

    fn assert_view(v: MinimapView, wx: f32, wy: f32, ppm: f32) {
        assert!(
            (v.center_wx - wx).abs() < 1e-2 && (v.center_wy - wy).abs() < 1e-2 && (v.px_per_meter - ppm).abs() < 1e-3,
            "expected ({wx}, {wy}) at {ppm}, got {v:?}"
        );
    }

    #[test]
    fn minimap_area_view_follows_the_player_and_stops_at_each_edge() {
        let area = (320.0, 160.0);
        assert_view(minimap_area_view(&view_input((150.0, 80.0), area)), 150.0, 80.0, 2.0);
        assert_view(minimap_area_view(&view_input((3.0, 80.0), area)), 45.0, 80.0, 2.0);
        assert_view(minimap_area_view(&view_input((318.0, 158.0), area)), 275.0, 115.0, 2.0);
    }

    #[test]
    fn minimap_area_view_centers_the_axis_that_fits() {
        // 320 x 40 m: the short axis is centered wherever the player stands, the long one still scrolls.
        assert_view(minimap_area_view(&view_input((150.0, 2.0), (320.0, 40.0))), 150.0, 20.0, 2.0);
    }

    #[test]
    fn minimap_area_view_never_zooms_out_past_the_whole_area() {
        // 40 m in 180 px is 4.5 px/m; a 10 m area stops at the closest zoom instead of 18 px/m.
        assert_view(minimap_area_view(&view_input((1.0, 39.0), (40.0, 40.0))), 20.0, 20.0, 4.5);
        assert_view(minimap_area_view(&view_input((1.0, 9.0), (10.0, 10.0))), 5.0, 5.0, 8.0);
        // The largest area, zoomed all the way out: 320 m in 180 px.
        let mut far = view_input((10.0, 300.0), (320.0, 320.0));
        far.px_per_meter = 0.25;
        assert_view(minimap_area_view(&far), 160.0, 160.0, 0.5625);
        // A circle fits the 500 m diagonal of 300 x 400 m.
        let mut round = view_input((1.0, 1.0), (300.0, 400.0));
        round.px_per_meter = 0.25;
        round.is_circle = 1;
        assert_view(minimap_area_view(&round), 150.0, 200.0, 0.36);
    }

    #[test]
    fn minimap_area_view_keeps_a_player_in_the_corner_on_the_map() {
        // The view holds at 45 m from both edges, 63.6 m from the corner; a circle reaches 45 m.
        let mut round = view_input((0.0, 0.0), (320.0, 320.0));
        round.is_circle = 1;
        assert_view(minimap_area_view(&round), 31.82, 31.82, 2.0);

        for is_circle in [0u8, 1] {
            for step in 0..24 {
                let rot = step as f32 * core::f32::consts::PI / 12.0;
                for player in [(0.0, 0.0), (320.0, 0.0), (0.0, 200.0), (320.0, 200.0), (160.0, 0.0), (90.0, 70.0)] {
                    let mut turned = view_input(player, (320.0, 200.0));
                    turned.is_circle = is_circle;
                    turned.rotates = 1;
                    turned.rot_rad = rot;
                    let v = minimap_area_view(&turned);
                    let xf = MapTransform::new(v.center_wx, v.center_wy, 0.0, 0.0, v.px_per_meter, rot);
                    let (sx, sy) = xf.world_to_screen(player.0, player.1);
                    let inside = if is_circle == 1 {
                        sx * sx + sy * sy <= 90.1 * 90.1
                    } else {
                        sx.abs() <= 90.1 && sy.abs() <= 90.1
                    };
                    assert!(inside, "player {player:?} at ({sx}, {sy}), circle {is_circle}, rot {rot}");
                }
            }
        }
    }

    #[test]
    fn minimap_area_view_holds_its_zoom_while_the_camera_turns() {
        for step in 0..24 {
            let mut turned = view_input((5.0, 5.0), (30.0, 40.0));
            turned.rotates = 1;
            turned.rot_rad = step as f32 * core::f32::consts::PI / 12.0;
            // The 50 m diagonal in 180 px.
            assert_view(minimap_area_view(&turned), 15.0, 20.0, 3.6);
        }
    }

    #[test]
    fn minimap_area_view_without_an_area_is_centered_on_the_player() {
        assert_view(minimap_area_view(&view_input((12.0, 34.0), (0.0, 160.0))), 12.0, 34.0, 2.0);
        assert_view(minimap_area_view(&view_input((12.0, 34.0), (f32::NAN, 160.0))), 12.0, 34.0, 2.0);
    }

    #[test]
    fn minimap_pill_layout_centers_solo_title_and_left_aligns_with_right_readout() {
        // Solo title (no coords, no clock): centered symmetrically inside pill [4, 206].
        let solo = minimap_pill_layout(4.0, 206.0, 1.0, false, true, 100.0, 0.0);
        assert_eq!(solo.draw_name, 1);
        assert_eq!(solo.draw_right, 0);
        assert!((solo.name_x - 55.0).abs() < 1e-4, "expected centered x=55, got {}", solo.name_x);
        assert!((solo.name_clip_x - 200.0).abs() < 1e-4);

        // Hovering with resize grip on left keeps centered title stationary when it already clears the grip.
        let hovered_clear = minimap_pill_layout(4.0, 206.0, 1.0, true, true, 100.0, 0.0);
        assert_eq!(hovered_clear.draw_name, 1);
        assert!((hovered_clear.name_x - 55.0).abs() < 1e-4);

        // Hovering with resize grip nudges a wide solo title just enough to clear the grip without overflowing.
        let hovered_nudge_left = minimap_pill_layout(4.0, 206.0, 1.0, true, true, 165.0, 0.0);
        assert_eq!(hovered_nudge_left.draw_name, 1);
        assert!((hovered_nudge_left.name_x - 24.0).abs() < 1e-4);
        assert!(hovered_nudge_left.name_x + 165.0 <= hovered_nudge_left.name_clip_x + 1e-4);

        let hovered_nudge_right = minimap_pill_layout(4.0, 206.0, 1.0, true, false, 165.0, 0.0);
        assert_eq!(hovered_nudge_right.draw_name, 1);
        assert!((hovered_nudge_right.name_x - 21.0).abs() < 1e-4);
        assert!((hovered_nudge_right.name_x + 165.0 - hovered_nudge_right.name_clip_x).abs() < 1e-4);

        // Oversized solo title falls back to left-aligned clipping at the right edge.
        let overflow = minimap_pill_layout(4.0, 206.0, 1.0, false, true, 240.0, 0.0);
        assert_eq!(overflow.draw_name, 1);
        assert!((overflow.name_x - 10.0).abs() < 1e-4);
        assert!((overflow.name_clip_x - 200.0).abs() < 1e-4);

        // With coords/clock present and fitting: title stays left-aligned, right readout right-aligned.
        let paired = minimap_pill_layout(4.0, 206.0, 1.0, false, true, 80.0, 50.0);
        assert_eq!(paired.draw_name, 1);
        assert_eq!(paired.draw_right, 1);
        assert!((paired.name_x - 10.0).abs() < 1e-4);
        assert!((paired.name_clip_x - 144.0).abs() < 1e-4);
        assert!((paired.right_x - 150.0).abs() < 1e-4);
        assert!((paired.right_clip_x - 202.0).abs() < 1e-4);

        // If right text is too wide to fit alongside the title, right text drops and title centers.
        let right_dropped = minimap_pill_layout(4.0, 140.0, 1.0, false, true, 60.0, 120.0);
        assert_eq!(right_dropped.draw_right, 0);
        assert_eq!(right_dropped.draw_name, 1);
        assert!((right_dropped.name_x - 42.0).abs() < 1e-4);

        // Invalid pill bounds return empty layout safely.
        assert_eq!(minimap_pill_layout(100.0, 100.0, 1.0, false, true, 50.0, 0.0), MinimapPillLayout::default());
        assert_eq!(minimap_pill_layout(0.0, 200.0, 0.0, false, true, 50.0, 0.0), MinimapPillLayout::default());
        assert_eq!(minimap_pill_layout(f32::NAN, 200.0, 1.0, false, true, 50.0, 0.0), MinimapPillLayout::default());
    }
}
