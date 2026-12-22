//! The storm system and the sky as one storm: the area's weather, the chance, strike requests, placement, the hold.

use super::lightning::*;
use super::*;

const DAY: f64 = 1000.0;

fn session() -> SkySession {
    let mut s = SkySession::new();
    s.server_apply("sky.driver", "server", 0.0).unwrap();
    assert!(s.engine_on());
    s
}

fn tick(s: &mut SkySession, now: f64, kind: u8, density: f32, chance: i32, take: bool) -> StormOut {
    let mut out = StormOut::default();
    storm_tick(s, &StormIn { now, density, chance, kind, take: take as u8, _pad: [0; 6] }, &mut out);
    out
}

fn block(s: &SkySession, now: f64) -> [f32; SKY_FLOATS] {
    let mut b = [0.0f32; SKY_FLOATS];
    assert!(s.engine().pack(now, &mut b));
    b
}

#[test]
fn the_exchange_structs_keep_the_layout_the_csharp_side_declares() {
    assert_eq!(core::mem::size_of::<StormIn>(), 24);
    assert_eq!(core::mem::size_of::<StormOut>(), 56);
    assert_eq!(core::mem::size_of::<Placement>(), 28);
    assert_eq!(core::mem::size_of::<StrikeFeed>(), 40);
}

#[test]
fn area_weather_maps_to_cover_and_storm() {
    assert_eq!(area_cover_storm(0, 1.0, 100.0), [0.0, 0.0], "clear weather is no cloud");
    assert_eq!(area_cover_storm(1, 0.0, 100.0), [0.0, 0.0], "no rain is no cloud");
    let rain = area_cover_storm(1, 1.0, 0.0);
    let storm = area_cover_storm(1, 1.0, 100.0);
    let snow = area_cover_storm(2, 1.0, 0.0);
    assert!(rain[0] > 0.9 && (rain[1] - 0.3).abs() < 1e-5, "{rain:?}");
    assert!(storm[1] > 0.99, "lightning makes the storm: {storm:?}");
    assert!(snow[1] < rain[1], "snow storms less than rain");
}

