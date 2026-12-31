//! What a track has at a time, and the curve through its keys against the one the game's own animation takes (`crate::anim::curves`), which
//! works it out anew each time.

use super::*;

const STEP: usize = if cfg!(miri) { 23 } else { 1 };

fn keys(t: Said) -> Keys {
    let mut floats = t.times.clone();
    floats.extend_from_slice(&t.values);
    let track = Track { kind: t.kind, columns: t.columns, n: t.times.len() as u32, values: t.values.len() as u32, at: 0, curve: UNASKED, straight: UNASKED, bezier: t.bezier.into(), varies: 1 };
    Keys { tracks: vec![track], floats, ..Keys::default() }
}

fn between(times: &[f32]) -> impl Iterator<Item = f32> {
    let (a, b) = (times[0], times[times.len() - 1]);
    (1..400).step_by(STEP).map(move |k| a + (b - a) * k as f32 / 400.0).chain(times[1..].to_vec())
}

fn places(times: &[f32], at: &[V3]) {
    let values: Vec<f32> = at.concat();
    let mut k = keys(track(CTL_POSITION, 3, times, &values));
    for t in between(times) {
        let was = eval_position(times, &values, times.len(), t).expect("inside");
        let is = k.vector(0, t, true, &mut 0);
        assert!((0..3).all(|c| (was[c] - is[c]).abs() < 1e-4), "{is:?} for {was:?} at {t}");
    }
    assert_eq!((k.vector(0, times[0] - 1.0, true, &mut 0), k.vector(0, 99.0, true, &mut 0)), (at[0], at[at.len() - 1]));
    assert_eq!(k.bends.len(), times.len() - 1, "the curve is made once");
}

fn spun(times: &[f32], by: &[f32], flips: bool) {
    let at: Vec<Quat> = by.iter().map(|a| [0.0, 0.0, (a / 2.0).sin(), (a / 2.0).cos()]).collect();
    let values: Vec<f32> = at.iter().enumerate().flat_map(|(k, q)| q.map(|c| if flips && k % 2 == 1 { -c } else { c })).collect();
    let mut k = keys(track(CTL_ORIENTATION, 4, times, &values));
    for t in between(times) {
        let was = eval_turn(times, &values, times.len(), t).expect("inside");
        let is = k.turn::<Std>(0, t, true);
        let dot: f32 = (0..4).map(|c| was[c] * is[c]).sum();
        assert!((0..4).all(|c| (was[c] * dot.signum() - is[c]).abs() < 1e-4), "{is:?} for {was:?} at {t}");
    }
    assert_eq!(k.turns.len(), times.len(), "the curve is made once");
}

#[test]
fn a_place_goes_along_the_curve_of_the_game() {
    let along = |x: &[f32]| -> Vec<V3> { x.iter().map(|&x| [x, 0.0, 0.0]).collect() };
    places(&[0.0, 1.0, 2.0, 3.0], &along(&[0.0, 1.0, 1.0, 0.0]));
    places(&[0.0, 0.3, 0.5, 1.4, 2.0], &along(&[0.0, 2.0, 2.1, 5.0, 5.2]));
    places(&[0.0, 1.0, 2.0, 3.0, 4.0], &along(&[0.0, 2.0, 0.0, -1.0, 0.0]));
    let line: Vec<V3> = (0..5).map(|k| [k as f32, -2.0 * k as f32, 0.5 * k as f32]).collect();
    places(&[0.0, 0.5, 1.0, 1.5, 2.0], &line);
}

#[test]
fn a_turn_goes_along_the_curve_of_the_game() {
    spun(&[0.0, 1.0, 2.0, 3.0], &[0.0, 0.5, 0.5, 0.0], false);
    spun(&[0.0, 0.4, 0.6, 1.5, 2.0], &[0.0, 0.3, 1.1, 1.2, 2.0], false);
    spun(&[0.0, 0.4, 0.6, 1.5, 2.0], &[0.0, 0.3, 1.1, 1.2, 2.0], true);
    spun(&[0.0, 0.5, 1.0, 1.5, 2.0], &[0.0, 0.3, 0.6, 0.9, 1.2], false);
}

