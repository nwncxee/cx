//! Unit tests for `cx_core::alloy::tex_owned` (residency, budget, retire, drip, DDS/TexLoad/Raster,
//! and `VkTextures` verification cores).

use super::*;

#[test]
fn budget_replace_discard_idle_invariants() {
    let b = budget_on_replace(0, 0, 0, false, 0, false, 4096, false);
    assert_eq!(b.total_bytes, 4096);
    assert_eq!(b.peak_bytes, 4096);
    assert_eq!(b.idle_bytes, 0);

    // Mark idle
    let idle = budget_on_mark_idle(b.total_bytes, b.peak_bytes, b.idle_bytes, 4096);
    assert_eq!(idle, 4096);

    // Reupload preserving idle with larger size
    let b2 = budget_on_replace(b.total_bytes, b.peak_bytes, idle, true, 4096, true, 8192, true);
    assert_eq!(b2.total_bytes, 8192);
    assert_eq!(b2.peak_bytes, 8192);
    assert_eq!(b2.idle_bytes, 8192);

    // Reupload NOT preserving idle clears idle contribution
    let b3 = budget_on_replace(b2.total_bytes, b2.peak_bytes, b2.idle_bytes, true, 8192, true, 2048, false);
    assert_eq!(b3.total_bytes, 2048);
    assert_eq!(b3.peak_bytes, 8192);
    assert_eq!(b3.idle_bytes, 0);

    // Discard idle entry subtracts from both total and idle
    let idle3 = budget_on_mark_idle(b3.total_bytes, b3.peak_bytes, b3.idle_bytes, 2048);
    let b4 = budget_on_discard(b3.total_bytes, b3.peak_bytes, idle3, 2048, true);
    assert_eq!(b4.total_bytes, 0);
    assert_eq!(b4.idle_bytes, 0);
    assert_eq!(b4.peak_bytes, 8192);

    // Extreme values never overflow or go negative
    let extreme = budget_on_replace(
        MAX_BUDGET_BYTES,
        MAX_BUDGET_BYTES,
        0,
        false,
        0,
        false,
        i64::MAX,
        false,
    );
    assert_eq!(extreme.total_bytes, MAX_BUDGET_BYTES);
    assert_eq!(extreme.peak_bytes, MAX_BUDGET_BYTES);
    assert!(extreme.idle_bytes <= extreme.total_bytes);

    let neg = budget_on_replace(0, 0, 0, false, 0, false, -9999, false);
    assert_eq!(neg.total_bytes, 0);
    assert_eq!(neg.peak_bytes, 0);
}

#[test]
fn ownership_retire_and_defer_ring_invariants() {
    assert!(!owned_can_mint_handle(0, true, true, false));
    assert!(!owned_can_mint_handle(-5, true, true, false));
    assert!(!owned_can_mint_handle(7, true, true, true)); // borrowed never minted
    assert!(!owned_can_mint_handle(7, true, false, false)); // unowned never minted
    assert!(owned_can_mint_handle(7, true, true, false));
    assert!(owned_can_mint_handle(7, false, false, true)); // disarmed passthrough

    // Cache mode: owned name kept, engine name passed, never double-idles
    let keep = owned_retire_action(true, true, true, true, true, false, true, true);
    assert_eq!(keep.keep_name, 1);
    assert_eq!(keep.pass_to_driver, 0);
    assert_eq!(keep.mark_idle, 1);
    assert_eq!(keep.queue_handle_drop, 1);
    assert_eq!(keep.queue_vk_forget, 0);

    let already = owned_retire_action(true, true, false, true, true, true, true, true);
    assert_eq!(already.mark_idle, 0);
    assert_eq!(already.queue_handle_drop, 0);

    // Immediate mode: deleting own name sets forget_only without duplicate discard
    let self_del = owned_retire_action(false, true, true, true, true, false, true, true);
    assert_eq!(self_del.forget_only, 1);
    assert_eq!(self_del.discard_res, 0);
    assert_eq!(self_del.queue_vk_forget, 1);

    let other_del = owned_retire_action(false, false, false, true, true, false, false, true);
    assert_eq!(other_del.forget_only, 0);
    assert_eq!(other_del.discard_res, 1);

    // Defer ring never collides write_slot and due_slot, even at u64::MAX
    for seq in [0u64, 1, 2, 3, 4, 100, u64::MAX - 1, u64::MAX] {
        let s = owned_defer_ring_slots(seq);
        assert!((s.write_slot as usize) < DEFER_RING_LEN);
        assert!((s.due_slot as usize) < DEFER_RING_LEN);
        assert_ne!(s.write_slot, s.due_slot);
    }
}

