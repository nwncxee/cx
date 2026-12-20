//! Phase 14 Track 4 FFI exports: `Radial/`, `Quickbar/`, `NuiItems/`, and `Cards/`.

use core::mem::size_of;

use cx_core::services::cards::{
    CardPlaceStyle, CardSize, card_capability_live, faces_within_limit, hash_bytes,
    late_file_ready, looks_within_limit, needs_view_rebuild, place_cards,
};
use cx_core::nui::items::{
    DragStateMachine, SkinFontInfo, drag_live, layout_unit_valid, open_point, parse_skin_font,
    row_height_valid, row_limit_ok, try_parse_colour,
};
use cx_core::services::quickbar::{
    QuickbarLayoutState, aligned_gui_x, bind_banner_pos, button_index_from_offset, button_of,
    can_press, dual_slot_bands, effective_scale, loose_bar_set, loose_default_pos, loose_hit_bar,
    loose_order_raise, loose_overlaps_rect, loose_slot_at, movable_slot_type, resolve_drop_slot,
    screen_rect, set_of_strip, snapshot_slot_type, suppresses_spell_background,
    unpack_cast_spell_param,
};
use cx_core::services::radial::{
    IconFrame, armor_should_fallback, compose_positions, content_frac, fit_frame, fit_size,
    from_extent, menu_px, name_key_action, params_match, pin_row_valid, radial_hotkey_digit,
    radial_hotkey_row, radial_row_hotkey_digit, read_order, scan_plt, scan_raster,
    shift_at_after_add, shift_at_after_move, shift_at_after_remove, snap_to_cells, union_frames,
};
use cx_host::runtime::frame::FrameHost;
use cx_host::runtime::hooks::HookManager;
use cx_host::services::hud::quickbar::{
    self as host_quickbar, QuickbarCatchTipCb, QuickbarHitCb, QuickbarScaleCb, QuickbarSwapResult,
};
use cx_host::services::hud::radial::{self as host_radial, RadialAreaEdgeCb, RadialOpenCb};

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
// Radial
// ---------------------------------------------------------------------------

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_radial_init(
    hooks: *mut HookManager,
    frames: *mut FrameHost,
    on_open_cb: usize,
    on_area_edge_cb: usize,
) -> u8 {
    let open_cb = unsafe { opt_fn::<RadialOpenCb>(on_open_cb) };
    let area_cb = unsafe { opt_fn::<RadialAreaEdgeCb>(on_area_edge_cb) };
    unsafe { with_ffi_host_ctx(hooks, frames, |ctx| host_radial::init(ctx, open_cb, area_cb)) }
        .unwrap_or(0)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_radial_set_open_at(has: u8, x: i32, y: i32, fallback_vp_h: i32) {
    host_radial::set_open_at(has != 0, x, y, fallback_vp_h);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_radial_get_open_at(out_x: *mut i32, out_y: *mut i32) -> u8 {
    let (has, x, y) = host_radial::open_at();
    if !out_x.is_null() {
        unsafe { *out_x = x };
    }
    if !out_y.is_null() {
        unsafe { *out_y = y };
    }
    u8::from(has)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_radial_set_in_invoke(v: u8) {
    host_radial::set_in_invoke(v != 0);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_radial_set_vanilla(v: u8) {
    host_radial::set_vanilla(v != 0);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_radial_gui_viewport(out_w: *mut i32, out_h: *mut i32) {
    let (w, h) = unsafe { host_radial::gui_viewport() };
    if !out_w.is_null() {
        unsafe { *out_w = w };
    }
    if !out_h.is_null() {
        unsafe { *out_h = h };
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_radial_fit_size(
    line_h: f32,
    vp_w: i32,
    vp_h: i32,
    metrics_scale: f32,
    max_visible: i32,
) -> f32 {
    fit_size(line_h, vp_w, vp_h, metrics_scale, max_visible)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_radial_menu_px(base_px: f32, size: f32, min_px: f32, max_px: f32) -> f32 {
    menu_px(base_px, size, min_px, max_px)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_radial_name_key(
    key: u32,
    mods: i32,
    cur_len: i32,
    out_ch: *mut u8,
) -> u8 {
    let len = if cur_len < 0 { 0 } else { cur_len as usize };
    let (act, ch) = name_key_action(key, mods, len);
    if !out_ch.is_null() {
        unsafe { *out_ch = ch };
    }
    act
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_radial_hotkey_digit(sdl_key: u32, mods: i32, mode: u8) -> i32 {
    radial_hotkey_digit(sdl_key, mods, mode)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_radial_hotkey_row(digit: i32, lead: i32, items_len: i32) -> i32 {
    radial_hotkey_row(digit, lead, items_len)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_radial_row_hotkey_digit(row: i32, lead: i32) -> i32 {
    radial_row_hotkey_digit(row, lead)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_radial_params_match(pin_param: i64, slot_param: i64) -> u8 {
    u8::from(params_match(pin_param, slot_param))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_radial_pin_row_valid(
    has_folder: u8,
    has_in: u8,
    has_fn: u8,
    is_self: u8,
    hidden: u8,
    path_len: i32,
) -> u8 {
    if path_len < 0 {
        return 0;
    }
    u8::from(pin_row_valid(
        has_folder != 0,
        has_in != 0,
        has_fn != 0,
        is_self != 0,
        hidden != 0,
        path_len as usize,
    ))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_radial_shift_at_add(cur_at: i32, insert_at: i32) -> i32 {
    if cur_at == i32::MAX {
        cur_at
    } else {
        shift_at_after_add(cur_at, insert_at)
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_radial_shift_at_remove(cur_at: i32, removed_at: i32) -> i32 {
    if cur_at == i32::MIN {
        cur_at
    } else {
        shift_at_after_remove(cur_at, removed_at)
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_radial_shift_at_move(cur_at: i32, from: i32, to: i32) -> i32 {
    if cur_at == i32::MIN || cur_at == i32::MAX {
        cur_at
    } else {
        shift_at_after_move(cur_at, from, to)
    }
}

#[inline]
fn ranges_overlap(a_start: usize, a_bytes: usize, b_start: usize, b_bytes: usize) -> bool {
    if a_bytes == 0 || b_bytes == 0 {
        return false;
    }
    let Some(a_end) = a_start.checked_add(a_bytes) else {
        return true;
    };
    let Some(b_end) = b_start.checked_add(b_bytes) else {
        return true;
    };
    a_start < b_end && b_start < a_end
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_radial_compose_positions(
    flow_count: i32,
    fixed_at: *const i32,
    count: i32,
    out_at: *mut i32,
) -> i32 {
    if flow_count < 0 || count < 0 {
        return 0;
    }
    if count == 0 || fixed_at.is_null() || out_at.is_null() {
        return flow_count;
    }
    let fc = flow_count as usize;
    let m = count as usize;
    if !fixed_at.is_aligned()
        || !out_at.is_aligned()
        || m > (isize::MAX as usize) / size_of::<i32>()
        || !fc.checked_add(m).is_some_and(|n| n <= i32::MAX as usize)
    {
        return 0;
    }
    let bytes = m * size_of::<i32>();
    if ranges_overlap(fixed_at.addr(), bytes, out_at.addr(), bytes) {
        return 0;
    }
    let src = unsafe { core::slice::from_raw_parts(fixed_at, m) };
    let dst = unsafe { core::slice::from_raw_parts_mut(out_at, m) };
    compose_positions(fc, src, dst) as i32
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_radial_icon_from_extent(
    w: i32,
    h: i32,
    right: i32,
    low: i32,
    out: *mut IconFrame,
) {
    if out.is_null() {
        return;
    }
    let frame = if w <= 0 || h <= 0 || w > 16_384 || h > 16_384 || right <= 0 || right > w || low < 0 || low >= h {
        IconFrame::default()
    } else {
        from_extent(w, h, right, low)
    };
    unsafe { core::ptr::write_unaligned(out, frame) };
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_radial_icon_scan_raster(
    px: *const u8,
    len: i32,
    w: i32,
    h: i32,
    bpp: i32,
    out: *mut IconFrame,
) {
    if out.is_null() {
        return;
    }
    let frame = if len <= 0 || px.is_null() {
        IconFrame::default()
    } else {
        let slice = unsafe { slice_or_empty(px, len as usize) };
        scan_raster(slice, w, h, bpp)
    };
    unsafe { core::ptr::write_unaligned(out, frame) };
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_radial_icon_scan_plt(
    pairs: *const u8,
    len: i32,
    w: i32,
    h: i32,
    out: *mut IconFrame,
) {
    if out.is_null() {
        return;
    }
    let frame = if len <= 0 || pairs.is_null() {
        IconFrame::default()
    } else {
        let slice = unsafe { slice_or_empty(pairs, len as usize) };
        scan_plt(slice, w, h)
    };
    unsafe { core::ptr::write_unaligned(out, frame) };
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_radial_icon_union(
    a: *const IconFrame,
    b: *const IconFrame,
    out: *mut IconFrame,
) {
    if a.is_null() || b.is_null() || out.is_null() {
        return;
    }
    let fa = unsafe { core::ptr::read_unaligned(a) };
    let fb = unsafe { core::ptr::read_unaligned(b) };
    let safe_a = IconFrame {
        tw: fa.tw.clamp(0, 16_384),
        th: fa.th.clamp(0, 16_384),
        cw: fa.cw.clamp(0, fa.tw.clamp(0, 16_384)),
        ch: fa.ch.clamp(0, fa.th.clamp(0, 16_384)),
    };
    let safe_b = IconFrame {
        tw: fb.tw.clamp(0, 16_384),
        th: fb.th.clamp(0, 16_384),
        cw: fb.cw.clamp(0, fb.tw.clamp(0, 16_384)),
        ch: fb.ch.clamp(0, fb.th.clamp(0, 16_384)),
    };
    unsafe { core::ptr::write_unaligned(out, union_frames(safe_a, safe_b)) };
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_radial_icon_snap_to_cells(
    f: *const IconFrame,
    cells_w: i32,
    cells_h: i32,
    out: *mut IconFrame,
    out_scale: *mut i32,
) {
    if f.is_null() {
        if !out.is_null() {
            unsafe { core::ptr::write_unaligned(out, IconFrame::default()) };
        }
        if !out_scale.is_null() {
            unsafe { *out_scale = 1 };
        }
        return;
    }
    let frame = unsafe { core::ptr::read_unaligned(f) };
    let (snapped, scale) = snap_to_cells(frame, cells_w, cells_h);
    if !out.is_null() {
        unsafe { core::ptr::write_unaligned(out, snapped) };
    }
    if !out_scale.is_null() {
        unsafe { *out_scale = scale };
    }
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_radial_icon_fit(
    f: *const IconFrame,
    x: *mut f32,
    y: *mut f32,
    w: *mut f32,
    h: *mut f32,
    out_u1: *mut f32,
    out_v0: *mut f32,
    rotate: u8,
) {
    if f.is_null() || x.is_null() || y.is_null() || w.is_null() || h.is_null() {
        if !out_u1.is_null() {
            unsafe { *out_u1 = 1.0 };
        }
        if !out_v0.is_null() {
            unsafe { *out_v0 = 0.0 };
        }
        return;
    }
    let frame = unsafe { core::ptr::read_unaligned(f) };
    let (nx, ny, nw, nh, u1, v0) =
        fit_frame(frame, unsafe { *x }, unsafe { *y }, unsafe { *w }, unsafe { *h }, rotate != 0);
    unsafe {
        *x = nx;
        *y = ny;
        *w = nw;
        *h = nh;
    }
    if !out_u1.is_null() {
        unsafe { *out_u1 = u1 };
    }
    if !out_v0.is_null() {
        unsafe { *out_v0 = v0 };
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_radial_icon_content_frac(cells: i32) -> f32 {
    content_frac(cells)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_radial_icon_read_order(
    winner: u16,
    out_first: *mut u16,
    out_second: *mut u16,
) {
    let ord = read_order(winner);
    if !out_first.is_null() {
        unsafe { *out_first = ord[0] };
    }
    if !out_second.is_null() {
        unsafe { *out_second = ord[1] };
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_radial_armor_should_fallback(found_layers: i32, any_loading: u8) -> u8 {
    u8::from(armor_should_fallback(found_layers, any_loading != 0))
}

// ---------------------------------------------------------------------------
// Quickbar
// ---------------------------------------------------------------------------

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_quickbar_init_reposition(
    hooks: *mut HookManager,
    frames: *mut FrameHost,
    scale_cb: usize,
) -> u8 {
    let cb = unsafe { opt_fn::<QuickbarScaleCb>(scale_cb) };
    unsafe { with_ffi_host_ctx(hooks, frames, |ctx| host_quickbar::init_reposition(ctx, cb)) }
        .unwrap_or(0)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_quickbar_init_native(
    hooks: *mut HookManager,
    frames: *mut FrameHost,
    hit_cb: usize,
    catch_tip_cb: usize,
) -> u8 {
    let hcb = unsafe { opt_fn::<QuickbarHitCb>(hit_cb) };
    let tcb = unsafe { opt_fn::<QuickbarCatchTipCb>(catch_tip_cb) };
    unsafe { with_ffi_host_ctx(hooks, frames, |ctx| host_quickbar::init_native(ctx, hcb, tcb)) }
        .map(u8::from)
        .unwrap_or(0)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_quickbar_set_cx_armed(v: u8) {
    host_quickbar::set_cx_armed(v != 0);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_quickbar_set_catching_tip(v: u8) {
    host_quickbar::set_catching_tip(v != 0);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_quickbar_mark_dirty() {
    host_quickbar::mark_dirty();
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_quickbar_take_dirty() -> u8 {
    u8::from(host_quickbar::take_dirty())
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_quickbar_viewport(out_w: *mut i32, out_h: *mut i32) {
    let (w, h) = host_quickbar::viewport();
    if !out_w.is_null() {
        unsafe { *out_w = w };
    }
    if !out_h.is_null() {
        unsafe { *out_h = h };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_quickbar_refresh_viewport(out_w: *mut i32, out_h: *mut i32) -> u8 {
    let (w, h, changed) = unsafe { host_quickbar::refresh_viewport() };
    if !out_w.is_null() {
        unsafe { *out_w = w };
    }
    if !out_h.is_null() {
        unsafe { *out_h = h };
    }
    u8::from(changed)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_quickbar_reposition_live(gui_scale: f32) {
    unsafe { host_quickbar::reposition_live(gui_scale) };
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_quickbar_effective_scale(gui_scale: f32) -> f32 {
    effective_scale(gui_scale)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_quickbar_aligned_gui_x(
    vp_w: i32,
    gui_scale: f32,
    enabled: u8,
    align: i32,
) -> i32 {
    aligned_gui_x(vp_w, gui_scale, enabled != 0, align)
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_quickbar_screen_rect(
    vp_w: i32,
    vp_h: i32,
    gui_scale: f32,
    enabled: u8,
    align: i32,
    out_x: *mut f32,
    out_y: *mut f32,
    out_w: *mut f32,
    out_h: *mut f32,
) {
    let (x, y, w, h) = screen_rect(vp_w, vp_h, gui_scale, enabled != 0, align);
    if !out_x.is_null() {
        unsafe { *out_x = x };
    }
    if !out_y.is_null() {
        unsafe { *out_y = y };
    }
    if !out_w.is_null() {
        unsafe { *out_w = w };
    }
    if !out_h.is_null() {
        unsafe { *out_h = h };
    }
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_quickbar_layout(
    st: *mut QuickbarLayoutState,
    s: f32,
    strips: i32,
    side_by_side: u8,
    vertical: u8,
    grip: u8,
    gap_x: f32,
    gap_y: f32,
    cell_width: f32,
    max_w: f32,
    max_h: f32,
) {
    if st.is_null() {
        return;
    }
    let mut cur = unsafe { core::ptr::read_unaligned(st) };
    cur.layout_oriented(
        s,
        strips,
        side_by_side != 0,
        vertical != 0,
        grip != 0,
        gap_x,
        gap_y,
        cell_width,
        max_w,
        max_h,
    );
    unsafe { core::ptr::write_unaligned(st, cur) };
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_quickbar_set_of_strip(
    k: i32,
    strips: i32,
    side_by_side: u8,
    held: i32,
) -> i32 {
    let st = strips.clamp(1, 3);
    let kk = k.clamp(0, st - 1);
    let hh = held.clamp(0, 2);
    set_of_strip(kk, st, side_by_side != 0, hh)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_quickbar_button_of(
    slot_idx: i32,
    strips: i32,
    side_by_side: u8,
    held: i32,
) -> i32 {
    let st = strips.clamp(1, 3);
    let max_idx = st * 12 - 1;
    let si = slot_idx.clamp(0, max_idx);
    let hh = held.clamp(0, 2);
    button_of(si, st, side_by_side != 0, hh)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_quickbar_slot_rect(
    st: *const QuickbarLayoutState,
    i: i32,
    out_x0: *mut f32,
    out_y0: *mut f32,
    out_x1: *mut f32,
    out_y1: *mut f32,
) {
    if st.is_null() {
        return;
    }
    let cur = unsafe { core::ptr::read_unaligned(st) };
    let (x0, y0, x1, y1) = cur.slot_rect(i);
    if !out_x0.is_null() {
        unsafe { *out_x0 = x0 };
    }
    if !out_y0.is_null() {
        unsafe { *out_y0 = y0 };
    }
    if !out_x1.is_null() {
        unsafe { *out_x1 = x1 };
    }
    if !out_y1.is_null() {
        unsafe { *out_y1 = y1 };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_quickbar_slot_at(
    st: *const QuickbarLayoutState,
    px: f32,
    py: f32,
    held: i32,
) -> i32 {
    if st.is_null() {
        return -1;
    }
    let cur = unsafe { core::ptr::read_unaligned(st) };
    cur.slot_at(px, py, held)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_quickbar_contains(
    st: *const QuickbarLayoutState,
    px: f32,
    py: f32,
) -> u8 {
    if st.is_null() {
        return 0;
    }
    let cur = unsafe { core::ptr::read_unaligned(st) };
    u8::from(cur.contains(px, py))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_quickbar_grip_at(
    st: *const QuickbarLayoutState,
    px: f32,
    py: f32,
) -> u8 {
    if st.is_null() {
        return 0;
    }
    let cur = unsafe { core::ptr::read_unaligned(st) };
    u8::from(cur.grip_at(px, py))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_quickbar_loose_bar_set(bar: i32, bars: i32, held: i32) -> i32 {
    let n = bars.clamp(1, 3);
    let b = bar.clamp(0, n - 1);
    let h = held.clamp(0, 2);
    loose_bar_set(b, n, h)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_quickbar_loose_order_raise(
    a: i32,
    b: i32,
    c: i32,
    target: i32,
    out_a: *mut i32,
    out_b: *mut i32,
    out_c: *mut i32,
) {
    let valid_perm = (0..3).contains(&a)
        && (0..3).contains(&b)
        && (0..3).contains(&c)
        && a != b
        && a != c
        && b != c;
    let (pa, pb, pc) = if valid_perm { (a, b, c) } else { (0, 1, 2) };
    let (na, nb, nc) = loose_order_raise(pa, pb, pc, target.clamp(0, 2));
    if !out_a.is_null() {
        unsafe { core::ptr::write_unaligned(out_a, na) };
    }
    if !out_b.is_null() {
        unsafe { core::ptr::write_unaligned(out_b, nb) };
    }
    if !out_c.is_null() {
        unsafe { core::ptr::write_unaligned(out_c, nc) };
    }
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_quickbar_loose_default_pos(
    bar: i32,
    vertical: u8,
    vw: f32,
    vh: f32,
    bar_w: f32,
    bar_h: f32,
    gap: f32,
    s: f32,
    out_x: *mut f32,
    out_y: *mut f32,
) {
    let (x, y) = loose_default_pos(bar, vertical != 0, vw, vh, bar_w, bar_h, gap, s);
    if !out_x.is_null() {
        unsafe { core::ptr::write_unaligned(out_x, x) };
    }
    if !out_y.is_null() {
        unsafe { core::ptr::write_unaligned(out_y, y) };
    }
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_quickbar_bind_banner_pos(
    ax: f32,
    ay: f32,
    aw: f32,
    ah: f32,
    bw: f32,
    bh: f32,
    gap: f32,
    vw: f32,
    vh: f32,
    out_x: *mut f32,
    out_y: *mut f32,
) {
    let (x, y) = bind_banner_pos(ax, ay, aw, ah, bw, bh, gap, vw, vh);
    if !out_x.is_null() {
        unsafe { core::ptr::write_unaligned(out_x, x) };
    }
    if !out_y.is_null() {
        unsafe { core::ptr::write_unaligned(out_y, y) };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_quickbar_loose_hit_bar(
    bars: *const QuickbarLayoutState,
    order: *const i32,
    count: i32,
    px: f32,
    py: f32,
) -> i32 {
    if bars.is_null() || order.is_null() {
        return -1;
    }
    let arr = unsafe {
        [
            core::ptr::read_unaligned(bars),
            core::ptr::read_unaligned(bars.add(1)),
            core::ptr::read_unaligned(bars.add(2)),
        ]
    };
    let ord = unsafe {
        [
            core::ptr::read_unaligned(order),
            core::ptr::read_unaligned(order.add(1)),
            core::ptr::read_unaligned(order.add(2)),
        ]
    };
    loose_hit_bar(&arr, &ord, count, px, py)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_quickbar_loose_slot_at(
    bars: *const QuickbarLayoutState,
    order: *const i32,
    count: i32,
    px: f32,
    py: f32,
    held: i32,
) -> i32 {
    if bars.is_null() || order.is_null() {
        return -1;
    }
    let arr = unsafe {
        [
            core::ptr::read_unaligned(bars),
            core::ptr::read_unaligned(bars.add(1)),
            core::ptr::read_unaligned(bars.add(2)),
        ]
    };
    let ord = unsafe {
        [
            core::ptr::read_unaligned(order),
            core::ptr::read_unaligned(order.add(1)),
            core::ptr::read_unaligned(order.add(2)),
        ]
    };
    loose_slot_at(&arr, &ord, count, px, py, held)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_quickbar_loose_overlaps_rect(
    bars: *const QuickbarLayoutState,
    count: i32,
    rx0: f32,
    ry0: f32,
    rx1: f32,
    ry1: f32,
) -> u8 {
    if bars.is_null() {
        return 0;
    }
    let arr = unsafe {
        [
            core::ptr::read_unaligned(bars),
            core::ptr::read_unaligned(bars.add(1)),
            core::ptr::read_unaligned(bars.add(2)),
        ]
    };
    u8::from(loose_overlaps_rect(&arr, count, rx0, ry0, rx1, ry1))
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_quickbar_dual_slot_bands(
    y0: f32,
    y1: f32,
    bw: f32,
    rot1: u8,
    rot2: u8,
    out_a0: *mut f32,
    out_a1: *mut f32,
    out_b0: *mut f32,
    out_b1: *mut f32,
) {
    let (a0, a1, b0, b1) = dual_slot_bands(y0, y1, bw, rot1 != 0, rot2 != 0);
    if !out_a0.is_null() {
        unsafe { *out_a0 = a0 };
    }
    if !out_a1.is_null() {
        unsafe { *out_a1 = a1 };
    }
    if !out_b0.is_null() {
        unsafe { *out_b0 = b0 };
    }
    if !out_b1.is_null() {
        unsafe { *out_b1 = b1 };
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_quickbar_movable(slot_type: u8) -> u8 {
    u8::from(movable_slot_type(slot_type))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_quickbar_snapshotable(slot_type: u8) -> u8 {
    u8::from(snapshot_slot_type(slot_type))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_quickbar_command_sig(button: isize) -> u64 {
    unsafe { host_quickbar::command_button_sig(button) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_quickbar_swap(
    panel: isize,
    a: i32,
    b: i32,
    out: *mut QuickbarSwapResult,
) -> u8 {
    let res = unsafe { host_quickbar::swap_slots(panel, a, b) };
    if !out.is_null() {
        unsafe { core::ptr::write_unaligned(out, res) };
    }
    res.status
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_quickbar_put_snapshot_slot(
    panel: isize,
    slot: u8,
    button: isize,
    slot_type: u8,
    item: u32,
    item2: u32,
    param: i32,
    spell: i64,
    target: u32,
) -> u8 {
    u8::from(unsafe {
        host_quickbar::put_snapshot_slot(panel, slot, button, slot_type, item, item2, param, spell, target)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_quickbar_suppresses_spell_bg(base_item: i32) -> u8 {
    u8::from(suppresses_spell_background(base_item))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_quickbar_can_press(
    has_button: u8,
    options_open: u8,
    has_creature: u8,
    ai_active: u8,
) -> u8 {
    u8::from(can_press(
        has_button != 0,
        options_open != 0,
        has_creature != 0,
        ai_active != 0,
    ))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_quickbar_resolve_drop_slot(
    modal_up: u8,
    other_cx_over: u8,
    cx_showing: u8,
    cx_slot: i32,
    nui_covers: u8,
    native_slot: i32,
) -> i32 {
    resolve_drop_slot(
        modal_up != 0,
        other_cx_over != 0,
        cx_showing != 0,
        cx_slot,
        nui_covers != 0,
        native_slot,
    )
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_quickbar_button_index_from_offset(diff: i64, stride: i32) -> i32 {
    button_index_from_offset(diff, stride)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_quickbar_unpack_cast_spell_param(
    param: i32,
    out_sub_radial: *mut u8,
) -> i32 {
    let (prop_idx, sub) = unpack_cast_spell_param(param);
    if !out_sub_radial.is_null() {
        unsafe { *out_sub_radial = sub };
    }
    prop_idx
}

// ---------------------------------------------------------------------------
// NuiItems
// ---------------------------------------------------------------------------

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_items_drag_press(
    sm: *mut DragStateMachine,
    has_id: u8,
    x: i32,
    y: i32,
) -> u8 {
    if sm.is_null() {
        return 0;
    }
    let mut cur = unsafe { core::ptr::read_unaligned(sm) };
    let ok = cur.press(has_id != 0, x, y);
    unsafe { core::ptr::write_unaligned(sm, cur) };
    u8::from(ok)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_items_drag_motion(
    sm: *mut DragStateMachine,
    x: i32,
    y: i32,
) -> u8 {
    if sm.is_null() {
        return 0;
    }
    let mut cur = unsafe { core::ptr::read_unaligned(sm) };
    let started = cur.motion(x, y);
    unsafe { core::ptr::write_unaligned(sm, cur) };
    u8::from(started)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_items_drag_release(
    sm: *mut DragStateMachine,
    has_over_id: u8,
) -> u8 {
    if sm.is_null() {
        return 0;
    }
    let mut cur = unsafe { core::ptr::read_unaligned(sm) };
    let out = cur.release(has_over_id != 0);
    unsafe { core::ptr::write_unaligned(sm, cur) };
    out
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_items_drag_cancel(sm: *mut DragStateMachine) -> u8 {
    if sm.is_null() {
        return 0;
    }
    let mut cur = unsafe { core::ptr::read_unaligned(sm) };
    let out = cur.cancel();
    unsafe { core::ptr::write_unaligned(sm, cur) };
    out
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_nui_items_drag_live(
    hit_armed: u8,
    nui_enabled: u8,
    drag_enabled: u8,
) -> u8 {
    u8::from(drag_live(hit_armed != 0, nui_enabled != 0, drag_enabled != 0))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_items_try_colour(
    ptr: *const u8,
    len: i32,
    out_rgba: *mut u32,
) -> u8 {
    if len <= 0 || ptr.is_null() {
        if !out_rgba.is_null() {
            unsafe { *out_rgba = 0 };
        }
        return 0;
    }
    let slice = unsafe { slice_or_empty(ptr, len as usize) };
    match try_parse_colour(slice) {
        Some(c) => {
            if !out_rgba.is_null() {
                unsafe { *out_rgba = c };
            }
            1
        }
        None => {
            if !out_rgba.is_null() {
                unsafe { *out_rgba = 0 };
            }
            0
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_nui_items_row_height_valid(h: f32) -> u8 {
    u8::from(row_height_valid(h))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_nui_items_layout_unit_valid(u: f32) -> u8 {
    u8::from(layout_unit_valid(u))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_nui_items_row_limit_ok(current_count: i32, already_exists: u8) -> u8 {
    u8::from(row_limit_ok(current_count, already_exists != 0))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_items_open_point(
    at_pointer: u8,
    x: i32,
    y: i32,
    ptr_x: i32,
    ptr_y: i32,
    out_x: *mut i32,
    out_y: *mut i32,
) {
    let (ox, oy) = open_point(at_pointer != 0, x, y, ptr_x, ptr_y);
    if !out_x.is_null() {
        unsafe { *out_x = ox };
    }
    if !out_y.is_null() {
        unsafe { *out_y = oy };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_items_parse_skin_font(
    ptr: *const u8,
    len: i32,
    out_info: *mut SkinFontInfo,
) {
    if out_info.is_null() {
        return;
    }
    let info = if len <= 0 || ptr.is_null() {
        SkinFontInfo::default()
    } else {
        let slice = unsafe { slice_or_empty(ptr, len as usize) };
        parse_skin_font(slice)
    };
    unsafe { core::ptr::write_unaligned(out_info, info) };
}

// ---------------------------------------------------------------------------
// Cards
// ---------------------------------------------------------------------------

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_cards_place(
    sizes: *const CardSize,
    count: i32,
    ex: f32,
    ey: f32,
    ew: f32,
    eh: f32,
    vw: f32,
    vh: f32,
    scale: f32,
    style: *const CardPlaceStyle,
    out_xs: *mut f32,
    out_ys: *mut f32,
) -> i32 {
    if count <= 0 || sizes.is_null() || style.is_null() || out_xs.is_null() || out_ys.is_null() {
        return 0;
    }
    let n = count as usize;
    if !sizes.is_aligned()
        || !out_xs.is_aligned()
        || !out_ys.is_aligned()
        || n > (isize::MAX as usize) / size_of::<CardSize>()
    {
        return 0;
    }
    let sz_bytes = n * size_of::<CardSize>();
    let out_bytes = n * size_of::<f32>();
    let s_addr = sizes.addr();
    let x_addr = out_xs.addr();
    let y_addr = out_ys.addr();
    if ranges_overlap(s_addr, sz_bytes, x_addr, out_bytes)
        || ranges_overlap(s_addr, sz_bytes, y_addr, out_bytes)
        || ranges_overlap(x_addr, out_bytes, y_addr, out_bytes)
    {
        return 0;
    }
    let sz = unsafe { core::slice::from_raw_parts(sizes, n) };
    let st = unsafe { core::ptr::read_unaligned(style) };
    let xs = unsafe { core::slice::from_raw_parts_mut(out_xs, n) };
    let ys = unsafe { core::slice::from_raw_parts_mut(out_ys, n) };
    place_cards(sz, ex, ey, ew, eh, vw, vh, scale, st, xs, ys) as i32
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_cards_hash_bytes(ptr: *const u8, len: i32) -> i32 {
    if len <= 0 || ptr.is_null() {
        return hash_bytes(&[]);
    }
    let slice = unsafe { slice_or_empty(ptr, len as usize) };
    hash_bytes(slice)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_cards_looks_within_limit(distinct_looks: i32) -> u8 {
    u8::from(looks_within_limit(distinct_looks))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_cards_faces_within_limit(distinct_faces: i32, max_faces: i32) -> u8 {
    u8::from(faces_within_limit(distinct_faces, max_faces))
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn cxrs_cards_needs_view_rebuild(
    tip_ticked: u8,
    force_rebuild: u8,
    has_views: u8,
    view_epoch: i32,
    cur_epoch: i32,
    scale_same: u8,
    view_theme: i32,
    cur_theme: i32,
    view_native: u8,
    cur_native: u8,
) -> u8 {
    u8::from(needs_view_rebuild(
        tip_ticked != 0,
        force_rebuild != 0,
        has_views != 0,
        view_epoch,
        cur_epoch,
        scale_same != 0,
        view_theme,
        cur_theme,
        view_native != 0,
        cur_native != 0,
    ))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_cards_late_file_ready(
    late_done: u8,
    loaded_at: i64,
    now_ms: i64,
    delay_sec: i32,
    has_path: u8,
) -> u8 {
    if delay_sec < 0 || delay_sec > 1_000_000 || loaded_at < 0 || now_ms < 0 {
        return 0;
    }
    u8::from(late_file_ready(
        late_done != 0,
        loaded_at,
        now_ms,
        delay_sec,
        has_path != 0,
    ))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_cards_capability_live(
    ready: u8,
    nui_enabled: u8,
    cards_enabled: u8,
    hit_armed: u8,
) -> u8 {
    u8::from(card_capability_live(
        ready != 0,
        nui_enabled != 0,
        cards_enabled != 0,
        hit_armed != 0,
    ))
}

// ---------------------------------------------------------------------------
// Miri-clean unit tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use core::mem::offset_of;

    #[test]
    fn phase14_track4_abi_layouts_match_csharp() {
        assert_eq!(size_of::<IconFrame>(), 8);
        assert_eq!(offset_of!(IconFrame, tw), 0);
        assert_eq!(offset_of!(IconFrame, th), 2);
        assert_eq!(offset_of!(IconFrame, cw), 4);
        assert_eq!(offset_of!(IconFrame, ch), 6);

        assert_eq!(size_of::<QuickbarLayoutState>(), 44);
        assert_eq!(offset_of!(QuickbarLayoutState, x), 0);
        assert_eq!(offset_of!(QuickbarLayoutState, cell_w), 32);
        assert_eq!(offset_of!(QuickbarLayoutState, strips), 36);
        assert_eq!(offset_of!(QuickbarLayoutState, side_by_side), 40);
        assert_eq!(offset_of!(QuickbarLayoutState, vertical), 41);

        assert_eq!(size_of::<QuickbarSwapResult>(), 5);
        assert_eq!(offset_of!(QuickbarSwapResult, status), 0);
        assert_eq!(offset_of!(QuickbarSwapResult, got_a), 1);
        assert_eq!(offset_of!(QuickbarSwapResult, got_b), 2);
        assert_eq!(offset_of!(QuickbarSwapResult, want_a), 3);
        assert_eq!(offset_of!(QuickbarSwapResult, want_b), 4);

        assert_eq!(size_of::<DragStateMachine>(), 16);
        assert_eq!(offset_of!(DragStateMachine, slop_px), 0);
        assert_eq!(offset_of!(DragStateMachine, press_x), 4);
        assert_eq!(offset_of!(DragStateMachine, press_y), 8);
        assert_eq!(offset_of!(DragStateMachine, armed), 12);
        assert_eq!(offset_of!(DragStateMachine, dragging), 13);

        assert_eq!(size_of::<SkinFontInfo>(), 80);
        assert_eq!(offset_of!(SkinFontInfo, font_size), 0);
        assert_eq!(offset_of!(SkinFontInfo, spacing_h), 4);
        assert_eq!(offset_of!(SkinFontInfo, resref_len), 8);
        assert_eq!(offset_of!(SkinFontInfo, font_ok), 12);
        assert_eq!(offset_of!(SkinFontInfo, has_any), 13);
        assert_eq!(offset_of!(SkinFontInfo, pixel_snap), 14);
        assert_eq!(offset_of!(SkinFontInfo, resref), 16);

        assert_eq!(size_of::<CardSize>(), 12);
        assert_eq!(size_of::<CardPlaceStyle>(), 20);
        assert_eq!(offset_of!(CardPlaceStyle, side), 16);
        assert_eq!(offset_of!(CardPlaceStyle, align), 17);
        assert_eq!(offset_of!(CardPlaceStyle, flip), 18);
    }

    #[test]
    fn phase14_track4_ffi_null_safety_and_roundtrips() {
        unsafe {
            assert_eq!(cxrs_radial_init(core::ptr::null_mut(), core::ptr::null_mut(), 0, 0), 0);
            assert_eq!(cxrs_quickbar_init_reposition(core::ptr::null_mut(), core::ptr::null_mut(), 0), 0);
            assert_eq!(cxrs_quickbar_init_native(core::ptr::null_mut(), core::ptr::null_mut(), 0, 0), 0);

            let mut f = IconFrame::default();
            cxrs_radial_icon_from_extent(64, 128, 58, 41, &mut f);
            assert_eq!(f, IconFrame { tw: 64, th: 128, cw: 64, ch: 96 });
            cxrs_radial_icon_scan_raster(core::ptr::null(), 0, 64, 64, 4, &mut f);
            assert_eq!(f, IconFrame::default());
            cxrs_radial_icon_scan_plt(core::ptr::null(), 0, 64, 64, &mut f);
            assert_eq!(f, IconFrame::default());

            let fixed = [2, 2];
            let mut out_pos = [0; 2];
            assert_eq!(cxrs_radial_compose_positions(1, fixed.as_ptr(), 2, out_pos.as_mut_ptr()), 3);
            assert_eq!(out_pos, [2, 1]);

            let mut qb = QuickbarLayoutState::default();
            cxrs_quickbar_layout(&mut qb, 1.0, 2, 0, 0, 1, 2.0, 2.0, 1.0, 0.0, 0.0);
            assert_eq!(qb.strips, 2);
            assert_eq!(qb.cell_w, 36.0);
            assert_eq!(qb.vertical, 0);
            assert_eq!(cxrs_quickbar_slot_at(&qb, 50.0, 10.0, 0), 12);
            assert_eq!(cxrs_quickbar_slot_at(core::ptr::null(), 0.0, 0.0, 0), -1);
            cxrs_quickbar_layout(&mut qb, 1.0, 1, 0, 0, 1, 2.0, 2.0, 2.0, 0.0, 0.0);
            assert_eq!(qb.cell_w, 72.0);
            cxrs_quickbar_layout(&mut qb, 1.0, 1, 0, 1, 1, 2.0, 2.0, 1.0, 0.0, 0.0);
            assert_eq!((qb.w, qb.h, qb.vertical), (52.5, 587.5, 1));
            qb.x = 100.0;
            qb.y = 200.0;
            assert_eq!(cxrs_quickbar_grip_at(&qb, 120.0, 205.0), 1);
            assert_eq!(cxrs_quickbar_grip_at(&qb, 120.0, 220.0), 0);
            assert_eq!(cxrs_quickbar_slot_at(&qb, 120.0, 750.0, 1), 23);

            // Multi-strip vertical stacked (3 columns) and vertical side-by-side (3 strips end-to-end).
            cxrs_quickbar_layout(&mut qb, 1.0, 3, 0, 1, 1, 2.0, 2.0, 1.0, 0.0, 0.0);
            qb.x = 100.0;
            qb.y = 200.0;
            assert_eq!((qb.w, qb.h, qb.strips, qb.side_by_side, qb.vertical), (147.5, 587.5, 3, 0, 1));
            assert_eq!(cxrs_quickbar_grip_at(&qb, 240.0, 205.0), 1);
            assert_eq!(cxrs_quickbar_slot_at(&qb, 120.0, 230.0, 0), 24);
            assert_eq!(cxrs_quickbar_slot_at(&qb, 170.0, 230.0, 0), 12);
            assert_eq!(cxrs_quickbar_slot_at(&qb, 220.0, 230.0, 0), 0);
            cxrs_quickbar_layout(&mut qb, 1.0, 3, 1, 1, 1, 2.0, 2.0, 1.0, 0.0, 0.0);
            qb.x = 100.0;
            qb.y = 200.0;
            assert_eq!((qb.w, qb.h, qb.strips, qb.side_by_side, qb.vertical), (52.5, 1742.5, 3, 1, 1));
            let (mut sx0, mut sy0, mut sx1, mut sy1) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
            cxrs_quickbar_slot_rect(&qb, 12, &mut sx0, &mut sy0, &mut sx1, &mut sy1);
            assert_eq!((sx0, sy0, sx1, sy1), (103.75, 793.75, 148.75, 838.75));
            assert_eq!(cxrs_quickbar_slot_at(&qb, 120.0, 788.0, 0), 11);
            assert_eq!(cxrs_quickbar_slot_at(&qb, 120.0, 800.0, 0), 12);
            assert_eq!(cxrs_quickbar_movable(0x12), 1);
            assert_eq!(cxrs_quickbar_snapshotable(0x12), 0);
            assert_eq!(cxrs_quickbar_snapshotable(4), 1);
            assert_eq!(cxrs_quickbar_command_sig(0), 0);
            let mut swap_res = QuickbarSwapResult::default();
            assert_eq!(cxrs_quickbar_swap(0, 0, 1, &mut swap_res), 0);
            assert_eq!(cxrs_quickbar_swap(0, 0, 1, core::ptr::null_mut()), 0);
            assert_eq!(cxrs_quickbar_put_snapshot_slot(0, 0, 0, 0x12, 0, 0, 0, 0, 0), 0);

            // Loose quickbar helpers.
            assert_eq!(cxrs_quickbar_loose_bar_set(0, 2, 2), 2);
            assert_eq!(cxrs_quickbar_loose_bar_set(1, 2, 2), 1);
            let (mut oa, mut ob, mut oc) = (0, 0, 0);
            cxrs_quickbar_loose_order_raise(0, 1, 2, 0, &mut oa, &mut ob, &mut oc);
            assert_eq!((oa, ob, oc), (1, 2, 0));
            // Invalid permutation falls back to (0, 1, 2) before raising.
            cxrs_quickbar_loose_order_raise(1, 1, 1, 1, &mut oa, &mut ob, &mut oc);
            assert_eq!((oa, ob, oc), (0, 2, 1));
            cxrs_quickbar_loose_order_raise(0, 1, 2, 0, core::ptr::null_mut(), core::ptr::null_mut(), core::ptr::null_mut());
            let (mut dx, mut dy) = (0.0f32, 0.0f32);
            cxrs_quickbar_loose_default_pos(1, 0, 1920.0, 1080.0, 587.5, 52.5, 2.0, 1.25, &mut dx, &mut dy);
            assert_eq!((dx, dy), (666.25, 972.5));
            cxrs_quickbar_loose_default_pos(1, 1, 1920.0, 1080.0, 52.5, 587.5, 2.0, 1.25, &mut dx, &mut dy);
            assert_eq!((dx, dy), (1812.5, 246.25));
            cxrs_quickbar_loose_default_pos(0, 0, 1920.0, 1080.0, 587.5, 52.5, 2.0, 1.25, core::ptr::null_mut(), core::ptr::null_mut());
            cxrs_quickbar_bind_banner_pos(500.0, 400.0, 200.0, 50.0, 300.0, 30.0, 4.0, 1280.0, 720.0, &mut dx, &mut dy);
            assert_eq!((dx, dy), (450.0, 366.0));
            cxrs_quickbar_bind_banner_pos(500.0, 400.0, 200.0, 50.0, 300.0, 30.0, 4.0, 1280.0, 720.0, core::ptr::null_mut(), core::ptr::null_mut());

            let mut lb0 = QuickbarLayoutState::default();
            lb0.layout(1.0, 1, false, true, 2.0, 2.0, 1.0, 0.0, 0.0);
            lb0.x = 100.0;
            lb0.y = 300.0;
            let mut lb1 = lb0;
            lb1.y = 200.0;
            let mut lb2 = lb0;
            lb2.y = 100.0;
            let lbars = [lb0, lb1, lb2];
            let lord = [0i32, 1, 2];
            assert_eq!(cxrs_quickbar_loose_hit_bar(lbars.as_ptr(), lord.as_ptr(), 3, 120.0, 220.0), 1);
            assert_eq!(cxrs_quickbar_loose_hit_bar(core::ptr::null(), lord.as_ptr(), 3, 120.0, 220.0), -1);
            assert_eq!(cxrs_quickbar_loose_hit_bar(lbars.as_ptr(), core::ptr::null(), 3, 120.0, 220.0), -1);
            assert_eq!(cxrs_quickbar_loose_slot_at(lbars.as_ptr(), lord.as_ptr(), 3, 120.0, 220.0, 0), 12);
            assert_eq!(cxrs_quickbar_loose_slot_at(core::ptr::null(), lord.as_ptr(), 3, 120.0, 220.0, 0), -1);
            assert_eq!(cxrs_quickbar_loose_slot_at(lbars.as_ptr(), core::ptr::null(), 3, 120.0, 220.0, 0), -1);
            assert_eq!(cxrs_quickbar_loose_overlaps_rect(lbars.as_ptr(), 2, 90.0, 190.0, 110.0, 210.0), 1);
            assert_eq!(cxrs_quickbar_loose_overlaps_rect(lbars.as_ptr(), 2, 90.0, 90.0, 110.0, 110.0), 0);
            assert_eq!(cxrs_quickbar_loose_overlaps_rect(core::ptr::null(), 3, 90.0, 190.0, 110.0, 210.0), 0);

            let mut sm = DragStateMachine::default();
            assert_eq!(cxrs_nui_items_drag_press(&mut sm, 1, 10, 10), 1);
            assert_eq!(cxrs_nui_items_drag_motion(&mut sm, 15, 10), 1);
            assert_eq!(cxrs_nui_items_drag_release(&mut sm, 1), 2);
            assert_eq!(cxrs_nui_items_drag_cancel(core::ptr::null_mut()), 0);

            let mut rgba = 0u32;
            let col = b"#123456";
            assert_eq!(cxrs_nui_items_try_colour(col.as_ptr(), col.len() as i32, &mut rgba), 1);
            assert_eq!(rgba, 0x1234_56FF);
            assert_eq!(cxrs_nui_items_try_colour(core::ptr::null(), 0, &mut rgba), 0);

            let mut sfi = SkinFontInfo::default();
            let tml = b"[[fonts]]\nresref = \"fnt\"\nfont_size = 14\n";
            cxrs_nui_items_parse_skin_font(tml.as_ptr(), tml.len() as i32, &mut sfi);
            assert_eq!(sfi.font_ok, 1);
            assert_eq!(&sfi.resref[..sfi.resref_len as usize], b"fnt");

            let sz = [CardSize { w: 100.0, h: 50.0, tab_h: 0.0 }];
            let st = CardPlaceStyle { card_gap: 4.0, offset: 6.0, dx: 0.0, dy: 0.0, side: 0, align: 0, flip: 1, _pad: 0 };
            let mut xs = [0.0; 1];
            let mut ys = [0.0; 1];
            assert_eq!(cxrs_cards_place(sz.as_ptr(), 1, 10.0, 20.0, 30.0, 40.0, 800.0, 600.0, 1.0, &st, xs.as_mut_ptr(), ys.as_mut_ptr()), 1);
            assert!((xs[0] - 46.0).abs() < 1e-4);
            assert!((ys[0] - 20.0).abs() < 1e-4);
            assert_eq!(cxrs_cards_hash_bytes(core::ptr::null(), 0), 17);
        }
    }

    #[test]
    fn phase14_track4_ffi_overlap_alignment_and_overflow_guards() {
        unsafe {
            // cxrs_radial_compose_positions: exact/partial overlap rejected safely.
            let mut buf = [0i32, 1, 2];
            let bp = buf.as_mut_ptr();
            assert_eq!(cxrs_radial_compose_positions(1, bp.cast_const(), 2, bp), 0);
            assert_eq!(cxrs_radial_compose_positions(1, bp.cast_const(), 2, bp.add(1)), 0);
            assert_eq!(cxrs_radial_compose_positions(1, bp.add(1).cast_const(), 2, bp), 0);
            assert_eq!(buf, [0, 1, 2]);

            // cxrs_radial_compose_positions: flow_count + count > i32::MAX rejected safely.
            let fixed = [0i32, 1];
            let mut out = [9i32, 9];
            assert_eq!(cxrs_radial_compose_positions(i32::MAX, fixed.as_ptr(), 2, out.as_mut_ptr()), 0);
            assert_eq!(out, [9, 9]);

            // cxrs_radial_compose_positions: unaligned pointers rejected safely.
            let raw = crate::test_util::MisalignedBuf::<16>::zeroed();
            let mut raw_out = crate::test_util::MisalignedBuf::<16>::zeroed();
            assert_eq!(cxrs_radial_compose_positions(1, raw.ptr::<i32>(), 2, out.as_mut_ptr()), 0);
            assert_eq!(cxrs_radial_compose_positions(1, fixed.as_ptr(), 2, raw_out.mut_ptr::<i32>()), 0);
            assert_eq!(out, [9, 9]);

            // cxrs_cards_place: overlapping out_xs/out_ys rejected safely.
            let sz = [
                CardSize { w: 100.0, h: 50.0, tab_h: 0.0 },
                CardSize { w: 100.0, h: 50.0, tab_h: 0.0 },
            ];
            let st = CardPlaceStyle { card_gap: 4.0, offset: 6.0, dx: 0.0, dy: 0.0, side: 0, align: 0, flip: 1, _pad: 0 };
            let mut xy = [0.0f32; 3];
            let xyp = xy.as_mut_ptr();
            assert_eq!(cxrs_cards_place(sz.as_ptr(), 2, 10.0, 20.0, 30.0, 40.0, 800.0, 600.0, 1.0, &st, xyp, xyp), 0);
            assert_eq!(cxrs_cards_place(sz.as_ptr(), 2, 10.0, 20.0, 30.0, 40.0, 800.0, 600.0, 1.0, &st, xyp, xyp.add(1)), 0);

            // cxrs_cards_place: sizes overlapping out_xs or out_ys rejected safely.
            let mut sz_alias = [CardSize { w: 100.0, h: 50.0, tab_h: 0.0 }];
            let base = sz_alias.as_mut_ptr();
            let mut ys = [0.0f32; 1];
            assert_eq!(cxrs_cards_place(base.cast_const(), 1, 10.0, 20.0, 30.0, 40.0, 800.0, 600.0, 1.0, &st, base.cast::<f32>(), ys.as_mut_ptr()), 0);
            assert_eq!(cxrs_cards_place(base.cast_const(), 1, 10.0, 20.0, 30.0, 40.0, 800.0, 600.0, 1.0, &st, ys.as_mut_ptr(), base.cast::<f32>()), 0);

            // cxrs_cards_place: unaligned pointers rejected safely.
            let raw_sz = crate::test_util::MisalignedBuf::<32>::zeroed();
            let mut raw_xs = crate::test_util::MisalignedBuf::<16>::zeroed();
            let mut xs = [0.0f32; 1];
            assert_eq!(cxrs_cards_place(raw_sz.ptr::<CardSize>(), 1, 10.0, 20.0, 30.0, 40.0, 800.0, 600.0, 1.0, &st, xs.as_mut_ptr(), ys.as_mut_ptr()), 0);
            assert_eq!(cxrs_cards_place(sz.as_ptr(), 1, 10.0, 20.0, 30.0, 40.0, 800.0, 600.0, 1.0, &st, raw_xs.mut_ptr::<f32>(), ys.as_mut_ptr()), 0);

            // Loose quickbar misaligned buffer roundtrips (read_unaligned / write_unaligned).
            let mut lb0 = QuickbarLayoutState::default();
            lb0.layout(1.0, 1, false, true, 2.0, 2.0, 1.0, 0.0, 0.0);
            lb0.x = 100.0;
            lb0.y = 300.0;
            let mut lb1 = lb0;
            lb1.y = 200.0;
            let mut lb2 = lb0;
            lb2.y = 100.0;
            let lbars = [lb0, lb1, lb2];
            let lord = [0i32, 1, 2];
            let mut mis_bars = [0u8; 3 * size_of::<QuickbarLayoutState>() + 1];
            core::ptr::copy_nonoverlapping(
                lbars.as_ptr().cast::<u8>(),
                mis_bars.as_mut_ptr().add(1),
                3 * size_of::<QuickbarLayoutState>(),
            );
            let mut mis_ord = [0u8; 3 * size_of::<i32>() + 1];
            core::ptr::copy_nonoverlapping(
                lord.as_ptr().cast::<u8>(),
                mis_ord.as_mut_ptr().add(1),
                3 * size_of::<i32>(),
            );
            let mbp = mis_bars.as_ptr().add(1).cast::<QuickbarLayoutState>();
            let mop = mis_ord.as_ptr().add(1).cast::<i32>();
            assert_eq!(cxrs_quickbar_loose_hit_bar(mbp, mop, 3, 120.0, 220.0), 1);
            assert_eq!(cxrs_quickbar_loose_slot_at(mbp, mop, 3, 120.0, 220.0, 0), 12);
            assert_eq!(cxrs_quickbar_loose_overlaps_rect(mbp, 3, 90.0, 90.0, 110.0, 110.0), 1);
            let mut mis_i32 = [0u8; 3 * size_of::<i32>() + 1];
            let mip = mis_i32.as_mut_ptr().add(1).cast::<i32>();
            cxrs_quickbar_loose_order_raise(0, 1, 2, 0, mip, mip.add(1), mip.add(2));
            assert_eq!(
                [
                    core::ptr::read_unaligned(mip),
                    core::ptr::read_unaligned(mip.add(1)),
                    core::ptr::read_unaligned(mip.add(2)),
                ],
                [1, 2, 0]
            );
            let mut mis_f32 = [0u8; 2 * size_of::<f32>() + 1];
            let mfp = mis_f32.as_mut_ptr().add(1).cast::<f32>();
            cxrs_quickbar_loose_default_pos(1, 0, 1920.0, 1080.0, 587.5, 52.5, 2.0, 1.25, mfp, mfp.add(1));
            assert_eq!(
                (core::ptr::read_unaligned(mfp), core::ptr::read_unaligned(mfp.add(1))),
                (666.25, 972.5)
            );
            cxrs_quickbar_loose_default_pos(1, 1, 1920.0, 1080.0, 52.5, 587.5, 2.0, 1.25, mfp, mfp.add(1));
            assert_eq!(
                (core::ptr::read_unaligned(mfp), core::ptr::read_unaligned(mfp.add(1))),
                (1812.5, 246.25)
            );
            cxrs_quickbar_bind_banner_pos(500.0, 400.0, 200.0, 50.0, 300.0, 30.0, 4.0, 1280.0, 720.0, mfp, mfp.add(1));
            assert_eq!(
                (core::ptr::read_unaligned(mfp), core::ptr::read_unaligned(mfp.add(1))),
                (450.0, 366.0)
            );
        }
    }
}
