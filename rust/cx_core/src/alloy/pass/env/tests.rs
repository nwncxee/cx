//! Unit and adversarial edge-case tests for `alloy::pass::env` (Phase 18 Slice 5).

use alloc::vec;

use super::*;

#[test]
fn weather_rows_and_storm_state_machines() {
    let mut kinds = [WEATHER_KIND_NONE; WEATHER_MAX_ROWS];
    weather_parse_row_list(b"1, 3, 6, 9, 0, 32, bad, 999", WEATHER_KIND_RAIN, &mut kinds);
    weather_parse_row_list(b"2,4,5,10", WEATHER_KIND_SNOW, &mut kinds);
    assert_eq!(weather_kind_of(&kinds, 0), WEATHER_KIND_NONE);
    assert_eq!(weather_kind_of(&kinds, 1), WEATHER_KIND_RAIN);
    assert_eq!(weather_kind_of(&kinds, 2), WEATHER_KIND_SNOW);
    assert_eq!(weather_kind_of(&kinds, 9), WEATHER_KIND_RAIN);
    assert_eq!(weather_kind_of(&kinds, 10), WEATHER_KIND_SNOW);
    assert_eq!(weather_kind_of(&kinds, 7), WEATHER_KIND_NONE);
    assert_eq!(weather_kind_of(&kinds, 255), WEATHER_KIND_NONE);

    assert_eq!(weather_draws_where(true, true), WEATHER_SITE_AFTER_UPSCALE);
    assert_eq!(weather_draws_where(false, true), WEATHER_SITE_AFTER_TAA);
    assert_eq!(weather_draws_where(false, false), WEATHER_SITE_SCENE);
    assert!(weather_motion_wanted(false, true, false));
    assert!(!weather_motion_wanted(true, true, false));
    assert!(!weather_motion_wanted(false, true, true));

    assert_eq!(weather_esm_size_for(-10), 0);
    assert_eq!(weather_esm_size_for(256), 256);
    assert_eq!(weather_esm_size_for(2048), WEATHER_SNOW_FIELD_MAX);
    assert_eq!(weather_shelter_size_for(false, 2048), 0);
    assert_eq!(weather_shelter_size_for(true, 2048), WEATHER_SHELTER_SIZE_MAX);
    assert_eq!(weather_edge_taps_clamp(0), 1);
    assert_eq!(weather_edge_taps_clamp(99), WEATHER_EDGE_TAPS_MAX);

    // Density & veil NaN guards
    assert_eq!(weather_clamp_density_pct(f32::NAN), 0.0);
    assert_eq!(weather_clamp_density_pct(f32::INFINITY), 0.0);
    assert_eq!(weather_clamp_density_pct(-5.0), 0.0);
    assert_eq!(weather_clamp_density_pct(150.0), 1.0);
    assert!((weather_clamp_density_pct(50.0) - 0.5).abs() < 1e-6);
    assert!((weather_veil_share(true, WEATHER_KIND_SNOW, 1.0, 1.0) - 0.5).abs() < 1e-6);
    assert_eq!(weather_veil_share(true, WEATHER_KIND_RAIN, f32::NAN, 1.0), 0.0);

    // Fall vector & phase wrap NaN/neg-dt resilience
    let fall_nan = weather_compute_fall(EnvVec2 { x: f32::NAN, y: f32::INFINITY }, 1.0);
    assert!(v3_finite(fall_nan) && (fall_nan.z + 1.0).abs() < 1e-5);
    let ph = weather_step_phase(WEATHER_PHASE_WRAP - 0.5, WEATHER_WOBBLE_WRAP - 0.05, 0.1, 10.0);
    assert!(ph.phase >= 0.0 && ph.phase < WEATHER_PHASE_WRAP);
    assert!(ph.wobble >= 0.0 && ph.wobble < WEATHER_WOBBLE_WRAP);
    let ph_nan = weather_step_phase(f64::NAN, f32::NAN, -1.0, f32::NAN);
    assert!(ph_nan.phase.is_finite() && ph_nan.wobble.is_finite());

    // CoverDir hysteresis
    let mut cdir = CoverDirStatePod::default();
    let r0 = weather_cover_dir_update(false, EnvVec3 { x: 0.0, y: 0.0, z: -1.0 }, 3.0, &mut cdir);
    assert!((r0.z + 1.0).abs() < 1e-6);
    let s0 = weather_cover_dir_update(true, EnvVec3 { x: 1.0, y: 0.0, z: -1.0 }, 15.0, &mut cdir);
    assert!(v3_finite(s0) && s0.x > 0.2 && s0.z < -0.9);
    let s_nan = weather_cover_dir_update(false, EnvVec3 { x: f32::NAN, y: 0.0, z: 0.0 }, f32::NAN, &mut cdir);
    assert!(v3_finite(s_nan));

    let sp = weather_shelter_params(f32::NAN, f32::NAN, f32::NAN);
    assert!(sp.x.is_finite() && sp.y >= EDGE_KERNEL_MIN_M && sp.z == 0.0);
}

