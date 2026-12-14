//! Ground Mist (`Alloy/Mist/GroundMist`, `GroundMist.Air`): Verus-verified grid cell/fine
//! indexing, dirty-box clamping & expansion, shift-source bounds, emitter budget, visual-triangle
//! span overflow guard, air substep clamping, stamp wraparound, and NaN-safe simulation kernels.

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

use crate::math::{
    abs_f32, ceil_f32, clamp_f32, exp_f32, floor_f32, max_f32, min_f32, sin_f32, sqrt_f32,
};

use super::dangly::v3_finite;
use super::types::*;

// ===========================================================================
// GroundMist (Verus-verified grid indexing, dirty bounds, capacities)
// ===========================================================================

/// Construct an empty `MistBox` (`[256..-1, 256..-1]`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(b =>
    ensures
        spec_mist_box_empty(b),
        spec_mist_box_valid(b),
))]
pub const fn mist_empty_box() -> MistBox {
    MistBox {
        x0: MIST_SIDE,
        x1: -1,
        y0: MIST_SIDE,
        y1: -1,
    }
}

/// True iff `b` covers no cells (`x0 > x1 || y0 > y1`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> spec_mist_box_empty(*b),
))]
pub const fn mist_box_is_empty(b: &MistBox) -> bool {
    b.x0 > b.x1 || b.y0 > b.y1
}

/// Clamp raw `i64` grid bounds against `clip` and `[0, MIST_SIDE - 1]`, guaranteeing a valid `MistBox`.
/// Eliminates all signed 32-bit overflow bugs in `GroundMist.Place`/`HasFloorInDisc`/`Step`/`Raster`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        spec_mist_box_valid(*clip),
    ensures
        spec_mist_box_valid(r),
        spec_mist_box_empty(*clip) ==> spec_mist_box_empty(r),
        !spec_mist_box_empty(r) ==> (
            r.x0 >= clip.x0 && r.x1 <= clip.x1 && r.y0 >= clip.y0 && r.y1 <= clip.y1
        ),
))]
pub const fn mist_box_clamp(x0: i64, x1: i64, y0: i64, y1: i64, clip: &MistBox) -> MistBox {
    if clip.x0 > clip.x1 || clip.y0 > clip.y1 || x0 > x1 || y0 > y1 {
        return mist_empty_box();
    }
    let cx0 = clip.x0 as i64;
    let cx1 = clip.x1 as i64;
    let cy0 = clip.y0 as i64;
    let cy1 = clip.y1 as i64;
    let nx0 = if x0 > cx0 { x0 } else { cx0 };
    let nx1 = if x1 < cx1 { x1 } else { cx1 };
    let ny0 = if y0 > cy0 { y0 } else { cy0 };
    let ny1 = if y1 < cy1 { y1 } else { cy1 };
    if nx0 > nx1 || ny0 > ny1 {
        mist_empty_box()
    } else {
        MistBox {
            x0: nx0 as i32,
            x1: nx1 as i32,
            y0: ny0 as i32,
            y1: ny1 as i32,
        }
    }
}

/// Expand valid `dst` to include valid `add`, preserving the `spec_mist_box_valid` invariant.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    requires
        spec_mist_box_valid(*old(dst)),
        spec_mist_box_valid(*add),
    ensures
        spec_mist_box_valid(*final(dst)),
        spec_mist_box_empty(*add) ==> *final(dst) == *old(dst),
        (!spec_mist_box_empty(*add) && spec_mist_box_empty(*old(dst))) ==> *final(dst) == *add,
        (!spec_mist_box_empty(*add) && !spec_mist_box_empty(*old(dst))) ==> (
            !spec_mist_box_empty(*final(dst))
                && final(dst).x0 <= old(dst).x0 && final(dst).x0 <= add.x0
                && final(dst).x1 >= old(dst).x1 && final(dst).x1 >= add.x1
                && final(dst).y0 <= old(dst).y0 && final(dst).y0 <= add.y0
                && final(dst).y1 >= old(dst).y1 && final(dst).y1 >= add.y1
        ),
))]
pub fn mist_box_expand(dst: &mut MistBox, add: &MistBox) {
    if add.x0 > add.x1 || add.y0 > add.y1 {
        return;
    }
    if dst.x0 > dst.x1 || dst.y0 > dst.y1 {
        *dst = *add;
        return;
    }
    if add.x0 < dst.x0 {
        dst.x0 = add.x0;
    }
    if add.x1 > dst.x1 {
        dst.x1 = add.x1;
    }
    if add.y0 < dst.y0 {
        dst.y0 = add.y0;
    }
    if add.y1 > dst.y1 {
        dst.y1 = add.y1;
    }
}

