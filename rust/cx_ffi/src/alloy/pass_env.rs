//! Phase 18 Slice 5 (`alloy_pass_env`) C ABI exports and Miri alignment/aliasing tests for
//! `cx_core::alloy::pass::env`:
//! - Weather & Storm (`cxrs_p18_pass_env_weather_*`, `cxrs_p18_pass_env_storm_*`)
//! - Weather Surface, Map, Splash, WetStep, Tracks & Feet (`cxrs_p18_pass_env_surface_*`,
//!   `cxrs_p18_pass_env_map_*`, `cxrs_p18_pass_env_splash_*`, `cxrs_p18_pass_env_track_*`,
//!   `cxrs_p18_pass_env_wet_step_*`, `cxrs_p18_pass_env_feet_*`)
//! - Particles (`cxrs_p18_pass_env_part_*`)
//! - GrassField & GrassAtlas (`cxrs_p18_pass_env_grass_*`)
//! - Halos & Beams (`cxrs_p18_pass_env_halo_*`, `cxrs_p18_pass_env_beam_*`)
//!
//! All multi-field struct outputs are returned via `*mut Out` out-pointers for Win64 ABI compliance.

#![allow(clippy::too_many_arguments)]

use core::mem::size_of;

use cx_core::alloy::pass::env::{
    BeamDirOut, ClosestTriOut, CoverDirStatePod, EnvMat4, EnvVec2, EnvVec3, EnvVec4, FootPod,
    GRASS_MASK_CELLS, GRASS_PUSH_BYTES, GrassAtlasCellPod, GrassCells, GrassPatchSpan, GrassPlanTerms, GrassRegions, GrassTerrain, GroundFoot, MapFitOut, PartBasisOut,
    PartFrameOut, PartGroupDesc, PartNextCell, PartTintModeOut, PrintShapePod, PushBounds, RecSpan,
    SnowFootPod, SplashVelState, StormColorParsed, StormEvalIn, StormEvalOut, StormPaletteOut, StormSegRec,
    StormStrokeDef, SurfaceIntegrators, TRACK_CELLS, TrackClockPod, TrackRowSpanOut, TrackTagUnpacked,
    TrackTexelAddr, TrackTexelPod, TriHitOut, WEATHER_KIND_NONE, WEATHER_KIND_SNOW,
    WEATHER_MAX_ROWS, WeatherPhaseOut, beam_can_enroll, beam_direction_from_sun,
    beam_direction_of_light, feet_closest_point_on_tri_2d, feet_plant, foot_ring_next,
    foot_side_bucket, grass_atlas_classify, grass_blades_for_face, grass_border_point_in_tri_2d,
    grass_box_distance, grass_box_visible, grass_cull_bounds, grass_cull_rect_field,
    grass_frustum_planes, grass_ground_foot, grass_hash, grass_horizon_far_dist, grass_keep,
    grass_on_grass, grass_plan_regions, grass_rnd, grass_snow_thin_share, grass_sphere_visible, grass_splat_bounds,
    grass_splat_field, grass_take_record_budget, grass_terrain_next, halo_batch_sort_indices, halo_elements_count,
    halo_fade_step, halo_flares, halo_reaches, halo_reserve_cap, halo_tint, map_fit,
    map_soak_factor, part_axis_x, part_axis_z, part_basis, part_blend_class, part_effective_count,
    part_emissive_clamp, part_group_emitters, part_next_buf_cap, part_next_cell, part_norm3, part_prev_centre,
    part_qmul, part_resolve_tint_mode, part_return_rec_span, part_rsqrt, part_softness_for,
    part_take_rec_span, part_tint_accumulate_light, part_tint_as_stored, part_tint_clamp_cell,
    part_uv_frame, part_will_sort, splash_tick, splash_velocity_step, splash_wanted,
    storm_build_cloud_crawler, storm_build_forked_bolt, storm_derive_lightning_palette,
    storm_effective_chance, storm_evaluate_lighting, storm_is_chromatic, storm_next_u32,
    storm_step_strength, storm_try_parse_color, surface_tick_step, track_classify_surface_text,
    track_floor_div, track_foot_live, track_pack_tag_f32, track_print_depth, track_print_shape,
    track_press_snow_grid, track_press_snow_shape, track_resolve_print_kind, track_row_spans, track_snow_fill,
    track_stamp_texel, track_stock_surface_kind,
    track_texel_addr, track_texel_shows, track_unpack_tag_f32, weather_clamp_density_pct,
    weather_compute_fall, weather_cover_dir_update, weather_draws_where, weather_edge_taps_clamp,
    weather_kind_of, weather_motion_wanted, weather_parse_row_list, weather_shelter_params,
    weather_step_phase, weather_veil_share, wet_step_choose, wet_step_grounded, wet_step_group,
    wet_step_row,
};

use crate::{bytes_from_raw, ranges_disjoint};

#[inline]
fn ptr_ok<T>(p: *const T) -> bool {
    !p.is_null() && p.is_aligned()
}

#[inline]
fn mut_ptr_ok<T>(p: *mut T) -> bool {
    !p.is_null() && p.is_aligned()
}

#[inline]
unsafe fn bytes_checked<'a>(ptr: *const u8, len: usize) -> Option<&'a [u8]> {
    if len == 0 {
        return Some(&[]);
    }
    if ptr.is_null() || len > (isize::MAX as usize) {
        return None;
    }
    Some(unsafe { bytes_from_raw(ptr, len) })
}

#[inline]
unsafe fn slice_from_raw<'a, T>(ptr: *const T, len: usize) -> Option<&'a [T]> {
    if len == 0 {
        return Some(&[]);
    }
    let elem = size_of::<T>();
    if ptr.is_null() || !ptr.is_aligned() || elem == 0 || len > (isize::MAX as usize) / elem {
        return None;
    }
    Some(unsafe { core::slice::from_raw_parts(ptr, len) })
}

#[inline]
unsafe fn slice_from_raw_mut<'a, T>(ptr: *mut T, len: usize) -> Option<&'a mut [T]> {
    if len == 0 {
        return Some(&mut []);
    }
    let elem = size_of::<T>();
    if ptr.is_null() || !ptr.is_aligned() || elem == 0 || len > (isize::MAX as usize) / elem {
        return None;
    }
    Some(unsafe { core::slice::from_raw_parts_mut(ptr, len) })
}

#[inline]
fn rec_spans_wf_check(free: &[RecSpan], n: usize, rec_top: i32) -> bool {
    if rec_top < 0 || n > free.len() {
        return false;
    }
    let top = rec_top as i64;
    let mut prev_end: i64 = -1;
    for s in free.iter().take(n) {
        let at = s.at as i64;
        let len = s.len as i64;
        if at < 0 || len <= 0 || at + len >= top {
            return false;
        }
        if prev_end >= 0 && prev_end >= at {
            return false;
        }
        prev_end = at + len;
    }
    true
}