#[test]
fn storm_strength_lightning_color_and_bolts() {
    assert_eq!(storm_effective_chance(0, 80), 80);
    assert_eq!(storm_effective_chance(60, 0), 60);
    assert_eq!(storm_effective_chance(250, 0), 100);
    assert_eq!(storm_clamp_stroke_count(0), 2);
    assert_eq!(storm_clamp_stroke_count(9), STORM_MAX_STROKES);
    assert_ne!(storm_next_u32(0), 0);
    assert_eq!(storm_thunder_slot_find(&[1, 1, 0, 1]), 2);
    assert_eq!(storm_thunder_slot_find(&[1, 1, 1, 1]), -1);
    assert_eq!(storm_cooldown_step_ms(500, 200), 300);
    assert_eq!(storm_cooldown_step_ms(500, 900), 0);

    // Monotonic storm ramp & NaN dt protection
    let mut s = 0.0f32;
    for _ in 0..60 {
        let next = storm_step_strength(s, true, 1.0, 80, 0.1, false);
        assert!(next >= s && next <= 1.0);
        s = next;
    }
    assert!(s > 0.5);
    assert_eq!(storm_step_strength(s, true, 1.0, 80, f32::NAN, false), s);
    assert_eq!(storm_step_strength(s, true, 1.0, 80, -0.5, false), s);

    // StormColor parsing matching Weather.StormColor.cs SelfCheck
    assert_eq!(storm_try_parse_color(b"").valid, 0);
    assert_eq!(storm_try_parse_color(b"auto").valid, 0);
    let hex_red = storm_try_parse_color(b"#ff2010");
    assert!(hex_red.valid == 1 && hex_red.linear.x > 0.9 && hex_red.linear.y < 0.05 && hex_red.linear.z < 0.02);
    let hex_green = storm_try_parse_color(b"#3f6");
    assert!(hex_green.valid == 1 && hex_green.linear.y > 0.9 && hex_green.linear.y > hex_green.linear.x);
    let violet = storm_try_parse_color(b"violet");
    assert!(violet.valid == 1 && violet.linear.z > violet.linear.y && violet.linear.x > violet.linear.y);
    let rgb_gold = storm_try_parse_color(b"1.0, 0.8, 0.1");
    assert!(rgb_gold.valid == 1 && rgb_gold.linear.x > rgb_gold.linear.z && rgb_gold.linear.y > rgb_gold.linear.z);
    let rgb255 = storm_try_parse_color(b"255, 128, 0");
    assert!(rgb255.valid == 1 && rgb255.linear.x > 0.99 && rgb255.linear.z == 0.0);
    assert_eq!(storm_try_parse_color(b"#000000").valid, 0);
    assert!(!storm_is_chromatic(EnvVec3 { x: f32::NAN, y: 1.0, z: 0.0 }));

    // Palette derivation without blue bleed + NaN resilience
    let pal = storm_derive_lightning_palette(true, hex_red.linear, false);
    assert!(pal.peak.x > pal.peak.z && pal.tail.x > 0.95 && pal.tail.z < 0.05);
    let pal_nan = storm_derive_lightning_palette(true, EnvVec3 { x: f32::NAN, y: f32::INFINITY, z: 0.0 }, false);
    assert!(v3_finite(pal_nan.peak) && v3_finite(pal_nan.tail));

    // Lighting evaluation + zero-tau / NaN resilience
    let strokes = [
        StormStrokeDef { start: 0.025, peak: 0.95, flash_tau: 0.06, bolt_tau: 0.09 },
        StormStrokeDef { start: 0.12, peak: 0.8, flash_tau: 0.0, bolt_tau: f32::NAN },
    ];
    let eval_in = StormEvalIn {
        strength: 1.0,
        storm_mood: 1.0,
        storm_flash: 1.0,
        strike_age: 0.033,
        strike_duration: 0.6,
        strike_distance: 60.0,
        tint_linear: EnvVec3::default(),
        strike_active: 1,
        strike_is_sheet: 0,
        is_snow: 0,
        has_tint: 0,
    };
    let ev = storm_evaluate_lighting(&eval_in, &strokes);
    assert!(ev.flash_intensity > 0.15 && ev.bolt_intensity > 0.5 && ev.flash_diffuse.z >= ev.flash_diffuse.x);
    assert!(v3_finite(ev.flash_ambient) && v3_finite(ev.flash_diffuse) && v3_finite(ev.flash_fog));

    // Fractal bolt tree generation respects cap
    let mut rng = 0x1234_5678u32;
    let mut segs = [StormSegRec::default(); STORM_MAX_SEGS];
    let n_bolt = storm_build_forked_bolt(
        &mut rng,
        EnvVec3 { x: 40.0, y: 40.0, z: 60.0 },
        EnvVec3 { x: 42.0, y: 41.0, z: 0.0 },
        60.0,
        &mut segs,
    );
    assert!(n_bolt >= (1 << STORM_TRUNK_LEVELS) + 20 && n_bolt <= STORM_MAX_SEGS);
    let mut small = [StormSegRec::default(); 10];
    let n_crawl = storm_build_cloud_crawler(
        &mut rng,
        EnvVec3 { x: 0.0, y: 0.0, z: 60.0 },
        EnvVec3 { x: 50.0, y: 10.0, z: 62.0 },
        80.0,
        &mut small,
    );
    assert_eq!(n_crawl, 10);
}

#[test]
fn snow_on_the_ground_eases_to_its_amount_and_melts_when_nothing_keeps_it() {
    let at = |snow: f32| SurfaceIntegrators { snow, ..Default::default() };
    let tick = |from: f32, sec: usize, rain: bool, density: f32, cover: f32, lies: bool, told: bool| {
        (0..sec).fold(at(from), |s, _| surface_tick_step(s, 1.0, rain, density, 60.0, 180.0, 150.0, 1.0, cover, lies, told)).snow
    };
    // a light fall builds slowly, and never past the amount
    assert!((tick(0.0, 30, false, 0.2, 0.7, true, false) - 0.1).abs() < 1e-4);
    assert_eq!(tick(0.0, 600, false, 0.2, 0.7, true, false), 0.7);
    // an amount a server holds is reached at full pace, from above too
    assert_eq!(tick(0.0, 43, false, 0.2, 0.7, true, true), 0.7);
    let half_way = tick(0.9, 12, false, 0.2, 0.5, true, true);
    assert!((half_way - 0.7).abs() < 1e-4, "{half_way}");
    assert_eq!(tick(0.9, 30, false, 0.0, 0.5, true, true), 0.5);
    // nothing keeps it: gone within the melt time, three times as fast in rain
    assert!((tick(0.7, 15, false, 0.0, 0.0, false, false) - 0.6).abs() < 1e-4);
    assert!((tick(0.7, 15, true, 1.0, 0.0, false, false) - 0.4).abs() < 1e-4);
    assert_eq!(tick(0.7, 110, false, 0.0, 0.0, false, false), 0.0);
}

