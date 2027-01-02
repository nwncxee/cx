use super::*;
use crate::math::{sqrt_f32, v3_len};

/// The collar of the game's own cloak on a man, and the chains under it as the model file has them.
pub(crate) const COLLAR: V3 = [0.0, -0.0742, 1.6449];
pub(crate) const MAN: [[V3; BONES]; CHAINS] = [
    [[-0.23, 0.0038, 0.0131], [-0.02, -0.0959, -0.4392], [-0.015, -0.0091, -0.324], [-0.025, -0.018, -0.4545]],
    [[0.0, -0.0998, -0.0491], [0.0, -0.0068, -0.3968], [0.0, -0.0239, -0.315], [0.0, -0.026, -0.454]],
    [[0.23, 0.0038, 0.0131], [0.02, -0.0959, -0.4392], [0.015, -0.0091, -0.324], [0.025, -0.018, -0.4545]],
];
const HZ: f32 = 60.0;

fn about_z(a: f32) -> Quat {
    [0.0, 0.0, sin_f32(a * 0.5), cos_f32(a * 0.5)]
}

/// He stands at `at` and faces along y, turned by `yaw`; his thighs and shins go `kick` to the front, and back on the other side.
fn stands(at: V3, yaw: f32, kick: f32) -> Hung {
    let turn = about_z(yaw);
    let put = |p: V3| v3_add(at, quat_transform(turn, p));
    let mut joints = [[[0.0; 3]; JOINTS]; CHAINS];
    for c in 0..CHAINS {
        let mut p = COLLAR;
        for (j, &o) in MAN[c].iter().enumerate() {
            p = v3_add(p, o);
            joints[c][j] = put(p);
        }
        joints[c][BONES] = put(v3_add(p, v3_scale(MAN[c][3], 0.92)));
    }
    let mut limbs = [Capsule::default(); CAPSULES];
    for (k, side) in [-1.0f32, 1.0].into_iter().enumerate() {
        let (hip, goes) = ([0.1 * side, 0.02, 0.95], kick * side);
        let knee = v3_add(hip, [0.0, goes * 0.45, -0.45 * sqrt_f32(1.0 - goes * goes)]);
        let foot = v3_add(knee, [0.0, goes.min(0.0) * 0.4, -0.42]);
        limbs[k * 2] = Capsule { a: put(hip), b: put(knee), r: 0.085, firm: true, solid: false };
        limbs[k * 2 + 1] = Capsule { a: put(knee), b: put(foot), r: 0.06, firm: true, solid: false };
    }
    limbs[4] = Capsule { a: put([0.0, 0.02, 1.0]), b: put([0.0, 0.02, 1.5]), r: 0.13, firm: false, solid: false };
    Hung { joints, back: quat_transform(turn, [0.0, -1.0, 0.0]), up: [0.0, 0.0, 1.0], ground: at[2], limbs, limbs_n: 5 }
}

/// How far each hem is from where the animation has it, seen from him: to the side, to the front, up.
fn hems(c: &Cloak, on: &Hung, yaw: f32) -> [V3; CHAINS] {
    [0, 1, 2].map(|k| quat_transform(about_z(-yaw), v3_sub(c.joints()[k][BONES], on.joints[k][BONES])))
}

/// How far from straight down the middle hangs, to the back, in degrees.
fn streams(c: &Cloak) -> f32 {
    let d = v3_sub(c.joints()[1][BONES], c.joints()[1][0]);
    atan2_f32(-d[1], -d[2]).to_degrees()
}

/// Runs for that long at that speed, along y, with his legs going.
fn runs(c: &mut Cloak, from: V3, speed: f32, seconds: f32, hz: f32, air: Option<&Air>) -> Hung {
    let n = (seconds * hz) as usize;
    let mut on = stands(from, 0.0, 0.0);
    for k in 1..=n {
        let t = k as f32 / hz;
        on = stands([from[0], from[1] + speed * t, from[2]], 0.0, (0.15 * speed).min(0.6) * sin_f32(t * 8.0));
        c.step(&on, air, 1.0, 1.0 / hz);
        sound(c, &on);
    }
    on
}

/// What holds in every step: each bone is as long as it is, nothing is under the ground, and no number is lost.
fn sound(c: &Cloak, on: &Hung) {
    for k in 0..CHAINS {
        assert_eq!(c.joints()[k][0], on.joints[k][0], "it hangs on the collar");
        for j in 1..JOINTS {
            let (is, long) = (v3_len(v3_sub(c.joints()[k][j], c.joints()[k][j - 1])), v3_len(v3_sub(on.joints[k][j], on.joints[k][j - 1])));
            assert!((is - long).abs() < 1e-4, "bone {j} of chain {k} is {is} long, not {long}");
            assert!(c.joints()[k][j][2] > on.ground - 0.03, "chain {k} is {} under the ground", on.ground - c.joints()[k][j][2]);
        }
    }
}

