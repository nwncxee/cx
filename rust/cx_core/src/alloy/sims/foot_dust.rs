//! Pure `#![no_std]` + `alloc` simulation for Alloy's layered 3D footstep dust and sand puffs, and the snow a step throws.
//!
//! Replaces stock `fx_step_dust`'s flat `Billboard_to_World_Z` pancakes with a two-layer physical
//! micro-plume per footfall:
//! - Soft 3D billowing dust/sand wisps (`FOOT_DUST_PART_WISP = 7.0`) that puff briskly off the
//!   heel, brake under aerodynamic drag, curl gently, drift with area wind, and dissolve cleanly.
//! - Crisp ballistic soil/sand grit grains (`FOOT_DUST_PART_GRIT = 8.0`) that kick out along
//!   short parabolic arcs and drop back to the ground plane, immediately conveying whether the
//!   surface is dusty earth or loose sand.
//! - Clods of lying snow (`FOOT_DUST_PART_CLOD = 9.0`) tossed ahead of the foot, which land, rest and fade; a few when
//!   walking in powder, more at a run, for a large creature, and where the snow is crusted.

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

/// `cx_airpart_v` / `cx_airpart_f` particle kind for clods of snow.
pub const FOOT_DUST_PART_CLOD: f32 = 9.0;

/// Most clods one step throws, whatever throws them.
pub const MAX_STEP_CLODS: usize = 12;
/// Metres a second between which a step turns from a walk into a run.
const WALK_MPS: f32 = 2.4;
const RUN_MPS: f32 = 3.8;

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
    /// `xyz` = world velocity, `w` = `cx_airpart` kind (`7.0` wisp, `8.0` grit, `9.0` clod).
    pub vel_kind: [f32; 4],
    /// `rgb` = linear base albedo, `a` = opacity (`0..1`).
    pub tint_alpha: [f32; 4],
    /// `x` = roll radians, `y` = normalized age (`0..1`), `z` = seed (`0..1`),
    /// `w` = sandiness (`0.0` dirt and snow, `1.0` sand).
    pub rot_phase: [f32; 4],
}

