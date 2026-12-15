//! Comprehensive unit & adversarial edge-case tests for `alloy::db::scene_db`.

use super::*;
use crate::math::{QUAT_ID_XYZW, q_from_axis_angle};

#[test]
fn piece_link_table_refuses_self_dead_owner_cycle_dup_and_survives_ring() {
    let mut t = PieceLinkTable::new(32);
    let a = dbid_make(1, 1);
    let b = dbid_make(2, 1);
    let c = dbid_make(3, 1);
    let other = dbid_make(4, 1);
    let dead = dbid_make(5, 1);

    assert!(t.set_live(1, a));
    assert!(t.set_live(2, b));
    assert!(t.set_live(3, c));
    assert!(t.set_live(4, other));

    assert_eq!(t.link(a, dead), PIECE_LINK_DEAD);
    assert_eq!(t.dead_refusals, 1);

    assert_eq!(t.link(a, a), PIECE_LINK_SELF);
    assert_eq!(t.self_refusals, 1);

    assert_eq!(t.link(a, b), PIECE_LINK_OK);
    assert_eq!(t.link(b, c), PIECE_LINK_OK);

    // 1-hop and 2-hop cycles refused.
    assert_eq!(t.link(b, a), PIECE_LINK_CYCLE);
    assert_eq!(t.link(c, a), PIECE_LINK_CYCLE);
    assert_eq!(t.cycle_refusals, 2);

    // Second owner refused.
    assert_eq!(t.link(other, b), PIECE_LINK_OWNER);
    assert_eq!(t.owner_refusals, 1);

    // Duplicate index on recycled tenant refused (prevents ringing the list).
    let b_v2 = dbid_make(2, 2);
    assert!(t.set_live(2, b_v2));
    assert_eq!(t.link(a, b_v2), PIECE_LINK_DUP_INDEX);
    assert_eq!(t.index_refusals, 1);

    // Restore b and test unlink + re-link.
    assert!(t.set_live(2, b));
    assert!(!t.unlink(a, other));
    assert_eq!(t.unlink_refusals, 1);
    assert!(t.unlink(a, b));
    assert_eq!(t.link(other, b), PIECE_LINK_OK);

    // Plant a 2-piece ring directly and verify walk_bounded terminates via Floyd detection.
    t.head[1] = b;
    t.next[2] = c;
    t.next[3] = b;
    let mut out = [0u32; 16];
    let res = t.walk_bounded(a, &mut out);
    assert_eq!(res.ringed, 1);
    assert!(res.count <= 4);
    assert_eq!(t.rings, 1);
}

#[test]
fn clamp_part_range_dblist_and_unique_name_edge_cases() {
    // Part range overflow & negative bounds.
    let r = clamp_part_range(i32::MAX, 10, SCENE_MAX_PARTS as i32);
    assert_eq!((r.bad, r.first, r.count), (1, 0, 0));
    let r2 = clamp_part_range(-5, 10, SCENE_MAX_PARTS as i32);
    assert_eq!((r2.bad, r2.first, r2.count), (1, 0, 0));
    let r3 = clamp_part_range(100, 50, 120);
    assert_eq!((r3.bad, r3.first, r3.count), (1, 100, 20));
    let r4 = clamp_part_range(10, 5, 120);
    assert_eq!((r4.bad, r4.first, r4.count), (0, 10, 5));

    // DbList negative/OOB guards.
    assert!(!db_list_remove_in_bounds(-1, 5));
    assert!(!db_list_remove_in_bounds(5, 5));
    assert!(db_list_remove_in_bounds(0, 5));
    let mv = db_list_move_plan(1, 4, 5);
    assert_eq!((mv.valid, mv.from, mv.to), (1, 1, 3));
    assert_eq!(db_list_move_plan(-1, 0, 5).valid, 0);

    // UniqueName 63-char infinite loop fix.
    assert_eq!(scene_unique_name_prefix_len(63, 1, 63), 62);
    assert_eq!(scene_unique_name_prefix_len(63, 3, 63), 60);
    assert_eq!(scene_unique_name_prefix_len(10, 2, 63), 10);
    assert_eq!(scene_unique_name_prefix_len(63, 63, 63), 0);

    // Feed pass mask never fans Visible/Anim, and omits Xform for statics.
    let all_dirty = DIRTY_XFORM | DIRTY_MATERIAL | DIRTY_VISIBLE | DIRTY_ANIM | DIRTY_TREE | DIRTY_TEXTURE | DIRTY_CREATED;
    let stat_mask = feed_object_pass_mask(all_dirty, true);
    assert_eq!(stat_mask & (DIRTY_VISIBLE | DIRTY_ANIM | DIRTY_XFORM), 0);
    let dyn_mask = feed_object_pass_mask(all_dirty, false);
    assert_ne!(dyn_mask & DIRTY_XFORM, 0);
    assert_eq!(dyn_mask & (DIRTY_VISIBLE | DIRTY_ANIM), 0);
}

