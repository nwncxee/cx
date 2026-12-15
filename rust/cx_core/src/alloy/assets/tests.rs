extern crate alloc;

use alloc::vec;
use alloc::vec::Vec;

use super::*;

#[test]
fn mdl_tokens_next_line_and_words_match_selfcheck() {
    let d = b"  hello 1 2\n# dropped\n\n\tworld\r\n";
    let l0 = mdl_next_line(d, 0);
    assert_eq!(l0.dropped, 0);
    let s0 = &d[l0.start..l0.end];
    assert_eq!(&s0[..mdl_first_word_end(s0)], b"hello");

    let l1 = mdl_next_line(d, l0.next_at);
    assert_eq!(l1.dropped, 1);
    let l2 = mdl_next_line(d, l1.next_at);
    assert_eq!(l2.dropped, 1);
    let l3 = mdl_next_line(d, l2.next_at);
    assert_eq!(l3.dropped, 0);
    assert_eq!(&d[l3.start..l3.end], b"world");
    assert_eq!(l3.next_at, d.len());

    let l4 = mdl_next_line(d, d.len() + 10);
    assert_eq!(l4.dropped, 1);
    assert_eq!(l4.next_at, d.len());

    assert_eq!(mdl_count_words(b" a  b\tc "), 3);
    assert_eq!(mdl_count_words(b"a\0 b c"), 1);
    assert_eq!(mdl_word_at(b"a\0b", 1).found, 0);
    assert_eq!(mdl_word_at(b"a b", -1).found, 0);
}

#[test]
fn mdl_tokens_int_bool_float_prefix_and_classifiers() {
    assert_eq!(mdl_parse_int_or_bool(b"3.7", 9), 3);
    assert_eq!(mdl_parse_int_or_bool(b"tRuE", 9), 1);
    assert_eq!(mdl_parse_int_or_bool(b"FaLsE", 9), 0);
    assert_eq!(mdl_parse_int_or_bool(b"maybe", 9), 9);

    let pos_ov = mdl_scan_int(b"999999999999999999999", 0, 7);
    assert_eq!(pos_ov.matched, 1);
    assert_eq!(pos_ov.value, i32::MAX);
    let neg_ov = mdl_scan_int(b"-999999999999999999999", 0, 7);
    assert_eq!(neg_ov.matched, 1);
    assert_eq!(neg_ov.value, i32::MIN);
    let min_exact = mdl_scan_int(b"-2147483648", 0, 7);
    assert_eq!(min_exact.matched, 1);
    assert_eq!(min_exact.value, i32::MIN);

    assert!(mdl_parse_bool(b"yes", true));
    assert!(!mdl_parse_bool(b"yes", false));
    assert!(mdl_parse_bool(b"TRUE", false));
    assert!(mdl_parse_bool(b"1", false));
    assert!(!mdl_parse_bool(b"0", true));

    assert_eq!(mdl_float_prefix_end(b"1.5abc", 0), 3);
    assert_eq!(mdl_float_prefix_end(b"1.#INF", 0), 2);
    assert_eq!(mdl_float_prefix_end(b"1e", 0), 1);
    assert_eq!(mdl_float_prefix_end(b"2e2", 0), 3);
    assert_eq!(mdl_float_prefix_end(b".", 0), 0);
    assert_eq!(mdl_float_prefix_end(b".5", 0), 2);
    assert_eq!(mdl_float_prefix_end(b"-infinityX", 0), 9);

    assert_eq!(mdl_classify_node_kind(b"TriMesh"), MDL_NODE_TRIMESH);
    assert_eq!(mdl_classify_node_kind(b"DANGLYMESH"), MDL_NODE_DANGLY);
    assert_eq!(mdl_classify_node_kind(b"aabb"), MDL_NODE_AABB);
    assert_eq!(mdl_classify_node_kind(b"unknown"), MDL_NODE_DUMMY);

    assert_eq!(mdl_classify_model_type(b"Tile"), 2);
    assert_eq!(mdl_classify_model_type(b"Character"), 4);
    assert_eq!(mdl_classify_model_type(b"effects"), 1);
    assert_eq!(mdl_classify_model_type(b"DOOR"), 8);
    assert_eq!(mdl_classify_model_type(b"tile extra"), 0);

    assert_eq!(mdl_classify_render_hint(b"NormalAndSpecMapped"), 2);
    assert_eq!(mdl_classify_render_hint(b"normaltangents"), 3);
    assert_eq!(mdl_classify_render_hint(b"none"), 1);
    assert_eq!(mdl_classify_render_hint(b"other"), 0);

    assert_eq!(mdl_classify_top_command(b"newmodel"), MDL_CMD_NEWMODEL);
    assert_eq!(mdl_classify_top_command(b"NEWMODEL"), MDL_CMD_NONE);
    assert_eq!(mdl_classify_top_command(b"beginwalkmeshgeom"), MDL_CMD_BEGINWALKMESHGEOM);
}

