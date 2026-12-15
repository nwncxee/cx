//! Verus-verified `HitTest` / `HitBounds` / `HitFeed` / `HitProbe` / `HitTestService`
//! gating, layer-grid windowing, period rollover, refusal accounting, and NaN/Inf-safe
//! 3D ray/AABB/sphere/triangle/ground geometry primitives (`managed/Alloy/Db/HitTest.cs`,
//! `HitBounds.cs`, `HitFeed.cs`, `HitProbe.cs`, `HitTestService.cs`).

use crate::math::{abs_f32, max_f32, min_f32, sqrt_f32, v3_cross, v3_dot, v3_len, v3_sub};

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

#[cfg(verus_keep_ghost)]
use super::types::HIT_LOG_EVERY;
use super::types::{
    AabbF32, HitBoxFaceOut, HitCellFit, HitPointOut, HitSlabOut, HitSyncPlan, HIT_CLASS_CHARACTER,
    HIT_CLASS_DOOR, HIT_CLASS_EFFECT, HIT_PROBE_GROUND, HIT_PROBE_PICK, HIT_PROBE_RAY,
    HIT_SAFE_MAX_POOL_CAP,
};

// ===========================================================================
// 1. HitTestService / HitProbe / HitFeed / LayerGrid Guards (Verus-verified)
// ===========================================================================

/// Advance `HitTestService` period counter by one frame, rolling over to `0` at `log_every`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(fired =>
    ensures
        log_every <= 0 ==> (!fired && *final(frames) == 0),
        log_every > 0 ==> (0 <= *final(frames) && *final(frames) < log_every),
        (log_every > 0 && *old(frames) >= 0 && *old(frames) + 1 < log_every) ==> (
            !fired && *final(frames) == *old(frames) + 1
        ),
        (log_every > 0 && *old(frames) >= log_every - 1) ==> (fired && *final(frames) == 0),
))]
pub fn hit_period_tick(frames: &mut i32, log_every: i32) -> bool {
    if log_every <= 0 {
        *frames = 0;
        return false;
    }
    let cur = if *frames < 0 { 0 } else { *frames };
    if cur >= log_every - 1 {
        *frames = 0;
        true
    } else {
        *frames = cur + 1;
        false
    }
}

/// Classify a `Scene::HitCheck` record into `HitProbe.Kind` (`0 = Pick`, `1 = Ground`, `2 = Ray`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(k =>
    ensures
        k == HIT_PROBE_PICK || k == HIT_PROBE_GROUND || k == HIT_PROBE_RAY,
        !has_info ==> k == HIT_PROBE_RAY,
        has_info && box_only != 0u8 ==> k == HIT_PROBE_PICK,
        has_info && box_only == 0u8 && mode != 0 ==> k == HIT_PROBE_GROUND,
        has_info && box_only == 0u8 && mode == 0 ==> k == HIT_PROBE_RAY,
))]
pub const fn hit_probe_bucket(has_info: bool, box_only: u8, mode: i32) -> u8 {
    if !has_info {
        HIT_PROBE_RAY
    } else if box_only != 0 {
        HIT_PROBE_PICK
    } else if mode != 0 {
        HIT_PROBE_GROUND
    } else {
        HIT_PROBE_RAY
    }
}

/// Per-object admission gates in exact `HitTest.Admits` order.
#[inline]
#[allow(clippy::too_many_arguments)]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(admit =>
    ensures
        !same_scene ==> !admit,
        !visible ==> !admit,
        (cls & HIT_CLASS_EFFECT) != 0u8 ==> !admit,
        (skip_chars && (cls & HIT_CLASS_CHARACTER) != 0u8) ==> !admit,
        !alpha_pos ==> !admit,
        (door_alpha_gate && (cls & HIT_CLASS_DOOR) != 0u8 && !fade_above_min) ==> !admit,
        ignored ==> !admit,
))]
pub const fn hit_admit_object_gates(
    same_scene: bool,
    visible: bool,
    cls: u8,
    skip_chars: bool,
    alpha_pos: bool,
    door_alpha_gate: bool,
    fade_above_min: bool,
    ignored: bool,
) -> bool {
    if !same_scene || !visible {
        return false;
    }
    if (cls & HIT_CLASS_EFFECT) != 0 {
        return false;
    }
    if skip_chars && (cls & HIT_CLASS_CHARACTER) != 0 {
        return false;
    }
    if !alpha_pos {
        return false;
    }
    if door_alpha_gate && (cls & HIT_CLASS_DOOR) != 0 && !fade_above_min {
        return false;
    }
    !ignored
}

