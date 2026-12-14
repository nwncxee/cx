//! Phase 17 Slice 4 (`alloy_seam_p17`) C ABI exports and Miri alignment-guard tests for
//! `cx_core::alloy_seam_core` and `cx_host::services::alloy_seam`:
//! - `SeamRustService` (`PostPresent` quarantine & period hooks, boot verdict)
//! - `SeamShell` Verus-verified 4-kind FIFO quarantine ring, overflow drain, and held set
//! - `PartShell` slot/range validation and pool accounting
//! - `SeamVtables` / `SeamRegistry` / `Facade` validation, address-point bitmap checks, and refusal counters
//! - `SeamHit` / `VisualXform` overflow-free capacity & finite-float helpers
//!
//! All multi-field struct outputs are returned via out-pointers for Win64 ABI compliance.

use core::mem::size_of;

use cx_core::alloy::seam::{
    FactoryReadinessVerdict, FirstReportOutcome, HitIgnoreBitCoords, PointBitCheck,
    Pow2CountOutcome, RingRetireResult, RingReuseResult, SeamCensusSnapshot,
    VISUAL_XFORM_ADJUST_CHANNELS, VisualAnglesResult, VisualXformAdjustResult,
    VtableValidationResult, aabb_is_degenerate, aabb_surface_area, crosses_scene_boundary,
    dangler_key, factory_readiness_verdict, first_report_bit, held_runaway, hit_ignore_bit_coords,
    hit_ignore_hash, hit_memo_buf_cap, hit_memo_can_use, hit_memo_next_slot, hit_ray_is_valid,
    next_ignore_cap, part_get_world_slot_from_offset, part_in_range, point_bit_check,
    quarantine_elapsed_u32, registry_check_replace, registry_check_slot, retire_part_policy,
    visual_xform_adjust_step, visual_xform_angles, visual_xform_sanitize_scale,
};
use cx_host::runtime::frame::FrameHost;
use cx_host::runtime::hooks::HookManager;
use cx_host::services::alloy::seam::{
    PeriodEmitCb, QuarantineTickCb, SeamRustService, census_snapshot, frame_advance, frame_no,
    note_alien_call, note_base_destructor, note_foreign_array, note_hit_too_deep, note_poison_call,
    note_redundant_retire, note_stale_call, note_unimplemented, part_note_after_death,
    part_note_alloc, part_note_drain_to_spare, part_note_retire, period_step, set_callbacks,
    set_stood_down, shell_drop_all_pop, shell_note_alloc, shell_pop_expired_overflow, shell_retire,
    shell_try_reuse, stood_down, vtable_by_value, vtable_digest, vtable_layout_words_for_os,
    vtable_live_slots_for_os, vtable_logical, vtable_offset_to_top, vtable_order_len,
    vtable_selfcheck,
};

use crate::host::services::init_rust_service;

