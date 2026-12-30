use super::*;

#[test]
fn latency_pick_vendor_and_feature_matrix() {
    // NVIDIA (0x10DE)
    assert_eq!(vk_pick_low_latency(0x10DE, true, true, true, false, false), LOW_LATENCY_NV2);
    assert_eq!(vk_pick_low_latency(0x10DE, true, false, false, false, false), LOW_LATENCY_NONE);
    assert_eq!(vk_pick_low_latency(0x10DE, true, true, false, false, false), LOW_LATENCY_NONE);

    // AMD (0x1002)
    assert_eq!(vk_pick_low_latency(0x1002, false, false, false, true, true), LOW_LATENCY_AMD);
    assert_eq!(vk_pick_low_latency(0x1002, false, false, false, true, false), LOW_LATENCY_NONE);

    // Dual extension preference
    assert_eq!(vk_pick_low_latency(0x10DE, true, true, true, true, true), LOW_LATENCY_NV2);
    assert_eq!(vk_pick_low_latency(0x1002, true, true, true, true, true), LOW_LATENCY_AMD);
    assert_eq!(vk_pick_low_latency(0x1002, true, true, true, true, false), LOW_LATENCY_NV2);

    // Unusual / integrated / software GPUs
    for vid in [0x8086u32, 0x106B, 0x5143, 0x10005] {
        assert_eq!(vk_pick_low_latency(vid, false, false, false, false, false), LOW_LATENCY_NONE);
    }
    assert_eq!(vk_pick_low_latency(0x8086, true, true, false, true, false), LOW_LATENCY_NONE);
    assert_eq!(vk_pick_low_latency(0x8086, false, false, false, true, true), LOW_LATENCY_AMD);
}

#[test]
fn latency_ids_timings_and_plans() {
    assert_eq!(vk_next_present_id(1, 0), 1);
    assert_eq!(vk_next_present_id(5, 4), 5);
    assert_eq!(vk_next_present_id(5, 5), 6);
    assert_eq!(vk_next_present_id(3, 10), 11);
    assert_eq!(vk_next_present_id(0, 0), 1);

    assert_eq!(vk_next_submit_present_id(1, 0), 1);
    assert_eq!(vk_next_submit_present_id(5, 5), 5);
    assert_eq!(vk_next_submit_present_id(6, 5), 6);
    assert_eq!(vk_next_submit_present_id(4, 5), 5);
    assert_eq!(vk_next_submit_present_id(0, 0), 1);

    assert_eq!(vk_min_interval_us(0), 0);
    assert_eq!(vk_min_interval_us(60), 16_666);
    assert_eq!(vk_min_interval_us(120), 8_333);

    // Mirrors LatencySelfCheck timing report sequence
    let mut acc = NvTimingAccum::default();
    assert!(!vk_accumulate_nv_timing(10, 1000, 3000, 5000, 13000, 10, &mut acc));
    assert_eq!(acc.sample_count, 0);
    assert_eq!(acc.last_present_id, 0);

    assert!(vk_accumulate_nv_timing(11, 1000, 3000, 5000, 13000, 10, &mut acc));
    assert!(!vk_accumulate_nv_timing(11, 1000, 3000, 5000, 13000, 10, &mut acc));
    assert!(!vk_accumulate_nv_timing(12, 20000, 22000, 0, 0, 10, &mut acc));
    assert_eq!((acc.sample_count, acc.last_present_id, acc.render_us_sum, acc.queue_us_sum), (1, 11, 12000, 2000));

    assert!(vk_accumulate_nv_timing(12, 20000, 23000, 22500, 30000, 10, &mut acc));
    assert_eq!((acc.sample_count, acc.last_present_id, acc.render_us_sum, acc.queue_us_sum), (2, 12, 22000, 2000));

    // Sync/marker/sleep state transitions
    assert_eq!(vk_latency_sync_plan(LOW_LATENCY_NV2, true, true, false, -1), LAT_SYNC_MARK_SWAP_STALE);
    assert_eq!(vk_latency_sync_plan(LOW_LATENCY_NV2, true, true, true, 0), LAT_SYNC_APPLY_NV_MODE);
    assert_eq!(vk_latency_sync_plan(LOW_LATENCY_AMD, false, true, false, 1), LAT_SYNC_SEND_AMD_OFF);

    let ap = vk_latency_after_present(true, true, 7, VK_SUCCESS, 6, 31);
    assert_eq!((ap.presented, ap.emit_present_end, ap.poll_timings, ap.new_last_present_id, ap.new_poll_tick), (1, 1, 1, 7, 32));

    let sp = vk_latency_sleep_plan(LOW_LATENCY_NV2, true, true, true, true, true, 7, 7, 10);
    assert_eq!((sp.action, sp.new_frame_id, sp.next_sleep_val), (LAT_SLEEP_NV_SLEEP_AND_SIM, 8, 11));
}

