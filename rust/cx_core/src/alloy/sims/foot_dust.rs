//! Pure `#![no_std]` + `alloc` simulation for Alloy's layered 3D footstep dust and sand puffs.
//!
//! Replaces stock `fx_step_dust`'s flat `Billboard_to_World_Z` pancakes with a two-layer physical
//! micro-plume per footfall:
//! - Soft 3D billowing dust/sand wisps (`FOOT_DUST_PART_WISP = 7.0`) that puff briskly off the
//!   heel, brake under aerodynamic drag, curl gently, drift with area wind, and dissolve cleanly.
//! - Crisp ballistic soil/sand grit grains (`FOOT_DUST_PART_GRIT = 8.0`) that kick out along
//!   short parabolic arcs and drop back to the ground plane, immediately conveying whether the
//!   surface is dusty earth or loose sand.

use alloc::vec;
use alloc::vec::Vec;

use crate::math::scalar::{cos_f32, exp_f32, sin_f32, sqrt_f32};

/// Surface kind: dry dirt / dusty earth.
pub const FOOT_DUST_KIND_DIRT: u8 = 0;
/// Surface kind: dry sand.
pub const FOOT_DUST_KIND_SAND: u8 = 1;

/// `cx_airpart_v` / `cx_airpart_f` particle kind for soft 3D footstep dust/sand wisps.
pub const FOOT_DUST_PART_WISP: f32 = 7.0;
/// `cx_airpart_v` / `cx_airpart_f` particle kind for ballistic dirt/sand grit grains.
pub const FOOT_DUST_PART_GRIT: f32 = 8.0;

/// Maximum live footstep dust particles (wisps + grit across nearby walkers).
pub const MAX_FOOT_DUST: usize = 512;

/// Wetness band over which dry dust tapers smoothly to zero (wet ground splashes instead).
pub const FOOT_DUST_WET_LO: f32 = 0.05;
pub const FOOT_DUST_WET_HI: f32 = 0.30;

const TAU: f32 = 6.283_185_5;

/// Hardware-rasterized air particle record layout matching `AirPartRec` (`cx_airpart_v`, 64 bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FootDustPackedRec {
    /// `xyz` = world position, `w` = radius in metres.
    pub pos_size: [f32; 4],
    /// `xyz` = world velocity, `w` = `cx_airpart` kind (`7.0` wisp, `8.0` grit).
    pub vel_kind: [f32; 4],
    /// `rgb` = linear base albedo, `a` = opacity (`0..1`).
    pub tint_alpha: [f32; 4],
    /// `x` = roll radians, `y` = normalized age (`0..1`), `z` = seed (`0..1`),
    /// `w` = sandiness (`0.0` dirt, `1.0` sand).
    pub rot_phase: [f32; 4],
}

#[derive(Clone, Copy, Debug, Default)]
struct DustParticle {
    pos: [f32; 3],
    vel: [f32; 3],
    floor_z: f32,
    age: f32,
    life: f32,
    radius_start: f32,
    radius_end: f32,
    alpha_peak: f32,
    roll: f32,
    spin: f32,
    seed: f32,
    tint: [f32; 3],
    drag: f32,
    gravity: f32,
    wind_follow: f32,
    is_grit: bool,
    is_sand: bool,
    alive: bool,
}

/// Fixed-capacity pool of live footstep dust wisps and ballistic grit grains.
pub struct FootDustSim {
    slots: Vec<DustParticle>,
    live: usize,
    rng: u32,
}

impl Default for FootDustSim {
    fn default() -> Self {
        Self::new()
    }
}

impl FootDustSim {
    /// Create an empty simulation pool with fixed capacity `MAX_FOOT_DUST`.
    pub fn new() -> Self {
        Self {
            slots: vec![DustParticle::default(); MAX_FOOT_DUST],
            live: 0,
            rng: 0x5A17_D057,
        }
    }

    /// Clear all live particles (area edge or knob turned off).
    pub fn clear(&mut self) {
        for p in &mut self.slots {
            p.alive = false;
        }
        self.live = 0;
    }

    /// Current live particle count.
    #[inline]
    pub fn live_count(&self) -> usize {
        self.live
    }

    /// Smooth dryness factor in `0..=1`: full dry below `FOOT_DUST_WET_LO`, zero above `FOOT_DUST_WET_HI`.
    #[inline]
    pub fn dryness(wetness: f32) -> f32 {
        if !wetness.is_finite() || wetness <= FOOT_DUST_WET_LO {
            return 1.0;
        }
        if wetness >= FOOT_DUST_WET_HI {
            return 0.0;
        }
        let t = (wetness - FOOT_DUST_WET_LO) / (FOOT_DUST_WET_HI - FOOT_DUST_WET_LO);
        let s = t * t * (3.0 - 2.0 * t);
        1.0 - s
    }

