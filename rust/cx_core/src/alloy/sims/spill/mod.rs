//! Free fluids: an amount of liquid thrown or dropped onto the ground, which spreads, runs down slopes and stairs, fills
//! the joints of the floor first, clings, soaks in and dries.
//!
//! [`table`] is `cx_fluids.2da`: which models are fluids, and what each one does. [`drops`] flies a throw as parcels under
//! gravity, and [`wounds`] says what a hit throws and drips, [`blades`] what it leaves on the weapon. [`prints`] is what feet do to it. [`field`] is the film on the ground: 1 cm cells in pages of [`field::PAGE`], kept only where fluid is, over a
//! floor the renderer captures from above with the material's own relief in it, and [`walls`] are such floors stood up. [`Spill`] owns them all.
//!
//! One scheme covers water to syrup: each cell face carries a flux that gravity speeds up and the film's own friction
//! slows, the friction taken at the end of the step, so a thick slow film is as stable as a thin quick one. Volume leaves
//! a cell only into its neighbour, so none is made or lost. A rim stands until the head over the next cell passes the
//! fluid's edge height, which is what makes a puddle stop.

pub mod blades;
pub mod drops;
pub mod field;
pub mod prints;
pub mod sources;
pub mod table;
pub mod view;
pub mod walls;
pub mod wounds;

use alloc::vec::Vec;

use drops::{Drops, Pour};
use field::{Field, SheetAsk, Tri};
use prints::{Prints, Step};
use table::{FluidRow, Impact, LITERS_MAX, Matter};
use walls::Walls;

/// The step, s: under it a wave in the deepest film kept crosses less than a cell.
pub const STEP: f32 = 1.0 / 120.0;
/// Steps one call takes at most: past it the fluid runs slow instead of the frame.
pub const STEPS_MAX: u32 = 4;

/// What is in the air keeps the clock when the film cannot: this much of it is made up for at most, s.
const FALLS_MAX: f32 = 0.5;

/// How long what nobody saw come runs on after the last of it has left, before it is shown, s of its own time: what it creeps
/// after that it does before their eyes, as any other.
const SETTLE: f32 = 8.0;
/// The longest an amount whose row has it there at once takes to leave, s.
const AT_ONCE: f32 = 3.0;

/// What one object poured already: a change of its amount pours the difference.
#[derive(Clone, Copy)]
struct Source {
    object: u32,
    liters: f32,
}

/// An object that pours: its place, the way it faces, and what it asks beyond its row.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ask {
    pub object: u32,
    pub row: u8,
    pub at: [f32; 3],
    /// Unit vector in the ground plane.
    pub faces: [f32; 2],
    pub liters: Option<f32>,
    pub impact: Option<Impact>,
    /// The seconds it takes to leave.
    pub pour: Option<f32>,
}

/// Every fluid lying or flying in one area.
#[derive(Default)]
pub struct Spill {
    rows: Vec<FluidRow>,
    pub field: Field,
    walls: Walls,
    drops: Drops,
    /// What nobody sees leave and fly, and how long that has run by now, s.
    unseen: Drops,
    ahead: f32,
    prints: Prints,
    sources: Vec<Source>,
    owed: f32,
    /// As `owed`, of what is in the air.
    falls: f32,
}

impl Spill {
    /// Takes a table's rows. What lies there of another table goes: a cell names its row.
    pub fn set_rows(&mut self, rows: Vec<FluidRow>) {
        self.clear();
        let matter: Vec<Matter> = rows.iter().map(Matter::of).collect();
        self.walls.set_matter(matter.clone());
        self.field.set_matter(matter);
        self.rows = rows;
    }

    pub fn rows(&self) -> &[FluidRow] {
        &self.rows
    }

    /// The row a model pours as; the last one that names it.
    pub fn row_of(&self, model: &[u8]) -> Option<u8> {
        table::row_of(&self.rows, model)
    }

    /// Pours what `ask`'s object has not poured yet. 0 liters wipes nothing: [`Self::wipe`] does.
    pub fn pour(&mut self, ask: &Ask) {
        self.pour_as(ask, false);
    }

    /// The same where nobody saw it: it is shown once it lies there spread.
    pub fn pour_unseen(&mut self, ask: &Ask) {
        self.pour_as(ask, true);
    }

    fn pour_as(&mut self, ask: &Ask, unseen: bool) {
        let Some(row) = self.rows.get(ask.row as usize) else { return };
        if !ask.at.iter().all(|v| v.is_finite()) {
            return;
        }
        let want = ask.liters.filter(|v| v.is_finite()).unwrap_or(row.liters).clamp(0.0, LITERS_MAX);
        let had = match self.sources.iter_mut().find(|s| s.object == ask.object) {
            Some(s) => {
                let had = s.liters;
                s.liters = had.max(want);
                had
            }
            None => {
                self.sources.push(Source { object: ask.object, liters: want });
                0.0
            }
        };
        if want <= had {
            return;
        }
        let seed = ask.object.wrapping_mul(0x9E37_79B9) ^ want.to_bits();
        let unseen = unseen || row.instant != 0;
        let ask = &Ask { pour: if row.instant != 0 { Some(ask.pour.unwrap_or(row.pour).min(AT_ONCE)) } else { ask.pour }, ..*ask };
        let pour = Pour::new(row, ask, ask.impact.unwrap_or(row.impact).sane(), (want - had) * 1e-3, seed);
        // the clock stands while nothing lies here, so no floor knows how old it is
        self.field.renew([ask.at[0], ask.at[1]], !self.busy() && !self.lies());
        if unseen { &mut self.unseen } else { &mut self.drops }.pour(pour);
    }

