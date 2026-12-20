//! Phase 18 Slice 4 (`alloy_pass_light`) C ABI exports and Miri alignment/aliasing-guard tests for
//! `cx_core::alloy::pass::lighting` and `cx_host::services::alloy::caster_pass`:
//! - `CasterPass` & `CasterGather` + `CasterPassRustService` (`cxrs_p18_pass_light_caster_*`)
//! - `LightmapBake` (`cxrs_p18_pass_light_lm_*`)
//! - `AlloyLights` (`cxrs_p18_pass_light_lights_*`)
//! - `FogVolume` / `FogVolume.TileMask` / `SceneFog` (`cxrs_p18_pass_light_fog_*`)
//! - `Lut` / `LutFormat` / `LutPass` / `LutPolicy` (`cxrs_p18_pass_light_lut_*`)
//!
//! All multi-field structs are returned via `*mut Out` out-pointers for Win64 ABI compliance.

use core::mem::size_of;

use cx_core::alloy::pass::lighting::{
    CASTER_MAX_CUBES, CasterAdmitOut, CasterCombinedOut, CasterDrawCmd, CasterDynBakeInput,
    CasterStagingStamp, CasterTelemetrySnapshot, FogBankOut, FogCullReachOut, FogMediumOut, FogSunShareOut, FogTileMaskOut, LightAttenPair,
    LightOrderOut, LightPerspectiveOut, LightSnapshot, LightVolumeOut, LmHoldEvalOut,
    LutCubeHeaderOut, LutFadeStatePod, LutFadeStepOut, LutPolicyChoice, Vec3Out,
    caster_admit_classify, caster_batch_key, caster_charge_bake_index, caster_clear_runs,
    caster_combined_mode_transition, caster_cube_bake_far, caster_cube_key_changed,
    caster_degrade_counts, caster_drain_reserve, caster_dyn_cadence_holds, caster_face_bit_set,
    caster_face_culls, caster_faces_of, caster_gather_cmd_bytes, caster_gather_src_uints,
    caster_gather_tri_word, caster_hot_pad, caster_in_fit, caster_local_cube_pages,
    caster_local_cube_pages_for_heap, caster_local_cube_pages_sized, caster_reuse_cube_tail,
    caster_reuse_sun_tail, caster_select_dyn_bakes, caster_should_consume_invalidate,
    caster_stage_of_key, caster_static_cap_holds, caster_static_event_prefix,
    caster_sun_dyn_cadence_holds, caster_sun_motion_continuous, caster_validate_indirect_cmd,
    caster_view_stale, caster_within_sun_texel, fog_ambient, fog_bank_for, fog_cull_reach, fog_far_view, fog_jitter, fog_medium_for, fog_opaque_distance,
    fog_outside_dark, fog_runs, fog_sun_share, fog_tile_mask_build, fog_tile_mask_set_bit,
    fog_wall_span, fog_zoom, lights_bounds_ok, lights_cluster_dispatch_groups,
    lights_cluster_index, lights_day_dim, lights_decode_set_index, lights_decode_slot,
    lights_effective_bin_cap, lights_is_static_word, lights_latch_atten, lights_order,
    lights_overbright_k, lights_pack_slot_word, lights_sphere_alpha, lights_sphere_energy,
    lights_sphere_peak, lights_sss_k, lights_try_perspective, lm_bake_fraction, lm_band_rows,
    lm_baseline_ready, lm_claims_in, lm_copy_per, lm_desired_tier, lm_dominant_phase, lm_drained,
    lm_drift_can_reclose, lm_fnv1a_mix, lm_halve_key, lm_held_wait_continues, lm_hold_can_follow,
    lm_hold_cap_seconds, lm_hold_step_verdict, lm_idle_out, lm_in_window, lm_is_blob_name,
    lm_key_sample_beats, lm_pack_over_budget, lm_quantize, lm_rect_density,
    lm_should_hold_loadscreen, lm_slice_end, lm_tier_radius_scale, lm_union_places,
    lm_validate_area_union, lm_validate_readback_bytes, lut_cube_float_count, lut_cube_texel_count,
    lut_hald_cube_size, lut_is_none, lut_parse_cube, lut_policy_can_insert, lut_policy_select,
    lut_sanitize_resref, lut_step_fade, lut_tga_is_strip, scene_fog_effective_start,
    scene_fog_far_for_fog, scene_fog_is_black_sky, scene_fog_opaque_distance,
};
use cx_host::runtime::frame::FrameHost;
use cx_host::runtime::hooks::HookManager;
use cx_host::services::alloy::caster_pass::{
    CasterPassRustService, caster_pass_add_dyn_telemetry, caster_pass_cascades_fresh,
    caster_pass_charge_bake, caster_pass_claim_or_release_dyn_page, caster_pass_clear_cube_baked,
    caster_pass_combined_transition, caster_pass_commit_frame_stamps, caster_pass_configure_pool,
    caster_pass_cube_last_bake_frame, caster_pass_cubes_fresh, caster_pass_frame_seq,
    caster_pass_free_cube_slot, caster_pass_is_armed, caster_pass_last_split_matches,
    caster_pass_mark_cascade_fresh, caster_pass_mark_cover_fresh, caster_pass_mark_cube_fresh,
    caster_pass_mark_cube_static_baked, caster_pass_mark_vk_flush_failed,
    caster_pass_mark_vk_flushed, caster_pass_prev_cube_matches, caster_pass_prev_sun_matches,
    caster_pass_reset_area, caster_pass_set_frame_seq, caster_pass_snapshot,
    caster_pass_take_period_telemetry, caster_pass_tick_frame,
};