#[test]
fn swapchain_present_screen_and_settle() {
    assert_eq!(vk_present_mode_for_interval(0), VK_PRESENT_MODE_IMMEDIATE);
    assert_eq!(vk_present_mode_for_interval(-1), VK_PRESENT_MODE_FIFO_RELAXED);
    assert_eq!(vk_present_mode_for_interval(1), VK_PRESENT_MODE_FIFO);

    assert_eq!(vk_select_present_mode(VK_PRESENT_MODE_IMMEDIATE, false, true), VK_PRESENT_MODE_MAILBOX);
    assert_eq!(vk_select_present_mode(VK_PRESENT_MODE_IMMEDIATE, false, false), VK_PRESENT_MODE_FIFO);
    assert_eq!(vk_select_present_mode(VK_PRESENT_MODE_FIFO_RELAXED, true, true), VK_PRESENT_MODE_FIFO_RELAXED);

    // Mirrors SwapApprovedExamples.SelfCheck
    let tiled = vk_surface_extent(2544, 1378, 1, 1, 4096, 4096, 2560, 1440);
    assert_eq!((tiled.dictated, tiled.width, tiled.height, tiled.empty), (1, 2544, 1378, 0));
    let open_clamped = vk_surface_extent(u32::MAX, u32::MAX, 640, 480, 1600, 900, 1920, 1080);
    assert_eq!((open_clamped.dictated, open_clamped.width, open_clamped.height), (0, 1600, 900));
    let open_inside = vk_surface_extent(u32::MAX, u32::MAX, 640, 480, 1600, 900, 800, 600);
    assert_eq!((open_inside.width, open_inside.height), (800, 600));

    assert!(vk_chain_fits(true, false, true, VK_PRESENT_MODE_FIFO, 2544, 1378, VK_PRESENT_MODE_FIFO, 2560, 1440));
    assert!(!vk_chain_fits(true, true, true, VK_PRESENT_MODE_FIFO, 2544, 1378, VK_PRESENT_MODE_FIFO, 2560, 1440));
    assert!(!vk_chain_fits(true, false, true, VK_PRESENT_MODE_FIFO, 2544, 1378, VK_PRESENT_MODE_IMMEDIATE, 2544, 1378));
    assert!(!vk_chain_fits(true, false, false, VK_PRESENT_MODE_FIFO, 1280, 720, VK_PRESENT_MODE_FIFO, 1920, 1080));
    assert!(!vk_chain_fits(false, false, true, VK_PRESENT_MODE_FIFO, 2544, 1378, VK_PRESENT_MODE_FIFO, 2544, 1378));

    assert!(!vk_create_refusal_holds(VK_ERROR_NATIVE_WINDOW_IN_USE_KHR, 0));
    assert!(!vk_create_refusal_holds(VK_ERROR_SURFACE_LOST_KHR, 0));
    assert!(!vk_create_refusal_holds(VK_ERROR_OUT_OF_DATE_KHR, 0));
    assert!(vk_create_refusal_holds(VK_ERROR_OUT_OF_HOST_MEMORY, 0));
    assert!(vk_create_refusal_holds(VK_ERROR_NATIVE_WINDOW_IN_USE_KHR, 600));
    assert!(!vk_create_refusal_holds(VK_ERROR_NATIVE_WINDOW_IN_USE_KHR, 599));

    assert_eq!(vk_surface_refusal(VK_IMAGE_USAGE_TRANSFER_DST_BIT), SURFACE_NO_COLOR_ATTACHMENT);
    assert_eq!(vk_surface_refusal(VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT), SURFACE_NO_TRANSFER_DST);
    assert_eq!(vk_surface_refusal(VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT | VK_IMAGE_USAGE_TRANSFER_DST_BIT), SURFACE_OK);

    // Mirrors Screen.SelfCheck FlipRows
    assert_eq!(vk_flip_rows(4, 0, 2), FlipRowsResult { y: 2, h: 2 });
    assert_eq!(vk_flip_rows(4, 3, 1), FlipRowsResult { y: 0, h: 1 });
    assert_eq!(vk_flip_rows(4, 2, 5), FlipRowsResult { y: 0, h: 2 });

    // Mirrors ResizeWobble.SelfCheck & ResizeApprovedExamples
    let mut s = SizeSettleState::default();
    for _ in 0..5 {
        assert!(!vk_size_settle_step(&mut s, 1200, 800, 0, 0));
    }
    vk_size_settle_clear(&mut s);
    for _ in 0..5 {
        assert!(!vk_size_settle_step(&mut s, 1200, 800, 0, 0));
    }
    assert!(!vk_size_settle_step(&mut s, 1200, 800, 0, 0)); // 6
    assert!(!vk_size_settle_step(&mut s, 1200, 800, 0, 0)); // 7
    assert!(vk_size_settle_step(&mut s, 1200, 800, 0, 0)); // 8
}

