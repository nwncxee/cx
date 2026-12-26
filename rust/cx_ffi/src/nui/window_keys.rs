//! A NUI window's keys and the one key press an element may ask for (`cx_host::services::nui::window_keys`).

use cx_host::services::nui::window_keys::{self, Taken};

use crate::host::services::slice_or_empty;

/// Copies an answer to `dst`: its length, or 0 when there is none or it does not fit.
unsafe fn answer(a: Option<&[u8]>, dst: *mut u8, cap: usize) -> i32 {
    match a {
        Some(a) if !dst.is_null() && a.len() <= cap => {
            unsafe { core::ptr::copy_nonoverlapping(a.as_ptr(), dst, a.len()) };
            a.len() as i32
        }
        _ => 0,
    }
}

/// -1 for a press left alone, 0 for one swallowed, else the length of the answer copied to `dst`.
unsafe fn taken(t: Taken, dst: *mut u8, cap: usize) -> i32 {
    match t {
        Taken::No => -1,
        Taken::Swallowed => 0,
        Taken::Answer(a) => unsafe { answer(Some(&a), dst, cap) },
    }
}

/// Offers an SDL key press to the topmost window that declares its chord; 1 when it is that window's.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_nui_window_key(sym: u32, mods: i32, in_field: u8) -> u8 {
    u8::from(window_keys::press(sym, mods, in_field != 0))
}

/// Sets `capture.<key>`, or releases it with an empty value. 0 when taken, else the length of the reason written to
/// `reason`, at least 1 and cut to `cap`.
///
/// # Safety
/// The pointers cover their lengths; `reason` is writable for `cap` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_capture_set(
    key: *const u8,
    key_len: usize,
    val: *const u8,
    val_len: usize,
    reason: *mut u8,
    cap: usize,
) -> i32 {
    let (key, val) = unsafe { (slice_or_empty(key, key_len), slice_or_empty(val, val_len)) };
    let Err(why) = window_keys::capture_set(key, core::str::from_utf8(val).unwrap_or("?")) else {
        return 0;
    };
    // Every reason is ASCII, so a cut never splits a character.
    let n = why.len().min(cap);
    let written = unsafe { answer(Some(&why.as_bytes()[..n]), reason, cap) };
    written.max(1)
}

/// Releases every `capture.` key that starts with `prefix`.
///
/// # Safety
/// `prefix` covers `len` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_capture_release(prefix: *const u8, len: usize) {
    window_keys::capture_release(unsafe { slice_or_empty(prefix, len) });
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_nui_capture_count() -> i32 {
    window_keys::capture_count() as i32
}

/// A mouse button went down, `on_nui` for the left one on a server window. The length of the answer to send for a wait it
/// ended, or 0.
///
/// # Safety
/// `dst` is writable for `cap` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_capture_click(on_nui: u8, dst: *mut u8, cap: usize) -> i32 {
    unsafe { answer(window_keys::capture_click(on_nui != 0).as_deref(), dst, cap) }
}

/// Ends a wait: the length of the answer to send, or 0.
///
/// # Safety
/// `dst` is writable for `cap` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_capture_cancel(dst: *mut u8, cap: usize) -> i32 {
    unsafe { answer(window_keys::capture_cancel().as_deref(), dst, cap) }
}

/// Offers an SDL key press to the element waiting for one: -1 when the key is not its, 0 when it is swallowed, else
/// swallowed and the length of the answer to send.
///
/// # Safety
/// `dst` is writable for `cap` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_capture_key(sym: u32, mods: i32, dst: *mut u8, cap: usize) -> i32 {
    unsafe { taken(window_keys::capture_key(sym, mods), dst, cap) }
}

/// Offers a mouse button's press to the element waiting for a key, answered as [`cxrs_nui_capture_key`] does.
///
/// # Safety
/// `dst` is writable for `cap` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_capture_button(button: u8, mods: i32, dst: *mut u8, cap: usize) -> i32 {
    unsafe { taken(window_keys::capture_button(button, mods), dst, cap) }
}

/// The box of the element waiting for a key, `x, y, w, h`; 0 when none waits.
///
/// # Safety
/// `dst` is writable for four floats.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_capture_box(dst: *mut f32) -> u8 {
    match window_keys::capture_box() {
        Some(b) if !dst.is_null() => {
            unsafe { core::ptr::copy_nonoverlapping(b.as_ptr(), dst, b.len()) };
            1
        }
        _ => 0,
    }
}
