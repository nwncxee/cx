use core::mem::{align_of, size_of};

use super::*;

#[test]
fn pod_sizes_and_layouts_match_csharp_and_shaders() {
    assert_eq!(size_of::<DrawRecordPod>(), DRAW_BYTES);
    assert_eq!(DRAW_BYTES, 288);
    assert_eq!(size_of::<CullSrcRecPod>(), 40);
    assert_eq!(size_of::<StaticWatchPod>(), 12);
    assert_eq!(size_of::<ParamRowPod>(), 88);
    assert_eq!(size_of::<BatchCutKeyPod>(), 40);
    assert_eq!(align_of::<BatchCutKeyPod>(), 8);
    assert_eq!(size_of::<BatchCutDecision>(), 8);
    assert_eq!(size_of::<BatchBoundariesOut>(), 32);
    assert_eq!(size_of::<RecordFrameStatePod>(), 124);
    assert_eq!(size_of::<RecordUploadTrackerPod>(), 136);
    assert_eq!(size_of::<PassBlockFillIn>(), 216);
    assert!(draw_record_layout_valid());
    assert!(pass_block_layout_valid());
}

#[test]
fn sort_keys_roundtrip_order_and_clamp_edge_cases() {
    let unlit_culled = sort_key_of(false, false, 0);
    let unlit_free = sort_key_of(true, false, MAX_VDOS - 1);
    let lit_culled = sort_key_of(false, true, 0);
    let lit_max = sort_key_of(true, true, MAX_VDOS - 1);
    assert_eq!(unlit_culled, 0);
    assert!(unlit_free < lit_culled);
    assert_eq!(lit_max, 4 * MAX_VDOS - 1);
    assert_eq!(sort_key_decode(lit_max), (true, true, MAX_VDOS - 1));
    assert_eq!(sort_key_decode(sort_key_of(false, true, -5)), (false, true, 0));
    assert_eq!(sort_key_decode(sort_key_of(false, false, MAX_VDOS + 99)), (false, false, MAX_VDOS - 1));

    let init_ceil = INITIAL_FEAT_COUNT - 1;
    assert_eq!(feat_prim_key_of(init_ceil, PRIM_TYPES - 1, init_ceil), INITIAL_FEAT_COUNT * PRIM_TYPES - 1);
    assert_eq!(feat_prim_key_of(init_ceil, PRIM_TYPES + 5, init_ceil), INITIAL_FEAT_COUNT * PRIM_TYPES - 1);
    assert_eq!(feat_prim_key_of(init_ceil + 3, 0, init_ceil), (INITIAL_FEAT_COUNT - 1) * PRIM_TYPES);
    assert_eq!(feat_prim_key_of(500, PRIM_TYPES - 1, 500), 501 * PRIM_TYPES - 1);
    assert_eq!(feat_prim_key_of(505, 0, 500), 500 * PRIM_TYPES);
    assert_eq!(feat_prim_key_of(0, -1, init_ceil), 0);
    // Negative & huge feat_ceiling no longer panic or overflow.
    assert_eq!(feat_prim_key_of(10, 3, -5), 3);
    assert!(feat_prim_key_of(i32::MAX, PRIM_TYPES, i32::MAX) > 0);

    // BlendTieOf: ascending hint > part, negative part clamped to 0.
    assert!(blend_tie_of(0, 10) < blend_tie_of(1, 11));
    assert!(blend_tie_of(1, 11) < blend_tie_of(1, 12));
    assert!(blend_tie_of(1, 12) < blend_tie_of(9, 19));
    assert_eq!(blend_tie_of(-5, -100), 0);
    assert_eq!(blend_tie_of(2000, MAX_PARTS), blend_tie_of(1023, MAX_PARTS));

    // OitStateRankOf parity with OitOrderSelfCheck.
    assert_eq!(oit_state_rank_of(7, true, true, 3, 2047), SLOT_MAX);
    assert_eq!(oit_state_rank_of(0, false, false, 0, 0), 0);
    assert!(oit_state_rank_of(0, true, false, 3, 100) < oit_state_rank_of(0, true, true, 0, 0));
    assert!(oit_state_rank_of(4, true, false, 3, 10) < oit_state_rank_of(0, true, false, 0, 11));
    assert!(oit_state_rank_of(3, true, false, 0, 0) < oit_state_rank_of(4, true, false, 0, 0));
}