/// Bounds-checked ignore-bitset lookup (`HitTest.Admits`), fixing unchecked `IgnoreBits[o >> 6]`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(hit =>
    ensures
        obj_idx < 0 ==> !hit,
        obj_idx >= 0 && ((obj_idx as usize) >> 6usize) >= bits.len() ==> !hit,
))]
pub fn hit_ignore_bit_test(bits: &[u64], obj_idx: i32) -> bool {
    if obj_idx < 0 {
        return false;
    }
    let idx = obj_idx as usize;
    let word = idx >> 6;
    if word >= bits.len() {
        return false;
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((obj_idx & 63i32) >= 0i32 && (obj_idx & 63i32) < 64i32) by (bit_vector);
    }
    let bit = (obj_idx & 63) as u32;
    (bits[word] & (1u64 << bit)) != 0
}

/// Static pass per-part admission (`HitTest.TestPart`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        ok == (trigger || (if walkmesh { want_walkmesh } else { want_static_placeables })),
))]
pub const fn hit_static_part_admits(
    trigger: bool,
    walkmesh: bool,
    want_walkmesh: bool,
    want_static_placeables: bool,
) -> bool {
    trigger || if walkmesh { want_walkmesh } else { want_static_placeables }
}

/// Overflow-safe window origin centering (`HitTest.LayerGrid.SetOrigin`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(origin =>
    requires
        min_w <= max_w,
        dim > 0,
    ensures
        origin <= min_w,
))]
pub const fn hit_layer_origin(min_w: i32, max_w: i32, dim: i32) -> i32 {
    let span = (max_w as i64) - (min_w as i64) + 1;
    let d = dim as i64;
    if span <= d {
        let pad = (d - span) / 2;
        let orig = (min_w as i64) - pad;
        if orig < (i32::MIN as i64) {
            i32::MIN
        } else {
            orig as i32
        }
    } else {
        min_w
    }
}

