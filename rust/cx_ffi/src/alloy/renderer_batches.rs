//! Phase 19 Slice 1 (`renderer_batches`) C ABI exports and Miri alignment/aliasing-guard tests
//! for `cx_core::alloy::renderer_batches`:
//! - `AlloyRenderer.Batches.cs` (sort keys, bucket routing, bulk sort, cut census, static cache)
//! - `AlloyRenderer.Uniforms.cs` & `PassBlock.cs` (`CxPass` std140 packing, fog & border math)
//! - `DrawRecordBlock.cs` (`CxDraw` 72-float / 288-byte record packing & `WritePerFrame`)
//! - `ParamRow.cs` (`Ext2.Y` ORM/footprints bit-packing & parameter setter)
//! - `Issue.cs` (AO/OIT/content/blend classifiers & draw upload planning)
//! - `RecordUploads.cs` (upload telemetry tracker)
//!
//! All multi-field structs are returned via `*mut Out` out-pointers for Win64 ABI compliance.

use core::mem::size_of;

use cx_core::alloy::renderer_batches::{
    BatchBoundariesOut, BatchCutDecision, BatchCutKeyPod, CUT_TERM_COUNT, ChunkRangeOut,
    CoolingOut, CullSrcRecPod, DemoteOut, DirtySpanPod, DrawRecordPod, GpuLodEstOut, LodTrisOut,
    MAX_OWNED, PASS_BYTES, ParamRowPod, PassBlockFillIn, RecordFrameStatePod,
    RecordUploadTrackerPod, StaticWatchPod, UploadPlanOut, Vec3Pod, Vec4Pod,
    add_cut_census_slices, ao_why, apply_cut_census, blend_comp, blend_gl, blend_rank_of,
    blend_tie_of, classify_batch_cut, coalesce_dirty_spans, comp_dis, comp_pos,
    compute_batch_boundaries, cooling_static_step, demote_static_step, diff_cut_census_slices,
    encode_feat_w, estimate_gpu_lod, feat_prim_key_of, fill_pass_block_bytes, ghost_curve,
    linearize_fog_color, mat4_moved, merges_textures, oc_bucket, offset_i32_slice, oit_grouped,
    oit_state_rank_of, order_watch_radix, pack_blend_key, pack_fog, pack_pixel_params,
    param_ext2_get_footprints, param_ext2_get_orm, param_ext2_set_footprints, param_ext2_set_orm,
    param_parse_footprint_value, param_row_set, plan_draw_upload, rebase_cull_src_and_tris,
    record_upload_claim, record_upload_note_delta, record_upload_note_marks,
    record_upload_note_whole, record_upload_reset_period, relocate_cull_src, should_split_draws,
    sits_oit_out, skip_plain_blended_fallback, sort_blended_bulk, sort_key_of, sort_u64_keys,
    splits_solid, stage_chunk_bounds, vanilla_border_color, world_content_variant,
    write_per_frame,
};

