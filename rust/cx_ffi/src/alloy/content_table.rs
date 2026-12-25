//! The content rows for C#. A table is one [`Table`], made and let go of by C#; every call takes it, and a row number, recipe or
//! object it does not know changes nothing.

use alloc::boxed::Box;

use cx_core::alloy::core::content_pool::{CONTENT_LANES, span_of};
use cx_core::alloy::db::content_table::{Counts, Fill, Live, PALETTES, Row};
use cx_core::formats::mtr::Material;
use cx_host::services::alloy::content_table::{Head, Table};

use super::content_rows::Words;
use crate::{bytes_from_raw_mut, laid_out, layout};

/// No row, and no room was found for one before.
const NONE: i32 = -1;
/// No row, for the first time.
const FIRST_REFUSED: i32 = -2;

/// # Safety
/// `at` must be null or valid for `n` elements nobody else touches for `'a`.
unsafe fn list_mut<'a, T>(at: *mut T, n: i32) -> &'a mut [T] {
    if at.is_null() || n <= 0 { &mut [] } else { unsafe { core::slice::from_raw_parts_mut(at, n as usize) } }
}

fn told(row: Result<i32, bool>) -> i32 {
    row.unwrap_or_else(|first| if first { FIRST_REFUSED } else { NONE })
}

/// The pool entries a row of `lanes` lanes takes.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_content_span_of(lanes: i32) -> i32 {
    span_of((lanes.max(0) as u32).min(CONTENT_LANES)) as i32
}

/// Every struct of this ABI, as `ContentTable.Open` measures it.
const LAYOUT: [usize; 25] = layout! {
    Head { epoch freed used cap parked }
    Row { at lanes lanes_at }
    Live { owner obj filled }
    Due { owner obj epoch }
    Books { counts room first_free_word pool_top free_spans object_rows }
};

/// An empty table; null when C# lays one of the structs out in another way: `theirs` are its numbers for [`LAYOUT`].
///
/// # Safety
/// `theirs` must be null or valid for `n` elements.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_content_new(theirs: *const i32, n: i32) -> *mut Table {
    if !unsafe { laid_out(theirs, n, &LAYOUT) } {
        return core::ptr::null_mut();
    }
    Box::into_raw(Box::new(Table::new()))
}

/// # Safety
/// `t` must be null or what [`cxrs_content_new`] answered, given back once and with nobody in a call that takes it. So must
/// the `t` of every call here be, and not given back.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_content_free(t: *mut Table) {
    if !t.is_null() {
        drop(unsafe { Box::from_raw(t) });
    }
}

/// The words C# reads without a call, good for as long as the table is.
///
/// # Safety
/// As [`cxrs_content_free`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_content_head(t: *const Table) -> *const Head {
    unsafe { &(*t).head }
}

/// The row of `recipe` and `obj`, 0 for the material's own; -1 for none. With `make` 0 only one that is there, with 1 a new one
/// where there is none, with 2 a new one unasked. -2 is the first refusal of a full table.
///
/// # Safety
/// As [`cxrs_content_free`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_content_row(t: *const Table, recipe: i32, obj: u32, make: i32) -> i32 {
    unsafe { &*t }.with(|r| match make {
        0 => r.find(recipe, obj).unwrap_or(NONE),
        1 => told(r.find_or_alloc(recipe, obj)),
        _ => told(r.alloc(recipe, obj)),
    })
}

/// Recipe `recipe` is going, with its row `row` and every object's row over it.
///
/// # Safety
/// As [`cxrs_content_free`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_content_release(t: *const Table, row: i32, recipe: i32) {
    unsafe { &*t }.with(|r| r.free(row, recipe));
}

/// Object `obj` has no values of its own any more, or, where it is only `touched`, other ones.
///
/// # Safety
/// As [`cxrs_content_free`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_content_object(t: *const Table, obj: u32, touched: i32) {
    let t = unsafe { &*t };
    if touched == 0 {
        t.with(|r| r.free_object(obj));
    } else {
        t.with(|r| r.touch_object(obj));
        t.stir();
    }
}

