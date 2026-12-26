//! C ABI of the draw records' palette rows (`cx_core::alloy::db::colours`), C# side `managed/Alloy/Db/PltColors.cs`.
//!
//! # Safety, for every call here
//! `t` is what [`cxrs_colours_new`] answered and not given back, and `view` has room for one, which the call leaves up to date. The
//! game thread alone makes these calls, while no stage worker runs. A slot past the table changes nothing.

use alloc::boxed::Box;

use cx_core::alloy::db::colours::{ColourView, Colours, For, Rows};

use crate::{laid_out, layout};

const LAYOUT: [usize; 7] = layout! { ColourView { words len sent sends writes orphans } };

/// No colours for `records` records. Null when C# lays the view out in another way: `theirs` are its numbers for [`LAYOUT`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_colours_new(records: i32, view: *mut ColourView, theirs: *const i32, n: i32) -> *mut Colours {
    // SAFETY: see the module's; `theirs` has `n` numbers.
    unsafe {
        let Ok(records) = usize::try_from(records) else { return core::ptr::null_mut() };
        if !laid_out(theirs, n, &LAYOUT) {
            return core::ptr::null_mut();
        }
        let t = Colours::new(records);
        view.write(t.view());
        Box::into_raw(t)
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_colours_free(t: *mut Colours) {
    if !t.is_null() {
        // SAFETY: see the module's.
        drop(unsafe { Box::from_raw(t) });
    }
}

/// # Safety
/// The module's.
unsafe fn on(t: *mut Colours, view: *mut ColourView, act: impl FnOnce(&mut Colours)) {
    // SAFETY: see the module's.
    unsafe {
        act(&mut *t);
        view.write((*t).view());
    }
}

/// The ten rows at `rows` are what record `slot` reads: a content stage when `stage`, else its diffuse. Null: nobody reads any.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_colours_stage(t: *mut Colours, slot: i32, rows: *const Rows, stage: i32, view: *mut ColourView) {
    let Ok(slot) = usize::try_from(slot) else { return };
    // SAFETY: see the module's; `rows` is null or has ten.
    unsafe {
        let rows = rows.as_ref().map(|r| (r, if stage != 0 { For::Stage } else { For::Diffuse }));
        on(t, view, |t| t.stage(slot, rows));
    }
}

/// Record `slot` was asked for by a part whose object is gone.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_colours_orphan(t: *mut Colours, slot: i32, view: *mut ColourView) {
    if let Ok(slot) = usize::try_from(slot) {
        // SAFETY: see the module's.
        unsafe { on(t, view, |t| t.orphan(slot)) };
    }
}

/// What was written goes with this frame.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_colours_send(t: *mut Colours, view: *mut ColourView) {
    // SAFETY: see the module's.
    unsafe { on(t, view, Colours::send) };
}

/// The GPU's buffer went with its device.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_colours_lost(t: *mut Colours, view: *mut ColourView) {
    // SAFETY: see the module's.
    unsafe { on(t, view, Colours::lost) };
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::mem::MaybeUninit;
    use core::ptr::null;

    #[test]
    fn the_calls_as_csharp_makes_them() {
        let ours = LAYOUT.map(|n| n as i32);
        let mut other = ours;
        other[2] += 4;
        let mut room = MaybeUninit::<ColourView>::uninit();
        let v = room.as_mut_ptr();
        // SAFETY: every pointer is to a local with room; the table is freed once.
        unsafe {
            assert!(cxrs_colours_new(2, v, other.as_ptr(), 7).is_null() && cxrs_colours_new(-1, v, ours.as_ptr(), 7).is_null());
            let t = cxrs_colours_new(2, v, ours.as_ptr(), 7);
            assert_eq!(((*v).len, (*v).sent, (*v).sends), (12, 0, 0));
            let rows = [1u16, 2, 3, 4, 5, 6, 7, 8, 9, 10];
            for slot in [-1, 2, i32::MIN, i32::MAX] {
                cxrs_colours_stage(t, slot, &rows, 0, v);
            }
            cxrs_colours_orphan(t, -1, v);
            assert_eq!(((*v).writes, (*v).orphans), (0, 0));
            cxrs_colours_stage(t, 1, &rows, 1, v);
            cxrs_colours_send(t, v);
            assert_eq!(((*v).sent, (*v).sends, (*v).writes, *(*v).words.add(6), *(*v).words.add(11)), (12, 1, 1, 0x2_0001, 4));
            cxrs_colours_stage(t, 1, null(), 0, v);
            cxrs_colours_orphan(t, 1, v);
            cxrs_colours_lost(t, v);
            assert_eq!(((*v).sent, (*v).writes, (*v).orphans, *(*v).words.add(11)), (0, 2, 1, 0));
            cxrs_colours_free(t);
            cxrs_colours_free(core::ptr::null_mut());
        }
    }
}
