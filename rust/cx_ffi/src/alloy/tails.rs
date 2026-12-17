//! Phase 19 Slice 6 (`AlloyTails`) C ABI exports and Miri alignment/aliasing-guard tests for
//! `cx_core::alloy::tails`:
//! - Pass/Pool: `CullPass`, `CasterPass.Stage`, `StageResources`, `StagePool`
//! - Core: `FrameGraph`, `FrameInputs`, `PassRegistry`, `Std140`, `ShaderSource`, `ShaderBinary`,
//!   `TextureSlots`, `ShadowMath`, `SkyMath`, `WorldDepth`
//! - Air/Db: `AirNoise`, `AirScene.*`, `TileBuild.Plan`, `TileBuild.Fade`, `TextFontBake`,
//!   `DbEmitterChannels`, `SeamDraw`
//!
//! All multi-field structs are returned via `*mut Out` out-pointers for Win64 ABI compliance.

use core::mem::size_of;

use cx_core::alloy::tails::*;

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
// 1. CullPass, CasterPass.Stage, StageResources & StagePool
// ===========================================================================

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_cull_encode_hlod(cx: i32, cy: i32, mode: i32) -> f32 {
    cull_encode_hlod(cx, cy, mode)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_cull_decode_hlod(w: f32, out: *mut HlodDecoded) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = cull_decode_hlod(w); }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_cull_pack_src(
    idx_count: i32,
    byte_off: i64,
    base_vertex: i32,
    slot: i32,
    batch: i32,
    batch_start: i32,
    idx_count1: i32,
    byte_off1: i64,
    idx_count2: i32,
    byte_off2: i64,
    out: *mut CullSrcRecPod,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe {
        *out = cull_pack_src_rec(
            idx_count,
            byte_off,
            base_vertex,
            slot,
            batch,
            batch_start,
            idx_count1,
            byte_off1,
            idx_count2,
            byte_off2,
        );
    }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_cull_dispatch_groups(draw_n: u32, group_size: u32) -> u32 {
    cull_dispatch_groups(draw_n, group_size)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_cull_buffer_sizes(
    draw_n: u32,
    group_count: u32,
    sphere_slots: u32,
    out: *mut CullBufferSizes,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = cull_buffer_sizes(draw_n, group_count, sphere_slots); }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_cull_extract_planes(
    vp: *const f32,
    out_planes: *mut CullPlanePod,
) -> u8 {
    if !const_ptr_ok(vp) || !mut_ptr_ok(out_planes) || !ranges_disjoint(vp, 16, out_planes, 6) {
        return 0;
    }
    let m = unsafe { *(vp as *const [f32; 16]) };
    let planes = cull_extract_frustum_planes(&m);
    let dst = unsafe { core::slice::from_raw_parts_mut(out_planes, 6) };
    dst.copy_from_slice(&planes);
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_caster_batch_idle(
    dyn_n: i32,
    group_len: i32,
    sets_mask: i32,
) -> u8 {
    u8::from(caster_stage_batch_idle(dyn_n, group_len, sets_mask))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_caster_use_dyn_src(
    mover_staged: i32,
    total_staged: i32,
    max_dyn: i32,
) -> u8 {
    u8::from(caster_stage_use_dyn_src(mover_staged, total_staged, max_dyn))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_caster_inc_can_append(
    cur_n: i32,
    add_n: i32,
    cur_groups: i32,
    new_groups: i32,
    cur_tail_groups: i32,
    max_casters: i32,
) -> u8 {
    u8::from(caster_stage_inc_can_append(
        cur_n,
        add_n,
        cur_groups,
        new_groups,
        cur_tail_groups,
        max_casters,
    ))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_caster_inc_can_tombstone(
    cur_tombs: i32,
    add_tombs: i32,
    cur_n: i32,
    add_n: i32,
    max_casters: i32,
) -> u8 {
    u8::from(caster_stage_inc_can_tombstone(
        cur_tombs,
        add_tombs,
        cur_n,
        add_n,
        max_casters,
    ))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_caster_copy_dyn_src(
    mover_idx: *const i32,
    mover_count: usize,
    g_at: *const i32,
    g_at_len: usize,
    src: *const CasterSrcRecPod,
    src_len: usize,
    dst: *mut CasterSrcRecPod,
    dst_len: usize,
) -> i32 {
    if dst_len > i32::MAX as usize
        || !ranges_disjoint(dst, dst_len, mover_idx, mover_count)
        || !ranges_disjoint(dst, dst_len, g_at, g_at_len)
        || !ranges_disjoint(dst, dst_len, src, src_len)
    {
        return -1;
    }
    let (Some(ms), Some(ga), Some(ss), Some(ds)) = (
        unsafe { slice_from_raw(mover_idx, mover_count) },
        unsafe { slice_from_raw(g_at, g_at_len) },
        unsafe { slice_from_raw(src, src_len) },
        unsafe { slice_from_raw_mut(dst, dst_len) },
    ) else {
        return -1;
    };
    caster_stage_copy_dyn_src(ms, ga, ss, ds)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_caster_audit_dyn_src(
    src: *const CasterSrcRecPod,
    src_len: usize,
    staged_n: usize,
    dst: *const CasterSrcRecPod,
    dst_len: usize,
    dyn_m: usize,
    out: *mut CasterAuditOut,
) -> u8 {
    if !mut_ptr_ok(out)
        || staged_n > src_len
        || dyn_m > dst_len
        || staged_n > i32::MAX as usize
        || dyn_m > i32::MAX as usize
        || !ranges_disjoint(out, 1, src, src_len)
        || !ranges_disjoint(out, 1, dst, dst_len)
    {
        return 0;
    }
    let (Some(ss), Some(ds)) = (
        unsafe { slice_from_raw(src, src_len) },
        unsafe { slice_from_raw(dst, dst_len) },
    ) else {
        return 0;
    };
    unsafe { *out = caster_stage_audit_dyn_src(ss, staged_n, ds, dyn_m); }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_caster_tally_tex_mask(
    keys: *mut i32,
    keys_len: usize,
    tex: i32,
) -> u8 {
    if keys_len > u32::MAX as usize {
        return 0;
    }
    let Some(ks) = (unsafe { slice_from_raw_mut(keys, keys_len) }) else {
        return 0;
    };
    u8::from(caster_stage_tally_tex_mask(ks, tex))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_caster_event_faces_spheres(
    px: f32,
    py: f32,
    pz: f32,
    far: f32,
    spheres: *const MoverSpherePod,
    sphere_count: usize,
    init_mask: i32,
) -> i32 {
    let Some(sp) = (unsafe { slice_from_raw(spheres, sphere_count) }) else {
        return init_mask & 0x3F;
    };
    caster_stage_event_faces_spheres([px, py, pz], far, sp, init_mask)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_caster_event_faces_indexed(
    px: f32,
    py: f32,
    pz: f32,
    far: f32,
    indices: *const i32,
    idx_len: usize,
    start: usize,
    live_cx: *const f32,
    live_cy: *const f32,
    live_cz: *const f32,
    live_r: *const f32,
    live_len: usize,
    init_mask: i32,
) -> i32 {
    let (Some(ix), Some(cx), Some(cy), Some(cz), Some(r)) = (
        unsafe { slice_from_raw(indices, idx_len) },
        unsafe { slice_from_raw(live_cx, live_len) },
        unsafe { slice_from_raw(live_cy, live_len) },
        unsafe { slice_from_raw(live_cz, live_len) },
        unsafe { slice_from_raw(live_r, live_len) },
    ) else {
        return init_mask & 0x3F;
    };
    caster_stage_event_faces_indexed([px, py, pz], far, ix, start, cx, cy, cz, r, init_mask)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_caster_event_faces_raw(
    px: f32,
    py: f32,
    pz: f32,
    far: f32,
    cx: *const f32,
    cy: *const f32,
    cz: *const f32,
    r: *const f32,
    len: usize,
    init_mask: i32,
) -> i32 {
    let (Some(scx), Some(scy), Some(scz), Some(sr)) = (
        unsafe { slice_from_raw(cx, len) },
        unsafe { slice_from_raw(cy, len) },
        unsafe { slice_from_raw(cz, len) },
        unsafe { slice_from_raw(r, len) },
    ) else {
        return init_mask & 0x3F;
    };
    caster_stage_event_faces_raw([px, py, pz], far, scx, scy, scz, sr, init_mask)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_caster_moving_event_in_fit(
    cx: f32,
    cy: f32,
    cz: f32,
    dx: f32,
    dy: f32,
    dz: f32,
    radius: f32,
    margin: f32,
    spheres: *const MoverSpherePod,
    sphere_count: usize,
) -> u8 {
    let Some(sp) = (unsafe { slice_from_raw(spheres, sphere_count) }) else {
        return 0;
    };
    u8::from(caster_stage_moving_event_in_fit([cx, cy, cz], [dx, dy, dz], radius, margin, sp))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_stage_res_fits(stage_len: usize) -> u8 {
    u8::from(stage_res_fits(stage_len))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_stage_res_gap(last_frame: i32, now_frame: i32) -> u8 {
    u8::from(stage_res_gap(last_frame, now_frame))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_stage_res_fog_fresh(ran_frame: i32, frame_seq: i32) -> u8 {
    u8::from(stage_res_fog_fresh(ran_frame, frame_seq))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_stage_res_alloc_units(
    next_unit: u32,
    image_count: u32,
    history_count: u32,
    unit_limit: i32,
    out_next: *mut u32,
) -> u8 {
    if !mut_ptr_ok(out_next) {
        return 0;
    }
    match stage_res_alloc_units(next_unit, image_count, history_count, unit_limit) {
        Some(n) => {
            unsafe { *out_next = n; }
            1
        }
        None => 0,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_stage_res_plain_token(s: *const u8, len: usize) -> u8 {
    let Some(bs) = (unsafe { checked_bytes(s, len) }) else {
        return 0;
    };
    u8::from(stage_res_plain_token(bs))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_stage_res_is_ident(s: *const u8, len: usize) -> u8 {
    let Some(bs) = (unsafe { checked_bytes(s, len) }) else {
        return 0;
    };
    u8::from(stage_res_is_ident(bs))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_stage_res_parse_bounded_dec(
    s: *const u8,
    len: usize,
    min_v: i32,
    max_v: i32,
) -> i32 {
    if min_v < 0 || max_v < min_v || max_v > 1_000_000 {
        return -1;
    }
    let Some(bs) = (unsafe { checked_bytes(s, len) }) else {
        return -1;
    };
    stage_res_parse_bounded_dec(bs, min_v, max_v)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_stage_res_parse_format(
    s: *const u8,
    len: usize,
    out: *mut StageResFormatOut,
) -> u8 {
    if !mut_ptr_ok(out) || !ranges_disjoint(out, 1, s, len) {
        return 0;
    }
    let Some(bs) = (unsafe { checked_bytes(s, len) }) else {
        return 0;
    };
    let f = stage_res_parse_format(bs);
    unsafe { *out = f; }
    u8::from(f.bpp != 0)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_stage_pool_clamp_chunks(
    requested: i32,
    processor_count: i32,
) -> i32 {
    stage_pool_clamp_chunks(requested, processor_count)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_stage_pool_chunk_range(
    total: i32,
    worker: i32,
    chunks: i32,
    out: *mut StagePoolRangeOut,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = stage_pool_chunk_range(total, worker, chunks); }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_stage_ring_grow_cap(
    cur: i32,
    need: i32,
    max_cap: i32,
) -> i32 {
    if max_cap < 1 {
        return 1;
    }
    stage_ring_grow_cap(cur, need, max_cap)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_stage_pool_deadline_ticks(
    now: i64,
    freq: i64,
    limit_us: i64,
) -> i64 {
    stage_pool_deadline_ticks(now, freq, limit_us)
}

// ===========================================================================
// 2. Core (FrameGraph, FrameInputs, PassRegistry, Std140, Shader*, Slots, Math)
// ===========================================================================

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_frame_graph_validate(
    pass_ids: *const u8,
    brackets: *const u8,
    len: usize,
    expected_passes: usize,
    expected_phases: i32,
    post_process_id: u8,
    post_stack_id: u8,
    out: *mut FrameGraphCheckOut,
) -> u8 {
    if !mut_ptr_ok(out)
        || !ranges_disjoint(out, 1, pass_ids, len)
        || !ranges_disjoint(out, 1, brackets, len)
    {
        return 0;
    }
    let (Some(ps), Some(bs)) = (
        unsafe { checked_bytes(pass_ids, len) },
        unsafe { checked_bytes(brackets, len) },
    ) else {
        return 0;
    };
    unsafe {
        *out = frame_graph_validate(
            ps,
            bs,
            expected_passes,
            expected_phases,
            post_process_id,
            post_stack_id,
        );
    }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_frame_inputs_next_cap(cur: i32, need: i32) -> i32 {
    frame_inputs_next_cap(cur, need)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_pass_registry_can_register(
    is_sealed: u8,
    count: i32,
    max_passes: i32,
) -> u8 {
    u8::from(pass_registry_can_register(is_sealed != 0, count, max_passes))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_std140_block_bytes(struct_size: i32) -> i32 {
    std140_block_bytes(struct_size)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_std140_member_offset(
    body: *const u8,
    body_len: usize,
    name: *const u8,
    name_len: usize,
    scalar_layout: u8,
    out: *mut Std140OffsetOut,
) -> u8 {
    if !mut_ptr_ok(out)
        || !ranges_disjoint(out, 1, body, body_len)
        || !ranges_disjoint(out, 1, name, name_len)
    {
        return 0;
    }
    let (Some(bs), Some(ns)) = (
        unsafe { checked_bytes(body, body_len) },
        unsafe { checked_bytes(name, name_len) },
    ) else {
        return 0;
    };
    unsafe { *out = std140_member_offset(bs, ns, scalar_layout != 0); }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_shader_budget_take_expansion(
    expansions: *mut i32,
    exceeded: *mut u8,
) -> u8 {
    if !mut_ptr_ok(expansions) || !mut_ptr_ok(exceeded) || !ranges_disjoint(expansions, 1, exceeded, 1) {
        return 0;
    }
    let cur = unsafe { *expansions };
    let ex = unsafe { *exceeded != 0 };
    let (next, ok) = shader_budget_take_expansion(cur, ex);
    unsafe {
        *expansions = next;
        if !ok {
            *exceeded = 1;
        }
    }
    u8::from(ok)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_shader_budget_take_chars(
    chars: *mut i32,
    count: i32,
    exceeded: *mut u8,
) -> u8 {
    if !mut_ptr_ok(chars) || !mut_ptr_ok(exceeded) || !ranges_disjoint(chars, 1, exceeded, 1) {
        return 0;
    }
    let cur = unsafe { *chars };
    let ex = unsafe { *exceeded != 0 };
    let (next, ok) = shader_budget_take_chars(cur, count, ex);
    unsafe {
        *chars = next;
        if !ok {
            *exceeded = 1;
        }
    }
    u8::from(ok)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_shader_parse_include_line(
    line: *const u8,
    len: usize,
    out: *mut ShaderSliceBoundsOut,
) -> u8 {
    if !mut_ptr_ok(out) || len > i32::MAX as usize || !ranges_disjoint(out, 1, line, len) {
        return 0;
    }
    let Some(bs) = (unsafe { checked_bytes(line, len) }) else {
        return 0;
    };
    unsafe { *out = shader_parse_include_line(bs); }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_shader_is_valid_embedded_name(
    name: *const u8,
    len: usize,
) -> u8 {
    let Some(bs) = (unsafe { checked_bytes(name, len) }) else {
        return 0;
    };
    u8::from(shader_is_valid_embedded_name(bs))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_spirv_is_module(bytes: *const u8, len: usize) -> u8 {
    let Some(bs) = (unsafe { checked_bytes(bytes, len) }) else {
        return 0;
    };
    u8::from(spirv_is_module(bs))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_spirv_validate(
    bytes: *const u8,
    len: usize,
    stage: u8,
    out: *mut SpirvValidateOut,
) -> u8 {
    if !mut_ptr_ok(out) || len > i32::MAX as usize || !ranges_disjoint(out, 1, bytes, len) {
        return 0;
    }
    let Some(bs) = (unsafe { checked_bytes(bytes, len) }) else {
        return 0;
    };
    let model = spirv_exec_model_for_stage(stage);
    unsafe { *out = spirv_validate_module(bs, model); }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_tex_slots_check_contract() -> u8 {
    u8::from(tex_slots_check_contract())
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_tex_slots_find_collision(
    units: *const u32,
    name_hashes: *const u64,
    len: usize,
) -> i32 {
    if len > i32::MAX as usize {
        return -1;
    }
    let (Some(us), Some(hs)) = (
        unsafe { slice_from_raw(units, len) },
        unsafe { slice_from_raw(name_hashes, len) },
    ) else {
        return -1;
    };
    tex_slots_find_collision(us, hs)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_shadow_cascade_radius(
    i: i32,
    count: i32,
    max_dist: f32,
) -> f32 {
    shadow_cascade_radius(i, count, max_dist)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_shadow_sun_penumbra_scale(
    angle_deg: f32,
    map_size: i32,
) -> f32 {
    shadow_sun_penumbra_scale(angle_deg, map_size)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_shadow_latch_up_x(
    up_x: u8,
    dx: f32,
    dy: f32,
    dz: f32,
) -> u8 {
    u8::from(shadow_latch_up_x(up_x != 0, [dx, dy, dz]))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_shadow_normalize_dir(
    vx: f32,
    vy: f32,
    vz: f32,
    out_xyz: *mut f32,
) -> u8 {
    if !mut_ptr_ok(out_xyz) {
        return 0;
    }
    let n = shadow_normalize_dir([vx, vy, vz]);
    unsafe { *(out_xyz as *mut [f32; 3]) = n; }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_shadow_perp_up(
    dx: f32,
    dy: f32,
    dz: f32,
    out_xyz: *mut f32,
) -> u8 {
    if !mut_ptr_ok(out_xyz) {
        return 0;
    }
    let u = shadow_perpendicular_up([dx, dy, dz]);
    unsafe { *(out_xyz as *mut [f32; 3]) = u; }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_shadow_directional_vp(
    ldx: f32,
    ldy: f32,
    ldz: f32,
    cx: f32,
    cy: f32,
    cz: f32,
    radius: f32,
    upstream_margin: f32,
    map_size: i32,
    up_x_mode: i8,
    out_m16: *mut f32,
) -> u8 {
    if !mut_ptr_ok(out_m16) {
        return 0;
    }
    let m = shadow_directional_vp([ldx, ldy, ldz], [cx, cy, cz], radius, upstream_margin, map_size, up_x_mode);
    unsafe { *(out_m16 as *mut [f32; 16]) = m; }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_shadow_point_face_vp(
    lx: f32,
    ly: f32,
    lz: f32,
    face: i32,
    near: f32,
    far: f32,
    out_m16: *mut f32,
) -> u8 {
    if !mut_ptr_ok(out_m16) {
        return 0;
    }
    let m = shadow_point_face_vp([lx, ly, lz], face, near, far);
    unsafe { *(out_m16 as *mut [f32; 16]) = m; }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_shadow_cube_face_view(
    ex: f32,
    ey: f32,
    ez: f32,
    face: i32,
    out_m16: *mut f32,
) -> u8 {
    if !mut_ptr_ok(out_m16) {
        return 0;
    }
    let m = shadow_cube_face_view([ex, ey, ez], face);
    unsafe { *(out_m16 as *mut [f32; 16]) = m; }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_shadow_cube_face_fwd(face: i32, out_xyz: *mut f32) -> u8 {
    if !mut_ptr_ok(out_xyz) {
        return 0;
    }
    let (fwd, _) = shadow_cube_face_basis(face);
    unsafe { *(out_xyz as *mut [f32; 3]) = fwd; }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_shadow_linearize_face_depth(
    sd: f32,
    near: f32,
    far: f32,
) -> f32 {
    shadow_linearize_face_depth(sd, near, far)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_shadow_sphere_in_frustum(
    px: f32,
    py: f32,
    pz: f32,
    r: f32,
    cx: f32,
    cy: f32,
    cz: f32,
    lx: f32,
    ly: f32,
    lz: f32,
    fovy: f32,
    aspect: f32,
    near: f32,
    far: f32,
) -> u8 {
    u8::from(shadow_sphere_in_frustum(
        [px, py, pz],
        r,
        [cx, cy, cz],
        [lx, ly, lz],
        fovy,
        aspect,
        near,
        far,
    ))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_shadow_receiver_planes(
    cx: f32,
    cy: f32,
    cz: f32,
    fx: f32,
    fy: f32,
    fz: f32,
    fovy: f32,
    aspect: f32,
    near: f32,
    far: f32,
    slack: f32,
    out_planes: *mut CullPlanePod,
) -> u8 {
    if !mut_ptr_ok(out_planes) {
        return 0;
    }
    let pl = shadow_receiver_planes([cx, cy, cz], [fx, fy, fz], fovy, aspect, near, far, slack);
    let dst = unsafe { core::slice::from_raw_parts_mut(out_planes, 6) };
    dst.copy_from_slice(&pl);
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_shadow_reaches(
    planes: *const CullPlanePod,
    p0x: f32,
    p0y: f32,
    p0z: f32,
    r0: f32,
    p1x: f32,
    p1y: f32,
    p1z: f32,
    r1: f32,
) -> u8 {
    if !const_ptr_ok(planes) {
        return 1;
    }
    let pl = unsafe { *(planes as *const [CullPlanePod; 6]) };
    u8::from(shadow_reaches(&pl, [p0x, p0y, p0z], r0, [p1x, p1y, p1z], r1))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_shadow_sun_reaches(
    planes: *const CullPlanePod,
    cx: f32,
    cy: f32,
    cz: f32,
    r: f32,
    dx: f32,
    dy: f32,
    dz: f32,
    fx: f32,
    fy: f32,
    fz: f32,
    along: f32,
) -> u8 {
    if !const_ptr_ok(planes) {
        return 1;
    }
    let pl = unsafe { *(planes as *const [CullPlanePod; 6]) };
    u8::from(shadow_sun_reaches(&pl, [cx, cy, cz], r, [dx, dy, dz], [fx, fy, fz], along))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_shadow_cube_reaches(
    planes: *const CullPlanePod,
    cx: f32,
    cy: f32,
    cz: f32,
    r: f32,
    lx: f32,
    ly: f32,
    lz: f32,
    reach: f32,
) -> u8 {
    if !const_ptr_ok(planes) {
        return 1;
    }
    let pl = unsafe { *(planes as *const [CullPlanePod; 6]) };
    u8::from(shadow_cube_reaches(&pl, [cx, cy, cz], r, [lx, ly, lz], reach))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_shadow_camera_ground_focus(
    cx: f32,
    cy: f32,
    cz: f32,
    qx: f32,
    qy: f32,
    qz: f32,
    qw: f32,
    dist: f32,
    out_xyz: *mut f32,
) -> u8 {
    if !mut_ptr_ok(out_xyz) {
        return 0;
    }
    let f = shadow_camera_ground_focus([cx, cy, cz], [qx, qy, qz, qw], dist);
    unsafe { *(out_xyz as *mut [f32; 3]) = f; }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_shadow_world_to_ndc(
    vp: *const f32,
    wx: f32,
    wy: f32,
    wz: f32,
    out_xyz: *mut f32,
) -> u8 {
    if !const_ptr_ok(vp) || !mut_ptr_ok(out_xyz) || !ranges_disjoint(vp, 16, out_xyz, 3) {
        return 0;
    }
    let m = unsafe { *(vp as *const [f32; 16]) };
    let r = shadow_world_to_light_ndc(&m, [wx, wy, wz]);
    unsafe { *(out_xyz as *mut [f32; 3]) = r; }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_sky_radius(k: i32, range_m: f32) -> f32 {
    sky_radius(k, range_m)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_sky_dir(j: i32, out_xy: *mut f32) -> u8 {
    if !mut_ptr_ok(out_xy) {
        return 0;
    }
    let d = sky_dir(j);
    unsafe { *(out_xy as *mut [f32; 2]) = d; }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_sky_openness(
    z: f32,
    heights: *const f32,
    len: usize,
    range_m: f32,
) -> f32 {
    let Some(hs) = (unsafe { slice_from_raw(heights, len) }) else {
        return 1.0;
    };
    sky_openness(z, hs, range_m)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_sky_term(
    dz: f32,
    open: f32,
    strength: f32,
    step_m: f32,
    cover_m: f32,
    rise_m: f32,
) -> f32 {
    sky_term(dz, open, strength, step_m, cover_m, rise_m)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_sky_fit(
    extent_x: f32,
    extent_y: f32,
    map_size: i32,
    pad_m: f32,
    out: *mut SkyFitOut,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = sky_fit(extent_x, extent_y, map_size, pad_m); }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_sky_uv(
    vp: *const f32,
    px: f32,
    py: f32,
    pz: f32,
    out_xy: *mut f32,
) -> u8 {
    if !const_ptr_ok(vp) || !mut_ptr_ok(out_xy) || !ranges_disjoint(vp, 16, out_xy, 2) {
        return 0;
    }
    let m = unsafe { *(vp as *const [f32; 16]) };
    let uv = sky_uv(&m, [px, py, pz]);
    unsafe { *(out_xy as *mut [f32; 2]) = uv; }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_world_depth_decode(
    near: f32,
    far: f32,
    out: *mut WorldDepthDecodeOut,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = world_depth_decode(near, far); }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_world_depth_fold(gl: *const f32, out: *mut f32) -> u8 {
    if !const_ptr_ok(gl) || !mut_ptr_ok(out) || !ranges_disjoint(gl, 16, out, 16) {
        return 0;
    }
    let m = unsafe { *(gl as *const [f32; 16]) };
    unsafe { *(out as *mut [f32; 16]) = world_depth_fold(&m); }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_world_depth_unfold(folded: *const f32, out: *mut f32) -> u8 {
    if !const_ptr_ok(folded) || !mut_ptr_ok(out) || !ranges_disjoint(folded, 16, out, 16) {
        return 0;
    }
    let m = unsafe { *(folded as *const [f32; 16]) };
    unsafe { *(out as *mut [f32; 16]) = world_depth_unfold(&m); }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_world_depth_fold_gl(gl: *const f32, out: *mut f32) -> u8 {
    if !const_ptr_ok(gl) || !mut_ptr_ok(out) || !ranges_disjoint(gl, 16, out, 16) {
        return 0;
    }
    let m = unsafe { *(gl as *const [f32; 16]) };
    unsafe { *(out as *mut [f32; 16]) = world_depth_fold_gl(&m); }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_world_depth_pull(near: f32, far: f32) -> f32 {
    world_depth_pull(near, far)
}

// ===========================================================================
// 3. AirNoise, AirScene.*, TileBuild.*, TextFontBake, DbEmitterChannels, SeamDraw
// ===========================================================================

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_air_noise_build_all(
    out_r: *mut u8,
    r_len: usize,
    out_g: *mut u8,
    g_len: usize,
    out_rg: *mut u8,
    rg_len: usize,
) -> u8 {
    if !ranges_disjoint(out_r, r_len, out_g, g_len)
        || !ranges_disjoint(out_r, r_len, out_rg, rg_len)
        || !ranges_disjoint(out_g, g_len, out_rg, rg_len)
    {
        return 0;
    }
    let (Some(sr), Some(sg), Some(srg)) = (
        unsafe { checked_bytes_mut(out_r, r_len) },
        unsafe { checked_bytes_mut(out_g, g_len) },
        unsafe { checked_bytes_mut(out_rg, rg_len) },
    ) else {
        return 0;
    };
    u8::from(air_noise_build_all(sr, sg, srg))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_air_noise_sample(
    field: *const u8,
    len: usize,
    u: f32,
    v: f32,
    w: f32,
) -> f32 {
    let Some(sf) = (unsafe { checked_bytes(field, len) }) else {
        return 0.0;
    };
    air_noise_sample(sf, u, v, w)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_air_step_wind_wave(
    w: *mut AirWindWavePod,
    dt: f32,
    wind_x: f32,
    wind_y: f32,
    active: u8,
    front_live: u8,
    front_strength: f32,
) -> u8 {
    if !mut_ptr_ok(w) {
        return 0;
    }
    air_step_wind_wave(
        unsafe { &mut *w },
        dt,
        wind_x,
        wind_y,
        active != 0,
        front_live != 0,
        front_strength,
    );
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_air_wave_surge_raw(
    amp: f32,
    dir_x: f32,
    dir_y: f32,
    phase: f32,
    x: f32,
    y: f32,
    gust_mask: f32,
) -> f32 {
    air_wave_surge_raw(amp, dir_x, dir_y, phase, x, y, gust_mask)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_air_grid_shift_f32(
    a: *mut f32,
    len: usize,
    dx: i32,
    dy: i32,
    none: f32,
) -> u8 {
    let Some(sa) = (unsafe { slice_from_raw_mut(a, len) }) else {
        return 0;
    };
    air_grid_shift_f32(sa, dx, dy, none);
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_air_lay_mist_rest(
    floor: *const f32,
    wet: *const u8,
    spare: *mut f32,
    mist_rest: *mut f32,
    len: usize,
    fx0: i32,
    fx1: i32,
    fy0: i32,
    fy1: i32,
    swamp: u8,
    hold: f32,
    out_box: *mut AirGridBoxOut,
) -> u8 {
    if !mut_ptr_ok(out_box)
        || !ranges_disjoint(spare, len, floor, len)
        || !ranges_disjoint(spare, len, wet, len)
        || !ranges_disjoint(spare, len, mist_rest, len)
        || !ranges_disjoint(mist_rest, len, floor, len)
        || !ranges_disjoint(mist_rest, len, wet, len)
        || !ranges_disjoint(out_box, 1, spare, len)
        || !ranges_disjoint(out_box, 1, mist_rest, len)
    {
        return 0;
    }
    let (Some(fl), Some(wt), Some(sp), Some(mr)) = (
        unsafe { slice_from_raw(floor, len) },
        unsafe { checked_bytes(wet, len) },
        unsafe { slice_from_raw_mut(spare, len) },
        unsafe { slice_from_raw_mut(mist_rest, len) },
    ) else {
        return 0;
    };
    unsafe {
        *out_box = air_lay_mist_rest(fl, wt, sp, mr, fx0, fx1, fy0, fy1, swamp != 0, hold);
    }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_air_carry_mist(
    floor: *const f32,
    from: *const f32,
    to: *mut f32,
    len: usize,
    fx0: i32,
    fx1: i32,
    fy0: i32,
    fy1: i32,
    mx0: i32,
    mx1: i32,
    my0: i32,
    my1: i32,
    by_x: f32,
    by_y: f32,
    out_box: *mut AirGridBoxOut,
) -> u8 {
    if !mut_ptr_ok(out_box)
        || !ranges_disjoint(to, len, floor, len)
        || !ranges_disjoint(to, len, from, len)
        || !ranges_disjoint(out_box, 1, to, len)
    {
        return 0;
    }
    let (Some(fl), Some(fr), Some(st)) = (
        unsafe { slice_from_raw(floor, len) },
        unsafe { slice_from_raw(from, len) },
        unsafe { slice_from_raw_mut(to, len) },
    ) else {
        return 0;
    };
    unsafe {
        *out_box = air_carry_mist(fl, fr, st, fx0, fx1, fy0, fy1, mx0, mx1, my0, my1, by_x, by_y);
    }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_air_step_dusk(
    dusk: f32,
    target_full: u8,
    dt: f32,
) -> f32 {
    air_step_dusk(dusk, target_full != 0, dt)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_air_mist_shown(
    mist_on: u8,
    dusk: f32,
    mist: f32,
    gap: f32,
    laid: f32,
    source_depth: f32,
) -> f32 {
    air_mist_shown(mist_on != 0, dusk, mist, gap, laid, source_depth)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_air_wrap_span(v: f32, min_v: f32, span: f32) -> f32 {
    air_wrap_span(v, min_v, span)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_air_edge_fade(
    px: f32,
    py: f32,
    feet_x: f32,
    feet_y: f32,
    half: f32,
    edge: f32,
) -> f32 {
    air_edge_fade(px, py, feet_x, feet_y, half, edge)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_air_seed_pollen(
    feet_x: f32,
    feet_y: f32,
    clock: f32,
    laid: u8,
    ox: i32,
    oy: i32,
    floor: *const f32,
    floor_len: usize,
    pos: *mut [f32; 3],
    vel: *mut [f32; 3],
    kick: *mut [f32; 3],
    spin: *mut f32,
    phase: *mut [f32; 3],
    rate: *mut [f32; 3],
    dark: *mut u8,
    births: *mut u32,
    born: *mut f32,
    home_up: *mut f32,
    n: usize,
) -> u8 {
    if !ranges_disjoint(pos, n, vel, n)
        || !ranges_disjoint(pos, n, kick, n)
        || !ranges_disjoint(vel, n, kick, n)
        || !ranges_disjoint(phase, n, rate, n)
        || !ranges_disjoint(pos, n, phase, n)
        || !ranges_disjoint(pos, n, rate, n)
        || !ranges_disjoint(spin, n, born, n)
        || !ranges_disjoint(spin, n, home_up, n)
        || !ranges_disjoint(born, n, home_up, n)
        || !ranges_disjoint(pos, n, floor, floor_len)
        || !ranges_disjoint(vel, n, floor, floor_len)
        || !ranges_disjoint(kick, n, floor, floor_len)
    {
        return 0;
    }
    let (
        Some(fl),
        Some(sp),
        Some(sv),
        Some(sk),
        Some(ss),
        Some(sph),
        Some(sr),
        Some(sd),
        Some(sbi),
        Some(sbo),
        Some(shu),
    ) = (
        unsafe { slice_from_raw(floor, floor_len) },
        unsafe { slice_from_raw_mut(pos, n) },
        unsafe { slice_from_raw_mut(vel, n) },
        unsafe { slice_from_raw_mut(kick, n) },
        unsafe { slice_from_raw_mut(spin, n) },
        unsafe { slice_from_raw_mut(phase, n) },
        unsafe { slice_from_raw_mut(rate, n) },
        unsafe { checked_bytes_mut(dark, n) },
        unsafe { slice_from_raw_mut(births, n) },
        unsafe { slice_from_raw_mut(born, n) },
        unsafe { slice_from_raw_mut(home_up, n) },
    ) else {
        return 0;
    };
    air_seed_pollen(feet_x, feet_y, clock, laid != 0, ox, oy, fl, sp, sv, sk, ss, sph, sr, sd, sbi, sbo, shu);
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_air_step_pollen(
    params: *const AirGrainStepParams,
    floor: *const f32,
    floor_len: usize,
    gust_masks: *const f32,
    gust_len: usize,
    pos: *mut [f32; 3],
    vel: *mut [f32; 3],
    kick: *mut [f32; 3],
    spin: *const f32,
    phase: *const [f32; 3],
    rate: *const [f32; 3],
    dark: *mut u8,
    home_up: *const f32,
    n: usize,
) -> u8 {
    if !const_ptr_ok(params)
        || !ranges_disjoint(pos, n, vel, n)
        || !ranges_disjoint(pos, n, kick, n)
        || !ranges_disjoint(vel, n, kick, n)
        || !ranges_disjoint(pos, n, phase, n)
        || !ranges_disjoint(pos, n, rate, n)
        || !ranges_disjoint(pos, n, floor, floor_len)
        || !ranges_disjoint(vel, n, floor, floor_len)
        || !ranges_disjoint(kick, n, floor, floor_len)
        || !ranges_disjoint(dark, n, floor, floor_len)
    {
        return 0;
    }
    let gm = if gust_masks.is_null() || gust_len == 0 {
        None
    } else {
        let Some(s) = (unsafe { slice_from_raw(gust_masks, gust_len) }) else {
            return 0;
        };
        Some(s)
    };
    let (Some(fl), Some(sp), Some(sv), Some(sk), Some(ss), Some(sph), Some(sr), Some(sd), Some(shu)) = (
        unsafe { slice_from_raw(floor, floor_len) },
        unsafe { slice_from_raw_mut(pos, n) },
        unsafe { slice_from_raw_mut(vel, n) },
        unsafe { slice_from_raw_mut(kick, n) },
        unsafe { slice_from_raw(spin, n) },
        unsafe { slice_from_raw(phase, n) },
        unsafe { slice_from_raw(rate, n) },
        unsafe { checked_bytes_mut(dark, n) },
        unsafe { slice_from_raw(home_up, n) },
    ) else {
        return 0;
    };
    air_step_pollen(unsafe { &*params }, fl, gm, sp, sv, sk, ss, sph, sr, sd, shu);
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_air_pack_pollen(
    clock: f32,
    feet_x: f32,
    feet_y: f32,
    pos: *const [f32; 3],
    dark: *const u8,
    born: *const f32,
    src_n: usize,
    into: *mut [f32; 4],
    into_len: usize,
) -> i32 {
    if !ranges_disjoint(into, into_len, pos, src_n)
        || !ranges_disjoint(into, into_len, dark, src_n)
        || !ranges_disjoint(into, into_len, born, src_n)
    {
        return 0;
    }
    let (Some(sp), Some(sd), Some(sb), Some(si)) = (
        unsafe { slice_from_raw(pos, src_n) },
        unsafe { checked_bytes(dark, src_n) },
        unsafe { slice_from_raw(born, src_n) },
        unsafe { slice_from_raw_mut(into, into_len) },
    ) else {
        return 0;
    };
    air_pack_pollen(clock, feet_x, feet_y, sp, sd, sb, si)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_air_seed_ambient(
    layer: u8,
    feet_x: f32,
    feet_y: f32,
    clock: f32,
    laid: u8,
    indoors: u8,
    night: u8,
    ox: i32,
    oy: i32,
    dark_w: i32,
    dark_h: i32,
    dark_outside: u8,
    dark_rows: *const i32,
    dark_rows_len: usize,
    floor: *const f32,
    floor_len: usize,
    pos: *mut [f32; 3],
    vel: *mut [f32; 3],
    kick: *mut [f32; 3],
    spin: *mut f32,
    phase: *mut [f32; 3],
    rate: *mut [f32; 3],
    dark: *mut u8,
    births: *mut u32,
    born: *mut f32,
    home_up: *mut f32,
    variant: *mut u8,
    n: usize,
) -> u8 {
    if !ranges_disjoint(pos, n, vel, n)
        || !ranges_disjoint(pos, n, kick, n)
        || !ranges_disjoint(vel, n, kick, n)
        || !ranges_disjoint(phase, n, rate, n)
        || !ranges_disjoint(dark, n, variant, n)
        || !ranges_disjoint(spin, n, born, n)
        || !ranges_disjoint(born, n, home_up, n)
        || !ranges_disjoint(spin, n, home_up, n)
    {
        return 0;
    }
    let (
        Some(dr),
        Some(fl),
        Some(sp),
        Some(sv),
        Some(sk),
        Some(ss),
        Some(sph),
        Some(sr),
        Some(sd),
        Some(sbi),
        Some(sbo),
        Some(shu),
        Some(svar),
    ) = (
        unsafe { slice_from_raw(dark_rows, dark_rows_len) },
        unsafe { slice_from_raw(floor, floor_len) },
        unsafe { slice_from_raw_mut(pos, n) },
        unsafe { slice_from_raw_mut(vel, n) },
        unsafe { slice_from_raw_mut(kick, n) },
        unsafe { slice_from_raw_mut(spin, n) },
        unsafe { slice_from_raw_mut(phase, n) },
        unsafe { slice_from_raw_mut(rate, n) },
        unsafe { checked_bytes_mut(dark, n) },
        unsafe { slice_from_raw_mut(births, n) },
        unsafe { slice_from_raw_mut(born, n) },
        unsafe { slice_from_raw_mut(home_up, n) },
        unsafe { checked_bytes_mut(variant, n) },
    ) else {
        return 0;
    };
    air_seed_ambient(
        layer,
        feet_x,
        feet_y,
        clock,
        laid != 0,
        indoors != 0,
        night != 0,
        ox,
        oy,
        dark_w,
        dark_h,
        dark_outside != 0,
        dr,
        fl,
        sp,
        sv,
        sk,
        ss,
        sph,
        sr,
        sd,
        sbi,
        sbo,
        shu,
        svar,
    );
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_air_step_ambient(
    params: *const AirGrainStepParams,
    floor: *const f32,
    floor_len: usize,
    dark_rows: *const i32,
    dark_rows_len: usize,
    gust_masks: *const f32,
    gust_len: usize,
    pos: *mut [f32; 3],
    vel: *mut [f32; 3],
    kick: *mut [f32; 3],
    spin: *const f32,
    phase: *const [f32; 3],
    rate: *const [f32; 3],
    dark: *mut u8,
    born: *mut f32,
    home_up: *const f32,
    variant: *const u8,
    n: usize,
) -> u8 {
    if !const_ptr_ok(params)
        || !ranges_disjoint(pos, n, vel, n)
        || !ranges_disjoint(pos, n, kick, n)
        || !ranges_disjoint(vel, n, kick, n)
        || !ranges_disjoint(dark, n, variant, n)
        || !ranges_disjoint(born, n, home_up, n)
        || !ranges_disjoint(born, n, spin, n)
    {
        return 0;
    }
    let gm = if gust_masks.is_null() || gust_len == 0 {
        None
    } else {
        let Some(s) = (unsafe { slice_from_raw(gust_masks, gust_len) }) else {
            return 0;
        };
        Some(s)
    };
    let (
        Some(fl),
        Some(dr),
        Some(sp),
        Some(sv),
        Some(sk),
        Some(ss),
        Some(sph),
        Some(sr),
        Some(sd),
        Some(sbo),
        Some(shu),
        Some(svar),
    ) = (
        unsafe { slice_from_raw(floor, floor_len) },
        unsafe { slice_from_raw(dark_rows, dark_rows_len) },
        unsafe { slice_from_raw_mut(pos, n) },
        unsafe { slice_from_raw_mut(vel, n) },
        unsafe { slice_from_raw_mut(kick, n) },
        unsafe { slice_from_raw(spin, n) },
        unsafe { slice_from_raw(phase, n) },
        unsafe { slice_from_raw(rate, n) },
        unsafe { checked_bytes_mut(dark, n) },
        unsafe { slice_from_raw_mut(born, n) },
        unsafe { slice_from_raw(home_up, n) },
        unsafe { checked_bytes(variant, n) },
    ) else {
        return 0;
    };
    air_step_ambient(unsafe { &*params }, fl, dr, gm, sp, sv, sk, ss, sph, sr, sd, sbo, shu, svar);
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_air_step_drift(
    params: *const AirDriftStepParams,
    floor: *const f32,
    floor_len: usize,
    gust_masks: *const f32,
    gust_len: usize,
    pos: *mut [f32; 3],
    vel: *mut [f32; 3],
    age: *mut f32,
    life: *mut f32,
    seed: *mut f32,
    live: *mut u8,
    n: usize,
    out: *mut AirDriftStepOut,
) -> u8 {
    if !const_ptr_ok(params)
        || !mut_ptr_ok(out)
        || !ranges_disjoint(pos, n, vel, n)
        || !ranges_disjoint(age, n, life, n)
        || !ranges_disjoint(age, n, seed, n)
        || !ranges_disjoint(life, n, seed, n)
        || !ranges_disjoint(out, 1, pos, n)
        || !ranges_disjoint(out, 1, vel, n)
    {
        return 0;
    }
    let gm = if gust_masks.is_null() || gust_len == 0 {
        None
    } else {
        let Some(s) = (unsafe { slice_from_raw(gust_masks, gust_len) }) else {
            return 0;
        };
        Some(s)
    };
    let (Some(fl), Some(sp), Some(sv), Some(sa), Some(sl), Some(ss), Some(slv)) = (
        unsafe { slice_from_raw(floor, floor_len) },
        unsafe { slice_from_raw_mut(pos, n) },
        unsafe { slice_from_raw_mut(vel, n) },
        unsafe { slice_from_raw_mut(age, n) },
        unsafe { slice_from_raw_mut(life, n) },
        unsafe { slice_from_raw_mut(seed, n) },
        unsafe { checked_bytes_mut(live, n) },
    ) else {
        return 0;
    };
    unsafe {
        *out = air_step_drift(&*params, fl, gm, sp, sv, sa, sl, ss, slv);
    }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_air_deflect_drift(
    ax: f32,
    ay: f32,
    az: f32,
    radius: f32,
    pos: *const [f32; 3],
    vel: *mut [f32; 3],
    live: *const u8,
    n: usize,
) -> u8 {
    if !ranges_disjoint(vel, n, pos, n) || !ranges_disjoint(vel, n, live, n) {
        return 0;
    }
    let (Some(sp), Some(sv), Some(sl)) = (
        unsafe { slice_from_raw(pos, n) },
        unsafe { slice_from_raw_mut(vel, n) },
        unsafe { checked_bytes(live, n) },
    ) else {
        return 0;
    };
    air_deflect_drift_blast([ax, ay, az], radius, sp, sv, sl);
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_air_vec3_finite(x: f32, y: f32, z: f32) -> u8 {
    u8::from(air_vec3_finite(x, y, z))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_tile_plan_bucket_fits(cur_verts: i32, add_verts: i32) -> u8 {
    u8::from(tile_plan_bucket_fits(cur_verts, add_verts))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_tile_plan_node_parent_valid(parent: i32, node_idx: i32) -> u8 {
    u8::from(tile_plan_node_parent_valid(parent, node_idx))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_tile_plan_build_faces(
    positions: *const [f32; 3],
    pos_len: usize,
    indices: *const u32,
    idx_len: usize,
    out_faces: *mut TileFaceOut,
    out_len: usize,
) -> usize {
    if !ranges_disjoint(out_faces, out_len, positions, pos_len)
        || !ranges_disjoint(out_faces, out_len, indices, idx_len)
    {
        return 0;
    }
    let (Some(ps), Some(ix), Some(of)) = (
        unsafe { slice_from_raw(positions, pos_len) },
        unsafe { slice_from_raw(indices, idx_len) },
        unsafe { slice_from_raw_mut(out_faces, out_len) },
    ) else {
        return 0;
    };
    tile_plan_build_faces(ps, ix, of)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_tile_fade_tick_batch(
    params: *const TileFadeBatchParams,
    active: *const i32,
    active_len: usize,
    tile_bmin: *const [f32; 3],
    tile_bmax: *const [f32; 3],
    tile_box_n: *const u8,
    tile_fogged: *const u8,
    tile_fade: *mut f32,
    tile_fade_acc: *mut f32,
    tile_reveal: *mut f32,
    table_len: usize,
    box_lo: *const [f32; 3],
    box_hi: *const [f32; 3],
    box_len: usize,
    out_stats: *mut TileFadeBatchStats,
) -> u8 {
    if !const_ptr_ok(params)
        || !mut_ptr_ok(out_stats)
        || !ranges_disjoint(tile_fade, table_len, tile_fade_acc, table_len)
        || !ranges_disjoint(tile_fade, table_len, tile_reveal, table_len)
        || !ranges_disjoint(tile_fade_acc, table_len, tile_reveal, table_len)
        || !ranges_disjoint(tile_fade, table_len, active, active_len)
        || !ranges_disjoint(out_stats, 1, tile_fade, table_len)
    {
        return 0;
    }
    let (
        Some(act),
        Some(bmin),
        Some(bmax),
        Some(bn),
        Some(fog),
        Some(tf),
        Some(tfa),
        Some(tr),
        Some(blo),
        Some(bhi),
    ) = (
        unsafe { slice_from_raw(active, active_len) },
        unsafe { slice_from_raw(tile_bmin, table_len) },
        unsafe { slice_from_raw(tile_bmax, table_len) },
        unsafe { checked_bytes(tile_box_n, table_len) },
        unsafe { checked_bytes(tile_fogged, table_len) },
        unsafe { slice_from_raw_mut(tile_fade, table_len) },
        unsafe { slice_from_raw_mut(tile_fade_acc, table_len) },
        unsafe { slice_from_raw_mut(tile_reveal, table_len) },
        unsafe { slice_from_raw(box_lo, box_len) },
        unsafe { slice_from_raw(box_hi, box_len) },
    ) else {
        return 0;
    };
    unsafe {
        *out_stats = tile_fade_tick_batch(
            &*params, act, bmin, bmax, bn, blo, bhi, fog, tf, tfa, tr,
        );
    }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_text_bake_atlas_bytes(w: i32, h: i32, bpp: i32) -> i64 {
    text_bake_atlas_bytes(w, h, bpp)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_text_bake_next_height(h: i32, max_h: i32) -> i32 {
    if max_h < 1 || max_h > TEXT_BAKE_MAX_ATLAS_SIDE {
        return 1;
    }
    text_bake_next_height(h, max_h)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_text_bake_content_key(
    content_edge: i64,
    in_module: u8,
) -> i64 {
    text_bake_content_key(content_edge, in_module != 0)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_text_bake_crop_enhance_rgba(
    cov: *mut u8,
    cov_len: usize,
    w: usize,
    h: usize,
    crop_w: usize,
    contrast: f32,
    out_bright: f32,
    out_opacity: f32,
    out_rgba: *mut u8,
    rgba_len: usize,
) -> u8 {
    if !ranges_disjoint(cov, cov_len, out_rgba, rgba_len) {
        return 0;
    }
    let (Some(sc), Some(sr)) = (
        unsafe { checked_bytes_mut(cov, cov_len) },
        unsafe { checked_bytes_mut(out_rgba, rgba_len) },
    ) else {
        return 0;
    };
    u8::from(text_bake_crop_enhance_rgba(
        sc,
        w,
        h,
        crop_w,
        contrast,
        out_bright,
        out_opacity,
        sr,
    ))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_text_bake_scale_changed(baked: f32, live: f32) -> u8 {
    u8::from(text_bake_scale_changed(baked, live))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_text_bake_gui_scale(
    raw: f32,
    out_gui_to_px: *mut f32,
) -> f32 {
    let (s, g2p) = text_bake_gui_scale(raw);
    if mut_ptr_ok(out_gui_to_px) {
        unsafe { *out_gui_to_px = g2p; }
    }
    s
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_emitter_ch_of_type(ctl_type: i32) -> i32 {
    emitter_ch_of_type(ctl_type)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_emitter_ch_slot_offset(
    block: i32,
    ch: i32,
    block_count: i32,
) -> i32 {
    if block_count < 0 || block_count > EMITTER_MAX_BLOCKS {
        return -1;
    }
    emitter_ch_slot_offset(block, ch, block_count)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_emitter_ch_grow_blocks(cur_cap: i32, max_blocks: i32) -> i32 {
    if max_blocks < 1 || max_blocks > EMITTER_MAX_BLOCKS {
        return 1;
    }
    emitter_ch_grow_blocks(cur_cap, max_blocks)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_emitter_ch_blend(
    cx: f32,
    cy: f32,
    cz: f32,
    cw: f32,
    tx: f32,
    ty: f32,
    tz: f32,
    tw: f32,
    weight: f32,
    is_explosion: u8,
    ctl_type: i32,
    out_xyzw: *mut f32,
) -> u8 {
    if !mut_ptr_ok(out_xyzw) {
        return 0;
    }
    let r = emitter_ch_blend([cx, cy, cz, cw], [tx, ty, tz, tw], weight, is_explosion != 0, ctl_type);
    unsafe { *(out_xyzw as *mut [f32; 4]) = r; }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_seam_draw_find_view(
    scene_vals: *const u32,
    cam_vals: *const u32,
    len: usize,
    want_scene: u32,
    want_cam: u32,
) -> i32 {
    if len > i32::MAX as usize {
        return -1;
    }
    let (Some(ss), Some(cs)) = (
        unsafe { slice_from_raw(scene_vals, len) },
        unsafe { slice_from_raw(cam_vals, len) },
    ) else {
        return -1;
    };
    seam_draw_find_view(ss, cs, want_scene, want_cam)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_seam_draw_world_views_sig(
    world_flags: *const u8,
    scene_vals: *const u32,
    cam_vals: *const u32,
    cam_has_rect: *const u8,
    len: usize,
    out: *mut SeamWorldViewSigOut,
) -> u8 {
    if !mut_ptr_ok(out)
        || !ranges_disjoint(out, 1, world_flags, len)
        || !ranges_disjoint(out, 1, scene_vals, len)
        || !ranges_disjoint(out, 1, cam_vals, len)
        || !ranges_disjoint(out, 1, cam_has_rect, len)
    {
        return 0;
    }
    let (Some(wf), Some(sv), Some(cv), Some(cr)) = (
        unsafe { checked_bytes(world_flags, len) },
        unsafe { slice_from_raw(scene_vals, len) },
        unsafe { slice_from_raw(cam_vals, len) },
        unsafe { checked_bytes(cam_has_rect, len) },
    ) else {
        return 0;
    };
    unsafe { *out = seam_draw_world_views_sig(wf, sv, cv, cr); }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_tails_seam_draw_order_sig(
    scene_vals: *const u32,
    whys: *const u8,
    len: usize,
) -> u64 {
    let (Some(sv), Some(ws)) = (
        unsafe { slice_from_raw(scene_vals, len) },
        unsafe { checked_bytes(whys, len) },
    ) else {
        return 14_695_981_039_346_656_037u64;
    };
    seam_draw_order_sig(sv, ws)
}

// ===========================================================================
// 4. Miri-Safe FFI Tests (Null, Unaligned, Overlapping, Zero-Len & Round-Trip)
// ===========================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use core::ptr;

    #[test]
    fn miri_null_and_aliasing_guards() {
        unsafe {
            assert_eq!(cxrs_p19_tails_cull_decode_hlod(0.0, ptr::null_mut()), 0);
            assert_eq!(cxrs_p19_tails_cull_extract_planes(ptr::null(), ptr::null_mut()), 0);
            let mut m = [0.0f32; 16];
            assert_eq!(cxrs_p19_tails_world_depth_fold(m.as_ptr(), m.as_mut_ptr()), 0); // overlapping
            let mut out_m = [0.0f32; 16];
            assert_eq!(cxrs_p19_tails_world_depth_fold(m.as_ptr(), out_m.as_mut_ptr()), 1);

            // Unaligned pointer rejection. The backing is i32-aligned, so one byte in is off the record's
            // alignment wherever the array lands; a byte array's own address is any at all under Miri.
            let mut raw = [0i32; 8];
            let unaligned = raw.as_mut_ptr().cast::<u8>().add(1) as *mut HlodDecoded;
            assert_eq!(cxrs_p19_tails_cull_decode_hlod(0.0, unaligned), 0);

            // Overlapping slice rejection in text_bake_crop_enhance_rgba
            let mut buf = [0u8; 64];
            assert_eq!(
                cxrs_p19_tails_text_bake_crop_enhance_rgba(
                    buf.as_mut_ptr(),
                    16,
                    4,
                    4,
                    4,
                    1.0,
                    0.1,
                    0.35,
                    buf.as_mut_ptr(),
                    64,
                ),
                0
            );
        }
    }

    #[test]
    fn miri_valid_round_trips() {
        unsafe {
            let w = cxrs_p19_tails_cull_encode_hlod(-5, 19, CULL_HLOD_PROXY);
            let mut dec = HlodDecoded::default();
            assert_eq!(cxrs_p19_tails_cull_decode_hlod(w, &mut dec), 1);
            assert_eq!((dec.cx, dec.cy, dec.mode), (-5, 19, CULL_HLOD_PROXY));

            let body = b"{mat4uVP;vec4uEye;";
            let name = b"uEye";
            let mut off = Std140OffsetOut::default();
            assert_eq!(
                cxrs_p19_tails_std140_member_offset(body.as_ptr(), body.len(), name.as_ptr(), name.len(), 0, &mut off),
                1
            );
            assert_eq!((off.offset, off.size), (64, 16));

            let mut fit = SkyFitOut::default();
            assert_eq!(cxrs_p19_tails_sky_fit(320.0, 320.0, 1024, 0.0, &mut fit), 1);
            assert_eq!(fit.valid, 1);

            let mut cov = [0u8; 32];
            cov[0] = 255;
            let mut rgba = [0u8; 64];
            assert_eq!(
                cxrs_p19_tails_text_bake_crop_enhance_rgba(
                    cov.as_mut_ptr(),
                    32,
                    8,
                    4,
                    4,
                    1.0,
                    0.1,
                    0.35,
                    rgba.as_mut_ptr(),
                    64,
                ),
                1
            );
            assert_eq!(rgba[3], 255);

            assert_eq!(cxrs_p19_tails_tex_slots_check_contract(), 1);
            assert_eq!(cxrs_p19_tails_stage_pool_clamp_chunks(64, 32), STAGE_POOL_MAX_CHUNKS);
        }
    }
}
