//! Phase 18 Slice 6 (`alloy_seam_assets`) C ABI exports and Miri alignment/aliasing tests for:
//! - `cx_core::alloy::seam::slots`: `ObjectSlots`, `ObjectSlots.Xform`, `ObjectFns`, `ObjectTex`,
//!   `CreaturePrefetch`, `ModelHotReload`, `SceneSlots`, `CameraSlots`, `TexSeam`, `StringSlots`
//! - `cx_core::alloy::assets::tables`: `TexRegistry` (Arturo/Cycle/Native/core), `TexScan`,
//!   `TexStream`, `ResLocate`, `ModelFeed`, `MtrFeed`, `PltColors`/`PltPalettes`/`PltVerify`,
//!   `MtrDef`/`MtrParams`, `TextFontLoad`/`TextFonts`/`TextMarkup`/`TextQuads`, and pure cores
//!   for `DebugStringService`, `DrawFunnelService`, `MovieService`
//! - `cx_host::services::alloy::misc_services`: live `DebugStringRustService`,
//!   `DrawFunnelRustService`, and `MovieRustService`
//!
//! All multi-field struct outputs are returned via `*mut Out` out-pointers (Win64 ABI).

use core::mem::size_of;

use cx_core::alloy::assets::tables::{
    ArturoStepResult, ArturoTxiParse, AtlasSizeResult, CycleStepResult, DebugCaptureOutcome,
    DebugPlaceResult, DebugPostRecord, DrawFunnelVerdict, EnhancePixelResult, FontNameParse,
    GlyphCoordsResult, GlyphTrimResult, MarkupStepResult, ModelKeySplit, MovieDrawDecision,
    MoviePendingFrame, MoviePlateFit, MtrLineClassification, PLT_LAYERS, PLT_WORDS_PER_RECORD,
    PltClampResult, PltComposePlan, PltRecordPack, PltWordIndexCheck, ResLoosePathResult,
    SnapOrthoResult, TexScanCellBounds, TextMarkupRing, TextQuadAllocPlan, TxiCycleParse,
    arturo_clamp_grid, arturo_is_pow2, arturo_step_clock, debug_clamp_alpha, debug_clamp_grid_cell,
    debug_face_px, debug_place, debug_sanitize_channel, debug_slice_text_len,
    draw_funnel_boot_verdict, draw_funnel_parse_mode, model_feed_split_key, movie_age_present,
    movie_is_on_screen, movie_plate_fit, movie_validate_frame_dims, mtr_clamp_emissive,
    mtr_clamp_ext_unit, mtr_classify_line, mtr_extract_render_hint, mtr_feed_enqueue_decision,
    mtr_parse_flag, mtr_sanitize_int_param, plt_clamp_row, plt_compose_plan, plt_compose_slot,
    plt_pack_record_words, plt_row_is_graded, plt_unpack_row, plt_verify_pixel_bytes,
    plt_word_index, res_locate_fnv1a_lower, res_locate_loose_path_plan, tex_scan_cell_bounds,
    tex_scan_dxt_bytes, tex_stream_budget_ms, tex_stream_can_hold, tex_stream_segment,
    text_crop_width, text_enhance_pixel, text_fit_atlas_size, text_glyph_coords, text_glyph_trim,
    text_markup_classify_token, text_markup_step, text_next_pow2, text_parse_font_name,
    text_quads_alloc_plan, text_quads_snap_ortho, text_remap_font_name, text_ttf_slot_source,
    txi_cycle_step, txi_normalize_grid, txi_parse_arturo, txi_parse_cycle,
};
use cx_core::alloy::seam::slots::{
    AttachCapResult, CAMERA_VIEW_PLANES, CameraClipCheck, CameraPickHit, CameraViewportCheck,
    CreaturePartChoice, CreaturePrefetchFlags, HotReloadPartMatch, LineRingSlotPlan,
    LodParseResult, MatParamKind, ObjectTexReplaceMode, ScaleChannelResult, SkyAlphaStep,
    TwinBodyPartResult, TxiSamplerParse, camera_behavior_index_valid,
    camera_hit_view_volume_nearest, camera_pick_budget_allow, camera_slot_index_valid,
    camera_validate_clip, camera_validate_viewport, camera_view_plane_valid,
    creature_decode_flags, creature_select_part_variation, hot_reload_match_part_snap,
    object_apply_scale_channel, object_attach_grow_cap, object_attach_mode, object_carry_next_cap,
    object_gather_can_descend, object_parse_lod_tokens, object_part_range_valid,
    object_tex_classify_replace, object_tex_is_clear_env, object_try_twin_body_part,
    scene_geom_fade_enabled, scene_geom_fade_valid, scene_set_sky_alpha, scene_sky_slot_valid,
    scene_slot_index_valid, string_line_ring_plan, string_slot_index_valid,
    tex_seam_classify_mat_param, tex_seam_parse_txi_attrs, tex_seam_same_material,
};
use cx_host::runtime::frame::FrameHost;
use cx_host::runtime::hooks::HookManager;
use cx_host::services::alloy::misc_services::{
    DebugConsumeResult, DebugDrawCb, DebugStringRustService, DrawFunnelRustService, MovieDrawCb,
    MovieRustService, debug_capture, debug_commit_and_consume, debug_consume_only, debug_copy_text,
    debug_count, debug_get_post, debug_is_armed, debug_is_unchanged, debug_overflowed, debug_reset,
    debug_set_armed, debug_set_draw_callback, funnel_evaluate_boot, funnel_is_armed,
    funnel_last_verdict, funnel_mode, funnel_reset, funnel_set_armed, movie_age_present_host,
    movie_evaluate_draw, movie_frames_drawn, movie_idle_count, movie_is_armed,
    movie_is_on_screen_host, movie_is_stood, movie_note_drawn, movie_peek_pending,
    movie_record_show_frame, movie_reset, movie_set_draw_callback, movie_set_idle_count,
    movie_set_stood, movie_take_pending,
};

use crate::host::services::init_rust_service;
use crate::ranges_disjoint;

#[inline]
fn mut_ptr_ok<T>(p: *mut T) -> bool {
    !p.is_null() && p.is_aligned()
}

