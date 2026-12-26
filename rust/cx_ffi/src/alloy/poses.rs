//! C ABI of the pose palettes (`cx_core::alloy::db::poses`), C# side `managed/Alloy/Scene/PoseTable.cs`.
//!
//! # Safety, for every call here
//! `t` is what [`cxrs_poses_new`] answered and not given back. The game thread alone makes these calls, and holds no reference
//! into what the view points to during one. A slot that is nobody's changes nothing.

use alloc::boxed::Box;

use cx_core::alloy::db::poses::{MarksView, Palette, PoseView, Poses, Turn};

use crate::{laid_out, layout};

/// Every struct of this ABI, as `PoseTable.Open` measures it.
const LAYOUT: [usize; 17] = layout! {
    PoseView { now before solved changed owner moved moved_before anew owed slots solvable top }
    MarksView { slots lanes }
    Palette { }
};

/// No poses, and at `view` where C# finds them for as long as they live. Null when C# lays one of the structs out in another way:
/// `theirs` are its numbers for [`LAYOUT`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_poses_new(view: *mut *const PoseView, theirs: *const i32, n: i32) -> *mut Poses {
    // SAFETY: see the module's; `theirs` has `n` numbers and `view` room for one pointer.
    unsafe {
        if !laid_out(theirs, n, &LAYOUT) {
            return core::ptr::null_mut();
        }
        let t = Box::new(Poses::default());
        view.write(t.view());
        Box::into_raw(t)
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_poses_free(t: *mut Poses) {
    if !t.is_null() {
        // SAFETY: see the module's.
        drop(unsafe { Box::from_raw(t) });
    }
}

/// For a check: no poses, as a session begins.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_poses_empty(t: *mut Poses) {
    // SAFETY: see the module's.
    unsafe { &mut *t }.empty();
}

/// A slot for `owner`, which is not -1; -1 when there is no memory for another.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_poses_take(t: *mut Poses, owner: i32) -> i32 {
    // SAFETY: see the module's.
    unsafe { &mut *t }.take(owner).map_or(-1, |s| s as i32)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_poses_give(t: *mut Poses, slot: i32) {
    if let Ok(slot) = usize::try_from(slot) {
        // SAFETY: see the module's.
        unsafe { &mut *t }.give(slot);
    }
}

/// Room to solve a pose into the first `slots`. Whether there is.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_poses_solvable(t: *mut Poses, slots: i32) -> u8 {
    // SAFETY: see the module's.
    usize::try_from(slots).is_ok_and(|n| unsafe { &mut *t }.solvable(n)).into()
}

/// The `n` matrices from bone `at` of `slot` on have no past but what was solved now.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_poses_seed(t: *mut Poses, slot: i32, at: i32, n: i32) {
    if let (Ok(slot), Ok(at), Ok(n)) = (usize::try_from(slot), usize::try_from(at), usize::try_from(n)) {
        // SAFETY: see the module's.
        unsafe { &mut *t }.seed(slot, at..at.saturating_add(n));
    }
}

/// Puts what was solved since the last pass into the pair: 0 for the first pass of a frame, 1 for another one, 2 for a check's own.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_poses_pose(t: *mut Poses, turn: i32) {
    let turn = match turn {
        0 => Turn::Over,
        1 => Turn::Again,
        _ => Turn::Still,
    };
    // SAFETY: see the module's.
    unsafe { &mut *t }.pose(turn);
}

/// Everything marked was sent.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_poses_sent(t: *mut Poses) {
    // SAFETY: see the module's.
    unsafe { &mut *t }.sent();
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::ptr;

    #[test]
    fn the_calls_as_csharp_makes_them() {
        let ours = LAYOUT.map(|n| n as i32);
        let mut other = ours;
        other[3] += 8;
        let mut view = ptr::null();
        // SAFETY: every pointer is to a local with room; the poses are freed once.
        unsafe {
            assert!(cxrs_poses_new(&mut view, other.as_ptr(), 17).is_null() && view.is_null());
            let t = cxrs_poses_new(&mut view, ours.as_ptr(), 17);
            let (a, b) = (cxrs_poses_take(t, -2), cxrs_poses_take(t, 7));
            assert_eq!((a, b, cxrs_poses_take(t, -1), (*view).top), (0, 1, -1, 2));
            assert_eq!((*(*view).owner, *(*view).owner.add(1)), (-2, 7));
            let write = |lane: usize, v: u32| {
                (&raw mut (*(*view).solved).0[lane * 16]).write(v);
                *(*view).changed |= 1;
            };
            write(3, 5);
            cxrs_poses_pose(t, 0);
            cxrs_poses_sent(t);
            write(3, 6);
            cxrs_poses_pose(t, 1);
            assert_eq!(((*(*view).now).0[48], (*(*view).before).0[48]), (6, 5));
            assert_eq!((*(*view).moved.slots, *(*view).moved.lanes), (1, 8));
            write(3, 7);
            cxrs_poses_seed(t, 0, 3, 1);
            cxrs_poses_pose(t, 0);
            assert_eq!(((*(*view).before).0[48], *(*view).anew.lanes), (7, 8));
            cxrs_poses_pose(t, 2);
            assert_eq!((cxrs_poses_solvable(t, 17), (*view).solvable), (1, 32));
            assert_eq!((cxrs_poses_solvable(t, -1), cxrs_poses_solvable(t, i32::MAX)), (0, 0), "no room for that");
            // what names nothing changes nothing
            for bad in [-1, 2, i32::MIN, i32::MAX] {
                cxrs_poses_give(t, bad);
                cxrs_poses_seed(t, bad, 0, 64);
                cxrs_poses_seed(t, 0, bad, i32::MAX);
            }
            cxrs_poses_give(t, 0);
            cxrs_poses_give(t, 1);
            assert_eq!((*view).top, 0);
            cxrs_poses_take(t, 3);
            cxrs_poses_empty(t);
            assert_eq!(((*view).top, (*view).slots, (*view).now.is_null(), cxrs_poses_take(t, 4)), (0, 0, false, 0));
            assert_eq!(*(*view).owner, 4);
            cxrs_poses_free(t);
            cxrs_poses_free(ptr::null_mut());
        }
    }
}
