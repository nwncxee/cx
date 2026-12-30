use super::*;
use crate::alloy::sims::{DANGLY_CLASS_STATIC, DANGLY_CLASS_SWING, Mat4F, QuatXyzw, Vec3F, Vec4F};

fn id_mat() -> Mat4F {
    Mat4F {
        m: [
            1.0, 0.0, 0.0, 0.0,
            0.0, 1.0, 0.0, 0.0,
            0.0, 0.0, 1.0, 0.0,
            0.0, 0.0, 0.0, 1.0,
        ],
    }
}

fn id_quat() -> QuatXyzw {
    QuatXyzw { x: 0.0, y: 0.0, z: 0.0, w: 1.0 }
}

// ===========================================================================
// 1. Pose, Runs, LookAt & Behavior Tests
// ===========================================================================

#[test]
fn pose_runs_slots_gates_insert_current_and_settled() {
    assert_eq!(anim_slot_index(0, 0), 0);
    assert_eq!(anim_slot_index(5, 7), 47);
    assert_eq!(anim_next_pass(0), 1);
    assert_eq!(anim_next_pass(-1), 1);
    assert_eq!(anim_next_pass(i32::MAX), i32::MIN);

    // Gates: scene disabled blocks unless Forced; Animating must always be set.
    assert!(anim_gates_allow(true, true, OBJ_ANIM_ANIMATING));
    assert!(!anim_gates_allow(true, false, OBJ_ANIM_ANIMATING));
    assert!(anim_gates_allow(true, false, OBJ_ANIM_ANIMATING | OBJ_ANIM_FORCED));
    assert!(!anim_gates_allow(true, true, OBJ_ANIM_FORCED));
    assert!(anim_gates_allow(false, false, OBJ_ANIM_ANIMATING));

    // Current index skips AddIn and Queued runs.
    let flags = [RUN_FLAG_ADD_IN, RUN_FLAG_QUEUED, RUN_FLAG_FADE_OUT, 0];
    assert_eq!(anim_current_index(&flags, 4), 2);
    assert_eq!(anim_current_index(&flags, 2), -1);

    // Insert index matches PlayAnimationCore.
    assert_eq!(anim_insert_index(&flags, 4, RUN_FLAG_ADD_IN), 0);
    assert_eq!(anim_insert_index(&flags, 4, 0), 2);
    assert_eq!(anim_insert_index(&flags, 4, RUN_FLAG_QUEUED), 1);

    // Settled check.
    let has_anim = [1u8, 1, 1];
    let blend_full = [1u8, 0, 1];
    let f_settled = [0, RUN_FLAG_QUEUED, RUN_FLAG_LOOP];
    assert!(anim_is_settled(&f_settled, &has_anim, &blend_full, 3));
    let f_fading = [0, RUN_FLAG_FADE_OUT, 0];
    assert!(!anim_is_settled(&f_fading, &has_anim, &[1, 1, 1], 3));
    assert!(!anim_is_settled(&[0, 0, 0], &has_anim, &[1, 0, 1], 3));
}

