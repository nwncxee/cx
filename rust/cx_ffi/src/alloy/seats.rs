//! C ABI of the draw seats and the frame's fold (`cx_host::services::alloy::seats`), C# side `managed/Alloy/Scene/SeatTable.cs`.
//!
//! # Safety, for every call here
//! `t` is what [`cxrs_seats_new`] answered and not given back, `grid` what `cxrs_grid_new` did. The game thread alone makes these
//! calls; the columns are read by any thread in between. A part, a slot or a recipe nobody has changes nothing. Any other pointer
//! has room for what its call writes.

use alloc::boxed::Box;

use cx_core::alloy::db::box_grid::BoxGrid;
use cx_core::alloy::db::fold::{Go, Line, Tally};
use cx_core::alloy::db::seats::{Books, Churn, Clocks, Counts, Gate, SeatView};
use cx_host::services::alloy::seats::SeatDesk;

use crate::{laid_out, layout};

/// Every struct of this ABI, as `SeatTable.Open` measures it.
const LAYOUT: [usize; 70] = layout! {
    SeatView { books clocks part recipe gate free first next slots recipes }
    Books { high live free avail tenancy seated released refused still movers }
    Clocks { set still movers scenery tiles }
    Gate { rec_gen rec_frame rec_enroll enroll tex_stale out_strikes out_enroll out_until }
    Line { what how still waits slot row with }
    Tally { seated released rewritten still_last recycled bad_ranges overflow waiting owed still_objects still_parts still_object_marks
        still_part_marks }
    Churn { object times }
    Counts { high live free avail }
    Lines { at n }
};

/// The lines of a piece, good until the next piece.
#[repr(C)]
pub struct Lines {
    at: *mut Line,
    n: i32,
}

/// Empty seats, and where their columns are for as long as they live. Null when C# lays one of the structs out in another way:
/// `theirs` are its numbers for [`LAYOUT`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_seats_new(view: *mut SeatView, theirs: *const i32, n: i32) -> *mut SeatDesk {
    // SAFETY: see the module's.
    unsafe { open(view, theirs, n, SeatDesk::live) }
}

/// # Safety
/// As [`cxrs_seats_new`], and `desk` is over a scene database that outlives it.
unsafe fn open(view: *mut SeatView, theirs: *const i32, n: i32, desk: impl FnOnce() -> Box<SeatDesk>) -> *mut SeatDesk {
    // SAFETY: see the module's.
    if !unsafe { laid_out(theirs, n, &LAYOUT) } {
        return core::ptr::null_mut();
    }
    let t = desk();
    // SAFETY: see the module's.
    unsafe { view.write(t.seats.view()) };
    Box::into_raw(t)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_seats_free(t: *mut SeatDesk) {
    if !t.is_null() {
        // SAFETY: see the module's.
        drop(unsafe { Box::from_raw(t) });
    }
}

/// The slot `part` draws `recipe` in, -1 when the table is full; `line` is what C# writes there.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_seats_seat(t: *mut SeatDesk, part: i32, recipe: i32, line: *mut Line) -> i32 {
    // SAFETY: see the module's.
    unsafe {
        let (slot, said) = (*t).seat(part, recipe);
        line.write(said);
        slot
    }
}

/// Takes `part` out of its slot; `line` is what C# forgets there.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_seats_release(t: *mut SeatDesk, part: i32, line: *mut Line) {
    // SAFETY: see the module's.
    unsafe { line.write((*t).release(part)) };
}

/// What `part` draws by `recipe` changed in place. Whether it is a still one.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_seats_retold(t: *mut SeatDesk, part: i32, recipe: i32) -> u8 {
    // SAFETY: see the module's.
    unsafe { &mut *t }.retold(part, recipe).into()
}

/// `part` stands in for a chunk of tiles, or no longer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_seats_stand_in(t: *mut SeatDesk, part: i32, does: i32) {
    if let Ok(part) = usize::try_from(part) {
        // SAFETY: see the module's.
        unsafe { &mut *t }.seats.stand_in(part, does != 0);
    }
}

/// Who came and went since the last call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_seats_churn(t: *mut SeatDesk, out: *mut Churn) {
    // SAFETY: see the module's.
    unsafe { out.write((*t).seats.take_churn()) };
}

/// For a check: the counts as `n` says, with `back` set after every slot taken since is emptied.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_seats_count(t: *mut SeatDesk, n: Counts, back: i32) {
    // SAFETY: see the module's.
    let seats = &mut unsafe { &mut *t }.seats;
    if back != 0 { seats.put_back(n) } else { seats.count(n) }
}

/// For a check: writes a slot's part and recipe and nothing else.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_seats_name(t: *const SeatDesk, slot: i32, part: i32, recipe: i32) {
    if let Ok(slot) = usize::try_from(slot) {
        // SAFETY: see the module's.
        unsafe { &*t }.seats.name(slot, part, recipe);
    }
}

