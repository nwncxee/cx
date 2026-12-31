//! Phase 14 Track 2 FFI exports: Inventory service (`managed/Services/Inventory/`).
//!
//! Exposes both the Verus-verified `cx_core::inventory_core` pure algorithms and the
//! `cx_host::services::inventory` live hook/engine service under `cxrs_inv_*`.

use core::slice;

use cx_core::services::inventory::{
    EQUIPPED_ITEMS_COUNT, GOLD_CHIP_COUNT, GRAB_ACT_NONE, GRAB_PHASE_EAT_UP, GRAB_PHASE_IDLE,
    GoldPromptCore, INVALID_OID, InvGrabState, InvItemData, InvRect, LOOT_MAX_ITEMS, LabelKey,
    LabelState, SLOT_COUNT, WornWarmupState, WorldHitData, centred_cell, drop_cell,
    first_free_cell, fits_grid, flip_row, footprint_clamp, gold_apply_backspace, gold_apply_digit,
    gold_chip_amount, gold_clamp_set, gold_step_mods, grab_cancel, grab_motion, grab_press_left,
    grab_press_other, grab_release_left, label_invalidate, label_observe, label_reset,
    label_synced, loot_step_plan, pick_reading_order_item, resolve_worn_ids, warmup_abort,
    warmup_reset, warmup_step,
};
use cx_host::runtime::frame::FrameHost;
use cx_host::runtime::hooks::HookManager;
use cx_host::services::hud::inventory::{
    self, FillBackpackResult, FillLootResult, InventoryCallbacks, StoreDragData,
};

use crate::host::services::{slice_or_empty, with_ffi_host_ctx};

#[inline]
unsafe fn mut_slice_or_empty<'a, T>(ptr: *mut T, cap: usize) -> &'a mut [T] {
    if ptr.is_null() || cap == 0 {
        &mut []
    } else {
        unsafe { slice::from_raw_parts_mut(ptr, cap) }
    }
}

#[inline]
unsafe fn const_slice_or_empty<'a, T>(ptr: *const T, len: usize) -> &'a [T] {
    if ptr.is_null() || len == 0 {
        &[]
    } else {
        unsafe { slice::from_raw_parts(ptr, len) }
    }
}

#[inline]
pub(super) unsafe fn checked_inv_rects<'a>(ptr: *const InvRect, count: usize) -> Option<&'a [InvRect]> {
    if count == 0 {
        return Some(&[]);
    }
    if ptr.is_null()
        || !ptr.is_aligned()
        || count > (isize::MAX as usize) / core::mem::size_of::<InvRect>()
    {
        return None;
    }
    let s = unsafe { slice::from_raw_parts(ptr, count) };
    for it in s {
        if !(-100_000..=100_000).contains(&it.x)
            || !(-100_000..=100_000).contains(&it.y)
            || !(0..=1000).contains(&it.w)
            || !(0..=1000).contains(&it.h)
        {
            return None;
        }
    }
    Some(s)
}

