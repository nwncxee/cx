//! Pure-Rust inventory engine service (`managed/Services/Inventory/InventoryNative.cs`).
//!
//! Owns all 9 inventory hooks (`InvSetInventoryVisible`, `InvToggleDisplay`,
//! `InvHandleInvButton`, `InvCloseForLevelup`, `SendPossessFamiliar`, chained `InvboxAddItem`,
//! optional chained `MultiInvboxAddItem`, `InvContainerPagenum`, chained `NwcCreatureEquip`),
//! the per-frame backpack / container snapshot readers, label synchronization, world picking,
//! barter/store drop helpers, and all stock server message senders.

use alloc::boxed::Box;
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::ffi::c_void;
use core::sync::atomic::{AtomicBool, AtomicI32, AtomicPtr, Ordering};

use cx_core::services::inventory::{
    ALL_ASSOCIATES_CAN_INTERACT, BAG_MAX_ITEMS, BAG_PAGES, BAG_ROWS, BARTER_BOX_TAG,
    CAST_SPELL_PROPERTY, EQUIPPED_ITEMS_COUNT, HEAD_SLOT_INDEX, HIT_MASK, INBOUND_INV_EXTERNAL_CHANGE,
    INBOUND_INV_SELECT_PANEL, INVALID_OID, InvItemData, LOOT_COLS, LOOT_MAX_ITEMS, LOOT_MAX_PAGES,
    LOOT_ROWS, LabelKey, LabelState, MAX_LABEL_LINES, MAX_SEEN, NO_PROPERTY, PORTRAIT_TAG, QUICK_ITEM_PROP,
    QUICKBAR_BUTTON_COUNT, RADIAL_EQUIPPED, RADIAL_POSSESSED, SIZEOF_HIT_INFO, SLOT_COUNT,
    SLOT_MASKS, STORE_BOX_TAG, TYPE_CREATURE, TYPE_ITEM, VERB_BARTER, VERB_DROP, VERB_NONE,
    VERB_USE, WORLD_GROUND, WORLD_OBJECT, WorldHitData, classify_inbound_inv_packet, drop_cell,
    drop_verb_code, flip_row, gold_target_allowed, label_invalidate, label_observe, label_reset,
    label_synced, mix_item, pack_item_flags, portrait_verb_code, resolve_worn_ids, settle_worn_head,
};

use crate::engine::abi::{ResRef, ResRefArg, Vec3, VectorArg};
use crate::engine::builds;
use crate::engine::engine_gen::fns::{
    InvCloseForLevelupFn, InvContainerPagenumFn, InvHandleInvButtonFn, InvSetInventoryVisibleFn,
    InvToggleDisplayFn, InvboxAddItemFn, MultiInvboxAddItemFn, NwcCreatureEquipFn,
    SendPossessFamiliarFn,
};
use crate::engine::engine_gen::views::{
    CAurString, CClientExoApp, CCustomCreaturePortrait, CGuiDragSource, CGuiLabel, CGuiMan, CGuiMultiInvbox, CGuiObject,
    CGuiPanel, CHitInfo, CNWBaseItem, CNWCCreature, CNWCItem, CNWCObject, CNWRules,
    CPanelInventory, Gob,
};
use crate::engine::engine_gen::{LayoutId, SymId, fns};
use crate::runtime::knobs::KnobRef;
use crate::platform::native::{MAX_EXO_LEN, c_chars, decode_engine_bytes_to_utf8, destroy_exo_string, read_exo_bytes};
use crate::runtime::service::HostContext;
use crate::services::{live_exo_app, read_slot, read_trampoline, require_classes, require_syms, store_opt_fn};
use crate::engine::symbols::resolve_sym;
use crate::platform::sync::{LazyGlobal, SpinMutex};

/// Managed callback: `InventoryService.OnSetVisible(bool show, bool notify)`.
pub type SetVisibleCb = unsafe extern "C" fn(show: u8, notify: u8);
/// Managed callback: `InventoryService.Yield()`.
pub type YieldCb = unsafe extern "C" fn();
/// Managed callback: `Notice.Show(log, msg)`.
pub type NoticeCb = unsafe extern "C" fn(msg: *const u8, len: usize);

/// Callback bundle passed from C# during `attach`.
#[repr(C)]
#[derive(Copy, Clone, Default)]
pub struct InventoryCallbacks {
    pub on_set_visible: usize,
    pub on_yield: usize,
    pub on_notice: usize,
}

/// Result of `fill_backpack`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct FillBackpackResult {
    pub ok: u8,
    pub epoch_bumped: u8,
    pub _pad: [u8; 2],
    pub count: i32,
    pub gold: i32,
    pub weight_tenths: i32,
}

/// Result of `fill_loot`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct FillLootResult {
    pub open: u8,
    pub reset: u8,
    pub is_item: u8,
    pub epoch_bumped: u8,
    pub arrived_grace: u8,
    pub _pad: [u8; 3],
    pub oid: u32,
    pub pages: i32,
    pub engine_page: i32,
    pub arrived_page: i32,
    pub count: i32,
    pub title_len: u32,
}

/// Result of `store_drag` and `barter_drag`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct StoreDragData {
    pub oid: u32,
    pub w: i32,
    pub h: i32,
}

static K_ENABLED: KnobRef = KnobRef::new(b"inventory.enabled");

static APP_MANAGER_SYM: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static RULES_SYM: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static GUI_MAN_SYM: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static ACTIVE_STORE_PANEL_SYM: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static DRAG_MOVE_SYM: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

static ORIG_VISIBLE: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static ORIG_TOGGLE: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static ORIG_KEY: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static SLOT_LEVELUP: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static ORIG_POSSESS: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static SLOT_ADD: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static SLOT_MULTI_ADD: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static ORIG_PAGENUM: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static SLOT_EQUIP: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

static CB_SET_VISIBLE: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static CB_YIELD: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static CB_NOTICE: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

static READY: AtomicBool = AtomicBool::new(false);
static ARMED: AtomicBool = AtomicBool::new(false);
static KEY_DOWN: AtomicBool = AtomicBool::new(false);
static LEVELING_UP: AtomicBool = AtomicBool::new(false);
static EQUIP_SEQ: AtomicI32 = AtomicI32::new(0);
static BAG_SEQ: AtomicI32 = AtomicI32::new(0);

#[repr(C, align(8))]
struct AlignedHitBuf([u8; SIZEOF_HIT_INFO]);

struct InvState {
    seen: BTreeMap<u32, i32>,
    bartered: BTreeSet<u32>,
    bag_page_seq: [i32; BAG_PAGES as usize],
    drop_buf: Box<[u32; BAG_MAX_ITEMS]>,
    stat_sig: i64,
    bag_sig: u64,
    labels: LabelState,
    seen_full: bool,
    model_full: bool,
    // Container / loot tracking
    loot: BTreeSet<u32>,
    loot_drop: Box<[u32; LOOT_MAX_ITEMS]>,
    loot_sig: u64,
    loot_grid_odd: bool,
    loot_full: bool,
    pagenum_opening: bool,
    arrivals: i32,
    arrivals_seen: i32,
    arrival_oid: u32,
    arrival_page: i32,
    // Inbound server-driven panel switches and external inventory-mutating events
    server_panel_seq: i32,
    server_panel_page: i32,
    external_seq: i32,
    // Reusable stable CHitInfo scratch allocation
    hit_buf: Option<Box<AlignedHitBuf>>,
}

impl InvState {
    fn new() -> Self {
        Self {
            seen: BTreeMap::new(),
            bartered: BTreeSet::new(),
            bag_page_seq: [0; BAG_PAGES as usize],
            drop_buf: Box::new([0; BAG_MAX_ITEMS]),
            stat_sig: i64::MIN,
            bag_sig: 0,
            labels: LabelState::new(),
            seen_full: false,
            model_full: false,
            loot: BTreeSet::new(),
            loot_drop: Box::new([0; LOOT_MAX_ITEMS]),
            loot_sig: 0,
            loot_grid_odd: false,
            loot_full: false,
            pagenum_opening: false,
            arrivals: 0,
            arrivals_seen: 0,
            arrival_oid: INVALID_OID,
            arrival_page: 0,
            server_panel_seq: 0,
            server_panel_page: -1,
            external_seq: 0,
            hit_buf: None,
        }
    }
}

static STATE: LazyGlobal<SpinMutex<InvState>> = LazyGlobal::new();

#[inline]
fn state() -> &'static SpinMutex<InvState> {
    STATE.get_or_init(|| SpinMutex::new(InvState::new()))
}

const REQUIRED_SYMS: &[SymId] = &[
    SymId::InvSetInventoryVisible,
    SymId::InvToggleDisplay,
    SymId::InvHandleInvButton,
    SymId::InvCloseForLevelup,
    SymId::SendPossessFamiliar,
    SymId::RulesetIntEntry,
    SymId::InvSetCharacterData,
    SymId::GetInventoryPanel,
    SymId::InvboxAddItem,
    SymId::InvGetEquipSlot,
    SymId::PlayGuiSound,
    SymId::InvboxHandleDoubleClick,
    SymId::GetGameObject,
    SymId::AppManager,
    SymId::Rules,
    SymId::GetBaseItem,
    SymId::SendInvEquip,
    SymId::SendInvUnequip,
    SymId::SendInvRepositoryMove,
    SymId::SendInvDrop,
    SymId::SendGuiInvStatus,
    SymId::SendGuiInvSelectPanel,
    SymId::SendInputUseObject,
    SymId::SendInputMergeItem,
    SymId::SendInputSplitItem,
    SymId::ItemGetName,
    SymId::ExoStringDtor,
    SymId::ItemActivateRadialMenu,
    SymId::GuiMan,
    SymId::GuiObjectHitCheck,
    SymId::GameCameraHitCheck,
    SymId::GetGameobjectHit,
    SymId::HitInfoReset,
    SymId::SendBarterStart,
    SymId::SendInputUseItem,
    SymId::SendGoldTransfer,
    SymId::QuickButtonSetItem,
    SymId::ItemPlayDropSound,
    SymId::InvSetContainerGuiVisible,
    SymId::InvContainerPageUp,
    SymId::InvContainerPageDown,
    SymId::InvContainerPagenum,
    SymId::NwcCreatureEquip,
];

const REQUIRED_CLASSES: &[&str] = &[
    "CPanelInventory",
    "CPanelInvEquip",
    "CGuiLabel",
    "CNWCItem",
    "CNWCCreature",
    "CNWCCreatureStats",
    "CNWBaseItem",
    "CNWRules",
    "CGameObject",
    "CNWCObject",
    "CGuiMan",
    "CHitInfo",
    "CPanelQuickBar",
    "CGuiInGame",
    "CGuiContainer",
    "CGuiPanel",
    "CGuiInvbox",
];

