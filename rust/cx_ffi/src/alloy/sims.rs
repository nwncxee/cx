//! Phase 17 Slice 3 (`alloy_sims_p17`) C ABI exports and Miri alignment-guard tests for
//! `cx_core::alloy_sims_core` and `cx_host::services::alloy_sims`:
//! - `BehaviorRustService` & `AirAreaRustService` lifecycle/state (`cxrs_p17_as_behavior_*`, `cxrs_p17_as_air_*`)
//! - `Dangly` physics rig/joint/collider/body/air/vanilla solvers (`cxrs_p17_as_dangly_*`, `cxrs_p17_as_vanilla_*`)
//! - `GroundMist` grid/bounds/flow/drift/air kernels (`cxrs_p17_as_mist_*`)
//! - `BehaviorMath`, `BehaviorSolvers`, `AnimKeys`, `AnimHierarchy` (`cxrs_p17_as_beh_*`, `cxrs_p17_as_anim_*`)
//!
//! All multi-field struct outputs are returned via `*mut Out` out-pointers for Win64 ABI compliance.

#![allow(clippy::too_many_arguments)]

use alloc::boxed::Box;
use core::mem::size_of;

use cx_core::alloy::sims::{
    AIR_TOKEN_UNKNOWN, AirAreaEpochState, AirLookResult, AirTileSummary, AnimKeyResult,
    DanglyBodyBoxResult, DanglyGridPlan, DanglyPartWind, DanglySpringParams, DanglyStateHeader,
    DanglyStepParams, FootDustPackedRec, FootDustSim, MIST_CELLS, Mat4F, MistBox, MistCoastOut,
    MistStepOut, MistVisChunkAddr,
    MorphFrameResult, NavBasisResult, ParentChainWalk, QuatWxyz, QuatXyzw, VanillaStateHeader,
    Vec2F, Vec3F, Vec4F, air_clamp_dust, air_classify_corner_tag, air_is_water_edge_tag,
    air_parse_cx_bool, air_parse_cx_quality, air_parse_place_token, air_tile_coords,
    air_tile_count, anim_key_sample, anim_morph_frames, anim_slerp, anim_walk_parent_chain,
    behavior_clamp, behavior_cross, behavior_focus_step, behavior_gui_scaled, behavior_lag,
    behavior_nav_basis, behavior_quat_dot, behavior_quat_forward, behavior_quat_mul,
    behavior_quat_normalize, behavior_quat_pitch, behavior_quat_roll, behavior_quat_rotate,
    behavior_quat_yaw, behavior_rig, behavior_round, behavior_step, behavior_viewport_span,
    behavior_yaw_of, behavior_yaw_pitch_roll, behavior_zoom, dangly_air_at, dangly_air_at_part,
    dangly_air_gust, dangly_air_sample_part, dangly_body_add_box, dangly_body_closest,
    dangly_body_push, dangly_classify, dangly_colliders_push, dangly_compute_spring,
    dangly_grid_plan_f32, dangly_height_correlation, dangly_joints_step, mist_air_carry_step,
    mist_air_coast_step, mist_air_substeps_f32, mist_area_level, mist_box_clamp, mist_box_expand,
    mist_column_f32, mist_corner_for, mist_drift_step, mist_eddy,
    mist_fine_index_f32, mist_flow_step, mist_hauls, mist_lift_falls_step, mist_lobes_of,
    mist_lobes_phases, mist_next_stamp, mist_raise_floor, mist_try_slope, mist_vis_chunk_addr,
    mist_vis_tri_span_ok, vanilla_dangly_run,
};
use cx_host::runtime::frame::FrameHost;
use cx_host::runtime::hooks::HookManager;
use cx_host::services::alloy::sims::{
    AirAreaEnterCb, AirAreaRustService, BehaviorRustService, air_area_commit_enter,
    air_area_epoch_state, air_area_reset, air_area_set_table_ready, air_places_clear_overrides,
    air_places_lookup_table, air_places_put_override, air_places_resolve, behavior_run_selfcheck,
    set_air_enter_callback,
};

