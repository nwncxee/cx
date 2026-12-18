//! Pure-Rust fast-trade / store service (`managed/Services/Store/StoreService.cs`).
//!
//! Owns the three store/inventory click hooks (`StoreBoxSingleClick`, `MultiInvboxLMouseUp`,
//! `ItemActivateRadialMenu`), live store pricing queries, equipped-item safety checks,
//! Buy/Sell radial callback identification, and the paced multi-buy queue driven by inbound
//! `CCMessage / Feedback` (`0x67`) and `Store / ConfirmTransaction` (`0x07 / 0x03`).

use alloc::format;
use alloc::vec::Vec;
use core::ffi::c_void;
use core::sync::atomic::{AtomicPtr, Ordering};

use cx_core::services::inventory::{BAG_PAGES, BAG_ROWS, EQUIPPED_ITEMS_COUNT, INVALID_OID, LOOT_ROWS, TYPE_ITEM};
use cx_core::services::store::{
    BulkSellQueue, FAST_BUY_OFF, MULTI_BUY_MP_PACE_MS, MultiBuyQueue, QUEUE_STATE_IDLE,
    QUEUE_STATE_RUNNING, QUEUE_STEP_SEND, QUICK_SELL_SHIFT_RIGHT, RADIAL_FLAG_EQUIPPED,
    RADIAL_FLAG_POSSESSED, RADIAL_FLAG_QUICKBAR, RADIAL_FLAG_STORE, SDL_KMOD_ALT, SDL_KMOD_CTRL,
    SDL_KMOD_SHIFT, SELL_STATUS_OK, SELL_STEP_DONE, SELL_STEP_NONE, SELL_STEP_SEND_SELL,
    SELL_STEP_SEND_SPLIT, SELL_STEP_STOPPED, STOP_STORE_CLOSED, STORE_ACT_BUY_MULTI,
    STORE_ACT_BUY_ONE, STORE_ACT_REFUSE_EQUIPPED, STORE_ACT_SELL, STORE_ACT_SELL_MULTI,
    TAG_CONTAINER, TAG_INV_REPO, calc_buy_cap, calc_buy_price, calc_sell_cap, calc_sell_price,
    calc_sell_status, classify_inbound_store_packet, classify_inv_trade_click, classify_store_click,
};

use crate::engine::abi::ResRef;
use crate::engine::abi::ResRefArg;
use crate::engine::engine_gen::fns::{
    ItemActivateRadialMenuFn, MultiInvboxLMouseUpFn, StoreBoxSingleClickFn,
};
use crate::engine::engine_gen::views::{
    CAppManager, CClientExoApp, CGuiDragSource, CGuiInvbox, CGuiObject, CGuiPanel, CNWBaseItem,
    CNWCCreature, CNWCItem, CNWCStore, CNWRules, CPanelInventory,
};
use crate::engine::engine_gen::{SymId, fns};
use crate::platform::sync::{LazyGlobal, SpinMutex};
use crate::runtime::knobs::KnobRef;
use crate::runtime::service::HostContext;
use crate::services::{
    live_exo_app, read_trampoline, require_classes, require_syms, store_opt_fn, store_trampoline,
};

/// Managed callback invoked when `Shift+Left-click` on a store item opens the Buy Multiple popover.
pub type OpenBuyPromptCb = unsafe extern "C" fn(oid: u32, target_owner: u32);
/// Managed callback invoked when bulk-sell is triggered on a player inventory item.
pub type OpenSellPromptCb = unsafe extern "C" fn(oid: u32);
/// Managed callback for player-visible refusal / status notices.
pub type StoreNoticeCb = unsafe extern "C" fn(msg: *const u8, len: usize);

/// Live buy quote for a store item (`BuyPrompt`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct StoreBuyQuote {
    pub ok: u8,
    pub cap_reason: u8,
    pub stackable: u8,
    pub _pad: u8,
    pub unit_price: u32,
    pub base_cost: u32,
    pub player_gold: u32,
    pub affordable_max: i32,
    pub max_stack: i32,
    pub store_stack: i32,
    pub inv_w: u8,
    pub inv_h: u8,
    pub _pad2: [u8; 2],
}

/// Live sell quote for a player inventory item (tooltip, quick-sell status & bulk-sell prompt).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct StoreSellQuote {
    pub ok: u8,
    pub status: u8,
    pub equipped: u8,
    pub cap_reason: u8,
    pub price: u32,
    pub base_cost: u32,
    pub store_gold: i32,
    pub max_buy_price: i32,
    pub stack_size: i32,
    pub max_stack: i32,
    pub sell_max: i32,
    pub mark_down: u8,
    pub bm_mark_down: u8,
    pub stolen: u8,
    pub _pad: u8,
}

/// Snapshot / tick verdict of the multi-buy queue.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct MultiBuyStatus {
    pub act: u8,
    pub stop_reason: u8,
    pub active: u8,
    pub _pad: u8,
    pub fail_feedback: u16,
    pub _pad2: u16,
    pub oid: u32,
    pub bought: i32,
    pub total: i32,
}

/// Snapshot / tick verdict of the bulk-sell (split + sell) queue.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct BulkSellStatus {
    pub act: u8,
    pub stop_reason: u8,
    pub active: u8,
    pub _pad: u8,
    pub fail_feedback: u16,
    pub _pad2: u16,
    pub oid: u32,
    pub sell_qty: i32,
    pub orig_stack: i32,
}

static K_ENABLED: KnobRef = KnobRef::new(b"store.enabled");
static K_MULTIBUY: KnobRef = KnobRef::new(b"store.multibuy");
static K_MULTISELL: KnobRef = KnobRef::new(b"store.multisell");
static K_GUARD_EQUIPPED: KnobRef = KnobRef::new(b"store.guardequipped");

static APP_MANAGER_SYM: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static RULES_SYM: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static ACTIVE_STORE_PANEL_SYM: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static ITEM_MENU_BUY_SYM: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static ITEM_MENU_SELL_SYM: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

static ORIG_STORE_CLICK: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static ORIG_MULTI_LMOUSE_UP: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static ORIG_ITEM_RADIAL: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

static CB_OPEN_BUY_PROMPT: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static CB_OPEN_SELL_PROMPT: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static CB_NOTICE: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

struct StoreState {
    ready: bool,
    fast_buy_mode: u8,
    quick_sell_mode: u8,
    radial_passthrough_depth: u32,
    queue: MultiBuyQueue,
    sell_queue: BulkSellQueue,
    sell_pre_split_oids: Vec<u32>,
    sell_candidate_oid: u32,
    sell_orig_base_item: i32,
    sell_orig_possessor: u32,
    sell_orig_in_container: bool,
    sell_orig_stolen: bool,
    sell_orig_identified: bool,
    sell_orig_page: i32,
    sell_probe_page: i32,
    sell_probe_count: i32,
    sell_probe_at_ms: i64,
}