#[inline]
fn store_sym_ptr(slot: &AtomicPtr<c_void>, addr: isize) {
    let p = if addr > 0 {
        core::ptr::with_exposed_provenance_mut(addr as usize)
    } else {
        core::ptr::null_mut()
    };
    slot.store(p, Ordering::Release);
}

#[inline]
fn emit_notice(msg: &str) {
    if let Some(cb) = unsafe { read_trampoline::<NoticeCb>(&CB_NOTICE) } {
        unsafe { cb(msg.as_ptr(), msg.len()) };
    } else {
        crate::runtime::log::global_always(msg);
    }
}

/// Register callbacks, verify required symbols & layouts, and install all 9 inventory hooks.
pub fn attach(ctx: &mut HostContext<'_>, cbs: &InventoryCallbacks) -> bool {
    CB_SET_VISIBLE.store(
        core::ptr::with_exposed_provenance_mut(cbs.on_set_visible),
        Ordering::Release,
    );
    CB_YIELD.store(
        core::ptr::with_exposed_provenance_mut(cbs.on_yield),
        Ordering::Release,
    );
    CB_NOTICE.store(
        core::ptr::with_exposed_provenance_mut(cbs.on_notice),
        Ordering::Release,
    );

    if !require_syms(ctx, REQUIRED_SYMS, "InventoryService") {
        return false;
    }
    if !require_classes(ctx, REQUIRED_CLASSES, "InventoryService") {
        return false;
    }

    store_sym_ptr(&APP_MANAGER_SYM, ctx.symbols.resolve(ctx.builds, SymId::AppManager));
    store_sym_ptr(&RULES_SYM, ctx.symbols.resolve(ctx.builds, SymId::Rules));
    store_sym_ptr(&GUI_MAN_SYM, ctx.symbols.resolve(ctx.builds, SymId::GuiMan));
    store_sym_ptr(
        &ACTIVE_STORE_PANEL_SYM,
        ctx.symbols.resolve(ctx.builds, SymId::ActiveStorePanel),
    );
    store_sym_ptr(
        &DRAG_MOVE_SYM,
        ctx.symbols.resolve(ctx.builds, SymId::DragSourceMoveCaptured),
    );

    let vis = unsafe { ctx.hooks.install_inv_set_inventory_visible(on_set_inventory_visible) };
    store_opt_fn(&ORIG_VISIBLE, vis);
    let tog = unsafe { ctx.hooks.install_inv_toggle_display(on_toggle_display) };
    store_opt_fn(&ORIG_TOGGLE, tog);
    let key = unsafe { ctx.hooks.install_inv_handle_inv_button(on_inv_button) };
    store_opt_fn(&ORIG_KEY, key);
    let lvl_slot = unsafe { ctx.hooks.chain_inv_close_for_levelup(on_close_for_levelup, 50) };
    SLOT_LEVELUP.store(lvl_slot.cast::<c_void>(), Ordering::Release);
    let pos = unsafe { ctx.hooks.install_send_possess_familiar(on_possess_familiar) };
    store_opt_fn(&ORIG_POSSESS, pos);

    let add_slot = unsafe { ctx.hooks.chain_invbox_add_item(on_add_item, 50) };
    SLOT_ADD.store(add_slot.cast::<c_void>(), Ordering::Release);

    // Optional hook (barter multi-invbox): do not gate `_ready` on it.
    let multi_slot = unsafe { ctx.hooks.chain_multi_invbox_add_item(on_multi_invbox_add_item, 50) };
    SLOT_MULTI_ADD.store(multi_slot.cast::<c_void>(), Ordering::Release);

    let pagenum = unsafe { ctx.hooks.install_inv_container_pagenum(on_container_pagenum) };
    store_opt_fn(&ORIG_PAGENUM, pagenum);

    let equip_slot = unsafe { ctx.hooks.chain_nwc_creature_equip(on_equip_to_slot, 50) };
    SLOT_EQUIP.store(equip_slot.cast::<c_void>(), Ordering::Release);

    let ok = vis.is_some()
        && tog.is_some()
        && key.is_some()
        && !lvl_slot.is_null()
        && pos.is_some()
        && !add_slot.is_null()
        && pagenum.is_some()
        && !equip_slot.is_null();

    READY.store(ok, Ordering::Release);
    if !ok {
        ctx.log.info("InventoryService: a hook did not install");
    }
    ok
}

/// Mark the managed `InventoryService` fully armed (matches `InventoryService._ready`).
#[inline]
pub fn set_armed(armed: bool) {
    ARMED.store(armed, Ordering::Release);
}

#[inline]
pub fn is_ready() -> bool {
    READY.load(Ordering::Acquire)
}

/// Should a `SetInventoryVisible` / `ToggleDisplay` call be intercepted by the CX inventory window?
#[inline]
pub fn ours(panel: isize, _show: i32, oid: u32) -> bool {
    if !ARMED.load(Ordering::Acquire) || !is_my_panel(panel) {
        return false;
    }
    K_ENABLED.bool_or(false) && (oid == INVALID_OID || oid == player_id())
}

// ---- hooks ----

unsafe extern "C" fn on_equip_to_slot(creature: isize, slot: u32, item: isize) {
    EQUIP_SEQ.fetch_add(1, Ordering::AcqRel);
    if item != 0 {
        unsafe { CNWCItem::new(item).set_equip_slot(slot) };
    }
    if let Some(next) = unsafe { read_slot::<NwcCreatureEquipFn>(&SLOT_EQUIP) } {
        unsafe { next(creature, slot, item) };
    }
}

unsafe extern "C" fn on_set_inventory_visible(panel: isize, show: i32, notify: i32, oid: u32) {
    if ours(panel, show, oid) {
        if let Some(cb) = unsafe { read_trampoline::<SetVisibleCb>(&CB_SET_VISIBLE) } {
            unsafe { cb(u8::from(show != 0), u8::from(notify != 0)) };
        }
        return;
    }
    if show != 0 {
        crate::runtime::log::global_info(&format!("[inv] stock panel shown (0x{oid:x})"));
        if let Some(cb) = unsafe { read_trampoline::<YieldCb>(&CB_YIELD) } {
            unsafe { cb() };
        }
    }
    if let Some(orig) = unsafe { read_trampoline::<InvSetInventoryVisibleFn>(&ORIG_VISIBLE) } {
        unsafe { orig(panel, show, notify, oid) };
    }
}

unsafe extern "C" fn on_inv_button(gui: isize) {
    KEY_DOWN.store(true, Ordering::Release);
    if let Some(orig) = unsafe { read_trampoline::<InvHandleInvButtonFn>(&ORIG_KEY) } {
        unsafe { orig(gui) };
    }
    KEY_DOWN.store(false, Ordering::Release);
}

unsafe extern "C" fn on_toggle_display(panel: isize) {
    let shown = panel != 0 && unsafe { CGuiPanel::new(panel).state() } == 1;
    if ours(panel, 1, INVALID_OID) && !shown && !familiar_refused() {
        if LEVELING_UP.load(Ordering::Acquire) {
            return;
        }
        let key_down = KEY_DOWN.load(Ordering::Acquire);
        crate::runtime::log::global_info(if key_down {
            "[inv] key toggles the CX window"
        } else {
            "[inv] stock show call reaches the CX window"
        });
        if let Some(cb) = unsafe { read_trampoline::<SetVisibleCb>(&CB_SET_VISIBLE) } {
            unsafe { cb(1, u8::from(key_down)) };
        }
        return;
    }
    if let Some(orig) = unsafe { read_trampoline::<InvToggleDisplayFn>(&ORIG_TOGGLE) } {
        unsafe { orig(panel) };
    }
}

unsafe extern "C" fn on_close_for_levelup(gui: isize) {
    close_for("[inv] level-up begins");
    LEVELING_UP.store(true, Ordering::Release);
    if let Some(next) = unsafe { read_slot::<InvCloseForLevelupFn>(&SLOT_LEVELUP) } {
        unsafe { next(gui) };
    }
    LEVELING_UP.store(false, Ordering::Release);
}

unsafe extern "C" fn on_possess_familiar(msg: isize) {
    close_for("[inv] possessing a familiar");
    if let Some(orig) = unsafe { read_trampoline::<SendPossessFamiliarFn>(&ORIG_POSSESS) } {
        unsafe { orig(msg) };
    }
}

fn close_for(why: &str) {
    crate::runtime::log::global_info(why);
    if let Some(cb) = unsafe { read_trampoline::<SetVisibleCb>(&CB_SET_VISIBLE) } {
        unsafe { cb(0, 1) };
    }
}

unsafe extern "C" fn on_multi_invbox_add_item(
    box_ptr: isize,
    oid: u32,
    x: i32,
    y: i32,
    ghost: i32,
) {
    let mut notify_store = false;
    if oid != INVALID_OID && box_ptr != 0 {
        if unsafe { CGuiObject::new(box_ptr).get_gui_obj_type() } == BARTER_BOX_TAG {
            track_barter_add(oid);
        } else {
            let panel = my_panel();
            if panel != 0 {
                let p = CPanelInventory::new(panel);
                notify_store =
                    box_ptr == p.backpack_grid().ptr || box_ptr == p.container_grid().ptr;
            }
        }
    }
    if let Some(next) = unsafe { read_slot::<MultiInvboxAddItemFn>(&SLOT_MULTI_ADD) } {
        unsafe { next(box_ptr, oid, x, y, ghost) };
    }
    if notify_store {
        super::store::observe_inv_item_added(oid);
    }
}

unsafe extern "C" fn on_add_item(box_ptr: isize, oid: u32, x: i32, y: i32, ghost: i32) {
    let mut notify_store = false;
    if oid != INVALID_OID {
        let stack = stack_of(oid);
        crate::runtime::log::global_info(&format!(
            "[inv] add oid=0x{oid:x} x={x} y={y} ghost={ghost} stack={stack}"
        ));
        let panel = my_panel();
        let bag = panel != 0 && box_ptr == CPanelInventory::new(panel).backpack_grid().ptr;
        let cont = panel != 0 && box_ptr == CPanelInventory::new(panel).container_grid().ptr;
        if !bag
            && box_ptr != 0
            && unsafe { CGuiObject::new(box_ptr).get_gui_obj_type() } == BARTER_BOX_TAG
        {
            track_barter_add(oid);
            if let Some(next) = unsafe { read_slot::<InvboxAddItemFn>(&SLOT_ADD) } {
                unsafe { next(box_ptr, oid, x, y, ghost) };
            }
            return;
        }
        notify_store = bag || cont;
        let mut notify_full = false;
        {
            let mut st = state().lock();
            let seq = if bag {
                st.bartered.remove(&oid);
                let page = y.div_euclid(BAG_ROWS);
                let next_seq = if y >= 0 && (page as usize) < (BAG_PAGES as usize) {
                    let s = BAG_SEQ.fetch_add(1, Ordering::AcqRel) + 1;
                    st.bag_page_seq[page as usize] = s;
                    s
                } else {
                    BAG_SEQ.load(Ordering::Acquire)
                };
                next_seq
            } else {
                0
            };
            if st.seen.len() < MAX_SEEN || st.seen.contains_key(&oid) {
                if bag {
                    st.seen.insert(oid, seq);
                } else {
                    st.seen.entry(oid).or_insert(0);
                }
            } else if !st.seen_full {
                st.seen_full = true;
                notify_full = true;
            }
        }
        if notify_full {
            emit_notice(&format!(
                "inventory: more than {MAX_SEEN} item ids seen this session -- new items may not show in the CX window"
            ));
        }
    }
    if let Some(next) = unsafe { read_slot::<InvboxAddItemFn>(&SLOT_ADD) } {
        unsafe { next(box_ptr, oid, x, y, ghost) };
    }
    if notify_store {
        super::store::observe_inv_item_added(oid);
    }
}

