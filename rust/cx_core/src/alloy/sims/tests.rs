extern crate alloc;

use super::dangly::{mat4_identity, qxyzw_id, v3_finite, v3_len, v3_sub, v3_zero};
use super::*;
use alloc::vec;
use crate::math::sqrt_f32;
use crate::services::sound::{FLAG_INTERIOR, FLAG_NATURAL};

#[test]
fn dangly_grid_topology_and_substeps_bounds() {
    let non_swing = dangly_grid_plan(false, 99, 99);
    assert_eq!(non_swing, DanglyGridPlan { columns: 1, segments: 1, joint_count: 2, bone_count: 2 });

    let max_swing = dangly_grid_plan(true, 1000, 1000);
    assert_eq!(max_swing, DanglyGridPlan { columns: 4, segments: 6, joint_count: 28, bone_count: 25 });
    assert_eq!(max_swing.joint_count as usize, DANGLY_MAX_JOINTS);
    assert_eq!(max_swing.bone_count as usize, DANGLY_MAX_BONES);

    // Float overflow bug fix: huge width/length must clamp to max, never wrap negative to 1.
    let huge = dangly_grid_plan_f32(true, 1e15, 1e12);
    assert_eq!(huge.columns, 4);
    assert_eq!(huge.segments, 6);
    assert_eq!(dangly_grid_plan_f32(true, f32::NAN, 1.0).columns, 1);

    assert_eq!(dangly_substep_count(-5), 1);
    assert_eq!(dangly_substep_count(0), 1);
    assert_eq!(dangly_substep_count(7), 7);
    assert_eq!(dangly_substep_count(999), DANGLY_MAX_SUBSTEPS);

    assert_eq!(vanilla_step_count(-1), 0);
    assert_eq!(vanilla_step_count(3), 3);
    assert_eq!(vanilla_step_count(99), VANILLA_MAX_STEPS);

    let parents = [-1, 0, 1];
    assert!(dangly_validate_topology(3, 1, 2, true, &parents));
    assert!(!dangly_validate_topology(3, 2, 2, true, &parents)); // 2*3 = 6 > 3
    assert!(!dangly_validate_topology(3, 1, 2, true, &[-1, 5, 1])); // OOB parent

    let mut first = [0u32; 4];
    let tot = dangly_gather_prefix_sums(&[10, 200, 100, 5], &mut first, DANGLY_MAX_PAIRS as u32);
    assert_eq!(first, [0, 10, 210, 256]);
    assert_eq!(tot, 256);
}