#[test]
fn weather_surface_tracks_map_splash_and_feet() {
    // Surface integrator + zero-time div-by-zero & NaN dt fixes
    let s0 = surface_tick_step(SurfaceIntegrators::default(), 0.1, true, 1.0, 60.0, 180.0, 150.0, 0.5, 0.0, false, false);
    assert!(s0.wet > 0.0 && s0.wet < 0.01 && s0.snow == 0.0);
    let s_zero = surface_tick_step(s0, 0.1, true, 1.0, 0.0, 0.0, 0.0, f32::NAN, f32::NAN, true, false);
    assert!(s_zero.wet.is_finite() && s_zero.snow.is_finite() && s_zero.puddle.is_finite());
    let s_nan = surface_tick_step(s0, f32::NAN, true, 1.0, 60.0, 180.0, 150.0, 0.5, 0.0, false, false);
    assert_eq!(s_nan, s0);

    // Exact integer track floor div & texel addressing (including huge coords past 2^24 where f32 lost precision!)
    for &g in &[i32::MIN, -20_000_001, -1025, -1024, -1, 0, 1, 1023, 1024, 20_000_001, i32::MAX] {
        let tx = track_floor_div(g);
        let addr = track_texel_addr(g, g);
        assert_eq!(addr.tx, tx);
        assert!(addr.lx >= 0 && addr.lx < TRACK_SIZE);
        assert!(addr.ly >= 0 && addr.ly < TRACK_SIZE);
        assert!((addr.index as usize) < TRACK_CELLS);
        assert_eq!((addr.tx as i64) * 1024 + (addr.lx as i64), g as i64);
    }

    // Tag roundtrip through u32 and f32 across signed tiles and all PrintKinds
    for &tx in &[-512, -128, -1, 0, 1, 255, 511] {
        for &ty in &[-512, -128, -1, 0, 1, 255, 511] {
            for &k in &[PRINT_KIND_WEATHER_SNOW, PRINT_KIND_SNOW, PRINT_KIND_SAND, PRINT_KIND_DIRT, PRINT_KIND_MUD] {
                let pf = track_pack_tag_f32(tx, ty, k);
                let u = track_unpack_tag_f32(pf);
                assert_eq!((u.tx, u.ty, u.kind), (tx, ty, k));
            }
        }
    }

    // TrackRowSpans matching all Weather.Tracks.cs SelfCheck cases + i32::MIN/MAX
    assert_eq!(track_row_spans(10, 5, false, TRACK_SIZE), TrackRowSpanOut { y0: 0, h0: 0, y1: 0, h1: 0 });
    assert_eq!(track_row_spans(10, 25, false, TRACK_SIZE), TrackRowSpanOut { y0: 10, h0: 16, y1: 0, h1: 0 });
    assert_eq!(track_row_spans(-10, -2, false, TRACK_SIZE), TrackRowSpanOut { y0: TRACK_SIZE - 10, h0: 9, y1: 0, h1: 0 });
    assert_eq!(track_row_spans(-5, 4, false, TRACK_SIZE), TrackRowSpanOut { y0: TRACK_SIZE - 5, h0: 5, y1: 0, h1: 5 });
    assert_eq!(track_row_spans(TRACK_SIZE - 4, TRACK_SIZE + 6, false, TRACK_SIZE), TrackRowSpanOut { y0: TRACK_SIZE - 4, h0: 4, y1: 0, h1: 7 });
    assert_eq!(track_row_spans(10, 20, true, TRACK_SIZE), TrackRowSpanOut { y0: 0, h0: TRACK_SIZE, y1: 0, h1: 0 });
    assert_eq!(track_row_spans(i32::MIN, i32::MAX, false, TRACK_SIZE), TrackRowSpanOut { y0: 0, h0: TRACK_SIZE, y1: 0, h1: 0 });

    // Foot ring wraparound
    let mut ring_idx = 0usize;
    for step in 1..=32usize {
        ring_idx = foot_ring_next(ring_idx);
        assert_eq!(ring_idx, step % FOOT_MAX);
    }
    assert!(foot_ring_next(usize::MAX) < FOOT_MAX);

    // MapFit matching Weather.Map.cs SelfCheck + +Inf/NaN fixes
    let mf1 = map_fit(EnvVec2 { x: 160.0, y: 160.0 }, 3.0);
    assert!(mf1.size == 480 && (mf1.tpm - 3.0).abs() < 1e-4);
    let mf2 = map_fit(EnvVec2 { x: 320.0, y: 320.0 }, 4.0);
    assert!(mf2.size == MAP_SIZE_MAX && (mf2.tpm - (MAP_SIZE_MAX as f32) / 320.0).abs() < 1e-4);
    let mf_inf = map_fit(EnvVec2 { x: f32::INFINITY, y: 100.0 }, 3.0);
    assert_eq!(mf_inf.size, 0);
    let mf_nan_tpm = map_fit(EnvVec2 { x: 100.0, y: 100.0 }, f32::NAN);
    assert!(mf_nan_tpm.size == MAP_SIZE_MIN && mf_nan_tpm.tpm.is_finite());

    // SoakFactor floor & monotonicity
    assert_eq!(map_soak_factor(0.5, 0.0), 1.0);
    assert!(map_soak_factor(0.05, 1.0) >= SOAK_FLOOR - 1e-4);
    assert_eq!(map_soak_factor(f32::NAN, f32::NAN), 1.0);

    // Splash wanted / tick / velocity NaN fixes
    assert_eq!(splash_wanted(0.6, true, f32::NAN, 200_000, 1.0), 0);
    assert_eq!(splash_wanted(1e30, true, 1.0, 200_000, 1.0), MAX_SPLASHES);
    assert_eq!(splash_wanted(0.6, false, 1.0, 200_000, 1.0), 0);
    let wrap = SPLASH_LIFE_SEC * (SPLASH_WRAP_SLICES as f32);
    assert!((splash_tick(wrap - 0.01, 0.02) - 0.01).abs() < 1e-3);
    assert_eq!(splash_tick(f32::NAN, -1.0), 0.0);

    let mut sv = SplashVelState { vel: EnvVec2::default(), was_c: EnvVec2::default(), was_t: -1.0 };
    splash_velocity_step(&mut sv, EnvVec2 { x: 0.0, y: 0.0 }, 1.0);
    for i in 1..=30 {
        let t = 1.0 + (i as f32) * 0.016;
        splash_velocity_step(&mut sv, EnvVec2 { x: 3.0 * (i as f32) * 0.016, y: 0.0 }, t);
    }
    assert!((sv.vel.x - 3.0).abs() < 0.1 && sv.vel.y.abs() < 1e-3);
    splash_velocity_step(&mut sv, EnvVec2 { x: 100.0, y: 0.0 }, 1.5);
    assert_eq!(sv.vel, EnvVec2::default());
    splash_velocity_step(&mut sv, EnvVec2 { x: f32::NAN, y: 0.0 }, 1.52);
    assert!(v2_finite(sv.vel));

    // PrintDepth zero-size protection + sole check
    let sole = PrintShapePod { toe_at: 0.05, toe_len: 0.085, toe_wide: 0.05, heel_at: -0.07, heel_len: 0.05, heel_wide: 0.04 };
    assert!(track_print_depth(EnvVec2 { x: 0.05, y: 0.0 }, EnvVec2 { x: 1.0, y: 0.0 }, &sole) > 0.99);
    let deg_shape = PrintShapePod::default();
    assert_eq!(track_print_depth(EnvVec2 { x: 0.0, y: 0.0 }, EnvVec2 { x: 1.0, y: 0.0 }, &deg_shape), 0.0);

    // Surface text classification
    assert_eq!(track_classify_surface_text(b"Snow", b"Snow", b"SW"), PRINT_KIND_SNOW);
    assert_eq!(track_classify_surface_text(b"MuddyRoad", b"****", b"DT"), PRINT_KIND_MUD);
    assert_eq!(track_classify_surface_text(b"Stone", b"Stone", b"ST"), PRINT_KIND_NONE);
    assert_eq!(track_resolve_print_kind(true, PRINT_KIND_NONE, FOOTPRINT_MODE_OFF), PRINT_KIND_NONE);
    assert_eq!(track_resolve_print_kind(true, PRINT_KIND_NONE, FOOTPRINT_MODE_AUTO), PRINT_KIND_WEATHER_SNOW);
    assert_eq!(track_resolve_print_kind(false, PRINT_KIND_NONE, FOOTPRINT_MODE_ON), PRINT_KIND_SAND);

    // Feet plant + closest point on tri
    let mut feet = [
        FootPod { along: 0.2, across: -0.1, low: 0.0, len: 0.1, wide: 0.05, down: 0, rig_side: 1, _pad: [0; 2] },
        FootPod { along: -0.2, across: 0.1, low: 0.15, len: 0.1, wide: 0.05, down: 0, rig_side: 2, _pad: [0; 2] },
    ];
    assert!(feet_plant(&mut feet, 0.0, 0.0));
    assert_eq!(feet[0].down, 1);
    assert_eq!(feet[1].down, 0);
    let tri = feet_closest_point_on_tri_2d(
        0.25,
        0.25,
        EnvVec3 { x: 0.0, y: 0.0, z: 1.0 },
        EnvVec3 { x: 1.0, y: 0.0, z: 1.0 },
        EnvVec3 { x: 0.0, y: 1.0, z: 3.0 },
    );
    assert_eq!(tri.d2, 0.0);
    assert!((tri.z - 1.5).abs() < 1e-5);
}

