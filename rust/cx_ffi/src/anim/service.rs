//! Phase 13 Slice 4 FFI exports for `SceneRay`, `PoseMath`, `KeyCurves`, `RigMap`,
//! `CrossfadeService`, `Diagonal`, `Footfall`, and `UpperBody`.

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;

use cx_core::anim::curves::{crossfade_ease, eval_position, eval_turn, slope_vec3, spin_vec3};
use cx_core::anim::upper::{
    BONE_COUNT, ascii_lower, clamp_hit_vec2, diagonal_ease, diagonal_lag, diagonal_played,
    diagonal_step_time, diagonal_straight, diagonal_target, diagonal_walked, footfall_due,
    is_denied_name, is_locomotion, rig_key_bytes, upper_is_attack, upper_launch,
    upper_lean_target, upper_look_excess, upper_magnitude, upper_rotations, upper_turn_quat,
};
use cx_core::anim::gait_clip::{
    GaitClipData, SAMPLE_LEN, analyse as gait_clip_analyse, has_footsteps_packed,
    synthetic_clip, synthetic_foot,
};
use cx_core::anim::legs::{
    FloorSample, FootFloor, FootPlacementFeet, Footing, HoldLimits, LegCounters, LegFrame,
    LegLayoutInfo, LegPose, LegState, diagonal_step, follow_advance, follow_in_world,
    follow_steady, follow_trail, foot_ease, foot_floor_combine, foot_floor_disagree,
    foot_swing_target, foot_tilt, foot_weight, gait_accel, leg_layout_info, legs_aim, legs_axes,
    legs_gap, legs_hold, legs_lift, legs_need, legs_pelvis, legs_place, legs_placing, legs_spread,
    legs_step, legs_stretch, legs_stride, legs_targets, legs_tilting, legs_turn, mass_advance,
    mass_chest, mass_load, mass_settle, mass_step, pose_motion, settle_arc, settle_fade,
    settle_feet, settle_stop, settle_wants, skating_is_shuffle, skating_speed, stride_begun,
    stride_locked_time, stride_matched, stride_pace, stride_played, stride_rate_share,
    stride_ratio, stride_rebase, stride_seconds_to, stride_start, stride_start_back,
    stride_warp_ankle, stride_warp_step, transition_movement, transition_step_bone,
    transition_step_params, weight_cue,
};
use cx_core::anim::pose_math::{
    arc_quat, quat_exp, quat_log, quat_wxyz_to_xyzw, quat_xyzw_to_wxyz, smooth_cd, soften_reach,
    tip_quat, two_bone_ik, wobble_cd,
};
use cx_host::engine::abi::Vec3;
use cx_host::runtime::frame::FrameHost;
use cx_host::runtime::hooks::HookManager;
use cx_host::services::anim::bridge as anim_bridge;
use cx_host::services::anim::bridge::{GobOfCb, SwapsQueryCb, UpperHitKickCb, WeatherFootstepCb};
use cx_host::services::anim::crossfade;
use cx_host::services::anim::pose::{self, PoseDbVtable};
use cx_host::services::anim::rig_map::{self, DbModelChainCb, DbModelKeyCb, RowMap};
use cx_host::services::camera::scene_ray::{self, DbCastCb, DbIsTileCb, DbWorldSceneCb};

use crate::host::services::with_ffi_host_ctx;

#[inline]
unsafe fn opt_fn<T: Copy>(addr: usize) -> Option<T> {
    if addr == 0 || core::mem::size_of::<T>() != core::mem::size_of::<usize>() {
        None
    } else {
        let p = core::ptr::with_exposed_provenance::<()>(addr);
        Some(unsafe { core::mem::transmute_copy::<*const (), T>(&p) })
    }
}

#[inline]
unsafe fn read3(p: *const f32) -> [f32; 3] {
    unsafe { [*p, *p.add(1), *p.add(2)] }
}

#[inline]
unsafe fn write3(p: *mut f32, v: [f32; 3]) {
    unsafe {
        *p = v[0];
        *p.add(1) = v[1];
        *p.add(2) = v[2];
    }
}

#[inline]
unsafe fn read4(p: *const f32) -> [f32; 4] {
    unsafe { [*p, *p.add(1), *p.add(2), *p.add(3)] }
}

#[inline]
unsafe fn write4(p: *mut f32, v: [f32; 4]) {
    unsafe {
        *p = v[0];
        *p.add(1) = v[1];
        *p.add(2) = v[2];
        *p.add(3) = v[3];
    }
}

#[inline]
unsafe fn cstr_bytes<'a>(ptr: *const u8, max: usize) -> &'a [u8] {
    if ptr.is_null() {
        return &[];
    }
    let mut n = 0usize;
    while n < max && unsafe { *ptr.add(n) } != 0 {
        n += 1;
    }
    unsafe { core::slice::from_raw_parts(ptr, n) }
}