    /// Emit one footfall's layered dust wisps and ballistic grit grains at `pos`.
    #[allow(clippy::too_many_arguments)]
    pub fn emit_step(
        &mut self,
        pos: [f32; 3],
        heading: [f32; 2],
        surface_kind: u8,
        intensity: f32,
        scale: f32,
        wetness: f32,
    ) {
        if !pos[0].is_finite()
            || !pos[1].is_finite()
            || !pos[2].is_finite()
            || !intensity.is_finite()
            || intensity <= 0.0
        {
            return;
        }
        let dry = Self::dryness(wetness);
        let eff = clamp01(intensity * dry);
        if eff <= 0.01 {
            return;
        }
        let sc = if scale.is_finite() {
            clamp_f32(scale, 0.55, 1.80)
        } else {
            1.0
        };
        let (hx, hy) = unit_heading(heading);
        let (rx, ry) = (hy, -hx);
        let is_sand = surface_kind == FOOT_DUST_KIND_SAND;

        // Mix the foot's position into the RNG stream so simultaneous steps vary organically.
        let mix = pos[0].to_bits().wrapping_mul(0x9E37_79B1)
            ^ pos[1].to_bits().wrapping_mul(0x85EB_CA77)
            ^ pos[2].to_bits().wrapping_mul(0xC2B2_AE3D);
        self.rng ^= mix | 1;

        let wisp_count = if is_sand {
            (2.0 + 2.5 * eff + 0.5) as usize
        } else {
            (2.0 + 3.0 * eff + 0.5) as usize
        };
        let grit_count = if is_sand {
            (5.0 + 7.5 * eff + 0.5) as usize
        } else {
            (3.0 + 4.0 * eff + 0.5) as usize
        };

        // Layer 1: soft 3D curling dust/sand wisps
        for i in 0..wisp_count {
            let ang = ((i as f32) + self.next_f32()) * (TAU / (wisp_count.max(1) as f32));
            let ca = cos_f32(ang);
            let sa = sin_f32(ang);
            let rad_off = (0.035 + 0.075 * self.next_f32()) * sc;
            let ox = (rx * ca + hx * sa) * rad_off;
            let oy = (ry * ca + hy * sa) * rad_off;
            let oz = (0.030 + 0.040 * self.next_f32()) * sc;

            let back_spd = (0.24 + 0.34 * self.next_f32()) * sc;
            let out_spd = (0.14 + 0.26 * self.next_f32()) * sc;
            let up_spd = if is_sand {
                (0.14 + 0.20 * self.next_f32()) * sc
            } else {
                (0.18 + 0.24 * self.next_f32()) * sc
            };

            let vx = -hx * back_spd + (rx * ca + hx * sa) * out_spd;
            let vy = -hy * back_spd + (ry * ca + hy * sa) * out_spd;

            let tone = self.next_f32();
            let tint = if is_sand {
                lerp3([0.22, 0.175, 0.105], [0.32, 0.255, 0.155], tone)
            } else {
                lerp3([0.105, 0.082, 0.058], [0.175, 0.138, 0.096], tone)
            };

            let (life, r0, r1, alpha, grav, drag) = if is_sand {
                (
                    0.42 + 0.30 * self.next_f32(),
                    (0.050 + 0.025 * self.next_f32()) * sc,
                    (0.145 + 0.075 * self.next_f32()) * sc,
                    (0.18 + 0.10 * self.next_f32()) * eff,
                    -0.24,
                    4.2 + 1.0 * self.next_f32(),
                )
            } else {
                (
                    0.52 + 0.34 * self.next_f32(),
                    (0.058 + 0.030 * self.next_f32()) * sc,
                    (0.175 + 0.085 * self.next_f32()) * sc,
                    (0.20 + 0.11 * self.next_f32()) * eff,
                    -0.11,
                    3.8 + 1.1 * self.next_f32(),
                )
            };

            let roll = self.next_f32() * TAU;
            let spin = (self.next_f32() - 0.5) * 1.4;
            let seed = self.next_f32();

            self.insert(DustParticle {
                pos: [pos[0] + ox, pos[1] + oy, pos[2] + oz],
                vel: [vx, vy, up_spd],
                floor_z: pos[2],
                age: 0.0,
                life,
                radius_start: r0,
                radius_end: r1,
                alpha_peak: alpha,
                roll,
                spin,
                seed,
                tint,
                drag,
                gravity: grav,
                wind_follow: if is_sand { 0.40 } else { 0.55 },
                is_grit: false,
                is_sand,
                alive: true,
            });
        }

        // Layer 2: crisp ballistic sand / soil grit grains
        for _ in 0..grit_count {
            // Bias launch behind and to the sides of the foot strike.
            let spread = (self.next_f32() - 0.5) * 2.5;
            let ca = cos_f32(spread);
            let sa = sin_f32(spread);
            let dir_x = -hx * ca + rx * sa;
            let dir_y = -hy * ca + ry * sa;

            let rad_off = (0.030 + 0.065 * self.next_f32()) * sc;
            let ox = dir_x * rad_off + rx * ((self.next_f32() - 0.5) * 0.06 * sc);
            let oy = dir_y * rad_off + ry * ((self.next_f32() - 0.5) * 0.06 * sc);
            let oz = (0.015 + 0.025 * self.next_f32()) * sc;

            let horiz_spd = if is_sand {
                (0.55 + 0.85 * self.next_f32()) * sc
            } else {
                (0.40 + 0.60 * self.next_f32()) * sc
            };
            let up_spd = if is_sand {
                (0.60 + 0.78 * self.next_f32()) * sc
            } else {
                (0.48 + 0.60 * self.next_f32()) * sc
            };

            let tone = self.next_f32();
            let tint = if is_sand {
                lerp3([0.24, 0.19, 0.11], [0.38, 0.30, 0.175], tone)
            } else {
                lerp3([0.055, 0.042, 0.028], [0.115, 0.088, 0.058], tone)
            };

            let radius = if is_sand {
                (0.008 + 0.007 * self.next_f32()) * clamp_f32(sc, 0.75, 1.35)
            } else {
                (0.008 + 0.006 * self.next_f32()) * clamp_f32(sc, 0.75, 1.35)
            };
            let life = if is_sand {
                0.24 + 0.20 * self.next_f32()
            } else {
                0.20 + 0.16 * self.next_f32()
            };
            let alpha = if is_sand {
                (0.62 + 0.24 * self.next_f32()) * eff
            } else {
                (0.52 + 0.24 * self.next_f32()) * eff
            };

            let roll = self.next_f32() * TAU;
            let spin = (self.next_f32() - 0.5) * 9.0;
            let seed = self.next_f32();

            self.insert(DustParticle {
                pos: [pos[0] + ox, pos[1] + oy, pos[2] + oz],
                vel: [dir_x * horiz_spd, dir_y * horiz_spd, up_spd],
                floor_z: pos[2],
                age: 0.0,
                life,
                radius_start: radius,
                radius_end: radius,
                alpha_peak: alpha,
                roll,
                spin,
                seed,
                tint,
                drag: if is_sand { 1.15 } else { 1.45 },
                gravity: if is_sand { -7.2 } else { -6.4 },
                wind_follow: 0.15,
                is_grit: true,
                is_sand,
                alive: true,
            });
        }
    }

