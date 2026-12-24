//! The look between two keys: every number on its way, hues the short way round, and two starting LUTs at once.

use super::super::{CURVES, Grader, P_CONTRAST, SIDE, SIDE_MOVING, bake, half_f32};
use super::*;
use crate::alloy::pass::lut::{KIND_CUBE, TEXEL_BYTES, lut_decode};
use crate::alloy::sky::timeline::Ease;
use alloc::format;
use alloc::string::String;

fn look(set: &[(usize, f32)]) -> Look {
    let mut l = Look::default();
    for (i, v) in set {
        assert!(l.recipe.set(*i, *v));
    }
    l
}

fn line(ease: Ease, a: Look, b: Look) -> Track<Look> {
    let mut t = Track::default();
    t.insert(0.0, ease, a).unwrap();
    t.insert(10.0, ease, b).unwrap();
    t
}

fn at(t: &Track<Look>, secs: f64) -> Look {
    let mut out = Look::default();
    assert!(look_at(t, secs, None, &mut out));
    out
}

/// A LUT that turns every colour into `c`.
fn flat(c: [f32; 3]) -> Option<Arc<BaseCube>> {
    let mut s = String::from("LUT_3D_SIZE 2\n");
    (0..8).for_each(|_| s += &format!("{} {} {}\n", c[0], c[1], c[2]));
    let mut t = Vec::new();
    let d = lut_decode(s.as_bytes(), KIND_CUBE, &mut t);
    BaseCube::new(&d, &t).map(Arc::new)
}

fn from(name: &str, c: [f32; 3], amount: f32) -> Look {
    let mut l = look(&[(P_BASE, amount)]);
    (l.recipe.start, l.base) = (Some(Start { name: name.into(), sum: 7 }), flat(c));
    l
}

#[test]
fn numbers_go_from_key_to_key_and_stand_outside_them() {
    let t = line(Ease::Linear, look(&[(P_CONTRAST, -20.0)]), look(&[(P_CONTRAST, 60.0)]));
    for (secs, want) in [(-1.0, -20.0), (0.0, -20.0), (2.5, 0.0), (5.0, 20.0), (10.0, 60.0), (99.0, 60.0)] {
        assert_eq!(at(&t, secs).recipe.v[P_CONTRAST], want, "at {secs}");
    }
    assert!(at(&t, 5.0).recipe.v.iter().enumerate().all(|(i, v)| i == P_CONTRAST || *v == PARAMS[i].def));
    assert!(!look_at(&Track::default(), 1.0, None, &mut Look::default()));
}

#[test]
fn a_hue_turns_the_short_way_and_waits_for_its_colour() {
    let (hue, much) = (P_TONES, P_TONES + 1);
    let t = line(Ease::Linear, look(&[(hue, 350.0), (much, 50.0)]), look(&[(hue, 30.0), (much, 50.0)]));
    assert_eq!([2.5, 5.0].map(|s| at(&t, s).recipe.v[hue]), [0.0, 10.0]);
    // a key without the colour does not drag its neighbour through the wheel
    let t = line(Ease::Linear, look(&[(hue, 200.0)]), look(&[(hue, 30.0), (much, 50.0)]));
    assert_eq!((at(&t, 1.0).recipe.v[hue], at(&t, 1.0).recipe.v[much]), (30.0, 5.0));
}

#[test]
fn curves_go_point_by_point_or_at_the_points_of_the_fuller_one() {
    let mut lifted = look(&[]);
    lifted.recipe.curves[0] = Curve::of(&[[0.0, 0.0], [0.5, 0.9], [1.0, 1.0]]).unwrap();
    let mid = at(&line(Ease::Linear, look(&[]), lifted.clone()), 5.0);
    let near = |a: f32, b: f32| (a - b).abs() < 1e-6;
    assert!(mid.recipe.curves[0].points().len() == 3 && near(mid.recipe.curves[0].points()[1][1], 0.7), "{:?}", mid.recipe.curves[0]);
    assert!(mid.recipe.curves[1..CURVES].iter().all(Curve::is_straight));
    let mut moved = lifted.clone();
    moved.recipe.curves[0] = Curve::of(&[[0.0, 0.0], [0.3, 0.1], [1.0, 1.0]]).unwrap();
    let p = at(&line(Ease::Linear, lifted, moved), 5.0).recipe.curves[0].points()[1];
    assert!(near(p[0], 0.4) && near(p[1], 0.5), "{p:?}");
}

