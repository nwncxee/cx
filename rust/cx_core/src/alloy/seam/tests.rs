use super::*;

#[test]
fn frame_clock_monotonic_and_saturates_without_wrap() {
    assert_eq!(advance_frame(0), 1);
    assert_eq!(advance_frame(u64::MAX - 1), u64::MAX);
    assert_eq!(advance_frame(u64::MAX), u64::MAX);

    assert_eq!(advance_frame_u32(0), 1);
    assert_eq!(advance_frame_u32(u32::MAX - 1), u32::MAX);
    assert_eq!(advance_frame_u32(u32::MAX), u32::MAX);
}

#[test]
fn quarantine_elapsed_boundary_off_by_one_and_no_wrap_uaf() {
    assert!(!quarantine_elapsed_u32(100, 100));
    assert!(!quarantine_elapsed_u32(100 + QUARANTINE_FRAMES - 1, 100));
    assert!(quarantine_elapsed_u32(100 + QUARANTINE_FRAMES, 100));
    assert!(quarantine_elapsed_u32(100 + QUARANTINE_FRAMES + 1, 100));
    // Regressed / wrapped frame must NEVER look elapsed (fixes C# uint wrap UAF!).
    assert!(!quarantine_elapsed_u32(0, 1));
    assert!(!quarantine_elapsed_u32(50, u32::MAX));
    assert!(!quarantine_elapsed(10, 20, 0));
    assert!(quarantine_elapsed(20, 20, 0));
}

#[test]
fn ring_never_reuses_or_evicts_prematurely_and_resets_cleanly_on_drop() {
    let mut ring = QuarantineRing::new();
    // Fill ring at frame 10.
    for k in 0..RING_SIZE {
        let res = ring.push_or_evict(0x1000 + k * 16, 10);
        assert_eq!(res.action, SHELL_RETIRE_RING);
        assert_eq!(res.evicted_shell, 0);
    }
    assert_eq!(ring.live, RING_SIZE);

    // One frame before quarantine expiry: reuse refused, push overflows instead of evicting!
    let r_early = ring.try_reuse(10 + QUARANTINE_FRAMES - 1);
    assert_eq!(r_early.reused, 0);
    assert_eq!(r_early.shell, 0);
    let p_early = ring.push_or_evict(0xDEAD_0000, 10 + QUARANTINE_FRAMES - 1);
    assert_eq!(p_early.action, SHELL_RETIRE_OVERFLOW);
    assert_eq!(p_early.evicted_shell, 0);
    assert_eq!(ring.live, RING_SIZE);

    // Exactly at quarantine expiry: reuse returns oldest shell (0x1000).
    let r_ok = ring.try_reuse(10 + QUARANTINE_FRAMES);
    assert_eq!(r_ok.reused, 1);
    assert_eq!(r_ok.shell, 0x1000);
    assert_eq!(r_ok.retired_at, 10);
    assert_eq!(ring.live, RING_SIZE - 1);

    // Refill one slot, then push another at expiry: evicts second oldest (0x1010).
    let p_refill = ring.push_or_evict(0x2000_0000, 10 + QUARANTINE_FRAMES);
    assert_eq!(p_refill.action, SHELL_RETIRE_RING);
    assert_eq!(ring.live, RING_SIZE);

    let p_evict = ring.push_or_evict(0x2000_0010, 10 + QUARANTINE_FRAMES);
    assert_eq!(p_evict.action, SHELL_RETIRE_EVICTED_AND_RING);
    assert_eq!(p_evict.evicted_shell, 0x1010);
    assert_eq!(p_evict.evicted_retired_at, 10);
    assert_eq!(ring.live, RING_SIZE);

    // Drain everything via pop_any: must leave head == 0 && tail == 0 (no C# DropAll skew!).
    let mut popped = 0;
    while ring.live > 0 {
        let e = ring.pop_any();
        assert_ne!(e.shell, 0);
        popped += 1;
    }
    assert_eq!(popped, RING_SIZE);
    assert_eq!(ring.head, 0);
    assert_eq!(ring.tail, 0);
    assert_eq!(ring.pop_any().shell, 0);
}

