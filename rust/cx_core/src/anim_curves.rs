//! Verus-verified animation crossfade easing and monotone/SQUAD keyframe curve evaluation
//! (`managed/Services/Anim/CrossfadeService.cs`, `KeyCurves.cs`).

use crate::camera_drive::{abs_f32, min_f32};
use crate::pose_math::{
    q_conj, q_dot, q_neg, q_norm, q_slerp, quat_exp, quat_log, v3_add, v3_dot, v3_len,
    v3_len_sq, v3_scale, v3_sub,
};
use crate::camera_solve::{quat_mul, sqrt_f32};

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VECTOR_KEYS: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ROTATION_KEYS: u8 = 4;
pub const SAME_TIME: f32 = 1e-5;

/// Smoothstep crossfade remap inside `(0, 1)`; `0`, `1`, outside values, and `NaN` pass unchanged.
#[inline]
pub fn crossfade_ease(w: f32) -> f32 {
    if w > 0.0 && w < 1.0 {
        w * w * (3.0 - 2.0 * w)
    } else {
        w
    }
}

/// Verified bracket index after binary/linear advance `b` into key count `n`:
/// returns `Some((b - 1, b))` iff `n >= 3 && 0 < b && b < n`, guaranteeing both indices stay strictly `< n`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    ensures
        match res {
            Some((a, b2)) => n >= 3 && b > 0 && b < n && b2 == b && a + 1 == b2 && b2 < n,
            None => !(n >= 3 && b > 0 && b < n),
        }
))]
pub fn segment_indices(n: usize, b: usize) -> Option<(usize, usize)> {
    if n >= 3 && b > 0 && b < n {
        Some((b - 1, b))
    } else {
        None
    }
}

/// Verified previous-key index for key `k` in a track of `n >= 3` keys.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    requires
        n >= 3,
        k < n,
    ensures
        match res {
            Some(idx) => idx < n,
            None => true,
        }
))]
pub fn before_key_index(n: usize, k: usize, is_loop: bool) -> Option<usize> {
    if k > 0 {
        Some(k - 1)
    } else if is_loop {
        Some(n - 2)
    } else {
        None
    }
}

/// Verified next-key index for key `k` in a track of `n >= 3` keys.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    requires
        n >= 3,
        k < n,
    ensures
        match res {
            Some(idx) => idx < n,
            None => true,
        }
))]
pub fn after_key_index(n: usize, k: usize, is_loop: bool) -> Option<usize> {
    if k + 1 < n {
        Some(k + 1)
    } else if is_loop {
        Some(1)
    } else {
        None
    }
}

#[inline]
pub fn find_segment(times: &[f32], n: usize, t: f32) -> Option<(usize, f32)> {
    if n < 3 || times.len() < n {
        return None;
    }
    let mut b = 0usize;
    while b < n && t > times[b] {
        b += 1;
    }
    let (a, b2) = segment_indices(n, b)?;
    let u = (t - times[a]) / (times[b2] - times[a]);
    Some((a, u))
}

#[inline]
fn before_step(times: &[f32], n: usize, k: usize, is_loop: bool) -> Option<(usize, f32)> {
    let idx = before_key_index(n, k, is_loop)?;
    let h = if k > 0 {
        times[k] - times[idx]
    } else {
        times[n - 1] - times[idx]
    };
    (h > SAME_TIME).then_some((idx, h))
}

#[inline]
fn after_step(times: &[f32], n: usize, k: usize, is_loop: bool) -> Option<(usize, f32)> {
    let idx = after_key_index(n, k, is_loop)?;
    let h = if k + 1 < n {
        times[idx] - times[k]
    } else {
        times[1] - times[0]
    };
    (h > SAME_TIME).then_some((idx, h))
}

#[inline]
fn slope_axis(d0: f32, h0: f32, d1: f32, h1: f32) -> f32 {
    if d0 * d1 <= 0.0 {
        return 0.0;
    }
    let w0 = 2.0 * h1 + h0;
    let w1 = h1 + 2.0 * h0;
    (w0 + w1) / (w0 / d0 + w1 / d1)
}

/// Fritsch-Butland monotone cubic slope per component (`KeyCurveService.Slope`).
#[inline]
pub fn slope_vec3(d0: [f32; 3], h0: f32, d1: [f32; 3], h1: f32) -> [f32; 3] {
    [
        slope_axis(d0[0], h0, d1[0], h1),
        slope_axis(d0[1], h0, d1[1], h1),
        slope_axis(d0[2], h0, d1[2], h1),
    ]
}

/// Time-weighted spin at a keyframe (`KeyCurveService.Spin`).
#[inline]
pub fn spin_vec3(back: [f32; 3], hb: f32, on: [f32; 3], ho: f32) -> [f32; 3] {
    let vb = v3_scale(back, -1.0 / hb);
    let vo = v3_scale(on, 1.0 / ho);
    if v3_dot(vb, vo) <= 0.0 {
        return [0.0, 0.0, 0.0];
    }
    let w = v3_scale(v3_add(v3_scale(vb, ho), v3_scale(vo, hb)), 1.0 / (hb + ho));
    let cap = 3.0 * sqrt_f32(min_f32(v3_len_sq(vb), v3_len_sq(vo)));
    let len = v3_len(w);
    if len > cap {
        v3_scale(w, cap / len)
    } else {
        w
    }
}

#[inline]
fn vec3_at(values: &[f32], idx: usize) -> [f32; 3] {
    let o = idx * 3;
    [values[o], values[o + 1], values[o + 2]]
}

