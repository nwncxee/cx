//! What cloth feels of the wind, of gusts and of blasts.

use super::*;
use crate::alloy::db::cloths::air::{GUSTS, Hoisted};

fn long([x, y, z]: V3) -> f32 {
    (x * x + y * y + z * z).sqrt()
}

/// A wind of 2 along x is one of 7 m/s; where the area has less than the breeze it blows as that does, and within walls nothing does.
#[test]
fn the_wind_is_the_areas_or_a_breeze() {
    let mut a = Air::new(2, 4);
    a.wind.base = [2.0, 0.0, 0.0];
    let work = &mut a.cloths.work;
    (work.view.breeze, work.view.pinned, work.view.interior) = (0.5, 10.0, 0);
    assert_eq!(work.air(true, 1), (10.0, [7.0, 0.0, 0.0]));
    assert_eq!(work.air(false, 1), (10.0, [0.0; 3]));
    a.wind.base = [0.0; 3];
    assert!((long(work.air(true, 1).1) - 1.75).abs() < 1e-5);
    work.view.interior = 1;
    assert_eq!(work.air(true, 1).1, [0.0; 3]);
}

/// Every part of a walk has the clock and the wind that the first had.
#[test]
fn a_walk_has_one_wind() {
    NOW.set(7 * SECOND);
    let mut a = Air::new(2, 4);
    a.wind.base = [2.0, 0.0, 0.0];
    let work = &mut a.cloths.work;
    work.view.pinned = f32::NAN;
    assert_eq!(work.air(true, 1), (7.0, [7.0, 0.0, 0.0]));
    NOW.set(3600 * SECOND + 9 * SECOND);
    a.wind.base = [4.0, 0.0, 0.0];
    assert_eq!(work.air(true, 1), (7.0, [7.0, 0.0, 0.0]));
    assert_eq!(work.air(false, 1), (7.0, [0.0; 3]));
    assert_eq!(work.air(true, 2), (9.0, [14.0, 0.0, 0.0]), "its clock begins anew with the hour");
    let Hoisted { clock, mean } = work.hoisted;
    assert_eq!((clock, mean), (9.0, [14.0, 0.0, 0.0]));
}

/// Who moves pushes cloth away from where it went, for as long as it went far, and no further than a metre. Without the wind there is no gust.
#[test]
fn who_moves_makes_a_gust() {
    let mut a = Air::new(2, 4);
    let work = &mut a.cloths.work;
    work.stirs([0.0; 3], [3.0, 4.0, 0.0], 2.0);
    let g = a.wind.gusts[0];
    assert_eq!((a.wind.gusts_n, a.wind.added, g.life, g.duration, g.radius, g.strength, work.view.stirred), (1, 1, 5.0, 5.0, 1.0, 2.0, 1));
    let v = work.push([3.5, 4.0, 0.0], true);
    assert!(v[0] > 1.0 && v[1].abs() < 1e-5, "{v:?}");
    assert_eq!((work.push([4.5, 4.0, 0.0], true), work.push([3.5, 4.0, 0.0], false)), ([0.0; 3], [0.0; 3]));
    work.stirs([0.0; 3], [f32::NAN, 0.0, 0.0], 2.0);
    assert_eq!((a.wind.gusts_n, a.wind.dropped), (1, 0));
    work.view.wind_owned = 0;
    work.stirs([0.0; 3], [3.0, 4.0, 0.0], 2.0);
    assert_eq!((a.wind.gusts_n, work.view.stirred, work.push([3.5, 4.0, 0.0], true)), (1, 2, [0.0; 3]));
}

#[test]
fn a_gust_too_many_is_counted() {
    let mut a = Air::new(1, 1);
    a.wind.gusts_n = GUSTS as i32;
    a.wind.add([0.0; 3], 1.0, 1.0, 1.0);
    assert_eq!((a.wind.gusts_n as usize, a.wind.added, a.wind.dropped), (GUSTS, 0, 1));
    for n in [-1, i32::MIN, i32::MAX] {
        a.wind.gusts_n = n;
        a.wind.add([0.0; 3], 1.0, 1.0, 1.0);
        assert_eq!((a.wind.gusts_n, a.wind.added), (n, 0));
    }
}

/// A frame that is long or short is one of 35 or of 12.5 ms for what the engine has of the wind.
#[test]
fn a_hitch_does_not_blow_harder() {
    let mut a = Air::new(1, 1);
    (a.wind.base, a.wind.fields) = ([2.0, 0.0, 0.0], [[1.0; 256]; 2]);
    let work = &a.cloths.work;
    let at = |dt| work.wind([1.0, 2.0, 3.0], dt, true);
    assert_eq!((at(5.0), at(0.0)), (at(0.035), at(0.0125)));
    assert!(long(at(0.035)) > long(at(0.0125)) && at(f32::NAN) == [0.0; 3]);
    assert_eq!(work.wind([1.0, 2.0, 3.0], 0.02, false), [0.0; 3]);
}

/// A blast pushes cloth away from it as hard as the settings have it, and a walker's wake only ever moves what is not cloth.
#[test]
fn a_blast_pushes_outward() {
    let mut a = Air::new(1, 1);
    let work = &mut a.cloths.work;
    a.impulses.blast(true, [0.0; 3], 0.0, 6.0, [1.0; 3], 1.0, 1.0, 0, 0);
    assert_ne!(a.impulses.any_waves, 0);
    for _ in 0..4 {
        a.impulses.step(true, 1.0 / 32.0);
    }
    // the front is somewhere along x by now
    let most = |work: &Work| (1..24).map(|k| work.push([0.25 * k as f32, 0.0, 0.5], true)).fold([0.0f32; 3], |m, v| if long(v) > long(m) { v } else { m });
    let full = most(work);
    assert!(full[0] > 1.0 && full[1].abs() < 1e-3, "{full:?}");
    work.view.cloth_gain = 0.5;
    assert!((most(work)[0] - full[0] * 0.5).abs() < 1e-3);
    work.view.cloth_gain = 0.0;
    assert_eq!(most(work), [0.0; 3]);
    (work.view.cloth_gain, work.view.blasts) = (1.0, 0);
    assert_eq!(most(work), [0.0; 3]);

    work.view.wakes = 0;
    work.wakes([0.0; 3], [0.5, 0.0, 0.0]);
    assert_eq!(a.impulses.any_wakes, 0);
    work.view.wakes = 1;
    work.wakes([0.0; 3], [0.5, 0.0, 0.0]);
    assert_ne!(a.impulses.any_wakes, 0);
}