#[test]
fn mdl_ascii_graph_cycle_prune_reorder_and_bounds() {
    assert_eq!(mdl_blob_slice_fits(10, 100, i32::MAX, 16), None);
    assert_eq!(mdl_blob_slice_fits(10, 100, 5, 16), Some(80));
    assert_eq!(mdl_blob_slice_fits(21, 100, 5, 16), None);

    let c = mdl_cap_elements(2_000_000_000, 100, 12, false);
    assert_eq!(c.clamped, 1);
    assert_eq!(c.count, 50);

    assert!(!mdl_track_fits(MDL_CTL_POSITION, 1, false, 2, 2));
    assert!(mdl_track_fits(MDL_CTL_POSITION, 3, false, 2, 6));
    assert!(!mdl_track_fits(MDL_CTL_ORIENTATION, 3, false, 1, 3));
    assert!(mdl_track_fits(MDL_CTL_ORIENTATION, 4, true, 1, 12));

    let mut parents = [-1, 2, 1, 99];
    let cuts = mdl_break_parent_cycles(&mut parents);
    assert!(cuts >= 2);
    assert_eq!(parents[0], -1);
    assert_eq!(parents[3], -1);
    for i in 0..parents.len() {
        let mut cur = i as i32;
        let mut hops = 0;
        while cur >= 0 && hops <= parents.len() {
            cur = parents[cur as usize];
            hops += 1;
        }
        assert!(cur < 0);
    }

    let ap = [-1, 0, 1, 2, 0];
    let mut keep = [0u8; 5];
    let mut clear = [0u8; 5];
    let mut remap = [0i32; 5];
    let kept = mdl_prune_to_anim_root(&ap, 2, &mut keep, &mut clear, &mut remap);
    assert_eq!(kept, 4);
    assert_eq!(keep, [1, 1, 1, 1, 0]);
    assert_eq!(clear, [1, 1, 0, 0, 0]);
    assert_eq!(remap, [0, 1, 2, 3, -1]);

    let is_mesh = [0u8, 1, 0, 1, 1];
    let trans = [0, 2, 0, 0, 5];
    let mut kids = [1, 2, 4, 3, 0];
    assert!(mdl_reorder_children(&mut kids, &is_mesh, &trans));
    assert_eq!(is_mesh[kids[0] as usize], 0);
    assert_eq!(is_mesh[kids[1] as usize], 0);
    assert_eq!(kids[2], 3);
    assert_eq!(kids[3], 1);
    assert_eq!(kids[4], 4);

    let mut big_mesh = vec![1u8; 64];
    big_mesh[63] = 0;
    let mut big_trans: Vec<i32> = (0..64).rev().collect();
    big_trans[0] = 100;
    let mut big_kids: Vec<i32> = (0..64).collect();
    assert!(mdl_reorder_children(&mut big_kids, &big_mesh, &big_trans));
    assert_eq!(big_kids[0], 63);
}