#[inline]
fn const_ptr_ok<T>(p: *const T) -> bool {
    !p.is_null() && p.is_aligned()
}

#[inline]
unsafe fn slice_from_raw<'a, T>(ptr: *const T, len: usize) -> Option<&'a [T]> {
    if len == 0 {
        return Some(&[]);
    }
    let elem = size_of::<T>();
    if ptr.is_null() || !ptr.is_aligned() || elem == 0 || len > (isize::MAX as usize) / elem {
        return None;
    }
    Some(unsafe { core::slice::from_raw_parts(ptr, len) })
}

#[inline]
unsafe fn slice_from_raw_mut<'a, T>(ptr: *mut T, len: usize) -> Option<&'a mut [T]> {
    if len == 0 {
        return Some(&mut []);
    }
    let elem = size_of::<T>();
    if ptr.is_null() || !ptr.is_aligned() || elem == 0 || len > (isize::MAX as usize) / elem {
        return None;
    }
    Some(unsafe { core::slice::from_raw_parts_mut(ptr, len) })
}

#[inline]
unsafe fn opt_fn<T: Copy>(addr: usize) -> Option<T> {
    if addr == 0 || size_of::<T>() != size_of::<usize>() {
        None
    } else {
        let p = core::ptr::with_exposed_provenance::<()>(addr);
        Some(unsafe { core::mem::transmute_copy::<*const (), T>(&p) })
    }
}

