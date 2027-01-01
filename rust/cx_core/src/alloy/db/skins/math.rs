//! The matrices of `System.Numerics` that the transform step has no use for, to the last bit: nothing fused.

use crate::alloy::db::transforms::{Mat, Quat, V3, abs, dot, dot4, times};
use crate::math::sqrt_f32;

pub const ONE: Mat = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];

type Four = [f32; 4];

#[inline(always)]
fn mul(a: Four, b: Four) -> Four {
    [a[0] * b[0], a[1] * b[1], a[2] * b[2], a[3] * b[3]]
}

#[inline(always)]
fn add(a: Four, b: Four) -> Four {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2], a[3] + b[3]]
}

#[inline(always)]
fn sub(a: Four, b: Four) -> Four {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2], a[3] - b[3]]
}

/// Two of `a` and two of `b`, by the pairs of bits of `BY`.
#[inline(always)]
fn pick<const BY: usize>(a: Four, b: Four) -> Four {
    [a[BY & 3], a[BY >> 2 & 3], b[BY >> 4 & 3], b[BY >> 6 & 3]]
}

#[inline(always)]
fn turn<const BY: usize>(a: Four) -> Four {
    pick::<BY>(a, a)
}

/// What undoes `m`: `Matrix4x4.Invert`, which goes by the determinants of its halves. `None` when nothing does.
pub fn inverse(m: &Mat) -> Option<Mat> {
    let row = |r: usize| [m[r * 4], m[r * 4 + 1], m[r * 4 + 2], m[r * 4 + 3]];
    let (a, b, c, d) = (row(0), row(1), row(2), row(3));
    // on its side
    let (t1, t3, t2, t4) = (pick::<0x44>(a, b), pick::<0xEE>(a, b), pick::<0x44>(c, d), pick::<0xEE>(c, d));
    let (a, b, c, d) = (pick::<0x88>(t1, t2), pick::<0xDD>(t1, t2), pick::<0x88>(t3, t4), pick::<0xDD>(t3, t4));

    let d0 = sub(mul(turn::<0x50>(c), turn::<0xEE>(d)), mul(turn::<0xEE>(c), turn::<0x50>(d)));
    let d1 = sub(mul(turn::<0x50>(a), turn::<0xEE>(b)), mul(turn::<0xEE>(a), turn::<0x50>(b)));
    let d2 = sub(mul(pick::<0x88>(c, a), pick::<0xDD>(d, b)), mul(pick::<0xDD>(c, a), pick::<0x88>(d, b)));

    let (p, q) = (pick::<0x5D>(d0, d2), pick::<0xFD>(d1, d2));
    let c0 = mul(turn::<0x49>(b), pick::<0x32>(p, d0));
    let c2 = mul(turn::<0x12>(a), pick::<0x99>(p, d0));
    let c4 = mul(turn::<0x49>(d), pick::<0x32>(q, d1));
    let c6 = mul(turn::<0x12>(c), pick::<0x99>(q, d1));

    let (p, q) = (pick::<0x04>(d0, d2), pick::<0xA4>(d1, d2));
    let c0 = sub(c0, mul(turn::<0x9E>(b), pick::<0x93>(d0, p)));
    let c2 = sub(c2, mul(turn::<0x7B>(a), pick::<0x26>(d0, p)));
    let c4 = sub(c4, mul(turn::<0x9E>(d), pick::<0x93>(d1, q)));
    let c6 = sub(c6, mul(turn::<0x7B>(c), pick::<0x26>(d1, q)));

    let e0 = mul(turn::<0x33>(b), turn::<0x2C>(pick::<0x4A>(d0, d2)));
    let e1 = mul(turn::<0x8D>(a), turn::<0x93>(pick::<0x4C>(d0, d2)));
    let e2 = mul(turn::<0x33>(d), turn::<0x2C>(pick::<0xEA>(d1, d2)));
    let e3 = mul(turn::<0x8D>(c), turn::<0x93>(pick::<0xEC>(d1, d2)));

    let (c1, c0) = (sub(c0, e0), add(c0, e0));
    let (c3, c2) = (add(c2, e1), sub(c2, e1));
    let (c5, c4) = (sub(c4, e2), add(c4, e2));
    let (c7, c6) = (add(c6, e3), sub(c6, e3));
    let of = [turn::<0xD8>(pick::<0xD8>(c0, c1)), turn::<0xD8>(pick::<0xD8>(c2, c3)), turn::<0xD8>(pick::<0xD8>(c4, c5)), turn::<0xD8>(pick::<0xD8>(c6, c7))];

    let det = dot4(of[0], a);
    if abs(det) < f32::from_bits(1) {
        return None;
    }
    let by = 1.0 / det;
    let mut to = [0.0; 16];
    for (k, v) in to.iter_mut().enumerate() {
        *v = of[k / 4][k % 4] * by;
    }
    Some(to)
}

