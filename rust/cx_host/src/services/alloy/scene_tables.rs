//! The record tables of the scene database as C# holds them: a [`RecordTable`] and what it asks of the lent columns.
//!
//! The game thread makes every call. Between two calls anyone reads the arrays and the head in place, through the
//! pointers of [`SceneRows::lend`]: the table keeps no reference over itself, so those stay good for its life.

extern crate alloc;

use alloc::boxed::Box;
use alloc::vec::Vec;

use cx_core::alloy::db::db_table::{GEN_MASK, INDEX_MASK};
use cx_core::alloy::db::record_table::{RecordTable, TableView};
use cx_core::alloy::db::scene_columns::{COLUMNS, Column, Fill, Fresh, SceneTable};

/// `ObjFlag.Static`, as C# numbers it.
const OBJ_STATIC: u16 = 1 << 2;

/// Where a table reads that a row is static, which decides whether its marks enter the ring.
#[derive(Clone, Copy)]
pub(super) enum Statics {
    None,
    /// The object's own flags.
    Objects { flags: *const u16 },
    /// Its object's flags; `obj` is `PartObj`, one id a part.
    Parts { obj: *const u32, flags: *const u16 },
}

impl Statics {
    fn holds(self, i: usize) -> bool {
        let object = match self {
            Self::None => return false,
            Self::Objects { .. } => i,
            // SAFETY: a column of one id a part, and `i` is a row of the part table that asks.
            Self::Parts { obj, .. } => unsafe { (obj.add(i).read() & INDEX_MASK) as usize },
        };
        let (Self::Objects { flags } | Self::Parts { flags, .. }) = self else { return false };
        // SAFETY: a column of one word an object, and the index was compared with how many there are.
        object < SceneTable::Objects.rows() && unsafe { flags.add(object).read() } & OBJ_STATIC != 0
    }
}

/// One column's fresh value: where the column starts, and a row's worth of bytes.
struct Start {
    at: *mut u8,
    row: Vec<u8>,
}

impl Start {
    fn new(c: &Column, at: *mut u8, fill: Fill) -> Self {
        let bytes = c.bytes * c.per_row;
        let row = match fill {
            Fill::Zero => alloc::vec![0; bytes],
            Fill::Byte(b) => alloc::vec![b; bytes],
            Fill::Words(w) => w.iter().cycle().take(bytes / 4).flat_map(|w| w.to_ne_bytes()).collect(),
        };
        Self { at, row }
    }

    /// # Safety
    /// `i` is a row of the column's table, on the game thread.
    unsafe fn write(&self, i: usize) {
        let n = self.row.len();
        // SAFETY: the caller's; a row's worth of bytes at row `i` is inside the column. A size the compiler knows is one
        // store or a few rather than a call.
        unsafe {
            let (from, to) = (self.row.as_ptr(), self.at.add(i * n));
            match n {
                1 => to.write(*from),
                2 => to.copy_from_nonoverlapping(from, 2),
                4 => to.copy_from_nonoverlapping(from, 4),
                8 => to.copy_from_nonoverlapping(from, 8),
                12 => to.copy_from_nonoverlapping(from, 12),
                16 => to.copy_from_nonoverlapping(from, 16),
                64 => to.copy_from_nonoverlapping(from, 64),
                _ => to.copy_from_nonoverlapping(from, n),
            }
        }
    }
}

/// What the rows of one table start and end with, from the declared list ([`Fresh`]).
#[derive(Default)]
struct Defaults {
    seed: Vec<Start>,
    empty: Vec<Start>,
    own_id: Vec<*mut u32>,
}

impl Defaults {
    fn of(table: SceneTable, columns: &[*mut u8]) -> Self {
        let mut all = Self::default();
        for (c, &at) in COLUMNS.iter().zip(columns).filter(|(c, _)| c.table == table) {
            match c.fresh {
                Fresh::Seed(fill) => all.seed.push(Start::new(c, at, fill)),
                Fresh::Empty(fill) => all.empty.push(Start::new(c, at, fill)),
                Fresh::OwnId => all.own_id.push(at.cast()),
                Fresh::Maker | Fresh::Inherited => {}
            }
        }
        all
    }
}

/// One table: the scene database's own, or a loose one that a self-check made and drops.
pub struct SceneRows {
    rec: RecordTable,
    statics: Statics,
    defaults: Defaults,
    loose: bool,
}