#[test]
fn dangly_solvers_resist_nan_inf_zero_edges_and_extreme_dt() {
    // Air wind with Inf/NaN mean never returns NaN.
    let w_inf = dangly_air_at(Vec3F { x: 1.0, y: 2.0, z: 3.0 }, 1.0, Vec3F { x: f32::INFINITY, y: 0.0, z: 0.0 }, 1.0);
    assert_eq!(w_inf, v3_zero());
    let w_huge = dangly_air_sample_part(Vec3F { x: 1e7, y: -1e7, z: 0.0 }, 1e6, Vec3F { x: 3.5, y: 0.0, z: 0.0 }, 1.0);
    let at_p = dangly_air_at_part(&w_huge, Vec3F { x: 0.5, y: 0.5, z: 0.5 });
    assert!(v3_finite(at_p));

    // Body AddBox with degenerate/Inf box.
    let id = mat4_identity();
    let ok_box = dangly_body_add_box(Vec3F { x: -0.1, y: -0.1, z: -0.3 }, Vec3F { x: 0.1, y: 0.1, z: 0.3 }, &id, 0);
    assert_eq!(ok_box.accepted, 1);
    assert!((ok_box.radius - 0.1).abs() < 1e-6);
    let full_box = dangly_body_add_box(Vec3F { x: -0.1, y: -0.1, z: -0.3 }, Vec3F { x: 0.1, y: 0.1, z: 0.3 }, &id, DANGLY_MAX_CAPSULES);
    assert_eq!(full_box.accepted, 0);
    assert_eq!(full_box.dropped, 1);
    let nan_box = dangly_body_add_box(Vec3F { x: f32::NAN, y: 0.0, z: 0.0 }, Vec3F { x: 1.0, y: 1.0, z: 1.0 }, &id, 0);
    assert_eq!(nan_box.accepted, 0);

    // Zero-length segment in Within / Arc / Closest.
    assert_eq!(dangly_arc_xyzw(v3_zero(), Vec3F { x: 1.0, y: 0.0, z: 0.0 }), qxyzw_id());
    assert_eq!(dangly_within_cone(v3_zero(), Vec3F { x: 0.0, y: 0.0, z: -1.0 }, 0.5), v3_zero());
    let cl = dangly_body_closest(Vec3F { x: 1.0, y: 2.0, z: 3.0 }, Vec3F { x: 1.0, y: 2.0, z: 3.0 }, Vec3F { x: 5.0, y: 6.0, z: 7.0 });
    assert_eq!(cl, Vec3F { x: 1.0, y: 2.0, z: 3.0 });

    // DanglyJoints step with tiny strand knob (no Inf) and NaN wind/dt.
    let mut p = DanglyStepParams {
        part_world: mat4_identity(),
        mean: Vec3F { x: 3.5, y: 0.0, z: 0.0 },
        point: Vec3F { x: f32::NAN, y: 0.0, z: 0.0 },
        time: 1.0,
        field: 1.0,
        dt: 10.0,
        wind_gain: 1.0,
        tilt: 1.0,
        cage: 1.0,
        strand_knob: 1e-20,
        omega: 5.0,
        zeta: 0.1,
        air_gain: 1.0,
        cone: 1.2,
        rest_down: Vec3F { x: 0.0, y: 0.0, z: -1.0 },
        hang: Vec3F { x: 0.0, y: 0.0, z: -1.0 },
        class_id: DANGLY_CLASS_SWING,
        shear: 0,
        rig_strand: 1,
        worn: 1,
        columns: 1,
        segments: 2,
    };
    let rest = [
        Vec3F { x: 0.0, y: 0.0, z: 0.0 },
        Vec3F { x: 0.0, y: 0.0, z: -0.5 },
        Vec3F { x: 0.0, y: 0.0, z: -1.0 },
    ];
    let parent = [-1, 0, 1];
    let cap = [0.0, 0.3, 0.3];
    let diag = [Vec3F { x: 0.33, y: 0.33, z: 0.33 }; 3];
    let off = [v3_zero(); 3];
    let bjoint = [-1, 1, 2];
    let mut hdr = DanglyStateHeader { prev_scale: 1.0, ..Default::default() };
    let mut sx = [v3_zero(); 3];
    let mut sv = [v3_zero(); 3];
    let mut pub_x = [v3_zero(); 3];
    let mut targ = [v3_zero(); 3];
    let mut bones = [mat4_identity(); 3];

    // First call seeds.
    assert!(dangly_joints_step(
        &p, &rest, &parent, &cap, &diag, &off, &bjoint,
        &mut hdr, &mut sx, &mut sv, &mut pub_x, &mut targ,
        &[], &[], &[], &[], 0, &[], &[], &[], &[], 0,
        &[], &[], &[], 0, None, &mut bones,
    ));
    // Second call integrates with huge dt (clamped) & tiny strand_knob & NaN point wind -> finite!
    p.dt = 100.0;
    let _ = dangly_joints_step(
        &p, &rest, &parent, &cap, &diag, &off, &bjoint,
        &mut hdr, &mut sx, &mut sv, &mut pub_x, &mut targ,
        &[], &[], &[], &[], 0, &[], &[], &[], &[], 0,
        &[], &[], &[], 0, None, &mut bones,
    );
    for v in &sx {
        assert!(v3_finite(*v));
    }
    for v in &sv {
        assert!(v3_finite(*v));
    }

    // VanillaDangly with huge dt (`f32::MAX`) does not poison acc with NaN.
    let v_rest = [Vec3F { x: 0.0, y: 0.0, z: 0.0 }, Vec3F { x: 0.0, y: 0.0, z: 1.0 }];
    let v_cons = [0.0f32, 112.0];
    let mut v_hdr = VanillaStateHeader::default();
    let mut v_cur = [v3_zero(); 2];
    let mut v_prev = [v3_zero(); 2];
    let mut v_vel = [v3_zero(); 2];
    let mut v_dst = [v3_zero(); 2];
    let moved = vanilla_dangly_run(
        &v_rest, &v_cons, 0.3, 1.0, 0.8,
        &mut v_hdr, &mut v_cur, &mut v_prev, &mut v_vel,
        v3_zero(), qxyzw_id(), Vec3F { x: 1.0, y: 0.0, z: 0.0 }, f32::MAX, &mut v_dst,
    );
    assert!(moved.is_finite());
    assert!(v_hdr.acc.is_finite());
    for d in &v_dst {
        assert!(v3_finite(*d));
    }
}