impl StoreState {
    fn new() -> Self {
        Self {
            ready: false,
            fast_buy_mode: FAST_BUY_OFF,
            quick_sell_mode: QUICK_SELL_SHIFT_RIGHT,
            radial_passthrough_depth: 0,
            queue: MultiBuyQueue::default(),
            sell_queue: BulkSellQueue::default(),
            sell_pre_split_oids: Vec::new(),
            sell_candidate_oid: INVALID_OID,
            sell_orig_base_item: -1,
            sell_orig_possessor: INVALID_OID,
            sell_orig_in_container: false,
            sell_orig_stolen: false,
            sell_orig_identified: false,
            sell_orig_page: 0,
            sell_probe_page: 0,
            sell_probe_count: 0,
            sell_probe_at_ms: 0,
        }
    }

    fn clear_sell_tracking(&mut self) {
        self.sell_pre_split_oids.clear();
        self.sell_candidate_oid = INVALID_OID;
        self.sell_orig_base_item = -1;
        self.sell_orig_possessor = INVALID_OID;
        self.sell_orig_in_container = false;
        self.sell_orig_stolen = false;
        self.sell_orig_identified = false;
        self.sell_orig_page = 0;
        self.sell_probe_page = 0;
        self.sell_probe_count = 0;
        self.sell_probe_at_ms = 0;
    }
}

static STATE: LazyGlobal<SpinMutex<StoreState>> = LazyGlobal::new();

#[inline]
fn state() -> &'static SpinMutex<StoreState> {
    STATE.get_or_init(|| SpinMutex::new(StoreState::new()))
}

/// RAII guard so CX Inventory's own explicit radial opens are never re-intercepted as quick-sell.
pub struct RadialPassthroughGuard;

impl RadialPassthroughGuard {
    #[inline]
    pub fn enter() -> Self {
        let mut s = state().lock();
        s.radial_passthrough_depth = s.radial_passthrough_depth.saturating_add(1);
        Self
    }
}

impl Drop for RadialPassthroughGuard {
    #[inline]
    fn drop(&mut self) {
        let mut s = state().lock();
        s.radial_passthrough_depth = s.radial_passthrough_depth.saturating_sub(1);
    }
}

const REQUIRED_SYMS: &[SymId] = &[
    SymId::AppManager,
    SymId::Rules,
    SymId::GetBaseItem,
    SymId::GetGameObject,
    SymId::GetNWCMessage,
    SymId::GetInventoryPanel,
    SymId::GetOtherInventoryPanel,
    SymId::GetWorldStore,
    SymId::StoreIsRestrictedBuyItem,
    SymId::ActiveStorePanel,
    SymId::SendStoreRequestBuy,
    SymId::SendStoreRequestSell,
    SymId::SendInputSplitItem,
    SymId::StoreBoxSingleClick,
    SymId::MultiInvboxLMouseUp,
    SymId::DragSourceCancelDrag,
    SymId::ItemActivateRadialMenu,
    SymId::PlayGuiSound,
];

const REQUIRED_CLASSES: &[&str] = &[
    "CAppManager",
    "CClientExoApp",
    "CClientExoAppInternal",
    "CGuiPanel",
    "CGuiObject",
    "CGuiDragSource",
    "CGuiInvbox",
    "CPanelInventory",
    "CNWCStore",
    "CNWCItem",
    "CNWCObject",
    "CNWCCreature",
    "CNWBaseItem",
    "CNWRules",
];

/// Install fast-trade hooks and resolve store/radial symbols.
/// Returns a bitmask: bit 0 (`1`) = StoreBoxSingleClick, bit 1 (`2`) = MultiInvboxLMouseUp,
/// bit 2 (`4`) = ItemActivateRadialMenu.
pub fn init(
    ctx: &mut HostContext<'_>,
    open_buy_prompt: Option<OpenBuyPromptCb>,
    open_sell_prompt: Option<OpenSellPromptCb>,
    notice: Option<StoreNoticeCb>,
) -> u8 {
    store_opt_fn(&CB_OPEN_BUY_PROMPT, open_buy_prompt);
    store_opt_fn(&CB_OPEN_SELL_PROMPT, open_sell_prompt);
    store_opt_fn(&CB_NOTICE, notice);

    // Resolve Buy/Sell radial callbacks even if store hooks stand down (for radial promotion).
    let buy_fn = ctx.symbols.resolve(ctx.builds, SymId::ItemMenuBuy);
    ITEM_MENU_BUY_SYM.store(
        if buy_fn > 0 {
            core::ptr::with_exposed_provenance_mut(buy_fn as usize)
        } else {
            core::ptr::null_mut()
        },
        Ordering::Release,
    );
    let sell_fn = ctx.symbols.resolve(ctx.builds, SymId::ItemMenuSell);
    ITEM_MENU_SELL_SYM.store(
        if sell_fn > 0 {
            core::ptr::with_exposed_provenance_mut(sell_fn as usize)
        } else {
            core::ptr::null_mut()
        },
        Ordering::Release,
    );

    if !require_syms(ctx, REQUIRED_SYMS, "StoreService")
        || !require_classes(ctx, REQUIRED_CLASSES, "StoreService")
    {
        return 0;
    }

    let app_mgr = ctx.symbols.resolve(ctx.builds, SymId::AppManager);
    let rules = ctx.symbols.resolve(ctx.builds, SymId::Rules);
    let active_panel = ctx.symbols.resolve(ctx.builds, SymId::ActiveStorePanel);
    if app_mgr <= 0 || rules <= 0 || active_panel <= 0 {
        return 0;
    }
    APP_MANAGER_SYM.store(
        core::ptr::with_exposed_provenance_mut(app_mgr as usize),
        Ordering::Release,
    );
    RULES_SYM.store(
        core::ptr::with_exposed_provenance_mut(rules as usize),
        Ordering::Release,
    );
    ACTIVE_STORE_PANEL_SYM.store(
        core::ptr::with_exposed_provenance_mut(active_panel as usize),
        Ordering::Release,
    );

    let orig_click = ctx.hooks.install_sym(
        SymId::StoreBoxSingleClick,
        on_store_box_single_click as *const () as usize as isize,
    );
    let h_click = store_trampoline(&ORIG_STORE_CLICK, orig_click);

    let orig_up = ctx.hooks.install_sym(
        SymId::MultiInvboxLMouseUp,
        on_multi_invbox_lmouse_up as *const () as usize as isize,
    );
    let h_up = store_trampoline(&ORIG_MULTI_LMOUSE_UP, orig_up);

    let orig_rad = ctx.hooks.install_sym(
        SymId::ItemActivateRadialMenu,
        on_item_activate_radial as *const () as usize as isize,
    );
    let h_rad = store_trampoline(&ORIG_ITEM_RADIAL, orig_rad);

    state().lock().ready = h_click || h_up || h_rad;
    u8::from(h_click) | (u8::from(h_up) << 1) | (u8::from(h_rad) << 2)
}

