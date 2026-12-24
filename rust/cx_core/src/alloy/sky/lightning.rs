//! Lightning in the sky engine: what the storm system's strikes become in the sky, and what the sky asks of it.
//!
//! The storm system (C#'s `Weather.Storm`) owns every strike: its timing, envelope, colour, bolt or sheet, thunder.
//! While the engine draws, it hands each live strike here ([`StrikeFeed`]) and the engine lights its clouds there;
//! `sky.flash` lines and photo mode's Strike become [`StrikeRequest`]s the storm system turns into real strikes.
//! The pure parts live here: the area's weather as cover and storm, the lightning the sky's own storm brings, and where
//! in the deck a strike sits, read off the same weather field the clouds are cut from (`cx_se_weather.glsl`).

use super::schema_gen::off;
use crate::math::{atan2_f32, cos_f32, exp_f32, floor_f32, sin_f32, sqrt_f32};

/// A strike's kind as the block carries it (`SKY_STRIKE.z`): an intra-cloud sheet, a bolt to the ground from the
/// deck's base, or heat lightning: a flash too far off to show more than a glow along the horizon.
pub const KIND_SHEET: u8 = 0;
pub const KIND_BOLT: u8 = 1;
pub const KIND_HEAT: u8 = 2;

/// What a request asks for: either (the storm system's own share of bolts), a bolt, or a sheet.
pub const WANT_ANY: u8 = 0;
pub const WANT_BOLT: u8 = 1;
pub const WANT_SHEET: u8 = 2;

/// A fed strike not fed again within this long is over: the storm system feeds every frame one is live.
pub const STRIKE_STALE_SECONDS: f64 = 0.25;
/// A request is taken within this long of its line arriving, or never: a replayed line is not a new strike.
pub const REQUEST_FRESH_SECONDS: f64 = 1.0;
/// The area's weather eases into cover and storm over this long.
pub const AREA_FADE_SECONDS: f64 = 6.0;
/// The first tries for a strike's place keep to this many degrees about the bearing asked for, and the first of those
/// go to a storm tower there; a strike lands within half this many km of the tower's
/// middle, east and north. A tower is taken from this solid up: its middle reads thinner than a broad deck does.
const NEAR_TRIES: u32 = 6;
const NEAR_SPREAD: f32 = 60.0;
const TOWER_TRIES: u32 = 4;
const TOWER_JITTER_KM: f32 = 0.6;
const TOWER_TAKE: f32 = 0.25;
/// Heat lightning's distance, km: past the horizon's haze.
pub const HEAT_KM: f32 = 40.0;

/// One frame of a live strike, from the storm system: `power` the cloud light now (its envelope), where it is
/// (`azimuth` degrees clockwise from north, `dist_km` along the ground, `height_km` above it), its kind, how far
/// a sheet wanders through the deck (`spread_km`), its colour now (linear RGB) and a seed for its wander.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct StrikeFeed {
    pub power: f32,
    pub azimuth: f32,
    pub dist_km: f32,
    pub height_km: f32,
    pub kind: u8,
    pub spread_km: f32,
    pub col: [f32; 3],
    pub seed: f32,
}

/// A strike asked for (`sky.flash`, `/sky flash`, photo mode's Strike): `want` bolt, sheet or either, `power` its
/// strength, `azimuth` (degrees) where, or anywhere the storm system would put one; `thunder` false when the asker
/// plays its own; `at` the second the line arrived, which tells a new request from a replayed one.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct StrikeRequest {
    pub want: u8,
    pub power: f32,
    pub azimuth: Option<f32>,
    pub thunder: bool,
    pub at: f64,
}

/// Where a strike goes: `found` false when there is no cloud anywhere it looked (heat lightning then: the azimuth
/// stands, the rest is the horizon's). `base_km`/`top_km` the cloud's own there, `cloud` how solid it is 0..1, `haze` the
/// share of the strike's light the air between lets through.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct Placement {
    pub found: bool,
    pub azimuth: f32,
    pub dist_km: f32,
    pub base_km: f32,
    pub top_km: f32,
    pub cloud: f32,
    pub haze: f32,
}

