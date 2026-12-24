//! Photo mode's animation over a session: the direct path draws what the same sky sent by lines draws and gives back
//! what was there, the transport, run time, the edits that go to keys, the starting points and the sky's clock.

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use super::photo::animate::*;
use super::photo::*;
use super::timeline::Ease;
use super::*;

fn idx(name: &str) -> usize {
    FIELDS.iter().position(|f| f.name == name).unwrap_or_else(|| panic!("no field {name}"))
}

fn packed(s: &SkySession, now: f64) -> Vec<f32> {
    let mut out = vec![f32::NAN; SKY_FLOATS];
    assert!(s.engine().pack(now, &mut out));
    out
}

/// Photo mode up at `now` 0 with the CX sky and Animate on.
fn up() -> (SkySession, Photo) {
    let mut s = SkySession::new();
    let mut p = Photo::new();
    p.enter();
    p.set_sky(true);
    p.flush(&mut s, 0.0);
    assert_eq!(p.anim_do(&s, DO_ON, 1, 0.0), DONE);
    (s, p)
}

/// `secs` seconds at 60 frames a second from `now`; the second it ends at.
fn play(s: &mut SkySession, p: &mut Photo, now: f64, secs: f64) -> f64 {
    let n = (secs * 60.0).round() as usize;
    for i in 1..=n {
        p.flush(s, now + i as f64 / 60.0);
    }
    now + n as f64 / 60.0
}

fn same(a: &[f32], b: &[f32]) {
    for f in FIELDS {
        for c in f.offset..f.offset + f.width {
            assert!((a[c] - b[c]).abs() <= 1e-6 * a[c].abs().max(1.0), "{}: {} {}", f.name, a[c], b[c]);
        }
    }
}

fn lines(s: &SkySession) -> Vec<String> {
    s.local_keys().map(String::from).collect()
}

#[test]
fn the_time_photo_mode_was_closed_for_never_plays() {
    let (mut s, mut p) = up();
    p.leave(&mut s, 1.0);
    p.enter();
    assert_eq!(p.anim_do(&s, DO_DAY_PASSES, 0, 0.0), DONE);
    p.flush(&mut s, 100.0);
    assert_eq!(p.anim_view().head, 0.0, "the first frame only starts the clock");
    p.flush(&mut s, 100.1);
    assert!((p.anim_view().head - 0.1).abs() < 1e-9, "{:?}", p.anim_view());
}

