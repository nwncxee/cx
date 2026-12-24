//! The piece links over the lent columns: [`Links`] reading and writing one element at a time, for the game thread.

use cx_core::alloy::db::piece_links::{LinkRows, Links, PieceCounts};
use cx_core::alloy::db::scene_columns::{SceneTable, column_named};

use super::scene::SceneState;
use super::scene_tables::SceneRows;

const HEAD: usize = column_named("ObjSeamAppendHead", 4);
const NEXT: usize = column_named("ObjSeamAppendNext", 4);
const OWNER: usize = column_named("ObjSeamAppendOwner", 4);

/// The three columns and the object table, as pointers that hold for the process.
pub struct SceneLinks {
    head: *mut u32,
    next: *mut u32,
    owner: *mut u32,
    objects: *const SceneRows,
}

impl LinkRows for SceneLinks {
    fn rows(&self) -> usize {
        SceneTable::Objects.rows()
    }
    fn valid(&self, id: u32) -> bool {
        // SAFETY: the table lives as long as the process, and the one thread that changes it is in this call.
        unsafe { (*self.objects).valid(id) }
    }
    // SAFETY, all six: a column of one id a row, and the trait keeps `i` below `rows`. Only the game thread writes it.
    fn head(&self, i: usize) -> u32 {
        unsafe { self.head.add(i).read() }
    }
    fn next(&self, i: usize) -> u32 {
        unsafe { self.next.add(i).read() }
    }
    fn owner(&self, i: usize) -> u32 {
        unsafe { self.owner.add(i).read() }
    }
    fn set_head(&mut self, i: usize, id: u32) {
        unsafe { self.head.add(i).write(id) }
    }
    fn set_next(&mut self, i: usize, id: u32) {
        unsafe { self.next.add(i).write(id) }
    }
    fn set_owner(&mut self, i: usize, id: u32) {
        unsafe { self.owner.add(i).write(id) }
    }
}

impl SceneState {
    /// The piece links for one call.
    ///
    /// # Safety
    /// On the game thread, with no other result of this alive.
    pub unsafe fn links(&self) -> Links<'_, SceneLinks> {
        let of = |k: usize| self.columns[k].cast::<u32>();
        let rows = SceneLinks { head: of(HEAD), next: of(NEXT), owner: of(OWNER), objects: self.tables[SceneTable::Objects as usize] };
        // SAFETY: the counts live as long as the process, and the caller holds no other reference to them.
        Links { rows, counts: unsafe { &mut *self.piece_counts() } }
    }

    /// What the piece links refused, read by C# in place.
    pub fn piece_counts(&self) -> *mut PieceCounts {
        self.pieces
    }
}
