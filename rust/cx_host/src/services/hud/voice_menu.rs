//! Pure-Rust hook owner for the voice command menu (`managed/Services/Chat/VoiceMenu.cs`).
//!
//! Hooks `CQuickChat::Activate` and `CQuickChat::UnHide` so the stock quick-chat panel is hidden
//! whenever the engine opens or unhides it, while clearing the panel's hidden bit so `UnHide`
//! never mistakes our hide for a toggled-off menu. With the chatbox off the stock panel runs untouched.

use core::ffi::c_void;
use core::sync::atomic::{AtomicIsize, AtomicPtr, Ordering};

use crate::engine::engine_gen::views::CQuickChat;
use crate::engine::engine_gen::{SymId, fns};
use crate::runtime::service::HostContext;
use crate::services::{read_trampoline, require_classes, require_syms, store_opt_fn, store_trampoline};

/// `CGuiPanel::state` bits (`managed/Framework/EngineLayout.cs`).
const PANEL_BIT_ACTIVE: u32 = 1;
const PANEL_BIT_HIDDEN: u32 = 2;

/// Optional managed notification invoked when `opened(qc)` hides an active panel.
pub type OpenedCb = unsafe extern "C" fn(qc: isize);

static ACTIVATE_ORIG: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static UNHIDE_ORIG: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static OPENED_CB: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static LIVE_QC: AtomicIsize = AtomicIsize::new(0);

const REQUIRED_SYMS: [SymId; 4] = [
    SymId::QuickChatActivate,
    SymId::QuickChatUnHide,
    SymId::QuickChatMouseSelect,
    SymId::GuiPanelHide,
];

const REQUIRED_CLASSES: [&str; 2] = ["CQuickChat", "CQuickChat_Category"];

unsafe extern "C" fn on_activate(self_ptr: isize) {
    if let Some(orig) = unsafe { read_trampoline::<fns::QuickChatActivateFn>(&ACTIVATE_ORIG) } {
        unsafe { orig(self_ptr) };
    }
    if super::chat::active() {
        opened(self_ptr);
    }
}

unsafe extern "C" fn on_un_hide(self_ptr: isize) {
    if let Some(orig) = unsafe { read_trampoline::<fns::QuickChatUnHideFn>(&UNHIDE_ORIG) } {
        unsafe { orig(self_ptr) };
    }
    if super::chat::active() {
        opened(self_ptr);
    }
}

/// Hide the stock quick-chat panel if active and clear its hidden bit.
pub fn opened(qc: isize) {
    if qc == 0 {
        return;
    }
    let panel = CQuickChat::new(qc).panel();
    let state = unsafe { panel.state() };
    if (state & PANEL_BIT_ACTIVE) == 0 {
        return;
    }
    LIVE_QC.store(qc, Ordering::Release);
    unsafe { panel.gui_panel_hide() };
    let after = unsafe { panel.state() };
    unsafe { panel.set_state(after & !PANEL_BIT_HIDDEN) };
    if let Some(cb) = unsafe { read_trampoline::<OpenedCb>(&OPENED_CB) } {
        unsafe { cb(qc) };
    }
}

/// Install `CQuickChat::Activate` and `CQuickChat::UnHide` hooks.
pub fn init(ctx: &mut HostContext<'_>, opened_cb: Option<OpenedCb>) -> bool {
    store_opt_fn(&OPENED_CB, opened_cb);
    if !require_syms(ctx, &REQUIRED_SYMS, "Voice command menu") {
        return false;
    }
    if !require_classes(ctx, &REQUIRED_CLASSES, "Voice command menu") {
        return false;
    }
    if !store_trampoline(
        &ACTIVATE_ORIG,
        ctx.hooks.install_sym(
            SymId::QuickChatActivate,
            on_activate as *const () as usize as isize,
        ),
    ) {
        return false;
    }
    let _ = store_trampoline(
        &UNHIDE_ORIG,
        ctx.hooks.install_sym(
            SymId::QuickChatUnHide,
            on_un_hide as *const () as usize as isize,
        ),
    );
    ctx.log
        .info("ChatService: the voice command menu draws in the chatbox while that is on; the stock panel then stays hidden");
    true
}

/// Most recently observed live `CQuickChat*` from the hooks.
pub fn current_qc() -> isize {
    LIVE_QC.load(Ordering::Acquire)
}

/// Clear stored `CQuickChat*` (self-check reset).
pub fn reset() {
    LIVE_QC.store(0, Ordering::Release);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opened_null_is_safe_and_noop() {
        reset();
        store_opt_fn::<OpenedCb>(&OPENED_CB, None);
        opened(0);
        assert_eq!(current_qc(), 0);
    }
}