/// Check whether an object's world cell span `[wx0..=wx1] x [wy0..=wy1]` fits inside a
/// `LayerGrid` window `[0, dim)^2` with at most `max_cells` total cells.
#[inline]
#[allow(clippy::too_many_arguments)]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.in_window == 0 || r.in_window == 1,
        r.fits == 0 || r.fits == 1,
        (dim > 0 && max_cells > 0
            && (wx0 as int) >= (origin_x as int)
            && (wy0 as int) >= (origin_y as int)
            && (wx0 as int) <= (wx1 as int)
            && (wy0 as int) <= (wy1 as int)
            && (wx1 as int) - (origin_x as int) < dim as int
            && (wy1 as int) - (origin_y as int) < dim as int) ==> (
                r.in_window == 1
                    && r.lx0 as int == (wx0 as int) - (origin_x as int)
                    && r.ly0 as int == (wy0 as int) - (origin_y as int)
                    && r.lx1 as int == (wx1 as int) - (origin_x as int)
                    && r.ly1 as int == (wy1 as int) - (origin_y as int)
            ),
        r.fits == 1 ==> (
            r.in_window == 1
                && dim > 0
                && max_cells > 0
                && 0 <= r.lx0 && r.lx0 <= r.lx1 && r.lx1 < dim
                && 0 <= r.ly0 && r.ly0 <= r.ly1 && r.ly1 < dim
                && ((r.lx1 as int) - (r.lx0 as int) + 1) * ((r.ly1 as int) - (r.ly0 as int) + 1) <= max_cells as int
        ),
))]
pub fn hit_layer_cell_fit(
    wx0: i32,
    wy0: i32,
    wx1: i32,
    wy1: i32,
    origin_x: i32,
    origin_y: i32,
    dim: i32,
    max_cells: i32,
) -> HitCellFit {
    if dim <= 0 || max_cells <= 0 {
        return HitCellFit {
            lx0: 0,
            ly0: 0,
            lx1: 0,
            ly1: 0,
            in_window: 0,
            fits: 0,
            _pad0: 0,
            _pad1: 0,
        };
    }
    let lx0_64 = (wx0 as i64) - (origin_x as i64);
    let ly0_64 = (wy0 as i64) - (origin_y as i64);
    let lx1_64 = (wx1 as i64) - (origin_x as i64);
    let ly1_64 = (wy1 as i64) - (origin_y as i64);
    let d64 = dim as i64;
    let in_win = lx0_64 >= 0 && ly0_64 >= 0 && lx1_64 < d64 && ly1_64 < d64 && lx0_64 <= lx1_64 && ly0_64 <= ly1_64;
    if !in_win {
        return HitCellFit {
            lx0: 0,
            ly0: 0,
            lx1: 0,
            ly1: 0,
            in_window: 0,
            fits: 0,
            _pad0: 0,
            _pad1: 0,
        };
    }
    let nx = lx1_64 - lx0_64 + 1;
    let ny = ly1_64 - ly0_64 + 1;
    let mc = max_cells as i64;
    let fits = if nx <= mc && ny <= mc {
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(1i64 <= nx * ny && nx * ny <= (i32::MAX as i64) * (i32::MAX as i64)) by (nonlinear_arith)
                requires
                    1i64 <= nx,
                    nx <= i32::MAX as i64,
                    1i64 <= ny,
                    ny <= i32::MAX as i64;
        }
        nx * ny <= mc
    } else {
        false
    };
    HitCellFit {
        lx0: lx0_64 as i32,
        ly0: ly0_64 as i32,
        lx1: lx1_64 as i32,
        ly1: ly1_64 as i32,
        in_window: 1,
        fits: if fits { 1 } else { 0 },
        _pad0: 0,
        _pad1: 0,
    }
}

/// Compute the starting dirty-list cursor and whether cursors must reset (`HitFeed.Sync`).
#[inline]
#[allow(clippy::too_many_arguments)]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.reset_cursors == 0 || r.reset_cursors == 1,
        r.start >= 0,
        (cur_takes != st_takes || cur_remark != st_remark || cur_composes != st_composes) ==> (
            r.reset_cursors == 1 && r.start == 0
        ),
))]
pub const fn hit_sync_plan(
    cur_takes: i32,
    cur_remark: i64,
    cur_composes: i64,
    st_takes: i32,
    st_remark: i64,
    st_composes: i64,
    static_up_to: i32,
    world_up_to: i32,
    gui_up_to: i32,
    all: bool,
    want_objects: bool,
    world: bool,
) -> HitSyncPlan {
    if cur_takes != st_takes || cur_remark != st_remark || cur_composes != st_composes {
        return HitSyncPlan {
            start: 0,
            reset_cursors: 1,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
        };
    }
    let s = if static_up_to < 0 { 0 } else { static_up_to };
    let w = if world_up_to < 0 { 0 } else { world_up_to };
    let g = if gui_up_to < 0 { 0 } else { gui_up_to };
    let start = if all {
        let m1 = if w < g { w } else { g };
        if s < m1 { s } else { m1 }
    } else if !want_objects {
        s
    } else if world {
        if s < w { s } else { w }
    } else {
        g
    };
    HitSyncPlan {
        start,
        reset_cursors: 0,
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
    }
}

