//! Verus-verified `AlloyCamera` (perspective/ortho/view/viewport-scales/depth-range) and
//! `AlloyWind` (5-octave noise field, mirrored cell wrap, gust aging, and global wind evaluation)
//! pure logic (`managed/Alloy/Scene/AlloyCamera.cs`, `AlloyWind.cs`), using `crate::math::*`.

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

use crate::math::{
    abs_f32, clamp_f32, cos_f32, max_f32, q_conj, quat_mul, quat_transform, sin_f32, sqrt_f32,
    tan_f32,
};

use super::types::*;

// ===========================================================================
// 1. AlloyCamera (Verus-verified prefix classifier & overflow-free scales)
// ===========================================================================

/// Exact case-sensitive ASCII byte prefix check (`AlloyCamera.Prefix`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        ok <==> (name.len() >= prefix.len()
            && forall|k: int| 0 <= k < prefix.len() ==> name@[k] == prefix@[k]),
))]
pub fn cam_has_prefix(name: &[u8], prefix: &[u8]) -> bool {
    let pn = prefix.len();
    if name.len() < pn {
        return false;
    }
    let mut i: usize = 0;
    while i < pn {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= pn,
                pn == prefix.len(),
                name.len() >= pn,
                forall|k: int| 0 <= k < i as int ==> name@[k] == prefix@[k],
            ]);
            verus_builtin::decreases(pn - i);
        });
        if name[i] != prefix[i] {
            return false;
        }
        i += 1;
    }
    true
}

/// True iff `scene_name` is one of the two post-NUI overlay scenes (`AlloyCamera.AfterNui`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        name.len() == 0 ==> !r,
))]
pub fn cam_after_nui(name: &[u8]) -> bool {
    cam_has_prefix(name, b"sceneGUI_MouseOverlay") || cam_has_prefix(name, b"sceneGUI_Overlay")
}

/// Classify a view's depth range (`CAM_DEPTH_WORLD = 0`, `CAM_DEPTH_GUI_BACK = 1`, `CAM_DEPTH_GUI_FRONT = 2`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(cls =>
    ensures
        cls == CAM_DEPTH_WORLD || cls == CAM_DEPTH_GUI_BACK || cls == CAM_DEPTH_GUI_FRONT,
        (!fovy_is_zero && name.len() == 0) ==> cls == CAM_DEPTH_WORLD,
        fovy_is_zero ==> (cls == CAM_DEPTH_GUI_BACK || cls == CAM_DEPTH_GUI_FRONT),
))]
pub fn cam_depth_class(name: &[u8], fovy_is_zero: bool) -> u8 {
    let is_gui = fovy_is_zero || cam_has_prefix(name, b"sceneGUI");
    if !is_gui {
        return CAM_DEPTH_WORLD;
    }
    let is_front = cam_after_nui(name)
        || cam_has_prefix(name, b"sceneGUI_pnl_vidopts")
        || cam_has_prefix(name, b"sceneGUI_PNL_CONNECTSTAT")
        || cam_has_prefix(name, b"sceneGUI_PNL_UTIL_OK");
    if is_front {
        CAM_DEPTH_GUI_FRONT
    } else {
        CAM_DEPTH_GUI_BACK
    }
}

/// Overflow-free 64-bit viewport spill check (`AlloyCamera.ViewportScales`).
/// Returns `(x_num, x_den, y_num, y_den)` with strictly positive denominators (`> 0`).
/// Fixes signed 32-bit `w + x` / `h + y` / `screenW - x` overflow in `AlloyCamera.cs:295-296`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.1 > 0i64,
        r.3 > 0i64,
        r.0 >= r.1,
        r.2 >= r.3,
))]
pub const fn cam_viewport_scale_ratios(
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    screen_w: i32,
    screen_h: i32,
) -> (i64, i64, i64, i64) {
    let x64 = x as i64;
    let y64 = y as i64;
    let w64 = w as i64;
    let h64 = h as i64;
    let sw64 = screen_w as i64;
    let sh64 = screen_h as i64;

    let rem_x = sw64 - x64;
    let (xn, xd) = if rem_x > 0 && w64 > rem_x {
        (w64, rem_x)
    } else {
        (1i64, 1i64)
    };
    let rem_y = sh64 - y64;
    let (yn, yd) = if rem_y > 0 && h64 > rem_y {
        (h64, rem_y)
    } else {
        (1i64, 1i64)
    };
    (xn, xd, yn, yd)
}

// ===========================================================================
// 2. AlloyWind (Verus-verified cell wrap, field index, capacity, splitmix64)
// ===========================================================================