// ===========================================================================
// 1. Weather & Storm
// ===========================================================================

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_pass_env_weather_kind_of(
    kinds_ptr: *const u8,
    kinds_len: usize,
    row: u8,
) -> u8 {
    let Some(kinds) = (unsafe { bytes_checked(kinds_ptr, kinds_len) }) else {
        return WEATHER_KIND_NONE;
    };
    if kinds.len() < WEATHER_MAX_ROWS {
        return WEATHER_KIND_NONE;
    }
    let arr: &[u8; WEATHER_MAX_ROWS] = match kinds[..WEATHER_MAX_ROWS].try_into() {
        Ok(a) => a,
        Err(_) => return WEATHER_KIND_NONE,
    };
    let k = weather_kind_of(arr, row);
    if k <= WEATHER_KIND_SNOW { k } else { WEATHER_KIND_NONE }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_pass_env_weather_parse_row_list(
    raw_ptr: *const u8,
    raw_len: usize,
    kind: u8,
    kinds_ptr: *mut u8,
    kinds_len: usize,
) -> u8 {
    if kind > WEATHER_KIND_SNOW
        || kinds_len < WEATHER_MAX_ROWS
        || !ranges_disjoint(raw_ptr, raw_len, kinds_ptr, kinds_len)
    {
        return 0;
    }
    let Some(raw) = (unsafe { bytes_checked(raw_ptr, raw_len) }) else {
        return 0;
    };
    let Some(kinds) = (unsafe { slice_from_raw_mut(kinds_ptr, kinds_len) }) else {
        return 0;
    };
    let arr: &mut [u8; WEATHER_MAX_ROWS] = match (&mut kinds[..WEATHER_MAX_ROWS]).try_into() {
        Ok(a) => a,
        Err(_) => return 0,
    };
    weather_parse_row_list(raw, kind, arr);
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_env_weather_draws_where(fsr: u8, taa: u8) -> u8 {
    weather_draws_where(fsr != 0, taa != 0)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_env_weather_motion_wanted(fsr: u8, taa: u8, late: u8) -> u8 {
    u8::from(weather_motion_wanted(fsr != 0, taa != 0, late != 0))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_env_weather_edge_taps_clamp(taps: i32) -> i32 {
    weather_edge_taps_clamp(taps)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_env_weather_clamp_density_pct(raw_pct: f32) -> f32 {
    weather_clamp_density_pct(raw_pct)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_env_weather_veil_share(
    active: u8,
    kind: u8,
    density: f32,
    density_scale: f32,
) -> f32 {
    weather_veil_share(active != 0, kind, density, density_scale)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_pass_env_weather_compute_fall(
    wind: *const EnvVec2,
    wind_lean: f32,
    out: *mut EnvVec3,
) -> u8 {
    if !ptr_ok(wind) || !mut_ptr_ok(out) || !ranges_disjoint(wind, 1, out, 1) {
        return 0;
    }
    let w = unsafe { *wind };
    unsafe { *out = weather_compute_fall(w, wind_lean) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_pass_env_weather_step_phase(
    phase: f64,
    wobble: f32,
    dt: f32,
    speed: f32,
    out: *mut WeatherPhaseOut,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = weather_step_phase(phase, wobble, dt, speed) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_pass_env_weather_cover_dir_update(
    is_snow: u8,
    fall: *const EnvVec3,
    snow_angle_deg: f32,
    state: *mut CoverDirStatePod,
    out_dir: *mut EnvVec3,
) -> u8 {
    if !ptr_ok(fall)
        || !mut_ptr_ok(state)
        || !mut_ptr_ok(out_dir)
        || !ranges_disjoint(fall, 1, state, 1)
        || !ranges_disjoint(fall, 1, out_dir, 1)
        || !ranges_disjoint(state, 1, out_dir, 1)
    {
        return 0;
    }
    let f = unsafe { *fall };
    let dir = weather_cover_dir_update(is_snow != 0, f, snow_angle_deg, unsafe { &mut *state });
    unsafe { *out_dir = dir };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_pass_env_weather_shelter_params(
    cover_range: f32,
    cover_soft: f32,
    edge_break: f32,
    out: *mut EnvVec4,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = weather_shelter_params(cover_range, cover_soft, edge_break) };
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_env_storm_effective_chance(
    override_chance: i32,
    area_chance: u8,
) -> i32 {
    storm_effective_chance(override_chance, area_chance)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_env_storm_next_u32(rng: u32) -> u32 {
    storm_next_u32(rng)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_env_storm_step_strength(
    strength: f32,
    active: u8,
    density: f32,
    chance: i32,
    dt: f32,
    instant_arrive: u8,
) -> f32 {
    storm_step_strength(strength, active != 0, density, chance, dt, instant_arrive != 0)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_pass_env_storm_is_chromatic(disp: *const EnvVec3) -> u8 {
    if !ptr_ok(disp) {
        return 0;
    }
    u8::from(storm_is_chromatic(unsafe { *disp }))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_pass_env_storm_derive_palette(
    has_tint: u8,
    tint_linear: *const EnvVec3,
    snow: u8,
    out: *mut StormPaletteOut,
) -> u8 {
    if !ptr_ok(tint_linear) || !mut_ptr_ok(out) || !ranges_disjoint(tint_linear, 1, out, 1) {
        return 0;
    }
    let tl = unsafe { *tint_linear };
    unsafe { *out = storm_derive_lightning_palette(has_tint != 0, tl, snow != 0) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_pass_env_storm_try_parse_color(
    raw_ptr: *const u8,
    raw_len: usize,
    out: *mut StormColorParsed,
) -> u8 {
    if !mut_ptr_ok(out) || !ranges_disjoint(raw_ptr, raw_len, out, 1) {
        return 0;
    }
    let Some(raw) = (unsafe { bytes_checked(raw_ptr, raw_len) }) else {
        return 0;
    };
    unsafe { *out = storm_try_parse_color(raw) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_pass_env_storm_evaluate_lighting(
    input: *const StormEvalIn,
    strokes_ptr: *const StormStrokeDef,
    strokes_len: usize,
    out: *mut StormEvalOut,
) -> u8 {
    if !ptr_ok(input)
        || !mut_ptr_ok(out)
        || !ranges_disjoint(input, 1, out, 1)
        || !ranges_disjoint(strokes_ptr, strokes_len, out, 1)
    {
        return 0;
    }
    let Some(strokes) = (unsafe { slice_from_raw(strokes_ptr, strokes_len) }) else {
        return 0;
    };
    let res = storm_evaluate_lighting(unsafe { &*input }, strokes);
    unsafe { *out = res };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_pass_env_storm_build_forked_bolt(
    rng: *mut u32,
    top: *const EnvVec3,
    bottom: *const EnvVec3,
    dist: f32,
    segs_ptr: *mut StormSegRec,
    segs_cap: usize,
) -> usize {
    if !mut_ptr_ok(rng)
        || !ptr_ok(top)
        || !ptr_ok(bottom)
        || !ranges_disjoint(rng, 1, top, 1)
        || !ranges_disjoint(rng, 1, bottom, 1)
        || !ranges_disjoint(rng, 1, segs_ptr, segs_cap)
        || !ranges_disjoint(top, 1, segs_ptr, segs_cap)
        || !ranges_disjoint(bottom, 1, segs_ptr, segs_cap)
    {
        return 0;
    }
    let Some(segs) = (unsafe { slice_from_raw_mut(segs_ptr, segs_cap) }) else {
        return 0;
    };
    storm_build_forked_bolt(unsafe { &mut *rng }, unsafe { *top }, unsafe { *bottom }, dist, segs)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_pass_env_storm_build_cloud_crawler(
    rng: *mut u32,
    p0: *const EnvVec3,
    p1: *const EnvVec3,
    dist: f32,
    segs_ptr: *mut StormSegRec,
    segs_cap: usize,
) -> usize {
    if !mut_ptr_ok(rng)
        || !ptr_ok(p0)
        || !ptr_ok(p1)
        || !ranges_disjoint(rng, 1, p0, 1)
        || !ranges_disjoint(rng, 1, p1, 1)
        || !ranges_disjoint(rng, 1, segs_ptr, segs_cap)
        || !ranges_disjoint(p0, 1, segs_ptr, segs_cap)
        || !ranges_disjoint(p1, 1, segs_ptr, segs_cap)
    {
        return 0;
    }
    let Some(segs) = (unsafe { slice_from_raw_mut(segs_ptr, segs_cap) }) else {
        return 0;
    };
    storm_build_cloud_crawler(unsafe { &mut *rng }, unsafe { *p0 }, unsafe { *p1 }, dist, segs)
}

// ===========================================================================
// 2. Weather Surface, Map, Splash, WetStep, Tracks & Feet
// ===========================================================================

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_pass_env_surface_tick_step(
    cur: *const SurfaceIntegrators,
    dt: f32,
    rain: u8,
    density: f32,
    accum_sec: f32,
    dry_sec: f32,
    melt_sec: f32,
    puddle_thresh: f32,
    snow_cover: f32,
    snow_lies: u8,
    snow_told: u8,
    out: *mut SurfaceIntegrators,
) -> u8 {
    if !ptr_ok(cur) || !mut_ptr_ok(out) || !ranges_disjoint(cur, 1, out, 1) {
        return 0;
    }
    let c = unsafe { *cur };
    unsafe {
        *out = surface_tick_step(
            c,
            dt,
            rain != 0,
            density,
            accum_sec,
            dry_sec,
            melt_sec,
            puddle_thresh,
            snow_cover,
            snow_lies != 0,
            snow_told != 0,
        );
    }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_pass_env_map_fit(
    extent: *const EnvVec2,
    texels_per_metre: f32,
    out: *mut MapFitOut,
) -> u8 {
    if !ptr_ok(extent) || !mut_ptr_ok(out) || !ranges_disjoint(extent, 1, out, 1) {
        return 0;
    }
    let e = unsafe { *extent };
    unsafe { *out = map_fit(e, texels_per_metre) };
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_env_map_soak_factor(lum: f32, k: f32) -> f32 {
    map_soak_factor(lum, k)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_env_splash_wanted(
    impacts: f32,
    is_rain: u8,
    density: f32,
    max_count: i32,
    density_scale: f32,
) -> i32 {
    splash_wanted(impacts, is_rain != 0, density, max_count, density_scale)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_env_splash_tick(splash_t: f32, dt: f32) -> f32 {
    splash_tick(splash_t, dt)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_pass_env_splash_velocity_step(
    state: *mut SplashVelState,
    centre: *const EnvVec2,
    splash_t: f32,
    out_vel: *mut EnvVec2,
) -> u8 {
    if !mut_ptr_ok(state)
        || !ptr_ok(centre)
        || !mut_ptr_ok(out_vel)
        || !ranges_disjoint(state, 1, centre, 1)
        || !ranges_disjoint(state, 1, out_vel, 1)
        || !ranges_disjoint(centre, 1, out_vel, 1)
    {
        return 0;
    }
    let v = splash_velocity_step(unsafe { &mut *state }, unsafe { *centre }, splash_t);
    unsafe { *out_vel = v };
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_env_track_floor_div(g: i32) -> i32 {
    track_floor_div(g)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_pass_env_track_texel_addr(
    gx: i32,
    gy: i32,
    out: *mut TrackTexelAddr,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = track_texel_addr(gx, gy) };
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_env_track_pack_tag_f32(tx: i32, ty: i32, kind: u8) -> f32 {
    track_pack_tag_f32(tx, ty, kind)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_pass_env_track_unpack_tag_f32(
    tag_float: f32,
    out: *mut TrackTagUnpacked,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = track_unpack_tag_f32(tag_float) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_pass_env_track_row_spans(
    lo: i32,
    hi: i32,
    all: u8,
    size: i32,
    out: *mut TrackRowSpanOut,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = track_row_spans(lo, hi, all != 0, size) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_pass_env_track_print_depth(
    rel: *const EnvVec2,
    heading: *const EnvVec2,
    shape: *const PrintShapePod,
) -> f32 {
    if !ptr_ok(rel) || !ptr_ok(heading) || !ptr_ok(shape) {
        return 0.0;
    }
    track_print_depth(unsafe { *rel }, unsafe { *heading }, unsafe { &*shape })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_pass_env_track_texel_shows(
    texel: *const TrackTexelPod,
    tx: i32,
    ty: i32,
    world_z: f32,
    clock: *const TrackClockPod,
) -> f32 {
    if !ptr_ok(texel) || !ptr_ok(clock) {
        return 0.0;
    }
    track_texel_shows(unsafe { &*texel }, tx, ty, world_z, unsafe { &*clock })
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_env_track_snow_fill(
    fill: f64,
    last: f32,
    cover: f32,
    falling: f32,
    dt: f32,
    fill_sec: f32,
) -> f64 {
    track_snow_fill(fill, last, cover, falling, dt, fill_sec)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_pass_env_track_press_snow_shape(
    texels_ptr: *mut TrackTexelPod,
    texels_len: usize,
    foot: *const SnowFootPod,
    shape: *const PrintShapePod,
    clock: *const TrackClockPod,
    lo: *mut i32,
    hi: *mut i32,
) -> f32 {
    if texels_len < TRACK_CELLS
        || !ptr_ok(foot)
        || !ptr_ok(shape)
        || !ptr_ok(clock)
        || !mut_ptr_ok(lo)
        || !mut_ptr_ok(hi)
        || !ranges_disjoint(texels_ptr, texels_len, foot, 1)
        || !ranges_disjoint(texels_ptr, texels_len, shape, 1)
        || !ranges_disjoint(texels_ptr, texels_len, clock, 1)
        || !ranges_disjoint(texels_ptr, texels_len, lo, 1)
        || !ranges_disjoint(texels_ptr, texels_len, hi, 1)
        || !ranges_disjoint(foot, 1, lo, 1)
        || !ranges_disjoint(foot, 1, hi, 1)
        || !ranges_disjoint(shape, 1, lo, 1)
        || !ranges_disjoint(shape, 1, hi, 1)
        || !ranges_disjoint(clock, 1, lo, 1)
        || !ranges_disjoint(clock, 1, hi, 1)
        || !ranges_disjoint(lo, 1, hi, 1)
    {
        return 0.0;
    }
    let Some(texels) = (unsafe { slice_from_raw_mut(texels_ptr, texels_len) }) else {
        return 0.0;
    };
    track_press_snow_shape(
        texels,
        unsafe { &*foot },
        unsafe { &*shape },
        unsafe { &*clock },
        unsafe { &mut *lo },
        unsafe { &mut *hi },
    )
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_pass_env_track_press_snow_grid(
    texels_ptr: *mut TrackTexelPod,
    texels_len: usize,
    foot: *const SnowFootPod,
    gx0: i32,
    gy0: i32,
    w: i32,
    h: i32,
    grid_ptr: *const f32,
    grid_len: usize,
    clock: *const TrackClockPod,
    lo: *mut i32,
    hi: *mut i32,
) -> f32 {
    if texels_len < TRACK_CELLS
        || !ptr_ok(foot)
        || !ptr_ok(clock)
        || !mut_ptr_ok(lo)
        || !mut_ptr_ok(hi)
        || !ranges_disjoint(texels_ptr, texels_len, foot, 1)
        || !ranges_disjoint(texels_ptr, texels_len, clock, 1)
        || !ranges_disjoint(texels_ptr, texels_len, grid_ptr, grid_len)
        || !ranges_disjoint(texels_ptr, texels_len, lo, 1)
        || !ranges_disjoint(texels_ptr, texels_len, hi, 1)
        || !ranges_disjoint(foot, 1, lo, 1)
        || !ranges_disjoint(foot, 1, hi, 1)
        || !ranges_disjoint(clock, 1, lo, 1)
        || !ranges_disjoint(clock, 1, hi, 1)
        || !ranges_disjoint(grid_ptr, grid_len, lo, 1)
        || !ranges_disjoint(grid_ptr, grid_len, hi, 1)
        || !ranges_disjoint(lo, 1, hi, 1)
    {
        return 0.0;
    }
    let Some(grid) = (unsafe { slice_from_raw(grid_ptr, grid_len) }) else {
        return 0.0;
    };
    let Some(texels) = (unsafe { slice_from_raw_mut(texels_ptr, texels_len) }) else {
        return 0.0;
    };
    track_press_snow_grid(
        texels,
        unsafe { &*foot },
        gx0,
        gy0,
        w,
        h,
        grid,
        unsafe { &*clock },
        unsafe { &mut *lo },
        unsafe { &mut *hi },
    )
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_pass_env_track_stamp_texel(
    texels_ptr: *mut TrackTexelPod,
    texels_len: usize,
    gx: i32,
    gy: i32,
    depth: f32,
    clock: *const TrackClockPod,
    focus: *const EnvVec2,
    foot_z: f32,
    kind: u8,
    lo: *mut i32,
    hi: *mut i32,
) -> u8 {
    if texels_len < TRACK_CELLS
        || !ptr_ok(focus)
        || !ptr_ok(clock)
        || !mut_ptr_ok(lo)
        || !mut_ptr_ok(hi)
        || !ranges_disjoint(texels_ptr, texels_len, focus, 1)
        || !ranges_disjoint(texels_ptr, texels_len, clock, 1)
        || !ranges_disjoint(clock, 1, lo, 1)
        || !ranges_disjoint(clock, 1, hi, 1)
        || !ranges_disjoint(texels_ptr, texels_len, lo, 1)
        || !ranges_disjoint(texels_ptr, texels_len, hi, 1)
        || !ranges_disjoint(lo, 1, hi, 1)
        || !ranges_disjoint(focus, 1, lo, 1)
        || !ranges_disjoint(focus, 1, hi, 1)
    {
        return 0;
    }
    let Some(texels) = (unsafe { slice_from_raw_mut(texels_ptr, texels_len) }) else {
        return 0;
    };
    u8::from(track_stamp_texel(
        texels,
        gx,
        gy,
        depth,
        unsafe { &*clock },
        unsafe { *focus },
        foot_z,
        kind,
        unsafe { &mut *lo },
        unsafe { &mut *hi },
    ))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_pass_env_track_print_shape(
    texels_ptr: *mut TrackTexelPod,
    texels_len: usize,
    at: *const EnvVec2,
    heading: *const EnvVec2,
    clock: *const TrackClockPod,
    focus: *const EnvVec2,
    shape: *const PrintShapePod,
    foot_z: f32,
    kind: u8,
    lo: *mut i32,
    hi: *mut i32,
) -> u8 {
    if texels_len < TRACK_CELLS
        || !ptr_ok(at)
        || !ptr_ok(heading)
        || !ptr_ok(focus)
        || !ptr_ok(shape)
        || !ptr_ok(clock)
        || !mut_ptr_ok(lo)
        || !mut_ptr_ok(hi)
        || !ranges_disjoint(texels_ptr, texels_len, clock, 1)
        || !ranges_disjoint(clock, 1, lo, 1)
        || !ranges_disjoint(clock, 1, hi, 1)
        || !ranges_disjoint(texels_ptr, texels_len, at, 1)
        || !ranges_disjoint(texels_ptr, texels_len, heading, 1)
        || !ranges_disjoint(texels_ptr, texels_len, focus, 1)
        || !ranges_disjoint(texels_ptr, texels_len, shape, 1)
        || !ranges_disjoint(texels_ptr, texels_len, lo, 1)
        || !ranges_disjoint(texels_ptr, texels_len, hi, 1)
        || !ranges_disjoint(shape, 1, lo, 1)
        || !ranges_disjoint(shape, 1, hi, 1)
        || !ranges_disjoint(lo, 1, hi, 1)
    {
        return 0;
    }
    let Some(texels) = (unsafe { slice_from_raw_mut(texels_ptr, texels_len) }) else {
        return 0;
    };
    track_print_shape(
        texels,
        unsafe { *at },
        unsafe { *heading },
        unsafe { &*clock },
        unsafe { *focus },
        unsafe { &*shape },
        foot_z,
        kind,
        unsafe { &mut *lo },
        unsafe { &mut *hi },
    );
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_pass_env_track_foot_live(
    ring_ptr: *const EnvVec4,
    ring_len: usize,
    now: f32,
    foot_splash_on: u8,
    out_ptr: *mut EnvVec4,
    out_cap: usize,
) -> usize {
    if !ranges_disjoint(ring_ptr, ring_len, out_ptr, out_cap) {
        return 0;
    }
    let Some(ring) = (unsafe { slice_from_raw(ring_ptr, ring_len) }) else {
        return 0;
    };
    let Some(out_live) = (unsafe { slice_from_raw_mut(out_ptr, out_cap) }) else {
        return 0;
    };
    track_foot_live(ring, now, foot_splash_on != 0, out_live)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_env_foot_ring_next(cur: usize) -> usize {
    foot_ring_next(cur)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_env_foot_side_bucket(id: u32) -> usize {
    foot_side_bucket(id)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_env_wet_step_grounded(own_type: i32, app_type: i32) -> u8 {
    u8::from(wet_step_grounded(own_type, app_type))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_env_wet_step_row(own_type: i32, app_type: i32, soft: u8) -> i32 {
    wet_step_row(own_type, app_type, soft != 0)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_env_wet_step_group(size: i32, is_player: u8) -> u8 {
    wet_step_group(size, is_player != 0)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_env_wet_step_choose(
    open: u8,
    surface: i32,
    snow_on: u8,
    snow_above: u8,
    wet_on: u8,
    wet_above: u8,
) -> u8 {
    wet_step_choose(
        open != 0,
        surface,
        snow_on != 0,
        snow_above != 0,
        wet_on != 0,
        wet_above != 0,
    )
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_env_track_stock_surface_kind(surface: i32) -> u8 {
    track_stock_surface_kind(surface)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_pass_env_track_classify_surface_text(
    label_ptr: *const u8,
    label_len: usize,
    name_ptr: *const u8,
    name_len: usize,
    sound_ptr: *const u8,
    sound_len: usize,
) -> u8 {
    let Some(label) = (unsafe { bytes_checked(label_ptr, label_len) }) else {
        return cx_core::alloy::pass::env::PRINT_KIND_NONE;
    };
    let Some(name) = (unsafe { bytes_checked(name_ptr, name_len) }) else {
        return cx_core::alloy::pass::env::PRINT_KIND_NONE;
    };
    let Some(sound) = (unsafe { bytes_checked(sound_ptr, sound_len) }) else {
        return cx_core::alloy::pass::env::PRINT_KIND_NONE;
    };
    track_classify_surface_text(label, name, sound)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_env_track_resolve_print_kind(
    weather_snow: u8,
    surf_kind: u8,
    mtr_override: u8,
) -> u8 {
    track_resolve_print_kind(weather_snow != 0, surf_kind, mtr_override)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_pass_env_feet_plant(
    feet_ptr: *mut FootPod,
    feet_len: usize,
    centre: f32,
    ground: f32,
) -> u8 {
    let Some(feet) = (unsafe { slice_from_raw_mut(feet_ptr, feet_len) }) else {
        return 0;
    };
    u8::from(feet_plant(feet, centre, ground))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_pass_env_feet_closest_point_on_tri_2d(
    px: f32,
    py: f32,
    a: *const EnvVec3,
    b: *const EnvVec3,
    c: *const EnvVec3,
    out: *mut ClosestTriOut,
) -> u8 {
    if !ptr_ok(a)
        || !ptr_ok(b)
        || !ptr_ok(c)
        || !mut_ptr_ok(out)
        || !ranges_disjoint(a, 1, out, 1)
        || !ranges_disjoint(b, 1, out, 1)
        || !ranges_disjoint(c, 1, out, 1)
    {
        return 0;
    }
    unsafe { *out = feet_closest_point_on_tri_2d(px, py, *a, *b, *c) };
    1
}

// ===========================================================================
// 3. Particles
// ===========================================================================

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_env_part_blend_class(blend: i32) -> i32 {
    part_blend_class(blend)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_env_part_will_sort(cls: i32, parts: i32) -> u8 {
    u8::from(part_will_sort(cls, parts))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_env_part_softness_for(
    splat: u8,
    render_type: i32,
    s_max: f32,
) -> f32 {
    part_softness_for(splat != 0, render_type, s_max)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_env_part_emissive_clamp(raw: f32) -> f32 {
    part_emissive_clamp(raw)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_env_part_effective_count(part_count: i32, render_type: i32) -> i32 {
    part_effective_count(part_count, render_type)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_env_part_next_buf_cap(current: i32, need: i64) -> i32 {
    part_next_buf_cap(current, need)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_pass_env_part_resolve_tint_mode(
    draws_lit: u8,
    is_tinted: u8,
    out: *mut PartTintModeOut,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = part_resolve_tint_mode(draws_lit != 0, is_tinted != 0) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_pass_env_part_prev_centre(
    fresh: u8,
    held: *const EnvVec3,
    centre: *const EnvVec3,
    out: *mut EnvVec3,
) -> u8 {
    if !ptr_ok(held)
        || !ptr_ok(centre)
        || !mut_ptr_ok(out)
        || !ranges_disjoint(held, 1, out, 1)
        || !ranges_disjoint(centre, 1, out, 1)
    {
        return 0;
    }
    unsafe { *out = part_prev_centre(fresh != 0, *held, *centre) };
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_env_part_rsqrt(x: f32) -> f32 {
    part_rsqrt(x)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_pass_env_part_norm3(v: *const EnvVec3, out: *mut EnvVec3) -> u8 {
    if !ptr_ok(v) || !mut_ptr_ok(out) || !ranges_disjoint(v, 1, out, 1) {
        return 0;
    }
    unsafe { *out = part_norm3(*v) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_pass_env_part_axis_x(
    w: f32,
    x: f32,
    y: f32,
    z: f32,
    out: *mut EnvVec3,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = part_axis_x(w, x, y, z) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_pass_env_part_axis_z(
    w: f32,
    x: f32,
    y: f32,
    z: f32,
    out: *mut EnvVec3,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = part_axis_z(w, x, y, z) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_pass_env_part_qmul(
    a: *const EnvVec4,
    b: *const EnvVec4,
    out: *mut EnvVec4,
) -> u8 {
    if !ptr_ok(a)
        || !ptr_ok(b)
        || !mut_ptr_ok(out)
        || !ranges_disjoint(a, 1, out, 1)
        || !ranges_disjoint(b, 1, out, 1)
    {
        return 0;
    }
    unsafe { *out = part_qmul(*a, *b) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_pass_env_part_basis(
    cam_xyzw: *const EnvVec4,
    out: *mut PartBasisOut,
) -> u8 {
    if !ptr_ok(cam_xyzw) || !mut_ptr_ok(out) || !ranges_disjoint(cam_xyzw, 1, out, 1) {
        return 0;
    }
    unsafe { *out = part_basis(*cam_xyzw) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_pass_env_part_uv_frame(
    cur_frame: i32,
    cur_frame_time: f32,
    age: f32,
    period: f32,
    frame_start: f32,
    frame_end: f32,
    gx: i32,
    gy: i32,
    guard: u8,
    out: *mut PartFrameOut,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe {
        *out = part_uv_frame(
            cur_frame,
            cur_frame_time,
            age,
            period,
            frame_start,
            frame_end,
            gx,
            gy,
            guard != 0,
        );
    }
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_env_part_next_cell(
    cur_frame: i32,
    frame_time: f32,
    age: f32,
    life: f32,
    period: f32,
    frame_start: f32,
    frame_end: f32,
    gx: i32,
    gy: i32,
    guard: u8,
) -> PartNextCell {
    part_next_cell(cur_frame, frame_time, age, life, period, frame_start, frame_end, gx, gy, guard != 0)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_pass_env_part_tint_as_stored(
    linear: *const EnvVec3,
    out: *mut EnvVec3,
) -> u8 {
    if !ptr_ok(linear) || !mut_ptr_ok(out) || !ranges_disjoint(linear, 1, out, 1) {
        return 0;
    }
    unsafe { *out = part_tint_as_stored(*linear) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_pass_env_part_tint_accumulate_light(
    origin: *const EnvVec3,
    pr: *const EnvVec4,
    col: *const EnvVec3,
    acc: *mut EnvVec3,
) -> u8 {
    if !ptr_ok(origin)
        || !ptr_ok(pr)
        || !ptr_ok(col)
        || !mut_ptr_ok(acc)
        || !ranges_disjoint(origin, 1, acc, 1)
        || !ranges_disjoint(pr, 1, acc, 1)
        || !ranges_disjoint(col, 1, acc, 1)
    {
        return 0;
    }
    part_tint_accumulate_light(unsafe { *origin }, unsafe { *pr }, unsafe { *col }, unsafe {
        &mut *acc
    });
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_env_part_tint_clamp_cell(v: f32, min: f32, inv_cell: f32) -> i32 {
    part_tint_clamp_cell(v, min, inv_cell) as i32
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_pass_env_part_take_rec_span(
    free_ptr: *mut RecSpan,
    free_cap: usize,
    free_n: *mut usize,
    rec_top: i32,
    want: i32,
) -> i32 {
    if want <= 0 || !mut_ptr_ok(free_n) || !ranges_disjoint(free_ptr, free_cap, free_n, 1) {
        return -1;
    }
    let Some(free) = (unsafe { slice_from_raw_mut(free_ptr, free_cap) }) else {
        return -1;
    };
    let cur_n = unsafe { *free_n };
    if !rec_spans_wf_check(free, cur_n, rec_top) {
        return -1;
    }
    part_take_rec_span(free, unsafe { &mut *free_n }, rec_top, want)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_pass_env_part_return_rec_span(
    free_ptr: *mut RecSpan,
    free_cap: usize,
    free_n: *mut usize,
    rec_top: *mut i32,
    at: i32,
    len: i32,
) -> u8 {
    if !mut_ptr_ok(free_n)
        || !mut_ptr_ok(rec_top)
        || !ranges_disjoint(free_n, 1, rec_top, 1)
        || !ranges_disjoint(free_ptr, free_cap, free_n, 1)
        || !ranges_disjoint(free_ptr, free_cap, rec_top, 1)
    {
        return 0;
    }
    let Some(free) = (unsafe { slice_from_raw_mut(free_ptr, free_cap) }) else {
        return 0;
    };
    let cur_n = unsafe { *free_n };
    let cur_top = unsafe { *rec_top };
    if !rec_spans_wf_check(free, cur_n, cur_top) {
        return 0;
    }
    u8::from(part_return_rec_span(
        free,
        unsafe { &mut *free_n },
        unsafe { &mut *rec_top },
        at,
        len,
    ))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_pass_env_part_group_emitters(
    s_cls_ptr: *const i32,
    s_tex_ptr: *const u64,
    s_cull_ptr: *const i32,
    s_emis_bits_ptr: *const u32,
    s_db_ptr: *const u8,
    n: usize,
    batch: u8,
    max_groups: usize,
    taken_ptr: *mut u8,
    draw_order_ptr: *mut i32,
    groups_ptr: *mut PartGroupDesc,
    out_group_count: *mut usize,
    out_draw_count: *mut usize,
) -> u8 {
    if n > (i32::MAX as usize)
        || !mut_ptr_ok(out_group_count)
        || !mut_ptr_ok(out_draw_count)
        || !ranges_disjoint(out_group_count, 1, out_draw_count, 1)
    {
        return 0;
    }

    // Check pointer disjointness BEFORE materializing any Rust slices to prevent Stacked Borrows UB.
    let disjoint_ok = ranges_disjoint(taken_ptr, n, draw_order_ptr, n)
        && ranges_disjoint(taken_ptr, n, groups_ptr, max_groups)
        && ranges_disjoint(draw_order_ptr, n, groups_ptr, max_groups)
        && ranges_disjoint(taken_ptr, n, s_cls_ptr, n)
        && ranges_disjoint(taken_ptr, n, s_tex_ptr, n)
        && ranges_disjoint(taken_ptr, n, s_cull_ptr, n)
        && ranges_disjoint(taken_ptr, n, s_emis_bits_ptr, n)
        && ranges_disjoint(taken_ptr, n, s_db_ptr, n)
        && ranges_disjoint(draw_order_ptr, n, s_cls_ptr, n)
        && ranges_disjoint(draw_order_ptr, n, s_tex_ptr, n)
        && ranges_disjoint(draw_order_ptr, n, s_cull_ptr, n)
        && ranges_disjoint(draw_order_ptr, n, s_emis_bits_ptr, n)
        && ranges_disjoint(draw_order_ptr, n, s_db_ptr, n)
        && ranges_disjoint(groups_ptr, max_groups, s_cls_ptr, n)
        && ranges_disjoint(groups_ptr, max_groups, s_tex_ptr, n)
        && ranges_disjoint(groups_ptr, max_groups, s_cull_ptr, n)
        && ranges_disjoint(groups_ptr, max_groups, s_emis_bits_ptr, n)
        && ranges_disjoint(groups_ptr, max_groups, s_db_ptr, n)
        && ranges_disjoint(out_group_count, 1, taken_ptr, n)
        && ranges_disjoint(out_group_count, 1, draw_order_ptr, n)
        && ranges_disjoint(out_group_count, 1, groups_ptr, max_groups)
        && ranges_disjoint(out_draw_count, 1, taken_ptr, n)
        && ranges_disjoint(out_draw_count, 1, draw_order_ptr, n)
        && ranges_disjoint(out_draw_count, 1, groups_ptr, max_groups);
    if !disjoint_ok {
        return 0;
    }

    let Some(s_cls) = (unsafe { slice_from_raw(s_cls_ptr, n) }) else {
        return 0;
    };
    let Some(s_tex) = (unsafe { slice_from_raw(s_tex_ptr, n) }) else {
        return 0;
    };
    let Some(s_cull) = (unsafe { slice_from_raw(s_cull_ptr, n) }) else {
        return 0;
    };
    let Some(s_emis_bits) = (unsafe { slice_from_raw(s_emis_bits_ptr, n) }) else {
        return 0;
    };
    let Some(s_db) = (unsafe { slice_from_raw(s_db_ptr, n) }) else {
        return 0;
    };
    let Some(taken) = (unsafe { slice_from_raw_mut(taken_ptr, n) }) else {
        return 0;
    };
    let Some(draw_order) = (unsafe { slice_from_raw_mut(draw_order_ptr, n) }) else {
        return 0;
    };
    let Some(groups) = (unsafe { slice_from_raw_mut(groups_ptr, max_groups) }) else {
        return 0;
    };

    let (gc, dc) = part_group_emitters(
        s_cls,
        s_tex,
        s_cull,
        s_emis_bits,
        s_db,
        n,
        batch != 0,
        max_groups,
        taken,
        draw_order,
        groups,
    );
    unsafe {
        *out_group_count = gc;
        *out_draw_count = dc;
    }
    1
}

// ===========================================================================
// 4. GrassField & GrassAtlas
// ===========================================================================

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_env_grass_hash(x: u32) -> u32 {
    grass_hash(x)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_pass_env_grass_rnd(state: *mut u32) -> f32 {
    if !mut_ptr_ok(state) {
        return 0.0;
    }
    grass_rnd(unsafe { &mut *state })
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_env_grass_blades_for_face(authored: i32, per: f32) -> i32 {
    grass_blades_for_face(authored, per)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_pass_env_grass_take_record_budget(
    used: *mut i64,
    want: i64,
    out_taken: *mut i64,
    out_clipped: *mut u8,
) -> u8 {
    if !mut_ptr_ok(used)
        || !mut_ptr_ok(out_taken)
        || !mut_ptr_ok(out_clipped)
        || !ranges_disjoint(used, 1, out_taken, 1)
        || !ranges_disjoint(used, 1, out_clipped, 1)
        || !ranges_disjoint(out_taken, 1, out_clipped, 1)
    {
        return 0;
    }
    let cur = unsafe { *used };
    if cur < 0 || cur > cx_core::alloy::pass::env::GRASS_RECORD_CAP || want < 0 {
        return 0;
    }
    let (taken, clipped) = grass_take_record_budget(unsafe { &mut *used }, want);
    unsafe {
        *out_taken = taken;
        *out_clipped = u8::from(clipped);
    }
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_env_grass_snow_thin_share(
    cover: f32,
    falling: f32,
    snow_thin_knob: f32,
    snow_fall_knob: f32,
) -> f32 {
    grass_snow_thin_share(cover, falling, snow_thin_knob, snow_fall_knob)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_env_grass_keep(d: f32, lod: f32, lod_min: f32) -> f32 {
    grass_keep(d, lod, lod_min)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_pass_env_grass_horizon_far_dist(
    far_dist: f32,
    lod: f32,
    budget: i32,
    total_visible: i32,
    near_count: i32,
    hist_ptr: *const i32,
    hist_len: usize,
) -> f32 {
    let Some(hist) = (unsafe { slice_from_raw(hist_ptr, hist_len) }) else {
        return if far_dist.is_finite() && far_dist > 0.0 { far_dist } else { 0.0 };
    };
    grass_horizon_far_dist(far_dist, lod, budget, total_visible, near_count, hist)
}

/// Size the frame's grass record regions: `out_cards` takes one card region a material. 0 (nothing written) on a
/// bad pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_pass_env_grass_plan_regions(
    patches_ptr: *const GrassPatchSpan,
    patches_len: usize,
    cells_ptr: *const GrassCells,
    terms: *const GrassPlanTerms,
    out_cards: *mut i32,
    mats: usize,
    out: *mut GrassRegions,
) -> u8 {
    if !ptr_ok(terms)
        || !mut_ptr_ok(out)
        || !ranges_disjoint(out, 1, out_cards, mats)
        || !ranges_disjoint(patches_ptr, patches_len, out_cards, mats)
        || !ranges_disjoint(cells_ptr, mats, out_cards, mats)
        || !ranges_disjoint(terms, 1, out_cards, mats)
    {
        return 0;
    }
    let (Some(patches), Some(cells), Some(cards)) = (unsafe {
        (
            slice_from_raw(patches_ptr, patches_len),
            slice_from_raw(cells_ptr, mats),
            slice_from_raw_mut(out_cards, mats),
        )
    }) else {
        return 0;
    };
    let t = unsafe { *terms };
    unsafe { *out = grass_plan_regions(patches, cells, &t, cards) };
    1
}

/// Where the map of the ground's colour, `texels` a side, goes, into `map`: 1 when it is to be drawn there, 0 (nothing written) while the
/// one it holds does.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_pass_env_grass_terrain_next(map: *mut GrassTerrain, eye: *const EnvVec3, frame: i32, texels: i32) -> u8 {
    if !mut_ptr_ok(map) || !ptr_ok(eye) || !ranges_disjoint(eye, 1, map, 1) {
        return 0;
    }
    match grass_terrain_next(unsafe { &*map }, unsafe { *eye }, frame, texels) {
        Some(next) => {
            unsafe { *map = next };
            1
        }
        None => 0,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_pass_env_grass_frustum_planes(
    vp: *const EnvMat4,
    out_planes: *mut EnvVec4,
) -> u8 {
    if !ptr_ok(vp) || !mut_ptr_ok(out_planes) || !ranges_disjoint(vp, 1, out_planes, 6) {
        return 0;
    }
    let Some(planes_slice) = (unsafe { slice_from_raw_mut(out_planes, 6) }) else {
        return 0;
    };
    let planes_arr: &mut [EnvVec4; 6] = match planes_slice.try_into() {
        Ok(a) => a,
        Err(_) => return 0,
    };
    grass_frustum_planes(unsafe { &*vp }, planes_arr);
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_pass_env_grass_box_visible(
    min: *const EnvVec3,
    max: *const EnvVec3,
    planes: *const EnvVec4,
) -> u8 {
    if !ptr_ok(min) || !ptr_ok(max) || !ptr_ok(planes) {
        return 0;
    }
    let Some(planes_slice) = (unsafe { slice_from_raw(planes, 6) }) else {
        return 0;
    };
    let planes_arr: &[EnvVec4; 6] = match planes_slice.try_into() {
        Ok(a) => a,
        Err(_) => return 0,
    };
    u8::from(grass_box_visible(unsafe { *min }, unsafe { *max }, planes_arr))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_pass_env_grass_box_distance(
    min: *const EnvVec3,
    max: *const EnvVec3,
    p: *const EnvVec3,
) -> f32 {
    if !ptr_ok(min) || !ptr_ok(max) || !ptr_ok(p) {
        return f32::INFINITY;
    }
    grass_box_distance(unsafe { *min }, unsafe { *max }, unsafe { *p })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_pass_env_grass_sphere_visible(
    centre: *const EnvVec3,
    radius: f32,
    planes: *const EnvVec4,
) -> u8 {
    if !ptr_ok(centre) || !ptr_ok(planes) {
        return 0;
    }
    let Some(planes_slice) = (unsafe { slice_from_raw(planes, 6) }) else {
        return 0;
    };
    let planes_arr: &[EnvVec4; 6] = match planes_slice.try_into() {
        Ok(a) => a,
        Err(_) => return 0,
    };
    u8::from(grass_sphere_visible(unsafe { *centre }, radius, planes_arr))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_pass_env_grass_border_point_in_tri_2d(
    px: f32,
    py: f32,
    a: *const EnvVec3,
    b: *const EnvVec3,
    c: *const EnvVec3,
    out: *mut TriHitOut,
) -> u8 {
    if !ptr_ok(a)
        || !ptr_ok(b)
        || !ptr_ok(c)
        || !mut_ptr_ok(out)
        || !ranges_disjoint(a, 1, out, 1)
        || !ranges_disjoint(b, 1, out, 1)
        || !ranges_disjoint(c, 1, out, 1)
    {
        return 0;
    }
    unsafe { *out = grass_border_point_in_tri_2d(px, py, *a, *b, *c) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_pass_env_grass_splat_bounds(
    gx: f32,
    gy: f32,
    r_tex: f32,
    out: *mut PushBounds,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = grass_splat_bounds(gx, gy, r_tex) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_pass_env_grass_cull_bounds(
    gx: f32,
    gy: f32,
    hx: f32,
    hy: f32,
    out: *mut PushBounds,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = grass_cull_bounds(gx, gy, hx, hy) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_pass_env_grass_ground_foot(
    pos_ptr: *const EnvVec3,
    pos_len: usize,
    world: *const EnvMat4,
    z_top: f32,
    foot: *mut GroundFoot,
) -> u8 {
    if !ptr_ok(world) || !mut_ptr_ok(foot) {
        return 0;
    }
    let Some(pos) = (unsafe { slice_from_raw(pos_ptr, pos_len) }) else {
        return 0;
    };
    grass_ground_foot(pos, unsafe { &*world }, z_top, unsafe { &mut *foot });
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_pass_env_grass_splat_field(
    field_ptr: *mut u8,
    field_len: usize,
    gx: f32,
    gy: f32,
    r_tex: f32,
) -> u8 {
    if field_len < GRASS_PUSH_BYTES {
        return 0;
    }
    let Some(field) = (unsafe { slice_from_raw_mut(field_ptr, field_len) }) else {
        return 0;
    };
    grass_splat_field(field, gx, gy, r_tex);
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_pass_env_grass_cull_rect_field(
    field_ptr: *mut u8,
    field_len: usize,
    gx: f32,
    gy: f32,
    hx: f32,
    hy: f32,
) -> u8 {
    if field_len < GRASS_PUSH_BYTES {
        return 0;
    }
    let Some(field) = (unsafe { slice_from_raw_mut(field_ptr, field_len) }) else {
        return 0;
    };
    grass_cull_rect_field(field, gx, gy, hx, hy);
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_pass_env_grass_on_grass(
    mask_ptr: *const u8,
    mask_len: usize,
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
) -> u8 {
    if mask_len < GRASS_MASK_CELLS {
        return 0;
    }
    let Some(mask) = (unsafe { bytes_checked(mask_ptr, mask_len) }) else {
        return 0;
    };
    u8::from(grass_on_grass(mask, x0, y0, x1, y1))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_pass_env_grass_atlas_classify(
    rgba_ptr: *const u8,
    rgba_len: usize,
    w: i32,
    h: i32,
    out_cells: *mut GrassAtlasCellPod,
) -> u8 {
    if !mut_ptr_ok(out_cells) || !ranges_disjoint(rgba_ptr, rgba_len, out_cells, 4) {
        return 0;
    }
    let Some(rgba) = (unsafe { bytes_checked(rgba_ptr, rgba_len) }) else {
        return 0;
    };
    let Some(out_slice) = (unsafe { slice_from_raw_mut(out_cells, 4) }) else {
        return 0;
    };
    let out_arr: &mut [GrassAtlasCellPod; 4] = match out_slice.try_into() {
        Ok(a) => a,
        Err(_) => return 0,
    };
    grass_atlas_classify(rgba, w, h, out_arr);
    1
}

// ===========================================================================
// 5. Halos & Beams
// ===========================================================================

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_env_halo_elements_count(
    tex_len: usize,
    size_len: usize,
    pos_len: usize,
    col_len: usize,
) -> usize {
    halo_elements_count(tex_len, size_len, pos_len, col_len)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_env_halo_reserve_cap(current: usize, want: usize) -> usize {
    halo_reserve_cap(current, want)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_env_halo_fade_step(dt: f32) -> f32 {
    halo_fade_step(dt)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_pass_env_halo_tint(
    colour: *const EnvVec3,
    shift: *const EnvVec3,
    out: *mut EnvVec3,
) -> u8 {
    if !ptr_ok(colour)
        || !ptr_ok(shift)
        || !mut_ptr_ok(out)
        || !ranges_disjoint(colour, 1, out, 1)
        || !ranges_disjoint(shift, 1, out, 1)
    {
        return 0;
    }
    unsafe { *out = halo_tint(*colour, *shift) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_pass_env_halo_reaches(
    has_camera: u8,
    pos: *const EnvVec3,
    cam_pos: *const EnvVec3,
    flare_radius: f32,
) -> u8 {
    if !ptr_ok(pos) || !ptr_ok(cam_pos) {
        return 0;
    }
    u8::from(halo_reaches(has_camera != 0, unsafe { *pos }, unsafe { *cam_pos }, flare_radius))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_pass_env_halo_flares(
    has_colors: u8,
    has_textures: u8,
    dynamic: u8,
    affect_dynamic: u8,
    pos: *const EnvVec3,
    colour: *const EnvVec3,
    radius: f32,
    multiplier: f32,
    adj_radius: f32,
    focus: *const EnvVec3,
    fog_end: f32,
) -> u8 {
    if !ptr_ok(pos) || !ptr_ok(colour) || !ptr_ok(focus) {
        return 0;
    }
    u8::from(halo_flares(
        has_colors != 0,
        has_textures != 0,
        dynamic != 0,
        affect_dynamic != 0,
        unsafe { *pos },
        unsafe { *colour },
        radius,
        multiplier,
        adj_radius,
        unsafe { *focus },
        fog_end,
    ))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_pass_env_halo_batch_sort_indices(
    tex_keys_ptr: *mut u32,
    order_ptr: *mut usize,
    count: usize,
) -> u8 {
    if !ranges_disjoint(tex_keys_ptr, count, order_ptr, count) {
        return 0;
    }
    let Some(tex_keys) = (unsafe { slice_from_raw_mut(tex_keys_ptr, count) }) else {
        return 0;
    };
    let Some(order) = (unsafe { slice_from_raw_mut(order_ptr, count) }) else {
        return 0;
    };
    halo_batch_sort_indices(tex_keys, order, count);
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_env_beam_can_enroll(count: usize) -> u8 {
    u8::from(beam_can_enroll(count))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_pass_env_beam_direction_from_sun(
    has_sun: u8,
    sun_dir: *const EnvVec3,
    out: *mut BeamDirOut,
) -> u8 {
    if !ptr_ok(sun_dir) || !mut_ptr_ok(out) || !ranges_disjoint(sun_dir, 1, out, 1) {
        return 0;
    }
    unsafe { *out = beam_direction_from_sun(has_sun != 0, *sun_dir) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_pass_env_beam_direction_of_light(
    valid_light: u8,
    range: f32,
    cast_shadows: i32,
    kind: i32,
    pos: *const EnvVec3,
    out: *mut BeamDirOut,
) -> u8 {
    if !ptr_ok(pos) || !mut_ptr_ok(out) || !ranges_disjoint(pos, 1, out, 1) {
        return 0;
    }
    unsafe { *out = beam_direction_of_light(valid_light != 0, range, cast_shadows, kind, *pos) };
    1
}

// ===========================================================================
// Miri-Compatible FFI Guard & Roundtrip Tests
// ===========================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::MisalignedBuf;
    use core::ptr;

    #[test]
    fn weather_and_storm_ffi_roundtrip_and_guards() {
        let mut ba = MisalignedBuf::<256>::zeroed();
        let mut bb = MisalignedBuf::<256>::zeroed();
        let mut kinds = [0u8; WEATHER_MAX_ROWS];
        let raw = b"1, 2, 15";
        unsafe {
            assert_eq!(
                cxrs_p18_pass_env_weather_parse_row_list(
                    raw.as_ptr(),
                    raw.len(),
                    1,
                    kinds.as_mut_ptr(),
                    kinds.len()
                ),
                1
            );
            assert_eq!(cxrs_p18_pass_env_weather_kind_of(kinds.as_ptr(), kinds.len(), 15), 1);
            assert_eq!(cxrs_p18_pass_env_weather_kind_of(kinds.as_ptr(), kinds.len(), 200), 0);
            // Invalid kind / aliasing / short buffer / usize::MAX rejected.
            let kp = kinds.as_mut_ptr();
            assert_eq!(
                cxrs_p18_pass_env_weather_parse_row_list(
                    kp.cast_const(),
                    4,
                    1,
                    kp,
                    kinds.len()
                ),
                0
            );
            assert_eq!(
                cxrs_p18_pass_env_weather_parse_row_list(
                    raw.as_ptr(),
                    usize::MAX,
                    1,
                    kinds.as_mut_ptr(),
                    kinds.len()
                ),
                0
            );
            assert_eq!(
                cxrs_p18_pass_env_weather_parse_row_list(raw.as_ptr(), raw.len(), 9, kinds.as_mut_ptr(), kinds.len()),
                0
            );

            let wind = EnvVec2 { x: 2.0, y: 0.0 };
            let mut fall = EnvVec3::default();
            assert_eq!(cxrs_p18_pass_env_weather_compute_fall(&wind, 0.5, &mut fall), 1);
            assert!(fall.z < 0.0);
            assert_eq!(cxrs_p18_pass_env_weather_compute_fall(ptr::null(), 0.5, &mut fall), 0);
            assert_eq!(cxrs_p18_pass_env_weather_compute_fall(ba.ptr::<EnvVec2>(), 0.5, &mut fall), 0);
            assert_eq!(cxrs_p18_pass_env_weather_compute_fall(&wind, 0.5, bb.mut_ptr::<EnvVec3>()), 0);

            let mut phase = WeatherPhaseOut::default();
            assert_eq!(cxrs_p18_pass_env_weather_step_phase(0.0, 0.0, 0.1, 10.0, &mut phase), 1);
            assert_eq!(cxrs_p18_pass_env_weather_step_phase(0.0, 0.0, 0.1, 10.0, ba.mut_ptr()), 0);

            let mut cov = CoverDirStatePod::default();
            let mut cov_dir = EnvVec3::default();
            assert_eq!(cxrs_p18_pass_env_weather_cover_dir_update(1, &fall, 5.0, &mut cov, &mut cov_dir), 1);
            let cdp = ptr::addr_of_mut!(cov_dir);
            assert_eq!(cxrs_p18_pass_env_weather_cover_dir_update(1, cdp.cast_const(), 5.0, &mut cov, cdp), 0);

            let mut sh = EnvVec4::default();
            assert_eq!(cxrs_p18_pass_env_weather_shelter_params(10.0, 0.5, 0.4, &mut sh), 1);
            assert_eq!(cxrs_p18_pass_env_weather_shelter_params(10.0, 0.5, 0.4, ba.mut_ptr()), 0);

            let color_raw = b"#FF4422";
            let mut parsed = StormColorParsed::default();
            assert_eq!(
                cxrs_p18_pass_env_storm_try_parse_color(color_raw.as_ptr(), color_raw.len(), &mut parsed),
                1
            );
            assert_eq!(parsed.valid, 1);
            assert_eq!(
                cxrs_p18_pass_env_storm_try_parse_color(color_raw.as_ptr(), color_raw.len(), ba.mut_ptr()),
                0
            );

            let mut pal = StormPaletteOut::default();
            assert_eq!(cxrs_p18_pass_env_storm_derive_palette(1, &parsed.linear, 0, &mut pal), 1);
            assert_eq!(cxrs_p18_pass_env_storm_derive_palette(1, ba.ptr(), 0, &mut pal), 0);

            let eval_in = StormEvalIn {
                strength: 1.0,
                storm_mood: 1.0,
                storm_flash: 1.0,
                strike_age: 0.02,
                strike_duration: 0.5,
                strike_distance: 40.0,
                tint_linear: parsed.linear,
                strike_active: 1,
                strike_is_sheet: 0,
                is_snow: 0,
                has_tint: 1,
            };
            let strokes = [StormStrokeDef { start: 0.0, peak: 1.0, flash_tau: 0.05, bolt_tau: 0.07 }];
            let mut eval_out = StormEvalOut::default();
            assert_eq!(
                cxrs_p18_pass_env_storm_evaluate_lighting(&eval_in, strokes.as_ptr(), strokes.len(), &mut eval_out),
                1
            );
            assert!(eval_out.flash_intensity > 0.0);
            assert_eq!(
                cxrs_p18_pass_env_storm_evaluate_lighting(ba.ptr(), strokes.as_ptr(), strokes.len(), &mut eval_out),
                0
            );

            let mut rng = 0x1234_5678u32;
            let top = EnvVec3 { x: 0.0, y: 0.0, z: 120.0 };
            let bot = EnvVec3 { x: 5.0, y: 2.0, z: 0.0 };
            let mut segs = [StormSegRec::default(); 256];
            let n = cxrs_p18_pass_env_storm_build_forked_bolt(&mut rng, &top, &bot, 60.0, segs.as_mut_ptr(), segs.len());
            assert!(n >= 32 && n <= 256);
            let n2 = cxrs_p18_pass_env_storm_build_cloud_crawler(&mut rng, &top, &bot, 70.0, segs.as_mut_ptr(), segs.len());
            assert!(n2 >= 16 && n2 <= 256);
            assert_eq!(cxrs_p18_pass_env_storm_build_forked_bolt(ba.mut_ptr(), &top, &bot, 60.0, segs.as_mut_ptr(), segs.len()), 0);
        }
    }

    #[test]
    fn weather_surface_ffi_roundtrip_and_guards() {
        let mut ba = MisalignedBuf::<256>::zeroed();
        let mut bb = MisalignedBuf::<256>::zeroed();
        unsafe {
            let cur = SurfaceIntegrators { wet: 0.0, snow: 0.0, puddle: 0.0 };
            let mut next = SurfaceIntegrators::default();
            assert_eq!(cxrs_p18_pass_env_surface_tick_step(&cur, 1.0, 1, 1.0, 10.0, 20.0, 20.0, 0.5, 0.6, 1, 0, &mut next), 1);
            assert!(next.wet > 0.0 && next.snow > 0.0);
            let np = ptr::addr_of_mut!(next);
            assert_eq!(cxrs_p18_pass_env_surface_tick_step(np.cast_const(), 1.0, 1, 1.0, 10.0, 20.0, 20.0, 0.5, 0.6, 1, 0, np), 0);

            let ext = EnvVec2 { x: 100.0, y: 80.0 };
            let mut fit = MapFitOut::default();
            assert_eq!(cxrs_p18_pass_env_map_fit(&ext, 2.0, &mut fit), 1);
            assert_eq!(fit.size, 200);
            assert_eq!(cxrs_p18_pass_env_map_fit(ba.ptr(), 2.0, &mut fit), 0);

            let mut sv = SplashVelState { vel: EnvVec2::default(), was_c: EnvVec2::default(), was_t: -1.0 };
            let c1 = EnvVec2 { x: 1.0, y: 2.0 };
            let mut vel = EnvVec2::default();
            assert_eq!(cxrs_p18_pass_env_splash_velocity_step(&mut sv, &c1, 0.5, &mut vel), 1);
            assert_eq!(cxrs_p18_pass_env_splash_velocity_step(&mut sv, &c1, 0.5, ba.mut_ptr()), 0);

            let mut addr = TrackTexelAddr::default();
            assert_eq!(cxrs_p18_pass_env_track_texel_addr(-1, -1, &mut addr), 1);
            assert_eq!(addr.lx, 1023);
            assert_eq!(cxrs_p18_pass_env_track_texel_addr(-1, -1, ba.mut_ptr()), 0);

            let tag = cxrs_p18_pass_env_track_pack_tag_f32(-5, 12, 3);
            let mut unp = TrackTagUnpacked::default();
            assert_eq!(cxrs_p18_pass_env_track_unpack_tag_f32(tag, &mut unp), 1);
            assert_eq!((unp.tx, unp.ty, unp.kind), (-5, 12, 3));

            let mut spans = TrackRowSpanOut::default();
            assert_eq!(cxrs_p18_pass_env_track_row_spans(1020, 1028, 0, 1024, &mut spans), 1);
            assert_eq!((spans.y0, spans.h0, spans.y1, spans.h1), (1020, 4, 0, 5));

            // Short buffer rejected for 1M track field (no 16MB alloc needed under Miri).
            let mut small = [TrackTexelPod::default(); 4];
            let mut lo = i32::MAX;
            let mut hi = i32::MIN;
            let focus = EnvVec2 { x: 0.0, y: 0.0 };
            let clock = TrackClockPod { now: 1.0, rate: 0.0, snow_fill: 0.0 };
            let shape = PrintShapePod { toe_at: 0.05, toe_len: 0.1, toe_wide: 0.05, heel_at: -0.05, heel_len: 0.08, heel_wide: 0.04 };
            assert_eq!(
                cxrs_p18_pass_env_track_stamp_texel(small.as_mut_ptr(), 4, 0, 0, 1.0, &clock, &focus, 0.0, 1, &mut lo, &mut hi),
                0
            );
            assert_eq!(
                cxrs_p18_pass_env_track_print_shape(small.as_mut_ptr(), 4, &focus, &focus, &clock, &focus, &shape, 0.0, 1, &mut lo, &mut hi),
                0
            );
            let foot = SnowFootPod { heading: EnvVec2 { x: 1.0, y: 0.0 }, reach: 0.15, ..SnowFootPod::default() };
            assert_eq!(cxrs_p18_pass_env_track_press_snow_shape(small.as_mut_ptr(), 4, &foot, &shape, &clock, &mut lo, &mut hi), 0.0);
            let grid = [1.0f32; 4];
            assert_eq!(
                cxrs_p18_pass_env_track_press_snow_grid(small.as_mut_ptr(), 4, &foot, 0, 0, 2, 2, grid.as_ptr(), 4, &clock, &mut lo, &mut hi),
                0.0
            );
            assert_eq!(cxrs_p18_pass_env_track_texel_shows(&small[0], 0, 0, 0.0, ba.ptr()), 0.0);
            assert_eq!(cxrs_p18_pass_env_track_snow_fill(0.0, 0.0, 1.0, 1.0, 1.0, 10.0), 0.1);

            let ring = [EnvVec4 { x: 1.0, y: 2.0, z: 0.0, w: 1.0 }; 4];
            let mut live = [EnvVec4::default(); 4];
            assert_eq!(cxrs_p18_pass_env_track_foot_live(ring.as_ptr(), 4, 1.1, 1, live.as_mut_ptr(), 4), 4);
            let lp = live.as_mut_ptr();
            assert_eq!(cxrs_p18_pass_env_track_foot_live(lp.cast_const(), 4, 1.1, 1, lp, 4), 0);

            assert_eq!(cxrs_p18_pass_env_track_classify_surface_text(b"DeepSnow".as_ptr(), 8, ptr::null(), 0, ptr::null(), 0), 1);

            let mut feet = [
                FootPod { along: -0.2, across: 0.1, low: 0.0, len: 0.2, wide: 0.1, down: 0, rig_side: 0, _pad: [0; 2] },
                FootPod { along: 0.2, across: -0.1, low: 0.0, len: 0.2, wide: 0.1, down: 0, rig_side: 1, _pad: [0; 2] },
            ];
            assert_eq!(cxrs_p18_pass_env_feet_plant(feet.as_mut_ptr(), feet.len(), 0.0, 0.0), 1);
            assert_eq!(cxrs_p18_pass_env_feet_plant(ba.mut_ptr(), 2, 0.0, 0.0), 0);

            let a = EnvVec3 { x: 0.0, y: 0.0, z: 1.0 };
            let b = EnvVec3 { x: 2.0, y: 0.0, z: 1.0 };
            let c = EnvVec3 { x: 0.0, y: 2.0, z: 1.0 };
            let mut tri = ClosestTriOut::default();
            assert_eq!(cxrs_p18_pass_env_feet_closest_point_on_tri_2d(0.5, 0.5, &a, &b, &c, &mut tri), 1);
            assert_eq!(tri.d2, 0.0);
            assert_eq!(cxrs_p18_pass_env_feet_closest_point_on_tri_2d(0.5, 0.5, &a, &b, &c, bb.mut_ptr()), 0);
        }
    }

    #[test]
    fn particles_ffi_roundtrip_and_guards() {
        let mut ba = MisalignedBuf::<256>::zeroed();
        unsafe {
            let mut mode = PartTintModeOut::default();
            assert_eq!(cxrs_p18_pass_env_part_resolve_tint_mode(1, 1, &mut mode), 1);
            assert_eq!(mode.cpu_tinted, 0);
            assert_eq!(mode.lit_centre_w, 1.0);
            assert_eq!(cxrs_p18_pass_env_part_resolve_tint_mode(1, 1, ba.mut_ptr()), 0);

            let cam = EnvVec4 { x: 0.0, y: 0.0, z: 0.0, w: 1.0 };
            let mut basis = PartBasisOut::default();
            assert_eq!(cxrs_p18_pass_env_part_basis(&cam, &mut basis), 1);
            assert_eq!(basis.fwd.z, 1.0);

            let mut frame = PartFrameOut::default();
            assert_eq!(cxrs_p18_pass_env_part_uv_frame(0, 0.0, 1.0, 0.5, 0.0, 3.0, 2, 2, 1, &mut frame), 1);
            assert_eq!(frame.advanced, 1);

            let origin = EnvVec3 { x: 0.0, y: 0.0, z: 0.0 };
            let pr = EnvVec4 { x: 1.0, y: 0.0, z: 0.0, w: 10.0 };
            let col = EnvVec3 { x: 1.0, y: 0.5, z: 0.0 };
            let mut acc = EnvVec3::default();
            assert_eq!(cxrs_p18_pass_env_part_tint_accumulate_light(&origin, &pr, &col, &mut acc), 1);
            assert!(acc.x > 0.0);
            let ap = ptr::addr_of_mut!(acc);
            assert_eq!(cxrs_p18_pass_env_part_tint_accumulate_light(ap.cast_const(), &pr, &col, ap), 0);

            let mut free = [RecSpan::default(); 8];
            let mut free_n = 0usize;
            let mut top = 100i32;
            assert_eq!(cxrs_p18_pass_env_part_return_rec_span(free.as_mut_ptr(), 8, &mut free_n, &mut top, 20, 10), 1);
            assert_eq!(free_n, 1);
            assert_eq!(cxrs_p18_pass_env_part_take_rec_span(free.as_mut_ptr(), 8, &mut free_n, top, 10), 20);
            assert_eq!(free_n, 0);
            assert_eq!(cxrs_p18_pass_env_part_take_rec_span(ba.mut_ptr(), 8, &mut free_n, top, 10), -1);

            let s_cls = [2i32, 0, 2];
            let s_tex = [1u64, 1, 1];
            let s_cull = [0i32; 3];
            let s_emis = [0u32; 3];
            let s_db = [0u8; 3];
            let mut taken = [0u8; 3];
            let mut order = [0i32; 3];
            let mut groups = [PartGroupDesc::default(); 3];
            let (mut gc, mut dc) = (0usize, 0usize);
            assert_eq!(
                cxrs_p18_pass_env_part_group_emitters(
                    s_cls.as_ptr(), s_tex.as_ptr(), s_cull.as_ptr(), s_emis.as_ptr(), s_db.as_ptr(),
                    3, 1, 3, taken.as_mut_ptr(), order.as_mut_ptr(), groups.as_mut_ptr(),
                    &mut gc, &mut dc,
                ),
                1
            );
            assert_eq!((gc, dc), (2, 3));
            // Aliasing taken == s_db rejected.
            let tp = taken.as_mut_ptr();
            assert_eq!(
                cxrs_p18_pass_env_part_group_emitters(
                    s_cls.as_ptr(), s_tex.as_ptr(), s_cull.as_ptr(), s_emis.as_ptr(), tp.cast_const(),
                    3, 1, 3, tp, order.as_mut_ptr(), groups.as_mut_ptr(),
                    &mut gc, &mut dc,
                ),
                0
            );
        }
    }

    #[test]
    fn grass_and_halos_beams_ffi_roundtrip_and_guards() {
        let mut ba = MisalignedBuf::<256>::zeroed();
        unsafe {
            let mut used = 0i64;
            let mut taken = 0i64;
            let mut clipped = 0u8;
            assert_eq!(cxrs_p18_pass_env_grass_take_record_budget(&mut used, 100, &mut taken, &mut clipped), 1);
            assert_eq!((used, taken, clipped), (100, 100, 0));
            let up = ptr::addr_of_mut!(used);
            assert_eq!(cxrs_p18_pass_env_grass_take_record_budget(up, 100, up, &mut clipped), 0);

            let spans = [GrassPatchSpan { blades: 1000, mat: 0, near: 5.0, far: 15.0 }];
            let cells = [GrassCells { prob: [0.5, 0.0, 0.0, 0.5], blade_bits: 1 }];
            let terms = GrassPlanTerms { lod: 60.0, lod_min: 0.02, blade_lod: 28.0, snow_thin: 0.0, tuft_keep: 1.0 };
            let mut cards = [0i32; 1];
            let mut regions = GrassRegions::default();
            assert_eq!(cxrs_p18_pass_env_grass_plan_regions(spans.as_ptr(), 1, cells.as_ptr(), &terms, cards.as_mut_ptr(), 1, &mut regions), 1);
            assert!(regions.near >= 500 && regions.far == 0 && cards[0] >= 500 && regions.fitted == 0);
            assert_eq!(cxrs_p18_pass_env_grass_plan_regions(ptr::null(), 1, cells.as_ptr(), &terms, cards.as_mut_ptr(), 1, &mut regions), 0);
            assert_eq!(cxrs_p18_pass_env_grass_plan_regions(spans.as_ptr(), 1, cells.as_ptr(), ptr::null(), cards.as_mut_ptr(), 1, &mut regions), 0);

            let vp = EnvMat4 { m: [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0] };
            let mut planes = [EnvVec4::default(); 6];
            assert_eq!(cxrs_p18_pass_env_grass_frustum_planes(&vp, planes.as_mut_ptr()), 1);
            let bmin = EnvVec3 { x: -0.5, y: -0.5, z: -0.5 };
            let bmax = EnvVec3 { x: 0.5, y: 0.5, z: 0.5 };
            assert_eq!(cxrs_p18_pass_env_grass_box_visible(&bmin, &bmax, planes.as_ptr()), 1);
            assert_eq!(cxrs_p18_pass_env_grass_sphere_visible(&bmin, 0.5, planes.as_ptr()), 1);
            assert_eq!(cxrs_p18_pass_env_grass_frustum_planes(ba.ptr(), planes.as_mut_ptr()), 0);

            let (mut map, eye) = (GrassTerrain::default(), EnvVec3 { x: 5.0, y: 6.0, z: 1.0 });
            assert_eq!(cxrs_p18_pass_env_grass_terrain_next(&mut map, &eye, 7, 512), 1);
            assert_eq!((map.frame, map.draws), (7, 1));
            assert_eq!(cxrs_p18_pass_env_grass_terrain_next(&mut map, &eye, 8, 512), 0);
            assert_eq!(cxrs_p18_pass_env_grass_terrain_next(ptr::null_mut(), &eye, 8, 512), 0);
            assert_eq!(cxrs_p18_pass_env_grass_terrain_next(&mut map, ptr::null(), 8, 512), 0);

            let mut pb = PushBounds::default();
            assert_eq!(cxrs_p18_pass_env_grass_splat_bounds(-4.0, 20.0, 6.0, &mut pb), 1);
            assert_eq!((pb.valid, pb.x0, pb.x1), (1, 0, 3));
            // Short push/mask buffers rejected safely.
            let mut tiny = [0u8; 8];
            assert_eq!(cxrs_p18_pass_env_grass_splat_field(tiny.as_mut_ptr(), 8, 10.0, 10.0, 4.0), 0);
            assert_eq!(cxrs_p18_pass_env_grass_cull_rect_field(tiny.as_mut_ptr(), 8, 10.0, 10.0, 4.0, 4.0), 0);
            assert_eq!(cxrs_p18_pass_env_grass_on_grass(tiny.as_ptr(), 8, 0, 0, 1, 1), 0);

            // Small 16x16 RGBA atlas classify roundtrip.
            let rgba = [0u8; 16 * 16 * 4];
            let mut cells = [GrassAtlasCellPod::default(); 4];
            assert_eq!(cxrs_p18_pass_env_grass_atlas_classify(rgba.as_ptr(), rgba.len(), 16, 16, cells.as_mut_ptr()), 1);
            assert_eq!(cells[0].blade, 0);
            assert_eq!(cxrs_p18_pass_env_grass_atlas_classify(rgba.as_ptr(), rgba.len(), 16, 16, ba.mut_ptr()), 0);

            // Halos & Beams
            let mut keys = [30u32, 10, 20];
            let mut ord = [0usize, 1, 2];
            assert_eq!(cxrs_p18_pass_env_halo_batch_sort_indices(keys.as_mut_ptr(), ord.as_mut_ptr(), 3), 1);
            assert_eq!(keys, [10, 20, 30]);
            assert_eq!(ord, [1, 2, 0]);
            assert_eq!(cxrs_p18_pass_env_halo_batch_sort_indices(ba.mut_ptr(), ord.as_mut_ptr(), 3), 0);

            let sun = EnvVec3 { x: 0.0, y: 0.0, z: -2.0 };
            let mut bdir = BeamDirOut::default();
            assert_eq!(cxrs_p18_pass_env_beam_direction_from_sun(1, &sun, &mut bdir), 1);
            assert_eq!(bdir.valid, 1);
            assert_eq!(bdir.dir.z, -1.0);
            assert_eq!(cxrs_p18_pass_env_beam_direction_from_sun(1, ba.ptr(), &mut bdir), 0);
        }
    }
}