    /// A foot comes down: it presses aside what it stands in, and marks the ground after.
    pub fn step(&mut self, s: &Step) {
        self.prints.step(s, &mut self.field, &mut self.drops);
    }

    /// One parcel of its own, in the air once the floor under it is known.
    pub fn toss(&mut self, d: drops::Drop) {
        if self.rows.len() > d.row as usize && d.at.iter().chain(&d.speed).all(|v| v.is_finite()) && d.volume > 0.0 {
            self.drops.toss(d);
        }
    }

    /// The object is gone, and its number may come back as another's; what it poured stays.
    pub fn forget(&mut self, object: u32) {
        self.sources.retain(|s| s.object != object);
    }

    /// Everything lying and flying goes, and what was poured is owed again by nobody.
    pub fn clear(&mut self) {
        self.field.clear();
        self.walls.clear();
        self.drops.clear();
        self.unseen.clear();
        self.prints.clear();
        self.sources.clear();
        (self.owed, self.falls, self.ahead) = (0.0, 0.0, 0.0);
    }

    /// Takes away the film within `radius` of a point.
    pub fn wipe(&mut self, at: [f32; 2], radius: f32) {
        self.field.wipe(at, radius);
    }

    /// Is there any film or stain?
    pub fn lies(&self) -> bool {
        (0..self.slots()).any(|i| self.page_corner(i).is_some())
    }

    /// Is anything still moving, or waiting for its floor?
    pub fn busy(&self) -> bool {
        self.drops.any() || self.prints.waiting() || self.hides() || self.field.awake() || self.walls.fields().any(Field::awake)
    }

    /// Is there anything that is not to be seen before it rests?
    pub fn hides(&self) -> bool {
        self.unseen.any() || self.field.hiding() || self.walls.fields().any(Field::hiding)
    }

    /// The next piece of floor to capture, asked once until it lands.
    pub fn take_ask(&mut self) -> Option<SheetAsk> {
        self.drops.ask_floor(&mut self.field);
        self.unseen.ask_floor(&mut self.field);
        // the ground first: it says where a wall ends
        self.field.take_ask().or_else(|| if self.field.waiting() { None } else { self.walls.take_ask() })
    }

    /// A capture that [`Self::take_ask`] asked for came back: see [`Field::land_sheet`].
    pub fn land_sheet(&mut self, id: u32, depth: Option<&[f32]>, walls: &[Tri], kinds: &[u8]) -> bool {
        if id >> 24 == 0 { self.field.land_sheet(id, depth, walls, kinds) } else { self.walls.land(id, depth, &self.field) }
    }

    /// Moves everything by `dt` seconds and answers the steps that took. At rest it only dries.
    pub fn advance(&mut self, dt: f32) -> u32 {
        if !(dt > 0.0) {
            return 0;
        }
        self.prints.pass(&mut self.field, dt);
        if !self.busy() {
            self.falls = 0.0;
            self.field.rest(dt);
            self.walls.fields_mut().for_each(|f| f.rest(dt));
            return 0;
        }
        self.owed = (self.owed + dt).min(STEP * STEPS_MAX as f32);
        self.falls = (self.falls + dt).min(FALLS_MAX);
        let mut n = 0;
        while self.owed >= STEP || self.falls >= STEP {
            if self.falls >= STEP {
                self.falls -= STEP;
                self.drops.step(&mut self.field, &mut self.walls, false, STEP);
            }
            if self.owed >= STEP {
                self.owed -= STEP;
                self.field.step(STEP);
                self.walls.fields_mut().for_each(|f| f.step(STEP));
                let Self { walls, field, drops, .. } = self;
                walls.drain(field, false, &mut |d| drops.toss(d));
                n += 1;
            }
        }
        n
    }

    /// Up to `steps` steps of what nobody saw come: the same ones it would have taken before their eyes, so that it lies there
    /// as it would then. It is shown once it rests. True while there is more to do, false too while a floor is captured.
    pub fn run_ahead(&mut self, steps: u32) -> bool {
        for _ in 0..steps {
            if !self.hides() || self.field.waiting() || self.walls.fields().any(Field::waiting) {
                return false;
            }
            let Self { walls, field, unseen, .. } = self;
            unseen.step(field, walls, true, STEP);
            field.step_hidden(STEP);
            walls.fields_mut().for_each(|f| f.step_hidden(STEP));
            walls.drain(field, true, &mut |d| unseen.toss(d));
            self.ahead = if self.unseen.any() { 0.0 } else { self.ahead + STEP };
            if self.ahead > SETTLE || !self.unseen.any() && !self.field.stirs() && !self.walls.fields().any(Field::stirs) {
                self.ahead = 0.0;
                self.field.reveal();
                self.walls.fields_mut().for_each(Field::reveal);
            }
        }
        self.hides()
    }

    /// How far what is in the air is behind the time it was given, s: less than a step.
    pub fn behind(&self) -> f32 {
        self.falls
    }

    /// The parcels in the air.
    pub fn flying(&self) -> &[drops::Drop] {
        self.drops.flying()
    }

    /// Liquid lying and flying, m3.
    pub fn volume(&self) -> f64 {
        self.field.volume() + self.walls.fields().map(Field::volume).sum::<f64>() + self.drops.volume() + self.unseen.volume()
    }
}

#[cfg(test)]
mod tests;