#[test]
fn oit_order_selfcheck_parity_and_ghost_curve_hardening() {
    assert!(oit_grouped(0.5, false, false));
    assert!(oit_grouped(0.999, false, false));
    assert!(!oit_grouped(1.0, false, false));
    assert!(oit_grouped(1.0, true, false));
    assert!(oit_grouped(1.0, false, true));
    assert!(!oit_grouped(f32::NAN, false, false));

    assert_eq!(ghost_curve(0.5, 2.0), 0.75);
    assert_eq!(ghost_curve(0.25, 1.0), 0.25);
    assert_eq!(ghost_curve(0.0, 1.5), 0.0);
    assert_eq!(ghost_curve(1.0, 1.5), 1.0);
    // Hardened against NaN/Inf/out-of-range alpha.
    assert_eq!(ghost_curve(1.0001, 1.5), 1.0);
    assert_eq!(ghost_curve(-0.2, 1.5), 0.0);
    assert_eq!(ghost_curve(f32::NAN, 2.0), 0.0);
    assert_eq!(ghost_curve(0.4, f32::NAN), 0.4);

    // Exact run from AlloyRenderer.OitOrderSelfCheck.
    let run: [(bool, bool, i32, bool, i32); 10] = [
        (false, false, 0, false, 50),
        (true, false, 0, false, 900),
        (false, true, 0, false, 10),
        (false, false, 0, false, 20),
        (false, false, 7, false, 5),
        (true, false, 0, false, 3),
        (false, false, 0, true, 1),
        (false, true, 0, false, 400),
        (false, false, 7, false, 2),
        (false, false, MAX_OBJECTS, true, MAX_OWNED - 1),
    ];

    let order = |free: bool| -> [(i32, bool); 10] {
        let mut comp = [0u64; 10];
        let mut work = [0u64; 10];
        for (a, &(decal, oit_out, gob, dis, rank)) in run.iter().enumerate() {
            comp[a] = blend_comp(blend_rank_of(decal, free, oit_out, gob, dis, rank), a as i32, dis);
        }
        sort_u64_keys(&mut comp, &mut work);
        let mut out = [(0i32, false); 10];
        for i in 0..10 {
            out[i] = (comp_pos(comp[i]), comp_dis(comp[i]));
        }
        out
    };

    assert_eq!(
        order(true),
        [
            (1, false), (5, false), (3, false), (0, false), (6, true),
            (8, false), (4, false), (9, true), (2, false), (7, false),
        ]
    );
    assert_eq!(
        order(false),
        [
            (1, false), (5, false), (0, false), (2, false), (3, false),
            (4, false), (6, true), (7, false), (8, false), (9, true),
        ]
    );

    // Negative gob/rank/pos cannot corrupt higher bits.
    let neg_rank = blend_rank_of(false, true, false, -7, false, -99);
    assert_eq!(neg_rank, blend_rank_of(false, true, false, 0, false, 0));
    let neg_comp = blend_comp(neg_rank, -5, true);
    assert_eq!(comp_pos(neg_comp), 0);
    assert!(comp_dis(neg_comp));
}

