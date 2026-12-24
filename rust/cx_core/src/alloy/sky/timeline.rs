//! Photo mode's sky animation as data: keys in time, each a whole sky the Sky tab can set, and the one sky they make at
//! any moment. Pure: no clock, no engine, nothing allocated while it is read.
//!
//! Between two keys numbers and colours run along a curve that passes through every key without stopping there and
//! never overshoots one (Fritsch and Carlson's monotone cubic), so a value nobody varies stays exactly what it is and
//! nothing leaves the range its keys are in. Named values and arrays switch half way. A feature only one of the two
//! keys has keeps that key's values and fades by its amount alone. Bearings go the short way round, heights straight
//! up or down; the hour and the moon's phase only ever run forward. A looping timeline is a ring: past its last key it
//! goes on to its first, so a day that ends where it began has no seam.
//!
//! [`Track`] knows only keys, times and easings: the camera and the picture (`crate::camera::film`) have tracks of
//! their own beside the sky's, on one [`Timeline`]. A key may also carry a curve of the player's own ([`Ease::Curve`]):
//! how far along the way to the next key each moment is.

use alloc::string::String;
use alloc::vec::Vec;

use super::{Blend, FIELDS, Field, Group, SKY_FLOATS, off};
use crate::alloy::pass::env::types::pow_f32;
use crate::alloy::pass::grade::mix::Look;
use crate::camera::film::{CamState, PicState};

/// The most keys a track holds.
pub const KEYS_MAX: usize = 64;
/// Keys closer than this (seconds) are one moment: a cut, not a move.
const SAME_TIME: f64 = 1e-4;
/// The display gamma colours blend decoded at, as the engine's own profile blend does.
const GAMMA: f32 = 2.2;

/// How a key goes on to the next.
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
#[repr(u8)]
pub enum Ease {
    /// Through the keys on one curve.
    #[default]
    Smooth = 0,
    /// At one speed.
    Linear = 1,
    /// Stand still, then cut.
    Hold = 2,
    /// Along the key's own [`Curve`].
    Curve = 3,
}

/// The two handles (x1, y1, x2, y2) of a cubic Bezier from (0, 0) to (1, 1): time along x, the way to the next key
/// along y. The xs lie in 0..1, so every moment has one place; the ys may pass the ends, which overshoots.
pub type Curve = [f32; 4];

/// The curve a key has until the player shapes it: slow away, slow in.
pub const CURVE_EASY: Curve = [0.42, 0.0, 0.58, 1.0];
/// How far past the ends a handle may pull.
pub const CURVE_LO: f32 = -1.0;
pub const CURVE_HI: f32 = 2.0;

/// `c` with its handles where a curve can have them; [`CURVE_EASY`] when one is not a number.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn curve_of(c: Curve) -> Curve {
    if c.iter().any(|v| !v.is_finite()) {
        return CURVE_EASY;
    }
    [c[0].clamp(0.0, 1.0), c[1].clamp(CURVE_LO, CURVE_HI), c[2].clamp(0.0, 1.0), c[3].clamp(CURVE_LO, CURVE_HI)]
}

/// How far along curve `c` is at `u` of its time.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn curve_at(c: &Curve, u: f64) -> f64 {
    if u <= 0.0 {
        return 0.0;
    }
    if u >= 1.0 {
        return 1.0;
    }
    let along = |p1: f32, p2: f32, t: f64| {
        let v = 1.0 - t;
        3.0 * v * v * t * p1 as f64 + 3.0 * v * t * t * p2 as f64 + t * t * t
    };
    // x only ever rises with t, so halving always closes in; 40 halvings are past f32's last bit
    let (mut lo, mut hi) = (0.0f64, 1.0f64);
    for _ in 0..40 {
        let mid = 0.5 * (lo + hi);
        if along(c[0], c[2], mid) < u {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    along(c[1], c[3], 0.5 * (lo + hi))
}

impl Ease {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn of(code: u32) -> Self {
        match code {
            1 => Ease::Linear,
            2 => Ease::Hold,
            3 => Ease::Curve,
            _ => Ease::Smooth,
        }
    }
}

/// What a track needs of its states: whether two are the same moment, so a loop whose ends match runs through its seam.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub trait Same {
    /// A curve may carry it past a key and back. A sky's values stop at the key's: past it some have no meaning.
    const OVERSHOOTS: bool = false;
    fn same(&self, other: &Self) -> bool;
}