#[test]
fn particles_allocator_grouping_tint_and_billboard_math() {
    // Coalescing record-span allocator matching Particles.SelfCheck.RecordAllocatorCheck
    let mut free = [RecSpan::default(); 8];
    let mut free_n = 0usize;
    let mut rec_top = 48i32;
    assert!(part_return_rec_span(&mut free, &mut free_n, &mut rec_top, 16, 16));
    assert!(part_return_rec_span(&mut free, &mut free_n, &mut rec_top, 0, 16));
    assert_eq!(free_n, 1);
    assert_eq!(free[0], RecSpan { at: 0, len: 32 });
    // Reject overlapping return
    assert!(!part_return_rec_span(&mut free, &mut free_n, &mut rec_top, 8, 16));
    let reused = part_take_rec_span(&mut free, &mut free_n, rec_top, 16);
    assert_eq!(reused, 0);
    assert_eq!(free_n, 1);
    assert_eq!(free[0], RecSpan { at: 16, len: 16 });
    assert!(part_return_rec_span(&mut free, &mut free_n, &mut rec_top, 32, 16));
    assert_eq!(rec_top, 16);
    assert_eq!(free_n, 0);

    // Grouping: class-major Punch < Blend < Add
    let s_cls = [PART_CLS_ADD, PART_CLS_BLEND, PART_CLS_PUNCH, PART_CLS_BLEND, PART_CLS_ADD, PART_CLS_PUNCH];
    let s_tex = [1u64, 2, 3, 2, 1, 3];
    let s_cull = [0i32; 6];
    let s_emis = [1.0f32.to_bits(); 6];
    let s_db = [1u8; 6];
    let mut taken = [0u8; 6];
    let mut draw_order = [0i32; 6];
    let mut groups = [PartGroupDesc::default(); 8];
    let (gn, dn) = part_group_emitters(
        &s_cls, &s_tex, &s_cull, &s_emis, &s_db, 6, true, 8, &mut taken, &mut draw_order, &mut groups,
    );
    assert_eq!(dn, 6);
    assert!(gn > 0);
    for i in 1..gn {
        assert!(groups[i - 1].cls <= groups[i].cls);
        assert_eq!(groups[i - 1].first + groups[i - 1].count, groups[i].first);
    }

    // m_isTinted routing (commit c595f460)
    let m_lit_tinted = part_resolve_tint_mode(true, true);
    assert_eq!(m_lit_tinted.cpu_tinted, 0);
    assert_eq!(m_lit_tinted.lit_centre_w, 1.0);
    let m_unlit_tinted = part_resolve_tint_mode(false, true);
    assert_eq!(m_unlit_tinted.cpu_tinted, 1);
    assert_eq!(m_unlit_tinted.lit_centre_w, 1.0);
    let m_lit_plain = part_resolve_tint_mode(true, false);
    assert_eq!(m_lit_plain.cpu_tinted, 0);
    assert_eq!(m_lit_plain.lit_centre_w, 0.0);

    // Color byte scale & NaN guards
    assert_eq!(part_clamp_color_byte(1.0), 255);
    assert_eq!(part_clamp_color_byte(0.5), 127);
    assert_eq!(part_clamp_color_byte(f32::NAN), 0);
    assert_eq!(part_clamp_color_byte(-2.0), 0);
    assert_eq!(part_softness_for(false, 0, f32::NAN), 0.0);
    assert_eq!(part_softness_for(false, 0, 0.5), 10.0);
    assert_eq!(part_softness_for(false, 0, 4.0), 5.0);
    assert_eq!(part_emissive_clamp(f32::NAN), 1.0);
    assert_eq!(part_emissive_clamp(50.0), PART_MAX_EMISSIVE);

    // PrevCentre NaN held fix
    let c = EnvVec3 { x: 1.0, y: 2.0, z: 3.0 };
    assert_eq!(part_prev_centre(false, EnvVec3 { x: f32::NAN, y: 0.0, z: 0.0 }, c), c);
    assert_eq!(part_prev_centre(false, EnvVec3 { x: 100.0, y: 0.0, z: 0.0 }, c), c);

    // UV-grid animation + overflow & zero-grid protection
    let uv5 = part_uv_frame(5, 0.0, 0.0, 0.0, 0.0, 0.0, 4, 2, true);
    let ins_u = 0.25 * PART_CELL_INSET;
    let ins_v = 0.5 * PART_CELL_INSET;
    assert!((uv5.u0 - (0.25 + ins_u)).abs() < 1e-6);
    assert!((uv5.u1 - (0.5 - ins_u)).abs() < 1e-6);
    assert!((uv5.v0 - ins_v).abs() < 1e-6);
    assert!((uv5.v1 - (0.5 - ins_v)).abs() < 1e-6);
    let cell = |c: PartNextCell| ((c.uv & 0xffff) as f32 / 65535.0, (c.uv >> 16) as f32 / 65535.0);
    // frame 1 of eight was reached at 0.25 s and lasts a quarter: halfway to frame 2, whose cell starts at half the width
    let half = part_next_cell(1, 0.25, 0.375, 2.0, 0.25, 0.0, 7.0, 4, 2, false);
    assert_eq!((half.mix, cell(half).1), (0.5, 32768.0 / 65535.0));
    assert!((cell(half).0 - 0.5).abs() < 1e-4);
    assert_eq!(part_next_cell(3, 0.75, 1.0, 1.0, 0.25, 0.0, 3.0, 4, 1, false), PartNextCell::default(), "the last frame of a life stays");
    let again = part_next_cell(3, 0.75, 1.0, 9.0, 0.25, 0.0, 3.0, 4, 1, false);
    assert_eq!((again.mix, again.uv), (1.0, 0), "a flipbook that goes on starts over");
    assert!((cell(part_next_cell(2, 0.0, 0.1, 9.0, 0.25, 3.0, 0.0, 4, 1, false)).0 - 0.25).abs() < 1e-4, "one that runs back");
    for (period, end) in [(0.0, 3.0), (-1.0, 3.0), (f32::NAN, 3.0), (0.25, 0.0), (0.25, f32::NAN)] {
        assert_eq!(part_next_cell(0, 0.0, 0.1, 1.0, period, 0.0, end, 4, 1, true), PartNextCell::default());
    }

    let uv_wrap = part_uv_frame(3, 0.0, 1.0, 0.5, 0.0, 3.0, 4, 2, true);
    assert_eq!(uv_wrap.next_frame, 0);
    let uv_huge = part_uv_frame(0, 0.0, 1e30, 1e-20, 0.0, 3.0, 0, 0, true);
    assert!(uv_huge.u0.is_finite() && uv_huge.v1.is_finite());

    // Scene tint linear accumulation + subtractive darkness + NaN clamp
    let stored = part_tint_as_stored(EnvVec3 { x: 0.25, y: 0.0, z: 0.0 });
    assert!((stored.x - 0.5326).abs() < 1e-3);
    let mut acc = EnvVec3::default();
    part_tint_accumulate_light(
        EnvVec3::default(),
        EnvVec4 { x: 10.0, y: 0.0, z: 0.0, w: 20.0 },
        EnvVec3 { x: 0.5, y: 0.25, z: 0.125 },
        &mut acc,
    );
    assert!((acc.x - 0.25).abs() < 1e-5);
    // Subtractive light preserved
    part_tint_accumulate_light(
        EnvVec3::default(),
        EnvVec4 { x: 0.0, y: 0.0, z: 0.0, w: 20.0 },
        EnvVec3 { x: -2.0, y: -2.0, z: -2.0 },
        &mut acc,
    );
    assert!(acc.x < 0.0);
    assert_eq!(part_tint_clamp_cell(f32::NAN, 0.0, 0.1), 0);
}

