//! Phase 18 Slice 4 (`alloy_pass_light`) C ABI exports and Miri alignment/aliasing-guard tests for
//! `cx_core::alloy::pass::lighting`:
//! - `CasterPass` & `CasterGather` (`cxrs_p18_pass_light_caster_*`)
//! - `LightmapBake` (`cxrs_p18_pass_light_lm_*`)
//! - `AlloyLights` (`cxrs_p18_pass_light_lights_*`)
//! - `FogVolume` / `FogVolume.TileMask` / `SceneFog` (`cxrs_p18_pass_light_fog_*`)
//! - `Lut` / `LutFormat` / `LutPass` / `LutPolicy` (`cxrs_p18_pass_light_lut_*`)
//!
//! All multi-field structs are returned via `*mut Out` out-pointers for Win64 ABI compliance.

use core::mem::size_of;

use cx_core::alloy::pass::lighting::{
    CASTER_MAX_CUBES, CasterDrawCmd, FogMediumOut,
    FogSunShareOut, FogTileMaskOut, LightAttenPair, LightOrderOut, LightPerspectiveOut,
    LightSnapshot, LightVolumeOut, LmHoldEvalOut, LmShow, LutPolicyChoice, Vec3Out, caster_clear_runs,
    caster_gather_cmd_bytes, caster_gather_src_uints, caster_gather_tri_word,
    caster_local_cube_pages_for_heap, caster_local_cube_pages_sized, caster_validate_indirect_cmd,
    fog_ambient, fog_far_view, fog_jitter, fog_medium_for, fog_opaque_distance, fog_runs,
    fog_sun_share, fog_tile_mask_build, fog_tile_mask_set_bit, lights_bounds_ok, lights_day_dim,
    lights_effective_bin_cap, lights_latch_atten, lights_order, lights_pack_slot_word,
    lights_sphere_alpha, lights_sphere_energy, lights_sphere_peak, lights_sss_k,
    lights_try_perspective, lm_bake_fraction, lm_band_rows, lm_baseline_ready, lm_claims_in,
    lm_copy_per, lm_cover_input, lm_desired_tier, lm_dominant_phase, lm_drained,
    lm_drift_can_reclose, lm_few, lm_fnv1a_mix, lm_halve_key, lm_held_wait_continues, lm_hold_can_follow,
    lm_hold_cap_seconds, lm_hold_step_verdict, lm_idle_out, lm_in_window, lm_is_blob_name,
    lm_key_sample_beats, lm_pack_over_budget, lm_pack_ring, lm_quantize, lm_rect_density, lm_show_step, lm_slice_end,
    lm_tier_radius_scale, lm_union_places, lm_validate_area_union, lm_validate_readback_bytes,
    lut_is_none, lut_policy_can_insert, lut_policy_select, lut_sanitize_resref,
    scene_fog_effective_start, scene_fog_far_for_fog, scene_fog_opaque_distance,
};
use cx_host::services::alloy::light_volume::light_volume_step;

use crate::{bytes_from_raw, bytes_from_raw_mut, ranges_disjoint};

#[inline]
fn mut_ptr_ok<T>(p: *mut T) -> bool {
    !p.is_null() && p.is_aligned()
}