#[test]
fn air_places_parsing_precedence_and_epoch_transitions() {
    // Tile count overflow/negative guard
    assert_eq!(air_tile_count(-4, -4), 0);
    assert_eq!(air_tile_count(0, 10), 0);
    assert_eq!(air_tile_count(2000, 2000), 0);
    assert_eq!(air_tile_count(16, 12), 192);
    assert_eq!(air_tile_coords(25, 16), (9, 1));

    // Terrain tag matching with trailing '+' and mixed case
    assert!(air_terrain_matches(b"Trees+", b"trees"));
    assert!(air_terrain_matches(b"SWAMP", b"swamp"));
    assert!(!air_terrain_matches(b"Trees++", b"trees"));
    assert_eq!(air_classify_corner_tag(b"Forest+"), 1);
    assert_eq!(air_classify_corner_tag(b"LAVA"), 8);
    assert!(air_is_water_edge_tag(b"River+"));

    // Case-insensitive place token parsing (fixes C# case-sensitive Named() bug!)
    assert_eq!(air_parse_place_token(b"  Forest \n"), AIR_PLACE_FOREST);
    assert_eq!(air_parse_place_token(b"CRYPT"), AIR_PLACE_CRYPT);
    assert_eq!(air_parse_place_token(b"winter"), AIR_TOKEN_WINTER);
    assert_eq!(air_parse_place_token(b"auto"), AIR_TOKEN_AUTO);
    assert_eq!(air_parse_place_token(b"bogus"), AIR_TOKEN_UNKNOWN);

    // Stock tileset defaults & crypt tilesets
    assert_eq!(air_default_tileset_token(b"TCN01"), AIR_PLACE_CITY);
    assert_eq!(air_default_tileset_token(b"trs02"), AIR_TOKEN_WINTER);
    assert!(air_is_crypt_tileset(b"TDC01"));
    assert!(!air_is_crypt_tileset(b"tcn01"));

    // Precedence: held > table > featured; winter from trs02 + featured forest
    let sum = AirTileSummary {
        tile_count: 10,
        tree_tiles: 6,
        desert_tiles: 0,
        swamp_tiles: 0,
        has_lava: 0,
        has_water_corner: 1,
        has_water_edge: 0,
        has_snow: 0,
    };
    let look = air_resolve_look(0, false, false, AIR_TOKEN_AUTO, AIR_TOKEN_WINTER, &sum);
    assert_eq!(look, AirLookResult { place: AIR_PLACE_FOREST, winter: 1, water: 1, cave: 0 });
    let held_look = air_resolve_look(0, false, true, AIR_PLACE_DESERT, AIR_PLACE_CITY, &sum);
    assert_eq!(held_look.place, AIR_PLACE_DESERT);

    // Indoor cave vs artificial interior
    let cave_look = air_resolve_look(FLAG_INTERIOR | FLAG_NATURAL, false, false, AIR_TOKEN_AUTO, AIR_TOKEN_UNKNOWN, &AirTileSummary::default());
    assert_eq!(cave_look, AirLookResult { place: AIR_PLACE_CRYPT, winter: 0, water: 0, cave: 1 });
    let house_look = air_resolve_look(FLAG_INTERIOR, false, false, AIR_TOKEN_AUTO, AIR_TOKEN_UNKNOWN, &AirTileSummary::default());
    assert_eq!(house_look, AirLookResult { place: AIR_PLACE_NONE, winter: 0, water: 0, cave: 0 });

    // Epoch transitions
    let mut st = air_epoch_state_new();
    assert_eq!(st.epoch, 1);
    assert_eq!(st.has_loaded, 0);
    assert_eq!(air_epoch_enter(&mut st, 3, 64, 16), 2);
    assert_eq!(st.has_loaded, 1);
    assert_eq!(st.tile_count, 64);
    assert_eq!(air_epoch_reset(&mut st), 3);
    assert_eq!(st.has_loaded, 0);
    assert_eq!(st.tile_count, 0);
}

