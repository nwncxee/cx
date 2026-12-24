//! The sky engine's schema table and state: the layout invariants the generator promises, the defaults, each wire
//! key, the profile blend, the clock and turns, and the refusals.

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use super::*;

const EPS: f32 = 1e-4;
/// What the sky's clock carries along by itself, so what a still sky never repeats.
pub(super) const CARRIED: [&str; 4] = ["SKY_TIME", "SKY_CLOUD_FIELD", "SKY_CLOUD_PACE", "SKY_CLOUD_LEAN"];

fn packed(e: &SkyEngine, now: f64) -> Vec<f32> {
    let mut out = vec![f32::NAN; SKY_FLOATS];
    assert!(e.pack(now, &mut out));
    out
}

fn get<'a>(block: &'a [f32], name: &str) -> &'a [f32] {
    let f = field(name).unwrap_or_else(|| panic!("no field {name}"));
    &block[f.offset..f.offset + f.width]
}

fn ok(e: &mut SkyEngine, key: &str, value: &str, now: f64) {
    if let Err(r) = e.apply(key, value, now) {
        panic!("{key}={value} refused: {r}");
    }
}

fn refused(e: &mut SkyEngine, key: &str, value: &str) -> String {
    match e.apply(key, value, 0.0) {
        Ok(()) => panic!("{key}={value} was taken"),
        Err(r) => r,
    }
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() <= EPS
}

fn close3(a: &[f32], b: [f32; 3]) -> bool {
    a.len() == 3 && a.iter().zip(b).all(|(x, y)| close(*x, y))
}

