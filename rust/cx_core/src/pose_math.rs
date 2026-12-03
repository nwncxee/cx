//! Pure `#![no_std]` procedural pose mathematics and Verus-verified spring/substep bounds
//! (`managed/Services/Anim/PoseMath.cs`).

use crate::camera_drive::{
    abs_f32 as drive_abs_f32, atan2_f32 as drive_atan2_f32, clamp_f32 as drive_clamp_f32,
    cos_f32 as drive_cos_f32, max_f32 as drive_max_f32, min_f32 as drive_min_f32,
    round_ties_even_f32, sin_f32 as drive_sin_f32,
};

#[inline]
pub fn abs_f32(x: f32) -> f32 {
    drive_abs_f32(x)
}

#[inline]
pub fn sin_f32(rad: f32) -> f32 {
    drive_sin_f32(rad)
}

#[inline]
pub fn cos_f32(rad: f32) -> f32 {
    drive_cos_f32(rad)
}

#[inline]
pub fn atan2_f32(y: f32, x: f32) -> f32 {
    drive_atan2_f32(y, x)
}

#[inline]
pub fn clamp_f32(v: f32, lo: f32, hi: f32) -> f32 {
    drive_clamp_f32(v, lo, hi)
}

#[inline]
pub fn max_f32(a: f32, b: f32) -> f32 {
    drive_max_f32(a, b)
}

#[inline]
pub fn min_f32(a: f32, b: f32) -> f32 {
    drive_min_f32(a, b)
}
use crate::camera_solve::{asin_f32, quat_transform, sqrt_f32};
use crate::day_night::acos_f32;
use crate::nui_scrollbars::floor_f32;

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

pub const WOBBLE_STEP: f32 = 1.0 / 120.0;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WOBBLE_MAX_STEPS: usize = 12;

pub const POLE_FORWARD: f32 = 0.4;
pub const POLE_BLEND: f32 = 0.1;
pub const SOFT_REACH: f32 = 0.06;
pub const QUAT_ID_XYZW: [f32; 4] = [0.0, 0.0, 0.0, 1.0];

/// Convert engine `(w, x, y, z)` quaternion to XYZW `(x, y, z, w)`.
#[inline]
pub const fn quat_wxyz_to_xyzw(q: [f32; 4]) -> [f32; 4] {
    [q[1], q[2], q[3], q[0]]
}

/// Convert XYZW `(x, y, z, w)` quaternion to engine `(w, x, y, z)`.
#[inline]
pub const fn quat_xyzw_to_wxyz(q: [f32; 4]) -> [f32; 4] {
    [q[3], q[0], q[1], q[2]]
}

#[inline]
pub fn copy_sign_f32(mag: f32, sign: f32) -> f32 {
    f32::from_bits((mag.to_bits() & 0x7fff_ffff) | (sign.to_bits() & 0x8000_0000))
}

#[inline]
pub fn ceil_f32(x: f32) -> f32 {
    if !x.is_finite() {
        x
    } else {
        -floor_f32(-x)
    }
}

#[inline]
pub fn ieee_remainder_f32(x: f32, y: f32) -> f32 {
    x - y * round_ties_even_f32(x / y)
}

/// Pure `#![no_std]` `e^x` using range reduction `x = k * ln(2) + r` in `f64`.
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn exp_f32(x: f32) -> f32 {
    let xd = x as f64;
    if xd.is_nan() {
        return f32::NAN;
    }
    if xd > 89.0 {
        return f32::INFINITY;
    }
    if xd < -104.0 {
        return 0.0;
    }
    const LN2: f64 = core::f64::consts::LN_2;
    const INV_LN2: f64 = core::f64::consts::LOG2_E;
    let kf = xd * INV_LN2;
    let k = if kf >= 0.0 {
        (kf + 0.5) as i32
    } else {
        (kf - 0.5) as i32
    };
    let r = xd - (k as f64) * LN2;
    let mut sum = 1.0;
    let mut term = 1.0;
    let mut n = 1i32;
    while n <= 12 {
        term *= r / (n as f64);
        sum += term;
        n += 1;
    }
    let scaled = if k >= 0 {
        sum * f64::from_bits(((1023 + k) as u64) << 52)
    } else if k > -1023 {
        sum * f64::from_bits(((1023 + k) as u64) << 52)
    } else {
        0.0
    };
    scaled as f32
}