#[inline]
fn mut_ptr_ok<T>(p: *mut T) -> bool {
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
unsafe fn opt_fn<T: Copy>(addr: usize) -> Option<T> {
    if addr == 0 || size_of::<T>() != size_of::<usize>() {
        None
    } else {
        let p = core::ptr::with_exposed_provenance::<()>(addr);
        Some(unsafe { core::mem::transmute_copy::<*const (), T>(&p) })
    }
}

// ===========================================================================
// 1. SeamRustService & Boot Verdict
// ===========================================================================

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_sm_init(
    hooks: *mut HookManager,
    frames: *mut FrameHost,
    quarantine_cb: usize,
    period_cb: usize,
) -> u8 {
    if !mut_ptr_ok(hooks) || !mut_ptr_ok(frames) {
        return 0;
    }
    set_callbacks(
        unsafe { opt_fn::<QuarantineTickCb>(quarantine_cb) },
        unsafe { opt_fn::<PeriodEmitCb>(period_cb) },
    );
    let mut svc = SeamRustService;
    unsafe { init_rust_service(&mut svc, hooks, frames) }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_sm_stood_down() -> u8 {
    u8::from(stood_down())
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_sm_set_stood_down(v: u8) {
    set_stood_down(v != 0);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_sm_frame_no() -> u32 {
    frame_no()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_sm_frame_advance() -> u32 {
    frame_advance()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_sm_period_step() -> u8 {
    u8::from(period_step())
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_sm_factory_readiness(
    selfcheck_ok: u8,
    has_new_object: u8,
    has_new_string: u8,
    has_scene_hooks: u8,
    vtables_built: u8,
    out: *mut FactoryReadinessVerdict,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe {
        *out = factory_readiness_verdict(
            selfcheck_ok != 0,
            has_new_object != 0,
            has_new_string != 0,
            has_scene_hooks != 0,
            vtables_built != 0,
        );
    }
    1
}

// ===========================================================================
// 2. SeamShell Quarantine Ring, Overflow & Held Pool
// ===========================================================================

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_sm_quarantine_elapsed(current_frame: u32, retired_frame: u32) -> u8 {
    u8::from(quarantine_elapsed_u32(current_frame, retired_frame))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_sm_held_runaway(count: u64) -> u8 {
    u8::from(held_runaway(count))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_sm_shell_try_reuse(kind: u8, out: *mut RingReuseResult) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = shell_try_reuse(kind) };
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_sm_shell_note_alloc() {
    shell_note_alloc();
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_sm_shell_retire(
    shell: usize,
    kind: u8,
    state: u8,
    scenes: u8,
    out: *mut RingRetireResult,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = shell_retire(shell, kind, state, scenes) };
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_sm_shell_pop_expired_overflow() -> usize {
    shell_pop_expired_overflow()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_sm_shell_drop_all_pop() -> usize {
    shell_drop_all_pop()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_sm_note_foreign_array() -> i64 {
    note_foreign_array()
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_sm_first_report_bit(
    reported_mask: u32,
    logical: i32,
    out: *mut FirstReportOutcome,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = first_report_bit(reported_mask, logical) };
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_sm_dangler_key(retired_by: i32, caller: i32, logical: i32) -> u64 {
    dangler_key(retired_by, caller, logical)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_sm_crosses_boundary(scene_history: u8, target_is_world: u8) -> u8 {
    u8::from(crosses_scene_boundary(scene_history, target_is_world != 0))
}

// ===========================================================================
// 3. PartShell Slot Validation, Range & Pool Accounting
// ===========================================================================

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_sm_part_get_world_slot(byte_offset: i32) -> i32 {
    part_get_world_slot_from_offset(byte_offset)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_sm_part_in_range(part: i32, first: i32, count: i32) -> u8 {
    u8::from(part_in_range(part, first, count))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_sm_part_retire_policy(scene_kinds: u8) -> u8 {
    retire_part_policy(scene_kinds)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_sm_part_note_alloc(from_spare: u8) {
    part_note_alloc(from_spare != 0);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_sm_part_note_retire(
    held: u8,
    out: *mut Pow2CountOutcome,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = part_note_retire(held != 0) };
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_sm_part_note_drain_to_spare() {
    part_note_drain_to_spare();
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_sm_part_note_after_death(out: *mut Pow2CountOutcome) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = part_note_after_death() };
    1
}

// ===========================================================================
// 4. Vtable Descriptors, Registry, PointBit & Refusal/Census Counters
// ===========================================================================

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_sm_vtable_selfcheck(out: *mut VtableValidationResult) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = vtable_selfcheck() };
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_sm_vtable_logical(table: u8, linux_slot: i32) -> i32 {
    vtable_logical(table, linux_slot)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_sm_vtable_by_value(logical: i32) -> u8 {
    u8::from(vtable_by_value(logical))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_sm_vtable_offset_to_top(table: u8) -> i32 {
    vtable_offset_to_top(table)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_sm_vtable_order_len(table: u8, is_windows: u8) -> usize {
    vtable_order_len(table, is_windows != 0)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_sm_vtable_layout_words(is_windows: u8) -> usize {
    vtable_layout_words_for_os(is_windows != 0)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_sm_vtable_live_slots(is_windows: u8) -> usize {
    vtable_live_slots_for_os(is_windows != 0)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_sm_vtable_digest() -> u64 {
    vtable_digest()
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_sm_point_bit_check(
    vptr: usize,
    table_base: usize,
    table_bytes: usize,
    point_bits_len: usize,
    out: *mut PointBitCheck,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = point_bit_check(vptr, table_base, table_bytes, point_bits_len) };
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_sm_registry_check_slot(
    logical_id: i32,
    existing_impl: usize,
    new_impl: usize,
) -> u8 {
    registry_check_slot(logical_id, existing_impl, new_impl)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_sm_registry_check_replace(
    symbol_len: usize,
    handler: usize,
    already_replaced: u8,
) -> u8 {
    registry_check_replace(symbol_len, handler, already_replaced != 0)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_sm_note_unimplemented(out: *mut Pow2CountOutcome) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = note_unimplemented() };
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_sm_note_poison_call() -> i64 {
    note_poison_call()
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_sm_note_stale_call(out: *mut Pow2CountOutcome) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = note_stale_call() };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_sm_note_alien_call(out: *mut Pow2CountOutcome) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = note_alien_call() };
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_sm_note_redundant_retire() -> i64 {
    note_redundant_retire()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_sm_note_base_destructor() -> i64 {
    note_base_destructor()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_sm_note_hit_too_deep() -> i64 {
    note_hit_too_deep()
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_sm_census_snapshot(out: *mut SeamCensusSnapshot) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = census_snapshot() };
    1
}

// ===========================================================================
// 5. SeamHit, AABB & VisualXform Helpers
// ===========================================================================

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_sm_hit_ray_valid(
    fx: f32,
    fy: f32,
    fz: f32,
    tx: f32,
    ty: f32,
    tz: f32,
) -> u8 {
    u8::from(hit_ray_is_valid([fx, fy, fz], [tx, ty, tz]))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_sm_hit_next_ignore_cap(current_cap: usize, need: usize) -> usize {
    next_ignore_cap(current_cap, need)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_sm_hit_ignore_bit_coords(
    obj_index: i32,
    bitset_words: usize,
    out: *mut HitIgnoreBitCoords,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = hit_ignore_bit_coords(obj_index, bitset_words) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_sm_hit_ignore_hash(ptrs: *const u64, count: usize) -> u64 {
    let Some(slice) = (unsafe { slice_from_raw(ptrs, count) }) else {
        return 0;
    };
    hit_ignore_hash(slice)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_sm_hit_memo_can_use(depth: usize, eff_ignore: usize) -> u8 {
    u8::from(hit_memo_can_use(depth, eff_ignore))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_sm_hit_memo_next_slot(cur: usize) -> usize {
    hit_memo_next_slot(cur)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_sm_hit_memo_buf_cap(cur_len: usize, eff_ignore: usize) -> usize {
    hit_memo_buf_cap(cur_len, eff_ignore)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_sm_aabb_is_degenerate(
    min_x: f32,
    min_y: f32,
    min_z: f32,
    max_x: f32,
    max_y: f32,
    max_z: f32,
) -> u8 {
    u8::from(aabb_is_degenerate(
        [min_x, min_y, min_z],
        [max_x, max_y, max_z],
    ))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_sm_aabb_surface_area(
    min_x: f32,
    min_y: f32,
    min_z: f32,
    max_x: f32,
    max_y: f32,
    max_z: f32,
) -> f32 {
    aabb_surface_area([min_x, min_y, min_z], [max_x, max_y, max_z])
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_sm_visual_sanitize_scale(raw: f32) -> f32 {
    visual_xform_sanitize_scale(raw)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_sm_visual_angles(
    x: f32,
    y: f32,
    z: f32,
    out: *mut VisualAnglesResult,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = visual_xform_angles(x, y, z) };
    1
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_p17_sm_visual_adjust(
    pos_x: f32,
    pos_y: f32,
    pos_z: f32,
    qx: f32,
    qy: f32,
    qz: f32,
    qw: f32,
    scale: f32,
    lerped9: *const f32,
    target9: *const f32,
    out: *mut VisualXformAdjustResult,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    let Some(l_slice) = (unsafe { slice_from_raw(lerped9, VISUAL_XFORM_ADJUST_CHANNELS) }) else {
        return 0;
    };
    let Some(t_slice) = (unsafe { slice_from_raw(target9, VISUAL_XFORM_ADJUST_CHANNELS) }) else {
        return 0;
    };
    let mut l_arr = [0.0f32; VISUAL_XFORM_ADJUST_CHANNELS];
    let mut t_arr = [0.0f32; VISUAL_XFORM_ADJUST_CHANNELS];
    l_arr.copy_from_slice(l_slice);
    t_arr.copy_from_slice(t_slice);
    unsafe {
        *out = visual_xform_adjust_step(
            [pos_x, pos_y, pos_z],
            [qx, qy, qz, qw],
            scale,
            &l_arr,
            &t_arr,
        );
    }
    1
}

// ===========================================================================
// Unit & Miri Tests
// ===========================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use core::ptr;
    use cx_core::alloy::seam::{
        BOOT_MISSING_SCENE, BOOT_READY, FACADE_KIND_OBJECT, HIT_IGNORE_MAX_CAP, PART_RETIRE_HOLD,
        PART_RETIRE_QUARANTINE, QUARANTINE_FRAMES, REG_ERR_BAD_SLOT, REG_ERR_BAD_SYMBOL,
        REG_ERR_CONFLICT, REG_ERR_NULL_IMPL, REG_OK, SCENE_IN_GUI, SCENE_IN_WORLD,
        SHELL_RETIRE_HELD, SHELL_RETIRE_RING, STATE_LIVE,
    };

    use crate::test_util::MisalignedBuf;

    #[test]
    fn ffi_alloy_seam_end_to_end_and_null_guards() {
        unsafe {
            assert_eq!(cxrs_p17_sm_init(ptr::null_mut(), ptr::null_mut(), 0, 0), 0);

            // Vtable selfcheck + slot queries.
            let mut vt = VtableValidationResult::default();
            assert_eq!(cxrs_p17_sm_vtable_selfcheck(&mut vt), 1);
            assert_eq!(vt.ok, 1);
            assert_eq!(cxrs_p17_sm_vtable_selfcheck(ptr::null_mut()), 0);
            assert_eq!(cxrs_p17_sm_vtable_logical(4, 4), cxrs_p17_sm_vtable_logical(3, 94));
            assert_eq!(cxrs_p17_sm_vtable_by_value(cxrs_p17_sm_vtable_logical(0, 25)), 1);
            assert_eq!(cxrs_p17_sm_vtable_offset_to_top(4), -0x4c0);
            assert_eq!(cxrs_p17_sm_vtable_order_len(0, 0), 94);
            assert_eq!(cxrs_p17_sm_vtable_order_len(0, 1), 93);
            assert_eq!(cxrs_p17_sm_vtable_live_slots(0), 512);
            assert_eq!(cxrs_p17_sm_vtable_live_slots(1), 454);
            assert_eq!(cxrs_p17_sm_vtable_layout_words(0), 2 * (12 + 512));

            // Factory readiness verdict.
            let mut fr = FactoryReadinessVerdict::default();
            assert_eq!(cxrs_p17_sm_factory_readiness(1, 1, 1, 1, 1, &mut fr), 1);
            assert_eq!(fr.ready, 1);
            assert_eq!(fr.missing_mask, BOOT_READY);
            assert_eq!(cxrs_p17_sm_factory_readiness(1, 1, 1, 0, 1, &mut fr), 1);
            assert_eq!(fr.ready, 0);
            assert_eq!(fr.missing_mask, BOOT_MISSING_SCENE);
            assert_eq!(cxrs_p17_sm_factory_readiness(1, 1, 1, 1, 1, ptr::null_mut()), 0);

            // Registry validation.
            assert_eq!(cxrs_p17_sm_registry_check_slot(-1, 0, 0x10), REG_ERR_BAD_SLOT);
            assert_eq!(cxrs_p17_sm_registry_check_slot(1, 0, 0), REG_ERR_NULL_IMPL);
            assert_eq!(cxrs_p17_sm_registry_check_slot(1, 0x10, 0x20), REG_ERR_CONFLICT);
            assert_eq!(cxrs_p17_sm_registry_check_slot(1, 0x10, 0x10), REG_OK);
            assert_eq!(cxrs_p17_sm_registry_check_replace(0, 0x10, 0), REG_ERR_BAD_SYMBOL);
            assert_eq!(cxrs_p17_sm_registry_check_replace(5, 0, 0), REG_ERR_NULL_IMPL);
            assert_eq!(cxrs_p17_sm_registry_check_replace(5, 0x10, 1), REG_ERR_CONFLICT);
            assert_eq!(cxrs_p17_sm_registry_check_replace(5, 0x10, 0), REG_OK);

            // Shell quarantine ring + held + DropAll round-trip.
            let mut rr = RingRetireResult::default();
            cxrs_p17_sm_shell_note_alloc();
            assert_eq!(
                cxrs_p17_sm_shell_retire(0x5000, FACADE_KIND_OBJECT, STATE_LIVE, SCENE_IN_WORLD, &mut rr),
                1
            );
            assert_eq!(rr.action, SHELL_RETIRE_RING);
            cxrs_p17_sm_shell_note_alloc();
            assert_eq!(
                cxrs_p17_sm_shell_retire(0x6000, FACADE_KIND_OBJECT, STATE_LIVE, SCENE_IN_GUI, &mut rr),
                1
            );
            assert_eq!(rr.action, SHELL_RETIRE_HELD);
            assert_eq!(cxrs_p17_sm_shell_retire(0x7000, 0, 1, 2, ptr::null_mut()), 0);

            let mut ru = RingReuseResult::default();
            assert_eq!(cxrs_p17_sm_shell_try_reuse(FACADE_KIND_OBJECT, &mut ru), 1);
            assert_eq!(ru.reused, 0);
            assert_eq!(cxrs_p17_sm_shell_try_reuse(FACADE_KIND_OBJECT, ptr::null_mut()), 0);

            assert_eq!(cxrs_p17_sm_quarantine_elapsed(100 + QUARANTINE_FRAMES - 1, 100), 0);
            assert_eq!(cxrs_p17_sm_quarantine_elapsed(100 + QUARANTINE_FRAMES, 100), 1);
            assert_eq!(cxrs_p17_sm_quarantine_elapsed(0, 1), 0);
            assert_eq!(cxrs_p17_sm_held_runaway(4096), 1);
            assert_eq!(cxrs_p17_sm_held_runaway(4095), 0);

            // Drain cleanup.
            let mut drained = 0usize;
            while cxrs_p17_sm_shell_drop_all_pop() != 0 {
                drained += 1;
            }
            assert!(drained >= 2);

            // PartShell helpers.
            assert_eq!(cxrs_p17_sm_part_get_world_slot(0x20), 4);
            assert_eq!(cxrs_p17_sm_part_get_world_slot(0x18), 3);
            assert_eq!(cxrs_p17_sm_part_get_world_slot(0x24), -1);
            assert_eq!(cxrs_p17_sm_part_in_range(i32::MAX, i32::MAX - 1, 5), 1);
            assert_eq!(cxrs_p17_sm_part_retire_policy(SCENE_IN_GUI), PART_RETIRE_HOLD);
            assert_eq!(cxrs_p17_sm_part_retire_policy(SCENE_IN_WORLD), PART_RETIRE_QUARANTINE);

            // PointBit, FirstReport, Hit, AABB, VisualXform.
            let mut pb = PointBitCheck::default();
            assert_eq!(cxrs_p17_sm_point_bit_check(0x2010, 0x2000, 64, 1, &mut pb), 1);
            assert_eq!(pb.valid, 1);
            assert_eq!(pb.bit_mask, 1u64 << 2);

            let mut frb = FirstReportOutcome::default();
            assert_eq!(cxrs_p17_sm_first_report_bit(0, 5, &mut frb), 1);
            assert_eq!(frb.is_first, 1);
            assert_eq!(cxrs_p17_sm_first_report_bit(frb.new_mask, 5, &mut frb), 1);
            assert_eq!(frb.is_first, 0);

            assert_eq!(cxrs_p17_sm_hit_ray_valid(0.0, 0.0, 0.0, 1.0, 2.0, 3.0), 1);
            assert_eq!(cxrs_p17_sm_hit_ray_valid(f32::NAN, 0.0, 0.0, 1.0, 2.0, 3.0), 0);
            assert_eq!(cxrs_p17_sm_hit_next_ignore_cap(0, 100), 128);
            assert_eq!(cxrs_p17_sm_hit_next_ignore_cap(64, HIT_IGNORE_MAX_CAP + 1), 0);

            let ptrs = [0x100u64, 0x200u64];
            assert_ne!(cxrs_p17_sm_hit_ignore_hash(ptrs.as_ptr(), ptrs.len()), 0);
            assert_eq!(cxrs_p17_sm_hit_ignore_hash(ptr::null(), 0), 0);
            assert_eq!(cxrs_p17_sm_hit_ignore_hash(ptr::null(), 4), 0);
            assert_eq!(cxrs_p17_sm_hit_ignore_hash(ptrs.as_ptr(), usize::MAX), 0);

            let mut bc = HitIgnoreBitCoords::default();
            assert_eq!(cxrs_p17_sm_hit_ignore_bit_coords(64, 2, &mut bc), 1);
            assert_eq!((bc.valid, bc.word, bc.mask), (1, 1, 1));

            assert_eq!(cxrs_p17_sm_aabb_surface_area(0.0, 0.0, 0.0, 2.0, 3.0, 4.0), 52.0);
            assert_eq!(cxrs_p17_sm_aabb_surface_area(5.0, 0.0, 0.0, 2.0, 3.0, 4.0), 0.0);
            assert_eq!(cxrs_p17_sm_aabb_is_degenerate(0.0, 0.0, 0.0, 0.0, 1.0, 1.0), 1);
            assert_eq!(cxrs_p17_sm_visual_sanitize_scale(f32::NAN), 1.0);

            let mut ang = VisualAnglesResult::default();
            assert_eq!(cxrs_p17_sm_visual_angles(f32::NAN, 0.5, 0.0, &mut ang), 1);
            assert_eq!((ang.x, ang.y, ang.z, ang.non_zero), (0.0, 0.5, 0.0, 1));

            let l9 = [2.0f32, 1.0, 1.0, 0.0, 0.0, 0.0, 3.0, 4.0, 5.0];
            let t9 = [2.0f32, 1.0, 1.0, 0.0, 0.0, 0.0, 3.0, 4.0, 5.0];
            let mut adj = VisualXformAdjustResult::default();
            assert_eq!(
                cxrs_p17_sm_visual_adjust(
                    1.0, 2.0, 3.0, 0.0, 0.0, 0.0, 1.0, 2.0,
                    l9.as_ptr(), t9.as_ptr(), &mut adj
                ),
                1
            );
            assert_eq!((adj.pos_x, adj.pos_y, adj.pos_z, adj.scale), (4.0, 6.0, 8.0, 4.0));
            assert_eq!((adj.has_rot, adj.lerping), (0, 0));

            let mut snap = SeamCensusSnapshot::default();
            assert_eq!(cxrs_p17_sm_census_snapshot(&mut snap), 1);
        }
    }

    #[test]
    fn ffi_alignment_guards_reject_misaligned_pointers_under_miri() {
        let mut a = MisalignedBuf::<512>::zeroed();
        let mut b = MisalignedBuf::<512>::zeroed();
        let l9 = [1.0f32; VISUAL_XFORM_ADJUST_CHANNELS];
        let mut adj = VisualXformAdjustResult::default();
        unsafe {
            assert_eq!(
                cxrs_p17_sm_init(a.mut_ptr::<HookManager>(), b.mut_ptr::<FrameHost>(), 0, 0),
                0
            );
            assert_eq!(
                cxrs_p17_sm_factory_readiness(1, 1, 1, 1, 1, a.mut_ptr::<FactoryReadinessVerdict>()),
                0
            );
            assert_eq!(cxrs_p17_sm_shell_try_reuse(0, a.mut_ptr::<RingReuseResult>()), 0);
            assert_eq!(
                cxrs_p17_sm_shell_retire(0x1000, 0, 1, 2, a.mut_ptr::<RingRetireResult>()),
                0
            );
            assert_eq!(
                cxrs_p17_sm_first_report_bit(0, 1, a.mut_ptr::<FirstReportOutcome>()),
                0
            );
            assert_eq!(
                cxrs_p17_sm_part_note_retire(0, a.mut_ptr::<Pow2CountOutcome>()),
                0
            );
            assert_eq!(
                cxrs_p17_sm_part_note_after_death(a.mut_ptr::<Pow2CountOutcome>()),
                0
            );
            assert_eq!(
                cxrs_p17_sm_vtable_selfcheck(a.mut_ptr::<VtableValidationResult>()),
                0
            );
            assert_eq!(
                cxrs_p17_sm_point_bit_check(0x1010, 0x1000, 64, 1, a.mut_ptr::<PointBitCheck>()),
                0
            );
            assert_eq!(
                cxrs_p17_sm_note_unimplemented(a.mut_ptr::<Pow2CountOutcome>()),
                0
            );
            assert_eq!(
                cxrs_p17_sm_note_stale_call(a.mut_ptr::<Pow2CountOutcome>()),
                0
            );
            assert_eq!(
                cxrs_p17_sm_note_alien_call(a.mut_ptr::<Pow2CountOutcome>()),
                0
            );
            assert_eq!(
                cxrs_p17_sm_census_snapshot(a.mut_ptr::<SeamCensusSnapshot>()),
                0
            );
            assert_eq!(
                cxrs_p17_sm_hit_ignore_bit_coords(0, 2, a.mut_ptr::<HitIgnoreBitCoords>()),
                0
            );
            assert_eq!(cxrs_p17_sm_hit_ignore_hash(a.ptr::<u64>(), 2), 0);
            assert_eq!(
                cxrs_p17_sm_visual_angles(0.0, 0.0, 0.0, a.mut_ptr::<VisualAnglesResult>()),
                0
            );
            assert_eq!(
                cxrs_p17_sm_visual_adjust(
                    0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 1.0,
                    l9.as_ptr(), l9.as_ptr(), a.mut_ptr::<VisualXformAdjustResult>()
                ),
                0
            );
            assert_eq!(
                cxrs_p17_sm_visual_adjust(
                    0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 1.0,
                    a.ptr::<f32>(), l9.as_ptr(), &mut adj
                ),
                0
            );
            assert_eq!(
                cxrs_p17_sm_visual_adjust(
                    0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 1.0,
                    l9.as_ptr(), b.ptr::<f32>(), &mut adj
                ),
                0
            );

            // Null-pointer rejections across all out-pointer exports & independent init args.
            assert_eq!(cxrs_p17_sm_init(ptr::null_mut(), b.mut_ptr::<FrameHost>(), 0, 0), 0);
            assert_eq!(cxrs_p17_sm_init(a.mut_ptr::<HookManager>(), ptr::null_mut(), 0, 0), 0);
            assert_eq!(cxrs_p17_sm_first_report_bit(0, 1, ptr::null_mut()), 0);
            assert_eq!(cxrs_p17_sm_part_note_retire(0, ptr::null_mut()), 0);
            assert_eq!(cxrs_p17_sm_part_note_after_death(ptr::null_mut()), 0);
            assert_eq!(cxrs_p17_sm_point_bit_check(0x1010, 0x1000, 64, 1, ptr::null_mut()), 0);
            assert_eq!(cxrs_p17_sm_note_unimplemented(ptr::null_mut()), 0);
            assert_eq!(cxrs_p17_sm_note_stale_call(ptr::null_mut()), 0);
            assert_eq!(cxrs_p17_sm_note_alien_call(ptr::null_mut()), 0);
            assert_eq!(cxrs_p17_sm_census_snapshot(ptr::null_mut()), 0);
            assert_eq!(cxrs_p17_sm_hit_ignore_bit_coords(0, 2, ptr::null_mut()), 0);
            assert_eq!(cxrs_p17_sm_visual_angles(0.0, 0.0, 0.0, ptr::null_mut()), 0);
            assert_eq!(
                cxrs_p17_sm_visual_adjust(
                    0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 1.0,
                    ptr::null(), l9.as_ptr(), &mut adj
                ),
                0
            );
            assert_eq!(
                cxrs_p17_sm_visual_adjust(
                    0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 1.0,
                    l9.as_ptr(), ptr::null(), &mut adj
                ),
                0
            );
            assert_eq!(
                cxrs_p17_sm_visual_adjust(
                    0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 1.0,
                    l9.as_ptr(), l9.as_ptr(), ptr::null_mut()
                ),
                0
            );
            // Shared read-only input pointer (lerped9 == target9) is valid under Miri.
            assert_eq!(
                cxrs_p17_sm_visual_adjust(
                    1.0, 2.0, 3.0, 0.0, 0.0, 0.0, 1.0, 1.0,
                    l9.as_ptr(), l9.as_ptr(), &mut adj
                ),
                1
            );
        }
    }
}