#[test]
fn retire_policy_prevents_double_retire_bad_kind_and_holds_gui_and_unmarked() {
    assert_eq!(
        retire_shell_policy(STATE_RETIRED, FACADE_KIND_OBJECT, SCENE_IN_WORLD),
        SHELL_RETIRE_IGNORED
    );
    assert_eq!(
        retire_shell_policy(STATE_NONE, FACADE_KIND_OBJECT, SCENE_IN_WORLD),
        SHELL_RETIRE_IGNORED
    );
    assert_eq!(
        retire_shell_policy(STATE_LIVE, 4, SCENE_IN_WORLD),
        SHELL_RETIRE_IGNORED
    );
    assert_eq!(
        retire_shell_policy(STATE_LIVE, FACADE_KIND_OBJECT, SCENE_NONE),
        SHELL_RETIRE_HELD
    );
    assert_eq!(
        retire_shell_policy(STATE_LIVE, FACADE_KIND_OBJECT, SCENE_IN_GUI),
        SHELL_RETIRE_HELD
    );
    assert_eq!(
        retire_shell_policy(
            STATE_LIVE,
            FACADE_KIND_OBJECT,
            SCENE_IN_GUI | SCENE_IN_WORLD
        ),
        SHELL_RETIRE_HELD
    );
    assert_eq!(
        retire_shell_policy(STATE_LIVE, FACADE_KIND_OBJECT, SCENE_IN_WORLD),
        SHELL_RETIRE_RING
    );
    assert!(is_unmarked_shell(FACADE_KIND_OBJECT, SCENE_NONE));
    assert!(!is_unmarked_shell(FACADE_KIND_SCENE, SCENE_NONE));
    assert_eq!(retire_part_policy(SCENE_IN_GUI), PART_RETIRE_HOLD);
    assert_eq!(retire_part_policy(SCENE_IN_WORLD), PART_RETIRE_QUARANTINE);
}

#[test]
fn held_runaway_crossings_first_report_and_dangler_key() {
    assert!(!held_runaway(2048));
    assert!(!held_runaway(4095));
    assert!(held_runaway(4096));
    assert!(!held_runaway(6000));
    assert!(held_runaway(8192));
    assert!(held_runaway(1 << 20));

    assert!(!crosses_scene_boundary(SCENE_NONE, true));
    assert!(!crosses_scene_boundary(SCENE_NONE, false));
    assert!(crosses_scene_boundary(SCENE_IN_WORLD, false));
    assert!(crosses_scene_boundary(SCENE_IN_GUI, true));
    assert!(!crosses_scene_boundary(SCENE_IN_WORLD, true));
    assert!(!crosses_scene_boundary(SCENE_IN_GUI, false));

    let f1 = first_report_bit(0, 25);
    assert_eq!(f1.is_first, 1);
    let f2 = first_report_bit(f1.new_mask, 25);
    assert_eq!(f2.is_first, 0);
    assert_eq!(f2.new_mask, f1.new_mask);
    // Unnamed (-1) maps safely to bit 31 without UB.
    let fu = first_report_bit(0, SEAM_SLOT_UNNAMED);
    assert_eq!(fu.is_first, 1);
    assert_eq!(fu.new_mask, 1u32 << 31);

    // Collision-free dangler key for logical == -1 vs distinct callers.
    assert_ne!(dangler_key(1, 2, -1), dangler_key(1, 3, -1));
    assert_ne!(dangler_key(1, 0, -1), dangler_key(1, 0xFFFF, 0));
}

