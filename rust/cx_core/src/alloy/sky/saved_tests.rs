//! A photo-mode sky to a file's text and back: all of it, over the look or the server's sky, with what plays left out,
//! and a file from another version or a hand edit read as far as it goes.

use alloc::string::String;
use alloc::vec::Vec;

use super::photo::animate::*;
use super::photo::saved::*;
use super::photo::*;
use super::*;

fn idx(name: &str) -> usize {
    FIELDS.iter().position(|f| f.name == name).unwrap_or_else(|| panic!("no field {name}"))
}

fn up() -> (SkySession, Photo) {
    let mut s = SkySession::new();
    let mut p = Photo::new();
    p.enter();
    p.set_sky(true);
    p.flush(&mut s, 0.0);
    (s, p)
}

fn packed(s: &SkySession, now: f64) -> Vec<f32> {
    let mut out = alloc::vec![f32::NAN; SKY_FLOATS];
    assert!(s.engine().pack(now, &mut out));
    out
}

/// A sky with something of everything: a look, a number, a colour, an array's worth of scene, Selune and her Tears.
fn made() -> (SkySession, Photo) {
    let (mut s, mut p) = up();
    assert!(p.set_base(&s, "avernus"));
    p.set(&s, idx("STARS"), 0, 0.123_456_79);
    p.set(&s, idx("SKY_MOON_COLOR"), 1, 0.3);
    p.set_place(true);
    p.set_scene(&s, SCENE_SUN_EL, -7.3);
    p.set_scene(&s, SCENE_COVER, 0.61);
    p.set_scene(&s, SCENE_TINT_G, 1.7);
    p.set_moon(&s, true);
    p.shuffle_tears(&s);
    p.flush(&mut s, 1.0);
    (s, p)
}

#[test]
fn a_saved_sky_draws_the_same_in_another_session() {
    let (s, p) = made();
    let text = p.to_file();
    let (mut s2, mut p2) = up();
    assert_eq!(p2.open_file(&s2, &text), Ok(String::new()));
    p2.flush(&mut s2, 1.0);
    assert_eq!(p2.error(), "");
    assert_eq!(packed(&s2, 1.0), packed(&s, 1.0));
    assert_eq!(p2.base(), Some("avernus"));
    assert_eq!(p2.touched_count(), p.touched_count());
    assert_eq!(p2.to_file(), text, "a file saved again is the same file");
}

#[test]
fn every_field_comes_back_exactly() {
    let (s, mut p) = up();
    for (i, f) in FIELDS.iter().enumerate() {
        let (lo, hi) = f.range.unwrap_or((0.0, 1.0));
        for c in 0..f.width {
            p.set(&s, i, c, lo + (hi - lo) * (0.1 + 0.8 * ((i * 7 + c * 3) % 11) as f32 / 11.0));
        }
    }
    let (s2, mut p2) = up();
    assert_eq!(p2.open_file(&s2, &p.to_file()), Ok(String::new()));
    for (i, f) in FIELDS.iter().enumerate() {
        assert_eq!(p2.touched(i), p.touched(i), "{}", f.name);
        for c in 0..f.width {
            assert_eq!(p2.get(&s2, i, c), p.get(&s, i, c), "{} {c}", f.name);
        }
    }
}

#[test]
fn the_animation_comes_back_with_its_keys_and_stands_at_its_start() {
    let (mut s, mut p) = made();
    p.anim_do(&s, DO_ON, 1, 0.0);
    assert_eq!(p.anim_do(&s, DO_DAY_PASSES, 0, 0.0), DONE);
    p.anim_do(&s, DO_SELECT, 1, 0.0);
    p.anim_do(&s, DO_EASE, 2, 0.0);
    p.anim_do(&s, DO_DAYS, 3, 0.0);
    p.anim_do(&s, DO_MODE, MODE_BACK as i32, 0.0);
    p.anim_do(&s, DO_SPEED, 0, 1.5);
    p.anim_do(&s, DO_SCRUB, 0, 0.0);
    p.flush(&mut s, 2.0);
    let text = p.to_file();

    let (mut s2, mut p2) = up();
    assert_eq!(p2.open_file(&s2, &text), Ok(String::new()));
    p2.flush(&mut s2, 2.0);
    let v = p2.anim_view();
    assert_eq!((v.on, v.state, v.keys, v.mode, v.speed, v.head), (1, STOPPED, 4, MODE_BACK, 1.5, 0.0));
    for i in 0..4 {
        assert_eq!(p2.anim_key(i), p.anim_key(i));
        let (a, b) = (p.anim_key_state(i).unwrap(), p2.anim_key_state(i).unwrap());
        for f in FIELDS.iter().filter(|f| f.group != Group::State) {
            let r = f.offset..f.offset + f.width;
            assert_eq!(a.vals[r.clone()], b.vals[r], "key {i} {}", f.name);
        }
        assert_eq!((&a.base, a.hour, a.days, a.sun, a.moon, a.phase), (&b.base, b.hour, b.days, b.sun, b.moon, b.phase));
        assert_eq!((a.cover, a.storm, a.tint, a.seed, a.stars), (b.cover, b.storm, b.tint, b.seed, b.stars));
    }
    // the player's own sky, under the keys, came along
    p2.anim_do(&s2, DO_CLEAR, 0, 0.0);
    p2.flush(&mut s2, 3.0);
    assert_eq!((p2.base(), p2.scene(&s2, SCENE_COVER)), (Some("avernus"), 0.61));
}

