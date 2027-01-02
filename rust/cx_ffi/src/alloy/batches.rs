//! C ABI of the batches of a pass (`cx_core::alloy::db::batches`), C# side `managed/Alloy/Scene/BatchTable.cs`.
//!
//! # Safety, for every call here
//! `t` is what [`cxrs_batches_new`] answered and not given back, `route`, `order` and `grid` what their own calls did. The game thread
//! alone makes these calls. What a pass points to is as [`Pass`] has it.

use alloc::boxed::Box;

use cx_core::alloy::db::arena::shared::Head;
use cx_core::alloy::db::batches::keep::{AreaKeys, BucketHolds, Charted, Clocks, DISSOLVED_RING, Holds, Keys, Owner, ViewKeys};
use cx_core::alloy::db::batches::{Batch, Batches, Built, Chart, EQUAL, Mover, NEARER, Pass, Task, View};
use cx_core::alloy::db::box_grid::BoxGrid;
use cx_core::alloy::db::order::Order;
use cx_core::alloy::db::recipes::Recipes;
use cx_core::alloy::db::route::{Route, Routed, Scene};
use cx_core::alloy::db::seats::SeatView;
use cx_core::alloy::db::stage::{MAPS, Row};
use cx_core::alloy::renderer_batches::types::{CullSrcRecPod, StaticWatchPod};
use cx_host::services::alloy::route::live;
use cx_host::services::alloy::seats::SeatDesk;

use crate::{laid_out, layout};

/// Every struct of this ABI, as `BatchTable.Open` measures it, and the depth tests by their numbers.
const LAYOUT: [usize; 186] = layout! {
    Pass { route stage maps fluid dissolved area keys clocks flags kept fluid_words }
    Keys { handles world_textures scene switches epoch still falls fluid order textures charts levels ghost mirror area view }
    AreaKeys { seats order }
    ViewKeys { seats tenancy visible player scale px1 px2 bias char_px1 char_px2 switches }
    Clocks { dissolve shown wet bobs }
    Built { batches draws cutouts blended water glows glass coverage free_from free_to movers moved task_count tasks kept taken posed dangly
        spreads spread triangles charted two_sided gobs cull_cuts fading by by_blended }
    Batch { start len vao texture feat mode cls src dst wash lit dissolves no_cull coverage decal stained kinds }
    CullSrcRecPod { index_count first_index base_vertex slot batch out_base index_count1 first_index1 index_count2 first_index2 }
    Mover { draw test }
    Chart { sig range known }
    Task { what slot range }
    Charted { slot range count }
    View { batch slot source mover chart mask slots charts }
    StaticWatchPod { slot part dissolve_lt1 can_cut }
    Owner { object root id shown }
    Holds { watch owner waiting waiting_blended dissolved watched owners waits waits_blended words routed build valid area named blended
        named_blended }
    BucketHolds { batch slot source level charted batches draws charts first_batch first_draw spreads lo hi radius triangles
        chart_triangles cull_cuts two_sided gobs fading by }
    [u8; EQUAL] { }
    [u8; NEARER] { }
    [u8; DISSOLVED_RING] { }
    Row { }
    [i32; MAPS] { }
};

/// Seats the arena can have.
const CHARTS: usize = cx_core::alloy::db::arena::shared::MAX_SEATS;

/// The batches over the seats at `seats`, the ranges at `arena` and the scene database there is; `view` is where C# reads them. Null
/// without one of these, and when C# lays one of the structs out in another way: `theirs` are its numbers for [`LAYOUT`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_batches_new(
    seats: *const SeatDesk, arena: *const Head, view: *mut View, theirs: *const i32, n: i32,
) -> *mut Batches {
    if seats.is_null() || arena.is_null() || view.is_null() {
        return core::ptr::null_mut();
    }
    // SAFETY: `seats` is what `cxrs_seats_new` answered and `arena` what `cxrs_arena_view` did; neither is given back before these are.
    unsafe { open((*seats).seats.view(), arena, live, |range| super::arena::cxrs_arena_mark_static(range), CHARTS, view, theirs, n) }
}

