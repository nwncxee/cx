//! Phase 15 Slice 1 FFI exports (`ui_host_p15`): `UiHostService`, `EngineTtfGuard`,
//! `UiHost` pointer-grab state machine, `Window`, `WindowPlacement`, `UiDrawList`,
//! `VertexBatch`, `QuadVerts`, `GuiFrame`, `LoadScreen`, `MenuGear`, `GearAttention`,
//! and `ThemeTransition`.

use core::mem::size_of;

use cx_core::ui::anchor::{anchor_capture_f32, anchor_resolve_f32, detect_anchor_f32};
use cx_core::ui::host::{
    DrawAppendPlan, GRAB_SLOTS, GearAttentionQueue, LoadScreenLayout, MAX_DRAW_VERTS,
    MenuGearState, NINE_SLICE_MAX_FLOATS, NO_WINDOW_ID, PLACEMENT_RECT_MAX, PLACEMENT_WIRE_LEN,
    PlacementRecord, PointerGrabSlots, QUAD_FLOATS, QuadVerts, ThemeTransitionFrame,
    ThemeTransitionState, UiCmdState, VERTEX_FLOATS, clamp_axis_f32, clip_quad_floats,
    decode_placement_record, dirty_diff_and_copy_f32, dirty_span_merge, disc_vert_count,
    draw_list_append_plan, encode_placement_record, fill_glyph_sprite_floats, fill_line_floats,
    fill_nine_slice_floats, fill_quad_verts, gear_button_action, gear_face_for, gear_visible,
    grow_cap, gui_frame_plan, load_screen_layout, nk_frame_flush_from_layer, nk_frame_world_step,
    point_in_rect_f32, resolve_position_f32, resolve_size_f32, ring_vert_count,
    ttf_bake_params_valid_bits, ui_cmd_same_state, want_font_px, wedge_vert_count,
    window_chrome_cursor, window_effective_band, window_effective_layer,
};
use cx_host::runtime::frame::FrameHost;
use cx_host::runtime::hooks::HookManager;
use cx_host::services::ui::ui_host::{
    self, EngineTtfGuardRustService, UiHostManagedCallbacks, UiHostRustService,
};

use crate::host::services::{init_rust_service, slice_or_empty};

#[inline]
fn ptr_ok<T>(p: *const T) -> bool {
    !p.is_null() && p.is_aligned()
}