#[test]
fn under_three_keys_there_is_no_curve() {
    let mut k = keys(track(CTL_POSITION, 3, &[0.0, 1.0], &[0.0, 0.0, 0.0, 2.0, 4.0, 6.0]));
    assert_eq!(k.vector(0, 0.5, true, &mut 0), [1.0, 2.0, 3.0]);
    let mut k2 = keys(track(CTL_ORIENTATION, 4, &[0.0, 1.0], &[0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0]));
    assert_eq!(k2.turn::<Std>(0, 0.5, true), [0.0, 0.0, 0.0, 1.0]);
    assert!(k.bends.is_empty() && k2.turns.is_empty());
}

#[test]
fn a_time_lies_between_its_keys() {
    let times = [0.0, 0.5, 0.5, 2.0, 7.0];
    for (t, a) in [(0.1, 0), (0.5, 0), (0.6, 2), (2.0, 2), (2.1, 3), (7.0, 3)] {
        assert_eq!(segment(&times, t), a, "{t}");
    }
}

/// What the game has in its files: tracks that say more than they hold, keys at one time, numbers that are none.
#[test]
fn a_track_that_is_damaged_has_nothing_or_its_first() {
    let none = &mut 0;
    for (n, columns, bezier, values) in [(0, 3, false, 9), (2, 2, false, 6), (3, 3, false, 8), (2, 3, true, 17), (2, 0, false, 6), (4, 3, false, 2)] {
        let mut t = track(0, columns, &(0..n).map(|k| k as f32).collect::<Vec<_>>(), &vec![2.0; values]);
        t.bezier = bezier;
        let mut k = keys(t);
        assert_eq!((k.vector(0, 0.5, true, none), k.turn::<Std>(0, 0.5, true)), ([0.0; 3], [0.0, 0.0, 0.0, 1.0]), "{n} keys of {columns}");
    }
    let mut one = keys(track(0, 4, &[5.0], &[1.0, 2.0, 3.0, 4.0]));
    assert_eq!((one.number(0, 0.0, none), one.vector(0, 0.0, true, none), one.turn::<Std>(0, 9.0, true)), (1.0, [1.0, 2.0, 3.0], [1.0, 2.0, 3.0, 4.0]));
    for times in [[0.0, 0.0, 0.0], [2.0, 1.0, 0.0], [0.0, f32::NAN, 1.0], [f32::INFINITY, 0.0, f32::NEG_INFINITY]] {
        let mut k = keys(track(0, 4, &times, &[1.0, 0.0, 0.0, 0.0, f32::NAN, 1.0, 0.0, 0.0, 0.0, f32::INFINITY, 1.0, 0.0]));
        for t in [-1.0, 0.0, 0.5, 1.0, 1.5, 9.0, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            k.turn::<Std>(0, t, true);
            k.turn::<Std>(0, t, false);
            k.number(0, t, none);
        }
    }
    // the pair of a key's own tangents is what a cubic needs
    let mut b = track(0, 1, &[0.0, 1.0], &[0.0, 9.0, 1.0, 4.0, -1.0, 9.0]);
    b.bezier = true;
    let at = keys(b).number(0, 0.5, none);
    assert!((at - (3.0 * 1.0 * 0.125 + 3.0 * 3.0 * 0.125 + 4.0 * 0.125)).abs() < 1e-6 && *none == 1, "{at}");
    let mut b = track(0, 3, &[0.0, 1.0], &[[0.0; 3], [9.0; 3], [1.0, 2.0, 3.0], [4.0; 3], [-1.0; 3], [9.0; 3]].concat());
    b.bezier = true;
    let at = keys(b).vector(0, 0.5, true, none);
    assert!((0..3).all(|c| (at[c] - (3.0 * (c + 1) as f32 * 0.125 + 3.0 * 3.0 * 0.125 + 4.0 * 0.125)).abs() < 1e-6) && *none == 4, "{at:?}");
}

/// Two equal keys are that key all the way, to the bit.
#[test]
fn what_stands_still_does() {
    let still = [0.7f32, 0.35, 0.1];
    let (k, mut v) = (keys(track(0, 1, &[0.0, 3.3], &[14.2, 14.2])), keys(track(0, 3, &[0.0, 3.3], &[still, still].concat())));
    for step in (0..100).step_by(STEP) {
        let t = step as f32 * 0.033;
        assert_eq!((k.number(0, t, &mut 0), v.vector(0, t, false, &mut 0)), (14.2, still));
    }
}

