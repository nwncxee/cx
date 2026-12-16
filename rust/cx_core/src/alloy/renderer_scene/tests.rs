//! Unit tests for `cx_core::alloy::renderer_scene` (Phase 19 Slice 2 — `AlloySceneBridge`).

use alloc::vec;

use super::*;

#[test]
fn slot_mask_non_overlap_and_f32_exact() {
    assert_eq!(slot_bit(0), 1);
    assert_eq!(slot_bit(5), 32);
    assert_eq!(slot_bit(6), SLOT_AO_BIT);
    assert_ne!(slot_bit(6), SLOT_ENV_BIT);
    assert_eq!(slot_bit(-1), 0);
    assert_eq!(slot_bit(7), 0);
    assert_eq!(slot_bit(100), 0);

    assert_eq!(pal_slot_bit(0), SLOT_PAL_BIT0);
    assert_eq!(pal_slot_bit(1), 1024);
    assert_eq!(pal_slot_bit(2), 2048);
    assert_eq!(pal_slot_bit(3), 4096);
    assert_eq!(pal_slot_bit(-1), 0);
    assert_eq!(pal_slot_bit(4), 0);

    // Every bit set simultaneously must stay < 1 << 24 and round-trip losslessly through f32!
    let full = compose_slot_mask(0x3F, true, true, true, 0xF, 255, true, true, true);
    assert_eq!(full, SLOT_F32_EXACT_MASK);
    assert!(full < SLOT_F32_EXACT_LIMIT);
    assert_eq!((full as f32) as u32, full);

    let m = compose_slot_mask(0b10_1101, true, false, true, 0b1010, 173, false, true, true);
    assert!(m < SLOT_F32_EXACT_LIMIT);
    assert_eq!((m as f32) as u32, m);
    assert_eq!(m & 0x3F, 0b10_1101);
    assert_ne!(m & SLOT_ENV_BIT, 0);
    assert_eq!(m & SLOT_AO_BIT, 0);
    assert_ne!(m & SLOT_NO_SHADOW_BIT, 0);
    assert_eq!((m / SLOT_PAL_BIT0) & 0xF, 0b1010);
    assert_eq!((m >> SLOT_SILHOUETTE_SHIFT) & 0xFF, 173);
    assert_eq!(m & SLOT_NO_SNOW_BIT, 0);
    assert_ne!(m & SLOT_NO_WET_BIT, 0);
    assert_ne!(m & SLOT_BORDER_BIT, 0);

    let cleared = toggle_env_slot(m, false);
    assert_eq!(cleared & SLOT_ENV_BIT, 0);
    assert_eq!(cleared & !SLOT_ENV_BIT, m & !SLOT_ENV_BIT);
    assert_eq!(toggle_env_slot(cleared, true), m);
    assert_eq!(clamp_slot_mask_f32(-1), SLOT_F32_EXACT_MASK as i32);
}

