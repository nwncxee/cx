//! Unit and adversarial edge-case tests for `cx_core::alloy::scene` (Phase 18 Slice 3).

use super::*;
use crate::alloy::sims::{
    AIR_PLACE_ASH, AIR_PLACE_COASTAL, AIR_PLACE_DESERT, AIR_PLACE_FROST, AIR_PLACE_MEADOW,
    AIR_PLACE_SWAMP, AIR_QUALITY_HIGH, AIR_QUALITY_LOW, AIR_QUALITY_MEDIUM,
};

fn near(a: f32, b: f32, eps: f32) -> bool {
    (a - b).abs() < eps
}

// ===========================================================================
// 1. SceneInputs, FrameDelta, FrameRead, PlaceableHold, TileFadeRamp, Unseen, Target*, AreaGrid
// ===========================================================================

#[test]
fn ghost_table_fades_retires_returns_and_bulk_drops_on_area_edge() {
    let mut ghosts = [GhostSlotMeta::default(); SCENE_MAX_GHOSTS];

    // Frame 1: two lights lit, no prev -> 0 ghosts.
    let r1 = scene_ghost_plan_step(&[], &[1, 2], &mut ghosts, 0, 3);
    assert_eq!(r1.new_ghost_count, 0);
    assert_eq!(r1.bulk_dropped, 0);

    // Frame 2: light 2 departs -> 1 ghost with left=3.
    let r2 = scene_ghost_plan_step(&[1, 2], &[1], &mut ghosts, 0, 3);
    assert_eq!(r2.new_ghost_count, 1);
    assert_eq!(ghosts[0].id, 2);
    assert_eq!(ghosts[0].left, 3);
    assert!(scene_ghost_scale_k(3, 3) < 1.0 && scene_ghost_scale_k(3, 3) > 0.0);

    // Frame 3..5: ages down 2 -> 1 -> retires.
    let r3 = scene_ghost_plan_step(&[1], &[1], &mut ghosts, r2.new_ghost_count as usize, 3);
    assert_eq!(r3.new_ghost_count, 1);
    assert_eq!(ghosts[0].left, 2);
    let r4 = scene_ghost_plan_step(&[1], &[1], &mut ghosts, r3.new_ghost_count as usize, 3);
    assert_eq!(r4.new_ghost_count, 1);
    assert_eq!(ghosts[0].left, 1);
    let r5 = scene_ghost_plan_step(&[1], &[1], &mut ghosts, r4.new_ghost_count as usize, 3);
    assert_eq!(r5.new_ghost_count, 0);

    // Returning light drops its ghost immediately.
    let r6 = scene_ghost_plan_step(&[1, 2], &[1], &mut ghosts, 0, 5);
    assert_eq!(r6.new_ghost_count, 1);
    let r7 = scene_ghost_plan_step(&[1], &[1, 2], &mut ghosts, r6.new_ghost_count as usize, 5);
    assert_eq!(r7.new_ghost_count, 0);

    // Bug fix (SceneInputs.cs:325): lowering fade_frames mid-fade clamps left <= fade_frames
    // and scale_k <= 1.0 (never amplifies light radius).
    let r8 = scene_ghost_plan_step(&[1, 2], &[1], &mut ghosts, 0, 20);
    assert_eq!(ghosts[0].left, 20);
    let r9 = scene_ghost_plan_step(&[1], &[1], &mut ghosts, r8.new_ghost_count as usize, 3);
    assert_eq!(r9.new_ghost_count, 1);
    assert!(ghosts[0].left <= 3);
    assert!(scene_ghost_scale_k(ghosts[0].left, 3) <= 1.0);
    assert!(scene_ghost_scale_k(20, 3) <= 1.0);

    // Bug fix (SceneInputs.cs:325): fade_frames == 0 mid-fade immediately clears existing ghosts.
    let r10 = scene_ghost_plan_step(&[1], &[1], &mut ghosts, r9.new_ghost_count as usize, 0);
    assert_eq!(r10.new_ghost_count, 0);
    assert_eq!(scene_ghost_scale_k(5, 0), 0.0);

    // Bug fix (SceneInputs.cs:300): exactly SCENE_MAX_GHOSTS (16) departing fits cleanly
    // (old C# double-counted and dropped at 9!).
    let sixteen: [u64; 16] = [10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25];
    let r11 = scene_ghost_plan_step(&sixteen, &[], &mut ghosts, 0, 3);
    assert_eq!(r11.new_ghost_count, 16);
    assert_eq!(r11.bulk_dropped, 0);

    // Area transition load edge: 17 (> SCENE_MAX_GHOSTS) vanishing in one frame drops ALL ghosts.
    let seventeen: [u64; 17] = [
        10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26,
    ];
    let r12 = scene_ghost_plan_step(&seventeen, &[], &mut ghosts, 0, 3);
    assert_eq!(r12.new_ghost_count, 0);
    assert_eq!(r12.bulk_dropped, 1);
}

