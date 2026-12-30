use super::*;
use alloc::vec;

// ===========================================================================
// 1. CasterPass & CasterGather Tests
// ===========================================================================

#[test]
fn caster_view_stale_and_charge_invariants() {
    assert!(caster_view_stale(true, false, false, false));
    assert!(caster_view_stale(false, true, false, false));
    assert!(caster_view_stale(false, false, true, false));
    assert!(caster_view_stale(false, false, false, true));
    assert!(!caster_view_stale(false, false, false, false));

    assert!(caster_degrade_counts(true, false, false));
    assert!(caster_degrade_counts(false, true, false));
    assert!(caster_degrade_counts(false, false, true));
    assert!(!caster_degrade_counts(false, false, false));

    // ChargeBake priority: blanket > key > mover.
    assert_eq!(caster_charge_bake_index(CASTER_WHY_SUN, true, true), 0);
    assert_eq!(caster_charge_bake_index(CASTER_WHY_SUN, false, true), 1);
    assert_eq!(caster_charge_bake_index(CASTER_WHY_SUN, false, false), 2);
    assert_eq!(caster_charge_bake_index(CASTER_WHY_CUBE, true, true), 3);
    assert_eq!(caster_charge_bake_index(CASTER_WHY_CUBE, false, true), 4);
    assert_eq!(caster_charge_bake_index(CASTER_WHY_CUBE, false, false), 5);

}

#[test]
fn caster_cadence_ladder_and_overflow_safety() {
    let mut h_near = 0;
    let mut h_mid = 0;
    let mut h_far = 0;
    for f in 0..4 {
        if caster_dyn_cadence_holds(11, 12, f, 0) {
            h_near += 1;
        }
        if caster_dyn_cadence_holds(12, 12, f, 0) {
            h_mid += 1;
        }
        if caster_dyn_cadence_holds(20, 12, f, 0) {
            h_far += 1;
        }
    }
    assert_eq!((h_near, h_mid, h_far), (0, 2, 3));

    // Adversarial: dynFull = i32::MAX must NOT overflow dynFull + 8 into negative!
    assert!(!caster_dyn_cadence_holds(i32::MAX - 1, i32::MAX, 1, 0));
    assert!(caster_dyn_cadence_holds(i32::MAX, i32::MAX, 1, 0));
    assert!(!caster_dyn_cadence_holds(i32::MAX, i32::MAX, 2, 0));

    // Adversarial: frame_seq + slot near i32::MAX must not panic or overflow.
    let _ = caster_dyn_cadence_holds(20, 12, i32::MAX, i32::MAX);
    let _ = caster_dyn_cadence_holds(20, 12, i32::MIN, i32::MIN);

    // Static cap never starves past StaticHoldMax.
    assert!(caster_static_cap_holds(2, 2, true, false, false, 7));
    assert!(!caster_static_cap_holds(2, 2, true, false, false, CASTER_STATIC_HOLD_MAX));
    assert!(!caster_static_cap_holds(2, 2, true, true, false, 0));
    assert!(!caster_static_cap_holds(2, 2, true, false, true, 0));
    assert!(!caster_static_cap_holds(0, 10, true, false, false, 0));
}

