//! The camera's and the picture's tracks on photo mode's timeline: who has the camera, what a key takes, the starting
//! moves, and what a file keeps.

use super::*;
use crate::camera::film::{PIC_BLUR, PIC_FADE, PIC_FOCUS};

fn here(x: f32, y: f32, z: f32) -> CamState {
    CamState { pos: [x, y, z], from: [0.0, 0.0, 0.0], yaw: 10.0, pitch: 80.0, roll: 0.0, fov: 50.0, shake: 0.0 }
}

/// Photo mode up with Animate on and the server's own sky, as indoors.
fn up() -> (SkySession, Photo) {
    let (mut s, mut p) = (SkySession::new(), Photo::new());
    p.enter();
    p.flush(&mut s, 0.0);
    assert_eq!(p.anim_do(&s, DO_ON, 1, 0.0), DONE);
    (s, p)
}

fn next(p: &mut Photo, s: &SkySession, c: CamState) {
    assert_eq!(p.anim_do_at(s, DO_CAM_NEXT, 0, 4.0, &c), DONE);
}

#[test]
fn a_path_plays_without_the_cx_sky_and_lets_go_when_flown_off() {
    let (mut s, mut p) = up();
    assert_eq!(p.anim_do(&s, DO_PLAY, 0, 0.0), REFUSED, "nothing to play");
    next(&mut p, &s, here(0.0, 0.0, 2.0));
    next(&mut p, &s, here(8.0, 0.0, 2.0));
    let v = p.anim_view();
    assert_eq!((v.lane, v.cam_keys, v.sky_keys, v.sel, v.head), (LANE_CAM, 2, 0, 1, 4.0));
    assert_eq!(p.cam_now([0.0; 3]).map(|c| c.pos), Some([8.0, 0.0, 2.0]));
    p.cam_release();
    assert!(p.cam_now([0.0; 3]).is_none(), "flown off a key, the camera is the player's");
    assert_eq!(p.anim_do(&s, DO_STOP, 0, 0.0), DONE);
    p.flush(&mut s, 1.0);
    assert_eq!(p.anim_do(&s, DO_PLAY, 0, 0.0), DONE);
    p.cam_release();
    for i in 1..=20 {
        p.flush(&mut s, 1.0 + i as f64 * 0.1);
    }
    let c = p.cam_now([0.0; 3]).expect("what plays has the camera");
    assert!((p.anim_view().head - 2.0).abs() < 1e-6 && (c.pos[0] - 4.0).abs() < 1e-3, "{c:?}");
    assert!(!p.holds() && s.local_keys().next().is_none(), "and no sky line was made for it");
    p.leave(&mut s, 4.0);
    assert!(p.cam_now([0.0; 3]).is_none() && p.pic_now().is_none());
}

#[test]
fn focus_on_me_is_the_distance_to_the_characters_eyes_and_blurs_what_is_past_it() {
    let (s, mut p) = up();
    let at = CamState { pos: [3.0, 4.0, 2.4], from: [0.0, 0.0, 1.0], ..here(0.0, 0.0, 0.0) };
    assert_eq!(p.anim_do_at(&s, DO_FOCUS_ME, 0, 0.0, &at), DONE);
    assert_eq!((p.pic_shown().0[PIC_FOCUS], p.pic_shown().0[PIC_BLUR]), (5.0, 1.0));
    assert_eq!(p.anim_do(&s, DO_PIC, PIC_BLUR as i32, 2.5), DONE);
    assert_eq!(p.anim_do_at(&s, DO_FOCUS_ME, 0, 0.0, &at), DONE);
    assert_eq!(p.pic_shown().0[PIC_BLUR], 2.5, "a blur the player set stays");
}

#[test]
fn a_starting_move_goes_on_following_the_character() {
    let (s, mut p) = up();
    assert_eq!(p.anim_do(&s, DO_CAM_FLAGS, (CAM_FOLLOW | CAM_CLOSED) as i32, 0.0), DONE);
    assert_eq!(p.anim_do_at(&s, DO_PUSH_IN, 0, 0.0, &here(0.0, 8.0, 2.0)), DONE);
    assert_eq!(p.anim_view().cam_flags, CAM_FOLLOW | CAM_FACE);
}

