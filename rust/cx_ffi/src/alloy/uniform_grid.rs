//! C ABI of the grids that say what a frustum sees (`cx_core::alloy::db::box_grid`), C# side `managed/Alloy/Scene/UniformGrid.cs`.
//!
//! # Safety, for every call here
//! `g` is what [`cxrs_grid_new`] answered and not given back. While one thread is in a call that takes it `*mut`, no other is in
//! any; those that take it `*const` may be made side by side. An id the grid was not made for is refused. `planes` are six, and
//! any other pointer has room for what its call reads or writes.

use alloc::boxed::Box;

use cx_core::alloy::db::box_grid::{self, Bounds, BoxGrid, Counts, Filing, Plane, Refused};

use super::textures::room;
use crate::{laid_out, layout};

/// Every struct of this ABI, as `UniformGrid.Open` measures it.
const LAYOUT: [usize; 16] = layout! {
    Plane { normal offset }
    Bounds { min max }
    Counts { filed unboxed movers occupied refused }
    Filing { filed now covered }
};

fn said(done: Result<(), Refused>) -> u8 {
    done.map_or_else(|why| why as u8, |()| 0)
}

/// An empty grid for the ids below `capacity`. Null when C# lays one of the structs out in another way: `theirs` are its numbers
/// for [`LAYOUT`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_grid_new(capacity: i32, movers: i32, theirs: *const i32, n: i32) -> *mut BoxGrid {
    // SAFETY: see the module's.
    if !unsafe { laid_out(theirs, n, &LAYOUT) } {
        return core::ptr::null_mut();
    }
    Box::into_raw(Box::new(BoxGrid::new(capacity.max(0) as usize, movers != 0)))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_grid_free(g: *mut BoxGrid) {
    if !g.is_null() {
        // SAFETY: see the module's.
        drop(unsafe { Box::from_raw(g) });
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_grid_begin(g: *mut BoxGrid) {
    // SAFETY: see the module's.
    unsafe { &mut *g }.begin();
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_grid_counts(g: *const BoxGrid, out: *mut Counts) {
    // SAFETY: see the module's.
    unsafe { out.write((*g).counts()) };
}

/// 0, or why it is refused ([`Refused`]).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_grid_add(g: *mut BoxGrid, id: i32, b: *const Bounds) -> u8 {
    // SAFETY: see the module's.
    said(unsafe { (*g).add(id, &*b) })
}

/// As [`cxrs_grid_add`], for one no box bounds.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_grid_add_unboxed(g: *mut BoxGrid, id: i32) -> u8 {
    // SAFETY: see the module's.
    said(unsafe { &mut *g }.add_unboxed(id))
}

/// As [`cxrs_grid_add`], by a sphere; one that is not `still` is in every query.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_grid_file(g: *mut BoxGrid, id: i32, x: f32, y: f32, z: f32, radius: f32, still: i32) -> u8 {
    // SAFETY: see the module's.
    said(unsafe { &mut *g }.file(id, [x, y, z], radius, still != 0))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_grid_remove(g: *mut BoxGrid, id: i32) {
    // SAFETY: see the module's.
    unsafe { &mut *g }.remove(id);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_grid_filing(g: *const BoxGrid, id: i32, b: *const Bounds, out: *mut Filing) {
    // SAFETY: see the module's.
    unsafe { out.write((*g).filing(id, &*b)) };
}

/// The cell a place falls in.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_grid_cell(x: f32, y: f32) -> i32 {
    box_grid::cell(x, y)
}

/// Writes from `n` on what may be seen, as many as `len` has room for; where the next would go.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_grid_query(g: *const BoxGrid, planes: *const [Plane; 6], slack: f32, into: *mut i32, len: i32, n: i32) -> i32 {
    let Ok(from) = usize::try_from(n) else { return n };
    // SAFETY: see the module's.
    unsafe { (*g).query(&*planes, slack, room(into, len), from) as i32 }
}

