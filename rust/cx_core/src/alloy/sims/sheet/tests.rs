use super::*;
use crate::alloy::sims::cloak::PARTS;
use crate::alloy::sims::dangly::dangly_joints_step;
use crate::alloy::sims::types::{DANGLY_CLASS_SWING, DanglyStateHeader, DanglyStepParams};
use alloc::vec;
use alloc::vec::Vec;

/// A cloth 1.2 long and 1 wide that hangs from 1.5 behind somebody who looks along y, on one chain of four.
const LONG: f32 = 1.2;
const SEGMENTS: usize = 4;
const JOINTS: usize = SEGMENTS + 1;
const TOP: V3 = [0.0, -0.2, 1.5];
const ONE: Mat4F = Mat4F { m: [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0] };
const GRID: Grid = Grid { anchor: TOP, hang: [0.0, 0.0, -1.0], lateral: [1.0, 0.0, 0.0], length: LONG, width: 1.0, from: -0.5, segments: SEGMENTS as u32 };

fn v([x, y, z]: V3) -> Vec3F {
    Vec3F { x, y, z }
}

/// Its vertices, as far before the middle as `bent` says of how far to the side they are.
fn cloth(bent: impl Fn(f32) -> f32) -> Vec<Vec3F> {
    (0..=20).flat_map(|i| (0..=24).map(move |j| (i as f32 / 20.0 - 0.5, j as f32 / 24.0 * LONG))).map(|(x, down)| v([x, TOP[1] + bent(x), TOP[2] - down])).collect()
}

fn rest() -> [Vec3F; JOINTS] {
    core::array::from_fn(|j| v([TOP[0], TOP[1], TOP[2] - LONG * j as f32 / SEGMENTS as f32]))
}

/// How far the cloth is to the front of where the back of an upright `limb` is, along all of it; the cloth is as flat as it was made.
fn through(x: &[Vec3F], limb: &Capsule) -> f32 {
    let along = (0..SEGMENTS).flat_map(|j| (0..=10).map(move |k| (j, k as f32 / 10.0))).map(|(j, t)| lerp(arr(x[j]), arr(x[j + 1]), t));
    along.filter(|p| (limb.b[2]..limb.a[2]).contains(&p[2])).map(|p| p[1] - limb.a[1] + limb.r).fold(f32::NEG_INFINITY, max_f32)
}

/// A right leg that stands 0.3 to the side of the chain.
const LEG: Capsule = Capsule { a: [0.3, 0.0, 1.0], b: [0.3, 0.0, 0.1], r: 0.09, firm: true, solid: false };

