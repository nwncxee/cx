//! Pure-Rust engine hooks and wire senders for the CX area map & minimap (`managed/Services/Map/`):
//! - Hooks: `GuiInGameToggleMap` (direct), `GuiInGamePopUpGuiPanel` /
//!   `GuiInGameDisableGuiPanel` / `GuiInGameEnableGuiPanel` / `StartLoadBar` / `InvCloseForLevelup` (chained).
//! - Wire senders (exact vanilla `CNWMessage` packing, preserving full untruncated pin text for
//!   legacy servers that use map pins as free-text input): pin add (`0x20/0x02`), pin change (`0x20/0x05`),
//!   pin remove (`0x20/0x03`), DM GotoPoint (`0x1f/0x50`) & GotoPointAllPlayers (`0x1f/0x83`).

use alloc::vec::Vec;
use core::ffi::c_void;
use core::sync::atomic::{AtomicPtr, Ordering};

use crate::engine::builds;
use crate::engine::client_api;
use crate::engine::engine_gen::{LayoutId, SymId, fns, views};
use crate::runtime::knobs::KnobRef;
use crate::platform::native::OwnedExoString;
use crate::runtime::service::HostContext;
use crate::services::{live_exo_app, live_internal, read_slot, read_trampoline, require_classes, require_syms, store_opt_fn, store_trampoline};
use crate::engine::symbols;

/// Engine panel constant for the area map / minimap (`GUI_PANEL_MINIMAP = 2`).
pub const GUI_PANEL_MINIMAP: i32 = 2;
/// Engine `OBJECT_INVALID` sentinel.
pub const OBJECT_INVALID: u32 = 0x7F00_0000;

/// Wire opcodes matching `CNWCMessage::SendPlayerToServerMapPin_*` and `DungeonMaster_GotoPoint*`.
pub const MSG_MAJOR_MAP_PIN: u8 = 0x20;
pub const MSG_MINOR_PIN_ADD: u8 = 0x02;
pub const MSG_MINOR_PIN_REMOVE: u8 = 0x03;
pub const MSG_MINOR_PIN_CHANGE: u8 = 0x05;

pub const MSG_MAJOR_DM: u8 = 0x1F;
pub const MSG_MINOR_DM_GOTO_POINT: u8 = 0x50;
pub const MSG_MINOR_DM_GOTO_POINT_ALL: u8 = 0x83;

const CHAIN_PRIORITY: i32 = 20;

pub type VoidCb = unsafe extern "C" fn();
pub type PanelDisabledCb = unsafe extern "C" fn(gui: isize, target: u32, disabled: u8);

/// C ABI callback table registered by `MapNative.Attach`.
#[repr(C)]
#[derive(Copy, Clone, Default)]
pub struct MapCallbacks {
    pub on_toggle: usize,
    pub on_popup: usize,
    pub on_panel_disabled: usize,
    pub on_close_modals: usize,
    pub on_area_transition: usize,
}

static K_ENABLED: KnobRef = KnobRef::new(b"map.enabled");

static APP_MGR_SYM: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

static TOGGLE_ORIG: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static POPUP_SLOT: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static DISABLE_SLOT: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static ENABLE_SLOT: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static CLOSE_LEVELUP_SLOT: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static LOAD_BAR_SLOT: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

static CB_TOGGLE: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static CB_POPUP: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static CB_PANEL_DISABLED: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static CB_CLOSE_MODALS: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static CB_AREA_TRANSITION: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

const REQUIRED_SYMS: &[SymId] = &[
    SymId::GuiInGameToggleMap,
    SymId::AppManager,
    SymId::NotifyServerGuiEvent,
    SymId::SendPlayerToServerMessage,
    SymId::MsgCreateWriteMessage,
    SymId::MsgWriteFloat,
    SymId::MsgWriteInt,
    SymId::MsgWriteCExoString,
    SymId::MsgGetWriteMessage,
    SymId::ExoStringInit,
    SymId::ExoStringDtor,
];

const REQUIRED_CLASSES: &[&str] = &[
    "CNWCArea",
    "CNWTile",
    "CNWTileData",
    "CNWCMapPin",
    "CGuiInGame",
    "CPanelPartyMember",
];

