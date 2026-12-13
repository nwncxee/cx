//! Live pure-Rust `RustService` implementations bridged through `cx_ffi`.

use core::ffi::c_void;
use core::sync::atomic::{AtomicPtr, Ordering};

use crate::engine_gen::SymId;
use crate::engine_gen::views::{CClientExoApp, CClientExoAppInternal, CNWCModule};
use crate::service::HostContext;

pub mod anim_bridge;
pub mod area_settings;
pub mod camera;
pub mod camera_bridge;
pub mod camera_drive;
pub mod client_exit;
pub mod crash_report;
pub mod crossfade;
pub mod day_night;
pub mod draw_stats;
pub mod engine_zones;
pub mod frame_probe;
pub mod free_cam;
pub mod ghost_guard;
pub mod head_track;
pub mod hotkey_handshake;
pub mod hotkey_input;
pub mod hotkey_server_link;
pub mod interact;
pub mod light_trace;
pub mod load_bar;
pub mod map;
pub mod model_zones;
pub mod mouse_look;
pub mod nui_color;
pub mod nui_cx_windows;
pub mod nui_hit_test;
pub mod nui_layout_errors;
pub mod nui_scrollbars;
pub mod nui_fast_solver;
pub mod nui_solver;
pub mod nui_widget;
pub mod pointer_capture;
pub mod pose;
pub mod prompt_command;
pub mod rig_map;
pub mod scene_ray;
pub mod scene_walk;
pub mod sound;
pub mod step_guard;
pub mod tab_target;
pub mod ui_input;
pub mod workshop;
pub mod chat;
pub mod combat_text;
pub mod dialog;
pub mod inventory;
pub mod nameplate;
pub mod nui_tails;
pub mod quickbar;
pub mod radial;
pub mod spellbook_hooks;
pub mod tileset_guard;
pub mod voice_menu;
pub mod knob_panel;
pub mod service_closure;
pub mod stock_tooltip;
pub mod ui_host;
pub mod update;
pub mod frame_pump;
pub mod null_gl;
pub mod alloy_assets;
pub mod alloy_sims;
pub mod alloy_seam;
pub mod alloy_db;
pub mod perf_twoda;
pub mod perf_resman;
pub mod perf_ai_leaves;
pub mod perf_tables;
pub mod perf_area_walk;
pub mod perf_net_gui;

/// Load a chained hook next-slot pointer (`*mut isize` stored in an [`AtomicPtr`]) as fn pointer `T`.
///
/// # Safety
/// `slot` must store null or a valid hook chain cell pointing to a function with signature `T`.
#[inline]
pub(crate) unsafe fn read_slot<T: Copy>(slot: &AtomicPtr<c_void>) -> Option<T> {
    if core::mem::size_of::<T>() != core::mem::size_of::<isize>() {
        return None;
    }
    let p = slot.load(Ordering::Acquire);
    if p.is_null() {
        return None;
    }
    let raw = unsafe { core::ptr::read_volatile(p.cast::<isize>()) };
    if raw == 0 {
        return None;
    }
    let fp = core::ptr::with_exposed_provenance::<()>(raw as usize);
    Some(unsafe { core::mem::transmute_copy::<*const (), T>(&fp) })
}

/// Load a direct hook trampoline or managed callback pointer stored in an [`AtomicPtr`] as `T`.
///
/// # Safety
/// Non-null pointers in `ptr` must target a valid function with signature `T`.
#[inline]
pub(crate) unsafe fn read_trampoline<T: Copy>(ptr: &AtomicPtr<c_void>) -> Option<T> {
    if core::mem::size_of::<T>() != core::mem::size_of::<*const c_void>() {
        return None;
    }
    let p = ptr.load(Ordering::Acquire);
    if p.is_null() {
        return None;
    }
    Some(unsafe { core::mem::transmute_copy::<*const c_void, T>(&(p.cast_const())) })
}

/// Store an optional function pointer (same size as `*const c_void`) into an [`AtomicPtr`].
#[inline]
pub(crate) fn store_opt_fn<T: Copy>(slot: &AtomicPtr<c_void>, cb: Option<T>) {
    let p = match cb {
        Some(f) if core::mem::size_of::<T>() == core::mem::size_of::<*const c_void>() => {
            unsafe { core::mem::transmute_copy::<T, *const c_void>(&f) }.cast_mut()
        }
        _ => core::ptr::null_mut(),
    };
    slot.store(p, Ordering::Release);
}