#[inline]
fn const_ptr_ok<T>(p: *const T) -> bool {
    !p.is_null() && p.is_aligned()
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
unsafe fn checked_bytes<'a>(ptr: *const u8, len: usize) -> Option<&'a [u8]> {
    if len == 0 {
        return Some(&[]);
    }
    if ptr.is_null() || len > (isize::MAX as usize) {
        return None;
    }
    Some(unsafe { bytes_from_raw(ptr, len) })
}

#[inline]
unsafe fn checked_bytes_mut<'a>(ptr: *mut u8, len: usize) -> Option<&'a mut [u8]> {
    if len == 0 {
        return Some(&mut []);
    }
    if ptr.is_null() || len > (isize::MAX as usize) {
        return None;
    }
    Some(unsafe { bytes_from_raw_mut(ptr, len) })
}

// ===========================================================================
// 1. CasterPass / CasterGather
// ===========================================================================

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_light_caster_local_cube_pages_sized(
    used: i32,
    held: i32,
    limit: i32,
    face_size: i32,
) -> i32 {
    let lim = limit.clamp(0, CASTER_MAX_CUBES as i32);
    let u = used.clamp(0, lim);
    let h = held.clamp(0, lim);
    caster_local_cube_pages_sized(u, h, lim, face_size)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_light_caster_local_cube_pages_for_heap(
    used: i32,
    held: i32,
    limit: i32,
    face_size: i32,
    heap_mib: i64,
) -> i32 {
    let lim = limit.clamp(0, CASTER_MAX_CUBES as i32);
    let u = used.clamp(0, lim);
    let h = held.clamp(0, lim);
    caster_local_cube_pages_for_heap(u, h, lim, face_size, heap_mib)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_pass_light_caster_validate_indirect_cmd(
    cmd: *const CasterDrawCmd,
    max_indices: u32,
    max_slots: u32,
    layered: u8,
    max_views: u32,
) -> u8 {
    if !const_ptr_ok(cmd) {
        return 0;
    }
    u8::from(caster_validate_indirect_cmd(
        unsafe { &*cmd },
        max_indices,
        max_slots,
        layered != 0,
        max_views,
    ))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_light_caster_gather_tri_word(groups: i32, level: i32) -> i32 {
    if !(0..=1_000_000).contains(&groups) || !(0..3).contains(&level) {
        return -1;
    }
    caster_gather_tri_word(groups, level)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_pass_light_caster_gather_src_uints(
    draw_n: usize,
    out: *mut usize,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    match caster_gather_src_uints(draw_n) {
        Some(v) => {
            unsafe { *out = v };
            1
        }
        None => 0,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_pass_light_caster_gather_cmd_bytes(
    cmd_count: usize,
    out: *mut usize,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    match caster_gather_cmd_bytes(cmd_count) {
        Some(v) => {
            unsafe { *out = v };
            1
        }
        None => 0,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_pass_light_caster_clear_runs(
    layers_ptr: *mut i32,
    layers_len: usize,
    out_first_ptr: *mut i32,
    out_count_ptr: *mut i32,
    out_cap: usize,
) -> i32 {
    if layers_len > 1_000_000 || out_cap < layers_len {
        return -1;
    }
    if !ranges_disjoint(layers_ptr, layers_len, out_first_ptr, out_cap)
        || !ranges_disjoint(layers_ptr, layers_len, out_count_ptr, out_cap)
        || !ranges_disjoint(out_first_ptr, out_cap, out_count_ptr, out_cap)
    {
        return -1;
    }
    let Some(layers) = (unsafe { slice_from_raw_mut(layers_ptr, layers_len) }) else {
        return -1;
    };
    let Some(out_first) = (unsafe { slice_from_raw_mut(out_first_ptr, out_cap) }) else {
        return -1;
    };
    let Some(out_count) = (unsafe { slice_from_raw_mut(out_count_ptr, out_cap) }) else {
        return -1;
    };
    for &l in layers.iter() {
        if !(0..1_000_000).contains(&l) {
            return -1;
        }
    }
    caster_clear_runs(layers, out_first, out_count) as i32
}

// ===========================================================================
// 2. LightmapBake
// ===========================================================================

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_light_lm_hold_can_follow(
    loaded_hooked: u8,
    enabled: u8,
    hold_seconds: i32,
) -> u8 {
    u8::from(lm_hold_can_follow(loaded_hooked != 0, enabled != 0, hold_seconds))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_light_lm_cover_input(covering: u8, kind: u8, press_spent: u8) -> u8 {
    lm_cover_input(covering != 0, kind, press_spent != 0)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_light_lm_baseline_ready(bake_ready: u8, textures_in: u8) -> u8 {
    u8::from(lm_baseline_ready(bake_ready != 0, textures_in != 0))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_light_lm_claims_in(
    silent_hold: u8,
    area_claimed: i32,
    area_base: i32,
) -> u8 {
    u8::from(lm_claims_in(silent_hold != 0, area_claimed, area_base))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_light_lm_drained(
    frame: i32,
    quiet_from: i32,
    window_frames: i32,
    since: f32,
    window_seconds: f32,
) -> u8 {
    u8::from(lm_drained(
        frame,
        quiet_from,
        window_frames,
        since,
        window_seconds,
    ))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_light_lm_idle_out(presents: i32, since: f32) -> u8 {
    u8::from(lm_idle_out(presents, since))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_light_lm_hold_cap_seconds(hold_seconds: i32) -> f32 {
    lm_hold_cap_seconds(hold_seconds)
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_p18_pass_light_lm_hold_step_verdict(
    baseline_in: u8,
    idle_under_hold: u8,
    idle_out: u8,
    no_rect_source: u8,
    cap_reached: u8,
    enabled: u8,
    silent_hold: u8,
    silent_cap_reached: u8,
    waits: u8,
    hard_cap_reached: u8,
    out: *mut LmHoldEvalOut,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe {
        *out = lm_hold_step_verdict(
            baseline_in != 0,
            idle_under_hold != 0,
            idle_out != 0,
            no_rect_source != 0,
            cap_reached != 0,
            enabled != 0,
            silent_hold != 0,
            silent_cap_reached != 0,
            waits != 0,
            hard_cap_reached != 0,
        )
    };
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_light_lm_pack_ring(dist: f32, tier: i32, baseline: i32) -> i32 {
    lm_pack_ring(dist, tier, baseline)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_light_lm_few(some: i32, all: i32) -> u8 {
    u8::from(lm_few(some, all))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_pass_light_lm_show_step(
    s: *mut LmShow,
    landed: i32,
    coming: i32,
    detail_in: u8,
    frame: i32,
    now_ms: i64,
    sweep_frames: i32,
) {
    if !mut_ptr_ok(s) {
        return;
    }
    unsafe {
        *s = lm_show_step(*s, landed, coming, detail_in != 0, frame, now_ms, sweep_frames);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_light_lm_bake_fraction(phase: i32, n: i32, m: i32) -> f32 {
    lm_bake_fraction(phase, n, m)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_light_lm_band_rows(w: i32, h: i32, row: i32) -> i32 {
    if w > 4096 || h > 4096 {
        return 0;
    }
    lm_band_rows(w, h, row)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_light_lm_slice_end(done: i64, total: i64, per: i64) -> i64 {
    lm_slice_end(done.max(0), total.max(0), per.max(0))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_light_lm_copy_per(hold: u8) -> i64 {
    lm_copy_per(hold != 0)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_light_lm_rect_density(knob: i32, interior: u8, tile: u8) -> i32 {
    lm_rect_density(knob, interior != 0, tile != 0)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_light_lm_key_sample_beats(have: u8, held: u64, key: u64) -> u8 {
    u8::from(lm_key_sample_beats(have != 0, held, key))
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn cxrs_p18_pass_light_lm_union_places(
    u_page: i32,
    u_x0: i32,
    u_y0: i32,
    e_x: i32,
    e_y: i32,
    e_w: i32,
    e_h: i32,
    r_page: i32,
    r_x: i32,
    r_y: i32,
    r_w: i32,
    r_h: i32,
) -> u8 {
    u8::from(lm_union_places(
        u_page, u_x0, u_y0, e_x, e_y, e_w, e_h, r_page, r_x, r_y, r_w, r_h,
    ))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_light_lm_validate_area_union(
    page: i32,
    layers: i32,
    x0: i32,
    y0: i32,
    w: i32,
    h: i32,
) -> u8 {
    u8::from(lm_validate_area_union(page, layers, x0, y0, w, h))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_light_lm_validate_readback_bytes(w: i32, h: i32) -> i64 {
    lm_validate_readback_bytes(w, h)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_pass_light_lm_is_blob_name(ptr: *const u8, len: usize) -> u8 {
    let Some(bytes) = (unsafe { checked_bytes(ptr, len) }) else {
        return 0;
    };
    u8::from(lm_is_blob_name(bytes))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_light_lm_tier_radius_scale(tier: i32) -> i32 {
    lm_tier_radius_scale(tier)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_light_lm_desired_tier(dist: f32, near: f32, baseline: i32) -> i32 {
    lm_desired_tier(dist, near, baseline)
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn cxrs_p18_pass_light_lm_in_window(
    cx: f32,
    cy: f32,
    cz: f32,
    r: f32,
    ox: f32,
    oy: f32,
    oz: f32,
    radius: f32,
) -> u8 {
    u8::from(lm_in_window([cx, cy, cz], r, [ox, oy, oz], radius))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_light_lm_held_wait_continues(
    held_still: i32,
    collect_due: u8,
    wait_frames: i32,
    dyn_hold_frames: i32,
) -> u8 {
    u8::from(lm_held_wait_continues(
        held_still,
        collect_due != 0,
        wait_frames,
        dyn_hold_frames,
    ))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_pass_light_lm_dominant_phase(
    ticks_ptr: *const i64,
    ticks_len: usize,
) -> i32 {
    let Some(ticks) = (unsafe { slice_from_raw(ticks_ptr, ticks_len) }) else {
        return 0;
    };
    lm_dominant_phase(ticks) as i32
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_light_lm_drift_can_reclose(
    fresh_removal: u8,
    closes: i32,
    removal_closes: i32,
) -> u8 {
    u8::from(lm_drift_can_reclose(
        fresh_removal != 0,
        closes,
        removal_closes,
    ))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_light_lm_pack_over_budget(
    elapsed_ticks: i64,
    frequency: i64,
    hold: u8,
) -> u8 {
    u8::from(lm_pack_over_budget(elapsed_ticks, frequency, hold != 0))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_light_lm_fnv1a_mix(h: u64, v: i64) -> u64 {
    lm_fnv1a_mix(h, v)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_light_lm_halve_key(key0: u64, halved: i32) -> u64 {
    lm_halve_key(key0, halved)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_light_lm_quantize(v: f32, step: f32) -> i64 {
    lm_quantize(v, step)
}

// ===========================================================================
// 3. AlloyLights
// ===========================================================================

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_light_lights_effective_bin_cap(
    configured: i32,
    light_count: i32,
    prev_adaptive: i32,
    cluster_cap: i32,
) -> i32 {
    lights_effective_bin_cap(configured, light_count, prev_adaptive, cluster_cap)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_light_lights_pack_slot_word(
    slot: i32,
    is_static: u8,
    is_ambient: u8,
    set_index: i32,
) -> i32 {
    lights_pack_slot_word(
        slot.clamp(-1, 127),
        is_static != 0,
        is_ambient != 0,
        set_index.clamp(-1, 32_766),
    )
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_light_lights_bounds_ok(vp_w: i32, vp_h: i32) -> u8 {
    u8::from(lights_bounds_ok(vp_w, vp_h))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_pass_light_lights_latch_atten(
    min_intensity: f32,
    max_intensity: f32,
    cutoff_mult: f32,
    out: *mut LightAttenPair,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = lights_latch_atten(min_intensity, max_intensity, cutoff_mult) };
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_light_lights_sss_k(w: f32) -> f32 {
    lights_sss_k(w)
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn cxrs_p18_pass_light_lights_day_dim(
    interior: u8,
    has_area_diffuse: u8,
    dx: f32,
    dy: f32,
    dz: f32,
    day_low: f32,
    day_high: f32,
    daylight: f32,
) -> f32 {
    lights_day_dim(
        interior != 0,
        has_area_diffuse != 0,
        [dx, dy, dz],
        day_low,
        day_high,
        daylight,
    )
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_light_lights_sphere_alpha(
    alpha: f32,
    radius: f32,
    dist: f32,
) -> f32 {
    lights_sphere_alpha(alpha, radius, dist)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_light_lights_sphere_energy(alpha: f32, alpha_p: f32) -> f32 {
    lights_sphere_energy(alpha, alpha_p)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_light_lights_sphere_peak(alpha: f32, alpha_p: f32) -> f32 {
    lights_sphere_peak(alpha, alpha_p)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_pass_light_lights_try_perspective(
    m11: f32,
    m22: f32,
    m33: f32,
    m34: f32,
    m43: f32,
    out: *mut LightPerspectiveOut,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = lights_try_perspective(m11, m22, m33, m34, m43) };
    1
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_p18_pass_light_lights_order(
    count: usize,
    pos_ranges_ptr: *const [f32; 4],
    colors_ptr: *const [f32; 3],
    slots_ptr: *const i32,
    ambients_ptr: *const u8,
    fx: f32,
    fy: f32,
    fz: f32,
    out_order_ptr: *mut i32,
    scratch_keys_ptr: *mut f32,
    out_counts: *mut LightOrderOut,
) -> u8 {
    if !mut_ptr_ok(out_counts) || count > i32::MAX as usize {
        return 0;
    }
    if !ranges_disjoint(out_order_ptr, count, scratch_keys_ptr, count)
        || !ranges_disjoint(out_order_ptr, count, pos_ranges_ptr, count)
        || !ranges_disjoint(out_order_ptr, count, colors_ptr, count)
        || !ranges_disjoint(out_order_ptr, count, slots_ptr, count)
        || !ranges_disjoint(out_order_ptr, count, ambients_ptr, count)
        || !ranges_disjoint(scratch_keys_ptr, count, pos_ranges_ptr, count)
        || !ranges_disjoint(scratch_keys_ptr, count, colors_ptr, count)
        || !ranges_disjoint(scratch_keys_ptr, count, slots_ptr, count)
        || !ranges_disjoint(scratch_keys_ptr, count, ambients_ptr, count)
        || !ranges_disjoint(out_counts, 1, out_order_ptr, count)
        || !ranges_disjoint(out_counts, 1, scratch_keys_ptr, count)
    {
        return 0;
    }
    let Some(pos_ranges) = (unsafe { slice_from_raw(pos_ranges_ptr, count) }) else {
        return 0;
    };
    let Some(colors) = (unsafe { slice_from_raw(colors_ptr, count) }) else {
        return 0;
    };
    let Some(slots) = (unsafe { slice_from_raw(slots_ptr, count) }) else {
        return 0;
    };
    let Some(ambients) = (unsafe { checked_bytes(ambients_ptr, count) }) else {
        return 0;
    };
    let Some(out_order) = (unsafe { slice_from_raw_mut(out_order_ptr, count) }) else {
        return 0;
    };
    let Some(scratch_keys) = (unsafe { slice_from_raw_mut(scratch_keys_ptr, count) }) else {
        return 0;
    };
    let res = lights_order(
        pos_ranges,
        colors,
        slots,
        ambients,
        [fx, fy, fz],
        out_order,
        scratch_keys,
    );
    unsafe { *out_counts = res };
    1
}

/// Step the light volume's baked set over this frame's lights and move the baked ones to the back of `order`.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_light_volume_step(
    count: usize,
    ids_ptr: *const u64,
    pos_ranges_ptr: *const [f32; 4],
    colors_ptr: *const [f32; 3],
    ambients_ptr: *const u8,
    reach: f32,
    enabled: u8,
    order_ptr: *mut i32,
    order_len: usize,
    out: *mut LightVolumeOut,
) -> u8 {
    if !mut_ptr_ok(out) || count > i32::MAX as usize || order_len > count {
        return 0;
    }
    if !ranges_disjoint(order_ptr, order_len, ids_ptr, count)
        || !ranges_disjoint(order_ptr, order_len, pos_ranges_ptr, count)
        || !ranges_disjoint(order_ptr, order_len, colors_ptr, count)
        || !ranges_disjoint(order_ptr, order_len, ambients_ptr, count)
        || !ranges_disjoint(out, 1, order_ptr, order_len)
    {
        return 0;
    }
    let Some(ids) = (unsafe { slice_from_raw(ids_ptr, count) }) else {
        return 0;
    };
    let Some(pos_ranges) = (unsafe { slice_from_raw(pos_ranges_ptr, count) }) else {
        return 0;
    };
    let Some(colors) = (unsafe { slice_from_raw(colors_ptr, count) }) else {
        return 0;
    };
    let Some(ambients) = (unsafe { checked_bytes(ambients_ptr, count) }) else {
        return 0;
    };
    let Some(order) = (unsafe { slice_from_raw_mut(order_ptr, order_len) }) else {
        return 0;
    };
    let lights = LightSnapshot {
        ids,
        pos_ranges,
        colors,
        ambients,
    };
    let res = light_volume_step(lights, reach, enabled != 0, order);
    unsafe { *out = res };
    1
}

// ===========================================================================
// 4. FogVolume, FogVolume.TileMask & SceneFog
// ===========================================================================

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_light_fog_runs(raining: u8, vfog_on: u8) -> u8 {
    u8::from(fog_runs(raining != 0, vfog_on != 0))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_pass_light_fog_tile_mask_set_bit(
    rows_ptr: *mut u32,
    rows_len: usize,
    gx: i32,
    gy: i32,
) -> u8 {
    let Some(rows) = (unsafe { slice_from_raw_mut(rows_ptr, rows_len) }) else {
        return 0;
    };
    u8::from(fog_tile_mask_set_bit(rows, gx, gy))
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_p18_pass_light_fog_tile_mask_build(
    count: usize,
    live_ptr: *const u8,
    is_border_ptr: *const u8,
    gx_ptr: *const i32,
    gy_ptr: *const i32,
    fogged_ptr: *const u8,
    blank_ptr: *const u8,
    rows_ptr: *mut u32,
    rows_len: usize,
    out: *mut FogTileMaskOut,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    if !ranges_disjoint(rows_ptr, rows_len, live_ptr, count)
        || !ranges_disjoint(rows_ptr, rows_len, is_border_ptr, count)
        || !ranges_disjoint(rows_ptr, rows_len, gx_ptr, count)
        || !ranges_disjoint(rows_ptr, rows_len, gy_ptr, count)
        || !ranges_disjoint(rows_ptr, rows_len, fogged_ptr, count)
        || !ranges_disjoint(rows_ptr, rows_len, blank_ptr, count)
        || !ranges_disjoint(out, 1, rows_ptr, rows_len)
    {
        return 0;
    }
    let Some(live) = (unsafe { checked_bytes(live_ptr, count) }) else {
        return 0;
    };
    let Some(is_border) = (unsafe { checked_bytes(is_border_ptr, count) }) else {
        return 0;
    };
    let Some(gx) = (unsafe { slice_from_raw(gx_ptr, count) }) else {
        return 0;
    };
    let Some(gy) = (unsafe { slice_from_raw(gy_ptr, count) }) else {
        return 0;
    };
    let Some(fogged) = (unsafe { checked_bytes(fogged_ptr, count) }) else {
        return 0;
    };
    let Some(blank) = (unsafe { checked_bytes(blank_ptr, count) }) else {
        return 0;
    };
    let Some(rows) = (unsafe { slice_from_raw_mut(rows_ptr, rows_len) }) else {
        return 0;
    };
    unsafe { *out = fog_tile_mask_build(live, is_border, gx, gy, fogged, blank, rows) };
    1
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_p18_pass_light_fog_medium_for(
    on: u8,
    start: f32,
    end: f32,
    far: f32,
    haze: f32,
    eye_to_player: f32,
    intensity: f32,
    out: *mut FogMediumOut,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = fog_medium_for(on != 0, start, end, far, haze, eye_to_player, intensity) };
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_light_fog_far_view(far: f32, vfog_on: u8, on: u8, far_view: f32, eye_to_player: f32) -> f32 {
    fog_far_view(far, vfog_on != 0, on != 0, far_view, eye_to_player)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_light_fog_opaque_distance(
    on: u8,
    start: f32,
    end: f32,
    haze: f32,
    eye_to_player: f32,
    intensity: f32,
) -> f32 {
    fog_opaque_distance(on != 0, start, end, haze, eye_to_player, intensity)
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_p18_pass_light_fog_ambient(
    fog_on: u8,
    fx: f32,
    fy: f32,
    fz: f32,
    have_sky: u8,
    sx: f32,
    sy: f32,
    sz: f32,
    ax: f32,
    ay: f32,
    az: f32,
    sky_mix: f32,
    out: *mut Vec3Out,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe {
        *out = fog_ambient(
            fog_on != 0,
            [fx, fy, fz],
            have_sky != 0,
            [sx, sy, sz],
            [ax, ay, az],
            sky_mix,
        )
    };
    1
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_p18_pass_light_fog_sun_share(
    interior: u8,
    blind: u8,
    have_diffuse: u8,
    dx: f32,
    dy: f32,
    dz: f32,
    sun_scale: f32,
    day: f32,
    strength: f32,
    out: *mut FogSunShareOut,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe {
        *out = fog_sun_share(
            interior != 0,
            blind != 0,
            have_diffuse != 0,
            [dx, dy, dz],
            sun_scale,
            day,
            strength,
        )
    };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_pass_light_fog_jitter(frame: i64, out: *mut Vec3Out) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = fog_jitter(frame) };
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_light_scene_fog_effective_start(
    start: f32,
    end: f32,
    radial: u8,
    has_area_amount: u8,
    fog_amount: f32,
    density: f32,
) -> f32 {
    scene_fog_effective_start(
        start,
        end,
        radial != 0,
        has_area_amount != 0,
        fog_amount,
        density,
    )
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn cxrs_p18_pass_light_scene_fog_opaque_distance(
    vfog_on: u8,
    on: u8,
    start: f32,
    end: f32,
    haze: f32,
    height_k: f32,
    cull_z: f32,
    eye_to_player: f32,
    intensity: f32,
) -> f32 {
    scene_fog_opaque_distance(
        vfog_on != 0,
        on != 0,
        start,
        end,
        haze,
        height_k,
        cull_z,
        eye_to_player,
        intensity,
    )
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn cxrs_p18_pass_light_scene_fog_far_for_fog(
    far: f32,
    origin_player: u8,
    vfog_on: u8,
    on: u8,
    start: f32,
    end: f32,
    haze: f32,
    height_k: f32,
    cull_z: f32,
    eye_to_player: f32,
    intensity: f32,
) -> f32 {
    scene_fog_far_for_fog(
        far,
        origin_player != 0,
        vfog_on != 0,
        on != 0,
        start,
        end,
        haze,
        height_k,
        cull_z,
        eye_to_player,
        intensity,
    )
}

// ===========================================================================
// 5. LutFormat, LutPass & LutPolicy
// ===========================================================================

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_pass_light_lut_sanitize_resref(
    raw_ptr: *const u8,
    raw_len: usize,
    out_ptr: *mut u8,
    out_cap: usize,
) -> usize {
    if !ranges_disjoint(out_ptr, out_cap, raw_ptr, raw_len) {
        return 0;
    }
    let Some(raw) = (unsafe { checked_bytes(raw_ptr, raw_len) }) else {
        return 0;
    };
    let Some(out) = (unsafe { checked_bytes_mut(out_ptr, out_cap) }) else {
        return 0;
    };
    lut_sanitize_resref(raw, out)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_pass_light_lut_is_none(
    raw_ptr: *const u8,
    raw_len: usize,
) -> u8 {
    let Some(raw) = (unsafe { checked_bytes(raw_ptr, raw_len) }) else {
        return 0;
    };
    u8::from(lut_is_none(raw))
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_p18_pass_light_lut_policy_select(
    enabled: u8,
    has_policy_area: u8,
    policy_area_has_resref: u8,
    knob_enforced: u8,
    knob_is_none: u8,
    knob_valid_resref: u8,
    has_table_area: u8,
    table_area_has_resref: u8,
    has_table_wildcard: u8,
    table_wildcard_has_resref: u8,
    out: *mut LutPolicyChoice,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe {
        *out = lut_policy_select(
            enabled != 0,
            has_policy_area != 0,
            policy_area_has_resref != 0,
            knob_enforced != 0,
            knob_is_none != 0,
            knob_valid_resref != 0,
            has_table_area != 0,
            table_area_has_resref != 0,
            has_table_wildcard != 0,
            table_wildcard_has_resref != 0,
        )
    };
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_light_lut_policy_can_insert(exists: u8, count: usize) -> u8 {
    u8::from(lut_policy_can_insert(exists != 0, count))
}

// ===========================================================================
// Miri-Safe FFI, Alignment, Null, Zero-Len & Aliasing Tests
// ===========================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::MisalignedBuf;

    #[test]
    fn null_misaligned_and_aliasing_guards_reject_safely() {
        let mut a = MisalignedBuf::<2048>::zeroed();

        unsafe {
            assert_eq!(
                cxrs_p18_pass_light_caster_validate_indirect_cmd(
                    a.ptr::<CasterDrawCmd>(),
                    100,
                    100,
                    0,
                    1
                ),
                0
            );
            cxrs_p18_pass_light_lm_show_step(core::ptr::null_mut(), 1, 0, 1, 0, 0, 0);
            cxrs_p18_pass_light_lm_show_step(a.mut_ptr::<LmShow>(), 1, 0, 1, 0, 0, 0);
            assert_eq!(a.ptr::<LmShow>().read_unaligned(), LmShow::default());
            assert_eq!(
                cxrs_p18_pass_light_caster_gather_src_uints(10, a.mut_ptr::<usize>()),
                0
            );
            assert_eq!(
                cxrs_p18_pass_light_caster_gather_cmd_bytes(10, a.mut_ptr::<usize>()),
                0
            );

            // ClearRuns: misaligned and aliasing.
            let mut layers = [2i32, 0, 1];
            let mut f = [0i32; 3];
            let mut c = [0i32; 3];
            assert_eq!(
                cxrs_p18_pass_light_caster_clear_runs(
                    a.mut_ptr::<i32>(),
                    3,
                    f.as_mut_ptr(),
                    c.as_mut_ptr(),
                    3
                ),
                -1
            );
            assert_eq!(
                cxrs_p18_pass_light_caster_clear_runs(
                    layers.as_mut_ptr(),
                    3,
                    layers.as_mut_ptr(),
                    c.as_mut_ptr(),
                    3
                ),
                -1
            );

            // LightmapBake & AlloyLights guards.
            assert_eq!(
                cxrs_p18_pass_light_lm_hold_step_verdict(
                    0,
                    0,
                    0,
                    0,
                    1,
                    1,
                    0,
                    0,
                    0,
                    0,
                    core::ptr::null_mut()
                ),
                0
            );
            assert_eq!(
                cxrs_p18_pass_light_lm_dominant_phase(a.ptr::<i64>(), 3),
                0
            );
            assert_eq!(
                cxrs_p18_pass_light_lights_latch_atten(
                    0.5,
                    1.5,
                    1.0,
                    a.mut_ptr::<LightAttenPair>()
                ),
                0
            );
            assert_eq!(
                cxrs_p18_pass_light_lights_try_perspective(
                    1.0,
                    1.0,
                    -1.0,
                    -1.0,
                    -0.2,
                    a.mut_ptr::<LightPerspectiveOut>()
                ),
                0
            );

            // Lights order: misaligned & aliasing.
            let pos = [[1.0f32, 0.0, 0.0, 10.0]];
            let col = [[1.0f32, 1.0, 1.0]];
            let sl = [0i32];
            let amb = [0u8];
            let mut ord = [0i32];
            let mut keys = [0.0f32];
            let mut cnt = LightOrderOut::default();
            assert_eq!(
                cxrs_p18_pass_light_lights_order(
                    1,
                    a.ptr::<[f32; 4]>(),
                    col.as_ptr(),
                    sl.as_ptr(),
                    amb.as_ptr(),
                    0.0,
                    0.0,
                    0.0,
                    ord.as_mut_ptr(),
                    keys.as_mut_ptr(),
                    &mut cnt
                ),
                0
            );
            assert_eq!(
                cxrs_p18_pass_light_lights_order(
                    1,
                    pos.as_ptr(),
                    col.as_ptr(),
                    sl.as_ptr(),
                    amb.as_ptr(),
                    0.0,
                    0.0,
                    0.0,
                    ord.as_mut_ptr(),
                    ord.as_mut_ptr() as *mut f32,
                    &mut cnt
                ),
                0
            );

            // Fog & LUT guards.
            assert_eq!(
                cxrs_p18_pass_light_fog_tile_mask_set_bit(a.mut_ptr::<u32>(), 32, 0, 0),
                0
            );
            assert_eq!(
                cxrs_p18_pass_light_fog_medium_for(
                    1,
                    15.0,
                    60.0,
                    0.0,
                    0.12,
                    -1.0,
                    1.0,
                    a.mut_ptr::<FogMediumOut>()
                ),
                0
            );
            assert_eq!(
                cxrs_p18_pass_light_fog_ambient(
                    1,
                    0.5,
                    0.5,
                    0.5,
                    0,
                    0.0,
                    0.0,
                    0.0,
                    0.0,
                    0.0,
                    0.0,
                    0.0,
                    a.mut_ptr::<Vec3Out>()
                ),
                0
            );
            assert_eq!(
                cxrs_p18_pass_light_fog_sun_share(
                    0,
                    0,
                    1,
                    1.0,
                    1.0,
                    1.0,
                    1.0,
                    1.0,
                    0.5,
                    a.mut_ptr::<FogSunShareOut>()
                ),
                0
            );
            assert_eq!(
                cxrs_p18_pass_light_fog_jitter(1, a.mut_ptr::<Vec3Out>()),
                0
            );
            let mut raw_alias = *b"lut_name";
            assert_eq!(
                cxrs_p18_pass_light_lut_sanitize_resref(
                    raw_alias.as_ptr(),
                    raw_alias.len(),
                    raw_alias.as_mut_ptr(),
                    raw_alias.len()
                ),
                0
            );
            assert_eq!(
                cxrs_p18_pass_light_lut_policy_select(
                    1,
                    0,
                    0,
                    0,
                    0,
                    1,
                    0,
                    0,
                    0,
                    0,
                    core::ptr::null_mut()
                ),
                0
            );
        }
    }

    #[test]
    fn ffi_zero_len_and_round_trip_calls() {
        unsafe {
            // Zero-len slice calls with null pointers succeed cleanly (C# empty ReadOnlySpan).
            let mut cnt = LightOrderOut::default();
            assert_eq!(
                cxrs_p18_pass_light_lights_order(
                    0,
                    core::ptr::null(),
                    core::ptr::null(),
                    core::ptr::null(),
                    core::ptr::null(),
                    0.0,
                    0.0,
                    0.0,
                    core::ptr::null_mut(),
                    core::ptr::null_mut(),
                    &mut cnt
                ),
                1
            );
            assert_eq!((cnt.kept, cnt.cube_count), (0, 0));

            let mut tm = FogTileMaskOut::default();
            let mut rows = [0u32; 32];
            assert_eq!(
                cxrs_p18_pass_light_fog_tile_mask_build(
                    0,
                    core::ptr::null(),
                    core::ptr::null(),
                    core::ptr::null(),
                    core::ptr::null(),
                    core::ptr::null(),
                    core::ptr::null(),
                    rows.as_mut_ptr(),
                    32,
                    &mut tm
                ),
                1
            );
            assert_eq!((tm.any, tm.w, tm.h), (0, 0, 0));

            assert_eq!(
                cxrs_p18_pass_light_caster_local_cube_pages_sized(1, 0, 48, 1024),
                4
            );
            assert_eq!(
                cxrs_p18_pass_light_caster_local_cube_pages_for_heap(9, 0, 48, 1024, 4096),
                10
            );
        }
    }
}