/// Update live dropdown mode codes from C# `StoreKnobs`.
pub fn set_modes(fast_buy_mode: u8, quick_sell_mode: u8) {
    let mut s = state().lock();
    s.fast_buy_mode = fast_buy_mode;
    s.quick_sell_mode = quick_sell_mode;
}

// ---- live engine helpers ----

#[inline]
fn app_ptr() -> isize {
    unsafe { live_exo_app(&APP_MANAGER_SYM) }
}

/// True while connected to a multiplayer server (`CAppManager::m_bMultiplayerEnabled != 0`),
/// matching `CClientExoApp::GetIsMultiPlayer`.
#[inline]
fn is_multiplayer() -> bool {
    let sym = APP_MANAGER_SYM.load(Ordering::Acquire);
    if sym.is_null() {
        return false;
    }
    let mgr = unsafe { core::ptr::read_unaligned(sym.cast::<isize>()) };
    mgr != 0 && unsafe { CAppManager::new(mgr).multiplayer_enabled() } != 0
}

/// Minimum spacing between consecutive bulk-trade server requests: `MULTI_BUY_MP_PACE_MS` (500 ms,
/// matching Take All's human-click cadence) on multiplayer servers, `0` in single-player.
#[inline]
fn trade_pace_ms() -> i64 {
    if is_multiplayer() {
        MULTI_BUY_MP_PACE_MS
    } else {
        0
    }
}

#[inline]
fn msg_ptr() -> isize {
    let app = app_ptr();
    if app == 0 {
        return 0;
    }
    fns::get_nwc_message().map(|f| unsafe { f(app) }).unwrap_or(0)
}

#[inline]
fn rules_ptr() -> isize {
    let sym = RULES_SYM.load(Ordering::Acquire);
    if sym.is_null() {
        return 0;
    }
    unsafe { core::ptr::read_unaligned(sym.cast::<isize>()) }
}

#[inline]
fn base_items_ptr() -> isize {
    let r = rules_ptr();
    if r == 0 {
        0
    } else {
        unsafe { CNWRules::new(r).base_items() }
    }
}

#[inline]
fn active_store_panel_ptr() -> isize {
    let sym = ACTIVE_STORE_PANEL_SYM.load(Ordering::Acquire);
    if sym.is_null() {
        return 0;
    }
    unsafe { core::ptr::read_unaligned(sym.cast::<isize>()) }
}

#[inline]
fn world_store_ptr() -> isize {
    let app = app_ptr();
    if app == 0 {
        return 0;
    }
    fns::get_world_store()
        .map(|f| unsafe { f(app) })
        .unwrap_or(0)
}

#[inline]
fn player_id() -> u32 {
    let app = app_ptr();
    if app == 0 {
        return INVALID_OID;
    }
    let internal = unsafe { CClientExoApp::new(app).internal() };
    if internal.is_null() {
        INVALID_OID
    } else {
        unsafe { internal.player_creature_id() }
    }
}

#[inline]
fn creature_ptr(oid: u32) -> isize {
    let app = app_ptr();
    if app == 0 || oid == INVALID_OID {
        return 0;
    }
    let Some(get_obj) = fns::get_game_object() else {
        return 0;
    };
    let go = unsafe { get_obj(app, oid) };
    if go == 0 {
        return 0;
    }
    let g = crate::engine::engine_gen::views::CGameObject::new(go);
    if unsafe { g.r#type() } != cx_core::services::inventory::TYPE_CREATURE {
        return 0;
    }
    unsafe { g.as_nwc_creature().ptr }
}

#[inline]
fn item_ptr(oid: u32) -> isize {
    let app = app_ptr();
    if app == 0 || oid == INVALID_OID {
        return 0;
    }
    let Some(get_obj) = fns::get_game_object() else {
        return 0;
    };
    let go = unsafe { get_obj(app, oid) };
    if go == 0 {
        return 0;
    }
    let g = crate::engine::engine_gen::views::CGameObject::new(go);
    if unsafe { g.r#type() } != TYPE_ITEM {
        return 0;
    }
    unsafe { g.as_nwc_item() }
}

#[inline]
fn item_base_metrics(item: isize) -> (i32, u8, u8, bool) {
    if item == 0 {
        return (1, 1, 1, false);
    }
    let bases = base_items_ptr();
    let Some(get_base) = fns::get_base_item() else {
        return (1, 1, 1, false);
    };
    if bases == 0 {
        return (1, 1, 1, false);
    }
    let base_id = unsafe { CNWCItem::new(item).base_item() };
    let b = CNWBaseItem::new(unsafe { get_base(bases, base_id) });
    if b.is_null() {
        return (1, 1, 1, false);
    }
    let stacking = unsafe { b.stacking() }.max(1) as i32;
    let w = unsafe { b.inv_slot_width() }.max(1);
    let h = unsafe { b.inv_slot_height() }.max(1);
    let container = unsafe { b.container() } != 0;
    (stacking, w, h, container)
}

#[inline]
fn is_item_container(item: isize) -> bool {
    item_base_metrics(item).3
}

#[inline]
fn mods() -> i32 {
    fns::sdl_get_mod_state().map(|f| unsafe { f() }).unwrap_or(0)
}

#[inline]
fn gui_sound(resref: &[u8]) {
    if let Some(play) = fns::play_gui_sound() {
        let rr = ResRef::of_bytes(resref, true);
        unsafe { play(ResRefArg::of(&rr), 0) };
    }
}

#[inline]
fn emit_notice(msg: &str) {
    if let Some(cb) = unsafe { read_trampoline::<StoreNoticeCb>(&CB_NOTICE) } {
        unsafe { cb(msg.as_ptr(), msg.len()) };
    }
}

/// Match `CGuiStoreInvBox::HandleInventorySingleClick` / `CGuiItemMenu::RadialMenuItemBuy`
/// target-owner resolution (henchman inventory when open alone, else `INVALID_OID` = player).
fn resolve_buy_target_owner() -> u32 {
    let app = app_ptr();
    if app == 0 {
        return INVALID_OID;
    }
    let other = fns::get_other_inventory_panel()
        .map(|f| unsafe { f(app) })
        .unwrap_or(0);
    if other != 0 && unsafe { CGuiPanel::new(other).active_node() } != 0 {
        let mine = fns::get_inventory_panel()
            .map(|f| unsafe { f(app) })
            .unwrap_or(0);
        if mine != 0 && unsafe { CGuiPanel::new(mine).active_node() } == 0 {
            return unsafe { CPanelInventory::new(other).shown_oid() };
        }
    }
    INVALID_OID
}

#[inline]
fn send_buy_now(oid: u32, target_owner: u32) -> bool {
    let msg = msg_ptr();
    if msg == 0 {
        return false;
    }
    if let Some(f) = fns::send_store_request_buy() {
        unsafe { f(msg, oid, 0xff, 0xff, target_owner) };
        true
    } else {
        false
    }
}

