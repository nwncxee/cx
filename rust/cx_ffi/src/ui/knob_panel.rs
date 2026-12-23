//! Phase 15 Slice 5 FFI exports: Settings Panel (`KnobPanel` + `KnobPanelService`), backed by
//! Verus-verified `cx_core::knob_panel_core` and live `cx_host::services::knob_panel` (`cx_host::knobs`).

use core::mem::size_of;

use cx_core::ui::knob_panel::{
    AnimStepOut, ClipRectI32, EditCursorState, EditInsertPlan, FacePxOut, KeyCaptureState,
    KeyCaptureStep, WindowMeasureOut, accordion_toggle, accordion_visible_rows,
    alloy_banner_clickable, alloy_disabled_for_rows, alloy_row_badge, alloy_ui_state, anim_step,
    anim_toggle_step, build_show_sig, can_reset_dot, cat_content_y_f32, cat_hit_f32,
    clamp_scroll_units, clamp_sub_index, content_alpha_permille, ease_out_cubic_permille,
    edit_begin, edit_clear, edit_delete_selection, edit_insert_plan, edit_key_dispatch,
    edit_move_end, edit_move_home, edit_move_left, edit_move_right, edit_select_all,
    first_matching_index, fuzzy_match_score, group_shown_in_panel, has_alloy_divider,
    is_modifier_key, is_window_active, keep_adding_scroll_units, key_capture_begin,
    key_capture_confirm, key_capture_dismiss_click, key_capture_on_choose, key_capture_on_key,
    key_capture_on_mouse_button, key_capture_poll_held_modifier, key_capture_stop,
    knob_is_resettable, knob_needs_restart, knob_shown_in_panel, label_width_f32, lerp_f32,
    mod_bit_of, native_column_scale, nav_hit_f32, pack_rgba_channel, panel_contains_f32,
    panel_shown_h, query_matches_fields_blob, rect_contains_f32, resolve_show_sub,
    route_category_click, row_art_clip_rect, row_has_restart_badge, row_height_f32, row_hit_index,
    row_is_greyed, search_clear_should_restore, show_if_allows, show_sig_byte,
    slider_from_permille, slider_norm_f32, slider_norm_i32_f32, slider_norm_permille,
    slider_snap_f32, slider_snap_i32, slider_step_i32, slider_x_to_norm_f32, strips_stale,
    unpack_rgba_channel, window_fit_face_px, window_measure,
};
use cx_host::services::ui::knob_panel as host_kp;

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
fn sanitize_key_state(s: KeyCaptureState) -> KeyCaptureState {
    let phase = if s.phase > cx_core::ui::knob_panel::KEY_PHASE_WARNING {
        cx_core::ui::knob_panel::KEY_PHASE_IDLE
    } else {
        s.phase
    };
    let allow_chords = u8::from(s.allow_chords != 0);
    let keys_only = u8::from(s.keys_only != 0);
    let (held_mod_mask, last_held_mod_key) = if phase == cx_core::ui::knob_panel::KEY_PHASE_IDLE {
        (0, 0)
    } else {
        (
            s.held_mod_mask & cx_core::ui::knob_panel::CHORD_MOD_MASK,
            s.last_held_mod_key,
        )
    };
    KeyCaptureState {
        phase,
        allow_chords,
        keys_only,
        _pad: 0,
        held_mod_mask,
        last_held_mod_key,
    }
}

#[inline]
fn sanitize_edit_state(s: EditCursorState) -> EditCursorState {
    let max_len = s.max_len.min(cx_core::ui::knob_panel::EDIT_MAX_LEN);
    let len = s.len.min(max_len);
    let caret = s.caret.min(len);
    let anchor = s.anchor.min(len);
    EditCursorState {
        len,
        caret,
        anchor,
        max_len,
    }
}