#[test]
fn two_starting_luts_cross_and_a_key_made_between_them_keeps_both() {
    let grey = |l: &Look| Grader::over(l, Vec::new()).apply([0.5; 3]);
    let (red, blue) = (from("red", [1.0, 0.0, 0.0], 100.0), from("blue", [0.0, 0.0, 1.0], 80.0));
    let mut t = line(Ease::Linear, red.clone(), blue.clone());
    let mid = at(&t, 5.0);
    let mix = grey(&mid);
    // half of red's whole and half of blue's 80: 0.5 + (1-0.5)*0.5 + (0-0.5)*0.4
    assert!((mix[0] - 0.55).abs() < 1e-3 && (mix[2] - 0.45).abs() < 1e-3 && (mix[1] - 0.05).abs() < 1e-3, "{mix:?}");
    assert_eq!((mid.others.len(), mid.recipe.start.as_ref().map(|s| &*s.name)), (1, Some("blue")));
    // stored there, it is the same picture, and the way on either side goes on from it
    t.insert(5.0, Ease::Linear, mid).unwrap();
    assert_eq!(grey(&at(&t, 5.0)), mix);
    let (before, after) = (grey(&at(&t, 4.99)), grey(&at(&t, 5.01)));
    assert!((0..3).all(|c| (before[c] - mix[c]).abs() < 2e-3 && (after[c] - mix[c]).abs() < 2e-3), "{before:?} {after:?}");
    // from no LUT to one: it fades in
    let t = line(Ease::Linear, look(&[]), red.clone());
    assert!((grey(&at(&t, 2.5))[0] - 0.625).abs() < 1e-3 && at(&t, 2.5).others.is_empty());
    // the same LUT at both ends is one LUT at another amount
    let t = line(Ease::Linear, red, from("red", [1.0, 0.0, 0.0], 0.0));
    assert!(at(&t, 5.0).others.is_empty() && at(&t, 5.0).recipe.v[P_BASE] == 50.0);
}

#[test]
fn a_look_read_from_a_file_is_given_its_luts() {
    let mut l = from("red", [1.0, 0.0, 0.0], 100.0);
    let start = l.recipe.start.clone().unwrap();
    let cube = l.base.take().unwrap();
    assert_eq!(l.wanting().map(|s| &*s.name).collect::<Vec<_>>(), ["red"]);
    l.give(&Start { sum: 8, ..start.clone() }, &cube);
    assert!(l.base.is_none(), "a LUT of that name with other colours is another LUT");
    l.give(&start, &cube);
    assert!(l.base.is_some() && l.wanting().count() == 0);
}

#[cfg(not(miri))]
#[test]
fn the_smaller_cube_shows_the_same_picture() {
    let mut l = look(&[(P_CONTRAST, 40.0), (0, 20.0), (3, 30.0), (5, 25.0), (P_TONES + 1, 40.0)]);
    l.recipe.curves[0] = Curve::of(&[[0.0, 0.05], [0.5, 0.6], [1.0, 1.0]]).unwrap();
    let cube = |side| {
        let mut t = Vec::new();
        let d = bake(&l, side, &mut t, &mut Vec::new());
        assert_eq!((d.size as usize, t.len()), (side, side * side * side * TEXEL_BYTES));
        assert_eq!(half_f32(u16::from_le_bytes([t[6], t[7]])), 1.0);
        BaseCube::new(&d, &t).unwrap()
    };
    let (full, small) = (cube(SIDE), cube(SIDE_MOVING));
    let (mut worst, mut sum, mut n) = (0.0f32, 0.0f32, 0.0f32);
    for i in 0..24usize.pow(3) {
        let c = [i % 24, i / 24 % 24, i / 576].map(|k| k as f32 / 23.0);
        for (a, b) in full.sample(c).into_iter().zip(small.sample(c)) {
            let off = (a - b).abs() * 255.0;
            (worst, sum, n) = (worst.max(off), sum + off, n + 1.0);
        }
    }
    assert!(sum / n < 0.6 && worst < 6.0, "off by {} on average, {worst} at worst, of 255", sum / n);
}