// ---- PoseMath ----

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_anim_smooth_cd(
    x: *mut f32,
    v: *mut f32,
    target: f32,
    dt: f32,
    time: f32,
) {
    if x.is_null() || v.is_null() {
        return;
    }
    let (nx, nv) = unsafe { smooth_cd(*x, *v, target, dt, time) };
    unsafe {
        *x = nx;
        *v = nv;
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_anim_wobble(
    x: *mut f32,
    v: *mut f32,
    omega: f32,
    zeta: f32,
    dt: f32,
) {
    if x.is_null() || v.is_null() {
        return;
    }
    let (nx, nv) = unsafe { wobble_cd(*x, *v, omega, zeta, dt) };
    unsafe {
        *x = nx;
        *v = nv;
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_anim_soften(c: f32, animated: f32, reach: f32) -> f32 {
    soften_reach(c, animated, reach)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_anim_arc(u3: *const f32, v3: *const f32, out4: *mut f32) {
    if u3.is_null() || v3.is_null() || out4.is_null() {
        return;
    }
    unsafe { write4(out4, arc_quat(read3(u3), read3(v3))) };
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_anim_tip(
    right3: *const f32,
    fwd3: *const f32,
    r: f32,
    f: f32,
    out4: *mut f32,
) {
    if right3.is_null() || fwd3.is_null() || out4.is_null() {
        return;
    }
    unsafe { write4(out4, tip_quat(read3(right3), read3(fwd3), r, f)) };
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_anim_log(q4: *const f32, out3: *mut f32) {
    if q4.is_null() || out3.is_null() {
        return;
    }
    unsafe { write3(out3, quat_log(read4(q4))) };
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_anim_exp(r3: *const f32, out4: *mut f32) {
    if r3.is_null() || out4.is_null() {
        return;
    }
    unsafe { write4(out4, quat_exp(read3(r3))) };
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_anim_two_bone(
    h3: *const f32,
    k3: *const f32,
    a3: *const f32,
    t3: *const f32,
    fwd3: *const f32,
    out_r1_4: *mut f32,
    out_r2_4: *mut f32,
) -> u8 {
    if h3.is_null()
        || k3.is_null()
        || a3.is_null()
        || t3.is_null()
        || fwd3.is_null()
        || out_r1_4.is_null()
        || out_r2_4.is_null()
    {
        return 0;
    }
    if let Some((r1, r2)) = unsafe {
        two_bone_ik(read3(h3), read3(k3), read3(a3), read3(t3), read3(fwd3))
    } {
        unsafe {
            write4(out_r1_4, r1);
            write4(out_r2_4, r2);
        }
        1
    } else {
        0
    }
}

// ---- Crossfade & KeyCurves ----

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_anim_crossfade_init(
    hooks: *mut HookManager,
    frames: *mut FrameHost,
) -> u8 {
    let mut ok = false;
    unsafe {
        with_ffi_host_ctx(hooks, frames, |ctx| {
            ok = crossfade::init_crossfade(ctx);
        });
    }
    u8::from(ok)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_anim_crossfade_ease(w: f32) -> f32 {
    crossfade_ease(w)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_anim_crossfade_weight(w: f32) -> f32 {
    crossfade::weight(w)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_anim_key_curves_init(
    hooks: *mut HookManager,
    frames: *mut FrameHost,
) -> u8 {
    let mut ok = false;
    unsafe {
        with_ffi_host_ctx(hooks, frames, |ctx| {
            ok = crossfade::init_key_curves(ctx);
        });
    }
    u8::from(ok)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_anim_key_position(
    times: *const f32,
    times_len: i32,
    values: *const f32,
    values_len: i32,
    n: i32,
    t: f32,
    out3: *mut f32,
) -> u8 {
    if times.is_null() || values.is_null() || out3.is_null() || times_len <= 0 || values_len <= 0 || n <= 0 {
        return 0;
    }
    let ts = unsafe { core::slice::from_raw_parts(times, times_len as usize) };
    let vs = unsafe { core::slice::from_raw_parts(values, values_len as usize) };
    if let Some(p) = eval_position(ts, vs, n as usize, t) {
        unsafe { write3(out3, p) };
        1
    } else {
        0
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_anim_key_turn(
    times: *const f32,
    times_len: i32,
    values: *const f32,
    values_len: i32,
    n: i32,
    t: f32,
    out4: *mut f32,
) -> u8 {
    if times.is_null() || values.is_null() || out4.is_null() || times_len <= 0 || values_len <= 0 || n <= 0 {
        return 0;
    }
    let ts = unsafe { core::slice::from_raw_parts(times, times_len as usize) };
    let vs = unsafe { core::slice::from_raw_parts(values, values_len as usize) };
    if let Some(q) = eval_turn(ts, vs, n as usize, t) {
        unsafe { write4(out4, q) };
        1
    } else {
        0
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_anim_key_slope(
    d0_3: *const f32,
    h0: f32,
    d1_3: *const f32,
    h1: f32,
    out3: *mut f32,
) {
    if d0_3.is_null() || d1_3.is_null() || out3.is_null() {
        return;
    }
    unsafe { write3(out3, slope_vec3(read3(d0_3), h0, read3(d1_3), h1)) };
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_anim_key_spin(
    back3: *const f32,
    hb: f32,
    on3: *const f32,
    ho: f32,
    out3: *mut f32,
) {
    if back3.is_null() || on3.is_null() || out3.is_null() {
        return;
    }
    unsafe { write3(out3, spin_vec3(read3(back3), hb, read3(on3), ho)) };
}

// ---- SceneRay ----

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_anim_scene_ray_init(alloy_on: u8) {
    scene_ray::init(alloy_on != 0);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_anim_scene_ray_set_db(
    db_on: u8,
    world_cb: usize,
    cast_cb: usize,
    is_tile_cb: usize,
) {
    unsafe {
        scene_ray::set_db_callbacks(
            db_on != 0,
            opt_fn::<DbWorldSceneCb>(world_cb),
            opt_fn::<DbCastCb>(cast_cb),
            opt_fn::<DbIsTileCb>(is_tile_cb),
        );
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_anim_scene_ray_armed() -> u8 {
    u8::from(scene_ray::armed())
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_anim_scene_ray_world_scene() -> isize {
    scene_ray::world_scene()
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_anim_scene_ray_cast(
    scene: isize,
    from3: *const f32,
    to3: *const f32,
    ignore: isize,
    statics: u8,
    out_hit3: *mut f32,
    out_gob: *mut isize,
) -> u8 {
    if from3.is_null() || to3.is_null() || out_hit3.is_null() || out_gob.is_null() {
        return 0;
    }
    let from = unsafe {
        Vec3 {
            x: *from3,
            y: *from3.add(1),
            z: *from3.add(2),
        }
    };
    let to = unsafe {
        Vec3 {
            x: *to3,
            y: *to3.add(1),
            z: *to3.add(2),
        }
    };
    match scene_ray::cast(scene, from, to, ignore, statics != 0) {
        Some((hit, gob)) => {
            unsafe {
                write3(out_hit3, [hit.x, hit.y, hit.z]);
                *out_gob = gob;
            }
            1
        }
        None => {
            unsafe {
                write3(out_hit3, [0.0, 0.0, 0.0]);
                *out_gob = 0;
            }
            0
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_anim_scene_ray_is_placeable(gob: isize) -> u8 {
    u8::from(scene_ray::is_placeable(gob))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_anim_scene_ray_is_tile(gob: isize) -> u8 {
    u8::from(scene_ray::is_tile(gob))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_anim_scene_ray_release() {
    scene_ray::release();
}

// ---- RigMap ----

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_anim_rig_init() {
    rig_map::init();
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_anim_rig_cache_gen() -> u64 {
    rig_map::cache_gen()
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_anim_rig_set_db(
    db_on: u8,
    key_cb: usize,
    chain_cb: usize,
) {
    unsafe {
        rig_map::set_db_callbacks(
            db_on != 0,
            opt_fn::<DbModelKeyCb>(key_cb),
            opt_fn::<DbModelChainCb>(chain_cb),
        );
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_anim_rig_appearance(creature: isize) -> i32 {
    rig_map::appearance(creature)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_anim_rig_key(
    ptr: *const u8,
    len: i32,
    out_lo: *mut u64,
    out_hi: *mut u64,
) {
    if out_lo.is_null() || out_hi.is_null() {
        return;
    }
    let slice = if ptr.is_null() {
        &[]
    } else if len < 0 {
        unsafe { cstr_bytes(ptr, 64) }
    } else {
        unsafe { core::slice::from_raw_parts(ptr, len as usize) }
    };
    let (lo, hi) = rig_map_key_wrap(slice);
    unsafe {
        *out_lo = lo;
        *out_hi = hi;
    }
}

#[inline]
fn rig_map_key_wrap(slice: &[u8]) -> (u64, u64) {
    rig_key_bytes(slice)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_anim_rig_head(
    row: i32,
    out_buf: *mut u8,
    cap: usize,
    out_cacheable: *mut u8,
) -> usize {
    let ((_, text), cacheable) = rig_map::head_resolved(row);
    let bytes = text.as_bytes();
    if !out_buf.is_null() && cap > 0 {
        let n = bytes.len().min(cap);
        unsafe { core::ptr::copy_nonoverlapping(bytes.as_ptr(), out_buf, n) };
    }
    if !out_cacheable.is_null() {
        unsafe { *out_cacheable = u8::from(cacheable) };
    }
    bytes.len()
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_anim_rig_of(
    body: isize,
    row: i32,
    db: u8,
    out_buf: *mut u8,
    cap: usize,
    out_cacheable: *mut u8,
) -> usize {
    let (rig, cacheable) = rig_map::rig_of_resolved(body, row, db != 0);
    let mut total = 0usize;
    for (i, entry) in rig.iter().enumerate() {
        let raw_len = if entry.is_empty() { 0 } else { entry.len() - 1 };
        if !out_buf.is_null() && total + raw_len <= cap {
            unsafe { core::ptr::copy_nonoverlapping(entry.as_ptr(), out_buf.add(total), raw_len) };
        }
        total += raw_len;
        if i + 1 < BONE_COUNT {
            if !out_buf.is_null() && total + 1 <= cap {
                unsafe { *out_buf.add(total) = b'\n' };
            }
            total += 1;
        }
    }
    if !out_cacheable.is_null() {
        unsafe { *out_cacheable = u8::from(cacheable) };
    }
    total
}

unsafe fn decode_packed_rows(ptr: *const u8, len: usize) -> Option<RowMap> {
    let bytes = unsafe { core::slice::from_raw_parts(ptr, len) };
    if bytes.len() < 4 {
        return None;
    }
    let count = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as usize;
    let mut pos = 4usize;
    let mut map = RowMap::new();
    for _ in 0..count {
        if pos + 2 > bytes.len() {
            return None;
        }
        let mlen = u16::from_le_bytes([bytes[pos], bytes[pos + 1]]) as usize;
        pos += 2;
        if pos + mlen > bytes.len() {
            return None;
        }
        let mut model = String::with_capacity(mlen);
        for &b in &bytes[pos..pos + mlen] {
            model.push(ascii_lower(b) as char);
        }
        pos += mlen;
        let mut cols: [Vec<u8>; BONE_COUNT] = core::array::from_fn(|_| Vec::new());
        for col in &mut cols {
            if pos + 2 > bytes.len() {
                return None;
            }
            let clen = u16::from_le_bytes([bytes[pos], bytes[pos + 1]]) as usize;
            pos += 2;
            if pos + clen > bytes.len() {
                return None;
            }
            col.extend_from_slice(&bytes[pos..pos + clen]);
            pos += clen;
        }
        map.insert(model, cols);
    }
    Some(map)
}

fn encode_row_map_owned(map: &RowMap) -> (*mut u8, usize) {
    let mut tmp = Vec::new();
    tmp.extend_from_slice(&(map.len() as u32).to_le_bytes());
    for (model, cols) in map {
        let mb = model.as_bytes();
        tmp.extend_from_slice(&(mb.len() as u16).to_le_bytes());
        tmp.extend_from_slice(mb);
        for col in cols {
            tmp.extend_from_slice(&(col.len() as u16).to_le_bytes());
            tmp.extend_from_slice(col);
        }
    }
    let slice = tmp.into_boxed_slice();
    let len = slice.len();
    let ptr = Box::into_raw(slice) as *mut u8;
    (ptr, len)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_anim_free_bytes(ptr: *mut u8, len: usize) {
    if !ptr.is_null() {
        drop(unsafe { Box::from_raw(core::ptr::slice_from_raw_parts_mut(ptr, len)) });
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_anim_rig_cell(
    table: isize,
    row: i32,
    col_ptr: *const u8,
    col_len: usize,
    out_ptr: *mut *mut u8,
    out_len: *mut usize,
) -> u8 {
    if !out_ptr.is_null() {
        unsafe { *out_ptr = core::ptr::null_mut() };
    }
    if !out_len.is_null() {
        unsafe { *out_len = 0 };
    }
    if table == 0 || col_ptr.is_null() || col_len == 0 || out_ptr.is_null() || out_len.is_null() {
        return 0;
    }
    let col = unsafe { core::slice::from_raw_parts(col_ptr, col_len) };
    let Some(text) = rig_map::cell_text(table, row, col) else {
        return 0;
    };
    let slice = text.into_bytes().into_boxed_slice();
    let len = slice.len();
    let ptr = Box::into_raw(slice) as *mut u8;
    unsafe {
        *out_ptr = ptr;
        *out_len = len;
    }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_anim_rig_swap_rows(
    packed_ptr: *const u8,
    packed_len: usize,
    has_rows: u8,
    out_prev_ptr: *mut *mut u8,
    out_prev_len: *mut usize,
    out_has_prev: *mut u8,
) {
    let new_rows = if has_rows != 0 && !packed_ptr.is_null() && packed_len > 0 {
        unsafe { decode_packed_rows(packed_ptr, packed_len) }
    } else if has_rows != 0 {
        Some(RowMap::new())
    } else {
        None
    };
    let prev = rig_map::swap_rows(new_rows);
    match prev {
        Some(map) => {
            let (ptr, len) = encode_row_map_owned(&map);
            if !out_prev_ptr.is_null() {
                unsafe { *out_prev_ptr = ptr };
            }
            if !out_prev_len.is_null() {
                unsafe { *out_prev_len = len };
            }
            if !out_has_prev.is_null() {
                unsafe { *out_has_prev = 1 };
            }
        }
        None => {
            if !out_prev_ptr.is_null() {
                unsafe { *out_prev_ptr = core::ptr::null_mut() };
            }
            if !out_prev_len.is_null() {
                unsafe { *out_prev_len = 0 };
            }
            if !out_has_prev.is_null() {
                unsafe { *out_has_prev = 0 };
            }
        }
    }
}

// ---- Diagonal / Footfall / UpperBody ----

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_anim_set_callbacks(
    swaps_cb: usize,
    weather_footstep_cb: usize,
    upper_hit_cb: usize,
    gob_of_cb: usize,
) {
    unsafe {
        anim_bridge::set_callbacks(
            opt_fn::<SwapsQueryCb>(swaps_cb),
            opt_fn::<WeatherFootstepCb>(weather_footstep_cb),
            opt_fn::<UpperHitKickCb>(upper_hit_cb),
            opt_fn::<GobOfCb>(gob_of_cb),
        );
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_anim_diagonal_init(
    hooks: *mut HookManager,
    frames: *mut FrameHost,
) -> u8 {
    let mut ok = false;
    unsafe {
        with_ffi_host_ctx(hooks, frames, |ctx| {
            ok = anim_bridge::install_diagonal(ctx);
        });
    }
    u8::from(ok)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_anim_diagonal_hooked() -> u8 {
    u8::from(anim_bridge::diagonal_hooked())
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_anim_diagonal_swapped() -> i32 {
    anim_bridge::diagonal_swapped_count()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_anim_diagonal_set_swapped(v: i32) {
    anim_bridge::set_diagonal_swapped(v);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_anim_diagonal_straight(anim: u16) -> u16 {
    diagonal_straight(anim)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_anim_diagonal_played(anim: i32, swapped: u8) -> i32 {
    diagonal_played(anim, swapped != 0)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_anim_diagonal_target(anim: i32, swapped: u8, fwd: f32, side: f32) -> f32 {
    diagonal_target(anim, swapped != 0, fwd, side)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_anim_diagonal_lag(turn: f32, step: f32) -> f32 {
    diagonal_lag(turn, step)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_anim_diagonal_walked(step: f32, moving: u8, dt: f32) -> f32 {
    diagonal_walked(step, moving != 0, dt)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_anim_diagonal_step_time(present: u8, rate: f32, length: f32) -> f32 {
    diagonal_step_time(present != 0, rate, length)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_anim_diagonal_ease(
    turn: *mut f32,
    v: *mut f32,
    target: f32,
    snap: u8,
    dt: f32,
    step_time: f32,
) {
    if turn.is_null() || v.is_null() {
        return;
    }
    let (nt, nv) = unsafe { diagonal_ease(*turn, *v, target, snap != 0, dt, step_time) };
    unsafe {
        *turn = nt;
        *v = nv;
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_anim_footfall_init(
    hooks: *mut HookManager,
    frames: *mut FrameHost,
) -> u8 {
    let mut ok = false;
    unsafe {
        with_ffi_host_ctx(hooks, frames, |ctx| {
            ok = anim_bridge::install_footfall(ctx);
        });
    }
    u8::from(ok)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_anim_footfall_armed() -> u8 {
    u8::from(anim_bridge::footfall_armed())
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_anim_footfall_steps() -> i32 {
    anim_bridge::footfall_steps()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_anim_footfall_set_steps(v: i32) {
    anim_bridge::set_footfall_steps(v);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_anim_footfall_due(
    since: *mut f32,
    touched: u8,
    dt: f32,
) -> u8 {
    if since.is_null() {
        return 0;
    }
    let (ns, fire) = unsafe { footfall_due(*since, touched != 0, dt) };
    unsafe { *since = ns };
    u8::from(fire)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_anim_footfall_play(creature: isize) -> u8 {
    u8::from(anim_bridge::play_footstep_for(creature))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_anim_upper_init(
    hooks: *mut HookManager,
    frames: *mut FrameHost,
) -> u8 {
    let mut ok = false;
    unsafe {
        with_ffi_host_ctx(hooks, frames, |ctx| {
            ok = anim_bridge::install_upper_body(ctx);
        });
    }
    u8::from(ok)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_anim_upper_ready() -> u8 {
    u8::from(anim_bridge::aim_ready())
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_anim_upper_looked() -> i32 {
    anim_bridge::looked_count()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_anim_upper_set_looked(v: i32) {
    anim_bridge::set_looked_count(v);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_anim_upper_add_looked() {
    anim_bridge::add_looked();
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_anim_upper_aimed() -> i32 {
    anim_bridge::aimed_count()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_anim_upper_set_aimed(v: i32) {
    anim_bridge::set_aimed_count(v);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_anim_upper_hits() -> i32 {
    anim_bridge::hits_count()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_anim_upper_set_hits(v: i32) {
    anim_bridge::set_hits_count(v);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_anim_upper_magnitude(damage: i32, crit: u8) -> f32 {
    upper_magnitude(damage, crit != 0)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_anim_upper_launch(
    push3: *const f32,
    fwd3: *const f32,
    right3: *const f32,
    peak: f32,
    out2: *mut f32,
) {
    if push3.is_null() || fwd3.is_null() || right3.is_null() || out2.is_null() {
        return;
    }
    let v = unsafe { upper_launch(read3(push3), read3(fwd3), read3(right3), peak) };
    unsafe {
        *out2 = v[0];
        *out2.add(1) = v[1];
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_anim_upper_lean_target(
    speed: f32,
    yaw_rate: f32,
    accel: f32,
    slope: f32,
    moving: u8,
    travel2: *const f32,
    out2: *mut f32,
) {
    if travel2.is_null() || out2.is_null() {
        return;
    }
    let v = unsafe {
        upper_lean_target(
            speed,
            yaw_rate,
            accel,
            slope,
            moving != 0,
            [*travel2, *travel2.add(1)],
        )
    };
    unsafe {
        *out2 = v[0];
        *out2.add(1) = v[1];
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_anim_upper_rotations(
    lean2: *const f32,
    aim_pitch: f32,
    aim_w: f32,
    hit2: *const f32,
    gated: u8,
    out_torso2: *mut f32,
    out_neck2: *mut f32,
) {
    if lean2.is_null() || hit2.is_null() || out_torso2.is_null() || out_neck2.is_null() {
        return;
    }
    let (t, n) = unsafe {
        upper_rotations(
            [*lean2, *lean2.add(1)],
            aim_pitch,
            aim_w,
            [*hit2, *hit2.add(1)],
            gated != 0,
        )
    };
    unsafe {
        *out_torso2 = t[0];
        *out_torso2.add(1) = t[1];
        *out_neck2 = n[0];
        *out_neck2.add(1) = n[1];
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_anim_upper_look_excess(
    q4: *const f32,
    out_yaw: *mut f32,
    out_pitch: *mut f32,
) -> u8 {
    if q4.is_null() || out_yaw.is_null() || out_pitch.is_null() {
        return 0;
    }
    let (ok, y, p) = unsafe { upper_look_excess(read4(q4)) };
    unsafe {
        *out_yaw = y;
        *out_pitch = p;
    }
    u8::from(ok)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_anim_upper_turn_quat(
    up3: *const f32,
    side3: *const f32,
    yaw: f32,
    pitch: f32,
    out4: *mut f32,
) {
    if up3.is_null() || side3.is_null() || out4.is_null() {
        return;
    }
    unsafe { write4(out4, upper_turn_quat(read3(up3), read3(side3), yaw, pitch)) };
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_anim_upper_is_attack(anim: i32) -> u8 {
    u8::from(upper_is_attack(anim))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_anim_upper_aim_pitch_vanilla(
    creature: isize,
    root_w3: *const f32,
    hip: f32,
    scale: f32,
    out_pitch: *mut f32,
) -> u8 {
    if root_w3.is_null() || out_pitch.is_null() {
        return 0;
    }
    if let Some(p) = unsafe { anim_bridge::upper_aim_pitch_vanilla(creature, read3(root_w3), hip, scale) } {
        unsafe { *out_pitch = p };
        1
    } else {
        0
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_anim_upper_clamp_hit(hit2: *mut f32) {
    if hit2.is_null() {
        return;
    }
    let c = unsafe { clamp_hit_vec2([*hit2, *hit2.add(1)]) };
    unsafe {
        *hit2 = c[0];
        *hit2.add(1) = c[1];
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_anim_gob_of_vanilla(creature: isize) -> isize {
    anim_bridge::gob_of_vanilla(creature)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_anim_part_world_vanilla(
    part: isize,
    out_pos3: *mut f32,
    out_q4: *mut f32,
) -> u8 {
    if out_pos3.is_null() || out_q4.is_null() {
        return 0;
    }
    if let Some((pos, q)) = anim_bridge::part_world_vanilla(part) {
        unsafe {
            write3(out_pos3, pos);
            write4(out_q4, q);
        }
        1
    } else {
        0
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_anim_part_set_local_vanilla(part: isize, q4: *const f32) {
    if q4.is_null() {
        return;
    }
    unsafe { anim_bridge::part_set_local_vanilla(part, read4(q4)) };
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_anim_is_locomotion(anim: i32) -> u8 {
    u8::from(is_locomotion(anim))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_anim_is_denied(name_ptr: *const u8) -> u8 {
    let bytes = unsafe { cstr_bytes(name_ptr, 64) };
    u8::from(is_denied_name(bytes))
}

// ---- Slice 4B: GaitClip, FootFloor, Skating, Gait, Weight, Mass, Transition, Follow, FootPlacement, Stride*, Settle, Legs ----

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_anim_gait_clip_analyse(
    r3: *const f32,
    l3: *const f32,
    hip3: *const f32,
    len: i32,
    leg_length: f32,
    length: f32,
    out_data: *mut GaitClipData,
) {
    if out_data.is_null() {
        return;
    }
    if r3.is_null() || l3.is_null() || hip3.is_null() || len < SAMPLE_LEN as i32 {
        let mut d = GaitClipData::default();
        d.verdict = cx_core::anim::gait_clip::VERDICT_NO_LENGTH;
        d.length = length;
        d.leg_length = leg_length;
        unsafe { *out_data = d };
        return;
    }
    let mut r = [[0.0f32; 3]; SAMPLE_LEN];
    let mut l = [[0.0f32; 3]; SAMPLE_LEN];
    let mut h = [[0.0f32; 3]; SAMPLE_LEN];
    for i in 0..SAMPLE_LEN {
        unsafe {
            r[i] = read3(r3.add(i * 3));
            l[i] = read3(l3.add(i * 3));
            h[i] = read3(hip3.add(i * 3));
        }
    }
    unsafe { *out_data = gait_clip_analyse(&r, &l, &h, leg_length, length) };
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_anim_gait_clip_contact(
    data: *const GaitClipData,
    right: u8,
    phase: f32,
) -> u8 {
    if data.is_null() {
        return 0;
    }
    u8::from(unsafe { (&*data).contact(right != 0, phase) })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_anim_gait_clip_swing(
    data: *const GaitClipData,
    right: u8,
    phase: f32,
) -> f32 {
    if data.is_null() {
        return 1.0;
    }
    unsafe { (&*data).swing(right != 0, phase) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_anim_gait_clip_has_footsteps(
    packed_ptr: *const u8,
    packed_len: usize,
    count: usize,
) -> u8 {
    if packed_ptr.is_null() || packed_len == 0 || count == 0 {
        return 0;
    }
    let bytes = unsafe { core::slice::from_raw_parts(packed_ptr, packed_len) };
    u8::from(has_footsteps_packed(bytes, count))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_anim_gait_clip_synthetic(
    hip_z: f32,
    floor: f32,
    speed: f32,
    lift: f32,
    out_data: *mut GaitClipData,
) {
    if out_data.is_null() {
        return;
    }
    unsafe { *out_data = synthetic_clip(hip_z, floor, speed, lift) };
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_anim_gait_clip_synthetic_foot(
    phase: f32,
    x: f32,
    floor: f32,
    speed: f32,
    lift: f32,
    out3: *mut f32,
) {
    if out3.is_null() {
        return;
    }
    unsafe { write3(out3, synthetic_foot(phase, x, floor, speed, lift)) };
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_anim_foot_floor_combine(
    ff: *const FootFloor,
    tol: f32,
    out: *mut FloorSample,
) {
    if ff.is_null() || out.is_null() {
        return;
    }
    unsafe { *out = foot_floor_combine(&*ff, tol) };
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_anim_foot_floor_disagree(
    a: *const FloorSample,
    b: *const FloorSample,
    tol: f32,
) -> u8 {
    if a.is_null() || b.is_null() {
        return 0;
    }
    u8::from(unsafe { foot_floor_disagree(*a, *b, tol) })
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_anim_skating_is_shuffle(anim: i32) -> u8 {
    u8::from(skating_is_shuffle(anim))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_anim_skating_speed_gap(gap: f32, ms: u32, measured: f32) -> f32 {
    skating_speed(gap, ms, measured)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_anim_skating_speed_engine(creature: isize, measured: f32) -> f32 {
    anim_bridge::skating_speed_engine(creature, measured)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_anim_gait_accel(speed: f32, was: f32, ms: u32) -> f32 {
    gait_accel(speed, was, ms)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_anim_gait_rate(anim: i32, creature: isize) -> f32 {
    anim_bridge::gait_rate(anim, creature)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_anim_gait_remaining(creature: isize) -> f32 {
    anim_bridge::gait_remaining(creature)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_anim_gait_read_creature(
    creature: isize,
    anim: i32,
    out_mode: *mut u8,
    out_speed: *mut f32,
    out_factor: *mut f32,
    out_ms: *mut u32,
) -> u8 {
    let (valid, mode, speed, factor, ms) = anim_bridge::gait_read_creature(creature, anim);
    if !out_mode.is_null() {
        unsafe { *out_mode = mode };
    }
    if !out_speed.is_null() {
        unsafe { *out_speed = speed };
    }
    if !out_factor.is_null() {
        unsafe { *out_factor = factor };
    }
    if !out_ms.is_null() {
        unsafe { *out_ms = ms };
    }
    u8::from(valid)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_anim_weight_cue(
    gait: u8,
    accel: f32,
    gait_accel_val: f32,
    reset: u8,
    dt: f32,
) -> f32 {
    weight_cue(gait, accel, gait_accel_val, reset != 0, dt)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_anim_mass_loaded() -> i32 {
    anim_bridge::mass_loaded()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_anim_mass_set_loaded(v: i32) {
    anim_bridge::set_mass_loaded(v);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_anim_mass_load(accel: f32, lift: f32) -> f32 {
    mass_load(accel, lift)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_anim_mass_settle(
    x: *mut f32,
    v: *mut f32,
    target: f32,
    hz: f32,
    zeta: f32,
    dt: f32,
) {
    if x.is_null() || v.is_null() {
        return;
    }
    let (nx, nv) = unsafe { mass_settle(*x, *v, target, hz, zeta, dt) };
    unsafe {
        *x = nx;
        *v = nv;
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_anim_mass_chest(
    lean2: *mut f32,
    v2: *mut f32,
    target2: *const f32,
    dt: f32,
) {
    if lean2.is_null() || v2.is_null() || target2.is_null() {
        return;
    }
    let (nl, nv) = unsafe {
        mass_chest(
            [*lean2, *lean2.add(1)],
            [*v2, *v2.add(1)],
            [*target2, *target2.add(1)],
            dt,
        )
    };
    unsafe {
        *lean2 = nl[0];
        *lean2.add(1) = nl[1];
        *v2 = nv[0];
        *v2.add(1) = nv[1];
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_anim_mass_advance(
    s: *mut LegState,
    cue: f32,
    rise: f32,
    scale: f32,
    dt: f32,
) -> f32 {
    if s.is_null() {
        return 0.0;
    }
    unsafe { mass_advance(&mut *s, cue, rise, scale, dt) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_anim_mass_step(
    s: *mut LegState,
    cue: f32,
    rise: f32,
    scale: f32,
    on: u8,
    gated: u8,
    snap: u8,
    dt: f32,
) -> f32 {
    if s.is_null() {
        return 0.0;
    }
    let mut c = LegCounters::default();
    let d = unsafe { mass_step(&mut *s, cue, rise, scale, on != 0, gated != 0, snap != 0, dt, &mut c) };
    anim_bridge::merge_leg_counters(&c);
    d
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_anim_transition_blends() -> i32 {
    anim_bridge::transition_blends()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_anim_transition_set_blends(v: i32) {
    anim_bridge::set_transition_blends(v);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_anim_transition_add_blend() {
    anim_bridge::add_transition_blend();
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_anim_transition_movement(anim: i32) -> u8 {
    u8::from(transition_movement(anim))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_anim_transition_step_params(
    blend_t: f32,
    dt: f32,
    out_w: *mut f32,
    out_decay: *mut f32,
) {
    let (w, decay) = transition_step_params(blend_t, dt);
    if !out_w.is_null() {
        unsafe { *out_w = w };
    }
    if !out_decay.is_null() {
        unsafe { *out_decay = decay };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_anim_transition_step_bone(
    blending: u8,
    same: u8,
    dt: f32,
    w: f32,
    decay: f32,
    e_xyzw4: *const f32,
    src_wxyz4: *mut f32,
    src_spin3: *mut f32,
    out_wxyz4: *mut f32,
    spin3: *mut f32,
    out_write_xyzw4: *mut f32,
) -> u8 {
    if e_xyzw4.is_null()
        || src_wxyz4.is_null()
        || src_spin3.is_null()
        || out_wxyz4.is_null()
        || spin3.is_null()
        || out_write_xyzw4.is_null()
    {
        return 0;
    }
    let e_xyzw = unsafe { read4(e_xyzw4) };
    let mut src_xyzw = quat_wxyz_to_xyzw(unsafe { read4(src_wxyz4) });
    let mut s_spin = unsafe { read3(src_spin3) };
    let mut out_xyzw = quat_wxyz_to_xyzw(unsafe { read4(out_wxyz4) });
    let mut spin = unsafe { read3(spin3) };
    let (write, q) = transition_step_bone(
        blending != 0,
        same != 0,
        dt,
        w,
        decay,
        e_xyzw,
        &mut src_xyzw,
        &mut s_spin,
        &mut out_xyzw,
        &mut spin,
    );
    unsafe {
        write4(src_wxyz4, quat_xyzw_to_wxyz(src_xyzw));
        write3(src_spin3, s_spin);
        write4(out_wxyz4, quat_xyzw_to_wxyz(out_xyzw));
        write3(spin3, spin);
        write4(out_write_xyzw4, q);
    }
    u8::from(write)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_anim_follow_trailed() -> i32 {
    anim_bridge::follow_trailed()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_anim_follow_set_trailed(v: i32) {
    anim_bridge::set_follow_trailed(v);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_anim_follow_add_trailed() {
    anim_bridge::add_follow_trailed();
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_anim_follow_advance(
    spin3: *const f32,
    accel3: *const f32,
    live: u8,
    reset: u8,
    dt: f32,
    torso_spin3: *mut f32,
    arm_r3: *mut f32,
    arm_rv3: *mut f32,
    arm_l3: *mut f32,
    arm_lv3: *mut f32,
    follow_w: *mut f32,
    follow_wv: *mut f32,
) {
    if spin3.is_null()
        || accel3.is_null()
        || torso_spin3.is_null()
        || arm_r3.is_null()
        || arm_rv3.is_null()
        || arm_l3.is_null()
        || arm_lv3.is_null()
        || follow_w.is_null()
        || follow_wv.is_null()
    {
        return;
    }
    let mut ts = unsafe { read3(torso_spin3) };
    let mut ar = unsafe { read3(arm_r3) };
    let mut arv = unsafe { read3(arm_rv3) };
    let mut al = unsafe { read3(arm_l3) };
    let mut alv = unsafe { read3(arm_lv3) };
    unsafe {
        follow_advance(
            read3(spin3),
            read3(accel3),
            live != 0,
            reset != 0,
            dt,
            &mut ts,
            &mut ar,
            &mut arv,
            &mut al,
            &mut alv,
            &mut *follow_w,
            &mut *follow_wv,
        );
        write3(torso_spin3, ts);
        write3(arm_r3, ar);
        write3(arm_rv3, arv);
        write3(arm_l3, al);
        write3(arm_lv3, alv);
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_anim_follow_trail(
    x3: *mut f32,
    v3: *mut f32,
    dw3: *const f32,
    accel3: *const f32,
    pivot3: *const f32,
    hang3: *const f32,
    dt: f32,
) {
    if x3.is_null()
        || v3.is_null()
        || dw3.is_null()
        || accel3.is_null()
        || pivot3.is_null()
        || hang3.is_null()
    {
        return;
    }
    let mut x = unsafe { read3(x3) };
    let mut v = unsafe { read3(v3) };
    unsafe {
        follow_trail(
            &mut x,
            &mut v,
            read3(dw3),
            read3(accel3),
            read3(pivot3),
            read3(hang3),
            dt,
        );
        write3(x3, x);
        write3(v3, v);
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_anim_follow_steady(
    q4: *mut f32,
    v3: *mut f32,
    pose4: *const f32,
    dt: f32,
    out_lag3: *mut f32,
) {
    if q4.is_null() || v3.is_null() || pose4.is_null() || out_lag3.is_null() {
        return;
    }
    let mut q = unsafe { read4(q4) };
    let mut v = unsafe { read3(v3) };
    let lag = unsafe { follow_steady(&mut q, &mut v, read4(pose4), dt) };
    unsafe {
        write4(q4, q);
        write3(v3, v);
        write3(out_lag3, lag);
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_anim_follow_in_world(
    lag3: *const f32,
    fwd3: *const f32,
    right3: *const f32,
    out4: *mut f32,
) {
    if lag3.is_null() || fwd3.is_null() || right3.is_null() || out4.is_null() {
        return;
    }
    unsafe { write4(out4, follow_in_world(read3(lag3), read3(fwd3), read3(right3))) };
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_anim_fp_rays() -> i32 {
    anim_bridge::fp_rays()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_anim_fp_set_rays(v: i32) {
    anim_bridge::set_fp_rays(v);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_anim_fp_tile() -> i32 {
    anim_bridge::fp_tile()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_anim_fp_set_tile(v: i32) {
    anim_bridge::set_fp_tile(v);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_anim_fp_placeable() -> i32 {
    anim_bridge::fp_placeable()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_anim_fp_set_placeable(v: i32) {
    anim_bridge::set_fp_placeable(v);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_anim_fp_stairs() -> i32 {
    anim_bridge::fp_stairs()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_anim_fp_set_stairs(v: i32) {
    anim_bridge::set_fp_stairs(v);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_anim_fp_ease(
    s: *mut LegState,
    f: *const LegFrame,
    p: *const LegPose,
    out_feet: *mut FootPlacementFeet,
) {
    if s.is_null() || f.is_null() || p.is_null() || out_feet.is_null() {
        return;
    }
    let mut c = LegCounters::default();
    let feet = unsafe { foot_ease(&mut *s, &*f, &*p, &mut c) };
    anim_bridge::merge_leg_counters(&c);
    unsafe { *out_feet = feet };
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_anim_fp_swing_target(under: f32, land: f32, u: f32) -> f32 {
    foot_swing_target(under, land, u)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_anim_fp_weight(
    grade: *mut f32,
    moving: *mut f32,
    moved3: *const f32,
    dt: f32,
    scale: f32,
) -> f32 {
    if grade.is_null() || moving.is_null() || moved3.is_null() {
        return 1.0;
    }
    unsafe { foot_weight(&mut *grade, &mut *moving, read3(moved3), dt, scale) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_anim_fp_tilt(
    fwd3: *const f32,
    right3: *const f32,
    f: f32,
    s: f32,
    out4: *mut f32,
) {
    if fwd3.is_null() || right3.is_null() || out4.is_null() {
        return;
    }
    unsafe { write4(out4, foot_tilt(read3(fwd3), read3(right3), f, s)) };
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_anim_fp_floor_offset(
    scene: isize,
    self_gob: isize,
    ankle3: *const f32,
    ref_z: f32,
    max: f32,
    out_off: *mut f32,
) -> u8 {
    if ankle3.is_null() || out_off.is_null() {
        return 0;
    }
    if let Some(off) = anim_bridge::foot_floor_offset(scene, self_gob, unsafe { read3(ankle3) }, ref_z, max) {
        unsafe { *out_off = off };
        1
    } else {
        unsafe { *out_off = 0.0 };
        0
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_anim_stride_locked_time(
    own: f32,
    own_length: f32,
    body: f32,
    body_length: f32,
    lead: f32,
    looping: u8,
) -> f32 {
    stride_locked_time(own, own_length, body, body_length, lead, looping != 0)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_anim_stride_add_strided() {
    anim_bridge::stride_add_strided();
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_anim_stride_add_synced() {
    anim_bridge::stride_add_synced();
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_anim_stride_add_unlocked() {
    anim_bridge::stride_add_unlocked();
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_anim_stride_period(
    frames: i32,
    out_strided: *mut f32,
    out_synced: *mut f32,
    out_unlocked: *mut f32,
) {
    let (a, b, c) = anim_bridge::stride_period_take(frames);
    if !out_strided.is_null() {
        unsafe { *out_strided = a };
    }
    if !out_synced.is_null() {
        unsafe { *out_synced = b };
    }
    if !out_unlocked.is_null() {
        unsafe { *out_unlocked = c };
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_anim_stride_warp_dropped(drop: f32) {
    anim_bridge::stride_warp_dropped(drop);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_anim_stride_warp_add_matched() {
    anim_bridge::stride_warp_add_matched();
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_anim_stride_warp_add_started() {
    anim_bridge::stride_warp_add_started();
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_anim_stride_warp_period(
    frames: i32,
    walks: i32,
    others: i32,
    out_ptr: *mut *mut u8,
    out_len: *mut usize,
) {
    if out_ptr.is_null() || out_len.is_null() {
        return;
    }
    let line = anim_bridge::stride_warp_period_take(frames, walks, others);
    let slice = line.into_bytes().into_boxed_slice();
    let len = slice.len();
    let ptr = Box::into_raw(slice) as *mut u8;
    unsafe {
        *out_ptr = ptr;
        *out_len = len;
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_anim_stride_warp_step(
    s: *mut LegState,
    f: *const LegFrame,
    p: *mut LegPose,
    out_dr3: *mut f32,
    out_dl3: *mut f32,
) {
    if s.is_null() || f.is_null() || p.is_null() || out_dr3.is_null() || out_dl3.is_null() {
        return;
    }
    let mut c = LegCounters::default();
    let (dr, dl) = unsafe { stride_warp_step(&mut *s, &*f, &mut *p, &mut c) };
    anim_bridge::merge_leg_counters(&c);
    unsafe {
        write3(out_dr3, dr);
        write3(out_dl3, dl);
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_anim_stride_warp_ratio(
    paced: u8,
    speed: f32,
    clip_speed: f32,
    rate: f32,
) -> f32 {
    stride_ratio(paced != 0, speed, clip_speed, rate)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_anim_stride_warp_begun(time: f32, rate: f32, length: f32) -> u8 {
    u8::from(stride_begun(time, rate, length))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_anim_stride_warp_played(on: u8, u: f32, back: u8) -> f32 {
    stride_played(on != 0, u, back != 0)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_anim_stride_warp_matched(phase: f32, old_down: f32, new_down: f32) -> f32 {
    stride_matched(phase, old_down, new_down)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_anim_stride_warp_start(right_in_front: u8, down_r: f32, down_l: f32) -> f32 {
    stride_start(right_in_front != 0, down_r, down_l)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_anim_stride_warp_start_back(
    right_in_front: u8,
    up_r: f32,
    up_l: f32,
) -> f32 {
    stride_start_back(right_in_front != 0, up_r, up_l)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_anim_stride_warp_seconds_to(
    phase: f32,
    down: f32,
    length: f32,
    rate: f32,
) -> f32 {
    stride_seconds_to(phase, down, length, rate)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_anim_stride_warp_rate_share(k: f32, engine: f32) -> f32 {
    stride_rate_share(k, engine)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_anim_stride_warp_pace(
    k: f32,
    out_rate: *mut f32,
    out_stride: *mut f32,
) {
    let (r, s) = stride_pace(k);
    if !out_rate.is_null() {
        unsafe { *out_rate = r };
    }
    if !out_stride.is_null() {
        unsafe { *out_stride = s };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_anim_stride_warp_ankle(
    a3: *const f32,
    hip3: *const f32,
    dir3: *const f32,
    floor: f32,
    stride: f32,
    w: f32,
    out3: *mut f32,
) {
    if a3.is_null() || hip3.is_null() || dir3.is_null() || out3.is_null() {
        return;
    }
    unsafe {
        write3(
            out3,
            stride_warp_ankle(read3(a3), read3(hip3), read3(dir3), floor, stride, w),
        );
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_anim_stride_warp_rebase(f: *mut Footing, u: f32) {
    if f.is_null() {
        return;
    }
    unsafe { stride_rebase(&mut *f, u) };
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_anim_settle_steps() -> i32 {
    anim_bridge::settle_steps()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_anim_settle_set_steps(v: i32) {
    anim_bridge::set_settle_steps(v);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_anim_settle_fade(blend: f32, blend_time: f32, is_null: u8) -> f32 {
    settle_fade(blend, blend_time, is_null != 0)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_anim_settle_wants(
    s: *const LegState,
    loco: u8,
    standing: u8,
    yaw_rate: f32,
) -> u8 {
    if s.is_null() {
        return 0;
    }
    u8::from(unsafe { settle_wants(&*s, loco != 0, standing != 0, yaw_rate) })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_anim_settle_feet(
    s: *mut LegState,
    on: u8,
    loco: u8,
    r_ankle3: *const f32,
    l_ankle3: *const f32,
    r_stance3: *const f32,
    l_stance3: *const f32,
    fade: f32,
    standing: u8,
    yaw_rate: f32,
    scale: f32,
    dt: f32,
    out_dr3: *mut f32,
    out_dl3: *mut f32,
) {
    if s.is_null()
        || r_ankle3.is_null()
        || l_ankle3.is_null()
        || r_stance3.is_null()
        || l_stance3.is_null()
        || out_dr3.is_null()
        || out_dl3.is_null()
    {
        return;
    }
    let mut c = LegCounters::default();
    let (dr, dl) = unsafe {
        settle_feet(
            &mut *s,
            on != 0,
            loco != 0,
            read3(r_ankle3),
            read3(l_ankle3),
            read3(r_stance3),
            read3(l_stance3),
            fade,
            standing != 0,
            yaw_rate,
            scale,
            dt,
            &mut c,
        )
    };
    anim_bridge::merge_leg_counters(&c);
    unsafe {
        write3(out_dr3, dr);
        write3(out_dl3, dl);
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_anim_settle_stop(s: *mut LegState) {
    if s.is_null() {
        return;
    }
    unsafe { settle_stop(&mut *s) };
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_anim_settle_arc(
    from3: *const f32,
    ankle3: *const f32,
    u: f32,
    lift: f32,
    out3: *mut f32,
) {
    if from3.is_null() || ankle3.is_null() || out3.is_null() {
        return;
    }
    unsafe { write3(out3, settle_arc(read3(from3), read3(ankle3), u, lift)) };
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_anim_diagonal_step(s: *mut LegState, f: *const LegFrame) -> u8 {
    if s.is_null() || f.is_null() {
        return 0;
    }
    u8::from(unsafe { diagonal_step(&mut *s, &*f) })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_anim_legs_layout_info(out: *mut LegLayoutInfo) {
    if out.is_null() {
        return;
    }
    unsafe { *out = leg_layout_info() };
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_anim_legs_step(
    s: *mut LegState,
    f: *const LegFrame,
    p: *mut LegPose,
) {
    if s.is_null() || f.is_null() || p.is_null() {
        return;
    }
    let mut c = LegCounters::default();
    unsafe { legs_step(&mut *s, &*f, &mut *p, &mut c) };
    anim_bridge::merge_leg_counters(&c);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_anim_legs_turn(
    s: *mut LegState,
    f: *const LegFrame,
    p: *mut LegPose,
) {
    if s.is_null() || f.is_null() || p.is_null() {
        return;
    }
    unsafe { legs_turn(&mut *s, &*f, &mut *p) };
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_anim_legs_stride(
    s: *mut LegState,
    f: *const LegFrame,
    p: *mut LegPose,
) {
    if s.is_null() || f.is_null() || p.is_null() {
        return;
    }
    let mut c = LegCounters::default();
    unsafe { legs_stride(&mut *s, &*f, &mut *p, &mut c) };
    anim_bridge::merge_leg_counters(&c);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_anim_legs_place(
    s: *mut LegState,
    f: *const LegFrame,
    p: *mut LegPose,
) {
    if s.is_null() || f.is_null() || p.is_null() {
        return;
    }
    let mut c = LegCounters::default();
    unsafe { legs_place(&mut *s, &*f, &mut *p, &mut c) };
    anim_bridge::merge_leg_counters(&c);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_anim_legs_spread(
    floor: f32,
    lift: f32,
    off_r: *mut f32,
    off_l: *mut f32,
) {
    if off_r.is_null() || off_l.is_null() {
        return;
    }
    unsafe { legs_spread(floor, lift, &mut *off_r, &mut *off_l) };
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_anim_legs_placing(f: *const LegFrame) -> u8 {
    if f.is_null() {
        return 0;
    }
    u8::from(unsafe { legs_placing(&*f) })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_anim_legs_tilting(f: *const LegFrame) -> u8 {
    if f.is_null() {
        return 0;
    }
    u8::from(unsafe { legs_tilting(&*f) })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_anim_legs_targets(
    f: *const LegFrame,
    p: *const LegPose,
    out_hr: *mut u8,
    out_tr: *mut f32,
    out_hl: *mut u8,
    out_tl: *mut f32,
) {
    if f.is_null() || p.is_null() {
        return;
    }
    let (hr, tr, hl, tl) = unsafe { legs_targets(&*f, &*p) };
    if !out_hr.is_null() {
        unsafe { *out_hr = u8::from(hr) };
    }
    if !out_tr.is_null() {
        unsafe { *out_tr = tr };
    }
    if !out_hl.is_null() {
        unsafe { *out_hl = u8::from(hl) };
    }
    if !out_tl.is_null() {
        unsafe { *out_tl = tl };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_anim_legs_axes(
    adj4: *const f32,
    out_fwd3: *mut f32,
    out_fwd_h3: *mut f32,
    out_right3: *mut f32,
) {
    if adj4.is_null() {
        return;
    }
    let (fwd, fwd_h, right) = legs_axes(unsafe { read4(adj4) });
    if !out_fwd3.is_null() {
        unsafe { write3(out_fwd3, fwd) };
    }
    if !out_fwd_h3.is_null() {
        unsafe { write3(out_fwd_h3, fwd_h) };
    }
    if !out_right3.is_null() {
        unsafe { write3(out_right3, right) };
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_anim_legs_gap(unseen: f32, moved: f32, turned: f32, scale: f32) -> u8 {
    u8::from(legs_gap(unseen, moved, turned, scale))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_anim_legs_stretch(
    f: *const LegFrame,
    p: *const LegPose,
    right: u8,
) -> f32 {
    if f.is_null() || p.is_null() {
        return 0.0;
    }
    unsafe { legs_stretch(&*f, &*p, right != 0) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_anim_legs_pelvis(
    s: *mut LegState,
    f: *const LegFrame,
    p: *const LegPose,
    up_r: f32,
    up_l: f32,
) -> f32 {
    if s.is_null() || f.is_null() || p.is_null() {
        return 0.0;
    }
    unsafe { legs_pelvis(&mut *s, &*f, &*p, up_r, up_l) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_anim_legs_need(d3: *const f32, reach: f32, cap: f32) -> f32 {
    if d3.is_null() {
        return 0.0;
    }
    unsafe { legs_need(read3(d3), reach, cap) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_anim_legs_lift(f: *mut Footing, u: f32) {
    if f.is_null() {
        return;
    }
    unsafe { legs_lift(&mut *f, u) };
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_anim_legs_aim(
    f: *mut Footing,
    p3: *const f32,
    origin3: *const f32,
    vel2: *const f32,
    legs3: *const f32,
    u: f32,
    scale: f32,
    out3: *mut f32,
) {
    if f.is_null()
        || p3.is_null()
        || origin3.is_null()
        || vel2.is_null()
        || legs3.is_null()
        || out3.is_null()
    {
        return;
    }
    let aim = unsafe {
        legs_aim(
            &mut *f,
            read3(p3),
            read3(origin3),
            [*vel2, *vel2.add(1)],
            read3(legs3),
            u,
            scale,
        )
    };
    unsafe { write3(out3, aim) };
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_anim_legs_hold(
    f: *mut Footing,
    on: u8,
    u: f32,
    p3: *const f32,
    heading: f32,
    r: *const HoldLimits,
    dt: f32,
    aim3: *const f32,
    out_yaw: *mut f32,
    out_down: *mut u8,
    out_let: *mut u8,
    out_off3: *mut f32,
) {
    if f.is_null() || p3.is_null() || r.is_null() || aim3.is_null() || out_off3.is_null() {
        return;
    }
    let (off, yaw, down, let_go) =
        unsafe { legs_hold(&mut *f, on != 0, u, read3(p3), heading, &*r, dt, read3(aim3)) };
    if !out_yaw.is_null() {
        unsafe { *out_yaw = yaw };
    }
    if !out_down.is_null() {
        unsafe { *out_down = u8::from(down) };
    }
    if !out_let.is_null() {
        unsafe { *out_let = u8::from(let_go) };
    }
    unsafe { write3(out_off3, off) };
}

// ---- Phase 13 Slice 4C: PoseService runtime ----

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_anim_pose_init(
    hooks: *mut HookManager,
    frames: *mut FrameHost,
    db_mode: u8,
    vtbl: *const PoseDbVtable,
) -> u8 {
    let v = unsafe { vtbl.as_ref().copied().unwrap_or_default() };
    let mut ok = false;
    unsafe {
        with_ffi_host_ctx(hooks, frames, |ctx| {
            ok = pose::init(ctx, db_mode != 0, v);
        });
    }
    u8::from(ok)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_anim_pose_armed() -> u8 {
    u8::from(pose::armed())
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_anim_pose_db_before(obj_id: u32, dt: f32) -> u8 {
    u8::from(pose::db_before(obj_id, dt))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_anim_pose_db_after(obj_id: u32, dt: f32) -> u8 {
    u8::from(pose::db_after(obj_id, dt))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_anim_pose_swaps(gob: isize) -> u8 {
    u8::from(pose::swaps(gob))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_anim_pose_kick(
    gob: isize,
    push_x: f32,
    push_y: f32,
    push_z: f32,
    peak: f32,
) {
    pose::kick(gob, [push_x, push_y, push_z], peak);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_anim_pose_gob_of(creature: isize) -> isize {
    anim_bridge::gob_of_vanilla(creature)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_anim_pose_stats(
    frames: i32,
    walks: i32,
    others: i32,
    out_ptr: *mut *mut u8,
    out_len: *mut usize,
) {
    if out_ptr.is_null() || out_len.is_null() {
        return;
    }
    let text = pose::stats(frames, walks, others);
    if text.is_empty() {
        unsafe {
            *out_ptr = core::ptr::null_mut();
            *out_len = 0;
        }
        return;
    }
    let slice = text.into_bytes().into_boxed_slice();
    let len = slice.len();
    let ptr = Box::into_raw(slice) as *mut u8;
    unsafe {
        *out_ptr = ptr;
        *out_len = len;
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_anim_pose_report(out_len: *mut usize) -> *const u8 {
    let s = pose::report();
    if !out_len.is_null() {
        unsafe { *out_len = s.len() };
    }
    s.as_ptr()
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_anim_pose_motion(
    moved3: *const f32,
    fwd_h3: *const f32,
    snap: u8,
    dt: f32,
    speed: *mut f32,
    accel: *mut f32,
    yaw: *mut f32,
    yaw_rate: *mut f32,
    slope: *mut f32,
    path_rate: *mut f32,
    travel_yaw: *mut f32,
    travel_known: *mut u8,
    vel2: *mut f32,
) {
    if moved3.is_null()
        || fwd_h3.is_null()
        || speed.is_null()
        || accel.is_null()
        || yaw.is_null()
        || yaw_rate.is_null()
        || slope.is_null()
        || path_rate.is_null()
        || travel_yaw.is_null()
        || travel_known.is_null()
        || vel2.is_null()
    {
        return;
    }
    let mut vel = unsafe { [*vel2, *vel2.add(1)] };
    unsafe {
        pose_motion(
            read3(moved3),
            read3(fwd_h3),
            snap != 0,
            dt,
            &mut *speed,
            &mut *accel,
            &mut *yaw,
            &mut *yaw_rate,
            &mut *slope,
            &mut *path_rate,
            &mut *travel_yaw,
            &mut *travel_known,
            &mut vel,
        );
        *vel2 = vel[0];
        *vel2.add(1) = vel[1];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn anim_p13_ffi_math_and_curves() {
        let mut x = 0.0f32;
        let mut v = 0.0f32;
        for _ in 0..30 {
            unsafe { cxrs_anim_diagonal_ease(&mut x, &mut v, 0.7853982, 0, 1.0 / 60.0, 0.5) };
        }
        assert!(x > 0.75);
        assert_eq!(cxrs_anim_diagonal_straight(0x54), 2);
        assert_eq!(cxrs_anim_crossfade_ease(0.5), 0.5);

        let times = [0.0f32, 1.0, 2.0, 3.0];
        let vals = [0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0];
        let mut out = [0.0f32; 3];
        let ok = unsafe {
            cxrs_anim_key_position(
                times.as_ptr(),
                times.len() as i32,
                vals.as_ptr(),
                vals.len() as i32,
                4,
                1.5,
                out.as_mut_ptr(),
            )
        };
        assert_eq!(ok, 1);
        assert!((out[0] - 1.0).abs() < 1e-5);

        let mut r1 = [0.0f32; 4];
        let mut r2 = [0.0f32; 4];
        let h = [0.0f32, 0.0, 1.0];
        let k = [0.0f32, 0.05, 0.5];
        let a = [0.0f32, 0.0, 0.0];
        let t = [0.0f32, 0.0, 0.2];
        let fwd = [0.0f32, 1.0, 0.0];
        let ik_ok = unsafe {
            cxrs_anim_two_bone(
                h.as_ptr(),
                k.as_ptr(),
                a.as_ptr(),
                t.as_ptr(),
                fwd.as_ptr(),
                r1.as_mut_ptr(),
                r2.as_mut_ptr(),
            )
        };
        assert_eq!(ik_ok, 1);
    }

    #[test]
    fn anim_p13_ffi_rig_swap_and_upper() {
        let mut buf = Vec::new();
        buf.extend_from_slice(&1u32.to_le_bytes());
        let model = b"CX_POSE_SKEL";
        buf.extend_from_slice(&(model.len() as u16).to_le_bytes());
        buf.extend_from_slice(model);
        for i in 0..BONE_COUNT {
            let cell: &[u8] = if i == 0 { b"Bip_R_Thigh" } else { b"" };
            buf.extend_from_slice(&(cell.len() as u16).to_le_bytes());
            buf.extend_from_slice(cell);
        }
        let mut has_prev = 0u8;
        let mut prev_ptr: *mut u8 = core::ptr::null_mut();
        let mut prev_len = 0usize;
        unsafe {
            cxrs_anim_rig_swap_rows(
                buf.as_ptr(),
                buf.len(),
                1,
                &mut prev_ptr,
                &mut prev_len,
                &mut has_prev,
            );
        }
        assert_eq!(has_prev, 0);
        assert_eq!(prev_len, 0);
        let mut lo = 0u64;
        let mut hi = 0u64;
        unsafe { cxrs_anim_rig_key(b"A_BA\0".as_ptr(), -1, &mut lo, &mut hi) };
        assert_ne!(lo, 0);
        assert_eq!(hi, 0);
        unsafe {
            cxrs_anim_rig_swap_rows(
                core::ptr::null(),
                0,
                0,
                &mut prev_ptr,
                &mut prev_len,
                &mut has_prev,
            );
        }
        assert_eq!(has_prev, 1);
        assert!(prev_len > 0);
        unsafe { cxrs_anim_free_bytes(prev_ptr, prev_len) };

        let mut torso = [0.0f32; 2];
        let mut neck = [0.0f32; 2];
        let lean = [0.1f32, -0.05];
        let hit = [0.02f32, 0.01];
        unsafe {
            cxrs_anim_upper_rotations(
                lean.as_ptr(),
                0.2,
                0.5,
                hit.as_ptr(),
                0,
                torso.as_mut_ptr(),
                neck.as_mut_ptr(),
            );
        }
        assert!((torso[0] - 0.22).abs() < 1e-5);
        assert_eq!(cxrs_anim_upper_is_attack(0xc8), 1);
        assert_eq!(unsafe { cxrs_anim_is_denied(b"Dead01\0".as_ptr()) }, 1);

        // Transient fallback head when rules/appearance tables are absent must not mark cacheable,
        // and cache_gen must advance cleanly across game_gate module edges.
        let mut hbuf = [0u8; 32];
        let mut cacheable = 1u8;
        let hlen = unsafe { cxrs_anim_rig_head(5, hbuf.as_mut_ptr(), hbuf.len(), &mut cacheable) };
        assert_eq!(&hbuf[..hlen], b"head_g");
        assert_eq!(cacheable, 0);

        let g0 = cxrs_anim_rig_cache_gen();
        cx_host::runtime::game_gate::set_in_module(true);
        let g1 = cxrs_anim_rig_cache_gen();
        assert!(g1 > g0);
        cx_host::runtime::game_gate::set_in_module(false);
        let g2 = cxrs_anim_rig_cache_gen();
        assert!(g2 > g1);
    }

    #[test]
    fn anim_p13_ffi_legs_and_4b_roundtrip() {
        let mut info = LegLayoutInfo::default();
        unsafe { cxrs_anim_legs_layout_info(&mut info) };
        assert!(info.leg_frame_size > 0 && info.leg_state_size > 0 && info.leg_pose_size > 0);

        let mut gait = GaitClipData::default();
        unsafe { cxrs_anim_gait_clip_synthetic(0.85, 0.08, 1.5, 0.12, &mut gait) };
        assert_eq!(gait.verdict, 0);
        assert_eq!(unsafe { cxrs_anim_gait_clip_contact(&gait, 1, 0.3) }, 1);
        assert!(unsafe { cxrs_anim_gait_clip_swing(&gait, 1, 0.8) } < 0.6);

        let mut s = LegState::default();
        let f = LegFrame {
            dt: 1.0 / 60.0,
            scale: 1.0,
            facing: [0.0, 0.0, 0.0, 1.0],
            fwd_h: [0.0, 1.0, 0.0],
            right: [1.0, 0.0, 0.0],
            ..LegFrame::default()
        };
        let mut p = LegPose::default();
        unsafe { cxrs_anim_legs_step(&mut s, &f, &mut p) };
        assert_eq!(s.seen, 1);

        let mut ptr = core::ptr::null_mut();
        let mut len = 0usize;
        unsafe { cxrs_anim_stride_warp_period(10, 2, 1, &mut ptr, &mut len) };
        assert!(!ptr.is_null() && len > 0);
        unsafe { cxrs_anim_free_bytes(ptr, len) };
    }

    #[test]
    fn anim_p13_ffi_pose_and_motion() {
        assert_eq!(cxrs_anim_pose_armed(), 0);
        assert_eq!(
            unsafe {
                cxrs_anim_pose_init(core::ptr::null_mut(), core::ptr::null_mut(), 0, core::ptr::null())
            },
            0
        );
        assert_eq!(cxrs_anim_pose_db_before(1, 1.0 / 60.0), 0);
        assert_eq!(cxrs_anim_pose_db_after(1, 1.0 / 60.0), 0);
        assert_eq!(cxrs_anim_pose_swaps(0), 0);
        cxrs_anim_pose_kick(0, 1.0, 0.0, 0.0, 0.1);
        assert_eq!(cxrs_anim_pose_gob_of(0), 0);

        let mut rep_len = 0usize;
        let rep_ptr = unsafe { cxrs_anim_pose_report(&mut rep_len) };
        let rep_bytes = unsafe { core::slice::from_raw_parts(rep_ptr, rep_len) };
        assert_eq!(rep_bytes, b"pose layer unhooked");

        let mut stats_ptr = core::ptr::null_mut();
        let mut stats_len = 0usize;
        unsafe { cxrs_anim_pose_stats(10, 2, 1, &mut stats_ptr, &mut stats_len) };
        assert!(stats_ptr.is_null());
        assert_eq!(stats_len, 0);

        let vtbl = PoseDbVtable::default();
        assert_eq!(core::mem::size_of_val(&vtbl), 25 * core::mem::size_of::<usize>());

        let moved = [0.0f32, 0.05, 0.0];
        let fwd_h = [0.0f32, 1.0, 0.0];
        let (mut speed, mut accel, mut yaw, mut yaw_rate, mut slope, mut path_rate, mut travel_yaw) =
            (0.0f32, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
        let mut travel_known = 0u8;
        let mut vel = [0.0f32; 2];
        for _ in 0..30 {
            unsafe {
                cxrs_anim_pose_motion(
                    moved.as_ptr(),
                    fwd_h.as_ptr(),
                    0,
                    1.0 / 60.0,
                    &mut speed,
                    &mut accel,
                    &mut yaw,
                    &mut yaw_rate,
                    &mut slope,
                    &mut path_rate,
                    &mut travel_yaw,
                    &mut travel_known,
                    vel.as_mut_ptr(),
                );
            }
        }
        assert!(speed > 2.5);
        assert_eq!(travel_known, 1);
    }

    #[test]
    fn anim_p13_ffi_rig_cell_null_safe() {
        let mut ptr = 1usize as *mut u8;
        let mut len = 99usize;
        let col = b"MODEL";
        unsafe {
            assert_eq!(
                cxrs_anim_rig_cell(0, 0, col.as_ptr(), col.len(), &mut ptr, &mut len),
                0
            );
            assert!(ptr.is_null());
            assert_eq!(len, 0);

            ptr = 1usize as *mut u8;
            len = 99;
            assert_eq!(
                cxrs_anim_rig_cell(1, 0, core::ptr::null(), 0, &mut ptr, &mut len),
                0
            );
            assert!(ptr.is_null());
            assert_eq!(len, 0);

            assert_eq!(
                cxrs_anim_rig_cell(1, 0, col.as_ptr(), col.len(), core::ptr::null_mut(), core::ptr::null_mut()),
                0
            );
        }
    }

    #[test]
    fn anim_p13_ffi_scene_ray_db_requires_callbacks() {
        unsafe extern "C" fn fake_world() -> isize {
            0x1234
        }
        unsafe extern "C" fn fake_cast(
            _scene: isize,
            _from: *const Vec3,
            _to: *const Vec3,
            _ignore: isize,
            _statics: u8,
            _out_hit: *mut Vec3,
            _out_gob: *mut isize,
        ) -> u8 {
            0
        }
        unsafe extern "C" fn fake_tile(_gob: isize) -> u8 {
            0
        }

        unsafe { cxrs_anim_scene_ray_set_db(0, 0, 0, 0) };
        cxrs_anim_scene_ray_init(1);
        assert_eq!(cxrs_anim_scene_ray_armed(), 0);
        assert_eq!(cxrs_anim_scene_ray_world_scene(), 0);

        let world_addr = fake_world as *const () as usize;
        let cast_addr = fake_cast as *const () as usize;
        let tile_addr = fake_tile as *const () as usize;
        unsafe { cxrs_anim_scene_ray_set_db(1, world_addr, cast_addr, tile_addr) };
        assert_eq!(cxrs_anim_scene_ray_armed(), 1);
        assert_eq!(cxrs_anim_scene_ray_world_scene(), 0x1234);

        unsafe { cxrs_anim_scene_ray_set_db(0, 0, 0, 0) };
        assert_eq!(cxrs_anim_scene_ray_armed(), 0);
    }
}