#[test]
fn residency_memory_and_cache() {
    assert!(vk_room_to_move_back(799, 1000));
    assert!(!vk_room_to_move_back(800, 1000));
    assert!(!vk_room_to_move_back(0, 0));
    assert!(vk_should_try_move_back(true, 300, 300, 700, 1000));
    assert!(!vk_should_try_move_back(true, 299, 300, 700, 1000));

    assert!(vk_is_unified_memory(&[VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT | VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT]));
    assert!(!vk_is_unified_memory(&[VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT]));
    assert!(vk_has_lazy_memory(&[0, VK_MEMORY_PROPERTY_LAZILY_ALLOCATED_BIT]));
    assert!(!vk_has_lazy_memory(&[VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT]));

    // Proportional VRAM cap distribution across 2 device-local heaps + 1 host heap
    let sizes = [6u64 << 30, 2u64 << 30, 16u64 << 30];
    let flags = [VK_MEMORY_HEAP_DEVICE_LOCAL_BIT, VK_MEMORY_HEAP_DEVICE_LOCAL_BIT, 0];
    let mut limits = [0u64; 16];
    let res = vk_compute_heap_limits(4096, &sizes, &flags, &mut limits);
    assert_eq!(res.applied, 1);
    assert_eq!(res.card_bytes, (8i64 << 30));
    assert_eq!(limits[0], 3072u64 << 20);
    assert_eq!(limits[1], 1024u64 << 20);
    assert_eq!(limits[2], VK_WHOLE_SIZE);

    let mut out = [0u8; 32];
    let n1 = vk_normalize_owner_label(b"tex wood01", &mut out);
    assert_eq!(&out[..n1], b"tex");
    let n2 = vk_normalize_owner_label(b"shadow 03", &mut out);
    assert_eq!(&out[..n2], b"shadow ");

    // Pipeline cache header validation
    let mut hdr = [0u8; 32];
    hdr[0..4].copy_from_slice(&32u32.to_le_bytes());
    hdr[4..8].copy_from_slice(&1u32.to_le_bytes());
    hdr[8..12].copy_from_slice(&0x10DEu32.to_le_bytes());
    hdr[12..16].copy_from_slice(&0x2684u32.to_le_bytes());
    let uuid = [1u8, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16];
    hdr[16..32].copy_from_slice(&uuid);
    assert!(vk_pipeline_cache_header_valid(&hdr, 0x10DE, 0x2684, &uuid));
    assert!(!vk_pipeline_cache_header_valid(&hdr, 0x1002, 0x2684, &uuid));
    assert!(!vk_pipeline_cache_header_valid(&hdr[..16], 0x10DE, 0x2684, &uuid));
}

