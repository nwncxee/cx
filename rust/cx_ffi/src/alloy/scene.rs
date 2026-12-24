//! C ABI of the scene database (`cx_host::services::alloy::scene`), C# side `managed/Framework/RustHost.Scene.cs`.

use alloc::boxed::Box;
use core::ffi::c_void;

use cx_core::alloy::db::piece_links::PieceCounts;
use cx_core::alloy::db::record_table::{RecordTable, TableView};
use cx_core::alloy::db::scene_columns::COLUMNS;
use cx_host::services::alloy::scene::scene;
use cx_host::services::alloy::scene_tables::SceneRows;

/// One lent column: its C# field's name, zero-padded, where it starts, and its shape.
#[repr(C)]
pub struct SceneColumnDesc {
    pub name: [u8; 32],
    pub at: *mut c_void,
    pub len: i32,
    pub bytes: i32,
}

/// Describes every column into `out` and returns how many there are; with `cap` too small it writes none of them.
///
/// # Safety
/// `out` is null or has room for `cap` descriptors.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_scene_columns(out: *mut SceneColumnDesc, cap: i32) -> i32 {
    let held = scene();
    if !out.is_null() && usize::try_from(cap).is_ok_and(|n| n >= COLUMNS.len()) {
        for (k, c) in COLUMNS.iter().enumerate() {
            let mut name = [0u8; 32];
            name[..c.name.len()].copy_from_slice(c.name.as_bytes());
            let at = held.column(k).unwrap_or(core::ptr::null_mut()).cast();
            // SAFETY: `k` is below `cap`, which the caller vouches for.
            unsafe { out.add(k).write(SceneColumnDesc { name, at, len: c.len() as i32, bytes: c.bytes as i32 }) };
        }
    }
    COLUMNS.len() as i32
}

/// One of the six record tables and where to read it; null for a number that names none.
///
/// # Safety
/// `view` has room for one view.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_scene_table(k: i32, view: *mut TableView) -> *mut SceneRows {
    let Some(t) = usize::try_from(k).ok().and_then(|k| scene().table(k)) else { return core::ptr::null_mut() };
    // SAFETY: the table lives as long as the process; `view` is the caller's.
    unsafe { view.write(SceneRows::lend(t)) };
    t
}

/// A table of its own for a self-check, ended by [`cxrs_scene_table_drop`].
///
/// # Safety
/// As [`cxrs_scene_table`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_scene_table_loose(cap: i32, view: *mut TableView) -> *mut SceneRows {
    let t = SceneRows::loose(cap.max(1) as usize);
    // SAFETY: just made; `view` is the caller's.
    unsafe { view.write(SceneRows::lend(t)) };
    t
}

/// # Safety
/// `t` came from [`cxrs_scene_table_loose`] and neither it nor its view is used again.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_scene_table_drop(t: *mut SceneRows) {
    // SAFETY: the caller's.
    unsafe { SceneRows::drop_loose(t) };
}

/// One row: its id, or 0 when the table is full.
///
/// # Safety
/// `t` is a table of this module, called from the game thread. The same holds for every call below.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_scene_alloc(t: *mut SceneRows) -> u32 {
    // SAFETY: the caller's.
    unsafe { (*t).alloc() }
}

/// Frees the row `id` names; 0, counted, when it names no live one.
///
/// # Safety
/// As [`cxrs_scene_alloc`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_scene_free(t: *mut SceneRows, id: u32) -> i32 {
    // SAFETY: the caller's.
    i32::from(unsafe { (*t).free(id) })
}

/// The first of `count` rows in a row, or 0.
///
/// # Safety
/// As [`cxrs_scene_alloc`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_scene_alloc_run(t: *mut SceneRows, count: i32) -> i32 {
    // SAFETY: the caller's.
    usize::try_from(count).ok().and_then(|n| unsafe { (*t).alloc_run(n) }).unwrap_or(0) as i32
}

/// Frees the run that starts at `first`; 0, counted, when none does.
///
/// # Safety
/// As [`cxrs_scene_alloc`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_scene_free_run(t: *mut SceneRows, first: i32) -> i32 {
    // SAFETY: the caller's. A negative row is past every table's end.
    i32::from(unsafe { (*t).free_run(first as usize) })
}

/// # Safety
/// As [`cxrs_scene_alloc`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_scene_mark(t: *mut SceneRows, i: i32, bits: u32) {
    // SAFETY: the caller's. A negative row is past every table's end.
    unsafe { (*t).mark(i as usize, bits) };
}

/// # Safety
/// As [`cxrs_scene_alloc`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_scene_take_dirty(t: *mut SceneRows) {
    // SAFETY: the caller's.
    unsafe { (*t).take_dirty() };
}

/// # Safety
/// As [`cxrs_scene_alloc`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_scene_trim(t: *mut SceneRows) {
    // SAFETY: the caller's.
    unsafe { (*t).trim() };
}

/// Gives row `i` what a new tenant starts with (`Fresh::Seed`, `Fresh::OwnId`).
///
/// # Safety
/// As [`cxrs_scene_alloc`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_scene_seed(t: *mut SceneRows, i: i32) {
    // SAFETY: the caller's. A negative row is past every table's end.
    unsafe { (*t).seed(i as usize) };
}