#[test]
fn caster_combined_mode_select_dyn_bakes_and_admit() {
    // Pool exhausted with movers forces combined + rekey.
    let t1 = caster_combined_mode_transition(true, true, -1, false, false);
    assert_eq!((t1.combined, t1.force_rekey), (1, 1));
    // Hidden slot keeps stored mode without rekeying.
    let t2 = caster_combined_mode_transition(true, true, -1, true, false);
    assert_eq!((t2.combined, t2.force_rekey), (0, 0));
    // Recovering a pool page leaves combined and forces rekey.
    let t3 = caster_combined_mode_transition(true, true, 3, false, true);
    assert_eq!((t3.combined, t3.force_rekey), (0, 1));

    // SelectDynBakes round-robin + near bypass + OOB page guard.
    let mut cands = [CasterDynBakeInput::default(); 16];
    let mut actions = [0u8; 16];
    let held = [0u8; CASTER_MAX_CUBES];
    for i in 0..16 {
        cands[i] = CasterDynBakeInput {
            rank: i as i32,
            slot: i as i32,
            page: i as i32,
            bake_mask: CASTER_ALL_FACES,
            forced: 0,
            valid: 1,
            _pad0: 0,
            _pad1: 0,
        };
    }
    let baked = caster_select_dyn_bakes(
        &cands,
        &held,
        16,
        0,
        CASTER_DYN_BAKE_CAP,
        CASTER_DYN_FULL_NEAR,
        CASTER_DYN_HOLD_MAX,
        &mut actions,
    );
    assert_eq!(baked, CASTER_DYN_BAKE_CAP);
    for i in 0..16 {
        assert_eq!(
            actions[i],
            if i < CASTER_DYN_BAKE_CAP as usize {
                DYN_ACT_BAKE
            } else {
                DYN_ACT_HOLD_BUDGET
            }
        );
    }

    // Negative / out-of-range page must not panic.
    let bad = [CasterDynBakeInput {
        rank: 10,
        slot: 0,
        page: -99,
        bake_mask: CASTER_ALL_FACES,
        forced: 0,
        valid: 1,
        _pad0: 0,
        _pad1: 0,
    }];
    let mut bad_act = [0u8; 1];
    assert_eq!(caster_select_dyn_bakes(&bad, &held, 12, 0, 8, 4, 4, &mut bad_act), 1);
    assert_eq!(bad_act[0], DYN_ACT_BAKE);

    // Drain reserve clamps negative fade_slots safely.
    assert_eq!(caster_drain_reserve(10, -5, 32), 0);
    assert_eq!(caster_drain_reserve(10, 50, 32), 31);
    assert_eq!(caster_drain_reserve(0, 4, 32), 0);

    // LocalCubePages matching CasterPass.SelfCheck.
    assert_eq!(caster_local_cube_pages(6, 0, 48), 8);
    assert_eq!(caster_local_cube_pages(17, 8, 48), 32);

    // Face-size and heap-aware LocalCubePages invariants & tiers.
    for side in [256, 512, 1024] {
        for limit in 1..=(CASTER_MAX_CUBES as i32) {
            let mut held = 0;
            for used in 1..=limit {
                let pages = caster_local_cube_pages_sized(used, held, limit, side);
                assert!(pages >= used && pages >= held && pages <= limit);
                assert_eq!(caster_local_cube_pages_sized(0, pages, limit, side), pages);
                let tight = caster_local_cube_pages_for_heap(used, held, limit, side, 4096);
                assert!(tight >= used && tight >= held && tight <= pages);
                held = pages;
            }
        }
    }
    assert_eq!(caster_local_cube_pages_sized(1, 0, 48, 1024), 4);
    assert_eq!(caster_local_cube_pages_sized(5, 4, 48, 1024), 8);
    assert_eq!(caster_local_cube_pages_sized(1, 0, 48, 512), 8);
    assert_eq!(caster_local_cube_pages_sized(6, 0, 48, 1024), 8);
    assert_eq!(caster_local_cube_pages_sized(17, 8, 48, 256), 32);
    assert_eq!(caster_local_cube_pages_sized(9, 8, 48, 1024), 12);
    assert_eq!(caster_local_cube_pages_sized(35, 0, 48, 1024), 40);
    assert_eq!(caster_local_cube_pages_sized(13, 12, 48, 1024), 16);
    assert_eq!(caster_local_cube_pages_sized(41, 40, 48, 1024), 48);
    assert_eq!(caster_local_cube_pages_for_heap(9, 0, 48, 1024, 4096), 10);
    assert_eq!(caster_local_cube_pages_for_heap(9, 0, 48, 1024, 8192), 12);

    // Staging stamp + VkFlush gating & per-slot cube bake frame verification.
    let prev = CasterStagingStamp {
        frame: 10,
        live_gen: 2,
        epoch: 3,
        collect: 4,
        list_ver: 5,
        draws: 100,
        live: 80,
        valid: 1,
        ..Default::default()
    };
    let cur = CasterStagingStamp { frame: 11, ..prev };
    assert!(caster_staging_stamp_matches_prev(&prev, &cur, 10));
    assert!(!caster_staging_stamp_matches_prev(&prev, &cur, 9)); // VkFlush did not run on frame 10!
    assert!(!caster_staging_stamp_matches_prev(&prev, &cur, -1));
    assert!(caster_reuse_sun_tail(true, false, false, true, false));
    assert!(!caster_reuse_sun_tail(true, true, false, true, false));
    assert!(caster_reuse_cube_tail(true, false, false, true, false, false, true, 10, 11));
    assert!(!caster_reuse_cube_tail(true, false, false, true, false, false, true, 9, 11)); // slot did not bake on frame 10!
    assert!(!caster_reuse_cube_tail(true, false, false, true, false, true, true, 10, 11));

    // WithinSunTexel & SunMotion continuity.
    assert!(caster_sun_motion_continuous(false, true, true, false, 10, 11, 2048, 2048, false, false, true));
    assert!(!caster_sun_motion_continuous(false, true, true, true, 10, 11, 2048, 2048, false, false, true));
    assert!(!caster_sun_motion_continuous(false, true, true, false, i32::MIN, i32::MIN, 2048, 2048, false, false, true));
    assert!(caster_within_sun_texel(0.0, 0.0, -1.0, 0.0, 0.0, -1.0, 20.0, 60.0, 2048));
    assert!(caster_within_sun_texel(0.0, 0.0, -1.0, 1e-5, 0.0, -1.0, 20.0, 60.0, 2048));
    assert!(!caster_within_sun_texel(0.0, 0.0, -1.0, 1e-2, 0.0, -1.0, 20.0, 60.0, 2048));
    assert!(!caster_within_sun_texel(f32::NAN, 0.0, -1.0, 0.0, 0.0, -1.0, 20.0, 60.0, 2048));
    assert!(!caster_within_sun_texel(0.0, 0.0, -1.0, 0.0, 0.0, -1.0, 0.0, 60.0, 2048));
    assert!(!caster_within_sun_texel(0.0, 0.0, -1.0, 0.0, 0.0, -1.0, 20.0, 60.0, 0));

    // Admit overflow safety with NeverMoved / i32::MIN.
    let a = caster_admit_classify(false, false, false, false, false, false, 10, 4, i32::MIN, 0);
    assert_eq!((a.mover, a.dyn_now, a.static_event), (0, 0, 0));
}

#[test]
fn a_lamps_movers_cast_from_closer_than_the_lamp_does() {
    assert_eq!(caster_dyn_page_near(1.0, false), 0.3, "a character 0.6 m from a standing lamp is recorded");
    assert_eq!(caster_dyn_page_near(1.0, true), 1.0, "the arm that carries a torch is not");
    assert_eq!(caster_dyn_page_near(0.1, true), 0.3);
    assert_eq!(caster_dyn_page_near(f32::NAN, true), 0.3);
}