/// A square field of `side` x `side` ten-metre patches ahead of an eye `up` metres over its near edge.
fn grass_field_spans(side: i32, blades: i32, up: f32) -> vec::Vec<GrassPatchSpan> {
    let mut out = vec![];
    for y in 0..side {
        for x in 0..side {
            let (dx, dy) = (((x - side / 2) * 10).abs() as f32, (y * 10) as f32);
            let (near, far) = (dx * dx + dy * dy, (dx + 10.0) * (dx + 10.0) + (dy + 10.0) * (dy + 10.0));
            out.push(GrassPatchSpan { blades, mat: 0, near: (near + up * up).sqrt(), far: (far + up * up).sqrt() });
        }
    }
    out
}

/// Grass blades in three cells and a card tuft in the fourth, as the ultra preset scatters them.
const GRASS_MIXED: GrassCells = GrassCells { prob: [0.3, 0.3, 0.3, 0.1], blade_bits: 0b0111 };
const GRASS_ULTRA: GrassPlanTerms =
    GrassPlanTerms { lod: 60.0, lod_min: 0.02, blade_lod: 28.0, snow_thin: 0.0, tuft_keep: 4.0 };

#[test]
fn grass_cards_keep_their_region_however_many_blades_are_in_view() {
    let mut cards = [0i32; 1];
    let mut last = f32::INFINITY;
    for side in 1..=16 {
        let field = grass_field_spans(side, 28_000, 12.0);
        let r = grass_plan_regions(&field, &[GRASS_MIXED], &GRASS_ULTRA, &mut cards);
        assert!(cards[0] > 0, "{side}: the tufts lost their draw");
        assert_eq!(r.cards, cards[0]);
        assert!(i64::from(r.near) + i64::from(r.far) + i64::from(r.cards) <= GRASS_RECORD_CAP);
        assert_eq!(r.fitted != 0, r.lod < GRASS_ULTRA.lod);
        assert!(r.lod >= 10.0 && r.lod <= last, "{side}: a wider view never pushes the radius back out");
        last = r.lod;
    }
    assert!(last < GRASS_ULTRA.lod, "the widest view is past the budget");

    // snow leaves a tenth of the blades standing: the same view fits whole
    let snow = GrassPlanTerms { snow_thin: 0.9, ..GRASS_ULTRA };
    let r = grass_plan_regions(&grass_field_spans(16, 28_000, 12.0), &[GRASS_MIXED], &snow, &mut cards);
    assert_eq!((r.fitted, r.lod), (0, 60.0));
    assert!(cards[0] > 0);
}