#[test]
fn focus_selection_and_frame_delta_and_frame_read() {
    assert_eq!(scene_select_focus_source(true), SCENE_FOCUS_TARGET);
    assert_eq!(scene_select_focus_source(false), SCENE_FOCUS_GROUND);
    let s1 = scene_step_focus_meta(SCENE_FOCUS_NONE, 0, SCENE_FOCUS_TARGET);
    assert_eq!(s1.transitioned, 1);
    assert_eq!(s1.cur_frames, 1);
    let s2 = scene_step_focus_meta(SCENE_FOCUS_TARGET, u32::MAX, SCENE_FOCUS_TARGET);
    assert_eq!(s2.transitioned, 0);
    assert_eq!(s2.cur_frames, u32::MAX);

    // FrameDelta NaN/Inf/negative guards.
    assert_eq!(frame_delta_clamp(0.016, FRAME_DELTA_FLOOR), 0.016);
    assert_eq!(frame_delta_clamp(0.0, FRAME_DELTA_FLOOR), FRAME_DELTA_FLOOR);
    assert_eq!(frame_delta_clamp(f32::NAN, FRAME_DELTA_FLOOR), FRAME_DELTA_FLOOR);
    assert_eq!(frame_delta_clamp(f32::INFINITY, FRAME_DELTA_FLOOR), FRAME_DELTA_FLOOR);
    assert_eq!(frame_delta_clamp(-1.0, FRAME_DELTA_FLOOR), FRAME_DELTA_FLOOR);

    // FrameRead ViewForward & P11.
    let fwd = frame_read_view_forward(QuatXyzw { x: 0.0, y: 0.0, z: 0.0, w: 1.0 });
    assert!(near(fwd.z, -1.0, 1e-5) && near(fwd.x, 0.0, 1e-5) && near(fwd.y, 0.0, 1e-5));
    let qx90 = crate::math::q_from_axis_angle([1.0, 0.0, 0.0], core::f32::consts::FRAC_PI_2);
    let fwd90 = frame_read_view_forward(QuatXyzw {
        x: qx90[0],
        y: qx90[1],
        z: qx90[2],
        w: qx90[3],
    });
    assert!(near(fwd90.y, 1.0, 1e-4) && near(fwd90.z, 0.0, 1e-4));
    assert!(near(frame_read_p11(90.0), 1.0, 1e-4));
    assert_eq!(frame_read_p11(0.0), 0.0);
    assert_eq!(frame_read_p11(180.0), 0.0);
    assert_eq!(frame_read_p11(450.0), 0.0); // Bug fix: wrapped angle rejected
    assert_eq!(frame_read_p11(f32::NAN), 0.0);
}