#[test]
fn mdl_post_touch_degenerate_bone_and_math() {
    let v0 = [0, 0, 1];
    let v1 = [1, 2, 1];
    let v2 = [2, 3, 2];
    let mut at = [0i32; 5];
    let total = mdl_build_touch_counts(&v0, &v1, &v2, 4, &mut at).unwrap();
    let mut list = vec![0i32; total];
    assert!(mdl_build_touch_fill(&v0, &v1, &v2, 4, &at, &mut list));
    assert_eq!(list[at[1] as usize], 0);
    assert_eq!(list[at[1] as usize + 1], 2);
    assert_eq!(list[at[1] as usize + 2], -1);

    let mut keep = [0i32; 3];
    let kept = mdl_purge_degenerate_faces(&v0, &v1, &v2, &mut keep);
    assert_eq!(kept, 2);
    assert_eq!(&keep[..kept], &[0, 1]);

    assert_eq!(mdl_skin_bone_slot_index(0x4000_0000, 0, 16), None);
    assert_eq!(mdl_skin_bone_slot_index(0x2000_0000, 0, 16), None);
    assert_eq!(mdl_skin_bone_slot_index(-1, 0, 16), None);
    assert_eq!(mdl_skin_bone_slot_index(2, 3, 16), Some(11));
    assert_eq!(mdl_skin_bone_slot_index(4, 0, 16), None);

    let near_unit = mdl_normalize_vec3([1.000001, 0.0, 0.0]);
    assert!((near_unit[0] - 1.000001).abs() < 1e-7);
    assert_eq!(mdl_normalize_vec3([0.0, 0.0, 0.0]), [1.0, 0.0, 0.0]);
    assert_eq!(mdl_normalize_vec3([f32::NAN, 0.0, 0.0]), [1.0, 0.0, 0.0]);

    assert_eq!(mdl_pack_color_rgb([1.0, 0.5, 0.0]), 0xFF00_80FF);
    let q = mdl_axis_angle_to_quat(0.0, 0.0, 1.0, 0.0);
    assert!((q[3] - 1.0).abs() < 1e-6 && q[2].abs() < 1e-6);
}

#[test]
fn nwsync_validation_framing_and_path_safety() {
    let valid_sha = b"0123456789abcdef0123456789ABCDEF01234567";
    assert!(nwsync_is_valid_sha1_hex(valid_sha));
    assert!(!nwsync_is_valid_sha1_hex(b"0123456789abcdef0123456789ABCDEF0123456g"));
    assert!(!nwsync_is_valid_sha1_hex(b"short"));
    assert_eq!(nwsync_sha1_prefix_u64(valid_sha), Some(0x0123_4567_89AB_CDEF));
    let pk = nwsync_parse_pack_key(valid_sha);
    assert_eq!(pk.ok, 1);
    assert_eq!(pk.a, 0x0123_4567_89AB_CDEF);
    assert_eq!(pk.b, 0x0123_4567_89AB_CDEF);
    assert_eq!(pk.c, 0x0123_4567);

    let mut rr = [0u8; 16];
    assert_eq!(nwsync_normalize_resref(b"CX_Check", &mut rr), 8);
    assert_eq!(&rr[..8], b"cx_check");
    assert_eq!(nwsync_normalize_resref(b"abc\0DEF", &mut rr), 3);
    assert_eq!(&rr[..3], b"abc");
    assert_eq!(nwsync_normalize_resref(b"0123456789abcdefX", &mut rr), 0);

    assert_eq!(nwsync_classify_sqlite_path(b"/var/nwn/nwsync/nwsyncmeta.sqlite3"), NWSYNC_DB_META);
    assert_eq!(nwsync_classify_sqlite_path(b"D:\\nwn\\nwsync\\NWSYNCMETA.SQLITE3"), NWSYNC_DB_META);
    assert_eq!(nwsync_classify_sqlite_path(b"/tmp/nwsync/nwsyncdata_0.sqlite3"), NWSYNC_DB_SHARD);
    assert_eq!(nwsync_classify_sqlite_path(b"D:\\nwsync\\nwsyncdata_12.sqlite3"), NWSYNC_DB_SHARD);
    assert_eq!(nwsync_classify_sqlite_path(b"/tmp/nwsync/nwsyncdata_0.sqlite3-wal"), NWSYNC_DB_NONE);
    assert_eq!(nwsync_classify_sqlite_path(b"/tmp/nwsync/nwsyncdata_x.sqlite3"), NWSYNC_DB_NONE);

    assert!(nwsync_is_safe_rel_path(b"nwsyncdata_0.sqlite3"));
    assert!(nwsync_is_safe_rel_path(b"sub/file..txt"));
    assert!(!nwsync_is_safe_rel_path(b"../escape.sqlite3"));
    assert!(!nwsync_is_safe_rel_path(b"a\\..\\b"));
    assert!(!nwsync_is_safe_rel_path(b"/abs/path"));
    assert!(!nwsync_is_safe_rel_path(b"C:\\abs\\path"));
    assert!(!nwsync_is_safe_rel_path(b"bad\0nul"));

    let mut blob = [0u8; 28];
    blob[0..4].copy_from_slice(&NSYC_MAGIC.to_le_bytes());
    blob[4..8].copy_from_slice(&NSYC_VERSION.to_le_bytes());
    blob[8..12].copy_from_slice(&NSYC_PROVIDER_ZSTD.to_le_bytes());
    blob[12..16].copy_from_slice(&96u32.to_le_bytes());
    blob[16..20].copy_from_slice(&1u32.to_le_bytes());
    blob[20..24].copy_from_slice(&0u32.to_le_bytes());
    let ok = nwsync_validate_nsyc_header(&blob);
    assert_eq!(ok.err, NSYC_ERR_OK);
    assert_eq!(ok.plain_size, 96);
    assert_eq!(ok.frame_offset, 24);
    assert_eq!(ok.frame_len, 4);

    assert_eq!(nwsync_validate_nsyc_header(&blob[..24]).err, NSYC_ERR_EMPTY_FRAME);
    assert_eq!(nwsync_validate_nsyc_header(&blob[..23]).err, NSYC_ERR_SHORT);

    blob[12..16].copy_from_slice(&(-1i32 as u32).to_le_bytes());
    assert_eq!(nwsync_validate_nsyc_header(&blob).err, NSYC_ERR_PLAIN_SIZE);
}