#[test]
fn a_readback_is_asked_for_smaller_until_the_least() {
    const LEAST: i64 = 64 << 10;
    // 16 MiB refused all the way: eight halvings reach 64 KiB, and that refusal is the last
    let mut asks = [0i64; 16];
    let (mut n, mut ask) = (0, 16 << 20);
    while ask != 0 {
        asks[n] = ask;
        n += 1;
        ask = vk_readback_next_ask(ask, LEAST);
    }
    assert_eq!((n, asks[1], asks[n - 1]), (9, 8 << 20, LEAST));
    assert_eq!(vk_readback_next_ask(100 << 10, LEAST), LEAST);
    assert_eq!(vk_readback_next_ask(1024, 1024), 0);
    assert_eq!(vk_readback_next_ask(1024, 0), 0);
    assert_eq!(vk_readback_next_ask(i64::MAX, 1), i64::MAX / 2);
}

#[test]
fn a_readback_piece_takes_whole_rows_that_fit() {
    assert_eq!(vk_readback_rows(8192, 2048, 64 << 10), 8);
    assert_eq!(vk_readback_rows(8192, 3, 64 << 10), 3);
    assert_eq!(vk_readback_rows(8192, 2048, 8191), 0);
    assert_eq!(vk_readback_rows(8192, 0, 64 << 10), 0);
    assert_eq!(vk_readback_rows(0, 4, 64 << 10), 0);
    assert_eq!(vk_readback_rows(1, i32::MAX, i64::MAX), i32::MAX);
}

#[test]
fn timing_tally_stall_and_depth_range() {
    let mut ts = PassTsState::default();
    let b0 = vk_pass_ts_begin(2, true, &mut ts);
    assert_eq!((b0.emit, b0.query_index, ts.depth, ts.active), (1, 256, 1, 1));
    let b1 = vk_pass_ts_begin(2, true, &mut ts);
    assert_eq!((b1.emit, ts.depth, ts.active), (0, 2, 1));
    let e1 = vk_pass_ts_end(2, &mut ts);
    assert_eq!((e1.emit, ts.pair_count, ts.depth, ts.active), (0, 0, 1, 1));
    let e0 = vk_pass_ts_end(2, &mut ts);
    assert_eq!((e0.emit, e0.query_index, ts.pair_count, ts.depth, ts.active), (1, 257, 1, 0, 0));

    let mut pk = FramePeakState::default();
    vk_update_frame_peaks(4608, 98304, 1000, &mut pk);
    assert_eq!((pk.peak_bytes, pk.peak_ticks), (102912, 1000));
    vk_update_frame_peaks(4864, 98304, 1400, &mut pk);
    assert_eq!((pk.peak_bytes, pk.peak_ticks), (102912, 1000));

    assert_eq!(vk_tally_feature_of(b"vk grass base"), 0);
    assert_eq!(vk_tally_feature_of(b"vk particles smoke"), 1);
    assert_eq!(vk_tally_feature_of(b"vk probe sky"), 2);
    assert_eq!(vk_tally_feature_of(b"vk CX window hud"), 3);
    assert_eq!(vk_tally_feature_of(b"vk terrain"), -1);

    // Mirrors StallSelfCheck
    assert_eq!(vk_stall_verdict(7, 4, true, 4, 6), STALL_VERDICT_TRANSFER);
    assert_eq!(vk_stall_verdict(7, 4, true, 3, 7), STALL_VERDICT_ASYNC);
    assert_eq!(vk_stall_verdict(7, 4, true, 4, 7), STALL_VERDICT_ACQUIRE);
    assert_eq!(vk_stall_verdict(0, 0, false, 0, 0), STALL_VERDICT_GPU);

    let dr_ok = vk_depth_range_clamp(0.0, 1.0);
    assert_eq!((dr_ok.valid, dr_ok.min, dr_ok.max), (1, 0.0, 1.0));
    let dr_rev = vk_depth_range_clamp(1.0, 0.0);
    assert_eq!((dr_rev.valid, dr_rev.min, dr_rev.max), (1, 1.0, 0.0));
    let dr_bad = vk_depth_range_clamp(-0.5, f32::NAN);
    assert_eq!((dr_bad.valid, dr_bad.min, dr_bad.max), (0, 0.0, 1.0));
}

