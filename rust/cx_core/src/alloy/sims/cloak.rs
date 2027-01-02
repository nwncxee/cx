//! A cloak that hangs from its wearer's shoulders and swings (docs/spec/dangly-motions.md, section 5d).
//!
//! The game animates a cloak with three chains of four bones under its collar. This lets the same chains swing as cloth does: it has weight, the air
//! takes hold of it, the body is in its way, and the pose that the animation would have had pulls at it a little. What it answers is a turn for each
//! of the twelve bones, so whoever composes the cloak later composes it as it swings.
//!
//! Everything here is in the world, in metres, and goes by the lengths of the pose it is handed: a halfling's cloak swings faster than a half-orc's.

use super::types::Vec3F;
use super::{dangly_air_at_part, dangly_air_sample_part};
use crate::alloy::db::arena::layout::sqrt;
use crate::math::{abs_f32, atan2_f32, clamp_f32, cos_f32, exp_f32, max_f32, min_f32, quat_mul, quat_transform, sin_f32, v3_add, v3_cross, v3_dot, v3_scale, v3_sub};

pub(super) type V3 = [f32; 3];
/// `x`, `y`, `z`, `w`.
type Quat = [f32; 4];

/// Left, middle, right.
pub const CHAINS: usize = 3;
/// Bones of a chain.
pub const BONES: usize = 4;
/// Where its bones begin, and its hem.
pub const JOINTS: usize = BONES + 1;
/// How many pieces of a body it keeps out of.
pub const CAPSULES: usize = 10;

/// By chain and joint.
pub type Joints = [[V3; JOINTS]; CHAINS];

const GRAVITY: f32 = 9.81;
/// The longest piece of time that is gone through at once, and the longest that a step makes up for.
const SUB_DT: f32 = 1.0 / 90.0;
const MAX_DT: f32 = 0.1;
const MAX_SUBSTEPS: usize = 9;
const ITERATIONS: usize = 4;
/// A cloak whose collar went further than this in a step was put there.
const TELEPORT: f32 = 1.0;
/// Nothing of it is faster, in metres a second.
const MAX_SPEED: f32 = 12.0;
/// How much of the way its wearer goes, and of his turn, it goes along without being pulled. All of it would be a cloak that never lags, and none a
/// pendulum on a walking man, which throws its hem half a metre.
const CARRIED: f32 = 0.65;
const CARRIED_TURN: f32 = 0.5;
/// What air that goes straight at the cloth does to it, by its speed squared; and along the cloth, by its speed.
const DRAG: f32 = 0.32;
const SKIN_DRAG: f32 = 0.35;
/// How much of the area's wind comes through to somebody's back.
const SHELTER: f32 = 0.5;
/// How much of the gusts it feels: it is heavy, and the short ones are over before it moves.
const GUSTS: f32 = 0.7;
/// What the animation's pose pulls with and how much of its motion it hands on, by joint.
const PULL: [f32; JOINTS] = [0.0, 24.0, 10.0, 6.0, 4.0];
const FOLLOW: [f32; JOINTS] = [0.0, 4.8, 2.8, 2.2, 1.8];
/// How long the cloth takes to believe the animation, which whips a cloak about in every blow: what pulls at it and limits it is a calmer one.
const CALMS: f32 = 0.18;
/// How fast its own motion dies away.
const DAMPING: f32 = 0.8;
/// How far to the front of where the animation has it each joint goes freely, by how far under the collar it is, and what holds it back from there on:
/// wind from behind lays a cloak against the legs, and does not wrap it around them.
const FRONT: f32 = 0.08;
const HOLDS: f32 = 90.0;
/// The cosine of how far each bone may swing from where the animation has it: 30, 45, 55 and 60 degrees.
const CONE: [f32; BONES] = [0.866_025_4, 0.707_106_8, 0.573_576_4, 0.5];
/// Cloth between two chains folds, and does not stretch: shares of the distance that the animation has them at.
const NARROW: f32 = 0.55;
const WIDE: f32 = 1.12;
const ACROSS: f32 = 0.5;
/// The cosines of how far from hanging straight down a bone of the animation is that hangs by its weight, and one that does not.
const HANGS: f32 = 0.906_307_8;
const FLIES: f32 = 0.707_106_8;
/// Between the cloth and a limb.
const CLEARANCE: f32 = 0.025;
/// What the animation itself has in the cloth, an arm under it or the shoulders, gives way down to this much of its girth; legs and hips do not.
const GIRTH: f32 = 0.5;
/// How fast a limb that is in the cloth gets out of it, over its own speed, in metres a second: at once would be a leap.
pub(super) const PARTS: f32 = 0.6;
/// The cloth goes on past the outer chains: by this much of the way from the middle one to the side, and to the front.
const EDGE: f32 = 0.2;
const EDGE_FRONT: f32 = 0.35;
/// Above the ground.
const HEM: f32 = 0.015;
/// How long it takes from the animation to the cloth, or back.
const FADE: f32 = 0.3;
const TINY: f32 = 1e-6;

