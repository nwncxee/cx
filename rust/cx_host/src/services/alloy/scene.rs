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
use cx_core::alloy::db::scene_columns::{COLUMNS, SceneTable, column_named};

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
        let columns: Vec<*mut u8> = COLUMNS.iter().enumerate().map(|(k, c)| make(k, c.len() * c.bytes, c.made)).collect();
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

    /// Where column `k` starts; it holds [`Column::len`](cx_core::alloy::db::scene_columns::Column::len) elements.
    pub fn column(&self, k: usize) -> Option<*mut u8> {
        self.columns.get(k).copied()
    }
}

/// How far into its block column `k` starts. The system hands out big blocks at one and the same place in a page, so
/// that row `i` of all columns of one width would lie in one cache set, and a walk that reads a dozen columns of a row
/// has them push each other out. A line further for each column, they spread over all 64 sets a page covers.
const fn stagger(k: usize) -> usize {
    k % 64 * COLUMN_ALIGN
}

/// What column `k` of `bytes` bytes is allocated and freed as: its own bytes behind [`stagger`]'s.
fn block(k: usize, bytes: usize) -> Layout {
    let Ok(layout) = Layout::from_size_align(stagger(k) + bytes, COLUMN_ALIGN) else {
        unreachable!("a declared column has a size")
    };
    layout
}

/// Column `k`, `bytes` long, each of its 32-bit words `made`. Zeroed memory comes from the system untouched, so a page
/// costs nothing before its first use.
fn make(k: usize, bytes: usize, made: u32) -> *mut u8 {
    let layout = block(k, bytes);
    // SAFETY: no declared column is empty.
    let start = unsafe { alloc_zeroed(layout) };
    if start.is_null() {
        handle_alloc_error(layout);
    }
    // SAFETY: the block was asked for with the stagger on top.
    let at = unsafe { start.add(stagger(k)) };
    if made != 0 {
        for n in 0..bytes / 4 {
            // SAFETY: `n` words into the column is inside the block, and its start is aligned for them.
            unsafe { at.cast::<u32>().add(n).write(made) };
        }
    }
    at
}

/// Gives back what [`make`] made. The scene database's own columns live as long as the process.
///
/// # Safety
/// `at` came from `make` with the same `k` and `bytes`, and nobody reads it again.
#[cfg(test)]
unsafe fn give_back(at: *mut u8, k: usize, bytes: usize) {
    // SAFETY: the caller's: the block starts the stagger before the column, and this is the layout it was made with.
    unsafe { alloc::alloc::dealloc(at.sub(stagger(k)), block(k, bytes)) };
}

#[cfg(test)]
mod tests {
    use super::*;
    use cx_core::alloy::db::scene_columns::Column;

    fn at(name: &str) -> (*mut u8, &'static Column) {
        let k = COLUMNS.iter().position(|c| c.name == name).expect(name);
        (scene().column(k).expect(name), &COLUMNS[k])
    }

    /// Every declared column, at five rows instead of all: made, read whole, written whole and given back.
    #[test]
    fn a_column_is_whole_and_starts_on_a_cache_line_of_its_own() {
        const ROWS: usize = 5;
        let mut held: Vec<(*mut u8, usize)> = Vec::new();
        for (k, c) in COLUMNS.iter().enumerate() {
            let bytes = c.bytes * c.per_row * ROWS;
            let at = make(k, bytes, c.made);
            assert_eq!(at as usize % 64, 0, "{}", c.name);
            // SAFETY: the whole of a column just made, which nothing else holds.
            let all = unsafe { core::slice::from_raw_parts_mut(at, bytes) };
            let word = c.made.to_ne_bytes();
            assert!(all.iter().enumerate().all(|(n, b)| *b == word[n % 4]), "{}", c.name);
            all.fill(k as u8);
            held.push((at, bytes));
        }
        for (k, &(at, bytes)) in held.iter().enumerate() {
            // SAFETY: as above; no column was given back yet.
            let all = unsafe { core::slice::from_raw_parts(at, bytes) };
            assert!(all.iter().all(|b| *b == k as u8), "{} shares memory with another", COLUMNS[k].name);
        }
        for (k, (at, bytes)) in held.into_iter().enumerate() {
            // SAFETY: made above with this place and size, and read for the last time.
            unsafe { give_back(at, k, bytes) };
        }
        // 64 columns in a row lie 64 lines apart, all within a page
        let mut lines: Vec<usize> = (100..164).map(stagger).collect();
        lines.sort_unstable();
        assert!(lines.iter().enumerate().all(|(n, s)| *s == n * 64));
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