#[test]
fn mtr_extra_slots_and_parameters_disjoint_from_env_slot() {
    let l1 = b"texture11 plc_ao";
    let p1 = mtr_parse_extra_texture_line(l1);
    assert_eq!(p1.matched, 1);
    assert_eq!(p1.slot_num, 11);
    assert_eq!(p1.slot_idx, 0);
    assert_eq!(&l1[p1.name_start..p1.name_start + p1.name_len], b"plc_ao");

    let l2 = b"  Texture12\tbar_ao  trailing";
    let p2 = mtr_parse_extra_texture_line(l2);
    assert_eq!(p2.matched, 1);
    assert_eq!(p2.slot_num, 12);
    assert_eq!(&l2[p2.name_start..p2.name_start + p2.name_len], b"bar_ao");

    assert_eq!(mtr_parse_extra_texture_line(b"texture9 engine_owned").matched, 0);
    assert_eq!(mtr_parse_extra_texture_line(b"texture100 too_far").matched, 0);
    assert_eq!(mtr_parse_extra_texture_line(b"texture11x junk").matched, 0);
    assert_eq!(mtr_parse_extra_texture_line(b"texture64 env_collision").matched, 0);

    let l4 = b"texture14 0123456789abcdefXYZ";
    let p4 = mtr_parse_extra_texture_line(l4);
    assert_eq!(p4.matched, 1);
    assert_eq!(p4.slot_num, 14);
    assert_eq!(p4.name_len, 16);
    assert_eq!(&l4[p4.name_start..p4.name_start + p4.name_len], b"0123456789abcdef");

    let snow = mtr_parse_cx_parameter_line(b"  parameter int CxSnowCover 1 ");
    assert_eq!(snow.kind, MTR_PARAM_CX_SNOW_COVER);
    assert_eq!(snow.value, 1);
    let rain = mtr_parse_cx_parameter_line(b"parameter INT cxrainwetness 2");
    assert_eq!(rain.kind, MTR_PARAM_CX_RAIN_WETNESS);
    assert_eq!(rain.value, 2);
    assert_eq!(mtr_parse_cx_parameter_line(b"parameter float CxSnowCover 1.0").kind, MTR_PARAM_NONE);

    let m = mtr_slot_mask_add(0, 11).unwrap();
    let m = mtr_slot_mask_add(m, 14).unwrap();
    assert!(mtr_slot_mask_valid(m));
    assert_eq!(mtr_slot_mask_add(m, MTR_ENV_SLOT), None);
    assert_eq!(mtr_slot_mask_add(m, 10), None);
    assert_eq!(mtr_slot_mask_add(m, 15), None);
    assert!(!mtr_slot_mask_valid(1u64 << 0));
}