/// A limb: what is nearer to the line than `r` is in it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Capsule {
    pub a: V3,
    pub b: V3,
    pub r: f32,
    /// The cloth is out of it even where the animation has it in there.
    pub firm: bool,
    /// So it is out of this, but for the room there is between cloth and limb: that, it gives way by.
    pub solid: bool,
}

/// What the cloak hangs on in this step.
#[derive(Clone, Copy, Debug)]
pub struct Hung {
    /// Where the animation has its joints.
    pub joints: Joints,
    /// Away from the wearer's back, and away from the ground.
    pub back: V3,
    pub up: V3,
    /// How high the ground is, along [`Self::up`].
    pub ground: f32,
    pub limbs: [Capsule; CAPSULES],
    pub limbs_n: usize,
}

/// The air, in metres a second; the clock is what its gusts go by.
#[derive(Clone, Copy, Debug, Default)]
pub struct Air {
    pub mean: V3,
    pub clock: f32,
}

/// A cloak on somebody's shoulders.
#[derive(Clone, Copy, Debug)]
pub struct Cloak {
    x: Joints,
    /// Against whatever it is carried along with.
    v: Joints,
    was: Hung,
    /// Which way the bones of the calmer animation go.
    calm: [[V3; BONES]; CHAINS],
    /// How much of it swings; the rest is the animation's.
    share: f32,
    hangs: bool,
}

impl Default for Cloak {
    fn default() -> Self {
        let was = Hung { joints: [[[0.0; 3]; JOINTS]; CHAINS], back: [0.0; 3], up: [0.0; 3], ground: 0.0, limbs: [Capsule::default(); CAPSULES], limbs_n: 0 };
        Self { x: was.joints, v: was.joints, was, calm: [[[0.0; 3]; BONES]; CHAINS], share: 0.0, hangs: false }
    }
}

/// How much of a cloak swings that hangs `high` over the ground and is `long`: all of it on somebody who stands, walks or fights, and nothing of it on
/// somebody who sits, kneels or lies, whose animation lays it out on the ground, nor on one who rides or flies, where nobody knows what is below.
/// (Of the game's own 158 animations of a cloak, those on the feet have it at 0.76 of its length and more but for the lowest point of a lunge, and those
/// on the ground at 0.71 and less.)
pub fn swings(high: f32, long: f32) -> f32 {
    if !(long > TINY) || !high.is_finite() {
        return 0.0;
    }
    let at = high / long;
    min_f32(ramp(at, 0.72, 0.82), 1.0 - ramp(at, 1.15, 1.35))
}

fn ramp(v: f32, from: f32, to: f32) -> f32 {
    clamp_f32((v - from) / (to - from), 0.0, 1.0)
}

pub(super) fn lerp(a: V3, b: V3, t: f32) -> V3 {
    v3_add(a, v3_scale(v3_sub(b, a), t))
}

// (by the CPU's own root: `v3_len` has to do without, and there are some hundreds of them in a step)
fn len_of(v: V3) -> f32 {
    sqrt(v3_dot(v, v))
}

fn dir_of(v: V3) -> V3 {
    let l = len_of(v);
    if l > 0.0 { v3_scale(v, 1.0 / l) } else { [0.0; 3] }
}

fn finite(v: V3) -> bool {
    v.iter().all(|c| c.is_finite())
}