#[inline]
unsafe fn addr_to_opt_fn<T: Copy>(addr: usize) -> Option<T> {
    if addr == 0 || core::mem::size_of::<T>() != core::mem::size_of::<usize>() {
        None
    } else {
        let p = core::ptr::with_exposed_provenance::<()>(addr);
        Some(unsafe { core::mem::transmute_copy::<*const (), T>(&p) })
    }
}

#[inline]
fn ensure_app_mgr_sym() -> isize {
    let cur = APP_MGR_SYM.load(Ordering::Acquire);
    if !cur.is_null() {
        return cur as usize as isize;
    }
    let sym = symbols::resolve_sym(SymId::AppManager);
    if sym > 0 {
        APP_MGR_SYM.store(
            core::ptr::with_exposed_provenance_mut(sym as usize),
            Ordering::Release,
        );
    }
    sym
}

/// Live `CNWCMessage*` via `CClientExoApp::GetNWCMessage`, falling back to `client_api::live_message`.
fn live_nwc_message() -> isize {
    ensure_app_mgr_sym();
    let app = unsafe { live_exo_app(&APP_MGR_SYM) };
    if app != 0 {
        if let Some(m) = unsafe { views::CClientExoApp::new(app).get_nwc_message() } {
            if m != 0 {
                return m;
            }
        }
    }
    client_api::live_message() as usize as isize
}

/// Install the map hooks and register managed callbacks.
pub fn attach(ctx: &mut HostContext<'_>, cbs: MapCallbacks) -> bool {
    store_opt_fn(&CB_TOGGLE, unsafe { addr_to_opt_fn::<VoidCb>(cbs.on_toggle) });
    store_opt_fn(&CB_POPUP, unsafe { addr_to_opt_fn::<VoidCb>(cbs.on_popup) });
    store_opt_fn(&CB_PANEL_DISABLED, unsafe {
        addr_to_opt_fn::<PanelDisabledCb>(cbs.on_panel_disabled)
    });
    store_opt_fn(&CB_CLOSE_MODALS, unsafe {
        addr_to_opt_fn::<VoidCb>(cbs.on_close_modals)
    });
    store_opt_fn(&CB_AREA_TRANSITION, unsafe {
        addr_to_opt_fn::<VoidCb>(cbs.on_area_transition)
    });

    if !require_syms(ctx, REQUIRED_SYMS, "MapService") {
        return false;
    }
    if !require_classes(ctx, REQUIRED_CLASSES, "MapService") {
        return false;
    }

    let app_mgr = ctx.symbols.resolve(ctx.builds, SymId::AppManager);
    if app_mgr > 0 {
        APP_MGR_SYM.store(
            core::ptr::with_exposed_provenance_mut(app_mgr as usize),
            Ordering::Release,
        );
    }

    let orig = ctx.hooks.install_sym(
        SymId::GuiInGameToggleMap,
        on_toggle_map as *const () as usize as isize,
    );
    if !store_trampoline(&TOGGLE_ORIG, orig) {
        ctx.log
            .always("MapService: GuiInGameToggleMap hook refused -- stock area map runs");
        return false;
    }

    if ctx.symbols.resolve(ctx.builds, SymId::GuiInGamePopUpGuiPanel) > 0 {
        let slot = ctx.hooks.chain_sym(
            SymId::GuiInGamePopUpGuiPanel,
            on_popup_gui_panel as *const () as usize as isize,
            CHAIN_PRIORITY,
        );
        if slot.is_null() {
            ctx.log.always("MapService: GuiInGamePopUpGuiPanel chain refused");
        }
        POPUP_SLOT.store(slot.cast(), Ordering::Release);
    }

    if ctx.symbols.resolve(ctx.builds, SymId::GuiInGameDisableGuiPanel) > 0 {
        let slot = ctx.hooks.chain_sym(
            SymId::GuiInGameDisableGuiPanel,
            on_disable_gui_panel as *const () as usize as isize,
            CHAIN_PRIORITY,
        );
        if slot.is_null() {
            ctx.log.always("MapService: GuiInGameDisableGuiPanel chain refused");
        }
        DISABLE_SLOT.store(slot.cast(), Ordering::Release);
    }

    if ctx.symbols.resolve(ctx.builds, SymId::GuiInGameEnableGuiPanel) > 0 {
        let slot = ctx.hooks.chain_sym(
            SymId::GuiInGameEnableGuiPanel,
            on_enable_gui_panel as *const () as usize as isize,
            CHAIN_PRIORITY,
        );
        if slot.is_null() {
            ctx.log.always("MapService: GuiInGameEnableGuiPanel chain refused");
        }
        ENABLE_SLOT.store(slot.cast(), Ordering::Release);
    }

    if ctx.symbols.resolve(ctx.builds, SymId::InvCloseForLevelup) > 0 {
        let slot = ctx.hooks.chain_sym(
            SymId::InvCloseForLevelup,
            on_close_for_levelup as *const () as usize as isize,
            CHAIN_PRIORITY,
        );
        if slot.is_null() {
            ctx.log.always("MapService: InvCloseForLevelup chain refused");
        }
        CLOSE_LEVELUP_SLOT.store(slot.cast(), Ordering::Release);
    }

    if ctx.symbols.resolve(ctx.builds, SymId::StartLoadBar) > 0 {
        let slot = ctx.hooks.chain_sym(
            SymId::StartLoadBar,
            on_load_bar as *const () as usize as isize,
            CHAIN_PRIORITY,
        );
        if slot.is_null() {
            ctx.log.always("MapService: StartLoadBar chain refused");
        }
        LOAD_BAR_SLOT.store(slot.cast(), Ordering::Release);
    }

    true
}

