use super::*;
use crate::alloy::db::arena::shared::{Seen as Range, Shared as Arena};
use crate::alloy::db::arena::layout::Fmt;
use crate::alloy::db::recipes::Recipes;
use crate::alloy::db::seats::{Home, Homes, Sizes};
use alloc::vec::Vec;

/// Slots, parts and objects; every fourth object moves, the others are still.
pub const N: usize = 24;
pub const RECIPES: usize = 6;

/// Every table the order reads, a part an object.
pub struct World {
    pub seats: Seats,
    pub grid: BoxGrid,
    pub order: Order,
    pub db: Db,
    pub at: Tables,
    pub recipes: Recipes,
    _arena: Arena,
}

pub struct Db {
    pub seat: Kept<[i32]>,
    part_obj: Kept<[u32]>,
    pub flags: Kept<[u16]>,
}

impl Homes for Db {
    fn object_of(&self, part: usize) -> Home {
        Home { object: part, lives: true, flags: self.flags[part] }
    }
    fn seat_of(&self, part: usize) -> i32 {
        self.seat[part]
    }
    fn set_seat(&mut self, part: usize, slot: i32) {
        self.seat[part] = slot;
    }
}

/// C#'s columns.
pub struct Tables {
    pub held: Kept<[isize]>,
    pub cls: Kept<[u8]>,
    pub wash: Kept<[u8]>,
    pub two_sided: Kept<[u8]>,
    pub lit: Kept<[u8]>,
    pub texture: Kept<[i32]>,
    pub feat: Kept<[[f32; 4]]>,
    pub bone: Kept<[i32]>,
    pub bounds: Kept<[Bounds]>,
}

impl World {
    pub fn new() -> Self {
        let at = Tables {
            held: Kept::all(0, N),
            cls: Kept::all(0, N),
            wash: Kept::all(0, N),
            two_sided: Kept::all(0, N),
            lit: Kept::all(0, N),
            texture: Kept::all(0, N),
            feat: Kept::all([0.0; 4], N),
            bone: Kept::all(-1, N),
            bounds: Kept::all(Bounds { min: [0.0; 3], max: [1.0; 3] }, N),
        };
        let db = Db { seat: Kept::all(-1, N), part_obj: Kept::all(0, N), flags: Kept::all(OBJ_STATIC, N) };
        let mut db = db;
        for o in 0..N {
            db.part_obj[o] = o as u32;
            if o % 4 == 0 {
                db.flags[o] = 0;
            }
        }
        let recipes = Recipes::new();
        let arena = Arena::default();
        // recipe r draws range r + 1, of format r % 4; the skinned formats wear a skeleton
        for r in 0..RECIPES {
            let c = recipes.lent();
            c.range[r].set(r as i32 + 1);
            c.flags[r].set(if r % 2 == 1 { SKINNED } else { 0 });
            arena.row_made(r + 1).write(&Range { id: r as u32 + 1, fmt: Fmt::of(r as u8 % 4), ..Range::default() });
        }
        let scene = Scene { part_obj: db.part_obj.lent(), obj_flags: db.flags.lent(), parts: N, objects: N };
        // SAFETY: all of it lives as long as the world.
        let order = unsafe { Order::over(N, scene, recipes.lent().view(), &raw const *arena) };
        let seats = Seats::new(Sizes { slots: N, recipes: RECIPES, parts: N, objects: N });
        Self { seats, grid: BoxGrid::new(N, false), order, db, at, recipes, _arena: arena }
    }

    /// `part` sits down, as the fold and C#'s columns have it.
    pub fn sit(&mut self, part: usize, recipe: i32, cls: u8) -> usize {
        self.seats.seat(&mut self.db, part, recipe);
        let i = self.db.seat[part] as usize;
        self.at.held[i] = part as isize + 2;
        self.at.cls[i] = cls;
        i
    }

    pub fn go(&mut self, part: usize) {
        if let Some(gone) = self.seats.release(&mut self.db, part) {
            self.at.held[gone.slot.row()] = 0;
            self.still_moved();
        }
    }

    /// A class or another term of a key moved.
    pub fn told(&self) {
        let set = &self.seats.clocks().set;
        set.set(set.get() + 1);
    }

    pub fn still_moved(&mut self) {
        self.order.books.still_keys += 1;
    }

    pub fn step(&mut self, features: i32) -> Built {
        let slots = Slots {
            held: self.at.held.lent(),
            cls: self.at.cls.lent(),
            wash: self.at.wash.lent(),
            two_sided: self.at.two_sided.lent(),
            lit: self.at.lit.lent(),
            texture: self.at.texture.lent(),
            feat: self.at.feat.lent(),
            bone: self.at.bone.lent(),
            bounds: self.at.bounds.lent(),
        };
        // SAFETY: every column has a row for each slot.
        unsafe { self.order.step(&mut self.seats, &mut self.grid, &slots, features) }
    }