/// The drawn look's lightning island, read off a packed block.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct LightningLook {
    pub amount: f32,
    pub col: [f32; 3],
    pub afterglow: [f32; 3],
    pub rate: f32,
    pub bolts: f32,
    pub dry: f32,
    pub thunder: f32,
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn sat(x: f32) -> f32 {
    if x.is_nan() { 0.0 } else { x.clamp(0.0, 1.0) }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let t = sat((x - a) / (b - a));
    t * t * (3.0 - 2.0 * t)
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn fract(x: f32) -> f32 {
    x - floor_f32(x)
}

/// The area's own weather as the sky's cover and storm: `kind` 0 none, 1 rain, 2 snow; `density` 0..1 how heavy;
/// `chance` the area's lightning chance 0..100. Dry is a clear sky, exactly the calm one; rain closes the deck and
/// darkens it, lightning more.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn area_cover_storm(kind: u8, density: f32, chance: f32) -> [f32; 2] {
    let wet = sat(density);
    if kind == 0 || kind > 2 || wet <= 0.0 {
        return [0.0, 0.0];
    }
    let cover = 0.55 + 0.42 * wet;
    let chance = sat(chance / 100.0);
    let storm = if chance > 0.0 {
        wet * (0.55 + 0.45 * chance)
    } else if kind == 1 {
        wet * 0.3
    } else {
        wet * 0.15
    };
    [cover, storm]
}

/// The lightning chance (0..100, per check of the storm system's) the sky's own storm brings, when that storm was set
/// (a scene, `sky.weather`): none below a storm of 0.45, all of it by 0.95, and only over cloud.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn sky_chance(storm: f32, cover: f32, explicit: bool) -> f32 {
    if !explicit {
        return 0.0;
    }
    100.0 * smooth(0.45, 0.95, storm) * smooth(0.25, 0.6, cover)
}

/// The chance the storm system strikes at, under the engine: the larger of the area's (or the server's
/// `weather.stormchance`) and the sky's, times the look's rate, plus the look's dry lightning, which needs no storm.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn engine_chance(area: i32, sky: f32, rate: f32, dry: f32) -> i32 {
    let area = area.clamp(0, 100) as f32;
    let sky = if sky.is_finite() { sky.clamp(0.0, 100.0) } else { 0.0 };
    let rate = if rate.is_finite() { rate.max(0.0) } else { 1.0 };
    let dry = if dry.is_finite() { dry.clamp(0.0, 1.0) } else { 0.0 };
    let c = area.max(sky) * rate + dry * 60.0;
    if c.is_finite() { (c + 0.5).clamp(0.0, 100.0) as i32 } else { 0 }
}

/// The look's lightning island off a packed block.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn look_of(b: &[f32]) -> LightningLook {
    let c3 = |o: usize| [b[o], b[o + 1], b[o + 2]];
    LightningLook {
        amount: b[off::LIGHTNING],
        col: c3(off::LIGHTNING_COL),
        afterglow: c3(off::LIGHTNING_AFTERGLOW_COL),
        rate: b[off::LIGHTNING_RATE],
        bolts: b[off::LIGHTNING_BOLTS],
        dry: b[off::LIGHTNING_DRY],
        thunder: b[off::LIGHTNING_THUNDER],
    }
}