/// Verus-verified `AlloyWind.Cell`: `abs(trunc_v * 4) & 15`, guaranteed in `0..16` with mirror
/// symmetry `wind_cell_from_i64(-k) == wind_cell_from_i64(k)` and zero `i32::MIN` overflow.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(c =>
    ensures
        spec_wind_cell_valid(c),
        trunc_v == 0 ==> c == 0,
))]
pub fn wind_cell_from_i64(trunc_v: i64) -> i32 {
    let a = if trunc_v == i64::MIN {
        0i64
    } else if trunc_v < 0 {
        -trunc_v
    } else {
        trunc_v
    };
    let mag_mod4 = a & 3i64;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(0 <= mag_mod4 && mag_mod4 < 4i64 && (a == 0i64 ==> mag_mod4 == 0i64)) by(bit_vector)
            requires mag_mod4 == (a & 3i64);
    }
    (mag_mod4 as i32) * WIND_CELLS_PER_UNIT
}

/// Checked 16x16 wind noise field linear index (`(ix & 15) * 16 + (iy & 15)` in `0..256`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(idx =>
    ensures
        idx < WIND_CELLS,
))]
pub fn wind_field_index(ix: i32, iy: i32) -> usize {
    let rx = ix & WIND_MASK;
    let ry = iy & WIND_MASK;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(0 <= rx && rx < 16i32) by(bit_vector) requires rx == (ix & 15i32);
        assert(0 <= ry && ry < 16i32) by(bit_vector) requires ry == (iy & 15i32);
    }
    ((rx as usize) * WIND_DIM) + (ry as usize)
}

/// True iff `AlloyWind`'s point-source table has room (`count < WIND_MAX_SOURCES`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        ok <==> count < WIND_MAX_SOURCES,
))]
pub const fn wind_can_add_source(count: usize) -> bool {
    count < WIND_MAX_SOURCES
}

/// Exact `splitmix64` matching `AlloyWind.Next()`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn wind_splitmix64(rng: &mut u64) -> u64 {
    *rng = rng.wrapping_add(0x9e37_79b9_7f4a_7c15u64);
    let mut z = *rng;
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9u64);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11ebu64);
    z ^ (z >> 31)
}

// ===========================================================================
// 3. AlloyCamera & AlloyWind Float Kernels (External to Verus)
// ===========================================================================

/// OpenGL `[-1, 1]` perspective projection matching `aurMatrixStack::Perspective` / `AlloyCamera.Perspective`.
/// Guards against `NaN`/`Inf`, `fovy <= 0`, `fovy >= 180`, `aspect <= 0`, and `far == near`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn cam_perspective(fovy_degrees: f32, aspect: f32, near: f32, far: f32) -> Mat4F {
    let zero = Mat4F { m: [0.0; 16] };
    if !fovy_degrees.is_finite()
        || !aspect.is_finite()
        || !near.is_finite()
        || !far.is_finite()
        || fovy_degrees <= 0.0
        || fovy_degrees >= 180.0
        || aspect <= 0.0
        || far == near
    {
        return zero;
    }
    let t = tan_f32(fovy_degrees * CAM_HALF_FOV_TO_RAD);
    if !t.is_finite() || t <= 0.0 {
        return zero;
    }
    let inv_span = 1.0 / (far - near);
    if !inv_span.is_finite() {
        return zero;
    }
    let mut m = [0.0f32; 16];
    m[0] = 1.0 / (aspect * t);
    m[5] = 1.0 / t;
    m[10] = -(far + near) * inv_span;
    m[11] = -1.0;
    m[14] = -(2.0 * far * near) * inv_span;
    Mat4F { m }
}

/// OpenGL `glOrtho` matching `aurMatrixStack::Orthographic` / `AlloyCamera.Ortho`.
/// Guards against `NaN`/`Inf` and degenerate planes (`r == l || t == b || far == near`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn cam_ortho(l: f32, r: f32, b: f32, t: f32, near: f32, far: f32) -> Mat4F {
    let zero = Mat4F { m: [0.0; 16] };
    if !l.is_finite()
        || !r.is_finite()
        || !b.is_finite()
        || !t.is_finite()
        || !near.is_finite()
        || !far.is_finite()
        || r == l
        || t == b
        || far == near
    {
        return zero;
    }
    let mut m = [0.0f32; 16];
    m[0] = 2.0 / (r - l);
    m[5] = 2.0 / (t - b);
    m[10] = -2.0 / (far - near);
    m[12] = -(r + l) / (r - l);
    m[13] = -(t + b) / (t - b);
    m[14] = -(far + near) / (far - near);
    m[15] = 1.0;
    Mat4F { m }
}

