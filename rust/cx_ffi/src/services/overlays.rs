//! Phase 14 Track 3 FFI exports: overhead nameplates & chat bubbles (`BandWords`, `NameplateNative`,
//! `PlateLayout`, `NameplateService`), floating combat text (`CombatTextNative`, `FloatyAnim`,
//! `FloatyTable`, `CombatTextService`), and NPC dialog (`DialogService`).

use core::mem::size_of;

use cx_core::services::combat_text::{
    AdmitDecision, MAX_SLOTS as FLOATY_MAX_SLOTS, anim_t, choose_admit_slot, ease_out, fade,
    is_damage_font, pop,
};
use cx_core::services::dialog::{
    DialogAnimState, DialogKeyAction, EscapeAction, NodeKind, advance_anim, classify_key,
    classify_node, escape_action, selectable_reply_count,
};
use cx_core::services::nameplate::{
    CardMetrics, CardPartsResult, ChannelStyleSpec, OverridePlacement, PlateMetrics, band_color,
    band_line_visible, bubble_alpha, card_parts, channel_bubbles, channel_style, decay,
    distance_fade, draw_gate, fade_step, has_content, line_x, measure_card, measure_card_styled,
    measure_plate, measure_plate_styled, move_toward, order_by_recency, place, place_override,
    portrait_end, portrait_top, reaches_viewport, reaction_color, separate, settle_offset,
    speaker_prefix_len_u32, speaker_prefixed, split_lines_u16, split_override_u16, tail_points,
    takes_part, to_draw_space,
};
use cx_core::services::nameplate_style::{
    NameplateKnobStyle, NameplateStyleSpec, ResolvedNameplateStyle, border_rects_with_tail,
    corner_rects, effective_anim_ms_i32, parse_nameplate_style_json, resolve_nameplate_style,
    tail_border_quads,
};
use cx_core::ui::chrome::ROLE_COUNT;
use cx_host::runtime::frame::FrameHost;
use cx_host::runtime::hooks::HookManager;
use cx_host::services::hud::combat_text::{self, NoteFloatyCb};
use cx_host::services::hud::dialog::{self, DialogCallbacks};
use cx_host::services::hud::nameplate::{self, DismissBubblesCb, NoteBubbleCb, NotePlateCb};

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

#[inline]
unsafe fn slice_mut_or_empty<'a, T>(ptr: *mut T, len: usize) -> &'a mut [T] {
    if ptr.is_null() || len == 0 {
        &mut []
    } else {
        unsafe { core::slice::from_raw_parts_mut(ptr, len) }
    }
}