#[test]
fn placeable_hold_and_tile_fade_ramp_and_unseen() {
    assert!(placeable_holdable(1, 1, PLACEABLE_OUT_OF_RANGE_HOLD_MS, PLACEABLE_FADING_OUT, 41.0));
    assert!(!placeable_holdable(1, 1, 0, PLACEABLE_FADING_OUT, 41.0));
    assert!(!placeable_holdable(1, 1, PLACEABLE_OUT_OF_RANGE_HOLD_MS, PLACEABLE_FADED_OUT, 41.0));
    assert!(!placeable_holdable(1, 1, PLACEABLE_OUT_OF_RANGE_HOLD_MS, PLACEABLE_FADING_OUT, 39.0));
    assert!(!placeable_holdable(1, 1, PLACEABLE_OUT_OF_RANGE_HOLD_MS, PLACEABLE_FADING_OUT, f32::NAN));
    assert!(!placeable_retire_elapsed(100, 200, 50)); // clock step backward safe
    assert!(placeable_retire_elapsed(250, 200, 50));

    // TileFadeRamp: plane, diagonal box, debounced ramp, NaN/negative dt fixes.
    let pl = tile_fade_plane(
        Vec3F { x: 10.0, y: 0.0, z: 5.0 },
        Vec3F::default(),
    );
    assert_eq!(pl.valid, 1);
    assert!(near(pl.nx, 1.0, 1e-5) && near(pl.ny, 0.0, 1e-5) && near(pl.d, -10.0, 1e-3));
    assert_eq!(tile_fade_plane(Vec3F { x: 0.0, y: 0.0, z: -10.0 }, Vec3F::default()).valid, 0);
    assert_eq!(tile_fade_plane(Vec3F { x: f32::INFINITY, y: 0.0, z: 0.0 }, Vec3F::default()).valid, 0);

    let s = 1.0 / crate::math::sqrt_f32(2.0);
    assert!(tile_fade_box_above_plane(11.0, -1.0, 12.0, 1.0, 1.0, 0.0, -10.0));
    assert!(!tile_fade_box_above_plane(0.0, 10.0, 10.0, 20.0, s, s, -12.0));

    let st1 = tile_fade_step(1.0, 0.0, true, 0.05);
    assert!(near(st1.fade, 1.0, 1e-6) && near(st1.acc, 0.05, 1e-6));
    let st2 = tile_fade_step(st1.fade, st1.acc, true, 0.05);
    assert!(near(st2.fade, 1.0, 1e-6) && near(st2.acc, 0.10, 1e-6));
    let st3 = tile_fade_step(st2.fade, st2.acc, true, 0.05);
    assert!(near(st3.fade, 0.8, 1e-5) && near(st3.acc, 0.15, 1e-6));
    // Bug fix: negative / NaN dt must never move fade backwards or produce NaN.
    let st_neg = tile_fade_step(0.5, 0.2, true, -0.5);
    assert_eq!(st_neg.fade, 0.5);
    let st_nan = tile_fade_step(0.5, 0.2, true, f32::NAN);
    assert_eq!(st_nan.fade, 0.5);
    assert!(tile_fade_live(TILE_FADE_MODE_AUTO, true));
    assert!(!tile_fade_live(TILE_FADE_MODE_NEVER, true));
    assert!(tile_fade_live(TILE_FADE_MODE_ALWAYS, false));

    // Unseen: silhouette bitmask, NaN slot mask fix, pragma parser.
    assert!(unseen_silhouetted(UNSEEN_HEARD));
    assert!(!unseen_silhouetted(UNSEEN_HEARD | UNSEEN_SEEN));
    assert!(!unseen_silhouetted(UNSEEN_HEARD | UNSEEN_INVISIBLE));
    assert_eq!(unseen_slot_mask(f32::NAN, 15, 8), 0);
    assert_eq!(unseen_fade_step(0.5, true, -1.0), 0.5);
    assert_eq!(unseen_fade_step(0.5, true, f32::NAN), 0.5);
    let parsed = unseen_parse_look_pragmas(b"#pragma cx_silhouette opacity 75\n#pragma cx_silhouette glow\n");
    assert_eq!(parsed.valid, 1);
    assert_eq!(parsed.opacity_pct, 75);
    assert_eq!(parsed.glow, 1);
    assert_eq!(unseen_parse_look_pragmas(b"#pragma cx_silhouette opacity 101\n").valid, 0);
    assert_eq!(unseen_parse_look_pragmas(b"#pragma cx_silhouette bogus\n").valid, 0);
}

