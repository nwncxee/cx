//! Phase 15 Slice 3 FFI exports (`managed/Ui/` interactive widgets):
//! - `TextInput` & `MultilineTextInput` (`cxrs_ui_text_*`)
//! - `SelectableText` (`cxrs_ui_sel_*`)
//! - `CascadeMenu` & `ContextMenu` (`cxrs_ui_cascade_*`, `cxrs_ui_context_menu_*`)
//! - `Dropdown` (`cxrs_ui_dropdown_*`)
//! - `Tooltip` (`cxrs_ui_tooltip_*`)
//! - `ScrollColumn` (`cxrs_ui_scroll_*`)

use core::mem::size_of;

use cx_core::ui::widgets::{
    CASCADE_KIND_NONE, CascadeDwellState, TooltipState, UiRectF, WrapRow, cascade_anim_f32,
    cascade_can_open_child, cascade_close_to, cascade_drop_gap_f32, cascade_drop_target_allowed,
    cascade_max_visible_f32, cascade_place_child_x_f32, cascade_place_level_f32,
    cascade_scroll_hover_f32, cascade_step_hover, cascade_takes_key, clamp_col_in_row,
    clamp_vertical_row, context_menu_action_route, dropdown_accept_index, dropdown_anim_f32,
    dropdown_filter_char_allowed, dropdown_initial_scroll_f32, dropdown_place_f32,
    find_caret_row_entries, list_item_at_f32, multiline_ensure_caret_visible, next_char_u16,
    normalize_multiline_u16, normalize_singleline_u16, paragraph_bounds_u16, prev_char_u16,
    row_hit_index_f32, scroll_centre_f32, scroll_clamp_f32, scroll_drag_move_ex_f32,
    scroll_max_offset_f32, scroll_mouse_wheel_anchored_f32, scroll_step_f32, scroll_thumb_track_f32,
    scroll_tick_smooth_snap_f32, scroll_top_offset_f32, scroll_track_h_f32, scroll_travel_f32,
    sel_bounds, sel_is_active, sel_normalized_range, select_word_at_u16, text_key_classify,
    tooltip_alpha_f32, tooltip_hover_since, tooltip_place_box_f32, tooltip_tick, tooltip_visible,
    tooltip_wrap_width_f32, truncate_u16_fit, word_left_u16, word_right_u16,
};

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

#[inline]
unsafe fn aligned_slice<'a, T>(ptr: *const T, len: i32) -> Option<&'a [T]> {
    if len < 0 {
        return None;
    }
    if len == 0 {
        return Some(&[]);
    }
    let n = len as usize;
    if ptr.is_null() || !ptr.is_aligned() || n > (isize::MAX as usize) / size_of::<T>() {
        return None;
    }
    Some(unsafe { core::slice::from_raw_parts(ptr, n) })
}