unsafe extern "C" fn on_container_pagenum(panel: isize, show: i32, count: u8) {
    if let Some(orig) = unsafe { read_trampoline::<InvContainerPagenumFn>(&ORIG_PAGENUM) } {
        unsafe { orig(panel, show, count) };
    }
    if !is_my_panel(panel) {
        return;
    }
    let arrived = {
        let mut st = state().lock();
        if show == 0 {
            st.pagenum_opening = true;
            None
        } else if st.pagenum_opening {
            st.pagenum_opening = false;
            None
        } else {
            let p = CPanelInventory::new(panel);
            let oid = unsafe { p.container_oid() };
            let page = unsafe { p.container_grid().page() };
            st.arrivals = st.arrivals.wrapping_add(1);
            st.arrival_oid = oid;
            st.arrival_page = page;
            Some((oid, page))
        }
    };
    if let Some((oid, page)) = arrived {
        crate::runtime::log::global_info(&format!(
            "[inv] loot page {page} arrived (0x{oid:x}, {count} pages)"
        ));
    }
}

// ---- lookups ----

#[inline]
fn app_ptr() -> isize {
    let p = unsafe { live_exo_app(&APP_MANAGER_SYM) };
    if p != 0 {
        return p;
    }
    if APP_MANAGER_SYM.load(Ordering::Acquire).is_null() {
        let sym = resolve_sym(SymId::AppManager);
        if sym > 0 {
            store_sym_ptr(&APP_MANAGER_SYM, sym);
            return unsafe { live_exo_app(&APP_MANAGER_SYM) };
        }
    }
    0
}

#[inline]
fn deref_global(cached: &AtomicPtr<c_void>, sym_id: SymId) -> isize {
    let mut p = cached.load(Ordering::Acquire);
    if p.is_null() {
        let addr = resolve_sym(sym_id);
        if addr <= 0 {
            return 0;
        }
        p = core::ptr::with_exposed_provenance_mut(addr as usize);
        cached.store(p, Ordering::Release);
    }
    unsafe { core::ptr::read_unaligned(p.cast::<isize>()) }
}

#[inline]
fn rules_ptr() -> isize {
    deref_global(&RULES_SYM, SymId::Rules)
}

#[inline]
pub(super) fn base_items_ptr() -> isize {
    let r = rules_ptr();
    if r == 0 {
        0
    } else {
        unsafe { CNWRules::new(r).base_items() }
    }
}

#[inline]
fn gui_man_ptr() -> isize {
    deref_global(&GUI_MAN_SYM, SymId::GuiMan)
}

#[inline]
fn active_store_panel_ptr() -> isize {
    deref_global(&ACTIVE_STORE_PANEL_SYM, SymId::ActiveStorePanel)
}

#[inline]
fn drag_move_fn_ptr() -> isize {
    let p = DRAG_MOVE_SYM.load(Ordering::Acquire);
    if !p.is_null() {
        return p as usize as isize;
    }
    let addr = resolve_sym(SymId::DragSourceMoveCaptured);
    if addr > 0 {
        store_sym_ptr(&DRAG_MOVE_SYM, addr);
        addr
    } else {
        0
    }
}

/// Live `CNWCMessage*` via `CClientExoApp::GetNWCMessage`, or 0.
#[inline]
fn raw_message_ptr() -> isize {
    let app = app_ptr();
    if app == 0 {
        return 0;
    }
    unsafe { CClientExoApp::new(app).get_nwc_message() }.unwrap_or(0)
}

/// Live `CNWCMessage*`; emits a player-visible notice when disconnected.
#[inline]
fn msg_ptr() -> isize {
    let m = raw_message_ptr();
    if m == 0 {
        emit_notice("inventory: no connection to the server -- the action was not sent");
    }
    m
}

pub fn player_id() -> u32 {
    let app = app_ptr();
    if app == 0 {
        return INVALID_OID;
    }
    let intern = unsafe { CClientExoApp::new(app).internal() };
    if intern.is_null() {
        INVALID_OID
    } else {
        unsafe { intern.player_creature_id() }
    }
}

pub fn my_panel() -> isize {
    let app = app_ptr();
    if app == 0 {
        return 0;
    }
    unsafe { CClientExoApp::new(app).get_inventory_panel() }
        .map(|p| p.ptr)
        .unwrap_or(0)
}

#[inline]
pub fn is_my_panel(panel: isize) -> bool {
    panel != 0 && panel == my_panel()
}

#[inline]
pub fn container_mode(panel: isize) -> bool {
    panel != 0 && unsafe { CPanelInventory::new(panel).container_mode() } != 0
}

fn creature_ptr(id: u32) -> isize {
    let app = app_ptr();
    if app == 0 || id == INVALID_OID {
        return 0;
    }
    let Some(go) = (unsafe { CClientExoApp::new(app).get_game_object(id) }) else {
        return 0;
    };
    if go.is_null() {
        return 0;
    }
    if unsafe { CNWCObject::new(go.ptr).r#type() } == TYPE_CREATURE {
        go.ptr
    } else {
        0
    }
}

fn item_ptr(app: isize, id: u32) -> isize {
    if app == 0 || id == INVALID_OID {
        return 0;
    }
    let Some(go) = (unsafe { CClientExoApp::new(app).get_game_object(id) }) else {
        return 0;
    };
    if go.is_null() || unsafe { go.r#type() } != TYPE_ITEM {
        return 0;
    }
    unsafe { go.as_nwc_item() }
}

/// Return the `CNWCObject*` for item `oid` (or 0 if absent or not an item).
pub fn item_nwc_object(oid: u32) -> isize {
    let app = app_ptr();
    if app == 0 || oid == INVALID_OID || item_ptr(app, oid) == 0 {
        return 0;
    }
    let Some(go) = (unsafe { CClientExoApp::new(app).get_game_object(oid) }) else {
        return 0;
    };
    if go.is_null() {
        return 0;
    }
    unsafe { go.as_nwc_object() }.ptr
}

/// Return `CNWCItem*` for `oid`, or 0.
pub fn item_ptr_for(oid: u32) -> isize {
    let app = app_ptr();
    item_ptr(app, oid)
}

fn stack_of(oid: u32) -> i32 {
    let app = app_ptr();
    let it = item_ptr(app, oid);
    if it == 0 {
        0
    } else {
        unsafe { CNWCItem::new(it).stack_size() }
    }
}

fn familiar_refused() -> bool {
    let cre = creature_ptr(player_id());
    if cre == 0 || unsafe { CNWCCreature::new(cre).is_associate() } != 3 {
        return false;
    }
    let rules = rules_ptr();
    if rules == 0 {
        return true;
    }
    unsafe { CNWRules::new(rules).ruleset_int_entry(ALL_ASSOCIATES_CAN_INTERACT, 0) }.unwrap_or(0)
        == 0
}

pub fn adopt() {
    let panel = my_panel();
    let pid = player_id();
    if panel != 0 && pid != INVALID_OID {
        unsafe { CPanelInventory::new(panel).set_shown_oid(pid) };
    }
}

#[inline]
pub fn bag_seq() -> i32 {
    BAG_SEQ.load(Ordering::Acquire)
}

#[inline]
pub fn equip_seq() -> i32 {
    EQUIP_SEQ.load(Ordering::Acquire)
}

/// Observe an inbound server-to-player engine packet from `HandleServerToPlayerMessage`.
/// Hot hook path: zero allocations; only acquires `STATE` on matching panel/store/dialog/barter frames.
#[inline]
pub fn observe_inbound_packet(bytes: &[u8]) {
    let (kind, page) = classify_inbound_inv_packet(bytes);
    match kind {
        INBOUND_INV_SELECT_PANEL => {
            let mut st = state().lock();
            st.server_panel_page = page;
            st.server_panel_seq = st.server_panel_seq.wrapping_add(1);
        }
        INBOUND_INV_EXTERNAL_CHANGE => {
            let mut st = state().lock();
            st.external_seq = st.external_seq.wrapping_add(1);
        }
        _ => {}
    }
}

/// Read the latest server-driven panel switch sequence/page and external inventory-change sequence.
#[inline]
pub fn server_events() -> (i32, i32, i32) {
    let st = state().lock();
    (st.server_panel_seq, st.server_panel_page, st.external_seq)
}

pub fn can_warmup(panel: isize) -> bool {
    if panel == 0 {
        return false;
    }
    if unsafe { CGuiPanel::new(panel).state() } == 1 || container_mode(panel) {
        return false;
    }
    let pid = player_id();
    pid != INVALID_OID
        && creature_ptr(pid) != 0
        && raw_message_ptr() != 0
        && !familiar_refused()
}

pub fn bag_arrived(page: i32, since: i32) -> bool {
    if page < 0 || (page as usize) >= (BAG_PAGES as usize) {
        return false;
    }
    state().lock().bag_page_seq[page as usize] > since
}

pub fn prune_bag_page(page: i32, since: i32) {
    let app = app_ptr();
    if app == 0 {
        return;
    }
    let dropped_count = {
        // Non-reentrancy invariant: `item_ptr` (`GetGameObject` + `AsNWCItem`) is an unhooked,
        // non-reentrant engine lookup that never re-enters `inventory` hooks or acquires `STATE`.
        let mut guard = state().lock();
        let st = &mut *guard;
        let mut n = 0usize;
        for (&oid, &stamp) in st.seen.iter() {
            if stamp > since {
                continue;
            }
            let it = item_ptr(app, oid);
            if it != 0 && (unsafe { CNWCItem::new(it).repo_y() } as i32) / BAG_ROWS == page && n < BAG_MAX_ITEMS {
                st.drop_buf[n] = oid;
                n += 1;
            }
        }
        for i in 0..n {
            let oid = st.drop_buf[i];
            st.seen.remove(&oid);
        }
        n
    };
    if dropped_count > 0 {
        crate::runtime::log::global_info(&format!(
            "[inv] bag page {page}: {dropped_count} item(s) the server no longer sends, dropped"
        ));
    }
}

pub fn track_barter_add(oid: u32) {
    if oid != INVALID_OID {
        state().lock().bartered.insert(oid);
    }
}

pub fn track_bag_add(oid: u32) {
    state().lock().bartered.remove(&oid);
}