// ---- the weather field, as cx_se_weather.glsl fills skyWeather ---------------------------------------------------

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn pcg3(v: [u32; 3]) -> [u32; 3] {
    let mut v = v.map(|x| x.wrapping_mul(1664525).wrapping_add(1013904223));
    v[0] = v[0].wrapping_add(v[1].wrapping_mul(v[2]));
    v[1] = v[1].wrapping_add(v[2].wrapping_mul(v[0]));
    v[2] = v[2].wrapping_add(v[0].wrapping_mul(v[1]));
    v = v.map(|x| x ^ (x >> 16));
    v[0] = v[0].wrapping_add(v[1].wrapping_mul(v[2]));
    v[1] = v[1].wrapping_add(v[2].wrapping_mul(v[0]));
    v[2] = v[2].wrapping_add(v[0].wrapping_mul(v[1]));
    v
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn hash3(c: [i32; 3]) -> [f32; 3] {
    pcg3(c.map(|x| x.wrapping_add(32768) as u32)).map(|x| (x as f64 / 4294967295.0) as f32)
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn wrap_cell(c: i32, period: i32) -> i32 {
    (c + 64 * period).rem_euclid(period)
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn perlin(p: [f32; 3], period: i32) -> f32 {
    let i = p.map(|x| floor_f32(x) as i32);
    let f = [p[0] - i[0] as f32, p[1] - i[1] as f32, p[2] - i[2] as f32];
    let u = f.map(|x| x * x * x * (x * (x * 6.0 - 15.0) + 10.0));
    let mut n = [0.0f32; 8];
    for (k, nk) in n.iter_mut().enumerate() {
        let o = [(k & 1) as i32, ((k >> 1) & 1) as i32, ((k >> 2) & 1) as i32];
        let h = hash3([wrap_cell(i[0] + o[0], period), wrap_cell(i[1] + o[1], period), wrap_cell(i[2] + o[2], period)]);
        let g = [h[0] * 2.0 - 1.0 + 1e-4, h[1] * 2.0 - 1.0 + 1e-4, h[2] * 2.0 - 1.0 + 1e-4];
        let len = sqrt_f32(g[0] * g[0] + g[1] * g[1] + g[2] * g[2]).max(1e-12);
        *nk = (g[0] * (f[0] - o[0] as f32) + g[1] * (f[1] - o[1] as f32) + g[2] * (f[2] - o[2] as f32)) / len;
    }
    mix(
        mix(mix(n[0], n[1], u[0]), mix(n[2], n[3], u[0]), u[1]),
        mix(mix(n[4], n[5], u[0]), mix(n[6], n[7], u[0]), u[1]),
        u[2],
    )
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn perlin_fbm(mut p: [f32; 3], mut period: i32, octaves: i32) -> f32 {
    let (mut sum, mut amp, mut norm) = (0.0f32, 0.5f32, 0.0f32);
    for _ in 0..octaves {
        sum += perlin(p, period) * amp;
        norm += amp;
        p = p.map(|x| x * 2.0);
        period *= 2;
        amp *= 0.5;
    }
    sat(sum / norm * 0.85 + 0.5)
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn worley(p: [f32; 3], period: i32) -> f32 {
    let i = p.map(|x| floor_f32(x) as i32);
    let f = [p[0] - i[0] as f32, p[1] - i[1] as f32, p[2] - i[2] as f32];
    let mut d = 1e9f32;
    for z in -1..=1 {
        for y in -1..=1 {
            for x in -1..=1 {
                let h = hash3([
                    wrap_cell(i[0] + x, period) + 911,
                    wrap_cell(i[1] + y, period),
                    wrap_cell(i[2] + z, period),
                ]);
                let r = [x as f32 + h[0] - f[0], y as f32 + h[1] - f[1], z as f32 + h[2] - f[2]];
                d = d.min(r[0] * r[0] + r[1] * r[1] + r[2] * r[2]);
            }
        }
    }
    sqrt_f32(d)
}

const Q_HEAP: [f32; 11] = [-0.557, -0.180, -0.096, -0.030, 0.029, 0.090, 0.157, 0.240, 0.351, 0.533, 1.503];
const Q_LAYER: [f32; 11] = [0.273, 0.510, 0.562, 0.605, 0.646, 0.687, 0.728, 0.772, 0.824, 0.889, 1.253];
const Q_KIND: [f32; 11] = [0.142, 0.360, 0.405, 0.437, 0.464, 0.490, 0.514, 0.541, 0.573, 0.622, 0.820];
const Q_TOWER: [f32; 11] = [-0.566, -0.271, -0.198, -0.141, -0.086, -0.031, 0.028, 0.089, 0.162, 0.260, 0.604];
/// Tower cells across one tile of the weather map.
const TOWER_CELLS: i32 = 7;
/// How far the map bends its cells, in tiles.
const BEND: f32 = 0.022;

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn equalise(x: f32, q: &[f32; 11]) -> f32 {
    for i in 0..10 {
        if x <= q[i + 1] {
            return (i as f32 + sat((x - q[i]) / (q[i + 1] - q[i]).max(1e-5))) / 10.0;
        }
    }
    1.0
}

/// `Cells`: how far inside the nearest cell's rim `p` lies, in lattice squares.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn cells(p: [f32; 2], period: i32, r: [f32; 2], salt: i32) -> f32 {
    let i = p.map(|x| floor_f32(x) as i32);
    let f = [p[0] - i[0] as f32, p[1] - i[1] as f32];
    let mut v = -2.0f32;
    for y in -1..=1 {
        for x in -1..=1 {
            let h = hash3([wrap_cell(i[0] + x, period), wrap_cell(i[1] + y, period), wrap_cell(salt, period)]);
            let d = [x as f32 + h[0] - f[0], y as f32 + h[1] - f[1]];
            v = v.max(mix(r[0], r[1], h[2] * h[2]) - sqrt_f32(d[0] * d[0] + d[1] * d[1]));
        }
    }
    v
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn bend_at(uv: [f32; 2]) -> [f32; 2] {
    [11.3, 17.7].map(|z| perlin_fbm([uv[0] * 24.0, uv[1] * 24.0, z], 24, 3) - 0.5)
}

/// The weather map at `uv` (one tile is 0..1), as `cx_se_weather.glsl` writes it: heaps (r), layers (g), the kind of
/// cloud (b) and towers (a), each uniform over 0..1.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn weather_field(uv: [f32; 2]) -> [f32; 4] {
    const TAU: f32 = 2.0 * core::f32::consts::PI;
    let uv = uv.map(fract);
    let bend = bend_at(uv);
    let p = [uv[0] + 1.0 + bend[0] * BEND, uv[1] + 1.0 + bend[1] * BEND];
    let at = |k: f32| p.map(|x| x * k);
    let masses = perlin_fbm([uv[0] * 9.0, uv[1] * 9.0, 0.37], 9, 4) - 0.5;
    let street = sin_f32(TAU * (uv[0] * 12.0 - uv[1] * 5.0 + bend[0] * 1.6));
    let heap = (2.0 * cells(at(20.0), 20, [0.12, 0.72], 3))
        .max(cells(at(40.0), 40, [0.1, 0.7], 5))
        .max(0.5 * cells(at(80.0), 80, [0.05, 0.6], 7) - 0.03);
    let heap = heap.max(-0.8) + masses * 0.5 + street * 0.12;
    let roll = 0.5 + 0.5 * sin_f32(TAU * (uv[0] * 9.0 + uv[1] * 22.0 + bend[1] * 3.0 + bend[0] * 1.5));
    let cell = 1.0 - worley([p[0] * 32.0, p[1] * 32.0, 0.61], 32);
    let broad = perlin_fbm([uv[0] * 20.0, uv[1] * 20.0, 5.3], 20, 5);
    let layer = broad * 1.1 + 0.16 * roll * smooth(0.4, 0.6, broad + masses * 0.3) + 0.22 * cell;
    let kind = perlin_fbm([uv[0] * 6.0, uv[1] * 6.0, 1.9], 6, 3);
    let tower = cells(at(TOWER_CELLS as f32), TOWER_CELLS, [0.2, 0.62], 9) + 0.16 * masses;
    [equalise(heap, &Q_HEAP), equalise(layer, &Q_LAYER), equalise(kind, &Q_KIND), equalise(tower, &Q_TOWER)]
}

/// `CloudKind`: how much of a kind there is, `called` by the weather and scaled by the look's column.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn kind(called: f32, k: f32) -> f32 {
    if k <= 1.0 { called * k } else { mix(called, 1.0, sat(k - 1.0)) }
}

/// The cloud layer as `SkyCloudsNow` makes it: the lowest base, the top of the tallest cloud, km.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn deck(b: &[f32]) -> (f32, f32) {
    let (cover, storm) = (b[off::SKY_COVER], b[off::SKY_STORM]);
    let base_km = &b[off::CLOUD_BASE_KM..off::CLOUD_BASE_KM + 4];
    let depth = &b[off::CLOUD_DEPTH_KM..off::CLOUD_DEPTH_KM + 3];
    let base = mix(base_km[0], base_km[1], smooth(base_km[3], 1.0, cover)) - base_km[2] * storm;
    (base, base + mix(depth[0], depth[1], cover) * 1.25 + depth[2] * towering(b))
}

/// How far the storm's towers have grown, 0..1.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn towering(b: &[f32]) -> f32 {
    let t = &b[off::CLOUD_TOWER_STORM..off::CLOUD_TOWER_STORM + 2];
    kind(smooth(t[0], t[1], b[off::SKY_STORM]), b[off::CLOUD_TOWERS])
}

/// `CloudCoverage`: how far a field of the map stands above what the forecast leaves clear; cloud where above 0.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn above(b: &[f32], field: f32) -> f32 {
    let cover = b[off::SKY_COVER];
    let k = (cover * 10.0).clamp(0.0, 10.0);
    let i = (k as usize).min(9);
    let knots = &b[off::CLOUD_COVER_KNOTS..off::CLOUD_COVER_KNOTS + 11];
    let need = 1.0 - mix(knots[i], knots[i + 1], k - i as f32);
    (field - 0.5) * (b[off::CLOUD_COVER_SPREAD] / 0.9) + 0.5 - need + 0.35 * smooth(b[off::COVER_SEAL_START], 1.0, cover)
        - 0.3 * (1.0 - smooth(0.0, b[off::CLOUD_COVER_FADE_IN], cover))
}

