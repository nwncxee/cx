//! What the sky does to the world under it, read off the block the sky was drawn from: the light the night's wonders
//! cast on the ground (`WONDER_LIGHT`), and how far one can see in the bank of fog about the player (`FOGBANK`). The
//! host adds the first to the area's ambient light and closes the area's own fog in to the second.

use super::schema_gen::{SKY_FLOATS, off};
use crate::alloy::pass::env::types::pow_f32;
use crate::math::{cos_f32, sin_f32, sqrt_f64};

/// The ambient light an aurora that fills the sky casts at `AURORA` 1, over its own colour, linear.
const AURORA_CAST: f32 = 0.09;
/// A nebula's at amount 1, for one 60 degrees across.
const NEBULA_CAST: f32 = 0.02;
/// The hairstar's, for a tail 40 degrees long.
const HAIRSTAR_CAST: f32 = 0.02;
/// What a closed deck still lets through of it.
const THROUGH_CLOUD: f32 = 0.12;

/// The world's share of the sky.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
#[repr(C)]
pub struct World {
    /// Light to add to the area's ambient, linear.
    pub light: [f32; 3],
    /// How far one can see in the bank, m; 0 with no bank.
    pub see: f32,
}

const _: () = assert!(size_of::<World>() == 16);

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn smooth(a: f32, b: f32, x: f32) -> f32 {
    if a == b {
        return if x < a { 0.0 } else { 1.0 };
    }
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// A display colour of the block as linear light.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn colour(b: &[f32], at: usize) -> [f32; 3] {
    [0, 1, 2].map(|i| pow_f32(b[at + i].max(0.0), 2.2))
}

/// The sine of the height a thing placed at `at` (x its bearing, y its height, degrees) stands at now: the third row of
/// the turn the shader gives the sky (cx_se_lib.glsl's SkyAtMidnight), for a place that is given as at midnight.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn height(b: &[f32], at: usize) -> f32 {
    let (az, el) = (b[at].to_radians(), b[at + 1].to_radians());
    let p = [sin_f32(az) * cos_f32(el), cos_f32(az) * cos_f32(el), sin_f32(el)];
    if b[off::NEBULAE_TURN] <= 0.5 {
        return p[2];
    }
    let k = &b[off::SKY_STAR_AXIS..off::SKY_STAR_AXIS + 3];
    let len = (sqrt_f64((k[0] * k[0] + k[1] * k[1] + k[2] * k[2]) as f64) as f32).max(1e-6);
    let k = [k[0] / len, k[1] / len, k[2] / len];
    let a = b[off::SKY_STAR_ANGLE] - core::f32::consts::PI;
    let (sn, cs) = (sin_f32(a), cos_f32(a));
    // the zenith as the sky stands at midnight
    let top = [k[1] * sn + k[2] * k[0] * (1.0 - cs), -k[0] * sn + k[2] * k[1] * (1.0 - cs), cs + k[2] * k[2] * (1.0 - cs)];
    top[0] * p[0] + top[1] * p[1] + top[2] * p[2]
}

/// How much of a nebula `size` degrees across its height lets show: the shader's WonderRisen with `NEBULAE_RISE`, and
/// without it about the part of it that is over the horizon.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn risen(b: &[f32], at: usize, size: f32) -> f32 {
    let rise = b[off::NEBULAE_RISE];
    if rise > 0.0 {
        return smooth(0.0, sin_f32(rise.to_radians()), height(b, at));
    }
    let half = sin_f32((0.5 * size).clamp(1.0, 90.0).to_radians());
    smooth(-half, half, height(b, at))
}