pub fn is_bartered(oid: u32) -> bool {
    state().lock().bartered.contains(&oid)
}

pub fn clear_bartered() {
    state().lock().bartered.clear();
}

/// Stamp a worn item's equip slot field (`WornSlot.Stamp`) via `LayoutId::ItemEquipSlot`.
pub unsafe fn stamp_worn_slot(item: isize, slot: u32) {
    if item == 0 {
        return;
    }
    unsafe { CNWCItem::new(item).set_equip_slot(slot) };
}

pub fn mods() -> i32 {
    fns::sdl_get_mod_state().map(|f| unsafe { f() }).unwrap_or(0)
}

// ---- item reading & per-frame copy ----

fn has_property(item: CNWCItem, prop_type: u16) -> bool {
    let props = unsafe { item.active_properties() };
    if props.is_null() {
        return false;
    }
    let count = unsafe { item.active_property_count() };
    let mut i = 0;
    while i < count {
        if unsafe { props.at(i as isize).property_name() } == prop_type {
            return true;
        }
        i += 1;
    }
    false
}

fn read_item(oid: u32, item_raw: isize, base_items: isize, x: i32, y: i32) -> InvItemData {
    let item = CNWCItem::new(item_raw);
    let base_id = unsafe { item.base_item() };
    let stack = unsafe { item.stack_size() };
    let ghost = unsafe { item.ghost() } != 0;
    let unusable = unsafe { item.usable() } == 0;
    let unidentified = unsafe { item.identified() } == 0;
    let mut w = 1i32;
    let mut h = 1i32;
    let mut slot_mask = 0u32;
    let mut stackable = false;
    let mut container = false;

    if base_items != 0
        && let Some(get_base) = fns::get_base_item()
    {
        let b = CNWBaseItem::new(unsafe { get_base(base_items, base_id) });
        if !b.is_null() {
            w = (unsafe { b.inv_slot_width() } as i32).max(1);
            h = (unsafe { b.inv_slot_height() } as i32).max(1);
            slot_mask = unsafe { b.equip_slots() };
            stackable = unsafe { b.stacking() } > 1;
            container = unsafe { b.container() } != 0;
        }
    }
    let cast_spell = has_property(item, CAST_SPELL_PROPERTY);
    InvItemData {
        oid,
        x,
        y,
        w,
        h,
        stack,
        base_id,
        slot_mask,
        flags: pack_item_flags(ghost, stackable, container, cast_spell, unusable, unidentified),
    }
}

fn read_label_key(pid: u32, c: CNWCCreature) -> LabelKey {
    let stats = unsafe { c.stats() };
    let has_stats = !stats.is_null();
    LabelKey {
        creature_id: pid,
        has_stats: u8::from(has_stats),
        strength: if has_stats {
            unsafe { stats.strength() }
        } else {
            0
        },
        armor_class: if has_stats {
            unsafe { stats.armor_class() }
        } else {
            0
        },
        expertise: u8::from(unsafe { c.expertise() } != 0),
        improved_expertise: u8::from(unsafe { c.improved_expertise() } != 0),
        _pad: 0,
    }
}

fn read_equip_boxes() -> [u32; SLOT_COUNT] {
    let mut ids = [INVALID_OID; SLOT_COUNT];
    let panel = my_panel();
    if panel == 0 {
        return ids;
    }
    let p = CPanelInventory::new(panel);
    for (i, &mask) in SLOT_MASKS.iter().enumerate() {
        let bx = unsafe { p.inv_get_equip_slot(mask as i32) };
        if let Some(b) = bx
            && !b.is_null()
        {
            ids[i] = unsafe { b.item_id() };
        }
    }
    ids
}

/// The ids in the creature's own equip slots, less a helmet already taken off (`settle_worn_head`).
fn worn_items(app: isize, c: CNWCCreature) -> [u32; EQUIPPED_ITEMS_COUNT] {
    let mut worn = [INVALID_OID; EQUIPPED_ITEMS_COUNT];
    let ptr = c.equipped_items_ptr();
    for (i, slot) in worn.iter_mut().enumerate() {
        *slot = unsafe { core::ptr::read_unaligned(ptr.add(i)) };
    }
    let helmet = item_ptr(app, worn[0]);
    if helmet == 0 {
        return worn;
    }
    settle_worn_head(worn, unsafe { CNWCItem::new(helmet).equip_slot() })
}

/// True when the player's creature wears `oid` in any equip slot.
pub fn player_wears(oid: u32) -> bool {
    let cre = creature_ptr(player_id());
    oid != INVALID_OID && cre != 0 && worn_items(app_ptr(), CNWCCreature::new(cre)).contains(&oid)
}

/// Per-frame backpack + paper-doll copy (`InventoryNative.Fill`).
/// Render thread: zero heap allocations on steady-state frames.
pub fn fill_backpack(
    equipped_out: &mut [InvItemData; SLOT_COUNT],
    items_out: &mut [InvItemData],
) -> FillBackpackResult {
    let app = app_ptr();
    let pid = player_id();
    let cre = creature_ptr(pid);
    if app == 0 || cre == 0 {
        return FillBackpackResult::default();
    }
    let c = CNWCCreature::new(cre);
    let base_items = base_items_ptr();

    let gold_u32 = unsafe { c.gold() };
    let carried_weight = unsafe { c.carried_weight() };
    let worn = worn_items(app, c);
    let boxes = read_equip_boxes();
    let worn_ids = resolve_worn_ids(&boxes, &worn);

    let mut sig = (gold_u32 as i64)
        .wrapping_mul(1_000_003)
        .wrapping_add(carried_weight as i64);
    for i in 0..SLOT_COUNT {
        let oid = worn_ids[i];
        sig = sig.wrapping_mul(31).wrapping_add(oid as i64);
        let it = if oid == INVALID_OID {
            0
        } else {
            item_ptr(app, oid)
        };
        if it == 0 {
            equipped_out[i] = InvItemData::empty();
        } else {
            equipped_out[i] = read_item(oid, it, base_items, -1, -1);
        }
    }

    let label_key = read_label_key(pid, c);
    let max_out = items_out.len().min(BAG_MAX_ITEMS);

    let mut stat_changed = false;
    let mut label_changed = false;
    let mut notify_model_full = false;
    let (count, epoch_bumped) = {
        // Non-reentrancy invariant: `item_ptr` (`GetGameObject` + `AsNWCItem`) and `read_item`
        // (`GetBaseItem`) are unhooked, non-reentrant engine lookups that never re-enter
        // `inventory` hooks or acquire `STATE`.
        let mut guard = state().lock();
        let st = &mut *guard;
        if sig != st.stat_sig {
            st.stat_sig = sig;
            stat_changed = true;
        }
        if label_observe(&mut st.labels, label_key) {
            label_changed = true;
        }

        let mut n = 0usize;
        let mut dropped = 0usize;
        let mut bag = 0u64;

        for &oid in st.seen.keys() {
            let it = item_ptr(app, oid);
            if it == 0 {
                if dropped < BAG_MAX_ITEMS {
                    st.drop_buf[dropped] = oid;
                    dropped += 1;
                }
                if !st.bartered.is_empty() {
                    st.bartered.remove(&oid);
                }
                continue;
            }
            let item = CNWCItem::new(it);
            if unsafe { item.in_container() } != 0 {
                if dropped < BAG_MAX_ITEMS {
                    st.drop_buf[dropped] = oid;
                    dropped += 1;
                }
                continue;
            }
            if unsafe { item.possessor() } != pid {
                if !st.bartered.is_empty() {
                    st.bartered.remove(&oid);
                }
                continue;
            }
            if worn_ids.contains(&oid) || st.bartered.contains(&oid) {
                continue;
            }
            if n >= max_out {
                if !st.model_full {
                    st.model_full = true;
                    notify_model_full = true;
                }
                continue;
            }
            let rx = unsafe { item.repo_x() } as i32;
            let ry = unsafe { item.repo_y() } as i32;
            let mut next = read_item(oid, it, base_items, rx, ry);
            next.y = flip_row(next.y, next.h, BAG_ROWS);
            items_out[n] = next;
            n += 1;
            bag = bag.wrapping_add(mix_item(oid, next.x, next.y, next.stack));
        }

        for i in 0..dropped {
            let oid = st.drop_buf[i];
            st.seen.remove(&oid);
        }

        let bumped = bag != st.bag_sig;
        if bumped {
            st.bag_sig = bag;
        }
        (n as i32, bumped)
    };

    if stat_changed {
        crate::runtime::log::global_info(&format!(
            "[inv] worn/stat change gold={gold_u32} weight={carried_weight} chest=0x{:x} head=0x{:x}",
            worn[1], worn_ids[HEAD_SLOT_INDEX]
        ));
    }
    if label_changed {
        crate::runtime::log::global_info(&format!(
            "[inv] label inputs change ac={} str={} exp={}/{}",
            label_key.armor_class,
            label_key.strength,
            label_key.expertise,
            label_key.improved_expertise
        ));
    }
    if notify_model_full {
        emit_notice(&format!(
            "inventory: more than {BAG_MAX_ITEMS} items carried -- the rest are not shown"
        ));
    }

    FillBackpackResult {
        ok: 1,
        epoch_bumped: u8::from(epoch_bumped),
        _pad: [0; 2],
        count,
        gold: gold_u32 as i32,
        weight_tenths: carried_weight,
    }
}

// ---- open container / loot ----

fn loot_pages_of(is_item: bool, p: CPanelInventory) -> i32 {
    if is_item {
        1
    } else {
        (unsafe { p.container_pages() } as i32).clamp(1, LOOT_MAX_PAGES)
    }
}

fn on_grid(ids: *const u32, cells: usize, oid: u32) -> bool {
    let mut i = 0usize;
    while i < cells {
        if unsafe { core::ptr::read_unaligned(ids.add(i)) } == oid {
            return true;
        }
        i += 1;
    }
    false
}