#[test]
fn ownership_cap_sky_partition_and_slot_alloc_floor() {
    assert_eq!(next_record_own_cap(0, 0), 0);
    assert_eq!(next_record_own_cap(1, 0), SCENE_REC_OWN_CAP_CHUNK);
    assert_eq!(next_record_own_cap(4096, 4096), 4096);
    assert_eq!(next_record_own_cap(4097, 4096), 8192);
    assert_eq!(next_record_own_cap(i32::MAX, 4096), SCENE_MAX_OWNED as i32);
    assert_eq!(next_record_own_cap(-5, -10), 0);

    // Sky block sits above rec_own_cap and never collides with world slots [0, rec_own_cap).
    let cap = next_record_own_cap(SCENE_MAX_OWNED as i32, 0);
    assert_eq!(cap, SCENE_MAX_OWNED as i32);
    let srec0 = sky_record_slot(cap, 0);
    let srec_last = sky_record_slot(cap, (SCENE_MAX_SKY_DRAWS as i32) - 1);
    assert_eq!(srec0, SCENE_MAX_OWNED as i32);
    assert_eq!(srec_last, (SCENE_MAX_RECORDS as i32) - 1);
    assert_eq!(sky_record_slot(cap, SCENE_MAX_SKY_DRAWS as i32), -1);
    assert_eq!(sky_record_slot(cap + 1, 0), -1);

    // Mid-walk free_avail floor contract matching AlloyRenderer.EnrollSelfCheck.
    let mut free_slots = vec![0i32; SCENE_MAX_OWNED];
    free_slots[0] = 7;
    free_slots[1] = 8;
    free_slots[2] = 9; // freed mid-walk (at index >= free_avail=2)
    let r1 = alloc_slot_step(10, 3, 2, 7, &mut free_slots);
    assert_eq!(r1.ok, 1);
    assert_eq!(r1.slot, 8);
    assert_eq!(r1.new_free_avail, 1);
    assert_eq!(r1.new_free_count, 2);
    assert_eq!(free_slots[1], 9);

    let r2 = alloc_slot_step(
        r1.new_own_count,
        r1.new_free_count,
        r1.new_free_avail,
        r1.new_own_live,
        &mut free_slots,
    );
    assert_eq!(r2.ok, 1);
    assert_eq!(r2.slot, 7);
    assert_eq!(r2.new_free_avail, 0);
    assert_eq!(r2.new_free_count, 1);
    assert_eq!(free_slots[0], 9);

    let r3 = alloc_slot_step(
        r2.new_own_count,
        r2.new_free_count,
        r2.new_free_avail,
        r2.new_own_live,
        &mut free_slots,
    );
    assert_eq!(r3.ok, 1);
    assert_eq!(r3.slot, 10);
    assert_eq!(r3.new_own_count, 11);

    // Capacity exhaustion refuses cleanly instead of overflowing.
    let full = alloc_slot_step(SCENE_MAX_OWNED as i32, 0, 0, SCENE_MAX_OWNED as i32, &mut free_slots);
    assert_eq!(full.ok, 0);
    assert_eq!(full.slot, -1);

    // Free slot pushes safely and rejects invalid slots.
    let fr = free_slot_step(42, 100, 1, 99, &mut free_slots);
    assert_eq!(fr.ok, 1);
    assert_eq!(fr.new_free_count, 2);
    assert_eq!(free_slots[1], 42);
    assert_eq!(free_slot_step(-1, 100, 1, 99, &mut free_slots).ok, 0);
    assert_eq!(free_slot_step(SCENE_MAX_OWNED as i32, 100, 1, 99, &mut free_slots).ok, 0);
}

#[test]
fn order_key_radix_sort_and_static_dyn_merge() {
    let mut a = [
        pack_order_key(12, 2, 3, 16383, 3500, 16383),
        pack_order_key(5, 0, 0, 0, 0, 0),
        pack_order_key(99, 0, 0, 0, 0, 0),
        pack_order_key(7, 1, 2, 8194, 14, 900),
        pack_order_key(3, 1, 2, 4097, 14, 900),
        pack_order_key(163839, 4, 1, 14336, 8191, 512),
        pack_order_key(42, 0, 1, 8192, 7, 12345),
    ];
    let mut expected = a;
    expected.sort_unstable();
    let mut diff = 0u64;
    for &k in &a[1..] {
        diff |= k ^ a[0];
    }
    let mut b = [0u64; 7];
    let in_b = radix_sort_order_keys(&mut a, &mut b, 7, diff, true);
    let sorted = if in_b { &b } else { &a };
    assert_eq!(sorted, &expected);

    // Merge static and dyn keys cleanly.
    let static_keys = [
        pack_order_key(10, 0, 0, 0, 0, 1),
        pack_order_key(20, 1, 0, 0, 0, 2),
    ];
    let dyn_keys = [
        pack_order_key(5, 0, 0, 0, 0, 2),
        pack_order_key(15, 2, 0, 0, 0, 0),
    ];
    let mut order = [0i32; 4];
    let mut rank = [-1i32; 32];
    let mut dyn_list = [0i32; 4];
    let cls_count = [2, 1, 1, 0, 0];
    let mut cls_start = [0i32; 5];
    let mut cls_end = [0i32; 5];
    let out = merge_static_and_dyn_order(
        &static_keys,
        &dyn_keys,
        &mut order,
        &mut rank,
        &mut dyn_list,
        &cls_count,
        &mut cls_start,
        &mut cls_end,
    );
    assert_eq!(out.order_count, 4);
    assert_eq!(out.dyn_count, 2);
    assert_eq!(order, [10, 5, 20, 15]);
    assert_eq!(dyn_list[..2], [5, 15]);
    assert_eq!(rank[10], 0);
    assert_eq!(rank[5], 1);
    assert_eq!(rank[20], 2);
    assert_eq!(rank[15], 3);
    assert_eq!(cls_start, [0, 2, 3, 4, 4]);
    assert_eq!(cls_end, [2, 3, 4, 4, 4]);
}