#[test]
fn sort_blended_bulk_parity_and_nan_safety() {
    let mut idx = [10, 11, 12, 13];
    let mut key = [1.0f32, 9.0, 5.0, 9.0];
    let mut alpha = [0.1f32, 0.2, 0.3, 0.4];
    let mut sc = [0u64; 64];
    let mut si = [0i32; 64];
    let mut sk = [0.0f32; 64];
    let mut sa = [0.0f32; 64];
    let mut st = [0u32; 64];
    sort_blended_bulk(&mut idx, &mut key, &mut alpha, None, &mut sc, &mut si, &mut sk, &mut sa, None);
    assert_eq!(idx, [11, 13, 12, 10]);
    assert_eq!(key, [9.0, 9.0, 5.0, 1.0]);
    assert_eq!(alpha, [0.2, 0.4, 0.3, 0.1]);

    // > InsertionMax (40 entries), without tie.
    let mut bi = [0i32; 40];
    let mut bk = [0.0f32; 40];
    let mut ba = [0.0f32; 40];
    for a in 0..40 {
        bi[a] = 100 + a as i32;
        bk[a] = (a % 5) as f32;
        ba[a] = a as f32 * 0.01;
    }
    sort_blended_bulk(&mut bi, &mut bk, &mut ba, None, &mut sc, &mut si, &mut sk, &mut sa, None);
    for r in 0..40 {
        let want = (4 - r / 8) + 5 * (r % 8);
        assert_eq!(bi[r], 100 + want as i32);
        assert_eq!(bk[r], (want % 5) as f32);
        assert_eq!(ba[r], want as f32 * 0.01);
    }

    // Small with tie.
    let mut ti = [42, 103, 512, 200];
    let mut tk = [9.0f32, 9.0, 9.0, 9.0];
    let mut ta = [0.9f32, 0.2, 1.0, 0.5];
    let mut tt = [blend_tie_of(9, 19), blend_tie_of(1, 11), blend_tie_of(0, 10), blend_tie_of(1, 12)];
    sort_blended_bulk(
        &mut ti, &mut tk, &mut ta, Some(&mut tt),
        &mut sc, &mut si, &mut sk, &mut sa, Some(&mut st),
    );
    assert_eq!(ti, [512, 103, 200, 42]);
    assert_eq!(ta, [1.0, 0.2, 0.5, 0.9]);

    // Large (40) with tie + NaN/Inf/-0.0 safety.
    let mut bt = [0u32; 40];
    for a in 0..40 {
        bi[a] = 200 + a as i32;
        bk[a] = if a == 7 { f32::NAN } else if a == 13 { f32::INFINITY } else if a == 29 { -0.0 } else { (a % 4) as f32 };
        ba[a] = a as f32 * 0.01;
        bt[a] = blend_tie_of(9 - (a as i32 / 4), 100 - a as i32);
    }
    sort_blended_bulk(
        &mut bi, &mut bk, &mut ba, Some(&mut bt),
        &mut sc, &mut si, &mut sk, &mut sa, Some(&mut st),
    );
    assert_eq!(bi[0], 213); // +Inf first
    assert!(bk[39].is_nan()); // NaN sinks deterministically to end
    for r in 1..39 {
        let da = float_to_desc_key(bk[r - 1]);
        let db = float_to_desc_key(bk[r]);
        assert!(da < db || (da == db && bt[r - 1] <= bt[r]));
    }
}

#[test]
fn sort_u64_radix_and_order_watch_radix_handle_large_and_corrupt_inputs() {
    let mut data = [0u64; 128];
    let mut work = [0u64; 128];
    for i in 0..128 {
        data[i] = blend_comp(
            blend_rank_of(i % 7 == 0, true, i % 11 == 0, (i as i32 * 13) % 100, i % 2 == 0, (127 - i) as i32),
            i as i32,
            i % 3 == 0,
        );
    }
    let mut expected = data;
    expected.sort();
    sort_u64_radix_check(&mut data, &mut work);
    assert_eq!(data, expected);

    // OrderWatch >= 384 entries (radix path) including out-of-range negative & huge part ids.
    let mut src = [StaticWatchPod::default(); 400];
    let mut dst = [StaticWatchPod::default(); 400];
    let mut wwork = [0u64; 400];
    for i in 0..400 {
        src[i] = StaticWatchPod {
            slot: i as i32,
            part: if i == 0 { -50 } else if i == 1 { MAX_PARTS + 99 } else { (400 - i) as i32 * 17 % 2048 },
            dissolve_lt1: (i & 1) as u8,
            can_cut: 1,
            _pad0: 0,
            _pad1: 0,
        };
    }
    order_watch_radix(&src, &mut dst, &mut wwork);
    assert_eq!(dst[0].slot, 0); // clamped negative -> 0
    assert_eq!(dst[399].slot, 1); // clamped MAX_PARTS + 99 -> MAX_PARTS - 1
    for i in 1..400 {
        let pa = dst[i - 1].part.clamp(0, MAX_PARTS - 1);
        let pb = dst[i].part.clamp(0, MAX_PARTS - 1);
        assert!(pa < pb || (pa == pb && dst[i - 1].slot < dst[i].slot));
    }
}

