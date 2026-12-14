//! Phase 17 Slice 5 (`alloy_db_p17`) C ABI exports and Miri alignment-guard tests for
//! `cx_core::alloy_db_core` and `cx_host::services::alloy_db`:
//! - `DbTriggers` & `DbTriggersRustService` (`cxrs_p17_db_trigger_*`)
//! - `EditSelect` & `EditSelectRustService` (`cxrs_p17_db_edit_*`)
//! - `DoorFade` & epoch-safe `DoorFadeTable` (`cxrs_p17_db_door_*`)
//! - `TileBuild` / `TileBuild.Stitch` / `TileHlod` (`cxrs_p17_db_tile_*`, `stitch_*`, `hlod_*`)
//! - `DbLights` & `CxLightIsStatic` (`cxrs_p17_db_light_*`)
//! - `TextObjects` & `TextSlots` (`cxrs_p17_db_text_*`)
//!
//! All multi-field structs are returned via `*mut Out` out-pointers for Win64 ABI compliance.

use core::mem::size_of;

use cx_core::alloy::db::{
    EditLineCol, EditSelectState, EditSelectionRange, EditWordSpan, HlodChunkCoord,
    HlodSettleAction, HlodSettleState, HlodTagDecoded, LightAdjustedF32, LightSlotDecoded,
    TextCaretWalkResult, TextDeletePlan, TextPermVerdict, TextQuadBounds, TextScrollPlan,
    TileGridCoord, TileOrientCosSin, TilePosF32, TriggerHitF32, door_box_enter_face,
    door_fade_clamp, door_fade_scene_changed, door_fade_step, door_opaque, edit_backspace_key,
    edit_caret_at, edit_clear_collapsed_anchor, edit_locate, edit_next_buf_cap,
    edit_selection_range, edit_total_bytes, edit_word_at, edit_word_left, edit_word_right,
    hlod_accept_bucket, hlod_bucket_can_add, hlod_chunk_key_pack, hlod_chunk_key_unpack,
    hlod_next_cap, hlod_settle_step, hlod_tag_decode_bits, hlod_tag_encode_bits, light_adjust,
    light_area_term_clamp, light_classify_admit, light_decode_slot_word, light_effective_bin_cap,
    light_fnv1a_mix, light_is_static_word, light_pack_slot_word, light_resync_due,
    light_static_source_eligible, light_subtracts, stitch_cell_key_3d, stitch_cell_key_3d_i64,
    stitch_neighbor_coord, stitch_neighbor_slot, stitch_on_perimeter, stitch_validate_index_buffer,
    stitch_validate_tri_indices, text_align_to_pixel, text_caret_alpha, text_caret_column_walk,
    text_delete_at_caret_clamp, text_delete_line_scroll_fixup, text_gui_to_pixel_valid,
    text_index_in_bounds, text_indexed_color_len, text_item_array_cap, text_max_lines_norm,
    text_quad_vert_count, text_validate_permutation, tile_cell_from_pos, tile_cell_pos,
    tile_orient_cos_sin, tile_orient_norm, tile_past_ring, tile_ring_for_area,
    trigger_sanitize_height, trigger_segment_mesh, trigger_segment_tri, trigger_surface_admits,
    trigger_tri_vert_count,
};
use cx_host::runtime::frame::FrameHost;
use cx_host::runtime::hooks::HookManager;
use cx_host::services::alloy::db::{
    DbTriggersRustService, EditSelectRustService, door_cache_active_count, door_cache_lookup,
    door_cache_reset, door_cache_scene_epoch, door_cache_track, door_cache_untrack,
    edit_clear_collapsed, edit_enabled, edit_focused, edit_get_state, edit_gui_man, edit_is_armed,
    edit_on_focus, edit_on_mouse_down, edit_on_mouse_up, edit_set_anchor, edit_set_enabled,
    edit_set_gui_man, text_pool_alloc, text_pool_free, text_pool_live_count, text_pool_valid,
    triggers_clear, triggers_count, triggers_is_armed, triggers_next_synthetic_id, triggers_remove,
    triggers_set_highlight, triggers_upsert, triggers_version,
};

use crate::host::services::init_rust_service;
use crate::{bytes_from_raw, bytes_from_raw_mut};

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

#[inline]
unsafe fn checked_bytes_mut<'a>(ptr: *mut u8, len: usize) -> Option<&'a mut [u8]> {
    if len == 0 {
        return Some(&mut []);
    }
    if ptr.is_null() || len > (isize::MAX as usize) {
        return None;
    }
    Some(unsafe { bytes_from_raw_mut(ptr, len) })
}