// ---------------------------------------------------------------------------
// Domain 1: Category / Alloy / Submenu routing
// ---------------------------------------------------------------------------

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_kp_alloy_ui_state(
    has_knob: u8,
    live_on: u8,
    boot_on: u8,
    rt_active: u8,
    rt_incapable: u8,
) -> u8 {
    alloy_ui_state(
        has_knob != 0,
        live_on != 0,
        boot_on != 0,
        rt_active != 0,
        rt_incapable != 0,
    )
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_kp_alloy_ui_state_live(
    has_rt: u8,
    rt_active: u8,
    rt_incapable: u8,
) -> u8 {
    host_kp::alloy_ui_state_from_store(has_rt != 0, rt_active != 0, rt_incapable != 0)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_kp_alloy_disabled_for_rows(has_knob: u8, live_on: u8, ui_state: u8) -> u8 {
    u8::from(alloy_disabled_for_rows(
        has_knob != 0,
        live_on != 0,
        ui_state,
    ))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_kp_alloy_banner_clickable(ui_state: u8) -> u8 {
    u8::from(alloy_banner_clickable(ui_state))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_kp_alloy_row_badge(alloy_dep: u8, in_alloy_cat: u8) -> u8 {
    alloy_row_badge(alloy_dep, in_alloy_cat != 0)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_kp_has_alloy_divider(has_source: u8, alloy_cat_idx: i32) -> u8 {
    u8::from(has_alloy_divider(has_source != 0, alloy_cat_idx))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_kp_clamp_sub_index(sub: i32, sub_len: i32) -> i32 {
    if sub_len <= 0 {
        -1
    } else {
        clamp_sub_index(sub, sub_len as usize)
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_kp_resolve_show_sub(primary_idx: i32, fallback_idx: i32, sub_len: i32) -> i32 {
    if sub_len <= 0 {
        -1
    } else {
        resolve_show_sub(primary_idx, fallback_idx, sub_len as usize)
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_kp_route_category_click(
    clicked: i32,
    current: i32,
    cat_len: i32,
    has_callback: u8,
) -> i32 {
    if cat_len <= 0 {
        -1
    } else {
        route_category_click(clicked, current, cat_len as usize, has_callback != 0)
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_kp_cat_content_y(
    i: i32,
    em: f32,
    nav_h: f32,
    has_divider: u8,
    alloy_idx: i32,
    divider_h: f32,
) -> f32 {
    cat_content_y_f32(i, em, nav_h, has_divider != 0, alloy_idx, divider_h)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_kp_cat_hit(
    cy: f32,
    em: f32,
    nav_h: f32,
    cat_len: i32,
    has_divider: u8,
    alloy_idx: i32,
    divider_h: f32,
) -> i32 {
    cat_hit_f32(cy, em, nav_h, cat_len, has_divider != 0, alloy_idx, divider_h)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_kp_nav_hit(cy: f32, em: f32, nav_h: f32, count: i32) -> i32 {
    nav_hit_f32(cy, em, nav_h, count)
}

// ---------------------------------------------------------------------------
// Domain 2: Search matching & scoring
// ---------------------------------------------------------------------------

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_kp_query_matches_fields(
    query: *const u8,
    query_len: i32,
    fields_blob: *const u8,
    fields_len: i32,
) -> u8 {
    if query_len < 0 || fields_len < 0 {
        return 0;
    }
    let q = unsafe { crate::bytes_from_raw(query, query_len as usize) };
    let f = unsafe { crate::bytes_from_raw(fields_blob, fields_len as usize) };
    u8::from(query_matches_fields_blob(q, f))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_kp_fuzzy_score(
    needle: *const u8,
    needle_len: i32,
    haystack: *const u8,
    haystack_len: i32,
) -> i32 {
    if needle_len <= 0 || haystack_len <= 0 {
        return 0;
    }
    let nlen = (needle_len as usize).min(cx_core::ui::knob_panel::MAX_SEARCH_NEEDLE);
    let n = unsafe { crate::bytes_from_raw(needle, nlen) };
    let h = unsafe { crate::bytes_from_raw(haystack, haystack_len as usize) };
    fuzzy_match_score(n, h)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_kp_first_matching_index(counts: *const i32, len: i32) -> i32 {
    if counts.is_null() || len <= 0 || !counts.is_aligned() {
        return -1;
    }
    let n = len as usize;
    if n > (isize::MAX as usize) / size_of::<i32>() {
        return -1;
    }
    let slice = unsafe { core::slice::from_raw_parts(counts, n) };
    first_matching_index(slice)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_kp_search_clear_should_restore(
    interacted: u8,
    match_count: i32,
    saved_cat: i32,
    cat_len: i32,
) -> u8 {
    if cat_len <= 0 {
        return 0;
    }
    u8::from(search_clear_should_restore(
        interacted != 0,
        match_count,
        saved_cat,
        cat_len as usize,
    ))
}

// ---------------------------------------------------------------------------
// Domain 3: ShowIf / restart / greying / off-default dot / confirm windows
// ---------------------------------------------------------------------------

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_kp_show_if_allows(has_show_if: u8, pred_ok: u8) -> u8 {
    u8::from(show_if_allows(has_show_if != 0, pred_ok != 0))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_kp_knob_shown_in_panel(tier: u8, has_show_if: u8, pred_ok: u8) -> u8 {
    u8::from(knob_shown_in_panel(tier, has_show_if != 0, pred_ok != 0))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_kp_group_shown(
    own_surface: u8,
    has_status: u8,
    has_user_or_adv: u8,
) -> u8 {
    u8::from(group_shown_in_panel(
        own_surface != 0,
        has_status != 0,
        has_user_or_adv != 0,
    ))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_kp_row_has_restart_badge(effect: u8, kind: u8) -> u8 {
    u8::from(row_has_restart_badge(effect, kind))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_kp_knob_needs_restart(effect: u8, boot_moved: u8, tier: u8) -> u8 {
    u8::from(knob_needs_restart(effect, boot_moved != 0, tier))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_kp_knob_is_resettable(kind: u8) -> u8 {
    u8::from(knob_is_resettable(kind))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_kp_row_is_greyed(
    kind: u8,
    row_kind: u8,
    has_knob: u8,
    is_master: u8,
    disabled: u8,
    enforced: u8,
    alloy_dep: u8,
    alloy_disabled: u8,
    button_enabled: u8,
    slot_off: u8,
) -> u8 {
    u8::from(row_is_greyed(
        kind,
        row_kind,
        has_knob != 0,
        is_master != 0,
        disabled != 0,
        enforced != 0,
        alloy_dep,
        alloy_disabled != 0,
        button_enabled != 0,
        slot_off != 0,
    ))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_kp_can_reset_dot(
    row_kind: u8,
    has_knob: u8,
    is_default: u8,
    greyed: u8,
) -> u8 {
    u8::from(can_reset_dot(
        row_kind,
        has_knob != 0,
        is_default != 0,
        greyed != 0,
    ))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_kp_is_window_active(
    armed: u8,
    now_ticks: i64,
    armed_at_ticks: i64,
    window_ticks: i64,
) -> u8 {
    u8::from(is_window_active(
        armed != 0,
        now_ticks,
        armed_at_ticks,
        window_ticks,
    ))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_kp_show_sig_byte(has_show_if: u8, pred_ok: u8) -> u8 {
    show_sig_byte(has_show_if != 0, pred_ok != 0)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_kp_build_show_sig(
    flags: *const u8,
    flags_len: i32,
    out_buf: *mut u8,
    out_cap: i32,
) -> i32 {
    if flags_len <= 0 || out_cap <= 0 || flags.is_null() || out_buf.is_null() {
        return 0;
    }
    let flen = flags_len as usize;
    let ocap = out_cap as usize;
    if ranges_overlap(flags.addr(), flen, out_buf.addr(), ocap) {
        return 0;
    }
    let f = unsafe { crate::bytes_from_raw(flags, flen) };
    let o = unsafe { crate::bytes_from_raw_mut(out_buf, ocap) };
    build_show_sig(f, o) as i32
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_kp_strips_stale(
    live_flags: *const u8,
    was_off_flags: *const u8,
    len: i32,
) -> u8 {
    if len <= 0 || live_flags.is_null() || was_off_flags.is_null() {
        return 0;
    }
    let n = len as usize;
    let live = unsafe { crate::bytes_from_raw(live_flags, n) };
    let was = unsafe { crate::bytes_from_raw(was_off_flags, n) };
    u8::from(strips_stale(live, was))
}

// ---------------------------------------------------------------------------
// Domain 4: Slider / RGBA channel / Inline edit state machine
// ---------------------------------------------------------------------------

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_kp_unpack_rgba_channel(rgba: u32, channel: i32) -> u8 {
    unpack_rgba_channel(rgba, channel)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_kp_pack_rgba_channel(rgba: u32, channel: i32, value: i32) -> u32 {
    pack_rgba_channel(rgba, channel, value)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_kp_slider_norm_f32(val: f32, min: f32, max: f32, tapered: u8) -> f32 {
    slider_norm_f32(val, min, max, tapered != 0)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_kp_slider_norm_i32(val: i32, min: i32, max: i32) -> f32 {
    slider_norm_i32_f32(val, min, max)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_kp_slider_x_to_norm(mx: f32, x0: f32, x1: f32) -> f32 {
    slider_x_to_norm_f32(mx, x0, x1)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_kp_slider_snap_f32(norm: f32, min: f32, max: f32, step: f32, tapered: u8) -> f32 {
    slider_snap_f32(norm, min, max, step, tapered != 0)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_kp_slider_snap_i32(norm: f32, min: i32, max: i32, step: i32) -> i32 {
    slider_snap_i32(norm, min, max, step)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_kp_slider_norm_permille(val: i32, min: i32, max: i32) -> i32 {
    let mn = min.clamp(-1_000_000, 1_000_000);
    let mx = max.clamp(-1_000_000, 1_000_000);
    slider_norm_permille(val, mn, mx)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_kp_slider_from_permille(permille: i32, min: i32, max: i32, step: i32) -> i32 {
    let mn = min.clamp(-1_000_000, 1_000_000);
    let mx = max.clamp(mn, 1_000_000);
    let st = step.clamp(0, 1_000_000);
    slider_from_permille(permille, mn, mx, st)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_kp_slider_step_i32(val: i32, min: i32, max: i32, step: i32) -> i32 {
    let mn = min.clamp(-1_000_000, 1_000_000);
    let mx = max.clamp(mn, 1_000_000);
    let st = step.clamp(0, 1_000_000);
    slider_step_i32(val, mn, mx, st)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_kp_lerp_f32(a: f32, b: f32, t: f32) -> f32 {
    lerp_f32(a, b, t)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_kp_edit_begin(
    seed_len: u32,
    max_len: u32,
    out: *mut EditCursorState,
) -> u8 {
    if out.is_null() || !out.is_aligned() {
        return 0;
    }
    unsafe { *out = edit_begin(seed_len, max_len) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_kp_edit_clear(out: *mut EditCursorState) -> u8 {
    if out.is_null() || !out.is_aligned() {
        return 0;
    }
    unsafe { *out = edit_clear() };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_kp_edit_delete_selection(st: *mut EditCursorState) -> u8 {
    if st.is_null() || !st.is_aligned() {
        return 0;
    }
    let cur = sanitize_edit_state(unsafe { *st });
    let (next, deleted) = edit_delete_selection(cur);
    unsafe { *st = next };
    u8::from(deleted)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_kp_edit_select_all(st: *mut EditCursorState) -> u8 {
    if st.is_null() || !st.is_aligned() {
        return 0;
    }
    let cur = sanitize_edit_state(unsafe { *st });
    unsafe { *st = edit_select_all(cur) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_kp_edit_move_home(st: *mut EditCursorState, shift: u8) -> u8 {
    if st.is_null() || !st.is_aligned() {
        return 0;
    }
    let cur = sanitize_edit_state(unsafe { *st });
    unsafe { *st = edit_move_home(cur, shift != 0) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_kp_edit_move_end(st: *mut EditCursorState, shift: u8) -> u8 {
    if st.is_null() || !st.is_aligned() {
        return 0;
    }
    let cur = sanitize_edit_state(unsafe { *st });
    unsafe { *st = edit_move_end(cur, shift != 0) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_kp_edit_move_left(
    st: *mut EditCursorState,
    shift: u8,
    target: u32,
) -> u8 {
    if st.is_null() || !st.is_aligned() {
        return 0;
    }
    let cur = sanitize_edit_state(unsafe { *st });
    unsafe { *st = edit_move_left(cur, shift != 0, target) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_kp_edit_move_right(
    st: *mut EditCursorState,
    shift: u8,
    target: u32,
) -> u8 {
    if st.is_null() || !st.is_aligned() {
        return 0;
    }
    let cur = sanitize_edit_state(unsafe { *st });
    unsafe { *st = edit_move_right(cur, shift != 0, target) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_kp_edit_insert_plan(
    st: *const EditCursorState,
    clean_len: u32,
    out: *mut EditInsertPlan,
) -> u8 {
    if st.is_null() || out.is_null() || !st.is_aligned() || !out.is_aligned() {
        return 0;
    }
    let cur = sanitize_edit_state(unsafe { *st });
    unsafe { *out = edit_insert_plan(cur, clean_len) };
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_kp_edit_key_dispatch(
    panel_open: u8,
    has_key_wait: u8,
    has_search_box: u8,
    search_focused: u8,
    has_edit_row: u8,
    drop_open: u8,
    drop_searching: u8,
    search_active: u8,
    is_key_bind_row: u8,
    sdl_key: u32,
    sdl_mods: i32,
) -> u8 {
    edit_key_dispatch(
        panel_open != 0,
        has_key_wait != 0,
        has_search_box != 0,
        search_focused != 0,
        has_edit_row != 0,
        drop_open != 0,
        drop_searching != 0,
        search_active != 0,
        is_key_bind_row != 0,
        sdl_key,
        sdl_mods,
    )
}

// ---------------------------------------------------------------------------
// Domain 5: KeyRow capture state machine
// ---------------------------------------------------------------------------

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_kp_is_modifier_key(code: i32) -> u8 {
    u8::from(is_modifier_key(code))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_kp_mod_bit_of(sdl_key: i32) -> i32 {
    mod_bit_of(sdl_key)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_kp_key_capture_begin(
    allow_chords: u8,
    keys_only: u8,
    out: *mut KeyCaptureState,
) -> u8 {
    if out.is_null() || !out.is_aligned() {
        return 0;
    }
    unsafe { *out = key_capture_begin(allow_chords != 0, keys_only != 0) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_kp_key_capture_stop(
    st: *const KeyCaptureState,
    out: *mut KeyCaptureStep,
) -> u8 {
    if st.is_null() || out.is_null() || !st.is_aligned() || !out.is_aligned() {
        return 0;
    }
    let cur = sanitize_key_state(unsafe { *st });
    unsafe { *out = key_capture_stop(cur) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_kp_key_capture_on_key(
    st: *const KeyCaptureState,
    sdl_key: u32,
    sdl_mods: i32,
    out: *mut KeyCaptureStep,
) -> u8 {
    if st.is_null() || out.is_null() || !st.is_aligned() || !out.is_aligned() {
        return 0;
    }
    let cur = sanitize_key_state(unsafe { *st });
    unsafe { *out = key_capture_on_key(cur, sdl_key, sdl_mods) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_kp_key_capture_on_mouse_button(
    st: *const KeyCaptureState,
    code: i32,
    sdl_mods: i32,
    out: *mut KeyCaptureStep,
) -> u8 {
    if st.is_null() || out.is_null() || !st.is_aligned() || !out.is_aligned() {
        return 0;
    }
    let cur = sanitize_key_state(unsafe { *st });
    unsafe { *out = key_capture_on_mouse_button(cur, code, sdl_mods) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_kp_key_capture_poll_held_mod(
    st: *mut KeyCaptureState,
    live_sdl_mods: i32,
) -> i32 {
    if st.is_null() || !st.is_aligned() {
        return 0;
    }
    let cur = sanitize_key_state(unsafe { *st });
    let (next, bare) = key_capture_poll_held_modifier(cur, live_sdl_mods);
    unsafe { *st = next };
    bare
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_kp_key_capture_on_choose(
    st: *mut KeyCaptureState,
    has_clash: u8,
) -> u8 {
    if st.is_null() || !st.is_aligned() {
        return 0;
    }
    let cur = sanitize_key_state(unsafe { *st });
    let (next, act) = key_capture_on_choose(cur, has_clash != 0);
    unsafe { *st = next };
    act
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_kp_key_capture_confirm(st: *mut KeyCaptureState) -> u8 {
    if st.is_null() || !st.is_aligned() {
        return 0;
    }
    let cur = sanitize_key_state(unsafe { *st });
    let (next, commit) = key_capture_confirm(cur);
    unsafe { *st = next };
    u8::from(commit)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_kp_key_capture_dismiss_click(st: *mut KeyCaptureState) -> u8 {
    if st.is_null() || !st.is_aligned() {
        return 0;
    }
    let cur = sanitize_key_state(unsafe { *st });
    let (next, warned) = key_capture_dismiss_click(cur);
    unsafe { *st = next };
    u8::from(warned)
}

// ---------------------------------------------------------------------------
// Domain 6: Accordion, animation, layout metrics, scroll & host service
// ---------------------------------------------------------------------------

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_kp_ease_out_cubic_permille(u_permille: i32) -> i32 {
    ease_out_cubic_permille(u_permille.clamp(0, 1000))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_kp_content_alpha_permille(u_permille: i32) -> i32 {
    content_alpha_permille(u_permille.clamp(0, 1000))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_kp_accordion_toggle(was_open: u8) -> u8 {
    u8::from(accordion_toggle(was_open != 0))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_kp_accordion_visible_rows(open: u8, child_count: i32) -> i32 {
    if child_count < 0 {
        return 1;
    }
    accordion_visible_rows(open != 0, (child_count as usize).min((i32::MAX - 1) as usize)) as i32
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_kp_clamp_scroll_units(offset: i32, content_h: i32, view_h: i32) -> i32 {
    clamp_scroll_units(offset, content_h.max(0), view_h.max(0))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_kp_keep_adding_scroll_units(
    row_top: i32,
    row_h: i32,
    cur_offset: i32,
    view_h: i32,
    content_h: i32,
) -> i32 {
    keep_adding_scroll_units(
        row_top.clamp(0, 100_000_000),
        row_h.clamp(0, 100_000_000),
        cur_offset.clamp(0, 100_000_000),
        view_h.clamp(0, 100_000_000),
        content_h.clamp(0, 100_000_000),
    )
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_kp_row_hit_index(
    tops: *const i32,
    heights: *const i32,
    len: i32,
    cy: i32,
) -> i32 {
    if len <= 0 || tops.is_null() || heights.is_null() || !tops.is_aligned() || !heights.is_aligned()
    {
        return -1;
    }
    let n = len as usize;
    if n > (isize::MAX as usize) / size_of::<i32>() {
        return -1;
    }
    let ts = unsafe { core::slice::from_raw_parts(tops, n) };
    let hs = unsafe { core::slice::from_raw_parts(heights, n) };
    // Guard against integer overflow when caller supplies extreme heights.
    for i in 0..n {
        if ts[i] < -100_000_000 || ts[i] > 100_000_000 || hs[i] < 0 || hs[i] > 100_000_000 {
            return -1;
        }
    }
    row_hit_index(ts, hs, cy)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_kp_row_height(
    label_lines: i32,
    help_lines: i32,
    adv: u8,
    master: u8,
    em: f32,
    body_lh: f32,
    small_lh: f32,
) -> f32 {
    row_height_f32(
        label_lines,
        help_lines,
        adv != 0,
        master != 0,
        em,
        body_lh,
        small_lh,
    )
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_kp_label_width(
    list_inner_w: f32,
    ctl_kind: u8,
    ctl_w: f32,
    control_col_w: f32,
    gap: f32,
    extra_w: f32,
    master: u8,
    in_accordion: u8,
    em: f32,
) -> f32 {
    label_width_f32(
        list_inner_w,
        ctl_kind,
        ctl_w,
        control_col_w,
        gap,
        extra_w,
        master != 0,
        in_accordion != 0,
        em,
    )
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_kp_window_fit_face_px(
    vp_w: f32,
    vp_h: f32,
    scale: f32,
    w_frac: f32,
    h_frac: f32,
    cat_frac: f32,
    sub_frac: f32,
    min_px: f32,
    max_px: f32,
    out: *mut FacePxOut,
) -> u8 {
    if out.is_null() || !out.is_aligned() {
        return 0;
    }
    unsafe {
        *out = window_fit_face_px(
            vp_w, vp_h, scale, w_frac, h_frac, cat_frac, sub_frac, min_px, max_px,
        );
    }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_kp_window_measure(
    vp_w: f32,
    vp_h: f32,
    em: f32,
    w_frac: f32,
    h_frac: f32,
    cat_frac: f32,
    sub_frac: f32,
    out: *mut WindowMeasureOut,
) -> u8 {
    if out.is_null() || !out.is_aligned() {
        return 0;
    }
    unsafe { *out = window_measure(vp_w, vp_h, em, w_frac, h_frac, cat_frac, sub_frac) };
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_kp_panel_shown_h(collapsed: u8, header_h: f32, full_h: f32) -> f32 {
    panel_shown_h(collapsed != 0, header_h, full_h)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_kp_panel_contains(
    open: u8,
    mx: f32,
    my: f32,
    x: f32,
    y: f32,
    w: f32,
    shown_h: f32,
    drop_contains: u8,
) -> u8 {
    u8::from(panel_contains_f32(
        open != 0,
        mx,
        my,
        x,
        y,
        w,
        shown_h,
        drop_contains != 0,
    ))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_kp_rect_contains(
    mx: f32,
    my: f32,
    x0: f32,
    x1: f32,
    y0: f32,
    y1: f32,
) -> u8 {
    u8::from(rect_contains_f32(mx, my, x0, x1, y0, y1))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_kp_peek_starts(
    open: u8,
    shown: u8,
    collapsed: u8,
    typing: u8,
    peeking: u8,
    bound_key: i32,
    sdl_key: u32,
    mods_match: u8,
) -> u8 {
    u8::from(cx_core::ui::knob_panel::peek_starts(
        open != 0,
        shown != 0,
        collapsed != 0,
        typing != 0,
        peeking != 0,
        bound_key,
        sdl_key,
        mods_match != 0,
    ))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_kp_peek_holds(peeking: u8, open: u8, shown: u8, collapsed: u8, sdl_key: i32) -> u8 {
    let down = peeking != 0 && host_kp::peek_key_down(sdl_key);
    u8::from(cx_core::ui::knob_panel::peek_holds(peeking != 0, open != 0, shown != 0, collapsed != 0, down))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_kp_peek_eats(peeking: u8, open: u8, bound_key: i32, sdl_key: u32) -> u8 {
    u8::from(cx_core::ui::knob_panel::peek_eats(peeking != 0, open != 0, bound_key, sdl_key))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_kp_see_through_step(current: f32, on: u8, dt: f32, sec: f32) -> f32 {
    cx_core::ui::knob_panel::see_through_step(current, on != 0, dt, sec)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_kp_anim_toggle_step(
    seeded: u8,
    current: f32,
    on: u8,
    dt: f32,
    rate: f32,
) -> f32 {
    anim_toggle_step(seeded != 0, current, on != 0, dt, rate)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_kp_anim_step(
    now_ticks: i64,
    last_tick: i64,
    freq: i64,
    smooth_scroll_enabled: u8,
    content_start: i64,
    fade_sec: f32,
    em: f32,
    nav_rate: f32,
    has_cat: u8,
    target_cat: f32,
    cur_cat_y: f32,
    has_sub: u8,
    target_sub: f32,
    cur_sub_y: f32,
    has_alloy_dock: u8,
    alloy_on: u8,
    cur_alloy_t: f32,
    toggle_rate: f32,
    out: *mut AnimStepOut,
) -> u8 {
    if out.is_null() || !out.is_aligned() {
        return 0;
    }
    unsafe {
        *out = anim_step(
            now_ticks,
            last_tick,
            freq,
            smooth_scroll_enabled != 0,
            content_start,
            fade_sec,
            em,
            nav_rate,
            has_cat != 0,
            target_cat,
            cur_cat_y,
            has_sub != 0,
            target_sub,
            cur_sub_y,
            has_alloy_dock != 0,
            alloy_on != 0,
            cur_alloy_t,
            toggle_rate,
        );
    }
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_kp_native_column_scale(em: f32) -> f32 {
    native_column_scale(em)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_kp_row_art_clip_rect(
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    out: *mut ClipRectI32,
) -> u8 {
    if out.is_null() || !out.is_aligned() {
        return 0;
    }
    unsafe { *out = row_art_clip_rect(x, y, w, h) };
    1
}

// ---------------------------------------------------------------------------
// Host service & live `cx_host::knobs` store exports
// ---------------------------------------------------------------------------

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_kp_service_visible(in_game: u8, at_main_menu: u8, options_open: u8) -> u8 {
    u8::from(host_kp::service_visible(
        in_game != 0,
        at_main_menu != 0,
        options_open != 0,
    ))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_kp_service_step_surface(in_module: u8, at_main_menu: u8) -> u8 {
    u8::from(host_kp::service_step_surface(
        in_module != 0,
        at_main_menu != 0,
    ))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_kp_service_record_faces(body_px: f32, small_px: f32, atlas_epoch: i32) {
    host_kp::service_record_faces(body_px, small_px, atlas_epoch);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_kp_service_needs_refit(
    vp_w: i32,
    vp_h: i32,
    panel_vp_w: f32,
    panel_vp_h: f32,
    want_body: f32,
    want_small: f32,
    out_face: *mut u8,
    out_vp: *mut u8,
) -> u8 {
    if out_face.is_null() || out_vp.is_null() {
        return 0;
    }
    let (face, vp) = host_kp::service_needs_refit(
        vp_w, vp_h, panel_vp_w, panel_vp_h, want_body, want_small,
    );
    unsafe {
        *out_face = u8::from(face);
        *out_vp = u8::from(vp);
    }
    u8::from(face || vp)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_kp_service_epoch_stale(atlas_epoch: i32) -> u8 {
    u8::from(host_kp::service_epoch_stale(atlas_epoch))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_kp_service_set_epoch(atlas_epoch: i32) {
    host_kp::service_set_epoch(atlas_epoch);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_kp_settings_scale_live(fallback: f32) -> f32 {
    host_kp::settings_scale_live(fallback)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_kp_settings_opacity_live(fallback: f32) -> f32 {
    host_kp::settings_opacity_live(fallback)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_kp_any_slot_off(slots: *const u16, len: i32) -> u8 {
    if len <= 0 || slots.is_null() || !slots.is_aligned() {
        return 0;
    }
    let n = len as usize;
    if n > (isize::MAX as usize) / size_of::<u16>() {
        return 0;
    }
    let s = unsafe { core::slice::from_raw_parts(slots, n) };
    u8::from(host_kp::any_slot_off(s))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_kp_count_restart_slots(slots: *const u16, len: i32) -> i32 {
    if len <= 0 || slots.is_null() || !slots.is_aligned() {
        return 0;
    }
    let n = len as usize;
    if n > (isize::MAX as usize) / size_of::<u16>() {
        return 0;
    }
    let s = unsafe { core::slice::from_raw_parts(slots, n) };
    host_kp::count_restart_pending_slots(s) as i32
}

#[cfg(test)]
mod tests {
    use core::mem::{offset_of, size_of};

    use super::*;
    use cx_core::ui::knob_panel::*;

    #[test]
    fn phase15_slice5_abi_layouts() {
        assert_eq!(size_of::<KeyCaptureState>(), 12);
        assert_eq!(offset_of!(KeyCaptureState, phase), 0);
        assert_eq!(offset_of!(KeyCaptureState, held_mod_mask), 4);
        assert_eq!(offset_of!(KeyCaptureState, last_held_mod_key), 8);

        assert_eq!(size_of::<KeyCaptureStep>(), 20);
        assert_eq!(offset_of!(KeyCaptureStep, next), 0);
        assert_eq!(offset_of!(KeyCaptureStep, outcome), 12);
        assert_eq!(offset_of!(KeyCaptureStep, was_warned), 13);
        assert_eq!(offset_of!(KeyCaptureStep, eff_mods), 16);

        assert_eq!(size_of::<EditCursorState>(), 16);
        assert_eq!(size_of::<EditInsertPlan>(), 28);
        assert_eq!(size_of::<AnimStepOut>(), 28);
        assert_eq!(size_of::<WindowMeasureOut>(), 8);
        assert_eq!(size_of::<FacePxOut>(), 8);
        assert_eq!(size_of::<ClipRectI32>(), 16);
    }

    #[test]
    fn phase15_slice5_ffi_roundtrips_and_live_knobs() {
        unsafe {
            // Alloy & routing
            assert_eq!(cxrs_kp_alloy_ui_state(1, 1, 1, 1, 0), ALLOY_STATE_ACTIVE);
            assert_eq!(cxrs_kp_alloy_ui_state(1, 0, 1, 1, 0), ALLOY_STATE_PENDING_OFF);
            assert_eq!(cxrs_kp_alloy_disabled_for_rows(1, 0, ALLOY_STATE_PENDING_OFF), 1);
            assert_eq!(cxrs_kp_clamp_sub_index(9, 4), 3);
            assert_eq!(cxrs_kp_resolve_show_sub(-1, 2, 4), 2);
            assert_eq!(cxrs_kp_route_category_click(2, 2, 6, 0), -1);
            assert_eq!(cxrs_kp_route_category_click(2, 2, 6, 1), 2);

            // Search
            let q = b"bloom glow";
            let fields = b"Bloom glow\x1falloy.bloom\x1fGraphics";
            assert_eq!(
                cxrs_kp_query_matches_fields(
                    q.as_ptr(),
                    q.len() as i32,
                    fields.as_ptr(),
                    fields.len() as i32
                ),
                1
            );
            assert!(cxrs_kp_fuzzy_score(b"bloom".as_ptr(), 5, b"bloom glow".as_ptr(), 10) >= SCORE_SUBSTR_BASE);
            let counts = [0i32, 0, 4, 2];
            assert_eq!(cxrs_kp_first_matching_index(counts.as_ptr(), 4), 2);

            // ShowIf & ShowSig & Strips
            let flags = [0u8, 1, 2, 1];
            let mut sig = [0u8; 4];
            assert_eq!(cxrs_kp_build_show_sig(flags.as_ptr(), 4, sig.as_mut_ptr(), 4), 3);
            assert_eq!(&sig[..3], b"010");
            assert_eq!(cxrs_kp_strips_stale([1u8, 0].as_ptr(), [0u8, 1].as_ptr(), 2), 0);
            assert_eq!(cxrs_kp_strips_stale([1u8, 1].as_ptr(), [0u8, 1].as_ptr(), 2), 1);

            // Edit cursor
            let mut ed = EditCursorState::default();
            assert_eq!(cxrs_kp_edit_begin(6, EDIT_MAX_LEN, &mut ed), 1);
            assert_eq!(ed.caret, 6);
            assert_eq!(cxrs_kp_edit_select_all(&mut ed), 1);
            let mut plan = EditInsertPlan::default();
            assert_eq!(cxrs_kp_edit_insert_plan(&ed, 4, &mut plan), 1);
            assert_eq!(plan.splice_del_len, 6);
            assert_eq!(plan.insert_len, 4);
            assert_eq!(plan.next.len, 4);

            // KeyRow capture
            let mut ks = KeyCaptureState::default();
            let mut step = KeyCaptureStep::default();
            assert_eq!(cxrs_kp_key_capture_begin(1, 0, &mut ks), 1);
            assert_eq!(cxrs_kp_key_capture_on_key(&ks, (FIRST_MODIFIER + 1) as u32, MOD_SHIFT, &mut step), 1);
            assert_eq!(step.outcome, KEY_OUT_HOLD_MOD);
            ks = step.next;
            assert_eq!(cxrs_kp_key_capture_on_mouse_button(&ks, -3, 0, &mut step), 1);
            assert_eq!(step.outcome, KEY_OUT_BIND_CHORD);
            assert_eq!(step.eff_mods, MOD_SHIFT);
            assert_eq!(cxrs_kp_key_capture_on_choose(&mut ks, 1), CHOOSE_WARN);
            assert_eq!(cxrs_kp_key_capture_confirm(&mut ks), 1);
            assert_eq!(ks.phase, KEY_PHASE_IDLE);

            // Anim & Window metrics
            let mut fp = FacePxOut::default();
            assert_eq!(cxrs_kp_window_fit_face_px(1280.0, 720.0, 1.0, 0.70, 0.75, 0.18, 0.22, 10.0, 64.0, &mut fp), 1);
            assert!((fp.body_px - 20.0).abs() < 0.01);
            assert!((fp.small_px - 16.0).abs() < 0.01);

            let mut wm = WindowMeasureOut::default();
            assert_eq!(cxrs_kp_window_measure(1280.0, 720.0, 20.0, 0.70, 0.75, 0.18, 0.22, &mut wm), 1);
            assert!((wm.w - 896.0).abs() < 0.5);
            assert!((wm.h - 540.0).abs() < 0.5);

            let mut anim = AnimStepOut::default();
            assert_eq!(
                cxrs_kp_anim_step(
                    1_016_666, 1_000_000, 1_000_000, 1, 0, 0.11, 20.0, 24.0,
                    1, 100.0, 50.0, 1, 80.0, 40.0, 1, 1, 0.0, 22.0, &mut anim
                ),
                1
            );
            assert!(anim.dt > 0.0 && anim.smooth_active == 1);
            assert!(anim.cat_bar_y > 50.0 && anim.cat_bar_y < 100.0);
            assert!(anim.alloy_toggle_t > 0.0 && anim.alloy_toggle_t < 1.0);

            // Live `cx_host::knobs` slot helpers via FFI
            let s1 = cx_host::runtime::knobs::bind_bool(b"kp_ffi.gate_a", true, true).unwrap();
            let s2 = cx_host::runtime::knobs::bind_bool(b"kp_ffi.gate_b", false, true).unwrap();
            let slots = [s1, s2];
            assert_eq!(cxrs_kp_any_slot_off(slots.as_ptr(), 2), 1);
            assert_eq!(cxrs_kp_count_restart_slots(slots.as_ptr(), 2), 1);
        }
    }

    #[test]
    fn phase15_slice5_miri_alignment_and_null_guards() {
        unsafe {
            let mut raw = crate::test_util::MisalignedBuf::<64>::zeroed();
            let mut raw2 = crate::test_util::MisalignedBuf::<64>::zeroed();

            // Misaligned *const i32 / *const u16
            assert_eq!(cxrs_kp_first_matching_index(raw.ptr::<i32>(), 2), -1);
            assert_eq!(cxrs_kp_first_matching_index(core::ptr::null(), 2), -1);
            assert_eq!(cxrs_kp_row_hit_index(raw.ptr::<i32>(), [10i32].as_ptr(), 1, 5), -1);
            assert_eq!(cxrs_kp_row_hit_index([0i32].as_ptr(), raw.ptr::<i32>(), 1, 5), -1);
            assert_eq!(cxrs_kp_any_slot_off(raw.ptr::<u16>(), 2), 0);
            assert_eq!(cxrs_kp_count_restart_slots(raw.ptr::<u16>(), 2), 0);

            // Overlapping flags/out_buf rejected safely in cxrs_kp_build_show_sig
            let mut ov = [1u8, 2, 1, 2];
            assert_eq!(cxrs_kp_build_show_sig(ov.as_ptr(), 4, ov.as_mut_ptr(), 4), 0);

            // Misaligned EditCursorState / EditInsertPlan
            let valid_ed = edit_begin(4, EDIT_MAX_LEN);
            assert_eq!(cxrs_kp_edit_begin(4, EDIT_MAX_LEN, raw.mut_ptr::<EditCursorState>()), 0);
            assert_eq!(cxrs_kp_edit_clear(raw.mut_ptr::<EditCursorState>()), 0);
            assert_eq!(cxrs_kp_edit_delete_selection(raw.mut_ptr::<EditCursorState>()), 0);
            assert_eq!(cxrs_kp_edit_select_all(raw.mut_ptr::<EditCursorState>()), 0);
            assert_eq!(cxrs_kp_edit_move_home(raw.mut_ptr::<EditCursorState>(), 0), 0);
            assert_eq!(cxrs_kp_edit_move_end(raw.mut_ptr::<EditCursorState>(), 0), 0);
            assert_eq!(cxrs_kp_edit_move_left(raw.mut_ptr::<EditCursorState>(), 0, 1), 0);
            assert_eq!(cxrs_kp_edit_move_right(raw.mut_ptr::<EditCursorState>(), 0, 2), 0);
            assert_eq!(cxrs_kp_edit_insert_plan(raw.ptr::<EditCursorState>(), 2, raw2.mut_ptr::<EditInsertPlan>()), 0);
            assert_eq!(cxrs_kp_edit_insert_plan(&valid_ed, 2, raw2.mut_ptr::<EditInsertPlan>()), 0);

            // Misaligned KeyCaptureState / KeyCaptureStep
            let valid_ks = key_capture_begin(true, false);
            assert_eq!(cxrs_kp_key_capture_begin(1, 0, raw.mut_ptr::<KeyCaptureState>()), 0);
            assert_eq!(cxrs_kp_key_capture_stop(raw.ptr::<KeyCaptureState>(), raw2.mut_ptr::<KeyCaptureStep>()), 0);
            assert_eq!(cxrs_kp_key_capture_stop(&valid_ks, raw2.mut_ptr::<KeyCaptureStep>()), 0);
            assert_eq!(cxrs_kp_key_capture_on_key(raw.ptr::<KeyCaptureState>(), b'f' as u32, 0, raw2.mut_ptr::<KeyCaptureStep>()), 0);
            assert_eq!(cxrs_kp_key_capture_on_key(&valid_ks, b'f' as u32, 0, raw2.mut_ptr::<KeyCaptureStep>()), 0);
            assert_eq!(cxrs_kp_key_capture_on_mouse_button(raw.ptr::<KeyCaptureState>(), -4, 0, raw2.mut_ptr::<KeyCaptureStep>()), 0);
            assert_eq!(cxrs_kp_key_capture_on_mouse_button(&valid_ks, -4, 0, raw2.mut_ptr::<KeyCaptureStep>()), 0);
            assert_eq!(cxrs_kp_key_capture_poll_held_mod(raw.mut_ptr::<KeyCaptureState>(), 0), 0);
            assert_eq!(cxrs_kp_key_capture_on_choose(raw.mut_ptr::<KeyCaptureState>(), 1), 0);
            assert_eq!(cxrs_kp_key_capture_confirm(raw.mut_ptr::<KeyCaptureState>()), 0);
            assert_eq!(cxrs_kp_key_capture_dismiss_click(raw.mut_ptr::<KeyCaptureState>()), 0);

            // Misaligned layout / anim output structs
            assert_eq!(cxrs_kp_window_fit_face_px(1280.0, 720.0, 1.0, 0.7, 0.75, 0.18, 0.22, 10.0, 64.0, raw.mut_ptr::<FacePxOut>()), 0);
            assert_eq!(cxrs_kp_window_measure(1280.0, 720.0, 20.0, 0.7, 0.75, 0.18, 0.22, raw.mut_ptr::<WindowMeasureOut>()), 0);
            assert_eq!(cxrs_kp_anim_step(1, 0, 1, 0, 0, 0.1, 20.0, 24.0, 0, 0.0, 0.0, 0, 0.0, 0.0, 0, 0, 0.0, 22.0, raw.mut_ptr::<AnimStepOut>()), 0);
            assert_eq!(cxrs_kp_row_art_clip_rect(0.0, 0.0, 10.0, 10.0, raw.mut_ptr::<ClipRectI32>()), 0);

            // Null pointers on host service refit
            assert_eq!(cxrs_kp_service_needs_refit(1280, 720, 1280.0, 720.0, 20.0, 16.0, core::ptr::null_mut(), core::ptr::null_mut()), 0);
        }
    }
}
