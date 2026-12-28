//! The blood of a hit. The game shows one as a short effect on the struck body part, its model chosen by how hard the hit was,
//! the creature's `BLOODCOLR` and the player's violence setting. That effect stays as it is; what is told here is what
//! flies off with it, and the wound that goes on dripping from that body part while the creature moves about.

use alloc::vec::Vec;

use super::drops::{Dice, Drop};
use super::table::{FluidRow, Impact, blood_rows, row_of};
use crate::math::scalar::{cos_f32, exp_f32, pow_f32, sin_f32, sqrt_f32};

/// Wounds that drip at once; past it the oldest closes.
const OPEN_MAX: usize = 64;
/// The game keeps this many effects of hits on a creature, and so do the wounds.
const ON_ONE: usize = 3;
/// How long an effect is given to come to its place on the body, and one that is on no scene by then never is, s.
const HOLD: f32 = 0.05;
const LATE: f32 = 0.6;
/// After a frame longer than this, s, a wound goes on where it was instead of giving all it owes at once.
const HITCH: f32 = 0.05;
/// The share of a hit's blood that flies off at once from a creature; the rest drips.
const FLIES: f32 = 0.6;
/// How fast a wound runs dry, s, and when it closes.
const SLOWS: f32 = 3.5;
const CLOSES: f32 = 14.0;
/// A thrown hit breaks into one piece for each of these, m3, the finest this much of the heaviest.
const PIECE: f32 = 6e-7;
const FINEST: f32 = 4e-3;
/// The share of a throw that leaves in ribbons, the drops in one, and how many there are: three, and up to three more
/// for so much each, m3.
const RIBBONS: f32 = 0.45;
const LINKS: usize = 26;
const RIBBON: f32 = 6e-5;
/// The least and the greatest drop, m3.
const DROP: (f32, f32) = (3.5e-7, 1.4e-6);

/// What a hit's model says of it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    pub liters: f32,
    /// Which of [`blood_rows`] it is.
    pub blood: u8,
}

/// The hit an effect's model stands for (`visualeffects.2da`'s `VFX_COM_BLOOD_*`): `vwp_`, s, m or l, `blood` or for the lower
/// violence settings `low`, and the colour. The bloodless sparks are none.
pub fn hit_of(model: &[u8]) -> Option<Hit> {
    let mut parts = model.split(|b| *b == b'_');
    let mut next = || parts.next().unwrap_or(&[]);
    if !next().eq_ignore_ascii_case(b"vwp") {
        return None;
    }
    let liters = match next().to_ascii_lowercase().as_slice() {
        b"s" => 0.08,
        b"m" => 0.2,
        b"l" => 0.45,
        _ => return None,
    };
    let share = match next().to_ascii_lowercase().as_slice() {
        b"blood" => 1.0,
        b"low" => 0.35,
        _ => return None,
    };
    let blood = match next().to_ascii_lowercase().as_slice() {
        b"red" => 0,
        b"grn" => 1,
        b"yel" => 2,
        _ => return None,
    };
    next().is_empty().then_some(Hit { liters: liters * share, blood })
}

/// Who struck, as the game names them, and with the off hand.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Swing {
    pub who: u32,
    pub off: bool,
}

/// What a swing drew.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Drew {
    pub by: Swing,
    pub row: u8,
    pub liters: f32,
}

struct Fresh {
    object: u32,
    by: Option<Swing>,
    row: u8,
    liters: f32,
    impact: Impact,
    age: f32,
}

struct Wound {
    /// Whose it is and which of its parts, as the renderer names them.
    body: u32,
    part: i32,
    row: u8,
    /// From that part's place, m.
    over: [f32; 3],
    /// m3 when it was struck, what is owed by now and what dripped.
    holds: f32,
    gave: f32,
    next: f32,
    age: f32,
}

/// Where a hit's effect came up.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Struck {
    pub at: [f32; 3],
    /// The way the effect faces.
    pub faces: [f32; 2],
    /// The middle of the creature.
    pub mid: [f32; 2],
    /// The place of the part that carries it.
    pub from: [f32; 3],
    /// 0 for an effect on no creature.
    pub body: u32,
    pub part: i32,
}

/// Hits whose effect has just come up, and wounds that drip.
pub struct Wounds {
    fresh: Vec<Fresh>,
    open: Vec<Wound>,
    drew: Vec<Drew>,
    dice: Dice,
}

impl Default for Wounds {
    fn default() -> Self {
        Self::new()
    }
}

