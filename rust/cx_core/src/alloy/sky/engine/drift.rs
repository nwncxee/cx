//! What is carried along through the sky: the clouds by `sky.wind`, and a shower's meteors by their count. Each goes
//! by a way added up from its speed, in closed form from the moment its line came, so a change of speed never moves
//! what already hangs there, every client works out the same way, and a player who joins late is told the way so far.

use super::over::{eased, short_way};
use super::wrap;
use crate::alloy::sky::schema_gen::off;
use crate::math::{sin_f64, sqrt_f64};

const DEG: f64 = core::f64::consts::PI / 180.0;
/// The way the weather map's cloud streets run, unit: the map lies with them along the wind (cx_se_weather.glsl).
const STREET: [f64; 2] = [5.0 / 13.0, 12.0 / 13.0];
/// A line whose way is further than this from what is shown (km) moves the clouds there at once: they are another sky.
const SNAP_KM: f64 = 3.0;
/// ...and nearer, over at least this long.
const SETTLE_SECONDS: f64 = 30.0;
/// The speed rain falls at (m/s): the wind over it is how far it slants.
const FALL_MS: f64 = 9.0;
const SLANT_MOST: f64 = 1.5;

/// The area under a smoothstep from 0 to `u` (0..1).
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn under_ease(u: f64) -> f64 {
    u * u * u * (1.0 - 0.5 * u)
}

/// How far something has come `t` seconds into easing its speed from `a` to `b` over `fade`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub(super) fn come(a: f64, b: f64, t: f64, fade: f64) -> f64 {
    let t = t.max(0.0);
    if fade <= 0.0 {
        return b * t;
    }
    if t < fade { a * t + (b - a) * fade * under_ease(t / fade) } else { a * t + (b - a) * (t - 0.5 * fade) }
}

/// `sky.wind`: the way the clouds go (degrees clockwise from north, where the wind blows TO) and how fast (km/s), from
/// one to the other over `fade` seconds from `start`.
#[derive(Copy, Clone, Debug, PartialEq)]
pub(super) struct Wind {
    pub was: [f64; 2],
    pub to: [f64; 2],
    pub start: f64,
    pub fade: f64,
    /// The way the clouds have come at `start`, km.
    pub way: f64,
    /// How far what showed at `start` lay ahead of that, which settles away.
    pub ahead: f64,
}

/// The wind at one moment.
#[derive(Copy, Clone, Debug, PartialEq)]
pub(super) struct Blow {
    pub toward: f64,
    pub kms: f64,
    pub way: f64,
    /// Radians a second the bearing turns.
    pub turn: f64,
}

impl Wind {
    /// The line's wind, taken over from `old` at `now`. `way` is the server's word on how far the clouds have come.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub(super) fn new(to: [f64; 2], was: Option<[f64; 2]>, way: Option<f64>, fade: f64, old: Option<&Wind>, now: f64) -> Self {
        let shown = old.map(|w| w.at(now));
        let was = was.or(shown.map(|b| [b.toward, b.kms])).unwrap_or(to);
        let here = shown.map(|b| b.way);
        let true_way = way.or(here).unwrap_or(0.0);
        let ahead = here.map_or(0.0, |h| h - true_way);
        Wind { was, to, start: now, fade, way: true_way, ahead: if ahead.abs() <= SNAP_KM { ahead } else { 0.0 } }
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub(super) fn at(&self, now: f64) -> Blow {
        let t = (now - self.start).max(0.0);
        let u = if self.fade > 0.0 { (t / self.fade).min(1.0) } else { 1.0 };
        let s = u * u * (3.0 - 2.0 * u);
        let round = short_way(self.was[0], self.to[0]);
        let settle = self.fade.max(SETTLE_SECONDS);
        let v = (t / settle).min(1.0);
        let rate = |u: f64, over: f64| if u < 1.0 && over > 0.0 { 6.0 * u * (1.0 - u) / over } else { 0.0 };
        Blow {
            toward: wrap(self.was[0] + round * s, 360.0),
            kms: self.was[1] + (self.to[1] - self.was[1]) * s - self.ahead * rate(v, settle),
            way: self.way + come(self.was[1], self.to[1], t, self.fade) + self.ahead * (1.0 - v * v * (3.0 - 2.0 * v)),
            turn: round * DEG * rate(u, self.fade),
        }
    }
}

