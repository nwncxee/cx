//! Items the player locked in their places (`cx_core::services::keep`): no sale of one leaves the client, whoever asks for it,
//! and what the engine tells about items gained and trades under way.
//!
//! Every sale, by the stock store panel, its confirm box, the radial menu or CX, goes out through
//! `CNWCMessage::SendPlayerToServerStore_RequestSell`, so that is where a locked item is stopped.

use core::ffi::c_void;
use core::sync::atomic::AtomicPtr;

use cx_core::services::inventory::{INVALID_OID, MSG_BARTER_CLOSE, MSG_FRAME_MARKER, MSG_MAJOR_BARTER};
use cx_core::services::keep::props;

use crate::engine::engine_gen::fns::{AddFeedbackMessageFn, SendStoreRequestSellFn};
use crate::engine::engine_gen::views::{CNWCCMessageData, CNWCItem};
use crate::engine::engine_gen::SymId;
use crate::platform::native::read_exo_bytes;
use crate::platform::sync::SpinMutex;
use crate::runtime::service::HostContext;
use crate::services::{read_trampoline, require_classes, store_opt_fn, store_trampoline};

/// Whether item `oid` is locked and must not be sold (non-zero); the player is told by then.
pub type RefusesSaleCb = unsafe extern "C" fn(oid: u32) -> u8;
/// The server told the player of an item gained; its name, as the engine has it.
pub type ItemGainedCb = unsafe extern "C" fn(name: *const u8, len: usize);

/// The engine's feedback "Acquired item". Its only text is the item's name.
const FEEDBACK_ITEM_GAINED: u16 = 0x32;
/// The barter minor that opens a trade.
const MSG_BARTER_START: u8 = 0x02;
const MAX_NAME: usize = 512;

static CB_REFUSES_SALE: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static CB_ITEM_GAINED: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static ORIG_SELL: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static ORIG_FEEDBACK: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

struct TradeState {
    open: bool,
}

static TRADE: SpinMutex<TradeState> = SpinMutex::new(TradeState { open: false });

/// Install both hooks. Bit 0: sales of locked items are stopped; bit 1: gained items are heard of.
pub fn init(ctx: &mut HostContext<'_>, refuses: Option<RefusesSaleCb>, gained: Option<ItemGainedCb>) -> u8 {
    store_opt_fn(&CB_REFUSES_SALE, refuses);
    store_opt_fn(&CB_ITEM_GAINED, gained);
    let sell: SendStoreRequestSellFn = on_request_sell;
    let orig = ctx.hooks.install_sym(SymId::SendStoreRequestSell, sell as *const () as usize as isize);
    let sales = store_trampoline(&ORIG_SELL, orig);
    let heard = require_classes(ctx, &["CNWCCMessageData"], "InventoryKeep") && {
        let feedback: AddFeedbackMessageFn = on_feedback;
        let orig = ctx.hooks.install_sym(SymId::AddFeedbackMessage, feedback as *const () as usize as isize);
        store_trampoline(&ORIG_FEEDBACK, orig)
    };
    u8::from(sales) | u8::from(heard) << 1
}

/// Whether `oid` must not be sold because the player locked it; the player is told.
pub fn refuses_sale(oid: u32) -> bool {
    oid != INVALID_OID && unsafe { read_trampoline::<RefusesSaleCb>(&CB_REFUSES_SALE) }.is_some_and(|cb| unsafe { cb(oid) } != 0)
}

unsafe extern "C" fn on_request_sell(message: isize, oid: u32) {
    if refuses_sale(oid) {
        return;
    }
    if let Some(orig) = unsafe { read_trampoline::<SendStoreRequestSellFn>(&ORIG_SELL) } {
        unsafe { orig(message, oid) };
    }
}

unsafe extern "C" fn on_feedback(app: isize, id: i32, data: isize, text: isize) {
    if id as u16 == FEEDBACK_ITEM_GAINED && data != 0 {
        let d = CNWCCMessageData::new(data);
        let (strings, count) = unsafe { (d.strings(), d.string_count()) };
        if strings != 0
            && count > 0
            && let Some(cb) = unsafe { read_trampoline::<ItemGainedCb>(&CB_ITEM_GAINED) }
        {
            let (name, _) = unsafe { read_exo_bytes(core::ptr::with_exposed_provenance(strings as usize), MAX_NAME) };
            unsafe { cb(name.as_ptr(), name.len()) };
        }
    }
    if let Some(orig) = unsafe { read_trampoline::<AddFeedbackMessageFn>(&ORIG_FEEDBACK) } {
        unsafe { orig(app, id, data, text) };
    }
}

/// From `server_link::on_inbound`, for every server frame: a trade opens and closes. The server closes it for both sides.
#[inline]
pub fn observe_inbound_packet(bytes: &[u8]) {
    if let [MSG_FRAME_MARKER, MSG_MAJOR_BARTER, minor, ..] = bytes {
        match *minor {
            MSG_BARTER_START => TRADE.lock().open = true,
            MSG_BARTER_CLOSE => TRADE.lock().open = false,
            _ => {}
        }
    }
}

/// A trade with another player is open.
pub fn trading() -> bool {
    TRADE.lock().open
}

/// The module is left, and a trade with it.
pub fn forget() {
    TRADE.lock().open = false;
}

/// The base item of `oid` and a number for its properties and the price of one, as the client was told them. The client is not
/// told of every property (an enhancement bonus, say), but the price counts them all. None when it is no item.
pub fn item_facts(oid: u32) -> Option<(u32, u64)> {
    let it = super::inventory::item_ptr_for(oid);
    if it == 0 {
        return None;
    }
    let item = CNWCItem::new(it);
    let base = unsafe { item.base_item() } as u32;
    let price = unsafe { item.cost() / item.stack_size().max(1) as u32 };
    let all = unsafe { item.active_properties() };
    let count = if all.is_null() { 0 } else { unsafe { item.active_property_count() }.clamp(0, 256) };
    let one = |i: i32| {
        let p = all.at(i as isize);
        unsafe { [p.property_name(), p.sub_type(), p.cost_table_value(), p.param1_value() as u16] }
    };
    Some((base, props((0..count).map(one), price)))
}

#[cfg(test)]
mod tests {
    use super::*;

    unsafe extern "C" fn refuses_odd(oid: u32) -> u8 {
        (oid & 1) as u8
    }

    #[test]
    fn a_sale_is_refused_only_by_the_callback() {
        assert!(!refuses_sale(0x8000_0001), "none set");
        store_opt_fn::<RefusesSaleCb>(&CB_REFUSES_SALE, Some(refuses_odd));
        assert!(refuses_sale(0x8000_0001) && !refuses_sale(0x8000_0002) && !refuses_sale(INVALID_OID));
        store_opt_fn::<RefusesSaleCb>(&CB_REFUSES_SALE, None);
    }

    #[test]
    fn a_trade_is_open_from_its_start_to_its_close() {
        let seen = |minor: u8| {
            observe_inbound_packet(&[MSG_FRAME_MARKER, MSG_MAJOR_BARTER, minor, 0]);
            trading()
        };
        assert!(!trading());
        assert!(seen(MSG_BARTER_START) && seen(0x08) && seen(0x0a));
        observe_inbound_packet(b"P\x0d\x04");
        assert!(trading(), "another message");
        assert!(!seen(MSG_BARTER_CLOSE));
        seen(MSG_BARTER_START);
        forget();
        assert!(!trading());
    }
}
