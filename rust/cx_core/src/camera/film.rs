//! Photo mode's camera and picture as keys on the timeline (`crate::alloy::sky::timeline`): where the camera flies
//! between them, what it looks at, how it shakes, and the picture's own values (focus, blur, the look's strength, bars,
//! fade). Also how flying by hand glides. Pure: no clock, no engine, nothing allocated while it is read.
//!
//! The path runs through every key on one curve, bending round the keys as a flown camera does. A Smooth key takes the
//! curve at the pace its keys' times give; a Linear or Curve key goes by distance along it, so Linear is one speed and a
//! curve of the player's own shapes the pace, never the path. Two keys at one place are a stand: nothing drifts.

use crate::alloy::sky::timeline::{Ease, Key, Same, Span, Track, short_way};
use crate::camera::solve::{facing_yaw, smooth_damp, wrap_deg};
use crate::math::scalar::{acos_f32, exp_f32, sin_f32, sqrt_f32};

/// Keys nearer than this (metres) are one place.
const SAME_PLACE: f32 = 1e-3;
/// How many pieces the distance along the path between two keys is measured in.
const PIECES: usize = 24;
/// The point of the character a camera that faces them looks at, above their feet (metres).
pub const EYES: f32 = 1.4;
const DEG: f32 = core::f32::consts::PI / 180.0;

/// The camera at one key.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct CamState {
    pub pos: [f32; 3],
    /// Where the character stood when the key was set: a path that follows them keeps its places from there.
    pub from: [f32; 3],
    /// Degrees; a pitch of 90 looks at the horizon, 0 straight down.
    pub yaw: f32,
    pub pitch: f32,
    pub roll: f32,
    /// The vertical field of view, in degrees.
    pub fov: f32,
    /// How much a hand holds it: 0 a tripod, 1 a run.
    pub shake: f32,
}

impl Same for CamState {
    const OVERSHOOTS: bool = true;

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn same(&self, o: &Self) -> bool {
        CamState { from: o.from, ..*self } == *o
    }
}

/// The picture's slots, in the panel's order.
pub const PIC_FOCUS: usize = 0;
pub const PIC_RANGE: usize = 1;
pub const PIC_BLUR: usize = 2;
pub const PIC_LOOK: usize = 3;
pub const PIC_BARS: usize = 4;
pub const PIC_FADE: usize = 5;
pub const PIC_SLOTS: usize = 6;

/// Each slot's range and what it is until the player moves it. Blur 0 leaves depth of field to the player's settings;
/// the look is a share of its strength; bars at 1 are 2.39:1.
pub const PIC_LIMITS: [(f32, f32, f32); PIC_SLOTS] =
    [(0.5, 45.0, 6.0), (0.0, 30.0, 3.0), (0.0, 5.0, 0.0), (0.0, 1.0, 1.0), (0.0, 1.0, 0.0), (0.0, 1.0, 0.0)];

/// The picture at one key: every slot's value.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct PicState(pub [f32; PIC_SLOTS]);

impl Default for PicState {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn default() -> Self {
        Self(PIC_LIMITS.map(|(_, _, d)| d))
    }
}

impl Same for PicState {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn same(&self, o: &Self) -> bool {
        self == o
    }
}

impl PicState {
    /// Slot `i` moved to `v`, inside its range; false for a slot there is not or a value that is no number.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn set(&mut self, i: usize, v: f32) -> bool {
        let (Some(slot), Some((lo, hi, _))) = (self.0.get_mut(i), PIC_LIMITS.get(i)) else { return false };
        if !v.is_finite() {
            return false;
        }
        *slot = v.clamp(*lo, *hi);
        true
    }
}

/// The picture at `t` seconds; `None` with no keys.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn pic_at(track: &Track<PicState>, t: f64, ring: Option<f64>) -> Option<PicState> {
    let sp = track.span(t, ring)?;
    let mut out = sp.a.state;
    for (i, v) in out.0.iter_mut().enumerate() {
        *v = sp.number(|s| s.0[i] as f64) as f32;
    }
    Some(out)
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

/// `a + b * k`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn mad(a: [f32; 3], b: [f32; 3], k: f32) -> [f32; 3] {
    [a[0] + b[0] * k, a[1] + b[1] * k, a[2] + b[2] * k]
}

/// How far `a` is from `b`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    len(sub(a, b))
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn len(a: [f32; 3]) -> f32 {
    sqrt_f32(a[0] * a[0] + a[1] * a[1] + a[2] * a[2])
}

/// The curve between two keys: both places, and how the path runs through each, over the whole way.
struct Leg {
    a: [f32; 3],
    b: [f32; 3],
    ta: [f32; 3],
    tb: [f32; 3],
}