/// The cloth after so many frames with the wind at it, its places then, and how fast the fastest of its joints went in the last half second.
fn blown(wind: V3, limbs: &[Capsule], as_sheet: bool, frames: usize) -> ([Vec3F; JOINTS], f32) {
    let shape = shape(&cloth(|_| 0.0), &GRID);
    let params = DanglyStepParams {
        part_world: ONE, mean: v(wind), field: 1.0, dt: 1.0 / 60.0, wind_gain: 1.0, tilt: 1.0, cage: 1.5, strand_knob: 1.0, omega: 7.0, zeta: 0.05, air_gain: 1.0, cone: 1.396,
        rest_down: v([0.0, 0.0, -1.0]), hang: v([0.0, 0.0, -1.0]), class_id: DANGLY_CLASS_SWING, rig_strand: 1, worn: 1, columns: 1, segments: SEGMENTS as u32, ..Default::default()
    };
    let (rest, parent, bone) = (rest(), core::array::from_fn::<i32, JOINTS, _>(|j| j as i32 - 1), core::array::from_fn::<i32, JOINTS, _>(|j| if j == 0 { -1 } else { j as i32 }));
    let (across, zero) = ([v([0.0, 1.0, 0.0]); JOINTS], [Vec3F::default(); JOINTS]);
    let (mut head, mut x, mut speed, mut shown, mut aim) = (DanglyStateHeader { prev_scale: 1.0, ..Default::default() }, zero, zero, zero, zero);
    let (a, b, r): (Vec<Vec3F>, Vec<Vec3F>, Vec<f32>) = (limbs.iter().map(|l| v(l.a)).collect(), limbs.iter().map(|l| v(l.b)).collect(), limbs.iter().map(|l| l.r).collect());
    let firm = limbs.iter().enumerate().fold(0, |all, (k, l)| all | u32::from(l.firm) << k);
    let sheet = Sheet { shape: &shape, firm, back: [0.0, -1.0, 0.0], was: Some((&a, &b)) };
    let (mut bones, mut fastest) = ([ONE; JOINTS], 0.0f32);
    for k in 0..frames {
        let (p, was) = (DanglyStepParams { time: 50.0 + k as f32 / 60.0, ..params }, x);
        dangly_joints_step(
            &p, &rest, &parent, &[0.1; JOINTS], &across, &zero, &bone, &mut head, &mut x, &mut speed, &mut shown, &mut aim, &[], &[], &[], &[], 0, &[], &[], &[], &[], 0, &a, &b, &r,
            limbs.len(), as_sheet.then_some(&sheet), &mut bones,
        );
        if k + 30 > frames {
            let most = x.iter().zip(&was).map(|(p, q)| v3_sub(arr(*p), arr(*q))).map(|d| sqrt(v3_dot(d, d)) * 60.0).fold(0.0, max_f32);
            fastest = max_f32(fastest, most);
        }
    }
    (x, fastest)
}

#[test]
fn a_shape_says_how_far_the_cloth_is_from_its_joints() {
    let s = shape(&cloth(|x| 0.8 * x * x), &GRID);
    let out = arr(s.out);
    assert!(out == [0.0, 1.0, 0.0] || out == [0.0, -1.0, 0.0], "{out:?}");
    for row in &s.deep {
        for (k, deep) in row.iter().enumerate() {
            let x = k as f32 / (ACROSS - 1) as f32 - 0.5;
            assert!((deep * out[1] - 0.8 * x * x).abs() < 0.012, "{x}: {deep}");
        }
    }
    assert_eq!(shape(&[], &GRID).deep, [[0.0; ACROSS]; DOWN]);
}

/// The leg is nowhere near a joint: who looks at those alone has it come through.
#[test]
fn a_leg_beside_the_joints_holds_the_cloth() {
    let wind = [0.0, 4.0, 0.0];
    let past = |as_sheet: bool| through(&blown(wind, &[LEG], as_sheet, 240).0, &LEG);
    assert!(past(false) > 2.0 * LEG.r, "the joints alone hold it: {}", past(false));
    assert!(past(true) < 0.01, "{} through", past(true));
}

/// Wherever across the cloth a leg stands, one of the chains has it, also right between two of them and where the two do not hang alike.
#[test]
fn a_leg_anywhere_across_it_is_held() {
    for columns in 1..=3usize {
        let shape = shape(&cloth(|_| 0.0), &GRID);
        let old: Vec<Vec3F> = (0..columns).flat_map(|c| (0..JOINTS).map(move |j| v([(c as f32 + 0.5) / columns as f32 - 0.5, TOP[1], TOP[2] - LONG * j as f32 / SEGMENTS as f32]))).collect();
        for apart in [0.0, 0.03, -0.03] {
            // (each chain hangs a little further out than the one before it, or further in)
            let hung: Vec<Vec3F> = old.iter().enumerate().map(|(k, p)| v([p.x + apart * ((k / JOINTS) as f32 - 0.5) * (k % JOINTS) as f32, p.y, p.z])).collect();
            for at in (-24..=24).map(|k| k as f32 * 0.02) {
                let (mut x, mut shove) = (hung.clone(), vec![Vec3F::default(); hung.len()]);
                let sheet = Sheet { shape: &shape, firm: 1, back: [0.0, -1.0, 0.0], was: None };
                let hangs = Hangs { columns, segments: SEGMENTS, turned: &ONE, scale: 1.0, old: &hung, rest: &old };
                keeps_out(&sheet, &hangs, (&[v([at, -0.15, 0.9])], &[v([at, -0.15, 0.4])], &[0.09]), [0.0, 1.0], 1.0 / 120.0, &mut x, &mut shove);
                assert!(x.iter().zip(&hung).any(|(p, q)| q.y - p.y > 1e-3), "{columns} chains, {apart} apart, a leg at {at}");
            }
        }
    }
}