/// Convert a hit face's `surface` id to `CHitInfo.Surface` (`surface >= 0 ? 1 << (surface & 63) : 0`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(bits =>
    ensures
        surface < 0 ==> bits == 0u64,
        surface >= 0 ==> bits != 0u64,
))]
pub fn hit_surface_bit(surface: i32) -> u64 {
    if surface < 0 {
        return 0;
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((surface & 63i32) >= 0i32 && (surface & 63i32) < 64i32) by (bit_vector);
    }
    let shift = (surface & 63) as u32;
    let bits = 1u64 << shift;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((1u64 << shift) != 0u64) by (bit_vector)
            requires shift < 64u32;
    }
    bits
}

/// Overflow-safe doubling of `HitTest.LayerGrid` node pool capacity.
/// Fixes signed `int` wrap in `NodeObj.Length << 1`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(next =>
    ensures
        next >= 1,
        next <= HIT_SAFE_MAX_POOL_CAP,
        (0 < cur && cur < HIT_SAFE_MAX_POOL_CAP) ==> next > cur,
))]
pub const fn hit_next_pool_cap(cur: i32) -> i32 {
    if cur <= 0 {
        4096
    } else if cur >= HIT_SAFE_MAX_POOL_CAP / 2 {
        HIT_SAFE_MAX_POOL_CAP
    } else {
        cur * 2
    }
}

/// Overflow-free saturating sum of all hit-test refusal counters (`HitFeed.Stats`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(total =>
    ensures
        total >= queue_full,
        total >= faults,
        total >= refused,
        total >= degraded,
        total >= stack_full,
        total >= unassigned,
))]
pub fn hit_refusal_sum(
    queue_full: u64,
    faults: u64,
    refused: u64,
    degraded: u64,
    stack_full: u64,
    unassigned: u64,
) -> u64 {
    queue_full
        .saturating_add(faults)
        .saturating_add(refused)
        .saturating_add(degraded)
        .saturating_add(stack_full)
        .saturating_add(unassigned)
}

// ===========================================================================
// Verus End-to-End Formal Contract Proof
// ===========================================================================

#[cfg(verus_keep_ghost)]
verus! {
    /// Proves period-counter rollover, `LayerGrid` cell fitting bounds, surface bit encoding,
    /// and `HitProbe` bucket classification invariants.
    pub fn prove_hit_layer_fit_and_period_bounds() {
        let mut f: i32 = HIT_LOG_EVERY - 2;
        let fired1 = hit_period_tick(&mut f, HIT_LOG_EVERY);
        assert(!fired1 && f == HIT_LOG_EVERY - 1);
        let fired2 = hit_period_tick(&mut f, HIT_LOG_EVERY);
        assert(fired2 && f == 0);

        let fit = hit_layer_cell_fit(10, 20, 12, 21, 0, 0, 128, 32);
        assert(fit.in_window == 1u8);
        assert(fit.fits == 1u8 ==> (fit.lx0 == 10 && fit.lx1 == 12 && fit.ly0 == 20 && fit.ly1 == 21));

        let sb = hit_surface_bit(30);
        assert(sb != 0u64);
        let sb_neg = hit_surface_bit(-1i32);
        let pb0 = hit_probe_bucket(true, 1, 0);
        let pb1 = hit_probe_bucket(true, 0, 1);
        let pb2 = hit_probe_bucket(false, 1, 1);
        assert(sb_neg == 0u64 && pb0 == HIT_PROBE_PICK && pb1 == HIT_PROBE_GROUND && pb2 == HIT_PROBE_RAY);
    }
}

// ===========================================================================
// 2. NaN/Inf-Safe 3D Hit-Test Geometry Primitives (`verifier::external`)
// ===========================================================================

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn v3_ok(v: [f32; 3]) -> bool {
    v[0].is_finite() && v[1].is_finite() && v[2].is_finite()
}