#[inline]
fn send_sell_now(oid: u32) -> bool {
    let msg = msg_ptr();
    if msg == 0 {
        return false;
    }
    if let Some(f) = fns::send_store_request_sell() {
        unsafe { f(msg, oid) };
        true
    } else {
        false
    }
}

#[inline]
fn send_split_now(oid: u32, split_count: i32) -> bool {
    let msg = msg_ptr();
    if msg == 0 || split_count <= 0 {
        return false;
    }
    if let Some(f) = fns::send_input_split_item() {
        unsafe { f(msg, oid, split_count) };
        true
    } else {
        false
    }
}

// ---- public queries ----

/// True while a merchant store is currently open.
pub fn is_store_open() -> bool {
    if active_store_panel_ptr() != 0 {
        return true;
    }
    let st = world_store_ptr();
    st != 0 && unsafe { CNWCStore::new(st).open() } != 0
}

/// True when `oid` is currently equipped in any of the player's 18 equipment slots.
pub fn is_item_equipped(oid: u32) -> bool {
    if oid == INVALID_OID {
        return false;
    }
    let cre = creature_ptr(player_id());
    if cre == 0 {
        return false;
    }
    let ptr = CNWCCreature::new(cre).equipped_items_ptr();
    for i in 0..EQUIPPED_ITEMS_COUNT {
        if unsafe { core::ptr::read_unaligned(ptr.add(i)) } == oid {
            return true;
        }
    }
    false
}

/// Identify whether a radial slot's callback function pointer is `CGuiItemMenu::RadialMenuItemBuy` (`1`),
/// `CGuiItemMenu::RadialMenuItemSell` (`2`), or neither (`0`). Language-independent across all TLKs.
pub fn trade_radial_fn_kind(fn_ptr: isize) -> u8 {
    if fn_ptr == 0 {
        return 0;
    }
    let buy = ITEM_MENU_BUY_SYM.load(Ordering::Acquire) as usize as isize;
    if buy != 0 && fn_ptr == buy {
        return 1;
    }
    let sell = ITEM_MENU_SELL_SYM.load(Ordering::Acquire) as usize as isize;
    if sell != 0 && fn_ptr == sell {
        return 2;
    }
    0
}

/// Fresh read of an item's live `CGuiIcon*` (never cached across frames per `ItemGuiIcon` invariant).
pub fn item_gui_icon(oid: u32) -> isize {
    let it = item_ptr(oid);
    if it == 0 {
        0
    } else {
        unsafe { CNWCItem::new(it).gui_icon() }
    }
}

/// Compute a live buy quote for store item `oid` (unit price, player gold, base-item stacking
/// limit, and exact bulk-buy cap with reason).
pub fn buy_quote(oid: u32) -> StoreBuyQuote {
    let it = item_ptr(oid);
    let st = world_store_ptr();
    if it == 0 || st == 0 {
        return StoreBuyQuote::default();
    }
    let item = CNWCItem::new(it);
    let store = CNWCStore::new(st);
    let base_cost = unsafe { item.cost() };
    let markup = unsafe { store.mark_up() };
    let unit_price = calc_buy_price(base_cost, markup);
    let cre = creature_ptr(player_id());
    let player_gold = if cre == 0 {
        0
    } else {
        unsafe { CNWCCreature::new(cre).gold() }
    };
    let (max_stack, inv_w, inv_h, _) = item_base_metrics(it);
    let store_stack = unsafe { item.stack_size() }.max(1);
    let (affordable_max, cap_reason) =
        calc_buy_cap(unit_price, player_gold, max_stack, store_stack, inv_w, inv_h);
    StoreBuyQuote {
        ok: 1,
        cap_reason,
        stackable: u8::from(max_stack > 1),
        _pad: 0,
        unit_price,
        base_cost,
        player_gold,
        affordable_max,
        max_stack,
        store_stack,
        inv_w,
        inv_h,
        _pad2: [0; 2],
    }
}

/// Compute a live sell quote for player item `oid` while a store is open.
pub fn sell_quote(oid: u32) -> StoreSellQuote {
    if !is_store_open() {
        return StoreSellQuote::default();
    }
    let it = item_ptr(oid);
    let st = world_store_ptr();
    if it == 0 || st == 0 {
        return StoreSellQuote::default();
    }
    let item = CNWCItem::new(it);
    let store = CNWCStore::new(st);
    let base_cost = unsafe { item.cost() };
    let base_item = unsafe { item.base_item() };
    let stolen = unsafe { item.stolen() } != 0;
    let mark_down = unsafe { store.mark_down() };
    let bm_mark_down = unsafe { store.black_market_mark_down() };
    let black_market = unsafe { store.black_market() } != 0;
    let max_buy_price = unsafe { store.max_buy_price() };
    let store_gold = unsafe { store.store_gold() };
    let restricted = fns::store_is_restricted_buy_item()
        .map(|f| unsafe { f(st, base_item) } != 0)
        .unwrap_or(false);
    let price = calc_sell_price(base_cost, stolen, mark_down, bm_mark_down, max_buy_price);
    let status = calc_sell_status(price, stolen, black_market, restricted, store_gold);
    let equipped = u8::from(is_item_equipped(oid));
    let (max_stack, _, _, _) = item_base_metrics(it);
    let stack_size = unsafe { item.stack_size() }.max(1);
    let (sell_max, cap_reason) = calc_sell_cap(
        stack_size,
        base_cost,
        stolen,
        mark_down,
        bm_mark_down,
        max_buy_price,
        store_gold,
    );
    StoreSellQuote {
        ok: 1,
        status: if status == SELL_STATUS_OK { SELL_STATUS_OK } else { status },
        equipped,
        cap_reason,
        price,
        base_cost,
        store_gold,
        max_buy_price,
        stack_size,
        max_stack,
        sell_max,
        mark_down,
        bm_mark_down,
        stolen: u8::from(stolen),
        _pad: 0,
    }
}

// ---- multi-buy & bulk-sell pacing ----

/// Start buying `qty` copies of store item `oid` (paced by server confirmations).
/// Refuses non-stackable items (`CNWBaseItem.stacking <= 1`) when `qty > 1`.
pub fn start_multi_buy(oid: u32, qty: i32, target_owner: u32) -> bool {
    if !is_store_open() || oid == INVALID_OID || qty <= 0 {
        return false;
    }
    let it = item_ptr(oid);
    if it == 0 {
        return false;
    }
    if qty > 1 && item_base_metrics(it).0 <= 1 {
        return false;
    }
    let owner = if target_owner == 0 {
        resolve_buy_target_owner()
    } else {
        target_owner
    };
    let mut s = state().lock();
    let _ = s.sell_queue.cancel();
    s.clear_sell_tracking();
    s.queue.start(oid, owner, qty)
}

/// Cancel any active multi-buy batch.
pub fn cancel_multi_buy() -> bool {
    state().lock().queue.cancel()
}

