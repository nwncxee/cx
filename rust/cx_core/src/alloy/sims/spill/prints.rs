//! What feet do to the film: a sole that comes down in it presses it aside and takes some along, and leaves it again step by
//! step. The deeper it stood, the more steps it marks and the longer each mark stays wet.

use alloc::vec::Vec;

use super::drops::{Drop, Drops};
use super::field::{Dip, Field, Trod};
use crate::math::scalar::{clamp_f32, cos_f32, exp_f32, pow_f32, sin_f32, sqrt_f32};

/// Feet kept in mind at once: past it the one that trod longest ago is forgotten.
const SOLES_MAX: usize = 256;
/// The marks a foot leaves after it stood 1 mm deep, and the fewest and the most any depth gives.
const MARKS: f32 = 5.0;
const MARKS_SPAN: (f32, f32) = (2.0, 30.0);
/// The film of a sole's first mark, m.
const FIRST: f32 = 6e-5;
/// How long a sole stays wet while its owner stands about, s.
const DRIES: f32 = 45.0;
/// A foot that comes down this close to where it did last never left the ground, m.
const SAME: f32 = 0.06;
/// From this depth on a step splashes, m.
const SPLASHES: f32 = 2.5e-3;
/// How long a mark waits for its floor to be captured, s.
const WAITS: f32 = 3.0;

/// A foot coming down.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Step {
    pub walker: u32,
    /// Which of the walker's feet.
    pub foot: u32,
    /// 0 a pad or a hoof, 1 a right sole, 2 a left one.
    pub kind: u32,
    pub at: [f32; 3],
    /// Unit vector from heel to toe.
    pub along: [f32; 2],
    /// Half its length and half its width, m.
    pub long: f32,
    pub wide: f32,
}

impl Step {
    /// How firmly it presses `d` metres from its middle, 0 outside it to 1. `by` makes the foot that much larger.
    pub(super) fn press(&self, d: [f32; 2], by: f32) -> f32 {
        let l = (d[0] * self.along[0] + d[1] * self.along[1]) / (self.long * by);
        let w = (d[0] * self.along[1] - d[1] * self.along[0]) / (self.wide * by);
        let lobe = |at: [f32; 2], half: [f32; 2]| {
            let (a, b) = ((l - at[0]) / half[0], (w - at[1]) / half[1]);
            clamp_f32((1.0 - a * a - b * b) * 3.0, 0.0, 1.0)
        };
        // the arch rests on its outer edge
        let out = match self.kind {
            1 => 0.4,
            2 => -0.4,
            _ => return lobe([0.0; 2], [1.0; 2]),
        };
        lobe([0.36, 0.0], [0.64, 1.0]).max(lobe([-0.66, 0.0], [0.34, 0.74])).max(lobe([-0.25, out], [0.42, 0.45]))
    }

    pub(super) fn sane(&self) -> bool {
        let on = |v: f32, lo: f32, hi: f32| v >= lo && v <= hi;
        self.at.iter().chain(&self.along).all(|v| v.is_finite()) && on(self.long, 0.02, 0.8) && on(self.wide, 0.015, 0.6)
    }
}

/// What a foot carries.
struct Sole {
    walker: u32,
    foot: u32,
    row: u8,
    /// m3 it holds, how strong its first mark is, and the marks it gives and gave.
    holds: f32,
    first: f32,
    marks: f32,
    gave: f32,
    at: [f32; 2],
    since: f32,
}

/// The wet feet about, and the marks that wait for their floor.
#[derive(Default)]
pub(super) struct Prints {
    soles: Vec<Sole>,
    late: Vec<(Step, u8, f32, f32, f32)>,
}

/// The marks a foot leaves that stood `deep` m deep, and how strong the first of them is.
pub(super) fn marks(deep: f32) -> (f32, f32) {
    let mm = deep * 1e3;
    (clamp_f32(MARKS * pow_f32(mm, 0.8), MARKS_SPAN.0, MARKS_SPAN.1), clamp_f32(0.35 + 0.65 * sqrt_f32(mm), 0.0, 1.0))
}

impl Prints {
    pub(super) fn clear(&mut self) {
        self.soles.clear();
        self.late.clear();
    }

    pub(super) fn waiting(&self) -> bool {
        !self.late.is_empty()
    }