/// A state at a time, and how it goes on.
#[derive(Clone, Debug)]
pub struct Key<S> {
    /// Its name for as long as it exists: an index moves when keys do.
    pub id: u32,
    pub time: f64,
    pub ease: Ease,
    /// [`Ease::Curve`]'s handles; kept while another easing is picked.
    pub curve: Curve,
    pub state: S,
}

/// Keys in time order; of two at one time the one put there last is the later.
#[derive(Clone, Debug)]
pub struct Track<S> {
    keys: Vec<Key<S>>,
    next: u32,
}

impl<S> Default for Track<S> {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn default() -> Self {
        Self { keys: Vec::new(), next: 1 }
    }
}

/// Where a moment falls: `u` of the way from key `a` to key `b`, `secs` apart, with the keys either side of them that
/// the curve passes through (each with its distance in seconds). `a` alone (`secs` 0) outside the keys.
pub struct Span<'a, S> {
    pub before: Option<(&'a Key<S>, f64)>,
    pub a: &'a Key<S>,
    pub b: &'a Key<S>,
    pub after: Option<(&'a Key<S>, f64)>,
    pub secs: f64,
    pub u: f64,
    /// How far on the way that is: `u`, but along [`Ease::Curve`] what the curve says.
    pub way: f64,
    /// `a`'s index.
    pub at: usize,
}

impl<S: Same> Track<S> {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn keys(&self) -> &[Key<S>] {
        &self.keys
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn get_mut(&mut self, i: usize) -> Option<&mut Key<S>> {
        self.keys.get_mut(i)
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn index_of(&self, id: u32) -> Option<usize> {
        self.keys.iter().position(|k| k.id == id)
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn put(&mut self, k: Key<S>) {
        let i = self.keys.partition_point(|o| o.time <= k.time);
        self.keys.insert(i, k);
    }

    /// A new key; its id, or `None` when the track is full or the time is not a number.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn insert(&mut self, time: f64, ease: Ease, state: S) -> Option<u32> {
        self.insert_curved(time, ease, CURVE_EASY, state)
    }

    /// As [`Self::insert`], with the key's curve.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn insert_curved(&mut self, time: f64, ease: Ease, curve: Curve, state: S) -> Option<u32> {
        if self.keys.len() >= KEYS_MAX || !time.is_finite() {
            return None;
        }
        let id = self.next;
        self.next = self.next.wrapping_add(1).max(1);
        self.put(Key { id, time: time.max(0.0), ease, curve: curve_of(curve), state });
        Some(id)
    }

    /// Key `id` at another time.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn move_to(&mut self, id: u32, time: f64) -> bool {
        let Some(i) = self.index_of(id) else { return false };
        if !time.is_finite() {
            return false;
        }
        let mut k = self.keys.remove(i);
        k.time = time.max(0.0);
        self.put(k);
        true
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn remove(&mut self, id: u32) -> bool {
        let Some(i) = self.index_of(id) else { return false };
        self.keys.remove(i);
        true
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn clear(&mut self) {
        self.keys.clear();
    }

    /// The last key's time.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn end(&self) -> f64 {
        self.keys.last().map_or(0.0, |k| k.time)
    }

    /// The key next to `i` in time (`forward` or back) and how far off it is; round the ring when there is one.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn beside(&self, i: usize, forward: bool, ring: Option<f64>) -> Option<(usize, f64)> {
        let (n, t) = (self.keys.len(), self.keys[i].time);
        if n < 2 {
            return None;
        }
        if forward {
            if i + 1 < n {
                return Some((i + 1, self.keys[i + 1].time - t));
            }
            return ring.map(|len| (0, self.keys[0].time + len - t));
        }
        if i > 0 {
            return Some((i - 1, t - self.keys[i - 1].time));
        }
        ring.map(|len| (n - 1, t + len - self.keys[n - 1].time))
    }

    /// The key the curve comes from (or goes on to) beyond `i`: none past a hold, a cut or the end. Two keys of the
    /// same state at one moment (a loop closed by hand) are one key, so the curve goes on through them.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn beyond(&self, i: usize, forward: bool, ring: Option<f64>) -> Option<(&Key<S>, f64)> {
        let mut at = i;
        for _ in 0..self.keys.len() {
            let (j, secs) = self.beside(at, forward, ring)?;
            if self.keys[if forward { at } else { j }].ease == Ease::Hold {
                return None;
            }
            if secs > SAME_TIME {
                return Some((&self.keys[j], secs));
            }
            if !self.keys[j].state.same(&self.keys[at].state) {
                return None;
            }
            at = j;
        }
        None
    }

    /// The span moment `t` falls in; `ring` is a looping timeline's length. `None` with no keys.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn span(&self, t: f64, ring: Option<f64>) -> Option<Span<'_, S>> {
        let n = self.keys.len();
        if n == 0 {
            return None;
        }
        let after = self.keys.partition_point(|k| k.time <= t);
        let still = |i: usize| Span { before: None, a: &self.keys[i], b: &self.keys[i], after: None, secs: 0.0, u: 0.0, way: 0.0, at: i };
        let (i, from) = match (after, ring) {
            (0, Some(len)) if n > 1 => (n - 1, self.keys[n - 1].time - len),
            (0, _) => return Some(still(0)),
            (_, None) if after == n => return Some(still(n - 1)),
            _ => (after - 1, self.keys[after - 1].time),
        };
        let Some((j, secs)) = self.beside(i, true, ring) else { return Some(still(i)) };
        if secs <= SAME_TIME || self.keys[i].ease == Ease::Hold {
            return Some(still(i));
        }
        let u = ((t - from) / secs).clamp(0.0, 1.0);
        let way = match self.keys[i].ease {
            Ease::Curve => curve_at(&self.keys[i].curve, u),
            _ => u,
        };
        Some(Span {
            before: self.beyond(i, false, ring),
            a: &self.keys[i],
            b: &self.keys[j],
            after: self.beyond(j, true, ring),
            secs,
            u,
            way: if S::OVERSHOOTS { way } else { way.clamp(0.0, 1.0) },
            at: i,
        })
    }
}

