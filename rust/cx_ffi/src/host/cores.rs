//! Phase 11 slice 4 FFI entry points (`pointer_track`, `cursor_key`, `tab_target`, `interact`).

use cx_core::camera::cursor_key::{CursorKeyMachine, cursor_key_new, is_alt_name};
use cx_core::services::interact::{
    InteractLedger, PickResult, QueuedActionDesc, ThingDesc, action_type, encloses,
    nearest_on_outline, walk_point,
};
use cx_core::ui::pointer_track::{
    CaptureEndPlan, CursorHoldState, PointerFeedResult, PointerTrackState, cursor_hold_new,
    plan_capture_end, pointer_track_new,
};
use cx_core::camera::tab_target::{
    Candidate, CastEvent, CastMode, DropReason, FrameRects, TargetFilter, cancel_mask_add_label,
    click, cycle, decide, effective_cast_mode, follow_attack_target, idle_remaining,
    is_double_click_hit, layout_frame, passes, pick_nearest_hostile, should_auto_retarget_on_drop,
    should_cancel_queued_action, should_cycle_on_release, should_drop,
};
use cx_host::platform::sync::{LazyGlobal, SpinMutex};

use crate::host::services::slice_or_empty;
use crate::host::services_host::fn_from_usize;

type SeesCb = unsafe extern "C" fn(
    ctx: usize,
    fx: f32,
    fy: f32,
    fz: f32,
    tx: f32,
    ty: f32,
    tz: f32,
) -> u8;

static INTERACT_LEDGER: LazyGlobal<SpinMutex<InteractLedger>> = LazyGlobal::new();

#[inline]
fn interact_lock() -> &'static SpinMutex<InteractLedger> {
    INTERACT_LEDGER.get_or_init(|| SpinMutex::new(InteractLedger::new()))
}