    /// Advance all live particles by `dt` seconds under drag, gravity, gentle curl, and area wind.
    /// Returns the remaining live particle count.
    pub fn step(&mut self, dt: f32, wind_xy: [f32; 2]) -> usize {
        if !dt.is_finite() || dt <= 0.0 || self.live == 0 {
            return self.live;
        }
        let dt = dt.min(0.1);
        let wx = if wind_xy[0].is_finite() {
            clamp_f32(wind_xy[0], -12.0, 12.0)
        } else {
            0.0
        };
        let wy = if wind_xy[1].is_finite() {
            clamp_f32(wind_xy[1], -12.0, 12.0)
        } else {
            0.0
        };

        let mut alive_n = 0usize;
        for p in &mut self.slots {
            if !p.alive {
                continue;
            }
            p.age += dt;
            if p.age >= p.life {
                p.alive = false;
                continue;
            }

            let drag_k = exp_f32(-p.drag * dt);
            p.vel[0] *= drag_k;
            p.vel[1] *= drag_k;
            if !p.is_grit {
                p.vel[2] *= drag_k;
            }

            // Wind advection
            let wind_k = 1.0 - exp_f32(-p.wind_follow * dt);
            p.vel[0] += (wx - p.vel[0]) * wind_k;
            p.vel[1] += (wy - p.vel[1]) * wind_k;

            // Gravity / settle
            p.vel[2] += p.gravity * dt;

            // Gentle organic curl drift on wisps so puffs unfold naturally instead of sliding linearly
            if !p.is_grit {
                let ph = p.age * 4.5 + p.seed * TAU;
                let curl = 0.08 * dt;
                p.pos[0] += cos_f32(ph) * curl;
                p.pos[1] += sin_f32(ph) * curl;
            }

            p.pos[0] += p.vel[0] * dt;
            p.pos[1] += p.vel[1] * dt;
            p.pos[2] += p.vel[2] * dt;
            p.roll += p.spin * dt;

            if p.is_grit {
                if p.age > 0.04 && p.pos[2] <= p.floor_z {
                    p.alive = false;
                    continue;
                }
            } else {
                let min_z = p.floor_z + 0.025;
                if p.pos[2] < min_z {
                    p.pos[2] = min_z;
                    if p.vel[2] < 0.0 {
                        p.vel[2] = 0.0;
                    }
                }
            }

            alive_n += 1;
        }
        self.live = alive_n;
        alive_n
    }

