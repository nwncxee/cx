//! Phase 18 Slice 1 (`alloy_db_scene`) C ABI exports and Miri alignment-guard tests for
//! `cx_core::alloy::db::scene_db` and `cx_host::services::alloy::hit_test`.
//!
//! All multi-field structs are returned via `*mut Out` out-pointers for Win64 ABI compliance.

use core::mem::size_of;

use cx_core::alloy::db::scene_db::{
    AabbF32, CamClipRect, CamDepthRangeF32, CamPickSegOut, CamRectF32, ContentLaneAddr,
    ContentSnapLayout, DbListMovePlan, FlickerEvalOut, FlickerPulseOut, GuiServerLanesOut,
    HitBoxFaceOut, HitCellFit, HitPointOut, HitSlabOut, HitSyncPlan, HoistFogSelect,
    KeyholeCorridorOut, Mat4F32, PartRangeClamped, PartUnderResult, SceneLightAttenOut,
    SceneLightOwnerSlot, Vec3F32, Vec4F32, cam_clip_to_screen, cam_depth_class, cam_depth_range,
    cam_has_gui_model_mode, cam_map_to_screen, cam_mouse_dir, cam_pick_far,
    cam_pick_segment_ortho, cam_rect, cam_sanitize_extent, clamp_part_range, content_lane_addr,
    content_param_fits, content_short_pressure, content_snapshot_layout, content_span_of,
    db_inputs_quantise_mix, db_list_move_plan, db_list_remove_in_bounds, feed_object_pass_mask,
    feed_part_deform_skip, flicker_eval, flicker_is_pulse, flicker_wave, gui_prefix_eq_ascii_ci,
    gui_server_lanes, gui_should_sync_textures, gui_texel_alpha_is_coverage, hit_admit_object_gates,
    hit_box_face, hit_box_hit, hit_clip_slab, hit_ground_zero, hit_ignore_bit_test,
    hit_is_floor_probe, hit_layer_cell_fit, hit_layer_origin, hit_next_pool_cap, hit_poly_hit,
    hit_poly_hit_plane, hit_probe_bucket, hit_sphere_hit, hit_static_part_admits, hit_surface_bit,
    hit_sync_plan, hit_test_text_quad_local, hit_text_quad_bounds, hoist_fog_moved,
    hoist_select_fog_path, keyhole_corridor_bounds, keyhole_pitch_deg, part_tree_is_under,
    part_tree_lod_hidden, part_tree_merge_can_add, part_tree_subtree_enabled, scene_light_atten,
    scene_light_owner_slot, scene_unique_name_prefix_len, snap_reach_far_accept, xform_bound_radius,
    xform_build_trs, xform_near_matrix, xform_rot_of, xform_round_bbox_grid, xform_scale_of,
    xform_snap_pose_changed, xform_transform_aabb,
};
use cx_host::runtime::frame::FrameHost;
use cx_host::runtime::hooks::HookManager;
use cx_host::services::alloy::hit_test::{
    HitTestRustService, hit_test_frames, hit_test_is_armed, hit_test_min_door_alpha,
    hit_test_period_tick, hit_test_periods_fired, hit_test_reset_period, hit_test_set_min_door_alpha,
    hit_test_set_walk_mesh_default, hit_test_walk_mesh_default,
};

use crate::bytes_from_raw;
use crate::host::services::init_rust_service;