/// Mirror the player's open container into caller buffers (`InventoryNative.FillLoot`).
#[allow(clippy::too_many_arguments)]
pub fn fill_loot(
    panel: isize,
    cur_oid: u32,
    cur_is_item: bool,
    cur_opened_at: i64,
    cur_awaiting: i32,
    fresh: &[u8],
    now: i64,
    grace: i64,
    items_out: &mut [InvItemData],
    title_out: &mut [u8],
) -> FillLootResult {
    let p = CPanelInventory::new(panel);
    let oid = if panel != 0 && unsafe { p.container_mode() } != 0 {
        unsafe { p.container_oid() }
    } else {
        INVALID_OID
    };

    let mut res = FillLootResult {
        open: u8::from(oid != INVALID_OID),
        reset: 0,
        is_item: u8::from(cur_is_item),
        epoch_bumped: 0,
        arrived_grace: 0,
        _pad: [0; 3],
        oid,
        pages: 1,
        engine_page: 0,
        arrived_page: -1,
        count: 0,
        title_len: 0,
    };

    let mut eff_opened_at = cur_opened_at;
    let mut eff_awaiting = cur_awaiting;
    let mut eff_is_item = cur_is_item;
    let mut open_log: Option<(u32, String, u8, bool)> = None;

    if oid != cur_oid {
        {
            let mut st = state().lock();
            st.loot.clear();
            st.loot_sig = 0;
        }
        res.reset = 1;
        if oid == INVALID_OID {
            return res;
        }
        eff_opened_at = now;
        eff_is_item = unsafe { p.container_is_item() } != 0;
        res.is_item = u8::from(eff_is_item);
        let title_raw = read_label_raw(p.container_title());
        res.title_len = write_raw_buf(&title_raw, title_out) as u32;
        res.pages = loot_pages_of(eff_is_item, p);
        eff_awaiting = if res.pages > 1 { 0 } else { -1 };
        let raw_pages = unsafe { p.container_pages() };
        let title_log = decode_engine_bytes_to_utf8(&title_raw);
        open_log = Some((oid, title_log, raw_pages, eff_is_item));
    }

    if let Some((oid, title, raw_pages, bag)) = open_log {
        crate::runtime::log::global_info(&format!(
            "[inv] loot open 0x{oid:x} '{title}' pages={raw_pages} bag={bag}"
        ));
    }

    if res.open == 0 {
        return res;
    }

    let g = p.container_grid();
    let cols = unsafe { g.cols() };
    let rows = unsafe { g.rows() };
    let ids_raw = unsafe { g.item_ids() };
    if cols != LOOT_COLS || rows != LOOT_ROWS || ids_raw == 0 {
        let mut notify_odd = false;
        {
            let mut st = state().lock();
            if !st.loot_grid_odd {
                st.loot_grid_odd = true;
                notify_odd = true;
            }
        }
        if notify_odd {
            emit_notice(&format!(
                "inventory: the container grid is {cols}x{rows}, not {LOOT_COLS}x{LOOT_ROWS} -- loot is not shown"
            ));
        }
        res.count = 0;
        return res;
    }

    res.pages = loot_pages_of(eff_is_item, p);
    res.engine_page = unsafe { g.page() };

    let ids = core::ptr::with_exposed_provenance::<u32>(ids_raw as usize);
    const CELLS: usize = (LOOT_COLS * LOOT_ROWS) as usize;
    let app = app_ptr();
    let base_items = base_items_ptr();
    let max_out = items_out.len().min(LOOT_MAX_ITEMS);

    let mut notify_full = false;
    {
        // Non-reentrancy invariant: `item_ptr` (`GetGameObject` + `AsNWCItem`) and `read_item`
        // (`GetBaseItem`) are unhooked, non-reentrant engine lookups that never re-enter
        // `inventory` hooks or acquire `STATE`.
        let mut guard = state().lock();
        let st = &mut *guard;
        if st.arrivals != st.arrivals_seen {
            st.arrivals_seen = st.arrivals;
            if st.arrival_oid == oid {
                res.arrived_page = st.arrival_page;
                res.epoch_bumped = 1;
            }
        }

        let mut any = false;
        for i in 0..CELLS {
            let cell_oid = unsafe { core::ptr::read_unaligned(ids.add(i)) };
            if cell_oid == INVALID_OID {
                continue;
            }
            any = true;
            if st.loot.len() < LOOT_MAX_ITEMS {
                st.loot.insert(cell_oid);
            } else if !st.loot_full {
                st.loot_full = true;
                notify_full = true;
            }
        }

        let mut eff_fresh0 = if res.reset != 0 {
            false
        } else {
            fresh.first().copied().unwrap_or(0) != 0
        };
        if res.arrived_page == 0 {
            eff_fresh0 = true;
        }
        if res.arrived_page >= 0 && res.arrived_page == eff_awaiting {
            eff_awaiting = -1;
        }
        if res.pages == 1 && !eff_fresh0 && (any || now.saturating_sub(eff_opened_at) >= grace) {
            res.arrived_grace = 1;
            res.epoch_bumped = 1;
            eff_fresh0 = true;
            if eff_awaiting == 0 {
                eff_awaiting = -1;
            }
        }

        let page = res.engine_page;
        let page_fresh = if page >= 0 && (page as usize) < (LOOT_MAX_PAGES as usize) {
            if page == res.arrived_page || (res.arrived_grace != 0 && page == 0) {
                true
            } else if res.reset != 0 {
                false
            } else if page == 0 {
                eff_fresh0
            } else {
                fresh.get(page as usize).copied().unwrap_or(0) != 0
            }
        } else {
            false
        };
        let live = eff_awaiting < 0 && page_fresh;

        let mut n = 0usize;
        let mut dropped = 0usize;
        let mut bag = 0u64;

        for &id in st.loot.iter() {
            let it = if app == 0 { 0 } else { item_ptr(app, id) };
            let gone = if it == 0 {
                true
            } else {
                let item = CNWCItem::new(it);
                let in_c = unsafe { item.in_container() };
                in_c == 0
                    || (live
                        && (unsafe { item.repo_y() } as i32) / LOOT_ROWS == page
                        && !on_grid(ids, CELLS, id))
            };
            if gone {
                if dropped < LOOT_MAX_ITEMS {
                    st.loot_drop[dropped] = id;
                    dropped += 1;
                }
                continue;
            }
            if n < max_out {
                let item = CNWCItem::new(it);
                let rx = unsafe { item.repo_x() } as i32;
                let ry = unsafe { item.repo_y() } as i32;
                let mut next = read_item(id, it, base_items, rx, ry);
                next.y = flip_row(next.y, next.h, LOOT_ROWS);
                items_out[n] = next;
                n += 1;
                bag = bag.wrapping_add(mix_item(id, next.x, next.y, next.stack));
            }
        }

        for i in 0..dropped {
            let id = st.loot_drop[i];
            st.loot.remove(&id);
        }
        res.count = n as i32;
        if bag != st.loot_sig {
            st.loot_sig = bag;
            res.epoch_bumped = 1;
        }
    }

    if notify_full {
        emit_notice(&format!(
            "inventory: more than {LOOT_MAX_ITEMS} items in the container -- the rest are not shown"
        ));
    }
    res
}

pub fn loot_step(panel: isize, forward: bool) {
    if panel == 0 {
        return;
    }
    let p = CPanelInventory::new(panel);
    if forward {
        unsafe { p.inv_container_page_up() };
    } else {
        unsafe { p.inv_container_page_down() };
    }
}

pub fn close_container(panel: isize) {
    if !container_mode(panel) {
        return;
    }
    {
        let mut st = state().lock();
        st.loot.clear();
        st.loot_sig = 0;
    }
    crate::runtime::log::global_info("[inv] loot close");
    unsafe { CPanelInventory::new(panel).inv_set_container_gui_visible(0, 1, 0, INVALID_OID) };
}

// ---- labels & item names ----

fn read_aur_string_raw(s: CAurString, max_lines: i32) -> Vec<u8> {
    if s.is_null() {
        return Vec::new();
    }
    let count = unsafe { s.get_text_line_count() }.min(max_lines);
    if count <= 0 {
        return Vec::new();
    }
    let mut raw = Vec::new();
    for k in 0..count {
        let line_ptr = unsafe { s.get_text_line(k) };
        if line_ptr == 0 {
            continue;
        }
        let (bytes, _) = unsafe { c_chars(core::ptr::with_exposed_provenance(line_ptr as usize), 4096) };
        raw.extend_from_slice(bytes);
    }
    raw.trim_ascii().to_vec()
}

fn read_aur_string(s: CAurString, max_lines: i32) -> String {
    let raw = read_aur_string_raw(s, max_lines);
    if raw.is_empty() {
        return String::new();
    }
    let decoded = decode_engine_bytes_to_utf8(&raw);
    String::from(decoded.trim())
}

fn read_label_raw(label: CGuiLabel) -> Vec<u8> {
    if label.is_null() {
        return Vec::new();
    }
    let s = unsafe { label.string() };
    read_aur_string_raw(s, MAX_LABEL_LINES)
}

fn read_label_text(label: CGuiLabel) -> String {
    if label.is_null() {
        return String::new();
    }
    let s = unsafe { label.string() };
    read_aur_string(s, MAX_LABEL_LINES)
}

fn write_raw_buf(bytes: &[u8], out: &mut [u8]) -> usize {
    if out.is_empty() || bytes.is_empty() {
        return 0;
    }
    let n = bytes.len().min(out.len());
    out[..n].copy_from_slice(&bytes[..n]);
    n
}

fn write_utf8_buf(s: &str, out: &mut [u8]) -> usize {
    if out.is_empty() || s.is_empty() {
        return 0;
    }
    let mut n = s.len().min(out.len());
    while n > 0 && !s.is_char_boundary(n) {
        n -= 1;
    }
    out[..n].copy_from_slice(&s.as_bytes()[..n]);
    n
}

pub fn invalidate_labels() {
    label_invalidate(&mut state().lock().labels);
}

pub fn reset_labels() {
    let mut st = state().lock();
    label_reset(&mut st.labels);
    st.bartered.clear();
}

/// Run `CPanelInventory::SetCharacterData` when stale (or forced) and return AC + max-weight labels.
pub fn refresh_labels(
    force: bool,
    ac_out: &mut [u8],
    ac_len: &mut usize,
    max_wt_out: &mut [u8],
    max_wt_len: &mut usize,
) -> bool {
    *ac_len = 0;
    *max_wt_len = 0;
    if !force && state().lock().labels.stale == 0 {
        return false;
    }
    let panel = my_panel();
    let pid = player_id();
    let cre = creature_ptr(pid);
    if panel == 0 || cre == 0 {
        if force {
            label_invalidate(&mut state().lock().labels);
        }
        return false;
    }
    let p = CPanelInventory::new(panel);
    unsafe { p.inv_set_character_data(pid) };
    let ac = read_label_text(p.equip_panel().ac_label());
    let mw = read_label_text(p.max_weight_label());
    *ac_len = write_utf8_buf(&ac, ac_out);
    *max_wt_len = write_utf8_buf(&mw, max_wt_out);
    let key = read_label_key(pid, CNWCCreature::new(cre));
    label_synced(&mut state().lock().labels, key);
    true
}

/// Read an item's display name via `CNWCItem::GetName(1)` (handles Linux vs Win64 `sret`).
/// Copies ASCII-trimmed raw engine bytes so NWN `<cRGB>` colour tokens stay intact in Latin-1 space.
pub fn item_name(oid: u32, out: &mut [u8]) -> usize {
    let app = app_ptr();
    let it = item_ptr(app, oid);
    if it == 0 {
        return 0;
    }
    #[repr(C, align(8))]
    struct ExoBuf([u8; 16]);
    let mut exo = ExoBuf([0u8; 16]);
    unsafe {
        CNWCItem::new(it).item_get_name(exo.0.as_mut_ptr().cast::<c_void>(), 1);
    }
    let (raw, _) = unsafe { read_exo_bytes(exo.0.as_ptr(), MAX_EXO_LEN) };
    let n = write_raw_buf(raw.trim_ascii(), out);
    unsafe { destroy_exo_string(exo.0.as_mut_ptr().cast::<c_void>()) };
    n
}

