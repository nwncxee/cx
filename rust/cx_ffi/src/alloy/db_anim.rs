//! Phase 18 Slice 2 (`alloy_db_anim`) C ABI exports and Miri alignment/aliasing-guard tests
//! for `cx_core::alloy::db::anim`:
//! - Pose, Runs, LookAt & Behavior (`cxrs_p18_db_anim_pose_*`, `cxrs_p18_db_anim_run_*`,
//!   `cxrs_p18_db_anim_lookat_*`, `cxrs_p18_db_anim_beh_*`)
//! - Weave, Skin, SkinNames & Stitch (`cxrs_p18_db_anim_skin_*`, `cxrs_p18_db_anim_stitch_*`,
//!   `cxrs_p18_db_anim_weave_*`)
//! - Dangly, LOD, ViewGate & Dyn (`cxrs_p18_db_anim_dangly_*`, `cxrs_p18_db_anim_lod_*`,
//!   `cxrs_p18_db_anim_viewgate_*`, `cxrs_p18_db_anim_dyn_*`)
//! - Events, Rate & Census (`cxrs_p18_db_anim_event_*`, `cxrs_p18_db_anim_rate_*`,
//!   `cxrs_p18_db_anim_census_*`)
//!
//! All multi-field structs are returned via `*mut Out` out-pointers for Win64 ABI compliance.

#![allow(clippy::too_many_arguments)]

use core::mem::size_of;

use cx_core::alloy::db::anim::{
    ANIM_MAX_BLOCKS, ANIM_MAX_RUNS, AnimAdvancePhase, AnimRampOut, AnimRebindOut, AnimVisScaleOut,
    AnimWeightRampOut, BehaviorPoseOut, DanglyFadeOut, DynMorphPlan, LookAtAnglesOut,
    LookAtFadeOut, LookAtLimits, RateRankCutoffs, RateStepOut, SkinTailPlan, StitchPackResult,
    WallBudgetPlan, WeaveNormalOut, anim_advance_fade_decrement, anim_advance_phase1,
    anim_behavior_depth_ok, anim_behavior_is_attach_family, anim_behavior_is_cross_scene_attach,
    anim_bezier_f32, anim_blend_quat, anim_blend_scalar, anim_blend_vec3,
    anim_build_inverse_binding, anim_clamp_fade, anim_control_dispatch, anim_controller_holds,
    anim_current_index, anim_gates_allow, anim_insert_index, anim_is_settled, anim_next_pass,
    anim_play_init_time, anim_ramp_step, anim_rebind_time, anim_sample_float, anim_sample_quat,
    anim_sample_vec3, anim_slot_index, anim_vis_scale_setup, anim_weight_ramp,
    behavior_navigate_step, behavior_on_a_stick_step, census_cause_index, dangly_body_hash_mix,
    dangly_cell_class, dangly_cell_for, dangly_choose_path, dangly_fade_step, dangly_mean_wind,
    dangly_near_rest, dangly_page_cell_count, dangly_page_cell_offset, dangly_part_box_touches,
    dangly_posed_check, dangly_reach, dangly_sphere_touches_aabb, dangly_wall_budget_check,
    dangly_wall_pose_held, dangly_wall_source_ok, dyn_morph_plan, dyn_next_list_cap,
    dyn_splitmix64, event_collect_window, event_depth_can_enter, event_name_clamp_len,
    event_names_can_intern, lod_choose, lod_clamp_level, lod_levels_from_flags, lookat_angles,
    lookat_ease, lookat_fade_step, lookat_sanitize_limits, lookat_step_rot, rate_band_clamp,
    rate_choose_band3, rate_choose_band4, rate_choose_crowd_scale, rate_choose_effective_band,
    rate_choose_rank_band, rate_compute_rank_cutoffs, rate_phase_due, rate_rests_dangly,
    rate_step_time, rate_stride_for_band, skin_bone_base_from_slot, skin_build_slot_nodes,
    skin_map_node, skin_name_eq_ascii_ci, skin_name_hash_ci, skin_name_is_root,
    skin_palette_limit, skin_palette_tail_plan, skin_part_bone_slot, skin_slot_count,
    skin_store_affine, stitch_can_accept, stitch_cell_key_f32, stitch_cell_key_i64,
    stitch_pack_bone_indices, stitch_pair_key, stitch_part_mask_bit, stitch_slot_budget_can_add,
    viewgate_sun_shadow_run, weave_matrix_near, weave_normal_changed, weave_normalize_influences,
    weave_reortho_tangent,
};
use cx_core::alloy::sims::{Mat4F, QuatXyzw, Vec3F, Vec4F};

use crate::{bytes_from_raw, ranges_disjoint};

#[inline]
fn ptr_ok<T>(p: *const T) -> bool {
    !p.is_null() && p.is_aligned()
}