/// What lies between two cloaks that hang on the same body.
fn between(a: &Hung, b: &Hung, t: f32) -> Hung {
    let mut to = *b;
    if t >= 1.0 {
        return to;
    }
    for c in 0..CHAINS {
        for j in 0..JOINTS {
            to.joints[c][j] = lerp(a.joints[c][j], b.joints[c][j], t);
        }
    }
    for (l, (from, now)) in to.limbs.iter_mut().zip(a.limbs.iter().zip(&b.limbs)) {
        *l = Capsule { a: lerp(from.a, now.a, t), b: lerp(from.b, now.b, t), ..*now };
    }
    to.ground = a.ground + (b.ground - a.ground) * t;
    to
}

/// `cur` no further from `rest` than the angle of that cosine, and as long as it was.
fn within(cur: V3, rest: V3, cos: f32) -> V3 {
    let (long, a) = (len_of(cur), dir_of(rest));
    if !(long > TINY) || v3_dot(a, a) < 0.5 {
        return cur;
    }
    let b = v3_scale(cur, 1.0 / long);
    let is = v3_dot(a, b);
    if is >= cos {
        return cur;
    }
    let side = dir_of(v3_sub(b, v3_scale(a, is)));
    v3_scale(v3_add(v3_scale(a, cos), v3_scale(side, sqrt(max_f32(0.0, 1.0 - cos * cos)))), long)
}

/// How far along `p` to `q` and along `a` to `b` the two lines are nearest.
pub(super) fn nearest(p: V3, q: V3, a: V3, b: V3) -> (f32, f32) {
    let (d, e, r) = (v3_sub(q, p), v3_sub(b, a), v3_sub(p, a));
    let (dd, ee, f) = (v3_dot(d, d), v3_dot(e, e), v3_dot(e, r));
    if dd <= TINY {
        return (0.0, if ee <= TINY { 0.0 } else { clamp_f32(f / ee, 0.0, 1.0) });
    }
    let c = v3_dot(d, r);
    if ee <= TINY {
        return (clamp_f32(-c / dd, 0.0, 1.0), 0.0);
    }
    let g = v3_dot(d, e);
    let apart = dd * ee - g * g;
    let s = if apart > TINY { clamp_f32((g * f - c * ee) / apart, 0.0, 1.0) } else { 0.5 };
    let t = (g * s + f) / ee;
    if t < 0.0 {
        (clamp_f32(-c / dd, 0.0, 1.0), 0.0)
    } else if t > 1.0 {
        (clamp_f32((g - c) / dd, 0.0, 1.0), 1.0)
    } else {
        (s, t)
    }
}

/// How far `p`, a point of the cloth, is to be moved so that it is out of `l`, on the side where the animation has it, at `rest`.
pub(super) fn out_of(l: &Capsule, on: V3, p: V3, rest: V3, back: V3) -> Option<V3> {
    let line = v3_sub(l.b, l.a);
    let t = clamp_f32(v3_dot(v3_sub(rest, l.a), line) / max_f32(v3_dot(line, line), TINY), 0.0, 1.0);
    let side = v3_sub(rest, v3_add(l.a, v3_scale(line, t)));
    let off = len_of(side);
    let all = l.r + CLEARANCE;
    let r = if l.firm { all } else { max_f32(min_f32(all, off), if l.solid { l.r } else { l.r * GIRTH }) };
    let d = v3_sub(p, on);
    let far = len_of(d);
    if !(far < r) {
        return None;
    }
    // (a leg of his that is where the animation has the cloth has no side of its own to push it to, so it is his back's)
    let to = if l.firm { v3_add(side, v3_scale(back, all)) } else { side };
    let side = if len_of(to) > TINY && !(l.firm && v3_dot(to, back) < 0.0) { dir_of(to) } else { back };
    let past = v3_dot(d, side);
    Some(if past > 0.0 && far > TINY { v3_scale(d, r / far - 1.0) } else { v3_scale(side, r - past) })
}

/// What a limb did to a joint in a piece of a step: which way it pushed, and how fast it goes that way itself.
type Hit = Option<(V3, f32)>;

impl Cloak {
    /// It hangs as the animation has it, and nothing of it moves: after a step that nobody saw, or one that it did not take part in.
    pub fn rests(&mut self) {
        (self.hangs, self.share) = (false, 0.0);
    }

    /// Where its joints are; for checks.
    pub fn joints(&self) -> &Joints {
        &self.x
    }

    fn hang(&mut self, on: &Hung) {
        (self.x, self.v, self.was, self.hangs) = (on.joints, [[[0.0; 3]; JOINTS]; CHAINS], *on, true);
        self.calm = on.joints.map(|l| core::array::from_fn(|b| dir_of(v3_sub(l[b + 1], l[b]))));
    }