use crate::{bytes_from_raw_mut, ranges_disjoint};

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
// 1. Sort Keys, Routing & Static-Cache Transitions
// ===========================================================================

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_batches_sort_key_of(no_cull: u8, lit: u8, vao: i32) -> i32 {
    sort_key_of(no_cull != 0, lit != 0, vao)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_batches_feat_prim_key_of(
    feat: i32,
    prim: i32,
    feat_ceiling: i32,
) -> i32 {
    feat_prim_key_of(feat, prim, feat_ceiling)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_batches_blend_tie_of(transparency_hint: i32, part: i32) -> u32 {
    blend_tie_of(transparency_hint, part)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_batches_oit_state_rank_of(
    wash: i32,
    lit: u8,
    no_cull: u8,
    vao: i32,
    feat: i32,
) -> i32 {
    oit_state_rank_of(wash, lit != 0, no_cull != 0, vao, feat)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_batches_blend_rank_of(
    decal: u8,
    free: u8,
    oit_out: u8,
    gob: i32,
    dis: u8,
    rank: i32,
) -> u64 {
    blend_rank_of(decal != 0, free != 0, oit_out != 0, gob, dis != 0, rank)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_batches_blend_comp(rank: u64, pos: i32, dis: u8) -> u64 {
    blend_comp(rank, pos, dis != 0)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_batches_comp_pos(comp: u64) -> i32 {
    comp_pos(comp)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_batches_comp_dis(comp: u64) -> u8 {
    u8::from(comp_dis(comp))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_batches_oc_bucket(cls: u8, dis: u8, a2c: u8) -> i32 {
    oc_bucket(cls, dis != 0, a2c != 0) as i32
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_batches_pack_blend_key(
    wash: u8,
    cls_blends: u8,
    src: u8,
    dst: u8,
) -> i32 {
    pack_blend_key(wash, cls_blends != 0, src, dst)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_batches_merges_textures(
    lit: u8,
    cls: u8,
    unlit_by_handle: u8,
) -> u8 {
    u8::from(merges_textures(lit != 0, cls, unlit_by_handle != 0))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_batches_oit_grouped(
    obj_alpha: f32,
    decal: u8,
    wash_splits: u8,
) -> u8 {
    u8::from(oit_grouped(obj_alpha, decal != 0, wash_splits != 0))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_batches_ghost_curve(a: f32, layers: f32) -> f32 {
    ghost_curve(a, layers)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_batches_should_split_draws(
    has_after_static_blend: u8,
    has_static_blend: u8,
    last_dyn_oc: i32,
    last_static_oc: i32,
    has_decals: u8,
) -> u8 {
    u8::from(should_split_draws(
        has_after_static_blend != 0,
        has_static_blend != 0,
        last_dyn_oc,
        last_static_oc,
        has_decals != 0,
    ))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_batches_estimate_gpu_lod(
    lvl: i32,
    c0: i32,
    c1: i32,
    c2: i32,
    out: *mut GpuLodEstOut,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe {
        *out = estimate_gpu_lod(lvl, c0, c1, c2);
    }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_batches_demote_static_step(
    cur_enroll: i32,
    cur_strikes: u8,
    slot_enroll: i32,
    frame_seq: i32,
    out: *mut DemoteOut,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe {
        *out = demote_static_step(cur_enroll, cur_strikes, slot_enroll, frame_seq);
    }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_batches_cooling_static_step(
    cur_enroll: i32,
    cur_until: i32,
    cur_strikes: u8,
    slot_enroll: i32,
    frame_seq: i32,
    changed: u8,
    out: *mut CoolingOut,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe {
        *out = cooling_static_step(
            cur_enroll,
            cur_until,
            cur_strikes,
            slot_enroll,
            frame_seq,
            changed != 0,
        );
    }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_batches_compute_boundaries(
    g_cls: *const u8,
    g_a2c: *const u8,
    g_decal: *const u8,
    g_sits_oit_out: *const u8,
    len: usize,
    order_free: u8,
    out: *mut BatchBoundariesOut,
) -> u8 {
    if !mut_ptr_ok(out) || len > MAX_OWNED as usize {
        return 0;
    }
    if !ranges_disjoint(out, 1, g_cls, len)
        || !ranges_disjoint(out, 1, g_a2c, len)
        || !ranges_disjoint(out, 1, g_decal, len)
        || !ranges_disjoint(out, 1, g_sits_oit_out, len)
    {
        return 0;
    }
    let (Some(cls), Some(a2c), Some(decal), Some(sits)) = (
        unsafe { slice_from_raw(g_cls, len) },
        unsafe { slice_from_raw(g_a2c, len) },
        unsafe { slice_from_raw(g_decal, len) },
        unsafe { slice_from_raw(g_sits_oit_out, len) },
    ) else {
        return 0;
    };
    unsafe {
        *out = compute_batch_boundaries(cls, a2c, decal, sits, order_free != 0);
    }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_batches_stage_chunk_bounds(
    routed: i32,
    worker: i32,
    chunks: i32,
    out: *mut ChunkRangeOut,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe {
        *out = stage_chunk_bounds(routed, worker, chunks);
    }
    1
}

// ===========================================================================
// 2. Bulk Zero-Alloc Sorting
// ===========================================================================

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_p19_batches_sort_blended_bulk(
    idx: *mut i32,
    key: *mut f32,
    alpha: *mut f32,
    tie: *mut u32,
    len: usize,
    scratch_comp: *mut u64,
    scratch_idx: *mut i32,
    scratch_key: *mut f32,
    scratch_alpha: *mut f32,
    scratch_tie: *mut u32,
) -> u8 {
    if len <= 1 {
        return 1;
    }
    let has_tie = !tie.is_null();
    if has_tie && scratch_tie.is_null() {
        return 0;
    }
    let tie_len = if has_tie { len } else { 0 };

    // Pairwise disjointness across all mutable buffers.
    let ptrs: [(*const u8, usize); 10] = [
        (idx.cast(), len.saturating_mul(size_of::<i32>())),
        (key.cast(), len.saturating_mul(size_of::<f32>())),
        (alpha.cast(), len.saturating_mul(size_of::<f32>())),
        (tie.cast(), tie_len.saturating_mul(size_of::<u32>())),
        (scratch_comp.cast(), len.saturating_mul(size_of::<u64>())),
        (scratch_idx.cast(), len.saturating_mul(size_of::<i32>())),
        (scratch_key.cast(), len.saturating_mul(size_of::<f32>())),
        (scratch_alpha.cast(), len.saturating_mul(size_of::<f32>())),
        (scratch_tie.cast(), tie_len.saturating_mul(size_of::<u32>())),
        (core::ptr::null(), 0),
    ];
    for a in 0..9 {
        for b in (a + 1)..9 {
            if !ranges_disjoint(ptrs[a].0, ptrs[a].1, ptrs[b].0, ptrs[b].1) {
                return 0;
            }
        }
    }

    let (Some(idx_s), Some(key_s), Some(alpha_s), Some(sc_s), Some(si_s), Some(sk_s), Some(sa_s)) = (
        unsafe { slice_from_raw_mut(idx, len) },
        unsafe { slice_from_raw_mut(key, len) },
        unsafe { slice_from_raw_mut(alpha, len) },
        unsafe { slice_from_raw_mut(scratch_comp, len) },
        unsafe { slice_from_raw_mut(scratch_idx, len) },
        unsafe { slice_from_raw_mut(scratch_key, len) },
        unsafe { slice_from_raw_mut(scratch_alpha, len) },
    ) else {
        return 0;
    };

    if has_tie {
        let (Some(tie_s), Some(st_s)) = (
            unsafe { slice_from_raw_mut(tie, len) },
            unsafe { slice_from_raw_mut(scratch_tie, len) },
        ) else {
            return 0;
        };
        sort_blended_bulk(
            idx_s,
            key_s,
            alpha_s,
            Some(tie_s),
            sc_s,
            si_s,
            sk_s,
            sa_s,
            Some(st_s),
        );
    } else {
        sort_blended_bulk(idx_s, key_s, alpha_s, None, sc_s, si_s, sk_s, sa_s, None);
    }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_batches_sort_u64_keys(
    data: *mut u64,
    work: *mut u64,
    len: usize,
) -> u8 {
    if len <= 1 {
        return 1;
    }
    let work_len = if work.is_null() { 0 } else { len };
    if work_len > 0 && !ranges_disjoint(data, len, work, work_len) {
        return 0;
    }
    let Some(data_s) = (unsafe { slice_from_raw_mut(data, len) }) else {
        return 0;
    };
    let Some(work_s) = (unsafe { slice_from_raw_mut(work, work_len) }) else {
        return 0;
    };
    sort_u64_keys(data_s, work_s);
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_batches_order_watch_radix(
    src: *const StaticWatchPod,
    dst: *mut StaticWatchPod,
    work: *mut u64,
    len: usize,
) -> u8 {
    if len == 0 {
        return 1;
    }
    if !ranges_disjoint(dst, len, src, len)
        || !ranges_disjoint(dst, len, work, len)
        || !ranges_disjoint(work, len, src, len)
    {
        return 0;
    }
    let (Some(src_s), Some(dst_s), Some(work_s)) = (
        unsafe { slice_from_raw(src, len) },
        unsafe { slice_from_raw_mut(dst, len) },
        unsafe { slice_from_raw_mut(work, len) },
    ) else {
        return 0;
    };
    order_watch_radix(src_s, dst_s, work_s);
    1
}

// ===========================================================================
// 3. Cut Census & Static-Bucket Relocation
// ===========================================================================

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_batches_classify_cut(
    cur_groups: i32,
    prev: *const BatchCutKeyPod,
    next: *const BatchCutKeyPod,
    same_slots: u8,
    out: *mut BatchCutDecision,
) -> u8 {
    if !const_ptr_ok(prev) || !const_ptr_ok(next) || !mut_ptr_ok(out) {
        return 0;
    }
    if !ranges_disjoint(out, 1, prev, 1) || !ranges_disjoint(out, 1, next, 1) {
        return 0;
    }
    unsafe {
        *out = classify_batch_cut(cur_groups, &*prev, &*next, same_slots != 0);
    }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_batches_apply_cut_census(
    counts: *mut i64,
    len: usize,
    mask: u16,
) -> u8 {
    if len < CUT_TERM_COUNT {
        return 0;
    }
    let Some(s) = (unsafe { slice_from_raw_mut(counts, len) }) else {
        return 0;
    };
    apply_cut_census(s, mask);
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_batches_add_cut_census(
    dst: *mut i64,
    src: *const i64,
    len: usize,
) -> u8 {
    if len < CUT_TERM_COUNT || !ranges_disjoint(dst, len, src, len) {
        return 0;
    }
    let (Some(d), Some(s)) = (
        unsafe { slice_from_raw_mut(dst, len) },
        unsafe { slice_from_raw(src, len) },
    ) else {
        return 0;
    };
    add_cut_census_slices(d, s);
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_batches_diff_cut_census(
    out: *mut i64,
    cur: *const i64,
    base: *const i64,
    len: usize,
) -> u8 {
    if len < CUT_TERM_COUNT
        || !ranges_disjoint(out, len, cur, len)
        || !ranges_disjoint(out, len, base, len)
    {
        return 0;
    }
    let (Some(o), Some(c), Some(b)) = (
        unsafe { slice_from_raw_mut(out, len) },
        unsafe { slice_from_raw(cur, len) },
        unsafe { slice_from_raw(base, len) },
    ) else {
        return 0;
    };
    diff_cut_census_slices(o, c, b);
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_batches_rebase_cull_src_and_tris(
    src: *mut CullSrcRecPod,
    d_count: *const i32,
    d_lvl: *const u8,
    len: usize,
    g0: i32,
    d0: i32,
    out: *mut LodTrisOut,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    if !ranges_disjoint(src, len, d_count, len)
        || !ranges_disjoint(src, len, d_lvl, len)
        || !ranges_disjoint(out, 1, src, len)
        || !ranges_disjoint(out, 1, d_count, len)
        || !ranges_disjoint(out, 1, d_lvl, len)
    {
        return 0;
    }
    let (Some(src_s), Some(cnt_s), Some(lvl_s)) = (
        unsafe { slice_from_raw_mut(src, len) },
        unsafe { slice_from_raw(d_count, len) },
        unsafe { slice_from_raw(d_lvl, len) },
    ) else {
        return 0;
    };
    unsafe {
        *out = rebase_cull_src_and_tris(src_s, cnt_s, lvl_s, g0, d0);
    }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_batches_relocate_cull_src(
    src: *const CullSrcRecPod,
    dst: *mut CullSrcRecPod,
    len: usize,
    g0: i32,
    d0: i32,
    batch_only: u8,
) -> u8 {
    if len == 0 {
        return 1;
    }
    if !ranges_disjoint(dst, len, src, len) {
        return 0;
    }
    let (Some(src_s), Some(dst_s)) = (
        unsafe { slice_from_raw(src, len) },
        unsafe { slice_from_raw_mut(dst, len) },
    ) else {
        return 0;
    };
    relocate_cull_src(src_s, dst_s, g0, d0, batch_only != 0);
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_batches_offset_i32_slice(
    src: *const i32,
    dst: *mut i32,
    len: usize,
    delta: i32,
) -> u8 {
    if len == 0 {
        return 1;
    }
    if !ranges_disjoint(dst, len, src, len) {
        return 0;
    }
    let (Some(src_s), Some(dst_s)) = (
        unsafe { slice_from_raw(src, len) },
        unsafe { slice_from_raw_mut(dst, len) },
    ) else {
        return 0;
    };
    offset_i32_slice(src_s, dst_s, delta);
    1
}

// ===========================================================================
// 4. Issue Classifiers & Upload Planning
// ===========================================================================

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_batches_ao_why(
    prepassed: u8,
    g: i32,
    opaque_end: i32,
    cls: u8,
    out_of_prepass: u8,
    dis: u8,
) -> i32 {
    ao_why(prepassed != 0, g, opaque_end, cls, out_of_prepass != 0, dis != 0)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_batches_world_content_variant(
    deferred: u8,
    hosted_deferred: u8,
    blend_forward: u8,
    alters_alpha: u8,
    opaque_forward: u8,
    forward_only: u8,
    coverage_pass: u8,
) -> u8 {
    world_content_variant(
        deferred != 0,
        hosted_deferred != 0,
        blend_forward != 0,
        alters_alpha != 0,
        opaque_forward != 0,
        forward_only != 0,
        coverage_pass != 0,
    )
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_batches_skip_plain_blended_fallback(
    hosted_deferred: u8,
    alters_alpha: u8,
    may_move: u8,
    split_ran: u8,
) -> u8 {
    u8::from(skip_plain_blended_fallback(
        hosted_deferred != 0,
        alters_alpha != 0,
        may_move != 0,
        split_ran != 0,
    ))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_batches_sits_oit_out(
    blended_alpha_host: u8,
    src: i32,
    dst: i32,
) -> u8 {
    u8::from(sits_oit_out(blended_alpha_host != 0, src, dst))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_batches_splits_solid(
    wash: u8,
    wash_splits: u8,
    twin: u8,
    decal: u8,
    src: i32,
    dst: i32,
    unhosted_alpha: u8,
) -> u8 {
    u8::from(splits_solid(
        wash,
        wash_splits != 0,
        twin != 0,
        decal != 0,
        src,
        dst,
        unhosted_alpha != 0,
    ))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_batches_blend_gl(aurora: i32) -> u32 {
    blend_gl(aurora)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_batches_plan_draw_upload(
    own_cap: i32,
    max_sky_draws: i32,
    cap_gpu: i32,
    dirty_all: u8,
    dirty_n: i32,
    dirty_buf_len: i32,
    out: *mut UploadPlanOut,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe {
        *out = plan_draw_upload(
            own_cap,
            max_sky_draws,
            cap_gpu,
            dirty_all != 0,
            dirty_n,
            dirty_buf_len,
        );
    }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_batches_coalesce_dirty_spans(
    dirty: *mut i32,
    dirty_len: usize,
    cap: i32,
    max_gap: i32,
    out_spans: *mut DirtySpanPod,
    out_cap: usize,
    out_written: *mut usize,
) -> u8 {
    if !mut_ptr_ok(out_written) {
        return 0;
    }
    if !ranges_disjoint(dirty, dirty_len, out_spans, out_cap)
        || !ranges_disjoint(out_written, 1, dirty, dirty_len)
        || !ranges_disjoint(out_written, 1, out_spans, out_cap)
    {
        return 0;
    }
    let (Some(dirty_s), Some(spans_s)) = (
        unsafe { slice_from_raw_mut(dirty, dirty_len) },
        unsafe { slice_from_raw_mut(out_spans, out_cap) },
    ) else {
        return 0;
    };
    let n = coalesce_dirty_spans(dirty_s, cap, max_gap, spans_s);
    unsafe {
        *out_written = n;
    }
    1
}

// ===========================================================================
// 5. DrawRecordBlock, ParamRow, RecordUploads, Uniforms & PassBlock
// ===========================================================================

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_batches_encode_feat_w(dangly: u8, uv_sets: u8) -> f32 {
    encode_feat_w(dangly != 0, uv_sets != 0)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_batches_mat4_moved(
    a: *const f32,
    b: *const f32,
    step: f32,
) -> u8 {
    let (Some(sa), Some(sb)) = (
        unsafe { slice_from_raw(a, 16) },
        unsafe { slice_from_raw(b, 16) },
    ) else {
        return 0;
    };
    let arr_a: &[f32; 16] = sa.try_into().unwrap();
    let arr_b: &[f32; 16] = sb.try_into().unwrap();
    u8::from(mat4_moved(arr_a, arr_b, step))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_batches_write_per_frame(
    rec: *mut DrawRecordPod,
    state: *const RecordFrameStatePod,
    roll: u8,
    fresh: u8,
) -> u8 {
    if !mut_ptr_ok(rec) || !const_ptr_ok(state) || !ranges_disjoint(rec, 1, state, 1) {
        return 0;
    }
    u8::from(unsafe { write_per_frame(&mut *rec, &*state, roll != 0, fresh != 0) })
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_batches_param_ext2_get_orm(ext2_y: f32) -> u8 {
    u8::from(param_ext2_get_orm(ext2_y))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_batches_param_ext2_get_footprints(ext2_y: f32) -> u8 {
    param_ext2_get_footprints(ext2_y)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_batches_param_ext2_set_orm(ext2_y: f32, on: u8) -> f32 {
    param_ext2_set_orm(ext2_y, on != 0)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_batches_param_ext2_set_footprints(ext2_y: f32, mode: u8) -> f32 {
    param_ext2_set_footprints(ext2_y, mode)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_batches_param_parse_footprint_value(v: f32) -> u8 {
    param_parse_footprint_value(v)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_batches_param_row_set(
    row: *mut ParamRowPod,
    name: u8,
    v: f32,
) -> u8 {
    if !mut_ptr_ok(row) {
        return 0;
    }
    unsafe {
        param_row_set(&mut *row, name, v);
    }
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_batches_record_upload_claim(cur_why: u8, why: u8) -> u8 {
    record_upload_claim(cur_why, why)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_batches_record_upload_note_marks(pending: i32, n: i32) -> i32 {
    record_upload_note_marks(pending, n)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_batches_record_upload_note_whole(
    state: *mut RecordUploadTrackerPod,
    bytes: i64,
) -> u8 {
    if !mut_ptr_ok(state) {
        return 0;
    }
    unsafe {
        record_upload_note_whole(&mut *state, bytes);
    }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_batches_record_upload_note_delta(
    state: *mut RecordUploadTrackerPod,
    runs: i32,
    bytes: i64,
) -> u8 {
    if !mut_ptr_ok(state) {
        return 0;
    }
    unsafe {
        record_upload_note_delta(&mut *state, runs, bytes);
    }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_batches_record_upload_reset_period(
    state: *mut RecordUploadTrackerPod,
) -> u8 {
    if !mut_ptr_ok(state) {
        return 0;
    }
    unsafe {
        record_upload_reset_period(&mut *state);
    }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_batches_linearize_fog_color(
    src: *const Vec3Pod,
    capturing: u8,
    storm_tint: *const Vec3Pod,
    storm_flash: *const Vec3Pod,
    srgb_gamma: f32,
    out: *mut Vec4Pod,
) -> u8 {
    if !const_ptr_ok(src)
        || !const_ptr_ok(storm_tint)
        || !const_ptr_ok(storm_flash)
        || !mut_ptr_ok(out)
    {
        return 0;
    }
    if !ranges_disjoint(out, 1, src, 1)
        || !ranges_disjoint(out, 1, storm_tint, 1)
        || !ranges_disjoint(out, 1, storm_flash, 1)
    {
        return 0;
    }
    unsafe {
        *out = linearize_fog_color(*src, capturing != 0, *storm_tint, *storm_flash, srgb_gamma);
    }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_batches_pack_fog(
    fog_on: u8,
    intensity: f32,
    start: f32,
    end: f32,
    out: *mut Vec4Pod,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe {
        *out = pack_fog(fog_on != 0, intensity, start, end);
    }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_batches_vanilla_border_color(
    has_diffuse: u8,
    linear_diffuse: *const Vec3Pod,
    srgb_gamma: f32,
    out: *mut Vec3Pod,
) -> u8 {
    if !const_ptr_ok(linear_diffuse) || !mut_ptr_ok(out) || !ranges_disjoint(out, 1, linear_diffuse, 1)
    {
        return 0;
    }
    unsafe {
        *out = vanilla_border_color(has_diffuse != 0, *linear_diffuse, srgb_gamma);
    }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_batches_pack_pixel_params(
    vp_w: i32,
    vp_h: i32,
    out: *mut Vec3Pod,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe {
        *out = pack_pixel_params(vp_w, vp_h);
    }
    1
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_p19_batches_fill_pass_block(
    blk: *mut u8,
    blk_len: usize,
    inp: *const PassBlockFillIn,
    sun_vp: *const f32,
    sun_vp_len: usize,
    sun_texel: *const f32,
    sun_texel_len: usize,
    sun_range: *const f32,
    sun_range_len: usize,
    sun_dyn: *const f32,
    sun_dyn_len: usize,
    sun_radius: *const f32,
    sun_radius_len: usize,
    cube_lights: *const f32,
    cube_lights_len: usize,
    cube_dyn_page: *const f32,
    cube_dyn_page_len: usize,
    cube_fade: *const f32,
    cube_fade_len: usize,
    shade: *const f32,
    shade_len: usize,
) -> u8 {
    if blk_len < PASS_BYTES || !const_ptr_ok(inp) {
        return 0;
    }
    if !ranges_disjoint(blk, blk_len, inp, 1)
        || !ranges_disjoint(blk, blk_len, sun_vp, sun_vp_len)
        || !ranges_disjoint(blk, blk_len, sun_texel, sun_texel_len)
        || !ranges_disjoint(blk, blk_len, sun_range, sun_range_len)
        || !ranges_disjoint(blk, blk_len, sun_dyn, sun_dyn_len)
        || !ranges_disjoint(blk, blk_len, sun_radius, sun_radius_len)
        || !ranges_disjoint(blk, blk_len, cube_lights, cube_lights_len)
        || !ranges_disjoint(blk, blk_len, cube_dyn_page, cube_dyn_page_len)
        || !ranges_disjoint(blk, blk_len, cube_fade, cube_fade_len)
        || !ranges_disjoint(blk, blk_len, shade, shade_len)
    {
        return 0;
    }
    let (
        Some(blk_s),
        Some(vp_s),
        Some(tex_s),
        Some(rng_s),
        Some(dyn_s),
        Some(rad_s),
        Some(cl_s),
        Some(cdp_s),
        Some(cf_s),
        Some(sh_s),
    ) = (
        unsafe { checked_bytes_mut(blk, blk_len) },
        unsafe { slice_from_raw(sun_vp, sun_vp_len) },
        unsafe { slice_from_raw(sun_texel, sun_texel_len) },
        unsafe { slice_from_raw(sun_range, sun_range_len) },
        unsafe { slice_from_raw(sun_dyn, sun_dyn_len) },
        unsafe { slice_from_raw(sun_radius, sun_radius_len) },
        unsafe { slice_from_raw(cube_lights, cube_lights_len) },
        unsafe { slice_from_raw(cube_dyn_page, cube_dyn_page_len) },
        unsafe { slice_from_raw(cube_fade, cube_fade_len) },
        unsafe { slice_from_raw(shade, shade_len) },
    )
    else {
        return 0;
    };
    u8::from(fill_pass_block_bytes(
        blk_s,
        unsafe { &*inp },
        vp_s,
        tex_s,
        rng_s,
        dyn_s,
        rad_s,
        cl_s,
        cdp_s,
        cf_s,
        sh_s,
    ))
}

// ===========================================================================
// 6. Miri-Safe FFI Roundtrip, Null, Alignment & Aliasing Guard Tests
// ===========================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::MisalignedBuf;
    use cx_core::alloy::renderer_batches::{
        CLASS_CUTOUT, CLASS_OPAQUE, CUT_TERM_CULL, FOOTPRINT_SAND, PARAM_CX_FOOTPRINTS,
        PARAM_CX_ORM, RECORD_WHOLE_OWNERS, SRGB_GAMMA,
    };

    #[test]
    fn ffi_roundtrip_keys_cut_census_and_boundaries() {
        assert_eq!(cxrs_p19_batches_sort_key_of(0, 1, 5), 8197);
        assert_eq!(cxrs_p19_batches_feat_prim_key_of(2, 3, 10), 17);
        let rank = cxrs_p19_batches_blend_rank_of(0, 1, 0, 7, 1, 42);
        let comp = cxrs_p19_batches_blend_comp(rank, 99, 1);
        assert_eq!(cxrs_p19_batches_comp_pos(comp), 99);
        assert_eq!(cxrs_p19_batches_comp_dis(comp), 1);

        let prev = BatchCutKeyPod {
            cls: CLASS_OPAQUE as i32,
            lit: 1,
            vao: 1,
            tex: 1,
            mode: 4,
            ..Default::default()
        };
        let mut next = prev;
        next.no_cull = 1;
        let mut dec = BatchCutDecision::default();
        assert_eq!(unsafe { cxrs_p19_batches_classify_cut(1, &prev, &next, 1, &mut dec) }, 1);
        assert_eq!(dec.should_cut, 1);
        assert_eq!(dec.cull_only_cut, 1);

        let mut counts = [0i64; CUT_TERM_COUNT];
        assert_eq!(
            unsafe { cxrs_p19_batches_apply_cut_census(counts.as_mut_ptr(), counts.len(), dec.reason_mask) },
            1
        );
        assert_eq!(counts[CUT_TERM_CULL], 1);

        let cls = [CLASS_OPAQUE, CLASS_CUTOUT, 2, 3, 4];
        let a2c = [0u8, 1, 0, 0, 0];
        let dec_f = [0u8; 5];
        let sits = [0u8; 5];
        let mut bounds = BatchBoundariesOut::default();
        assert_eq!(
            unsafe {
                cxrs_p19_batches_compute_boundaries(
                    cls.as_ptr(), a2c.as_ptr(), dec_f.as_ptr(), sits.as_ptr(), 5, 1, &mut bounds,
                )
            },
            1
        );
        assert_eq!(bounds.cutout_start, 1);
        assert_eq!(bounds.a2c_start, 1);
        assert_eq!(bounds.opaque_end, 2);
        assert_eq!(bounds.oit_from, 2);
        assert_eq!(bounds.oit_to, 3);
    }

    #[test]
    fn ffi_roundtrip_sort_pack_param_pass_and_uploads() {
        let mut idx = [10, 11, 12, 13];
        let mut key = [1.0f32, 9.0, 5.0, 9.0];
        let mut alpha = [0.1f32, 0.2, 0.3, 0.4];
        let mut sc = [0u64; 4];
        let mut si = [0i32; 4];
        let mut sk = [0.0f32; 4];
        let mut sa = [0.0f32; 4];
        assert_eq!(
            unsafe {
                cxrs_p19_batches_sort_blended_bulk(
                    idx.as_mut_ptr(),
                    key.as_mut_ptr(),
                    alpha.as_mut_ptr(),
                    core::ptr::null_mut(),
                    4,
                    sc.as_mut_ptr(),
                    si.as_mut_ptr(),
                    sk.as_mut_ptr(),
                    sa.as_mut_ptr(),
                    core::ptr::null_mut(),
                )
            },
            1
        );
        assert_eq!(idx, [11, 13, 12, 10]);

        let mut rec = DrawRecordPod::default();
        let st = RecordFrameStatePod {
            has_model: 1,
            alpha: 0.75,
            lit: 1,
            ..Default::default()
        };
        assert_eq!(unsafe { cxrs_p19_batches_write_per_frame(&mut rec, &st, 1, 1) }, 1);
        assert_eq!(unsafe { cxrs_p19_batches_write_per_frame(&mut rec, &st, 1, 0) }, 0);

        let mut row = ParamRowPod::default();
        assert_eq!(unsafe { cxrs_p19_batches_param_row_set(&mut row, PARAM_CX_ORM, 1.0) }, 1);
        assert_eq!(unsafe { cxrs_p19_batches_param_row_set(&mut row, PARAM_CX_FOOTPRINTS, 3.0) }, 1);
        assert_eq!(cxrs_p19_batches_param_ext2_get_orm(row.ext2[1]), 1);
        assert_eq!(cxrs_p19_batches_param_ext2_get_footprints(row.ext2[1]), FOOTPRINT_SAND);

        let mut ru = RecordUploadTrackerPod::default();
        ru.why = cxrs_p19_batches_record_upload_claim(ru.why, RECORD_WHOLE_OWNERS);
        assert_eq!(unsafe { cxrs_p19_batches_record_upload_note_whole(&mut ru, 4096) }, 1);
        assert_eq!(ru.wholes[RECORD_WHOLE_OWNERS as usize], 1);

        let mut blk = [0u8; PASS_BYTES];
        let inp = PassBlockFillIn {
            has_area_diffuse: 1,
            area_diffuse: [1.0, 1.0, 1.0],
            sun_scale: 1.0,
            srgb_gamma: SRGB_GAMMA,
            ..Default::default()
        };
        assert_eq!(
            unsafe {
                cxrs_p19_batches_fill_pass_block(
                    blk.as_mut_ptr(),
                    blk.len(),
                    &inp,
                    core::ptr::null(),
                    0,
                    core::ptr::null(),
                    0,
                    core::ptr::null(),
                    0,
                    core::ptr::null(),
                    0,
                    core::ptr::null(),
                    0,
                    core::ptr::null(),
                    0,
                    core::ptr::null(),
                    0,
                    core::ptr::null(),
                    0,
                    core::ptr::null(),
                    0,
                )
            },
            1
        );
    }

    #[test]
    fn ffi_guards_reject_null_misaligned_and_aliased_pointers() {
        // Null out-pointers rejected cleanly.
        assert_eq!(unsafe { cxrs_p19_batches_estimate_gpu_lod(1, 3, 3, 3, core::ptr::null_mut()) }, 0);
        assert_eq!(unsafe { cxrs_p19_batches_demote_static_step(0, 0, 1, 10, core::ptr::null_mut()) }, 0);
        assert_eq!(unsafe { cxrs_p19_batches_cooling_static_step(0, 0, 0, 1, 10, 0, core::ptr::null_mut()) }, 0);
        assert_eq!(unsafe { cxrs_p19_batches_plan_draw_upload(10, 10, 0, 0, 0, 10, core::ptr::null_mut()) }, 0);
        assert_eq!(unsafe { cxrs_p19_batches_pack_fog(1, 1.0, 0.0, 10.0, core::ptr::null_mut()) }, 0);
        assert_eq!(unsafe { cxrs_p19_batches_pack_pixel_params(100, 100, core::ptr::null_mut()) }, 0);
        assert_eq!(unsafe { cxrs_p19_batches_param_row_set(core::ptr::null_mut(), 1, 1.0) }, 0);
        assert_eq!(unsafe { cxrs_p19_batches_record_upload_note_whole(core::ptr::null_mut(), 1) }, 0);
        assert_eq!(unsafe { cxrs_p19_batches_record_upload_note_delta(core::ptr::null_mut(), 1, 1) }, 0);
        assert_eq!(unsafe { cxrs_p19_batches_record_upload_reset_period(core::ptr::null_mut()) }, 0);

        // Misaligned pointers rejected cleanly under Miri.
        let mut mis = MisalignedBuf::<512>::zeroed();
        assert_eq!(unsafe { cxrs_p19_batches_estimate_gpu_lod(0, 3, 0, 0, mis.mut_ptr()) }, 0);
        assert_eq!(unsafe { cxrs_p19_batches_plan_draw_upload(1, 1, 0, 0, 0, 1, mis.mut_ptr()) }, 0);
        assert_eq!(unsafe { cxrs_p19_batches_param_row_set(mis.mut_ptr(), 1, 0.5) }, 0);
        assert_eq!(unsafe { cxrs_p19_batches_pack_fog(1, 1.0, 0.0, 10.0, mis.mut_ptr()) }, 0);
        assert_eq!(unsafe { cxrs_p19_batches_apply_cut_census(mis.mut_ptr(), CUT_TERM_COUNT, 1) }, 0);

        // Aliasing mutable slices rejected cleanly with zero UB.
        let mut arr = [1u64, 2, 3, 4];
        assert_eq!(unsafe { cxrs_p19_batches_sort_u64_keys(arr.as_mut_ptr(), arr.as_mut_ptr(), 4) }, 0);

        let mut i32s = [1i32, 2, 3, 4];
        assert_eq!(unsafe { cxrs_p19_batches_offset_i32_slice(i32s.as_ptr(), i32s.as_mut_ptr(), 4, 1) }, 0);

        let mut recs = [CullSrcRecPod::default(); 2];
        assert_eq!(unsafe { cxrs_p19_batches_relocate_cull_src(recs.as_ptr(), recs.as_mut_ptr(), 2, 1, 1, 0) }, 0);

        let mut counts = [0i64; CUT_TERM_COUNT];
        assert_eq!(unsafe { cxrs_p19_batches_add_cut_census(counts.as_mut_ptr(), counts.as_ptr(), CUT_TERM_COUNT) }, 0);

        let mut watches = [StaticWatchPod::default(); 2];
        let mut work = [0u64; 2];
        assert_eq!(
            unsafe { cxrs_p19_batches_order_watch_radix(watches.as_ptr(), watches.as_mut_ptr(), work.as_mut_ptr(), 2) },
            0
        );

        let mut dirty = [1i32, 2];
        let mut written = 0usize;
        assert_eq!(
            unsafe {
                cxrs_p19_batches_coalesce_dirty_spans(
                    dirty.as_mut_ptr(),
                    2,
                    10,
                    0,
                    dirty.as_mut_ptr().cast::<DirtySpanPod>(),
                    1,
                    &mut written,
                )
            },
            0
        );
    }
}