impl SceneRows {
    pub(super) fn owned(table: SceneTable, columns: &[*mut u8], statics: Statics) -> *mut Self {
        let pose = matches!(table, SceneTable::Parts);
        let rec = RecordTable::new(table.rows(), pose, !matches!(statics, Statics::None));
        Box::into_raw(Box::new(Self { rec, statics, defaults: Defaults::of(table, columns), loose: false }))
    }

    /// A table of its own, over no column.
    pub fn loose(cap: usize) -> *mut Self {
        let rec = RecordTable::new(cap, false, false);
        Box::into_raw(Box::new(Self { rec, statics: Statics::None, defaults: Defaults::default(), loose: true }))
    }

    /// Ends a loose table; the scene database's own six live as long as the process.
    ///
    /// # Safety
    /// `t` came from this type, was not dropped before, and nobody reads its view again.
    pub unsafe fn drop_loose(t: *mut Self) {
        // SAFETY: the caller's.
        if unsafe { (*t).loose } {
            // SAFETY: as above; every table is made by `Box::into_raw`.
            drop(unsafe { Box::from_raw(t) });
        }
    }

    /// Where the table is read in place.
    ///
    /// # Safety
    /// `t` is a live table and no reference over it is held.
    pub unsafe fn lend(t: *const Self) -> TableView {
        // SAFETY: the caller's. The head's address is taken without a reference, which the next call's `&mut` would end.
        unsafe { TableView { head: &raw const (*t).rec.head, ..(*t).rec.view() } }
    }

    /// The record itself, for a reader on another thread while no call changes it.
    pub fn record(&self) -> *const RecordTable {
        &self.rec
    }

    /// The same for whoever marks rows from Rust, on the game thread and between the calls of C#.
    pub fn record_mut(&mut self) -> *mut RecordTable {
        &raw mut self.rec
    }

    pub fn valid(&self, id: u32) -> bool {
        self.rec.valid(id)
    }

    pub fn live_at(&self, i: usize) -> bool {
        self.rec.live_at(i)
    }

    /// Rows the table can hand out, and those of them it never will again.
    pub fn worn(&self) -> (i32, i32) {
        (self.rec.head().cap - 1, self.rec.head().retired)
    }

    /// One past the highest row ever handed out.
    pub fn high(&self) -> usize {
        self.rec.head().high as usize
    }

    pub fn alloc(&mut self) -> u32 {
        self.rec.alloc()
    }

    pub fn free(&mut self, id: u32) -> bool {
        self.rec.free(id, |i| self.statics.holds(i))
    }

    pub fn alloc_run(&mut self, count: usize) -> Option<usize> {
        self.rec.alloc_run(count)
    }

    pub fn free_run(&mut self, first: usize) -> bool {
        self.rec.free_run(first, |i| self.statics.holds(i))
    }

    pub fn mark(&mut self, i: usize, d: u32) {
        self.rec.mark(i, d, |i| self.statics.holds(i));
    }

    /// The `k`th row marked since the marks were last taken, and all its marks.
    pub fn dirty(&self, k: usize) -> Option<(usize, u32)> {
        self.rec.dirty(k)
    }

    /// How many marks there have been, and how many there had been with the last one of row `i`.
    pub fn marks(&self) -> i64 {
        self.rec.head().mark
    }

    pub fn marked_at(&self, i: usize) -> i64 {
        self.rec.marked_at(i)
    }

    pub fn take_dirty(&mut self) {
        self.rec.take_dirty();
    }

    pub fn trim(&mut self) {
        self.rec.trim();
    }

    /// Gives row `i` what a new tenant starts with. The caller has let go of what the old one held through these columns
    /// first (its seat, its recipe, its bones), which is why freeing a row does not do this by itself.
    pub fn seed(&mut self, i: usize) {
        if i >= self.rec.head().cap as usize {
            return;
        }
        self.rec.reset_pose(i);
        for c in &self.defaults.seed {
            // SAFETY: `i` is a row, and the game thread is in this call.
            unsafe { c.write(i) };
        }
        for at in &self.defaults.own_id {
            // SAFETY: as above.
            unsafe { at.add(i).write((self.rec.gen_word(i) & GEN_MASK) << 20 | i as u32) };
        }
    }

    /// Clears the rest of row `i`, which whoever builds a record there writes itself.
    pub fn empty(&mut self, i: usize) {
        if i < self.rec.head().cap as usize {
            for c in &self.defaults.empty {
                // SAFETY: as in `seed`.
                unsafe { c.write(i) };
            }
        }
    }

    pub fn set_aside(&mut self) -> RecordTable {
        self.rec.set_aside()
    }

