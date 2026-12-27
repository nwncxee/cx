//! The objects whose model a table names: when each one pours, as what, and what it is called while it does.

use alloc::vec::Vec;

use super::Ask;
use super::wounds::hit_of;
use super::table::{FluidRow, Impact, MAX_ROWS, row_of};
use crate::math::scalar::sqrt_f32;

/// How long an object stands before it pours, s: a script sets its uniforms after it made it.
const HOLD: f32 = 0.15;
/// What pours this soon after the area came up was there before the player was, s.
const EARLY: f32 = 3.0;
/// What the player can see happen, m. Beyond it an object that goes was put away by the server, not destroyed, and one
/// that comes had been poured before.
const NEAR: f32 = 25.0;

struct Source {
    object: u32,
    model: Vec<u8>,
    row: Option<u8>,
    /// The row a script asked for instead of its model's.
    asked: Option<u8>,
    liters: Option<f32>,
    impact: Option<Impact>,
    pour: Option<f32>,
    age: f32,
    /// What it pours as and how much of it, once it did: the same object sent again answers to the same name.
    poured: Option<(u32, Option<f32>)>,
    distance: f32,
    /// The player had its place before their eyes since it came up.
    seen: bool,
}

#[derive(Default)]
pub struct Sources {
    all: Vec<Source>,
    /// Seconds since the area came up.
    age: f32,
}

/// Where an object stands.
#[derive(Clone, Copy, Debug)]
pub struct Stand {
    pub at: [f32; 3],
    pub faces: [f32; 2],
    /// From the player, m.
    pub distance: f32,
    /// Its place is on the screen.
    pub in_view: bool,
}

/// What [`Sources::stand`] made of an object.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Does {
    /// No table names its model any more: it is drawn.
    Draws,
    Waits,
    /// `true` for a fluid nobody saw come: it lies there already.
    Pours(Ask, bool),
}

impl Sources {
    pub const fn new() -> Self {
        Self { all: Vec::new(), age: 0.0 }
    }

    /// An object came up with `model`, or stood there when the table was read. False for a model that is no fluid.
    pub fn mint(&mut self, rows: &[FluidRow], object: u32, model: &[u8]) -> bool {
        // the blood of a hit is a wound's
        let row = row_of(rows, model).filter(|_| hit_of(model).is_none());
        if row.is_some() {
            let s = self.known(object);
            if s.model != model {
                (s.model, s.row, s.age, s.poured, s.seen) = (model.into(), row, 0.0, None, false);
            }
        }
        row.is_some()
    }

    /// The object's entry, made if there is none: a script's uniforms may come before the table that names its model.
    fn known(&mut self, object: u32) -> &mut Source {
        let i = self.all.iter().position(|s| s.object == object).unwrap_or_else(|| {
            let none = Source { object, model: Vec::new(), row: None, asked: None, liters: None, impact: None, pour: None, age: 0.0, poured: None, distance: 0.0, seen: false };
            self.all.push(none);
            self.all.len() - 1
        });
        &mut self.all[i]
    }

    /// Another table: every object is looked up again, and pours again.
    pub fn rename(&mut self, rows: &[FluidRow]) {
        for s in &mut self.all {
            (s.row, s.poured) = (row_of(rows, &s.model), None);
        }
    }

    /// A script set `name` on the object. False for a name that is no fluid's.
    pub fn set(&mut self, object: u32, name: &[u8], value: &[u8]) -> bool {
        let is = |n: &[u8]| name.eq_ignore_ascii_case(n);
        let (row, liters, impact, pour) = (is(b"CxFluidRow"), is(b"CxFluidLiters"), is(b"CxFluidImpact"), is(b"CxFluidPour"));
        if row || liters || impact || pour {
            let s = self.known(object);
            let v = numbers(value);
            if row && v[0].is_finite() {
                s.asked = (0.0..MAX_ROWS as f32).contains(&v[0]).then_some(v[0] as u8);
            }
            if liters && v[0].is_finite() {
                s.liters = Some(v[0]);
            }
            if pour && v[0].is_finite() {
                s.pour = Some(v[0].clamp(0.0, 600.0));
            }
            if impact && v[0].is_finite() {
                let or = |i: usize| if v[i].is_finite() { v[i] } else { 0.0 };
                s.impact = Some(Impact { power: v[0], direction: or(1), pitch: or(2), scatter: or(3) }.sane());
            }
        }
        row || liters || impact || pour
    }