#[test]
fn ground_mist_bounds_overflow_and_flow_mass_conservation() {
    // CornerFor & Column with extreme/NaN values never overflow
    assert_eq!(mist_corner_for(0.0), -128);
    assert_eq!(mist_corner_for(f32::NAN), -128);
    assert_eq!(mist_column_f32(true, -128, -128, f32::NAN, 0.0), -1);
    assert_eq!(mist_column_f32(true, i32::MIN, 0, 1e9, 0.0), -1);
    assert_eq!(mist_column_f32(true, -128, -128, 0.5, 0.5), 128 * 256 + 128);

    // Visual triangle span overflow guard (fixes C# i32 wx1 - wx0 wraparound!)
    assert!(!mist_vis_tri_span_ok(-2_000_000_000, 2_000_000_000, 0, 10));
    assert!(mist_vis_tri_span_ok(-100, 100, -50, 50));

    // Air substep clamp on huge/NaN dt
    assert_eq!(mist_air_substeps_f32(f32::NAN, 5.0), 1);
    assert_eq!(mist_air_substeps_f32(1e12, 10.0), MIST_AIR_MAX_SUBSTEPS);
    assert_eq!(mist_area_level(true, f32::NAN), 0.0);

    // Stamp wraparound
    assert_eq!(mist_next_stamp(i32::MAX - 1), (1, true));
    assert_eq!(mist_next_stamp(5), (6, false));

    // Flow mass conservation on a 3x3 linked flat patch
    let mut depth = vec![0.0f32; MIST_CELLS];
    let mut floor = vec![f32::NAN; MIST_CELLS];
    let mut link = vec![0u8; MIST_CELLS];
    let mut next = vec![0.0f32; MIST_CELLS];
    for y in 10..=12 {
        for x in 10..=12 {
            let c = y * MIST_SIDE_USIZE + x;
            floor[c] = 0.0;
            let mut lk = 0u8;
            if x > 10 { lk |= MIST_LINK_NEG_X; }
            if x < 12 { lk |= MIST_LINK_POS_X; }
            if y > 10 { lk |= MIST_LINK_NEG_Y; }
            if y < 12 { lk |= MIST_LINK_POS_Y; }
            link[c] = lk;
        }
    }
    depth[11 * MIST_SIDE_USIZE + 11] = 1.0;
    let b = MistBox { x0: 10, x1: 12, y0: 10, y1: 12 };
    let out = mist_flow_step(&depth, &floor, &link, &mut next, b, b, true, 0.5);
    assert_eq!(out.sent, 1);
    let mass: f32 = next.iter().sum();
    assert!((mass - 1.0).abs() < 1e-6);
}

