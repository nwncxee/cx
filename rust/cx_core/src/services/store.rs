//! Verus-verified store pricing, bulk buy/sell caps, fast buy/sell gesture classification,
//! quantity prompt state machine, multi-buy & split-sell pacing queues, and inbound
//! store/feedback packet classifier (`rust/cx_host/src/services/hud/store.rs`,
//! `managed/Services/Store/`).

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

use crate::services::inventory::INVALID_OID;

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
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STORE_ACT_SELL_MULTI: u8 = 5;

/// Binding cap reason for the bulk buy/sell quantity prompt.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CAP_REASON_NONE: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CAP_REASON_NON_STACKABLE: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CAP_REASON_GOLD: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CAP_REASON_BAG_LIMIT: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CAP_REASON_BATCH_CAP: u8 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CAP_REASON_IN_STACK: u8 = 5;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CAP_REASON_MERCHANT_GOLD: u8 = 6;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CAP_REASON_ZERO_VALUE: u8 = 7;

/// Inbound packet kinds observed for multi-buy and bulk-sell pacing.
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

/// Multi-buy / bulk-sell queue lifecycle state.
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

/// Step verdict returned by [`BulkSellQueue::step`].
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SELL_STEP_NONE: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SELL_STEP_SEND_SPLIT: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SELL_STEP_SEND_SELL: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SELL_STEP_DONE: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SELL_STEP_STOPPED: u8 = 4;

/// Reason a multi-buy or bulk-sell batch stopped early.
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
/// `CNWMessage::WriteType` tags written when `CAppManager::m_bMultiplayerEnabled == 0` (single-player):
/// `CreateWriteMessage` calls `WriteBYTE(0, 3, 1)` which emits `MSG_TYPE_BYTE` (`3`) followed by
/// `WriteBits(0, 3)` emitting `MSG_TYPE_BITS` (`1`); then `WriteWORD` emits `MSG_TYPE_WORD` (`5`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MSG_TYPE_BITS: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MSG_TYPE_BYTE: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MSG_TYPE_WORD: u8 = 5;

/// `CNWSCreature::SendFeedbackMessage` store feedback ids.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FEEDBACK_PLOT_ITEM: u16 = 0x63;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FEEDBACK_CONTAINER_NOT_EMPTY: u16 = 0x64;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FEEDBACK_CANT_BUY_ITEM: u16 = 0x65;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FEEDBACK_NOT_ENOUGH_GOLD: u16 = 0x66;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FEEDBACK_TX_SUCCEEDED: u16 = 0x67;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FEEDBACK_MERCHANT_NOT_ENOUGH_GOLD: u16 = 0xf9;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FEEDBACK_STOLEN_REFUSED: u16 = 0xfa;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FEEDBACK_RESTRICTED_ITEM: u16 = 0xfb;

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

/// Standard NWN backpack geometry (`6` pages of `10 × 6` grid cells).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BACKPACK_COLS: u64 = 10;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BACKPACK_ROWS: u64 = 6;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BACKPACK_PAGES: u64 = 6;

/// Default hard ceiling on one multi-buy batch, per-step server reply timeout, and minimum
/// multiplayer request spacing (`TakePaceSec = 0.5f` in `InventoryWindow.Loot.cs`: no faster
/// than a player clicking).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MULTI_BUY_MAX_QTY: i32 = 999;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MULTI_BUY_TIMEOUT_MS: i64 = 5_000;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MULTI_BUY_MP_PACE_MS: i64 = 500;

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
    pub _pad: u8,
    pub fail_feedback: u16,
    pub oid: u32,
    pub target_owner: u32,
    pub total: i32,
    pub bought: i32,
    pub sent_at_ms: i64,
}

/// Paced bulk-sell state machine for selling all or part of a player inventory stack.
///
/// For a full stack (`sell_qty == orig_stack`), sells `oid` directly (`sell_oid = oid`).
/// For a partial stack (`1 <= sell_qty < orig_stack`), sends `SplitItem(oid, sell_qty)` so
/// `oid` itself shrinks in-place at its original inventory slot to `orig_stack - sell_qty`,
/// discovers the newly split-off stack `split_oid` of size `sell_qty`, and then sends
/// `RequestSell(split_oid)` (paced by `min_pace_ms` on multiplayer servers).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct BulkSellQueue {
    pub state: u8,
    pub need_split: u8,
    pub split_sent: u8,
    pub waiting_confirm: u8,
    pub saw_tx_ok: u8,
    pub saw_tx_fail: u8,
    pub last_stop: u8,
    pub _pad: u8,
    pub fail_feedback: u16,
    pub _pad2: u16,
    pub oid: u32,
    pub sell_oid: u32,
    pub orig_stack: i32,
    pub sell_qty: i32,
    pub sent_at_ms: i64,
}

#[cfg(verus_keep_ghost)]
verus! {

#[verifier::external_type_specification]
pub struct ExBuyPromptCore(BuyPromptCore);

#[verifier::external_type_specification]
pub struct ExMultiBuyQueue(MultiBuyQueue);

#[verifier::external_type_specification]
pub struct ExBulkSellQueue(BulkSellQueue);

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

/// Compute the merchant's buy price for selling `qty` units out of a stack of `stack_size` items
/// whose total base cost (`CNWSItem::GetCost(item, 1, 0, 0, 0)`) is `total_base_cost`.
///
/// Matches `CNWSItem::GetCost` + `CNWSStore::CalculateItemBuyPrice`:
/// - When `qty == stack_size`, uses `total_base_cost` directly (preserving 1 gp full-stack floors
///   on zero-unit-cost items like mundane arrows).
/// - When `qty < stack_size`, scales linearly by `total_base_cost / stack_size`, yielding `0`
///   when `total_base_cost < stack_size` (server refuses partial stacks worth 0 gp).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn calc_sell_stack_price(
    qty: i32,
    stack_size: i32,
    total_base_cost: u32,
    stolen: bool,
    mark_down: u8,
    black_market_mark_down: u8,
    max_buy_price: i32,
) -> u32 {
    if qty <= 0 || stack_size <= 0 || total_base_cost == 0 {
        return 0;
    }
    let q = if qty > stack_size { stack_size } else { qty };
    let sub_base = if q == stack_size {
        total_base_cost
    } else {
        (total_base_cost / (stack_size as u32)).saturating_mul(q as u32)
    };
    calc_sell_price(sub_base, stolen, mark_down, black_market_mark_down, max_buy_price)
}

