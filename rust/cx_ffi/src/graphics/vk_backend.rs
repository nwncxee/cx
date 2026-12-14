//! Phase 16 Slice 4 (`vk_backend_p16`) C ABI exports and Miri alignment-guard tests for
//! `cx_core::vk_backend_core`:
//! - Latency pacing (`VkBackend.Latency`)
//! - Present, swapchain, resize & screen (`VkBackend.Present`, `VkBackend.Screen`)
//! - Residency, memory & pipeline cache (`VkBackend.Residency`, `VkBackend.Memory`, `VkBackend.Cache`)
//! - Timing, tally, stall & depth range (`VkBackend.Timing`, `VkBackend.Tally`, `VkBackend.Stall`, `VkBackend.DepthRange`)
//! - Transfer, copy & readback (`VkBackend.Transfer`, `VkBackend.Copy`, `VkBackend.Readback`)
//! - Upscale (FSR 3.1) & DoF (`VkBackend.Upscale`, `VkBackend.Dof`)
//!
//! All multi-field struct outputs are returned via out-pointers for Win64 ABI compliance.

use core::mem::size_of;

use cx_core::graphics::vk::backend::{
    AfterPresentPlan, BeforePresentPlan, BeginRenderSubmitPlan, CopyDstExtent, DepthRangeF32,
    FlipRowsResult, Fnv64TrimResult, FramePeakState, FsrClampedParams, HandoverScope,
    HeapLimitResult, ImageRegionCheck, MAX_MEMORY_HEAPS, MAX_PASS_PAIRS, MAX_TIMING_SLOTS,
    NvModeApplied, NvTimingAccum, PassTsAction, PassTsState, SizeSettleState, SleepPlan,
    SurfaceExtentPlan, TallyRecordPlan, ViewportFlipI32, vk_accumulate_nv_timing,
    vk_align_upload_cursor, vk_async_inflight_bytes_sub, vk_async_upload_image_eligible,
    vk_blit_filter_is_linear, vk_buffer_is_high_priority, vk_buffer_overflow_policy, vk_chain_fits,
    vk_clear_depth_layers_valid, vk_compute_heap_limits, vk_copy_buf_range_valid,
    vk_copy_dst_extent, vk_copy_size_mismatch, vk_covers_whole_mip, vk_create_refusal_holds,
    vk_depth_range_clamp, vk_dof_params_valid, vk_dof_refusal, vk_dof_subgroup_caps_ok,
    vk_ffx_ready_decision, vk_ffx_ring_slot, vk_first_fill_eligible, vk_flip_rows,
    vk_fnv1a_64_trim_nul, vk_fsr_clamp_params, vk_fsr_prewarm_allowed,
    vk_fsr_render_display_valid, vk_fsr_warm_matches, vk_handover_barrier_scope,
    vk_has_async_staging_room, vk_has_lazy_memory, vk_image_bytes, vk_image_is_high_priority,
    vk_image_overflow_policy, vk_image_region_inside, vk_is_no_room_result, vk_is_unified_memory,
    vk_largest_device_local_heap, vk_latency_after_present, vk_latency_before_present,
    vk_latency_begin_render_submit, vk_latency_nv_mode_applied, vk_latency_sleep_plan,
    vk_latency_sync_plan, vk_level_bytes, vk_min_interval_us, vk_needs_full_alias_init,
    vk_next_move_back_frame, vk_next_present_id, vk_next_submit_present_id,
    vk_normalize_owner_label, vk_pass_ts_begin, vk_pass_ts_close_pending, vk_pass_ts_end,
    vk_pick_low_latency, vk_pipeline_cache_can_start_save, vk_pipeline_cache_header_valid,
    vk_pipeline_cache_size_valid, vk_present_mode_for_interval, vk_present_result_action,
    vk_read_mapped_valid, vk_room_to_move_back, vk_select_present_mode, vk_should_try_move_back,
    vk_size_settle_clear, vk_size_settle_step, vk_staging_spare_idle, vk_stall_note_pending,
    vk_stall_ring_start, vk_stall_verdict, vk_surface_extent, vk_surface_format_ok,
    vk_surface_refusal, vk_swapchain_image_count, vk_tally_feature_of, vk_tally_hold_transition,
    vk_tally_record_pipeline, vk_ticks_to_ms, vk_timestamp_delta_ms, vk_timestamp_delta_ns,
    vk_timestamp_delta_ticks, vk_update_frame_peaks, vk_use_inline_buffer_update,
    vk_viewport_flip, vk_when_done_decision, vk_when_done_stamp,
};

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
// 1. Latency Pacing
// ===========================================================================

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p16_vk_pick_low_latency(
    vendor_id: u32,
    has_nv_ext: u8,
    has_present_id_ext: u8,
    has_present_id_feature: u8,
    has_amd_ext: u8,
    has_amd_feature: u8,
) -> u8 {
    vk_pick_low_latency(
        vendor_id,
        has_nv_ext != 0,
        has_present_id_ext != 0,
        has_present_id_feature != 0,
        has_amd_ext != 0,
        has_amd_feature != 0,
    )
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p16_vk_next_present_id(frame_id: u64, last_present_id: u64) -> u64 {
    vk_next_present_id(frame_id, last_present_id)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p16_vk_next_submit_present_id(frame_id: u64, last_submit_id: u64) -> u64 {
    vk_next_submit_present_id(frame_id, last_submit_id)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p16_vk_min_interval_us(max_fps: u32) -> u32 {
    vk_min_interval_us(max_fps)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p16_vk_accumulate_nv_timing(
    present_id: u64,
    sim_start_us: u64,
    render_submit_end_us: u64,
    gpu_start_us: u64,
    gpu_end_us: u64,
    min_present_id: u64,
    acc: *mut NvTimingAccum,
) -> u8 {
    if !mut_ptr_ok(acc) {
        return 0;
    }
    u8::from(vk_accumulate_nv_timing(
        present_id,
        sim_start_us,
        render_submit_end_us,
        gpu_start_us,
        gpu_end_us,
        min_present_id,
        unsafe { &mut *acc },
    ))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p16_vk_latency_sync_plan(
    kind: u8,
    enabled: u8,
    has_swapchain: u8,
    swapchain_armed: u8,
    applied_mode: i32,
) -> u8 {
    vk_latency_sync_plan(
        kind,
        enabled != 0,
        has_swapchain != 0,
        swapchain_armed != 0,
        applied_mode,
    )
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p16_vk_latency_nv_mode_applied(
    applied_mode: i32,
    enabled: u8,
    frame_id: u64,
    out_plan: *mut NvModeApplied,
) -> u8 {
    if !mut_ptr_ok(out_plan) {
        return 0;
    }
    unsafe { *out_plan = vk_latency_nv_mode_applied(applied_mode, enabled != 0, frame_id) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p16_vk_latency_begin_render_submit(
    nv_swap_armed: u8,
    in_sim: u8,
    in_render: u8,
    frame_id: u64,
    last_present_id: u64,
    out_plan: *mut BeginRenderSubmitPlan,
) -> u8 {
    if !mut_ptr_ok(out_plan) {
        return 0;
    }
    unsafe {
        *out_plan = vk_latency_begin_render_submit(
            nv_swap_armed != 0,
            in_sim != 0,
            in_render != 0,
            frame_id,
            last_present_id,
        );
    }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p16_vk_latency_before_present(
    kind: u8,
    enabled: u8,
    amd_input_sent: u8,
    nv_swap_armed: u8,
    frame_id: u64,
    last_present_id: u64,
    out_plan: *mut BeforePresentPlan,
) -> u8 {
    if !mut_ptr_ok(out_plan) {
        return 0;
    }
    unsafe {
        *out_plan = vk_latency_before_present(
            kind,
            enabled != 0,
            amd_input_sent != 0,
            nv_swap_armed != 0,
            frame_id,
            last_present_id,
        );
    }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p16_vk_latency_after_present(
    nv_swap_armed: u8,
    can_timings: u8,
    present_id: u64,
    vk_result: i32,
    last_present_id: u64,
    poll_tick: i32,
    out_plan: *mut AfterPresentPlan,
) -> u8 {
    if !mut_ptr_ok(out_plan) {
        return 0;
    }
    unsafe {
        *out_plan = vk_latency_after_present(
            nv_swap_armed != 0,
            can_timings != 0,
            present_id,
            vk_result,
            last_present_id,
            poll_tick,
        );
    }
    1
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_p16_vk_latency_sleep_plan(
    kind: u8,
    low_latency: u8,
    swap_ready: u8,
    swapchain_armed: u8,
    nv_sleep_active: u8,
    presented_since_sleep: u8,
    frame_id: u64,
    last_present_id: u64,
    sleep_val: u64,
    out_plan: *mut SleepPlan,
) -> u8 {
    if !mut_ptr_ok(out_plan) {
        return 0;
    }
    unsafe {
        *out_plan = vk_latency_sleep_plan(
            kind,
            low_latency != 0,
            swap_ready != 0,
            swapchain_armed != 0,
            nv_sleep_active != 0,
            presented_since_sleep != 0,
            frame_id,
            last_present_id,
            sleep_val,
        );
    }
    1
}

// ===========================================================================
// 2. Present, Swapchain, Resize & Screen
// ===========================================================================

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p16_vk_present_mode_for_interval(interval: i32) -> i32 {
    vk_present_mode_for_interval(interval)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p16_vk_select_present_mode(
    want: i32,
    has_want: u8,
    has_mailbox: u8,
) -> i32 {
    vk_select_present_mode(want, has_want != 0, has_mailbox != 0)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p16_vk_create_refusal_holds(vk_result: i32, waits: i32) -> u8 {
    u8::from(vk_create_refusal_holds(vk_result, waits))
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn cxrs_p16_vk_chain_fits(
    live: u8,
    stale: u8,
    dictated: u8,
    have_mode: i32,
    have_w: i32,
    have_h: i32,
    want_mode: i32,
    want_w: i32,
    want_h: i32,
) -> u8 {
    u8::from(vk_chain_fits(
        live != 0,
        stale != 0,
        dictated != 0,
        have_mode,
        have_w,
        have_h,
        want_mode,
        want_w,
        want_h,
    ))
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_p16_vk_surface_extent(
    cur_w: u32,
    cur_h: u32,
    min_w: u32,
    min_h: u32,
    max_w: u32,
    max_h: u32,
    want_w: i32,
    want_h: i32,
    out_plan: *mut SurfaceExtentPlan,
) -> u8 {
    if !mut_ptr_ok(out_plan) {
        return 0;
    }
    unsafe {
        *out_plan = vk_surface_extent(cur_w, cur_h, min_w, min_h, max_w, max_h, want_w, want_h);
    }
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p16_vk_swapchain_image_count(
    min_image_count: u32,
    max_image_count: u32,
    desired: u32,
) -> u32 {
    vk_swapchain_image_count(min_image_count, max_image_count, desired)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p16_vk_surface_refusal(usage_flags: u32) -> u8 {
    vk_surface_refusal(usage_flags)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p16_vk_present_result_action(vk_result: i32) -> u8 {
    vk_present_result_action(vk_result)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p16_vk_surface_format_ok(vk_format: i32, color_space: i32) -> u8 {
    u8::from(vk_surface_format_ok(vk_format, color_space))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p16_vk_flip_rows(
    height: i32,
    y: i32,
    h: i32,
    out_res: *mut FlipRowsResult,
) -> u8 {
    if !mut_ptr_ok(out_res) {
        return 0;
    }
    unsafe { *out_res = vk_flip_rows(height, y, h) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p16_vk_viewport_flip(
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    flip_h: i32,
    out_res: *mut ViewportFlipI32,
) -> u8 {
    if !mut_ptr_ok(out_res) {
        return 0;
    }
    unsafe { *out_res = vk_viewport_flip(x, y, w, h, flip_h) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p16_vk_size_settle_step(
    state: *mut SizeSettleState,
    a: i32,
    b: i32,
    c: i32,
    d: i32,
) -> u8 {
    if !mut_ptr_ok(state) {
        return 0;
    }
    u8::from(vk_size_settle_step(unsafe { &mut *state }, a, b, c, d))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p16_vk_size_settle_clear(state: *mut SizeSettleState) {
    if mut_ptr_ok(state) {
        vk_size_settle_clear(unsafe { &mut *state });
    }
}

// ===========================================================================
// 3. Residency, Memory & Pipeline Cache
// ===========================================================================

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p16_vk_image_is_high_priority(image_use: u16) -> u8 {
    u8::from(vk_image_is_high_priority(image_use))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p16_vk_buffer_is_high_priority(memory_kind: u8) -> u8 {
    u8::from(vk_buffer_is_high_priority(memory_kind))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p16_vk_image_overflow_policy(image_use: u16) -> u8 {
    vk_image_overflow_policy(image_use)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p16_vk_buffer_overflow_policy(buffer_use: u8) -> u8 {
    vk_buffer_overflow_policy(buffer_use)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p16_vk_is_no_room_result(vk_result: i32) -> u8 {
    u8::from(vk_is_no_room_result(vk_result))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p16_vk_room_to_move_back(
    device_block_bytes: i64,
    device_local_size: i64,
) -> u8 {
    u8::from(vk_room_to_move_back(device_block_bytes, device_local_size))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p16_vk_should_try_move_back(
    has_spilled: u8,
    frame: i64,
    next_move_back: i64,
    device_block_bytes: i64,
    device_local_size: i64,
) -> u8 {
    u8::from(vk_should_try_move_back(
        has_spilled != 0,
        frame,
        next_move_back,
        device_block_bytes,
        device_local_size,
    ))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p16_vk_next_move_back_frame(frame: i64) -> i64 {
    vk_next_move_back_frame(frame)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p16_vk_is_unified_memory(
    type_flags: *const u32,
    count: usize,
) -> u8 {
    let Some(flags) = (unsafe { slice_from_raw(type_flags, count) }) else {
        return 0;
    };
    u8::from(vk_is_unified_memory(flags))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p16_vk_has_lazy_memory(
    type_flags: *const u32,
    count: usize,
) -> u8 {
    let Some(flags) = (unsafe { slice_from_raw(type_flags, count) }) else {
        return 0;
    };
    u8::from(vk_has_lazy_memory(flags))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p16_vk_level_bytes(
    kind: u8,
    fmt: u8,
    w: i32,
    h: i32,
    d: i32,
    mip: i32,
) -> i64 {
    if w < 0 || h < 0 || d < 0 || mip < 0 || w > 65_536 || h > 65_536 || d > 4_096 {
        return 0;
    }
    vk_level_bytes(kind, fmt, w, h, d, mip)
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn cxrs_p16_vk_image_bytes(
    kind: u8,
    fmt: u8,
    w: i32,
    h: i32,
    d: i32,
    mips: i32,
    layers: i32,
    samples: i32,
) -> i64 {
    if w < 0
        || h < 0
        || d < 0
        || mips < 0
        || mips > 32
        || w > 65_536
        || h > 65_536
        || d > 4_096
        || layers < 0
        || layers > 16_384
        || samples < 0
        || samples > 64
    {
        return 0;
    }
    vk_image_bytes(kind, fmt, w, h, d, mips, layers, samples)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p16_vk_compute_heap_limits(
    cap_mib: i64,
    heap_sizes: *const u64,
    heap_flags: *const u32,
    heap_count: usize,
    out_limits: *mut u64,
    out_cap: usize,
    out_res: *mut HeapLimitResult,
) -> u8 {
    if !mut_ptr_ok(out_res) || heap_count > MAX_MEMORY_HEAPS || out_cap < heap_count {
        return 0;
    }
    let Some(sizes) = (unsafe { slice_from_raw(heap_sizes, heap_count) }) else {
        return 0;
    };
    let Some(flags) = (unsafe { slice_from_raw(heap_flags, heap_count) }) else {
        return 0;
    };
    let Some(limits) = (unsafe { slice_from_raw_mut(out_limits, out_cap) }) else {
        return 0;
    };
    let res = vk_compute_heap_limits(cap_mib, sizes, flags, limits);
    unsafe { *out_res = res };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p16_vk_largest_device_local_heap(
    heap_sizes: *const u64,
    heap_flags: *const u32,
    heap_count: usize,
) -> i32 {
    if heap_count > MAX_MEMORY_HEAPS {
        return -1;
    }
    let Some(sizes) = (unsafe { slice_from_raw(heap_sizes, heap_count) }) else {
        return -1;
    };
    let Some(flags) = (unsafe { slice_from_raw(heap_flags, heap_count) }) else {
        return -1;
    };
    vk_largest_device_local_heap(sizes, flags)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p16_vk_normalize_owner_label(
    label_ptr: *const u8,
    label_len: usize,
    out_ptr: *mut u8,
    out_cap: usize,
) -> usize {
    let src = unsafe { bytes_from_raw(label_ptr, label_len) };
    let dst = unsafe { bytes_from_raw_mut(out_ptr, out_cap) };
    vk_normalize_owner_label(src, dst)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p16_vk_pipeline_cache_header_valid(
    data_ptr: *const u8,
    data_len: usize,
    expected_vendor: u32,
    expected_device: u32,
    expected_uuid16: *const u8,
) -> u8 {
    if expected_uuid16.is_null() {
        return 0;
    }
    let mut uuid = [0u8; 16];
    unsafe { core::ptr::copy_nonoverlapping(expected_uuid16, uuid.as_mut_ptr(), 16) };
    let data = unsafe { bytes_from_raw(data_ptr, data_len) };
    u8::from(vk_pipeline_cache_header_valid(
        data,
        expected_vendor,
        expected_device,
        &uuid,
    ))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p16_vk_pipeline_cache_can_start_save(
    dirty: u8,
    has_cache: u8,
    wait: u8,
    writer_alive: u8,
) -> u8 {
    vk_pipeline_cache_can_start_save(dirty != 0, has_cache != 0, wait != 0, writer_alive != 0)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p16_vk_pipeline_cache_size_valid(data_size: usize) -> u8 {
    u8::from(vk_pipeline_cache_size_valid(data_size))
}

// ===========================================================================
// 4. Timing, Tally, Stall & DepthRange
// ===========================================================================

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p16_vk_timestamp_delta_ticks(begin: u64, end: u64) -> u64 {
    vk_timestamp_delta_ticks(begin, end)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p16_vk_timestamp_delta_ns(begin: u64, end: u64, tick_ns: f64) -> f64 {
    vk_timestamp_delta_ns(begin, end, tick_ns)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p16_vk_timestamp_delta_ms(begin: u64, end: u64, tick_ns: f64) -> f64 {
    vk_timestamp_delta_ms(begin, end, tick_ns)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p16_vk_ticks_to_ms(ticks: i64, freq: i64) -> f64 {
    vk_ticks_to_ms(ticks, freq)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p16_vk_pass_ts_begin(
    pass_slot: i32,
    pass_timing: u8,
    state: *mut PassTsState,
    out_act: *mut PassTsAction,
) -> u8 {
    if !mut_ptr_ok(state)
        || !mut_ptr_ok(out_act)
        || pass_slot < 0
        || pass_slot >= MAX_TIMING_SLOTS
    {
        return 0;
    }
    let st = unsafe { &mut *state };
    if st.pair_count < 0 || st.pair_count > MAX_PASS_PAIRS || st.depth < 0 {
        return 0;
    }
    unsafe { *out_act = vk_pass_ts_begin(pass_slot, pass_timing != 0, st) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p16_vk_pass_ts_end(
    pass_slot: i32,
    state: *mut PassTsState,
    out_act: *mut PassTsAction,
) -> u8 {
    if !mut_ptr_ok(state)
        || !mut_ptr_ok(out_act)
        || pass_slot < 0
        || pass_slot >= MAX_TIMING_SLOTS
    {
        return 0;
    }
    let st = unsafe { &mut *state };
    if st.pair_count < 0
        || st.pair_count > MAX_PASS_PAIRS
        || st.depth < 0
        || (st.active != 0 && st.pair_count >= MAX_PASS_PAIRS)
    {
        return 0;
    }
    unsafe { *out_act = vk_pass_ts_end(pass_slot, st) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p16_vk_pass_ts_close_pending(
    pass_slot: i32,
    state: *mut PassTsState,
    out_act: *mut PassTsAction,
) -> u8 {
    if !mut_ptr_ok(state)
        || !mut_ptr_ok(out_act)
        || pass_slot < 0
        || pass_slot >= MAX_TIMING_SLOTS
    {
        return 0;
    }
    let st = unsafe { &mut *state };
    if st.pair_count < 0
        || st.pair_count > MAX_PASS_PAIRS
        || (st.active != 0 && st.pair_count >= MAX_PASS_PAIRS)
    {
        return 0;
    }
    unsafe { *out_act = vk_pass_ts_close_pending(pass_slot, st) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p16_vk_fnv1a_64_trim_nul(
    ptr: *const u8,
    len: usize,
    out_res: *mut Fnv64TrimResult,
) -> u8 {
    if !mut_ptr_ok(out_res) {
        return 0;
    }
    let bytes = unsafe { bytes_from_raw(ptr, len) };
    unsafe { *out_res = vk_fnv1a_64_trim_nul(bytes) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p16_vk_update_frame_peaks(
    inline_bytes: i64,
    staged_bytes: i64,
    translate_ticks: i64,
    state: *mut FramePeakState,
) -> u8 {
    if !mut_ptr_ok(state) {
        return 0;
    }
    vk_update_frame_peaks(inline_bytes, staged_bytes, translate_ticks, unsafe {
        &mut *state
    });
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p16_vk_tally_feature_of(ptr: *const u8, len: usize) -> i32 {
    vk_tally_feature_of(unsafe { bytes_from_raw(ptr, len) })
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p16_vk_tally_hold_transition(
    was_under_hold: u8,
    new_under_hold: u8,
    has_lifted_at: u8,
) -> u8 {
    vk_tally_hold_transition(was_under_hold != 0, new_under_hold != 0, has_lifted_at != 0)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p16_vk_tally_record_pipeline(
    under_hold: u8,
    in_window: u8,
    material: u8,
    feat: i32,
    missed_count: i32,
    others_count: i32,
    out_plan: *mut TallyRecordPlan,
) -> u8 {
    if !mut_ptr_ok(out_plan) {
        return 0;
    }
    unsafe {
        *out_plan = vk_tally_record_pipeline(
            under_hold != 0,
            in_window != 0,
            material != 0,
            feat,
            missed_count,
            others_count,
        );
    }
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p16_vk_stall_verdict(
    transfer_wait: i64,
    async_wait: i64,
    acquire: u8,
    async_done: i64,
    transfer_done: i64,
) -> u8 {
    vk_stall_verdict(
        transfer_wait,
        async_wait,
        acquire != 0,
        async_done,
        transfer_done,
    )
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p16_vk_stall_note_pending(value: i64, after: i64, done: i64) -> u8 {
    u8::from(vk_stall_note_pending(value, after, done))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p16_vk_stall_ring_start(count: i64, ring_cap: i64) -> i64 {
    if ring_cap <= 0 {
        return 0;
    }
    vk_stall_ring_start(count, ring_cap)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p16_vk_depth_range_clamp(
    min_d: f32,
    max_d: f32,
    out_res: *mut DepthRangeF32,
) -> u8 {
    if !mut_ptr_ok(out_res) {
        return 0;
    }
    unsafe { *out_res = vk_depth_range_clamp(min_d, max_d) };
    1
}

// ===========================================================================
// 5. Transfer, Copy & Readback
// ===========================================================================

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p16_vk_has_async_staging_room(
    has_transfer: u8,
    in_flight_count: usize,
    open_block_count: usize,
    in_flight_bytes: u64,
    open_bytes: u64,
    want_bytes: i64,
) -> u8 {
    u8::from(vk_has_async_staging_room(
        has_transfer != 0,
        in_flight_count,
        open_block_count,
        in_flight_bytes,
        open_bytes,
        want_bytes,
    ))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p16_vk_align_upload_cursor(at: u64, len: u64) -> u64 {
    vk_align_upload_cursor(at, len)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p16_vk_use_inline_buffer_update(offset: i64, bytes: i64) -> u8 {
    u8::from(vk_use_inline_buffer_update(offset, bytes))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p16_vk_async_upload_image_eligible(
    has_group: u8,
    image_use: u16,
    fmt: u8,
    layout: u32,
) -> u8 {
    u8::from(vk_async_upload_image_eligible(
        has_group != 0,
        image_use,
        fmt,
        layout,
    ))
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn cxrs_p16_vk_first_fill_eligible(
    is_mips: u8,
    is_buffer: u8,
    buf_found: u8,
    buf_epoch: i64,
    buf_memory: u8,
    img_mipped: u8,
    img_found: u8,
    img_layout: u32,
    img_use: u16,
    img_fmt: u8,
) -> u8 {
    u8::from(vk_first_fill_eligible(
        is_mips != 0,
        is_buffer != 0,
        buf_found != 0,
        buf_epoch,
        buf_memory,
        img_mipped != 0,
        img_found != 0,
        img_layout,
        img_use,
        img_fmt,
    ))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p16_vk_staging_spare_idle(submits: i64, spare_at: i64) -> u8 {
    u8::from(vk_staging_spare_idle(submits, spare_at))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p16_vk_async_inflight_bytes_sub(in_flight: u64, block_bytes: u64) -> u64 {
    vk_async_inflight_bytes_sub(in_flight, block_bytes)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p16_vk_handover_barrier_scope(
    acquire: u8,
    settled_layout: u32,
    shader_stages: u64,
    mesh_stages: u64,
    out_scope: *mut HandoverScope,
) -> u8 {
    if !mut_ptr_ok(out_scope) {
        return 0;
    }
    unsafe {
        *out_scope = vk_handover_barrier_scope(
            acquire != 0,
            settled_layout,
            shader_stages,
            mesh_stages,
        );
    }
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p16_vk_copy_size_mismatch(src_fmt: u8, dst_fmt: u8) -> u8 {
    vk_copy_size_mismatch(src_fmt, dst_fmt)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p16_vk_copy_dst_extent(
    src_fmt: u8,
    dst_fmt: u8,
    w: i32,
    h: i32,
    out_ext: *mut CopyDstExtent,
) -> u8 {
    if !mut_ptr_ok(out_ext) {
        return 0;
    }
    unsafe { *out_ext = vk_copy_dst_extent(src_fmt, dst_fmt, w, h) };
    1
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_p16_vk_image_region_inside(
    kind: u8,
    img_w: i32,
    img_h: i32,
    img_d: i32,
    mips: i32,
    layers: i32,
    mip: i32,
    x: i32,
    y: i32,
    z: i32,
    w: i32,
    h: i32,
    d: i32,
    out_check: *mut ImageRegionCheck,
) -> u8 {
    if !mut_ptr_ok(out_check)
        || img_w < 0
        || img_h < 0
        || img_d < 0
        || layers < 0
        || layers > i32::MAX / 6
    {
        return 0;
    }
    unsafe {
        *out_check = vk_image_region_inside(
            kind, img_w, img_h, img_d, mips, layers, mip, x, y, z, w, h, d,
        );
    }
    1
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn cxrs_p16_vk_covers_whole_mip(
    kind: u8,
    img_w: i32,
    img_h: i32,
    img_d: i32,
    mip: i32,
    x: i32,
    y: i32,
    z: i32,
    w: i32,
    h: i32,
    d: i32,
) -> u8 {
    if img_w < 0 || img_h < 0 || img_d < 0 || mip < 0 {
        return 0;
    }
    u8::from(vk_covers_whole_mip(
        kind, img_w, img_h, img_d, mip, x, y, z, w, h, d,
    ))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p16_vk_needs_full_alias_init(
    has_group: u8,
    group_owner: u32,
    member_id: u32,
    layout: u32,
) -> u8 {
    u8::from(vk_needs_full_alias_init(
        has_group != 0,
        group_owner,
        member_id,
        layout,
    ))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p16_vk_blit_filter_is_linear(requested_linear: u8, src_fmt: u8) -> u8 {
    u8::from(vk_blit_filter_is_linear(requested_linear != 0, src_fmt))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p16_vk_clear_depth_layers_valid(
    first_layer: i32,
    layer_count: i32,
    total_layers: i32,
) -> u8 {
    u8::from(vk_clear_depth_layers_valid(
        first_layer,
        layer_count,
        total_layers,
    ))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p16_vk_read_mapped_valid(
    memory_kind: u8,
    offset: i64,
    dst_len: i64,
    buf_bytes: i64,
) -> u8 {
    u8::from(vk_read_mapped_valid(memory_kind, offset, dst_len, buf_bytes))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p16_vk_copy_buf_range_valid(
    src_offset: i64,
    dst_offset: i64,
    bytes: i64,
    src_bytes: i64,
    dst_bytes: i64,
) -> u8 {
    u8::from(vk_copy_buf_range_valid(
        src_offset, dst_offset, bytes, src_bytes, dst_bytes,
    ))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p16_vk_when_done_stamp(ran: u8, on_async_lane: u8, submits: i64) -> i64 {
    vk_when_done_stamp(ran != 0, on_async_lane != 0, submits)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p16_vk_when_done_decision(at: i64, completed: i64) -> u8 {
    vk_when_done_decision(at, completed)
}

// ===========================================================================
// 6. Upscale (FSR 3.1) & DoF
// ===========================================================================

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p16_vk_fsr_prewarm_allowed(
    max_w: i32,
    max_h: i32,
    disp_w: i32,
    disp_h: i32,
    has_ctx: u8,
    has_refusal: u8,
    has_warm_thread: u8,
) -> u8 {
    u8::from(vk_fsr_prewarm_allowed(
        max_w,
        max_h,
        disp_w,
        disp_h,
        has_ctx != 0,
        has_refusal != 0,
        has_warm_thread != 0,
    ))
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn cxrs_p16_vk_ffx_ready_decision(
    has_refusal: u8,
    has_ctx: u8,
    cur_a: i32,
    cur_b: i32,
    cur_c: i32,
    cur_d: i32,
    want_a: i32,
    want_b: i32,
    want_c: i32,
    want_d: i32,
) -> u8 {
    vk_ffx_ready_decision(
        has_refusal != 0,
        has_ctx != 0,
        cur_a,
        cur_b,
        cur_c,
        cur_d,
        want_a,
        want_b,
        want_c,
        want_d,
    )
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn cxrs_p16_vk_fsr_warm_matches(
    has_ctx: u8,
    warm_max_w: i32,
    warm_max_h: i32,
    warm_disp_w: i32,
    warm_disp_h: i32,
    want_max_w: i32,
    want_max_h: i32,
    want_disp_w: i32,
    want_disp_h: i32,
) -> u8 {
    u8::from(vk_fsr_warm_matches(
        has_ctx != 0,
        warm_max_w,
        warm_max_h,
        warm_disp_w,
        warm_disp_h,
        want_max_w,
        want_max_h,
        want_disp_w,
        want_disp_h,
    ))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p16_vk_ffx_ring_slot(dispatches: i64, ring_len: i32) -> i32 {
    if dispatches < 0 || ring_len <= 0 {
        return 0;
    }
    vk_ffx_ring_slot(dispatches, ring_len)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p16_vk_fsr_render_display_valid(
    render_w: i32,
    render_h: i32,
    disp_w: i32,
    disp_h: i32,
) -> u8 {
    u8::from(vk_fsr_render_display_valid(
        render_w, render_h, disp_w, disp_h,
    ))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p16_vk_dof_refusal(waves: u8, linear_depth: u8) -> u8 {
    vk_dof_refusal(waves != 0, linear_depth != 0)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p16_vk_dof_subgroup_caps_ok(subgroup_ops: u32, subgroup_stages: u32) -> u8 {
    u8::from(vk_dof_subgroup_caps_ok(subgroup_ops, subgroup_stages))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p16_vk_fsr_clamp_params(
    jitter_x: f32,
    jitter_y: f32,
    frame_ms: f32,
    fov_y: f32,
    sharpness: f32,
    reactive_scale: f32,
    out_params: *mut FsrClampedParams,
) -> u8 {
    if !mut_ptr_ok(out_params) {
        return 0;
    }
    unsafe {
        *out_params = vk_fsr_clamp_params(
            jitter_x,
            jitter_y,
            frame_ms,
            fov_y,
            sharpness,
            reactive_scale,
        );
    }
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p16_vk_dof_params_valid(
    coc_scale: f32,
    focus_near: f32,
    focus_far: f32,
    depth_min: f32,
    depth_max: f32,
) -> u8 {
    u8::from(vk_dof_params_valid(
        coc_scale, focus_near, focus_far, depth_min, depth_max,
    ))
}

// ===========================================================================
// Miri-clean FFI Tests & Alignment Guards
// ===========================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::MisalignedBuf;
    use cx_core::graphics::vk::backend::{
        FMT_RGBA8, IMAGE_KIND_TEX2D, LOW_LATENCY_NV2, REGION_OK, STALL_VERDICT_TRANSFER,
        VK_MEMORY_HEAP_DEVICE_LOCAL_BIT, VK_PRESENT_MODE_FIFO, VK_SUCCESS,
    };

    #[test]
    fn ffi_roundtrip_all_subsystems() {
        unsafe {
            assert_eq!(cxrs_p16_vk_pick_low_latency(0x10DE, 1, 1, 1, 0, 0), LOW_LATENCY_NV2);
            let mut acc = NvTimingAccum::default();
            assert_eq!(
                cxrs_p16_vk_accumulate_nv_timing(11, 1000, 3000, 5000, 13000, 10, &mut acc),
                1
            );
            assert_eq!(acc.sample_count, 1);

            let mut ext = SurfaceExtentPlan::default();
            assert_eq!(
                cxrs_p16_vk_surface_extent(u32::MAX, u32::MAX, 640, 480, 1600, 900, 1920, 1080, &mut ext),
                1
            );
            assert_eq!((ext.width, ext.height, ext.dictated), (1600, 900, 0));

            let mut flip = FlipRowsResult::default();
            assert_eq!(cxrs_p16_vk_flip_rows(4, 0, 2, &mut flip), 1);
            assert_eq!((flip.y, flip.h), (2, 2));

            let mut settle = SizeSettleState::default();
            for _ in 0..7 {
                assert_eq!(cxrs_p16_vk_size_settle_step(&mut settle, 1280, 720, 0, 0), 0);
            }
            assert_eq!(cxrs_p16_vk_size_settle_step(&mut settle, 1280, 720, 0, 0), 1);
            cxrs_p16_vk_size_settle_clear(&mut settle);
            assert_eq!(settle.held, 0);

            let sizes = [8u64 << 30, 16u64 << 30];
            let flags = [VK_MEMORY_HEAP_DEVICE_LOCAL_BIT, 0u32];
            let mut limits = [0u64; 2];
            let mut hres = HeapLimitResult::default();
            assert_eq!(
                cxrs_p16_vk_compute_heap_limits(
                    4096,
                    sizes.as_ptr(),
                    flags.as_ptr(),
                    2,
                    limits.as_mut_ptr(),
                    2,
                    &mut hres,
                ),
                1
            );
            assert_eq!(hres.applied, 1);
            assert_eq!(limits[0], 4096u64 << 20);

            let mut ts = PassTsState::default();
            let mut act = PassTsAction::default();
            assert_eq!(cxrs_p16_vk_pass_ts_begin(1, 1, &mut ts, &mut act), 1);
            assert_eq!((act.emit, act.query_index), (1, 128));
            assert_eq!(cxrs_p16_vk_pass_ts_end(1, &mut ts, &mut act), 1);
            assert_eq!((act.emit, act.query_index), (1, 129));

            let mut fnv = Fnv64TrimResult::default();
            assert_eq!(cxrs_p16_vk_fnv1a_64_trim_nul(b"pass\0\0".as_ptr(), 6, &mut fnv), 1);
            assert_eq!(fnv.trimmed_len, 4);

            assert_eq!(cxrs_p16_vk_stall_verdict(7, 4, 1, 4, 6), STALL_VERDICT_TRANSFER);

            let mut reg = ImageRegionCheck::default();
            assert_eq!(
                cxrs_p16_vk_image_region_inside(
                    IMAGE_KIND_TEX2D, 64, 64, 1, 4, 1, 0, 0, 0, 0, 64, 64, 1, &mut reg
                ),
                1
            );
            assert_eq!(reg.code, REGION_OK);
            assert_eq!(cxrs_p16_vk_level_bytes(IMAGE_KIND_TEX2D, FMT_RGBA8, 4, 4, 1, 0), 64);

            let mut dr = DepthRangeF32::default();
            assert_eq!(cxrs_p16_vk_depth_range_clamp(0.0, 1.0, &mut dr), 1);
            assert_eq!((dr.valid, dr.min, dr.max), (1, 0.0, 1.0));

            let mut fp = FsrClampedParams::default();
            assert_eq!(cxrs_p16_vk_fsr_clamp_params(2.0, -2.0, 16.0, 1.0, 0.5, 0.8, &mut fp), 1);
            assert_eq!((fp.jitter_x, fp.jitter_y), (0.5, -0.5));

            let mut ap = AfterPresentPlan::default();
            assert_eq!(cxrs_p16_vk_latency_after_present(1, 1, 5, VK_SUCCESS, 4, 0, &mut ap), 1);
            assert_eq!((ap.presented, ap.new_last_present_id), (1, 5));

            assert_eq!(cxrs_p16_vk_chain_fits(1, 0, 0, VK_PRESENT_MODE_FIFO, 1280, 720, VK_PRESENT_MODE_FIFO, 1280, 720), 1);
        }
    }

    #[test]
    fn ffi_alignment_and_null_guards_under_miri() {
        let mut buf_a = MisalignedBuf::<128>::zeroed();
        let mut buf_b = MisalignedBuf::<128>::zeroed();
        let mut buf_c = MisalignedBuf::<128>::zeroed();

        unsafe {
            assert_eq!(
                cxrs_p16_vk_accumulate_nv_timing(1, 10, 20, 30, 40, 0, buf_a.mut_ptr::<NvTimingAccum>()),
                0
            );
            assert_eq!(
                cxrs_p16_vk_latency_nv_mode_applied(-1, 1, 1, buf_a.mut_ptr::<NvModeApplied>()),
                0
            );
            assert_eq!(
                cxrs_p16_vk_latency_begin_render_submit(1, 1, 0, 1, 0, buf_a.mut_ptr::<BeginRenderSubmitPlan>()),
                0
            );
            assert_eq!(
                cxrs_p16_vk_latency_before_present(1, 1, 0, 1, 1, 0, buf_a.mut_ptr::<BeforePresentPlan>()),
                0
            );
            assert_eq!(
                cxrs_p16_vk_latency_after_present(1, 1, 1, 0, 0, 0, buf_a.mut_ptr::<AfterPresentPlan>()),
                0
            );
            assert_eq!(
                cxrs_p16_vk_latency_sleep_plan(1, 1, 1, 1, 1, 1, 1, 0, 0, buf_a.mut_ptr::<SleepPlan>()),
                0
            );
            assert_eq!(
                cxrs_p16_vk_surface_extent(100, 100, 1, 1, 100, 100, 100, 100, buf_a.mut_ptr::<SurfaceExtentPlan>()),
                0
            );
            assert_eq!(cxrs_p16_vk_flip_rows(4, 0, 2, buf_a.mut_ptr::<FlipRowsResult>()), 0);
            assert_eq!(cxrs_p16_vk_viewport_flip(0, 0, 4, 4, 4, buf_a.mut_ptr::<ViewportFlipI32>()), 0);
            assert_eq!(
                cxrs_p16_vk_size_settle_step(buf_a.mut_ptr::<SizeSettleState>(), 1, 2, 3, 4),
                0
            );
            cxrs_p16_vk_size_settle_clear(buf_a.mut_ptr::<SizeSettleState>());

            assert_eq!(cxrs_p16_vk_is_unified_memory(buf_a.ptr::<u32>(), 1), 0);
            assert_eq!(cxrs_p16_vk_has_lazy_memory(buf_a.ptr::<u32>(), 1), 0);
            assert_eq!(
                cxrs_p16_vk_compute_heap_limits(
                    1024,
                    buf_a.ptr::<u64>(),
                    buf_b.ptr::<u32>(),
                    1,
                    buf_c.mut_ptr::<u64>(),
                    1,
                    core::ptr::null_mut(),
                ),
                0
            );
            let mut hres = HeapLimitResult::default();
            assert_eq!(
                cxrs_p16_vk_compute_heap_limits(
                    1024,
                    buf_a.ptr::<u64>(),
                    buf_b.ptr::<u32>(),
                    1,
                    buf_c.mut_ptr::<u64>(),
                    1,
                    &mut hres,
                ),
                0
            );
            assert_eq!(
                cxrs_p16_vk_largest_device_local_heap(buf_a.ptr::<u64>(), buf_b.ptr::<u32>(), 1),
                -1
            );
            assert_eq!(
                cxrs_p16_vk_pipeline_cache_header_valid(b"".as_ptr(), 0, 0, 0, core::ptr::null()),
                0
            );

            assert_eq!(
                cxrs_p16_vk_pass_ts_begin(0, 1, buf_a.mut_ptr::<PassTsState>(), buf_b.mut_ptr::<PassTsAction>()),
                0
            );
            assert_eq!(
                cxrs_p16_vk_pass_ts_end(0, buf_a.mut_ptr::<PassTsState>(), buf_b.mut_ptr::<PassTsAction>()),
                0
            );
            assert_eq!(
                cxrs_p16_vk_pass_ts_close_pending(0, buf_a.mut_ptr::<PassTsState>(), buf_b.mut_ptr::<PassTsAction>()),
                0
            );
            assert_eq!(
                cxrs_p16_vk_fnv1a_64_trim_nul(b"x".as_ptr(), 1, buf_a.mut_ptr::<Fnv64TrimResult>()),
                0
            );
            assert_eq!(
                cxrs_p16_vk_update_frame_peaks(1, 2, 3, buf_a.mut_ptr::<FramePeakState>()),
                0
            );
            assert_eq!(
                cxrs_p16_vk_tally_record_pipeline(0, 1, 1, 0, 0, 0, core::ptr::null_mut()),
                0
            );
            assert_eq!(
                cxrs_p16_vk_depth_range_clamp(0.0, 1.0, buf_a.mut_ptr::<DepthRangeF32>()),
                0
            );
            assert_eq!(
                cxrs_p16_vk_handover_barrier_scope(0, 5, 1, 2, buf_a.mut_ptr::<HandoverScope>()),
                0
            );
            assert_eq!(
                cxrs_p16_vk_copy_dst_extent(FMT_RGBA8, FMT_RGBA8, 4, 4, buf_a.mut_ptr::<CopyDstExtent>()),
                0
            );
            assert_eq!(
                cxrs_p16_vk_image_region_inside(
                    0, 4, 4, 1, 1, 1, 0, 0, 0, 0, 4, 4, 1, buf_a.mut_ptr::<ImageRegionCheck>()
                ),
                0
            );
            assert_eq!(
                cxrs_p16_vk_fsr_clamp_params(0.0, 0.0, 16.0, 1.0, 0.0, 1.0, buf_a.mut_ptr::<FsrClampedParams>()),
                0
            );
        }
    }
}
