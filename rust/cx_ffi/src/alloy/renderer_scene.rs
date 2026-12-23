//! Phase 19 Slice 2 (`AlloySceneBridge`) C ABI exports and Miri alignment/aliasing-guard tests
//! for `cx_core::alloy::renderer_scene`.
//!
//! All exports are prefixed `cxrs_p19_scene_*`. Multi-field structs are returned via `*mut Out`
//! out-pointers for Win64 ABI compliance, and all raw pointers/slices/overlaps are validated.

use core::mem::size_of;

use cx_core::alloy::renderer_scene::{
    BONE_FLOATS, ENVMAP_RESREF_BYTES, HANDLE_TABLE_CAP, SCENE_ALLOY_CLASS_COUNT, SCENE_MAX_ENG_TEX,
    SCENE_MAX_OWNED, SceneAuditSliceOut, SceneBoneCellOut, SceneBonePublishOut, SceneBox,
    SceneCasterEvalOut, SceneCullPlane, SceneEnvMapStepOut, SceneHandleGenOut, SceneHandleProbeOut,
    SceneMoveLevelsOut, SceneOrderMergeOut, SceneRetireScanOut, SceneRouteGate, SceneSkyMasksOut,
    SceneSlotAllocOut, SceneSphere, SceneSwapScanOut, SceneVec2Out, SceneVec3Out,
    alloc_bone_slot_pop_free, alloc_slot_step, audit_slice, bone_bit_words, bone_cell_range,
    bone_offset_floats, bone_publish_slot, bone_slot_from_index, caster_classify, copy_bone_mask,
    cut_visible_classes, dangly_accumulate, envmap_copy_resref, envmap_resref_len,
    envmap_same_resref, envmap_step_decision, free_slot_step, handle_gen_invalidate,
    handle_table_drop, handle_table_probe, merge_static_and_dyn_order, move_levels, next_bone_cap,
    next_dangly_prev_cap, next_record_own_cap, pal_slot_bit, palette_moved, radix_sort_order_keys,
    scan_retire_tids, scan_swap_tids, scan_zero_handles, select_pass_wind, sky_park_offset,
    sky_record_slot, sky_state_key, sky_unit_masks, slot_bit, sort_cut_and_mark_visible,
    sort_visible_by_order, trim_visible_batch, vis_drifted, vis_verdict,
};

use crate::ranges_disjoint;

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
unsafe fn array_ref<'a, T, const N: usize>(ptr: *const T) -> Option<&'a [T; N]> {
    if !const_ptr_ok(ptr) {
        return None;
    }
    Some(unsafe { &*(ptr as *const [T; N]) })
}

#[inline]
unsafe fn array_mut<'a, T, const N: usize>(ptr: *mut T) -> Option<&'a mut [T; N]> {
    if !mut_ptr_ok(ptr) {
        return None;
    }
    Some(unsafe { &mut *(ptr as *mut [T; N]) })
}

