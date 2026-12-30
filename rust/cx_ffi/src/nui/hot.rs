//! Phase 13 Slice 2 FFI exports: hot NUI Nuklear vertical (`NuiService`, `NuiNuklear`,
//! `NuiColorHooks`, `NuiColorText`, `NuiScrollbars`, `NuiScrollbarHide`, `NuiHitTest`, `NuiImageSpot`).

use core::mem::size_of;

use cx_core::nui::color_text::{ColorPiece, MAX_PIECES};
use cx_core::nui::hit::{NK_WINDOW_NAME_BYTES, NuiHit, contains, resref_length};
use cx_core::nui::scrollbars::{GlideSlot, fits, glide_advance, grow_thumb, unpack_f32_pair};
use cx_host::engine::engine_gen::fns::NkFontTextWidthFn;
use cx_host::runtime::frame::FrameHost;
use cx_host::runtime::hooks::HookManager;
use cx_host::services::nui::color as nui_color;
use cx_host::services::nui::color::{NoticeCb as ColorNoticeCb};
use cx_host::services::nui::hit_test as nui_hit_test;
use cx_host::services::nui::hit_test::{HitSelfCheckSnapshot};
use cx_host::services::nui::scrollbars as nui_scrollbars;
use cx_host::services::nui::scrollbars::{NoticeCb as ScrollNoticeCb};
use cx_host::services::nui::widget as nui_widget;
use cx_host::services::nui::widget::{NoticeCb as WidgetNoticeCb, RowSave, WidgetBox};
use cx_host::services::nui::window_lock as nui_window_lock;
use cx_host::services::nui::window_place as nui_window_place;
use cx_host::services::nui::window_place::SnapRectsCb;
use cx_core::nui::window_place::PlaceRect;

use crate::host::services::{slice_or_empty, with_ffi_host_ctx};

#[inline]
unsafe fn opt_fn<T: Copy>(addr: usize) -> Option<T> {
    if addr == 0 || size_of::<T>() != size_of::<usize>() {
        None
    } else {
        let p = core::ptr::with_exposed_provenance::<()>(addr);
        Some(unsafe { core::mem::transmute_copy::<*const (), T>(&p) })
    }
}