#[test]
fn grass_regions_hold_what_the_scatter_appends() {
    let shares = grass_cell_shares(&GRASS_MIXED);
    for (snow_thin, near) in [(0.0f32, 5.0f32), (0.9, 5.0), (0.0, 100.0), (0.85, 100.0)] {
        let t = GrassPlanTerms { snow_thin, ..GRASS_ULTRA };
        let field = [GrassPatchSpan { blades: 200_000, mat: 0, near, far: near }];
        let mut cards = [0i32; 1];
        let r = grass_plan_regions(&field, &[GRASS_MIXED], &t, &mut cards);
        // the scatter's own draws, tuft by tuft: a hashed rank, then a cell, then that cell's own ladder
        let keep = grass_keep(near, t.lod, t.lod_min);
        let (tuft, card) = ((keep * t.tuft_keep).min(1.0) * 1.2, keep * 1.2);
        let (mut blades, mut tufts, mut st) = (0, 0, 7u32);
        for j in 0..200_000u32 {
            let rank = ((grass_hash(j.wrapping_mul(0x9e37_79b1)) >> 8) as f32) * (1.0 / 16_777_216.0);
            if rank > 1.0 - snow_thin {
                continue;
            }
            if grass_rnd(&mut st) < shares.0 {
                blades += i32::from(rank <= tuft);
            } else {
                tufts += i32::from(rank <= card);
            }
        }
        let region = r.near + r.far;
        assert!(blades <= region && tufts <= cards[0], "{blades} of {region}, {tufts} of {}", cards[0]);
        assert!(region < blades + blades / 10 + 200, "{region} reserved for {blades}");
        assert!(cards[0] < tufts * 2 + 200, "{} reserved for {tufts}", cards[0]);
    }
}

#[test]
fn grass_regions_survive_a_view_no_radius_fits_and_bad_input() {
    // forty full patches underfoot, one of another material: every draw is scaled, none is dropped
    let mut field = vec![GrassPatchSpan { blades: 262_144, mat: 0, near: 0.0, far: 40.0 }; 40];
    field[39] = GrassPatchSpan { blades: 50, mat: 1, near: 0.0, far: 40.0 };
    let mut cards = [0i32; 2];
    let r = grass_plan_regions(&field, &[GRASS_MIXED; 2], &GRASS_ULTRA, &mut cards);
    assert!(r.fitted != 0 && r.near > 0 && r.far > 0 && cards[0] > 0 && cards[1] > 0);
    assert!(i64::from(r.near) + i64::from(r.far) + i64::from(r.cards) <= GRASS_RECORD_CAP);

    let bad = [
        GrassPatchSpan { blades: -5, mat: 0, near: 1.0, far: 2.0 },
        GrassPatchSpan { blades: 100, mat: -1, near: 1.0, far: 2.0 },
        GrassPatchSpan { blades: 100, mat: 9, near: 1.0, far: 2.0 },
    ];
    let r = grass_plan_regions(&bad, &[GRASS_MIXED; 2], &GRASS_ULTRA, &mut cards);
    assert_eq!((r.near, r.far, r.cards, cards), (0, 0, 0, [0, 0]));
    let nan = GrassPlanTerms { lod: f32::NAN, lod_min: f32::NAN, blade_lod: f32::NAN, snow_thin: f32::NAN, tuft_keep: f32::NAN };
    let r = grass_plan_regions(&grass_field_spans(4, 100, 2.0), &[GRASS_MIXED], &nan, &mut cards);
    assert!(r.lod == 0.0 && r.fitted == 0);

    // a table that adds up to nothing falls back to cell 0, one past 1 is cut where the draw ends
    assert_eq!(grass_cell_shares(&GrassCells { prob: [0.0; 4], blade_bits: 1 }), (1.0, 0.0));
    assert_eq!(grass_cell_shares(&GrassCells { prob: [1.0, 1.0, 0.0, 0.0], blade_bits: 1 }), (1.0, 0.0));
}

#[test]
fn a_tuft_that_thins_inside_stands_further_out_than_a_card() {
    let field = [GrassPatchSpan { blades: 100_000, mat: 0, near: 90.0, far: 95.0 }];
    let mut cards = [0i32; 1];
    let whole = grass_plan_regions(&field, &[GRASS_MIXED], &GrassPlanTerms { tuft_keep: 1.0, ..GRASS_ULTRA }, &mut cards);
    let (alone, with) = (cards[0], grass_plan_regions(&field, &[GRASS_MIXED], &GRASS_ULTRA, &mut cards));
    // (60 / 90)^2 of the tufts are left when they go whole, all of them when each has thinned to a quarter first
    assert!(with.far > whole.far + whole.far / 2, "{} against {}", with.far, whole.far);
    assert_eq!(cards[0], alone, "the cards keep the ladder's own count");
}

#[test]
fn the_map_of_the_ground_follows_the_eye_and_is_drawn_again_as_textures_come_up() {
    let at = |x: f32, y: f32, z: f32| EnvVec3 { x, y, z };
    const TEXELS: i32 = 512;
    let grass_terrain_next = |was: &GrassTerrain, eye: EnvVec3, frame: i32| super::grass_terrain_next(was, eye, frame, TEXELS);
    let first = grass_terrain_next(&GrassTerrain::default(), at(100.3, 50.1, 7.4), 10).expect("none was drawn");
    let (half, texel) = (first.side * 0.5, first.side / TEXELS as f32);
    assert!((first.x + half - 100.3).abs() <= texel && (first.y + half - 50.1).abs() <= texel);
    assert!(first.z < 7.4 && first.z + first.deep > 7.4 && (first.frame, first.draws) == (10, 1));
    assert_eq!((first.x / texel).fract(), 0.0, "on the world's own texel grid");
    assert_eq!(grass_terrain_next(&first, at(110.0, 50.1, 7.4), 11), None, "a step away it does");
    // due again where it lies, each time after twice as long
    let mut was = first;
    let mut waits = vec![];
    for _ in 0..8 {
        let n = (1..4000).find(|n| grass_terrain_next(&was, at(103.0, 50.1, 7.4), was.frame + n).is_some()).unwrap();
        waits.push(n);
        let next = grass_terrain_next(&was, at(103.0, 50.1, 7.4), was.frame + n).unwrap();
        assert_eq!((next.x, next.y, next.z), (first.x, first.y, first.z));
        was = next;
    }
    assert_eq!(waits, [30, 60, 120, 240, 480, 960, 960, 960]);
    // the eye left, sideways and up: at once, and the grass stands inside the new one out to where it ends
    for eye in [at(120.0, 50.1, 7.4), at(100.3, 30.0, 7.4), at(100.3, 50.1, 30.0)] {
        let next = grass_terrain_next(&was, eye, was.frame + 1).expect("moved");
        assert!((next.x + half - eye.x).abs() <= texel && (next.y + half - eye.y).abs() <= texel);
    }
    // a frame counter that went back is a new count, and a view with no place asks for nothing
    assert!(grass_terrain_next(&was, at(103.0, 50.1, 7.4), 3).is_some());
    assert_eq!(grass_terrain_next(&was, at(f32::NAN, 0.0, 0.0), 3), None);
}

