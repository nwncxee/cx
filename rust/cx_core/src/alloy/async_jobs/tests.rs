use super::*;

#[test]
fn wave_resref_canonicalization_and_roundtrip() {
    let k1 = wave_pack_resref_key(b"Amb_Rain_01\0garbage");
    let k2 = wave_pack_resref_key(b"AMB_RAIN_01");
    let k3 = wave_pack_resref_key(b"amb_rain_01");
    assert_eq!(k1, k2);
    assert_eq!(k1, k3);
    assert_eq!(k1.len, 11);
    assert!(!wave_resref_is_empty(k1.lo, k1.hi));

    let mut ascii = [0u8; 16];
    let n = wave_resref_write_ascii(k1.lo, k1.hi, &mut ascii);
    assert_eq!(n, 11);
    assert_eq!(&ascii[..n], b"amb_rain_01");

    let empty1 = wave_pack_resref_key(b"");
    let empty2 = wave_pack_resref_key(b"\0abc");
    assert!(wave_resref_is_empty(empty1.lo, empty1.hi));
    assert!(wave_resref_is_empty(empty2.lo, empty2.hi));

    // >16 bytes truncates cleanly to 16 bytes
    let long = wave_pack_resref_key(b"ABCDEFGHIJKLMNOPQRST");
    assert_eq!(long.len, 16);
    let n2 = wave_resref_write_ascii(long.lo, long.hi, &mut ascii);
    assert_eq!(&ascii[..n2], b"abcdefghijklmnop");
}

#[test]
fn wave_bmu_riff_header_and_overflow_guards() {
    assert!(wave_is_bmu_header(b"BMU V1.0\xff\xfb"));
    assert!(!wave_is_bmu_header(b"RIFF\x26\x00\x00\x00WAVE"));
    assert!(!wave_is_bmu_header(b"BMU "));

    let mut wav = [0u8; 446];
    assert!(wave_write_riff_header(&mut wav, 400, 2, 44100));
    assert_eq!(&wav[0..4], b"RIFF");
    assert_eq!(u32::from_le_bytes([wav[4], wav[5], wav[6], wav[7]]), 438);
    assert_eq!(&wav[8..12], b"WAVE");
    assert_eq!(&wav[12..16], b"fmt ");
    assert_eq!(u32::from_le_bytes([wav[16], wav[17], wav[18], wav[19]]), 18);
    assert_eq!(u16::from_le_bytes([wav[20], wav[21]]), 1);
    assert_eq!(u16::from_le_bytes([wav[22], wav[23]]), 2);
    assert_eq!(u32::from_le_bytes([wav[24], wav[25], wav[26], wav[27]]), 44100);
    assert_eq!(u32::from_le_bytes([wav[28], wav[29], wav[30], wav[31]]), 176_400);
    assert_eq!(u16::from_le_bytes([wav[32], wav[33]]), 4);
    assert_eq!(u16::from_le_bytes([wav[34], wav[35]]), 16);
    assert_eq!(u16::from_le_bytes([wav[36], wav[37]]), 0);
    assert_eq!(&wav[38..42], b"data");
    assert_eq!(u32::from_le_bytes([wav[42], wav[43], wav[44], wav[45]]), 400);

    // Sync capture validation
    assert_eq!(wave_validate_sync_capture_header(&wav[..12]), 446);
    assert_eq!(wave_validate_sync_capture_header(&wav[..8]), 0);
    let mut bad_huge = wav;
    bad_huge[4..8].copy_from_slice(&u32::MAX.to_le_bytes());
    assert_eq!(wave_validate_sync_capture_header(&bad_huge[..12]), 0);

    // Overflow & invalid params rejected
    assert_eq!(wave_validate_riff_params(0, 2, 44100).valid, 0);
    assert_eq!(wave_validate_riff_params(WAVE_MAX_PCM_BYTES + 1, 2, 44100).valid, 0);
    assert_eq!(wave_validate_riff_params(400, 3, 44100).valid, 0);
    assert_eq!(wave_validate_riff_params(400, 2, 0).valid, 0);
    assert_eq!(wave_validate_riff_params(400, 2, u32::MAX).valid, 0);
    assert!(!wave_write_riff_header(&mut wav[..45], 400, 2, 44100));

    // Overflow-free decode cap estimate
    assert_eq!(wave_estimate_decode_cap(100), WAVE_MIN_DECODE_CAP as usize);
    assert_eq!(wave_estimate_decode_cap(usize::MAX), WAVE_MAX_SINGLE_BYTES as usize);
    assert_eq!(wave_frame_pcm_bytes(5000, false), WAVE_MAX_SAMPLES_PER_FRAME * 4);
    assert_eq!(wave_next_decode_pos(WAVE_MAX_SINGLE_BYTES, 4), 0);
}

