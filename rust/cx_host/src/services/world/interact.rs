//! Pure-Rust interact input/area-load hooks (`managed/Services/Interact/InteractService.cs`).
//!
//! Chains `WinMessageHandler` (priority 60, above TabTarget 50 and below MouseLook 100) and
//! `SendAreaLoaded` (priority 110, above TexStream 100), delegating to managed `InteractInput`.

use core::ffi::c_void;
use core::sync::atomic::{AtomicPtr, Ordering};

use crate::engine::engine_gen::{SymId, fns};
use crate::platform::sdl::{SDL_KEYDOWN, SDL_KEYUP, SdlRawEvent};
use crate::runtime::service::HostContext;
use crate::services::{read_slot, read_trampoline, store_opt_fn};

const REQUIRED_CLASSES: [&str; 21] = [
    "CNWCObject",
    "CNWCArea",
    "CNWCCreature",
    "CNWCPlaceable",
    "CNWCDoor",
    "CNWCTrigger",
    "CNWCItem",
    "CGameObject",
    "CClientExoAppInternal",
    "CNWCModule",
    "CClientExoApp",
    "CExoInput",
    "CExoInputInternal",
    "CExoInputDescLists",
    "CExoInputEventDesc",
    "CNWRules",
    "CTwoDimArrays",
    "CGuiInGame",
    "CPanelActionQueue",
    "CPanelActionQueueButton",
    "CExoLinkedListInternal",
];

pub type KeyDownCb = unsafe extern "C" fn(sym: i32, repeat: u8) -> u8;
pub type KeyUpCb = unsafe extern "C" fn(sym: i32);
pub type AreaLoadedCb = unsafe extern "C" fn();

static NEXT_WIN_MSG: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static NEXT_AREA_LOADED: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static KEY_DOWN_CB: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static KEY_UP_CB: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static AREA_LOADED_CB: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

#[repr(C)]
#[derive(Copy, Clone, Default)]
pub struct InteractInitResult {
    pub ready: u8,
    pub loaded_hooked: u8,
}

pub fn set_callbacks(
    key_down: Option<KeyDownCb>,
    key_up: Option<KeyUpCb>,
    area_loaded: Option<AreaLoadedCb>,
) {
    store_opt_fn(&KEY_DOWN_CB, key_down);
    store_opt_fn(&KEY_UP_CB, key_up);
    store_opt_fn(&AREA_LOADED_CB, area_loaded);
}

unsafe extern "C" fn on_win_message(ev: isize) -> i32 {
    if ev != 0 {
        let raw = SdlRawEvent::new(ev);
        let ty = unsafe { raw.ev_type() };
        if ty == SDL_KEYDOWN {
            if !crate::services::ui::ui_input::claimed(raw)
                && let Some(cb) = unsafe { read_trampoline::<KeyDownCb>(&KEY_DOWN_CB) }
                && unsafe { cb(raw.sym(), raw.repeat()) } != 0
            {
                return 0;
            }
        } else if ty == SDL_KEYUP
            && let Some(cb) = unsafe { read_trampoline::<KeyUpCb>(&KEY_UP_CB) }
        {
            unsafe { cb(raw.sym()) };
        }
    }
    if let Some(next) = unsafe { read_slot::<fns::WinMessageHandlerFn>(&NEXT_WIN_MSG) } {
        unsafe { next(ev) }
    } else {
        0
    }
}

unsafe extern "C" fn on_area_loaded(msg: isize) {
    if let Some(cb) = unsafe { read_trampoline::<AreaLoadedCb>(&AREA_LOADED_CB) } {
        unsafe { cb() };
    }
    if let Some(next) = unsafe { read_slot::<fns::SendAreaLoadedFn>(&NEXT_AREA_LOADED) } {
        unsafe { next(msg) };
    }
}

pub fn init(ctx: &mut HostContext<'_>) -> InteractInitResult {
    // Check required classes (omit synthetic `CExoLinkedListInternal` if not a LayoutMeta class).
    if !ctx.builds.require_classes(&REQUIRED_CLASSES[..20]) {
        return InteractInitResult::default();
    }
    if !crate::services::require_syms(
        ctx,
        &[
            SymId::WinMessageHandler,
            SymId::PerformDefaultActionOnObject,
            SymId::ClearLineOfSightOneWay,
            SymId::GetGameObject,
            SymId::GetModule,
            SymId::AppManager,
            SymId::WalkPlayerToPoint,
        ],
        "Interact",
    ) {
        return InteractInitResult::default();
    }
    let next = ctx.hooks.chain_sym(
        SymId::WinMessageHandler,
        on_win_message as *const () as usize as isize,
        60,
    );
    NEXT_WIN_MSG.store(next.cast::<c_void>(), Ordering::Release);
    if next.is_null() {
        ctx.log
            .info("Interact: standing down (the WinMessageHandler chain was refused)");
        return InteractInitResult::default();
    }
    let loaded = ctx.hooks.chain_sym(
        SymId::SendAreaLoaded,
        on_area_loaded as *const () as usize as isize,
        110,
    );
    NEXT_AREA_LOADED.store(loaded.cast::<c_void>(), Ordering::Release);
    let loaded_ok = !loaded.is_null();
    ctx.log.info(if loaded_ok {
        "Interact: ready; chained on WinMessageHandler and the AreaLoaded send"
    } else {
        "Interact: ready; chained on WinMessageHandler; the AreaLoaded send is unhooked, so a key held through a load acts on arrival"
    });
    InteractInitResult {
        ready: 1,
        loaded_hooked: u8::from(loaded_ok),
    }
}

pub fn reset_for_test() {
    NEXT_WIN_MSG.store(core::ptr::null_mut(), Ordering::Release);
    NEXT_AREA_LOADED.store(core::ptr::null_mut(), Ordering::Release);
    KEY_DOWN_CB.store(core::ptr::null_mut(), Ordering::Release);
    KEY_UP_CB.store(core::ptr::null_mut(), Ordering::Release);
    AREA_LOADED_CB.store(core::ptr::null_mut(), Ordering::Release);
}