impl Wounds {
    pub const fn new() -> Self {
        Self { fresh: Vec::new(), open: Vec::new(), drew: Vec::new(), dice: Dice(0x51ED_270B) }
    }

    pub fn clear(&mut self) {
        self.fresh.clear();
        self.open.clear();
        self.drew.clear();
    }

    /// The next swing that drew blood, once.
    pub fn drew(&mut self) -> Option<Drew> {
        self.drew.pop()
    }

    /// An effect came up with `model`. The first `named` of `rows` are the module's: one of them that names the model says how
    /// much it is and of what; `by` is the swing that brought it, if one did. False for a model that is no hit's.
    pub fn mint(&mut self, rows: &[FluidRow], named: usize, object: u32, model: &[u8], by: Option<Swing>) -> bool {
        let Some(hit) = hit_of(model) else { return false };
        let own = row_of(&rows[..named.min(rows.len())], model);
        let row = own.unwrap_or(named as u8 + hit.blood);
        let Some(r) = rows.get(row as usize) else { return true };
        let liters = if own.is_some() { r.liters } else { hit.liters };
        self.fresh.retain(|f| f.object != object);
        self.fresh.push(Fresh { object, by, row, liters, impact: r.impact, age: 0.0 });
        true
    }

    /// The `i`th effect that has not thrown yet.
    pub fn fresh(&self, i: usize) -> Option<u32> {
        self.fresh.iter().filter(|f| f.age >= HOLD).nth(i).map(|f| f.object)
    }

    /// The effect stands in the world: it throws its share into `out`, and leaves a wound on the creature that carries it.
    pub fn strike(&mut self, object: u32, s: &Struck, out: &mut Vec<Drop>) {
        let Some(i) = self.fresh.iter().position(|f| f.object == object) else { return };
        let f = self.fresh.swap_remove(i);
        let volume = f.liters * 1e-3;
        if !s.at.iter().chain(&s.faces).chain(&s.mid).chain(&s.from).all(|v| v.is_finite()) || !(volume > 0.0) {
            return;
        }
        if let Some(by) = f.by.filter(|_| self.drew.len() < OPEN_MAX) {
            self.drew.push(Drew { by, row: f.row, liters: f.liters });
        }
        let carried = s.body != 0;
        self.throw(&f, s, if carried { volume * FLIES } else { volume }, out);
        if !carried {
            return;
        }
        if self.open.iter().filter(|w| w.body == s.body).count() >= ON_ONE
            && let Some(old) = self.open.iter().position(|w| w.body == s.body)
        {
            self.open.remove(old);
        } else if self.open.len() >= OPEN_MAX {
            self.open.remove(0);
        }
        let over = core::array::from_fn(|k| (s.at[k] - s.from[k]).clamp(-1.0, 1.0));
        let next = self.drop();
        self.open.push(Wound { body: s.body, part: s.part, row: f.row, over, holds: volume * (1.0 - FLIES), gave: 0.0, next, age: 0.0 });
    }

    /// One drop's size: many small ones and a few big ones.
    fn drop(&mut self) -> f32 {
        let r = self.dice.roll();
        DROP.0 + (DROP.1 - DROP.0) * r * r
    }

