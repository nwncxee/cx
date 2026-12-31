//! A throw in the air: parcels of the poured amount under gravity, which land as splats stretched along their flight,
//! hand the film their momentum, and throw a few smaller ones up when they hit hard.

use alloc::vec::Vec;

use super::Ask;
use super::field::{Field, Floor};
use super::table::{FluidRow, Impact};
use super::walls::Walls;
use crate::math::scalar::{cos_f32, pow_f32, sin_f32, sqrt_f32};

pub const GRAVITY: f32 = 9.81;
/// Parcels in the air at once.
pub const FLYING_MAX: usize = 6144;
/// A poured amount breaks into drops of about this much, m3, but no fewer or more than so many.
const PIECE: f32 = 7e-7;
const PIECES: (f32, f32) = (48.0, 4000.0);
/// Strands a pour leaves in at once, each about so thick, m2, and so many more for each radian it scatters.
const STRANDS: usize = 12;
const THICK: f32 = 8e-5;
const PARTS: f32 = 4.0;
/// How long each of them sways from one way to the next, s.
const HOLDS: (f32, f32) = (0.07, 0.26);
/// The share of the drops that fly on their own, anywhere in the throw's cone, and how unlike the rest of its stream each
/// other one leaves, in shares of its speed: a stream is whole at its mouth and falls apart as it flies.
const LOOSE: f32 = 0.6;
const APART: f32 = 0.045;
/// How far a stream sways off its own way, in shares of its speed, and off its own speed.
const SWAYS: f32 = 0.07;
const PULSES: f32 = 0.1;
/// Strands of a pour that look out for the walls they will meet, so that those are captured by then.
const SCOUTS: u8 = 24;
/// A parcel hits hard enough to throw drops up from here, m/s.
const SPLASH_SPEED: f32 = 2.2;
const SPLASH_DROPS: u32 = 2;
/// One in how many of them does, and the share of it that is thrown up again.
const SPLASH_ODDS: f32 = 0.4;
const SPLASH_SHARE: f32 = 0.35;
/// Floor this much above a parcel is a wall to it, not ground, m.
const WALL: f32 = 0.12;
/// A parcel that found no floor by then is gone, s.
const LIFE: f32 = 6.0;
/// A pour that starts lower than this over the floor and is not thrown wells up there instead of falling, m and m/s.
const WELLS_UNDER: f32 = 0.25;
const WELLS_SLOWER: f32 = 0.3;
const RAD: f32 = core::f32::consts::PI / 180.0;

/// One parcel in the air.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Drop {
    pub at: [f32; 3],
    pub speed: [f32; 3],
    /// m3.
    pub volume: f32,
    pub row: u8,
    /// Thrown up by a landing, so it throws none itself.
    pub second: bool,
    pub age: f32,
    /// Where it was when it came over ground nobody has seen yet: it flies on, and lands late where it crossed that ground.
    pub over: Option<[f32; 3]>,
    /// How long before it the one ahead of it in its strand left, s, and by how much another way, m/s; 0 for one on its own.
    pub gap: f32,
    pub pull: [f32; 3],
    /// What the air slows it as, m3: a strand flies as one, so its drops keep in line. 0 is what it is itself.
    pub flies_as: f32,
}

impl Drop {
    pub const NONE: Self = Self { at: [0.0; 3], speed: [0.0; 3], volume: 0.0, row: 0, second: false, age: 0.0, over: None, gap: 0.0, pull: [0.0; 3], flies_as: 0.0 };
}

/// What a parcel leaves on a wall, in that wall's own places.
#[derive(Clone, Copy, Debug)]
pub(super) struct Splat {
    pub wall: usize,
    pub at: [f32; 2],
    pub out: f32,
    pub along: [f32; 2],
    pub long: f32,
    pub wide: f32,
    pub volume: f32,
    pub speed: [f32; 2],
    pub row: u8,
    waited: f32,
}

/// A small counter-based generator: a pour looks the same each time it is replayed.
#[derive(Clone, Copy)]
pub(in crate::alloy::sims) struct Dice(pub(in crate::alloy::sims) u32);