/// The cloud over one point of the map: `cloud` 0..1 how surely a strike there sits in cloud (0.5 and up: a solid
/// mass), its own base and top, km, and whether it is a storm's tower.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct Column {
    pub cloud: f32,
    pub base_km: f32,
    pub top_km: f32,
    pub tower: bool,
}

/// The column where the weather map reads `w`: the head of `CloudBase`, without its 3D noise (which moves a cloud's
/// surface by a few hundred metres either way).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn column(b: &[f32], w: [f32; 4]) -> Column {
    let (cover, storm) = (b[off::SKY_COVER], b[off::SKY_STORM]);
    let (base, top) = deck(b);
    if cover <= 0.001 {
        return Column { cloud: 0.0, base_km: base, top_km: top, tower: false };
    }
    let depth = &b[off::CLOUD_DEPTH_KM..off::CLOUD_DEPTH_KM + 3];
    let thick = mix(depth[0], depth[1], cover);
    let ty = &b[off::CLOUD_TYPE..off::CLOUD_TYPE + 4];
    let t = sat(w[2] * ty[0] + ty[1] - ty[2] * smooth(b[off::CLOUD_TYPE_FLATTEN], 1.0, cover) + ty[3] * storm);
    let heaps = kind(smooth(0.35, 0.6, t), b[off::CLOUD_HEAPS]);
    let rolls = kind(smooth(0.1, 0.35, t) * (1.0 - smooth(0.55, 0.8, t)), b[off::CLOUD_ROLLS]);
    let sheets = kind(1.0 - smooth(0.15, 0.4, t), b[off::CLOUD_SHEETS]);
    let cov = above(b, mix(w[1], w[0], b[off::CLOUD_FIELD_MIX]));
    let vh = (cov / 0.38).min(1.05) - (1.0 - heaps) * 1.3;
    let vl = (above(b, w[1]) / 0.2).min(1.3) - (1.0 - rolls.max(sheets)) * 1.6;
    let grown = towering(b);
    let core = w[3] - 1.0 + mix(0.02, 0.36, cover);
    let vt = if grown > 0.0 { (core / 0.22).min(1.2) - (1.0 - grown * smooth(0.05, 0.4, cover)) * 1.6 } else { -2.0 };
    let v = vh.max(vl).max(vt);
    let close = &b[off::CLOUD_LIFT_CLOSE..off::CLOUD_LIFT_CLOSE + 2];
    let rise = &b[off::WEATHER_LIFT..off::WEATHER_LIFT + 2];
    let foot = base + smooth(rise[0], rise[1], w[2]) * b[off::CLOUD_LIFT_KM] * (1.0 - smooth(close[0], close[1], cover));
    let round = b[off::CLOUD_CUMULUS + 1];
    let heap_km = mix(0.45, 1.25, w[3] * w[3]) * mix(0.45, 1.0, sat(cov / 0.4)) * thick * (round + (1.0 - round) * sat(vh));
    let layer_km = b[off::CLOUD_STRATUS + 2] * thick * (0.65 + 0.75 * w[1]);
    let tower = vt >= vh.max(vl);
    let km = if tower { top - base } else if vh >= vl { heap_km } else { layer_km };
    Column { cloud: sat(v), base_km: foot, top_km: foot + km, tower }
}