#[test]
fn raster_obj_and_tiles_validators() {
    let rows = [1, 0];
    let ok = raster_validate_plt_inputs(16, 16, 4, &rows, 2);
    assert_eq!(ok.ok, 1);
    assert_eq!(ok.pixel_count, 256);
    assert_eq!(ok.palette_bytes, 2048);

    assert_eq!(raster_validate_plt_inputs(16, 16, 2, &[2, 0], 2).err, RASTER_PLT_ROW_OOB);
    assert_eq!(raster_validate_plt_inputs(16, 16, 0, &[0x0040_0000], 1).err, RASTER_PLT_ROW_OOB);
    assert_eq!(raster_validate_plt_inputs(16, 16, 4, &rows, -1).err, RASTER_PLT_BAD_LAYERS);
    assert_eq!(raster_validate_plt_inputs(16, 16, 4, &[-1], 1).err, RASTER_PLT_NEG_ROW);

    assert_eq!(raster_first_diff(b"abcd", b"abXd"), 2);
    assert_eq!(raster_first_diff(b"abc", b"abc"), 3);

    let mut bs = vec![0u8; 8 + 2 + 3 * OBJ_PLAIN_STRIDE as usize];
    let rec0: u32 = 10;
    bs[8..10].copy_from_slice(&3u16.to_le_bytes());
    let kinds = [1234u16, 77u16, 1234u16];
    for (k, &kind) in kinds.iter().enumerate() {
        let off = rec0 as usize + k * OBJ_PLAIN_STRIDE as usize + OBJ_PLAIN_APP_AT as usize;
        bs[off..off + 2].copy_from_slice(&kind.to_le_bytes());
    }
    let cursor = rec0 + OBJ_PLAIN_STRIDE as u32;
    let sm = obj_shape_match(&bs, cursor, 1234, OBJ_PLAIN_STRIDE, OBJ_PLAIN_APP_AT);
    assert_eq!(sm.ok, 1);
    assert_eq!(sm.rec0, rec0);
    assert_eq!(sm.count, 3);

    let mut st = ObjBlockState {
        rec0: sm.rec0,
        count: sm.count,
        stride: OBJ_PLAIN_STRIDE,
        appearance_at: OBJ_PLAIN_APP_AT,
        seen: 0,
        peeked: 1,
        block_off: 0,
        _pad: [0; 2],
        stood: 0,
    };
    assert_eq!(obj_track_step(&mut st, &bs, 77), TRACK_CONTINUE);
    assert_eq!(obj_track_step(&mut st, &bs, 1234), TRACK_COMPLETE);
    assert_eq!(st.peeked, 0);

    assert_eq!(tiles_grid_count(-4, -4), None);
    assert_eq!(tiles_grid_count(32, 32), Some(1024));

    let flags = [0x0000u16, 0x00ff, 0x0081, 0x1234];
    let ids = [17i32, 0, 499, 42];
    let mut tb = vec![0u8; 8];
    for k in 0..4 {
        tb.extend_from_slice(&ids[k].to_le_bytes());
        tb.extend_from_slice(&0i32.to_le_bytes());
        tb.extend_from_slice(&0i32.to_le_bytes());
        tb.extend_from_slice(&flags[k].to_le_bytes());
        let extra = flags[k].to_le_bytes()[0].count_ones() as usize;
        tb.resize(tb.len() + extra, 0);
    }
    let mut out_ids = [0i32; 4];
    let res = tiles_walk(&tb, 8 + 12, 17, false, 4, 500, &mut out_ids);
    assert_eq!(res.ok, 1);
    assert_eq!(out_ids, ids);
    assert_eq!(tiles_walk(&tb, (tb.len() + 100) as u32, 17, false, 4, 500, &mut out_ids).ok, 0);
}