impl Dice {
    /// The next number in 0..1.
    pub(in crate::alloy::sims) fn roll(&mut self) -> f32 {
        self.0 = self.0.wrapping_add(0x9E37_79B9);
        let mut z = self.0;
        z = (z ^ (z >> 16)).wrapping_mul(0x21F0_AAAD);
        z = (z ^ (z >> 15)).wrapping_mul(0x735A_2D97);
        ((z ^ (z >> 15)) >> 8) as f32 / 16_777_216.0
    }
}

/// A stream of a throw: drops that leave one after another while its way sways, so that it hangs in the air as one curved
/// thread, is drawn out and breaks.
#[derive(Clone, Copy, Default)]
struct Strand {
    from: [f32; 3],
    /// Its own way, and the one it sways to now.
    own: [f32; 3],
    speed: [f32; 3],
    /// What its speed turns by until its end.
    drift: [f32; 3],
    holds: f32,
    age: f32,
    /// When its last drop left on the pour's clock, s, and how fast.
    left: f32,
    last: [f32; 3],
}

/// One object's amount on its way out.
pub(super) struct Pour {
    row: u8,
    from: [f32; 3],
    radius: f32,
    /// The throw's axis, its launch speed, and the cosine-free half angle of its cone.
    axis: [f32; 3],
    power: f32,
    scatter: f32,
    /// m3 still to leave, per parcel, and per second.
    left: f32,
    parcel: f32,
    rate: f32,
    owed: f32,
    dice: Dice,
    waited: f32,
    strands: [Strand; STRANDS],
    /// How many of them run, and which is next.
    many: usize,
    turn: usize,
    /// How long it takes for all that has left to leave, s.
    clock: f32,
    scouts: u8,
}

impl Pour {
    pub(super) fn new(row: &FluidRow, ask: &Ask, throw: Impact, volume: f32, seed: u32) -> Self {
        let (yaw, pitch) = (throw.direction * RAD, throw.pitch * RAD);
        let (c, s) = (cos_f32(yaw), sin_f32(yaw));
        let f = ask.faces;
        let flat = [f[0] * c - f[1] * s, f[0] * s + f[1] * c];
        let axis = [flat[0] * cos_f32(pitch), flat[1] * cos_f32(pitch), sin_f32(pitch)];
        let n = (volume / PIECE).clamp(PIECES.0, PIECES.1);
        let rate = volume / ask.pour.unwrap_or(row.pour).max(super::STEP);
        let parcel = volume / n;
        // as many strands as it takes, and a mouth as wide as those fill
        let speed = throw.power.max(0.5);
        let many = (rate / (THICK * speed) * (1.0 + PARTS * throw.scatter * RAD)).clamp(1.0, STRANDS as f32) as usize;
        let mouth = 1.7 * sqrt_f32(rate / (core::f32::consts::PI * speed));
        Self {
            row: ask.row,
            from: [ask.at[0], ask.at[1], ask.at[2] + row.height.max(0.02)],
            radius: if throw.power < WELLS_SLOWER { row.radius } else { row.radius.min(mouth.max(0.006)) },
            axis,
            power: throw.power,
            scatter: throw.scatter * RAD,
            left: volume,
            parcel,
            rate,
            owed: 0.0,
            dice: Dice(seed),
            waited: 0.0,
            strands: [Strand::default(); STRANDS],
            many,
            turn: 0,
            clock: 0.0,
            scouts: SCOUTS,
        }
    }