/// Where the weather map is read for the ground point `at_km` now, km (`CloudField`, SKY_CLOUD_FIELD).
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn on_map(b: &[f32], at_km: [f32; 2]) -> [f32; 2] {
    let f = &b[off::SKY_CLOUD_FIELD..off::SKY_CLOUD_FIELD + 4];
    [f[0] * at_km[0] - f[1] * at_km[1] + f[2], f[1] * at_km[0] + f[0] * at_km[1] + f[3]]
}

/// The ground point the map's `q` lies over now, km.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn off_map(b: &[f32], q: [f32; 2]) -> [f32; 2] {
    let f = &b[off::SKY_CLOUD_FIELD..off::SKY_CLOUD_FIELD + 4];
    let (x, y) = (q[0] - f[2], q[1] - f[3]);
    [f[0] * x + f[1] * y, f[0] * y - f[1] * x]
}

/// The cloud over the ground point `at_km` (the clouds' own km, `cxEye * 0.001` at the eye) now.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn column_at(b: &[f32], at_km: [f32; 2]) -> Column {
    let span = b[off::CLOUD_WEATHER_KM].max(1e-3);
    column(b, weather_field(on_map(b, at_km).map(|x| x / span)))
}

/// The ground point under the middle of the storm tower nearest `at_km`, if one stands within about two of the map's
/// tower cells (15 km at the default CLOUD_WEATHER_KM): the place for a storm's strikes. None while no towers grow.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn tower_near(b: &[f32], at_km: [f32; 2]) -> Option<[f32; 2]> {
    if towering(b) <= 0.0 {
        return None;
    }
    let span = b[off::CLOUD_WEATHER_KM].max(1e-3);
    let n = TOWER_CELLS as f32;
    let i = on_map(b, at_km).map(|x| floor_f32(x / span * n) as i32);
    let mut best: Option<([f32; 2], f32)> = None;
    for y in -2..=2 {
        for x in -2..=2 {
            let c = [i[0] + x, i[1] + y];
            let h = hash3([c[0].rem_euclid(TOWER_CELLS), c[1].rem_euclid(TOWER_CELLS), 9 % TOWER_CELLS]);
            let mid = [(c[0] as f32 + h[0]) / n, (c[1] as f32 + h[1]) / n];
            let bend = bend_at(mid.map(fract));
            let at = off_map(b, [(mid[0] - bend[0] * BEND) * span, (mid[1] - bend[1] * BEND) * span]);
            let d = (at[0] - at_km[0]) * (at[0] - at_km[0]) + (at[1] - at_km[1]) * (at[1] - at_km[1]);
            if best.is_none_or(|(_, far)| d < far) && column_at(b, at).tower {
                best = Some((at, d));
            }
        }
    }
    best.map(|(at, _)| at)
}