/// The slope at a key between a change of `d0` over `h0` seconds and one of `d1` over `h1`: 0 where the value turns
/// round, else the weighted harmonic mean, which never carries the curve past a key.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn slope(d0: f64, h0: f64, d1: f64, h1: f64) -> f64 {
    let (s0, s1) = (d0 / h0, d1 / h1);
    if !(s0 * s1 > 0.0) {
        return 0.0;
    }
    let (w0, w1) = (2.0 * h1 + h0, h1 + 2.0 * h0);
    (w0 + w1) / (w0 / s0 + w1 / s1)
}

impl<S> Span<'_, S> {
    /// How far a value that changes by `d` from `a` to `b` has come, given how it changed on the way to `a` (`d0`) and
    /// goes on after `b` (`d2`). Exactly 0 when it does not change.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn come(&self, d0: Option<f64>, d: f64, d2: Option<f64>) -> f64 {
        if d == 0.0 || self.secs <= 0.0 {
            return 0.0;
        }
        let u = self.u;
        if matches!(self.a.ease, Ease::Linear | Ease::Curve) {
            return d * self.way;
        }
        let m0 = match (d0, &self.before) {
            (Some(d0), Some((_, h0))) => slope(d0, *h0, d, self.secs),
            _ => 0.0,
        };
        let m1 = match (d2, &self.after) {
            (Some(d2), Some((_, h2))) => slope(d, self.secs, d2, *h2),
            _ => 0.0,
        };
        let v = 1.0 - u;
        u * v * v * self.secs * m0 + u * u * (3.0 - 2.0 * u) * d - u * u * v * self.secs * m1
    }

    /// How far along the way to `b` it is, 0 to 1, resting at each key: for what goes from one key to the next as a whole.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn part(&self) -> f64 {
        self.come(None, 1.0, None)
    }

    /// The value `f` gives each key, at this moment.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn number(&self, f: impl Fn(&S) -> f64) -> f64 {
        let (a, b) = (f(&self.a.state), f(&self.b.state));
        let (d0, d2) = (self.before.as_ref().map(|(k, _)| a - f(&k.state)), self.after.as_ref().map(|(k, _)| f(&k.state) - b));
        a + self.come(d0, b - a, d2)
    }

    /// As [`Self::number`] for a value on a circle, `diff` saying how one goes to another; what it has come from `a`.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn turned(&self, f: impl Fn(&S) -> f64, diff: impl Fn(f64, f64) -> f64) -> f64 {
        let (a, b) = (f(&self.a.state), f(&self.b.state));
        let d0 = self.before.as_ref().map(|(k, _)| diff(f(&k.state), a));
        let d2 = self.after.as_ref().map(|(k, _)| diff(b, f(&k.state)));
        self.come(d0, diff(a, b), d2)
    }

    /// The nearer key's state: what cannot blend switches half way.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn nearer(&self) -> &S {
        if self.way < 0.5 { &self.a.state } else { &self.b.state }
    }
}