#[test]
fn content_table_and_scene_light_atten_guards() {
    assert_eq!(content_span_of(0), 0);
    assert_eq!(content_span_of(1), 2);
    assert_eq!(content_span_of(128), 129);
    assert_eq!(content_span_of(129), 131);
    assert_eq!(content_span_of(1024), 1032);
    assert_eq!(content_span_of(-5), 0);

    let ok_addr = content_lane_addr(130, 131, 0, 2, 200);
    assert_eq!(ok_addr.valid, 1);
    assert_eq!((ok_addr.mask_entry, ok_addr.mask_word, ok_addr.lane_entry), (1, 0, 132));
    assert_eq!(ok_addr.mask_bit, 1u32 << 2);

    // OOB pool rejected cleanly.
    assert_eq!(content_lane_addr(130, 131, 0, 2, 100).valid, 0);
    assert_eq!(content_lane_addr(-1, 10, 0, 1, 100).valid, 0);

    // ContentRows.Fits matches exact type rules.
    assert!(content_param_fits(PARAM_KIND_FLOAT, false, 1));
    assert!(!content_param_fits(PARAM_KIND_FLOAT, false, 2));
    assert!(content_param_fits(PARAM_KIND_VEC4, false, 3));
    assert!(content_param_fits(PARAM_KIND_INT, true, 1));
    assert!(content_param_fits(PARAM_KIND_BOOL, true, 1));
    assert!(!content_param_fits(PARAM_KIND_VEC4, true, 4));
    assert!(!content_param_fits(PARAM_KIND_FLOAT, false, 0));

    // Snapshot layout & Short pressure.
    let lay = content_snapshot_layout(9000, 0);
    assert_eq!(lay.ok, 1);
    assert_eq!(lay.total_bytes, 16 + 9000 * 48 + 16);
    assert!(!content_short_pressure(15, 16, 0, 1000, 16));
    assert!(content_short_pressure(16, 16, 0, 1000, 16));
    assert!(!content_short_pressure(16, 16, 0, 1000, 0));

    // SceneFeed.LightingAt rejects negative range and NaN.
    assert_eq!(scene_light_atten(1.0, 0.0, 0.0, -5.0).admit, 0);
    assert_eq!(scene_light_atten(f32::NAN, 0.0, 0.0, 10.0).admit, 0);
    let a = scene_light_atten(3.0, 4.0, 0.0, 10.0);
    assert_eq!(a.admit, 1);
    assert!((a.atten - 0.5).abs() < 1e-5);
}

