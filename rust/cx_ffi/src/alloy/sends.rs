//! C ABI of what a frame sends of its draw records (`cx_core::alloy::db::sends`), C# side `managed/Alloy/Scene/SendTable.cs`.
//!
//! # Safety, for every call here
//! `t` is what [`cxrs_sends_new`] answered and not given back. One thread at a time makes these calls.

use alloc::boxed::Box;

use cx_core::alloy::db::sends::{Keys, MAPS, Run, Sends};
use cx_host::services::alloy::owned_textures::vk_places;

use crate::{laid_out, layout};

/// Which of the first `count` records changed and what each samples.
#[repr(C)]
pub struct Ask {
    /// In any order and as often as they come; what is no record is left out.
    pub marked: *const i32,
    /// By record.
    pub names: *const [u32; MAPS],
    /// Which table of the device it is.
    pub table: i64,
    /// Added to how often textures moved; for a check that moves them itself.
    pub moved: i64,
    pub frame: i64,
    pub marks: i32,
    pub count: i32,
    /// The texture that stands for a picture there is none of, for one that waits for room, and for another map.
    pub white: u32,
    pub clear: u32,
    pub none: u32,
    pub all: u8,
    pub device: u8,
}

/// What goes, there until the next plan.
#[repr(C)]
pub struct Sent {
    pub records: *const Run,
    pub textures: *const Run,
    pub places: *const [u32; MAPS],
    pub record_runs: i32,
    pub texture_runs: i32,
    /// Where those that stand for others are.
    pub white: u32,
    pub none: u32,
    pub whole: u8,
}

const LAYOUT: [usize; 26] = layout! {
    Ask { marked names table moved frame marks count white clear none all device }
    Sent { records textures places record_runs texture_runs white none whole }
    Run { first count }
    [u32; MAPS] { }
};

/// Null when C# lays one of the structs out in another way: `theirs` are its numbers for [`LAYOUT`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_sends_new(theirs: *const i32, n: i32) -> *mut Sends {
    // SAFETY: `theirs` has `n` numbers.
    if unsafe { laid_out(theirs, n, &LAYOUT) } { Box::into_raw(Box::default()) } else { core::ptr::null_mut() }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_sends_free(t: *mut Sends) {
    if !t.is_null() {
        // SAFETY: see the module's.
        drop(unsafe { Box::from_raw(t) });
    }
}

/// Plans what a frame sends: see [`Sends::plan`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_sends_plan(t: *mut Sends, ask: *const Ask, sent: *mut Sent) {
    // SAFETY: see the module's; `ask`'s lists are as long as it says, and `sent` has room for one.
    unsafe {
        let (t, a) = (&mut *t, &*ask);
        let marked = list(a.marked, a.marks);
        let names = list(a.names, a.count);
        let (whole, white, none) = vk_places((a.device != 0).then_some(a.frame), |moved, place| {
            let (white, clear, none) = (place(a.white), place(a.clear), place(a.none));
            let keys = Keys { table: a.table, moved: moved.wrapping_add(a.moved), white, clear, none };
            (t.plan(keys, marked, a.all != 0, names, place), white, none)
        });
        let (records, textures) = t.runs();
        sent.write(Sent {
            records: records.as_ptr(),
            textures: textures.as_ptr(),
            places: t.places().as_ptr(),
            record_runs: records.len() as i32,
            texture_runs: textures.len() as i32,
            white,
            none,
            whole: whole.into(),
        });
    }
}

/// See [`Sends::forget`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_sends_forget(t: *mut Sends) {
    // SAFETY: see the module's.
    unsafe { (*t).forget() };
}

/// # Safety
/// `at` has `n` rows that nobody writes while the slice lives, or `n` is not above 0.
unsafe fn list<'a, T>(at: *const T, n: i32) -> &'a [T] {
    // SAFETY: as said.
    if n > 0 && !at.is_null() { unsafe { core::slice::from_raw_parts(at, n as usize) } } else { &[] }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::ptr::null;
    use cx_host::services::alloy::owned_textures::{vk_get_meta, vk_index_synthetic, vk_unpark_synthetic};

    #[test]
    fn the_calls_as_csharp_makes_them() {
        const GL: u32 = 0x6e00_0000;
        let ours = LAYOUT.map(|n| n as i32);
        let mut other = ours;
        other[4] += 8;
        (0..4).for_each(|k| vk_index_synthetic(GL + k, [40, 41, 0, 43][k as usize]));
        let mut names = [[0; MAPS]; 5];
        (names[1][0], names[2][0], names[4][2]) = (GL, GL + 2, GL + 2);
        let marked = [4, 1, -7, 900, 1];
        let mut ask = Ask {
            marked: marked.as_ptr(), names: names.as_ptr(), table: 1, moved: 0, frame: 6, marks: 5, count: 5, white: GL + 1, clear: GL + 3, none: 0, all: 1, device: 1,
        };
        // SAFETY: every pointer is to a local with room; what is made is freed once.
        unsafe {
            let n = LAYOUT.len() as i32;
            assert!(cxrs_sends_new(other.as_ptr(), n).is_null() && cxrs_sends_new(null(), n).is_null() && cxrs_sends_new(ours.as_ptr(), n - 1).is_null());
            let t = cxrs_sends_new(ours.as_ptr(), n);
            let mut sent = core::mem::zeroed();
            cxrs_sends_plan(t, &ask, &mut sent);
            assert_eq!((sent.whole, sent.record_runs, sent.white, sent.none), (1, 0, 41, 0));
            assert_eq!([(*sent.places)[0], (*sent.places.add(1))[0], (*sent.places.add(2))[0], (*sent.places.add(4))[2]], [41, 40, 43, 0]);
            assert_eq!([0, 2].map(|k| vk_get_meta(GL + k).map(|e| (e.drawn, e.wanted))), [Some((6, 0)), Some((6, 1))]);
            (ask.all, ask.count, ask.marks) = (0, 5, 1);
            cxrs_sends_plan(t, &ask, &mut sent);
            assert_eq!((sent.whole, *sent.records, sent.record_runs, sent.texture_runs), (0, Run { first: 4, count: 1 }, 1, 0));
            (ask.marked, ask.marks, ask.count, ask.white) = (null(), -1, -1, 0);
            cxrs_sends_plan(t, &ask, &mut sent);
            assert_eq!((sent.whole, sent.record_runs, sent.white), (0, 0, 0));
            cxrs_sends_forget(t);
            assert_eq!((*t).places().len(), 0);
            cxrs_sends_free(t);
            cxrs_sends_free(core::ptr::null_mut());
        }
        (0..4).for_each(|k| vk_unpark_synthetic(GL + k));
    }
}