    /// `on` with the calmer animation `dt` later, whose bones are as long.
    fn calmed(&mut self, on: &Hung, dt: f32) -> Hung {
        let (mut to, near) = (*on, 1.0 - exp_f32(-dt / CALMS));
        for c in 0..CHAINS {
            for b in 0..BONES {
                let bone = v3_sub(on.joints[c][b + 1], on.joints[c][b]);
                let (long, is) = (len_of(bone), dir_of(bone));
                let goes = dir_of(lerp(self.calm[c][b], is, near));
                self.calm[c][b] = if v3_dot(goes, goes) > 0.5 { goes } else { is };
                to.joints[c][b + 1] = v3_add(to.joints[c][b], v3_scale(self.calm[c][b], long));
            }
        }
        to
    }

    /// Goes on by `dt` to where it hangs `on` now, `share` of it swinging once it had the time to fade. How much of it swings: with nothing it is the animation's.
    pub fn step(&mut self, on: &Hung, air: Option<&Air>, share: f32, dt: f32) -> f32 {
        let sound = on.joints.iter().flatten().all(|&p| finite(p)) && finite(on.back) && finite(on.up) && on.ground.is_finite();
        let dt = if dt > 0.0 { min_f32(dt, MAX_DT) } else { 0.0 };
        let to = clamp_f32(share, 0.0, 1.0);
        if !sound || !to.is_finite() || to == 0.0 && self.share <= 0.0 {
            self.rests();
            return 0.0;
        }
        let collar = |h: &Hung| v3_scale(v3_add(v3_add(h.joints[0][0], h.joints[1][0]), h.joints[2][0]), 1.0 / CHAINS as f32);
        if !self.hangs || self.was.limbs_n != on.limbs_n || !(len_of(v3_sub(collar(on), collar(&self.was))) < TELEPORT) {
            // (nothing is seen of the change: it begins where the animation has it)
            self.hang(on);
            self.share = to;
            return self.share;
        }
        if dt == 0.0 {
            return self.share;
        }
        self.share += clamp_f32(to - self.share, -dt / FADE, dt / FADE);
        if self.share <= 0.0 {
            self.rests();
            return 0.0;
        }

        let raw = on;
        let on = &self.calmed(raw, dt);
        let n = ((dt / SUB_DT + 0.99) as usize).clamp(1, MAX_SUBSTEPS);
        let (h, was) = (dt / n as f32, self.was);
        let along = v3_scale(v3_sub(collar(on), collar(&was)), CARRIED / n as f32);
        let across = |h: &Hung| v3_sub(h.joints[CHAINS - 1][0], h.joints[0][0]);
        let (a, b) = (across(&was), across(on));
        let turn = atan2_f32(v3_dot(v3_cross(a, b), on.up), v3_dot(a, b)) * CARRIED_TURN / n as f32;
        let (half, whole) = (turn * 0.5, v3_scale(along, 1.0 / h));
        let (sin, cos) = (sin_f32(half), cos_f32(half));
        let turn = [on.up[0] * sin, on.up[1] * sin, on.up[2] * sin, cos];
        let mut blows = [[[0.0; 3]; JOINTS]; CHAINS];
        if let Some(a) = air {
            // (once in a step: the cloth does not go far enough in one to come into another gust)
            let at = collar(on);
            let wind = dangly_air_sample_part(v3f(at), a.clock, v3f(v3_scale(a.mean, SHELTER)), GUSTS);
            for (to, &x) in blows.iter_mut().flatten().zip(self.x.iter().flatten()) {
                let v = dangly_air_at_part(&wind, v3f(v3_sub(x, at)));
                *to = [v.x, v.y, v.z];
            }
        }
        let mut from = was;
        for k in 1..=n {
            let now = between(&was, on, k as f32 / n as f32);
            self.sub(&from, &now, h, whole, turn, &blows);
            from = now;
        }
        self.was = *on;
        if !self.x.iter().flatten().chain(self.v.iter().flatten()).all(|&p| finite(p)) {
            self.hang(raw);
        }
        self.share
    }