#[test]
fn transcode_drip_prevents_stale_starvation() {
    assert!(!transcode_can_enqueue(8, 16, 0, 0, 1024));
    assert!(transcode_can_enqueue(16, 16, 0, 0, 1024));
    assert!(!transcode_can_enqueue(16, 16, TRANS_QUEUE_CAP, 0, 1024));
    assert!(!transcode_can_enqueue(16, 16, 0, TRANS_PIXEL_CAP, 1));

    // Stale job does not consume live budget
    let s1 = transcode_drip_step(0, 1, 0, false);
    assert_eq!(s1.charge_upload, 0);
    assert_eq!(s1.new_spent, 0);
    assert_eq!(s1.new_stale, 1);
    assert_eq!(s1.should_continue, 1);

    // Live job consumes budget and stops when budget == 1
    let s2 = transcode_drip_step(0, 1, 1, true);
    assert_eq!(s2.charge_upload, 1);
    assert_eq!(s2.new_spent, 1);
    assert_eq!(s2.should_continue, 0);

    // Hard stale cap terminates even if all jobs are stale
    let s3 = transcode_drip_step(0, 4, MAX_STALE_DRAIN_PER_FRAME - 1, false);
    assert_eq!(s3.new_stale, MAX_STALE_DRAIN_PER_FRAME);
    assert_eq!(s3.should_continue, 0);

    assert_eq!(transcode_on_fail(0), (1, false));
    assert_eq!(transcode_on_fail(2), (3, true));
    assert_eq!(transcode_on_fail(3), (3, true));
}

#[test]
fn content_key_matches_csharp_anagram_and_case_rules() {
    let k_a = content_key_fnv1a(b"tex_core_0145_d\0", &[], 0);
    let k_b = content_key_fnv1a(b"tex_core_0154_d\0", &[], 0);
    let k_upper = content_key_fnv1a(b"TEX_CORE_0145_D", &[], 0);
    let k_cell3 = content_key_fnv1a(b"tex_core_0145_d", &[], 3);
    assert_ne!(k_a, k_b);
    assert_eq!(k_a, k_upper);
    assert_eq!(k_cell3 & CELL_MASK, 3);
    assert_eq!(k_cell3 & !CELL_MASK, k_a);

    // Schemes differentiate keys
    let k_plt1 = content_key_fnv1a(b"pmh0_chest001", &[1, 2], 0);
    let k_plt2 = content_key_fnv1a(b"pmh0_chest001", &[1, 3], 0);
    assert_ne!(k_plt1, k_plt2);

    assert!(validate_grid_cell(2, 2, 3));
    assert!(!validate_grid_cell(2, 2, 4));
    assert!(!validate_grid_cell(-2, -2, 0)); // fixes negative * negative > 0 bug
    assert_eq!(validate_warm_cells(64, 64), 4096);
    assert_eq!(validate_warm_cells(65, 64), 0);
}

#[test]
fn vk_name_handle_align_format_and_packer() {
    assert_eq!(vk_next_name(VK_FIRST_NAME - 1), VK_FIRST_NAME);
    assert_eq!(vk_next_name(VK_MAX_NAME), VK_FIRST_NAME);
    assert!(!vk_is_world_name(42));
    assert!(vk_is_world_name(VK_FIRST_NAME));

    assert_eq!(vk_handle_of(0), 0);
    let h = vk_handle_of(VK_FIRST_NAME + 7);
    assert_eq!(vk_gl_of_handle(h), VK_FIRST_NAME + 7);
    assert_eq!(vk_gl_of_handle(12345), 0);

    assert_eq!(vk_align_level(0), 0);
    assert_eq!(vk_align_level(1), 16);
    assert_eq!(vk_align_level(16), 16);
    assert_eq!(vk_align_level(17), 32);

    assert_eq!(vk_compressed_format(0x83F0), VK_FMT_BC1);
    assert_eq!(vk_compressed_format(0x83F3), VK_FMT_BC3);
    assert_eq!(vk_compressed_format(0x8DBD), VK_FMT_BC5);
    assert_eq!(vk_compressed_format(0x8E8C), VK_FMT_BC7);
    assert_eq!(vk_compressed_format(0x9274), VK_FMT_UNKNOWN);

    // Pack RGB8 cell (1, 1) of 2x2 sheet -> RGBA8 with alpha 255
    let rgb_sheet: [u8; 12] = [10, 20, 30, 40, 50, 60, 70, 80, 90, 100, 110, 120];
    let mut dst = [0u8; 4];
    let fmt = vk_pack_cell(&rgb_sheet, 2, 1, 1, 1, 1, 3, false, &mut dst);
    assert_eq!(fmt, VK_FMT_RGBA8);
    assert_eq!(dst, [100, 110, 120, 255]);

    // Pack 4_4_4_4 nibble texel 0x1357 -> (0x11, 0x33, 0x55, 0x77)
    let nib: [u8; 2] = [0x57, 0x13];
    let fmt_n = vk_pack_cell(&nib, 1, 0, 0, 1, 1, 2, true, &mut dst);
    assert_eq!(fmt_n, VK_FMT_RGBA8);
    assert_eq!(dst, [0x11, 0x33, 0x55, 0x77]);

    // OOB rejected safely
    assert_eq!(vk_pack_cell(&rgb_sheet, 2, 2, 0, 1, 1, 3, false, &mut dst), VK_FMT_UNKNOWN);
}