/// Snapshot current multi-buy progress without advancing the state machine.
pub fn multi_buy_progress() -> MultiBuyStatus {
    let s = state().lock();
    let q = s.queue;
    MultiBuyStatus {
        act: 0,
        stop_reason: q.last_stop,
        active: u8::from(q.state != QUEUE_STATE_IDLE),
        _pad: 0,
        fail_feedback: q.fail_feedback,
        _pad2: 0,
        oid: q.oid,
        bought: q.bought,
        total: q.total,
    }
}

/// Start selling `qty` units (`1..=stack_size`) from player inventory stack `oid`.
/// For partial stacks (`qty < stack_size`), `hint_page` (`0..BAG_PAGES`, or `-1` when unknown)
/// hints which backpack page is expected to receive the newly split-off stack so `oid` stays in
/// its original inventory slot and the split child is streamed on the first tick.
pub fn start_bulk_sell(oid: u32, qty: i32, hint_page: i32) -> bool {
    if !is_store_open() || oid == INVALID_OID || qty <= 0 {
        return false;
    }
    if K_GUARD_EQUIPPED.bool_or(true) && is_item_equipped(oid) {
        return false;
    }
    let it = item_ptr(oid);
    if it == 0 {
        return false;
    }
    let item = CNWCItem::new(it);
    let orig_stack = unsafe { item.stack_size() }.max(1);
    if qty > orig_stack {
        return false;
    }
    let partial = qty < orig_stack;
    let orig_base_item = unsafe { item.base_item() };
    let orig_possessor = unsafe { item.possessor() };
    let orig_in_container = unsafe { item.in_container() } != 0;
    let orig_stolen = unsafe { item.stolen() } != 0;
    let orig_identified = unsafe { item.identified() } != 0;
    let ry = unsafe { item.repo_y() } as i32;
    let orig_page = if orig_in_container {
        ry / LOOT_ROWS
    } else {
        (ry / BAG_ROWS).clamp(0, BAG_PAGES - 1)
    };
    let probe_page = if (0..BAG_PAGES).contains(&hint_page) {
        hint_page
    } else {
        0
    };
    let mut pre_split = Vec::new();
    if partial {
        crate::services::hud::inventory::snapshot_known_item_oids(&mut pre_split);
    }

    let mut s = state().lock();
    let _ = s.queue.cancel();
    s.clear_sell_tracking();
    let started = s.sell_queue.start(oid, orig_stack, qty);
    if started && partial {
        s.sell_pre_split_oids = pre_split;
        s.sell_orig_base_item = orig_base_item;
        s.sell_orig_possessor = orig_possessor;
        s.sell_orig_in_container = orig_in_container;
        s.sell_orig_stolen = orig_stolen;
        s.sell_orig_identified = orig_identified;
        s.sell_orig_page = orig_page;
        s.sell_probe_page = probe_page;
    }
    started
}

/// Cancel any active bulk-sell batch, restoring the original backpack page if probing switched away.
pub fn cancel_bulk_sell() -> bool {
    let (was_active, restore_page) = {
        let mut s = state().lock();
        let restore = if !s.sell_orig_in_container
            && s.sell_probe_count > 0
            && s.sell_probe_page != s.sell_orig_page
        {
            Some(s.sell_orig_page)
        } else {
            None
        };
        let was = s.sell_queue.cancel();
        s.clear_sell_tracking();
        (was, restore)
    };
    if let Some(p) = restore_page {
        crate::services::hud::inventory::select_bag_page_for_trade(p);
    }
    was_active
}

/// Zero-alloc hook notification from `inventory::on_add_item` / `on_multi_invbox_add_item`
/// to latch the newly created split child stack as soon as the server streams it.
#[inline]
pub fn observe_inv_item_added(oid: u32) {
    if oid == INVALID_OID {
        return;
    }
    let Some(lock) = STATE.get() else {
        return;
    };
    let criteria = {
        let s = lock.lock();
        if s.sell_queue.state != QUEUE_STATE_RUNNING
            || s.sell_queue.need_split == 0
            || s.sell_queue.split_sent == 0
            || s.sell_candidate_oid != INVALID_OID
            || oid == s.sell_queue.oid
            || s.sell_pre_split_oids.binary_search(&oid).is_ok()
        {
            return;
        }
        (
            s.sell_queue.oid,
            s.sell_queue.sell_qty,
            s.sell_orig_base_item,
            s.sell_orig_possessor,
            s.sell_orig_in_container,
            s.sell_orig_stolen,
            s.sell_orig_identified,
        )
    };
    let (orig_oid, want_stack, base_item, possessor, in_container, stolen, identified) = criteria;
    let it = item_ptr(oid);
    if it == 0 {
        return;
    }
    let item = CNWCItem::new(it);
    if unsafe { item.ghost() } != 0
        || unsafe { item.stack_size() } != want_stack
        || unsafe { item.base_item() } != base_item
        || unsafe { item.possessor() } != possessor
        || (unsafe { item.in_container() } != 0) != in_container
        || (unsafe { item.stolen() } != 0) != stolen
        || (unsafe { item.identified() } != 0) != identified
    {
        return;
    }
    let mut s = lock.lock();
    if s.sell_queue.state == QUEUE_STATE_RUNNING
        && s.sell_queue.oid == orig_oid
        && s.sell_queue.need_split != 0
        && s.sell_queue.split_sent != 0
        && s.sell_candidate_oid == INVALID_OID
    {
        s.sell_candidate_oid = oid;
    }
}

/// Snapshot current bulk-sell progress without advancing the state machine.
pub fn bulk_sell_progress() -> BulkSellStatus {
    let s = state().lock();
    let q = s.sell_queue;
    BulkSellStatus {
        act: 0,
        stop_reason: q.last_stop,
        active: u8::from(q.state != QUEUE_STATE_IDLE),
        _pad: 0,
        fail_feedback: q.fail_feedback,
        _pad2: 0,
        oid: q.oid,
        sell_qty: q.sell_qty,
        orig_stack: q.orig_stack,
    }
}

/// Observe an inbound packet from `server_link::on_inbound`. Strictly zero-alloc.
#[inline]
pub fn observe_inbound_packet(bytes: &[u8]) {
    let (kind, feedback_id) = classify_inbound_store_packet(bytes);
    if kind == 0 {
        return;
    }
    let mut s = state().lock();
    if s.queue.state != QUEUE_STATE_IDLE {
        s.queue.on_inbound(kind, feedback_id);
    }
    if s.sell_queue.state != QUEUE_STATE_IDLE {
        s.sell_queue.on_inbound(kind, feedback_id);
    }
}