/// Map floored world coordinates `(wx, wy)` relative to field corner `(ox, oy)` into a checked
/// column coordinate and linear index (`0..65536`). Overflow-free for all `i64` inputs.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.valid == 0u8 || r.valid == 1u8,
        r.valid == 0u8 ==> r.index == -1,
        r.valid == 1u8 ==> (
            0 <= r.x && r.x < MIST_SIDE
                && 0 <= r.y && r.y < MIST_SIDE
                && r.index == r.y * MIST_SIDE + r.x
                && 0 <= r.index && (r.index as usize) < MIST_CELLS
        ),
))]
pub const fn mist_cell_index(wx: i64, wy: i64, ox: i32, oy: i32) -> MistCellCoord {
    let ox64 = ox as i64;
    let oy64 = oy as i64;
    if wx < ox64 || wy < oy64 {
        return MistCellCoord {
            valid: 0,
            _pad: [0; 3],
            x: 0,
            y: 0,
            index: -1,
        };
    }
    // Since wx >= ox64 and ox64 >= i32::MIN, check upper bound before subtraction to avoid i64 overflow.
    if wx > ox64 + (MIST_SIDE as i64 - 1) || wy > oy64 + (MIST_SIDE as i64 - 1) {
        return MistCellCoord {
            valid: 0,
            _pad: [0; 3],
            x: 0,
            y: 0,
            index: -1,
        };
    }
    let lx = (wx - ox64) as i32;
    let ly = (wy - oy64) as i32;
    MistCellCoord {
        valid: 1,
        _pad: [0; 3],
        x: lx,
        y: ly,
        index: ly * MIST_SIDE + lx,
    }
}

/// Checked half-metre fine-grid cell index (`0..262144`), or `-1` when outside `[0, 512)^2`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(idx =>
    ensures
        idx == -1 || (0 <= idx && (idx as usize) < MIST_FINE_CELLS),
        (0 <= fx && fx < MIST_FINE_SIDE as i64 && 0 <= fy && fy < MIST_FINE_SIDE as i64)
            <==> idx >= 0,
))]
pub const fn mist_fine_index(fx: i64, fy: i64) -> i32 {
    if fx < 0 || fx >= MIST_FINE_SIDE as i64 || fy < 0 || fy >= MIST_FINE_SIDE as i64 {
        -1
    } else {
        (fy as i32) * MIST_FINE_SIDE + (fx as i32)
    }
}

/// Checked source cell index when shifting the mist field by `(dx, dy)` in `GroundMist.Follow`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(idx =>
    requires
        x < MIST_SIDE_USIZE,
        y < MIST_SIDE_USIZE,
    ensures
        idx == -1 || (0 <= idx && (idx as usize) < MIST_CELLS),
))]
pub const fn mist_shift_source_index(x: usize, y: usize, dx: i64, dy: i64) -> i32 {
    let x64 = x as i64;
    let y64 = y as i64;
    if dx < -x64 || dx > (MIST_SIDE as i64 - 1) - x64 {
        return -1;
    }
    if dy < -y64 || dy > (MIST_SIDE as i64 - 1) - y64 {
        return -1;
    }
    let px = (x64 + dx) as i32;
    let py = (y64 + dy) as i32;
    py * MIST_SIDE + px
}

/// True iff the mist emitter source budget has room (`current < MIST_MAX_SOURCES`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        ok <==> current < MIST_MAX_SOURCES,
))]
pub const fn mist_can_add_source(current: usize) -> bool {
    current < MIST_MAX_SOURCES
}

/// Overflow-safe visual-triangle world-span guard (`GroundMist.BakeVisualTri`).
/// Fixes signed 32-bit `wx1 - wx0` overflow when a malformed/sky mesh spans extreme coordinates.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        ok <==> (wx0 <= wx1 && wy0 <= wy1
            && wx0 >= i32::MIN as i64 && wx1 <= i32::MAX as i64
            && wy0 >= i32::MIN as i64 && wy1 <= i32::MAX as i64
            && (wx1 - wx0) <= MIST_VIS_MAX_TRI_SPAN
            && (wy1 - wy0) <= MIST_VIS_MAX_TRI_SPAN),
))]
pub const fn mist_vis_tri_span_ok(wx0: i64, wx1: i64, wy0: i64, wy1: i64) -> bool {
    if wx0 > wx1 || wy0 > wy1 {
        return false;
    }
    if wx0 < i32::MIN as i64 || wx1 > i32::MAX as i64 || wy0 < i32::MIN as i64 || wy1 > i32::MAX as i64 {
        return false;
    }
    (wx1 - wx0) <= MIST_VIS_MAX_TRI_SPAN && (wy1 - wy0) <= MIST_VIS_MAX_TRI_SPAN
}

