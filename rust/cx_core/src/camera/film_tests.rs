//! The camera's path, the picture's values, the shake and the glide: what they promise, checked by numbers worked out
//! apart from the code.

use super::*;

fn cam(x: f32, y: f32, z: f32) -> CamState {
    CamState { pos: [x, y, z], pitch: 90.0, fov: 55.0, ..CamState::default() }
}

fn track(keys: &[(f64, Ease, CamState)]) -> Track<CamState> {
    let mut t = Track::default();
    for (time, ease, st) in keys {
        assert!(t.insert(*time, *ease, *st).is_some());
    }
    t
}

fn at(t: &Track<CamState>, secs: f64) -> CamState {
    cam_at(t, secs, None, &Flown::default()).expect("keys")
}

#[test]
fn the_path_runs_through_every_key_and_stands_past_its_ends() {
    let t = track(&[(0.0, Ease::Smooth, cam(0.0, 0.0, 2.0)), (2.0, Ease::Linear, cam(5.0, 1.0, 3.0)), (5.0, Ease::Smooth, cam(9.0, 8.0, 1.0))]);
    for k in t.keys() {
        let p = at(&t, k.time).pos;
        assert!(len(sub(p, k.state.pos)) < 1e-4, "{p:?} is key {:?}", k.state.pos);
        let before = at(&t, k.time - 1e-4).pos;
        assert!(len(sub(p, before)) < 1e-2, "no jump into the key at {}", k.time);
    }
    assert_eq!(at(&t, -3.0).pos, [0.0, 0.0, 2.0]);
    assert_eq!(at(&t, 99.0).pos, [9.0, 8.0, 1.0]);
    assert!(cam_at(&Track::default(), 0.0, None, &Flown::default()).is_none());
}

#[test]
fn a_smooth_path_never_kinks_at_a_key() {
    // uneven times, where a careless curve breaks its speed
    let t = track(&[
        (0.0, Ease::Smooth, cam(0.0, 0.0, 0.0)),
        (1.0, Ease::Smooth, cam(3.0, 0.0, 0.0)),
        (4.0, Ease::Smooth, cam(6.0, 6.0, 0.0)),
        (5.0, Ease::Smooth, cam(6.0, 9.0, 0.0)),
    ]);
    let h = 1e-2;
    for key in [1.0, 4.0] {
        let (a, b, c) = (at(&t, key - h).pos, at(&t, key).pos, at(&t, key + h).pos);
        let (into, out) = (sub(b, a), sub(c, b));
        assert!(len(sub(into, out)) < 0.05 * len(into), "at {key}: {into:?} then {out:?}");
        assert!(len(into) > 0.01, "and it does not stop there");
    }
}

#[test]
fn linear_and_curve_go_by_distance_along_the_path() {
    let keys = |ease| track(&[(0.0, ease, cam(0.0, 0.0, 0.0)), (1.0, ease, cam(4.0, 0.0, 0.0)), (4.0, ease, cam(4.0, 9.0, 0.0))]);
    let t = keys(Ease::Linear);
    let step = |t: &Track<CamState>, a: f64| len(sub(at(t, a + 0.05).pos, at(t, a).pos));
    let (first, later) = (step(&t, 1.2), step(&t, 3.4));
    assert!((first - later).abs() < 0.03 * later, "one speed inside a leg: {first} {later}");
    // the player's own curve shapes the pace, not the path
    let mut c = keys(Ease::Curve);
    if let Some(k) = c.get_mut(1) {
        k.curve = [0.9, 0.0, 1.0, 0.1];
    }
    let slow = at(&c, 2.5).pos;
    let near = (0..=3000).map(|i| len(sub(at(&t, 1.0 + i as f64 / 1000.0).pos, slow))).fold(f32::MAX, f32::min);
    assert!(near < 0.02, "{slow:?} is on the same path ({near} m off)");
    assert!(slow[1] < at(&t, 2.5).pos[1] - 2.0, "and well behind on it: {slow:?}");
}

#[test]
fn a_curve_may_overshoot_a_camera_key_and_come_back() {
    let mut t = track(&[(0.0, Ease::Curve, cam(0.0, 0.0, 0.0)), (1.0, Ease::Curve, cam(10.0, 0.0, 0.0))]);
    if let Some(k) = t.get_mut(0) {
        k.curve = [0.3, 1.6, 0.6, 1.4];
    }
    let far = (0..100).map(|i| at(&t, i as f64 / 100.0).pos[0]).fold(0.0, f32::max);
    assert!(far > 10.5 && far < 20.0, "{far}");
    assert_eq!(at(&t, 1.0).pos, [10.0, 0.0, 0.0]);
}

#[test]
fn two_keys_at_one_place_are_a_stand() {
    let t = track(&[
        (0.0, Ease::Smooth, cam(0.0, 0.0, 0.0)),
        (1.0, Ease::Smooth, cam(5.0, 0.0, 0.0)),
        (3.0, Ease::Smooth, cam(5.0, 0.0, 0.0)),
        (4.0, Ease::Smooth, cam(5.0, 5.0, 0.0)),
    ]);
    for i in 0..=20 {
        assert!(len(sub(at(&t, 1.0 + i as f64 * 0.1).pos, [5.0, 0.0, 0.0])) < 1e-5);
    }
}

