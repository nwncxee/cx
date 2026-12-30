//! **What the walk says**: a line for each emitter, by its model and by what became of it, that is met for the first time; the numbers of the first few
//! there are; and who hangs in no scene. C# writes the lines, for it has the names.

use alloc::vec;
use alloc::vec::Vec;

use super::vec3::{V3, len, sub};
use super::walk::Walk;
use super::world::{Pre, World, index};
use super::{Maths, mode};
use crate::alloy::db::emitter_models::ch;

/// What became of an emitter in a frame.
pub mod verdict {
    pub const HIDDEN: u8 = 0;
    pub const NOWHERE: u8 = 1;
    pub const ELSEWHERE: u8 = 2;
    pub const NO_DEF: u8 = 3;
    pub const CULLED: u8 = 4;
    pub const FADED: u8 = 5;
    pub const RATE0: u8 = 6;
    pub const EMPTY: u8 = 7;
    pub const LIVE: u8 = 8;
    pub const NO_TEXTURE: u8 = 9;
}

pub mod line {
    /// What became of it, by [`super::verdict`], with its numbers when it was looked at.
    pub const CENSUS: u8 = 0;
    /// All of its numbers.
    pub const WHOLE: u8 = 1;
    /// It hangs in no scene, or in another than [`super::Line::scene`].
    pub const SKIPPED: u8 = 2;
    /// It has something to draw, and no texture, [`super::Line::tex`], to draw it with.
    pub const PLAIN: u8 = 3;
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct Line {
    pub what: u8,
    pub verdict: u8,
    pub numbers: u8,
    pub faded: u8,
    pub looped: u8,
    pub chunk: u8,
    pub trail: u8,
    /// An animation drives it.
    pub driven: u8,
    pub in_view: u8,
    pub aims: u8,
    pub pad: [u8; 2],
    pub part: i32,
    pub obj: u32,
    pub scene: u32,
    pub tex: u32,
    pub mode: i32,
    pub kind: i32,
    pub rate: f32,
    pub life: f32,
    pub velocity: f32,
    pub size: f32,
    pub alpha_start: f32,
    pub alpha_end: f32,
    pub radius: f32,
    /// How far it is from the camera.
    pub away: f32,
    pub at: V3,
    pub target: V3,
}

/// A line that waits for those who are before it in the walk: they were not stepped yet, and speak first.
#[derive(Clone, Copy, Debug)]
pub(super) struct Held {
    /// How many are asked for before it.
    pub at: usize,
    pub line: Line,
    pub key: Key,
    pub counts: bool,
}

/// A model, a node of it, and a verdict.
type Key = (u32, i32, u8);

/// How many of a kind are told of.
const FIRST: u32 = 12;

/// The bits of an entry of [`Say::told`] that are verdicts.
const VERDICTS: u64 = 0xffff;

/// Which part it is that a row has now, and when it was marked last.
fn of_whom(w: &World, part: usize) -> [u64; 2] {
    [w.parts().marked_at(part) as u64, u64::from(w.parts().id_at(part)) << 32]
}

#[derive(Clone)]
pub struct Say {
    /// By part what was said of it, and of whom that was, in a line of the cache with it: see [`of_whom`].
    told: Vec<[u64; 2]>,
    /// Everything that was ever said.
    seen: Vec<Key>,
    /// How many of those in no scene of ours were told of when the scene was gone through.
    pub strays: u32,
    /// How many were told of whole, and how many bolts had a chance to be.
    whole: u32,
    bolts: u32,
    skipped: Vec<u32>,
    /// Models that were said something of, whose rows have to stay: a row that is given away would make a new one of the same model.
    pub named: Vec<u32>,
    /// Those that aim at something and were looked at to the last number.
    pub aimed: i32,
}

impl Say {
    /// The most lines there are of [`line::CENSUS`].
    pub const MOST: usize = 256;
    pub const STRAYS: u32 = 8;

    pub fn new(parts: usize) -> Self {
        Self { told: vec![[0; 2]; parts], seen: Vec::new(), strays: 0, whole: 0, bolts: 0, skipped: Vec::new(), named: Vec::new(), aimed: 0 }
    }

    /// The first few are told of whole again, or nobody is any more. What was said of models stays.
    pub fn tell_whole(&mut self, on: bool) {
        (self.whole, self.bolts) = if on { (0, 0) } else { (FIRST, FIRST) };
        self.skipped = vec![0; if on { 0 } else { FIRST as usize }];
    }

    /// Nothing was said of any model yet.
    pub fn unsay(&mut self) {
        self.seen.clear();
        for t in &mut self.told {
            t[1] &= !VERDICTS;
        }
        self.strays = 0;
    }

    pub fn forget(&mut self, part: usize) {
        if let Some(t) = self.told.get_mut(part) {
            t[1] &= !VERDICTS;
        }
    }

    /// Whether an emitter of `mode` is still told of whole, and none may sleep for that.
    pub fn wants(&self, mode: u8) -> bool {
        self.whole < FIRST || i32::from(mode) == mode::LIGHTNING && self.bolts < FIRST
    }

    /// Whether this one is. A bolt that comes when the first few are through has a turn of its own.
    pub fn dumps(&mut self, mode: i32) -> bool {
        if self.whole < FIRST {
            return true;
        }
        let bolt = mode == mode::LIGHTNING && self.bolts < FIRST;
        self.bolts += u32::from(bolt);
        bolt
    }

