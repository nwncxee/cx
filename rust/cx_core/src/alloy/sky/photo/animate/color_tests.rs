//! The color track: what the Color tab hands in and gets back, with keys and without; and undo over every track.

use super::*;
use crate::alloy::pass::grade::{P_CONTRAST, Start};
use crate::alloy::sky::photo::SCENE_COVER;

fn look(contrast: f32) -> Look {
    let mut l = Look::default();
    assert!(l.recipe.set(P_CONTRAST, contrast));
    l
}

fn setup() -> (Photo, SkySession) {
    let (mut p, s) = (Photo::new(), SkySession::new());
    p.enter();
    assert_eq!(p.anim_do(&s, DO_ON, 1, 0.0), DONE);
    assert_eq!(p.anim_do(&s, DO_LANE, LANE_LOOK as i32, 0.0), DONE);
    (p, s)
}

/// The contrast the tab is to show, whether it is the player's and whether it moves; `None` while nothing changed.
fn due(p: &mut Photo) -> Option<(f32, bool, bool)> {
    p.look_due().map(|d| (d.look.recipe.v[P_CONTRAST], d.made, d.moving))
}

#[test]
fn a_look_is_keyed_played_edited_and_given_back() {
    let (mut p, mut s) = setup();
    p.look_edit(&look(10.0), true, 1);
    assert_eq!(due(&mut p), Some((10.0, true, false)));
    assert_eq!(due(&mut p), None, "nothing changed since");
    assert_eq!(p.anim_do(&s, DO_SET_KEY, 0, 0.0), DONE);
    assert_eq!(p.anim_do(&s, DO_SCRUB, 0, 4.0), DONE);
    // between keys a change makes a key; here it is the second
    p.look_edit(&look(50.0), true, 2);
    let v = p.anim_view();
    assert_eq!((v.look_keys, v.keys, v.sel, v.head, v.lane), (2, 2, 1, 4.0, LANE_LOOK));
    p.anim.line.look.get_mut(0).unwrap().ease = Ease::Linear;
    assert_eq!(p.anim_do(&s, DO_SCRUB, 0, 2.0), DONE);
    assert_eq!(due(&mut p), Some((30.0, true, false)));
    // it plays with the CX sky off, each frame another look, and the last one still
    assert!(!p.sky());
    assert_eq!(p.anim_do(&s, DO_PLAY, 0, 0.0), DONE);
    p.flush(&mut s, 1.0);
    p.flush(&mut s, 1.2);
    let (c, made, moving) = due(&mut p).unwrap();
    assert!((c - 32.0).abs() < 1e-3 && made && moving, "{c}");
    assert!(due(&mut p).is_some(), "it plays: every frame is due");
    // a change while it plays pauses it and lands where the player saw it
    p.look_edit(&look(-5.0), true, 3);
    assert_eq!((p.anim_view().state, p.anim_view().look_keys, due(&mut p)), (PAUSED, 3, Some((-5.0, true, false))));
    // out of photo mode, and with the keys gone, the player has their own look back
    p.leave(&mut s, 2.0);
    assert_eq!(due(&mut p), Some((10.0, true, false)));
    p.enter();
    assert_eq!(due(&mut p), Some((-5.0, true, false)));
    assert_eq!(p.anim_do(&s, DO_CLEAR, 0, 0.0), DONE);
    assert_eq!(due(&mut p), Some((10.0, true, false)));
}

#[test]
fn a_followed_lut_is_no_change_of_the_players() {
    let (mut p, s) = setup();
    p.look_edit(&look(7.0), false, 1);
    assert_eq!((p.undos(), due(&mut p)), ((0, 0), Some((7.0, false, false))));
    assert_eq!(p.anim_do(&s, DO_SET_KEY, 0, 0.0), DONE);
    p.look_edit(&look(9.0), false, 1);
    assert_eq!(due(&mut p), Some((7.0, true, false)), "the key has the tab");
    assert_eq!(p.anim_do(&s, DO_DELETE, 0, 0.0), DONE);
    assert_eq!(due(&mut p), Some((7.0, false, false)), "and the game's LUT after it");
}

#[test]
fn replace_takes_the_key_that_is_there_and_makes_none() {
    let (mut p, s) = setup();
    let at = |x: f32| CamState { pos: [x, 0.0, 0.0], ..CamState::default() };
    assert_eq!(p.anim_do(&s, DO_REPLACE, 0, 0.0), REFUSED);
    for x in [1.0, 2.0] {
        assert_eq!(p.anim_do_at(&s, DO_CAM_NEXT, 0, 4.0, &at(x)), DONE);
    }
    assert_eq!(p.anim_do(&s, DO_SELECT, 0, 0.0), DONE);
    // flown off it, the key is still the one a press replaces
    p.cam_release();
    assert_eq!((p.anim_view().target, p.anim_view().cam_held), (0, 0));
    assert_eq!(p.anim_do_at(&s, DO_REPLACE, 0, 0.0, &at(9.0)), DONE);
    assert_eq!((p.anim_view().keys, p.cam_key_place(0, [0.0; 3])), (2, Some([9.0, 0.0, 0.0])));
    // the playhead stands on it, so coming back to the track selects it
    assert_eq!(p.anim_do(&s, DO_LANE, LANE_PIC as i32, 0.0), DONE);
    assert_eq!(p.anim_do(&s, DO_LANE, LANE_CAM as i32, 0.0), DONE);
    assert_eq!((p.anim_view().sel, p.anim_view().target), (0, 0));
    assert_eq!(p.anim_do(&s, DO_SCRUB, 0, 2.0), DONE);
    assert_eq!((p.anim_view().target, p.anim_do(&s, DO_REPLACE, 0, 0.0)), (-1, REFUSED));
}