/// How deep the cloth is in a limb, where that is the deepest, by what the limb measures without what is kept clear of it.
fn deepest(c: &Cloak, on: &Hung) -> f32 {
    let mut deep = 0.0f32;
    for l in &on.limbs[..on.limbs_n] {
        for k in 0..CHAINS {
            for j in 1..JOINTS {
                let (p, q) = (c.joints()[k][j - 1], c.joints()[k][j]);
                let (s, t) = nearest(p, q, l.a, l.b);
                deep = deep.max(l.r - v3_len(v3_sub(lerp(p, q, s), lerp(l.a, l.b, t))));
            }
        }
    }
    deep
}

#[test]
fn who_stands_has_it_hang_as_the_animation_does() {
    let (on, mut c) = (stands([3.0, 7.0, 1.0], 0.4, 0.0), Cloak::default());
    for _ in 0..600 {
        assert_eq!(c.step(&on, None, 1.0, 1.0 / HZ), 1.0);
        sound(&c, &on);
    }
    for (k, h) in hems(&c, &on, 0.4).into_iter().enumerate() {
        assert!(v3_len(h) < 0.02, "hem {k} is {h:?} away after ten seconds without wind");
    }
}

#[test]
fn it_streams_behind_a_runner_and_comes_to_rest_when_he_stops() {
    let mut c = Cloak::default();
    runs(&mut c, [0.0; 3], 1.7, 4.0, HZ, None);
    let walks = streams(&c);
    c.rests();
    let end = runs(&mut c, [0.0; 3], 4.5, 4.0, HZ, None);
    let run = streams(&c);
    assert!((6.0..22.0).contains(&walks), "behind a walker it hangs at {walks} degrees");
    assert!((20.0..50.0).contains(&run), "behind a runner it hangs at {run} degrees");
    // he stops: it swings in, and stays out of his legs
    let at = [0.0, end.joints[1][0][1] + 0.174, 0.0];
    let (on, mut most) = (stands(at, 0.0, 0.0), 0.0f32);
    for _ in 0..240 {
        c.step(&on, None, 1.0, 1.0 / HZ);
        sound(&c, &on);
        most = most.max(hems(&c, &on, 0.0)[1][1]);
        assert!(deepest(&c, &on) < 0.03, "{} in his legs", deepest(&c, &on));
    }
    assert!(most < 0.25, "the hem swung {most} past him");
    assert!(hems(&c, &on, 0.0).iter().all(|h| v3_len(*h) < 0.04), "it hangs still after four seconds: {:?}", hems(&c, &on, 0.0));
}

#[test]
fn legs_push_it_and_do_not_come_through() {
    let (mut c, mut most) = (Cloak::default(), 0.0f32);
    for k in 1..600 {
        let t = k as f32 / HZ;
        let on = stands([0.0, 2.0 * t, 0.0], 0.0, 0.75 * sin_f32(t * 7.0));
        c.step(&on, None, 1.0, 1.0 / HZ);
        sound(&c, &on);
        most = most.max(deepest(&c, &on));
    }
    assert!(most < 0.02, "a leg was {most} in the cloth");
}

#[test]
fn who_turns_on_the_spot_has_it_follow() {
    let mut c = Cloak::default();
    c.step(&stands([0.0; 3], 0.0, 0.0), None, 1.0, 1.0 / HZ);
    let mut lag = 0.0f32;
    for k in 1..=18 {
        let yaw = core::f32::consts::PI * k as f32 / 18.0;
        let on = stands([0.0; 3], yaw, 0.0);
        c.step(&on, None, 1.0, 1.0 / HZ);
        sound(&c, &on);
        lag = lag.max(v3_len(hems(&c, &on, yaw)[1]));
    }
    assert!((0.08..0.9).contains(&lag), "half a turn in 0.3 s left the hem {lag} behind");
    let on = stands([0.0; 3], core::f32::consts::PI, 0.0);
    for _ in 0..240 {
        c.step(&on, None, 1.0, 1.0 / HZ);
    }
    assert!(hems(&c, &on, core::f32::consts::PI).iter().all(|h| v3_len(*h) < 0.04), "it came round");
}

#[test]
fn how_many_frames_there_are_changes_little() {
    let angles = [30.0, 60.0, 144.0, 240.0].map(|hz| {
        let mut c = Cloak::default();
        // (the legs of `runs` are at another place in each, so he glides)
        for k in 1..=(3.0 * hz) as usize {
            c.step(&stands([0.0, 4.0 * k as f32 / hz, 0.0], 0.0, 0.0), None, 1.0, 1.0 / hz);
        }
        streams(&c)
    });
    for a in angles {
        assert!((a - angles[1]).abs() < 4.0, "at 30, 60, 144 and 240 frames a second: {angles:?}");
    }
}