/// The rows are to be looked over again at the next upload.
///
/// # Safety
/// As [`cxrs_content_free`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_content_stir(t: *const Table) {
    unsafe { &*t }.stir();
}

/// A GPU reads the table from now on, or, `on` 0, none does any more: what waited for one goes back.
///
/// # Safety
/// As [`cxrs_content_free`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_content_drawn(t: *const Table, on: i32) {
    unsafe { &*t }.with(|r| r.drawn(on != 0));
}

/// What to ask the GPU about for the rows given back: a number for [`cxrs_content_passed`] once all that is recorded by now has
/// run, 0 for nothing.
///
/// # Safety
/// As [`cxrs_content_free`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_content_ask(t: *const Table) -> i32 {
    unsafe { &*t }.with(|r| r.ask().unwrap_or(0))
}

/// # Safety
/// As [`cxrs_content_free`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_content_passed(t: *const Table, ask: i32) {
    unsafe { &*t }.with(|r| r.passed(ask));
}

/// # Safety
/// As [`cxrs_content_free`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_content_short(t: *const Table, share: i32) -> i32 {
    unsafe { &*t }.with(|r| r.short(share)) as i32
}

/// The live rows, the lowest first, up to `n` of them into `out`, and the table's version with them; answers how many there are.
///
/// # Safety
/// As [`cxrs_content_free`]; `out` must be null or valid for `n` elements, `version` null or writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_content_live(t: *const Table, out: *mut Live, n: i32, version: *mut i64) -> i32 {
    let out = unsafe { list_mut(out, n) };
    unsafe { &*t }.with(|r| {
        out.iter_mut().zip(r.live_rows()).for_each(|(to, row)| *to = row);
        if let Some(v) = unsafe { version.as_mut() } {
            *v = r.version();
        }
        r.used()
    })
}

/// What to fill: a row, and whose it has to be still. `owner` -1 fills it whosever it is.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Due {
    row: i32,
    owner: i32,
    obj: u32,
    /// The layout it is filled for, noted beside it; -1 notes none.
    epoch: i32,
}

/// Fills a row's lanes. Answers 0 when it is not `due.owner`'s any more, 1 when it was filled, 2 when the pool had no room for it,
/// 3 for the first time that happened.
///
/// # Safety
/// As [`cxrs_content_free`]; `due` must be readable, `mtr` null or a material that is not given back while this runs, the rest as
/// [`Words::read`] says.
#[allow(clippy::too_many_arguments)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_content_fill_row(
    t: *const Table,
    due: *const Due,
    mtr: *const Material,
    head: *const [u32; 4],
    uniforms: u32,
    overs: u32,
    text: *const u16,
    text_len: u32,
) -> i32 {
    let due = unsafe { *due };
    let mtr = unsafe { mtr.as_ref() };
    let (uniforms, overs) = unsafe { Words { head, uniforms, overs, text, text_len }.read() };
    let of = (due.owner >= 0).then_some((due.owner, due.obj));
    match unsafe { &*t }.with(|r| r.fill(due.row, of, (due.epoch >= 0).then_some(due.epoch), mtr, uniforms, overs)) {
        Fill::Gone => 0,
        Fill::Filled => 1,
        Fill::NoRoom { first: false } => 2,
        Fill::NoRoom { first: true } => 3,
    }
}