/// Invoke the original `CGuiInGame::ToggleMap` trampoline.
pub fn call_orig_toggle(gui: isize) {
    if gui == 0 {
        return;
    }
    if let Some(orig) = unsafe { read_trampoline::<fns::GuiInGameToggleMapFn>(&TOGGLE_ORIG) } {
        unsafe { orig(gui) };
    }
}

/// Deactivate the stock `CPanelAreaMap` if it was open when CX Map turned on.
pub fn close_stock_map_if_open(gui: isize) {
    if gui == 0 {
        return;
    }
    let panel = unsafe { views::CGuiInGame::new(gui).area_map() };
    if panel.is_null() {
        return;
    }
    let state = unsafe { panel.state() };
    if (state & 1) != 0 {
        let _ = unsafe { panel.gui_panel_deactivate(0) };
    }
}

/// Forward a vanilla `CGuiInGame::NotifyServerAboutGuiEvent` notification (events 7, 8, 9, 14).
pub fn notify_gui_event(gui: isize, event_type: i32, integer: i32, oid: u32) -> bool {
    if gui == 0 {
        return false;
    }
    let Some(notify) = fns::notify_server_gui_event() else {
        return false;
    };
    let zero_vec = [0.0f32; 3];
    unsafe {
        notify(
            gui,
            event_type,
            integer,
            oid,
            zero_vec.as_ptr() as usize as isize,
        )
    };
    true
}

/// Write a `CExoString` onto `CNWMessage` using the exact OS ABI (Win64 callee destroys its copy).
unsafe fn write_exo_string_to_msg(
    write_exo: fns::MsgWriteCExoStringFn,
    msg: isize,
    raw_bytes: &[u8],
) {
    let exo = OwnedExoString::new_raw(raw_bytes);
    unsafe { write_exo(msg, exo.as_isize(), 32) };
    #[cfg(target_os = "windows")]
    exo.drop_shell_only();
    #[cfg(not(target_os = "windows"))]
    drop(exo);
}