#[test]
fn transfer_copy_readback_and_ffx() {
    assert!(vk_has_async_staging_room(true, 0, 0, 0, 0, 128 << 20));
    assert!(!vk_has_async_staging_room(false, 0, 0, 0, 0, 1024));
    assert!(vk_has_async_staging_room(true, 1, 0, 32 << 20, 16 << 20, 16 << 20));
    assert!(!vk_has_async_staging_room(true, 1, 0, 32 << 20, 16 << 20, (16 << 20) + 1));

    assert_eq!(vk_align_upload_cursor(0, 1), 16);
    assert_eq!(vk_align_upload_cursor(16, 16), 32);
    assert!(vk_use_inline_buffer_update(0, 65_536));
    assert!(!vk_use_inline_buffer_update(0, 65_540));
    assert!(!vk_use_inline_buffer_update(2, 16));

    assert_eq!(vk_copy_size_mismatch(FMT_RGBA8, FMT_R32F), COPY_SIZE_OK);
    assert_eq!(vk_copy_size_mismatch(FMT_BC1, FMT_RG32UI), COPY_SIZE_OK);
    assert_eq!(vk_copy_size_mismatch(FMT_BC1, FMT_RGBA8), COPY_SIZE_BLOCK_VS_TEXEL);
    assert_eq!(vk_copy_size_mismatch(FMT_BC1, FMT_BC7), COPY_SIZE_DIFF_BLOCKS);
    assert_eq!(vk_copy_size_mismatch(FMT_R8, FMT_RGBA8), COPY_SIZE_DIFF_TEXELS);

    assert!(vk_d32_copies_blit(VENDOR_NVIDIA, true));
    assert!(!vk_d32_copies_blit(VENDOR_NVIDIA, false), "a format that cannot blit keeps its copy");
    assert!(!vk_d32_copies_blit(VENDOR_AMD, true));
    assert!(vk_copy_takes_blit(true, false, FMT_D32F, FMT_D32F, 1, 1, 1));
    assert!(!vk_copy_takes_blit(false, false, FMT_D32F, FMT_D32F, 1, 1, 1));
    assert!(!vk_copy_takes_blit(true, true, FMT_D32F, FMT_D32F, 1, 1, 1), "the async queue cannot blit");
    assert!(!vk_copy_takes_blit(true, false, FMT_RGBA16F, FMT_RGBA16F, 1, 1, 1));
    assert!(!vk_copy_takes_blit(true, false, FMT_D32F, FMT_D32FS8, 1, 1, 1));
    assert!(!vk_copy_takes_blit(true, false, FMT_D32F, FMT_D32F, 4, 4, 1));
    assert!(!vk_copy_takes_blit(true, false, FMT_D32F, FMT_D32F, 1, 1, 2));

    let reg = vk_image_region_inside(IMAGE_KIND_TEX2D, 64, 64, 1, 4, 1, 1, 0, 0, 0, 32, 32, 1);
    assert_eq!((reg.code, reg.lw, reg.lh), (REGION_OK, 32, 32));
    let bad_xy = vk_image_region_inside(IMAGE_KIND_TEX2D, 64, 64, 1, 4, 1, 1, 1, 0, 0, 32, 32, 1);
    assert_eq!(bad_xy.code, REGION_BAD_XY);

    assert!(vk_covers_whole_mip(IMAGE_KIND_TEX2D, 64, 64, 1, 1, 0, 0, 0, 32, 32, 1));
    assert!(!vk_covers_whole_mip(IMAGE_KIND_TEX2D, 64, 64, 1, 1, 1, 0, 0, 31, 32, 1));

    assert_eq!(vk_when_done_decision(5, 5), WHEN_DONE_FIRE_RAN);
    assert_eq!(vk_when_done_decision(6, 5), WHEN_DONE_KEEP);
    assert_eq!(vk_when_done_decision(-1, 5), WHEN_DONE_FIRE_NEVER_RAN);

    assert_eq!(vk_dof_refusal(false, true), DOF_NO_SUBGROUP_OPS);
    assert_eq!(vk_dof_refusal(true, false), DOF_NO_LINEAR_DEPTH);
    assert_eq!(vk_dof_refusal(true, true), DOF_OK);
    assert_eq!(vk_ffx_ring_slot(7, 3), 1);
    assert!(vk_fsr_render_display_valid(1280, 720, 2560, 1440));
    assert!(!vk_fsr_render_display_valid(2560, 1440, 1280, 720));
    assert!(vk_dof_params_valid(1.0, 2.0, 10.0, 0.1, 100.0));
    assert!(!vk_dof_params_valid(-1.0, 2.0, 10.0, 0.1, 100.0));
}