#[test]
fn vtable_validation_point_bit_registry_and_boot_verdict() {
    assert_eq!(validate_table_slots(&[0, 1, 278]), -1);
    assert_eq!(validate_table_slots(&[0, -1, 5]), 1);
    assert_eq!(validate_table_slots(&[0, 279]), 1);

    let counts = [94, 88, 41, 143, 52, 94];
    assert_eq!(vtable_live_slot_total(&counts), 512);
    assert_eq!(vtable_layout_words(&counts), 2 * (12 + 512));

    let ok_pt = point_bit_check(0x1010, 0x1000, 128, 1);
    assert_eq!(ok_pt.valid, 1);
    assert_eq!(ok_pt.word_index, 0);
    assert_eq!(ok_pt.bit_mask, 1u64 << 2);
    // Misaligned or out-of-range vptrs refused.
    assert_eq!(point_bit_check(0x1004, 0x1000, 128, 1).valid, 0);
    assert_eq!(point_bit_check(0x1080, 0x1000, 128, 1).valid, 0);
    assert_eq!(point_bit_check(0x0FF8, 0x1000, 128, 1).valid, 0);
    assert_eq!(point_bit_check(0x1010, 0, 128, 1).valid, 0);

    assert_eq!(registry_check_slot(-1, 0, 0x100), REG_ERR_BAD_SLOT);
    assert_eq!(registry_check_slot(279, 0, 0x100), REG_ERR_BAD_SLOT);
    assert_eq!(registry_check_slot(5, 0, 0), REG_ERR_NULL_IMPL);
    assert_eq!(registry_check_slot(5, 0x100, 0x200), REG_ERR_CONFLICT);
    assert_eq!(registry_check_slot(5, 0x100, 0x100), REG_OK);
    assert_eq!(registry_check_slot(5, 0, 0x100), REG_OK);

    assert_eq!(registry_check_replace(0, 0x100, false), REG_ERR_BAD_SYMBOL);
    assert_eq!(registry_check_replace(10, 0, false), REG_ERR_NULL_IMPL);
    assert_eq!(registry_check_replace(10, 0x100, true), REG_ERR_CONFLICT);
    assert_eq!(registry_check_replace(10, 0x100, false), REG_OK);

    let ready = factory_readiness_verdict(true, true, true, true, true);
    assert_eq!(ready.ready, 1);
    assert_eq!(ready.missing_mask, BOOT_READY);
    assert_eq!(ready.missing_count, 0);

    let partial = factory_readiness_verdict(true, true, false, false, true);
    assert_eq!(partial.ready, 0);
    assert_eq!(partial.missing_mask, BOOT_MISSING_STRING | BOOT_MISSING_SCENE);
    assert_eq!(partial.missing_count, 2);
}

#[test]
fn part_slot_range_and_hit_helpers_handle_boundaries_and_overflow() {
    assert_eq!(part_get_world_slot_from_offset(0x20), 4); // Linux
    assert_eq!(part_get_world_slot_from_offset(0x18), 3); // Windows
    assert_eq!(part_get_world_slot_from_offset(0), -1); // Destructor / unresolved
    assert_eq!(part_get_world_slot_from_offset(0x24), -1); // Misaligned!
    assert_eq!(part_get_world_slot_from_offset(16 * 8), -1); // Out of range

    assert!(part_in_range(10, 10, 5));
    assert!(part_in_range(14, 10, 5));
    assert!(!part_in_range(15, 10, 5));
    assert!(!part_in_range(9, 10, 5));
    // Overflow-safe near i32::MAX!
    assert!(part_in_range(i32::MAX, i32::MAX - 2, 10));
    assert!(!part_in_range(0, i32::MAX - 2, 10));

    assert_eq!(next_ignore_cap(0, 10), 64);
    assert_eq!(next_ignore_cap(64, 65), 128);
    assert_eq!(next_ignore_cap(64, HIT_IGNORE_MAX_CAP), HIT_IGNORE_MAX_CAP);
    assert_eq!(next_ignore_cap(64, HIT_IGNORE_MAX_CAP + 1), 0);
    assert_eq!(next_ignore_cap(64, usize::MAX), 0);

    let c_ok = hit_ignore_bit_coords(65, 2);
    assert_eq!(c_ok.valid, 1);
    assert_eq!(c_ok.word, 1);
    assert_eq!(c_ok.mask, 2);
    assert_eq!(hit_ignore_bit_coords(-1, 2).valid, 0);
    assert_eq!(hit_ignore_bit_coords(128, 2).valid, 0);

    assert!(hit_memo_can_use(0, 512));
    assert!(!hit_memo_can_use(1, 0));
    assert!(!hit_memo_can_use(0, 513));
    assert_eq!(hit_memo_next_slot(3), 0);
    assert_eq!(hit_memo_buf_cap(usize::MAX, 10), HIT_MEMO_MAX_IGNORE);
    assert_eq!(hit_memo_buf_cap(0, 10), 64);
}

