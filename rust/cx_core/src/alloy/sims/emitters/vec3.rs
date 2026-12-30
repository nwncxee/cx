//! Three floats and a turn, in the order of operations C# has them: a particle's last bit hangs on it.

use super::{Maths, Quat};

pub type V3 = [f32; 3];

pub const ZERO: V3 = [0.0; 3];

#[inline]
pub fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

#[inline]
pub fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

#[inline]
pub fn mul(a: V3, k: f32) -> V3 {
    [a[0] * k, a[1] * k, a[2] * k]
}

#[inline]
pub fn div(a: V3, k: f32) -> V3 {
    [a[0] / k, a[1] / k, a[2] / k]
}

#[inline]
pub fn neg(a: V3) -> V3 {
    [-a[0], -a[1], -a[2]]
}

#[inline]
pub fn dot(a: V3, b: V3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

#[inline]
pub fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

#[inline]
pub fn len2(a: V3) -> f32 {
    dot(a, a)
}

#[inline]
pub fn len<M: Maths>(a: V3) -> f32 {
    M::sqrt(len2(a))
}

/// As long as one; nothing for what has no length, or none that is a number.
#[inline]
pub fn norm<M: Maths>(a: V3) -> V3 {
    let l = len2(a);
    if l > 0.0 { mul(a, 1.0 / M::sqrt(l)) } else { ZERO }
}

/// The smaller, or what is no number, as `MathF.Min` has it.
#[inline]
pub fn least(a: f32, b: f32) -> f32 {
    if a.is_nan() || a < b { a } else { b }
}

/// The larger, or what is no number, as `MathF.Max` has it.
#[inline]
pub fn most(a: f32, b: f32) -> f32 {
    if a.is_nan() || a > b || a == b && b.is_sign_negative() { a } else { b }
}

#[inline]
pub fn abs(x: f32) -> f32 {
    f32::from_bits(x.to_bits() & 0x7fff_ffff)
}

#[inline]
pub fn turned(a: Quat, b: Quat) -> Quat {
    [
        a[0] * b[0] - a[1] * b[1] - a[2] * b[2] - a[3] * b[3],
        a[0] * b[1] + a[1] * b[0] + a[2] * b[3] - a[3] * b[2],
        a[0] * b[2] - a[1] * b[3] + a[2] * b[0] + a[3] * b[1],
        a[0] * b[3] + a[1] * b[2] - a[2] * b[1] + a[3] * b[0],
    ]
}

#[inline]
pub fn back(q: Quat) -> Quat {
    [q[0], -q[1], -q[2], -q[3]]
}

#[inline]
pub fn about<M: Maths>(axis: V3, angle: f32) -> Quat {
    let h = angle * 0.5;
    let s = M::sin(h);
    [M::cos(h), axis[0] * s, axis[1] * s, axis[2] * s]
}

/// Where a turn points what pointed up.
#[inline]
pub fn up(q: Quat) -> V3 {
    let [w, x, y, z] = q;
    [2.0 * (x * z + w * y), 2.0 * (y * z - w * x), 1.0 - 2.0 * (x * x + y * y)]
}

#[inline]
pub fn rotate(q: Quat, v: V3) -> V3 {
    let u = [q[1], q[2], q[3]];
    let t = mul(cross(u, v), 2.0);
    add(add(v, mul(t, q[0])), cross(u, t))
}

/// Something across `v`, from the axis it has least of.
pub fn across<M: Maths>(v: V3) -> V3 {
    let [x, y, z] = v.map(abs);
    let a = if x <= y && x <= z {
        [1.0, 0.0, 0.0]
    } else if y <= z {
        [0.0, 1.0, 0.0]
    } else {
        [0.0, 0.0, 1.0]
    };
    norm::<M>(cross(v, a))
}

/// The shortest turn from one direction to another; for opposite ones any that does it.
pub fn arc<M: Maths>(from: V3, to: V3) -> Quat {
    let d = dot(from, to);
    if d >= 1.0 - 1e-6 {
        return [1.0, 0.0, 0.0, 0.0];
    }
    if d <= -1.0 + 1e-6 {
        let any = across::<M>(from);
        return [0.0, any[0], any[1], any[2]];
    }
    let c = cross(from, to);
    let s = M::sqrt(2.0 * (1.0 + d));
    [s * 0.5, c[0] / s, c[1] / s, c[2] / s]
}

/// The point of the way from `a` to `b` that is nearest to `p`.
pub fn nearest(a: V3, b: V3, p: V3) -> V3 {
    let ab = sub(b, a);
    let l = len2(ab);
    if l <= 0.0 {
        return a;
    }
    let t = dot(sub(p, a), ab) / l;
    add(a, mul(ab, if t < 0.0 { 0.0 } else if t > 1.0 { 1.0 } else { t }))
}