/// Combine an item's base name and its `CNWCObject` text-bubble override matching
/// `CGuiInvbox::ShowInvItemToolTip`: mode 1 replaces, mode 2 prepends (`override + name`),
/// mode 3 appends (`name + override`), anything else keeps `name`.
pub fn compose_item_tooltip(name: &[u8], mode: i32, ov: &[u8], out: &mut [u8]) -> usize {
    match mode {
        1 => write_raw_buf(ov.trim_ascii(), out),
        2 => {
            let mut combined = Vec::with_capacity(ov.len().saturating_add(name.len()));
            combined.extend_from_slice(ov);
            combined.extend_from_slice(name);
            write_raw_buf(combined.trim_ascii(), out)
        }
        3 => {
            let mut combined = Vec::with_capacity(name.len().saturating_add(ov.len()));
            combined.extend_from_slice(name);
            combined.extend_from_slice(ov);
            write_raw_buf(combined.trim_ascii(), out)
        }
        _ => write_raw_buf(name.trim_ascii(), out),
    }
}

/// Read an item's tooltip text matching `CGuiInvbox::ShowInvItemToolTip`: `CNWCItem::GetName(1)`
/// combined with any `CNWCObject` text-bubble override (`override_mode` 1=replace, 2=prepend, 3=append).
/// Keeps raw Latin-1 engine bytes so `<cRGB>` colour tokens stay intact.
pub fn item_tooltip(oid: u32, out: &mut [u8]) -> usize {
    let app = app_ptr();
    let it = item_ptr(app, oid);
    if it == 0 || out.is_empty() {
        return 0;
    }
    let obj = item_nwc_object(oid);
    let mode = if obj != 0 {
        unsafe { CNWCObject::new(obj).override_mode() }
    } else {
        0
    };
    let ov: &[u8] = if obj != 0 && matches!(mode, 1..=3) {
        let o = CNWCObject::new(obj);
        let ptr = unsafe { o.override_text() };
        let len = unsafe { o.override_len() };
        if ptr != 0 && len > 0 && (len as usize) <= MAX_EXO_LEN {
            unsafe {
                core::slice::from_raw_parts(
                    core::ptr::with_exposed_provenance::<u8>(ptr as usize),
                    len as usize,
                )
            }
        } else {
            &[]
        }
    } else {
        &[]
    };
    if mode == 1 {
        return compose_item_tooltip(&[], 1, ov, out);
    }
    #[repr(C, align(8))]
    struct ExoBuf([u8; 16]);
    let mut exo = ExoBuf([0u8; 16]);
    unsafe {
        CNWCItem::new(it).item_get_name(exo.0.as_mut_ptr().cast::<c_void>(), 1);
    }
    let (raw, _) = unsafe { read_exo_bytes(exo.0.as_ptr(), MAX_EXO_LEN) };
    let n = compose_item_tooltip(raw, mode, ov, out);
    unsafe { destroy_exo_string(exo.0.as_mut_ptr().cast::<c_void>()) };
    n
}

// ---- senders ----

pub fn send_status(visible: bool) {
    crate::runtime::log::global_info(&format!("[inv] status open={visible}"));
    let msg = msg_ptr();
    if msg != 0
        && let Some(f) = fns::send_gui_inv_status()
    {
        unsafe { f(msg, i32::from(visible), player_id()) };
    }
}

pub fn send_select_panel(page: i32) {
    crate::runtime::log::global_info(&format!("[inv] select page={page}"));
    let msg = msg_ptr();
    if msg != 0
        && let Some(f) = fns::send_gui_inv_select_panel()
    {
        unsafe { f(msg, page as u8, 1) };
    }
}

/// Snapshot every currently known player backpack and open-container item OID into sorted `out`
/// so partial bulk-sell can identify the newly created stack returned by `SplitItem`.
pub fn snapshot_known_item_oids(out: &mut Vec<u32>) {
    out.clear();
    {
        let st = state().lock();
        out.reserve(st.seen.len().saturating_add(st.loot.len()));
        for &oid in st.seen.keys() {
            if oid != INVALID_OID {
                out.push(oid);
            }
        }
        for &oid in st.loot.iter() {
            if oid != INVALID_OID {
                out.push(oid);
            }
        }
    }
    let panel = my_panel();
    if panel != 0 {
        let p = CPanelInventory::new(panel);
        if unsafe { p.container_mode() } != 0 {
            let g = p.container_grid();
            let cols = unsafe { g.cols() };
            let rows = unsafe { g.rows() };
            let ids_raw = unsafe { g.item_ids() };
            if cols == LOOT_COLS && rows == LOOT_ROWS && ids_raw != 0 {
                let ids = core::ptr::with_exposed_provenance::<u32>(ids_raw as usize);
                let cells = (LOOT_COLS * LOOT_ROWS) as usize;
                for i in 0..cells {
                    let oid = unsafe { core::ptr::read_unaligned(ids.add(i)) };
                    if oid != INVALID_OID {
                        out.push(oid);
                    }
                }
            }
        }
    }
    out.sort_unstable();
    out.dedup();
}

/// Scan known backpack or open-container OIDs for a newly split-off stack matching the original
/// item's identity and target `want_stack` that was not present in sorted `pre_split_oids`.
/// Prefers the highest OID if multiple unstreamed stacks ever match on a freshly probed page.
#[allow(clippy::too_many_arguments)]
pub fn find_split_child(
    orig_oid: u32,
    orig_base_item: i32,
    orig_possessor: u32,
    orig_in_container: bool,
    orig_stolen: bool,
    orig_identified: bool,
    want_stack: i32,
    pre_split_oids: &[u32],
) -> u32 {
    let app = app_ptr();
    if app == 0 || want_stack <= 0 {
        return INVALID_OID;
    }
    let mut best = INVALID_OID;
    let mut consider = |oid: u32| {
        if oid == INVALID_OID || oid == orig_oid || pre_split_oids.binary_search(&oid).is_ok() {
            return;
        }
        let it = item_ptr(app, oid);
        if it == 0 {
            return;
        }
        let item = CNWCItem::new(it);
        if unsafe { item.ghost() } != 0
            || unsafe { item.stack_size() } != want_stack
            || unsafe { item.base_item() } != orig_base_item
            || unsafe { item.possessor() } != orig_possessor
            || (unsafe { item.in_container() } != 0) != orig_in_container
            || (unsafe { item.stolen() } != 0) != orig_stolen
            || (unsafe { item.identified() } != 0) != orig_identified
        {
            return;
        }
        if best == INVALID_OID || oid > best {
            best = oid;
        }
    };
    {
        // Non-reentrancy invariant: `item_ptr` (`GetGameObject` + `AsNWCItem`) is an unhooked,
        // non-reentrant engine lookup that never re-enters `inventory` hooks or acquires `STATE`.
        let st = state().lock();
        if orig_in_container {
            for &oid in st.loot.iter() {
                consider(oid);
            }
        } else {
            for &oid in st.seen.keys() {
                consider(oid);
            }
        }
    }
    if orig_in_container {
        let panel = my_panel();
        if panel != 0 {
            let p = CPanelInventory::new(panel);
            if unsafe { p.container_mode() } != 0 {
                let g = p.container_grid();
                let cols = unsafe { g.cols() };
                let rows = unsafe { g.rows() };
                let ids_raw = unsafe { g.item_ids() };
                if cols == LOOT_COLS && rows == LOOT_ROWS && ids_raw != 0 {
                    let ids = core::ptr::with_exposed_provenance::<u32>(ids_raw as usize);
                    let cells = (LOOT_COLS * LOOT_ROWS) as usize;
                    for i in 0..cells {
                        consider(unsafe { core::ptr::read_unaligned(ids.add(i)) });
                    }
                }
            }
        }
    }
    best
}

/// Ensure the server streams backpack `page` for an in-flight trade split (`BulkSellQueue`),
/// keeping CX Inventory's `Model.Selected` synchronized via `server_panel_seq`.
pub fn select_bag_page_for_trade(page: i32) {
    if !(0..BAG_PAGES).contains(&page) {
        return;
    }
    send_select_panel(page);
    let mut st = state().lock();
    st.server_panel_page = page;
    st.server_panel_seq = st.server_panel_seq.wrapping_add(1);
}

/// Ensure the server streams open container `page` for an in-flight trade split (`BulkSellQueue`).
pub fn select_container_page_for_trade(page: i32) {
    let panel = my_panel();
    if !container_mode(panel) || page < 0 {
        return;
    }
    let p = CPanelInventory::new(panel);
    let is_item = unsafe { p.container_is_item() } != 0;
    let pages = loot_pages_of(is_item, p);
    if pages <= 1 || page >= pages {
        return;
    }
    let cur = unsafe { p.container_grid().page() };
    if cur == page {
        return;
    }
    let (bounce, forward, steps) = cx_core::services::inventory::loot_step_plan(cur, page, pages);
    if bounce {
        loot_step(panel, true);
        loot_step(panel, false);
    } else {
        for _ in 0..steps {
            loot_step(panel, forward);
        }
    }
}

pub fn send_equip(oid: u32, mask: u32) {
    let msg = msg_ptr();
    if msg != 0
        && let Some(f) = fns::send_inv_equip()
    {
        unsafe { f(msg, oid, mask, player_id()) };
    }
}

pub fn send_unequip(oid: u32, x: i32, y: i32, target: u32) {
    let msg = msg_ptr();
    if msg != 0
        && let Some(f) = fns::send_inv_unequip()
    {
        unsafe { f(msg, oid, x as u8, y as u8, target) };
    }
}

pub fn send_move(oid: u32, x: i32, y: i32, target: u32) {
    let msg = msg_ptr();
    if msg != 0
        && let Some(f) = fns::send_inv_repository_move()
    {
        unsafe { f(msg, oid, x as u8, y as u8, target) };
    }
}

pub fn send_use_object(oid: u32) {
    let msg = msg_ptr();
    if msg != 0
        && let Some(f) = fns::send_input_use_object()
    {
        unsafe { f(msg, oid, 0, 0) };
    }
}

pub fn send_split(oid: u32, count: i32) {
    let msg = msg_ptr();
    if msg != 0
        && let Some(f) = fns::send_input_split_item()
    {
        unsafe { f(msg, oid, count) };
    }
}

pub fn send_merge(dst: u32, src: u32) {
    let msg = msg_ptr();
    if msg != 0
        && let Some(f) = fns::send_input_merge_item()
    {
        unsafe { f(msg, dst, src) };
    }
}