/// What a scale, a turn and a place of a file make, one laid over the other as `Matrix4x4.Create*` has them. (A product of the three differs
/// from [`crate::alloy::db::transforms::build`] in the signs of noughts and in what is not finite.)
pub fn local(s: f32, q: Quat, p: V3) -> Mat {
    let scale = [s, 0.0, 0.0, 0.0, 0.0, s, 0.0, 0.0, 0.0, 0.0, s, 0.0, 0.0, 0.0, 0.0, 1.0];
    times(&times(&scale, &turned(q)), &moved(p))
}

/// A turn and a place: what a file states of a bone.
pub fn bind(q: Quat, p: V3) -> Mat {
    times(&turned(q), &moved(p))
}

fn turned([x, y, z, w]: Quat) -> Mat {
    let (xx, yy, zz) = (x * x, y * y, z * z);
    let (xy, wz, xz, wy, yz, wx) = (x * y, z * w, z * x, y * w, y * z, x * w);
    [
        1.0 - 2.0 * (yy + zz), 2.0 * (xy + wz), 2.0 * (xz - wy), 0.0,
        2.0 * (xy - wz), 1.0 - 2.0 * (zz + xx), 2.0 * (yz + wx), 0.0,
        2.0 * (xz + wy), 2.0 * (yz - wx), 1.0 - 2.0 * (yy + xx), 0.0,
        0.0, 0.0, 0.0, 1.0,
    ]
}

fn moved(p: V3) -> Mat {
    let mut m = ONE;
    m[12..15].copy_from_slice(&p);
    m
}

/// `v` as a place under `m`.
#[inline(always)]
pub fn placed(v: V3, m: &Mat) -> V3 {
    core::array::from_fn(|k| v[0] * m[k] + v[1] * m[4 + k] + v[2] * m[8 + k] + m[12 + k])
}

/// `v` as a way under `m`.
#[inline(always)]
pub fn led(v: V3, m: &Mat) -> V3 {
    core::array::from_fn(|k| v[0] * m[k] + v[1] * m[4 + k] + v[2] * m[8 + k])
}

/// `v` at length one, or nothing when it has none.
#[inline(always)]
pub fn unit(v: V3) -> V3 {
    let l = sqrt_f32(dot(v, v));
    if l > 1e-12 { v.map(|c| c / l) } else { [0.0; 3] }
}

/// What is no number is the least, and the most.
#[inline(always)]
pub fn least(a: V3, b: V3) -> V3 {
    core::array::from_fn(|k| if a[k].is_nan() || a[k] < b[k] { a[k] } else { b[k] })
}

#[inline(always)]
pub fn most(a: V3, b: V3) -> V3 {
    core::array::from_fn(|k| if a[k].is_nan() || a[k] > b[k] { a[k] } else { b[k] })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::alloy::db::transforms::build;

    /// What .NET 10 makes of them: whether, the matrix, what undoes it.
    const DOTNET: &str = include_str!("inverse.txt");

    #[test]
    fn an_inverse_is_dotnets_to_the_last_bit() {
        for line in DOTNET.lines().filter(|l| !l.starts_with('#')) {
            let mut w = line.split(' ');
            let there = w.next() == Some("1");
            let mut next = || -> Mat { core::array::from_fn(|_| f32::from_bits(u32::from_str_radix(w.next().unwrap(), 16).unwrap())) };
            let (m, undone) = (next(), next());
            match inverse(&m) {
                Some(i) => assert!(there && i.iter().zip(undone).all(|(a, b)| a.to_bits() == b.to_bits() || a.is_nan() && b.is_nan()), "{line}"),
                None => assert!(!there, "{line}"),
            }
        }
    }

    #[test]
    fn a_node_of_a_file_lies_where_a_part_would() {
        let (s, q, p) = (1.5, [0.5, -0.5, 0.5, 0.5], [1.0, 2.0, -3.0]);
        assert_eq!(local(s, q, p), build(s, q, p));
        assert_eq!(times(&local(s, q, p), &inverse(&local(s, q, p)).unwrap()), ONE);
        assert_eq!((placed([1.0, 0.0, 0.0], &bind(q, p)), led([1.0, 0.0, 0.0], &bind(q, p))), ([1.0, 2.0, -2.0], [0.0, 0.0, 1.0]));
    }

    #[test]
    fn what_is_no_number_is_kept() {
        let (none, some) = ([f32::NAN, 1.0, 2.0], [0.0, 3.0, 1.0]);
        assert!(least(none, some)[0].is_nan() && least(some, none)[0].is_nan() && most(none, some)[0].is_nan() && most(some, none)[0].is_nan());
        assert_eq!((least(none, some)[1..].to_vec(), most(none, some)[1..].to_vec()), (vec![1.0, 1.0], vec![3.0, 2.0]));
        assert_eq!((unit([0.0, 3.0, 4.0]), unit([0.0; 3]), unit([1e-13, 0.0, 0.0])), ([0.0, 0.6, 0.8], [0.0; 3], [0.0; 3]));
    }
}
