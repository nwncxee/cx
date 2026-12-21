//! The designed room reverb (`sound.reverb` = Room (smooth), docs/audio.md): the simulation only says how long the
//! space rings in three bands, and a reverb built to sound good -- dense, diffuse, darker than the dry sound, with a
//! pre-delay -- makes the sound. A ray-traced impulse response convolved directly is physically right and still
//! unpleasant: with one material an area and a few thousand rays it is sparse and rings metallic.

use super::sound_presets::EaxReverb;
use crate::math::{exp_f32, sqrt_f32};

/// `sound.reverb`'s value for this mode (as `CxaConfig::reflections` carries it).
pub const REVERB_DESIGNED: i32 = 4;

/// The gap between a sound and its first echo. It keeps the dry sound's attack clear of the wet one, which is most
/// of what makes a reverb read as a room around the sound instead of a smear over it.
pub const PRE_DELAY: f32 = 0.020;
/// Seconds over which the reverb follows a change of the simulated space: a doorway is a glide, not a cut.
pub const FOLLOW_SECONDS: f32 = 0.75;

const DECAY_MIN: f32 = 0.2;
/// Past this the tail only blurs speech and combat; a cave reads as a cave well before it.
const DECAY_MAX: f32 = 3.5;
/// Under this decay the space is open (the rays left it): the late field fades out below, to nothing at DECAY_MIN.
const OPEN_BELOW: f32 = 0.5;

/// How long the space rings: the mid band's RT60, and the low and high bands' as ratios of it.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Decay {
    pub time: f32,
    pub hf_ratio: f32,
    pub lf_ratio: f32,
}

#[inline]
fn clamp(x: f32, lo: f32, hi: f32) -> f32 {
    if x < lo {
        lo
    } else if x > hi {
        hi
    } else {
        x
    }
}

/// The decay a simulated RT60 (seconds; low, mid, high band) asks for, kept inside what sounds good: the highs never
/// outlast the mids, the lows stay within 30% of them. `None` when the simulation has no answer (a band that is not
/// a positive finite number).
pub fn decay_of(rt60: [f32; 3]) -> Option<Decay> {
    if !rt60.iter().all(|t| t.is_finite() && *t > 0.0) {
        return None;
    }
    let time = clamp(rt60[1], DECAY_MIN, DECAY_MAX);
    Some(Decay {
        time,
        hf_ratio: clamp(rt60[2] / rt60[1], 0.3, 1.0),
        lf_ratio: clamp(rt60[0] / rt60[1], 0.7, 1.3),
    })
}

/// `cur` moved toward `target` by `dt` seconds of a FOLLOW_SECONDS time constant.
pub fn follow(cur: Decay, target: Decay, dt: f32) -> Decay {
    let k = if dt > 0.0 { 1.0 - exp_f32(-dt / FOLLOW_SECONDS) } else { 0.0 };
    Decay {
        time: cur.time + (target.time - cur.time) * k,
        hf_ratio: cur.hf_ratio + (target.hf_ratio - cur.hf_ratio) * k,
        lf_ratio: cur.lf_ratio + (target.lf_ratio - cur.lf_ratio) * k,
    }
}

/// Whether `a` and `b` differ by enough to be worth a parameter update: 2% of the decay or 0.02 of a ratio.
pub fn moved(a: Decay, b: Decay) -> bool {
    let d = |x: f32, y: f32| if x > y { x - y } else { y - x };
    d(a.time, b.time) > 0.02 * a.time || d(a.hf_ratio, b.hf_ratio) > 0.02 || d(a.lf_ratio, b.lf_ratio) > 0.02
}

