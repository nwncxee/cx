//! The draw seats: which part of the scene database sits in which slot of the renderer's tables, under which tenancy, and
//! the clocks that say the set moved. A part keeps its slot while it is drawn, because everything the renderer keeps of a draw
//! hangs off that number; the tenancy tells what was built for this part from what the last one left there.
//!
//! The game thread makes every call. In between, the route and stage workers read the lent columns while that thread waits
//! for them, and C# writes a slot's [`Gate`] but for its tenancy, a row from one thread at a time. The columns are of atomics, so
//! nothing here claims a row for itself.

use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicI32, AtomicU8};

use super::draw_recipe::MAX_RECIPES;
use super::kept::Kept;
use crate::graphics::tex_slots::shared::Cell;

/// `AlloyRenderer.MaxOwned`: the rows of every table of the renderer's that a slot numbers.
pub const MAX_SEATS: usize = 163_840;

/// `ObjFlag`, as C# numbers it.
pub const OBJ_TILE: u16 = 1 << 1;
pub const OBJ_STATIC: u16 = 1 << 2;

/// A row of the renderer's tables.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Slot(u32);

impl Slot {
    pub fn row(self) -> usize {
        self.0 as usize
    }

    pub fn number(self) -> i32 {
        self.0 as i32
    }
}

/// One seating: no two parts, nor one part twice, have the same. None is 0, so a row nobody wrote is nobody's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tenancy(i32);

impl Tenancy {
    fn next(self) -> Self {
        Self(match self.0.wrapping_add(1) {
            0 => 1,
            n => n,
        })
    }
}

/// What the route asks of a slot, in half a cache line. `enroll` is written here alone, who is kept out by the batches and the route,
/// the rest by C#.
#[repr(C, align(32))]
#[derive(Default)]
pub struct Gate {
    /// The epoch the slot's record was built under, and the frame it was last verified on.
    pub rec_gen: AtomicI32,
    pub rec_frame: AtomicI32,
    /// The tenancy the record was built for, and the one the slot is under.
    pub rec_enroll: AtomicI32,
    pub enroll: AtomicI32,
    pub tex_stale: AtomicU8,
    /// See [`Cooling`].
    pub out_strikes: AtomicU8,
    pub out_enroll: AtomicI32,
    pub out_until: AtomicI32,
}

/// A slot that was taken down and moved after all is kept out of the kept passes for a while, or for the rest of the area.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Cooling {
    /// The tenancy it is said of.
    pub enroll: i32,
    /// The frame it is let in again, 0 for one that is in.
    pub until: i32,
    /// How often it was kept out.
    pub strikes: u8,
}

impl Gate {
    #[inline]
    pub fn cooling(&self) -> Cooling {
        Cooling { enroll: self.out_enroll.get(), until: self.out_until.get(), strikes: self.out_strikes.get() }
    }

    #[inline]
    pub fn cool(&self, is: Cooling) {
        self.out_enroll.set(is.enroll);
        self.out_until.set(is.until);
        self.out_strikes.set(is.strikes);
    }
}

/// What C# reads and never writes.
#[repr(C)]
#[derive(Default)]
pub struct Books {
    /// One past the highest slot ever handed out.
    pub high: AtomicI32,
    pub live: AtomicI32,
    pub free: AtomicI32,
    /// How many of the free ones the last seating could choose from.
    pub avail: AtomicI32,
    pub tenancy: AtomicI32,
    pub seated: AtomicI32,
    pub released: AtomicI32,
    /// Parts that got no slot because the table was full, or what was free of it was kept for those before them.
    pub refused: AtomicI32,
    /// Seatings and releases since [`Seats::take_churn`], of still parts and of those that move.
    pub still: AtomicI32,
    pub movers: AtomicI32,
}

/// What a reader compares to learn that nothing it watches moved. C# moves them too, for what it changes itself.
#[repr(C)]
pub struct Clocks {
    /// Any change the draw order follows.
    pub set: AtomicI32,
    /// A still part came, went or was given another recipe: the area index is built again.
    pub still: AtomicI32,
    /// The same of a part that moves.
    pub movers: AtomicI32,
    /// The same of a part of a tile or a static object.
    pub scenery: AtomicI32,
    /// The same of a part of a static tile, unless it stands in for others.
    pub tiles: AtomicI32,
}

