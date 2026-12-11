//! Phase 15 Slice 2 FFI exports: UI typography, font registry/catalog/content,
//! glyph atlas packing/metrics/mips/interleaving, TextStyle scaling/halos,
//! TextRig resref/replay validation, and UiText measurement/shaping/caret helpers.

use core::mem::size_of;

use cx_core::ui_fonts_core::{
    ATLAS_MAX_GLYPH_DIM, ATLAS_MAX_SIDE, ColorTokenMatch, CoverageSubrect, EllipsisPlan,
    FaceKeyParsed, FcMatchParsed, NameRecordSpan, PackPlanResult, RESREF_MAX_LEN, ScissorRect,
    SfntMetrics, WrapBreak, advance_atlas_epoch, atlas_dirty_band_union, atlas_total_bytes,
    build_mip_level, clamp_coverage_subrect, clamp_font_ladder_px, clamp_outline_level,
    clamp_weight, classify_face_key, color_pen_apply, color_token_at_utf16, content_edge_key,
    effective_weight_and_style, ellipsis_prefix_len, face_px_scaled, fill_c_resref,
    fill_halo_offsets, glyph_dense_slot, glyph_rect_in_sheet, glyph_sparse_lookup, glyph_uv_rect,
    halo_radius_px, index_at_utf16, interleave_rg8_rows, is_family_selectable,
    lookup_glyph_advance, measure_colored_utf16, measure_typed_utf16, nearest_weight,
    needs_synthetic_slant, next_wrap_break, normalize_style, normalize_width_class,
    pack_boxes_grow, parse_face_key_parts, parse_fc_match_bytes, pick_builtin_face,
    pick_catalog_face, prefer_medium_portrait, replay_cmd_valid, replay_scissor_rect,
    resolve_content_precedence, scroll_to_caret_utf16, sdf_budget_step, set_font_clamp_and_check,
    sfnt_find_name_record, sfnt_parse_os2_fvar, snap_coord_f32, solid_block_uv,
    source_accepted_in_content, style_follows_ui, tail_from_utf16, utf16_prev_boundary,
    utf16_snap_boundary,
};

use crate::{bytes_from_raw, bytes_from_raw_mut};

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
unsafe fn slice_from_raw_aligned<'a, T>(ptr: *const T, len: usize) -> Option<&'a [T]> {
    if len == 0 {
        return Some(&[]);
    }
    if ptr.is_null() || !ptr.is_aligned() || len > (isize::MAX as usize) / size_of::<T>() {
        return None;
    }
    Some(unsafe { core::slice::from_raw_parts(ptr, len) })
}

#[inline]
unsafe fn slice_from_raw_aligned_mut<'a, T>(ptr: *mut T, len: usize) -> Option<&'a mut [T]> {
    if len == 0 {
        return Some(&mut []);
    }
    if ptr.is_null() || !ptr.is_aligned() || len > (isize::MAX as usize) / size_of::<T>() {
        return None;
    }
    Some(unsafe { core::slice::from_raw_parts_mut(ptr, len) })
}

#[inline]
unsafe fn write_out<T>(out: *mut T, val: T) -> u8 {
    if out.is_null() || !out.is_aligned() {
        return 0;
    }
    unsafe { *out = val };
    1
}