/// Oracle: every way the dilated images can come from something else, one at a time.
#[test]
fn what_fsr_dilated_serves_only_the_frame_it_was_dilated_from() {
    let one = 1f32.to_bits();
    let own = DilateInputs {
        recording: 7,
        render_w: 1920,
        render_h: 1080,
        mv_scale_x: one,
        mv_scale_y: one,
        depth: 3,
        depth_writes: 4,
        motion: 5,
        motion_writes: 1,
    };
    assert!(vk_fsr_dilated_serves(Some(own), own));
    assert!(!vk_fsr_dilated_serves(None, own), "FSR has not run, or not with the context it has now");
    for (fsr, why) in [
        (DilateInputs { recording: 6, ..own }, "the frame before, or a list that was dropped"),
        (DilateInputs { render_w: 1280, ..own }, "another width"),
        (DilateInputs { render_h: 720, ..own }, "another height"),
        (DilateInputs { mv_scale_x: (-1f32).to_bits(), ..own }, "motion scaled another way across"),
        (DilateInputs { mv_scale_y: (-1f32).to_bits(), ..own }, "motion scaled another way down"),
        (DilateInputs { depth: 9, ..own }, "another depth image"),
        (DilateInputs { depth_writes: 3, ..own }, "depth drawn after FSR read it"),
        (DilateInputs { motion: 9, ..own }, "another motion image"),
        (DilateInputs { motion_writes: 0, ..own }, "motion drawn after FSR read it"),
    ] {
        assert!(!vk_fsr_dilated_serves(Some(fsr), own), "{why}");
    }
}

/// Oracle: the bytes by hand, for a device with one heap and for a card with system RAM beside it.
#[test]
fn a_refused_upload_evicts_textures_only_from_the_heap_it_shares_with_them() {
    assert_eq!(vk_upload_evict_wanted(2 << 20, true), 2 << 20);
    assert_eq!(vk_upload_evict_wanted(0, true), 1, "0 would read as nothing pending");
    assert_eq!(vk_upload_evict_wanted(2 << 20, false), EVICT_NOTHING);
    assert_eq!(EVICT_NOTHING, -1, "the shim reads any figure below 0 as no eviction");
}

/// Oracle: heaps and types laid out by hand after real devices.
#[test]
fn a_readback_shares_the_heap_when_no_cpu_visible_memory_is_elsewhere() {
    const GPU: u32 = VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT;
    const CPU: u32 = VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT;
    const LOCAL: u32 = VK_MEMORY_HEAP_DEVICE_LOCAL_BIT;
    assert!(vk_host_shares_device(&[(GPU | CPU, 0)], &[LOCAL]), "one heap, all of it visible");
    assert!(vk_host_shares_device(&[(GPU, 0), (GPU | CPU, 0)], &[LOCAL]), "one heap with a type only the GPU sees");
    assert!(vk_host_shares_device(&[(GPU, 0), (CPU, 0)], &[LOCAL]), "the heap counts, not the type's own flag");
    assert!(vk_host_shares_device(&[(GPU | CPU, 0), (0, 1)], &[LOCAL, 0]), "memory elsewhere that the CPU cannot see holds no readback");
    assert!(!vk_host_shares_device(&[(GPU, 0), (CPU, 1)], &[LOCAL, 0]), "a card with system RAM beside it");
    assert!(!vk_host_shares_device(&[(GPU | CPU, 0), (CPU, 1)], &[LOCAL, 0]), "a card whose own memory is all visible");
    assert!(!vk_host_shares_device(&[(CPU, 1)], &[LOCAL]), "a heap the device does not list is not its own");
}

