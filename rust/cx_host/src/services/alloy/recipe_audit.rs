//! The part of the scene's audit ([`scene_audit`](super::scene_audit)) that looks at the recipes and the content rows: a share of
//! both tables a frame, with a share of the parts and of the draw seats that name them. It counts what names something that is
//! gone, and what nothing names any more, and changes nothing.
//!
//! These are the faults a long session shows: a surface drawn with another's material, and a table that fills with what nobody
//! let go of.

use cx_core::alloy::db::content_table::ContentTable;
use cx_core::alloy::db::draw_recipe::RecipeSlots;
use cx_core::alloy::db::recipes::{DYNAMIC, Recipes, TEXTURES};

use super::scene_audit::AUDIT_SHARE;

use core::sync::atomic::Ordering::Relaxed;

/// What is counted, in the order of [`NAMES`].
#[derive(Clone, Copy)]
enum Kind {
    Texture,
    Range,
    Row,
    Undrawn,
    RowOwner,
    RowObject,
    Part,
    Seat,
    SeatRow,
}

pub const KINDS: usize = 9;

/// What a report calls each count.
pub const NAMES: [&str; KINDS] = [
    "recipe textures",
    "recipe meshes",
    "recipe rows",
    "private recipes undrawn",
    "rows without a recipe",
    "rows without an object",
    "part recipes",
    "seat recipes",
    "seat rows",
];

/// What a draw seat was given, and stands in its record until it is given it again.
#[derive(Clone, Copy, Debug)]
pub struct Seat {
    /// The part and its recipe, -1 for none.
    pub part: i32,
    pub recipe: i32,
    /// The content row it reads, -1 for none.
    pub row: i32,
    /// The object of the part, whose own row that may be.
    pub object: u32,
}

/// Whoever a recipe or a row may name, for one share.
pub struct Homes<'a> {
    pub texture: &'a dyn Fn(u32) -> bool,
    pub range: &'a dyn Fn(u32) -> bool,
    pub object: &'a dyn Fn(u32) -> bool,
    /// The recipe of each live part up to the highest, `None` for a part that is not there.
    pub part: &'a dyn Fn(usize) -> Option<i32>,
    pub parts: usize,
    pub seat: &'a dyn Fn(usize) -> Seat,
    pub seats: usize,
}

#[derive(Default)]
pub struct RecipeAudit {
    turn: usize,
    found: [i32; KINDS],
    last: [i32; KINDS],
    passes: i64,
}

fn held(slots: &RecipeSlots, r: i32) -> bool {
    usize::try_from(r).is_ok_and(|r| slots.is_held(r))
}

impl RecipeAudit {
    /// Walks one share, and closes the pass after the last; answers the passes finished. `rows` is `None` while somebody else is
    /// at the content rows: what is to be asked of them waits for the next pass.
    pub fn step(&mut self, recipes: &Recipes, rows: Option<&ContentTable>, homes: &Homes<'_>) -> i64 {
        let turn = self.turn;
        let share = |n: usize| n * turn / AUDIT_SHARE..n * (turn + 1) / AUDIT_SHARE;
        let slots = recipes.slots();
        let c = recipes.lent();
        let mut dead = |kind: Kind, is: bool| self.found[kind as usize] += i32::from(is);

        for r in share(slots.high()).filter(|&r| slots.is_held(r)) {
            for s in 0..TEXTURES {
                let id = c.textures[r][s].load(Relaxed);
                dead(Kind::Texture, id != 0 && !(homes.texture)(id));
            }
            let (range, row) = (c.range[r].load(Relaxed), c.row[r].load(Relaxed));
            dead(Kind::Range, range >= 0 && !(homes.range)(range as u32));
            if let (Some(rows), 0..) = (rows, row) {
                dead(Kind::Row, rows.whose(row).is_none_or(|l| l.owner != r as i32 || l.obj != 0));
            }
            dead(Kind::Undrawn, c.said[r].load(Relaxed) & DYNAMIC != 0 && slots.users_of(r) == 0);
        }
        if let Some(rows) = rows {
            for l in share(rows.room()).filter_map(|i| rows.whose(i as i32)).filter(|l| l.owner >= 0) {
                let own = l.obj == 0 && held(slots, l.owner) && c.row[l.owner as usize].load(Relaxed) != l.row;
                dead(Kind::RowOwner, own || !held(slots, l.owner));
                dead(Kind::RowObject, l.obj != 0 && !(homes.object)(l.obj));
            }
        }
        for r in share(homes.parts).filter_map(homes.part) {
            dead(Kind::Part, r >= 0 && !held(slots, r));
        }
        for i in share(homes.seats) {
            let Seat { part, recipe: r, row, object } = (homes.seat)(i);
            if part < 0 || r < 0 {
                continue;
            }
            let drawn = usize::try_from(part).ok().filter(|&p| p < homes.parts).and_then(homes.part);
            dead(Kind::Seat, !held(slots, r) || drawn.is_some_and(|d| d != r));
            if let (Some(rows), 0..) = (rows, row) {
                dead(Kind::SeatRow, rows.whose(row).is_none_or(|l| l.owner != r || l.obj != 0 && l.obj != object));
            }
        }

        self.turn += 1;
        if self.turn == AUDIT_SHARE {
            self.turn = 0;
            self.passes += 1;
            self.last = core::mem::take(&mut self.found);
        }
        self.passes
    }