pub fn double_click(oid: u32) {
    let app = app_ptr();
    let panel = my_panel();
    let it = item_ptr(app, oid);
    if it == 0 || panel == 0 {
        return;
    }
    unsafe { CPanelInventory::new(panel).backpack_grid().invbox_handle_double_click(it) };
}

/// Resolve default radial flags for `oid` (equipped vs possessed) and invoke `CNWCItem::ActivateRadialMenu`.
pub fn activate_radial(oid: u32, flags_override: i32) {
    let app = app_ptr();
    let it = item_ptr(app, oid);
    if it == 0 {
        return;
    }
    let flags = if flags_override >= 0 {
        flags_override
    } else if player_wears(oid) {
        RADIAL_EQUIPPED
    } else {
        RADIAL_POSSESSED
    };
    let _passthrough = super::store::RadialPassthroughGuard::enter();
    unsafe { CNWCItem::new(it).item_activate_radial_menu(flags) };
}

// ---- world pick, quickbar, barter, store, gold ----

pub fn pick_world(sx: i32, sy: i32) -> WorldHitData {
    let gm = gui_man_ptr();
    if gm == 0 {
        return WorldHitData::default();
    }
    let man = CGuiMan::new(gm);
    let gx = sx;
    let gy = unsafe { man.vp_height() } - sy;
    if unsafe { man.gui_object_hit_check(gx, gy, 1, 1) }.unwrap_or(0) != 0 {
        return WorldHitData::default();
    }

    let hit_ptr: isize = {
        let mut st = state().lock();
        let buf = st
            .hit_buf
            .get_or_insert_with(|| Box::new(AlignedHitBuf([0u8; SIZEOF_HIT_INFO])));
        buf.0.as_mut_ptr() as usize as isize
    };

    let info = CHitInfo::new(hit_ptr);
    unsafe { info.hit_info_reset(0, HIT_MASK, 0) };
    // Populate the engine's hitcheck ignore list (non-usable placeables/decor registered via
    // CNWCObject::SetUseable(0) and area ignore entries) just like normal world mouse picks so
    // clicks pass through decorative floor placeables to the walkable ground underneath.
    let app = app_ptr();
    if app != 0 {
        let intern = unsafe { CClientExoApp::new(app).internal() };
        if !intern.is_null() {
            unsafe { intern.set_hitcheck_ignore_list(info.ignore_list_ptr() as usize as isize) };
        }
    }
    if let Some(cam_hit) = fns::game_camera_hit_check() {
        unsafe { cam_hit(gx, gy, 0, hit_ptr) };
    }
    let mut obj: isize = 0;
    let hit_type = fns::get_gameobject_hit()
        .map(|f| unsafe { f(hit_ptr, &mut obj) })
        .unwrap_or(0);
    let kind = unsafe { info.kind() };
    let pt = unsafe { info.point() };
    let r = if kind == 1 {
        WorldHitData {
            kind: WORLD_GROUND,
            _pad: [0; 3],
            oid: INVALID_OID,
            obj_type: 0,
            px: pt.x,
            py: pt.y,
            pz: pt.z,
        }
    } else if obj != 0 && hit_type > 2 {
        WorldHitData {
            kind: WORLD_OBJECT,
            _pad: [0; 3],
            oid: unsafe { CNWCObject::new(obj).id() },
            obj_type: hit_type,
            px: pt.x,
            py: pt.y,
            pz: pt.z,
        }
    } else {
        WorldHitData::default()
    };
    // Unlink CHitInfo from any hit gob's SafePointer list immediately.
    unsafe { info.hit_info_reset(0, HIT_MASK, 0) };
    crate::runtime::log::global_info(&format!(
        "[inv] pick ({sx},{sy}) -> {} oid=0x{:x} type={} at <{}, {}, {}>",
        match r.kind {
            WORLD_GROUND => "Ground",
            WORLD_OBJECT => "Object",
            _ => "None",
        },
        r.oid,
        r.obj_type,
        r.px,
        r.py,
        r.pz
    ));
    r
}

fn base_item_of(oid: u32) -> i32 {
    let it = item_ptr(app_ptr(), oid);
    if it == 0 {
        -1
    } else {
        unsafe { CNWCItem::new(it).base_item() }
    }
}

/// The creature item `oid` is used on when dropped on the engine GUI object `gui_obj`, or `INVALID_OID`: the stock
/// `CGuiInvbox::HandleDropAsSource` takes a potion on a party-bar portrait of the player or of one of their associates.
/// The master comes from the portrait's panel, so an associate the client holds no creature for still counts.
pub fn portrait_target(gui_obj: isize, oid: u32) -> u32 {
    if gui_obj == 0
        || !builds::require_classes(&["CCustomCreaturePortrait", "CPanelPartyMember"])
        || unsafe { CGuiObject::new(gui_obj).get_gui_obj_type() } != PORTRAIT_TAG
    {
        return INVALID_OID;
    }
    let portrait = CCustomCreaturePortrait::new(gui_obj);
    let creature = unsafe { portrait.creature_id() };
    let pid = player_id();
    if pid == INVALID_OID || creature == INVALID_OID {
        return INVALID_OID;
    }
    let panel = unsafe { portrait.member_panel() };
    let (associate_type, master) = if panel.is_null() {
        (0, INVALID_OID)
    } else {
        unsafe { (panel.associate_type(), panel.master_id()) }
    };
    if portrait_verb_code(creature, pid, associate_type, master, base_item_of(oid)) == VERB_USE {
        creature
    } else {
        INVALID_OID
    }
}

/// Returns `VERB_NONE` (0), `VERB_DROP` (1), `VERB_USE` (2), or `VERB_BARTER` (3).
pub fn drop_verb(oid: u32, not_backpack: bool, w: &WorldHitData) -> u8 {
    if w.kind == WORLD_GROUND {
        return VERB_DROP;
    }
    if w.kind != WORLD_OBJECT {
        return VERB_NONE;
    }
    let pid = player_id();
    let cre = creature_ptr(w.oid);
    let is_self = w.oid == pid;
    let is_mine = is_self
        || (cre != 0
            && unsafe { CNWCCreature::new(cre).is_associate() } != 0
            && unsafe { CNWCCreature::new(cre).master_id() } == pid);
    drop_verb_code(w.kind, w.obj_type, is_mine, is_self, not_backpack, base_item_of(oid))
}

pub fn quick_button_at(sx: i32, sy: i32, out_slot: &mut i32) -> isize {
    *out_slot = -1;
    let gm = gui_man_ptr();
    let app = app_ptr();
    if gm == 0 || app == 0 {
        return 0;
    }
    let man = CGuiMan::new(gm);
    let obj = unsafe { man.gui_object_hit_check(sx, man.vp_height() - sy, 1, 1) }.unwrap_or(0);
    if obj == 0 {
        return 0;
    }
    let intern = unsafe { CClientExoApp::new(app).internal() };
    if intern.is_null() {
        return 0;
    }
    let igg = unsafe { intern.in_game_gui() };
    if igg.is_null() {
        return 0;
    }
    let qb = unsafe { igg.quickbar() };
    if qb == 0 {
        return 0;
    }
    let buttons_off = builds::offset(LayoutId::QuickbarButtons);
    let stride = builds::offset(LayoutId::QuickbarButtonStride);
    if stride <= 0 {
        return 0;
    }
    let off = obj - qb - buttons_off;
    if off < 0 || off % stride != 0 || (off / stride) >= QUICKBAR_BUTTON_COUNT as isize {
        return 0;
    }
    *out_slot = (off / stride) as i32;
    obj
}

pub fn assign_quick_button(button: isize, oid: u32) {
    let app = app_ptr();
    let it = item_ptr(app, oid);
    if button == 0 || it == 0 {
        return;
    }
    if let Some(f) = fns::quick_button_set_item() {
        unsafe { f(button, oid, QUICK_ITEM_PROP, 0) };
    }
    unsafe { CNWCItem::new(it).item_play_drop_sound() };
}

pub fn gui_object_at(sx: i32, sy: i32, out_tag: &mut i32) -> isize {
    *out_tag = 0;
    let gm = gui_man_ptr();
    if gm == 0 {
        return 0;
    }
    let man = CGuiMan::new(gm);
    let obj = unsafe { man.gui_object_hit_check(sx, man.vp_height() - sy, 1, 1) }.unwrap_or(0);
    if obj != 0 {
        *out_tag = unsafe { CGuiObject::new(obj).get_gui_obj_type() };
    }
    obj
}

fn item_cells(it: isize, bases: isize) -> Option<(i32, i32)> {
    let get_base = fns::get_base_item()?;
    let b = CNWBaseItem::new(unsafe { get_base(bases, CNWCItem::new(it).base_item()) });
    if b.is_null() {
        return None;
    }
    Some((
        unsafe { b.inv_slot_width() } as i32,
        unsafe { b.inv_slot_height() } as i32,
    ))
}

pub fn offer(box_ptr: isize, oid: u32) {
    let gm = gui_man_ptr();
    let app = app_ptr();
    let it = item_ptr(app, oid);
    let bases = base_items_ptr();
    let model = if box_ptr == 0 {
        0
    } else {
        unsafe { CGuiObject::new(box_ptr).model() }
    };
    let (Some(cell_free), Some(multi_add)) = (
        fns::multi_invbox_cell_free(),
        fns::multi_invbox_add_item(),
    ) else {
        return;
    };
    if gm == 0 || it == 0 || bases == 0 || model == 0 {
        return;
    }
    let Some((w, h)) = item_cells(it, bases) else {
        return;
    };
    let grid = CGuiMultiInvbox::new(box_ptr);
    let hit_ptr = CGuiMan::new(gm).hit_point_ptr();
    let hit0 = unsafe { core::ptr::read_unaligned(hit_ptr) };
    let hit1 = unsafe { core::ptr::read_unaligned(hit_ptr.add(1)) };
    let at = unsafe { Gob::new(model).position() };
    let mut x = drop_cell(hit0, at.x, w, unsafe { grid.cols() });
    let mut y = drop_cell(hit1, at.y, h, unsafe { grid.rows() });
    if unsafe { cell_free(box_ptr, w, h, x, y, oid) } == 0 {
        x = -1;
        y = -1;
    }
    let msg = msg_ptr();
    if msg != 0
        && let Some(send_barter) = fns::send_barter_add_item()
    {
        unsafe { send_barter(msg, oid, x as u8, y as u8) };
    }
    let item = CNWCItem::new(it);
    unsafe {
        item.set_ghost(1);
        item.set_pending_x(x as u8);
        item.set_pending_y(y as u8);
    }
    track_barter_add(oid);
    unsafe { multi_add(box_ptr, oid, x, y, 1) };
}

fn engine_dragging() -> bool {
    let gm = gui_man_ptr();
    let drag_move = drag_move_fn_ptr();
    if gm == 0 || drag_move == 0 {
        return false;
    }
    let src = unsafe { CGuiMan::new(gm).mouse_capture() };
    if src == 0 {
        return false;
    }
    let drag = CGuiDragSource::new(src);
    unsafe { drag.handle_mouse_move_captured_fn() == drag_move && drag.dragging() != 0 }
}

