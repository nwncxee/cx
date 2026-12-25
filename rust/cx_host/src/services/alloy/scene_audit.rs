//! Looks for ids that outlived their record: a share of the live rows a frame, over every column that holds ids
//! ([`Column::names`]), so the whole database is walked about once a second. It counts and changes nothing. A dead id
//! is no fault by itself, since whoever reads one asks first; a count that grows is somebody never letting go.
//!
//! Each finished pass also asks which tables have given up half their rows, and says so once in `cx.log`: a table that
//! runs out refuses every new record, and by then it is too late to find out who used it up.
//!
//! [`Column::names`]: cx_core::alloy::db::scene_columns::Column::names

extern crate alloc;

use alloc::format;
use alloc::vec::Vec;

use core::sync::atomic::{AtomicPtr, Ordering::{Acquire, Release}};

use cx_core::alloy::db::arena::shared::Head;
use cx_core::alloy::db::db_table::GEN_MASK;
use cx_core::alloy::db::recipes::Recipes;
use cx_core::alloy::db::scene_columns::{COLUMNS, Names, SceneTable, column_named};
use cx_core::graphics::tex_slots::shared::Shared;

use super::content_table::Table;
use super::recipe_audit::{Homes as RecipeHomes, NAMES, RecipeAudit, Seat};
use super::scene::SceneState;
use super::scene_tables::SceneRows;
use super::textures;
use crate::runtime::log::global_always;

/// Calls one pass over the database takes.
pub const AUDIT_SHARE: usize = 64;

const PART_RECIPE: usize = column_named("PartRecipe", 4);
const PART_OBJ: usize = column_named("PartObj", 4);

/// The draw seats as C# keeps them, a column each.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Seats {
    pub part: *const i32,
    pub recipe: *const i32,
    /// `uFeat`, four a seat: the feature, and in the third place the content row of one that has a pair.
    pub feat: *const f32,
    pub count: usize,
}

/// `ShaderFeature.Content0`, as `uFeat` has it.
const CONTENT: f32 = 2.0;

impl Seats {
    /// # Safety
    /// `i` is below `count`, the columns are that long, and `object_of` is the parts' column.
    unsafe fn at(&self, i: usize, object_of: *const u32) -> Seat {
        // SAFETY: the caller's; a part's number is a row of the parts' column.
        unsafe {
            let (part, feat) = (self.part.add(i).read(), self.feat.add(4 * i));
            let row = if feat.read() >= CONTENT { feat.add(2).read() as i32 } else { -1 };
            Seat { part, recipe: self.recipe.add(i).read(), row, object: usize::try_from(part).map_or(0, |p| object_of.add(p).read()) }
        }
    }
}

/// What a table holds, as [`SceneTable`] numbers them.
const RECORDS: [&str; 6] = ["scene", "object", "part", "camera", "tile", "light"];

/// What the mesh arena lends, null while there is none: its owner is in a crate above this one.
static ARENA: AtomicPtr<Head> = AtomicPtr::new(core::ptr::null_mut());

/// The process's arena has been made, and lends `head`.
pub fn arena_lends(head: &'static Head) {
    ARENA.store(core::ptr::from_ref(head).cast_mut(), Release);
}

fn arena() -> Option<&'static Head> {
    // SAFETY: null, or a `&'static Head` that `arena_lends` was given; it is only ever shared.
    unsafe { ARENA.load(Acquire).as_ref() }
}

/// Whoever an id may name, for one step.
#[derive(Clone, Copy)]
struct Homes<'a> {
    tables: &'a [*mut SceneRows; 6],
    textures: &'a Shared,
    /// Without one no range is asked after.
    ranges: Option<&'a Head>,
}

struct Named {
    at: *const u32,
    of: SceneTable,
    per_row: usize,
    names: Names,
}

/// Dead ids by column, of the last finished pass and of the one under way, and the tables already named as half gone.
pub struct SceneAudit {
    named: Vec<Named>,
    turn: usize,
    found: Vec<i32>,
    last: Vec<i32>,
    passes: i64,
    said: [bool; 6],
    recipes: RecipeAudit,
}