fn sort_u64_radix_check(data: &mut [u64], work: &mut [u64]) {
    sort_u64_keys(data, work);
}

#[test]
fn cut_census_boundaries_and_cull_relocation_work() {
    let base = BatchCutKeyPod {
        gob_key: 0, vao: 1, tex: 10, feat: 2, cls: CLASS_OPAQUE as i32, blend: 0,
        mode: 4, lit: 1, dis: 0, no_cull: 0, a2c: 0, decal: 0, _pad0: 0, _pad1: 0, _pad2: 0,
    };
    let d0 = classify_batch_cut(0, &base, &base, false);
    assert_eq!(d0.should_cut, 1);
    assert_eq!(d0.census_bucket, CUT_BUCKET_NONE);

    let same = classify_batch_cut(1, &base, &base, true);
    assert_eq!(same.should_cut, 0);

    let mut cull_only = base;
    cull_only.no_cull = 1;
    let dc = classify_batch_cut(1, &base, &cull_only, true);
    assert_eq!(dc.should_cut, 1);
    assert_eq!(dc.cull_only_cut, 1);
    assert_eq!(dc.census_bucket, CUT_BUCKET_OPAQUE_CUTOUT);
    assert_eq!(dc.reason_mask, 1 << CUT_TERM_CULL);

    let mut counts = [0i64; CUT_TERM_COUNT];
    apply_cut_census(&mut counts, dc.reason_mask);
    assert_eq!(counts[CUT_TERM_CULL], 1);

    // Boundaries with Opaque, Cutout, A2C tail, Decal, OIT-eligible, OIT-sitout, Water, Additive.
    let g_cls = [0, 0, 1, 1, 1, 2, 2, 2, 2, 3, 4];
    let g_a2c = [0, 0, 0, 1, 1, 0, 0, 0, 0, 0, 0];
    let g_decal = [0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0];
    let g_sits = [0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0];
    let b = compute_batch_boundaries(&g_cls, &g_a2c, &g_decal, &g_sits, true);
    assert_eq!(b.cutout_start, 2);
    assert_eq!(b.a2c_start, 3);
    assert_eq!(b.opaque_end, 5);
    assert_eq!(b.blend_end, 9);
    assert_eq!(b.water_end, 10);
    assert_eq!(b.oit_from, 6);
    assert_eq!(b.oit_to, 8);

    // Rebase CullSrcRec saturates instead of underflowing.
    let mut recs = [
        CullSrcRecPod { batch: 5, out_base: 10, ..Default::default() },
        CullSrcRecPod { batch: 1, out_base: 2, ..Default::default() },
    ];
    let d_count = [30, -9];
    let d_lvl = [0u8, 2u8];
    let tris = rebase_cull_src_and_tris(&mut recs, &d_count, &d_lvl, 3, 5);
    assert_eq!(recs[0].batch, 2);
    assert_eq!(recs[0].out_base, 5);
    assert_eq!(recs[1].batch, 0);
    assert_eq!(recs[1].out_base, 0);
    assert_eq!(tris.lod0, 10);
    assert_eq!(tris.lod2, 0);
}

