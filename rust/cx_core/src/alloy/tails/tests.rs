//! Unit tests for `cx_core::alloy::tails` (Phase 19 Slice 6).

extern crate alloc;

use alloc::vec;

use super::*;
use crate::math::abs_f32;

#[test]
fn cull_hlod_round_trip_and_invalid_modes() {
    assert_eq!(cull_encode_hlod(5, -3, CULL_HLOD_NONE), 0.0);
    assert_eq!(cull_encode_hlod(5, -3, 3), 0.0);
    assert_eq!(cull_encode_hlod(5, -3, 4), 0.0); // fixes C# mode & 3 == 0 wraparound
    let cases = [
        (0, 0, CULL_HLOD_MEMBER),
        (0, 0, CULL_HLOD_PROXY),
        (-128, 127, CULL_HLOD_MEMBER),
        (127, -128, CULL_HLOD_PROXY),
        (-5, 19, CULL_HLOD_MEMBER),
    ];
    for (cx, cy, m) in cases {
        let w = cull_encode_hlod(cx, cy, m);
        assert!(w.is_finite() && w >= 1.0 && w < 1.03125);
        let d = cull_decode_hlod(w);
        assert_eq!((d.cx, d.cy, d.mode), (cx, cy, m));
    }
    // Clamping out-of-range coordinates instead of wrapping
    let clamped = cull_decode_hlod(cull_encode_hlod(300, -500, CULL_HLOD_MEMBER));
    assert_eq!((clamped.cx, clamped.cy, clamped.mode), (127, -128, CULL_HLOD_MEMBER));
}

#[test]
fn cull_dispatch_and_buffers_overflow_free() {
    assert_eq!(cull_dispatch_groups(0, 64), 0);
    assert_eq!(cull_dispatch_groups(1, 64), 1);
    assert_eq!(cull_dispatch_groups(64, 64), 1);
    assert_eq!(cull_dispatch_groups(65, 64), 2);
    assert_eq!(cull_dispatch_groups(u32::MAX, 64), 67_108_864);
    let sz = cull_buffer_sizes(100, 10, 200);
    assert_eq!(sz.src_bytes, 4000);
    assert_eq!(sz.cmd_bytes, 2000);
    assert_eq!(sz.sph_bytes, 3200);
    assert_eq!(sz.box_bytes, 6400);
}

#[test]
fn caster_stage_copy_audit_and_idle() {
    assert!(caster_stage_batch_idle(0, 10, CASTER_STAGE_SET_DYNAMIC_BIT));
    assert!(!caster_stage_batch_idle(1, 10, CASTER_STAGE_SET_DYNAMIC_BIT));
    assert!(caster_stage_batch_idle(10, 10, CASTER_STAGE_SET_STATIC_BIT));
    assert!(!caster_stage_batch_idle(9, 10, CASTER_STAGE_SET_STATIC_BIT));
    assert!(!caster_stage_batch_idle(0, 10, 1));
    assert!(!caster_stage_use_dyn_src(i32::MAX, i32::MAX, i32::MAX)); // no signed overflow
    assert!(caster_stage_use_dyn_src(5, 10, 100));
    assert!(!caster_stage_use_dyn_src(6, 10, 100));

    let src = [
        CasterSrcRecPod { index_count: 30, set_flag: 1, ..Default::default() },
        CasterSrcRecPod { index_count: 20, set_flag: 0, ..Default::default() },
    ];
    let g_at = [0, 1, -1];
    let movers = [0, 2, -5, 999];
    let mut dst = [CasterSrcRecPod::default(); 2];
    let m = caster_stage_copy_dyn_src(&movers, &g_at, &src, &mut dst);
    assert_eq!(m, 1);
    let audit = caster_stage_audit_dyn_src(&src, 2, &dst, 1);
    assert_eq!(audit, CasterAuditOut { want: 1, dyn_count: 1, extra: 0 });

    let mut keys = [0i32; 16];
    assert!(caster_stage_tally_tex_mask(&mut keys, 42));
    assert!(!caster_stage_tally_tex_mask(&mut keys, 42));
}