#[test]
fn a_key_draws_what_the_same_sky_draws_by_lines() {
    for (place, moon) in [(false, true), (true, true), (false, false)] {
        let (mut s, mut p) = up();
        assert!(p.edit_base(&s, "avernus"));
        p.edit(&s, |p, s| p.set(s, idx("CLOUD_WIND_KMS"), 0, 0.05));
        for (slot, v) in [(SCENE_HOUR, 21.3), (SCENE_COVER, 0.6), (SCENE_STORM, 0.2), (SCENE_PHASE, 0.3), (SCENE_TINT_G, 1.4)] {
            p.edit(&s, |p, s| p.set_scene(s, slot, v));
        }
        if place {
            p.edit(&s, |p, _| p.set_place(true));
            for (slot, v) in [(SCENE_SUN_AZ, 200.5), (SCENE_SUN_EL, -30.0), (SCENE_MOON_AZ, 10.0), (SCENE_MOON_EL, 44.0), (SCENE_STARS, 77.0)] {
                p.edit(&s, |p, s| p.set_scene(s, slot, v));
            }
        }
        p.edit(&s, |p, s| p.set_tears(s, true));
        p.edit(&s, |p, s| p.set_moon(s, moon));
        p.flush(&mut s, 1.0);
        let by_lines = packed(&s, 1.1);
        assert!(lines(&s).len() > 3 && !s.engine().direct_on());
        assert_eq!(p.anim_do(&s, DO_SET_KEY, 0, 0.0), DONE);
        p.flush(&mut s, 1.1);
        assert!(s.engine().direct_on());
        assert_eq!(lines(&s), ["sky.driver"], "nothing else is held by line");
        same(&packed(&s, 1.1), &by_lines);
        // a server's line rebuilds the engine: the animation's sky stays
        s.server_apply("sky.weather", r#"{"cover":0.1}"#, 2.5).unwrap();
        s.server_clear();
        same(&packed(&s, 1.1), &by_lines);
        // the animation off: the lines again, exactly
        assert_eq!(p.anim_do(&s, DO_ON, 0, 0.0), DONE);
        p.flush(&mut s, 3.0);
        assert!(!s.engine().direct_on());
        assert_eq!(packed(&s, 1.1), by_lines);
    }
}

#[test]
fn leaving_or_switching_off_gives_the_sky_back_as_it_was() {
    let mut s = SkySession::new();
    s.server_apply("sky.driver", "server", 0.0).unwrap();
    s.server_apply("sky.look", "astral", 0.0).unwrap();
    s.server_apply("sky.clock", r#"{"hour":20,"rate":0.1}"#, 0.0).unwrap();
    s.server_apply("sky.scene", r#"{"cover":0.4}"#, 0.0).unwrap();
    let before = packed(&s, 40.0);
    let mut p = Photo::new();
    p.enter();
    p.set_sky(true);
    p.anim_do(&s, DO_ON, 1, 0.0);
    p.anim_do(&s, DO_STORM, 0, 0.0);
    play(&mut s, &mut p, 0.0, 20.0);
    assert!(packed(&s, 40.0) != before);
    p.leave(&mut s, 21.0);
    assert_eq!(packed(&s, 40.0), before, "leaving photo mode");
    p.enter();
    p.flush(&mut s, 22.0);
    assert!(s.engine().direct_on() && p.anim_view().keys == 5, "the timeline is kept for the session");
    assert_eq!(p.anim_view().state, STOPPED);
    p.set_sky(false);
    p.flush(&mut s, 23.0);
    assert_eq!(packed(&s, 40.0), before, "the switch off");
}

#[test]
fn the_wires_ranges_hold_on_the_direct_path() {
    let mut s = SkySession::new();
    let mut d = DirectSky { vals: vec![f32::MAX; SKY_FLOATS], ..DirectSky::default() };
    (d.cover, d.storm, d.phase, d.tint) = (Some(7.0), Some(f32::NAN), Some(3.0), Some([-1.0, 2.0, 0.5]));
    (d.sun, d.hours, d.tears) = (Some([10.0, 140.0]), Some(f64::INFINITY), Some((true, f32::NAN)));
    s.photo_direct(Some(&d));
    let b = packed(&s, 0.0);
    assert!(b.iter().all(|v| v.is_finite()));
    for f in FIELDS.iter().filter(|f| f.group != Group::State) {
        let (lo, hi) = f.range.unwrap();
        assert!(b[f.offset..f.offset + f.width].iter().all(|v| *v >= lo && *v <= hi), "{}", f.name);
    }
    assert_eq!((b[off::SKY_COVER], b[off::SKY_STORM], b[off::SKY_MOON_PHASE]), (1.0, 0.0, 1.0));
    assert_eq!(b[off::SKY_CLOUD_TINT], 0.0);
    assert!((b[off::SKY_SUN_DIR + 2] - 1.0).abs() < 1e-6, "no higher than overhead");
    d.vals.pop();
    s.photo_direct(None);
    s.photo_direct(Some(&d));
    assert!(!s.engine().direct_on(), "a block of another length is not taken");
}

#[test]
fn with_no_keys_run_time_turns_the_day_either_way_and_stop_gives_the_hour_back() {
    let (mut s, mut p) = up();
    p.set_scene(&s, SCENE_HOUR, 23.0);
    p.flush(&mut s, 0.0);
    let was = packed(&s, 0.0);
    assert_eq!(p.anim_do(&s, DO_RUN, 0, 1.0), DONE);
    assert_eq!(p.anim_do(&s, DO_PLAY, 0, 0.0), DONE);
    let now = play(&mut s, &mut p, 0.0, 2.0);
    assert!((p.scene(&s, SCENE_HOUR) - 1.0).abs() < 1e-3, "past midnight in two seconds: {}", p.scene(&s, SCENE_HOUR));
    p.anim_do(&s, DO_RUN, 0, -1.0);
    let now = play(&mut s, &mut p, now, 3.0);
    assert!((p.scene(&s, SCENE_HOUR) - 22.0).abs() < 1e-3, "and back");
    // the slider moves the running hour
    p.edit(&s, |p, s| p.set_scene(s, SCENE_HOUR, 5.0));
    let now = play(&mut s, &mut p, now, 1.0);
    assert!((p.scene(&s, SCENE_HOUR) - 4.0).abs() < 1e-3);
    p.anim_do(&s, DO_PLAY, 0, 0.0);
    let hold = packed(&s, 9.0);
    play(&mut s, &mut p, now, 1.0);
    assert_eq!((p.anim_view().state, packed(&s, 99.0)), (PAUSED, packed(&s, 9.0)), "paused, the whole sky stands");
    assert_eq!(hold[off::SKY_SUN_DIR..off::SKY_SUN_DIR + 3], packed(&s, 9.0)[off::SKY_SUN_DIR..off::SKY_SUN_DIR + 3]);
    p.anim_do(&s, DO_STOP, 0, 0.0);
    p.flush(&mut s, now + 2.0);
    assert_eq!(p.scene(&s, SCENE_HOUR), 23.0);
    assert!(!s.engine().direct_on());
    let back = packed(&s, 0.0);
    for f in FIELDS.iter().filter(|f| !super::tests::CARRIED.contains(&f.name)) {
        assert_eq!(back[f.offset..f.offset + f.width], was[f.offset..f.offset + f.width], "{}", f.name);
    }
    // placed by hand there is nothing for the hour to move
    p.set_place(true);
    assert_eq!((p.anim_do(&s, DO_PLAY, 0, 0.0), p.anim_view().state), (PLACED, STOPPED));
}

#[test]
fn an_edit_goes_to_the_selected_key_and_between_keys_makes_one() {
    let (mut s, mut p) = up();
    p.set_scene(&s, SCENE_COVER, 0.2);
    p.flush(&mut s, 0.0);
    p.anim_do(&s, DO_SET_KEY, 0, 0.0);
    p.anim_do(&s, DO_SCRUB, 0, 10.0);
    p.flush(&mut s, 0.1);
    assert_eq!(p.anim_view().sel, -1);
    p.edit(&s, |p, s| p.set_scene(s, SCENE_COVER, 0.8));
    let v = p.anim_view();
    assert_eq!((v.keys, v.sel, v.sel_time), (2, 1, 10.0), "a new key where the player was looking");
    // dragging on edits the same key, and the first is as it was
    p.flush(&mut s, 0.2);
    p.edit(&s, |p, s| p.set_scene(s, SCENE_COVER, 0.9));
    p.flush(&mut s, 0.3);
    assert_eq!(p.anim_view().keys, 2);
    assert_eq!((p.anim_key_state(0).unwrap().cover, p.anim_key_state(1).unwrap().cover), (0.2, 0.9));
    // what plays shows on the controls
    p.anim_do(&s, DO_MODE, MODE_ONCE as i32, 0.0);
    p.anim_do(&s, DO_SCRUB, 0, 5.0);
    p.flush(&mut s, 0.4);
    assert!((p.scene(&s, SCENE_COVER) - 0.55).abs() < 1e-3, "{}", p.scene(&s, SCENE_COVER));
    assert_eq!(packed(&s, 0.4)[off::SKY_COVER], p.scene(&s, SCENE_COVER));
    // a control that changes nothing makes no key; a refused look neither
    p.edit(&s, |p, s| p.set(s, off::SKY_TIME, 99, 1.0));
    assert!(!p.edit_base(&s, "no-such-look"));
    assert_eq!(p.anim_view().keys, 2);
    // near a key the playhead stands on it; its look is changed whole, its own changes kept
    p.anim_do(&s, DO_SCRUB, 200, 9.9);
    p.flush(&mut s, 0.5);
    assert_eq!((p.anim_view().sel, p.anim_view().head), (1, 10.0));
    p.edit(&s, |p, s| p.set(s, idx("CLOUD_WIND_KMS"), 0, 0.03));
    p.flush(&mut s, 0.6);
    assert!(p.edit_base(&s, "avernus"));
    let k = p.anim_key_state(1).unwrap();
    assert_eq!(k.base.as_deref(), Some("avernus"));
    assert_eq!(k.vals[off::CLOUD_WIND_KMS], 0.03);
    assert_eq!(k.vals[off::MOTES], s.engine().looks().get("avernus").unwrap()[off::MOTES]);
    // the last key gone, the tab is as the player had it before the first
    for _ in 0..2 {
        p.anim_do(&s, DO_SELECT, 0, 0.0);
        assert_eq!(p.anim_do(&s, DO_DELETE, 0, 0.0), DONE);
    }
    p.flush(&mut s, 0.7);
    assert_eq!((p.base(), p.touched_count(), p.scene(&s, SCENE_COVER)), (None, 0, 0.2));
    assert!(!s.engine().direct_on());
}

#[test]
fn between_two_looks_picking_a_third_takes_it_whole() {
    let (mut s, mut p) = up();
    let i = s.engine().looks().looks().iter().position(|l| l.id == "avernus").unwrap();
    assert_eq!(p.anim_do(&s, DO_LOOK, i as i32, 0.0), DONE);
    p.anim_do(&s, DO_SCRUB, 0, 6.0);
    p.flush(&mut s, 0.1);
    assert!(p.touched_count() > 10, "a blend is off either look");
    assert!(p.edit_base(&s, "astral"));
    let k = p.anim_key_state(1).unwrap();
    assert_eq!(&k.vals[7 * 4 + 1..200 * 4], &s.engine().looks().get("astral").unwrap()[7 * 4 + 1..200 * 4]);
}

#[test]
fn the_transport_loops_turns_back_or_ends() {
    for (mode, after, state) in [(MODE_LOOP, 1.0, PLAYING), (MODE_BACK, 3.0, PLAYING), (MODE_ONCE, 4.0, STOPPED)] {
        let (mut s, mut p) = up();
        p.anim_do(&s, DO_SET_KEY, 0, 0.0);
        p.anim_do(&s, DO_LENGTH, 0, 4.0);
        p.anim_do(&s, DO_MODE, mode as i32, 0.0);
        p.anim_do(&s, DO_SPEED, 0, 2.0);
        p.anim_do(&s, DO_PLAY, 0, 0.0);
        let now = play(&mut s, &mut p, 0.0, 2.5);
        let v = p.anim_view();
        assert!((v.head - after).abs() < 1e-6 && v.state == state, "{mode}: {v:?}");
        if mode == MODE_BACK {
            play(&mut s, &mut p, now, 2.0);
            assert!((p.anim_view().head - 1.0).abs() < 1e-6, "down to the start and up again: {:?}", p.anim_view());
        }
        if mode == MODE_ONCE {
            p.anim_do(&s, DO_PLAY, 0, 0.0);
            assert_eq!(p.anim_view().head, 0.0, "played out, it starts over");
        }
    }
    // a stall does not leap, and a timeline is never cut shorter than its keys
    let (mut s, mut p) = up();
    p.anim_do(&s, DO_SCRUB, 0, 30.0);
    p.anim_do(&s, DO_SET_KEY, 0, 0.0);
    p.anim_do(&s, DO_LENGTH, 0, 5.0);
    assert_eq!(p.anim_view().length, 30.0);
    p.anim_do(&s, DO_STOP, 0, 0.0);
    p.anim_do(&s, DO_PLAY, 0, 0.0);
    p.flush(&mut s, 0.1);
    p.flush(&mut s, 60.0);
    assert!(p.anim_view().head < 0.4);
}

#[test]
fn a_key_is_duplicated_eased_moved_and_given_days() {
    let (s, mut p) = up();
    assert_eq!(p.anim_do(&s, DO_DUPLICATE, 0, 0.0), REFUSED, "no key selected");
    p.anim_do(&s, DO_SET_KEY, 0, 0.0);
    assert_eq!(p.anim_do(&s, DO_DUPLICATE, 0, 0.0), DONE);
    assert_eq!((p.anim_view().keys, p.anim_view().sel_time), (2, 3.0));
    p.anim_do(&s, DO_EASE, Ease::Hold as i32, 0.0);
    p.anim_do(&s, DO_DAYS, 3, 0.0);
    p.anim_do(&s, DO_MOVE, 0, 500.0);
    let v = p.anim_view();
    assert_eq!((v.sel, v.sel_time, v.head, v.sel_ease, v.sel_days), (1, 60.0, 60.0, 2, 3));
    // the days stay with the key when its sky is set again
    p.anim_do(&s, DO_SET_KEY, 0, 0.0);
    assert_eq!((p.anim_view().keys, p.anim_view().sel_days), (2, 3));
    assert_eq!(p.anim_do(&s, DO_SELECT, 9, 0.0), REFUSED);
    assert_eq!(p.anim_do(&s, DO_SPEED, 0, f64::NAN), REFUSED);
}

#[test]
fn the_starting_points_are_ordinary_keys_that_play() {
    let (mut s, mut p) = up();
    p.edit_base(&s, "avernus");
    p.flush(&mut s, 0.0);
    assert_eq!(p.anim_do(&s, DO_DAY_PASSES, 0, 0.0), DONE);
    let v = p.anim_view();
    assert_eq!((v.keys, v.state, v.mode, v.length), (4, PLAYING, MODE_LOOP, 60.0));
    let night = p.anim_key_state(2).unwrap();
    assert!(night.moon_on && night.vals[off::TEARS] > 0.0, "avernus has no Tears of its own; this night has");
    // a whole day goes by, steadily, and it ends where it began
    let start = p.anim_key_state(0).unwrap().hour;
    let mut now = 0.0;
    for q in 1..=4 {
        now = play(&mut s, &mut p, now, 15.0);
        let want = (start as f64 + 6.0 * q as f64) % 24.0;
        let d = (p.scene(&s, SCENE_HOUR) as f64 - want).rem_euclid(24.0);
        assert!(d < 0.01 || d > 23.99, "quarter {q}: {} for {want}", p.scene(&s, SCENE_HOUR));
    }
    assert_eq!(p.anim_do(&s, DO_STORM, 0, 0.0), DONE);
    let (clear, full) = (p.anim_key_state(0).unwrap(), p.anim_key_state(2).unwrap());
    assert!(clear.storm == 0.0 && full.storm == 1.0 && full.cover == 1.0);
    p.anim_do(&s, DO_CLEAR, 0, 0.0);
    p.flush(&mut s, now + 0.1);
    assert_eq!(p.base(), Some("avernus"), "cleared, the tab is as before the first of them");
}

#[test]
fn the_skys_own_motion_changes_speed_without_a_jump_and_stands_when_paused() {
    let (mut s, mut p) = up();
    let time = |s: &SkySession, now: f64| packed(s, now)[off::SKY_TIME] as f64;
    let lapse = |s: &SkySession| (packed(s, 0.0)[off::SKY_LAPSE], packed(s, 0.0)[off::SKY_LAPSE + 1]);
    let now = play(&mut s, &mut p, 100.0, 1.0);
    assert!((time(&s, now) - now).abs() < 1e-3, "at its own speed the clock is the engine's");
    assert_eq!(lapse(&s), (0.0, 0.0));
    p.anim_do(&s, DO_MOTION, 0, 60.0);
    p.flush(&mut s, now + 1.0 / 60.0);
    assert!((time(&s, now) - now - 1.0).abs() < 0.02, "a frame on, a second of sky: {}", time(&s, now));
    let (x, y) = lapse(&s);
    assert!((x - 1.0).abs() < 1e-3 && y > 0.6 && y < 0.7, "the clouds are told: {x} {y}");
    let now = play(&mut s, &mut p, now + 1.0 / 60.0, 1.0);
    let at = time(&s, now);
    p.anim_do(&s, DO_MOTION, 0, 0.0);
    let now = play(&mut s, &mut p, now, 5.0);
    assert_eq!((time(&s, now), lapse(&s)), (at, (0.0, 0.0)), "stopped it stands");
    p.anim_do(&s, DO_MOTION, 0, 1.0);
    let now = play(&mut s, &mut p, now, 1.0);
    assert!((time(&s, now) - at - 1.0).abs() < 0.02, "and goes on from there");
    p.leave(&mut s, now);
    assert!((time(&s, now) - now).abs() < 1e-3, "photo mode gone, the engine's own clock");
}

/// The shaders place what drifts at speed times SKY_TIME. An hour in, a key with another wind, other motes and another
/// twinkle must not sweep them past: each frame a pattern goes on by that frame's speed and no more.
#[test]
fn a_changing_wind_blows_the_clouds_and_does_not_sweep_them() {
    let (mut s, mut p) = up();
    p.flush(&mut s, 3600.0);
    let mut now = play(&mut s, &mut p, 3600.0, 0.1);
    let to = [("CLOUD_WIND_DIR", 0, 0.6f32), ("CLOUD_WIND_DIR", 1, 0.8), ("CLOUD_WIND_KMS", 0, 0.03), ("CLOUD_BOIL_KMS", 0, 0.01),
              ("MOTES_DRIFT", 2, -4.0), ("STAR_TWINKLE_RATES", 1, 9.0)];
    p.anim_do(&s, DO_SET_KEY, 0, 0.0);
    p.anim_do(&s, DO_SCRUB, 0, 10.0);
    now = play(&mut s, &mut p, now, 0.1);
    for (name, c, v) in to {
        p.edit(&s, |p, s| p.set(s, idx(name), c, v));
        now = play(&mut s, &mut p, now, 0.05);
    }
    p.anim_do(&s, DO_MODE, MODE_ONCE as i32, 0.0);
    p.anim_do(&s, DO_STOP, 0, 0.0);
    now = play(&mut s, &mut p, now, 0.05);
    let way = |s: &SkySession| {
        let b = packed(s, 0.0);
        let t = b[off::SKY_TIME] as f64;
        let w = b[off::CLOUD_WIND_KMS] as f64 * t;
        (t, [b[off::CLOUD_WIND_DIR] as f64 * w, b[off::CLOUD_WIND_DIR + 1] as f64 * w, b[off::CLOUD_BOIL_KMS] as f64 * t,
             b[off::MOTES_DRIFT + 2] as f64 * t, b[off::STAR_TWINKLE_RATES + 1] as f64 * t])
    };
    p.anim_do(&s, DO_PLAY, 0, 0.0);
    // the fastest each may go, a second
    let most = [0.03, 0.03, 0.01, 4.0, 9.0];
    let (mut t0, mut w0) = way(&s);
    let first = w0;
    for _ in 0..70 {
        now = play(&mut s, &mut p, now, 0.2);
        let (t1, w1) = way(&s);
        for i in 0..5 {
            // the block's floats round the way to about a part in ten million of an hour's
            let slack = 3e-7 * 3600.0 * most[i];
            assert!((w1[i] - w0[i]).abs() <= most[i] * (t1 - t0) + slack, "{i} at {t1}: {} in {}", w1[i] - w0[i], t1 - t0);
        }
        (t0, w0) = (t1, w1);
    }
    assert!((first[0] - w0[0]).abs() > 0.05, "and it does blow: {}", first[0] - w0[0]);
    // at the last key it blows on as that key says, on a frame that sends no new sky too
    let (ta, a) = way(&s);
    play(&mut s, &mut p, now, 5.0);
    let (tb, b) = way(&s);
    assert!((b[0] - a[0] - 0.6 * 0.03 * (tb - ta)).abs() < 1e-3 && (b[3] - a[3] + 4.0 * (tb - ta)).abs() < 0.02);
}

#[test]
fn a_wind_no_key_changes_is_packed_to_the_bit() {
    let (mut s, mut p) = up();
    let was = packed(&s, 0.0);
    p.anim_do(&s, DO_DAY_PASSES, 0, 0.0);
    p.flush(&mut s, 7000.0);
    for i in 0..600 {
        p.flush(&mut s, 7000.0 + i as f64 / 37.0);
        let b = packed(&s, 0.0);
        for name in ["CLOUD_WIND_DIR", "CLOUD_WIND_KMS", "CLOUD_BOIL_KMS", "MOTES_DRIFT", "VEINS_CREEP", "STAR_TWINKLE_RATES"] {
            let f = FIELDS.iter().find(|f| f.name == name).unwrap();
            assert_eq!(b[f.offset..f.offset + f.width], was[f.offset..f.offset + f.width], "{name}");
        }
    }
}

#[test]
fn a_storm_the_animation_brings_strikes_and_a_calm_key_does_not() {
    let (mut s, mut p) = up();
    let chance = |s: &mut SkySession| {
        let mut out = lightning::StormOut::default();
        lightning::storm_tick(s, &lightning::StormIn { now: 1.0, ..Default::default() }, &mut out);
        out.chance
    };
    assert_eq!(p.anim_do(&s, DO_SET_KEY, 0, 0.0), DONE);
    p.edit(&s, |p, s| p.set_scene(s, SCENE_COVER, 0.2));
    p.flush(&mut s, 1.0);
    assert_eq!(chance(&mut s), 0, "no storm, no lightning");
    p.edit(&s, |p, s| p.set_scene(s, SCENE_COVER, 1.0));
    p.edit(&s, |p, s| p.set_scene(s, SCENE_STORM, 1.0));
    p.flush(&mut s, 1.0);
    assert!(s.engine().direct_on(), "the animation draws");
    assert_eq!(chance(&mut s), 100, "its full storm strikes like any storm that was set");
}
