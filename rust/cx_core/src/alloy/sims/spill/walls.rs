//! The film on the walls. A wall is a [`Field`] stood up: its cells lie to the right along it and up, its heights are how
//! far something stands out of it. One serves every wall that faces about the same way. What runs down one gathers on the
//! ground before it, or falls from its edge.

use alloc::vec::Vec;

use super::drops::{Drop, Splat};
use super::field::{Field, Floor, PAGES_MAX, FLOOR_PAGES, SheetAsk, Shown, CELL, CELLS, WALLS_MAX, WALL_PAGES};
use super::table::Matter;

/// Walls that face this alike, as the cosine between them, are one.
const ALIKE: f32 = 0.94;
/// How far from its origin a wall keeps its places to a hundredth of a millimetre, m.
const REACH: f32 = 60.0;
/// What runs off a wall this close over the ground lands there, m.
const FOOT: f32 = 0.08;

/// Where a wall's cells are in the world.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Frame {
    pub origin: [f32; 3],
    /// The way out of it, level; both 0 for the ground.
    pub over: [f32; 2],
}

impl Frame {
    /// To the right along it, up, and out.
    pub fn local(&self, p: [f32; 3]) -> [f32; 3] {
        self.way(core::array::from_fn(|k| p[k] - self.origin[k]))
    }

    /// The same of a direction.
    pub fn way(&self, d: [f32; 3]) -> [f32; 3] {
        if self.over == [0.0; 2] { d } else { [d[1] * self.over[0] - d[0] * self.over[1], d[2], d[0] * self.over[0] + d[1] * self.over[1]] }
    }

    /// The way back, of a direction.
    pub fn turned(&self, d: [f32; 3]) -> [f32; 3] {
        let [x, y] = self.over;
        if self.over == [0.0; 2] { d } else { [d[2] * x - d[0] * y, d[2] * y + d[0] * x, d[1]] }
    }

    pub fn world(&self, p: [f32; 3]) -> [f32; 3] {
        let d = self.turned(p);
        core::array::from_fn(|k| d[k] + self.origin[k])
    }
}

struct Wall {
    frame: Frame,
    field: Field,
}

#[derive(Default)]
pub struct Walls {
    matter: Vec<Matter>,
    all: Vec<Wall>,
}

impl Walls {
    pub(super) fn set_matter(&mut self, matter: Vec<Matter>) {
        (self.matter, self.all) = (matter, Vec::new());
    }

    /// Everything on them goes. The walls stay, so that each keeps its slots.
    pub(super) fn clear(&mut self) {
        self.all.iter_mut().for_each(|w| w.field.clear());
    }

    /// The wall that a point with `out` as the way out of it is on; none when there is no room for one more.
    pub(super) fn at(&mut self, at: [f32; 3], out: [f32; 3]) -> Option<usize> {
        let l = crate::math::scalar::sqrt_f32(out[0] * out[0] + out[1] * out[1]);
        if !(l > 0.5) || !at.iter().all(|v| v.is_finite()) {
            return None;
        }
        let over = [out[0] / l, out[1] / l];
        let near = |w: &Wall| {
            let c = over[0] * w.frame.over[0] + over[1] * w.frame.over[1];
            (c > ALIKE && w.frame.local(at).iter().all(|v| v.abs() < REACH)).then_some(c)
        };
        let best = self.all.iter().enumerate().filter_map(|(i, w)| Some((i, near(w)?))).max_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((i, _)) = best {
            return Some(i);
        }
        let new = Wall { frame: Frame { origin: at, over }, field: Field::on_a_wall(self.matter.clone()) };
        if self.all.len() < WALLS_MAX {
            self.all.push(new);
            return Some(self.all.len() - 1);
        }
        let i = self.all.iter().position(|w| w.field.idle())?;
        self.all[i] = new;
        Some(i)
    }

    pub(super) fn frame(&self, i: usize) -> Frame {
        self.all.get(i).map_or(Frame::default(), |w| w.frame)
    }

    /// Has the wall round a point captured.
    pub(super) fn want(&mut self, at: [f32; 3], out: [f32; 3]) {
        if let Some(i) = self.at(at, out) {
            let w = &mut self.all[i];
            let [x, y, z] = w.frame.local(at);
            w.field.want([x, y], z);
        }
    }

    /// Lays a splat on its wall; false while that is still to be captured.
    pub(super) fn lay(&mut self, s: &Splat, hides: bool) -> bool {
        let Some(w) = self.all.get_mut(s.wall) else { return true };
        let z = match w.field.floor(s.at, s.out + 0.02) {
            Floor::Unknown => {
                w.field.want(s.at, s.out);
                return false;
            }
            // its own relief, or something thin before it
            Floor::At(z) if (z - s.out).abs() < 0.15 => z,
            _ => s.out,
        };
        w.field.hides = hides;
        w.field.lay(s.at, z, s.along, s.long, s.wide, s.volume, s.speed, s.row);
        w.field.hides = false;
        true
    }