#[test]
fn draw_record_write_per_frame_and_nan_no_churn() {
    assert_eq!(encode_feat_w(false, false), 0.0);
    assert_eq!(encode_feat_w(false, true), 2.0);
    assert_eq!(encode_feat_w(true, false), -1.0);
    assert_eq!(encode_feat_w(true, true), -3.0);

    let mut rec = DrawRecordPod::default();
    let mut m1 = [0.0f32; 16];
    m1[0] = 1.0; m1[5] = 1.0; m1[10] = 1.0; m1[15] = 1.0;
    m1[12] = 1.0; m1[13] = 2.0; m1[14] = 3.0;
    let mut f = RecordFrameStatePod {
        has_model: 1,
        model: m1,
        dissolve: 1.0,
        alpha: 0.5,
        lit: 1,
        amb_r: 0.1, amb_g: 0.2, amb_b: 0.3,
        dif_r: 0.4, dif_g: 0.5, dif_b: 0.6,
        emi_r: 0.7, emi_g: 0.8, emi_b: 0.9,
        slots: 3.0, feat_x: 5.0, feat_y: 6.0,
        _pad0: 0, _pad1: 0,
    };
    assert!(write_per_frame(&mut rec, &f, true, true));
    assert!(!write_per_frame(&mut rec, &f, true, false));

    // Move model -> prev lags by 1 frame, next build catches up, then quiet.
    let was = f.model;
    f.model[12] = 9.0;
    assert!(write_per_frame(&mut rec, &f, true, false));
    assert_eq!(rec.prev, was);
    assert_eq!(rec.model, f.model);
    assert!(write_per_frame(&mut rec, &f, true, false));
    assert_eq!(rec.prev, f.model);
    assert!(!write_per_frame(&mut rec, &f, true, false));

    // NaN field writes once and does NOT churn dirty every subsequent frame.
    f.alpha = f32::NAN;
    assert!(write_per_frame(&mut rec, &f, true, false));
    assert!(!write_per_frame(&mut rec, &f, true, false));
}

#[test]
fn param_row_bit_packing_and_parse_edge_cases() {
    let mut row = ParamRowPod::default();
    param_row_set(&mut row, PARAM_CX_ORM, 1.0);
    param_row_set(&mut row, PARAM_CX_FOOTPRINTS, 3.0);
    assert!(param_ext2_get_orm(row.ext2[1]));
    assert_eq!(param_ext2_get_footprints(row.ext2[1]), FOOTPRINT_SAND);
    param_row_set(&mut row, PARAM_CX_ORM, 0.0);
    assert!(!param_ext2_get_orm(row.ext2[1]));
    assert_eq!(param_ext2_get_footprints(row.ext2[1]), FOOTPRINT_SAND);

    // Overflow & NaN footprint values never wrap to Off for huge positive inputs.
    assert_eq!(param_parse_footprint_value(f32::INFINITY), FOOTPRINT_MUD);
    assert_eq!(param_parse_footprint_value(1e20), FOOTPRINT_MUD);
    assert_eq!(param_parse_footprint_value(f32::NEG_INFINITY), FOOTPRINT_OFF);
    assert_eq!(param_parse_footprint_value(f32::NAN), FOOTPRINT_OFF);

    // Corrupt Ext2.Y (NaN / invalid mode 7) sanitizes cleanly.
    assert!(!param_ext2_get_orm(f32::NAN));
    assert_eq!(param_ext2_get_footprints(14.0), FOOTPRINT_AUTO); // bits 1..3 = 7 -> Auto(0)
}

