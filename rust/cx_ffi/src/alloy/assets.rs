//! Phase 17 Slice 1 (`alloy_assets_p17`) C ABI exports and Miri alignment-guard tests for
//! `cx_core::alloy_assets_core` and `cx_host::services::alloy_assets`:
//! - `MdlTokens`, `MdlAscii`, `MdlPost`
//! - `NwSyncReader`
//! - `MaterialExtraSlots` (pure parser/mask + live Rust side-table)
//! - `RasterReader`, `ModelLoad.Objects`, `ModelLoad.Tiles`
//!
//! All multi-field struct outputs are returned via out-pointers for Win64 ABI compliance.

use core::mem::size_of;

use cx_core::alloy::assets::{
    MTR_EXTRA_COUNT, MTR_NAME_BUF, MdlCapResult, MdlIntScan, MdlLineSpan, MdlWordSpan,
    MtrExtraSlotParse, MtrParamParse, NsycFrameInfo, NwSyncPackKey, ObjBlockState, ObjShapeResult,
    RasterPltCheck, SqlitePageStep, TileBlockState, TileWalkOutcome, mdl_axis_angle_to_quat,
    mdl_blob_slice_fits, mdl_break_parent_cycles, mdl_build_touch_counts, mdl_build_touch_fill, mdl_cap_elements,
    mdl_classify_model_type, mdl_classify_node_kind, mdl_classify_render_hint,
    mdl_classify_top_command, mdl_count_words, mdl_cstr_len, mdl_derive_aabb_plane,
    mdl_eq_ascii_icase, mdl_first_word_end, mdl_float_prefix_end, mdl_is_sep, mdl_is_space,
    mdl_next_line, mdl_normalize_vec3, mdl_pack_color_rgb, mdl_parse_bool, mdl_parse_int_or_bool,
    mdl_prune_to_anim_root, mdl_purge_degenerate_faces, mdl_reorder_children, mdl_scan_int,
    mdl_scan_word, mdl_skin_bone_slot_index, mdl_skip_blanks, mdl_starts_with_exact, mdl_track_fits,
    mdl_word_at, mtr_parse_cx_parameter_line, mtr_parse_extra_texture_line, mtr_slot_mask_add,
    mtr_slot_mask_valid, nwsync_classify_sqlite_path, nwsync_effective_bg_cap,
    nwsync_is_packable_restype, nwsync_is_safe_rel_path, nwsync_is_sqlite_busy,
    nwsync_is_valid_sha1_hex, nwsync_normalize_resref, nwsync_parse_pack_key,
    nwsync_sha1_prefix_u64, nwsync_should_enqueue_pack, nwsync_validate_nsyc_header,
    obj_record_appearance, obj_shape_match, obj_stand_down, obj_track_step, raster_first_diff,
    raster_prepare_tga_eligible, raster_tga_fields_agree, raster_tga_post_classify,
    raster_validate_plt_inputs, sqlite_overflow_run, sqlite_page_layout, sqlite_rowid_step,
    tile_stand_down, tile_track_step, tiles_grid_count, tiles_walk,
};
use cx_host::services::alloy::assets as host_aa;

use crate::ranges_disjoint;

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