#[test]
fn caster_geometry_nan_safety_and_batch_keys() {
    // CubeKeyChanged must return true (stale) on NaN pos or far!
    assert!(caster_cube_key_changed(true, 1, [0.0; 3], 10.0, 1, [f32::NAN, 0.0, 0.0], 10.0));
    assert!(caster_cube_key_changed(true, 1, [0.0; 3], 10.0, 1, [0.0; 3], f32::NAN));
    assert!(!caster_cube_key_changed(true, 1, [0.0; 3], 10.0, 1, [0.5e-3, 0.0, 0.0], 10.0));
    assert!(caster_cube_key_changed(true, 1, [0.0; 3], 10.0, 1, [2e-3, 0.0, 0.0], 10.0));

    // HotPad zero-size and NaN protection.
    assert!(caster_hot_pad(10.0, 0).is_finite());
    assert!(caster_hot_pad(f32::NAN, 256).is_finite());

    // FaceCulls & FacesOf matching CasterPass.SelfCheck + NaN safety.
    assert!(!caster_face_culls(3.0, 1.0, 0.0)); // diagonal (1,1,1)
    assert!(caster_face_culls(100.0, -10.0, 0.0));
    assert!(caster_face_culls(101.0, 1.0, 0.0));
    // Nothing within the face's 90 degrees may be culled.
    for (a, b, c) in (1..=12).flat_map(|a| (-12..=12).flat_map(move |b| (-12..=12).map(move |c| (a, b, c)))) {
        let [dx, dy, dz] = [a as f32, (b * a) as f32 / 12.0, (c * a) as f32 / 12.0];
        assert!(!caster_face_culls(dx * dx + dy * dy + dz * dz, dx, 0.0), "({dx}, {dy}, {dz})");
    }
    assert_eq!(caster_faces_of([0.0; 3], 10.0, 20.0, 0.0, 0.0, 1.0), 0);
    assert_eq!(caster_faces_of([0.0; 3], 10.0, 5.0, 0.0, 0.0, 0.1), 1);
    assert_eq!(caster_faces_of([0.0; 3], 10.0, 0.0, -5.0, 0.0, 0.1), 8);
    assert_eq!(caster_faces_of([0.0; 3], 10.0, 0.0, 0.0, 0.0, 1.0), CASTER_ALL_FACES);
    assert_eq!(caster_faces_of([0.0; 3], 10.0, f32::NAN, 0.0, 0.0, 1.0), 0);

    // Indirect command wraparound rejected.
    let wrap_cmd = CasterDrawCmd {
        count: 100,
        instance_count: 1,
        first_index: u32::MAX - 10,
        base_vertex: 0,
        base_instance: 0,
    };
    assert!(!caster_validate_indirect_cmd(&wrap_cmd, u32::MAX, 1024, false, 64));

    // Batch key roundtrip & ordering.
    let k0 = caster_batch_key(0, 1, 7, 4, 0);
    let k1 = caster_batch_key(1, 1, 7, 4, 0);
    let k2 = caster_batch_key(2, 3, 7, 4, 42);
    let k3 = caster_batch_key(3, 1, 7, 4, 42);
    assert!(k0 < k1 && k1 < k2 && k2 < k3);
    assert_eq!(caster_stage_of_key(k2), 2);

    // ClearRuns deduplication & minimal merging.
    let mut layers = [7, 7, 8, 2, 0, 1];
    let mut first = [0i32; 6];
    let mut count = [0i32; 6];
    let runs = caster_clear_runs(&mut layers, &mut first, &mut count);
    assert_eq!(runs, 2);
    assert_eq!((first[0], count[0]), (0, 3));
    assert_eq!((first[1], count[1]), (7, 2));
}

#[test]
fn a_cube_is_keyed_by_who_where_and_how_far() {
    let at = |x: f32| [x, 0.0, 0.0];
    assert!(!caster_cube_key_changed(true, 1, [0.0; 3], 10.0, 1, [0.0; 3], 6.0));
    assert!(caster_cube_key_changed(true, 1, [0.0; 3], 10.0, 1, [0.0; 3], 4.9));
    assert!(caster_cube_key_changed(true, 1, [0.0; 3], 10.0, 1, [0.0; 3], 10.1));
    assert!(caster_cube_key_changed(false, 1, at(0.0), 10.0, 1, at(0.0), 10.0));
    assert!(caster_cube_key_changed(true, 1, at(0.0), 10.0, 2, at(0.0), 10.0));
    assert_eq!(caster_cube_bake_far(false, 1, 10.0, 1, 10.0), 10.0);
    assert!((caster_cube_bake_far(true, 1, 10.0, 1, 11.0) - 13.75).abs() < 1e-4);
    assert_eq!(caster_cube_bake_far(true, 1, 13.75, 1, 11.0), 13.75);
    assert_eq!(caster_cube_bake_far(true, 1, 13.75, 1, 5.0), 5.0);
    // The room round a mover's ball is an angle: twice as far from the light, twice as much more.
    let pad = |d: f32| caster_hot_pad(d, 256);
    assert!((pad(10.0) - pad(0.0) - 2.0 * (pad(5.0) - pad(0.0))).abs() < 1e-5 && pad(0.0) > 0.0);
}

/// Nothing the sun's cull would take may lie outside the fit: a mover the cascade draws would never have it baked again.
#[test]
fn a_fit_holds_whoever_stands_up_the_light() {
    let n = 0.98f32.sqrt();
    let d = [0.3 / n, -0.5 / n, -0.8 / n];
    let fit = |t: f32, r: f32| caster_in_fit(d[0] * t, d[1] * t, d[2] * t, r, d, 10.0, 20.0);
    assert!(fit(0.0, 0.0) && fit(19.0, 0.0) && fit(-19.0, 0.0));
    assert!(!fit(30.0, 0.0) && fit(30.0, 11.0));
    assert!(!caster_in_fit(0.0, 40.0, 0.0, 0.0, d, 10.0, 20.0));
}