    /// Pack live footstep dust particles into `out` (in `AirPartRec` / `cx_airpart_v` layout).
    /// Returns the number of records written.
    pub fn pack(&self, out: &mut [FootDustPackedRec]) -> usize {
        if self.live == 0 || out.is_empty() {
            return 0;
        }
        let mut n = 0usize;
        let cap = out.len();
        for p in &self.slots {
            if !p.alive {
                continue;
            }
            if n >= cap {
                break;
            }
            let u = clamp01(p.age / p.life.max(1e-4));
            let (radius, alpha, kind) = if p.is_grit {
                let fade_in = smoothstep(0.0, 0.06, u);
                let fade_out = (1.0 - u) * sqrt_f32((1.0 - u).max(0.0));
                (p.radius_start, p.alpha_peak * fade_in * fade_out, FOOT_DUST_PART_GRIT)
            } else {
                let grow = sqrt_f32(u);
                let r = p.radius_start + (p.radius_end - p.radius_start) * grow;
                let fade_in = smoothstep(0.0, 0.14, u);
                let rem = (1.0 - u).max(0.0);
                // ~ (1 - u)^1.85: peaks shortly after impact, then dissolves into gossamer haze.
                let fade_out = rem * rem / (0.15 + 0.85 * sqrt_f32(rem).max(1e-3));
                (r, p.alpha_peak * fade_in * clamp01(fade_out), FOOT_DUST_PART_WISP)
            };
            if alpha <= 0.003 {
                continue;
            }
            out[n] = FootDustPackedRec {
                pos_size: [p.pos[0], p.pos[1], p.pos[2], radius],
                vel_kind: [p.vel[0], p.vel[1], p.vel[2], kind],
                tint_alpha: [p.tint[0], p.tint[1], p.tint[2], clamp01(alpha)],
                rot_phase: [p.roll, u, p.seed, if p.is_sand { 1.0 } else { 0.0 }],
            };
            n += 1;
        }
        n
    }

    fn insert(&mut self, p: DustParticle) {
        if self.live < self.slots.len() {
            for slot in &mut self.slots {
                if !slot.alive {
                    *slot = p;
                    self.live += 1;
                    return;
                }
            }
        }
        // Pool full: evict the oldest (highest normalized age) particle so fresh player steps always show.
        let mut best = 0usize;
        let mut best_u = -1.0f32;
        for (i, slot) in self.slots.iter().enumerate() {
            let u = slot.age / slot.life.max(1e-4);
            if u > best_u {
                best_u = u;
                best = i;
            }
        }
        self.slots[best] = p;
    }

    #[inline]
    fn next_u32(&mut self) -> u32 {
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        if x == 0 {
            x = 0x6D2B_79F5;
        }
        self.rng = x;
        x
    }

    #[inline]
    fn next_f32(&mut self) -> f32 {
        (self.next_u32() >> 8) as f32 * (1.0 / 16_777_216.0)
    }
}

#[inline]
fn clamp_f32(v: f32, lo: f32, hi: f32) -> f32 {
    if v < lo {
        lo
    } else if v > hi {
        hi
    } else {
        v
    }
}

#[inline]
fn clamp01(v: f32) -> f32 {
    clamp_f32(v, 0.0, 1.0)
}

#[inline]
fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = clamp01((x - edge0) / (edge1 - edge0));
    t * t * (3.0 - 2.0 * t)
}

#[inline]
fn lerp3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