/// Oracle: times by hand, in ticks of a clock where a real frame takes 800.
#[test]
fn a_made_frame_is_shown_when_ready_and_the_real_one_half_a_frame_behind() {
    const LONG: i64 = 10_000;
    assert_eq!(vk_pace_interval(0, 800, LONG, false), 800, "the first gap is the average");
    assert_eq!(vk_pace_interval(800, 1200, LONG, false), 850);
    assert_eq!(vk_pace_interval(800, 400, LONG, false), 750);
    assert_eq!(vk_pace_interval(800, 9000, LONG, false), 900, "a slow frame counts as twice the average");
    let over = [(LONG + 1, false), (LONG + 1, true), (0, false), (0, true)];
    assert!(over.iter().all(|&(delta, held)| vk_pace_interval(800, delta, LONG, held) == 0), "a gap starts over");
    // the pair waited for the pacer: half the way to half of what the pacer took
    assert_eq!(vk_pace_interval(800, 600, LONG, true), 550);
    assert_eq!(vk_pace_interval(800, 2000, LONG, true), 800, "the pacer's own time never slows it");
    assert_eq!(vk_pace_interval(0, 800, LONG, true), 800);
    // even: ready at 1600, the real frame before it went out at 1200
    assert_eq!(vk_pace_made(1600, 1200, 800), 1600);
    assert_eq!(vk_pace_real(1600, 800, false), 2000);
    // the frame before it ran late: three eighths of a frame between them, before and after
    assert_eq!(vk_pace_made(1600, 1500, 800), 1800);
    assert_eq!(vk_pace_real(1800, 800, true), 2100);
    assert_eq!((vk_pace_made(50, 40, 0), vk_pace_real(50, 0, false)), (50, 50), "no average yet: both at once");
}

/// Oracle: the clock of a game that needs 7 ms a frame and is held to the pacer after one frame of 100 ms, the longest
/// that is averaged, in microseconds: the pacer takes six eighths of the average for a pair that waited for it. Before
/// `held` the first second showed 17 frames.
#[test]
fn one_slow_frame_after_a_load_does_not_hold_the_game_back() {
    const GAME: i64 = 7_000;
    let mut interval = vk_pace_interval(0, 100_000, 100_000, false);
    let (mut now, mut shown) = (0, 0);
    while now < 1_000_000 {
        let paced = interval / 8 * 6;
        let held = paced > GAME;
        let delta = if held { paced } else { GAME };
        now += delta;
        shown += 1;
        interval = vk_pace_interval(interval, delta, 100_000, held);
    }
    assert!(shown > 105, "{shown} frames in the first second");
    assert!((GAME * 7 / 8..GAME * 3 / 2).contains(&interval), "{interval}");
}

#[test]
fn a_growing_buffer_is_backed_in_whole_pieces() {
    const MIB: i64 = 1 << 20;
    let aim = |asked: i64, size: i64| vk_growing_aim(asked, size) / MIB;
    assert_eq!((aim(0, 100 * MIB), aim(-1, 100 * MIB), aim(5, 0)), (0, 0, 0));
    assert_eq!((aim(1, 100 * MIB), aim(8 * MIB, 100 * MIB), aim(8 * MIB + 1, 100 * MIB)), (8, 8, 16));
    // the last piece ends with the buffer
    assert_eq!((aim(97 * MIB, 100 * MIB), aim(100 * MIB, 100 * MIB), aim(i64::MAX, 100 * MIB)), (100, 100, 100));
    assert_eq!(vk_growing_aim(i64::MAX - 1, i64::MAX), i64::MAX);
}
