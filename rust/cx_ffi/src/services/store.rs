//! FFI exports for fast-trade / store (`cx_core::services::store` + `cx_host::services::hud::store`).

use core::mem::size_of;

use cx_core::services::store::{
    BuyPromptCore, buy_affordable_max, buy_apply_backspace, buy_apply_digit, buy_chip_qty,
    buy_clamp_qty, buy_step_mods, buy_total_cost, calc_buy_cap, calc_sell_cap,
    calc_sell_stack_price, classify_inv_trade_click, classify_store_click,
};
use cx_host::runtime::frame::FrameHost;
use cx_host::runtime::hooks::HookManager;
use cx_host::services::hud::store::{
    self as host_store, BulkSellStatus, MultiBuyStatus, OpenBuyPromptCb, OpenSellPromptCb,
    StoreBuyQuote, StoreNoticeCb, StoreSellQuote,
};

use crate::host::services::with_ffi_host_ctx;

#[inline]
unsafe fn opt_fn<T: Copy>(addr: usize) -> Option<T> {
    if addr == 0 || size_of::<T>() != size_of::<usize>() {
        None
    } else {
        let p = core::ptr::with_exposed_provenance::<()>(addr);
        Some(unsafe { core::mem::transmute_copy::<*const (), T>(&p) })
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_store_init(
    hooks: *mut HookManager,
    frames: *mut FrameHost,
    open_buy_prompt_cb: usize,
    open_sell_prompt_cb: usize,
    notice_cb: usize,
) -> u8 {
    let buy_cb = unsafe { opt_fn::<OpenBuyPromptCb>(open_buy_prompt_cb) };
    let sell_cb = unsafe { opt_fn::<OpenSellPromptCb>(open_sell_prompt_cb) };
    let notice = unsafe { opt_fn::<StoreNoticeCb>(notice_cb) };
    unsafe { with_ffi_host_ctx(hooks, frames, |ctx| host_store::init(ctx, buy_cb, sell_cb, notice)) }
        .unwrap_or(0)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_store_set_modes(fast_buy_mode: u8, quick_sell_mode: u8) {
    host_store::set_modes(fast_buy_mode, quick_sell_mode);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_store_is_open() -> u8 {
    u8::from(host_store::is_store_open())
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_store_is_equipped(oid: u32) -> u8 {
    u8::from(host_store::is_item_equipped(oid))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_store_trade_radial_fn_kind(fn_ptr: isize) -> u8 {
    host_store::trade_radial_fn_kind(fn_ptr)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_store_item_gui_icon(oid: u32) -> isize {
    host_store::item_gui_icon(oid)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_store_buy_quote(oid: u32, out_quote: *mut StoreBuyQuote) -> u8 {
    if out_quote.is_null() || !out_quote.is_aligned() {
        return 0;
    }
    let q = host_store::buy_quote(oid);
    unsafe { *out_quote = q };
    q.ok
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_store_sell_quote(oid: u32, out_quote: *mut StoreSellQuote) -> u8 {
    if out_quote.is_null() || !out_quote.is_aligned() {
        return 0;
    }
    let q = host_store::sell_quote(oid);
    unsafe { *out_quote = q };
    q.ok
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_store_start_multi_buy(oid: u32, qty: i32, target_owner: u32) -> u8 {
    u8::from(host_store::start_multi_buy(oid, qty, target_owner))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_store_cancel_multi_buy() -> u8 {
    u8::from(host_store::cancel_multi_buy())
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_store_tick_multi_buy(now_ms: i64, out_status: *mut MultiBuyStatus) {
    let st = host_store::tick_multi_buy(now_ms);
    if !out_status.is_null() && out_status.is_aligned() {
        unsafe { *out_status = st };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_store_multi_buy_progress(out_status: *mut MultiBuyStatus) {
    let st = host_store::multi_buy_progress();
    if !out_status.is_null() && out_status.is_aligned() {
        unsafe { *out_status = st };
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_store_start_bulk_sell(oid: u32, qty: i32, hint_page: i32) -> u8 {
    u8::from(host_store::start_bulk_sell(oid, qty, hint_page))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_store_cancel_bulk_sell() -> u8 {
    u8::from(host_store::cancel_bulk_sell())
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_store_tick_bulk_sell(now_ms: i64, out_status: *mut BulkSellStatus) {
    let st = host_store::tick_bulk_sell(now_ms);
    if !out_status.is_null() && out_status.is_aligned() {
        unsafe { *out_status = st };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_store_bulk_sell_progress(out_status: *mut BulkSellStatus) {
    let st = host_store::bulk_sell_progress();
    if !out_status.is_null() && out_status.is_aligned() {
        unsafe { *out_status = st };
    }
}

// ---- pure cx_core::services::store exports ----

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_store_classify_store_click(
    enabled: u8,
    fast_buy_mode: u8,
    multi_buy: u8,
    shift: u8,
    ctrl: u8,
    alt: u8,
    right_click: u8,
) -> u8 {
    classify_store_click(
        enabled != 0,
        fast_buy_mode,
        multi_buy != 0,
        shift != 0,
        ctrl != 0,
        alt != 0,
        right_click != 0,
    )
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_store_classify_inv_click(
    enabled: u8,
    store_open: u8,
    quick_sell_mode: u8,
    multi_sell: u8,
    guard_equipped: u8,
    is_equipped: u8,
    is_container: u8,
    right_click: u8,
    shift: u8,
    ctrl: u8,
    alt: u8,
) -> u8 {
    classify_inv_trade_click(
        enabled != 0,
        store_open != 0,
        quick_sell_mode,
        multi_sell != 0,
        guard_equipped != 0,
        is_equipped != 0,
        is_container != 0,
        right_click != 0,
        shift != 0,
        ctrl != 0,
        alt != 0,
    )
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_store_buy_affordable_max(unit_price: u32, player_gold: u32, cap: i32) -> i32 {
    let clamped_cap = cap.clamp(0, cx_core::services::store::MULTI_BUY_MAX_QTY);
    buy_affordable_max(unit_price, player_gold, clamped_cap)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_store_buy_cap(
    unit_price: u32,
    player_gold: u32,
    max_stack: i32,
    store_stack: i32,
    inv_w: u8,
    inv_h: u8,
    out_reason: *mut u8,
) -> i32 {
    let (cap, reason) = calc_buy_cap(unit_price, player_gold, max_stack, store_stack, inv_w, inv_h);
    if !out_reason.is_null() {
        unsafe { *out_reason = reason };
    }
    cap
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_store_sell_stack_price(
    qty: i32,
    stack_size: i32,
    total_base_cost: u32,
    stolen: u8,
    mark_down: u8,
    bm_mark_down: u8,
    max_buy_price: i32,
) -> u32 {
    calc_sell_stack_price(
        qty,
        stack_size,
        total_base_cost,
        stolen != 0,
        mark_down,
        bm_mark_down,
        max_buy_price,
    )
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_store_sell_cap(
    stack_size: i32,
    total_base_cost: u32,
    stolen: u8,
    mark_down: u8,
    bm_mark_down: u8,
    max_buy_price: i32,
    store_gold: i32,
    out_reason: *mut u8,
) -> i32 {
    let (cap, reason) = calc_sell_cap(
        stack_size,
        total_base_cost,
        stolen != 0,
        mark_down,
        bm_mark_down,
        max_buy_price,
        store_gold,
    );
    if !out_reason.is_null() {
        unsafe { *out_reason = reason };
    }
    cap
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_store_buy_clamp_qty(max_qty: i32, v: i32) -> i32 {
    buy_clamp_qty(max_qty.max(0), v)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_store_buy_chip_qty(idx: i32, max_qty: i32) -> i32 {
    buy_chip_qty(idx, max_qty.max(0))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_store_buy_step_mods(mods: i32) -> i32 {
    buy_step_mods(mods)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_store_buy_apply_digit(state: *mut BuyPromptCore, digit: i32) {
    if state.is_null() || !state.is_aligned() || !(0..=9).contains(&digit) {
        return;
    }
    let st = unsafe { &mut *state };
    st.max_qty = st.max_qty.clamp(0, cx_core::services::store::MULTI_BUY_MAX_QTY);
    st.qty = st.qty.clamp(0, st.max_qty);
    buy_apply_digit(st, digit);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_store_buy_apply_backspace(state: *mut BuyPromptCore) {
    if state.is_null() || !state.is_aligned() {
        return;
    }
    let st = unsafe { &mut *state };
    st.max_qty = st.max_qty.max(0);
    st.qty = st.qty.clamp(0, st.max_qty);
    buy_apply_backspace(st);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_store_buy_total_cost(qty: i32, unit_price: u32) -> u64 {
    buy_total_cost(qty, unit_price)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::MisalignedBuf;

    #[test]
    fn ffi_guards_null_and_misaligned_pointers() {
        let mut bad_q = MisalignedBuf::<64>::zeroed();
        let mut bad_sq = MisalignedBuf::<64>::zeroed();
        let mut bad_c = MisalignedBuf::<64>::zeroed();
        let mut bad_st = MisalignedBuf::<64>::zeroed();
        unsafe {
            assert_eq!(cxrs_store_buy_quote(1, core::ptr::null_mut()), 0);
            assert_eq!(cxrs_store_buy_quote(1, bad_q.mut_ptr::<StoreBuyQuote>()), 0);
            assert_eq!(cxrs_store_sell_quote(1, core::ptr::null_mut()), 0);
            assert_eq!(cxrs_store_sell_quote(1, bad_sq.mut_ptr::<StoreSellQuote>()), 0);
            cxrs_store_tick_bulk_sell(0, core::ptr::null_mut());
            cxrs_store_tick_bulk_sell(0, bad_st.mut_ptr::<BulkSellStatus>());
            cxrs_store_bulk_sell_progress(core::ptr::null_mut());
            cxrs_store_bulk_sell_progress(bad_st.mut_ptr::<BulkSellStatus>());
            cxrs_store_buy_apply_digit(core::ptr::null_mut(), 5);
            cxrs_store_buy_apply_digit(bad_c.mut_ptr::<BuyPromptCore>(), 5);
            cxrs_store_buy_apply_backspace(core::ptr::null_mut());
            cxrs_store_buy_apply_backspace(bad_c.mut_ptr::<BuyPromptCore>());
            assert_eq!(cxrs_store_buy_cap(50, 1000, 1, 1, 2, 2, core::ptr::null_mut()), 0);
            assert_eq!(cxrs_store_sell_cap(20, 1000, 0, 50, 25, -1, 200, core::ptr::null_mut()), 8);
        }
    }

    #[test]
    fn ffi_buy_and_sell_roundtrip() {
        let mut core = BuyPromptCore {
            max_qty: 20,
            qty: 1,
            unit_price: 50,
            player_gold: 1000,
            replace: 1,
            _pad: [0; 3],
        };
        unsafe {
            cxrs_store_buy_apply_digit(&mut core, 1);
            cxrs_store_buy_apply_digit(&mut core, 2);
        }
        assert_eq!(core.qty, 12);
        assert_eq!(cxrs_store_buy_total_cost(core.qty, core.unit_price), 600);
        unsafe { cxrs_store_buy_apply_backspace(&mut core) };
        assert_eq!(core.qty, 1);

        let mut reason = 0u8;
        let max_buy = unsafe { cxrs_store_buy_cap(50, 1250, 10, 1, 1, 1, &mut reason) };
        assert_eq!(max_buy, 25);
        assert_eq!(reason, cx_core::services::store::CAP_REASON_GOLD);

        let max_sell = unsafe { cxrs_store_sell_cap(50, 2500, 0, 50, 25, -1, 310, &mut reason) };
        assert_eq!(max_sell, 12);
        assert_eq!(reason, cx_core::services::store::CAP_REASON_MERCHANT_GOLD);
        assert_eq!(cxrs_store_sell_stack_price(12, 50, 2500, 0, 50, 25, -1), 300);
    }
}