impl SceneAudit {
    pub(super) fn new(columns: &[*mut u8]) -> Self {
        let named: Vec<Named> = COLUMNS
            .iter()
            .zip(columns)
            .filter_map(|(c, &at)| Some(Named { at: at.cast_const().cast(), of: c.table, per_row: c.per_row, names: c.names? }))
            .collect();
        let none = alloc::vec![0; named.len()];
        Self { turn: 0, found: none.clone(), last: none, passes: 0, said: [false; 6], recipes: RecipeAudit::default(), named }
    }

    /// Walks one share of the rows, and closes the pass after the last. Nothing is allocated but for a line `say` gets.
    ///
    /// # Safety
    /// On the game thread; the tables are live.
    unsafe fn step(&mut self, homes: Homes<'_>, say: impl FnMut(&str)) {
        let Homes { tables, textures, ranges } = homes;
        let share = |high: usize, k: usize| high * k / AUDIT_SHARE;
        for (c, found) in self.named.iter().zip(&mut self.found) {
            // SAFETY: the caller's; nothing below changes a table.
            let rows = unsafe { &*tables[c.of as usize] };
            let good = |id| match c.names {
                // SAFETY: as above.
                Names::Records(t) => unsafe { &*tables[t as usize] }.valid(id),
                Names::Textures => textures.names(id),
                Names::Ranges => id == u32::MAX || ranges.is_none_or(|r| r.names(id)),
            };
            for i in share(rows.high(), self.turn).max(1)..share(rows.high(), self.turn + 1) {
                if rows.live_at(i) {
                    for k in i * c.per_row..(i + 1) * c.per_row {
                        // SAFETY: a column of `per_row` ids a row, and `i` is a row.
                        let id = unsafe { c.at.add(k).read() };
                        *found += i32::from(id != 0 && !good(id));
                    }
                }
            }
        }
        self.turn += 1;
        if self.turn == AUDIT_SHARE {
            self.turn = 0;
            self.passes += 1;
            core::mem::swap(&mut self.last, &mut self.found);
            self.found.fill(0);
            // SAFETY: the caller's.
            unsafe { self.say_worn(tables, say) };
        }
    }

    /// Names each table that has given up half its rows, once a session.
    ///
    /// # Safety
    /// As [`Self::step`].
    unsafe fn say_worn(&mut self, tables: &[*mut SceneRows; 6], mut say: impl FnMut(&str)) {
        for ((&t, what), said) in tables.iter().zip(RECORDS).zip(&mut self.said) {
            // SAFETY: the caller's.
            let (rows, gone) = unsafe { (*t).worn() };
            if !*said && gone >= rows - gone {
                *said = true;
                say(&format!(
                    "scene database: {gone} of {rows} {what} rows are used up for good, each past its last \
                     generation ({GEN_MASK}) -- when all are, no new {what} can be made until the game is started again"
                ));
            }
        }
    }
}

impl SceneState {
    /// One share of the audit; returns the passes finished so far. It may write a line, which calls into C#.
    ///
    /// # Safety
    /// On the game thread, in no other call on the scene.
    pub unsafe fn audit(&self) -> i64 {
        // SAFETY: the caller's; the audit lives as long as the process.
        let all = unsafe { &mut *self.audit };
        // SAFETY: the caller's.
        unsafe { all.step(Homes { tables: &self.tables, textures: textures::lent(), ranges: arena() }, global_always) };
        all.passes
    }

    /// One share of the recipes' part of the audit, over `recipes`, `rows` and the draw `seats`; returns the passes finished
    /// so far.
    ///
    /// # Safety
    /// As [`Self::audit`]; each column of `seats` is as long as it says, and a seat's part is -1 or a row of the parts.
    pub unsafe fn audit_recipes(&self, recipes: &Recipes, rows: &Table, seats: Seats) -> i64 {
        // SAFETY: the caller's; the audit, the tables and the columns live as long as the process, and nothing below changes them.
        let (all, parts, objects) = unsafe {
            (&mut *self.audit, &*self.tables[SceneTable::Parts as usize], &*self.tables[SceneTable::Objects as usize])
        };
        let (textures, ranges) = (textures::lent(), arena());
        let recipe_of_part = self.columns[PART_RECIPE].cast_const().cast::<i32>();
        let object_of_part = self.columns[PART_OBJ].cast_const().cast::<u32>();
        let homes = RecipeHomes {
            texture: &|id| textures.names(id),
            range: &|id| ranges.is_none_or(|r| r.names(id)),
            object: &|id| objects.valid(id),
            // SAFETY: a live part is a row of the column.
            part: &|p| parts.live_at(p).then(|| unsafe { recipe_of_part.add(p).read() }),
            parts: parts.high(),
            // SAFETY: the caller's.
            seat: &|i| unsafe { seats.at(i, object_of_part) },
            seats: seats.count,
        };
        rows.glance(|rows| all.recipes.step(recipes, rows, &homes))
    }