fn dyn_input(i: i32) -> CasterDynBakeInput {
    CasterDynBakeInput { rank: i, slot: i, page: i, bake_mask: CASTER_ALL_FACES, valid: 1, ..Default::default() }
}

fn select(cands: &[CasterDynBakeInput], held: &[u8], full: i32, frame: i32, cap: i32) -> (i32, [u8; 20]) {
    let mut act = [9; 20];
    let n = caster_select_dyn_bakes(cands, held, full, frame, cap, CASTER_DYN_FULL_NEAR, CASTER_DYN_HOLD_MAX, &mut act[..cands.len()]);
    (n, act)
}

#[test]
fn pages_past_the_budget_wait_and_none_for_ever() {
    let mut held = [0u8; CASTER_MAX_CUBES];
    let all: [_; 20] = core::array::from_fn(|i| dyn_input(i as i32));
    // The near ones are baked though the budget is less.
    let (n, act) = select(&all[..16], &held, 16, 0, 2);
    assert_eq!((n, &act[..5]), (4, &[DYN_ACT_BAKE, DYN_ACT_BAKE, DYN_ACT_BAKE, DYN_ACT_BAKE, DYN_ACT_HOLD_BUDGET][..]));
    assert!(act[4..16].iter().all(|a| *a == DYN_ACT_HOLD_BUDGET));
    // One never baked and one that has to be do not wait, and count.
    let mut twelve = all;
    (twelve[11].forced, twelve[10].valid) = (1, 0);
    let (n, act) = select(&twelve[..12], &held, 12, 0, 8);
    let baked = |i: usize| act[i] == DYN_ACT_BAKE;
    assert_eq!((n, [0, 3, 4, 5, 6, 9, 10, 11].map(baked)), (8, [true, true, true, true, false, false, true, true]));
    let mut ten = all;
    for (i, c) in ten[..10].iter_mut().enumerate() {
        (c.forced, c.valid) = ((i % 2 == 0).into(), (i % 2 == 0).into());
    }
    assert_eq!(select(&ten[..10], &held, 12, 0, 8).0, 10);
    // A page nothing happened in costs nothing; and without a budget all are baked.
    let mut clean = all;
    clean[..4].iter_mut().for_each(|c| c.bake_mask = 0);
    let (n, act) = select(&clean[..12], &held, 12, 0, 8);
    assert_eq!((n, act[0], act[3], act[4], act[11]), (8, DYN_ACT_SKIP_CLEAN, DYN_ACT_SKIP_CLEAN, DYN_ACT_BAKE, DYN_ACT_BAKE));
    assert_eq!(select(&all[..16], &held, 16, 0, 0).0, 16);
    // A far one waits for its turn, unless it already waited for the budget.
    let far = [CasterDynBakeInput { rank: 20, slot: 0, page: 20, ..dyn_input(0) }];
    assert_eq!((select(&far, &held, 12, 1, 8).0, select(&far, &held, 12, 1, 8).1[0]), (0, DYN_ACT_HOLD_CADENCE));
    held[20] = 1;
    assert_eq!((select(&far, &held, 12, 1, 8).0, select(&far, &held, 12, 1, 8).1[0]), (1, DYN_ACT_BAKE));
    held[20] = 0;
    // Twenty lights in a crowd over twelve frames.
    let mut baked = [0; 20];
    for f in 0..12 {
        let (n, act) = select(&all, &held, 12, f, CASTER_DYN_BAKE_CAP);
        assert!(n <= CASTER_DYN_BAKE_CAP);
        for (i, a) in act.into_iter().enumerate() {
            match a {
                DYN_ACT_BAKE => (baked[i], held[i]) = (baked[i] + 1, 0),
                DYN_ACT_HOLD_BUDGET => held[i] += 1,
                _ => {}
            }
        }
        assert!(held.iter().all(|h| i32::from(*h) <= CASTER_DYN_HOLD_MAX));
    }
    assert!(baked[..4].iter().all(|n| *n == 12) && baked[4..].iter().all(|n| *n >= 2), "{baked:?}");
}

// ===========================================================================
// 2. LightmapBake Tests
// ===========================================================================