// ============================================================================
// TextInput & MultilineTextInput
// ============================================================================

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_text_key_classify(sdl_key: u32, sdl_mods: i32, multiline: u8) -> u8 {
    text_key_classify(sdl_key, sdl_mods, multiline != 0)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_ui_text_prev_char_u16(
    ptr: *const u16,
    len: i32,
    idx: i32,
) -> i32 {
    let Some(buf) = (unsafe { aligned_slice(ptr, len) }) else {
        return 0;
    };
    let i = if idx <= 0 {
        0
    } else {
        (idx as usize).min(buf.len())
    };
    prev_char_u16(buf, i) as i32
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_ui_text_next_char_u16(
    ptr: *const u16,
    len: i32,
    idx: i32,
) -> i32 {
    let Some(buf) = (unsafe { aligned_slice(ptr, len) }) else {
        return 0;
    };
    let i = if idx <= 0 {
        0
    } else {
        (idx as usize).min(buf.len())
    };
    next_char_u16(buf, i) as i32
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_ui_text_word_left_u16(
    ptr: *const u16,
    len: i32,
    pos: i32,
) -> i32 {
    let Some(buf) = (unsafe { aligned_slice(ptr, len) }) else {
        return 0;
    };
    let p = if pos <= 0 {
        0
    } else {
        (pos as usize).min(buf.len())
    };
    word_left_u16(buf, p) as i32
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_ui_text_word_right_u16(
    ptr: *const u16,
    len: i32,
    pos: i32,
) -> i32 {
    let Some(buf) = (unsafe { aligned_slice(ptr, len) }) else {
        return 0;
    };
    let p = if pos <= 0 {
        0
    } else {
        (pos as usize).min(buf.len())
    };
    word_right_u16(buf, p) as i32
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_ui_text_truncate_u16(
    ptr: *const u16,
    len: i32,
    room: i32,
) -> i32 {
    if room <= 0 {
        return 0;
    }
    let Some(buf) = (unsafe { aligned_slice(ptr, len) }) else {
        return 0;
    };
    truncate_u16_fit(buf, room as usize) as i32
}

/// The number typed as the UTF-8 `ptr`/`len`, from `lo` to `hi`, into `out`: 1 as typed, 2 brought to an end of the range, 0 (and
/// nothing written) when it is no number.
///
/// # Safety
/// `ptr` must be valid for reads of `len` bytes, `out` for a write of one double, for the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_ui_typed_number(ptr: *const u8, len: usize, lo: f64, hi: f64, out: *mut f64) -> u8 {
    let Ok(text) = core::str::from_utf8(unsafe { crate::bytes_from_raw(ptr, len) }) else { return 0 };
    let (v, code) = match cx_core::ui::typed_number::typed_number(text, lo, hi) {
        cx_core::ui::typed_number::Typed::Not => return 0,
        cx_core::ui::typed_number::Typed::As(v) => (v, 1),
        cx_core::ui::typed_number::Typed::Cut(v) => (v, 2),
    };
    if out.is_null() || !out.is_aligned() {
        return 0;
    }
    unsafe { out.write(v) };
    code
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_ui_text_normalize_singleline_u16(
    src: *const u16,
    src_len: i32,
    dst: *mut u16,
    dst_cap: i32,
) -> i32 {
    if src_len < 0 || dst_cap < 0 {
        return -1;
    }
    let sl = src_len as usize;
    let dl = dst_cap as usize;
    let max_n = (isize::MAX as usize) / size_of::<u16>();
    if sl > max_n || dl > max_n {
        return -1;
    }
    if sl > 0 && (src.is_null() || !src.is_aligned()) {
        return -1;
    }
    if dl > 0 && (dst.is_null() || !dst.is_aligned()) {
        return -1;
    }
    if sl > 0
        && dl > 0
        && ranges_overlap(
            src.addr(),
            sl * size_of::<u16>(),
            dst.addr(),
            dl * size_of::<u16>(),
        )
    {
        return -1;
    }
    let s = if sl == 0 {
        &[]
    } else {
        unsafe { core::slice::from_raw_parts(src, sl) }
    };
    let d = if dl == 0 {
        &mut []
    } else {
        unsafe { core::slice::from_raw_parts_mut(dst, dl) }
    };
    normalize_singleline_u16(s, d) as i32
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_ui_text_normalize_multiline_u16(
    src: *const u16,
    src_len: i32,
    dst: *mut u16,
    dst_cap: i32,
) -> i32 {
    if src_len < 0 || dst_cap < 0 {
        return -1;
    }
    let sl = src_len as usize;
    let dl = dst_cap as usize;
    let max_n = (isize::MAX as usize) / size_of::<u16>();
    if sl > max_n || dl > max_n {
        return -1;
    }
    if sl > 0 && (src.is_null() || !src.is_aligned()) {
        return -1;
    }
    if dl > 0 && (dst.is_null() || !dst.is_aligned()) {
        return -1;
    }
    if sl > 0
        && dl > 0
        && ranges_overlap(
            src.addr(),
            sl * size_of::<u16>(),
            dst.addr(),
            dl * size_of::<u16>(),
        )
    {
        return -1;
    }
    let s = if sl == 0 {
        &[]
    } else {
        unsafe { core::slice::from_raw_parts(src, sl) }
    };
    let d = if dl == 0 {
        &mut []
    } else {
        unsafe { core::slice::from_raw_parts_mut(dst, dl) }
    };
    normalize_multiline_u16(s, d) as i32
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_ui_text_sel_bounds(
    anchor: i32,
    caret: i32,
    len: i32,
    out_lo: *mut i32,
    out_hi: *mut i32,
) {
    let n = if len <= 0 { 0 } else { len as usize };
    let a = if anchor <= 0 { 0 } else { anchor as usize };
    let c = if caret <= 0 { 0 } else { caret as usize };
    let (lo, hi) = sel_bounds(a, c, n);
    if !out_lo.is_null() && out_lo.is_aligned() {
        unsafe { *out_lo = lo as i32 };
    }
    if !out_hi.is_null() && out_hi.is_aligned() {
        unsafe { *out_hi = hi as i32 };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_ui_text_paragraph_bounds_u16(
    ptr: *const u16,
    len: i32,
    idx: i32,
    out_start: *mut i32,
    out_end: *mut i32,
) -> u8 {
    let Some(buf) = (unsafe { aligned_slice(ptr, len) }) else {
        return 0;
    };
    if out_start.is_null() || out_end.is_null() || !out_start.is_aligned() || !out_end.is_aligned() {
        return 0;
    }
    let i = if idx <= 0 {
        0
    } else {
        (idx as usize).min(buf.len())
    };
    let (s, e) = paragraph_bounds_u16(buf, i);
    unsafe {
        *out_start = s as i32;
        *out_end = e as i32;
    }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_ui_text_select_word_at_u16(
    ptr: *const u16,
    len: i32,
    idx: i32,
    out_a: *mut i32,
    out_z: *mut i32,
) -> u8 {
    let Some(buf) = (unsafe { aligned_slice(ptr, len) }) else {
        return 0;
    };
    if out_a.is_null() || out_z.is_null() || !out_a.is_aligned() || !out_z.is_aligned() {
        return 0;
    }
    let i = if idx <= 0 { 0 } else { idx as usize };
    let (a, z) = select_word_at_u16(buf, i);
    unsafe {
        *out_a = a as i32;
        *out_z = z as i32;
    }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_ui_text_find_caret_row(
    rows: *const WrapRow,
    count: i32,
    caret: i32,
) -> i32 {
    if count <= 0 {
        return -1;
    }
    let Some(slice) = (unsafe { aligned_slice(rows, count) }) else {
        return -1;
    };
    find_caret_row_entries(slice, caret)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_text_clamp_vertical_row(cur: i32, delta: i32, row_count: i32) -> i32 {
    if row_count <= 0 {
        return 0;
    }
    let c = cur.clamp(0, row_count - 1);
    let d = delta.clamp(-cx_core::ui::widgets::MAX_LAYOUT_PX, cx_core::ui::widgets::MAX_LAYOUT_PX);
    if row_count > cx_core::ui::widgets::MAX_LAYOUT_PX {
        return (c.saturating_add(d)).clamp(0, row_count - 1);
    }
    clamp_vertical_row(c, d, row_count)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_text_clamp_col_in_row(caret: i32, row_start: i32, row_end: i32) -> i32 {
    if row_end <= row_start {
        return 0;
    }
    if row_start >= 0
        && row_end <= cx_core::ui::widgets::MAX_LAYOUT_PX
        && caret >= 0
        && caret <= cx_core::ui::widgets::MAX_LAYOUT_PX
    {
        clamp_col_in_row(caret, row_start, row_end)
    } else {
        (caret - row_start).clamp(0, row_end - row_start)
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_text_ensure_caret_visible(
    caret_row: i32,
    line_h: f32,
    pad: f32,
    view_h: f32,
    cur_offset: f32,
    content_h: f32,
) -> f32 {
    multiline_ensure_caret_visible(caret_row, line_h, pad, view_h, cur_offset, content_h)
}

// ============================================================================
// SelectableText
// ============================================================================

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_sel_is_active(anchor: i32, cursor: i32) -> u8 {
    u8::from(sel_is_active(anchor, cursor))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_ui_sel_range(
    anchor: i32,
    cursor: i32,
    rune_count: i32,
    out_a: *mut i32,
    out_b: *mut i32,
) -> u8 {
    let n = if rune_count < 0 { 0 } else { rune_count };
    let (ok, a, b) = sel_normalized_range(anchor, cursor, n);
    if !out_a.is_null() && out_a.is_aligned() {
        unsafe { *out_a = a };
    }
    if !out_b.is_null() && out_b.is_aligned() {
        unsafe { *out_b = b };
    }
    u8::from(ok)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_ui_sel_row_hit_index(
    edges: *const f32,
    edges_len: i32,
    start: i32,
    count: i32,
    x: f32,
) -> i32 {
    if count <= 0 {
        return start;
    }
    let Some(slice) = (unsafe { aligned_slice(edges, edges_len) }) else {
        return start;
    };
    row_hit_index_f32(slice, start, count as usize, x)
}

// ============================================================================
// CascadeMenu & ContextMenu
// ============================================================================

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_cascade_max_visible(vp_h: f32, item_h: f32, has_back: u8) -> i32 {
    cascade_max_visible_f32(vp_h, item_h, has_back != 0)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_cascade_can_open_child(
    depth: i32,
    level: i32,
    row: i32,
    items_len: i32,
) -> u8 {
    if depth <= 0 || level < 0 || row < 0 || items_len <= 0 {
        return 0;
    }
    u8::from(cascade_can_open_child(
        depth as usize,
        level as usize,
        row as usize,
        items_len as usize,
    ))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_cascade_close_to(depth: i32, level: i32) -> i32 {
    if depth <= 0 {
        return 0;
    }
    let d = (depth as usize).min(cx_core::ui::widgets::CASCADE_MAX_DEPTH);
    cascade_close_to(d, level) as i32
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_ui_cascade_place_level(
    x: f32,
    y: f32,
    w: f32,
    item_count: i32,
    item_h: f32,
    vp_w: f32,
    vp_h: f32,
    has_back: u8,
    out_rect: *mut UiRectF,
) -> u8 {
    if out_rect.is_null() || !out_rect.is_aligned() {
        return 0;
    }
    let rect = cascade_place_level_f32(x, y, w, item_count, item_h, vp_w, vp_h, has_back != 0);
    unsafe { *out_rect = rect };
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_cascade_place_child_x(
    parent_x: f32,
    parent_w: f32,
    child_w: f32,
    vp_w: f32,
) -> f32 {
    cascade_place_child_x_f32(parent_x, parent_w, child_w, vp_w)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_ui_cascade_dwell_reset(st: *mut CascadeDwellState) -> u8 {
    if st.is_null() || !st.is_aligned() {
        return 0;
    }
    unsafe { (*st).reset() };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_ui_cascade_dwell_hover(
    st: *mut CascadeDwellState,
    level: i32,
    row: i32,
) -> u8 {
    if st.is_null() || !st.is_aligned() {
        return 0;
    }
    unsafe { (*st).on_hover(level, row) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_ui_cascade_dwell_tick(
    st: *mut CascadeDwellState,
    now_ms: i64,
    dwell_ms: i64,
    open: u8,
    drill: u8,
    row_drag: u8,
) -> u8 {
    if st.is_null() || !st.is_aligned() {
        return 0;
    }
    let s = unsafe { &mut *st };
    let dwell = dwell_ms.max(0);
    if now_ms < 0 || (s.since_ms != -1 && (s.since_ms < 0 || s.since_ms > now_ms)) {
        // Fallback guard for negative/non-monotonic host ticks.
        if open == 0 || drill != 0 || row_drag != 0 || s.done != 0 || s.level < 0 || s.row < 0 {
            return 0;
        }
        if s.since_ms < 0 {
            s.since_ms = now_ms;
            if dwell > 0 {
                return 0;
            }
        }
        if now_ms.saturating_sub(s.since_ms) < dwell {
            return 0;
        }
        s.done = 1;
        return 1;
    }
    u8::from(s.tick(now_ms, dwell, open != 0, drill != 0, row_drag != 0))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_cascade_step_hover(cur: i32, item_count: i32, down: u8) -> i32 {
    if item_count <= 0 {
        return -1;
    }
    let c = cur.clamp(-1, item_count - 1);
    if item_count > cx_core::ui::widgets::MAX_LAYOUT_PX {
        return if down != 0 {
            if c < 0 || c + 1 >= item_count { 0 } else { c + 1 }
        } else if c <= 0 {
            item_count - 1
        } else {
            c - 1
        };
    }
    cascade_step_hover(c, item_count, down != 0)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_cascade_scroll_hover(
    hover: i32,
    item_h: f32,
    cur_offset: f32,
    list_h: f32,
    content_h: f32,
) -> f32 {
    cascade_scroll_hover_f32(hover, item_h, cur_offset, list_h, content_h)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_cascade_item_at(content_y: f32, item_h: f32, item_count: i32) -> i32 {
    list_item_at_f32(content_y, item_h, item_count)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_cascade_drop_target(
    at: i32,
    press_level: i32,
    drill: u8,
    is_drop_target: u8,
) -> i32 {
    cascade_drop_target_allowed(at, press_level, drill != 0, is_drop_target != 0)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_cascade_drop_gap(content_y: f32, item_h: f32, item_count: i32) -> i32 {
    cascade_drop_gap_f32(content_y, item_h, item_count)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_cascade_takes_key(sdl_key: u32) -> u8 {
    u8::from(cascade_takes_key(sdl_key))
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_ui_cascade_anim(
    now_ms: i64,
    opened_ms: i64,
    anim_ms: i32,
    motion_enabled: u8,
    is_root: u8,
    drill: u8,
    slide_px: f32,
    base_alpha: f32,
    out_alpha: *mut f32,
    out_ox: *mut f32,
    out_oy: *mut f32,
) -> u8 {
    if out_alpha.is_null()
        || out_ox.is_null()
        || out_oy.is_null()
        || !out_alpha.is_aligned()
        || !out_ox.is_aligned()
        || !out_oy.is_aligned()
    {
        return 0;
    }
    let (a, ox, oy) = cascade_anim_f32(
        now_ms,
        opened_ms,
        anim_ms,
        motion_enabled != 0,
        is_root != 0,
        drill != 0,
        slide_px,
        base_alpha,
    );
    unsafe {
        *out_alpha = a;
        *out_ox = ox;
        *out_oy = oy;
    }
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_context_menu_route(
    kind: u8,
    level: i32,
    depth: i32,
    row: i32,
    items_len: i32,
) -> u8 {
    if depth < 0 || items_len < 0 {
        return CASCADE_KIND_NONE;
    }
    context_menu_action_route(kind, level, depth, row, items_len)
}

// ============================================================================
// Dropdown
// ============================================================================

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_ui_dropdown_place(
    n: i32,
    item_h: f32,
    anchor_top: f32,
    anchor_bottom: f32,
    clamp_bottom: f32,
    search: u8,
    out_y: *mut f32,
    out_h: *mut f32,
    out_above: *mut u8,
) -> u8 {
    if out_y.is_null()
        || out_h.is_null()
        || out_above.is_null()
        || !out_y.is_aligned()
        || !out_h.is_aligned()
    {
        return 0;
    }
    let (y, h, above) = dropdown_place_f32(n, item_h, anchor_top, anchor_bottom, clamp_bottom, search != 0);
    unsafe {
        *out_y = y;
        *out_h = h;
        *out_above = u8::from(above);
    }
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_dropdown_initial_scroll(
    selected: i32,
    n: i32,
    item_h: f32,
    list_h: f32,
) -> f32 {
    dropdown_initial_scroll_f32(selected, n, item_h, list_h)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_dropdown_item_at(
    open: u8,
    in_list: u8,
    over_bar: u8,
    content_y: f32,
    item_h: f32,
    shown: i32,
) -> i32 {
    if open == 0 || in_list == 0 || over_bar != 0 {
        return -1;
    }
    list_item_at_f32(content_y, item_h, shown)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_dropdown_filter_char_allowed(cur_len: i32, ch: u16) -> u8 {
    if cur_len < 0 {
        return 0;
    }
    u8::from(dropdown_filter_char_allowed(cur_len as usize, ch))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_dropdown_accept(
    open: u8,
    searching: u8,
    shown: i32,
    first_vis: i32,
    exact_match: i32,
    total_choices: i32,
) -> i32 {
    if total_choices <= 0 {
        return -1;
    }
    let fv = if first_vis >= 0 && first_vis < total_choices {
        first_vis
    } else {
        -1
    };
    let em = if exact_match >= 0 && exact_match < total_choices {
        exact_match
    } else {
        -1
    };
    dropdown_accept_index(open != 0, searching != 0, shown, fv, em, total_choices)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_ui_dropdown_anim(
    elapsed_ticks: i64,
    freq: i64,
    anim_sec: f32,
    opened_above: u8,
    item_h: f32,
    out_slide_y: *mut f32,
    out_anim_a: *mut f32,
) -> u8 {
    if out_slide_y.is_null()
        || out_anim_a.is_null()
        || !out_slide_y.is_aligned()
        || !out_anim_a.is_aligned()
    {
        return 0;
    }
    let (sy, aa) = dropdown_anim_f32(elapsed_ticks, freq, anim_sec, opened_above != 0, item_h);
    unsafe {
        *out_slide_y = sy;
        *out_anim_a = aa;
    }
    1
}

// ============================================================================
// Tooltip
// ============================================================================

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_tooltip_visible(
    hovering: u8,
    now: i64,
    since: i64,
    delay_ticks: i64,
) -> u8 {
    if hovering == 0 {
        return 0;
    }
    if since >= 0 && now >= since && delay_ticks >= 0 {
        u8::from(tooltip_visible(true, now, since, delay_ticks))
    } else {
        u8::from(now.saturating_sub(since) >= delay_ticks)
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_ui_tooltip_alpha(
    st: *const TooltipState,
    now: i64,
    delay_ticks: i64,
    fade_in_ticks: i64,
    fade_out_ticks: i64,
) -> f32 {
    if st.is_null() || !st.is_aligned() {
        return 0.0;
    }
    let s = unsafe { *st };
    tooltip_alpha_f32(s, now, delay_ticks, fade_in_ticks, fade_out_ticks)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_tooltip_hover_since(
    now: i64,
    shown_alpha: f32,
    delay_ticks: i64,
    fade_in_ticks: i64,
) -> i64 {
    tooltip_hover_since(now, shown_alpha, delay_ticks, fade_in_ticks)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_ui_tooltip_tick(shown_at_tick: *mut u8, visible: u8) -> u8 {
    if shown_at_tick.is_null() {
        return 0;
    }
    let mut b = unsafe { *shown_at_tick } != 0;
    let fired = tooltip_tick(&mut b, visible != 0);
    unsafe { *shown_at_tick = u8::from(b) };
    u8::from(fired)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_tooltip_wrap_width(limit: f32, clamp_right: f32, pad: f32) -> f32 {
    tooltip_wrap_width_f32(limit, clamp_right, pad)
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_ui_tooltip_place_box(
    ax: f32,
    atop: f32,
    abottom: f32,
    widest: f32,
    lines: i32,
    lh: f32,
    pad: f32,
    clamp_r: f32,
    clamp_b: f32,
    out_rect: *mut UiRectF,
) -> u8 {
    if out_rect.is_null() || !out_rect.is_aligned() {
        return 0;
    }
    let r = tooltip_place_box_f32(ax, atop, abottom, widest, lines, lh, pad, clamp_r, clamp_b);
    unsafe { *out_rect = r };
    1
}

// ============================================================================
// ScrollColumn
// ============================================================================

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_scroll_max_offset(content_h: f32, h: f32) -> f32 {
    scroll_max_offset_f32(content_h, h)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_scroll_clamp(offset: f32, content_h: f32, h: f32) -> f32 {
    scroll_clamp_f32(offset, content_h, h)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_scroll_travel(
    h: f32,
    thumb_h: f32,
    native: u8,
    bar_w: f32,
    pad_y: f32,
) -> f32 {
    scroll_travel_f32(h, thumb_h, native != 0, bar_w, pad_y)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_scroll_tick_smooth_snap(
    residual: f32,
    dt: f32,
    rate: f32,
    snap: f32,
) -> f32 {
    scroll_tick_smooth_snap_f32(residual, dt, rate, snap)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_scroll_track_h(h: f32, end_inset: f32) -> f32 {
    scroll_track_h_f32(h, end_inset)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_scroll_top_offset(display_off: f32, content_h: f32, h: f32, bottom: u8) -> f32 {
    scroll_top_offset_f32(display_off, content_h, h, bottom != 0)
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_ui_scroll_thumb_track(
    y: f32,
    track_h: f32,
    view_h: f32,
    content_h: f32,
    display_off: f32,
    native: u8,
    bar_w: f32,
    pad_y: f32,
    min_native_thumb: f32,
    min_flat_thumb: f32,
    bottom: u8,
    out_top: *mut f32,
    out_h: *mut f32,
) -> u8 {
    if out_top.is_null() || out_h.is_null() || !out_top.is_aligned() || !out_h.is_aligned() {
        return 0;
    }
    let (vis, top, th) = scroll_thumb_track_f32(
        y,
        track_h,
        view_h,
        content_h,
        display_off,
        native != 0,
        bar_w,
        pad_y,
        min_native_thumb,
        min_flat_thumb,
        bottom != 0,
    );
    unsafe {
        *out_top = top;
        *out_h = th;
    }
    u8::from(vis)
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_ui_scroll_step(
    offset: f32,
    residual: f32,
    content_h: f32,
    h: f32,
    delta: f32,
    smooth: u8,
    cap: f32,
    out_offset: *mut f32,
    out_residual: *mut f32,
) -> u8 {
    if out_offset.is_null()
        || out_residual.is_null()
        || !out_offset.is_aligned()
        || !out_residual.is_aligned()
    {
        return 0;
    }
    let (moved, noff, nres) =
        scroll_step_f32(offset, residual, content_h, h, delta, smooth != 0, cap);
    unsafe {
        *out_offset = noff;
        *out_residual = nres;
    }
    u8::from(moved)
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_ui_scroll_mouse_wheel_anchored(
    offset: f32,
    residual: f32,
    content_h: f32,
    h: f32,
    dy: i32,
    step: f32,
    smooth: u8,
    bottom: u8,
    cap_steps: f32,
    out_offset: *mut f32,
    out_residual: *mut f32,
) -> u8 {
    if out_offset.is_null()
        || out_residual.is_null()
        || !out_offset.is_aligned()
        || !out_residual.is_aligned()
    {
        return 0;
    }
    let (moved, noff, nres) = scroll_mouse_wheel_anchored_f32(
        offset,
        residual,
        content_h,
        h,
        dy,
        step,
        smooth != 0,
        bottom != 0,
        cap_steps,
    );
    unsafe {
        *out_offset = noff;
        *out_residual = nres;
    }
    u8::from(moved)
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn cxrs_ui_scroll_drag_move_ex(
    current: f32,
    grab_off: f32,
    grab_y: f32,
    my: f32,
    content_h: f32,
    h: f32,
    travel: f32,
    bottom: u8,
    hold: u8,
) -> f32 {
    scroll_drag_move_ex_f32(current, grab_off, grab_y, my, content_h, h, travel, bottom != 0, hold != 0)
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn cxrs_ui_scroll_centre(
    py: f32,
    y: f32,
    track_h: f32,
    view_h: f32,
    content_h: f32,
    native: u8,
    bar_w: f32,
    pad_y: f32,
    min_native_thumb: f32,
) -> f32 {
    scroll_centre_f32(py, y, track_h, view_h, content_h, native != 0, bar_w, pad_y, min_native_thumb)
}

// ============================================================================
// Miri-clean unit tests (ABI layout, null/overlap/alignment guards, roundtrips)
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use core::mem::offset_of;
    use cx_core::ui::widgets::{
        CASCADE_KIND_ACTIVATE, KEY_A, KEY_RETURN, MOD_LCTRL, MOD_RALT, TEXT_ACT_NEWLINE,
        TEXT_ACT_NONE, TEXT_ACT_SELECT_ALL,
    };

    #[test]
    fn phase15_slice3_abi_layouts_match_csharp() {
        assert_eq!(size_of::<WrapRow>(), 12);
        assert_eq!(offset_of!(WrapRow, start), 0);
        assert_eq!(offset_of!(WrapRow, end), 4);
        assert_eq!(offset_of!(WrapRow, hard_break), 8);

        assert_eq!(size_of::<CascadeDwellState>(), 24);
        assert_eq!(offset_of!(CascadeDwellState, level), 0);
        assert_eq!(offset_of!(CascadeDwellState, row), 4);
        assert_eq!(offset_of!(CascadeDwellState, since_ms), 8);
        assert_eq!(offset_of!(CascadeDwellState, done), 16);

        assert_eq!(size_of::<TooltipState>(), 24);
        assert_eq!(offset_of!(TooltipState, since), 0);
        assert_eq!(offset_of!(TooltipState, left_at), 8);
        assert_eq!(offset_of!(TooltipState, left_alpha), 16);
        assert_eq!(offset_of!(TooltipState, hovering), 20);
        assert_eq!(offset_of!(TooltipState, shown_at_tick), 21);

        assert_eq!(size_of::<UiRectF>(), 16);
        assert_eq!(offset_of!(UiRectF, x), 0);
        assert_eq!(offset_of!(UiRectF, y), 4);
        assert_eq!(offset_of!(UiRectF, w), 8);
        assert_eq!(offset_of!(UiRectF, h), 12);
    }

    #[test]
    fn phase15_slice3_ffi_roundtrips_and_null_safety() {
        unsafe {
            // TextInput / MultilineTextInput
            let s: [u16; 6] = [b'H' as u16, b'i' as u16, b'\r' as u16, b'\n' as u16, b'x' as u16, b'y' as u16];
            let mut dst = [0u16; 8];
            let n_ml = cxrs_ui_text_normalize_multiline_u16(s.as_ptr(), 6, dst.as_mut_ptr(), 8);
            assert_eq!(n_ml, 5);
            assert_eq!(&dst[..5], &[b'H' as u16, b'i' as u16, b'\n' as u16, b'x' as u16, b'y' as u16]);

            let n_sl = cxrs_ui_text_normalize_singleline_u16(s.as_ptr(), 6, dst.as_mut_ptr(), 8);
            assert_eq!(n_sl, 4);
            assert_eq!(&dst[..4], &[b'H' as u16, b'i' as u16, b'x' as u16, b'y' as u16]);

            assert_eq!(cxrs_ui_text_key_classify(KEY_A, MOD_LCTRL, 0), TEXT_ACT_SELECT_ALL);
            assert_eq!(cxrs_ui_text_key_classify(KEY_A, MOD_LCTRL | MOD_RALT, 0), TEXT_ACT_NONE);
            assert_eq!(cxrs_ui_text_key_classify(KEY_RETURN, 0, 1), TEXT_ACT_NEWLINE);
            assert_eq!(cxrs_ui_text_key_classify(KEY_RETURN, MOD_LCTRL, 1), TEXT_ACT_NONE);

            let rows = [
                WrapRow { start: 0, end: 5, hard_break: 0, _pad: [0; 3] },
                WrapRow { start: 5, end: 10, hard_break: 1, _pad: [0; 3] },
            ];
            assert_eq!(cxrs_ui_text_find_caret_row(rows.as_ptr(), 2, 5), 1);
            assert_eq!(cxrs_ui_text_find_caret_row(core::ptr::null(), 2, 5), -1);

            let mut pa = 0;
            let mut pb = 0;
            assert_eq!(cxrs_ui_text_paragraph_bounds_u16(dst.as_ptr(), 4, 2, &mut pa, &mut pb), 1);
            assert_eq!((pa, pb), (0, 4));
            assert_eq!(cxrs_ui_text_select_word_at_u16(dst.as_ptr(), 4, 1, &mut pa, &mut pb), 1);
            assert_eq!((pa, pb), (0, 4));

            // SelectableText
            let edges = [0.0f32, 6.0, 12.0, 18.0];
            assert_eq!(cxrs_ui_sel_row_hit_index(edges.as_ptr(), 4, 0, 3, 7.0), 1);
            assert_eq!(cxrs_ui_sel_row_hit_index(core::ptr::null(), 4, 5, 3, 7.0), 5);
            let mut ra = 0;
            let mut rb = 0;
            assert_eq!(cxrs_ui_sel_range(5, 1, 8, &mut ra, &mut rb), 1);
            assert_eq!((ra, rb), (1, 5));

            // CascadeMenu & ContextMenu
            let mut rect = UiRectF::default();
            assert_eq!(cxrs_ui_cascade_place_level(1900.0, 1070.0, 120.0, 8, 24.0, 1920.0, 1080.0, 0, &mut rect), 1);
            assert!((rect.x - 1800.0).abs() < 1e-4 && (rect.y - 888.0).abs() < 1e-4);
            assert_eq!(cxrs_ui_cascade_place_level(0.0, 0.0, 10.0, 1, 20.0, 100.0, 100.0, 0, core::ptr::null_mut()), 0);

            let mut dwell = CascadeDwellState::new();
            assert_eq!(cxrs_ui_cascade_dwell_hover(&mut dwell, 0, 2), 1);
            assert_eq!(cxrs_ui_cascade_dwell_tick(&mut dwell, 1000, 250, 1, 0, 0), 0);
            assert_eq!(cxrs_ui_cascade_dwell_tick(&mut dwell, 1250, 250, 1, 0, 0), 1);
            assert_eq!(cxrs_ui_cascade_dwell_tick(&mut dwell, 1500, 250, 1, 0, 0), 0);
            assert_eq!(cxrs_ui_context_menu_route(CASCADE_KIND_ACTIVATE, 0, 1, 2, 4), CASCADE_KIND_ACTIVATE);

            // Dropdown
            let mut dy = 0.0;
            let mut dh = 0.0;
            let mut above = 0u8;
            assert_eq!(cxrs_ui_dropdown_place(27, 24.0, 200.0, 220.0, 300.0, 0, &mut dy, &mut dh, &mut above), 1);
            assert!((dy - 8.0).abs() < 1e-4 && (dh - 192.0).abs() < 1e-4 && above == 1);

            // Tooltip
            let ts = TooltipState { since: 0, left_at: 0, left_alpha: 0.0, hovering: 1, shown_at_tick: 0, _pad: [0; 2] };
            assert!((cxrs_ui_tooltip_alpha(&ts, 600, 500, 200, 400) - 0.5).abs() < 1e-4);
            assert_eq!(cxrs_ui_tooltip_alpha(core::ptr::null(), 600, 500, 200, 400), 0.0);
            let mut shown = 0u8;
            assert_eq!(cxrs_ui_tooltip_tick(&mut shown, 1), 1);
            assert_eq!(cxrs_ui_tooltip_tick(&mut shown, 1), 0);

            // ScrollColumn
            let mut top = 0.0;
            let mut th = 0.0;
            assert_eq!(cxrs_ui_scroll_thumb_track(50.0, 240.0, 240.0, 1440.0, 0.0, 1, 18.0, 2.0, 16.0, 24.0, 0, &mut top, &mut th), 1);
            assert!((top - 70.0).abs() < 1e-4 && (th - 30.0).abs() < 1e-4);
            let mut noff = 0.0;
            let mut nres = 0.0;
            assert_eq!(cxrs_ui_scroll_mouse_wheel_anchored(0.0, 0.0, 1440.0, 240.0, -1, 24.0, 1, 0, 4.0, &mut noff, &mut nres), 1);
            assert!((noff - 24.0).abs() < 1e-4 && (nres + 24.0).abs() < 1e-4);

            // ScrollColumn options: grip-inset track, bottom anchoring, held drag, jump-to-pointer, glide steps.
            assert_eq!(cxrs_ui_scroll_track_h(200.0, 14.0), 186.0);
            assert_eq!(cxrs_ui_scroll_top_offset(200.0, 1000.0, 200.0, 1), 600.0);
            assert_eq!(cxrs_ui_scroll_thumb_track(50.0, 240.0, 240.0, 1440.0, 0.0, 0, 8.0, 2.0, 16.0, 24.0, 1, &mut top, &mut th), 1);
            assert!((top - 250.0).abs() < 1e-4 && (th - 40.0).abs() < 1e-4);
            assert_eq!(cxrs_ui_scroll_thumb_track(50.0, 0.0, 240.0, 1440.0, 0.0, 0, 8.0, 2.0, 16.0, 24.0, 0, &mut top, &mut th), 0);
            assert_eq!(cxrs_ui_scroll_mouse_wheel_anchored(0.0, 0.0, 1440.0, 240.0, 1, 24.0, 0, 1, 4.0, &mut noff, &mut nres), 1);
            assert!((noff - 24.0).abs() < 1e-4 && nres == 0.0);
            assert_eq!(cxrs_ui_scroll_step(0.0, 0.0, 36.0, 6.0, 1.0, 1, f32::INFINITY, &mut noff, &mut nres), 1);
            assert!((noff - 1.0).abs() < 1e-6 && (nres + 1.0).abs() < 1e-6);
            assert_eq!(cxrs_ui_scroll_step(0.0, 0.0, 36.0, 6.0, -1.0, 1, 4.0, &mut noff, &mut nres), 0);
            assert_eq!(cxrs_ui_scroll_drag_move_ex(123.0, 300.0, 100.0, 130.0, 1000.0, 200.0, 0.0, 1, 1), 123.0);
            assert_eq!(cxrs_ui_scroll_drag_move_ex(123.0, 300.0, 100.0, 130.0, 1000.0, 200.0, 0.0, 0, 0), 0.0);
            assert_eq!(cxrs_ui_scroll_centre(400.0, 100.0, 198.0, 6.0, 36.0, 0, 18.0, 2.0, 16.0), 30.0);
            assert_eq!(cxrs_ui_scroll_tick_smooth_snap(0.004, 0.016, 18.0, 0.005), 0.0);
            assert_eq!(cxrs_ui_scroll_thumb_track(0.0, 1.0, 1.0, 2.0, 0.0, 0, 8.0, 2.0, 16.0, 24.0, 0, core::ptr::null_mut(), &mut th), 0);
            assert_eq!(cxrs_ui_scroll_step(0.0, 0.0, 36.0, 6.0, 1.0, 0, 4.0, &mut noff, core::ptr::null_mut()), 0);
            assert_eq!(cxrs_ui_scroll_mouse_wheel_anchored(0.0, 0.0, 36.0, 6.0, 1, 1.0, 0, 0, 4.0, core::ptr::null_mut(), &mut nres), 0);
        }
    }

    #[test]
    fn phase15_slice3_ffi_alignment_and_overlap_guards_miri() {
        unsafe {
            // Misaligned u16 slice pointers rejected safely without UB under Miri.
            let raw_u16 = crate::test_util::MisalignedBuf::<32>::zeroed();
            let mut raw_u16_out = crate::test_util::MisalignedBuf::<32>::zeroed();
            let mut aligned_u16 = [b'a' as u16; 4];

            assert_eq!(cxrs_ui_text_prev_char_u16(raw_u16.ptr::<u16>(), 4, 2), 0);
            assert_eq!(cxrs_ui_text_next_char_u16(raw_u16.ptr::<u16>(), 4, 2), 0);
            assert_eq!(cxrs_ui_text_word_left_u16(raw_u16.ptr::<u16>(), 4, 2), 0);
            assert_eq!(cxrs_ui_text_word_right_u16(raw_u16.ptr::<u16>(), 4, 2), 0);
            assert_eq!(cxrs_ui_text_truncate_u16(raw_u16.ptr::<u16>(), 4, 2), 0);
            assert_eq!(cxrs_ui_text_normalize_singleline_u16(raw_u16.ptr::<u16>(), 4, aligned_u16.as_mut_ptr(), 4), -1);
            assert_eq!(cxrs_ui_text_normalize_singleline_u16(aligned_u16.as_ptr(), 4, raw_u16_out.mut_ptr::<u16>(), 4), -1);
            assert_eq!(cxrs_ui_text_normalize_multiline_u16(raw_u16.ptr::<u16>(), 4, aligned_u16.as_mut_ptr(), 4), -1);
            assert_eq!(cxrs_ui_text_normalize_multiline_u16(aligned_u16.as_ptr(), 4, raw_u16_out.mut_ptr::<u16>(), 4), -1);

            // Overlapping src/dst rejected safely.
            let p = aligned_u16.as_mut_ptr();
            assert_eq!(cxrs_ui_text_normalize_singleline_u16(p.cast_const(), 4, p, 4), -1);
            assert_eq!(cxrs_ui_text_normalize_multiline_u16(p.cast_const(), 4, p.add(1), 3), -1);

            // Misaligned i32/f32/struct pointers rejected safely without UB under Miri.
            let mut raw_i32 = crate::test_util::MisalignedBuf::<16>::zeroed();
            let mut ok_i32 = 0i32;
            assert_eq!(cxrs_ui_text_paragraph_bounds_u16(aligned_u16.as_ptr(), 4, 1, raw_i32.mut_ptr::<i32>(), &mut ok_i32), 0);
            assert_eq!(cxrs_ui_text_select_word_at_u16(aligned_u16.as_ptr(), 4, 1, &mut ok_i32, raw_i32.mut_ptr::<i32>()), 0);

            let raw_rows = crate::test_util::MisalignedBuf::<32>::zeroed();
            assert_eq!(cxrs_ui_text_find_caret_row(raw_rows.ptr::<WrapRow>(), 1, 0), -1);

            let raw_f32 = crate::test_util::MisalignedBuf::<32>::zeroed();
            assert_eq!(cxrs_ui_sel_row_hit_index(raw_f32.ptr::<f32>(), 4, 7, 3, 1.0), 7);

            let mut raw_rect = crate::test_util::MisalignedBuf::<32>::zeroed();
            assert_eq!(cxrs_ui_cascade_place_level(0.0, 0.0, 100.0, 4, 20.0, 800.0, 600.0, 0, raw_rect.mut_ptr::<UiRectF>()), 0);
            assert_eq!(cxrs_ui_tooltip_place_box(0.0, 0.0, 20.0, 50.0, 1, 20.0, 4.0, 800.0, 600.0, raw_rect.mut_ptr::<UiRectF>()), 0);

            let mut raw_dwell = crate::test_util::MisalignedBuf::<32>::zeroed();
            assert_eq!(cxrs_ui_cascade_dwell_reset(raw_dwell.mut_ptr::<CascadeDwellState>()), 0);
            assert_eq!(cxrs_ui_cascade_dwell_hover(raw_dwell.mut_ptr::<CascadeDwellState>(), 0, 1), 0);
            assert_eq!(cxrs_ui_cascade_dwell_tick(raw_dwell.mut_ptr::<CascadeDwellState>(), 100, 10, 1, 0, 0), 0);

            let mut raw_f32_out = crate::test_util::MisalignedBuf::<16>::zeroed();
            let mut ok_f32 = 0.0f32;
            let mut ok_u8 = 0u8;
            assert_eq!(cxrs_ui_cascade_anim(100, 0, 50, 1, 1, 0, 8.0, 1.0, raw_f32_out.mut_ptr::<f32>(), &mut ok_f32, &mut ok_f32), 0);
            assert_eq!(cxrs_ui_dropdown_place(5, 20.0, 100.0, 120.0, 500.0, 0, raw_f32_out.mut_ptr::<f32>(), &mut ok_f32, &mut ok_u8), 0);
            assert_eq!(cxrs_ui_dropdown_anim(10, 1000, 0.1, 0, 20.0, raw_f32_out.mut_ptr::<f32>(), &mut ok_f32), 0);
            assert_eq!(cxrs_ui_scroll_thumb_track(0.0, 100.0, 100.0, 500.0, 0.0, 0, 8.0, 2.0, 16.0, 24.0, 0, raw_f32_out.mut_ptr::<f32>(), &mut ok_f32), 0);
            assert_eq!(cxrs_ui_scroll_step(0.0, 0.0, 500.0, 100.0, 20.0, 0, 80.0, &mut ok_f32, raw_f32_out.mut_ptr::<f32>()), 0);
            assert_eq!(cxrs_ui_scroll_mouse_wheel_anchored(0.0, 0.0, 500.0, 100.0, -1, 20.0, 0, 1, 4.0, raw_f32_out.mut_ptr::<f32>(), &mut ok_f32), 0);

            let raw_tip = crate::test_util::MisalignedBuf::<32>::zeroed();
            assert_eq!(cxrs_ui_tooltip_alpha(raw_tip.ptr::<TooltipState>(), 100, 50, 20, 40), 0.0);
        }
    }
}
