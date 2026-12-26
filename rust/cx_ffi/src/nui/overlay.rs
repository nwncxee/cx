//! NUI elements by their JSON id (`cx_core::nui::element_key`): the key table every element-keyed policy family
//! looks up, and the id of the window a hit names.

use alloc::boxed::Box;

use cx_core::nui::element_key::ElementKeys;
use cx_host::services::nui::{hit_test, overlay, text_wrap};

use crate::host::services::slice_or_empty;

/// A new, empty key table; free it with [`cxrs_nui_keys_free`].
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_nui_keys_new() -> *mut ElementKeys {
    Box::into_raw(Box::new(ElementKeys::new()))
}

/// Files `key` (UTF-8, the policy key without its family) under `slot`.
///
/// # Safety
/// `h` is a live table no other call holds; `key` points to `len` readable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_keys_add(h: *mut ElementKeys, key: *const u8, len: usize, slot: u32) {
    if let Some(t) = unsafe { h.as_mut() } {
        t.add(unsafe { slice_or_empty(key, len) }, slot);
    }
}

/// The slot whose key names the element `id` of the window `window`, or -1.
///
/// # Safety
/// `h` is null or a live table; the pointers cover their lengths.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_keys_find(
    h: *const ElementKeys,
    window: *const u8,
    window_len: usize,
    id: *const u8,
    id_len: usize,
) -> i32 {
    let Some(t) = (unsafe { h.as_ref() }) else {
        return -1;
    };
    let (window, id) = unsafe { (slice_or_empty(window, window_len), slice_or_empty(id, id_len)) };
    t.find(window, id).map_or(-1, |slot| slot as i32)
}

/// # Safety
/// `h` is null or a table from [`cxrs_nui_keys_new`], freed once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_keys_free(h: *mut ElementKeys) {
    if !h.is_null() {
        drop(unsafe { Box::from_raw(h) });
    }
}

/// The id of the window `window` (a hit's), copied to `dst`: its length, 0 when it has none or is not known any more.
///
/// # Safety
/// `dst` is writable for `cap` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_hit_window_id(window: isize, dst: *mut u8, cap: usize) -> i32 {
    let id = hit_test::window_id_of(window);
    let src = id.as_bytes();
    if dst.is_null() || src.is_empty() || src.len() > cap {
        return 0;
    }
    unsafe { core::ptr::copy_nonoverlapping(src.as_ptr(), dst, src.len()) };
    src.len() as i32
}

/// Sets the policy key `key` of a family (`overlay::TIMER` ...), without the family's prefix; an empty value releases
/// it. 0 when taken, else the length of the reason written to `reason`, at least 1 and cut to `cap`.
///
/// # Safety
/// The pointers cover their lengths; `reason` is writable for `cap` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_overlay_set(
    family: u32,
    key: *const u8,
    key_len: usize,
    val: *const u8,
    val_len: usize,
    reason: *mut u8,
    cap: usize,
) -> i32 {
    let (key, val) = unsafe { (slice_or_empty(key, key_len), slice_or_empty(val, val_len)) };
    let set = match core::str::from_utf8(val) {
        Ok(v) => overlay::set(family, key, v),
        Err(_) => Err("not valid UTF-8".into()),
    };
    let Err(why) = set else {
        return 0;
    };
    let mut n = why.len().min(cap);
    while !why.is_char_boundary(n) {
        n -= 1;
    }
    if !reason.is_null() && n > 0 {
        unsafe { core::ptr::copy_nonoverlapping(why.as_ptr(), reason, n) };
    }
    n.max(1) as i32
}

/// Releases every key of a family whose full key (`name` and the key) starts with `prefix`.
///
/// # Safety
/// The pointers cover their lengths.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_overlay_release(
    family: u32,
    name: *const u8,
    name_len: usize,
    prefix: *const u8,
    prefix_len: usize,
) {
    let (name, prefix) = unsafe { (slice_or_empty(name, name_len), slice_or_empty(prefix, prefix_len)) };
    overlay::release(family, name, prefix);
}

/// How many keys a family holds.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_nui_overlay_count(family: u32) -> i32 {
    overlay::count(family) as i32
}

/// What to draw over the elements of the last whole frame (`overlay::ops`); answers how many were written.
///
/// # Safety
/// `out` is writable for `cap` operations.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_overlay_ops(out: *mut overlay::OverlayOp, cap: usize, flashes: u8) -> usize {
    if out.is_null() {
        return 0;
    }
    unsafe { overlay::ops(out, cap, flashes != 0) }
}

/// The size of one `overlay::OverlayOp`, for the C# mirror's self-check.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_nui_overlay_op_size() -> usize {
    core::mem::size_of::<overlay::OverlayOp>()
}

/// `press.<id>` for an element: 1 on, 0 off, -1 when no key names it.
///
/// # Safety
/// The pointers cover their lengths.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_overlay_press(
    window: *const u8,
    window_len: usize,
    id: *const u8,
    id_len: usize,
) -> i32 {
    let (window, id) = unsafe { (slice_or_empty(window, window_len), slice_or_empty(id, id_len)) };
    overlay::press(window, id).map_or(-1, i32::from)
}

/// Is the element faded out by a filter (`overlay::is_faded`)?
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_nui_overlay_faded(element: isize) -> u8 {
    u8::from(overlay::is_faded(element))
}

/// Can `wrap.<id>` be kept (`text_wrap::armed`)?
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_nui_text_wrap_armed() -> u8 {
    u8::from(text_wrap::armed())
}

/// The text a timer shows now (`overlay::timer_text`), written to `dst`: its length, or -1 when there is no such timer.
///
/// # Safety
/// `key` covers its length; `dst` is writable for `cap` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_timer_text(key: *const u8, key_len: usize, dst: *mut u8, cap: usize) -> i32 {
    let key = unsafe { slice_or_empty(key, key_len) };
    if dst.is_null() {
        return -1;
    }
    let mut buf = [0u8; 128];
    let n = buf.len().min(cap);
    let Some(len) = overlay::timer_text(key, &mut buf[..n]) else {
        return -1;
    };
    unsafe { core::ptr::copy_nonoverlapping(buf.as_ptr(), dst, len) };
    len as i32
}