    pub fn put_back(&mut self, had: &RecordTable) {
        self.rec.put_back(had);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_lent_reads_every_later_change() {
        let t = SceneRows::loose(64);
        // SAFETY: the table lives to the end of the test, and each call's borrow ends with it.
        unsafe {
            let v = SceneRows::lend(t);
            let id = (*t).alloc();
            assert_eq!(((*v.head).live, *v.slot_gen.add(1), *v.dirty_list), (1, 1 << 31 | id >> 20, 1));
            (*t).mark(1, 8);
            assert_eq!((*v.dirty.add(1), *v.mark_at.add(1), (*v.head).mark), (128 | 8, 2, 2));
            let had = (*t).set_aside();
            assert_eq!(((*v.head).live, *v.slot_gen.add(1)), (0, 0));
            (*t).put_back(&had);
            assert!((*t).free(id) && !(*t).free(id));
            assert_eq!(((*v.head).live, (*v.head).refused_frees), (0, 1));
            assert!(v.pose.is_null() && v.ring.is_null());
            SceneRows::drop_loose(t);
        }
    }

    #[test]
    fn a_seeded_row_starts_as_declared_and_no_neighbour_moves() {
        let table = SceneTable::Lights;
        // columns are aligned for the words the table writes, so these are made of words and not of bytes
        let mut words: Vec<Vec<u32>> = [4usize, 16, 4, 64, 1, 12].iter().map(|n| alloc::vec![0x0707_0707; (n * 3).div_ceil(4)]).collect();
        let at: Vec<*mut u8> = words.iter_mut().map(|c| c.as_mut_ptr().cast()).collect();
        let named = |name: &str| COLUMNS.iter().find(|c| c.name == name).expect(name);
        let start = |k: usize, name: &str| match named(name).fresh {
            Fresh::Seed(fill) | Fresh::Empty(fill) => Start::new(named(name), at[k], fill),
            _ => panic!("{name}"),
        };
        let t = SceneRows::owned(table, &[], Statics::None);
        // SAFETY: the table and the buffers live to the end of the test; the table is given back below as it was made.
        unsafe {
            (*t).defaults.seed = alloc::vec![start(0, "PartSlot"), start(4, "ObjVisible"), start(5, "ObjMistPrev")];
            (*t).defaults.empty = alloc::vec![start(1, "PartRot"), start(3, "PartWorld")];
            (*t).defaults.own_id = alloc::vec![at[2].cast()];
            assert_eq!((*t).alloc(), 1);
            (*t).seed(1);
            (*t).empty(1);
            (*t).seed(usize::MAX);
            drop(Box::from_raw(t));
        }
        let bytes = |(w, n): (&Vec<u32>, usize)| w.iter().flat_map(|w| w.to_ne_bytes()).take(n * 3).collect::<Vec<u8>>();
        let own: Vec<Vec<u8>> = words.iter().zip([4, 16, 4, 64, 1, 12]).map(bytes).collect();
        let floats = |k: usize| own[k].chunks_exact(4).map(|b| f32::from_ne_bytes([b[0], b[1], b[2], b[3]])).collect::<Vec<_>>();
        assert_eq!(own[0], [7, 7, 7, 7, 255, 255, 255, 255, 7, 7, 7, 7]);
        assert_eq!(own[4], [7, 1, 7]);
        assert_eq!(floats(5)[3..6], [-1e7; 3]);
        assert_eq!(floats(1)[4..8], [0.0, 0.0, 0.0, 1.0]);
        assert_eq!(floats(3)[16..32], core::array::from_fn::<f32, 16, _>(|k| if k % 5 == 0 { 1.0 } else { 0.0 }));
        assert_eq!(own[2][4..8], 1u32.to_ne_bytes());
        for c in &own {
            let n = c.len() / 3;
            assert!(c[..n].iter().chain(&c[2 * n..]).all(|b| *b == 7), "a neighbour was written");
        }
    }

    #[test]
    fn a_part_is_static_when_its_object_is() {
        let (flags, obj) = ([0u16, OBJ_STATIC, 1], [1u32 | 7 << 20, 2, u32::MAX]);
        let parts = Statics::Parts { obj: obj.as_ptr(), flags: flags.as_ptr() };
        assert_eq!([0, 1, 2].map(|i| parts.holds(i)), [true, false, false], "past the objects is not static");
        let objects = Statics::Objects { flags: flags.as_ptr() };
        assert_eq!([0, 1, 2].map(|i| objects.holds(i)), [false, true, false]);
    }
}