/// `x` in `[0, period)`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub(super) fn wrap(x: f64, period: f64) -> f64 {
    let r = x % period;
    if r < 0.0 { r + period } else { r }
}

/// Degrees from bearing `a` to `b` the short way round, -180 up to 180.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn short_way(a: f64, b: f64) -> f64 {
    let d = wrap(b - a, 360.0);
    if d > 180.0 { d - 360.0 } else { d }
}

/// The whole sky at one key: everything the Sky tab sets.
#[derive(Clone, Debug, PartialEq)]
pub struct SkyState {
    /// The look the values were made over (`None`: the server's sky). Only the panel reads it: the values are whole.
    pub base: Option<String>,
    /// Every profile value as it draws, block-shaped ([`SKY_FLOATS`]).
    pub vals: Vec<f32>,
    /// The sun, moon and stars stand where they were put, not where the hour has them.
    pub place: bool,
    pub hour: f32,
    /// Whole days that pass, besides the hours, on the way to the next key.
    pub days: u32,
    /// Azimuth and elevation in degrees: by the hour, where the hour has them.
    pub sun: [f32; 2],
    pub moon: [f32; 2],
    /// The star field's turn in degrees.
    pub stars: f32,
    pub phase: f32,
    pub moon_on: bool,
    pub tears_on: bool,
    pub seed: f32,
    pub cover: f32,
    pub storm: f32,
    pub tint: [f32; 3],
}

impl Default for SkyState {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn default() -> Self {
        Self {
            base: None,
            vals: Vec::new(),
            place: false,
            hour: 12.0,
            days: 0,
            sun: [180.0, 60.0],
            moon: [0.0, 0.0],
            stars: 0.0,
            phase: 0.5,
            moon_on: true,
            tears_on: true,
            seed: 0.0,
            cover: 0.0,
            storm: 0.0,
            tint: [1.0; 3],
        }
    }
}

impl Same for SkyState {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn same(&self, o: &Self) -> bool {
        self.vals == o.vals
            && self.place == o.place
            && wrap(self.hour as f64, 24.0) == wrap(o.hour as f64, 24.0)
            && (!self.place || (self.sun == o.sun && self.moon == o.moon && self.stars == o.stars))
            && (self.phase, self.moon_on, self.tears_on, self.seed) == (o.phase, o.moon_on, o.tears_on, o.seed)
            && (self.cover, self.storm, self.tint) == (o.cover, o.storm, o.tint)
    }
}