/// As [`cxrs_grid_query`], from `whole` on and with what needs no test of its own first; `whole` takes where that ends.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_grid_query_packed(g: *mut BoxGrid, planes: *const [Plane; 6], slack: f32, into: *mut i32, len: i32, whole: *mut i32) -> i32 {
    // SAFETY: see the module's.
    unsafe {
        let Ok(from) = usize::try_from(*whole) else { return *whole };
        let (ends, n) = (*g).query_packed(&*planes, slack, room(into, len), from);
        whole.write(ends as i32);
        n as i32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: Plane = Plane { normal: [0.0, 0.0, 1.0], offset: f32::INFINITY };

    #[test]
    fn a_grid_as_csharp_drives_it() {
        let ours = LAYOUT.map(|n| n as i32);
        let near = Bounds { min: [1.0; 3], max: [2.0; 3] };
        let mut planes = [ALL; 6];
        planes[2] = Plane { normal: [-1.0, 0.0, 0.0], offset: 100.0 };
        // SAFETY: every pointer is to a local with room, and the grid is freed once, last.
        unsafe {
            assert!(cxrs_grid_new(4, 1, ours.as_ptr(), 15).is_null() && cxrs_grid_new(4, 1, core::ptr::null(), 16).is_null());
            let mut other = ours;
            other[3] += 4;
            assert!(cxrs_grid_new(4, 1, other.as_ptr(), 16).is_null(), "a box laid out otherwise is told");
            let g = cxrs_grid_new(4, 1, ours.as_ptr(), 16);
            assert_eq!([cxrs_grid_add(g, 0, &near), cxrs_grid_add(g, 4, &near), cxrs_grid_add(g, -1, &near)], [0, 1, 1]);
            assert_eq!([cxrs_grid_file(g, 1, 300.0, 0.0, 0.0, 1.0, 1), cxrs_grid_file(g, 2, 0.0, 0.0, 0.0, 1.0, 0), cxrs_grid_add_unboxed(g, 3)], [0; 3]);
            let mut c = Counts::default();
            cxrs_grid_counts(g, &mut c);
            assert_eq!(c, Counts { filed: 2, unboxed: 1, movers: 1, occupied: 2, refused: 2 });

            let mut into = [-7; 5];
            assert_eq!(cxrs_grid_query(g, &planes, 0.0, into.as_mut_ptr(), 5, 1), 4);
            assert_eq!(into, [-7, 3, 2, 0, -7]);
            let mut whole = 0;
            assert_eq!((cxrs_grid_query_packed(g, &planes, 500.0, into.as_mut_ptr(), 5, &mut whole), whole), (4, 0));
            // no room, a place past it, one before it
            for (len, n) in [(0, 0), (2, 2), (2, 9), (5, -3), (-1, 0)] {
                assert_eq!(cxrs_grid_query(g, &planes, 0.0, into.as_mut_ptr(), len, n), n);
                whole = n;
                assert_eq!((cxrs_grid_query_packed(g, &planes, 0.0, into.as_mut_ptr(), len, &mut whole), whole), (n, n));
            }
            assert_eq!(cxrs_grid_query(g, &planes, 0.0, core::ptr::null_mut(), 5, 0), 0);

            let mut f = Filing::default();
            cxrs_grid_filing(g, 0, &near, &mut f);
            assert_eq!((f.filed, f.now, f.covered), (0, cxrs_grid_cell(1.0, 1.0), 1));
            cxrs_grid_remove(g, 0);
            cxrs_grid_remove(g, 99);
            cxrs_grid_filing(g, 0, &near, &mut f);
            assert_eq!((f.filed, f.covered), (-1, 0));
            cxrs_grid_begin(g);
            cxrs_grid_counts(g, &mut c);
            assert_eq!(c, Counts { refused: 2, ..Counts::default() });
            cxrs_grid_free(g);
            cxrs_grid_free(core::ptr::null_mut());
        }
    }
}