#[inline]
fn unit_heading(h: [f32; 2]) -> (f32, f32) {
    if !h[0].is_finite() || !h[1].is_finite() {
        return (0.0, 1.0);
    }
    let l2 = h[0] * h[0] + h[1] * h[1];
    if l2 <= 1e-6 {
        (0.0, 1.0)
    } else {
        let inv = 1.0 / sqrt_f32(l2);
        (h[0] * inv, h[1] * inv)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dirt_and_sand_emit_both_wisps_and_grit_with_distinct_profiles() {
        let mut dirt = FootDustSim::new();
        dirt.emit_step([10.0, 20.0, 0.0], [1.0, 0.0], FOOT_DUST_KIND_DIRT, 0.7, 1.0, 0.0);
        dirt.step(0.05, [0.0, 0.0]);
        let mut d_recs = [FootDustPackedRec::default(); 64];
        let dn = dirt.pack(&mut d_recs);
        assert!(dn >= 6, "dirt step should emit wisps + grit, got {dn}");
        let d_wisps = d_recs[..dn].iter().filter(|r| r.vel_kind[3] == FOOT_DUST_PART_WISP).count();
        let d_grit = d_recs[..dn].iter().filter(|r| r.vel_kind[3] == FOOT_DUST_PART_GRIT).count();
        assert!(d_wisps >= 3 && d_grit >= 4, "dirt wisps={d_wisps}, grit={d_grit}");
        assert!(d_recs[..dn].iter().all(|r| r.rot_phase[3] == 0.0), "dirt sandiness flag should be 0");

        let mut sand = FootDustSim::new();
        sand.emit_step([10.0, 20.0, 0.0], [1.0, 0.0], FOOT_DUST_KIND_SAND, 0.7, 1.0, 0.0);
        sand.step(0.05, [0.0, 0.0]);
        let mut s_recs = [FootDustPackedRec::default(); 64];
        let sn = sand.pack(&mut s_recs);
        let s_grit = s_recs[..sn].iter().filter(|r| r.vel_kind[3] == FOOT_DUST_PART_GRIT).count();
        assert!(s_grit > d_grit, "sand should kick up more grit grains than dirt ({s_grit} vs {d_grit})");
        assert!(s_recs[..sn].iter().all(|r| r.rot_phase[3] == 1.0), "sand sandiness flag should be 1");
    }

    #[test]
    fn wetness_suppresses_dry_dust_smoothly() {
        assert_eq!(FootDustSim::dryness(0.0), 1.0);
        assert_eq!(FootDustSim::dryness(FOOT_DUST_WET_LO), 1.0);
        assert!(FootDustSim::dryness(0.15) > 0.1 && FootDustSim::dryness(0.15) < 0.9);
        assert_eq!(FootDustSim::dryness(FOOT_DUST_WET_HI), 0.0);
        assert_eq!(FootDustSim::dryness(1.0), 0.0);

        let mut sim = FootDustSim::new();
        sim.emit_step([0.0, 0.0, 0.0], [1.0, 0.0], FOOT_DUST_KIND_DIRT, 1.0, 1.0, 0.40);
        assert_eq!(sim.live_count(), 0, "rain-soaked ground must not kick up dry dust");
    }

    #[test]
    fn particles_drift_with_wind_and_retire_cleanly() {
        let mut sim = FootDustSim::new();
        sim.emit_step([0.0, 0.0, 0.0], [0.0, 1.0], FOOT_DUST_KIND_DIRT, 1.0, 1.0, 0.0);
        assert!(sim.live_count() > 0);
        for _ in 0..8 {
            sim.step(0.05, [4.0, 0.0]);
        }
        let mut recs = [FootDustPackedRec::default(); 64];
        let n = sim.pack(&mut recs);
        assert!(n > 0);
        let mean_x: f32 = recs[..n].iter().map(|r| r.pos_size[0]).sum::<f32>() / (n as f32);
        assert!(mean_x > 0.1, "wisps should drift downwind in +X (mean_x={mean_x})");

        for _ in 0..30 {
            sim.step(0.05, [4.0, 0.0]);
        }
        assert_eq!(sim.live_count(), 0, "all footstep particles must retire within ~1s");
    }

    #[test]
    fn pool_capacity_evicts_oldest_without_overflow_and_rejects_nan() {
        let mut sim = FootDustSim::new();
        sim.emit_step([f32::NAN, 0.0, 0.0], [1.0, 0.0], FOOT_DUST_KIND_DIRT, 1.0, 1.0, 0.0);
        assert_eq!(sim.live_count(), 0);
        for i in 0..100 {
            sim.emit_step([i as f32, 0.0, 0.0], [1.0, 0.0], FOOT_DUST_KIND_SAND, 1.0, 1.0, 0.0);
            sim.step(0.01, [0.0, 0.0]);
        }
        assert!(sim.live_count() <= MAX_FOOT_DUST);
        sim.clear();
        assert_eq!(sim.live_count(), 0);
    }
}