impl SkyState {
    /// Take `o`'s values into this one's own memory; the look's name too, which is only another allocation when it is
    /// longer than any before it.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn copy(&mut self, o: &SkyState) {
        self.set_base(&o.base);
        self.copy_values(o);
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn copy_values(&mut self, o: &SkyState) {
        self.vals.clear();
        self.vals.extend_from_slice(&o.vals);
        (self.place, self.hour, self.days) = (o.place, o.hour, o.days);
        (self.sun, self.moon, self.stars) = (o.sun, o.moon, o.stars);
        (self.phase, self.moon_on, self.tears_on, self.seed) = (o.phase, o.moon_on, o.tears_on, o.seed);
        (self.cover, self.storm, self.tint) = (o.cover, o.storm, o.tint);
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn set_base(&mut self, base: &Option<String>) {
        match (&mut self.base, base) {
            (Some(a), Some(b)) => {
                a.clear();
                a.push_str(b);
            }
            (a, b) => *a = b.clone(),
        }
    }

    /// Value `i` as it shows: a moon or Tears switched off are at nothing, and so is her light on the air.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn shown(&self, i: usize) -> f64 {
        let on = match i {
            off::MOONDISC | off::SKY_MOON_ILLUM => self.moon_on,
            off::TEARS => self.tears_on,
            _ => true,
        };
        if on { self.vals[i] as f64 } else { 0.0 }
    }

    /// Whether the feature with amount `i` shows at all.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn has(&self, i: usize) -> bool {
        self.shown(i) > 0.0
    }

    /// Game hours from this key to the next, always forward.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn hours_to(&self, next: &SkyState) -> f64 {
        wrap(next.hour as f64 - self.hour as f64, 24.0) + 24.0 * self.days as f64
    }
}

/// Values the schema blends that a timeline switches half way instead. They say how large a drifting pattern is, or how
/// fast a pattern turns that the shaders round to whole turns a day: easing one would sweep the pattern past by as much
/// as the sky's clock has run, hours of it. The clouds' own averaging softens the switch of the first two.
const WHOLE: [usize; 6] = [
    off::CLOUD_DETAIL_KM,
    off::VEINS_SCALE,
    off::AURORA_SPEED,
    off::NEBULA_DRIFT,
    off::ECLIPSE_SHIMMER,
    off::PLANETS_SPIN,
];

/// The amount that fades field `f`: its layer's switch or its feature's strength. `None` for what is always there.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub(super) fn amount(f: &Field) -> Option<usize> {
    Some(match f.group {
        Group::State | Group::Global | Group::Atmosphere | Group::Optics => return None,
        Group::Nebulae | Group::Suns | Group::Moons | Group::Planets | Group::Strays => return f.amount,
        Group::Clouds => off::CLOUDS,
        Group::Sun => off::SUNDISC,
        Group::Moon => off::MOONDISC,
        Group::Stars => off::STARS,
        Group::Horizon => off::BORDERTEXTURE,
        Group::Veins => off::VEINS,
        Group::Tears => off::TEARS,
        Group::Motes => off::MOTES,
        Group::Nebula => off::NEBULA,
        Group::Aurora => off::AURORA,
        Group::Eclipse => off::ECLIPSE,
        Group::Fogbank => off::FOGBANK,
        Group::Shafts => off::SHAFTS,
        Group::Lightning => off::LIGHTNING,
    })
}

/// `sign(c) * |c|^e`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn gamma(c: f64, e: f32) -> f64 {
    let m = pow_f32(if c < 0.0 { -c } else { c } as f32, e) as f64;
    if c < 0.0 { -m } else { m }
}

/// The sky at one moment.
#[derive(Clone, Debug, Default)]
pub struct SkyNow {
    pub state: SkyState,
    /// The game hour counted on from the first key's, so days that pass count past 24.
    pub hours: f64,
}