#[test]
fn mdl_break_cycles_all_topologies_nwsync_all_errors_and_raster_tga_helpers() {
    // Parent cycle topologies: empty, self-loop, 3-cycle, lasso, i32::MIN.
    let mut empty: [i32; 0] = [];
    assert_eq!(mdl_break_parent_cycles(&mut empty), 0);

    let mut self_loop = [0i32];
    assert_eq!(mdl_break_parent_cycles(&mut self_loop), 1);
    assert_eq!(self_loop, [-1]);

    let mut tri_cycle = [1i32, 2, 0];
    assert_eq!(mdl_break_parent_cycles(&mut tri_cycle), 1);
    assert!(tri_cycle.contains(&-1));

    let mut lasso = [1i32, 2, 1];
    assert_eq!(mdl_break_parent_cycles(&mut lasso), 1);
    for i in 0..lasso.len() {
        assert_ne!(lasso[i], i as i32);
    }

    let mut extreme = [i32::MIN, i32::MAX, 2];
    assert_eq!(mdl_break_parent_cycles(&mut extreme), 3);
    assert_eq!(extreme, [-1, -1, -1]);

    // Path traversal mixed separators, tails, Windows relative drive letter.
    assert!(!nwsync_is_safe_rel_path(b""));
    assert!(!nwsync_is_safe_rel_path(b".."));
    assert!(!nwsync_is_safe_rel_path(b"a/.."));
    assert!(!nwsync_is_safe_rel_path(b"a\\.."));
    assert!(!nwsync_is_safe_rel_path(b"a/..\\b"));
    assert!(!nwsync_is_safe_rel_path(b"a\\../b"));
    assert!(!nwsync_is_safe_rel_path(b"C:rel"));
    assert!(!nwsync_is_safe_rel_path(b"a/\0b"));
    assert!(nwsync_is_safe_rel_path(b"a/.../b"));
    assert!(nwsync_is_safe_rel_path(b"sub/dir/file.dat"));

    // nwsync_should_enqueue_pack boundaries.
    assert!(nwsync_should_enqueue_pack(RESTYPE_MDL, 128, 1024, false));
    assert!(!nwsync_should_enqueue_pack(RESTYPE_MDL, 128, 1024, true)); // background
    assert!(!nwsync_should_enqueue_pack(RESTYPE_MDL, 0, 1024, false)); // empty
    assert!(!nwsync_should_enqueue_pack(RESTYPE_MDL, -5, 1024, false)); // negative
    assert!(!nwsync_should_enqueue_pack(RESTYPE_MDL, 1025, 1024, false)); // over cap
    assert!(!nwsync_should_enqueue_pack(0xFFFF, 128, 1024, false)); // non-packable

    // nwsync_validate_nsyc_header: every error branch + unaligned slice (&buf[1..]).
    let make_hdr = |magic: u32, ver: u32, prov: u32, plain: i32, flags: u32, extra: usize| -> Vec<u8> {
        let mut b = vec![0u8; 24 + extra];
        b[0..4].copy_from_slice(&magic.to_le_bytes());
        b[4..8].copy_from_slice(&ver.to_le_bytes());
        b[8..12].copy_from_slice(&prov.to_le_bytes());
        b[12..16].copy_from_slice(&(plain as u32).to_le_bytes());
        b[16..20].copy_from_slice(&flags.to_le_bytes());
        b
    };
    assert_eq!(nwsync_validate_nsyc_header(&make_hdr(0xDEAD_BEEF, NSYC_VERSION, NSYC_PROVIDER_ZSTD, 64, 1, 4)).err, NSYC_ERR_HEADER);
    assert_eq!(nwsync_validate_nsyc_header(&make_hdr(NSYC_MAGIC, 99, NSYC_PROVIDER_ZSTD, 64, 1, 4)).err, NSYC_ERR_HEADER);
    assert_eq!(nwsync_validate_nsyc_header(&make_hdr(NSYC_MAGIC, NSYC_VERSION, 0x1234_5678, 64, 1, 4)).err, NSYC_ERR_PROVIDER);
    assert_eq!(nwsync_validate_nsyc_header(&make_hdr(NSYC_MAGIC, NSYC_VERSION, NSYC_PROVIDER_ZSTD, 0, 1, 4)).err, NSYC_ERR_PLAIN_SIZE);
    assert_eq!(nwsync_validate_nsyc_header(&make_hdr(NSYC_MAGIC, NSYC_VERSION, NSYC_PROVIDER_ZSTD, 64, 0, 4)).err, NSYC_ERR_ZSTD_SUB);
    // Unaligned offset (&padded[1..]) succeeds identically.
    let good = make_hdr(NSYC_MAGIC, NSYC_VERSION, NSYC_PROVIDER_ZSTD, 128, 1, 8);
    let mut padded = vec![0xAAu8];
    padded.extend_from_slice(&good);
    let unaligned_ok = nwsync_validate_nsyc_header(&padded[1..]);
    assert_eq!(unaligned_ok.err, NSYC_ERR_OK);
    assert_eq!(unaligned_ok.plain_size, 128);
    assert_eq!(unaligned_ok.frame_len, 8);

    // Raster TGA helpers: post_classify, fields_agree, prepare_tga_eligible.
    assert_eq!(raster_tga_post_classify(0, 16, 4, 0, 18 + 64), RASTER_POST_NO_PIXELS);
    assert_eq!(raster_tga_post_classify(16, 16, 0, 0, 18 + 512), RASTER_POST_NO_PIXELS);
    assert_eq!(raster_tga_post_classify(16, 16, 4, 250, 18 + 10), RASTER_POST_ID_OVERRUN);
    assert_eq!(raster_tga_post_classify(16, 16, 4, 0, 18 + 16 * 16 * 4), RASTER_POST_OK);
    assert_eq!(raster_tga_post_classify(16, 16, 3, 2, 18 + 2 + 16 * 16 * 3), RASTER_POST_OK);

    assert!(raster_tga_fields_agree(true, 18, 18, 1, 2, 1024, 0, 0, 0, 0, 18, 1042, 1024, 18));
    assert!(raster_tga_fields_agree(true, 18, 18, 1, 10, 1024, 1024, 1, 1, 0, 0, 1042, 1024, 18));
    assert!(!raster_tga_fields_agree(false, 18, 18, 1, 2, 1024, 0, 0, 0, 0, 18, 1042, 1024, 18));
    assert!(!raster_tga_fields_agree(true, 18, 18, 1, 2, 1024, 0, 1, 0, 0, 18, 1042, 1024, 18));

    assert_eq!(raster_prepare_tga_eligible(0, false, false, 4, 16, 16), RASTER_PREP_OK);
    assert_eq!(raster_prepare_tga_eligible(1, false, false, 4, 16, 16), RASTER_PREP_NOT_PIXELS);
    assert_eq!(raster_prepare_tga_eligible(0, true, false, 4, 16, 16), RASTER_PREP_BEYOND_NOT_OWNED);
    assert_eq!(raster_prepare_tga_eligible(0, false, false, 2, 16, 16), RASTER_PREP_BAD_PX);
    assert_eq!(raster_prepare_tga_eligible(0, false, false, 4, 0, 16), RASTER_PREP_EMPTY_OR_OVERFLOW);
}

