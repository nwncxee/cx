//! Phase 19 Slice 5 (`AlloyAsyncJobs` + `WaveAsync`) C ABI exports and Miri alignment/aliasing
//! tests for `cx_core::alloy::async_jobs` and `cx_host::services::alloy::wave_async`.
//!
//! All exports are prefixed `cxrs_p19_async_*`. All multi-field structs are returned via `*mut Out`
//! out-pointers for Win64 ABI compliance.

use core::mem::size_of;

use cx_core::alloy::async_jobs::{
    ChartLedgerHeaderOut, ChartTally, FrameDiffGateOut, FrameDiffKeyholeProbeOut,
    FrameDiffKeyholeTermsOut, FrameDiffMetricsOut, FrameDiffRayHitOut, MeshLodCullThreshOut,
    MeshLodShadowThreshOut, MovieI420LayoutOut, MovieRowsOut, SlotQueueCounters, WaveJobMetaOut,
    WaveProbeOut, WaveResRefKey, WaveRiffParamsOut, WaveTelemetrySnapshot, area_key_compute_final,
    area_key_fold_i64, area_key_fold_placeables, area_key_fold_tileset, area_key_validate_end,
    chart_ledger_expected_bytes, chart_ledger_prune_plan, chart_ledger_serialize,
    chart_ledger_shares, chart_ledger_unpack_body, chart_ledger_validate_header, chart_tally_add,
    chart_tally_encode, cube_strip_cut, cube_strip_place, cube_strip_rotate,
    framediff_centre_ray_aabb, framediff_compare_metrics,
    framediff_keyhole_probe_eval, framediff_keyhole_terms, framediff_select_top_k,
    framediff_step_gate, mesh_lod_box_flags, mesh_lod_character_level, mesh_lod_cull_thresholds,
    mesh_lod_drawn_add, mesh_lod_level, mesh_lod_shadow_level, mesh_lod_shadow_thresholds,
    model_alloc_bytes, model_extract_supermodel, model_held_sub, model_is_mdl_ext,
    model_should_sweep_entry, model_verify_chain_step, model_verify_eval_lookup,
    model_verify_name_len, movie_i420_packed_layout, movie_rows_of, movie_rows_widen_rgba8,
    slot_file_matches, slot_filter_keys_for_slot, slot_key_pack, slot_key_slot,
    slot_queue_claim_worker, slot_queue_has_room, slot_queue_new, slot_queue_offer,
    slot_queue_revoke, slot_queue_take, slot_queue_withdraw, slot_queue_worker_finish,
    wave_clip_to_i16, wave_convert_pcm_frame, wave_estimate_decode_cap, wave_frame_pcm_bytes,
    wave_is_bmu_header, wave_next_decode_pos, wave_pack_resref_key, wave_resref_write_ascii,
    wave_validate_riff_params, wave_validate_sync_capture_header, wave_write_riff_header,
};
use cx_host::runtime::frame::FrameHost;
use cx_host::runtime::hooks::HookManager;
use cx_host::services::alloy::wave_async::{
    WaveAsyncRustService, wave_async_clear_cache, wave_async_copy_cached, wave_async_current_gen,
    wave_async_dequeue, wave_async_enqueue, wave_async_lookup_len, wave_async_mark_plain,
    wave_async_module_edge, wave_async_probe, wave_async_record_cache_hit,
    wave_async_record_deferred_play, wave_async_restore_telemetry, wave_async_set_armed,
    wave_async_snapshot, wave_async_store_decoded, wave_async_sync_edge,
};