#[inline]
fn mut_ptr_ok<T>(p: *mut T) -> bool {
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
unsafe fn checked_bytes<'a>(ptr: *const u8, len: usize) -> Option<&'a [u8]> {
    if len == 0 {
        return Some(&[]);
    }
    if ptr.is_null() || len > (isize::MAX as usize) {
        return None;
    }
    Some(unsafe { bytes_from_raw(ptr, len) })
}

// ===========================================================================
// 1. Pose, Runs, LookAt & Behavior
// ===========================================================================

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_db_anim_run_slot_index(block: usize, k: usize) -> i32 {
    if block >= ANIM_MAX_BLOCKS || k >= ANIM_MAX_RUNS {
        return -1;
    }
    anim_slot_index(block, k) as i32
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_db_anim_run_next_pass(cur_frame: i32) -> i32 {
    anim_next_pass(cur_frame)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_db_anim_run_gates_allow(
    scene_valid: u8,
    scene_anim_on: u8,
    obj_flags: u32,
) -> u8 {
    u8::from(anim_gates_allow(scene_valid != 0, scene_anim_on != 0, obj_flags))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_db_anim_run_current_index(
    flags_ptr: *const i32,
    count: usize,
) -> i32 {
    if count > ANIM_MAX_RUNS {
        return -1;
    }
    let Some(flags) = (unsafe { slice_from_raw(flags_ptr, count) }) else {
        return -1;
    };
    anim_current_index(flags, count)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_db_anim_run_insert_index(
    flags_ptr: *const i32,
    count: usize,
    new_flags: i32,
) -> i32 {
    if count > ANIM_MAX_RUNS {
        return -1;
    }
    let Some(flags) = (unsafe { slice_from_raw(flags_ptr, count) }) else {
        return -1;
    };
    anim_insert_index(flags, count, new_flags) as i32
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_db_anim_run_is_settled(
    flags_ptr: *const i32,
    has_anim_ptr: *const u8,
    blend_full_ptr: *const u8,
    count: usize,
) -> u8 {
    if count > ANIM_MAX_RUNS {
        return 0;
    }
    let Some(flags) = (unsafe { slice_from_raw(flags_ptr, count) }) else {
        return 0;
    };
    let Some(has_anim) = (unsafe { checked_bytes(has_anim_ptr, count) }) else {
        return 0;
    };
    let Some(blend_full) = (unsafe { checked_bytes(blend_full_ptr, count) }) else {
        return 0;
    };
    u8::from(anim_is_settled(flags, has_anim, blend_full, count))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_db_anim_run_ramp_step(
    cur: f32,
    target: f32,
    rate: f32,
    dt: f32,
    out: *mut AnimRampOut,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = anim_ramp_step(cur, target, rate, dt) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_db_anim_run_vis_scale_setup(
    cur: f32,
    scale: f32,
    over: f32,
    out: *mut AnimVisScaleOut,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = anim_vis_scale_setup(cur, scale, over) };
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_db_anim_run_clamp_fade(fade_time: f32, clip_len: f32) -> f32 {
    anim_clamp_fade(fade_time, clip_len)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_db_anim_run_play_init_time(speed: f32, clip_len: f32, fade: f32) -> f32 {
    anim_play_init_time(speed, clip_len, fade)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_db_anim_run_rebind_time(
    cur_time: f32,
    cur_prev: f32,
    new_len: f32,
    is_loop: u8,
    out: *mut AnimRebindOut,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = anim_rebind_time(cur_time, cur_prev, new_len, is_loop != 0) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_db_anim_run_advance_phase1(
    time: f32,
    rate: f32,
    blend: f32,
    flags: i32,
    done: u8,
    dt: f32,
    clip_len: f32,
    out: *mut AnimAdvancePhase,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = anim_advance_phase1(time, rate, blend, flags, done, dt, clip_len) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_db_anim_run_advance_fade_decrement(
    blend: f32,
    fade: f32,
    dt: f32,
    out: *mut AnimAdvancePhase,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = anim_advance_fade_decrement(blend, fade, dt) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_db_anim_run_weight_ramp(
    w: f32,
    blend: f32,
    fade: f32,
    dt: f32,
    done: u8,
    flags: i32,
    out: *mut AnimWeightRampOut,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = anim_weight_ramp(w, blend, fade, dt, done, flags) };
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_db_anim_pose_controller_holds(
    n: usize,
    cols: usize,
    bezier: u8,
    values_len: usize,
    min_cols: usize,
) -> u8 {
    u8::from(anim_controller_holds(n, cols, bezier != 0, values_len, min_cols))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_db_anim_pose_build_inverse(
    node_map_ptr: *const i32,
    node_map_len: usize,
    inv_out_ptr: *mut i32,
    inv_out_len: usize,
) -> u8 {
    if node_map_len > i32::MAX as usize
        || !ranges_disjoint(node_map_ptr, node_map_len, inv_out_ptr, inv_out_len)
    {
        return 0;
    }
    let Some(map) = (unsafe { slice_from_raw(node_map_ptr, node_map_len) }) else {
        return 0;
    };
    let Some(inv) = (unsafe { slice_from_raw_mut(inv_out_ptr, inv_out_len) }) else {
        return 0;
    };
    anim_build_inverse_binding(map, inv);
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_db_anim_pose_control_dispatch(ctl_type: i32, part_kind: u8) -> u8 {
    anim_control_dispatch(ctl_type, part_kind)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_db_anim_pose_bezier_f32(
    p0: f32,
    out_t: f32,
    p3: f32,
    in_t: f32,
    t: f32,
) -> f32 {
    anim_bezier_f32(p0, out_t, p3, in_t, t)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_db_anim_pose_sample_float(
    times_ptr: *const f32,
    times_len: usize,
    values_ptr: *const f32,
    values_len: usize,
    cols: usize,
    bezier: u8,
    t: f32,
) -> f32 {
    let Some(times) = (unsafe { slice_from_raw(times_ptr, times_len) }) else {
        return 0.0;
    };
    let Some(values) = (unsafe { slice_from_raw(values_ptr, values_len) }) else {
        return 0.0;
    };
    anim_sample_float(times, values, cols, bezier != 0, t)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_db_anim_pose_sample_vec3(
    times_ptr: *const f32,
    times_len: usize,
    values_ptr: *const f32,
    values_len: usize,
    cols: usize,
    bezier: u8,
    t: f32,
    out: *mut Vec3F,
) -> u8 {
    if !mut_ptr_ok(out)
        || !ranges_disjoint(times_ptr, times_len, out, 1)
        || !ranges_disjoint(values_ptr, values_len, out, 1)
    {
        return 0;
    }
    let Some(times) = (unsafe { slice_from_raw(times_ptr, times_len) }) else {
        return 0;
    };
    let Some(values) = (unsafe { slice_from_raw(values_ptr, values_len) }) else {
        return 0;
    };
    unsafe { *out = anim_sample_vec3(times, values, cols, bezier != 0, t) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_db_anim_pose_sample_quat(
    times_ptr: *const f32,
    times_len: usize,
    values_ptr: *const f32,
    values_len: usize,
    cols: usize,
    bezier: u8,
    t: f32,
    out: *mut QuatXyzw,
) -> u8 {
    if !mut_ptr_ok(out)
        || !ranges_disjoint(times_ptr, times_len, out, 1)
        || !ranges_disjoint(values_ptr, values_len, out, 1)
    {
        return 0;
    }
    let Some(times) = (unsafe { slice_from_raw(times_ptr, times_len) }) else {
        return 0;
    };
    let Some(values) = (unsafe { slice_from_raw(values_ptr, values_len) }) else {
        return 0;
    };
    unsafe { *out = anim_sample_quat(times, values, cols, bezier != 0, t) };
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_db_anim_pose_blend_scalar(was: f32, target: f32, w: f32) -> f32 {
    anim_blend_scalar(was, target, w)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_db_anim_pose_blend_vec3(
    was: *const Vec3F,
    target: *const Vec3F,
    w: f32,
    out: *mut Vec3F,
) -> u8 {
    if !ptr_ok(was) || !ptr_ok(target) || !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = anim_blend_vec3(*was, *target, w) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_db_anim_pose_blend_quat(
    was: *const QuatXyzw,
    target: *const QuatXyzw,
    w: f32,
    out: *mut QuatXyzw,
) -> u8 {
    if !ptr_ok(was) || !ptr_ok(target) || !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = anim_blend_quat(*was, *target, w) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_db_anim_lookat_sanitize_limits(
    yaw_deg: f32,
    pitch_deg: f32,
    max_dist: f32,
    out: *mut LookAtLimits,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = lookat_sanitize_limits(yaw_deg, pitch_deg, max_dist) };
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_db_anim_lookat_ease(dt: f32) -> f32 {
    lookat_ease(dt)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_db_anim_lookat_angles(
    dx: f32,
    dy: f32,
    dz: f32,
    out: *mut LookAtAnglesOut,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = lookat_angles(Vec3F { x: dx, y: dy, z: dz }) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_db_anim_lookat_step_rot(
    cur_rot: *const QuatXyzw,
    yaw_deg: f32,
    pitch_deg: f32,
    yaw_limit: f32,
    pitch_limit: f32,
    ease: f32,
    out: *mut QuatXyzw,
) -> u8 {
    if !ptr_ok(cur_rot) || !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = lookat_step_rot(*cur_rot, yaw_deg, pitch_deg, yaw_limit, pitch_limit, ease) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_db_anim_lookat_fade_step(
    weight: f32,
    dt: f32,
    out: *mut LookAtFadeOut,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = lookat_fade_step(weight, dt) };
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_db_anim_beh_is_attach_family(kind: i32) -> u8 {
    u8::from(anim_behavior_is_attach_family(kind))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_db_anim_beh_is_cross_scene_attach(kind: i32) -> u8 {
    u8::from(anim_behavior_is_cross_scene_attach(kind))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_db_anim_beh_depth_ok(depth: i32) -> u8 {
    u8::from(anim_behavior_depth_ok(depth))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_db_anim_beh_navigate_step(
    pos: *const Vec3F,
    rot: *const QuatXyzw,
    yaw_rate: f32,
    pitch_rate: f32,
    forward: f32,
    strafe: f32,
    dt: f32,
    out: *mut BehaviorPoseOut,
) -> u8 {
    if !ptr_ok(pos) || !ptr_ok(rot) || !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = behavior_navigate_step(*pos, *rot, yaw_rate, pitch_rate, forward, strafe, dt) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_db_anim_beh_on_a_stick_step(
    cam: *const Vec3F,
    tgt: *const Vec3F,
    height: f32,
    stick: f32,
    gain: f32,
    pitch: f32,
    mode: i32,
    dir: *const Vec3F,
    dt: f32,
    out: *mut BehaviorPoseOut,
) -> u8 {
    if !ptr_ok(cam) || !ptr_ok(tgt) || !ptr_ok(dir) || !mut_ptr_ok(out) {
        return 0;
    }
    unsafe {
        *out = behavior_on_a_stick_step(*cam, *tgt, height, stick, gain, pitch, mode, *dir, dt);
    }
    1
}

// ===========================================================================
// 2. Weave, Skin, SkinNames & Stitch
// ===========================================================================

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_db_anim_skin_slot_count(
    map_ptr: *const i32,
    map_len: usize,
) -> i32 {
    let Some(map) = (unsafe { slice_from_raw(map_ptr, map_len) }) else {
        return 0;
    };
    skin_slot_count(map)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_db_anim_skin_palette_limit(slots: i32) -> i32 {
    skin_palette_limit(slots) as i32
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_db_anim_skin_part_bone_slot(part_bone_base: i32) -> i32 {
    skin_part_bone_slot(part_bone_base)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_db_anim_skin_bone_base_from_slot(slot: i32) -> i32 {
    if !(0..=cx_core::alloy::db::anim::ANIM_MAX_BONE_SLOT).contains(&slot) {
        return -1;
    }
    skin_bone_base_from_slot(slot)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_db_anim_skin_palette_tail_plan(
    limit: u32,
    slot: i32,
    fresh_slot: u8,
    tail_slot: i32,
    tail_limit: u32,
    out: *mut SkinTailPlan,
) -> u8 {
    if !mut_ptr_ok(out) || limit > cx_core::alloy::db::anim::ANIM_BONE_COUNT as u32 {
        return 0;
    }
    unsafe {
        *out = skin_palette_tail_plan(limit, slot, fresh_slot != 0, tail_slot, tail_limit);
    }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_db_anim_skin_build_slot_nodes(
    map_ptr: *const i32,
    map_len: usize,
    out_ptr: *mut i32,
    out_len: usize,
) -> u8 {
    if map_len > i32::MAX as usize || !ranges_disjoint(map_ptr, map_len, out_ptr, out_len) {
        return 0;
    }
    let Some(map) = (unsafe { slice_from_raw(map_ptr, map_len) }) else {
        return 0;
    };
    let Some(out) = (unsafe { slice_from_raw_mut(out_ptr, out_len) }) else {
        return 0;
    };
    skin_build_slot_nodes(map, out);
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_db_anim_skin_map_node(
    map_ptr: *const i32,
    map_len: usize,
    slot: i32,
) -> i32 {
    if map_len > i32::MAX as usize {
        return -1;
    }
    let Some(map) = (unsafe { slice_from_raw(map_ptr, map_len) }) else {
        return -1;
    };
    skin_map_node(map, slot)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_db_anim_skin_name_is_root(
    name_ptr: *const u8,
    name_len: usize,
) -> u8 {
    let Some(name) = (unsafe { checked_bytes(name_ptr, name_len) }) else {
        return 0;
    };
    u8::from(skin_name_is_root(name))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_db_anim_skin_name_eq_ci(
    a_ptr: *const u8,
    a_len: usize,
    b_ptr: *const u8,
    b_len: usize,
) -> u8 {
    let Some(a) = (unsafe { checked_bytes(a_ptr, a_len) }) else {
        return 0;
    };
    let Some(b) = (unsafe { checked_bytes(b_ptr, b_len) }) else {
        return 0;
    };
    u8::from(skin_name_eq_ascii_ci(a, b))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_db_anim_skin_name_hash_ci(
    name_ptr: *const u8,
    name_len: usize,
) -> u64 {
    let Some(name) = (unsafe { checked_bytes(name_ptr, name_len) }) else {
        return 0;
    };
    skin_name_hash_ci(name)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_db_anim_skin_store_affine(
    src: *const Mat4F,
    out: *mut Mat4F,
) -> u8 {
    if !ptr_ok(src) || !mut_ptr_ok(out) {
        return 0;
    }
    let m = unsafe { *src };
    unsafe { *out = skin_store_affine(&m) };
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_db_anim_stitch_can_accept(part_count: usize, vert_count: usize) -> u8 {
    u8::from(stitch_can_accept(part_count, vert_count))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_db_anim_stitch_part_mask_bit(part_idx: usize) -> u32 {
    if part_idx >= cx_core::alloy::db::anim::ANIM_MAX_STITCH_PARTS {
        return 0;
    }
    stitch_part_mask_bit(part_idx)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_db_anim_stitch_pair_key(a: usize, b: usize) -> u32 {
    if a >= cx_core::alloy::db::anim::ANIM_MAX_STITCH_PARTS
        || b >= cx_core::alloy::db::anim::ANIM_MAX_STITCH_PARTS
    {
        return u32::MAX;
    }
    stitch_pair_key(a, b)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_db_anim_stitch_cell_key_i64(ix: i32, iy: i32, iz: i32) -> i64 {
    stitch_cell_key_i64(ix, iy, iz)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_db_anim_stitch_cell_key_f32(
    px: f32,
    py: f32,
    pz: f32,
    dx: f32,
    dy: f32,
    dz: f32,
) -> i64 {
    stitch_cell_key_f32(Vec3F { x: px, y: py, z: pz }, dx, dy, dz)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_db_anim_stitch_slot_budget_can_add(current_count: usize) -> u8 {
    u8::from(stitch_slot_budget_can_add(current_count))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_db_anim_stitch_pack_bone_indices(
    indices_ptr: *const u16,
    indices_len: usize,
    out_packed_ptr: *mut u32,
    out_packed_len: usize,
    out_res: *mut StitchPackResult,
) -> u8 {
    if !mut_ptr_ok(out_res)
        || out_packed_len > u32::MAX as usize
        || (indices_len / 4) > u32::MAX as usize
        || !ranges_disjoint(indices_ptr, indices_len, out_packed_ptr, out_packed_len)
        || !ranges_disjoint(out_packed_ptr, out_packed_len, out_res, 1)
    {
        return 0;
    }
    let Some(indices) = (unsafe { slice_from_raw(indices_ptr, indices_len) }) else {
        return 0;
    };
    let Some(packed) = (unsafe { slice_from_raw_mut(out_packed_ptr, out_packed_len) }) else {
        return 0;
    };
    unsafe { *out_res = stitch_pack_bone_indices(indices, packed) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_db_anim_weave_normalize_influences(
    weights: *const Vec4F,
    bone_indices_4: *const u16,
    bone_parts_ptr: *const i32,
    bone_parts_len: usize,
    valid_name_mask: u8,
    out_slots_4: *mut u16,
    out_weights_4: *mut f32,
) -> i32 {
    if !ptr_ok(weights)
        || !ptr_ok(bone_indices_4)
        || !mut_ptr_ok(out_slots_4)
        || !mut_ptr_ok(out_weights_4)
        || !ranges_disjoint(out_slots_4, 4, out_weights_4, 4)
        || !ranges_disjoint(weights, 1, out_slots_4, 4)
        || !ranges_disjoint(weights, 1, out_weights_4, 4)
        || !ranges_disjoint(bone_indices_4, 4, out_slots_4, 4)
        || !ranges_disjoint(bone_indices_4, 4, out_weights_4, 4)
        || !ranges_disjoint(bone_parts_ptr, bone_parts_len, out_slots_4, 4)
        || !ranges_disjoint(bone_parts_ptr, bone_parts_len, out_weights_4, 4)
    {
        return -1;
    }
    let Some(bi) = (unsafe { slice_from_raw(bone_indices_4, 4) }) else {
        return -1;
    };
    let Some(bp) = (unsafe { slice_from_raw(bone_parts_ptr, bone_parts_len) }) else {
        return -1;
    };
    let mut os = [0u16; 4];
    let mut ow = [0.0f32; 4];
    let n = weave_normalize_influences(
        unsafe { *weights },
        [bi[0], bi[1], bi[2], bi[3]],
        bp,
        valid_name_mask,
        &mut os,
        &mut ow,
    );
    unsafe {
        core::ptr::copy_nonoverlapping(os.as_ptr(), out_slots_4, 4);
        core::ptr::copy_nonoverlapping(ow.as_ptr(), out_weights_4, 4);
    }
    n as i32
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_db_anim_weave_matrix_near(
    a: *const Mat4F,
    b: *const Mat4F,
) -> u8 {
    if !ptr_ok(a) || !ptr_ok(b) {
        return 0;
    }
    u8::from(weave_matrix_near(unsafe { &*a }, unsafe { &*b }))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_db_anim_weave_normal_changed(
    nv: *const Vec3F,
    n_avg: *const Vec3F,
    out: *mut WeaveNormalOut,
) -> u8 {
    if !ptr_ok(nv) || !ptr_ok(n_avg) || !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = weave_normal_changed(*nv, *n_avg) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_db_anim_weave_reortho_tangent(
    n_local: *const Vec3F,
    t_auth: *const Vec4F,
    out: *mut Vec4F,
) -> u8 {
    if !ptr_ok(n_local) || !ptr_ok(t_auth) || !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = weave_reortho_tangent(*n_local, *t_auth) };
    1
}

// ===========================================================================
// 3. Dangly, LOD, ViewGate & Dyn
// ===========================================================================

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_db_anim_dangly_choose_path(
    cls: u8,
    has_rig: u8,
    auto_motion: u8,
    kind_on: u8,
    skinning: u8,
    posed: u8,
) -> u8 {
    dangly_choose_path(
        cls,
        has_rig != 0,
        auto_motion != 0,
        kind_on != 0,
        skinning != 0,
        posed != 0,
    )
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_db_anim_dangly_cell_for(bones: i32) -> i32 {
    dangly_cell_for(bones) as i32
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_db_anim_dangly_cell_class(cell: usize) -> i32 {
    dangly_cell_class(cell) as i32
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_db_anim_dangly_page_cell_count(cell: usize) -> i32 {
    if dangly_cell_class(cell) == 0 {
        return 0;
    }
    dangly_page_cell_count(cell) as i32
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_db_anim_dangly_page_cell_offset(
    slot: i32,
    cell: usize,
    cell_idx: usize,
) -> i32 {
    if !(0..=cx_core::alloy::db::anim::ANIM_MAX_BONE_SLOT).contains(&slot)
        || dangly_cell_class(cell) == 0
        || cell_idx >= dangly_page_cell_count(cell)
    {
        return -1;
    }
    dangly_page_cell_offset(slot, cell, cell_idx)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_db_anim_dangly_reach(
    is_shear: u8,
    arm: f32,
    cone: f32,
    joint_caps_ptr: *const f32,
    joint_caps_len: usize,
    cage: f32,
) -> f32 {
    let Some(caps) = (unsafe { slice_from_raw(joint_caps_ptr, joint_caps_len) }) else {
        return 0.0;
    };
    dangly_reach(is_shear != 0, arm, cone, caps, cage)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_db_anim_dangly_posed_check(
    part_rot: *const QuatXyzw,
    rest_rot: *const QuatXyzw,
    part_pos: *const Vec3F,
    rest_pos: *const Vec3F,
) -> u8 {
    if !ptr_ok(part_rot) || !ptr_ok(rest_rot) || !ptr_ok(part_pos) || !ptr_ok(rest_pos) {
        return 1;
    }
    u8::from(dangly_posed_check(
        unsafe { *part_rot },
        unsafe { *rest_rot },
        unsafe { *part_pos },
        unsafe { *rest_pos },
    ))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_db_anim_dangly_near_rest(
    cur_ptr: *const Vec3F,
    cur_len: usize,
    rest_ptr: *const Vec3F,
    rest_len: usize,
) -> u8 {
    let Some(cur) = (unsafe { slice_from_raw(cur_ptr, cur_len) }) else {
        return 0;
    };
    let Some(rest) = (unsafe { slice_from_raw(rest_ptr, rest_len) }) else {
        return 0;
    };
    u8::from(dangly_near_rest(cur, rest))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_db_anim_dangly_fade_step(
    left: f32,
    dt: f32,
    excess_ptr: *const Vec3F,
    excess_len: usize,
    dst_ptr: *mut Vec3F,
    dst_len: usize,
    out: *mut DanglyFadeOut,
) -> u8 {
    if !mut_ptr_ok(out)
        || !ranges_disjoint(excess_ptr, excess_len, dst_ptr, dst_len)
        || !ranges_disjoint(dst_ptr, dst_len, out, 1)
    {
        return 0;
    }
    let Some(excess) = (unsafe { slice_from_raw(excess_ptr, excess_len) }) else {
        return 0;
    };
    let Some(dst) = (unsafe { slice_from_raw_mut(dst_ptr, dst_len) }) else {
        return 0;
    };
    unsafe { *out = dangly_fade_step(left, dt, excess, dst) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_db_anim_dangly_mean_wind(
    windy: u8,
    interior: u8,
    base_x: f32,
    base_y: f32,
    breeze: f32,
    clock: f32,
    speed_per_unit: f32,
    out: *mut Vec3F,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe {
        *out = dangly_mean_wind(
            windy != 0,
            interior != 0,
            base_x,
            base_y,
            breeze,
            clock,
            speed_per_unit,
        );
    }
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_db_anim_dangly_body_hash_mix(h: u32, v: u32) -> u32 {
    dangly_body_hash_mix(h, v)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_db_anim_dangly_wall_source_ok(
    is_model: u8,
    visible: u8,
    is_creature: u8,
    attached: u8,
    classification: u8,
) -> u8 {
    u8::from(dangly_wall_source_ok(
        is_model != 0,
        visible != 0,
        is_creature != 0,
        attached != 0,
        classification,
    ))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_db_anim_dangly_wall_budget_check(
    now: i64,
    window_at: i64,
    spent: i64,
    window_ticks: i64,
    budget_ticks: i64,
    out: *mut WallBudgetPlan,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = dangly_wall_budget_check(now, window_at, spent, window_ticks, budget_ticks) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_db_anim_dangly_wall_pose_held(
    a: *const Mat4F,
    b: *const Mat4F,
) -> u8 {
    if !ptr_ok(a) || !ptr_ok(b) {
        return 0;
    }
    u8::from(dangly_wall_pose_held(unsafe { &*a }, unsafe { &*b }))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_db_anim_dangly_sphere_touches(
    s: *const Vec4F,
    lo: *const Vec3F,
    hi: *const Vec3F,
) -> u8 {
    if !ptr_ok(s) || !ptr_ok(lo) || !ptr_ok(hi) {
        return 0;
    }
    u8::from(dangly_sphere_touches_aabb(unsafe { *s }, unsafe { *lo }, unsafe { *hi }))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_db_anim_dangly_part_box_touches(
    bmin: *const Vec3F,
    bmax: *const Vec3F,
    w: *const Mat4F,
    lo: *const Vec3F,
    hi: *const Vec3F,
) -> u8 {
    if !ptr_ok(bmin) || !ptr_ok(bmax) || !ptr_ok(w) || !ptr_ok(lo) || !ptr_ok(hi) {
        return 0;
    }
    u8::from(dangly_part_box_touches(
        unsafe { *bmin },
        unsafe { *bmax },
        unsafe { &*w },
        unsafe { *lo },
        unsafe { *hi },
    ))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_db_anim_lod_levels(has_level1: u8, has_level2: u8) -> u8 {
    lod_levels_from_flags(has_level1 != 0, has_level2 != 0)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_db_anim_lod_clamp(want: i32, levels: u8, enabled: u8) -> u8 {
    lod_clamp_level(want, levels, enabled != 0)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_db_anim_lod_choose(
    d2: f32,
    near: f32,
    far: f32,
    cur: i32,
    enabled: u8,
    scale_factor: f32,
    hyst: f32,
    has_alternate: u8,
) -> i32 {
    lod_choose(d2, near, far, cur, enabled != 0, scale_factor, hyst, has_alternate != 0)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_db_anim_viewgate_sun_run(
    longest_shadow: f32,
    radius: f32,
    sun_z: f32,
) -> f32 {
    viewgate_sun_shadow_run(longest_shadow, radius, sun_z)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_db_anim_dyn_splitmix64(z: u64) -> u64 {
    dyn_splitmix64(z)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_db_anim_dyn_next_list_cap(cur: usize, max_parts: usize) -> usize {
    if max_parts == 0 || max_parts > cx_core::alloy::db::anim::ANIM_MAX_PARTS {
        return 0;
    }
    dyn_next_list_cap(cur, max_parts)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_db_anim_dyn_morph_plan(
    t: f32,
    period: f32,
    vf: i32,
    tf: i32,
    out: *mut DynMorphPlan,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = dyn_morph_plan(t, period, vf, tf) };
    1
}

// ===========================================================================
// 4. Events, Rate & Census
// ===========================================================================

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_db_anim_event_depth_ok(depth: i32) -> u8 {
    u8::from(event_depth_can_enter(depth))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_db_anim_event_names_can_intern(count: usize) -> u8 {
    u8::from(event_names_can_intern(count))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_db_anim_event_name_clamp_len(len: usize) -> usize {
    event_name_clamp_len(len)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_db_anim_event_collect_window(
    times_ptr: *const f32,
    times_len: usize,
    from: f32,
    to: f32,
    reverse: u8,
    out_ptr: *mut u32,
    out_cap: usize,
) -> usize {
    if !ranges_disjoint(times_ptr, times_len, out_ptr, out_cap) {
        return 0;
    }
    let Some(times) = (unsafe { slice_from_raw(times_ptr, times_len) }) else {
        return 0;
    };
    let Some(out) = (unsafe { slice_from_raw_mut(out_ptr, out_cap) }) else {
        return 0;
    };
    event_collect_window(times, from, to, reverse != 0, out)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_db_anim_rate_stride(band: i32) -> u32 {
    rate_stride_for_band(band)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_db_anim_rate_phase_due(pass: i32, root_idx: i32, band: i32) -> u8 {
    let stride = rate_stride_for_band(band);
    u8::from(rate_phase_due(pass, root_idx, stride))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_db_anim_rate_rests_dangly(rate_on: u8, band: u8) -> u8 {
    u8::from(rate_rests_dangly(rate_on != 0, band))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_db_anim_rate_band_clamp(band: i32) -> u8 {
    rate_band_clamp(band)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_db_anim_rate_crowd_scale(active_creatures: i32) -> f32 {
    rate_choose_crowd_scale(active_creatures)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_db_anim_rate_compute_rank_cutoffs(
    dist_sq_ptr: *mut f32,
    len: usize,
    out: *mut RateRankCutoffs,
) -> u8 {
    if !mut_ptr_ok(out) || !ranges_disjoint(dist_sq_ptr, len, out, 1) {
        return 0;
    }
    let Some(dsq) = (unsafe { slice_from_raw_mut(dist_sq_ptr, len) }) else {
        return 0;
    };
    unsafe { *out = rate_compute_rank_cutoffs(dsq) };
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_db_anim_rate_choose_band3(
    dist: f32,
    near: f32,
    far: f32,
    cur: i32,
) -> i32 {
    rate_choose_band3(dist, near, far, cur)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_db_anim_rate_choose_band4(
    dist: f32,
    near: f32,
    far: f32,
    very_far: f32,
    cur: i32,
) -> i32 {
    rate_choose_band4(dist, near, far, very_far, cur)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_db_anim_rate_choose_rank_band(
    dist_sq: f32,
    r1: f32,
    r2: f32,
    r4: f32,
    cur: i32,
) -> i32 {
    rate_choose_rank_band(dist_sq, r1, r2, r4, cur)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_db_anim_rate_choose_effective_band(
    dist: f32,
    near: f32,
    far: f32,
    very_far: f32,
    rank_dist_sq: f32,
    r1: f32,
    r2: f32,
    r4: f32,
    is_creature: u8,
    is_player: u8,
    cur: i32,
) -> i32 {
    rate_choose_effective_band(
        dist,
        near,
        far,
        very_far,
        rank_dist_sq,
        r1,
        r2,
        r4,
        is_creature != 0,
        is_player != 0,
        cur,
    )
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_db_anim_rate_step_time(
    dt: f32,
    held: f32,
    band: i32,
    due: i32,
    pass: i32,
    root_idx: i32,
    overdue_same_pass: u8,
    overdue_flushes: i32,
    out: *mut RateStepOut,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe {
        *out = rate_step_time(
            dt,
            held,
            band,
            due,
            pass,
            root_idx,
            overdue_same_pass != 0,
            overdue_flushes,
        );
    }
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_db_anim_census_cause_index(cause: i32) -> i32 {
    census_cause_index(cause) as i32
}

// ===========================================================================
// Miri-Compatible Alignment, Null, Zero-Len, Aliasing & Roundtrip Tests
// ===========================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::MisalignedBuf;

    #[test]
    fn ffi_rejects_null_misaligned_and_aliasing_pointers() {
        let mut a = MisalignedBuf::<128>::zeroed();
        let mut b = MisalignedBuf::<128>::zeroed();
        unsafe {
            // Pose / Runs / LookAt / Behavior null & misalignment.
            assert_eq!(cxrs_p18_db_anim_run_current_index(a.ptr::<i32>(), 2), -1);
            assert_eq!(cxrs_p18_db_anim_run_current_index(core::ptr::null(), 2), -1);
            assert_eq!(cxrs_p18_db_anim_run_current_index(core::ptr::null(), 0), -1);
            assert_eq!(cxrs_p18_db_anim_run_insert_index(a.ptr::<i32>(), 2, 0), -1);
            assert_eq!(cxrs_p18_db_anim_run_ramp_step(0.0, 1.0, 1.0, 0.1, a.mut_ptr::<AnimRampOut>()), 0);
            assert_eq!(cxrs_p18_db_anim_run_ramp_step(0.0, 1.0, 1.0, 0.1, core::ptr::null_mut()), 0);
            assert_eq!(cxrs_p18_db_anim_run_vis_scale_setup(1.0, 2.0, 0.5, a.mut_ptr::<AnimVisScaleOut>()), 0);
            assert_eq!(cxrs_p18_db_anim_run_rebind_time(0.5, 0.5, 2.0, 1, a.mut_ptr::<AnimRebindOut>()), 0);
            assert_eq!(
                cxrs_p18_db_anim_run_advance_phase1(0.0, 1.0, 1.0, 0, 0, 0.1, 2.0, a.mut_ptr::<AnimAdvancePhase>()),
                0
            );
            assert_eq!(
                cxrs_p18_db_anim_run_advance_fade_decrement(1.0, 0.5, 0.1, a.mut_ptr::<AnimAdvancePhase>()),
                0
            );
            assert_eq!(
                cxrs_p18_db_anim_run_weight_ramp(0.5, 0.5, 1.0, 0.1, 0, 0, a.mut_ptr::<AnimWeightRampOut>()),
                0
            );

            // Aliasing rejection on pose_build_inverse & skin_build_slot_nodes.
            let mut buf_i32 = [0i32; 4];
            assert_eq!(cxrs_p18_db_anim_pose_build_inverse(buf_i32.as_ptr(), 4, buf_i32.as_mut_ptr(), 4), 0);
            assert_eq!(cxrs_p18_db_anim_pose_build_inverse(a.ptr::<i32>(), 2, buf_i32.as_mut_ptr(), 4), 0);
            assert_eq!(cxrs_p18_db_anim_skin_build_slot_nodes(buf_i32.as_ptr(), 4, buf_i32.as_mut_ptr(), 4), 0);
            assert_eq!(cxrs_p18_db_anim_skin_build_slot_nodes(a.ptr::<i32>(), 2, buf_i32.as_mut_ptr(), 4), 0);

            // LookAt & Behavior misaligned/null.
            assert_eq!(cxrs_p18_db_anim_lookat_sanitize_limits(45.0, 30.0, 10.0, a.mut_ptr::<LookAtLimits>()), 0);
            assert_eq!(cxrs_p18_db_anim_lookat_angles(0.0, 1.0, 0.0, a.mut_ptr::<LookAtAnglesOut>()), 0);
            let q = QuatXyzw { x: 0.0, y: 0.0, z: 0.0, w: 1.0 };
            assert_eq!(cxrs_p18_db_anim_lookat_step_rot(&q, 10.0, 0.0, 45.0, 45.0, 0.5, a.mut_ptr::<QuatXyzw>()), 0);
            assert_eq!(cxrs_p18_db_anim_lookat_fade_step(0.5, 0.1, a.mut_ptr::<LookAtFadeOut>()), 0);
            let v = Vec3F::default();
            assert_eq!(
                cxrs_p18_db_anim_beh_navigate_step(&v, &q, 0.0, 0.0, 0.0, 0.0, 0.1, a.mut_ptr::<BehaviorPoseOut>()),
                0
            );
            assert_eq!(
                cxrs_p18_db_anim_beh_on_a_stick_step(
                    &v, &v, 2.0, 1.0, 1.0, 0.0, 0, &v, 0.1, a.mut_ptr::<BehaviorPoseOut>()
                ),
                0
            );

            // Skin / Stitch / Weave misaligned & aliasing.
            assert_eq!(cxrs_p18_db_anim_skin_palette_tail_plan(10, 0, 1, -1, 0, a.mut_ptr::<SkinTailPlan>()), 0);
            assert_eq!(cxrs_p18_db_anim_skin_palette_tail_plan(99, 0, 1, -1, 0, &mut SkinTailPlan::default()), 0);
            let mut idx_u16 = [0u16; 8];
            let mut pr = StitchPackResult::default();
            assert_eq!(
                cxrs_p18_db_anim_stitch_pack_bone_indices(
                    idx_u16.as_ptr(),
                    8,
                    idx_u16.as_mut_ptr() as *mut u32,
                    2,
                    &mut pr
                ),
                0
            );
            assert_eq!(
                cxrs_p18_db_anim_stitch_pack_bone_indices(a.ptr::<u16>(), 4, b.mut_ptr::<u32>(), 1, &mut pr),
                0
            );
            let m = Mat4F::default();
            assert_eq!(cxrs_p18_db_anim_skin_store_affine(&m, a.mut_ptr::<Mat4F>()), 0);
            assert_eq!(cxrs_p18_db_anim_weave_matrix_near(a.ptr::<Mat4F>(), &m), 0);
            assert_eq!(cxrs_p18_db_anim_weave_normal_changed(&v, &v, a.mut_ptr::<WeaveNormalOut>()), 0);
            let v4 = Vec4F::default();
            assert_eq!(cxrs_p18_db_anim_weave_reortho_tangent(&v, &v4, a.mut_ptr::<Vec4F>()), 0);

            // Dangly / LOD / Dyn / Events / Rate misaligned & aliasing.
            assert_eq!(cxrs_p18_db_anim_dangly_wall_budget_check(10, 0, 0, 5, 5, a.mut_ptr::<WallBudgetPlan>()), 0);
            assert_eq!(cxrs_p18_db_anim_dangly_mean_wind(1, 0, 1.0, 0.0, 1.0, 0.0, 1.0, a.mut_ptr::<Vec3F>()), 0);
            assert_eq!(cxrs_p18_db_anim_dyn_morph_plan(0.5, 1.0, 2, 2, a.mut_ptr::<DynMorphPlan>()), 0);
            let mut ev_buf = [0.5f32; 4];
            assert_eq!(
                cxrs_p18_db_anim_event_collect_window(
                    ev_buf.as_ptr(),
                    4,
                    0.0,
                    1.0,
                    0,
                    ev_buf.as_mut_ptr() as *mut u32,
                    4
                ),
                0
            );
            assert_eq!(
                cxrs_p18_db_anim_rate_compute_rank_cutoffs(a.mut_ptr::<f32>(), 4, &mut RateRankCutoffs::default()),
                0
            );
            assert_eq!(
                cxrs_p18_db_anim_rate_step_time(0.016, 0.0, 1, 1, 1, 0, 0, 0, a.mut_ptr::<RateStepOut>()),
                0
            );
        }
    }

    #[test]
    fn ffi_end_to_end_round_trips() {
        unsafe {
            // Zero-length slice with null pointer succeeds cleanly.
            assert_eq!(cxrs_p18_db_anim_skin_slot_count(core::ptr::null(), 0), 0);
            assert_eq!(cxrs_p18_db_anim_skin_name_is_root(b"ROOT".as_ptr(), 4), 1);
            assert_eq!(cxrs_p18_db_anim_skin_name_eq_ci(b"Head".as_ptr(), 4, b"head".as_ptr(), 4), 1);

            // Inverse binding round-trip.
            let map = [1i32, 0, 1];
            let mut inv = [0i32; 3];
            assert_eq!(cxrs_p18_db_anim_pose_build_inverse(map.as_ptr(), map.len(), inv.as_mut_ptr(), inv.len()), 1);
            assert_eq!(inv, [1, 0, -1]);

            // Event window wrap-around round-trip.
            let ev = [0.25f32, 1.0, 1.75];
            let mut out = [0u32; 4];
            let n = cxrs_p18_db_anim_event_collect_window(ev.as_ptr(), ev.len(), 1.5, 0.5, 0, out.as_mut_ptr(), out.len());
            assert_eq!(n, 2);
            assert_eq!(&out[..2], &[2, 0]);

            // Morph plan zero-period safety + midpoint.
            let mut mp = DynMorphPlan::default();
            assert_eq!(cxrs_p18_db_anim_dyn_morph_plan(1.0, 0.0, 3, 2, &mut mp), 1);
            assert_eq!((mp.pos_frame, mp.lerp_pos, mp.pos_alpha), (0, 0, 0.0));

            // Rate cutoffs + deferral.
            let mut dsq = [100.0f32; 16];
            dsq[0] = f32::NAN;
            let mut cuts = RateRankCutoffs::default();
            assert_eq!(cxrs_p18_db_anim_rate_compute_rank_cutoffs(dsq.as_mut_ptr(), dsq.len(), &mut cuts), 1);
            assert_eq!(cuts.rank1_max_sq, 100.0);
            assert!(cuts.rank2_max_sq.is_infinite());

            // Stitch bone index packing.
            let idx = [1u16, 2, 3, 99];
            let mut packed = [0u32; 1];
            let mut pr = StitchPackResult::default();
            assert_eq!(
                cxrs_p18_db_anim_stitch_pack_bone_indices(idx.as_ptr(), 4, packed.as_mut_ptr(), 1, &mut pr),
                1
            );
            assert_eq!(pr, StitchPackResult { written: 1, clamped_indices: 1 });
            assert_eq!(packed[0], 1 | (2 << 8) | (3 << 16));
        }
    }
}