/// # Safety
/// As [`cxrs_batches_new`]; `view` has room for one and `theirs` has `n` numbers.
#[allow(clippy::too_many_arguments)]
unsafe fn open(
    seats: SeatView, arena: *const Head, scene: impl FnOnce() -> Scene, mark: fn(i32), charts: usize, view: *mut View,
    theirs: *const i32, n: i32,
) -> *mut Batches {
    // SAFETY: as said.
    unsafe {
        if !laid_out(theirs, n, &LAYOUT) {
            return core::ptr::null_mut();
        }
        let t = Box::new(Batches::over(seats, scene(), arena, mark, charts));
        view.write(t.view());
        Box::into_raw(t)
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_batches_free(t: *mut Batches) {
    if !t.is_null() {
        // SAFETY: see the module's.
        drop(unsafe { Box::from_raw(t) });
    }
}

/// Routes what is not kept of a pass, when what is kept stands: see [`Batches::again`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_batches_again(
    t: *mut Batches, route: *mut Route, order: *const Order, grid: *mut BoxGrid, pass: *const Pass, did: *mut Routed,
) -> i32 {
    // SAFETY: see the module's; `did` has room for one, and all zeros is nothing routed.
    unsafe {
        did.write(Routed::nothing());
        (*t).again(&*pass, &mut *route, &*order, &mut *grid, &mut *did)
    }
}

/// Routes all of a pass: see [`Batches::whole`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_batches_whole(
    t: *mut Batches, prepared: i32, route: *mut Route, order: *const Order, grid: *mut BoxGrid, pass: *const Pass, did: *mut Routed,
) {
    // SAFETY: as above.
    unsafe {
        did.write(Routed::nothing());
        (*t).whole(&*pass, prepared != 0, &mut *route, &*order, &mut *grid, &mut *did);
    }
}

/// Cuts and draws what was staged of the pass that was routed last: see [`Batches::build`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_batches_build(t: *mut Batches, pass: *const Pass, did: *mut Built) {
    // SAFETY: see the module's; `did` has room for one.
    unsafe { did.write((*t).build(&*pass)) };
}

/// The first half of [`cxrs_batches_build`], for a check that comes between.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_batches_cut(t: *mut Batches, pass: *const Pass) {
    // SAFETY: see the module's.
    unsafe { (*t).cut(&*pass) };
}

/// ... and the second.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_batches_draw(t: *mut Batches, pass: *const Pass, did: *mut Built) {
    // SAFETY: see the module's; `did` has room for one.
    unsafe { did.write((*t).draw(&*pass)) };
}

/// The draws of bucket `b` of the kept pass `k` that take baked light: how many, and at `list` where they are until the next pass.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_batches_charted(t: *const Batches, k: i32, b: i32, list: *mut *const Charted) -> i32 {
    let (Ok(k), Ok(b)) = (usize::try_from(k), usize::try_from(b)) else { return 0 };
    // SAFETY: see the module's; `list` has room for one.
    unsafe {
        let all = (*t).charted(k, b);
        list.write(all.as_ptr());
        all.len() as i32
    }
}

/// See [`Batches::let_go`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_batches_let_go(t: *mut Batches) {
    // SAFETY: see the module's.
    unsafe { (*t).let_go() };
}

/// See [`Batches::forget`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_batches_forget(t: *mut Batches) {
    // SAFETY: see the module's.
    unsafe { (*t).forget() };
}

/// Looks through a share of the draws of the kept pass whose turn it is, and of what is kept of it, for what speaks of somebody who is gone; with
/// `all` through the whole pass at once, for a check. The whole walks so far. See [`Batches::audit`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_batches_audit(t: *mut Batches, pass: *const Pass, recipes: *const Recipes, all: i32) -> i64 {
    // SAFETY: see the module's; `recipes` is what `cxrs_recipes_new` answered, and `pass` was just built.
    unsafe {
        let view = (*recipes).lent().view();
        if all != 0 {
            (*t).audit_all(&*pass, &view);
        }
        (*t).audit(&*pass, &view)
    }
}