    pub(super) fn step(&mut self, s: &Step, field: &mut Field, drops: &mut Drops) {
        if !s.sane() {
            return;
        }
        let dip = field.dip(s);
        let i = self.soles.iter().position(|o| o.walker == s.walker && o.foot == s.foot);
        if let Some(o) = i.map(|i| &mut self.soles[i]) {
            let d = [s.at[0] - o.at[0], s.at[1] - o.at[1]];
            if d[0] * d[0] + d[1] * d[1] < SAME * SAME {
                return;
            }
            o.at = [s.at[0], s.at[1]];
        }
        if let Some(dip) = &dip {
            self.wet(s, i, dip, field);
            if dip.deep > SPLASHES {
                splash(s, dip, field, drops);
            }
            if dip.share > 0.5 {
                return;
            }
        }
        let Some(i) = self.soles.iter().position(|o| o.walker == s.walker && o.foot == s.foot) else { return };
        let o = &mut self.soles[i];
        let left = (1.0 - o.gave / o.marks) * exp_f32(-o.since / DRIES);
        if left <= 0.03 {
            self.soles.swap_remove(i);
            return;
        }
        o.since = 0.0;
        o.gave += 1.0;
        let gives = o.holds * (1.0 / (o.marks - o.gave + 2.0)).min(1.0);
        o.holds -= gives;
        let print = (*s, o.row, o.first * pow_f32(left, 0.7), gives, 0.0);
        if field.mark(&print.0, print.1, print.2, print.3) == Trod::Waits {
            self.late.push(print);
        }
    }

    /// The foot takes some of what it stands in, unless it carries more already.
    fn wet(&mut self, s: &Step, i: Option<usize>, dip: &Dip, field: &mut Field) {
        let (marks, first) = marks(dip.deep);
        let i = i.unwrap_or_else(|| {
            if self.soles.len() >= SOLES_MAX {
                let old = (0..self.soles.len()).max_by(|&a, &b| self.soles[a].since.total_cmp(&self.soles[b].since)).unwrap_or(0);
                self.soles.swap_remove(old);
            }
            self.soles.push(Sole { walker: s.walker, foot: s.foot, row: dip.row, holds: 0.0, first: 0.0, marks: 1.0, gave: 1.0, at: [s.at[0], s.at[1]], since: 0.0 });
            self.soles.len() - 1
        });
        let o = &mut self.soles[i];
        if marks <= o.marks - o.gave {
            return;
        }
        let want = FIRST * first * marks * 0.5 * s.long * s.wide * 2.6;
        let had = if o.row == dip.row { o.holds } else { 0.0 };
        let more = field.soak_up(s, (want - had).max(0.0));
        (o.row, o.holds, o.first, o.marks, o.gave, o.since) = (dip.row, had + more, first, marks, 0.0, 0.0);
    }

    /// `dt` seconds passed: what waited for its floor is laid down once that is there.
    pub(super) fn pass(&mut self, field: &mut Field, dt: f32) {
        for s in &mut self.soles {
            s.since += dt;
        }
        self.late.retain_mut(|(s, row, strong, volume, waited)| {
            *waited += dt;
            field.mark(s, *row, *strong, *volume) == Trod::Waits && *waited < WAITS
        });
    }
}

/// Throws some of what the foot pressed aside up round it.
fn splash(s: &Step, dip: &Dip, field: &mut Field, drops: &mut Drops) {
    let n = clamp_f32(dip.deep * 5e3, 10.0, 36.0) as u32;
    let took = field.soak_up(s, clamp_f32(dip.deep * s.long * s.wide * 0.15, 0.0, 4e-6));
    if took <= 0.0 {
        return;
    }
    let mut left = took;
    let mut dice = super::drops::Dice(s.at[0].to_bits() ^ s.at[1].to_bits().rotate_left(9) ^ s.walker);
    for i in 0..n {
        // a crown of fine drops with a few heavy ones in it
        let r = dice.roll();
        let volume = if i + 1 == n { left } else { (took / n as f32 * (0.05 + 3.8 * r * r * r)).min(left * 0.5) };
        left -= volume;
        let turn = dice.roll() * 2.0 * core::f32::consts::PI;
        let (c, z) = (cos_f32(turn), sin_f32(turn));
        let light = 1.0 - r;
        let quick = (0.3 + 0.6 * dice.roll()) * (1.0 + 0.8 * light);
        // it flies on the way the foot goes
        let speed = [c * quick + s.along[0] * 0.4, z * quick + s.along[1] * 0.4, (0.5 + 0.8 * dice.roll()) * (1.0 + 0.5 * light)];
        let at = [s.at[0] + c * s.wide, s.at[1] + z * s.wide, s.at[2] + dip.deep + 0.01];
        drops.toss(Drop { at, speed, volume, row: dip.row, second: true, ..Drop::NONE });
    }
}