/// NaN/Inf-safe 1D slab clip (`HitTest.ClipSlab`).
/// Fixes C# bug where NaN inputs left `t0 = 0, t1 = 1` unchanged and returned `true` (false hit).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn hit_clip_slab(o: f32, d: f32, lo: f32, hi: f32, mut t0: f32, mut t1: f32) -> HitSlabOut {
    if !o.is_finite()
        || !d.is_finite()
        || !lo.is_finite()
        || !hi.is_finite()
        || !t0.is_finite()
        || !t1.is_finite()
        || lo > hi
    {
        return HitSlabOut {
            hit: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
            t0,
            t1,
        };
    }
    if abs_f32(d) < 1e-12 {
        let ok = o >= lo && o <= hi && t0 <= t1;
        return HitSlabOut {
            hit: if ok { 1 } else { 0 },
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
            t0,
            t1,
        };
    }
    let inv = 1.0 / d;
    let mut a = (lo - o) * inv;
    let mut b = (hi - o) * inv;
    if !a.is_finite() || !b.is_finite() {
        return HitSlabOut {
            hit: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
            t0,
            t1,
        };
    }
    if a > b {
        core::mem::swap(&mut a, &mut b);
    }
    if a > t0 {
        t0 = a;
    }
    if b < t1 {
        t1 = b;
    }
    HitSlabOut {
        hit: if t0 <= t1 { 1 } else { 0 },
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
        t0,
        t1,
    }
}

/// NaN/Inf-safe segment-vs-AABB test (`HitTest.BoxHit`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn hit_box_hit(from: [f32; 3], to: [f32; 3], bmin: [f32; 3], bmax: [f32; 3], eps: f32) -> bool {
    if !v3_ok(from) || !v3_ok(to) || !v3_ok(bmin) || !v3_ok(bmax) || !eps.is_finite() || eps < 0.0 {
        return false;
    }
    if bmin[0] > bmax[0] || bmin[1] > bmax[1] || bmin[2] > bmax[2] {
        return false;
    }
    let d = v3_sub(to, from);
    let sx = hit_clip_slab(from[0], d[0], bmin[0] - eps, bmax[0] + eps, 0.0, 1.0);
    if sx.hit == 0 {
        return false;
    }
    let sy = hit_clip_slab(from[1], d[1], bmin[1] - eps, bmax[1] + eps, sx.t0, sx.t1);
    if sy.hit == 0 {
        return false;
    }
    let sz = hit_clip_slab(from[2], d[2], bmin[2] - eps, bmax[2] + eps, sy.t0, sy.t1);
    sz.hit != 0
}

/// NaN/Inf-safe segment-vs-AABB entry face test (`HitTest.BoxFace`).
/// Returns `code == 0` (miss), `-1` (started inside), or `1..=6` with exact face-plane snapped hit point.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn hit_box_face(from: [f32; 3], to: [f32; 3], bmin: [f32; 3], bmax: [f32; 3]) -> HitBoxFaceOut {
    let miss = HitBoxFaceOut {
        code: 0,
        tx: to[0],
        ty: to[1],
        tz: to[2],
        nx: 0.0,
        ny: 0.0,
        nz: 0.0,
    };
    if !v3_ok(from)
        || !v3_ok(to)
        || !v3_ok(bmin)
        || !v3_ok(bmax)
        || bmin[0] > bmax[0]
        || bmin[1] > bmax[1]
        || bmin[2] > bmax[2]
    {
        return miss;
    }
    if from[0] >= bmin[0]
        && from[0] <= bmax[0]
        && from[1] >= bmin[1]
        && from[1] <= bmax[1]
        && from[2] >= bmin[2]
        && from[2] <= bmax[2]
    {
        return HitBoxFaceOut {
            code: -1,
            tx: to[0],
            ty: to[1],
            tz: to[2],
            nx: 0.0,
            ny: 0.0,
            nz: 0.0,
        };
    }
    let d = v3_sub(to, from);
    if !v3_ok(d) {
        return miss;
    }
    let mut best = f32::MAX;
    let mut code = 0i32;
    let mut n = [0.0f32; 3];
    for i in 0..3usize {
        let dd = d[i];
        if abs_f32(dd) < 1e-12 {
            continue;
        }
        let o = from[i];
        for s in 0..2usize {
            let plane = if s == 0 { bmin[i] } else { bmax[i] };
            let t = (plane - o) / dd;
            if !t.is_finite() || t < 0.0 || t > 1.0 || t >= best {
                continue;
            }
            let h = [from[0] + d[0] * t, from[1] + d[1] * t, from[2] + d[2] * t];
            if !v3_ok(h) {
                continue;
            }
            if i != 0 && (h[0] < bmin[0] || h[0] > bmax[0]) {
                continue;
            }
            if i != 1 && (h[1] < bmin[1] || h[1] > bmax[1]) {
                continue;
            }
            if i != 2 && (h[2] < bmin[2] || h[2] > bmax[2]) {
                continue;
            }
            best = t;
            code = (i as i32) * 2 + (s as i32) + 1;
            let sign = if s == 0 { -1.0 } else { 1.0 };
            n = [
                if i == 0 { sign } else { 0.0 },
                if i == 1 { sign } else { 0.0 },
                if i == 2 { sign } else { 0.0 },
            ];
        }
    }
    if code == 0 {
        return miss;
    }
    let mut at = [from[0] + d[0] * best, from[1] + d[1] * best, from[2] + d[2] * best];
    let axis = ((code - 1) / 2) as usize;
    let face = if ((code - 1) & 1) == 0 {
        bmin[axis]
    } else {
        bmax[axis]
    };
    at[axis] = face;
    HitBoxFaceOut {
        code,
        tx: at[0],
        ty: at[1],
        tz: at[2],
        nx: n[0],
        ny: n[1],
        nz: n[2],
    }
}