/// Puts four palette handles into each of `n` rows that is still the recipe's it was; one that is 0 becomes `none`. `rows[i].filled`
/// is 1 after for a row whose handles moved, else 0. Answers how many moved.
///
/// # Safety
/// As [`cxrs_content_free`]; `rows` must be valid for `n` elements and `handles` for four times as many.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_content_palettes(t: *const Table, rows: *mut Live, handles: *const [u64; PALETTES], n: i32, none: u64) -> i32 {
    if handles.is_null() {
        return 0;
    }
    let rows = unsafe { list_mut(rows, n) };
    let handles = unsafe { core::slice::from_raw_parts(handles, rows.len()) };
    unsafe { &*t }.with(|r| {
        let mut moved = 0;
        for (row, handles) in rows.iter_mut().zip(handles) {
            row.filled = r.set_palettes(row.row, row.owner, handles, none) as i32;
            moved += row.filled;
        }
        moved
    })
}

/// One palette handle into a row, whosever it is.
///
/// # Safety
/// As [`cxrs_content_free`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_content_handle(t: *const Table, row: i32, k: i32, handle: u64) -> i32 {
    unsafe { &*t }.with(|r| r.set_handle(row, usize::try_from(k).unwrap_or(PALETTES), handle)) as i32
}

/// The GPU's block into `into` if that has room: answers its bytes, and nothing was written when they are more than `len`.
///
/// # Safety
/// As [`cxrs_content_free`]; `into` must be valid for `len` bytes and `rows` writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_content_snapshot(t: *const Table, into: *mut u8, len: usize, rows: *mut i32) -> usize {
    let into = unsafe { bytes_from_raw_mut(into, len) };
    unsafe { &*t }.with(|r| {
        let (bytes, extent) = r.snapshot_size();
        if let Some(to) = into.get_mut(..bytes) {
            r.snapshot(to);
            unsafe { rows.write(extent as i32) };
        }
        bytes
    })
}

/// A lane of a row: 0 when the row has none such, 1 when it is off, 2 when the material states it.
///
/// # Safety
/// As [`cxrs_content_free`]; `value` must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_content_lane(t: *const Table, row: i32, lane: i32, value: *mut [f32; 4]) -> i32 {
    let Some((on, v)) = unsafe { &*t }.with(|r| r.lane(row, lane)) else { return 0 };
    unsafe { value.write(v) };
    1 + on as i32
}

/// Row `row`, whose it is, and the pool entries it has; 0 past the table.
///
/// # Safety
/// As [`cxrs_content_free`]; `out`, `whose` and `span` must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_content_at(t: *const Table, row: i32, out: *mut Row, whose: *mut Live, span: *mut u32) -> i32 {
    let Some(at) = unsafe { &*t }.with(|r| Some((*r.row(row)?, r.whose(row)?, r.spans().row_len(row as usize)))) else { return 0 };
    unsafe {
        out.write(at.0);
        whose.write(at.1);
        span.write(at.2);
    }
    1
}

/// The table's sums. The object rows' are counted only where they are asked for: that walks them all.
#[repr(C)]
pub struct Books {
    counts: Counts,
    room: i32,
    first_free_word: i32,
    pool_top: i32,
    free_spans: i32,
    object_rows: [i32; 3],
    pad: i32,
}

/// # Safety
/// As [`cxrs_content_free`]; `out` must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_content_books(t: *const Table, objects: i32, out: *mut Books) {
    let books = unsafe { &*t }.with(|r| Books {
        counts: r.counts(),
        room: r.room() as i32,
        first_free_word: r.first_free_word() as i32,
        pool_top: r.spans().pool_top() as i32,
        free_spans: r.spans().free_count() as i32,
        object_rows: if objects != 0 { r.object_counts().map(|n| n as i32) } else { [0; 3] },
        pad: 0,
    });
    unsafe { out.write(books) };
}

/// For a check: at most `cap` rows, or with -1 as many as there are again. `freeze` lets no lanes past those given out.
///
/// # Safety
/// As [`cxrs_content_free`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_content_limit(t: *const Table, cap: i32, freeze: i32) {
    unsafe { &*t }.with(|r| if freeze != 0 { r.freeze_pool() } else { r.set_cap((cap >= 0).then_some(cap)) });
}

#[cfg(test)]
pub(super) mod tests;