#[test]
fn target_override_target_shape_and_area_grid() {
    let stock = b"void ApplyTargetGroundHighlighting(inout vec4 FragmentColor)\n{\n}\n";
    let split = b"float GetTargetGroundHighlightStrength()\n{ return 0.0; }\nvoid ApplyTargetGroundHighlight(inout vec4 FragmentColor, float fStrength)\n{\n}\n";
    let stock_std = b"void main() { ApplyTargetGroundHighlighting(FragmentColor); }\n";
    let split_std = b"void main() { float t = GetTargetGroundHighlightStrength(); ApplyTargetGroundHighlight(FragmentColor, t); }\n";
    assert_eq!(target_override_classify(stock, Some(stock_std)), TARGET_ADAPTER_STOCK);
    assert_eq!(target_override_classify(split, Some(split_std)), TARGET_ADAPTER_SPLIT);
    assert_eq!(target_override_classify(stock, Some(split_std)), TARGET_ADAPTER_NONE);
    assert_eq!(target_override_classify(split, Some(stock_std)), TARGET_ADAPTER_NONE);
    assert_eq!(target_override_classify(stock, None), TARGET_ADAPTER_STOCK);
    assert_eq!(
        target_override_classify(b"/* void ApplyTargetGroundHighlighting(inout vec4 c) {} */\n", Some(stock_std)),
        TARGET_ADAPTER_NONE
    );
    assert_eq!(
        target_override_classify(
            b"float GetTargetGroundHighlightStrength(void) { return 0.0; }\nvoid ApplyTargetGroundHighlight(inout mediump vec4 c, in highp float s) {}\n",
            Some(split_std)
        ),
        TARGET_ADAPTER_SPLIT
    );

    // TargetShape + zero-height cone NaN fix.
    let caster = Vec3F::default();
    let cursor = Vec3F { x: 0.0, y: 10.0, z: 0.0 };
    assert_eq!(target_shape_classify(TARGET_SHAPE_SPHERE, cursor, caster, cursor, 5.0, 0.0, 1000.0, false), TARGET_WHERE_INTERIOR);
    assert_eq!(target_shape_classify(TARGET_SHAPE_CONE, Vec3F { x: 0.0, y: 5.0, z: 0.0 }, caster, cursor, 10.0, 0.0, 1000.0, true), TARGET_WHERE_INTERIOR);
    assert_eq!(target_shape_classify(TARGET_SHAPE_CONE, Vec3F { x: 0.0, y: -5.0, z: 0.0 }, caster, cursor, 10.0, 0.0, 1000.0, true), TARGET_WHERE_OUTSIDE);
    // Bug fix (TargetShape.cs:35-43): zero-size cone must be Outside, not NaN->Interior!
    assert_eq!(target_shape_classify(TARGET_SHAPE_CONE, caster, caster, cursor, 0.0, 0.0, 1000.0, true), TARGET_WHERE_OUTSIDE);
    assert!(target_shape_distance(TARGET_SHAPE_NONE, cursor, caster, cursor, 5.0, 5.0, 1000.0, false).is_infinite());

    // AreaGrid wrap & NaN/Inf safety.
    assert_eq!(area_grid_cell_f32(0.0, 0.0), area_grid_cell_f32(640.0, 0.0));
    assert_eq!(area_grid_cell_f32(-1.0, -1.0), area_grid_cell_f32(639.0, 639.0));
    assert_eq!(area_grid_cell_f32(f32::NAN, f32::INFINITY), 0);
}

// ===========================================================================
// 2. EmitterSim
// ===========================================================================

