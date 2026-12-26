//! The book of still model views (`cx_core::nui::stills`): bridge for `managed/Framework/RustHost.NuiStills.cs`.

use cx_core::nui::stills;
use cx_host::services::nui::stills::book;

use crate::bytes_from_raw;

/// Mixes `len` bytes into the wish `hash`; 0 starts a new one.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_still_mix(hash: u64, ptr: *const u8, len: usize) -> u64 {
    let from = if hash == 0 { stills::SEED } else { hash };
    stills::mix(from, unsafe { bytes_from_raw(ptr, len) }).max(1)
}

/// A new still's place in the book, or -1 when it is full.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_nui_still_open() -> i32 {
    book(|b, _| b.open()).map_or(-1, |i| i as i32)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_nui_still_close(still: u32) {
    book(|b, now| b.close(still as usize, now));
}

/// The picture the still is to show; 0 for none.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_nui_still_want(still: u32, key: u64) {
    book(|b, _| b.want(still as usize, key));
}

/// The still to draw next, or -1, and its wish in `key`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_still_next(key: *mut u64) -> i32 {
    if key.is_null() {
        return -1;
    }
    let Some((still, wish)) = book(|b, now| b.next(now)) else { return -1 };
    unsafe { *key = wish };
    still as i32
}

/// The number of the picture drawn for the still, or 0 when it is no longer wanted.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_nui_still_finished(still: u32, bytes: usize, whole: u8) -> u32 {
    book(|b, now| b.finished(still as usize, bytes, whole != 0, now))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_nui_still_failed(still: u32) {
    book(|b, now| b.failed(still as usize, now));
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_nui_still_shows(still: u32) -> u32 {
    book(|b, _| b.shows(still as usize))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_nui_still_place(still: u32, x: f32, y: f32, w: f32, h: f32) {
    book(|b, _| b.place(still as usize, [x, y, w, h]));
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_nui_still_take_over() {
    book(|b, now| b.take_over(now));
}

/// A picture the owner is to free, or 0; asked until it answers 0.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_nui_still_dropped() -> u32 {
    book(|b, _| b.dropped())
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_nui_still_lost() {
    book(|b, _| b.lost());
}