#[test]
fn behavior_and_anim_parity_and_edge_cases() {
    // Anim lower bound & key sampling
    let sorted = [10i64, 20, 20, 40];
    assert_eq!(anim_lower_bound_i64(&sorted, 5), 0);
    assert_eq!(anim_lower_bound_i64(&sorted, 20), 1);
    assert_eq!(anim_lower_bound_i64(&sorted, 41), 4);

    let times = [0.0f32, 1.0, 1.0, 2.0];
    assert_eq!(anim_key_sample(&times, 0.0), AnimKeyResult { idx: 0, alpha: 1.0 });
    assert_eq!(anim_key_sample(&times, 0.5), AnimKeyResult { idx: 1, alpha: 0.5 });
    assert_eq!(anim_key_sample(&times, 3.0), AnimKeyResult { idx: 4, alpha: 1.0 });
    assert_eq!(anim_key_sample(&[], 1.0), AnimKeyResult { idx: 0, alpha: 1.0 });

    // Morph frames: all 8 AnimMathCheck rows + negative/zero tf safety
    let rows = [
        (2, 8, 8, 2, 1, 2, 1),
        (7, 8, 8, 7, 0, 7, 0),
        (99, 8, 8, 7, 0, 7, 0),
        (-3, 8, 8, 0, 0, 0, 1),
        (-3, 0, 8, -3, 0, 0, 0),
        (2, 0, 8, 2, 0, 2, 1),
        (12, 4, 16, 3, 0, 3, 1),
        (99, 4, 2, 3, 0, 1, 0),
    ];
    for (f, vf, tf, p, lp, u, lu) in rows {
        let r = anim_morph_frames(f, vf, tf);
        assert_eq!((r.pos_frame, r.lerp_pos, r.uv_frame, r.lerp_uv), (p, lp, u, lu));
    }
    // Bug fix: tf == 0 never yields uv_frame == -1
    let zero_tf = anim_morph_frames(2, 4, 0);
    assert_eq!(zero_tf.uv_frame, 0);
    assert_eq!(zero_tf.lerp_uv, 0);

    // Parent chain cycle detection
    let tree = [-1, 0, 1, 2];
    let ok_walk = anim_walk_parent_chain(&tree, 3, 16);
    assert_eq!((ok_walk.hops, ok_walk.reached_root, ok_walk.cyclic_or_oob), (4, 1, 0));
    let cyclic = [1, 2, 0];
    let cyc_walk = anim_walk_parent_chain(&cyclic, 0, 16);
    assert_eq!((cyc_walk.hops, cyc_walk.reached_root, cyc_walk.cyclic_or_oob), (3, 0, 1));

    // BehaviorMath & BehaviorSolvers parity checks
    let q = behavior_yaw_pitch_roll(37.0, 21.0, 24.0);
    assert!((behavior_quat_yaw(q) - 37.0).abs() < 2e-4);
    assert!((behavior_quat_pitch(q) - 21.0).abs() < 2e-4);
    assert!((behavior_quat_roll(q) - 24.0).abs() < 2e-4);
    assert_eq!(behavior_clamp(5.0, 10.0, 0.0), 10.0);
    assert_eq!(behavior_round(0.5), 1);
    assert_eq!(behavior_round(-0.5), 0);
    assert_eq!(behavior_round(-1.5), -1);
    assert_eq!(behavior_round(f32::NAN), 0);
    assert!((behavior_zoom(8.0, 2.0, 1.0) - 4.0).abs() < 1e-5);
    assert!((behavior_lag(1.0, 2.0) - 0.75).abs() < 1e-5);
    assert_eq!(behavior_step(-1.0), 0.0);
    assert_eq!(behavior_step(1.1), 0.1);
    assert_eq!(behavior_gui_scaled(Vec3F { x: 10.0, y: 20.0, z: 3.0 }, 0.0), Vec3F { x: 10.0, y: 20.0, z: 3.0 });
    assert_eq!(behavior_viewport_span(0.0, 6.4), 640);
    assert_eq!(behavior_viewport_span(5.0, 1.0), 1);
    let nav = behavior_nav_basis(90.0);
    assert!((nav.forward.x + 1.0).abs() < 1e-5 && (nav.right.y - 1.0).abs() < 1e-5);
}

