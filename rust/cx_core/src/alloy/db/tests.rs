use super::*;

#[test]
fn trigger_registry_and_segment_nan_safety() {
    assert_eq!(trigger_tri_vert_count(-9), 0);
    assert_eq!(trigger_tri_vert_count(i32::MIN), 0);
    assert_eq!(trigger_tri_vert_count(0), 0);
    assert_eq!(trigger_tri_vert_count(5), 3);
    assert_eq!(trigger_tri_vert_count(9), 9);

    assert!(trigger_surface_admits(TRIGGER_SURFACE_BIT));
    assert!(!trigger_surface_admits(0));
    assert!(!trigger_surface_admits(TRIGGER_SURFACE_BIT - 1));

    let mut syn = 0i64;
    assert_eq!(trigger_next_synthetic_id(&mut syn), -1);
    assert_eq!(trigger_next_synthetic_id(&mut syn), -2);

    let mut reg = TriggerRegistry::new(2);
    assert!(!reg.upsert(0, 6, false));
    assert!(reg.upsert(0x100, -5, false));
    assert_eq!(reg.tri_verts[0], 0);
    assert!(reg.upsert(0x200, 7, true));
    assert_eq!(reg.tri_verts[1], 6);
    assert!(!reg.upsert(0x300, 3, false)); // at capacity
    assert!(reg.set_highlight(0x100, true));
    assert!(reg.remove(0x100));
    assert!(!reg.remove(0x100));
    assert_eq!(reg.ptrs.len(), 1);
    assert_eq!(reg.ptrs[0], 0x200);
    reg.clear();
    assert!(reg.ptrs.is_empty());

    // Sanitize NaN/Inf height.
    assert_eq!(trigger_sanitize_height(f32::NAN), 0.0);
    assert_eq!(trigger_sanitize_height(f32::INFINITY), 0.0);
    assert_eq!(trigger_sanitize_height(-3.5), 3.5);

    // Segment hit vs unit triangle in z=0 plane.
    let tri = [0.0f32, 0.0, 0.0, 2.0, 0.0, 0.0, 0.0, 2.0, 0.0];
    let h = trigger_segment_mesh([0.5, 0.5, 1.0], [0.5, 0.5, -1.0], &tri, 1e-4);
    assert_eq!(h.hit, 1);
    assert!((h.t - 0.5).abs() < 1e-5);
    assert!(h.hz.abs() < 1e-5);

    // Degenerate triangle & NaN endpoint must NEVER hit (fixes C# bug).
    let degen = [0.0f32, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
    assert_eq!(
        trigger_segment_mesh([0.0, 0.0, 1.0], [0.0, 0.0, -1.0], &degen, 1e-4).hit,
        0
    );
    assert_eq!(
        trigger_segment_mesh([f32::NAN, 0.5, 1.0], [0.5, 0.5, -1.0], &tri, 1e-4).hit,
        0
    );
}

#[test]
fn edit_select_bounds_and_word_navigation() {
    assert_eq!(edit_backspace_key(true), 0x08);
    assert_eq!(edit_backspace_key(false), 0x87);

    assert_eq!(edit_clear_collapsed_anchor(5, 5, 10), -1);
    assert_eq!(edit_clear_collapsed_anchor(12, 10, 10), -1);
    assert_eq!(edit_clear_collapsed_anchor(12, 5, 10), 12);
    assert_eq!(edit_clear_collapsed_anchor(3, 5, 10), 3);
    assert_eq!(edit_clear_collapsed_anchor(-1, 5, 10), -1);

    let sel = edit_selection_range(7, 2, 10);
    assert_eq!(sel.has_sel, 1);
    assert_eq!((sel.lo, sel.hi), (2, 7));
    assert_eq!(edit_selection_range(4, 4, 10).has_sel, 0);

    // Overflow-safe total & negative caret_line guard (fixes C# crashes).
    assert_eq!(edit_total_bytes(&[i32::MAX, 10]), i32::MAX);
    assert_eq!(edit_caret_at(&[4, 5], -3, 2), 2);
    assert_eq!(edit_caret_at(&[4, 5], 1, 3), 7);
    assert_eq!(edit_caret_at(&[4, 5], 99, 3), 9);

    // Locate with and without trailing newline.
    assert_eq!(edit_locate(&[4, 5], true, 9), EditLineCol { line: 2, col: 0 });
    assert_eq!(edit_locate(&[4, 5], false, 9), EditLineCol { line: 1, col: 5 });
    assert_eq!(edit_locate(&[4, 5], false, 4), EditLineCol { line: 1, col: 0 });
    assert_eq!(edit_locate(&[], false, 5), EditLineCol { line: 0, col: 0 });

    // Whitespace-delimited word navigation with OOB inputs clamped cleanly.
    let s = b"hello world_2!";
    assert_eq!(edit_word_left(s, 999), 6);
    assert_eq!(edit_word_left(s, 6), 0);
    assert_eq!(edit_word_right(s, -5), 5);
    assert_eq!(edit_word_right(s, 5), 14);
    assert_eq!(edit_word_at(s, 7), EditWordSpan { start: 6, end: 14 });
    assert_eq!(edit_word_at(b"", 0), EditWordSpan { start: 0, end: 0 });

    // Buffer doubling without overflow.
    assert_eq!(edit_next_buf_cap(SAFE_MAX_POW2_I32, SAFE_MAX_POW2_I32 + 5), i32::MAX);
}

#[test]
fn door_fade_table_area_reset_and_nan_clamp() {
    let mut t = DoorFadeTable::new(4, 32);
    let s0 = t.track(10);
    let s1 = t.track(20);
    assert_eq!((s0, s1), (0, 1));
    assert_eq!(t.lookup(10), 0);
    assert!(t.untrack(10));
    assert_eq!(t.lookup(10), usize::MAX);
    // 20 swapped down into slot 0 cleanly.
    assert_eq!(t.lookup(20), 0);

    // Area transition wipes all stale slots.
    t.reset_for_scene(42);
    assert_eq!(t.active_count, 0);
    assert_eq!(t.scene_epoch, 42);
    assert_eq!(t.lookup(20), usize::MAX);

    // DoorFade.SelfCheck Clamp precedence + NaN recovery.
    assert_eq!(door_fade_clamp(0.5, 1.5), 1.5);
    assert_eq!(door_fade_clamp(1.2, 0.25), 1.0);
    assert_eq!(door_fade_clamp(0.1, 0.25), 0.25);
    assert_eq!(door_fade_clamp(f32::NAN, 0.25), 0.25);
    assert_eq!(door_fade_clamp(f32::INFINITY, 0.25), 0.25);

    // BoxEnterFace contract.
    assert_eq!(
        door_box_enter_face(0.0, 0.0, 0.0, 2.0, 0.0, 0.0, -1.0, -1.0, -1.0, 1.0, 1.0, 1.0),
        -1
    );
    assert_eq!(
        door_box_enter_face(-2.0, 0.0, 0.0, 0.0, 0.0, 0.0, -1.0, -1.0, -1.0, 1.0, 1.0, 1.0),
        1
    );
    assert_eq!(
        door_box_enter_face(f32::NAN, 0.0, 0.0, 0.0, 0.0, 0.0, -1.0, -1.0, -1.0, 1.0, 1.0, 1.0),
        0
    );
}

#[test]
fn tile_stitch_and_hlod_overflow_guards() {
    assert_eq!(tile_orient_norm(-1), 3);
    assert_eq!(tile_orient_cos_sin(1), TileOrientCosSin { cos: 0, sin: 1 });
    assert_eq!(tile_ring_for_area(16, 16, true, 5), 5);
    assert_eq!(tile_ring_for_area(16, 16, true, 15), 5);
    assert_eq!(tile_ring_for_area(20, 8, true, 5), 3);
    assert_eq!(tile_ring_for_area(20, 20, true, 2), 2);
    assert_eq!(tile_ring_for_area(20, 20, false, 7), 0);

    // Fixes C# i32::MIN signed negation overflow!
    assert!(tile_past_ring(i32::MIN, 0, 8, 8, 5));
    assert!(tile_past_ring(i32::MAX, 0, 0, 0, 5));
    assert!(!tile_past_ring(-5, 0, 8, 8, 5));
    assert!(tile_past_ring(-6, 0, 8, 8, 5));
    assert!(!tile_past_ring(12, 0, 8, 8, 5));
    assert!(tile_past_ring(13, 0, 8, 8, 5));

    assert_eq!(tile_cell_from_pos(f32::NAN, 5.0).valid, 0);
    let c = tile_cell_from_pos(-0.1, 10.1);
    assert_eq!((c.valid, c.gx, c.gy), (1, -1, 1));
    // A tile centre names its own cell; a point on a grid line names the lower one, on both axes.
    let centre = tile_cell_from_pos(245.0, 135.0);
    assert_eq!((centre.gx, centre.gy), (24, 13));
    let corner = tile_cell_from_pos(240.0, 130.0);
    assert_eq!((corner.gx, corner.gy), (23, 12));
    let origin = tile_cell_from_pos(0.0, -10.0);
    assert_eq!((origin.gx, origin.gy), (-1, -2));
    let edge = tile_cell_from_pos(240.0, 135.0);
    assert_eq!((edge.gx, edge.gy), (23, 13));

    // Stitch bounds & overflow checks.
    assert_eq!(stitch_neighbor_coord(i32::MAX, 0, 1, 0).valid, 0);
    assert!(!stitch_validate_tri_indices(0, 1, 5, 5));
    assert!(stitch_validate_tri_indices(0, 1, 4, 5));
    assert!(!stitch_validate_index_buffer(&[0, 1, 2, 3], 4));
    assert!(stitch_validate_index_buffer(&[0, 1, 2], 4));

    // HLOD tag round-trip & NextCap overflow fix (no infinite loop!).
    let bits = hlod_tag_encode_bits(-12, 34, 2);
    let dec = hlod_tag_decode_bits(bits);
    assert_eq!((dec.valid, dec.mode, dec.cx, dec.cy), (1, 2, -12, 34));
    assert_eq!(hlod_tag_decode_bits(0).valid, 0);

    assert_eq!(hlod_next_cap(-4, 10), 16);
    assert_eq!(hlod_next_cap(16, SAFE_MAX_POW2_I32 + 17), SAFE_MAX_POW2_I32 + 17);
    assert!(!hlod_bucket_can_add(65_000, 1, 100, 1));
    assert!(!hlod_bucket_can_add(10, 10, i32::MAX / 3, 1));

    let mut st = HlodSettleState {
        last_static_gen: 1,
        stable_frames: 0,
        built_for_gen: -1,
    };
    for _ in 0..19 {
        assert_eq!(hlod_settle_step(&mut st, 1, true).should_build, 0);
    }
    assert_eq!(hlod_settle_step(&mut st, 1, true).should_build, 1);
    assert_eq!(hlod_settle_step(&mut st, 1, true).should_build, 0);
    assert_eq!(hlod_settle_step(&mut st, 1, false).should_clear, 1);
}

#[test]
fn db_lights_static_bit128_and_nan_rejection() {
    // CxLightIsStatic / bit 128 round-trip for dynamic, ambient, and static sets.
    let dyn_w = light_pack_slot_word(5, false, false, -1);
    assert!(!light_is_static_word(dyn_w));
    let d0 = light_decode_slot_word(dyn_w);
    assert_eq!((d0.is_static, d0.is_ambient, d0.slot, d0.set_index), (0, 0, 5, -1));

    let amb_w = light_pack_slot_word(-1, true, true, 3);
    assert!(!light_is_static_word(amb_w));
    let d1 = light_decode_slot_word(amb_w);
    assert_eq!((d1.is_static, d1.is_ambient, d1.slot), (0, 1, -2));

    let st_w = light_pack_slot_word(7, true, false, 4);
    assert!(light_is_static_word(st_w));
    let d2 = light_decode_slot_word(st_w);
    assert_eq!((d2.is_static, d2.is_ambient, d2.slot, d2.set_index), (1, 0, 7, 4));

    // NaN light rejection (fixes C# admission bug).
    assert_eq!(light_classify_admit(true, f32::NAN, 1.0, 1.0, 1.0, 1.0, 500.0), LIGHT_ADMIT_REJECT);
    assert_eq!(light_classify_admit(true, 10.0, f32::NAN, 1.0, 1.0, 1.0, 500.0), LIGHT_ADMIT_REJECT);
    assert_eq!(light_classify_admit(true, 600.0, 1.0, 1.0, 1.0, 1.0, 500.0), LIGHT_ADMIT_DIR);
    assert_eq!(light_classify_admit(true, 10.0, 1.0, 1.0, 0.0, 0.0, 500.0), LIGHT_ADMIT_LOCAL);
    assert_eq!(light_area_term_clamp(f32::NAN), 0.0);

    // Overbright Adjust contract.
    let adj = light_adjust(10.0, 1.0, 1.0, 0.0, 2.0, 1.0, 0.5);
    assert!((adj.adj_radius - 20.0).abs() < 1e-5);
    assert!((adj.r - 1.0).abs() < 1e-5);
    assert!((adj.g - 0.5).abs() < 1e-5);
    assert!((adj.b - 0.25).abs() < 1e-5);
}

#[test]
fn text_slot_pool_permutation_and_overflow_guards() {
    let mut pool = TextSlotPool::new(4);
    let h1 = pool.alloc();
    let h2 = pool.alloc();
    let h3 = pool.alloc();
    assert_eq!(pool.alloc(), 0); // slot 0 is null, so 3 usable slots
    assert!(pool.valid(h1));
    assert!(pool.free(h2));
    assert!(!pool.free(h2)); // double-free rejected
    let h2_new = pool.alloc();
    assert_ne!(h2_new, 0);
    assert_ne!(h2_new, h2); // ABA prevented
    assert!(!pool.valid(h2));
    assert!(pool.valid(h2_new));
    assert!(pool.valid(h1) && pool.valid(h3));

    // Atomic permutation validation rejects duplicates before mutating anything.
    let mut scratch = [0u8; 4];
    let dup = text_validate_permutation(&[2, 2, 1], &mut scratch);
    assert_eq!((dup.valid, dup.moved), (0, 0));
    let ok = text_validate_permutation(&[3, 1, 2], &mut scratch);
    assert_eq!((ok.valid, ok.moved), (1, 1));
    let id = text_validate_permutation(&[1, 2, 3], &mut scratch);
    assert_eq!((id.valid, id.moved), (1, 0));

    // Overflow fixes.
    assert_eq!(text_item_array_cap(SAFE_MAX_POW2_I32 + 5), SAFE_MAX_POW2_I32 + 5);
    assert_eq!(text_quad_vert_count(usize::MAX).ok, 0);
    assert_eq!(text_indexed_color_len(i32::MAX), 0);
    assert_eq!(text_indexed_color_len(3), 16);

    let del = text_delete_at_caret_clamp(10, 4, i32::MAX);
    assert_eq!((del.start, del.count, del.delete_whole_line), (4, 6, 0));

    let sc = text_delete_line_scroll_fixup(0, 2, 5, 10);
    assert_eq!((sc.top_line, sc.visible_lines), (2, 0));

    // Iterative caret walk (no stack overflow, handles negative start_line).
    assert_eq!(text_caret_column_walk(&[4, 4], &[1, 0], -1, 0, 10).valid, 0);
    let w = text_caret_column_walk(&[4, 4], &[1, 0], 0, 6, 10);
    assert_eq!((w.valid, w.line, w.col), (1, 1, 2));
    let w_nl = text_caret_column_walk(&[4], &[1], 0, 4, 10);
    assert_eq!((w_nl.valid, w_nl.line, w_nl.col), (1, 1, 0));

    // GuiToPixel rejects +Inf.
    assert!(!text_gui_to_pixel_valid(f32::INFINITY));
    assert!(!text_gui_to_pixel_valid(f32::NAN));
    assert!(text_gui_to_pixel_valid(0.01));
    assert!((text_align_to_pixel(0.016, 0.01) - 0.02).abs() < 1e-5);
    let a = text_caret_alpha(500);
    assert!((a - 0.5).abs() < 1e-4);
}

#[test]
fn text_slot_pool_full_u16_gen_wraparound_never_emits_zero_and_keeps_aba() {
    let mut pool = TextSlotPool::new(2); // slot 0 null, slot 1 usable
    assert!(!pool.valid(0));
    assert!(!pool.free(0));
    assert!(!pool.valid(0x0001_0000)); // slot 0 with non-zero gen
    assert!(!pool.valid(0x0001_0009)); // OOB slot

    let mut prev_h = 0u32;
    for cycle in 1u32..=65_536u32 {
        let h = pool.alloc();
        assert_ne!(h, 0, "cycle {cycle} emitted zero handle");
        let idx = h & TEXT_HANDLE_INDEX_MASK;
        let gen_val = (h >> 16) as u16;
        assert_eq!(idx, 1);
        assert_ne!(gen_val, 0, "cycle {cycle} emitted zero generation");
        if cycle == 65_535 {
            assert_eq!(gen_val, 65_535);
        } else if cycle == 65_536 {
            assert_eq!(gen_val, 1);
        }
        assert!(pool.valid(h));
        if prev_h != 0 && prev_h != h {
            assert!(!pool.valid(prev_h));
        }
        assert_eq!(pool.live_count, 1);
        assert!(pool.free(h));
        assert!(!pool.valid(h));
        assert!(!pool.free(h)); // double-free rejected
        assert_eq!(pool.live_count, 0);
        prev_h = h;
    }
    // Capacity 1 has zero usable slots.
    let mut empty_pool = TextSlotPool::new(1);
    assert_eq!(empty_pool.alloc(), 0);
}

#[test]
fn door_fade_table_and_trigger_registry_swap_remove_torture() {
    // DoorFadeTable: full cap, idempotent track, swap-remove first/middle/last/only, area reset.
    let mut t = DoorFadeTable::new(4, 32);
    let objs = [3usize, 7, 11, 19];
    for (i, &o) in objs.iter().enumerate() {
        assert_eq!(t.track(o), i);
    }
    assert_eq!(t.track(23), usize::MAX); // full
    assert_eq!(t.track(7), 1); // idempotent
    // Untrack middle (7), first (3), last, only — verify bijection after every step.
    for &rm in &[7usize, 3, 19, 11] {
        assert!(t.untrack(rm));
        assert!(!t.untrack(rm));
        assert_eq!(t.lookup(rm), usize::MAX);
        for k in 0..t.active_count {
            let o = t.slots_obj[k];
            assert_eq!(t.lookup(o), k);
        }
    }
    assert_eq!(t.active_count, 0);
    // Re-track, then area-reset wipes all.
    let _ = t.track(5);
    t.reset_for_scene(99);
    assert_eq!(t.active_count, 0);
    assert_eq!(t.lookup(5), usize::MAX);

    // TriggerRegistry: full cap in-place update + swap-remove alignment of tri_verts/highlighted.
    let mut reg = TriggerRegistry::new(3);
    assert!(reg.upsert(0x100, 9, false));
    assert!(reg.upsert(0x200, 15, true));
    assert!(reg.upsert(0x300, 21, false));
    assert!(!reg.upsert(0x400, 6, false)); // full
    assert!(reg.upsert(0x200, 18, false)); // in-place update succeeds even when full
    // Remove middle (0x200) -> 0x300 swaps into slot 1 with tri_verts=21!
    assert!(reg.remove(0x200));
    let idx300 = reg.find(0x300);
    assert!(idx300 < reg.ptrs.len());
    assert_eq!(reg.tri_verts[idx300], 21);
    assert!(!reg.highlighted[idx300]);
    assert!(reg.remove(0x100)); // remove first
    assert!(reg.remove(0x300)); // remove only
    assert_eq!(reg.ptrs.len(), 0);
    assert!(!reg.set_highlight(0x999, true));
}
