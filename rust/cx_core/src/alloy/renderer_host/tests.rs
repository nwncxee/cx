use super::*;

#[test]
fn frame_seq_and_pass_gen_monotonic_wrap() {
    assert_eq!(renderer_step_frame_seq(0), 1);
    assert_eq!(renderer_step_frame_seq(41), 42);
    assert_eq!(renderer_step_frame_seq(i32::MAX), 1);
    assert_eq!(renderer_step_frame_seq(-5), 1);
    assert_eq!(renderer_step_frame_seq(i32::MIN), 1);

    assert_eq!(renderer_step_pass_gen(0), 1);
    assert_eq!(renderer_step_pass_gen(99), 100);
    assert_eq!(renderer_step_pass_gen(i32::MAX), 1);
    assert_eq!(renderer_step_pass_gen(-1), 1);
}

#[test]
fn stand_down_priority_and_frame_refusal_discipline() {
    assert_eq!(renderer_stand_down_can_arm(true, false, false, false), STAND_OPTED_OUT);
    assert_eq!(renderer_stand_down_can_arm(false, false, false, false), STAND_NO_SEAM);
    assert_eq!(renderer_stand_down_can_arm(false, true, false, false), STAND_SELFCHECK_FAIL);
    assert_eq!(renderer_stand_down_can_arm(false, true, true, false), STAND_MISSING_SYMS);
    assert_eq!(renderer_stand_down_can_arm(false, true, true, true), STAND_NONE);

    assert!(renderer_frame_refusal_allowed(true, false));
    assert!(!renderer_frame_refusal_allowed(false, false));
    assert!(!renderer_frame_refusal_allowed(true, true));
}

#[test]
fn end_frame_edges_context_loss_module_and_content_overflow_safe() {
    // Initial frame establishes content edge without falsely firing content_edge_changed.
    let e0 = renderer_eval_end_frame_edges(EndFrameEdgeIn {
        content_edge: i64::MAX,
        prev_content_edge: 0,
        available: 1,
        in_module: 1,
        was_available: 0,
        was_in_module: 0,
        has_content_edge: 0,
        prev_content_in_module: 0,
        _pad0: 0,
        _pad1: 0,
    });
    assert_eq!(e0.device_lost_edge, 0);
    assert_eq!(e0.revoke_device_lost, 0);
    assert_eq!(e0.module_unload_edge, 0);
    assert_eq!(e0.content_edge_changed, 0);
    assert_eq!(e0.next_has_content_edge, 1);
    assert_eq!(e0.next_content_edge, i64::MAX);

    // Falling available edge triggers context loss once; module unload fires content edge too.
    let e1 = renderer_eval_end_frame_edges(EndFrameEdgeIn {
        content_edge: i64::MAX,
        prev_content_edge: e0.next_content_edge,
        available: 0,
        in_module: 0,
        was_available: e0.next_was_available,
        was_in_module: e0.next_was_in_module,
        has_content_edge: e0.next_has_content_edge,
        prev_content_in_module: e0.next_content_in_module,
        _pad0: 0,
        _pad1: 0,
    });
    assert_eq!(e1.device_lost_edge, 1);
    assert_eq!(e1.revoke_device_lost, 1);
    assert_eq!(e1.module_unload_edge, 1);
    assert_eq!(e1.content_edge_changed, 1);

    // Subsequent lost frame keeps revoking but does NOT re-fire device_lost_edge.
    let e2 = renderer_eval_end_frame_edges(EndFrameEdgeIn {
        content_edge: i64::MAX,
        prev_content_edge: e1.next_content_edge,
        available: 0,
        in_module: 0,
        was_available: e1.next_was_available,
        was_in_module: e1.next_was_in_module,
        has_content_edge: e1.next_has_content_edge,
        prev_content_in_module: e1.next_content_in_module,
        _pad0: 0,
        _pad1: 0,
    });
    assert_eq!(e2.device_lost_edge, 0);
    assert_eq!(e2.revoke_device_lost, 1);
    assert_eq!(e2.module_unload_edge, 0);
    assert_eq!(e2.content_edge_changed, 0);
}