#[inline]
pub fn v3_add(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

#[inline]
pub fn v3_sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

#[inline]
pub fn v3_scale(a: [f32; 3], s: f32) -> [f32; 3] {
    [a[0] * s, a[1] * s, a[2] * s]
}

#[inline]
pub fn v3_dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

#[inline]
pub fn v3_cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

#[inline]
pub fn v3_len_sq(a: [f32; 3]) -> f32 {
    v3_dot(a, a)
}

#[inline]
pub fn v3_len(a: [f32; 3]) -> f32 {
    sqrt_f32(v3_len_sq(a))
}

#[inline]
pub fn v3_dist(a: [f32; 3], b: [f32; 3]) -> f32 {
    v3_len(v3_sub(a, b))
}

#[inline]
pub fn v3_norm(a: [f32; 3]) -> [f32; 3] {
    let l = v3_len(a);
    if l > 0.0 {
        v3_scale(a, 1.0 / l)
    } else {
        [0.0, 0.0, 0.0]
    }
}

#[inline]
pub fn q_dot(a: [f32; 4], b: [f32; 4]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2] + a[3] * b[3]
}

#[inline]
pub fn q_conj(q: [f32; 4]) -> [f32; 4] {
    [-q[0], -q[1], -q[2], q[3]]
}

#[inline]
pub fn q_neg(q: [f32; 4]) -> [f32; 4] {
    [-q[0], -q[1], -q[2], -q[3]]
}

#[inline]
pub fn q_norm(q: [f32; 4]) -> [f32; 4] {
    let lsq = q_dot(q, q);
    if lsq <= 0.0 {
        return QUAT_ID_XYZW;
    }
    let inv = 1.0 / sqrt_f32(lsq);
    [q[0] * inv, q[1] * inv, q[2] * inv, q[3] * inv]
}

#[inline]
pub fn q_from_axis_angle(axis_unit: [f32; 3], angle: f32) -> [f32; 4] {
    let half = angle * 0.5;
    let s = sin_f32(half);
    let c = cos_f32(half);
    [axis_unit[0] * s, axis_unit[1] * s, axis_unit[2] * s, c]
}

/// Shortest-path unit quaternion slerp matching `System.Numerics.Quaternion.Slerp`.
#[inline]
pub fn q_slerp(a: [f32; 4], b: [f32; 4], t: f32) -> [f32; 4] {
    let mut cos_omega = q_dot(a, b);
    let mut b2 = b;
    if cos_omega < 0.0 {
        cos_omega = -cos_omega;
        b2 = q_neg(b2);
    }
    let (s0, s1) = if cos_omega > 1.0 - 1e-6 {
        (1.0 - t, t)
    } else {
        let omega = acos_f32(clamp_f32(cos_omega, -1.0, 1.0));
        let inv_sin = 1.0 / sin_f32(omega);
        (sin_f32((1.0 - t) * omega) * inv_sin, sin_f32(t * omega) * inv_sin)
    };
    [
        s0 * a[0] + s1 * b2[0],
        s0 * a[1] + s1 * b2[1],
        s0 * a[2] + s1 * b2[2],
        s0 * a[3] + s1 * b2[3],
    ]
}

/// Verified substep count decision for underdamped flinch integration: either resets (`0`) or runs `1..=WOBBLE_MAX_STEPS`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    ensures
        res <= WOBBLE_MAX_STEPS,
        !dt_positive || raw_steps <= 0 || raw_steps > WOBBLE_MAX_STEPS as i32 ==> res == 0,
        dt_positive && raw_steps > 0 && raw_steps <= WOBBLE_MAX_STEPS as i32 ==> res == raw_steps as usize,
))]
pub fn wobble_substeps(dt_positive: bool, raw_steps: i32) -> usize {
    if !dt_positive || raw_steps <= 0 || raw_steps > WOBBLE_MAX_STEPS as i32 {
        0
    } else {
        raw_steps as usize
    }
}

/// Game Programming Gems 4 SmoothCD critically damped spring step (`PoseMath.Smooth`).
#[inline]
pub fn smooth_cd(x: f32, v: f32, target: f32, dt: f32, time: f32) -> (f32, f32) {
    let omega = 2.0 / time;
    let k = omega * dt;
    let e = 1.0 / (1.0 + k + 0.48 * k * k + 0.235 * k * k * k);
    let change = x - target;
    let temp = (v + omega * change) * dt;
    let new_v = (v - omega * temp) * e;
    let new_x = target + (change + temp) * e;
    (new_x, new_v)
}