impl Clocks {
    fn new() -> Self {
        let one = || AtomicI32::new(1);
        Self { set: one(), still: one(), movers: one(), scenery: one(), tiles: one() }
    }
}

/// Where C# reads the seats in place. Nothing moves or grows while the table lives.
#[repr(C)]
pub struct SeatView {
    pub books: *const Books,
    pub clocks: *const Clocks,
    /// The part in each slot and the recipe it draws, -1 for none.
    pub part: *const AtomicI32,
    pub recipe: *const AtomicI32,
    pub gate: *const Gate,
    /// The free slots, the next to go last.
    pub free: *const AtomicI32,
    /// The slots of a recipe, the last seated first: a head per recipe, and the slot behind each.
    pub first: *const AtomicI32,
    pub next: *const AtomicI32,
    pub slots: i32,
    pub recipes: i32,
}

/// What the seats ask of the scene database. A part they ask about is one it has.
pub trait Homes {
    /// The object a part's column names: its row, whether it lives under that id, and its flags.
    fn object_of(&self, part: usize) -> Home;
    fn seat_of(&self, part: usize) -> i32;
    fn set_seat(&mut self, part: usize, slot: i32);
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Home {
    pub object: usize,
    pub lives: bool,
    pub flags: u16,
}

impl Home {
    /// Whether its parts move: by its flags alone, as the draw order asks it.
    fn moves(self) -> bool {
        self.flags & OBJ_STATIC == 0
    }
}

/// What of the world a seat belongs to, as it was when the part sat down: at the release its object may be another.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Kind {
    /// Of a static object, or of none that can be named.
    still: bool,
    scenery: bool,
    tile: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Seated {
    /// The part sat there already and draws the same.
    Kept(Slot),
    /// It sat there and drew `was`.
    Changed { slot: Slot, was: i32, still: bool },
    New { slot: Slot, still: bool },
    /// The table is full.
    Refused,
}

/// A part that lost its slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Vacated {
    pub slot: Slot,
    pub still: bool,
}

/// Who had the most seatings and releases since that was last asked.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct Churn {
    /// The objects, and how many each; -1 for none.
    pub object: [i32; 3],
    pub times: [i32; 3],
}

/// The table's counts, for a check that puts them back.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct Counts {
    pub high: i32,
    pub live: i32,
    pub free: i32,
    pub avail: i32,
}

/// Rows of each table, fewer in a test.
#[derive(Clone, Copy, Debug)]
pub struct Sizes {
    pub slots: usize,
    pub recipes: usize,
    pub parts: usize,
    pub objects: usize,
}

/// The slots of what moves, in no order that means anything but that it is always the same one.
pub struct Movers {
    slots: Kept<[i32]>,
    /// Where each slot stands among them, -1 for one that is not there.
    at: Vec<i32>,
    count: Kept<i32>,
}

impl Movers {
    fn new(n: usize) -> Self {
        Self { slots: Kept::all(0, n), at: vec![-1; n], count: Kept::new(0) }
    }

    pub fn count(&self) -> usize {
        *self.count as usize
    }

    pub fn lent_count(&self) -> *const i32 {
        self.count.lent()
    }

    pub fn at(&self, k: usize) -> usize {
        self.slots[k] as usize
    }

    pub fn lent(&self) -> *const i32 {
        self.slots.lent()
    }

    pub fn set(&mut self, slot: usize, moves: bool) {
        let at = self.at[slot];
        if moves && at < 0 {
            self.at[slot] = *self.count;
            self.slots[*self.count as usize] = slot as i32;
            *self.count += 1;
        } else if !moves && at >= 0 {
            *self.count -= 1;
            let last = self.slots[*self.count as usize];
            self.slots[at as usize] = last;
            self.at[last as usize] = at;
            self.at[slot] = -1;
        }
    }

    pub fn clear(&mut self) {
        for k in 0..self.count() {
            self.at[self.slots[k] as usize] = -1;
        }
        *self.count = 0;
    }
}

pub struct Seats {
    books: Arc<Books>,
    clocks: Arc<Clocks>,
    part: Arc<[AtomicI32]>,
    recipe: Arc<[AtomicI32]>,
    gate: Arc<[Gate]>,
    free: Arc<[AtomicI32]>,
    first: Arc<[AtomicI32]>,
    next: Arc<[AtomicI32]>,
    prev: Vec<i32>,
    /// The recipe whose chain a slot is in, -1 for none.
    chain: Vec<i32>,
    kind: Vec<Kind>,
    /// Parts that stand in for a chunk of tiles.
    proxy: Vec<bool>,
    by_object: Vec<i32>,
    movers: Movers,
}

