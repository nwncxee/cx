//! C ABI of the draw order (`cx_core::alloy::db::order`), C# side `managed/Alloy/Scene/OrderTable.cs`.
//!
//! # Safety, for every call here
//! `t` is what [`cxrs_order_new`] answered and not given back, `seats` what `cxrs_seats_new` did and `grid` what `cxrs_grid_new` did.
//! The game thread alone makes these calls. A slot, rank or class there is not changes nothing.

use alloc::boxed::Box;

use cx_core::alloy::db::arena::shared::Head;
use cx_core::alloy::db::box_grid::BoxGrid;
use cx_core::alloy::db::order::{Books, Order, Scene, Slots, View};
use cx_core::alloy::db::recipes::{Recipes, SharedView};
use cx_core::alloy::db::seats::Seats;
use cx_host::services::alloy::order::live;
use cx_host::services::alloy::seats::SeatDesk;

use crate::{laid_out, layout};

/// Every struct of this ABI, as `OrderTable.Open` measures it.
const LAYOUT: [usize; 32] = layout! {
    Slots { held cls wash two_sided lit texture feat bone bounds }
    Books { still_keys count moving skinned lit boxless merged whole movers classes from to }
    View { books order rank moving skinned seated seated_count slots }
};

/// The order of the seats at `seats`, of the recipes at `recipes` and of the ranges at `arena` over the scene database there is;
/// `view` is where C# reads it for as long as it lives. Null when C# lays one of the structs out in
/// another way: `theirs` are its numbers for [`LAYOUT`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_order_new(
    seats: *const SeatDesk, recipes: *const Recipes, arena: *const Head, view: *mut View, theirs: *const i32, n: i32,
) -> *mut Order {
    // SAFETY: `recipes` is what `cxrs_recipes_new` answered and `arena` what `cxrs_arena_view` did; none is given back before the order is.
    unsafe { open(&(*seats).seats, (*recipes).lent().view(), arena, live, view, theirs, n) }
}

/// # Safety
/// As [`cxrs_order_new`]; `view` has room for one and `theirs` has `n` numbers.
unsafe fn open(
    seats: &Seats, recipes: SharedView, arena: *const Head, scene: impl FnOnce() -> Scene, view: *mut View,
    theirs: *const i32, n: i32,
) -> *mut Order {
    // SAFETY: as said.
    unsafe {
        if !laid_out(theirs, n, &LAYOUT) {
            return core::ptr::null_mut();
        }
        let count = usize::try_from(seats.view().slots).unwrap_or(0);
        let t = Box::new(Order::over(count, scene(), recipes, arena));
        view.write(t.view(seats));
        Box::into_raw(t)
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_order_free(t: *mut Order) {
    if !t.is_null() {
        // SAFETY: see the module's.
        drop(unsafe { Box::from_raw(t) });
    }
}

/// Brings the order up to date with the seats and C#'s columns at `slots`, for so many shader features; what it was built for.
/// See [`Order::step`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_order_step(t: *mut Order, seats: *mut SeatDesk, grid: *mut BoxGrid, slots: *const Slots, features: i32) -> i32 {
    // SAFETY: see the module's.
    unsafe { (*t).step(&mut (*seats).seats, &mut *grid, &*slots, features) as i32 }
}

/// For a check: `slot` stands at `rank`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_order_put(t: *mut Order, rank: i32, slot: i32) {
    if let Ok(rank) = usize::try_from(rank) {
        // SAFETY: see the module's.
        unsafe { &mut *t }.put(rank, slot);
    }
}

/// For a check: class `cls` is all from `from` to `to`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_order_put_class(t: *mut Order, cls: i32, from: i32, to: i32) {
    if let Ok(cls) = usize::try_from(cls) {
        // SAFETY: see the module's.
        unsafe { &mut *t }.put_class(cls, from, to);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::mem::MaybeUninit;
    use core::ptr::null_mut;
    use cx_core::alloy::db::arena::shared::Shared as Arena;
    use cx_core::alloy::db::box_grid::Bounds;
    use cx_core::alloy::db::seats::Sizes;

    #[test]
    fn the_calls_as_csharp_makes_them() {
        let ours = LAYOUT.map(|n| n as i32);
        let mut other = ours;
        other[11] += 4;
        let (recipes, arena) = (Recipes::new(), Arena::default());
        let mut seats = Seats::new(Sizes { slots: 3, recipes: 2, parts: 3, objects: 1 });
        let mut grid = BoxGrid::new(3, false);
        seats.count(cx_core::alloy::db::seats::Counts { high: 3, live: 3, free: 0, avail: 0 });
        seats.name(0, 0, 0);
        seats.name(1, 1, 0);
        // a part and a recipe nobody has: drawn, as one that stands still and has no mesh
        seats.name(2, 77, 1 << 30);
        let (held, cls, zero, texture) = ([5isize; 3], [2u8, 0, 9], [0u8; 3], [0i32, 1, 1]);
        let (feat, bone, bounds) = ([[f32::NAN; 4]; 3], [-1; 3], [Bounds::default(); 3]);
        let (part_obj, obj_flags) = ([0u32, 700, 0], [0u16]);
        let slots = Slots {
            held: held.as_ptr(),
            cls: cls.as_ptr(),
            wash: zero.as_ptr(),
            two_sided: zero.as_ptr(),
            lit: zero.as_ptr(),
            texture: texture.as_ptr(),
            feat: feat.as_ptr(),
            bone: bone.as_ptr(),
            bounds: bounds.as_ptr(),
        };
        let scene = || Scene { part_obj: part_obj.as_ptr(), obj_flags: obj_flags.as_ptr(), parts: 3, objects: 1 };
        let mut view = MaybeUninit::<View>::uninit();
        // SAFETY: every pointer is to a local with room; the order is freed once, before what it reads.
        unsafe {
            let (with, arena, n) = (|| recipes.lent().view(), &raw const *arena, LAYOUT.len() as i32);
            assert!(open(&seats, with(), arena, scene, view.as_mut_ptr(), other.as_ptr(), n).is_null());
            let t = open(&seats, with(), arena, scene, view.as_mut_ptr(), ours.as_ptr(), n);
            let v = view.assume_init();
            assert_eq!((*t).step(&mut seats, &mut grid, &slots, 9) as i32, 3);
            let b = *v.books;
            assert_eq!((b.count, b.moving, b.from, b.to), (2, 2, [0, 1, 1, 2, 2, 2], [1, 1, 2, 2, 2, 2]), "the third is of no class");
            assert_eq!([*v.order, *v.order.add(1), *v.rank, *v.rank.add(1), *v.moving], [1, 0, 1, 0, 1]);
            for (rank, slot) in [(-1, 0), (3, 0), (0, 3), (0, -1)] {
                cxrs_order_put(t, rank, slot);
            }
            for (cls, from, to) in [(-1, 0, 0), (6, 0, 0), (0, -1, 0), (0, 0, 4)] {
                cxrs_order_put_class(t, cls, from, to);
            }
            assert_eq!((*v.order, *v.books), (1, b));
            cxrs_order_put(t, 0, 2);
            cxrs_order_put_class(t, 1, 0, 3);
            assert_eq!((*v.order, (*v.books).from[1], (*v.books).to[1]), (2, 0, 3));
            cxrs_order_free(t);
            cxrs_order_free(null_mut());
        }
    }
}