/// Swung far to the side, another part of it is over the leg than while it hung.
#[test]
fn it_is_held_where_it_hangs_now() {
    let shape = shape(&cloth(|_| 0.0), &GRID);
    let old = rest();
    // (by 0.25 a segment, which has the left edge of it over the leg at the hem, and the leg 2 cm into it)
    let bone = LONG / SEGMENTS as f32;
    let swung: [Vec3F; JOINTS] = core::array::from_fn(|j| v([0.25 * j as f32, TOP[1], TOP[2] - sqrt(bone * bone - 0.0625) * j as f32]));
    let leg = Capsule { a: [0.6, -0.1, 1.2], b: [0.6, -0.1, 0.8], r: 0.1, firm: true, solid: false };
    let sheet = Sheet { shape: &shape, firm: 1, back: [0.0, -1.0, 0.0], was: None };
    let (mut x, mut shove) = (swung, [Vec3F::default(); JOINTS]);
    for _ in 0..60 {
        let was = x;
        let hangs = Hangs { columns: 1, segments: SEGMENTS, turned: &ONE, scale: 1.0, old: &was, rest: &old };
        keeps_out(&sheet, &hangs, (&[v(leg.a)], &[v(leg.b)], &[leg.r]), [0.0, 1.0], 1.0 / 120.0, &mut x, &mut shove);
    }
    assert!(x.iter().zip(&swung).any(|(p, q)| q.y - p.y > 0.015), "{x:?}");
    for j in 1..JOINTS {
        let d = v3_sub(arr(x[j]), arr(x[j - 1]));
        assert!((sqrt(v3_dot(d, d)) - bone).abs() < 1e-3, "a bone is as long as it was");
    }
    assert!(shove.iter().zip(x.iter().zip(&swung)).all(|(s, (p, q))| (s.y - (p.y - q.y)).abs() < 1e-4), "and all of it is said to be a push");
}

/// What lies on an arm by the collar is not lifted off it by the joints far below.
#[test]
fn it_hangs_still_on_somebody_who_stands() {
    let arms = [-1.0, 1.0].map(|side| Capsule { a: [0.2 * side, -0.12, 1.45], b: [0.27 * side, -0.14, 1.15], r: 0.07, firm: false, solid: false });
    let (_, fastest) = blown([0.0; 3], &[arms[0], arms[1], LEG], true, 300);
    assert!(fastest < 0.05, "{fastest} m/s");
}

/// A limb that is in it already is put out of it no faster than somebody would pull it out.
#[test]
fn nothing_leaps() {
    let shape = shape(&cloth(|_| 0.0), &GRID);
    let (old, h) = (rest(), 1.0 / 120.0);
    let (mut x, mut shove) = (old, [Vec3F::default(); JOINTS]);
    let sheet = Sheet { shape: &shape, firm: 1, back: [0.0, -1.0, 0.0], was: None };
    let hangs = Hangs { columns: 1, segments: SEGMENTS, turned: &ONE, scale: 1.0, old: &old, rest: &old };
    keeps_out(&sheet, &hangs, (&[v([0.3, -0.2, 1.0])], &[v([0.3, -0.2, 0.1])], &[0.1]), [0.0, 1.0], h, &mut x, &mut shove);
    let most = x.iter().zip(&old).map(|(p, q)| (p.y - q.y).abs()).fold(0.0, max_f32);
    // (every segment it goes along moves the joint that two of them share, and one of its ends by both shares)
    assert!(most > 0.0 && most < 4.0 * PARTS * h, "{most}");
}

