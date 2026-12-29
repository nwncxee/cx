//! How a particle is born and how it flies.

use super::step::{CENTI, EPSILON, Hand};
use super::vec3::{V3, ZERO, about, abs, add, back, cross, div, dot, least, len, len2, mul, nearest, norm, rotate, sub, turned, up};
use super::{Ask, CHUNK_BORN, Cast, Frame, Kept, Maths, Particle, Quat, flag};
use crate::alloy::core::world_impulses::WorldImpulsesCore;
use crate::alloy::scene::camera_wind::wind_eval;
use crate::alloy::scene::types::{EMIT_MOVE_BEZIER, EMIT_MOVE_GRAV, Vec3F};

/// A ten-thousandth, in which a place in the rectangle of birth is drawn.
const DECI4: f32 = 0.0001;
const GRAVITY: f32 = -9.81;
const HALF_PI: f32 = 1.570_796_4;
/// A full turn in hundredths.
const AZIMUTH: i32 = 628;
/// The engine folds without end a direction that is out of its cone.
const MAX_CONE_FOLDS: i32 = 8;
/// Metres a second a wave and a wake push a particle by.
const WAVE_SPEED: f32 = 9.5;
const WAKE_SPEED: f32 = 4.5;

/// By what an emitter's speeds and its gravity are multiplied: a flame on a small candle is a small flame. What is aimed goes as far as its
/// target is, and what is thrown is a thing of the world.
pub(super) fn motion(ask: &Ask) -> f32 {
    if ask.chunk != 0 || ask.flags & flag::P2P != 0 { 1.0 } else { ask.scale }
}

/// The air a particle flies through.
struct Air<'a> {
    f: &'a Frame<'a>,
    winds: bool,
    /// The blasts and wakes, for an emitter they push.
    waves: Option<&'a WorldImpulsesCore>,
    obj: u32,
    model: u32,
}

impl<'a> Air<'a> {
    fn new(ask: &Ask, f: &'a Frame, waves: Option<&'a WorldImpulsesCore>, pushed: bool) -> Self {
        let active = |c: &&WorldImpulsesCore| pushed && f.stirs && f.strength > 0.0 && (c.any_waves != 0 || c.any_wakes != 0);
        Self { f, winds: ask.flags & flag::WIND != 0, waves: waves.filter(active), obj: ask.obj, model: ask.model }
    }

    /// `at` carried by the wind, by so much of it as `push`.
    #[inline]
    fn blown(&self, at: V3, push: f32, no_wind: &mut i32) -> V3 {
        if !self.winds {
            return at;
        }
        let Some(w) = &self.f.wind else {
            *no_wind += 1;
            return add(at, mul(ZERO, push));
        };
        let by = wind_eval(vec(at), self.f.dt, w.field_a, w.field_b, w.t, vec(w.base), w.max_yaw, w.max_pitch, w.sources);
        add(at, mul([by.x, by.y, by.z], push))
    }

    #[inline]
    fn stirred(&self, at: V3, push: f32) -> V3 {
        let (dt, gain) = (self.f.dt, self.f.gain);
        match self.waves {
            Some(waves) if gain > 0.0 && dt > 0.0 && dt.is_finite() => {
                let by = waves.sample_field(at, WAVE_SPEED * gain, WAKE_SPEED * gain, true, self.obj, self.model);
                add(at, mul(mul(by, dt), push))
            }
            Some(_) => add(at, mul(ZERO, push)),
            None => at,
        }
    }
}

fn vec(v: V3) -> Vec3F {
    Vec3F { x: v[0], y: v[1], z: v[2] }
}

/// Where a particle starts the step from, once what its emitter or its owner did is done to it. `rebase` is the turn of the emitter.
#[inline]
fn carry(p: &mut Particle, ask: &Ask, m: &Kept, rebase: Quat) -> V3 {
    let mut start = p.pos;
    if ask.flags & flag::INHERIT != 0 {
        start = add(rotate(rebase, sub(p.pos, m.prev_pos)), m.pos);
        p.vel = rotate(rebase, p.vel);
    } else if ask.flags & flag::INHERIT_LOCAL != 0 && ask.has_owner != 0 {
        let d = sub(ask.owner_pos, m.prev_world_pos);
        start = add(start, d);
        p.prev_pos = add(p.prev_pos, d);
    }
    if ask.flags & flag::INHERIT_PART != 0 {
        let d = sub(m.pos, m.prev_world_pos);
        start = add(start, d);
        p.prev_pos = add(p.prev_pos, d);
    }
    start
}