#[test]
fn an_open_path_stands_at_its_end_and_the_timeline_fits_it_until_it_is_made_longer() {
    let (s, mut p) = up();
    next(&mut p, &s, here(0.0, 0.0, 2.0));
    next(&mut p, &s, here(8.0, 0.0, 2.0));
    assert_eq!((p.anim_view().length, p.anim_view().mode), (4.0, MODE_LOOP));
    assert_eq!(p.anim_do(&s, DO_LENGTH, 0, 20.0), DONE);
    next(&mut p, &s, here(8.0, 8.0, 2.0));
    assert_eq!(p.anim_view().length, 20.0);
    assert_eq!(p.anim_do(&s, DO_SCRUB, 0, 15.0), DONE);
    assert_eq!(p.cam_now([0.0; 3]).map(|c| c.pos), Some([8.0, 8.0, 2.0]));
    assert_eq!(p.anim_do(&s, DO_CAM_FLAGS, CAM_CLOSED as i32, 0.0), DONE);
    assert!(p.cam_now([0.0; 3]).is_some_and(|c| c.pos[1] < 6.0), "a closed one is on its way back");
    assert_eq!((p.anim_do(&s, DO_FIT, 0, 0.0), p.anim_view().length, p.anim_view().head), (DONE, 8.0, 8.0));
}

#[test]
fn set_key_takes_the_camera_and_nothing_else_moves_a_key() {
    let (s, mut p) = up();
    next(&mut p, &s, here(1.0, 0.0, 2.0));
    p.cam_release();
    assert_eq!(p.anim_do_at(&s, DO_SET_KEY, 0, 0.0, &here(3.0, 3.0, 3.0)), DONE);
    assert_eq!((p.anim_view().cam_keys, p.cam_now([0.0; 3]).map(|c| c.pos)), (1, Some([3.0, 3.0, 3.0])));
    assert_eq!(p.anim_do(&s, DO_CAM_LENS, 0, 30.0), DONE);
    assert_eq!(p.anim_do(&s, DO_CAM_SHAKE, 0, 0.5), DONE);
    let c = p.cam_now([0.0; 3]).expect("a key");
    assert_eq!((c.fov, c.shake, p.anim_view().shake), (30.0, 0.5, 0.5));
    assert_eq!(p.anim_do(&s, DO_LANE, LANE_PIC as i32, 0.0), DONE);
    assert_eq!(p.anim_do(&s, DO_CAM_LENS, 0, 40.0), REFUSED, "no camera key is selected now");
}

#[test]
fn even_pace_keeps_the_keys_and_the_ends_and_levels_the_speed() {
    let (s, mut p) = up();
    for x in [0.0, 1.0, 9.0, 12.0] {
        next(&mut p, &s, here(x, 0.0, 2.0));
    }
    assert_eq!(p.anim_do(&s, DO_CAM_PACE, 0, 0.0), DONE);
    let t: Vec<f64> = (0..4).filter_map(|i| p.anim_key(i)).map(|(t, _)| t).collect();
    assert!(t[0] == 0.0 && t[3] == 12.0 && (t[1] - 1.0).abs() < 0.2 && (t[2] - 9.0).abs() < 0.2, "{t:?}");
}

#[test]
fn the_picture_is_edited_as_the_sky_is() {
    let (s, mut p) = up();
    assert!(p.pic_now().is_some_and(|(_, blurs)| !blurs), "untouched, the settings keep depth of field");
    assert_eq!(p.anim_do(&s, DO_PIC, PIC_BLUR as i32, 2.0), DONE);
    assert_eq!((p.anim_view().pic_keys, p.pic_now().map(|(v, b)| (v.0[PIC_BLUR], b))), (0, Some((2.0, true))));
    assert_eq!(p.anim_do(&s, DO_LANE, LANE_PIC as i32, 0.0), DONE);
    assert_eq!(p.anim_do(&s, DO_SET_KEY, 0, 0.0), DONE);
    assert_eq!(p.anim_do(&s, DO_SCRUB, 0, 10.0), DONE);
    assert_eq!(p.anim_do(&s, DO_PIC, PIC_FADE as i32, 1.0), DONE);
    assert_eq!(p.anim_view().pic_keys, 2, "with keys, a change is a key where the player sees it");
    assert_eq!(p.anim_do(&s, DO_SCRUB, 0, 5.0), DONE);
    let v = p.anim_view().pic;
    assert!((v[PIC_FADE] - 0.5).abs() < 1e-6 && v[PIC_BLUR] == 2.0, "{v:?}");
}