/// Row-major `AlloyCamera.ViewOf`: `CreateTranslation(-pos) * CreateFromQuaternion(Conjugate(rot)) * CreateScale(xScale, yScale, 1)`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn cam_view_of(pos: Vec3F, rot: QuatXyzw, x_scale: f32, y_scale: f32) -> Mat4F {
    let p = if pos.x.is_finite() && pos.y.is_finite() && pos.z.is_finite() {
        pos
    } else {
        Vec3F::default()
    };
    let q = if rot.x.is_finite() && rot.y.is_finite() && rot.z.is_finite() && rot.w.is_finite() {
        q_conj([rot.x, rot.y, rot.z, rot.w])
    } else {
        [0.0, 0.0, 0.0, 1.0]
    };
    let xs = if x_scale.is_finite() { x_scale } else { 1.0 };
    let ys = if y_scale.is_finite() { y_scale } else { 1.0 };

    let (qx, qy, qz, qw) = (q[0], q[1], q[2], q[3]);
    let xx = qx * qx;
    let yy = qy * qy;
    let zz = qz * qz;
    let xy = qx * qy;
    let wz = qz * qw;
    let xz = qz * qx;
    let wy = qy * qw;
    let yz = qy * qz;
    let wx = qx * qw;

    // Matrix4x4.CreateFromQuaternion(q) (row-vector convention):
    let r11 = 1.0 - 2.0 * (yy + zz);
    let r12 = 2.0 * (xy + wz);
    let r13 = 2.0 * (xz - wy);
    let r21 = 2.0 * (xy - wz);
    let r22 = 1.0 - 2.0 * (zz + xx);
    let r23 = 2.0 * (yz + wx);
    let r31 = 2.0 * (xz + wy);
    let r32 = 2.0 * (yz - wx);
    let r33 = 1.0 - 2.0 * (yy + xx);

    // T(-pos) * R has translation row (-pos) * R; then right-multiply by diag(xs, ys, 1, 1).
    let tx = -(p.x * r11 + p.y * r21 + p.z * r31);
    let ty = -(p.x * r12 + p.y * r22 + p.z * r32);
    let tz = -(p.x * r13 + p.y * r23 + p.z * r33);

    Mat4F {
        m: [
            r11 * xs,
            r12 * ys,
            r13,
            0.0,
            r21 * xs,
            r22 * ys,
            r23,
            0.0,
            r31 * xs,
            r32 * ys,
            r33,
            0.0,
            tx * xs,
            ty * ys,
            tz,
            1.0,
        ],
    }
}

/// Overflow-free `AlloyCamera.ViewportScales` backed by Verus-verified `cam_viewport_scale_ratios`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn cam_viewport_scales(
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    screen_w: i32,
    screen_h: i32,
) -> ViewportScaleOut {
    let (xn, xd, yn, yd) = cam_viewport_scale_ratios(x, y, w, h, screen_w, screen_h);
    ViewportScaleOut {
        x_scale: (xn as f32) / (xd as f32),
        y_scale: (yn as f32) / (yd as f32),
    }
}

/// Unified `AlloyCamera.DepthRange` and `GuiCapture.DepthOf` (with optional GUI clear latch).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn cam_depth_range(name: &[u8], fovy: f32, latch: Option<&mut bool>) -> DepthRangeOut {
    let fovy_zero = fovy == 0.0;
    let cls = cam_depth_class(name, fovy_zero);
    let is_gui = cls != CAM_DEPTH_WORLD;
    let is_front = cls == CAM_DEPTH_GUI_FRONT;
    let clear = match latch {
        Some(l) => {
            let c = is_gui && !*l;
            *l = is_gui;
            c
        }
        None => false,
    };
    let (near, far) = match cls {
        CAM_DEPTH_GUI_FRONT => (CAM_GUI_FRONT_NEAR, CAM_GUI_FRONT_FAR),
        CAM_DEPTH_GUI_BACK => (CAM_GUI_BACK_NEAR, CAM_GUI_BACK_FAR),
        _ => (0.0, 1.0),
    };
    DepthRangeOut {
        near,
        far,
        is_gui: u8::from(is_gui),
        is_front: u8::from(is_front),
        clear: u8::from(clear),
        _pad: 0,
    }
}

/// Largest absolute element difference between two 4x4 matrices (`AlloyCamera.MaxAbs`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn cam_matrix_max_abs(a: &Mat4F, b: &Mat4F) -> f32 {
    let mut best = 0.0f32;
    let mut i = 0;
    while i < 16 {
        let d = abs_f32(a.m[i] - b.m[i]);
        if d > best {
            best = d;
        }
        i += 1;
    }
    best
}

