//! The curve through the keys of a track that is no Bezier one and has three of them or more: a monotone cubic for places, a turn blended
//! between two blends (SQUAD) for turns. It passes through every key, does not overshoot, and leaves the last key of a loop as fast as it
//! enters the first.
//!
//! Every operation is in the order `System.Numerics` has it, for the poses are compared to the last bit.

use alloc::vec::Vec;

use super::Maths;
use crate::alloy::db::arena::layout::sqrt;
use crate::alloy::db::transforms::{Quat, V3, math};

/// Times closer than this are one.
const SAME_TIME: f32 = 1e-5;
const WHOLE: f32 = 1.0 - 1e-6;
const STILL: Quat = [0.0, 0.0, 0.0, 1.0];

/// Two keys of a place and how fast it passes them.
#[derive(Clone, Copy, Debug, Default)]
#[repr(C)]
pub struct Bend {
    from: V3,
    leaves: V3,
    to: V3,
    enters: V3,
}

/// Two keys of a turn, both on the same side, and the two it is bent by. One cache line.
#[derive(Clone, Copy, Debug, Default)]
#[repr(C, align(64))]
pub struct Turn {
    from: Quat,
    to: Quat,
    leaves: Quat,
    enters: Quat,
}

#[inline(always)]
fn scaled(v: V3, by: f32) -> V3 {
    v.map(|c| c * by)
}

#[inline(always)]
fn negated(q: Quat) -> Quat {
    q.map(|c| -c)
}

fn slope(d0: f32, h0: f32, d1: f32, h1: f32) -> f32 {
    if d0 * d1 <= 0.0 {
        return 0.0;
    }
    let w0 = 2.0 * h1 + h0;
    let w1 = h1 + 2.0 * h0;
    (w0 + w1) / (w0 / d0 + w1 / d1)
}

fn slopes(d0: V3, h0: f32, d1: V3, h1: f32) -> V3 {
    core::array::from_fn(|k| slope(d0[k], h0, d1[k], h1))
}

/// Which key comes before key `a` and which after key `b`, round the loop when it is one.
fn beside(a: usize, n: usize, is_loop: bool) -> (Option<usize>, Option<usize>) {
    let before = if a > 0 { Some(a - 1) } else { is_loop.then(|| n - 2) };
    let after = if a + 2 < n { Some(a + 2) } else { is_loop.then_some(1) };
    (before, after)
}

/// How long it takes from the key before `a` to `a`, and from key `a + 1` to the one after it.
fn spans(times: &[f32], a: usize) -> (f32, f32) {
    let n = times.len();
    let before = if a > 0 { times[a] - times[a - 1] } else { times[n - 1] - times[n - 2] };
    let after = if a + 2 < n { times[a + 2] - times[a + 1] } else { times[1] - times[0] };
    (before, after)
}

/// The curve of a place through `keys`, three numbers for each of `times`, of which there are three or more.
pub fn bends(times: &[f32], keys: &[f32], into: &mut Vec<Bend>) {
    let n = times.len();
    let key = |k: usize| -> V3 { [keys[3 * k], keys[3 * k + 1], keys[3 * k + 2]] };
    let is_loop = key(0) == key(n - 1);
    for a in 0..n - 1 {
        let (from, to) = (key(a), key(a + 1));
        let mut bend = Bend { from, to, ..Bend::default() };
        let h = times[a + 1] - times[a];
        if h > 0.0 {
            let d = scaled(math::sub(to, from), 1.0 / h);
            let ((before, after), (hb, ha)) = (beside(a, n, is_loop), spans(times, a));
            bend.leaves = match before {
                Some(b) if hb > SAME_TIME => slopes(scaled(math::sub(from, key(b)), 1.0 / hb), hb, d, h),
                _ => d,
            };
            bend.enters = match after {
                Some(b) if ha > SAME_TIME => slopes(d, h, scaled(math::sub(key(b), to), 1.0 / ha), ha),
                _ => d,
            };
        }
        into.push(bend);
    }
}

fn unit(q: Quat) -> Quat {
    let lsq = math::dot4(q, q);
    if lsq <= 0.0 {
        return STILL;
    }
    let inv = 1.0 / sqrt(lsq);
    q.map(|c| c * inv)
}

fn length(v: V3) -> f32 {
    sqrt(math::dot(v, v))
}

fn log<M: Maths>(q: Quat) -> V3 {
    let q = if q[3] < 0.0 { negated(q) } else { q };
    let v = [q[0], q[1], q[2]];
    let s = length(v);
    if s < 1e-7 {
        return scaled(v, 2.0);
    }
    scaled(v, 2.0 * M::atan2(s, q[3]) / s)
}

fn exp<M: Maths>(r: V3) -> Quat {
    let a = length(r);
    if a < 1e-7 {
        return unit([0.5 * r[0], 0.5 * r[1], 0.5 * r[2], 1.0]);
    }
    let half = a * 0.5;
    let k = M::sin(half) / a;
    [r[0] * k, r[1] * k, r[2] * k, M::cos(half)]
}