#[test]
fn pose_controller_holds_inverse_dispatch_and_sampling() {
    // Overflow & invalid dimension guards.
    assert!(!anim_controller_holds(0, 3, false, 9, 3));
    assert!(!anim_controller_holds(2, 2, false, 100, 3));
    assert!(!anim_controller_holds(usize::MAX, 3, true, usize::MAX, 3));
    assert!(anim_controller_holds(2, 3, true, 18, 3));
    assert!(!anim_controller_holds(2, 3, true, 17, 3));

    // First-writer-wins inverse binding.
    let node_map = [2, 0, 2, -1, 99];
    let mut inv = [0i32; 4];
    anim_build_inverse_binding(&node_map, &mut inv);
    assert_eq!(inv, [1, -1, 0, -1]);

    // Kind-scoped controller dispatch (CX-120 colliding file IDs).
    assert_eq!(anim_control_dispatch(CTL_SELF_ILLUM, PART_KIND_MESH), CTL_DISPATCH_MESH_SELF_ILLUM);
    assert_eq!(anim_control_dispatch(CTL_SELF_ILLUM, PART_KIND_LIGHT), CTL_DISPATCH_LIGHT_UNCARRIED);
    assert_eq!(anim_control_dispatch(CTL_ALPHA, PART_KIND_MESH), CTL_DISPATCH_MESH_ALPHA);
    assert_eq!(anim_control_dispatch(CTL_ALPHA, PART_KIND_EMITTER), CTL_DISPATCH_CHANNEL);
    assert_eq!(anim_control_dispatch(CTL_LIGHT_RADIUS, PART_KIND_LIGHT), CTL_DISPATCH_LIGHT_RADIUS);
    assert_eq!(anim_control_dispatch(CTL_LIGHT_RADIUS, PART_KIND_EMITTER), CTL_DISPATCH_CHANNEL);

    // Sampling parity + NaN/zero-quat guards.
    let times = [0.0f32, 1.0, 2.0];
    let pos_vals = [0.0f32, 0.0, 0.0, 2.0, 0.0, 0.0, 4.0, 0.0, 0.0];
    assert_eq!(anim_sample_vec3(&times, &pos_vals, 3, false, 0.0), Vec3F { x: 0.0, y: 0.0, z: 0.0 });
    assert_eq!(anim_sample_vec3(&times, &pos_vals, 3, false, 0.5), Vec3F { x: 1.0, y: 0.0, z: 0.0 });
    assert_eq!(anim_sample_vec3(&times, &pos_vals, 3, false, 7.0), Vec3F { x: 4.0, y: 0.0, z: 0.0 });
    // A value written at both ends of an animation is that value all the way, to the bit.
    let (span, still) = ([0.0f32, 3.3], [0.7f32, 0.35, 0.1]);
    let twice = [still, still].concat();
    for step in 0..100 {
        let t = step as f32 * 0.033;
        assert_eq!(anim_sample_float(&span, &[14.2, 14.2], 1, false, t), 14.2);
        assert_eq!(anim_sample_vec3(&span, &twice, 3, false, t), Vec3F { x: still[0], y: still[1], z: still[2] });
    }
    // Degenerate zero quaternion key falls back to identity instead of NaN.
    let bad_q = [0.0f32; 8];
    let q = anim_sample_quat(&[0.0, 1.0], &bad_q, 4, false, 0.5);
    assert_eq!(q, id_quat());
    // NaN weight does not corrupt column.
    assert_eq!(anim_blend_scalar(2.5, 9.0, f32::NAN), 2.5);
    assert_eq!(anim_blend_scalar(2.5, 9.0, -0.5), 2.5);
    assert_eq!(anim_blend_scalar(2.5, 9.0, 1.5), 9.0);
}

