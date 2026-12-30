//! C ABI over `cx_core::ui::setup`, the setup window of the main menu (`CX.Services.Setup`). The state, the rows and
//! the layout are the caller's memory; a null or misaligned pointer changes nothing and answers zeros.

use cx_core::ui::setup::{self, SetupIn, SetupLayout, SetupModel, SetupRow, SetupRowRects};

fn ok<T>(p: *const T) -> bool {
    !p.is_null() && p.is_aligned()
}

/// The rows and their rects as slices; empty when either is missing.
unsafe fn rows<'a>(rows: *mut SetupRow, rects: *mut SetupRowRects, len: u32) -> (&'a mut [SetupRow], &'a mut [SetupRowRects]) {
    if len == 0 || !ok(rows) || !ok(rects) {
        return (&mut [], &mut []);
    }
    unsafe { (core::slice::from_raw_parts_mut(rows, len as usize), core::slice::from_raw_parts_mut(rects, len as usize)) }
}

/// [`setup::fit_scale`] and [`setup::text_widths`]: writes the three widths, answers the scale.
///
/// # Safety
/// `widths` writable for three values.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_ui_setup_scale(vw: f32, vh: f32, gui: f32, widths: *mut [f32; 3]) -> f32 {
    let s = setup::fit_scale(vw, vh, gui);
    if ok(widths) {
        unsafe { *widths = setup::text_widths(s) };
    }
    s
}

/// [`setup::open`].
///
/// # Safety
/// `m` writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_ui_setup_open(m: *mut SetupModel, first_run: u8, no_gpu: u8) {
    if ok(m) {
        unsafe { *m = setup::open(first_run != 0, no_gpu != 0) };
    }
}

/// [`setup::go`].
///
/// # Safety
/// `m` writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_ui_setup_go(m: *mut SetupModel, page: u8) {
    if ok(m) {
        setup::go(unsafe { &mut *m }, page);
    }
}

/// [`setup::layout`] of `len` rows into `rects` and `out`.
///
/// # Safety
/// `m` and `out` writable, `input` readable, `rows_p` and `rects` for `len` values each.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_ui_setup_layout(
    m: *mut SetupModel,
    input: *const SetupIn,
    rows_p: *mut SetupRow,
    rects: *mut SetupRowRects,
    len: u32,
    out: *mut SetupLayout,
) {
    if ok(m) && ok(input) && ok(out) {
        let (r, o) = unsafe { rows(rows_p, rects, len) };
        unsafe { *out = setup::layout(&mut *m, &*input, r, o) };
    }
}

/// The pointer: `what` 0 moved, 1 left button down, 2 left button up. Answers what to do (`setup::ACT_*`).
///
/// # Safety
/// As [`cxrs_ui_setup_layout`], `l` readable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_ui_setup_pointer(
    m: *mut SetupModel,
    l: *const SetupLayout,
    rows_p: *mut SetupRow,
    rects: *mut SetupRowRects,
    len: u32,
    what: u8,
    x: f32,
    y: f32,
) -> u8 {
    if !ok(m) || !ok(l) {
        return setup::ACT_NONE;
    }
    let (m, l, (r, o)) = unsafe { (&mut *m, &*l, rows(rows_p, rects, len)) };
    match what {
        0 => {
            setup::motion(m, l, r, o, x, y);
            setup::ACT_NONE
        }
        1 => setup::press(m, l, r, o, x, y),
        _ => setup::release(m, l, r, o, x, y),
    }
}

/// [`setup::wheel`].
///
/// # Safety
/// `m` writable, `l` readable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_ui_setup_wheel(m: *mut SetupModel, l: *const SetupLayout, dy: f32) {
    if ok(m) && ok(l) {
        unsafe { setup::wheel(&mut *m, &*l, dy) };
    }
}

/// [`setup::key`]: answers what to do (`setup::ACT_*`).
///
/// # Safety
/// As [`cxrs_ui_setup_pointer`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_ui_setup_key(
    m: *mut SetupModel,
    l: *const SetupLayout,
    rows_p: *mut SetupRow,
    rects: *mut SetupRowRects,
    len: u32,
    sdl: u32,
    shift: u8,
) -> u8 {
    if !ok(m) || !ok(l) {
        return setup::ACT_NONE;
    }
    let (m, l, (r, o)) = unsafe { (&mut *m, &*l, rows(rows_p, rects, len)) };
    setup::key(m, l, r, o, sdl, shift != 0)
}