// ---------------------------------------------------------------------------
// BandWords
// ---------------------------------------------------------------------------

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_bandwords_init(
    hooks: *mut HookManager,
    frames: *mut FrameHost,
) -> u8 {
    unsafe { with_ffi_host_ctx(hooks, frames, nameplate::band_words_install) }
        .map(u8::from)
        .unwrap_or(0)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_bandwords_stale() {
    nameplate::band_words_stale();
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_bandwords_generation() -> i32 {
    nameplate::band_words_generation()
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_bandwords_read_strrefs(out: *mut i32, cap: usize) -> i32 {
    let buf = unsafe { slice_mut_or_empty(out, cap) };
    nameplate::band_words_read_strrefs(buf)
}

// ---------------------------------------------------------------------------
// NameplateService + NameplateNative
// ---------------------------------------------------------------------------

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nameplate_init(
    hooks: *mut HookManager,
    frames: *mut FrameHost,
    note_plate_cb: usize,
    note_bubble_cb: usize,
    dismiss_bubbles_cb: usize,
) -> u8 {
    let plate_cb = unsafe { opt_fn::<NotePlateCb>(note_plate_cb) };
    let bubble_cb = unsafe { opt_fn::<NoteBubbleCb>(note_bubble_cb) };
    let dismiss_cb = unsafe { opt_fn::<DismissBubblesCb>(dismiss_bubbles_cb) };
    unsafe {
        with_ffi_host_ctx(hooks, frames, |ctx| {
            nameplate::init(ctx, plate_cb, bubble_cb, dismiss_cb)
        })
    }
    .map(u8::from)
    .unwrap_or(0)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_nameplate_armed() -> u8 {
    u8::from(nameplate::armed())
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_nameplate_suppressing() -> u8 {
    u8::from(nameplate::suppressing())
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_nameplate_chat_hooked() -> u8 {
    u8::from(nameplate::chat_hooked())
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_nameplate_engine_mode() -> i32 {
    nameplate::engine_mode()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_nameplate_set_engine_mode(mode: i32) {
    nameplate::set_engine_mode(mode);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_nameplate_apply_master(on: u8) {
    nameplate::apply_master(on != 0);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_nameplate_draw_gate(
    in_game: u8,
    in_world: u8,
    options_open: u8,
    free_cam: u8,
) -> u8 {
    u8::from(draw_gate(
        in_game != 0,
        in_world != 0,
        options_open != 0,
        free_cam != 0,
    ))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nameplate_channel_style(
    chat_hooked: u8,
    enabled: u8,
    channel: i32,
    out_style: *mut ChannelStyleSpec,
) {
    if !out_style.is_null() {
        unsafe { *out_style = channel_style(chat_hooked != 0, enabled != 0, channel) };
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_nameplate_ready() -> u8 {
    u8::from(nameplate::ready())
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_nameplate_game_object(id: u32) -> isize {
    nameplate::game_object(id)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_nameplate_id_of(obj: isize) -> u32 {
    nameplate::id_of(obj)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_nameplate_type_of(obj: isize) -> u8 {
    nameplate::type_of(obj)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_nameplate_retired(obj: isize) -> u8 {
    u8::from(nameplate::retired(obj))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_nameplate_bubble(obj: isize) -> isize {
    nameplate::bubble_ptr(obj)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nameplate_anchor_raw(
    obj: isize,
    out_x: *mut f32,
    out_y: *mut f32,
) -> u8 {
    match nameplate::anchor_raw(obj) {
        Some((x, y)) => {
            if !out_x.is_null() {
                unsafe { *out_x = x };
            }
            if !out_y.is_null() {
                unsafe { *out_y = y };
            }
            1
        }
        None => {
            if !out_x.is_null() {
                unsafe { *out_x = 0.0 };
            }
            if !out_y.is_null() {
                unsafe { *out_y = 0.0 };
            }
            0
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_nameplate_clear_live_text_latch(obj: isize) {
    nameplate::clear_live_text_latch(obj);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_nameplate_unfreeze_anchor(obj: isize) {
    nameplate::unfreeze_anchor(obj);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_nameplate_plated(obj: isize, obj_type: u8) -> u8 {
    u8::from(nameplate::plated(obj, obj_type))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_nameplate_override_mode(obj: isize) -> i32 {
    nameplate::override_mode(obj)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nameplate_override_text_is(
    obj: isize,
    utf16: *const u16,
    len: usize,
) -> u8 {
    let slice = if utf16.is_null() || len == 0 {
        &[]
    } else {
        unsafe { core::slice::from_raw_parts(utf16, len) }
    };
    u8::from(nameplate::override_text_eq_u16(obj, slice))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nameplate_override_text(
    obj: isize,
    out: *mut u8,
    cap: usize,
) -> usize {
    let buf = unsafe { slice_mut_or_empty(out, cap) };
    nameplate::override_text_bytes(obj, buf)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nameplate_position(
    obj: isize,
    out_x: *mut f32,
    out_y: *mut f32,
    out_z: *mut f32,
) {
    let p = nameplate::position(obj);
    if !out_x.is_null() {
        unsafe { *out_x = p.x };
    }
    if !out_y.is_null() {
        unsafe { *out_y = p.y };
    }
    if !out_z.is_null() {
        unsafe { *out_z = p.z };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nameplate_camera_position(
    out_x: *mut f32,
    out_y: *mut f32,
    out_z: *mut f32,
) -> u8 {
    match nameplate::camera_position() {
        Some(p) => {
            if !out_x.is_null() {
                unsafe { *out_x = p.x };
            }
            if !out_y.is_null() {
                unsafe { *out_y = p.y };
            }
            if !out_z.is_null() {
                unsafe { *out_z = p.z };
            }
            1
        }
        None => {
            if !out_x.is_null() {
                unsafe { *out_x = 0.0 };
            }
            if !out_y.is_null() {
                unsafe { *out_y = 0.0 };
            }
            if !out_z.is_null() {
                unsafe { *out_z = 0.0 };
            }
            0
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nameplate_camera_forward(
    out_x: *mut f32,
    out_y: *mut f32,
    out_z: *mut f32,
) -> u8 {
    match nameplate::camera_forward() {
        Some(p) => {
            if !out_x.is_null() {
                unsafe { *out_x = p.x };
            }
            if !out_y.is_null() {
                unsafe { *out_y = p.y };
            }
            if !out_z.is_null() {
                unsafe { *out_z = p.z };
            }
            1
        }
        None => {
            if !out_x.is_null() {
                unsafe { *out_x = 0.0 };
            }
            if !out_y.is_null() {
                unsafe { *out_y = 0.0 };
            }
            if !out_z.is_null() {
                unsafe { *out_z = 0.0 };
            }
            0
        }
    }
}

unsafe fn write_rect4(
    opt: Option<[f32; 4]>,
    out_x: *mut f32,
    out_y: *mut f32,
    out_w: *mut f32,
    out_h: *mut f32,
) -> u8 {
    let (ok, r) = match opt {
        Some(r) => (1u8, r),
        None => (0u8, [0.0; 4]),
    };
    if !out_x.is_null() {
        unsafe { *out_x = r[0] };
    }
    if !out_y.is_null() {
        unsafe { *out_y = r[1] };
    }
    if !out_w.is_null() {
        unsafe { *out_w = r[2] };
    }
    if !out_h.is_null() {
        unsafe { *out_h = r[3] };
    }
    ok
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nameplate_viewport_rect(
    out_x: *mut f32,
    out_y: *mut f32,
    out_w: *mut f32,
    out_h: *mut f32,
) -> u8 {
    unsafe { write_rect4(nameplate::viewport_rect(), out_x, out_y, out_w, out_h) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nameplate_camera_viewport_rect(
    out_x: *mut f32,
    out_y: *mut f32,
    out_w: *mut f32,
    out_h: *mut f32,
) -> u8 {
    unsafe { write_rect4(nameplate::camera_viewport_rect(), out_x, out_y, out_w, out_h) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nameplate_gl_viewport_rect(
    out_x: *mut f32,
    out_y: *mut f32,
    out_w: *mut f32,
    out_h: *mut f32,
) -> u8 {
    unsafe { write_rect4(nameplate::gl_viewport_rect(), out_x, out_y, out_w, out_h) }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_nameplate_player_area_id() -> u32 {
    nameplate::player_area_id()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_nameplate_creature_area_id(obj: isize, obj_type: u8) -> u32 {
    nameplate::creature_area_id(obj, obj_type)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_nameplate_feedback_word() -> i32 {
    nameplate::feedback_word()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_nameplate_damage_level(obj: isize, obj_type: u8) -> i32 {
    nameplate::damage_level(obj, obj_type)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_nameplate_reaction(obj: isize, obj_type: u8) -> u8 {
    nameplate::reaction(obj, obj_type)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nameplate_creature_name(
    obj: isize,
    obj_type: u8,
    out: *mut u8,
    cap: usize,
) -> usize {
    let buf = unsafe { slice_mut_or_empty(out, cap) };
    nameplate::creature_name_bytes(obj, obj_type, buf)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nameplate_placeable_name(
    obj: isize,
    out: *mut u8,
    cap: usize,
) -> usize {
    let buf = unsafe { slice_mut_or_empty(out, cap) };
    nameplate::placeable_name_bytes(obj, buf)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nameplate_portrait(
    obj: isize,
    size: u8,
    out: *mut u8,
    cap: usize,
) -> usize {
    let buf = unsafe { slice_mut_or_empty(out, cap) };
    nameplate::portrait_bytes(obj, size, buf)
}

// ---------------------------------------------------------------------------
// PlateLayout + NameplateNative pure math
// ---------------------------------------------------------------------------

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_nameplate_decay(text_len: i32, per_char: f32, fixed_sec: f32) -> f32 {
    decay(text_len, per_char, fixed_sec)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_nameplate_channel_bubbles(channel: i32) -> u8 {
    u8::from(channel_bubbles(channel))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_nameplate_speaker_prefixed(obj_type: u8) -> u8 {
    u8::from(speaker_prefixed(obj_type))
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_plate_to_draw_space(
    ex: f32,
    ey: f32,
    vp_x: f32,
    vp_y: f32,
    vp_w: f32,
    vp_h: f32,
    gui_scale: f32,
    draw_w: f32,
    draw_h: f32,
    out_x: *mut f32,
    out_y: *mut f32,
) {
    let (x, y) = to_draw_space(ex, ey, vp_x, vp_y, vp_w, vp_h, gui_scale, draw_w, draw_h);
    if !out_x.is_null() {
        unsafe { *out_x = x };
    }
    if !out_y.is_null() {
        unsafe { *out_y = y };
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_plate_fade_step(dt_ms: i64, anim_ms: f32) -> f32 {
    fade_step(dt_ms, anim_ms)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_plate_move_toward(v: f32, target: f32, step: f32) -> f32 {
    move_toward(v, target, step)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_plate_settle_offset(v: f32, dt_ms: i64, anim_ms: f32) -> f32 {
    settle_offset(v, dt_ms, anim_ms)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_plate_place(
    anchor_x: f32,
    anchor_y: f32,
    w: f32,
    h: f32,
    vp_w: f32,
    vp_h: f32,
    out_x: *mut f32,
    out_y: *mut f32,
) {
    let (x, y) = place(anchor_x, anchor_y, w, h, vp_w, vp_h);
    if !out_x.is_null() {
        unsafe { *out_x = x };
    }
    if !out_y.is_null() {
        unsafe { *out_y = y };
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_plate_reaches_viewport(
    anchor_x: f32,
    anchor_y: f32,
    w: f32,
    h: f32,
    vp_w: f32,
    vp_h: f32,
) -> i32 {
    reaches_viewport(anchor_x, anchor_y, w, h, vp_w, vp_h) as i32
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_plate_measure(
    name_w: f32,
    name_lines: i32,
    band_w: f32,
    portrait: u8,
    band: u8,
    line_h: f32,
    scale: f32,
    pre_lines: i32,
    post_lines: i32,
    extra_w: f32,
    out: *mut PlateMetrics,
) {
    if !out.is_null() {
        unsafe {
            *out = measure_plate(
                name_w,
                name_lines,
                band_w,
                portrait != 0,
                band != 0,
                line_h,
                scale,
                pre_lines,
                post_lines,
                extra_w,
            );
        }
    }
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_plate_measure_styled(
    name_w: f32,
    name_lines: i32,
    band_w: f32,
    portrait: u8,
    band: u8,
    line_h: f32,
    scale: f32,
    pre_lines: i32,
    post_lines: i32,
    extra_w: f32,
    pad_px: f32,
    portrait_gap_px: f32,
    out: *mut PlateMetrics,
) {
    if !out.is_null() {
        unsafe {
            *out = measure_plate_styled(
                name_w,
                name_lines,
                band_w,
                portrait != 0,
                band != 0,
                line_h,
                scale,
                pre_lines,
                post_lines,
                extra_w,
                pad_px,
                portrait_gap_px,
            );
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_plate_measure_card(
    text_w: f32,
    body_h: f32,
    name_lines: i32,
    portrait_lines: i32,
    line_h: f32,
    pad: f32,
    scale: f32,
    out: *mut CardMetrics,
) {
    if !out.is_null() {
        unsafe {
            *out = measure_card(text_w, body_h, name_lines, portrait_lines, line_h, pad, scale);
        }
    }
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_plate_measure_card_styled(
    text_w: f32,
    body_h: f32,
    name_lines: i32,
    portrait_lines: i32,
    line_h: f32,
    pad: f32,
    scale: f32,
    portrait_gap_px: f32,
    name_gap_px: f32,
    out: *mut CardMetrics,
) {
    if !out.is_null() {
        unsafe {
            *out = measure_card_styled(
                text_w,
                body_h,
                name_lines,
                portrait_lines,
                line_h,
                pad,
                scale,
                portrait_gap_px,
                name_gap_px,
            );
        }
    }
}

// ---------------------------------------------------------------------------
// Nameplate styling (nameplatestyle + theme/knob resolution + chrome geometry)
// ---------------------------------------------------------------------------

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nameplate_style_default(out: *mut NameplateStyleSpec) {
    if !out.is_null() {
        unsafe { *out = NameplateStyleSpec::new() };
    }
}

/// Parse UTF-8 JSON `src[0..src_len]` into `*out_spec`.
/// Returns `1` on success, `0` on error (writing UTF-8 error message into `err_buf[0..err_cap]` and length into `*out_err_len`).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nameplate_style_parse(
    src: *const u8,
    src_len: usize,
    out_spec: *mut NameplateStyleSpec,
    err_buf: *mut u8,
    err_cap: usize,
    out_err_len: *mut usize,
) -> u8 {
    let bytes = unsafe { slice_or_empty(src, src_len) };
    let text = match core::str::from_utf8(bytes) {
        Ok(s) => s,
        Err(_) => {
            let msg = b"invalid UTF-8";
            let dst = unsafe { slice_mut_or_empty(err_buf, err_cap) };
            let n = msg.len().min(dst.len());
            dst[..n].copy_from_slice(&msg[..n]);
            if !out_err_len.is_null() {
                unsafe { *out_err_len = n };
            }
            return 0;
        }
    };
    match parse_nameplate_style_json(text) {
        Ok(spec) => {
            if !out_spec.is_null() {
                unsafe { *out_spec = spec };
            }
            if !out_err_len.is_null() {
                unsafe { *out_err_len = 0 };
            }
            1
        }
        Err(why) => {
            let msg = why.as_bytes();
            let dst = unsafe { slice_mut_or_empty(err_buf, err_cap) };
            let n = msg.len().min(dst.len());
            dst[..n].copy_from_slice(&msg[..n]);
            if !out_err_len.is_null() {
                unsafe { *out_err_len = n };
            }
            0
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nameplate_style_resolve(
    spec: *const NameplateStyleSpec,
    knobs: *const NameplateKnobStyle,
    palette: *const u32,
    palette_len: usize,
    player_native: u8,
    skin_armed: u8,
    out: *mut ResolvedNameplateStyle,
) {
    if out.is_null() {
        return;
    }
    let spec_v = if spec.is_null() {
        NameplateStyleSpec::new()
    } else {
        unsafe { *spec }
    };
    let knobs_v = if knobs.is_null() {
        NameplateKnobStyle::default()
    } else {
        unsafe { *knobs }
    };
    let mut pal = [0u32; ROLE_COUNT];
    if !palette.is_null() && palette_len > 0 {
        let src = unsafe { core::slice::from_raw_parts(palette, palette_len.min(ROLE_COUNT)) };
        pal[..src.len()].copy_from_slice(src);
    }
    unsafe {
        *out = resolve_nameplate_style(
            &spec_v,
            &knobs_v,
            &pal,
            player_native != 0,
            skin_armed != 0,
        );
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_nameplate_effective_anim(anim_ms: i32, motion_mode: u8) -> i32 {
    effective_anim_ms_i32(anim_ms, motion_mode)
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_nameplate_border_with_tail(
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    border_w: f32,
    scale: f32,
    sides_mask: u8,
    has_tail: u8,
    base_l: f32,
    base_r: f32,
    out_rects: *mut f32,
    out_cap_rects: usize,
) -> usize {
    let mut buf = [[0.0f32; 4]; 5];
    let n = border_rects_with_tail(
        x0,
        y0,
        x1,
        y1,
        border_w,
        scale,
        sides_mask,
        has_tail != 0,
        base_l,
        base_r,
        &mut buf,
    );
    let copy_n = n.min(out_cap_rects);
    if !out_rects.is_null() && copy_n > 0 {
        let dst = unsafe { core::slice::from_raw_parts_mut(out_rects, copy_n * 4) };
        for i in 0..copy_n {
            dst[i * 4..i * 4 + 4].copy_from_slice(&buf[i]);
        }
    }
    copy_n
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_nameplate_corner_rects(
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    len: f32,
    thick: f32,
    scale: f32,
    out_rects: *mut f32,
    out_cap_rects: usize,
) -> usize {
    let mut buf = [[0.0f32; 4]; 8];
    let n = corner_rects(x0, y0, x1, y1, len, thick, scale, &mut buf);
    let copy_n = n.min(out_cap_rects);
    if !out_rects.is_null() && copy_n > 0 {
        let dst = unsafe { core::slice::from_raw_parts_mut(out_rects, copy_n * 4) };
        for i in 0..copy_n {
            dst[i * 4..i * 4 + 4].copy_from_slice(&buf[i]);
        }
    }
    copy_n
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_nameplate_tail_border_quads(
    base_l: f32,
    base_r: f32,
    bottom: f32,
    tip_x: f32,
    tail_h: f32,
    thick: f32,
    out_quads: *mut f32,
    out_cap_quads: usize,
) -> usize {
    let mut buf = [[0.0f32; 8]; 2];
    let n = tail_border_quads(base_l, base_r, bottom, tip_x, tail_h, thick, &mut buf);
    let copy_n = n.min(out_cap_quads);
    if !out_quads.is_null() && copy_n > 0 {
        let dst = unsafe { core::slice::from_raw_parts_mut(out_quads, copy_n * 8) };
        for i in 0..copy_n {
            dst[i * 8..i * 8 + 8].copy_from_slice(&buf[i]);
        }
    }
    copy_n
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_plate_card_parts(
    speaker: i32,
    stacked: u8,
    plate_portrait: u8,
    has_name: u8,
    has_portrait: u8,
    out: *mut CardPartsResult,
) {
    if !out.is_null() {
        unsafe {
            *out = card_parts(
                speaker,
                stacked != 0,
                plate_portrait != 0,
                has_name != 0,
                has_portrait != 0,
            );
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_plate_portrait_top(pad: f32, content_h: f32, portrait_size: f32) -> f32 {
    portrait_top(pad, content_h, portrait_size)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_plate_line_x(col_x: f32, text_w: f32, line_w: f32) -> f32 {
    line_x(col_x, text_w, line_w)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_plate_has_content(
    name: u8,
    band: u8,
    override_mode: i32,
    para_count: i32,
) -> u8 {
    u8::from(has_content(name != 0, band != 0, override_mode, para_count))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_plate_band_line_visible(
    show_band: u8,
    has_band_text: u8,
    splice: u8,
    splice_has_text: u8,
) -> u8 {
    u8::from(band_line_visible(
        show_band != 0,
        has_band_text != 0,
        splice,
        splice_has_text != 0,
    ))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_plate_place_override(
    mode: i32,
    para_count: i32,
    name_lines: i32,
    band: u8,
    out: *mut OverridePlacement,
) {
    if !out.is_null() {
        unsafe { *out = place_override(mode, para_count, name_lines, band != 0) };
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_plate_distance_fade(dist: f32, max_dist: f32, fade_dist: f32) -> f32 {
    distance_fade(dist, max_dist, fade_dist)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_plate_bubble_alpha(
    now_ms: i64,
    posted_ms: i64,
    hold_sec: f32,
    fade_sec: f32,
) -> f32 {
    bubble_alpha(now_ms, posted_ms, hold_sec, fade_sec)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_plate_tail_points(
    anchor_x: f32,
    box_x: f32,
    box_w: f32,
    tail_w: f32,
    inset: f32,
    out_l: *mut f32,
    out_r: *mut f32,
    out_tip: *mut f32,
) {
    let (l, r, tip) = tail_points(anchor_x, box_x, box_w, tail_w, inset);
    if !out_l.is_null() {
        unsafe { *out_l = l };
    }
    if !out_r.is_null() {
        unsafe { *out_r = r };
    }
    if !out_tip.is_null() {
        unsafe { *out_tip = tip };
    }
}

#[inline]
fn ranges_overlap(a_start: usize, a_bytes: usize, b_start: usize, b_bytes: usize) -> bool {
    if a_bytes == 0 || b_bytes == 0 {
        return false;
    }
    let a_end = a_start.saturating_add(a_bytes);
    let b_end = b_start.saturating_add(b_bytes);
    a_start < b_end && b_start < a_end
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_plate_separate(
    x: *const f32,
    y: *mut f32,
    w: *const f32,
    h: *const f32,
    box_len: usize,
    order: *const i32,
    count: usize,
    gap: f32,
    vp_h: f32,
) {
    if x.is_null()
        || y.is_null()
        || w.is_null()
        || h.is_null()
        || !x.is_aligned()
        || !y.is_aligned()
        || !w.is_aligned()
        || !h.is_aligned()
        || (!order.is_null() && !order.is_aligned())
        || box_len == 0
        || count < 2
    {
        return;
    }
    let Some(box_bytes) = box_len
        .checked_mul(size_of::<f32>())
        .filter(|&n| n <= isize::MAX as usize)
    else {
        return;
    };
    let order_bytes = if order.is_null() {
        0
    } else {
        match count
            .checked_mul(size_of::<i32>())
            .filter(|&n| n <= isize::MAX as usize)
        {
            Some(n) => n,
            None => return,
        }
    };
    let y_addr = y.addr();
    if ranges_overlap(y_addr, box_bytes, x.addr(), box_bytes)
        || ranges_overlap(y_addr, box_bytes, w.addr(), box_bytes)
        || ranges_overlap(y_addr, box_bytes, h.addr(), box_bytes)
        || (!order.is_null() && ranges_overlap(y_addr, box_bytes, order.addr(), order_bytes))
    {
        return;
    }
    let xs = unsafe { core::slice::from_raw_parts(x, box_len) };
    let ys = unsafe { core::slice::from_raw_parts_mut(y, box_len) };
    let ws = unsafe { core::slice::from_raw_parts(w, box_len) };
    let hs = unsafe { core::slice::from_raw_parts(h, box_len) };
    let ord = if order.is_null() {
        None
    } else {
        Some(unsafe { core::slice::from_raw_parts(order, count) })
    };
    separate(xs, ys, ws, hs, ord, count, gap, vp_h);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_plate_takes_part(fading_out: u8, bubble: u8, apart: u8) -> u8 {
    u8::from(takes_part(fading_out != 0, bubble != 0, apart != 0))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_plate_portrait_end(
    plate_of: *const i32,
    count: usize,
    from: usize,
    span: i32,
) -> usize {
    if plate_of.is_null() || from >= count {
        return from;
    }
    let slice = unsafe { core::slice::from_raw_parts(plate_of, count) };
    portrait_end(slice, count, from, span)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_plate_order_by_recency(
    order: *mut i32,
    posted_ms: *const i64,
    ids: *const u32,
    include: *const u8,
    count: usize,
) -> usize {
    if order.is_null()
        || posted_ms.is_null()
        || ids.is_null()
        || include.is_null()
        || count == 0
        || count > i32::MAX as usize
    {
        return 0;
    }
    let ord = unsafe { core::slice::from_raw_parts_mut(order, count) };
    let pm = unsafe { core::slice::from_raw_parts(posted_ms, count) };
    let id = unsafe { core::slice::from_raw_parts(ids, count) };
    let inc = unsafe { core::slice::from_raw_parts(include, count) };
    order_by_recency(ord, pm, id, inc, count)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_plate_split_lines(
    chars: *const u16,
    len: usize,
    start: *mut i32,
    out_len: *mut i32,
    max: usize,
) -> usize {
    if chars.is_null()
        || start.is_null()
        || out_len.is_null()
        || len == 0
        || max == 0
        || len > i32::MAX as usize
    {
        return 0;
    }
    let cs = unsafe { core::slice::from_raw_parts(chars, len) };
    let st = unsafe { core::slice::from_raw_parts_mut(start, max) };
    let ln = unsafe { core::slice::from_raw_parts_mut(out_len, max) };
    split_lines_u16(cs, st, ln, max)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_plate_split_override(
    chars: *const u16,
    len: usize,
    start: *mut i32,
    out_len: *mut i32,
    max: usize,
) -> usize {
    if chars.is_null()
        || start.is_null()
        || out_len.is_null()
        || len == 0
        || max == 0
        || len > i32::MAX as usize
    {
        return 0;
    }
    let cs = unsafe { core::slice::from_raw_parts(chars, len) };
    let st = unsafe { core::slice::from_raw_parts_mut(start, max) };
    let ln = unsafe { core::slice::from_raw_parts_mut(out_len, max) };
    split_override_u16(cs, st, ln, max)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_plate_speaker_prefix_len(runes: *const u32, len: usize) -> usize {
    let slice = if runes.is_null() || len == 0 {
        &[]
    } else {
        unsafe { core::slice::from_raw_parts(runes, len) }
    };
    speaker_prefix_len_u32(slice)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_plate_band_color(
    band: i32,
    out_r: *mut f32,
    out_g: *mut f32,
    out_b: *mut f32,
) {
    let (r, g, b) = band_color(band);
    if !out_r.is_null() {
        unsafe { *out_r = r };
    }
    if !out_g.is_null() {
        unsafe { *out_g = g };
    }
    if !out_b.is_null() {
        unsafe { *out_b = b };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_plate_reaction_color(
    reaction: u8,
    out_r: *mut f32,
    out_g: *mut f32,
    out_b: *mut f32,
) {
    let (r, g, b) = reaction_color(reaction);
    if !out_r.is_null() {
        unsafe { *out_r = r };
    }
    if !out_g.is_null() {
        unsafe { *out_g = g };
    }
    if !out_b.is_null() {
        unsafe { *out_b = b };
    }
}

// ---------------------------------------------------------------------------
// CombatTextService + CombatTextNative + FloatyAnim + FloatyTable
// ---------------------------------------------------------------------------

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_combat_text_init(
    hooks: *mut HookManager,
    frames: *mut FrameHost,
    note_cb: usize,
) -> u8 {
    let cb = unsafe { opt_fn::<NoteFloatyCb>(note_cb) };
    unsafe { with_ffi_host_ctx(hooks, frames, |ctx| combat_text::init(ctx, cb)) }
        .map(u8::from)
        .unwrap_or(0)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_combat_text_armed() -> u8 {
    u8::from(combat_text::armed())
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_combat_text_is_damage_font(ptr: *const u8, len: usize) -> u8 {
    let slice = unsafe { slice_or_empty(ptr, len) };
    u8::from(is_damage_font(slice))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_floaty_anim_t(age_ms: i64, life_ms: f32) -> f32 {
    anim_t(age_ms, life_ms)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_floaty_anim_ease_out(t: f32) -> f32 {
    ease_out(t)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_floaty_anim_fade(t: f32) -> f32 {
    fade(t)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_floaty_anim_pop(age_ms: i64) -> f32 {
    pop(age_ms)
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_floaty_choose_admit_slot(
    used: *const u8,
    ids: *const u32,
    kinds: *const u8,
    seqs: *const i64,
    stacks: *const i32,
    len: usize,
    target_id: u32,
    kind: u8,
    max_per_target: i32,
    out: *mut AdmitDecision,
) -> u8 {
    if out.is_null() || !out.is_aligned() {
        return 0;
    }
    if used.is_null()
        || ids.is_null()
        || kinds.is_null()
        || seqs.is_null()
        || stacks.is_null()
        || !ids.is_aligned()
        || !seqs.is_aligned()
        || !stacks.is_aligned()
        || len != FLOATY_MAX_SLOTS
    {
        unsafe { *out = AdmitDecision::default() };
        return 0;
    }
    let u = unsafe { core::slice::from_raw_parts(used, FLOATY_MAX_SLOTS) };
    let id = unsafe { core::slice::from_raw_parts(ids, FLOATY_MAX_SLOTS) };
    let k = unsafe { core::slice::from_raw_parts(kinds, FLOATY_MAX_SLOTS) };
    let sq = unsafe { core::slice::from_raw_parts(seqs, FLOATY_MAX_SLOTS) };
    let st = unsafe { core::slice::from_raw_parts(stacks, FLOATY_MAX_SLOTS) };
    let dec = choose_admit_slot(u, id, k, sq, st, target_id, kind, max_per_target);
    unsafe { *out = dec };
    dec.accepted
}

// ---------------------------------------------------------------------------
// DialogService
// ---------------------------------------------------------------------------

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_dialog_init(
    hooks: *mut HookManager,
    frames: *mut FrameHost,
    cbs: *const DialogCallbacks,
) -> u8 {
    if cbs.is_null() {
        return 0;
    }
    let callbacks = unsafe { *cbs };
    unsafe { with_ffi_host_ctx(hooks, frames, |ctx| dialog::init(ctx, callbacks)) }
        .map(u8::from)
        .unwrap_or(0)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_dialog_register_callbacks(cbs: *const DialogCallbacks) {
    if !cbs.is_null() {
        dialog::register_callbacks(unsafe { *cbs });
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_dialog_engine_owns() -> u8 {
    u8::from(dialog::engine_owns())
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_dialog_set_engine_owns(v: u8) {
    dialog::set_engine_owns(v != 0);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_dialog_dispatch_show_entry(
    self_ptr: isize,
    text: isize,
    dialog_id: u32,
    speaker_id: u32,
) -> i64 {
    unsafe { dialog::dispatch_show_entry(self_ptr, text, dialog_id, speaker_id) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_dialog_dispatch_store_opening(store: isize) {
    unsafe { dialog::dispatch_store_opening(store) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_dialog_dispatch_show_replies(
    self_ptr: isize,
    num_replies: i32,
    replies: isize,
    indices: isize,
    num_old_replies: i32,
    page_id: u32,
    continue_flag: i32,
) -> i64 {
    unsafe {
        dialog::dispatch_show_replies(
            self_ptr,
            num_replies,
            replies,
            indices,
            num_old_replies,
            page_id,
            continue_flag,
        )
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_dialog_paint_blocked(gui_ptr: isize, has_atlas: u8) -> u8 {
    dialog::paint_blocked_reason(gui_ptr, has_atlas != 0) as u8
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_dialog_resolve_portrait(
    speaker_id: u32,
    out: *mut u8,
    cap: usize,
) -> usize {
    let buf = unsafe { slice_mut_or_empty(out, cap) };
    dialog::resolve_portrait(speaker_id, buf)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_dialog_send_reply(
    dialog_id: u32,
    reply_index: u32,
    is_abort: u8,
    page_id: u32,
) -> i32 {
    dialog::send_reply(dialog_id, reply_index, is_abort, page_id)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_dialog_read_reply(
    replies: isize,
    indices: isize,
    idx: usize,
    out_ptr: *mut *const u8,
    out_len: *mut usize,
    out_server_idx: *mut u32,
) {
    let (slice, server_idx) = unsafe { dialog::read_reply_entry(replies, indices, idx) };
    if !out_ptr.is_null() {
        unsafe { *out_ptr = slice.as_ptr() };
    }
    if !out_len.is_null() {
        unsafe { *out_len = slice.len() };
    }
    if !out_server_idx.is_null() {
        unsafe { *out_server_idx = server_idx };
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_dialog_classify_node(num_replies: i32, continue_flag: i32) -> u8 {
    classify_node(num_replies, continue_flag) as u8
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_dialog_selectable_reply_count(num_replies: i32, num_old: i32) -> i32 {
    if num_replies < 0 {
        return 0;
    }
    selectable_reply_count(num_replies, num_old)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_dialog_escape_action(
    node: u8,
    has_first_reply: u8,
    first_reply_idx: u32,
    out: *mut EscapeAction,
) {
    if out.is_null() {
        return;
    }
    let kind = match node {
        1 => NodeKind::Continue,
        2 => NodeKind::EndDialog,
        _ => NodeKind::Replies,
    };
    unsafe { *out = escape_action(kind, has_first_reply != 0, first_reply_idx) };
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_dialog_classify_key(
    visible: u8,
    open: u8,
    sdl_key: u32,
    ctrl_held: u8,
    out: *mut DialogKeyAction,
) {
    if !out.is_null() {
        unsafe { *out = classify_key(visible != 0, open != 0, sdl_key, ctrl_held != 0) };
    }
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_dialog_advance_anim(
    state: *mut DialogAnimState,
    now_ms: i64,
    body_target: f32,
    open_gen: i32,
    content_gen: i32,
    win_target: f32,
    content_target: f32,
    anim_enabled: u8,
    fade_in_ms: f32,
    fade_out_ms: f32,
) {
    if state.is_null() {
        return;
    }
    advance_anim(
        unsafe { &mut *state },
        now_ms,
        body_target,
        open_gen,
        content_gen,
        win_target,
        content_target,
        anim_enabled != 0,
        fade_in_ms,
        fade_out_ms,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn null_pointer_safety_across_all_exports() {
        unsafe {
            assert_eq!(cxrs_bandwords_init(core::ptr::null_mut(), core::ptr::null_mut()), 0);
            assert_eq!(cxrs_nameplate_init(core::ptr::null_mut(), core::ptr::null_mut(), 0, 0, 0), 0);
            assert_eq!(cxrs_combat_text_init(core::ptr::null_mut(), core::ptr::null_mut(), 0), 0);
            assert_eq!(cxrs_dialog_init(core::ptr::null_mut(), core::ptr::null_mut(), core::ptr::null()), 0);

            assert_eq!(cxrs_nameplate_anchor_raw(0, core::ptr::null_mut(), core::ptr::null_mut()), 0);
            cxrs_nameplate_position(0, core::ptr::null_mut(), core::ptr::null_mut(), core::ptr::null_mut());
            assert_eq!(cxrs_nameplate_override_text(0, core::ptr::null_mut(), 0), 0);
            assert_eq!(cxrs_nameplate_creature_name(0, 5, core::ptr::null_mut(), 0), 0);
            assert_eq!(cxrs_nameplate_placeable_name(0, core::ptr::null_mut(), 0), 0);
            assert_eq!(cxrs_nameplate_portrait(0, 3, core::ptr::null_mut(), 0), 0);
            cxrs_plate_measure(0.0, 1, 0.0, 0, 0, 14.0, 1.0, 0, 0, 0.0, core::ptr::null_mut());
            cxrs_plate_measure_card(0.0, 0.0, 0, 0, 14.0, 4.0, 1.0, core::ptr::null_mut());
            cxrs_plate_card_parts(0, 0, 0, 0, 0, core::ptr::null_mut());
            cxrs_plate_place_override(0, 0, 0, 0, core::ptr::null_mut());
            cxrs_plate_separate(
                core::ptr::null(),
                core::ptr::null_mut(),
                core::ptr::null(),
                core::ptr::null(),
                0,
                core::ptr::null(),
                0,
                2.0,
                720.0,
            );
            assert_eq!(
                cxrs_plate_order_by_recency(
                    core::ptr::null_mut(),
                    core::ptr::null(),
                    core::ptr::null(),
                    core::ptr::null(),
                    0
                ),
                0
            );
            assert_eq!(
                cxrs_floaty_choose_admit_slot(
                    core::ptr::null(),
                    core::ptr::null(),
                    core::ptr::null(),
                    core::ptr::null(),
                    core::ptr::null(),
                    0,
                    1,
                    0,
                    3,
                    core::ptr::null_mut()
                ),
                0
            );
            cxrs_dialog_advance_anim(
                core::ptr::null_mut(),
                0,
                100.0,
                0,
                0,
                1.0,
                1.0,
                1,
                100.0,
                100.0,
            );
            cxrs_dialog_read_reply(
                0,
                0,
                0,
                core::ptr::null_mut(),
                core::ptr::null_mut(),
                core::ptr::null_mut(),
            );
        }
    }

    #[test]
    fn abi_struct_sizes_and_pure_roundtrips() {
        assert_eq!(size_of::<PlateMetrics>(), 48);
        assert_eq!(size_of::<CardMetrics>(), 24);
        assert_eq!(size_of::<CardPartsResult>(), 4);
        assert_eq!(size_of::<OverridePlacement>(), 24);
        assert_eq!(size_of::<ChannelStyleSpec>(), 12);
        assert_eq!(size_of::<AdmitDecision>(), 12);
        assert_eq!(size_of::<EscapeAction>(), 8);
        assert_eq!(size_of::<DialogKeyAction>(), 8);
        assert_eq!(size_of::<DialogAnimState>(), 32);
        assert_eq!(size_of::<DialogCallbacks>(), 7 * size_of::<usize>());

        let font = b"FNT_FLOATY_SMAL";
        assert_eq!(unsafe { cxrs_combat_text_is_damage_font(font.as_ptr(), font.len()) }, 1);
        assert_eq!(cxrs_nameplate_decay(10, 1.0, 0.0), 4.0);
        assert_eq!(cxrs_dialog_paint_blocked(0, 1), 1);
        assert_eq!(cxrs_dialog_classify_node(0, 0), 2);
        assert_eq!(cxrs_dialog_selectable_reply_count(3, 1), 2);
    }
}
