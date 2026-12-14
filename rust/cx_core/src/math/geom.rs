//! Pure `#![no_std]` 3D vector and XYZW quaternion math primitives (external to Verus).

use super::scalar::{acos_f32, clamp_f32, cos_f32, sin_f32, sqrt_f32};

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

pub const QUAT_ID_XYZW: [f32; 4] = [0.0, 0.0, 0.0, 1.0];

/// Convert engine `(w, x, y, z)` quaternion to XYZW `(x, y, z, w)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub const fn quat_wxyz_to_xyzw(q: [f32; 4]) -> [f32; 4] {
    [q[1], q[2], q[3], q[0]]
}

/// Convert XYZW `(x, y, z, w)` quaternion to engine `(w, x, y, z)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub const fn quat_xyzw_to_wxyz(q: [f32; 4]) -> [f32; 4] {
    [q[3], q[0], q[1], q[2]]
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn v3_add(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn v3_sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn v3_scale(a: [f32; 3], s: f32) -> [f32; 3] {
    [a[0] * s, a[1] * s, a[2] * s]
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn v3_dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn v3_cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn v3_len_sq(a: [f32; 3]) -> f32 {
    v3_dot(a, a)
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn v3_len(a: [f32; 3]) -> f32 {
    sqrt_f32(v3_len_sq(a))
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn v3_dist(a: [f32; 3], b: [f32; 3]) -> f32 {
    v3_len(v3_sub(a, b))
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn v3_norm(a: [f32; 3]) -> [f32; 3] {
    let l = v3_len(a);
    if l > 0.0 {
        v3_scale(a, 1.0 / l)
    } else {
        [0.0, 0.0, 0.0]
    }
}

/// Hamilton product on XYZW `[x, y, z, w]`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn quat_mul(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    [
        a[3] * b[0] + a[0] * b[3] + a[1] * b[2] - a[2] * b[1],
        a[3] * b[1] - a[0] * b[2] + a[1] * b[3] + a[2] * b[0],
        a[3] * b[2] + a[0] * b[1] - a[1] * b[0] + a[2] * b[3],
        a[3] * b[3] - a[0] * b[0] - a[1] * b[1] - a[2] * b[2],
    ]
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn quat_transform(q: [f32; 4], v: [f32; 3]) -> [f32; 3] {
    let tx = 2.0 * (q[1] * v[2] - q[2] * v[1]);
    let ty = 2.0 * (q[2] * v[0] - q[0] * v[2]);
    let tz = 2.0 * (q[0] * v[1] - q[1] * v[0]);
    [
        v[0] + q[3] * tx + (q[1] * tz - q[2] * ty),
        v[1] + q[3] * ty + (q[2] * tx - q[0] * tz),
        v[2] + q[3] * tz + (q[0] * ty - q[1] * tx),
    ]
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn quat_forward(q: [f32; 4]) -> [f32; 3] {
    [
        2.0 * (q[0] * q[2] + q[3] * q[1]),
        2.0 * (q[1] * q[2] - q[3] * q[0]),
        1.0 - 2.0 * (q[0] * q[0] + q[1] * q[1]),
    ]
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn quat_right(q: [f32; 4]) -> [f32; 3] {
    [
        1.0 - 2.0 * (q[1] * q[1] + q[2] * q[2]),
        2.0 * (q[0] * q[1] + q[3] * q[2]),
        2.0 * (q[0] * q[2] - q[3] * q[1]),
    ]
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn quat_y_axis(q: [f32; 4]) -> [f32; 3] {
    [
        2.0 * (q[0] * q[1] - q[3] * q[2]),
        1.0 - 2.0 * (q[0] * q[0] + q[2] * q[2]),
        2.0 * (q[1] * q[2] + q[3] * q[0]),
    ]
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn q_dot(a: [f32; 4], b: [f32; 4]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2] + a[3] * b[3]
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn q_conj(q: [f32; 4]) -> [f32; 4] {
    [-q[0], -q[1], -q[2], q[3]]
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn q_neg(q: [f32; 4]) -> [f32; 4] {
    [-q[0], -q[1], -q[2], -q[3]]
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn q_norm(q: [f32; 4]) -> [f32; 4] {
    let lsq = q_dot(q, q);
    if lsq <= 0.0 {
        return QUAT_ID_XYZW;
    }
    let inv = 1.0 / sqrt_f32(lsq);
    [q[0] * inv, q[1] * inv, q[2] * inv, q[3] * inv]
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn q_from_axis_angle(axis_unit: [f32; 3], angle: f32) -> [f32; 4] {
    let half = angle * 0.5;
    let s = sin_f32(half);
    let c = cos_f32(half);
    [axis_unit[0] * s, axis_unit[1] * s, axis_unit[2] * s, c]
}

/// Shortest-path unit quaternion slerp matching `System.Numerics.Quaternion.Slerp`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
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