/// What the last whole walk found of the `k`th kind, -1 past the last; `name` gets what it is called and `len` how long that is.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_batches_audited(t: *const Batches, k: i32, name: *mut *const u8, len: *mut i32) -> i32 {
    // SAFETY: see the module's; `name` and `len` have room for one each.
    unsafe {
        let Some((called, found)) = usize::try_from(k).ok().and_then(|k| (*t).audited(k)) else { return -1 };
        name.write(called.as_ptr());
        len.write(called.len() as i32);
        found
    }
}

/// What the kept pass `k` holds, for a check: 0 for none.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_batches_holds(t: *const Batches, k: i32, to: *mut Holds) -> i32 {
    // SAFETY: see the module's; `to` has room for one.
    unsafe {
        let Some(is) = usize::try_from(k).ok().and_then(|k| (*t).holds(k)) else { return 0 };
        to.write(is);
    }
    1
}

/// ... and its bucket `b`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_batches_bucket(t: *const Batches, k: i32, b: i32, to: *mut BucketHolds) -> i32 {
    let (Ok(k), Ok(b)) = (usize::try_from(k), usize::try_from(b)) else { return 0 };
    // SAFETY: as above.
    unsafe {
        let Some(is) = (*t).bucket(k, b) else { return 0 };
        to.write(is);
    }
    1
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::ptr::{null, null_mut};
    use cx_core::alloy::db::arena::shared::Shared as Arena;
    use cx_core::alloy::db::batches::flags::AREA;
    use cx_core::alloy::db::batches::keep::answers::{KEPT, NO};
    use cx_core::alloy::db::order::Scene as OrderScene;
    use cx_core::alloy::db::record_table::RecordTable;
    use cx_core::alloy::db::seats::{Counts, Seats, Sizes};
    use cx_core::alloy::db::{route, stage};

    /// Numbers and pointers, all of them zero or null.
    fn zeros<T>() -> T {
        // SAFETY: the callers' structs are of those alone.
        unsafe { core::mem::zeroed() }
    }

    #[test]
    fn the_calls_as_csharp_makes_them() {
        let ours = LAYOUT.map(|n| n as i32);
        let mut other = ours;
        other[7] += 4;
        let seats = Seats::new(Sizes { slots: 3, recipes: 2, parts: 3, objects: 1 });
        seats.count(Counts { high: 3, live: 2, free: 1, avail: 0 });
        // parts nobody has: walked, and not drawn
        seats.name(0, 1, 0);
        seats.name(1, 77, 0);
        let (recipes, arena) = (Recipes::new(), Arena::default());
        let mut grid = BoxGrid::new(3, false);
        let (parts, objects) = (RecordTable::new(3, false, true), RecordTable::new(1, false, true));
        let (part_obj, obj_flags) = ([900u32; 3], [0u16]);
        let mut scene: Scene = zeros();
        (scene.db.parts, scene.db.objects, scene.db.part_count, scene.db.object_count) = (&raw const parts, &raw const objects, 3, 1);
        (scene.db.part_obj, scene.db.obj_flags) = (part_obj.as_ptr(), obj_flags.as_ptr());
        let (held, mut cast_ok) = ([5isize; 3], [1u8; 3]);
        let mut columns: stage::Columns = zeros();
        columns.cast_ok = cast_ok.as_mut_ptr();
        let mut asked: route::Pass = zeros();
        (asked.columns, asked.held) = (&raw const columns, held.as_ptr());
        asked.flags = route::flags::POLL;
        let staged: stage::Pass = zeros();
        let mut pass: Pass = zeros();
        (pass.route, pass.stage, pass.flags) = (&raw const asked, &raw const staged, AREA);
        let (mut view, mut did, mut built, mut holds, mut bucket) = (zeros::<View>(), Routed::nothing(), Built::nothing(), zeros::<Holds>(), zeros::<BucketHolds>());
        // SAFETY: every pointer is to a local with room; what is made is freed once, before what it reads.
        unsafe {
            let from = OrderScene { part_obj: part_obj.as_ptr(), obj_flags: obj_flags.as_ptr(), parts: 3, objects: 1 };
            let mut order = Order::over(3, from, recipes.lent().view(), &raw const *arena);
            order.put(0, 0);
            order.put_class(0, 0, 1);
            let mut routes = Route::over(seats.view(), scene);
            let n = LAYOUT.len() as i32;
            // refused before anything is looked at
            let (desk, head) = (core::ptr::NonNull::<SeatDesk>::dangling().as_ptr().cast_const(), &raw const *arena);
            for (s, a, v) in [(null(), head, &raw mut view), (desk, null(), &raw mut view), (desk, head, null_mut())] {
                assert!(cxrs_batches_new(s, a, v, ours.as_ptr(), n).is_null());
            }
            let mut make = |theirs, n| open(seats.view(), &raw const *arena, || scene, |_| {}, 4, &mut view, theirs, n);
            assert!(make(other.as_ptr(), n).is_null() && make(null(), n).is_null() && make(ours.as_ptr(), n - 1).is_null());
            let t = make(ours.as_ptr(), n);
            assert_eq!((view.slots, view.charts, *view.slot, (*view.chart).range, *view.mask[1]), (3, 4, 0, 0, 0));
            assert_eq!(cxrs_batches_again(t, &mut routes, &order, &mut grid, &pass, &mut did), NO);
            cxrs_batches_whole(t, 0, &mut routes, &order, &mut grid, &pass, &mut did);
            assert_eq!((did.count, did.foreign), (0, 1), "of an object there is not");
            cxrs_batches_build(t, &pass, &mut built);
            assert_eq!((built.batches, built.draws, built.moved, built.kept, built.taken, built.task_count), (0, 0, -1, 1, 1, 0));
            assert_eq!(cxrs_batches_again(t, &mut routes, &order, &mut grid, &pass, &mut did), KEPT);
            cxrs_batches_cut(t, &pass);
            cxrs_batches_draw(t, &pass, &mut built);
            assert_eq!((built.kept, built.taken), (1, 0));
            assert_eq!((cxrs_batches_holds(t, 0, &mut holds), holds.valid, holds.build, holds.words), (1, 1, 1, 1));
            assert_eq!([-1, 2].map(|k| cxrs_batches_holds(t, k, &mut holds)), [0, 0]);
            let mut list = null();
            assert_eq!([(0, 0), (0, 9), (-1, 0)].map(|(k, b)| cxrs_batches_charted(t, k, b, &mut list)), [0; 3]);
            assert_eq!([(0, 5), (0, 6), (5, 0), (0, -1)].map(|(k, b)| cxrs_batches_bucket(t, k, b, &mut bucket)), [1, 0, 0, 0]);
            // nothing is drawn, and nobody is watched
            assert_eq!((cxrs_batches_audit(t, &pass, &recipes, 1), cxrs_batches_audit(t, &pass, &recipes, 0)), (1, 1));
            let (mut called, mut len) = (null(), 0);
            let mut audited = |k| (cxrs_batches_audited(t, k, &mut called, &mut len), len);
            assert_eq!((audited(7), audited(8).0, audited(-1).0), ((0, "kept seats nobody watches".len() as i32), -1, -1));
            cxrs_batches_forget(t);
            cxrs_batches_let_go(t);
            assert_eq!((cxrs_batches_holds(t, 0, &mut holds), holds.valid), (1, 0));
            cxrs_batches_free(t);
            cxrs_batches_free(null_mut());
        }
    }
}