/// Photo mode's timeline: a track each for the sky, the camera, the picture and its color grading, and how long they run.
#[derive(Clone, Debug, Default)]
pub struct Timeline {
    pub sky: Track<SkyState>,
    pub cam: Track<CamState>,
    pub pic: Track<PicState>,
    pub look: Track<Look>,
    /// Seconds from start to end at speed 1.
    pub length: f64,
}

impl Timeline {
    /// The last key's time, whichever track it is on.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn end(&self) -> f64 {
        self.sky.end().max(self.cam.end()).max(self.pic.end()).max(self.look.end())
    }

    /// No track has a key.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn is_empty(&self) -> bool {
        self.sky.keys().is_empty()
            && self.cam.keys().is_empty()
            && self.pic.keys().is_empty()
            && self.look.keys().is_empty()
    }

    /// The game hour at key `i`, counted on from the first key's.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn hours_at(&self, i: usize) -> f64 {
        let k = self.sky.keys();
        let first = k.first().map_or(0.0, |k| k.state.hour as f64);
        k.windows(2).take(i).fold(first, |h, w| h + w[0].state.hours_to(&w[1].state))
    }

    /// The sky at `t` seconds into `out`; `round`: the timeline loops. False with no keys. Allocates nothing once
    /// `out` has held a sky (but for a look's name longer than any before it).
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn at(&self, t: f64, round: bool, out: &mut SkyNow) -> bool {
        let Some(sp) = self.sky.span(t, round.then_some(self.length)) else { return false };
        let (a, b) = (&sp.a.state, &sp.b.state);
        out.state.copy_values(a);
        out.state.set_base(&sp.nearer().base);
        out.hours = self.hours_at(sp.at);
        if sp.secs <= 0.0 || sp.u <= 0.0 {
            return true;
        }
        let o = &mut out.state;
        for f in FIELDS.iter().filter(|f| f.group != Group::State) {
            field(&sp, f, &mut o.vals);
        }
        // the hour: forward, from key to key; a body placed by hand at either end goes from place to place
        let by_hour = !a.place && !b.place;
        let hours = |x: &SkyState, y: &SkyState| (!x.place && !y.place).then(|| x.hours_to(y));
        let d0 = sp.before.as_ref().and_then(|(k, _)| hours(&k.state, a));
        let d2 = sp.after.as_ref().and_then(|(k, _)| hours(b, &k.state));
        out.hours += sp.come(d0, a.hours_to(b), d2);
        o.hour = wrap(out.hours, 24.0) as f32;
        o.place = !by_hour;
        o.days = 0;
        if o.place {
            let turn = |f: fn(&SkyState) -> f32| {
                wrap(f(a) as f64 + sp.turned(|s| f(s) as f64, short_way), 360.0) as f32
            };
            o.sun = [turn(|s| s.sun[0]), sp.number(|s| s.sun[1] as f64) as f32];
            o.moon = [turn(|s| s.moon[0]), sp.number(|s| s.moon[1] as f64) as f32];
            o.stars = turn(|s| s.stars);
        }
        // her phase wanes and waxes on, never back; a key with no moon has no phase of its own
        o.phase = match (a.moon_on, b.moon_on) {
            (true, false) => a.phase,
            (false, true) => b.phase,
            _ => {
                let p = a.phase as f64 + sp.turned(|s| s.phase as f64, |x, y| wrap(y - x, 1.0));
                (if p > 1.0 { wrap(p, 1.0) } else { p }) as f32
            }
        };
        o.moon_on = a.moon_on || b.moon_on;
        o.tears_on = a.tears_on || b.tears_on;
        o.seed = match (a.tears_on, b.tears_on) {
            (true, false) => a.seed,
            (false, true) => b.seed,
            _ => sp.nearer().seed,
        };
        o.cover = sp.number(|s| s.cover as f64) as f32;
        o.storm = sp.number(|s| s.storm as f64) as f32;
        for c in 0..3 {
            o.tint[c] = sp.number(|s| s.tint[c] as f64) as f32;
        }
        true
    }
}

