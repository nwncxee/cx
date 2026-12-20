//! Live pure-Rust `RustService` for `managed/Services/Tooltip/StockTooltipService.cs`:
//! chains `CGuiMan::ShowTooltipText` and `CGuiMan::HideTooltipText` at priority 5
//! (after `QuickbarNative` at 10, before `TooltipProbe` at 0), reading `CGuiMan` bubble/mouse/viewport
//! fields through generated engine views and deciding suppression/passthrough/CX-display via
//! Verus-verified `cx_core::framework::service_closure::stock_tooltip_decide_show`.
//!
//! `CGuiMan::CleanupDanglingPointers` is chained too. A panel that closes under a resting pointer
//! deletes the hovered control's model, and that function then drops the tooltip itself: on Linux it
//! calls `HideTooltipText`, but `nwmain.exe` has that call inlined (@0x1401f4650 writes the bubble
//! field directly), so on Windows the hide hook never runs and the CX tooltip would stay on screen.

use core::ffi::c_void;
use core::sync::atomic::{AtomicBool, AtomicPtr, Ordering};

use cx_core::framework::service_closure::{
    STOCK_TIP_HOOK_PRIORITY, TIP_ACT_PASSTHROUGH, TIP_ACT_SHOW_CX, TIP_ACT_SUPPRESS,
    stock_tooltip_anchor, stock_tooltip_decide_show,
};

use crate::engine::builds;
use crate::engine::engine_gen::fns::{
    GuiManCleanupDanglingFn, GuiManHideTooltipTextFn, GuiManShowTooltipTextFn,
};
use crate::engine::engine_gen::views::CGuiMan;
use crate::engine::engine_gen::{LayoutId, SymId};
use crate::runtime::service::{HostContext, RustService};
use crate::services::{read_slot, read_trampoline, require_classes, require_syms, store_opt_fn};

/// Query-flags bitmask returned by [`StockTipFlagsCb`]:
/// - bit 0 (`1`): `CardService.SuppressesStockTooltip`
/// - bit 1 (`2`): `UiKnobs.StockTips.V`
/// - bit 2 (`4`): `GameGate.InGame`
/// - bit 3 (`8`): `LoadScreen.PanelUp`
/// - bit 4 (`16`): `TextRig.Atlas != null`
pub const FLAG_CARD_SUPPRESSES: u8 = 1 << 0;
pub const FLAG_STOCKTIPS_ON: u8 = 1 << 1;
pub const FLAG_IN_GAME: u8 = 1 << 2;
pub const FLAG_LOAD_PANEL_UP: u8 = 1 << 3;
pub const FLAG_HAS_ATLAS: u8 = 1 << 4;

pub type StockTipFlagsCb = unsafe extern "C" fn() -> u8;
pub type StockTipShowCxCb = unsafe extern "C" fn(text_ptr: isize, sx: i32, sy: i32);
pub type StockTipVoidCb = unsafe extern "C" fn();

/// Callback table passed from `StockTooltipService.Initialize`.
#[repr(C)]
#[derive(Copy, Clone, Default)]
pub struct StockTooltipCallbacks {
    pub query_flags: usize,
    pub show_cx: usize,
    pub cut_cx: usize,
    pub leave_cx: usize,
}

static ARMED: AtomicBool = AtomicBool::new(false);
static SHOW_SLOT: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static HIDE_SLOT: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static CLEANUP_SLOT: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

static CB_FLAGS: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static CB_SHOW_CX: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static CB_CUT_CX: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static CB_LEAVE_CX: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

#[inline]
unsafe fn addr_to_opt_fn<T: Copy>(addr: usize) -> Option<T> {
    if addr == 0 || core::mem::size_of::<T>() != core::mem::size_of::<usize>() {
        None
    } else {
        let p = core::ptr::with_exposed_provenance::<()>(addr);
        Some(unsafe { core::mem::transmute_copy::<*const (), T>(&p) })
    }
}

/// Register the managed UI callbacks before initializing [`StockTooltipRustService`].
pub fn set_callbacks(cbs: StockTooltipCallbacks) {
    store_opt_fn(&CB_FLAGS, unsafe {
        addr_to_opt_fn::<StockTipFlagsCb>(cbs.query_flags)
    });
    store_opt_fn(&CB_SHOW_CX, unsafe {
        addr_to_opt_fn::<StockTipShowCxCb>(cbs.show_cx)
    });
    store_opt_fn(&CB_CUT_CX, unsafe {
        addr_to_opt_fn::<StockTipVoidCb>(cbs.cut_cx)
    });
    store_opt_fn(&CB_LEAVE_CX, unsafe {
        addr_to_opt_fn::<StockTipVoidCb>(cbs.leave_cx)
    });
}

