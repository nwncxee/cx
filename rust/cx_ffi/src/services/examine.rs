//! FFI exports for the examine windows (`cx_core::services::examine` + `cx_host::services::hud::examine`).

use alloc::vec::Vec;
use core::mem::size_of;

use cx_core::services::examine::{
    ExamineMark, ExamineShape, ExamineSlot, WINDOWS, compare, copy_text, difference, place, shapes,
};
use cx_host::runtime::frame::FrameHost;
use cx_host::runtime::hooks::HookManager;
use cx_host::services::hud::examine::{self as host_examine, CanTakeCb, SnapCb};

use crate::host::services::with_ffi_host_ctx;

/// One decoded line, in a blob of UTF-16 text.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct ExamineLine {
    pub start: u32,
    pub len: u32,
    pub section: u32,
}

#[inline]
unsafe fn opt_fn<T: Copy>(addr: usize) -> Option<T> {
    if addr == 0 || size_of::<T>() != size_of::<usize>() {
        None
    } else {
        let p = core::ptr::with_exposed_provenance::<()>(addr);
        Some(unsafe { core::mem::transmute_copy::<*const (), T>(&p) })
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_examine_init(
    hooks: *mut HookManager,
    frames: *mut FrameHost,
    can_take_cb: usize,
    snap_cb: usize,
) -> u8 {
    let can_take = unsafe { opt_fn::<CanTakeCb>(can_take_cb) };
    let snap = unsafe { opt_fn::<SnapCb>(snap_cb) };
    unsafe { with_ffi_host_ctx(hooks, frames, |ctx| host_examine::init(ctx, can_take, snap)) }.map_or(0, u8::from)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_examine_identify(oid: u32) -> u8 {
    u8::from(host_examine::identify(oid))
}

/// Write `src` to `out` when it fits; returns its length either way.
unsafe fn give<T: Copy>(src: &[T], out: *mut T, cap: usize) -> usize {
    if !out.is_null() && src.len() <= cap {
        unsafe { core::ptr::copy_nonoverlapping(src.as_ptr(), out, src.len()) };
    }
    src.len()
}

/// Whether a stock examine panel is on screen.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_examine_stock_up() -> u8 {
    u8::from(host_examine::stock_up())
}

/// The stock examine panel on screen as plain text, in the engine's codepage.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_examine_stock_text(out: *mut u8, cap: usize) -> usize {
    unsafe { give(&host_examine::stock_text(), out, cap) }
}

/// Bytes `from..to` of a stock text box as plain text: `bytes` holds its lines joined, `lens` their lengths.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_examine_copy_text(
    bytes: *const u8,
    len: usize,
    lens: *const i32,
    count: usize,
    from: usize,
    to: usize,
    out: *mut u8,
    cap: usize,
) -> usize {
    if bytes.is_null() || lens.is_null() || count == 0 {
        return 0;
    }
    let mut rest = unsafe { core::slice::from_raw_parts(bytes, len) };
    let mut all: Vec<&[u8]> = Vec::with_capacity(count);
    for &n in unsafe { core::slice::from_raw_parts(lens, count) } {
        let (line, after) = rest.split_at(usize::try_from(n).unwrap_or(0).min(rest.len()));
        all.push(line);
        rest = after;
    }
    unsafe { give(&copy_text(&all, from, to), out, cap) }
}

/// What a changed line held on the other item.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_examine_difference(
    mine: *const u16,
    my_len: usize,
    other: *const u16,
    other_len: usize,
    out: *mut u16,
    cap: usize,
) -> usize {
    if mine.is_null() || other.is_null() {
        return 0;
    }
    let (mine, other) =
        unsafe { (core::slice::from_raw_parts(mine, my_len), core::slice::from_raw_parts(other, other_len)) };
    unsafe { give(&difference(mine, other), out, cap) }
}

/// The window `subject` goes to, or `-1` for a bad argument.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_examine_place(
    slots: *const ExamineSlot,
    count: usize,
    item: u8,
    subject: u64,
    multiple: u8,
    others: i32,
) -> i32 {
    if slots.is_null() || !slots.is_aligned() || count != WINDOWS {
        return -1;
    }
    let slots = unsafe { &*slots.cast::<[ExamineSlot; WINDOWS]>() };
    place(slots, item != 0, subject, multiple != 0, usize::try_from(others).unwrap_or(0)) as i32
}