#[test]
fn handle_table_tombstones_generation_and_scans() {
    let mut h_tid = vec![0i32; HANDLE_TABLE_CAP];
    let mut h_val = vec![0u64; HANDLE_TABLE_CAP];

    // Sentinel keys rejected cleanly.
    assert_eq!(handle_table_probe(&h_tid, 0).found, 0);
    assert_eq!(handle_table_probe(&h_tid, HANDLE_TOMBSTONE).found, 0);

    let a = 4242;
    let home = handle_table_slot(a);
    let p0 = handle_table_probe(&h_tid, a);
    assert_eq!(p0.found, 0);
    assert_eq!(p0.free, home as i32);

    h_tid[home] = a;
    h_val[home] = 7;
    let p1 = handle_table_probe(&h_tid, a);
    assert_eq!(p1.found, 1);
    assert_eq!(p1.hit, home as i32);

    // Drop inserts tombstone and returns prior handle.
    let dropped = handle_table_drop(&mut h_tid, &mut h_val, a);
    assert_eq!(dropped, 7);
    assert_eq!(h_tid[home], HANDLE_TOMBSTONE);
    assert_eq!(h_val[home], 0);

    // Tombstone does not match and is reusable.
    let p2 = handle_table_probe(&h_tid, a);
    assert_eq!(p2.found, 0);
    assert_eq!(p2.free, home as i32);

    // Displaced entry behind tombstone stays reachable.
    let next_slot = (home + 1) % HANDLE_TABLE_CAP;
    h_tid[next_slot] = a;
    h_val[next_slot] = 9;
    let p3 = handle_table_probe(&h_tid, a);
    assert_eq!(p3.found, 1);
    assert_eq!(p3.hit, next_slot as i32);

    // Generation monotonicity and wrap.
    assert_eq!(handle_gen_advance(0), 1);
    assert_eq!(handle_gen_advance(41), 42);
    assert_eq!(handle_gen_advance(u32::MAX), 1);
    assert!(!handle_gen_is_valid(0, 0));
    assert!(!handle_gen_is_valid(5, 0));
    assert!(handle_gen_is_valid(5, 5));
    let inv = handle_gen_invalidate(5, 5);
    assert_eq!(inv.new_gen, 6);
    assert_eq!(inv.valid, 0);

    // ascii_name_eq_64 bounds safety.
    let mut rec = [0u8; 64];
    rec[..5].copy_from_slice(b"AlPha");
    assert!(ascii_name_eq_64(&rec, b"alpha"));
    assert!(!ascii_name_eq_64(&rec, b"alph"));
    assert!(!ascii_name_eq_64(&rec, &[b'a'; 64]));
}