/// True when `StockTooltipRustService` successfully chained both tooltip hooks.
#[inline]
pub fn is_armed() -> bool {
    ARMED.load(Ordering::Acquire)
}

/// Live `RustService` chaining `CGuiMan::ShowTooltipText` and `CGuiMan::HideTooltipText`.
pub struct StockTooltipRustService;

impl RustService for StockTooltipRustService {
    fn name(&self) -> &'static str {
        "StockTooltipService"
    }

    fn initialize(&mut self, ctx: &mut HostContext<'_>) -> Result<(), &'static str> {
        if !require_syms(
            ctx,
            &[SymId::GuiManShowTooltipText, SymId::GuiManHideTooltipText],
            "StockTooltipService",
        ) || !require_classes(ctx, &["CGuiMan"], "StockTooltipService")
        {
            ARMED.store(false, Ordering::Release);
            return Err("stock tooltip hooks unavailable");
        }

        let show_slot = ctx.hooks.chain_sym(
            SymId::GuiManShowTooltipText,
            on_show_tooltip_text as *const () as usize as isize,
            STOCK_TIP_HOOK_PRIORITY,
        );
        let hide_slot = ctx.hooks.chain_sym(
            SymId::GuiManHideTooltipText,
            on_hide_tooltip_text as *const () as usize as isize,
            STOCK_TIP_HOOK_PRIORITY,
        );
        if show_slot.is_null() || hide_slot.is_null() {
            SHOW_SLOT.store(core::ptr::null_mut(), Ordering::Release);
            HIDE_SLOT.store(core::ptr::null_mut(), Ordering::Release);
            ARMED.store(false, Ordering::Release);
            ctx.log
                .info("StockTooltipService: stood down -- a tooltip chain hook did not install");
            return Err("tooltip chain hook did not install");
        }

        SHOW_SLOT.store(show_slot.cast(), Ordering::Release);
        HIDE_SLOT.store(hide_slot.cast(), Ordering::Release);

        let cleanup_slot = ctx.hooks.chain_sym(
            SymId::GuiManCleanupDangling,
            on_cleanup_dangling as *const () as usize as isize,
            STOCK_TIP_HOOK_PRIORITY,
        );
        CLEANUP_SLOT.store(cleanup_slot.cast(), Ordering::Release);
        if cleanup_slot.is_null() {
            ctx.log.info(
                "StockTooltipService: CleanupDanglingPointers did not chain -- a tooltip can outlive a panel closed under the pointer",
            );
        }
        ARMED.store(true, Ordering::Release);
        Ok(())
    }
}

/// Dismiss the vanilla `CGuiMan` tooltip bubble when one is active.
#[inline]
unsafe fn hide_vanilla_bubble(gm: isize) {
    if gm == 0 || builds::offset(LayoutId::GuiManTipBubble) <= 0 {
        return;
    }
    let bubble = unsafe { CGuiMan::new(gm).tooltip_bubble() };
    if bubble != 0 {
        if let Some(hide_next) = unsafe { read_slot::<GuiManHideTooltipTextFn>(&HIDE_SLOT) } {
            unsafe { hide_next(gm) };
        }
    }
}

/// Read top-down pointer coordinates from `CGuiMan` when layout fields resolved.
#[inline]
unsafe fn read_gui_anchor(gm: isize) -> (i32, i32) {
    if gm == 0
        || builds::offset(LayoutId::GuiManMouseX) <= 0
        || builds::offset(LayoutId::GuiManMouseY) <= 0
        || builds::offset(LayoutId::GuiManVpH) <= 0
    {
        return (0, 0);
    }
    let man = CGuiMan::new(gm);
    let mx = unsafe { man.mouse_x() }.clamp(-16_384, 16_384);
    let my = unsafe { man.mouse_y() }.clamp(-16_384, 16_384);
    let vh = unsafe { man.vp_height() }.clamp(0, 16_384);
    stock_tooltip_anchor(mx, my, vh)
}