use crate::host::services::init_rust_service;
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
// 1. WaveAsync Pure & Host Service (`cxrs_p19_async_wave_*`)
// ===========================================================================

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_async_wave_init(
    hooks: *mut HookManager,
    frames: *mut FrameHost,
) -> u8 {
    if !mut_ptr_ok(hooks) || !mut_ptr_ok(frames) {
        return 0;
    }
    let mut svc = WaveAsyncRustService;
    unsafe { init_rust_service(&mut svc, hooks, frames) }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_async_wave_set_armed(armed: u8) {
    wave_async_set_armed(armed != 0);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_async_wave_pack_resref(
    raw_ptr: *const u8,
    raw_len: usize,
    out_key: *mut WaveResRefKey,
) -> u8 {
    if !mut_ptr_ok(out_key) || !ranges_disjoint(raw_ptr, raw_len, out_key, 1) {
        return 0;
    }
    let Some(raw) = (unsafe { checked_bytes(raw_ptr, raw_len) }) else {
        return 0;
    };
    unsafe { out_key.write(wave_pack_resref_key(raw)) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_async_wave_write_ascii(
    lo: u64,
    hi: u64,
    dst_ptr: *mut u8,
    dst_len: usize,
) -> usize {
    let Some(dst) = (unsafe { checked_bytes_mut(dst_ptr, dst_len) }) else {
        return 0;
    };
    wave_resref_write_ascii(lo, hi, dst)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_async_wave_is_bmu(raw_ptr: *const u8, raw_len: usize) -> u8 {
    let Some(raw) = (unsafe { checked_bytes(raw_ptr, raw_len) }) else {
        return 0;
    };
    u8::from(wave_is_bmu_header(raw))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_async_wave_validate_riff(
    pcm_bytes: u32,
    channels: u16,
    sample_rate: u32,
    out_params: *mut WaveRiffParamsOut,
) -> u8 {
    if !mut_ptr_ok(out_params) {
        return 0;
    }
    let p = wave_validate_riff_params(pcm_bytes, channels, sample_rate);
    unsafe { out_params.write(p) };
    p.valid
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_async_wave_write_riff(
    dst_ptr: *mut u8,
    dst_len: usize,
    pcm_bytes: u32,
    channels: u16,
    sample_rate: u32,
) -> u8 {
    let Some(dst) = (unsafe { checked_bytes_mut(dst_ptr, dst_len) }) else {
        return 0;
    };
    u8::from(wave_write_riff_header(dst, pcm_bytes, channels, sample_rate))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_async_wave_validate_sync_capture(
    hdr_ptr: *const u8,
    hdr_len: usize,
) -> u64 {
    let Some(hdr) = (unsafe { checked_bytes(hdr_ptr, hdr_len) }) else {
        return 0;
    };
    wave_validate_sync_capture_header(hdr)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_async_wave_estimate_decode_cap(raw_size: usize) -> usize {
    wave_estimate_decode_cap(raw_size)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_async_wave_frame_pcm_bytes(sample_count: u32, mono: u8) -> u32 {
    wave_frame_pcm_bytes(sample_count, mono != 0)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_async_wave_next_decode_pos(pos: u64, frame_bytes: u32) -> u64 {
    wave_next_decode_pos(pos, frame_bytes)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_async_wave_clip_i16(v: f32) -> i16 {
    wave_clip_to_i16(v)
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_p19_async_wave_convert_pcm_frame(
    left_ptr: *const f32,
    left_len: usize,
    right_ptr: *const f32,
    right_len: usize,
    count: usize,
    mono: u8,
    dst_ptr: *mut u8,
    dst_len: usize,
) -> usize {
    if !ranges_disjoint(left_ptr, left_len, dst_ptr, dst_len)
        || !ranges_disjoint(right_ptr, right_len, dst_ptr, dst_len)
    {
        return 0;
    }
    let (Some(left), Some(right), Some(dst)) = (
        unsafe { slice_from_raw(left_ptr, left_len) },
        unsafe { slice_from_raw(right_ptr, right_len) },
        unsafe { checked_bytes_mut(dst_ptr, dst_len) },
    ) else {
        return 0;
    };
    wave_convert_pcm_frame(left, right, count, mono != 0, dst)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_async_wave_sync_edge(edge: i64) -> i32 {
    wave_async_sync_edge(edge)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_async_wave_module_edge(edge: i64) -> i32 {
    wave_async_module_edge(edge)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_async_wave_clear_cache() -> i32 {
    wave_async_clear_cache()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_async_wave_current_gen() -> i32 {
    wave_async_current_gen()
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_async_wave_probe(
    key_lo: u64,
    key_hi: u64,
    req_urgent: u8,
    out_probe: *mut WaveProbeOut,
) -> u8 {
    if !mut_ptr_ok(out_probe) {
        return 0;
    }
    unsafe { out_probe.write(wave_async_probe(key_lo, key_hi, req_urgent != 0)) };
    1
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_p19_async_wave_enqueue(
    key_lo: u64,
    key_hi: u64,
    generation: i32,
    urgent: u8,
    loc_kind: u8,
    loc_table_id: u32,
    loc_offset: i64,
    loc_stored_size: i32,
    loc_plain_size: i32,
    loc_compressed: u8,
    loc_res_type: u16,
    path_ptr: *const u8,
    path_len: usize,
) -> u8 {
    let Some(path) = (unsafe { checked_bytes(path_ptr, path_len) }) else {
        return 0;
    };
    u8::from(wave_async_enqueue(
        key_lo,
        key_hi,
        generation,
        urgent != 0,
        loc_kind,
        loc_table_id,
        loc_offset,
        loc_stored_size,
        loc_plain_size,
        loc_compressed != 0,
        loc_res_type,
        path,
    ))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_async_wave_dequeue(
    path_dst: *mut u8,
    path_cap: usize,
    out_job: *mut WaveJobMetaOut,
) -> u8 {
    if !mut_ptr_ok(out_job) || !ranges_disjoint(path_dst, path_cap, out_job, 1) {
        return 0;
    }
    let Some(dst) = (unsafe { checked_bytes_mut(path_dst, path_cap) }) else {
        return 0;
    };
    let meta = wave_async_dequeue(dst);
    unsafe { out_job.write(meta) };
    meta.found
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_async_wave_mark_plain(key_lo: u64, key_hi: u64, generation: i32) {
    wave_async_mark_plain(key_lo, key_hi, generation);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_async_wave_store_decoded(
    key_lo: u64,
    key_hi: u64,
    pcm_ptr: *const u8,
    pcm_len: usize,
    generation: i32,
    from_sync: u8,
) -> u8 {
    let Some(pcm) = (unsafe { checked_bytes(pcm_ptr, pcm_len) }) else {
        return 0;
    };
    u8::from(wave_async_store_decoded(
        key_lo,
        key_hi,
        pcm,
        generation,
        from_sync != 0,
    ))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_async_wave_lookup_len(key_lo: u64, key_hi: u64) -> usize {
    wave_async_lookup_len(key_lo, key_hi)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_async_wave_copy_cached(
    key_lo: u64,
    key_hi: u64,
    dst_ptr: *mut u8,
    dst_len: usize,
) -> usize {
    let Some(dst) = (unsafe { checked_bytes_mut(dst_ptr, dst_len) }) else {
        return 0;
    };
    wave_async_copy_cached(key_lo, key_hi, dst)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_async_wave_record_cache_hit() {
    wave_async_record_cache_hit();
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_async_wave_record_deferred_play() {
    wave_async_record_deferred_play();
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_async_wave_snapshot(
    out_snap: *mut WaveTelemetrySnapshot,
) -> u8 {
    if !mut_ptr_ok(out_snap) {
        return 0;
    }
    unsafe { out_snap.write(wave_async_snapshot()) };
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_async_wave_restore_telemetry(
    decoded: u64,
    decoded_bytes: u64,
    plain_seen: u64,
    evicted: u64,
) {
    wave_async_restore_telemetry(decoded, decoded_bytes, plain_seen, evicted);
}

// ===========================================================================
// 2. SlotJobTable (`cxrs_p19_async_slot_*`)
// ===========================================================================

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_async_slot_key_pack(slot: i32, item: i32) -> i64 {
    slot_key_pack(slot, item)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_async_slot_key_slot(key: i64) -> i32 {
    slot_key_slot(key)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_async_slot_queue_new(
    max_pending: i32,
    out_c: *mut SlotQueueCounters,
) -> u8 {
    if !mut_ptr_ok(out_c) {
        return 0;
    }
    unsafe { out_c.write(slot_queue_new(max_pending)) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_async_slot_queue_has_room(c: *const SlotQueueCounters) -> u8 {
    if !const_ptr_ok(c) {
        return 0;
    }
    u8::from(slot_queue_has_room(unsafe { &*c }))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_async_slot_queue_offer(c: *mut SlotQueueCounters) -> u8 {
    if !mut_ptr_ok(c) {
        return 0;
    }
    u8::from(slot_queue_offer(unsafe { &mut *c }))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_async_slot_queue_claim_worker(c: *mut SlotQueueCounters) -> u8 {
    if !mut_ptr_ok(c) {
        return 0;
    }
    u8::from(slot_queue_claim_worker(unsafe { &mut *c }))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_async_slot_queue_withdraw(c: *mut SlotQueueCounters) -> u8 {
    if !mut_ptr_ok(c) {
        return 0;
    }
    u8::from(slot_queue_withdraw(unsafe { &mut *c }))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_async_slot_queue_worker_finish(
    c: *mut SlotQueueCounters,
    job_gen: u64,
) -> u8 {
    if !mut_ptr_ok(c) {
        return 0;
    }
    slot_queue_worker_finish(unsafe { &mut *c }, job_gen)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_async_slot_queue_take(c: *mut SlotQueueCounters) -> u8 {
    if !mut_ptr_ok(c) {
        return 0;
    }
    u8::from(slot_queue_take(unsafe { &mut *c }))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_async_slot_queue_revoke(c: *mut SlotQueueCounters) -> u8 {
    if !mut_ptr_ok(c) {
        return 0;
    }
    slot_queue_revoke(unsafe { &mut *c });
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_async_slot_file_matches(
    has_entry: u8,
    claim_sig: u64,
    job_sig: u64,
    job_gen: u64,
    cur_gen: u64,
) -> u8 {
    u8::from(slot_file_matches(
        has_entry != 0,
        claim_sig,
        job_sig,
        job_gen,
        cur_gen,
    ))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_async_slot_filter_keys(
    keys_ptr: *const i64,
    keys_len: usize,
    slot: i32,
    out_ptr: *mut i64,
    out_len: usize,
) -> usize {
    if !ranges_disjoint(keys_ptr, keys_len, out_ptr, out_len) {
        return 0;
    }
    let (Some(keys), Some(out)) = (
        unsafe { slice_from_raw(keys_ptr, keys_len) },
        unsafe { slice_from_raw_mut(out_ptr, out_len) },
    ) else {
        return 0;
    };
    slot_filter_keys_for_slot(keys, slot, out)
}

// ===========================================================================
// 3. ModelLoad & AreaKey (`cxrs_p19_async_model_*`, `cxrs_p19_async_areakey_*`)
// ===========================================================================

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_async_model_is_mdl_ext(
    ext_ptr: *const u8,
    ext_len: usize,
) -> u8 {
    let Some(ext) = (unsafe { checked_bytes(ext_ptr, ext_len) }) else {
        return 0;
    };
    u8::from(model_is_mdl_ext(ext))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_async_model_extract_supermodel(
    raw_ptr: *const u8,
    raw_len: usize,
    out_ptr: *mut u8,
    out_len: usize,
) -> usize {
    if out_len < 17 || !ranges_disjoint(raw_ptr, raw_len, out_ptr, out_len) {
        return 0;
    }
    let (Some(raw), Some(out)) = (
        unsafe { checked_bytes(raw_ptr, raw_len) },
        unsafe { checked_bytes_mut(out_ptr, out_len) },
    ) else {
        return 0;
    };
    model_extract_supermodel(raw, out)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_async_model_alloc_bytes(prefix_bytes: usize, raw_len: usize) -> usize {
    model_alloc_bytes(prefix_bytes, raw_len)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_async_model_held_sub(held: i64, freed: i32) -> i64 {
    model_held_sub(held, freed)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_async_model_should_sweep(
    has_data: u8,
    is_out: u8,
    over_budget: u8,
    drip: i64,
    entry_drip: i64,
) -> u8 {
    u8::from(model_should_sweep_entry(
        has_data != 0,
        is_out != 0,
        over_budget != 0,
        drip,
        entry_drip,
    ))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_async_areakey_fold_i64(h: u64, v: i64) -> u64 {
    area_key_fold_i64(h, v)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_async_areakey_fold_tileset(
    ptr: *const u8,
    len: usize,
) -> u64 {
    let Some(raw) = (unsafe { checked_bytes(ptr, len) }) else {
        return 0;
    };
    area_key_fold_tileset(raw)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_async_areakey_fold_placeables(
    buf_ptr: *const u8,
    buf_len: usize,
    rec0: u32,
    count: u32,
    stride: u32,
    at: u32,
    out_hash: *mut u64,
) -> u8 {
    if !mut_ptr_ok(out_hash) || !ranges_disjoint(buf_ptr, buf_len, out_hash, 1) {
        return 0;
    }
    let Some(buf) = (unsafe { checked_bytes(buf_ptr, buf_len) }) else {
        return 0;
    };
    match area_key_fold_placeables(buf, rec0, count, stride, at) {
        Some(h) => {
            unsafe { out_hash.write(h) };
            1
        }
        None => 0,
    }
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn cxrs_p19_async_areakey_validate_end(
    load_ok: u8,
    has_area: u8,
    tileset_ok: u8,
    tile_block_off: u8,
    tile_key_ok: u8,
    tile_fold_n: i32,
    tile_w: i32,
    tile_h: i32,
    obj_block_off: u8,
    obj_key_ok: u8,
    obj_fold_n: i32,
    static_placeable_count: i32,
    atten_latched: u8,
) -> u8 {
    area_key_validate_end(
        load_ok != 0,
        has_area != 0,
        tileset_ok != 0,
        tile_block_off != 0,
        tile_key_ok != 0,
        tile_fold_n,
        tile_w,
        tile_h,
        obj_block_off != 0,
        obj_key_ok != 0,
        obj_fold_n,
        static_placeable_count,
        atten_latched != 0,
    )
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn cxrs_p19_async_areakey_compute_final(
    tileset_fold: u64,
    tile_w: i32,
    tile_h: i32,
    tile_fold: u64,
    obj_fold: u64,
    obj_fold_n: i32,
    area_flags: u32,
    settings_hash: u64,
) -> u64 {
    area_key_compute_final(
        tileset_fold,
        tile_w,
        tile_h,
        tile_fold,
        obj_fold,
        obj_fold_n,
        area_flags,
        settings_hash,
    )
}

// ===========================================================================
// 4. ModelVerify (`cxrs_p19_async_verify_*`)
// ===========================================================================

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_async_verify_name_len(ptr: *const u8, len: usize) -> usize {
    let Some(bytes) = (unsafe { checked_bytes(ptr, len) }) else {
        return 0;
    };
    model_verify_name_len(bytes)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_async_verify_chain_step(depth: i32) -> u8 {
    u8::from(model_verify_chain_step(depth))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_async_verify_eval_lookup(
    mine_ptr: u64,
    eng_ptr: u64,
    mine_scale: f32,
    eng_scale: f32,
    memo_matches: u8,
    memo_scale: f32,
    eps: f32,
) -> u8 {
    model_verify_eval_lookup(
        mine_ptr,
        eng_ptr,
        mine_scale,
        eng_scale,
        memo_matches != 0,
        memo_scale,
        eps,
    )
}

// ===========================================================================
// 5. MeshLod (`cxrs_p19_async_lod_*`)
// ===========================================================================

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_async_lod_level(
    r: f32,
    dist: f32,
    scale: f32,
    px1: f32,
    px2: f32,
    bias: f32,
) -> i32 {
    mesh_lod_level(r, dist, scale, px1, px2, bias)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_async_lod_shadow_thresholds(
    on: u8,
    texel: f32,
    px1: f32,
    px2: f32,
    bias: f32,
    out_t: *mut MeshLodShadowThreshOut,
) -> u8 {
    if !mut_ptr_ok(out_t) {
        return 0;
    }
    unsafe { out_t.write(mesh_lod_shadow_thresholds(on != 0, texel, px1, px2, bias)) };
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_async_lod_shadow_level(q: f32, r1: f32, r2: f32) -> i32 {
    mesh_lod_shadow_level(q, r1, r2)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_async_lod_drawn_add(cur_tris: i64, indices: i32) -> i64 {
    mesh_lod_drawn_add(cur_tris, indices)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_async_lod_box_flags(
    is_char: u8,
    is_player: u8,
    is_small_prop: u8,
) -> u32 {
    mesh_lod_box_flags(is_char != 0, is_player != 0, is_small_prop != 0)
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn cxrs_p19_async_lod_character_level(
    r: f32,
    dist: f32,
    scale: f32,
    chars_on: u8,
    player_full: u8,
    is_player: u8,
    char_px1: f32,
    char_px2: f32,
    bias: f32,
) -> i32 {
    mesh_lod_character_level(
        r,
        dist,
        scale,
        chars_on != 0,
        player_full != 0,
        is_player != 0,
        char_px1,
        char_px2,
        bias,
    )
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_p19_async_lod_cull_thresholds(
    on: u8,
    px1: f32,
    px2: f32,
    chars_on: u8,
    player_full: u8,
    char_px1: f32,
    char_px2: f32,
    bias: f32,
    out_t: *mut MeshLodCullThreshOut,
) -> u8 {
    if !mut_ptr_ok(out_t) {
        return 0;
    }
    unsafe {
        out_t.write(mesh_lod_cull_thresholds(
            on != 0,
            px1,
            px2,
            chars_on != 0,
            player_full != 0,
            char_px1,
            char_px2,
            bias,
        ))
    };
    1
}

// ===========================================================================
// 6. MeshChart.Ledger (`cxrs_p19_async_chart_*`)
// ===========================================================================

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_async_chart_expected_bytes(
    ver: i32,
    nv: i32,
    ni: i32,
    n1: i32,
    n2: i32,
    out_bytes: *mut u64,
) -> u8 {
    if !mut_ptr_ok(out_bytes) {
        return 0;
    }
    match chart_ledger_expected_bytes(ver, nv, ni, n1, n2) {
        Some(v) => {
            unsafe { out_bytes.write(v) };
            1
        }
        None => 0,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_async_chart_shares(
    limit: i64,
    held: u64,
    free: u64,
    out_charts: *mut u64,
    out_bakes: *mut u64,
) -> u8 {
    if !mut_ptr_ok(out_charts) || !mut_ptr_ok(out_bakes) || !ranges_disjoint(out_charts, 1, out_bakes, 1) {
        return 0;
    }
    let (charts, bakes) = chart_ledger_shares(limit, held, free);
    unsafe {
        out_charts.write(charts);
        out_bakes.write(bakes);
    }
    1
}

/// Puts `tally` at `out`, which is exactly as long.
unsafe fn put_tally(tally: &ChartTally, out: *mut u8, out_len: usize) -> u8 {
    let bytes = chart_tally_encode(tally);
    match unsafe { checked_bytes_mut(out, out_len) } {
        Some(dst) if dst.len() == bytes.len() => {
            dst.copy_from_slice(&bytes);
            1
        }
        _ => 0,
    }
}

/// The saved tally with what was written since, at `out`; 0 when the folder has to be counted.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_async_chart_tally_add(
    saved: *const u8,
    saved_len: usize,
    charts: i64,
    bakes: i64,
    limit: i64,
    free: u64,
    now: i64,
    out: *mut u8,
    out_len: usize,
) -> u8 {
    let Some(tally) = (unsafe { checked_bytes(saved, saved_len) })
        .and_then(|saved| chart_tally_add(saved, charts, bakes, limit, free, now))
    else {
        return 0;
    };
    unsafe { put_tally(&tally, out, out_len) }
}

/// The tally of a folder counted at `now`, at `out`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_async_chart_tally_counted(
    charts: u64,
    bakes: u64,
    now: i64,
    out: *mut u8,
    out_len: usize,
) -> u8 {
    unsafe { put_tally(&ChartTally { charts, bakes, counted: now }, out, out_len) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_async_chart_prune_plan(
    sizes_ptr: *const u64,
    sizes_len: usize,
    budget: u64,
    out_del: *mut usize,
    out_rem: *mut u64,
) -> u8 {
    if !mut_ptr_ok(out_del)
        || !mut_ptr_ok(out_rem)
        || !ranges_disjoint(out_del, 1, out_rem, 1)
        || !ranges_disjoint(sizes_ptr, sizes_len, out_del, 1)
        || !ranges_disjoint(sizes_ptr, sizes_len, out_rem, 1)
    {
        return 0;
    }
    let Some(sizes) = (unsafe { slice_from_raw(sizes_ptr, sizes_len) }) else {
        return 0;
    };
    let (del, rem) = chart_ledger_prune_plan(sizes, budget);
    unsafe {
        out_del.write(del);
        out_rem.write(rem);
    }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_async_chart_validate_header(
    blob_ptr: *const u8,
    blob_len: usize,
    expected_content: u64,
    expected_verts: i32,
    expected_indices: i32,
    out_hdr: *mut ChartLedgerHeaderOut,
) -> u8 {
    if !mut_ptr_ok(out_hdr) || !ranges_disjoint(blob_ptr, blob_len, out_hdr, 1) {
        return 0;
    }
    let Some(blob) = (unsafe { checked_bytes(blob_ptr, blob_len) }) else {
        return 0;
    };
    let hdr = chart_ledger_validate_header(blob, expected_content, expected_verts, expected_indices);
    unsafe { out_hdr.write(hdr) };
    1
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_p19_async_chart_serialize(
    content: u64,
    in_verts: i32,
    in_indices: i32,
    out_verts: i32,
    out0_n: i32,
    out1_n: i32,
    out2_n: i32,
    w: u16,
    h: u16,
    xref_ptr: *const u16,
    xref_len: usize,
    uv_ptr: *const f32,
    uv_len: usize,
    out0_ptr: *const u16,
    out0_len: usize,
    out1_ptr: *const u16,
    out1_len: usize,
    out2_ptr: *const u16,
    out2_len: usize,
    dst_ptr: *mut u8,
    dst_len: usize,
) -> usize {
    if !ranges_disjoint(xref_ptr, xref_len, dst_ptr, dst_len)
        || !ranges_disjoint(uv_ptr, uv_len, dst_ptr, dst_len)
        || !ranges_disjoint(out0_ptr, out0_len, dst_ptr, dst_len)
        || !ranges_disjoint(out1_ptr, out1_len, dst_ptr, dst_len)
        || !ranges_disjoint(out2_ptr, out2_len, dst_ptr, dst_len)
    {
        return 0;
    }
    let (Some(xref), Some(uv), Some(o0), Some(o1), Some(o2), Some(dst)) = (
        unsafe { slice_from_raw(xref_ptr, xref_len) },
        unsafe { slice_from_raw(uv_ptr, uv_len) },
        unsafe { slice_from_raw(out0_ptr, out0_len) },
        unsafe { slice_from_raw(out1_ptr, out1_len) },
        unsafe { slice_from_raw(out2_ptr, out2_len) },
        unsafe { checked_bytes_mut(dst_ptr, dst_len) },
    ) else {
        return 0;
    };
    chart_ledger_serialize(
        content, in_verts, in_indices, out_verts, out0_n, out1_n, out2_n, w, h, xref, uv, o0, o1,
        o2, dst,
    )
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_p19_async_chart_unpack_body(
    blob_ptr: *const u8,
    blob_len: usize,
    hdr_ptr: *const ChartLedgerHeaderOut,
    xref_ptr: *mut u16,
    xref_len: usize,
    uv_ptr: *mut f32,
    uv_len: usize,
    out0_ptr: *mut u16,
    out0_len: usize,
    out1_ptr: *mut u16,
    out1_len: usize,
    out2_ptr: *mut u16,
    out2_len: usize,
) -> u8 {
    if !const_ptr_ok(hdr_ptr)
        || !ranges_disjoint(blob_ptr, blob_len, xref_ptr, xref_len)
        || !ranges_disjoint(blob_ptr, blob_len, uv_ptr, uv_len)
        || !ranges_disjoint(blob_ptr, blob_len, out0_ptr, out0_len)
        || !ranges_disjoint(blob_ptr, blob_len, out1_ptr, out1_len)
        || !ranges_disjoint(blob_ptr, blob_len, out2_ptr, out2_len)
        || !ranges_disjoint(xref_ptr, xref_len, uv_ptr, uv_len)
        || !ranges_disjoint(xref_ptr, xref_len, out0_ptr, out0_len)
        || !ranges_disjoint(xref_ptr, xref_len, out1_ptr, out1_len)
        || !ranges_disjoint(xref_ptr, xref_len, out2_ptr, out2_len)
        || !ranges_disjoint(uv_ptr, uv_len, out0_ptr, out0_len)
        || !ranges_disjoint(uv_ptr, uv_len, out1_ptr, out1_len)
        || !ranges_disjoint(uv_ptr, uv_len, out2_ptr, out2_len)
        || !ranges_disjoint(out0_ptr, out0_len, out1_ptr, out1_len)
        || !ranges_disjoint(out0_ptr, out0_len, out2_ptr, out2_len)
        || !ranges_disjoint(out1_ptr, out1_len, out2_ptr, out2_len)
    {
        return cx_core::alloy::async_jobs::CHART_DESER_TRUNCATION;
    }
    let (Some(blob), Some(xref), Some(uv), Some(o0), Some(o1), Some(o2)) = (
        unsafe { checked_bytes(blob_ptr, blob_len) },
        unsafe { slice_from_raw_mut(xref_ptr, xref_len) },
        unsafe { slice_from_raw_mut(uv_ptr, uv_len) },
        unsafe { slice_from_raw_mut(out0_ptr, out0_len) },
        unsafe { slice_from_raw_mut(out1_ptr, out1_len) },
        unsafe { slice_from_raw_mut(out2_ptr, out2_len) },
    ) else {
        return cx_core::alloy::async_jobs::CHART_DESER_TRUNCATION;
    };
    let hdr = unsafe { &*hdr_ptr };
    chart_ledger_unpack_body(blob, hdr, xref, uv, o0, o1, o2)
}

// ===========================================================================
// 7. CubeStrip (`cxrs_p19_async_cube_*`)
// ===========================================================================

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_async_cube_rotate(
    src_ptr: *const u8,
    src_len: usize,
    n: usize,
    px: usize,
    turns: i32,
    dst_ptr: *mut u8,
    dst_len: usize,
) -> u8 {
    if !ranges_disjoint(src_ptr, src_len, dst_ptr, dst_len) {
        return 0;
    }
    let (Some(src), Some(dst)) = (
        unsafe { checked_bytes(src_ptr, src_len) },
        unsafe { checked_bytes_mut(dst_ptr, dst_len) },
    ) else {
        return 0;
    };
    u8::from(cube_strip_rotate(src, n, px, turns, dst))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_async_cube_place(
    face_ptr: *const u8,
    face_len: usize,
    n: usize,
    px: usize,
    face_idx: usize,
    strip_ptr: *mut u8,
    strip_len: usize,
) -> u8 {
    if !ranges_disjoint(face_ptr, face_len, strip_ptr, strip_len) {
        return 0;
    }
    let (Some(face), Some(strip)) = (
        unsafe { checked_bytes(face_ptr, face_len) },
        unsafe { checked_bytes_mut(strip_ptr, strip_len) },
    ) else {
        return 0;
    };
    u8::from(cube_strip_place(face, n, px, face_idx, strip))
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_p19_async_cube_cut(
    img_ptr: *const u8,
    img_len: usize,
    w: usize,
    slot_h: usize,
    px: usize,
    nx: usize,
    ny: usize,
    cell: usize,
    face_idx: usize,
    dst_ptr: *mut u8,
    dst_len: usize,
) -> u8 {
    if !ranges_disjoint(img_ptr, img_len, dst_ptr, dst_len) {
        return 0;
    }
    let (Some(img), Some(dst)) = (
        unsafe { checked_bytes(img_ptr, img_len) },
        unsafe { checked_bytes_mut(dst_ptr, dst_len) },
    ) else {
        return 0;
    };
    u8::from(cube_strip_cut(img, w, slot_h, px, nx, ny, cell, face_idx, dst))
}

// ===========================================================================
// 8. MovieFrame (`cxrs_p19_async_movie_*`)
// ===========================================================================

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_async_movie_rows_of(
    selector: i32,
    ext_format: i32,
    width: i32,
    height: i32,
    align: i32,
    out_rows: *mut MovieRowsOut,
) -> u8 {
    if !mut_ptr_ok(out_rows) {
        return 0;
    }
    let rows = movie_rows_of(selector, ext_format, width, height, align);
    unsafe { out_rows.write(rows) };
    rows.ok
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_p19_async_movie_rows_widen(
    bpp: i32,
    width: i32,
    height: i32,
    pitch: i32,
    src_ptr: *const u8,
    src_len: usize,
    dst_ptr: *mut u8,
    dst_len: usize,
) -> u8 {
    if !ranges_disjoint(src_ptr, src_len, dst_ptr, dst_len) {
        return 0;
    }
    let (Some(src), Some(dst)) = (
        unsafe { checked_bytes(src_ptr, src_len) },
        unsafe { checked_bytes_mut(dst_ptr, dst_len) },
    ) else {
        return 0;
    };
    u8::from(movie_rows_widen_rgba8(bpp, width, height, pitch, src, dst))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_async_movie_i420_packed(
    width: i32,
    height: i32,
    out_layout: *mut MovieI420LayoutOut,
) -> u8 {
    if !mut_ptr_ok(out_layout) {
        return 0;
    }
    let layout = movie_i420_packed_layout(width, height);
    unsafe { out_layout.write(layout) };
    layout.ok
}

// ===========================================================================
// 9. FrameDiff (`cxrs_p19_async_framediff_*`)
// ===========================================================================

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_async_framediff_step_gate(
    want: i32,
    pass_count: i64,
    done: u8,
    out_gate: *mut FrameDiffGateOut,
) -> u8 {
    if !mut_ptr_ok(out_gate) {
        return 0;
    }
    unsafe { out_gate.write(framediff_step_gate(want, pass_count, done != 0)) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_async_framediff_keyhole_terms(
    dia_b: f32,
    min_z: f32,
    cam_dist: f32,
    cam_pitch: f32,
    player_z: f32,
    out_terms: *mut FrameDiffKeyholeTermsOut,
) -> u8 {
    if !mut_ptr_ok(out_terms) {
        return 0;
    }
    unsafe {
        out_terms.write(framediff_keyhole_terms(
            dia_b, min_z, cam_dist, cam_pitch, player_z,
        ))
    };
    1
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_p19_async_framediff_centre_ray_aabb(
    ex: f32,
    ey: f32,
    ez: f32,
    fx: f32,
    fy: f32,
    fz: f32,
    mnx: f32,
    mny: f32,
    mnz: f32,
    mxx: f32,
    mxy: f32,
    mxz: f32,
    out_hit: *mut FrameDiffRayHitOut,
) -> u8 {
    if !mut_ptr_ok(out_hit) {
        return 0;
    }
    let hit = framediff_centre_ray_aabb([ex, ey, ez], [fx, fy, fz], [mnx, mny, mnz], [mxx, mxy, mxz]);
    unsafe { out_hit.write(hit) };
    hit.hit
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_p19_async_framediff_keyhole_probe(
    t: f32,
    cam_dist: f32,
    cam_pitch: f32,
    dia_a: f32,
    dia_b: f32,
    eye_z: f32,
    fwd_z: f32,
    player_z: f32,
    dissolve: f32,
    out_probe: *mut FrameDiffKeyholeProbeOut,
) -> u8 {
    if !mut_ptr_ok(out_probe) {
        return 0;
    }
    unsafe {
        out_probe.write(framediff_keyhole_probe_eval(
            t, cam_dist, cam_pitch, dia_a, dia_b, eye_z, fwd_z, player_z, dissolve,
        ))
    };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_async_framediff_select_top_k(
    keys_ptr: *const f32,
    idx_ptr: *const i32,
    len: usize,
    k: usize,
    out_idx_ptr: *mut i32,
    out_keys_ptr: *mut f32,
    out_cap: usize,
) -> usize {
    if !ranges_disjoint(keys_ptr, len, out_idx_ptr, out_cap)
        || !ranges_disjoint(keys_ptr, len, out_keys_ptr, out_cap)
        || !ranges_disjoint(idx_ptr, len, out_idx_ptr, out_cap)
        || !ranges_disjoint(idx_ptr, len, out_keys_ptr, out_cap)
        || !ranges_disjoint(out_idx_ptr, out_cap, out_keys_ptr, out_cap)
    {
        return 0;
    }
    let (Some(keys), Some(indices), Some(out_idx), Some(out_keys)) = (
        unsafe { slice_from_raw(keys_ptr, len) },
        unsafe { slice_from_raw(idx_ptr, len) },
        unsafe { slice_from_raw_mut(out_idx_ptr, out_cap) },
        unsafe { slice_from_raw_mut(out_keys_ptr, out_cap) },
    ) else {
        return 0;
    };
    framediff_select_top_k(keys, indices, k, out_idx, out_keys)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_async_framediff_compare_metrics(
    a_ptr: *const f32,
    b_ptr: *const f32,
    len: usize,
    out_m: *mut FrameDiffMetricsOut,
) -> u8 {
    if !mut_ptr_ok(out_m)
        || !ranges_disjoint(a_ptr, len, out_m, 1)
        || !ranges_disjoint(b_ptr, len, out_m, 1)
    {
        return 0;
    }
    let (Some(a), Some(b)) = (
        unsafe { slice_from_raw(a_ptr, len) },
        unsafe { slice_from_raw(b_ptr, len) },
    ) else {
        return 0;
    };
    unsafe { out_m.write(framediff_compare_metrics(a, b)) };
    1
}

// ===========================================================================
// Miri-Safe FFI Tests (Null, Alignment, Aliasing & Round-Trip)
// ===========================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::MisalignedBuf;
    use core::ptr;

    #[test]
    fn miri_async_jobs_null_alignment_and_aliasing_guards() {
        let mut mis = MisalignedBuf::<128>::zeroed();

        // Null & misaligned out-pointers refused cleanly
        unsafe {
            assert_eq!(cxrs_p19_async_wave_init(ptr::null_mut(), ptr::null_mut()), 0);
            assert_eq!(cxrs_p19_async_wave_pack_resref(b"abc".as_ptr(), 3, ptr::null_mut()), 0);
            assert_eq!(
                cxrs_p19_async_wave_pack_resref(b"abc".as_ptr(), 3, mis.mut_ptr::<WaveResRefKey>()),
                0
            );
            assert_eq!(
                cxrs_p19_async_wave_validate_riff(400, 2, 44100, mis.mut_ptr::<WaveRiffParamsOut>()),
                0
            );
            assert_eq!(cxrs_p19_async_wave_probe(1, 2, 0, mis.mut_ptr::<WaveProbeOut>()), 0);
            assert_eq!(
                cxrs_p19_async_wave_snapshot(mis.mut_ptr::<WaveTelemetrySnapshot>()),
                0
            );
            assert_eq!(
                cxrs_p19_async_slot_queue_new(8, mis.mut_ptr::<SlotQueueCounters>()),
                0
            );
            assert_eq!(cxrs_p19_async_slot_queue_has_room(ptr::null()), 0);
            assert_eq!(cxrs_p19_async_movie_rows_of(0, 0, 64, 64, 4, ptr::null_mut()), 0);
            assert_eq!(
                cxrs_p19_async_movie_i420_packed(64, 64, mis.mut_ptr::<MovieI420LayoutOut>()),
                0
            );
            assert_eq!(
                cxrs_p19_async_framediff_step_gate(5, 0, 0, mis.mut_ptr::<FrameDiffGateOut>()),
                0
            );
            assert_eq!(
                cxrs_p19_async_framediff_compare_metrics(
                    ptr::null(),
                    ptr::null(),
                    4,
                    mis.mut_ptr::<FrameDiffMetricsOut>(),
                ),
                0
            );
        }

        // Aliasing guards refuse overlapping src/dst buffers
        let mut buf = [0u8; 64];
        unsafe {
            assert_eq!(
                cxrs_p19_async_cube_rotate(buf.as_ptr(), 9, 3, 1, 1, buf.as_mut_ptr(), 9),
                0
            );
            assert_eq!(
                cxrs_p19_async_movie_rows_widen(3, 2, 2, 8, buf.as_ptr(), 16, buf.as_mut_ptr(), 16),
                0
            );
        }
        let mut keys = [1i64, 2, 3];
        unsafe {
            assert_eq!(
                cxrs_p19_async_slot_filter_keys(keys.as_ptr(), 3, 0, keys.as_mut_ptr(), 3),
                0
            );
        }
    }

    #[test]
    fn miri_async_jobs_round_trips() {
        // WaveAsync FFI round-trip
        let mut key = WaveResRefKey::default();
        let mut wav = [0u8; 146];
        let mut out_wav = [0u8; 146];
        let mut snap = WaveTelemetrySnapshot::default();
        unsafe {
            assert_eq!(cxrs_p19_async_wave_pack_resref(b"Amb_01".as_ptr(), 6, &mut key), 1);
            assert_eq!(cxrs_p19_async_wave_write_riff(wav.as_mut_ptr(), wav.len(), 100, 2, 44100), 1);
            let generation = cxrs_p19_async_wave_clear_cache();
            assert_eq!(
                cxrs_p19_async_wave_store_decoded(key.lo, key.hi, wav.as_ptr(), wav.len(), generation, 0),
                1
            );
            assert_eq!(cxrs_p19_async_wave_lookup_len(key.lo, key.hi), 146);
            assert_eq!(
                cxrs_p19_async_wave_copy_cached(key.lo, key.hi, out_wav.as_mut_ptr(), out_wav.len()),
                146
            );
            assert_eq!(out_wav, wav);
            assert_eq!(cxrs_p19_async_wave_snapshot(&mut snap), 1);
            assert_eq!(snap.cached_bytes, 146);
            cxrs_p19_async_wave_clear_cache();
        }

        // SlotJobTable + CubeStrip + MovieRows + FrameDiff FFI round-trip
        let mut q = SlotQueueCounters::default();
        let mut mr = MovieRowsOut::default();
        let mut fg = FrameDiffGateOut::default();
        let mut metrics = FrameDiffMetricsOut::default();
        unsafe {
            assert_eq!(cxrs_p19_async_slot_queue_new(4, &mut q), 1);
            assert_eq!(cxrs_p19_async_slot_queue_offer(&mut q), 1);
            assert_eq!(cxrs_p19_async_slot_queue_claim_worker(&mut q), 1);
            assert_eq!(cxrs_p19_async_slot_queue_worker_finish(&mut q, q.generation), 1);
            assert_eq!(cxrs_p19_async_slot_queue_take(&mut q), 1);

            let src = [1u8, 2, 3, 4, 5, 6, 7, 8, 9];
            let mut dst = [0u8; 9];
            assert_eq!(cxrs_p19_async_cube_rotate(src.as_ptr(), 9, 3, 1, 1, dst.as_mut_ptr(), 9), 1);
            assert_eq!(dst, [7, 4, 1, 8, 5, 2, 9, 6, 3]);

            assert_eq!(cxrs_p19_async_movie_rows_of(1, 1, 854, 480, 4, &mut mr), 1);
            assert_eq!(mr.pitch, 2564);

            assert_eq!(cxrs_p19_async_framediff_step_gate(1, 0, 0, &mut fg), 1);
            assert_eq!(fg.should_dump, 1);

            let a = [1.0f32, 3.0];
            let b = [1.0f32, 5.0];
            assert_eq!(cxrs_p19_async_framediff_compare_metrics(a.as_ptr(), b.as_ptr(), 2, &mut metrics), 1);
            assert_eq!(metrics.valid_count, 2);
            assert_eq!(metrics.max_abs, 2.0);

            assert_eq!(cxrs_p19_async_lod_box_flags(0, 0, 1), 1);
            assert_eq!(cxrs_p19_async_lod_box_flags(1, 0, 1), 2);
            assert_eq!(cxrs_p19_async_lod_box_flags(1, 1, 1), 6);
            assert_eq!(
                cxrs_p19_async_lod_character_level(1.0, 20.0, 540.0, 1, 1, 0, 60.0, 25.0, 1.0),
                1
            );
            assert_eq!(
                cxrs_p19_async_lod_character_level(1.0, 20.0, 540.0, 1, 1, 1, 60.0, 25.0, 1.0),
                0
            );
            assert_eq!(
                cxrs_p19_async_lod_cull_thresholds(
                    1,
                    550.0,
                    240.0,
                    1,
                    1,
                    60.0,
                    25.0,
                    1.0,
                    core::ptr::null_mut(),
                ),
                0
            );
            let mut ct = MeshLodCullThreshOut::default();
            assert_eq!(
                cxrs_p19_async_lod_cull_thresholds(1, 550.0, 240.0, 1, 1, 60.0, 25.0, 2.0, &mut ct),
                1
            );
            assert_eq!(ct.lod_px1, 275.0);
            assert_eq!(ct.lod_px2, 120.0);
            assert_eq!(ct.char_lod_px1, 30.0);
            assert_eq!(ct.char_lod_px2, 12.5);
            assert_eq!(ct.player_full, 1);
        }
    }

    #[test]
    fn miri_a_chart_tally_is_counted_saved_and_added_to() {
        let (limit, free, now) = (8192i64 << 20, u64::MAX, 1_800_000_000i64);
        let mut saved = [0u8; 28];
        let mut next = [0u8; 28];
        // version 1, 0x0201 bytes of charts, 0x0403 of bakes, and 1800000000 = 0x6B49D200
        let counted = *b"\x01\0\0\0\x01\x02\0\0\0\0\0\0\x03\x04\0\0\0\0\0\0\x00\xd2\x49\x6b\0\0\0\0";
        unsafe {
            assert_eq!(cxrs_p19_async_chart_tally_counted(0x0201, 0x0403, now, saved.as_mut_ptr(), 28), 1);
            assert_eq!(saved, counted);
            assert_eq!(
                cxrs_p19_async_chart_tally_add(saved.as_ptr(), 28, 0x10, -3, limit, free, now, next.as_mut_ptr(), 28),
                1
            );
            assert_eq!((next[4], next[5], next[12], next[13]), (0x11, 0x02, 0x00, 0x04));

            // none saved, and room for less than a tally
            assert_eq!(
                cxrs_p19_async_chart_tally_add(ptr::null(), 0, 0, 0, limit, free, now, next.as_mut_ptr(), 28),
                0
            );
            assert_eq!(cxrs_p19_async_chart_tally_counted(1, 2, now, next.as_mut_ptr(), 27), 0);
            assert_eq!(cxrs_p19_async_chart_tally_counted(1, 2, now, ptr::null_mut(), 28), 0);

            let (mut charts, mut bakes) = (0u64, 0u64);
            assert_eq!(cxrs_p19_async_chart_shares(limit, 0, free, &mut charts, &mut bakes), 1);
            assert_eq!((charts, bakes), (2048 << 20, 6144 << 20));
            assert_eq!(cxrs_p19_async_chart_shares(limit, 0, free, &mut charts, ptr::null_mut()), 0);
        }
    }
}