#[test]
fn undo_goes_back_over_every_track_and_forward_again() {
    let (mut p, mut s) = setup();
    p.set_sky(true);
    p.flush(&mut s, 0.0);
    let cover = |p: &Photo, s: &SkySession| p.scene(s, SCENE_COVER);
    let first = cover(&p, &s);
    // a drag is one step; the button's release ends it
    for v in [0.1, 0.2, 0.3] {
        p.edit_step(&s, SCENE_STEP | SCENE_COVER as u32, |p, s| p.set_scene(s, SCENE_COVER, v));
    }
    p.settle();
    p.edit_step(&s, SCENE_STEP | SCENE_COVER as u32, |p, s| p.set_scene(s, SCENE_COVER, 0.8));
    p.look_edit(&look(20.0), true, 4);
    p.settle();
    // a color drag's last move arrives after the release, and is still that drag
    p.look_edit(&look(25.0), true, 4);
    assert_eq!(p.anim_do(&s, DO_SET_KEY, 0, 0.0), DONE);
    assert_eq!(p.anim_do(&s, DO_SCRUB, 0, 5.0), DONE);
    p.look_edit(&look(60.0), true, 5);
    assert_eq!((p.undos(), p.anim_view().look_keys), ((5, 0), 2));
    // what changes nothing is no step
    assert_eq!(p.anim_do(&s, DO_DAYS, 1, 0.0), REFUSED);
    p.edit_step(&s, 0, |_, _| ());
    assert_eq!(p.undos(), (5, 0));

    assert_eq!(p.anim_do(&s, DO_UNDO, 0, 0.0), DONE);
    assert_eq!((p.anim_view().look_keys, p.anim_view().head), (1, 5.0));
    assert_eq!(due(&mut p).unwrap().0, 25.0);
    assert_eq!(p.anim_do(&s, DO_UNDO, 0, 0.0), DONE);
    assert_eq!((p.anim_view().look_keys, due(&mut p)), (0, Some((25.0, true, false))));
    assert_eq!(p.anim_do(&s, DO_UNDO, 0, 0.0), DONE);
    assert_eq!(due(&mut p), Some((0.0, false, false)), "the whole color drag, and the game's LUT shows again");
    assert_eq!((p.anim_do(&s, DO_UNDO, 0, 0.0), cover(&p, &s)), (DONE, 0.3));
    assert_eq!((p.anim_do(&s, DO_UNDO, 0, 0.0), cover(&p, &s)), (DONE, first));
    assert_eq!((p.anim_do(&s, DO_UNDO, 0, 0.0), p.undos()), (REFUSED, (0, 5)));
    for _ in 0..5 {
        assert_eq!(p.anim_do(&s, DO_REDO, 0, 0.0), DONE);
    }
    assert_eq!((p.anim_view().look_keys, due(&mut p).unwrap().0, p.undos()), (2, 60.0, (5, 0)));
    // a change after an undo leaves nothing to bring back
    assert_eq!(p.anim_do(&s, DO_UNDO, 0, 0.0), DONE);
    assert_eq!(p.anim_do(&s, DO_LENGTH, 0, 30.0), DONE);
    assert_eq!(p.undos(), (5, 0));
}

#[test]
fn a_color_track_goes_through_a_file() {
    let (mut p, s) = setup();
    let mut a = look(12.5);
    a.recipe.curves[2] = crate::alloy::pass::grade::Curve::of(&[[0.0, 0.0], [0.25, 0.5], [1.0, 1.0]]).unwrap();
    a.recipe.start = Some(Start { name: "lut_dusk".into(), sum: 0xfeed_0000_0000_0001 });
    p.look_edit(&a, true, 1);
    assert_eq!(p.anim_do(&s, DO_SET_KEY, 0, 0.0), DONE);
    assert_eq!(p.anim_do(&s, DO_SCRUB, 0, 6.0), DONE);
    p.look_edit(&look(-30.0), true, 2);
    let text = p.to_file();
    let mut q = Photo::new();
    q.enter();
    assert_eq!(q.open_file(&s, &text).as_deref(), Ok(""));
    assert_eq!(q.to_file(), text);
    assert_eq!(q.anim.line.look.keys()[0].state.recipe, a.recipe);
    assert_eq!(q.looks_wanted(), [a.recipe.start.clone().unwrap()], "asked for once, though two looks start from it");
    // a file without colors leaves the player's look alone
    let plain = Photo::new().to_file();
    assert!(!plain.contains("color") && p.open_file(&s, &plain).is_ok());
    assert_eq!((p.anim_view().look_keys, p.anim.grading.own.recipe == a.recipe), (0, true));
    // and loading is a step like any other
    assert!(p.undo(true) && p.to_file() == text);
}

#[test]
fn the_cx_sky_switch_follows_the_server_until_it_is_pressed() {
    let (mut p, mut s) = (Photo::new(), SkySession::new());
    p.enter();
    p.flush(&mut s, 0.0);
    assert!(!p.sky() && !s.engine_on());
    s.server_apply("sky.driver", "server", 1.0).unwrap();
    p.flush(&mut s, 1.0);
    assert!(p.sky() && s.engine_on());
    assert!(!p.holds() && !s.engine().live.photo, "following holds no line and draws no finer clouds");
    p.set_sky(false);
    p.flush(&mut s, 2.0);
    assert!(!p.sky() && !s.engine_on(), "off is off, also where the server drives");
    p.leave(&mut s, 3.0);
    assert!(s.engine_on(), "and the server's sky is back outside photo mode");
    p.enter();
    p.set_sky(true);
    s.server_apply("sky.driver", "none", 4.0).unwrap();
    p.flush(&mut s, 4.0);
    assert!(p.sky() && s.engine_on(), "the player's own press outlasts the server's switch");
}