unsafe extern "C" fn on_show_tooltip_text(gm: isize, text_ptr: isize, instant: i32) {
    let flags = if let Some(cb) = unsafe { read_trampoline::<StockTipFlagsCb>(&CB_FLAGS) } {
        unsafe { cb() }
    } else {
        0
    };
    let card_suppresses = (flags & FLAG_CARD_SUPPRESSES) != 0;
    let stocktips_on = (flags & FLAG_STOCKTIPS_ON) != 0;
    let in_game = (flags & FLAG_IN_GAME) != 0;
    let load_panel_up = (flags & FLAG_LOAD_PANEL_UP) != 0;
    let has_atlas = (flags & FLAG_HAS_ATLAS) != 0;

    match stock_tooltip_decide_show(
        card_suppresses,
        stocktips_on,
        in_game,
        load_panel_up,
        has_atlas,
        true,
    ) {
        TIP_ACT_SUPPRESS => {
            unsafe { hide_vanilla_bubble(gm) };
            if let Some(cut) = unsafe { read_trampoline::<StockTipVoidCb>(&CB_CUT_CX) } {
                unsafe { cut() };
            }
        }
        TIP_ACT_PASSTHROUGH => {
            if let Some(cut) = unsafe { read_trampoline::<StockTipVoidCb>(&CB_CUT_CX) } {
                unsafe { cut() };
            }
            if let Some(next) = unsafe { read_slot::<GuiManShowTooltipTextFn>(&SHOW_SLOT) } {
                unsafe { next(gm, text_ptr, instant) };
            }
        }
        TIP_ACT_SHOW_CX | _ => {
            unsafe { hide_vanilla_bubble(gm) };
            let (sx, sy) = unsafe { read_gui_anchor(gm) };
            if let Some(show_cx) = unsafe { read_trampoline::<StockTipShowCxCb>(&CB_SHOW_CX) } {
                unsafe { show_cx(text_ptr, sx, sy) };
            }
        }
    }
}

/// True when the control `CGuiMan` is dropping (`obj`) is the one its tooltip belongs to (`tip_object`).
#[inline]
const fn tip_owner_dropped(tip_object: isize, obj: isize) -> bool {
    obj != 0 && tip_object == obj
}

/// The control the live tooltip belongs to (`CGuiMan`'s tooltip object), or 0.
#[inline]
unsafe fn read_tip_object(gm: isize) -> isize {
    if gm == 0 || builds::offset(LayoutId::GuiManTipObject) <= 0 {
        return 0;
    }
    unsafe { CGuiMan::new(gm).tooltip_object() }
}

/// Runs for every GUI object whose model is deleted; allocates nothing, and reaches the managed
/// tooltip only for the one object the tooltip belongs to.
unsafe extern "C" fn on_cleanup_dangling(gm: isize, obj: isize) {
    if tip_owner_dropped(unsafe { read_tip_object(gm) }, obj) {
        if let Some(cut) = unsafe { read_trampoline::<StockTipVoidCb>(&CB_CUT_CX) } {
            unsafe { cut() };
        }
    }
    if let Some(next) = unsafe { read_slot::<GuiManCleanupDanglingFn>(&CLEANUP_SLOT) } {
        unsafe { next(gm, obj) };
    }
}