#[inline]
fn quat_at(values: &[f32], idx: usize) -> [f32; 4] {
    let o = idx * 4;
    [values[o], values[o + 1], values[o + 2], values[o + 3]]
}

/// Monotone cubic Hermite position track evaluation (`KeyCurveService.Position`).
pub fn eval_position(times: &[f32], values: &[f32], n: usize, t: f32) -> Option<[f32; 3]> {
    if values.len() < n.saturating_mul(3) {
        return None;
    }
    let (a, u) = find_segment(times, n, t)?;
    let p0 = vec3_at(values, 0);
    let pn = vec3_at(values, n - 1);
    let is_loop = p0 == pn;
    let h = times[a + 1] - times[a];
    let pa = vec3_at(values, a);
    let pb = vec3_at(values, a + 1);
    let d = v3_scale(v3_sub(pb, pa), 1.0 / h);
    let m0 = match before_step(times, n, a, is_loop) {
        Some((i, hb)) => slope_vec3(v3_scale(v3_sub(pa, vec3_at(values, i)), 1.0 / hb), hb, d, h),
        None => d,
    };
    let m1 = match after_step(times, n, a + 1, is_loop) {
        Some((j, ha)) => slope_vec3(d, h, v3_scale(v3_sub(vec3_at(values, j), pb), 1.0 / ha), ha),
        None => d,
    };
    let u2 = u * u;
    let u3 = u2 * u;
    let t0 = v3_scale(pa, 2.0 * u3 - 3.0 * u2 + 1.0);
    let t1 = v3_scale(m0, (u3 - 2.0 * u2 + u) * h);
    let t2 = v3_scale(pb, 3.0 * u2 - 2.0 * u3);
    let t3 = v3_scale(m1, (u3 - u2) * h);
    Some(v3_add(v3_add(t0, t1), v3_add(t2, t3)))
}

/// SQUAD quaternion track evaluation (`KeyCurveService.Turn`), returning XYZW.
pub fn eval_turn(times: &[f32], values: &[f32], n: usize, t: f32) -> Option<[f32; 4]> {
    if values.len() < n.saturating_mul(4) {
        return None;
    }
    let (a, u) = find_segment(times, n, t)?;
    let k0 = quat_at(values, 0);
    let kn = quat_at(values, n - 1);
    let is_loop = abs_f32(q_dot(k0, kn)) >= 1.0 - 1e-6;
    let h = times[a + 1] - times[a];
    let q0 = q_norm(quat_at(values, a));
    let mut q1 = q_norm(quat_at(values, a + 1));
    if q_dot(q0, q1) < 0.0 {
        q1 = q_neg(q1);
    }
    let back0 = q_conj(q0);
    let back1 = q_conj(q1);
    let l = quat_log(quat_mul(back0, q1));
    let w0 = match before_step(times, n, a, is_loop) {
        Some((i, hb)) => spin_vec3(quat_log(quat_mul(back0, quat_at(values, i))), hb, l, h),
        None => v3_scale(l, 1.0 / h),
    };
    let w1 = match after_step(times, n, a + 1, is_loop) {
        Some((j, ha)) => spin_vec3(v3_scale(l, -1.0), h, quat_log(quat_mul(back1, quat_at(values, j))), ha),
        None => v3_scale(l, 1.0 / h),
    };
    let s0 = quat_mul(q0, quat_exp(v3_scale(v3_sub(v3_scale(w0, h), l), 0.5)));
    let s1 = quat_mul(q1, quat_exp(v3_scale(v3_sub(l, v3_scale(w1, h)), 0.5)));
    let q = q_slerp(q_slerp(q0, q1, u), q_slerp(s0, s1, u), 2.0 * u * (1.0 - u));
    Some(q_norm(q))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pose_math::q_from_axis_angle;

    #[test]
    fn crossfade_ease_properties() {
        assert_eq!(crossfade_ease(0.0), 0.0);
        assert_eq!(crossfade_ease(1.0), 1.0);
        assert_eq!(crossfade_ease(0.5), 0.5);
        assert_eq!(crossfade_ease(-0.25), -0.25);
        assert_eq!(crossfade_ease(1.5), 1.5);
        assert!(crossfade_ease(f32::NAN).is_nan());
    }

    #[test]
    fn position_hold_and_monotone() {
        let times = [0.0f32, 1.0, 2.0, 3.0];
        let vals = [0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0];
        let p = eval_position(&times, &vals, 4, 1.5).unwrap();
        assert!((p[0] - 1.0).abs() < 1e-5);
        assert!(eval_position(&times, &vals, 2, 0.5).is_none());
        assert!(eval_position(&times, &vals, 4, 0.0).is_none());
    }

    #[test]
    fn turn_hold_and_sign_invariance() {
        let times = [0.0f32, 1.0, 2.0, 3.0];
        let qz = |a: f32| q_from_axis_angle([0.0, 0.0, 1.0], a);
        let qk = [qz(0.0), qz(0.5), qz(0.5), qz(0.0)];
        let flat = [
            qk[0][0], qk[0][1], qk[0][2], qk[0][3],
            qk[1][0], qk[1][1], qk[1][2], qk[1][3],
            qk[2][0], qk[2][1], qk[2][2], qk[2][3],
            qk[3][0], qk[3][1], qk[3][2], qk[3][3],
        ];
        let mut r = eval_turn(&times, &flat, 4, 1.5).unwrap();
        if r[3] < 0.0 {
            r = q_neg(r);
        }
        let ang = 2.0 * crate::camera_drive::atan2_f32(r[2], r[3]);
        assert!((ang - 0.5).abs() < 1e-4);
    }
}