// ===========================================================================
// 1. MdlTokens (`cxrs_p17_aa_mdl_*`)
// ===========================================================================

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_aa_mdl_is_sep(c: u8) -> u8 {
    u8::from(mdl_is_sep(c))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_aa_mdl_is_space(c: u8) -> u8 {
    u8::from(mdl_is_space(c))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_aa_mdl_cstr_len(ptr: *const u8, len: usize) -> usize {
    let Some(s) = (unsafe { slice_from_raw(ptr, len) }) else {
        return 0;
    };
    mdl_cstr_len(s)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_aa_mdl_next_line(
    ptr: *const u8,
    len: usize,
    at: usize,
    out: *mut MdlLineSpan,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    let Some(s) = (unsafe { slice_from_raw(ptr, len) }) else {
        return 0;
    };
    unsafe { *out = mdl_next_line(s, at) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_aa_mdl_first_word_end(ptr: *const u8, len: usize) -> usize {
    let Some(s) = (unsafe { slice_from_raw(ptr, len) }) else {
        return 0;
    };
    mdl_first_word_end(s)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_aa_mdl_skip_blanks(ptr: *const u8, len: usize) -> usize {
    let Some(s) = (unsafe { slice_from_raw(ptr, len) }) else {
        return 0;
    };
    mdl_skip_blanks(s)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_aa_mdl_eq_ascii_icase(
    a_ptr: *const u8,
    a_len: usize,
    b_ptr: *const u8,
    b_len: usize,
) -> u8 {
    let (Some(a), Some(b)) = (
        unsafe { slice_from_raw(a_ptr, a_len) },
        unsafe { slice_from_raw(b_ptr, b_len) },
    ) else {
        return 0;
    };
    u8::from(mdl_eq_ascii_icase(a, b))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_aa_mdl_starts_with_exact(
    s_ptr: *const u8,
    s_len: usize,
    p_ptr: *const u8,
    p_len: usize,
) -> u8 {
    let (Some(s), Some(p)) = (
        unsafe { slice_from_raw(s_ptr, s_len) },
        unsafe { slice_from_raw(p_ptr, p_len) },
    ) else {
        return 0;
    };
    u8::from(mdl_starts_with_exact(s, p))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_aa_mdl_scan_word(
    ptr: *const u8,
    len: usize,
    at: usize,
    out: *mut MdlWordSpan,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    let Some(s) = (unsafe { slice_from_raw(ptr, len) }) else {
        return 0;
    };
    unsafe { *out = mdl_scan_word(s, at) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_aa_mdl_word_at(
    ptr: *const u8,
    len: usize,
    idx: i32,
    out: *mut MdlWordSpan,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    let Some(s) = (unsafe { slice_from_raw(ptr, len) }) else {
        return 0;
    };
    unsafe { *out = mdl_word_at(s, idx) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_aa_mdl_count_words(ptr: *const u8, len: usize) -> usize {
    let Some(s) = (unsafe { slice_from_raw(ptr, len) }) else {
        return 0;
    };
    mdl_count_words(s)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_aa_mdl_scan_int(
    ptr: *const u8,
    len: usize,
    at: usize,
    old_val: i32,
    out: *mut MdlIntScan,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    let Some(s) = (unsafe { slice_from_raw(ptr, len) }) else {
        return 0;
    };
    unsafe { *out = mdl_scan_int(s, at, old_val) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_aa_mdl_parse_int_or_bool(
    ptr: *const u8,
    len: usize,
    old_val: i32,
) -> i32 {
    let Some(s) = (unsafe { slice_from_raw(ptr, len) }) else {
        return old_val;
    };
    mdl_parse_int_or_bool(s, old_val)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_aa_mdl_parse_bool(
    ptr: *const u8,
    len: usize,
    old_val: u8,
) -> u8 {
    let Some(s) = (unsafe { slice_from_raw(ptr, len) }) else {
        return u8::from(old_val != 0);
    };
    u8::from(mdl_parse_bool(s, old_val != 0))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_aa_mdl_float_prefix_end(
    ptr: *const u8,
    len: usize,
    at: usize,
) -> usize {
    let Some(s) = (unsafe { slice_from_raw(ptr, len) }) else {
        return at.min(len);
    };
    mdl_float_prefix_end(s, at)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_aa_mdl_classify_node_kind(ptr: *const u8, len: usize) -> u8 {
    let Some(s) = (unsafe { slice_from_raw(ptr, len) }) else {
        return 0;
    };
    mdl_classify_node_kind(s)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_aa_mdl_classify_model_type(ptr: *const u8, len: usize) -> u8 {
    let Some(s) = (unsafe { slice_from_raw(ptr, len) }) else {
        return 0;
    };
    mdl_classify_model_type(s)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_aa_mdl_classify_render_hint(ptr: *const u8, len: usize) -> i32 {
    let Some(s) = (unsafe { slice_from_raw(ptr, len) }) else {
        return 0;
    };
    mdl_classify_render_hint(s)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_aa_mdl_classify_top_command(ptr: *const u8, len: usize) -> u8 {
    let Some(s) = (unsafe { slice_from_raw(ptr, len) }) else {
        return 0;
    };
    mdl_classify_top_command(s)
}

// ===========================================================================
// 2. MdlAscii & MdlPost (`cxrs_p17_aa_mdl_*`)
// ===========================================================================

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_aa_mdl_cap_elements(
    declared: i32,
    remaining_bytes: usize,
    stride: i32,
    is_blob: u8,
    out: *mut MdlCapResult,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = mdl_cap_elements(declared, remaining_bytes, stride, is_blob != 0) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_aa_mdl_blob_slice_fits(
    at: usize,
    data_len: usize,
    count: i32,
    stride: i32,
    out_bytes: *mut usize,
) -> u8 {
    if !mut_ptr_ok(out_bytes) {
        return 0;
    }
    match mdl_blob_slice_fits(at, data_len, count, stride) {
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
pub extern "C" fn cxrs_p17_aa_mdl_track_fits(
    ctl_type: i32,
    columns: i32,
    bezier: u8,
    key_count: usize,
    value_count: usize,
) -> u8 {
    u8::from(mdl_track_fits(
        ctl_type,
        columns,
        bezier != 0,
        key_count,
        value_count,
    ))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_aa_mdl_break_parent_cycles(
    parents: *mut i32,
    len: usize,
) -> usize {
    if len > i32::MAX as usize {
        return 0;
    }
    let Some(s) = (unsafe { slice_from_raw_mut(parents, len) }) else {
        return 0;
    };
    mdl_break_parent_cycles(s)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_aa_mdl_prune_to_anim_root(
    parents: *const i32,
    len: usize,
    root_idx: i32,
    out_keep: *mut u8,
    out_clear_ctl: *mut u8,
    out_remap: *mut i32,
    out_kept: *mut usize,
) -> u8 {
    if !mut_ptr_ok(out_kept) || len > i32::MAX as usize {
        return 0;
    }
    if !ranges_disjoint(out_keep, len, out_clear_ctl, len)
        || !ranges_disjoint(out_keep, len, out_remap, len)
        || !ranges_disjoint(out_clear_ctl, len, out_remap, len)
        || !ranges_disjoint(out_keep, len, parents, len)
        || !ranges_disjoint(out_clear_ctl, len, parents, len)
        || !ranges_disjoint(out_remap, len, parents, len)
    {
        return 0;
    }
    let (Some(p), Some(k), Some(c), Some(r)) = (
        unsafe { slice_from_raw(parents, len) },
        unsafe { slice_from_raw_mut(out_keep, len) },
        unsafe { slice_from_raw_mut(out_clear_ctl, len) },
        unsafe { slice_from_raw_mut(out_remap, len) },
    ) else {
        return 0;
    };
    let kept = mdl_prune_to_anim_root(p, root_idx, k, c, r);
    unsafe { *out_kept = kept };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_aa_mdl_reorder_children(
    children: *mut i32,
    child_len: usize,
    is_mesh: *const u8,
    trans_hint: *const i32,
    node_count: usize,
) -> u8 {
    if !ranges_disjoint(children, child_len, is_mesh, node_count)
        || !ranges_disjoint(children, child_len, trans_hint, node_count)
    {
        return 0;
    }
    let (Some(kids), Some(mesh), Some(trans)) = (
        unsafe { slice_from_raw_mut(children, child_len) },
        unsafe { slice_from_raw(is_mesh, node_count) },
        unsafe { slice_from_raw(trans_hint, node_count) },
    ) else {
        return 0;
    };
    u8::from(mdl_reorder_children(kids, mesh, trans))
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_p17_aa_mdl_build_touch_counts(
    v0: *const i32,
    v1: *const i32,
    v2: *const i32,
    face_count: usize,
    verts: usize,
    out_at: *mut i32,
    out_at_len: usize,
    out_total: *mut usize,
) -> u8 {
    if !mut_ptr_ok(out_total) {
        return 0;
    }
    if !ranges_disjoint(out_at, out_at_len, v0, face_count)
        || !ranges_disjoint(out_at, out_at_len, v1, face_count)
        || !ranges_disjoint(out_at, out_at_len, v2, face_count)
    {
        return 0;
    }
    let (Some(a0), Some(a1), Some(a2), Some(at)) = (
        unsafe { slice_from_raw(v0, face_count) },
        unsafe { slice_from_raw(v1, face_count) },
        unsafe { slice_from_raw(v2, face_count) },
        unsafe { slice_from_raw_mut(out_at, out_at_len) },
    ) else {
        return 0;
    };
    match mdl_build_touch_counts(a0, a1, a2, verts, at) {
        Some(total) => {
            unsafe { *out_total = total };
            1
        }
        None => {
            unsafe { *out_total = 0 };
            0
        }
    }
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_p17_aa_mdl_build_touch_fill(
    v0: *const i32,
    v1: *const i32,
    v2: *const i32,
    face_count: usize,
    verts: usize,
    at: *const i32,
    at_len: usize,
    out_list: *mut i32,
    list_len: usize,
) -> u8 {
    if !ranges_disjoint(out_list, list_len, v0, face_count)
        || !ranges_disjoint(out_list, list_len, v1, face_count)
        || !ranges_disjoint(out_list, list_len, v2, face_count)
        || !ranges_disjoint(out_list, list_len, at, at_len)
    {
        return 0;
    }
    let (Some(a0), Some(a1), Some(a2), Some(at_s), Some(list)) = (
        unsafe { slice_from_raw(v0, face_count) },
        unsafe { slice_from_raw(v1, face_count) },
        unsafe { slice_from_raw(v2, face_count) },
        unsafe { slice_from_raw(at, at_len) },
        unsafe { slice_from_raw_mut(out_list, list_len) },
    ) else {
        return 0;
    };
    u8::from(mdl_build_touch_fill(a0, a1, a2, verts, at_s, list))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_aa_mdl_purge_degenerate_faces(
    v0: *const i32,
    v1: *const i32,
    v2: *const i32,
    face_count: usize,
    out_keep: *mut i32,
    out_keep_cap: usize,
    out_kept: *mut usize,
) -> u8 {
    if !mut_ptr_ok(out_kept) || face_count > i32::MAX as usize || out_keep_cap < face_count {
        return 0;
    }
    if !ranges_disjoint(out_keep, out_keep_cap, v0, face_count)
        || !ranges_disjoint(out_keep, out_keep_cap, v1, face_count)
        || !ranges_disjoint(out_keep, out_keep_cap, v2, face_count)
    {
        return 0;
    }
    let (Some(a0), Some(a1), Some(a2), Some(keep)) = (
        unsafe { slice_from_raw(v0, face_count) },
        unsafe { slice_from_raw(v1, face_count) },
        unsafe { slice_from_raw(v2, face_count) },
        unsafe { slice_from_raw_mut(out_keep, out_keep_cap) },
    ) else {
        return 0;
    };
    let n = mdl_purge_degenerate_faces(a0, a1, a2, keep);
    unsafe { *out_kept = n };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_aa_mdl_skin_bone_slot_index(
    vert_idx: i32,
    slot: i32,
    bone_indices_len: usize,
    out_idx: *mut usize,
) -> u8 {
    if !mut_ptr_ok(out_idx) {
        return 0;
    }
    match mdl_skin_bone_slot_index(vert_idx, slot, bone_indices_len) {
        Some(idx) => {
            unsafe { *out_idx = idx };
            1
        }
        None => {
            unsafe { *out_idx = 0 };
            0
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_aa_mdl_normalize_vec3(
    x: f32,
    y: f32,
    z: f32,
    out_xyz: *mut f32,
) -> u8 {
    let Some(out) = (unsafe { slice_from_raw_mut(out_xyz, 3) }) else {
        return 0;
    };
    let v = mdl_normalize_vec3([x, y, z]);
    out[0] = v[0];
    out[1] = v[1];
    out[2] = v[2];
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_aa_mdl_derive_aabb_plane(
    c0_min: *const f32,
    c0_max: *const f32,
    c1_min: *const f32,
    c1_max: *const f32,
) -> i32 {
    let (Some(a0), Some(a1), Some(b0), Some(b1)) = (
        unsafe { slice_from_raw(c0_min, 3) },
        unsafe { slice_from_raw(c0_max, 3) },
        unsafe { slice_from_raw(c1_min, 3) },
        unsafe { slice_from_raw(c1_max, 3) },
    ) else {
        return 0x20;
    };
    mdl_derive_aabb_plane(
        [a0[0], a0[1], a0[2]],
        [a1[0], a1[1], a1[2]],
        [b0[0], b0[1], b0[2]],
        [b1[0], b1[1], b1[2]],
    )
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_aa_mdl_axis_angle_to_quat(
    x: f32,
    y: f32,
    z: f32,
    angle: f32,
    out_xyzw: *mut f32,
) -> u8 {
    let Some(out) = (unsafe { slice_from_raw_mut(out_xyzw, 4) }) else {
        return 0;
    };
    let q = mdl_axis_angle_to_quat(x, y, z, angle);
    out[0] = q[0];
    out[1] = q[1];
    out[2] = q[2];
    out[3] = q[3];
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_aa_mdl_pack_color_rgb(r: f32, g: f32, b: f32) -> u32 {
    mdl_pack_color_rgb([r, g, b])
}

// ===========================================================================
// 3. NwSyncReader (`cxrs_p17_aa_nwsync_*`)
// ===========================================================================

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_aa_nwsync_is_valid_sha1_hex(ptr: *const u8, len: usize) -> u8 {
    let Some(s) = (unsafe { slice_from_raw(ptr, len) }) else {
        return 0;
    };
    u8::from(nwsync_is_valid_sha1_hex(s))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_aa_nwsync_sha1_prefix_u64(
    ptr: *const u8,
    len: usize,
    out_key: *mut u64,
) -> u8 {
    if !mut_ptr_ok(out_key) {
        return 0;
    }
    let Some(s) = (unsafe { slice_from_raw(ptr, len) }) else {
        return 0;
    };
    match nwsync_sha1_prefix_u64(s) {
        Some(k) => {
            unsafe { *out_key = k };
            1
        }
        None => {
            unsafe { *out_key = 0 };
            0
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_aa_nwsync_parse_pack_key(
    ptr: *const u8,
    len: usize,
    out: *mut NwSyncPackKey,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    let Some(s) = (unsafe { slice_from_raw(ptr, len) }) else {
        return 0;
    };
    let key = nwsync_parse_pack_key(s);
    unsafe { *out = key };
    key.ok
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_aa_nwsync_normalize_resref(
    src: *const u8,
    src_len: usize,
    dst: *mut u8,
    dst_cap: usize,
) -> usize {
    if dst_cap < 16 || !ranges_disjoint(dst, dst_cap, src, src_len) {
        return 0;
    }
    let (Some(s), Some(d)) = (
        unsafe { slice_from_raw(src, src_len) },
        unsafe { slice_from_raw_mut(dst, dst_cap) },
    ) else {
        return 0;
    };
    nwsync_normalize_resref(s, d)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_aa_nwsync_classify_sqlite_path(
    ptr: *const u8,
    len: usize,
) -> u8 {
    let Some(s) = (unsafe { slice_from_raw(ptr, len) }) else {
        return 0;
    };
    nwsync_classify_sqlite_path(s)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_aa_nwsync_is_safe_rel_path(ptr: *const u8, len: usize) -> u8 {
    let Some(s) = (unsafe { slice_from_raw(ptr, len) }) else {
        return 0;
    };
    u8::from(nwsync_is_safe_rel_path(s))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_aa_nwsync_is_packable_restype(restype: u16, background: u8) -> u8 {
    u8::from(nwsync_is_packable_restype(restype, background != 0))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_aa_nwsync_should_enqueue_pack(
    restype: u16,
    blob_len: i32,
    max_record_bytes: i32,
    background: u8,
) -> u8 {
    u8::from(nwsync_should_enqueue_pack(
        restype,
        blob_len,
        max_record_bytes,
        background != 0,
    ))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_aa_nwsync_validate_nsyc_header(
    ptr: *const u8,
    len: usize,
    out: *mut NsycFrameInfo,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    let Some(s) = (unsafe { slice_from_raw(ptr, len) }) else {
        return 0;
    };
    let info = nwsync_validate_nsyc_header(s);
    unsafe { *out = info };
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_aa_nwsync_effective_bg_cap(override_cap: i32, hold: u8) -> i32 {
    nwsync_effective_bg_cap(override_cap, hold != 0)
}

/// A database header's page size and usable bytes per page; 0 when the bytes are not a SQLite 3 header.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_aa_sqlite_page_layout(
    header: *const u8,
    len: usize,
    out_page_size: *mut u32,
    out_usable: *mut u32,
) -> u8 {
    if !mut_ptr_ok(out_page_size) || !mut_ptr_ok(out_usable) {
        return 0;
    }
    let Some((page, usable)) =
        (unsafe { slice_from_raw(header, len) }).and_then(sqlite_page_layout)
    else {
        return 0;
    };
    unsafe {
        *out_page_size = page;
        *out_usable = usable;
    }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_aa_sqlite_rowid_step(
    page: *const u8,
    len: usize,
    page_no: u32,
    usable: u32,
    rowid: i64,
    out: *mut SqlitePageStep,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    let Some(b) = (unsafe { slice_from_raw(page, len) }) else {
        return 0;
    };
    let step = sqlite_rowid_step(b, page_no, usable, rowid);
    unsafe { *out = step };
    1
}

/// Returns how many pages of `buf` run on in file order and writes the page after them.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_aa_sqlite_overflow_run(
    buf: *const u8,
    len: usize,
    page_size: u32,
    first: u32,
    out_next: *mut u32,
) -> u32 {
    if !mut_ptr_ok(out_next) {
        return 0;
    }
    let Some(b) = (unsafe { slice_from_raw(buf, len) }) else {
        return 0;
    };
    let (count, next) = sqlite_overflow_run(b, page_size, first);
    unsafe { *out_next = next };
    count
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_aa_nwsync_is_sqlite_busy(rc: i32) -> u8 {
    u8::from(nwsync_is_sqlite_busy(rc))
}

// ===========================================================================
// 4. MaterialExtraSlots (`cxrs_p17_aa_mtr_*`)
// ===========================================================================

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_aa_mtr_parse_extra_texture_line(
    ptr: *const u8,
    len: usize,
    out: *mut MtrExtraSlotParse,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    let Some(s) = (unsafe { slice_from_raw(ptr, len) }) else {
        return 0;
    };
    unsafe { *out = mtr_parse_extra_texture_line(s) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_aa_mtr_parse_cx_parameter_line(
    ptr: *const u8,
    len: usize,
    out: *mut MtrParamParse,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    let Some(s) = (unsafe { slice_from_raw(ptr, len) }) else {
        return 0;
    };
    unsafe { *out = mtr_parse_cx_parameter_line(s) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_aa_mtr_slot_mask_add(
    mask: u64,
    slot_num: u32,
    out_mask: *mut u64,
) -> u8 {
    if !mut_ptr_ok(out_mask) {
        return 0;
    }
    match mtr_slot_mask_add(mask, slot_num) {
        Some(next) => {
            unsafe { *out_mask = next };
            1
        }
        None => {
            unsafe { *out_mask = mask };
            0
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_aa_mtr_slot_mask_valid(mask: u64) -> u8 {
    u8::from(mtr_slot_mask_valid(mask))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_aa_mtr_note(
    shared: usize,
    line_ptr: *const u8,
    line_len: usize,
) -> u8 {
    let Some(s) = (unsafe { slice_from_raw(line_ptr, line_len) }) else {
        return 0;
    };
    u8::from(host_aa::mtr_note_line(shared, s))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_aa_mtr_texture(shared: usize, slot_num: i32) -> usize {
    host_aa::mtr_texture(shared, slot_num)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_aa_mtr_name(
    shared: usize,
    slot_num: i32,
    out_buf: *mut u8,
    out_cap: usize,
) -> usize {
    let Some(buf) = (unsafe { slice_from_raw_mut(out_buf, out_cap) }) else {
        return 0;
    };
    host_aa::mtr_name(shared, slot_num, buf)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_aa_mtr_take_names(
    shared: usize,
    out_buf: *mut u8,
    out_cap: usize,
) -> u8 {
    let need = (MTR_EXTRA_COUNT as usize) * MTR_NAME_BUF;
    if out_cap < need {
        return 0;
    }
    let Some(dst) = (unsafe { slice_from_raw_mut(out_buf, need) }) else {
        return 0;
    };
    let mut names = [[0u8; MTR_NAME_BUF]; MTR_EXTRA_COUNT as usize];
    if !host_aa::mtr_take_names_for_load(shared, &mut names) {
        return 0;
    }
    for s in 0..(MTR_EXTRA_COUNT as usize) {
        let off = s * MTR_NAME_BUF;
        dst[off..off + MTR_NAME_BUF].copy_from_slice(&names[s]);
    }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_aa_mtr_store_tex(
    shared: usize,
    slot_idx: usize,
    tex: usize,
    out_old: *mut usize,
) -> u8 {
    if !mut_ptr_ok(out_old) {
        return 0;
    }
    match host_aa::mtr_store_loaded_texture(shared, slot_idx, tex) {
        Some(old) => {
            unsafe { *out_old = old };
            1
        }
        None => {
            unsafe { *out_old = 0 };
            0
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_aa_mtr_forget(
    shared: usize,
    out_tex4: *mut usize,
    out_len: usize,
) -> u8 {
    let need = MTR_EXTRA_COUNT as usize;
    if out_len < need {
        return 0;
    }
    let Some(dst) = (unsafe { slice_from_raw_mut(out_tex4, need) }) else {
        return 0;
    };
    match host_aa::mtr_forget(shared) {
        Some(tex) => {
            dst.copy_from_slice(&tex);
            1
        }
        None => 0,
    }
}

// ===========================================================================
// 5. RasterReader, ModelLoad.Objects & ModelLoad.Tiles (`cxrs_p17_aa_*`)
// ===========================================================================

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_aa_raster_tga_post_classify(
    w: i32,
    h: i32,
    px: i32,
    id_len: u8,
    file_len: usize,
) -> u8 {
    raster_tga_post_classify(w, h, px, id_len, file_len)
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn cxrs_p17_aa_raster_tga_fields_agree(
    header_eq: u8,
    cmap_off: i64,
    expected_cmap_off: i32,
    parsed: i32,
    img_type: i32,
    tga_size: i32,
    tga_src_size: i32,
    tga_compressed: i32,
    tga_owned: i32,
    tga_color_mapped: i32,
    px_off: i64,
    file_len: i32,
    t_bytes: i32,
    t_offset: i32,
) -> u8 {
    u8::from(raster_tga_fields_agree(
        header_eq != 0,
        cmap_off,
        expected_cmap_off,
        parsed,
        img_type,
        tga_size,
        tga_src_size,
        tga_compressed,
        tga_owned,
        tga_color_mapped,
        px_off,
        file_len,
        t_bytes,
        t_offset,
    ))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_aa_raster_prepare_tga_eligible(
    verdict: u8,
    beyond: u8,
    own: u8,
    px: i32,
    w: i32,
    h: i32,
) -> u8 {
    raster_prepare_tga_eligible(verdict, beyond != 0, own != 0, px, w, h)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_aa_raster_validate_plt_inputs(
    w: i32,
    h: i32,
    palette_height: i32,
    rows: *const i32,
    rows_len: usize,
    layers: i32,
    out: *mut RasterPltCheck,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    let Some(r) = (unsafe { slice_from_raw(rows, rows_len) }) else {
        return 0;
    };
    unsafe { *out = raster_validate_plt_inputs(w, h, palette_height, r, layers) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_aa_raster_first_diff(
    a: *const u8,
    a_len: usize,
    b: *const u8,
    b_len: usize,
) -> usize {
    let (Some(sa), Some(sb)) = (
        unsafe { slice_from_raw(a, a_len) },
        unsafe { slice_from_raw(b, b_len) },
    ) else {
        return 0;
    };
    raster_first_diff(sa, sb)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_aa_obj_shape_match(
    buf: *const u8,
    len: usize,
    cursor: u32,
    appearance: u16,
    stride: i32,
    app_at: i32,
    out: *mut ObjShapeResult,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    let Some(b) = (unsafe { slice_from_raw(buf, len) }) else {
        return 0;
    };
    unsafe { *out = obj_shape_match(b, cursor, appearance, stride, app_at) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_aa_obj_record_appearance(
    buf: *const u8,
    len: usize,
    rec0: u32,
    k: u32,
    stride: i32,
    app_at: i32,
    out_app: *mut u16,
) -> u8 {
    if !mut_ptr_ok(out_app) {
        return 0;
    }
    let Some(b) = (unsafe { slice_from_raw(buf, len) }) else {
        return 0;
    };
    match obj_record_appearance(b, rec0, k, stride, app_at) {
        Some(v) => {
            unsafe { *out_app = v };
            1
        }
        None => {
            unsafe { *out_app = 0 };
            0
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_aa_obj_track_step(
    st: *mut ObjBlockState,
    buf: *const u8,
    len: usize,
    appearance: u16,
) -> u8 {
    if !mut_ptr_ok(st) {
        return 0;
    }
    let Some(b) = (unsafe { slice_from_raw(buf, len) }) else {
        return 0;
    };
    obj_track_step(unsafe { &mut *st }, b, appearance)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_aa_obj_stand_down(st: *mut ObjBlockState) -> u8 {
    if !mut_ptr_ok(st) {
        return 0;
    }
    u8::from(obj_stand_down(unsafe { &mut *st }))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_aa_tiles_grid_count(
    width: i32,
    height: i32,
    out_count: *mut usize,
) -> u8 {
    if !mut_ptr_ok(out_count) {
        return 0;
    }
    match tiles_grid_count(width, height) {
        Some(n) => {
            unsafe { *out_count = n };
            1
        }
        None => {
            unsafe { *out_count = 0 };
            0
        }
    }
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_p17_aa_tiles_walk(
    buf: *const u8,
    len: usize,
    cursor: u32,
    first_id: i32,
    typed: u8,
    count: i32,
    tile_count: i32,
    out_ids: *mut i32,
    out_ids_len: usize,
    out: *mut TileWalkOutcome,
) -> u8 {
    if !mut_ptr_ok(out) || !ranges_disjoint(out_ids, out_ids_len, buf, len) {
        return 0;
    }
    let (Some(b), Some(ids)) = (
        unsafe { slice_from_raw(buf, len) },
        unsafe { slice_from_raw_mut(out_ids, out_ids_len) },
    ) else {
        return 0;
    };
    unsafe { *out = tiles_walk(b, cursor, first_id, typed != 0, count, tile_count, ids) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_aa_tile_track_step(
    st: *mut TileBlockState,
    ids: *const i32,
    ids_len: usize,
    id: i32,
) -> u8 {
    if !mut_ptr_ok(st) {
        return 0;
    }
    let Some(id_slice) = (unsafe { slice_from_raw(ids, ids_len) }) else {
        return 0;
    };
    tile_track_step(unsafe { &mut *st }, id_slice, id)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_aa_tile_stand_down(st: *mut TileBlockState) -> u8 {
    if !mut_ptr_ok(st) {
        return 0;
    }
    u8::from(tile_stand_down(unsafe { &mut *st }))
}

// ===========================================================================
// Miri-Safe FFI & Alignment-Guard Tests
// ===========================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::MisalignedBuf;
    use cx_core::alloy::assets::{
        MTR_ENV_SLOT, NSYC_ERR_OK, NSYC_MAGIC, NSYC_PROVIDER_ZSTD, NSYC_VERSION, NWSYNC_DB_META,
        OBJ_PLAIN_APP_AT, OBJ_PLAIN_STRIDE, TRACK_COMPLETE, TRACK_CONTINUE,
    };

    #[test]
    fn null_and_misaligned_out_pointers_rejected_under_miri() {
        let mut mis = MisalignedBuf::<128>::zeroed();
        let sample = b"hello 123";

        unsafe {
            assert_eq!(cxrs_p17_aa_mdl_next_line(sample.as_ptr(), sample.len(), 0, core::ptr::null_mut()), 0);
            assert_eq!(cxrs_p17_aa_mdl_next_line(sample.as_ptr(), sample.len(), 0, mis.mut_ptr::<MdlLineSpan>()), 0);
            assert_eq!(cxrs_p17_aa_mdl_scan_word(sample.as_ptr(), sample.len(), 0, mis.mut_ptr::<MdlWordSpan>()), 0);
            assert_eq!(cxrs_p17_aa_mdl_word_at(sample.as_ptr(), sample.len(), 0, mis.mut_ptr::<MdlWordSpan>()), 0);
            assert_eq!(cxrs_p17_aa_mdl_scan_int(sample.as_ptr(), sample.len(), 0, 5, mis.mut_ptr::<MdlIntScan>()), 0);
            assert_eq!(cxrs_p17_aa_mdl_cap_elements(10, 100, 4, 0, mis.mut_ptr::<MdlCapResult>()), 0);
            assert_eq!(cxrs_p17_aa_mdl_blob_slice_fits(0, 100, 4, 4, mis.mut_ptr::<usize>()), 0);
            assert_eq!(cxrs_p17_aa_mdl_break_parent_cycles(mis.mut_ptr::<i32>(), 4), 0);
            assert_eq!(cxrs_p17_aa_mdl_skin_bone_slot_index(0, 0, 16, mis.mut_ptr::<usize>()), 0);
            assert_eq!(cxrs_p17_aa_mdl_normalize_vec3(1.0, 0.0, 0.0, mis.mut_ptr::<f32>()), 0);
            assert_eq!(cxrs_p17_aa_mdl_axis_angle_to_quat(0.0, 0.0, 1.0, 0.0, mis.mut_ptr::<f32>()), 0);

            assert_eq!(cxrs_p17_aa_nwsync_sha1_prefix_u64(sample.as_ptr(), sample.len(), mis.mut_ptr::<u64>()), 0);
            assert_eq!(cxrs_p17_aa_nwsync_parse_pack_key(sample.as_ptr(), sample.len(), mis.mut_ptr::<NwSyncPackKey>()), 0);
            assert_eq!(cxrs_p17_aa_nwsync_validate_nsyc_header(sample.as_ptr(), sample.len(), mis.mut_ptr::<NsycFrameInfo>()), 0);

            let mut page = 0u32;
            assert_eq!(cxrs_p17_aa_sqlite_page_layout(sample.as_ptr(), sample.len(), mis.mut_ptr::<u32>(), &mut page), 0);
            assert_eq!(cxrs_p17_aa_sqlite_rowid_step(sample.as_ptr(), sample.len(), 2, 4096, 1, mis.mut_ptr::<SqlitePageStep>()), 0);
            assert_eq!(cxrs_p17_aa_sqlite_overflow_run(sample.as_ptr(), sample.len(), 4096, 2, mis.mut_ptr::<u32>()), 0);

            assert_eq!(cxrs_p17_aa_mtr_parse_extra_texture_line(sample.as_ptr(), sample.len(), mis.mut_ptr::<MtrExtraSlotParse>()), 0);
            assert_eq!(cxrs_p17_aa_mtr_parse_cx_parameter_line(sample.as_ptr(), sample.len(), mis.mut_ptr::<MtrParamParse>()), 0);
            assert_eq!(cxrs_p17_aa_mtr_slot_mask_add(0, 11, mis.mut_ptr::<u64>()), 0);
            assert_eq!(cxrs_p17_aa_mtr_store_tex(0x1000, 0, 0x2000, mis.mut_ptr::<usize>()), 0);
            assert_eq!(cxrs_p17_aa_mtr_forget(0x1000, mis.mut_ptr::<usize>(), 4), 0);

            assert_eq!(cxrs_p17_aa_raster_validate_plt_inputs(4, 4, 4, core::ptr::null(), 1, 1, mis.mut_ptr::<RasterPltCheck>()), 0);
            assert_eq!(cxrs_p17_aa_obj_shape_match(sample.as_ptr(), sample.len(), 0, 0, 30, 4, mis.mut_ptr::<ObjShapeResult>()), 0);
            assert_eq!(cxrs_p17_aa_obj_record_appearance(sample.as_ptr(), sample.len(), 0, 0, 30, 4, mis.mut_ptr::<u16>()), 0);
            assert_eq!(cxrs_p17_aa_obj_track_step(mis.mut_ptr::<ObjBlockState>(), sample.as_ptr(), sample.len(), 0), 0);
            assert_eq!(cxrs_p17_aa_obj_stand_down(mis.mut_ptr::<ObjBlockState>()), 0);
            assert_eq!(cxrs_p17_aa_tiles_grid_count(4, 4, mis.mut_ptr::<usize>()), 0);
            assert_eq!(cxrs_p17_aa_tiles_walk(sample.as_ptr(), sample.len(), 0, 0, 0, 1, 10, core::ptr::null_mut(), 0, mis.mut_ptr::<TileWalkOutcome>()), 0);
            assert_eq!(cxrs_p17_aa_tile_track_step(mis.mut_ptr::<TileBlockState>(), core::ptr::null(), 0, 0), 0);
            assert_eq!(cxrs_p17_aa_tile_stand_down(mis.mut_ptr::<TileBlockState>()), 0);

            // Null + nonzero length or overflowing slice length rejected safely.
            let mut line = MdlLineSpan::default();
            assert_eq!(cxrs_p17_aa_mdl_next_line(core::ptr::null(), 10, 0, &mut line), 0);
            assert_eq!(cxrs_p17_aa_mdl_next_line(sample.as_ptr(), usize::MAX, 0, &mut line), 0);
            // Null + zero length accepted as empty slice.
            assert_eq!(cxrs_p17_aa_mdl_next_line(core::ptr::null(), 0, 0, &mut line), 1);
            assert_eq!(line.dropped, 1);
        }
    }

    #[test]
    fn roundtrip_ffi_across_all_subsystems_under_miri() {
        unsafe {
            // 1. MdlTokens + MdlAscii + MdlPost
            let mut iscan = MdlIntScan::default();
            let num = b"  -42abc";
            assert_eq!(cxrs_p17_aa_mdl_scan_int(num.as_ptr(), num.len(), 0, 99, &mut iscan), 1);
            assert_eq!(iscan.matched, 1);
            assert_eq!(iscan.value, -42);

            let mut parents = [-1i32, 2, 1];
            assert!(cxrs_p17_aa_mdl_break_parent_cycles(parents.as_mut_ptr(), parents.len()) >= 1);

            let mut nrm = [0f32; 3];
            assert_eq!(cxrs_p17_aa_mdl_normalize_vec3(0.0, 0.0, 0.0, nrm.as_mut_ptr()), 1);
            assert_eq!(nrm, [1.0, 0.0, 0.0]);

            // 2. NwSync
            let p = b"/tmp/nwsync/nwsyncmeta.sqlite3";
            assert_eq!(cxrs_p17_aa_nwsync_classify_sqlite_path(p.as_ptr(), p.len()), NWSYNC_DB_META);
            let mut blob = [0u8; 28];
            blob[0..4].copy_from_slice(&NSYC_MAGIC.to_le_bytes());
            blob[4..8].copy_from_slice(&NSYC_VERSION.to_le_bytes());
            blob[8..12].copy_from_slice(&NSYC_PROVIDER_ZSTD.to_le_bytes());
            blob[12..16].copy_from_slice(&32u32.to_le_bytes());
            blob[16..20].copy_from_slice(&1u32.to_le_bytes());
            blob[20..24].copy_from_slice(&0u32.to_le_bytes());
            let mut fi = NsycFrameInfo::default();
            assert_eq!(cxrs_p17_aa_nwsync_validate_nsyc_header(blob.as_ptr(), blob.len(), &mut fi), 1);
            assert_eq!(fi.err, NSYC_ERR_OK);
            assert_eq!(fi.plain_size, 32);

            // 3. MaterialExtraSlots live table + mask
            let key = 0x5555usize;
            let line = b"texture11 plc_ao";
            assert_eq!(cxrs_p17_aa_mtr_note(key, line.as_ptr(), line.len()), 1);
            let mut name_buf = [0u8; 32];
            let nlen = cxrs_p17_aa_mtr_name(key, 11, name_buf.as_mut_ptr(), name_buf.len());
            assert_eq!(&name_buf[..nlen], b"plc_ao");
            let mut old_tex = 0usize;
            assert_eq!(cxrs_p17_aa_mtr_store_tex(key, 0, 0x7777, &mut old_tex), 1);
            assert_eq!(old_tex, 0);
            assert_eq!(cxrs_p17_aa_mtr_texture(key, 11), 0x7777);
            let mut evicted = [0usize; 4];
            assert_eq!(cxrs_p17_aa_mtr_forget(key, evicted.as_mut_ptr(), 4), 1);
            assert_eq!(evicted[0], 0x7777);
            let mut mask_out = 0u64;
            assert_eq!(cxrs_p17_aa_mtr_slot_mask_add(0, MTR_ENV_SLOT, &mut mask_out), 0);

            // 4. ModelLoad.Objects + Tiles
            let mut obj_buf = [0u8; 10 + 2 * OBJ_PLAIN_STRIDE as usize];
            obj_buf[8..10].copy_from_slice(&2u16.to_le_bytes());
            obj_buf[10 + OBJ_PLAIN_APP_AT as usize..12 + OBJ_PLAIN_APP_AT as usize]
                .copy_from_slice(&42u16.to_le_bytes());
            obj_buf[10 + OBJ_PLAIN_STRIDE as usize + OBJ_PLAIN_APP_AT as usize
                ..12 + OBJ_PLAIN_STRIDE as usize + OBJ_PLAIN_APP_AT as usize]
                .copy_from_slice(&99u16.to_le_bytes());
            let mut shape = ObjShapeResult::default();
            assert_eq!(
                cxrs_p17_aa_obj_shape_match(
                    obj_buf.as_ptr(),
                    obj_buf.len(),
                    10 + OBJ_PLAIN_STRIDE as u32,
                    42,
                    OBJ_PLAIN_STRIDE,
                    OBJ_PLAIN_APP_AT,
                    &mut shape,
                ),
                1
            );
            assert_eq!(shape.ok, 1);
            let mut st = ObjBlockState {
                rec0: shape.rec0,
                count: shape.count,
                stride: OBJ_PLAIN_STRIDE,
                appearance_at: OBJ_PLAIN_APP_AT,
                seen: 0,
                peeked: 1,
                block_off: 0,
                _pad: [0; 2],
                stood: 0,
            };
            assert_eq!(cxrs_p17_aa_obj_track_step(&mut st, obj_buf.as_ptr(), obj_buf.len(), 99), TRACK_COMPLETE);
            let mut tst = TileBlockState {
                total: 2,
                seen: 0,
                peeked: 1,
                block_off: 0,
                _pad: [0; 2],
                stood: 0,
            };
            let tids = [10i32, 20];
            assert_eq!(cxrs_p17_aa_tile_track_step(&mut tst, tids.as_ptr(), tids.len(), 20), TRACK_COMPLETE);
            let mut tst2 = TileBlockState {
                total: 3,
                seen: 0,
                peeked: 1,
                block_off: 0,
                _pad: [0; 2],
                stood: 0,
            };
            let tids3 = [10i32, 20, 30];
            assert_eq!(cxrs_p17_aa_tile_track_step(&mut tst2, tids3.as_ptr(), tids3.len(), 20), TRACK_CONTINUE);
        }
    }

    #[test]
    fn misaligned_secondary_ptrs_aliasing_and_overflow_rejected_under_miri() {
        let mut mis = MisalignedBuf::<128>::zeroed();
        let mis2 = MisalignedBuf::<128>::zeroed();
        let parents = [-1i32, 0, 1];
        let mut keep = [0u8; 3];
        let mut clear = [0u8; 3];
        let mut remap = [0i32; 3];
        let mut kept = 0usize;
        let is_mesh = [0u8, 1, 1];
        let trans = [0i32, 1, 2];
        let mut kids = [2i32, 1, 0];
        let v0 = [0i32, 1];
        let v1 = [1i32, 1];
        let v2 = [2i32, 2];
        let mut at = [0i32; 4];
        let mut list = [0i32; 6];
        let mut total = 0usize;
        let mut keep_f = [0i32; 2];
        let f3 = [0.0f32, 0.0, 0.0];
        let mut plt = RasterPltCheck::default();
        let mut walk_out = TileWalkOutcome::default();
        let mut tst = TileBlockState::default();
        let mut tids = [0i32; 2];

        unsafe {
            // Misaligned secondary pointers on the 9 previously uncovered exports.
            assert_eq!(cxrs_p17_aa_mdl_prune_to_anim_root(mis.ptr::<i32>(), 3, 1, keep.as_mut_ptr(), clear.as_mut_ptr(), remap.as_mut_ptr(), &mut kept), 0);
            assert_eq!(cxrs_p17_aa_mdl_prune_to_anim_root(parents.as_ptr(), 3, 1, keep.as_mut_ptr(), clear.as_mut_ptr(), mis.mut_ptr::<i32>(), &mut kept), 0);
            assert_eq!(cxrs_p17_aa_mdl_prune_to_anim_root(parents.as_ptr(), 3, 1, keep.as_mut_ptr(), keep.as_mut_ptr(), remap.as_mut_ptr(), &mut kept), 0);
            assert_eq!(cxrs_p17_aa_mdl_prune_to_anim_root(parents.as_ptr(), 3, 1, keep.as_mut_ptr(), clear.as_mut_ptr(), remap.as_mut_ptr(), &mut kept), 1);

            assert_eq!(cxrs_p17_aa_mdl_reorder_children(mis.mut_ptr::<i32>(), 3, is_mesh.as_ptr(), trans.as_ptr(), 3), 0);
            assert_eq!(cxrs_p17_aa_mdl_reorder_children(kids.as_mut_ptr(), 3, is_mesh.as_ptr(), mis.ptr::<i32>(), 3), 0);
            assert_eq!(cxrs_p17_aa_mdl_reorder_children(kids.as_mut_ptr(), 3, is_mesh.as_ptr(), kids.as_ptr(), 3), 0);
            assert_eq!(cxrs_p17_aa_mdl_reorder_children(kids.as_mut_ptr(), 3, is_mesh.as_ptr(), trans.as_ptr(), 3), 1);

            assert_eq!(cxrs_p17_aa_mdl_build_touch_counts(mis.ptr::<i32>(), v1.as_ptr(), v2.as_ptr(), 2, 3, at.as_mut_ptr(), 4, &mut total), 0);
            assert_eq!(cxrs_p17_aa_mdl_build_touch_counts(v0.as_ptr(), v1.as_ptr(), v2.as_ptr(), 2, 3, mis.mut_ptr::<i32>(), 4, &mut total), 0);
            assert_eq!(cxrs_p17_aa_mdl_build_touch_counts(at.as_ptr(), v1.as_ptr(), v2.as_ptr(), 2, 3, at.as_mut_ptr(), 4, &mut total), 0);
            assert_eq!(cxrs_p17_aa_mdl_build_touch_counts(v0.as_ptr(), v1.as_ptr(), v2.as_ptr(), 2, 3, at.as_mut_ptr(), 4, &mut total), 1);

            assert_eq!(cxrs_p17_aa_mdl_build_touch_fill(v0.as_ptr(), v1.as_ptr(), v2.as_ptr(), 2, 3, mis.ptr::<i32>(), 4, list.as_mut_ptr(), total), 0);
            assert_eq!(cxrs_p17_aa_mdl_build_touch_fill(v0.as_ptr(), v1.as_ptr(), v2.as_ptr(), 2, 3, at.as_ptr(), 4, mis.mut_ptr::<i32>(), total), 0);
            assert_eq!(cxrs_p17_aa_mdl_build_touch_fill(v0.as_ptr(), v1.as_ptr(), v2.as_ptr(), 2, 3, list.as_ptr(), 4, list.as_mut_ptr(), total), 0);
            assert_eq!(cxrs_p17_aa_mdl_build_touch_fill(v0.as_ptr(), v1.as_ptr(), v2.as_ptr(), 2, 3, at.as_ptr(), 4, list.as_mut_ptr(), total), 1);

            assert_eq!(cxrs_p17_aa_mdl_purge_degenerate_faces(mis.ptr::<i32>(), v1.as_ptr(), v2.as_ptr(), 2, keep_f.as_mut_ptr(), 2, &mut kept), 0);
            assert_eq!(cxrs_p17_aa_mdl_purge_degenerate_faces(v0.as_ptr(), v1.as_ptr(), v2.as_ptr(), 2, mis.mut_ptr::<i32>(), 2, &mut kept), 0);
            assert_eq!(cxrs_p17_aa_mdl_purge_degenerate_faces(keep_f.as_ptr(), v1.as_ptr(), v2.as_ptr(), 2, keep_f.as_mut_ptr(), 2, &mut kept), 0);
            assert_eq!(cxrs_p17_aa_mdl_purge_degenerate_faces(v0.as_ptr(), v1.as_ptr(), v2.as_ptr(), 2, keep_f.as_mut_ptr(), 2, &mut kept), 1);
            assert_eq!(kept, 1);

            // Derive AABB plane misaligned & null fallback (0x20).
            assert_eq!(cxrs_p17_aa_mdl_derive_aabb_plane(mis.ptr::<f32>(), f3.as_ptr(), f3.as_ptr(), f3.as_ptr()), 0x20);
            assert_eq!(cxrs_p17_aa_mdl_derive_aabb_plane(f3.as_ptr(), f3.as_ptr(), f3.as_ptr(), mis2.ptr::<f32>()), 0x20);

            // Raster PLT misaligned rows_ptr.
            assert_eq!(cxrs_p17_aa_raster_validate_plt_inputs(8, 8, 4, mis.ptr::<i32>(), 1, 1, &mut plt), 0);

            // NwSync resref aliasing rejection.
            let mut rr = [b'A'; 16];
            assert_eq!(cxrs_p17_aa_nwsync_normalize_resref(rr.as_ptr(), 8, rr.as_mut_ptr(), 16), 0);

            // Tiles walk misaligned out_ids & aliasing buf/out_ids.
            assert_eq!(cxrs_p17_aa_tiles_walk(b"0123456789abcdef".as_ptr(), 16, 12, 0, 0, 1, 10, mis.mut_ptr::<i32>(), 1, &mut walk_out), 0);
            assert_eq!(cxrs_p17_aa_tiles_walk(tids.as_ptr() as *const u8, 8, 0, 0, 0, 1, 10, tids.as_mut_ptr(), 2, &mut walk_out), 0);

            // Tile track step misaligned ids_ptr.
            assert_eq!(cxrs_p17_aa_tile_track_step(&mut tst, mis.ptr::<i32>(), 2, 10), 0);

            // Overflowing lengths rejected safely.
            assert_eq!(cxrs_p17_aa_mdl_break_parent_cycles(parents.as_ptr() as *mut i32, usize::MAX), 0);
            assert_eq!(cxrs_p17_aa_mdl_reorder_children(kids.as_mut_ptr(), usize::MAX, is_mesh.as_ptr(), trans.as_ptr(), 3), 0);
        }
    }
}
