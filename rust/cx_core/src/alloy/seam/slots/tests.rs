use super::*;

#[test]
fn object_slots_attach_scale_twin_lod_creature_hot_reload() {
    assert_eq!(object_attach_mode(0), 0);
    assert_eq!(object_attach_mode(4), 4);
    assert_eq!(object_attach_mode(5), ATTACH_MODE_NONE);
    assert_eq!(object_attach_mode(-1), ATTACH_MODE_NONE);

    // Overflow-free attachment & carry stack caps.
    let g0 = object_attach_grow_cap(0, 0);
    assert_eq!((g0.ok, g0.new_cap), (1, OBJECT_ATTACH_MAX));
    let g1 = object_attach_grow_cap(15, 0);
    assert_eq!((g1.ok, g1.new_cap), (1, OBJECT_ATTACH_MAX));
    let g_full = object_attach_grow_cap(16, 16);
    assert_eq!(g_full.ok, 0);
    let g_corrupt = object_attach_grow_cap(3, usize::MAX);
    assert_eq!((g_corrupt.ok, g_corrupt.new_cap), (1, OBJECT_ATTACH_MAX));

    let c0 = object_carry_next_cap(0, 0);
    assert_eq!((c0.ok, c0.new_cap), (1, 256));
    let c1 = object_carry_next_cap(256, 256);
    assert_eq!((c1.ok, c1.new_cap), (1, 512));
    let c_max = object_carry_next_cap(OBJECT_CARRY_MAX_CAP, OBJECT_CARRY_MAX_CAP);
    assert_eq!(c_max.ok, 0);

    assert!(object_gather_can_descend(16));
    assert!(!object_gather_can_descend(17));
    assert!(object_part_range_valid(0, 10, 10));
    assert!(!object_part_range_valid(i32::MAX, 10, usize::MAX));
    assert!(!object_part_range_valid(-1, 1, 10));

    // Scale channel NaN/Inf protection (fixes ObjectSlots.Xform.cs:251).
    let sc_ok = object_apply_scale_channel(1.0, 2.0, 3.0, 0, true);
    assert_eq!(sc_ok.ok, 1);
    assert_eq!((sc_ok.ch0, sc_ok.ch1, sc_ok.final_scale), (3.0, 2.0, 6.0));
    let sc_nan = object_apply_scale_channel(1.0, 1.0, f32::NAN, 0, true);
    assert_eq!(sc_nan.ok, 0);
    let sc_inf = object_apply_scale_channel(1e30, 1.0, 1e30, 1, true);
    assert_eq!(sc_inf.ok, 0);
    assert_eq!(object_apply_scale_channel(1.0, 1.0, 2.0, 2, true).ok, 0);
    assert_eq!(object_apply_scale_channel(1.0, 1.0, 2.0, 0, false).ok, 0);

    // Twin body part matching.
    let tw = object_try_twin_body_part(b"pmh0_footl001");
    assert_eq!((tw.matched, tw.side_idx, tw.rep_byte), (1, 9, b'r'));
    let tw_up = object_try_twin_body_part(b"PMH0_FOREARML012");
    assert_eq!((tw_up.matched, tw_up.side_idx, tw_up.rep_byte), (1, 12, b'R'));
    assert_eq!(object_try_twin_body_part(b"pmh0_footl").matched, 0);
    assert_eq!(object_try_twin_body_part(b"pmh0_footl0a1").matched, 0);
    assert_eq!(object_try_twin_body_part(b"_footl001").matched, 0);

    // .lod parser + NaN/Inf distance rejection (fixes ObjectFns.cs:234).
    let lod = object_parse_lod_tokens(b"mdl_hi 15.5 mdl_med 40.0 mdl_lo");
    assert_eq!(lod.fields, 5);
    assert_eq!(&b"mdl_hi 15.5 mdl_med 40.0 mdl_lo"[lod.m0_start..lod.m0_start + lod.m0_len], b"mdl_hi");
    assert_eq!(lod.d1, 15.5);
    assert_eq!(lod.d2, 40.0);
    let lod_nan = object_parse_lod_tokens(b"mdl_hi NaN mdl_med 40.0 mdl_lo");
    assert_eq!(lod_nan.fields, 1);
    assert_eq!(lod_nan.d1, LOD_NO_SWITCH);

    // CreaturePrefetch flags & variation selection.
    let fl = creature_decode_flags(0x20, false, false, false);
    assert_eq!((fl.want_base, fl.want_body, fl.want_head, fl.want_tail, fl.want_wing, fl.want_cloak), (0, 1, 1, 1, 1, 1));
    let fl_hide = creature_decode_flags(0x20, true, true, true);
    assert_eq!((fl_hide.want_head, fl_hide.want_tail, fl_hide.want_wing, fl_hide.want_cloak), (0, 0, 0, 1));

    assert_eq!(creature_select_part_variation(0, true, 5, 1), CreaturePartChoice { model_id: 5, emit: 1, _pad: 0 });
    assert_eq!(creature_select_part_variation(1, true, 2, 1), CreaturePartChoice { model_id: 1, emit: 1, _pad: 0 });
    assert_eq!(creature_select_part_variation(1, true, 0xff, 7), CreaturePartChoice { model_id: 7, emit: 1, _pad: 0 });
    assert_eq!(creature_select_part_variation(CREATURE_ROBE_PART, true, 2, 0).emit, 0);
    assert_eq!(creature_select_part_variation(CREATURE_ROBE_PART, true, 4, 0).model_id, 4);

    // ObjectTex classify + env clear.
    let rep = object_tex_classify_replace(0, 5, false, false, TEX_KIND_AUTO);
    assert_eq!((rep.valid, rep.is_plt, rep.use_mtr), (1, 0, 1));
    let rep_plt = object_tex_classify_replace(0, 5, true, false, TEX_KIND_AUTO);
    assert_eq!((rep_plt.valid, rep_plt.is_plt, rep_plt.use_mtr), (1, 1, 0));
    assert!(object_tex_is_clear_env(b""));
    assert!(object_tex_is_clear_env(b"NuLl"));
    assert!(!object_tex_is_clear_env(b"chrome"));

    // HotReload two-pass part match.
    let lods = [2u8, 1u8, 0u8];
    let consumed = [0u8, 1u8, 0u8];
    let matches = [1u8, 1u8, 1u8];
    let m_exact = hot_reload_match_part_snap(0, &lods, &consumed, &matches);
    assert_eq!((m_exact.matched, m_exact.snap_idx, m_exact.exact_lod), (1, 2, 1));
    let m_fallback = hot_reload_match_part_snap(1, &lods, &consumed, &matches);
    assert_eq!((m_fallback.matched, m_fallback.snap_idx, m_fallback.exact_lod), (1, 0, 0));
}

