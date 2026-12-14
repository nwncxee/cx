//! Pure-Rust radial menu hook seam (`CRadialMenu::ActivateInternal` + `StartLoadBar` chain)
//! (`managed/Services/Radial/RadialService.cs`).

use alloc::format;
use core::ffi::c_void;
use core::sync::atomic::{AtomicBool, AtomicI32, AtomicPtr, Ordering};

use crate::engine::engine_gen::SymId;
use crate::engine::engine_gen::fns::{RadialActivateInternalFn, StartLoadBarFn};
use crate::engine::engine_gen::views::{CGuiMan, CRadialMenu};
use crate::runtime::knobs::KnobRef;
use crate::runtime::service::HostContext;
use crate::services::{read_slot, read_trampoline, store_opt_fn, store_trampoline};

/// Priority of radial's area-edge hook in the `StartLoadBar` chain (`RadialService.LoadBarPriority`).
pub const LOAD_BAR_PRIORITY: i32 = 50;

/// Managed callback invoked when `ActivateInternal` hands a root menu to CX.
/// Returns `1` when CX opened its cascade and now owns `menu`, or `0` to forward to vanilla.
pub type RadialOpenCb = unsafe extern "C" fn(menu: isize) -> u8;

/// Managed callback invoked on area transition (`StartLoadBar`) while not inside a leaf invoke.
pub type RadialAreaEdgeCb = unsafe extern "C" fn();

static K_ENABLED: KnobRef = KnobRef::new(b"radial.enabled");

static ACTIVATE_ORIG: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static LOAD_BAR_SLOT: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static GUI_MAN_SYM: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static MENU_DEPTH_SYM: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

static ON_OPEN_CB: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static ON_AREA_EDGE_CB: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

static PROBED: AtomicBool = AtomicBool::new(false);
static VANILLA: AtomicBool = AtomicBool::new(false);
static DEPTH_WARNED: AtomicBool = AtomicBool::new(false);
static IN_INVOKE: AtomicBool = AtomicBool::new(false);

static OPEN_AT_SET: AtomicBool = AtomicBool::new(false);
static OPEN_AT_X: AtomicI32 = AtomicI32::new(0);
static OPEN_AT_Y: AtomicI32 = AtomicI32::new(0);
static FALLBACK_VP_H: AtomicI32 = AtomicI32::new(0);

/// Install `RadialActivateInternal` and chain `StartLoadBar` at priority 50.
/// Returns a bitmask: bit 0 (`1`) = `ActivateInternal` hooked, bit 1 (`2`) = `StartLoadBar` chained.
pub fn init(
    ctx: &mut HostContext<'_>,
    on_open: Option<RadialOpenCb>,
    on_area_edge: Option<RadialAreaEdgeCb>,
) -> u8 {
    store_opt_fn(&ON_OPEN_CB, on_open);
    store_opt_fn(&ON_AREA_EDGE_CB, on_area_edge);

    let gm = ctx.symbols.resolve(ctx.builds, SymId::GuiMan);
    GUI_MAN_SYM.store(
        if gm > 0 {
            core::ptr::with_exposed_provenance_mut(gm as usize)
        } else {
            core::ptr::null_mut()
        },
        Ordering::Release,
    );
    let depth = ctx.symbols.resolve(ctx.builds, SymId::RadialMenuDepth);
    MENU_DEPTH_SYM.store(
        if depth > 0 {
            core::ptr::with_exposed_provenance_mut(depth as usize)
        } else {
            core::ptr::null_mut()
        },
        Ordering::Release,
    );

    let orig = ctx.hooks.install_sym(
        SymId::RadialActivateInternal,
        on_activate_internal as *const () as usize as isize,
    );
    let hooked = store_trampoline(&ACTIVATE_ORIG, orig);

    let slot = ctx.hooks.chain_sym(
        SymId::StartLoadBar,
        on_start_load_bar as *const () as usize as isize,
        LOAD_BAR_PRIORITY,
    );
    let chained = !slot.is_null();
    LOAD_BAR_SLOT.store(slot.cast::<c_void>(), Ordering::Release);

    u8::from(hooked) | (u8::from(chained) << 1)
}

/// Set or clear the next-open screen override (`RadialService.OpenAt`).
#[inline]
pub fn set_open_at(has: bool, x: i32, y: i32, fallback_vp_h: i32) {
    OPEN_AT_X.store(x, Ordering::Relaxed);
    OPEN_AT_Y.store(y, Ordering::Relaxed);
    FALLBACK_VP_H.store(fallback_vp_h, Ordering::Relaxed);
    OPEN_AT_SET.store(has, Ordering::Release);
}

/// Read the current `OpenAt` override (`(has, x, y)`).
#[inline]
pub fn open_at() -> (bool, i32, i32) {
    if OPEN_AT_SET.load(Ordering::Acquire) {
        (
            true,
            OPEN_AT_X.load(Ordering::Relaxed),
            OPEN_AT_Y.load(Ordering::Relaxed),
        )
    } else {
        (false, 0, 0)
    }
}

#[inline]
pub fn set_in_invoke(v: bool) {
    IN_INVOKE.store(v, Ordering::Release);
}

#[inline]
pub fn in_invoke() -> bool {
    IN_INVOKE.load(Ordering::Acquire)
}

