//! C ABI of a pass's route (`cx_core::alloy::db::route`), C# side `managed/Alloy/Scene/RouteTable.cs`.
//!
//! # Safety, for every call here
//! `t` is what [`cxrs_route_new`] answered and not given back, `order` what `cxrs_order_new` did and `grid` what `cxrs_grid_new` did.
//! The game thread alone makes these calls. What a pass points to is as [`Pass`] has it.

use alloc::boxed::Box;

use cx_core::alloy::db::box_grid::{BoxGrid, Plane};
use cx_core::alloy::db::order::Order;
use cx_core::alloy::db::route::{Audit, Books, Cooling, Material, Pass, Route, Routed, Scene};
use cx_core::alloy::db::seats::SeatView;
use cx_host::services::alloy::route::live;
use cx_host::services::alloy::seats::SeatDesk;

use crate::{laid_out, layout};

/// Where C# reads the visible set in place, for as long as the route lives.
#[repr(C)]
pub struct View {
    pub books: *mut Books,
    pub slots: *const i32,
    /// The planes it was built for.
    pub planes: *const [Plane; 6],
    pub count: i32,
}

/// Every struct of this ABI, as `RouteTable.Open` measures it.
const LAYOUT: [usize; 101] = layout! {
    Pass { slot cls alpha dissolves columns held lit bone coverage sphere record wet bobs traits falls kept waiting waiting_blended
        cooling part_clock object_clock flags scene frame epoch enroll dangly_frame features fall_words waiting_count
        waiting_blended_count kept_count unseen_opacity eye planes }
    Cooling { enroll strikes until }
    Routed { count solid decals still_from still_to from to waiting waiting_blended waiting_count waiting_blended_count uncast asked
        uncast_count asked_count in_view out stale foreign level unexplored fading fading_still keyhole whole unlit built audit }
    Audit { missed first from to routed collapsed }
    Books { whole why built count from to mean audit_at builds indexed trimmed enclosed slices box_only collapses misses }
    View { books slots planes count }
    Material { hint }
    Plane { }
};

/// The route over the seats at `seats` and the scene database there is; `view` is where C# reads its visible set. Null when C# lays
/// one of the structs out in another way: `theirs` are its numbers for [`LAYOUT`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_route_new(seats: *const SeatDesk, view: *mut View, theirs: *const i32, n: i32) -> *mut Route {
    // SAFETY: `seats` is what `cxrs_seats_new` answered, and is not given back before the route is.
    unsafe { open((*seats).seats.view(), live, view, theirs, n) }
}

/// # Safety
/// As [`cxrs_route_new`]; `view` has room for one and `theirs` has `n` numbers.
unsafe fn open(seats: SeatView, scene: impl FnOnce() -> Scene, view: *mut View, theirs: *const i32, n: i32) -> *mut Route {
    // SAFETY: as said.
    unsafe {
        if !laid_out(theirs, n, &LAYOUT) {
            return core::ptr::null_mut();
        }
        let count = seats.slots;
        let t = Box::new(Route::over(seats, scene()));
        let v = t.visible();
        view.write(View { books: v.books(), slots: v.slots(), planes: v.planes(), count });
        Box::into_raw(t)
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_route_free(t: *mut Route) {
    if !t.is_null() {
        // SAFETY: see the module's.
        drop(unsafe { Box::from_raw(t) });
    }
}

/// Routes a pass; `did` is what came of it. See [`Route::pass`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_route_pass(t: *mut Route, order: *const Order, grid: *mut BoxGrid, pass: *const Pass, did: *mut Routed) {
    // SAFETY: see the module's; `did` has room for one.
    unsafe { did.write((*t).pass(&*pass, &*order, &mut *grid)) };
}

/// Brings the visible set up to date alone: 1 when it was built. See [`Route::prepare`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_route_prepare(t: *mut Route, order: *const Order, grid: *mut BoxGrid, pass: *const Pass) -> i32 {
    // SAFETY: see the module's.
    unsafe { (*t).prepare(&*pass, &*order, &mut *grid).into() }
}

/// The visible set is built anew before it is walked again.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_route_forget(t: *mut Route) {
    // SAFETY: see the module's.
    unsafe { (*t).forget() };
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::ptr::{null, null_mut};
    use cx_core::alloy::db::arena::shared::Shared as Arena;
    use cx_core::alloy::db::order::Scene as OrderScene;
    use cx_core::alloy::db::recipes::Recipes;
    use cx_core::alloy::db::record_table::RecordTable;
    use cx_core::alloy::db::route::flags;
    use cx_core::alloy::db::seats::{Counts, Seats, Sizes};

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
        let mut seats = Seats::new(Sizes { slots: 3, recipes: 2, parts: 3, objects: 1 });
        seats.count(Counts { high: 3, live: 2, free: 1, avail: 0 });
        seats.name(0, 1, 0);
        // a part nobody has: walked, and not drawn
        seats.name(1, 77, 0);
        let (recipes, arena) = (Recipes::new(), Arena::default());
        let mut grid = BoxGrid::new(3, false);
        let objects = RecordTable::new(1, false, false);
        let (part_obj, obj_flags) = ([900u32; 3], [0u16]);
        let mut scene: Scene = zeros();
        (scene.db.objects, scene.db.part_count, scene.db.object_count) = (&raw const objects, 3, 1);
        (scene.db.part_obj, scene.db.obj_flags) = (part_obj.as_ptr(), obj_flags.as_ptr());
        let (held, mut cast_ok) = ([5isize; 3], [1u8; 3]);
        let mut columns: cx_core::alloy::db::stage::Columns = zeros();
        columns.cast_ok = cast_ok.as_mut_ptr();
        let mut pass: Pass = zeros();
        (pass.columns, pass.held) = (&raw const columns, held.as_ptr());
        pass.flags = flags::PREPARE | flags::POLL;
        let waiting = [-3, 900, 0];
        let (mut view, mut did) = (zeros::<View>(), Routed::nothing());
        // SAFETY: every pointer is to a local with room; the route is freed once, before what it reads.
        unsafe {
            let from = OrderScene { part_obj: part_obj.as_ptr(), obj_flags: obj_flags.as_ptr(), parts: 3, objects: 1 };
            let mut order = Order::over(3, from, recipes.lent().view(), &raw const *arena);
            order.put(0, 0);
            order.put(1, 1);
            order.put_class(0, 0, 2);
            let n = LAYOUT.len() as i32;
            assert!(open(seats.view(), || scene, &mut view, other.as_ptr(), n).is_null());
            assert!(open(seats.view(), || scene, &mut view, null(), n).is_null());
            let t = open(seats.view(), || scene, &mut view, ours.as_ptr(), n);
            assert_eq!((view.count, (*view.books).whole, *view.slots, (*view.planes)[0].offset), (3, 1, 0, 0.0));
            cxrs_route_pass(t, &order, &mut grid, &pass, &mut did);
            assert_eq!((did.count, did.foreign, did.uncast_count, *did.uncast, did.built), (0, 1, 1, 0, 0), "of an object there is not");
            // names that are no slot's
            pass.flags = flags::KEPT | flags::AREA | flags::NAMED;
            (pass.waiting, pass.waiting_count) = (waiting.as_ptr(), 3);
            cxrs_route_pass(t, &order, &mut grid, &pass, &mut did);
            assert_eq!(did.count, 0);
            assert_eq!(cxrs_route_prepare(t, &order, &mut grid, &pass), 0);
            cxrs_route_forget(t);
            cxrs_route_free(t);
            cxrs_route_free(null_mut());
        }
    }
}