use crate::bytes_from_raw;
use crate::ranges_disjoint;
use crate::host::services::init_rust_service;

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
// 1. Live Services: BehaviorRustService & AirAreaRustService
// ===========================================================================

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_as_behavior_init(
    hooks: *mut HookManager,
    frames: *mut FrameHost,
) -> u8 {
    if !mut_ptr_ok(hooks) || !mut_ptr_ok(frames) {
        return 0;
    }
    let mut svc = BehaviorRustService;
    unsafe { init_rust_service(&mut svc, hooks, frames) }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_as_behavior_selfcheck() -> u8 {
    u8::from(behavior_run_selfcheck())
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_as_air_area_init(
    hooks: *mut HookManager,
    frames: *mut FrameHost,
    enter_cb: usize,
) -> u8 {
    if !mut_ptr_ok(hooks) || !mut_ptr_ok(frames) {
        return 0;
    }
    set_air_enter_callback(unsafe { opt_fn::<AirAreaEnterCb>(enter_cb) });
    let mut svc = AirAreaRustService;
    unsafe { init_rust_service(&mut svc, hooks, frames) }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_as_air_area_set_table_ready(ready: u8) {
    air_area_set_table_ready(ready != 0);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_as_air_area_epoch_state(out: *mut AirAreaEpochState) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = air_area_epoch_state() };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_as_air_area_commit_enter(
    tileset_ptr: *const u8,
    tileset_len: usize,
    flags: u32,
    summary: *const AirTileSummary,
    trunks_ptr: *const Vec2F,
    trunks_len: usize,
) -> u64 {
    let Some(tileset) = (unsafe { bytes_checked(tileset_ptr, tileset_len) }) else {
        return 0;
    };
    if !ptr_ok(summary) {
        return 0;
    }
    let Some(trunks) = (unsafe { slice_from_raw(trunks_ptr, trunks_len) }) else {
        return 0;
    };
    air_area_commit_enter(tileset, flags, unsafe { *summary }, trunks)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_as_air_area_reset() -> u64 {
    air_area_reset()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_as_air_places_clear_overrides() {
    air_places_clear_overrides();
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_as_air_places_put_override(
    set_ptr: *const u8,
    set_len: usize,
    place_ptr: *const u8,
    place_len: usize,
) -> u8 {
    let Some(set) = (unsafe { bytes_checked(set_ptr, set_len) }) else {
        return 0;
    };
    let Some(place) = (unsafe { bytes_checked(place_ptr, place_len) }) else {
        return 0;
    };
    u8::from(air_places_put_override(set, place))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_as_air_places_lookup(set_ptr: *const u8, set_len: usize) -> u8 {
    let Some(set) = (unsafe { bytes_checked(set_ptr, set_len) }) else {
        return AIR_TOKEN_UNKNOWN;
    };
    air_places_lookup_table(set)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_as_air_places_resolve(
    set_ptr: *const u8,
    set_len: usize,
    flags: u32,
    held_enforced: u8,
    held_ptr: *const u8,
    held_len: usize,
    summary: *const AirTileSummary,
    out: *mut AirLookResult,
) -> u8 {
    let Some(set) = (unsafe { bytes_checked(set_ptr, set_len) }) else {
        return 0;
    };
    let Some(held) = (unsafe { bytes_checked(held_ptr, held_len) }) else {
        return 0;
    };
    if !ptr_ok(summary) || !mut_ptr_ok(out) {
        return 0;
    }
    let res = air_places_resolve(set, flags, held_enforced != 0, held, unsafe { &*summary });
    unsafe { *out = res };
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_as_air_tile_count(tile_w: i32, tile_h: i32) -> u32 {
    air_tile_count(tile_w, tile_h)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_as_air_tile_coords(
    idx: u32,
    tile_w: u32,
    out_col: *mut u32,
    out_row: *mut u32,
) -> u8 {
    if tile_w == 0 || !mut_ptr_ok(out_col) || !mut_ptr_ok(out_row) {
        return 0;
    }
    let (c, r) = air_tile_coords(idx, tile_w);
    unsafe {
        *out_col = c;
        *out_row = r;
    }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_as_air_classify_corner(tag_ptr: *const u8, tag_len: usize) -> u8 {
    let Some(tag) = (unsafe { bytes_checked(tag_ptr, tag_len) }) else {
        return 0;
    };
    air_classify_corner_tag(tag)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_as_air_is_water_edge(tag_ptr: *const u8, tag_len: usize) -> u8 {
    let Some(tag) = (unsafe { bytes_checked(tag_ptr, tag_len) }) else {
        return 0;
    };
    u8::from(air_is_water_edge_tag(tag))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_as_air_parse_place(raw_ptr: *const u8, raw_len: usize) -> u8 {
    let Some(raw) = (unsafe { bytes_checked(raw_ptr, raw_len) }) else {
        return AIR_TOKEN_UNKNOWN;
    };
    air_parse_place_token(raw)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_as_air_parse_quality(raw_ptr: *const u8, raw_len: usize) -> u8 {
    let Some(raw) = (unsafe { bytes_checked(raw_ptr, raw_len) }) else {
        return 255;
    };
    air_parse_cx_quality(raw)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_as_air_parse_bool(raw_ptr: *const u8, raw_len: usize) -> u8 {
    let Some(raw) = (unsafe { bytes_checked(raw_ptr, raw_len) }) else {
        return 255;
    };
    air_parse_cx_bool(raw)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_as_air_clamp_dust(v: f32) -> f32 {
    air_clamp_dust(v)
}

// ===========================================================================
// 2. Dangly Physics
// ===========================================================================

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_as_dangly_compute_spring(
    tightness: f32,
    period: f32,
    moving: usize,
    csum: f64,
    out: *mut DanglySpringParams,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = dangly_compute_spring(tightness, period, moving, csum) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_as_dangly_height_corr(
    mob_ptr: *const f32,
    pos_ptr: *const Vec3F,
    len: usize,
) -> f32 {
    let Some(mob) = (unsafe { slice_from_raw(mob_ptr, len) }) else {
        return 0.0;
    };
    let Some(pos) = (unsafe { slice_from_raw(pos_ptr, len) }) else {
        return 0.0;
    };
    dangly_height_correlation(mob, pos)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_as_dangly_classify(moving: usize, corr: f32, zeta: f32) -> u8 {
    dangly_classify(moving, corr, zeta)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_as_dangly_grid_plan(
    is_swing: u8,
    width: f32,
    length: f32,
    out: *mut DanglyGridPlan,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = dangly_grid_plan_f32(is_swing != 0, width, length) };
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_as_dangly_air_gust(carried: f32, across: f32) -> f32 {
    dangly_air_gust(carried, across)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_as_dangly_air_at(
    at: *const Vec3F,
    t: f32,
    mean: *const Vec3F,
    field: f32,
    out: *mut Vec3F,
) -> u8 {
    if !ptr_ok(at) || !ptr_ok(mean) || !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = dangly_air_at(*at, t, *mean, field) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_as_dangly_air_sample_part(
    origin: *const Vec3F,
    t: f32,
    mean: *const Vec3F,
    field: f32,
    out: *mut DanglyPartWind,
) -> u8 {
    if !ptr_ok(origin) || !ptr_ok(mean) || !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = dangly_air_sample_part(*origin, t, *mean, field) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_as_dangly_air_at_part(
    w: *const DanglyPartWind,
    delta: *const Vec3F,
    out: *mut Vec3F,
) -> u8 {
    if !ptr_ok(w) || !ptr_ok(delta) || !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = dangly_air_at_part(&*w, *delta) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_as_dangly_body_closest(
    a: *const Vec3F,
    b: *const Vec3F,
    p: *const Vec3F,
    out: *mut Vec3F,
) -> u8 {
    if !ptr_ok(a) || !ptr_ok(b) || !ptr_ok(p) || !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = dangly_body_closest(*a, *b, *p) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_as_dangly_body_add_box(
    lo: *const Vec3F,
    hi: *const Vec3F,
    world: *const Mat4F,
    current_count: usize,
    out: *mut DanglyBodyBoxResult,
) -> u8 {
    if !ptr_ok(lo) || !ptr_ok(hi) || !ptr_ok(world) || !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = dangly_body_add_box(*lo, *hi, &*world, current_count) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_as_dangly_body_push(
    cap_a: *const Vec3F,
    cap_b: *const Vec3F,
    cap_r: *const f32,
    cap_count: usize,
    x: *mut Vec3F,
    target: *const Vec3F,
    parent: *const i32,
    nj: usize,
    shove: *mut Vec3F,
) -> u8 {
    if !ranges_disjoint(x, nj, shove, nj)
        || !ranges_disjoint(x, nj, cap_a, cap_count)
        || !ranges_disjoint(x, nj, cap_b, cap_count)
        || !ranges_disjoint(x, nj, cap_r, cap_count)
        || !ranges_disjoint(x, nj, target, nj)
        || !ranges_disjoint(x, nj, parent, nj)
        || !ranges_disjoint(shove, nj, cap_a, cap_count)
        || !ranges_disjoint(shove, nj, cap_b, cap_count)
        || !ranges_disjoint(shove, nj, cap_r, cap_count)
        || !ranges_disjoint(shove, nj, target, nj)
        || !ranges_disjoint(shove, nj, parent, nj)
    {
        return 0;
    }
    let Some(a) = (unsafe { slice_from_raw(cap_a, cap_count) }) else {
        return 0;
    };
    let Some(b) = (unsafe { slice_from_raw(cap_b, cap_count) }) else {
        return 0;
    };
    let Some(r) = (unsafe { slice_from_raw(cap_r, cap_count) }) else {
        return 0;
    };
    let Some(xv) = (unsafe { slice_from_raw_mut(x, nj) }) else {
        return 0;
    };
    let Some(tv) = (unsafe { slice_from_raw(target, nj) }) else {
        return 0;
    };
    let Some(pv) = (unsafe { slice_from_raw(parent, nj) }) else {
        return 0;
    };
    let Some(sv) = (unsafe { slice_from_raw_mut(shove, nj) }) else {
        return 0;
    };
    dangly_body_push(a, b, r, cap_count, xv, tv, pv, nj, sv);
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_as_dangly_colliders_push(
    plane: *const Vec4F,
    e0: *const Vec4F,
    e1: *const Vec4F,
    e2: *const Vec4F,
    faces: usize,
    first: *const i32,
    count: *const i32,
    first_len: usize,
    pair_face: *const i32,
    pair_clear: *const f32,
    pairs: usize,
    x: *mut Vec3F,
    was: *const Vec3F,
    nj: usize,
) -> u8 {
    if !ranges_disjoint(x, nj, was, nj)
        || !ranges_disjoint(x, nj, plane, faces)
        || !ranges_disjoint(x, nj, e0, faces)
        || !ranges_disjoint(x, nj, e1, faces)
        || !ranges_disjoint(x, nj, e2, faces)
        || !ranges_disjoint(x, nj, first, first_len)
        || !ranges_disjoint(x, nj, count, first_len)
        || !ranges_disjoint(x, nj, pair_face, pairs)
        || !ranges_disjoint(x, nj, pair_clear, pairs)
    {
        return 0;
    }
    let Some(pl) = (unsafe { slice_from_raw(plane, faces) }) else {
        return 0;
    };
    let Some(se0) = (unsafe { slice_from_raw(e0, faces) }) else {
        return 0;
    };
    let Some(se1) = (unsafe { slice_from_raw(e1, faces) }) else {
        return 0;
    };
    let Some(se2) = (unsafe { slice_from_raw(e2, faces) }) else {
        return 0;
    };
    let Some(sf) = (unsafe { slice_from_raw(first, first_len) }) else {
        return 0;
    };
    let Some(sc) = (unsafe { slice_from_raw(count, first_len) }) else {
        return 0;
    };
    let Some(spf) = (unsafe { slice_from_raw(pair_face, pairs) }) else {
        return 0;
    };
    let Some(spc) = (unsafe { slice_from_raw(pair_clear, pairs) }) else {
        return 0;
    };
    let Some(xv) = (unsafe { slice_from_raw_mut(x, nj) }) else {
        return 0;
    };
    let Some(wv) = (unsafe { slice_from_raw(was, nj) }) else {
        return 0;
    };
    dangly_colliders_push(pl, se0, se1, se2, faces, sf, sc, spf, spc, pairs, xv, wv, nj);
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_as_dangly_joints_step(
    params: *const DanglyStepParams,
    joint_rest: *const Vec3F,
    joint_parent: *const i32,
    joint_cap: *const f32,
    nj: usize,
    drag_diag: *const Vec3F,
    drag_off: *const Vec3F,
    drag_len: usize,
    bone_joint: *const i32,
    nb: usize,
    hdr: *mut DanglyStateHeader,
    sx: *mut Vec3F,
    sv: *mut Vec3F,
    published: *mut Vec3F,
    cached_target: *mut Vec3F,
    cached_target_len: usize,
    wall_plane: *const Vec4F,
    wall_e0: *const Vec4F,
    wall_e1: *const Vec4F,
    wall_e2: *const Vec4F,
    wall_faces: usize,
    wall_first: *const i32,
    wall_count: *const i32,
    wall_first_len: usize,
    wall_pair_face: *const i32,
    wall_pair_clear: *const f32,
    wall_pairs: usize,
    body_a: *const Vec3F,
    body_b: *const Vec3F,
    body_r: *const f32,
    body_count: usize,
    bones_out: *mut Mat4F,
    bones_cap: usize,
    out_published: *mut u8,
) -> u8 {
    if !ptr_ok(params) || !mut_ptr_ok(hdr) || !mut_ptr_ok(out_published) {
        return 0;
    }
    // Mutable output slices must be pairwise disjoint and disjoint from read slices.
    if !ranges_disjoint(sx, nj, sv, nj)
        || !ranges_disjoint(sx, nj, published, nj)
        || !ranges_disjoint(sx, nj, cached_target, cached_target_len)
        || !ranges_disjoint(sx, nj, bones_out, bones_cap)
        || !ranges_disjoint(sv, nj, published, nj)
        || !ranges_disjoint(sv, nj, cached_target, cached_target_len)
        || !ranges_disjoint(sv, nj, bones_out, bones_cap)
        || !ranges_disjoint(published, nj, cached_target, cached_target_len)
        || !ranges_disjoint(published, nj, bones_out, bones_cap)
        || !ranges_disjoint(cached_target, cached_target_len, bones_out, bones_cap)
        || !ranges_disjoint(sx, nj, joint_rest, nj)
        || !ranges_disjoint(sv, nj, joint_rest, nj)
        || !ranges_disjoint(published, nj, joint_rest, nj)
        || !ranges_disjoint(cached_target, cached_target_len, joint_rest, nj)
        || !ranges_disjoint(bones_out, bones_cap, joint_rest, nj)
        || !ranges_disjoint(sx, nj, body_a, body_count)
        || !ranges_disjoint(sx, nj, body_b, body_count)
        || !ranges_disjoint(sx, nj, wall_plane, wall_faces)
    {
        return 0;
    }
    let Some(jr) = (unsafe { slice_from_raw(joint_rest, nj) }) else {
        return 0;
    };
    let Some(jp) = (unsafe { slice_from_raw(joint_parent, nj) }) else {
        return 0;
    };
    let Some(jc) = (unsafe { slice_from_raw(joint_cap, nj) }) else {
        return 0;
    };
    let Some(dd) = (unsafe { slice_from_raw(drag_diag, drag_len) }) else {
        return 0;
    };
    let Some(doff) = (unsafe { slice_from_raw(drag_off, drag_len) }) else {
        return 0;
    };
    let Some(bj) = (unsafe { slice_from_raw(bone_joint, nb) }) else {
        return 0;
    };
    let Some(x_s) = (unsafe { slice_from_raw_mut(sx, nj) }) else {
        return 0;
    };
    let Some(v_s) = (unsafe { slice_from_raw_mut(sv, nj) }) else {
        return 0;
    };
    let Some(pub_s) = (unsafe { slice_from_raw_mut(published, nj) }) else {
        return 0;
    };
    let Some(ct_s) = (unsafe { slice_from_raw_mut(cached_target, cached_target_len) }) else {
        return 0;
    };
    let Some(wpl) = (unsafe { slice_from_raw(wall_plane, wall_faces) }) else {
        return 0;
    };
    let Some(we0) = (unsafe { slice_from_raw(wall_e0, wall_faces) }) else {
        return 0;
    };
    let Some(we1) = (unsafe { slice_from_raw(wall_e1, wall_faces) }) else {
        return 0;
    };
    let Some(we2) = (unsafe { slice_from_raw(wall_e2, wall_faces) }) else {
        return 0;
    };
    let Some(wf) = (unsafe { slice_from_raw(wall_first, wall_first_len) }) else {
        return 0;
    };
    let Some(wc) = (unsafe { slice_from_raw(wall_count, wall_first_len) }) else {
        return 0;
    };
    let Some(wpf) = (unsafe { slice_from_raw(wall_pair_face, wall_pairs) }) else {
        return 0;
    };
    let Some(wpc) = (unsafe { slice_from_raw(wall_pair_clear, wall_pairs) }) else {
        return 0;
    };
    let Some(ba) = (unsafe { slice_from_raw(body_a, body_count) }) else {
        return 0;
    };
    let Some(bb) = (unsafe { slice_from_raw(body_b, body_count) }) else {
        return 0;
    };
    let Some(br) = (unsafe { slice_from_raw(body_r, body_count) }) else {
        return 0;
    };
    let Some(bo) = (unsafe { slice_from_raw_mut(bones_out, bones_cap) }) else {
        return 0;
    };
    let did = dangly_joints_step(
        unsafe { &*params },
        jr,
        jp,
        jc,
        dd,
        doff,
        bj,
        unsafe { &mut *hdr },
        x_s,
        v_s,
        pub_s,
        ct_s,
        wpl,
        we0,
        we1,
        we2,
        wall_faces,
        wf,
        wc,
        wpf,
        wpc,
        wall_pairs,
        ba,
        bb,
        br,
        body_count,
        bo,
    );
    unsafe { *out_published = u8::from(did) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_as_vanilla_dangly_run(
    rest: *const Vec3F,
    constraints: *const f32,
    n: usize,
    displacement: f32,
    tightness: f32,
    period: f32,
    hdr: *mut VanillaStateHeader,
    cur: *mut Vec3F,
    prev: *mut Vec3F,
    vel: *mut Vec3F,
    world_pos: *const Vec3F,
    world_rot: *const QuatXyzw,
    wind: *const Vec3F,
    dt: f32,
    dst: *mut Vec3F,
    out_moved: *mut f32,
) -> u8 {
    if !mut_ptr_ok(hdr)
        || !ptr_ok(world_pos)
        || !ptr_ok(world_rot)
        || !ptr_ok(wind)
        || !mut_ptr_ok(out_moved)
    {
        return 0;
    }
    if !ranges_disjoint(cur, n, prev, n)
        || !ranges_disjoint(cur, n, vel, n)
        || !ranges_disjoint(cur, n, dst, n)
        || !ranges_disjoint(prev, n, vel, n)
        || !ranges_disjoint(prev, n, dst, n)
        || !ranges_disjoint(vel, n, dst, n)
        || !ranges_disjoint(cur, n, rest, n)
        || !ranges_disjoint(prev, n, rest, n)
        || !ranges_disjoint(vel, n, rest, n)
        || !ranges_disjoint(dst, n, rest, n)
        || !ranges_disjoint(cur, n, constraints, n)
        || !ranges_disjoint(prev, n, constraints, n)
        || !ranges_disjoint(vel, n, constraints, n)
        || !ranges_disjoint(dst, n, constraints, n)
    {
        return 0;
    }
    let Some(rs) = (unsafe { slice_from_raw(rest, n) }) else {
        return 0;
    };
    let Some(cs) = (unsafe { slice_from_raw(constraints, n) }) else {
        return 0;
    };
    let Some(cu) = (unsafe { slice_from_raw_mut(cur, n) }) else {
        return 0;
    };
    let Some(pr) = (unsafe { slice_from_raw_mut(prev, n) }) else {
        return 0;
    };
    let Some(vl) = (unsafe { slice_from_raw_mut(vel, n) }) else {
        return 0;
    };
    let Some(ds) = (unsafe { slice_from_raw_mut(dst, n) }) else {
        return 0;
    };
    let moved = vanilla_dangly_run(
        rs,
        cs,
        displacement,
        tightness,
        period,
        unsafe { &mut *hdr },
        cu,
        pr,
        vl,
        unsafe { *world_pos },
        unsafe { *world_rot },
        unsafe { *wind },
        dt,
        ds,
    );
    unsafe { *out_moved = moved };
    1
}

// ===========================================================================
// 3. Ground Mist
// ===========================================================================

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_as_mist_corner_for(feet: f32) -> i32 {
    mist_corner_for(feet)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_as_mist_column(laid: u8, ox: i32, oy: i32, x: f32, y: f32) -> i32 {
    mist_column_f32(laid != 0, ox, oy, x, y)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_as_mist_fine_index(laid: u8, ox: i32, oy: i32, x: f32, y: f32) -> i32 {
    mist_fine_index_f32(laid != 0, ox, oy, x, y)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_as_mist_box_clamp(
    x0: i64,
    x1: i64,
    y0: i64,
    y1: i64,
    clip: *const MistBox,
    out: *mut MistBox,
) -> u8 {
    if !ptr_ok(clip) || !mut_ptr_ok(out) {
        return 0;
    }
    let full = MistBox { x0: 0, x1: 255, y0: 0, y1: 255 };
    let c = unsafe { *clip };
    let valid_clip = mist_box_clamp(c.x0 as i64, c.x1 as i64, c.y0 as i64, c.y1 as i64, &full);
    unsafe { *out = mist_box_clamp(x0, x1, y0, y1, &valid_clip) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_as_mist_box_expand(dst: *mut MistBox, add: *const MistBox) -> u8 {
    if !mut_ptr_ok(dst) || !ptr_ok(add) {
        return 0;
    }
    let full = MistBox { x0: 0, x1: 255, y0: 0, y1: 255 };
    let d_in = unsafe { *dst };
    let a_in = unsafe { *add };
    let mut d = mist_box_clamp(d_in.x0 as i64, d_in.x1 as i64, d_in.y0 as i64, d_in.y1 as i64, &full);
    let a = mist_box_clamp(a_in.x0 as i64, a_in.x1 as i64, a_in.y0 as i64, a_in.y1 as i64, &full);
    mist_box_expand(&mut d, &a);
    unsafe { *dst = d };
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_as_mist_vis_tri_span_ok(wx0: i64, wx1: i64, wy0: i64, wy1: i64) -> u8 {
    u8::from(mist_vis_tri_span_ok(wx0, wx1, wy0, wy1))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_as_mist_vis_chunk_addr(
    wx: i32,
    wy: i32,
    out: *mut MistVisChunkAddr,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = mist_vis_chunk_addr(wx, wy) };
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_as_mist_area_level(on: u8, amount: f32) -> f32 {
    mist_area_level(on != 0, amount)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_as_mist_raise_floor(
    floor: *mut f32,
    z: f32,
    top: f32,
    surface: u8,
) -> u8 {
    if !mut_ptr_ok(floor) {
        return 0;
    }
    u8::from(mist_raise_floor(unsafe { &mut *floor }, z, top, surface != 0))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_as_mist_try_slope(
    a: *const Vec3F,
    b: *const Vec3F,
    c: *const Vec3F,
    inv: f32,
    water: u8,
    out: *mut Vec2F,
) -> u8 {
    if !ptr_ok(a) || !ptr_ok(b) || !ptr_ok(c) || !mut_ptr_ok(out) {
        return 0;
    }
    match mist_try_slope(unsafe { *a }, unsafe { *b }, unsafe { *c }, inv, water != 0) {
        Some(s) => {
            unsafe { *out = s };
            1
        }
        None => 0,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_as_mist_hauls(v: f32) -> f32 {
    mist_hauls(v)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_as_mist_eddy(
    rel: *const Vec2F,
    sign: f32,
    out: *mut Vec2F,
) -> u8 {
    if !ptr_ok(rel) || !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = mist_eddy(*rel, sign) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_as_mist_lobes_phases(at: *const Vec3F, out3: *mut f32) -> u8 {
    if !ptr_ok(at) {
        return 0;
    }
    let Some(dst) = (unsafe { slice_from_raw_mut(out3, 3) }) else {
        return 0;
    };
    let p = mist_lobes_phases(unsafe { *at });
    dst.copy_from_slice(&p);
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_as_mist_lobes_of(phases3: *const f32, angle: f32) -> f32 {
    let Some(p) = (unsafe { slice_from_raw(phases3, 3) }) else {
        return 0.0;
    };
    mist_lobes_of([p[0], p[1], p[2]], angle)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_as_mist_air_substeps(dt: f32, air_top: f32) -> u32 {
    mist_air_substeps_f32(dt, air_top) as u32
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_as_mist_next_stamp(
    stamp: i32,
    out_next: *mut i32,
    out_clear: *mut u8,
) -> u8 {
    if !mut_ptr_ok(out_next) || !mut_ptr_ok(out_clear) {
        return 0;
    }
    let (n, c) = mist_next_stamp(stamp);
    unsafe {
        *out_next = n;
        *out_clear = u8::from(c);
    }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_as_mist_flow_step(
    depth: *const f32,
    floor: *const f32,
    link: *const u8,
    next: *mut f32,
    mbox: *const MistBox,
    fbox: *const MistBox,
    flat: u8,
    dt: f32,
    out: *mut MistStepOut,
) -> u8 {
    if !ptr_ok(mbox) || !ptr_ok(fbox) || !mut_ptr_ok(out) {
        return 0;
    }
    if !ranges_disjoint(next, MIST_CELLS, depth, MIST_CELLS)
        || !ranges_disjoint(next, MIST_CELLS, floor, MIST_CELLS)
        || !ranges_disjoint(next, MIST_CELLS, link, MIST_CELLS)
    {
        return 0;
    }
    let Some(d) = (unsafe { slice_from_raw(depth, MIST_CELLS) }) else {
        return 0;
    };
    let Some(f) = (unsafe { slice_from_raw(floor, MIST_CELLS) }) else {
        return 0;
    };
    let Some(l) = (unsafe { bytes_checked(link, MIST_CELLS) }) else {
        return 0;
    };
    let Some(n) = (unsafe { slice_from_raw_mut(next, MIST_CELLS) }) else {
        return 0;
    };
    unsafe {
        *out = mist_flow_step(d, f, l, n, *mbox, *fbox, flat != 0, dt);
    }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_as_mist_drift_step(
    depth: *const f32,
    floor: *const f32,
    link: *const u8,
    next: *mut f32,
    box_in: *const MistBox,
    area: f32,
    dt: f32,
    wind: *const Vec2F,
    out_sent: *mut u8,
) -> u8 {
    if !ptr_ok(box_in) || !ptr_ok(wind) || !mut_ptr_ok(out_sent) {
        return 0;
    }
    if !ranges_disjoint(next, MIST_CELLS, depth, MIST_CELLS)
        || !ranges_disjoint(next, MIST_CELLS, floor, MIST_CELLS)
        || !ranges_disjoint(next, MIST_CELLS, link, MIST_CELLS)
    {
        return 0;
    }
    let Some(d) = (unsafe { slice_from_raw(depth, MIST_CELLS) }) else {
        return 0;
    };
    let Some(f) = (unsafe { slice_from_raw(floor, MIST_CELLS) }) else {
        return 0;
    };
    let Some(l) = (unsafe { bytes_checked(link, MIST_CELLS) }) else {
        return 0;
    };
    let Some(n) = (unsafe { slice_from_raw_mut(next, MIST_CELLS) }) else {
        return 0;
    };
    let sent = mist_drift_step(d, f, l, n, unsafe { *box_in }, area, dt, unsafe { *wind });
    unsafe { *out_sent = u8::from(sent) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_as_mist_lift_falls(
    depth: *const f32,
    lift: *mut f32,
    len: usize,
    dt: f32,
) -> u8 {
    if !ranges_disjoint(lift, len, depth, len) {
        return 0;
    }
    let Some(d) = (unsafe { slice_from_raw(depth, len) }) else {
        return 0;
    };
    let Some(l) = (unsafe { slice_from_raw_mut(lift, len) }) else {
        return 0;
    };
    u8::from(mist_lift_falls_step(d, l, dt))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_as_mist_air_carry(
    floor: *const f32,
    link: *const u8,
    vx: *const f32,
    vy: *const f32,
    depth: *mut f32,
    lift: *mut f32,
    dd: *mut f32,
    dq: *mut f32,
    air_box: *const MistBox,
    h: f32,
    out_box: *mut MistBox,
) -> u8 {
    if !ptr_ok(air_box) || !mut_ptr_ok(out_box) {
        return 0;
    }
    if !ranges_disjoint(depth, MIST_CELLS, lift, MIST_CELLS)
        || !ranges_disjoint(depth, MIST_CELLS, dd, MIST_CELLS)
        || !ranges_disjoint(depth, MIST_CELLS, dq, MIST_CELLS)
        || !ranges_disjoint(lift, MIST_CELLS, dd, MIST_CELLS)
        || !ranges_disjoint(lift, MIST_CELLS, dq, MIST_CELLS)
        || !ranges_disjoint(dd, MIST_CELLS, dq, MIST_CELLS)
        || !ranges_disjoint(depth, MIST_CELLS, floor, MIST_CELLS)
        || !ranges_disjoint(depth, MIST_CELLS, link, MIST_CELLS)
        || !ranges_disjoint(depth, MIST_CELLS, vx, MIST_CELLS)
        || !ranges_disjoint(depth, MIST_CELLS, vy, MIST_CELLS)
        || !ranges_disjoint(lift, MIST_CELLS, floor, MIST_CELLS)
        || !ranges_disjoint(lift, MIST_CELLS, vx, MIST_CELLS)
        || !ranges_disjoint(lift, MIST_CELLS, vy, MIST_CELLS)
        || !ranges_disjoint(dd, MIST_CELLS, floor, MIST_CELLS)
        || !ranges_disjoint(dq, MIST_CELLS, floor, MIST_CELLS)
    {
        return 0;
    }
    let Some(f) = (unsafe { slice_from_raw(floor, MIST_CELLS) }) else {
        return 0;
    };
    let Some(l) = (unsafe { bytes_checked(link, MIST_CELLS) }) else {
        return 0;
    };
    let Some(svx) = (unsafe { slice_from_raw(vx, MIST_CELLS) }) else {
        return 0;
    };
    let Some(svy) = (unsafe { slice_from_raw(vy, MIST_CELLS) }) else {
        return 0;
    };
    let Some(sd) = (unsafe { slice_from_raw_mut(depth, MIST_CELLS) }) else {
        return 0;
    };
    let Some(sl) = (unsafe { slice_from_raw_mut(lift, MIST_CELLS) }) else {
        return 0;
    };
    let Some(sdd) = (unsafe { slice_from_raw_mut(dd, MIST_CELLS) }) else {
        return 0;
    };
    let Some(sdq) = (unsafe { slice_from_raw_mut(dq, MIST_CELLS) }) else {
        return 0;
    };
    unsafe {
        *out_box = mist_air_carry_step(f, l, svx, svy, sd, sl, sdd, sdq, *air_box, h);
    }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_as_mist_air_coast(
    floor: *const f32,
    gx: *const f32,
    gy: *const f32,
    vx: *mut f32,
    vy: *mut f32,
    nx: *mut f32,
    ny: *mut f32,
    air_box: *const MistBox,
    h: f32,
    out: *mut MistCoastOut,
) -> u8 {
    if !ptr_ok(air_box) || !mut_ptr_ok(out) {
        return 0;
    }
    if !ranges_disjoint(vx, MIST_CELLS, vy, MIST_CELLS)
        || !ranges_disjoint(vx, MIST_CELLS, nx, MIST_CELLS)
        || !ranges_disjoint(vx, MIST_CELLS, ny, MIST_CELLS)
        || !ranges_disjoint(vy, MIST_CELLS, nx, MIST_CELLS)
        || !ranges_disjoint(vy, MIST_CELLS, ny, MIST_CELLS)
        || !ranges_disjoint(nx, MIST_CELLS, ny, MIST_CELLS)
        || !ranges_disjoint(vx, MIST_CELLS, floor, MIST_CELLS)
        || !ranges_disjoint(vx, MIST_CELLS, gx, MIST_CELLS)
        || !ranges_disjoint(vx, MIST_CELLS, gy, MIST_CELLS)
        || !ranges_disjoint(vy, MIST_CELLS, floor, MIST_CELLS)
        || !ranges_disjoint(vy, MIST_CELLS, gx, MIST_CELLS)
        || !ranges_disjoint(vy, MIST_CELLS, gy, MIST_CELLS)
        || !ranges_disjoint(nx, MIST_CELLS, floor, MIST_CELLS)
        || !ranges_disjoint(nx, MIST_CELLS, gx, MIST_CELLS)
        || !ranges_disjoint(nx, MIST_CELLS, gy, MIST_CELLS)
        || !ranges_disjoint(ny, MIST_CELLS, floor, MIST_CELLS)
        || !ranges_disjoint(ny, MIST_CELLS, gx, MIST_CELLS)
        || !ranges_disjoint(ny, MIST_CELLS, gy, MIST_CELLS)
    {
        return 0;
    }
    let Some(f) = (unsafe { slice_from_raw(floor, MIST_CELLS) }) else {
        return 0;
    };
    let Some(sgx) = (unsafe { slice_from_raw(gx, MIST_CELLS) }) else {
        return 0;
    };
    let Some(sgy) = (unsafe { slice_from_raw(gy, MIST_CELLS) }) else {
        return 0;
    };
    let Some(svx) = (unsafe { slice_from_raw_mut(vx, MIST_CELLS) }) else {
        return 0;
    };
    let Some(svy) = (unsafe { slice_from_raw_mut(vy, MIST_CELLS) }) else {
        return 0;
    };
    let Some(snx) = (unsafe { slice_from_raw_mut(nx, MIST_CELLS) }) else {
        return 0;
    };
    let Some(sny) = (unsafe { slice_from_raw_mut(ny, MIST_CELLS) }) else {
        return 0;
    };
    unsafe {
        *out = mist_air_coast_step(f, sgx, sgy, svx, svy, snx, sny, *air_box, h);
    }
    1
}

// ===========================================================================
// 4. Anim & Behavior
// ===========================================================================

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_as_anim_key(
    times_ptr: *const f32,
    n: i32,
    t: f32,
    out: *mut AnimKeyResult,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    if n <= 0 {
        unsafe { *out = AnimKeyResult { idx: 0, alpha: 1.0 } };
        return 1;
    }
    let Some(times) = (unsafe { slice_from_raw(times_ptr, n as usize) }) else {
        unsafe { *out = AnimKeyResult { idx: 0, alpha: 1.0 } };
        return 0;
    };
    unsafe { *out = anim_key_sample(times, t) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_as_anim_slerp(
    a: *const QuatWxyz,
    b: *const QuatWxyz,
    w: f32,
    out: *mut QuatWxyz,
) -> u8 {
    if !ptr_ok(a) || !ptr_ok(b) || !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = anim_slerp(*a, *b, w) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_as_anim_morph_frames(
    frame: i32,
    vf: i32,
    tf: i32,
    out: *mut MorphFrameResult,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = anim_morph_frames(frame, vf, tf) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_as_anim_walk_parent_chain(
    parents_ptr: *const i32,
    len: usize,
    start: i32,
    max_hops: usize,
    out: *mut ParentChainWalk,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    let Some(parents) = (unsafe { slice_from_raw(parents_ptr, len) }) else {
        return 0;
    };
    if parents.len() > u32::MAX as usize || max_hops > u32::MAX as usize {
        return 0;
    }
    unsafe { *out = anim_walk_parent_chain(parents, start, max_hops) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_as_beh_quat_mul(
    a: *const QuatWxyz,
    b: *const QuatWxyz,
    out: *mut QuatWxyz,
) -> u8 {
    if !ptr_ok(a) || !ptr_ok(b) || !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = behavior_quat_mul(*a, *b) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_as_beh_quat_rotate(
    q: *const QuatWxyz,
    v: *const Vec3F,
    out: *mut Vec3F,
) -> u8 {
    if !ptr_ok(q) || !ptr_ok(v) || !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = behavior_quat_rotate(*q, *v) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_as_beh_ypr(
    yaw: f32,
    pitch: f32,
    roll: f32,
    out: *mut QuatWxyz,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = behavior_yaw_pitch_roll(yaw, pitch, roll) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_as_beh_quat_dot(a: *const QuatWxyz, b: *const QuatWxyz) -> f32 {
    if !ptr_ok(a) || !ptr_ok(b) {
        return 0.0;
    }
    behavior_quat_dot(unsafe { *a }, unsafe { *b })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_as_beh_quat_norm(
    q: *const QuatWxyz,
    out: *mut QuatWxyz,
) -> u8 {
    if !ptr_ok(q) || !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = behavior_quat_normalize(*q) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_as_beh_quat_yaw(q: *const QuatWxyz) -> f32 {
    if !ptr_ok(q) {
        return 0.0;
    }
    behavior_quat_yaw(unsafe { *q })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_as_beh_quat_pitch(q: *const QuatWxyz) -> f32 {
    if !ptr_ok(q) {
        return 0.0;
    }
    behavior_quat_pitch(unsafe { *q })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_as_beh_quat_roll(q: *const QuatWxyz) -> f32 {
    if !ptr_ok(q) {
        return 0.0;
    }
    behavior_quat_roll(unsafe { *q })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_as_beh_quat_forward(
    q: *const QuatWxyz,
    out: *mut Vec3F,
) -> u8 {
    if !ptr_ok(q) || !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = behavior_quat_forward(*q) };
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_as_beh_clamp(v: f32, lo: f32, hi: f32) -> f32 {
    behavior_clamp(v, lo, hi)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_as_beh_round(v: f32) -> i32 {
    behavior_round(v)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_as_beh_yaw_of(v: *const Vec3F) -> f32 {
    if !ptr_ok(v) {
        return 0.0;
    }
    behavior_yaw_of(unsafe { *v })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_as_beh_cross(
    a: *const Vec3F,
    b: *const Vec3F,
    out: *mut Vec3F,
) -> u8 {
    if !ptr_ok(a) || !ptr_ok(b) || !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = behavior_cross(*a, *b) };
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_as_beh_zoom(dist: f32, zoom_vel: f32, dt: f32) -> f32 {
    behavior_zoom(dist, zoom_vel, dt)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_as_beh_step(dt: f32) -> f32 {
    behavior_step(dt)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_as_beh_lag(rate: f32, dt: f32) -> f32 {
    behavior_lag(rate, dt)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_as_beh_focus_step(
    focus: *const Vec3F,
    target: *const Vec3F,
    offset: *const Vec3F,
    a: f32,
    out: *mut Vec3F,
) -> u8 {
    if !ptr_ok(focus) || !ptr_ok(target) || !ptr_ok(offset) || !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = behavior_focus_step(*focus, *target, *offset, a) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_as_beh_rig(
    focus: *const Vec3F,
    dist: f32,
    q: *const QuatWxyz,
    out: *mut Vec3F,
) -> u8 {
    if !ptr_ok(focus) || !ptr_ok(q) || !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = behavior_rig(*focus, dist, *q) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_as_beh_gui_scaled(
    p: *const Vec3F,
    scale: f32,
    out: *mut Vec3F,
) -> u8 {
    if !ptr_ok(p) || !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = behavior_gui_scaled(*p, scale) };
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_as_beh_viewport_span(lo: f32, hi: f32) -> i32 {
    behavior_viewport_span(lo, hi)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_as_beh_nav_basis(
    yaw_deg: f32,
    out: *mut NavBasisResult,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = behavior_nav_basis(yaw_deg) };
    1
}

// ===========================================================================
// Footstep Dust Simulation (`cxrs_foot_dust_*`)
// ===========================================================================

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_foot_dust_new() -> *mut FootDustSim {
    Box::into_raw(Box::new(FootDustSim::new()))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_foot_dust_free(ptr: *mut FootDustSim) {
    if mut_ptr_ok(ptr) {
        unsafe { drop(Box::from_raw(ptr)) };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_foot_dust_clear(ptr: *mut FootDustSim) {
    if mut_ptr_ok(ptr) {
        unsafe { (*ptr).clear() };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_foot_dust_emit(
    ptr: *mut FootDustSim,
    x: f32,
    y: f32,
    z: f32,
    hx: f32,
    hy: f32,
    surface_kind: u8,
    intensity: f32,
    scale: f32,
    wetness: f32,
) {
    if mut_ptr_ok(ptr) {
        unsafe { (*ptr).emit_step([x, y, z], [hx, hy], surface_kind, intensity, scale, wetness) };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_foot_dust_step(
    ptr: *mut FootDustSim,
    dt: f32,
    wind_x: f32,
    wind_y: f32,
) -> u32 {
    if !mut_ptr_ok(ptr) {
        return 0;
    }
    unsafe { (*ptr).step(dt, [wind_x, wind_y]) as u32 }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_foot_dust_count(ptr: *const FootDustSim) -> u32 {
    if !ptr_ok(ptr) {
        return 0;
    }
    unsafe { (*ptr).live_count() as u32 }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_foot_dust_pack(
    ptr: *const FootDustSim,
    out: *mut FootDustPackedRec,
    cap: u32,
) -> u32 {
    if !ptr_ok(ptr) || cap == 0 {
        return 0;
    }
    let Some(dst) = (unsafe { slice_from_raw_mut(out, cap as usize) }) else {
        return 0;
    };
    unsafe { (*ptr).pack(dst) as u32 }
}

// ===========================================================================
// Unit & Miri Alignment-Guard Tests
// ===========================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use core::ptr;

    use cx_core::alloy::sims::{AIR_PLACE_CITY, AIR_PLACE_FOREST, AIR_PLACE_SWAMP};

    use crate::test_util::MisalignedBuf;

    #[test]
    fn ffi_alloy_sims_end_to_end_and_null_safe() {
        unsafe {
            // Services null guards & selfcheck.
            assert_eq!(cxrs_p17_as_behavior_init(ptr::null_mut(), ptr::null_mut()), 0);
            assert_eq!(cxrs_p17_as_air_area_init(ptr::null_mut(), ptr::null_mut(), 0), 0);
            assert_eq!(cxrs_p17_as_behavior_selfcheck(), 1);

            // AirPlaces & AirArea round-trip.
            cxrs_p17_as_air_places_clear_overrides();
            assert_eq!(cxrs_p17_as_air_places_lookup(b"tcn01".as_ptr(), 5), AIR_PLACE_CITY);
            assert_eq!(cxrs_p17_as_air_places_put_override(b"tcn01".as_ptr(), 5, b"swamp".as_ptr(), 5), 1);
            assert_eq!(cxrs_p17_as_air_places_lookup(b"TCN01".as_ptr(), 5), AIR_PLACE_SWAMP);
            cxrs_p17_as_air_places_clear_overrides();

            let sum = AirTileSummary { tile_count: 8, tree_tiles: 5, ..Default::default() };
            let mut look = AirLookResult::default();
            assert_eq!(
                cxrs_p17_as_air_places_resolve(b"custom".as_ptr(), 6, 0, 0, ptr::null(), 0, &sum, &mut look),
                1
            );
            assert_eq!(look.place, AIR_PLACE_FOREST);
            assert_eq!(cxrs_p17_as_air_tile_count(-2, 4), 0);
            assert_eq!(cxrs_p17_as_air_tile_count(4, 5), 20);
            let mut col = 0u32;
            let mut row = 0u32;
            assert_eq!(cxrs_p17_as_air_tile_coords(7, 4, &mut col, &mut row), 1);
            assert_eq!((col, row), (3, 1));
            assert_eq!(cxrs_p17_as_air_tile_coords(7, 0, &mut col, &mut row), 0);

            // Dangly spring, grid plan, air wind, body closest.
            let mut sp = DanglySpringParams::default();
            assert_eq!(cxrs_p17_as_dangly_compute_spring(1.0, 0.8, 2, 224.0, &mut sp), 1);
            assert!(sp.omega > 0.0 && sp.zeta > 0.0);
            let mut gp = DanglyGridPlan::default();
            assert_eq!(cxrs_p17_as_dangly_grid_plan(1, 1.2, 1.5, &mut gp), 1);
            assert!(gp.joint_count <= 28);

            let at = Vec3F { x: 1.0, y: 2.0, z: 0.0 };
            let mean = Vec3F { x: 3.5, y: 0.0, z: 0.0 };
            let mut w_out = Vec3F::default();
            assert_eq!(cxrs_p17_as_dangly_air_at(&at, 0.5, &mean, 1.0, &mut w_out), 1);
            assert!(w_out.x.is_finite());

            // GroundMist bounds & helpers.
            assert_eq!(cxrs_p17_as_mist_corner_for(0.0), -128);
            assert_eq!(cxrs_p17_as_mist_column(1, -128, -128, 0.5, 0.5), 128 * 256 + 128);
            let full = MistBox { x0: 0, x1: 255, y0: 0, y1: 255 };
            let mut cl = cx_core::alloy::sims::mist_empty_box();
            assert_eq!(cxrs_p17_as_mist_box_clamp(-10, 300, 5, 10, &full, &mut cl), 1);
            assert_eq!(cl, MistBox { x0: 0, x1: 255, y0: 5, y1: 10 });
            assert_eq!(cxrs_p17_as_mist_vis_tri_span_ok(-2_000_000_000, 2_000_000_000, 0, 1), 0);

            // Anim & Behavior round-trips.
            let times = [0.0f32, 1.0, 2.0];
            let mut ak = AnimKeyResult::default();
            assert_eq!(cxrs_p17_as_anim_key(times.as_ptr(), 3, 1.5, &mut ak), 1);
            assert_eq!(ak.idx, 2);
            assert!((ak.alpha - 0.5).abs() < 1e-6);

            let mut mf = MorphFrameResult::default();
            assert_eq!(cxrs_p17_as_anim_morph_frames(12, 4, 16, &mut mf), 1);
            assert_eq!((mf.pos_frame, mf.lerp_pos, mf.uv_frame, mf.lerp_uv), (3, 0, 3, 1));

            let mut q = QuatWxyz::default();
            assert_eq!(cxrs_p17_as_beh_ypr(37.0, 21.0, 24.0, &mut q), 1);
            assert!((cxrs_p17_as_beh_quat_yaw(&q) - 37.0).abs() < 2e-4);
            assert!((cxrs_p17_as_beh_quat_pitch(&q) - 21.0).abs() < 2e-4);
            assert!((cxrs_p17_as_beh_quat_roll(&q) - 24.0).abs() < 2e-4);

            let mut nav = NavBasisResult::default();
            assert_eq!(cxrs_p17_as_beh_nav_basis(0.0, &mut nav), 1);
            assert!((nav.forward.y - 1.0).abs() < 1e-5 && (nav.right.x - 1.0).abs() < 1e-5);

            // Null & length-overflow rejections.
            assert_eq!(cxrs_p17_as_air_places_resolve(ptr::null(), usize::MAX, 0, 0, ptr::null(), 0, &sum, &mut look), 0);
            assert_eq!(cxrs_p17_as_anim_key(ptr::null(), 4, 1.0, &mut ak), 0);
            assert_eq!(cxrs_p17_as_beh_ypr(0.0, 0.0, 0.0, ptr::null_mut()), 0);
            assert_eq!(cxrs_p17_as_mist_box_clamp(0, 1, 0, 1, ptr::null(), &mut cl), 0);
        }
    }

    #[test]
    fn ffi_alignment_guards_reject_misaligned_pointers_under_miri() {
        let mut ba = MisalignedBuf::<512>::zeroed();
        let mut bb = MisalignedBuf::<512>::zeroed();
        let sum = AirTileSummary::default();
        let v = Vec3F::default();
        let q = QuatWxyz { w: 1.0, x: 0.0, y: 0.0, z: 0.0 };
        let full = MistBox { x0: 0, x1: 255, y0: 0, y1: 255 };
        unsafe {
            assert_eq!(cxrs_p17_as_behavior_init(ba.mut_ptr::<HookManager>(), bb.mut_ptr::<FrameHost>()), 0);
            assert_eq!(cxrs_p17_as_air_area_init(ba.mut_ptr::<HookManager>(), bb.mut_ptr::<FrameHost>(), 0), 0);
            assert_eq!(cxrs_p17_as_air_area_epoch_state(ba.mut_ptr::<AirAreaEpochState>()), 0);
            assert_eq!(cxrs_p17_as_air_places_resolve(b"tcn01".as_ptr(), 5, 0, 0, ptr::null(), 0, ba.ptr::<AirTileSummary>(), &mut AirLookResult::default()), 0);
            assert_eq!(cxrs_p17_as_air_tile_coords(5, 4, ba.mut_ptr::<u32>(), bb.mut_ptr::<u32>()), 0);
            assert_eq!(cxrs_p17_as_dangly_compute_spring(1.0, 1.0, 1, 100.0, ba.mut_ptr::<DanglySpringParams>()), 0);
            assert_eq!(cxrs_p17_as_dangly_grid_plan(1, 1.0, 1.0, ba.mut_ptr::<DanglyGridPlan>()), 0);
            assert_eq!(cxrs_p17_as_dangly_air_at(ba.ptr::<Vec3F>(), 0.0, &v, 1.0, &mut Vec3F::default()), 0);
            assert_eq!(cxrs_p17_as_dangly_body_add_box(&v, &v, ba.ptr::<Mat4F>(), 0, &mut DanglyBodyBoxResult::default()), 0);
            assert_eq!(cxrs_p17_as_mist_box_clamp(0, 1, 0, 1, &full, ba.mut_ptr::<MistBox>()), 0);
            assert_eq!(cxrs_p17_as_mist_vis_chunk_addr(0, 0, ba.mut_ptr::<MistVisChunkAddr>()), 0);
            assert_eq!(cxrs_p17_as_mist_raise_floor(ba.mut_ptr::<f32>(), 0.0, 2.0, 0), 0);
            assert_eq!(cxrs_p17_as_anim_key(ba.ptr::<f32>(), 2, 0.5, &mut AnimKeyResult::default()), 0);
            assert_eq!(cxrs_p17_as_anim_slerp(&q, &q, 0.5, ba.mut_ptr::<QuatWxyz>()), 0);
            assert_eq!(cxrs_p17_as_anim_morph_frames(0, 4, 4, ba.mut_ptr::<MorphFrameResult>()), 0);
            assert_eq!(cxrs_p17_as_beh_ypr(0.0, 0.0, 0.0, ba.mut_ptr::<QuatWxyz>()), 0);
            assert_eq!(cxrs_p17_as_beh_nav_basis(0.0, ba.mut_ptr::<NavBasisResult>()), 0);
            assert_eq!(cxrs_p17_as_air_area_commit_enter(b"a".as_ptr(), 1, 0, &sum, ba.ptr::<Vec2F>(), 1), 0);
        }
    }

    #[test]
    fn ffi_dangly_mist_beh_roundtrips_aliasing_and_miri_guards() {
        let mut ba = MisalignedBuf::<512>::zeroed();
        let mut bb = MisalignedBuf::<512>::zeroed();
        let id = Mat4F {
            m: [
                1.0, 0.0, 0.0, 0.0,
                0.0, 1.0, 0.0, 0.0,
                0.0, 0.0, 1.0, 0.0,
                0.0, 0.0, 0.0, 1.0,
            ],
        };
        let p = DanglyStepParams {
            part_world: id,
            mean: Vec3F { x: 1.0, y: 0.0, z: 0.0 },
            point: Vec3F::default(),
            time: 0.1,
            field: 1.0,
            dt: 0.016,
            wind_gain: 1.0,
            tilt: 1.0,
            cage: 1.0,
            strand_knob: 1.0,
            omega: 5.0,
            zeta: 0.2,
            air_gain: 1.0,
            cone: 1.2,
            rest_down: Vec3F { x: 0.0, y: 0.0, z: -1.0 },
            hang: Vec3F { x: 0.0, y: 0.0, z: -1.0 },
            class_id: 2,
            shear: 0,
            rig_strand: 1,
            worn: 1,
            columns: 1,
            segments: 1,
        };
        let rest = [Vec3F { x: 0.0, y: 0.0, z: 0.0 }, Vec3F { x: 0.0, y: 0.0, z: -1.0 }];
        let parent = [-1i32, 0];
        let cap = [0.0f32, 0.3];
        let diag = [Vec3F { x: 0.5, y: 0.5, z: 0.5 }; 2];
        let off = [Vec3F::default(); 2];
        let bjoint = [-1i32, 1];
        let mut hdr = DanglyStateHeader { prev_scale: 1.0, ..Default::default() };
        let mut sx = [Vec3F::default(); 2];
        let mut sv = [Vec3F::default(); 2];
        let mut pub_x = [Vec3F::default(); 2];
        let mut targ = [Vec3F::default(); 2];
        let mut bones = [id; 2];
        let wall_plane = [Vec4F { x: 0.0, y: 1.0, z: 0.0, w: 1.0 }];
        let wall_e = [Vec4F { x: 1.0, y: 0.0, z: 0.0, w: 0.0 }];
        let wall_first = [0i32, 0];
        let wall_count = [0i32, 1];
        let wall_pf = [0i32];
        let wall_pc = [0.05f32];
        let body_a = [Vec3F { x: 0.0, y: -1.0, z: 0.0 }];
        let body_b = [Vec3F { x: 0.0, y: -1.0, z: -1.0 }];
        let body_r = [0.2f32];
        let mut did = 0u8;

        unsafe {
            // Valid small 2-joint / 1-capsule / 1-wall roundtrip under Miri.
            assert_eq!(
                cxrs_p17_as_dangly_joints_step(
                    &p, rest.as_ptr(), parent.as_ptr(), cap.as_ptr(), 2,
                    diag.as_ptr(), off.as_ptr(), 2, bjoint.as_ptr(), 2,
                    &mut hdr, sx.as_mut_ptr(), sv.as_mut_ptr(), pub_x.as_mut_ptr(), targ.as_mut_ptr(), 2,
                    wall_plane.as_ptr(), wall_e.as_ptr(), wall_e.as_ptr(), wall_e.as_ptr(), 1,
                    wall_first.as_ptr(), wall_count.as_ptr(), 2, wall_pf.as_ptr(), wall_pc.as_ptr(), 1,
                    body_a.as_ptr(), body_b.as_ptr(), body_r.as_ptr(), 1,
                    bones.as_mut_ptr(), 2, &mut did,
                ),
                1
            );
            assert_eq!(did, 1);

            // Aliasing rejection (sx == sv), misaligned params, usize::MAX count.
            assert_eq!(
                cxrs_p17_as_dangly_joints_step(
                    &p, rest.as_ptr(), parent.as_ptr(), cap.as_ptr(), 2,
                    diag.as_ptr(), off.as_ptr(), 2, bjoint.as_ptr(), 2,
                    &mut hdr, sx.as_mut_ptr(), sx.as_mut_ptr(), pub_x.as_mut_ptr(), targ.as_mut_ptr(), 2,
                    ptr::null(), ptr::null(), ptr::null(), ptr::null(), 0,
                    ptr::null(), ptr::null(), 0, ptr::null(), ptr::null(), 0,
                    ptr::null(), ptr::null(), ptr::null(), 0,
                    bones.as_mut_ptr(), 2, &mut did,
                ),
                0
            );
            assert_eq!(
                cxrs_p17_as_dangly_joints_step(
                    ba.ptr::<DanglyStepParams>(), rest.as_ptr(), parent.as_ptr(), cap.as_ptr(), 2,
                    diag.as_ptr(), off.as_ptr(), 2, bjoint.as_ptr(), 2,
                    &mut hdr, sx.as_mut_ptr(), sv.as_mut_ptr(), pub_x.as_mut_ptr(), targ.as_mut_ptr(), 2,
                    ptr::null(), ptr::null(), ptr::null(), ptr::null(), 0,
                    ptr::null(), ptr::null(), 0, ptr::null(), ptr::null(), 0,
                    ptr::null(), ptr::null(), ptr::null(), 0,
                    bones.as_mut_ptr(), 2, &mut did,
                ),
                0
            );
            assert_eq!(
                cxrs_p17_as_dangly_joints_step(
                    &p, rest.as_ptr(), parent.as_ptr(), cap.as_ptr(), usize::MAX,
                    diag.as_ptr(), off.as_ptr(), 2, bjoint.as_ptr(), 2,
                    &mut hdr, sx.as_mut_ptr(), sv.as_mut_ptr(), pub_x.as_mut_ptr(), targ.as_mut_ptr(), 2,
                    ptr::null(), ptr::null(), ptr::null(), ptr::null(), 0,
                    ptr::null(), ptr::null(), 0, ptr::null(), ptr::null(), 0,
                    ptr::null(), ptr::null(), ptr::null(), 0,
                    bones.as_mut_ptr(), 2, &mut did,
                ),
                0
            );

            // Body push & colliders push valid + aliasing + misaligned.
            let mut shove = [Vec3F::default(); 2];
            assert_eq!(
                cxrs_p17_as_dangly_body_push(
                    body_a.as_ptr(), body_b.as_ptr(), body_r.as_ptr(), 1,
                    sx.as_mut_ptr(), rest.as_ptr(), parent.as_ptr(), 2, shove.as_mut_ptr(),
                ),
                1
            );
            assert_eq!(
                cxrs_p17_as_dangly_body_push(
                    body_a.as_ptr(), body_b.as_ptr(), body_r.as_ptr(), 1,
                    sx.as_mut_ptr(), rest.as_ptr(), parent.as_ptr(), 2, sx.as_mut_ptr(),
                ),
                0
            );
            assert_eq!(
                cxrs_p17_as_dangly_colliders_push(
                    wall_plane.as_ptr(), wall_e.as_ptr(), wall_e.as_ptr(), wall_e.as_ptr(), 1,
                    wall_first.as_ptr(), wall_count.as_ptr(), 2, wall_pf.as_ptr(), wall_pc.as_ptr(), 1,
                    sx.as_mut_ptr(), rest.as_ptr(), 2,
                ),
                1
            );
            assert_eq!(
                cxrs_p17_as_dangly_colliders_push(
                    wall_plane.as_ptr(), wall_e.as_ptr(), wall_e.as_ptr(), wall_e.as_ptr(), 1,
                    wall_first.as_ptr(), wall_count.as_ptr(), 2, wall_pf.as_ptr(), wall_pc.as_ptr(), 1,
                    sx.as_mut_ptr(), sx.as_ptr(), 2,
                ),
                0
            );

            // Vanilla dangly run valid + aliasing + misaligned.
            let vcons = [0.0f32, 100.0];
            let mut vhdr = VanillaStateHeader::default();
            let mut vcur = [Vec3F::default(); 2];
            let mut vprev = [Vec3F::default(); 2];
            let mut vvel = [Vec3F::default(); 2];
            let mut vdst = [Vec3F::default(); 2];
            let wpos = Vec3F::default();
            let wrot = QuatXyzw { x: 0.0, y: 0.0, z: 0.0, w: 1.0 };
            let wind = Vec3F { x: 1.0, y: 0.0, z: 0.0 };
            let mut moved = 0.0f32;
            assert_eq!(
                cxrs_p17_as_vanilla_dangly_run(
                    rest.as_ptr(), vcons.as_ptr(), 2, 0.3, 1.0, 0.8,
                    &mut vhdr, vcur.as_mut_ptr(), vprev.as_mut_ptr(), vvel.as_mut_ptr(),
                    &wpos, &wrot, &wind, 0.05, vdst.as_mut_ptr(), &mut moved,
                ),
                1
            );
            assert!(moved.is_finite());
            assert_eq!(
                cxrs_p17_as_vanilla_dangly_run(
                    rest.as_ptr(), vcons.as_ptr(), 2, 0.3, 1.0, 0.8,
                    &mut vhdr, vcur.as_mut_ptr(), vcur.as_mut_ptr(), vvel.as_mut_ptr(),
                    &wpos, &wrot, &wind, 0.05, vdst.as_mut_ptr(), &mut moved,
                ),
                0
            );
            assert_eq!(
                cxrs_p17_as_vanilla_dangly_run(
                    rest.as_ptr(), vcons.as_ptr(), 2, 0.3, 1.0, 0.8,
                    ba.mut_ptr::<VanillaStateHeader>(), vcur.as_mut_ptr(), vprev.as_mut_ptr(), vvel.as_mut_ptr(),
                    &wpos, &wrot, &wind, 0.05, vdst.as_mut_ptr(), &mut moved,
                ),
                0
            );

            // Mist 65k-grid exports: null, misaligned, and aliasing guards (zero 65k loops under Miri).
            let mbox = MistBox { x0: 0, x1: 1, y0: 0, y1: 1 };
            let mut mout = MistStepOut::default();
            let mut sent = 0u8;
            let w2 = Vec2F { x: 1.0, y: 0.0 };
            let mut cbox = MistBox::default();
            let mut cout = MistCoastOut::default();
            let mut dummy_f = [0.0f32; 4];
            let dummy_b = [0u8; 4];
            assert_eq!(cxrs_p17_as_mist_flow_step(ptr::null(), dummy_f.as_ptr(), dummy_b.as_ptr(), dummy_f.as_mut_ptr(), &mbox, &mbox, 0, 0.1, &mut mout), 0);
            assert_eq!(cxrs_p17_as_mist_flow_step(dummy_f.as_ptr(), dummy_f.as_ptr(), dummy_b.as_ptr(), dummy_f.as_mut_ptr(), &mbox, &mbox, 0, 0.1, &mut mout), 0);
            assert_eq!(cxrs_p17_as_mist_flow_step(ba.ptr::<f32>(), dummy_f.as_ptr(), dummy_b.as_ptr(), bb.mut_ptr::<f32>(), &mbox, &mbox, 0, 0.1, &mut mout), 0);
            assert_eq!(cxrs_p17_as_mist_drift_step(dummy_f.as_ptr(), dummy_f.as_ptr(), dummy_b.as_ptr(), dummy_f.as_mut_ptr(), &mbox, 0.1, 0.1, &w2, &mut sent), 0);
            assert_eq!(cxrs_p17_as_mist_drift_step(ba.ptr::<f32>(), dummy_f.as_ptr(), dummy_b.as_ptr(), bb.mut_ptr::<f32>(), &mbox, 0.1, 0.1, &w2, &mut sent), 0);
            assert_eq!(cxrs_p17_as_mist_air_carry(dummy_f.as_ptr(), dummy_b.as_ptr(), dummy_f.as_ptr(), dummy_f.as_ptr(), dummy_f.as_mut_ptr(), dummy_f.as_mut_ptr(), dummy_f.as_mut_ptr(), dummy_f.as_mut_ptr(), &mbox, 0.1, &mut cbox), 0);
            assert_eq!(cxrs_p17_as_mist_air_coast(dummy_f.as_ptr(), dummy_f.as_ptr(), dummy_f.as_ptr(), dummy_f.as_mut_ptr(), dummy_f.as_mut_ptr(), dummy_f.as_mut_ptr(), dummy_f.as_mut_ptr(), &mbox, 0.1, &mut cout), 0);

            // Mist lift_falls small 4-element roundtrip + aliasing.
            let depth4 = [1.0f32, 0.5, 0.0, 2.0];
            let mut lift4 = [0.5f32, 0.4, 0.1, 1.0];
            assert_eq!(cxrs_p17_as_mist_lift_falls(depth4.as_ptr(), lift4.as_mut_ptr(), 4, 0.1), 1);
            assert_eq!(cxrs_p17_as_mist_lift_falls(lift4.as_ptr(), lift4.as_mut_ptr(), 4, 0.1), 0);

            // Behavior pointer null & misaligned guards.
            let q = QuatWxyz { w: 1.0, x: 0.0, y: 0.0, z: 0.0 };
            let v = Vec3F { x: 1.0, y: 2.0, z: 3.0 };
            let mut qout = QuatWxyz::default();
            let mut vout = Vec3F::default();
            assert_eq!(cxrs_p17_as_beh_quat_mul(ptr::null(), &q, &mut qout), 0);
            assert_eq!(cxrs_p17_as_beh_quat_mul(&q, ba.ptr::<QuatWxyz>(), &mut qout), 0);
            assert_eq!(cxrs_p17_as_beh_quat_rotate(ba.ptr::<QuatWxyz>(), &v, &mut vout), 0);
            assert_eq!(cxrs_p17_as_beh_quat_norm(ba.ptr::<QuatWxyz>(), &mut qout), 0);
            assert_eq!(cxrs_p17_as_beh_quat_forward(ba.ptr::<QuatWxyz>(), &mut vout), 0);
            assert_eq!(cxrs_p17_as_beh_cross(ba.ptr::<Vec3F>(), &v, &mut vout), 0);
            assert_eq!(cxrs_p17_as_beh_focus_step(ba.ptr::<Vec3F>(), &v, &v, 0.5, &mut vout), 0);
            assert_eq!(cxrs_p17_as_beh_rig(ba.ptr::<Vec3F>(), 5.0, &q, &mut vout), 0);
            assert_eq!(cxrs_p17_as_beh_gui_scaled(ba.ptr::<Vec3F>(), 1.0, &mut vout), 0);
            assert_eq!(cxrs_p17_as_beh_quat_dot(ptr::null(), &q), 0.0);
            assert_eq!(cxrs_p17_as_beh_quat_yaw(ptr::null()), 0.0);
            assert_eq!(cxrs_p17_as_beh_quat_pitch(ptr::null()), 0.0);
            assert_eq!(cxrs_p17_as_beh_quat_roll(ptr::null()), 0.0);
            assert_eq!(cxrs_p17_as_beh_yaw_of(ptr::null()), 0.0);

            // Footstep dust FFI round-trip + null & misaligned guards.
            assert_eq!(cxrs_foot_dust_count(ptr::null()), 0);
            assert_eq!(cxrs_foot_dust_step(ptr::null_mut(), 0.016, 0.0, 0.0), 0);
            assert_eq!(cxrs_foot_dust_pack(ptr::null(), ptr::null_mut(), 8), 0);
            let fd = cxrs_foot_dust_new();
            assert!(!fd.is_null());
            cxrs_foot_dust_emit(fd, 1.0, 2.0, 0.0, 1.0, 0.0, 0, 0.7, 1.0, 0.0);
            let live = cxrs_foot_dust_step(fd, 0.05, 1.0, 0.0);
            assert!(live > 0 && live == cxrs_foot_dust_count(fd));
            let mut recs = [FootDustPackedRec::default(); 32];
            let packed = cxrs_foot_dust_pack(fd, recs.as_mut_ptr(), 32);
            assert!(packed > 0 && packed <= live);
            assert_eq!(cxrs_foot_dust_pack(fd, ba.mut_ptr::<FootDustPackedRec>(), 1), 0);
            cxrs_foot_dust_clear(fd);
            assert_eq!(cxrs_foot_dust_count(fd), 0);
            cxrs_foot_dust_free(fd);
        }
    }
}
