//! FFI exports for the CX action queue panel (`cx_core::services::action_queue` +
//! `cx_host::services::hud::action_queue`).
//!
//! Per draw the managed panel calls `cxrs_actionqueue_default_layout` (or builds its own `AqLayout`), then
//! `cxrs_actionqueue_snapshot` once; the stock panel stays hidden only while snapshots keep arriving. Row text
//! is UTF-8 in the caller's buffer at each row's `TextSpan`s; when `out_str_need` exceeds the buffer, some
//! spans came back empty and the next call should pass a larger one.

use core::mem::size_of;

use cx_core::services::action_queue::{AqDetail, AqFrame, AqLayout, AqRow, AqSample};
use cx_core::services::hud_demo::AqDemoPicks;
use cx_host::runtime::frame::FrameHost;
use cx_host::runtime::hooks::HookManager;
use cx_host::services::hud::action_queue as host;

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

/// Arm the queue poll and the spell-note hook; 1 when armed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_actionqueue_init(hooks: *mut HookManager, frames: *mut FrameHost) -> u8 {
    unsafe { with_ffi_host_ctx(hooks, frames, |ctx| host::init(ctx)) }.map(u8::from).unwrap_or(0)
}

/// The layout the `actionqueue.*` knobs ask for at `ui_scale` with text of `text_px` (at UI scale; 0 = the
/// default size); 0 when `out` is unusable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_actionqueue_default_layout(ui_scale: f32, text_px: f32, out: *mut AqLayout) -> u8 {
    if out.is_null() || !out.is_aligned() {
        return 0;
    }
    unsafe { out.write(host::default_layout(ui_scale, text_px)) };
    1
}

/// Scroll by wheel notches (positive = toward later rows); 1 when the panel moved, so the caller keeps the wheel.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_actionqueue_wheel(notches: f32) -> u8 {
    u8::from(host::wheel(notches))
}

/// Turn `delta` pages; 1 when the page changed.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_actionqueue_page(delta: i32) -> u8 {
    u8::from(host::page_by(delta))
}

/// Turn the scripted preview on (`on` non-zero) or off. 0 when it was asked on and the game's tables gave no
/// rows to show (the preview stays off).
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_actionqueue_set_preview(on: u8) -> u8 {
    u8::from(host::set_preview(on != 0))
}

/// Lay out, animate and write up to `cap` rows and their text; returns the rows written.
/// `motion`: 1 = authored animation speed, smaller = faster, 0 = no motion.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_actionqueue_snapshot(
    layout: *const AqLayout,
    motion: f32,
    rows: *mut AqRow,
    cap: u32,
    strbuf: *mut u8,
    str_cap: u32,
    out_frame: *mut AqFrame,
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

/// Cancel one live row; returns the cancels sent (0 or 1).
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_actionqueue_cancel(id: u32) -> u32 {
    host::cancel(id)
}

/// Cancel a row and every row queued after it (last first); returns the cancels sent.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_actionqueue_cancel_after(id: u32) -> u32 {
    host::cancel_after(id)
}

/// Cancel the whole queue (last first); returns the cancels sent.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_actionqueue_cancel_all() -> u32 {
    host::cancel_all()
}

/// Hover a row (0 = none).
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_actionqueue_hover(id: u32) {
    host::hover(id);
}

/// Squash a row as pressed (animation only).
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_actionqueue_press(id: u32) {
    host::press(id);
}

/// The row under a point relative to the panel anchor, or 0.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_actionqueue_hit_test(x: f32, y: f32) -> u32 {
    host::hit_test(x, y)
}

/// Tooltip detail of a row; 0 when the row is gone or `out` is unusable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_actionqueue_detail(id: u32, out: *mut AqDetail) -> u8 {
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

/// Forget every learned action duration.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_actionqueue_forget_learned() {
    host::forget_learned();
}

/// Drop cached names and icons.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_actionqueue_invalidate_text() {
    host::invalidate_text();
}

/// Self-check: back to the boot state.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_actionqueue_reset_for_test() {
    host::reset_for_test();
}

/// Self-check: feed one poll by hand (engine order, Current first) at `now_ms`; holds the frame poll off
/// until `cxrs_actionqueue_test_release`. 0 when `samples` is unusable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_actionqueue_test_inject(samples: *const AqSample, n: u32, now_ms: u64) -> u8 {
    let Some(s) = (unsafe { slice_ref(samples, n as usize) }) else {
        return 0;
    };
    host::test_inject(s, now_ms);
    1
}

/// Self-check: hand the poll back to the engine.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_actionqueue_test_release() {
    host::test_release();
}