#[test]
fn runs_ramp_fade_advance_rebind_and_lookat_nan_fixes() {
    // Ramp NaN/negative dt does not poison state or advance backward.
    let r_nan = anim_ramp_step(1.0, 2.0, 1.0, f32::NAN);
    assert_eq!(r_nan.value, 1.0);
    assert_eq!(r_nan.rate, 1.0);
    let r_neg = anim_ramp_step(1.0, 2.0, 1.0, -0.5);
    assert_eq!(r_neg.value, 1.0);
    let r_ok = anim_ramp_step(1.0, 2.0, 2.0, 0.25);
    assert!((r_ok.value - 1.5).abs() < 1e-6 && r_ok.changed == 1);

    // Visual scale NaN over/scale guard.
    let vs = anim_vis_scale_setup(1.0, f32::NAN, 0.5);
    assert_eq!(vs.value, 1.0);
    assert_eq!(vs.immediate, 1);

    // Clamp fade NaN & negative clip_len guard.
    assert_eq!(anim_clamp_fade(f32::NAN, 2.0), 0.0);
    assert_eq!(anim_clamp_fade(5.0, -1.0), 0.0);
    assert_eq!(anim_clamp_fade(0.5, 2.0), 0.5);
    assert_eq!(anim_play_init_time(1.0, 2.0, 0.0), -RUN_INIT_TIME_EPS);
    assert_eq!(anim_play_init_time(-1.0, 2.0, 0.0), 2.0 + RUN_INIT_TIME_EPS);

    // Rebind NaN & negative length guard.
    let rb = anim_rebind_time(f32::NAN, f32::INFINITY, 2.0, true);
    assert_eq!(rb, AnimRebindOut { time: 0.0, prev: 0.0 });
    let rb_wrap = anim_rebind_time(5.5, 5.0, 2.0, true);
    assert!((rb_wrap.time - 1.5).abs() < 1e-6);

    // Crossfade & StateReplay parity.
    let p1 = anim_advance_phase1(-1e-5, 1000.0, 0.0, 0, 0, 0.001, 2.0);
    assert_eq!(p1.wrap_event, 0);
    let wr = anim_weight_ramp(p1.weight, p1.blend, 0.5, 0.001, p1.done, 0);
    assert!((wr.weight - 0.002).abs() < 1e-6 && wr.crossfaded == 1);

    // Zero-length looping clip advance stays finite & bounded.
    let p_zero = anim_advance_phase1(0.0, 1.0, 1.0, RUN_FLAG_LOOP, 0, 0.016, 0.0);
    assert!(p_zero.time.is_finite() && p_zero.time == 0.0);

    // NaN dt in weight ramp must NOT snap blend to 1 and evict older runs!
    let wr_nan = anim_weight_ramp(0.2, 0.2, 0.5, f32::NAN, 0, 0);
    assert!((wr_nan.blend - 0.2).abs() < 1e-6 && wr_nan.evict_older == 0);

    // LookAt NaN limits, NaN angles, NaN fade-out dt.
    let lim = lookat_sanitize_limits(f32::NAN, 120.0, f32::NEG_INFINITY);
    assert_eq!(lim.yaw_limit, 0.0);
    assert_eq!(lim.pitch_limit, LOOKAT_LIMIT_MAX_DEG);
    assert_eq!(lim.max_dist, 0.0);
    assert_eq!(lookat_angles(Vec3F { x: f32::NAN, y: 1.0, z: 0.0 }).valid, 0);
    let ang = lookat_angles(Vec3F { x: 0.0, y: 1.0, z: 0.0 });
    assert_eq!(ang.valid, 1);
    assert!(ang.yaw.abs() < 1e-5 && ang.pitch.abs() < 1e-5);
    let fade_nan = lookat_fade_step(0.5, f32::NAN);
    assert_eq!(fade_nan.weight, 0.5);
    assert_eq!(fade_nan.finished, 0);
    let fade_end = lookat_fade_step(0.2, 0.25);
    assert_eq!(fade_end.finished, 1);

    // Behavior classification & OnAStick NaN/zero guard.
    assert!(anim_behavior_is_attach_family(BEH_KIND_ATTACH_GUI_SCALE));
    assert!(anim_behavior_is_cross_scene_attach(BEH_KIND_CROSS_SCENE_ATTACH_OFFSET));
    assert!(!anim_behavior_is_attach_family(BEH_KIND_NAVIGATE));
    assert_eq!(
        behavior_on_a_stick_step(
            Vec3F::default(),
            Vec3F { x: 1.0, y: 0.0, z: 0.0 },
            2.0,
            0.0,
            1.0,
            0.0,
            0,
            Vec3F::default(),
            0.016,
        )
        .changed,
        0
    );
}

// ===========================================================================
// 2. Weave, Skin, SkinNames & Stitch Tests
// ===========================================================================