// ---------------------------------------------------------------------------
// 1. Font Registry / Catalog / Content
// ---------------------------------------------------------------------------

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_uifonts_clamp_weight(weight: i32, lo: i32, hi: i32) -> i32 {
    if lo > hi {
        return lo;
    }
    clamp_weight(weight, lo, hi)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_uifonts_normalize_style(style: i32) -> i32 {
    normalize_style(style)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_uifonts_normalize_width_class(width: i32) -> i32 {
    normalize_width_class(width)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_uifonts_effective_weight_style(
    ui_w: i32,
    ui_s: i32,
    elem_w: i32,
    elem_s: i32,
    out_w: *mut i32,
    out_s: *mut i32,
) -> u8 {
    if out_w.is_null() || !out_w.is_aligned() || out_s.is_null() || !out_s.is_aligned() {
        return 0;
    }
    let (w, s) = effective_weight_and_style(ui_w, ui_s, elem_w, elem_s);
    unsafe {
        *out_w = w;
        *out_s = s;
    }
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_uifonts_needs_synthetic_slant(run_slant: u8, face_is_italic: u8) -> u8 {
    u8::from(needs_synthetic_slant(run_slant != 0, face_is_italic != 0))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_uifonts_classify_face_key(
    is_default: u8,
    builtin_default: u8,
    is_declared_or_entry: u8,
    in_catalog: u8,
) -> u8 {
    classify_face_key(
        is_default != 0,
        builtin_default != 0,
        is_declared_or_entry != 0,
        in_catalog != 0,
    )
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_uifonts_is_family_selectable(
    is_default: u8,
    builtin_default: u8,
    is_declared_or_entry: u8,
    in_catalog: u8,
) -> u8 {
    u8::from(is_family_selectable(
        is_default != 0,
        builtin_default != 0,
        is_declared_or_entry != 0,
        in_catalog != 0,
    ))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_uifonts_resolve_content_precedence(
    has_server: u8,
    has_game: u8,
    has_installed: u8,
) -> u8 {
    resolve_content_precedence(has_server != 0, has_game != 0, has_installed != 0)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_uifonts_source_accepted_in_content(source: u8) -> u8 {
    u8::from(source_accepted_in_content(source))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_uifonts_nearest_weight(
    have: *const i32,
    count: i32,
    want: i32,
) -> i32 {
    if count <= 0 {
        return want;
    }
    let Some(slice) = (unsafe { slice_from_raw_aligned(have, count as usize) }) else {
        return want;
    };
    nearest_weight(slice, want)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_uifonts_pick_builtin_face(weight: i32, italic: u8) -> u8 {
    pick_builtin_face(weight, italic != 0)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_uifonts_pick_catalog_face(
    weights: *const i32,
    italics: *const u8,
    var_mins: *const i32,
    var_maxs: *const i32,
    count: i32,
    want_weight: i32,
    want_italic: u8,
    out_weight: *mut i32,
) -> i32 {
    if !out_weight.is_null() && !out_weight.is_aligned() {
        return -1;
    }
    if count <= 0 {
        if !out_weight.is_null() {
            unsafe { *out_weight = want_weight };
        }
        return -1;
    }
    let n = count as usize;
    let Some(ws) = (unsafe { slice_from_raw_aligned(weights, n) }) else {
        return -1;
    };
    let Some(vmins) = (unsafe { slice_from_raw_aligned(var_mins, n) }) else {
        return -1;
    };
    let Some(vmaxs) = (unsafe { slice_from_raw_aligned(var_maxs, n) }) else {
        return -1;
    };
    if italics.is_null() {
        return -1;
    }
    let its = unsafe { bytes_from_raw(italics, n) };
    let (idx, w) = pick_catalog_face(ws, its, vmins, vmaxs, want_weight, want_italic != 0);
    if !out_weight.is_null() {
        unsafe { *out_weight = w };
    }
    idx
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_uifonts_content_edge_key(content_edge: i64, in_module: u8) -> i64 {
    let clamped = content_edge.clamp(i64::MIN / 2, i64::MAX / 2 - 1);
    content_edge_key(clamped, in_module != 0)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_uifonts_sfnt_parse_os2_fvar(
    os2: *const u8,
    os2_len: usize,
    fvar: *const u8,
    fvar_len: usize,
    out: *mut SfntMetrics,
) -> u8 {
    if out.is_null() || !out.is_aligned() {
        return 0;
    }
    if os2_len > isize::MAX as usize || fvar_len > isize::MAX as usize {
        return 0;
    }
    let os2_slice = unsafe { bytes_from_raw(os2, os2_len) };
    let fvar_slice = unsafe { bytes_from_raw(fvar, fvar_len) };
    unsafe { write_out(out, sfnt_parse_os2_fvar(os2_slice, fvar_slice)) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_uifonts_sfnt_find_name_record(
    name_table: *const u8,
    name_len: usize,
    name_id: u16,
    out: *mut NameRecordSpan,
) -> u8 {
    if out.is_null() || !out.is_aligned() || name_len > isize::MAX as usize {
        return 0;
    }
    let slice = unsafe { bytes_from_raw(name_table, name_len) };
    unsafe { write_out(out, sfnt_find_name_record(slice, name_id)) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_uifonts_parse_fc_match(
    s: *const u8,
    len: usize,
    out: *mut FcMatchParsed,
) -> u8 {
    if out.is_null() || !out.is_aligned() || len > isize::MAX as usize {
        return 0;
    }
    let slice = unsafe { bytes_from_raw(s, len) };
    let res = parse_fc_match_bytes(slice);
    unsafe { *out = res };
    res.ok
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_uifonts_parse_face_key(
    s: *const u8,
    len: usize,
    out: *mut FaceKeyParsed,
) -> u8 {
    if out.is_null() || !out.is_aligned() || len > isize::MAX as usize {
        return 0;
    }
    let slice = unsafe { bytes_from_raw(s, len) };
    let res = parse_face_key_parts(slice);
    unsafe { *out = res };
    res.ok
}

// ---------------------------------------------------------------------------
// 2. Glyph Atlas & AtlasSheet
// ---------------------------------------------------------------------------

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_uifonts_atlas_total_bytes(side: i32) -> i32 {
    if side < 0 || side > ATLAS_MAX_SIDE {
        return 0;
    }
    atlas_total_bytes(side)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_uifonts_glyph_rect_in_sheet(
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    side: i32,
) -> u8 {
    if side < 0 || side > ATLAS_MAX_SIDE {
        return 0;
    }
    u8::from(glyph_rect_in_sheet(x, y, w, h, side))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_uifonts_clamp_coverage_subrect(
    bx0: i32,
    by0: i32,
    bw: i32,
    bh: i32,
    cx0: i32,
    cy0: i32,
    cx1: i32,
    cy1: i32,
    out: *mut CoverageSubrect,
) -> u8 {
    if out.is_null() || !out.is_aligned() {
        return 0;
    }
    if bw < 0
        || bw > ATLAS_MAX_GLYPH_DIM
        || bh < 0
        || bh > ATLAS_MAX_GLYPH_DIM
        || bx0.abs() > 32_768
        || by0.abs() > 32_768
        || cx0.abs() > 32_768
        || cy0.abs() > 32_768
        || cx1.abs() > 32_768
        || cy1.abs() > 32_768
    {
        unsafe { *out = CoverageSubrect::default() };
        return 0;
    }
    unsafe { write_out(out, clamp_coverage_subrect(bx0, by0, bw, bh, cx0, cy0, cx1, cy1)) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_uifonts_pack_boxes_grow(
    ws: *const i32,
    hs: *const i32,
    count: i32,
    start_side: i32,
    out_xs: *mut i32,
    out_ys: *mut i32,
    out_plan: *mut PackPlanResult,
) -> i32 {
    if !out_plan.is_null() && !out_plan.is_aligned() {
        return 0;
    }
    if count < 0 || start_side < 1 || start_side > ATLAS_MAX_SIDE {
        if !out_plan.is_null() {
            unsafe { *out_plan = PackPlanResult::default() };
        }
        return 0;
    }
    let n = count as usize;
    let Some(ws_s) = (unsafe { slice_from_raw_aligned(ws, n) }) else {
        return 0;
    };
    let Some(hs_s) = (unsafe { slice_from_raw_aligned(hs, n) }) else {
        return 0;
    };
    if n > 0 {
        let Some(bytes) = n.checked_mul(size_of::<i32>()) else {
            return 0;
        };
        if out_xs.is_null()
            || !out_xs.is_aligned()
            || out_ys.is_null()
            || !out_ys.is_aligned()
            || ranges_overlap(out_xs.addr(), bytes, out_ys.addr(), bytes)
            || ranges_overlap(out_xs.addr(), bytes, ws.addr(), bytes)
            || ranges_overlap(out_xs.addr(), bytes, hs.addr(), bytes)
            || ranges_overlap(out_ys.addr(), bytes, ws.addr(), bytes)
            || ranges_overlap(out_ys.addr(), bytes, hs.addr(), bytes)
        {
            return 0;
        }
    }
    for &w in ws_s {
        if w < 0 || w > ATLAS_MAX_SIDE + 1 {
            if !out_plan.is_null() {
                unsafe { *out_plan = PackPlanResult::default() };
            }
            return 0;
        }
    }
    for &h in hs_s {
        if h < 0 || h > ATLAS_MAX_SIDE + 1 {
            if !out_plan.is_null() {
                unsafe { *out_plan = PackPlanResult::default() };
            }
            return 0;
        }
    }
    let Some(xs_s) = (unsafe { slice_from_raw_aligned_mut(out_xs, n) }) else {
        return 0;
    };
    let Some(ys_s) = (unsafe { slice_from_raw_aligned_mut(out_ys, n) }) else {
        return 0;
    };
    let res = pack_boxes_grow(ws_s, hs_s, start_side, xs_s, ys_s);
    if !out_plan.is_null() {
        unsafe { *out_plan = res };
    }
    res.side
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_uifonts_atlas_dirty_band_union(
    cur_y0: i32,
    cur_y1: i32,
    add_y0: i32,
    add_y1: i32,
    side: i32,
    out_y0: *mut i32,
    out_y1: *mut i32,
) -> u8 {
    if out_y0.is_null() || !out_y0.is_aligned() || out_y1.is_null() || !out_y1.is_aligned() {
        return 0;
    }
    if side < 0 || side > ATLAS_MAX_SIDE {
        unsafe {
            *out_y0 = cur_y0;
            *out_y1 = cur_y1;
        }
        return 0;
    }
    let (y0, y1) = atlas_dirty_band_union(cur_y0, cur_y1, add_y0, add_y1, side);
    unsafe {
        *out_y0 = y0;
        *out_y1 = y1;
    }
    u8::from(y1 > y0)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_uifonts_advance_atlas_epoch(epoch: i32) -> i32 {
    if epoch < 0 || epoch >= i32::MAX {
        return epoch;
    }
    advance_atlas_epoch(epoch)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_uifonts_sdf_budget_step(
    cur_work: i64,
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
    glyph_points: u32,
    budget: i64,
    out_work: *mut i64,
) -> u8 {
    if out_work.is_null() || !out_work.is_aligned() {
        return 0;
    }
    if cur_work < 0 || budget < 0 || budget > i64::MAX / 2 || cur_work > budget {
        unsafe { *out_work = cur_work };
        return 0;
    }
    let (next_work, ok) = sdf_budget_step(cur_work, x0, y0, x1, y1, glyph_points, budget);
    unsafe { *out_work = next_work };
    u8::from(ok)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_uifonts_build_mip_level(
    src: *const u8,
    src_len: usize,
    src_side: usize,
    dst: *mut u8,
    dst_len: usize,
) -> usize {
    if src_side < 2
        || src_side > ATLAS_MAX_SIDE as usize
        || src_side % 2 != 0
        || src.is_null()
        || dst.is_null()
        || src_len > isize::MAX as usize
        || dst_len > isize::MAX as usize
    {
        return 0;
    }
    let src_need = src_side * src_side;
    let d = src_side / 2;
    let dst_need = d * d;
    if src_len < src_need || dst_len < dst_need {
        return 0;
    }
    if ranges_overlap(src.addr(), src_need, dst.addr(), dst_need) {
        return 0;
    }
    let src_s = unsafe { bytes_from_raw(src, src_need) };
    let dst_s = unsafe { bytes_from_raw_mut(dst, dst_need) };
    build_mip_level(src_s, src_side, dst_s)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_uifonts_interleave_rg8_rows(
    pixels: *const u8,
    pixels_len: usize,
    field: *const u8,
    field_len: usize,
    rg8: *mut u8,
    rg8_len: usize,
    side: usize,
    y0: usize,
    y1: usize,
) -> usize {
    if side == 0 || side > ATLAS_MAX_SIDE as usize {
        return 0;
    }
    let plane_need = side * side;
    let rg_need = plane_need * 2;
    if pixels.is_null()
        || field.is_null()
        || rg8.is_null()
        || pixels_len < plane_need
        || field_len < plane_need
        || rg8_len < rg_need
        || pixels_len > isize::MAX as usize
        || field_len > isize::MAX as usize
        || rg8_len > isize::MAX as usize
    {
        return 0;
    }
    if ranges_overlap(pixels.addr(), plane_need, rg8.addr(), rg_need)
        || ranges_overlap(field.addr(), plane_need, rg8.addr(), rg_need)
    {
        return 0;
    }
    let px_s = unsafe { bytes_from_raw(pixels, plane_need) };
    let fd_s = unsafe { bytes_from_raw(field, plane_need) };
    let rg_s = unsafe { bytes_from_raw_mut(rg8, rg_need) };
    interleave_rg8_rows(px_s, fd_s, rg_s, side, y0, y1)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_uifonts_glyph_dense_slot(cp: i32) -> i32 {
    glyph_dense_slot(cp)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_uifonts_glyph_sparse_lookup(
    cps: *const i32,
    count: i32,
    cp: i32,
) -> i32 {
    if count <= 0 {
        return -1;
    }
    let Some(slice) = (unsafe { slice_from_raw_aligned(cps, count as usize) }) else {
        return -1;
    };
    glyph_sparse_lookup(slice, cp)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_uifonts_glyph_uv_rect(
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    side: i32,
    out_u0: *mut f32,
    out_v0: *mut f32,
    out_u1: *mut f32,
    out_v1: *mut f32,
) -> u8 {
    if out_u0.is_null()
        || !out_u0.is_aligned()
        || out_v0.is_null()
        || !out_v0.is_aligned()
        || out_u1.is_null()
        || !out_u1.is_aligned()
        || out_v1.is_null()
        || !out_v1.is_aligned()
        || side <= 0
    {
        return 0;
    }
    let (u0, v0, u1, v1) = glyph_uv_rect(x, y, w, h, side);
    unsafe {
        *out_u0 = u0;
        *out_v0 = v0;
        *out_u1 = u1;
        *out_v1 = v1;
    }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_uifonts_solid_block_uv(
    sx: i32,
    sy: i32,
    side: i32,
    out_su: *mut f32,
    out_sv: *mut f32,
) -> u8 {
    if out_su.is_null()
        || !out_su.is_aligned()
        || out_sv.is_null()
        || !out_sv.is_aligned()
        || side <= 0
    {
        return 0;
    }
    let (su, sv) = solid_block_uv(sx, sy, side);
    unsafe {
        *out_su = su;
        *out_sv = sv;
    }
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_uifonts_snap_coord(v: f32, snap: u8) -> f32 {
    snap_coord_f32(v, snap != 0)
}

// ---------------------------------------------------------------------------
// 3. TextStyle & TextRig Scaling / Halo / Resref / Replay
// ---------------------------------------------------------------------------

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_uifonts_clamp_font_ladder_px(size: i32, ui_font: i32) -> i32 {
    clamp_font_ladder_px(size, ui_font)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_uifonts_style_follows_ui(
    size: i32,
    is_default_typeface: u8,
    weight: i32,
    style: i32,
) -> u8 {
    u8::from(style_follows_ui(size, is_default_typeface != 0, weight, style))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_uifonts_clamp_outline_level(level: i32) -> i32 {
    clamp_outline_level(level)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_uifonts_face_px_scaled(
    font_px: i32,
    ui_font_px: i32,
    gui_scale: f32,
) -> f32 {
    face_px_scaled(font_px, ui_font_px, gui_scale)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_uifonts_set_font_clamp_check(
    px: f32,
    baked_px: f32,
    out_clamped: *mut f32,
) -> u8 {
    if !out_clamped.is_null() && !out_clamped.is_aligned() {
        return 0;
    }
    let (clamped, needs) = set_font_clamp_and_check(px, baked_px);
    if !out_clamped.is_null() {
        unsafe { *out_clamped = clamped };
    }
    u8::from(needs)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_uifonts_halo_radius_px(level: i32, face_px: f32) -> f32 {
    halo_radius_px(level, face_px)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_uifonts_fill_halo_offsets(
    px: f32,
    out: *mut f32,
    cap: usize,
) -> usize {
    let Some(slice) = (unsafe { slice_from_raw_aligned_mut(out, cap) }) else {
        return 0;
    };
    fill_halo_offsets(px, slice)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_uifonts_fill_c_resref(
    src: *const u8,
    src_len: usize,
    dst: *mut u8,
    dst_len: usize,
) -> usize {
    if dst.is_null() || dst_len < RESREF_MAX_LEN + 1 || src_len > isize::MAX as usize || dst_len > isize::MAX as usize {
        return 0;
    }
    if src_len > 0 && !src.is_null() && ranges_overlap(src.addr(), src_len, dst.addr(), dst_len) {
        return 0;
    }
    let src_s = unsafe { bytes_from_raw(src, src_len) };
    let dst_s = unsafe { bytes_from_raw_mut(dst, dst_len) };
    fill_c_resref(src_s, dst_s)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_uifonts_prefer_medium_portrait(
    name: *mut u8,
    cap: usize,
    len: usize,
) -> i32 {
    if name.is_null() || cap == 0 || len > cap || cap > isize::MAX as usize || len > i32::MAX as usize {
        return -1;
    }
    let slice = unsafe { bytes_from_raw_mut(name, cap) };
    prefer_medium_portrait(slice, len)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_uifonts_replay_cmd_valid(
    first: i32,
    count: i32,
    vert_floats: i32,
    kind: u8,
    rows_at: i32,
    row_count: i32,
) -> u8 {
    u8::from(replay_cmd_valid(first, count, vert_floats, kind, rows_at, row_count))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_uifonts_replay_scissor_rect(
    cx: i32,
    cy: i32,
    cw: i32,
    ch: i32,
    view_h: i32,
    out: *mut ScissorRect,
) -> u8 {
    unsafe { write_out(out, replay_scissor_rect(cx, cy, cw, ch, view_h)) }
}

// ---------------------------------------------------------------------------
// 4. UiText / Color Tokens / Wrapping / Ellipsis
// ---------------------------------------------------------------------------

#[inline]
unsafe fn cp_table_from_raw<'a>(ptr: *const u16) -> Option<&'a [u16; 128]> {
    if ptr.is_null() || !ptr.is_aligned() {
        return None;
    }
    Some(unsafe { &*(ptr as *const [u16; 128]) })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_uifonts_color_token_at_utf16(
    units: *const u16,
    len: usize,
    i: usize,
    cp_table: *const u16,
    out: *mut ColorTokenMatch,
) -> u8 {
    if out.is_null() || !out.is_aligned() {
        return 0;
    }
    let Some(u_slice) = (unsafe { slice_from_raw_aligned(units, len) }) else {
        unsafe { *out = ColorTokenMatch::default() };
        return 0;
    };
    let Some(cp) = (unsafe { cp_table_from_raw(cp_table) }) else {
        unsafe { *out = ColorTokenMatch::default() };
        return 0;
    };
    let res = color_token_at_utf16(u_slice, i, cp);
    unsafe { *out = res };
    res.len
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_uifonts_color_pen_apply(
    stack: *mut u32,
    cap: usize,
    depth: *mut usize,
    base_rgb: u32,
    tok_len: u8,
    tok_open: u8,
    tok_rgb: u32,
) -> u32 {
    if depth.is_null() || !depth.is_aligned() {
        return base_rgb;
    }
    let Some(st) = (unsafe { slice_from_raw_aligned_mut(stack, cap) }) else {
        return base_rgb;
    };
    if ranges_overlap(
        stack.addr(),
        cap.saturating_mul(size_of::<u32>()),
        depth.addr(),
        size_of::<usize>(),
    ) {
        return base_rgb;
    }
    let d = unsafe { &mut *depth };
    if *d > st.len() {
        *d = st.len();
    }
    color_pen_apply(st, d, base_rgb, tok_len, tok_open != 0, tok_rgb)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_uifonts_utf16_prev_boundary(
    units: *const u16,
    len: usize,
    i: usize,
) -> usize {
    let Some(u_slice) = (unsafe { slice_from_raw_aligned(units, len) }) else {
        return 0;
    };
    let clamped = i.min(u_slice.len());
    utf16_prev_boundary(u_slice, clamped)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_uifonts_utf16_snap_boundary(
    units: *const u16,
    len: usize,
    idx: usize,
) -> usize {
    let Some(u_slice) = (unsafe { slice_from_raw_aligned(units, len) }) else {
        return 0;
    };
    utf16_snap_boundary(u_slice, idx)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_uifonts_lookup_glyph_advance(
    cp: i32,
    dense_adv: *const f32,
    dense_ok: *const u8,
    dense_len: usize,
    sparse_cp: *const i32,
    sparse_adv: *const f32,
    sparse_len: usize,
    space_adv: f32,
) -> f32 {
    let Some(da) = (unsafe { slice_from_raw_aligned(dense_adv, dense_len) }) else {
        return space_adv;
    };
    let dok = if dense_len == 0 || dense_ok.is_null() || dense_len > isize::MAX as usize {
        &[][..]
    } else {
        unsafe { bytes_from_raw(dense_ok, dense_len) }
    };
    let Some(scp) = (unsafe { slice_from_raw_aligned(sparse_cp, sparse_len) }) else {
        return space_adv;
    };
    let Some(sadv) = (unsafe { slice_from_raw_aligned(sparse_adv, sparse_len) }) else {
        return space_adv;
    };
    lookup_glyph_advance(cp, da, dok, scp, sadv, space_adv)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_uifonts_measure_colored_utf16(
    units: *const u16,
    len: usize,
    spacing: f32,
    cp_table: *const u16,
    dense_adv: *const f32,
    dense_ok: *const u8,
    dense_len: usize,
    sparse_cp: *const i32,
    sparse_adv: *const f32,
    sparse_len: usize,
    space_adv: f32,
) -> f32 {
    let Some(u_slice) = (unsafe { slice_from_raw_aligned(units, len) }) else {
        return 0.0;
    };
    let Some(cp) = (unsafe { cp_table_from_raw(cp_table) }) else {
        return 0.0;
    };
    let Some(da) = (unsafe { slice_from_raw_aligned(dense_adv, dense_len) }) else {
        return 0.0;
    };
    let dok = if dense_len == 0 || dense_ok.is_null() || dense_len > isize::MAX as usize {
        &[][..]
    } else {
        unsafe { bytes_from_raw(dense_ok, dense_len) }
    };
    let Some(scp) = (unsafe { slice_from_raw_aligned(sparse_cp, sparse_len) }) else {
        return 0.0;
    };
    let Some(sadv) = (unsafe { slice_from_raw_aligned(sparse_adv, sparse_len) }) else {
        return 0.0;
    };
    measure_colored_utf16(u_slice, spacing, cp, da, dok, scp, sadv, space_adv)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_uifonts_measure_typed_utf16(
    units: *const u16,
    len: usize,
    dense_adv: *const f32,
    dense_ok: *const u8,
    dense_len: usize,
    sparse_cp: *const i32,
    sparse_adv: *const f32,
    sparse_len: usize,
    space_adv: f32,
) -> f32 {
    let Some(u_slice) = (unsafe { slice_from_raw_aligned(units, len) }) else {
        return 0.0;
    };
    let Some(da) = (unsafe { slice_from_raw_aligned(dense_adv, dense_len) }) else {
        return 0.0;
    };
    let dok = if dense_len == 0 || dense_ok.is_null() || dense_len > isize::MAX as usize {
        &[][..]
    } else {
        unsafe { bytes_from_raw(dense_ok, dense_len) }
    };
    let Some(scp) = (unsafe { slice_from_raw_aligned(sparse_cp, sparse_len) }) else {
        return 0.0;
    };
    let Some(sadv) = (unsafe { slice_from_raw_aligned(sparse_adv, sparse_len) }) else {
        return 0.0;
    };
    measure_typed_utf16(u_slice, da, dok, scp, sadv, space_adv)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_uifonts_tail_from_utf16(
    units: *const u16,
    len: usize,
    width: f32,
    dense_adv: *const f32,
    dense_ok: *const u8,
    dense_len: usize,
    sparse_cp: *const i32,
    sparse_adv: *const f32,
    sparse_len: usize,
    space_adv: f32,
) -> usize {
    let Some(u_slice) = (unsafe { slice_from_raw_aligned(units, len) }) else {
        return 0;
    };
    let Some(da) = (unsafe { slice_from_raw_aligned(dense_adv, dense_len) }) else {
        return 0;
    };
    let dok = if dense_len == 0 || dense_ok.is_null() || dense_len > isize::MAX as usize {
        &[][..]
    } else {
        unsafe { bytes_from_raw(dense_ok, dense_len) }
    };
    let Some(scp) = (unsafe { slice_from_raw_aligned(sparse_cp, sparse_len) }) else {
        return 0;
    };
    let Some(sadv) = (unsafe { slice_from_raw_aligned(sparse_adv, sparse_len) }) else {
        return 0;
    };
    tail_from_utf16(u_slice, width, da, dok, scp, sadv, space_adv)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_uifonts_scroll_to_caret_utf16(
    units: *const u16,
    len: usize,
    caret: i32,
    scroll: i32,
    width: f32,
    dense_adv: *const f32,
    dense_ok: *const u8,
    dense_len: usize,
    sparse_cp: *const i32,
    sparse_adv: *const f32,
    sparse_len: usize,
    space_adv: f32,
) -> usize {
    let Some(u_slice) = (unsafe { slice_from_raw_aligned(units, len) }) else {
        return 0;
    };
    let Some(da) = (unsafe { slice_from_raw_aligned(dense_adv, dense_len) }) else {
        return 0;
    };
    let dok = if dense_len == 0 || dense_ok.is_null() || dense_len > isize::MAX as usize {
        &[][..]
    } else {
        unsafe { bytes_from_raw(dense_ok, dense_len) }
    };
    let Some(scp) = (unsafe { slice_from_raw_aligned(sparse_cp, sparse_len) }) else {
        return 0;
    };
    let Some(sadv) = (unsafe { slice_from_raw_aligned(sparse_adv, sparse_len) }) else {
        return 0;
    };
    scroll_to_caret_utf16(u_slice, caret, scroll, width, da, dok, scp, sadv, space_adv)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_uifonts_index_at_utf16(
    units: *const u16,
    len: usize,
    from: i32,
    offset_x: f32,
    dense_adv: *const f32,
    dense_ok: *const u8,
    dense_len: usize,
    sparse_cp: *const i32,
    sparse_adv: *const f32,
    sparse_len: usize,
    space_adv: f32,
) -> usize {
    let Some(u_slice) = (unsafe { slice_from_raw_aligned(units, len) }) else {
        return 0;
    };
    let Some(da) = (unsafe { slice_from_raw_aligned(dense_adv, dense_len) }) else {
        return 0;
    };
    let dok = if dense_len == 0 || dense_ok.is_null() || dense_len > isize::MAX as usize {
        &[][..]
    } else {
        unsafe { bytes_from_raw(dense_ok, dense_len) }
    };
    let Some(scp) = (unsafe { slice_from_raw_aligned(sparse_cp, sparse_len) }) else {
        return 0;
    };
    let Some(sadv) = (unsafe { slice_from_raw_aligned(sparse_adv, sparse_len) }) else {
        return 0;
    };
    index_at_utf16(u_slice, from, offset_x, da, dok, scp, sadv, space_adv)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_uifonts_next_wrap_break(
    advances: *const u32,
    is_space: *const u8,
    len: usize,
    start: usize,
    max_w: u32,
    out: *mut WrapBreak,
) -> u8 {
    if out.is_null() || !out.is_aligned() || len > isize::MAX as usize {
        return 0;
    }
    let Some(adv_s) = (unsafe { slice_from_raw_aligned(advances, len) }) else {
        return 0;
    };
    if len > 0 && is_space.is_null() {
        return 0;
    }
    let sp_s = unsafe { bytes_from_raw(is_space, len) };
    let clamped_start = start.min(len);
    unsafe { write_out(out, next_wrap_break(adv_s, sp_s, clamped_start, max_w)) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_uifonts_ellipsis_prefix_len(
    advances: *const u32,
    len: usize,
    max_w: u32,
    ellipsis_w: u32,
    out: *mut EllipsisPlan,
) -> u8 {
    if out.is_null() || !out.is_aligned() {
        return 0;
    }
    let Some(adv_s) = (unsafe { slice_from_raw_aligned(advances, len) }) else {
        return 0;
    };
    unsafe { write_out(out, ellipsis_prefix_len(adv_s, max_w, ellipsis_w)) }
}

// ---------------------------------------------------------------------------
// FFI Unit Tests + Miri Alignment / Null / Overlap Guards
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::MisalignedBuf;
    use alloc::vec;
    use core::ptr;

    #[test]
    fn ffi_font_selection_catalog_and_parsers_roundtrip() {
        assert_eq!(cxrs_uifonts_clamp_weight(50, 100, 900), 100);
        assert_eq!(cxrs_uifonts_clamp_weight(500, 900, 100), 900);
        assert_eq!(cxrs_uifonts_normalize_style(2), 2);
        assert_eq!(cxrs_uifonts_normalize_width_class(0), 5);
        assert_eq!(cxrs_uifonts_needs_synthetic_slant(1, 0), 1);
        assert_eq!(cxrs_uifonts_classify_face_key(1, 1, 0, 0), 0);
        assert_eq!(cxrs_uifonts_is_family_selectable(0, 1, 0, 1), 1);
        assert_eq!(cxrs_uifonts_resolve_content_precedence(1, 1, 1), 3);
        assert_eq!(cxrs_uifonts_source_accepted_in_content(0), 0);
        assert_eq!(cxrs_uifonts_source_accepted_in_content(1), 1);
        assert_eq!(cxrs_uifonts_pick_builtin_face(700, 0), 1);
        assert_eq!(cxrs_uifonts_content_edge_key(5, 1), 11);

        let have = [200, 400, 700];
        assert_eq!(unsafe { cxrs_uifonts_nearest_weight(have.as_ptr(), 3, 450) }, 400);

        let weights = [400, 700];
        let italics = [0u8, 0u8];
        let vmins = [100, 0];
        let vmaxs = [900, 0];
        let mut out_w = 0;
        let idx = unsafe {
            cxrs_uifonts_pick_catalog_face(
                weights.as_ptr(),
                italics.as_ptr(),
                vmins.as_ptr(),
                vmaxs.as_ptr(),
                2,
                650,
                0,
                &mut out_w,
            )
        };
        assert_eq!((idx, out_w), (0, 650));

        let mut fc = FcMatchParsed::default();
        let line = b"/usr/share/fonts/a.ttf:1\n";
        assert_eq!(unsafe { cxrs_uifonts_parse_fc_match(line.as_ptr(), line.len(), &mut fc) }, 1);
        assert_eq!((fc.path_start, fc.path_end, fc.index), (0, 22, 1));

        let mut fk = FaceKeyParsed::default();
        let key = b"Noto Sans|600|i";
        assert_eq!(unsafe { cxrs_uifonts_parse_face_key(key.as_ptr(), key.len(), &mut fk) }, 1);
        assert_eq!((fk.family_len, fk.weight, fk.italic), (9, 600, 1));

        let mut sm = SfntMetrics::default();
        assert_eq!(unsafe { cxrs_uifonts_sfnt_parse_os2_fvar(ptr::null(), 0, ptr::null(), 0, &mut sm) }, 1);
        assert_eq!((sm.weight, sm.width, sm.italic), (400, 5, 0));

        let mut nr = NameRecordSpan::default();
        assert_eq!(unsafe { cxrs_uifonts_sfnt_find_name_record(ptr::null(), 0, 4, &mut nr) }, 1);
        assert_eq!(nr.encoding, 0);
    }

    #[test]
    fn ffi_atlas_style_uitext_and_replay_roundtrip() {
        assert_eq!(cxrs_uifonts_atlas_total_bytes(64), 2 * (64 * 64 + 32 * 32 + 16 * 16));
        assert_eq!(cxrs_uifonts_glyph_rect_in_sheet(0, 0, 10, 10, 64), 1);
        assert_eq!(cxrs_uifonts_advance_atlas_epoch(10), 11);
        assert_eq!(cxrs_uifonts_glyph_dense_slot(0x41), 0x41);
        assert_eq!(cxrs_uifonts_glyph_dense_slot(0x2699), -1);

        let ws = [10i32; 8];
        let hs = [10i32; 8];
        let mut xs = [0i32; 8];
        let mut ys = [0i32; 8];
        let mut plan = PackPlanResult::default();
        let side = unsafe {
            cxrs_uifonts_pack_boxes_grow(
                ws.as_ptr(),
                hs.as_ptr(),
                8,
                64,
                xs.as_mut_ptr(),
                ys.as_mut_ptr(),
                &mut plan,
            )
        };
        assert_eq!(side, 64);
        assert_eq!((plan.solid_x, plan.solid_y), (0, 0));

        let mut sub = CoverageSubrect::default();
        assert_eq!(unsafe { cxrs_uifonts_clamp_coverage_subrect(-2, -2, 10, 10, 0, 0, 12, 12, &mut sub) }, 1);
        assert_eq!((sub.ox, sub.oy, sub.cw, sub.ch), (2, 2, 8, 8));

        let mut lv0 = vec![255u8; 16];
        let mut lv1 = vec![0u8; 4];
        assert_eq!(unsafe { cxrs_uifonts_build_mip_level(lv0.as_ptr(), 16, 4, lv1.as_mut_ptr(), 4) }, 4);
        assert_eq!(lv1, [255, 255, 255, 255]);
        // Overlapping src/dst refused safely.
        assert_eq!(unsafe { cxrs_uifonts_build_mip_level(lv0.as_ptr(), 16, 4, lv0.as_mut_ptr(), 4) }, 0);

        let px = [1u8, 2, 3, 4];
        let fd = [5u8, 6, 7, 8];
        let mut rg8 = [0u8; 8];
        assert_eq!(
            unsafe { cxrs_uifonts_interleave_rg8_rows(px.as_ptr(), 4, fd.as_ptr(), 4, rg8.as_mut_ptr(), 8, 2, 0, 2) },
            8
        );
        assert_eq!(rg8, [1, 5, 2, 6, 3, 7, 4, 8]);

        let mut halo = [0.0f32; 32];
        assert_eq!(unsafe { cxrs_uifonts_fill_halo_offsets(2.0, halo.as_mut_ptr(), 32) }, 32);

        let mut cname = [0u8; 17];
        let n = unsafe { cxrs_uifonts_fill_c_resref(b"po_hu_t".as_ptr(), 7, cname.as_mut_ptr(), 17) };
        assert_eq!(n, 8);
        assert_eq!(unsafe { cxrs_uifonts_prefer_medium_portrait(cname.as_mut_ptr(), 17, n) }, 6);
        assert_eq!(cname[6], b'm');

        let cp = [0u16; 128];
        let units: alloc::vec::Vec<u16> = "A<c\u{00ff}\u{0080}\u{0001}>B</c>A".encode_utf16().collect();
        let mut tok = ColorTokenMatch::default();
        assert_eq!(
            unsafe { cxrs_uifonts_color_token_at_utf16(units.as_ptr(), units.len(), 1, cp.as_ptr(), &mut tok) },
            6
        );
        assert_eq!((tok.open, tok.rgb), (1, 0xFF8001));

        let mut stack = [0u32; 16];
        let mut depth = 0usize;
        assert_eq!(
            unsafe { cxrs_uifonts_color_pen_apply(stack.as_mut_ptr(), 16, &mut depth, 0x112233, 6, 1, tok.rgb) },
            0xFF8001
        );

        let mut dense_adv = [0.0f32; 128];
        let mut dense_ok = [0u8; 128];
        for b in [b'A', b'B'] {
            dense_adv[b as usize] = 10.0;
            dense_ok[b as usize] = 1;
        }
        let w = unsafe {
            cxrs_uifonts_measure_colored_utf16(
                units.as_ptr(),
                units.len(),
                0.0,
                cp.as_ptr(),
                dense_adv.as_ptr(),
                dense_ok.as_ptr(),
                128,
                ptr::null(),
                ptr::null(),
                0,
                5.0,
            )
        };
        assert_eq!(w, 30.0);

        let mut sc = ScissorRect::default();
        assert_eq!(unsafe { cxrs_uifonts_replay_scissor_rect(5, 10, 20, 30, 100, &mut sc) }, 1);
        assert_eq!((sc.x, sc.y, sc.w, sc.h), (5, 60, 20, 30));

        let mut wb = WrapBreak::default();
        let advs = [10u32, 10, 5, 10];
        let sps = [0u8, 0, 1, 0];
        assert_eq!(unsafe { cxrs_uifonts_next_wrap_break(advs.as_ptr(), sps.as_ptr(), 4, 0, 26, &mut wb) }, 1);
        assert_eq!((wb.end, wb.next), (2, 3));

        let mut el = EllipsisPlan::default();
        assert_eq!(unsafe { cxrs_uifonts_ellipsis_prefix_len(advs.as_ptr(), 4, 25, 10, &mut el) }, 1);
        assert_eq!((el.prefix_len, el.truncated), (1, 1));
    }

    #[test]
    fn ffi_miri_alignment_and_null_guards() {
        let mut bad_i32 = MisalignedBuf::<32>::zeroed();
        let mut bad_i64 = MisalignedBuf::<32>::zeroed();
        let mut bad_f32 = MisalignedBuf::<32>::zeroed();
        let bad_u16 = MisalignedBuf::<300>::zeroed();
        let mut bad_u32 = MisalignedBuf::<32>::zeroed();
        let mut bad_usize = MisalignedBuf::<32>::zeroed();
        let mut bad_struct = MisalignedBuf::<64>::zeroed();

        unsafe {
            assert_eq!(
                cxrs_uifonts_effective_weight_style(400, 1, 0, 0, bad_i32.mut_ptr::<i32>(), ptr::null_mut()),
                0
            );
            assert_eq!(cxrs_uifonts_nearest_weight(bad_i32.ptr::<i32>(), 2, 400), 400);
            assert_eq!(
                cxrs_uifonts_pick_catalog_face(
                    bad_i32.ptr::<i32>(),
                    [0u8; 2].as_ptr(),
                    [0i32; 2].as_ptr(),
                    [0i32; 2].as_ptr(),
                    2,
                    400,
                    0,
                    ptr::null_mut(),
                ),
                -1
            );
            assert_eq!(
                cxrs_uifonts_pick_catalog_face(
                    [400i32].as_ptr(),
                    [0u8].as_ptr(),
                    [0i32].as_ptr(),
                    [0i32].as_ptr(),
                    1,
                    400,
                    0,
                    bad_i32.mut_ptr::<i32>(),
                ),
                -1
            );
            assert_eq!(
                cxrs_uifonts_sfnt_parse_os2_fvar(ptr::null(), 0, ptr::null(), 0, bad_struct.mut_ptr::<SfntMetrics>()),
                0
            );
            assert_eq!(
                cxrs_uifonts_sfnt_find_name_record(ptr::null(), 0, 4, bad_struct.mut_ptr::<NameRecordSpan>()),
                0
            );
            assert_eq!(
                cxrs_uifonts_parse_fc_match(b"a:0".as_ptr(), 3, bad_struct.mut_ptr::<FcMatchParsed>()),
                0
            );
            assert_eq!(
                cxrs_uifonts_parse_face_key(b"a|400|n".as_ptr(), 7, bad_struct.mut_ptr::<FaceKeyParsed>()),
                0
            );
            assert_eq!(
                cxrs_uifonts_clamp_coverage_subrect(0, 0, 8, 8, 0, 0, 4, 4, bad_struct.mut_ptr::<CoverageSubrect>()),
                0
            );
            assert_eq!(
                cxrs_uifonts_pack_boxes_grow(
                    bad_i32.ptr::<i32>(),
                    [4i32].as_ptr(),
                    1,
                    64,
                    [0i32].as_mut_ptr(),
                    [0i32].as_mut_ptr(),
                    ptr::null_mut(),
                ),
                0
            );
            assert_eq!(
                cxrs_uifonts_pack_boxes_grow(
                    [4i32].as_ptr(),
                    [4i32].as_ptr(),
                    1,
                    64,
                    bad_i32.mut_ptr::<i32>(),
                    [0i32].as_mut_ptr(),
                    ptr::null_mut(),
                ),
                0
            );
            assert_eq!(
                cxrs_uifonts_pack_boxes_grow(
                    [4i32].as_ptr(),
                    [4i32].as_ptr(),
                    1,
                    64,
                    [0i32].as_mut_ptr(),
                    [0i32].as_mut_ptr(),
                    bad_struct.mut_ptr::<PackPlanResult>(),
                ),
                0
            );
            assert_eq!(
                cxrs_uifonts_atlas_dirty_band_union(0, 0, 0, 4, 64, bad_i32.mut_ptr::<i32>(), ptr::null_mut()),
                0
            );
            assert_eq!(
                cxrs_uifonts_sdf_budget_step(0, 0, 0, 4, 4, 10, 1000, bad_i64.mut_ptr::<i64>()),
                0
            );
            assert_eq!(cxrs_uifonts_glyph_sparse_lookup(bad_i32.ptr::<i32>(), 2, 5), -1);
            assert_eq!(
                cxrs_uifonts_glyph_uv_rect(0, 0, 4, 4, 64, bad_f32.mut_ptr::<f32>(), ptr::null_mut(), ptr::null_mut(), ptr::null_mut()),
                0
            );
            assert_eq!(
                cxrs_uifonts_solid_block_uv(0, 0, 64, bad_f32.mut_ptr::<f32>(), ptr::null_mut()),
                0
            );
            assert_eq!(cxrs_uifonts_set_font_clamp_check(18.0, 18.0, bad_f32.mut_ptr::<f32>()), 0);
            assert_eq!(cxrs_uifonts_fill_halo_offsets(1.0, bad_f32.mut_ptr::<f32>(), 32), 0);
            assert_eq!(
                cxrs_uifonts_replay_scissor_rect(0, 0, 10, 10, 100, bad_struct.mut_ptr::<ScissorRect>()),
                0
            );
            assert_eq!(
                cxrs_uifonts_color_token_at_utf16(
                    bad_u16.ptr::<u16>(),
                    4,
                    0,
                    [0u16; 128].as_ptr(),
                    bad_struct.mut_ptr::<ColorTokenMatch>(),
                ),
                0
            );
            assert_eq!(
                cxrs_uifonts_color_pen_apply(
                    bad_u32.mut_ptr::<u32>(),
                    4,
                    bad_usize.mut_ptr::<usize>(),
                    0x123456,
                    6,
                    1,
                    0xFFFFFF,
                ),
                0x123456
            );
            assert_eq!(cxrs_uifonts_utf16_prev_boundary(bad_u16.ptr::<u16>(), 2, 1), 0);
            assert_eq!(cxrs_uifonts_utf16_snap_boundary(bad_u16.ptr::<u16>(), 2, 1), 0);
            assert_eq!(
                cxrs_uifonts_measure_colored_utf16(
                    bad_u16.ptr::<u16>(),
                    2,
                    0.0,
                    [0u16; 128].as_ptr(),
                    ptr::null(),
                    ptr::null(),
                    0,
                    ptr::null(),
                    ptr::null(),
                    0,
                    5.0,
                ),
                0.0
            );
            assert_eq!(
                cxrs_uifonts_measure_typed_utf16(
                    bad_u16.ptr::<u16>(),
                    2,
                    ptr::null(),
                    ptr::null(),
                    0,
                    ptr::null(),
                    ptr::null(),
                    0,
                    5.0,
                ),
                0.0
            );
            assert_eq!(
                cxrs_uifonts_tail_from_utf16(
                    bad_u16.ptr::<u16>(),
                    2,
                    20.0,
                    ptr::null(),
                    ptr::null(),
                    0,
                    ptr::null(),
                    ptr::null(),
                    0,
                    5.0,
                ),
                0
            );
            assert_eq!(
                cxrs_uifonts_scroll_to_caret_utf16(
                    bad_u16.ptr::<u16>(),
                    2,
                    1,
                    0,
                    20.0,
                    ptr::null(),
                    ptr::null(),
                    0,
                    ptr::null(),
                    ptr::null(),
                    0,
                    5.0,
                ),
                0
            );
            assert_eq!(
                cxrs_uifonts_index_at_utf16(
                    bad_u16.ptr::<u16>(),
                    2,
                    0,
                    5.0,
                    ptr::null(),
                    ptr::null(),
                    0,
                    ptr::null(),
                    ptr::null(),
                    0,
                    5.0,
                ),
                0
            );
            assert_eq!(
                cxrs_uifonts_next_wrap_break(
                    bad_u32.ptr::<u32>(),
                    [0u8; 2].as_ptr(),
                    2,
                    0,
                    20,
                    bad_struct.mut_ptr::<WrapBreak>(),
                ),
                0
            );
            assert_eq!(
                cxrs_uifonts_ellipsis_prefix_len(
                    bad_u32.ptr::<u32>(),
                    2,
                    20,
                    5,
                    bad_struct.mut_ptr::<EllipsisPlan>(),
                ),
                0
            );
        }
    }
}
