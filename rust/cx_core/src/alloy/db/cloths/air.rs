//! The air that cloth hangs in: the wind of the area, the gusts of whoever runs past, the blast of a spell.

use alloc::boxed::Box;

use super::Work;
use super::facts::vecs;
use crate::alloy::core::types::WAKE_KIND_WALKER;
use crate::alloy::core::world_impulses::WorldImpulsesCore;
use crate::alloy::db::anim::dangly_mean_wind;
use crate::alloy::db::transforms::V3;
use crate::alloy::scene::{WindSourceRec, wind_eval, wind_point_vector, wind_source_valid};
use crate::alloy::sims::Vec3F;
use crate::math::{clamp_f32, sqrt_f32};

/// Metres a second for one of the area's wind, and for one of a gust's.
const SPEED: f32 = 3.5;
const GUST_SPEED: f32 = 6.0;
/// The longest and the shortest step that the engine has the wind blow in.
const STEP: (f32, f32) = (0.0125, 0.035);
/// How fast a blast goes through cloth, and the wake of a bolt.
const BLAST_SPEED: f32 = 16.0;
const WAKE_SPEED: f32 = 8.5;
/// How far a gust reaches, as the engine has it of whatever moves in the wind.
const GUST_REACH: f32 = 1.0;
/// The wake of somebody who walks: how wide, how long it lasts, its crest, how strong it is, and a jump of the walker that leaves none.
const WAKE: (f32, f32, f32, f32, f32) = (0.90, 1.85, 0.35, 0.65, 3.0);
/// Gusts there is room for.
pub const GUSTS: usize = 4096;
const CELLS: usize = 256;

/// The wind as it blows now. C# ages it, and adds the engine's gusts.
#[derive(Clone, Debug)]
#[repr(C)]
pub struct Wind {
    /// The two fields of noise that it goes from and to, and which of them is the first.
    pub fields: [[f32; CELLS]; 2],
    pub gusts: [WindSourceRec; GUSTS],
    pub first: i32,
    pub gusts_n: i32,
    /// How far it is from the one to the other.
    pub t: f32,
    pub max_yaw: f32,
    pub max_pitch: f32,
    pub base: V3,
    /// Since the session began, and those there was no room for.
    pub added: i64,
    pub dropped: i64,
}

impl Wind {
    /// No wind at all.
    pub fn calm() -> Box<Self> {
        const NONE: WindSourceRec = WindSourceRec { pos: Vec3F { x: 0.0, y: 0.0, z: 0.0 }, radius: 0.0, life: 0.0, strength: 0.0, duration: 0.0 };
        Box::new(Self { fields: [[0.0; CELLS]; 2], gusts: [NONE; GUSTS], first: 0, gusts_n: 0, t: 0.0, max_yaw: 0.0, max_pitch: 0.0, base: [0.0; 3], added: 0, dropped: 0 })
    }

    fn gusts(&self) -> &[WindSourceRec] {
        &self.gusts[..usize::try_from(self.gusts_n).unwrap_or(0).min(GUSTS)]
    }

    /// How far it blows something at `at` in `dt` seconds.
    fn blows(&self, at: V3, dt: f32) -> V3 {
        let from = (self.first & 1) as usize;
        let v = wind_eval(vec(at), dt, &self.fields[from], &self.fields[1 - from], self.t, vec(self.base), self.max_yaw, self.max_pitch, self.gusts());
        [v.x, v.y, v.z]
    }

    /// The gusts alone.
    fn gust_at(&self, at: V3) -> V3 {
        let v = wind_point_vector(vec(at), self.gusts());
        [v.x, v.y, v.z]
    }

    /// A gust around `at` for `life` seconds.
    pub fn add(&mut self, at: V3, reach: f32, life: f32, strength: f32) {
        if !wind_source_valid(vec(at), reach, life, strength) {
            return;
        }
        let Some(to) = usize::try_from(self.gusts_n).ok().and_then(|n| self.gusts.get_mut(n)) else {
            self.dropped += 1;
            return;
        };
        *to = WindSourceRec { pos: vec(at), radius: reach, life, strength, duration: life };
        self.gusts_n += 1;
        self.added += 1;
    }
}

fn vec(v: V3) -> Vec3F {
    vecs(&[v])[0]
}