/// How the clouds lie on their map and move over it, as the block says it (SKY_CLOUD_FIELD, SKY_CLOUD_PACE,
/// SKY_CLOUD_LEAN.xy).
pub(super) struct Lie {
    pub field: [f32; 4],
    pub pace: [f32; 4],
    pub lean: [f32; 2],
}

/// The wind `b`, its map turned so the streets run along it: the clouds then go down the map however the wind turns, and
/// one number, how far, places them all.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub(super) fn laid(b: &Blow, boil: f32) -> Lie {
    let a = b.toward * DEG;
    let go = [sin_f64(a), sin_f64(a + core::f64::consts::FRAC_PI_2)];
    let (c, s) = (go[0] * STREET[0] + go[1] * STREET[1], go[0] * STREET[1] - go[1] * STREET[0]);
    Lie {
        field: [c as f32, s as f32, (-STREET[0] * b.way) as f32, (-STREET[1] * b.way) as f32],
        // as the bearing goes clockwise the point it lays along the streets goes round the other way, by as much
        pace: [(-STREET[0] * b.kms) as f32, (-STREET[1] * b.kms) as f32, boil, b.turn as f32],
        lean: [-STREET[0] as f32, -STREET[1] as f32],
    }
}

/// With no `sky.wind`: the map unturned, sliding by the look's own wind times the sky's clock.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub(super) fn still(dir: [f32; 2], kms: f32, boil: f32, field: [f32; 2]) -> Lie {
    Lie { field: [1.0, 0.0, field[0], field[1]], pace: [dir[0] * kms, dir[1] * kms, boil, 0.0], lean: dir }
}

/// Write `l` and how far the noise has boiled into the block.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub(super) fn put(out: &mut [f32], l: &Lie, boiled: f32) {
    out[off::SKY_CLOUD_FIELD..off::SKY_CLOUD_FIELD + 4].copy_from_slice(&l.field);
    out[off::SKY_CLOUD_PACE..off::SKY_CLOUD_PACE + 4].copy_from_slice(&l.pace);
    out[off::SKY_CLOUD_LEAN..off::SKY_CLOUD_LEAN + 3].copy_from_slice(&[l.lean[0], l.lean[1], boiled]);
}

/// How far falling rain slants in the wind the block says, the tangent of the angle.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub(super) fn slant(out: &[f32]) -> f32 {
    let (x, y) = (out[off::SKY_CLOUD_PACE] as f64, out[off::SKY_CLOUD_PACE + 1] as f64);
    (sqrt_f64(x * x + y * y) * 1000.0 / FALL_MS).min(SLANT_MOST) as f32
}

/// `sky.meteors`: how many fall a second, from one rate to the other over `fade` seconds, and how many had fallen at
/// `start`. Meteor `n` is the same on every client that counts the same.
#[derive(Copy, Clone, Debug, PartialEq)]
pub(super) struct Shower {
    pub was: f64,
    pub to: f64,
    pub start: f64,
    pub fade: f64,
    pub count: f64,
    pub light: [f32; 2],
    pub radiant: Option<[f64; 3]>,
    pub seed: f32,
}

/// The count starts over here (METEOR_ROUND in cx_se_night.glsl): far past what one sky shows at once, and small enough
/// for a float to hold a slow shower's fraction to a millisecond.
const COUNT_ROUND: f64 = 256.0;

impl Shower {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub(super) fn rate(&self, now: f64) -> f64 {
        self.was + (self.to - self.was) * eased(now, self.start, self.fade, false) as f64
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub(super) fn light(&self, now: f64) -> f32 {
        self.light[0] + (self.light[1] - self.light[0]) * eased(now, self.start, self.fade, false)
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub(super) fn count(&self, now: f64) -> f64 {
        self.count + come(self.was, self.to, now - self.start, self.fade)
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub(super) fn put(&self, now: f64, out: &mut [f32]) {
        let at = off::SKY_METEORS;
        out[at..at + 4].copy_from_slice(&[
            wrap(self.count(now), COUNT_ROUND) as f32,
            self.rate(now) as f32,
            self.light(now),
            self.seed,
        ]);
        let r = self.radiant.unwrap_or([0.0, 0.0, 1.0]);
        let given = if self.radiant.is_some() { 1.0 } else { 0.0 };
        out[off::SKY_RADIANT..off::SKY_RADIANT + 4].copy_from_slice(&[r[0] as f32, r[1] as f32, r[2] as f32, given]);
    }
}
