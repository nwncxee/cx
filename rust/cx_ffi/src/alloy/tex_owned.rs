//! Phase 19 Slice 4 (`AlloyTexOwned`) C ABI exports (`cxrs_p19_tex_*`) and Miri-safe
//! alignment/aliasing guard tests for `cx_core::alloy::tex_owned` and
//! `cx_host::services::alloy::owned_textures`.
//!
//! All multi-field structs are returned via `*mut Out` out-pointers for Win64 ABI compliance.

use core::mem::size_of;

use cx_core::alloy::tex_owned::{
    BORROW_KINDS, DdsInfoPod, OwnedCensusSnap, OwnedDrainCountsOut, OwnedDrawOut,
    OwnedDropHandlesCountsOut, OwnedFilterRetireOut, OwnedIndexEntryPod, OwnedReplaceOut,
    OwnedResEntryPod, OwnedSamplerPod, OwnedStatsSnap, OwnedTexMetaPod, OwnedTexStatPod,
    OwnedTransSnap, PackCheckOut, RasterForcedCheckOut, TranscodeDripStepOut, UploadCellCheckOut,
    VK_FMT_UNKNOWN, VkEvictCandidatePod, VkSamplerDescPod, VkTexEntryMetaPod, VkTexStatsSnap,
    content_key_fnv1a, dds_beyond_copy_bytes, dds_chain_bytes_checked, dds_engine_format,
    dds_level_size_checked, dds_prepare_alloc_size, dds_uploadable, engine_levels, engine_sampler,
    raster_validate_forced_unpack, raster_validate_plt_decode, raster_validate_tga_decode,
    raw_bpp_valid, texload_entry_expired, texload_map_fits_dds, texload_map_fits_tga,
    texload_map_reservation, texload_pick_format, texload_png_beats_winner,
    texload_preview_eligible, texload_publish_bytes, texload_raster_tag_offset,
    texload_should_sweep, texload_validate_read_window, transcode_drip_step, validate_grid_cell,
    validate_raster_chain_bounds, validate_solid_bytes, validate_upload_raw_cell, vk_align_level,
    vk_compressed_format, vk_gl_of_handle, vk_handle_of, vk_pack_cell, vk_pack_stride,
    vk_translate_sampler, vk_validate_pack,
};
use cx_host::services::alloy::owned_textures::{
    dds_answers_lookup, dds_answers_put, dds_answers_remove, dds_beyond_counts, dds_note_beyond,
    dds_probe_once, dds_probed_mask, owned_borrow_add, owned_borrow_count_kind,
    owned_borrow_declined, owned_borrow_forget, owned_borrow_has_why,
    owned_borrow_inc_cutout_chains, owned_borrow_inc_empty, owned_borrow_max_tex,
    owned_borrow_pre_ctx, owned_borrow_refreshed, owned_borrow_reset_ledger, owned_borrow_restore,
    owned_borrow_set_max_tex, owned_borrow_set_refreshed, owned_borrow_snapshot,
    owned_borrowed_clear, owned_borrowed_copy_all, owned_borrowed_len, owned_bytes_state_get,
    owned_bytes_state_set, owned_capture_check_cells, owned_census_get, owned_census_set,
    owned_census_settle_check, owned_census_tally, owned_configure_boot, owned_context_lost,
    owned_copy_drain_due, owned_copy_drop_dead_handles, owned_drain_advance, owned_draw,
    owned_drip_tick, owned_evict, owned_evict_if_due, owned_filter_retire, owned_forget,
    owned_fresh_name, owned_get_budget_cfg_mb, owned_get_budget_override, owned_get_drip_frame,
    owned_get_retired, owned_get_stats_snap, owned_get_tex_delete, owned_high_water_check,
    owned_index_clear, owned_index_contains, owned_index_copy_all, owned_index_get, owned_index_len,
    owned_index_set, owned_is_armed, owned_is_engine_held, owned_is_owned, owned_is_single,
    owned_mark_single_adopt, owned_meta_check_warm, owned_meta_clear, owned_meta_copy_all,
    owned_meta_count, owned_meta_remove, owned_meta_set, owned_module_unloaded,
    owned_note_dds_format_result, owned_note_delete_disabled, owned_pending_at,
    owned_pending_handles_contains, owned_pending_handles_len, owned_pending_handles_remove,
    owned_pending_len, owned_pending_remove_range, owned_plt_get, owned_plt_on_reclear,
    owned_plt_set, owned_prepare_drop_dead_handles, owned_record_cache_miss, owned_replace,
    owned_res_clear, owned_res_contains, owned_res_copy_all, owned_res_get, owned_res_len,
    owned_res_set, owned_retire, owned_set_armed, owned_set_budget_cfg_mb,
    owned_set_budget_override, owned_set_drip_frame, owned_set_len, owned_set_retired,
    owned_set_stat, owned_set_add, owned_set_clear, owned_set_copy_all, owned_stand_in_get,
    owned_stand_in_set_black, owned_stand_in_set_white, owned_trans_check_live, owned_trans_enqueue,
    owned_trans_note_done, owned_trans_note_fail, owned_trans_note_stale, owned_trans_release,
    owned_trans_snap, owned_try_stat, owned_warm_commit_cells, owned_warm_resolve_cells,
    vk_alloc_name, vk_attach_device, vk_bytes, vk_clone_entry, vk_commit_evict, vk_commit_restore,
    vk_copy_due_restores, vk_copy_evict_candidates, vk_defer_restore, vk_evict_level, vk_forget, vk_get_meta,
    vk_has, vk_is_wanted, vk_keep_level, vk_kept_label, vk_kept_level, vk_kept_sums, vk_mark_drawn, vk_mark_held, vk_note_refusal, vk_park, vk_park_synthetic,
    vk_parked_len, vk_resident, vk_resident_image, vk_sampler_id_of, vk_seat, vk_seat_synthetic,
    vk_select_evict, vk_set_gen_mips_parked, vk_stats_snap, vk_unpark_synthetic,
};