unsafe fn lines<'a>(text: *const u16, len: usize, rows: *const ExamineLine, count: usize) -> Vec<(u8, &'a [u16])> {
    if rows.is_null() || count == 0 {
        return Vec::new();
    }
    let text: &[u16] = if text.is_null() || len == 0 { &[] } else { unsafe { core::slice::from_raw_parts(text, len) } };
    unsafe { core::slice::from_raw_parts(rows, count) }
        .iter()
        .map(|r| {
            let start = r.start as usize;
            let line = start.checked_add(r.len as usize).and_then(|end| text.get(start..end)).unwrap_or(&[]);
            (r.section as u8, line)
        })
        .collect()
}

/// Compare one item's lines with another's; writes a mark for each of the `my_count` lines.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_examine_compare(
    my_text: *const u16,
    my_len: usize,
    my_rows: *const ExamineLine,
    my_count: usize,
    other_text: *const u16,
    other_len: usize,
    other_rows: *const ExamineLine,
    other_count: usize,
    out: *mut ExamineMark,
) {
    if out.is_null() || my_rows.is_null() || my_count == 0 {
        return;
    }
    let mine = unsafe { lines(my_text, my_len, my_rows, my_count) };
    let other = unsafe { lines(other_text, other_len, other_rows, other_count) };
    compare(&mine, &other, unsafe { core::slice::from_raw_parts_mut(out, my_count) });
}

/// How each of the `count` lines is laid out.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_examine_shapes(
    text: *const u16,
    len: usize,
    rows: *const ExamineLine,
    count: usize,
    out: *mut ExamineShape,
) {
    if out.is_null() || rows.is_null() || count == 0 {
        return;
    }
    let lines = unsafe { lines(text, len, rows, count) };
    shapes(&lines, unsafe { core::slice::from_raw_parts_mut(out, count) });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_past_the_text_are_empty_and_nulls_do_nothing() {
        let text: Vec<u16> = "Keen".encode_utf16().collect();
        let rows = [
            ExamineLine { start: 0, len: 4, section: 2 },
            ExamineLine { start: 2, len: 90, section: 2 },
            ExamineLine { start: u32::MAX, len: u32::MAX, section: 2 },
        ];
        let mut out = [ExamineMark::default(); 3];
        let mut shape = [ExamineShape::default(); 3];
        unsafe {
            cxrs_examine_shapes(text.as_ptr(), 4, rows.as_ptr(), 3, shape.as_mut_ptr());
            cxrs_examine_shapes(core::ptr::null(), 0, core::ptr::null(), 0, core::ptr::null_mut());
            cxrs_examine_compare(text.as_ptr(), 4, rows.as_ptr(), 3, text.as_ptr(), 4, rows.as_ptr(), 1, out.as_mut_ptr());
            cxrs_examine_compare(core::ptr::null(), 0, core::ptr::null(), 0, core::ptr::null(), 0, core::ptr::null(), 0, core::ptr::null_mut());
            assert_eq!(cxrs_examine_place(core::ptr::null(), 0, 1, 1, 1, 1), -1);
            assert_eq!(cxrs_examine_init(core::ptr::null_mut(), core::ptr::null_mut(), 0, 0), 0);
        }
        assert_eq!((out[0].state, out[1].state, out[2].state), (1, 0, 0));
        assert_eq!(shape.map(|s| s.shape), [3, 1, 1]);
        // A length past the bytes is cut to them, and a short buffer is told the length it needs.
        let mut got = [0u8; 8];
        let n = unsafe {
            cxrs_examine_copy_text(b"abcd".as_ptr(), 4, [2i32, 90, -1].as_ptr(), 3, 0, 4, got.as_mut_ptr(), 8)
        };
        assert_eq!(&got[..n], b"ab\ncd");
        let n = unsafe {
            cxrs_examine_copy_text(b"abcd".as_ptr(), 4, [4i32].as_ptr(), 1, 0, 4, core::ptr::null_mut(), 0)
        };
        assert_eq!(n, 4);
    }
}
