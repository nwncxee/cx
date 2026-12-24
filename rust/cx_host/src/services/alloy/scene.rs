//! The scene database's memory: every plain column of its six tables, made once at full size and lent to C#.
//!
//! Who may touch a column when:
//! - The GAME thread is the only writer, in C# (`SceneDb.X[i] = ...`) and in here, one after the other: a call into
//!   Rust returns before C# writes again.
//! - Route and stage WORKERS read columns while the game thread waits for them, and write only rows that are theirs for
//!   that walk.
//! - Rust therefore keeps raw pointers and no reference over a column from one call to the next: a `&mut` would claim
//!   what C# writes through its own pointer. Every access here is one `read`/`write` of one element. An older export
//!   that C# hands a column to (the tile fade) borrows it for that call alone, while the game thread is in it.
//!
//! A column never moves and is never freed, so a pointer C# took at type initialization holds for the process.
//! The first caller makes the columns, on whatever thread it runs: on Windows the extender starts on its own.

extern crate alloc;

use alloc::alloc::{alloc_zeroed, handle_alloc_error};
use alloc::boxed::Box;
use alloc::vec::Vec;
use core::alloc::Layout;

use cx_core::alloy::db::piece_links::PieceCounts;
use cx_core::alloy::db::scene_columns::{COLUMNS, Column, SceneTable, column_named};

use super::scene_audit::SceneAudit;
use super::scene_tables::{SceneRows, Statics};
use crate::platform::sync::LazyGlobal;

/// Alignment of a column: a cache line, so no element of a power-of-two size straddles one.
const COLUMN_ALIGN: usize = 64;

const OBJ_FLAGS: usize = column_named("ObjFlags", 2);
const PART_OBJ: usize = column_named("PartObj", 4);

/// Lifetime owner of the scene database: its columns, one per [`COLUMNS`] entry, its six record tables, what the
/// piece links refused, and the audit.
pub struct SceneState {
    pub(super) columns: Vec<*mut u8>,
    pub(super) tables: [*mut SceneRows; 6],
    pub(super) pieces: *mut PieceCounts,
    pub(super) audit: *mut SceneAudit,
}

// SAFETY: the pointers are to allocations nothing frees; who reads and writes through them when is the module's rule.
unsafe impl Send for SceneState {}
// SAFETY: as above; the state itself is never changed after it is made.
unsafe impl Sync for SceneState {}

static SCENE: LazyGlobal<SceneState> = LazyGlobal::new();

/// The scene database, made by the first call.
pub fn scene() -> &'static SceneState {
    SCENE.get_or_init(SceneState::new)
}

impl SceneState {
    fn new() -> Self {
        let columns: Vec<*mut u8> = COLUMNS.iter().map(make).collect();
        let (flags, obj) = (columns[OBJ_FLAGS].cast_const().cast(), columns[PART_OBJ].cast_const().cast());
        let rows = |t, statics| SceneRows::owned(t, &columns, statics);
        let tables = [
            rows(SceneTable::Scenes, Statics::None),
            rows(SceneTable::Objects, Statics::Objects { flags }),
            rows(SceneTable::Parts, Statics::Parts { obj, flags }),
            rows(SceneTable::Cameras, Statics::None),
            rows(SceneTable::Tiles, Statics::None),
            rows(SceneTable::Lights, Statics::None),
        ];
        let audit = Box::into_raw(Box::new(SceneAudit::new(&columns)));
        Self { columns, tables, pieces: Box::into_raw(Box::default()), audit }
    }

    /// Record table `k`, as [`SceneTable`] numbers them. It lives as long as the process; the game thread calls it.
    pub fn table(&self, k: usize) -> Option<*mut SceneRows> {
        self.tables.get(k).copied()
    }

    /// Where column `k` starts; it holds [`Column::len`] elements.
    pub fn column(&self, k: usize) -> Option<*mut u8> {
        self.columns.get(k).copied()
    }
}

/// One column at full size. Zeroed memory comes from the system untouched, so a page costs nothing before its first use.
fn make(c: &Column) -> *mut u8 {
    let bytes = c.len() * c.bytes;
    let Ok(layout) = Layout::from_size_align(bytes, COLUMN_ALIGN) else {
        unreachable!("a declared column has a size")
    };
    // SAFETY: no declared column is empty.
    let at = unsafe { alloc_zeroed(layout) };
    if at.is_null() {
        handle_alloc_error(layout);
    }
    if c.made != 0 {
        for k in 0..bytes / 4 {
            // SAFETY: `k` words from the start is inside the allocation just made, which is aligned for them.
            unsafe { at.cast::<u32>().add(k).write(c.made) };
        }
    }
    at
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(name: &str) -> (*mut u8, &'static Column) {
        let k = COLUMNS.iter().position(|c| c.name == name).expect(name);
        (scene().column(k).expect(name), &COLUMNS[k])
    }

    #[test]
    fn a_column_is_whole_and_starts_on_a_cache_line() {
        for (bytes, per_row, made) in [(4, 8, u32::MAX), (60, 1, 0), (1, 1, 0)] {
            let c = Column { bytes, per_row, made, table: SceneTable::Scenes, ..COLUMNS[0] };
            let at = make(&c);
            assert_eq!(at as usize % COLUMN_ALIGN, 0);
            let size = 256 * bytes * per_row;
            // SAFETY: the whole of a column just made.
            let all = unsafe { core::slice::from_raw_parts(at, size) }.to_vec();
            // SAFETY: nothing else holds it, and this is the layout it was made with.
            unsafe { alloc::alloc::dealloc(at, Layout::from_size_align(size, COLUMN_ALIGN).unwrap()) };
            assert!(all.iter().all(|b| *b == made as u8));
        }
    }

    #[test]
    #[cfg_attr(miri, ignore = "240 MB of columns, three million words written")]
    fn a_column_is_made_with_its_word_and_does_not_move() {
        let (slot, c) = at("PartSlot");
        // SAFETY: the last element of a column the test only reads.
        assert_eq!(unsafe { slot.cast::<i32>().add(c.len() - 1).read() }, -1);
        let (fade, c) = at("PartFade");
        // SAFETY: as above.
        assert_eq!(unsafe { fade.cast::<f32>().add(c.len() - 1).read() }, 1.0);
        let (world, c) = at("PartWorld");
        // SAFETY: as above; a zero byte is any type's.
        assert_eq!(unsafe { world.add(c.len() * c.bytes - 1).read() }, 0);
        assert_eq!(world as usize % COLUMN_ALIGN, 0);
        assert_eq!(at("PartWorld").0, world);
        assert!(scene().column(COLUMNS.len()).is_none());
    }
}