#[test]
fn wave_lru_accounting_and_clip_frame() {
    assert!(!wave_lru_can_admit(45));
    assert!(wave_lru_can_admit(46));
    assert!(wave_lru_can_admit(WAVE_MAX_SINGLE_BYTES));
    assert!(!wave_lru_can_admit(WAVE_MAX_SINGLE_BYTES + 1));

    let victims = [30u64, 40, 50];
    let (ev, rem) = wave_lru_plan_eviction(120, 60, 128, &victims);
    assert_eq!(ev, 2); // 120 - 30 = 90 (>68), 90 - 40 = 50 (<=68)
    assert_eq!(rem, 50);
    assert_eq!(wave_lru_insert_safe(rem, 60, 128), Some(110));
    assert_eq!(wave_lru_insert_safe(100, 30, 128), None);
    assert_eq!(wave_lru_remove_safe(10, 25), 0);

    // Clipping & stereo/mono batch conversion
    assert_eq!(wave_clip_to_i16(0.0), 0);
    assert_eq!(wave_clip_to_i16(40000.0), i16::MAX);
    assert_eq!(wave_clip_to_i16(-40000.0), i16::MIN);
    assert_eq!(wave_clip_to_i16(f32::NAN), 0);

    let left = [1.0f32, -1.0, f32::NAN];
    let right = [0.5f32, -0.5, 0.0];
    let mut dst = [0u8; 12];
    assert_eq!(wave_convert_pcm_frame(&left, &right, 3, false, &mut dst), 12);
    assert_eq!(i16::from_le_bytes([dst[0], dst[1]]), 32767);
    assert_eq!(i16::from_le_bytes([dst[2], dst[3]]), 16383);
    assert_eq!(i16::from_le_bytes([dst[8], dst[9]]), 0);
}

#[test]
fn slot_job_table_conservation_and_revoke_stale_drop() {
    for &(s, it) in &[(0, 0), (-1, 42), (-7, -99), (i32::MAX, i32::MIN)] {
        let k = slot_key_pack(s, it);
        assert_eq!(slot_key_slot(k), s);
        assert_eq!(slot_key_item(k), it);
    }

    let mut q = slot_queue_new(2);
    assert!(slot_queue_has_room(&q));
    assert!(slot_queue_offer(&mut q));
    assert!(slot_queue_offer(&mut q));
    assert!(!slot_queue_offer(&mut q));
    assert_eq!(slot_queue_in_flight(&q), 2);

    let g1 = q.generation;
    assert!(slot_queue_claim_worker(&mut q));
    assert_eq!(slot_queue_in_flight(&q), 2);

    // World revoke invalidates g1; worker finishing g1 is dropped as stale!
    slot_queue_revoke(&mut q);
    assert_ne!(q.generation, g1);
    assert_eq!(slot_queue_in_flight(&q), 0);
    assert_eq!(q.stale_running, 1);
    assert_eq!(slot_queue_worker_finish(&mut q, g1), SLOT_FINISH_STALE);
    assert_eq!(q.stale_running, 0);
    assert_eq!(q.completed, 0);

    // Current-gen job flows cleanly through offer -> claim -> finish -> take
    assert!(slot_queue_offer(&mut q));
    let g2 = q.generation;
    assert!(slot_queue_claim_worker(&mut q));
    assert_eq!(slot_queue_worker_finish(&mut q, g2), SLOT_FINISH_LIVE);
    assert!(slot_file_matches(true, 99, 99, g2, q.generation));
    assert!(!slot_file_matches(true, 99, 99, g1, q.generation));
    assert!(slot_queue_take(&mut q));
    assert_eq!(slot_queue_in_flight(&q), 0);

    // Filter keys for slot
    let keys = [slot_key_pack(5, 1), slot_key_pack(6, 2), slot_key_pack(5, 3)];
    let mut out = [0i64; 3];
    let n = slot_filter_keys_for_slot(&keys, 5, &mut out);
    assert_eq!(n, 2);
    assert_eq!(out[0], keys[0]);
    assert_eq!(out[1], keys[2]);
}

