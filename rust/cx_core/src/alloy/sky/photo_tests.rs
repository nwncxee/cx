//! Photo mode's Sky tab over a session: an edit, a reset, a new look under the edits, leaving and coming back, the
//! clamp, the copied 2DA row, and the generated table of rows.

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use super::photo::*;
use super::*;

fn idx(name: &str) -> usize {
    FIELDS.iter().position(|f| f.name == name).unwrap_or_else(|| panic!("no field {name}"))
}

fn packed(s: &SkySession) -> Vec<f32> {
    let mut out = vec![f32::NAN; SKY_FLOATS];
    assert!(s.engine().pack(0.0, &mut out));
    out
}

#[test]
fn photo_mode_draws_finer_clouds_and_gives_the_players_choice_back() {
    let mut s = SkySession::new();
    let mut p = Photo::new();
    let quality = |s: &SkySession| value(&packed(s), "SKY_CLOUD_QUALITY")[0];
    assert_eq!(quality(&s), 1.0, "normal until the player says");
    s.set_clouds(0);
    assert_eq!(quality(&s), 0.0);
    p.enter();
    p.set_sky(true);
    p.flush(&mut s, 1.0);
    assert_eq!(quality(&s), 2.0, "photo mode never draws them low");
    s.set_clouds(3);
    assert_eq!(quality(&s), 3.0, "nor below what the player chose");
    s.set_clouds(0);
    p.leave(&mut s, 2.0);
    assert_eq!(quality(&s), 0.0, "the game is as it was");
    s.set_clouds(9);
    assert_eq!(quality(&s), 3.0, "no level past the last");
}

fn value(block: &[f32], name: &str) -> Vec<f32> {
    let f = &FIELDS[idx(name)];
    block[f.offset..f.offset + f.width].to_vec()
}

fn keys(s: &SkySession) -> Vec<String> {
    let mut k: Vec<String> = s.local_keys().map(String::from).collect();
    k.sort();
    k
}

fn look(s: &SkySession, id: &str, name: &str) -> Vec<f32> {
    let f = &FIELDS[idx(name)];
    s.engine().looks().get(id).unwrap_or_else(|| panic!("no look {id}"))[f.offset..f.offset + f.width].to_vec()
}

/// A session with photo mode up and the switch on.
fn up() -> (SkySession, Photo) {
    let s = SkySession::new();
    let mut p = Photo::new();
    p.enter();
    p.set_sky(true);
    (s, p)
}

#[test]
fn a_moved_field_draws_and_reads_back_as_changed() {
    let (mut s, mut p) = up();
    assert!(p.set_base(&s, "astral"));
    assert!(p.flush(&mut s, 1.0));
    assert_eq!(keys(&s), ["sky.driver", "sky.look"], "a look with nothing moved is a plain sky.look");
    assert!(s.engine_on(), "the switch makes the engine draw in auto");
    let i = idx("STAR_GAIN");
    let was = p.get(&s, i, 0);
    assert_eq!(&[was][..], &look(&s, "astral", "STAR_GAIN")[..], "an untouched field shows the look's value");
    assert!(p.set(&s, i, 0, was * 0.5));
    assert!(p.touched(i));
    assert!(p.flush(&mut s, 2.0));
    assert_eq!(keys(&s), ["sky.blend", "sky.driver", "sky.profile.photomode"]);
    let block = packed(&s);
    assert_eq!(value(&block, "STAR_GAIN"), [was * 0.5]);
    // every other field still draws the look
    assert_eq!(value(&block, "MOON_TINT"), look(&s, "astral", "MOON_TINT"));
    assert!(p.error().is_empty(), "{}", p.error());
    assert!(!p.flush(&mut s, 3.0), "nothing changed, nothing is applied again");
}

