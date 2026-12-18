//! Verus-verified store pricing, fast buy/sell gesture classification, multi-buy quantity
//! prompt state machine, multi-buy pacing queue, and inbound store/feedback packet classifier
//! (`rust/cx_host/src/services/hud/store.rs`, `managed/Services/Store/`).

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

/// Fast-buy mode (`store.fastbuy`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FAST_BUY_OFF: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FAST_BUY_CLICK: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FAST_BUY_MODIFIER: u8 = 2;

/// Quick-sell mode (`store.quicksell`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const QUICK_SELL_OFF: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const QUICK_SELL_SHIFT_RIGHT: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const QUICK_SELL_SHIFT_LEFT: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const QUICK_SELL_CTRL_LEFT: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const QUICK_SELL_CLICK: u8 = 4;

/// Sell-status codes matching `CPanelStore::HandleMouseoverInventoryItem`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SELL_STATUS_OK: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SELL_STATUS_STOLEN_REFUSED: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SELL_STATUS_RESTRICTED: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SELL_STATUS_MERCHANT_CANT_AFFORD: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SELL_STATUS_ZERO_VALUE: u8 = 4;

/// Classified fast-trade action for a store or inventory click.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STORE_ACT_NONE: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STORE_ACT_BUY_ONE: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STORE_ACT_BUY_MULTI: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STORE_ACT_SELL: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STORE_ACT_REFUSE_EQUIPPED: u8 = 4;

/// Inbound packet kinds observed for multi-buy pacing.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const INBOUND_STORE_NONE: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const INBOUND_STORE_TX_OK: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const INBOUND_STORE_TX_FAIL: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const INBOUND_STORE_CONFIRM: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const INBOUND_STORE_CLOSE: u8 = 4;

/// Multi-buy queue lifecycle state.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const QUEUE_STATE_IDLE: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const QUEUE_STATE_RUNNING: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const QUEUE_STATE_PENDING_DONE: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const QUEUE_STATE_PENDING_STOP: u8 = 3;

/// Step verdict returned by [`MultiBuyQueue::step`].
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const QUEUE_STEP_NONE: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const QUEUE_STEP_SEND: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const QUEUE_STEP_DONE: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const QUEUE_STEP_STOPPED: u8 = 3;

/// Reason a multi-buy batch stopped early.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STOP_NONE: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STOP_CANCELLED: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STOP_STORE_CLOSED: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STOP_DECLINED: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STOP_OUT_OF_STOCK: u8 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STOP_TIMEOUT: u8 = 5;

/// Wire constants matching `CNWMessage` / `CNWCMessage::HandleServerToPlayer*`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MSG_FRAME_MARKER: u8 = b'P';
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MSG_MAJOR_STORE: u8 = 0x07;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MSG_STORE_CONFIRM: u8 = 0x03;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MSG_STORE_CLOSE: u8 = 0x06;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MSG_MAJOR_CCMESSAGE: u8 = 0x12;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MSG_CC_FEEDBACK: u8 = 0x0b;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MSG_BYTE_STREAM_START: usize = 7;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MSG_TYPE_WORD: u8 = 5;

/// `CNWSCreature::SendFeedbackMessage` store feedback ids.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FEEDBACK_CONTAINER_NOT_EMPTY: u16 = 0x64;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FEEDBACK_CANT_BUY_ITEM: u16 = 0x65;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FEEDBACK_NOT_ENOUGH_GOLD: u16 = 0x66;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FEEDBACK_TX_SUCCEEDED: u16 = 0x67;

/// GUI box four-char tags (`CGuiObject::GetGuiObjType`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TAG_STORE: i32 = 0x5374_6f72; // 'Stor'
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TAG_INV_REPO: i32 = 0x496e_7652; // 'InvR'
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TAG_CONTAINER: i32 = 0x4374_6e72; // 'Ctnr'

/// `CNWCItem::ActivateRadialMenu` flag bits (`CGuiItemMenu::ActivateRadialMenu`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RADIAL_FLAG_POSSESSED: i32 = 0x01;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RADIAL_FLAG_EQUIPPED: i32 = 0x02;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RADIAL_FLAG_STORE: i32 = 0x08;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RADIAL_FLAG_QUICKBAR: i32 = 0x10;

/// SDL modifier masks matching `SdlKeymod`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SDL_KMOD_SHIFT: i32 = 0x0003;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SDL_KMOD_CTRL: i32 = 0x00c0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SDL_KMOD_ALT: i32 = 0x0300;

/// Default hard ceiling on one multi-buy batch and per-item server reply timeout.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MULTI_BUY_MAX_QTY: i32 = 999;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MULTI_BUY_TIMEOUT_MS: i64 = 5_000;