#[inline]
fn ptr_mut_ok<T>(p: *mut T) -> bool {
    !p.is_null() && p.is_aligned()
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

// ---------------------------------------------------------------------------
// 1. Live Host Services: UiHostService & EngineTtfGuard
// ---------------------------------------------------------------------------

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_ui_host_init(
    hooks: *mut HookManager,
    frames: *mut FrameHost,
    cbs: *const UiHostManagedCallbacks,
) -> u8 {
    if !cbs.is_null() {
        if !cbs.is_aligned() {
            return 0;
        }
        ui_host::set_callbacks(unsafe { &*cbs });
    }
    let mut svc = UiHostRustService;
    unsafe { init_rust_service(&mut svc, hooks, frames) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_ui_host_init_ttf_guard(
    hooks: *mut HookManager,
    frames: *mut FrameHost,
) -> u8 {
    let mut svc = EngineTtfGuardRustService;
    unsafe { init_rust_service(&mut svc, hooks, frames) }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_host_call_swap_orig(window: isize) {
    ui_host::call_swap_orig(window);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_host_call_nk_next(aa: f32) {
    ui_host::call_nk_next(aa);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_host_swap_hooked() -> u8 {
    u8::from(ui_host::swap_hooked())
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_host_nk_hooked() -> u8 {
    u8::from(ui_host::nk_hooked())
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_host_view_hooked() -> u8 {
    u8::from(ui_host::view_hooked())
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_host_ttf_guard_hooked() -> u8 {
    u8::from(ui_host::ttf_guard_hooked())
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_host_owe_hand_back() {
    ui_host::owe_hand_back();
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_host_hand_back_owed() -> u8 {
    u8::from(ui_host::hand_back_owed())
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_host_hand_back() {
    ui_host::hand_back();
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_host_live_internal() -> isize {
    ui_host::live_internal_ptr()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_host_refresh_gate() -> u8 {
    u8::from(ui_host::refresh_gate())
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_host_live_hud_hidden() -> u8 {
    u8::from(ui_host::live_hud_hidden())
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_host_resume_from_options() -> u8 {
    u8::from(ui_host::resume_from_options())
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_host_sync_gui_scale(current_scale: f32) -> f32 {
    ui_host::sync_gui_scale(current_scale)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_host_want_font_px(
    font_knob: f32,
    gui_scale: f32,
    min_px: f32,
    max_px: f32,
) -> f32 {
    want_font_px(font_knob, gui_scale, min_px, max_px)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_host_resize_tick(window: isize, boot_resize_at: i32) {
    ui_host::resize_tick(window, boot_resize_at);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_host_gear_surface() -> u8 {
    u8::from(ui_host::gear_surface_active())
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_host_gear_visible(w: f32, h: f32) -> u8 {
    u8::from(gear_visible(
        cx_host::runtime::game_gate::at_main_menu(),
        cx_host::runtime::game_gate::options_open(),
        w > 0.0,
        h > 0.0,
    ))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_host_gear_button_action(
    surface: u8,
    contains: u8,
    down: u8,
    button: i32,
    options_open: u8,
    panel_open: u8,
) -> u8 {
    gear_button_action(
        surface != 0,
        contains != 0,
        down != 0,
        button,
        options_open != 0,
        panel_open != 0,
    )
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_host_ttf_params_valid(height: f32, count: i32) -> u8 {
    u8::from(ttf_bake_params_valid_bits(height.to_bits(), count))
}

// ---------------------------------------------------------------------------
// 2. Pointer-Grab Slot State Machine (UiHost)
// ---------------------------------------------------------------------------

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_ui_host_grab_any(slots: *const PointerGrabSlots) -> u8 {
    if !ptr_ok(slots) {
        return 0;
    }
    u8::from(unsafe { &*slots }.any())
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_ui_host_grab_set(
    slots: *mut PointerGrabSlots,
    button: i32,
    win_id: u32,
) -> u8 {
    if !ptr_mut_ok(slots) || button < 0 {
        return 0;
    }
    u8::from(unsafe { &mut *slots }.set(button as usize, win_id))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_ui_host_grab_take(
    slots: *mut PointerGrabSlots,
    button: i32,
) -> u32 {
    if !ptr_mut_ok(slots) || button < 0 {
        return NO_WINDOW_ID;
    }
    unsafe { &mut *slots }.take(button as usize)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_ui_host_grab_clear_window(
    slots: *mut PointerGrabSlots,
    win_id: u32,
) {
    if !ptr_mut_ok(slots) {
        return;
    }
    unsafe { &mut *slots }.clear_window(win_id);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_ui_host_grab_clear(slots: *mut PointerGrabSlots) {
    if !ptr_mut_ok(slots) {
        return;
    }
    unsafe { &mut *slots }.clear();
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_ui_host_grab_next_dispatch(
    slots: *const PointerGrabSlots,
    orders: *const i32,
    visited: u8,
    out_visited: *mut u8,
) -> i32 {
    if !ptr_ok(slots) || !ptr_ok(orders) || out_visited.is_null() {
        return -1;
    }
    let ord_slice = unsafe { core::slice::from_raw_parts(orders, GRAB_SLOTS) };
    let ord_arr = [
        ord_slice[0],
        ord_slice[1],
        ord_slice[2],
        ord_slice[3],
        ord_slice[4],
        ord_slice[5],
        ord_slice[6],
        ord_slice[7],
    ];
    match unsafe { &*slots }.next_dispatch_slot(&ord_arr, visited) {
        Some((idx, next_v)) => {
            unsafe { *out_visited = next_v };
            idx as i32
        }
        None => {
            unsafe { *out_visited = visited };
            -1
        }
    }
}

// ---------------------------------------------------------------------------
// 3. Window & WindowPlacement
// ---------------------------------------------------------------------------

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_host_window_layer(
    base_layer: u8,
    under_fade: u8,
    drop_under_gui: u8,
    raise_above_nui: u8,
) -> u8 {
    let base = base_layer.min(3);
    window_effective_layer(
        base,
        under_fade != 0,
        drop_under_gui != 0,
        raise_above_nui != 0,
    )
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_host_window_band(
    base_layer: u8,
    under_fade: u8,
    drop_under_gui: u8,
    raise_above_nui: u8,
    popup_open: u8,
) -> u8 {
    let base = base_layer.min(3);
    window_effective_band(
        base,
        under_fade != 0,
        drop_under_gui != 0,
        raise_above_nui != 0,
        popup_open != 0,
    )
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_host_point_in_rect(
    px: f32,
    py: f32,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
) -> u8 {
    u8::from(point_in_rect_f32(px, py, x, y, w, h))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_host_clamp_axis(pos: f32, size: f32, viewport: f32) -> f32 {
    clamp_axis_f32(pos, size, viewport)
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn cxrs_ui_host_window_chrome_cursor(
    px: f32,
    py: f32,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    scale: f32,
    resizable: u8,
    draggable: u8,
) -> u8 {
    window_chrome_cursor(px, py, x, y, w, h, scale, resizable != 0, draggable != 0)
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_ui_host_placement_resolve_size(
    vw: i32,
    vh: i32,
    min_w: f32,
    min_h: f32,
    margin: f32,
    has_w: u8,
    stored_w: f32,
    has_h: u8,
    stored_h: f32,
    out_w: *mut f32,
    out_h: *mut f32,
) -> u8 {
    if !ptr_mut_ok(out_w) || !ptr_mut_ok(out_h) {
        return 0;
    }
    let (w, h) = resolve_size_f32(
        vw,
        vh,
        min_w,
        min_h,
        margin,
        has_w != 0,
        stored_w,
        has_h != 0,
        stored_h,
    );
    unsafe {
        *out_w = w;
        *out_h = h;
    }
    1
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_ui_host_placement_resolve_pos(
    vw: i32,
    vh: i32,
    w: f32,
    h: f32,
    placed: u8,
    stored_x: f32,
    stored_y: f32,
    def_x: f32,
    def_y: f32,
    out_x: *mut f32,
    out_y: *mut f32,
) -> u8 {
    if !ptr_mut_ok(out_x) || !ptr_mut_ok(out_y) {
        return 0;
    }
    let (x, y) = resolve_position_f32(
        vw,
        vh,
        w,
        h,
        placed != 0,
        stored_x,
        stored_y,
        def_x,
        def_y,
    );
    unsafe {
        *out_x = x;
        *out_y = y;
    }
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_anchor_detect(x: f32, y: f32, w: f32, h: f32, vw: f32, vh: f32) -> u8 {
    detect_anchor_f32(x, y, w, h, vw, vh)
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_ui_anchor_capture(
    mode: u8,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    vw: f32,
    vh: f32,
    out_anchor: *mut u8,
    out_ox: *mut f32,
    out_oy: *mut f32,
) -> u8 {
    if !ptr_mut_ok(out_anchor) || !ptr_mut_ok(out_ox) || !ptr_mut_ok(out_oy) {
        return 0;
    }
    let (a, ox, oy) = anchor_capture_f32(mode, x, y, w, h, vw, vh);
    unsafe {
        *out_anchor = a;
        *out_ox = ox;
        *out_oy = oy;
    }
    1
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_ui_anchor_resolve(
    anchor: u8,
    ox: f32,
    oy: f32,
    w: f32,
    h: f32,
    vw: f32,
    vh: f32,
    clamp: u8,
    out_x: *mut f32,
    out_y: *mut f32,
) -> u8 {
    if !ptr_mut_ok(out_x) || !ptr_mut_ok(out_y) {
        return 0;
    }
    let (x, y) = anchor_resolve_f32(anchor, ox, oy, w, h, vw, vh, clamp != 0);
    unsafe {
        *out_x = x;
        *out_y = y;
    }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_ui_host_placement_encode(
    rec: *const PlacementRecord,
    out_buf: *mut u8,
    cap: usize,
) -> usize {
    if !ptr_ok(rec) || out_buf.is_null() || cap < PLACEMENT_WIRE_LEN {
        return 0;
    }
    let r = unsafe { *rec };
    if r.x > PLACEMENT_RECT_MAX as u16
        || r.y > PLACEMENT_RECT_MAX as u16
        || r.w > PLACEMENT_RECT_MAX as u16
        || r.h > PLACEMENT_RECT_MAX as u16
        || r.placed > 1
        || r.has_w > 1
        || r.has_h > 1
        || r._pad != 0
    {
        return 0;
    }
    let bytes = encode_placement_record(r);
    unsafe { core::ptr::copy_nonoverlapping(bytes.as_ptr(), out_buf, PLACEMENT_WIRE_LEN) };
    PLACEMENT_WIRE_LEN
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_ui_host_placement_decode(
    buf: *const u8,
    len: usize,
    out_rec: *mut PlacementRecord,
) -> u8 {
    if !ptr_mut_ok(out_rec) {
        return 0;
    }
    let slice = unsafe { slice_or_empty(buf, len) };
    match decode_placement_record(slice) {
        Some(r) => {
            unsafe { *out_rec = r };
            1
        }
        None => 0,
    }
}

// ---------------------------------------------------------------------------
// 4. UiDrawList / VertexBatch / QuadVerts
// ---------------------------------------------------------------------------

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_ui_host_draw_append_plan(
    vert_n: i32,
    verts_cap: i32,
    prev_vert_n: i32,
    span_floats: i32,
    req_verts: i32,
    out_plan: *mut DrawAppendPlan,
) -> u8 {
    if !ptr_mut_ok(out_plan) || vert_n < 0 || verts_cap < 0 || prev_vert_n < 0 || span_floats < 0 {
        return 0;
    }
    let vn = vert_n as usize;
    let vc = verts_cap as usize;
    if vn > MAX_DRAW_VERTS * VERTEX_FLOATS || vc > MAX_DRAW_VERTS * VERTEX_FLOATS * 2 {
        return 0;
    }
    match draw_list_append_plan(vn, vc, prev_vert_n as usize, span_floats as usize, req_verts) {
        Some(plan) => {
            unsafe { *out_plan = plan };
            1
        }
        None => 0,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_host_grow_cap(cur_cap: i32, needed: i32) -> i32 {
    if cur_cap < 0 || needed < 0 {
        return 0;
    }
    match grow_cap(cur_cap as usize, needed as usize) {
        Some(c) if c <= i32::MAX as usize => c as i32,
        _ => 0,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_ui_host_dirty_diff_copy(
    src: *const f32,
    dst: *mut f32,
    count: i32,
    out_head: *mut i32,
    out_tail: *mut i32,
) -> u8 {
    if count <= 0 || !ptr_ok(src) || !ptr_mut_ok(dst) || !ptr_mut_ok(out_head) || !ptr_mut_ok(out_tail) {
        return 0;
    }
    let n = count as usize;
    if n > (isize::MAX as usize) / size_of::<f32>() {
        return 0;
    }
    let bytes = n * size_of::<f32>();
    if ranges_overlap(src.addr(), bytes, dst.addr(), bytes) {
        return 0;
    }
    let s = unsafe { core::slice::from_raw_parts(src, n) };
    let d = unsafe { core::slice::from_raw_parts_mut(dst, n) };
    let (h, t) = dirty_diff_and_copy_f32(s, d);
    unsafe {
        *out_head = h as i32;
        *out_tail = t as i32;
    }
    u8::from(t > h)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_ui_host_dirty_span_merge(
    dirty_start: i32,
    dirty_end: i32,
    lo: i32,
    hi: i32,
    out_start: *mut i32,
    out_end: *mut i32,
) -> u8 {
    if !ptr_mut_ok(out_start) || !ptr_mut_ok(out_end) || lo < 0 || hi < lo {
        return 0;
    }
    let (ns, ne) = dirty_span_merge(dirty_start, dirty_end, lo, hi);
    unsafe {
        *out_start = ns;
        *out_end = ne;
    }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_ui_host_cmd_same_state(
    a: *const UiCmdState,
    b: *const UiCmdState,
) -> u8 {
    if !ptr_ok(a) || !ptr_ok(b) {
        return 0;
    }
    u8::from(ui_cmd_same_state(unsafe { &*a }, unsafe { &*b }))
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_ui_host_clip_quad(
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    u0: f32,
    v0: f32,
    u1: f32,
    v1: f32,
    r: f32,
    g: f32,
    b: f32,
    a: f32,
    clip_x0: f32,
    clip_x1: f32,
    clip_y0: f32,
    clip_y1: f32,
    out: *mut f32,
) -> u8 {
    if !ptr_mut_ok(out) {
        return 0;
    }
    let mut tmp = [0.0f32; QUAD_FLOATS];
    if !clip_quad_floats(
        x0, y0, x1, y1, u0, v0, u1, v1, r, g, b, a, clip_x0, clip_x1, clip_y0, clip_y1, &mut tmp,
    ) {
        return 0;
    }
    unsafe { core::ptr::copy_nonoverlapping(tmp.as_ptr(), out, QUAD_FLOATS) };
    1
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_ui_host_glyph_sprite(
    w: f32,
    h: f32,
    u0: f32,
    v0: f32,
    u1: f32,
    v1: f32,
    cx: f32,
    cy: f32,
    angle: f32,
    r: f32,
    g: f32,
    b: f32,
    a: f32,
    out: *mut f32,
) -> u8 {
    if !ptr_mut_ok(out) {
        return 0;
    }
    let mut tmp = [0.0f32; QUAD_FLOATS];
    if !fill_glyph_sprite_floats(w, h, u0, v0, u1, v1, cx, cy, angle, r, g, b, a, &mut tmp) {
        return 0;
    }
    unsafe { core::ptr::copy_nonoverlapping(tmp.as_ptr(), out, QUAD_FLOATS) };
    1
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_ui_host_nine_slice(
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    tw: i32,
    th: i32,
    l: i32,
    t: i32,
    r: i32,
    bt: i32,
    scale: f32,
    cr: f32,
    cg: f32,
    cb: f32,
    ca: f32,
    clip_x0: f32,
    clip_x1: f32,
    clip_y0: f32,
    clip_y1: f32,
    out: *mut f32,
) -> i32 {
    if !ptr_mut_ok(out) {
        return 0;
    }
    let mut tmp = [0.0f32; NINE_SLICE_MAX_FLOATS];
    let written = fill_nine_slice_floats(
        x0, y0, x1, y1, tw, th, l, t, r, bt, scale, cr, cg, cb, ca, clip_x0, clip_x1, clip_y0,
        clip_y1, &mut tmp,
    );
    if written > 0 {
        unsafe { core::ptr::copy_nonoverlapping(tmp.as_ptr(), out, written) };
    }
    written as i32
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_ui_host_line_quad(
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    thickness: f32,
    su: f32,
    sv: f32,
    r: f32,
    g: f32,
    b: f32,
    a: f32,
    out: *mut f32,
) -> u8 {
    if !ptr_mut_ok(out) {
        return 0;
    }
    let mut tmp = [0.0f32; QUAD_FLOATS];
    if !fill_line_floats(x0, y0, x1, y1, thickness, su, sv, r, g, b, a, &mut tmp) {
        return 0;
    }
    unsafe { core::ptr::copy_nonoverlapping(tmp.as_ptr(), out, QUAD_FLOATS) };
    1
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_ui_host_quad_fill(
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    u0: f32,
    v0: f32,
    u1: f32,
    v1: f32,
    r: f32,
    g: f32,
    b: f32,
    a: f32,
    out: *mut QuadVerts,
) -> u8 {
    if !ptr_mut_ok(out) {
        return 0;
    }
    unsafe { *out = fill_quad_verts(x0, y0, x1, y1, u0, v0, u1, v1, r, g, b, a) };
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_host_disc_vert_count(segs: i32, radius_pos: u8) -> i32 {
    disc_vert_count(segs.min(16_384), radius_pos != 0) as i32
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_host_ring_vert_count(
    segs: i32,
    outer_pos: u8,
    outer_gt_inner: u8,
    inner_pos: u8,
) -> i32 {
    ring_vert_count(
        segs.min(16_384),
        outer_pos != 0,
        outer_gt_inner != 0,
        inner_pos != 0,
    ) as i32
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_host_wedge_vert_count(segs: i32, radius_pos: u8) -> i32 {
    wedge_vert_count(segs.min(16_384), radius_pos != 0) as i32
}

// ---------------------------------------------------------------------------
// 5. GuiFrame / NkFrame / LoadScreen / MenuGear / GearAttention / ThemeTransition
// ---------------------------------------------------------------------------

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_ui_host_gui_frame_plan(
    windows: u8,
    out_steps: *mut u8,
    cap: usize,
) -> usize {
    let (steps, n) = gui_frame_plan(windows != 0);
    if !out_steps.is_null() && cap >= n {
        unsafe { core::ptr::copy_nonoverlapping(steps.as_ptr(), out_steps, n) };
    }
    n
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_ui_host_nk_world_step(under_drawn: *mut u8) -> u8 {
    if under_drawn.is_null() {
        return 0;
    }
    let (draw, next) = nk_frame_world_step(unsafe { *under_drawn != 0 });
    unsafe { *under_drawn = u8::from(next) };
    u8::from(draw)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_host_nk_flush_from(world_drawn: u8) -> u8 {
    nk_frame_flush_from_layer(world_drawn != 0)
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_ui_host_load_screen_layout(
    w: f32,
    h: f32,
    scale: f32,
    line_height: f32,
    ascent: f32,
    skip_w: f32,
    panel: u8,
    skip_open: u8,
    out: *mut LoadScreenLayout,
) -> u8 {
    if !ptr_mut_ok(out) {
        return 0;
    }
    unsafe {
        *out = load_screen_layout(w, h, scale, line_height, ascent, skip_w, panel != 0, skip_open != 0);
    }
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_host_gear_face_for(scale: f32) -> f32 {
    gear_face_for(scale)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_ui_host_gear_layout(
    st: *mut MenuGearState,
    vp_w: f32,
    vp_h: f32,
    scale: f32,
    gw: f32,
    gh: f32,
) -> u8 {
    if !ptr_mut_ok(st) {
        return 0;
    }
    unsafe { &mut *st }.layout(vp_w, vp_h, scale, gw, gh);
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_ui_host_gear_contains(
    st: *const MenuGearState,
    px: f32,
    py: f32,
) -> u8 {
    if !ptr_ok(st) {
        return 0;
    }
    u8::from(unsafe { &*st }.contains(px, py))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_ui_host_gear_badge(
    st: *const MenuGearState,
    out_x0: *mut f32,
    out_y0: *mut f32,
    out_x1: *mut f32,
    out_y1: *mut f32,
) -> u8 {
    if !ptr_ok(st) || !ptr_mut_ok(out_x0) || !ptr_mut_ok(out_y0) || !ptr_mut_ok(out_x1) || !ptr_mut_ok(out_y1) {
        return 0;
    }
    let (x0, y0, x1, y1) = unsafe { &*st }.badge_rect();
    unsafe {
        *out_x0 = x0;
        *out_y0 = y0;
        *out_x1 = x1;
        *out_y1 = y1;
    }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_ui_host_gear_tick(st: *mut MenuGearState, dt: f32) -> u8 {
    if !ptr_mut_ok(st) {
        return 0;
    }
    unsafe { &mut *st }.tick(dt);
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_ui_host_gear_tint(
    st: *const MenuGearState,
    out_r: *mut f32,
    out_g: *mut f32,
    out_b: *mut f32,
    out_a: *mut f32,
) -> u8 {
    if !ptr_ok(st) || !ptr_mut_ok(out_r) || !ptr_mut_ok(out_g) || !ptr_mut_ok(out_b) || !ptr_mut_ok(out_a) {
        return 0;
    }
    let (r, g, b, a) = unsafe { &*st }.emit_tint();
    unsafe {
        *out_r = r;
        *out_g = g;
        *out_b = b;
        *out_a = a;
    }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_ui_host_attention_raise(
    q: *mut GearAttentionQueue,
    owner: u64,
    out_idx: *mut i32,
    out_is_new: *mut u8,
) -> u8 {
    if !ptr_mut_ok(q) || !ptr_mut_ok(out_idx) || out_is_new.is_null() {
        return 0;
    }
    let qr = unsafe { &mut *q };
    if qr.len > cx_core::ui::host::MAX_ATTENTION_REASONS {
        return 0;
    }
    match qr.raise(owner) {
        Some((idx, is_new)) => {
            unsafe {
                *out_idx = idx as i32;
                *out_is_new = u8::from(is_new);
            }
            1
        }
        None => 0,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_ui_host_attention_clear(
    q: *mut GearAttentionQueue,
    owner: u64,
) -> u8 {
    if !ptr_mut_ok(q) {
        return 0;
    }
    let qr = unsafe { &mut *q };
    if qr.len > cx_core::ui::host::MAX_ATTENTION_REASONS {
        return 0;
    }
    u8::from(qr.clear(owner))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_ui_host_attention_head(q: *const GearAttentionQueue) -> u64 {
    if !ptr_ok(q) {
        return 0;
    }
    let qr = unsafe { &*q };
    if qr.len > cx_core::ui::host::MAX_ATTENTION_REASONS {
        return 0;
    }
    qr.head_owner()
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_ui_host_attention_badge_shown(
    q: *const GearAttentionQueue,
    at_main_menu: u8,
) -> u8 {
    if !ptr_ok(q) {
        return 0;
    }
    u8::from(unsafe { &*q }.badge_shown(at_main_menu != 0))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_ui_host_theme_note_pointer(
    st: *mut ThemeTransitionState,
    x: i32,
    y: i32,
    now_ticks: i64,
) -> u8 {
    if !ptr_mut_ok(st) {
        return 0;
    }
    unsafe { &mut *st }.note_pointer(x, y, now_ticks);
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_ui_host_theme_begin_suppress(st: *mut ThemeTransitionState) -> u8 {
    if !ptr_mut_ok(st) {
        return 0;
    }
    unsafe { &mut *st }.begin_suppress();
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_ui_host_theme_end_suppress(st: *mut ThemeTransitionState) -> u8 {
    if !ptr_mut_ok(st) {
        return 0;
    }
    unsafe { &mut *st }.end_suppress();
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_ui_host_theme_should_defer(
    st: *mut ThemeTransitionState,
    visual_changed: u8,
    server_held: u8,
    knob_on: u8,
) -> u8 {
    if !ptr_mut_ok(st) {
        return 0;
    }
    u8::from(unsafe { &mut *st }.should_defer(visual_changed != 0, server_held != 0, knob_on != 0))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_ui_host_theme_arm(
    st: *mut ThemeTransitionState,
    accent_rgba: u32,
    now_ticks: i64,
    freq: i64,
) -> u8 {
    if !ptr_mut_ok(st) {
        return 0;
    }
    unsafe { &mut *st }.arm(accent_rgba, now_ticks, freq);
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_ui_host_theme_complete_capture(
    st: *mut ThemeTransitionState,
    w: i32,
    h: i32,
    now_ticks: i64,
) -> u8 {
    if !ptr_mut_ok(st) {
        return 0;
    }
    u8::from(unsafe { &mut *st }.complete_capture(w, h, now_ticks))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_ui_host_theme_try_sample(
    st: *mut ThemeTransitionState,
    w: i32,
    h: i32,
    now_ticks: i64,
    freq: i64,
    out_frame: *mut ThemeTransitionFrame,
) -> u8 {
    if !ptr_mut_ok(st) || !ptr_mut_ok(out_frame) {
        return 0;
    }
    match unsafe { &mut *st }.try_sample(w, h, now_ticks, freq) {
        Some(f) => {
            unsafe { *out_frame = f };
            1
        }
        None => {
            unsafe { *out_frame = ThemeTransitionFrame::default() };
            0
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_ui_host_theme_cancel(st: *mut ThemeTransitionState) -> u8 {
    if !ptr_mut_ok(st) {
        return 0;
    }
    u8::from(unsafe { &mut *st }.cancel())
}

// ---------------------------------------------------------------------------
// Unit Tests & Miri Alignment-Guard Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::MisalignedBuf;
    use core::ptr;

    #[test]
    fn ui_host_p15_ffi_roundtrip_and_null_safety() {
        unsafe {
            // Null service handles refuse safely.
            assert_eq!(cxrs_ui_host_init(ptr::null_mut(), ptr::null_mut(), ptr::null()), 0);
            assert_eq!(cxrs_ui_host_init_ttf_guard(ptr::null_mut(), ptr::null_mut()), 0);

            // Pointer grab FFI lifecycle.
            let mut g = PointerGrabSlots::new();
            assert_eq!(cxrs_ui_host_grab_any(&g), 0);
            assert_eq!(cxrs_ui_host_grab_set(&mut g, 1, 10), 1);
            assert_eq!(cxrs_ui_host_grab_set(&mut g, 2, 20), 1);
            assert_eq!(cxrs_ui_host_grab_any(&g), 1);
            let orders = [0, 50, 100, 0, 0, 0, 0, 0];
            let mut vis = 0u8;
            assert_eq!(cxrs_ui_host_grab_next_dispatch(&g, orders.as_ptr(), vis, &mut vis), 2);
            assert_eq!(cxrs_ui_host_grab_next_dispatch(&g, orders.as_ptr(), vis, &mut vis), 1);
            assert_eq!(cxrs_ui_host_grab_next_dispatch(&g, orders.as_ptr(), vis, &mut vis), -1);
            assert_eq!(cxrs_ui_host_grab_take(&mut g, 2), 20);
            cxrs_ui_host_grab_clear_window(&mut g, 10);
            assert_eq!(cxrs_ui_host_grab_any(&g), 0);

            // Placement resolve & wire roundtrip.
            let (mut w, mut h, mut x, mut y) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
            assert_eq!(
                cxrs_ui_host_placement_resolve_size(1280, 720, 100.0, 80.0, 20.0, 1, 400.0, 1, 300.0, &mut w, &mut h),
                1
            );
            assert_eq!((w, h), (400.0, 300.0));
            assert_eq!(
                cxrs_ui_host_placement_resolve_pos(1280, 720, w, h, 1, 1200.0, 600.0, 10.0, 10.0, &mut x, &mut y),
                1
            );
            assert_eq!((x, y), (880.0, 420.0));

            // Anchor detect / capture / resolve roundtrip.
            let mut anchor = 255u8;
            let (mut ox, mut oy) = (0.0f32, 0.0f32);
            assert_eq!(cxrs_ui_anchor_detect(0.0, 780.0, 520.0, 300.0, 1920.0, 1080.0), 6);
            assert_eq!(
                cxrs_ui_anchor_capture(0, 0.0, 780.0, 520.0, 300.0, 1920.0, 1080.0, &mut anchor, &mut ox, &mut oy),
                1
            );
            assert_eq!((anchor, ox, oy), (6, 0.0, 0.0));
            assert_eq!(
                cxrs_ui_anchor_resolve(anchor, ox, oy, 520.0, 300.0, 2560.0, 1440.0, 1, &mut x, &mut y),
                1
            );
            assert_eq!((x, y), (0.0, 1140.0));

            let rec = PlacementRecord {
                x: 10,
                y: 20,
                w: 300,
                h: 200,
                placed: 1,
                has_w: 1,
                has_h: 1,
                _pad: 0,
            };
            let mut wire = [0u8; PLACEMENT_WIRE_LEN];
            assert_eq!(cxrs_ui_host_placement_encode(&rec, wire.as_mut_ptr(), wire.len()), PLACEMENT_WIRE_LEN);
            let mut dec = PlacementRecord::default();
            assert_eq!(cxrs_ui_host_placement_decode(wire.as_ptr(), wire.len(), &mut dec), 1);
            assert_eq!(dec, rec);

            // Draw list plan, dirty diff & cmd comparison.
            let mut plan = DrawAppendPlan::default();
            assert_eq!(cxrs_ui_host_draw_append_plan(0, 1024, 0, 48, 6, &mut plan), 1);
            assert_eq!((plan.clamped_verts, plan.add_floats, plan.dirty_full), (6, 48, 1));
            let src = [1.0f32, 2.0, 9.0, 4.0];
            let mut dst = [1.0f32, 2.0, 3.0, 4.0];
            let (mut dh, mut dt) = (0, 0);
            assert_eq!(cxrs_ui_host_dirty_diff_copy(src.as_ptr(), dst.as_mut_ptr(), 4, &mut dh, &mut dt), 1);
            assert_eq!((dh, dt), (2, 3));
            assert_eq!(dst, src);
            // Overlapping src/dst rejected.
            assert_eq!(cxrs_ui_host_dirty_diff_copy(dst.as_ptr(), dst.as_mut_ptr(), 4, &mut dh, &mut dt), 0);

            let cmd = UiCmdState { kind: 0, alpha: 1.0, ..UiCmdState::default() };
            assert_eq!(cxrs_ui_host_cmd_same_state(&cmd, &cmd), 1);

            // QuadVerts fill & clip_quad.
            let mut qv = QuadVerts::default();
            assert_eq!(cxrs_ui_host_quad_fill(0.0, 0.0, 10.0, 20.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, &mut qv), 1);
            assert_eq!(qv.verts[2].x, 10.0);
            assert_eq!(qv.verts[2].y, 20.0);

            // GuiFrame / NkFrame / LoadScreen.
            let mut steps = [0u8; 7];
            assert_eq!(cxrs_ui_host_gui_frame_plan(1, steps.as_mut_ptr(), 7), 7);
            assert_eq!(steps, [0, 1, 2, 3, 4, 5, 6]);
            let mut ud = 0u8;
            assert_eq!(cxrs_ui_host_nk_world_step(&mut ud), 1);
            assert_eq!(ud, 1);
            assert_eq!(cxrs_ui_host_nk_world_step(&mut ud), 0);
            assert_eq!(cxrs_ui_host_nk_flush_from(1), 1);

            let mut lsl = LoadScreenLayout::default();
            assert_eq!(cxrs_ui_host_load_screen_layout(1280.0, 720.0, 1.0, 18.0, 14.0, 120.0, 0, 1, &mut lsl), 1);
            assert_eq!(lsl.bar_w, 640.0);

            // MenuGear & GearAttention & ThemeTransition.
            let mut gear = MenuGearState::default();
            assert_eq!(cxrs_ui_host_gear_layout(&mut gear, 1280.0, 720.0, 1.0, 64.0, 64.0), 1);
            assert_eq!((gear.x, gear.y), (24.0, 632.0));
            assert_eq!(cxrs_ui_host_gear_contains(&gear, 30.0, 640.0), 1);
            assert_eq!(cxrs_ui_host_gear_tick(&mut gear, 1.0 / 60.0), 1);

            let mut attn = GearAttentionQueue::new();
            let (mut idx, mut is_new) = (-1, 0u8);
            assert_eq!(cxrs_ui_host_attention_raise(&mut attn, 42, &mut idx, &mut is_new), 1);
            assert_eq!((idx, is_new), (0, 1));
            assert_eq!(cxrs_ui_host_attention_head(&attn), 42);
            assert_eq!(cxrs_ui_host_attention_badge_shown(&attn, 1), 1);
            assert_eq!(cxrs_ui_host_attention_clear(&mut attn, 42), 1);
            assert_eq!(cxrs_ui_host_attention_head(&attn), 0);

            let mut ts = ThemeTransitionState { live: 1, ..ThemeTransitionState::default() };
            assert_eq!(cxrs_ui_host_theme_should_defer(&mut ts, 1, 0, 1), 1);
            assert_eq!(cxrs_ui_host_theme_arm(&mut ts, 0x4A78B4FF, 1_000, 1_000), 1);
            assert_eq!(cxrs_ui_host_theme_complete_capture(&mut ts, 1000, 500, 1_000), 1);
            let mut tf = ThemeTransitionFrame::default();
            assert_eq!(cxrs_ui_host_theme_try_sample(&mut ts, 1000, 500, 1_000, 1_000, &mut tf), 1);
            assert_eq!((tf.origin_x, tf.origin_y), (500.0, 250.0));
            assert_eq!(cxrs_ui_host_theme_cancel(&mut ts), 0);

            assert_eq!(cxrs_ui_host_ttf_params_valid(16.0, 128), 1);
            assert_eq!(cxrs_ui_host_ttf_params_valid(0.0, 128), 0);
            assert_eq!(cxrs_ui_host_ttf_params_valid(f32::NAN, 128), 0);
        }
    }

    #[test]
    fn ui_host_p15_ffi_rejects_misaligned_pointers_under_miri() {
        let mut buf_a = MisalignedBuf::<512>::zeroed();
        let buf_b = MisalignedBuf::<512>::zeroed();
        let mut vis = 0u8;
        let mut idx = 0i32;
        let mut is_new = 0u8;
        let mut f_ok = 0.0f32;
        let mut i_ok = 0i32;
        let g_ok = PointerGrabSlots::new();
        let st_ok = MenuGearState::default();
        let mut ts_ok = ThemeTransitionState::default();

        unsafe {
            // Host init callbacks alignment guard.
            assert_eq!(
                cxrs_ui_host_init(ptr::null_mut(), ptr::null_mut(), buf_a.ptr::<UiHostManagedCallbacks>()),
                0
            );

            // PointerGrabSlots alignment guards.
            assert_eq!(cxrs_ui_host_grab_any(buf_a.ptr::<PointerGrabSlots>()), 0);
            assert_eq!(cxrs_ui_host_grab_set(buf_a.mut_ptr::<PointerGrabSlots>(), 1, 10), 0);
            assert_eq!(cxrs_ui_host_grab_take(buf_a.mut_ptr::<PointerGrabSlots>(), 1), NO_WINDOW_ID);
            cxrs_ui_host_grab_clear_window(buf_a.mut_ptr::<PointerGrabSlots>(), 10);
            cxrs_ui_host_grab_clear(buf_a.mut_ptr::<PointerGrabSlots>());
            assert_eq!(
                cxrs_ui_host_grab_next_dispatch(buf_a.ptr::<PointerGrabSlots>(), &i_ok, 0, &mut vis),
                -1
            );
            assert_eq!(
                cxrs_ui_host_grab_next_dispatch(&g_ok, buf_a.ptr::<i32>(), 0, &mut vis),
                -1
            );

            // Placement alignment guards.
            assert_eq!(
                cxrs_ui_host_placement_resolve_size(800, 600, 50.0, 50.0, 10.0, 0, 0.0, 0, 0.0, buf_a.mut_ptr::<f32>(), &mut f_ok),
                0
            );
            assert_eq!(
                cxrs_ui_host_placement_resolve_pos(800, 600, 100.0, 100.0, 0, 0.0, 0.0, 0.0, 0.0, &mut f_ok, buf_a.mut_ptr::<f32>()),
                0
            );
            let mut a_ok = 0u8;
            assert_eq!(
                cxrs_ui_anchor_capture(0, 0.0, 0.0, 100.0, 100.0, 800.0, 600.0, ptr::null_mut(), &mut f_ok, &mut f_ok),
                0
            );
            assert_eq!(
                cxrs_ui_anchor_capture(0, 0.0, 0.0, 100.0, 100.0, 800.0, 600.0, &mut a_ok, buf_a.mut_ptr::<f32>(), &mut f_ok),
                0
            );
            assert_eq!(
                cxrs_ui_anchor_resolve(0, 0.0, 0.0, 100.0, 100.0, 800.0, 600.0, 1, buf_a.mut_ptr::<f32>(), &mut f_ok),
                0
            );
            let mut wire = [0u8; PLACEMENT_WIRE_LEN];
            assert_eq!(
                cxrs_ui_host_placement_encode(buf_a.ptr::<PlacementRecord>(), wire.as_mut_ptr(), wire.len()),
                0
            );
            assert_eq!(
                cxrs_ui_host_placement_decode(wire.as_ptr(), wire.len(), buf_a.mut_ptr::<PlacementRecord>()),
                0
            );

            // DrawList / VertexBatch / QuadVerts alignment guards.
            assert_eq!(
                cxrs_ui_host_draw_append_plan(0, 1024, 0, 48, 6, buf_a.mut_ptr::<DrawAppendPlan>()),
                0
            );
            assert_eq!(
                cxrs_ui_host_dirty_diff_copy(buf_a.ptr::<f32>(), &mut f_ok, 1, &mut i_ok, &mut idx),
                0
            );
            assert_eq!(
                cxrs_ui_host_dirty_diff_copy(&f_ok, buf_a.mut_ptr::<f32>(), 1, &mut i_ok, &mut idx),
                0
            );
            assert_eq!(
                cxrs_ui_host_dirty_span_merge(0, 10, 2, 5, buf_a.mut_ptr::<i32>(), &mut i_ok),
                0
            );
            assert_eq!(
                cxrs_ui_host_cmd_same_state(buf_a.ptr::<UiCmdState>(), buf_b.ptr::<UiCmdState>()),
                0
            );
            assert_eq!(
                cxrs_ui_host_clip_quad(0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 0.0, 10.0, 0.0, 10.0, buf_a.mut_ptr::<f32>()),
                0
            );
            assert_eq!(
                cxrs_ui_host_glyph_sprite(10.0, 10.0, 0.0, 0.0, 1.0, 1.0, 5.0, 5.0, 0.0, 1.0, 1.0, 1.0, 1.0, buf_a.mut_ptr::<f32>()),
                0
            );
            assert_eq!(
                cxrs_ui_host_nine_slice(0.0, 0.0, 10.0, 10.0, 16, 16, 2, 2, 2, 2, 1.0, 1.0, 1.0, 1.0, 1.0, 0.0, 10.0, 0.0, 10.0, buf_a.mut_ptr::<f32>()),
                0
            );
            assert_eq!(
                cxrs_ui_host_line_quad(0.0, 0.0, 10.0, 0.0, 2.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0, buf_a.mut_ptr::<f32>()),
                0
            );
            assert_eq!(
                cxrs_ui_host_quad_fill(0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, buf_a.mut_ptr::<QuadVerts>()),
                0
            );

            // LoadScreen / MenuGear / GearAttention / ThemeTransition alignment guards.
            assert_eq!(
                cxrs_ui_host_load_screen_layout(800.0, 600.0, 1.0, 16.0, 12.0, 80.0, 0, 0, buf_a.mut_ptr::<LoadScreenLayout>()),
                0
            );
            assert_eq!(cxrs_ui_host_gear_layout(buf_a.mut_ptr::<MenuGearState>(), 800.0, 600.0, 1.0, 64.0, 64.0), 0);
            assert_eq!(cxrs_ui_host_gear_contains(buf_a.ptr::<MenuGearState>(), 0.0, 0.0), 0);
            assert_eq!(cxrs_ui_host_gear_badge(&st_ok, buf_a.mut_ptr::<f32>(), &mut f_ok, &mut f_ok, &mut f_ok), 0);
            assert_eq!(cxrs_ui_host_gear_tick(buf_a.mut_ptr::<MenuGearState>(), 0.016), 0);
            assert_eq!(cxrs_ui_host_gear_tint(&st_ok, buf_a.mut_ptr::<f32>(), &mut f_ok, &mut f_ok, &mut f_ok), 0);

            assert_eq!(cxrs_ui_host_attention_raise(buf_a.mut_ptr::<GearAttentionQueue>(), 1, &mut idx, &mut is_new), 0);
            assert_eq!(cxrs_ui_host_attention_clear(buf_a.mut_ptr::<GearAttentionQueue>(), 1), 0);
            assert_eq!(cxrs_ui_host_attention_head(buf_a.ptr::<GearAttentionQueue>()), 0);
            assert_eq!(cxrs_ui_host_attention_badge_shown(buf_a.ptr::<GearAttentionQueue>(), 1), 0);

            assert_eq!(cxrs_ui_host_theme_note_pointer(buf_a.mut_ptr::<ThemeTransitionState>(), 1, 2, 3), 0);
            assert_eq!(cxrs_ui_host_theme_begin_suppress(buf_a.mut_ptr::<ThemeTransitionState>()), 0);
            assert_eq!(cxrs_ui_host_theme_end_suppress(buf_a.mut_ptr::<ThemeTransitionState>()), 0);
            assert_eq!(cxrs_ui_host_theme_should_defer(buf_a.mut_ptr::<ThemeTransitionState>(), 1, 0, 1), 0);
            assert_eq!(cxrs_ui_host_theme_arm(buf_a.mut_ptr::<ThemeTransitionState>(), 0xFF, 1, 1), 0);
            assert_eq!(cxrs_ui_host_theme_complete_capture(buf_a.mut_ptr::<ThemeTransitionState>(), 100, 100, 1), 0);
            assert_eq!(cxrs_ui_host_theme_try_sample(&mut ts_ok, 100, 100, 1, 1, buf_a.mut_ptr::<ThemeTransitionFrame>()), 0);
            assert_eq!(cxrs_ui_host_theme_cancel(buf_a.mut_ptr::<ThemeTransitionState>()), 0);
        }
    }
}