/// Folds what was marked since the last frame when `begin` is 0, or 1 on a check's own scenes. Less goes on with it: -1 after the last
/// piece, -2 in a later frame than the last piece's, which broke off.
/// 1 when it goes on after these lines, whatever they answer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_fold_step(t: *mut SeatDesk, grid: *mut BoxGrid, begin: i32, lines: *mut Lines, tally: *mut Tally) -> i32 {
    // SAFETY: see the module's.
    unsafe {
        let t = &mut *t;
        let go = match begin {
            0 => Go::Begin,
            1.. => Go::Check,
            -1 => Go::On,
            _ => Go::Resume,
        };
        let more = t.step(&mut *grid, go);
        tally.write(*t.fold.tally());
        let l = t.fold.lines();
        lines.write(Lines { at: l.as_mut_ptr(), n: l.len() as i32 });
        more.into()
    }
}

/// A part the fold found without a recipe was offered one, and had marks `d`: the rest of its fold, at most two lines.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_fold_made(t: *mut SeatDesk, grid: *mut BoxGrid, part: i32, d: u32, lines: *mut [Line; 2], tally: *mut Tally) {
    // SAFETY: see the module's.
    unsafe {
        let t = &mut *t;
        lines.write(t.made(&mut *grid, part, d));
        tally.write(*t.fold.tally());
    }
}

/// Looks through a 64th of the seats, the parts and the objects for what the others do not know of; the whole passes so far. After a
/// fold, before anything is marked again.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_seats_audit(t: *mut SeatDesk, grid: *const BoxGrid) -> i64 {
    // SAFETY: see the module's.
    unsafe { (*t).audit(&*grid) }
}

/// What the last whole pass found of the `k`th kind, -1 past the last; `name` gets what it is called and `len` how long that is.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_seats_audited(t: *const SeatDesk, k: i32, name: *mut *const u8, len: *mut i32) -> i32 {
    // SAFETY: see the module's.
    unsafe {
        let Some((called, found)) = usize::try_from(k).ok().and_then(|k| (*t).audit.found(k)) else { return -1 };
        name.write(called.as_ptr());
        len.write(called.len() as i32);
        found
    }
}