#[test]
fn bones_capacity_offsets_negative_index_and_publish() {
    // Overflow & infinite-loop protection.
    assert_eq!(next_bone_cap(1, 0, MAX_BONE_SLOTS_INIT), 512);
    assert_eq!(next_bone_cap(600, 512, MAX_BONE_SLOTS_INIT), 1024);
    assert_eq!(next_bone_cap(17, 16, FIRST_DB_BONE_SLOTS), 32);
    assert_eq!(next_bone_cap(MAX_BONE_CAP, 16, FIRST_DB_BONE_SLOTS), MAX_BONE_CAP);
    assert_eq!(next_bone_cap(MAX_BONE_CAP + 1, 16, FIRST_DB_BONE_SLOTS), -1);
    assert_eq!(next_bone_cap(i32::MAX, 16, FIRST_DB_BONE_SLOTS), -1);

    assert_eq!(bone_offset_floats(0), 0);
    assert_eq!(bone_offset_floats(3), 3 * BONE_FLOATS);
    assert_eq!(bone_offset_floats(-1), -1);
    assert_eq!(bone_offset_floats(MAX_BONE_CAP), -1);

    // Negative bone index bug fix (-1 / 64 == 0 in C#).
    assert_eq!(bone_slot_from_index(-1, 10), -1);
    assert_eq!(bone_slot_from_index(-64, 10), -1);
    assert_eq!(bone_slot_from_index(0, 10), 0);
    assert_eq!(bone_slot_from_index(64, 10), 1);
    assert_eq!(bone_slot_from_index(640, 10), -1);

    // Bone cell range and mask.
    let cell = bone_cell_range(66, 4, 4);
    assert_eq!(cell.valid, 1);
    assert_eq!(cell.slot, 1);
    assert_eq!(cell.off, 2);
    assert_eq!(cell.len, 4);
    assert_eq!(cell.cell_mask, 0b111100u64);
    let clamped = bone_cell_range(62, 10, 2);
    assert_eq!(clamped.valid, 1);
    assert_eq!(clamped.len, 2);
    assert_eq!(clamped.cell_mask, 0b11u64 << 62);
    assert_eq!(bone_cell_range(-1, 4, 2).valid, 0);

    // Dangly prev cap overflow fix.
    assert_eq!(next_dangly_prev_cap(0, 100, 0), DANGLY_PREV_MIN_CAP);
    assert_eq!(next_dangly_prev_cap(0, i32::MAX / 2, 0), -1);

    // Batched bone publish fresh & incremental.
    let mut now = [0u32; 1024];
    let mut prev = [0u32; 1024];
    let mut dst_prev = [0u32; 1024];
    let mut dst_curr = [0u32; 1024];
    now[0] = 1.0f32.to_bits();
    let f_out = bone_publish_slot(
        &now,
        &mut prev,
        &mut dst_prev,
        &mut dst_curr,
        true,
        true,
        false,
        0,
        0,
    );
    assert_eq!(f_out.changed_mask, u64::MAX);
    assert_eq!(dst_curr[0], 1.0f32.to_bits());
    assert_eq!(dst_prev[0], 1.0f32.to_bits());

    // Steady no-move skips writes.
    let idle = bone_publish_slot(
        &now,
        &mut prev,
        &mut dst_prev,
        &mut dst_curr,
        false,
        true,
        false,
        0,
        0,
    );
    assert_eq!(idle.any_write, 0);
    assert_eq!(idle.changed_mask, 0);

    // Single bone moves -> only bit 3 set.
    now[3 * 16] = 2.0f32.to_bits();
    let mv = bone_publish_slot(
        &now,
        &mut prev,
        &mut dst_prev,
        &mut dst_curr,
        false,
        true,
        false,
        0,
        0,
    );
    assert_eq!(mv.diff_mask, 1u64 << 3);
    assert_eq!(mv.need_second_mask, 1u64 << 3);
    assert_eq!(dst_curr[3 * 16], 2.0f32.to_bits());
    assert_eq!(dst_prev[3 * 16], 0);
}