/// Advance the multi-buy queue once per main-loop frame (`FramePhase.Start`).
/// Sends at most one `SendPlayerToServerStore_RequestBuy` when the previous purchase settled.
pub fn tick_multi_buy(now_ms: i64) -> MultiBuyStatus {
    let (oid, target_owner, active) = {
        let s = state().lock();
        (s.queue.oid, s.queue.target_owner, s.queue.state != QUEUE_STATE_IDLE)
    };
    if !active {
        return MultiBuyStatus::default();
    }
    let open = is_store_open();
    let pid = player_id();
    let it = item_ptr(oid);
    let (in_store, ghost) = if it != 0 {
        let item = CNWCItem::new(it);
        let poss = unsafe { item.possessor() };
        let moved_to_buyer =
            poss == pid || (target_owner != INVALID_OID && poss == target_owner);
        (!moved_to_buyer, unsafe { item.ghost() } != 0)
    } else {
        (false, false)
    };

    let pace = trade_pace_ms();
    let (act, stop_reason, fail_feedback, bought, total, still_active) = {
        let mut s = state().lock();
        let act = s.queue.step(now_ms, pace, open, in_store, ghost);
        (
            act,
            s.queue.last_stop,
            s.queue.fail_feedback,
            s.queue.bought,
            s.queue.total,
            s.queue.state != QUEUE_STATE_IDLE,
        )
    };

    if act == cx_core::services::store::QUEUE_STEP_STOPPED {
        crate::runtime::log::global_info(&format!(
            "[store] multi-buy stopped oid=0x{oid:x} bought={bought}/{total} reason={stop_reason} fb=0x{fail_feedback:x} in_store={in_store} ghost={ghost}"
        ));
    }
    if act == QUEUE_STEP_SEND {
        if !send_buy_now(oid, target_owner) {
            state().lock().queue.cancel();
            return MultiBuyStatus {
                act: cx_core::services::store::QUEUE_STEP_STOPPED,
                stop_reason: STOP_STORE_CLOSED,
                active: 0,
                _pad: 0,
                fail_feedback: 0,
                _pad2: 0,
                oid,
                bought,
                total,
            };
        }
    }

    MultiBuyStatus {
        act,
        stop_reason,
        active: u8::from(still_active),
        _pad: 0,
        fail_feedback,
        _pad2: 0,
        oid,
        bought,
        total,
    }
}

/// Advance the bulk-sell queue once per main-loop frame (`FramePhase.Start`).
///
/// For partial sells, splits `sell_qty` off `oid` so `oid` shrinks in-place at its original
/// inventory slot, discovers the newly created stack `split_oid`, waits for `trade_pace_ms()`
/// on multiplayer servers, sells `split_oid`, and restores `orig_page` if probing switched pages.
pub fn tick_bulk_sell(now_ms: i64) -> BulkSellStatus {
    let snap = {
        let s = state().lock();
        if s.sell_queue.state == QUEUE_STATE_IDLE {
            return BulkSellStatus::default();
        }
        let need_fallback = s.sell_queue.need_split != 0
            && s.sell_queue.split_sent != 0
            && s.sell_candidate_oid == INVALID_OID;
        (
            s.sell_queue.oid,
            s.sell_queue.need_split != 0,
            s.sell_queue.split_sent != 0,
            s.sell_queue.sell_qty,
            s.sell_candidate_oid,
            s.sell_orig_base_item,
            s.sell_orig_possessor,
            s.sell_orig_in_container,
            s.sell_orig_stolen,
            s.sell_orig_identified,
            if need_fallback {
                Some(s.sell_pre_split_oids.clone())
            } else {
                None
            },
        )
    };
    let (
        oid,
        need_split,
        split_sent,
        want_stack,
        candidate_oid,
        orig_base_item,
        orig_possessor,
        orig_in_container,
        orig_stolen,
        orig_identified,
        fallback_pre,
    ) = snap;

    let open = is_store_open();
    let pace = trade_pace_ms();
    let it = item_ptr(oid);
    let (orig_present, orig_stack_now, orig_ghost) = if it != 0 {
        let item = CNWCItem::new(it);
        (true, unsafe { item.stack_size() }.max(1), unsafe { item.ghost() } != 0)
    } else {
        (false, 0, false)
    };

    let mut split_oid = INVALID_OID;
    let mut split_stack = 0i32;
    let mut split_ghost = false;
    let mut newly_discovered = INVALID_OID;
    if need_split && split_sent {
        let cand = if candidate_oid != INVALID_OID {
            candidate_oid
        } else if let Some(ref pre) = fallback_pre {
            let found = crate::services::hud::inventory::find_split_child(
                oid,
                orig_base_item,
                orig_possessor,
                orig_in_container,
                orig_stolen,
                orig_identified,
                want_stack,
                pre,
            );
            newly_discovered = found;
            found
        } else {
            INVALID_OID
        };
        if cand != INVALID_OID {
            let sit = item_ptr(cand);
            if sit != 0 {
                let sitem = CNWCItem::new(sit);
                split_oid = cand;
                split_stack = unsafe { sitem.stack_size() }.max(1);
                split_ghost = unsafe { sitem.ghost() } != 0;
            }
        }
    }

    let mut send_probe_page: Option<i32> = None;
    let mut restore_page: Option<i32> = None;
    let (act, stop_reason, fail_feedback, sell_qty, orig_stack, split_count, sell_oid, still_active) = {
        let mut s = state().lock();
        if newly_discovered != INVALID_OID && s.sell_candidate_oid == INVALID_OID {
            s.sell_candidate_oid = newly_discovered;
        }
        let split_count = s.sell_queue.split_count();
        let act = s.sell_queue.step(
            now_ms,
            pace,
            open,
            orig_present,
            orig_stack_now,
            orig_ghost,
            split_oid,
            split_stack,
            split_ghost,
        );
        if act == SELL_STEP_SEND_SPLIT {
            if !s.sell_orig_in_container {
                s.sell_probe_count = 1;
                s.sell_probe_at_ms = now_ms;
                send_probe_page = Some(s.sell_probe_page);
            }
        } else if act == SELL_STEP_NONE
            && s.sell_queue.state == QUEUE_STATE_RUNNING
            && s.sell_queue.need_split != 0
            && s.sell_queue.split_sent != 0
            && split_oid == INVALID_OID
            && !s.sell_orig_in_container
            && s.sell_probe_count < BAG_PAGES
            && (now_ms as i128) - (s.sell_probe_at_ms as i128) >= MULTI_BUY_MP_PACE_MS as i128
        {
            s.sell_probe_page = (s.sell_probe_page + 1) % BAG_PAGES;
            s.sell_probe_count += 1;
            s.sell_probe_at_ms = now_ms;
            send_probe_page = Some(s.sell_probe_page);
        } else if act == SELL_STEP_DONE || act == SELL_STEP_STOPPED {
            if !s.sell_orig_in_container
                && s.sell_probe_count > 0
                && s.sell_probe_page != s.sell_orig_page
            {
                restore_page = Some(s.sell_orig_page);
            }
            s.clear_sell_tracking();
        }
        (
            act,
            s.sell_queue.last_stop,
            s.sell_queue.fail_feedback,
            s.sell_queue.sell_qty,
            s.sell_queue.orig_stack,
            split_count,
            s.sell_queue.sell_oid,
            s.sell_queue.state != QUEUE_STATE_IDLE,
        )
    };

    if act == SELL_STEP_SEND_SPLIT {
        crate::runtime::log::global_info(&format!(
            "[store] bulk-sell split oid=0x{oid:x} stack={orig_stack_now} orig={orig_stack} sell={sell_qty} split_count={split_count} probe_page={send_probe_page:?}"
        ));
        if !send_split_now(oid, split_count) {
            {
                let mut s = state().lock();
                let _ = s.sell_queue.cancel();
                s.clear_sell_tracking();
            }
            return BulkSellStatus {
                act: SELL_STEP_STOPPED,
                stop_reason: STOP_STORE_CLOSED,
                active: 0,
                _pad: 0,
                fail_feedback: 0,
                _pad2: 0,
                oid,
                sell_qty,
                orig_stack,
            };
        }
        // Send SplitItem FIRST, then stream the expected landing page so server FIFO execution
        // creates the split child before WriteRepositoryUpdate runs.
        if let Some(p) = send_probe_page {
            crate::services::hud::inventory::select_bag_page_for_trade(p);
        }
    } else if let Some(p) = send_probe_page {
        crate::runtime::log::global_info(&format!(
            "[store] bulk-sell probing bag page {p} for split child of oid=0x{oid:x}"
        ));
        crate::services::hud::inventory::select_bag_page_for_trade(p);
    } else if act == SELL_STEP_SEND_SELL {
        crate::runtime::log::global_info(&format!(
            "[store] bulk-sell request orig=0x{oid:x} sell_oid=0x{sell_oid:x} sell={sell_qty} pace={pace}"
        ));
        if !send_sell_now(sell_oid) {
            let cancel_restore = {
                let mut s = state().lock();
                let r = if !s.sell_orig_in_container
                    && s.sell_probe_count > 0
                    && s.sell_probe_page != s.sell_orig_page
                {
                    Some(s.sell_orig_page)
                } else {
                    None
                };
                let _ = s.sell_queue.cancel();
                s.clear_sell_tracking();
                r
            };
            if let Some(p) = cancel_restore {
                crate::services::hud::inventory::select_bag_page_for_trade(p);
            }
            return BulkSellStatus {
                act: SELL_STEP_STOPPED,
                stop_reason: STOP_STORE_CLOSED,
                active: 0,
                _pad: 0,
                fail_feedback: 0,
                _pad2: 0,
                oid,
                sell_qty,
                orig_stack,
            };
        }
    } else if act == SELL_STEP_STOPPED {
        crate::runtime::log::global_info(&format!(
            "[store] bulk-sell stopped oid=0x{oid:x} stack={orig_stack_now} orig={orig_stack} sell={sell_qty} split_oid=0x{split_oid:x} reason={stop_reason} fb=0x{fail_feedback:x} present={orig_present} ghost={orig_ghost}"
        ));
    }

    if let Some(p) = restore_page {
        crate::runtime::log::global_info(&format!(
            "[store] bulk-sell restoring bag page {p} for orig=0x{oid:x}"
        ));
        crate::services::hud::inventory::select_bag_page_for_trade(p);
    }

    BulkSellStatus {
        act,
        stop_reason,
        active: u8::from(still_active),
        _pad: 0,
        fail_feedback,
        _pad2: 0,
        oid,
        sell_qty,
        orig_stack,
    }
}