use crate::{bytes_from_raw, bytes_from_raw_mut, ranges_disjoint};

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
// 1. OwnedTextures Host Lifecycle, Draw, Replace, Retire, Evict & Drain
// ===========================================================================

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_configure_boot(
    armed: u8,
    bcn_wanted: u8,
    trans_budget: i32,
    budget_cfg_mb: i32,
    single: u8,
    tex_delete: i32,
    handle_drop: u8,
) {
    owned_configure_boot(
        armed != 0,
        bcn_wanted != 0,
        trans_budget,
        budget_cfg_mb,
        single != 0,
        tex_delete,
        handle_drop != 0,
    );
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_is_armed() -> u8 {
    u8::from(owned_is_armed())
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_set_armed(on: u8) -> u8 {
    u8::from(owned_set_armed(on != 0))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_is_single() -> u8 {
    u8::from(owned_is_single())
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_is_owned(name: i32) -> u8 {
    u8::from(owned_is_owned(name))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tex_draw(engine_tid: i32, out: *mut OwnedDrawOut) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    let res = owned_draw(engine_tid);
    unsafe {
        *out = res;
    }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tex_replace(
    key: u64,
    etid: i32,
    owned: u32,
    bytes: i64,
    preserve_idle: u8,
    out: *mut OwnedReplaceOut,
) -> u8 {
    let res = owned_replace(key, etid, owned, bytes, preserve_idle != 0);
    if mut_ptr_ok(out) {
        unsafe {
            *out = res;
        }
        1
    } else if out.is_null() {
        1
    } else {
        0
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_fresh_name(name: u32) -> u8 {
    u8::from(owned_fresh_name(name))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_forget(name: u32) {
    owned_forget(name);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_mark_single_adopt(old_etid: u32, new_dst: u32, on_vulkan: u8) {
    owned_mark_single_adopt(old_etid, new_dst, on_vulkan != 0);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_is_engine_held(name: u32) -> u8 {
    u8::from(owned_is_engine_held(name))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_set_stat(owned: u32, has_stat: u8, holes: f32, graded: f32) {
    owned_set_stat(owned, has_stat != 0, holes, graded);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tex_try_stat(tid: i32, out: *mut OwnedTexStatPod) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    match owned_try_stat(tid) {
        Some(st) => {
            unsafe {
                *out = st;
            }
            1
        }
        None => 0,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tex_filter_retire(
    names: *const u32,
    n: usize,
    on_vulkan: u8,
    pass_out: *mut u32,
    pass_cap: usize,
    scrub_out: *mut u32,
    scrub_cap: usize,
    out: *mut OwnedFilterRetireOut,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    if pass_cap > 0 && !ranges_disjoint(names, n, pass_out, pass_cap) {
        return 0;
    }
    if scrub_cap > 0 && !ranges_disjoint(names, n, scrub_out, scrub_cap) {
        return 0;
    }
    if pass_cap > 0 && scrub_cap > 0 && !ranges_disjoint(pass_out, pass_cap, scrub_out, scrub_cap) {
        return 0;
    }
    let Some(name_slice) = (unsafe { slice_from_raw(names, n) }) else {
        return 0;
    };
    let pass_slice = if pass_out.is_null() || pass_cap == 0 {
        None
    } else {
        match unsafe { slice_from_raw_mut(pass_out, pass_cap) } {
            Some(s) => Some(s),
            None => return 0,
        }
    };
    let scrub_slice = if scrub_out.is_null() || scrub_cap == 0 {
        None
    } else {
        match unsafe { slice_from_raw_mut(scrub_out, scrub_cap) } {
            Some(s) => Some(s),
            None => return 0,
        }
    };
    let res = owned_filter_retire(name_slice, on_vulkan != 0, pass_slice, scrub_slice);
    unsafe {
        *out = res;
    }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tex_retire(names: *const u32, n: usize, on_vulkan: u8) -> u8 {
    let Some(name_slice) = (unsafe { slice_from_raw(names, n) }) else {
        return 0;
    };
    owned_retire(name_slice, on_vulkan != 0);
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_evict(external_budget: i64) -> u32 {
    owned_evict(external_budget)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_evict_if_due(external_budget: i64) -> u32 {
    owned_evict_if_due(external_budget)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tex_prepare_drop_handles(
    out: *mut OwnedDropHandlesCountsOut,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    let res = owned_prepare_drop_dead_handles();
    unsafe {
        *out = res;
    }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tex_copy_drop_handles(
    pending_out: *mut u32,
    pending_cap: usize,
    handles_out: *mut u32,
    handles_cap: usize,
    forget_out: *mut u32,
    forget_cap: usize,
) -> u8 {
    if !ranges_disjoint(pending_out, pending_cap, handles_out, handles_cap)
        || !ranges_disjoint(pending_out, pending_cap, forget_out, forget_cap)
        || !ranges_disjoint(handles_out, handles_cap, forget_out, forget_cap)
    {
        return 0;
    }
    let Some(ps) = (unsafe { slice_from_raw_mut(pending_out, pending_cap) }) else {
        return 0;
    };
    let Some(hs) = (unsafe { slice_from_raw_mut(handles_out, handles_cap) }) else {
        return 0;
    };
    let Some(fs) = (unsafe { slice_from_raw_mut(forget_out, forget_cap) }) else {
        return 0;
    };
    owned_copy_drop_dead_handles(ps, hs, fs);
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tex_drain_advance(out: *mut OwnedDrainCountsOut) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    let res = owned_drain_advance();
    unsafe {
        *out = res;
    }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tex_copy_drain_due(
    due_out: *mut u32,
    due_cap: usize,
    due_vk_out: *mut u32,
    due_vk_cap: usize,
) -> u8 {
    if !ranges_disjoint(due_out, due_cap, due_vk_out, due_vk_cap) {
        return 0;
    }
    let Some(ds) = (unsafe { slice_from_raw_mut(due_out, due_cap) }) else {
        return 0;
    };
    let Some(vs) = (unsafe { slice_from_raw_mut(due_vk_out, due_vk_cap) }) else {
        return 0;
    };
    owned_copy_drain_due(ds, vs);
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_module_unloaded() {
    owned_module_unloaded();
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_context_lost() {
    owned_context_lost();
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_drip_tick() -> i32 {
    owned_drip_tick()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_get_drip_frame() -> i32 {
    owned_get_drip_frame()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_set_drip_frame(frame: i32) {
    owned_set_drip_frame(frame);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_get_retired() -> i64 {
    owned_get_retired()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_set_retired(val: i64) {
    owned_set_retired(val);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_high_water_check() -> u8 {
    u8::from(owned_high_water_check())
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tex_get_stats_snap(out: *mut OwnedStatsSnap) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    let s = owned_get_stats_snap();
    unsafe {
        *out = s;
    }
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_get_budget_override() -> i64 {
    owned_get_budget_override()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_set_budget_override(bytes: i64) {
    owned_set_budget_override(bytes);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_get_budget_cfg_mb() -> i32 {
    owned_get_budget_cfg_mb()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_set_budget_cfg_mb(mb: i32) {
    owned_set_budget_cfg_mb(mb);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_get_tex_delete() -> i32 {
    owned_get_tex_delete()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_note_delete_disabled() -> u8 {
    u8::from(owned_note_delete_disabled())
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tex_note_dds_fmt_result(
    ok: u8,
    out_uploads: *mut i64,
    out_failed: *mut i64,
) -> u8 {
    if (!out_uploads.is_null() && !out_uploads.is_aligned())
        || (!out_failed.is_null() && !out_failed.is_aligned())
    {
        return 0;
    }
    let (u, f) = owned_note_dds_format_result(ok != 0);
    if !out_uploads.is_null() {
        unsafe {
            *out_uploads = u;
        }
    }
    if !out_failed.is_null() {
        unsafe {
            *out_failed = f;
        }
    }
    1
}

// ===========================================================================
// 2. Warm Metadata, Borrow Ledger, Stand-In, PLT, Transcode & Census
// ===========================================================================

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tex_meta_set(k0: u64, meta: *const OwnedTexMetaPod) -> u8 {
    if !const_ptr_ok(meta) {
        return 0;
    }
    owned_meta_set(k0, unsafe { *meta });
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_meta_remove(k0: u64) {
    owned_meta_remove(k0);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_meta_clear() {
    owned_meta_clear();
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_meta_count() -> i32 {
    owned_meta_count()
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tex_meta_check_warm(
    k0: u64,
    now_rt: u16,
    now_r0: u32,
    now_r1: u32,
    now_r2: u32,
    now_r3: u32,
    out: *mut OwnedTexMetaPod,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    match owned_meta_check_warm(k0, now_rt, now_r0, now_r1, now_r2, now_r3) {
        Some(m) => {
            unsafe {
                *out = m;
            }
            1
        }
        None => 0,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tex_capture_check_cells(cells: *const u32, n: usize) -> u8 {
    let Some(s) = (unsafe { slice_from_raw(cells, n) }) else {
        return 0;
    };
    u8::from(owned_capture_check_cells(s))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tex_warm_resolve_cells(
    k0: u64,
    nx: i32,
    ny: i32,
    out_names: *mut u32,
    out_cap: usize,
) -> i32 {
    let Some(s) = (unsafe { slice_from_raw_mut(out_names, out_cap) }) else {
        return 0;
    };
    owned_warm_resolve_cells(k0, nx, ny, s)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tex_warm_commit_cells(
    k0: u64,
    names: *const u32,
    n: usize,
) -> u8 {
    let Some(s) = (unsafe { slice_from_raw(names, n) }) else {
        return 0;
    };
    owned_warm_commit_cells(k0, s);
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_record_cache_miss() {
    owned_record_cache_miss();
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_borrow_declined(etid: i32, why: u8) {
    owned_borrow_declined(etid, why);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_borrow_forget(tid: i32) {
    owned_borrow_forget(tid);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_borrow_add(tid: i32) -> u8 {
    u8::from(owned_borrow_add(tid))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_borrow_count(kind: i32) -> i64 {
    owned_borrow_count_kind(kind)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_borrow_has_why(etid: i32) -> u8 {
    u8::from(owned_borrow_has_why(etid))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_borrow_pre_ctx() -> i32 {
    owned_borrow_pre_ctx()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_borrow_refreshed() -> u8 {
    u8::from(owned_borrow_refreshed())
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_borrow_set_refreshed(v: u8) {
    owned_borrow_set_refreshed(v != 0);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_borrow_max_tex() -> i32 {
    owned_borrow_max_tex()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_borrow_set_max_tex(v: i32) {
    owned_borrow_set_max_tex(v);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_borrow_inc_empty() -> i64 {
    owned_borrow_inc_empty()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_borrow_inc_cutout_chains() -> i64 {
    owned_borrow_inc_cutout_chains()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_borrow_reset() {
    owned_borrow_reset_ledger();
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tex_borrow_snapshot(
    counts_out: *mut i64,
    scalars_out: *mut i64,
    why_tids_out: *mut i32,
    why_kinds_out: *mut u8,
    why_cap: usize,
) -> usize {
    if !mut_ptr_ok(counts_out) || !mut_ptr_ok(scalars_out) {
        return 0;
    }
    if !ranges_disjoint(counts_out, BORROW_KINDS, scalars_out, 5)
        || !ranges_disjoint(why_tids_out, why_cap, why_kinds_out, why_cap)
    {
        return 0;
    }
    let Some(tids) = (unsafe { slice_from_raw_mut(why_tids_out, why_cap) }) else {
        return 0;
    };
    let Some(kinds) = (unsafe { checked_bytes_mut(why_kinds_out, why_cap) }) else {
        return 0;
    };
    let mut counts = [0i64; BORROW_KINDS];
    let mut scalars = [0i64; 5];
    let total = owned_borrow_snapshot(&mut counts, &mut scalars, tids, kinds);
    unsafe {
        core::ptr::copy_nonoverlapping(counts.as_ptr(), counts_out, BORROW_KINDS);
        core::ptr::copy_nonoverlapping(scalars.as_ptr(), scalars_out, 5);
    }
    total
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tex_borrow_restore(
    counts: *const i64,
    scalars: *const i64,
    why_tids: *const i32,
    why_kinds: *const u8,
    why_len: usize,
) -> u8 {
    if !const_ptr_ok(counts) || !const_ptr_ok(scalars) {
        return 0;
    }
    let Some(tids) = (unsafe { slice_from_raw(why_tids, why_len) }) else {
        return 0;
    };
    let Some(kinds) = (unsafe { checked_bytes(why_kinds, why_len) }) else {
        return 0;
    };
    let mut c_arr = [0i64; BORROW_KINDS];
    let mut s_arr = [0i64; 5];
    unsafe {
        core::ptr::copy_nonoverlapping(counts, c_arr.as_mut_ptr(), BORROW_KINDS);
        core::ptr::copy_nonoverlapping(scalars, s_arr.as_mut_ptr(), 5);
    }
    owned_borrow_restore(&c_arr, &s_arr, tids, kinds);
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tex_stand_in_get(out_white: *mut u32, out_black: *mut u32) -> u8 {
    if (!out_white.is_null() && !out_white.is_aligned())
        || (!out_black.is_null() && !out_black.is_aligned())
    {
        return 0;
    }
    let (w, b) = owned_stand_in_get();
    if !out_white.is_null() {
        unsafe {
            *out_white = w;
        }
    }
    if !out_black.is_null() {
        unsafe {
            *out_black = b;
        }
    }
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_stand_in_set_white(t: u32) {
    owned_stand_in_set_white(t);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_stand_in_set_black(t: u32) {
    owned_stand_in_set_black(t);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tex_plt_on_reclear(out_forced: *mut i64) -> u8 {
    if !out_forced.is_null() && !out_forced.is_aligned() {
        return 0;
    }
    let (forced, should_log) = owned_plt_on_reclear();
    if !out_forced.is_null() {
        unsafe {
            *out_forced = forced;
        }
    }
    u8::from(should_log)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tex_plt_get(out_forced: *mut i64, out_diag: *mut i32) -> u8 {
    if (!out_forced.is_null() && !out_forced.is_aligned())
        || (!out_diag.is_null() && !out_diag.is_aligned())
    {
        return 0;
    }
    let (f, d) = owned_plt_get();
    if !out_forced.is_null() {
        unsafe {
            *out_forced = f;
        }
    }
    if !out_diag.is_null() {
        unsafe {
            *out_diag = d;
        }
    }
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_plt_set(forced: i64, diag_left: i32) {
    owned_plt_set(forced, diag_left);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tex_trans_snap(out: *mut OwnedTransSnap) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    let s = owned_trans_snap();
    unsafe {
        *out = s;
    }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tex_trans_enqueue(
    key: u64,
    w: i32,
    h: i32,
    pixel_len: i64,
    out_ctx: *mut i32,
) -> u8 {
    if !out_ctx.is_null() && !out_ctx.is_aligned() {
        return 0;
    }
    let (ok, ctx) = owned_trans_enqueue(key, w, h, pixel_len);
    if !out_ctx.is_null() {
        unsafe {
            *out_ctx = ctx;
        }
    }
    u8::from(ok)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_trans_release(key: u64, job_ctx: i32, pixel_len: i64) {
    owned_trans_release(key, job_ctx, pixel_len);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_trans_check_live(key: u64, job_ctx: i32, src_owned: u32) -> u8 {
    u8::from(owned_trans_check_live(key, job_ctx, src_owned))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_trans_note_stale() {
    owned_trans_note_stale();
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tex_trans_note_fail(out_fails: *mut i32) -> u8 {
    if !out_fails.is_null() && !out_fails.is_aligned() {
        return 0;
    }
    let (fails, disabled) = owned_trans_note_fail();
    if !out_fails.is_null() {
        unsafe {
            *out_fails = fails;
        }
    }
    u8::from(disabled)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_trans_note_done(raw_bytes: i64, compressed_bytes: i64, chained: u8) {
    owned_trans_note_done(raw_bytes, compressed_bytes, chained != 0);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tex_trans_drip_step(
    spent: i32,
    budget: i32,
    stale: i32,
    is_live: u8,
    out: *mut TranscodeDripStepOut,
) -> u8 {
    if !mut_ptr_ok(out) || spent < 0 || stale < 0 || spent == i32::MAX || stale == i32::MAX {
        return 0;
    }
    let res = transcode_drip_step(spent, budget, stale, is_live != 0);
    unsafe {
        *out = res;
    }
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_census_tally(
    bcn: u8,
    bytes: i64,
    trans_saved: i64,
    grid_n: i32,
    cell: i32,
) {
    owned_census_tally(bcn != 0, bytes, trans_saved, grid_n, cell);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tex_census_settle_check(out: *mut OwnedCensusSnap) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    match owned_census_settle_check() {
        Some(snap) => {
            unsafe {
                *out = snap;
            }
            1
        }
        None => 0,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tex_census_get(out: *mut OwnedCensusSnap) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    let s = owned_census_get();
    unsafe {
        *out = s;
    }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tex_census_set(snap: *const OwnedCensusSnap) -> u8 {
    if !const_ptr_ok(snap) {
        return 0;
    }
    owned_census_set(unsafe { *snap });
    1
}

// ===========================================================================
// 3. OwnedTextures Table Adapters (SelfCheck / SelfCheckCache View Backing)
// ===========================================================================

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_res_len() -> usize {
    owned_res_len()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_res_clear() {
    owned_res_clear();
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_res_contains(key: u64) -> u8 {
    u8::from(owned_res_contains(key))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tex_res_get(key: u64, out: *mut OwnedResEntryPod) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    match owned_res_get(key) {
        Some(e) => {
            unsafe {
                *out = e;
            }
            1
        }
        None => 0,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tex_res_set(entry: *const OwnedResEntryPod) -> u8 {
    if !const_ptr_ok(entry) {
        return 0;
    }
    owned_res_set(unsafe { *entry });
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tex_res_copy_all(
    out: *mut OwnedResEntryPod,
    cap: usize,
) -> usize {
    let Some(s) = (unsafe { slice_from_raw_mut(out, cap) }) else {
        return 0;
    };
    owned_res_copy_all(s)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_index_len() -> usize {
    owned_index_len()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_index_clear() {
    owned_index_clear();
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_index_contains(etid: i32) -> u8 {
    u8::from(owned_index_contains(etid))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tex_index_get(etid: i32, out_key: *mut u64) -> u8 {
    if !mut_ptr_ok(out_key) {
        return 0;
    }
    match owned_index_get(etid) {
        Some(k) => {
            unsafe {
                *out_key = k;
            }
            1
        }
        None => 0,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_index_set(etid: i32, key: u64) {
    owned_index_set(etid, key);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tex_index_copy_all(
    out: *mut OwnedIndexEntryPod,
    cap: usize,
) -> usize {
    let Some(s) = (unsafe { slice_from_raw_mut(out, cap) }) else {
        return 0;
    };
    owned_index_copy_all(s)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_owned_set_len() -> usize {
    owned_set_len()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_owned_set_clear() {
    owned_set_clear();
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_owned_set_add(name: u32) -> u8 {
    u8::from(owned_set_add(name))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tex_owned_set_copy_all(out: *mut u32, cap: usize) -> usize {
    let Some(s) = (unsafe { slice_from_raw_mut(out, cap) }) else {
        return 0;
    };
    owned_set_copy_all(s)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_borrowed_len() -> usize {
    owned_borrowed_len()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_borrowed_clear() {
    owned_borrowed_clear();
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tex_borrowed_copy_all(out: *mut i32, cap: usize) -> usize {
    let Some(s) = (unsafe { slice_from_raw_mut(out, cap) }) else {
        return 0;
    };
    owned_borrowed_copy_all(s)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_pending_len() -> usize {
    owned_pending_len()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_pending_at(idx: usize) -> u32 {
    owned_pending_at(idx).unwrap_or(0)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_pending_remove_range(start: usize, count: usize) {
    owned_pending_remove_range(start, count);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_pending_handles_len() -> usize {
    owned_pending_handles_len()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_pending_handles_contains(name: u32) -> u8 {
    u8::from(owned_pending_handles_contains(name))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_pending_handles_remove(name: u32) {
    owned_pending_handles_remove(name);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tex_bytes_state_get(
    out_total: *mut i64,
    out_idle: *mut i64,
    out_evict_due: *mut u8,
    out_flush_all: *mut u8,
) -> u8 {
    if !mut_ptr_ok(out_total)
        || !mut_ptr_ok(out_idle)
        || out_evict_due.is_null()
        || out_flush_all.is_null()
    {
        return 0;
    }
    let (t, i, ev, fl) = owned_bytes_state_get();
    unsafe {
        *out_total = t;
        *out_idle = i;
        *out_evict_due = u8::from(ev);
        *out_flush_all = u8::from(fl);
    }
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_bytes_state_set(
    total: i64,
    idle: i64,
    evict_due: u8,
    flush_all: u8,
) {
    owned_bytes_state_set(total, idle, evict_due != 0, flush_all != 0);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tex_meta_copy_all(
    keys_out: *mut u64,
    metas_out: *mut OwnedTexMetaPod,
    cap: usize,
) -> usize {
    if !ranges_disjoint(keys_out, cap, metas_out, cap) {
        return 0;
    }
    let Some(ks) = (unsafe { slice_from_raw_mut(keys_out, cap) }) else {
        return 0;
    };
    let Some(ms) = (unsafe { slice_from_raw_mut(metas_out, cap) }) else {
        return 0;
    };
    owned_meta_copy_all(ks, ms)
}

// ===========================================================================
// 4. Pure Core Exports — Content Key, DDS, Upload, TexLoad & RasterReader
// ===========================================================================

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tex_content_key(
    name: *const u8,
    name_len: usize,
    schemes: *const i32,
    scheme_len: usize,
    cell: u32,
) -> u64 {
    let Some(nm) = (unsafe { checked_bytes(name, name_len) }) else {
        return 0;
    };
    let Some(sch) = (unsafe { slice_from_raw(schemes, scheme_len) }) else {
        return 0;
    };
    content_key_fnv1a(nm, sch, cell)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_validate_grid_cell(nx: i32, ny: i32, cell: i32) -> u8 {
    u8::from(validate_grid_cell(nx, ny, cell))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_dds_engine_format(fi: i32) -> u32 {
    dds_engine_format(fi)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_dds_uploadable(fmt: u8, owns_uploads: u8, probed_mask: i32) -> u8 {
    dds_uploadable(fmt, owns_uploads != 0, probed_mask)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_dds_level_size(w: i32, h: i32, channels: i32) -> i64 {
    dds_level_size_checked(w, h, channels)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_dds_chain_bytes(w: i32, h: i32, levels: i32, channels: i32) -> i64 {
    dds_chain_bytes_checked(w, h, levels, channels)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_dds_prepare_alloc_size(chain_bytes: i64, prefix_bytes: i32) -> i64 {
    dds_prepare_alloc_size(chain_bytes, prefix_bytes)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_dds_beyond_copy_bytes(
    for_unpack: u8,
    faces: i32,
    chain_bytes: i64,
    face_stride: i64,
    level0: i32,
    data_offset: i32,
    raw_len: usize,
    prefix_bytes: i32,
) -> i64 {
    dds_beyond_copy_bytes(
        for_unpack != 0,
        faces,
        chain_bytes,
        face_stride,
        level0,
        data_offset,
        raw_len,
        prefix_bytes,
    )
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tex_engine_sampler(
    clamp: i32,
    linear: u8,
    mip: u8,
    out: *mut OwnedSamplerPod,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    let s = engine_sampler(clamp, linear != 0, mip != 0);
    unsafe {
        *out = s;
    }
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_engine_levels(w: i32, h: i32) -> i32 {
    engine_levels(w, h)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_raw_bpp_valid(bpp: i32) -> u8 {
    u8::from(raw_bpp_valid(bpp))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tex_validate_upload_raw_cell(
    w: i32,
    h: i32,
    nx: i32,
    ny: i32,
    cell: i32,
    bpp: i32,
    max_tex: i32,
    mip: u8,
    out: *mut UploadCellCheckOut,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    let res = validate_upload_raw_cell(w, h, nx, ny, cell, bpp, max_tex, mip != 0);
    unsafe {
        *out = res;
    }
    res.ok
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_validate_raster_chain(
    w: i32,
    h: i32,
    levels: i32,
    level0_len: usize,
    chain_bytes: i64,
) -> i64 {
    validate_raster_chain_bounds(w, h, levels, level0_len, chain_bytes)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_validate_solid_bytes(w: i32, h: i32, max_tex: i32) -> i32 {
    validate_solid_bytes(w, h, max_tex)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_load_pick_format(k0: i32, k1: i32, k2: i32, k3: i32) -> i32 {
    texload_pick_format(k0, k1, k2, k3)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_load_png_beats_winner(
    win_rt: u16,
    win_kind: i32,
    win_r2: u32,
    png_kind: i32,
    png_r2: u32,
) -> u8 {
    u8::from(texload_png_beats_winner(
        win_rt, win_kind, win_r2, png_kind, png_r2,
    ))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_load_map_reservation(stored: i32, budget: i32) -> i32 {
    texload_map_reservation(stored, budget)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_load_map_fits_dds(
    faces: i32,
    chain_bytes: i64,
    limit: i32,
    prefix_bytes: i32,
) -> u8 {
    u8::from(texload_map_fits_dds(faces, chain_bytes, limit, prefix_bytes))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_load_map_fits_tga(w: i32, h: i32, px: i32, limit: i32) -> u8 {
    u8::from(texload_map_fits_tga(w, h, px, limit))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_load_preview_eligible(
    kind: u8,
    compressed: u8,
    stored_size: i32,
    side: i32,
) -> u8 {
    u8::from(texload_preview_eligible(
        kind,
        compressed != 0,
        stored_size,
        side,
    ))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_load_validate_read_window(
    file_len: i64,
    offset: i64,
    stored_size: i32,
) -> i32 {
    texload_validate_read_window(file_len, offset, stored_size)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_load_raster_tag_offset(w: i32, h: i32, bpp: i32) -> i32 {
    texload_raster_tag_offset(w, h, bpp)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_load_publish_bytes(
    is_tga: u8,
    tga_bytes: i64,
    prefix_bytes: i32,
    chain_bytes: i64,
) -> i64 {
    texload_publish_bytes(is_tga != 0, tga_bytes, prefix_bytes, chain_bytes)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_load_should_sweep(held: i64, count: i32, drip: i64) -> u8 {
    texload_should_sweep(held, count, drip)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_load_entry_expired(
    over_budget: u8,
    drip: i64,
    entry_drip: i64,
) -> u8 {
    u8::from(texload_entry_expired(over_budget != 0, drip, entry_drip))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_raster_validate_tga_decode(
    w: i32,
    h: i32,
    px: i32,
    dst_len: usize,
) -> i64 {
    raster_validate_tga_decode(w, h, px, dst_len)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_raster_validate_plt_decode(
    pairs_len: usize,
    palette_len: usize,
    rows_len: usize,
    dst_len: usize,
) -> u8 {
    u8::from(raster_validate_plt_decode(
        pairs_len,
        palette_len,
        rows_len,
        dst_len,
    ))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tex_raster_validate_forced_unpack(
    container: i32,
    fmt: u8,
    dw: i32,
    dh: i32,
    parsed: u8,
    cube: u8,
    parsed_faces: i32,
    face_stride: i64,
    level0_hdr: i32,
    eng_sz: i32,
    out: *mut RasterForcedCheckOut,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    let res = raster_validate_forced_unpack(
        container,
        fmt,
        dw,
        dh,
        parsed != 0,
        cube != 0,
        parsed_faces,
        face_stride,
        level0_hdr,
        eng_sz,
    );
    unsafe {
        *out = res;
    }
    res.ok
}

// ===========================================================================
// 5. DdsReader.Formats Host Exports
// ===========================================================================

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tex_dds_answers_put(ptr: usize, info: *const DdsInfoPod) -> u8 {
    if !const_ptr_ok(info) {
        return 0;
    }
    dds_answers_put(ptr, unsafe { *info });
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tex_dds_answers_lookup(
    ptr: usize,
    out: *mut DdsInfoPod,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    match dds_answers_lookup(ptr) {
        Some(i) => {
            unsafe {
                *out = i;
            }
            1
        }
        None => 0,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_dds_answers_remove(ptr: usize) {
    dds_answers_remove(ptr);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tex_dds_probe_once(out_mask: *mut i32) -> u8 {
    if !out_mask.is_null() && !out_mask.is_aligned() {
        return 0;
    }
    let (mask, probed_now) = dds_probe_once();
    if !out_mask.is_null() {
        unsafe {
            *out_mask = mask;
        }
    }
    u8::from(probed_now)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_dds_probed_mask() -> i32 {
    dds_probed_mask()
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tex_dds_note_beyond(
    accepted: u8,
    out_beyond: *mut i64,
    out_refused: *mut i64,
) -> u8 {
    if (!out_beyond.is_null() && !out_beyond.is_aligned())
        || (!out_refused.is_null() && !out_refused.is_aligned())
    {
        return 0;
    }
    let (b, r) = dds_note_beyond(accepted != 0);
    if !out_beyond.is_null() {
        unsafe {
            *out_beyond = b;
        }
    }
    if !out_refused.is_null() {
        unsafe {
            *out_refused = r;
        }
    }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tex_dds_beyond_counts(
    out_beyond: *mut i64,
    out_refused: *mut i64,
) -> u8 {
    if !mut_ptr_ok(out_beyond) || !mut_ptr_ok(out_refused) {
        return 0;
    }
    let (b, r) = dds_beyond_counts();
    unsafe {
        *out_beyond = b;
        *out_refused = r;
    }
    1
}

// ===========================================================================
// 6. VkTextures Host & Pure Core Exports
// ===========================================================================

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_vk_attach_device() {
    vk_attach_device();
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_vk_alloc_name() -> u32 {
    vk_alloc_name()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_vk_handle_of(gl: u32) -> u64 {
    vk_handle_of(gl)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_vk_gl_of_handle(handle: u64) -> u32 {
    vk_gl_of_handle(handle)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_vk_align_level(n: i64) -> i64 {
    if n < 0 || n > cx_core::alloy::tex_owned::MAX_BUDGET_BYTES {
        return 0;
    }
    vk_align_level(n)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_vk_compressed_format(gl_fmt: u32) -> u8 {
    vk_compressed_format(gl_fmt)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tex_vk_translate_sampler(
    min: i32,
    mag: i32,
    wrap_s: i32,
    wrap_t: i32,
    aniso: f32,
    out: *mut VkSamplerDescPod,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    let s = vk_translate_sampler(min, mag, wrap_s, wrap_t, aniso);
    unsafe {
        *out = s;
    }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tex_vk_pack_stride(
    channels: i32,
    nibbles: u8,
    out_fmt: *mut u8,
) -> i32 {
    let (px, fmt) = vk_pack_stride(channels, nibbles != 0);
    if !out_fmt.is_null() {
        unsafe {
            *out_fmt = fmt;
        }
    }
    px as i32
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tex_vk_validate_pack(
    row_pixels: i32,
    x0: i32,
    y0: i32,
    w: i32,
    h: i32,
    channels: i32,
    nibbles: u8,
    has_src: u8,
    src_len: usize,
    dst_len: usize,
    out: *mut PackCheckOut,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    let res = vk_validate_pack(
        row_pixels,
        x0,
        y0,
        w,
        h,
        channels,
        nibbles != 0,
        has_src != 0,
        src_len,
        dst_len,
    );
    unsafe {
        *out = res;
    }
    res.ok
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tex_vk_pack_cell(
    src: *const u8,
    src_len: usize,
    row_pixels: i32,
    x0: i32,
    y0: i32,
    w: i32,
    h: i32,
    channels: i32,
    nibbles: u8,
    dst: *mut u8,
    dst_len: usize,
) -> u8 {
    if !ranges_disjoint(src, src_len, dst, dst_len) {
        return VK_FMT_UNKNOWN;
    }
    let Some(s) = (unsafe { checked_bytes(src, src_len) }) else {
        return VK_FMT_UNKNOWN;
    };
    let Some(d) = (unsafe { checked_bytes_mut(dst, dst_len) }) else {
        return VK_FMT_UNKNOWN;
    };
    vk_pack_cell(s, row_pixels, x0, y0, w, h, channels, nibbles != 0, d)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tex_vk_seat(
    entry: *const VkTexEntryMetaPod,
    mutated: u8,
    count_mirrored: u8,
) -> u8 {
    if !const_ptr_ok(entry) {
        return 0;
    }
    vk_seat(unsafe { *entry }, mutated != 0, count_mirrored != 0);
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tex_vk_park(
    entry: *const VkTexEntryMetaPod,
    count_refusal: u8,
    label: *const u8,
    label_len: usize,
) -> u8 {
    if !const_ptr_ok(entry) {
        return 0;
    }
    vk_park(unsafe { *entry }, count_refusal != 0, unsafe { bytes_from_raw(label, label_len) });
    1
}

/// Keeps a level of a texture that waits for room. 0 when it does not wait, or there is no memory.
///
/// # Safety
/// `texels` is readable for `len` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tex_vk_keep_level(gl: u32, level: i32, texels: *const u8, len: usize) -> u8 {
    // SAFETY: the caller's.
    let texels = unsafe { bytes_from_raw(texels, len) };
    usize::try_from(level).is_ok_and(|l| vk_keep_level(gl, l, texels)).into()
}

/// Room for `bytes` of a victim's level, until the eviction is committed; null where there is no memory.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_vk_evict_level(gl: u32, mips: i32, level: i32, bytes: i64) -> *mut u8 {
    match (usize::try_from(mips), usize::try_from(level), usize::try_from(bytes)) {
        (Ok(m), Ok(l), Ok(n)) => vk_evict_level(gl, m, l, n),
        _ => core::ptr::null_mut(),
    }
}

/// A level kept for `gl` and its length; null for one that never came.
///
/// # Safety
/// `len` has room for one number.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tex_vk_kept_level(gl: u32, level: i32, len: *mut usize) -> *const u8 {
    let (at, n) = usize::try_from(level).map_or((core::ptr::null(), 0), |l| vk_kept_level(gl, l));
    // SAFETY: the caller's.
    unsafe { len.write(n) };
    at
}

/// The label of a texture that waits, up to `cap` bytes of it: its length, or -1 when no texels are kept for `gl`.
///
/// # Safety
/// `out` has room for `cap` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tex_vk_kept_label(gl: u32, out: *mut u8, cap: usize) -> i32 {
    // SAFETY: the caller's.
    let out = unsafe { bytes_from_raw_mut(out, cap) };
    vk_kept_label(gl, out).map_or(-1, |n| n as i32)
}

/// The bytes kept for all that wait; how many names they are kept under into `names`.
///
/// # Safety
/// `names` has room for one number.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tex_vk_kept_sums(names: *mut i32) -> i64 {
    let (bytes, n) = vk_kept_sums();
    // SAFETY: the caller's.
    unsafe { names.write(n as i32) };
    bytes as i64
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_vk_park_synthetic(gl: u32) {
    vk_park_synthetic(gl);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_vk_seat_synthetic(gl: u32, image_id: u32) {
    vk_seat_synthetic(gl, image_id);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_vk_unpark_synthetic(gl: u32) {
    vk_unpark_synthetic(gl);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tex_vk_forget(
    gl: u32,
    out_unbind_handle: *mut u32,
    out_destroy_image: *mut u32,
) -> u8 {
    if !mut_ptr_ok(out_unbind_handle) || !mut_ptr_ok(out_destroy_image) {
        return 0;
    }
    let (found, h, img) = vk_forget(gl);
    unsafe {
        *out_unbind_handle = h;
        *out_destroy_image = img;
    }
    u8::from(found)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_vk_has(gl: u32) -> u8 {
    u8::from(vk_has(gl))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_vk_resident(gl: u32) -> u8 {
    u8::from(vk_resident(gl))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_vk_bytes(gl: u32) -> i64 {
    vk_bytes(gl)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tex_vk_get_meta(gl: u32, out: *mut VkTexEntryMetaPod) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    match vk_get_meta(gl) {
        Some(m) => {
            unsafe {
                *out = m;
            }
            1
        }
        None => 0,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tex_vk_mark_drawn(
    gl: u32,
    has_dev: u8,
    frame: i64,
    out_image_id: *mut u32,
    out_handle: *mut u32,
) -> u8 {
    if !mut_ptr_ok(out_image_id) || !mut_ptr_ok(out_handle) {
        return 0;
    }
    let (found, img, h) = vk_mark_drawn(gl, has_dev != 0, frame);
    unsafe {
        *out_image_id = img;
        *out_handle = h;
    }
    u8::from(found)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_vk_mark_held(gl: u32, frame: i64) {
    vk_mark_held(gl, frame);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_vk_resident_image(gl: u32) -> u32 {
    vk_resident_image(gl)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_vk_sampler_id_of(gl: u32) -> u32 {
    vk_sampler_id_of(gl)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_vk_is_wanted(gl: u32) -> u8 {
    u8::from(vk_is_wanted(gl))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tex_vk_set_gen_mips_parked(
    gl: u32,
    out_image_id: *mut u32,
) -> u8 {
    if !mut_ptr_ok(out_image_id) {
        return 0;
    }
    let (found, img) = vk_set_gen_mips_parked(gl);
    unsafe {
        *out_image_id = img;
    }
    u8::from(found)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tex_vk_clone_entry(
    src_gl: u32,
    dst_gl: u32,
    handle: u32,
    sampler_id: u32,
    sampler: *const VkSamplerDescPod,
    out_old_handle: *mut u32,
    out_old_image: *mut u32,
) -> u8 {
    if !const_ptr_ok(sampler) || !mut_ptr_ok(out_old_handle) || !mut_ptr_ok(out_old_image) {
        return 0;
    }
    let (ok, oh, oi) = vk_clone_entry(src_gl, dst_gl, handle, sampler_id, unsafe { *sampler });
    unsafe {
        *out_old_handle = oh;
        *out_old_image = oi;
    }
    u8::from(ok)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_vk_note_refusal() -> i64 {
    vk_note_refusal()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_vk_select_evict(bytes_needed: i64, idle_before: i64) -> usize {
    vk_select_evict(bytes_needed, idle_before)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tex_vk_copy_evict_candidates(
    out: *mut VkEvictCandidatePod,
    cap: usize,
) -> usize {
    let Some(s) = (unsafe { slice_from_raw_mut(out, cap) }) else {
        return 0;
    };
    vk_copy_evict_candidates(s)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tex_vk_commit_evict(
    gls: *const u32,
    n: usize,
    frame: i64,
) -> u8 {
    let Some(s) = (unsafe { slice_from_raw(gls, n) }) else {
        return 0;
    };
    vk_commit_evict(s, frame);
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_vk_parked_len() -> usize {
    vk_parked_len()
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tex_vk_copy_due_restores(
    frame: i64,
    out: *mut VkTexEntryMetaPod,
    cap: usize,
) -> usize {
    let Some(s) = (unsafe { slice_from_raw_mut(out, cap) }) else {
        return 0;
    };
    vk_copy_due_restores(frame, s)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_vk_commit_restore(
    gl: u32,
    image_id: u32,
    handle: u32,
    frame: i64,
) -> u8 {
    u8::from(vk_commit_restore(gl, image_id, handle, frame))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_tex_vk_defer_restore(gl: u32, next_retry_at: i64) {
    vk_defer_restore(gl, next_retry_at);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tex_vk_stats_snap(out: *mut VkTexStatsSnap) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    let s = vk_stats_snap();
    unsafe {
        *out = s;
    }
    1
}

// ===========================================================================
// 7. Miri-Safe FFI Alignment, Null, Aliasing & Round-Trip Tests
// ===========================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::MisalignedBuf;
    use cx_core::alloy::tex_owned::{DDS_CONTAINER_MS, DDS_FMT_BC7, VK_FMT_RGBA8};

    #[test]
    fn ffi_null_misaligned_and_aliasing_guards() {
        let mut a = MisalignedBuf::<256>::zeroed();
        let b = MisalignedBuf::<256>::zeroed();

        unsafe {
            assert_eq!(cxrs_p19_tex_draw(1, core::ptr::null_mut()), 0);
            assert_eq!(cxrs_p19_tex_draw(1, a.mut_ptr::<OwnedDrawOut>()), 0);
            assert_eq!(cxrs_p19_tex_get_stats_snap(a.mut_ptr::<OwnedStatsSnap>()), 0);
            assert_eq!(cxrs_p19_tex_engine_sampler(0, 1, 1, a.mut_ptr::<OwnedSamplerPod>()), 0);
            assert_eq!(
                cxrs_p19_tex_validate_upload_raw_cell(
                    64, 64, 1, 1, 0, 4, 4096, 1, a.mut_ptr::<UploadCellCheckOut>()
                ),
                0
            );
            assert_eq!(
                cxrs_p19_tex_raster_validate_forced_unpack(
                    DDS_CONTAINER_MS, DDS_FMT_BC7, 8, 8, 1, 0, 1, 0, 64, 64,
                    a.mut_ptr::<RasterForcedCheckOut>()
                ),
                0
            );
            assert_eq!(
                cxrs_p19_tex_vk_translate_sampler(0, 0, 0, 0, 1.0, a.mut_ptr::<VkSamplerDescPod>()),
                0
            );
            assert_eq!(
                cxrs_p19_tex_vk_validate_pack(
                    2, 0, 0, 1, 1, 3, 0, 1, 12, 4, a.mut_ptr::<PackCheckOut>()
                ),
                0
            );

            // Aliasing guards: overlapping input/output slices must be rejected safely.
            let mut alias_u32 = [1u32, 2, 3, 4];
            let alias_u32_ptr = alias_u32.as_mut_ptr();
            let mut fr_out = OwnedFilterRetireOut::default();
            assert_eq!(
                cxrs_p19_tex_filter_retire(
                    alias_u32_ptr.cast_const(),
                    4,
                    1,
                    alias_u32_ptr,
                    4,
                    core::ptr::null_mut(),
                    0,
                    &mut fr_out,
                ),
                0
            );

            let mut alias_px = [10u8; 16];
            let alias_px_ptr = alias_px.as_mut_ptr();
            assert_eq!(
                cxrs_p19_tex_vk_pack_cell(
                    alias_px_ptr.cast_const(),
                    12,
                    2,
                    0,
                    0,
                    1,
                    1,
                    3,
                    0,
                    alias_px_ptr,
                    4,
                ),
                VK_FMT_UNKNOWN
            );

            // Misaligned u32 slice to filter_retire / retire
            assert_eq!(cxrs_p19_tex_retire(b.ptr::<u32>(), 2, 1), 0);

            // Zero-length slice with null pointer is valid
            assert_eq!(cxrs_p19_tex_retire(core::ptr::null(), 0, 1), 1);
            assert_eq!(
                cxrs_p19_tex_content_key(core::ptr::null(), 0, core::ptr::null(), 0, 0),
                content_key_fnv1a(&[], &[], 0)
            );
        }
    }

    #[test]
    fn ffi_roundtrip_pack_and_dds_answers() {
        let src: [u8; 12] = [10, 20, 30, 40, 50, 60, 70, 80, 90, 100, 110, 120];
        let mut dst = [0u8; 4];
        let fmt = unsafe {
            cxrs_p19_tex_vk_pack_cell(
                src.as_ptr(),
                src.len(),
                2,
                1,
                1,
                1,
                1,
                3,
                0,
                dst.as_mut_ptr(),
                dst.len(),
            )
        };
        assert_eq!(fmt, VK_FMT_RGBA8);
        assert_eq!(dst, [100, 110, 120, 255]);

        let info = DdsInfoPod {
            chain_bytes: 56,
            container: DDS_CONTAINER_MS,
            w: 8,
            h: 8,
            channels: 4,
            level0: 32,
            levels: 4,
            present: 4,
            faces: 1,
            format: DDS_FMT_BC7,
            ..DdsInfoPod::default()
        };
        let mut out_info = DdsInfoPod::default();
        unsafe {
            assert_eq!(cxrs_p19_tex_dds_answers_put(0x1234, &info), 1);
            assert_eq!(cxrs_p19_tex_dds_answers_lookup(0x1234, &mut out_info), 1);
            assert_eq!(out_info.w, 8);
            assert_eq!(out_info.format, DDS_FMT_BC7);
            cxrs_p19_tex_dds_answers_remove(0x1234);
            assert_eq!(cxrs_p19_tex_dds_answers_lookup(0x1234, &mut out_info), 0);
        }
    }
}