/// NaN/Inf/overflow-safe segment-vs-sphere test (`HitTest.SphereHit`).
/// Non-positive finite `radius` never rejects (matching engine semantics); NaN inputs reject cleanly.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn hit_sphere_hit(from: [f32; 3], to: [f32; 3], center: [f32; 3], radius: f32) -> bool {
    if !v3_ok(from) || !v3_ok(to) || !v3_ok(center) || !radius.is_finite() {
        return false;
    }
    if radius <= 0.0 {
        return true;
    }
    let dx = (to[0] as f64) - (from[0] as f64);
    let dy = (to[1] as f64) - (from[1] as f64);
    let dz = (to[2] as f64) - (from[2] as f64);
    let mx = (from[0] as f64) - (center[0] as f64);
    let my = (from[1] as f64) - (center[1] as f64);
    let mz = (from[2] as f64) - (center[2] as f64);
    let dd = dx * dx + dy * dy + dz * dz;
    let t = if dd <= 1e-12 {
        0.0
    } else {
        let raw = -(mx * dx + my * dy + mz * dz) / dd;
        if raw < 0.0 {
            0.0
        } else if raw > 1.0 {
            1.0
        } else {
            raw
        }
    };
    let qx = mx + dx * t;
    let qy = my + dy * t;
    let qz = mz + dz * t;
    let r = radius as f64;
    (qx * qx + qy * qy + qz * qz) <= r * r
}

