//! Pure-Rust engine hooks for `managed/Services/Spellbook/SpellbookNative.cs`:
//! - `SymId::ToggleSpellBook` (direct install)
//! - `SymId::InvCloseForLevelup` (priority 20 chain)
//! - `SymId::StartLoadBar` (priority 20 chain)

use core::ffi::c_void;
use core::sync::atomic::{AtomicPtr, Ordering};

use crate::engine::engine_gen::SymId;
use crate::engine::engine_gen::fns::{InvCloseForLevelupFn, StartLoadBarFn, ToggleSpellBookFn};
use crate::runtime::knobs::KnobRef;
use crate::runtime::service::HostContext;
use crate::services::{read_slot, read_trampoline, store_opt_fn, store_trampoline};

pub type VoidCb = unsafe extern "C" fn();

const CHAIN_PRIORITY: i32 = 20;

/// `SpellbookKnobs.Enabled` defaults to `false`.
static K_ENABLED: KnobRef = KnobRef::new(b"spellbook.enabled");

static TOGGLE_ORIG: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static CLOSE_LEVELUP_SLOT: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static LOAD_BAR_SLOT: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

static ON_TOGGLE_CB: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static ON_CLOSE_MODALS_CB: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static ON_AREA_TRANSITION_CB: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

/// Install `ToggleSpellBook` and optionally chain `InvCloseForLevelup` and `StartLoadBar`.
pub fn attach(
    ctx: &mut HostContext<'_>,
    on_toggle_cb: Option<VoidCb>,
    on_close_modals_cb: Option<VoidCb>,
    on_area_transition_cb: Option<VoidCb>,
) -> bool {
    store_opt_fn(&ON_TOGGLE_CB, on_toggle_cb);
    store_opt_fn(&ON_CLOSE_MODALS_CB, on_close_modals_cb);
    store_opt_fn(&ON_AREA_TRANSITION_CB, on_area_transition_cb);

    let orig = ctx.hooks.install_sym(
        SymId::ToggleSpellBook,
        on_toggle_spellbook as *const () as usize as isize,
    );
    if !store_trampoline(&TOGGLE_ORIG, orig) {
        ctx.log
            .always("SpellbookService: ToggleSpellBook hook refused -- stock spellbook runs");
        return false;
    }

    if ctx.symbols.resolve(ctx.builds, SymId::InvCloseForLevelup) > 0 {
        let slot = ctx.hooks.chain_sym(
            SymId::InvCloseForLevelup,
            on_close_for_levelup as *const () as usize as isize,
            CHAIN_PRIORITY,
        );
        CLOSE_LEVELUP_SLOT.store(slot.cast(), Ordering::Release);
    }
    if ctx.symbols.resolve(ctx.builds, SymId::StartLoadBar) > 0 {
        let slot = ctx.hooks.chain_sym(
            SymId::StartLoadBar,
            on_load_bar as *const () as usize as isize,
            CHAIN_PRIORITY,
        );
        LOAD_BAR_SLOT.store(slot.cast(), Ordering::Release);
    }
    true
}

/// Invoke the original `CGuiInGame::ToggleSpellBook` trampoline directly (used to close stock UI).
pub fn call_orig_toggle(gui: isize) {
    if gui == 0 {
        return;
    }
    if let Some(orig) = unsafe { read_trampoline::<ToggleSpellBookFn>(&TOGGLE_ORIG) } {
        unsafe { orig(gui) };
    }
}

unsafe extern "C" fn on_toggle_spellbook(gui: isize) {
    if K_ENABLED.bool_or(false) {
        if let Some(cb) = unsafe { read_trampoline::<VoidCb>(&ON_TOGGLE_CB) } {
            unsafe { cb() };
        }
        return;
    }
    if let Some(orig) = unsafe { read_trampoline::<ToggleSpellBookFn>(&TOGGLE_ORIG) } {
        unsafe { orig(gui) };
    }
}

unsafe extern "C" fn on_close_for_levelup(gui: isize) {
    if let Some(cb) = unsafe { read_trampoline::<VoidCb>(&ON_CLOSE_MODALS_CB) } {
        unsafe { cb() };
    }
    if let Some(next) = unsafe { read_slot::<InvCloseForLevelupFn>(&CLOSE_LEVELUP_SLOT) } {
        unsafe { next(gui) };
    }
}

unsafe extern "C" fn on_load_bar(gui: isize, a: i32, label: isize, show: i32) -> isize {
    if let Some(cb) = unsafe { read_trampoline::<VoidCb>(&ON_AREA_TRANSITION_CB) } {
        unsafe { cb() };
    }
    if let Some(next) = unsafe { read_slot::<StartLoadBarFn>(&LOAD_BAR_SLOT) } {
        unsafe { next(gui, a, label, show) }
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::sync::atomic::AtomicIsize;

    static LAST_GUI: AtomicIsize = AtomicIsize::new(0);
    static CB_HITS: AtomicIsize = AtomicIsize::new(0);

    unsafe extern "C" fn fake_toggle_orig(gui: isize) {
        LAST_GUI.store(gui, Ordering::Relaxed);
    }

    unsafe extern "C" fn fake_void_cb() {
        CB_HITS.fetch_add(1, Ordering::Relaxed);
    }

    #[test]
    fn toggle_and_chain_callbacks_dispatch_cleanly() {
        LAST_GUI.store(0, Ordering::Relaxed);
        CB_HITS.store(0, Ordering::Relaxed);
        store_opt_fn(&TOGGLE_ORIG, Some(fake_toggle_orig as ToggleSpellBookFn));
        store_opt_fn(&ON_TOGGLE_CB, Some(fake_void_cb as VoidCb));
        store_opt_fn(&ON_CLOSE_MODALS_CB, Some(fake_void_cb as VoidCb));
        store_opt_fn(&ON_AREA_TRANSITION_CB, Some(fake_void_cb as VoidCb));

        // Default knob is false -> calls original trampoline
        unsafe { on_toggle_spellbook(0x1234) };
        assert_eq!(LAST_GUI.load(Ordering::Relaxed), 0x1234);

        call_orig_toggle(0x5678);
        assert_eq!(LAST_GUI.load(Ordering::Relaxed), 0x5678);
        call_orig_toggle(0);
        assert_eq!(LAST_GUI.load(Ordering::Relaxed), 0x5678);

        // Chained callbacks fire even when chain slot is null
        CLOSE_LEVELUP_SLOT.store(core::ptr::null_mut(), Ordering::Release);
        LOAD_BAR_SLOT.store(core::ptr::null_mut(), Ordering::Release);
        unsafe { on_close_for_levelup(0x11) };
        assert_eq!(unsafe { on_load_bar(0x11, 1, 0, 1) }, 0);
        assert_eq!(CB_HITS.load(Ordering::Relaxed), 2);

        TOGGLE_ORIG.store(core::ptr::null_mut(), Ordering::Release);
        ON_TOGGLE_CB.store(core::ptr::null_mut(), Ordering::Release);
        ON_CLOSE_MODALS_CB.store(core::ptr::null_mut(), Ordering::Release);
        ON_AREA_TRANSITION_CB.store(core::ptr::null_mut(), Ordering::Release);
    }
}