fn dot(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

#[test]
fn schema_packs_every_field_inside_one_vec4_without_overlap() {
    let mut owner: Vec<Option<&str>> = vec![None; SKY_FLOATS];
    for f in FIELDS.iter() {
        assert_eq!(f.defaults.len(), f.width, "{}", f.name);
        assert!(f.offset + f.width <= SKY_FLOATS, "{} runs past the block", f.name);
        if f.array {
            assert_eq!(f.offset % 4, 0, "{} array starts mid-vec4", f.name);
            assert_eq!(f.blend, Blend::Pick, "{} array must switch whole", f.name);
        } else {
            assert!(f.width <= 4 && f.offset % 4 + f.width <= 4, "{} straddles a vec4", f.name);
        }
        for (i, slot) in owner[f.offset..f.offset + f.width].iter_mut().enumerate() {
            assert!(slot.is_none(), "{} lane {i} overlaps {:?}", f.name, slot);
            *slot = Some(f.name);
        }
        if let Some((lo, hi)) = f.range {
            assert!(f.defaults.iter().all(|d| *d >= lo && *d <= hi), "{} default outside its range", f.name);
        }
        assert!(f.defaults.iter().all(|d| d.is_finite()), "{}", f.name);
        assert!(core::ptr::eq(field(f.name).unwrap(), f), "{} named twice", f.name);
    }
    assert_eq!(SKY_FLOATS, SKY_VEC4S * 4);
    assert_eq!(off::SKY_SUN_DIR, field("SKY_SUN_DIR").unwrap().offset);
    assert_eq!(off::SKY_CONST_STARS, field("SKY_CONST_STARS").unwrap().offset);
}

#[test]
fn schema_switches_and_state_have_their_groups() {
    for name in ["CLOUDS", "STARS", "BORDERTEXTURE", "SUNDISC", "MOONDISC"] {
        let f = field(name).unwrap();
        assert_eq!((f.group, f.width, f.range), (Group::Global, 1, Some((0.0, 1.0))), "{name}");
    }
    for name in ["SKY_SUN_DIR", "SKY_COVER", "SKY_COMET", "SKY_TIME", "SKY_LENS"] {
        assert_eq!(field(name).unwrap().group, Group::State, "{name}");
    }
    assert_eq!(field("HORIZON_KIND").unwrap().blend, Blend::Pick);
    assert_eq!(field("NIGHT_SCUD_LO").unwrap().blend, Blend::Colour);
    assert!(field("kind").is_none() && field("ART_BAND").is_none());
}

#[test]
fn nothing_sent_packs_the_defaults_a_clear_noon() {
    let e = SkyEngine::new();
    assert!(!e.driver_on());
    let b = packed(&e, 1234.5);
    assert!(b.iter().all(|v| v.is_finite()), "every lane is written, padding too");
    for f in FIELDS.iter().filter(|f| !CARRIED.contains(&f.name)) {
        assert_eq!(get(&b, f.name), f.defaults, "{}", f.name);
    }
    assert_eq!(get(&b, "SKY_TIME"), &[1234.5]);
    let sun = get(&b, "SKY_SUN_DIR");
    assert!(sun[1] < 0.0 && sun[2] > 0.8, "sun high in the south: {sun:?}");
    // Selune is up, full, with her Tears: a client sent nothing about her shows her at night
    assert_eq!(get(&b, "SKY_MOON_PHASE"), &[0.5]);
    assert_eq!(get(&b, "SKY_COVER"), &[0.0]);
    assert_eq!(get(&b, "SKY_LENS"), &[1.0]);
    assert_eq!(get(&b, "SUNDISC"), &[1.0]);
    assert_eq!(get(&b, "STARS"), &[1.0]);
    // clouds and the moon are on, so cover shows with no profile sent; it draws nothing at cover 0
    assert_eq!(get(&b, "CLOUDS"), &[1.0]);
    assert_eq!(get(&b, "MOONDISC"), &[1.0]);
    assert_eq!(get(&b, "BORDERTEXTURE"), &[0.0]);
    assert_eq!(get(&b, "SKY_CONST_COUNT"), &[0.0]);
    assert_eq!(get(&b, "SKY_TEARS"), &[1.0, 0.0]);
    assert_eq!(get(&b, "TEARS"), &[1.0]);
    assert_eq!(get(&b, "SKY_COMET"), &[0.0; 4]);
}

#[test]
fn pack_refuses_a_short_buffer_and_writes_only_the_block() {
    let e = SkyEngine::new();
    let mut short = vec![7.0f32; SKY_FLOATS - 1];
    assert!(!e.pack(0.0, &mut short));
    assert!(short.iter().all(|v| *v == 7.0));
    let mut long = vec![7.0f32; SKY_FLOATS + 3];
    assert!(e.pack(0.0, &mut long));
    assert_eq!(&long[SKY_FLOATS..], &[7.0, 7.0, 7.0]);
}

#[test]
fn time_wraps_at_a_day() {
    let e = SkyEngine::new();
    assert!(close(get(&packed(&e, 86_400.0 + 5.0), "SKY_TIME")[0], 5.0));
    assert!(close(get(&packed(&e, -1.0), "SKY_TIME")[0], 86_399.0));
}

#[test]
fn driver_turns_on_and_off() {
    let mut e = SkyEngine::new();
    ok(&mut e, "sky.driver", "server", 0.0);
    assert!(e.driver_on());
    ok(&mut e, "sky.driver", "none", 0.0);
    assert!(!e.driver_on());
    ok(&mut e, "sky.driver", "server", 0.0);
    ok(&mut e, "sky.driver", "", 0.0);
    assert!(!e.driver_on());
    ok(&mut e, "sky.driver", " server ", 0.0);
    e.release("SKY.");
    assert!(!e.driver_on());
    assert!(refused(&mut e, "sky.driver", "on").contains("server or none"));
}

#[test]
fn profile_values_lerp_by_the_weight() {
    let mut e = SkyEngine::new();
    ok(&mut e, "sky.profile.dawn", r#"{"CLOUD_SHAPE_KM":10,"SKY_EXPOSURE_DAY":1}"#, 0.0);
    ok(&mut e, "sky.profile.dusk", r#"{"CLOUD_SHAPE_KM":20,"SKY_EXPOSURE_DAY":1}"#, 0.0);
    ok(&mut e, "sky.blend", r#"{"a":"dawn","b":"dusk","w":0.25}"#, 0.0);
    let b = packed(&e, 0.0);
    assert!(close(get(&b, "CLOUD_SHAPE_KM")[0], 12.5));
    assert_eq!(get(&b, "SKY_EXPOSURE_DAY"), &[1.0]);
    // a field neither profile sent is the default on both sides
    assert_eq!(get(&b, "CLOUD_MAX_KM"), field("CLOUD_MAX_KM").unwrap().defaults);
    ok(&mut e, "sky.blend", r#"{"a":"dawn","b":"dusk","w":1}"#, 0.0);
    assert_eq!(get(&packed(&e, 0.0), "CLOUD_SHAPE_KM"), &[20.0]);
    ok(&mut e, "sky.blend", r#"{"a":"dawn","b":"dusk"}"#, 0.0);
    assert_eq!(get(&packed(&e, 0.0), "CLOUD_SHAPE_KM"), &[10.0]);
}

#[test]
fn one_profile_on_both_sides_is_that_profile() {
    let mut e = SkyEngine::new();
    ok(&mut e, "sky.profile.day", r#"{"CLOUD_SHAPE_KM":10,"CLOUDS":1}"#, 0.0);
    ok(&mut e, "sky.blend", r#"{"a":"day"}"#, 0.0);
    let b = packed(&e, 0.0);
    assert_eq!(get(&b, "CLOUD_SHAPE_KM"), &[10.0]);
    assert_eq!(get(&b, "CLOUDS"), &[1.0]);
    ok(&mut e, "sky.blend", r#"{"a":"day","b":"day","w":0.7}"#, 0.0);
    assert_eq!(get(&packed(&e, 0.0), "CLOUD_SHAPE_KM"), &[10.0]);
}

#[test]
fn colours_blend_in_decoded_gamma_space() {
    let mut e = SkyEngine::new();
    ok(&mut e, "sky.profile.a", r#"{"NIGHT_SCUD_LO":[0,0,0]}"#, 0.0);
    ok(&mut e, "sky.profile.b", r#"{"NIGHT_SCUD_LO":[1,1,1]}"#, 0.0);
    ok(&mut e, "sky.blend", r#"{"a":"a","b":"b","w":0.5}"#, 0.0);
    let want = 0.5f32.powf(1.0 / 2.2);
    let c = get(&packed(&e, 0.0), "NIGHT_SCUD_LO").to_vec();
    assert!(close3(&c, [want; 3]), "{c:?} want {want}");
    assert!(c[0] > 0.7, "a gamma blend is brighter than the plain mid-point");
}

#[test]
fn lit_cloud_fields_are_off_by_default_and_pack_what_a_profile_sends() {
    let mut e = SkyEngine::new();
    let block = packed(&e, 0.0);
    assert_eq!(get(&block, "CLOUD_GLOW"), &[0.0], "no glow unless a profile asks");
    assert_eq!(get(&block, "CLOUD_UNDERLIGHT"), &[0.0], "no light from below unless a profile asks");
    for name in ["CLOUD_GLOW", "CLOUD_GLOW_COL", "CLOUD_GLOW_CORE", "CLOUD_UNDERLIGHT", "CLOUD_UNDERLIGHT_COL", "CLOUD_UNDERLIGHT_FALL", "CLOUD_LIT_AIR"] {
        assert_eq!(field(name).unwrap().group, Group::Clouds, "{name} fades with the clouds layer");
    }
    ok(
        &mut e,
        "sky.profile.fire",
        r#"{"CLOUD_GLOW":0.2,"CLOUD_GLOW_COL":[1,0.45,0.12],"CLOUD_GLOW_CORE":3,"CLOUD_UNDERLIGHT":0.5,"CLOUD_UNDERLIGHT_COL":[0.9,0.2,0.05],"CLOUD_UNDERLIGHT_FALL":[6,0.8],"CLOUD_LIT_AIR":[0.25,0.1]}"#,
        0.0,
    );
    ok(&mut e, "sky.blend", r#"{"a":"fire"}"#, 0.0);
    let block = packed(&e, 0.0);
    assert!(close(get(&block, "CLOUD_GLOW")[0], 0.2));
    assert!(close3(get(&block, "CLOUD_GLOW_COL"), [1.0, 0.45, 0.12]));
    assert!(close(get(&block, "CLOUD_GLOW_CORE")[0], 3.0));
    assert!(close(get(&block, "CLOUD_UNDERLIGHT")[0], 0.5));
    assert!(close3(get(&block, "CLOUD_UNDERLIGHT_COL"), [0.9, 0.2, 0.05]));
    let fall = get(&block, "CLOUD_UNDERLIGHT_FALL");
    assert!(close(fall[0], 6.0) && close(fall[1], 0.8), "{fall:?}");
    let air = get(&block, "CLOUD_LIT_AIR");
    assert!(close(air[0], 0.25) && close(air[1], 0.1), "{air:?}");
}

#[test]
fn lit_cloud_colours_blend_as_colours_and_strengths_as_numbers() {
    let mut e = SkyEngine::new();
    ok(&mut e, "sky.profile.a", r#"{"CLOUD_GLOW_COL":[0,0,0],"CLOUD_UNDERLIGHT_COL":[0,0,0],"CLOUD_GLOW":0,"CLOUD_UNDERLIGHT":0}"#, 0.0);
    ok(&mut e, "sky.profile.b", r#"{"CLOUD_GLOW_COL":[1,1,1],"CLOUD_UNDERLIGHT_COL":[1,1,1],"CLOUD_GLOW":2,"CLOUD_UNDERLIGHT":1}"#, 0.0);
    ok(&mut e, "sky.blend", r#"{"a":"a","b":"b","w":0.5}"#, 0.0);
    let block = packed(&e, 0.0);
    let want = 0.5f32.powf(1.0 / 2.2);
    for name in ["CLOUD_GLOW_COL", "CLOUD_UNDERLIGHT_COL"] {
        let c = get(&block, name);
        assert!(close3(c, [want; 3]), "{name} {c:?} want {want}");
    }
    assert!(close(get(&block, "CLOUD_GLOW")[0], 1.0), "a strength blends as a plain number");
    assert!(close(get(&block, "CLOUD_UNDERLIGHT")[0], 0.5));
}

#[test]
fn lit_cloud_fields_refuse_values_outside_their_range() {
    let mut e = SkyEngine::new();
    ok(&mut e, "sky.profile.p", r#"{"CLOUD_GLOW":1}"#, 0.0);
    ok(&mut e, "sky.blend", r#"{"a":"p"}"#, 0.0);
    let before = packed(&e, 0.0);
    for value in [
        r#"{"CLOUD_GLOW":-0.1}"#,
        r#"{"CLOUD_GLOW":4.5}"#,
        r#"{"CLOUD_GLOW_COL":[1,1.5,1]}"#,
        r#"{"CLOUD_GLOW_CORE":5}"#,
        r#"{"CLOUD_UNDERLIGHT":-1}"#,
        r#"{"CLOUD_UNDERLIGHT_COL":[0.5,-0.1,0]}"#,
        r#"{"CLOUD_UNDERLIGHT_FALL":[17,0]}"#,
        r#"{"CLOUD_LIT_AIR":[0.2,-1]}"#,
    ] {
        let r = refused(&mut e, "sky.profile.p", value);
        assert!(r.contains("outside"), "{value}: {r}");
    }
    assert_eq!(packed(&e, 0.0), before, "a refused profile line changes nothing");
}

#[test]
fn veins_and_motes_are_off_by_default_and_pack_what_a_profile_sends() {
    let mut e = SkyEngine::new();
    let block = packed(&e, 0.0);
    assert_eq!(get(&block, "VEINS"), &[0.0], "no veins unless a profile asks");
    assert_eq!(get(&block, "MOTES"), &[0.0], "no motes unless a profile asks");
    for f in FIELDS.iter() {
        if f.name.starts_with("VEINS") {
            assert_eq!(f.group, Group::Veins, "{} is in the veins island", f.name);
        } else if f.name.starts_with("MOTES") {
            assert_eq!(f.group, Group::Motes, "{} is in the motes island", f.name);
        }
    }
    ok(
        &mut e,
        "sky.profile.storm",
        r#"{"VEINS":1.6,"VEINS_COL":[0.45,0.35,1],"VEINS_HOT":[0.85,0.88,1],"VEINS_SCALE":1.2,"VEINS_WIDTH":0.012,"VEINS_HALO":0.6,"VEINS_GATHER":[0.5,1.5],"VEINS_CREEP":20,"VEINS_PULSE":[0.6,0.5],"VEINS_FLICKER":0.85,"VEINS_AIR":[0.12,0.2],"MOTES":0.7,"MOTES_COL":[0.32,0.31,0.3],"MOTES_COL2":[0.2,0.2,0.2],"MOTES_SIZE":0.05,"MOTES_DRIFT":[0.8,0.3,-0.9],"MOTES_SWIRL":0.7,"MOTES_GLOW":0,"MOTES_TWINKLE":0.2,"MOTES_DEPTH":[6,80],"MOTES_GATHER":0.3,"MOTES_TOWARD":[0,0,-1]}"#,
        0.0,
    );
    ok(&mut e, "sky.blend", r#"{"a":"storm"}"#, 0.0);
    let block = packed(&e, 0.0);
    assert!(close(get(&block, "VEINS")[0], 1.6));
    assert!(close3(get(&block, "VEINS_COL"), [0.45, 0.35, 1.0]));
    assert!(close3(get(&block, "VEINS_HOT"), [0.85, 0.88, 1.0]));
    assert!(close(get(&block, "VEINS_SCALE")[0], 1.2));
    assert!(close(get(&block, "VEINS_WIDTH")[0], 0.012));
    assert!(close(get(&block, "VEINS_HALO")[0], 0.6));
    assert!(close(get(&block, "VEINS_CREEP")[0], 20.0));
    assert!(close(get(&block, "VEINS_FLICKER")[0], 0.85));
    for (name, want) in [("VEINS_GATHER", [0.5, 1.5]), ("VEINS_PULSE", [0.6, 0.5]), ("VEINS_AIR", [0.12, 0.2]), ("MOTES_DEPTH", [6.0, 80.0])] {
        let v = get(&block, name);
        assert!(close(v[0], want[0]) && close(v[1], want[1]), "{name} {v:?}");
    }
    assert!(close(get(&block, "MOTES")[0], 0.7));
    assert!(close3(get(&block, "MOTES_COL"), [0.32, 0.31, 0.3]));
    assert!(close3(get(&block, "MOTES_COL2"), [0.2, 0.2, 0.2]));
    assert!(close(get(&block, "MOTES_SIZE")[0], 0.05));
    assert!(close3(get(&block, "MOTES_DRIFT"), [0.8, 0.3, -0.9]));
    assert!(close(get(&block, "MOTES_SWIRL")[0], 0.7));
    assert!(close(get(&block, "MOTES_GLOW")[0], 0.0));
    assert!(close(get(&block, "MOTES_TWINKLE")[0], 0.2));
    assert!(close(get(&block, "MOTES_GATHER")[0], 0.3));
    assert!(close3(get(&block, "MOTES_TOWARD"), [0.0, 0.0, -1.0]));
}

#[test]
fn veins_and_motes_blend_colours_as_colours_and_numbers_by_the_weight() {
    let mut e = SkyEngine::new();
    ok(&mut e, "sky.profile.a", r#"{"VEINS_COL":[0,0,0],"MOTES_COL":[0,0,0],"MOTES_DRIFT":[0,0,-2]}"#, 0.0);
    ok(&mut e, "sky.profile.b", r#"{"VEINS":2,"VEINS_COL":[1,1,1],"MOTES":1,"MOTES_COL":[1,1,1],"MOTES_DRIFT":[4,0,2],"MOTES_DEPTH":[25,450]}"#, 0.0);
    ok(&mut e, "sky.blend", r#"{"a":"a","b":"b","w":0.5}"#, 0.0);
    let block = packed(&e, 0.0);
    let want = 0.5f32.powf(1.0 / 2.2);
    for name in ["VEINS_COL", "MOTES_COL"] {
        let c = get(&block, name);
        assert!(close3(c, [want; 3]), "{name} {c:?} want {want}");
    }
    assert!(close(get(&block, "VEINS")[0], 1.0), "a profile without veins fades them by the weight");
    assert!(close(get(&block, "MOTES")[0], 0.5), "a profile without motes thins them by the weight");
    assert!(close3(get(&block, "MOTES_DRIFT"), [2.0, 0.0, 0.0]), "a drift blends as plain numbers");
    let depth = get(&block, "MOTES_DEPTH");
    assert!(close(depth[0], 20.0) && close(depth[1], 350.0), "{depth:?}");
}

#[test]
fn veins_and_motes_refuse_values_outside_their_range() {
    let mut e = SkyEngine::new();
    ok(&mut e, "sky.profile.p", r#"{"VEINS":1,"MOTES":0.5}"#, 0.0);
    ok(&mut e, "sky.blend", r#"{"a":"p"}"#, 0.0);
    let before = packed(&e, 0.0);
    for value in [
        r#"{"VEINS":-0.1}"#,
        r#"{"VEINS":4.5}"#,
        r#"{"VEINS_COL":[1,1.5,1]}"#,
        r#"{"VEINS_HOT":[-0.1,0,0]}"#,
        r#"{"VEINS_SCALE":0}"#,
        r#"{"VEINS_SCALE":13}"#,
        r#"{"VEINS_WIDTH":0.001}"#,
        r#"{"VEINS_HALO":5}"#,
        r#"{"VEINS_GATHER":[1,17]}"#,
        r#"{"VEINS_CREEP":101}"#,
        r#"{"VEINS_PULSE":[5,0.5]}"#,
        r#"{"VEINS_FLICKER":1.1}"#,
        r#"{"VEINS_AIR":[0.1,-1]}"#,
        r#"{"MOTES":1.5}"#,
        r#"{"MOTES":-1}"#,
        r#"{"MOTES_COL":[2,0,0]}"#,
        r#"{"MOTES_COL2":[0,0,-0.5]}"#,
        r#"{"MOTES_SIZE":0}"#,
        r#"{"MOTES_SIZE":3}"#,
        r#"{"MOTES_DRIFT":[0,0,31]}"#,
        r#"{"MOTES_SWIRL":2}"#,
        r#"{"MOTES_GLOW":9}"#,
        r#"{"MOTES_TWINKLE":-0.1}"#,
        r#"{"MOTES_DEPTH":[0,100]}"#,
        r#"{"MOTES_DEPTH":[10,6000]}"#,
        r#"{"MOTES_GATHER":9}"#,
        r#"{"MOTES_TOWARD":[0,0,-2]}"#,
    ] {
        let r = refused(&mut e, "sky.profile.p", value);
        assert!(r.contains("outside"), "{value}: {r}");
    }
    assert_eq!(packed(&e, 0.0), before, "a refused profile line changes nothing");
}

#[test]
fn nebula_aurora_and_eclipse_are_off_by_default_and_pack_what_a_profile_sends() {
    let mut e = SkyEngine::new();
    let block = packed(&e, 0.0);
    assert_eq!(get(&block, "NEBULA"), &[0.0], "no nebula unless a profile asks");
    assert_eq!(get(&block, "AURORA"), &[0.0], "no aurora unless a profile asks");
    assert_eq!(get(&block, "ECLIPSE"), &[0.0], "no eclipse unless a profile asks");
    for f in FIELDS.iter() {
        let n = f.name;
        if n.starts_with("NEBULA") && !n.starts_with("NEBULAE_") {
            assert_eq!(f.group, Group::Nebula, "{n} is in the nebula island");
        } else if n.starts_with("AURORA") {
            assert_eq!(f.group, Group::Aurora, "{n} is in the aurora island");
        } else if n.starts_with("ECLIPSE")
            && !["ECLIPSE_MOONLIGHT_HDR", "ECLIPSE_UMBRA_SOFT", "ECLIPSE_COPPER", "ECLIPSE_COPPER_RAMP", "ECLIPSE_PENUMBRA_DIM"].contains(&n)
        {
            assert_eq!(f.group, Group::Eclipse, "{n} is in the eclipse island");
        }
    }
    ok(
        &mut e,
        "sky.profile.cosmos",
        r#"{"NEBULA":1.2,"NEBULA_COL":[0.75,0.6,0.95],"NEBULA_COL2":[0.35,0.75,0.8],"NEBULA_SCALE":2,"NEBULA_SHAPE":[0.7,0.6],"NEBULA_DUST":0.5,"NEBULA_BAND":25,"NEBULA_BAND_AXIS":[0,0.6,0.8],"NEBULA_DRIFT":1,"NEBULA_DAY":0.3,"NEBULA_STARS":2,"AURORA":1.5,"AURORA_COL":[0.2,1,0.5],"AURORA_COL2":[0.6,0.3,1],"AURORA_TOWARD":[350,70],"AURORA_HEIGHT":[8,50],"AURORA_RAYS":2,"AURORA_FOLD":[4,8],"AURORA_SPEED":1.5,"AURORA_DAY":0.1,"ECLIPSE":1,"ECLIPSE_COL":[0.02,0.01,0],"ECLIPSE_CORONA_COL":[0.9,0.92,1],"ECLIPSE_CORONA":[4,2],"ECLIPSE_STREAMERS":9,"ECLIPSE_RAGGED":0.7,"ECLIPSE_SHIMMER":0.4,"ECLIPSE_BEAD":1,"ECLIPSE_DIM":0.9}"#,
        0.0,
    );
    ok(&mut e, "sky.blend", r#"{"a":"cosmos"}"#, 0.0);
    let block = packed(&e, 0.0);
    for (name, want) in [
        ("NEBULA", 1.2),
        ("NEBULA_SCALE", 2.0),
        ("NEBULA_DUST", 0.5),
        ("NEBULA_BAND", 25.0),
        ("NEBULA_DRIFT", 1.0),
        ("NEBULA_DAY", 0.3),
        ("NEBULA_STARS", 2.0),
        ("AURORA", 1.5),
        ("AURORA_RAYS", 2.0),
        ("AURORA_SPEED", 1.5),
        ("AURORA_DAY", 0.1),
        ("ECLIPSE", 1.0),
        ("ECLIPSE_STREAMERS", 9.0),
        ("ECLIPSE_RAGGED", 0.7),
        ("ECLIPSE_SHIMMER", 0.4),
        ("ECLIPSE_BEAD", 1.0),
        ("ECLIPSE_DIM", 0.9),
    ] {
        let v = get(&block, name)[0];
        assert!(close(v, want), "{name} {v} want {want}");
    }
    for (name, want) in [
        ("NEBULA_COL", [0.75, 0.6, 0.95]),
        ("NEBULA_COL2", [0.35, 0.75, 0.8]),
        ("NEBULA_BAND_AXIS", [0.0, 0.6, 0.8]),
        ("AURORA_COL", [0.2, 1.0, 0.5]),
        ("AURORA_COL2", [0.6, 0.3, 1.0]),
        ("ECLIPSE_COL", [0.02, 0.01, 0.0]),
        ("ECLIPSE_CORONA_COL", [0.9, 0.92, 1.0]),
    ] {
        let v = get(&block, name);
        assert!(close3(v, want), "{name} {v:?} want {want:?}");
    }
    for (name, want) in [
        ("NEBULA_SHAPE", [0.7, 0.6]),
        ("AURORA_TOWARD", [350.0, 70.0]),
        ("AURORA_HEIGHT", [8.0, 50.0]),
        ("AURORA_FOLD", [4.0, 8.0]),
        ("ECLIPSE_CORONA", [4.0, 2.0]),
    ] {
        let v = get(&block, name);
        assert!(close(v[0], want[0]) && close(v[1], want[1]), "{name} {v:?} want {want:?}");
    }
}

/// The bodies and nebulae a sky may add, each a feature of its own in a group of several.
const SEVERAL: [&str; 18] = [
    "HAIRSTAR",
    "GALLEON", "COLORSPRAY", "SUN2", "SUN3", "SUN4", "MOON2", "MOON3", "MOON4", "ANADIA", "COLIAR", "TORIL", "KARPRI",
    "CHANDOS", "GLYTH", "GARDEN", "HCATHA", "STRAYS",
];

#[test]
fn every_extra_body_is_off_by_default_and_owns_its_fields() {
    let block = packed(&SkyEngine::new(), 0.0);
    for name in SEVERAL {
        assert_eq!(get(&block, name), &[0.0], "no {name} unless a profile asks");
        let own = field(name).unwrap().offset;
        let mine = alloc::format!("{name}_");
        let mut n = 0;
        for f in FIELDS.iter().filter(|f| f.name == name || f.name.starts_with(&mine)) {
            assert_eq!(f.amount, Some(own), "{} fades with {name}", f.name);
            assert!(matches!(f.group, Group::Nebulae | Group::Suns | Group::Moons | Group::Planets | Group::Strays), "{}", f.name);
            n += 1;
        }
        assert!(n >= 4, "{name} has a place, a size and colours: {n}");
    }
    // nothing else names an amount: what is left of those groups is what their members share
    let amounts: Vec<usize> = SEVERAL.iter().map(|n| field(n).unwrap().offset).collect();
    for f in FIELDS.iter() {
        assert!(f.amount.is_none_or(|i| amounts.contains(&i)), "{}", f.name);
    }
    for shared in ["PLANETS_LIGHT", "PLANETS_SPIN", "PLANETS_DAY", "NEBULAE_TURN"] {
        assert_eq!(field(shared).unwrap().amount, None, "{shared}");
    }
}

#[test]
fn a_body_only_one_profile_has_fades_where_it_stands() {
    let mut e = SkyEngine::new();
    ok(&mut e, "sky.profile.a", r#"{"SUN2":1,"SUN2_SIZE":4,"TORIL":1,"TORIL_PLACE":[90,10]}"#, 0.0);
    ok(&mut e, "sky.profile.b", r#"{"KARPRI":2,"KARPRI_PLACE":[10,60],"KARPRI_SIZE":30,"TORIL":1,"TORIL_PLACE":[110,30]}"#, 0.0);
    ok(&mut e, "sky.blend", r#"{"a":"a","b":"b","w":0.25}"#, 0.0);
    let block = packed(&e, 0.0);
    assert!(close(get(&block, "KARPRI")[0], 0.5) && close(get(&block, "SUN2")[0], 0.75), "the amounts fade by the weight");
    assert_eq!(get(&block, "KARPRI_PLACE"), &[10.0, 60.0], "coming in where the profile that has it puts it");
    assert_eq!(get(&block, "KARPRI_SIZE"), &[30.0]);
    assert_eq!(get(&block, "SUN2_SIZE"), &[4.0], "and going out where it was");
    let at = get(&block, "TORIL_PLACE");
    assert!(close(at[0], 95.0) && close(at[1], 15.0), "a body both have moves between its places: {at:?}");
}

#[test]
fn nebula_aurora_and_eclipse_blend_colours_as_colours_and_numbers_by_the_weight() {
    let mut e = SkyEngine::new();
    ok(&mut e, "sky.profile.a", r#"{"NEBULA_COL":[0,0,0],"AURORA_COL":[0,0,0],"ECLIPSE_CORONA_COL":[0,0,0],"AURORA_HEIGHT":[10,40]}"#, 0.0);
    ok(
        &mut e,
        "sky.profile.b",
        r#"{"NEBULA":2,"NEBULA_COL":[1,1,1],"AURORA":1,"AURORA_COL":[1,1,1],"AURORA_HEIGHT":[20,80],"ECLIPSE":1,"ECLIPSE_CORONA_COL":[1,1,1],"ECLIPSE_STREAMERS":13}"#,
        0.0,
    );
    ok(&mut e, "sky.blend", r#"{"a":"a","b":"b","w":0.5}"#, 0.0);
    let block = packed(&e, 0.0);
    let want = 0.5f32.powf(1.0 / 2.2);
    for name in ["NEBULA_COL", "AURORA_COL", "ECLIPSE_CORONA_COL"] {
        let c = get(&block, name);
        assert!(close3(c, [want; 3]), "{name} {c:?} want {want}");
    }
    assert!(close(get(&block, "NEBULA")[0], 1.0), "a profile without a nebula fades it by the weight");
    assert!(close(get(&block, "AURORA")[0], 0.5), "a profile without an aurora fades it by the weight");
    assert!(close(get(&block, "ECLIPSE")[0], 0.5), "an eclipse blends to a partial one");
    assert!(close(get(&block, "ECLIPSE_STREAMERS")[0], 10.0), "a count blends as a plain number");
    let h = get(&block, "AURORA_HEIGHT");
    assert!(close(h[0], 15.0) && close(h[1], 60.0), "{h:?}");
}

#[test]
fn nebula_aurora_and_eclipse_refuse_values_outside_their_range() {
    let mut e = SkyEngine::new();
    ok(&mut e, "sky.profile.p", r#"{"NEBULA":1,"AURORA":1,"ECLIPSE":0.5}"#, 0.0);
    ok(&mut e, "sky.blend", r#"{"a":"p"}"#, 0.0);
    let before = packed(&e, 0.0);
    for value in [
        r#"{"NEBULA":-0.1}"#,
        r#"{"NEBULA":4.5}"#,
        r#"{"NEBULA_COL":[1,1.5,1]}"#,
        r#"{"NEBULA_COL2":[-0.1,0,0]}"#,
        r#"{"NEBULA_SCALE":0.1}"#,
        r#"{"NEBULA_SCALE":9}"#,
        r#"{"NEBULA_SHAPE":[0.5,1.2]}"#,
        r#"{"NEBULA_DUST":2}"#,
        r#"{"NEBULA_BAND":91}"#,
        r#"{"NEBULA_BAND_AXIS":[0,2,0]}"#,
        r#"{"NEBULA_DRIFT":5}"#,
        r#"{"NEBULA_DAY":-1}"#,
        r#"{"NEBULA_STARS":5}"#,
        r#"{"AURORA":-1}"#,
        r#"{"AURORA":5}"#,
        r#"{"AURORA_COL":[2,0,0]}"#,
        r#"{"AURORA_COL2":[0,0,-0.5]}"#,
        r#"{"AURORA_TOWARD":[400,90]}"#,
        r#"{"AURORA_HEIGHT":[10,90]}"#,
        r#"{"AURORA_HEIGHT":[-5,40]}"#,
        r#"{"AURORA_RAYS":0.1}"#,
        r#"{"AURORA_RAYS":9}"#,
        r#"{"AURORA_FOLD":[25,6]}"#,
        r#"{"AURORA_SPEED":5}"#,
        r#"{"AURORA_DAY":1.5}"#,
        r#"{"ECLIPSE":1.1}"#,
        r#"{"ECLIPSE":-0.1}"#,
        r#"{"ECLIPSE_COL":[0,0,1.1]}"#,
        r#"{"ECLIPSE_CORONA_COL":[0,-1,0]}"#,
        r#"{"ECLIPSE_CORONA":[13,1]}"#,
        r#"{"ECLIPSE_STREAMERS":33}"#,
        r#"{"ECLIPSE_RAGGED":2}"#,
        r#"{"ECLIPSE_SHIMMER":-0.5}"#,
        r#"{"ECLIPSE_BEAD":5}"#,
        r#"{"ECLIPSE_DIM":1.5}"#,
    ] {
        let r = refused(&mut e, "sky.profile.p", value);
        assert!(r.contains("outside"), "{value}: {r}");
    }
    assert_eq!(packed(&e, 0.0), before, "a refused profile line changes nothing");
}

#[test]
fn picks_switch_whole_at_half() {
    let mut e = SkyEngine::new();
    ok(&mut e, "sky.profile.a", r#"{"LENS_GHOST_POS":[1,2,3,4,5,6,7,8]}"#, 0.0);
    ok(&mut e, "sky.profile.b", r#"{"LENS_GHOST_POS":[9,9]}"#, 0.0);
    ok(&mut e, "sky.blend", r#"{"a":"a","b":"b","w":0.49}"#, 0.0);
    assert_eq!(get(&packed(&e, 0.0), "LENS_GHOST_POS"), &[1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0]);
    ok(&mut e, "sky.blend", r#"{"a":"a","b":"b","w":0.5}"#, 0.0);
    let mut want = field("LENS_GHOST_POS").unwrap().defaults.to_vec();
    want[0] = 9.0;
    want[1] = 9.0;
    assert_eq!(get(&packed(&e, 0.0), "LENS_GHOST_POS"), &want[..], "a short array keeps the defaults past its end");
}

#[test]
fn a_layer_only_one_profile_has_fades_in_while_its_values_come_whole() {
    let mut e = SkyEngine::new();
    // COVER_CLOSE_START is a clouds-layer value; only "wet" has the clouds layer ("dry" switches its own off)
    assert_eq!(field("COVER_CLOSE_START").unwrap().group, Group::Clouds);
    ok(&mut e, "sky.profile.dry", r#"{"COVER_CLOSE_START":0.1,"CLOUDS":0}"#, 0.0);
    ok(&mut e, "sky.profile.wet", r#"{"COVER_CLOSE_START":0.5,"CLOUDS":1}"#, 0.0);
    ok(&mut e, "sky.blend", r#"{"a":"dry","b":"wet","w":0.3}"#, 0.0);
    let b = packed(&e, 0.0);
    assert!(close(get(&b, "CLOUDS")[0], 0.3), "the switch fades by the weight");
    assert_eq!(get(&b, "COVER_CLOSE_START"), &[0.5], "the values come whole from the profile with the layer");
    ok(&mut e, "sky.blend", r#"{"a":"wet","b":"dry","w":0.3}"#, 0.0);
    let b = packed(&e, 0.0);
    assert!(close(get(&b, "CLOUDS")[0], 0.7));
    assert_eq!(get(&b, "COVER_CLOSE_START"), &[0.5]);
    // both have it: plain lerp
    ok(&mut e, "sky.profile.dry", r#"{"COVER_CLOSE_START":0.1,"CLOUDS":1}"#, 0.0);
    assert!(close(get(&packed(&e, 0.0), "COVER_CLOSE_START")[0], 0.5 + (0.1 - 0.5) * 0.3));
    // a global value is untouched by the layer rule
    ok(&mut e, "sky.profile.dry", r#"{"CLOUD_SHAPE_KM":0,"CLOUDS":0}"#, 0.0);
    ok(&mut e, "sky.profile.wet", r#"{"CLOUD_SHAPE_KM":10,"CLOUDS":1}"#, 0.0);
    ok(&mut e, "sky.blend", r#"{"a":"dry","b":"wet","w":0.3}"#, 0.0);
    assert!(close(get(&packed(&e, 0.0), "CLOUD_SHAPE_KM")[0], 3.0));
}

#[test]
fn a_blend_naming_a_missing_profile_draws_the_defaults_on_that_side() {
    let mut e = SkyEngine::new();
    ok(&mut e, "sky.blend", r#"{"a":"ghost","b":"ghost","w":0.5}"#, 0.0);
    assert_eq!(packed(&e, 0.0), packed(&SkyEngine::new(), 0.0));
    assert!(e.status(0.0).contains("missing"));
    ok(&mut e, "sky.profile.real", r#"{"CLOUD_SHAPE_KM":10}"#, 0.0);
    ok(&mut e, "sky.blend", r#"{"a":"ghost","b":"real","w":0.5}"#, 0.0);
    assert!(close(get(&packed(&e, 0.0), "CLOUD_SHAPE_KM")[0], (6.0 + 10.0) / 2.0));
}

#[test]
fn profiles_are_replaced_removed_and_capped() {
    let mut e = SkyEngine::new();
    ok(&mut e, "sky.profile.p", r#"{"CLOUD_SHAPE_KM":10,"CLOUD_MAX_KM":1}"#, 0.0);
    ok(&mut e, "sky.profile.p", r#"{"CLOUD_SHAPE_KM":11}"#, 0.0);
    ok(&mut e, "sky.blend", r#"{"a":"p"}"#, 0.0);
    let b = packed(&e, 0.0);
    assert_eq!(get(&b, "CLOUD_SHAPE_KM"), &[11.0]);
    assert_eq!(get(&b, "CLOUD_MAX_KM"), &[72.0], "a profile line is the whole profile");
    ok(&mut e, "sky.profile.p", "", 0.0);
    assert_eq!(get(&packed(&e, 0.0), "CLOUD_SHAPE_KM"), &[6.0]);
    for i in 0..MAX_PROFILES {
        ok(&mut e, &alloc::format!("sky.profile.p{i}"), "{}", 0.0);
    }
    assert!(refused(&mut e, "sky.profile.extra", "{}").contains("16 profiles"));
    ok(&mut e, "sky.profile.p3", r#"{"CLOUD_SHAPE_KM":1}"#, 0.0);
    e.release("sky.profile.p1");
    // p1, p10..p15 released; p0, p2..p9 stay
    assert!(e.status(0.0).contains("9 profile(s)"), "{}", e.status(0.0));
    e.release("sky.profile.");
    assert!(e.status(0.0).contains("0 profile(s)"));
}

#[test]
fn the_clock_runs_from_its_arrival() {
    let mut e = SkyEngine::new();
    // the sun points east and turns a quarter about up per game hour; the clock runs an hour per real second
    ok(&mut e, "sky.clock", r#"{"hour":6,"rate":1}"#, 100.0);
    ok(&mut e, "sky.sun", r#"{"dir":[2,0,0],"axis":[0,0,1],"rate":1.5707963267948966}"#, 100.0);
    assert!(close3(get(&packed(&e, 100.0), "SKY_SUN_DIR"), [1.0, 0.0, 0.0]), "unit, and still at its own hour");
    assert!(close3(get(&packed(&e, 101.0), "SKY_SUN_DIR"), [0.0, 1.0, 0.0]), "right-handed: east turns north");
    assert!(close3(get(&packed(&e, 102.0), "SKY_SUN_DIR"), [-1.0, 0.0, 0.0]));
    assert!(e.status(101.0).contains("clock 7.00h"), "{}", e.status(101.0));
}

#[test]
fn rate_zero_holds_the_clock_and_at_pins_the_turn() {
    let mut e = SkyEngine::new();
    ok(&mut e, "sky.clock", r#"{"hour":6}"#, 0.0);
    ok(&mut e, "sky.sun", r#"{"dir":[1,0,0],"axis":[0,0,1],"rate":1.5707963267948966,"at":5}"#, 0.0);
    // the clock holds at 6, one hour past "at": a quarter turn, at every time
    for now in [0.0, 10.0, 5000.0] {
        assert!(close3(get(&packed(&e, now), "SKY_SUN_DIR"), [0.0, 1.0, 0.0]), "at {now}");
    }
}

#[test]
fn rodrigues_turns_about_a_tilted_axis() {
    let mut e = SkyEngine::new();
    ok(&mut e, "sky.clock", r#"{"hour":0,"rate":1}"#, 0.0);
    // a third of a turn about (1,1,1) cycles x -> y -> z
    ok(&mut e, "sky.sun", r#"{"dir":[1,0,0],"axis":[1,1,1],"rate":2.0943951023931953,"at":0}"#, 0.0);
    assert!(close3(get(&packed(&e, 1.0), "SKY_SUN_DIR"), [0.0, 1.0, 0.0]));
    assert!(close3(get(&packed(&e, 2.0), "SKY_SUN_DIR"), [0.0, 0.0, 1.0]));
    // a negative rate turns the other way, and a huge angle stays precise
    ok(&mut e, "sky.sun", r#"{"dir":[1,0,0],"axis":[0,0,1],"rate":-1.5707963267948966,"at":0}"#, 0.0);
    assert!(close3(get(&packed(&e, 1.0), "SKY_SUN_DIR"), [0.0, -1.0, 0.0]));
    assert!(close3(get(&packed(&e, 4.0e6 + 1.0), "SKY_SUN_DIR"), [0.0, -1.0, 0.0]));
}

#[test]
fn a_moon_line_without_a_phase_draws_her_full_and_a_negative_one_none() {
    let mut e = SkyEngine::new();
    ok(&mut e, "sky.moon", r#"{"dir":[0,0,1]}"#, 0.0);
    let b = packed(&e, 0.0);
    assert_eq!(get(&b, "SKY_MOON_PHASE"), &[0.5]);
    assert!(close3(get(&b, "SKY_MOON_DIR"), [0.0, 0.0, 1.0]));
    assert!(close3(get(&b, "SKY_MOON_LIT"), [0.0, 0.0, -1.0]), "no phase given: lit full, from behind the viewer");
    assert!(e.status(0.0).contains("moon phase 0.50;"), "{}", e.status(0.0));
    ok(&mut e, "sky.moon", r#"{"dir":[0,1,1],"phase":0.5}"#, 0.0);
    let b = packed(&e, 0.0);
    assert_eq!(get(&b, "SKY_MOON_PHASE"), &[0.5]);
    let h = core::f32::consts::FRAC_1_SQRT_2;
    assert!(close3(get(&b, "SKY_MOON_DIR"), [0.0, h, h]));
    ok(&mut e, "sky.moon", r#"{"dir":[0,1,1],"phase":-0.2}"#, 0.0);
    assert_eq!(get(&packed(&e, 0.0), "SKY_MOON_PHASE"), &[-1.0]);
    assert!(e.status(0.0).contains("moon off;"), "{}", e.status(0.0));
    assert!(refused(&mut e, "sky.moon", r#"{"dir":[0,1,1],"phase":1.5}"#).contains("phase"));
    ok(&mut e, "sky.moon", "", 0.0);
    assert_eq!(get(&packed(&e, 0.0), "SKY_MOON_DIR"), field("SKY_MOON_DIR").unwrap().defaults);
}

#[test]
fn the_star_frame_turns_and_wraps() {
    let mut e = SkyEngine::new();
    ok(&mut e, "sky.clock", r#"{"hour":0,"rate":1}"#, 0.0);
    ok(&mut e, "sky.stars", r#"{"axis":[0,0,2],"angle":6,"rate":0.5}"#, 0.0);
    let b = packed(&e, 1.0);
    assert!(close3(get(&b, "SKY_STAR_AXIS"), [0.0, 0.0, 1.0]));
    let want = (6.5 - core::f64::consts::TAU) as f32;
    assert!(close(get(&b, "SKY_STAR_ANGLE")[0], want));
}

#[test]
fn weather_eases_over_its_fade() {
    let mut e = SkyEngine::new();
    ok(&mut e, "sky.weather", r#"{"cover":1,"storm":0.5,"tint":[0.5,0.5,1],"fade":10}"#, 100.0);
    let at = |e: &SkyEngine, t: f64| {
        let b = packed(e, t);
        (get(&b, "SKY_COVER")[0], get(&b, "SKY_STORM")[0], get(&b, "SKY_CLOUD_TINT").to_vec())
    };
    assert_eq!(at(&e, 100.0), (0.0, 0.0, vec![1.0, 1.0, 1.0]));
    let (c, s, t) = at(&e, 105.0);
    assert!(close(c, 0.5) && close(s, 0.25) && close3(&t, [0.75, 0.75, 1.0]), "smoothstep's middle is half");
    assert!(at(&e, 102.0).0 < 0.2, "eased, not linear");
    assert_eq!(at(&e, 110.0), (1.0, 0.5, vec![0.5, 0.5, 1.0]));
    // a line that names only cover keeps the other targets, and starts from where the sky is now
    ok(&mut e, "sky.weather", r#"{"cover":0.2}"#, 200.0);
    assert_eq!(at(&e, 200.0), (0.2, 0.5, vec![0.5, 0.5, 1.0]));
    ok(&mut e, "sky.weather", r#"{"cover":1,"fade":4}"#, 300.0);
    ok(&mut e, "sky.weather", r#"{"cover":0,"fade":4}"#, 302.0);
    let (c, ..) = at(&e, 302.0);
    assert!(close(c, 0.6), "a new fade starts from the eased value, not the old target: {c}");
    assert!(refused(&mut e, "sky.weather", r#"{"cover":1.5}"#).contains("outside"));
    assert!(refused(&mut e, "sky.weather", r#"{"tint":[1,-1,1]}"#).contains("negative"));
    assert!(refused(&mut e, "sky.weather", r#"{"fade":-1}"#).contains("below"));
}

#[test]
fn a_flash_decays_and_ends() {
    let mut e = SkyEngine::new();
    ok(&mut e, "sky.flash", r#"{"power":2,"azimuth":1.5,"seconds":1}"#, 50.0);
    let p = |t: f64| get(&packed(&e, t), "SKY_FLASH_POWER")[0];
    assert_eq!(p(50.0), 2.0);
    assert!(close(p(50.5), 0.5));
    assert_eq!(p(51.0), 0.0);
    assert_eq!(p(49.0), 0.0);
    assert_eq!(get(&packed(&e, 50.0), "SKY_FLASH_AZIMUTH"), &[1.5]);
    assert!(refused(&mut e, "sky.flash", r#"{"azimuth":1}"#).contains("power is missing"));
    assert!(refused(&mut e, "sky.flash", r#"{"power":1,"seconds":0}"#).contains("above 0"));
}

#[test]
fn a_comet_runs_its_course() {
    let mut e = SkyEngine::new();
    // already under way: began 5 s before it arrived, runs 10 s
    ok(&mut e, "sky.comet", r#"{"seed":7,"brightness":0.8,"start":-5,"seconds":10}"#, 100.0);
    let c = |e: &SkyEngine, t: f64| get(&packed(e, t), "SKY_COMET").to_vec();
    assert_eq!(c(&e, 100.0), vec![1.0, 0.5, 7.0, 0.8]);
    assert_eq!(c(&e, 105.0), vec![1.0, 1.0, 7.0, 0.8]);
    assert_eq!(c(&e, 106.0)[0], 0.0);
    assert!(e.status(106.0).contains("comet idle"));
    ok(&mut e, "sky.comet", r#"{"seed":1,"start":10,"seconds":10}"#, 0.0);
    assert_eq!(c(&e, 5.0), vec![0.0, 0.0, 1.0, 1.0], "not yet begun");
    ok(&mut e, "sky.comet", "", 0.0);
    assert_eq!(c(&e, 15.0), vec![0.0; 4]);
    assert!(refused(&mut e, "sky.comet", r#"{"seed":1}"#).contains("seconds is missing"));
}

#[test]
fn the_tears_show_by_default_and_a_line_reseeds_or_hides_them() {
    let mut e = SkyEngine::new();
    let tears = |e: &SkyEngine| get(&packed(e, 0.0), "SKY_TEARS").to_vec();
    assert_eq!(tears(&e), [1.0, 0.0], "on, seed 0, with no line");
    assert!(e.status(0.0).contains("tears on seed 0 (default);"), "{}", e.status(0.0));
    ok(&mut e, "sky.tears", r#"{"seed":42}"#, 0.0);
    assert_eq!(tears(&e), [1.0, 42.0], "a seed alone still means on");
    assert!(e.status(0.0).contains("tears on seed 42;"), "{}", e.status(0.0));
    ok(&mut e, "sky.tears", r#"{"on":false,"seed":3}"#, 0.0);
    assert_eq!(tears(&e), [0.0, 3.0]);
    assert!(e.status(0.0).contains("tears off;"), "{}", e.status(0.0));
    ok(&mut e, "sky.tears", r#"{"on":false}"#, 0.0);
    assert_eq!(tears(&e), [0.0, 0.0]);
    ok(&mut e, "sky.tears", "{}", 0.0);
    assert_eq!(tears(&e), [1.0, 0.0], "every field has its default");
    ok(&mut e, "sky.tears", r#"{"on":false}"#, 0.0);
    ok(&mut e, "sky.tears", " ", 0.0);
    assert_eq!(tears(&e), [1.0, 0.0], "released: back to the default");
}

#[test]
fn refusals_name_what_is_wrong_and_change_nothing() {
    let mut e = SkyEngine::new();
    ok(&mut e, "sky.profile.p", r#"{"CLOUD_SHAPE_KM":10}"#, 0.0);
    ok(&mut e, "sky.blend", r#"{"a":"p"}"#, 0.0);
    let before = packed(&e, 0.0);
    let cases: &[(&str, &str, &str)] = &[
        ("sky.fog", "{}", "unknown key"),
        ("sky", "{}", "unknown key"),
        ("map.time", "1", "unknown key"),
        ("sky.sun", r#"{"dir":[1,0,0],"spin":1}"#, "unknown field spin"),
        ("sky.sun", "not json", "not valid JSON"),
        ("sky.sun", "[1,2,3]", "not a JSON object"),
        ("sky.sun", r#"{"rate":"fast"}"#, "not a finite number"),
        ("sky.stars", r#"{"axis":[0,0,0]}"#, "no direction"),
        ("sky.scene", r#"{"sun":[0,91]}"#, "outside -90..90"),
        ("sky.scene", r#"{"moon":[0,-90.5]}"#, "outside -90..90"),
        ("sky.scene", r#"{"sun":[0]}"#, "[azimuth, elevation]"),
        ("sky.scene", r#"{"sun":[0,1,2]}"#, "[azimuth, elevation]"),
        ("sky.scene", r#"{"sun":[0,"up"]}"#, "[azimuth, elevation]"),
        ("sky.scene", r#"{"sun":[0,1e999]}"#, "[azimuth, elevation]"),
        ("sky.scene", r#"{"sun":180}"#, "[azimuth, elevation]"),
        ("sky.scene", r#"{"phase":1.5}"#, "past 1"),
        ("sky.scene", r#"{"stars":"a lot"}"#, "not a finite number"),
        ("sky.scene", r#"{"cover":-0.1}"#, "outside"),
        ("sky.scene", r#"{"storm":2}"#, "outside"),
        ("sky.scene", r#"{"tint":[1,1]}"#, "array of 3"),
        ("sky.scene", r#"{"tint":[1,-1,1]}"#, "negative"),
        ("sky.scene", r#"{"fade":10}"#, "unknown field fade"),
        ("sky.scene", r#"{"cover":1,"cover":0}"#, "given twice"),
        ("sky.scene", "[]", "not a JSON object"),
        ("sky.sun", r#"{"dir":[0,0,0]}"#, "no direction"),
        ("sky.sun", r#"{"dir":[1,0]}"#, "array of 3"),
        ("sky.sun", r#"{"dir":[1,0,"x"]}"#, "array of 3"),
        ("sky.sun", r#"{"dir":[1,0,0],"axis":[0,0,0]}"#, "no direction"),
        ("sky.sun", r#"{"dir":[1,0,0],"dir":[0,1,0]}"#, "given twice"),
        ("sky.clock", r#"{"rate":1}"#, "hour is missing"),
        ("sky.clock", r#"{"hour":"noon"}"#, "not a finite number"),
        ("sky.clock", r#"{"hour":1e999}"#, "not a finite number"),
        ("sky.blend", r#"{"b":"p"}"#, "a is missing"),
        ("sky.blend", r#"{"a":"P"}"#, "not a profile id"),
        ("sky.blend", r#"{"a":"p","w":2}"#, "outside"),
        ("sky.tears", r#"{"on":"no"}"#, "true or false"),
        ("sky.tears", r#"{"on":true,"seed":"x"}"#, "not a finite number"),
        ("sky.tears", r#"{"count":3}"#, "unknown field count"),
        ("sky.profile.Bad", "{}", "profile id"),
        ("sky.profile.", "{}", "profile id"),
        ("sky.profile.p", r#"{"NOPE":1}"#, "unknown field NOPE"),
        ("sky.profile.p", r#"{"kind":1}"#, "unknown field kind"),
        ("sky.profile.p", r#"{"SKY_COVER":1}"#, "engine's to write"),
        ("sky.profile.p", r#"{"CLOUD_SHAPE_KM":[1]}"#, "takes a number"),
        ("sky.profile.p", r#"{"CLOUD_SHAPE_KM":"1"}"#, "takes a number"),
        ("sky.profile.p", r#"{"SUN_LIMB":3}"#, "array of 2"),
        ("sky.profile.p", r#"{"SUN_LIMB":[1,2,3]}"#, "array of 2"),
        ("sky.profile.p", r#"{"LENS_GHOST_POS":[]}"#, "1..8"),
        ("sky.profile.p", r#"{"CLOUDS":2}"#, "outside"),
        ("sky.profile.p", r#"{"HORIZON_HEIGHT":46}"#, "outside"),
        ("sky.profile.p", r#"{"CLOUD_SHAPE_KM":1e39}"#, "too large"),
        ("sky.profile.p", r#"{"CLOUD_SHAPE_KM":1,"CLOUD_SHAPE_KM":2}"#, "given twice"),
    ];
    for (key, value, why) in cases {
        let r = refused(&mut e, key, value);
        assert!(r.contains(why), "{key}={value}: '{r}' lacks '{why}'");
        assert_eq!(packed(&e, 0.0), before, "{key}={value} changed the block");
    }
    assert!(e.apply("sky.sun", r#"{"dir":[1,0,0]}"#, f64::NAN).is_err());
}

#[test]
fn clear_returns_to_new() {
    let mut e = SkyEngine::new();
    ok(&mut e, "sky.driver", "server", 0.0);
    ok(&mut e, "sky.profile.p", r#"{"CLOUD_SHAPE_KM":10}"#, 0.0);
    ok(&mut e, "sky.blend", r#"{"a":"p"}"#, 0.0);
    ok(&mut e, "sky.clock", r#"{"hour":3,"rate":2}"#, 0.0);
    ok(&mut e, "sky.sun", r#"{"dir":[1,0,0],"rate":1}"#, 0.0);
    ok(&mut e, "sky.moon", r#"{"dir":[1,0,0],"phase":0.3}"#, 0.0);
    ok(&mut e, "sky.stars", r#"{"angle":1}"#, 0.0);
    ok(&mut e, "sky.weather", r#"{"cover":1}"#, 0.0);
    ok(&mut e, "sky.flash", r#"{"power":1}"#, 0.0);
    ok(&mut e, "sky.tears", r#"{"seed":1}"#, 0.0);
    ok(&mut e, "sky.comet", r#"{"seed":1,"seconds":5}"#, 0.0);
    assert_ne!(packed(&e, 0.1), packed(&SkyEngine::new(), 0.1));
    e.clear();
    assert!(!e.driver_on());
    assert_eq!(packed(&e, 0.1), packed(&SkyEngine::new(), 0.1));
    assert_eq!(e.status(0.1), SkyEngine::new().status(0.1));
}

#[test]
fn release_takes_only_the_keys_under_its_prefix() {
    let mut e = SkyEngine::new();
    ok(&mut e, "sky.sun", r#"{"dir":[1,0,0]}"#, 0.0);
    ok(&mut e, "sky.stars", r#"{"angle":1}"#, 0.0);
    e.release("sky.su");
    let b = packed(&e, 0.0);
    assert_eq!(get(&b, "SKY_SUN_DIR"), field("SKY_SUN_DIR").unwrap().defaults);
    assert_eq!(get(&b, "SKY_STAR_ANGLE"), &[1.0]);
    e.release("sky.sunrise");
    assert_eq!(get(&packed(&e, 0.0), "SKY_STAR_ANGLE"), &[1.0], "a prefix longer than the key takes nothing");
}

#[test]
fn status_names_the_driver_and_what_draws() {
    let mut e = SkyEngine::new();
    let s = e.status(0.0);
    assert!(
        s.starts_with("driver none; 0 profile(s); drawn defaults; looks 10 look(s) from CX's cx_skylooks.2da, 0 refused; clock 12.00h"),
        "{s}"
    );
    ok(&mut e, "sky.driver", "server", 0.0);
    ok(&mut e, "sky.profile.a", "{}", 0.0);
    ok(&mut e, "sky.blend", r#"{"a":"a","w":0.5}"#, 0.0);
    let s = e.status(0.0);
    assert!(s.starts_with("driver server; 1 profile(s); drawn a>a w=0.50;"), "{s}");
}

#[test]
fn field_names_ignore_ascii_case_because_chat_lowercases_them() {
    assert!(core::ptr::eq(field("cloud_max_km").unwrap(), field("CLOUD_MAX_KM").unwrap()));
    for f in FIELDS.iter() {
        assert_eq!(FIELDS.iter().filter(|g| g.name.eq_ignore_ascii_case(f.name)).count(), 1, "{} differs only by case", f.name);
    }
}

// ---- The built-in sky: the clock alone drives it ----------------------------------------------------------------

fn at_hour(e: &mut SkyEngine, hour: f64) -> Vec<f32> {
    ok(e, "sky.clock", &alloc::format!("{{\"hour\":{hour}}}"), 0.0);
    packed(e, 0.0)
}

fn noon_sun() -> [f32; 3] {
    let d = field("SKY_SUN_DIR").unwrap().defaults;
    [d[0], d[1], d[2]]
}

/// The shader's star lookup (cx_se_night.glsl's SkyStarFrame): the star-frame direction a sky direction shows.
fn star_frame(block: &[f32], d: &[f32]) -> [f32; 3] {
    let (k, t) = (get(block, "SKY_STAR_AXIS"), get(block, "SKY_STAR_ANGLE")[0]);
    let len = (k[0] * k[0] + k[1] * k[1] + k[2] * k[2]).sqrt();
    let k = [k[0] / len, k[1] / len, k[2] / len];
    let kd = k[0] * d[0] + k[1] * d[1] + k[2] * d[2];
    let x = [k[1] * d[2] - k[2] * d[1], k[2] * d[0] - k[0] * d[2], k[0] * d[1] - k[1] * d[0]];
    let mut out = [0.0; 3];
    for i in 0..3 {
        out[i] = d[i] * t.cos() + x[i] * t.sin() + k[i] * kd * (1.0 - t.cos());
    }
    out
}

#[test]
fn with_no_clock_line_the_clock_holds_at_noon_and_the_sky_is_the_defaults() {
    // what a client that is sent nothing draws: the defaults, at every second, the sun still in the south
    let e = SkyEngine::new();
    assert!(e.status(0.0).contains("clock 12.00h x0;"), "{}", e.status(0.0));
    for now in [0.0, 1234.5, 4.0e6] {
        let b = packed(&e, now);
        for f in FIELDS.iter().filter(|f| !CARRIED.contains(&f.name)) {
            assert_eq!(get(&b, f.name), f.defaults, "{} at {now}", f.name);
        }
    }
    assert_eq!(get(&packed(&e, 0.0), "SKY_SUN_DIR"), &[0.0, -0.5, 0.8660254]);
    assert_eq!(get(&packed(&e, 0.0), "SKY_STAR_ANGLE"), &[0.0]);
}

#[test]
fn the_clock_alone_carries_the_sun_east_to_west() {
    let mut e = SkyEngine::new();
    assert_eq!(get(&at_hour(&mut e, 12.0), "SKY_SUN_DIR"), &noon_sun(), "noon is exactly the old default");
    let morning = at_hour(&mut e, 8.0);
    let s = get(&morning, "SKY_SUN_DIR");
    assert!(s[0] > 0.5 && s[2] > 0.0, "up in the east at 8: {s:?}");
    let s = get(&at_hour(&mut e, 16.0), "SKY_SUN_DIR").to_vec();
    assert!(s[0] < -0.5 && s[2] > 0.0, "up in the west at 16: {s:?}");
    let s = get(&at_hour(&mut e, 0.0), "SKY_SUN_DIR").to_vec();
    assert!(close3(&s, [0.0, 0.5, -0.8660254]), "below the north horizon at midnight: {s:?}");
    for (h, x) in [(6.0, 1.0), (18.0, -1.0)] {
        assert!(close3(get(&at_hour(&mut e, h), "SKY_SUN_DIR"), [x, 0.0, 0.0]), "on the horizon at {h}");
    }
    // a running clock turns it: an hour per real second, a quarter turn in six seconds
    ok(&mut e, "sky.clock", r#"{"hour":12,"rate":1}"#, 100.0);
    assert!(close3(get(&packed(&e, 106.0), "SKY_SUN_DIR"), [-1.0, 0.0, 0.0]));
    assert!(e.status(0.0).contains("sun default"), "{}", e.status(0.0));
}

#[test]
fn the_built_in_moon_rides_full_near_opposite_the_sun_and_clear_of_its_shadow() {
    let mut e = SkyEngine::new();
    let penumbra = get(&packed(&e, 0.0), "SKY_PENUMBRA_RAD")[0] + get(&packed(&e, 0.0), "SKY_MOON_TRUE_RAD")[0];
    for h in [0.0, 5.0, 12.0, 19.5] {
        let b = at_hour(&mut e, h);
        let (s, m) = (get(&b, "SKY_SUN_DIR"), get(&b, "SKY_MOON_DIR"));
        let anti = (-dot(s, m)).clamp(-1.0, 1.0).acos();
        assert!((anti - 5f32.to_radians()).abs() < 1e-4, "5 degrees off the point opposite the sun at {h}: {anti}");
        assert!(anti > penumbra, "out of Toril's shadow at {h}: a full moon on the built-in path is never eclipsed");
        assert_eq!(get(&b, "SKY_MOON_PHASE"), &[0.5]);
        assert!(close3(get(&b, "SKY_MOON_LIT"), [-m[0], -m[1], -m[2]]), "her whole face lit at {h}");
    }
    // at midnight she stands 65 degrees up in the south, where a camera looks for her
    ok(&mut e, "sky.clock", r#"{"hour":0}"#, 0.0);
    let at = e.scene_now(0.0);
    assert!((at.moon[0] - 180.0).abs() < 0.01 && (at.moon[1] - 65.0).abs() < 0.01, "{:?}", at.moon);
}

#[test]
fn the_built_in_stars_turn_with_the_sun() {
    // the star behind the noon sun stays behind the sun all day, through the shader's own lookup
    let mut e = SkyEngine::new();
    for h in [12.0, 13.0, 18.0, 23.0, 3.0] {
        let b = at_hour(&mut e, h);
        let seen = star_frame(&b, get(&b, "SKY_SUN_DIR"));
        assert!(close3(&seen, noon_sun()), "at {h}: {seen:?}");
    }
    assert!(close(get(&at_hour(&mut e, 18.0), "SKY_STAR_ANGLE")[0], core::f32::consts::FRAC_PI_2));
    assert_eq!(get(&at_hour(&mut e, 12.0), "SKY_STAR_AXIS"), field("SKY_STAR_AXIS").unwrap().defaults);
}

// ---- Partial lines -------------------------------------------------------------------------------------------------

#[test]
fn a_body_line_with_no_dir_keeps_the_built_in_path() {
    let mut e = SkyEngine::new();
    // a phase alone draws the moon on the built-in path
    ok(&mut e, "sky.moon", r#"{"phase":0.3}"#, 0.0);
    let b = at_hour(&mut e, 0.0);
    assert_eq!(get(&b, "SKY_MOON_PHASE"), &[0.3]);
    let built_in = at_hour(&mut SkyEngine::new(), 0.0);
    assert_eq!(get(&b, "SKY_MOON_DIR"), get(&built_in, "SKY_MOON_DIR"), "the moon at midnight is on her built-in path");
    assert!(dot(get(&b, "SKY_MOON_DIR"), &noon_sun()) > 0.99, "near where the sun is at noon");
    // the fields given still apply: rate 0 holds the sun at its noon point
    ok(&mut e, "sky.sun", r#"{"rate":0}"#, 0.0);
    assert_eq!(get(&at_hour(&mut e, 7.0), "SKY_SUN_DIR"), &noon_sun());
    // at moves the path: noon's point two hours late
    ok(&mut e, "sky.sun", r#"{"at":14}"#, 0.0);
    assert_eq!(get(&at_hour(&mut e, 14.0), "SKY_SUN_DIR"), &noon_sun());
    // stars: a line with no angle keeps the built-in turn, its fields still applying
    ok(&mut e, "sky.stars", r#"{"rate":0}"#, 0.0);
    assert_eq!(get(&at_hour(&mut e, 18.0), "SKY_STAR_ANGLE"), &[0.0]);
    assert_eq!(get(&packed(&e, 0.0), "SKY_STAR_AXIS"), field("SKY_STAR_AXIS").unwrap().defaults);
}

#[test]
fn a_body_line_with_a_dir_turns_about_the_built_in_pole_by_default() {
    let mut e = SkyEngine::new();
    // the documented example: noon's direction at 12, a turn a day, the default axis: the built-in arc
    ok(&mut e, "sky.sun", r#"{"dir":[0,-0.5,0.866],"rate":0.2617993877991494,"at":12}"#, 0.0);
    let mut built_in = SkyEngine::new();
    for h in [6.0, 9.0, 15.0, 18.0, 0.0] {
        let (a, b) = (at_hour(&mut e, h), at_hour(&mut built_in, h));
        let want = get(&b, "SKY_SUN_DIR");
        assert!(close3(get(&a, "SKY_SUN_DIR"), [want[0], want[1], want[2]]), "at {h}");
    }
    let s = get(&at_hour(&mut e, 18.0), "SKY_SUN_DIR").to_vec();
    assert!(s[0] < -0.99 && s[2].abs() < EPS, "it sets in the west: {s:?}");
    // with a dir, rate is 0 and at is the clock's hour: still wherever it is put
    ok(&mut e, "sky.clock", r#"{"hour":3}"#, 0.0);
    ok(&mut e, "sky.sun", r#"{"dir":[1,0,0]}"#, 0.0);
    assert!(close3(get(&at_hour(&mut e, 9.0), "SKY_SUN_DIR"), [1.0, 0.0, 0.0]));
    // stars given an angle: rate 0, the built-in pole
    ok(&mut e, "sky.stars", r#"{"angle":1}"#, 0.0);
    let b = at_hour(&mut e, 20.0);
    assert_eq!(get(&b, "SKY_STAR_ANGLE"), &[1.0]);
    assert_eq!(get(&b, "SKY_STAR_AXIS"), field("SKY_STAR_AXIS").unwrap().defaults);
}

// ---- sky.scene -----------------------------------------------------------------------------------------------------

fn scene_sun(e: &mut SkyEngine, az: f64, el: f64) -> Vec<f32> {
    ok(e, "sky.scene", &alloc::format!("{{\"sun\":[{az},{el}]}}"), 0.0);
    get(&packed(e, 0.0), "SKY_SUN_DIR").to_vec()
}

#[test]
fn a_scene_place_is_azimuth_from_north_and_elevation() {
    let mut e = SkyEngine::new();
    assert!(close3(&scene_sun(&mut e, 0.0, 0.0), [0.0, 1.0, 0.0]), "north");
    assert!(close3(&scene_sun(&mut e, 90.0, 0.0), [1.0, 0.0, 0.0]), "east");
    assert!(close3(&scene_sun(&mut e, 180.0, 0.0), [0.0, -1.0, 0.0]), "south");
    assert!(close3(&scene_sun(&mut e, 270.0, 0.0), [-1.0, 0.0, 0.0]), "west");
    assert!(close3(&scene_sun(&mut e, -90.0, 0.0), [-1.0, 0.0, 0.0]), "a negative azimuth wraps");
    assert!(close3(&scene_sun(&mut e, 123.0, 90.0), [0.0, 0.0, 1.0]), "straight up");
    assert!(close3(&scene_sun(&mut e, 45.0, -90.0), [0.0, 0.0, -1.0]), "straight down");
    let h = core::f32::consts::FRAC_1_SQRT_2;
    assert!(close3(&scene_sun(&mut e, 180.0, 45.0), [0.0, -h, h]));
}

#[test]
fn a_scene_overrides_the_fine_lines_it_names_until_it_is_dropped() {
    let mut e = SkyEngine::new();
    ok(&mut e, "sky.clock", r#"{"hour":21,"rate":1}"#, 0.0);
    ok(&mut e, "sky.sun", r#"{"dir":[1,0,0]}"#, 0.0);
    ok(&mut e, "sky.moon", r#"{"dir":[0,1,0],"phase":0.25}"#, 0.0);
    ok(&mut e, "sky.stars", r#"{"angle":2}"#, 0.0);
    ok(&mut e, "sky.weather", r#"{"cover":0.3,"storm":0.4,"tint":[1,0.5,0.5]}"#, 0.0);
    let fine = packed(&e, 10.0);
    ok(&mut e, "sky.scene", r#"{"sun":[180,30],"phase":0.75,"stars":90,"cover":1}"#, 0.0);
    let b = packed(&e, 10.0);
    assert!(close3(get(&b, "SKY_SUN_DIR"), [0.0, -0.8660254, 0.5]), "the scene's sun, still while the clock runs");
    assert_eq!(get(&b, "SKY_SUN_DIR"), get(&packed(&e, 5000.0), "SKY_SUN_DIR"));
    assert_eq!(get(&b, "SKY_MOON_DIR"), get(&fine, "SKY_MOON_DIR"), "no moon place: the moon line's");
    assert_eq!(get(&b, "SKY_MOON_PHASE"), &[0.75]);
    assert!(close(get(&b, "SKY_STAR_ANGLE")[0], core::f32::consts::FRAC_PI_2));
    assert_eq!(get(&b, "SKY_STAR_AXIS"), get(&fine, "SKY_STAR_AXIS"));
    assert_eq!(get(&b, "SKY_COVER"), &[1.0], "at once, no fade");
    assert_eq!(get(&b, "SKY_STORM"), get(&fine, "SKY_STORM"), "a field left out is the fine line's");
    assert_eq!(get(&b, "SKY_CLOUD_TINT"), get(&fine, "SKY_CLOUD_TINT"));
    assert!(e.status(10.0).ends_with("scene sun 180/30 phase 0.75 stars 90 cover 1.00"), "{}", e.status(10.0));
    // a new scene line is the whole scene
    ok(&mut e, "sky.scene", r#"{"moon":[90,40],"storm":0,"tint":[1,1,1]}"#, 0.0);
    let b = packed(&e, 10.0);
    assert_eq!(get(&b, "SKY_SUN_DIR"), get(&fine, "SKY_SUN_DIR"));
    assert_eq!(get(&b, "SKY_MOON_PHASE"), &[0.25], "the moon line's phase");
    assert!(close3(get(&b, "SKY_MOON_DIR"), [0.766_044_4, 0.0, 0.642_787_6]));
    assert_eq!((get(&b, "SKY_COVER"), get(&b, "SKY_STORM")), (&[0.3f32][..], &[0.0f32][..]));
    assert_eq!(get(&b, "SKY_CLOUD_TINT"), &[1.0, 1.0, 1.0]);
    // dropped: the fine lines are back, all of them
    ok(&mut e, "sky.scene", "", 0.0);
    assert_eq!(packed(&e, 10.0), fine);
    assert!(e.status(10.0).ends_with("scene none"));
    ok(&mut e, "sky.scene", r#"{"cover":1}"#, 0.0);
    e.release("sky.s");
    assert_eq!(get(&packed(&e, 10.0), "SKY_COVER"), get(&fine, "SKY_COVER"), "a release takes the scene too");
}

#[test]
fn an_empty_scene_changes_nothing() {
    let mut e = SkyEngine::new();
    ok(&mut e, "sky.scene", "{}", 0.0);
    assert_eq!(packed(&e, 3.0), packed(&SkyEngine::new(), 3.0));
}

#[test]
fn a_scene_over_the_built_in_sky_and_a_moon_with_its_phase() {
    let mut e = SkyEngine::new();
    ok(&mut e, "sky.scene", r#"{"sun":[270,-10],"moon":[90,40],"phase":0.5,"stars":30}"#, 0.0);
    let b = at_hour(&mut e, 3.0);
    let s = get(&b, "SKY_SUN_DIR");
    assert!(s[0] < -0.9 && s[2] < 0.0, "west, just below the horizon: {s:?}");
    assert_eq!(get(&b, "SKY_MOON_PHASE"), &[0.5]);
    assert_eq!(get(&b, "SKY_STAR_AXIS"), field("SKY_STAR_AXIS").unwrap().defaults, "the built-in pole");
    assert!(close(get(&b, "SKY_STAR_ANGLE")[0], core::f32::consts::FRAC_PI_6));
    assert_eq!(b, at_hour(&mut e, 15.0), "nothing in it follows the clock");
}

#[test]
fn a_local_scene_overrides_the_servers_scene_and_gives_it_back() {
    let mut s = SkySession::new();
    s.server_apply("sky.scene", r#"{"sun":[90,10],"cover":0.5}"#, 0.0).unwrap();
    s.local_apply("sky.scene", r#"{"sun":[270,10]}"#, 0.0).unwrap();
    let b = packed(s.engine(), 0.0);
    assert!(get(&b, "SKY_SUN_DIR")[0] < -0.9, "the player's sun");
    assert_eq!(get(&b, "SKY_COVER"), &[0.0], "the whole server scene is hidden, as any key is");
    assert!(s.server_apply("sky.scene", r#"{"sun":[0,95]}"#, 0.0).is_err(), "a hidden scene line is still checked");
    s.local_apply("sky.scene", "", 0.0).unwrap();
    let b = packed(s.engine(), 0.0);
    assert!(get(&b, "SKY_SUN_DIR")[0] > 0.9 && get(&b, "SKY_COVER") == [0.5], "the server's scene is back");
}

#[test]
fn the_chat_forms_merge_into_the_local_scene() {
    let mut s = SkySession::new();
    s.local_scene(r#"{"sun":[180,30]}"#, 0.0).unwrap();
    s.local_scene(r#"{"moon":[90,40],"phase":0.5}"#, 1.0).unwrap();
    s.local_scene(r#"{"cover":0.8,"storm":0.2}"#, 2.0).unwrap();
    let st = s.status(0.0);
    assert!(st.contains("scene sun 180/30 moon 90/40 phase 0.50 cover 0.80 storm 0.20;"), "{st}");
    assert_eq!(s.local_keys().collect::<Vec<_>>(), ["sky.scene"]);
    // a field named again is replaced, the rest kept
    s.local_scene(r#"{"sun":[90,5]}"#, 3.0).unwrap();
    assert!(s.status(0.0).contains("scene sun 90/5 moon 90/40 phase 0.50 cover 0.80 storm 0.20;"), "{}", s.status(0.0));
    // refused (a bad value, an unknown field, not an object): nothing changes
    let before = packed(s.engine(), 0.0);
    for (bad, why) in [
        (r#"{"sun":[90,-91]}"#, "outside -90..90"),
        (r#"{"fade":1}"#, "unknown field fade"),
        ("[1]", "not a JSON object"),
        ("{", "not valid JSON"),
    ] {
        let r = s.local_scene(bad, 4.0).unwrap_err();
        assert!(r.contains(why), "{bad}: {r}");
        assert_eq!(packed(s.engine(), 0.0), before, "{bad}");
    }
    // a server line elsewhere and a rebuild keep the scene; /sky clear drops it
    s.server_apply("sky.weather", r#"{"cover":0.1}"#, 5.0).unwrap();
    s.server_clear();
    assert_eq!(get(&packed(s.engine(), 0.0), "SKY_COVER"), &[0.8]);
    s.local_clear();
    assert!(s.status(0.0).contains("scene none"), "{}", s.status(0.0));
}

#[test]
fn a_rebuild_replays_lines_at_their_arrival_so_the_arc_keeps_its_phase() {
    let mut s = SkySession::new();
    s.server_apply("sky.clock", r#"{"hour":6,"rate":1}"#, 100.0).unwrap();
    s.server_apply("sky.moon", r#"{"phase":0.5}"#, 100.0).unwrap();
    let want = packed(s.engine(), 103.0);
    s.local_apply("sky.scene", r#"{"cover":1}"#, 101.0).unwrap();
    s.local_clear();
    assert_eq!(packed(s.engine(), 103.0), want);
}

fn sun_x(s: &SkySession) -> f32 {
    packed(s.engine(), 0.0)[off::SKY_SUN_DIR]
}

#[test]
fn a_local_line_overrides_the_server_until_it_is_cleared() {
    let mut s = SkySession::new();
    s.server_apply("sky.sun", r#"{"dir":[1,0,0]}"#, 0.0).unwrap();
    assert!(close(sun_x(&s), 1.0));
    s.local_apply("SKY.SUN", r#"{"dir":[-1,0,0]}"#, 0.0).unwrap();
    assert!(close(sun_x(&s), -1.0));
    // the server's new line is checked and kept, but the local one still draws
    s.server_apply("sky.sun", r#"{"dir":[0,1,0]}"#, 0.0).unwrap();
    assert!(close(sun_x(&s), -1.0));
    assert!(s.server_apply("sky.sun", r#"{"dir":[0,0,0]}"#, 0.0).is_err(), "a hidden line is still checked");
    // a server release under the local key leaves the local line standing
    s.server_release("sky.sun");
    assert!(close(sun_x(&s), -1.0));
    s.server_apply("sky.sun", r#"{"dir":[0,1,0]}"#, 0.0).unwrap();
    assert!(s.status(0.0).ends_with("local: sky.sun"), "{}", s.status(0.0));
    s.local_clear();
    assert!(close(packed(s.engine(), 0.0)[off::SKY_SUN_DIR + 1], 1.0), "the server's line takes over");
    assert!(s.status(0.0).ends_with("local: none"));
}

#[test]
fn a_policy_clear_drops_the_servers_lines_and_keeps_the_players() {
    let mut s = SkySession::new();
    s.server_apply("sky.driver", "server", 0.0).unwrap();
    s.server_apply("sky.profile.a", "{}", 0.0).unwrap();
    s.local_apply("sky.sun", r#"{"dir":[-1,0,0]}"#, 0.0).unwrap();
    assert!(s.engine().driver_on());
    s.server_clear();
    assert!(!s.engine().driver_on());
    assert!(s.status(0.0).contains("0 profile(s)"), "{}", s.status(0.0));
    assert!(close(sun_x(&s), -1.0));
    assert!(s.local_apply("sky.moon", "", 0.0).is_err(), "nothing local to drop");
    s.local_apply("sky.sun", " ", 0.0).unwrap();
    assert!(s.status(0.0).ends_with("local: none"));
}

#[test]
fn a_refused_local_line_changes_nothing() {
    let mut s = SkySession::new();
    s.local_apply("sky.sun", r#"{"dir":[-1,0,0]}"#, 0.0).unwrap();
    assert!(s.local_apply("sky.sun", "nonsense", 0.0).is_err());
    assert!(s.local_apply("sky.nothing", "{}", 0.0).is_err());
    assert!(close(sun_x(&s), -1.0));
    assert_eq!(s.local_keys().collect::<Vec<_>>(), ["sky.sun"]);
}

#[test]
fn the_switch_and_the_latch_decide_whether_the_engine_draws() {
    let mut s = SkySession::new();
    assert_eq!(s.mode(), MODE_AUTO);
    assert!(!s.engine_on(), "auto with no driver");
    s.server_apply("sky.driver", "server", 0.0).unwrap();
    assert!(s.engine_on(), "auto with the server driving");
    s.set_mode(MODE_OFF);
    assert!(!s.engine_on());
    s.set_mode(MODE_ON);
    s.server_release("sky.driver");
    assert!(s.engine_on(), "forced on");
    s.fail();
    assert!(!s.engine_on() && s.failed());
    assert!(s.status(0.0).contains("failed to build"));
    s.set_mode(MODE_ON);
    assert!(s.engine_on(), "setting the switch again is a retry");
    s.fail();
    s.unfail();
    assert!(s.engine_on(), "a new device is a retry");
    s.set_mode(9);
    assert_eq!(s.mode(), MODE_AUTO);
}


/// CX's looks, from the shipped `cx_skylooks.2da`.
fn shipped() -> LookSet {
    LookSet::shipped()
}

/// A look of CX's that changes something, by id (the file always has some).
fn a_real_look() -> String {
    shipped().looks().iter().find(|l| !l.set.is_empty()).expect("a look besides default").id.clone()
}

/// `look` as a `sky.profile` line's JSON, built from the cells its row set.
fn look_json(look: &looks::Look) -> String {
    let mut s = String::from("{");
    for (f, n) in look.set.iter() {
        if s.len() > 1 {
            s.push(',');
        }
        s.push_str(&alloc::format!("\"{}\":", f.name));
        let vals = &look.vals[f.offset..f.offset + n];
        if f.width == 1 && !f.array {
            s.push_str(&alloc::format!("{}", vals[0]));
        } else {
            s.push('[');
            for (i, v) in vals.iter().enumerate() {
                if i > 0 {
                    s.push(',');
                }
                s.push_str(&alloc::format!("{v}"));
            }
            s.push(']');
        }
    }
    s.push('}');
    s
}

#[test]
fn every_built_in_look_applies_cleanly() {
    let set = shipped();
    assert_eq!(set.looks()[0].id, "default", "the first look is the defaults");
    assert!(set.looks()[0].set.is_empty());
    assert!(set.looks().len() > 1, "CX ships looks besides default");
    for look in set.looks().iter() {
        // a row holds what a profile line may: known, writable fields of the right width, in range
        let id = look.id.as_str();
        let mut e = SkyEngine::new();
        ok(&mut e, &alloc::format!("sky.profile.{id}"), &look_json(look), 0.0);
        ok(&mut e, "sky.blend", &alloc::format!(r#"{{"a":"{id}"}}"#), 0.0);
        let sent = packed(&e, 0.0);
        let mut e = SkyEngine::new();
        ok(&mut e, "sky.look", id, 0.0);
        let b = packed(&e, 0.0);
        assert_eq!(b, sent, "{id}: the look packs as the same profile sent");
        assert!(b.iter().all(|v| v.is_finite()), "{id}");
        for (f, n) in look.set.iter() {
            assert_eq!(&b[f.offset..f.offset + n], &look.vals[f.offset..f.offset + n], "{id}");
        }
        assert!(look.description.chars().count() <= 200 && !look.description.contains('\n'), "{id}");
        assert!(e.status(0.0).contains(&alloc::format!("drawn look {id} (built-in);")), "{}", e.status(0.0));
        assert!(e.status(0.0).contains("0 profile(s)"), "a look is not a profile the server sent");
    }
    let mut e = SkyEngine::new();
    ok(&mut e, "sky.look", "default", 0.0);
    assert_eq!(packed(&e, 0.0), packed(&SkyEngine::new(), 0.0), "default is the schema defaults");
}

#[test]
fn sky_look_draws_a_built_in_look_as_a_blend_with_weight_0_would() {
    let look = a_real_look();
    let look = look.as_str();
    let mut by_blend = SkyEngine::new();
    ok(&mut by_blend, "sky.blend", &alloc::format!(r#"{{"a":"{look}","w":0}}"#), 0.0);
    let mut by_look = SkyEngine::new();
    ok(&mut by_look, "sky.look", &look.to_ascii_uppercase(), 0.0);
    assert_eq!(packed(&by_look, 0.0), packed(&by_blend, 0.0), "a blend can name a look; case is ignored");
    assert_ne!(packed(&by_look, 0.0), packed(&SkyEngine::new(), 0.0));
    assert!(by_blend.status(0.0).contains(&alloc::format!("drawn {look} (built-in)>{look} w=0.00;")));
    // a blend between two looks, and a look against a sent profile
    ok(&mut by_blend, "sky.profile.mine", r#"{"CLOUD_SHAPE_KM":10}"#, 0.0);
    ok(&mut by_blend, "sky.blend", &alloc::format!(r#"{{"a":"default","b":"{look}","w":0.5}}"#), 0.0);
    assert!(!by_blend.status(0.0).contains("missing"), "{}", by_blend.status(0.0));
    ok(&mut by_blend, "sky.blend", &alloc::format!(r#"{{"a":"{look}","b":"mine","w":0.5}}"#), 0.0);
    let st = by_blend.status(0.0);
    assert!(st.contains(&alloc::format!("drawn {look} (built-in)>mine w=0.50;")), "{st}");
    // released, the defaults draw again
    by_look.release("sky.look");
    assert_eq!(packed(&by_look, 0.0), packed(&SkyEngine::new(), 0.0));
    ok(&mut by_look, "sky.look", look, 0.0);
    ok(&mut by_look, "sky.look", " ", 0.0);
    assert!(by_look.status(0.0).contains("drawn defaults;"), "an empty value releases it");
}

#[test]
fn an_unknown_look_is_refused_with_the_known_ids() {
    let mut e = SkyEngine::new();
    ok(&mut e, "sky.look", "default", 0.0);
    let before = packed(&e, 0.0);
    for bad in ["nosuchlook", r#"{"id":"default"}"#, "default extra"] {
        let r = refused(&mut e, "sky.look", bad);
        assert!(r.starts_with(&alloc::format!("sky.look: unknown look '{bad}'")), "{r}");
        for look in shipped().looks().iter() {
            assert!(r.contains(&look.id), "{r} lacks {}", look.id);
        }
        assert_eq!(packed(&e, 0.0), before, "a refused look changes nothing");
    }
    assert!(e.status(0.0).contains("drawn look default"));
}

#[test]
fn a_profile_sent_under_a_built_in_id_wins() {
    let look = a_real_look();
    let look = look.as_str();
    let mut e = SkyEngine::new();
    ok(&mut e, "sky.look", look, 0.0);
    let built_in = packed(&e, 0.0);
    ok(&mut e, &alloc::format!("sky.profile.{look}"), r#"{"CLOUD_SHAPE_KM":10}"#, 0.0);
    let b = packed(&e, 0.0);
    assert_eq!(get(&b, "CLOUD_SHAPE_KM"), &[10.0]);
    assert_eq!(b, packed(&{
        let mut d = SkyEngine::new();
        ok(&mut d, "sky.profile.x", r#"{"CLOUD_SHAPE_KM":10}"#, 0.0);
        ok(&mut d, "sky.blend", r#"{"a":"x"}"#, 0.0);
        d
    }, 0.0), "the sent profile is the whole profile: nothing of the look is left");
    assert!(e.status(0.0).contains(&alloc::format!("drawn look {look} (sent profile);")), "{}", e.status(0.0));
    // the same through sky.blend, and the look is back once the sent profile goes
    ok(&mut e, "sky.look", "", 0.0);
    ok(&mut e, "sky.blend", &alloc::format!(r#"{{"a":"{look}"}}"#), 0.0);
    assert_eq!(get(&packed(&e, 0.0), "CLOUD_SHAPE_KM"), &[10.0]);
    assert!(e.status(0.0).contains(&alloc::format!("drawn {look}>{look} w=0.00;")), "{}", e.status(0.0));
    ok(&mut e, &alloc::format!("sky.profile.{look}"), "", 0.0);
    ok(&mut e, "sky.look", look, 0.0);
    assert_eq!(packed(&e, 0.0), built_in);
}

#[test]
fn a_held_look_draws_over_the_blend_until_it_is_released() {
    let look = a_real_look();
    let look = look.as_str();
    let mut e = SkyEngine::new();
    ok(&mut e, "sky.profile.p", r#"{"CLOUD_SHAPE_KM":10}"#, 0.0);
    ok(&mut e, "sky.blend", r#"{"a":"p"}"#, 0.0);
    let blend = packed(&e, 0.0);
    ok(&mut e, "sky.look", look, 0.0);
    let mut only = SkyEngine::new();
    ok(&mut only, "sky.look", look, 0.0);
    assert_eq!(packed(&e, 0.0), packed(&only, 0.0), "the look draws, whichever line came first");
    assert!(e.status(0.0).contains(&alloc::format!("drawn look {look} (built-in), over sky.blend p>p;")), "{}", e.status(0.0));
    // a blend sent while the look is held is kept, and draws once the look goes
    ok(&mut e, "sky.blend", r#"{"a":"p","w":0}"#, 0.0);
    assert_eq!(packed(&e, 0.0), packed(&only, 0.0));
    e.release("sky.look");
    assert_eq!(packed(&e, 0.0), blend);
}

#[test]
fn built_in_looks_do_not_count_against_the_profile_cap() {
    let mut e = SkyEngine::new();
    for i in 0..MAX_PROFILES {
        ok(&mut e, &alloc::format!("sky.profile.p{i}"), "{}", 0.0);
    }
    for look in shipped().looks().iter() {
        ok(&mut e, "sky.look", &look.id, 0.0);
    }
    assert!(e.status(0.0).contains("16 profile(s)"));
}

#[test]
fn a_local_look_or_blend_hides_the_servers_look_and_blend() {
    let look = a_real_look();
    let look = look.as_str();
    let with_look = |id: &str| {
        let mut d = SkyEngine::new();
        ok(&mut d, "sky.look", id, 0.0);
        packed(&d, 0.0)
    };
    let mut s = SkySession::new();
    s.server_apply("sky.look", look, 0.0).unwrap();
    assert_eq!(packed(s.engine(), 0.0), with_look(look));
    // the player's look over the server's
    s.local_apply("sky.look", "default", 0.0).unwrap();
    assert_eq!(packed(s.engine(), 0.0), with_look("default"));
    // the player's blend hides the server's look too, though a look would draw over a blend from one source
    s.local_apply("sky.look", "", 0.0).unwrap();
    s.server_apply("sky.profile.p", r#"{"CLOUD_SHAPE_KM":10}"#, 0.0).unwrap();
    s.local_apply("sky.blend", r#"{"a":"p"}"#, 0.0).unwrap();
    assert_eq!(get(&packed(s.engine(), 0.0), "CLOUD_SHAPE_KM"), &[10.0], "the player's blend draws");
    // the server's hidden lines are still checked and kept
    assert!(s.server_apply("sky.look", "nosuchlook", 0.0).is_err(), "a hidden look is still checked");
    s.server_apply("sky.blend", r#"{"a":"default"}"#, 0.0).unwrap();
    assert_eq!(get(&packed(s.engine(), 0.0), "CLOUD_SHAPE_KM"), &[10.0]);
    assert!(s.status(0.0).ends_with("local: sky.blend"), "{}", s.status(0.0));
    // /sky clear: the server's look draws again over its blend
    s.local_clear();
    assert_eq!(packed(s.engine(), 0.0), with_look(look));
    s.server_release("sky.look");
    assert_eq!(packed(s.engine(), 0.0), with_look("default"), "the server's blend {{a:default}}");
    // a local look survives the server's policy clear and its releases
    s.local_apply("sky.look", look, 0.0).unwrap();
    s.server_release("sky.");
    s.server_clear();
    assert_eq!(packed(s.engine(), 0.0), with_look(look));
    s.local_clear();
    assert!(s.status(0.0).contains("drawn defaults;"), "{}", s.status(0.0));
}

// ---- Selune's face, her Tears, and what is in force -----------------------------------------------------------------

/// The viewer's right as they look along `m`: `m` x up, the way `MoonBasis` (cx_se_lib.glsl) draws the disc.
fn viewers_right(m: &[f32]) -> [f32; 3] {
    let r = [m[1], -m[0], 0.0];
    let len = (r[0] * r[0] + r[1] * r[1]).sqrt();
    [r[0] / len, r[1] / len, 0.0]
}

#[test]
fn her_phase_lights_her_face_wherever_she_stands() {
    let mut e = SkyEngine::new();
    // a full moon set by hand beside a sun that could never light her full is still full; new is dark; the first
    // quarter is lit on the viewer's right, as an evening moon is
    for (phase, want) in [(0.5, -1.0), (0.0, 1.0), (1.0, 1.0)] {
        ok(&mut e, "sky.scene", &format!(r#"{{"sun":[180,30],"moon":[200,35],"phase":{phase}}}"#), 0.0);
        let b = packed(&e, 0.0);
        let (m, l) = (get(&b, "SKY_MOON_DIR"), get(&b, "SKY_MOON_LIT"));
        assert!(close(dot(m, l), want), "phase {phase}: lit {l:?} against her {m:?}");
        assert!((dot(l, l) - 1.0).abs() < 1e-5, "unit");
    }
    ok(&mut e, "sky.scene", r#"{"moon":[90,40],"phase":0.25}"#, 0.0);
    let b = packed(&e, 0.0);
    let m = get(&b, "SKY_MOON_DIR").to_vec();
    assert!(close3(get(&b, "SKY_MOON_LIT"), viewers_right(&m)), "first quarter: from her right");
    ok(&mut e, "sky.scene", r#"{"moon":[90,40],"phase":0.75}"#, 0.0);
    let r = viewers_right(&m);
    assert!(close3(get(&packed(&e, 0.0), "SKY_MOON_LIT"), [-r[0], -r[1], -r[2]]), "last quarter: from her left");
    // near the zenith the basis turns as the shader's does, and the light stays unit
    ok(&mut e, "sky.scene", r#"{"moon":[10,89],"phase":0.3}"#, 0.0);
    let l = get(&packed(&e, 0.0), "SKY_MOON_LIT").to_vec();
    assert!((dot(&l, &l) - 1.0).abs() < 1e-5, "{l:?}");
}

#[test]
fn a_moon_line_with_a_place_and_a_phase_is_lit_by_the_sun_until_the_scene_takes_her() {
    let mut e = SkyEngine::new();
    // the server's pair: the sun lights her where both stand, so an eclipse and a crescent are what the two make
    ok(&mut e, "sky.sun", r#"{"dir":[1,0,0.2]}"#, 0.0);
    ok(&mut e, "sky.moon", r#"{"dir":[0,1,1],"phase":0.1}"#, 0.0);
    let b = packed(&e, 0.0);
    assert_eq!(get(&b, "SKY_MOON_LIT"), get(&b, "SKY_SUN_DIR"));
    assert!(e.status(0.0).contains("moon phase 0.10 lit by the sun;"), "{}", e.status(0.0));
    // a scene phase or place lights her from her phase instead
    for scene in [r#"{"phase":0.5}"#, r#"{"moon":[180,40]}"#] {
        ok(&mut e, "sky.scene", scene, 0.0);
        let b = packed(&e, 0.0);
        let m = get(&b, "SKY_MOON_DIR");
        let p = get(&b, "SKY_MOON_PHASE")[0];
        let want = (core::f32::consts::TAU * p).cos();
        assert!(close(dot(get(&b, "SKY_MOON_LIT"), m), want), "{scene}: lit from her phase {p}, not the sun");
    }
    ok(&mut e, "sky.scene", "", 0.0);
    assert_eq!(get(&packed(&e, 0.0), "SKY_MOON_LIT"), get(&packed(&e, 0.0), "SKY_SUN_DIR"), "the scene gone: the pair again");
    // a place alone, or a phase alone, is lit from the phase
    for line in [r#"{"dir":[0,1,1]}"#, r#"{"phase":0.5}"#] {
        ok(&mut e, "sky.moon", line, 0.0);
        let b = packed(&e, 0.0);
        assert!(close(dot(get(&b, "SKY_MOON_LIT"), get(&b, "SKY_MOON_DIR")), -1.0), "{line}: full from her phase");
    }
}

#[test]
fn a_scene_says_no_moon_with_a_negative_phase() {
    let mut e = SkyEngine::new();
    ok(&mut e, "sky.scene", r#"{"phase":-1}"#, 0.0);
    assert_eq!(get(&packed(&e, 0.0), "SKY_MOON_PHASE"), &[-1.0]);
    assert!(e.status(0.0).ends_with("scene moon off"), "{}", e.status(0.0));
    ok(&mut e, "sky.scene", r#"{"phase":-0.3}"#, 0.0);
    assert_eq!(get(&packed(&e, 0.0), "SKY_MOON_PHASE"), &[-1.0], "any negative is no moon");
    // and over a moon line that shows her, the scene still hides her until it goes
    ok(&mut e, "sky.moon", r#"{"phase":0.2}"#, 0.0);
    assert_eq!(get(&packed(&e, 0.0), "SKY_MOON_PHASE"), &[-1.0]);
    ok(&mut e, "sky.scene", "", 0.0);
    assert_eq!(get(&packed(&e, 0.0), "SKY_MOON_PHASE"), &[0.2]);
}

#[test]
fn scene_now_reads_what_is_in_force_wherever_it_comes_from() {
    let mut e = SkyEngine::new();
    // nothing sent: noon, the sun 60 degrees up in the south, Selune under the north horizon, full, her Tears on
    let n = e.scene_now(0.0);
    assert!(close(n.hour, 12.0));
    assert!(close(n.sun[0], 180.0) && (n.sun[1] - 60.0).abs() < 1e-3, "{:?}", n.sun);
    assert!(close(n.moon[0], 0.0) && (n.moon[1] + 55.0).abs() < 1e-3, "{:?}", n.moon);
    assert_eq!((n.phase, n.stars, n.cover, n.storm, n.tint), (0.5, 0.0, 0.0, 0.0, [1.0; 3]));
    assert_eq!((n.tears, n.seed), (true, 0.0));
    // the fine lines
    ok(&mut e, "sky.clock", r#"{"hour":26,"rate":1}"#, 0.0);
    ok(&mut e, "sky.weather", r#"{"cover":0.4,"storm":0.1,"tint":[1,0.5,0.25]}"#, 0.0);
    ok(&mut e, "sky.moon", r#"{"phase":0.3}"#, 0.0);
    ok(&mut e, "sky.tears", r#"{"on":false,"seed":7}"#, 0.0);
    let n = e.scene_now(1.0);
    assert!(close(n.hour, 3.0), "wrapped, and run on by the clock: {}", n.hour);
    assert!(close(n.stars, 225.0), "15 hours past noon: {}", n.stars);
    assert_eq!((n.phase, n.cover, n.storm, n.tint), (0.3, 0.4, 0.1, [1.0, 0.5, 0.25]));
    assert_eq!((n.tears, n.seed), (false, 7.0));
    // the scene's own fields, as it gave them
    ok(&mut e, "sky.scene", r#"{"sun":[-90,10],"moon":[400,20],"phase":-1,"stars":30,"cover":1}"#, 0.0);
    let n = e.scene_now(1.0);
    assert_eq!((n.sun, n.moon, n.phase, n.stars, n.cover), ([270.0, 10.0], [40.0, 20.0], -1.0, 30.0, 1.0));
    // a body the clock carries reads back where it is drawn
    ok(&mut e, "sky.scene", "", 0.0);
    ok(&mut e, "sky.clock", r#"{"hour":0}"#, 0.0);
    let n = e.scene_now(0.0);
    let b = packed(&e, 0.0);
    let m = get(&b, "SKY_MOON_DIR");
    let (az, el) = (n.moon[0].to_radians(), n.moon[1].to_radians());
    assert!(close3(m, [el.cos() * az.sin(), el.cos() * az.cos(), el.sin()]), "{:?} vs {m:?}", n.moon);
}