#[test]
fn a_reset_field_follows_the_look_again_and_reset_all_returns_to_the_look() {
    let (mut s, mut p) = up();
    p.set_base(&s, "ashfall");
    let (a, b) = (idx("STAR_GAIN"), idx("MOON_TINT"));
    p.set(&s, a, 0, 0.0);
    p.set(&s, b, 1, 0.0);
    p.flush(&mut s, 1.0);
    p.reset(a);
    assert!(!p.touched(a) && p.touched(b));
    p.flush(&mut s, 2.0);
    let block = packed(&s);
    assert_eq!(value(&block, "STAR_GAIN"), look(&s, "ashfall", "STAR_GAIN"));
    assert_eq!(value(&block, "MOON_TINT")[1], 0.0);
    p.reset_all();
    assert_eq!(p.touched_count(), 0);
    p.flush(&mut s, 3.0);
    assert_eq!(keys(&s), ["sky.driver", "sky.look"]);
    let mut block = packed(&s);
    block[FIELDS[idx("SKY_CLOUD_QUALITY")].offset] = 1.0; // photo mode's finer clouds are not the look's
    assert_eq!(block, {
        let mut e = SkyEngine::new();
        e.apply("sky.look", "ashfall", 0.0).unwrap();
        let mut out = vec![0.0; SKY_FLOATS];
        e.pack(0.0, &mut out);
        out
    });
}

#[test]
fn another_look_keeps_the_moved_fields() {
    let (mut s, mut p) = up();
    p.set_base(&s, "astral");
    let i = idx("SUN_TINT");
    p.set(&s, i, 0, 0.25);
    p.set_base(&s, "icewind");
    p.flush(&mut s, 1.0);
    let block = packed(&s);
    assert_eq!(value(&block, "SUN_TINT")[0], 0.25, "the moved component");
    assert_eq!(value(&block, "SUN_TINT")[1..], look(&s, "astral", "SUN_TINT")[1..], "its other components as they showed");
    assert_eq!(value(&block, "STAR_GAIN"), look(&s, "icewind", "STAR_GAIN"), "an untouched field follows the new look");
    assert!(!p.set_base(&s, "no_such_look"));
    assert_eq!(p.base(), Some("icewind"));
}

#[test]
fn leaving_releases_every_line_and_entering_puts_them_back() {
    let (mut s, mut p) = up();
    s.server_apply("sky.look", "feywild", 0.0).unwrap();
    p.set_base(&s, "astral");
    p.set(&s, idx("STAR_GAIN"), 0, 3.0);
    p.set_scene(&s, SCENE_HOUR, 22.0);
    p.set_scene(&s, SCENE_COVER, 0.5);
    p.event(EVENT_FLASH);
    p.flush(&mut s, 1.0);
    let drawn = packed(&s);
    assert_eq!(keys(&s), ["sky.blend", "sky.clock", "sky.driver", "sky.flash", "sky.profile.photomode", "sky.scene"]);
    p.leave(&mut s, 2.0);
    assert!(keys(&s).is_empty() && !p.holds());
    assert!(!s.engine_on(), "the server never switched the engine on");
    let server_only = {
        let mut e = SkyEngine::new();
        e.apply("sky.look", "feywild", 0.0).unwrap();
        let mut out = vec![0.0; SKY_FLOATS];
        e.pack(0.0, &mut out);
        out
    };
    assert_eq!(value(&packed(&s), "STAR_GAIN"), value(&server_only, "STAR_GAIN"), "the server's look draws again");
    assert!(!p.flush(&mut s, 3.0), "nothing runs while photo mode is off");
    p.enter();
    p.flush(&mut s, 4.0);
    assert_eq!(keys(&s), ["sky.blend", "sky.clock", "sky.driver", "sky.profile.photomode", "sky.scene"], "the flash does not come back");
    assert_eq!(value(&packed(&s), "STAR_GAIN"), value(&drawn, "STAR_GAIN"));
    assert_eq!(p.scene(&s, SCENE_HOUR), 22.0);
    p.set_sky(false);
    p.flush(&mut s, 5.0);
    assert!(keys(&s).is_empty(), "the switch off releases everything");
    assert_eq!(p.touched_count(), 1, "and forgets nothing");
}

#[test]
fn values_are_clamped_to_the_schema_range() {
    let (mut s, mut p) = up();
    let i = idx("MOON_HALO_G");
    let (lo, hi) = FIELDS[i].range.expect("every field the panel shows has a range");
    p.set(&s, i, 0, hi + 100.0);
    assert_eq!(p.get(&s, i, 0), hi);
    p.set(&s, i, 0, lo - 100.0);
    assert_eq!(p.get(&s, i, 0), lo);
    assert!(!p.set(&s, i, 0, f32::NAN));
    assert!(!p.set(&s, idx("SKY_SUN_DIR"), 0, 0.5), "the engine's own state is not the panel's");
    assert!(!p.set(&s, i, 1, 0.5), "past the width");
    p.set_scene(&s, SCENE_HOUR, 30.0);
    assert_eq!(p.scene(&s, SCENE_HOUR), 24.0);
    p.flush(&mut s, 1.0);
    assert!(p.error().is_empty(), "every clamped value is one the wire takes: {}", p.error());
}