unsafe extern "C" fn on_hide_tooltip_text(gm: isize) {
    if let Some(leave) = unsafe { read_trampoline::<StockTipVoidCb>(&CB_LEAVE_CX) } {
        unsafe { leave() };
    }
    if let Some(next) = unsafe { read_slot::<GuiManHideTooltipTextFn>(&HIDE_SLOT) } {
        unsafe { next(gm) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::sync::atomic::{AtomicI32, AtomicU8};

    static TEST_FLAGS: AtomicU8 = AtomicU8::new(0);
    static SHOW_NEXT_HITS: AtomicI32 = AtomicI32::new(0);
    static HIDE_NEXT_HITS: AtomicI32 = AtomicI32::new(0);
    static CLEANUP_NEXT_HITS: AtomicI32 = AtomicI32::new(0);
    static CUT_HITS: AtomicI32 = AtomicI32::new(0);
    static LEAVE_HITS: AtomicI32 = AtomicI32::new(0);
    static SHOW_CX_HITS: AtomicI32 = AtomicI32::new(0);

    unsafe extern "C" fn fake_flags() -> u8 {
        TEST_FLAGS.load(Ordering::Relaxed)
    }
    unsafe extern "C" fn fake_show_next(_gm: isize, _text: isize, _inst: i32) {
        SHOW_NEXT_HITS.fetch_add(1, Ordering::Relaxed);
    }
    unsafe extern "C" fn fake_hide_next(_gm: isize) {
        HIDE_NEXT_HITS.fetch_add(1, Ordering::Relaxed);
    }
    unsafe extern "C" fn fake_cleanup_next(_gm: isize, _obj: isize) {
        CLEANUP_NEXT_HITS.fetch_add(1, Ordering::Relaxed);
    }
    unsafe extern "C" fn fake_cut() {
        CUT_HITS.fetch_add(1, Ordering::Relaxed);
    }
    unsafe extern "C" fn fake_leave() {
        LEAVE_HITS.fetch_add(1, Ordering::Relaxed);
    }
    unsafe extern "C" fn fake_show_cx(_text: isize, _sx: i32, _sy: i32) {
        SHOW_CX_HITS.fetch_add(1, Ordering::Relaxed);
    }

    #[test]
    fn tooltip_is_cut_only_for_its_own_dropped_control() {
        assert!(tip_owner_dropped(0x40, 0x40));
        assert!(!tip_owner_dropped(0x40, 0x48));
        assert!(!tip_owner_dropped(0, 0));
        assert!(!tip_owner_dropped(0x40, 0));
    }

    #[test]
    fn stock_tooltip_routes_suppress_passthrough_cx_and_hide() {
        SHOW_NEXT_HITS.store(0, Ordering::Relaxed);
        HIDE_NEXT_HITS.store(0, Ordering::Relaxed);
        CUT_HITS.store(0, Ordering::Relaxed);
        LEAVE_HITS.store(0, Ordering::Relaxed);
        SHOW_CX_HITS.store(0, Ordering::Relaxed);

        let mut show_cell: isize = fake_show_next as *const () as usize as isize;
        let mut hide_cell: isize = fake_hide_next as *const () as usize as isize;
        SHOW_SLOT.store((&raw mut show_cell).cast(), Ordering::Release);
        HIDE_SLOT.store((&raw mut hide_cell).cast(), Ordering::Release);
        set_callbacks(StockTooltipCallbacks {
            query_flags: fake_flags as *const () as usize,
            show_cx: fake_show_cx as *const () as usize,
            cut_cx: fake_cut as *const () as usize,
            leave_cx: fake_leave as *const () as usize,
        });

        // 1. Suppress (card active): cuts CX tip, does not forward to ShowNext.
        TEST_FLAGS.store(FLAG_CARD_SUPPRESSES | FLAG_STOCKTIPS_ON | FLAG_IN_GAME | FLAG_HAS_ATLAS, Ordering::Relaxed);
        unsafe { on_show_tooltip_text(0, 0x10, 0) };
        assert_eq!(CUT_HITS.load(Ordering::Relaxed), 1);
        assert_eq!(SHOW_NEXT_HITS.load(Ordering::Relaxed), 0);
        assert_eq!(SHOW_CX_HITS.load(Ordering::Relaxed), 0);

        // 2. Passthrough (stocktips off): cuts CX tip and forwards to ShowNext.
        TEST_FLAGS.store(FLAG_IN_GAME | FLAG_HAS_ATLAS, Ordering::Relaxed);
        unsafe { on_show_tooltip_text(0, 0x10, 1) };
        assert_eq!(CUT_HITS.load(Ordering::Relaxed), 2);
        assert_eq!(SHOW_NEXT_HITS.load(Ordering::Relaxed), 1);
        assert_eq!(SHOW_CX_HITS.load(Ordering::Relaxed), 0);

        // 3. Active CX tooltip: invokes ShowCx, does not call ShowNext.
        TEST_FLAGS.store(FLAG_STOCKTIPS_ON | FLAG_IN_GAME | FLAG_HAS_ATLAS, Ordering::Relaxed);
        unsafe { on_show_tooltip_text(0, 0x20, 0) };
        assert_eq!(SHOW_CX_HITS.load(Ordering::Relaxed), 1);
        assert_eq!(SHOW_NEXT_HITS.load(Ordering::Relaxed), 1);

        // 4. Hide leaves CX tip and forwards to HideNext.
        unsafe { on_hide_tooltip_text(0) };
        assert_eq!(LEAVE_HITS.load(Ordering::Relaxed), 1);
        assert_eq!(HIDE_NEXT_HITS.load(Ordering::Relaxed), 1);

        // 5. A dropped GUI object always reaches the engine's cleanup; with no CGuiMan to read
        // there is no tooltip owner, so the CX tip is left alone.
        let mut cleanup_cell: isize = fake_cleanup_next as *const () as usize as isize;
        CLEANUP_SLOT.store((&raw mut cleanup_cell).cast(), Ordering::Release);
        CLEANUP_NEXT_HITS.store(0, Ordering::Relaxed);
        unsafe { on_cleanup_dangling(0, 0x30) };
        assert_eq!(CLEANUP_NEXT_HITS.load(Ordering::Relaxed), 1);
        assert_eq!(CUT_HITS.load(Ordering::Relaxed), 2);

        SHOW_SLOT.store(core::ptr::null_mut(), Ordering::Release);
        HIDE_SLOT.store(core::ptr::null_mut(), Ordering::Release);
        CLEANUP_SLOT.store(core::ptr::null_mut(), Ordering::Release);
        set_callbacks(StockTooltipCallbacks::default());
    }
}