#[inline]
pub fn smooth_cd_vec2(x: [f32; 2], v: [f32; 2], target: [f32; 2], dt: f32, time: f32) -> ([f32; 2], [f32; 2]) {
    let (x0, v0) = smooth_cd(x[0], v[0], target[0], dt, time);
    let (x1, v1) = smooth_cd(x[1], v[1], target[1], dt, time);
    ([x0, x1], [v0, v1])
}

/// Underdamped spring toward 0 (`PoseMath.Wobble`).
#[inline]
pub fn wobble_cd(mut x: f32, mut v: f32, omega: f32, zeta: f32, dt: f32) -> (f32, f32) {
    if !(dt > 0.0) {
        return (x, v);
    }
    let raw = ceil_f32(dt / WOBBLE_STEP);
    let raw_i = if !raw.is_finite() || raw > (WOBBLE_MAX_STEPS as f32) {
        (WOBBLE_MAX_STEPS as i32) + 1
    } else if raw < 1.0 {
        1
    } else {
        raw as i32
    };
    let n = wobble_substeps(true, raw_i);
    if n == 0 {
        return (0.0, 0.0);
    }
    let h = dt / (n as f32);
    let mut i = 0usize;
    while i < n {
        v += (-omega * omega * x - 2.0 * zeta * omega * v) * h;
        x += v * h;
        i += 1;
    }
    (x, v)
}

#[inline]
pub fn wobble_cd_vec2(x: [f32; 2], v: [f32; 2], omega: f32, zeta: f32, dt: f32) -> ([f32; 2], [f32; 2]) {
    let (x0, v0) = wobble_cd(x[0], v[0], omega, zeta, dt);
    let (x1, v1) = wobble_cd(x[1], v[1], omega, zeta, dt);
    ([x0, x1], [v0, v1])
}

/// Soft IK reach easing (`PoseMath.Soften`).
#[inline]
pub fn soften_reach(c: f32, animated: f32, reach: f32) -> f32 {
    let start = max_f32(reach * (1.0 - SOFT_REACH), animated);
    let soft = reach - start;
    if c <= start || soft < 1e-5 {
        return c;
    }
    start + soft * (1.0 - exp_f32(-(c - start) / soft))
}

/// Shortest rotation taking `u` onto `v`, XYZW (`PoseMath.Arc`).
#[inline]
pub fn arc_quat(u: [f32; 3], v: [f32; 3]) -> [f32; 4] {
    let u = v3_norm(u);
    let v = v3_norm(v);
    let d = v3_dot(u, v);
    if d > 0.999999 {
        return QUAT_ID_XYZW;
    }
    if d < -0.999999 {
        let pick = if abs_f32(u[0]) < 0.9 {
            [1.0, 0.0, 0.0]
        } else {
            [0.0, 1.0, 0.0]
        };
        let axis = v3_norm(v3_cross(pick, u));
        return q_from_axis_angle(axis, core::f32::consts::PI);
    }
    let c = v3_cross(u, v);
    q_norm([c[0], c[1], c[2], 1.0 + d])
}

/// Axis-angle tip rotation `r * right + f * fwd` (`PoseMath.Tip`).
#[inline]
pub fn tip_quat(right: [f32; 3], fwd: [f32; 3], r: f32, f: f32) -> [f32; 4] {
    let axis = v3_add(v3_scale(right, r), v3_scale(fwd, f));
    let angle = v3_len(axis);
    if angle < 1e-6 {
        QUAT_ID_XYZW
    } else {
        q_from_axis_angle(v3_scale(axis, 1.0 / angle), angle)
    }
}

/// Shortest-arc rotation vector (`PoseMath.Log`).
#[inline]
pub fn quat_log(mut q: [f32; 4]) -> [f32; 3] {
    if q[3] < 0.0 {
        q = q_neg(q);
    }
    let v = [q[0], q[1], q[2]];
    let s = v3_len(v);
    if s < 1e-7 {
        v3_scale(v, 2.0)
    } else {
        v3_scale(v, 2.0 * atan2_f32(s, q[3]) / s)
    }
}

/// Quaternion from rotation vector (`PoseMath.Exp`), inverse of [`quat_log`].
#[inline]
pub fn quat_exp(r: [f32; 3]) -> [f32; 4] {
    let a = v3_len(r);
    if a < 1e-7 {
        q_norm([0.5 * r[0], 0.5 * r[1], 0.5 * r[2], 1.0])
    } else {
        q_from_axis_angle(v3_scale(r, 1.0 / a), a)
    }
}