/// The world's share of a packed block; nothing for one that is short.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn world(b: &[f32]) -> World {
    if b.len() < SKY_FLOATS {
        return World::default();
    }
    let mut w = World { light: [0.0; 3], see: 0.0 };
    let bank = b[off::FOGBANK].clamp(0.0, 1.0);
    if bank > 0.0 {
        w.see = b[off::FOGBANK_SEE].max(1.0) / bank;
    }
    let gain = b[off::WONDER_LIGHT];
    if gain <= 0.0 {
        return w;
    }
    let s = &b[off::SKY_SUN_DIR..off::SKY_SUN_DIR + 3];
    let len = sqrt_f64((s[0] * s[0] + s[1] * s[1] + s[2] * s[2]) as f64) as f32;
    // with no sun the sky is a clear day
    let high = if len < 0.5 { 1.0 } else { s[2] / len };
    let night = 1.0 - smooth(b[off::SKY_NIGHT_ELEV], b[off::SKY_STARS_ELEV], high);
    // by day the ground has light enough of its own to hide any of this
    let dark = 1.0 - smooth(b[off::SKY_STARS_ELEV], b[off::SKY_DAY_ELEV].max(b[off::SKY_STARS_ELEV] + 0.01), high);
    let show = |day: f32| (night + (1.0 - night) * day.clamp(0.0, 1.0)) * dark;
    let clear = 1.0 - (1.0 - THROUGH_CLOUD) * smooth(0.25, 0.95, b[off::SKY_COVER]) * b[off::CLOUDS].clamp(0.0, 1.0);
    let k = gain * clear;
    let mut add = |c: [f32; 3], by: f32| {
        for (l, c) in w.light.iter_mut().zip(c) {
            *l += c * by * k;
        }
    };
    let aurora = b[off::AURORA];
    if aurora > 0.0 {
        let share = (b[off::AURORA_TOWARD + 1] / 120.0).clamp(0.0, 1.0);
        let by = aurora * AURORA_CAST * share * show(b[off::AURORA_DAY]);
        add(colour(b, off::AURORA_COL), 0.7 * by);
        add(colour(b, off::AURORA_COL2), 0.3 * by);
    }
    let wonders = show(b[off::NEBULAE_DAY]);
    for (amount, size, place, cols) in [
        (off::GALLEON, off::GALLEON_SIZE, off::GALLEON_PLACE, [off::GALLEON_COL, off::GALLEON_COL2, off::GALLEON_COL3]),
        (off::COLORSPRAY, off::COLORSPRAY_SIZE, off::COLORSPRAY_PLACE,
         [off::COLORSPRAY_COL, off::COLORSPRAY_COL2, off::COLORSPRAY_COL3]),
    ] {
        if b[amount] > 0.0 {
            let wide = b[size] / 60.0;
            let by = b[amount] * NEBULA_CAST * wide * wide * wonders * risen(b, place, b[size]);
            for c in cols {
                add(colour(b, c), by / 3.0);
            }
        }
    }
    if b[off::HAIRSTAR] > 0.0 {
        // its head comes up through about ten degrees
        let up = smooth(-0.09, 0.09, height(b, off::HAIRSTAR_PLACE));
        let by = b[off::HAIRSTAR] * HAIRSTAR_CAST * (b[off::HAIRSTAR_TAIL] / 40.0).min(2.0) * wonders * up;
        add(colour(b, off::HAIRSTAR_COL), 0.6 * by);
        add(colour(b, off::HAIRSTAR_COL2), 0.4 * by);
    }
    w
}

/// An area's fog as a bank in which one sees `see` metres leaves it: (start, end, amount). Fog that already ends nearer
/// stays; a thin bank closes a clear day's fog in only a little, and a thick one starts at the viewer. `amount` is the
/// area's own, which places the start where fog is measured from the player (30 m less it).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn close_fog(see: f32, start: f32, end: f32, amount: f32) -> (f32, f32, f32) {
    if !(see > 0.0 && see < end) {
        return (start, end, amount);
    }
    // how far it has closed in, 1 at half the area's own distance
    let k = ((end - see) / (0.5 * end)).clamp(0.0, 1.0);
    let from = |s: f32| s.min(0.35 * see) * (1.0 - k) + s.min(0.0) * k;
    let near = from(30.0 - amount);
    (from(start), see, amount.max(30.0 - near))
}

#[cfg(test)]
mod tests {
    use super::super::SkyEngine;
    use super::*;
    use alloc::vec;
    use alloc::vec::Vec;

    fn block(lines: &[(&str, &str)]) -> Vec<f32> {
        let mut e = SkyEngine::new();
        for (k, v) in lines {
            e.apply(k, v, 0.0).unwrap();
        }
        let mut b = vec![0.0; SKY_FLOATS];
        assert!(e.pack(0.0, &mut b));
        b
    }

