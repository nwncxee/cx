//! FFI over the chat drawn as the game's own (`cx_core::services::chat_look`): places, hit tests, folding and art.

use cx_core::services::chat_look::{
    ArtQuad, Fold, MAX_QUADS, Rect, Sizes, StripParts, WindowArt, caret_x, fold_toggle, header_shows, header_top, is_old_default,
    list_art, list_rect, list_row_top, portrait_letter, pushes, same_setup, saved_height, scroll_column, scroll_thumb, sizes,
    stock_strip, stock_window, strip_art, strip_parts, strip_zone, window_art,
};

use crate::bytes_from_raw;

#[inline]
unsafe fn put<T>(out: *mut T, v: T) {
    if !out.is_null() {
        unsafe { *out = v };
    }
}

#[inline]
unsafe fn quads<'a>(out: *mut ArtQuad, cap: u32) -> &'a mut [ArtQuad] {
    if out.is_null() || cap == 0 { &mut [] } else { unsafe { core::slice::from_raw_parts_mut(out, cap as usize) } }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_chat_look_window(screen_w: f32, screen_h: f32, scale: f32, pane: u32, height: f32, out: *mut Rect) {
    unsafe { put(out, stock_window([screen_w, screen_h], scale, pane, height)) };
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_chat_look_strip(screen_w: f32, screen_h: f32, scale: f32, out: *mut Rect) {
    unsafe { put(out, stock_strip([screen_w, screen_h], scale)) };
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_chat_look_strip_parts(strip: *const Rect, scale: f32, text: f32, movable: u8, out: *mut StripParts) {
    let parts = unsafe { strip.as_ref() }.map_or_else(StripParts::default, |r| strip_parts(r, scale, text, movable != 0));
    unsafe { put(out, parts) };
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_chat_look_strip_zone(strip: *const Rect, scale: f32, movable: u8, x: f32, y: f32) -> u32 {
    unsafe { strip.as_ref() }.map_or(0, |r| strip_zone(r, scale, movable != 0, x, y))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_chat_look_fold(fold: *mut Fold, folded_h: f32, default_h: f32) {
    if let Some(f) = unsafe { fold.as_mut() } {
        *f = fold_toggle(f, folded_h, default_h);
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_chat_look_sizes(scale: f32, text: f32, out: *mut Sizes) {
    unsafe { put(out, sizes(scale, text)) };
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_chat_look_max_quads() -> u32 {
    MAX_QUADS as u32
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_chat_look_caret_x(x: f32, scale: f32) -> f32 {
    caret_x(x, scale)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_chat_look_saved_height(setting: f32) -> f32 {
    saved_height(setting)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_chat_look_header_top(window_y: f32, header_h: f32, bar_h: f32) -> f32 {
    header_top(window_y, header_h, bar_h)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_chat_look_header_shows(shown: u8, over_bar: u8, over_header: u8, dragging: u8) -> u8 {
    header_shows(shown != 0, over_bar != 0, over_header != 0, dragging != 0) as u8
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_chat_look_old_default(saved: *const u8, len: usize) -> u8 {
    core::str::from_utf8(unsafe { bytes_from_raw(saved, len) }).is_ok_and(is_old_default) as u8
}

/// # Safety
/// Each pointer is null or readable for its length.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_chat_look_same_setup(a: *const u8, a_len: usize, b: *const u8, b_len: usize) -> u8 {
    let text = |p, n| core::str::from_utf8(unsafe { bytes_from_raw(p, n) }).ok();
    matches!((text(a, a_len), text(b, b_len)), (Some(a), Some(b)) if same_setup(a, b)) as u8
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_chat_look_scroll(input: *const WindowArt, out_column: *mut Rect, out_thumb: *mut [f32; 2]) {
    let (column, thumb) =
        unsafe { input.as_ref() }.map_or((Rect::default(), [0.0; 2]), |i| (scroll_column(i), scroll_thumb(i)));
    unsafe {
        put(out_column, column);
        put(out_thumb, thumb);
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_chat_look_window_art(input: *const WindowArt, out: *mut ArtQuad, cap: u32) -> u32 {
    unsafe { input.as_ref() }.map_or(0, |i| window_art(i, unsafe { quads(out, cap) }) as u32)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_chat_look_strip_art(
    strip: *const Rect,
    scale: f32,
    hot: u8,
    over_quickbar: u8,
    out: *mut ArtQuad,
    cap: u32,
) -> u32 {
    unsafe { strip.as_ref() }.map_or(0, |r| strip_art(r, scale, hot != 0, over_quickbar != 0, unsafe { quads(out, cap) }) as u32)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_chat_look_list(strip: *const Rect, scale: f32, rows: u32, out: *mut Rect) {
    unsafe { put(out, strip.as_ref().map_or_else(Rect::default, |r| list_rect(r, scale, rows))) };
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_chat_look_list_row_top(list: *const Rect, scale: f32, text: f32, row: u32) -> f32 {
    unsafe { list.as_ref() }.map_or(0.0, |r| list_row_top(r, scale, text, row))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_chat_look_portrait_letter(given: u8, width: f32) -> u8 {
    portrait_letter(given, width)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_chat_look_pushes(content: f32, view: f32, grow: f32) -> f32 {
    pushes(content, view, grow)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_chat_look_list_art(rect: *const Rect, scale: f32, out: *mut ArtQuad, cap: u32) -> u32 {
    unsafe { rect.as_ref() }.map_or(0, |r| list_art(r, scale, unsafe { quads(out, cap) }) as u32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::ptr::{null, null_mut};

    #[test]
    fn places_and_art_come_through_and_nulls_are_ignored() {
        unsafe {
            let mut r = Rect::default();
            cxrs_chat_look_window(1920.0, 1080.0, 1.0, 0, 0.0, &mut r);
            assert_eq!(r, Rect { x: 0.0, y: 946.0, w: 720.0, h: 78.0 });
            let art = WindowArt { rect: r, scale: 1.0, strip_h: 0.0, view: 62.0, total: 100.0, top: 0.0 };
            let mut out = [ArtQuad::default(); 64];
            let n = cxrs_chat_look_window_art(&art, out.as_mut_ptr(), 64);
            assert!(n > 0 && out[0].x1 == 720.0);
            assert_eq!(cxrs_chat_look_window_art(&art, null_mut(), 0), n);
            let (mut column, mut thumb) = (Rect::default(), [0.0; 2]);
            cxrs_chat_look_scroll(&art, &mut column, &mut thumb);
            assert_eq!((column.x, thumb), (704.0, [974.0, 21.0]));
            cxrs_chat_look_scroll(null(), null_mut(), null_mut());
            cxrs_chat_look_strip(1920.0, 1080.0, 1.0, &mut r);
            assert_eq!(cxrs_chat_look_strip_zone(&r, 1.0, 0, 40.0, 1035.0), 1);
            assert_eq!(cxrs_chat_look_strip_zone(null(), 1.0, 0, 40.0, 1035.0), 0);
            let mut parts = StripParts::default();
            cxrs_chat_look_strip_parts(&r, 1.0, 16.0, 0, &mut parts);
            assert_eq!(parts.text_x0, 78.0);
            cxrs_chat_look_strip_parts(null(), 1.0, 16.0, 0, &mut parts);
            assert_eq!(parts, StripParts::default());
            assert_eq!(cxrs_chat_look_strip_art(&r, 1.0, 0, 1, out.as_mut_ptr(), 64), 9);
            let mut list = Rect::default();
            cxrs_chat_look_list(&r, 1.0, 5, &mut list);
            assert_eq!((list.y, list.h, cxrs_chat_look_list_row_top(&list, 1.0, 16.0, 1)), (938.0, 88.0, 956.0));
            cxrs_chat_look_list(null(), 1.0, 5, null_mut());
            assert_eq!(cxrs_chat_look_list_art(&r, 1.0, out.as_mut_ptr(), 64), 5);
            assert_eq!((cxrs_chat_look_strip_art(null(), 1.0, 0, 0, null_mut(), 0), cxrs_chat_look_list_art(null(), 1.0, null_mut(), 0)), (0, 0));
            cxrs_chat_look_window(0.0, 0.0, 0.0, 9, 0.0, null_mut());
            cxrs_chat_look_strip(0.0, 0.0, 0.0, null_mut());
        }
    }

    #[test]
    fn folding_the_header_and_the_old_layout_come_through() {
        unsafe {
            let mut f = Fold { y: 946.0, h: 78.0, open_h: 0.0 };
            let mut z = Sizes::default();
            cxrs_chat_look_sizes(1.0, 16.0, &mut z);
            cxrs_chat_look_sizes(1.0, 16.0, null_mut());
            assert_eq!((cxrs_chat_look_max_quads(), cxrs_chat_look_caret_x(78.0, 1.0)), (192, 77.0));
            cxrs_chat_look_fold(&mut f, z.bar, z.window);
            assert_eq!(f, Fold { y: 1012.0, h: 12.0, open_h: 78.0 });
            cxrs_chat_look_fold(null_mut(), 12.0, 78.0);
            let saved = b"w0.x=60\nw0.y=40\nw0.w=520\nw0.h=300\n";
            assert_eq!(cxrs_chat_look_old_default(saved.as_ptr(), saved.len()), 1);
            assert_eq!(cxrs_chat_look_old_default([0xffu8].as_ptr(), 1), 0);
            assert_eq!(cxrs_chat_look_old_default(null(), 0), 0);
        }
        assert_eq!((cxrs_chat_look_header_shows(1, 0, 1, 0), cxrs_chat_look_header_shows(0, 0, 1, 0)), (1, 0));
        assert_eq!(cxrs_chat_look_header_top(946.0, 28.0, 12.0), 918.0);
        assert_eq!(cxrs_chat_look_saved_height(3.86).round(), 330.0);
    }
}