#[test]
fn what_runs_is_not_what_is_saved() {
    let (mut s, mut p) = up();
    p.set_scene(&s, SCENE_HOUR, 6.0);
    p.anim_do(&s, DO_ON, 1, 0.0);
    p.flush(&mut s, 0.0);
    let still = p.to_file();
    assert_eq!(p.anim_do(&s, DO_PLAY, 0, 0.0), DONE);
    for i in 1..=60 {
        p.flush(&mut s, i as f64 / 60.0);
    }
    assert!(p.scene(&s, SCENE_HOUR) > 6.1, "the hour runs");
    assert_eq!(p.to_file(), still, "the hour the player set is the one kept");
}

#[test]
fn a_file_from_elsewhere_is_read_as_far_as_it_goes() {
    let (mut s, mut p) = made();
    let was = p.to_file();
    for bad in ["", "{", "[1]", "{\"look\": \"avernus\"}", "2DA V2.0"] {
        assert!(p.open_file(&s, bad).is_err(), "{bad}");
        assert_eq!(p.to_file(), was, "a refused file changes nothing");
    }
    let text = r#"{"cx_photo_sky": 9, "look": "atlantis", "place": 3, "selune": "yes",
        "fields": {"STARS": 1e9, "NO_SUCH_FIELD": 1, "SKY_MOON_COLOR": [1], "SKY_SUN_DIR": [0,0,1], "MOONDISC": null},
        "scene": {"hour": 99, "sun_azimuth": 40, "cover": "much"},
        "animation": {"on": true, "mode": -4, "length": 1e300, "speed": 0, "keys": [7, {"time": -3, "days": 1e12}, {"ease": "hold"}]}}"#;
    let note = p.open_file(&s, text).unwrap();
    assert!(note.contains("atlantis") && note.contains("unknown to this version: 4"), "{note}");
    p.flush(&mut s, 5.0);
    assert_eq!(p.error(), "");
    let v = p.anim_view();
    assert_eq!((v.keys, v.mode, v.length), (1, MODE_LOOP, 600.0), "a key with no time is none");
    assert!(v.speed > 0.0 && p.anim_key_state(0).unwrap().days <= 30);
    p.anim_do(&s, DO_CLEAR, 0, 0.0);
    assert_eq!((p.base(), p.touched_count(), p.scene(&s, SCENE_HOUR)), (None, 1, 24.0));
    assert_eq!(p.get(&s, idx("STARS"), 0), FIELDS[idx("STARS")].range.unwrap().1);
    assert!(p.scene_touched(SCENE_SUN_EL) && !p.scene_touched(SCENE_COVER));
}

#[test]
fn it_knows_what_is_not_in_a_file_yet() {
    let (s, mut p) = up();
    assert!(!p.unfiled(), "nothing made yet");
    p.set(&s, idx("STARS"), 0, 0.5);
    assert!(p.unfiled());
    p.mark_filed(p.to_file());
    assert!(!p.unfiled());
    p.anim_do(&s, DO_LENGTH, 0, 90.0);
    assert!(p.unfiled(), "the timeline counts");
    let text = p.to_file();
    p.open_file(&s, &text).unwrap();
    assert!(!p.unfiled());
}

#[test]
fn a_name_is_a_file_name_everywhere() {
    for good in ["Dawn over Toril", "Selûne's rise (2)", "a", "console", "com", "Żółw"] {
        assert_eq!(name_refusal(good), None, "{good}");
    }
    let long = "x".repeat(NAME_MAX + 1);
    for bad in ["", " a", "a ", "../x", "a/b", "a\\b", "a.b", "a:b", "nul", "CON", "Com1", "lpt9", "a\nb", &long] {
        assert!(name_refusal(bad).is_some(), "{bad}");
    }
}