/// Pack world cell `(wx, wy)` into its 16x16 m visual chunk key and local index (`0..256`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.local_index < 256u32,
))]
pub fn mist_vis_chunk_addr(wx: i32, wy: i32) -> MistVisChunkAddr {
    let cx = wx >> 4;
    let cy = wy >> 4;
    let lx_raw = wx & 15;
    let ly_raw = wy & 15;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(0 <= lx_raw && lx_raw < 16) by(bit_vector)
            requires lx_raw == (wx & 15i32);
        assert(0 <= ly_raw && ly_raw < 16) by(bit_vector)
            requires ly_raw == (wy & 15i32);
    }
    let lx = lx_raw as u32;
    let ly = ly_raw as u32;
    let local_index = ly * 16 + lx;
    let key = (((cx as u32 as u64) << 32) | (cy as u32 as u64)) as i64;
    MistVisChunkAddr {
        key,
        local_index,
        _pad: 0,
    }
}

/// Clamp `GroundMist.Air` substep count into `1..=MIST_AIR_MAX_SUBSTEPS (200)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        1 <= r && r <= MIST_AIR_MAX_SUBSTEPS,
        raw_steps <= 1 ==> r == 1,
        raw_steps >= MIST_AIR_MAX_SUBSTEPS as i32 ==> r == MIST_AIR_MAX_SUBSTEPS,
))]
pub const fn mist_air_substeps(raw_steps: i32) -> usize {
    if raw_steps <= 1 {
        1
    } else if raw_steps >= MIST_AIR_MAX_SUBSTEPS as i32 {
        MIST_AIR_MAX_SUBSTEPS
    } else {
        raw_steps as usize
    }
}

/// Advance a BFS mark stamp safely without overflowing `i32::MAX`.
/// Returns `(next_stamp, need_clear_marks)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        1 <= r.0 && r.0 < i32::MAX,
        (stamp <= 0 || stamp >= i32::MAX - 1) ==> (r.0 == 1 && r.1),
        (stamp > 0 && stamp < i32::MAX - 1) ==> (r.0 == stamp + 1 && !r.1),
))]
pub const fn mist_next_stamp(stamp: i32) -> (i32, bool) {
    if stamp <= 0 || stamp >= i32::MAX - 1 {
        (1, true)
    } else {
        (stamp + 1, false)
    }
}

// ===========================================================================
// GroundMist Float Kernels (External to Verus)
// ===========================================================================

/// Field corner along one axis for feet position (`GroundMist.CornerFor`), safe on NaN/Inf/huge coords.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn mist_corner_for(feet: f32) -> i32 {
    if !feet.is_finite() {
        return -(MIST_SIDE / 2);
    }
    let snapped = floor_f32(feet / (MIST_SNAP as f32));
    // Guard against i32 overflow for huge coordinates.
    let lo = -100_000_000.0f32;
    let hi = 100_000_000.0f32;
    let s = clamp_f32(snapped, lo, hi) as i32;
    s * MIST_SNAP - (MIST_SIDE / 2)
}

/// Column index for world `(x, y)` or `-1` when unlaid/out-of-bounds/non-finite (`GroundMist.Column`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn mist_column_f32(laid: bool, ox: i32, oy: i32, x: f32, y: f32) -> i32 {
    if !laid || !x.is_finite() || !y.is_finite() {
        return -1;
    }
    let fx = floor_f32(x);
    let fy = floor_f32(y);
    if fx < (i32::MIN as f32) || fx > (i32::MAX as f32) || fy < (i32::MIN as f32) || fy > (i32::MAX as f32) {
        return -1;
    }
    mist_cell_index(fx as i64, fy as i64, ox, oy).index
}

/// Half-metre fine-grid cell index for world `(x, y)` or `-1` (`GroundMist.FineFloorAt`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn mist_fine_index_f32(laid: bool, ox: i32, oy: i32, x: f32, y: f32) -> i32 {
    if !laid || !x.is_finite() || !y.is_finite() {
        return -1;
    }
    let fx = floor_f32((x - (ox as f32)) * 2.0);
    let fy = floor_f32((y - (oy as f32)) * 2.0);
    if !fx.is_finite() || !fy.is_finite() || fx < 0.0 || fy < 0.0 || fx >= (MIST_FINE_SIDE as f32) || fy >= (MIST_FINE_SIDE as f32) {
        return -1;
    }
    mist_fine_index(fx as i64, fy as i64)
}

/// NaN-safe area fog depth (`GroundMist.AreaFog`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn mist_area_level(on: bool, amount: f32) -> f32 {
    if !on || !amount.is_finite() {
        0.0
    } else {
        clamp_f32(amount * MIST_DEPTH_PER_AMOUNT, 0.0, MIST_MAX_AREA)
    }
}