fn column(n: usize, v: i32) -> Arc<[AtomicI32]> {
    (0..n).map(|_| AtomicI32::new(v)).collect()
}

fn tick(clock: &AtomicI32) {
    clock.set(clock.get().wrapping_add(1));
}

impl Seats {
    pub fn new(n: Sizes) -> Self {
        let seats = Self {
            books: Arc::default(),
            clocks: Arc::new(Clocks::new()),
            part: column(n.slots, -1),
            recipe: column(n.slots, -1),
            gate: (0..n.slots).map(|_| Gate::default()).collect(),
            free: column(n.slots, 0),
            first: column(n.recipes.min(MAX_RECIPES), -1),
            next: column(n.slots, -1),
            prev: vec![-1; n.slots],
            chain: vec![-1; n.slots],
            kind: vec![Kind::default(); n.slots],
            proxy: vec![false; n.parts],
            by_object: vec![0; n.objects],
            movers: Movers::new(n.slots),
        };
        seats.books.tenancy.set(1);
        seats
    }

    pub fn view(&self) -> SeatView {
        SeatView {
            books: Arc::as_ptr(&self.books),
            clocks: Arc::as_ptr(&self.clocks),
            part: self.part.as_ptr(),
            recipe: self.recipe.as_ptr(),
            gate: self.gate.as_ptr(),
            free: self.free.as_ptr(),
            first: self.first.as_ptr(),
            next: self.next.as_ptr(),
            slots: self.part.len() as i32,
            recipes: self.first.len() as i32,
        }
    }

    pub fn books(&self) -> &Books {
        &self.books
    }

    pub fn clocks(&self) -> &Clocks {
        &self.clocks
    }

    /// Who moves, as each was when it sat down or changed what it draws. The draw order throws out one that no longer does.
    pub fn movers(&self) -> &Movers {
        &self.movers
    }

    pub fn movers_mut(&mut self) -> &mut Movers {
        &mut self.movers
    }

    pub fn parts(&self) -> usize {
        self.proxy.len()
    }

    pub fn high(&self) -> usize {
        self.books.high.get() as usize
    }

    /// Seats that nobody has.
    pub fn room(&self) -> usize {
        self.part.len().saturating_sub(self.books.live.get() as usize)
    }

    /// The part and the recipe of a slot, -1 each for a free one.
    pub fn tenant(&self, slot: usize) -> (i32, i32) {
        (self.part[slot].get(), self.recipe[slot].get())
    }

    pub fn recipe_at(&self, slot: Slot) -> i32 {
        self.recipe[slot.row()].get()
    }

    pub fn tenancy(&self, slot: Slot) -> Tenancy {
        Tenancy(self.gate[slot.row()].enroll.get())
    }

    /// The slot `part` sits in, by both of them.
    pub fn held(&self, db: &impl Homes, part: usize) -> Option<Slot> {
        let slot = usize::try_from(db.seat_of(part)).ok()?;
        (self.part.get(slot)?.get() == part as i32).then_some(Slot(slot as u32))
    }

    /// Whether `part` stands in for a chunk of tiles: the tiles' clock is not moved for it.
    pub fn stand_in(&mut self, part: usize, does: bool) {
        if let Some(p) = self.proxy.get_mut(part) {
            *p = does;
        }
    }

    fn kind_of(&self, db: &impl Homes, part: usize) -> (Home, Kind) {
        let home = db.object_of(part);
        let has = |bits| home.lives && home.flags & bits == bits;
        let kind = Kind {
            still: !home.lives || has(OBJ_STATIC),
            scenery: has(OBJ_TILE) || has(OBJ_STATIC),
            tile: has(OBJ_TILE | OBJ_STATIC) && !self.proxy[part],
        };
        (home, kind)
    }

    fn moved(&self, k: Kind) {
        let c = &self.clocks;
        tick(&c.set);
        tick(if k.still { &c.still } else { &c.movers });
        if k.scenery {
            tick(&c.scenery);
        }
        if k.tile {
            tick(&c.tiles);
        }
    }