    /// The object is gone. The name to forget when it was destroyed under the player's eyes: another one there pours anew.
    pub fn died(&mut self, object: u32) -> Option<u32> {
        let i = self.all.iter().position(|s| s.object == object)?;
        let s = self.all.swap_remove(i);
        s.poured.filter(|_| s.distance < NEAR).map(|(name, _)| name)
    }

    /// Another area, or everything was wiped: what stands here pours again.
    pub fn restart(&mut self, area: bool) {
        for s in &mut self.all {
            (s.poured, s.seen) = (None, false);
        }
        if area {
            self.age = 0.0;
        }
    }

    /// `dt` seconds passed.
    pub fn tick(&mut self, dt: f32) {
        self.age += dt;
    }

    pub fn object(&self, i: usize) -> Option<u32> {
        self.all.get(i).map(|s| s.object)
    }

    /// The object stands in the world this frame.
    pub fn stand(&mut self, object: u32, at: &Stand, dt: f32) -> Does {
        let Some(i) = self.all.iter().position(|s| s.object == object) else { return Does::Draws };
        let Some(row) = self.all[i].row.map(|r| self.all[i].asked.unwrap_or(r)) else { return Does::Draws };
        let (early, s) = (self.age < EARLY, &mut self.all[i]);
        s.age += dt;
        s.distance = at.distance;
        s.seen |= at.in_view && at.distance <= NEAR;
        if s.age < HOLD || !at.at.iter().chain(&at.faces).all(|v| v.is_finite()) {
            return Does::Waits;
        }
        let missed = early || !s.seen;
        let (name, unseen) = match s.poured {
            Some((_, liters)) if liters == s.liters => return Does::Waits,
            // more of it, which shows or does not where it stands now
            Some((name, _)) => (name, !at.in_view || at.distance > NEAR),
            None => (self.name(i, row, at.at), missed),
        };
        let s = &mut self.all[i];
        s.poured = Some((name, s.liters));
        let n = sqrt_f32(at.faces[0] * at.faces[0] + at.faces[1] * at.faces[1]);
        let faces = if n > 1e-4 { at.faces.map(|v| v / n) } else { [0.0, 1.0] };
        let ask = Ask { object: name, row, at: at.at, faces, liters: s.liters, impact: s.impact, pour: s.pour };
        Does::Pours(ask, unseen)
    }

    /// What an object pours as: its fluid and its place to the centimetre, which the server repeats when it sends the
    /// object again, and a count for one that stands in another.
    fn name(&self, i: usize, row: u8, at: [f32; 3]) -> u32 {
        let mut h = 0x811C_9DC5_u32;
        for v in at.map(|v| (v * 100.0 + if v < 0.0 { -0.5 } else { 0.5 }) as i32 as u32).into_iter().chain([row as u32]) {
            h = (h ^ v).wrapping_mul(0x0100_0193);
            h ^= h >> 15;
        }
        while self.all.iter().enumerate().any(|(j, s)| j != i && s.poured.is_some_and(|(n, _)| n == h)) {
            h = h.wrapping_add(1);
        }
        h
    }
}

/// The first four numbers of a uniform's text, NaN where there is none.
fn numbers(text: &[u8]) -> [f32; 4] {
    let mut out = [f32::NAN; 4];
    let words = text.split(|b| b.is_ascii_whitespace() || *b == b',').filter(|w| !w.is_empty());
    for (o, w) in out.iter_mut().zip(words) {
        *o = core::str::from_utf8(w).ok().and_then(|w| w.parse().ok()).unwrap_or(f32::NAN);
    }
    out
}