// ===========================================================================
// 1. DbTriggers & DbTriggersRustService
// ===========================================================================

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_db_trigger_init(
    hooks: *mut HookManager,
    frames: *mut FrameHost,
) -> u8 {
    if !mut_ptr_ok(hooks) || !mut_ptr_ok(frames) {
        return 0;
    }
    let mut svc = DbTriggersRustService;
    unsafe { init_rust_service(&mut svc, hooks, frames) }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_db_trigger_is_armed() -> u8 {
    u8::from(triggers_is_armed())
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_db_trigger_tri_vert_count(raw_verts: i32) -> i32 {
    trigger_tri_vert_count(raw_verts)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_db_trigger_surface_admits(surface_mask: u64) -> u8 {
    u8::from(trigger_surface_admits(surface_mask))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_db_trigger_sanitize_height(height: f32) -> f32 {
    trigger_sanitize_height(height)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_db_trigger_next_synthetic_id() -> i64 {
    triggers_next_synthetic_id()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_db_trigger_upsert(ptr: usize, raw_verts: i32, highlight: u8) -> u8 {
    u8::from(triggers_upsert(ptr, raw_verts, highlight != 0))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_db_trigger_remove(ptr: usize) -> u8 {
    u8::from(triggers_remove(ptr))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_db_trigger_set_highlight(ptr: usize, enabled: u8) -> u8 {
    u8::from(triggers_set_highlight(ptr, enabled != 0))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_db_trigger_clear() {
    triggers_clear();
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_db_trigger_count() -> usize {
    triggers_count()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_db_trigger_version() -> u64 {
    triggers_version()
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_p17_db_trigger_segment_tri(
    ax: f32,
    ay: f32,
    az: f32,
    bx: f32,
    by: f32,
    bz: f32,
    v0x: f32,
    v0y: f32,
    v0z: f32,
    v1x: f32,
    v1y: f32,
    v1z: f32,
    v2x: f32,
    v2y: f32,
    v2z: f32,
    eps: f32,
    out: *mut TriggerHitF32,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    let hit = trigger_segment_tri(
        ax, ay, az, bx, by, bz, v0x, v0y, v0z, v1x, v1y, v1z, v2x, v2y, v2z, eps,
    );
    unsafe { *out = hit };
    1
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_p17_db_trigger_segment_mesh(
    ax: f32,
    ay: f32,
    az: f32,
    bx: f32,
    by: f32,
    bz: f32,
    verts_ptr: *const f32,
    verts_len: usize,
    eps: f32,
    out: *mut TriggerHitF32,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    let Some(verts) = (unsafe { slice_from_raw(verts_ptr, verts_len) }) else {
        return 0;
    };
    let hit = trigger_segment_mesh([ax, ay, az], [bx, by, bz], verts, eps);
    unsafe { *out = hit };
    1
}

// ===========================================================================
// 2. EditSelect & EditSelectRustService
// ===========================================================================

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_db_edit_init(
    hooks: *mut HookManager,
    frames: *mut FrameHost,
) -> u8 {
    if !mut_ptr_ok(hooks) || !mut_ptr_ok(frames) {
        return 0;
    }
    let mut svc = EditSelectRustService;
    unsafe { init_rust_service(&mut svc, hooks, frames) }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_db_edit_is_armed() -> u8 {
    u8::from(edit_is_armed())
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_db_edit_enabled() -> u8 {
    u8::from(edit_enabled())
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_db_edit_set_enabled(v: u8) {
    edit_set_enabled(v != 0);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_db_edit_set_gui_man(ptr: usize) {
    edit_set_gui_man(ptr);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_db_edit_gui_man() -> usize {
    edit_gui_man()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_db_edit_on_focus(edit_ptr: usize) {
    edit_on_focus(edit_ptr);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_db_edit_focused() -> usize {
    edit_focused()
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_db_edit_on_mouse_down(
    caret: i32,
    shift: u8,
    out: *mut EditSelectState,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = edit_on_mouse_down(caret, shift != 0) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_db_edit_on_mouse_up(
    caret: i32,
    total: i32,
    out: *mut EditSelectState,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = edit_on_mouse_up(caret, total) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_db_edit_get_state(out: *mut EditSelectState) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = edit_get_state() };
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_db_edit_set_anchor(anchor: i32) {
    edit_set_anchor(anchor);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_db_edit_clear_collapsed(caret: i32, total: i32) -> i32 {
    edit_clear_collapsed(caret, total)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_db_edit_backspace_key(is_windows: u8) -> i32 {
    edit_backspace_key(is_windows != 0)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_db_edit_clear_collapsed_anchor(
    anchor: i32,
    caret: i32,
    total: i32,
) -> i32 {
    edit_clear_collapsed_anchor(anchor, caret, total)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_db_edit_selection_range(
    anchor: i32,
    caret: i32,
    total: i32,
    out: *mut EditSelectionRange,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = edit_selection_range(anchor, caret, total) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_db_edit_total_bytes(
    line_lens_ptr: *const i32,
    line_count: usize,
) -> i32 {
    let Some(lens) = (unsafe { slice_from_raw(line_lens_ptr, line_count) }) else {
        return 0;
    };
    edit_total_bytes(lens)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_db_edit_caret_at(
    line_lens_ptr: *const i32,
    line_count: usize,
    caret_line: i32,
    caret_col: i32,
) -> i32 {
    let Some(lens) = (unsafe { slice_from_raw(line_lens_ptr, line_count) }) else {
        return 0;
    };
    edit_caret_at(lens, caret_line, caret_col)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_db_edit_locate(
    line_lens_ptr: *const i32,
    line_count: usize,
    last_ends_newline: u8,
    pos: i32,
    out: *mut EditLineCol,
) -> u8 {
    if !mut_ptr_ok(out) || line_count > i32::MAX as usize {
        return 0;
    }
    let Some(lens) = (unsafe { slice_from_raw(line_lens_ptr, line_count) }) else {
        return 0;
    };
    unsafe { *out = edit_locate(lens, last_ends_newline != 0, pos) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_db_edit_word_left(
    bytes_ptr: *const u8,
    bytes_len: usize,
    p: i32,
) -> i32 {
    if bytes_len > i32::MAX as usize {
        return 0;
    }
    let Some(s) = (unsafe { checked_bytes(bytes_ptr, bytes_len) }) else {
        return 0;
    };
    edit_word_left(s, p)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_db_edit_word_right(
    bytes_ptr: *const u8,
    bytes_len: usize,
    p: i32,
) -> i32 {
    if bytes_len > i32::MAX as usize {
        return 0;
    }
    let Some(s) = (unsafe { checked_bytes(bytes_ptr, bytes_len) }) else {
        return 0;
    };
    edit_word_right(s, p)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_db_edit_word_at(
    bytes_ptr: *const u8,
    bytes_len: usize,
    p: i32,
    out: *mut EditWordSpan,
) -> u8 {
    if !mut_ptr_ok(out) || bytes_len > i32::MAX as usize {
        return 0;
    }
    let Some(s) = (unsafe { checked_bytes(bytes_ptr, bytes_len) }) else {
        return 0;
    };
    unsafe { *out = edit_word_at(s, p) };
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_db_edit_next_buf_cap(cur: i32, need: i32) -> i32 {
    edit_next_buf_cap(cur, need)
}

// ===========================================================================
// 3. DoorFade & Epoch-Safe DoorFadeTable
// ===========================================================================

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_db_door_cache_reset(scene_epoch: u64) {
    door_cache_reset(scene_epoch);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_db_door_cache_track(obj: usize) -> i32 {
    door_cache_track(obj)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_db_door_cache_untrack(obj: usize) -> u8 {
    u8::from(door_cache_untrack(obj))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_db_door_cache_lookup(obj: usize) -> i32 {
    door_cache_lookup(obj)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_db_door_cache_active_count() -> usize {
    door_cache_active_count()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_db_door_cache_scene_epoch() -> u64 {
    door_cache_scene_epoch()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_db_door_scene_changed(cur_scene: i32, new_scene: i32) -> u8 {
    u8::from(door_fade_scene_changed(cur_scene, new_scene))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_db_door_clamp(alpha: f32, floor: f32) -> f32 {
    door_fade_clamp(alpha, floor)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_db_door_step(alpha: f32, dt: f32, opaque: u8, floor: f32) -> f32 {
    door_fade_step(alpha, dt, opaque != 0, floor)
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn cxrs_p17_db_door_box_enter_face(
    ax: f32,
    ay: f32,
    az: f32,
    bx: f32,
    by: f32,
    bz: f32,
    minx: f32,
    miny: f32,
    minz: f32,
    maxx: f32,
    maxy: f32,
    maxz: f32,
) -> i32 {
    door_box_enter_face(ax, ay, az, bx, by, bz, minx, miny, minz, maxx, maxy, maxz)
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn cxrs_p17_db_door_opaque(
    ax: f32,
    ay: f32,
    az: f32,
    bx: f32,
    by: f32,
    bz: f32,
    minx: f32,
    miny: f32,
    minz: f32,
    maxx: f32,
    maxy: f32,
    maxz: f32,
    nx: f32,
    ny: f32,
    nz: f32,
    has_norm: u8,
) -> u8 {
    u8::from(door_opaque(
        ax,
        ay,
        az,
        bx,
        by,
        bz,
        minx,
        miny,
        minz,
        maxx,
        maxy,
        maxz,
        nx,
        ny,
        nz,
        has_norm != 0,
    ))
}

// ===========================================================================
// 4. TileBuild, TileBuild.Stitch & TileHlod
// ===========================================================================

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_db_tile_orient_norm(orient: i32) -> u8 {
    tile_orient_norm(orient)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_db_tile_orient_cos_sin(
    orient: i32,
    out: *mut TileOrientCosSin,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = tile_orient_cos_sin(orient) };
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_db_tile_ring_for_area(
    grid_w: i32,
    grid_h: i32,
    border_enabled: u8,
    area_border_ring: i32,
) -> i32 {
    tile_ring_for_area(grid_w, grid_h, border_enabled != 0, area_border_ring)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_db_tile_past_ring(
    gx: i32,
    gy: i32,
    grid_w: i32,
    grid_h: i32,
    ring: i32,
) -> u8 {
    u8::from(tile_past_ring(gx, gy, grid_w, grid_h, ring))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_db_tile_cell_pos(
    gx: i32,
    gy: i32,
    out: *mut TilePosF32,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = tile_cell_pos(gx, gy) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_db_tile_cell_from_pos(
    wx: f32,
    wy: f32,
    out: *mut TileGridCoord,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = tile_cell_from_pos(wx, wy) };
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_db_stitch_neighbor_slot(dx: i32, dy: i32) -> i32 {
    stitch_neighbor_slot(dx, dy)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_db_stitch_neighbor_coord(
    gx: i32,
    gy: i32,
    dx: i32,
    dy: i32,
    out: *mut TileGridCoord,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = stitch_neighbor_coord(gx, gy, dx, dy) };
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_db_stitch_validate_tri(
    i0: u32,
    i1: u32,
    i2: u32,
    vert_count: usize,
) -> u8 {
    u8::from(stitch_validate_tri_indices(i0, i1, i2, vert_count))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_db_stitch_validate_indices(
    indices_ptr: *const u32,
    indices_len: usize,
    vert_count: usize,
) -> u8 {
    let Some(idx) = (unsafe { slice_from_raw(indices_ptr, indices_len) }) else {
        return 0;
    };
    u8::from(stitch_validate_index_buffer(idx, vert_count))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_db_stitch_on_perimeter(lx: f32, ly: f32, eps: f32) -> u8 {
    u8::from(stitch_on_perimeter(lx, ly, eps))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_db_stitch_cell_key_3d(x: f32, y: f32, z: f32, inv_eps: f32) -> i64 {
    stitch_cell_key_3d(x, y, z, inv_eps)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_db_stitch_cell_key_3d_i64(ix: i32, iy: i32, iz: i32) -> i64 {
    stitch_cell_key_3d_i64(ix, iy, iz)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_db_hlod_chunk_key_pack(cx: i32, cy: i32) -> i32 {
    hlod_chunk_key_pack(cx, cy)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_db_hlod_chunk_key_unpack(
    key: i32,
    out: *mut HlodChunkCoord,
) -> u8 {
    if !mut_ptr_ok(out) || !(0..65_536).contains(&key) {
        return 0;
    }
    unsafe { *out = hlod_chunk_key_unpack(key) };
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_db_hlod_tag_encode_bits(cx: i32, cy: i32, mode: u8) -> u32 {
    hlod_tag_encode_bits(cx, cy, mode)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_db_hlod_tag_decode_bits(
    bits: u32,
    out: *mut HlodTagDecoded,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = hlod_tag_decode_bits(bits) };
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_db_hlod_accept_bucket(member_count: i32, total_tris: i32) -> u8 {
    u8::from(hlod_accept_bucket(member_count, total_tris))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_db_hlod_bucket_can_add(
    cur_verts: i32,
    add_verts: i32,
    cur_tris: i32,
    add_tris: i32,
) -> u8 {
    u8::from(hlod_bucket_can_add(cur_verts, add_verts, cur_tris, add_tris))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_db_hlod_next_cap(cur: i32, need: i32) -> i32 {
    hlod_next_cap(cur, need)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_db_hlod_settle_step(
    st: *mut HlodSettleState,
    static_gen: i32,
    enabled: u8,
    out: *mut HlodSettleAction,
) -> u8 {
    if !mut_ptr_ok(st) || !mut_ptr_ok(out) {
        return 0;
    }
    let act = hlod_settle_step(unsafe { &mut *st }, static_gen, enabled != 0);
    unsafe { *out = act };
    1
}

// ===========================================================================
// 5. DbLights & CxLightIsStatic
// ===========================================================================

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_db_light_pack_slot_word(
    slot: i32,
    is_static: u8,
    is_ambient: u8,
    set_index: i32,
) -> i32 {
    let clamped_slot = slot.clamp(-1, 127);
    let clamped_set = set_index.clamp(-1, 32_766);
    light_pack_slot_word(clamped_slot, is_static != 0, is_ambient != 0, clamped_set)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_db_light_is_static_word(w: i32) -> u8 {
    u8::from(light_is_static_word(w))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_db_light_decode_slot_word(
    w: i32,
    out: *mut LightSlotDecoded,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = light_decode_slot_word(w) };
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_db_light_static_source_eligible(
    is_tile: u8,
    dynamic: u8,
    ambient_only: u8,
    lens_flare: u8,
    shadow_caster: u8,
) -> u8 {
    u8::from(light_static_source_eligible(
        is_tile != 0,
        dynamic != 0,
        ambient_only != 0,
        lens_flare != 0,
        shadow_caster != 0,
    ))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_db_light_resync_due(since_resync: i32) -> u8 {
    u8::from(light_resync_due(since_resync))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_db_light_effective_bin_cap(
    configured: i32,
    light_count: i32,
    prev_cap: i32,
) -> i32 {
    light_effective_bin_cap(configured, light_count, prev_cap)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_db_light_fnv1a_mix(h: u64, v: u64) -> u64 {
    light_fnv1a_mix(h, v)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_db_light_classify_admit(
    enabled: u8,
    range: f32,
    inten: f32,
    r: f32,
    g: f32,
    b: f32,
    dir_range: f32,
) -> u8 {
    light_classify_admit(enabled != 0, range, inten, r, g, b, dir_range)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_db_light_subtracts(r: f32, g: f32, b: f32) -> u8 {
    u8::from(light_subtracts(r, g, b))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_db_light_area_term_clamp(v: f32) -> f32 {
    light_area_term_clamp(v)
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_p17_db_light_adjust(
    range: f32,
    inten: f32,
    radius_mult: f32,
    overbright_scale: f32,
    r: f32,
    g: f32,
    b: f32,
    out: *mut LightAdjustedF32,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = light_adjust(range, inten, radius_mult, overbright_scale, r, g, b) };
    1
}

// ===========================================================================
// 6. TextObjects & TextSlots
// ===========================================================================

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_db_text_pool_alloc() -> u32 {
    text_pool_alloc()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_db_text_pool_valid(handle: u32) -> u8 {
    u8::from(text_pool_valid(handle))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_db_text_pool_free(handle: u32) -> u8 {
    u8::from(text_pool_free(handle))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_db_text_pool_live_count() -> usize {
    text_pool_live_count()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_db_text_max_lines_norm(max_lines: i32) -> i32 {
    text_max_lines_norm(max_lines)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_db_text_quad_vert_count(
    glyph_count: usize,
    out: *mut TextQuadBounds,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = text_quad_vert_count(glyph_count) };
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_db_text_indexed_color_len(index: i32) -> i32 {
    text_indexed_color_len(index)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_db_text_item_array_cap(n: i32) -> i32 {
    text_item_array_cap(n)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_db_text_validate_permutation(
    sentinels_ptr: *const isize,
    sentinels_len: usize,
    scratch_ptr: *mut u8,
    scratch_len: usize,
    out: *mut TextPermVerdict,
) -> u8 {
    if !mut_ptr_ok(out) || scratch_len < sentinels_len {
        return 0;
    }
    if !crate::ranges_disjoint(scratch_ptr, scratch_len, sentinels_ptr, sentinels_len) {
        return 0;
    }
    let Some(sentinels) = (unsafe { slice_from_raw(sentinels_ptr, sentinels_len) }) else {
        return 0;
    };
    let Some(scratch) = (unsafe { checked_bytes_mut(scratch_ptr, scratch_len) }) else {
        return 0;
    };
    unsafe { *out = text_validate_permutation(sentinels, scratch) };
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_db_text_index_in_bounds(at: i32, count: i32) -> u8 {
    u8::from(text_index_in_bounds(at, count))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_db_text_delete_line_scroll_fixup(
    at: i32,
    new_line_count: i32,
    cur_top: i32,
    cur_visible: i32,
    out: *mut TextScrollPlan,
) -> u8 {
    if !mut_ptr_ok(out) || new_line_count < 0 {
        return 0;
    }
    unsafe { *out = text_delete_line_scroll_fixup(at, new_line_count, cur_top, cur_visible) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_db_text_delete_at_caret_clamp(
    line_len: i32,
    col: i32,
    count: i32,
    out: *mut TextDeletePlan,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = text_delete_at_caret_clamp(line_len, col, count) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_db_text_caret_column_walk(
    line_lens_ptr: *const i32,
    ends_nl_ptr: *const u8,
    line_count: usize,
    start_line: i32,
    column: i32,
    max_lines: i32,
    out: *mut TextCaretWalkResult,
) -> u8 {
    if !mut_ptr_ok(out) || line_count > i32::MAX as usize {
        return 0;
    }
    let Some(lens) = (unsafe { slice_from_raw(line_lens_ptr, line_count) }) else {
        return 0;
    };
    let Some(nl) = (unsafe { checked_bytes(ends_nl_ptr, line_count) }) else {
        return 0;
    };
    unsafe { *out = text_caret_column_walk(lens, nl, start_line, column, max_lines) };
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_db_text_gui_to_pixel_valid(v: f32) -> u8 {
    u8::from(text_gui_to_pixel_valid(v))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_db_text_align_to_pixel(v: f32, gui_to_pixel: f32) -> f32 {
    text_align_to_pixel(v, gui_to_pixel)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_db_text_caret_alpha(milliseconds: u32) -> f32 {
    text_caret_alpha(milliseconds)
}

// ===========================================================================
// Miri-Safe FFI & Alignment-Guard Tests
// ===========================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::MisalignedBuf;

    #[test]
    fn null_and_misaligned_guards_reject_safely() {
        let mut a = MisalignedBuf::<2048>::zeroed();
        let mut b = MisalignedBuf::<2048>::zeroed();

        unsafe {
            assert_eq!(cxrs_p17_db_trigger_init(core::ptr::null_mut(), core::ptr::null_mut()), 0);
            assert_eq!(
                cxrs_p17_db_trigger_init(a.mut_ptr::<HookManager>(), b.mut_ptr::<FrameHost>()),
                0
            );
            assert_eq!(
                cxrs_p17_db_trigger_segment_tri(
                    0.0, 0.0, 1.0, 0.0, 0.0, -1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0,
                    1e-4, core::ptr::null_mut(),
                ),
                0
            );
            assert_eq!(
                cxrs_p17_db_trigger_segment_tri(
                    0.0, 0.0, 1.0, 0.0, 0.0, -1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0,
                    1e-4, a.mut_ptr::<TriggerHitF32>(),
                ),
                0
            );
            let mut hit = TriggerHitF32::default();
            assert_eq!(
                cxrs_p17_db_trigger_segment_mesh(
                    0.0, 0.0, 1.0, 0.0, 0.0, -1.0, a.ptr::<f32>(), 9, 1e-4, &mut hit
                ),
                0
            );
            assert_eq!(
                cxrs_p17_db_trigger_segment_mesh(
                    0.0, 0.0, 1.0, 0.0, 0.0, -1.0, core::ptr::null(), usize::MAX, 1e-4, &mut hit
                ),
                0
            );

            assert_eq!(cxrs_p17_db_edit_init(core::ptr::null_mut(), core::ptr::null_mut()), 0);
            assert_eq!(cxrs_p17_db_edit_get_state(a.mut_ptr::<EditSelectState>()), 0);
            assert_eq!(cxrs_p17_db_edit_on_mouse_down(0, 0, a.mut_ptr::<EditSelectState>()), 0);
            assert_eq!(cxrs_p17_db_edit_on_mouse_up(0, 0, a.mut_ptr::<EditSelectState>()), 0);
            assert_eq!(cxrs_p17_db_edit_selection_range(0, 2, 5, a.mut_ptr::<EditSelectionRange>()), 0);
            assert_eq!(cxrs_p17_db_edit_locate(a.ptr::<i32>(), 2, 0, 1, b.mut_ptr::<EditLineCol>()), 0);
            assert_eq!(cxrs_p17_db_edit_word_at(b"abc".as_ptr(), 3, 1, a.mut_ptr::<EditWordSpan>()), 0);

            assert_eq!(cxrs_p17_db_tile_orient_cos_sin(1, a.mut_ptr::<TileOrientCosSin>()), 0);
            assert_eq!(cxrs_p17_db_tile_cell_pos(1, 2, a.mut_ptr::<TilePosF32>()), 0);
            assert_eq!(cxrs_p17_db_tile_cell_from_pos(5.0, 5.0, a.mut_ptr::<TileGridCoord>()), 0);
            assert_eq!(cxrs_p17_db_stitch_neighbor_coord(0, 0, 1, 0, a.mut_ptr::<TileGridCoord>()), 0);
            assert_eq!(cxrs_p17_db_stitch_validate_indices(a.ptr::<u32>(), 3, 10), 0);

            assert_eq!(cxrs_p17_db_hlod_chunk_key_unpack(0, a.mut_ptr::<HlodChunkCoord>()), 0);
            let mut cc = HlodChunkCoord::default();
            assert_eq!(cxrs_p17_db_hlod_chunk_key_unpack(-1, &mut cc), 0);
            assert_eq!(cxrs_p17_db_hlod_chunk_key_unpack(65_536, &mut cc), 0);
            assert_eq!(cxrs_p17_db_hlod_tag_decode_bits(0, a.mut_ptr::<HlodTagDecoded>()), 0);
            assert_eq!(
                cxrs_p17_db_hlod_settle_step(
                    a.mut_ptr::<HlodSettleState>(),
                    1,
                    1,
                    b.mut_ptr::<HlodSettleAction>()
                ),
                0
            );

            assert_eq!(cxrs_p17_db_light_decode_slot_word(256, a.mut_ptr::<LightSlotDecoded>()), 0);
            assert_eq!(
                cxrs_p17_db_light_adjust(10.0, 1.0, 1.0, 0.0, 1.0, 1.0, 1.0, a.mut_ptr::<LightAdjustedF32>()),
                0
            );

            assert_eq!(cxrs_p17_db_text_quad_vert_count(4, a.mut_ptr::<TextQuadBounds>()), 0);
            let mut perm = TextPermVerdict::default();
            let mut scratch = [0u8; 4];
            assert_eq!(
                cxrs_p17_db_text_validate_permutation(
                    a.ptr::<isize>(),
                    2,
                    scratch.as_mut_ptr(),
                    4,
                    &mut perm
                ),
                0
            );
            assert_eq!(
                cxrs_p17_db_text_delete_line_scroll_fixup(0, -1, 0, 0, &mut TextScrollPlan::default()),
                0
            );
            assert_eq!(
                cxrs_p17_db_text_delete_line_scroll_fixup(0, 2, 0, 0, a.mut_ptr::<TextScrollPlan>()),
                0
            );
            assert_eq!(
                cxrs_p17_db_text_delete_at_caret_clamp(10, 0, 2, a.mut_ptr::<TextDeletePlan>()),
                0
            );
            assert_eq!(
                cxrs_p17_db_text_caret_column_walk(
                    a.ptr::<i32>(),
                    b"0".as_ptr(),
                    1,
                    0,
                    0,
                    10,
                    b.mut_ptr::<TextCaretWalkResult>()
                ),
                0
            );

            // Independent misaligned/null/aliasing guards across remaining exports.
            assert_eq!(
                cxrs_p17_db_edit_init(a.mut_ptr::<HookManager>(), b.mut_ptr::<FrameHost>()),
                0
            );
            assert_eq!(cxrs_p17_db_edit_total_bytes(a.ptr::<i32>(), 2), 0);
            assert_eq!(cxrs_p17_db_edit_total_bytes(core::ptr::null(), 2), 0);
            assert_eq!(cxrs_p17_db_edit_caret_at(a.ptr::<i32>(), 2, 0, 0), 0);
            assert_eq!(cxrs_p17_db_edit_caret_at(core::ptr::null(), 2, 0, 0), 0);

            let tri = [0.0f32; 9];
            assert_eq!(
                cxrs_p17_db_trigger_segment_mesh(
                    0.0, 0.0, 1.0, 0.0, 0.0, -1.0, tri.as_ptr(), 9, 1e-4, a.mut_ptr::<TriggerHitF32>()
                ),
                0
            );
            assert_eq!(
                cxrs_p17_db_trigger_segment_mesh(
                    0.0, 0.0, 1.0, 0.0, 0.0, -1.0, tri.as_ptr(), 9, 1e-4, core::ptr::null_mut()
                ),
                0
            );

            // Independent misaligned args on edit_locate, hlod_settle_step, text_caret_column_walk.
            let lens = [4i32, 4];
            let mut lc = EditLineCol::default();
            assert_eq!(cxrs_p17_db_edit_locate(a.ptr::<i32>(), 2, 0, 1, &mut lc), 0);
            assert_eq!(cxrs_p17_db_edit_locate(lens.as_ptr(), 2, 0, 1, b.mut_ptr::<EditLineCol>()), 0);

            let mut settle = HlodSettleState::default();
            let mut act = HlodSettleAction::default();
            assert_eq!(cxrs_p17_db_hlod_settle_step(a.mut_ptr::<HlodSettleState>(), 1, 1, &mut act), 0);
            assert_eq!(cxrs_p17_db_hlod_settle_step(&mut settle, 1, 1, b.mut_ptr::<HlodSettleAction>()), 0);

            let nl = [1u8, 0];
            let mut cw = TextCaretWalkResult::default();
            assert_eq!(cxrs_p17_db_text_caret_column_walk(a.ptr::<i32>(), nl.as_ptr(), 2, 0, 0, 10, &mut cw), 0);
            assert_eq!(cxrs_p17_db_text_caret_column_walk(lens.as_ptr(), nl.as_ptr(), 2, 0, 0, 10, b.mut_ptr::<TextCaretWalkResult>()), 0);

            // text_validate_permutation: null, short scratch, aliasing.
            let mut sent = [1isize, 2];
            assert_eq!(cxrs_p17_db_text_validate_permutation(sent.as_ptr(), 2, scratch.as_mut_ptr(), 1, &mut perm), 0);
            assert_eq!(cxrs_p17_db_text_validate_permutation(sent.as_ptr(), 2, core::ptr::null_mut(), 2, &mut perm), 0);
            assert_eq!(cxrs_p17_db_text_validate_permutation(sent.as_ptr(), 2, scratch.as_mut_ptr(), 4, core::ptr::null_mut()), 0);
            assert_eq!(
                cxrs_p17_db_text_validate_permutation(
                    sent.as_ptr(),
                    2,
                    sent.as_mut_ptr() as *mut u8,
                    2,
                    &mut perm
                ),
                0
            );
        }
    }

    #[test]
    fn ffi_end_to_end_round_trips() {
        unsafe {
            // Trigger mesh hit + NaN rejection.
            let tri = [0.0f32, 0.0, 0.0, 2.0, 0.0, 0.0, 0.0, 2.0, 0.0];
            let mut hit = TriggerHitF32::default();
            assert_eq!(
                cxrs_p17_db_trigger_segment_mesh(
                    0.5, 0.5, 1.0, 0.5, 0.5, -1.0, tri.as_ptr(), tri.len(), 1e-4, &mut hit
                ),
                1
            );
            assert_eq!(hit.hit, 1);

            // EditSelect locate & word span.
            let lens = [5i32, 4];
            let mut lc = EditLineCol::default();
            assert_eq!(cxrs_p17_db_edit_locate(lens.as_ptr(), lens.len(), 1, 9, &mut lc), 1);
            assert_eq!((lc.line, lc.col), (2, 0));
            let mut ws = EditWordSpan::default();
            assert_eq!(cxrs_p17_db_edit_word_at(b"foo bar".as_ptr(), 7, 5, &mut ws), 1);
            assert_eq!((ws.start, ws.end), (4, 7));

            // DoorFade clamp & epoch cache.
            assert_eq!(cxrs_p17_db_door_clamp(f32::NAN, 0.2), 0.2);
            cxrs_p17_db_door_cache_reset(99);
            assert_eq!(cxrs_p17_db_door_cache_track(12), 0);
            assert_eq!(cxrs_p17_db_door_cache_lookup(12), 0);
            cxrs_p17_db_door_cache_reset(100);
            assert_eq!(cxrs_p17_db_door_cache_lookup(12), -1);

            // Tile / Stitch / HLOD.
            assert_eq!(cxrs_p17_db_tile_past_ring(i32::MIN, 0, 8, 8, 5), 1);
            let bits = cxrs_p17_db_hlod_tag_encode_bits(-5, 9, 1);
            let mut td = HlodTagDecoded::default();
            assert_eq!(cxrs_p17_db_hlod_tag_decode_bits(bits, &mut td), 1);
            assert_eq!((td.valid, td.mode, td.cx, td.cy), (1, 1, -5, 9));

            // Light static bit 128 round-trip & Adjust.
            let w = cxrs_p17_db_light_pack_slot_word(3, 1, 0, 2);
            assert_eq!(cxrs_p17_db_light_is_static_word(w), 1);
            let mut ld = LightSlotDecoded::default();
            assert_eq!(cxrs_p17_db_light_decode_slot_word(w, &mut ld), 1);
            assert_eq!((ld.is_static, ld.slot, ld.set_index), (1, 3, 2));
            let mut adj = LightAdjustedF32::default();
            assert_eq!(cxrs_p17_db_light_adjust(10.0, 1.0, 1.0, 0.0, 2.0, 1.0, 0.5, &mut adj), 1);
            assert!((adj.adj_radius - 20.0).abs() < 1e-5);

            // Text permutation atomic validation & caret walk.
            let sent = [2isize, 1, 3];
            let mut scratch = [0u8; 3];
            let mut pv = TextPermVerdict::default();
            assert_eq!(
                cxrs_p17_db_text_validate_permutation(
                    sent.as_ptr(),
                    sent.len(),
                    scratch.as_mut_ptr(),
                    scratch.len(),
                    &mut pv
                ),
                1
            );
            assert_eq!((pv.valid, pv.moved), (1, 1));
            let nl = [1u8, 0];
            let mut cw = TextCaretWalkResult::default();
            assert_eq!(
                cxrs_p17_db_text_caret_column_walk(lens.as_ptr(), nl.as_ptr(), 2, 0, 7, 10, &mut cw),
                1
            );
            assert_eq!((cw.valid, cw.line, cw.col), (1, 1, 2));
        }
    }
}