#[test]
fn dangly_joints_step_worn_strand_body_count_zero_not_caged_and_topology_acyclic() {
    // Topological acyclicity check: reject self-loop and forward-parent cycle.
    assert!(dangly_validate_topology(3, 1, 2, true, &[-1, 0, 1]));
    assert!(!dangly_validate_topology(2, 1, 1, false, &[0, 0])); // self-loop on 0
    assert!(!dangly_validate_topology(3, 1, 2, true, &[-1, 1, 1])); // self-loop on 1
    assert!(!dangly_validate_topology(3, 1, 2, true, &[-1, 2, 1])); // forward parent / cycle

    // Worn strand with body_count == 0 must NOT be caged when rig_strand == 1 and strand_knob > 0,
    // while rig_strand == 0, strand_knob == 0.0, or strand_knob == NaN MUST be caged.
    let run_case = |rig_strand: u8, strand_knob: f32| -> f32 {
        let mut p = DanglyStepParams {
            part_world: mat4_identity(),
            mean: Vec3F { x: 18.0, y: 0.0, z: 0.0 },
            point: Vec3F::default(),
            time: 0.0,
            field: 1.0,
            dt: 0.05,
            wind_gain: 1.0,
            tilt: 1.0,
            cage: 1.0,
            strand_knob,
            omega: 4.0,
            zeta: 0.1,
            air_gain: 1.0,
            cone: 1.35,
            rest_down: Vec3F { x: 0.0, y: 0.0, z: -1.0 },
            hang: Vec3F { x: 0.0, y: 0.0, z: -1.0 },
            class_id: DANGLY_CLASS_SWING,
            shear: 0,
            rig_strand,
            worn: 1,
            columns: 1,
            segments: 1,
        };
        let rest = [Vec3F { x: 0.0, y: 0.0, z: 0.0 }, Vec3F { x: 0.0, y: 0.0, z: -1.0 }];
        let parent = [-1, 0];
        let cap = [0.0, 0.05]; // tight cage of 0.05m
        let diag = [Vec3F { x: 0.5, y: 0.5, z: 0.5 }; 2];
        let off = [v3_zero(); 2];
        let bjoint = [-1, 1];
        let mut hdr = DanglyStateHeader { prev_scale: 1.0, ..Default::default() };
        let mut sx = [v3_zero(); 2];
        let mut sv = [v3_zero(); 2];
        let mut pub_x = [v3_zero(); 2];
        let mut targ = [v3_zero(); 2];
        let mut bones = [mat4_identity(); 2];
        assert!(dangly_joints_step(
            &p, &rest, &parent, &cap, &diag, &off, &bjoint,
            &mut hdr, &mut sx, &mut sv, &mut pub_x, &mut targ,
            &[], &[], &[], &[], 0, &[], &[], &[], &[], 0,
            &[], &[], &[], 0, None, &mut bones,
        ));
        for step in 1..=20 {
            p.time = step as f32 * 0.05;
            let _ = dangly_joints_step(
                &p, &rest, &parent, &cap, &diag, &off, &bjoint,
                &mut hdr, &mut sx, &mut sv, &mut pub_x, &mut targ,
                &[], &[], &[], &[], 0, &[], &[], &[], &[], 0,
                &[], &[], &[], 0, None, &mut bones,
            );
        }
        v3_len(v3_sub(sx[1], rest[1]))
    };

    let free_excursion = run_case(1, 1.0);
    let non_strand = run_case(0, 1.0);
    let zero_knob = run_case(1, 0.0);
    let nan_knob = run_case(1, f32::NAN);

    assert!(free_excursion > 0.15, "worn strand with body_count=0 must swing past 0.05 cage, got {free_excursion}");
    assert!(non_strand <= 0.055, "rig_strand=0 must stay caged, got {non_strand}");
    assert!(zero_knob <= 0.055, "strand_knob=0 must stay caged, got {zero_knob}");
    assert!(nan_knob <= 0.055, "strand_knob=NaN must stay caged, got {nan_knob}");
}