#[test]
fn the_curves_do_not_fail_on_any_keys() {
    let bad = [f32::NAN, 0.0, 1e30, -1e30, f32::INFINITY, 1.0, 1e-30];
    for n in 3..6 {
        for shift in 0..bad.len() {
            let times: Vec<f32> = (0..n).map(|k| bad[(k * 3 + shift) % bad.len()]).collect();
            let values: Vec<f32> = (0..n * 4).map(|k| bad[(k + shift) % bad.len()]).collect();
            let (mut b, mut t) = (vec![], vec![]);
            bends(&times, &values, &mut b);
            turns(&values, &mut t);
            assert_eq!((b.len(), t.len()), (n - 1, n));
            for a in 0..n {
                let _ = turn_at::<Std>(&times, &values, a.min(n - 2), &mut t[..], 0.5);
            }
            assert!(segment(&times, 0.5) < n - 1);
        }
    }
}

/// The blend of two turns as the engine takes it, all of it anew each time.
fn slerp(mut a: Quat, b: Quat, w: f32) -> Quat {
    use crate::math::scalar::{acos_f32, sin_f32};
    let dot = |a: Quat| a[3] * b[3] + a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let mut d = dot(a);
    if 0.0 > d {
        a = a.map(|c| -c);
        d = dot(a);
    }
    let ang = if d.abs() < 1.0 { acos_f32(d.abs()) } else { 0.0 };
    if ang == 0.0 {
        return a;
    }
    let s = sin_f32(ang);
    let (ka, kb) = (sin_f32(ang - w * ang) / s, sin_f32(w * ang) / s);
    core::array::from_fn(|k| a[k] * ka + b[k] * kb)
}

/// What is kept of the way between two keys changes no bit of the turn, whichever side they are on and however near, and is worked out once.
#[test]
fn a_kept_way_is_as_one_made_anew() {
    let mut seed = 0x2545_F491u32;
    let mut next = || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        (seed % 2001) as f32 / 1000.0 - 1.0
    };
    let mut at: Vec<Quat> = (0..12).map(|_| core::array::from_fn(|_| next())).map(|q: Quat| q.map(|c| c / q.iter().map(|c| c * c).sum::<f32>().sqrt())).collect();
    at.extend([at[11], at[11].map(|c| -c), [0.0; 4], [f32::NAN; 4], [0.0, 0.0, 0.0, 1.0], [0.0, 0.0, 1e-4, 1.0], [0.0, 0.0, -3e-3, -1.0], [2.0, 0.0, 0.0, 0.0]]);
    for columns in [4, 5] {
        let times: Vec<f32> = (0..at.len()).map(|k| k as f32).collect();
        let values: Vec<f32> = at.iter().flat_map(|q| q.iter().copied().chain((4..columns).map(|_| 9.0))).collect();
        let mut k = keys(track(CTL_ORIENTATION, columns, &times, &values));
        for _ in 0..2 {
            for (a, two) in at.windows(2).enumerate() {
                for w in [0.25, 0.5, 0.96875] {
                    let (is, want) = (k.turn::<Std>(0, a as f32 + w, false), slerp(two[0], two[1], w));
                    assert!(is.map(f32::to_bits) == want.map(f32::to_bits) || want.iter().zip(is).all(|(w, i)| w.is_nan() && i.is_nan()), "{a} {w}: {is:?}, want {want:?}");
                }
            }
        }
        assert_eq!(k.ways.len(), at.len());
        assert!(k.takes() <= k.bytes(), "{} of {}", k.takes(), k.bytes());
    }
}

/// Each track has its own ways, in whatever order they are asked for.
#[test]
fn ways_of_two_tracks_are_two() {
    let times = [0.0, 1.0, 2.0];
    let spin = |by: f32| -> Vec<f32> { (0..3).flat_map(|k| [0.0, 0.0, (by * k as f32).sin(), (by * k as f32).cos()]).collect() };
    let (one, other) = (keys(track(CTL_ORIENTATION, 4, &times, &spin(0.2))), keys(track(CTL_ORIENTATION, 4, &times, &spin(0.7))));
    let mut both = Keys { tracks: vec![one.tracks[0], Track { at: one.floats.len() as u32, ..other.tracks[0] }], floats: [&*one.floats, &*other.floats].concat(), ..Keys::default() };
    let mut alone = [one, other];
    for t in [1.5, 0.25, 0.75, 1.25] {
        for k in [1, 0] {
            assert_eq!(both.turn::<Std>(k, t, false), alone[k].turn::<Std>(0, t, false), "track {k} at {t}");
        }
    }
    assert_eq!(both.ways.len(), 6);
}