#[inline]
unsafe fn typed_slice_or_empty<'a, T>(ptr: *const T, len: usize) -> &'a [T] {
    if ptr.is_null() || len == 0 {
        &[]
    } else {
        unsafe { core::slice::from_raw_parts(ptr, len) }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_pointer_track_init(out: *mut PointerTrackState) {
    if !out.is_null() {
        unsafe { *out = pointer_track_new() };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_pointer_track_begin(
    st: *mut PointerTrackState,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    warped: u8,
) {
    if !st.is_null() {
        unsafe { (*st).begin(x, y, w, h, warped != 0) };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_pointer_track_size(st: *mut PointerTrackState, w: i32, h: i32) {
    if !st.is_null() {
        unsafe { (*st).size(w, h) };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_pointer_track_arm_release_warp(
    st: *mut PointerTrackState,
    rx: i32,
    ry: i32,
) {
    if !st.is_null() {
        unsafe { (*st).arm_release_warp(rx, ry) };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_pointer_capture_plan_end(
    own_track: u8,
    was_active: u8,
    has_restore_pos: u8,
    still_held_after: u8,
    was_held: u8,
    want_shown: i32,
    out: *mut CaptureEndPlan,
) {
    if !out.is_null() {
        unsafe {
            *out = plan_capture_end(
                own_track != 0,
                was_active != 0,
                has_restore_pos != 0,
                still_held_after != 0,
                was_held != 0,
                want_shown,
            );
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_pointer_track_feed(
    st: *mut PointerTrackState,
    x: i32,
    y: i32,
    out: *mut PointerFeedResult,
) -> u8 {
    if st.is_null() {
        if !out.is_null() {
            unsafe { *out = PointerFeedResult::default() };
        }
        return 0;
    }
    let res = unsafe { (*st).feed(x, y) };
    if !out.is_null() {
        unsafe { *out = res };
    }
    res.moved
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_cursor_hold_init(out: *mut CursorHoldState) {
    if !out.is_null() {
        unsafe { *out = cursor_hold_new() };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_cursor_hold_begin(st: *mut CursorHoldState, shown: i32) {
    if !st.is_null() {
        unsafe { (*st).begin(shown) };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_cursor_hold_ask(st: *mut CursorHoldState, toggle: i32) -> i32 {
    if st.is_null() {
        0
    } else {
        unsafe { (*st).ask(toggle) }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_cursor_hold_end(st: *mut CursorHoldState) -> i32 {
    if st.is_null() {
        0
    } else {
        unsafe { (*st).end() }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_cursor_key_init(out: *mut CursorKeyMachine) {
    if !out.is_null() {
        unsafe { *out = cursor_key_new() };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_cursor_key_reset(st: *mut CursorKeyMachine) {
    if !st.is_null() {
        unsafe { (*st).reset() };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_cursor_key_feed(
    st: *mut CursorKeyMachine,
    ev_kind: u8,
    code: i32,
    repeat: u8,
    gate_open: u8,
    mode_valid: u8,
    bound_a: i32,
    bound_b: i32,
    alt_toggle: u8,
    is_modifier: u8,
) -> u8 {
    if st.is_null() {
        return 0;
    }
    u8::from(unsafe {
        (*st).feed(
            ev_kind,
            code,
            repeat,
            gate_open != 0,
            mode_valid != 0,
            bound_a,
            bound_b,
            alt_toggle != 0,
            is_modifier != 0,
        )
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_cursor_key_freed(
    st: *const CursorKeyMachine,
    mode_valid: u8,
    alt_toggle: u8,
) -> u8 {
    if st.is_null() {
        return 0;
    }
    u8::from(unsafe { (*st).freed(mode_valid != 0, alt_toggle != 0) })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_cursor_key_is_alt_name(ptr: *const u8, len: usize) -> u8 {
    u8::from(is_alt_name(unsafe { slice_or_empty(ptr, len) }))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_tab_target_click(
    kind: u8,
    dead: u8,
    hostile: u8,
    party: u8,
    filter: u8,
    objects: u8,
    already_locked: u8,
    double_click: u8,
    action_held: u8,
    click_attack: u8,
) -> u8 {
    click(
        kind,
        dead != 0,
        hostile != 0,
        party != 0,
        TargetFilter::from_u8(filter),
        objects != 0,
        already_locked != 0,
        double_click != 0,
        action_held != 0,
        click_attack != 0,
    ) as u8
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_tab_target_effective_cast_mode(mode: u8, select_key_held: u8) -> u8 {
    let m = match mode {
        1 => CastMode::Quick,
        2 => CastMode::Preview,
        _ => CastMode::Normal,
    };
    effective_cast_mode(m, select_key_held != 0) as u8
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_tab_target_should_cycle_on_release(
    used_as_modifier: u8,
    held_ms: u64,
    hold_threshold_ms: u64,
) -> u8 {
    u8::from(should_cycle_on_release(
        used_as_modifier != 0,
        held_ms,
        hold_threshold_ms,
    ))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_tab_target_is_double_click_hit(
    last_id: u32,
    id: u32,
    elapsed_ms: u64,
    window_ms: u64,
) -> u8 {
    u8::from(is_double_click_hit(last_id, id, elapsed_ms, window_ms))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_tab_target_should_drop(
    kind: u8,
    dead: u8,
    hostile: u8,
    party: u8,
    filter: u8,
    in_view: u8,
    allow_offscreen: u8,
    in_combat: u8,
    idle_ms: i64,
    clear_after_sec: f32,
) -> u8 {
    should_drop(
        kind,
        dead != 0,
        hostile != 0,
        party != 0,
        TargetFilter::from_u8(filter),
        in_view != 0,
        allow_offscreen != 0,
        in_combat != 0,
        idle_ms,
        clear_after_sec,
    ) as u8
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_tab_target_cancel_mask_add(
    mask: u64,
    row: u16,
    label_ptr: *const u8,
    label_len: usize,
) -> u64 {
    cancel_mask_add_label(mask, row, unsafe { slice_or_empty(label_ptr, label_len) })
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_tab_target_should_cancel_action(
    action_type: u16,
    cancel_mask: u64,
    target_id: u32,
    invalid_target_id: u32,
) -> u8 {
    u8::from(should_cancel_queued_action(
        action_type,
        cancel_mask,
        target_id,
        invalid_target_id,
    ))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_tab_target_idle_remaining(
    in_combat: u8,
    idle_ms: i64,
    clear_after_sec: f32,
) -> f32 {
    idle_remaining(in_combat != 0, idle_ms, clear_after_sec)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_tab_target_layout_frame(
    vw: f32,
    vh: f32,
    scale: f32,
    placed: u8,
    saved_x: f32,
    saved_y: f32,
    has_portrait: u8,
    portrait_aspect: f32,
    text_h: f32,
    out: *mut FrameRects,
) {
    if !out.is_null() {
        unsafe {
            *out = layout_frame(
                vw,
                vh,
                scale,
                placed != 0,
                saved_x,
                saved_y,
                has_portrait != 0,
                portrait_aspect,
                text_h,
            );
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_tab_target_decide(
    mode: u8,
    has_lock: u8,
    takes_object: u8,
    allows_ground: u8,
    manual_area: u8,
    ev: u8,
) -> u8 {
    let m = match mode {
        1 => CastMode::Quick,
        2 => CastMode::Preview,
        _ => CastMode::Normal,
    };
    let e = match ev {
        1 => CastEvent::Release,
        2 => CastEvent::Cancel,
        _ => CastEvent::Open,
    };
    decide(m, has_lock != 0, takes_object != 0, allows_ground != 0, manual_area != 0, e) as u8
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_tab_target_passes(
    c: *const Candidate,
    filter: u8,
    objects: u8,
    max_range: f32,
) -> u8 {
    if c.is_null() {
        return 0;
    }
    u8::from(passes(unsafe { &*c }, TargetFilter::from_u8(filter), objects != 0, max_range))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_tab_target_cycle(
    live_ptr: *const Candidate,
    live_len: usize,
    filter: u8,
    objects: u8,
    max_range: f32,
    held: u32,
    reverse: u8,
    ring_ptr: *mut u32,
    ring_cap: usize,
    ring_count: *mut i32,
) -> u32 {
    if ring_ptr.is_null() || ring_cap == 0 || ring_count.is_null() {
        return held;
    }
    let live = unsafe { typed_slice_or_empty(live_ptr, live_len) };
    let ring = unsafe { core::slice::from_raw_parts_mut(ring_ptr, ring_cap) };
    let mut rc = unsafe { (*ring_count).max(0) as usize };
    let next = cycle(
        live,
        TargetFilter::from_u8(filter),
        objects != 0,
        max_range,
        held,
        reverse != 0,
        ring,
        &mut rc,
    );
    unsafe { *ring_count = rc as i32 };
    next
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_tab_target_follow_attack(
    auto_target: u8,
    filter: u8,
    objects: u8,
    cur_lock: u32,
    cur_lock_auto: u8,
    prev_ai_target: u32,
    ai_target: u32,
    ai_target_kind: u8,
    ai_target_hostile: u8,
) -> u32 {
    follow_attack_target(
        auto_target != 0,
        TargetFilter::from_u8(filter),
        objects != 0,
        cur_lock,
        cur_lock_auto != 0,
        prev_ai_target,
        ai_target,
        ai_target_kind,
        ai_target_hostile != 0,
    )
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_tab_target_should_auto_retarget(
    auto_target: u8,
    drop_reason: u8,
    kind: u8,
    hostile: u8,
    filter: u8,
) -> u8 {
    let reason = match drop_reason {
        1 => DropReason::Dead,
        2 => DropReason::Filter,
        3 => DropReason::OffScreen,
        4 => DropReason::OutOfCombat,
        _ => DropReason::None,
    };
    u8::from(should_auto_retarget_on_drop(
        auto_target != 0,
        reason,
        kind,
        hostile != 0,
        TargetFilter::from_u8(filter),
    ))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_tab_target_pick_nearest_hostile(
    live_ptr: *const Candidate,
    live_len: usize,
    combat_mask: u64,
    max_range: f32,
    exclude_id: u32,
) -> u32 {
    let live = unsafe { typed_slice_or_empty(live_ptr, live_len) };
    pick_nearest_hostile(live, combat_mask, max_range, exclude_id)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_interact_reset() {
    interact_lock().lock().reset();
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_interact_conversation_opened(id: u32) {
    interact_lock().lock().conversation_opened(id);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_interact_area_loaded() {
    interact_lock().lock().area_loaded();
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_interact_key_up(code: i32) {
    interact_lock().lock().key_up(code);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_interact_key_down_gate(code: i32, repeat: u8) -> u8 {
    u8::from(interact_lock().lock().key_down_gate(code, repeat != 0))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_interact_action_type(
    kind: u8,
    leads_away: u8,
    open: u8,
    destroyed: u8,
    dead: u8,
    toggle_door: u8,
) -> u16 {
    action_type(
        kind,
        leads_away != 0,
        open != 0,
        destroyed != 0,
        dead != 0,
        toggle_door != 0,
    )
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_interact_encloses(
    outline_ptr: *const [f32; 3],
    outline_len: usize,
    px: f32,
    py: f32,
) -> u8 {
    let outline = unsafe { typed_slice_or_empty(outline_ptr, outline_len) };
    u8::from(encloses(outline, px, py))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_interact_nearest_on_outline(
    outline_ptr: *const [f32; 3],
    outline_len: usize,
    fx: f32,
    fy: f32,
    fz: f32,
    out_xyz: *mut [f32; 3],
) {
    let outline = unsafe { typed_slice_or_empty(outline_ptr, outline_len) };
    let r = nearest_on_outline(outline, [fx, fy, fz]);
    if !out_xyz.is_null() {
        unsafe { *out_xyz = r };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_interact_walk_point(
    pos_x: f32,
    pos_y: f32,
    pos_z: f32,
    outline_ptr: *const [f32; 3],
    outline_len: usize,
    px: f32,
    py: f32,
    pz: f32,
    out_xyz: *mut [f32; 3],
) {
    let outline = if outline_ptr.is_null() || outline_len == 0 {
        None
    } else {
        Some(unsafe { core::slice::from_raw_parts(outline_ptr, outline_len) })
    };
    let r = walk_point([pos_x, pos_y, pos_z], outline, [px, py, pz]);
    if !out_xyz.is_null() {
        unsafe { *out_xyz = r };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_interact_pick(
    key: u8,
    rule_mask: u8,
    range: f32,
    cycle: u8,
    px: f32,
    py: f32,
    pz: f32,
    crosshair: u32,
    lock: u32,
    things_ptr: *const ThingDesc,
    things_len: usize,
    outlines_ptr: *const [f32; 3],
    outlines_len: usize,
    queued_ptr: *const QueuedActionDesc,
    queued_len: usize,
    sees_cb: usize,
    sees_ctx: usize,
    out: *mut PickResult,
) {
    let things = unsafe { typed_slice_or_empty(things_ptr, things_len) };
    let outlines = unsafe { typed_slice_or_empty(outlines_ptr, outlines_len) };
    let queued = unsafe { typed_slice_or_empty(queued_ptr, queued_len) };
    let sees_fn = unsafe { fn_from_usize::<SeesCb>(sees_cb) };
    let res = interact_lock().lock().pick(
        key,
        rule_mask,
        range,
        cycle != 0,
        [px, py, pz],
        crosshair,
        lock,
        things,
        outlines,
        queued,
        |from, to| {
            sees_fn.is_none_or(|cb| unsafe { cb(sees_ctx, from[0], from[1], from[2], to[0], to[1], to[2]) != 0 })
        },
    );
    if !out.is_null() {
        unsafe { *out = res };
    }
}

#[cfg(test)]
mod tests {
    use cx_core::services::interact::{FLAG_USABLE, KIND_PLACEABLE, OBJECT_INVALID};
    use cx_core::ui::pointer_track::STALE_LIMIT;
    use cx_core::camera::tab_target::TYPE_CREATURE;

    use super::*;

    unsafe extern "C" fn always_sees(
        _ctx: usize,
        _fx: f32,
        _fy: f32,
        _fz: f32,
        _tx: f32,
        _ty: f32,
        _tz: f32,
    ) -> u8 {
        1
    }

    #[test]
    fn slice4_ffi_is_null_safe_and_miri_clean() {
        unsafe {
            cxrs_pointer_track_init(core::ptr::null_mut());
            cxrs_pointer_track_begin(core::ptr::null_mut(), 0, 0, 0, 0, 0);
            cxrs_pointer_track_size(core::ptr::null_mut(), 0, 0);
            cxrs_pointer_track_arm_release_warp(core::ptr::null_mut(), 0, 0);
            cxrs_pointer_capture_plan_end(1, 1, 1, 0, 1, 1, core::ptr::null_mut());
            assert_eq!(cxrs_pointer_track_feed(core::ptr::null_mut(), 0, 0, core::ptr::null_mut()), 0);

            let mut plan = CaptureEndPlan::default();
            cxrs_pointer_capture_plan_end(1, 1, 1, 0, 1, 1, &mut plan);
            assert_eq!((plan.warp_before_release, plan.warp_after_release), (1, 0));
            cxrs_pointer_capture_plan_end(0, 1, 1, 0, 0, 1, &mut plan);
            assert_eq!((plan.warp_before_release, plan.warp_after_release), (0, 1));

            let mut pt = PointerTrackState::default();
            let mut res = PointerFeedResult::default();
            cxrs_pointer_track_init(&mut pt);
            cxrs_pointer_track_begin(&mut pt, 960, 540, 1920, 1080, 0);
            assert_eq!(cxrs_pointer_track_feed(&mut pt, 970, 540, &mut res), 1);
            assert_eq!((res.dx, res.dy, res.warp), (10, 0, 0));
            assert_eq!(cxrs_pointer_track_feed(&mut pt, 10, 540, &mut res), 1);
            assert_eq!((res.warp, res.wx, res.wy), (1, 960, 540));
            for _ in 1..STALE_LIMIT {
                assert_eq!(cxrs_pointer_track_feed(&mut pt, 1500, 500, &mut res), 0);
            }
            cxrs_pointer_track_arm_release_warp(&mut pt, 150, 500);
            cxrs_pointer_track_begin(&mut pt, 960, 540, 1920, 1080, 0);
            assert_eq!(cxrs_pointer_track_feed(&mut pt, 150, 500, &mut res), 0);

            cxrs_cursor_hold_init(core::ptr::null_mut());
            cxrs_cursor_hold_begin(core::ptr::null_mut(), 1);
            assert_eq!(cxrs_cursor_hold_ask(core::ptr::null_mut(), 0), 0);
            assert_eq!(cxrs_cursor_hold_end(core::ptr::null_mut()), 0);
            let mut ch = CursorHoldState::default();
            cxrs_cursor_hold_init(&mut ch);
            cxrs_cursor_hold_begin(&mut ch, 1);
            assert_eq!(cxrs_cursor_hold_ask(&mut ch, 0), 0);
            assert_eq!(cxrs_cursor_hold_end(&mut ch), 0);

            cxrs_cursor_key_init(core::ptr::null_mut());
            cxrs_cursor_key_reset(core::ptr::null_mut());
            assert_eq!(cxrs_cursor_key_feed(core::ptr::null_mut(), 0, 0, 0, 1, 1, 0, 0, 0, 0), 0);
            assert_eq!(cxrs_cursor_key_freed(core::ptr::null(), 1, 0), 0);
            assert_eq!(cxrs_cursor_key_is_alt_name(core::ptr::null(), 0), 0);
            assert_eq!(cxrs_cursor_key_is_alt_name(b" alt ".as_ptr(), 5), 1);
            let mut ck = CursorKeyMachine::default();
            cxrs_cursor_key_init(&mut ck);
            assert_eq!(cxrs_cursor_key_feed(&mut ck, 0, 32, 0, 1, 1, 32, 0, 1, 0), 1);
            assert_eq!(cxrs_cursor_key_freed(&ck, 1, 1), 1);
            cxrs_cursor_key_reset(&mut ck);
            assert_eq!(cxrs_cursor_key_freed(&ck, 1, 1), 0);

            assert_eq!(cxrs_tab_target_click(TYPE_CREATURE, 0, 1, 0, 0, 0, 0, 0, 1, 0), 2);
            assert_eq!(cxrs_tab_target_click(TYPE_CREATURE, 0, 1, 0, 0, 0, 0, 0, 0, 1), 2);
            assert_eq!(cxrs_tab_target_click(TYPE_CREATURE, 0, 1, 0, 0, 0, 1, 1, 0, 0), 2);
            assert_eq!(cxrs_tab_target_click(TYPE_CREATURE, 0, 1, 0, 0, 0, 1, 0, 0, 0), 1);
            assert_eq!(cxrs_tab_target_effective_cast_mode(1, 1), 0);
            assert_eq!(cxrs_tab_target_effective_cast_mode(0, 1), 1);
            assert_eq!(cxrs_tab_target_should_cycle_on_release(0, 100, 300), 1);
            assert_eq!(cxrs_tab_target_should_cycle_on_release(1, 100, 300), 0);
            assert_eq!(cxrs_tab_target_is_double_click_hit(42, 42, 200, 500), 1);
            assert_eq!(cxrs_tab_target_is_double_click_hit(42, 42, 501, 500), 0);
            assert_eq!(cxrs_tab_target_should_drop(TYPE_CREATURE, 1, 1, 0, 0, 1, 0, 1, 0, 5.0), 1);
            let mut cmask = cxrs_tab_target_cancel_mask_add(0, 3, b"AttackObject".as_ptr(), 12);
            cmask = cxrs_tab_target_cancel_mask_add(cmask, 4, b"CastSpell".as_ptr(), 9);
            cmask = cxrs_tab_target_cancel_mask_add(cmask, 35, b"Follow".as_ptr(), 6);
            assert_eq!(cxrs_tab_target_cancel_mask_add(cmask, 0, core::ptr::null(), 0), cmask);
            assert_eq!(cxrs_tab_target_should_cancel_action(3, cmask, 42, 42), 0);
            assert_eq!(cxrs_tab_target_should_cancel_action(4, cmask, 42, 42), 1);
            assert_eq!(cxrs_tab_target_should_cancel_action(35, cmask, 42, 42), 0);
            assert!((cxrs_tab_target_idle_remaining(0, 2500, 5.0) - 0.5).abs() < 1e-5);
            cxrs_tab_target_layout_frame(1920.0, 1080.0, 1.0, 0, 0.0, 0.0, 1, 0.64, 0.0, core::ptr::null_mut());
            let mut fr = FrameRects::default();
            cxrs_tab_target_layout_frame(1920.0, 1080.0, 1.0, 0, 0.0, 0.0, 1, 0.64, 0.0, &mut fr);
            assert_eq!((fr.x, fr.y, fr.w, fr.h), (840.0, 24.0, 240.0, 58.0));
            assert_eq!(cxrs_tab_target_decide(1, 1, 1, 0, 0, 0), 1);
            assert_eq!(cxrs_tab_target_decide(1, 1, 1, 1, 1, 0), 0);
            assert_eq!(cxrs_tab_target_passes(core::ptr::null(), 0, 0, 10.0), 0);
            let cands = [
                Candidate { id: 10, screen_dist: 10.0, range: 5.0, hostile: 1, kind: TYPE_CREATURE, party: 0 },
                Candidate { id: 20, screen_dist: 20.0, range: 5.0, hostile: 1, kind: TYPE_CREATURE, party: 0 },
            ];
            assert_eq!(cxrs_tab_target_passes(&cands[0], 0, 0, 10.0), 1);
            let mut ring = [0u32; 8];
            let mut rc = 0i32;
            assert_eq!(cxrs_tab_target_cycle(core::ptr::null(), 0, 0, 0, 10.0, 5, 0, core::ptr::null_mut(), 0, core::ptr::null_mut()), 5);
            assert_eq!(cxrs_tab_target_cycle(cands.as_ptr(), cands.len(), 0, 0, 50.0, 0, 0, ring.as_mut_ptr(), ring.len(), &mut rc), 10);
            assert_eq!(cxrs_tab_target_cycle(cands.as_ptr(), cands.len(), 0, 0, 50.0, 10, 0, ring.as_mut_ptr(), ring.len(), &mut rc), 20);

            cxrs_interact_reset();
            assert_eq!(cxrs_interact_key_down_gate(b'F' as i32, 0), 0);
            cxrs_interact_area_loaded();
            assert_eq!(cxrs_interact_key_down_gate(b'F' as i32, 0), 1);
            cxrs_interact_key_up(b'F' as i32);
            assert_eq!(cxrs_interact_action_type(KIND_PLACEABLE, 0, 0, 0, 0, 0), 15);

            let poly = [[1.5f32, -2.0, 0.0], [3.5, -2.0, 0.0], [3.5, 2.0, 0.0], [1.5, 2.0, 0.0]];
            assert_eq!(cxrs_interact_encloses(core::ptr::null(), 0, 0.0, 0.0), 0);
            assert_eq!(cxrs_interact_encloses(poly.as_ptr(), poly.len(), 2.0, 0.0), 1);
            let mut xyz = [0.0f32; 3];
            cxrs_interact_nearest_on_outline(core::ptr::null(), 0, 1.0, 2.0, 3.0, core::ptr::null_mut());
            cxrs_interact_nearest_on_outline(poly.as_ptr(), poly.len(), 0.0, 0.0, 0.0, &mut xyz);
            assert!((xyz[0] - 1.5).abs() < 1e-4);
            cxrs_interact_walk_point(2.5, 0.0, 0.0, poly.as_ptr(), poly.len(), 0.0, 0.0, 0.0, &mut xyz);
            assert!((xyz[0] - 2.0).abs() < 1e-4);

            let things = [ThingDesc {
                id: 0x101,
                kind: KIND_PLACEABLE,
                attitude: 1,
                flags: FLAG_USABLE,
                pos: [1.0, 0.0, 0.0],
                outline_offset: 0,
                outline_len: 0,
            }];
            let mut pr = PickResult::default();
            let cb_addr = always_sees as *const () as usize;
            cxrs_interact_pick(
                0, 0x3f, 10.0, 0, 0.0, 0.0, 0.0, OBJECT_INVALID, OBJECT_INVALID,
                things.as_ptr(), things.len(), core::ptr::null(), 0, core::ptr::null(), 0,
                cb_addr, 0, &mut pr,
            );
            assert_eq!((pr.picked_index, pr.refused, pr.already_queued), (0, 0, 0));
            cxrs_interact_pick(
                0, 0x3f, 10.0, 0, 0.0, 0.0, 0.0, OBJECT_INVALID, OBJECT_INVALID,
                core::ptr::null(), 0, core::ptr::null(), 0, core::ptr::null(), 0,
                0, 0, core::ptr::null_mut(),
            );
            cxrs_interact_conversation_opened(0x101);
            cxrs_interact_reset();
        }
    }
}