#[test]
fn vanilla_dangly_run_nan_inf_teleport_blown_and_exact_max_steps() {
    let rest = [Vec3F { x: 0.0, y: 0.0, z: 0.0 }, Vec3F { x: 0.0, y: 0.0, z: 1.0 }];
    let cons = [0.0f32, 100.0];
    let mut hdr = VanillaStateHeader::default();
    let mut cur = [v3_zero(); 2];
    let mut prev = [v3_zero(); 2];
    let mut vel = [v3_zero(); 2];
    let mut dst = [v3_zero(); 2];

    // Seed + normal step with NaN wind -> stays finite.
    let m0 = vanilla_dangly_run(
        &rest, &cons, 0.3, 1.0, 0.8,
        &mut hdr, &mut cur, &mut prev, &mut vel,
        v3_zero(), qxyzw_id(), Vec3F { x: f32::NAN, y: f32::INFINITY, z: 0.0 }, 0.02, &mut dst,
    );
    assert!(m0.is_finite());
    assert!(v3_finite(dst[1]));

    // Poison state with NaN cur/vel/dst, then step with exact VANILLA_MAX_STEPS * VANILLA_STEP_DT.
    cur[1] = Vec3F { x: f32::NAN, y: 0.0, z: 0.0 };
    vel[1] = Vec3F { x: f32::INFINITY, y: 0.0, z: 0.0 };
    dst[1] = Vec3F { x: f32::NAN, y: 0.0, z: 0.0 };
    hdr.acc = 0.0;
    let m1 = vanilla_dangly_run(
        &rest, &cons, 0.3, 1.0, 0.8,
        &mut hdr, &mut cur, &mut prev, &mut vel,
        Vec3F { x: 0.1, y: 0.0, z: 0.0 }, qxyzw_id(),
        Vec3F { x: 2.0, y: 0.0, z: 0.0 },
        (VANILLA_MAX_STEPS as f32) * VANILLA_STEP_DT,
        &mut dst,
    );
    assert!(m1.is_finite());
    assert!(v3_finite(cur[1]) && v3_finite(vel[1]) && v3_finite(dst[1]));
    assert!(hdr.acc < VANILLA_STEP_DT && hdr.acc >= 0.0);

    // NaN world_pos triggers teleport reset to rest & returns +Inf, keeping finite vel (stock parity)
    // while sanitizing any non-finite vel.
    let kept_vel = vel[1];
    vel[0] = Vec3F { x: f32::NAN, y: 0.0, z: 0.0 };
    let m2 = vanilla_dangly_run(
        &rest, &cons, 0.3, 1.0, 0.8,
        &mut hdr, &mut cur, &mut prev, &mut vel,
        Vec3F { x: f32::NAN, y: 0.0, z: 0.0 }, qxyzw_id(),
        v3_zero(), 0.05, &mut dst,
    );
    assert!(m2.is_infinite());
    assert_eq!(dst[1].z, rest[1].z);
    assert_eq!(vel[0].x, 0.0);
    assert_eq!(vel[1], kept_vel);
    assert!(v3_finite(hdr.prev_pos));

    // Blown displacement resets to rest and zeroes velocity.
    let m3 = vanilla_dangly_run(
        &rest, &cons, 1000.0, 1.0, 0.8,
        &mut hdr, &mut cur, &mut prev, &mut vel,
        v3_zero(), qxyzw_id(),
        Vec3F { x: 1e6, y: 0.0, z: 0.0 }, 0.05, &mut dst,
    );
    assert!(m3.is_finite());
    assert_eq!(cur[1].x, rest[1].x);
    assert_eq!(vel[1].x, 0.0);
}