    /// What the last finished pass of [`Self::audit_recipes`] found of the `k`th kind, and what that is called; `None` past the last.
    ///
    /// # Safety
    /// As [`Self::audit`].
    pub unsafe fn audited_recipes(&self, k: usize) -> Option<(&'static str, i32)> {
        // SAFETY: as in `audit`.
        let found = unsafe { &*self.audit }.recipes.found(k)?;
        Some((NAMES[k], found))
    }

    /// Dead ids the last finished pass found in the `k`th column that holds ids, and that column's place in the list;
    /// `None` past the last.
    ///
    /// # Safety
    /// As [`Self::audit`].
    pub unsafe fn audited(&self, k: usize) -> Option<(usize, i32)> {
        // SAFETY: as in `audit`.
        let found = *unsafe { &*self.audit }.last.get(k)?;
        let at = COLUMNS.iter().enumerate().filter(|(_, c)| c.names.is_some()).nth(k)?.0;
        Some((at, found))
    }
}

#[cfg(test)]
mod tests {
    use cx_core::alloy::db::arena::shared as arena;
    use cx_core::graphics::tex_slots::TexSlots;

    use super::*;

    #[test]
    fn a_pass_finds_every_dead_id_of_a_live_row_once() {
        let tables: [*mut SceneRows; 6] = core::array::from_fn(|_| SceneRows::loose(300));
        let mut scene_of = alloc::vec![0u32; 300];
        let textures = TexSlots::new();
        // SAFETY: the tables and the column live to the end of the test, which is one thread.
        unsafe {
            let (scenes, objects) = (tables[SceneTable::Scenes as usize], tables[SceneTable::Objects as usize]);
            let (gone, stays) = ((*scenes).alloc(), (*scenes).alloc());
            (*scenes).free(gone);
            let ids: Vec<u32> = (1..200).map(|_| (*objects).alloc()).collect();
            for i in 1..200 {
                scene_of[i] = [gone, stays, 0][i % 3];
                if i % 6 == 0 {
                    (*objects).free(ids[i - 1]);
                }
            }
            scene_of[250] = gone;
            let named = alloc::vec![Named { at: scene_of.as_ptr(), of: SceneTable::Objects, per_row: 1, names: Names::Records(SceneTable::Scenes) }];
            let mut audit = SceneAudit { named, turn: 0, found: alloc::vec![0], last: alloc::vec![0], passes: 0, said: [false; 6], recipes: RecipeAudit::default() };
            for pass in 1..=2 {
                for k in 0..AUDIT_SHARE {
                    assert_eq!(audit.passes, pass - 1, "closed early, at share {k}");
                    audit.step(Homes { tables: &tables, textures: textures.lent(), ranges: None }, |line| panic!("{line}"));
                }
                // 66 rows hold it and every other one of those is dead itself; the one past the bound is not asked
                assert_eq!((audit.passes, audit.last[0], audit.found[0]), (pass, 33, 0));
            }
            for t in tables {
                SceneRows::drop_loose(t);
            }
        }
    }