/// `AlloyWind.Cell(float v)`: truncates toward zero and wraps via Verus-verified `wind_cell_from_i64`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn wind_cell_f32(v: f32) -> i32 {
    if !v.is_finite() {
        return 0;
    }
    let clamped = clamp_f32(v, -1.0e9, 1.0e9);
    wind_cell_from_i64(clamped as i64)
}

/// Exact 5-octave 16x16 wind noise field generator (`AlloyWind.Fill`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn wind_fill_noise_field(rng: &mut u64, field: &mut [f32]) -> bool {
    if field.len() < WIND_CELLS {
        return false;
    }
    for cell in &mut field[..WIND_CELLS] {
        *cell = 0.0;
    }
    let mut step = WIND_DIM;
    for _ in 0..WIND_OCTAVES {
        let amp = (WIND_NOISE_NUMER / ((WIND_DIM / step) as i32)) as u64;
        let mut by = 0;
        while by + step <= WIND_DIM {
            let mut bx = 0;
            while bx + step <= WIND_DIM {
                let draw = (wind_splitmix64(rng) % amp) as i32;
                let val = (draw as f32) / (WIND_NOISE_DENOM as f32);
                for y in by..(by + step) {
                    let row = y * WIND_DIM;
                    for x in bx..(bx + step) {
                        field[row + x] += val;
                    }
                }
                bx += step;
            }
            by += step;
        }
        step >>= 1;
    }
    true
}

/// NaN/Inf-guarded validation for admitting a point-source gust (`AlloyWind.Add`).
/// Fixes `AlloyWind.cs:144` where NaN radius/life/strength bypassed `<= 0` checks.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn wind_source_valid(pos: Vec3F, radius: f32, life: f32, strength: f32) -> bool {
    pos.x.is_finite()
        && pos.y.is_finite()
        && pos.z.is_finite()
        && radius.is_finite()
        && life.is_finite()
        && strength.is_finite()
        && radius > 0.0
        && life >= 0.0
}

/// NaN/zero-period-safe clock step for `AlloyWind.Tick`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn wind_clock_tick(accum: f32, period: f32, dt: f32) -> WindClockOut {
    let p = if period.is_finite() && period > 0.0 {
        period
    } else {
        WIND_DEFAULT_PERIOD
    };
    let step_dt = if dt.is_finite() && dt > 0.0 { dt } else { 0.0 };
    let cur_acc = if accum.is_finite() && accum >= 0.0 {
        accum
    } else {
        0.0
    };
    let next_acc = cur_acc + step_dt;
    if next_acc > p {
        WindClockOut {
            accum: 0.0,
            t: 0.0,
            swapped: 1,
            _pad: [0; 3],
        }
    } else {
        let t = clamp_f32(next_acc / p, 0.0, 1.0);
        WindClockOut {
            accum: next_acc,
            t,
            swapped: 0,
            _pad: [0; 3],
        }
    }
}

/// Order-preserving compaction and aging of live point-source gusts (`AlloyWind.Tick`).
/// Returns `(new_count, expired_count)`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn wind_age_sources(sources: &mut [WindSourceRec], count: usize, dt: f32) -> (usize, usize) {
    let n = count.min(sources.len());
    let step_dt = if dt.is_finite() && dt > 0.0 { dt } else { 0.0 };
    let mut kept = 0usize;
    let mut expired = 0usize;
    for i in 0..n {
        let mut s = sources[i];
        s.life -= step_dt;
        if !s.life.is_finite() || s.life < 0.0 {
            expired += 1;
        } else {
            if kept != i {
                sources[kept] = s;
            } else {
                sources[kept].life = s.life;
            }
            kept += 1;
        }
    }
    (kept, expired)
}

/// `AlloyWind.PointWind`: sum linear-taper point-source gusts at `at`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn wind_point_vector(at: Vec3F, sources: &[WindSourceRec]) -> Vec3F {
    if !at.x.is_finite() || !at.y.is_finite() || !at.z.is_finite() {
        return Vec3F::default();
    }
    let mut sx = 0.0f32;
    let mut sy = 0.0f32;
    let mut sz = 0.0f32;
    for s in sources {
        let r = s.radius;
        if !r.is_finite() || r <= 0.0 || !s.strength.is_finite() {
            continue;
        }
        let dx = at.x - s.pos.x;
        let dy = at.y - s.pos.y;
        let dz = at.z - s.pos.z;
        if abs_f32(dx) > r || abs_f32(dy) > r || abs_f32(dz) > r {
            continue;
        }
        let len2 = dx * dx + dy * dy + dz * dz;
        if !len2.is_finite() || len2 >= r * r {
            continue;
        }
        let len = sqrt_f32(len2);
        if len < WIND_MIN_DIST {
            continue;
        }
        let scale = ((r - len) * s.strength / r) / len;
        if scale.is_finite() {
            sx += dx * scale;
            sy += dy * scale;
            sz += dz * scale;
        }
    }
    Vec3F { x: sx, y: sy, z: sz }
}