#[test]
fn a_curve_goes_on_the_selected_key_of_any_track() {
    let (s, mut p) = up();
    assert!(!p.anim_set_curve([0.1, 0.2, 0.3, 0.4]));
    next(&mut p, &s, here(0.0, 0.0, 2.0));
    assert!(p.anim_set_curve([-1.0, 9.0, 0.3, f32::MIN]));
    let v = p.anim_view();
    assert_eq!((v.sel_ease, v.sel_curve), (Ease::Curve as u32, [0.0, 2.0, 0.3, -1.0]));
    assert_eq!(p.anim_do(&s, DO_DUPLICATE, 0, 0.0), DONE);
    assert_eq!((p.anim_view().keys, p.anim_view().sel_curve), (2, v.sel_curve));
}

#[test]
fn the_starting_moves_face_the_character_from_where_the_camera_is() {
    for (cmd, keys, mode, flags) in [
        (DO_ORBIT, 8, MODE_LOOP, CAM_FACE | CAM_CLOSED),
        (DO_PUSH_IN, 2, MODE_ONCE, CAM_FACE),
        (DO_RISE, 2, MODE_ONCE, CAM_FACE),
    ] {
        let (s, mut p) = up();
        assert_eq!(p.anim_do_at(&s, cmd, 0, 0.0, &here(6.0, 0.0, 3.0)), DONE);
        let v = p.anim_view();
        assert_eq!((v.cam_keys, v.mode, v.state, v.cam_flags), (keys, mode, PLAYING, flags));
        let c = p.cam_now([0.0; 3]).expect("a path");
        assert!((c.pos[0] - 6.0).abs() < 1e-4 && (c.yaw - 90.0).abs() < 1e-2, "{c:?}");
    }
    // an orbit is a circle, all the way round and over the seam
    let (s, mut p) = up();
    assert_eq!(p.anim_do_at(&s, DO_ORBIT, 0, 0.0, &here(6.0, 0.0, 3.0)), DONE);
    for i in 0..240 {
        p.anim.head = i as f64 * 0.1;
        let c = p.cam_now([0.0; 3]).expect("a path").pos;
        let r = (c[0] * c[0] + c[1] * c[1]).sqrt();
        assert!((r - 6.0).abs() < 0.1, "{r} at {i}");
    }
}

#[test]
fn bring_here_moves_the_path_with_its_character() {
    let (s, mut p) = up();
    next(&mut p, &s, here(5.0, 0.0, 2.0));
    let mut far = here(0.0, 0.0, 0.0);
    far.from = [50.0, 60.0, 1.0];
    assert_eq!(p.anim_do_at(&s, DO_CAM_HERE, 0, 0.0, &far), DONE);
    assert_eq!(p.cam_now(far.from).map(|c| (c.pos, c.from)), Some(([55.0, 60.0, 3.0], [50.0, 60.0, 1.0])));
}

#[test]
fn a_file_keeps_the_path_the_picture_and_the_curves() {
    let (s, mut p) = up();
    let bare = p.to_file();
    assert!(!bare.contains("camera") && !bare.contains("picture") && !bare.contains("\"sky\""), "{bare}");
    next(&mut p, &s, here(1.5, -2.25, 2.0));
    assert!(p.anim_set_curve([0.1, -0.5, 0.9, 1.5]));
    next(&mut p, &s, here(8.0, 0.1, 2.0));
    assert_eq!(p.anim_do(&s, DO_CAM_FLAGS, (CAM_FOLLOW | CAM_FACE) as i32, 0.0), DONE);
    assert_eq!(p.anim_do(&s, DO_LANE, LANE_PIC as i32, 0.0), DONE);
    assert_eq!(p.anim_do(&s, DO_PIC, PIC_FOCUS as i32, 11.0), DONE);
    assert_eq!(p.anim_do(&s, DO_SET_KEY, 0, 0.0), DONE);
    let text = p.to_file();
    let mut q = Photo::new();
    q.enter();
    assert_eq!(q.open_file(&s, &text), Ok(String::new()));
    assert_eq!(q.to_file(), text);
    assert!(!q.sky(), "a path made without the CX sky does not switch it on");
    let (a, b) = (p.kept(), q.kept());
    assert!(a.cam == b.cam && a.pic == b.pic && a.cam_flags == b.cam_flags && a.still == b.still);
    assert_eq!(a.cam[0].curve, [0.1, -0.5, 0.9, 1.5]);
    // a damaged key is left out, the rest come
    let broken = text.replacen("\"at\": [1.5,-2.25,2]", "\"at\": [1.5]", 1);
    assert_ne!(broken, text);
    assert!(q.open_file(&s, &broken).is_ok());
    assert_eq!(q.kept().cam.len(), 1);
}