impl Leg {
    /// The leg `sp` is on. `place`: where a key stands, by the world or by the character.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn of(sp: &Span<'_, CamState>, place: impl Fn(&CamState) -> [f32; 3]) -> Self {
        let (a, b, secs) = (place(&sp.a.state), place(&sp.b.state), sp.secs as f32);
        let d = sub(b, a);
        // at the path's own ends a Smooth key starts from (and comes to) a stand; by distance the ends run straight on
        let end = if sp.a.ease == Ease::Smooth { [0.0; 3] } else { d };
        let through = |beside: Option<([f32; 3], f64)>| {
            let Some((e, h)) = beside else { return end };
            if len(e) < SAME_PLACE || len(d) < SAME_PLACE {
                return [0.0; 3];
            }
            // the speed at the key of the parabola through it and the keys either side
            let h = h as f32;
            let k = secs / (h + secs);
            mad([d[0] * h / (h + secs), d[1] * h / (h + secs), d[2] * h / (h + secs)], e, k * secs / h)
        };
        let beside = |k: &Option<(&Key<CamState>, f64)>, from: bool| {
            k.map(|(k, h)| (if from { sub(a, place(&k.state)) } else { sub(place(&k.state), b) }, h))
        };
        Self { a, b, ta: through(beside(&sp.before, true)), tb: through(beside(&sp.after, false)) }
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn at(&self, u: f32) -> [f32; 3] {
        let v = 1.0 - u;
        let (hb, ha) = (u * u * (3.0 - 2.0 * u), v * v * (1.0 + 2.0 * u));
        let p = mad([self.a[0] * ha, self.a[1] * ha, self.a[2] * ha], self.b, hb);
        mad(mad(p, self.ta, u * v * v), self.tb, -u * u * v)
    }

    /// The distance walked at each of [`PIECES`] steps.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn walked(&self) -> [f32; PIECES + 1] {
        let mut out = [0.0; PIECES + 1];
        let mut last = self.a;
        for i in 1..=PIECES {
            let p = self.at(i as f32 / PIECES as f32);
            out[i] = out[i - 1] + len(sub(p, last));
            last = p;
        }
        out
    }

    /// The place `way` of the distance along; past an end it runs straight on.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn along(&self, way: f32) -> [f32; 3] {
        let walked = self.walked();
        let total = walked[PIECES];
        if total < SAME_PLACE {
            return self.a;
        }
        if way < 0.0 {
            return mad(self.a, sub(self.at(1.0 / PIECES as f32), self.a), way * total / walked[1].max(SAME_PLACE));
        }
        if way > 1.0 {
            let (before, step) = (self.at(1.0 - 1.0 / PIECES as f32), total - walked[PIECES - 1]);
            return mad(self.b, sub(self.b, before), (way - 1.0) * total / step.max(SAME_PLACE));
        }
        let want = way * total;
        let i = walked.partition_point(|w| *w < want).clamp(1, PIECES);
        let step = walked[i] - walked[i - 1];
        let f = if step > 0.0 { (want - walked[i - 1]) / step } else { 0.0 };
        self.at((i as f32 - 1.0 + f) / PIECES as f32)
    }
}

/// Where a path is flown now: whether it moves with the character and whether it keeps facing them.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct Flown {
    /// The keys keep their places from where the character stands now, not in the world.
    pub follow: bool,
    /// The camera faces the character, whatever way the keys look.
    pub face: bool,
    /// Where the character stands.
    pub anchor: [f32; 3],
}

impl Flown {
    /// `s` as it is flown: a followed key's place in the world now, and the look a faced character takes.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn take(&self, s: &CamState) -> CamState {
        let mut out = *s;
        if self.follow {
            out.pos = mad(sub(s.pos, s.from), self.anchor, 1.0);
            out.from = self.anchor;
        }
        self.look(out)
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn look(&self, mut s: CamState) -> CamState {
        if self.face {
            let eyes = [self.anchor[0], self.anchor[1], self.anchor[2] + EYES];
            if let Some((yaw, pitch)) = look_at(s.pos, eyes) {
                (s.yaw, s.pitch) = (yaw, pitch);
            }
        }
        s
    }
}

/// The yaw and pitch that look from `eye` at `target`; `None` from the target itself.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn look_at(eye: [f32; 3], target: [f32; 3]) -> Option<(f32, f32)> {
    let d = sub(target, eye);
    let l = len(d);
    (l > SAME_PLACE).then(|| (facing_yaw(d[0], d[1]), acos_f32(-d[2] / l) / DEG))
}