#[test]
fn over_the_servers_sky_the_untouched_fields_are_the_servers() {
    let (mut s, mut p) = up();
    s.server_apply("sky.look", "stormplane", 0.0).unwrap();
    p.flush(&mut s, 1.0);
    assert_eq!(keys(&s), ["sky.driver"], "the server's look draws as it is");
    let i = idx("STAR_GAIN");
    assert_eq!(&[p.get(&s, i, 0)][..], &look(&s, "stormplane", "STAR_GAIN")[..]);
    p.set(&s, idx("MOON_GAIN"), 0, 0.5);
    p.flush(&mut s, 2.0);
    assert_eq!(value(&packed(&s), "STAR_GAIN"), look(&s, "stormplane", "STAR_GAIN"));
    // the server changes its look: the untouched fields follow it
    s.server_apply("sky.look", "icewind", 3.0).unwrap();
    assert!(p.flush(&mut s, 3.0));
    assert_eq!(value(&packed(&s), "STAR_GAIN"), look(&s, "icewind", "STAR_GAIN"));
    assert_eq!(value(&packed(&s), "MOON_GAIN"), [0.5]);
}

#[test]
fn the_scene_places_by_hand_or_by_the_hour() {
    let (mut s, mut p) = up();
    p.set_scene(&s, SCENE_HOUR, 6.0);
    p.set_scene(&s, SCENE_SUN_EL, 10.0);
    p.flush(&mut s, 1.0);
    assert_eq!(keys(&s), ["sky.clock", "sky.driver"], "by the hour, a placed sun waits");
    p.set_place(true);
    p.flush(&mut s, 2.0);
    assert_eq!(keys(&s), ["sky.driver", "sky.scene"]);
    let sun = value(&packed(&s), "SKY_SUN_DIR");
    assert!((sun[2] - 10f32.to_radians().sin()).abs() < 1e-4, "the sun 10 degrees up: {sun:?}");
    // the sun's other half went with it, at what it showed (the built-in sun's azimuth at 6:00)
    let scene = s.engine().scene_now(2.0);
    assert!((scene.sun[1] - 10.0).abs() < 1e-3 && p.scene_touched(SCENE_SUN_AZ), "{scene:?}");
}

/// An hour of 0 held, the bodies by the hour.
fn midnight() -> (SkySession, Photo) {
    let (mut s, mut p) = up();
    p.set_scene(&s, SCENE_HOUR, 0.0);
    p.flush(&mut s, 1.0);
    (s, p)
}

fn scene_line(s: &SkySession) -> String {
    let mut out = String::new();
    for k in ["sky.scene", "sky.tears"] {
        if keys(s).iter().any(|h| h == k) {
            out.push_str(k);
            out.push(' ');
        }
    }
    out
}