#[test]
fn float_bounds_hit_and_visual_xform_guards() {
    assert!(!aabb_is_degenerate([0.0, 0.0, 0.0], [1.0, 2.0, 3.0]));
    assert!(aabb_is_degenerate([1.0, 0.0, 0.0], [1.0, 2.0, 3.0]));
    assert!(aabb_is_degenerate([f32::NAN, 0.0, 0.0], [1.0, 2.0, 3.0]));

    assert_eq!(aabb_surface_area([0.0, 0.0, 0.0], [2.0, 3.0, 4.0]), 52.0);
    assert_eq!(aabb_surface_area([2.0, 0.0, 0.0], [1.0, 3.0, 4.0]), 0.0);
    assert_eq!(aabb_surface_area([f32::NAN, 0.0, 0.0], [1.0, 1.0, 1.0]), 0.0);

    assert!(hit_ray_is_valid([0.0, 0.0, 0.0], [1.0, 2.0, 3.0]));
    assert!(!hit_ray_is_valid([f32::INFINITY, 0.0, 0.0], [1.0, 2.0, 3.0]));

    assert_eq!(visual_xform_sanitize_scale(2.5), 2.5);
    assert_eq!(visual_xform_sanitize_scale(f32::NAN), 1.0);
    assert_eq!(visual_xform_sanitize_scale(f32::INFINITY), 1.0);

    let ang_nan = visual_xform_angles(f32::NAN, 0.0, 0.0);
    assert_eq!(ang_nan.non_zero, 0);
    assert_eq!(ang_nan.x, 0.0);

    // Identity rotation + translation + scale + NaN-safe lerp check.
    let lerped = [2.0, 1.0, 1.0, 0.0, 0.5, 0.0, 1.0, 2.0, 3.0];
    let target = [2.0, 1.0, 1.0, 0.0, 1.0, 0.0, 1.0, 2.0, 3.0];
    let adj = visual_xform_adjust_step([10.0, 20.0, 30.0], [0.0, 0.0, 0.0, 1.0], 3.0, &lerped, &target);
    assert_eq!(adj.pos_x, 11.0);
    assert_eq!(adj.pos_y, 22.0);
    assert_eq!(adj.pos_z, 33.0);
    assert_eq!(adj.scale, 6.0);
    assert_eq!(adj.has_rot, 1);
    assert_eq!(adj.rot_y, 0.5);
    assert_eq!(adj.lerping, 1);

    // NaN in lerp endpoints must NOT stick `lerping` true or poison `scale`.
    let nan_arr = [f32::NAN; 9];
    let adj_nan = visual_xform_adjust_step([1.0, 2.0, 3.0], [0.0, 0.0, 0.0, 1.0], 2.0, &nan_arr, &nan_arr);
    assert_eq!(adj_nan.lerping, 0);
    assert_eq!(adj_nan.has_rot, 0);
    assert_eq!(adj_nan.scale, 2.0);
    assert_eq!((adj_nan.pos_x, adj_nan.pos_y, adj_nan.pos_z), (1.0, 2.0, 3.0));
}