/// How fast it spins at a key that it reaches by `back`, seen from the key, and leaves by `on`.
fn spin(back: V3, hb: f32, on: V3, ho: f32) -> V3 {
    let vb = scaled(back, -1.0 / hb);
    let vo = scaled(on, 1.0 / ho);
    if math::dot(vb, vo) <= 0.0 {
        return [0.0; 3];
    }
    let w = scaled(math::add(scaled(vb, ho), scaled(vo, hb)), 1.0 / (hb + ho));
    let cap = 3.0 * sqrt(least(math::dot(vb, vb), math::dot(vo, vo)));
    let len = length(w);
    if len > cap { scaled(w, cap / len) } else { w }
}

/// The smaller of two that are no less than nothing, and what is no number before either.
fn least(a: f32, b: f32) -> f32 {
    if a < b || a.is_nan() { a } else { b }
}

/// The curve of a turn through `keys`, four numbers for each of `times`, of which there are three or more.
pub fn turns<M: Maths>(times: &[f32], keys: &[f32], into: &mut Vec<Turn>) {
    let n = times.len();
    let stated = |k: usize| -> Quat { [keys[4 * k], keys[4 * k + 1], keys[4 * k + 2], keys[4 * k + 3]] };
    let is_loop = math::abs(math::dot4(stated(0), stated(n - 1))) >= WHOLE;
    let mut from = unit(stated(0));
    for a in 0..n - 1 {
        let mut to = unit(stated(a + 1));
        if math::dot4(from, to) < 0.0 {
            to = negated(to);
        }
        let mut turn = Turn { from, to, ..Turn::default() };
        let h = times[a + 1] - times[a];
        if h > 0.0 {
            let (back0, back1) = (conjugate(from), conjugate(to));
            let l = log::<M>(math::turned(back0, to));
            let ((before, after), (hb, ha)) = (beside(a, n, is_loop), spans(times, a));
            let even = scaled(l, 1.0 / h);
            let w0 = match before {
                Some(b) if hb > SAME_TIME => spin(log::<M>(math::turned(back0, stated(b))), hb, l, h),
                _ => even,
            };
            let w1 = match after {
                Some(b) if ha > SAME_TIME => spin(l.map(|c| -c), h, log::<M>(math::turned(back1, stated(b))), ha),
                _ => even,
            };
            turn.leaves = math::turned(from, exp::<M>(scaled(math::sub(scaled(w0, h), l), 0.5)));
            turn.enters = math::turned(to, exp::<M>(scaled(math::sub(l, scaled(w1, h)), 0.5)));
        }
        into.push(turn);
        from = to;
    }
}

fn conjugate(q: Quat) -> Quat {
    [-q[0], -q[1], -q[2], q[3]]
}

/// Between which keys `t` lies, for a time after the first of `times` and not after the last.
#[inline(always)]
pub fn segment(times: &[f32], t: f32) -> usize {
    let (mut lo, mut hi) = (1, times.len() - 1);
    while lo < hi {
        let mid = (lo + hi) >> 1;
        if times[mid] < t { lo = mid + 1 } else { hi = mid }
    }
    lo - 1
}

impl Bend {
    /// The place at `u` of the way, which takes `h`.
    #[inline(always)]
    pub fn at(&self, u: f32, h: f32) -> V3 {
        let u2 = u * u;
        let u3 = u2 * u;
        let (a, b) = (2.0 * u3 - 3.0 * u2 + 1.0, (u3 - 2.0 * u2 + u) * h);
        let (c, d) = (3.0 * u2 - 2.0 * u3, (u3 - u2) * h);
        core::array::from_fn(|k| self.from[k] * a + self.leaves[k] * b + self.to[k] * c + self.enters[k] * d)
    }
}

fn blend<M: Maths>(a: Quat, b: Quat, t: f32) -> Quat {
    let mut cos = math::dot4(a, b);
    let mut b = b;
    if cos < 0.0 {
        cos = -cos;
        b = negated(b);
    }
    let (s0, s1) = if cos > WHOLE {
        (1.0 - t, t)
    } else {
        let omega = M::acos(cos);
        let inv = 1.0 / M::sin(omega);
        (M::sin((1.0 - t) * omega) * inv, M::sin(t * omega) * inv)
    };
    core::array::from_fn(|k| s0 * a[k] + s1 * b[k])
}

impl Turn {
    /// The turn at `u` of the way.
    #[inline(always)]
    pub fn at<M: Maths>(&self, u: f32) -> Quat {
        let a = blend::<M>(self.from, self.to, u);
        let b = blend::<M>(self.leaves, self.enters, u);
        unit(blend::<M>(a, b, 2.0 * u * (1.0 - u)))
    }
}