/// Pack and send `SendPlayerToServerMapPin_Add` (major `0x20`, minor `0x02`).
/// Does NOT fabricate a local pin: waits for the server's `0x20/0x04` reference echo, preserving
/// legacy servers that consume map-pin input without creating a persistent pin.
pub fn send_pin_add(x: f32, y: f32, z: f32, raw_bytes: &[u8]) -> bool {
    let msg = live_nwc_message();
    if msg == 0 {
        return false;
    }
    let (Some(create), Some(w_f32), Some(w_exo), Some(get_buf), Some(send)) = (
        fns::msg_create_write_message(),
        fns::msg_write_float(),
        fns::msg_write_c_exo_string(),
        fns::msg_get_write_message(),
        fns::send_player_to_server_message(),
    ) else {
        return false;
    };

    let init_len = (raw_bytes.len().min(u32::MAX as usize - 16) as u32).saturating_add(16);
    unsafe {
        create(msg, init_len, u32::MAX, 1);
        w_f32(msg, x, 1.0, 32);
        w_f32(msg, y, 1.0, 32);
        w_f32(msg, z, 1.0, 32);
        write_exo_string_to_msg(w_exo, msg, raw_bytes);
        let mut buf: *mut u8 = core::ptr::null_mut();
        let mut sz: u32 = 0;
        if get_buf(
            msg,
            (&raw mut buf) as usize as isize,
            (&raw mut sz) as usize as isize,
        ) != 0
            && !buf.is_null()
        {
            return send(msg, MSG_MAJOR_MAP_PIN, MSG_MINOR_PIN_ADD, buf, sz) != 0;
        }
    }
    false
}

/// Pack and send `SendPlayerToServerMapPin_Change` (major `0x20`, minor `0x05`).
pub fn send_pin_change(x: f32, y: f32, z: f32, raw_bytes: &[u8], pin_id: u32) -> bool {
    let msg = live_nwc_message();
    if msg == 0 {
        return false;
    }
    let (Some(create), Some(w_f32), Some(w_exo), Some(w_int), Some(get_buf), Some(send)) = (
        fns::msg_create_write_message(),
        fns::msg_write_float(),
        fns::msg_write_c_exo_string(),
        fns::msg_write_int(),
        fns::msg_get_write_message(),
        fns::send_player_to_server_message(),
    ) else {
        return false;
    };

    let init_len = (raw_bytes.len().min(u32::MAX as usize - 20) as u32).saturating_add(20);
    unsafe {
        create(msg, init_len, u32::MAX, 1);
        w_f32(msg, x, 1.0, 32);
        w_f32(msg, y, 1.0, 32);
        w_f32(msg, z, 1.0, 32);
        write_exo_string_to_msg(w_exo, msg, raw_bytes);
        w_int(msg, pin_id as i32, 32);
        let mut buf: *mut u8 = core::ptr::null_mut();
        let mut sz: u32 = 0;
        if get_buf(
            msg,
            (&raw mut buf) as usize as isize,
            (&raw mut sz) as usize as isize,
        ) != 0
            && !buf.is_null()
        {
            return send(msg, MSG_MAJOR_MAP_PIN, MSG_MINOR_PIN_CHANGE, buf, sz) != 0;
        }
    }
    false
}

/// Pack and send `SendPlayerToServerMapPin_Remove` (major `0x20`, minor `0x03`).
pub fn send_pin_remove(pin_id: u32) -> bool {
    let msg = live_nwc_message();
    if msg == 0 {
        return false;
    }
    let (Some(create), Some(w_int), Some(get_buf), Some(send)) = (
        fns::msg_create_write_message(),
        fns::msg_write_int(),
        fns::msg_get_write_message(),
        fns::send_player_to_server_message(),
    ) else {
        return false;
    };

    unsafe {
        create(msg, 4, u32::MAX, 1);
        w_int(msg, pin_id as i32, 32);
        let mut buf: *mut u8 = core::ptr::null_mut();
        let mut sz: u32 = 0;
        if get_buf(
            msg,
            (&raw mut buf) as usize as isize,
            (&raw mut sz) as usize as isize,
        ) != 0
            && !buf.is_null()
        {
            return send(msg, MSG_MAJOR_MAP_PIN, MSG_MINOR_PIN_REMOVE, buf, sz) != 0;
        }
    }
    false
}