    /// Whether `verdict` was said of the part a row has now, or nothing is said any more.
    pub fn stamped(&self, w: &World, part: usize, verdict: u8) -> bool {
        !self.room() || self.said(w, part) & 1 << verdict != 0
    }

    /// Whether there may be another line of [`line::CENSUS`].
    pub fn room(&self) -> bool {
        self.seen.len() < Self::MOST
    }

    /// What was said of the part a row has now, as it is marked now: a bit for each verdict.
    fn said(&self, w: &World, part: usize) -> u64 {
        let [mark, of] = of_whom(w, part);
        self.told.get(part).map_or(0, |t| if t[0] == mark && t[1] & !VERDICTS == of { t[1] & VERDICTS } else { 0 })
    }

    /// Notes `verdict` for `part`. None when it was noted before, or somebody of its model had it.
    fn note(&mut self, w: &World, part: usize, verdict: u8) -> Option<Key> {
        if !self.room() || !w.parts().live_at(part) || part >= self.told.len() {
            return None;
        }
        let said = self.said(w, part);
        if said & 1 << verdict != 0 {
            return None;
        }
        let [mark, of] = of_whom(w, part);
        self.told[part] = [mark, of | said | 1 << verdict];
        let key = (w.part_model(part), w.part_node(part), verdict);
        (!self.seen.contains(&key)).then_some(key)
    }
}

impl Line {
    fn of(w: &World, part: usize, what: u8) -> Self {
        Self { what, part: part as i32, obj: w.part_obj(part), ..Self::default() }
    }

    /// The numbers of `p`.
    fn with(self, w: &World, p: &Pre) -> Self {
        Self {
            numbers: 1, faded: u8::from(w.faded(p.part)), looped: p.node.looped, chunk: p.node.chunk, trail: p.node.trail, driven: u8::from(p.block.is_some()), aims: u8::from(p.target != 0),
            mode: p.node.mode, kind: p.node.kind, rate: p.now(ch::BIRTH_RATE), life: p.now(ch::LIFE_EXP), velocity: p.now(ch::VELOCITY), size: p.now(ch::SIZE_START),
            alpha_start: p.now(ch::ALPHA_START), alpha_end: p.now(ch::ALPHA_END), radius: p.radius, at: p.pos,
            target: if p.target != 0 { w.obj_place(index(p.target)) } else { [0.0; 3] },
            ..self
        }
    }
}

impl Walk {
    fn waits(&self) -> bool {
        self.asks.len() > self.from
    }

    /// Says what became of `part`, once for each node of a model. `p` are its numbers, if it was looked at; `counts` when these are looked
    /// at for this alone.
    pub fn census(&mut self, w: &World, part: usize, verdict: u8, p: Option<&Pre>, counts: bool) -> bool {
        let Some(key) = self.say.note(w, part, verdict) else { return false };
        let line = Line { verdict, ..Line::of(w, part, line::CENSUS) };
        let held = Held { at: self.asks.len(), line: p.map_or(line, |p| line.with(w, p)), key, counts };
        if self.waits() {
            self.held.push(held);
            return true;
        }
        self.speak(&held, true)
    }

    /// A line is said now, unless one before it said the same. `room` is whether there was any for another when it was thought of.
    pub fn speak(&mut self, h: &Held, room: bool) -> bool {
        if h.line.what == line::CENSUS {
            if !room || self.say.seen.contains(&h.key) {
                return false;
            }
            self.say.seen.push(h.key);
            self.say.named.push(h.key.0);
            self.say.aimed += i32::from(h.counts && h.line.aims != 0);
        }
        self.lines.push(h.line);
        true
    }

    /// What follows of a step: nobody waits before it.
    pub fn census_after(&mut self, w: &World, part: usize, verdict: u8, p: impl FnOnce() -> Option<Line>) {
        if let Some(key) = self.say.note(w, part, verdict) {
            let line = p().unwrap_or_else(|| Line::of(w, part, line::CENSUS));
            self.speak(&Held { at: 0, line: Line { verdict, ..line }, key, counts: false }, true);
        }
    }

    /// The numbers emitter `part` of `obj` at `at` has after its step.
    pub fn numbers(w: &World, part: usize, obj: u32, at: V3) -> Option<Line> {
        let p = Pre { pos: at, ..w.glance(part, obj)? };
        Some(Line::of(w, part, line::CENSUS).with(w, &p))
    }

    /// Tells of `p` whole.
    pub fn say_whole<M: Maths>(&mut self, w: &World, p: &Pre, in_view: bool, eye: V3) {
        self.say.whole = self.say.whole.saturating_add(1);
        let line = Line { in_view: u8::from(in_view), away: len::<M>(sub(eye, p.pos)), ..Line::of(w, p.part, line::WHOLE).with(w, p) };
        if self.waits() {
            self.held.push(Held { at: self.asks.len(), line, key: Key::default(), counts: false });
        } else {
            self.lines.push(line);
        }
    }

    /// `part` of `obj` is not walked in `scene`: the first few objects are told of.
    pub fn say_skipped(&mut self, w: &World, part: usize, obj: u32, scene: u32) {
        let s = &mut self.say.skipped;
        if s.len() < FIRST as usize && !s.contains(&obj) {
            s.push(obj);
            self.lines.push(Line { scene, ..Line::of(w, part, line::SKIPPED) });
        }
    }
}