#[test]
fn quarantine_ring_multi_lap_fifo_wraparound_and_drop_all_reuse() {
    let mut ring = new_quarantine_ring();
    // Fill first lap with strictly increasing timestamps.
    for i in 0..RING_SIZE {
        let r = ring.push_or_evict(0x1000 + i * 8, i as u32);
        assert_eq!(r.action, SHELL_RETIRE_RING);
        assert_eq!(ring.live, i + 1);
    }
    // Drive 3 full laps (3 * RING_SIZE) via eviction when elapsed, asserting strict FIFO order.
    for lap in 0..(3 * RING_SIZE) {
        let expected_evict = 0x1000 + lap * 8;
        let push_shell = 0x1000 + (RING_SIZE + lap) * 8;
        let head_ts = ring.entries[ring.head].retired_at;
        let now = head_ts + QUARANTINE_FRAMES;
        // One frame too early -> overflow, ring untouched!
        let early = ring.push_or_evict(push_shell, now - 1);
        assert_eq!(early.action, SHELL_RETIRE_OVERFLOW);
        assert_eq!(early.evicted_shell, 0);
        // At exact quarantine boundary -> evicts oldest FIFO entry!
        let ok = ring.push_or_evict(push_shell, now);
        assert_eq!(ok.action, SHELL_RETIRE_EVICTED_AND_RING);
        assert_eq!(ok.evicted_shell, expected_evict);
        assert_eq!(ring.live, RING_SIZE);
    }
    // Interleave reuse + refill across wrap boundary.
    let base_idx = 3 * RING_SIZE;
    let reuse_now = ring.entries[ring.head].retired_at + QUARANTINE_FRAMES;
    let reused = ring.try_reuse(reuse_now);
    assert_eq!(reused.reused, 1);
    assert_eq!(reused.shell, 0x1000 + base_idx * 8);
    assert_eq!(ring.live, RING_SIZE - 1);
    // Drain all remaining entries and confirm exact count & post-drop clean reuse.
    let mut drained = 0usize;
    let mut prev_shell = reused.shell;
    loop {
        let e = ring.pop_any();
        if e.shell == 0 {
            break;
        }
        assert_eq!(e.shell, prev_shell + 8);
        prev_shell = e.shell;
        drained += 1;
    }
    assert_eq!(drained, RING_SIZE - 1);
    assert_eq!((ring.live, ring.head, ring.tail), (0, 0, 0));
    // Ring works cleanly after DropAll.
    let after = ring.push_or_evict(0xDEAD_BEEF, 99_999);
    assert_eq!(after.action, SHELL_RETIRE_RING);
    assert_eq!(ring.live, 1);
    assert_eq!(ring.pop_any().shell, 0xDEAD_BEEF);
}

#[test]
fn seam_numerical_and_integer_extremes() {
    // Huge AABB overflowing area to +Inf must clamp/return 0.0, not +Inf/NaN.
    assert_eq!(aabb_surface_area([-1e20, -1e20, -1e20], [1e20, 1e20, 1e20]), 0.0);
    assert!(aabb_is_degenerate([-2e38, 0.0, 0.0], [2e38, 1.0, 1.0]));
    // Scale overflow in VisualXform preserves previous scale instead of Inf.
    let lerped = [2.0, 1.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
    let adj_ovf = visual_xform_adjust_step([0.0; 3], [0.0, 0.0, 0.0, 1.0], f32::MAX, &lerped, &lerped);
    assert!(adj_ovf.scale.is_finite());
    // Integer wrapping / boundaries on point_bit_check, first_report_bit, dangler_key.
    assert_eq!(point_bit_check(usize::MAX - 16, usize::MAX - 8, 64, 8).valid, 0);
    assert_eq!(point_bit_check(usize::MAX, 16, 64, 8).valid, 0);
    assert_eq!(point_bit_check(usize::MAX - 8, usize::MAX - 16, 64, 8).valid, 1);
    let fr_min = first_report_bit(0, i32::MIN);
    assert_eq!(fr_min.is_first, 1);
    assert_ne!(fr_min.new_mask, 0);
    let dk = dangler_key(i32::MIN, i32::MAX, -1);
    assert_eq!(dk & 0xFFFF, 0xFFFF);
    assert_eq!((dk >> 16) & 0xFF_FFFF, (i32::MAX as u64) & 0xFF_FFFF);
}