#[test]
fn skin_slots_palette_names_and_stitch_invariants() {
    // Signed overflow fix on i32::MAX bone map entry.
    assert_eq!(skin_slot_count(&[]), 0);
    assert_eq!(skin_slot_count(&[-1, -5]), 0);
    assert_eq!(skin_slot_count(&[0, 3, 2]), 4);
    assert_eq!(skin_slot_count(&[i32::MAX]), i32::MAX);

    assert_eq!(skin_palette_limit(-4), 0);
    assert_eq!(skin_palette_limit(12), 12);
    assert_eq!(skin_palette_limit(999), ANIM_BONE_COUNT);

    assert_eq!(skin_part_bone_slot(-1), -1);
    assert_eq!(skin_part_bone_slot(skin_bone_base_from_slot(17)), 17);

    // Tail fill plan.
    let tp = skin_palette_tail_plan(10, 3, true, -1, 0);
    assert_eq!((tp.fill_tail, tp.fill_start, tp.fill_count), (1, 10, 54));
    let tp_same = skin_palette_tail_plan(10, 3, false, 3, 10);
    assert_eq!(tp_same.fill_tail, 0);
    let tp_shrink = skin_palette_tail_plan(8, 3, false, 3, 10);
    assert_eq!((tp_shrink.fill_tail, tp_shrink.fill_start, tp_shrink.fill_count), (1, 8, 56));

    // SlotNodes first-writer-wins & MapNode agreement.
    let map = [-1, 2, 0, 2, 1];
    let mut sn = [0i32; 4];
    skin_build_slot_nodes(&map, &mut sn);
    assert_eq!(sn, [2, 4, 1, -1]);
    for s in 0..4 {
        assert_eq!(sn[s], skin_map_node(&map, s as i32));
    }

    // Case-insensitive bone name matching & hash.
    assert!(skin_name_is_root(b"RoOt"));
    assert!(!skin_name_is_root(b"root2"));
    assert!(skin_name_eq_ascii_ci(b"Head_G", b"head_g"));
    assert!(!skin_name_eq_ascii_ci(b"Head_G", b"head_h"));
    assert_eq!(skin_name_hash_ci(b"Torso_B"), skin_name_hash_ci(b"torso_b"));

    // Stitch budgets, pair keys, packing & out-of-palette clamping.
    assert!(stitch_can_accept(2, 100));
    assert!(!stitch_can_accept(1, 100));
    assert!(!stitch_can_accept(33, 100));
    assert!(!stitch_can_accept(4, ANIM_MAX_STITCH_VERTS + 1));
    assert_eq!(stitch_pair_key(3, 9), stitch_pair_key(9, 3));
    assert_ne!(stitch_part_mask_bit(0), stitch_part_mask_bit(31));

    let raw_idx = [1u16, 2, 63, 70, 5, 6, 7, 8];
    let mut packed = [0u32; 2];
    let pr = stitch_pack_bone_indices(&raw_idx, &mut packed);
    assert_eq!(pr, StitchPackResult { written: 2, clamped_indices: 1 });
    assert_eq!(packed[0], 1 | (2 << 8) | (63 << 16) | (0 << 24));
    assert_eq!(packed[1], 5 | (6 << 8) | (7 << 16) | (8 << 24));

    // Weave influences NaN weight & negative bone part filtering.
    let mut slots = [0u16; 4];
    let mut wgts = [0.0f32; 4];
    let cnt = weave_normalize_influences(
        Vec4F { x: f32::NAN, y: 0.25, z: 0.75, w: 0.5 },
        [0, 1, 2, 3],
        &[10, 11, 12, -1],
        0b1111,
        &mut slots,
        &mut wgts,
    );
    assert_eq!(cnt, 2);
    assert_eq!(slots[..2], [1, 2]);
    assert!((wgts[0] - 0.25).abs() < 1e-6 && (wgts[1] - 0.75).abs() < 1e-6);

    // Cell key NaN-safe + store affine.
    assert_eq!(stitch_cell_key_f32(Vec3F { x: f32::NAN, y: 0.0, z: 0.0 }, 0.0, 0.0, 0.0), 0);
    let stored = skin_store_affine(&Mat4F { m: [1.0; 16] });
    assert_eq!((stored.m[3], stored.m[7], stored.m[11], stored.m[15]), (0.0, 0.0, 0.0, 1.0));
}

// ===========================================================================
// 3. Dangly, LOD, ViewGate & Dyn Tests
// ===========================================================================

