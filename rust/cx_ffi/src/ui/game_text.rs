//! FFI exports for the game's own text look (`cx_core::ui::game_text`).

use cx_core::ui::game_text::{Layers, filter, pen_gap, pen_step};

use crate::bytes_from_raw_mut;

/// The extra advance after each glyph, in px.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_game_text_pen_gap(spacing: f32, px: f32, nominal: f32) -> f32 {
    pen_gap(spacing, px, nominal)
}

/// How far the pen moves over a glyph, a whole number of px.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_game_text_pen_step(advance: f32, gap: f32) -> f32 {
    pen_step(advance, gap)
}

/// Fill a glyph's black layer and apply the contrast to its letter, on a square plane of `side`; 0 when a box is off it.
///
/// # Safety
/// `plane` is null or valid for `len` bytes of reads and writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_game_text_filter(
    plane: *mut u8,
    len: usize,
    side: u32,
    body_x: u32,
    body_y: u32,
    under_x: u32,
    under_y: u32,
    w: u32,
    h: u32,
    contrast: f32,
    opacity: f32,
) -> u8 {
    let plane = unsafe { bytes_from_raw_mut(plane, len) };
    let at = Layers {
        body: (body_x as usize, body_y as usize),
        under: (under_x as usize, under_y as usize),
        w: w as usize,
        h: h as usize,
    };
    u8::from(filter(plane, side as usize, at, contrast, opacity))
}