#[inline]
pub fn set_vanilla(v: bool) {
    VANILLA.store(v, Ordering::Release);
}

#[inline]
pub fn is_vanilla() -> bool {
    VANILLA.load(Ordering::Acquire)
}

/// Read `CRadialMenu::static_nMenuDepth`, or `-1` if unresolved.
#[inline]
pub unsafe fn menu_depth() -> i32 {
    let p = MENU_DEPTH_SYM.load(Ordering::Acquire);
    if p.is_null() {
        -1
    } else {
        unsafe { core::ptr::read_unaligned(p.cast::<i32>()) }
    }
}

/// Read live `CGuiMan` viewport `(vp_w, vp_h)`, or `(0, 0)` if unavailable.
#[inline]
pub unsafe fn gui_viewport() -> (i32, i32) {
    let sym = GUI_MAN_SYM.load(Ordering::Acquire);
    if sym.is_null() {
        return (0, 0);
    }
    let gm = unsafe { core::ptr::read_unaligned(sym.cast::<isize>()) };
    if gm == 0 {
        return (0, 0);
    }
    let man = CGuiMan::new(gm);
    unsafe { (man.vp_width(), man.vp_height()) }
}

/// First-open layout probe asserting `m_bAutoDelete == 1 && m_pParent == 0 && refCount == 0`.
///
/// # Safety
/// `menu` must point to a valid `CRadialMenu`.
#[inline]
pub unsafe fn root_looks_right(menu: isize) -> bool {
    if menu == 0 {
        return false;
    }
    let m = CRadialMenu::new(menu);
    unsafe { m.auto_delete() == 1 && m.parent() == 0 && m.ref_count() == 0 }
}

/// Forward `menu` to vanilla `CRadialMenu::ActivateInternal`.
///
/// # Safety
/// `menu` must be a valid `CRadialMenu*` for the active hook trampoline.
#[inline]
pub unsafe fn forward(menu: isize) {
    if let Some(orig) = unsafe { read_trampoline::<RadialActivateInternalFn>(&ACTIVATE_ORIG) } {
        unsafe { orig(menu) };
    }
}

unsafe extern "C" fn on_activate_internal(menu: isize) {
    if OPEN_AT_SET.load(Ordering::Acquire) && menu != 0 {
        let ax = OPEN_AT_X.load(Ordering::Relaxed);
        let ay = OPEN_AT_Y.load(Ordering::Relaxed);
        let (_, gm_h) = unsafe { gui_viewport() };
        let vp_h = if gm_h > 0 {
            gm_h
        } else {
            FALLBACK_VP_H.load(Ordering::Relaxed)
        };
        let m = CRadialMenu::new(menu);
        unsafe {
            m.set_menu_x(ax);
            m.set_menu_y(vp_h - ay);
        }
    }

    if !K_ENABLED.bool_or(true)
        || VANILLA.load(Ordering::Acquire)
        || menu == 0
        || IN_INVOKE.load(Ordering::Acquire)
    {
        unsafe { forward(menu) };
        return;
    }

    let depth = unsafe { menu_depth() };
    if depth != 0 {
        if !DEPTH_WARNED.swap(true, Ordering::AcqRel) {
            crate::runtime::log::global_info(&format!(
                "[radial] static_nMenuDepth={depth} at open -- an engine menu is live, forwarding"
            ));
        }
        unsafe { forward(menu) };
        return;
    }

    if !PROBED.swap(true, Ordering::AcqRel) && !unsafe { root_looks_right(menu) } {
        VANILLA.store(true, Ordering::Release);
        crate::runtime::log::global_always(
            "[radial] layout probe FAILED on the first root (m_bAutoDelete != 1, or parent/refcount non-zero on a fresh root) -- vanilla for this session",
        );
        unsafe { forward(menu) };
        return;
    }

    if let Some(cb) = unsafe { read_trampoline::<RadialOpenCb>(&ON_OPEN_CB) }
        && unsafe { cb(menu) } != 0
    {
        return;
    }
    unsafe { forward(menu) };
}

unsafe extern "C" fn on_start_load_bar(
    app: isize,
    state: i32,
    image: isize,
    rebuild: i32,
) -> isize {
    if !IN_INVOKE.load(Ordering::Acquire)
        && let Some(cb) = unsafe { read_trampoline::<RadialAreaEdgeCb>(&ON_AREA_EDGE_CB) }
    {
        unsafe { cb() };
    }
    if let Some(next) = unsafe { read_slot::<StartLoadBarFn>(&LOAD_BAR_SLOT) } {
        unsafe { next(app, state, image, rebuild) }
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn radial_atomics_and_null_safety() {
        set_open_at(true, 123, 456, 1080);
        assert_eq!(open_at(), (true, 123, 456));
        set_open_at(false, 0, 0, 0);
        assert_eq!(open_at(), (false, 0, 0));

        set_in_invoke(true);
        assert!(in_invoke());
        set_in_invoke(false);
        assert!(!in_invoke());

        set_vanilla(true);
        assert!(is_vanilla());
        set_vanilla(false);
        assert!(!is_vanilla());

        unsafe {
            assert!(!root_looks_right(0));
            assert_eq!(menu_depth(), -1);
            assert_eq!(gui_viewport(), (0, 0));
            forward(0);
        }
    }
}
