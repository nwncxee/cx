//! FFI exports for the CX active effects panel (`cx_core::services::effects` +
//! `cx_host::services::hud::effects`). Same call pattern and string-buffer convention as
//! [`super::action_queue`].

use core::mem::size_of;

use cx_core::services::effects::{EfDetail, EfFrame, EfLayout, EfRow, EfSample};
use cx_core::services::hud_demo::EfDemoPicks;
use cx_host::runtime::frame::FrameHost;
use cx_host::runtime::hooks::HookManager;
use cx_host::services::hud::effects as host;

use crate::host::services::with_ffi_host_ctx;

/// Checked mutable slice for an FFI pointer: non-null, aligned, and no larger than `isize::MAX` bytes.
#[inline]
unsafe fn slice_mut<'a, T>(ptr: *mut T, len: usize) -> Option<&'a mut [T]> {
    if len == 0 {
        return Some(&mut []);
    }
    let elem = size_of::<T>();
    if ptr.is_null() || !ptr.is_aligned() || elem == 0 || len > (isize::MAX as usize) / elem {
        return None;
    }
    Some(unsafe { core::slice::from_raw_parts_mut(ptr, len) })
}

/// Checked shared slice for an FFI pointer.
#[inline]
unsafe fn slice_ref<'a, T>(ptr: *const T, len: usize) -> Option<&'a [T]> {
    if len == 0 {
        return Some(&[]);
    }
    let elem = size_of::<T>();
    if ptr.is_null() || !ptr.is_aligned() || elem == 0 || len > (isize::MAX as usize) / elem {
        return None;
    }
    Some(unsafe { core::slice::from_raw_parts(ptr, len) })
}

/// Write `v` through an optional out pointer (null or misaligned = skipped).
#[inline]
unsafe fn put<T>(out: *mut T, v: T) {
    if !out.is_null() && out.is_aligned() {
        unsafe { out.write(v) };
    }
}

/// Arm the effect icon poll; 1 when armed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_effects_init(hooks: *mut HookManager, frames: *mut FrameHost) -> u8 {
    unsafe { with_ffi_host_ctx(hooks, frames, |ctx| host::init(ctx)) }.map(u8::from).unwrap_or(0)
}

/// The layout the `activeeffects.*` knobs ask for at `ui_scale` with text of `text_px` (at UI scale; 0 = the
/// default size); 0 when `out` is unusable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_effects_default_layout(ui_scale: f32, text_px: f32, out: *mut EfLayout) -> u8 {
    if out.is_null() || !out.is_aligned() {
        return 0;
    }
    unsafe { out.write(host::default_layout(ui_scale, text_px)) };
    1
}

/// Scroll by wheel notches (positive = toward later rows); 1 when the panel moved, so the caller keeps the wheel.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_effects_wheel(notches: f32) -> u8 {
    u8::from(host::wheel(notches))
}

/// Turn `delta` pages; 1 when the page changed.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_effects_page(delta: i32) -> u8 {
    u8::from(host::page_by(delta))
}

/// Turn the scripted preview on (`on` non-zero) or off. 0 when it was asked on and the game's tables gave no
/// rows to show (the preview stays off).
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_effects_set_preview(on: u8) -> u8 {
    u8::from(host::set_preview(on != 0))
}

/// Lay out, animate and write up to `cap` rows and their text; returns the rows written.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_effects_snapshot(
    layout: *const EfLayout,
    motion: f32,
    rows: *mut EfRow,
    cap: u32,
    strbuf: *mut u8,
    str_cap: u32,
    out_frame: *mut EfFrame,
    out_str_need: *mut u32,
) -> u32 {
    if layout.is_null() || !layout.is_aligned() {
        return 0;
    }
    let layout = unsafe { *layout };
    let (Some(rows), Some(buf)) =
        (unsafe { slice_mut(rows, cap as usize) }, unsafe { slice_mut(strbuf, str_cap as usize) })
    else {
        return 0;
    };
    let (frame, need) = host::snapshot(&layout, motion, rows, buf);
    unsafe {
        put(out_frame, frame);
        put(out_str_need, need.min(u32::MAX as usize) as u32);
    }
    frame.rows
}

/// Set the hidden icon ids from the `activeeffects.hidden` text (UTF-8, comma or space separated decimal
/// effecticons.2da rows); returns how many were kept.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_effects_set_hidden(list: *const u8, len: u32) -> u32 {
    let Some(s) = (unsafe { slice_ref(list, len as usize) }) else {
        return 0;
    };
    host::set_hidden(s)
}

/// Hover a row (0 = none).
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_effects_hover(id: u32) {
    host::hover(id);
}

/// Press a row: animate it and send the stock effect icon click (GUI event 5) to the server.
/// Returns the icon id sent, or 0.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_effects_press(id: u32) -> u32 {
    host::press(id)
}

/// The row under a point relative to the panel anchor, or 0.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_effects_hit_test(x: f32, y: f32) -> u32 {
    host::hit_test(x, y)
}

/// Tooltip detail of a row; 0 when the row is gone or `out` is unusable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_effects_detail(id: u32, out: *mut EfDetail) -> u8 {
    if out.is_null() || !out.is_aligned() {
        return 0;
    }
    match host::detail(id) {
        Some(d) => {
            unsafe { out.write(d) };
            1
        }
        None => 0,
    }
}

/// Forget every learned effect lifetime.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_effects_forget_learned() {
    host::forget_learned();
}

/// Drop cached names and icons.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_effects_invalidate_text() {
    host::invalidate_text();
}

/// Self-check: back to the boot state.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_effects_reset_for_test() {
    host::reset_for_test();
}

/// Self-check: feed one poll by hand (newest first) at `now_ms`; holds the frame poll off until
/// `cxrs_effects_test_release`. 0 when `samples` is unusable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_effects_test_inject(samples: *const EfSample, n: u32, now_ms: u64) -> u8 {
    let Some(s) = (unsafe { slice_ref(samples, n as usize) }) else {
        return 0;
    };
    host::test_inject(s, now_ms);
    1
}

/// Self-check: advance animation by hand.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_effects_test_tick(dt_ms: f32, motion: f32) {
    host::test_tick(dt_ms, motion);
}

/// Self-check: hand the poll back to the engine.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_effects_test_release() {
    host::test_release();
}

/// Self-check: cache `len` UTF-8 bytes at `text` for namespace `ns` (1 effect name, 2 icon resref) and `id`, so a snapshot carries
/// texts without an engine; 1 when stored, 0 for an unknown namespace or an unusable pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_effects_test_text(ns: u32, id: u32, text: *const u8, len: u32) -> u8 {
    let Some(s) = (unsafe { slice_ref(text, len as usize) }) else {
        return 0;
    };
    u8::from(host::test_text(ns, id, s))
}

/// Self-check: preview the `n` effecticons.2da rows at `icons` (up to eleven; each sorts by its row) instead of
/// the table's rows, the script held at `now_ms` (from 0 at the first call) until the next call or
/// `cxrs_effects_test_release`. 0 without a row or for an unusable pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_effects_test_preview(icons: *const u32, n: u32, now_ms: u64) -> u8 {
    let Some(src) = (unsafe { slice_ref(icons, n as usize) }) else {
        return 0;
    };
    let mut p = EfDemoPicks::default();
    for (i, &k) in src.iter().take(p.icons.len()).enumerate() {
        p.icons[i] = k;
        p.sort_keys[i] = k;
        p.n += 1;
    }
    u8::from(host::test_preview_at(&p, now_ms))
}