#[test]
fn model_load_supermodel_and_area_key_fold_parity() {
    assert!(model_is_mdl_ext(b".MDL"));
    assert!(model_is_mdl_ext(b"mdl\0"));
    assert!(!model_is_mdl_ext(b".mdx"));

    let mut raw = [0u8; MDL_WRAPPER_BYTES + MDL_SUPERMODEL_AT + MDL_SUPERMODEL_CHARS];
    let at = MDL_WRAPPER_BYTES + MDL_SUPERMODEL_AT;
    raw[at..at + 6].copy_from_slice(b"a_ba\0\0");
    let mut name = [0u8; MDL_RESREF_CHARS + 1];
    assert_eq!(model_extract_supermodel(&raw, &mut name), 4);
    assert_eq!(&name[..4], b"a_ba");
    raw[at..at + 5].copy_from_slice(b"NULL\0");
    assert_eq!(model_extract_supermodel(&raw, &mut name), 0);

    // AreaKey placeables fold matches deterministic & sensitivity invariants
    for &typed in &[false, true] {
        let stride: u32 = if typed { 37 } else { 30 };
        let at_off: u32 = if typed { 5 } else { 4 };
        let ty = at_off - AREA_KEY_PLAIN_APPEARANCE_AT;
        let first = 6 + 2 * ty;
        let step = 4 + ty;
        let mut bs = [0u8; 3 * 37];
        let len = (3 * stride) as usize;
        for k in 0u32..3 {
            let rec = (k * stride) as usize;
            bs[rec + at_off as usize..rec + at_off as usize + 2]
                .copy_from_slice(&((100 + k) as u16).to_le_bytes());
            for j in 0u32..6 {
                let f = (k as f32) + (j as f32) * 0.25;
                let off = rec + (first + j * step) as usize;
                bs[off..off + 4].copy_from_slice(&f.to_le_bytes());
            }
        }
        let h0 = area_key_fold_placeables(&bs[..len], 0, 3, stride, at_off).unwrap();
        assert_eq!(
            h0,
            area_key_fold_placeables(&bs[..len], 0, 3, stride, at_off).unwrap()
        );
        assert_ne!(
            h0,
            area_key_fold_placeables(&bs[..len], 0, 2, stride, at_off).unwrap()
        );
        // Quarter-quantum shift produces identical hash
        let p0 = (stride + first) as usize;
        let orig = f32::from_le_bytes([bs[p0], bs[p0 + 1], bs[p0 + 2], bs[p0 + 3]]);
        bs[p0..p0 + 4].copy_from_slice(&(orig + AREA_KEY_POS_QUANTUM * 0.25).to_le_bytes());
        assert_eq!(
            h0,
            area_key_fold_placeables(&bs[..len], 0, 3, stride, at_off).unwrap()
        );
        // Out-of-bounds count rejected cleanly
        assert!(area_key_fold_placeables(&bs[..len], 0, 4, stride, at_off).is_none());
    }
    assert_eq!(
        area_key_fold_tileset(b"TTR01\0junk"),
        area_key_fold_tileset(b"ttr01")
    );
    let k_a = area_key_compute_final(1, 8, 8, 2, 3, 4, 5, 6);
    let k_b = area_key_compute_final(1, 8, 8, 2, 3, 4, 5, 7);
    assert_ne!(k_a, k_b);
}

#[test]
fn model_verify_bounds_and_nan_rejection() {
    assert!(model_verify_mesh_bounds_ok(4, 6));
    assert!(!model_verify_mesh_bounds_ok(4, 5));
    assert!(model_verify_index_bounds_ok(&[0, 1, 2, 0, 2, 3], 4, true));
    assert!(!model_verify_index_bounds_ok(&[0, 1, 1], 4, true));
    assert!(!model_verify_index_bounds_ok(&[0, 1, 4], 4, false));

    // NaN / Inf scales MUST NOT pass!
    assert!(model_verify_scale_agrees(1.0, 1.0 + 1e-5, MODEL_VERIFY_SCALE_EPSILON));
    assert!(!model_verify_scale_agrees(f32::NAN, 1.0, MODEL_VERIFY_SCALE_EPSILON));
    assert!(!model_verify_scale_agrees(1.0, f32::NAN, MODEL_VERIFY_SCALE_EPSILON));
    assert!(!model_verify_scale_agrees(f32::INFINITY, f32::INFINITY, MODEL_VERIFY_SCALE_EPSILON));
    assert_eq!(
        model_verify_eval_lookup(10, 10, f32::NAN, 1.0, true, 1.0, 1e-4),
        MODEL_VERIFY_FAIL_SCALE
    );
}