/// Quantity stepper numeric state (`BuyPrompt`), `#[repr(C)]` for direct FFI.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct BuyPromptCore {
    pub max_qty: i32,
    pub qty: i32,
    pub unit_price: u32,
    pub player_gold: u32,
    pub replace: u8,
    pub _pad: [u8; 3],
}

/// Paced multi-buy queue state machine.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct MultiBuyQueue {
    pub state: u8,
    pub waiting_confirm: u8,
    pub saw_tx_ok: u8,
    pub saw_tx_fail: u8,
    pub last_stop: u8,
    pub _pad: [u8; 3],
    pub oid: u32,
    pub target_owner: u32,
    pub total: i32,
    pub bought: i32,
    pub sent_at_ms: i64,
}

#[cfg(verus_keep_ghost)]
verus! {

#[verifier::external_type_specification]
pub struct ExBuyPromptCore(BuyPromptCore);

#[verifier::external_type_specification]
pub struct ExMultiBuyQueue(MultiBuyQueue);

} // verus!

/// Compute the buy price of a store item matching `CPanelStore::HandleMouseoverStoreItem`:
/// `0` when `base_cost == 0`, otherwise `max(1, trunc((markup / 100.0) * base_cost))`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn calc_buy_price(base_cost: u32, markup: i16) -> u32 {
    if base_cost == 0 {
        return 0;
    }
    let raw = ((markup as f64) / 100.0) * (base_cost as f64);
    if !raw.is_finite() || raw < 1.0 {
        1
    } else if raw >= u32::MAX as f64 {
        u32::MAX
    } else {
        raw as u32
    }
}

/// Compute the sell price of an inventory item matching `CPanelStore::HandleMouseoverInventoryItem`:
/// `0` when `base_cost == 0`, otherwise `max(1, trunc((rate / 100.0) * base_cost))`, capped by
/// `max_buy_price` when `max_buy_price >= 0`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn calc_sell_price(
    base_cost: u32,
    stolen: bool,
    mark_down: u8,
    black_market_mark_down: u8,
    max_buy_price: i32,
) -> u32 {
    if base_cost == 0 {
        return 0;
    }
    let rate = if stolen { black_market_mark_down } else { mark_down };
    let raw = ((rate as f64) / 100.0) * (base_cost as f64);
    let mut price = if !raw.is_finite() || raw < 1.0 {
        1
    } else if raw >= u32::MAX as f64 {
        u32::MAX
    } else {
        raw as u32
    };
    if max_buy_price >= 0 && price > max_buy_price as u32 {
        price = max_buy_price as u32;
    }
    price
}

/// Classify merchant acceptance of an inventory item in exact `CPanelStore::HandleMouseoverInventoryItem` order.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == SELL_STATUS_OK
            || r == SELL_STATUS_STOLEN_REFUSED
            || r == SELL_STATUS_RESTRICTED
            || r == SELL_STATUS_MERCHANT_CANT_AFFORD
            || r == SELL_STATUS_ZERO_VALUE,
        (stolen && !black_market) ==> r == SELL_STATUS_STOLEN_REFUSED,
        (!(stolen && !black_market) && restricted) ==> r == SELL_STATUS_RESTRICTED,
        (!(stolen && !black_market) && !restricted && store_gold >= 0 && (price as i64) > (store_gold as i64))
            ==> r == SELL_STATUS_MERCHANT_CANT_AFFORD,
))]
pub const fn calc_sell_status(
    price: u32,
    stolen: bool,
    black_market: bool,
    restricted: bool,
    store_gold: i32,
) -> u8 {
    if stolen && !black_market {
        return SELL_STATUS_STOLEN_REFUSED;
    }
    if restricted {
        return SELL_STATUS_RESTRICTED;
    }
    if store_gold >= 0 && (price as i64) > (store_gold as i64) {
        return SELL_STATUS_MERCHANT_CANT_AFFORD;
    }
    if price == 0 {
        return SELL_STATUS_ZERO_VALUE;
    }
    SELL_STATUS_OK
}