#[test]
fn dds_upload_texload_and_forced_raster_validation() {
    assert_eq!(dds_engine_format(7), 0x83F0);
    assert_eq!(dds_engine_format(17), 0);
    assert_eq!(dds_engine_format(-1), 0);
    assert!(dds_engine_uploads(DDS_FMT_BC1));
    assert!(!dds_engine_uploads(DDS_FMT_BC7));
    assert_eq!(dds_uploadable(DDS_FMT_BC7, true, dds_admitted_mask()), DDS_UPLOAD_OK);
    assert_eq!(dds_uploadable(DDS_FMT_BC7, false, dds_admitted_mask()), DDS_UPLOAD_NO_OWN);
    assert_eq!(dds_uploadable(DDS_FMT_BC7, true, -1), DDS_UPLOAD_NOT_PROBED);

    // 8x8 DXT1 full chain = 32 + 8 + 8 + 8 = 56
    assert_eq!(dds_level_size_checked(8, 8, 3), 32);
    assert_eq!(dds_chain_bytes_checked(8, 8, 4, 3), 56);
    assert_eq!(dds_level_size_checked(0, 8, 3), 0);
    assert_eq!(dds_prepare_alloc_size(56, 144), 200);
    assert_eq!(dds_prepare_alloc_size(i64::MAX, 144), 0);

    // EngineLevels matches SelfCheckUpload oracle + safe on negative dims
    assert_eq!(engine_levels(256, 256), 9);
    assert_eq!(engine_levels(512, 64), 10);
    assert_eq!(engine_levels(1, 1), 1);
    assert_eq!(engine_levels(3, 5), 3);
    assert_eq!(engine_levels(-1, -1), 1);

    let cell = validate_upload_raw_cell(128, 64, 4, 2, 5, 4, 4096, true);
    assert_eq!(cell.ok, 1);
    assert_eq!((cell.cw, cell.ch, cell.cx, cell.cy), (32, 32, 32, 32));
    assert_eq!(cell.levels, 6);

    // TexLoad format race: dir (2) > nwsync (5) > erf (3) > bif (1), then KTX > DDS > 4PC > TGA
    assert_eq!(texload_pick_format(1, 3, 0, 2), 3); // loose TGA beats hak DDS and bif KTX
    assert_eq!(texload_pick_format(0, 3, 3, 1), 1); // hak DDS beats hak 4PC
    assert_eq!(texload_pick_format(0, 0, 0, 0), -1);

    assert_eq!(texload_map_reservation(1024, 4096), 2304);
    assert_eq!(texload_map_reservation(1024, 1000), 0);
    assert_eq!(texload_map_reservation(TEXLOAD_MAP_MAX_STORED + 1, 10_000_000), 0);

    assert_eq!(texload_validate_read_window(1000, 200, 800), 800);
    assert_eq!(texload_validate_read_window(1000, 201, 800), 0);
    assert_eq!(texload_raster_tag_offset(2, 1, 3), 10);
    assert_eq!(texload_raster_tag_offset(2, 1, 2), -1); // 4PC rejected
    assert_eq!(texload_raster_tag_offset(16384, 16384, 4), 1_073_741_828);

    // Forced DDS unpack: valid 8x8 BC7 cube vs invalid 0-face or short stride
    let good_cube = raster_validate_forced_unpack(
        DDS_CONTAINER_MS,
        DDS_FMT_BC7,
        8,
        8,
        true,
        true,
        6,
        112,
        64,
        0,
    );
    assert_eq!(good_cube.ok, 1);
    assert_eq!(good_cube.faces, 6);
    assert_eq!(good_cube.px, 4);
    assert_eq!(good_cube.face_bytes, 256);
    assert_eq!(good_cube.total_bytes, 1536);
    assert_eq!(good_cube.src_span_bytes, 5 * 112 + 64);

    let bad_faces = raster_validate_forced_unpack(
        DDS_CONTAINER_MS,
        DDS_FMT_BC7,
        8,
        8,
        true,
        true,
        0,
        112,
        64,
        0,
    );
    assert_eq!(bad_faces.ok, 0);
    assert_eq!(bad_faces.reason, FORCED_BAD_SIZE);

    let short_eng = raster_validate_forced_unpack(
        DDS_CONTAINER_LEGACY,
        DDS_FMT_BC1,
        8,
        8,
        false,
        false,
        1,
        0,
        0,
        16, // < 32 bytes needed
    );
    assert_eq!(short_eng.ok, 0);
    assert_eq!(short_eng.reason, FORCED_BAD_STRIDE);
}