/// Self-check: cache `len` UTF-8 bytes at `text` for namespace `ns` (1 action name, 2 action icon, 3 spell name, 4 spell icon, 5 target name) and `id`, so a snapshot carries
/// texts without an engine; 1 when stored, 0 for an unknown namespace or an unusable pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_actionqueue_test_text(ns: u32, id: u32, text: *const u8, len: u32) -> u8 {
    let Some(s) = (unsafe { slice_ref(text, len as usize) }) else {
        return 0;
    };
    u8::from(host::test_text(ns, id, s))
}

/// Self-check: preview `n_actions` actions.2da rows at `actions` and `n_spells` spell ids at `spells` (up to four
/// each) instead of the tables' rows, the script held at `now_ms` (from 0 at the first call) until the next call
/// or `cxrs_actionqueue_test_release`. 0 without an action or for an unusable pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_actionqueue_test_preview(
    actions: *const u16,
    n_actions: u32,
    spells: *const u32,
    n_spells: u32,
    now_ms: u64,
) -> u8 {
    let (Some(a), Some(s)) = (unsafe { slice_ref(actions, n_actions as usize) }, unsafe { slice_ref(spells, n_spells as usize) })
    else {
        return 0;
    };
    let mut p = AqDemoPicks::default();
    for (i, &k) in a.iter().take(p.actions.len()).enumerate() {
        p.actions[i] = k;
        p.n_actions += 1;
    }
    for (i, &k) in s.iter().take(p.spells.len()).enumerate() {
        p.spells[i] = k;
        p.n_spells += 1;
    }
    u8::from(host::test_preview_at(&p, now_ms))
}

/// The way both HUD panels grow until you pick one (`hud_panel::DEFAULT_DIRECTION`), as its `Direction` int.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_hud_default_direction() -> u32 {
    cx_core::services::hud_panel::DEFAULT_DIRECTION as u32
}

/// Where an unplaced HUD panel puts its anchor (`hud_panel::home_anchor`): `rows` is min x, min y, max x,
/// max y relative to the anchor, `avoid` x, y, w, h; the answer goes to `out_xy`. 0 when a pointer is unusable.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_hud_home_anchor(
    vw: f32, vh: f32, rows: *const [f32; 4], span_x: f32, direction: u32, pad: f32, head: f32, foot: f32, gap: f32,
    above: u8, avoid: *const [f32; 4], out_xy: *mut [f32; 2],
) -> u8 {
    if rows.is_null() || !rows.is_aligned() || avoid.is_null() || !avoid.is_aligned() || out_xy.is_null() || !out_xy.is_aligned() {
        return 0;
    }
    let (rows, avoid) = unsafe { (*rows, *avoid) };
    let dir = cx_core::services::hud_panel::Direction::from_u32(direction);
    let xy = cx_core::services::hud_panel::home_anchor(vw, vh, rows, span_x, dir, pad, head, foot, gap, above != 0, avoid);
    unsafe { out_xy.write(xy) };
    1
}

/// Where a HUD panel's body and its header go (`hud_panel::place_head`): the body's top goes to `out_y`; 1 when the
/// header hangs below it. `held` is the header's side during a drag (0 above, 1 below), anything else none.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_hud_place_head(
    body_y: f32, body_h: f32, head: f32, reach: f32, vh: f32, held: u8, out_y: *mut f32,
) -> u8 {
    let held = match held {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    };
    let (y, below) = cx_core::services::hud_panel::place_head(body_y, body_h, head, reach, vh, held);
    if !out_y.is_null() && out_y.is_aligned() {
        unsafe { out_y.write(y) };
    }
    u8::from(below)
}

/// The room a HUD panel's rows may fill (`hud_panel::panel_room`): `bars` holds `n_bars` quickbar rects
/// (x, y, w, h each: the bar, or each loose row; none when hidden); the answer (min x, min y, max x, max y from the anchor) goes to `out_room`. 0 when a pointer
/// is unusable.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_hud_panel_room(
    vw: f32, vh: f32, home: u8, ax: f32, ay: f32, pad: f32, head: f32, foot: f32, gap: f32, above: u8, bars: *const [f32; 4],
    n_bars: u32, span_x0: f32, span_x1: f32, out_room: *mut [f32; 4],
) -> u8 {
    if (n_bars > 0 && (bars.is_null() || !bars.is_aligned())) || out_room.is_null() || !out_room.is_aligned() {
        return 0;
    }
    // SAFETY: `bars` is non-null and aligned when `n_bars` > 0, and the caller hands `n_bars` initialized rects.
    let bars = if n_bars == 0 { &[][..] } else { unsafe { core::slice::from_raw_parts(bars, n_bars as usize) } };
    let room = cx_core::services::hud_panel::panel_room(vw, vh, home != 0, [ax, ay], [pad, head, foot], gap, above != 0, bars, [
        span_x0, span_x1,
    ]);
    unsafe { out_room.write(room) };
    1
}