// ---- hooks ----

unsafe extern "C" fn on_store_box_single_click(box_ptr: isize, item_ptr_raw: isize) -> i32 {
    if item_ptr_raw != 0 && K_ENABLED.bool_or(true) {
        let item = CNWCItem::new(item_ptr_raw);
        if unsafe { item.ghost() } == 0 {
            let m = mods();
            let shift = (m & SDL_KMOD_SHIFT) != 0;
            let ctrl = (m & SDL_KMOD_CTRL) != 0;
            let alt = (m & SDL_KMOD_ALT) != 0;
            let fast_buy_mode = state().lock().fast_buy_mode;
            let multibuy = K_MULTIBUY.bool_or(false);
            let act = classify_store_click(true, fast_buy_mode, multibuy, shift, ctrl, alt, false);
            if act == STORE_ACT_BUY_MULTI {
                let oid = unsafe { item.as_object().id() };
                let target_owner = resolve_buy_target_owner();
                if let Some(cb) = unsafe { read_trampoline::<OpenBuyPromptCb>(&CB_OPEN_BUY_PROMPT) } {
                    unsafe { cb(oid, target_owner) };
                    return 1;
                }
            } else if act == STORE_ACT_BUY_ONE {
                let oid = unsafe { item.as_object().id() };
                let target_owner = resolve_buy_target_owner();
                if send_buy_now(oid, target_owner) {
                    return 1;
                }
            }
        }
    }
    if let Some(orig) = unsafe { read_trampoline::<StoreBoxSingleClickFn>(&ORIG_STORE_CLICK) } {
        unsafe { orig(box_ptr, item_ptr_raw) }
    } else {
        0
    }
}

unsafe extern "C" fn on_multi_invbox_lmouse_up(box_ptr: isize) {
    let mut sell_oid = INVALID_OID;
    let mut sell_multi_oid = INVALID_OID;
    let mut refuse_equipped = false;

    if box_ptr != 0 && K_ENABLED.bool_or(true) && is_store_open() {
        let was_dragging = unsafe { CGuiDragSource::new(box_ptr).dragging() };
        if was_dragging == 0 {
            let tag = unsafe { CGuiObject::new(box_ptr).get_gui_obj_type() };
            let is_player_box = if tag == TAG_INV_REPO {
                true
            } else if tag == TAG_CONTAINER {
                let app = app_ptr();
                let inv_panel = if app != 0 {
                    fns::get_inventory_panel()
                        .map(|f| unsafe { f(app) })
                        .unwrap_or(0)
                } else {
                    0
                };
                if inv_panel != 0 {
                    let p = CPanelInventory::new(inv_panel);
                    unsafe { p.container_is_item() != 0 && p.container_grid().ptr == box_ptr }
                } else {
                    false
                }
            } else {
                false
            };

            if is_player_box {
                let dragged_oid = unsafe { CGuiInvbox::new(box_ptr).dragged_id() };
                let it = item_ptr(dragged_oid);
                if it != 0 && unsafe { CNWCItem::new(it).ghost() } == 0 {
                    let m = mods();
                    let shift = (m & SDL_KMOD_SHIFT) != 0;
                    let ctrl = (m & SDL_KMOD_CTRL) != 0;
                    let alt = (m & SDL_KMOD_ALT) != 0;
                    let quick_sell_mode = state().lock().quick_sell_mode;
                    let multi_sell = K_MULTISELL.bool_or(true);
                    let guard_equipped = K_GUARD_EQUIPPED.bool_or(true);
                    let is_eq = is_item_equipped(dragged_oid);
                    let is_cont = is_item_container(it);
                    let act = classify_inv_trade_click(
                        true,
                        true,
                        quick_sell_mode,
                        multi_sell,
                        guard_equipped,
                        is_eq,
                        is_cont,
                        false,
                        shift,
                        ctrl,
                        alt,
                    );
                    if act == STORE_ACT_SELL {
                        sell_oid = dragged_oid;
                    } else if act == STORE_ACT_SELL_MULTI {
                        sell_multi_oid = dragged_oid;
                    } else if act == STORE_ACT_REFUSE_EQUIPPED {
                        refuse_equipped = true;
                    }
                }
            }
        }
    }

    if let Some(orig) = unsafe { read_trampoline::<MultiInvboxLMouseUpFn>(&ORIG_MULTI_LMOUSE_UP) } {
        unsafe { orig(box_ptr) };
    }

    if sell_oid != INVALID_OID {
        let _ = send_sell_now(sell_oid);
        if let Some(cancel) = fns::drag_source_cancel_drag() {
            unsafe { cancel(box_ptr) };
        }
    } else if sell_multi_oid != INVALID_OID {
        if let Some(cancel) = fns::drag_source_cancel_drag() {
            unsafe { cancel(box_ptr) };
        }
        if let Some(cb) = unsafe { read_trampoline::<OpenSellPromptCb>(&CB_OPEN_SELL_PROMPT) } {
            unsafe { cb(sell_multi_oid) };
        }
    } else if refuse_equipped {
        if let Some(cancel) = fns::drag_source_cancel_drag() {
            unsafe { cancel(box_ptr) };
        }
        gui_sound(b"gui_cannotequip");
        emit_notice("Unequip this item before quick-selling.");
    }
}