/// Store a `HookManager::install_*` trampoline into an [`AtomicPtr`] only when `orig > 0`;
/// stores null on `0` (unresolved / funchook failure) or `< 0` (`-HookPlanErr`).
#[inline]
pub(crate) fn store_trampoline(slot: &AtomicPtr<c_void>, orig: isize) -> bool {
    if orig > 0 {
        slot.store(
            core::ptr::with_exposed_provenance_mut(orig as usize),
            Ordering::Release,
        );
        true
    } else {
        slot.store(core::ptr::null_mut(), Ordering::Release);
        false
    }
}

/// Walk `*g_pAppManager -> *mgr` to obtain the live `CClientExoApp*`, or `0`.
///
/// # Safety
/// `app_mgr_sym` must hold null or the resolved `AppManager` global symbol address.
#[inline]
pub(crate) unsafe fn live_exo_app(app_mgr_sym: &AtomicPtr<c_void>) -> isize {
    let sym = app_mgr_sym.load(Ordering::Acquire);
    if sym.is_null() {
        return 0;
    }
    let mgr = unsafe { core::ptr::read_unaligned(sym.cast::<isize>()) };
    if mgr == 0 {
        return 0;
    }
    unsafe { core::ptr::read_unaligned(core::ptr::with_exposed_provenance::<isize>(mgr as usize)) }
}

/// Walk `*g_pAppManager -> CClientExoApp::Internal`.
///
/// # Safety
/// `app_mgr_sym` must hold null or the resolved `AppManager` global symbol address.
#[inline]
pub(crate) unsafe fn live_internal(app_mgr_sym: &AtomicPtr<c_void>) -> CClientExoAppInternal {
    let app = unsafe { live_exo_app(app_mgr_sym) };
    if app == 0 {
        CClientExoAppInternal::new(0)
    } else {
        unsafe { CClientExoApp::new(app).internal() }
    }
}

/// Walk `*g_pAppManager -> CClientExoApp::GetModule`.
///
/// # Safety
/// `app_mgr_sym` must hold null or the resolved `AppManager` global symbol address.
#[inline]
pub(crate) unsafe fn live_module(app_mgr_sym: &AtomicPtr<c_void>) -> CNWCModule {
    let app = unsafe { live_exo_app(app_mgr_sym) };
    if app == 0 {
        CNWCModule::new(0)
    } else {
        unsafe { CClientExoApp::new(app).get_module() }.unwrap_or(CNWCModule::new(0))
    }
}

/// Resolve all required engine symbols for a service, logging once on stand-down.
pub(crate) fn require_syms(ctx: &mut HostContext<'_>, syms: &[SymId], tag: &str) -> bool {
    for &sym in syms {
        if ctx.symbols.resolve(ctx.builds, sym) <= 0 {
            ctx.log.always(&alloc::format!(
                "{tag}: missing symbol '{}' -- standing down",
                sym.meta().linux_name
            ));
            return false;
        }
    }
    true
}

/// Verify all required engine layout classes resolved for the active build, logging once on stand-down.
pub(crate) fn require_classes(ctx: &HostContext<'_>, classes: &[&str], tag: &str) -> bool {
    if ctx.builds.require_classes(classes) {
        return true;
    }
    ctx.log.always(&alloc::format!(
        "{tag}: missing required layout row(s) -- standing down"
    ));
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn store_trampoline_rejects_zero_and_negative_error_codes() {
        let slot = AtomicPtr::new(core::ptr::with_exposed_provenance_mut(0xDEADusize));
        assert!(!store_trampoline(&slot, 0));
        assert!(slot.load(Ordering::Acquire).is_null());

        slot.store(
            core::ptr::with_exposed_provenance_mut(0xDEADusize),
            Ordering::Release,
        );
        assert!(!store_trampoline(&slot, -1));
        assert!(slot.load(Ordering::Acquire).is_null());

        slot.store(
            core::ptr::with_exposed_provenance_mut(0xDEADusize),
            Ordering::Release,
        );
        assert!(!store_trampoline(&slot, -4));
        assert!(slot.load(Ordering::Acquire).is_null());

        assert!(store_trampoline(&slot, 0x1234));
        assert_eq!(slot.load(Ordering::Acquire) as usize, 0x1234);
    }
}
