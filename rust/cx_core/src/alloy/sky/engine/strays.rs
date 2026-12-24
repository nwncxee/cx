//! Where the strays stand: stars that creep about the place they belong, by the sky's clock and nothing else, so every
//! client sees the same sky and one who joins late finds them where the rest do. A round takes a whole share of the
//! clock's day, so nothing jumps where the clock starts over.

use super::{TAU, wrap};
use crate::alloy::sky::schema_gen::off;
use crate::math::{sin_f64, sqrt_f64};

/// The most strays the arrays hold.
const MOST: usize = 16;
const DEG: f64 = core::f64::consts::PI / 180.0;
const DAY_MINUTES: f64 = 1440.0;
const DAY_SECONDS: f64 = 86400.0;
/// The furthest a stray gets from its place, degrees.
const FAR: f64 = 30.0;
/// What sets each stray on a round of its own.
const APART: f64 = 2.399963;

/// How far stray `i` stands from its place across and up, as shares of its reach (never more than the whole of it), a
/// share `turn` (radians) through its round: a loop that crosses itself, and no two rounds alike.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn creep(i: usize, turn: f64) -> [f64; 2] {
    let p = APART * i as f64;
    let s = |k: f64, by: f64| sin_f64(wrap(k * turn + by, TAU));
    [
        0.62 * s(1.0, p) + 0.28 * s(2.0, 1.7 * p + 0.8) + 0.1 * s(3.0, 2.3 * p),
        0.42 * s(1.0, p + 1.97) + 0.2 * s(2.0, 0.9 * p) + 0.12 * s(3.0, 1.1 * p + 2.0),
    ]
}

/// Write where every stray of the packed block stands (SKY_STRAYS).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub(super) fn put(out: &mut [f32]) {
    let cos = |a: f64| sin_f64(a + core::f64::consts::FRAC_PI_2);
    let n = if out[off::STRAYS] > 0.0 { (out[off::STRAYS_COUNT] as usize).min(MOST) } else { 0 };
    let share = out[off::SKY_TIME] as f64 / DAY_SECONDS;
    for i in 0..n {
        let [x, y] = [out[off::STRAYS_PLACE + 2 * i] as f64, out[off::STRAYS_PLACE + 2 * i + 1] as f64];
        let far = (out[off::STRAYS_ROAM + 2 * i] as f64).min(FAR) * DEG;
        let minutes = out[off::STRAYS_ROAM + 2 * i + 1] as f64;
        let rounds = if minutes > 0.0 { (DAY_MINUTES / minutes + 0.5).max(1.0) as u32 as f64 } else { 0.0 };
        let [across, up] = if rounds > 0.0 { creep(i, wrap(rounds * share, 1.0) * TAU) } else { [0.0; 2] };
        // the chart's own place (SkyArtDir), and the sky's flat there
        let (az, el) = ((x / 10.0 - 0.5) * TAU, y * core::f64::consts::PI / 5.0);
        let (sa, ca) = (sin_f64(wrap(az, TAU)), cos(wrap(az, TAU)));
        let (se, ce) = (sin_f64(wrap(el, TAU)), cos(wrap(el, TAU)));
        let (e, u) = (far * across, far * up);
        let v = [
            ce * ca - sa * e - se * ca * u,
            ce * sa + ca * e - se * sa * u,
            se + ce * u,
        ];
        let len = sqrt_f64(v[0] * v[0] + v[1] * v[1] + v[2] * v[2]);
        let at = off::SKY_STRAYS + 4 * i;
        for (o, c) in out[at..at + 3].iter_mut().zip(v) {
            *o = (c / len) as f32;
        }
    }
}