    fn churned(&mut self, home: Home, k: Kind) {
        if let Some(n) = self.by_object.get_mut(home.object).filter(|_| home.lives) {
            *n = n.wrapping_add(1);
        }
        tick(if k.still { &self.books.still } else { &self.books.movers });
    }

    /// Counts a part that gets no slot, though one may be free: it is another's.
    pub fn turn_away(&self) {
        tick(&self.books.refused);
    }

    /// Gives `part` a slot to draw `recipe` in, the one it has if it has one.
    pub fn seat(&mut self, db: &mut impl Homes, part: usize, recipe: i32) -> Seated {
        if part >= self.proxy.len() {
            return Seated::Refused;
        }
        if let Some(slot) = self.held(db, part) {
            let was = self.recipe_at(slot);
            if was == recipe {
                return Seated::Kept(slot);
            }
            self.draw(slot, recipe);
            let (home, kind) = self.kind_of(db, part);
            self.movers.set(slot.row(), home.moves());
            self.moved(kind);
            let still = kind.still;
            return Seated::Changed { slot, was, still };
        }
        let Some(slot) = self.take() else {
            self.turn_away();
            return Seated::Refused;
        };
        let i = slot.row();
        let next = Tenancy(self.books.tenancy.get()).next();
        self.books.tenancy.set(next.0);
        self.gate[i].enroll.set(next.0);
        self.part[i].set(part as i32);
        self.draw(slot, recipe);
        db.set_seat(part, slot.number());
        tick(&self.books.seated);
        let (home, kind) = self.kind_of(db, part);
        self.kind[i] = kind;
        self.movers.set(i, home.moves());
        self.churned(home, kind);
        self.moved(kind);
        Seated::New { slot, still: kind.still }
    }

    /// What `part` draws by `recipe`, which it may have drawn already, changed in place: every clock that watches it moves.
    /// Whether it is a still one.
    pub fn retold(&mut self, db: &impl Homes, part: usize, recipe: i32) -> bool {
        let Some(slot) = self.held(db, part) else { return false };
        self.draw(slot, recipe);
        let (home, kind) = self.kind_of(db, part);
        self.movers.set(slot.row(), home.moves());
        self.moved(kind);
        kind.still
    }

    /// Takes `part` out of its slot. None when it had none, or the slot is another's.
    pub fn release(&mut self, db: &mut impl Homes, part: usize) -> Option<Vacated> {
        if part >= self.proxy.len() {
            return None;
        }
        let held = self.held(db, part);
        db.set_seat(part, -1);
        let slot = held?;
        let i = slot.row();
        self.vacate(i);
        let b = &self.books;
        let free = b.free.get();
        if let Some(at) = self.free.get(free as usize) {
            at.set(slot.number());
            b.free.set(free + 1);
        }
        b.live.set((b.live.get() - 1).max(0));
        tick(&b.released);
        let kind = core::mem::take(&mut self.kind[i]);
        self.churned(db.object_of(part), kind);
        self.moved(kind);
        Some(Vacated { slot, still: kind.still })
    }

    /// A free slot, the last given back first, else the next never used.
    fn take(&mut self) -> Option<Slot> {
        let b = &self.books;
        if b.live.get() as usize >= self.part.len() {
            return None;
        }
        let free = b.free.get();
        let slot = if free > 0 {
            b.free.set(free - 1);
            self.free[free as usize - 1].get()
        } else {
            let high = b.high.get();
            if high as usize >= self.part.len() {
                return None;
            }
            b.high.set(high + 1);
            high
        };
        b.avail.set(b.free.get());
        b.live.set(b.live.get() + 1);
        Some(Slot(slot as u32))
    }

    fn vacate(&mut self, i: usize) {
        self.unlink(i);
        self.part[i].set(-1);
        self.recipe[i].set(-1);
        self.movers.set(i, false);
    }

    fn draw(&mut self, slot: Slot, recipe: i32) {
        let i = slot.row();
        self.recipe[i].set(recipe);
        if self.chain[i] == recipe {
            return;
        }
        self.unlink(i);
        if let Some(first) = usize::try_from(recipe).ok().and_then(|r| self.first.get(r)) {
            let head = first.get();
            self.chain[i] = recipe;
            self.next[i].set(head);
            if head >= 0 {
                self.prev[head as usize] = i as i32;
            }
            first.set(i as i32);
        }
    }