/// NaN/Inf-safe one-sided triangle hit with precomputed plane (`HitTest.PolyHit`).
/// Fixes C# bug where NaN inputs passed all `f0 < 0 || f1 > 0 || f0 == f1` and edge checks and
/// returned `true` with `to = NaN`!
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[allow(clippy::too_many_arguments)]
pub fn hit_poly_hit_plane(
    a: [f32; 3],
    b: [f32; 3],
    c: [f32; 3],
    n: [f32; 3],
    d: f32,
    from: [f32; 3],
    to: [f32; 3],
    eps: f32,
) -> HitPointOut {
    let miss = HitPointOut {
        hit: 0,
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
        hx: to[0],
        hy: to[1],
        hz: to[2],
    };
    if !v3_ok(a)
        || !v3_ok(b)
        || !v3_ok(c)
        || !v3_ok(n)
        || !d.is_finite()
        || !v3_ok(from)
        || !v3_ok(to)
        || !eps.is_finite()
    {
        return miss;
    }
    let f0 = v3_dot(n, from) + d;
    let f1 = v3_dot(n, to) + d;
    if !f0.is_finite() || !f1.is_finite() || f0 < 0.0 || f1 > 0.0 || f0 == f1 {
        return miss;
    }
    let denom = f0 - f1;
    if !denom.is_finite() || denom == 0.0 {
        return miss;
    }
    let t = f0 / denom;
    if !t.is_finite() {
        return miss;
    }
    let h = [
        from[0] + (to[0] - from[0]) * t,
        from[1] + (to[1] - from[1]) * t,
        from[2] + (to[2] - from[2]) * t,
    ];
    if !v3_ok(h) || v3_dot(n, n) < 1e-16 {
        return miss;
    }
    let e0 = v3_dot(v3_cross(v3_sub(b, a), v3_sub(h, a)), n);
    let e1 = v3_dot(v3_cross(v3_sub(c, b), v3_sub(h, b)), n);
    let e2 = v3_dot(v3_cross(v3_sub(a, c), v3_sub(h, c)), n);
    if !e0.is_finite() || !e1.is_finite() || !e2.is_finite() {
        return miss;
    }
    if e0 < -eps || e1 < -eps || e2 < -eps {
        return miss;
    }
    HitPointOut {
        hit: 1,
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
        hx: h[0],
        hy: h[1],
        hz: h[2],
    }
}

/// NaN/Inf-safe one-sided triangle hit deriving plane normal from `(a, b, c)`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn hit_poly_hit(
    a: [f32; 3],
    b: [f32; 3],
    c: [f32; 3],
    from: [f32; 3],
    to: [f32; 3],
    eps: f32,
) -> HitPointOut {
    if !v3_ok(a) || !v3_ok(b) || !v3_ok(c) {
        return HitPointOut {
            hit: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
            hx: to[0],
            hy: to[1],
            hz: to[2],
        };
    }
    let raw_n = v3_cross(v3_sub(b, a), v3_sub(c, a));
    let len = v3_len(raw_n);
    if !len.is_finite() || len < 1e-8 {
        return HitPointOut {
            hit: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
            hx: to[0],
            hy: to[1],
            hz: to[2],
        };
    }
    let inv = 1.0 / len;
    let n = [raw_n[0] * inv, raw_n[1] * inv, raw_n[2] * inv];
    let d = -v3_dot(n, a);
    hit_poly_hit_plane(a, b, c, n, d, from, to, eps)
}

/// NaN/Inf/overflow-safe z=0 ground plane intersection (`HitTest.GroundZero`).
/// Fixes `from.z - to.z` overflow and NaN lerp corruption in C#.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn hit_ground_zero(
    from: [f32; 3],
    to: [f32; 3],
    ground: bool,
    walkmesh: bool,
) -> HitPointOut {
    let miss = HitPointOut {
        hit: 0,
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
        hx: to[0],
        hy: to[1],
        hz: to[2],
    };
    if !ground || !walkmesh || !v3_ok(from) || !v3_ok(to) {
        return miss;
    }
    if from[2] <= 0.0 || to[2] >= 0.0 {
        return miss;
    }
    let fz = from[2] as f64;
    let tz = to[2] as f64;
    let t = fz / (fz - tz);
    if !t.is_finite() {
        return miss;
    }
    let hx = ((from[0] as f64) + ((to[0] as f64) - (from[0] as f64)) * t) as f32;
    let hy = ((from[1] as f64) + ((to[1] as f64) - (from[1] as f64)) * t) as f32;
    let hz = 0.0f32;
    if !hx.is_finite() || !hy.is_finite() {
        return miss;
    }
    HitPointOut {
        hit: 1,
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
        hx,
        hy,
        hz,
    }
}