/// What the session's folds met starts from zero.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_fold_forget(t: *mut SeatDesk, tally: *mut Tally) {
    // SAFETY: see the module's.
    unsafe {
        (*t).fold.forget();
        tally.write(*(*t).fold.tally());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::{vec, vec::Vec};
    use core::ptr::null_mut;
    use cx_core::alloy::db::fold::Do;
    use cx_core::alloy::db::scene_columns::{COLUMNS, SceneTable, column_named};
    use cx_core::alloy::db::seats::Sizes;
    use cx_core::graphics::tex_slots::shared::Cell;
    use cx_host::services::alloy::scene_tables::SceneRows;
    use cx_host::services::alloy::seats::World;

    const PARTS: usize = 6;

    /// Every call over a table that [`cxrs_seats_new`] makes by the same steps, but for how many rows it and the scene's columns have:
    /// those of the game's size are too many to make here.
    #[test]
    fn the_calls_as_csharp_makes_them() {
        let ours = LAYOUT.map(|n| n as i32);
        let sizes = Sizes { slots: 3, recipes: 2, parts: PARTS, objects: 4 };
        let (objects, parts, scenes) = (SceneRows::loose(4), SceneRows::loose(PARTS), SceneRows::loose(3));
        // SAFETY: every pointer is to a local with room; the desk and the grid are freed once, before what they read.
        unsafe {
            let (scene, object) = ((*scenes).alloc(), (*objects).alloc());
            let first = (*parts).alloc_run(4).unwrap();
            let row = object as usize & 0xF_FFFF;
            // each column its own memory, of as many rows as the largest table here has
            let mut columns: Vec<Vec<u128>> = COLUMNS.iter().map(|c| vec![0; (c.bytes * PARTS).div_ceil(16)]).collect();
            let at: Vec<*mut u8> = columns.iter_mut().map(|c| c.as_mut_ptr().cast()).collect();
            let recipes: *mut i32 = at[column_named("PartRecipe", 4)].cast();
            for p in 0..PARTS {
                at[column_named("PartObj", 4)].cast::<u32>().add(p).write(object);
                at[column_named("PartSlot", 4)].cast::<i32>().add(p).write(-1);
                recipes.add(p).write(if p == first + 1 { -1 } else { 1 });
            }
            for (name, v) in [("ObjPartFirst", first as i32), ("ObjPartCount", 4), ("ObjScene", scene as i32)] {
                at[column_named(name, 4)].cast::<i32>().add(row).write(v);
            }
            at[column_named("ObjFlags", 2)].cast::<u16>().add(row).write(4);
            at[column_named("ObjSphere", 16)].cast::<[f32; 4]>().add(row).write([1.0; 4]);
            at[column_named("SceneIsWorld", 1)].add(scene as usize & 0xF_FFFF).write(1);
            let world = World::of(
                &at,
                |t| match t {
                    SceneTable::Objects => objects,
                    SceneTable::Parts => parts,
                    _ => scenes,
                },
                sizes,
            );
            let mut view = core::mem::MaybeUninit::uninit();
            let t = open(view.as_mut_ptr(), ours.as_ptr(), 70, || SeatDesk::over(world, 4));
            let v = view.assume_init();
            let mut grid = BoxGrid::new(4, true);
            let grid = &raw mut grid;

            let mut lines = Lines { at: null_mut(), n: -1 };
            let mut tally = Tally::default();
            let mut step = |begin| {
                let more = cxrs_fold_step(t, grid, begin, &mut lines, &mut tally);
                let of: Vec<Line> = (0..lines.n as usize).map(|k| *lines.at.add(k)).collect();
                (more, of, lines.at, tally)
            };
            // the first part gets a seat, the second waits for its recipe, and nobody may sit down before that was offered
            let (more, said, at, _) = step(0);
            use Do::*;
            assert_eq!((more, said.iter().map(|l| l.what).collect::<Vec<_>>()), (1, vec![Joined, Born, Seat, Stage, Born, Unmade]));
            assert_eq!((said[2].slot, (*v.part).get(), (*v.gate).enroll.get(), said[2].still), (0, first as i32, 2, 1));
            recipes.add(first + 1).write(0);
            let (mut two, mut now) = ([Line::default(); 2], Tally::default());
            cxrs_fold_made(t, grid, said[5].row, said[5].with as u32, &mut two, &mut now);
            assert_eq!((two.map(|l| (l.what, l.slot)), now.seated), ([(Seat, 1), (Stage, 1)], 2));
            // both could not be staged: they are asked for again
            (*at.add(3)).waits = 1;
            (*at.add(5)).waits = 1;
            let (more, said, at, now) = step(-1);
            assert_eq!((more, said.iter().map(|l| l.what).collect::<Vec<_>>()), (1, vec![Born, Seat, Stage, Born, Stage, Stage]));
            assert_eq!((now.waiting, now.seated, (*v.books).refused.get()), (2, 3, 1), "the fourth finds the table full");
            (*at.add(4)).waits = 1;
            let (more, said, _, mut now) = step(-1);
            assert_eq!((more, said.len(), now.waiting), (0, 0, 1));
            assert_eq!(step(0).1.len(), 1, "who waits is asked every frame");

            cxrs_fold_forget(t, &mut now);
            assert_eq!((now.seated, now.still_parts, now.waiting), (0, 0, 1), "who waits is no count of the session's");

            // the third has no seat because the table is full, and is in line for one: nothing is wrong
            while cxrs_seats_audit(t, grid) < 1 {}
            let (mut called, mut len) = (core::ptr::null(), 0);
            let mut audited = |k| (cxrs_seats_audited(t, k, &mut called, &mut len), len);
            assert_eq!((0..8).map(|k| audited(k).0).collect::<Vec<_>>(), [0; 8]);
            assert_eq!((audited(0).1, audited(8).0, audited(-1).0), ("seats out of order".len() as i32, -1, -1));

            // by hand, as the proxies are seated
            let mut l = Line::default();
            assert_eq!((cxrs_seats_seat(t, first as i32, 0, &mut l), l.what, l.with), (0, Change, 1));
            assert_eq!((cxrs_seats_seat(t, first as i32, 0, &mut l), l.what), (0, Nothing));
            assert_eq!((cxrs_seats_seat(t, first as i32 + 3, 0, &mut l), l.what), (-1, Nothing));
            for part in [-1, PARTS as i32, i32::MAX] {
                assert_eq!((cxrs_seats_seat(t, part, 0, &mut l), l.what, cxrs_seats_retold(t, part, 0)), (-1, Nothing, 0));
                cxrs_seats_release(t, part, &mut l);
                cxrs_seats_stand_in(t, part, 1);
                cxrs_seats_name(t, part, 7, 7);
                cxrs_fold_made(t, grid, part, 0, &mut two, &mut now);
                assert_eq!((l.what, two), (Nothing, [Line::default(); 2]));
            }
            assert_eq!(cxrs_seats_retold(t, first as i32, 1), 1);
            cxrs_seats_release(t, first as i32, &mut l);
            assert_eq!((l.what, l.slot, *v.free.cast::<i32>(), (*v.books).free.get()), (Vacate, 0, 0, 1));
            let mut churn = Churn::default();
            cxrs_seats_churn(t, &mut churn);
            assert_eq!(((*v.books).still.get(), churn.object[0], churn.times[0]), (0, row as i32, 4));
            cxrs_seats_name(t, 2, 5, 1);
            assert_eq!(((*v.part.add(2)).get(), (*v.recipe.add(2)).get()), (5, 1));
            cxrs_seats_count(t, Counts::default(), 1);
            assert_eq!(((*v.books).high.get(), (*v.part.add(2)).get(), (*v.clocks).movers.get()), (0, -1, 2));

            let mut other = ours;
            other[12] += 1;
            for (theirs, n) in [(other.as_ptr(), 70), (ours.as_ptr(), 69), (core::ptr::null(), 70)] {
                assert!(cxrs_seats_new(null_mut(), theirs, n).is_null());
            }
            cxrs_seats_free(t);
            cxrs_seats_free(null_mut());
            for table in [objects, parts, scenes] {
                SceneRows::drop_loose(table);
            }
        }
    }
}
