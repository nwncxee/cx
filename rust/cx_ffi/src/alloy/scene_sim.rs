//! Phase 18 Slice 3 (`alloy_scene_sim`) C-ABI exports and Miri alignment/aliasing guard tests for
//! `cx_core::alloy::scene` and `cx_host::services::alloy::scene_inputs`.
//!
//! All multi-field structs are returned via `*mut Out` out-pointers for Win64 ABI compliance.

#![allow(clippy::too_many_arguments)]

use core::mem::size_of;

use cx_core::alloy::scene::{
    AirGroundParamsOut, AirQualityBudgetOut, DepartedLightRec, DepthRangeOut, EmitBasisOut,
    EmitBounceOut, EmitDeferOut, EmitRoomOut, FocusUpdateOut, GUI_MAX_IDX, GUI_MAX_LAYERS,
    GUI_MAX_VTX_BYTES, GhostLightRec, GuiLayerOrderKey, GuiPartitionOut, GuiStagePlanOut,
    GuiStreamOffsets, Mat4F, MistDirtySlice, QuatWxyz, QuatXyzw, TileFadePlaneOut,
    TileFadeStepOut, UnseenLookParsed, Vec2F, Vec3F, Vec4F, ViewportScaleOut, WIND_CELLS,
    WindClockOut, WindSourceRec, air_drift_tint, air_ground_params, air_ground_tint,
    air_leaf_advance_due, air_leaf_tint, air_mote_glow, air_profile, air_quality_budget,
    air_ribbon_advance_accum, air_ribbon_tint, air_settle_keep, air_turn_wrap, area_grid_cell_f32,
    cam_after_nui, cam_depth_range, cam_ortho, cam_perspective, cam_view_of, cam_viewport_scales,
    emit_basis_from_quat, emit_blur_lerp, emit_land_p2p, emit_land_standard, emit_radius_arm,
    emit_roll_step, emit_room, emit_select_mover, emit_should_defer_explosion_burst,
    emit_view_radius_of, emit_want_f32, frame_delta_clamp, frame_read_p11,
    frame_read_view_forward, gui_grow_cap, gui_is_lit_scene, gui_partition_layers, gui_plan_stage,
    gui_stream_layout, mist_db_add_dirty_slice, mist_db_collapse_if_wide, placeable_holdable,
    placeable_retire_elapsed, target_override_classify, target_shape_classify,
    target_shape_distance, target_shape_sd_box, target_shape_sd_cone, tile_fade_box_above_plane,
    tile_fade_live, tile_fade_plane, tile_fade_step, unseen_alpha, unseen_fade_step,
    unseen_parse_look_pragmas, unseen_silhouetted, unseen_slot_mask, wind_cell_f32,
    wind_clock_tick, wind_eval, wind_fill_noise_field, wind_point_vector, wind_source_valid,
};
use cx_host::runtime::frame::FrameHost;
use cx_host::runtime::hooks::HookManager;
use cx_host::services::alloy::scene_inputs::{
    SceneInputsFrameEdgeCb, SceneInputsRustService, scene_inputs_fade_departed_lights,
    scene_inputs_ghost_count, scene_inputs_has_fading_lights, scene_inputs_mark_pass_done,
    scene_inputs_revoke, scene_inputs_stage, scene_inputs_try_begin_pass,
    scene_inputs_update_focus, set_frame_edge_callback,
};

use crate::bytes_from_raw;
use crate::host::services::init_rust_service;
use crate::ranges_disjoint;

#[inline]
fn ptr_ok<T>(p: *const T) -> bool {
    !p.is_null() && p.is_aligned()
}