#[test]
fn period_cadence_first_120_then_900_and_safe_div() {
    let mut frames = 0i32;
    let mut logged = false;
    for i in 1..=RENDERER_FIRST_LOG_AT {
        let out = renderer_period_cadence_step(frames, logged);
        if i < RENDERER_FIRST_LOG_AT {
            assert_eq!(out.should_report, 0);
            assert_eq!(out.next_frames, i);
            assert_eq!(out.next_logged_once, 0);
        } else {
            assert_eq!(out.should_report, 1);
            assert_eq!(out.report_frames, RENDERER_FIRST_LOG_AT);
            assert_eq!(out.next_frames, 0);
            assert_eq!(out.next_logged_once, 1);
        }
        frames = out.next_frames;
        logged = out.next_logged_once != 0;
    }
    for i in 1..=RENDERER_LOG_EVERY {
        let out = renderer_period_cadence_step(frames, logged);
        if i < RENDERER_LOG_EVERY {
            assert_eq!(out.should_report, 0);
            assert_eq!(out.next_frames, i);
        } else {
            assert_eq!(out.should_report, 1);
            assert_eq!(out.report_frames, RENDERER_LOG_EVERY);
            assert_eq!(out.next_frames, 0);
        }
        frames = out.next_frames;
        logged = out.next_logged_once != 0;
    }

    // Overflow & negative safety.
    let ov = renderer_period_cadence_step(i32::MAX, true);
    assert_eq!(ov.should_report, 1);
    assert_eq!(ov.report_frames, i32::MAX);
    let neg = renderer_period_cadence_step(-100, false);
    assert_eq!(neg.should_report, 0);
    assert_eq!(neg.next_frames, 1);

    // Div-by-zero guards.
    assert_eq!(renderer_safe_div_i64(100, 0), 0);
    assert_eq!(renderer_safe_div_i64(100, -5), 0);
    assert_eq!(renderer_safe_div_i64(100, 4), 25);
    assert_eq!(renderer_per_frame_rate(1000, 0), 0.0);
    assert_eq!(renderer_per_frame_rate(1000, -3), 0.0);
    assert_eq!(renderer_draws_per_batch(500, 0), 0.0);
    assert_eq!(renderer_draws_per_batch(500, 10), 50.0);
}

#[test]
fn bench_state_machine_metrics_and_nan_safe_top_savings() {
    assert!(bench_arm_valid(44, RENDERER_BENCH_SETTLE, RENDERER_BENCH_MEASURE));
    assert!(!bench_arm_valid(0, 45, 150));
    assert!(!bench_arm_valid(65, 45, 150));
    assert!(!bench_arm_valid(5, 0, 150));
    assert!(!bench_arm_valid(5, i32::MAX, 10));

    // Walk 2-step run (settle=2, measure=3).
    let mut step = 0;
    let mut frame = 0;
    let mut active = true;
    let v1 = bench_tick_step(active, step, 2, frame, 2, 3);
    assert_eq!(v1.action, BENCH_ACT_SETTLING);
    frame = v1.next_frame;
    let v2 = bench_tick_step(active, step, 2, frame, 2, 3);
    assert_eq!(v2.action, BENCH_ACT_BEGIN_MEASURE);
    frame = v2.next_frame;
    let v3 = bench_tick_step(active, step, 2, frame, 2, 3);
    assert_eq!(v3.action, BENCH_ACT_MEASURING);
    frame = v3.next_frame;
    let v4 = bench_tick_step(active, step, 2, frame, 2, 3);
    assert_eq!(v4.action, BENCH_ACT_MEASURING);
    frame = v4.next_frame;
    let v5 = bench_tick_step(active, step, 2, frame, 2, 3);
    assert_eq!(v5.action, BENCH_ACT_LOG_AND_NEXT);
    assert_eq!((v5.completed_step, v5.next_step, v5.next_frame), (0, 1, 0));

    // Step 1 finishes cleanly.
    step = v5.next_step;
    frame = v5.next_frame;
    for _ in 0..4 {
        let vx = bench_tick_step(active, step, 2, frame, 2, 3);
        frame = vx.next_frame;
    }
    let vend = bench_tick_step(active, step, 2, frame, 2, 3);
    assert_eq!(vend.action, BENCH_ACT_LOG_AND_FINISH);
    assert_eq!((vend.completed_step, vend.next_step, vend.next_active), (1, 2, 0));
    active = vend.next_active != 0;
    assert_eq!(bench_tick_step(active, step, 2, frame, 2, 3).action, BENCH_ACT_IDLE);

    // Zero elapsed ticks / zero frequency never produce Inf/NaN fps.
    let m0 = bench_compute_metrics(v5, 1000, 1000, 1_000_000, 150, 16.0, 0, 0, 0, 0);
    assert_eq!(m0.frame_ms, 0.0);
    assert_eq!(m0.fps, 0.0);
    let m_bad = bench_compute_metrics(v5, 1000, 500, 0, 150, 16.0, 0, 0, 0, 0);
    assert_eq!(m_bad.frame_ms, 0.0);
    assert_eq!(m_bad.fps, 0.0);

    // Top savings ignores NaN, Inf, index 0 (baseline), and values >= -0.05, without mutating input.
    let saved = [-9.0, f64::NAN, -0.04, -1.25, f64::NEG_INFINITY, -3.50, -0.50, -2.00];
    let top = bench_top_savings(&saved, saved.len());
    assert_eq!(top.count, 3);
    assert_eq!((top.idx0, top.idx1, top.idx2), (5, 7, 3));
    assert!((top.val0 - (-3.50)).abs() < 1e-9);
    assert!((top.val1 - (-2.00)).abs() < 1e-9);
    assert!((top.val2 - (-1.25)).abs() < 1e-9);
}