#[test]
fn pass_block_uniforms_upload_plan_and_record_uploads() {
    let fog = pack_fog(true, 1.0, 10.0, 50.0);
    assert_eq!(fog.x, 1.0);
    assert!((fog.w - 0.025).abs() < 1e-6);
    // NaN/Inf fog inputs stay finite.
    let bad_fog = pack_fog(true, 1.0, f32::INFINITY, f32::INFINITY);
    assert_eq!(bad_fog.w, 0.0);
    let col = linearize_fog_color(
        Vec3Pod { x: f32::NAN, y: 0.5, z: -1.0 },
        true,
        Vec3Pod { x: 1.0, y: 1.0, z: 1.0 },
        Vec3Pod::default(),
        SRGB_GAMMA,
    );
    assert_eq!(col.x, 0.0);
    assert!(col.y > 0.2 && col.y < 0.25);
    assert_eq!(col.z, 0.0);

    let bc_default = vanilla_border_color(false, Vec3Pod::default(), SRGB_GAMMA);
    assert_eq!(bc_default, Vec3Pod { x: 1.0, y: 1.0, z: 1.0 });
    let bc_nan = vanilla_border_color(true, Vec3Pod { x: f32::NAN, y: 1.0, z: 0.0 }, SRGB_GAMMA);
    assert_eq!(bc_nan.x, 0.0);
    assert!((bc_nan.y - 0.5).abs() < 1e-5);

    // FillPassBlock clamps out-of-range counts and guards div-by-zero.
    let mut blk = [0u8; PASS_BYTES];
    let inp = PassBlockFillIn {
        has_area_ambient: 0,
        default_ambient: DEFAULT_AMBIENT,
        has_area_diffuse: 1,
        area_diffuse: [1.0, 0.5, 0.25],
        sun_scale: 1.0,
        area_diffuse_dir: [0.0, 1.0, 0.0],
        capturing: 1,
        cascades_fresh: 1,
        cascade_count: 99, // clamped to 4 / slice len
        cubes_fresh: 1,
        cube_count: 999, // clamped to 64 / slice len
        cube_face_size: 0.0, // div-by-zero guarded
        lod_scale: 0.0,
        srgb_gamma: SRGB_GAMMA,
        ..Default::default()
    };
    let sun_vp = [1.0f32; 32]; // 2 cascades available
    let sun_texel = [0.5f32; 4];
    let sun_range = [0.0f32, 10.0, 10.0, 10.0];
    let sun_dyn = [1.0f32; 4];
    let sun_radius = [20.0f32; 4];
    let cube_lights = [1.0f32; 8]; // 2 cubes available
    let cube_dyn = [2.0f32; 4];
    let cube_fade = [0.5f32; 4];
    assert!(fill_pass_block_bytes(
        &mut blk, &inp, &sun_vp, &sun_texel, &sun_range, &sun_dyn, &sun_radius,
        &cube_lights, &cube_dyn, &cube_fade, &[],
    ));
    assert_eq!(blk[PB_SHADE_MAP..].iter().filter(|b| **b != 0).count(), 0, "no sky, no cloud shadow");
    let cascades = i32::from_ne_bytes(blk[PB_SUN_CASCADES..PB_SUN_CASCADES + 4].try_into().unwrap());
    assert_eq!(cascades, 2);
    let inv_face = f32::from_ne_bytes(blk[PB_LOCAL_PLANE + 4..PB_LOCAL_PLANE + 8].try_into().unwrap());
    assert_eq!(inv_face, 0.0);

    // UploadDraws high-water mark & dirty span coalescing.
    let p1 = plan_draw_upload(7, 32, 0, false, 2, 64);
    assert_eq!(p1.cap, 39);
    assert_eq!(p1.new_cap_gpu, 39);
    assert_eq!(p1.whole, 1);
    let p2 = plan_draw_upload(3, 32, p1.new_cap_gpu, false, 2, 64);
    assert_eq!(p2.new_cap_gpu, 39); // never shrinks
    assert_eq!(p2.whole, 0);

    let mut dirty = [10, 2, 1, 2, 11, 100, -5, 13];
    let mut spans = [DirtySpanPod::default(); 8];
    let n_spans = coalesce_dirty_spans(&mut dirty, 50, 1, &mut spans);
    assert_eq!(n_spans, 2);
    assert_eq!(spans[0], DirtySpanPod { start: 1, count: 2 });
    assert_eq!(spans[1], DirtySpanPod { start: 10, count: 4 }); // 10,11 + gap 1 -> 13 merged

    // RecordUploads SelfCheck parity + hardening.
    let mut ru = RecordUploadTrackerPod::default();
    ru.why = record_upload_claim(ru.why, RECORD_WHOLE_OWNERS);
    ru.why = record_upload_claim(ru.why, RECORD_WHOLE_HANDOVER);
    record_upload_note_whole(&mut ru, 1_048_576);
    assert_eq!(ru.wholes[RECORD_WHOLE_OWNERS as usize], 1);
    assert_eq!(ru.wholes[RECORD_WHOLE_HANDOVER as usize], 0);
    ru.pending = record_upload_note_marks(ru.pending, 4);
    ru.pending = record_upload_note_marks(ru.pending, -99); // negative ignored
    record_upload_note_delta(&mut ru, 7, 524_288);
    assert_eq!(ru.deltas, 1);
    assert_eq!(ru.delta_runs, 7);
    assert_eq!(ru.marks_max, 4);
    record_upload_note_whole(&mut ru, 1_048_576);
    assert_eq!(ru.wholes[RECORD_WHOLE_GREW as usize], 1);
    record_upload_reset_period(&mut ru);
    assert_eq!(ru.deltas, 0);
    assert_eq!(ru.marks_max, 0);

    // Issue classifiers.
    assert_eq!(ao_why(true, 10, 5, CLASS_BLENDED, true, true), AO_IN);
    assert_eq!(ao_why(false, 5, 5, CLASS_OPAQUE, false, false), AO_BLENDED);
    assert_eq!(ao_why(false, 2, 5, CLASS_CUTOUT, false, false), AO_CUTOUT);
    assert_eq!(ao_why(false, 2, 5, CLASS_OPAQUE, false, true), AO_KEYHOLE);
    assert_eq!(blend_gl(6), GL_ONE_MINUS_DST_ALPHA);
    assert_eq!(blend_gl(99), GL_SRC_ALPHA);
    assert_eq!(demote_static_step(1, 0, 1, i32::MAX - 10).until, STATIC_DENY_PERMANENT);
}