    /// One piece of a step, over which the wearer goes from `was` to `on`, and the cloth is taken along by `along` a second and by `turn`.
    fn sub(&mut self, was: &Hung, on: &Hung, h: f32, along: V3, turn: Quat, blows: &Joints) {
        let rest = &on.joints;
        let fades = exp_f32(-DAMPING * h);
        let pivot = was.joints[1][0];
        let mut set = self.x;
        let mut go = self.x;
        let mut free = self.v;
        let mut hit = [[None; JOINTS]; CHAINS];
        for c in 0..CHAINS {
            for j in 1..JOINTS {
                let (x, v) = (self.x[c][j], self.v[c][j]);
                let hangs = dir_of(v3_sub(x, self.x[c][j - 1]));
                let (l, r) = (c.saturating_sub(1), (c + 1).min(CHAINS - 1));
                let n = dir_of(v3_cross(hangs, v3_sub(self.x[r][j], self.x[l][j])));

                // the air goes by at what it blows and at what the cloth itself goes
                let u = v3_sub(blows[c][j], v3_add(v, along));
                let at = v3_dot(u, n);
                let mut a = v3_add(v3_scale(n, DRAG * abs_f32(at) * at), v3_scale(v3_sub(u, v3_scale(n, at)), SKIN_DRAG));

                // where the animation has it hang, that is how it hangs by its weight: its own curve over the back is part of that
                let down = v3_scale(on.up, -GRAVITY);
                let bone = dir_of(v3_sub(rest[c][j], rest[c][j - 1]));
                let plumb = ramp(-v3_dot(bone, on.up), FLIES, HANGS);
                let aside = v3_sub(down, v3_scale(bone, v3_dot(down, bone)));
                a = v3_add(a, v3_sub(down, v3_scale(aside, plumb)));

                let front = -v3_dot(v3_sub(x, rest[c][j]), on.back) - FRONT * j as f32 / BONES as f32;
                if front > 0.0 {
                    a = v3_add(a, v3_scale(on.back, HOLDS * front));
                }

                let goes = v3_sub(v3_scale(v3_sub(rest[c][j], was.joints[c][j]), 1.0 / h), along);
                a = v3_add(a, v3_add(v3_scale(v3_sub(rest[c][j], x), PULL[j]), v3_scale(v3_sub(goes, v), FOLLOW[j])));

                let v = v3_scale(v3_add(v, v3_scale(a, h)), fades);
                let fast = len_of(v);
                let v = if fast > MAX_SPEED { v3_scale(v, MAX_SPEED / fast) } else { v };
                set[c][j] = v3_add(v3_add(pivot, quat_transform(turn, v3_sub(x, pivot))), v3_scale(along, h));
                go[c][j] = v3_add(set[c][j], v3_scale(v, h));
                free[c][j] = v;
            }
            go[c][0] = rest[c][0];
        }
        for k in 0..ITERATIONS {
            lengths(&mut go, rest, false);
            widths(&mut go, rest);
            cones(&mut go, rest);
            if k + 2 >= ITERATIONS {
                limbs(&mut go, &self.x, was, on, h, &mut hit);
            }
            ground(&mut go, on);
        }
        lengths(&mut go, rest, true);
        for c in 0..CHAINS {
            for j in 1..JOINTS {
                let mut v = v3_scale(v3_sub(go[c][j], set[c][j]), 1.0 / h);
                // a limb takes the cloth along and does not throw it
                if let Some((way, speed)) = hit[c][j] {
                    let most = max_f32(speed - v3_dot(along, way), v3_dot(free[c][j], way));
                    v = v3_sub(v, v3_scale(way, max_f32(0.0, v3_dot(v, way) - max_f32(most, 0.0))));
                }
                let fast = len_of(v);
                self.v[c][j] = if fast > MAX_SPEED { v3_scale(v, MAX_SPEED / fast) } else { v };
            }
        }
        self.x = go;
    }

    /// The turn of each bone under the one above it, from `collar`, that of what the chains hang on, and `bones`, those of the animation, all in the world.
    pub fn turns(&self, on: &Joints, collar: Quat, bones: &[[Quat; BONES]; CHAINS]) -> [[Quat; BONES]; CHAINS] {
        let mut to = *bones;
        for c in 0..CHAINS {
            let mut above = collar;
            for b in 0..BONES {
                let turn = swung(way(on, c, b), way(&self.x, c, b));
                let [x, y, z, w] = if turn[3] < 0.0 { turn.map(|k| -k) } else { turn };
                let s = self.share;
                let turned = quat_mul(unit([x * s, y * s, z * s, w * s + 1.0 - s]), bones[c][b]);
                to[c][b] = unit(quat_mul([-above[0], -above[1], -above[2], above[3]], turned));
                above = turned;
            }
        }
        to
    }
}