#[test]
fn screen_owner_present_target_extents_vram_and_probe() {
    assert!(screen_owner_owned(true, true, true));
    assert!(!screen_owner_owned(true, false, true));
    assert_eq!(screen_owner_clear_action(true, false, 0, 0), CLEAR_ACT_SWALLOW);
    assert_eq!(screen_owner_clear_action(true, true, 0, 0), CLEAR_ACT_PASS);
    assert_eq!(screen_owner_clear_action(true, false, 7, 0), CLEAR_ACT_PASS);

    let inv = present_target_plan_ensure(0, 0, 0, 1080);
    assert_eq!(inv.action, PRESENT_ACT_INVALID);
    let rsz = present_target_plan_ensure(0, 0, 99_999, 1080);
    assert_eq!(rsz.action, PRESENT_ACT_RESIZE);
    assert_eq!((rsz.clamped_w, rsz.clamped_h), (RENDERER_MAX_TARGET_EXTENT, 1080));
    let noop = present_target_plan_ensure(RENDERER_MAX_TARGET_EXTENT, 1080, 99_999, 1080);
    assert_eq!(noop.action, PRESENT_ACT_NOOP);

    let ext = renderer_resolve_target_extents(0, 0, 1920, 1080, true);
    assert_eq!((ext.valid, ext.width, ext.height, ext.pixels), (1, 1920, 1080, 1920 * 1080));
    let no_ext = renderer_resolve_target_extents(-1, 1080, 0, 0, false);
    assert_eq!((no_ext.valid, no_ext.pixels), (0, 0));
    assert_eq!(renderer_viewport_pixels(100_000, 100_000), i32::MAX);
    assert_eq!(renderer_viewport_pixels(-10, 100), 0);

    // Scale clamping rejects NaN/Inf/zero/huge.
    assert_eq!(renderer_scale_render_size(1000, f32::NAN), 1000);
    assert_eq!(renderer_scale_render_size(1000, 0.01), 250);
    assert_eq!(renderer_scale_render_size(1000, 5.0), 2000);
    assert_eq!(renderer_scale_render_size(0, 0.5), 1);

    // Coverage rect clamping.
    let rc = renderer_clamp_coverage_rect(0, 0, 1920, 1080, -10, 10, 2000, 500);
    assert_eq!((rc.x, rc.y, rc.w, rc.h), (0, 10, 1920, 490));
    let rc_empty = renderer_clamp_coverage_rect(0, 0, 0, 1080, 0, 0, 10, 10);
    assert_eq!((rc_empty.w, rc_empty.h), (0, 0));

    // VRAM negative / overflow guards.
    assert_eq!(renderer_vram_kib(-4096), 0);
    assert_eq!(renderer_vram_free_kib(100, 500), 0);
    assert_eq!(renderer_vram_free_kib(1024 * 1024, 0), 1024);
    assert_eq!(renderer_vram_cadence_step(false, 0).should_sample, 1);
    assert_eq!(renderer_vram_cadence_step(true, 0).should_sample, 0);
    assert_eq!(renderer_vram_cadence_step(true, RENDERER_VRAM_SAMPLE_EVERY - 1).should_sample, 1);

    // Probe light settle never latches NaN.
    let p_nan = renderer_probe_light_settle(f32::NAN, 0.5, 0.5, 0.2, 0.2, 0.2, true);
    assert_eq!((p_nan.settled, p_nan.sanitized), (0, 1));
    assert!((p_nan.next_x - 0.2).abs() < 1e-6);
    let p_ok = renderer_probe_light_settle(0.2, 0.2, 0.2, p_nan.next_x, p_nan.next_y, p_nan.next_z, false);
    assert_eq!((p_ok.settled, p_ok.sanitized), (1, 0));
}

