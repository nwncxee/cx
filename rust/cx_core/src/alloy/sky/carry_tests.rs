//! What is laid over the drawn sky and what is carried through it: overlays, the blend's fade, the wind, the server's
//! clock, showers, the Tears' place and what falls. The way anything has come is held to a sum over small steps of the
//! speed the block says, not to the closed form that made it.

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use super::*;

fn ok(e: &mut SkyEngine, key: &str, value: &str, now: f64) {
    if let Err(r) = e.apply(key, value, now) {
        panic!("{key}={value} refused: {r}");
    }
}

fn refused(e: &mut SkyEngine, key: &str, value: &str) -> String {
    e.apply(key, value, 0.0).expect_err(value)
}

fn packed(e: &SkyEngine, now: f64) -> Vec<f32> {
    let mut out = vec![f32::NAN; SKY_FLOATS];
    assert!(e.pack(now, &mut out));
    out
}

fn get(e: &SkyEngine, now: f64, name: &str) -> Vec<f32> {
    let f = field(name).unwrap();
    packed(e, now)[f.offset..f.offset + f.width].to_vec()
}

fn near(a: &[f32], b: &[f32], eps: f32) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| (x - y).abs() <= eps)
}

/// Where the map's origin-to-ground transform puts ground point `p` (km).
fn on_map(e: &SkyEngine, now: f64, p: [f64; 2]) -> [f64; 2] {
    let f = get(e, now, "SKY_CLOUD_FIELD");
    let f: Vec<f64> = f.iter().map(|v| *v as f64).collect();
    [f[0] * p[0] - f[1] * p[1] + f[2], f[1] * p[0] + f[0] * p[1] + f[3]]
}