#[test]
fn the_look_turns_the_short_way_round() {
    let keys = [(0.0, Ease::Smooth, CamState { yaw: 170.0, ..cam(0.0, 0.0, 0.0) }), (1.0, Ease::Smooth, CamState { yaw: -170.0, ..cam(1.0, 0.0, 0.0) })];
    let yaw = at(&track(&keys), 0.5).yaw;
    assert!((yaw.abs() - 180.0).abs() < 1e-3, "{yaw}");
}

#[test]
fn a_followed_path_moves_with_the_character_and_a_faced_one_looks_at_them() {
    let t = track(&[
        (0.0, Ease::Smooth, CamState { from: [100.0, 100.0, 0.0], ..cam(104.0, 100.0, 2.0) }),
        (2.0, Ease::Smooth, CamState { from: [100.0, 100.0, 0.0], ..cam(100.0, 104.0, 2.0) }),
    ]);
    let how = Flown { follow: true, face: true, anchor: [200.0, 50.0, 10.0] };
    let c = cam_at(&t, 0.0, None, &how).expect("keys");
    assert!(len(sub(c.pos, [204.0, 50.0, 12.0])) < 1e-3, "{:?}", c.pos);
    // west of the camera is a quarter turn left of north
    assert!((c.yaw - 90.0).abs() < 1e-3, "{}", c.yaw);
    assert!(c.pitch < 90.0 && c.pitch > 70.0, "a little down to their eyes: {}", c.pitch);
    // the view the engine makes of that yaw and pitch runs through their eyes
    let q = crate::camera::solve::pose_roll_quat(c.yaw, c.pitch, 0.0);
    let f = crate::math::geom::quat_forward(q);
    let to = sub([200.0, 50.0, 10.0 + EYES], c.pos);
    let miss = len(sub([to[0] / len(to), to[1] / len(to), to[2] / len(to)], [-f[0], -f[1], -f[2]]));
    assert!(miss < 1e-3, "{miss}");
}

#[test]
fn the_picture_blends_and_keeps_its_ranges() {
    let mut p = PicState::default();
    assert!(p.set(PIC_FADE, 7.0) && !p.set(PIC_SLOTS, 1.0) && !p.set(PIC_FOCUS, f32::NAN));
    assert_eq!(p.0[PIC_FADE], 1.0);
    let mut t = Track::default();
    let _ = t.insert_curved(0.0, Ease::Curve, [0.0, 2.0, 0.0, 2.0], PicState::default());
    let _ = t.insert(2.0, Ease::Smooth, p);
    let mid = pic_at(&t, 0.6, None).expect("keys");
    assert!(mid.0[PIC_FADE] <= 1.0 && mid.0[PIC_FADE] > 0.5, "no overshoot past what a value may be: {mid:?}");
    assert_eq!(mid.0[PIC_FOCUS], PIC_LIMITS[PIC_FOCUS].2);
}

#[test]
fn the_shake_is_small_smooth_and_off_at_nothing() {
    assert_eq!(shake(12.0, 0.0), [0.0; 3]);
    let mut last = shake(0.0, 1.0);
    let mut most = 0.0f32;
    for i in 1..6000 {
        let s = shake(i as f64 / 60.0, 1.0);
        for c in 0..3 {
            most = most.max(s[c].abs());
            assert!((s[c] - last[c]).abs() < 0.25, "a frame's step at {i}");
        }
        last = s;
    }
    assert!(most > 0.8 && most <= 1.6, "{most}");
}

#[test]
fn a_glide_gets_to_speed_and_stops() {
    let mut g = Glide::new();
    assert_eq!(g.fly([6.0, 0.0, 0.0], 0.0, 0.5), [3.0, 0.0, 0.0], "with no glide a move is at once");
    g.stop();
    let first = g.fly([6.0, 0.0, 0.0], 1.0, 1.0 / 60.0)[0];
    assert!(first > 0.0 && first < 0.01, "{first}");
    for _ in 0..120 {
        g.fly([6.0, 0.0, 0.0], 1.0, 1.0 / 60.0);
    }
    assert!((g.vel[0] - 6.0).abs() < 0.05);
    for _ in 0..400 {
        g.fly([0.0; 3], 1.0, 1.0 / 60.0);
    }
    assert_eq!(g.vel, [0.0; 3]);
    // the look: over the seam of the circle the short way, and there in the end
    assert_eq!(g.look(179.0, 90.0, 0.5, 1.0 / 60.0), (179.0, 90.0));
    let (yaw, _) = g.look(-171.0, 80.0, 0.5, 1.0 / 60.0);
    assert!(yaw > 178.9 || yaw < -179.0, "{yaw}");
    for _ in 0..240 {
        g.look(-171.0, 80.0, 0.5, 1.0 / 60.0);
    }
    let (yaw, pitch) = g.look(-171.0, 80.0, 0.5, 1.0 / 60.0);
    assert!((yaw + 171.0).abs() < 0.01 && (pitch - 80.0).abs() < 0.01, "{yaw} {pitch}");
}