/// How a particle moves and is drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Form {
    #[default]
    Wisp,
    Grit,
    Clod,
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
    form: Form,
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

        self.mix_in(pos);

        let wisp_count = if is_sand {
            (3.0 + 2.5 * eff + 0.5) as usize
        } else {
            (3.0 + 3.0 * eff + 0.5) as usize
        };
        let grit_count = if is_sand {
            (6.0 + 8.0 * eff + 0.5) as usize
        } else {
            (4.0 + 4.5 * eff + 0.5) as usize
        };

        // Layer 1: soft 3D curling dust/sand wisps
        for i in 0..wisp_count {
            let ang = ((i as f32) + self.next_f32()) * (TAU / (wisp_count.max(1) as f32));
            let ca = cos_f32(ang);
            let sa = sin_f32(ang);
            let rad_off = (0.040 + 0.085 * self.next_f32()) * sc;
            let ox = (rx * ca + hx * sa) * rad_off;
            let oy = (ry * ca + hy * sa) * rad_off;
            let oz = (0.048 + 0.052 * self.next_f32()) * sc;

            let back_spd = (0.28 + 0.38 * self.next_f32()) * sc;
            let out_spd = (0.18 + 0.30 * self.next_f32()) * sc;
            let up_spd = if is_sand {
                (0.20 + 0.26 * self.next_f32()) * sc
            } else {
                (0.24 + 0.28 * self.next_f32()) * sc
            };

            let vx = -hx * back_spd + (rx * ca + hx * sa) * out_spd;
            let vy = -hy * back_spd + (ry * ca + hy * sa) * out_spd;

            let tone = self.next_f32();
            let tint = if is_sand {
                lerp3([0.30, 0.24, 0.14], [0.42, 0.34, 0.21], tone)
            } else {
                lerp3([0.17, 0.135, 0.095], [0.26, 0.205, 0.145], tone)
            };

            let (life, r0, r1, alpha, grav, drag) = if is_sand {
                (
                    0.55 + 0.33 * self.next_f32(),
                    (0.072 + 0.036 * self.next_f32()) * sc,
                    (0.22 + 0.10 * self.next_f32()) * sc,
                    (0.38 + 0.14 * self.next_f32()) * eff,
                    -0.22,
                    3.6 + 0.9 * self.next_f32(),
                )
            } else {
                (
                    0.65 + 0.40 * self.next_f32(),
                    (0.082 + 0.040 * self.next_f32()) * sc,
                    (0.24 + 0.12 * self.next_f32()) * sc,
                    (0.42 + 0.16 * self.next_f32()) * eff,
                    -0.10,
                    3.3 + 1.0 * self.next_f32(),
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
                form: Form::Wisp,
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
                (0.68 + 0.85 * self.next_f32()) * sc
            } else {
                (0.48 + 0.65 * self.next_f32()) * sc
            };
            let up_spd = if is_sand {
                (0.75 + 0.78 * self.next_f32()) * sc
            } else {
                (0.62 + 0.65 * self.next_f32()) * sc
            };

            let tone = self.next_f32();
            let tint = if is_sand {
                lerp3([0.32, 0.26, 0.15], [0.48, 0.38, 0.23], tone)
            } else {
                lerp3([0.12, 0.095, 0.065], [0.20, 0.155, 0.105], tone)
            };

            let radius = if is_sand {
                (0.013 + 0.010 * self.next_f32()) * clamp_f32(sc, 0.75, 1.35)
            } else {
                (0.014 + 0.010 * self.next_f32()) * clamp_f32(sc, 0.75, 1.35)
            };
            let life = if is_sand {
                0.30 + 0.20 * self.next_f32()
            } else {
                0.28 + 0.18 * self.next_f32()
            };
            let alpha = if is_sand {
                (0.78 + 0.18 * self.next_f32()) * eff
            } else {
                (0.72 + 0.20 * self.next_f32()) * eff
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
                form: Form::Grit,
                is_sand,
                alive: true,
            });
        }
    }

    /// Throw the snow one footfall at `pos` kicks up: clods tossed forward and to the sides, and a light puff of powder
    /// where the snow is not crusted (`crust` 0..1). `speed` is the walker's, in metres a second.
    pub fn emit_snow_step(
        &mut self,
        pos: [f32; 3],
        heading: [f32; 2],
        intensity: f32,
        scale: f32,
        crust: f32,
        speed: f32,
    ) {
        if pos.iter().any(|v| !v.is_finite()) || !intensity.is_finite() || intensity <= 0.01 {
            return;
        }
        let eff = clamp01(intensity);
        let sc = if scale.is_finite() { clamp_f32(scale, 0.55, 3.5) } else { 1.0 };
        let crust = if crust.is_finite() { clamp01(crust) } else { 0.0 };
        let pace = if speed.is_finite() { smoothstep(WALK_MPS, RUN_MPS, speed) } else { 0.0 };
        let (hx, hy) = unit_heading(heading);
        let (rx, ry) = (hy, -hx);
        self.mix_in(pos);

        let wanted = eff * (1.6 + 2.8 * pace + 3.0 * crust) * (0.45 + 0.55 * sc);
        let clods = ((wanted + self.next_f32()) as usize).min(MAX_STEP_CLODS);
        let chunk = (1.0 + 0.9 * crust) * clamp_f32(sqrt_f32(sc), 0.8, 1.8);
        for _ in 0..clods {
            // forward to a little behind the sides: the foot pushes snow ahead of it as it lands and rolls off
            let ang = (self.next_f32() + self.next_f32() - 1.0) * 1.75;
            let (ca, sa) = (cos_f32(ang), sin_f32(ang));
            let (dx, dy) = (hx * ca + rx * sa, hy * ca + ry * sa);
            let off = (0.05 + 0.06 * self.next_f32()) * sc;
            let radius = (0.006 + 0.008 * self.next_f32() * self.next_f32()) * chunk;
            let out = (0.30 + 0.55 * self.next_f32()) * (1.0 + 0.9 * pace) * clamp_f32(sc, 0.8, 1.6);
            let up = (0.55 + 0.65 * self.next_f32()) * (1.0 + 0.5 * pace) * clamp_f32(sc, 0.8, 1.5);
            let tone = self.next_f32();
            let p = DustParticle {
                pos: [pos[0] + dx * off, pos[1] + dy * off, pos[2] + 0.015 + radius],
                vel: [dx * out, dy * out, up],
                floor_z: pos[2],
                age: 0.0,
                life: 0.75 + 0.45 * self.next_f32(),
                radius_start: radius,
                radius_end: radius,
                alpha_peak: 1.0,
                roll: self.next_f32() * TAU,
                spin: (self.next_f32() - 0.5) * 14.0,
                seed: self.next_f32(),
                tint: lerp3([0.70, 0.75, 0.82], [0.86, 0.89, 0.93], tone),
                drag: 0.5,
                gravity: -8.6,
                wind_follow: 0.04,
                form: Form::Clod,
                is_sand: false,
                alive: true,
            };
            self.insert(p);
        }

        let puffs = (eff * (1.0 - crust) * (1.4 + 1.8 * pace) * clamp_f32(sc, 0.7, 1.6) + self.next_f32()) as usize;
        for _ in 0..puffs {
            let ang = self.next_f32() * TAU;
            let (ca, sa) = (cos_f32(ang), sin_f32(ang));
            let (dx, dy) = (hx * ca + rx * sa, hy * ca + ry * sa);
            let off = (0.03 + 0.06 * self.next_f32()) * sc;
            let out = (0.16 + 0.24 * self.next_f32()) * clamp_f32(sc, 0.7, 1.6);
            let fore = 0.20 * pace;
            let p = DustParticle {
                pos: [pos[0] + dx * off, pos[1] + dy * off, pos[2] + (0.03 + 0.03 * self.next_f32()) * sc],
                vel: [dx * out + hx * fore, dy * out + hy * fore, 0.18 + 0.22 * self.next_f32()],
                floor_z: pos[2],
                age: 0.0,
                life: 0.50 + 0.35 * self.next_f32(),
                radius_start: (0.045 + 0.025 * self.next_f32()) * clamp_f32(sc, 0.7, 2.0),
                radius_end: (0.13 + 0.07 * self.next_f32()) * clamp_f32(sc, 0.7, 2.0),
                alpha_peak: (0.14 + 0.10 * self.next_f32()) * eff,
                roll: self.next_f32() * TAU,
                spin: (self.next_f32() - 0.5) * 1.4,
                seed: self.next_f32(),
                tint: [0.80, 0.84, 0.90],
                drag: 3.8,
                gravity: -0.45,
                wind_follow: 0.60,
                form: Form::Wisp,
                is_sand: false,
                alive: true,
            };
            self.insert(p);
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
            if p.form == Form::Wisp {
                p.vel[2] *= drag_k;
            }

            // Wind advection
            let wind_k = 1.0 - exp_f32(-p.wind_follow * dt);
            p.vel[0] += (wx - p.vel[0]) * wind_k;
            p.vel[1] += (wy - p.vel[1]) * wind_k;

            // Gravity / settle
            p.vel[2] += p.gravity * dt;

            // Gentle organic curl drift on wisps so puffs unfold naturally instead of sliding linearly
            if p.form == Form::Wisp {
                let ph = p.age * 4.5 + p.seed * TAU;
                let curl = 0.08 * dt;
                p.pos[0] += cos_f32(ph) * curl;
                p.pos[1] += sin_f32(ph) * curl;
            }

            p.pos[0] += p.vel[0] * dt;
            p.pos[1] += p.vel[1] * dt;
            p.pos[2] += p.vel[2] * dt;
            p.roll += p.spin * dt;

            match p.form {
                Form::Grit => {
                    if p.age > 0.04 && p.pos[2] <= p.floor_z {
                        p.alive = false;
                        continue;
                    }
                }
                Form::Clod => {
                    // it lands half sunk into the snow and lies there until it fades
                    let rest_z = p.floor_z + 0.5 * p.radius_start;
                    if p.vel[2] < 0.0 && p.pos[2] <= rest_z {
                        p.pos[2] = rest_z;
                        p.vel = [0.0; 3];
                        p.gravity = 0.0;
                        p.spin = 0.0;
                        p.wind_follow = 0.0;
                    }
                }
                Form::Wisp => {
                    let min_z = p.floor_z + 0.025;
                    if p.pos[2] < min_z {
                        p.pos[2] = min_z;
                        if p.vel[2] < 0.0 {
                            p.vel[2] = 0.0;
                        }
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
            let (radius, alpha, kind) = match p.form {
                Form::Grit => {
                    let fade_in = smoothstep(0.0, 0.06, u);
                    let fade_out = (1.0 - u) * sqrt_f32((1.0 - u).max(0.0));
                    (p.radius_start, p.alpha_peak * fade_in * fade_out, FOOT_DUST_PART_GRIT)
                }
                Form::Clod => {
                    (p.radius_start, p.alpha_peak * (1.0 - smoothstep(0.65, 1.0, u)), FOOT_DUST_PART_CLOD)
                }
                Form::Wisp => {
                    let grow = sqrt_f32(u);
                    let r = p.radius_start + (p.radius_end - p.radius_start) * grow;
                    let fade_in = smoothstep(0.0, 0.09, u);
                    let rem = (1.0 - u).max(0.0);
                    // (1 - u)^1.5: rises crisply on impact, then dissolves into a soft wispy veil.
                    let fade_out = rem * sqrt_f32(rem);
                    (r, p.alpha_peak * fade_in * clamp01(fade_out), FOOT_DUST_PART_WISP)
                }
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

    /// Mixes a foot's place into the random stream, so steps in the same frame differ.
    fn mix_in(&mut self, pos: [f32; 3]) {
        let mix = pos[0].to_bits().wrapping_mul(0x9E37_79B1)
            ^ pos[1].to_bits().wrapping_mul(0x85EB_CA77)
            ^ pos[2].to_bits().wrapping_mul(0xC2B2_AE3D);
        self.rng ^= mix | 1;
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

    /// The records of `steps` steps in snow, each thrown from the origin towards +X and looked at a moment later.
    fn snow_steps(steps: usize, scale: f32, crust: f32, speed: f32) -> Vec<FootDustPackedRec> {
        let mut all = Vec::new();
        for i in 0..steps {
            let mut sim = FootDustSim::new();
            sim.emit_snow_step([0.01 * i as f32, 0.0, 0.0], [1.0, 0.0], 1.0, scale, crust, speed);
            sim.step(0.05, [0.0, 0.0]);
            let mut recs = [FootDustPackedRec::default(); 64];
            let n = sim.pack(&mut recs);
            all.extend_from_slice(&recs[..n]);
        }
        all
    }

    fn of_kind(recs: &[FootDustPackedRec], kind: f32) -> Vec<&FootDustPackedRec> {
        recs.iter().filter(|r| r.vel_kind[3] == kind).collect()
    }

    #[test]
    fn a_step_in_snow_throws_a_few_clods_and_more_at_a_run_when_large_and_in_crust() {
        const N: usize = 40;
        let count = |scale, crust, speed| of_kind(&snow_steps(N, scale, crust, speed), FOOT_DUST_PART_CLOD).len();
        let walk = count(1.0, 0.0, 1.8);
        assert!(walk >= N && walk <= 4 * N, "a walk throws a few ({walk} over {N} steps)");
        assert!(count(1.0, 0.0, 4.0) > walk * 3 / 2, "a run throws more");
        assert!(count(3.0, 0.0, 1.8) > walk * 3 / 2, "a large creature throws more");
        assert!(count(1.0, 1.0, 1.8) > walk * 3 / 2, "crusted snow breaks into more");
        assert!(count(9.0, 1.0, 9.0) <= MAX_STEP_CLODS * N, "never more than a handful");

        let size = |crust| {
            let recs = snow_steps(N, 1.0, crust, 1.8);
            let c = of_kind(&recs, FOOT_DUST_PART_CLOD);
            c.iter().map(|r| r.pos_size[3]).sum::<f32>() / c.len() as f32
        };
        assert!(size(1.0) > size(0.0) * 1.5, "and chunkier");
        let recs = snow_steps(N, 1.0, 0.0, 1.8);
        let ahead = of_kind(&recs, FOOT_DUST_PART_CLOD).iter().filter(|r| r.vel_kind[0] > 0.0).count();
        assert!(ahead * 3 > walk * 2, "most fly the way the walker goes ({ahead} of {walk})");
        assert!(!of_kind(&recs, FOOT_DUST_PART_WISP).is_empty(), "powder puffs");
        assert!(of_kind(&snow_steps(N, 1.0, 1.0, 4.0), FOOT_DUST_PART_WISP).is_empty(), "crust does not");
    }

    #[test]
    fn a_clod_flies_lands_on_the_snow_and_is_gone_soon() {
        let mut sim = FootDustSim::new();
        sim.emit_snow_step([0.0, 0.0, 2.0], [1.0, 0.0], 1.0, 1.0, 1.0, 4.0);
        let mut recs = [FootDustPackedRec::default(); 64];
        let mut highest = 0.0f32;
        for _ in 0..30 {
            sim.step(1.0 / 60.0, [3.0, 0.0]);
            let n = sim.pack(&mut recs);
            highest = recs[..n].iter().fold(highest, |h, r| h.max(r.pos_size[2] - 2.0));
        }
        let n = sim.pack(&mut recs);
        assert!(highest > 0.03 && highest < 0.4, "it rises a little: {highest}");
        assert!(n > 0 && recs[..n].iter().all(|r| r.pos_size[2] >= 2.0), "none sinks through the ground");
        assert!(recs[..n].iter().any(|r| r.vel_kind[..3] == [0.0; 3]), "by half a second some lie still");
        for _ in 0..60 {
            sim.step(1.0 / 60.0, [3.0, 0.0]);
        }
        assert_eq!(sim.live_count(), 0);
        sim.emit_snow_step([f32::NAN, 0.0, 0.0], [1.0, 0.0], 1.0, 1.0, 0.0, 2.0);
        sim.emit_snow_step([0.0; 3], [1.0, 0.0], 0.0, 1.0, 0.0, 2.0);
        assert_eq!(sim.live_count(), 0, "no place or no strength: nothing is thrown");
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