#[test]
fn wind_lifts_it() {
    let hangs = |wind: V3| {
        let (on, mut c, mut sum) = (stands([0.0; 3], 0.0, 0.0), Cloak::default(), 0.0);
        for k in 0..600 {
            c.step(&on, Some(&Air { mean: wind, clock: k as f32 / HZ }), 1.0, 1.0 / HZ);
            sound(&c, &on);
            sum += if k < 120 { 0.0 } else { streams(&c) / 480.0 };
        }
        sum
    };
    let (none, light, strong, against) = (hangs([0.0; 3]), hangs([0.0, -3.5, 0.0]), hangs([0.0, -7.0, 0.0]), hangs([0.0, 7.0, 0.0]));
    assert!(none + 1.0 < light && light + 5.0 < strong && strong < 60.0, "{none}, {light} and {strong} degrees");
    assert!(against > none - 25.0, "from behind it is held by his legs: {against} degrees");
}

/// A man with his legs apart and his hands at his sides, in the wind from everywhere: what it did when it leapt from the front of a leg to its back.
#[test]
fn no_gust_makes_it_leap() {
    for from in 0..8 {
        let way = from as f32 * core::f32::consts::FRAC_PI_4;
        let mut on = stands([0.0; 3], 0.0, 0.35);
        for (k, side) in [-1.0, 1.0].into_iter().enumerate() {
            on.limbs[5 + k] = Capsule { a: [0.25 * side, 0.0, 1.2], b: [0.28 * side, 0.03, 0.82], r: 0.04, firm: false, solid: false };
        }
        on.limbs_n = 7;
        let (mut c, mut was, mut went) = (Cloak::default(), on.joints, [[[0.0; 3]; JOINTS]; CHAINS]);
        for k in 0..900 {
            c.step(&on, Some(&Air { mean: [7.0 * sin_f32(way), 7.0 * cos_f32(way), 0.0], clock: k as f32 / HZ }), 1.0, 1.0 / HZ);
            sound(&c, &on);
            assert!(deepest(&c, &on) < 0.03, "wind {from}, step {k}: {} in him", deepest(&c, &on));
            for (i, l) in c.joints().iter().enumerate() {
                for j in 1..JOINTS {
                    let goes = v3_scale(v3_sub(l[j], was[i][j]), HZ);
                    let leaps = v3_len(v3_sub(goes, went[i][j]));
                    assert!(k < 20 || leaps < 2.5, "wind {from}, step {k}: joint {j} of chain {i} is {leaps} m/s faster at once");
                    went[i][j] = goes;
                }
            }
            was = *c.joints();
        }
    }
}

#[test]
fn a_blow_of_the_animation_does_not_crack_it() {
    let on = stands([0.0; 3], 0.0, 0.0);
    let mut flies = on;
    for l in &mut flies.joints {
        for j in 1..JOINTS {
            let d = v3_sub(l[j], l[0]);
            l[j] = v3_add(l[0], [d[0], d[2], -d[1]]);
        }
    }
    let (mut c, mut most) = (Cloak::default(), 0.0f32);
    for k in 0..240 {
        c.step(if (30..36).contains(&k) { &flies } else { &on }, None, 1.0, 1.0 / HZ);
        most = most.max(v3_len(hems(&c, &on, 0.0)[1]));
    }
    let all = v3_len(v3_sub(flies.joints[1][BONES], on.joints[1][BONES]));
    assert!(all > 1.5 && most < 0.55 * all, "the animation threw the hem {all} away for a tenth of a second, and it went {most}");
    assert!(v3_len(hems(&c, &on, 0.0)[1]) < 0.06, "it hangs again");
}

#[test]
fn the_cloth_turns_with_what_lies_beside_it() {
    let on = stands([0.0; 3], 0.0, 0.0);
    let mut c = Cloak::default();
    c.step(&on, None, 1.0, 1.0 / HZ);
    c.x = stands([0.0; 3], 0.5, 0.0).joints;
    let still = [0.0, 0.0, 0.0, 1.0];
    for l in c.turns(&on.joints, still, &[[still; BONES]; CHAINS]) {
        let mut turn = still;
        for q in l {
            turn = quat_mul(turn, q);
            assert!(turn.iter().zip(about_z(0.5)).all(|(a, b)| (a - b).abs() < 1e-3), "{turn:?}");
        }
    }
}