/// NaN-safe headroom floor selector (`GroundMist.Raise`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn mist_raise_floor(floor: &mut f32, z: f32, top: f32, surface: bool) -> bool {
    if !z.is_finite() || !top.is_finite() {
        return false;
    }
    if surface {
        if floor.is_nan() {
            return false;
        }
        if *floor <= top && z > top {
            return false;
        }
        if z <= *floor {
            return false;
        }
        *floor = z;
        return true;
    }
    if floor.is_nan() {
        *floor = z;
        return true;
    }
    let was_under = *floor <= top;
    let now_under = z <= top;
    if was_under && !now_under {
        return false;
    }
    if !was_under && now_under {
        *floor = z;
        return true;
    }
    if if was_under { z <= *floor } else { z >= *floor } {
        return false;
    }
    *floor = z;
    true
}

/// Compute face slope `(gx, gy)` and check against walkmesh/water slope limit (`GroundMist.TrySlope`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn mist_try_slope(a: Vec3F, b: Vec3F, c: Vec3F, inv: f32, water: bool) -> Option<Vec2F> {
    if !v3_finite(a) || !v3_finite(b) || !v3_finite(c) || !inv.is_finite() {
        return None;
    }
    let sx = ((b.z - a.z) * (c.y - a.y) - (c.z - a.z) * (b.y - a.y)) * inv;
    let sy = ((c.z - a.z) * (b.x - a.x) - (b.z - a.z) * (c.x - a.x)) * inv;
    let sq = sx * sx + sy * sy;
    let max_sq = if water { MIST_WATER_MAX_SLOPE_SQ } else { MIST_MAX_SLOPE * MIST_MAX_SLOPE };
    if sq.is_finite() && sq <= max_sq {
        Some(Vec2F { x: sx, y: sy })
    } else {
        None
    }
}

/// Haul speed past grip threshold (`GroundMist.Hauls`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
pub fn mist_hauls(v: f32) -> f32 {
    if !v.is_finite() {
        0.0
    } else if v > MIST_GRIP {
        v - MIST_GRIP
    } else if v < -MIST_GRIP {
        v + MIST_GRIP
    } else {
        0.0
    }
}

/// Walker trailing eddy velocity (`GroundMist.Eddy`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
pub fn mist_eddy(rel: Vec2F, sign: f32) -> Vec2F {
    if !rel.x.is_finite() || !rel.y.is_finite() || !sign.is_finite() {
        return Vec2F { x: 0.0, y: 0.0 };
    }
    let k = sign * MIST_SWIRL * 2.0 * MIST_SWIRL_CORE / (rel.x * rel.x + rel.y * rel.y + MIST_SWIRL_CORE * MIST_SWIRL_CORE);
    Vec2F { x: -rel.y * k, y: rel.x * k }
}

/// Deterministic blast lobe phases seeded by world position (`GroundMist.Lobes`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn mist_lobes_phases(at: Vec3F) -> [f32; 3] {
    let x = if at.x.is_finite() { clamp_f32(floor_f32(at.x * 4.0), -1e9, 1e9) as i32 as u32 } else { 0u32 };
    let y = if at.y.is_finite() { clamp_f32(floor_f32(at.y * 4.0), -1e9, 1e9) as i32 as u32 } else { 0u32 };
    let mut h = x.wrapping_mul(73_856_093) ^ y.wrapping_mul(19_349_663) ^ 0x9E37_79B9;
    h ^= h >> 13;
    h = h.wrapping_mul(0x5bd1_e995);
    h ^= h >> 15;
    let tau = core::f32::consts::TAU;
    [
        ((h & 0x3FF) as f32) / 1024.0 * tau,
        (((h >> 10) & 0x3FF) as f32) / 1024.0 * tau,
        (((h >> 20) & 0x3FF) as f32) / 1024.0 * tau,
    ]
}

/// Evaluate blast lobe unevenness in `[-1, 1]` (`Lobes.Of`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn mist_lobes_of(phases: [f32; 3], angle: f32) -> f32 {
    if !angle.is_finite() {
        return 0.0;
    }
    (sin_f32(3.0 * angle + phases[0])
        + 0.7 * sin_f32(5.0 * angle + phases[1])
        + 0.5 * sin_f32(2.0 * angle + phases[2]))
        / 2.2
}