#[test]
fn part_tree_cycles_and_xform_nan_inf_safety() {
    // Cyclic parent array cannot hang part_tree_is_under or part_tree_subtree_enabled.
    let cyclic_parents = [1i32, 0];
    let all_on = [1u8, 1];
    let under = part_tree_is_under(&cyclic_parents, 0, 99, 0, 16);
    assert_eq!((under.under, under.deep), (0, 1));
    assert!(!part_tree_subtree_enabled(&cyclic_parents, &all_on, 0, 0, 16));

    // Normal chain succeeds.
    let chain = [-1i32, 0, 1];
    let en = [1u8, 1, 1];
    assert_eq!(part_tree_is_under(&chain, 2, 0, 0, 16).under, 1);
    assert!(part_tree_subtree_enabled(&chain, &en, 2, 0, 16));
    let en_off = [1u8, 0, 1];
    assert!(!part_tree_subtree_enabled(&chain, &en_off, 2, 0, 16));

    // Merge overflow guard.
    assert!(part_tree_merge_can_add(65_000, 534));
    assert!(!part_tree_merge_can_add(65_000, 535));
    assert!(!part_tree_merge_can_add(i32::MAX, 10));

    // Build TRS + RotOf roundtrip + Inf matrix safety.
    let q = q_from_axis_angle([0.0, 0.0, 1.0], core::f32::consts::FRAC_PI_2);
    let m = xform_build_trs(2.0, q, [3.0, 4.0, 5.0]);
    assert!((xform_scale_of(&m) - 2.0).abs() < 1e-5);
    let q_out = xform_rot_of(&m);
    assert!((q_out[2].abs() - q[2].abs()).abs() < 1e-5);
    assert!((q_out[3].abs() - q[3].abs()).abs() < 1e-5);

    let inf_m = Mat4F32 { m: [f32::INFINITY; 16] };
    assert_eq!(xform_rot_of(&inf_m), QUAT_ID_XYZW);
    assert_eq!(xform_transform_aabb([0.0; 3], [1.0; 3], &inf_m).valid, 0);

    // SnapPoseChanged treats NaN as changed rather than silently equal.
    assert!(xform_snap_pose_changed(
        [0.0; 3],
        QUAT_ID_XYZW,
        [f32::NAN, 0.0, 0.0],
        QUAT_ID_XYZW,
        1e-10,
        0.9999995
    ));
}