// ---------------------------------------------------------------------------
// NuiService + NuiNuklear
// ---------------------------------------------------------------------------

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_widget_init(
    hooks: *mut HookManager,
    frames: *mut FrameHost,
    notice_cb: usize,
) -> u8 {
    let cb = unsafe { opt_fn::<WidgetNoticeCb>(notice_cb) };
    unsafe { with_ffi_host_ctx(hooks, frames, |ctx| nui_widget::init(ctx, cb)) }
        .map(u8::from)
        .unwrap_or(0)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_widget_activity(out_drawn: *mut i64, out_counting: *mut u8) {
    let (drawn, counting) = nui_widget::activity();
    if !out_drawn.is_null() {
        unsafe { *out_drawn = drawn };
    }
    if !out_counting.is_null() {
        unsafe { *out_counting = u8::from(counting) };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_widget_status(
    out_hooked: *mut u8,
    out_skipped: *mut i64,
    out_seen: *mut i64,
) {
    let (hooked, skipped, seen) = nui_widget::take_status();
    if !out_hooked.is_null() {
        unsafe { *out_hooked = u8::from(hooked) };
    }
    if !out_skipped.is_null() {
        unsafe { *out_skipped = skipped };
    }
    if !out_seen.is_null() {
        unsafe { *out_seen = seen };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_nuklear_try_box(
    self_ptr: isize,
    ctx: isize,
    out_box: *mut WidgetBox,
) -> u8 {
    if out_box.is_null() {
        return 0;
    }
    match unsafe { nui_widget::try_box(self_ptr, ctx) } {
        Some(b) => {
            unsafe { *out_box = b };
            1
        }
        None => {
            unsafe { *out_box = WidgetBox::default() };
            0
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_nuklear_start_row(panel: isize, out_save: *mut RowSave) {
    if !out_save.is_null() && panel != 0 {
        unsafe { *out_save = nui_widget::start_row(panel) };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_nuklear_end_row(panel: isize, save: *const RowSave) {
    if !save.is_null() && panel != 0 {
        unsafe { nui_widget::end_row(panel, &*save) };
    }
}

// ---------------------------------------------------------------------------
// NuiColorHooks + NuiColorText
// ---------------------------------------------------------------------------

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_color_init(
    hooks: *mut HookManager,
    frames: *mut FrameHost,
    notice_cb: usize,
) -> u8 {
    let cb = unsafe { opt_fn::<ColorNoticeCb>(notice_cb) };
    unsafe { with_ffi_host_ctx(hooks, frames, |ctx| nui_color::init(ctx, cb)) }
        .map(u8::from)
        .unwrap_or(0)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_nui_color_begin_block() {
    nui_color::begin_block();
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_nui_color_end_block() {
    nui_color::end_block();
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_nui_color_enter_edit() {
    nui_color::enter_edit();
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_nui_color_leave_edit() {
    nui_color::leave_edit();
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_nui_color_end_frame() {
    nui_color::end_frame();
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_nui_color_mark(from: u64, to: u64, edit: u8) {
    nui_color::mark(from, to, edit != 0);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_color_plan(
    utf8_ptr: *const u8,
    utf8_len: i32,
    fg: u32,
    user_data: isize,
    height: f32,
    width_cb: usize,
    into: *mut ColorPiece,
    into_cap: i32,
) -> i32 {
    if into.is_null() || into_cap <= 0 || utf8_len < 0 {
        return -1;
    }
    let utf8 = unsafe { slice_or_empty(utf8_ptr, utf8_len as usize) };
    let cap = (into_cap as usize).min(MAX_PIECES);
    let out = unsafe { core::slice::from_raw_parts_mut(into, cap) };
    let cb = unsafe { opt_fn::<NkFontTextWidthFn>(width_cb) };
    unsafe { nui_color::plan_direct(utf8, fg, user_data, height, cb, out) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_color_plan_at(
    at: u64,
    utf8_ptr: *const u8,
    utf8_len: i32,
    fg: u32,
    user_data: isize,
    height: f32,
    width_cb: usize,
    into: *mut ColorPiece,
    into_cap: i32,
) -> i32 {
    if into.is_null() || into_cap <= 0 || utf8_len < 0 {
        return -1;
    }
    let utf8 = unsafe { slice_or_empty(utf8_ptr, utf8_len as usize) };
    let cap = (into_cap as usize).min(MAX_PIECES);
    let out = unsafe { core::slice::from_raw_parts_mut(into, cap) };
    let cb = unsafe { opt_fn::<NkFontTextWidthFn>(width_cb) };
    unsafe { nui_color::plan_at_direct(at, utf8, fg, user_data, height, cb, out) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_color_width(
    utf8_ptr: *const u8,
    utf8_len: i32,
    user_data: isize,
    height: f32,
    width_cb: usize,
) -> f32 {
    if utf8_len < 0 {
        return 0.0;
    }
    let utf8 = unsafe { slice_or_empty(utf8_ptr, utf8_len as usize) };
    let cb = unsafe { opt_fn::<NkFontTextWidthFn>(width_cb) };
    unsafe { nui_color::width_direct(utf8, user_data, height, cb) }
}

// ---------------------------------------------------------------------------
// NuiScrollbars + NuiScrollbarHide
// ---------------------------------------------------------------------------

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_scrollbars_init(
    hooks: *mut HookManager,
    frames: *mut FrameHost,
    notice_cb: usize,
) -> u8 {
    let cb = unsafe { opt_fn::<ScrollNoticeCb>(notice_cb) };
    unsafe { with_ffi_host_ctx(hooks, frames, |ctx| nui_scrollbars::init_scrollbars(ctx, cb)) }
        .map(u8::from)
        .unwrap_or(0)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_scrollbar_hide_init(
    hooks: *mut HookManager,
    frames: *mut FrameHost,
    notice_cb: usize,
) -> u8 {
    let cb = unsafe { opt_fn::<ScrollNoticeCb>(notice_cb) };
    unsafe { with_ffi_host_ctx(hooks, frames, |ctx| nui_scrollbars::init_hide(ctx, cb)) }
        .map(u8::from)
        .unwrap_or(0)
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_nui_scroll_grow_thumb(
    thumb_knob: f32,
    s: *const f32,
    c: *mut f32,
    e0: *mut f32,
    e1: *mut f32,
    p: i32,
    l: i32,
    offset: f32,
    target: f32,
    range: f32,
    out_start: *mut f32,
    out_span: *mut f32,
    out_len: *mut f32,
) -> u8 {
    if s.is_null() || c.is_null() || e0.is_null() || e1.is_null() || !(0..=3).contains(&p) || !(0..=3).contains(&l) {
        return 0;
    }
    let s_arr: [f32; 4] = unsafe { [*s, *s.add(1), *s.add(2), *s.add(3)] };
    let mut c_arr: [f32; 4] = unsafe { [*c, *c.add(1), *c.add(2), *c.add(3)] };
    let mut e0_arr: [f32; 4] = unsafe { [*e0, *e0.add(1), *e0.add(2), *e0.add(3)] };
    let mut e1_arr: [f32; 4] = unsafe { [*e1, *e1.add(1), *e1.add(2), *e1.add(3)] };
    let res = grow_thumb(
        thumb_knob,
        &s_arr,
        &mut c_arr,
        &mut e0_arr,
        &mut e1_arr,
        p as usize,
        l as usize,
        offset,
        target,
        range,
    );
    unsafe {
        for i in 0..4 {
            *c.add(i) = c_arr[i];
            *e0.add(i) = e0_arr[i];
            *e1.add(i) = e1_arr[i];
        }
    }
    if let Some((start, span, len)) = res {
        if !out_start.is_null() {
            unsafe { *out_start = start };
        }
        if !out_span.is_null() {
            unsafe { *out_span = span };
        }
        if !out_len.is_null() {
            unsafe { *out_len = len };
        }
        1
    } else {
        if !out_start.is_null() {
            unsafe { *out_start = 0.0 };
        }
        if !out_span.is_null() {
            unsafe { *out_span = 0.0 };
        }
        if !out_len.is_null() {
            unsafe { *out_len = 0.0 };
        }
        0
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_scroll_glide_step(
    cur: *mut f32,
    dest: *mut f32,
    live: *mut u8,
    dt_secs: f32,
    range: f32,
) -> f32 {
    if cur.is_null() || dest.is_null() || live.is_null() {
        return 0.0;
    }
    let dt_ns = (dt_secs.clamp(0.0, 0.1) as f64 * 1e9) as u64;
    let mut g = GlideSlot {
        x: 0.0,
        y: 0.0,
        w: 0.0,
        h: 0.0,
        cur: unsafe { *cur },
        dest: unsafe { *dest },
        axis: 0,
        seen_ns: 0,
        live: unsafe { *live } != 0,
    };
    let r = glide_advance(&mut g, range, dt_ns);
    unsafe {
        *cur = g.cur;
        *dest = g.dest;
        *live = u8::from(g.live);
    }
    r
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_nui_scroll_fits(axis: i32, w: f32, h: f32, target: f32) -> u8 {
    u8::from(fits(axis, w, h, target))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_scroll_unpack_pair(d: f64, lo: *mut f32, hi: *mut f32) {
    let (a, b) = unpack_f32_pair(d);
    if !lo.is_null() {
        unsafe { *lo = a };
    }
    if !hi.is_null() {
        unsafe { *hi = b };
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_nui_set_motion(mode: u8) {
    nui_scrollbars::set_motion_mode(mode);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_scroll_mark_cmd_buf(output: isize) -> u64 {
    if output == 0 {
        0
    } else {
        unsafe { nui_scrollbars::mark_cmd_buf(output) }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_scroll_scale_cmd_buf(output: isize, from: u64, alpha: f32) {
    if output != 0 {
        unsafe { nui_scrollbars::scale_cmd_buf(output, from, alpha) };
    }
}

// ---------------------------------------------------------------------------
// NuiHitTest + NuiImageSpot
// ---------------------------------------------------------------------------

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_hit_init(hooks: *mut HookManager, frames: *mut FrameHost) -> u8 {
    unsafe { with_ffi_host_ctx(hooks, frames, |ctx| nui_hit_test::init(ctx)) }
        .map(u8::from)
        .unwrap_or(0)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_nui_hit_armed() -> u8 {
    u8::from(nui_hit_test::armed())
}

// ---------------------------------------------------------------------------
// NuiWindowPlace
// ---------------------------------------------------------------------------

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_place_init(
    hooks: *mut HookManager,
    frames: *mut FrameHost,
    rects_cb: usize,
) -> u8 {
    let cb = unsafe { opt_fn::<SnapRectsCb>(rects_cb) };
    unsafe { with_ffi_host_ctx(hooks, frames, |ctx| nui_window_place::init(ctx, cb)) }
        .map(u8::from)
        .unwrap_or(0)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_nui_place_placing() -> u8 {
    u8::from(nui_window_place::placing())
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_place_rects(out: *mut PlaceRect, cap: usize) -> usize {
    unsafe { nui_window_place::window_rects(out, cap) }
}

// ---------------------------------------------------------------------------
// NuiWindowLock
// ---------------------------------------------------------------------------

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_lock_init(hooks: *mut HookManager, frames: *mut FrameHost) -> u8 {
    unsafe { with_ffi_host_ctx(hooks, frames, |ctx| nui_window_lock::init(ctx)) }
        .map(u8::from)
        .unwrap_or(0)
}

/// Takes the locked windows from the text of `nui.lockedwindows`.
///
/// # Safety
/// `text` is readable for `len` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_lock_load(text: *const u8, len: usize) {
    nui_window_lock::load(unsafe { slice_or_empty(text, len) });
}

/// Locks or unlocks one window by its id and copies the setting's new text to `dst`: the length of that text, which
/// was not copied when it is over `cap`.
///
/// # Safety
/// `id` is readable for `id_len` bytes and `dst` writable for `cap`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_lock_toggle(id: *const u8, id_len: usize, dst: *mut u8, cap: usize) -> usize {
    let text = nui_window_lock::toggle(unsafe { slice_or_empty(id, id_len) });
    if !dst.is_null() && text.len() <= cap {
        unsafe { core::ptr::copy_nonoverlapping(text.as_ptr(), dst, text.len()) };
    }
    text.len()
}

/// The server window whose title bar is under the pointer: its id's length, copied to `dst`, and whether it is
/// locked. 0 for none.
///
/// # Safety
/// `dst` is writable for `cap` bytes and `out_locked` for one.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_lock_title_at_pointer(dst: *mut u8, cap: usize, out_locked: *mut u8) -> usize {
    if dst.is_null() || out_locked.is_null() {
        return 0;
    }
    let Some((id, locked)) = (unsafe { nui_window_lock::title_at_pointer(cx_host::platform::sdl::nuklear_ctx()) }) else {
        return 0;
    };
    let src = id.as_bytes();
    if src.len() > cap {
        return 0;
    }
    unsafe {
        core::ptr::copy_nonoverlapping(src.as_ptr(), dst, src.len());
        *out_locked = u8::from(locked);
    }
    src.len()
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_hit_try_get(out_hit: *mut NuiHit) -> u8 {
    if out_hit.is_null() {
        return 0;
    }
    match nui_hit_test::try_get() {
        Some(h) => {
            unsafe { *out_hit = h };
            1
        }
        None => {
            unsafe { *out_hit = NuiHit::zeroed() };
            0
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_hit_try_get_current(out_hit: *mut NuiHit) -> u8 {
    if out_hit.is_null() {
        return 0;
    }
    match unsafe { nui_hit_test::try_get_current() } {
        Some(h) => {
            unsafe { *out_hit = h };
            1
        }
        None => {
            unsafe { *out_hit = NuiHit::zeroed() };
            0
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_nui_hit_watch_top_window() {
    nui_hit_test::watch_top_window();
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_nui_hit_stop_watching() {
    nui_hit_test::stop_watching();
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_nui_hit_take_window_gone() -> u8 {
    u8::from(nui_hit_test::take_window_gone())
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_nui_hit_follow_pointer(on: u8) {
    nui_hit_test::follow_pointer(on != 0);
}

/// The id of the server window under the pointer, copied to `dst`: its length, 0 over none, -1 while it is not known.
///
/// # Safety
/// `dst` is writable for `cap` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_hit_pointed_window(dst: *mut u8, cap: usize) -> i32 {
    let Some(id) = nui_hit_test::pointed_window() else {
        return -1;
    };
    let src = id.as_bytes();
    if dst.is_null() || src.is_empty() || src.len() > cap {
        return 0;
    }
    unsafe { core::ptr::copy_nonoverlapping(src.as_ptr(), dst, src.len()) };
    src.len() as i32
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_nui_hit_contains(x: f32, y: f32, w: f32, h: f32, px: f32, py: f32) -> u8 {
    u8::from(contains(x, y, w, h, px, py))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_hit_resref_length(ptr: *const u8, len: i32) -> i32 {
    if len <= 0 || ptr.is_null() {
        return 0;
    }
    let slice = unsafe { slice_or_empty(ptr, len as usize) };
    resref_length(slice) as i32
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_hit_over_current(ctx: isize) -> u8 {
    u8::from(unsafe { nui_hit_test::over_current(ctx) })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_hit_inside(ctx: isize, b: *const WidgetBox) -> u8 {
    if b.is_null() {
        return 0;
    }
    u8::from(unsafe { nui_hit_test::inside(ctx, &*b) })
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_nui_hit_begin() {
    nui_hit_test::begin();
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_hit_record(element: isize, b: *const WidgetBox) {
    if !b.is_null() {
        unsafe { nui_hit_test::record(element, &*b) };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_hit_covered_above(ctx: isize, mx: f32, my: f32) -> u8 {
    u8::from(unsafe { nui_hit_test::covered_above(ctx, mx, my) })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_hit_resolve_id(
    window: isize,
    element: isize,
    dst: *mut u8,
    dst_cap: i32,
) -> i32 {
    if dst.is_null() || dst_cap < 0 {
        return 0;
    }
    let slice = unsafe { core::slice::from_raw_parts_mut(dst, dst_cap as usize) };
    unsafe { nui_hit_test::resolve_id(window, element, slice, cfg!(target_os = "windows")) }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_nui_hit_publish() {
    nui_hit_test::publish();
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_hit_track_window() {
    unsafe { nui_hit_test::track_window() };
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_hit_sc_begin(
    window_map: isize,
    array_index: *mut i32,
    ctx_slot: *mut isize,
) -> *mut HitSelfCheckSnapshot {
    unsafe { nui_hit_test::begin_selfcheck(window_map, array_index, ctx_slot) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_hit_sc_end(snap: *mut HitSelfCheckSnapshot) {
    unsafe { nui_hit_test::end_selfcheck(snap) };
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_hit_sc_watch_state(
    out_watching: *mut u8,
    out_name: *mut u8,
    out_cap: i32,
) {
    let (watching, name) = nui_hit_test::selfcheck_watch_state();
    if !out_watching.is_null() {
        unsafe { *out_watching = u8::from(watching) };
    }
    if !out_name.is_null() && out_cap > 0 {
        let n = (out_cap as usize).min(NK_WINDOW_NAME_BYTES);
        unsafe { core::ptr::copy_nonoverlapping(name.as_ptr(), out_name, n) };
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_nui_spot_watch(slot_idx: i32, tex: u32) {
    if slot_idx >= 0 {
        nui_hit_test::spot_watch(slot_idx as usize, tex);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_nui_spot_pointer_on(slot_idx: i32) -> u8 {
    if slot_idx < 0 {
        0
    } else {
        u8::from(nui_hit_test::spot_pointer_on(slot_idx as usize))
    }
}

/// Where the slot's watched texture was drawn last frame, as four floats in `out`; 0 when it was not.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_spot_rect(slot_idx: i32, out: *mut [f32; 4]) -> u8 {
    match usize::try_from(slot_idx).ok().and_then(nui_hit_test::spot_rect) {
        Some(at) if !out.is_null() => {
            unsafe { *out = at };
            1
        }
        _ => 0,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_hydration_rects(
    out_rects: *mut cx_core::nui::hydration::LoadingRect,
    cap: usize,
) -> usize {
    unsafe { cx_host::services::nui::hydration::loading_rects(out_rects, cap) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_hydration_plan(
    rect: *const cx_core::nui::hydration::LoadingRect,
    scale: f32,
    animate: u8,
    out_fills: *mut cx_core::nui::hydration::OverlayFill,
    cap: usize,
) -> usize {
    if rect.is_null() || out_fills.is_null() || cap == 0 {
        return 0;
    }
    let r = unsafe { &*rect };
    let out = unsafe { core::slice::from_raw_parts_mut(out_fills, cap) };
    cx_core::nui::hydration::plan_loading_overlay(r, scale, animate != 0, out)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_hydration_status(
    out_active: *mut usize,
    out_held: *mut u64,
    out_overlay: *mut u64,
) {
    let (active, held, overlay) = cx_host::services::nui::hydration::status();
    if !out_active.is_null() {
        unsafe { *out_active = active };
    }
    if !out_held.is_null() {
        unsafe { *out_held = held };
    }
    if !out_overlay.is_null() {
        unsafe { *out_overlay = overlay };
    }
}

// ---------------------------------------------------------------------------
// Miri-clean unit tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use core::mem::offset_of;
    use cx_core::nui::color_text::{ColorTextState, MAX_STRETCHES, plan, plan_at, width};
    use cx_core::nui::scrollbars::{FADE_SLOTS, FadeSlot, fade_advance};
    use cx_host::services::nui::scrollbars::{CmdScaleOffsets, scale_cmd_buf_with_offsets};

    unsafe extern "C" fn ten_per_byte(
        _ud: isize,
        _h: f32,
        _text: *mut u8,
        len: i32,
    ) -> f32 {
        (len as f32) * 10.0
    }

    #[test]
    fn nui_abi_layouts_match_csharp() {
        assert_eq!(size_of::<NuiHit>(), 208);
        assert_eq!(offset_of!(NuiHit, window), 0);
        assert_eq!(offset_of!(NuiHit, element), 8);
        assert_eq!(offset_of!(NuiHit, row), 16);
        assert_eq!(offset_of!(NuiHit, x), 20);
        assert_eq!(offset_of!(NuiHit, y), 24);
        assert_eq!(offset_of!(NuiHit, w), 28);
        assert_eq!(offset_of!(NuiHit, h), 32);
        assert_eq!(offset_of!(NuiHit, token_len), 36);
        assert_eq!(offset_of!(NuiHit, image_len), 40);
        assert_eq!(offset_of!(NuiHit, token_bytes), 44);
        assert_eq!(offset_of!(NuiHit, image_bytes), 108);
        assert_eq!(size_of::<ColorPiece>(), 16);
        assert_eq!(offset_of!(ColorPiece, start), 0);
        assert_eq!(offset_of!(ColorPiece, length), 4);
        assert_eq!(offset_of!(ColorPiece, x), 8);
        assert_eq!(offset_of!(ColorPiece, color), 12);
        assert_eq!(size_of::<cx_core::nui::hydration::LoadingRect>(), 20);
        assert_eq!(offset_of!(cx_core::nui::hydration::LoadingRect, x), 0);
        assert_eq!(offset_of!(cx_core::nui::hydration::LoadingRect, y), 4);
        assert_eq!(offset_of!(cx_core::nui::hydration::LoadingRect, w), 8);
        assert_eq!(offset_of!(cx_core::nui::hydration::LoadingRect, h), 12);
        assert_eq!(offset_of!(cx_core::nui::hydration::LoadingRect, elapsed_ms), 16);
        assert_eq!(size_of::<cx_core::nui::hydration::OverlayFill>(), 20);
        assert_eq!(offset_of!(cx_core::nui::hydration::OverlayFill, x0), 0);
        assert_eq!(offset_of!(cx_core::nui::hydration::OverlayFill, y0), 4);
        assert_eq!(offset_of!(cx_core::nui::hydration::OverlayFill, x1), 8);
        assert_eq!(offset_of!(cx_core::nui::hydration::OverlayFill, y1), 12);
        assert_eq!(offset_of!(cx_core::nui::hydration::OverlayFill, alpha), 16);
    }

    #[test]
    fn nui_color_tokens_nesting_cut_and_stretches() {
        let mut st = ColorTextState::new();
        let mut pieces = [ColorPiece::default(); MAX_PIECES];
        let measure = |r: &[u8]| (r.len() as f32) * 10.0;
        let cp = |b: u8| b as i32;

        // 17-deep nested opens (cap 16 -> 17th keeps 16th color 0xFF101010).
        let mut deep = alloc::vec::Vec::new();
        for k in 1u8..=17 {
            deep.extend_from_slice(b"<c");
            deep.push(k);
            deep.push(k);
            deep.push(k);
            deep.extend_from_slice(b">x");
        }
        let n = plan(&mut st, true, &deep, 0xFFC8C8C8, measure, cp, &mut pieces);
        assert_eq!(n, 17);
        assert_eq!(pieces[16].color, 0xFF101010);

        // 70 runs saturate 64 pieces; final piece stretches to end of text.
        let mut many = alloc::vec::Vec::new();
        for _ in 0..70 {
            many.extend_from_slice(b"<c\x01\x01\x01>y</c>");
        }
        let n = plan(&mut st, true, &many, 0xFFC8C8C8, measure, cp, &mut pieces);
        assert_eq!(n, 64);
        assert_eq!(
            pieces[63].start as usize + pieces[63].length as usize,
            many.len()
        );

        // Cut tokens and zero bytes.
        assert_eq!(width(&mut st, true, b"The <c\x01\x02", measure, cp), 40.0);
        assert_eq!(width(&mut st, true, b"The red</", measure, cp), 70.0);
        assert_eq!(plan(&mut st, true, b"<c\0ab>z", 0xFFC8C8C8, measure, cp, &mut pieces), -1);

        // Stretches: edit skip + text block cross-line + frame full cutoff.
        st.end_frame();
        st.mark(100, 200, true);
        st.mark(300, 400, false);
        st.mark(350, 450, true); // overlapping refused
        let red = b"<c\x7e\x01\x01>Hi";
        assert_eq!(plan_at(&mut st, true, 150, red, 0xFFC8C8C8, measure, cp, &mut pieces), -1);
        assert_eq!(plan_at(&mut st, true, 420, red, 0xFFC8C8C8, measure, cp, &mut pieces), 1);
        assert_eq!(plan_at(&mut st, true, 310, red, 0xFFC8C8C8, measure, cp, &mut pieces), 1);
        assert_eq!(plan_at(&mut st, true, 350, b"more", 0xFFC8C8C8, measure, cp, &mut pieces), 1);
        assert_eq!(pieces[0].color, 0xFF01017E);

        st.end_frame();
        for k in 0..=(MAX_STRETCHES as u64) {
            st.mark(k * 10, k * 10 + 5, false);
        }
        assert!(st.full);
        assert_eq!(
            plan_at(&mut st, true, 10235, red, 0xFFC8C8C8, measure, cp, &mut pieces),
            -1
        );
        assert_eq!(
            plan_at(&mut st, true, 10225, red, 0xFFC8C8C8, measure, cp, &mut pieces),
            1
        );

        // Check TenPerByte FFI bridge roundtrip.
        unsafe {
            cxrs_nui_color_end_frame();
            let sample = b"<c\x01\x02\x03>ok";
            let got = cxrs_nui_color_plan(
                sample.as_ptr(),
                sample.len() as i32,
                0xFFC8C8C8,
                0,
                12.0,
                ten_per_byte as *const () as usize,
                pieces.as_mut_ptr(),
                MAX_PIECES as i32,
            );
            assert_eq!(got, 1);
            assert_eq!(pieces[0].color, 0xFF030201);
        }
    }

    #[test]
    fn nui_scrollbars_glide_fade_and_buffer_realloc() {
        assert!(fits(0, 8.0, 100.0, 100.0));
        assert!(!fits(0, 8.0, 100.0, 100.5));
        assert!(fits(1, 4.0, 8.0, 16.0));
        assert!(!fits(1, 100.0, 8.0, 101.0));

        let bits = (12.5f32.to_bits() as u64) | (((-3.0f32).to_bits() as u64) << 32);
        let (lo, hi) = unpack_f32_pair(f64::from_bits(bits));
        assert_eq!((lo, hi), (12.5, -3.0));

        let s = [0.0f32, 10.0, 12.0, 100.0];
        let target = 1000.0f32;
        let range = target - s[3];
        let mut c = [2.0, s[1] + 2.0, 8.0, s[3] * s[3] / target - 4.0];
        let mut e0 = [0.0; 4];
        let mut e1 = [0.0; 4];
        let g = grow_thumb(2.0, &s, &mut c, &mut e0, &mut e1, 1, 3, 0.0, target, range);
        assert_eq!(g, Some((12.0, 80.0, 16.0)));
        assert_eq!(e0[3], 2.0);
        assert_eq!(e1[1], 28.0);
        assert_eq!(e1[3], 82.0);

        let mut glide = GlideSlot {
            x: 0.0,
            y: 10.0,
            w: 12.0,
            h: 100.0,
            cur: 0.0,
            dest: 300.0,
            axis: 0,
            seen_ns: 0,
            live: true,
        };
        let mut ns = 0u64;
        let mut last = 0.0;
        for _ in 0..200 {
            if !glide.live {
                break;
            }
            ns += 16_666_667;
            last = glide_advance(&mut glide, range, ns);
        }
        assert!(!glide.live);
        assert_eq!(last, 300.0);

        // Fade linear approach
        let mut fades = [FadeSlot::default(); FADE_SLOTS];
        assert_eq!(fade_advance(&mut fades[0], false, 1_000_000_000), 0.0);
        assert!(fade_advance(&mut fades[0], true, 1_060_000_000) > 0.45);
        assert_eq!(fade_advance(&mut fades[0], true, 1_200_000_000), 1.0);

        // Dynamic buffer realloc during scale_cmd_buf_with_offsets
        #[repr(align(8))]
        struct Aligned<const N: usize>([u8; N]);

        let mut mem_a = Aligned([0u8; 512]);
        let mut buf_a = Aligned([0u8; 0x78]);
        let mut cb_a = Aligned([0u8; 0x40]);
        let mem = &mut mem_a.0;
        let buf = &mut buf_a.0;
        let cb = &mut cb_a.0;
        let offs = CmdScaleOffsets {
            cb_base: 0,
            cb_end: 0x08,
            buf_mem: 0x10,
            buf_alloc: 0x20,
            cmd_type: 0x00,
            cmd_next: 0x08,
            rect_filled_color: 0x1a,
            rect_multi_left: 0x20,
            text_bg: 0x18,
            image_color: 0x30,
        };
        let write_cmd = |m: &mut [u8], off: usize, ty: i32, next: u64, color: u32, at: usize| {
            m[off..off + 4].copy_from_slice(&ty.to_le_bytes());
            m[off + 8..off + 16].copy_from_slice(&next.to_le_bytes());
            if at != 0 {
                m[off + at..off + at + 4].copy_from_slice(&color.to_le_bytes());
            }
        };
        write_cmd(mem, 0x00, 5, 0x20, 0xff102030, 0x1a);
        write_cmd(mem, 0x20, 5, 0x40, 0xff102030, 0x1a);
        write_cmd(mem, 0x40, 17, 0x78, 0x80ffffff, 0x30);
        write_cmd(mem, 0x78, 16, 0xb8, 0xffffffff, 0x18);
        mem[0x78 + 0x1c..0x78 + 0x20].copy_from_slice(&0xff00ff00u32.to_le_bytes());

        unsafe {
            let mem_ptr = mem.as_mut_ptr() as isize;
            let buf_ptr = buf.as_mut_ptr() as isize;
            let cb_ptr = cb.as_mut_ptr() as isize;
            *(cb_ptr as *mut isize) = buf_ptr;
            *((cb_ptr + offs.cb_end) as *mut u64) = 0xb8;
            *((buf_ptr + offs.buf_mem) as *mut isize) = mem_ptr;
            scale_cmd_buf_with_offsets(cb_ptr, 0x20, 0.5, &offs);
            assert_eq!(mem[0x1a + 3], 0xff);
            assert_eq!(mem[0x20 + 0x1a + 3], 0x80);
            assert_eq!(mem[0x20 + 0x1a], 0x30);
            assert_eq!(mem[0x40 + 0x30 + 3], 0x40);
            assert_eq!(mem[0x78 + 0x18 + 3], 0x80);
            assert_eq!(mem[0x78 + 0x1c + 3], 0x80);

            let mut moved_a = Aligned(*mem);
            let moved_ptr = moved_a.0.as_mut_ptr() as isize;
            *((buf_ptr + offs.buf_mem) as *mut isize) = moved_ptr;
            scale_cmd_buf_with_offsets(cb_ptr, 0x40, 0.0, &offs);
            assert_eq!(moved_a.0[0x40 + 0x30 + 3], 0x00);
            assert_eq!(mem[0x40 + 0x30 + 3], 0x40);
        }
    }

    #[test]
    fn nui_hit_gcc_and_msvc_id_list_shapes() {
        // Synthetic IdNode: [next: isize @0] [element: isize @8] [key: std::string(32) @16]
        const IDS_HEAD_OFF: isize = 0x10;
        const NODE_ELEM_OFF: isize = 0x08;
        const NODE_KEY_OFF: isize = 0x10;

        #[repr(align(8))]
        struct Aligned<const N: usize>([u8; N]);

        for is_win in [false, true] {
            let mut win_buf = Aligned([0u8; 0x40]);
            let mut node_a = Aligned([0u8; 64]);
            let mut node_b = Aligned([0u8; 64]);
            let mut sentinel = Aligned([0u8; 16]);

            let fill_node = |node: &mut [u8], next: isize, elem: isize, key: &[u8]| unsafe {
                let p = node.as_mut_ptr() as isize;
                *(p as *mut isize) = next;
                *((p + NODE_ELEM_OFF) as *mut isize) = elem;
                let k = p + NODE_KEY_OFF;
                if is_win {
                    core::ptr::copy_nonoverlapping(key.as_ptr(), k as *mut u8, key.len());
                    *((k + 0x10) as *mut u64) = key.len() as u64;
                    *((k + 0x18) as *mut u64) = 15;
                } else {
                    let sso = (k + 0x10) as *mut u8;
                    core::ptr::copy_nonoverlapping(key.as_ptr(), sso, key.len());
                    *(k as *mut *const u8) = sso;
                    *((k + 0x08) as *mut u64) = key.len() as u64;
                }
            };

            let b_ptr = node_b.0.as_mut_ptr() as isize;
            let s_ptr = sentinel.0.as_mut_ptr() as isize;
            fill_node(
                &mut node_b.0,
                if is_win { s_ptr } else { 0 },
                0x2222,
                b"x",
            );
            fill_node(&mut node_a.0, b_ptr, 0x1111, b"slot_head");
            let a_ptr = node_a.0.as_mut_ptr() as isize;

            unsafe {
                let w_ptr = win_buf.0.as_mut_ptr() as isize;
                *(s_ptr as *mut isize) = a_ptr;
                *((w_ptr + IDS_HEAD_OFF) as *mut isize) = if is_win { s_ptr } else { a_ptr };

                let mut dst = [0u8; 64];
                assert_eq!(
                    nui_hit_test::resolve_id_at(
                        w_ptr,
                        0x1111,
                        &mut dst,
                        is_win,
                        IDS_HEAD_OFF,
                        NODE_KEY_OFF,
                        NODE_ELEM_OFF,
                    ),
                    9
                );
                assert_eq!(&dst[..9], b"slot_head");
                assert_eq!(
                    nui_hit_test::resolve_id_at(
                        w_ptr,
                        0x2222,
                        &mut dst,
                        is_win,
                        IDS_HEAD_OFF,
                        NODE_KEY_OFF,
                        NODE_ELEM_OFF,
                    ),
                    1
                );
                assert_eq!(dst[0], b'x');
                assert_eq!(
                    nui_hit_test::resolve_id_at(
                        w_ptr,
                        0x3333,
                        &mut dst,
                        is_win,
                        IDS_HEAD_OFF,
                        NODE_KEY_OFF,
                        NODE_ELEM_OFF,
                    ),
                    0
                );
                let mut tiny = [0u8; 4];
                assert_eq!(
                    nui_hit_test::resolve_id_at(
                        w_ptr,
                        0x1111,
                        &mut tiny,
                        is_win,
                        IDS_HEAD_OFF,
                        NODE_KEY_OFF,
                        NODE_ELEM_OFF,
                    ),
                    -1
                );
            }
        }
    }
}