// ===========================================================================
// 1. Slot Masks, Ownership Table, Order Sort & Bulk Scans
// ===========================================================================

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_scene_slot_bit(s: i32) -> u32 {
    slot_bit(s)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_scene_pal_slot_bit(k: i32) -> u32 {
    pal_slot_bit(k)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_scene_next_record_own_cap(own_count: i32, current_cap: i32) -> i32 {
    next_record_own_cap(own_count, current_cap)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_scene_sky_record_slot(rec_own_cap: i32, sky_n: i32) -> i32 {
    sky_record_slot(rec_own_cap, sky_n)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_scene_alloc_slot_step(
    own_count: i32,
    free_count: i32,
    free_avail: i32,
    own_live: i32,
    free_slots: *mut i32,
    free_slots_len: usize,
    out: *mut SceneSlotAllocOut,
) -> u8 {
    if !mut_ptr_ok(out)
        || free_slots_len != SCENE_MAX_OWNED
        || free_avail < 0
        || free_count < free_avail
        || free_count > SCENE_MAX_OWNED as i32
        || own_count < 0
        || own_count > SCENE_MAX_OWNED as i32
        || own_live < 0
        || own_live > SCENE_MAX_OWNED as i32
        || !ranges_disjoint(free_slots, free_slots_len, out, 1)
    {
        return 0;
    }
    let Some(slots) = (unsafe { slice_from_raw_mut(free_slots, free_slots_len) }) else {
        return 0;
    };
    let res = alloc_slot_step(own_count, free_count, free_avail, own_live, slots);
    unsafe { *out = res };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_scene_free_slot_step(
    slot: i32,
    own_count: i32,
    free_count: i32,
    own_live: i32,
    free_slots: *mut i32,
    free_slots_len: usize,
    out: *mut SceneSlotAllocOut,
) -> u8 {
    if !mut_ptr_ok(out)
        || free_slots_len != SCENE_MAX_OWNED
        || free_count < 0
        || free_count > SCENE_MAX_OWNED as i32
        || own_count < 0
        || own_count > SCENE_MAX_OWNED as i32
        || own_live < 0
        || own_live > SCENE_MAX_OWNED as i32
        || !ranges_disjoint(free_slots, free_slots_len, out, 1)
    {
        return 0;
    }
    let Some(slots) = (unsafe { slice_from_raw_mut(free_slots, free_slots_len) }) else {
        return 0;
    };
    let res = free_slot_step(slot, own_count, free_count, own_live, slots);
    unsafe { *out = res };
    1
}

/// Returns `0` if sorted result is in `keys_a`, `1` if in `keys_b`, `255` on invalid/aliased pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_scene_radix_sort_order_keys(
    keys_a: *mut u64,
    keys_b: *mut u64,
    live: usize,
    diff: u64,
    full_64: u8,
) -> u8 {
    if live <= 1 {
        return 0;
    }
    if !ranges_disjoint(keys_a, live, keys_b, live) {
        return 255;
    }
    let (Some(a), Some(b)) =
        (unsafe { slice_from_raw_mut(keys_a, live) }, unsafe { slice_from_raw_mut(keys_b, live) })
    else {
        return 255;
    };
    u8::from(radix_sort_order_keys(a, b, live, diff, full_64 != 0))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_scene_merge_static_and_dyn_order(
    static_keys: *const u64,
    static_n: usize,
    dyn_keys: *const u64,
    dyn_n: usize,
    order: *mut i32,
    order_len: usize,
    order_rank: *mut i32,
    rank_len: usize,
    dyn_list: *mut i32,
    dyn_list_len: usize,
    cls_count: *const i32,
    cls_start: *mut i32,
    cls_end: *mut i32,
    out: *mut SceneOrderMergeOut,
) -> u8 {
    if !mut_ptr_ok(out)
        || !ranges_disjoint(order, order_len, order_rank, rank_len)
        || !ranges_disjoint(order, order_len, dyn_list, dyn_list_len)
        || !ranges_disjoint(order_rank, rank_len, dyn_list, dyn_list_len)
        || !ranges_disjoint(cls_start, SCENE_ALLOY_CLASS_COUNT, cls_end, SCENE_ALLOY_CLASS_COUNT)
        || !ranges_disjoint(cls_count, SCENE_ALLOY_CLASS_COUNT, cls_start, SCENE_ALLOY_CLASS_COUNT)
        || !ranges_disjoint(cls_count, SCENE_ALLOY_CLASS_COUNT, cls_end, SCENE_ALLOY_CLASS_COUNT)
        || !ranges_disjoint(order, order_len, out, 1)
        || !ranges_disjoint(order_rank, rank_len, out, 1)
        || !ranges_disjoint(dyn_list, dyn_list_len, out, 1)
        || !ranges_disjoint(cls_start, SCENE_ALLOY_CLASS_COUNT, out, 1)
        || !ranges_disjoint(cls_end, SCENE_ALLOY_CLASS_COUNT, out, 1)
    {
        return 0;
    }
    let (Some(sk), Some(dk), Some(ord), Some(rnk), Some(dl), Some(cc), Some(cs), Some(ce)) = (
        unsafe { slice_from_raw(static_keys, static_n) },
        unsafe { slice_from_raw(dyn_keys, dyn_n) },
        unsafe { slice_from_raw_mut(order, order_len) },
        unsafe { slice_from_raw_mut(order_rank, rank_len) },
        unsafe { slice_from_raw_mut(dyn_list, dyn_list_len) },
        unsafe { array_ref::<i32, SCENE_ALLOY_CLASS_COUNT>(cls_count) },
        unsafe { array_mut::<i32, SCENE_ALLOY_CLASS_COUNT>(cls_start) },
        unsafe { array_mut::<i32, SCENE_ALLOY_CLASS_COUNT>(cls_end) },
    ) else {
        return 0;
    };
    let res = merge_static_and_dyn_order(sk, dk, ord, rnk, dl, cc, cs, ce);
    unsafe { *out = res };
    1
}

// ===========================================================================
// 2. Open-Addressed Handle Table, Generation & Bulk Scans
// ===========================================================================

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_scene_handle_probe(
    h_tid: *const i32,
    len: usize,
    tid: i32,
    out: *mut SceneHandleProbeOut,
) -> u8 {
    if !mut_ptr_ok(out) || len != HANDLE_TABLE_CAP || !ranges_disjoint(h_tid, len, out, 1) {
        return 0;
    }
    let Some(tids) = (unsafe { slice_from_raw(h_tid, len) }) else {
        return 0;
    };
    unsafe { *out = handle_table_probe(tids, tid) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_scene_handle_drop(
    h_tid: *mut i32,
    h_val: *mut u64,
    len: usize,
    tid: i32,
) -> u64 {
    if len != HANDLE_TABLE_CAP || !ranges_disjoint(h_tid, len, h_val, len) {
        return 0;
    }
    let (Some(tids), Some(vals)) =
        (unsafe { slice_from_raw_mut(h_tid, len) }, unsafe { slice_from_raw_mut(h_val, len) })
    else {
        return 0;
    };
    handle_table_drop(tids, vals, tid)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_scene_handle_gen_invalidate(
    slot_gen: u32,
    prior_handle_gen: u32,
    out: *mut SceneHandleGenOut,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = handle_gen_invalidate(slot_gen, prior_handle_gen) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_scene_scan_swap_tids(
    own_count: usize,
    old_name: i32,
    new_name: i32,
    rec_tid: *mut i32,
    rec_tid_len: usize,
    rec_tid_s: *mut i32,
    rec_tid_s_len: usize,
    rec_swapped: *mut u8,
    rec_swapped_len: usize,
    swap_slots: *mut i32,
    swap_slots_len: usize,
    swap_n: usize,
    overflow: u8,
    out: *mut SceneSwapScanOut,
) -> u8 {
    if !mut_ptr_ok(out)
        || !ranges_disjoint(rec_tid, rec_tid_len, rec_tid_s, rec_tid_s_len)
        || !ranges_disjoint(rec_tid, rec_tid_len, rec_swapped, rec_swapped_len)
        || !ranges_disjoint(rec_tid, rec_tid_len, swap_slots, swap_slots_len)
        || !ranges_disjoint(rec_tid_s, rec_tid_s_len, rec_swapped, rec_swapped_len)
        || !ranges_disjoint(rec_tid_s, rec_tid_s_len, swap_slots, swap_slots_len)
        || !ranges_disjoint(rec_swapped, rec_swapped_len, swap_slots, swap_slots_len)
        || !ranges_disjoint(rec_tid, rec_tid_len, out, 1)
        || !ranges_disjoint(rec_tid_s, rec_tid_s_len, out, 1)
        || !ranges_disjoint(rec_swapped, rec_swapped_len, out, 1)
        || !ranges_disjoint(swap_slots, swap_slots_len, out, 1)
    {
        return 0;
    }
    let (Some(rt), Some(rts), Some(sw), Some(ss)) = (
        unsafe { slice_from_raw_mut(rec_tid, rec_tid_len) },
        unsafe { slice_from_raw_mut(rec_tid_s, rec_tid_s_len) },
        unsafe { slice_from_raw_mut(rec_swapped, rec_swapped_len) },
        unsafe { slice_from_raw_mut(swap_slots, swap_slots_len) },
    ) else {
        return 0;
    };
    let res = scan_swap_tids(
        own_count,
        old_name,
        new_name,
        rt,
        rts,
        sw,
        ss,
        swap_n,
        overflow != 0,
    );
    unsafe { *out = res };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_scene_scan_retire_tids(
    own_count: usize,
    names: *const i32,
    names_len: usize,
    rec_tid: *const i32,
    rec_tid_len: usize,
    rec_tid_s: *const i32,
    rec_tid_s_len: usize,
    gates: *mut SceneRouteGate,
    gates_len: usize,
    rec_tex_stamp: *mut i32,
    stamp_len: usize,
    out: *mut SceneRetireScanOut,
) -> u8 {
    if !mut_ptr_ok(out)
        || !ranges_disjoint(gates, gates_len, rec_tex_stamp, stamp_len)
        || !ranges_disjoint(gates, gates_len, names, names_len)
        || !ranges_disjoint(gates, gates_len, rec_tid, rec_tid_len)
        || !ranges_disjoint(gates, gates_len, rec_tid_s, rec_tid_s_len)
        || !ranges_disjoint(rec_tex_stamp, stamp_len, names, names_len)
        || !ranges_disjoint(rec_tex_stamp, stamp_len, rec_tid, rec_tid_len)
        || !ranges_disjoint(rec_tex_stamp, stamp_len, rec_tid_s, rec_tid_s_len)
        || !ranges_disjoint(gates, gates_len, out, 1)
        || !ranges_disjoint(rec_tex_stamp, stamp_len, out, 1)
    {
        return 0;
    }
    let (Some(nm), Some(rt), Some(rts), Some(g), Some(st)) = (
        unsafe { slice_from_raw(names, names_len) },
        unsafe { slice_from_raw(rec_tid, rec_tid_len) },
        unsafe { slice_from_raw(rec_tid_s, rec_tid_s_len) },
        unsafe { slice_from_raw_mut(gates, gates_len) },
        unsafe { slice_from_raw_mut(rec_tex_stamp, stamp_len) },
    ) else {
        return 0;
    };
    let res = scan_retire_tids(own_count, nm, rt, rts, g, st);
    unsafe { *out = res };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_scene_scan_zero_handles(
    own_count: usize,
    handles: *const u32,
    handles_len: usize,
    d_tex_h: *mut u32,
    d_tex_h_len: usize,
    gates: *mut SceneRouteGate,
    gates_len: usize,
    rec_tex_stamp: *mut i32,
    stamp_len: usize,
    out_dirty_slots: *mut i32,
    dirty_cap: usize,
    out: *mut SceneRetireScanOut,
) -> u8 {
    if !mut_ptr_ok(out)
        || !ranges_disjoint(d_tex_h, d_tex_h_len, gates, gates_len)
        || !ranges_disjoint(d_tex_h, d_tex_h_len, rec_tex_stamp, stamp_len)
        || !ranges_disjoint(d_tex_h, d_tex_h_len, out_dirty_slots, dirty_cap)
        || !ranges_disjoint(d_tex_h, d_tex_h_len, handles, handles_len)
        || !ranges_disjoint(gates, gates_len, rec_tex_stamp, stamp_len)
        || !ranges_disjoint(gates, gates_len, out_dirty_slots, dirty_cap)
        || !ranges_disjoint(gates, gates_len, handles, handles_len)
        || !ranges_disjoint(rec_tex_stamp, stamp_len, out_dirty_slots, dirty_cap)
        || !ranges_disjoint(rec_tex_stamp, stamp_len, handles, handles_len)
        || !ranges_disjoint(out_dirty_slots, dirty_cap, handles, handles_len)
        || !ranges_disjoint(d_tex_h, d_tex_h_len, out, 1)
        || !ranges_disjoint(gates, gates_len, out, 1)
        || !ranges_disjoint(rec_tex_stamp, stamp_len, out, 1)
        || !ranges_disjoint(out_dirty_slots, dirty_cap, out, 1)
    {
        return 0;
    }
    let (Some(hs), Some(tex_h), Some(g), Some(st), Some(ds)) = (
        unsafe { slice_from_raw(handles, handles_len) },
        unsafe { slice_from_raw_mut(d_tex_h, d_tex_h_len) },
        unsafe { slice_from_raw_mut(gates, gates_len) },
        unsafe { slice_from_raw_mut(rec_tex_stamp, stamp_len) },
        unsafe { slice_from_raw_mut(out_dirty_slots, dirty_cap) },
    ) else {
        return 0;
    };
    let res = scan_zero_handles(own_count, hs, tex_h, g, st, ds);
    unsafe { *out = res };
    1
}

// ===========================================================================
// 3. Route, Visibility, Casters, DbStage, DbPass, DbSky, EnvMap
// ===========================================================================

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_scene_vis_verdict(full: u8, drifted: u8) -> i32 {
    vis_verdict(full != 0, drifted != 0)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_scene_audit_slice(
    count: i32,
    at: i32,
    out: *mut SceneAuditSliceOut,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = audit_slice(count, at) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_scene_vis_drifted(
    eye_x: f32,
    eye_y: f32,
    eye_z: f32,
    pass_planes: *const SceneCullPlane,
    vis_planes: *const SceneCullPlane,
) -> u8 {
    let (Some(pp), Some(vp)) = (
        unsafe { array_ref::<SceneCullPlane, 6>(pass_planes) },
        unsafe { array_ref::<SceneCullPlane, 6>(vis_planes) },
    ) else {
        return 1;
    };
    u8::from(vis_drifted([eye_x, eye_y, eye_z], pp, vp))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_scene_sort_visible(
    vis: *mut i32,
    tmp: *mut i32,
    n: usize,
    order_rank: *const i32,
    rank_len: usize,
) -> u8 {
    if n <= 1 {
        return 1;
    }
    if !ranges_disjoint(vis, n, tmp, n)
        || !ranges_disjoint(vis, n, order_rank, rank_len)
        || !ranges_disjoint(tmp, n, order_rank, rank_len)
    {
        return 0;
    }
    let (Some(v), Some(t), Some(rk)) = (
        unsafe { slice_from_raw_mut(vis, n) },
        unsafe { slice_from_raw_mut(tmp, n) },
        unsafe { slice_from_raw(order_rank, rank_len) },
    ) else {
        return 0;
    };
    sort_visible_by_order(v, t, rk, n);
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_scene_cut_visible_classes(
    vis: *const i32,
    n: usize,
    order_rank: *const i32,
    rank_len: usize,
    cls_end: *const i32,
    vis_start: *mut i32,
    vis_end: *mut i32,
) -> usize {
    let clamped_n = n.min(SCENE_MAX_OWNED);
    if !ranges_disjoint(vis_start, SCENE_ALLOY_CLASS_COUNT, vis_end, SCENE_ALLOY_CLASS_COUNT)
        || !ranges_disjoint(cls_end, SCENE_ALLOY_CLASS_COUNT, vis_start, SCENE_ALLOY_CLASS_COUNT)
        || !ranges_disjoint(cls_end, SCENE_ALLOY_CLASS_COUNT, vis_end, SCENE_ALLOY_CLASS_COUNT)
    {
        return 0;
    }
    let (Some(v), Some(rk), Some(ce), Some(vs), Some(ve)) = (
        unsafe { slice_from_raw(vis, clamped_n) },
        unsafe { slice_from_raw(order_rank, rank_len) },
        unsafe { array_ref::<i32, SCENE_ALLOY_CLASS_COUNT>(cls_end) },
        unsafe { array_mut::<i32, SCENE_ALLOY_CLASS_COUNT>(vis_start) },
        unsafe { array_mut::<i32, SCENE_ALLOY_CLASS_COUNT>(vis_end) },
    ) else {
        return 0;
    };
    cut_visible_classes(v, clamped_n, rk, ce, vs, ve)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_scene_sort_cut_mark_visible(
    vis: *mut i32,
    tmp: *mut i32,
    n: usize,
    order_rank: *const i32,
    rank_len: usize,
    cls_end: *const i32,
    vis_start: *mut i32,
    vis_end: *mut i32,
    vis_mark: *mut i32,
    mark_len: usize,
    mark_gen: i32,
) -> usize {
    let clamped_n = n.min(SCENE_MAX_OWNED);
    if !ranges_disjoint(vis, clamped_n, tmp, clamped_n)
        || !ranges_disjoint(vis, clamped_n, order_rank, rank_len)
        || !ranges_disjoint(tmp, clamped_n, order_rank, rank_len)
        || !ranges_disjoint(vis, clamped_n, vis_mark, mark_len)
        || !ranges_disjoint(tmp, clamped_n, vis_mark, mark_len)
        || !ranges_disjoint(vis_start, SCENE_ALLOY_CLASS_COUNT, vis_end, SCENE_ALLOY_CLASS_COUNT)
        || !ranges_disjoint(cls_end, SCENE_ALLOY_CLASS_COUNT, vis_start, SCENE_ALLOY_CLASS_COUNT)
        || !ranges_disjoint(cls_end, SCENE_ALLOY_CLASS_COUNT, vis_end, SCENE_ALLOY_CLASS_COUNT)
    {
        return 0;
    }
    let (Some(v), Some(t), Some(rk), Some(ce), Some(vs), Some(ve), Some(vm)) = (
        unsafe { slice_from_raw_mut(vis, clamped_n) },
        unsafe { slice_from_raw_mut(tmp, clamped_n) },
        unsafe { slice_from_raw(order_rank, rank_len) },
        unsafe { array_ref::<i32, SCENE_ALLOY_CLASS_COUNT>(cls_end) },
        unsafe { array_mut::<i32, SCENE_ALLOY_CLASS_COUNT>(vis_start) },
        unsafe { array_mut::<i32, SCENE_ALLOY_CLASS_COUNT>(vis_end) },
        unsafe { slice_from_raw_mut(vis_mark, mark_len) },
    ) else {
        return 0;
    };
    sort_cut_and_mark_visible(v, t, clamped_n, rk, ce, vs, ve, vm, mark_gen)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_scene_trim_visible_batch(
    vis: *mut i32,
    from: usize,
    n: usize,
    planes: *const SceneCullPlane,
    slack: f32,
    boxes: *const SceneBox,
    boxes_len: usize,
    spheres: *const SceneSphere,
    spheres_len: usize,
    o_mx: *const u8,
    mx_len: usize,
    o_db_part: *const i32,
    part_len: usize,
) -> usize {
    if !ranges_disjoint(vis, n, o_db_part, part_len) {
        return from.min(n);
    }
    let (Some(v), Some(pl), Some(bx), Some(sp), Some(mx), Some(pt)) = (
        unsafe { slice_from_raw_mut(vis, n) },
        unsafe { array_ref::<SceneCullPlane, 6>(planes) },
        unsafe { slice_from_raw(boxes, boxes_len) },
        unsafe { slice_from_raw(spheres, spheres_len) },
        unsafe { slice_from_raw(o_mx, mx_len) },
        unsafe { slice_from_raw(o_db_part, part_len) },
    ) else {
        return from.min(n);
    };
    trim_visible_batch(v, from, n, pl, slack, bx, sp, mx, pt)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_scene_caster_classify(
    tri_live: u8,
    cls: u8,
    cast_ok: u8,
    cast_faded: u8,
    slot_mask: i32,
    bone: i32,
    a2c: u8,
    has_cov_source: u8,
    content_feat: i32,
    check_cast_ok: u8,
    out: *mut SceneCasterEvalOut,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    let res = caster_classify(
        tri_live != 0,
        cls,
        cast_ok != 0,
        cast_faded != 0,
        slot_mask,
        bone,
        a2c != 0,
        has_cov_source != 0,
        content_feat,
        check_cast_ok != 0,
    );
    unsafe { *out = res };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_scene_dangly_accumulate(
    acc: *mut f32,
    dist: f32,
    still: f32,
) -> u8 {
    if !mut_ptr_ok(acc) {
        return 0;
    }
    u8::from(dangly_accumulate(unsafe { &mut *acc }, dist, still))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_scene_sky_unit_masks(
    unit_names: *const u32,
    rec_own_cap: i32,
    sky_n: i32,
    out: *mut SceneSkyMasksOut,
) -> u8 {
    if !mut_ptr_ok(out) || !ranges_disjoint(unit_names, SCENE_MAX_ENG_TEX, out, 1) {
        return 0;
    }
    let Some(units) = (unsafe { slice_from_raw(unit_names, SCENE_MAX_ENG_TEX) }) else {
        return 0;
    };
    unsafe { *out = sky_unit_masks(units, rec_own_cap, sky_n) };
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_scene_sky_state_key(
    scene_val: u32,
    valid_slots: i32,
    roles: i32,
    sky_off: u8,
) -> i64 {
    sky_state_key(scene_val, valid_slots, roles, sky_off != 0)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_scene_sky_park_offset(
    fx: f32,
    fy: f32,
    fz: f32,
    ox: f32,
    oy: f32,
    oz: f32,
    out: *mut SceneVec3Out,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = sky_park_offset([fx, fy, fz], [ox, oy, oz]) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_scene_select_pass_wind(
    owned: u8,
    base_x: f32,
    base_y: f32,
    area_x: f32,
    area_y: f32,
    out: *mut SceneVec2Out,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = select_pass_wind(owned != 0, base_x, base_y, area_x, area_y) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_scene_envmap_copy_resref(
    src: *const u8,
    src_len: usize,
    dst: *mut u8,
) -> u8 {
    if dst.is_null() {
        return 0;
    }
    let has_src = !src.is_null();
    if has_src && !ranges_disjoint(src, src_len, dst, ENVMAP_RESREF_BYTES) {
        return 0;
    }
    let Some(dst_slice) = (unsafe { slice_from_raw_mut(dst, ENVMAP_RESREF_BYTES) }) else {
        return 0;
    };
    let src_slice = if has_src {
        let Some(s) = (unsafe { slice_from_raw(src, src_len) }) else {
            return 0;
        };
        s
    } else {
        &[]
    };
    envmap_copy_resref(has_src, src_slice, dst_slice);
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_scene_envmap_resref_len(buf: *const u8) -> i32 {
    let Some(s) = (unsafe { slice_from_raw(buf, ENVMAP_RESREF_BYTES) }) else {
        return 0;
    };
    envmap_resref_len(s) as i32
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_scene_envmap_same_resref(a: *const u8, b: *const u8) -> u8 {
    let (Some(sa), Some(sb)) = (
        unsafe { slice_from_raw(a, ENVMAP_RESREF_BYTES) },
        unsafe { slice_from_raw(b, ENVMAP_RESREF_BYTES) },
    ) else {
        return 0;
    };
    u8::from(envmap_same_resref(sa, sb))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_scene_envmap_step_decision(
    armed: u8,
    dirty: u8,
    missing: u8,
    on_fallback: u8,
    tex_final: u8,
    wanted_empty: u8,
    out: *mut SceneEnvMapStepOut,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe {
        *out = envmap_step_decision(
            armed != 0,
            dirty != 0,
            missing != 0,
            on_fallback != 0,
            tex_final != 0,
            wanted_empty != 0,
        );
    }
    1
}

// ===========================================================================
// 4. Bones & Motion
// ===========================================================================

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_scene_next_bone_cap(want: i32, cur_cap: i32, init_cap: i32) -> i32 {
    next_bone_cap(want, cur_cap, init_cap)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_scene_bone_offset_floats(slot: i32) -> i32 {
    bone_offset_floats(slot)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_scene_bone_slot_from_index(bone_idx: i32, bone_slots: i32) -> i32 {
    bone_slot_from_index(bone_idx, bone_slots)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_scene_bone_cell_range(
    at: i32,
    count: i32,
    stage_len: i32,
    out: *mut SceneBoneCellOut,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = bone_cell_range(at, count, stage_len) };
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_scene_bone_bit_words(cap: i32) -> i32 {
    bone_bit_words(cap)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p19_scene_next_dangly_prev_cap(
    cur_used: i32,
    add_verts: i32,
    cur_cap: i32,
) -> i32 {
    next_dangly_prev_cap(cur_used, add_verts, cur_cap)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_scene_alloc_bone_slot_pop_free(
    free_bits: *mut u64,
    words_len: usize,
    bone_top: i32,
) -> i32 {
    let Some(bits) = (unsafe { slice_from_raw_mut(free_bits, words_len) }) else {
        return -1;
    };
    alloc_bone_slot_pop_free(bits, bone_top)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_scene_palette_moved(now: *const u32, prev: *const u32) -> u8 {
    let (Some(a), Some(b)) = (
        unsafe { array_ref::<u32, { BONE_FLOATS as usize }>(now) },
        unsafe { array_ref::<u32, { BONE_FLOATS as usize }>(prev) },
    ) else {
        return 0;
    };
    u8::from(palette_moved(a, b))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_scene_copy_bone_mask(
    dst: *mut u32,
    src: *const u32,
    mask: u64,
) -> u8 {
    const N: usize = BONE_FLOATS as usize;
    if !ranges_disjoint(dst, N, src, N) {
        return 0;
    }
    let (Some(d), Some(s)) = (unsafe { array_mut::<u32, N>(dst) }, unsafe { array_ref::<u32, N>(src) })
    else {
        return 0;
    };
    copy_bone_mask(d, s, mask);
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_scene_bone_publish_slot(
    now: *const u32,
    prev: *mut u32,
    dst_prev: *mut u32,
    dst_curr: *mut u32,
    is_fresh: u8,
    rolled: u8,
    catchup: u8,
    seed_mask: u64,
    pending_second: u64,
    out: *mut SceneBonePublishOut,
) -> u8 {
    const N: usize = BONE_FLOATS as usize;
    if !mut_ptr_ok(out)
        || !ranges_disjoint(now, N, prev, N)
        || !ranges_disjoint(now, N, dst_prev, N)
        || !ranges_disjoint(now, N, dst_curr, N)
        || !ranges_disjoint(prev, N, dst_prev, N)
        || !ranges_disjoint(prev, N, dst_curr, N)
        || !ranges_disjoint(dst_prev, N, dst_curr, N)
        || !ranges_disjoint(prev, N, out, 1)
        || !ranges_disjoint(dst_prev, N, out, 1)
        || !ranges_disjoint(dst_curr, N, out, 1)
    {
        return 0;
    }
    let (Some(n_arr), Some(p_arr), Some(dp_arr), Some(dc_arr)) = (
        unsafe { array_ref::<u32, N>(now) },
        unsafe { array_mut::<u32, N>(prev) },
        unsafe { array_mut::<u32, N>(dst_prev) },
        unsafe { array_mut::<u32, N>(dst_curr) },
    ) else {
        return 0;
    };
    let res = bone_publish_slot(
        n_arr,
        p_arr,
        dp_arr,
        dc_arr,
        is_fresh != 0,
        rolled != 0,
        catchup != 0,
        seed_mask,
        pending_second,
    );
    unsafe { *out = res };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p19_scene_move_levels(
    was: *const f32,
    now: *const f32,
    out: *mut SceneMoveLevelsOut,
) -> u8 {
    if !mut_ptr_ok(out) || !ranges_disjoint(was, 16, out, 1) || !ranges_disjoint(now, 16, out, 1) {
        return 0;
    }
    let (Some(mw), Some(mn)) =
        (unsafe { array_ref::<f32, 16>(was) }, unsafe { array_ref::<f32, 16>(now) })
    else {
        return 0;
    };
    unsafe { *out = move_levels(mw, mn) };
    1
}

// ===========================================================================
// 5. Miri-Safe FFI Tests (Null, Misaligned, Aliasing & Round-Trip)
// ===========================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::MisalignedBuf;
    use core::ptr::{null, null_mut};

    #[test]
    fn ffi_null_and_misaligned_guards() {
        let mut mis = MisalignedBuf::<128>::zeroed();
        unsafe {
            assert_eq!(cxrs_p19_scene_audit_slice(100, 0, null_mut()), 0);
            assert_eq!(cxrs_p19_scene_audit_slice(100, 0, mis.mut_ptr::<SceneAuditSliceOut>()), 0);
            assert_eq!(cxrs_p19_scene_handle_probe(null(), HANDLE_TABLE_CAP, 1, null_mut()), 0);
            assert_eq!(cxrs_p19_scene_handle_drop(null_mut(), null_mut(), HANDLE_TABLE_CAP, 1), 0);
            assert_eq!(cxrs_p19_scene_handle_gen_invalidate(1, 1, null_mut()), 0);
            assert_eq!(
                cxrs_p19_scene_handle_gen_invalidate(1, 1, mis.mut_ptr::<SceneHandleGenOut>()),
                0
            );
            assert_eq!(cxrs_p19_scene_bone_cell_range(0, 4, 2, null_mut()), 0);
            assert_eq!(
                cxrs_p19_scene_bone_cell_range(0, 4, 2, mis.mut_ptr::<SceneBoneCellOut>()),
                0
            );
            assert_eq!(cxrs_p19_scene_move_levels(null(), null(), null_mut()), 0);
            assert_eq!(cxrs_p19_scene_caster_classify(1, 0, 1, 0, 0, -1, 0, 0, 0, 1, null_mut()), 0);
            assert_eq!(cxrs_p19_scene_envmap_copy_resref(null(), 0, null_mut()), 0);
            assert_eq!(cxrs_p19_scene_envmap_step_decision(1, 1, 0, 0, 0, 0, null_mut()), 0);
            assert_eq!(cxrs_p19_scene_dangly_accumulate(null_mut(), 1.0, 0.1), 0);
            assert_eq!(cxrs_p19_scene_dangly_accumulate(mis.mut_ptr::<f32>(), 1.0, 0.1), 0);
            assert_eq!(cxrs_p19_scene_sky_unit_masks(null(), 4096, 0, null_mut()), 0);
            assert_eq!(cxrs_p19_scene_sky_park_offset(0.0, 0.0, 0.0, 0.0, 0.0, 0.0, null_mut()), 0);
            assert_eq!(cxrs_p19_scene_select_pass_wind(1, 1.0, 0.0, 0.0, 0.0, null_mut()), 0);
        }
    }

    #[test]
    fn ffi_aliasing_guards_reject_overlapping_buffers() {
        let mut keys = [3u64, 1, 2, 0];
        let mut bones = [0u32; BONE_FLOATS as usize];
        let mut vis = [0i32; 4];
        let rank = [0i32; 4];
        let mut pub_out = SceneBonePublishOut::default();
        let mut resref = [0u8; ENVMAP_RESREF_BYTES];
        unsafe {
            assert_eq!(
                cxrs_p19_scene_radix_sort_order_keys(keys.as_mut_ptr(), keys.as_mut_ptr(), 4, u64::MAX, 1),
                255
            );
            assert_eq!(
                cxrs_p19_scene_copy_bone_mask(bones.as_mut_ptr(), bones.as_ptr(), u64::MAX),
                0
            );
            assert_eq!(
                cxrs_p19_scene_bone_publish_slot(
                    bones.as_ptr(),
                    bones.as_mut_ptr(),
                    bones.as_mut_ptr(),
                    bones.as_mut_ptr(),
                    1,
                    1,
                    0,
                    0,
                    0,
                    &mut pub_out,
                ),
                0
            );
            assert_eq!(
                cxrs_p19_scene_sort_visible(vis.as_mut_ptr(), vis.as_mut_ptr(), 4, rank.as_ptr(), 4),
                0
            );
            assert_eq!(
                cxrs_p19_scene_envmap_copy_resref(resref.as_ptr(), ENVMAP_RESREF_BYTES, resref.as_mut_ptr()),
                0
            );
        }
    }

    #[test]
    fn ffi_roundtrips_under_miri() {
        assert_eq!(cxrs_p19_scene_slot_bit(6), 128);
        assert_eq!(cxrs_p19_scene_pal_slot_bit(2), 2048);
        assert_eq!(cxrs_p19_scene_next_record_own_cap(4097, 4096), 8192);
        assert_eq!(cxrs_p19_scene_sky_record_slot(8192, 3), 8195);
        assert_eq!(cxrs_p19_scene_next_bone_cap(17, 16, 16), 32);
        assert_eq!(cxrs_p19_scene_bone_offset_floats(2), 2048);
        assert_eq!(cxrs_p19_scene_bone_slot_from_index(-1, 8), -1);

        let mut slice_out = SceneAuditSliceOut::default();
        assert_eq!(unsafe { cxrs_p19_scene_audit_slice(1000, 0, &mut slice_out) }, 1);
        assert_eq!(slice_out.from, 0);
        assert_eq!(slice_out.to, 16);

        let a = [1.0f32, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];
        let mut b = a;
        b[12] = 0.02;
        let mut mv = SceneMoveLevelsOut::default();
        assert_eq!(unsafe { cxrs_p19_scene_move_levels(a.as_ptr(), b.as_ptr(), &mut mv) }, 1);
        assert_eq!(mv.caster_moved, 1);
        assert_eq!(mv.mover_moved, 1);
        assert_eq!(mv.teleported, 0);

        let mut acc = 0.0f32;
        assert_eq!(unsafe { cxrs_p19_scene_dangly_accumulate(&mut acc, f32::NAN, 0.01) }, 0);
        assert_eq!(unsafe { cxrs_p19_scene_dangly_accumulate(&mut acc, 0.05, 0.01) }, 1);

        let mut env_dst = [0xAAu8; ENVMAP_RESREF_BYTES];
        let src = b"chrome1\0junkjunk!";
        assert_eq!(
            unsafe { cxrs_p19_scene_envmap_copy_resref(src.as_ptr(), src.len(), env_dst.as_mut_ptr()) },
            1
        );
        assert_eq!(unsafe { cxrs_p19_scene_envmap_resref_len(env_dst.as_ptr()) }, 7);
        assert!(env_dst[7..].iter().all(|&x| x == 0));

        let mut vis = [3i32, 0, 2, 1];
        let mut tmp = [0i32; 4];
        let rank = [7i32, 2, 5, 300];
        let cls_end = [100i32, 100, 400, 400, 400];
        let mut vs = [0i32; 5];
        let mut ve = [0i32; 5];
        let mut vm = [0i32; 4];
        let total = unsafe {
            cxrs_p19_scene_sort_cut_mark_visible(
                vis.as_mut_ptr(),
                tmp.as_mut_ptr(),
                4,
                rank.as_ptr(),
                4,
                cls_end.as_ptr(),
                vs.as_mut_ptr(),
                ve.as_mut_ptr(),
                vm.as_mut_ptr(),
                4,
                9,
            )
        };
        assert_eq!(total, 4);
        assert_eq!(vis, [1, 2, 0, 3]);
        assert_eq!(vs[0], 0);
        assert_eq!(ve[0], 3);
        assert_eq!(vs[2], 3);
        assert_eq!(ve[2], 4);
        assert_eq!(vm, [9, 9, 9, 9]);
    }
}