/// Maximum units (`0..=stack_size`) sellable from one stack given merchant gold (`store_gold`,
/// `< 0` = unlimited) and the binding cap reason (`CAP_REASON_*`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn calc_sell_cap(
    stack_size: i32,
    total_base_cost: u32,
    stolen: bool,
    mark_down: u8,
    black_market_mark_down: u8,
    max_buy_price: i32,
    store_gold: i32,
) -> (i32, u8) {
    if stack_size <= 0 {
        return (0, CAP_REASON_NONE);
    }
    let full_offer = calc_sell_stack_price(
        stack_size,
        stack_size,
        total_base_cost,
        stolen,
        mark_down,
        black_market_mark_down,
        max_buy_price,
    );
    if full_offer == 0 {
        return (0, CAP_REASON_ZERO_VALUE);
    }
    if store_gold < 0 || (full_offer as i64) <= (store_gold as i64) {
        return (stack_size, CAP_REASON_IN_STACK);
    }
    if store_gold == 0 {
        return (0, CAP_REASON_MERCHANT_GOLD);
    }
    let budget = store_gold as u32;
    let mut lo: i32 = 0;
    let mut hi: i32 = stack_size;
    while lo < hi {
        let mid = lo + (hi - lo + 1) / 2;
        let offer = calc_sell_stack_price(
            mid,
            stack_size,
            total_base_cost,
            stolen,
            mark_down,
            black_market_mark_down,
            max_buy_price,
        );
        if offer <= budget {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    if lo == 0 {
        return (0, CAP_REASON_MERCHANT_GOLD);
    }
    let best_offer = calc_sell_stack_price(
        lo,
        stack_size,
        total_base_cost,
        stolen,
        mark_down,
        black_market_mark_down,
        max_buy_price,
    );
    if best_offer == 0 {
        (0, CAP_REASON_MERCHANT_GOLD)
    } else {
        (lo, CAP_REASON_MERCHANT_GOLD)
    }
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
/// - Never returns `STORE_ACT_SELL` or `STORE_ACT_SELL_MULTI` when `guard_equipped && is_equipped`.
/// - Never intercepts Alt-modified clicks (reserved for `ui.nativemove`).
/// - Never quick-sells a container on unmodified single-click (so double-clicking bags still opens them).
/// - Never opens bulk-sell on a container.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == STORE_ACT_NONE
            || r == STORE_ACT_SELL
            || r == STORE_ACT_SELL_MULTI
            || r == STORE_ACT_REFUSE_EQUIPPED,
        (!enabled || !store_open || alt) ==> r == STORE_ACT_NONE,
        (quick_sell_mode == QUICK_SELL_OFF && !multi_sell) ==> r == STORE_ACT_NONE,
        (guard_equipped && is_equipped) ==> (r != STORE_ACT_SELL && r != STORE_ACT_SELL_MULTI),
        (quick_sell_mode == QUICK_SELL_CLICK && is_container && !is_equipped && !shift && !ctrl && !right_click)
            ==> r == STORE_ACT_NONE,
        is_container ==> r != STORE_ACT_SELL_MULTI,
))]
pub const fn classify_inv_trade_click(
    enabled: bool,
    store_open: bool,
    quick_sell_mode: u8,
    multi_sell: bool,
    guard_equipped: bool,
    is_equipped: bool,
    is_container: bool,
    right_click: bool,
    shift: bool,
    ctrl: bool,
    alt: bool,
) -> u8 {
    if !enabled || !store_open || alt {
        return STORE_ACT_NONE;
    }
    if quick_sell_mode != QUICK_SELL_OFF {
        let matched = match quick_sell_mode {
            QUICK_SELL_SHIFT_RIGHT => right_click && shift && !ctrl,
            QUICK_SELL_SHIFT_LEFT => !right_click && shift && !ctrl,
            QUICK_SELL_CTRL_LEFT => !right_click && ctrl && !shift,
            QUICK_SELL_CLICK => !right_click && !shift && !ctrl,
            _ => false,
        };
        if matched {
            if is_equipped {
                if guard_equipped {
                    return STORE_ACT_REFUSE_EQUIPPED;
                }
                return STORE_ACT_SELL;
            }
            if quick_sell_mode == QUICK_SELL_CLICK && is_container {
                return STORE_ACT_NONE;
            }
            return STORE_ACT_SELL;
        }
    }
    if multi_sell {
        let bulk_matched = if quick_sell_mode == QUICK_SELL_SHIFT_LEFT {
            right_click && shift && !ctrl
        } else {
            !right_click && shift && !ctrl
        };
        if bulk_matched {
            if is_container {
                return STORE_ACT_NONE;
            }
            if is_equipped {
                if guard_equipped {
                    return STORE_ACT_REFUSE_EQUIPPED;
                }
                return STORE_ACT_SELL_MULTI;
            }
            return STORE_ACT_SELL_MULTI;
        }
    }
    STORE_ACT_NONE
}