/// One profile field at the span's moment, over `a`'s value already in `out` (block-shaped).
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn field(sp: &Span<'_, SkyState>, f: &Field, out: &mut [f32]) {
    let (a, b) = (&sp.a.state, &sp.b.state);
    debug_assert!(a.vals.len() == SKY_FLOATS && b.vals.len() == SKY_FLOATS);
    let r = f.offset..f.offset + f.width;
    let amt = amount(f).filter(|i| *i != f.offset);
    if let Some(i) = amt {
        match (a.has(i), b.has(i)) {
            // only the next key has it: its values from the start, unseen until the amount rises
            (false, true) => {
                out[r.clone()].copy_from_slice(&b.vals[r]);
                return;
            }
            (true, true) => {}
            _ => return,
        }
    }
    let switched = matches!(f.offset, off::MOONDISC | off::SKY_MOON_ILLUM) && a.moon_on != b.moon_on
        || f.offset == off::TEARS && a.tears_on != b.tears_on;
    if !switched && a.vals[r.clone()] == b.vals[r.clone()] {
        return;
    }
    if f.blend == Blend::Pick || WHOLE.contains(&f.offset) {
        out[r.clone()].copy_from_slice(&sp.nearer().vals[r]);
        return;
    }
    // a key without the feature has no say in how its values move
    let near = |k: &Option<(&Key<SkyState>, f64)>| k.is_some_and(|(k, _)| amt.is_none_or(|i| k.state.has(i)));
    let (has0, has2) = (near(&sp.before), near(&sp.after));
    let colour = f.blend == Blend::Colour;
    let first = f.offset;
    for i in r {
        let val = |s: &SkyState| if colour { gamma(s.shown(i), GAMMA) } else { s.shown(i) };
        let (va, vb) = (val(a), val(b));
        let d0 = if has0 { sp.before.as_ref().map(|(k, _)| va - val(&k.state)) } else { None };
        let d2 = if has2 { sp.after.as_ref().map(|(k, _)| val(&k.state) - vb) } else { None };
        if va == vb {
            continue;
        }
        if f.blend == Blend::Bearing && i == first {
            let lo = f.range.map_or(0.0, |(lo, _)| lo as f64);
            out[i] = (wrap(va + sp.turned(|s| s.shown(i), short_way) - lo, 360.0) + lo) as f32;
            continue;
        }
        let v = va + sp.come(d0, vb - va, d2);
        out[i] = if colour { gamma(v, 1.0 / GAMMA) } else { v } as f32;
    }
}

/// The most sky seconds [`SkyClock`] counts before it steps back by whole days: past it a frame would round away.
pub const CLOCK_MAX: f64 = 4.0 * 86_400.0;

/// The sky's own clock while photo mode runs it: SKY_TIME moved on by each frame's share at the speed of that frame,
/// so another speed never jumps it. It counts on through midnight, where the engine's own clock wraps and the clouds
/// (whose drift is not a daily cycle) would jump; the stars', the aurora's and the Tears' clocks fit whole cycles in a
/// day, so they read on past it as they do before it.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct SkyClock(f64);

impl SkyClock {
    /// Taken over from the engine's own at monotonic second `now`.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn from(now: f64) -> Self {
        SkyClock(wrap(if now.is_finite() { now } else { 0.0 }, 86_400.0))
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn seconds(&self) -> f64 {
        self.0
    }

    /// Move on by `dt` real seconds at `speed`; the sky seconds that passed.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn run(&mut self, dt: f64, speed: f64) -> f64 {
        let step = dt * speed;
        if !(step > 0.0) || !step.is_finite() {
            return 0.0;
        }
        self.0 += step;
        if self.0 >= CLOCK_MAX {
            self.0 = wrap(self.0, 86_400.0);
        }
        step
    }
}