/// Find a live player `CNWCMapPin` in the current area by `pin_id` and update its world position
/// and note text in place (destroying the prior `CExoString` first so nothing leaks, matching
/// `CPanelAreaMap::HandlePinTextPanelClose` after sending `0x20/0x05`).
pub fn local_update_pin(pin_id: u32, x: f32, y: f32, z: f32, raw_bytes: &[u8]) -> bool {
    ensure_app_mgr_sym();
    let app = unsafe { live_exo_app(&APP_MGR_SYM) };
    if app == 0 {
        return false;
    }
    let Some(module) = (unsafe { views::CClientExoApp::new(app).get_module() }) else {
        return false;
    };
    if module.is_null() {
        return false;
    }
    let area = unsafe { module.current_area() };
    if area.is_null() {
        return false;
    }
    let count = (unsafe { area.map_pin_count() }).clamp(0, 512) as usize;
    let list_ptr = unsafe { area.map_pins() };
    if list_ptr == 0 || count == 0 {
        return false;
    }
    let arr = list_ptr as *const isize;
    let mut found = 0isize;
    for i in 0..count {
        let p = unsafe { core::ptr::read_unaligned(arr.add(i)) };
        if p == 0 {
            continue;
        }
        let pin = views::CNWCMapPin::new(p);
        if unsafe { pin.enabled() } != 0 && unsafe { pin.is_player() } != 0 && unsafe { pin.id() } == pin_id {
            found = p;
            break;
        }
    }
    if found == 0 {
        return false;
    }
    let Some(init_fn) = fns::exo_string_init() else {
        return false;
    };
    let obj_off = builds::offset(LayoutId::MapPinAsObject);
    let pos_off = builds::offset(LayoutId::ObjPosition);
    let note_off = builds::offset(LayoutId::MapPinNote);
    if obj_off < 0 || pos_off < 0 || note_off < 0 {
        return false;
    }
    let mut nul = Vec::with_capacity(raw_bytes.len() + 1);
    nul.extend_from_slice(raw_bytes);
    nul.push(0);
    unsafe {
        let pos_p = (found + obj_off + pos_off) as *mut f32;
        core::ptr::write_unaligned(pos_p, x);
        core::ptr::write_unaligned(pos_p.add(1), y);
        core::ptr::write_unaligned(pos_p.add(2), z);
        let note_addr = found + note_off;
        crate::platform::native::destroy_exo_string(note_addr as *mut c_void);
        init_fn(note_addr, nul.as_ptr().cast_mut(), raw_bytes.len() as u32);
    }
    true
}

/// Remove a client-side `CNWCMapPin` from `CNWCArea` by `pin_id`.
pub fn local_remove_pin(area_ptr: isize, pin_id: u32) -> bool {
    if area_ptr == 0 {
        return false;
    }
    let Some(rem) = fns::area_remove_map_pin() else {
        return false;
    };
    unsafe { rem(area_ptr, pin_id) };
    true
}

/// Check whether the current player is a Dungeon Master permitted to map-jump
/// (exact parity with `CPanelAreaMap::HandleLMouseDown`: `GetGameMasterPermision != 0`
/// and player associate type is `0` or `8`).
pub fn can_dm_jump() -> bool {
    ensure_app_mgr_sym();
    let intern = unsafe { live_internal(&APP_MGR_SYM) };
    if intern.is_null() {
        return false;
    }
    let net = unsafe { intern.net_layer() };
    if net.is_null() {
        return false;
    }
    let gm = unsafe { net.net_layer_get_game_master_permision() }.unwrap_or(0);
    if gm == 0 {
        return false;
    }
    let app = unsafe { live_exo_app(&APP_MGR_SYM) };
    if app == 0 {
        return false;
    }
    let pc_id = unsafe { intern.player_creature_id() };
    if pc_id == 0 || pc_id == OBJECT_INVALID {
        return true; // DM avatar may not have a standard creature OID in all states
    }
    let Some(obj) = (unsafe { views::CClientExoApp::new(app).get_game_object(pc_id) }) else {
        return true;
    };
    if obj.is_null() || unsafe { obj.r#type() } != 5 {
        return true;
    }
    let assoc = unsafe { views::CNWCCreature::new(obj.ptr).is_associate() };
    assoc == 0 || assoc == 8
}