#[test]
fn an_untouched_scene_slot_shows_the_value_in_force() {
    let (mut s, mut p) = up();
    // nothing sent: the built-in sky at the clock's hour, a clear sky, a full moon
    s.server_apply("sky.clock", r#"{"hour":21,"rate":0}"#, 0.0).unwrap();
    s.server_apply("sky.weather", r#"{"cover":0.6}"#, 0.0).unwrap();
    p.flush(&mut s, 0.0);
    assert!((p.scene(&s, SCENE_HOUR) - 21.0).abs() < 1e-3, "the server's hour, not noon");
    assert!((p.scene(&s, SCENE_COVER) - 0.6).abs() < 1e-3, "the server's cover, not a clear sky");
    assert_eq!(p.scene(&s, SCENE_PHASE), 0.5, "a full moon by default");
    let now = s.engine().scene_now(0.0);
    assert_eq!([p.scene(&s, SCENE_SUN_AZ), p.scene(&s, SCENE_SUN_EL)], now.sun, "the sun where the hour puts it");
    assert_eq!([p.scene(&s, SCENE_MOON_AZ), p.scene(&s, SCENE_MOON_EL)], now.moon);
    assert!(!p.scene_touched(SCENE_COVER));
    // a server's scene line is what is in force too
    s.server_apply("sky.scene", r#"{"phase":0.25,"storm":0.4,"tint":[1,0.5,0.25]}"#, 0.0).unwrap();
    p.flush(&mut s, 0.0);
    assert_eq!(p.scene(&s, SCENE_PHASE), 0.25);
    assert!((p.scene(&s, SCENE_STORM) - 0.4).abs() < 1e-3);
    assert_eq!(p.scene(&s, SCENE_TINT_G), 0.5);
    // moving one channel of the tint holds the other two at what they showed
    p.set_scene(&s, SCENE_TINT_R, 2.0);
    p.flush(&mut s, 0.0);
    assert_eq!(s.engine().scene_now(0.0).tint, [2.0, 0.5, 0.25]);
}

#[test]
fn the_moon_switch_works_by_the_hour_and_by_hand() {
    let (mut s, mut p) = midnight();
    assert!(p.moon_on(&s) && p.tears_on(&s), "Selune and her Tears by default");
    p.set_moon(&s, false);
    p.flush(&mut s, 2.0);
    assert_eq!(value(&packed(&s), "SKY_MOON_PHASE"), [-1.0], "off: no moon, by the hour too");
    assert!(!p.moon_on(&s));
    assert_eq!(p.moon_hint(&s), HINT_NONE, "no hint for a moon switched off");
    // the phase slider shows her again, at that phase
    p.set_scene(&s, SCENE_PHASE, 0.25);
    p.flush(&mut s, 3.0);
    assert!(p.moon_on(&s));
    assert_eq!(value(&packed(&s), "SKY_MOON_PHASE"), [0.25]);
    // off again, then placing her by hand shows her where she is put, at the phase she showed
    p.set_moon(&s, false);
    p.set_place(true);
    // by hand the held hour no longer goes in, so the sun is put down too
    p.set_scene(&s, SCENE_SUN_EL, -30.0);
    p.set_scene(&s, SCENE_MOON_EL, 40.0);
    p.flush(&mut s, 4.0);
    let block = packed(&s);
    assert_eq!(value(&block, "SKY_MOON_PHASE"), [0.25]);
    assert!((value(&block, "SKY_MOON_DIR")[2] - 40f32.to_radians().sin()).abs() < 1e-4);
    assert_eq!(p.moon_hint(&s), HINT_NONE, "up, at night, under a clear sky");
    // resetting her phase lets what is in force take over: the default full moon
    p.reset_scene(SCENE_PHASE);
    p.flush(&mut s, 5.0);
    assert_eq!(value(&packed(&s), "SKY_MOON_PHASE"), [0.5]);
}

#[test]
fn the_switches_give_a_look_without_them_its_moon_and_its_tears() {
    let (mut s, mut p) = midnight();
    p.set_base(&s, "astral");
    p.flush(&mut s, 2.0);
    assert!(!p.moon_on(&s) && !p.tears_on(&s), "the Astral look draws neither");
    p.set_moon(&s, true);
    p.set_tears(&s, true);
    p.flush(&mut s, 3.0);
    let block = packed(&s);
    assert!(p.moon_on(&s) && p.tears_on(&s));
    assert_eq!((value(&block, "MOONDISC"), value(&block, "TEARS")), (vec![1.0], vec![1.0]));
    assert_eq!(value(&block, "SKY_TEARS"), [1.0, 0.0]);
    // off keeps the scatter; Shuffle turns them on with another
    p.set_tears(&s, false);
    p.flush(&mut s, 4.0);
    assert_eq!(value(&packed(&s), "SKY_TEARS"), [0.0, 0.0]);
    assert!(!p.tears_on(&s));
    p.shuffle_tears(&s);
    p.flush(&mut s, 5.0);
    let tears = value(&packed(&s), "SKY_TEARS");
    assert!(tears[0] == 1.0 && tears[1] != 0.0, "{tears:?}");
    assert!(p.event(EVENT_COMET) && !p.event(9), "an unknown kind is no event");
    assert_eq!(scene_line(&s), "sky.scene sky.tears ");
    p.reset_all();
    p.flush(&mut s, 6.0);
    assert_eq!(scene_line(&s), "", "reset, both follow what is in force");
}

#[test]
fn the_hint_says_why_a_moon_switched_on_does_not_show() {
    let (mut s, mut p) = midnight();
    assert_eq!(p.moon_hint(&s), HINT_NONE, "the built-in moon is high at midnight");
    p.set_scene(&s, SCENE_COVER, 1.0);
    p.flush(&mut s, 2.0);
    assert_eq!(p.moon_hint(&s), HINT_CLOUD);
    p.reset_scene(SCENE_COVER);
    p.set_scene(&s, SCENE_PHASE, 0.01);
    p.flush(&mut s, 3.0);
    assert_eq!(p.moon_hint(&s), HINT_NEW);
    p.set_scene(&s, SCENE_PHASE, 0.5);
    p.set_scene(&s, SCENE_HOUR, 12.0);
    p.flush(&mut s, 4.0);
    assert_eq!(p.moon_hint(&s), HINT_BELOW, "at noon the built-in moon is under the world");
    p.set_place(true);
    p.set_scene(&s, SCENE_MOON_EL, 30.0);
    p.flush(&mut s, 5.0);
    assert_eq!(p.moon_hint(&s), HINT_DAY);
    for code in [HINT_NO_DISC, HINT_BELOW, HINT_DAY, HINT_CLOUD, HINT_NEW] {
        assert!(moon_hint_text(code).starts_with("Selune is on, but"));
        // The panel gives the hint one line about 56 characters wide at UI scale 1; a longer one is cut off.
        assert!(moon_hint_text(code).len() <= 52, "{:?} is too long for the panel's line", moon_hint_text(code));
    }
    assert!(moon_hint_text(HINT_NONE).is_empty());
}

#[test]
fn the_copied_row_loads_as_the_same_values() {
    let (s, mut p) = up();
    p.set_base(&s, "anauroch");
    p.set(&s, idx("STAR_GAIN"), 0, 0.123_456_7);
    p.set(&s, idx("AURORA_COL"), 2, 0.3);
    p.set(&s, idx("CLOUD_COVER_KNOTS"), 4, 0.77);
    let row = p.export(&s);
    let lines: Vec<&str> = row.lines().collect();
    assert_eq!(lines.len(), 2, "{row}");
    assert!(lines[0].starts_with("Label Description "));
    let text = alloc::format!("2DA V2.0\n\n{row}");
    let set = LookSet::parse(text.as_bytes(), LooksFrom::Content);
    assert!(set.refusals().is_empty(), "{}", set.report());
    let got = set.get(EXPORT_ID).expect("the row loads");
    let want = p.effective(&s);
    for f in FIELDS.iter().filter(|f| f.group != Group::State) {
        let r = f.offset..f.offset + f.width;
        assert_eq!(&got[r.clone()], &want[r], "{}", f.name);
    }
    // only the columns that differ from the defaults
    let named = lines[0].split(' ').count() - 2;
    let differ = FIELDS.iter().filter(|f| f.group != Group::State).filter(|f| want[f.offset..f.offset + f.width] != *f.defaults).count();
    assert_eq!(named, differ);
}

#[test]
fn the_generated_rows_cover_every_field_a_look_sets_once() {
    let mut seen = vec![0u32; FIELDS.len()];
    for u in UI.iter() {
        let f = &FIELDS[u.field];
        assert_eq!(u.name, f.name);
        assert_eq!(u.group, f.group);
        assert!(f.range.is_some(), "{} has no range for its slider", f.name);
        match u.kind {
            UiKind::Amount | UiKind::Number => assert!(f.width == 1 && !f.array, "{}", f.name),
            UiKind::Colour => assert!(f.width == 3 && !f.array, "{}", f.name),
            UiKind::Vector => assert!(f.width > 1 && !f.array, "{}", f.name),
            UiKind::Array => assert!(f.array, "{}", f.name),
        }
        assert!(!u.desc.is_empty());
        seen[u.field] += 1;
    }
    for (f, n) in FIELDS.iter().zip(seen.iter()) {
        assert_eq!(*n, if f.group == Group::State { 0 } else { 1 }, "{}", f.name);
    }
    // a feature's amount leads its section, or in a section of several the rows it fades; the global group comes last
    for (k, u) in UI.iter().enumerate() {
        let f = &FIELDS[u.field];
        if let Some(i) = f.amount {
            assert_eq!(u.kind == UiKind::Amount, i == f.offset, "{}", u.name);
            let led = i == f.offset || FIELDS[UI[k - 1].field].amount == Some(i);
            assert!(led, "{} does not follow its feature's amount", u.name);
        } else if u.kind == UiKind::Amount {
            assert!(k == 0 || UI[k - 1].group != u.group, "{} is not its section's first row", u.name);
        }
    }
    let first_global = UI.iter().position(|u| u.group == Group::Global).unwrap();
    assert!(UI[first_global..].iter().all(|u| u.group == Group::Global));
}