/// Compute the maximum bulk-buy purchase count and binding cap reason (`CAP_REASON_*`) for a store
/// item using its `CNWBaseItem` stacking limit (`max_stack`), inventory footprint (`inv_w × inv_h`),
/// per-purchase stack count (`store_stack`), unit price, and player gold.
///
/// Non-stackable items (`max_stack <= 1`) are never bulk-buyable and return `(0, CAP_REASON_NON_STACKABLE)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    ensures
        0 <= res.0 <= MULTI_BUY_MAX_QTY,
        max_stack <= 1 ==> (res.0 == 0 && res.1 == CAP_REASON_NON_STACKABLE),
        (max_stack > 1 && unit_price > 0) ==> (res.0 as u64) * (unit_price as u64) <= (player_gold as u64),
        res.1 == CAP_REASON_NON_STACKABLE
            || res.1 == CAP_REASON_GOLD
            || res.1 == CAP_REASON_BAG_LIMIT
            || res.1 == CAP_REASON_BATCH_CAP,
))]
pub fn calc_buy_cap(
    unit_price: u32,
    player_gold: u32,
    max_stack: i32,
    store_stack: i32,
    inv_w: u8,
    inv_h: u8,
) -> (i32, u8) {
    if max_stack <= 1 {
        return (0, CAP_REASON_NON_STACKABLE);
    }
    let w: u64 = if inv_w == 0 { 1 } else { inv_w as u64 };
    let h: u64 = if inv_h == 0 { 1 } else { inv_h as u64 };
    let cols_fit: u64 = BACKPACK_COLS / w;
    let rows_fit: u64 = BACKPACK_ROWS / h;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(cols_fit <= BACKPACK_COLS && rows_fit <= BACKPACK_ROWS) by (nonlinear_arith)
            requires
                w >= 1,
                h >= 1,
                cols_fit == BACKPACK_COLS / w,
                rows_fit == BACKPACK_ROWS / h,
        ;
    }
    let per_page_raw: u64 = cols_fit * rows_fit;
    let per_page: u64 = if per_page_raw == 0 { 1 } else { per_page_raw };
    let max_stacks: u64 = per_page * BACKPACK_PAGES;
    let clamped_stack: u64 = if max_stack > 65_535 { 65_535 } else { max_stack as u64 };
    let s_store: u64 = if store_stack <= 0 { 1 } else { store_stack as u64 };
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(max_stacks <= 360 && (max_stacks as int) * (clamped_stack as int) <= (u64::MAX as int)) by (nonlinear_arith)
            requires
                cols_fit <= BACKPACK_COLS,
                rows_fit <= BACKPACK_ROWS,
                per_page_raw == cols_fit * rows_fit,
                per_page == if per_page_raw == 0 { 1 } else { per_page_raw },
                max_stacks == per_page * BACKPACK_PAGES,
                clamped_stack <= 65_535,
        ;
    }
    let total_items_cap: u64 = max_stacks * clamped_stack;
    let bag_cap_raw: u64 = total_items_cap / s_store;
    let bag_cap_u64: u64 = if bag_cap_raw == 0 { 1 } else { bag_cap_raw };
    let (limit_cap, limit_reason) = if bag_cap_u64 < (MULTI_BUY_MAX_QTY as u64) {
        (bag_cap_u64 as i32, CAP_REASON_BAG_LIMIT)
    } else {
        (MULTI_BUY_MAX_QTY, CAP_REASON_BATCH_CAP)
    };
    if unit_price == 0 {
        return (limit_cap, limit_reason);
    }
    let gold_can: u32 = player_gold / unit_price;
    if (gold_can as u64) < (limit_cap as u64) {
        let out = gold_can as i32;
        #[cfg(verus_keep_ghost)]
        proof! {
            assert((out as int) * (unit_price as int) <= (player_gold as int)) by (nonlinear_arith)
                requires
                    unit_price > 0,
                    (gold_can as int) == (player_gold as int) / (unit_price as int),
                    (out as int) == (gold_can as int),
            ;
        }
        (out, CAP_REASON_GOLD)
    } else {
        #[cfg(verus_keep_ghost)]
        proof! {
            assert((limit_cap as int) * (unit_price as int) <= (player_gold as int)) by (nonlinear_arith)
                requires
                    unit_price > 0,
                    (gold_can as int) == (player_gold as int) / (unit_price as int),
                    0 <= (limit_cap as int) <= (gold_can as int),
            ;
        }
        (limit_cap, limit_reason)
    }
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
///   byte stream across both wire encodings verified in `CNWMessage::CreateWriteMessage` /
///   `WriteBYTE` / `WriteBits` / `WriteType` / `WriteWORD`:
///   - Single-player (`m_bMultiplayerEnabled == 0`): `CreateWriteMessage` emits `MSG_TYPE_BYTE`
///     (`3`) at `[7]` and `MSG_TYPE_BITS` (`1`) at `[8]` (from `WriteBYTE(0, 3, 1)` -> `WriteBits`),
///     then `WriteWORD` emits `MSG_TYPE_WORD` (`5`) at `[9]`, placing the u16 ID at `[10..12]` (`end >= 12`).
///   - Multiplayer (`m_bMultiplayerEnabled != 0`): untagged u16 ID directly at `[7..9]` (`end >= 9`).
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
        let id = if end >= MSG_BYTE_STREAM_START + 5
            && bytes.len() >= MSG_BYTE_STREAM_START + 5
            && bytes[MSG_BYTE_STREAM_START] == MSG_TYPE_BYTE
            && bytes[MSG_BYTE_STREAM_START + 1] == MSG_TYPE_BITS
            && bytes[MSG_BYTE_STREAM_START + 2] == MSG_TYPE_WORD
        {
            (bytes[MSG_BYTE_STREAM_START + 3] as u16)
                | ((bytes[MSG_BYTE_STREAM_START + 4] as u16) << 8)
        } else {
            (bytes[MSG_BYTE_STREAM_START] as u16)
                | ((bytes[MSG_BYTE_STREAM_START + 1] as u16) << 8)
        };
        if id == FEEDBACK_TX_SUCCEEDED {
            return (INBOUND_STORE_TX_OK, id);
        }
        if id == FEEDBACK_PLOT_ITEM
            || id == FEEDBACK_CONTAINER_NOT_EMPTY
            || id == FEEDBACK_CANT_BUY_ITEM
            || id == FEEDBACK_NOT_ENOUGH_GOLD
            || id == FEEDBACK_MERCHANT_NOT_ENOUGH_GOLD
            || id == FEEDBACK_STOLEN_REFUSED
            || id == FEEDBACK_RESTRICTED_ITEM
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
            self.fail_feedback = 0;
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
        self.fail_feedback = 0;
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
        self.fail_feedback = 0;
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
    pub fn on_inbound(&mut self, kind: u8, feedback_id: u16) {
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
            self.fail_feedback = feedback_id;
        } else if kind == INBOUND_STORE_CONFIRM {
            self.waiting_confirm = 0;
            if self.saw_tx_ok != 0 && self.saw_tx_fail == 0 && self.bought < self.total {
                self.bought += 1;
                self.saw_tx_ok = 0;
                self.fail_feedback = 0;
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
    ///
    /// When `min_pace_ms > 0` (multiplayer), consecutive sends after the first are paced at least
    /// `min_pace_ms` apart (matching Take All's human-click cadence).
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
                && (old(self).bought == 0 || min_pace_ms <= 0
                    || ((now_ms as int) - (old(self).sent_at_ms as int) >= (min_pace_ms as int)))
            ),
            (act == QUEUE_STEP_DONE || act == QUEUE_STEP_STOPPED) ==> (
                final(self).state == QUEUE_STATE_IDLE && final(self).waiting_confirm == 0
            ),
    ))]
    pub fn step(
        &mut self,
        now_ms: i64,
        min_pace_ms: i64,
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
            // If a finite store item disappeared after a previous purchase, RequestBuy fails
            // silently with no feedback id; reclassify as out-of-stock once the item is gone.
            if self.last_stop == STOP_DECLINED && self.fail_feedback == 0 && !item_in_store {
                self.last_stop = STOP_OUT_OF_STOCK;
            }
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
        if self.bought > 0 && min_pace_ms > 0 {
            let since_send: i128 = (now_ms as i128) - (self.sent_at_ms as i128);
            if since_send < (min_pace_ms as i128) {
                return QUEUE_STEP_NONE;
            }
        }
        self.waiting_confirm = 1;
        self.saw_tx_ok = 0;
        self.saw_tx_fail = 0;
        self.fail_feedback = 0;
        self.sent_at_ms = now_ms;
        QUEUE_STEP_SEND
    }
}