    /// The next parcel of what is owed by now, moved by the time since it left.
    fn next(&mut self) -> Option<Drop> {
        if self.owed < self.parcel.min(self.left) || self.left <= 0.0 {
            return None;
        }
        // many small ones and a few big ones
        let r = self.dice.roll();
        let mut volume = (self.parcel * (0.08 + 3.4 * r * r * r)).min(self.left);
        self.owed -= volume;
        self.left -= volume;
        if self.left < self.parcel * 0.05 {
            volume += core::mem::take(&mut self.left);
        }
        let since = (self.owed.max(0.0) / self.rate).min(super::STEP);
        self.clock += volume / self.rate;
        self.turn = (self.turn + 1) % self.many;
        let was = self.strands[self.turn];
        if was.age >= was.holds {
            let mut new = self.strand();
            // it sways about its own way, from where it was
            if was.holds > 0.0 {
                let fast = len(was.own);
                let by = 1.0 + (self.dice.roll() - 0.5) * 2.0 * PULSES;
                let to = was.own.map(|v| v * by + (self.dice.roll() - 0.5) * 2.0 * SWAYS * fast);
                let speed = core::array::from_fn(|k| was.speed[k] + was.drift[k]);
                new = Strand { speed, drift: core::array::from_fn(|k| to[k] - speed[k]), holds: new.holds, age: 0.0, ..was };
            }
            self.strands[self.turn] = new;
        }
        let s = &self.strands[self.turn];
        let gap = if s.left > 0.0 { self.clock - s.left } else { 0.0 };
        let way = |age: f32| {
            let p = (age / s.holds).min(1.0);
            let by = p * p * (3.0 - 2.0 * p);
            [0, 1, 2].map(|k| s.speed[k] + s.drift[k] * by)
        };
        let mut d = Drop { at: s.from, speed: way(s.age + gap), volume, row: self.row, ..Drop::NONE };
        // what only runs out drips from all over its mouth
        if self.power < WELLS_SLOWER || self.dice.roll() < LOOSE {
            let own = self.strand();
            (d.at, d.speed) = (own.from, own.speed);
        } else {
            let off = len(d.speed) * APART;
            d.speed = d.speed.map(|v| v + (self.dice.roll() - 0.5) * 2.0 * off);
            let s = &mut self.strands[self.turn];
            if gap > 0.0 {
                (d.gap, d.pull) = (gap, core::array::from_fn(|k| s.last[k] - d.speed[k]));
            }
            d.flies_as = self.parcel;
            s.age += gap;
            (s.left, s.last) = (self.clock, d.speed);
        }
        (d.at, d.speed) = glide(d.at, d.speed, d.heft(), since);
        Some(d)
    }

    fn strand(&mut self) -> Strand {
        let d = &mut self.dice;
        let (turn, out) = (d.roll() * 2.0 * core::f32::consts::PI, sqrt_f32(d.roll()) * self.radius);
        // about the axis: two sides square to it, and a lean that thins out towards the cone's rim
        let a = self.axis;
        let side = if a[2].abs() > 0.99 { [1.0, 0.0, 0.0] } else { norm([-a[1], a[0], 0.0]) };
        let up = cross(a, side);
        let (roll, lean) = (d.roll() * 2.0 * core::f32::consts::PI, d.roll() * self.scatter);
        let (sl, cl) = (sin_f32(lean), cos_f32(lean));
        let speed = self.power * (0.72 + 0.36 * d.roll());
        let v: [f32; 3] = core::array::from_fn(|k| (a[k] * cl + (side[k] * cos_f32(roll) + up[k] * sin_f32(roll)) * sl) * speed);
        let holds = HOLDS.0 + (HOLDS.1 - HOLDS.0) * d.roll();
        // a throw leaves its mouth square to its way, what only runs out of one drops from all over it
        let (x, y) = (cos_f32(turn) * out, sin_f32(turn) * out);
        let from = if self.power < WELLS_SLOWER { [x, y, 0.0] } else { core::array::from_fn(|k| side[k] * x + up[k] * y) };
        Strand { from: core::array::from_fn(|k| self.from[k] + from[k]), own: v, speed: v, holds, ..Strand::default() }
    }
}

fn len(v: [f32; 3]) -> f32 {
    sqrt_f32(v[0] * v[0] + v[1] * v[1] + v[2] * v[2])
}

/// The radius of a round drop of that volume, m.
pub fn radius(volume: f32) -> f32 {
    pow_f32(volume.max(0.0) * 0.2387, 1.0 / 3.0)
}