#[test]
fn dangly_cells_paths_walls_lod_and_morph_bug_fixes() {
    // Dangly path dispatch.
    assert_eq!(dangly_choose_path(DANGLY_CLASS_STATIC, true, true, true, true, false), DANGLY_PATH_REST);
    assert_eq!(dangly_choose_path(DANGLY_CLASS_SWING, false, true, true, true, false), DANGLY_PATH_VANILLA);
    assert_eq!(dangly_choose_path(DANGLY_CLASS_SWING, true, true, true, true, false), DANGLY_PATH_RIGGED);
    assert_eq!(dangly_choose_path(DANGLY_CLASS_SWING, true, true, true, true, true), DANGLY_PATH_VANILLA);

    // Bone cell power-of-two sizing & page partitioning.
    assert_eq!(dangly_cell_for(0), 0);
    assert_eq!(dangly_cell_for(65), 0);
    assert_eq!(dangly_cell_for(1), 2);
    assert_eq!(dangly_cell_for(3), 4);
    assert_eq!(dangly_cell_for(25), 32);
    assert_eq!(dangly_cell_for(64), 64);
    assert_eq!(dangly_cell_class(32), 5);
    assert_eq!(dangly_page_cell_count(16), 4);
    assert_eq!(dangly_page_cell_offset(2, 16, 3), 2 * 64 + 48);

    // Dangly NaN safety on posed/near_rest/wall_pose_held/reach.
    assert!(dangly_posed_check(
        QuatXyzw { x: f32::NAN, y: 0.0, z: 0.0, w: 1.0 },
        id_quat(),
        Vec3F::default(),
        Vec3F::default(),
    ));
    assert!(!dangly_near_rest(
        &[Vec3F { x: f32::NAN, y: 0.0, z: 0.0 }],
        &[Vec3F::default()],
    ));
    let mut bad_m = id_mat();
    bad_m.m[5] = f32::NAN;
    assert!(!dangly_wall_pose_held(&bad_m, &id_mat()));
    assert_eq!(dangly_reach(true, 1.0, 1.0, &[f32::NAN, 0.5], 2.0), 1.0);

    // Wall source & budget roll (including cross-zero i64 overflow safety).
    assert!(dangly_wall_source_ok(true, true, false, false, 0));
    assert!(!dangly_wall_source_ok(true, true, false, false, MODEL_CLASS_DOOR));
    let wb = dangly_wall_budget_check(1000, 100, 500, 200, 100);
    assert_eq!((wb.allowed, wb.rolled, wb.next_spent), (1, 1, 0));
    let wb_cross = dangly_wall_budget_check(i64::MAX, i64::MIN, 50, 200, 100);
    assert_eq!((wb_cross.allowed, wb_cross.rolled, wb_cross.next_spent), (1, 1, 0));
    let wb_back = dangly_wall_budget_check(50, 100, 200, 200, 100);
    assert_eq!((wb_back.allowed, wb_back.rolled, wb_back.next_spent), (0, 0, 200));

    // Phase-due wraparound safety at i32::MAX.
    assert!(rate_phase_due(i32::MAX, 1, 8));
    assert!(!rate_phase_due(i32::MAX, 2, 8));
    assert!(rate_phase_due(-1, 1, 4));

    // LOD choice parity with DbAnim.SelfCheck.LodChoice + NaN/negative-hyst fixes.
    let near = 10.0f32;
    let far = 20.0f32;
    let h = 0.1f32;
    let up = (1.0 + h) * (1.0 + h);
    assert_eq!(lod_choose(150.0, near, far, 0, true, 1.0, 0.0, true), 1);
    assert_eq!(lod_choose(500.0, near, far, 0, true, 1.0, 0.0, true), 1); // single step!
    assert_eq!(lod_choose(near * near * 1.02, near, far, 0, true, 1.0, h, true), 0);
    assert_eq!(lod_choose(near * near * up * 1.01, near, far, 0, true, 1.0, h, true), 1);
    assert_eq!(lod_choose(near * near / up * 0.99, near, far, 1, true, 1.0, h, true), 0);
    assert_eq!(lod_choose(f32::NAN, near, far, 1, true, 1.0, h, true), 1);
    assert_eq!(lod_choose(near * near * 0.98, near, far, 1, true, 1.0, -0.5, true), 0); // negative hyst clamped to 0

    // DynMorphPlan fixes:
    // (a) period == 0 with vf >= 2 must NOT divide by zero (NaN/Inf alpha).
    let mp0 = dyn_morph_plan(1.0, 0.0, 3, 2);
    assert_eq!((mp0.pos_frame, mp0.lerp_pos, mp0.pos_alpha), (0, 0, 0.0));
    // (b) huge t / period clamps to last frame instead of i32::MIN overflow.
    let mp_big = dyn_morph_plan(1e12, 1e-6, 4, 2);
    assert_eq!((mp_big.pos_frame, mp_big.lerp_pos, mp_big.uv_frame, mp_big.lerp_uv), (3, 0, 1, 0));
    // (c) normal midpoint matches UvMorph SelfCheck.
    let mp_mid = dyn_morph_plan(0.5, 1.0, 0, 2);
    assert_eq!((mp_mid.uv_frame, mp_mid.lerp_uv), (0, 1));
    assert!((mp_mid.uv_alpha - 0.5).abs() < 1e-6);

    // ViewGate sun shadow run NaN-safe.
    assert_eq!(viewgate_sun_shadow_run(50.0, f32::NAN, -0.5), 0.0);
    assert!((viewgate_sun_shadow_run(50.0, 1.0, -0.5) - 14.0).abs() < 1e-5);
}