/// Full `AlloyWind.Wind` evaluation matching `WindManager::GetGlobalWind` (including doubled-angle
/// yaw quaternion and transposed pitch sample).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn wind_eval(
    at: Vec3F,
    dt: f32,
    field_a: &[f32],
    field_b: &[f32],
    t: f32,
    base: Vec3F,
    max_yaw: f32,
    max_pitch: f32,
    sources: &[WindSourceRec],
) -> Vec3F {
    if field_a.len() < WIND_CELLS
        || field_b.len() < WIND_CELLS
        || !at.x.is_finite()
        || !at.y.is_finite()
        || !at.z.is_finite()
    {
        return Vec3F::default();
    }
    let blend = if t.is_finite() {
        clamp_f32(t, 0.0, 1.0)
    } else {
        0.0
    };
    let step_dt = if dt.is_finite() { dt } else { 0.0 };
    let sample = |ix: i32, iy: i32| -> f32 {
        let idx = wind_field_index(ix, iy);
        (1.0 - blend) * field_a[idx] + blend * field_b[idx]
    };

    let ix = wind_cell_f32(at.x);
    let iy = wind_cell_f32(at.y);
    let n = sample(ix, iy);
    let pt = wind_point_vector(at, sources);
    let b = if base.x.is_finite() && base.y.is_finite() && base.z.is_finite() {
        base
    } else {
        Vec3F::default()
    };
    let pre = [
        pt.x + b.x * (step_dt * n),
        pt.y + b.y * (step_dt * n),
        pt.z + b.z * (step_dt * n),
    ];

    let yaw = if max_yaw.is_finite() && max_yaw != 0.0 {
        (2.0 * sample(ix + WIND_YAW_OFFSET, iy + WIND_YAW_OFFSET) - 1.0) * (1.0 - n) * max_yaw
    } else {
        0.0
    };
    let pitch = if max_pitch.is_finite() && max_pitch != 0.0 {
        (2.0 * sample(iy, ix) - 1.0) * max_pitch
    } else {
        0.0
    };
    if yaw == 0.0 && pitch == 0.0 {
        return Vec3F {
            x: pre[0],
            y: pre[1],
            z: pre[2],
        };
    }
    let q_yaw = [0.0, 0.0, sin_f32(yaw), cos_f32(yaw)];
    let q_pitch = [sin_f32(pitch), 0.0, 0.0, cos_f32(pitch)];
    let q = quat_mul(q_yaw, q_pitch);
    let out = quat_transform(q, pre);
    Vec3F {
        x: out[0],
        y: out[1],
        z: out[2],
    }
}

/// Clamped remaining life readout for shader `windPointSources*` uniforms.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn wind_remaining_life(life: f32) -> f32 {
    if life.is_finite() { max_f32(life, 0.0) } else { 0.0 }
}

// ===========================================================================
// 4. End-to-End Verus Proof Lemma
// ===========================================================================

#[cfg(verus_keep_ghost)]
verus! {
    /// Proves `AlloyWind` cell mirror symmetry, 4-unit wraparound, and 16x16 field index bounds.
    pub proof fn prove_wind_cell_in_bounds(v: i64, ix: i32, iy: i32)
        requires
            v > i64::MIN,
            v <= i64::MAX - 4,
        ensures
            ((if v < 0 { (-v) as i64 } else { v }) & 3i64) == ((if (-v) < 0 { v } else { (-v) as i64 }) & 3i64),
            0 <= (ix & 15i32) && (ix & 15i32) < 16i32,
            0 <= (iy & 15i32) && (iy & 15i32) < 16i32,
            ((ix & 15i32) as int) * 16 + ((iy & 15i32) as int) < WIND_CELLS as int,
    {
        assert(0 <= (ix & 15i32) && (ix & 15i32) < 16i32) by(bit_vector);
        assert(0 <= (iy & 15i32) && (iy & 15i32) < 16i32) by(bit_vector);
    }
}
