//! C ABI of the batch cut (`cx_core::alloy::db::cut`), C# side `managed/Alloy/Scene/CutTable.cs`.

use cx_core::alloy::db::cut::{Pass, Stretch, cut, word};
use cx_core::alloy::db::stage::{MAPS, Row};

use crate::{laid_out, layout};

/// Every struct of this ABI, as `CutTable.LaidOut` measures it.
const LAYOUT: [usize; 25] = layout! {
    Stretch { from to staged batches cull_cuts by fresh }
    Pass { verdict slot word row opens coverage maps fluid stretches stretch_count ranks slots fluid_words by_handle }
    Row { }
    [i32; MAPS] { }
};

/// 1 when C# lays the structs out as they are here: `theirs` are its numbers for [`LAYOUT`].
///
/// # Safety
/// `theirs` has `n` numbers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_cut_laid_out(theirs: *const i32, n: i32) -> i32 {
    // SAFETY: as said.
    unsafe { laid_out(theirs, n, &LAYOUT) }.into()
}

/// Cuts the pass at `p` into batches. See [`cut`].
///
/// # Safety
/// What the pass points to has as many rows as it says and is nobody else's while the call lasts. A slot there is not is cut on what
/// its row says, and ranks there are not are left out.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_cut_pass(p: *const Pass) {
    // SAFETY: as said.
    unsafe { cut(&*p) }
}

/// What the stage writes beside a row for the cut, for a check that writes rows of its own.
///
/// # Safety
/// `row` is one.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_cut_word(row: *const Row) -> u64 {
    // SAFETY: as said.
    word::of(unsafe { &*row })
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::ptr::null;

    #[test]
    fn the_calls_as_csharp_makes_them() {
        let ours = LAYOUT.map(|n| n as i32);
        let mut other = ours;
        other[7] += 4;
        let n = LAYOUT.len() as i32;
        // SAFETY: the numbers are as many as said, and the pass points to locals that are as long as it says.
        unsafe {
            assert_eq!([cxrs_cut_laid_out(ours.as_ptr(), n), cxrs_cut_laid_out(other.as_ptr(), n), cxrs_cut_laid_out(null(), n)], [1, 0, 0]);
            assert_eq!(cxrs_cut_laid_out(ours.as_ptr(), n - 1), 0);
            // drawn with bound textures: the third has others, and the last is of a slot there is not
            let rows = [0, 0, 1, 7].map(|slot| Row { slot, tid: 5, ..Row::default() });
            let words = rows.map(|r| cxrs_cut_word(&r));
            let slots = rows.map(|r| r.slot);
            let (verdict, coverage, maps) = ([1u8, 1, 1, 0], [0u8; 2], [[3; MAPS], [4; MAPS]]);
            let mut opens = [9u8; 4];
            let mut all = [Stretch { from: -1, to: 9, ..Stretch::default() }; 2];
            all[1].from = 2;
            let mut p = Pass {
                verdict: verdict.as_ptr(),
                slot: slots.as_ptr(),
                word: words.as_ptr(),
                row: rows.as_ptr(),
                opens: opens.as_mut_ptr(),
                coverage: coverage.as_ptr(),
                maps: maps.as_ptr(),
                fluid: null(),
                stretches: all.as_mut_ptr(),
                stretch_count: 1,
                ranks: 4,
                slots: 2,
                fluid_words: 0,
                by_handle: 0,
            };
            cxrs_cut_pass(&raw const p);
            p.stretch_count = -1;
            cxrs_cut_pass(&raw const p);
            assert_eq!((opens, all[0].staged, all[0].batches, all[0].by[7]), ([2, 0, 2, 9], 3, 2, 1));
            assert_eq!(all[1].staged, 0, "one that is not asked for");
        }
    }
}