/// Classify a click on a store item box (`'Stor'`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == STORE_ACT_NONE || r == STORE_ACT_BUY_ONE || r == STORE_ACT_BUY_MULTI,
        (!enabled || ctrl || alt) ==> r == STORE_ACT_NONE,
        (enabled && !ctrl && !alt && right_click) ==> (
            (shift && fast_buy_mode != FAST_BUY_OFF) <==> r == STORE_ACT_BUY_ONE
        ),
        (enabled && !ctrl && !alt && !right_click && shift && multi_buy) ==> r == STORE_ACT_BUY_MULTI,
        (enabled && !ctrl && !alt && !right_click && !shift && fast_buy_mode == FAST_BUY_CLICK) ==> r == STORE_ACT_BUY_ONE,
))]
pub const fn classify_store_click(
    enabled: bool,
    fast_buy_mode: u8,
    multi_buy: bool,
    shift: bool,
    ctrl: bool,
    alt: bool,
    right_click: bool,
) -> u8 {
    if !enabled || ctrl || alt {
        return STORE_ACT_NONE;
    }
    if right_click {
        if shift && fast_buy_mode != FAST_BUY_OFF {
            return STORE_ACT_BUY_ONE;
        }
        return STORE_ACT_NONE;
    }
    if shift {
        if multi_buy {
            return STORE_ACT_BUY_MULTI;
        }
        return STORE_ACT_NONE;
    }
    if fast_buy_mode == FAST_BUY_CLICK {
        STORE_ACT_BUY_ONE
    } else {
        STORE_ACT_NONE
    }
}

/// Classify a click on a player inventory item (backpack, open item bag, or equipped slot) while trading.
///
/// Safety invariants verified here:
/// - Never returns `STORE_ACT_SELL` when `guard_equipped && is_equipped`.
/// - Never intercepts Alt-modified clicks (reserved for `ui.nativemove`).
/// - Never quick-sells a container on unmodified single-click (so double-clicking bags still opens them).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == STORE_ACT_NONE || r == STORE_ACT_SELL || r == STORE_ACT_REFUSE_EQUIPPED,
        (!enabled || !store_open || quick_sell_mode == QUICK_SELL_OFF || alt) ==> r == STORE_ACT_NONE,
        (guard_equipped && is_equipped) ==> r != STORE_ACT_SELL,
        (quick_sell_mode == QUICK_SELL_CLICK && is_container && !is_equipped) ==> r == STORE_ACT_NONE,
))]
pub const fn classify_inv_trade_click(
    enabled: bool,
    store_open: bool,
    quick_sell_mode: u8,
    guard_equipped: bool,
    is_equipped: bool,
    is_container: bool,
    right_click: bool,
    shift: bool,
    ctrl: bool,
    alt: bool,
) -> u8 {
    if !enabled || !store_open || quick_sell_mode == QUICK_SELL_OFF || alt {
        return STORE_ACT_NONE;
    }
    let matched = match quick_sell_mode {
        QUICK_SELL_SHIFT_RIGHT => right_click && shift && !ctrl,
        QUICK_SELL_SHIFT_LEFT => !right_click && shift && !ctrl,
        QUICK_SELL_CTRL_LEFT => !right_click && ctrl && !shift,
        QUICK_SELL_CLICK => !right_click && !shift && !ctrl,
        _ => false,
    };
    if !matched {
        return STORE_ACT_NONE;
    }
    if is_equipped {
        if guard_equipped {
            return STORE_ACT_REFUSE_EQUIPPED;
        }
        return STORE_ACT_SELL;
    }
    if quick_sell_mode == QUICK_SELL_CLICK && is_container {
        return STORE_ACT_NONE;
    }
    STORE_ACT_SELL
}

/// Maximum affordable quantity of an item given `unit_price`, `player_gold`, and hard `cap`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        0 <= cap <= MULTI_BUY_MAX_QTY,
    ensures
        0 <= r <= cap,
        cap == 0 ==> r == 0,
        (cap > 0 && unit_price == 0) ==> r == cap,
        (cap > 0 && unit_price > 0) ==> (r as u64) * (unit_price as u64) <= (player_gold as u64),
))]
pub fn buy_affordable_max(unit_price: u32, player_gold: u32, cap: i32) -> i32 {
    if cap <= 0 {
        return 0;
    }
    if unit_price == 0 {
        return cap;
    }
    let can: u32 = player_gold / unit_price;
    let out: i32 = if can >= cap as u32 { cap } else { can as i32 };
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((out as int) * (unit_price as int) <= (player_gold as int)) by (nonlinear_arith)
            requires
                unit_price > 0,
                (can as int) == (player_gold as int) / (unit_price as int),
                0 <= (out as int) <= (can as int),
        ;
    }
    out
}

/// Clamp a buy-prompt quantity into `[if max_qty > 0 { 1 } else { 0 }, max_qty]`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        max_qty >= 0,
    ensures
        0 <= r <= max_qty,
        max_qty > 0 ==> r >= 1,
        max_qty == 0 ==> r == 0,
))]
pub const fn buy_clamp_qty(max_qty: i32, v: i32) -> i32 {
    let lo = if max_qty > 0 { 1 } else { 0 };
    if v < lo {
        lo
    } else if v > max_qty {
        max_qty
    } else {
        v
    }
}