/// [`setup::focus_rect`], and the scroll bar's thumb (its top and length) into `thumb`.
///
/// # Safety
/// `m` and `l` readable, `rows_p` for `len` values, `thumb` writable for two.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_ui_setup_marks(m: *const SetupModel, l: *const SetupLayout, rows_p: *const SetupRow, len: u32, thumb: *mut [f32; 2]) -> i32 {
    if !ok(m) || !ok(l) {
        return -1;
    }
    let (m, l) = unsafe { (&*m, &*l) };
    if ok(thumb) {
        unsafe { *thumb = setup::thumb(m, l).into() };
    }
    let r = if len == 0 || !ok(rows_p) { &[] } else { unsafe { core::slice::from_raw_parts(rows_p, len as usize) } };
    setup::focus_rect(m, r)
}

/// [`setup::card_enabled`].
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_setup_card_enabled(flags: u8, card: u8) -> u8 {
    setup::card_enabled(flags, card) as u8
}

/// [`setup::suggest_preset`].
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_setup_suggest_preset(kind: u8, local_bytes: u64) -> u8 {
    setup::suggest_preset(kind, local_bytes)
}

/// [`setup::opens`]: keeps the count in `steady`, answers 1 on the frame the window opens.
///
/// # Safety
/// `steady` writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_ui_setup_opens(steady: *mut u32, at_menu: u8, ready: u8) -> u8 {
    if !ok(steady) {
        return 0;
    }
    let (n, open) = setup::opens(unsafe { *steady }, at_menu != 0, ready != 0);
    unsafe { *steady = n };
    open as u8
}

/// The byte size of the mirrored struct `which` names: 0 the state, 1 a row, 2 its rects, 3 the input, 4 the layout.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_setup_abi_size(which: u8) -> usize {
    match which {
        0 => size_of::<SetupModel>(),
        1 => size_of::<SetupRow>(),
        2 => size_of::<SetupRowRects>(),
        3 => size_of::<SetupIn>(),
        4 => size_of::<SetupLayout>(),
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::ptr::{null, null_mut};

    #[test]
    fn missing_pointers_answer_zeros_and_good_ones_reach_the_window() {
        unsafe {
            cxrs_ui_setup_open(null_mut(), 1, 0);
            cxrs_ui_setup_go(null_mut(), 2);
            cxrs_ui_setup_wheel(null_mut(), null(), 1.0);
            cxrs_ui_setup_layout(null_mut(), null(), null_mut(), null_mut(), 3, null_mut());
            assert_eq!(cxrs_ui_setup_pointer(null_mut(), null(), null_mut(), null_mut(), 0, 1, 0.0, 0.0), 0);
            assert_eq!(cxrs_ui_setup_key(null_mut(), null(), null_mut(), null_mut(), 0, 13, 0), 0);
            assert_eq!(cxrs_ui_setup_marks(null(), null(), null(), 0, null_mut()), -1);
            assert_eq!(cxrs_ui_setup_opens(null_mut(), 1, 1), 0);
            assert_eq!(cxrs_ui_setup_scale(1280.0, 720.0, 1.0, null_mut()), 1.0);

            let mut m = setup::open(false, false);
            cxrs_ui_setup_open(&mut m, 1, 0);
            let input = SetupIn { vw: 1280.0, vh: 720.0, scale: 1.0, body_h: 16.0, buttons_w: [90.0; 6], ..SetupIn::default() };
            let mut l = SetupLayout::default();
            cxrs_ui_setup_layout(&mut m, &input, null_mut(), null_mut(), 0, &mut l);
            assert_eq!(l.rects[setup::R_WINDOW].x1 - l.rects[setup::R_WINDOW].x0, 780.0);
            assert_eq!(cxrs_ui_setup_key(&mut m, &l, null_mut(), null_mut(), 0, 13, 0), setup::ACT_USE);
            cxrs_ui_setup_go(&mut m, 2);
            let (mut row, mut rect) = (SetupRow::default(), SetupRowRects::default());
            cxrs_ui_setup_layout(&mut m, &input, &mut row, &mut rect, 1, &mut l);
            assert_eq!(cxrs_ui_setup_pointer(&mut m, &l, &mut row, &mut rect, 1, 1, rect.row.x0 + 1.0, rect.row.y0 + 1.0), setup::ACT_MOVED);
            assert_eq!(row.value, 1);
        }
        assert_eq!([0u8, 1, 2, 3, 4, 5].map(|i| cxrs_ui_setup_abi_size(i)), [24, 8, 48, 76, 300, 0]);
        assert_eq!([cxrs_ui_setup_card_enabled(1, 3), cxrs_ui_setup_card_enabled(1, 2), cxrs_ui_setup_suggest_preset(2, 0)], [0, 1, 0]);
    }
}