    fn unlink(&mut self, i: usize) {
        let r = core::mem::replace(&mut self.chain[i], -1);
        if r < 0 {
            return;
        }
        let (before, after) = (core::mem::replace(&mut self.prev[i], -1), self.next[i].get());
        match usize::try_from(before) {
            Ok(b) => self.next[b].set(after),
            Err(_) => self.first[r as usize].set(after),
        }
        if after >= 0 {
            self.prev[after as usize] = before;
        }
        self.next[i].set(-1);
    }

    /// Who came and went most since the last call; every count starts again.
    pub fn take_churn(&mut self) -> Churn {
        let mut c = Churn { object: [-1; 3], times: [0; 3] };
        self.books.still.set(0);
        self.books.movers.set(0);
        for (o, n) in self.by_object.iter_mut().enumerate() {
            let n = core::mem::take(n);
            if n == 0 {
                continue;
            }
            if let Some(at) = (0..3).find(|&t| c.object[t] < 0 || c.times[t] < n) {
                c.object[at..].rotate_right(1);
                c.times[at..].rotate_right(1);
                (c.object[at], c.times[at]) = (o as i32, n);
            }
        }
        c
    }

    /// Puts the counts back as they were, and empties every slot taken since. Which slots were free is not known any more:
    /// the lowest empty ones are, and the lowest of all goes first. For a check on a live table.
    pub fn put_back(&mut self, was: Counts) {
        for i in 0..self.high() {
            if i as i32 >= was.high || self.part[i].get() >= 0 {
                self.vacate(i);
                self.gate[i].enroll.set(0);
            }
        }
        self.count(was);
        let empty: Vec<usize> = (0..self.high()).filter(|&i| self.part[i].get() < 0).take(self.books.free.get() as usize).collect();
        self.books.free.set(empty.len() as i32);
        for (at, &i) in self.free.iter().zip(empty.iter().rev()) {
            at.set(i as i32);
        }
        self.books.seated.set(0);
        self.books.released.set(0);
        tick(&self.clocks.still);
        tick(&self.clocks.movers);
    }

    /// Says how many slots there are of each kind. For a check that plays a table of another size.
    pub fn count(&self, n: Counts) {
        let cap = self.part.len() as i32;
        let b = &self.books;
        b.high.set(n.high.clamp(0, cap));
        b.live.set(n.live.clamp(0, cap));
        b.free.set(n.free.clamp(0, cap));
        b.avail.set(n.avail.clamp(0, cap));
    }

    /// Writes a slot's part and recipe and nothing else. For a check that stages a slot nobody was seated in.
    pub fn name(&self, slot: usize, part: i32, recipe: i32) {
        if let (Some(p), Some(r)) = (self.part.get(slot), self.recipe.get(slot)) {
            p.set(part);
            r.set(recipe);
        }
    }

    /// The first thing that does not hold among slots `from..to`, in words. For the audit and the tests.
    pub fn wrong(&self, db: &impl Homes, from: usize, to: usize) -> Option<(usize, &'static str)> {
        (from..to.min(self.high())).find_map(|i| {
            let (part, recipe) = self.tenant(i);
            let chain = self.chain[i];
            let why = if part < 0 {
                if recipe >= 0 || chain >= 0 { "a free slot still draws" } else { return None }
            } else if part as usize >= self.proxy.len() || db.seat_of(part as usize) != i as i32 {
                "its part does not sit there"
            } else if self.gate[i].enroll.get() == 0 {
                "it has no tenancy"
            } else if chain != recipe {
                "it is in another recipe's chain"
            } else {
                let (before, after) = (self.prev[i], self.next[i].get());
                let at = |r: i32| usize::try_from(r).ok();
                let back = at(before).map_or(self.first[chain as usize].get(), |b| self.next[b].get());
                let forth = at(after).map_or(i as i32, |a| self.prev[a]);
                if back != i as i32 || forth != i as i32 { "its chain is cut" } else { return None }
            };
            Some((i, why))
        })
    }

    /// Whether the `k`th of the free slots is one: in the table, and nobody's.
    pub fn is_free(&self, k: usize) -> bool {
        self.free.get(k).is_some_and(|s| (0..self.books.high.get()).contains(&s.get()) && self.part[s.get() as usize].get() < 0)
    }

    /// Slots neither taken nor free: each is one that nobody can ever have again.
    pub fn lost(&self) -> i32 {
        let b = &self.books;
        b.high.get() - b.live.get() - b.free.get()
    }
}

#[cfg(test)]
mod tests;