#[test]
fn the_area_drives_cover_and_storm_until_a_line_sets_them_field_by_field() {
    let mut s = session();
    tick(&mut s, DAY, 1, 1.0, 100, true);
    let b = block(&s, DAY + AREA_FADE_SECONDS + 0.1);
    let [cover, storm] = area_cover_storm(1, 1.0, 100.0);
    assert!((b[off::SKY_COVER] - cover).abs() < 1e-4 && (b[off::SKY_STORM] - storm).abs() < 1e-4, "eased in");
    let mid = block(&s, DAY + AREA_FADE_SECONDS * 0.5);
    assert!(mid[off::SKY_COVER] > 0.0 && mid[off::SKY_COVER] < cover, "eased, not cut");
    s.server_apply("sky.weather", r#"{"cover":0.2}"#, DAY + 10.0).unwrap();
    let b = block(&s, DAY + 30.0);
    assert!((b[off::SKY_COVER] - 0.2).abs() < 1e-4, "a set cover wins");
    assert!((b[off::SKY_STORM] - storm).abs() < 1e-4, "the storm left unset stays the area's");
}

#[test]
fn the_sky_storm_brings_lightning_only_when_set_and_past_its_threshold() {
    assert_eq!(sky_chance(1.0, 1.0, false), 0.0, "an area storm brings its own chance, not the sky's");
    assert_eq!(sky_chance(0.45, 1.0, true), 0.0);
    assert!((sky_chance(0.95, 1.0, true) - 100.0).abs() < 1e-3);
    assert_eq!(sky_chance(1.0, 0.2, true), 0.0, "no lightning without cloud");
    let mut s = session();
    assert_eq!(tick(&mut s, DAY, 0, 0.0, 0, true).chance, 0, "a clear default sky does not strike");
    s.server_apply("sky.weather", r#"{"cover":1,"storm":1}"#, DAY).unwrap();
    let out = tick(&mut s, DAY + 1.0, 0, 0.0, 0, true);
    assert_eq!(out.on, 1);
    assert_eq!(out.chance, 100, "an explicit storm strikes with no ChanceLightning");
}

#[test]
fn the_look_scales_the_rate_and_dry_lightning_needs_no_storm() {
    assert_eq!(engine_chance(40, 0.0, 1.0, 0.0), 40);
    assert_eq!(engine_chance(40, 70.0, 1.0, 0.0), 70, "the larger chance");
    assert_eq!(engine_chance(40, 0.0, 0.5, 0.0), 20);
    assert_eq!(engine_chance(80, 0.0, 2.0, 0.0), 100, "clamped");
    assert_eq!(engine_chance(0, 0.0, 1.0, 0.5), 30, "dry lightning");
    assert_eq!(engine_chance(0, f32::NAN, f32::NAN, f32::NAN), 0);
    let mut s = session();
    s.server_apply("sky.look", "stormplane", 0.0).unwrap();
    let out = tick(&mut s, DAY, 0, 0.0, 0, true);
    assert!(out.chance > 0, "the stormplane crackles with no weather: {}", out.chance);
    assert_eq!(out.palette, 1, "and in its own colour");
    s.server_apply("sky.look", "shadowfell", 0.0).unwrap();
    let out = tick(&mut s, DAY, 1, 1.0, 50, true);
    assert_eq!((out.bolts, out.thunder), (0.0, 0.0), "the shadowfell's sheets are silent");
}

#[test]
fn engine_off_hands_the_storm_back_unchanged() {
    let mut s = SkySession::new();
    s.set_mode(MODE_OFF);
    let out = tick(&mut s, DAY, 1, 1.0, 37, true);
    assert_eq!((out.on, out.chance, out.palette), (0, 37, 0));
    assert!(out.req_azimuth.is_nan());
}

#[test]
fn a_flash_line_is_one_request_taken_once() {
    let mut s = session();
    s.server_apply("sky.flash", r#"{"power":1.5,"kind":"bolt","azimuth":90,"thunder":false}"#, DAY).unwrap();
    let peek = tick(&mut s, DAY, 0, 0.0, 0, false);
    assert_eq!(peek.request, WANT_BOLT + 1, "seen without taking");
    let out = tick(&mut s, DAY + 0.1, 0, 0.0, 0, true);
    assert_eq!((out.request, out.req_power, out.req_azimuth, out.req_thunder), (WANT_BOLT + 1, 1.5, 90.0, 0));
    assert_eq!(tick(&mut s, DAY + 0.2, 0, 0.0, 0, true).request, 0, "one strike, so one thunder");
    let b = block(&s, DAY + 0.2);
    assert_eq!(b[off::SKY_FLASH_POWER], 0.0, "a taken request draws no envelope of the engine's own");
}

#[test]
fn a_request_not_taken_goes_stale_and_draws_on_its_own() {
    let mut s = session();
    s.server_apply("sky.flash", r#"{"power":1}"#, DAY).unwrap();
    assert!(block(&s, DAY + 0.05)[off::SKY_FLASH_POWER] > 0.0, "no storm system took it: the engine's own strike");
    assert_eq!(tick(&mut s, DAY + REQUEST_FRESH_SECONDS + 0.5, 0, 0.0, 0, true).request, 0, "too late to strike");
}

#[test]
fn the_same_line_again_is_one_strike_while_it_shows_and_a_new_one_after() {
    let mut s = session();
    let line = r#"{"power":1,"seconds":0.5}"#;
    s.server_apply("sky.flash", line, DAY).unwrap();
    assert_ne!(tick(&mut s, DAY, 0, 0.0, 0, true).request, 0);
    s.server_apply("sky.flash", line, DAY + 0.2).unwrap();
    assert_eq!(tick(&mut s, DAY + 0.2, 0, 0.0, 0, true).request, 0, "sent again while it shows");
    s.server_apply("sky.flash", line, DAY + 2.0).unwrap();
    assert_ne!(tick(&mut s, DAY + 2.0, 0, 0.0, 0, true).request, 0, "sent again after: a new strike");
}

#[test]
fn hold_freezes_without_a_new_strike_or_thunder() {
    let mut s = session();
    s.server_apply("sky.flash", r#"{"power":1,"seed":3}"#, DAY).unwrap();
    assert_ne!(tick(&mut s, DAY, 0, 0.0, 0, true).request, 0);
    s.server_apply("sky.flash", r#"{"power":1,"seed":3,"hold":true}"#, DAY + 0.5).unwrap();
    let out = tick(&mut s, DAY + 0.5, 0, 0.0, 0, true);
    assert_eq!((out.hold, out.request), (1, 0), "held, the same strike: no second thunder");
    s.server_apply("sky.flash", r#"{"hold":true}"#, DAY + 1.0).unwrap();
    let out = tick(&mut s, DAY + 1.0, 0, 0.0, 0, true);
    assert_eq!((out.hold, out.request), (1, 0), "a hold alone strikes nothing");
}

#[test]
fn the_storm_feeds_its_strike_into_the_sky_until_it_goes_stale() {
    let mut s = session();
    let f = StrikeFeed { power: 2.0, azimuth: 45.0, dist_km: 7.0, height_km: 1.2, kind: KIND_BOLT, spread_km: 0.0, col: [1.0, 0.5, 0.2], seed: 0.25 };
    s.engine_mut().live_mut().feed(f, DAY);
    let b = block(&s, DAY + 0.1);
    assert_eq!(b[off::SKY_FLASH_POWER], 2.0);
    assert_eq!(b[off::SKY_FLASH_AZIMUTH], 45.0);
    assert_eq!(&b[off::SKY_STRIKE..off::SKY_STRIKE + 3], &[7.0, 1.2, KIND_BOLT as f32]);
    assert_eq!(&b[off::SKY_STRIKE_COL..off::SKY_STRIKE_COL + 4], &[1.0, 0.5, 0.2, 0.25]);
    let b = block(&s, DAY + STRIKE_STALE_SECONDS + 0.1);
    assert_eq!(b[off::SKY_FLASH_POWER], 0.0, "a storm system that stops feeding leaves no strike lit");
}

#[test]
fn a_storm_strikes_from_the_tower_it_is_asked_toward() {
    let mut s = session();
    s.server_apply("sky.weather", r#"{"cover":0.7,"storm":0.9}"#, 0.0).unwrap();
    let b = block(&s, DAY);
    let mid = tower_near(&b, [0.0, 0.0]).expect("a heavy storm has towers");
    let eye = [mid[0], mid[1] - 5.0];
    let mut hits = 0;
    for seed in 0..64 {
        let p = place(&b, eye, 0.0, seed, true);
        assert!(p.found && (2.0..=9.0).contains(&p.dist_km), "{p:?}");
        let r = p.azimuth.to_radians();
        let at = [eye[0] + r.sin() * p.dist_km, eye[1] + r.cos() * p.dist_km];
        hits += column_at(&b, at).tower as u32;
    }
    assert!(hits >= 48, "a tower 5 km that way takes its bolts: {hits} of 64");
}

#[test]
fn strikes_go_into_the_cloud_and_heat_lightning_without_it() {
    let mut s = session();
    s.server_apply("sky.weather", r#"{"cover":0,"storm":0}"#, 0.0).unwrap();
    let p = place_now(&s, DAY, [0.0, 0.0], 120.0, 7, true);
    assert!(!p.found && p.dist_km == HEAT_KM && p.azimuth == 120.0, "no cloud: heat lightning where asked: {p:?}");
    s.server_apply("sky.weather", r#"{"cover":1,"storm":1}"#, 0.0).unwrap();
    let b = block(&s, DAY);
    let (base, top) = deck(&b);
    for seed in 0..32 {
        let bolt = place_now(&s, DAY, [3.0, -2.0], 200.0, seed, true);
        assert!(bolt.found && bolt.cloud >= 0.12, "{bolt:?}");
        assert!((2.0..=9.0).contains(&bolt.dist_km), "a bolt strikes near: {bolt:?}");
        assert!(bolt.base_km >= base - 1e-5 && bolt.top_km > bolt.base_km && bolt.base_km < top, "from a drawn cloud: {bolt:?}");
        assert!(bolt.haze > 0.0 && bolt.haze < 1.0);
        let sheet = place_now(&s, DAY, [3.0, -2.0], 200.0, seed, false);
        assert!(sheet.found && (3.0..=14.0).contains(&sheet.dist_km), "{sheet:?}");
    }
}