/// A float in 0..1 from `seed` and `n`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn rnd(seed: u32, n: u32) -> f32 {
    let v = pcg3([seed, n, 0x5bd1_e995]);
    (v[0] >> 8) as f32 / 16_777_216.0
}

/// Where a strike goes, near `azimuth` (degrees, the storm system's choice): bolts 2..9 km out, sheets 3..14, on a
/// bearing with cloud over it. Bearings and distances are tried from `seed`, near the asked-for bearing first and
/// then all round; the first of them move to a storm tower standing near, where a real storm strikes. A spot with
/// solid cloud is taken at once, else the cloudiest seen if any has cloud worth a strike. None anywhere: `found`
/// false, and the strike is heat lightning at the horizon on `azimuth`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn place(b: &[f32], eye_km: [f32; 2], azimuth: f32, seed: u32, bolt: bool) -> Placement {
    let (base, top) = deck(b);
    let ap = b[off::CLOUD_AP_KM].max(0.1);
    let az0 = if azimuth.is_finite() { azimuth } else { 0.0 };
    let heat = Placement { found: false, azimuth: az0, dist_km: HEAT_KM, base_km: base, top_km: top, cloud: 0.0, haze: exp_f32(-HEAT_KM / ap) };
    if b[off::SKY_COVER] <= 0.001 {
        return heat;
    }
    let (near, far) = if bolt { (2.0, 9.0) } else { (3.0, 14.0) };
    let take = if bolt { 0.5 } else { 0.35 };
    let mut best = Placement { cloud: -1.0, ..heat };
    for n in 0..16u32 {
        let spread = if n < NEAR_TRIES { NEAR_SPREAD } else { 360.0 };
        let az = az0 + (rnd(seed, n * 2) - 0.5) * spread;
        let d = near + (far - near) * rnd(seed, n * 2 + 1);
        let r = az.to_radians();
        let mut at = [sin_f32(r) * d, cos_f32(r) * d];
        if n < TOWER_TRIES
            && let Some(t) = tower_near(b, [eye_km[0] + at[0], eye_km[1] + at[1]])
        {
            // about the tower's middle, not on it, so a storm's strikes do not all come down one channel
            let to = [0, 1].map(|k| t[k] - eye_km[k] + (rnd(seed, 40 + n * 2 + k as u32) - 0.5) * TOWER_JITTER_KM);
            let away = sqrt_f32(to[0] * to[0] + to[1] * to[1]);
            let off_az = fract((azimuth_of(to[0], to[1]) - az0 + 540.0) / 360.0) * 360.0 - 180.0;
            if (near..=far).contains(&away) && off_az.abs() <= NEAR_SPREAD * 0.5 {
                at = to;
            }
        }
        let c = column_at(b, [eye_km[0] + at[0], eye_km[1] + at[1]]);
        let taken = c.cloud >= if c.tower { TOWER_TAKE } else { take };
        if taken || c.cloud > best.cloud {
            let d = sqrt_f32(at[0] * at[0] + at[1] * at[1]).clamp(near, far);
            best = Placement {
                found: true,
                azimuth: azimuth_of(at[0], at[1]),
                dist_km: d,
                base_km: c.base_km,
                top_km: c.top_km,
                cloud: c.cloud,
                haze: exp_f32(-d / ap),
            };
        }
        if taken {
            break;
        }
    }
    if best.cloud >= 0.12 { best } else { heat }
}

/// Degrees clockwise from north of the world direction (`x` east, `y` north).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn azimuth_of(x: f32, y: f32) -> f32 {
    let d = atan2_f32(x, y).to_degrees();
    if d < 0.0 { d + 360.0 } else { d }
}