/// The store item the engine is dragging (`w` 0 when none).
pub fn store_drag() -> StoreDragData {
    box_drag(STORE_BOX_TAG)
}

/// The item the engine is dragging off the player's own side of a trade (`w` 0 when none).
pub fn barter_drag() -> StoreDragData {
    box_drag(BARTER_BOX_TAG)
}

fn box_drag(source_tag: i32) -> StoreDragData {
    let gm = gui_man_ptr();
    if gm == 0 || !engine_dragging() {
        return StoreDragData::default();
    }
    let src = unsafe { CGuiMan::new(gm).mouse_capture() };
    if src == 0 || unsafe { CGuiObject::new(src).get_gui_obj_type() } != source_tag {
        return StoreDragData::default();
    }
    let oid = unsafe { crate::engine::engine_gen::views::CGuiInvbox::new(src).dragged_id() };
    let it = item_ptr(app_ptr(), oid);
    let bases = base_items_ptr();
    if it == 0 || bases == 0 {
        return StoreDragData::default();
    }
    let Some((w, h)) = item_cells(it, bases) else {
        return StoreDragData::default();
    };
    StoreDragData { oid, w, h }
}

pub fn send_buy(oid: u32, x: i32, global_y: i32) {
    let msg = msg_ptr();
    if msg != 0
        && let Some(f) = fns::send_store_request_buy()
    {
        unsafe { f(msg, oid, x as u8, global_y as u8, player_id()) };
    }
}

/// Take an offered item back to backpack cell (`x`, `global_y`), as the stock backpack grid does with one dropped on it.
pub fn send_barter_remove(oid: u32, x: i32, global_y: i32) {
    let msg = msg_ptr();
    if msg != 0
        && let Some(f) = fns::send_barter_remove_item()
    {
        unsafe { f(msg, oid, x as u8, global_y as u8) };
    }
}

pub fn price_in_store(oid: u32) {
    let panel = active_store_panel_ptr();
    if panel != 0
        && let Some(f) = fns::store_mouseover_inventory_item()
    {
        unsafe { f(panel, oid) };
    }
}

pub fn send_sell(oid: u32) {
    let msg = msg_ptr();
    if msg != 0
        && let Some(f) = fns::send_store_request_sell()
    {
        unsafe { f(msg, oid) };
    }
}

pub fn send_drop_on(verb: u8, oid: u32, w: &WorldHitData) {
    let msg = msg_ptr();
    if msg == 0 {
        return;
    }
    match verb {
        VERB_DROP => {
            if let Some(f) = fns::send_inv_drop() {
                unsafe { f(msg, oid, w.px, w.py, w.pz) };
            }
        }
        VERB_USE => {
            if let Some(f) = fns::send_input_use_item() {
                let zero = Vec3::default();
                unsafe { f(msg, oid, 0, NO_PROPERTY, w.oid, VectorArg::of(&zero)) };
            }
        }
        VERB_BARTER => {
            if let Some(f) = fns::send_barter_start() {
                unsafe { f(msg, w.oid, oid) };
            }
        }
        _ => {}
    }
}

fn gold_target_with_player(
    w: &WorldHitData,
    pid: u32,
    is_container: bool,
    out_target: &mut u32,
) -> bool {
    *out_target = INVALID_OID;
    if w.kind == WORLD_GROUND {
        return true;
    }
    if w.kind != WORLD_OBJECT {
        return false;
    }
    if w.obj_type == cx_core::services::inventory::HIT_CREATURE
        && pid != INVALID_OID
        && w.oid == pid
    {
        // Dropping gold onto the player's own model drops it on the ground at their feet instead
        // of starting a self-barter (which CNWSCreature::StartBarter silently refuses).
        return true;
    }
    if !gold_target_allowed(w.kind, w.obj_type, is_container) {
        return false;
    }
    *out_target = w.oid;
    true
}

pub fn gold_target(w: &WorldHitData, out_target: &mut u32) -> bool {
    let is_container = if w.kind == WORLD_OBJECT
        && w.obj_type == cx_core::services::inventory::HIT_ITEM
    {
        let app = app_ptr();
        let bases = base_items_ptr();
        let it = item_ptr(app, w.oid);
        if it != 0
            && bases != 0
            && let Some(get_base) = fns::get_base_item()
        {
            let b = CNWBaseItem::new(unsafe { get_base(bases, CNWCItem::new(it).base_item()) });
            !b.is_null() && unsafe { b.container() } != 0
        } else {
            false
        }
    } else {
        false
    };
    gold_target_with_player(w, player_id(), is_container, out_target)
}

pub fn send_gold(target: u32, amount: i32, w: &WorldHitData) {
    let msg = msg_ptr();
    if msg == 0 {
        return;
    }
    if let Some(f) = fns::send_gold_transfer() {
        let p = if target == INVALID_OID {
            Vec3 {
                x: w.px,
                y: w.py,
                z: w.pz,
            }
        } else {
            Vec3::default()
        };
        unsafe { f(msg, target, VectorArg::of(&p), amount, 0, 0, 0) };
    }
}

pub fn gold() -> i32 {
    let cre = creature_ptr(player_id());
    if cre == 0 {
        0
    } else {
        unsafe { CNWCCreature::new(cre).gold() as i32 }
    }
}

pub fn gui_sound(resref: &[u8]) {
    if let Some(play) = fns::play_gui_sound() {
        let rr = ResRef::of_bytes(resref, true);
        unsafe { play(ResRefArg::of(&rr), 0) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `reset_labels` clears the bartered set too, so the tests that touch the one shared state take turns.
    static TEST_LOCK: SpinMutex<()> = SpinMutex::new(());

    #[test]
    fn barter_tracking_roundtrip() {
        let _lock = TEST_LOCK.lock();
        clear_bartered();
        assert!(!is_bartered(0x42));
        track_barter_add(INVALID_OID);
        assert!(!is_bartered(INVALID_OID));
        track_barter_add(0x42);
        assert!(is_bartered(0x42));
        track_bag_add(0x42);
        assert!(!is_bartered(0x42));
        track_barter_add(0x99);
        clear_bartered();
        assert!(!is_bartered(0x99));
    }

    unsafe fn stamp_worn_slot_at_offset(item: isize, slot: u32, offset: usize) {
        if item == 0 {
            return;
        }
        let addr = (item as usize).wrapping_add(offset);
        unsafe {
            core::ptr::write_unaligned(core::ptr::with_exposed_provenance_mut::<u32>(addr), slot);
        }
    }

    #[test]
    fn stamp_worn_slot_writes_exact_offset_only() {
        let mut buf = [0xffu8; 32];
        let base = buf.as_mut_ptr().expose_provenance() as isize;
        unsafe { stamp_worn_slot_at_offset(base, 0x40, 12) };
        assert_eq!(u32::from_le_bytes([buf[12], buf[13], buf[14], buf[15]]), 0x40);
        for (i, &b) in buf.iter().enumerate() {
            if !(12..16).contains(&i) {
                assert_eq!(b, 0xff);
            }
        }
        unsafe { stamp_worn_slot_at_offset(0, 0x2000, 12) };
        assert_eq!(u32::from_le_bytes([buf[12], buf[13], buf[14], buf[15]]), 0x40);
        unsafe { stamp_worn_slot(0, 0x2000) };
    }

    #[test]
    fn bag_arrived_bounds_and_label_reset() {
        let _lock = TEST_LOCK.lock();
        assert!(!bag_arrived(-1, 0));
        assert!(!bag_arrived(BAG_PAGES, 0));
        invalidate_labels();
        assert_eq!(state().lock().labels.stale, 1);
        reset_labels();
        assert_eq!(state().lock().labels.has_last, 0);
        assert_eq!(state().lock().labels.stale, 1);
    }

    #[test]
    fn gold_target_and_drop_verb_ground_paths() {
        let ground = WorldHitData {
            kind: WORLD_GROUND,
            _pad: [0; 3],
            oid: INVALID_OID,
            obj_type: 0,
            px: 1.0,
            py: 2.0,
            pz: 3.0,
        };
        assert_eq!(drop_verb(0x10, false, &ground), VERB_DROP);
        let mut target = 0u32;
        assert!(gold_target(&ground, &mut target));
        assert_eq!(target, INVALID_OID);
        let none = WorldHitData::default();
        assert_eq!(drop_verb(0x10, false, &none), VERB_NONE);
        assert!(!gold_target(&none, &mut target));

        // Dropping gold on own creature falls back to ground drop (INVALID_OID) instead of self-barter;
        // dropping on another creature targets that creature for barter.
        let hit_self = WorldHitData {
            kind: WORLD_OBJECT,
            _pad: [0; 3],
            oid: 0x100,
            obj_type: cx_core::services::inventory::HIT_CREATURE,
            px: 4.0,
            py: 5.0,
            pz: 0.5,
        };
        assert!(gold_target_with_player(&hit_self, 0x100, false, &mut target));
        assert_eq!(target, INVALID_OID);
        assert!(gold_target_with_player(&hit_self, 0x200, false, &mut target));
        assert_eq!(target, 0x100);
    }

    #[test]
    fn compose_item_tooltip_matches_override_modes() {
        let mut buf = [0u8; 128];
        let n0 = compose_item_tooltip(b" Sword ", 0, b"Ignored", &mut buf);
        assert_eq!(&buf[..n0], b"Sword");
        let n1 = compose_item_tooltip(b"Sword", 1, b"<c\x81\x90\x9d>Relic</c>\n+2", &mut buf);
        assert_eq!(&buf[..n1], b"<c\x81\x90\x9d>Relic</c>\n+2");
        let n2 = compose_item_tooltip(b"Sword", 2, b"[Rare]\n", &mut buf);
        assert_eq!(&buf[..n2], b"[Rare]\nSword");
        let n3 = compose_item_tooltip(b"Sword", 3, b"\n+1d6 Fire", &mut buf);
        assert_eq!(&buf[..n3], b"Sword\n+1d6 Fire");
    }

    #[test]
    fn observe_inbound_packet_updates_server_event_counters() {
        let (p0, _, e0) = server_events();
        observe_inbound_packet(b"P\x05\x01");
        assert_eq!(server_events().0, p0);
        assert_eq!(server_events().2, e0);

        observe_inbound_packet(b"P\x0d\x02\x08\x00\x00\x00\x03\x60");
        let (p1, page1, e1) = server_events();
        assert_eq!(p1, p0 + 1);
        assert_eq!(page1, 3);
        assert_eq!(e1, e0);

        observe_inbound_packet(b"P\x14\x01\x00");
        let (p2, _, e2) = server_events();
        assert_eq!(p2, p1);
        assert_eq!(e2, e1 + 1);

        observe_inbound_packet(b"P\x07\x03\x00");
        assert_eq!(server_events().2, e2 + 1);
    }
}