#[test]
fn grass_field_budgets_push_border_and_atlas() {
    let mut s1 = 12345u32;
    let mut s2 = 12345u32;
    assert_eq!(grass_rnd(&mut s1), grass_rnd(&mut s2));
    assert_eq!(grass_blades_for_face(7, 2.0), 14);
    assert_eq!(grass_blades_for_face(1_000_000, 1.0), GRASS_MAX_BLADES_PER_FACE);
    assert_eq!(grass_blades_for_face(100, f32::NAN), 0);
    assert_eq!(grass_blades_for_face(-5, 2.0), 0);
    assert_eq!(grass_blades_for_face(i32::MAX, 1e10), GRASS_MAX_BLADES_PER_FACE);

    // Horizon far dist exact SelfCheck oracle
    let hist = [20i32; 16];
    assert_eq!(grass_horizon_far_dist(160.0, 40.0, 0, 340, 20, &hist), 160.0);
    let pulled = grass_horizon_far_dist(160.0, 40.0, 128, 340, 20, &hist);
    assert!((pulled - 80.5).abs() < 1e-4);
    assert_eq!(grass_keep(40.0, 20.0, 0.05), 0.25);
    assert_eq!(grass_keep(f32::NAN, 20.0, 0.05), 0.05);

    // Border PointInTri2D + NaN false-positive fix
    let a = EnvVec3 { x: 0.0, y: 0.0, z: 1.0 };
    let b = EnvVec3 { x: 10.0, y: 0.0, z: 1.0 };
    let c = EnvVec3 { x: 0.0, y: 10.0, z: 3.0 };
    let hit = grass_border_point_in_tri_2d(2.0, 2.0, a, b, c);
    assert!(hit.hit == 1 && (hit.z - 1.4).abs() < 1e-4);
    assert_eq!(grass_border_point_in_tri_2d(f32::NAN, 2.0, a, b, c).hit, 0);

    // Push bounds straddling edge & NaN/Inf overflow protection
    let sb = grass_splat_bounds(-4.0, 20.0, 6.0);
    assert!(sb.valid == 1 && sb.x0 == 0 && sb.x1 == 3);
    assert_eq!(grass_splat_bounds(f32::NAN, 20.0, 6.0).valid, 0);
    assert_eq!(grass_splat_bounds(1e30, 20.0, 6.0).valid, 0);
    assert_eq!(grass_cull_bounds(10.0, 10.0, f32::INFINITY, 2.0).valid, 0);

    // Splat & Cull field symmetry + mask OOB protection
    let mut field = vec![0u8; GRASS_PUSH_BYTES];
    for i in (0..field.len()).step_by(4) {
        field[i] = 128;
        field[i + 1] = 128;
    }
    grass_splat_field(&mut field, 64.5, 64.5, 6.0);
    let r_pos = field[(64 * 256 + 67) * 4] as i32;
    let r_neg = field[(64 * 256 + 61) * 4] as i32;
    assert!(r_pos > 128 && r_neg < 128 && (r_pos - 128) == (128 - r_neg));
    grass_cull_rect_field(&mut field, 64.5, 64.5, 10.0, 3.0);
    assert_eq!(field[(64 * 256 + 64) * 4 + 3], 255);
    let mut mask = vec![0u8; GRASS_MASK_CELLS];
    mask[2 * (GRASS_MASK_RES as usize) + 2] = 1;
    assert!(grass_on_grass(&mask, 11, 11, 20, 20));
    assert!(!grass_on_grass(&mask, 0, 0, 7, 30));
    assert!(!grass_on_grass(&mask, -100, -100, -50, -50));

    // Ground footprint: a trunk under a wide canopy leaves the canopy out, wherever the tree stands.
    let tree = [
        EnvVec3 { x: -0.5, y: -0.4, z: 0.0 },
        EnvVec3 { x: 0.5, y: 0.4, z: 0.9 },
        EnvVec3 { x: -6.0, y: -7.0, z: 5.0 },
        EnvVec3 { x: 6.0, y: 7.0, z: 9.0 },
        EnvVec3 { x: f32::NAN, y: 0.0, z: 0.0 },
    ];
    let mut at = EnvMat4 { m: [0.0; 16] };
    at.m[0] = 1.0;
    at.m[5] = 1.0;
    at.m[10] = 1.0;
    at.m[15] = 1.0;
    at.m[12] = 100.0;
    at.m[13] = 200.0;
    at.m[14] = 10.0;
    let mut foot = GroundFoot::EMPTY;
    grass_ground_foot(&tree, &at, 11.5, &mut foot);
    assert_eq!(foot.count, 2);
    assert_eq!((foot.min_x, foot.max_x, foot.min_y, foot.max_y), (99.5, 100.5, 199.6, 200.4));
    grass_ground_foot(&tree, &at, 30.0, &mut foot);
    assert_eq!(foot.count, 6);
    assert_eq!((foot.min_x, foot.max_x, foot.min_y, foot.max_y), (94.0, 106.0, 193.0, 207.0));
    let mut none = GroundFoot::EMPTY;
    grass_ground_foot(&tree, &at, 9.0, &mut none);
    grass_ground_foot(&tree, &at, f32::NAN, &mut none);
    assert_eq!(none, GroundFoot::EMPTY);

    // GrassAtlas: empty sheet, tiny sheet, synthetic blades & flowers
    let mut cells = [GrassAtlasCellPod::default(); 4];
    grass_atlas_classify(&[], 0, 0, &mut cells);
    assert_eq!(cells[0].blade, 0);
    let empty_atlas = vec![0u8; 32 * 32 * 4];
    grass_atlas_classify(&empty_atlas, 32, 32, &mut cells);
    assert!(cells.iter().all(|c| c.blade == 0 && c.height == 0.0));

    // Synthetic grass blades tiled 2x2 (128x128 per cell -> 256x256 atlas)
    let n = 128usize;
    let mut cell_px = vec![0u8; n * n * 4];
    let mut seed = 1u32;
    for _ in 0..30 {
        let x = 10.0 + grass_rnd(&mut seed) * ((n - 20) as f32);
        let lean = (grass_rnd(&mut seed) - 0.5) * 0.6;
        let top = ((0.5 + grass_rnd(&mut seed) * 0.45) * (n as f32)) as usize;
        for y in 0..top {
            let cx = (x + lean * (y as f32)) as isize;
            for k in 0..2isize {
                let px = cx + k;
                if px >= 0 && (px as usize) < n {
                    let o = (y * n + (px as usize)) * 4;
                    cell_px[o] = 64;
                    cell_px[o + 1] = (115 + 51 * y / n) as u8;
                    cell_px[o + 2] = 25;
                    cell_px[o + 3] = 255;
                }
            }
        }
    }
    let mut atlas = vec![0u8; (2 * n) * (2 * n) * 4];
    for c in 0..4usize {
        for y in 0..n {
            let dst = (((c >> 1) * n + y) * (2 * n) + (c & 1) * n) * 4;
            let src = y * n * 4;
            atlas[dst..dst + n * 4].copy_from_slice(&cell_px[src..src + n * 4]);
        }
    }
    grass_atlas_classify(&atlas, (2 * n) as i32, (2 * n) as i32, &mut cells);
    assert!(cells.iter().all(|c| c.blade == 1 && c.height > 0.5 && c.height < 0.95 && c.tip.y > c.root.y));
}