#[test]
fn emitter_sim_planners_and_kinematics() {
    assert_eq!(emit_select_mover(0), EMIT_MOVE_STANDARD);
    assert_eq!(emit_select_mover(EMIT_FLAG_P2P), EMIT_MOVE_GRAV);
    assert_eq!(emit_select_mover(EMIT_FLAG_P2P | EMIT_FLAG_P2P_SEL), EMIT_MOVE_BEZIER);

    let rm = emit_room(16, 12, 10);
    assert_eq!(rm.admitted, 4);
    assert_eq!(rm.lost, 6);

    // Bug fix (EmitterSim.cs:1733): huge rate*life saturates to EMIT_MAX_SLOTS, never wraps negative to 1.
    assert_eq!(emit_want_f32(EMIT_MODE_FOUNTAIN, 1e9, 100.0, 0.016), EMIT_MAX_SLOTS);
    assert_eq!(emit_want_f32(EMIT_MODE_FOUNTAIN, f32::NAN, f32::NAN, -1.0), 2);
    assert_eq!(emit_want_f32(EMIT_MODE_SINGLE, 100.0, 5.0, 0.1), 1);

    // Bug fix (EmitterSim.Source.cs:648): negative velocity never produces negative cull radius.
    let r_neg = emit_view_radius_of(0.0, 5.0, -20.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
    assert!(r_neg >= 0.0);

    // Bug fix (EmitterSim.Step.cs:243): NaN dt does not corrupt tex_wait.
    let def = emit_should_defer_explosion_burst(false, true, 10, 0.0, true, f32::NAN, 0.1);
    assert_eq!(def.defer, 1);
    assert!(near(def.next_wait, 0.1, 1e-6));

    // Bug fix (EmitterSim.Step.cs:563): huge roll delta wraps cleanly into [-2pi, 2pi].
    let rolled = emit_roll_step(0.0, 100.0, 1.0);
    assert!(rolled.is_finite() && rolled.abs() <= EMIT_TWO_PI);

    // HoldTextures count & NoTexture CI dedup.
    assert_eq!(emit_hold_count_slots(&[5, -1, 6], &[7, 9, 0], 3), 1);
    assert!(emit_resref_eq_ci(b"fx_nosuch", b"FX_NOSUCH"));
    assert!(!emit_resref_eq_ci(b"fx_a", b"fx_b"));

    // Bounce reflection & landing.
    let b_land = emit_land_standard(
        0.0,
        false,
        0.0,
        Vec3F::default(),
        Vec3F { x: 0.0, y: 0.0, z: -5.0 },
        Vec3F { x: 0.0, y: 0.0, z: 1.0 },
        0.033,
    );
    assert_eq!(b_land.landed, 1);
    assert!(near(b_land.pos.z, EMIT_LAND_LIFT, 1e-5));
}

// ===========================================================================
// 3. AlloyCamera & AlloyWind
// ===========================================================================

#[test]
fn camera_and_wind_parity_and_edge_cases() {
    // OpenGL [-1, 1] perspective parity with AlloyCamera.SelfCheck.
    let p = cam_perspective(90.0, 1.0, 1.0, 100.0);
    assert!(near(p.m[0], 1.0, 1e-5) && near(p.m[5], 1.0, 1e-5));
    assert!(near(p.m[10], -101.0 / 99.0, 1e-5) && p.m[11] == -1.0);
    assert!(near(p.m[14], -200.0 / 99.0, 1e-5) && p.m[15] == 0.0);
    assert_eq!(cam_perspective(0.0, 1.0, 1.0, 100.0), Mat4F::default());
    assert_eq!(cam_perspective(450.0, 1.0, 1.0, 100.0), Mat4F::default()); // Bug fix

    let o = cam_ortho(0.0, 4.0, 0.0, 3.0, 1.0, 100.0);
    assert!(near(o.m[0], 0.5, 1e-5) && near(o.m[5], 2.0 / 3.0, 1e-5));
    assert!(near(o.m[10], -2.0 / 99.0, 1e-5) && near(o.m[14], -101.0 / 99.0, 1e-5) && o.m[15] == 1.0);
    assert_eq!(cam_ortho(f32::NAN, 4.0, 0.0, 3.0, 1.0, 100.0), Mat4F::default());

    // ViewportScales including signed i32::MAX overflow guard.
    let vs = cam_viewport_scales(0, 300, 800, 600, 800, 600);
    assert!(near(vs.x_scale, 1.0, 1e-5) && near(vs.y_scale, 2.0, 1e-5));
    let vs_big = cam_viewport_scales(i32::MAX - 10, 0, 100, 600, i32::MAX, 600);
    assert!(vs_big.x_scale.is_finite() && vs_big.x_scale >= 1.0);

    // Depth ranges & latch transitions.
    let mut latch = false;
    let d0 = cam_depth_range(b"sceneGUI_minimap", 45.0, Some(&mut latch));
    assert_eq!(d0.clear, 1);
    assert!(near(d0.near, CAM_GUI_BACK_NEAR, 1e-6) && near(d0.far, CAM_GUI_BACK_FAR, 1e-6));
    let d1 = cam_depth_range(b"sceneGUI_MouseOverlay", 45.0, Some(&mut latch));
    assert_eq!(d1.clear, 0);
    assert!(near(d1.near, CAM_GUI_FRONT_NEAR, 1e-6) && near(d1.far, CAM_GUI_FRONT_FAR, 1e-6));
    let d2 = cam_depth_range(b"sceneArea", 45.0, Some(&mut latch));
    assert_eq!(d2.clear, 0);
    assert!(!latch);

    // AlloyWind noise field, cell wrap, point sources, rotation, clock.
    let mut rng = 1u64;
    let mut fa = [0.0f32; WIND_CELLS];
    let mut fb = [0.0f32; WIND_CELLS];
    assert!(wind_fill_noise_field(&mut rng, &mut fa));
    let lo = fa.iter().copied().fold(f32::MAX, f32::min);
    let hi = fa.iter().copied().fold(f32::MIN, f32::max);
    assert!(lo >= 0.0 && hi <= 0.968);
    assert!(hi - lo <= 0.469);
    rng = 1;
    assert!(wind_fill_noise_field(&mut rng, &mut fb));
    assert_eq!(fa, fb);

    assert_eq!(wind_cell_f32(3.7), 12);
    assert_eq!(wind_cell_f32(-3.7), 12);
    assert_eq!(wind_cell_f32(4.0), 0);
    assert_eq!(wind_cell_f32(f32::NAN), 0);
    assert!(!wind_source_valid(Vec3F::default(), f32::NAN, 1.0, 1.0)); // Bug fix

    let src = [WindSourceRec {
        pos: Vec3F::default(),
        radius: 10.0,
        life: 1.0,
        strength: 2.0,
        duration: 1.0,
    }];
    let w = wind_eval(
        Vec3F { x: 5.0, y: 0.0, z: 0.0 },
        0.0,
        &fa,
        &fb,
        0.0,
        Vec3F::default(),
        0.0,
        0.0,
        &src,
    );
    assert!(near(w.x, 1.0, 1e-5) && near(w.y, 0.0, 1e-6));
    let clk = wind_clock_tick(0.4, 0.5, 0.2);
    assert_eq!(clk.swapped, 1);
    assert_eq!(clk.t, 0.0);
}

// ===========================================================================
// 4. AirScene & GroundMist.Db
// ===========================================================================

#[test]
fn air_scene_budgets_fixes_and_mist_dirty_slices() {
    let low = air_quality_budget(AIR_QUALITY_LOW);
    let med = air_quality_budget(AIR_QUALITY_MEDIUM);
    let hi = air_quality_budget(AIR_QUALITY_HIGH);
    assert!(low.keep_per_lamp < med.keep_per_lamp && med.keep_per_lamp < hi.keep_per_lamp);
    assert_eq!(hi.ribbon_target_max, AIR_MAX_RIBBONS as u32);

    assert_eq!(air_profile(0.1, 0.0, 0.0), 0.0); // Bug fix: zero height
    assert_eq!(air_turn_wrap(100.0, 0.0), 0.0); // Bug fix: zero span
    assert!(near(air_turn_wrap(-1.0, 72.0), 71.0, 1e-5));
    assert!(air_settle_keep(0.0, -5.0) == 1.0);
    assert_eq!(air_mote_glow(1.0, 0.0, 0.5, 0.0), 0.0); // Bug fix: zero reach

    // Bug fixes: ribbon segment shift cap & leaf due hitch cap.
    let (shifts, rem) = air_ribbon_advance_accum(0.0, 1_000_000.0);
    assert_eq!(shifts, AIR_RIBBON_SEGS);
    assert_eq!(rem, 0.0);
    let (spawns, leaf_rem) = air_leaf_advance_due(0.0, 100.0, 10.0);
    assert_eq!(spawns, 8);
    assert!(leaf_rem >= 0.0 && leaf_rem < 1.0);

    // Tints & ground params smoke check.
    assert!(air_ground_tint(AIR_PLACE_ASH).w > 0.0);
    assert!(air_ground_params(AIR_PLACE_DESERT).dust_scale < 1.0);
    assert!(air_ribbon_tint(AIR_PLACE_FROST).z > 1.0);
    assert!(air_drift_tint(AIR_PLACE_SWAMP).y > air_drift_tint(AIR_PLACE_SWAMP).x);
    assert!(air_leaf_tint(0.2).y > air_leaf_tint(0.2).x);
    assert!(air_ground_params(AIR_PLACE_MEADOW).rest_height > 0.0);
    assert!(air_ground_params(AIR_PLACE_COASTAL).rest_height > 0.5);

    // GroundMist.Db dirty slice coalescing & CollapseIfWide.
    let mut slices = [MistDirtySlice::default(); MIST_AIR_BAND_MAX];
    let mut n = 0usize;
    n = mist_db_add_dirty_slice(100, 50, &mut slices, n);
    n = mist_db_add_dirty_slice(200, 50, &mut slices, n); // gap=50 <= 8192 -> coalesces
    assert_eq!(n, 1);
    assert_eq!(slices[0], MistDirtySlice { offset: 100, length: 150 });
    n = mist_db_add_dirty_slice(50_000, 100, &mut slices, n);
    n = mist_db_add_dirty_slice(100_000, 100, &mut slices, n);
    n = mist_db_add_dirty_slice(150_000, 100, &mut slices, n);
    assert_eq!(n, 4);
    n = mist_db_add_dirty_slice(200_000, 100, &mut slices, n); // full -> merges narrowest
    assert_eq!(n, 4);
    let collapsed = mist_db_collapse_if_wide(0, 1000, &mut slices, n);
    assert_eq!(collapsed, 1);
    assert_eq!(slices[0], MistDirtySlice { offset: 0, length: 1000 });
}

// ===========================================================================
// 5. GuiCapture & GuiStream
// ===========================================================================

#[test]
fn gui_capture_classification_layout_stage_and_partition() {
    assert!(gui_is_lit_scene(b"sceneGUI_guiModelView"));
    assert!(gui_is_lit_scene(b"SCENEGUI_VIEWPORT_COMPASS"));
    assert!(!gui_is_lit_scene(b"sceneGUI_guiModelViewX"));
    assert!(gui_is_lit_scene(b"sceneGUI_guiModelView1"));
    assert!(gui_is_lit_scene(b"sceneGUI_guiModelView12"));
    assert!(!gui_is_lit_scene(b"sceneGUI_guiModelView1x"));
    assert!(!gui_is_lit_scene(b"sceneGUI_Viewport_Compass1"));
    // Bug fix (GuiCapture.cs:167,177): DEL (0x7f) must NOT match '_' (0x5f)!
    assert!(!gui_is_lit_scene(b"sceneGUI\x7fguiModelView"));

    let l1 = gui_stream_layout(GUI_FMT_POS | GUI_FMT_UV0, 20);
    assert_eq!(l1.valid, 1);
    assert_eq!(l1.pos, 0);
    assert_eq!(l1.uv, 12);
    assert_eq!(l1.color, -1);
    let ln = gui_stream_layout(GUI_FMT_NUKLEAR, 20);
    assert_eq!(ln.valid, 1);
    assert_eq!(ln.pos_n, 2);
    assert_eq!(gui_stream_layout(GUI_FMT_POS, 0).valid, 0);

    // Stage planner guards stride <= 0, count > idx.len(), and computes exact alignment.
    let bad = gui_plan_stage(0, 0, 0, 3, 0, false, &[]);
    assert_eq!(bad.ok, 0);
    let stg = gui_plan_stage(12, 4, 20, 3, 0, true, &[10, 12, 11]);
    assert_eq!(stg.ok, 1);
    assert_eq!(stg.vtx_aligned_offset, 20);
    assert_eq!(stg.min_idx, 10);
    assert_eq!(stg.vert_count, 3);
    assert_eq!(stg.vtx_copy_bytes, 60);
    assert_eq!(stg.new_vtx_n, 80);
    assert_eq!(stg.new_idx_n, 7);

    // Partition oracle matching GuiCapture.CheckPartition ("nNpOqM" -> "pqnNOM").
    let raw = [
        GuiLayerOrderKey { orig_index: b'n' as u32, overlay: 0, clear: 0, _pad: [0; 2] },
        GuiLayerOrderKey { orig_index: b'N' as u32, overlay: 0, clear: 0, _pad: [0; 2] },
        GuiLayerOrderKey { orig_index: b'p' as u32, overlay: 0, clear: 0, _pad: [0; 2] },
        GuiLayerOrderKey { orig_index: b'O' as u32, overlay: 1, clear: 1, _pad: [0; 2] },
        GuiLayerOrderKey { orig_index: b'q' as u32, overlay: 0, clear: 0, _pad: [0; 2] },
        GuiLayerOrderKey { orig_index: b'M' as u32, overlay: 1, clear: 0, _pad: [0; 2] },
    ];
    let mut buf = raw;
    let mut scratch = [GuiLayerOrderKey::default(); 6];
    let out = gui_partition_layers(&mut buf, 2, &mut scratch);
    assert_eq!(out.panels, 2);
    assert_eq!(out.front, 4);
    let ids: [u8; 6] = [
        buf[0].orig_index as u8,
        buf[1].orig_index as u8,
        buf[2].orig_index as u8,
        buf[3].orig_index as u8,
        buf[4].orig_index as u8,
        buf[5].orig_index as u8,
    ];
    assert_eq!(&ids, b"pqnNOM");
    // Leading overlay 'O' transferred its clear to following panel 'q' and cleared its own.
    assert_eq!(buf[1].clear, 1);
    assert_eq!(buf[4].clear, 0);
}
