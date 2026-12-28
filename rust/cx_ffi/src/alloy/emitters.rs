//! C ABI of the emitters (`cx_core::alloy::db::emitters`), C# side `managed/Alloy/Db/EmitterTable.cs`.
//!
//! # Safety, for every call here
//! `t` is what [`cxrs_emitters_new`] answered and not given back. The game thread alone makes these calls.

use alloc::boxed::Box;

use cx_core::alloy::db::emitters::{Block, Emitters, Head, View};

use crate::{laid_out, layout};

/// Every struct of this ABI, as `EmitterTable.Open` measures it.
const LAYOUT: [usize; 16] = layout! {
    Head { writes refused unknown count blocks rev }
    View { head part index_of block_of chunks parts chunk }
    Block { }
};

/// A table for parts below `parts`; `view` is where C# reads it for as long as it lives. Null when C# lays one of the structs out in
/// another way: `theirs` are its numbers for [`LAYOUT`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_emitters_new(parts: i32, view: *mut View, theirs: *const i32, n: i32) -> *mut Emitters {
    // SAFETY: `view` has room for one and `theirs` has `n` numbers.
    unsafe {
        let Some(parts) = usize::try_from(parts).ok().filter(|_| laid_out(theirs, n, &LAYOUT)) else { return core::ptr::null_mut() };
        let t = Box::new(Emitters::new(parts));
        view.write(t.view());
        Box::into_raw(t)
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_emitters_free(t: *mut Emitters) {
    if !t.is_null() {
        // SAFETY: see the module's.
        drop(unsafe { Box::from_raw(t) });
    }
}

/// Part `part` is an emitter: see [`Emitters::file`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_emitters_file(t: *mut Emitters, part: i32) {
    // SAFETY: see the module's.
    unsafe { (*t).file(part) };
}

/// Part `part` is none any more: see [`Emitters::drop_part`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_emitters_drop(t: *mut Emitters, part: i32) {
    // SAFETY: see the module's.
    unsafe { (*t).drop_part(part) };
}

/// What a track makes of `part`: see [`Emitters::write`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_emitters_write(t: *mut Emitters, part: i32, kind: i32, value: *const [f32; 4], weight: f32) -> i32 {
    // SAFETY: see the module's.
    unsafe { (*t).write(part, kind, *value, weight) }
}

/// The block of `part` begins at `rest`: see [`Emitters::open`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_emitters_open(t: *mut Emitters, part: i32, rest: *const Block, burst: u8) {
    // SAFETY: see the module's.
    unsafe { (*t).open(part, &*rest, burst != 0) };
}

/// The block of `part` goes: see [`Emitters::forget`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_emitters_forget(t: *mut Emitters, part: i32) {
    // SAFETY: see the module's.
    unsafe { (*t).forget(part) };
}

/// For 0 [`Emitters::drop_all`], else [`Emitters::forget_all`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_emitters_clear(t: *mut Emitters, what: u8) {
    // SAFETY: see the module's.
    let t = unsafe { &mut *t };
    if what == 0 { t.drop_all() } else { t.forget_all() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::ptr::null_mut;
    use cx_core::alloy::db::emitters::{CHANNELS, wrote};

    #[test]
    fn the_calls_as_csharp_makes_them() {
        let ours = LAYOUT.map(|n| n as i32);
        let n = ours.len() as i32;
        let mut other = ours;
        other[3] += 4;
        let mut view = core::mem::MaybeUninit::<View>::uninit();
        let (value, rest) = ([3.0f32, 0.0, 0.0, 0.0], [[1.0f32; 4]; CHANNELS]);
        // SAFETY: every pointer is to a local with room; the table is freed once.
        unsafe {
            assert!(cxrs_emitters_new(9, view.as_mut_ptr(), other.as_ptr(), n).is_null());
            assert!(cxrs_emitters_new(-1, view.as_mut_ptr(), ours.as_ptr(), n).is_null());
            let t = cxrs_emitters_new(9, view.as_mut_ptr(), ours.as_ptr(), n);
            let view = view.assume_init();
            [2, 5, 99].into_iter().for_each(|p| cxrs_emitters_file(t, p));
            assert_eq!(((*view.head).count, *view.part.add(1), *view.index_of.add(5)), (2, 5, 2));
            assert_eq!(cxrs_emitters_write(t, 5, 88, &value, 1.0), wrote::WANTS_BLOCK);
            cxrs_emitters_open(t, 5, &rest, 0);
            assert_eq!(cxrs_emitters_write(t, 5, 88, &value, 0.5), wrote::DONE);
            assert_eq!((*view.block_of.add(5), (**view.chunks)[2][0]), (1, 2.0));
            [2, 2, 99].into_iter().for_each(|p| cxrs_emitters_drop(t, p));
            assert_eq!(((*view.head).count, *view.part, (*view.head).blocks), (1, 5, 1));
            cxrs_emitters_forget(t, 5);
            assert_eq!(((*view.head).count, (*view.head).blocks), (1, 0));
            [0, 1].into_iter().for_each(|what| cxrs_emitters_clear(t, what));
            assert_eq!((*view.head).count, 0);
            cxrs_emitters_free(t);
            cxrs_emitters_free(null_mut());
        }
    }
}