fn v3f(v: V3) -> Vec3F {
    Vec3F { x: v[0], y: v[1], z: v[2] }
}

fn unit(q: Quat) -> Quat {
    let long = sqrt(q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3]);
    if long > TINY { q.map(|c| c / long) } else { [0.0, 0.0, 0.0, 1.0] }
}

/// Which way a bone goes, and which way the cloth lies across it, from the chain on its left to that on its right.
fn way(x: &Joints, c: usize, b: usize) -> (V3, V3) {
    let (l, r) = (c.saturating_sub(1), (c + 1).min(CHAINS - 1));
    let goes = dir_of(v3_sub(x[c][b + 1], x[c][b]));
    let across = v3_add(v3_sub(x[r][b], x[l][b]), v3_sub(x[r][b + 1], x[l][b + 1]));
    (goes, dir_of(v3_sub(across, v3_scale(goes, v3_dot(across, goes)))))
}

/// The turn that takes a bone and the cloth across it from one way to another.
fn swung(from: (V3, V3), to: (V3, V3)) -> Quat {
    let [x, y, z] = v3_cross(from.0, to.0);
    let w = 1.0 + v3_dot(from.0, to.0);
    // (the other way altogether: about what lies across)
    let arc = if w > 1e-4 { unit([x, y, z, w]) } else { [from.1[0], from.1[1], from.1[2], 0.0] };
    let side = quat_transform(arc, from.1);
    let half = 0.5 * atan2_f32(v3_dot(v3_cross(side, to.1), to.0), v3_dot(side, to.1));
    let sin = sin_f32(half);
    unit(quat_mul([to.0[0] * sin, to.0[1] * sin, to.0[2] * sin, cos_f32(half)], arc))
}

/// Every bone is as long as it is. Both ends give way, but the collar never; `last` they are put exactly, each one under the one before.
fn lengths(x: &mut Joints, rest: &Joints, last: bool) {
    for c in 0..CHAINS {
        for j in 1..JOINTS {
            let long = len_of(v3_sub(rest[c][j], rest[c][j - 1]));
            let d = v3_sub(x[c][j], x[c][j - 1]);
            let is = len_of(d);
            if !(is > TINY) {
                x[c][j] = v3_add(x[c][j - 1], v3_sub(rest[c][j], rest[c][j - 1]));
                continue;
            }
            let less = v3_scale(d, (is - long) / is);
            if last || j == 1 {
                x[c][j] = v3_sub(x[c][j], less);
            } else {
                x[c][j] = v3_sub(x[c][j], v3_scale(less, 0.5));
                x[c][j - 1] = v3_add(x[c][j - 1], v3_scale(less, 0.5));
            }
        }
    }
}

fn widths(x: &mut Joints, rest: &Joints) {
    for c in 1..CHAINS {
        for j in 1..JOINTS {
            let wide = len_of(v3_sub(rest[c][j], rest[c - 1][j]));
            let d = v3_sub(x[c][j], x[c - 1][j]);
            let is = len_of(d);
            if !(is > TINY) {
                continue;
            }
            let by = v3_scale(d, (is - clamp_f32(is, wide * NARROW, wide * WIDE)) / is * ACROSS * 0.5);
            x[c][j] = v3_sub(x[c][j], by);
            x[c - 1][j] = v3_add(x[c - 1][j], by);
        }
    }
}

fn cones(x: &mut Joints, rest: &Joints) {
    for c in 0..CHAINS {
        for j in 1..JOINTS {
            let d = within(v3_sub(x[c][j], x[c][j - 1]), v3_sub(rest[c][j], rest[c][j - 1]), CONE[j - 1]);
            x[c][j] = v3_add(x[c][j - 1], d);
        }
    }
}

/// The lines of the cloth that are kept out of the body: the chains, those midway between them, and its edges, each between two chains, `.2` of the
/// way from the first to the second.
const LINES: [(usize, usize, f32); CHAINS * 2 + 1] = [(0, 1, -EDGE), (0, 0, 0.0), (0, 1, 0.5), (1, 1, 0.0), (1, 2, 0.5), (2, 2, 0.0), (2, 1, -EDGE)];