#[test]
fn lightmap_hold_band_slice_and_union_fixes() {
    // Fix 1: Drained with quiet_from = i32::MIN must NOT wrap negative!
    assert!(!lm_drained(100, i32::MAX, 16, 99.0, 0.5));
    assert!(lm_drained(100, i32::MIN, 16, 0.0, 0.5));
    assert!(!lm_drained(100, 90, 16, 0.1, 0.5));
    assert!(lm_drained(106, 90, 16, 0.1, 0.5));
    assert!(lm_drained(95, 90, 16, 0.6, 0.5));

    // Fix 2: BandRows with w <= 0 or row >= h safely returns 0 instead of div-by-zero / infinite loop.
    assert_eq!(lm_band_rows(0, 4096, 0), 0);
    assert_eq!(lm_band_rows(-16, 4096, 0), 0);
    assert_eq!(lm_band_rows(4096, 4096, 4096), 0);
    assert_eq!(lm_band_rows(4096, 4096, 0), 340);
    assert_eq!(lm_band_rows(4096, 4096, 4080), 16);
    assert_eq!(lm_band_rows(16, 16, 0), 16);
    let mut row = 0;
    let mut bands = 0;
    while row < 4096 {
        let step = lm_band_rows(4096, 4096, row);
        assert!(step > 0);
        row += step;
        bands += 1;
    }
    assert_eq!(bands, 13);

    // Fix 3: SliceEnd overflow safety near i64::MAX.
    assert_eq!(lm_slice_end(i64::MAX - 5, i64::MAX, 100), i64::MAX);
    assert_eq!(lm_slice_end(90, 100, 30), 100);

    // Fix 4: ClaimsIn overflow safety.
    assert!(lm_claims_in(true, i32::MAX, i32::MAX));
    assert!(!lm_claims_in(true, 4, 10));
    assert!(lm_claims_in(true, 5, 10));

    // Fix 5: PackOverBudget with frequency <= 0 returns false.
    assert!(!lm_pack_over_budget(1000, 0, false));
    assert!(!lm_pack_over_budget(1000, -1, false));
    assert!(lm_pack_over_budget(3000, 1_000_000, false));
    assert!(!lm_pack_over_budget(3000, 1_000_000, true));

    // Blob name validation blocks path traversal & uppercase.
    assert!(lm_is_blob_name(b"0123456789abcdef.lmp"));
    assert!(!lm_is_blob_name(b"0123456789ABCDEF.lmp"));
    assert!(!lm_is_blob_name(b"../56789abcdef01.lmp"));
    assert!(!lm_is_blob_name(b"short.lmp"));

    // Area union validation rejects zero width/height and unaligned coords.
    assert!(lm_validate_area_union(0, 4, 16, 32, 256, 128));
    assert!(!lm_validate_area_union(0, 4, 16, 32, 0, 128));
    assert!(!lm_validate_area_union(0, 4, 15, 32, 256, 128));
    assert!(!lm_validate_area_union(4, 4, 0, 0, 64, 64));

    // BakeFraction bounds & zero denominator.
    assert_eq!(lm_bake_fraction(0, 9, 0), 0.0);
    assert_eq!(lm_bake_fraction(0, 4, 4), 0.5);
    assert_eq!(lm_bake_fraction(1, 4, 4), 1.0);

    // Dominant phase.
    assert_eq!(lm_dominant_phase(&[1, 5, 3]), 1);
    assert_eq!(lm_dominant_phase(&[5, 1, 3]), 0);
    assert_eq!(lm_dominant_phase(&[]), 0);
}

/// Steps an area's change once a frame of 16 ms, from `from` to `to`: the frame it opened on, if it did.
fn show(s: &mut LmShow, from: i32, to: i32, landed: i32, coming: i32, detail_in: bool) -> Option<i32> {
    const SWEEP: i32 = 160;
    (from..to).find(|f| {
        *s = lm_show_step(*s, landed, coming, detail_in, *f, *f as i64 * 16, SWEEP);
        s.open != 0
    })
}

/// A crowded outdoor area's first visit: 13,142 rects on one page, which land in two halves and a rest.
#[test]
fn an_area_changes_to_baked_light_as_a_whole() {
    let mut s = LmShow::default();
    assert_eq!(show(&mut s, 0, 1000, 0, 0, true), None, "nothing has landed");
    assert_eq!(show(&mut s, 1000, 1200, 6578, 6564, true), None, "half an area is in");
    // Past the last frame that lacked more than one in twenty, a whole sweep has to find nothing else.
    assert_eq!(show(&mut s, 1200, 2000, 12_959, 183, true), Some(1199 + 160));
    assert_eq!(show(&mut s, 2000, 2001, 0, 13_142, false), Some(2000), "a late arrival does not take the light back");
}

#[test]
fn the_change_to_baked_light_waits_for_the_detail_but_not_for_ever() {
    let mut s = LmShow { busy_ms: 0, busy_frame: 0, ..Default::default() };
    // The detail is in after 300 frames.
    assert_eq!(show(&mut s, 1, 300, 8000, 0, false), None);
    assert_eq!(show(&mut s, 300, 400, 8000, 0, true), Some(300));
    // The detail never settles: thirty seconds of 16 ms frames.
    s = LmShow::default();
    assert_eq!(show(&mut s, 1, 5000, 8000, 0, false), Some(1875));
    // A second batch of surfaces turns up in the middle of the sweep, and the wait starts over.
    s = LmShow::default();
    assert_eq!(show(&mut s, 1, 100, 500, 0, true), None);
    assert_eq!(show(&mut s, 100, 101, 500, 7500, true), None);
    assert_eq!(show(&mut s, 101, 1000, 8000, 0, true), Some(260));
    // Whatever the clocks hold, nothing overflows.
    let far = LmShow { busy_ms: i64::MIN, busy_frame: i32::MIN, ..Default::default() };
    assert_eq!(lm_show_step(far, i32::MAX, 1, false, i32::MAX, i64::MAX, i32::MAX).open, 1);
    assert_eq!(lm_show_step(far, i32::MAX, i32::MAX, true, 0, 0, 0).open, 0);
}

#[test]
fn a_twentieth_of_the_surfaces_may_change_on_their_own() {
    assert_eq!([(0, 0), (1, 0), (1, 19), (1, 20), (657, 13_142), (658, 13_142)].map(|(some, all)| lm_few(some, all)), [true, false, false, true, true, false]);
    assert!(!lm_few(i32::MAX, i32::MAX) && lm_few(i32::MIN, 0));
}

#[test]
fn the_baseline_packs_first_and_the_detail_from_the_player_outward() {
    // The third tier is the baseline, wherever it lies.
    assert_eq!((lm_pack_ring(0.0, 2, 2), lm_pack_ring(500.0, 3, 2)), (-1, -1));
    // A single tier is a baseline too.
    assert_eq!(lm_pack_ring(5.0, 0, 0), -1);
    assert_eq!([0.0, 9.9, 10.1, 39.0, 79.0].map(|d| lm_pack_ring(d, 0, 2)), [0, 0, 1, 3, 7]);
    assert_eq!((lm_pack_ring(f32::NAN, 1, 2), lm_pack_ring(f32::INFINITY, 0, 2)), (i32::MAX, i32::MAX));
}

// ===========================================================================
// 3. AlloyLights Tests
// ===========================================================================