#[test]
fn hit_test_nan_rejection_and_exact_geometry() {
    // NaN rays must NEVER produce false hits in ClipSlab, BoxHit, BoxFace, SphereHit, PolyHit, GroundZero, TextQuad.
    assert_eq!(hit_clip_slab(f32::NAN, 1.0, 0.0, 1.0, 0.0, 1.0).hit, 0);
    assert!(!hit_box_hit([f32::NAN, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0; 3], [1.0; 3], HIT_EDGE_EPS));
    assert_eq!(hit_box_face([f32::NAN, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0; 3], [1.0; 3]).code, 0);
    assert!(!hit_sphere_hit([f32::NAN, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0; 3], 1.0));
    assert_eq!(
        hit_poly_hit_plane(
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
            0.0,
            [f32::NAN, 0.0, 1.0],
            [0.0, 0.0, -1.0],
            HIT_EDGE_EPS,
        )
        .hit,
        0
    );
    assert_eq!(hit_ground_zero([0.0, 0.0, f32::INFINITY], [0.0, 0.0, f32::NEG_INFINITY], true, true).hit, 0);
    assert_eq!(hit_text_quad_bounds(10.0, f32::NAN, 0.0).valid, 0);
    assert_eq!(hit_test_text_quad_local([f32::NAN, 0.0, 1.0], [0.0, 0.0, -1.0], 0.0, -1.0, 1.0, 0.0, HIT_EDGE_EPS).hit, 0);

    // Valid hits work identically to vanilla.
    assert!(hit_box_hit([-1.0, 0.5, 0.5], [2.0, 0.5, 0.5], [0.0; 3], [1.0; 3], HIT_EDGE_EPS));
    let bf = hit_box_face([-1.0, 0.5, 0.5], [2.0, 0.5, 0.5], [0.0; 3], [1.0; 3]);
    assert_eq!(bf.code, 1);
    assert_eq!((bf.tx, bf.nx), (0.0, -1.0));
    let ph = hit_poly_hit([0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [0.0, 2.0, 0.0], [0.5, 0.5, 1.0], [0.5, 0.5, -1.0], HIT_EDGE_EPS);
    assert_eq!(ph.hit, 1);
    assert!((ph.hz).abs() < 1e-5);
    let gz = hit_ground_zero([1.0, 2.0, 5.0], [1.0, 2.0, -5.0], true, true);
    assert_eq!(gz.hit, 1);
    assert!((gz.hx - 1.0).abs() < 1e-5 && (gz.hy - 2.0).abs() < 1e-5 && gz.hz == 0.0);

    // Huge finite Z values do not overflow in GroundZero.
    let gz_big = hit_ground_zero([0.0, 0.0, 1e38], [0.0, 0.0, -1e38], true, true);
    assert_eq!(gz_big.hit, 1);
    assert_eq!(gz_big.hz, 0.0);

    // Ignore bitset OOB safety.
    let bits = [1u64 << 5];
    assert!(hit_ignore_bit_test(&bits, 5));
    assert!(!hit_ignore_bit_test(&bits, 64));
    assert!(!hit_ignore_bit_test(&bits, -1));
}

#[test]
fn camera_keyhole_flicker_gui_hoist_and_snapshot_edge_cases() {
    // Camera extent sanitization & zero/NaN guiScale div-by-zero protection.
    assert_eq!(cam_sanitize_extent(f32::NAN), 1.0);
    assert_eq!(cam_sanitize_extent(0.0), 1.0);
    assert_eq!(cam_sanitize_extent(800.0), 800.0);
    let r_zero = cam_rect(false, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1920.0, 1080.0, 0.0);
    assert_eq!((r_zero.w, r_zero.h), (1920.0, 1080.0));
    let r_scaled = cam_rect(false, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1920.0, 1080.0, 2.0);
    assert_eq!((r_scaled.x, r_scaled.y, r_scaled.w, r_scaled.h), (480.0, 270.0, 960.0, 540.0));

    // Depth range classification.
    assert_eq!(cam_depth_class(false, b"sceneArea"), CAM_DEPTH_WORLD);
    assert_eq!(cam_depth_class(false, b"sceneGUI_Inventory"), CAM_DEPTH_GUI_BACK);
    assert_eq!(cam_depth_class(false, b"sceneGUI_MouseOverlay"), CAM_DEPTH_GUI_FRONT);
    assert_eq!(cam_depth_class(true, b"sceneArea"), CAM_DEPTH_GUI_BACK);

    // Ortho pick rejects up_scale == 0 safely.
    let bad_pick = cam_pick_segment_ortho(10, 10, 0.0, 0.0, 100.0, 100.0, 1.0, true, 0.0, 0.0, 0.0, [0.0; 3], 0.1, 100.0);
    assert_eq!(bad_pick.valid, 0);

    // Keyhole pitch oracle matches DbKeyhole.PitchSelfCheck.
    assert!(keyhole_pitch_deg([0.0, 0.0, 5.0], [0.0, 0.0, 0.0]).abs() < 0.01);
    assert!((keyhole_pitch_deg([5.0, 0.0, 0.0], [0.0, 0.0, 0.0]) - 90.0).abs() < 0.01);
    assert!((keyhole_pitch_deg([0.0, -3.0, 3.0], [0.0, 0.0, 0.0]) - 45.0).abs() < 0.01);
    assert_eq!(keyhole_pitch_deg([f32::NAN, 0.0, 0.0], [0.0; 3]), 0.0);

    // Flicker pulse: valid pulse, Inf rejection, overflow columns rejection, clamped wave.
    let p_ok = flicker_is_pulse(&[5.0, 6.0, 5.2, 6.0], 4, 1, false);
    assert_eq!((p_ok.is_pulse, p_ok.lo, p_ok.hi), (1, 5.0, 6.0));
    assert_eq!(flicker_is_pulse(&[5.0, f32::INFINITY, 5.2], 3, 1, false).is_pulse, 0);
    assert_eq!(flicker_is_pulse(&[5.0, 6.0, 5.2], 3, i32::MAX, true).is_pulse, 0);
    for k in 0..200 {
        let w = flicker_wave(k as f32 * 0.037, 1.3, 0.4);
        assert!(w >= 0.6 - 1e-4 && w <= 1.0 + 1e-4);
    }
    assert_eq!(flicker_wave(f32::NAN, 0.0, 0.5), 1.0);
    assert_eq!(flicker_wave(0.0, 0.0, 0.0), 1.0);

    // ReachFog rejects +Inf and NaN far planes.
    assert_eq!(snap_reach_far_accept(100.0, f32::INFINITY), 100.0);
    assert_eq!(snap_reach_far_accept(100.0, f32::NAN), 100.0);
    assert_eq!(snap_reach_far_accept(100.0, 250.0), 250.0);

    // GUI prefix ASCII case-insensitive.
    assert!(gui_prefix_eq_ascii_ci(b"sceneGUI_PNL_BUBBLE32_300\0", b"sceneGUI_PNL_BUBBLE"));
    assert!(gui_prefix_eq_ascii_ci(b"scenegui_pnl_bubble", b"sceneGUI_PNL_BUBBLE"));
    assert!(!gui_prefix_eq_ascii_ci(b"sceneGUI_PNL\0_BUBBLE", b"sceneGUI_PNL_BUBBLE"));
}