/// What the engine holds of the storm that is not a line: the area's weather (eased), the strike the storm system fed
/// last, and when the last request was taken. A session carries it across a rebuild.
#[derive(Copy, Clone, Debug, Default)]
pub struct Live {
    /// Cover, storm, rain and snow.
    area_from: [f32; 4],
    area_to: [f32; 4],
    area_start: f64,
    feed: Option<(StrikeFeed, f64)>,
    /// The arrival second of the last `sky.flash` taken as a request.
    pub(super) taken: Option<f64>,
    /// The player's `sky.clouds` (0 low .. 3 photo; none until it is said), and whether photo mode draws the sky.
    pub(super) clouds: Option<u8>,
    pub(super) photo: bool,
}

/// `sky.clouds` until it is said, and the least photo mode draws its clouds at.
const CLOUDS_NORMAL: u8 = 1;
const CLOUDS_PHOTO_LEAST: u8 = 2;
const CLOUDS_MOST: u8 = 3;

impl Live {
    /// The cloud quality drawn now (`SKY_CLOUD_QUALITY`): the player's, and never low or normal in photo mode.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn cloud_quality(&self) -> f32 {
        let q = self.clouds.unwrap_or(CLOUDS_NORMAL).min(CLOUDS_MOST);
        (if self.photo { q.max(CLOUDS_PHOTO_LEAST) } else { q }) as f32
    }

    /// The area's weather is now `v` (cover, storm, rain, snow): eased to over [`AREA_FADE_SECONDS`] from what it shows now.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn set_area(&mut self, v: [f32; 4], now: f64) {
        let v = v.map(sat);
        if v != self.area_to && now.is_finite() {
            self.area_from = self.area(now);
            self.area_to = v;
            self.area_start = now;
        }
    }

    /// The area's cover, storm, rain and snow at `now`.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn area(&self, now: f64) -> [f32; 4] {
        let t = ((now - self.area_start) / AREA_FADE_SECONDS) as f32;
        if !(t < 1.0) {
            return self.area_to;
        }
        let t = sat(t);
        let s = t * t * (3.0 - 2.0 * t);
        [0, 1, 2, 3].map(|i| mix(self.area_from[i], self.area_to[i], s))
    }

    /// The storm system's live strike this frame.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn feed(&mut self, f: StrikeFeed, now: f64) {
        if now.is_finite() && f.power.is_finite() && f.azimuth.is_finite() && f.dist_km.is_finite() && f.height_km.is_finite() {
            self.feed = Some((f, now));
        }
    }

    /// The fed strike, while it is fresh: one not fed again within [`STRIKE_STALE_SECONDS`] is over.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn fed(&self, now: f64) -> Option<StrikeFeed> {
        let (f, at) = self.feed?;
        let age = now - at;
        if (-STRIKE_STALE_SECONDS..=STRIKE_STALE_SECONDS).contains(&age) && f.power > 0.0 { Some(f) } else { None }
    }
}

/// The block's strike fields for `f`: the light, where it is, its kind and colour.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn put_strike(out: &mut [f32], f: &StrikeFeed) {
    out[off::SKY_FLASH_POWER] = f.power.max(0.0);
    out[off::SKY_FLASH_AZIMUTH] = f.azimuth;
    out[off::SKY_STRIKE..off::SKY_STRIKE + 4].copy_from_slice(&[f.dist_km.max(0.0), f.height_km, f.kind.min(KIND_HEAT) as f32, f.spread_km.max(0.0)]);
    out[off::SKY_STRIKE_COL..off::SKY_STRIKE_COL + 4].copy_from_slice(&[f.col[0], f.col[1], f.col[2], f.seed]);
}

/// `sky.flash`'s own strike, when no storm system took it (the storm off): a sheet in the deck on its azimuth, a few km
/// out, the look's colour.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn fallback_strike(b: &[f32], power: f32, azimuth: f32) -> StrikeFeed {
    let (base, top) = deck(b);
    let lin = |c: f32| crate::alloy::pass::env::types::pow_f32(c.max(0.0), 2.2);
    StrikeFeed {
        power,
        azimuth,
        dist_km: 6.0,
        // low in the deck: with towers up, `top` is theirs and most of the layer ends far below it
        height_km: mix(base, top, 0.35).min(base + 1.0),
        kind: KIND_SHEET,
        spread_km: 3.0,
        col: [lin(b[off::LIGHTNING_COL]), lin(b[off::LIGHTNING_COL + 1]), lin(b[off::LIGHTNING_COL + 2])],
        seed: 0.0,
    }
}