/// It falls, and what it had of its emitter's motion fades.
#[inline]
fn slowed(p: &mut Particle, fall: f32, dt: f32) {
    p.vel[2] += fall;
    p.inh_decay = abs((1.0 - dt) * p.inh_decay);
}

impl Hand<'_> {
    /// A particle is born: placed, turned, given a speed and a cell. The order of the draws is the engine's.
    pub(super) fn spawn<M: Maths>(&mut self, ask: &Ask, m: &Kept, f: &Frame, scale: f32) {
        let Some(at) = self.take() else { return };
        let mut p = Particle { quat: m.orient, frame: ask.frame_start as i32, ..self.fresh(at) };
        let mut jitter = 0;
        if ask.rand_vel > EPSILON {
            jitter = self.rnd((ask.rand_vel * 100.0) as i32);
            if !self.coin() {
                jitter = -jitter;
            }
        }
        let flat = |extent: f32| (extent * 100.0 * scale) as i32 == 0;
        p.pos = if flat(ask.spawn_x) && flat(ask.spawn_y) { m.pos } else { self.place(ask, m, scale) };
        p.prev_pos = p.pos;
        if ask.flags & flag::INHERIT_VEL != 0 {
            inherit::<M>(&mut p, m, f.dt);
        }
        if ask.spread != 0.0 {
            self.launch::<M>(&mut p, ask, m, f);
        }
        let dir = up(p.quat);
        p.splat_normal = dir;
        p.vel = mul(dir, (ask.velocity + jitter as f32 * CENTI) * motion(ask));
        if ask.flags & flag::RANDOM != 0 {
            let cells = (abs(ask.frame_end - ask.frame_start) as i32).wrapping_add(1);
            p.frame = (self.rnd(cells) as f32 + ask.frame_start) as i32;
        }
        *self.at(at) = p;
        if self.slot.chunk != 0
            && let Some(b) = self.born.get_mut(self.block[at as usize] as usize - 1)
        {
            *b |= CHUNK_BORN;
        }
    }

    /// A link of a bolt, which places it later.
    pub(super) fn seed(&mut self, ask: &Ask, m: &Kept) {
        let Some(at) = self.take() else { return };
        let p = Particle { quat: m.orient, pos: m.pos, prev_pos: m.pos, frame: ask.frame_start as i32, splat_normal: m.bz, ..self.fresh(at) };
        *self.at(at) = p;
    }

    /// The record of entry `at` with nothing left of who had it, but for what no particle of ours has. Its number takes no chance.
    fn fresh(&mut self, at: i32) -> Particle {
        let own = self.slot.rng.wrapping_add(self.tell.born as u32);
        let was = self.at(at);
        Particle { own, head: was.head, gap: was.gap, pad: was.pad, ..Particle::default() }
    }

    /// Somewhere in the emitter's rectangle. A side of less than four ticks takes no draw.
    pub(super) fn place(&mut self, ask: &Ask, m: &Kept, scale: f32) -> V3 {
        let mut along = |extent: f32| {
            let s = (extent * 100.0 * scale) as i32;
            if s > 3 { self.rnd((s as f32 * 0.5) as i32) } else { 0 }
        };
        let (mut x, mut y) = (along(ask.spawn_x), along(ask.spawn_y));
        if self.coin() {
            x = -x;
        }
        if self.coin() {
            y = -y;
        }
        add(add(m.pos, mul(m.bx, x as f32 * DECI4)), mul(m.by, y as f32 * DECI4))
    }

    /// Tilted by up to half the spread, then turned about the emitter's own axis; one that points too far from the viewer is folded back.
    fn launch<M: Maths>(&mut self, p: &mut Particle, ask: &Ask, m: &Kept, f: &Frame) {
        let tilt = self.rnd(((ask.spread * 0.5 * 100.0) as i32).wrapping_add(1)) as f32 * CENTI;
        p.quat = turned(about::<M>(norm::<M>(m.bx), tilt), p.quat);
        let spin = self.rnd(AZIMUTH) as f32 * CENTI;
        p.quat = turned(about::<M>(norm::<M>(m.bz), spin), p.quat);
        let cap = ask.cone_cap;
        if cap == 0.0 || !f.has_eye {
            return;
        }
        let view = norm::<M>(sub(p.pos, f.eye));
        if view == ZERO {
            return;
        }
        let limit = M::cos(HALF_PI - cap);
        for _ in 0..MAX_CONE_FOLDS {
            let z = up(p.quat);
            let d = dot(z, view);
            if abs(d) >= limit {
                return;
            }
            let angle = if d >= 0.0 { cap + (d - HALF_PI) } else { cap + HALF_PI - d };
            let axis = norm::<M>(cross(view, z));
            if axis == ZERO {
                return;
            }
            p.quat = turned(about::<M>(axis, angle), p.quat);
        }
    }

    /// Everybody flies a step, and the owner's transform is kept to measure the next one by.
    pub(super) fn fly<M: Maths>(&mut self, ask: &Ask, m: &mut Kept, f: &Frame, waves: Option<&WorldImpulsesCore>, k: usize) {
        match self.slot.mover {
            EMIT_MOVE_BEZIER => self.curve::<M>(ask, m, f, waves, k),
            EMIT_MOVE_GRAV => self.pull::<M>(ask, m, f, waves, k),
            _ => self.free::<M>(ask, m, f, waves, k),
        }
        if ask.has_owner != 0 && ask.flags & flag::INHERIT_LOCAL != 0 {
            (m.prev_world_pos, m.prev_world_rot) = (ask.owner_pos, ask.owner_rot);
        } else if ask.flags & flag::INHERIT_PART != 0 {
            (m.prev_world_pos, m.prev_world_rot) = (m.pos, m.orient);
        }
    }

    /// Whether the ground is asked about this emitter's particles.
    fn bounces(ask: &Ask) -> bool {
        ask.flags & flag::BOUNCE != 0 && ask.scene != 0
    }

    /// The way from `was` to `end` is asked about when it is one.
    fn ask_ground(&mut self, ask: &Ask, i: i32, k: usize, was: V3, now: V3, end: V3) {
        if was != now {
            let rec = self.block[i as usize] as i32 - 1;
            self.tell.casts += 1;
            self.casts.push(Cast { ask: k as i32, rec, scene: ask.scene, chunk: ask.chunk, was, end, ..Cast::default() });
        }
    }

    fn free<M: Maths>(&mut self, ask: &Ask, m: &Kept, f: &Frame, waves: Option<&WorldImpulsesCore>, k: usize) {
        let dt = f.dt;
        let rebase = turned(m.orient, back(m.prev_rot));
        let wind = ask.flags & flag::WIND != 0;
        // no blast moves what is thrown, what is carried whole, or what is heavy; smoke and embers without wind take a mild push
        let light = !wind && ask.flags & flag::BOUNCE == 0 && ask.gravity <= 0.05 && ask.velocity <= 3.5;
        let air = Air::new(ask, f, waves, ask.chunk == 0 && ask.flags & flag::INHERIT == 0 && (wind || light));
        let motion = motion(ask);
        // a small effect is carried less, or the wind would strip the flame off its wick; a large one no more than the air moves
        let push = least(1.0, motion);
        let stir = if wind { 1.0 } else { 0.45 } * push;
        let fall = ask.gravity * GRAVITY * motion * dt;
        let bounces = Self::bounces(ask);
        for i in 0..self.slot.live {
            let p = &mut self.records[self.block[i as usize] as usize - 1];
            if p.splat != 0 {
                continue;
            }
            let was = p.pos;
            let start = carry(p, ask, m, rebase);
            let pos = add(add(start, mul(p.vel, dt)), mul(p.inh_vel, p.inh_decay * dt));
            let pos = air.stirred(air.blown(pos, push, &mut self.tell.no_wind), stir);
            slowed(p, fall, dt);
            p.pos = pos;
            if bounces {
                self.ask_ground(ask, i, k, was, pos, pos);
            }
        }
    }

    /// Whether what is aimed has something to be aimed at.
    fn aimed(&mut self, ask: &Ask) -> bool {
        self.tell.no_target += i32::from(ask.has_target == 0);
        ask.has_target != 0
    }

    /// How far the ground is asked about for what is aimed: something thrown is as large as its size.
    fn reach(ask: &Ask, was: V3, now: V3) -> V3 {
        if ask.chunk != 0 && ask.size_start > 0.0 { add(now, mul(sub(now, was), ask.size_start)) } else { now }
    }

    /// Along a curve to the target, from its own flight at birth to the curve alone at the end of its life.
    fn curve<M: Maths>(&mut self, ask: &Ask, m: &Kept, f: &Frame, waves: Option<&WorldImpulsesCore>, k: usize) {
        if !self.aimed(ask) {
            return;
        }
        let dt = f.dt;
        let (c0, c3) = (m.pos, ask.target_pos);
        let c1 = add(c0, mul(m.bz, ask.bezier2));
        let c2 = add(c3, mul(up(ask.target_rot), ask.bezier3));
        let rebase = turned(m.orient, back(m.prev_rot));
        let air = Air::new(ask, f, waves, ask.flags & flag::WIND != 0 && ask.chunk == 0);
        let fall = ask.gravity * GRAVITY * dt;
        let bounces = Self::bounces(ask);
        for i in 0..self.slot.live {
            let p = &mut self.records[self.block[i as usize] as usize - 1];
            if p.splat != 0 {
                continue;
            }
            let was = p.pos;
            let start = carry(p, ask, m, rebase);
            let ball = add(start, mul(p.vel, dt));
            let ball = air.stirred(air.blown(ball, 1.0, &mut self.tell.no_wind), 1.0);
            let t = if ask.life > 0.0 { least(1.0, p.age / ask.life) } else { 1.0 };
            let (u, tt) = (1.0 - t, t * t);
            let near = add(mul(c0, u * u * u), mul(c1, 3.0 * t * u * u));
            let curve = add(add(near, mul(c2, 3.0 * tt * u)), mul(c3, tt * t));
            let w = M::pow(tt * t, ask.combine_time);
            let pos = add(add(mul(curve, w), mul(ball, 1.0 - w)), mul(p.inh_vel, p.inh_decay * dt));
            slowed(p, fall, dt);
            p.pos = pos;
            if bounces {
                self.ask_ground(ask, i, k, was, pos, Self::reach(ask, was, pos));
            }
        }
    }

    /// Pulled to the target, and over as soon as the way of a step passes near enough.
    fn pull<M: Maths>(&mut self, ask: &Ask, m: &Kept, f: &Frame, waves: Option<&WorldImpulsesCore>, k: usize) {
        if !self.aimed(ask) {
            return;
        }
        let dt = f.dt;
        let tip = ask.target_pos;
        let rebase = turned(m.orient, back(m.prev_rot));
        let air = Air::new(ask, f, waves, ask.flags & flag::WIND != 0 && ask.chunk == 0);
        let dead2 = ask.dead_space * ask.dead_space;
        let keep = M::pow(ask.drag, dt);
        let fall = ask.gravity * GRAVITY * dt;
        let bounces = Self::bounces(ask);
        for i in 0..self.slot.live {
            let p = &mut self.records[self.block[i as usize] as usize - 1];
            if p.splat != 0 {
                continue;
            }
            let was = p.pos;
            let start = carry(p, ask, m, rebase);
            let ball = add(start, mul(p.vel, dt));
            let ball = air.stirred(air.blown(ball, 1.0, &mut self.tell.no_wind), 1.0);
            let way = sub(tip, start);
            if len2(way) <= dead2 {
                p.age = ask.life;
                continue;
            }
            p.vel = mul(p.vel, keep);
            let push = mul(norm::<M>(way), ask.pull * dt);
            // the engine's: into the place with a second dt, into the speed with one, which is what bends the way
            let ball = add(ball, mul(push, dt));
            p.vel = add(p.vel, push);
            let moved = sub(ball, start);
            if moved != ZERO {
                p.splat_normal = norm::<M>(moved);
            }
            if len2(sub(tip, nearest(start, ball, tip))) <= dead2 {
                p.age = ask.life;
            }
            let pos = add(ball, mul(p.inh_vel, p.inh_decay * dt));
            slowed(p, fall, dt);
            p.pos = pos;
            if bounces {
                self.ask_ground(ask, i, k, was, pos, Self::reach(ask, was, pos));
            }
        }
    }
}

/// How fast the emitter goes and turns where the particle is, as a direction and a length that fades.
fn inherit<M: Maths>(p: &mut Particle, m: &Kept, dt: f32) {
    let inv = if dt > 0.0 { 1.0 / dt } else { EPSILON };
    let d = len::<M>(sub(m.pos, p.pos));
    let v = add(mul(sub(m.bz, up(m.prev_rot)), d * inv), mul(sub(m.pos, m.prev_pos), inv));
    let l = len::<M>(v);
    p.inh_decay = l;
    p.inh_vel = if l != 0.0 { div(v, l) } else { ZERO };
}