    /// What the last finished pass found of the `k`th kind; `None` past the last.
    pub fn found(&self, k: usize) -> Option<i32> {
        self.last.get(k).copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cx_core::alloy::db::draw_recipe::RETIRE_NOW;
    use cx_core::alloy::db::recipes::{Key, Terms};

    struct World {
        recipes: Recipes,
        rows: ContentTable,
        audit: RecipeAudit,
        parts: Vec<Option<i32>>,
        seats: Vec<Seat>,
        /// The textures, ranges and objects that are gone.
        gone: Vec<u32>,
    }

    impl World {
        fn new() -> Self {
            Self {
                recipes: Recipes::new(),
                rows: ContentTable::new(),
                audit: RecipeAudit::default(),
                parts: vec![None; 200],
                seats: vec![Seat { part: -1, recipe: -1, row: -1, object: 0 }; 200],
                gone: Vec::new(),
            }
        }

        fn recipe(&mut self, node: i32, textures: [u32; 2], range: i32, dynamic: bool) -> usize {
            let r = self.recipes.take(Key { model: 1, node_key: node }, None, dynamic).unwrap();
            let row = self.rows.alloc(r as i32, 0).unwrap();
            let mut t = Terms { row, feat: 2, ..Terms::default() };
            t.textures[..2].copy_from_slice(&textures);
            self.recipes.fill(r, &t, &[], Default::default(), Default::default());
            self.recipes.set_range(r, range, false);
            r
        }

        fn draw(&mut self, part: usize, r: usize) {
            self.recipes.assign(-1, r as i32);
            self.parts[part] = Some(r as i32);
            self.seats[part + 7] = Seat { part: part as i32, recipe: r as i32, row: self.recipes.lent().row[r].load(Relaxed), object: 41 };
        }

        /// One whole pass, by kind.
        fn pass(&mut self) -> [i32; KINDS] {
            let there = |id: u32| !self.gone.contains(&id);
            let homes = Homes {
                texture: &there,
                range: &there,
                object: &there,
                part: &|p| self.parts[p],
                parts: self.parts.len(),
                seat: &|i| self.seats[i],
                seats: self.seats.len(),
            };
            let was = self.audit.passes;
            while self.audit.step(&self.recipes, Some(&self.rows), &homes) == was {}
            core::array::from_fn(|k| self.audit.found(k).unwrap())
        }

        fn alone(kind: Kind, n: i32) -> [i32; KINDS] {
            let mut all = [0; KINDS];
            all[kind as usize] = n;
            all
        }
    }

    #[test]
    fn a_sound_world_has_nothing_dead_and_each_fault_counts_as_itself() {
        let mut w = World::new();
        assert_eq!(w.pass(), [0; KINDS], "empty");
        let (a, b) = (w.recipe(1, [11, 12], 31, false), w.recipe(2, [13, 0], 32, true));
        w.draw(3, a);
        w.draw(150, b);
        w.rows.alloc(a as i32, 41).unwrap();
        assert_eq!(w.pass(), [0; KINDS], "sound");

        for (id, kind) in [(12, Kind::Texture), (32, Kind::Range), (41, Kind::RowObject)] {
            w.gone = vec![id];
            assert_eq!(w.pass(), World::alone(kind, 1), "{id}");
        }
        w.gone.clear();

        // the recipe says a row that is another's, and its own is nobody's
        let (rows, own) = (w.rows.alloc(b as i32, 0).unwrap(), w.recipes.lent().row[a].load(Relaxed));
        assert_eq!(w.pass(), World::alone(Kind::RowOwner, 1), "a second row for one material");
        w.recipes.set_row(a, rows);
        let found = w.pass();
        assert_eq!((found[Kind::Row as usize], found[Kind::RowOwner as usize]), (1, 2));
        w.recipes.set_row(a, own);
        w.rows.free(rows, b as i32);
        assert_eq!(w.pass(), [0; KINDS], "sound again");
    }

    #[test]
    fn a_recipe_nobody_let_go_of_and_a_seat_nobody_told_are_found() {
        let mut w = World::new();
        let (a, b) = (w.recipe(1, [11, 0], 31, false), w.recipe(2, [13, 0], 32, true));
        w.draw(3, a);
        w.draw(4, b);
        // the part leaves its private recipe, and neither that nor the seat hears of it
        assert!(w.recipes.assign(b as i32, a as i32).is_none());
        w.parts[4] = Some(a as i32);
        let mut want = [0; KINDS];
        (want[Kind::Undrawn as usize], want[Kind::Seat as usize]) = (1, 1);
        assert_eq!(w.pass(), want);
        // now it goes, with its row; the seat still draws it
        assert_eq!(w.recipes.retire(b), RETIRE_NOW);
        let gone = w.recipes.release(b);
        w.rows.free(gone.row, b as i32);
        want = World::alone(Kind::Seat, 1);
        want[Kind::SeatRow as usize] = 1;
        assert_eq!(w.pass(), want);
        // and a part that names it itself
        w.parts[9] = Some(b as i32);
        want[Kind::Part as usize] = 1;
        assert_eq!(w.pass(), want);
    }

    #[test]
    fn a_seat_left_on_a_row_that_went_is_found() {
        let mut w = World::new();
        let (a, b) = (w.recipe(1, [11, 0], 31, false), w.recipe(2, [13, 0], 32, false));
        w.draw(3, a);
        let own = w.rows.alloc(a as i32, 41).unwrap();
        w.seats[10].row = own;
        assert_eq!(w.pass(), [0; KINDS], "its object's own row");
        w.seats[10].object = 42;
        assert_eq!(w.pass(), World::alone(Kind::SeatRow, 1), "another object's");
        w.seats[10].object = 41;
        w.rows.free_object(41);
        assert_eq!(w.pass(), World::alone(Kind::SeatRow, 1), "a free one");
        assert_eq!(w.rows.alloc(b as i32, 41), Ok(own));
        assert_eq!(w.pass(), World::alone(Kind::SeatRow, 1), "another material's");
    }

    #[test]
    fn a_share_without_the_rows_asks_nothing_of_them() {
        let mut w = World::new();
        let a = w.recipe(1, [11, 0], 31, false);
        w.rows.free(w.recipes.lent().row[a].load(Relaxed), a as i32);
        let no = |_| false;
        let homes = Homes { texture: &no, range: &no, object: &no, part: &|_| None, parts: 0, seat: &|_| unreachable!(), seats: 0 };
        while w.audit.step(&w.recipes, None, &homes) == 0 {}
        assert_eq!(w.audit.last[Kind::Row as usize], 0);
        assert_eq!((w.audit.last[Kind::Texture as usize], w.audit.last[Kind::Range as usize]), (1, 1));
    }
}