#[test]
fn route_drift_arvo_box_motion_teleport_dangly_and_envmap() {
    // NaN drift fail-safe returns true instead of freezing stale visible set.
    let p_ok = [SceneCullPlane { nx: 1.0, ny: 0.0, nz: 0.0, offset: 0.0 }; 6];
    assert!(!vis_drifted([0.0, 0.0, 0.0], &p_ok, &p_ok));
    assert!(vis_drifted([f32::NAN, 0.0, 0.0], &p_ok, &p_ok));

    // Infinite box rejected by has_valid_box.
    let inf_box = SceneBox {
        min_x: f32::NEG_INFINITY,
        min_y: 0.0,
        min_z: 0.0,
        max_x: f32::INFINITY,
        max_y: 1.0,
        max_z: 1.0,
    };
    assert!(!has_valid_box(&inf_box));

    // NaN sphere fail-safe stays visible instead of vanishing.
    let nan_sph = SceneSphere { cx: f32::NAN, cy: 0.0, cz: 0.0, radius: 1.0 };
    assert!(sphere_in_frustum(&p_ok, &nan_sph, 0.0));

    // Arvo 18-mul transform matches exact 8-corner transform under rotation + negative scale + translation.
    let mb = SceneBox {
        min_x: -1.0,
        min_y: -2.0,
        min_z: -3.0,
        max_x: 4.0,
        max_y: 5.0,
        max_z: 6.0,
    };
    let mat: [f32; 16] = [
        -0.5, 0.866, 0.0, 0.0,
        -0.866, -0.5, 0.0, 0.0,
        0.0, 0.0, 2.0, 0.0,
        10.0, -20.0, 30.0, 1.0,
    ];
    let wb = world_box_transform_and_diff(&mb, &mat, &SceneBox::default(), true);
    assert_eq!(wb.changed, 1);
    assert_eq!(wb.static_moved, 1);
    assert_eq!(wb.valid_model_box, 1);
    let mut ref_lo = [f32::MAX; 3];
    let mut ref_hi = [f32::MIN; 3];
    for c in 0..8 {
        let px = if (c & 1) != 0 { mb.max_x } else { mb.min_x };
        let py = if (c & 2) != 0 { mb.max_y } else { mb.min_y };
        let pz = if (c & 4) != 0 { mb.max_z } else { mb.min_z };
        let wx = px * mat[0] + py * mat[4] + pz * mat[8] + mat[12];
        let wy = px * mat[1] + py * mat[5] + pz * mat[9] + mat[13];
        let wz = px * mat[2] + py * mat[6] + pz * mat[10] + mat[14];
        ref_lo[0] = ref_lo[0].min(wx);
        ref_lo[1] = ref_lo[1].min(wy);
        ref_lo[2] = ref_lo[2].min(wz);
        ref_hi[0] = ref_hi[0].max(wx);
        ref_hi[1] = ref_hi[1].max(wy);
        ref_hi[2] = ref_hi[2].max(wz);
    }
    assert!((wb.box_out.min_x - ref_lo[0]).abs() < 1e-4);
    assert!((wb.box_out.min_y - ref_lo[1]).abs() < 1e-4);
    assert!((wb.box_out.min_z - ref_lo[2]).abs() < 1e-4);
    assert!((wb.box_out.max_x - ref_hi[0]).abs() < 1e-4);
    assert!((wb.box_out.max_y - ref_hi[1]).abs() < 1e-4);
    assert!((wb.box_out.max_z - ref_hi[2]).abs() < 1e-4);

    // Move levels & teleport detection.
    let mut id = [0.0f32; 16];
    id[0] = 1.0; id[5] = 1.0; id[10] = 1.0; id[15] = 1.0;
    let mut small = id;
    small[12] = 0.005;
    let lv1 = move_levels(&id, &small);
    assert_eq!(lv1.caster_moved, 0);
    assert_eq!(lv1.mover_moved, 1);
    assert_eq!(lv1.teleported, 0);

    let mut tp = id;
    tp[12] = 100.0;
    let lv_tp = move_levels(&id, &tp);
    assert_eq!(lv_tp.caster_moved, 1);
    assert_eq!(lv_tp.mover_moved, 1);
    assert_eq!(lv_tp.teleported, 1);

    // Dangly frame-0 never-moved fix + NaN accumulator immunity.
    assert!(!slot_dangly_moving(true, 0, 0));
    assert!(!slot_dangly_moving(true, 0, 2));
    assert!(slot_dangly_moving(true, 5, 7));
    assert!(!slot_dangly_moving(true, 5, 8));

    let mut acc = 0.0f32;
    assert!(!dangly_accumulate(&mut acc, f32::NAN, 0.01));
    assert_eq!(acc, 0.0);
    assert!(dangly_accumulate(&mut acc, 0.02, 0.01));
    assert_eq!(acc, 0.0);
    assert!(dangly_accumulate(&mut acc, f32::INFINITY, 100.0));

    // EnvMap canonical zero-padding fixes stackalloc junk past NUL.
    let mut dirty_src = [0xAAu8; 17];
    dirty_src[0] = b't';
    dirty_src[1] = b's';
    dirty_src[2] = 0;
    let mut canon = [0xFFu8; 17];
    envmap_copy_resref(true, &dirty_src, &mut canon);
    assert_eq!(&canon[..3], b"ts\0");
    assert!(canon[3..].iter().all(|&b| b == 0));
    assert_eq!(envmap_resref_len(&canon), 2);

    // Sky masks keep pbr_mask < 2^24 and bit 6 clear.
    let units = [1u32; 11];
    let sk = sky_unit_masks(&units, 4096, 5);
    assert_eq!(sk.valid, 1);
    assert_eq!(sk.srec, 4101);
    assert_eq!(sk.tex_mask, 0x7FF);
    assert_eq!(sk.pbr_mask, 63 + 512 + 1024 + 2048 + 4096);
    assert_eq!(sk.pbr_mask & (SLOT_ENV_BIT as i32), 0);
}
