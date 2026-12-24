//! The record tables of the scene database as C# holds them: a [`RecordTable`] and what it asks of the lent columns.
//!
//! The game thread makes every call. Between two calls anyone reads the arrays and the head in place, through the
//! pointers of [`SceneRows::lend`]: the table keeps no reference over itself, so those stay good for its life.

extern crate alloc;

use alloc::boxed::Box;

use cx_core::alloy::db::db_table::INDEX_MASK;
use cx_core::alloy::db::record_table::{RecordTable, TableView};
use cx_core::alloy::db::scene_columns::SceneTable;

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

/// One table: the scene database's own, or a loose one that a self-check made and drops.
pub struct SceneRows {
    rec: RecordTable,
    statics: Statics,
    loose: bool,
}

impl SceneRows {
    pub(super) fn owned(table: SceneTable, statics: Statics) -> *mut Self {
        let pose = matches!(table, SceneTable::Parts);
        let rec = RecordTable::new(table.rows(), pose, !matches!(statics, Statics::None));
        Box::into_raw(Box::new(Self { rec, statics, loose: false }))
    }

    /// A table of its own, over no column.
    pub fn loose(cap: usize) -> *mut Self {
        Box::into_raw(Box::new(Self { rec: RecordTable::new(cap, false, false), statics: Statics::None, loose: true }))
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

    pub fn valid(&self, id: u32) -> bool {
        self.rec.valid(id)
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

    pub fn take_dirty(&mut self) {
        self.rec.take_dirty();
    }

    pub fn trim(&mut self) {
        self.rec.trim();
    }

    pub fn reset_pose(&mut self, i: usize) {
        self.rec.reset_pose(i);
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
    fn a_part_is_static_when_its_object_is() {
        let (flags, obj) = ([0u16, OBJ_STATIC, 1], [1u32 | 7 << 20, 2, u32::MAX]);
        let parts = Statics::Parts { obj: obj.as_ptr(), flags: flags.as_ptr() };
        assert_eq!([0, 1, 2].map(|i| parts.holds(i)), [true, false, false], "past the objects is not static");
        let objects = Statics::Objects { flags: flags.as_ptr() };
        assert_eq!([0, 1, 2].map(|i| objects.holds(i)), [false, true, false]);
    }
}