#[test]
fn an_overlay_lays_its_fields_alone_over_the_blend() {
    let mut e = SkyEngine::new();
    ok(&mut e, "sky.profile.a", r#"{"STAR_GAIN":2,"NEBULA_SCALE":3}"#, 0.0);
    ok(&mut e, "sky.blend", r#"{"a":"a"}"#, 0.0);
    ok(&mut e, "sky.over.x", r#"{"fields":{"STAR_GAIN":4},"weight":0.25}"#, 0.0);
    assert_eq!(get(&e, 1.0, "STAR_GAIN"), [2.5]);
    assert_eq!(get(&e, 1.0, "NEBULA_SCALE"), [3.0], "what it does not name stays the blend's");
    ok(&mut e, "sky.over.x", "", 2.0);
    assert_eq!(get(&e, 2.0, "STAR_GAIN"), [2.0], "released, it is gone at once");
}

#[test]
fn an_overlay_eases_from_what_it_shows_to_what_a_new_line_says() {
    let mut e = SkyEngine::new();
    ok(&mut e, "sky.over.x", r#"{"fields":{"STAR_GAIN":2}}"#, 0.0);
    ok(&mut e, "sky.over.x", r#"{"fields":{"STAR_GAIN":6},"fade":10,"ease":"linear"}"#, 10.0);
    assert_eq!(get(&e, 10.0, "STAR_GAIN"), [2.0]);
    assert!(near(&get(&e, 12.5, "STAR_GAIN"), &[3.0], 1e-5));
    // a new line half way starts from there, not from either end
    ok(&mut e, "sky.over.x", r#"{"fields":{"STAR_GAIN":0},"fade":10}"#, 15.0);
    assert!(near(&get(&e, 15.0, "STAR_GAIN"), &[4.0], 1e-5));
    assert!(near(&get(&e, 20.0, "STAR_GAIN"), &[2.0], 1e-5), "a smooth ease is half way at half time");
    assert_eq!(get(&e, 25.0, "STAR_GAIN"), [0.0]);
}

#[test]
fn a_field_a_new_line_drops_fades_out_where_it_stood_and_a_new_one_fades_in() {
    let mut e = SkyEngine::new();
    let gain = field("STAR_GAIN").unwrap().defaults[0];
    ok(&mut e, "sky.over.x", r#"{"fields":{"STAR_GAIN":3}}"#, 0.0);
    ok(&mut e, "sky.over.x", r#"{"fields":{"CLOUD_SHEAR":4.45},"fade":4,"ease":"linear"}"#, 0.0);
    assert!(near(&get(&e, 1.0, "STAR_GAIN"), &[gain + (3.0 - gain) * 0.75], 1e-5));
    assert!(near(&get(&e, 1.0, "CLOUD_SHEAR"), &[0.45 + 4.0 * 0.25], 1e-5));
    assert_eq!((get(&e, 4.0, "STAR_GAIN"), get(&e, 4.0, "CLOUD_SHEAR")), (vec![gain], vec![4.45]));
}

#[test]
fn a_body_only_the_overlay_has_comes_in_where_the_overlay_puts_it() {
    let mut e = SkyEngine::new();
    ok(&mut e, "sky.over.x", r#"{"fields":{"TORIL_PLACE":[90,10],"TORIL_SIZE":2,"TORIL":1},"fade":10,"ease":"linear"}"#, 0.0);
    assert!(near(&get(&e, 2.5, "TORIL"), &[0.25], 1e-6));
    assert_eq!((get(&e, 2.5, "TORIL_PLACE"), get(&e, 2.5, "TORIL_SIZE")), (vec![90.0, 10.0], vec![2.0]));
    // the same for a feature with one amount for its whole group
    ok(&mut e, "sky.over.y", r#"{"fields":{"FOGBANK":0.8,"FOGBANK_SEE":20},"weight":0.5}"#, 0.0);
    assert_eq!((get(&e, 0.0, "FOGBANK"), get(&e, 0.0, "FOGBANK_SEE")), (vec![0.4], vec![20.0]));
}

#[test]
fn a_bearing_goes_the_short_way_round_north() {
    let mut e = SkyEngine::new();
    ok(&mut e, "sky.over.x", r#"{"fields":{"TORIL":1,"TORIL_PLACE":[350,10],"GALLEON":1,"GALLEON_ROLL":170}}"#, 0.0);
    ok(&mut e, "sky.over.x", r#"{"fields":{"TORIL":1,"TORIL_PLACE":[20,30],"GALLEON":1,"GALLEON_ROLL":-170},"fade":3,"ease":"linear"}"#, 0.0);
    assert!(near(&get(&e, 1.0, "TORIL_PLACE"), &[0.0, 16.666_666], 1e-3) || near(&get(&e, 1.0, "TORIL_PLACE"), &[360.0, 16.666_666], 1e-3));
    assert!(near(&get(&e, 2.0, "TORIL_PLACE"), &[10.0, 23.333_334], 1e-3));
    let roll = get(&e, 1.5, "GALLEON_ROLL")[0];
    assert!((roll.abs() - 180.0).abs() < 1e-3, "through the far side, not back through upright: {roll}");
    // two profiles blend the same way
    ok(&mut e, "sky.over.x", "", 0.0);
    ok(&mut e, "sky.profile.a", r#"{"KARPRI":1,"KARPRI_PLACE":[340,0]}"#, 0.0);
    ok(&mut e, "sky.profile.b", r#"{"KARPRI":1,"KARPRI_PLACE":[10,0]}"#, 0.0);
    ok(&mut e, "sky.blend", r#"{"a":"a","b":"b","w":0.5}"#, 0.0);
    assert!(near(&get(&e, 0.0, "KARPRI_PLACE"), &[355.0, 0.0], 1e-3));
}

#[test]
fn overlays_lie_by_order_and_then_by_when_they_came() {
    let mut e = SkyEngine::new();
    ok(&mut e, "sky.over.top", r#"{"fields":{"STAR_GAIN":9},"order":5}"#, 0.0);
    ok(&mut e, "sky.over.a", r#"{"fields":{"STAR_GAIN":1,"NEBULA_SCALE":2}}"#, 0.0);
    ok(&mut e, "sky.over.b", r#"{"fields":{"STAR_GAIN":2,"NEBULA_SCALE":3}}"#, 0.0);
    assert_eq!((get(&e, 0.0, "STAR_GAIN"), get(&e, 0.0, "NEBULA_SCALE")), (vec![9.0], vec![3.0]));
    ok(&mut e, "sky.over.a", r#"{"fields":{"NEBULA_SCALE":4}}"#, 0.0);
    assert_eq!(get(&e, 0.0, "NEBULA_SCALE"), [3.0], "a line sent again keeps its place");
    ok(&mut e, "sky.over.a", r#"{"fields":{"NEBULA_SCALE":4},"order":1}"#, 0.0);
    assert_eq!(get(&e, 0.0, "NEBULA_SCALE"), [4.0]);
}

#[test]
fn a_bad_overlay_line_is_refused_and_changes_nothing() {
    let mut e = SkyEngine::new();
    ok(&mut e, "sky.over.x", r#"{"fields":{"STAR_GAIN":3}}"#, 0.0);
    for (line, why) in [
        (r#"{"fields":{"NOPE":1}}"#, "NOPE"),
        (r#"{"fields":{"SKY_COVER":1}}"#, "engine's to write"),
        (r#"{"fields":{"STAR_GAIN":99}}"#, "outside"),
        (r#"{"fields":{"STAR_GAIN":[1]}}"#, "takes a number"),
        (r#"{"fields":3}"#, "fields"),
        (r#"{"weight":2}"#, "weight"),
        (r#"{"fade":-1}"#, "fade"),
        (r#"{"ease":"wild"}"#, "ease"),
        (r#"{"STAR_GAIN":3}"#, "unknown field"),
        ("[1]", "object"),
    ] {
        assert!(refused(&mut e, "sky.over.x", line).contains(why), "{line}");
    }
    assert!(refused(&mut e, "sky.over.No", "{}").contains("overlay id"));
    assert_eq!(get(&e, 0.0, "STAR_GAIN"), [3.0]);
    for i in 1..MAX_OVERLAYS {
        ok(&mut e, &alloc::format!("sky.over.o{i}"), r#"{"fields":{}}"#, 0.0);
    }
    assert!(refused(&mut e, "sky.over.more", "{}").contains("held already"));
    ok(&mut e, "sky.over.x", "{}", 0.0);
    e.release("sky.over.");
    ok(&mut e, "sky.over.more", "{}", 0.0);
}

#[test]
fn a_blend_with_a_fade_goes_there_from_the_sky_that_was() {
    let mut e = SkyEngine::new();
    for (id, g) in [("a", 1.0), ("b", 3.0), ("c", 9.0)] {
        ok(&mut e, &alloc::format!("sky.profile.{id}"), &alloc::format!(r#"{{"STAR_GAIN":{g}}}"#), 0.0);
    }
    ok(&mut e, "sky.blend", r#"{"a":"a","b":"b","w":0.5}"#, 0.0);
    ok(&mut e, "sky.blend", r#"{"a":"c","fade":10}"#, 5.0);
    assert_eq!(get(&e, 5.0, "STAR_GAIN"), [2.0]);
    assert!(near(&get(&e, 10.0, "STAR_GAIN"), &[5.5], 1e-4));
    // changed again half way, it goes on from what shows
    ok(&mut e, "sky.blend", r#"{"a":"a","fade":10}"#, 10.0);
    assert!(near(&get(&e, 10.0, "STAR_GAIN"), &[5.5], 1e-4));
    assert_eq!(get(&e, 20.0, "STAR_GAIN"), [1.0]);
    ok(&mut e, "sky.blend", r#"{"a":"c"}"#, 21.0);
    assert_eq!(get(&e, 21.0, "STAR_GAIN"), [9.0], "with no fade it cuts");
}

#[test]
fn the_wind_carries_the_clouds_the_way_it_blows_whatever_it_did_before() {
    let mut e = SkyEngine::new();
    ok(&mut e, "sky.wind", r#"{"from":270,"speed":10,"way":12}"#, 0.0);
    let start = on_map(&e, 0.0, [0.0; 2]);
    ok(&mut e, "sky.wind", r#"{"from":180,"speed":20,"fade":100}"#, 50.0);
    // walk with the clouds overhead a second at a time by the speed and bearing asked for: they stay overhead
    let mut p = [0.0f64; 2];
    let step: f64 = 0.05;
    let mut t: f64 = 0.0;
    while t < 300.0 {
        let u: f64 = ((t + 0.5 * step - 50.0) / 100.0).clamp(0.0, 1.0);
        let s = u * u * (3.0 - 2.0 * u);
        let (toward, kms) = ((90.0f64 - 90.0 * s).to_radians(), (10.0 + 10.0 * s) / 1000.0);
        // the map turns about the ground's origin as the wind does, and carries the clouds round with it
        let turn = -(if u > 0.0 && u < 1.0 { 6.0 * u * (1.0 - u) / 100.0 } else { 0.0 }) * 90.0f64.to_radians();
        let v = [toward.sin() * kms + turn * p[1], toward.cos() * kms - turn * p[0]];
        p = [p[0] + v[0] * step, p[1] + v[1] * step];
        t += step;
    }
    let end = on_map(&e, 300.0, p);
    assert!((end[0] - start[0]).abs() < 2e-3 && (end[1] - start[1]).abs() < 2e-3, "{start:?} {end:?}");
    // and the pace says how fast: the field's own difference over a second
    let (a, b) = (get(&e, 100.0, "SKY_CLOUD_FIELD"), get(&e, 101.0, "SKY_CLOUD_FIELD"));
    let pace = get(&e, 100.5, "SKY_CLOUD_PACE");
    assert!(near(&pace[..2], &[b[2] - a[2], b[3] - a[3]], 2e-4), "{pace:?}");
    let turned = (a[0] * b[1] - a[1] * b[0]).asin();
    assert!((pace[3] - turned).abs() < 1e-5, "{} {turned}", pace[3]);
}

#[test]
fn a_player_who_joins_late_sees_the_same_clouds() {
    let (mut a, mut b) = (SkyEngine::new(), SkyEngine::new());
    ok(&mut a, "sky.wind", r#"{"from":200,"speed":6,"way":100}"#, 0.0);
    ok(&mut a, "sky.wind", r#"{"from":240,"speed":12,"fade":60}"#, 100.0);
    // by hand: 0.6 km at 6 m/s, then half of 60 s at each speed, then 40 s at the new one
    let way = 100.0 + 0.6 + 60.0 * 0.009 + 40.0 * 0.012;
    ok(&mut b, "sky.wind", &alloc::format!(r#"{{"from":240,"speed":12,"way":{way}}}"#), 7.0);
    let (x, y) = (get(&a, 200.0, "SKY_CLOUD_FIELD"), get(&b, 7.0, "SKY_CLOUD_FIELD"));
    assert!(near(&x, &y, 1e-3), "{x:?} {y:?}");
}

#[test]
fn the_servers_word_on_the_way_settles_in_when_near_and_cuts_when_far() {
    let mut e = SkyEngine::new();
    ok(&mut e, "sky.wind", r#"{"from":0,"speed":0,"way":10}"#, 0.0);
    let was = get(&e, 1.0, "SKY_CLOUD_FIELD");
    ok(&mut e, "sky.wind", r#"{"from":0,"speed":0,"way":11}"#, 1.0);
    assert!(near(&get(&e, 1.0, "SKY_CLOUD_FIELD"), &was, 1e-5), "no jump");
    let (then, there) = (get(&e, 100.0, "SKY_CLOUD_FIELD"), 11.0 / 13.0);
    assert!(near(&then[2..], &[-5.0 * there, -12.0 * there], 1e-4), "{then:?}");
    ok(&mut e, "sky.wind", r#"{"from":0,"speed":0,"way":60}"#, 100.0);
    assert!(near(&get(&e, 100.0, "SKY_CLOUD_FIELD")[2..], &[-300.0 / 13.0, -720.0 / 13.0], 1e-4));
}

#[test]
fn with_no_wind_line_the_looks_wind_slides_the_map_unturned() {
    let mut e = SkyEngine::new();
    ok(&mut e, "sky.profile.a", r#"{"CLOUD_WIND_DIR":[0.6,-0.8],"CLOUD_WIND_KMS":0.02,"CLOUD_BOIL_KMS":0.001}"#, 0.0);
    ok(&mut e, "sky.blend", r#"{"a":"a"}"#, 0.0);
    assert!(near(&get(&e, 500.0, "SKY_CLOUD_FIELD"), &[1.0, 0.0, 6.0, -8.0], 1e-4));
    assert!(near(&get(&e, 500.0, "SKY_CLOUD_LEAN"), &[0.6, -0.8, 0.5], 1e-5));
    assert!(near(&get(&e, 500.0, "SKY_CLOUD_PACE"), &[0.012, -0.016, 0.001, 0.0], 1e-6));
}

#[test]
fn a_blend_between_two_winds_never_sweeps_the_clouds_along() {
    let mut e = SkyEngine::new();
    ok(&mut e, "sky.profile.a", r#"{"CLOUD_WIND_KMS":0.005,"CLOUD_BOIL_KMS":0.001}"#, 0.0);
    ok(&mut e, "sky.profile.b", r#"{"CLOUD_WIND_KMS":0.05,"CLOUD_BOIL_KMS":0.004}"#, 0.0);
    ok(&mut e, "sky.blend", r#"{"a":"a","b":"b","w":0}"#, 0.0);
    let mut out = vec![0.0; SKY_FLOATS];
    let mut now = 40_000.0;
    let mut last: Option<[f32; 3]> = None;
    for i in 0..600 {
        ok(&mut e, "sky.blend", &alloc::format!(r#"{{"a":"a","b":"b","w":{}}}"#, i as f64 / 600.0), now);
        assert!(e.pack_frame(now, &mut out));
        let at = [out[off::SKY_CLOUD_FIELD + 2], out[off::SKY_CLOUD_FIELD + 3], out[off::SKY_CLOUD_LEAN + 2]];
        if let Some(l) = last {
            let moved = ((at[0] - l[0]).powi(2) + (at[1] - l[1]).powi(2)).sqrt();
            assert!(moved < 0.05 * 0.1 + 0.002 && (at[2] - l[2]).abs() < 0.001, "frame {i}: {moved} km in a tenth of a second");
        }
        last = Some(at);
        now += 0.1;
    }
}

#[test]
fn the_servers_clock_runs_the_sky_and_a_line_sent_again_does_not_nudge_it() {
    let mut e = SkyEngine::new();
    ok(&mut e, "sky.clock", r#"{"hour":3,"seconds":5000}"#, 100.0);
    assert_eq!(get(&e, 110.0, "SKY_TIME"), [5010.0]);
    ok(&mut e, "sky.clock", r#"{"hour":4,"seconds":5030}"#, 130.2);
    assert_eq!(get(&e, 140.0, "SKY_TIME"), [5040.0], "a fifth of a second on the wire is no other clock");
    ok(&mut e, "sky.clock", r#"{"hour":4}"#, 150.0);
    assert_eq!(get(&e, 150.0, "SKY_TIME"), [5050.0], "a line that says nothing of it leaves it");
    ok(&mut e, "sky.clock", r#"{"hour":4,"seconds":100}"#, 150.0);
    assert_eq!(get(&e, 151.0, "SKY_TIME"), [101.0]);
    ok(&mut e, "sky.clock", "", 160.0);
    assert_eq!(get(&e, 160.0, "SKY_TIME"), [160.0]);
}

#[test]
fn a_shower_counts_its_meteors_the_same_everywhere() {
    let mut e = SkyEngine::new();
    assert_eq!(get(&e, 5.0, "SKY_METEORS"), [0.0; 4]);
    ok(&mut e, "sky.clock", r#"{"hour":0,"seconds":600}"#, 0.0);
    ok(&mut e, "sky.meteors", r#"{"rate":30,"radiant":[0,3,4],"light":2,"seed":7}"#, 0.0);
    let m = get(&e, 10.0, "SKY_METEORS");
    assert!(near(&m, &[305.0 - 256.0, 0.5, 2.0, 7.0], 1e-3), "half a second a meteor since the clock's zero, in rounds of 256: {m:?}");
    assert!(near(&get(&e, 10.0, "SKY_RADIANT"), &[0.0, 0.6, 0.8, 1.0], 1e-6));
    // thinning out over a minute, the count goes on from where it was, by the rate as it falls
    ok(&mut e, "sky.meteors", r#"{"rate":0,"fade":60}"#, 10.0);
    let (mut n, mut t) = (305.0f64 - 256.0, 10.0f64);
    while t < 40.0 {
        n += get(&e, t + 0.005, "SKY_METEORS")[1] as f64 * 0.01;
        t += 0.01;
    }
    let m = get(&e, 40.0, "SKY_METEORS");
    assert!((m[0] as f64 - n).abs() < 0.02, "{} {n}", m[0]);
    assert_eq!((get(&e, 80.0, "SKY_METEORS")[1], get(&e, 80.0, "SKY_RADIANT")[3]), (0.0, 0.0));
}

#[test]
fn the_tears_trail_selune_along_her_own_path() {
    let mut e = SkyEngine::new();
    assert_eq!(get(&e, 0.0, "SKY_TEARS_PLACE"), [0.0, 0.0, 0.0, 1.0], "round her unless a line says");
    // a turn a day about straight up, east to west: due south she is 60 degrees of path past the south-east
    ok(&mut e, "sky.moon", r#"{"dir":[0,-1,0],"axis":[0,0,-1],"rate":0.1,"phase":0.3}"#, 0.0);
    ok(&mut e, "sky.tears", r#"{"trail":60,"spread":2,"light":0.5}"#, 0.0);
    let at = get(&e, 0.0, "SKY_TEARS_PLACE");
    assert!(near(&at, &[0.866_025_4, -0.5, 0.0, 2.0], 1e-5), "{at:?}");
    assert_eq!(get(&e, 0.0, "SKY_TEARS_LIGHT"), [0.5]);
    ok(&mut e, "sky.tears", r#"{"trail":-60}"#, 0.0);
    assert!(near(&get(&e, 0.0, "SKY_TEARS_PLACE"), &[-0.866_025_4, -0.5, 0.0, 1.0], 1e-5), "before her");
}

#[test]
fn what_falls_eases_in_and_slants_with_the_wind() {
    let mut e = SkyEngine::new();
    ok(&mut e, "sky.weather", r#"{"cover":0.9,"rain":0.8,"fade":10}"#, 0.0);
    assert!(near(&get(&e, 5.0, "SKY_PRECIP")[..3], &[0.4, 0.0, 0.0], 1e-5));
    ok(&mut e, "sky.wind", r#"{"from":0,"speed":0}"#, 0.0);
    assert_eq!(get(&e, 20.0, "SKY_PRECIP")[3], 0.0, "it falls straight in still air");
    ok(&mut e, "sky.wind", r#"{"from":0,"speed":9}"#, 20.0);
    assert!((get(&e, 20.0, "SKY_PRECIP")[3] - 1.0).abs() < 1e-5);
    // the area's own rain and snow, while no line says
    let mut s = SkySession::new();
    let mut out = lightning::StormOut::default();
    let mut rain = lightning::StormIn { now: 0.0, density: 0.6, kind: 1, ..Default::default() };
    lightning::storm_tick(&mut s, &rain, &mut out);
    let falls = |s: &SkySession, now: f64| get(s.engine(), now, "SKY_PRECIP")[..3].to_vec();
    assert!(near(&falls(&s, 1000.0), &[0.6, 0.0, 0.0], 1e-6));
    rain = lightning::StormIn { now: 1000.0, kind: 2, ..rain };
    lightning::storm_tick(&mut s, &rain, &mut out);
    assert!(near(&falls(&s, 2000.0), &[0.0, 0.6, 0.0], 1e-6));
    s.server_apply("sky.weather", r#"{"snow":0}"#, 2000.0).unwrap();
    assert!(near(&falls(&s, 2000.0), &[0.0; 3], 1e-6));
}

#[test]
fn the_players_own_look_hides_the_servers_overlays() {
    let mut s = SkySession::new();
    s.server_apply("sky.over.x", r#"{"fields":{"STAR_GAIN":3}}"#, 0.0).unwrap();
    s.local_apply("sky.look", "default", 1.0).unwrap();
    let gain = field("STAR_GAIN").unwrap().defaults[0];
    assert_eq!(get(s.engine(), 1.0, "STAR_GAIN"), [gain]);
    assert!(s.server_apply("sky.over.y", r#"{"fields":{"NOPE":3}}"#, 1.0).is_err(), "a hidden line is still checked");
    s.server_apply("sky.over.y", r#"{"fields":{"NEBULA_SCALE":3}}"#, 1.0).unwrap();
    s.local_clear();
    assert_eq!((get(s.engine(), 2.0, "STAR_GAIN"), get(s.engine(), 2.0, "NEBULA_SCALE")), (vec![3.0], vec![3.0]));
}

#[test]
fn a_rebuild_half_way_through_an_ease_does_not_show() {
    let mut s = SkySession::new();
    s.server_apply("sky.profile.a", r#"{"STAR_GAIN":2}"#, 0.0).unwrap();
    s.server_apply("sky.blend", r#"{"a":"a"}"#, 0.0).unwrap();
    s.server_apply("sky.over.x", r#"{"fields":{"NEBULA_SCALE":2}}"#, 0.0).unwrap();
    s.server_apply("sky.wind", r#"{"from":0,"speed":5}"#, 0.0).unwrap();
    s.server_apply("sky.weather", r#"{"cover":1}"#, 0.0).unwrap();
    s.server_apply("sky.meteors", r#"{"rate":60}"#, 0.0).unwrap();
    for (k, v) in [
        ("sky.blend", r#"{"a":"default","fade":20}"#),
        ("sky.over.x", r#"{"fields":{"NEBULA_SCALE":6},"fade":20}"#),
        ("sky.wind", r#"{"from":90,"speed":15,"fade":20}"#),
        ("sky.weather", r#"{"cover":0,"fade":20}"#),
        ("sky.meteors", r#"{"rate":0,"fade":20}"#),
    ] {
        s.server_apply(k, v, 10.0).unwrap();
    }
    let was = packed(s.engine(), 17.0);
    s.local_apply("sky.tears", r#"{"on":true}"#, 17.0).unwrap();
    s.local_apply("sky.tears", "", 17.0).unwrap();
    assert_eq!(packed(s.engine(), 17.0), was);
}

/// The FNV-1a of a text, worked out here on its own.
fn fnv(text: &str) -> i32 {
    let mut h = 2166136261u64;
    for b in text.bytes() {
        h = ((h ^ b as u64) * 16777619) % (1 << 32);
    }
    (h % (1 << 31)) as i32
}

#[test]
fn a_report_says_what_the_client_holds_and_draws_once_for_each_question() {
    let mut s = SkySession::new();
    assert_eq!(s.report(), None);
    s.server_apply("sky.report", "7", 0.0).unwrap();
    assert_eq!(s.report(), Some(Report { asked: 7, state: 1, refused: 0, held: fnv("") }));
    assert_eq!(s.report(), None, "one question, one answer");

    s.server_apply("sky.weather", r#"{"cover":0.5}"#, 0.0).unwrap();
    s.server_apply("SKY.driver", "server", 0.0).unwrap();
    s.server_apply("sky.flash", r#"{"power":1}"#, 0.0).unwrap();
    assert!(s.server_apply("sky.sun", r#"{"dir":[0,0,0]}"#, 0.0).is_err());
    assert!(s.server_apply("sky.report", "soon", 0.0).is_err());
    s.server_apply("sky.report", "8", 0.0).unwrap();
    let held = fnv("sky.driver=server\nsky.weather={\"cover\":0.5}\n");
    assert_eq!(s.report(), Some(Report { asked: 8, state: 2, refused: 2, held }));
    // the player's own line changes what they see, not what the server's lines are
    s.local_apply("sky.weather", r#"{"cover":1}"#, 0.0).unwrap();
    s.set_mode(MODE_OFF);
    s.server_apply("sky.report", "9", 0.0).unwrap();
    assert_eq!(s.report(), Some(Report { asked: 9, state: 3, refused: 0, held }));
    s.set_mode(MODE_AUTO);
    s.fail();
    s.server_apply("sky.report", "10", 0.0).unwrap();
    assert_eq!(s.report().map(|r| r.state), Some(4));
}

#[test]
fn the_world_keeps_what_the_last_drawn_sky_does_to_it_only_while_the_engine_draws() {
    let mut s = SkySession::new();
    let mut out = vec![0.0; SKY_FLOATS];
    s.server_apply("sky.over.f", r#"{"fields":{"FOGBANK":1,"FOGBANK_SEE":80}}"#, 0.0).unwrap();
    assert!(s.pack_frame(0.0, &mut out));
    assert_eq!(s.world().see, 0.0, "nothing drives the engine");
    s.server_apply("sky.driver", "server", 0.0).unwrap();
    assert!(s.pack_frame(0.0, &mut out));
    assert_eq!(s.world().see, 80.0);
    s.set_mode(MODE_OFF);
    assert_eq!(s.world(), World::default());
}

#[test]
fn a_constellation_reaches_past_its_outermost_star_and_never_less_than_the_profile_says() {
    let mut e = SkyEngine::new();
    // figure 0 is 36 degrees tall, figure 1 a single star: art space is 36 degrees a unit
    ok(&mut e, "sky.over.a", r#"{"fields":{"SKY_CONST_COUNT":3,"SKY_CONST_FIGURES":2,"SKY_CONST_CENTRES":[5,0,3,1],
        "SKY_CONST_STARS":[5,0.5,0,5,-0.7,0,3,1,1]}}"#, 0.0);
    let near = get(&e, 0.0, "SKY_CONST_NEAR");
    let out = near[0].acos().to_degrees();
    assert!(out > 25.2 && out < 28.0, "{out}: the lower star is 25.2 degrees from the centre");
    assert_eq!(near[1], 0.93);
}

fn drawn_by(s: &mut SkySession, now: f64, name: &str) -> Vec<f32> {
    let f = field(name).unwrap();
    let mut out = vec![f32::NAN; SKY_FLOATS];
    assert!(s.pack_frame(now, &mut out));
    out[f.offset..f.offset + f.width].to_vec()
}

fn told(s: &mut SkySession, key: &str, value: &str, now: f64) {
    if let Err(r) = s.server_apply(key, value, now) {
        panic!("{key}={value} refused: {r}");
    }
}

#[test]
fn the_servers_values_are_what_its_fades_end_on() {
    let mut s = SkySession::new();
    told(&mut s, "sky.profile.dusk", r#"{"STAR_GAIN":3}"#, 100.0);
    told(&mut s, "sky.blend", r#"{"a":"dusk","fade":60}"#, 100.0);
    told(&mut s, "sky.over.x", r#"{"fields":{"NEBULA_SCALE":4},"fade":60}"#, 100.0);
    let mut vals = Vec::new();
    s.server_values(&mut vals);
    assert_eq!(vals[field("STAR_GAIN").unwrap().offset], 3.0);
    assert_eq!(vals[field("NEBULA_SCALE").unwrap().offset], 4.0);
}

#[test]
fn the_players_own_look_put_away_shows_the_servers_sky_where_it_had_got_to() {
    let mut s = SkySession::new();
    let mut alone = SkySession::new();
    for s in [&mut s, &mut alone] {
        told(s, "sky.profile.day", r#"{"STAR_GAIN":1}"#, 0.0);
        told(s, "sky.profile.dusk", r#"{"STAR_GAIN":3}"#, 0.0);
        told(s, "sky.blend", r#"{"a":"day"}"#, 0.0);
        told(s, "sky.over.x", r#"{"fields":{"NEBULA_SCALE":2}}"#, 0.0);
        told(s, "sky.blend", r#"{"a":"dusk","fade":60}"#, 100.0);
        told(s, "sky.over.x", r#"{"fields":{"NEBULA_SCALE":4},"fade":60,"ease":"linear"}"#, 100.0);
    }
    s.local_apply("sky.look", &shipped_id(), 110.0).unwrap();
    s.local_apply("sky.look", "", 120.0).unwrap();
    for name in ["STAR_GAIN", "NEBULA_SCALE"] {
        assert_eq!(drawn_by(&mut s, 130.0, name), drawn_by(&mut alone, 130.0, name), "{name}");
    }
}

fn shipped_id() -> String {
    let looks = LookSet::shipped();
    String::from(looks.ids().split(", ").next().unwrap().trim())
}

#[test]
fn a_layer_two_blended_skies_share_never_jumps_through_a_fade() {
    let mut e = SkyEngine::new();
    ok(&mut e, "sky.profile.on", r#"{"CLOUDS":1,"CLOUD_HEAPS":1}"#, 0.0);
    ok(&mut e, "sky.profile.off", r#"{"CLOUDS":0,"CLOUD_HEAPS":0.5}"#, 0.0);
    ok(&mut e, "sky.profile.storm", r#"{"CLOUDS":1,"CLOUD_HEAPS":2}"#, 0.0);
    ok(&mut e, "sky.blend", r#"{"a":"on"}"#, 0.0);
    ok(&mut e, "sky.blend", r#"{"a":"off","b":"storm","w":0.25,"fade":60}"#, 0.0);
    // then turned back half way, to a sky that has the layer whole
    let mut was = get(&e, 0.0, "CLOUD_HEAPS")[0];
    assert!((was - 1.0).abs() < 1e-3, "it starts where it was: {was}");
    let mut step = |e: &SkyEngine, now: f64| {
        let v = get(e, now, "CLOUD_HEAPS")[0];
        assert!((v - was).abs() < 0.05, "{was} jumps to {v} at {now}");
        was = v;
    };
    (0..60).for_each(|i| step(&e, i as f64 * 0.5));
    ok(&mut e, "sky.blend", r#"{"a":"on","fade":60}"#, 30.0);
    (0..=140).for_each(|i| step(&e, 30.0 + i as f64 * 0.5));
    assert_eq!(get(&e, 100.0, "CLOUD_HEAPS"), [1.0]);
}

#[test]
fn a_rebuild_keeps_the_servers_clock() {
    let mut s = SkySession::new();
    told(&mut s, "sky.clock", r#"{"hour":5,"seconds":5000}"#, 10.0);
    told(&mut s, "sky.clock", r#"{"hour":6}"#, 20.0);
    s.local_apply("sky.clock", r#"{"hour":20}"#, 30.0).unwrap();
    s.local_apply("sky.look", &shipped_id(), 31.0).unwrap();
    assert!(near(&drawn_by(&mut s, 40.0, "SKY_TIME"), &[5030.0], 0.01));
    s.local_clear();
    assert!(near(&drawn_by(&mut s, 50.0, "SKY_TIME"), &[5040.0], 0.01));
}

#[test]
fn a_strike_finds_the_clouds_where_the_frame_drew_them() {
    let mut s = SkySession::new();
    told(&mut s, "sky.profile.slow", r#"{"CLOUD_WIND_KMS":0.008}"#, 0.0);
    told(&mut s, "sky.profile.fast", r#"{"CLOUD_WIND_KMS":0.02}"#, 0.0);
    told(&mut s, "sky.blend", r#"{"a":"slow"}"#, 0.0);
    let at = 20_000.0;
    drawn_by(&mut s, at, "SKY_TIME");
    told(&mut s, "sky.blend", r#"{"a":"fast"}"#, at);
    let drawn = drawn_by(&mut s, at + 1.0, "SKY_CLOUD_FIELD");
    let mut b = vec![0.0f32; SKY_FLOATS];
    assert!(s.engine().pack_shown(at + 1.0, &mut b));
    let f = field("SKY_CLOUD_FIELD").unwrap();
    assert!(near(&b[f.offset..f.offset + 4], &drawn, 1e-3), "{:?} is not {drawn:?}", &b[f.offset..f.offset + 4]);
}

#[test]
fn a_clock_put_back_a_little_takes_the_clouds_back_a_little() {
    let mut e = SkyEngine::new();
    ok(&mut e, "sky.profile.slow", r#"{"CLOUD_WIND_KMS":0.008}"#, 0.0);
    ok(&mut e, "sky.profile.fast", r#"{"CLOUD_WIND_KMS":0.02}"#, 0.0);
    ok(&mut e, "sky.clock", r#"{"hour":5,"seconds":20000}"#, 0.0);
    ok(&mut e, "sky.blend", r#"{"a":"slow"}"#, 0.0);
    let field_at = |e: &mut SkyEngine, now: f64| {
        let mut b = vec![0.0f32; SKY_FLOATS];
        assert!(e.pack_frame(now, &mut b));
        [b[off::SKY_CLOUD_FIELD + 2], b[off::SKY_CLOUD_FIELD + 3]]
    };
    field_at(&mut e, 0.0);
    ok(&mut e, "sky.blend", r#"{"a":"fast"}"#, 0.0);
    let before = field_at(&mut e, 1.0);
    ok(&mut e, "sky.clock", r#"{"hour":5,"seconds":19999}"#, 1.0);
    let after = field_at(&mut e, 1.0);
    assert!(near(&before, &after, 0.1), "{before:?} jumps to {after:?}");
}

#[test]
fn overlays_a_players_look_hides_still_count_against_the_most() {
    let mut s = SkySession::new();
    s.local_apply("sky.look", &shipped_id(), 0.0).unwrap();
    for i in 0..16 {
        told(&mut s, &format!("sky.over.o{i}"), r#"{"fields":{"STAR_GAIN":1}}"#, 0.0);
    }
    assert!(s.server_apply("sky.over.more", r#"{"fields":{"STAR_GAIN":1}}"#, 0.0).is_err());
}

#[test]
fn an_overlay_that_had_faded_away_comes_back_where_it_is_put() {
    let mut e = SkyEngine::new();
    ok(&mut e, "sky.over.a", r#"{"fields":{"AURORA":1,"AURORA_TOWARD":[0,80]}}"#, 0.0);
    ok(&mut e, "sky.over.a", r#"{"fields":{"AURORA":1,"AURORA_TOWARD":[0,80]},"weight":0,"fade":10}"#, 0.0);
    ok(&mut e, "sky.over.a", r#"{"fields":{"AURORA":1,"AURORA_TOWARD":[120,80]},"fade":40}"#, 60.0);
    assert!(near(&get(&e, 61.0, "AURORA_TOWARD"), &[120.0, 80.0], 1e-3));
}

#[test]
fn a_rebuild_keeps_overlays_in_the_order_they_first_came() {
    let mut s = SkySession::new();
    told(&mut s, "sky.over.a", r#"{"fields":{"STAR_GAIN":2}}"#, 0.0);
    told(&mut s, "sky.over.b", r#"{"fields":{"STAR_GAIN":3}}"#, 0.0);
    told(&mut s, "sky.over.a", r#"{"fields":{"STAR_GAIN":4}}"#, 1.0);
    assert_eq!(drawn_by(&mut s, 2.0, "STAR_GAIN"), [3.0]);
    s.local_apply("sky.scene", r#"{"cover":0.5}"#, 3.0).unwrap();
    s.local_clear();
    assert_eq!(drawn_by(&mut s, 4.0, "STAR_GAIN"), [3.0], "b still lies over a");
}

#[test]
fn the_next_server_answers_for_its_own_lines_only() {
    let mut s = SkySession::new();
    assert!(s.server_apply("sky.nonsense", "1", 0.0).is_err());
    s.server_clear();
    told(&mut s, "sky.report", "1", 1.0);
    assert_eq!(s.report().unwrap().refused, 0);
}

/// A sky with three strays: one that creeps, one that stays, one on a round that does not divide the day evenly.
fn straying() -> SkyEngine {
    let mut e = SkyEngine::new();
    ok(&mut e, "sky.clock", r#"{"hour":0,"rate":0,"seconds":0}"#, 0.0);
    ok(&mut e, "sky.over.odd", r#"{"fields":{"STRAYS":1,"STRAYS_COUNT":3,"STRAYS_PLACE":[6,0.9,2,-0.4,8.1,1.7],
        "STRAYS_ROAM":[1.5,90,0,0,3,100]}}"#, 0.0);
    e
}

fn stray(e: &SkyEngine, now: f64, i: usize) -> [f64; 3] {
    let all = get(e, now, "SKY_STRAYS");
    core::array::from_fn(|k| all[4 * i + k] as f64)
}

fn apart_deg(a: [f64; 3], b: [f64; 3]) -> f64 {
    let d: f64 = a.iter().zip(b).map(|(x, y)| (x - y) * (x - y)).sum();
    2.0 * (0.5 * d.sqrt()).asin().to_degrees()
}

/// The chart's own place, as SkyArtDir works it out.
fn chart(x: f64, y: f64) -> [f64; 3] {
    let (az, el) = ((x / 10.0 - 0.5) * core::f64::consts::TAU, y * core::f64::consts::PI / 5.0);
    [el.cos() * az.cos(), el.cos() * az.sin(), el.sin()]
}

#[test]
fn a_stray_creeps_about_its_place_too_slowly_to_be_seen_moving() {
    let e = straying();
    let (home, rest) = (chart(6.0, 0.9), chart(2.0, -0.4));
    let (mut furthest, mut fastest) = (0.0f64, 0.0f64);
    for minute in 0..180 {
        let (a, b) = (stray(&e, 60.0 * minute as f64, 0), stray(&e, 60.0 * (minute + 1) as f64, 0));
        furthest = furthest.max(apart_deg(a, home));
        fastest = fastest.max(apart_deg(a, b));
        assert!(apart_deg(stray(&e, 60.0 * minute as f64, 1), rest) < 0.01, "one with no round stays");
    }
    assert!(furthest > 0.75 && furthest <= 1.5, "as far as its reach and no further: {furthest}");
    assert!(fastest > 0.02 && fastest < 0.25, "degrees a minute, well under the sky's own turn: {fastest}");
}

#[test]
fn a_stray_does_not_jump_where_the_clock_starts_over() {
    let e = straying();
    for i in 0..3 {
        let (before, after) = (stray(&e, 86399.0, i), stray(&e, 86401.0, i));
        assert!(apart_deg(before, after) < 0.02, "stray {i}: {}", apart_deg(before, after));
    }
}

#[test]
fn a_stray_stands_where_the_server_clock_says_for_everyone() {
    let early = straying();
    let mut late = straying();
    ok(&mut late, "sky.clock", r#"{"hour":0,"rate":0,"seconds":2700}"#, 10.0);
    assert!(apart_deg(stray(&early, 2700.0, 0), stray(&late, 10.0, 0)) < 0.01);
    assert!(apart_deg(stray(&early, 10.0, 0), stray(&late, 10.0, 0)) > 0.3, "and not where it stood before");
}

#[test]
fn strays_fade_in_where_they_stand() {
    let mut e = SkyEngine::new();
    ok(&mut e, "sky.over.odd", r#"{"fields":{"STRAYS":1,"STRAYS_COUNT":1,"STRAYS_PLACE":[6,0.9]},"fade":100}"#, 0.0);
    assert_eq!(get(&e, 10.0, "STRAYS_COUNT"), [1.0], "the first light already has its star");
    assert!(get(&e, 10.0, "STRAYS")[0] < 0.1);
    assert!(apart_deg(stray(&e, 10.0, 0), chart(6.0, 0.9)) < 0.01);
}

#[test]
fn the_last_constellation_star_and_line_there_is_room_for_still_draw() {
    let mut e = SkyEngine::new();
    let list = |n: usize, f: &dyn Fn(usize) -> String| (0..n).map(f).collect::<Vec<_>>().join(",");
    let stars = list(192, &|i| alloc::format!("5,0.5,{}", i / 6));
    let lines = list(240, &|i| alloc::format!("{},{}", if i == 239 { 190 } else { 0 }, if i == 239 { 191 } else { 1 }));
    let line = alloc::format!(r#"{{"fields":{{"SKY_CONST_COUNT":192,"SKY_CONST_FIGURES":32,"SKY_CONST_STARS":[{stars}],"SKY_CONST_LINE_COUNT":240,"SKY_CONST_LINES":[{lines}]}}}}"#);
    ok(&mut e, "sky.over.full", &line, 0.0);
    assert_eq!(get(&e, 0.0, "SKY_CONST_SPAN")[62..64], [186.0, 192.0]);
    assert_eq!(get(&e, 0.0, "SKY_CONST_LINE_SPAN")[62..64], [239.0, 240.0]);
}