/// A cloth of two chains, 0.6 apart, with both legs between them and as high as what it hangs on, for there is no body over them.
#[test]
fn legs_between_two_chains_hold_the_cloth() {
    const ASIDE: f32 = 0.12;
    const LEG: Capsule = Capsule { a: [0.0, 0.13, 0.0], b: [0.0, 0.13, -1.72], r: 0.08, firm: true, solid: false };
    let past = |segments: usize, as_sheet: bool| {
        let (row, n) = (segments + 1, 2 * (segments + 1));
        let cloth: Vec<Vec3F> = (0..20).map(|k| v([(k % 5) as f32 * 0.3 - 0.6, 0.0, (k / 5) as f32 * -0.5])).collect();
        let shape = shape(&cloth, &Grid { anchor: [0.0; 3], hang: [0.0, 0.0, -1.0], lateral: [1.0, 0.0, 0.0], length: 1.5, width: 1.2, from: -0.6, segments: segments as u32 });
        let rest: Vec<Vec3F> = (0..n).map(|k| v([if k < row { -0.3 } else { 0.3 }, 0.0, -1.5 * (k % row) as f32 / segments as f32])).collect();
        let (parent, bone): (Vec<i32>, Vec<i32>) = (0..n as i32).map(|k| if k % row as i32 == 0 { (-1, -1) } else { (k - 1, k) }).unzip();
        let (across, zero) = (vec![v([0.0, 1.0, 0.0]); n], vec![Vec3F::default(); n]);
        let params = DanglyStepParams {
            part_world: ONE, mean: v([0.0, 4.0, 0.0]), field: 1.0, dt: 1.0 / 60.0, wind_gain: 1.0, tilt: 1.0, cage: 1.5, strand_knob: 1.0, omega: 7.0, zeta: 0.05, air_gain: 1.0, cone: 1.396,
            rest_down: v([0.0, 0.0, -1.0]), hang: v([0.0, 0.0, -1.0]), class_id: DANGLY_CLASS_SWING, rig_strand: 1, worn: 1, columns: 2, segments: segments as u32, ..Default::default()
        };
        let (mut head, mut x, mut speed, mut shown, mut aim) = (DanglyStateHeader { prev_scale: 1.0, ..Default::default() }, zero.clone(), zero.clone(), zero.clone(), zero.clone());
        let [a, b] = [LEG.a, LEG.b].map(|[_, y, z]| [v([-ASIDE, y, z]), v([ASIDE, y, z])]);
        let (mut bones, mut most) = (vec![ONE; n], f32::NEG_INFINITY);
        let sheet = Sheet { shape: &shape, firm: 3, back: [0.0, -1.0, 0.0], was: Some((&a, &b)) };
        for k in 0..600 {
            let p = DanglyStepParams { time: k as f32 / 60.0, ..params };
            dangly_joints_step(
                &p, &rest, &parent, &vec![0.1; n], &across, &zero, &bone, &mut head, &mut x, &mut speed, &mut shown, &mut aim, &[], &[], &[], &[], 0, &[], &[], &[], &[], 0, &a, &b, &[LEG.r; 2],
                2, as_sheet.then_some(&sheet), &mut bones,
            );
            for j in 1..row {
                let (p, q) = (arr(x[j]), arr(x[row + j]));
                for side in [-ASIDE, ASIDE] {
                    most = max_f32(most, lerp(p, q, (side - p[0]) / (q[0] - p[0]))[1] - (LEG.a[1] - LEG.r));
                }
            }
        }
        most
    };
    for segments in 3..=6 {
        assert!(past(segments, false) > 2.0 * LEG.r, "{segments}: the joints alone hold it: {}", past(segments, false));
        assert!(past(segments, true) < 0.02, "{segments}: {} through", past(segments, true));
    }
}