    fn throw(&mut self, f: &Fresh, s: &Struck, volume: f32, out: &mut Vec<Drop>) {
        // off the creature, or the way the effect faces from its very middle
        let off = [s.at[0] - s.mid[0], s.at[1] - s.mid[1]];
        let way = if off[0] * off[0] + off[1] * off[1] > 2.5e-3 { off } else { s.faces };
        let l = sqrt_f32(way[0] * way[0] + way[1] * way[1]).max(1e-4);
        let way = [way[0] / l, way[1] / l];
        let power = if f.impact.power > 0.0 { f.impact.power } else { 2.0 };
        // ribbons: every drop of one leaves at once, the last the slowest, so that each is drawn out between its ends
        let mut left = volume;
        let ribbons = 3 + ((volume / RIBBON) as usize).min(3);
        for _ in 0..ribbons {
            let d = &mut self.dice;
            let turn = (d.roll() + d.roll() - 1.0) * 0.8;
            let (quick, up) = (power * (0.75 + 0.45 * d.roll()), power * (0.05 + 0.75 * d.roll()));
            let (c, z) = (cos_f32(turn), sin_f32(turn));
            let head = [(way[0] * c - way[1] * z) * quick, (way[0] * z + way[1] * c) * quick, up];
            let (slows, whip) = (0.35 + 0.3 * d.roll(), [d.roll(), d.roll(), d.roll()].map(|r| (r - 0.5) * 0.5 * power));
            let speed = |i: usize| {
                let p = i as f32 / LINKS as f32;
                [0, 1, 2].map(|k| head[k] * (1.0 - slows * p) + whip[k] * p * p)
            };
            let mut last = head;
            for i in 0..LINKS {
                let off = 0.05 * power;
                let own = speed(i).map(|v| v + (d.roll() - 0.5) * 2.0 * off);
                let volume = volume * RIBBONS * (0.5 + d.roll()) / (LINKS * ribbons) as f32;
                left -= volume;
                // the first has none ahead of it
                let (gap, pull) = if i > 0 { (1e-3, [0, 1, 2].map(|k| last[k] - own[k])) } else { (0.0, [0.0; 3]) };
                out.push(Drop { at: s.at, speed: own, volume, row: f.row, gap, pull, flies_as: PIECE, ..Drop::NONE });
                last = own;
            }
        }
        let volume = left;
        let n = (volume / PIECE).clamp(30.0, 300.0) as u32;
        let mut sizes = 0.0;
        let first = out.len();
        for _ in 0..n {
            let d = &mut self.dice;
            // and round them a few heavy drops and many fine ones, which are flung faster and wider and soon stopped by the air
            let size = pow_f32(FINEST, 1.0 - pow_f32(d.roll(), 1.7));
            let fine = 1.0 - pow_f32(size, 0.25);
            let turn = (d.roll() + d.roll() - 1.0) * (0.75 + 0.9 * fine);
            let quick = power * (0.35 + 0.75 * d.roll()) * (1.0 + 1.6 * fine * d.roll());
            let (c, z) = (cos_f32(turn), sin_f32(turn));
            let speed = [(way[0] * c - way[1] * z) * quick, (way[0] * z + way[1] * c) * quick, power * (d.roll() * 0.9 - 0.15) * (1.0 + 0.9 * fine)];
            out.push(Drop { at: s.at, speed, volume: size, row: f.row, ..Drop::NONE });
            sizes += size;
        }
        for d in &mut out[first..] {
            d.volume *= volume / sizes;
        }
    }

    /// The `i`th wound: whose, and on which part.
    pub fn open(&self, i: usize) -> Option<(u32, i32)> {
        self.open.get(i).map(|w| (w.body, w.part))
    }

    /// The `i`th wound's part is at `from`, or nowhere to be seen; it drips into `out` what it owes after `dt` seconds more.
    pub fn bleed(&mut self, i: usize, from: Option<[f32; 3]>, dt: f32, out: &mut Vec<Drop>) {
        let Some(w) = self.open.get_mut(i) else { return };
        w.age += dt.clamp(0.0, HITCH);
        let owes = w.holds * (1.0 - exp_f32(-w.age / SLOWS));
        let Some(from) = from.filter(|v| v.iter().all(|v| v.is_finite())) else {
            w.gave = owes;
            return;
        };
        let (row, over) = (w.row, w.over);
        while let Some(w) = self.open.get(i).filter(|w| owes - w.gave >= w.next) {
            let volume = w.next;
            let d = &mut self.dice;
            // it runs down before it falls
            let at = [from[0] + over[0] + (d.roll() - 0.5) * 0.07, from[1] + over[1] + (d.roll() - 0.5) * 0.07, from[2] + over[2] - 0.12 * d.roll()];
            let speed = [(d.roll() - 0.5) * 0.16, (d.roll() - 0.5) * 0.16, 0.0];
            out.push(Drop { at, speed, volume, row, ..Drop::NONE });
            let next = self.drop();
            let w = &mut self.open[i];
            (w.gave, w.next) = (w.gave + volume, next);
        }
    }

    /// The creature is gone: its wounds close.
    pub fn gone(&mut self, body: u32) {
        self.open.retain(|w| w.body != body);
    }

    /// `dt` seconds passed. False when nobody bleeds.
    pub fn pass(&mut self, dt: f32) -> bool {
        self.fresh.retain_mut(|f| {
            f.age += dt;
            f.age < LATE
        });
        self.open.retain(|w| w.age < CLOSES && w.holds - w.gave > DROP.0);
        !self.fresh.is_empty() || !self.open.is_empty()
    }
}

/// The module's rows with the three bloods of a hit after them.
pub fn with_blood(mut rows: Vec<FluidRow>) -> Vec<FluidRow> {
    rows.extend(blood_rows());
    rows
}