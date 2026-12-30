//! FFI over where the game has its chat (`cx_core::services::chat_place`).

use cx_core::services::chat_place::{
    Rect, StripHandles, is_old_default, same_setup, saved_height, stock_strip, stock_window, strip_handles,
};

use crate::bytes_from_raw;

#[inline]
unsafe fn put<T>(out: *mut T, v: T) {
    if !out.is_null() {
        unsafe { *out = v };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_chat_place_window(screen_w: f32, screen_h: f32, scale: f32, pane: u32, height: f32, out: *mut Rect) {
    unsafe { put(out, stock_window([screen_w, screen_h], scale, pane, height)) };
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_chat_place_strip(screen_w: f32, screen_h: f32, scale: f32, out: *mut Rect) {
    unsafe { put(out, stock_strip([screen_w, screen_h], scale)) };
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_chat_place_strip_handles(strip: *const Rect, scale: f32, out: *mut StripHandles) {
    let handles = unsafe { strip.as_ref() }.map_or_else(StripHandles::default, |r| strip_handles(r, scale));
    unsafe { put(out, handles) };
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_chat_place_saved_height(setting: f32) -> f32 {
    saved_height(setting)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_chat_place_old_default(saved: *const u8, len: usize) -> u8 {
    core::str::from_utf8(unsafe { bytes_from_raw(saved, len) }).is_ok_and(is_old_default) as u8
}

/// # Safety
/// Each pointer is null or readable for its length.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_chat_place_same_setup(a: *const u8, a_len: usize, b: *const u8, b_len: usize) -> u8 {
    let text = |p, n| core::str::from_utf8(unsafe { bytes_from_raw(p, n) }).ok();
    matches!((text(a, a_len), text(b, b_len)), (Some(a), Some(b)) if same_setup(a, b)) as u8
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::ptr::{null, null_mut};

    #[test]
    fn places_come_through_and_nulls_are_ignored() {
        unsafe {
            let mut r = Rect::default();
            cxrs_chat_place_window(1920.0, 1080.0, 1.0, 0, 0.0, &mut r);
            assert_eq!(r, Rect { x: 0.0, y: 946.0, w: 720.0, h: 78.0 });
            cxrs_chat_place_strip(1920.0, 1080.0, 1.0, &mut r);
            assert_eq!(r, Rect { x: 0.0, y: 1024.0, w: 1920.0, h: 23.0 });
            let mut h = StripHandles::default();
            cxrs_chat_place_strip_handles(&r, 1.0, &mut h);
            assert_eq!((h.grip.x, h.edge.x), (1896.0, 1914.0));
            cxrs_chat_place_strip_handles(null(), 1.0, &mut h);
            assert_eq!(h, StripHandles::default());
            cxrs_chat_place_strip_handles(&r, 1.0, null_mut());
            cxrs_chat_place_window(0.0, 0.0, 0.0, 9, 0.0, null_mut());
            cxrs_chat_place_strip(0.0, 0.0, 0.0, null_mut());
        }
    }

    #[test]
    fn saved_layouts_are_told_apart() {
        let saved = b"w0.x=60\nw0.y=40\nw0.w=520\nw0.h=300\n";
        unsafe {
            assert_eq!(cxrs_chat_place_old_default(saved.as_ptr(), saved.len()), 1);
            assert_eq!(cxrs_chat_place_old_default([0xffu8].as_ptr(), 1), 0);
            assert_eq!(cxrs_chat_place_old_default(null(), 0), 0);
            let (a, b) = (b"w0.x=1\nw0.toggles=7\n", b"w0.x=9\nw0.toggles=7\n");
            assert_eq!(cxrs_chat_place_same_setup(a.as_ptr(), a.len(), b.as_ptr(), b.len()), 1);
            assert_eq!(cxrs_chat_place_same_setup(a.as_ptr(), a.len(), null(), 0), 0);
        }
        assert_eq!(cxrs_chat_place_saved_height(3.86), 330.0);
    }
}