#[test]
fn stale_audit_rsp_shim_and_acoustic_invariants() {
    assert_eq!(stale_audit_tick_step(0, 5).should_audit, 0);
    let st1 = stale_audit_tick_step(10, 9);
    assert_eq!((st1.should_audit, st1.next_frame), (1, 10));
    let st_ov = stale_audit_tick_step(1, i64::MAX);
    assert_eq!((st_ov.should_audit, st_ov.next_frame), (1, 1));

    assert_eq!(stale_audit_mirror_limit(-5, 100, 100), 0);
    assert_eq!(stale_audit_mirror_limit(200, 100, 80), 80);
    assert!(stale_audit_slot_in_bounds(0, 80));
    assert!(!stale_audit_slot_in_bounds(-1, 80));
    assert!(!stale_audit_slot_in_bounds(80, 80));
    assert!(!stale_audit_floats_differ(f32::NAN, f32::NAN));
    assert!(stale_audit_floats_differ(f32::NAN, 1.0));
    assert!(stale_audit_should_log_slot(false, RENDERER_STALE_AUDIT_NAMED));
    assert!(!stale_audit_should_log_slot(false, RENDERER_STALE_AUDIT_NAMED + 1));

    assert!(rsp_shim_invariants_ok(RENDERER_RSP_SWALLOW_PRIORITY, 10, 4, 5));
    assert!(!rsp_shim_invariants_ok(10, 10, 4, 5));
    assert!(!rsp_shim_invariants_ok(20, 10, 4, 4));
    assert_eq!(rsp_shim_draw_action(true, false), RSP_ACT_SWALLOW);
    assert_eq!(rsp_shim_draw_action(true, true), RSP_ACT_PASS);
    assert_eq!(rsp_shim_draw_action(false, false), RSP_ACT_PASS);

    let rp0 = rsp_shim_period_step(0, 9000, 0, 5, 2);
    assert_eq!(rp0.should_report, 0);
    let rp1 = rsp_shim_period_step((RENDERER_LOG_EVERY - 1) as i64, 9000, 3, 5, 2);
    assert_eq!(rp1.should_report, 1);
    assert_eq!(rp1.frames, RENDERER_LOG_EVERY as i64);
    assert_eq!(rp1.swallowed_per_frame, 10);
    assert_eq!(rp1.passed, 3);
    assert_eq!(rp1.borrowed_delta, 3);

    // Acoustic NaN triangle rejection!
    assert!(!acoustic_tri_passes(f32::NAN, 0.01));
    assert!(!acoustic_tri_passes(f32::INFINITY, 0.01));
    assert!(!acoustic_tri_passes(0.005, 0.01));
    assert!(acoustic_tri_passes(0.02, 0.01));
    assert!(acoustic_tri_passes(0.0, f32::NAN));
}