#[test]
fn stage_resources_and_pool_bounds() {
    assert!(stage_res_fits(13));
    assert!(!stage_res_fits(14));
    assert!(stage_res_gap(i32::MIN, 0));
    assert!(stage_res_gap(7, i32::MIN)); // fixes i32::MIN - 1 underflow
    assert!(!stage_res_gap(7, 8));
    assert_eq!(stage_res_alloc_units(35, 2, 1, 64), Some(38));
    assert_eq!(stage_res_alloc_units(35, 30, 1, 64), None);
    assert!(stage_res_is_ident(b"cxHist"));
    assert!(!stage_res_is_ident(b"gl_FragColor"));
    assert_eq!(stage_res_parse_bounded_dec(b"128", 1, 4096), 128);
    assert_eq!(stage_res_parse_bounded_dec(b"9999999", 1, 4096), -1);
    assert_eq!(stage_res_parse_format(b"rgba16f").bpp, 8);
    assert_eq!(stage_res_dispatch_groups(129, 8), 17);

    // StagePool fixes >8-core OOB bug!
    assert_eq!(stage_pool_clamp_chunks(16, 32), STAGE_POOL_MAX_CHUNKS);
    assert_eq!(stage_pool_clamp_chunks(4, 1), 1);
    let r0 = stage_pool_chunk_range(1000, 0, 4);
    let r3 = stage_pool_chunk_range(1000, 3, 4);
    assert_eq!((r0.from, r0.to), (0, 250));
    assert_eq!((r3.from, r3.to), (750, 1000));
    assert_eq!(stage_ring_grow_cap(256, 300, 1024), 512);
    assert_eq!(stage_ring_grow_cap(256, i32::MAX, 1024), 1024);
}

#[test]
fn frame_graph_std140_spirv_and_slots() {
    let mut ids = [0u8; FRAME_GRAPH_PASS_COUNT];
    let mut br = [0u8; FRAME_GRAPH_PASS_COUNT];
    for i in 0..FRAME_GRAPH_PASS_COUNT {
        ids[i] = i as u8;
        br[i] = if i < 4 { 0 } else { 1 };
    }
    let fg = frame_graph_validate(&ids, &br, FRAME_GRAPH_PASS_COUNT, 2, 23, 24);
    assert_eq!(fg.ok, 1);
    assert_eq!(fg.phases, 2);
    assert!(frame_graph_validate_lifetimes(25, &[0, 4, 10], &[3, 15, 24]));
    assert!(!frame_graph_validate_lifetimes(25, &[5], &[4]));
    assert!(frame_graph_intervals_disjoint(0, 3, 4, 10));
    assert!(!frame_graph_intervals_disjoint(0, 4, 4, 10));

    assert_eq!(std140_align_up(1, 16), Some(16));
    assert_eq!(std140_align_up(16, 16), Some(16));
    assert_eq!(std140_block_bytes(20), 32);
    let body = b"layout(std140,binding=2)uniformCxCull{mat4uVP;vec4uCullEye;vec4uEye;floatuArr[3];";
    // Must NOT match uCullEye when asking for uEye!
    let eye = std140_member_offset(body, b"uEye", false);
    assert_eq!((eye.offset, eye.size), (80, 16));
    let arr = std140_member_offset(body, b"uArr", false);
    assert_eq!((arr.offset, arr.size), (96, 48));
    // Malformed array bracket returns -2 instead of panicking
    let bad = std140_member_offset(b"{floatuA[12;", b"uA", false);
    assert_eq!(bad.offset, -2);

    // SPIR-V fixture validation
    let words: &[u32] = &[
        SPIRV_MAGIC, (1 << 16) | (3 << 8), 0, 5, 0,
        (2 << 16) | 17, 1,
        (3 << 16) | 14, 0, 1,
        (5 << 16) | 15, 5, 1, 0x6E69_616D, 0,
        (6 << 16) | 16, 1, 17, 1, 1, 1,
        (2 << 16) | 19, 2,
        (3 << 16) | 33, 3, 2,
        (5 << 16) | 54, 2, 1, 0, 3,
    ];
    let mut bytes = vec![0u8; words.len() * 4];
    for (idx, w) in words.iter().enumerate() {
        bytes[idx * 4..idx * 4 + 4].copy_from_slice(&w.to_le_bytes());
    }
    assert_eq!(spirv_validate_module(&bytes, 5).valid, 1);
    assert_eq!(spirv_validate_module(&bytes, 4).valid, 0);

    assert!(tex_slots_check_contract());
    assert_eq!(tex_slots_find_collision(&[0, 1, 2, 1], &[10, 20, 30, 20]), -1);
    assert_eq!(tex_slots_find_collision(&[0, 1, 2, 1], &[10, 20, 30, 99]), 3);
}

