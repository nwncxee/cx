//! C ABI over `cx_core::ui::area_swap`: the area-change effect's step for `CX.Ui.AreaSwap`.

use cx_core::ui::area_swap::{AreaSwapIn, AreaSwapOut, AreaSwapState};

/// [`AreaSwapState::step`]: 1 while the effect covers the screen. A null or misaligned pointer changes nothing and answers 0.
///
/// # Safety
/// `st` and `out` writable, `input` readable, for one value each.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_ui_area_swap_step(st: *mut AreaSwapState, input: *const AreaSwapIn, out: *mut AreaSwapOut) -> u8 {
    let ok = !st.is_null() && st.is_aligned() && !input.is_null() && input.is_aligned() && !out.is_null() && out.is_aligned();
    if !ok {
        return 0;
    }
    let (s, i) = unsafe { (&mut *st, *input) };
    let o = s.step(&i);
    unsafe { *out = o };
    s.covering() as u8
}

/// The byte size of the mirrored struct `which` names: 0 the state, 1 the input, 2 the answer; 0 for another.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_area_swap_abi_size(which: u8) -> usize {
    match which {
        0 => size_of::<AreaSwapState>(),
        1 => size_of::<AreaSwapIn>(),
        2 => size_of::<AreaSwapOut>(),
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bad_pointers_change_nothing_and_good_ones_step() {
        let mut s = AreaSwapState::default();
        let mut o = AreaSwapOut::default();
        let i = AreaSwapIn { now: 5, freq: 1000, enabled: 1, style: 1, world: 1, ..AreaSwapIn::default() };
        assert_eq!(unsafe { cxrs_ui_area_swap_step(core::ptr::null_mut(), &i, &mut o) }, 0);
        assert_eq!(unsafe { cxrs_ui_area_swap_step(&mut s, core::ptr::null(), &mut o) }, 0);
        assert_eq!(unsafe { cxrs_ui_area_swap_step(&mut s, &i, core::ptr::null_mut()) }, 0);
        assert_eq!(s, AreaSwapState::default());
        assert_eq!(unsafe { cxrs_ui_area_swap_step(&mut s, &i, &mut o) }, 0);
        assert_eq!((o.keep, s.world), (1, 5));
        let load = AreaSwapIn { now: 6, panel: 1, world: 0, ..i };
        assert_eq!((unsafe { cxrs_ui_area_swap_step(&mut s, &load, &mut o) }, o.promote), (1, 1));
        assert_eq!([0u8, 1, 2, 3].map(|w| cxrs_ui_area_swap_abi_size(w)), [64, 40, 32, 0]);
    }
}