// ===========================================================================
// 4. Events, Rate & Census Tests
// ===========================================================================

#[test]
fn events_wraparound_rate_cutoffs_and_deferral() {
    // Event window parity with DbAnim.SelfCheck.Events (0.25, 1.0, 1.75).
    let ev = [0.25f32, 1.0, 1.75];
    let mut out = [0u32; 8];

    // Half-open at low end: from=0.25, to=1.0 fires ONLY index 1 (1.0), NOT index 0 (0.25).
    assert_eq!(event_collect_window(&ev, 0.25, 1.0, false, &mut out), 1);
    assert_eq!(out[0], 1);

    // Forward wrap: 1.5 -> 0.5 fires tail (1.75 => idx 2) then head (0.25 => idx 0).
    assert_eq!(event_collect_window(&ev, 1.5, 0.5, false, &mut out), 2);
    assert_eq!(&out[..2], &[2, 0]);

    // Reverse full cycle 2.0 -> 0.0 fires 2, 1, 0.
    assert_eq!(event_collect_window(&ev, 2.0, 0.0, true, &mut out), 3);
    assert_eq!(&out[..3], &[2, 1, 0]);

    // Reverse wrap: 0.5 -> 1.5 fires tail (<0.5 => idx 0) then head (>=1.5 => idx 2).
    assert_eq!(event_collect_window(&ev, 0.5, 1.5, true, &mut out), 2);
    assert_eq!(&out[..2], &[0, 2]);

    // Huge timestamp past old 1e9 sentinel still fires cleanly, and NaN timestamps never fire.
    let extreme = [2e9f32, f32::NAN, 0.1];
    assert_eq!(event_collect_window(&extreme, 1.5e9, 0.5, false, &mut out), 2);
    assert_eq!(&out[..2], &[0, 2]);
    assert_eq!(event_collect_window(&ev, f32::NAN, 1.0, false, &mut out), 0);

    // Rate rank cutoffs filter NaNs and stay monotone.
    let mut dsq = [0.0f32; 32];
    for i in 0..30 {
        dsq[i] = (30 - i) as f32;
    }
    dsq[30] = f32::NAN;
    dsq[31] = -5.0;
    let cuts = rate_compute_rank_cutoffs(&mut dsq);
    assert_eq!(cuts.rank1_max_sq, 12.0);
    assert_eq!(cuts.rank2_max_sq, 28.0);
    assert!(cuts.rank4_max_sq.is_infinite());

    // Rate deferral: NaN dt does not bypass deferral or poison held accumulator!
    let step_nan = rate_step_time(f32::NAN, 0.02, 2, 1, 1, 0, false, 0);
    assert_eq!(step_nan.action, RATE_ACT_DEFER);
    assert_eq!(step_nan.step_dt, -1.0);
    assert!((step_nan.next_held - 0.02).abs() < 1e-6);

    // Hard ceiling anti-starvation even when overdue budget is exhausted.
    let step_hard = rate_step_time(0.05, 0.22, 3, 1, 1, 0, false, ANIM_RATE_MAX_OVERDUE_FLUSHES);
    assert_eq!(step_hard.action, RATE_ACT_RUN);
    assert!((step_hard.step_dt - 0.27).abs() < 1e-6);

    // Crowd scale & census cause validation.
    assert_eq!(rate_choose_crowd_scale(10), 1.0);
    assert_eq!(rate_choose_crowd_scale(100), RATE_CROWD_MIN_SCALE);
    assert_eq!(census_cause_index(3), 3);
    assert_eq!(census_cause_index(99), 0);
    assert_eq!(census_cause_index(-1), 0);
}