#[test]
fn mesh_lod_monotonicity_nan_guards_and_chart_ledger_roundtrip() {
    // Monotonicity on integer tiers & float shadow/screen pickers
    for t1 in [0u64, 150, 500] {
        for t2 in [0u64, 150, 600] {
            let mut prev = 2u8;
            for m in [0u64, 50, 150, 300, 500, 1000] {
                let tier = mesh_lod_tier_u64(m, t1, t2);
                assert!(tier <= prev);
                prev = tier;
            }
        }
    }
    assert_eq!(mesh_lod_level(f32::NAN, 10.0, 1000.0, 550.0, 240.0, 1.0), 0);
    assert_eq!(mesh_lod_level(1.0, f32::NAN, 1000.0, 550.0, 240.0, 1.0), 0);
    assert_eq!(mesh_lod_shadow_level(f32::NAN, 10.0, 5.0), 0);

    // Hand-checked MeshLod.SelfCheck oracle
    let c = mesh_lod_shadow_thresholds(true, 2.0 * 40.0 / 2048.0, 500.0, 150.0, 1.0);
    assert_eq!(mesh_lod_shadow_level(12.0, c.r1, c.r2), 0);
    assert_eq!(mesh_lod_shadow_level(5.0, c.r1, c.r2), 1);
    assert_eq!(mesh_lod_shadow_level(1.0, c.r1, c.r2), 2);
    let inf_t = mesh_lod_shadow_thresholds(true, f32::INFINITY, 500.0, 150.0, 1.0);
    assert_eq!(inf_t.r1, 0.0);
    assert_eq!(mesh_lod_shadow_level(0.001, inf_t.r1, inf_t.r2), 0);

    // Character & player LOD tier resolution
    for is_char in [false, true] {
        for is_player in [false, true] {
            for chars_on in [false, true] {
                for player_full in [false, true] {
                    let got = mesh_lod_resolve_char_tier(is_char, is_player, chars_on, player_full, 2, 1);
                    let want = if !is_char {
                        2
                    } else if !chars_on || (is_player && player_full) {
                        0
                    } else {
                        1
                    };
                    assert_eq!(got, want);
                }
            }
        }
    }

    // CullBox flag packing: characters/players never carry SMALL_PROP, player implies CHARACTER
    assert_eq!(mesh_lod_box_flags(false, false, false), 0);
    assert_eq!(mesh_lod_box_flags(false, false, true), CULL_BOX_FLAG_SMALL_PROP);
    assert_eq!(mesh_lod_box_flags(true, false, false), CULL_BOX_FLAG_CHARACTER);
    assert_eq!(mesh_lod_box_flags(true, false, true), CULL_BOX_FLAG_CHARACTER);
    assert_eq!(
        mesh_lod_box_flags(false, true, false),
        CULL_BOX_FLAG_CHARACTER | CULL_BOX_FLAG_PLAYER
    );
    assert_eq!(
        mesh_lod_box_flags(true, true, true),
        CULL_BOX_FLAG_CHARACTER | CULL_BOX_FLAG_PLAYER
    );

    // Character screen-space LOD picker: r=1 at dist=20, scale=540 -> px=54
    assert_eq!(mesh_lod_character_level(1.0, 20.0, 540.0, true, true, false, 60.0, 25.0, 1.0), 1);
    assert_eq!(mesh_lod_character_level(1.0, 20.0, 540.0, true, true, true, 60.0, 25.0, 1.0), 0);
    assert_eq!(mesh_lod_character_level(1.0, 20.0, 540.0, true, false, true, 60.0, 25.0, 1.0), 1);
    assert_eq!(mesh_lod_character_level(1.0, 20.0, 540.0, false, false, false, 60.0, 25.0, 1.0), 0);
    assert_eq!(mesh_lod_character_level(1.0, 10.0, 540.0, true, true, false, 60.0, 25.0, 1.0), 0); // px=108
    assert_eq!(mesh_lod_character_level(1.0, 60.0, 540.0, true, true, false, 60.0, 25.0, 1.0), 2); // px=18
    assert_eq!(mesh_lod_character_level(f32::NAN, 60.0, 540.0, true, false, false, 60.0, 25.0, 1.0), 0);
    assert_eq!(mesh_lod_character_level(1.0, 60.0, 540.0, true, false, false, f32::INFINITY, 25.0, 1.0), 0);

    // Cull thresholds: off, chars_off, px2 > px1 clamp, bias scaling, NaN/Inf guards
    let off = mesh_lod_cull_thresholds(false, 550.0, 240.0, true, true, 60.0, 25.0, 1.0);
    assert_eq!(off, MeshLodCullThreshOut { lod_px1: 0.0, lod_px2: 0.0, char_lod_px1: 0.0, char_lod_px2: 0.0, player_full: 1 });
    let ch_off = mesh_lod_cull_thresholds(true, 550.0, 240.0, false, false, 60.0, 25.0, 2.0);
    assert_eq!(ch_off.lod_px1, 275.0);
    assert_eq!(ch_off.lod_px2, 120.0);
    assert_eq!(ch_off.char_lod_px1, 0.0);
    assert_eq!(ch_off.char_lod_px2, 0.0);
    assert_eq!(ch_off.player_full, 0);
    let clamped = mesh_lod_cull_thresholds(true, 100.0, 300.0, true, true, 60.0, 90.0, 1.0);
    assert_eq!(clamped.lod_px1, 100.0);
    assert_eq!(clamped.lod_px2, 100.0);
    assert_eq!(clamped.char_lod_px1, 60.0);
    assert_eq!(clamped.char_lod_px2, 60.0);
    let nan_t = mesh_lod_cull_thresholds(true, f32::NAN, 100.0, true, true, 60.0, f32::INFINITY, f32::NAN);
    assert_eq!(nan_t.lod_px1, 0.0);
    assert_eq!(nan_t.lod_px2, 0.0);
    assert_eq!(nan_t.char_lod_px1, 0.0);
    assert_eq!(nan_t.char_lod_px2, 0.0);

    // Chart ledger serialize -> validate -> unpack round-trip + NaN UV rejection
    let xref = [0u16, 1, 2, 3];
    let uv = [0.0f32, 0.0, 1.0, 0.0, 1.0, 1.0, 0.0, 1.0];
    let i0 = [0u16, 1, 2, 0, 2, 3];
    let i1 = [0u16, 1, 2];
    let i2 = [0u16, 1, 3];
    let exp = chart_ledger_expected_bytes(CHART_LEDGER_VERSION, 4, 6, 3, 3).unwrap() as usize;
    let mut blob = [0u8; 256];
    let written = chart_ledger_serialize(0xCAFE_BABE, 4, 6, 4, 6, 3, 3, 64, 64, &xref, &uv, &i0, &i1, &i2, &mut blob);
    assert_eq!(written, exp);
    let hdr = chart_ledger_validate_header(&blob[..written], 0xCAFE_BABE, 4, 6);
    assert_eq!(hdr.status, CHART_DESER_OK);
    assert_eq!(hdr.has_lods, 1);

    let mut ox = [0u16; 4];
    let mut ouv = [0.0f32; 8];
    let mut o0 = [0u16; 6];
    let mut o1 = [0u16; 3];
    let mut o2 = [0u16; 3];
    assert_eq!(
        chart_ledger_unpack_body(&blob[..written], &hdr, &mut ox, &mut ouv, &mut o0, &mut o1, &mut o2),
        CHART_DESER_OK
    );
    assert_eq!(ox, xref);
    assert_eq!(ouv, uv);
    assert_eq!(o0, i0);
    assert_eq!(o1, i1);
    assert_eq!(o2, i2);

    // Corrupt a UV to NaN -> rejected!
    let mut bad_blob = blob;
    bad_blob[CHART_HEADER_BYTES + 2..CHART_HEADER_BYTES + 6].copy_from_slice(&f32::NAN.to_le_bytes());
    assert_eq!(
        chart_ledger_unpack_body(&bad_blob[..written], &hdr, &mut ox, &mut ouv, &mut o0, &mut o1, &mut o2),
        CHART_DESER_TRUNCATION
    );
}