/// Pack and send `SendPlayerToServerDungeonMaster_GotoPoint` (`0x1f/0x50`) or
/// `GotoPointAllPlayers` (`0x1f/0x83`).
pub fn send_dm_goto(area_id: u32, x: f32, y: f32, z: f32, all_players: bool) -> bool {
    if !can_dm_jump() || area_id == 0 || area_id == OBJECT_INVALID {
        return false;
    }
    let msg = live_nwc_message();
    if msg == 0 {
        return false;
    }
    let (Some(create), Some(w_oid), Some(w_f32), Some(get_buf), Some(send)) = (
        fns::msg_create_write_message(),
        fns::msg_write_object_id_client(),
        fns::msg_write_float(),
        fns::msg_get_write_message(),
        fns::send_player_to_server_message(),
    ) else {
        return false;
    };

    unsafe {
        create(msg, 16, u32::MAX, 1);
        w_oid(msg, area_id);
        w_f32(msg, x, 1.0, 32);
        w_f32(msg, y, 1.0, 32);
        w_f32(msg, z, 1.0, 32);
        let mut buf: *mut u8 = core::ptr::null_mut();
        let mut sz: u32 = 0;
        if get_buf(
            msg,
            (&raw mut buf) as usize as isize,
            (&raw mut sz) as usize as isize,
        ) != 0
            && !buf.is_null()
        {
            let minor = if all_players {
                MSG_MINOR_DM_GOTO_POINT_ALL
            } else {
                MSG_MINOR_DM_GOTO_POINT
            };
            return send(msg, MSG_MAJOR_DM, minor, buf, sz) != 0;
        }
    }
    false
}

/// Walk the player character toward world point `(x, y, z)` via `WalkPlayerToPoint`.
pub fn walk_to_point(x: f32, y: f32, z: f32) -> bool {
    ensure_app_mgr_sym();
    let app = unsafe { live_exo_app(&APP_MGR_SYM) };
    if app == 0 {
        return false;
    }
    crate::services::camera::mouse_look::walk_past_action_camera(app, x, y, z, 1, OBJECT_INVALID, 0) != 0
}

// ---- hook trampolines ----

unsafe extern "C" fn on_toggle_map(gui: isize) {
    if K_ENABLED.bool_or(false) {
        if let Some(cb) = unsafe { read_trampoline::<VoidCb>(&CB_TOGGLE) } {
            unsafe { cb() };
        }
        return;
    }
    if let Some(orig) = unsafe { read_trampoline::<fns::GuiInGameToggleMapFn>(&TOGGLE_ORIG) } {
        unsafe { orig(gui) };
    }
}

unsafe extern "C" fn on_popup_gui_panel(gui: isize, panel: i32) {
    if panel == GUI_PANEL_MINIMAP && K_ENABLED.bool_or(false) {
        if let Some(cb) = unsafe { read_trampoline::<VoidCb>(&CB_POPUP) } {
            unsafe { cb() };
        }
        return;
    }
    if let Some(next) = unsafe { read_slot::<fns::GuiInGamePopUpGuiPanelFn>(&POPUP_SLOT) } {
        unsafe { next(gui, panel) };
    }
}

unsafe extern "C" fn on_disable_gui_panel(gui: isize, panel: i32, target: u32) {
    if let Some(next) = unsafe { read_slot::<fns::GuiInGameDisableGuiPanelFn>(&DISABLE_SLOT) } {
        unsafe { next(gui, panel, target) };
    }
    if panel == GUI_PANEL_MINIMAP {
        if let Some(cb) = unsafe { read_trampoline::<PanelDisabledCb>(&CB_PANEL_DISABLED) } {
            unsafe { cb(gui, target, 1) };
        }
    }
}

unsafe extern "C" fn on_enable_gui_panel(gui: isize, panel: i32, clear: i32, target: u32) {
    if let Some(next) = unsafe { read_slot::<fns::GuiInGameEnableGuiPanelFn>(&ENABLE_SLOT) } {
        unsafe { next(gui, panel, clear, target) };
    }
    if panel == GUI_PANEL_MINIMAP && clear != 0 {
        if let Some(cb) = unsafe { read_trampoline::<PanelDisabledCb>(&CB_PANEL_DISABLED) } {
            unsafe { cb(gui, target, 0) };
        }
    }
}

unsafe extern "C" fn on_close_for_levelup(gui: isize) {
    if let Some(cb) = unsafe { read_trampoline::<VoidCb>(&CB_CLOSE_MODALS) } {
        unsafe { cb() };
    }
    if let Some(next) = unsafe { read_slot::<fns::InvCloseForLevelupFn>(&CLOSE_LEVELUP_SLOT) } {
        unsafe { next(gui) };
    }
}