// ===========================================================================
// 1. Seam Slots: ObjectSlots / ObjectFns / ObjectTex / CreaturePrefetch / HotReload
// ===========================================================================

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_seam_assets_obj_attach_mode(flags: i32) -> u8 {
    object_attach_mode(flags)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_seam_assets_obj_attach_grow_cap(
    count: usize,
    cap: usize,
    out: *mut AttachCapResult,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = object_attach_grow_cap(count, cap) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_seam_assets_obj_carry_next_cap(
    len: usize,
    top: usize,
    out: *mut AttachCapResult,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = object_carry_next_cap(len, top) };
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_seam_assets_obj_gather_can_descend(depth: usize) -> u8 {
    u8::from(object_gather_can_descend(depth))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_seam_assets_obj_part_range_valid(
    first: i32,
    count: i32,
    max_parts: usize,
) -> u8 {
    u8::from(object_part_range_valid(first, count, max_parts))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_seam_assets_obj_apply_scale_channel(
    ch0: f32,
    ch1: f32,
    scale: f32,
    channel: i32,
    has_model: u8,
    out: *mut ScaleChannelResult,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = object_apply_scale_channel(ch0, ch1, scale, channel, has_model != 0) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_seam_assets_obj_try_twin_body_part(
    resref: *const u8,
    len: usize,
    out: *mut TwinBodyPartResult,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    let Some(s) = (unsafe { slice_from_raw(resref, len) }) else {
        return 0;
    };
    unsafe { *out = object_try_twin_body_part(s) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_seam_assets_obj_parse_lod_tokens(
    text: *const u8,
    len: usize,
    out: *mut LodParseResult,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    let Some(s) = (unsafe { slice_from_raw(text, len) }) else {
        return 0;
    };
    unsafe { *out = object_parse_lod_tokens(s) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_seam_assets_creature_decode_flags(
    flags: u8,
    hide_tail: u8,
    hide_wing: u8,
    has_helm: u8,
    out: *mut CreaturePrefetchFlags,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = creature_decode_flags(flags, hide_tail != 0, hide_wing != 0, has_helm != 0) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_seam_assets_creature_select_part_var(
    slot: usize,
    armor_worn: u8,
    armor_var: u16,
    body_var: u16,
    out: *mut CreaturePartChoice,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = creature_select_part_variation(slot, armor_worn != 0, armor_var, body_var) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_seam_assets_obj_tex_classify_replace(
    slot: i32,
    to_len: usize,
    has_rows: u8,
    subtree: u8,
    kind: u8,
    out: *mut ObjectTexReplaceMode,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe {
        *out = object_tex_classify_replace(slot, to_len, has_rows != 0, subtree != 0, kind);
    }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_seam_assets_obj_tex_is_clear_env(
    name: *const u8,
    len: usize,
) -> u8 {
    let Some(s) = (unsafe { slice_from_raw(name, len) }) else {
        return 0;
    };
    u8::from(object_tex_is_clear_env(s))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_seam_assets_hot_reload_match_part_snap(
    target_lod: u8,
    lods: *const u8,
    consumed: *const u8,
    name_matches: *const u8,
    len: usize,
    out: *mut HotReloadPartMatch,
) -> u8 {
    if !mut_ptr_ok(out) || len > (i32::MAX as usize) {
        return 0;
    }
    let Some(sl) = (unsafe { slice_from_raw(lods, len) }) else {
        return 0;
    };
    let Some(sc) = (unsafe { slice_from_raw(consumed, len) }) else {
        return 0;
    };
    let Some(sm) = (unsafe { slice_from_raw(name_matches, len) }) else {
        return 0;
    };
    unsafe { *out = hot_reload_match_part_snap(target_lod, sl, sc, sm) };
    1
}

// ===========================================================================
// 2. Seam Slots: SceneSlots / CameraSlots / TexSeam / StringSlots
// ===========================================================================

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_seam_assets_scene_geom_fade_valid(props: i32) -> u8 {
    u8::from(scene_geom_fade_valid(props))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_seam_assets_scene_geom_fade_enabled(props: i32) -> u8 {
    u8::from(scene_geom_fade_enabled(props))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_seam_assets_scene_sky_slot_valid(slot: i32) -> u8 {
    u8::from(scene_sky_slot_valid(slot))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_seam_assets_scene_slot_index_valid(slot: i32) -> u8 {
    u8::from(scene_slot_index_valid(slot))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_seam_assets_scene_set_sky_alpha(
    cur: i32,
    desired: i32,
    cur_t: f32,
    alpha: f32,
    mode: i32,
    out: *mut SkyAlphaStep,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = scene_set_sky_alpha(cur, desired, cur_t, alpha, mode) };
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_seam_assets_camera_behavior_valid(index: i32) -> u8 {
    u8::from(camera_behavior_index_valid(index))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_seam_assets_camera_view_plane_valid(index: i32) -> u8 {
    u8::from(camera_view_plane_valid(index))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_seam_assets_camera_slot_valid(slot: i32) -> u8 {
    u8::from(camera_slot_index_valid(slot))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_seam_assets_camera_pick_budget_allow(
    world: u8,
    cam_index: i32,
    max_cameras: usize,
    world_said: i32,
    world_max: i32,
    gui_said: i32,
    gui_max: i32,
) -> u8 {
    u8::from(camera_pick_budget_allow(
        world != 0,
        cam_index,
        max_cameras,
        world_said,
        world_max,
        gui_said,
        gui_max,
    ))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_seam_assets_camera_validate_viewport(
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    out: *mut CameraViewportCheck,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = camera_validate_viewport(x, y, w, h) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_seam_assets_camera_validate_clip(
    near: f32,
    far: f32,
    out: *mut CameraClipCheck,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = camera_validate_clip(near, far) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_seam_assets_camera_hit_view_volume_nearest(
    from3: *const f32,
    to3: *const f32,
    eye3: *const f32,
    best_far: f32,
    planes24: *const f32,
    out: *mut CameraPickHit,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    let Some(f) = (unsafe { slice_from_raw(from3, 3) }) else {
        return 0;
    };
    let Some(t) = (unsafe { slice_from_raw(to3, 3) }) else {
        return 0;
    };
    let Some(e) = (unsafe { slice_from_raw(eye3, 3) }) else {
        return 0;
    };
    let Some(pl) = (unsafe { slice_from_raw(planes24, CAMERA_VIEW_PLANES * 4) }) else {
        return 0;
    };
    let mut planes = [[0.0f32; 4]; CAMERA_VIEW_PLANES];
    for i in 0..CAMERA_VIEW_PLANES {
        planes[i] = [pl[i * 4], pl[i * 4 + 1], pl[i * 4 + 2], pl[i * 4 + 3]];
    }
    unsafe {
        *out = camera_hit_view_volume_nearest(
            [f[0], f[1], f[2]],
            [t[0], t[1], t[2]],
            [e[0], e[1], e[2]],
            best_far,
            &planes,
        );
    }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_seam_assets_tex_seam_parse_txi_attrs(
    attrs: *const u8,
    len: usize,
    out: *mut TxiSamplerParse,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    let Some(s) = (unsafe { slice_from_raw(attrs, len) }) else {
        return 0;
    };
    unsafe { *out = tex_seam_parse_txi_attrs(s) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_seam_assets_tex_seam_classify_mat_param(
    name: *const u8,
    name_len: usize,
    value: *const u8,
    value_len: usize,
    out: *mut MatParamKind,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    let Some(ns) = (unsafe { slice_from_raw(name, name_len) }) else {
        return 0;
    };
    let Some(vs) = (unsafe { slice_from_raw(value, value_len) }) else {
        return 0;
    };
    unsafe { *out = tex_seam_classify_mat_param(ns, vs) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_seam_assets_tex_seam_same_material(
    a: *const u8,
    a_len: usize,
    b: *const u8,
    b_len: usize,
) -> u8 {
    let Some(sa) = (unsafe { slice_from_raw(a, a_len) }) else {
        return 0;
    };
    let Some(sb) = (unsafe { slice_from_raw(b, b_len) }) else {
        return 0;
    };
    u8::from(tex_seam_same_material(sa, sb))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_seam_assets_string_slot_valid(slot: i32) -> u8 {
    u8::from(string_slot_index_valid(slot))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_seam_assets_string_line_ring_plan(
    next: usize,
    cur_cap: usize,
    src_len: usize,
    out: *mut LineRingSlotPlan,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = string_line_ring_plan(next, cur_cap, src_len) };
    1
}

// ===========================================================================
// 3. Assets Tables: TexRegistry / TexScan / TexStream / ResLocate / Feeds
// ===========================================================================

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_seam_assets_arturo_clamp_grid(n: i32) -> i32 {
    arturo_clamp_grid(n, n).0
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_seam_assets_arturo_is_pow2(n: i32) -> u8 {
    u8::from(arturo_is_pow2(n))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_seam_assets_txi_normalize_grid(
    num_x: i32,
    num_y: i32,
    out_x: *mut i32,
    out_y: *mut i32,
) -> u8 {
    if !mut_ptr_ok(out_x)
        || !mut_ptr_ok(out_y)
        || !ranges_disjoint(out_x, 1, out_y, 1)
    {
        return 0;
    }
    let (nx, ny) = txi_normalize_grid(num_x, num_y);
    unsafe {
        *out_x = nx;
        *out_y = ny;
    }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_seam_assets_txi_cycle_step(
    acc: f32,
    dt: f32,
    fps: f32,
    frame: i32,
    num_x: i32,
    num_y: i32,
    out: *mut CycleStepResult,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = txi_cycle_step(acc, dt, fps, frame, num_x, num_y) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_seam_assets_arturo_step_clock(
    acc: f32,
    dt: f32,
    sub: i32,
    phase: f32,
    speed: f32,
    out: *mut ArturoStepResult,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = arturo_step_clock(acc, dt, sub, phase, speed) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_seam_assets_txi_parse_cycle(
    txi: *const u8,
    len: usize,
    out: *mut TxiCycleParse,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    let Some(s) = (unsafe { slice_from_raw(txi, len) }) else {
        return 0;
    };
    unsafe { *out = txi_parse_cycle(s) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_seam_assets_txi_parse_arturo(
    txi: *const u8,
    len: usize,
    out: *mut ArturoTxiParse,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    let Some(s) = (unsafe { slice_from_raw(txi, len) }) else {
        return 0;
    };
    unsafe { *out = txi_parse_arturo(s) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_seam_assets_tex_scan_cell_bounds(
    w: i32,
    h: i32,
    bpp: i32,
    nx_raw: i32,
    ny_raw: i32,
    cell: i32,
    out: *mut TexScanCellBounds,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = tex_scan_cell_bounds(w, h, bpp, nx_raw, ny_raw, cell) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_seam_assets_tex_scan_dxt_bytes(
    hdr: i32,
    w: i32,
    h: i32,
    dxt5: u8,
    out_bytes: *mut usize,
) -> u8 {
    if !mut_ptr_ok(out_bytes) {
        return 0;
    }
    match tex_scan_dxt_bytes(hdr, w, h, dxt5 != 0) {
        Some(n) => {
            unsafe { *out_bytes = n };
            1
        }
        None => {
            unsafe { *out_bytes = 0 };
            0
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_seam_assets_tex_stream_budget_ms(
    in_load_area: u8,
    lightmap_held: u8,
    transition_active: u8,
    placed: i64,
) -> i32 {
    tex_stream_budget_ms(
        in_load_area != 0,
        lightmap_held != 0,
        transition_active != 0,
        placed,
    )
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_seam_assets_tex_stream_segment(
    in_load_area: u8,
    sent: i64,
    placed: i64,
) -> u8 {
    tex_stream_segment(in_load_area != 0, sent, placed)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_seam_assets_tex_stream_can_hold(count: i32, hold_cap: usize) -> u8 {
    u8::from(tex_stream_can_hold(count, hold_cap))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_seam_assets_res_locate_fnv1a_lower(
    bytes: *const u8,
    len: usize,
) -> u64 {
    let Some(s) = (unsafe { slice_from_raw(bytes, len) }) else {
        return 0xCBF2_9CE4_8422_2325;
    };
    res_locate_fnv1a_lower(s)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_seam_assets_res_locate_loose_path_plan(
    dir: *const u8,
    dir_len: usize,
    resref: *const u8,
    resref_len: usize,
    out: *mut ResLoosePathResult,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    let Some(ds) = (unsafe { slice_from_raw(dir, dir_len) }) else {
        return 0;
    };
    let Some(rs) = (unsafe { slice_from_raw(resref, resref_len) }) else {
        return 0;
    };
    unsafe { *out = res_locate_loose_path_plan(ds, rs) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_seam_assets_model_feed_split_key(
    key: *const u8,
    len: usize,
    out: *mut ModelKeySplit,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    let Some(s) = (unsafe { slice_from_raw(key, len) }) else {
        return 0;
    };
    unsafe { *out = model_feed_split_key(s) };
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_seam_assets_mtr_feed_enqueue_decision(
    queued_count: usize,
    already_queued: u8,
    already_known: u8,
) -> u8 {
    mtr_feed_enqueue_decision(queued_count, already_queued != 0, already_known != 0)
}

// ===========================================================================
// 4. Assets Tables: PltColors / PltPalettes / PltVerify / MtrDef / MtrParams
// ===========================================================================

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_seam_assets_plt_clamp_row(
    row: i32,
    out: *mut PltClampResult,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = plt_clamp_row(row) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_seam_assets_plt_pack_record_words(
    rows10: *const u16,
    clamp: u8,
    rows_only: u8,
    out: *mut PltRecordPack,
) -> u8 {
    if !mut_ptr_ok(out) || !const_ptr_ok(rows10) {
        return 0;
    }
    if !ranges_disjoint(rows10, PLT_LAYERS, out, 1) {
        return 0;
    }
    let Some(r) = (unsafe { slice_from_raw(rows10, PLT_LAYERS) }) else {
        return 0;
    };
    let mut arr = [0u16; PLT_LAYERS];
    arr.copy_from_slice(r);
    unsafe { *out = plt_pack_record_words(&arr, clamp != 0, rows_only != 0) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_seam_assets_plt_unpack_row(
    words6: *const u32,
    layer: usize,
) -> u16 {
    if layer >= PLT_LAYERS {
        return 0;
    }
    let Some(w) = (unsafe { slice_from_raw(words6, PLT_WORDS_PER_RECORD) }) else {
        return 0;
    };
    let mut arr = [0u32; PLT_WORDS_PER_RECORD];
    arr.copy_from_slice(w);
    plt_unpack_row(&arr, layer)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_seam_assets_plt_word_index(
    slot: i32,
    word: i32,
    max_records: usize,
    words_len: usize,
    out: *mut PltWordIndexCheck,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = plt_word_index(slot, word, max_records, words_len) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_seam_assets_plt_compose_plan(
    slot: i32,
    w: i32,
    h: i32,
    master_len: usize,
    rgba_len: usize,
    out: *mut PltComposePlan,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = plt_compose_plan(slot, w, h, master_len, rgba_len) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_seam_assets_plt_compose_slot(
    master: *mut u8,
    master_len: usize,
    slot: i32,
    rgba: *const u8,
    rgba_len: usize,
    w: i32,
    h: i32,
) -> u8 {
    if !ranges_disjoint(master, master_len, rgba, rgba_len) {
        return 0;
    }
    let Some(m) = (unsafe { slice_from_raw_mut(master, master_len) }) else {
        return 0;
    };
    let Some(r) = (unsafe { slice_from_raw(rgba, rgba_len) }) else {
        return 0;
    };
    u8::from(plt_compose_slot(m, slot, r, w, h))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_seam_assets_plt_row_is_graded(
    row_rgba: *const u8,
    len: usize,
) -> u8 {
    let Some(s) = (unsafe { slice_from_raw(row_rgba, len) }) else {
        return 0;
    };
    u8::from(plt_row_is_graded(s))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_seam_assets_plt_verify_pixel_bytes(
    w: i32,
    h: i32,
    out_bytes: *mut usize,
) -> u8 {
    if !mut_ptr_ok(out_bytes) {
        return 0;
    }
    match plt_verify_pixel_bytes(w, h) {
        Some(n) => {
            unsafe { *out_bytes = n };
            1
        }
        None => {
            unsafe { *out_bytes = 0 };
            0
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_seam_assets_mtr_classify_line(
    line: *const u8,
    len: usize,
    out: *mut MtrLineClassification,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    let Some(s) = (unsafe { slice_from_raw(line, len) }) else {
        return 0;
    };
    unsafe { *out = mtr_classify_line(s) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_seam_assets_mtr_extract_render_hint(
    word: *const u8,
    len: usize,
) -> i32 {
    let Some(s) = (unsafe { slice_from_raw(word, len) }) else {
        return 0;
    };
    mtr_extract_render_hint(s)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_seam_assets_mtr_parse_flag(
    word: *const u8,
    len: usize,
    prev: u8,
) -> u8 {
    let Some(s) = (unsafe { slice_from_raw(word, len) }) else {
        return u8::from(prev != 0);
    };
    u8::from(mtr_parse_flag(s, prev != 0))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_seam_assets_mtr_clamp_ext_unit(v: f32) -> f32 {
    mtr_clamp_ext_unit(v)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_seam_assets_mtr_clamp_emissive(v: f32) -> f32 {
    mtr_clamp_emissive(v)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_seam_assets_mtr_sanitize_int_param(
    v: f32,
    round: u8,
    fallback: i32,
) -> i32 {
    mtr_sanitize_int_param(v, round != 0, fallback)
}

// ===========================================================================
// 5. Assets Tables: TextFontLoad / TextFonts / TextMarkup / TextQuads
// ===========================================================================

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_seam_assets_text_ttf_slot_source(slot: i32) -> i32 {
    text_ttf_slot_source(slot)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_seam_assets_text_next_pow2(v: i32) -> i32 {
    text_next_pow2(v)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_seam_assets_text_crop_width(width: i32, max_x1: i32) -> i32 {
    text_crop_width(width, max_x1)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_seam_assets_text_fit_atlas_size(
    pixel_size: f32,
    glyphs: i32,
    max_width: i32,
    out: *mut AtlasSizeResult,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = text_fit_atlas_size(pixel_size, glyphs, max_width) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_seam_assets_text_parse_font_name(
    name: *const u8,
    len: usize,
    out: *mut FontNameParse,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    let Some(s) = (unsafe { slice_from_raw(name, len) }) else {
        return 0;
    };
    unsafe { *out = text_parse_font_name(s) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_seam_assets_text_remap_font_name(
    name: *const u8,
    len: usize,
    large_dialog: u8,
) -> u8 {
    let Some(s) = (unsafe { slice_from_raw(name, len) }) else {
        return 0;
    };
    text_remap_font_name(s, large_dialog != 0)
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_p18_seam_assets_text_glyph_coords(
    x0: u16,
    y0: u16,
    x1: u16,
    y1: u16,
    xoff: f32,
    yoff: f32,
    xadvance: f32,
    yoff2: f32,
    width: i32,
    height: i32,
    baseline: i32,
    pixel_size: f32,
    out: *mut GlyphCoordsResult,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe {
        *out = text_glyph_coords(
            x0, y0, x1, y1, xoff, yoff, xadvance, yoff2, width, height, baseline, pixel_size,
        );
    }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_seam_assets_text_glyph_trim(
    y0: u16,
    y1: u16,
    height: i32,
    ul_v: f32,
    lr_v: f32,
    out: *mut GlyphTrimResult,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = text_glyph_trim(y0, y1, height, ul_v, lr_v) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_seam_assets_text_enhance_pixel(
    src: *const u8,
    src_len: usize,
    width: usize,
    index: usize,
    contrast: f32,
    outline_brightness: f32,
    outline_opacity: f32,
    out: *mut EnhancePixelResult,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    let Some(s) = (unsafe { slice_from_raw(src, src_len) }) else {
        return 0;
    };
    unsafe {
        *out = text_enhance_pixel(
            s,
            width,
            index,
            contrast,
            outline_brightness,
            outline_opacity,
        );
    }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_seam_assets_text_markup_classify(
    text: *const u8,
    len: usize,
    at: usize,
) -> u32 {
    let Some(s) = (unsafe { slice_from_raw(text, len) }) else {
        return 0;
    };
    text_markup_classify_token(s, at)
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_p18_seam_assets_text_markup_step(
    ring: *mut TextMarkupRing,
    text: *const u8,
    len: usize,
    at: usize,
    r: f32,
    g: f32,
    b: f32,
    a: f32,
    out: *mut MarkupStepResult,
) -> u8 {
    if !mut_ptr_ok(ring) || !mut_ptr_ok(out) {
        return 0;
    }
    if !ranges_disjoint(ring, 1, out, 1)
        || !ranges_disjoint(ring, 1, text, len)
    {
        return 0;
    }
    let Some(s) = (unsafe { slice_from_raw(text, len) }) else {
        return 0;
    };
    let step = text_markup_step(unsafe { &mut *ring }, s, at, [r, g, b, a]);
    unsafe { *out = step };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_seam_assets_text_quads_alloc_plan(
    glyph_budget: i32,
    out: *mut TextQuadAllocPlan,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = text_quads_alloc_plan(glyph_budget) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_seam_assets_text_quads_snap_ortho(
    mvp16: *const f32,
    view_w: i32,
    view_h: i32,
    out: *mut SnapOrthoResult,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    let Some(m) = (unsafe { slice_from_raw(mvp16, 16) }) else {
        return 0;
    };
    let mut arr = [0.0f32; 16];
    arr.copy_from_slice(m);
    unsafe { *out = text_quads_snap_ortho(&arr, view_w, view_h) };
    1
}

// ===========================================================================
// 6. Closed Services: DebugStringRustService, DrawFunnelRustService, MovieRustService
// ===========================================================================

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_seam_assets_debug_init(
    hooks: *mut HookManager,
    frames: *mut FrameHost,
    draw_cb: usize,
) -> u8 {
    if !mut_ptr_ok(hooks) || !mut_ptr_ok(frames) {
        return 0;
    }
    debug_set_draw_callback(unsafe { opt_fn::<DebugDrawCb>(draw_cb) });
    let mut svc = DebugStringRustService;
    unsafe { init_rust_service(&mut svc, hooks, frames) }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_seam_assets_debug_is_armed() -> u8 {
    u8::from(debug_is_armed())
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_seam_assets_debug_set_armed(armed: u8) {
    debug_set_armed(armed != 0);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_seam_assets_debug_place(
    col: i32,
    row: i32,
    len: i32,
    vw: f32,
    vh: f32,
    gui: f32,
    out: *mut DebugPlaceResult,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = debug_place(col, row, len, vw, vh, gui) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_seam_assets_debug_clamp_grid(
    col: i32,
    row: i32,
    len: i32,
    cols: i32,
    rows: i32,
    out_col: *mut i32,
    out_row: *mut i32,
) -> u8 {
    if cols <= 0
        || rows <= 0
        || !mut_ptr_ok(out_col)
        || !mut_ptr_ok(out_row)
        || !ranges_disjoint(out_col, 1, out_row, 1)
    {
        return 0;
    }
    let (cc, cr) = debug_clamp_grid_cell(col, row, len, cols, rows);
    unsafe {
        *out_col = cc;
        *out_row = cr;
    }
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_seam_assets_debug_face_px(gui: f32, atlas_max_px: f32) -> f32 {
    debug_face_px(gui, atlas_max_px)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_seam_assets_debug_clamp_alpha(a: f32) -> f32 {
    debug_clamp_alpha(a)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_seam_assets_debug_sanitize_channel(c: f32) -> f32 {
    debug_sanitize_channel(c)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_seam_assets_debug_slice_len(
    raw: *const u8,
    raw_len: usize,
    out_stored: *mut usize,
    out_full: *mut usize,
) -> u8 {
    if !mut_ptr_ok(out_stored)
        || !mut_ptr_ok(out_full)
        || !ranges_disjoint(out_stored, 1, out_full, 1)
    {
        return 0;
    }
    let Some(s) = (unsafe { slice_from_raw(raw, raw_len) }) else {
        return 0;
    };
    let (l, f) = debug_slice_text_len(s);
    unsafe {
        *out_stored = l;
        *out_full = f;
    }
    1
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_p18_seam_assets_debug_capture(
    bytes: *const u8,
    len: usize,
    col: i32,
    row: i32,
    r: f32,
    g: f32,
    b: f32,
    a: f32,
    out: *mut DebugCaptureOutcome,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    let Some(s) = (unsafe { slice_from_raw(bytes, len) }) else {
        return 0;
    };
    unsafe { *out = debug_capture(s, col, row, r, g, b, a) };
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_seam_assets_debug_count() -> u32 {
    debug_count() as u32
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_seam_assets_debug_overflowed() -> u8 {
    u8::from(debug_overflowed())
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_seam_assets_debug_get_post(
    idx: u32,
    out: *mut DebugPostRecord,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    match debug_get_post(idx as usize) {
        Some(p) => {
            unsafe { *out = p };
            1
        }
        None => 0,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_seam_assets_debug_copy_text(
    idx: u32,
    out_buf: *mut u8,
    cap: usize,
) -> usize {
    let Some(dst) = (unsafe { slice_from_raw_mut(out_buf, cap) }) else {
        return 0;
    };
    debug_copy_text(idx as usize, dst)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_seam_assets_debug_is_unchanged(vw: i32, vh: i32, gui: f32) -> u8 {
    u8::from(debug_is_unchanged(vw, vh, gui))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_seam_assets_debug_commit_and_consume(
    vw: i32,
    vh: i32,
    gui: f32,
    out: *mut DebugConsumeResult,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = debug_commit_and_consume(vw, vh, gui) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_seam_assets_debug_consume_only(
    out: *mut DebugConsumeResult,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = debug_consume_only() };
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_seam_assets_debug_reset() {
    debug_reset();
}

// --- DrawFunnelRustService ---

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_p18_seam_assets_funnel_init(
    hooks: *mut HookManager,
    frames: *mut FrameHost,
    alloy_enabled: u8,
    mode: *const u8,
    mode_len: usize,
    symbols_resolved: u8,
    out: *mut DrawFunnelVerdict,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    let Some(ms) = (unsafe { slice_from_raw(mode, mode_len) }) else {
        return 0;
    };
    let verdict = funnel_evaluate_boot(alloy_enabled != 0, ms, symbols_resolved != 0);
    unsafe { *out = verdict };
    if mut_ptr_ok(hooks) && mut_ptr_ok(frames) {
        let mut svc = DrawFunnelRustService;
        let _ = unsafe { init_rust_service(&mut svc, hooks, frames) };
    }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_seam_assets_funnel_parse_mode(
    mode: *const u8,
    len: usize,
) -> u8 {
    let Some(ms) = (unsafe { slice_from_raw(mode, len) }) else {
        return 0;
    };
    draw_funnel_parse_mode(ms)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_seam_assets_funnel_boot_verdict(
    alloy_enabled: u8,
    mode_code: u8,
    symbols_resolved: u8,
    out: *mut DrawFunnelVerdict,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe {
        *out = draw_funnel_boot_verdict(alloy_enabled != 0, mode_code, symbols_resolved != 0);
    }
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_seam_assets_funnel_is_armed() -> u8 {
    u8::from(funnel_is_armed())
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_seam_assets_funnel_set_armed(armed: u8) {
    funnel_set_armed(armed != 0);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_seam_assets_funnel_mode() -> u8 {
    funnel_mode()
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_seam_assets_funnel_last_verdict(
    out: *mut DrawFunnelVerdict,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = funnel_last_verdict() };
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_seam_assets_funnel_reset() {
    funnel_reset();
}

// --- MovieRustService ---

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_seam_assets_movie_init(
    hooks: *mut HookManager,
    frames: *mut FrameHost,
    draw_cb: usize,
) -> u8 {
    if !mut_ptr_ok(hooks) || !mut_ptr_ok(frames) {
        return 0;
    }
    movie_set_draw_callback(unsafe { opt_fn::<MovieDrawCb>(draw_cb) });
    let mut svc = MovieRustService;
    unsafe { init_rust_service(&mut svc, hooks, frames) }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_seam_assets_movie_is_armed() -> u8 {
    u8::from(movie_is_armed())
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_seam_assets_movie_plate_fit(
    frame_w: i32,
    frame_h: i32,
    screen_w: i32,
    screen_h: i32,
    out: *mut MoviePlateFit,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = movie_plate_fit(frame_w, frame_h, screen_w, screen_h) };
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_seam_assets_movie_age_present_pure(idle: u32) -> u32 {
    movie_age_present(idle)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_seam_assets_movie_is_on_screen_pure(idle: u32) -> u8 {
    u8::from(movie_is_on_screen(idle))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_seam_assets_movie_validate_frame_dims(
    frame_w: i32,
    frame_h: i32,
    tex_w: i32,
    tex_h: i32,
) -> u8 {
    u8::from(movie_validate_frame_dims(frame_w, frame_h, tex_w, tex_h))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_seam_assets_movie_on_screen() -> u8 {
    u8::from(movie_is_on_screen_host())
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_seam_assets_movie_idle_count() -> u32 {
    movie_idle_count()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_seam_assets_movie_set_idle_count(idle: u32) {
    movie_set_idle_count(idle);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_seam_assets_movie_age_present() -> u32 {
    movie_age_present_host()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_seam_assets_movie_record_show_frame(
    self_ptr: usize,
    frame_w: i32,
    frame_h: i32,
    tex_w: i32,
    tex_h: i32,
) {
    movie_record_show_frame(self_ptr, frame_w, frame_h, tex_w, tex_h);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_seam_assets_movie_take_pending(
    out: *mut MoviePendingFrame,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = movie_take_pending() };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_seam_assets_movie_peek_pending(
    out: *mut MoviePendingFrame,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = movie_peek_pending() };
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_seam_assets_movie_is_stood() -> u8 {
    u8::from(movie_is_stood())
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_seam_assets_movie_set_stood(stood: u8) {
    movie_set_stood(stood != 0);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_seam_assets_movie_note_drawn() -> u64 {
    movie_note_drawn()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_seam_assets_movie_frames_drawn() -> u64 {
    movie_frames_drawn()
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_p18_seam_assets_movie_evaluate_draw(
    pending: *const MoviePendingFrame,
    has_screen_syms: u8,
    screen_w: i32,
    screen_h: i32,
    on_vulkan_null_gl: u8,
    screen_owner_armed: u8,
    knob_movie: u8,
    out: *mut MovieDrawDecision,
) -> u8 {
    if !const_ptr_ok(pending) || !mut_ptr_ok(out) {
        return 0;
    }
    if !ranges_disjoint(pending, 1, out, 1) {
        return 0;
    }
    let p = unsafe { *pending };
    unsafe {
        *out = movie_evaluate_draw(
            &p,
            has_screen_syms != 0,
            screen_w,
            screen_h,
            on_vulkan_null_gl != 0,
            screen_owner_armed != 0,
            knob_movie != 0,
        );
    }
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_seam_assets_movie_reset() {
    movie_reset();
}

// ===========================================================================
// Miri-Compatible FFI Alignment, Null, Zero-Len, Aliasing & Roundtrip Tests
// ===========================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::MisalignedBuf;
    use cx_core::alloy::assets::tables::{
        DEBUG_CAP_ACCEPTED, DRAW_MODE_BATCH, DRAW_VERDICT_ARMED, PLT_SLOTS, PLT_SLOT_BYTES,
    };
    use cx_core::alloy::seam::slots::MAT_PARAM_ROUGHNESS;

    #[test]
    fn ffi_rejects_null_and_misaligned_out_pointers() {
        let mut a = MisalignedBuf::<512>::zeroed();
        let mut b = MisalignedBuf::<512>::zeroed();

        unsafe {
            assert_eq!(
                cxrs_p18_seam_assets_debug_init(a.mut_ptr::<HookManager>(), b.mut_ptr::<FrameHost>(), 0),
                0
            );
            assert_eq!(
                cxrs_p18_seam_assets_movie_init(a.mut_ptr::<HookManager>(), b.mut_ptr::<FrameHost>(), 0),
                0
            );
            assert_eq!(
                cxrs_p18_seam_assets_obj_attach_grow_cap(0, 0, core::ptr::null_mut()),
                0
            );
            assert_eq!(
                cxrs_p18_seam_assets_obj_attach_grow_cap(0, 0, a.mut_ptr::<AttachCapResult>()),
                0
            );
            assert_eq!(
                cxrs_p18_seam_assets_scene_set_sky_alpha(0, 0, 0.0, 0.5, 1, a.mut_ptr::<SkyAlphaStep>()),
                0
            );
            assert_eq!(
                cxrs_p18_seam_assets_movie_plate_fit(640, 480, 1920, 1080, core::ptr::null_mut()),
                0
            );
            assert_eq!(
                cxrs_p18_seam_assets_movie_plate_fit(640, 480, 1920, 1080, a.mut_ptr::<MoviePlateFit>()),
                0
            );
            assert_eq!(
                cxrs_p18_seam_assets_debug_place(0, 0, 5, 800.0, 600.0, 1.0, a.mut_ptr::<DebugPlaceResult>()),
                0
            );
            assert_eq!(
                cxrs_p18_seam_assets_plt_word_index(0, 0, 10, 60, a.mut_ptr::<PltWordIndexCheck>()),
                0
            );
            assert_eq!(
                cxrs_p18_seam_assets_plt_pack_record_words(a.ptr::<u16>(), 0, 0, b.mut_ptr::<PltRecordPack>()),
                0
            );
            assert_eq!(
                cxrs_p18_seam_assets_tex_scan_cell_bounds(64, 64, 4, 1, 1, 0, a.mut_ptr::<TexScanCellBounds>()),
                0
            );
            assert_eq!(
                cxrs_p18_seam_assets_text_quads_alloc_plan(10, a.mut_ptr::<TextQuadAllocPlan>()),
                0
            );
            assert_eq!(
                cxrs_p18_seam_assets_text_markup_step(
                    a.mut_ptr::<TextMarkupRing>(),
                    b"<c\xFF\x01\x02>".as_ptr(),
                    6,
                    0,
                    1.0,
                    1.0,
                    1.0,
                    1.0,
                    b.mut_ptr::<MarkupStepResult>(),
                ),
                0
            );
            assert_eq!(
                cxrs_p18_seam_assets_camera_hit_view_volume_nearest(
                    a.ptr::<f32>(),
                    a.ptr::<f32>(),
                    a.ptr::<f32>(),
                    100.0,
                    a.ptr::<f32>(),
                    b.mut_ptr::<CameraPickHit>(),
                ),
                0
            );
        }
    }

    #[test]
    fn ffi_rejects_aliased_buffers_and_handles_zero_len() {
        let mut buf = [0u8; 64];
        unsafe {
            assert_eq!(
                cxrs_p18_seam_assets_plt_compose_slot(
                    buf.as_mut_ptr(),
                    buf.len(),
                    0,
                    buf.as_ptr(),
                    buf.len(),
                    4,
                    4,
                ),
                0
            );
            let mut v = 0i32;
            assert_eq!(cxrs_p18_seam_assets_txi_normalize_grid(2, 2, &mut v, &mut v), 0);
            let mut parse = TxiSamplerParse::default();
            assert_eq!(
                cxrs_p18_seam_assets_tex_seam_parse_txi_attrs(core::ptr::null(), 0, &mut parse),
                1
            );
            assert_eq!(parse.ok, 1);
        }
    }

    #[test]
    fn ffi_roundtrips_seam_assets_and_services() {
        unsafe {
            // Seam slots roundtrip
            let mut twin = TwinBodyPartResult::default();
            let rr = b"pmh0_footl001";
            assert_eq!(
                cxrs_p18_seam_assets_obj_try_twin_body_part(rr.as_ptr(), rr.len(), &mut twin),
                1
            );
            assert_eq!(twin.matched, 1);
            assert_eq!(twin.side_idx, 9);
            assert_eq!(twin.rep_byte, b'r');

            let mut mat = MatParamKind::default();
            assert_eq!(
                cxrs_p18_seam_assets_tex_seam_classify_mat_param(
                    b"Roughness".as_ptr(),
                    9,
                    b"0.5".as_ptr(),
                    3,
                    &mut mat,
                ),
                1
            );
            assert_eq!(mat.param_id, MAT_PARAM_ROUGHNESS);

            // PLT compose + pack/unpack roundtrip
            let rows = [1u16, 2, 3, 4, 5, 6, 7, 8, 9, 10];
            let mut pack = PltRecordPack::default();
            assert_eq!(
                cxrs_p18_seam_assets_plt_pack_record_words(rows.as_ptr(), 1, 0, &mut pack),
                1
            );
            assert_eq!(cxrs_p18_seam_assets_plt_unpack_row(pack.words.as_ptr(), 9), 10);

            let mut master = alloc::vec![0u8; PLT_SLOTS * PLT_SLOT_BYTES];
            let rgba = alloc::vec![0x77u8; 256 * 2 * 4];
            assert_eq!(
                cxrs_p18_seam_assets_plt_compose_slot(
                    master.as_mut_ptr(),
                    master.len(),
                    0,
                    rgba.as_ptr(),
                    rgba.len(),
                    256,
                    2,
                ),
                1
            );
            assert_eq!(master[0], 0x77);

            // Text markup & NextPow2 bug-fix roundtrip
            assert_eq!(cxrs_p18_seam_assets_text_next_pow2(-5), 1);
            assert_eq!(cxrs_p18_seam_assets_text_crop_width(256, -1), 1);
            let mut ring = TextMarkupRing::default();
            let mut step = MarkupStepResult::default();
            let tag = b"<c\xFF\x01\x02>";
            assert_eq!(
                cxrs_p18_seam_assets_text_markup_step(
                    &mut ring,
                    tag.as_ptr(),
                    tag.len(),
                    0,
                    1.0,
                    1.0,
                    1.0,
                    1.0,
                    &mut step,
                ),
                1
            );
            assert_eq!(step.consumed, 6);
            assert_eq!(ring.index, 1);

            // MoviePlate::fit div-by-zero guard & Movie/Debug/Funnel services
            let mut fit = MoviePlateFit::default();
            assert_eq!(cxrs_p18_seam_assets_movie_plate_fit(0, 480, 1920, 1080, &mut fit), 1);
            assert_eq!(fit.valid, 0);
            assert_eq!(cxrs_p18_seam_assets_movie_plate_fit(640, 480, 1920, 1080, &mut fit), 1);
            assert_eq!(fit.valid, 1);
            assert!((fit.sx - 0.75).abs() < 1e-6);

            let mut verdict = DrawFunnelVerdict::default();
            assert_eq!(
                cxrs_p18_seam_assets_funnel_init(
                    core::ptr::null_mut(),
                    core::ptr::null_mut(),
                    1,
                    b"batch".as_ptr(),
                    5,
                    1,
                    &mut verdict,
                ),
                1
            );
            assert_eq!(verdict.armed, 1);
            assert_eq!(verdict.mode, DRAW_MODE_BATCH);
            assert_eq!(verdict.reason, DRAW_VERDICT_ARMED);
            cxrs_p18_seam_assets_funnel_reset();

            cxrs_p18_seam_assets_debug_reset();
            let msg = b"fps=60";
            let mut cap = DebugCaptureOutcome::default();
            assert_eq!(
                cxrs_p18_seam_assets_debug_capture(
                    msg.as_ptr(),
                    msg.len(),
                    0,
                    0,
                    1.0,
                    1.0,
                    1.0,
                    1.0,
                    &mut cap,
                ),
                1
            );
            assert_eq!(cap.status, DEBUG_CAP_ACCEPTED);
            assert_eq!(cxrs_p18_seam_assets_debug_count(), 1);
            let mut cons = DebugConsumeResult::default();
            assert_eq!(cxrs_p18_seam_assets_debug_consume_only(&mut cons), 1);
            assert_eq!(cons.count, 1);
            assert_eq!(cxrs_p18_seam_assets_debug_count(), 0);
            cxrs_p18_seam_assets_debug_reset();

            cxrs_p18_seam_assets_movie_reset();
            cxrs_p18_seam_assets_movie_record_show_frame(0x1234, 640, 480, 640, 480);
            assert_eq!(cxrs_p18_seam_assets_movie_on_screen(), 1);
            let mut pending = MoviePendingFrame::default();
            assert_eq!(cxrs_p18_seam_assets_movie_take_pending(&mut pending), 1);
            assert_eq!(pending.due, 1);
            assert_eq!(pending.self_ptr, 0x1234);
            cxrs_p18_seam_assets_movie_reset();
        }
    }
}