impl BulkSellQueue {
    /// Start selling `sell_qty` units (`1..=orig_stack`) from stack `oid`.
    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
        ensures
            (orig_stack <= 0 || sell_qty <= 0 || sell_qty > orig_stack) ==> (
                !ok && final(self).state == QUEUE_STATE_IDLE
            ),
            (orig_stack > 0 && 1 <= sell_qty && sell_qty <= orig_stack) ==> (
                ok
                && final(self).state == QUEUE_STATE_RUNNING
                && final(self).oid == oid
                && final(self).orig_stack == orig_stack
                && final(self).sell_qty == sell_qty
                && final(self).waiting_confirm == 0
                && final(self).split_sent == 0
                && (final(self).need_split != 0 <==> sell_qty < orig_stack)
                && (sell_qty == orig_stack ==> final(self).sell_oid == oid)
                && (sell_qty < orig_stack ==> final(self).sell_oid == INVALID_OID)
            ),
    ))]
    pub fn start(&mut self, oid: u32, orig_stack: i32, sell_qty: i32) -> bool {
        if orig_stack <= 0 || sell_qty <= 0 || sell_qty > orig_stack {
            self.state = QUEUE_STATE_IDLE;
            self.need_split = 0;
            self.split_sent = 0;
            self.waiting_confirm = 0;
            self.saw_tx_ok = 0;
            self.saw_tx_fail = 0;
            self.last_stop = STOP_NONE;
            self.fail_feedback = 0;
            self.sell_oid = INVALID_OID;
            self.orig_stack = 0;
            self.sell_qty = 0;
            return false;
        }
        let partial = sell_qty < orig_stack;
        self.state = QUEUE_STATE_RUNNING;
        self.need_split = if partial { 1 } else { 0 };
        self.split_sent = 0;
        self.waiting_confirm = 0;
        self.saw_tx_ok = 0;
        self.saw_tx_fail = 0;
        self.last_stop = STOP_NONE;
        self.fail_feedback = 0;
        self.oid = oid;
        self.sell_oid = if partial { INVALID_OID } else { oid };
        self.orig_stack = orig_stack;
        self.sell_qty = sell_qty;
        self.sent_at_ms = 0;
        true
    }

    /// Cancel an active bulk-sell immediately.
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
        self.need_split = 0;
        self.split_sent = 0;
        self.waiting_confirm = 0;
        self.saw_tx_ok = 0;
        self.saw_tx_fail = 0;
        self.fail_feedback = 0;
        self.sell_oid = INVALID_OID;
        if was_active {
            self.last_stop = STOP_CANCELLED;
        }
        was_active
    }

    /// Count to split off (`sell_qty` when partial, `0` when full) so `oid` keeps
    /// `orig_stack - sell_qty` in-place at its original inventory slot and the newly
    /// created stack of `sell_qty` is sold instead.
    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            0 <= self.sell_qty <= self.orig_stack,
        ensures
            (self.need_split != 0) ==> r == self.sell_qty,
            (self.need_split == 0) ==> r == 0,
            r >= 0,
    ))]
    pub const fn split_count(&self) -> i32 {
        if self.need_split != 0 {
            self.sell_qty
        } else {
            0
        }
    }

    /// Observe an inbound classified store packet. Zero-alloc.
    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        ensures
            (old(self).state != QUEUE_STATE_RUNNING) ==> (*final(self) == *old(self)),
            (old(self).state == QUEUE_STATE_RUNNING && kind == INBOUND_STORE_CLOSE) ==> (
                final(self).state == QUEUE_STATE_PENDING_STOP
                && final(self).last_stop == STOP_STORE_CLOSED
                && final(self).waiting_confirm == 0
            ),
    ))]
    pub fn on_inbound(&mut self, kind: u8, feedback_id: u16) {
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
            self.fail_feedback = feedback_id;
        } else if kind == INBOUND_STORE_CONFIRM {
            self.waiting_confirm = 0;
            if self.saw_tx_ok != 0 && self.saw_tx_fail == 0 {
                self.saw_tx_ok = 0;
                self.fail_feedback = 0;
                self.state = QUEUE_STATE_PENDING_DONE;
                self.last_stop = STOP_NONE;
            } else {
                self.saw_tx_ok = 0;
                self.saw_tx_fail = 0;
                self.state = QUEUE_STATE_PENDING_STOP;
                self.last_stop = STOP_DECLINED;
            }
        }
    }

    /// Advance the bulk-sell queue once per frame.
    ///
    /// Safety invariants verified here:
    /// - Never emits `SELL_STEP_SEND_SPLIT` unless `sell_qty < orig_stack`, `orig_present`, `!orig_ghost`, and `orig_stack_now == orig_stack`.
    /// - For a partial sell, never emits `SELL_STEP_SEND_SELL` for `oid` itself: always sells a distinct newly split-off
    ///   `split_oid` (`split_oid != INVALID_OID && split_oid != oid && split_stack == sell_qty && !split_ghost`), leaving
    ///   `oid` untouched at its original inventory slot, and respects `min_pace_ms` after splitting on multiplayer servers.
    /// - For a full sell (`need_split == 0`), never emits `SELL_STEP_SEND_SELL` unless `orig_present && !orig_ghost && orig_stack_now == sell_qty`.
    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(act =>
        requires
            0 <= old(self).sell_qty <= old(self).orig_stack,
        ensures
            act == SELL_STEP_NONE
                || act == SELL_STEP_SEND_SPLIT
                || act == SELL_STEP_SEND_SELL
                || act == SELL_STEP_DONE
                || act == SELL_STEP_STOPPED,
            (act == SELL_STEP_SEND_SPLIT) ==> (
                final(self).state == QUEUE_STATE_RUNNING
                && final(self).split_sent == 1
                && store_open
                && orig_present
                && !orig_ghost
                && old(self).sell_qty < old(self).orig_stack
                && orig_stack_now == old(self).orig_stack
            ),
            (act == SELL_STEP_SEND_SELL && old(self).need_split != 0 && old(self).sell_qty < old(self).orig_stack) ==> (
                final(self).state == QUEUE_STATE_RUNNING
                && final(self).waiting_confirm == 1
                && store_open
                && final(self).sell_oid == split_oid
                && split_oid != INVALID_OID
                && split_oid != old(self).oid
                && split_stack == old(self).sell_qty
                && !split_ghost
                && (min_pace_ms <= 0 || ((now_ms as int) - (old(self).sent_at_ms as int) >= (min_pace_ms as int)))
            ),
            (act == SELL_STEP_SEND_SELL && old(self).need_split == 0) ==> (
                final(self).state == QUEUE_STATE_RUNNING
                && final(self).waiting_confirm == 1
                && store_open
                && final(self).sell_oid == old(self).oid
                && orig_present
                && !orig_ghost
                && orig_stack_now == old(self).sell_qty
            ),
            (act == SELL_STEP_DONE || act == SELL_STEP_STOPPED) ==> (
                final(self).state == QUEUE_STATE_IDLE && final(self).waiting_confirm == 0
            ),
    ))]
    #[allow(clippy::too_many_arguments)]
    pub fn step(
        &mut self,
        now_ms: i64,
        min_pace_ms: i64,
        store_open: bool,
        orig_present: bool,
        orig_stack_now: i32,
        orig_ghost: bool,
        split_oid: u32,
        split_stack: i32,
        split_ghost: bool,
    ) -> u8 {
        if self.state == QUEUE_STATE_PENDING_DONE {
            self.state = QUEUE_STATE_IDLE;
            self.waiting_confirm = 0;
            return SELL_STEP_DONE;
        }
        if self.state == QUEUE_STATE_PENDING_STOP {
            self.state = QUEUE_STATE_IDLE;
            self.waiting_confirm = 0;
            return SELL_STEP_STOPPED;
        }
        if self.state != QUEUE_STATE_RUNNING {
            return SELL_STEP_NONE;
        }
        if !store_open {
            self.state = QUEUE_STATE_IDLE;
            self.waiting_confirm = 0;
            self.last_stop = STOP_STORE_CLOSED;
            return SELL_STEP_STOPPED;
        }
        if self.waiting_confirm != 0 {
            let elapsed: i128 = (now_ms as i128) - (self.sent_at_ms as i128);
            if elapsed >= MULTI_BUY_TIMEOUT_MS as i128 {
                self.state = QUEUE_STATE_IDLE;
                self.waiting_confirm = 0;
                self.last_stop = STOP_TIMEOUT;
                return SELL_STEP_STOPPED;
            }
            return SELL_STEP_NONE;
        }
        if self.need_split != 0 && self.sell_qty < self.orig_stack {
            if self.split_sent == 0 {
                if !orig_present {
                    self.state = QUEUE_STATE_IDLE;
                    self.last_stop = STOP_DECLINED;
                    return SELL_STEP_STOPPED;
                }
                if orig_ghost {
                    return SELL_STEP_NONE;
                }
                if orig_stack_now != self.orig_stack {
                    self.state = QUEUE_STATE_IDLE;
                    self.last_stop = STOP_DECLINED;
                    return SELL_STEP_STOPPED;
                }
                self.split_sent = 1;
                self.sent_at_ms = now_ms;
                return SELL_STEP_SEND_SPLIT;
            }
            let remain = self.orig_stack - self.sell_qty;
            if orig_present && orig_stack_now != self.orig_stack && orig_stack_now != remain {
                // Unexpected stack mutation; abort rather than selling the wrong count.
                self.state = QUEUE_STATE_IDLE;
                self.last_stop = STOP_DECLINED;
                return SELL_STEP_STOPPED;
            }
            // Waiting for the newly split-off stack `split_oid` (size `sell_qty`) to arrive.
            if split_oid != INVALID_OID
                && split_oid != self.oid
                && split_stack == self.sell_qty
                && !split_ghost
            {
                if min_pace_ms > 0 {
                    let since_split: i128 = (now_ms as i128) - (self.sent_at_ms as i128);
                    if since_split < (min_pace_ms as i128) {
                        return SELL_STEP_NONE;
                    }
                }
                self.sell_oid = split_oid;
                self.need_split = 0;
                self.waiting_confirm = 1;
                self.saw_tx_ok = 0;
                self.saw_tx_fail = 0;
                self.fail_feedback = 0;
                self.sent_at_ms = now_ms;
                return SELL_STEP_SEND_SELL;
            }
            let elapsed: i128 = (now_ms as i128) - (self.sent_at_ms as i128);
            if elapsed >= MULTI_BUY_TIMEOUT_MS as i128 {
                self.state = QUEUE_STATE_IDLE;
                self.last_stop = STOP_TIMEOUT;
                return SELL_STEP_STOPPED;
            }
            return SELL_STEP_NONE;
        }
        if !orig_present {
            self.state = QUEUE_STATE_IDLE;
            self.last_stop = STOP_DECLINED;
            return SELL_STEP_STOPPED;
        }
        if orig_ghost {
            return SELL_STEP_NONE;
        }
        if orig_stack_now != self.sell_qty {
            self.state = QUEUE_STATE_IDLE;
            self.last_stop = STOP_DECLINED;
            return SELL_STEP_STOPPED;
        }
        self.sell_oid = self.oid;
        self.waiting_confirm = 1;
        self.saw_tx_ok = 0;
        self.saw_tx_fail = 0;
        self.fail_feedback = 0;
        self.sent_at_ms = now_ms;
        SELL_STEP_SEND_SELL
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

        // Partial & full stack sell pricing
        assert_eq!(calc_sell_stack_price(10, 50, 2500, false, 50, 25, -1), 250);
        assert_eq!(calc_sell_stack_price(50, 50, 2500, false, 50, 25, -1), 1250);
        assert_eq!(calc_sell_stack_price(50, 50, 2500, false, 50, 25, 600), 600);
        // Zero-unit-cost stack (99 mundane arrows worth 1 gp total): partial stack worth 0, full stack worth 1
        assert_eq!(calc_sell_stack_price(50, 99, 1, false, 50, 25, -1), 0);
        assert_eq!(calc_sell_stack_price(99, 99, 1, false, 50, 25, -1), 1);

        assert_eq!(calc_sell_status(100, true, false, false, -1), SELL_STATUS_STOLEN_REFUSED);
        assert_eq!(calc_sell_status(100, true, true, false, -1), SELL_STATUS_OK);
        assert_eq!(calc_sell_status(100, false, false, true, -1), SELL_STATUS_RESTRICTED);
        assert_eq!(calc_sell_status(100, false, false, false, 50), SELL_STATUS_MERCHANT_CANT_AFFORD);
        assert_eq!(calc_sell_status(100, false, false, false, 100), SELL_STATUS_OK);
        assert_eq!(calc_sell_status(0, false, false, false, -1), SELL_STATUS_ZERO_VALUE);
    }

    #[test]
    fn buy_and_sell_caps_report_exact_limits() {
        // Non-stackable helmet (CNWBaseItem.stacking == 1) is blocked
        assert_eq!(calc_buy_cap(50, 9999, 1, 1, 2, 2), (0, CAP_REASON_NON_STACKABLE));
        assert_eq!(calc_buy_cap(0, 9999, 1, 1, 1, 1), (0, CAP_REASON_NON_STACKABLE));
        // Stackable potion limited by gold
        assert_eq!(calc_buy_cap(50, 1250, 10, 1, 1, 1), (25, CAP_REASON_GOLD));
        // Stackable potion unaffordable
        assert_eq!(calc_buy_cap(500, 100, 10, 1, 1, 1), (0, CAP_REASON_GOLD));
        // Cheap potion limited by batch cap (999 < 3600 bag item capacity)
        assert_eq!(calc_buy_cap(1, 50_000, 10, 1, 1, 1), (MULTI_BUY_MAX_QTY, CAP_REASON_BATCH_CAP));
        // 1x3 bundle of 99 arrows limited by 6-page bag footprint (20/page * 6 = 120 stacks)
        assert_eq!(calc_buy_cap(10, 50_000, 99, 99, 1, 3), (120, CAP_REASON_BAG_LIMIT));

        // Sell caps: unlimited merchant gold -> full stack
        assert_eq!(calc_sell_cap(50, 2500, false, 50, 25, -1, -1), (50, CAP_REASON_IN_STACK));
        // Merchant has 310 gp, potions sell for 25 gp each -> max 12 (300 gp)
        assert_eq!(calc_sell_cap(50, 2500, false, 50, 25, -1, 310), (12, CAP_REASON_MERCHANT_GOLD));
        // Merchant has 10 gp, even 1 potion costs 25 gp -> 0
        assert_eq!(calc_sell_cap(50, 2500, false, 50, 25, -1, 10), (0, CAP_REASON_MERCHANT_GOLD));
        // Zero-value item -> 0
        assert_eq!(calc_sell_cap(10, 0, false, 50, 25, -1, -1), (0, CAP_REASON_ZERO_VALUE));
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

        // Inventory quick-sell + bulk-sell
        assert_eq!(
            classify_inv_trade_click(true, true, QUICK_SELL_SHIFT_RIGHT, true, true, false, false, true, true, false, false),
            STORE_ACT_SELL
        );
        // Shift+Left-click opens bulk-sell when quicksell != shiftleft
        assert_eq!(
            classify_inv_trade_click(true, true, QUICK_SELL_SHIFT_RIGHT, true, true, false, false, false, true, false, false),
            STORE_ACT_SELL_MULTI
        );
        // Even with quick-sell off, bulk-sell prompt still opens on Shift+Left-click
        assert_eq!(
            classify_inv_trade_click(true, true, QUICK_SELL_OFF, true, true, false, false, false, true, false, false),
            STORE_ACT_SELL_MULTI
        );
        // When quick-sell uses Shift+Left-click, Shift+Right-click opens bulk-sell instead
        assert_eq!(
            classify_inv_trade_click(true, true, QUICK_SELL_SHIFT_LEFT, true, true, false, false, false, true, false, false),
            STORE_ACT_SELL
        );
        assert_eq!(
            classify_inv_trade_click(true, true, QUICK_SELL_SHIFT_LEFT, true, true, false, false, true, true, false, false),
            STORE_ACT_SELL_MULTI
        );
        // Equipped item protected for BOTH quick-sell and bulk-sell when guard_equipped = true
        assert_eq!(
            classify_inv_trade_click(true, true, QUICK_SELL_SHIFT_RIGHT, true, true, true, false, true, true, false, false),
            STORE_ACT_REFUSE_EQUIPPED
        );
        assert_eq!(
            classify_inv_trade_click(true, true, QUICK_SELL_SHIFT_RIGHT, true, true, true, false, false, true, false, false),
            STORE_ACT_REFUSE_EQUIPPED
        );
        assert_eq!(
            classify_inv_trade_click(true, true, QUICK_SELL_SHIFT_RIGHT, true, false, true, false, true, true, false, false),
            STORE_ACT_SELL
        );
        assert_eq!(
            classify_inv_trade_click(true, true, QUICK_SELL_SHIFT_RIGHT, true, false, true, false, false, true, false, false),
            STORE_ACT_SELL_MULTI
        );
        // Containers never single-click sell or bulk-sell
        assert_eq!(
            classify_inv_trade_click(true, true, QUICK_SELL_CLICK, true, true, false, true, false, false, false, false),
            STORE_ACT_NONE
        );
        assert_eq!(
            classify_inv_trade_click(true, true, QUICK_SELL_SHIFT_RIGHT, true, true, false, true, false, true, false, false),
            STORE_ACT_NONE
        );
        assert_eq!(
            classify_inv_trade_click(true, true, QUICK_SELL_CLICK, true, true, false, false, false, false, false, false),
            STORE_ACT_SELL
        );
        // Alt never triggers quick-sell or bulk-sell (ui.nativemove)
        assert_eq!(
            classify_inv_trade_click(true, true, QUICK_SELL_SHIFT_LEFT, true, true, false, false, false, true, false, true),
            STORE_ACT_NONE
        );
        // Closed store never triggers quick-sell or bulk-sell
        assert_eq!(
            classify_inv_trade_click(true, false, QUICK_SELL_SHIFT_RIGHT, true, true, false, false, false, true, false, false),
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
    fn inbound_packet_classifier_handles_sp_and_mp_wire_formats() {
        assert_eq!(classify_inbound_store_packet(&[b'P', 0x07, 0x03, 15, 0, 0, 0]), (INBOUND_STORE_CONFIRM, 0));
        assert_eq!(classify_inbound_store_packet(&[b'P', 0x07, 0x06]), (INBOUND_STORE_CLOSE, 0));
        // Multiplayer (untagged) feedback 0x67
        assert_eq!(
            classify_inbound_store_packet(&[b'P', 0x12, 0x0b, 9, 0, 0, 0, 0x67, 0x00, 0x60]),
            (INBOUND_STORE_TX_OK, FEEDBACK_TX_SUCCEEDED)
        );
        // Single-player (type-tagged: MSG_TYPE_BYTE=3 + MSG_TYPE_BITS=1 from CreateWriteMessage, then MSG_TYPE_WORD=5 + u16)
        assert_eq!(
            classify_inbound_store_packet(&[b'P', 0x12, 0x0b, 12, 0, 0, 0, 3, 1, 5, 0x67, 0x00, 0x60]),
            (INBOUND_STORE_TX_OK, FEEDBACK_TX_SUCCEEDED)
        );
        // Single-player with trailing OBJECTID payload (end = 17)
        assert_eq!(
            classify_inbound_store_packet(&[
                b'P', 0x12, 0x0b, 17, 0, 0, 0, 3, 1, 5, 0x67, 0x00, 16, 0x01, 0x00, 0x00, 0x00, 0x60
            ]),
            (INBOUND_STORE_TX_OK, FEEDBACK_TX_SUCCEEDED)
        );
        // Single-player failure feedback 0xf9 (merchant not enough gold)
        assert_eq!(
            classify_inbound_store_packet(&[b'P', 0x12, 0x0b, 12, 0, 0, 0, 3, 1, 5, 0xf9, 0x00, 0x60]),
            (INBOUND_STORE_TX_FAIL, FEEDBACK_MERCHANT_NOT_ENOUGH_GOLD)
        );
        // Single-player unrelated feedback 0x95 (lost gold)
        assert_eq!(
            classify_inbound_store_packet(&[b'P', 0x12, 0x0b, 12, 0, 0, 0, 3, 1, 5, 0x95, 0x00, 0x60]),
            (INBOUND_STORE_NONE, 0)
        );
        // Failure feedback 0x66 (not enough gold) in multiplayer
        assert_eq!(
            classify_inbound_store_packet(&[b'P', 0x12, 0x0b, 9, 0, 0, 0, 0x66, 0x00]),
            (INBOUND_STORE_TX_FAIL, FEEDBACK_NOT_ENOUGH_GOLD)
        );
        // Unrelated feedback 0x95 (lost gold) in multiplayer
        assert_eq!(
            classify_inbound_store_packet(&[b'P', 0x12, 0x0b, 13, 0, 0, 0, 0x95, 0x00, 10, 0, 0, 0]),
            (INBOUND_STORE_NONE, 0)
        );
    }

    #[test]
    fn multibuy_and_bulksell_queues_pace_and_handle_stops() {
        // Full 3-item multi-buy happy path (single-player: min_pace_ms = 0)
        let mut q = MultiBuyQueue::default();
        assert!(q.start(0x1234, 0x7f00_0000, 3));
        for i in 0..3 {
            assert_eq!(q.step(1000 + i * 100, 0, true, true, false), QUEUE_STEP_SEND);
            assert_eq!(q.step(1010 + i * 100, 0, true, true, true), QUEUE_STEP_NONE);
            q.on_inbound(INBOUND_STORE_TX_OK, FEEDBACK_TX_SUCCEEDED);
            q.on_inbound(INBOUND_STORE_CONFIRM, 0);
        }
        assert_eq!(q.bought, 3);
        assert_eq!(q.step(2000, 0, true, true, false), QUEUE_STEP_DONE);
        assert_eq!(q.state, QUEUE_STATE_IDLE);

        // Multiplayer pacing: buy #1 immediate, buy #2 waits until MULTI_BUY_MP_PACE_MS (500ms) after buy #1
        assert!(q.start(0x1235, 0x7f00_0000, 2));
        assert_eq!(q.step(1000, MULTI_BUY_MP_PACE_MS, true, true, false), QUEUE_STEP_SEND);
        q.on_inbound(INBOUND_STORE_TX_OK, FEEDBACK_TX_SUCCEEDED);
        q.on_inbound(INBOUND_STORE_CONFIRM, 0);
        assert_eq!(q.bought, 1);
        assert_eq!(q.step(1200, MULTI_BUY_MP_PACE_MS, true, true, false), QUEUE_STEP_NONE);
        assert_eq!(q.step(1499, MULTI_BUY_MP_PACE_MS, true, true, false), QUEUE_STEP_NONE);
        assert_eq!(q.step(1500, MULTI_BUY_MP_PACE_MS, true, true, false), QUEUE_STEP_SEND);
        q.on_inbound(INBOUND_STORE_TX_OK, FEEDBACK_TX_SUCCEEDED);
        q.on_inbound(INBOUND_STORE_CONFIRM, 0);
        assert_eq!(q.step(1600, MULTI_BUY_MP_PACE_MS, true, true, false), QUEUE_STEP_DONE);

        // Finite item disappears after 1 purchase -> STOP_OUT_OF_STOCK even if Confirm raced GuiStore 'D'
        assert!(q.start(0x5555, 0x7f00_0000, 5));
        assert_eq!(q.step(1000, 0, true, true, false), QUEUE_STEP_SEND);
        q.on_inbound(INBOUND_STORE_TX_OK, FEEDBACK_TX_SUCCEEDED);
        q.on_inbound(INBOUND_STORE_CONFIRM, 0);
        assert_eq!(q.bought, 1);
        assert_eq!(q.step(1010, 0, true, true, false), QUEUE_STEP_SEND);
        q.on_inbound(INBOUND_STORE_CONFIRM, 0); // silent reject because item already removed
        assert_eq!(q.step(1050, 0, true, false, false), QUEUE_STEP_STOPPED);
        assert_eq!(q.last_stop, STOP_OUT_OF_STOCK);

        // Server declines with gold feedback -> STOP_DECLINED preserving feedback id
        assert!(q.start(0x6666, 0x7f00_0000, 5));
        assert_eq!(q.step(1000, 0, true, true, false), QUEUE_STEP_SEND);
        q.on_inbound(INBOUND_STORE_TX_FAIL, FEEDBACK_NOT_ENOUGH_GOLD);
        q.on_inbound(INBOUND_STORE_CONFIRM, 0);
        assert_eq!(q.step(1050, 0, true, true, false), QUEUE_STEP_STOPPED);
        assert_eq!(q.last_stop, STOP_DECLINED);
        assert_eq!(q.fail_feedback, FEEDBACK_NOT_ENOUGH_GOLD);
        assert_eq!(q.bought, 0);

        // Timeout
        assert!(q.start(0x7777, 0x7f00_0000, 2));
        assert_eq!(q.step(1000, 0, true, true, false), QUEUE_STEP_SEND);
        assert_eq!(q.step(1000 + MULTI_BUY_TIMEOUT_MS, 0, true, true, true), QUEUE_STEP_STOPPED);
        assert_eq!(q.last_stop, STOP_TIMEOUT);

        // Bulk-sell full stack (no split needed; sells original oid directly)
        let mut sq = BulkSellQueue::default();
        assert!(sq.start(0x2001, 20, 20));
        assert_eq!(sq.need_split, 0);
        assert_eq!(sq.split_count(), 0);
        assert_eq!(sq.step(1000, 0, true, true, 20, false, INVALID_OID, 0, false), SELL_STEP_SEND_SELL);
        assert_eq!(sq.sell_oid, 0x2001);
        sq.on_inbound(INBOUND_STORE_TX_OK, FEEDBACK_TX_SUCCEEDED);
        sq.on_inbound(INBOUND_STORE_CONFIRM, 0);
        assert_eq!(sq.step(1050, 0, true, false, 0, false, INVALID_OID, 0, false), SELL_STEP_DONE);

        // Bulk-sell partial stack (SP): split off sell_qty (15) so orig oid keeps 35 in-place,
        // discover new split_oid (0x2099, stack 15), and sell split_oid instead of orig oid.
        assert!(sq.start(0x2002, 50, 15));
        assert_eq!(sq.need_split, 1);
        assert_eq!(sq.split_count(), 15);
        assert_eq!(sq.step(2000, 0, true, true, 50, false, INVALID_OID, 0, false), SELL_STEP_SEND_SPLIT);
        // Before split_oid arrives, orig may still read 50 (other page) or 35 (same page) — neither stops
        assert_eq!(sq.step(2050, 0, true, true, 35, false, INVALID_OID, 0, false), SELL_STEP_NONE);
        // Once split_oid (0x2099) arrives with stack 15, sells 0x2099 (leaving 0x2002 in its original slot!)
        assert_eq!(sq.step(2100, 0, true, true, 35, false, 0x2099, 15, false), SELL_STEP_SEND_SELL);
        assert_eq!(sq.sell_oid, 0x2099);
        sq.on_inbound(INBOUND_STORE_TX_OK, FEEDBACK_TX_SUCCEEDED);
        sq.on_inbound(INBOUND_STORE_CONFIRM, 0);
        assert_eq!(sq.step(2150, 0, true, true, 35, false, INVALID_OID, 0, false), SELL_STEP_DONE);

        // Bulk-sell partial stack on MP: paces RequestSell at least 500ms after SplitItem
        assert!(sq.start(0x2005, 20, 5));
        assert_eq!(sq.step(3000, MULTI_BUY_MP_PACE_MS, true, true, 20, false, INVALID_OID, 0, false), SELL_STEP_SEND_SPLIT);
        assert_eq!(sq.step(3200, MULTI_BUY_MP_PACE_MS, true, true, 15, false, 0x20aa, 5, false), SELL_STEP_NONE);
        assert_eq!(sq.step(3499, MULTI_BUY_MP_PACE_MS, true, true, 15, false, 0x20aa, 5, false), SELL_STEP_NONE);
        assert_eq!(sq.step(3500, MULTI_BUY_MP_PACE_MS, true, true, 15, false, 0x20aa, 5, false), SELL_STEP_SEND_SELL);
        assert_eq!(sq.sell_oid, 0x20aa);
        sq.on_inbound(INBOUND_STORE_TX_OK, FEEDBACK_TX_SUCCEEDED);
        sq.on_inbound(INBOUND_STORE_CONFIRM, 0);
        assert_eq!(sq.step(3650, MULTI_BUY_MP_PACE_MS, true, true, 15, false, INVALID_OID, 0, false), SELL_STEP_DONE);

        // Unexpected stack mutation mid-split aborts cleanly without selling
        assert!(sq.start(0x2003, 50, 15));
        assert_eq!(sq.step(4000, 0, true, true, 50, false, INVALID_OID, 0, false), SELL_STEP_SEND_SPLIT);
        assert_eq!(sq.step(4050, 0, true, true, 42, false, INVALID_OID, 0, false), SELL_STEP_STOPPED);
        assert_eq!(sq.last_stop, STOP_DECLINED);

        // Merchant ran out of gold on sell -> preserves feedback 0xf9
        assert!(sq.start(0x2004, 10, 10));
        assert_eq!(sq.step(5000, 0, true, true, 10, false, INVALID_OID, 0, false), SELL_STEP_SEND_SELL);
        sq.on_inbound(INBOUND_STORE_TX_FAIL, FEEDBACK_MERCHANT_NOT_ENOUGH_GOLD);
        sq.on_inbound(INBOUND_STORE_CONFIRM, 0);
        assert_eq!(sq.step(5050, 0, true, true, 10, false, INVALID_OID, 0, false), SELL_STEP_STOPPED);
        assert_eq!(sq.last_stop, STOP_DECLINED);
        assert_eq!(sq.fail_feedback, FEEDBACK_MERCHANT_NOT_ENOUGH_GOLD);
    }
}
