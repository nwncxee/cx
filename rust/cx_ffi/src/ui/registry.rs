//! C ABI over `cx_core::ui::registry`: the window walks `CX.Ui.UiHost` and `CX.Ui.UiInputService` plan over
//! the registered windows. A null or misaligned pointer, a negative length or more than
//! [`MAX_ROWS`] rows plans nothing and answers -1.

use core::mem::size_of;

use cx_core::ui::registry::{MAX_ROWS, PLAN_ROUTE, WindowRow, pick_top, plan_into, plan_route};

#[inline]
fn ptr_ok<T>(p: *const T) -> bool {
    !p.is_null() && p.is_aligned()
}

#[inline]
fn ptr_mut_ok<T>(p: *mut T) -> bool {
    !p.is_null() && p.is_aligned()
}

/// `n` rows at `rows`; none when `n` is 0, `None` when the span is unusable or longer than [`MAX_ROWS`].
#[inline]
unsafe fn row_slice<'a>(rows: *const WindowRow, n: i32) -> Option<&'a [WindowRow]> {
    if n < 0 {
        return None;
    }
    if n == 0 {
        return Some(&[]);
    }
    let len = n as usize;
    if len > MAX_ROWS || !ptr_ok(rows) || len > (isize::MAX as usize) / size_of::<WindowRow>() {
        return None;
    }
    Some(unsafe { core::slice::from_raw_parts(rows, len) })
}

/// Plans a walk of `kind` (a `PLAN_*` value; `band` is the band the kind names, if any) over `n`
/// rows: writes the row indices it visits, in order, to `out` and answers how many. `out` holds `cap`
/// slots and needs one per row; -1 when it has fewer or the rows are unusable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_ui_registry_plan(
    rows: *const WindowRow,
    n: i32,
    kind: u8,
    band: u8,
    out: *mut u32,
    cap: i32,
) -> i32 {
    let Some(rows) = (unsafe { row_slice(rows, n) }) else {
        return -1;
    };
    if rows.is_empty() {
        return 0;
    }
    if cap < n || !ptr_mut_ok(out) || (cap as usize) > (isize::MAX as usize) / size_of::<u32>() {
        return -1;
    }
    let out = unsafe { core::slice::from_raw_parts_mut(out, cap as usize) };
    let count = if kind == PLAN_ROUTE { plan_route(rows, out) } else { plan_into(rows, kind, band, out) };
    count as i32
}

/// The row a walk of `kind` visits first among `n` rows, or -1 when it visits none or the rows are
/// unusable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_ui_registry_pick(rows: *const WindowRow, n: i32, kind: u8, band: u8) -> i32 {
    let Some(rows) = (unsafe { row_slice(rows, n) }) else {
        return -1;
    };
    match pick_top(rows, kind, band) {
        Some(i) => i as i32,
        None => -1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::MisalignedBuf;
    use core::ptr;
    use cx_core::ui::arbiter::{LAYER_ABOVE_NUI, LAYER_BELOW_NUI};
    use cx_core::ui::registry::{PLAN_HIT, PLAN_LIVE};

    fn row(z: i32, band: u8, modal: bool) -> WindowRow {
        WindowRow { z, band, draw_band: band, suppress_chords: modal as u8, hit: 1, ..WindowRow::default() }
    }

    #[test]
    fn plans_and_picks_round_trip() {
        let rows = [row(1, LAYER_BELOW_NUI, true), row(2, LAYER_BELOW_NUI, false), row(0, LAYER_ABOVE_NUI, false)];
        let mut out = [u32::MAX; 3];
        unsafe {
            assert_eq!(cxrs_ui_registry_plan(rows.as_ptr(), 3, PLAN_LIVE, 0, out.as_mut_ptr(), 3), 3);
            assert_eq!(out, [2, 1, 0]);
            assert_eq!(cxrs_ui_registry_plan(rows.as_ptr(), 3, PLAN_ROUTE, 0, out.as_mut_ptr(), 3), 3);
            assert_eq!(out, [0, 2, 1]);
            assert_eq!(cxrs_ui_registry_pick(rows.as_ptr(), 3, PLAN_HIT, 0), 2);
            // No rows need no pointers.
            assert_eq!(cxrs_ui_registry_plan(ptr::null(), 0, PLAN_LIVE, 0, ptr::null_mut(), 0), 0);
            assert_eq!(cxrs_ui_registry_pick(ptr::null(), 0, PLAN_HIT, 0), -1);
        }
    }

    #[test]
    fn bad_spans_plan_nothing() {
        let rows = [row(1, LAYER_BELOW_NUI, false); 2];
        let mut out = [u32::MAX; 2];
        unsafe {
            assert_eq!(cxrs_ui_registry_plan(ptr::null(), 2, PLAN_LIVE, 0, out.as_mut_ptr(), 2), -1);
            assert_eq!(cxrs_ui_registry_plan(rows.as_ptr(), -1, PLAN_LIVE, 0, out.as_mut_ptr(), 2), -1);
            assert_eq!(cxrs_ui_registry_plan(rows.as_ptr(), 2, PLAN_LIVE, 0, out.as_mut_ptr(), 1), -1);
            assert_eq!(cxrs_ui_registry_plan(rows.as_ptr(), 2, PLAN_LIVE, 0, ptr::null_mut(), 2), -1);
            assert_eq!(cxrs_ui_registry_pick(ptr::null(), 2, PLAN_HIT, 0), -1);
            assert_eq!(cxrs_ui_registry_pick(rows.as_ptr(), -3, PLAN_HIT, 0), -1);
            assert_eq!(cxrs_ui_registry_plan(rows.as_ptr(), MAX_ROWS as i32 + 1, PLAN_LIVE, 0, out.as_mut_ptr(), i32::MAX), -1);
        }
        assert_eq!(out, [u32::MAX; 2]);
    }

    #[test]
    fn misaligned_pointers_plan_nothing() {
        let rows = [row(1, LAYER_BELOW_NUI, false); 2];
        let mut out = [u32::MAX; 2];
        let bad_rows = MisalignedBuf::<64>::zeroed();
        let mut bad_out = MisalignedBuf::<64>::zeroed();
        unsafe {
            assert_eq!(cxrs_ui_registry_plan(bad_rows.ptr::<WindowRow>(), 2, PLAN_LIVE, 0, out.as_mut_ptr(), 2), -1);
            assert_eq!(cxrs_ui_registry_plan(rows.as_ptr(), 2, PLAN_LIVE, 0, bad_out.mut_ptr::<u32>(), 2), -1);
            assert_eq!(cxrs_ui_registry_pick(bad_rows.ptr::<WindowRow>(), 2, PLAN_HIT, 0), -1);
        }
        assert_eq!(out, [u32::MAX; 2]);
    }
}