#[inline]
fn const_ptr_ok<T>(p: *const T) -> bool {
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
// 1. HitTestRustService (`cxrs_p18_db_scene_hit_*`)
// ===========================================================================

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_db_scene_hit_init(
    hooks: *mut HookManager,
    frames: *mut FrameHost,
) -> u8 {
    if !mut_ptr_ok(hooks) || !mut_ptr_ok(frames) {
        return 0;
    }
    let mut svc = HitTestRustService;
    unsafe { init_rust_service(&mut svc, hooks, frames) }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_db_scene_hit_is_armed() -> u8 {
    u8::from(hit_test_is_armed())
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_db_scene_hit_period_tick() -> u8 {
    u8::from(hit_test_period_tick())
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_db_scene_hit_frames() -> i32 {
    hit_test_frames()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_db_scene_hit_periods_fired() -> u64 {
    hit_test_periods_fired()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_db_scene_hit_reset_period() {
    hit_test_reset_period();
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_db_scene_hit_set_min_door_alpha(v: f32) {
    hit_test_set_min_door_alpha(v);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_db_scene_hit_min_door_alpha() -> f32 {
    hit_test_min_door_alpha()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_db_scene_hit_set_walk_mesh_default(v: u8) {
    hit_test_set_walk_mesh_default(v != 0);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_db_scene_hit_walk_mesh_default() -> u8 {
    u8::from(hit_test_walk_mesh_default())
}

// ===========================================================================
// 2. HitTest / HitBounds / HitFeed / HitProbe
// ===========================================================================

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_db_scene_hit_probe_bucket(
    has_info: u8,
    box_only: u8,
    mode: i32,
) -> u8 {
    hit_probe_bucket(has_info != 0, box_only, mode)
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn cxrs_p18_db_scene_hit_admit_gates(
    same_scene: u8,
    visible: u8,
    cls: u8,
    skip_chars: u8,
    alpha_pos: u8,
    door_alpha_gate: u8,
    fade_above_min: u8,
    ignored: u8,
) -> u8 {
    u8::from(hit_admit_object_gates(
        same_scene != 0,
        visible != 0,
        cls,
        skip_chars != 0,
        alpha_pos != 0,
        door_alpha_gate != 0,
        fade_above_min != 0,
        ignored != 0,
    ))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_db_scene_hit_ignore_bit_test(
    bits_ptr: *const u64,
    bits_len: usize,
    obj_idx: i32,
) -> u8 {
    let Some(bits) = (unsafe { slice_from_raw(bits_ptr, bits_len) }) else {
        return 0;
    };
    u8::from(hit_ignore_bit_test(bits, obj_idx))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_db_scene_hit_static_part_admits(
    trigger: u8,
    walkmesh: u8,
    want_walkmesh: u8,
    want_static_placeables: u8,
) -> u8 {
    u8::from(hit_static_part_admits(
        trigger != 0,
        walkmesh != 0,
        want_walkmesh != 0,
        want_static_placeables != 0,
    ))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_db_scene_hit_layer_origin(min_w: i32, max_w: i32, dim: i32) -> i32 {
    if min_w > max_w || dim <= 0 {
        return min_w;
    }
    hit_layer_origin(min_w, max_w, dim)
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_p18_db_scene_hit_layer_cell_fit(
    wx0: i32,
    wy0: i32,
    wx1: i32,
    wy1: i32,
    origin_x: i32,
    origin_y: i32,
    dim: i32,
    max_cells: i32,
    out: *mut HitCellFit,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = hit_layer_cell_fit(wx0, wy0, wx1, wy1, origin_x, origin_y, dim, max_cells) };
    1
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_p18_db_scene_hit_sync_plan(
    cur_takes: i32,
    cur_remark: i64,
    cur_composes: i64,
    st_takes: i32,
    st_remark: i64,
    st_composes: i64,
    static_up_to: i32,
    world_up_to: i32,
    gui_up_to: i32,
    all: u8,
    want_objects: u8,
    world: u8,
    out: *mut HitSyncPlan,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe {
        *out = hit_sync_plan(
            cur_takes,
            cur_remark,
            cur_composes,
            st_takes,
            st_remark,
            st_composes,
            static_up_to,
            world_up_to,
            gui_up_to,
            all != 0,
            want_objects != 0,
            world != 0,
        );
    }
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_db_scene_hit_surface_bit(surface: i32) -> u64 {
    hit_surface_bit(surface)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_db_scene_hit_next_pool_cap(cur: i32) -> i32 {
    hit_next_pool_cap(cur)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_db_scene_hit_clip_slab(
    o: f32,
    d: f32,
    lo: f32,
    hi: f32,
    t0: f32,
    t1: f32,
    out: *mut HitSlabOut,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = hit_clip_slab(o, d, lo, hi, t0, t1) };
    1
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn cxrs_p18_db_scene_hit_box_hit(
    fx: f32,
    fy: f32,
    fz: f32,
    tx: f32,
    ty: f32,
    tz: f32,
    minx: f32,
    miny: f32,
    minz: f32,
    maxx: f32,
    maxy: f32,
    maxz: f32,
    eps: f32,
) -> u8 {
    u8::from(hit_box_hit(
        [fx, fy, fz],
        [tx, ty, tz],
        [minx, miny, minz],
        [maxx, maxy, maxz],
        eps,
    ))
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_p18_db_scene_hit_box_face(
    fx: f32,
    fy: f32,
    fz: f32,
    tx: f32,
    ty: f32,
    tz: f32,
    minx: f32,
    miny: f32,
    minz: f32,
    maxx: f32,
    maxy: f32,
    maxz: f32,
    out: *mut HitBoxFaceOut,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe {
        *out = hit_box_face(
            [fx, fy, fz],
            [tx, ty, tz],
            [minx, miny, minz],
            [maxx, maxy, maxz],
        );
    }
    1
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn cxrs_p18_db_scene_hit_sphere_hit(
    fx: f32,
    fy: f32,
    fz: f32,
    tx: f32,
    ty: f32,
    tz: f32,
    cx: f32,
    cy: f32,
    cz: f32,
    radius: f32,
) -> u8 {
    u8::from(hit_sphere_hit([fx, fy, fz], [tx, ty, tz], [cx, cy, cz], radius))
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_p18_db_scene_hit_poly_hit(
    ax: f32,
    ay: f32,
    az: f32,
    bx: f32,
    by: f32,
    bz: f32,
    cx: f32,
    cy: f32,
    cz: f32,
    fx: f32,
    fy: f32,
    fz: f32,
    tx: f32,
    ty: f32,
    tz: f32,
    eps: f32,
    out: *mut HitPointOut,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe {
        *out = hit_poly_hit(
            [ax, ay, az],
            [bx, by, bz],
            [cx, cy, cz],
            [fx, fy, fz],
            [tx, ty, tz],
            eps,
        );
    }
    1
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_p18_db_scene_hit_poly_hit_plane(
    ax: f32,
    ay: f32,
    az: f32,
    bx: f32,
    by: f32,
    bz: f32,
    cx: f32,
    cy: f32,
    cz: f32,
    nx: f32,
    ny: f32,
    nz: f32,
    d: f32,
    fx: f32,
    fy: f32,
    fz: f32,
    tx: f32,
    ty: f32,
    tz: f32,
    eps: f32,
    out: *mut HitPointOut,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe {
        *out = hit_poly_hit_plane(
            [ax, ay, az],
            [bx, by, bz],
            [cx, cy, cz],
            [nx, ny, nz],
            d,
            [fx, fy, fz],
            [tx, ty, tz],
            eps,
        );
    }
    1
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_p18_db_scene_hit_ground_zero(
    fx: f32,
    fy: f32,
    fz: f32,
    tx: f32,
    ty: f32,
    tz: f32,
    ground: u8,
    walkmesh: u8,
    out: *mut HitPointOut,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe {
        *out = hit_ground_zero([fx, fy, fz], [tx, ty, tz], ground != 0, walkmesh != 0);
    }
    1
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn cxrs_p18_db_scene_hit_is_floor_probe(
    objects: u8,
    walkmesh: u8,
    fx: f32,
    fy: f32,
    fz: f32,
    tx: f32,
    ty: f32,
    tz: f32,
) -> u8 {
    u8::from(hit_is_floor_probe(
        objects != 0,
        walkmesh != 0,
        [fx, fy, fz],
        [tx, ty, tz],
    ))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_db_scene_hit_text_quad_bounds(
    max_width: f32,
    max_height: f32,
    hit_margin: f32,
    out: *mut AabbF32,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = hit_text_quad_bounds(max_width, max_height, hit_margin) };
    1
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_p18_db_scene_hit_test_text_quad_local(
    ax: f32,
    ay: f32,
    az: f32,
    bx: f32,
    by: f32,
    bz: f32,
    lo_x: f32,
    lo_y: f32,
    hi_x: f32,
    hi_y: f32,
    eps: f32,
    out: *mut HitPointOut,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = hit_test_text_quad_local([ax, ay, az], [bx, by, bz], lo_x, lo_y, hi_x, hi_y, eps) };
    1
}

// ===========================================================================
// 3. SceneDb / Pieces / DbFeed / SceneFeed / ContentTable / ContentRows
// ===========================================================================

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_db_scene_clamp_part_range(
    first: i32,
    count: i32,
    max_parts: i32,
    out: *mut PartRangeClamped,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = clamp_part_range(first, count, max_parts) };
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_db_scene_dblist_remove_in_bounds(at: i32, count: i32) -> u8 {
    u8::from(db_list_remove_in_bounds(at, count))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_db_scene_dblist_move_plan(
    at: i32,
    to: i32,
    count: i32,
    out: *mut DbListMovePlan,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = db_list_move_plan(at, to, count) };
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_db_scene_unique_name_prefix_len(
    base_len: usize,
    suffix_len: usize,
    max_len: usize,
) -> usize {
    scene_unique_name_prefix_len(base_len, suffix_len, max_len)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_db_scene_feed_pass_mask(dirty: u32, is_static: u8) -> u32 {
    feed_object_pass_mask(dirty, is_static != 0)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_db_scene_feed_deform_skip(
    dirty: u32,
    recipe: i32,
    slot: i32,
    retrying: u8,
) -> u8 {
    u8::from(feed_part_deform_skip(dirty, recipe, slot, retrying != 0))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_db_scene_content_span_of(lanes: i32) -> i32 {
    content_span_of(lanes)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_db_scene_content_lane_addr(
    lane: i32,
    cp_n: u32,
    cp_at: u32,
    cp_lanes: u32,
    pool_len: usize,
    out: *mut ContentLaneAddr,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = content_lane_addr(lane, cp_n, cp_at, cp_lanes, pool_len) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_db_scene_content_snap_layout(
    row_count: usize,
    pool_top: usize,
    out: *mut ContentSnapLayout,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = content_snapshot_layout(row_count, pool_top) };
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_db_scene_content_short_pressure(
    used: i32,
    limit: i32,
    pool_top: i32,
    max_pool: i32,
    share: i32,
) -> u8 {
    u8::from(content_short_pressure(used, limit, pool_top, max_pool, share))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_db_scene_content_param_fits(
    kind: u8,
    is_int: u8,
    count: i32,
) -> u8 {
    u8::from(content_param_fits(kind, is_int != 0, count))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_db_scene_light_owner_slot(
    raw_id: i64,
    max_parts: i64,
    max_lights: i64,
    out: *mut SceneLightOwnerSlot,
) -> u8 {
    if !mut_ptr_ok(out)
        || max_parts <= 0
        || max_parts > i32::MAX as i64
        || max_lights <= 0
        || max_lights > i32::MAX as i64
        || max_parts > i64::MAX - max_lights - 1
    {
        return 0;
    }
    unsafe { *out = scene_light_owner_slot(raw_id, max_parts, max_lights) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_db_scene_light_atten(
    dx: f32,
    dy: f32,
    dz: f32,
    range: f32,
    out: *mut SceneLightAttenOut,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = scene_light_atten(dx, dy, dz, range) };
    1
}

// ===========================================================================
// 4. PartTree & DbXform / DbXform.Attach
// ===========================================================================

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_db_scene_part_under(
    parents_ptr: *const i32,
    parents_len: usize,
    p: usize,
    root: usize,
    first: usize,
    max_hops: usize,
    out: *mut PartUnderResult,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    if !crate::ranges_disjoint(out, 1, parents_ptr, parents_len) {
        return 0;
    }
    let Some(parents) = (unsafe { slice_from_raw(parents_ptr, parents_len) }) else {
        return 0;
    };
    unsafe { *out = part_tree_is_under(parents, p, root, first, max_hops) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_db_scene_part_subtree_enabled(
    parents_ptr: *const i32,
    enabled_ptr: *const u8,
    len: usize,
    p: usize,
    first: usize,
    max_hops: usize,
) -> u8 {
    let Some(parents) = (unsafe { slice_from_raw(parents_ptr, len) }) else {
        return 0;
    };
    let Some(enabled) = (unsafe { checked_bytes(enabled_ptr, len) }) else {
        return 0;
    };
    u8::from(part_tree_subtree_enabled(parents, enabled, p, first, max_hops))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_db_scene_part_merge_can_add(head_verts: i32, add_verts: i32) -> u8 {
    u8::from(part_tree_merge_can_add(head_verts, add_verts))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_db_scene_part_lod_hidden(tree: u8, shown: u8) -> u8 {
    u8::from(part_tree_lod_hidden(tree, shown))
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_p18_db_scene_xform_build_trs(
    scale: f32,
    qx: f32,
    qy: f32,
    qz: f32,
    qw: f32,
    px: f32,
    py: f32,
    pz: f32,
    out: *mut Mat4F32,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = xform_build_trs(scale, [qx, qy, qz, qw], [px, py, pz]) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_db_scene_xform_scale_of(m: *const Mat4F32) -> f32 {
    if !const_ptr_ok(m) {
        return 0.0;
    }
    xform_scale_of(unsafe { &*m })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_db_scene_xform_rot_of(
    m: *const Mat4F32,
    out: *mut Vec4F32,
) -> u8 {
    if !const_ptr_ok(m) || !mut_ptr_ok(out) || !crate::ranges_disjoint(out, 1, m, 1) {
        return 0;
    }
    let q = xform_rot_of(unsafe { &*m });
    unsafe {
        *out = Vec4F32 {
            x: q[0],
            y: q[1],
            z: q[2],
            w: q[3],
        };
    }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_db_scene_xform_near_matrix(
    a: *const Mat4F32,
    b: *const Mat4F32,
    eps: f32,
) -> u8 {
    if !const_ptr_ok(a) || !const_ptr_ok(b) {
        return 0;
    }
    u8::from(xform_near_matrix(unsafe { &*a }, unsafe { &*b }, eps))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_db_scene_xform_bound_radius(
    minx: f32,
    miny: f32,
    minz: f32,
    maxx: f32,
    maxy: f32,
    maxz: f32,
    fallback_radius: f32,
) -> f32 {
    xform_bound_radius([minx, miny, minz], [maxx, maxy, maxz], fallback_radius)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_db_scene_xform_round_bbox(
    vx: f32,
    vy: f32,
    vz: f32,
    grid: f32,
    out: *mut Vec3F32,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    let r = xform_round_bbox_grid([vx, vy, vz], grid);
    unsafe {
        *out = Vec3F32 {
            x: r[0],
            y: r[1],
            z: r[2],
        };
    }
    1
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn cxrs_p18_db_scene_xform_snap_changed(
    cpx: f32,
    cpy: f32,
    cpz: f32,
    cqx: f32,
    cqy: f32,
    cqz: f32,
    cqw: f32,
    npx: f32,
    npy: f32,
    npz: f32,
    nqx: f32,
    nqy: f32,
    nqz: f32,
    nqw: f32,
    pos_eps_sq: f32,
    rot_dot_min: f32,
) -> u8 {
    u8::from(xform_snap_pose_changed(
        [cpx, cpy, cpz],
        [cqx, cqy, cqz, cqw],
        [npx, npy, npz],
        [nqx, nqy, nqz, nqw],
        pos_eps_sq,
        rot_dot_min,
    ))
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_p18_db_scene_xform_transform_aabb(
    minx: f32,
    miny: f32,
    minz: f32,
    maxx: f32,
    maxy: f32,
    maxz: f32,
    m: *const Mat4F32,
    out: *mut AabbF32,
) -> u8 {
    if !const_ptr_ok(m) || !mut_ptr_ok(out) || !crate::ranges_disjoint(out, 1, m, 1) {
        return 0;
    }
    unsafe { *out = xform_transform_aabb([minx, miny, minz], [maxx, maxy, maxz], &*m) };
    1
}

// ===========================================================================
// 5. DbCamera / DbKeyhole / DbInputs.Flicker / DbGui / RenderSnapshot / FrameHoist
// ===========================================================================

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_db_scene_cam_sanitize_extent(v: f32) -> f32 {
    cam_sanitize_extent(v)
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_p18_db_scene_cam_rect(
    has_own: u8,
    cx: f32,
    cy: f32,
    cw: f32,
    ch: f32,
    vp_x: f32,
    vp_y: f32,
    vp_w: f32,
    vp_h: f32,
    gui_scale: f32,
    out: *mut CamRectF32,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = cam_rect(has_own != 0, cx, cy, cw, ch, vp_x, vp_y, vp_w, vp_h, gui_scale) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_db_scene_cam_clip_to_screen(
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    screen_w: i32,
    screen_h: i32,
    out: *mut CamClipRect,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = cam_clip_to_screen(x, y, w, h, screen_w, screen_h) };
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_db_scene_cam_has_gui_model(valid: u8, mode: i32) -> u8 {
    u8::from(cam_has_gui_model_mode(valid != 0, mode))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_db_scene_cam_depth_range(
    fovy_is_zero: u8,
    name_ptr: *const u8,
    name_len: usize,
    out: *mut CamDepthRangeF32,
) -> u8 {
    if !mut_ptr_ok(out) || !crate::ranges_disjoint(out, 1, name_ptr, name_len) {
        return 0;
    }
    let Some(name) = (unsafe { checked_bytes(name_ptr, name_len) }) else {
        return 0;
    };
    let cls = cam_depth_class(fovy_is_zero != 0, name);
    unsafe { *out = cam_depth_range(cls) };
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_db_scene_cam_pick_far(cam_far: f32, render_far: f32) -> f32 {
    cam_pick_far(cam_far, render_far)
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_p18_db_scene_cam_map_to_screen(
    wx: f32,
    wy: f32,
    wz: f32,
    cpx: f32,
    cpy: f32,
    cpz: f32,
    crx: f32,
    cry: f32,
    crz: f32,
    crw: f32,
    fov_deg: f32,
    rx: f32,
    ry: f32,
    rw: f32,
    rh: f32,
    normalized: u8,
    out: *mut Vec3F32,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe {
        *out = cam_map_to_screen(
            [wx, wy, wz],
            [cpx, cpy, cpz],
            [crx, cry, crz, crw],
            fov_deg,
            rx,
            ry,
            rw,
            rh,
            normalized != 0,
        );
    }
    1
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_p18_db_scene_cam_mouse_dir(
    px: i32,
    py: i32,
    rx: f32,
    ry: f32,
    rw: f32,
    rh: f32,
    fov_deg: f32,
    crx: f32,
    cry: f32,
    crz: f32,
    crw: f32,
    out: *mut Vec3F32,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe {
        *out = cam_mouse_dir(px, py, rx, ry, rw, rh, fov_deg, [crx, cry, crz, crw]);
    }
    1
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_p18_db_scene_cam_pick_ortho(
    px: i32,
    py: i32,
    rx: f32,
    ry: f32,
    rw: f32,
    rh: f32,
    grow: f32,
    has_gui_model: u8,
    up_scale: f32,
    pick_x: f32,
    pick_y: f32,
    cpx: f32,
    cpy: f32,
    cpz: f32,
    near: f32,
    far_ortho: f32,
    out: *mut CamPickSegOut,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe {
        *out = cam_pick_segment_ortho(
            px,
            py,
            rx,
            ry,
            rw,
            rh,
            grow,
            has_gui_model != 0,
            up_scale,
            pick_x,
            pick_y,
            [cpx, cpy, cpz],
            near,
            far_ortho,
        );
    }
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_db_scene_keyhole_pitch_deg(
    ex: f32,
    ey: f32,
    ez: f32,
    px: f32,
    py: f32,
    pz: f32,
) -> f32 {
    keyhole_pitch_deg([ex, ey, ez], [px, py, pz])
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_p18_db_scene_keyhole_corridor(
    ex: f32,
    ey: f32,
    ez: f32,
    tx: f32,
    ty: f32,
    tz: f32,
    fov_deg: f32,
    cut: f32,
    out: *mut KeyholeCorridorOut,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = keyhole_corridor_bounds([ex, ey, ez], [tx, ty, tz], fov_deg, cut) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_db_scene_flicker_is_pulse(
    values_ptr: *const f32,
    values_len: usize,
    n_keys: usize,
    columns: i32,
    bezier: u8,
    out: *mut FlickerPulseOut,
) -> u8 {
    if !mut_ptr_ok(out) || !crate::ranges_disjoint(out, 1, values_ptr, values_len) {
        return 0;
    }
    let Some(vals) = (unsafe { slice_from_raw(values_ptr, values_len) }) else {
        return 0;
    };
    unsafe { *out = flicker_is_pulse(vals, n_keys, columns, bezier != 0) };
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_db_scene_flicker_wave(t: f32, phase: f32, depth: f32) -> f32 {
    flicker_wave(t, phase, depth)
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_p18_db_scene_flicker_eval(
    radius: f32,
    multiplier: f32,
    anim_flags: u8,
    r_lo: f32,
    r_hi: f32,
    m_lo: f32,
    m_hi: f32,
    amp: f32,
    time_s: f32,
    speed: f32,
    id_raw: i64,
    suppress_wave: u8,
    out: *mut FlickerEvalOut,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe {
        *out = flicker_eval(
            radius,
            multiplier,
            anim_flags,
            r_lo,
            r_hi,
            m_lo,
            m_hi,
            amp,
            time_s,
            speed,
            id_raw,
            suppress_wave != 0,
        );
    }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_db_scene_gui_prefix_eq(
    hay_ptr: *const u8,
    hay_len: usize,
    pfx_ptr: *const u8,
    pfx_len: usize,
) -> u8 {
    let Some(hay) = (unsafe { checked_bytes(hay_ptr, hay_len) }) else {
        return 0;
    };
    let Some(pfx) = (unsafe { checked_bytes(pfx_ptr, pfx_len) }) else {
        return 0;
    };
    u8::from(gui_prefix_eq_ascii_ci(hay, pfx))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_db_scene_gui_sync_textures(
    load_screen: u8,
    in_module: u8,
    load_panel: u8,
) -> u8 {
    u8::from(gui_should_sync_textures(
        load_screen != 0,
        in_module != 0,
        load_panel != 0,
    ))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_db_scene_gui_alpha_is_coverage(
    lit_scene: u8,
    plt: u8,
    env_mapped: u8,
) -> u8 {
    u8::from(gui_texel_alpha_is_coverage(
        lit_scene != 0,
        plt != 0,
        env_mapped != 0,
    ))
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_p18_db_scene_gui_server_lanes(
    ax: f32,
    ay: f32,
    az: f32,
    cx: f32,
    cy: f32,
    cz: f32,
    tx: f32,
    ty: f32,
    tz: f32,
    tw: f32,
    alpha: f32,
    out: *mut GuiServerLanesOut,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = gui_server_lanes([ax, ay, az], [cx, cy, cz], [tx, ty, tz, tw], alpha) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_db_scene_hoist_select_fog(
    have_area: u8,
    have_area_scene: u8,
    scene_valid: u8,
    has_shell: u8,
    col_fog_on: u8,
    shell_fog_on: u8,
    out: *mut HoistFogSelect,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe {
        *out = hoist_select_fog_path(
            have_area != 0,
            have_area_scene != 0,
            scene_valid != 0,
            has_shell != 0,
            col_fog_on != 0,
            shell_fog_on != 0,
        );
    }
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_db_scene_hoist_fog_moved(now: f32, said: f32, step: f32) -> u8 {
    u8::from(hoist_fog_moved(now, said, step))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_db_scene_snap_reach_far(cur_far: f32, candidate_far: f32) -> f32 {
    snap_reach_far_accept(cur_far, candidate_far)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_db_scene_inputs_quantise_mix(h: u64, v: f32) -> u64 {
    db_inputs_quantise_mix(h, v)
}

// ===========================================================================
// Miri-Safe FFI & Alignment-Guard Tests
// ===========================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::MisalignedBuf;

    #[test]
    fn null_misaligned_and_aliasing_guards_reject_safely() {
        let mut a = MisalignedBuf::<2048>::zeroed();
        let mut b = MisalignedBuf::<2048>::zeroed();

        unsafe {
            assert_eq!(cxrs_p18_db_scene_hit_init(core::ptr::null_mut(), core::ptr::null_mut()), 0);
            assert_eq!(
                cxrs_p18_db_scene_hit_init(a.mut_ptr::<HookManager>(), b.mut_ptr::<FrameHost>()),
                0
            );
            assert_eq!(cxrs_p18_db_scene_hit_ignore_bit_test(a.ptr::<u64>(), 2, 0), 0);
            assert_eq!(cxrs_p18_db_scene_hit_ignore_bit_test(core::ptr::null(), usize::MAX, 0), 0);
            assert_eq!(cxrs_p18_db_scene_hit_layer_cell_fit(0, 0, 1, 1, 0, 0, 16, 8, a.mut_ptr::<HitCellFit>()), 0);
            assert_eq!(cxrs_p18_db_scene_hit_sync_plan(0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, a.mut_ptr::<HitSyncPlan>()), 0);
            assert_eq!(cxrs_p18_db_scene_hit_clip_slab(0.0, 1.0, 0.0, 1.0, 0.0, 1.0, a.mut_ptr::<HitSlabOut>()), 0);
            assert_eq!(cxrs_p18_db_scene_hit_box_face(0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, a.mut_ptr::<HitBoxFaceOut>()), 0);
            assert_eq!(cxrs_p18_db_scene_hit_poly_hit(0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, -1.0, 1e-4, a.mut_ptr::<HitPointOut>()), 0);
            assert_eq!(cxrs_p18_db_scene_hit_ground_zero(0.0, 0.0, 1.0, 0.0, 0.0, -1.0, 1, 1, a.mut_ptr::<HitPointOut>()), 0);
            assert_eq!(cxrs_p18_db_scene_hit_text_quad_bounds(1.0, 1.0, 0.0, a.mut_ptr::<AabbF32>()), 0);
            assert_eq!(cxrs_p18_db_scene_hit_test_text_quad_local(0.0, 0.0, 1.0, 0.0, 0.0, -1.0, 0.0, -1.0, 1.0, 0.0, 1e-4, a.mut_ptr::<HitPointOut>()), 0);

            assert_eq!(cxrs_p18_db_scene_clamp_part_range(0, 10, 100, a.mut_ptr::<PartRangeClamped>()), 0);
            assert_eq!(cxrs_p18_db_scene_dblist_move_plan(0, 1, 2, a.mut_ptr::<DbListMovePlan>()), 0);
            assert_eq!(cxrs_p18_db_scene_content_lane_addr(0, 1, 0, 1, 2, a.mut_ptr::<ContentLaneAddr>()), 0);
            assert_eq!(cxrs_p18_db_scene_content_snap_layout(1, 1, a.mut_ptr::<ContentSnapLayout>()), 0);
            assert_eq!(cxrs_p18_db_scene_light_owner_slot(1, 10, 10, a.mut_ptr::<SceneLightOwnerSlot>()), 0);
            assert_eq!(cxrs_p18_db_scene_light_atten(0.0, 0.0, 0.0, 5.0, a.mut_ptr::<SceneLightAttenOut>()), 0);

            let parents = [-1i32, 0];
            let mut pu = PartUnderResult::default();
            assert_eq!(cxrs_p18_db_scene_part_under(a.ptr::<i32>(), 2, 1, 0, 0, 16, &mut pu), 0);
            assert_eq!(cxrs_p18_db_scene_part_under(parents.as_ptr(), 2, 1, 0, 0, 16, core::ptr::null_mut()), 0);
            assert_eq!(cxrs_p18_db_scene_part_subtree_enabled(a.ptr::<i32>(), b"11".as_ptr(), 2, 1, 0, 16), 0);

            let mut mat = Mat4F32::default();
            assert_eq!(cxrs_p18_db_scene_xform_build_trs(1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, a.mut_ptr::<Mat4F32>()), 0);
            assert_eq!(cxrs_p18_db_scene_xform_scale_of(a.ptr::<Mat4F32>()), 0.0);
            assert_eq!(cxrs_p18_db_scene_xform_rot_of(a.ptr::<Mat4F32>(), b.mut_ptr::<Vec4F32>()), 0);
            // Aliasing guard on xform_rot_of & xform_transform_aabb (raw pointers from one provenance for Miri).
            let mp: *mut Mat4F32 = &mut mat;
            assert_eq!(cxrs_p18_db_scene_xform_rot_of(mp.cast_const(), mp.cast::<Vec4F32>()), 0);
            assert_eq!(cxrs_p18_db_scene_xform_transform_aabb(0.0, 0.0, 0.0, 1.0, 1.0, 1.0, mp.cast_const(), mp.cast::<AabbF32>()), 0);
            assert_eq!(cxrs_p18_db_scene_xform_near_matrix(a.ptr::<Mat4F32>(), mp.cast_const(), 1e-5), 0);
            assert_eq!(cxrs_p18_db_scene_xform_round_bbox(1.0, 2.0, 3.0, 0.001, a.mut_ptr::<Vec3F32>()), 0);

            assert_eq!(cxrs_p18_db_scene_cam_rect(0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 100.0, 100.0, 1.0, a.mut_ptr::<CamRectF32>()), 0);
            assert_eq!(cxrs_p18_db_scene_cam_clip_to_screen(0, 0, 10, 10, 100, 100, a.mut_ptr::<CamClipRect>()), 0);
            assert_eq!(cxrs_p18_db_scene_cam_depth_range(0, b"sceneArea".as_ptr(), 9, a.mut_ptr::<CamDepthRangeF32>()), 0);
            assert_eq!(cxrs_p18_db_scene_cam_map_to_screen(0.0, 0.0, -5.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 45.0, 0.0, 0.0, 100.0, 100.0, 0, a.mut_ptr::<Vec3F32>()), 0);
            assert_eq!(cxrs_p18_db_scene_cam_mouse_dir(50, 50, 0.0, 0.0, 100.0, 100.0, 45.0, 0.0, 0.0, 0.0, 1.0, a.mut_ptr::<Vec3F32>()), 0);
            assert_eq!(cxrs_p18_db_scene_cam_pick_ortho(10, 10, 0.0, 0.0, 100.0, 100.0, 1.0, 0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.1, 100.0, a.mut_ptr::<CamPickSegOut>()), 0);
            assert_eq!(cxrs_p18_db_scene_keyhole_corridor(0.0, 0.0, 10.0, 0.0, 0.0, 0.0, 45.0, 1.0, a.mut_ptr::<KeyholeCorridorOut>()), 0);
            assert_eq!(cxrs_p18_db_scene_flicker_is_pulse(a.ptr::<f32>(), 4, 4, 1, 0, b.mut_ptr::<FlickerPulseOut>()), 0);
            assert_eq!(cxrs_p18_db_scene_flicker_eval(5.0, 1.0, 2, 4.0, 6.0, 0.0, 0.0, 1.0, 0.5, 1.0, 1, 0, a.mut_ptr::<FlickerEvalOut>()), 0);
            assert_eq!(cxrs_p18_db_scene_gui_server_lanes(0.1, 0.2, 0.3, 1.0, 0.5, 0.0, 0.5, 1.0, 1.0, 1.0, 0.75, a.mut_ptr::<GuiServerLanesOut>()), 0);
            assert_eq!(cxrs_p18_db_scene_hoist_select_fog(1, 1, 1, 0, 0, 0, a.mut_ptr::<HoistFogSelect>()), 0);
        }
    }

    #[test]
    fn ffi_round_trips_and_zero_len_slices() {
        unsafe {
            // Zero-length slices with null pointers succeed cleanly.
            assert_eq!(cxrs_p18_db_scene_hit_ignore_bit_test(core::ptr::null(), 0, 0), 0);
            assert_eq!(cxrs_p18_db_scene_gui_prefix_eq(core::ptr::null(), 0, core::ptr::null(), 0), 1);

            // HitTest box/poly/ground round trips.
            let mut bf = HitBoxFaceOut::default();
            assert_eq!(
                cxrs_p18_db_scene_hit_box_face(-1.0, 0.5, 0.5, 2.0, 0.5, 0.5, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, &mut bf),
                1
            );
            assert_eq!(bf.code, 1);

            let mut gz = HitPointOut::default();
            assert_eq!(cxrs_p18_db_scene_hit_ground_zero(1.0, 2.0, 4.0, 1.0, 2.0, -4.0, 1, 1, &mut gz), 1);
            assert_eq!(gz.hit, 1);
            assert!((gz.hx - 1.0).abs() < 1e-5 && gz.hz == 0.0);

            // PartTree / Xform round trip.
            let mut m = Mat4F32::default();
            assert_eq!(cxrs_p18_db_scene_xform_build_trs(2.0, 0.0, 0.0, 0.0, 1.0, 10.0, 20.0, 30.0, &mut m), 1);
            assert!((cxrs_p18_db_scene_xform_scale_of(&m) - 2.0).abs() < 1e-5);
            let mut q = Vec4F32::default();
            assert_eq!(cxrs_p18_db_scene_xform_rot_of(&m, &mut q), 1);
            assert!((q.w.abs() - 1.0).abs() < 1e-5);

            // Camera depth range & Flicker pulse round trip.
            let mut dr = CamDepthRangeF32::default();
            let s = b"sceneGUI_MouseOverlay";
            assert_eq!(cxrs_p18_db_scene_cam_depth_range(0, s.as_ptr(), s.len(), &mut dr), 1);
            assert_eq!((dr.near, dr.far), (0.0, 0.02));

            let keys = [5.0f32, 6.0, 5.2, 6.0];
            let mut fp = FlickerPulseOut::default();
            assert_eq!(cxrs_p18_db_scene_flicker_is_pulse(keys.as_ptr(), keys.len(), 4, 1, 0, &mut fp), 1);
            assert_eq!((fp.is_pulse, fp.lo, fp.hi), (1, 5.0, 6.0));

            // FrameHoist fog selection.
            let mut hf = HoistFogSelect::default();
            assert_eq!(cxrs_p18_db_scene_hoist_select_fog(1, 1, 0, 0, 0, 0, &mut hf), 1);
            assert_eq!((hf.path, hf.on), (1, 1));
        }
    }
}