    #[test]
    fn a_part_that_keeps_a_texture_past_its_release_is_found_in_each_of_its_places() {
        let tables: [*mut SceneRows; 6] = core::array::from_fn(|_| SceneRows::loose(8));
        let mut textures = TexSlots::new();
        let mut take = |name: &str| textures.acquire(&name.encode_utf16().collect::<Vec<_>>(), 0, 0, false, 0).id;
        let (gone, stays) = (take("a"), take("b"));
        // SAFETY: as in the other test.
        unsafe {
            let parts = tables[SceneTable::Parts as usize];
            for _ in 1..=3 {
                (*parts).alloc();
            }
            // rows 1 to 3 and four places each: the second tenant of a slot is not the first
            let mut ids = [0u32; 32];
            (ids[4], ids[7], ids[8], ids[14]) = (gone, gone, stays, gone);
            let named = alloc::vec![Named { at: ids.as_ptr(), of: SceneTable::Parts, per_row: 4, names: Names::Textures }];
            let mut audit = SceneAudit { named, turn: 0, found: alloc::vec![0], last: alloc::vec![0], passes: 0, said: [false; 6], recipes: RecipeAudit::default() };
            let mut pass = |t: &TexSlots| {
                for _ in 0..AUDIT_SHARE {
                    audit.step(Homes { tables: &tables, textures: t.lent(), ranges: None }, |line| panic!("{line}"));
                }
                audit.last[0]
            };
            assert_eq!(pass(&textures), 0);
            textures.retire(1);
            assert_eq!(pass(&textures), 3);
            textures.acquire(&[u16::from(b'c')], 0, 0, false, 0);
            assert_eq!(pass(&textures), 3);
            for t in tables {
                SceneRows::drop_loose(t);
            }
        }
    }

    #[test]
    fn a_part_that_keeps_a_range_past_its_mesh_is_found() {
        let tables: [*mut SceneRows; 6] = core::array::from_fn(|_| SceneRows::loose(8));
        let (textures, ranges) = (TexSlots::new(), arena::Shared::default());
        let tenant = |generation: u32| {
            let id = 5 | generation << 20;
            ranges.row_made(5).write(&arena::Seen { id, ..Default::default() });
            id
        };
        // SAFETY: as in the first test.
        unsafe {
            let parts = tables[SceneTable::Parts as usize];
            for _ in 1..=4 {
                (*parts).alloc();
            }
            let first = tenant(0);
            // one with no mesh, one never written, two that draw the first tenant
            let ids = [0, u32::MAX, 0, first, first, 0, 0, 0];
            let named = alloc::vec![Named { at: ids.as_ptr(), of: SceneTable::Parts, per_row: 1, names: Names::Ranges }];
            let mut audit = SceneAudit { named, turn: 0, found: alloc::vec![0], last: alloc::vec![0], passes: 0, said: [false; 6], recipes: RecipeAudit::default() };
            let mut pass = |ranges| {
                for _ in 0..AUDIT_SHARE {
                    audit.step(Homes { tables: &tables, textures: textures.lent(), ranges }, |line| panic!("{line}"));
                }
                audit.last[0]
            };
            assert_eq!(pass(Some(&*ranges)), 0);
            tenant(1);
            assert_eq!((pass(Some(&*ranges)), pass(None)), (2, 0));
            for t in tables {
                SceneRows::drop_loose(t);
            }
        }
    }

    #[test]
    #[cfg_attr(miri, ignore = "safe code: spending two rows' generations takes it half a minute")]
    fn a_table_that_lost_half_its_rows_is_named_once() {
        let rows = 4;
        let tables: [*mut SceneRows; 6] = core::array::from_fn(|_| SceneRows::loose(rows + 1));
        let textures = TexSlots::new();
        let mut audit = SceneAudit { named: Vec::new(), turn: 0, found: Vec::new(), last: Vec::new(), passes: 0, said: [false; 6], recipes: RecipeAudit::default() };
        let mut lines = Vec::new();
        // SAFETY: the tables live to the end of the test, which is one thread.
        unsafe {
            let mut pass = || {
                let had = lines.len();
                for _ in 0..AUDIT_SHARE {
                    audit.step(Homes { tables: &tables, textures: textures.lent(), ranges: None }, |line| lines.push(alloc::string::String::from(line)));
                }
                lines[had..].join("|")
            };
            // the free list is last in, first out: one row serves until it is spent
            let cameras = tables[SceneTable::Cameras as usize];
            let spend_one = || {
                for _ in 0..4096 {
                    let id = (*cameras).alloc();
                    assert!((*cameras).free(id));
                }
            };
            spend_one();
            assert_eq!((*cameras).worn(), (4, 1));
            assert_eq!(pass(), "", "a quarter is not half");
            spend_one();
            let (line, half) = (pass(), rows / 2);
            assert!(line.starts_with(&format!("scene database: {half} of {rows} camera rows are used up for good, each past its last generation (4095) --")), "{line}");
            assert_eq!(pass(), "", "said twice");
            for t in tables {
                SceneRows::drop_loose(t);
            }
        }
    }
}