/// What the air takes of a speed, per metre flown: a millimetre's drop falls no faster than 6.6 m/s, mist hangs.
fn drag(volume: f32) -> f32 {
    let r = radius(volume).max(5e-5);
    2.25e-4 / r * (1.0 + 4e-4 / r)
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn norm(a: [f32; 3]) -> [f32; 3] {
    let l = sqrt_f32(a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).max(1e-6);
    a.map(|v| v / l)
}

/// The pours under way and the parcels they threw.
#[derive(Default)]
pub(super) struct Drops {
    pours: Vec<Pour>,
    air: Vec<Drop>,
    /// What hit a wall that is still to be captured.
    stuck: Vec<Splat>,
}

impl Drops {
    pub(super) fn pour(&mut self, p: Pour) {
        self.pours.push(p);
    }

    pub(super) fn toss(&mut self, d: Drop) {
        if self.air.len() < FLYING_MAX {
            self.air.push(d);
        }
    }

    pub(super) fn clear(&mut self) {
        self.pours.clear();
        self.air.clear();
        self.stuck.clear();
    }

    pub(super) fn any(&self) -> bool {
        !self.pours.is_empty() || !self.air.is_empty() || !self.stuck.is_empty()
    }

    pub(super) fn flying(&self) -> &[Drop] {
        &self.air
    }

    pub(super) fn volume(&self) -> f64 {
        self.pours.iter().map(|p| p.left as f64).sum::<f64>() + self.air.iter().map(|d| d.volume as f64).sum::<f64>() + self.stuck.iter().map(|d| d.volume as f64).sum::<f64>()
    }

    /// Has the floor under every pour captured before it starts.
    pub(super) fn ask_floor(&self, field: &mut Field) {
        for p in &self.pours {
            field.want([p.from[0], p.from[1]], p.from[2]);
        }
    }

    /// `hides` for what nobody sees.
    pub(super) fn step(&mut self, field: &mut Field, walls: &mut Walls, hides: bool, dt: f32) {
        let Self { pours, air, stuck } = self;
        field.hides = hides;
        pours.retain_mut(|p| {
            // it starts once there is a floor to land on
            let floor = field.floor([p.from[0], p.from[1]], p.from[2]);
            if floor == Floor::Unknown {
                p.waited += dt;
                return p.waited < LIFE;
            }
            p.owed = (p.owed + p.rate * dt).min(p.left);
            if let Floor::At(z) = floor
                && p.power < WELLS_SLOWER
                && p.from[2] - z < WELLS_UNDER
            {
                let volume = core::mem::take(&mut p.owed);
                p.left -= volume;
                field.lay([p.from[0], p.from[1]], z, [1.0, 0.0], p.radius, p.radius, volume, [0.0; 2], p.row);
                return p.left > p.parcel * 1e-3;
            }
            while air.len() < FLYING_MAX {
                let Some(d) = p.next() else { break };
                if p.scouts > 0 && p.strands[p.turn].age <= 0.01 {
                    p.scouts -= 1;
                    scout(d, field, walls);
                }
                air.push(d);
            }
            p.left > 0.0
        });
        let mut i = 0;
        while i < air.len() {
            match fly(&mut air[i], field, dt) {
                Went::On => i += 1,
                Went::Lost => _ = air.swap_remove(i),
                Went::Down => {
                    let d = air.swap_remove(i);
                    land(d, field, air);
                }
                Went::Against(out) => {
                    let d = air.swap_remove(i);
                    strike(d, out, walls, air, stuck);
                }
            }
        }
        stuck.retain_mut(|s| {
            s.waited += dt;
            !walls.lay(s, hides) && s.waited < LIFE
        });
        field.hides = false;
    }
}

/// Flies `d` ahead of its time as far as the ground is known, and has the wall it meets captured.
fn scout(mut d: Drop, field: &mut Field, walls: &mut Walls) {
    for _ in 0..150 {
        match fly(&mut d, field, 2.0 * super::STEP) {
            Went::On if d.over.is_none() => {}
            Went::Against(out) => return walls.want(d.at, out),
            _ => return,
        }
    }
}

/// Where a parcel is after `dt` of free flight, and how fast.
fn glide(at: [f32; 3], v: [f32; 3], volume: f32, dt: f32) -> ([f32; 3], [f32; 3]) {
    let thrown = 1.0 / (1.0 + drag(volume) * sqrt_f32(v[0] * v[0] + v[1] * v[1] + v[2] * v[2]) * dt);
    let v = [v[0] * thrown, v[1] * thrown, v[2] * thrown - GRAVITY * dt];
    ([at[0] + v[0] * dt, at[1] + v[1] * dt, at[2] + v[2] * dt], v)
}

impl Drop {
    /// How far the next of its strand is ahead of it, m, and which way; none for one on its own.
    pub fn ahead(&self) -> [f32; 3] {
        core::array::from_fn(|k| self.speed[k] * self.gap + self.pull[k] * self.age)
    }

    fn heft(&self) -> f32 {
        if self.flies_as > 0.0 { self.flies_as } else { self.volume }
    }

    /// This parcel `since` seconds on, by the steps it will be moved in, were there nothing in its way.
    pub fn later(mut self, since: f32) -> Self {
        let mut left = since.max(0.0);
        self.age += left;
        while left > 0.0 {
            (self.at, self.speed) = glide(self.at, self.speed, self.heft(), left.min(super::STEP));
            left -= super::STEP;
        }
        self
    }
}

/// How a step of a parcel ended.
enum Went {
    On,
    Lost,
    Down,
    /// On a wall, with the way out of it.
    Against([f32; 3]),
}

/// Moves one parcel.
fn fly(d: &mut Drop, field: &mut Field, dt: f32) -> Went {
    d.age += dt;
    if d.age >= LIFE {
        return Went::Lost;
    }
    let (on, v) = glide(d.at, d.speed, d.heft(), dt);
    let to = [on[0], on[1]];
    let from = d.over.unwrap_or(d.at);
    let floor = field.floor(to, from[2]);
    if floor == Floor::Unknown {
        field.want(to, from[2]);
        d.over = Some(from);
        (d.at, d.speed) = (on, v);
        return Went::On;
    }
    let closed = matches!(floor, Floor::At(z) if z > from[2] + WALL);
    // the cells a wall stands in are closed to their middle and past it, so there it may be a little farther on
    let way: [f32; 3] = core::array::from_fn(|k| on[k] - from[k]);
    let far = if closed { 1.0 + 0.04 / len(way).max(1e-4) } else { 1.0 };
    if let Some((at, out)) = field.hit(from, core::array::from_fn(|k| from[k] + way[k] * far)) {
        (d.at, d.speed, d.over) = (at, v, None);
        return Went::Against(out);
    }
    match floor {
        Floor::At(_) if closed => {
            // something upright with no face to it: it runs down that, or is inside by now
            (d.speed[0], d.speed[1]) = (d.speed[0] * -0.08, d.speed[1] * -0.08);
            if d.over.take().is_some() { Went::Lost } else { Went::On }
        }
        Floor::At(z) => {
            (d.at, d.speed) = (on, v);
            let blind = d.over.take().is_some();
            if on[2] > z {
                return Went::On;
            }
            let ago = if blind && v[2] < 0.0 { ((z - on[2]) / -v[2]).min(d.age) } else { 0.0 };
            d.at = [on[0] - v[0] * ago, on[1] - v[1] * ago, z];
            Went::Down
        }
        _ => {
            d.speed = v;
            // it may have come through the ground on its way there, in the corner under a wall
            if let Floor::At(z) = field.floor([from[0], from[1]], from[2])
                && on[2] < z
                && from[2] >= z
            {
                (d.at, d.over) = ([from[0], from[1], z], None);
                return Went::Down;
            }
            (d.at, d.over) = (on, None);
            Went::On
        }
    }
}

/// Leaves a parcel on the wall it hit, and throws a few drops back off it when it hit hard.
fn strike(d: Drop, out: [f32; 3], walls: &mut Walls, air: &mut Vec<Drop>, stuck: &mut Vec<Splat>) {
    let v = d.speed;
    let into = -(v[0] * out[0] + v[1] * out[1] + v[2] * out[2]);
    let slides: [f32; 3] = core::array::from_fn(|k| v[k] + out[k] * into);
    let speed = len(v);
    let off = core::array::from_fn(|k| d.at[k] + out[k] * 0.01);
    let mut volume = d.volume;
    let Some(wall) = walls.at(d.at, out) else {
        // no room for one more wall: it falls down before it
        air.push(Drop { at: off, speed: [out[0] * 0.1, out[1] * 0.1, slides[2].min(0.0) * 0.5], second: true, gap: 0.0, pull: [0.0; 3], flies_as: 0.0, over: None, ..d });
        return;
    };
    let mut dice = Dice(d.volume.to_bits() ^ d.at[2].to_bits().rotate_left(7) ^ d.at[1].to_bits());
    if !d.second && speed > SPLASH_SPEED && air.len() + (SPLASH_DROPS as usize) < FLYING_MAX && dice.roll() < SPLASH_ODDS {
        let back = volume * SPLASH_SHARE * 0.6;
        volume -= back;
        for _ in 0..SPLASH_DROPS {
            let kick = speed * (0.06 + 0.16 * dice.roll());
            let wild = [dice.roll(), dice.roll(), dice.roll()].map(|r| (r - 0.5) * speed * 0.35);
            let speed = core::array::from_fn(|k| slides[k] * 0.3 + out[k] * kick + wild[k]);
            air.push(Drop { at: off, speed, volume: back / SPLASH_DROPS as f32, second: true, gap: 0.0, pull: [0.0; 3], flies_as: 0.0, over: None, ..d });
        }
    }
    let frame = walls.frame(wall);
    let [x, y, z] = frame.local(d.at);
    let [right, up, _] = frame.way(slides);
    let slides = [right, up];
    let flat = sqrt_f32(slides[0] * slides[0] + slides[1] * slides[1]);
    let steep = (flat / into.max(0.4)).min(3.5);
    let wide = 0.75 * pow_f32(volume, 1.0 / 3.0) * (1.0 + 0.35 * sqrt_f32(speed));
    let along = if flat > 1e-3 { [slides[0] / flat, slides[1] / flat] } else { [1.0, 0.0] };
    stuck.push(Splat { wall, at: [x, y], out: z, along, long: wide * (1.0 + steep), wide, volume, speed: slides.map(|v| v * 0.3), row: d.row, waited: 0.0 });
}

/// Lays a parcel down where it hit, and throws a few drops up when it hit hard.
fn land(d: Drop, field: &mut Field, air: &mut Vec<Drop>) {
    let v = d.speed;
    let flat = sqrt_f32(v[0] * v[0] + v[1] * v[1]);
    let speed = sqrt_f32(flat * flat + v[2] * v[2]);
    let mut volume = d.volume;
    let mut dice = Dice(d.volume.to_bits() ^ d.at[0].to_bits().rotate_left(7) ^ d.at[1].to_bits());
    if !d.second && speed > SPLASH_SPEED && air.len() + (SPLASH_DROPS as usize) < FLYING_MAX && dice.roll() < SPLASH_ODDS {
        let up = volume * SPLASH_SHARE;
        volume -= up;
        for _ in 0..SPLASH_DROPS {
            let (turn, kick) = (dice.roll() * 2.0 * core::f32::consts::PI, speed * (0.12 + 0.2 * dice.roll()));
            let speed = [v[0] * 0.45 + cos_f32(turn) * kick, v[1] * 0.45 + sin_f32(turn) * kick, kick * (0.5 + dice.roll())];
            air.push(Drop { at: [d.at[0], d.at[1], d.at[2] + 0.005], speed, volume: up / SPLASH_DROPS as f32, second: true, gap: 0.0, pull: [0.0; 3], flies_as: 0.0, ..d });
        }
    }
    let steep = (flat / v[2].abs().max(0.4)).min(3.5);
    let wide = 0.75 * pow_f32(volume, 1.0 / 3.0) * (1.0 + 0.35 * sqrt_f32(speed));
    let along = if flat > 1e-3 { [v[0] / flat, v[1] / flat] } else { [1.0, 0.0] };
    field.lay([d.at[0], d.at[1]], d.at[2], along, wide * (1.0 + steep), wide, volume, [v[0], v[1]], d.row);
}