/// A 512-byte table leaf holding one row: `payload` bytes long, keyed `rowid`, its overflow at page `first`.
fn sqlite_leaf(payload: u16, rowid: u8, local: usize, first: u32) -> Vec<u8> {
    let mut p = vec![0u8; 512];
    p[0] = 13;
    p[4] = 1;
    let cell = 20usize;
    p[8..10].copy_from_slice(&(cell as u16).to_be_bytes());
    p[cell] = 0x80 | (payload >> 7) as u8;
    p[cell + 1] = (payload & 0x7f) as u8;
    p[cell + 2] = rowid;
    p[cell + 3 + local..cell + 7 + local].copy_from_slice(&first.to_be_bytes());
    p
}

#[test]
fn sqlite_page_layout_accepts_only_a_real_header() {
    let mut h = [0u8; 100];
    h[..16].copy_from_slice(b"SQLite format 3\0");
    h[16] = 0x10;
    assert_eq!(sqlite_page_layout(&h), Some((4096, 4096)));
    h[20] = 8;
    assert_eq!(sqlite_page_layout(&h), Some((4096, 4088)));
    h[16] = 0;
    h[17] = 1;
    assert_eq!(sqlite_page_layout(&h), Some((65536, 65528)));
    h[16] = 3;
    assert_eq!(sqlite_page_layout(&h), None);
    h[16] = 0x10;
    h[17] = 0;
    h[0] = b's';
    assert_eq!(sqlite_page_layout(&h), None);
    assert_eq!(sqlite_page_layout(&h[..99]), None);
}