/// The reverb for a space that rings like `d`. Everything but the decay is fixed by design: full density and
/// diffusion (no flutter, no metallic ring), highs rolled off, quiet early reflections behind PRE_DELAY. The late
/// field's level falls with the square root of the decay, so a long tail is not also a loud one, and fades out as
/// the space opens up.
pub fn designed(d: Decay) -> EaxReverb {
    let open = clamp((d.time - DECAY_MIN) / (OPEN_BELOW - DECAY_MIN), 0.0, 1.0);
    let level = clamp(sqrt_f32(1.2 / d.time), 0.5, 1.0);
    EaxReverb {
        density: 1.0,
        diffusion: 1.0,
        gain: 0.32,
        gain_hf: 0.7,
        gain_lf: 1.0,
        decay_time: d.time,
        decay_hf_ratio: d.hf_ratio,
        decay_lf_ratio: d.lf_ratio,
        reflections_gain: 0.1 * open,
        reflections_delay: PRE_DELAY,
        reflections_pan: [0.0; 3],
        late_reverb_gain: 1.26 * level * open,
        late_reverb_delay: 0.011,
        late_reverb_pan: [0.0; 3],
        echo_time: 0.25,
        echo_depth: 0.0,
        modulation_time: 0.25,
        modulation_depth: 0.0,
        air_absorption_gain_hf: 0.994,
        hf_reference: 5000.0,
        lf_reference: 250.0,
        room_rolloff_factor: 0.0,
        decay_hf_limit: true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-4
    }

    /// Oracle: the ratios by hand -- 0.9/1.5 = 0.6, 1.8/1.5 = 1.2 -- and the clamps' own bounds.
    #[test]
    fn a_simulated_rt60_becomes_a_decay_inside_its_bounds() {
        let d = decay_of([1.8, 1.5, 0.9]).unwrap();
        assert!(near(d.time, 1.5) && near(d.hf_ratio, 0.6) && near(d.lf_ratio, 1.2));
        let bright = decay_of([0.5, 1.0, 2.0]).unwrap();
        assert!(near(bright.hf_ratio, 1.0) && near(bright.lf_ratio, 0.7), "highs never outlast mids");
        assert!(near(decay_of([9.0, 9.0, 9.0]).unwrap().time, 3.5));
        assert!(near(decay_of([0.1, 0.1, 0.1]).unwrap().time, 0.2));
        assert_eq!(decay_of([1.0, 0.0, 1.0]), None);
        assert_eq!(decay_of([1.0, f32::NAN, 1.0]), None);
        assert_eq!(decay_of([1.0, 1.0, f32::INFINITY]), None);
    }

    /// Oracle: one time constant covers 1 - 1/e = 63.2% of a step.
    #[test]
    fn the_reverb_follows_a_change_over_its_time_constant() {
        let a = Decay { time: 1.0, hf_ratio: 0.5, lf_ratio: 1.0 };
        let b = Decay { time: 3.0, hf_ratio: 0.9, lf_ratio: 1.2 };
        let d = follow(a, b, FOLLOW_SECONDS);
        assert!((d.time - (1.0 + 2.0 * 0.632_12)).abs() < 1e-3);
        assert!((d.hf_ratio - (0.5 + 0.4 * 0.632_12)).abs() < 1e-3);
        assert_eq!(follow(a, b, 0.0), a);
        assert!(!moved(a, Decay { time: 1.01, ..a }) && moved(a, Decay { time: 1.03, ..a }));
        assert!(moved(a, Decay { hf_ratio: 0.53, ..a }) && moved(a, Decay { lf_ratio: 0.97, ..a }));
    }

    /// Oracle: efx.h's legal ranges for the EAX reverb's properties, read from the header.
    #[test]
    fn every_designed_reverb_is_inside_efx_ranges() {
        for rt in [[0.1, 0.1, 0.1], [0.4, 0.35, 0.2], [1.8, 1.5, 0.9], [20.0, 20.0, 20.0]] {
            let r = designed(decay_of(rt).unwrap());
            assert!((0.1..=20.0).contains(&r.decay_time));
            assert!((0.1..=2.0).contains(&r.decay_hf_ratio) && (0.1..=2.0).contains(&r.decay_lf_ratio));
            assert!((0.0..=3.16).contains(&r.reflections_gain) && (0.0..=0.3).contains(&r.reflections_delay));
            assert!((0.0..=10.0).contains(&r.late_reverb_gain) && (0.0..=0.1).contains(&r.late_reverb_delay));
            assert!((0.0..=1.0).contains(&r.gain) && (0.0..=1.0).contains(&r.gain_hf));
        }
    }

    /// Oracle: by hand -- sqrt(1.2 / 2.7) = 0.6667 of 1.26; an open space (decay at its floor) has no late field.
    #[test]
    fn a_long_tail_is_quieter_and_an_open_space_is_dry() {
        let long = designed(Decay { time: 2.7, hf_ratio: 0.6, lf_ratio: 1.0 });
        assert!((long.late_reverb_gain - 1.26 * 0.666_67).abs() < 1e-3);
        let short = designed(Decay { time: 0.8, hf_ratio: 0.6, lf_ratio: 1.0 });
        assert!(near(short.late_reverb_gain, 1.26));
        let open = designed(decay_of([0.1, 0.1, 0.1]).unwrap());
        assert_eq!((open.late_reverb_gain, open.reflections_gain), (0.0, 0.0));
        assert!(near(long.reflections_delay, PRE_DELAY));
    }
}