    /// What the order is, asked of every table as simply as can be.
    fn simply(&self, features: i32) -> Vec<i32> {
        let mut all: Vec<_> = (0..N)
            .filter(|&i| self.at.held[i] != 0)
            .map(|i| {
                let (_, r) = self.seats.tenant(i);
                let feat = self.at.feat[i][0] as i32;
                let feat = if self.at.bone[i] >= 0 && feat < CONTENT { SKIN } else { feat };
                let key = (self.at.lit[i], self.at.two_sided[i], self.recipes.lent().range[r as usize].get() - 1 & 3);
                (self.at.cls[i], self.at.wash[i].min(3), key, feat.clamp(0, features - 1), self.at.texture[i], i as i32)
            })
            .collect();
        all.sort();
        all.into_iter().map(|k| k.5).collect()
    }

    pub fn sound(&self, features: i32) {
        let (o, b) = (&self.order, self.order.books());
        assert_eq!(o.order(), self.simply(features));
        for (k, &i) in o.order().iter().enumerate() {
            assert_eq!(o.rank[i as usize], k as i32);
        }
        let moves = |i: &i32| self.db.flags[self.seats.tenant(*i as usize).0 as usize] & OBJ_STATIC == 0;
        let moving: Vec<i32> = o.order().iter().copied().filter(moves).collect();
        assert_eq!(o.moving[..b.moving as usize], moving);
        for c in 0..CLASSES {
            let run = &o.order()[b.from[c] as usize..b.to[c] as usize];
            assert!(run.iter().all(|&i| usize::from(self.at.cls[i as usize]) == c), "class {c}");
        }
        assert_eq!((b.from[0], b.to[CLASSES - 1]), (0, b.count));
        let skinned = |i: &i32| self.seats.tenant(*i as usize).1 % 2 == 1;
        let mut wear: Vec<i32> = o.skinned[..b.skinned as usize].to_vec();
        wear.sort();
        let mut all: Vec<i32> = o.order().iter().copied().filter(skinned).collect();
        all.sort();
        assert_eq!(wear, all);
        assert_eq!(b.lit as usize, o.order().iter().filter(|&&i| self.at.lit[i as usize] != 0).count());
    }
}

#[test]
fn each_term_of_the_key_outranks_those_behind_it() {
    let mut w = World::new();
    // two seats that differ in one term and, the other way about, in every one behind it
    let set: [fn(&mut Tables, usize, bool); 7] = [
        |t, i, on| t.cls[i] = u8::from(on),
        |t, i, on| t.wash[i] = if on { 9 } else { 2 },
        |t, i, on| t.lit[i] = on.into(),
        |t, i, on| t.two_sided[i] = on.into(),
        |_, _, _| (),
        |t, i, on| t.feat[i][0] = if on { 7.0 } else { 6.0 },
        |t, i, on| t.texture[i] = if on { 16_383 } else { 16_382 },
    ];
    for term in 0..set.len() {
        for (k, f) in set.iter().enumerate() {
            f(&mut w.at, 0, k >= term && k == term);
            f(&mut w.at, 1, k > term);
        }
        let recipe = |first: bool| i32::from(term < 4 && !first || term == 4 && first) * 2;
        for (part, first) in [(1, true), (2, false)] {
            w.seats.seat(&mut w.db, part, recipe(first));
            w.at.held[part - 1] = 1;
        }
        for features in [100, PACKED, PACKED + 1] {
            w.still_moved();
            w.told();
            w.step(features);
            assert_eq!(w.order.order(), [1, 0], "term {term} of {features} features");
        }
    }
}

#[test]
fn a_mover_is_merged_into_what_stands() {
    let mut w = World::new();
    for p in 1..12 {
        w.sit(p, p as i32 % 6, p as u8 % 6);
    }
    assert_eq!((w.step(9), w.step(9), w.order.books().merged), (Built::Whole, Built::Stands, 0));
    assert_eq!((w.grid.counts().filed, w.order.books().boxless), (9, 0));
    w.sound(9);
    w.sit(12, 1, 0);
    assert_eq!((w.step(9), w.order.books().merged), (Built::Movers, 1));
    w.sound(9);
    // a mover changes its class: its seat is where it was
    let slot = w.db.seat[4] as usize;
    w.at.cls[slot] = 2;
    w.told();
    assert_eq!((w.step(9), w.order.books().merged), (Built::Classes, 2));
    w.sound(9);
    // a still one's needs every key again, though the clocks speak of movers alone; and so do other features
    w.at.cls[w.db.seat[5] as usize] = 0;
    w.still_moved();
    w.sit(16, 3, 1);
    assert_eq!((w.step(9), w.order.books().merged), (Built::Movers, 2));
    w.sound(9);
    w.told();
    assert_eq!((w.step(10), w.order.books().merged), (Built::Classes, 2));
    // one that stands still from now on is no mover, and is in the order again once a still one's key moved
    w.db.flags[16] = OBJ_STATIC;
    w.go(12);
    w.sit(12, 1, 0);
    w.step(10);
    w.sound(10);
}