#[test]
fn a_prune_starts_past_the_budget_and_goes_down_to_nine_tenths_of_it() {
    assert_eq!(chart_ledger_prune_plan(&[], 0), (0, 0));
    assert_eq!(chart_ledger_prune_plan(&[100; 10], 1000), (0, 1000), "at its budget nothing goes");
    // 1100 is past 1000, whose nine tenths are 900
    assert_eq!(chart_ledger_prune_plan(&[100; 11], 1000), (2, 900));
    // 250 leaves 225: 200 is the first sum that fits
    assert_eq!(chart_ledger_prune_plan(&[100, 100, 100], 250), (1, 200));
    // the last file is larger than the whole budget
    assert_eq!(chart_ledger_prune_plan(&[10, 5000], 1000), (2, 0));
}

#[test]
fn a_quarter_of_the_chart_cache_is_charts_and_the_rest_bakes() {
    const MIB: u64 = 1 << 20;
    let roomy = 500 << 30;
    assert_eq!(chart_ledger_shares(8192 << 20, 0, roomy), (2048 * MIB, 6144 * MIB));
    assert_eq!(chart_ledger_shares(65536 << 20, 0, roomy), (16384 * MIB, 49152 * MIB));
    assert_eq!(chart_ledger_shares(0, 0, roomy), (16 * MIB, 48 * MIB), "neither share goes below its least");
}