fn line(x: &Joints, (c, d, t): (usize, usize, f32), j: usize, edge: V3) -> V3 {
    let p = lerp(x[c][j], x[d][j], t);
    if t < 0.0 { v3_add(p, edge) } else { p }
}

/// The cloth is out of the body, or on its way out: what came in since it was at `old` and the wearer as he `was` goes at once, and no faster than
/// [`PARTS`] what was in there before.
fn limbs(x: &mut Joints, old: &Joints, was: &Hung, on: &Hung, h: f32, hit: &mut [[Hit; JOINTS]; CHAINS]) {
    // (how far one limb may move a bone that another is then held against)
    const SLACK: f32 = 0.05;
    let wide = len_of(v3_sub(on.joints[CHAINS - 1][0], on.joints[0][0])) * 0.5;
    let edge = v3_scale(on.back, -EDGE_FRONT * wide);
    let mut lies = [([0.0; 3], 0.0); LINES.len() * BONES];
    for (k, to) in lies.iter_mut().enumerate() {
        let (l, j) = (LINES[k / BONES], k % BONES);
        let (p, q) = (line(x, l, j, edge), line(x, l, j + 1, edge));
        *to = (lerp(p, q, 0.5), 0.5 * len_of(v3_sub(q, p)) + SLACK);
    }
    for (l, before) in on.limbs.iter().zip(&was.limbs).take(on.limbs_n) {
        let (amid, half) = (lerp(l.a, l.b, 0.5), len_of(v3_sub(l.b, l.a)) * 0.5 + l.r + CLEARANCE);
        for (k, &of) in LINES.iter().enumerate() {
            // (the edges begin under the shoulders)
            for j in if of.2 < 0.0 { 2 } else { 1 }..JOINTS {
                // most are nowhere near
                let (at, reach) = lies[k * BONES + j - 1];
                let way = v3_sub(at, amid);
                if v3_dot(way, way) > (half + reach) * (half + reach) {
                    continue;
                }
                let (p, q) = (line(x, of, j - 1, edge), line(x, of, j, edge));
                let (s, t) = nearest(p, q, l.a, l.b);
                let rest = lerp(line(&on.joints, of, j - 1, edge), line(&on.joints, of, j, edge), s);
                let spot = lerp(l.a, l.b, t);
                let at = lerp(p, q, s);
                let Some(by) = out_of(l, spot, at, rest, on.back) else { continue };
                // what is pinned does not give way, so the other end does for both
                let above = if j == 1 { 0.0 } else { 1.0 - s };
                let all = above * above + s * s;
                let deep = len_of(by);
                if !(all > 1e-3) || !(deep > TINY) {
                    continue;
                }
                let way = v3_scale(by, 1.0 / deep);
                let went = v3_dot(v3_sub(spot, lerp(before.a, before.b, t)), way);
                let came = v3_dot(v3_sub(lerp(line(old, of, j - 1, edge), line(old, of, j, edge), s), at), way);
                // (`came` is less than nothing where another line has taken it some of the way: all of them together are no faster)
                let by = v3_scale(way, min_f32(deep, max_f32(went + came + PARTS * h, 0.0)));
                let share = if of.2 < 0.0 { 1.0 / (1.0 + EDGE) } else { 1.0 };
                for c in [Some(of.0), (of.2 > 0.0).then_some(of.1)].into_iter().flatten() {
                    for (j, part) in [(j - 1, above), (j, s)] {
                        if part > 0.0 {
                            x[c][j] = v3_add(x[c][j], v3_scale(by, share * part / all));
                            hit[c][j] = Some((way, went / h));
                        }
                    }
                }
            }
        }
    }
}

/// Nothing of it is under the ground but what the animation has there.
fn ground(x: &mut Joints, on: &Hung) {
    for c in 0..CHAINS {
        for j in 1..JOINTS {
            let low = min_f32(on.ground + HEM, v3_dot(on.joints[c][j], on.up));
            let is = v3_dot(x[c][j], on.up);
            if is < low {
                x[c][j] = v3_add(x[c][j], v3_scale(on.up, low - is));
            }
        }
    }
}

#[cfg(test)]
pub(crate) mod tests;