/// NaN/overflow-safe floor probe classifier (`HitTest.IsFloorProbe`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn hit_is_floor_probe(
    objects: bool,
    walkmesh: bool,
    from: [f32; 3],
    to: [f32; 3],
) -> bool {
    if objects || !walkmesh || !v3_ok(from) || !v3_ok(to) {
        return false;
    }
    let dx = (to[0] as f64) - (from[0] as f64);
    let dy = (to[1] as f64) - (from[1] as f64);
    let dz = (to[2] as f64) - (from[2] as f64);
    if dz >= 0.0 {
        return false;
    }
    let horiz_sq = dx * dx + dy * dy;
    (dz * dz) > horiz_sq
}

/// NaN/Inf-safe `HitBounds.TextQuad` bounds builder.
/// Fixes C# bug where `MaxHeight = NaN` bypassed `<= -5e-06f` and emitted a NaN quad.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn hit_text_quad_bounds(max_width: f32, max_height: f32, hit_margin: f32) -> AabbF32 {
    if !max_width.is_finite()
        || !max_height.is_finite()
        || !hit_margin.is_finite()
        || !(max_width > 0.0)
        || max_height <= -5e-6
    {
        return AabbF32 {
            min_x: 0.0,
            min_y: 0.0,
            min_z: 0.0,
            max_x: 0.0,
            max_y: 0.0,
            max_z: 0.0,
            valid: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
        };
    }
    let lo_x = -hit_margin;
    let hi_x = max_width + hit_margin;
    let lo_y = -max_height;
    let hi_y = 0.0f32;
    if !lo_x.is_finite() || !hi_x.is_finite() || !lo_y.is_finite() || lo_x > hi_x {
        return AabbF32 {
            min_x: 0.0,
            min_y: 0.0,
            min_z: 0.0,
            max_x: 0.0,
            max_y: 0.0,
            max_z: 0.0,
            valid: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
        };
    }
    AabbF32 {
        min_x: lo_x,
        min_y: min_f32(lo_y, hi_y),
        min_z: 0.0,
        max_x: hi_x,
        max_y: max_f32(lo_y, hi_y),
        max_z: 0.0,
        valid: 1,
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
    }
}

/// NaN/Inf-safe local-space text quad plane intersection (`HitTest.TestTextQuad`).
/// Fixes C# bug where NaN ray endpoints passed every comparison and returned `true` with `to = NaN`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[allow(clippy::too_many_arguments)]
pub fn hit_test_text_quad_local(
    a: [f32; 3],
    b: [f32; 3],
    lo_x: f32,
    lo_y: f32,
    hi_x: f32,
    hi_y: f32,
    eps: f32,
) -> HitPointOut {
    let miss = HitPointOut {
        hit: 0,
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
        hx: 0.0,
        hy: 0.0,
        hz: 0.0,
    };
    if !v3_ok(a)
        || !v3_ok(b)
        || !lo_x.is_finite()
        || !lo_y.is_finite()
        || !hi_x.is_finite()
        || !hi_y.is_finite()
        || !eps.is_finite()
    {
        return miss;
    }
    let dz = b[2] - a[2];
    if !dz.is_finite() || abs_f32(dz) < 1e-12 {
        return miss;
    }
    let t = -a[2] / dz;
    if !t.is_finite() || t < 0.0 || t > 1.0 {
        return miss;
    }
    let px = a[0] + (b[0] - a[0]) * t;
    let py = a[1] + (b[1] - a[1]) * t;
    let pz = a[2] + dz * t;
    if !px.is_finite() || !py.is_finite() || !pz.is_finite() {
        return miss;
    }
    if px < lo_x - eps || px > hi_x + eps || py < lo_y - eps || py > hi_y + eps {
        return miss;
    }
    HitPointOut {
        hit: 1,
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
        hx: px,
        hy: py,
        hz: pz,
    }
}

/// Helper keeping `sqrt_f32` referenced cleanly if unused by other arms.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn hit_vec3_len(v: [f32; 3]) -> f32 {
    if !v3_ok(v) {
        return 0.0;
    }
    let lsq = v3_dot(v, v);
    if lsq.is_finite() && lsq > 0.0 {
        sqrt_f32(lsq)
    } else {
        0.0
    }
}