// ---------------------------------------------------------------------------
// Pure cx_core::services::inventory exports
// ---------------------------------------------------------------------------

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_inv_flip_row(y: i32, h: i32, rows: i32) -> i32 {
    if !(0..=100_000).contains(&y)
        || !(1..=64).contains(&rows)
        || !(1..=rows).contains(&h)
        || (y % rows) + h > rows
    {
        return y;
    }
    flip_row(y, h, rows)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_inv_footprint_clamp(
    hx: i32,
    hy: i32,
    grab_cx: i32,
    grab_cy: i32,
    w: i32,
    h: i32,
    cols: i32,
    rows: i32,
    out_x: *mut i32,
    out_y: *mut i32,
) {
    let (x, y) = if (0..=1000).contains(&hx)
        && (0..=100_000).contains(&hy)
        && (-64..=64).contains(&grab_cx)
        && (-64..=64).contains(&grab_cy)
        && (1..=64).contains(&cols)
        && (1..=64).contains(&rows)
        && (1..=cols).contains(&w)
        && (1..=rows).contains(&h)
    {
        footprint_clamp(hx, hy, grab_cx, grab_cy, w, h, cols, rows)
    } else {
        (0, 0)
    };
    if !out_x.is_null() {
        unsafe { *out_x = x };
    }
    if !out_y.is_null() {
        unsafe { *out_y = y };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_inv_fits_grid(
    items: *const InvRect,
    count: usize,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    ignore: u32,
    cols: i32,
    rows: i32,
    pages: i32,
) -> u8 {
    if !(1..=64).contains(&cols)
        || !(1..=64).contains(&rows)
        || !(0..=255).contains(&pages)
        || !(1..=64).contains(&w)
        || !(1..=64).contains(&h)
        || !(-100_000..=100_000).contains(&x)
        || !(-100_000..=100_000).contains(&y)
    {
        return 0;
    }
    let Some(slice) = (unsafe { checked_inv_rects(items, count) }) else {
        return 0;
    };
    u8::from(fits_grid(slice, x, y, w, h, ignore, cols, rows, pages))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_inv_first_free_cell(
    items: *const InvRect,
    count: usize,
    blanks: *const u8,
    blanks_len: usize,
    w: i32,
    h: i32,
    from_page: i32,
    cols: i32,
    rows: i32,
    pages: i32,
    out_x: *mut i32,
    out_y: *mut i32,
) -> u8 {
    if !out_x.is_null() {
        unsafe { *out_x = -1 };
    }
    if !out_y.is_null() {
        unsafe { *out_y = -1 };
    }
    if !(1..=64).contains(&cols)
        || !(1..=64).contains(&rows)
        || !(1..=255).contains(&pages)
        || from_page < 0
        || !(1..=64).contains(&w)
        || !(1..=64).contains(&h)
        || blanks.is_null()
        || blanks_len < pages as usize
        || blanks_len > isize::MAX as usize
    {
        return 0;
    }
    let Some(items_slice) = (unsafe { checked_inv_rects(items, count) }) else {
        return 0;
    };
    let blanks_slice = unsafe { slice_or_empty(blanks, blanks_len) };
    let start_page = from_page % pages;
    let (found, x, y) = first_free_cell(items_slice, blanks_slice, w, h, start_page, cols, rows, pages);
    if !out_x.is_null() {
        unsafe { *out_x = x };
    }
    if !out_y.is_null() {
        unsafe { *out_y = y };
    }
    u8::from(found)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_inv_resolve_worn_ids(
    boxes: *const u32,
    boxes_len: usize,
    worn: *const u32,
    worn_len: usize,
    out_ids: *mut u32,
    out_len: usize,
) {
    if out_ids.is_null() || out_len == 0 {
        return;
    }
    let b_slice = unsafe { const_slice_or_empty(boxes, boxes_len) };
    let w_slice = unsafe { const_slice_or_empty(worn, worn_len) };
    let mut b_arr = [INVALID_OID; SLOT_COUNT];
    let mut w_arr = [INVALID_OID; EQUIPPED_ITEMS_COUNT];
    let bn = b_slice.len().min(SLOT_COUNT);
    b_arr[..bn].copy_from_slice(&b_slice[..bn]);
    let wn = w_slice.len().min(EQUIPPED_ITEMS_COUNT);
    w_arr[..wn].copy_from_slice(&w_slice[..wn]);
    let resolved = resolve_worn_ids(&b_arr, &w_arr);
    let out = unsafe { mut_slice_or_empty(out_ids, out_len) };
    let on = out.len().min(SLOT_COUNT);
    out[..on].copy_from_slice(&resolved[..on]);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_inv_warmup_step(
    state: *mut WornWarmupState,
    can_start: u8,
    in_game: u8,
    inv_open: u8,
    container_open: u8,
    worn_sent: u8,
    arrived: u8,
    now: i64,
    timeout_ticks: i64,
) -> u8 {
    if state.is_null() {
        return 0;
    }
    warmup_step(
        unsafe { &mut *state },
        can_start != 0,
        in_game != 0,
        inv_open != 0,
        container_open != 0,
        worn_sent != 0,
        arrived != 0,
        now,
        timeout_ticks,
    )
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_inv_warmup_reset(state: *mut WornWarmupState) {
    if !state.is_null() {
        warmup_reset(unsafe { &mut *state });
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_inv_warmup_abort(state: *mut WornWarmupState) {
    if !state.is_null() {
        warmup_abort(unsafe { &mut *state });
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_inv_label_observe(
    state: *mut LabelState,
    key: *const LabelKey,
) -> u8 {
    if state.is_null() || key.is_null() {
        return 0;
    }
    u8::from(label_observe(unsafe { &mut *state }, unsafe { *key }))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_inv_label_invalidate(state: *mut LabelState) {
    if !state.is_null() {
        label_invalidate(unsafe { &mut *state });
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_inv_label_synced(
    state: *mut LabelState,
    key: *const LabelKey,
) {
    if !state.is_null() && !key.is_null() {
        label_synced(unsafe { &mut *state }, unsafe { *key });
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_inv_label_reset(state: *mut LabelState) {
    if !state.is_null() {
        label_reset(unsafe { &mut *state });
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_inv_loot_step_plan(
    engine_page: i32,
    want: i32,
    pages: i32,
    out_bounce: *mut u8,
    out_forward: *mut u8,
    out_steps: *mut i32,
) {
    let (bounce, forward, steps) = if pages >= 2 {
        loot_step_plan(
            engine_page.rem_euclid(pages),
            want.rem_euclid(pages),
            pages,
        )
    } else {
        (false, true, 0)
    };
    if !out_bounce.is_null() {
        unsafe { *out_bounce = u8::from(bounce) };
    }
    if !out_forward.is_null() {
        unsafe { *out_forward = u8::from(forward) };
    }
    if !out_steps.is_null() {
        unsafe { *out_steps = steps };
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_inv_gold_chip_amount(chip_idx: usize, max: i32) -> i32 {
    if chip_idx >= GOLD_CHIP_COUNT {
        return 0;
    }
    gold_chip_amount(chip_idx, max.max(0))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_inv_gold_clamp_set(max: i32, v: i32) -> i32 {
    gold_clamp_set(max.max(0), v)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_inv_gold_step_mods(mods: i32) -> i32 {
    gold_step_mods(mods)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_inv_gold_apply_digit(state: *mut GoldPromptCore, digit: i32) {
    if !state.is_null() && (0..=9).contains(&digit) {
        let st = unsafe { &mut *state };
        if st.max < 0 {
            st.max = 0;
        }
        if st.amount < 0 {
            st.amount = 0;
        } else if st.amount > st.max {
            st.amount = st.max;
        }
        gold_apply_digit(st, digit);
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_inv_gold_apply_backspace(state: *mut GoldPromptCore) {
    if !state.is_null() {
        let st = unsafe { &mut *state };
        if st.max < 0 {
            st.max = 0;
        }
        if st.amount < 0 {
            st.amount = 0;
        } else if st.amount > st.max {
            st.amount = st.max;
        }
        gold_apply_backspace(st);
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_inv_pick_reading_order(
    items: *const InvRect,
    count: usize,
) -> i32 {
    if items.is_null() || count == 0 {
        return -1;
    }
    let slice = unsafe { const_slice_or_empty(items, count.min(LOOT_MAX_ITEMS)) };
    pick_reading_order_item(slice)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_inv_centred_cell(px: f32, size: i32, count: i32) -> i32 {
    centred_cell(px, size, count)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_inv_drop_cell(hit: f32, origin: f32, size: i32, count: i32) -> i32 {
    drop_cell(hit, origin, size, count)
}

#[inline]
fn sanitize_grab_phase(st: &mut InvGrabState) {
    if st.phase > GRAB_PHASE_EAT_UP {
        st.phase = GRAB_PHASE_IDLE;
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_inv_grab_press_left(
    state: *mut InvGrabState,
    on_item: u8,
    same_item: u8,
    clicks: i32,
) -> u8 {
    if state.is_null() {
        return GRAB_ACT_NONE;
    }
    let st = unsafe { &mut *state };
    sanitize_grab_phase(st);
    grab_press_left(st, on_item != 0, same_item != 0, clicks)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_inv_grab_motion(
    state: *mut InvGrabState,
    crossed_slop: u8,
    is_ghost: u8,
) -> u8 {
    if state.is_null() {
        return 0;
    }
    let st = unsafe { &mut *state };
    sanitize_grab_phase(st);
    u8::from(grab_motion(st, crossed_slop != 0, is_ghost != 0))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_inv_grab_release_left(
    state: *mut InvGrabState,
    click_grab: u8,
    can_sticky: u8,
    quick_sell_handled: u8,
) -> u8 {
    if state.is_null() {
        return GRAB_ACT_NONE;
    }
    let st = unsafe { &mut *state };
    sanitize_grab_phase(st);
    grab_release_left(st, click_grab != 0, can_sticky != 0, quick_sell_handled != 0)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_inv_grab_press_other(state: *mut InvGrabState) -> u8 {
    if state.is_null() {
        return GRAB_ACT_NONE;
    }
    let st = unsafe { &mut *state };
    sanitize_grab_phase(st);
    grab_press_other(st)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_inv_grab_cancel(state: *mut InvGrabState) -> u8 {
    if state.is_null() {
        return 0;
    }
    let st = unsafe { &mut *state };
    sanitize_grab_phase(st);
    u8::from(grab_cancel(st))
}

// ---------------------------------------------------------------------------
// Live cx_host::services::hud::inventory exports
// ---------------------------------------------------------------------------

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_inv_attach(
    hooks: *mut HookManager,
    frames: *mut FrameHost,
    cbs: *const InventoryCallbacks,
) -> u8 {
    let cb_val = if cbs.is_null() {
        InventoryCallbacks::default()
    } else {
        unsafe { *cbs }
    };
    unsafe { with_ffi_host_ctx(hooks, frames, |ctx| inventory::attach(ctx, &cb_val)) }
        .map(u8::from)
        .unwrap_or(0)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_inv_set_armed(armed: u8) {
    inventory::set_armed(armed != 0);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_inv_ours(panel: isize, show: i32, oid: u32) -> u8 {
    u8::from(inventory::ours(panel, show, oid))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_inv_adopt() {
    inventory::adopt();
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_inv_bag_seq() -> i32 {
    inventory::bag_seq()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_inv_equip_seq() -> i32 {
    inventory::equip_seq()
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_inv_server_events(
    out_panel_seq: *mut i32,
    out_panel_page: *mut i32,
    out_ext_seq: *mut i32,
) {
    let (panel_seq, panel_page, ext_seq) = inventory::server_events();
    if !out_panel_seq.is_null() {
        unsafe { *out_panel_seq = panel_seq };
    }
    if !out_panel_page.is_null() {
        unsafe { *out_panel_page = panel_page };
    }
    if !out_ext_seq.is_null() {
        unsafe { *out_ext_seq = ext_seq };
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_inv_can_warmup(panel: isize) -> u8 {
    u8::from(inventory::can_warmup(panel))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_inv_bag_arrived(page: i32, since: i32) -> u8 {
    u8::from(inventory::bag_arrived(page, since))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_inv_prune_bag_page(page: i32, since: i32) {
    inventory::prune_bag_page(page, since);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_inv_track_barter_add(oid: u32) {
    inventory::track_barter_add(oid);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_inv_track_bag_add(oid: u32) {
    inventory::track_bag_add(oid);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_inv_is_bartered(oid: u32) -> u8 {
    u8::from(inventory::is_bartered(oid))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_inv_clear_bartered() {
    inventory::clear_bartered();
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_inv_stamp_worn_slot(item: isize, slot: u32) {
    unsafe { inventory::stamp_worn_slot(item, slot) };
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_inv_player_id() -> u32 {
    inventory::player_id()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_inv_my_panel() -> isize {
    inventory::my_panel()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_inv_is_my_panel(panel: isize) -> u8 {
    u8::from(inventory::is_my_panel(panel))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_inv_container_mode(panel: isize) -> u8 {
    u8::from(inventory::container_mode(panel))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_inv_item_nwc_object(oid: u32) -> isize {
    inventory::item_nwc_object(oid)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_inv_mods() -> i32 {
    inventory::mods()
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_inv_fill_backpack(
    equipped_out: *mut InvItemData,
    equipped_cap: usize,
    items_out: *mut InvItemData,
    items_cap: usize,
    out_res: *mut FillBackpackResult,
) {
    if equipped_out.is_null() || equipped_cap < SLOT_COUNT {
        if !out_res.is_null() {
            unsafe { *out_res = FillBackpackResult::default() };
        }
        return;
    }
    let eq_slice = unsafe { slice::from_raw_parts_mut(equipped_out, SLOT_COUNT) };
    let eq_arr: &mut [InvItemData; SLOT_COUNT] = eq_slice.try_into().unwrap();
    let items_slice = unsafe { mut_slice_or_empty(items_out, items_cap) };
    let res = inventory::fill_backpack(eq_arr, items_slice);
    if !out_res.is_null() {
        unsafe { *out_res = res };
    }
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_inv_fill_loot(
    panel: isize,
    cur_oid: u32,
    cur_is_item: u8,
    cur_opened_at: i64,
    cur_awaiting: i32,
    fresh: *const u8,
    fresh_len: usize,
    now: i64,
    grace: i64,
    items_out: *mut InvItemData,
    items_cap: usize,
    title_out: *mut u8,
    title_cap: usize,
    out_res: *mut FillLootResult,
) {
    let fresh_slice = unsafe { slice_or_empty(fresh, fresh_len) };
    let items_slice = unsafe { mut_slice_or_empty(items_out, items_cap) };
    let title_slice = unsafe { mut_slice_or_empty(title_out, title_cap) };
    let res = inventory::fill_loot(
        panel,
        cur_oid,
        cur_is_item != 0,
        cur_opened_at,
        cur_awaiting,
        fresh_slice,
        now,
        grace,
        items_slice,
        title_slice,
    );
    if !out_res.is_null() {
        unsafe { *out_res = res };
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_inv_loot_step(panel: isize, forward: u8) {
    inventory::loot_step(panel, forward != 0);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_inv_close_container(panel: isize) {
    inventory::close_container(panel);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_inv_invalidate_labels() {
    inventory::invalidate_labels();
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_inv_reset_labels() {
    inventory::reset_labels();
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_inv_refresh_labels(
    force: u8,
    ac_out: *mut u8,
    ac_cap: usize,
    ac_len: *mut usize,
    max_wt_out: *mut u8,
    max_wt_cap: usize,
    max_wt_len: *mut usize,
) -> u8 {
    let ac_slice = unsafe { mut_slice_or_empty(ac_out, ac_cap) };
    let mw_slice = unsafe { mut_slice_or_empty(max_wt_out, max_wt_cap) };
    let mut al = 0usize;
    let mut ml = 0usize;
    let refreshed = inventory::refresh_labels(force != 0, ac_slice, &mut al, mw_slice, &mut ml);
    if !ac_len.is_null() {
        unsafe { *ac_len = al };
    }
    if !max_wt_len.is_null() {
        unsafe { *max_wt_len = ml };
    }
    u8::from(refreshed)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_inv_item_name(oid: u32, out: *mut u8, cap: usize) -> usize {
    let buf = unsafe { mut_slice_or_empty(out, cap) };
    inventory::item_name(oid, buf)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_inv_item_tooltip(oid: u32, out: *mut u8, cap: usize) -> usize {
    let buf = unsafe { mut_slice_or_empty(out, cap) };
    inventory::item_tooltip(oid, buf)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_inv_send_status(visible: u8) {
    inventory::send_status(visible != 0);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_inv_send_select_panel(page: i32) {
    inventory::send_select_panel(page);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_inv_send_equip(oid: u32, mask: u32) {
    inventory::send_equip(oid, mask);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_inv_send_unequip(oid: u32, x: i32, y: i32, target: u32) {
    inventory::send_unequip(oid, x, y, target);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_inv_send_move(oid: u32, x: i32, y: i32, target: u32) {
    inventory::send_move(oid, x, y, target);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_inv_send_use_object(oid: u32) {
    inventory::send_use_object(oid);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_inv_send_split(oid: u32, count: i32) {
    inventory::send_split(oid, count);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_inv_send_merge(dst: u32, src: u32) {
    inventory::send_merge(dst, src);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_inv_double_click(oid: u32) {
    inventory::double_click(oid);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_inv_activate_radial(oid: u32, flags_override: i32) {
    inventory::activate_radial(oid, flags_override);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_inv_pick_world(sx: i32, sy: i32, out_hit: *mut WorldHitData) {
    if out_hit.is_null() {
        return;
    }
    unsafe { *out_hit = inventory::pick_world(sx, sy) };
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_inv_drop_verb(
    oid: u32,
    not_backpack: u8,
    hit: *const WorldHitData,
) -> u8 {
    if hit.is_null() {
        return 0;
    }
    inventory::drop_verb(oid, not_backpack != 0, unsafe { &*hit })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_inv_quick_button_at(
    sx: i32,
    sy: i32,
    out_slot: *mut i32,
) -> isize {
    let mut slot = -1;
    let btn = inventory::quick_button_at(sx, sy, &mut slot);
    if !out_slot.is_null() {
        unsafe { *out_slot = slot };
    }
    btn
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_inv_assign_quick_button(button: isize, oid: u32) {
    inventory::assign_quick_button(button, oid);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_inv_gui_object_at(
    sx: i32,
    sy: i32,
    out_tag: *mut i32,
) -> isize {
    let mut tag = 0;
    let obj = inventory::gui_object_at(sx, sy, &mut tag);
    if !out_tag.is_null() {
        unsafe { *out_tag = tag };
    }
    obj
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_inv_offer(box_ptr: isize, oid: u32) {
    inventory::offer(box_ptr, oid);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_inv_store_drag(out_drag: *mut StoreDragData) {
    if !out_drag.is_null() {
        unsafe { *out_drag = inventory::store_drag() };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_inv_barter_drag(out_drag: *mut StoreDragData) {
    if !out_drag.is_null() {
        unsafe { *out_drag = inventory::barter_drag() };
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_inv_send_barter_remove(oid: u32, x: i32, global_y: i32) {
    inventory::send_barter_remove(oid, x, global_y);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_inv_send_buy(oid: u32, x: i32, global_y: i32) {
    inventory::send_buy(oid, x, global_y);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_inv_price_in_store(oid: u32) {
    inventory::price_in_store(oid);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_inv_send_sell(oid: u32) {
    inventory::send_sell(oid);
}

/// The creature item `oid` is used on when dropped on the engine GUI object `gui_obj`; `INVALID_OID` when it is on none.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_inv_portrait_target(gui_obj: isize, oid: u32) -> u32 {
    inventory::portrait_target(gui_obj, oid)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_inv_send_drop_on(
    verb: u8,
    oid: u32,
    hit: *const WorldHitData,
) {
    if !hit.is_null() {
        inventory::send_drop_on(verb, oid, unsafe { &*hit });
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_inv_gold_target(
    hit: *const WorldHitData,
    out_target: *mut u32,
) -> u8 {
    let mut target = INVALID_OID;
    let ok = if hit.is_null() {
        false
    } else {
        inventory::gold_target(unsafe { &*hit }, &mut target)
    };
    if !out_target.is_null() {
        unsafe { *out_target = target };
    }
    u8::from(ok)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_inv_send_gold(
    target: u32,
    amount: i32,
    hit: *const WorldHitData,
) {
    if !hit.is_null() {
        inventory::send_gold(target, amount, unsafe { &*hit });
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_inv_gold() -> i32 {
    inventory::gold()
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_inv_gui_sound(name: *const u8, len: usize) {
    let bytes = unsafe { slice_or_empty(name, len) };
    inventory::gui_sound(bytes);
}

#[cfg(test)]
mod tests {
    use core::mem::{align_of, size_of};
    use core::ptr;

    use cx_core::services::inventory::{
        BAG_COLS, BAG_PAGES, BAG_ROWS, SDL_KMOD_CTRL, SDL_KMOD_SHIFT, VERB_DROP,
        WARMUP_ACT_FINISH, WARMUP_ACT_START, WORLD_GROUND,
    };

    use super::*;

    #[test]
    fn abi_struct_sizes_and_alignments() {
        assert_eq!(size_of::<InvItemData>(), 36);
        assert_eq!(align_of::<InvItemData>(), 4);
        assert_eq!(size_of::<InvRect>(), 20);
        assert_eq!(align_of::<InvRect>(), 4);
        assert_eq!(size_of::<LabelKey>(), 12);
        assert_eq!(align_of::<LabelKey>(), 4);
        assert_eq!(size_of::<LabelState>(), 16);
        assert_eq!(align_of::<LabelState>(), 4);
        assert_eq!(size_of::<WornWarmupState>(), 24);
        assert_eq!(align_of::<WornWarmupState>(), 8);
        assert_eq!(size_of::<GoldPromptCore>(), 12);
        assert_eq!(align_of::<GoldPromptCore>(), 4);
        assert_eq!(size_of::<WorldHitData>(), 24);
        assert_eq!(align_of::<WorldHitData>(), 4);
        assert_eq!(size_of::<FillBackpackResult>(), 16);
        assert_eq!(align_of::<FillBackpackResult>(), 4);
        assert_eq!(size_of::<FillLootResult>(), 32);
        assert_eq!(align_of::<FillLootResult>(), 4);
        assert_eq!(size_of::<StoreDragData>(), 12);
        assert_eq!(align_of::<StoreDragData>(), 4);
    }

    #[test]
    fn null_pointers_are_safe() {
        unsafe {
            assert_eq!(cxrs_inv_attach(ptr::null_mut(), ptr::null_mut(), ptr::null()), 0);
            cxrs_inv_server_events(ptr::null_mut(), ptr::null_mut(), ptr::null_mut());
            cxrs_inv_footprint_clamp(0, 0, 0, 0, 1, 1, 10, 6, ptr::null_mut(), ptr::null_mut());
            assert_eq!(cxrs_inv_fits_grid(ptr::null(), 0, 0, 0, 1, 1, INVALID_OID, 10, 6, 6), 1);
            assert_eq!(
                cxrs_inv_first_free_cell(
                    ptr::null(),
                    0,
                    ptr::null(),
                    0,
                    1,
                    1,
                    0,
                    10,
                    6,
                    6,
                    ptr::null_mut(),
                    ptr::null_mut()
                ),
                0
            );
            cxrs_inv_resolve_worn_ids(ptr::null(), 0, ptr::null(), 0, ptr::null_mut(), 0);
            assert_eq!(cxrs_inv_warmup_step(ptr::null_mut(), 1, 1, 0, 0, 0, 0, 0, 100), 0);
            cxrs_inv_warmup_reset(ptr::null_mut());
            cxrs_inv_warmup_abort(ptr::null_mut());
            assert_eq!(cxrs_inv_label_observe(ptr::null_mut(), ptr::null()), 0);
            cxrs_inv_label_invalidate(ptr::null_mut());
            cxrs_inv_label_synced(ptr::null_mut(), ptr::null());
            cxrs_inv_label_reset(ptr::null_mut());
            cxrs_inv_loot_step_plan(0, 1, 3, ptr::null_mut(), ptr::null_mut(), ptr::null_mut());
            cxrs_inv_gold_apply_digit(ptr::null_mut(), 5);
            cxrs_inv_gold_apply_backspace(ptr::null_mut());
            assert_eq!(cxrs_inv_pick_reading_order(ptr::null(), 0), -1);
            cxrs_inv_fill_backpack(ptr::null_mut(), 0, ptr::null_mut(), 0, ptr::null_mut());
            cxrs_inv_fill_loot(
                0,
                INVALID_OID,
                0,
                0,
                -1,
                ptr::null(),
                0,
                0,
                0,
                ptr::null_mut(),
                0,
                ptr::null_mut(),
                0,
                ptr::null_mut(),
            );
            assert_eq!(
                cxrs_inv_refresh_labels(
                    0,
                    ptr::null_mut(),
                    0,
                    ptr::null_mut(),
                    ptr::null_mut(),
                    0,
                    ptr::null_mut()
                ),
                0
            );
            assert_eq!(cxrs_inv_item_name(INVALID_OID, ptr::null_mut(), 0), 0);
            cxrs_inv_pick_world(0, 0, ptr::null_mut());
            assert_eq!(cxrs_inv_drop_verb(1, 0, ptr::null()), 0);
            assert_eq!(cxrs_inv_quick_button_at(0, 0, ptr::null_mut()), 0);
            assert_eq!(cxrs_inv_gui_object_at(0, 0, ptr::null_mut()), 0);
            assert_eq!(cxrs_inv_portrait_target(0, 1), INVALID_OID);
            cxrs_inv_store_drag(ptr::null_mut());
            cxrs_inv_barter_drag(ptr::null_mut());
            cxrs_inv_send_drop_on(VERB_DROP, 1, ptr::null());
            assert_eq!(cxrs_inv_gold_target(ptr::null(), ptr::null_mut()), 0);
            cxrs_inv_send_gold(INVALID_OID, 10, ptr::null());
            cxrs_inv_stamp_worn_slot(0, 0x40);
            cxrs_inv_gui_sound(ptr::null(), 0);
        }
    }

    #[test]
    fn out_of_bounds_inputs_are_guarded() {
        // flip_row falls back to returning y on precondition violations.
        assert_eq!(cxrs_inv_flip_row(-1, 1, 6), -1);
        assert_eq!(cxrs_inv_flip_row(100_001, 1, 6), 100_001);
        assert_eq!(cxrs_inv_flip_row(0, 1, 0), 0);
        assert_eq!(cxrs_inv_flip_row(0, 1, 65), 0);
        assert_eq!(cxrs_inv_flip_row(0, 0, 6), 0);
        assert_eq!(cxrs_inv_flip_row(0, 7, 6), 0);
        assert_eq!(cxrs_inv_flip_row(5, 2, 6), 5);

        // footprint_clamp returns (0, 0) on precondition violations.
        let (mut ox, mut oy) = (99, 99);
        unsafe {
            cxrs_inv_footprint_clamp(-1, 0, 0, 0, 1, 1, 10, 6, &mut ox, &mut oy);
            assert_eq!((ox, oy), (0, 0));
            cxrs_inv_footprint_clamp(1001, 0, 0, 0, 1, 1, 10, 6, &mut ox, &mut oy);
            assert_eq!((ox, oy), (0, 0));
            cxrs_inv_footprint_clamp(0, 100_001, 0, 0, 1, 1, 10, 6, &mut ox, &mut oy);
            assert_eq!((ox, oy), (0, 0));
            cxrs_inv_footprint_clamp(0, 0, 65, 0, 1, 1, 10, 6, &mut ox, &mut oy);
            assert_eq!((ox, oy), (0, 0));
            cxrs_inv_footprint_clamp(0, 0, 0, -65, 1, 1, 10, 6, &mut ox, &mut oy);
            assert_eq!((ox, oy), (0, 0));
            cxrs_inv_footprint_clamp(0, 0, 0, 0, 11, 1, 10, 6, &mut ox, &mut oy);
            assert_eq!((ox, oy), (0, 0));
            cxrs_inv_footprint_clamp(0, 0, 0, 0, 1, 7, 10, 6, &mut ox, &mut oy);
            assert_eq!((ox, oy), (0, 0));
            cxrs_inv_footprint_clamp(0, 0, 0, 0, 1, 1, 65, 6, &mut ox, &mut oy);
            assert_eq!((ox, oy), (0, 0));
        }

        // fits_grid guards scalar bounds, pointer alignment, count overflow, and item bounds.
        let bad_item = [InvRect {
            oid: 1,
            x: 100_001,
            y: 0,
            w: 1,
            h: 1,
        }];
        let bad_size_item = [InvRect {
            oid: 1,
            x: 0,
            y: 0,
            w: 1001,
            h: 1,
        }];
        let raw_inv = crate::test_util::MisalignedBuf::<64>::zeroed();
        let unaligned_ptr = raw_inv.ptr::<InvRect>();
        let huge_count = (isize::MAX as usize) / size_of::<InvRect>() + 1;
        unsafe {
            assert_eq!(cxrs_inv_fits_grid(ptr::null(), 0, 0, 0, 1, 1, INVALID_OID, 65, 6, 6), 0);
            assert_eq!(cxrs_inv_fits_grid(ptr::null(), 0, 0, 0, 1, 1, INVALID_OID, 10, 65, 6), 0);
            assert_eq!(cxrs_inv_fits_grid(ptr::null(), 0, 0, 0, 1, 1, INVALID_OID, 10, 6, 256), 0);
            assert_eq!(cxrs_inv_fits_grid(ptr::null(), 0, 0, 0, 1, 1, INVALID_OID, 10, 6, 0), 0);
            assert_eq!(cxrs_inv_fits_grid(ptr::null(), 0, 100_001, 0, 1, 1, INVALID_OID, 10, 6, 6), 0);
            assert_eq!(cxrs_inv_fits_grid(ptr::null(), 1, 0, 0, 1, 1, INVALID_OID, 10, 6, 6), 0);
            assert_eq!(cxrs_inv_fits_grid(unaligned_ptr, 1, 0, 0, 1, 1, INVALID_OID, 10, 6, 6), 0);
            assert_eq!(cxrs_inv_fits_grid(bad_item.as_ptr(), huge_count, 0, 0, 1, 1, INVALID_OID, 10, 6, 6), 0);
            assert_eq!(cxrs_inv_fits_grid(bad_item.as_ptr(), 1, 0, 0, 1, 1, INVALID_OID, 10, 6, 6), 0);
            assert_eq!(cxrs_inv_fits_grid(bad_size_item.as_ptr(), 1, 0, 0, 1, 1, INVALID_OID, 10, 6, 6), 0);
        }

        // first_free_cell guards scalar bounds, from_page range, blanks, alignment, and item bounds.
        let blanks = [0u8; BAG_PAGES as usize];
        let (mut fx, mut fy) = (5, 5);
        unsafe {
            assert_eq!(
                cxrs_inv_first_free_cell(ptr::null(), 0, blanks.as_ptr(), blanks.len(), 1, 1, -1, 10, 6, 6, &mut fx, &mut fy),
                0
            );
            assert_eq!((fx, fy), (-1, -1));
            assert_eq!(
                cxrs_inv_first_free_cell(ptr::null(), 0, blanks.as_ptr(), blanks.len(), 1, 1, 6, 10, 6, 6, &mut fx, &mut fy),
                1
            );
            assert_eq!((fx, fy), (0, 5));
            assert_eq!(
                cxrs_inv_first_free_cell(ptr::null(), 0, blanks.as_ptr(), 5, 1, 1, 0, 10, 6, 6, &mut fx, &mut fy),
                0
            );
            assert_eq!((fx, fy), (-1, -1));
            assert_eq!(
                cxrs_inv_first_free_cell(ptr::null(), 0, blanks.as_ptr(), blanks.len(), 1, 1, 0, 65, 6, 6, &mut fx, &mut fy),
                0
            );
            assert_eq!((fx, fy), (-1, -1));
            assert_eq!(
                cxrs_inv_first_free_cell(bad_item.as_ptr(), 1, blanks.as_ptr(), blanks.len(), 1, 1, 0, 10, 6, 6, &mut fx, &mut fy),
                0
            );
            assert_eq!((fx, fy), (-1, -1));
            assert_eq!(
                cxrs_inv_first_free_cell(unaligned_ptr, 1, blanks.as_ptr(), blanks.len(), 1, 1, 0, 10, 6, 6, &mut fx, &mut fy),
                0
            );
            assert_eq!((fx, fy), (-1, -1));
            assert_eq!(
                cxrs_inv_first_free_cell(bad_item.as_ptr(), huge_count, blanks.as_ptr(), blanks.len(), 1, 1, 0, 10, 6, 6, &mut fx, &mut fy),
                0
            );
            assert_eq!((fx, fy), (-1, -1));
        }
    }

    #[test]
    fn core_ffi_roundtrips() {
        assert_eq!(cxrs_inv_flip_row(cxrs_inv_flip_row(7, 2, BAG_ROWS), 2, BAG_ROWS), 7);

        let blanks = [0u8; BAG_PAGES as usize];
        let items = [InvRect {
            oid: 1,
            x: 0,
            y: 5,
            w: 1,
            h: 1,
        }];
        let (mut fx, mut fy) = (-1, -1);
        let ok = unsafe {
            cxrs_inv_first_free_cell(
                items.as_ptr(),
                items.len(),
                blanks.as_ptr(),
                blanks.len(),
                1,
                1,
                0,
                BAG_COLS,
                BAG_ROWS,
                BAG_PAGES,
                &mut fx,
                &mut fy,
            )
        };
        assert_eq!(ok, 1);
        assert_eq!((fx, fy), (0, 4));

        let mut ws = WornWarmupState::default();
        assert_eq!(
            unsafe { cxrs_inv_warmup_step(&mut ws, 1, 1, 0, 0, 0, 0, 100, 1000) },
            WARMUP_ACT_START
        );
        assert_eq!(
            unsafe { cxrs_inv_warmup_step(&mut ws, 1, 1, 0, 0, 0, 1, 500, 1000) },
            WARMUP_ACT_FINISH
        );

        let mut ls = LabelState::new();
        let key = LabelKey {
            creature_id: 0x100,
            has_stats: 1,
            strength: 14,
            armor_class: 18,
            expertise: 0,
            improved_expertise: 0,
            _pad: 0,
        };
        unsafe { cxrs_inv_label_synced(&mut ls, &key) };
        assert_eq!(unsafe { cxrs_inv_label_observe(&mut ls, &key) }, 0);

        let mut gc = GoldPromptCore {
            max: 1234,
            amount: 1234,
            replace: 1,
            _pad: [0; 3],
        };
        unsafe {
            cxrs_inv_gold_apply_digit(&mut gc, 5);
            cxrs_inv_gold_apply_digit(&mut gc, 0);
        }
        assert_eq!(gc.amount, 50);
        assert_eq!(cxrs_inv_gold_step_mods(SDL_KMOD_CTRL), 100);
        assert_eq!(cxrs_inv_gold_step_mods(SDL_KMOD_SHIFT), 10);
        assert_eq!(cxrs_inv_gold_chip_amount(4, 1234), 617);

        let ground = WorldHitData {
            kind: WORLD_GROUND,
            _pad: [0; 3],
            oid: INVALID_OID,
            obj_type: 0,
            px: 1.0,
            py: 2.0,
            pz: 3.0,
        };
        assert_eq!(unsafe { cxrs_inv_drop_verb(1, 0, &ground) }, VERB_DROP);
        let mut target = 0u32;
        assert_eq!(unsafe { cxrs_inv_gold_target(&ground, &mut target) }, 1);
        assert_eq!(target, INVALID_OID);

        let mut gs = InvGrabState::default();
        assert_eq!(unsafe { cxrs_inv_grab_press_left(&mut gs, 1, 0, 1) }, 1);
        assert_eq!(unsafe { cxrs_inv_grab_release_left(&mut gs, 1, 1, 0) }, 3);
        assert_eq!(unsafe { cxrs_inv_grab_motion(&mut gs, 0, 0) }, 1);
        assert_eq!(unsafe { cxrs_inv_grab_press_left(&mut gs, 0, 0, 1) }, 4);
        assert_eq!(unsafe { cxrs_inv_grab_release_left(&mut gs, 1, 1, 0) }, 7);
        assert_eq!(unsafe { cxrs_inv_grab_press_other(&mut gs) }, 0);
        assert_eq!(unsafe { cxrs_inv_grab_cancel(&mut gs) }, 0);
    }
}