    pub(super) fn fields(&self) -> impl Iterator<Item = &Field> {
        self.all.iter().map(|w| &w.field)
    }

    pub(super) fn fields_mut(&mut self) -> impl Iterator<Item = &mut Field> {
        self.all.iter_mut().map(|w| &mut w.field)
    }

    /// What ran off the walls: onto the ground before them, or into `air`.
    pub(super) fn drain(&mut self, floor: &mut Field, hides: bool, air: &mut dyn FnMut(Drop)) {
        for w in &mut self.all {
            for f in w.field.falls.drain(..) {
                let at = w.frame.world([(f.cell[0] as f32 + 0.5) * CELL, (f.cell[1] as f32 + 0.5) * CELL, f.out + 0.015]);
                match floor.floor([at[0], at[1]], at[2] + 0.1) {
                    Floor::At(z) if (at[2] - z).abs() < FOOT => {
                        floor.hides = hides;
                        floor.lay([at[0], at[1]], z, w.frame.over, 0.014, 0.014, f.volume, [0.0; 2], f.row);
                        floor.hides = false;
                    }
                    _ => air(Drop { at, speed: [0.0; 3], volume: f.volume, row: f.row, second: true, ..Drop::NONE }),
                }
            }
        }
    }

    pub(super) fn take_ask(&mut self) -> Option<SheetAsk> {
        self.all.iter_mut().enumerate().find_map(|(i, w)| {
            let a = w.field.take_ask()?;
            Some(SheetAsk { id: a.id | (i as u32 + 1) << 24, origin: w.frame.origin, over: w.frame.over, ..a })
        })
    }

    /// A capture of a wall came back.
    pub(super) fn land(&mut self, id: u32, depth: Option<&[f32]>, floor: &Field) -> bool {
        let (i, id) = ((id >> 24) as usize, id & 0xFF_FFFF);
        let Some(w) = i.checked_sub(1).and_then(|i| self.all.get_mut(i)) else { return false };
        if !w.field.land_sheet(id, depth, &[], &[]) {
            return false;
        }
        let frame = w.frame;
        w.field.foot(id, &|x, y, out| {
            let at = frame.world([x, y, out + 0.035]);
            match floor.floor([at[0], at[1]], at[2]) {
                Floor::At(z) if z < at[2] + 0.5 => Some(z - frame.origin[2]),
                _ => None,
            }
        });
        true
    }
}

/// The field a slot of the renderer's is of, and which page there. The ground's come first.
fn split(slot: usize) -> (Option<usize>, usize) {
    match slot.checked_sub(FLOOR_PAGES) {
        Some(k) => (Some(k / WALL_PAGES), k % WALL_PAGES),
        None => (None, slot),
    }
}

impl super::Spill {
    fn paged(&self, slot: usize) -> Option<(&Field, usize, Frame)> {
        match split(slot) {
            (None, i) => Some((&self.field, i, Frame::default())),
            (Some(w), i) => self.walls.all.get(w).map(|w| (&w.field, i, w.frame)),
        }
    }

    fn paged_mut(&mut self, slot: usize) -> Option<(&mut Field, usize)> {
        match split(slot) {
            (None, i) => Some((&mut self.field, i)),
            (Some(w), i) => self.walls.all.get_mut(w).map(|w| (&mut w.field, i)),
        }
    }

    pub const fn slots(&self) -> usize {
        PAGES_MAX
    }

    /// The least corner of the page in a slot and what it lies on; none where there is none.
    pub fn page_corner(&self, slot: usize) -> Option<([f32; 2], Frame)> {
        let (f, i, frame) = self.paged(slot)?;
        Some((f.page_corner(i)?, frame))
    }

    /// The slots to show in this turn, those that want it most first, into `out`; no more than it has room for.
    pub fn due(&mut self, out: &mut Vec<usize>, most: usize) {
        self.field.wait();
        self.walls.fields_mut().for_each(Field::wait);
        out.clear();
        out.extend((0..self.slots()).filter(|&s| self.urges(s) > 0));
        out.sort_unstable_by_key(|&s| core::cmp::Reverse(self.urges(s)));
        out.truncate(most);
    }

    fn urges(&self, slot: usize) -> u32 {
        self.paged(slot).map_or(0, |(f, i, _)| f.urges(i))
    }

    /// See [`Field::show`].
    pub fn show(&mut self, slot: usize, out: &mut [Shown; CELLS]) -> Option<[f32; 2]> {
        let (f, i) = self.paged_mut(slot)?;
        f.show(i, out)
    }

    /// Has every page shown again though nothing changed.
    pub fn again(&mut self) {
        for slot in 0..self.slots() {
            if let Some((f, i)) = self.paged_mut(slot) {
                f.again(i);
            }
        }
    }
}