#[test]
fn alloy_lights_atten_hysteresis_ordering_and_slot_word() {
    // Fix: tiny minIntensity or huge cutoffMult overflowing to +Inf must be rejected!
    let inf_att = lights_latch_atten(1e-30, 1.5, 1e20);
    assert_eq!(inf_att.valid, 0);
    let inv_att = lights_latch_atten(2.0, 1.0, 1.0);
    assert_eq!(inv_att.valid, 0);
    let ok_att = lights_latch_atten(0.5, 1.5, 1.0);
    assert_eq!(ok_att.valid, 1);
    assert!(((1.0 / ok_att.mi) - 1.5f32.powf(2.2)).abs() < 1e-3);

    // SssK negative/NaN guard.
    assert!((lights_sss_k(0.38) - 0.6262).abs() < 1e-3);
    assert_eq!(lights_sss_k(-1.0), 1.0);
    assert_eq!(lights_sss_k(f32::NAN), 1.0);

    // Adaptive bin cap hysteresis matching AlloyLights.SelfCheck.
    assert_eq!(lights_effective_bin_cap(0, 10, 0, 64), 0);
    assert_eq!(lights_effective_bin_cap(0, LIGHTS_ADAPTIVE_ENTER_LO, 0, 64), 32);
    assert_eq!(lights_effective_bin_cap(0, LIGHTS_ADAPTIVE_ENTER_HI, 0, 64), 24);
    assert_eq!(lights_effective_bin_cap(0, LIGHTS_ADAPTIVE_START, 32, 64), 32);
    assert_eq!(lights_effective_bin_cap(0, LIGHTS_ADAPTIVE_EXIT_LO, 32, 64), 0);
    assert_eq!(lights_effective_bin_cap(0, LIGHTS_ADAPTIVE_MID, 24, 64), 24);
    assert_eq!(lights_effective_bin_cap(0, LIGHTS_ADAPTIVE_EXIT_HI, 24, 64), 32);

    // Static bit-128 roundtrip.
    let w = lights_pack_slot_word(5, true, false, 12);
    assert!(lights_is_static_word(w));
    assert_eq!(lights_decode_slot(w), 5);
    assert_eq!(lights_decode_set_index(w), 12);
    assert!(!lights_is_static_word(lights_pack_slot_word(5, true, true, 12)));

    // Light ranking matching AlloyLights.SelfCheck lines 521-547.
    let pos = [
        [50.0, 0.0, 0.0, 10.0],
        [2.0, 0.0, 0.0, 15.0],
        [0.0, 0.0, 0.0, 0.0],
        [8.0, 0.0, 0.0, 20.0],
        [30.0, 0.0, 0.0, 20.0],
        [1.0, 0.0, 0.0, 18.0],
    ];
    let col = [
        [0.2, 0.2, 0.2],
        [1.0, 0.9, 0.8],
        [1.0, 1.0, 1.0],
        [0.8, 0.6, 0.4],
        [0.3, 0.3, 0.4],
        [1.0, 0.8, 0.6],
    ];
    let slots = [-1, -1, -1, 3, -1, 0];
    let amb = [0u8, 0, 0, 0, 1, 0];
    let mut ord = [0i32; 6];
    let mut keys = [0.0f32; 6];
    let res = lights_order(&pos, &col, &slots, &amb, [0.0; 3], &mut ord, &mut keys);
    assert_eq!((res.kept, res.cube_count), (5, 2));
    assert_eq!(&ord[..5], &[5, 3, 4, 1, 0]);
}

// ===========================================================================
// 4. FogVolume, SceneFog & LUT Tests
// ===========================================================================

#[test]
fn fog_bank_cull_reach_and_far_view() {
    // vfog.top 15 at a 60 m fog end: whole to 3.75 m, thinning by e every 4.5 m.
    let b = fog_bank_for(15.0, true, 60.0);
    assert!((b.floor - 3.75).abs() < 1e-5 && (b.scale - 4.5).abs() < 1e-5 && b.height == 15.0 && b.top == 15.0);
    // 240 m is four reference ends: sqrt(4) = twice the height. 6000 m stops at three times.
    assert!((fog_bank_for(15.0, true, 240.0).height - 30.0).abs() < 1e-4);
    assert!((fog_bank_for(15.0, true, 6000.0).height - 45.0).abs() < 1e-4);
    // A shorter fog, no area fog and bad input keep the knob's own height.
    assert_eq!(fog_bank_for(15.0, true, 30.0).height, 15.0);
    assert_eq!(fog_bank_for(15.0, false, 240.0).height, 15.0);
    assert_eq!(fog_bank_for(15.0, true, f32::NAN).height, 15.0);
    assert_eq!(fog_bank_for(f32::NAN, true, 60.0), FogBankOut::default());

    // 15..60 m, no haze: wall ln 100 / 22.5 = 0.204674 /m, so base 60 - 22.5 = 37.5 and span 22.5 --
    // at a whole bank the reach is the opaque distance, 60 m.
    let r = fog_cull_reach(true, 15.0, 60.0, 0.0, -1.0, 1.0);
    assert!((r.base - 37.5).abs() < 1e-3 && (r.span - 22.5).abs() < 1e-3);
    assert!((r.base + r.span - fog_opaque_distance(true, 15.0, 60.0, 0.0, -1.0, 1.0)).abs() < 1e-3);
    assert_eq!(fog_cull_reach(false, 15.0, 60.0, 0.0, -1.0, 1.0), FogCullReachOut::default());
    assert_eq!(fog_cull_reach(true, 15.0, 60.0, 0.0, -1.0, 0.0), FogCullReachOut::default());
    assert_eq!(fog_cull_reach(true, f32::NAN, f32::NAN, f32::NAN, f32::NAN, f32::NAN), FogCullReachOut::default());

    // The far plane: the knob's metres out from the player, never nearer than it was.
    assert_eq!(fog_far_view(85.0, true, true, 300.0, 25.0), 325.0);
    assert_eq!(fog_far_view(500.0, true, true, 300.0, 25.0), 500.0);
    assert_eq!(fog_far_view(85.0, false, true, 300.0, 25.0), 85.0);
    assert_eq!(fog_far_view(85.0, true, false, 300.0, 25.0), 85.0);
    assert_eq!(fog_far_view(85.0, true, true, 0.0, 25.0), 85.0);
    assert_eq!(fog_far_view(85.0, true, true, 300.0, -1.0), 85.0);
    assert_eq!(fog_far_view(85.0, true, true, f32::NAN, 25.0), 85.0);
    assert_eq!(fog_far_view(f32::NAN, true, true, 300.0, 25.0), 0.0);
}