    const NIGHT: (&str, &str) = ("sky.scene", r#"{"sun":[0,-40],"cover":0}"#);
    const OVER: &str = r#"{"fields":{"AURORA":1,"AURORA_TOWARD":[0,180],"AURORA_COL":[0,1,0],"AURORA_COL2":[0,1,0]}}"#;

    #[test]
    fn an_aurora_lights_the_ground_in_its_colour_by_night_and_not_by_day_or_through_a_deck() {
        let lit = world(&block(&[NIGHT, ("sky.over.a", OVER)])).light;
        assert!(lit[1] > 0.02 && lit[0] == 0.0 && lit[2] == 0.0, "{lit:?}");
        let day = world(&block(&[("sky.scene", r#"{"sun":[180,50],"cover":0}"#), ("sky.over.a", OVER)])).light;
        assert_eq!(day, [0.0; 3]);
        let deck = world(&block(&[("sky.scene", r#"{"sun":[0,-40],"cover":1}"#), ("sky.over.a", OVER)])).light;
        assert!(deck[1] > 0.0 && deck[1] < 0.2 * lit[1], "{deck:?} against {lit:?}");
        assert_eq!(world(&block(&[NIGHT])), World::default());
    }

    /// The ground's light at an hour under a red Galleon at `at` and a blue Color Spray opposite the south's 38 degrees.
    fn two_opposite(hour: f32, rise: f32, at: &str) -> [f32; 3] {
        let look = alloc::format!(
            r#"{{"fields":{{"GALLEON":1,"GALLEON_SIZE":50,"GALLEON_PLACE":{at},"GALLEON_COL":[1,0,0],"GALLEON_COL2":[1,0,0],"GALLEON_COL3":[1,0,0],"COLORSPRAY":1,"COLORSPRAY_SIZE":50,"COLORSPRAY_PLACE":[0,322],"COLORSPRAY_COL":[0,0,1],"COLORSPRAY_COL2":[0,0,1],"COLORSPRAY_COL3":[0,0,1],"NEBULAE_TURN":1,"NEBULAE_RISE":{rise}}}}}"#
        );
        let clock = alloc::format!(r#"{{"hour":{hour}}}"#);
        world(&block(&[NIGHT, ("sky.clock", &clock), ("sky.over.n", &look)])).light
    }

    #[test]
    fn of_two_opposite_nebulae_only_the_one_that_is_up_lights_the_ground() {
        let (mut red, mut blue) = (0, 0);
        for i in 0..96 {
            let l = two_opposite(i as f32 * 0.25, 20.0, "[180,38]");
            assert!(l[0] == 0.0 || l[2] == 0.0, "both at {} h: {l:?}", i as f32 * 0.25);
            red += (l[0] > 0.0) as i32;
            blue += (l[2] > 0.0) as i32;
        }
        assert!(red > 20 && blue > 20, "each has its turn: {red} and {blue} of 96");
        let l = two_opposite(0.0, 20.0, "[180,38]");
        assert!(l[0] > 0.005 && l[2] == 0.0, "at midnight each stands at its place: {l:?}");
        // what stands in the east at midnight came up in the evening and is higher by morning
        assert_eq!(two_opposite(21.0, 20.0, "[90,10]")[0], 0.0);
        assert!(two_opposite(3.0, 20.0, "[90,10]")[0] > two_opposite(0.0, 20.0, "[90,10]")[0]);
        // without NEBULAE_RISE the edge of one is up as the edge of the other sets
        let both = |i: i32| {
            let l = two_opposite(i as f32 * 0.25, 0.0, "[180,38]");
            l[0] > 0.0 && l[2] > 0.0
        };
        assert!((0..96).any(both));
    }

    #[test]
    fn a_bank_closes_the_fog_in_and_never_opens_it() {
        assert_eq!(close_fog(0.0, 25.0, 125.0, 5.0), (25.0, 125.0, 5.0));
        assert_eq!(close_fog(300.0, 25.0, 125.0, 5.0), (25.0, 125.0, 5.0));
        let (s, e, a) = close_fog(40.0, 25.0, 125.0, 5.0);
        assert!(s <= 0.0 && e == 40.0 && a >= 30.0, "{s} {e} {a}");
        // no jump where the bank first tells
        let (s, e, a) = close_fog(124.9, 25.0, 125.0, 5.0);
        assert!((s - 25.0).abs() < 0.2 && (e - 124.9).abs() < 1e-3 && (a - 5.0).abs() < 0.2, "{s} {e} {a}");
        let (s, _, a) = close_fog(40.0, -10.0, 125.0, 60.0);
        assert!(s == -10.0 && a == 60.0, "fog already on top of the player stays: {s} {a}");
        assert_eq!(world(&block(&[("sky.over.f", r#"{"fields":{"FOGBANK":0.5,"FOGBANK_SEE":60}}"#)])).see, 120.0);
    }
}