#[test]
fn anim_key_sample_duplicate_timestamps_nan_and_slerp_antipodal() {
    // Duplicate timestamps must never produce NaN alpha.
    let dup = [0.0f32, 1.0, 1.0, 2.0];
    let r = anim_key_sample(&dup, 1.0);
    assert_eq!(r.idx, 1);
    assert!(r.alpha.is_finite());

    // Zero-span bracket directly hit (strictly greater than previous, equal to dup).
    let dup_zero = [0.0f32, 0.0, 1.0];
    let r0 = anim_key_sample(&dup_zero, 0.0);
    assert_eq!(r0, AnimKeyResult { idx: 0, alpha: 1.0 });

    // Out-of-order / descending timestamps (corrupted MDL) never divide by zero or produce NaN.
    let bad = [0.0f32, 2.0, 2.0, 2.0];
    let rb = anim_key_sample(&bad, 2.0);
    assert!(rb.alpha.is_finite());
    let rnan = anim_key_sample(&dup, f32::NAN);
    assert_eq!(rnan, AnimKeyResult { idx: 0, alpha: 1.0 });
    let rnan_arr = anim_key_sample(&[f32::NAN, 1.0], 0.5);
    assert_eq!(rnan_arr, AnimKeyResult { idx: 0, alpha: 1.0 });

    // Antipodal quaternion slerp takes shortest arc (negates a when dot < 0).
    let qa = QuatWxyz { w: 1.0, x: 0.0, y: 0.0, z: 0.0 };
    let qb = QuatWxyz { w: -1.0, x: 0.0, y: 0.0, z: 0.0 };
    let mid = anim_slerp(qa, qb, 0.5);
    let norm = sqrt_f32(mid.w * mid.w + mid.x * mid.x + mid.y * mid.y + mid.z * mid.z);
    assert!((norm - 1.0).abs() < 1e-5);
}

#[test]
fn mist_drift_carry_coast_nan_floor_and_edge_safety() {
    let mut depth = vec![0.0f32; MIST_CELLS];
    let mut floor = vec![f32::NAN; MIST_CELLS];
    let mut link = vec![0u8; MIST_CELLS];
    let mut next = vec![99.0f32; MIST_CELLS];
    let c0 = 5 * MIST_SIDE_USIZE + 5;
    let c1 = 5 * MIST_SIDE_USIZE + 6;
    floor[c0] = 0.0;
    floor[c1] = 0.0;
    link[c0] = MIST_LINK_POS_X;
    link[c1] = MIST_LINK_NEG_X;
    depth[c0] = f32::NAN; // poisoned cell must sanitize to 0
    depth[c1] = 1.0;

    let b = MistBox { x0: 4, x1: 6, y0: 5, y1: 5 };
    let _ = mist_drift_step(&depth, &floor, &link, &mut next, b, 0.2, 0.25, Vec2F { x: 1.0, y: 0.0 });
    // NaN floor cell at (4, 5) explicitly zeroed (not stale 99.0).
    assert_eq!(next[5 * MIST_SIDE_USIZE + 4], 0.0);
    // Poisoned depth[c0] never propagates NaN into next[c0] or next[c1].
    assert!(next[c0].is_finite() && next[c0] >= 0.0);
    assert!(next[c1].is_finite() && next[c1] >= 0.0);

    // Air carry and coast with NaN velocity sanitize cleanly.
    let mut vx = vec![0.0f32; MIST_CELLS];
    let mut vy = vec![0.0f32; MIST_CELLS];
    let gx = vec![0.0f32; MIST_CELLS];
    let gy = vec![0.0f32; MIST_CELLS];
    let mut lift = vec![0.2f32; MIST_CELLS];
    let mut dd = vec![0.0f32; MIST_CELLS];
    let mut dq = vec![0.0f32; MIST_CELLS];
    let mut nx = vec![0.0f32; MIST_CELLS];
    let mut ny = vec![0.0f32; MIST_CELLS];
    depth[c0] = 0.5;
    vx[c0] = f32::NAN;
    vx[c1] = 2.0;
    let _ = mist_air_carry_step(&floor, &link, &vx, &vy, &mut depth, &mut lift, &mut dd, &mut dq, b, 0.1);
    assert!(depth[c0].is_finite() && depth[c1].is_finite());
    let coast = mist_air_coast_step(&floor, &gx, &gy, &mut vx, &mut vy, &mut nx, &mut ny, b, 0.1);
    assert_eq!(vx[c0], 0.0);
    assert!(coast.air_top.is_finite());
}