use cx_host::services::alloy::light_volume::light_volume_step;

use crate::host::services::init_rust_service;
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
// 1. CasterPassRustService & CasterPass / CasterGather
// ===========================================================================

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_pass_light_caster_init(
    hooks: *mut HookManager,
    frames: *mut FrameHost,
) -> u8 {
    if !mut_ptr_ok(hooks) || !mut_ptr_ok(frames) {
        return 0;
    }
    let mut svc = CasterPassRustService;
    unsafe { init_rust_service(&mut svc, hooks, frames) }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_light_caster_is_armed() -> u8 {
    u8::from(caster_pass_is_armed())
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_light_caster_configure_pool(dyn_pages_cap: i32) {
    caster_pass_configure_pool(dyn_pages_cap);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_light_caster_tick_frame() -> i32 {
    caster_pass_tick_frame()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_light_caster_frame_seq() -> i32 {
    caster_pass_frame_seq()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_light_caster_set_frame_seq(seq: i32) {
    caster_pass_set_frame_seq(seq);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_light_caster_mark_cascade_fresh() {
    caster_pass_mark_cascade_fresh();
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_light_caster_mark_cube_fresh() {
    caster_pass_mark_cube_fresh();
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_light_caster_mark_cover_fresh() {
    caster_pass_mark_cover_fresh();
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_light_caster_cascades_fresh() -> u8 {
    u8::from(caster_pass_cascades_fresh())
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_light_caster_cubes_fresh() -> u8 {
    u8::from(caster_pass_cubes_fresh())
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_light_caster_charge_bake(
    family: i32,
    invalidate: u8,
    key_changed: u8,
) -> usize {
    caster_pass_charge_bake(family, invalidate != 0, key_changed != 0)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_light_caster_add_dyn_telemetry(
    cube_skipped: i64,
    sun_skipped: i64,
    dyn_faces: i64,
    dyn_pages: i64,
) {
    caster_pass_add_dyn_telemetry(cube_skipped, sun_skipped, dyn_faces, dyn_pages);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_pass_light_caster_snapshot(
    out: *mut CasterTelemetrySnapshot,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = caster_pass_snapshot() };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_pass_light_caster_take_period_telemetry(
    out: *mut CasterTelemetrySnapshot,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = caster_pass_take_period_telemetry() };
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_light_caster_claim_or_release_dyn_page(
    slot: i32,
    split: u8,
    has_dyn: u8,
    off: u8,
) -> i32 {
    caster_pass_claim_or_release_dyn_page(slot, split != 0, has_dyn != 0, off != 0)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_pass_light_caster_combined_transition_slot(
    slot: i32,
    split: u8,
    has_dyn: u8,
    page: i32,
    off: u8,
    out: *mut CasterCombinedOut,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe {
        *out = caster_pass_combined_transition(slot, split != 0, has_dyn != 0, page, off != 0)
    };
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_light_caster_free_cube_slot(slot: i32) {
    caster_pass_free_cube_slot(slot);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_light_caster_reset_area() {
    caster_pass_reset_area();
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_light_caster_view_stale(
    invalidate: u8,
    key_changed: u8,
    had_mover: u8,
    has_mover: u8,
) -> u8 {
    u8::from(caster_view_stale(
        invalidate != 0,
        key_changed != 0,
        had_mover != 0,
        has_mover != 0,
    ))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_light_caster_degrade_counts(
    invalidate: u8,
    key_changed: u8,
    static_event: u8,
) -> u8 {
    u8::from(caster_degrade_counts(
        invalidate != 0,
        key_changed != 0,
        static_event != 0,
    ))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_light_caster_charge_bake_index(
    family: i32,
    invalidate: u8,
    key_changed: u8,
) -> usize {
    caster_charge_bake_index(family, invalidate != 0, key_changed != 0)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_light_caster_should_consume_invalidate(
    flushed: u8,
    sun_ran: u8,
    sun_scanned: u8,
    cube_ran: u8,
    cube_scanned: u8,
    cover_ran: u8,
    sky_ran: u8,
) -> u8 {
    u8::from(caster_should_consume_invalidate(
        flushed != 0,
        sun_ran != 0,
        sun_scanned != 0,
        cube_ran != 0,
        cube_scanned != 0,
        cover_ran != 0,
        sky_ran != 0,
    ))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_light_caster_dyn_cadence_holds(
    rank: i32,
    dyn_full: i32,
    frame_seq: i32,
    slot: i32,
) -> u8 {
    u8::from(caster_dyn_cadence_holds(rank, dyn_full, frame_seq, slot))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_light_caster_sun_dyn_cadence_holds(
    cascade: i32,
    sun_full: i32,
    frame_seq: i32,
    same_fit: u8,
    grass: u8,
    no_event: u8,
) -> u8 {
    u8::from(caster_sun_dyn_cadence_holds(
        cascade,
        sun_full,
        frame_seq,
        same_fit != 0,
        grass != 0,
        no_event != 0,
    ))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_light_caster_static_cap_holds(
    static_cap: i32,
    static_baked: i32,
    baked: u8,
    slot_changed: u8,
    invalidate: u8,
    held_run: u8,
) -> u8 {
    u8::from(caster_static_cap_holds(
        static_cap,
        static_baked,
        baked != 0,
        slot_changed != 0,
        invalidate != 0,
        held_run,
    ))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_pass_light_caster_combined_transition(
    split: u8,
    has_dyn: u8,
    page: i32,
    off: u8,
    prev_combined: u8,
    out: *mut CasterCombinedOut,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe {
        *out = caster_combined_mode_transition(
            split != 0,
            has_dyn != 0,
            page,
            off != 0,
            prev_combined != 0,
        )
    };
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_light_caster_drain_reserve(
    fade_frames: i32,
    fade_slots: i32,
    cube_lights: i32,
) -> i32 {
    caster_drain_reserve(fade_frames, fade_slots, cube_lights)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_light_caster_local_cube_pages(
    used: i32,
    held: i32,
    limit: i32,
) -> i32 {
    let lim = limit.clamp(0, CASTER_MAX_CUBES as i32);
    let u = used.clamp(0, lim);
    let h = held.clamp(0, lim);
    caster_local_cube_pages(u, h, lim)
}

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
pub unsafe extern "C" fn cxrs_p18_pass_light_caster_static_event_prefix(
    events_ptr: *mut i32,
    events_len: usize,
    count: usize,
    first_fresh: usize,
    dyn_ptr: *const u8,
    dyn_len: usize,
) -> i32 {
    if count > events_len || first_fresh > count || count > i32::MAX as usize {
        return -1;
    }
    if count == first_fresh {
        return count as i32;
    }
    if !ranges_disjoint(events_ptr, events_len, dyn_ptr, dyn_len) {
        return -1;
    }
    let Some(events) = (unsafe { slice_from_raw_mut(events_ptr, events_len) }) else {
        return -1;
    };
    let Some(dynamic_set) = (unsafe { checked_bytes(dyn_ptr, dyn_len) }) else {
        return -1;
    };
    let mut i = 0usize;
    while i < count {
        let idx = events[i];
        if idx < 0 || (idx as usize) >= dyn_len {
            return -1;
        }
        i += 1;
    }
    caster_static_event_prefix(events, count, first_fresh, dynamic_set) as i32
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_light_caster_reuse_sun_tail(
    clean: u8,
    combined: u8,
    key_changed: u8,
    had_mover: u8,
    has_mover: u8,
) -> u8 {
    u8::from(caster_reuse_sun_tail(
        clean != 0,
        combined != 0,
        key_changed != 0,
        had_mover != 0,
        has_mover != 0,
    ))
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn cxrs_p18_pass_light_caster_reuse_cube_tail(
    clean: u8,
    combined: u8,
    key_changed: u8,
    had_mover: u8,
    has_mover: u8,
    held_or_inactive: u8,
    identical_key: u8,
    slot_last_bake_frame: i32,
    frame_seq: i32,
) -> u8 {
    u8::from(caster_reuse_cube_tail(
        clean != 0,
        combined != 0,
        key_changed != 0,
        had_mover != 0,
        has_mover != 0,
        held_or_inactive != 0,
        identical_key != 0,
        slot_last_bake_frame,
        frame_seq,
    ))
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn cxrs_p18_pass_light_caster_sun_motion_continuous(
    invalidate: u8,
    baked: u8,
    fit_valid: u8,
    shifted: u8,
    prev_frame: i32,
    frame_seq: i32,
    prev_size: i32,
    size: i32,
    prev_up_x: u8,
    up_x: u8,
    same_radius: u8,
) -> u8 {
    u8::from(caster_sun_motion_continuous(
        invalidate != 0,
        baked != 0,
        fit_valid != 0,
        shifted != 0,
        prev_frame,
        frame_seq,
        prev_size,
        size,
        prev_up_x != 0,
        up_x != 0,
        same_radius != 0,
    ))
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn cxrs_p18_pass_light_caster_within_sun_texel(
    prev_x: f32,
    prev_y: f32,
    prev_z: f32,
    live_x: f32,
    live_y: f32,
    live_z: f32,
    radius: f32,
    margin: f32,
    size: i32,
) -> u8 {
    u8::from(caster_within_sun_texel(
        prev_x, prev_y, prev_z, live_x, live_y, live_z, radius, margin, size,
    ))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_light_caster_mark_vk_flushed(frame_seq: i32) {
    caster_pass_mark_vk_flushed(frame_seq);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_light_caster_mark_vk_flush_failed() {
    caster_pass_mark_vk_flush_failed();
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_light_caster_mark_cube_static_baked(slot: i32, frame_seq: i32) {
    caster_pass_mark_cube_static_baked(slot, frame_seq);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_light_caster_clear_cube_baked() {
    caster_pass_clear_cube_baked();
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_light_caster_cube_last_bake_frame(slot: i32) -> i32 {
    caster_pass_cube_last_bake_frame(slot)
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_p18_pass_light_caster_commit_frame_stamps(
    flushed: u8,
    refreshed: u8,
    sun_ok: u8,
    cube_ok: u8,
    has_static_events: u8,
    stable_source: u8,
    cur: *const CasterStagingStamp,
) -> u8 {
    if !const_ptr_ok(cur) {
        return 0;
    }
    let stamp = unsafe { *cur };
    caster_pass_commit_frame_stamps(
        flushed != 0,
        refreshed != 0,
        sun_ok != 0,
        cube_ok != 0,
        has_static_events != 0,
        stable_source != 0,
        stamp,
    );
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_pass_light_caster_prev_sun_matches(
    cur: *const CasterStagingStamp,
) -> u8 {
    if !const_ptr_ok(cur) {
        return 0;
    }
    u8::from(caster_pass_prev_sun_matches(unsafe { &*cur }))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_pass_light_caster_prev_cube_matches(
    cur: *const CasterStagingStamp,
) -> u8 {
    if !const_ptr_ok(cur) {
        return 0;
    }
    u8::from(caster_pass_prev_cube_matches(unsafe { &*cur }))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_pass_light_caster_last_split_matches(
    cur: *const CasterStagingStamp,
) -> u8 {
    if !const_ptr_ok(cur) {
        return 0;
    }
    u8::from(caster_pass_last_split_matches(unsafe { &*cur }))
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_p18_pass_light_caster_select_dyn_bakes(
    cands_ptr: *const CasterDynBakeInput,
    cands_len: usize,
    held_ptr: *const u8,
    held_len: usize,
    dyn_full: i32,
    frame_seq: i32,
    bake_cap: i32,
    near_ranks: i32,
    hold_max: i32,
    actions_ptr: *mut u8,
    actions_len: usize,
) -> i32 {
    if cands_len > CASTER_MAX_CUBES || actions_len < cands_len {
        return -1;
    }
    if !ranges_disjoint(actions_ptr, actions_len, cands_ptr, cands_len)
        || !ranges_disjoint(actions_ptr, actions_len, held_ptr, held_len)
    {
        return -1;
    }
    let Some(cands) = (unsafe { slice_from_raw(cands_ptr, cands_len) }) else {
        return -1;
    };
    let Some(held) = (unsafe { checked_bytes(held_ptr, held_len) }) else {
        return -1;
    };
    let Some(actions) = (unsafe { checked_bytes_mut(actions_ptr, actions_len) }) else {
        return -1;
    };
    caster_select_dyn_bakes(
        cands, held, dyn_full, frame_seq, bake_cap, near_ranks, hold_max, actions,
    )
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_p18_pass_light_caster_admit_classify(
    is_dangly_slot: u8,
    skinned_in: u8,
    appeared: u8,
    rec_moved: u8,
    dangly: u8,
    creature: u8,
    frame_seq: i32,
    dyn_hold: i32,
    prev_dyn_stamp: i32,
    prev_move_hits: u8,
    out: *mut CasterAdmitOut,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe {
        *out = caster_admit_classify(
            is_dangly_slot != 0,
            skinned_in != 0,
            appeared != 0,
            rec_moved != 0,
            dangly != 0,
            creature != 0,
            frame_seq,
            dyn_hold,
            prev_dyn_stamp,
            prev_move_hits,
        )
    };
    1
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
pub extern "C" fn cxrs_p18_pass_light_caster_batch_key(
    stage: i32,
    cut: i32,
    vao: i32,
    prim: i32,
    payload: i32,
) -> i64 {
    caster_batch_key(stage, cut, vao, prim, payload)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_light_caster_stage_of_key(key: i64) -> i32 {
    if key < 0 {
        return -1;
    }
    caster_stage_of_key(key)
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

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn cxrs_p18_pass_light_caster_in_fit(
    dx: f32,
    dy: f32,
    dz: f32,
    r: f32,
    dir_x: f32,
    dir_y: f32,
    dir_z: f32,
    reach: f32,
    along: f32,
) -> u8 {
    u8::from(caster_in_fit(
        dx,
        dy,
        dz,
        r,
        [dir_x, dir_y, dir_z],
        reach,
        along,
    ))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_light_caster_face_culls(d_sq: f32, t: f32, r: f32) -> u8 {
    u8::from(caster_face_culls(d_sq, t, r))
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn cxrs_p18_pass_light_caster_faces_of(
    px: f32,
    py: f32,
    pz: f32,
    far: f32,
    cx: f32,
    cy: f32,
    cz: f32,
    r: f32,
) -> i32 {
    caster_faces_of([px, py, pz], far, cx, cy, cz, r)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_light_caster_face_bit_set(mask: i32, face: i32) -> u8 {
    u8::from(caster_face_bit_set(mask, face))
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn cxrs_p18_pass_light_caster_cube_key_changed(
    baked: u8,
    key_id: usize,
    kpx: f32,
    kpy: f32,
    kpz: f32,
    key_far: f32,
    id: usize,
    px: f32,
    py: f32,
    pz: f32,
    far: f32,
) -> u8 {
    u8::from(caster_cube_key_changed(
        baked != 0,
        key_id,
        [kpx, kpy, kpz],
        key_far,
        id,
        [px, py, pz],
        far,
    ))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_light_caster_cube_bake_far(
    baked: u8,
    key_id: usize,
    key_far: f32,
    id: usize,
    far: f32,
) -> f32 {
    caster_cube_bake_far(baked != 0, key_id, key_far, id, far)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_light_caster_hot_pad(d: f32, cube_dyn_size: i32) -> f32 {
    caster_hot_pad(d, cube_dyn_size)
}

// ===========================================================================
// 2. LightmapBake
// ===========================================================================

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_light_lm_hold_can_follow(
    loaded_hooked: u8,
    loadscreen_hooked: u8,
    enabled: u8,
    hold_seconds: i32,
) -> u8 {
    u8::from(lm_hold_can_follow(
        loaded_hooked != 0,
        loadscreen_hooked != 0,
        enabled != 0,
        hold_seconds,
    ))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_light_lm_should_hold_loadscreen(
    held: u8,
    waiting_for_player: i32,
) -> u8 {
    u8::from(lm_should_hold_loadscreen(held != 0, waiting_for_player))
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
        )
    };
    1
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
pub extern "C" fn cxrs_p18_pass_light_lights_is_static_word(w: i32) -> u8 {
    u8::from(lights_is_static_word(w))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_light_lights_decode_slot(w: i32) -> i32 {
    lights_decode_slot(w)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_light_lights_decode_set_index(w: i32) -> i32 {
    lights_decode_set_index(w)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_light_lights_cluster_index(x: i32, y: i32, z: i32) -> i32 {
    lights_cluster_index(x, y, z)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_light_lights_bounds_ok(vp_w: i32, vp_h: i32) -> u8 {
    u8::from(lights_bounds_ok(vp_w, vp_h))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_light_lights_cluster_dispatch_groups(cluster_count: i32) -> i32 {
    if cluster_count > 13_824 {
        return 0;
    }
    lights_cluster_dispatch_groups(cluster_count)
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
pub extern "C" fn cxrs_p18_pass_light_lights_overbright_k(maxc: f32, overbright_scale: f32) -> f32 {
    lights_overbright_k(maxc, overbright_scale)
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
pub unsafe extern "C" fn cxrs_p18_pass_light_fog_outside_dark(
    count: usize,
    live_ptr: *const u8,
    is_border_ptr: *const u8,
    gx_ptr: *const i32,
    gy_ptr: *const i32,
    blank_ptr: *const u8,
    interior: u8,
    out: *mut FogTileMaskOut,
) -> u8 {
    if !mut_ptr_ok(out) {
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
    let Some(blank) = (unsafe { checked_bytes(blank_ptr, count) }) else {
        return 0;
    };
    unsafe { *out = fog_outside_dark(live, is_border, gx, gy, blank, interior != 0) };
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_light_fog_zoom(eye_to_player: f32) -> f32 {
    fog_zoom(eye_to_player)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_light_fog_wall_span(s: f32, e: f32) -> f32 {
    fog_wall_span(s, e)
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
pub unsafe extern "C" fn cxrs_p18_pass_light_fog_bank_for(top: f32, on: u8, end: f32, out: *mut FogBankOut) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = fog_bank_for(top, on != 0, end) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_pass_light_fog_cull_reach(
    on: u8,
    start: f32,
    end: f32,
    haze: f32,
    eye_to_player: f32,
    intensity: f32,
    out: *mut FogCullReachOut,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = fog_cull_reach(on != 0, start, end, haze, eye_to_player, intensity) };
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
pub extern "C" fn cxrs_p18_pass_light_scene_fog_is_black_sky(x: f32, y: f32, z: f32) -> u8 {
    u8::from(scene_fog_is_black_sky([x, y, z]))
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
pub extern "C" fn cxrs_p18_pass_light_lut_cube_texel_count(size: i32) -> i32 {
    lut_cube_texel_count(size)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_light_lut_cube_float_count(size: i32) -> i32 {
    lut_cube_float_count(size)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_light_lut_hald_cube_size(w: i32, h: i32) -> i32 {
    lut_hald_cube_size(w, h)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p18_pass_light_lut_tga_is_strip(w: i32, h: i32) -> u8 {
    u8::from(lut_tga_is_strip(w, h))
}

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

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_pass_light_lut_parse_cube(
    raw_ptr: *const u8,
    raw_len: usize,
    out_rgb_ptr: *mut f32,
    out_rgb_len: usize,
    out_hdr: *mut LutCubeHeaderOut,
) -> u8 {
    if !mut_ptr_ok(out_hdr) {
        return 0;
    }
    let Some(raw) = (unsafe { checked_bytes(raw_ptr, raw_len) }) else {
        return 0;
    };
    if out_rgb_len == 0 || out_rgb_ptr.is_null() {
        if out_rgb_len > 0 {
            return 0;
        }
        unsafe { *out_hdr = lut_parse_cube(raw, None) };
        return 1;
    }
    if !ranges_disjoint(out_rgb_ptr, out_rgb_len, raw_ptr, raw_len)
        || !ranges_disjoint(out_hdr, 1, out_rgb_ptr, out_rgb_len)
    {
        return 0;
    }
    let Some(out_rgb) = (unsafe { slice_from_raw_mut(out_rgb_ptr, out_rgb_len) }) else {
        return 0;
    };
    unsafe { *out_hdr = lut_parse_cube(raw, Some(out_rgb)) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p18_pass_light_lut_step_fade(
    state: *mut LutFadeStatePod,
    want_id: u64,
    want_strength: f32,
    fade_sec: f32,
    now_sec: f64,
    out: *mut LutFadeStepOut,
) -> u8 {
    if !mut_ptr_ok(state) || !mut_ptr_ok(out) || !ranges_disjoint(state, 1, out, 1) {
        return 0;
    }
    let step = lut_step_fade(
        unsafe { &mut *state },
        want_id,
        want_strength,
        fade_sec,
        now_sec,
    );
    unsafe { *out = step };
    1
}

// ===========================================================================
// Miri-Safe FFI, Alignment, Null, Zero-Len & Aliasing Tests
// ===========================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::MisalignedBuf;
    use cx_core::alloy::pass::lighting::{CASTER_ALL_FACES, DYN_ACT_BAKE, LUT_ERR_OK};

    #[test]
    fn null_misaligned_and_aliasing_guards_reject_safely() {
        let mut a = MisalignedBuf::<2048>::zeroed();
        let mut b = MisalignedBuf::<2048>::zeroed();

        unsafe {
            assert_eq!(
                cxrs_p18_pass_light_caster_init(core::ptr::null_mut(), core::ptr::null_mut()),
                0
            );
            assert_eq!(
                cxrs_p18_pass_light_caster_init(
                    a.mut_ptr::<HookManager>(),
                    b.mut_ptr::<FrameHost>()
                ),
                0
            );
            assert_eq!(
                cxrs_p18_pass_light_caster_snapshot(a.mut_ptr::<CasterTelemetrySnapshot>()),
                0
            );
            assert_eq!(
                cxrs_p18_pass_light_caster_take_period_telemetry(core::ptr::null_mut()),
                0
            );
            assert_eq!(
                cxrs_p18_pass_light_caster_combined_transition(
                    1,
                    1,
                    -1,
                    0,
                    0,
                    core::ptr::null_mut()
                ),
                0
            );
            assert_eq!(
                cxrs_p18_pass_light_caster_admit_classify(
                    0,
                    0,
                    0,
                    0,
                    0,
                    0,
                    1,
                    4,
                    0,
                    0,
                    a.mut_ptr::<CasterAdmitOut>()
                ),
                0
            );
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
            assert_eq!(
                cxrs_p18_pass_light_caster_gather_src_uints(10, a.mut_ptr::<usize>()),
                0
            );
            assert_eq!(
                cxrs_p18_pass_light_caster_gather_cmd_bytes(10, a.mut_ptr::<usize>()),
                0
            );

            // SelectDynBakes: misaligned cands, short actions, aliasing.
            let cands = [CasterDynBakeInput::default(); 2];
            let held = [0u8; 4];
            let mut acts = [0u8; 2];
            assert_eq!(
                cxrs_p18_pass_light_caster_select_dyn_bakes(
                    a.ptr::<CasterDynBakeInput>(),
                    2,
                    held.as_ptr(),
                    4,
                    4,
                    0,
                    8,
                    4,
                    4,
                    acts.as_mut_ptr(),
                    2
                ),
                -1
            );
            assert_eq!(
                cxrs_p18_pass_light_caster_select_dyn_bakes(
                    cands.as_ptr(),
                    2,
                    held.as_ptr(),
                    4,
                    4,
                    0,
                    8,
                    4,
                    4,
                    acts.as_mut_ptr(),
                    1
                ),
                -1
            );
            let mut alias_held = [0u8; 4];
            assert_eq!(
                cxrs_p18_pass_light_caster_select_dyn_bakes(
                    cands.as_ptr(),
                    2,
                    alias_held.as_ptr(),
                    4,
                    4,
                    0,
                    8,
                    4,
                    4,
                    alias_held.as_mut_ptr(),
                    4
                ),
                -1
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
            assert_eq!(
                cxrs_p18_pass_light_lut_parse_cube(
                    b"LUT_3D_SIZE 2\n".as_ptr(),
                    14,
                    a.mut_ptr::<f32>(),
                    24,
                    b.mut_ptr::<LutCubeHeaderOut>()
                ),
                0
            );
            assert_eq!(
                cxrs_p18_pass_light_lut_step_fade(
                    a.mut_ptr::<LutFadeStatePod>(),
                    1,
                    1.0,
                    0.5,
                    1.0,
                    b.mut_ptr::<LutFadeStepOut>()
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

            // SelectDynBakes round-trip.
            let cands = [CasterDynBakeInput {
                rank: 0,
                slot: 0,
                page: 0,
                bake_mask: CASTER_ALL_FACES,
                forced: 0,
                valid: 1,
                _pad0: 0,
                _pad1: 0,
            }];
            let held = [0u8; 4];
            let mut acts = [0u8; 1];
            assert_eq!(
                cxrs_p18_pass_light_caster_select_dyn_bakes(
                    cands.as_ptr(),
                    1,
                    held.as_ptr(),
                    4,
                    4,
                    0,
                    8,
                    4,
                    4,
                    acts.as_mut_ptr(),
                    1
                ),
                1
            );
            assert_eq!(acts[0], DYN_ACT_BAKE);

            // .cube parse round-trip.
            let src = b"LUT_3D_SIZE 2\n0 0 0\n1 0 0\n0 1 0\n1 1 0\n0 0 1\n1 0 1\n0 1 1\n1 1 1\n";
            let mut rgb = [0.0f32; 24];
            let mut hdr = LutCubeHeaderOut::default();
            assert_eq!(
                cxrs_p18_pass_light_lut_parse_cube(
                    src.as_ptr(),
                    src.len(),
                    rgb.as_mut_ptr(),
                    rgb.len(),
                    &mut hdr
                ),
                1
            );
            assert_eq!(hdr.err, LUT_ERR_OK);
            assert_eq!((hdr.size, hdr.entry_count), (2, 8));

            // Crossfade step round-trip.
            let mut st = LutFadeStatePod::default();
            let mut step = LutFadeStepOut::default();
            assert_eq!(
                cxrs_p18_pass_light_lut_step_fade(&mut st, 42, 0.75, 0.5, 1.0, &mut step),
                1
            );
            assert_eq!(step.cur_id, 42);
            assert!((step.cur_w - 0.75).abs() < 1e-5);

            // StaticEventPrefix FFI bounds/aliasing + round-trip.
            let mut ev = [0i32, 1, 2, 1, 3];
            let dyn_set = [1u8, 1, 0, 0];
            assert_eq!(
                cxrs_p18_pass_light_caster_static_event_prefix(
                    ev.as_mut_ptr(),
                    ev.len(),
                    ev.len(),
                    1,
                    dyn_set.as_ptr(),
                    dyn_set.len()
                ),
                3
            );
            assert_eq!(ev[0], 0);
            assert_eq!(ev[3], 1);
            assert_eq!(ev[4], 1);
            // Out-of-range element index rejected safely.
            let mut bad_ev = [99i32];
            assert_eq!(
                cxrs_p18_pass_light_caster_static_event_prefix(
                    bad_ev.as_mut_ptr(),
                    1,
                    1,
                    0,
                    dyn_set.as_ptr(),
                    dyn_set.len()
                ),
                -1
            );
            // Null staging stamp rejected safely.
            assert_eq!(
                cxrs_p18_pass_light_caster_commit_frame_stamps(1, 1, 1, 1, 1, 1, core::ptr::null()),
                0
            );
            assert_eq!(
                cxrs_p18_pass_light_caster_prev_sun_matches(core::ptr::null()),
                0
            );
            assert_eq!(
                cxrs_p18_pass_light_caster_local_cube_pages_sized(1, 0, 48, 1024),
                4
            );
            assert_eq!(
                cxrs_p18_pass_light_caster_local_cube_pages_for_heap(9, 0, 48, 1024, 4096),
                10
            );
            assert_eq!(
                cxrs_p18_pass_light_caster_within_sun_texel(
                    0.0, 0.0, -1.0, 1e-5, 0.0, -1.0, 20.0, 60.0, 2048
                ),
                1
            );
        }
    }
}