/// Compute `GroundMist.Air` substep count from `dt` and `air_top` without int32 overflow.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn mist_air_substeps_f32(dt: f32, air_top: f32) -> usize {
    if !dt.is_finite() || dt <= 0.0 {
        return 1;
    }
    let top = if air_top.is_finite() && air_top > 0.0 { air_top } else { 0.0 };
    let raw = ceil_f32(max_f32(dt / MIST_AIR_STEP, top * dt / MIST_MAX_COURANT));
    let raw_i = if !raw.is_finite() || raw >= (MIST_AIR_MAX_SUBSTEPS as f32) {
        MIST_AIR_MAX_SUBSTEPS as i32
    } else if raw <= 1.0 {
        1
    } else {
        raw as i32
    };
    mist_air_substeps(raw_i)
}

/// One mass-conserving downhill flow step (`GroundMist.Flow`), bounds-checked & NaN-safe.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn mist_flow_step(
    depth: &[f32],
    floor: &[f32],
    link: &[u8],
    next: &mut [f32],
    mbox: MistBox,
    fbox: MistBox,
    flat: bool,
    dt: f32,
) -> MistStepOut {
    let empty_out = MistStepOut { sent: 0, _pad: [0; 3], next_box: mbox };
    if depth.len() < MIST_CELLS
        || floor.len() < MIST_CELLS
        || link.len() < MIST_CELLS
        || next.len() < MIST_CELLS
        || !dt.is_finite()
        || dt <= 0.0
    {
        return empty_out;
    }
    let full = MistBox { x0: 0, x1: MIST_SIDE - 1, y0: 0, y1: MIST_SIDE - 1 };
    let mb = mist_box_clamp(mbox.x0 as i64, mbox.x1 as i64, mbox.y0 as i64, mbox.y1 as i64, &full);
    let fb = mist_box_clamp(fbox.x0 as i64, fbox.x1 as i64, fbox.y0 as i64, fbox.y1 as i64, &full);
    if mist_box_is_empty(&mb) {
        return empty_out;
    }
    let rate = MIST_FLOW_RATE * dt;
    let mut sent = false;
    for y in (mb.y0 as usize)..=(mb.y1 as usize) {
        let row = y * MIST_SIDE_USIZE;
        for x in (mb.x0 as usize)..=(mb.x1 as usize) {
            let c = row + x;
            let d = depth[c];
            if !d.is_finite() || d <= 0.0 {
                continue;
            }
            let lk = link[c];
            if lk == 0 {
                next[c] += d;
                continue;
            }
            let f = if flat { 0.0 } else { floor[c] };
            let gain = min_f32(rate * d, MIST_MAX_SHARE);
            let d0 = if (lk & MIST_LINK_NEG_X) != 0 && x > 0 {
                (if flat { 0.0 } else { MIST_SLOPE_GAIN * (f - floor[c - 1]) }) + d - depth[c - 1]
            } else {
                0.0
            };
            let d1 = if (lk & MIST_LINK_POS_X) != 0 && x + 1 < MIST_SIDE_USIZE {
                (if flat { 0.0 } else { MIST_SLOPE_GAIN * (f - floor[c + 1]) }) + d - depth[c + 1]
            } else {
                0.0
            };
            let d2 = if (lk & MIST_LINK_NEG_Y) != 0 && y > 0 {
                (if flat { 0.0 } else { MIST_SLOPE_GAIN * (f - floor[c - MIST_SIDE_USIZE]) }) + d - depth[c - MIST_SIDE_USIZE]
            } else {
                0.0
            };
            let d3 = if (lk & MIST_LINK_POS_Y) != 0 && y + 1 < MIST_SIDE_USIZE {
                (if flat { 0.0 } else { MIST_SLOPE_GAIN * (f - floor[c + MIST_SIDE_USIZE]) }) + d - depth[c + MIST_SIDE_USIZE]
            } else {
                0.0
            };
            let s0 = if d0 > 0.0 { gain * d0 } else { 0.0 };
            let s1 = if d1 > 0.0 { gain * d1 } else { 0.0 };
            let s2 = if d2 > 0.0 { gain * d2 } else { 0.0 };
            let s3 = if d3 > 0.0 { gain * d3 } else { 0.0 };
            let send = s0 + s1 + s2 + s3;
            if !send.is_finite() || send <= 0.0 {
                next[c] += d;
                continue;
            }
            sent = true;
            let sc = if send > d { d / send } else { 1.0 };
            if send < d {
                next[c] += d - send;
            }
            if s0 > 0.0 {
                next[c - 1] += s0 * sc;
            }
            if s1 > 0.0 {
                next[c + 1] += s1 * sc;
            }
            if s2 > 0.0 {
                next[c - MIST_SIDE_USIZE] += s2 * sc;
            }
            if s3 > 0.0 {
                next[c + MIST_SIDE_USIZE] += s3 * sc;
            }
        }
    }
    let next_box = if sent {
        mist_box_clamp(
            (mb.x0 as i64) - 1,
            (mb.x1 as i64) + 1,
            (mb.y0 as i64) - 1,
            (mb.y1 as i64) + 1,
            &fb,
        )
    } else {
        mb
    };
    MistStepOut {
        sent: u8::from(sent),
        _pad: [0; 3],
        next_box,
    }
}