unsafe extern "C" fn on_item_activate_radial(item_ptr_raw: isize, flags: i32) {
    let passthrough = state().lock().radial_passthrough_depth > 0;
    if !passthrough && item_ptr_raw != 0 && K_ENABLED.bool_or(true) && is_store_open() {
        let item = CNWCItem::new(item_ptr_raw);
        let oid = unsafe { item.as_object().id() };
        let ghost = unsafe { item.ghost() };
        let m = mods();
        let shift = (m & SDL_KMOD_SHIFT) != 0;
        let ctrl = (m & SDL_KMOD_CTRL) != 0;
        let alt = (m & SDL_KMOD_ALT) != 0;

        if (flags & RADIAL_FLAG_STORE) != 0 {
            let (fast_buy_mode, multibuy) = (state().lock().fast_buy_mode, K_MULTIBUY.bool_or(false));
            let act = classify_store_click(true, fast_buy_mode, multibuy, shift, ctrl, alt, true);
            if act == STORE_ACT_BUY_ONE && ghost == 0 && send_buy_now(oid, resolve_buy_target_owner()) {
                return;
            }
        } else if (flags & RADIAL_FLAG_QUICKBAR) == 0
            && ((flags & RADIAL_FLAG_POSSESSED) != 0 || (flags & RADIAL_FLAG_EQUIPPED) != 0)
        {
            let pid = player_id();
            let poss = unsafe { item.possessor() };
            let is_eq = (flags & RADIAL_FLAG_EQUIPPED) != 0 || is_item_equipped(oid);
            let belongs_to_player = is_eq || poss == pid;
            if belongs_to_player {
                let quick_sell_mode = state().lock().quick_sell_mode;
                let multi_sell = K_MULTISELL.bool_or(true);
                let guard_equipped = K_GUARD_EQUIPPED.bool_or(true);
                let is_cont = is_item_container(item_ptr_raw);
                let act = classify_inv_trade_click(
                    true,
                    true,
                    quick_sell_mode,
                    multi_sell,
                    guard_equipped,
                    is_eq,
                    is_cont,
                    true,
                    shift,
                    ctrl,
                    alt,
                );
                if act == STORE_ACT_REFUSE_EQUIPPED {
                    gui_sound(b"gui_cannotequip");
                    emit_notice("Unequip this item before quick-selling.");
                    return;
                }
                if act == STORE_ACT_SELL && ghost == 0 && send_sell_now(oid) {
                    return;
                }
                if act == STORE_ACT_SELL_MULTI && ghost == 0 {
                    if let Some(cb) =
                        unsafe { read_trampoline::<OpenSellPromptCb>(&CB_OPEN_SELL_PROMPT) }
                    {
                        unsafe { cb(oid) };
                        return;
                    }
                }
            }
        }
    }

    if let Some(orig) = unsafe { read_trampoline::<ItemActivateRadialMenuFn>(&ORIG_ITEM_RADIAL) } {
        unsafe { orig(item_ptr_raw, flags) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn passthrough_guard_nests_and_restores() {
        assert_eq!(state().lock().radial_passthrough_depth, 0);
        {
            let _g1 = RadialPassthroughGuard::enter();
            assert_eq!(state().lock().radial_passthrough_depth, 1);
            {
                let _g2 = RadialPassthroughGuard::enter();
                assert_eq!(state().lock().radial_passthrough_depth, 2);
            }
            assert_eq!(state().lock().radial_passthrough_depth, 1);
        }
        assert_eq!(state().lock().radial_passthrough_depth, 0);
    }

    #[test]
    fn inbound_observation_drives_buy_and_sell_queues() {
        // Test single-player type-tagged feedback (3, 1, 5, 0x67, 0x00) on MultiBuyQueue
        {
            let mut s = state().lock();
            assert!(s.queue.start(0x1111, INVALID_OID, 2));
            s.queue.waiting_confirm = 1;
        }
        observe_inbound_packet(&[b'P', 0x12, 0x0b, 12, 0, 0, 0, 3, 1, 5, 0x67, 0x00, 0x60]);
        observe_inbound_packet(&[b'P', 0x07, 0x03, 15, 0, 0, 0]);

        let prog = multi_buy_progress();
        assert_eq!(prog.active, 1);
        assert_eq!(prog.bought, 1);
        assert_eq!(prog.total, 2);
        assert!(cancel_multi_buy());
        assert_eq!(multi_buy_progress().active, 0);

        // Test BulkSellQueue receiving single-player 0x67 + ConfirmTransaction
        {
            let mut s = state().lock();
            assert!(s.sell_queue.start(0x2222, 10, 10));
            s.sell_queue.waiting_confirm = 1;
        }
        observe_inbound_packet(&[b'P', 0x12, 0x0b, 12, 0, 0, 0, 3, 1, 5, 0x67, 0x00, 0x60]);
        observe_inbound_packet(&[b'P', 0x07, 0x03, 15, 0, 0, 0]);
        let sprog = bulk_sell_progress();
        assert_eq!(sprog.active, 1);
        assert_eq!(sprog.sell_qty, 10);
        assert!(cancel_bulk_sell());
        assert_eq!(bulk_sell_progress().active, 0);
    }
}