/// The fold gives a seat before C# has written its columns, and a line that throws leaves them for the next frame. A pass may come between,
/// which merges the movers, or sorts everybody (`whole`): here it has, and part 4 waits in the seat.
fn late(whole: bool) -> (World, usize) {
    let mut w = World::new();
    w.sit(1, 0, 0);
    w.step(8);
    let i = w.sit(4, 0, 0);
    w.at.held[i] = 0;
    if whole {
        w.still_moved();
    }
    let merged = w.order.books().merged;
    w.step(8);
    assert_eq!((w.order.books().count, w.order.books().merged - merged), (1, i32::from(!whole)));
    w.told();
    (w, i)
}

#[test]
fn a_mover_whose_columns_come_a_pass_late_is_drawn() {
    for whole in [false, true] {
        let (mut w, i) = late(whole);
        w.step(8);
        assert_eq!((w.order.books().count, w.seats.movers().count()), (1, 1), "nothing of it is drawn before they are there");
        w.at.held[i] = 6;
        w.told();
        w.step(8);
        assert_eq!((w.order.books().count, w.order.books().moving), (2, 1), "seat {i} is held");
        w.sound(8);
    }
}

/// Whoever goes, or stands from now on, is no mover, written or not.
fn is_no_mover_after(what: impl Fn(&mut World)) {
    for whole in [false, true] {
        let (mut w, _) = late(whole);
        what(&mut w);
        w.step(8);
        assert_eq!((w.order.books().count, w.seats.movers().count()), (1, 0));
    }
}

#[test]
fn a_late_mover_that_goes_is_none() {
    is_no_mover_after(|w| w.go(4));
}

#[test]
fn a_late_mover_that_stands_from_now_on_is_none() {
    is_no_mover_after(|w| w.db.flags[4] = OBJ_STATIC);
}

#[test]
fn a_part_that_is_nowhere_is_in_every_query_and_a_wall_in_its_cell() {
    let mut w = World::new();
    for p in 1..8 {
        w.sit(p, 0, 0);
    }
    w.at.bounds[0] = Bounds::default();
    w.at.bounds[1] = Bounds { min: [0.0; 3], max: [f32::NAN, 1.0, 1.0] };
    w.at.bounds[2] = Bounds { min: [5.0, 0.0, 0.0], max: [5.0, 9.0, 3.0] };
    w.step(9);
    let g = w.grid.counts();
    assert_eq!((g.unboxed, g.filed, w.order.books().boxless), (2, 4, 1));
}

/// Parts come, go, change class and stop moving; the order is held to one made from nothing.
#[test]
fn a_long_session_draws_what_is_there() {
    let mut w = World::new();
    let mut seed = 0x9e37_79b9_u32;
    let mut roll = move |n: u32| {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed % n
    };
    for round in 0..if cfg!(miri) { 10 } else { 4000 } {
        for _ in 0..roll(4) {
            let part = roll(N as u32) as usize;
            let slot = usize::try_from(w.db.seat[part]).ok();
            match (slot, roll(5)) {
                (None, _) => {
                    let i = w.sit(part, roll(RECIPES as u32) as i32, roll(5) as u8);
                    w.at.texture[i] = roll(3) as i32;
                    w.at.lit[i] = roll(2) as u8;
                    w.at.wash[i] = roll(5) as u8;
                    w.at.feat[i][0] = roll(8) as f32;
                    w.at.bone[i] = -1;
                    w.still_moved();
                }
                (_, 0..=2) => w.go(part),
                (Some(i), 3) => {
                    w.at.cls[i] = roll(5) as u8;
                    if part % 4 != 0 {
                        w.still_moved();
                    }
                    w.told();
                }
                (Some(i), _) => {
                    w.sit(part, roll(RECIPES as u32) as i32, roll(5) as u8);
                    w.at.bone[i] = roll(3) as i32 - 1;
                    w.still_moved();
                    w.told();
                }
            }
        }
        w.step(if round % 50 < 45 { 9 } else { PACKED + 5 });
        w.sound(9);
    }
    assert!(cfg!(miri) || w.order.books().merged > 0);
    for part in 0..N {
        w.go(part);
    }
    w.step(9);
    assert_eq!((w.order.books().count, w.order.books().moving, w.seats.movers().count()), (0, 0, 0));
    assert_eq!((w.grid.counts().filed, w.grid.counts().unboxed), (0, 0));
}