/// The camera at `t` seconds of the path; `None` with no keys.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn cam_at(track: &Track<CamState>, t: f64, ring: Option<f64>, how: &Flown) -> Option<CamState> {
    let sp = track.span(t, ring)?;
    let a = sp.a.state;
    if sp.secs <= 0.0 {
        return Some(how.take(&a));
    }
    let leg = Leg::of(&sp, |s| if how.follow { sub(s.pos, s.from) } else { s.pos });
    let pos = if sp.a.ease == Ease::Smooth { leg.at(sp.u as f32) } else { leg.along(sp.way as f32) };
    let turn = |f: fn(&CamState) -> f32| wrap_deg(f(&a) + sp.turned(|s| f(s) as f64, short_way) as f32);
    let out = CamState {
        pos: if how.follow { mad(pos, how.anchor, 1.0) } else { pos },
        from: how.anchor,
        yaw: turn(|s| s.yaw),
        pitch: (sp.number(|s| s.pitch as f64) as f32).clamp(0.0, 180.0),
        roll: turn(|s| s.roll),
        fov: (sp.number(|s| s.fov as f64) as f32).clamp(1.0, 170.0),
        shake: (sp.number(|s| s.shake as f64) as f32).clamp(0.0, 1.0),
    };
    Some(how.look(out))
}

/// The path's length in metres from the first key to the last, and each key's distance along it into `at`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn path_length(track: &Track<CamState>, at: &mut [f32]) -> f32 {
    let keys = track.keys();
    let mut total = 0.0;
    for (i, k) in keys.iter().enumerate() {
        if let Some(slot) = at.get_mut(i) {
            *slot = total;
        }
        let Some(next) = keys.get(i + 1) else { break };
        // a hold cuts: nothing is flown there
        if let Some(sp) = track.span(0.5 * (k.time + next.time), None).filter(|sp| sp.secs > 0.0) {
            total += Leg::of(&sp, |s| s.pos).walked()[PIECES];
        }
    }
    total
}

/// A hand's shake `secs` into it, for `amount` 0..1: degrees of yaw, pitch and roll. Slow sway with a quicker tremor
/// on it, from sines whose periods share no beat, so it never seems to repeat.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn shake(secs: f64, amount: f32) -> [f32; 3] {
    if amount <= 0.0 {
        return [0.0; 3];
    }
    let wave = |hz: f64, phase: f64| sin_f32((((secs * hz + phase) % 1.0) * core::f64::consts::TAU) as f32);
    let one = |k: f64| {
        0.55 * wave(0.43 + 0.07 * k, 0.13 * k) + 0.3 * wave(1.13 - 0.11 * k, 0.37 * k) + 0.15 * wave(3.71 + 0.53 * k, 0.71 * k)
    };
    [one(1.0) * 1.6 * amount, one(2.0) * 1.3 * amount, one(3.0) * 0.9 * amount]
}

/// Flying by hand with weight: speed builds and fades, and the look comes after the mouse.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct Glide {
    vel: [f32; 3],
    /// How far the look still is behind where it is wanted (yaw, pitch), and how fast it closes.
    behind: [f32; 2],
    closing: [f32; 2],
    last: Option<[f32; 2]>,
}

impl Glide {
    pub const fn new() -> Self {
        Self { vel: [0.0; 3], behind: [0.0; 2], closing: [0.0; 2], last: None }
    }

    /// The move this frame of `dt` seconds for a wanted velocity; `secs` is about how long it takes to get there, 0 at
    /// once.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn fly(&mut self, want: [f32; 3], secs: f32, dt: f32) -> [f32; 3] {
        let k = if secs > 0.0 { 1.0 - exp_f32(-3.0 * dt / secs) } else { 1.0 };
        for (v, w) in self.vel.iter_mut().zip(want) {
            *v += (w - *v) * k;
            // a glide that is over is over: it does not creep on, holding a path off the camera
            if w == 0.0 && *v < 1e-3 && *v > -1e-3 {
                *v = 0.0;
            }
        }
        [self.vel[0] * dt, self.vel[1] * dt, self.vel[2] * dt]
    }

    /// The yaw and pitch to show for the wanted ones.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn look(&mut self, yaw: f32, pitch: f32, secs: f32, dt: f32) -> (f32, f32) {
        let was = self.last.replace([yaw, pitch]).unwrap_or([yaw, pitch]);
        if secs <= 0.0 {
            (self.behind, self.closing) = ([0.0; 2], [0.0; 2]);
            return (yaw, pitch);
        }
        self.behind[0] -= wrap_deg(yaw - was[0]);
        self.behind[1] -= pitch - was[1];
        for (b, v) in self.behind.iter_mut().zip(self.closing.iter_mut()) {
            *b = smooth_damp(*b, 0.0, v, 0.5 * secs, dt);
        }
        (wrap_deg(yaw + self.behind[0]), pitch + self.behind[1])
    }

    /// At rest where it is: the camera was put somewhere.
    pub fn stop(&mut self) {
        *self = Self::new();
    }
}

#[cfg(test)]
#[path = "film_tests.rs"]
mod tests;