#[test]
fn a_nearly_full_disk_lowers_the_chart_cache() {
    const GIB: u64 = 1 << 30;
    let limit = 8 << 30;
    // 3 GiB held and 7 free: filled to its 8, the cache leaves the disk exactly the 2 it reserves
    assert_eq!(chart_ledger_shares(limit, 3 * GIB, 7 * GIB), (2 * GIB, 6 * GIB));
    // 3 held and 3 free: 4 may be held, a quarter of it charts
    assert_eq!(chart_ledger_shares(limit, 3 * GIB, 3 * GIB), (GIB, 3 * GIB));
    // 1 held and none free: the least of each share
    assert_eq!(chart_ledger_shares(limit, GIB, 0), (16 << 20, 48 << 20));
    assert_eq!(chart_ledger_shares(limit, 3 * GIB, u64::MAX), (2 * GIB, 6 * GIB), "a disk nobody could ask");
}

#[test]
fn a_saved_tally_spares_the_count_of_the_chart_cache() {
    const NOW: i64 = 1_800_000_000;
    let limit = 8192 << 20;
    let roomy = 500 << 30;
    let yesterday = ChartTally { charts: 2000 << 20, bakes: 100 << 20, counted: NOW - 86_400 };
    let saved = chart_tally_encode(&yesterday);
    let after = |charts: i64, bakes: i64| chart_tally_add(&saved, charts, bakes, limit, roomy, NOW);

    // written files are added, deleted ones taken off, and the day of the count stays
    assert_eq!(after(5 << 20, -(1 << 20)), Some(ChartTally { charts: 2005 << 20, bakes: 99 << 20, ..yesterday }));
    assert_eq!(after(0, -(1 << 40)), Some(ChartTally { bakes: 0, ..yesterday }), "it never falls below nothing");
    // each share has its own budget: 2048 MiB of charts, 6144 of bakes
    assert!(after(48 << 20, 0).is_some());
    assert_eq!(after(49 << 20, 0), None, "charts past their share");
    assert!(after(0, 6044 << 20).is_some());
    assert_eq!(after(0, 6045 << 20), None, "bakes past theirs");
    // 1 GiB is left on the disk: the 2100 MiB held are more than it may keep
    assert_eq!(chart_tally_add(&saved, 0, 0, limit, 1 << 30, NOW), None);
}

#[test]
fn a_missing_damaged_or_old_tally_has_the_chart_cache_counted() {
    const NOW: i64 = 1_800_000_000;
    let day = 86_400;
    let of = |counted: i64| chart_tally_encode(&ChartTally { charts: 1, bakes: 2, counted });
    let read = |saved: &[u8]| chart_tally_add(saved, 0, 0, 8192 << 20, 500 << 30, NOW).is_some();
    assert!(read(&of(NOW)));
    assert!(!read(&[]), "none was saved");
    assert!(!read(&of(NOW)[..27]), "cut short");
    let mut other = of(NOW);
    other[0] += 1;
    assert!(!read(&other), "another version's");
    assert!(read(&of(NOW - 30 * day)) && !read(&of(NOW - 31 * day)), "a count is good for 30 days");
    assert!(!read(&of(NOW + day)), "counted by a clock that was put back since");
}