/// One wind-drift advection step (`GroundMist.Drift`), bounds-checked & NaN-safe.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn mist_drift_step(
    depth: &[f32],
    floor: &[f32],
    link: &[u8],
    next: &mut [f32],
    box_in: MistBox,
    area: f32,
    dt: f32,
    wind: Vec2F,
) -> bool {
    if depth.len() < MIST_CELLS
        || floor.len() < MIST_CELLS
        || link.len() < MIST_CELLS
        || next.len() < MIST_CELLS
        || !dt.is_finite()
        || dt <= 0.0
        || !wind.x.is_finite()
        || !wind.y.is_finite()
        || !area.is_finite()
    {
        return false;
    }
    let full = MistBox { x0: 0, x1: MIST_SIDE - 1, y0: 0, y1: MIST_SIDE - 1 };
    let b = mist_box_clamp(box_in.x0 as i64, box_in.x1 as i64, box_in.y0 as i64, box_in.y1 as i64, &full);
    if mist_box_is_empty(&b) {
        return false;
    }
    let fx = min_f32(abs_f32(wind.x) * dt, MIST_MAX_SHARE);
    let fy = min_f32(abs_f32(wind.y) * dt, MIST_MAX_SHARE);
    let sx: i32 = if wind.x < 0.0 { -1 } else { 1 };
    let sy: i32 = if wind.y < 0.0 { -1 } else { 1 };
    let mask_out_x = if sx > 0 { MIST_LINK_POS_X } else { MIST_LINK_NEG_X };
    let mask_in_x = if sx > 0 { MIST_LINK_NEG_X } else { MIST_LINK_POS_X };
    let mask_out_y = if sy > 0 { MIST_LINK_POS_Y } else { MIST_LINK_NEG_Y };
    let mask_in_y = if sy > 0 { MIST_LINK_NEG_Y } else { MIST_LINK_POS_Y };
    let edge_out_x = if sx > 0 { MIST_SIDE - 1 } else { 0 };
    let edge_in_x = if sx > 0 { 0 } else { MIST_SIDE - 1 };
    let edge_out_y = if sy > 0 { MIST_SIDE - 1 } else { 0 };
    let edge_in_y = if sy > 0 { 0 } else { MIST_SIDE - 1 };
    let has_x = fx > 0.0;
    let has_y = fy > 0.0;
    let mut sent = false;

    for y in b.y0..=b.y1 {
        let row = (y as usize) * MIST_SIDE_USIZE;
        let out_y = y == edge_out_y;
        let in_y = y == edge_in_y;
        for x in b.x0..=b.x1 {
            let c = row + (x as usize);
            if floor[c].is_nan() {
                next[c] = 0.0;
                continue;
            }
            let raw_d = depth[c];
            let d = if raw_d.is_finite() { max_f32(raw_d, 0.0) } else { 0.0 };
            let mut e = d;
            let lk = link[c];
            if has_x {
                if x == edge_out_x || (lk & mask_out_x) != 0 {
                    e -= fx * d;
                }
                if x == edge_in_x {
                    e += fx * max_f32(area, 0.0);
                } else if (lk & mask_in_x) != 0 {
                    let prev_c = (c as isize - sx as isize) as usize;
                    let pd = depth[prev_c];
                    if pd.is_finite() && pd > 0.0 {
                        e += fx * pd;
                    }
                }
            }
            if has_y {
                if out_y || (lk & mask_out_y) != 0 {
                    e -= fy * d;
                }
                if in_y {
                    e += fy * max_f32(area, 0.0);
                } else if (lk & mask_in_y) != 0 {
                    let prev_c = (c as isize - (sy as isize) * (MIST_SIDE_USIZE as isize)) as usize;
                    let pd = depth[prev_c];
                    if pd.is_finite() && pd > 0.0 {
                        e += fy * pd;
                    }
                }
            }
            e = if e.is_finite() { max_f32(e, 0.0) } else { 0.0 };
            if e != d {
                sent = true;
            }
            next[c] = e;
        }
    }
    sent
}