/// Preset chip quantity for index `0..6`: `1, 5, 10, 20, 50, Max`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        max_qty >= 0,
    ensures
        r >= 0,
        idx == 5 ==> r == max_qty,
))]
pub const fn buy_chip_qty(idx: i32, max_qty: i32) -> i32 {
    match idx {
        0 => 1,
        1 => 5,
        2 => 10,
        3 => 20,
        4 => 50,
        5 => max_qty,
        _ => 0,
    }
}

/// Step increment for buy-prompt `-` / `+` buttons and Up / Down keys.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(s =>
    ensures
        s == 1 || s == 5 || s == 10,
))]
pub const fn buy_step_mods(mods: i32) -> i32 {
    if (mods & SDL_KMOD_CTRL) != 0 {
        10
    } else if (mods & SDL_KMOD_SHIFT) != 0 {
        5
    } else {
        1
    }
}

/// Apply one typed decimal digit `0..=9` to [`BuyPromptCore`], replacing the preselected
/// default on the first keystroke and clamping into `[0, max_qty]`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    requires
        0 <= digit <= 9,
        0 <= old(state).max_qty <= MULTI_BUY_MAX_QTY,
        0 <= old(state).qty <= old(state).max_qty,
    ensures
        final(state).max_qty == old(state).max_qty,
        final(state).replace == 0,
        0 <= final(state).qty <= final(state).max_qty,
))]
pub fn buy_apply_digit(state: &mut BuyPromptCore, digit: i32) {
    let v: i64 = if state.replace != 0 {
        digit as i64
    } else {
        (state.qty as i64) * 10 + (digit as i64)
    };
    state.replace = 0;
    let m = state.max_qty as i64;
    state.qty = if v < m { v as i32 } else { state.max_qty };
}

/// Apply Backspace to [`BuyPromptCore`].
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    requires
        0 <= old(state).max_qty,
        0 <= old(state).qty <= old(state).max_qty,
    ensures
        final(state).max_qty == old(state).max_qty,
        final(state).replace == 0,
        0 <= final(state).qty <= final(state).max_qty,
        old(state).replace != 0 ==> final(state).qty == 0,
        old(state).replace == 0 ==> final(state).qty == old(state).qty / 10,
))]
pub fn buy_apply_backspace(state: &mut BuyPromptCore) {
    state.qty = if state.replace != 0 { 0 } else { state.qty / 10 };
    state.replace = 0;
}

/// Total gold cost for `qty` units at `unit_price`, saturating at 0 for non-positive `qty`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(total =>
    ensures
        qty <= 0 ==> total == 0,
        qty > 0 ==> total == (qty as u64) * (unit_price as u64),
))]
pub fn buy_total_cost(qty: i32, unit_price: u32) -> u64 {
    if qty <= 0 {
        0
    } else {
        let q = qty as u64;
        let p = unit_price as u64;
        #[cfg(verus_keep_ghost)]
        proof! {
            assert((q as int) * (p as int) <= (u64::MAX as int)) by (nonlinear_arith)
                requires 1 <= q <= (i32::MAX as u64), 0 <= p <= (u32::MAX as u64);
        }
        q * p
    }
}