#[test]
fn cube_strip_goldens_and_movie_i420_framediff() {
    // CubeStrip golden 3x3 rotations
    let grid = [1u8, 2, 3, 4, 5, 6, 7, 8, 9];
    let cw = [7u8, 4, 1, 8, 5, 2, 9, 6, 3];
    let half = [9u8, 8, 7, 6, 5, 4, 3, 2, 1];
    let ccw = [3u8, 6, 9, 2, 5, 8, 1, 4, 7];
    let mut turned = [0u8; 9];
    assert!(cube_strip_rotate(&grid, 3, 1, 1, &mut turned));
    assert_eq!(turned, cw);
    assert!(cube_strip_rotate(&grid, 3, 1, 2, &mut turned));
    assert_eq!(turned, half);
    assert!(cube_strip_rotate(&grid, 3, 1, 3, &mut turned));
    assert_eq!(turned, ccw);

    // CubeStrip golden 2-cell sheet cut (zero-temp-alloc fused path)
    let mut sheet = [0u8; 48];
    for (i, b) in sheet.iter_mut().enumerate() {
        *b = i as u8;
    }
    let mut cell = [0u8; 4];
    assert!(cube_strip_cut(&sheet, 4, 2, 1, 2, 1, 1, 2, &mut cell));
    assert_eq!(cell, [18, 19, 22, 23]);
    assert!(cube_strip_cut(&sheet, 4, 2, 1, 2, 1, 1, 0, &mut cell));
    assert_eq!(cell, [14, 10, 15, 11]);

    // MovieRows golden + RGB565 widening + I420 plane disjointness
    let mr = movie_rows_of(1, 1, 854, 480, 4);
    assert_eq!(mr.ok, 1);
    assert_eq!(mr.pitch, 2564);
    assert_eq!(mr.bytes, 2564 * 479 + 2562);
    let mut rgba = [0u8; 16];
    let src565 = [0x00u8, 0xF8, 0xE0, 0x07, 0x1F, 0x00, 0x10, 0x84];
    assert!(movie_rows_widen_rgba8(2, 4, 1, 8, &src565, &mut rgba));
    assert_eq!(
        rgba,
        [255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 131, 129, 131, 255]
    );

    let i420 = movie_i420_packed_layout(640, 480);
    assert_eq!(i420.ok, 1);
    assert_eq!(i420.chroma_w, 320);
    assert_eq!(i420.chroma_h, 240);
    assert_eq!(i420.total_bytes, 640 * 480 * 3 / 2);
    // Overlapping U/V planes rejected
    let bad_i420 = movie_i420_validate_planes(640, 480, 640, 320, 320, 0, 307_200, 307_200, 500_000);
    assert_eq!(bad_i420.ok, 0);

    // FrameDiff: NaN AABB rejected, t=0 probe doesn't produce NaN, top-K skips NaN, metrics skip NaN
    let ray_nan = framediff_centre_ray_aabb([0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, -1.0, f32::NAN], [2.0, 1.0, 1.0]);
    assert_eq!(ray_nan.hit, 0);
    let probe0 = framediff_keyhole_probe_eval(0.0, 10.0, 45.0, 0.5, 0.5, 5.0, -1.0, 0.0, 1.0);
    assert!(probe0.rad.is_finite() && probe0.lvl.is_finite());

    let keys = [5.0f32, f32::NAN, 1.0, f32::INFINITY, 3.0];
    let idxs = [10i32, 11, 12, 13, 14];
    let mut oi = [0i32; 2];
    let mut ok = [0.0f32; 2];
    assert_eq!(framediff_select_top_k(&keys, &idxs, 2, &mut oi, &mut ok), 2);
    assert_eq!(oi, [12, 14]);
    assert_eq!(ok, [1.0, 3.0]);

    let m = framediff_compare_metrics(&[1.0, 2.0, f32::NAN], &[1.0, 4.0, 0.0]);
    assert_eq!(m.valid_count, 2);
    assert_eq!(m.nan_count, 1);
    assert_eq!(m.max_abs, 2.0);
    assert_eq!(m.mean_abs, 1.0);
}