unsafe extern "C" fn on_load_bar(gui: isize, state: i32, label: isize, rebuild: i32) -> isize {
    if let Some(cb) = unsafe { read_trampoline::<VoidCb>(&CB_AREA_TRANSITION) } {
        unsafe { cb() };
    }
    if let Some(next) = unsafe { read_slot::<fns::StartLoadBarFn>(&LOAD_BAR_SLOT) } {
        unsafe { next(gui, state, label, rebuild) }
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::sync::atomic::{AtomicIsize, AtomicU32};

    static LAST_GUI: AtomicIsize = AtomicIsize::new(0);
    static LAST_PANEL: AtomicU32 = AtomicU32::new(0);
    static DISABLED_EVENTS: AtomicU32 = AtomicU32::new(0);

    unsafe extern "C" fn fake_toggle_orig(gui: isize) {
        LAST_GUI.store(gui, Ordering::Relaxed);
    }

    unsafe extern "C" fn fake_popup_orig(_gui: isize, panel: i32) {
        LAST_PANEL.store(panel as u32, Ordering::Relaxed);
    }

    unsafe extern "C" fn fake_disabled_cb(_gui: isize, target: u32, disabled: u8) {
        DISABLED_EVENTS.store((target & 0xFFFF) | ((disabled as u32) << 16), Ordering::Relaxed);
    }

    #[test]
    fn toggle_popup_and_disable_dispatch_cleanly() {
        LAST_GUI.store(0, Ordering::Relaxed);
        LAST_PANEL.store(0, Ordering::Relaxed);
        DISABLED_EVENTS.store(0, Ordering::Relaxed);
        let mut popup_slot_val: isize = fake_popup_orig as *const () as usize as isize;
        store_opt_fn(&TOGGLE_ORIG, Some(fake_toggle_orig as fns::GuiInGameToggleMapFn));
        POPUP_SLOT.store((&raw mut popup_slot_val).cast(), Ordering::Release);
        store_opt_fn(&CB_PANEL_DISABLED, Some(fake_disabled_cb as PanelDisabledCb));
        DISABLE_SLOT.store(core::ptr::null_mut(), Ordering::Release);
        ENABLE_SLOT.store(core::ptr::null_mut(), Ordering::Release);

        // Knob defaults to false -> forwards to original toggle/popup trampolines
        unsafe { on_toggle_map(0x2222) };
        assert_eq!(LAST_GUI.load(Ordering::Relaxed), 0x2222);

        unsafe { on_popup_gui_panel(0x2222, GUI_PANEL_MINIMAP) };
        assert_eq!(LAST_PANEL.load(Ordering::Relaxed), GUI_PANEL_MINIMAP as u32);

        // Panel 2 disable/enable notifies managed callback; other panels ignored
        unsafe { on_disable_gui_panel(0x1, 4, 0x1234) };
        assert_eq!(DISABLED_EVENTS.load(Ordering::Relaxed), 0);

        unsafe { on_disable_gui_panel(0x1, GUI_PANEL_MINIMAP, 0x0055) };
        assert_eq!(DISABLED_EVENTS.load(Ordering::Relaxed), 0x0001_0055);

        unsafe { on_enable_gui_panel(0x1, GUI_PANEL_MINIMAP, 0, 0x0055) };
        assert_eq!(DISABLED_EVENTS.load(Ordering::Relaxed), 0x0001_0055);

        unsafe { on_enable_gui_panel(0x1, GUI_PANEL_MINIMAP, 1, 0x0055) };
        assert_eq!(DISABLED_EVENTS.load(Ordering::Relaxed), 0x0000_0055);

        // Null gui guard on notify_gui_event
        assert!(!notify_gui_event(0, 8, 0, OBJECT_INVALID));

        TOGGLE_ORIG.store(core::ptr::null_mut(), Ordering::Release);
        POPUP_SLOT.store(core::ptr::null_mut(), Ordering::Release);
        CB_PANEL_DISABLED.store(core::ptr::null_mut(), Ordering::Release);
    }
}