/// Zero-alloc classifier for inbound server-to-player store and feedback packets.
///
/// Recognizes:
/// - `Store / ConfirmTransaction` (`0x07, 0x03`) -> `INBOUND_STORE_CONFIRM`
/// - `Store / Close` (`0x07, 0x06`) -> `INBOUND_STORE_CLOSE`
/// - `CCMessage / Feedback` (`0x12, 0x0b`): reads the 16-bit feedback ID at the start of the
///   byte stream (handling both untagged release streams at `[7..9]` and type-tagged debug
///   streams with `bytes[7] == MSG_TYPE_WORD` at `[8..10]`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    ensures
        res.0 == INBOUND_STORE_NONE
            || res.0 == INBOUND_STORE_TX_OK
            || res.0 == INBOUND_STORE_TX_FAIL
            || res.0 == INBOUND_STORE_CONFIRM
            || res.0 == INBOUND_STORE_CLOSE,
        (bytes.len() < 3 || bytes[0] != MSG_FRAME_MARKER) ==> (res.0 == INBOUND_STORE_NONE && res.1 == 0),
        (res.0 == INBOUND_STORE_TX_OK) ==> res.1 == FEEDBACK_TX_SUCCEEDED,
))]
pub fn classify_inbound_store_packet(bytes: &[u8]) -> (u8, u16) {
    if bytes.len() < 3 || bytes[0] != MSG_FRAME_MARKER {
        return (INBOUND_STORE_NONE, 0);
    }
    let major = bytes[1];
    let minor = bytes[2];
    if major == MSG_MAJOR_STORE {
        if minor == MSG_STORE_CONFIRM {
            return (INBOUND_STORE_CONFIRM, 0);
        }
        if minor == MSG_STORE_CLOSE {
            return (INBOUND_STORE_CLOSE, 0);
        }
        return (INBOUND_STORE_NONE, 0);
    }
    if major == MSG_MAJOR_CCMESSAGE && minor == MSG_CC_FEEDBACK {
        if bytes.len() < MSG_BYTE_STREAM_START + 2 {
            return (INBOUND_STORE_NONE, 0);
        }
        let end_u32 = (bytes[3] as u32)
            | ((bytes[4] as u32) << 8)
            | ((bytes[5] as u32) << 16)
            | ((bytes[6] as u32) << 24);
        let end = end_u32 as usize;
        if end < MSG_BYTE_STREAM_START + 2 || end > bytes.len() {
            return (INBOUND_STORE_NONE, 0);
        }
        let id = if end == MSG_BYTE_STREAM_START + 3
            && bytes.len() >= MSG_BYTE_STREAM_START + 3
            && bytes[MSG_BYTE_STREAM_START] == MSG_TYPE_WORD
        {
            (bytes[MSG_BYTE_STREAM_START + 1] as u16)
                | ((bytes[MSG_BYTE_STREAM_START + 2] as u16) << 8)
        } else {
            (bytes[MSG_BYTE_STREAM_START] as u16)
                | ((bytes[MSG_BYTE_STREAM_START + 1] as u16) << 8)
        };
        if id == FEEDBACK_TX_SUCCEEDED {
            return (INBOUND_STORE_TX_OK, id);
        }
        if id == FEEDBACK_NOT_ENOUGH_GOLD
            || id == FEEDBACK_CANT_BUY_ITEM
            || id == FEEDBACK_CONTAINER_NOT_EMPTY
        {
            return (INBOUND_STORE_TX_FAIL, id);
        }
    }
    (INBOUND_STORE_NONE, 0)
}