#[test]
fn scene_camera_slots_sky_alpha_and_view_volume_nan_guards() {
    assert!(scene_geom_fade_valid(1));
    assert!(scene_geom_fade_valid(2));
    assert!(scene_geom_fade_valid(4));
    assert!(!scene_geom_fade_valid(3));
    assert!(scene_geom_fade_enabled(1));
    assert!(!scene_geom_fade_enabled(4));

    // SkyAlpha state machine + NaN guard (fixes SceneSlots.cs:684).
    let s_same = scene_set_sky_alpha(1, 2, 0.3, 0.5, 1);
    assert_eq!(s_same.changed, 0);
    let s_nan = scene_set_sky_alpha(0, 1, 0.25, f32::NAN, 2);
    assert_eq!(s_nan.changed, 0);
    assert_eq!(s_nan.t, 0.25);
    let s_neg = scene_set_sky_alpha(0, 0, 0.5, -0.2, 2);
    assert_eq!((s_neg.changed, s_neg.completed, s_neg.desired, s_neg.t), (1, 0, 2, 0.0));
    let s_mid = scene_set_sky_alpha(0, 0, 0.0, 0.6, 2);
    assert_eq!((s_mid.changed, s_mid.completed, s_mid.desired, s_mid.t), (1, 0, 2, 0.6));
    let s_done = scene_set_sky_alpha(0, 2, 0.6, 1.0, 2);
    assert_eq!((s_done.changed, s_done.completed, s_done.cur, s_done.t), (1, 1, 2, 0.0));

    // Viewport & clip validation.
    assert_eq!(camera_validate_viewport(0.0, 0.0, 1920.0, 1080.0).valid, 1);
    assert_eq!(camera_validate_viewport(0.0, 0.0, -1.0, 100.0).valid, 0);
    assert_eq!(camera_validate_viewport(f32::NAN, 0.0, 100.0, 100.0).valid, 0);
    assert_eq!(camera_validate_clip(0.1, 100.0).valid, 1);
    assert_eq!(camera_validate_clip(0.0, 100.0).valid, 0);
    assert_eq!(camera_validate_clip(50.0, 50.0).valid, 0);

    // View volume pick: box frustum z in [1, 10], x in [-2, 2], y in [-2, 2] (inside-negative).
    let planes: [[f32; 4]; 6] = [
        [0.0, 0.0, -1.0, 1.0],   // near: -z + 1 <= 0  (z >= 1); normal = (0,0,-1) -> wait use +z forward
        [0.0, 0.0, 1.0, -10.0],  // far: z - 10 <= 0 (z <= 10)
        [-1.0, 0.0, 0.0, -2.0],  // left: -x - 2 <= 0 (x >= -2)
        [1.0, 0.0, 0.0, -2.0],   // right: x - 2 <= 0 (x <= 2)
        [0.0, -1.0, 0.0, -2.0],  // bottom: -y - 2 <= 0 (y >= -2)
        [0.0, 1.0, 0.0, -2.0],   // top: y - 2 <= 0 (y <= 2)
    ];
    // For near plane normal pointing along view axis: let's flip near normal to +Z? Wait: inside-negative
    // means n·P + d <= 0 inside, so near plane at z = -1..z = -10 has normal (0,0,1) for -z direction, or
    // in NWN near normal points into the scene when rel = hit - eye has positive dot. Use -Z box:
    let planes_nz: [[f32; 4]; 6] = [
        [0.0, 0.0, 1.0, 1.0],    // z <= -1, normal +Z -> test with eye at (0,0,-12) looking +Z
        [0.0, 0.0, -1.0, -10.0], // z >= -10
        [-1.0, 0.0, 0.0, -2.0],  // x >= -2
        [1.0, 0.0, 0.0, -2.0],   // x <= 2
        [0.0, -1.0, 0.0, -2.0],  // y >= -2
        [0.0, 1.0, 0.0, -2.0],   // y <= 2
    ];
    let hit = camera_hit_view_volume_nearest(
        [0.0, 0.0, -5.0],
        [4.0, 0.0, -5.0],
        [0.0, 0.0, -12.0],
        100.0,
        &planes_nz,
    );
    assert_eq!(hit.found, 1);
    assert!((hit.rel_x + 2.0).abs() < 1e-5); // i=2 plane (x=-2) ties depth=7.0 with i=3 (x=+2) and wins first
    assert!((hit.depth - 7.0).abs() < 1e-5);

    // Adversarial NaN/subnormal plane must NEVER set found=1 or return NaN (fixes CameraSlots.cs:602).
    let mut bad_planes = planes;
    bad_planes[2] = [f32::NAN, 0.0, 0.0, 0.0];
    let bad_hit = camera_hit_view_volume_nearest(
        [0.0, 0.0, 5.0],
        [1.0, 0.0, 5.0],
        [0.0, 0.0, 0.0],
        100.0,
        &bad_planes,
    );
    assert_eq!(bad_hit.found, 0);
    assert!(bad_hit.depth.is_finite());

    let nan_ray = camera_hit_view_volume_nearest(
        [f32::NAN, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [0.0, 0.0, 0.0],
        100.0,
        &planes_nz,
    );
    assert_eq!(nan_ray.found, 0);
}

#[test]
fn tex_string_slots_txi_mat_param_and_line_ring() {
    let p = tex_seam_parse_txi_attrs(b"clamp 1\nfilter 0\nmipmap 1");
    assert_eq!((p.ok, p.clamp, p.nearest, p.mipmap), (1, TXI_TRI_TRUE, TXI_TRI_TRUE, TXI_TRI_TRUE));

    let p2 = tex_seam_parse_txi_attrs(b"clamp 0\r\nfilter false\r\nmipmap FALSE");
    assert_eq!((p2.ok, p2.clamp, p2.nearest, p2.mipmap), (1, TXI_TRI_FALSE, TXI_TRI_TRUE, TXI_TRI_FALSE));

    let u = tex_seam_parse_txi_attrs(b"proceduretype cycle\nclamp 1");
    assert_eq!(u.ok, 0);
    assert_eq!(&b"proceduretype cycle\nclamp 1"[u.unknown_start..u.unknown_start + u.unknown_len], b"proceduretype");

    let empty = tex_seam_parse_txi_attrs(b"");
    assert_eq!((empty.ok, empty.clamp, empty.nearest, empty.mipmap), (1, TXI_TRI_UNSET, TXI_TRI_UNSET, TXI_TRI_UNSET));

    // Material param classifier + 16-byte resref compare.
    assert_eq!(tex_seam_classify_mat_param(b"CxRoughness", b"0.25").param_id, MAT_PARAM_CX_ROUGHNESS);
    assert_eq!(tex_seam_classify_mat_param(b"CxFootprints", b"3").param_id, MAT_PARAM_CX_FOOTPRINTS);
    for (k, w) in crate::alloy::db::kind::WORDS.iter().enumerate() {
        assert_eq!(tex_seam_classify_mat_param(w.name, b"1").param_id, MAT_PARAM_CX_SKIN + k as u8, "{k}");
    }
    assert_eq!(MAT_PARAM_CX_SKIN, crate::alloy::renderer_batches::types::PARAM_KIND_FIRST);
    assert_eq!(tex_seam_classify_mat_param(b"fRamboScale", b"12.0").is_content, 1);
    assert_eq!(tex_seam_classify_mat_param(b"CxRoughness", b"").is_reset, 1);
    assert!(tex_seam_same_material(b"0123456789abcdef_extra1", b"0123456789ABCDEF_extra2"));
    assert!(!tex_seam_same_material(b"mat_a", b"mat_b"));

    // StringSlots ring plan.
    let r0 = string_line_ring_plan(15, 0, 10);
    assert_eq!((r0.ok, r0.slot, r0.next, r0.alloc_cap), (1, 15, 0, 256));
    let r1 = string_line_ring_plan(0, 512, 300);
    assert_eq!((r1.ok, r1.slot, r1.next, r1.alloc_cap), (1, 0, 1, 512));
    let r2 = string_line_ring_plan(0, 256, 300);
    assert_eq!((r2.ok, r2.alloc_cap), (1, 301));
    assert_eq!(string_line_ring_plan(0, 0, STRING_LINE_MAX_CAP).ok, 0);
    assert_eq!(string_line_ring_plan(0, 0, usize::MAX).ok, 0);
}