/// Decay thrown-up blast lift height (`GroundMist.LiftFalls`), NaN-safe.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn mist_lift_falls_step(depth: &[f32], lift: &mut [f32], dt: f32) -> bool {
    if !dt.is_finite() || dt <= 0.0 {
        return false;
    }
    let n = depth.len().min(lift.len());
    let keep = exp_f32(-dt / MIST_LIFT_TAU);
    let mut any = false;
    for c in 0..n {
        let mut q = min_f32(lift[c] * keep, depth[c] * MIST_LIFT_CAP);
        if !q.is_finite() || q < MIST_TRACE {
            q = 0.0;
        }
        lift[c] = q;
        if q > 0.0 {
            any = true;
        }
    }
    any
}

/// One air advection carry step (`GroundMist.Air.Carry`), bounds-checked & mass-conserving.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn mist_air_carry_step(
    floor: &[f32],
    link: &[u8],
    vx: &[f32],
    vy: &[f32],
    depth: &mut [f32],
    lift: &mut [f32],
    dd: &mut [f32],
    dq: &mut [f32],
    air_box: MistBox,
    h: f32,
) -> MistBox {
    if floor.len() < MIST_CELLS
        || link.len() < MIST_CELLS
        || vx.len() < MIST_CELLS
        || vy.len() < MIST_CELLS
        || depth.len() < MIST_CELLS
        || lift.len() < MIST_CELLS
        || dd.len() < MIST_CELLS
        || dq.len() < MIST_CELLS
        || !h.is_finite()
        || h <= 0.0
    {
        return mist_empty_box();
    }
    let full = MistBox { x0: 0, x1: MIST_SIDE - 1, y0: 0, y1: MIST_SIDE - 1 };
    let b = mist_box_clamp(
        (air_box.x0 as i64) - 1,
        (air_box.x1 as i64) + 1,
        (air_box.y0 as i64) - 1,
        (air_box.y1 as i64) + 1,
        &full,
    );
    if mist_box_is_empty(&b) {
        return b;
    }
    for y in (b.y0 as usize)..=(b.y1 as usize) {
        let row = y * MIST_SIDE_USIZE;
        for x in (b.x0 as usize)..=(b.x1 as usize) {
            let c = row + x;
            dd[c] = 0.0;
            dq[c] = 0.0;
        }
    }
    let edge = |a: usize, bb: usize, bit: u8, raw_u: f32, dd: &mut [f32], dq: &mut [f32]| {
        if raw_u == 0.0 || !raw_u.is_finite() || (link[a] & bit) == 0 {
            return;
        }
        let u = clamp_f32(raw_u, -MIST_MAX_COURANT, MIST_MAX_COURANT);
        let from = if u > 0.0 { a } else { bb };
        let au = abs_f32(u);
        let m = au * depth[from];
        let q = au * lift[from];
        let sign = if u > 0.0 { 1.0 } else { -1.0 };
        dd[a] -= sign * m;
        dd[bb] += sign * m;
        dq[a] -= sign * q;
        dq[bb] += sign * q;
    };
    for y in (b.y0 as usize)..=(b.y1 as usize) {
        let row = y * MIST_SIDE_USIZE;
        for x in (b.x0 as usize)..=(b.x1 as usize) {
            let c = row + x;
            if floor[c].is_nan() {
                continue;
            }
            if x < b.x1 as usize {
                edge(c, c + 1, MIST_LINK_POS_X, mist_hauls((vx[c] + vx[c + 1]) * 0.5) * h, dd, dq);
            }
            if y < b.y1 as usize {
                edge(
                    c,
                    c + MIST_SIDE_USIZE,
                    MIST_LINK_POS_Y,
                    mist_hauls((vy[c] + vy[c + MIST_SIDE_USIZE]) * 0.5) * h,
                    dd,
                    dq,
                );
            }
        }
    }
    for y in (b.y0 as usize)..=(b.y1 as usize) {
        let row = y * MIST_SIDE_USIZE;
        for x in (b.x0 as usize)..=(b.x1 as usize) {
            let c = row + x;
            depth[c] = max_f32(depth[c] + dd[c], 0.0);
            lift[c] = max_f32(lift[c] + dq[c], 0.0);
            dd[c] = 0.0;
            dq[c] = 0.0;
        }
    }
    b
}