impl MultiBuyQueue {
    /// Start a new multi-buy batch of `total` items (clamped into `1..=MULTI_BUY_MAX_QTY`).
    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
        ensures
            (total <= 0) ==> (!ok && final(self).state == QUEUE_STATE_IDLE),
            (total > 0) ==> (
                ok
                && final(self).state == QUEUE_STATE_RUNNING
                && final(self).bought == 0
                && final(self).waiting_confirm == 0
                && 1 <= final(self).total <= MULTI_BUY_MAX_QTY
            ),
    ))]
    pub fn start(&mut self, oid: u32, target_owner: u32, total: i32) -> bool {
        if total <= 0 {
            self.state = QUEUE_STATE_IDLE;
            self.waiting_confirm = 0;
            self.saw_tx_ok = 0;
            self.saw_tx_fail = 0;
            self.last_stop = STOP_NONE;
            self.total = 0;
            self.bought = 0;
            return false;
        }
        let clamped = if total > MULTI_BUY_MAX_QTY {
            MULTI_BUY_MAX_QTY
        } else {
            total
        };
        self.state = QUEUE_STATE_RUNNING;
        self.waiting_confirm = 0;
        self.saw_tx_ok = 0;
        self.saw_tx_fail = 0;
        self.last_stop = STOP_NONE;
        self.oid = oid;
        self.target_owner = target_owner;
        self.total = clamped;
        self.bought = 0;
        self.sent_at_ms = 0;
        true
    }

    /// Cancel an active batch immediately.
    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(was_active =>
        ensures
            final(self).state == QUEUE_STATE_IDLE,
            final(self).waiting_confirm == 0,
            was_active <==> (old(self).state != QUEUE_STATE_IDLE),
    ))]
    pub fn cancel(&mut self) -> bool {
        let was_active = self.state != QUEUE_STATE_IDLE;
        self.state = QUEUE_STATE_IDLE;
        self.waiting_confirm = 0;
        self.saw_tx_ok = 0;
        self.saw_tx_fail = 0;
        if was_active {
            self.last_stop = STOP_CANCELLED;
        }
        was_active
    }

    /// Observe an inbound classified packet (`classify_inbound_store_packet`). Zero-alloc.
    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            0 <= old(self).bought <= old(self).total,
            old(self).total <= MULTI_BUY_MAX_QTY,
        ensures
            0 <= final(self).bought <= final(self).total,
            final(self).total == old(self).total,
            (old(self).state != QUEUE_STATE_RUNNING) ==> (*final(self) == *old(self)),
            (old(self).state == QUEUE_STATE_RUNNING && kind == INBOUND_STORE_CLOSE) ==> (
                final(self).state == QUEUE_STATE_PENDING_STOP
                && final(self).last_stop == STOP_STORE_CLOSED
                && final(self).waiting_confirm == 0
            ),
    ))]
    pub fn on_inbound(&mut self, kind: u8) {
        if self.state != QUEUE_STATE_RUNNING {
            return;
        }
        if kind == INBOUND_STORE_CLOSE {
            self.state = QUEUE_STATE_PENDING_STOP;
            self.waiting_confirm = 0;
            self.last_stop = STOP_STORE_CLOSED;
            return;
        }
        if self.waiting_confirm == 0 {
            return;
        }
        if kind == INBOUND_STORE_TX_OK {
            self.saw_tx_ok = 1;
        } else if kind == INBOUND_STORE_TX_FAIL {
            self.saw_tx_fail = 1;
        } else if kind == INBOUND_STORE_CONFIRM {
            self.waiting_confirm = 0;
            if self.saw_tx_ok != 0 && self.saw_tx_fail == 0 && self.bought < self.total {
                self.bought += 1;
                self.saw_tx_ok = 0;
                if self.bought >= self.total {
                    self.state = QUEUE_STATE_PENDING_DONE;
                    self.last_stop = STOP_NONE;
                }
            } else {
                self.saw_tx_ok = 0;
                self.saw_tx_fail = 0;
                self.state = QUEUE_STATE_PENDING_STOP;
                self.last_stop = STOP_DECLINED;
            }
        }
    }

    /// Advance the queue once per main-loop frame, returning whether to send the next buy
    /// request or report completion / early stop.
    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(act =>
        requires
            0 <= old(self).bought <= old(self).total,
            old(self).total <= MULTI_BUY_MAX_QTY,
        ensures
            act == QUEUE_STEP_NONE
                || act == QUEUE_STEP_SEND
                || act == QUEUE_STEP_DONE
                || act == QUEUE_STEP_STOPPED,
            (act == QUEUE_STEP_SEND) ==> (
                final(self).state == QUEUE_STATE_RUNNING
                && final(self).waiting_confirm == 1
                && store_open
                && item_in_store
                && !item_ghost
                && old(self).bought < old(self).total
            ),
            (act == QUEUE_STEP_DONE || act == QUEUE_STEP_STOPPED) ==> (
                final(self).state == QUEUE_STATE_IDLE && final(self).waiting_confirm == 0
            ),
    ))]
    pub fn step(
        &mut self,
        now_ms: i64,
        store_open: bool,
        item_in_store: bool,
        item_ghost: bool,
    ) -> u8 {
        if self.state == QUEUE_STATE_PENDING_DONE {
            self.state = QUEUE_STATE_IDLE;
            self.waiting_confirm = 0;
            return QUEUE_STEP_DONE;
        }
        if self.state == QUEUE_STATE_PENDING_STOP {
            self.state = QUEUE_STATE_IDLE;
            self.waiting_confirm = 0;
            return QUEUE_STEP_STOPPED;
        }
        if self.state != QUEUE_STATE_RUNNING {
            return QUEUE_STEP_NONE;
        }
        if !store_open {
            self.state = QUEUE_STATE_IDLE;
            self.waiting_confirm = 0;
            self.last_stop = STOP_STORE_CLOSED;
            return QUEUE_STEP_STOPPED;
        }
        if self.waiting_confirm != 0 {
            let elapsed: i128 = (now_ms as i128) - (self.sent_at_ms as i128);
            if elapsed >= MULTI_BUY_TIMEOUT_MS as i128 {
                self.state = QUEUE_STATE_IDLE;
                self.waiting_confirm = 0;
                self.last_stop = STOP_TIMEOUT;
                return QUEUE_STEP_STOPPED;
            }
            return QUEUE_STEP_NONE;
        }
        if self.bought >= self.total {
            self.state = QUEUE_STATE_IDLE;
            self.last_stop = STOP_NONE;
            return QUEUE_STEP_DONE;
        }
        if !item_in_store {
            self.state = QUEUE_STATE_IDLE;
            self.last_stop = STOP_OUT_OF_STOCK;
            return QUEUE_STEP_STOPPED;
        }
        if item_ghost {
            return QUEUE_STEP_NONE;
        }
        self.waiting_confirm = 1;
        self.saw_tx_ok = 0;
        self.saw_tx_fail = 0;
        self.sent_at_ms = now_ms;
        QUEUE_STEP_SEND
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pricing_and_sell_status_match_vanilla() {
        assert_eq!(calc_buy_price(0, 150), 0);
        assert_eq!(calc_buy_price(1, 10), 1);
        assert_eq!(calc_buy_price(100, 125), 125);
        assert_eq!(calc_buy_price(50, 0), 1);

        assert_eq!(calc_sell_price(0, false, 50, 25, -1), 0);
        assert_eq!(calc_sell_price(1, false, 10, 10, -1), 1);
        assert_eq!(calc_sell_price(200, false, 50, 25, -1), 100);
        assert_eq!(calc_sell_price(200, true, 50, 25, -1), 50);
        assert_eq!(calc_sell_price(1000, false, 50, 25, 300), 300);

        assert_eq!(calc_sell_status(100, true, false, false, -1), SELL_STATUS_STOLEN_REFUSED);
        assert_eq!(calc_sell_status(100, true, true, false, -1), SELL_STATUS_OK);
        assert_eq!(calc_sell_status(100, false, false, true, -1), SELL_STATUS_RESTRICTED);
        assert_eq!(calc_sell_status(100, false, false, false, 50), SELL_STATUS_MERCHANT_CANT_AFFORD);
        assert_eq!(calc_sell_status(100, false, false, false, 100), SELL_STATUS_OK);
        assert_eq!(calc_sell_status(0, false, false, false, -1), SELL_STATUS_ZERO_VALUE);
    }

    #[test]
    fn gesture_classification_respects_modes_and_guards() {
        // Store clicks
        assert_eq!(classify_store_click(true, FAST_BUY_CLICK, true, false, false, false, false), STORE_ACT_BUY_ONE);
        assert_eq!(classify_store_click(true, FAST_BUY_CLICK, true, true, false, false, false), STORE_ACT_BUY_MULTI);
        assert_eq!(classify_store_click(true, FAST_BUY_CLICK, false, true, false, false, false), STORE_ACT_NONE);
        assert_eq!(classify_store_click(true, FAST_BUY_MODIFIER, true, false, false, false, false), STORE_ACT_NONE);
        assert_eq!(classify_store_click(true, FAST_BUY_MODIFIER, true, true, false, false, true), STORE_ACT_BUY_ONE);
        assert_eq!(classify_store_click(true, FAST_BUY_OFF, true, true, false, false, true), STORE_ACT_NONE);
        assert_eq!(classify_store_click(true, FAST_BUY_CLICK, true, false, false, true, false), STORE_ACT_NONE);
        assert_eq!(classify_store_click(false, FAST_BUY_CLICK, true, false, false, false, false), STORE_ACT_NONE);

        // Inventory quick-sell
        assert_eq!(
            classify_inv_trade_click(true, true, QUICK_SELL_SHIFT_RIGHT, true, false, false, true, true, false, false),
            STORE_ACT_SELL
        );
        // Equipped item protected when guard_equipped = true, sold when false
        assert_eq!(
            classify_inv_trade_click(true, true, QUICK_SELL_SHIFT_RIGHT, true, true, false, true, true, false, false),
            STORE_ACT_REFUSE_EQUIPPED
        );
        assert_eq!(
            classify_inv_trade_click(true, true, QUICK_SELL_SHIFT_RIGHT, false, true, false, true, true, false, false),
            STORE_ACT_SELL
        );
        // Single-click skips containers so double-clicking bags opens them
        assert_eq!(
            classify_inv_trade_click(true, true, QUICK_SELL_CLICK, true, false, true, false, false, false, false),
            STORE_ACT_NONE
        );
        assert_eq!(
            classify_inv_trade_click(true, true, QUICK_SELL_CLICK, true, false, false, false, false, false, false),
            STORE_ACT_SELL
        );
        // Alt never triggers quick-sell (ui.nativemove)
        assert_eq!(
            classify_inv_trade_click(true, true, QUICK_SELL_SHIFT_LEFT, true, false, false, false, true, false, true),
            STORE_ACT_NONE
        );
        // Closed store never triggers quick-sell
        assert_eq!(
            classify_inv_trade_click(true, false, QUICK_SELL_SHIFT_RIGHT, true, false, false, true, true, false, false),
            STORE_ACT_NONE
        );
    }

    #[test]
    fn buy_prompt_arithmetic_and_typing() {
        assert_eq!(buy_affordable_max(25, 100, MULTI_BUY_MAX_QTY), 4);
        assert_eq!(buy_affordable_max(0, 0, MULTI_BUY_MAX_QTY), MULTI_BUY_MAX_QTY);
        assert_eq!(buy_affordable_max(1, 50_000, MULTI_BUY_MAX_QTY), MULTI_BUY_MAX_QTY);
        assert_eq!(buy_clamp_qty(10, 0), 1);
        assert_eq!(buy_clamp_qty(10, 99), 10);
        assert_eq!(buy_clamp_qty(0, 5), 0);
        assert_eq!(buy_chip_qty(0, 20), 1);
        assert_eq!(buy_chip_qty(5, 20), 20);
        assert_eq!(buy_step_mods(0), 1);
        assert_eq!(buy_step_mods(SDL_KMOD_SHIFT), 5);
        assert_eq!(buy_step_mods(SDL_KMOD_CTRL), 10);

        let mut core = BuyPromptCore { max_qty: 25, qty: 1, unit_price: 10, player_gold: 250, replace: 1, _pad: [0; 3] };
        buy_apply_digit(&mut core, 1);
        assert_eq!(core.qty, 1);
        assert_eq!(core.replace, 0);
        buy_apply_digit(&mut core, 5);
        assert_eq!(core.qty, 15);
        buy_apply_digit(&mut core, 9);
        assert_eq!(core.qty, 25); // clamped
        buy_apply_backspace(&mut core);
        assert_eq!(core.qty, 2);
        assert_eq!(buy_total_cost(core.qty, core.unit_price), 20);
    }

    #[test]
    fn inbound_packet_classifier_and_multibuy_queue() {
        assert_eq!(classify_inbound_store_packet(&[b'P', 0x07, 0x03, 15, 0, 0, 0]), (INBOUND_STORE_CONFIRM, 0));
        assert_eq!(classify_inbound_store_packet(&[b'P', 0x07, 0x06]), (INBOUND_STORE_CLOSE, 0));
        // Untagged feedback 0x67
        assert_eq!(
            classify_inbound_store_packet(&[b'P', 0x12, 0x0b, 9, 0, 0, 0, 0x67, 0x00]),
            (INBOUND_STORE_TX_OK, FEEDBACK_TX_SUCCEEDED)
        );
        // Type-tagged feedback 0x67 (tag 5 + u16)
        assert_eq!(
            classify_inbound_store_packet(&[b'P', 0x12, 0x0b, 10, 0, 0, 0, 5, 0x67, 0x00]),
            (INBOUND_STORE_TX_OK, FEEDBACK_TX_SUCCEEDED)
        );
        // Failure feedback 0x66 (not enough gold)
        assert_eq!(
            classify_inbound_store_packet(&[b'P', 0x12, 0x0b, 9, 0, 0, 0, 0x66, 0x00]),
            (INBOUND_STORE_TX_FAIL, FEEDBACK_NOT_ENOUGH_GOLD)
        );
        // Unrelated feedback 0x95 (lost gold)
        assert_eq!(
            classify_inbound_store_packet(&[b'P', 0x12, 0x0b, 13, 0, 0, 0, 0x95, 0x00, 10, 0, 0, 0]),
            (INBOUND_STORE_NONE, 0)
        );

        // Full 3-item happy path
        let mut q = MultiBuyQueue::default();
        assert!(q.start(0x1234, 0x7f00_0000, 3));
        for i in 0..3 {
            assert_eq!(q.step(1000 + i * 100, true, true, false), QUEUE_STEP_SEND);
            assert_eq!(q.step(1010 + i * 100, true, true, true), QUEUE_STEP_NONE);
            q.on_inbound(INBOUND_STORE_TX_OK);
            q.on_inbound(INBOUND_STORE_CONFIRM);
        }
        assert_eq!(q.bought, 3);
        assert_eq!(q.step(2000, true, true, false), QUEUE_STEP_DONE);
        assert_eq!(q.state, QUEUE_STATE_IDLE);

        // Finite item disappears after 1 purchase -> stops cleanly with STOP_OUT_OF_STOCK
        assert!(q.start(0x5555, 0x7f00_0000, 5));
        assert_eq!(q.step(1000, true, true, false), QUEUE_STEP_SEND);
        q.on_inbound(INBOUND_STORE_TX_OK);
        q.on_inbound(INBOUND_STORE_CONFIRM);
        assert_eq!(q.bought, 1);
        assert_eq!(q.step(1050, true, false, false), QUEUE_STEP_STOPPED);
        assert_eq!(q.last_stop, STOP_OUT_OF_STOCK);

        // Server declines without 0x67 -> STOP_DECLINED
        assert!(q.start(0x6666, 0x7f00_0000, 5));
        assert_eq!(q.step(1000, true, true, false), QUEUE_STEP_SEND);
        q.on_inbound(INBOUND_STORE_TX_FAIL);
        q.on_inbound(INBOUND_STORE_CONFIRM);
        assert_eq!(q.step(1050, true, true, false), QUEUE_STEP_STOPPED);
        assert_eq!(q.last_stop, STOP_DECLINED);
        assert_eq!(q.bought, 0);

        // Timeout
        assert!(q.start(0x7777, 0x7f00_0000, 2));
        assert_eq!(q.step(1000, true, true, false), QUEUE_STEP_SEND);
        assert_eq!(q.step(1000 + MULTI_BUY_TIMEOUT_MS, true, true, true), QUEUE_STEP_STOPPED);
        assert_eq!(q.last_stop, STOP_TIMEOUT);
    }
}