/// The shader's lookup of one cell (`CxShadeCell`, cx_sunshadow.glsl), off the packed block.
fn shade_cell(blk: &[u8], x: usize, y: usize) -> f32 {
    let i = y * SHADE_SIDE + x;
    let at = PB_SHADE + (i >> 1) * 4;
    let word = u32::from_ne_bytes(blk[at..at + 4].try_into().unwrap());
    (if i & 1 == 0 { word & 0xFFFF } else { word >> 16 }) as f32 / 65535.0
}

#[test]
fn a_cloud_shadow_grid_lands_where_the_shader_reads_it() {
    let mut texels = vec![1.0f32; SHADE_TEXELS];
    texels[3 * SHADE_SIDE + 5] = 0.25;
    texels[31 * SHADE_SIDE + 31] = -4.0;
    texels[0] = f32::NAN;
    texels[SHADE_SIDE * SHADE_SIDE..][..5].copy_from_slice(&[-96.0, 32.0, 0.0625, 1.5, -0.5]);
    let mut blk = vec![0u8; PASS_BYTES];
    fill_shade(&mut blk, &texels);
    assert!((shade_cell(&blk, 5, 3) - 0.25).abs() < 1e-4);
    assert_eq!((shade_cell(&blk, 4, 3), shade_cell(&blk, 6, 3)), (1.0, 1.0));
    assert_eq!((shade_cell(&blk, 31, 31), shade_cell(&blk, 0, 0)), (0.0, 1.0), "held to 0..1; a broken cell is lit");
    let f = |at: usize| f32::from_ne_bytes(blk[at..at + 4].try_into().unwrap());
    assert_eq!([f(PB_SHADE_MAP), f(PB_SHADE_MAP + 4), f(PB_SHADE_MAP + 8)], [-96.0, 32.0, 0.0625]);
    assert_eq!([f(PB_SHADE_SLOPE), f(PB_SHADE_SLOPE + 4)], [1.5, -0.5]);

    // no cell size, a broken place or a short read: the grid stays off
    for bad in [0.0, -1.0, f32::INFINITY] {
        texels[SHADE_SIDE * SHADE_SIDE + 2] = bad;
        let mut off = vec![0u8; PASS_BYTES];
        fill_shade(&mut off, &texels);
        assert!(off.iter().all(|b| *b == 0), "{bad}");
    }
    let mut off = vec![0u8; PASS_BYTES];
    fill_shade(&mut off, &texels[..100]);
    assert!(off.iter().all(|b| *b == 0));
}