#[test]
fn fog_medium_tile_mask_and_nan_safety() {
    // MediumFor oracle from FogVolume.SelfCheck.
    let m = fog_medium_for(true, 15.0, 60.0, 0.0, 0.12, -1.0, 1.0);
    assert!((m.haze * 60.0 - 0.552620).abs() < 1e-4);
    let opaque = fog_opaque_distance(true, 15.0, 60.0, 0.12, -1.0, 1.0);
    assert!((opaque - 63.068).abs() < 0.02);

    // Negative start & extreme negative start stay finite and exact.
    let neg = fog_medium_for(true, -200.0, 45.0, 0.0, 0.12, -1.0, 1.0);
    assert!(neg.wall.is_finite() && neg.wall > 0.0);

    // Adversarial NaN/Inf/zero inputs must never produce NaN!
    let nan_m = fog_medium_for(true, f32::NAN, f32::NAN, f32::NAN, f32::NAN, f32::NAN, f32::NAN);
    assert!(nan_m.haze.is_finite() && nan_m.wall.is_finite());
    assert!(fog_opaque_distance(true, f32::NAN, 60.0, 0.12, -1.0, f32::NAN).is_infinite());
    assert!(scene_fog_opaque_distance(false, true, 15.0, 60.0, 0.12, 0.0, 0.0, -1.0, f32::NAN).is_infinite());

    // TileMask boundary bits (including bit 31) and OOB rejection.
    let mut rows = [0u32; 32];
    let live = [1u8, 1, 1, 1];
    let border = [0u8, 0, 0, 1];
    let gx = [0, 31, 32, 5];
    let gy = [0, 31, 0, 5];
    let fogged = [1u8, 1, 1, 1];
    let blank = [0u8, 0, 0, 0];
    let tm = fog_tile_mask_build(&live, &border, &gx, &gy, &fogged, &blank, &mut rows);
    assert_eq!((tm.any, tm.w, tm.h), (1, 32, 32));
    assert_eq!(rows[0], 1u32);
    assert_eq!(rows[31], 1u32 << 31);
}

#[test]
fn lut_parser_sanitizer_policy_and_crossfade() {
    // Valid 2x2x2 .cube with UTF-8 BOM and custom domain.
    let cube_bytes = b"\xEF\xBB\xBF# Comment\r\nTITLE \"Swap\"\r\nDOMAIN_MIN 0.1 0.1 0.1\r\nDOMAIN_MAX 0.9 0.9 0.9\r\nLUT_3D_SIZE 2\r\n0 0 0\r\n0 1 0\r\n0 0 1\r\n0 1 1\r\n1 0 0\r\n1 1 0\r\n1 0 1\r\n1 1 1\r\n";
    let mut rgb = vec![0.0f32; 8 * 3];
    let hdr = lut_parse_cube(cube_bytes, Some(&mut rgb));
    assert_eq!(hdr.err, LUT_ERR_OK);
    assert_eq!((hdr.size, hdr.entry_count), (2, 8));
    assert!((hdr.scale_x - 0.625).abs() < 1e-5);
    assert!((hdr.bias_x - 0.1875).abs() < 1e-5);
    assert_eq!(&rgb[3..6], &[0.0, 1.0, 0.0]);
    assert_eq!(&rgb[12..15], &[1.0, 0.0, 0.0]);

    // Malformed .cube files: 1D, size overflow, NaN triple, degenerate domain, HDR Half-overflow clamping.
    assert_eq!(lut_parse_cube(b"LUT_1D_SIZE 256\n0 0 0\n", None).err, LUT_ERR_1D_UNSUPPORTED);
    assert_eq!(lut_parse_cube(b"LUT_3D_SIZE 99999999\n", None).err, LUT_ERR_BAD_SIZE);
    assert_eq!(lut_parse_cube(b"LUT_3D_SIZE 2\nNaN 0 0\n", None).err, LUT_ERR_BAD_TRIPLE);
    assert_eq!(
        lut_parse_cube(
            b"DOMAIN_MIN 0 0 0\nDOMAIN_MAX 1e-38 1 1\nLUT_3D_SIZE 2\n0 0 0\n0 0 0\n0 0 0\n0 0 0\n0 0 0\n0 0 0\n0 0 0\n0 0 0\n",
            None
        ).err,
        LUT_ERR_INVERTED_DOMAIN
    );
    // Extreme finite float > 65504 clamps to LUT_HALF_MAX instead of becoming Half::INFINITY.
    let mut hdr_rgb = vec![0.0f32; 8 * 3];
    let hdr_ok = lut_parse_cube(
        b"LUT_3D_SIZE 2\n1e20 0 0\n0 0 0\n0 0 0\n0 0 0\n0 0 0\n0 0 0\n0 0 0\n0 0 0\n",
        Some(&mut hdr_rgb),
    );
    assert_eq!(hdr_ok.err, LUT_ERR_OK);
    assert_eq!(hdr_rgb[0], LUT_HALF_MAX);

    // ResRef sanitizer & Hald CLUT.
    let mut buf = [0u8; 16];
    let n = lut_sanitize_resref(b"  AR_Crypt_01 \n", &mut buf);
    assert_eq!(&buf[..n], b"ar_crypt_01");
    assert_eq!(lut_sanitize_resref(b"has spaces", &mut buf), 0);
    assert_eq!(lut_hald_cube_size(512, 512), 64);
    assert_eq!(lut_hald_cube_size(20, 10), 0);
    assert!(lut_tga_is_strip(256, 16));

    // Crossfade state machine + NaN immunity.
    let mut st = LutFadeStatePod::default();
    let s0 = lut_step_fade(&mut st, 1, 1.0, 1.0, 10.0);
    assert_eq!(s0.cur_id, 1);
    assert!((s0.cur_w - 1.0).abs() < 1e-5);
    let _ = lut_step_fade(&mut st, 2, 0.8, 0.2, 10.0);
    let s1 = lut_step_fade(&mut st, 2, 0.8, 0.2, 10.1);
    assert_eq!((s1.cur_id, s1.prev_id), (2, 1));
    assert!((s1.cur_w - 0.4).abs() < 1e-5 && (s1.prev_w - 0.5).abs() < 1e-5);
    // Inject NaN time and NaN strength — weights must stay finite and bounded in [0, 1].
    let s_nan = lut_step_fade(&mut st, 2, f32::NAN, f32::NAN, f64::NAN);
    assert!(s_nan.cur_w.is_finite() && s_nan.prev_w.is_finite() && s_nan.cur_w + s_nan.prev_w <= 1.0);
}