/// What the storm system tells the sky each frame (`cxrs_sky_storm_tick`): the second, the area's weather (`kind` 0
/// none, 1 rain, 2 snow; `density` 0..1; `chance` the lightning chance in force, `weather.stormchance` or the
/// area's), and `take` 1 when it can strike now, so a request is taken.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct StormIn {
    pub now: f64,
    pub density: f32,
    pub chance: i32,
    pub kind: u8,
    pub take: u8,
    pub _pad: [u8; 6],
}

/// What the sky tells the storm system back. `on` 1 while the engine draws; then `chance` is the chance to strike at
/// ([`engine_chance`]), else the one it was given. `request` 0 none, else [`WANT_ANY`] + 1, [`WANT_BOLT`] + 1 or
/// [`WANT_SHEET`] + 1, with its power, azimuth (NaN: anywhere) and thunder. `hold` freezes the strike at its peak.
/// The look's lightning: `bolts` share, `thunder` share; `palette` 1 when the look sets its own colours, `peak`
/// and `tail` linear.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct StormOut {
    pub on: u8,
    pub request: u8,
    pub req_thunder: u8,
    pub hold: u8,
    pub chance: i32,
    pub req_power: f32,
    pub req_azimuth: f32,
    pub amount: f32,
    pub bolts: f32,
    pub thunder: f32,
    pub palette: u8,
    pub _pad: [u8; 3],
    pub peak: [f32; 3],
    pub tail: [f32; 3],
}

/// The fields' schema defaults equal `b`'s at `o` for `n` floats.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn is_default(b: &[f32], o: usize, n: usize) -> bool {
    let Some(f) = super::FIELDS.iter().find(|f| f.offset == o) else {
        return false;
    };
    (0..n).all(|i| (b[o + i] - f.defaults[i.min(f.defaults.len() - 1)]).abs() < 1e-4)
}

/// One frame's exchange between the storm system and the sky (see [`StormIn`], [`StormOut`]): the area's weather
/// goes in as cover and storm for the fields no line set; a fresh request comes out (taken when `take`); the chance
/// and the look's lightning come out while the engine draws.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn storm_tick(s: &mut super::SkySession, inp: &StormIn, out: &mut StormOut) {
    *out = StormOut { chance: inp.chance.clamp(0, 100), req_azimuth: f32::NAN, amount: 1.0, bolts: 0.54, thunder: 1.0, ..StormOut::default() };
    let now = if inp.now.is_finite() { inp.now } else { 0.0 };
    let [cover, storm] = area_cover_storm(inp.kind, inp.density, inp.chance as f32);
    let falls = |kind: u8| if inp.kind == kind { sat(inp.density) } else { 0.0 };
    let area = [cover, storm, falls(1), falls(2)];
    s.engine_mut().live_mut().set_area(area, now);
    out.on = s.engine_on() as u8;
    if let Some(r) = s.engine_mut().strike_request(now, inp.take != 0) {
        out.request = r.want + 1;
        out.req_power = r.power;
        out.req_azimuth = r.azimuth.unwrap_or(f32::NAN);
        out.req_thunder = r.thunder as u8;
    }
    out.hold = s.engine().hold() as u8;
    if out.on == 0 {
        return;
    }
    let mut b = [0.0f32; super::SKY_FLOATS];
    if !s.engine().pack(now, &mut b) {
        return;
    }
    let look = look_of(&b);
    let sky = sky_chance(b[off::SKY_STORM], b[off::SKY_COVER], s.engine().storm_set());
    out.chance = engine_chance(inp.chance, sky, look.rate, look.dry);
    out.amount = look.amount;
    out.bolts = sat(look.bolts);
    out.thunder = sat(look.thunder);
    if !is_default(&b, off::LIGHTNING_COL, 3) || !is_default(&b, off::LIGHTNING_AFTERGLOW_COL, 3) {
        let lin = |c: f32| crate::alloy::pass::env::types::pow_f32(c.max(0.0), 2.2);
        out.palette = 1;
        out.peak = look.col.map(lin);
        out.tail = look.afterglow.map(lin);
    }
}

/// Where a strike goes now, in the drawn sky (see [`place`]).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn place_now(s: &super::SkySession, now: f64, eye_km: [f32; 2], azimuth: f32, seed: u32, bolt: bool) -> Placement {
    let mut b = [0.0f32; super::SKY_FLOATS];
    if !s.engine().pack_shown(if now.is_finite() { now } else { 0.0 }, &mut b) {
        return Placement::default();
    }
    place(&b, eye_km, azimuth, seed, bolt)
}