#[inline]
fn mut_ptr_ok<T>(p: *mut T) -> bool {
    !p.is_null() && p.is_aligned()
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

#[inline]
unsafe fn bytes_checked<'a>(ptr: *const u8, len: usize) -> Option<&'a [u8]> {
    if len == 0 {
        return Some(&[]);
    }
    if ptr.is_null() || len > (isize::MAX as usize) {
        return None;
    }
    Some(unsafe { bytes_from_raw(ptr, len) })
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

// ===========================================================================
// 1. Live Service: SceneInputsRustService
// ===========================================================================

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_scene_inputs_init(
    hooks: *mut HookManager,
    frames: *mut FrameHost,
    enabled: u8,
    stage: i32,
    frame_edge_cb: usize,
) -> u8 {
    if !mut_ptr_ok(hooks) || !mut_ptr_ok(frames) {
        return 0;
    }
    set_frame_edge_callback(unsafe { opt_fn::<SceneInputsFrameEdgeCb>(frame_edge_cb) });
    let mut svc = SceneInputsRustService::new(enabled != 0, stage);
    unsafe { init_rust_service(&mut svc, hooks, frames) }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_scene_inputs_revoke() {
    scene_inputs_revoke();
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_scene_inputs_has_fading() -> u8 {
    u8::from(scene_inputs_has_fading_lights())
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_scene_inputs_ghost_count() -> u32 {
    scene_inputs_ghost_count() as u32
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_scene_inputs_stage() -> i32 {
    scene_inputs_stage()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_scene_inputs_try_begin_pass() -> i32 {
    scene_inputs_try_begin_pass()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_scene_inputs_mark_pass_done() {
    scene_inputs_mark_pass_done();
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_scene_inputs_update_focus(
    has_follow: u8,
    follow_pos: *const Vec3F,
    ground_pos: *const Vec3F,
    out: *mut FocusUpdateOut,
) -> u8 {
    if !ptr_ok(follow_pos) || !ptr_ok(ground_pos) || !mut_ptr_ok(out) {
        return 0;
    }
    let res = scene_inputs_update_focus(
        has_follow != 0,
        unsafe { *follow_pos },
        unsafe { *ground_pos },
    );
    unsafe { *out = res };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_scene_inputs_fade_departed(
    cur_ptr: *const DepartedLightRec,
    cur_len: usize,
    fade_frames: i32,
    out_ptr: *mut GhostLightRec,
    out_cap: usize,
) -> u32 {
    if !ranges_disjoint(cur_ptr, cur_len, out_ptr, out_cap) {
        return 0;
    }
    let Some(cur) = (unsafe { slice_from_raw(cur_ptr, cur_len) }) else {
        return 0;
    };
    let Some(out) = (unsafe { slice_from_raw_mut(out_ptr, out_cap) }) else {
        return 0;
    };
    scene_inputs_fade_departed_lights(cur, fade_frames, out) as u32
}

// ===========================================================================
// 2. FrameDelta, FrameRead, PlaceableHold, TileFadeRamp, Unseen, Target*, AreaGrid
// ===========================================================================

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_scene_frame_delta(dt: f32, floor: f32) -> f32 {
    frame_delta_clamp(dt, floor)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_scene_view_forward(
    rot: *const QuatXyzw,
    out: *mut Vec3F,
) -> u8 {
    if !ptr_ok(rot) || !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = frame_read_view_forward(*rot) };
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_scene_p11(fovy_degrees: f32) -> f32 {
    frame_read_p11(fovy_degrees)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_scene_placeable_holdable(
    retired: i32,
    expire: i32,
    hold_ms: u32,
    visible: u8,
    dist: f32,
) -> u8 {
    u8::from(placeable_holdable(retired, expire, hold_ms, visible, dist))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_scene_placeable_retire_elapsed(
    now: i64,
    near_since: i64,
    retire_ticks: i64,
) -> u8 {
    u8::from(placeable_retire_elapsed(now, near_since, retire_ticks))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_scene_tile_fade_plane(
    target: *const Vec3F,
    cam_pos: *const Vec3F,
    out: *mut TileFadePlaneOut,
) -> u8 {
    if !ptr_ok(target) || !ptr_ok(cam_pos) || !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = tile_fade_plane(*target, *cam_pos) };
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_scene_tile_fade_box_above(
    min_x: f32,
    min_y: f32,
    max_x: f32,
    max_y: f32,
    nx: f32,
    ny: f32,
    d: f32,
) -> u8 {
    u8::from(tile_fade_box_above_plane(min_x, min_y, max_x, max_y, nx, ny, d))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_scene_tile_fade_step(
    fade: f32,
    acc: f32,
    fading_out: u8,
    dt: f32,
    out: *mut TileFadeStepOut,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = tile_fade_step(fade, acc, fading_out != 0, dt) };
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_scene_tile_fade_live(mode: i32, plane_ok: u8) -> u8 {
    u8::from(tile_fade_live(mode, plane_ok != 0))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_scene_unseen_silhouetted(marks: u8) -> u8 {
    u8::from(unseen_silhouetted(marks))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_scene_unseen_alpha(
    amount: f32,
    heading_in: u8,
    engine_alpha: f32,
    lit: u8,
    opacity: f32,
    glow: u8,
) -> f32 {
    unseen_alpha(amount, heading_in != 0, engine_alpha, lit != 0, opacity, glow != 0)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_scene_unseen_slot_mask(amount: f32, levels: i32, shift: i32) -> i32 {
    unseen_slot_mask(amount, levels, shift)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_scene_unseen_fade_step(
    amount: f32,
    heading_in: u8,
    seconds: f32,
) -> f32 {
    unseen_fade_step(amount, heading_in != 0, seconds)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_scene_unseen_parse_look(
    src_ptr: *const u8,
    src_len: usize,
    out: *mut UnseenLookParsed,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    let Some(src) = (unsafe { bytes_checked(src_ptr, src_len) }) else {
        return 0;
    };
    unsafe { *out = unseen_parse_look_pragmas(src) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_scene_target_override_classify(
    text_ptr: *const u8,
    text_len: usize,
    has_std: u8,
    std_ptr: *const u8,
    std_len: usize,
) -> u8 {
    let Some(text) = (unsafe { bytes_checked(text_ptr, text_len) }) else {
        return 0;
    };
    let std_opt = if has_std != 0 {
        let Some(s) = (unsafe { bytes_checked(std_ptr, std_len) }) else {
            return 0;
        };
        Some(s)
    } else {
        None
    };
    target_override_classify(text, std_opt)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_scene_target_shape_sd_box(
    p: *const Vec3F,
    b: *const Vec3F,
) -> f32 {
    if !ptr_ok(p) || !ptr_ok(b) {
        return f32::INFINITY;
    }
    target_shape_sd_box(unsafe { *p }, unsafe { *b })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_scene_target_shape_sd_cone(
    w: *const Vec2F,
    sin_a: f32,
    cos_a: f32,
    h: f32,
) -> f32 {
    if !ptr_ok(w) {
        return f32::INFINITY;
    }
    target_shape_sd_cone(unsafe { *w }, sin_a, cos_a, h)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_scene_target_shape_distance(
    shape: i32,
    world: *const Vec3F,
    caster: *const Vec3F,
    cursor: *const Vec3F,
    size_x: f32,
    size_y: f32,
    range: f32,
    on_self: u8,
) -> f32 {
    if !ptr_ok(world) || !ptr_ok(caster) || !ptr_ok(cursor) {
        return f32::INFINITY;
    }
    target_shape_distance(
        shape,
        unsafe { *world },
        unsafe { *caster },
        unsafe { *cursor },
        size_x,
        size_y,
        range,
        on_self != 0,
    )
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_scene_target_shape_classify(
    shape: i32,
    world: *const Vec3F,
    caster: *const Vec3F,
    cursor: *const Vec3F,
    size_x: f32,
    size_y: f32,
    range: f32,
    on_self: u8,
) -> u8 {
    if !ptr_ok(world) || !ptr_ok(caster) || !ptr_ok(cursor) {
        return 0;
    }
    target_shape_classify(
        shape,
        unsafe { *world },
        unsafe { *caster },
        unsafe { *cursor },
        size_x,
        size_y,
        range,
        on_self != 0,
    )
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_scene_area_grid_cell(x: f32, y: f32) -> i32 {
    area_grid_cell_f32(x, y)
}

// ===========================================================================
// 3. EmitterSim
// ===========================================================================

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_scene_emit_select_mover(flags: i32) -> i32 {
    emit_select_mover(flags)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_scene_emit_room(
    cap: i32,
    live: i32,
    births: i32,
    out: *mut EmitRoomOut,
) -> u8 {
    if !mut_ptr_ok(out) || cap < 0 || live < 0 {
        return 0;
    }
    unsafe { *out = emit_room(cap, live, births) };
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_scene_emit_want(mode: i32, rate: f32, life: f32, dt: f32) -> i32 {
    emit_want_f32(mode, rate, life, dt)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_scene_emit_view_radius(
    mass: f32,
    life: f32,
    vel: f32,
    rand_vel: f32,
    wind: f32,
    sx0: f32,
    sx1: f32,
    sy0: f32,
    sy1: f32,
    smx: f32,
    smy: f32,
) -> f32 {
    emit_view_radius_of(mass, life, vel, rand_vel, wind, sx0, sx1, sy0, sy1, smx, smy)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_scene_emit_radius_arm(
    effect: u8,
    aimed: u8,
    target_dist: f32,
    ballistic: f32,
    chunk_reach: f32,
) -> f32 {
    emit_radius_arm(effect != 0, aimed != 0, target_dist, ballistic, chunk_reach)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_scene_emit_defer_explosion(
    chunk: u8,
    asked: u8,
    birth_rate: i32,
    mode_clock: f32,
    tex_pending: u8,
    dt: f32,
    tex_wait: f32,
    out: *mut EmitDeferOut,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe {
        *out = emit_should_defer_explosion_burst(
            chunk != 0,
            asked != 0,
            birth_rate,
            mode_clock,
            tex_pending != 0,
            dt,
            tex_wait,
        );
    }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_scene_emit_basis(
    orient: *const QuatWxyz,
    out: *mut EmitBasisOut,
) -> u8 {
    if !ptr_ok(orient) || !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = emit_basis_from_quat(*orient) };
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_scene_emit_roll_step(roll: f32, rate: f32, dt: f32) -> f32 {
    emit_roll_step(roll, rate, dt)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_scene_emit_blur_lerp(
    prev_pos: *const Vec3F,
    pos: *const Vec3F,
    blur_len: f32,
    dt: f32,
    out: *mut Vec3F,
) -> u8 {
    if !ptr_ok(prev_pos) || !ptr_ok(pos) || !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = emit_blur_lerp(*prev_pos, *pos, blur_len, dt) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_scene_emit_land_standard(
    co: f32,
    chunk: u8,
    size_start: f32,
    pos: *const Vec3F,
    vel: *const Vec3F,
    n: *const Vec3F,
    dt: f32,
    out: *mut EmitBounceOut,
) -> u8 {
    if !ptr_ok(pos) || !ptr_ok(vel) || !ptr_ok(n) || !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = emit_land_standard(co, chunk != 0, size_start, *pos, *vel, *n, dt) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_scene_emit_land_p2p(
    co: f32,
    chunk: u8,
    size_start: f32,
    pos: *const Vec3F,
    vel: *const Vec3F,
    n: *const Vec3F,
    out: *mut EmitBounceOut,
) -> u8 {
    if !ptr_ok(pos) || !ptr_ok(vel) || !ptr_ok(n) || !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = emit_land_p2p(co, chunk != 0, size_start, *pos, *vel, *n) };
    1
}

// ===========================================================================
// 4. AlloyCamera & AlloyWind
// ===========================================================================

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_scene_cam_perspective(
    fovy_deg: f32,
    aspect: f32,
    near: f32,
    far: f32,
    out: *mut Mat4F,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = cam_perspective(fovy_deg, aspect, near, far) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_scene_cam_ortho(
    l: f32,
    r: f32,
    b: f32,
    t: f32,
    near: f32,
    far: f32,
    out: *mut Mat4F,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = cam_ortho(l, r, b, t, near, far) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_scene_cam_view_of(
    pos: *const Vec3F,
    rot: *const QuatXyzw,
    x_scale: f32,
    y_scale: f32,
    out: *mut Mat4F,
) -> u8 {
    if !ptr_ok(pos) || !ptr_ok(rot) || !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = cam_view_of(*pos, *rot, x_scale, y_scale) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_scene_cam_viewport_scales(
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    screen_w: i32,
    screen_h: i32,
    out: *mut ViewportScaleOut,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = cam_viewport_scales(x, y, w, h, screen_w, screen_h) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_scene_cam_depth_range(
    name_ptr: *const u8,
    name_len: usize,
    fovy: f32,
    latch: *mut u8,
    out: *mut DepthRangeOut,
) -> u8 {
    if !mut_ptr_ok(out) || (!latch.is_null() && !ranges_disjoint(latch, 1, out, 1)) {
        return 0;
    }
    let Some(name) = (unsafe { bytes_checked(name_ptr, name_len) }) else {
        return 0;
    };
    let res = if !latch.is_null() {
        let mut l = unsafe { *latch != 0 };
        let r = cam_depth_range(name, fovy, Some(&mut l));
        unsafe { *latch = u8::from(l) };
        r
    } else {
        cam_depth_range(name, fovy, None)
    };
    unsafe { *out = res };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_scene_cam_after_nui(
    name_ptr: *const u8,
    name_len: usize,
) -> u8 {
    let Some(name) = (unsafe { bytes_checked(name_ptr, name_len) }) else {
        return 0;
    };
    u8::from(cam_after_nui(name))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_scene_wind_fill_field(
    rng: *mut u64,
    field_ptr: *mut f32,
    field_len: usize,
) -> u8 {
    if !mut_ptr_ok(rng) || field_len < WIND_CELLS || !ranges_disjoint(rng, 1, field_ptr, field_len) {
        return 0;
    }
    let Some(field) = (unsafe { slice_from_raw_mut(field_ptr, field_len) }) else {
        return 0;
    };
    u8::from(wind_fill_noise_field(unsafe { &mut *rng }, field))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_scene_wind_cell(v: f32) -> i32 {
    wind_cell_f32(v)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_scene_wind_clock_tick(
    accum: f32,
    period: f32,
    dt: f32,
    out: *mut WindClockOut,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = wind_clock_tick(accum, period, dt) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_scene_wind_source_valid(
    pos: *const Vec3F,
    radius: f32,
    life: f32,
    strength: f32,
) -> u8 {
    if !ptr_ok(pos) {
        return 0;
    }
    u8::from(wind_source_valid(unsafe { *pos }, radius, life, strength))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_scene_wind_point(
    at: *const Vec3F,
    src_ptr: *const WindSourceRec,
    src_len: usize,
    out: *mut Vec3F,
) -> u8 {
    if !ptr_ok(at) || !mut_ptr_ok(out) {
        return 0;
    }
    let Some(srcs) = (unsafe { slice_from_raw(src_ptr, src_len) }) else {
        return 0;
    };
    unsafe { *out = wind_point_vector(*at, srcs) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_scene_wind_eval(
    at: *const Vec3F,
    dt: f32,
    fa_ptr: *const f32,
    fb_ptr: *const f32,
    field_len: usize,
    t: f32,
    base: *const Vec3F,
    max_yaw: f32,
    max_pitch: f32,
    src_ptr: *const WindSourceRec,
    src_len: usize,
    out: *mut Vec3F,
) -> u8 {
    if !ptr_ok(at) || !ptr_ok(base) || !mut_ptr_ok(out) || field_len < WIND_CELLS {
        return 0;
    }
    let Some(fa) = (unsafe { slice_from_raw(fa_ptr, field_len) }) else {
        return 0;
    };
    let Some(fb) = (unsafe { slice_from_raw(fb_ptr, field_len) }) else {
        return 0;
    };
    let Some(srcs) = (unsafe { slice_from_raw(src_ptr, src_len) }) else {
        return 0;
    };
    unsafe {
        *out = wind_eval(*at, dt, fa, fb, t, *base, max_yaw, max_pitch, srcs);
    }
    1
}

// ===========================================================================
// 5. AirScene & GroundMist.Db
// ===========================================================================

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_scene_air_quality_budget(
    quality: u8,
    out: *mut AirQualityBudgetOut,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = air_quality_budget(quality) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_scene_air_ground_params(
    place: u8,
    out: *mut AirGroundParamsOut,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = air_ground_params(place) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_scene_air_ground_tint(place: u8, out: *mut Vec4F) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = air_ground_tint(place) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_scene_air_ribbon_tint(place: u8, out: *mut Vec3F) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = air_ribbon_tint(place) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_scene_air_drift_tint(place: u8, out: *mut Vec3F) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = air_drift_tint(place) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_scene_air_leaf_tint(seed: f32, out: *mut Vec3F) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = air_leaf_tint(seed) };
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_scene_air_profile(depth: f32, z: f32, h: f32) -> f32 {
    air_profile(depth, z, h)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_scene_air_turn_wrap(v: f32, span: f32) -> f32 {
    air_turn_wrap(v, span)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_scene_air_settle_keep(hold: f32, speed: f32) -> f32 {
    air_settle_keep(hold, speed)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_scene_air_mote_glow(
    clock: f32,
    born: f32,
    dist: f32,
    reach: f32,
) -> f32 {
    air_mote_glow(clock, born, dist, reach)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_scene_air_ribbon_advance(
    accum: f32,
    moved: f32,
    out_rem: *mut f32,
) -> u32 {
    if !mut_ptr_ok(out_rem) {
        return 0;
    }
    let (shifts, rem) = air_ribbon_advance_accum(accum, moved);
    unsafe { *out_rem = rem };
    shifts as u32
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_scene_air_leaf_advance(
    due: f32,
    dt: f32,
    speed: f32,
    out_rem: *mut f32,
) -> u32 {
    if !mut_ptr_ok(out_rem) {
        return 0;
    }
    let (spawns, rem) = air_leaf_advance_due(due, dt, speed);
    unsafe { *out_rem = rem };
    spawns as u32
}

#[inline]
fn slices_valid(slices: &[MistDirtySlice], count: usize) -> bool {
    count <= slices.len()
        && slices[..count].iter().all(|s| {
            s.offset >= 0 && s.length > 0 && (s.offset as i64) + (s.length as i64) <= i32::MAX as i64
        })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_scene_mist_db_add_slice(
    offset: i32,
    length: i32,
    slices_ptr: *mut MistDirtySlice,
    cap: usize,
    count: usize,
) -> usize {
    if cap == 0 || cap > 64 || count > cap {
        return count;
    }
    let Some(slices) = (unsafe { slice_from_raw_mut(slices_ptr, cap) }) else {
        return count;
    };
    if !slices_valid(slices, count) {
        return count;
    }
    mist_db_add_dirty_slice(offset, length, slices, count)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_scene_mist_db_collapse_wide(
    base_off: i32,
    full_len: i32,
    slices_ptr: *mut MistDirtySlice,
    cap: usize,
    count: usize,
) -> usize {
    if cap == 0 || cap > 64 || count > cap || base_off < 0 || full_len <= 0 {
        return count;
    }
    if (base_off as i64) + (full_len as i64) > i32::MAX as i64 {
        return count;
    }
    let Some(slices) = (unsafe { slice_from_raw_mut(slices_ptr, cap) }) else {
        return count;
    };
    if !slices_valid(slices, count) {
        return count;
    }
    mist_db_collapse_if_wide(base_off, full_len, slices, count)
}

// ===========================================================================
// 6. GuiCapture & GuiStream
// ===========================================================================

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_scene_gui_is_lit_scene(
    name_ptr: *const u8,
    name_len: usize,
) -> u8 {
    let Some(name) = (unsafe { bytes_checked(name_ptr, name_len) }) else {
        return 0;
    };
    u8::from(gui_is_lit_scene(name))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_scene_gui_stream_layout(
    fmt: u32,
    stride: i32,
    out: *mut GuiStreamOffsets,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = gui_stream_layout(fmt, stride) };
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_scene_gui_grow_cap(cur: usize, want: usize, max_cap: usize) -> usize {
    if max_cap > 0x4000_0000 {
        return 0;
    }
    gui_grow_cap(cur, want, max_cap)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_scene_gui_plan_stage(
    vtx_n: usize,
    idx_n: usize,
    stride: i32,
    count: i32,
    first: i32,
    indexed: u8,
    idx_ptr: *const u16,
    idx_len: usize,
    out: *mut GuiStagePlanOut,
) -> u8 {
    if !mut_ptr_ok(out) || vtx_n > GUI_MAX_VTX_BYTES || idx_n > GUI_MAX_IDX {
        return 0;
    }
    let Some(idx) = (unsafe { slice_from_raw(idx_ptr, idx_len) }) else {
        return 0;
    };
    unsafe { *out = gui_plan_stage(vtx_n, idx_n, stride, count, first, indexed != 0, idx) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_scene_gui_partition_layers(
    layers_ptr: *mut GuiLayerOrderKey,
    len: usize,
    nui: usize,
    scratch_ptr: *mut GuiLayerOrderKey,
    scratch_len: usize,
    out: *mut GuiPartitionOut,
) -> u8 {
    if !mut_ptr_ok(out) || len > GUI_MAX_LAYERS || scratch_len < len {
        return 0;
    }
    if !ranges_disjoint(layers_ptr, len, scratch_ptr, scratch_len) {
        return 0;
    }
    let Some(layers) = (unsafe { slice_from_raw_mut(layers_ptr, len) }) else {
        return 0;
    };
    let Some(scratch) = (unsafe { slice_from_raw_mut(scratch_ptr, scratch_len) }) else {
        return 0;
    };
    unsafe { *out = gui_partition_layers(layers, nui, scratch) };
    1
}

// ===========================================================================
// Miri-Compatible Alignment, Null, Zero-Len & Roundtrip Tests
// ===========================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::MisalignedBuf;
    use core::ptr;
    use cx_core::alloy::scene::{
        AIR_RIBBON_SEGS, GUI_FMT_POS, GUI_FMT_UV0, MIST_AIR_BAND_MAX, SCENE_MAX_GHOSTS,
        TARGET_ADAPTER_STOCK, TARGET_SHAPE_SPHERE, TARGET_WHERE_INTERIOR,
    };

    #[test]
    fn scene_sim_ffi_null_alignment_aliasing_and_roundtrips() {
        let mut ba = MisalignedBuf::<256>::zeroed();
        let mut bb = MisalignedBuf::<256>::zeroed();

        unsafe {
            // 1. SceneInputs focus & departed-light fadeout guards + roundtrip.
            let v = Vec3F { x: 1.0, y: 2.0, z: 3.0 };
            let mut fout = FocusUpdateOut::default();
            assert_eq!(cxrs_p18_scene_inputs_init(ptr::null_mut(), ptr::null_mut(), 1, 4, 0), 0);
            assert_eq!(cxrs_p18_scene_inputs_update_focus(1, ptr::null(), &v, &mut fout), 0);
            assert_eq!(cxrs_p18_scene_inputs_update_focus(1, ba.ptr::<Vec3F>(), &v, &mut fout), 0);
            assert_eq!(cxrs_p18_scene_inputs_update_focus(1, &v, &v, ba.mut_ptr::<FocusUpdateOut>()), 0);
            assert_eq!(cxrs_p18_scene_inputs_update_focus(1, &v, &v, &mut fout), 1);

            cxrs_p18_scene_inputs_revoke();
            let cur = [DepartedLightRec {
                id: 7,
                pos_range: Vec4F { x: 1.0, y: 0.0, z: 0.0, w: 10.0 },
                color: Vec3F { x: 1.0, y: 1.0, z: 1.0 },
                ambient: 0,
                _pad: [0; 3],
            }];
            let mut ghosts = [GhostLightRec::default(); SCENE_MAX_GHOSTS];
            assert_eq!(cxrs_p18_scene_inputs_fade_departed(ba.ptr::<DepartedLightRec>(), 1, 3, ghosts.as_mut_ptr(), SCENE_MAX_GHOSTS), 0);
            assert_eq!(cxrs_p18_scene_inputs_fade_departed(cur.as_ptr(), 1, 3, ghosts.as_mut_ptr(), SCENE_MAX_GHOSTS), 0);
            assert_eq!(cxrs_p18_scene_inputs_fade_departed(ptr::null(), 0, 3, ghosts.as_mut_ptr(), SCENE_MAX_GHOSTS), 1);
            assert_eq!(cxrs_p18_scene_inputs_has_fading(), 1);
            cxrs_p18_scene_inputs_revoke();
            assert_eq!(cxrs_p18_scene_inputs_ghost_count(), 0);

            // 2. FrameDelta, FrameRead, TileFadeRamp, Unseen, Target*, AreaGrid.
            assert_eq!(cxrs_p18_scene_frame_delta(f32::NAN, 0.0001), 0.0001);
            let q = QuatXyzw { x: 0.0, y: 0.0, z: 0.0, w: 1.0 };
            let mut vout = Vec3F::default();
            assert_eq!(cxrs_p18_scene_view_forward(ptr::null(), &mut vout), 0);
            assert_eq!(cxrs_p18_scene_view_forward(ba.ptr::<QuatXyzw>(), &mut vout), 0);
            assert_eq!(cxrs_p18_scene_view_forward(&q, &mut vout), 1);
            assert!((vout.z + 1.0).abs() < 1e-5);

            let mut pl = TileFadePlaneOut::default();
            let tpos = Vec3F { x: 10.0, y: 0.0, z: 5.0 };
            let cpos = Vec3F::default();
            assert_eq!(cxrs_p18_scene_tile_fade_plane(ba.ptr::<Vec3F>(), &cpos, &mut pl), 0);
            assert_eq!(cxrs_p18_scene_tile_fade_plane(&tpos, &cpos, &mut pl), 1);
            assert_eq!(pl.valid, 1);

            let mut ts = TileFadeStepOut::default();
            assert_eq!(cxrs_p18_scene_tile_fade_step(1.0, 0.0, 1, 0.05, ba.mut_ptr::<TileFadeStepOut>()), 0);
            assert_eq!(cxrs_p18_scene_tile_fade_step(1.0, 0.0, 1, 0.05, &mut ts), 1);

            let mut look = UnseenLookParsed::default();
            let pragma = b"#pragma cx_silhouette opacity 50\n";
            assert_eq!(cxrs_p18_scene_unseen_parse_look(pragma.as_ptr(), pragma.len(), ptr::null_mut()), 0);
            assert_eq!(cxrs_p18_scene_unseen_parse_look(pragma.as_ptr(), pragma.len(), &mut look), 1);
            assert_eq!(look.valid, 1);
            assert_eq!(look.opacity_pct, 50);

            let stock = b"void ApplyTargetGroundHighlighting(inout vec4 c) {}";
            assert_eq!(cxrs_p18_scene_target_override_classify(stock.as_ptr(), stock.len(), 0, ptr::null(), 0), TARGET_ADAPTER_STOCK);
            assert_eq!(cxrs_p18_scene_target_shape_classify(TARGET_SHAPE_SPHERE, &cpos, &cpos, &cpos, 5.0, 0.0, 100.0, 0), TARGET_WHERE_INTERIOR);
            assert_eq!(cxrs_p18_scene_area_grid_cell(-1.0, -1.0), cxrs_p18_scene_area_grid_cell(639.0, 639.0));

            // 3. EmitterSim.
            let mut rm = EmitRoomOut::default();
            assert_eq!(cxrs_p18_scene_emit_room(10, 8, 5, ba.mut_ptr::<EmitRoomOut>()), 0);
            assert_eq!(cxrs_p18_scene_emit_room(10, 8, 5, &mut rm), 1);
            assert_eq!(rm.admitted, 2);
            assert_eq!(rm.lost, 3);
            let mut def = EmitDeferOut::default();
            assert_eq!(cxrs_p18_scene_emit_defer_explosion(0, 1, 10, 0.0, 1, 0.1, 0.0, &mut def), 1);
            assert_eq!(def.defer, 1);
            let mut bnc = EmitBounceOut::default();
            let up = Vec3F { x: 0.0, y: 0.0, z: 1.0 };
            assert_eq!(cxrs_p18_scene_emit_land_standard(0.0, 0, 0.0, &cpos, &cpos, &up, 0.033, &mut bnc), 1);
            assert_eq!(bnc.landed, 1);

            // 4. AlloyCamera & AlloyWind.
            let mut mat = Mat4F::default();
            assert_eq!(cxrs_p18_scene_cam_perspective(90.0, 1.0, 1.0, 100.0, ba.mut_ptr::<Mat4F>()), 0);
            assert_eq!(cxrs_p18_scene_cam_perspective(90.0, 1.0, 1.0, 100.0, &mut mat), 1);
            assert!((mat.m[0] - 1.0).abs() < 1e-5);
            let mut vs = ViewportScaleOut::default();
            assert_eq!(cxrs_p18_scene_cam_viewport_scales(400, 0, 800, 600, 800, 600, &mut vs), 1);
            assert!((vs.x_scale - 2.0).abs() < 1e-5);
            let mut dr = DepthRangeOut::default();
            let mut latch = 0u8;
            let nm = b"sceneGUI_Overlay";
            assert_eq!(cxrs_p18_scene_cam_depth_range(nm.as_ptr(), nm.len(), 45.0, &mut latch, &mut dr), 1);
            assert_eq!(dr.clear, 1);
            assert_eq!(dr.is_front, 1);
            assert_eq!(latch, 1);

            let mut rng = 1u64;
            let mut fa = [0.0f32; WIND_CELLS];
            let mut fb = [0.0f32; WIND_CELLS];
            assert_eq!(cxrs_p18_scene_wind_fill_field(ba.mut_ptr::<u64>(), fa.as_mut_ptr(), WIND_CELLS), 0);
            assert_eq!(cxrs_p18_scene_wind_fill_field(&mut rng, fa.as_mut_ptr(), WIND_CELLS), 1);
            assert_eq!(cxrs_p18_scene_wind_fill_field(&mut rng, fb.as_mut_ptr(), WIND_CELLS), 1);
            let mut wout = Vec3F::default();
            assert_eq!(
                cxrs_p18_scene_wind_eval(&cpos, 0.1, fa.as_ptr(), fb.as_ptr(), WIND_CELLS, 0.5, &v, 0.0, 0.0, ptr::null(), 0, &mut wout),
                1
            );

            // 5. AirScene & GroundMist.Db.
            let mut bud = AirQualityBudgetOut::default();
            assert_eq!(cxrs_p18_scene_air_quality_budget(2, &mut bud), 1);
            assert_eq!(bud.keep_per_lamp, 40);
            let mut rem = 0.0f32;
            assert_eq!(cxrs_p18_scene_air_ribbon_advance(0.0, 1e6, &mut rem), AIR_RIBBON_SEGS as u32);
            let mut sl = [MistDirtySlice::default(); MIST_AIR_BAND_MAX];
            let cnt = cxrs_p18_scene_mist_db_add_slice(100, 50, sl.as_mut_ptr(), MIST_AIR_BAND_MAX, 0);
            assert_eq!(cnt, 1);
            assert_eq!(cxrs_p18_scene_mist_db_add_slice(100, 50, ba.mut_ptr::<MistDirtySlice>(), MIST_AIR_BAND_MAX, 0), 0);

            // 6. GuiCapture & GuiStream.
            let mut goff = GuiStreamOffsets::default();
            assert_eq!(cxrs_p18_scene_gui_stream_layout(GUI_FMT_POS | GUI_FMT_UV0, 20, &mut goff), 1);
            assert_eq!(goff.valid, 1);
            let mut stg = GuiStagePlanOut::default();
            let idx = [0u16, 1, 2];
            assert_eq!(cxrs_p18_scene_gui_plan_stage(0, 0, 20, 3, 0, 1, idx.as_ptr(), idx.len(), &mut stg), 1);
            assert_eq!(stg.ok, 1);

            let mut layers = [
                GuiLayerOrderKey { orig_index: 0, overlay: 1, clear: 1, _pad: [0; 2] },
                GuiLayerOrderKey { orig_index: 1, overlay: 0, clear: 0, _pad: [0; 2] },
            ];
            let mut scratch = [GuiLayerOrderKey::default(); 2];
            let mut pout = GuiPartitionOut::default();
            // Aliasing rejected!
            assert_eq!(cxrs_p18_scene_gui_partition_layers(layers.as_mut_ptr(), 2, 0, layers.as_mut_ptr(), 2, &mut pout), 0);
            assert_eq!(cxrs_p18_scene_gui_partition_layers(layers.as_mut_ptr(), 2, 0, bb.mut_ptr::<GuiLayerOrderKey>(), 2, &mut pout), 0);
            assert_eq!(cxrs_p18_scene_gui_partition_layers(layers.as_mut_ptr(), 2, 0, scratch.as_mut_ptr(), 2, &mut pout), 1);
            assert_eq!(pout.panels, 1);
            assert_eq!(pout.front, 1);
            assert_eq!(layers[0].orig_index, 1);
            assert_eq!(layers[0].clear, 1);
            assert_eq!(layers[1].clear, 0);
        }
    }
}