fn finite(v: V3) -> V3 {
    if v.iter().all(|c| c.is_finite()) { v } else { [0.0; 3] }
}

fn plus(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

/// The clock and the wind that all cloth in the open has in a walk.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Hoisted {
    pub clock: f32,
    pub mean: V3,
}

impl Work {
    /// The air clock: it begins anew every hour, as that of the shaders does.
    fn clock(&mut self) -> f32 {
        if !self.view.pinned.is_nan() {
            return self.view.pinned;
        }
        let hour = self.at.tick_rate.saturating_mul(3600).max(1);
        ((self.ticks() % hour) as f64 / self.at.tick_rate as f64) as f32
    }

    /// The area's wind, or the breeze there is where it has less, in metres a second. Without a wind to follow the breeze turns slowly.
    fn mean(&self, windy: bool, clock: f32) -> V3 {
        if !windy {
            return [0.0; 3];
        }
        let base = self.at.wind(&self.view).map_or([0.0; 3], |w| w.base);
        let v = dangly_mean_wind(windy, self.view.interior != 0, base[0], base[1], self.view.breeze, clock, SPEED);
        [v.x, v.y, v.z]
    }

    /// The air clock and the wind in walk `frame`.
    pub(super) fn air(&mut self, windy: bool, frame: i32) -> (f32, V3) {
        let pinned = self.view.pinned;
        if !pinned.is_nan() {
            return (pinned, self.mean(windy, pinned));
        }
        if self.view.air_frame != frame {
            let clock = self.clock();
            self.hoisted = Hoisted { clock, mean: self.mean(true, clock) };
            self.view.air_frame = frame;
        }
        (self.hoisted.clock, if windy { self.hoisted.mean } else { [0.0; 3] })
    }

    /// How fast a blast moves cloth at `at`; nothing when there is none.
    fn blast(&self, at: V3) -> Option<V3> {
        let core: &WorldImpulsesCore = self.at.impulses(&self.view)?;
        let gain = self.view.cloth_gain;
        Some(if gain > 0.0 { core.sample_field(at, BLAST_SPEED * gain, WAKE_SPEED * gain, false, 0, 0) } else { [0.0; 3] })
    }

    /// The gusts and blasts at `at`, in metres a second.
    pub(super) fn push(&self, at: V3, windy: bool) -> V3 {
        if !windy {
            return [0.0; 3];
        }
        let mut v = self.at.wind(&self.view).map_or([0.0; 3], |w| w.gust_at(at).map(|c| c * GUST_SPEED));
        if let Some(blast) = self.blast(at) {
            v = plus(v, blast);
        }
        finite(v)
    }

    /// The wind at `at` as the engine has it, with the blasts.
    pub(super) fn wind(&self, at: V3, dt: f32, windy: bool) -> V3 {
        if !windy {
            return [0.0; 3];
        }
        let dt = if dt.is_nan() { dt } else { clamp_f32(dt, STEP.0, STEP.1) };
        let mut v = self.at.wind(&self.view).map_or([0.0; 3], |w| w.blows(at, dt));
        if let Some(blast) = self.blast(at) {
            v = plus(v, blast.map(|c| c * (1.0 / GUST_SPEED)));
        }
        finite(v)
    }

    /// Something that wind moves went from `was` to `now`: the gust it makes, as strong as `strength`.
    pub fn stirs(&mut self, was: V3, now: V3, strength: f32) {
        let d = [now[0] - was[0], now[1] - was[1], now[2] - was[2]];
        if self.view.wind_owned != 0 {
            // SAFETY: the one wind there is, which C# does not touch while this is in a call.
            if let Some(w) = unsafe { self.at.wind.as_mut() } {
                w.add(now, GUST_REACH, sqrt_f32(d[0] * d[0] + d[1] * d[1] + d[2] * d[2]), strength);
            }
            self.view.stirred += 1;
        }
    }

    /// Somebody walked from `was` to `now`, which leaves a wake.
    pub fn wakes(&mut self, was: V3, now: V3) {
        // SAFETY: the one there is, which C# does not touch while this is in a call.
        if let Some(c) = unsafe { self.at.impulses.as_mut() } {
            c.add_wake(self.view.wakes != 0, was, now, WAKE.0, WAKE.1, [0.0; 3], WAKE.2, WAKE.3, WAKE_KIND_WALKER, WAKE.4);
        }
    }
}
