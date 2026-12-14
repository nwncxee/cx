//! Pure-Rust loading status bar hook (`managed/Services/Loading/LoadBarService.cs`, `LoadScreen.cs`).

use core::ffi::c_void;
use core::sync::atomic::{AtomicPtr, Ordering};

use cx_core::services::load_bar::LoadBarState;

use crate::engine::engine_gen::SymId;
use crate::engine::engine_gen::fns::StatusBarSetStatusFn;
use crate::runtime::service::{HostContext, RustService};
use crate::platform::sync::{LazyGlobal, SpinMutex};

pub type HoldHookedCb = unsafe extern "C" fn() -> u8;

static ORIG_SET_STATUS: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static APP_MANAGER_SYM: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static HOLD_HOOKED_CB: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static STATE: LazyGlobal<SpinMutex<LoadBarState>> = LazyGlobal::new();

#[inline]
fn state() -> &'static SpinMutex<LoadBarState> {
    STATE.get_or_init(|| SpinMutex::new(LoadBarState::new()))
}

pub fn set_hold_hooked_cb(cb: Option<HoldHookedCb>) {
    crate::services::store_opt_fn(&HOLD_HOOKED_CB, cb);
}

pub fn live_bar() -> isize {
    let internal = unsafe { crate::services::live_internal(&APP_MANAGER_SYM) };
    if internal.is_null() {
        return 0;
    }
    let panel = unsafe { internal.loadscreen() };
    if panel.is_null() {
        return 0;
    }
    panel.status_bar().ptr
}

pub fn orig_addr() -> isize {
    let p = ORIG_SET_STATUS.load(Ordering::Acquire);
    p as usize as isize
}

pub fn call_orig(bar: isize, percent: f32) {
    if let Some(orig) = unsafe { crate::services::read_trampoline::<StatusBarSetStatusFn>(&ORIG_SET_STATUS) } {
        unsafe { orig(bar, percent) };
    }
}

pub fn engine_status(bar: isize, percent: f32, hold_can_follow: bool) -> f32 {
    if bar == 0 {
        return percent;
    }
    let live = live_bar();
    if live == 0 || bar != live {
        return percent;
    }
    state()
        .lock()
        .engine_status(bar as usize, live as usize, percent, hold_can_follow)
}

pub fn bake_step(fraction: f32, skip_open: bool) -> f32 {
    let live = live_bar();
    let (pct, push) = state().lock().bake_step(live as usize, fraction, skip_open);
    if push {
        call_orig(live, pct);
    }
    state().lock().shown
}

pub fn end() {
    let live = live_bar();
    let fill = state().lock().end(live as usize);
    if fill {
        call_orig(live, 100.0);
    }
}

pub fn snapshot() -> LoadBarState {
    *state().lock()
}

unsafe extern "C" fn on_set_status(bar: isize, percent: f32) {
    let hold_can_follow = unsafe { crate::services::read_trampoline::<HoldHookedCb>(&HOLD_HOOKED_CB) }
        .is_some_and(|cb| unsafe { cb() } != 0);
    let out = engine_status(bar, percent, hold_can_follow);
    call_orig(bar, out);
}

pub struct LoadBarRustService {
    pub renderer_on: bool,
}

impl RustService for LoadBarRustService {
    fn name(&self) -> &'static str {
        "LoadBar"
    }

    fn initialize(&mut self, ctx: &mut HostContext<'_>) -> Result<(), &'static str> {
        let app_mgr = ctx.symbols.resolve(ctx.builds, SymId::AppManager);
        APP_MANAGER_SYM.store(
            core::ptr::with_exposed_provenance_mut(app_mgr as usize),
            Ordering::Release,
        );
        if !self.renderer_on {
            return Ok(());
        }
        match unsafe { ctx.hooks.install_status_bar_set_status(on_set_status) } {
            Some(orig) => {
                ORIG_SET_STATUS.store(orig as *const () as *mut c_void, Ordering::Release);
            }
            None => {
                ctx.log.always(
                    "LoadBar: CGuiStatusBar::SetStatus did not hook -- the load bar is the engine's alone and the bake hold shows no progress on it",
                );
            }
        }
        Ok(())
    }
}
