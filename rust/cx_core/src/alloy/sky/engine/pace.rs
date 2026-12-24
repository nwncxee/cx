//! What moves by the sky's clock while photo mode's animation, or a blend of the lines, changes how fast it moves. The shaders place a drifting
//! pattern at its speed times SKY_TIME, which is right only for a speed that never changes: an hour in, easing the
//! wind by a tenth would sweep the whole sky of clouds along by kilometres. So the way each pattern has come is added
//! up here, a frame at a time at the speed of that frame, and what the block gets is that way over the clock: the
//! speed that puts the pattern where it has got to. A speed that has not changed goes through as it is, to the bit.

use crate::alloy::sky::schema_gen::off;
use crate::math::sqrt_f64;

/// The floats that multiply the clock as they stand; the wind, a direction and a speed, is beside them.
const RATES: [usize; 11] = [
    off::CLOUD_BOIL_KMS,
    off::VEINS_CREEP,
    off::VEINS_PULSE,
    off::MOTES_DRIFT,
    off::MOTES_DRIFT + 1,
    off::MOTES_DRIFT + 2,
    off::STAR_TWINKLE_RATES,
    off::STAR_TWINKLE_RATES + 1,
    off::STAR_TWINKLE_RATES + 2,
    off::STAR_TWINKLE_RATES + 3,
    off::TEARS_GLITTER + 2,
];
/// A step of the clock longer than this (s), either way, is a wrap or a gap, not a frame or a clock put right.
const GAP: f64 = 300.0;

/// The speeds a block says before the way come is written over them: the wind's direction and speed, the boil.
#[derive(Copy, Clone)]
pub(super) struct Rates {
    pub blow: [f32; 3],
    pub boil: f32,
    /// The wind that really blows, where the block's is a way come over the clock.
    pub wind: Option<[f32; 3]>,
}

impl Rates {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub(super) fn of(b: &[f32]) -> Self {
        let d = off::CLOUD_WIND_DIR;
        Rates { blow: [b[d], b[d + 1], b[off::CLOUD_WIND_KMS]], boil: b[off::CLOUD_BOIL_KMS], wind: None }
    }
}

#[derive(Clone, Default)]
pub(super) struct Paces {
    /// The speeds as the animation has them now, the wind's direction and speed last.
    rate: [f32; RATES.len()],
    blow: [f32; 3],
    /// The clock at the last frame.
    at: Option<f64>,
    way: [f64; RATES.len()],
    wind: [f64; 2],
    /// This frame's wind, while the block says how far it has come instead.
    pub(super) wind_true: Option<[f32; 3]>,
}

/// Whether `way` is what `rate` alone would have come by `t`, give or take the sum's rounding.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn steady(way: f64, rate: f64, t: f64) -> bool {
    (way - rate * t).abs() <= 1e-9 * (rate * t).abs().max(1e-6)
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn length(v: [f64; 2]) -> f64 {
    sqrt_f64(v[0] * v[0] + v[1] * v[1])
}

impl Paces {
    /// Forget the way come: the next frame starts from its speeds times the clock, as the lines draw.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub(super) fn reset(&mut self) {
        self.at = None;
        self.wind_true = None;
    }

    /// The speeds of a new sky. They stand in `vals` as they are until the clock runs.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub(super) fn take(&mut self, vals: &[f32]) {
        self.rate = RATES.map(|i| vals[i]);
        self.blow = [vals[off::CLOUD_WIND_DIR], vals[off::CLOUD_WIND_DIR + 1], vals[off::CLOUD_WIND_KMS]];
        self.wind_true = None;
    }

    /// Bring every way on to clock `t`, and put the speeds that say it into `vals`. Called every frame, whether the
    /// sky changed or not.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub(super) fn run(&mut self, vals: &mut [f32], t: f64) {
        self.wind_true = None;
        let step = self.at.map(|a| t - a).filter(|s| (-GAP..=GAP).contains(s));
        self.at = Some(t);
        for ((way, &i), &r) in self.way.iter_mut().zip(&RATES).zip(&self.rate) {
            let rate = r as f64;
            *way = step.map_or(rate * t, |s| *way + rate * s);
            vals[i] = if t > 0.0 && !steady(*way, rate, t) { (*way / t) as f32 } else { r };
        }
        let dir = [self.blow[0] as f64, self.blow[1] as f64];
        let speed = self.blow[2] as f64;
        for (way, d) in self.wind.iter_mut().zip(dir) {
            *way = step.map_or(d * speed * t, |s| *way + d * speed * s);
        }
        let (len, reach) = (length(self.wind), length(dir));
        let still = steady(self.wind[0], dir[0] * speed, t) && steady(self.wind[1], dir[1] * speed, t);
        if t > 0.0 && !still && len > 1e-9 && reach > 1e-6 {
            let said = len / (t * reach);
            vals[off::CLOUD_WIND_KMS] = said as f32;
            vals[off::CLOUD_WIND_DIR] = (self.wind[0] / len * reach) as f32;
            vals[off::CLOUD_WIND_DIR + 1] = (self.wind[1] / len * reach) as f32;
            self.wind_true = Some(self.blow);
        } else {
            [vals[off::CLOUD_WIND_DIR], vals[off::CLOUD_WIND_DIR + 1], vals[off::CLOUD_WIND_KMS]] = self.blow;
        }
    }
}
