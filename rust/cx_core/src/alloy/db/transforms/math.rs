//! The matrices of the transform step to the last bit of `System.Numerics`: rows, the place in the fourth, nothing fused.

use crate::alloy::db::arena::layout::sqrt;
use crate::alloy::db::scene_db::types::Mat4F32;
use crate::alloy::db::scene_db::xform::xform_rot_of;

pub type V3 = [f32; 3];
/// `x`, `y`, `z`, `w`.
pub type Quat = [f32; 4];
pub type Mat = [f32; 16];

/// How far an element may be from what it was and still be the same.
const NEAR: f32 = 1e-5;

/// What a scale, a turn and a place make.
#[inline(always)]
pub fn build(s: f32, q: Quat, p: V3) -> Mat {
    let [x, y, z, w] = q;
    let (x2, y2, z2) = (x + x, y + y, z + z);
    let (xx, yy, zz) = (x * x2, y * y2, z * z2);
    let (xy, xz, yz) = (x * y2, x * z2, y * z2);
    let (wx, wy, wz) = (w * x2, w * y2, w * z2);
    [
        s * (1.0 - (yy + zz)), s * (xy + wz), s * (xz - wy), 0.0,
        s * (xy - wz), s * (1.0 - (xx + zz)), s * (yz + wx), 0.0,
        s * (xz + wy), s * (yz - wx), s * (1.0 - (xx + yy)), 0.0,
        p[0], p[1], p[2], 1.0,
    ]
}

/// `a`, then `b`.
#[inline(always)]
pub fn times(a: &Mat, b: &Mat) -> Mat {
    let mut to = [0.0; 16];
    for i in 0..4 {
        for j in 0..4 {
            to[i * 4 + j] = a[i * 4] * b[j] + a[i * 4 + 1] * b[4 + j] + a[i * 4 + 2] * b[8 + j] + a[i * 4 + 3] * b[12 + j];
        }
    }
    to
}

/// Whether every element of `a` is where that of `b` is; what is no number never is.
#[inline(always)]
pub fn near(a: &Mat, b: &Mat) -> bool {
    let mut all = true;
    for i in 0..16 {
        all &= abs(a[i] - b[i]) <= NEAR;
    }
    all
}

#[inline(always)]
pub fn abs(x: f32) -> f32 {
    f32::from_bits(x.to_bits() & 0x7fff_ffff)
}

#[inline(always)]
pub fn dot(a: V3, b: V3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

#[inline(always)]
pub fn dot4(a: Quat, b: Quat) -> f32 {
    (a[0] * b[0] + a[1] * b[1]) + (a[2] * b[2] + a[3] * b[3])
}

#[inline(always)]
pub fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

#[inline(always)]
pub fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

/// How far apart two places are, squared.
#[inline(always)]
pub fn apart(a: V3, b: V3) -> f32 {
    let d = sub(a, b);
    dot(d, d)
}

/// The scale a composed matrix has: its first row's length.
#[inline(always)]
pub fn scale_of(m: &Mat) -> f32 {
    let x = [m[0], m[1], m[2]];
    sqrt(dot(x, x))
}

#[inline(always)]
pub fn place_of(m: &Mat) -> V3 {
    [m[12], m[13], m[14]]
}

pub fn turn_of(m: &Mat) -> Quat {
    xform_rot_of(&Mat4F32 { m: *m })
}

/// The signs of the products of [`turned`], for each of `l`'s first three.
const SIGNS: [Quat; 3] = [[1.0, -1.0, 1.0, -1.0], [1.0, 1.0, -1.0, -1.0], [-1.0, 1.0, 1.0, -1.0]];

/// `r`, then `l`, the products in .NET's order.
#[cfg(target_arch = "x86_64")]
#[inline(always)]
pub fn turned(l: Quat, r: Quat) -> Quat {
    use core::arch::x86_64::{_mm_add_ps, _mm_loadu_ps, _mm_mul_ps, _mm_set1_ps, _mm_shuffle_ps, _mm_storeu_ps};
    let mut to = [0.0; 4];
    // SAFETY: SSE is part of the x86-64 baseline, and each of the arrays has four.
    unsafe {
        let (r, signs) = (_mm_loadu_ps(r.as_ptr()), SIGNS.map(|s| _mm_loadu_ps(s.as_ptr())));
        // backwards, the halves the other way round, and each two of a half
        let from = [_mm_shuffle_ps::<0x1B>(r, r), _mm_shuffle_ps::<0x4E>(r, r), _mm_shuffle_ps::<0xB1>(r, r)];
        let mut sum = _mm_mul_ps(r, _mm_set1_ps(l[3]));
        for t in 0..3 {
            sum = _mm_add_ps(sum, _mm_mul_ps(_mm_mul_ps(from[t], _mm_set1_ps(l[t])), signs[t]));
        }
        _mm_storeu_ps(to.as_mut_ptr(), sum);
    }
    to
}

#[cfg(not(target_arch = "x86_64"))]
pub use self::turned_by_ones as turned;

/// [`turned`] a number at a time.
#[cfg(any(test, not(target_arch = "x86_64")))]
pub fn turned_by_ones(l: Quat, r: Quat) -> Quat {
    const FROM: [[usize; 4]; 3] = [[3, 2, 1, 0], [2, 3, 0, 1], [1, 0, 3, 2]];
    let mut to = r.map(|c| c * l[3]);
    for (t, (signs, from)) in SIGNS.iter().zip(&FROM).enumerate() {
        for k in 0..4 {
            to[k] += r[from[k]] * l[t] * signs[k];
        }
    }
    to
}

/// `v` turned by `q`, as `Vector3.Transform` has it.
pub fn rotate(v: V3, q: Quat) -> V3 {
    let [x, y, z, _] = turned(q, turned([v[0], v[1], v[2], 1.0], [-q[0], -q[1], -q[2], q[3]]));
    [x, y, z]
}