/// One semi-Lagrangian air coast/drag step (`GroundMist.Air.Coast`), bounds-checked & NaN-safe.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn mist_air_coast_step(
    floor: &[f32],
    gx: &[f32],
    gy: &[f32],
    vx: &mut [f32],
    vy: &mut [f32],
    nx: &mut [f32],
    ny: &mut [f32],
    air_box: MistBox,
    h: f32,
) -> MistCoastOut {
    let still = MistCoastOut {
        any: 0,
        _pad: [0; 3],
        air_top: 0.0,
        air_box: mist_empty_box(),
    };
    if floor.len() < MIST_CELLS
        || gx.len() < MIST_CELLS
        || gy.len() < MIST_CELLS
        || vx.len() < MIST_CELLS
        || vy.len() < MIST_CELLS
        || nx.len() < MIST_CELLS
        || ny.len() < MIST_CELLS
        || !h.is_finite()
        || h <= 0.0
    {
        return still;
    }
    let full = MistBox { x0: 0, x1: MIST_SIDE - 1, y0: 0, y1: MIST_SIDE - 1 };
    let b = mist_box_clamp(air_box.x0 as i64, air_box.x1 as i64, air_box.y0 as i64, air_box.y1 as i64, &full);
    if mist_box_is_empty(&b) {
        return still;
    }
    let sample = |c: usize, sx: i32, sy: i32, vx: &[f32], vy: &[f32]| -> Vec2F {
        if sx < 0 || sx >= MIST_SIDE || sy < 0 || sy >= MIST_SIDE {
            return Vec2F { x: 0.0, y: 0.0 };
        }
        let at = (sy as usize) * MIST_SIDE_USIZE + (sx as usize);
        if at == c {
            return Vec2F { x: vx[at], y: vy[at] };
        }
        if floor[at].is_nan() {
            return Vec2F { x: 0.0, y: 0.0 };
        }
        let dx = ((at % MIST_SIDE_USIZE) as i32 - (c % MIST_SIDE_USIZE) as i32) as f32;
        let dy = ((at / MIST_SIDE_USIZE) as i32 - (c / MIST_SIDE_USIZE) as i32) as f32;
        let half = 0.5 * (gx[c] * dx + gy[c] * dy);
        let other = 0.5 * (gx[at] * dx + gy[at] * dy);
        if abs_f32(floor[c] + half - (floor[at] - other)) <= MIST_MAX_STEP {
            Vec2F { x: vx[at], y: vy[at] }
        } else {
            Vec2F { x: 0.0, y: 0.0 }
        }
    };

    for y in b.y0..=b.y1 {
        let row = (y as usize) * MIST_SIDE_USIZE;
        for x in b.x0..=b.x1 {
            let c = row + (x as usize);
            let cvx = vx[c];
            let cvy = vy[c];
            if floor[c].is_nan() || !cvx.is_finite() || !cvy.is_finite() || (cvx == 0.0 && cvy == 0.0) {
                nx[c] = 0.0;
                ny[c] = 0.0;
                continue;
            }
            let px = (x as f32) - cvx * h;
            let py = (y as f32) - cvy * h;
            let ix = clamp_f32(floor_f32(px), -1024.0, 1024.0) as i32;
            let iy = clamp_f32(floor_f32(py), -1024.0, 1024.0) as i32;
            let fx = px - (ix as f32);
            let fy = py - (iy as f32);
            let s00 = sample(c, ix, iy, vx, vy);
            let s10 = sample(c, ix + 1, iy, vx, vy);
            let s01 = sample(c, ix, iy + 1, vx, vy);
            let s11 = sample(c, ix + 1, iy + 1, vx, vy);
            let w00 = (1.0 - fx) * (1.0 - fy);
            let w10 = fx * (1.0 - fy);
            let w01 = (1.0 - fx) * fy;
            let w11 = fx * fy;
            let gx_v = s00.x * w00 + s10.x * w10 + s01.x * w01 + s11.x * w11;
            let gy_v = s00.y * w00 + s10.y * w10 + s01.y * w01 + s11.y * w11;
            let sp = sqrt_f32(gx_v * gx_v + gy_v * gy_v);
            let drag = 1.0 / (1.0 + h * (1.0 / MIST_AIR_TAU + MIST_AIR_QUAD * sp));
            nx[c] = gx_v * drag;
            ny[c] = gy_v * drag;
        }
    }

    let mut any = false;
    let mut top = 0.0f32;
    let mut nb = mist_empty_box();
    for y in b.y0..=b.y1 {
        let row = (y as usize) * MIST_SIDE_USIZE;
        for x in b.x0..=b.x1 {
            let c = row + (x as usize);
            let mut cvx = nx[c];
            let mut cvy = ny[c];
            let sp = sqrt_f32(cvx * cvx + cvy * cvy);
            if !sp.is_finite() || sp < MIST_AIR_REST {
                cvx = 0.0;
                cvy = 0.0;
            } else {
                any = true;
                if sp > top {
                    top = sp;
                }
                let pt = MistBox { x0: x, x1: x, y0: y, y1: y };
                mist_box_expand(&mut nb, &pt);
            }
            vx[c] = cvx;
            vy[c] = cvy;
        }
    }
    MistCoastOut {
        any: u8::from(any),
        _pad: [0; 3],
        air_top: top,
        air_box: nb,
    }
}