#[test]
fn who_is_put_elsewhere_does_not_throw_it() {
    let mut c = Cloak::default();
    runs(&mut c, [0.0; 3], 4.5, 1.0, HZ, None);
    let on = stands([300.0, -20.0, 5.0], 2.0, 0.0);
    c.step(&on, None, 1.0, 1.0 / HZ);
    assert_eq!(*c.joints(), on.joints);
}

#[test]
fn no_time_moves_nothing_and_no_share_ends_it() {
    let mut c = Cloak::default();
    let on = runs(&mut c, [0.0; 3], 4.5, 1.0, HZ, None);
    let was = *c.joints();
    assert_eq!((c.step(&on, None, 1.0, 0.0), *c.joints()), (1.0, was));
    let mut shares = alloc::vec::Vec::new();
    while let s = c.step(&on, None, 0.0, 1.0 / HZ)
        && s > 0.0
    {
        shares.push(s);
        assert!(shares.len() < 100, "it ends");
    }
    assert!((15..=20).contains(&shares.len()) && shares.windows(2).all(|s| s[1] < s[0]), "it fades in 0.3 s: {shares:?}");
    assert!(!c.hangs);
}

#[test]
fn what_is_no_number_is_the_animations() {
    let mut c = Cloak::default();
    let on = runs(&mut c, [0.0; 3], 4.5, 0.5, HZ, None);
    let mut bad = on;
    bad.joints[1][2][0] = f32::NAN;
    assert_eq!(c.step(&bad, None, 1.0, 1.0 / HZ), 0.0);
    assert_eq!(c.step(&on, None, 1.0, f32::NAN), 1.0);
    assert_eq!(*c.joints(), on.joints, "it begins anew");
    assert_eq!(c.step(&on, None, f32::NAN, 1.0 / HZ), 0.0);
    let blows = Air { mean: [f32::NAN, f32::INFINITY, 0.0], clock: f32::NAN };
    for _ in 0..10 {
        c.step(&on, Some(&blows), 1.0, 1.0 / HZ);
        sound(&c, &on);
    }
    // a limb of no length, and one that is nowhere
    let mut odd = on;
    (odd.limbs[0].b, odd.limbs[1].a) = (odd.limbs[0].a, [f32::NAN; 3]);
    for _ in 0..10 {
        c.step(&odd, None, 1.0, 1.0 / HZ);
        assert!(c.joints().iter().flatten().all(|&p| finite(p)));
    }
}

#[test]
fn the_turns_put_the_bones_where_it_hangs() {
    let yaw = 0.7;
    let mut c = Cloak::default();
    for k in 1..60 {
        c.step(&stands([0.0, 4.0 * k as f32 / HZ, 0.0], yaw, 0.0), None, 1.0, 1.0 / HZ);
    }
    let on = stands([0.0, 4.0, 0.0], yaw, 0.0);
    c.step(&on, None, 1.0, 1.0 / HZ);
    let collar = about_z(yaw);
    // the bones of a model file are not turned at rest, so each is turned as he is
    let turns = c.turns(&on.joints, collar, &[[collar; BONES]; CHAINS]);
    for k in 0..CHAINS {
        let (mut at, mut turn) = (on.joints[k][0], collar);
        for b in 0..BONES {
            turn = quat_mul(turn, turns[k][b]);
            let next = if b + 1 < BONES { MAN[k][b + 1] } else { v3_scale(MAN[k][3], 0.92) };
            at = v3_add(at, quat_transform(turn, next));
            let d = v3_len(v3_sub(at, c.joints()[k][b + 1]));
            assert!(d < 1e-3, "joint {} of chain {k} is {d} from where it hangs", b + 1);
        }
    }
    c.rests();
    let still = c.turns(&on.joints, collar, &[[collar; BONES]; CHAINS]);
    assert!(still.iter().flatten().all(|q| (q[3].abs() - 1.0).abs() < 1e-6), "with no share the bones are the animation's: {still:?}");
}

/// The heights and lengths are measured from the keys of the game's own animations.
#[test]
fn who_is_on_the_ground_keeps_the_animation() {
    let of = |ratio: f32| swings(ratio * 1.72, 1.72);
    for (what, at) in [("pause1", 0.96), ("walk", 0.96), ("run", 0.91), ("1hreadyr", 0.87), ("cwalkf", 0.89), ("nwslashl", 0.83)] {
        assert_eq!(of(at), 1.0, "{what}");
    }
    for (what, at) in [("sit", 0.71), ("kneel", 0.68), ("meditate", 0.59), ("worship", 0.55), ("sitcross", 0.44), ("deadbck", 0.05), ("appear", 2.4)] {
        assert_eq!(of(at), 0.0, "{what}");
    }
    assert_eq!([swings(1.0, 0.0), swings(f32::NAN, 1.0), swings(1.0, f32::NAN)], [0.0; 3]);
}