#[test]
fn shadow_sky_and_world_depth_math() {
    assert_eq!(shadow_cascade_radius(3, 4, 120.0), 120.0);
    assert_eq!(shadow_cascade_radius(0, 4, 120.0), 15.0);
    // Fixes C# shift >= 31 wraparound / negative radius
    assert!(shadow_cascade_radius(0, 40, 120.0) > 0.0);
    assert!(abs_f32(shadow_sun_penumbra_scale(0.53, 2048) * (20.0 / 120.0) - 1.57872) < 1e-3);
    assert_eq!(shadow_sun_penumbra_scale(f32::NAN, 2048), 0.0);

    let fit = sky_fit(320.0, 320.0, 1024, 0.0);
    assert_eq!(fit.valid, 1);
    assert!(abs_f32(fit.radius - 160.0) < 1e-3);
    assert!(abs_f32(fit.z_at0 - 320.0) < 1e-2);
    assert!(abs_f32(fit.z_per_depth + 480.0) < 1e-2);
    let heights = [3.0f32; SKY_DIRS * SKY_STEPS];
    assert!(abs_f32(sky_openness(0.0, &heights, 8.0) - 0.1) < 1e-4);

    let mut gl = [0.0f32; 16];
    gl[0] = 1.0;
    gl[5] = 1.0;
    gl[10] = -2.0;
    gl[11] = -1.0;
    gl[14] = -3.0;
    let r = world_depth_fold(&gl);
    let u = world_depth_unfold(&r);
    assert_eq!((r[10], r[14]), (0.5, 1.5));
    assert_eq!((u[10], u[14]), (-2.0, -3.0));
    let dec = world_depth_decode(1.0, 3.0);
    assert!(abs_f32(dec.a - 1.5) < 1e-5 && abs_f32(dec.b - 0.5) < 1e-5);
    assert_eq!(world_depth_decode(1.0, 1.0), WorldDepthDecodeOut { a: 0.0, b: 0.0 });
}

#[test]
fn air_noise_and_db_tails_sanity() {
    let mut r = vec![0u8; AIR_NOISE_TEXELS];
    let mut g = vec![0u8; AIR_NOISE_TEXELS];
    let mut rg = vec![0u8; AIR_NOISE_RG_BYTES];
    assert!(air_noise_build_all(&mut r, &mut g, &mut rg));
    let s = air_noise_sample(&r, 0.25, 0.5, 0.75);
    assert!(s.is_finite() && s >= 0.0 && s <= 1.0);
    assert!(air_noise_sample(&r, f32::NAN, 0.0, 0.0).is_finite());

    assert_eq!(emitter_ch_of_type(CTL_EM_BIRTH_RATE), 2);
    assert_eq!(emitter_ch_of_type(9999), -1);
    assert_eq!(emitter_ch_slot_offset(10, 2, 16), 342);
    let blended = emitter_ch_blend([5.0, 0.0, 0.0, 0.0], [15.0, 0.0, 0.0, 0.0], 0.5, false, 192);
    assert!(abs_f32(blended[0] - 10.0) < 1e-5);
    let snapped = emitter_ch_blend([0.0; 4], [1.0, 0.0, 0.0, 0.0], 0.01, true, CTL_EM_BIRTH_RATE);
    assert_eq!(snapped[0], 1.0);

    let mut cov = vec![0u8; 8 * 4];
    cov[0] = 255;
    let mut rgba = vec![0u8; 4 * 4 * 4];
    assert!(text_bake_crop_enhance_rgba(&mut cov, 8, 4, 4, 1.0, 0.1, 0.35, &mut rgba));
    assert_eq!(rgba[3], 255);
}

/// No streak starts in the calm a blast makes, and the ones already flying there age out faster.
#[test]
fn no_wind_streak_is_born_where_an_impulse_holds_the_wind() {
    let floor = vec![0.0f32; AIR_GRID_CELLS];
    let params = AirDriftStepParams {
        dt: 0.1,
        wind_x: 2.0,
        speed: 2.0,
        dir_x: 1.0,
        due: 8.0,
        ox: -128,
        oy: -128,
        laid: 1,
        ..AirDriftStepParams::default()
    };
    let born = |calm_east: bool| {
        let n = AIR_MAX_DRIFT;
        let (mut pos, mut vel) = (vec![[0.0f32; 3]; n], vec![[0.0f32; 3]; n]);
        let (mut age, mut life, mut seed, mut live) =
            (vec![0.0f32; n], vec![0.0f32; n], vec![0.0f32; n], vec![0u8; n]);
        // the mask is asked again as each streak moves, so births are told by place, not by the calls made
        let mask = |xy: [f32; 2]| if calm_east && xy[0] > 0.0 { 0.0 } else { 1.0 };
        let mut p = params;
        for _ in 0..4 {
            let out = air_step_drift(&p, &floor, mask, &mut pos, &mut vel, &mut age, &mut life, &mut seed, &mut live);
            (p.due, p.next_slot, p.births) = (8.0, out.next_slot, out.births);
        }
        let east = (0..n).filter(|&i| live[i] != 0 && pos[i][0] > 1.5).count();
        (east, live.iter().filter(|&&l| l != 0).count())
    };
    let (east, all) = born(false);
    assert!(east > 0 && all > east, "streaks start on both sides of the feet: {east} of {all}");
    let (east, all) = born(true);
    assert_eq!(east, 0, "none starts in the calm");
    assert!(all > 0, "the open side still gets its streaks");
}