#[test]
fn halos_and_beams_fade_sort_reach_and_directions() {
    assert_eq!(halo_elements_count(4, 4, 1, 4), 1);
    assert_eq!(halo_elements_count(4, 0, 4, 4), 0);
    assert!(halo_reserve_cap(64, 100) >= 100);

    // Stable batch insertion sort
    let mut keys = [5u32, 2, 5, 1, 2];
    let mut ord = [0usize, 1, 2, 3, 4];
    halo_batch_sort_indices(&mut keys, &mut ord, 5);
    assert_eq!(keys, [1, 2, 2, 5, 5]);
    assert_eq!(ord, [3, 1, 4, 0, 2]);

    // Fade step & advance NaN/Inf clamping
    assert!((halo_fade_step(0.01) - 0.06).abs() < 1e-6);
    assert!((halo_fade_step(0.5) - 1.5).abs() < 1e-6);
    assert!((halo_fade_step(f32::NAN) - 0.06).abs() < 1e-6);
    assert!(halo_fade_step(f32::INFINITY).is_finite());
    assert_eq!(halo_fade_advance(0.9, true, 1.0), 1.0);
    assert_eq!(halo_fade_advance(0.1, false, 1.0), 0.0);
    assert_eq!(halo_fade_advance(f32::NAN, true, f32::NAN), 0.06);

    // Halo tint & negative flare radius fix
    let t = halo_tint(EnvVec3 { x: f32::NAN, y: f32::INFINITY, z: -2.0 }, EnvVec3::default());
    assert_eq!(t.x, 0.0);
    assert!(t.y.is_finite() && t.y == HALO_MAX_TINT);
    assert_eq!(t.z, 0.0);
    assert!(!halo_reaches(true, EnvVec3::default(), EnvVec3::default(), -10.0));
    assert!(halo_reaches(true, EnvVec3 { x: 5.0, y: 0.0, z: 0.0 }, EnvVec3::default(), 5.0));

    // Halo Flares gate
    let warm = EnvVec3 { x: 1.0, y: 0.8, z: 0.5 };
    assert!(halo_flares(true, true, false, true, EnvVec3 { x: 49.9, y: 0.0, z: 0.0 }, warm, 5.0, 1.0, 5.0, EnvVec3::default(), 40.0));
    assert!(!halo_flares(true, true, false, true, EnvVec3 { x: 50.1, y: 0.0, z: 0.0 }, warm, 5.0, 1.0, 5.0, EnvVec3::default(), 40.0));
    assert!(!halo_flares(true, true, false, true, EnvVec3::default(), warm, 1000.0, 1.0, 1000.0, EnvVec3::default(), 40.0));

    // Beams direction & NaN/Inf/zero/huge-overflow fixes
    assert!(beam_can_enroll(BEAMS_MAX - 1));
    assert!(!beam_can_enroll(BEAMS_MAX));
    assert_eq!(beam_clamp_staged(BEAMS_MAX + 50), BEAMS_MAX);

    let d_ok = beam_direction_of_light(true, 100_000.0, 1, 0, EnvVec3 { x: 0.0, y: 0.0, z: 2.0 });
    assert!(d_ok.valid == 1 && (d_ok.dir.z + 1.0).abs() < 1e-6);
    assert_eq!(beam_direction_of_light(true, 10.0, 1, 0, EnvVec3 { x: 0.0, y: 0.0, z: 2.0 }).valid, 0);
    assert_eq!(beam_direction_of_light(true, 100_000.0, 1, 0, EnvVec3::default()).valid, 0);
    assert_eq!(beam_direction_of_light(true, 100_000.0, 1, 0, EnvVec3 { x: f32::NAN, y: 0.0, z: 1.0 }).valid, 0);
    assert_eq!(beam_direction_from_sun(true, EnvVec3 { x: f32::INFINITY, y: 0.0, z: -1.0 }).valid, 0);
    // Huge finite vector (1e30) previously overflowed LengthSquared -> Inf -> Normalize -> 0/NaN!
    let d_huge = beam_direction_from_sun(true, EnvVec3 { x: 0.0, y: 0.0, z: -1e30 });
    assert!(d_huge.valid == 1 && (d_huge.dir.z + 1.0).abs() < 1e-6);
    assert_eq!(beam_sanitize_alpha(true, f32::NAN), BEAM_DEFAULT_ALPHA);
}