// ===========================================================================
// SceneFog sky: the frame's close and the skyfade band
// ===========================================================================

#[test]
fn scene_fog_end_sky_keeps_clears_and_sets() {
    let mut m = [9.0f32; 3];
    assert_eq!(scene_fog_end_sky([1.0, 1.0, 1.0], 0.0, &mut m), SKY_END_KEEP);
    assert_eq!(m, [9.0; 3], "a frame that staged nothing writes no colour");
    assert_eq!(scene_fog_end_sky([0.0; 3], 1.0, &mut m), SKY_END_CLEAR, "a void dome clears the term");
    assert_eq!(scene_fog_end_sky([0.0; 3], f32::NAN, &mut m), SKY_END_CLEAR, "a NaN weight clears, as the C# did");
    assert_eq!(scene_fog_end_sky([f32::INFINITY, 0.0, 0.0], 1.0, &mut m), SKY_END_CLEAR);
    let night = [0.004f32, 0.006, 0.015];
    assert_eq!(scene_fog_end_sky([night[0] * 2.0, night[1] * 2.0, night[2] * 2.0], 2.0, &mut m), SKY_END_SET);
    assert!((m[0] - night[0]).abs() < 1e-7 && (m[2] - night[2]).abs() < 1e-7, "a dark night dome still arms it");
}

#[test]
fn scene_fog_skyfade_tint_matches_scenefog() {
    use super::alloy_lights::pow_pos_f32;
    let fog = [0.5f32, 0.25, 0.125];
    let one = [1.0f32; 3];
    let zero = [0.0f32; 3];
    let lin = |v: f32| pow_pos_f32(v, LIGHTS_SRGB_GAMMA);
    // sky 0: the author's colour byte for byte
    let c = scene_fog_skyfade_tint(fog, None, 0.0, true, false, one, one, zero, 0.0, 0.0);
    assert_eq!((c.x, c.y, c.z), (0.5, 0.25, 0.125));
    // sky 1: exactly the sky colour, round-tripped
    let sky = [lin(0.25), lin(0.5), lin(1.0)];
    let c = scene_fog_skyfade_tint(fog, None, 1.0, true, false, sky, one, zero, 0.0, 0.0);
    assert!((c.x - 0.25).abs() < 1e-3 && (c.z - 1.0).abs() < 1e-3);
    // no sky staged, or a blind view: the author's colour whatever the mix
    let c = scene_fog_skyfade_tint(fog, None, 1.0, false, false, sky, one, zero, 0.0, 0.0);
    assert_eq!(c.x, 0.5);
    let c = scene_fog_skyfade_tint(fog, None, 1.0, true, true, sky, one, zero, 0.0, 0.0);
    assert_eq!(c.x, 0.5);
    // the volume's horizon wins, encoded
    let c = scene_fog_skyfade_tint(fog, Some([lin(0.75), 0.0, f32::NAN]), 1.0, true, false, sky, one, zero, 0.0, 0.0);
    assert!((c.x - 0.75).abs() < 1e-3 && c.y == 0.0 && c.z == 0.0);
    // a storm alone tints the author's colour; a half tint darkens it
    let half = [0.5f32; 3];
    let c = scene_fog_skyfade_tint(fog, None, 0.0, false, false, sky, half, zero, 1.0, 0.0);
    assert!((c.x - pow_pos_f32(lin(0.5) * 0.5, 1.0 / LIGHTS_SRGB_GAMMA)).abs() < 1e-5);
    // a flash with no storm strength still runs the storm arm
    let c = scene_fog_skyfade_tint(fog, None, 0.0, false, false, sky, one, [0.1, 0.0, 0.0], 0.0, 0.5);
    assert!(c.x > 0.5);
    // a NaN author colour under the storm encodes to 0, never NaN
    let c = scene_fog_skyfade_tint([f32::NAN, 0.25, 0.125], None, 0.0, false, false, sky, one, zero, 1.0, 0.0);
    assert_eq!(c.x, 0.0);
}