#[test]
fn sqlite_rowid_step_walks_interior_pages_by_key() {
    let mut p = vec![0u8; 512];
    p[0] = 5;
    p[4] = 2;
    p[8..12].copy_from_slice(&30u32.to_be_bytes());
    for (i, (child, key)) in [(10u32, 5u8), (20, 9)].into_iter().enumerate() {
        let cell = 100 + i * 8;
        p[12 + 2 * i..14 + 2 * i].copy_from_slice(&(cell as u16).to_be_bytes());
        p[cell..cell + 4].copy_from_slice(&child.to_be_bytes());
        p[cell + 4] = key;
    }
    for (rowid, child) in [(1, 10), (5, 10), (6, 20), (9, 20), (10, 30)] {
        let want = SqlitePageStep { kind: SQLITE_STEP_CHILD, page: child, pages: 0 };
        assert_eq!(sqlite_rowid_step(&p, 2, 512, rowid), want, "rowid {rowid}");
    }
    // Page 1 carries the database header ahead of its B-tree header.
    let mut first = vec![0u8; 100];
    first.extend_from_slice(&p);
    for at in [112usize, 114] {
        let o = be_u16(&first, at) + 100;
        first[at..at + 2].copy_from_slice(&o.to_be_bytes());
    }
    assert_eq!(sqlite_rowid_step(&first, 1, 512, 6).page, 20);
}

fn be_u16(b: &[u8], at: usize) -> u16 {
    u16::from_be_bytes([b[at], b[at + 1]])
}

#[test]
fn sqlite_rowid_step_finds_the_overflow_chain() {
    // Usable 512: max_local 477, min_local 39. 2000 bytes spill to 39 + 1961 % 508 = 476 local, then 3 full pages.
    let p = sqlite_leaf(2000, 7, 476, 41);
    let found = SqlitePageStep { kind: SQLITE_STEP_FOUND, page: 41, pages: 3 };
    assert_eq!(sqlite_rowid_step(&p, 3, 512, 7), found);
    assert_eq!(sqlite_rowid_step(&p, 3, 512, 8), SqlitePageStep::default());
    // 1000 bytes would leave 492 local, past max_local, so min_local stays and 961 bytes take 2 pages.
    let p = sqlite_leaf(1000, 7, 39, 41);
    assert_eq!(sqlite_rowid_step(&p, 3, 512, 7), SqlitePageStep { pages: 2, ..found });
    let p = sqlite_leaf(300, 7, 300, 0);
    assert_eq!(sqlite_rowid_step(&p, 3, 512, 7), SqlitePageStep { page: 0, pages: 0, ..found });
}

#[test]
fn sqlite_rowid_step_refuses_damaged_pages() {
    let good = sqlite_leaf(2000, 7, 476, 41);
    for cut in 0..good.len() {
        let _ = sqlite_rowid_step(&good[..cut], 3, 512, 7);
    }
    let mut far = good.clone();
    far[8..10].copy_from_slice(&0xffffu16.to_be_bytes());
    assert_eq!(sqlite_rowid_step(&far, 3, 512, 7), SqlitePageStep::default());
    assert_eq!(sqlite_rowid_step(&[0xff; 512], 3, 512, 7), SqlitePageStep::default());
    assert_eq!(sqlite_rowid_step(&[], 3, 0, 7), SqlitePageStep::default());
}

#[test]
fn sqlite_overflow_run_stops_where_the_chain_leaves_file_order() {
    let chain = |next: &[u32]| -> Vec<u8> {
        next.iter()
            .flat_map(|n| {
                let mut p = vec![0u8; 512];
                p[..4].copy_from_slice(&n.to_be_bytes());
                p
            })
            .collect()
    };
    assert_eq!(sqlite_overflow_run(&chain(&[42, 43, 44]), 512, 41), (3, 44));
    assert_eq!(sqlite_overflow_run(&chain(&[42, 90, 44]), 512, 41), (2, 90));
    assert_eq!(sqlite_overflow_run(&chain(&[42, 0, 44]), 512, 41), (2, 0));
    assert_eq!(sqlite_overflow_run(&chain(&[42]), 512, u32::MAX), (1, 42));
    assert_eq!(sqlite_overflow_run(&[0; 511], 512, 41), (0, 0));
    assert_eq!(sqlite_overflow_run(&[0; 512], 0, 41), (0, 0));
}