/// Two-bone world-space IK solve (`PoseMath.TwoBone`), returning XYZW `(r1, r2)` if non-degenerate.
pub fn two_bone_ik(
    h: [f32; 3],
    k: [f32; 3],
    a: [f32; 3],
    t: [f32; 3],
    fwd: [f32; 3],
) -> Option<([f32; 4], [f32; 4])> {
    let la = v3_dist(h, k);
    let lb = v3_dist(k, a);
    let d = v3_sub(t, h);
    let mut c = v3_len(d);
    if la < 1e-4 || lb < 1e-4 || c < 1e-4 {
        return None;
    }
    let dir = v3_scale(d, 1.0 / c);
    c = soften_reach(c, v3_dist(h, a), la + lb);
    c = clamp_f32(c, abs_f32(la - lb) + 1e-4, la + lb - 1e-4);

    let line = v3_sub(a, h);
    let kh = v3_sub(k, h);
    let proj = v3_dot(kh, line) / max_f32(v3_len_sq(line), 1e-12);
    let bulge = v3_sub(kh, v3_scale(line, proj));
    let w = POLE_FORWARD * (la + lb) * min_f32(1.0, v3_dist(t, a) / (POLE_BLEND * (la + lb)));
    let mut pole = v3_add(bulge, v3_scale(fwd, w));
    pole = v3_sub(pole, v3_scale(dir, v3_dot(pole, dir)));
    if v3_len_sq(pole) < 1e-12 {
        pole = v3_sub(fwd, v3_scale(dir, v3_dot(fwd, dir)));
        if v3_len_sq(pole) < 1e-12 {
            return None;
        }
    }
    pole = v3_norm(pole);

    let cos_a = clamp_f32((la * la + c * c - lb * lb) / (2.0 * la * c), -1.0, 1.0);
    let sin_a = sqrt_f32(max_f32(0.0, 1.0 - cos_a * cos_a));
    let knee = v3_add(h, v3_scale(v3_add(v3_scale(dir, cos_a), v3_scale(pole, sin_a)), la));
    let r1 = arc_quat(kh, v3_sub(knee, h));
    let a1 = v3_add(h, quat_transform(r1, v3_sub(a, h)));
    let r2 = arc_quat(v3_sub(a1, knee), v3_sub(v3_add(h, v3_scale(dir, c)), knee));
    Some((r1, r2))
}

#[inline]
pub fn asin_clamped_f32(x: f32) -> f32 {
    asin_f32(x)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exp_and_log_roundtrip() {
        let e = exp_f32(0.0);
        assert!((e - 1.0).abs() < 1e-6);
        assert!((exp_f32(-1.0) - (-1.0f32).exp()).abs() < 1e-6);
        assert!((exp_f32(2.5) - 2.5f32.exp()).abs() < 1e-5);

        let r = [0.2, -0.35, 0.5];
        let q = quat_exp(r);
        let r2 = quat_log(q);
        for i in 0..3 {
            assert!((r[i] - r2[i]).abs() < 1e-5);
        }
    }

    #[test]
    fn two_bone_reaches_target_in_soft_range() {
        let h = [0.0, 0.0, 1.0];
        let k = [0.0, 0.05, 0.5];
        let a = [0.0, 0.0, 0.0];
        let t = [0.0, 0.0, 0.2];
        let (r1, r2) = two_bone_ik(h, k, a, t, [0.0, 1.0, 0.0]).expect("valid IK");
        let k1 = v3_add(h, quat_transform(r1, v3_sub(k, h)));
        let a1 = v3_add(h, quat_transform(r1, v3_sub(a, h)));
        let a2 = v3_add(k1, quat_transform(r2, v3_sub(a1, k1)));
        assert!(v3_dist(a2, t) < 1e-3);
    }

    #[test]
    fn wobble_zero_and_large_dt_behave() {
        assert_eq!(wobble_substeps(false, 1), 0);
        assert_eq!(wobble_substeps(true, 13), 0);
        assert_eq!(wobble_substeps(true, 4), 4);
        assert_eq!(wobble_cd(0.5, 1.0, 10.0, 0.4, 0.0), (0.5, 1.0));
        assert_eq!(wobble_cd(0.5, 1.0, 10.0, 0.4, 0.5), (0.0, 0.0));
    }
}