/// Clears the rest of row `i` (`Fresh::Empty`).
///
/// # Safety
/// As [`cxrs_scene_alloc`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_scene_empty(t: *mut SceneRows, i: i32) {
    // SAFETY: as above.
    unsafe { (*t).empty(i as usize) };
}

/// Empties the table for a self-check, and what it held for [`cxrs_scene_put_back`].
///
/// # Safety
/// As [`cxrs_scene_alloc`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_scene_set_aside(t: *mut SceneRows) -> *mut RecordTable {
    // SAFETY: the caller's.
    Box::into_raw(Box::new(unsafe { (*t).set_aside() }))
}

/// # Safety
/// As [`cxrs_scene_alloc`]; `had` came from [`cxrs_scene_set_aside`] of the same table and is not used again.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_scene_put_back(t: *mut SceneRows, had: *mut RecordTable) {
    // SAFETY: the caller's.
    unsafe { (*t).put_back(&Box::from_raw(had)) };
}

/// Where the piece links count what they refused.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_scene_piece_counts() -> *mut PieceCounts {
    scene().piece_counts()
}

/// Gives `piece` to `parent`: 0, or the reason it was refused (`LinkRefusal`).
///
/// # Safety
/// Called from the game thread. The same holds for every call below.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_scene_piece_link(parent: u32, piece: u32) -> i32 {
    // SAFETY: the caller's.
    unsafe { scene().links() }.link(parent, piece).err().map_or(0, |why| why as i32)
}

/// # Safety
/// As [`cxrs_scene_piece_link`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_scene_piece_unlink(parent: u32, piece: u32) -> i32 {
    // SAFETY: the caller's.
    i32::from(unsafe { scene().links() }.unlink(parent, piece))
}

/// # Safety
/// As [`cxrs_scene_piece_link`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_scene_piece_drop_all(parent: u32) {
    // SAFETY: the caller's.
    unsafe { scene().links() }.drop_all(parent);
}

/// # Safety
/// As [`cxrs_scene_piece_link`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_scene_piece_forget(i: i32) {
    // SAFETY: the caller's. A negative row is past the table's end.
    unsafe { scene().links() }.forget(i as usize);
}

/// Counts a walk C# ended early, at a ring's first lap or at the cap.
///
/// # Safety
/// As [`cxrs_scene_piece_link`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_scene_piece_walk_cut(ring: i32) {
    // SAFETY: the caller's.
    let counts = unsafe { scene().links() }.counts;
    *(if ring != 0 { &mut counts.rings } else { &mut counts.capped }) += 1;
}

/// Looks through one share of the live rows for ids whose record is gone; returns the passes finished so far.
///
/// # Safety
/// As [`cxrs_scene_piece_link`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_scene_audit() -> i64 {
    // SAFETY: the caller's.
    unsafe { scene().audit() }
}

/// Dead ids the last finished pass found in the `k`th column that holds ids; `column` gets that column's place in
/// [`cxrs_scene_columns`]' order. -1 past the last.
///
/// # Safety
/// As [`cxrs_scene_piece_link`]; `column` has room for one.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_scene_audited(k: i32, column: *mut i32) -> i32 {
    // SAFETY: the caller's. A negative place is past the last column.
    let Some((at, found)) = (unsafe { scene().audited(k as usize) }) else { return -1 };
    // SAFETY: the caller's.
    unsafe { column.write(at as i32) };
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_table_is_read_in_place_and_takes_any_index() {
        // SAFETY: one thread, a table of its own, dropped last; the view is read between the calls.
        unsafe {
            let mut view = core::mem::MaybeUninit::<TableView>::uninit();
            let t = cxrs_scene_table_loose(64, view.as_mut_ptr());
            let v = view.assume_init();
            let id = cxrs_scene_alloc(t);
            assert_eq!((id, (*v.head).live, (*v.head).cap), (1, 1, 64));
            assert_eq!(cxrs_scene_alloc_run(t, 3), 2);
            assert_eq!([0, -1, 65].map(|n| cxrs_scene_alloc_run(t, n)), [0; 3]);
            assert_eq!(((*v.head).held, (*v.head).dirty_n, *v.dirty_list.add(3)), (4, 4, 4));
            cxrs_scene_mark(t, 2, 8);
            cxrs_scene_mark(t, -1, 8);
            cxrs_scene_mark(t, 64, 8);
            cxrs_scene_seed(t, -1);
            cxrs_scene_empty(t, 64);
            assert_eq!((*v.dirty.add(2), (*v.head).refused_marks), (128 | 8, 2));
            cxrs_scene_take_dirty(t);
            let had = cxrs_scene_set_aside(t);
            assert_eq!(((*v.head).live, *v.slot_gen.add(2)), (0, 0));
            cxrs_scene_put_back(t, had);
            assert_eq!([2, 2, -1, 1].map(|first| cxrs_scene_free_run(t, first)), [1, 0, 0, 0]);
            assert_eq!([id, id, 0].map(|id| cxrs_scene_free(t, id)), [1, 0, 0]);
            cxrs_scene_trim(t);
            assert_eq!(((*v.head).live, (*v.head).high, (*v.head).refused_frees), (0, 2, 4));
            cxrs_scene_table_drop(t);
            // the six make every column, 240 MB that Miri would keep a shadow of
            assert!(cfg!(miri) || [6, -1].iter().all(|&k| cxrs_scene_table(k, view.as_mut_ptr()).is_null()));
        }
    }
}
