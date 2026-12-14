//! Pure-Rust quickbar hook seams (`CPanelQuickBar::Reposition`, `QuickbarClickButton`,
//! `CGuiMan::GuiObjectHitCheck` chain, `CGuiMan::ShowTooltipText` chain)
//! (`managed/Services/Quickbar/QuickbarService.cs`, `QuickbarNative.cs`).

use core::ffi::c_void;
use core::sync::atomic::{AtomicBool, AtomicI32, AtomicPtr, Ordering};

use cx_core::services::quickbar::{
    ALIGN_CENTER, BUTTONS, aligned_gui_x, button_index_from_offset,
};

use crate::engine::builds;
use crate::engine::engine_gen::fns::{
    GuiManShowTooltipTextFn, GuiObjectHitCheckFn, QuickbarClickButtonFn, SetPositionScreenFn,
};
use crate::engine::engine_gen::views::CGuiMan;
use crate::engine::engine_gen::{LayoutId, SymId};
use crate::runtime::game_gate;
use crate::runtime::knobs::KnobRef;
use crate::runtime::service::HostContext;
use crate::services::{live_internal, read_slot, read_trampoline, require_classes, require_syms, store_opt_fn, store_trampoline};

/// Chain priorities (`QuickbarNative.HitPriority`, `QuickbarNative.ShowPriority`).
pub const HIT_PRIORITY: i32 = 10;
pub const SHOW_TIP_PRIORITY: i32 = 10;

/// Interactivity mask `CGuiMan::HandleMouseWheel` hit-tests with (`QuickbarNative.WheelMask`).
const WHEEL_MASK: i32 = 8;

/// Sentinel return code from [`QuickbarHitCb`] meaning "slot drag is over the CX bar -> return null".
pub const HIT_SUPPRESS: i32 = -2;

/// Managed callback returning live `Metrics.GameUiScale`.
pub type QuickbarScaleCb = unsafe extern "C" fn() -> f32;

/// Managed callback resolving SDL screen point `(x, sy)` against the CX quickbar.
/// Returns `0..35` for a button slot, `HIT_SUPPRESS (-2)` to return null (slot drag over bar),
/// or `-1` to keep the engine's hit.
pub type QuickbarHitCb = unsafe extern "C" fn(x: i32, sy: i32) -> i32;

/// Managed callback receiving `CExoString*` text when CX is catching a quick button's tooltip.
pub type QuickbarCatchTipCb = unsafe extern "C" fn(text: isize);

static K_ENABLED: KnobRef = KnobRef::new(b"quickbar.enabled");
static K_HIDDEN: KnobRef = KnobRef::new(b"quickbar.hidden");
static K_REPLACE: KnobRef = KnobRef::new(b"quickbar.replace");
static K_ALIGN: KnobRef = KnobRef::new(b"quickbar.align");

static GUI_MAN_SYM: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static APP_MGR_SYM: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static SET_POS_FN: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

static REPOS_ORIG: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static CLICK_ORIG: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static HIT_SLOT: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static SHOW_TIP_SLOT: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

static SCALE_CB: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static HIT_CB: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static CATCH_TIP_CB: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

static VP_W: AtomicI32 = AtomicI32::new(0);
static VP_H: AtomicI32 = AtomicI32::new(0);
static DIRTY: AtomicBool = AtomicBool::new(true);
static CX_ARMED: AtomicBool = AtomicBool::new(false);
static CATCHING_TIP: AtomicBool = AtomicBool::new(false);

fn cache_globals(ctx: &mut HostContext<'_>) {
    let gm = ctx.symbols.resolve(ctx.builds, SymId::GuiMan);
    if gm > 0 {
        GUI_MAN_SYM.store(
            core::ptr::with_exposed_provenance_mut(gm as usize),
            Ordering::Release,
        );
    }
    let app = ctx.symbols.resolve(ctx.builds, SymId::AppManager);
    if app > 0 {
        APP_MGR_SYM.store(
            core::ptr::with_exposed_provenance_mut(app as usize),
            Ordering::Release,
        );
    }
}

/// Install `CPanelQuickBar::Reposition` when `CGuiPanel::SetPositionScreen` also resolves.
/// Returns a bitmask: bit 0 (`1`) = `QuickbarReposition` hooked (or resolved when SetPositionScreen missing),
/// bit 1 (`2`) = `SetPositionScreen` resolved. Only `3` means the hook is live.
pub fn init_reposition(ctx: &mut HostContext<'_>, scale_cb: Option<QuickbarScaleCb>) -> u8 {
    cache_globals(ctx);
    store_opt_fn(&SCALE_CB, scale_cb);

    let set_pos = ctx.symbols.resolve(ctx.builds, SymId::SetPositionScreen);
    if set_pos <= 0 {
        SET_POS_FN.store(core::ptr::null_mut(), Ordering::Release);
        let has_repos = ctx.symbols.resolve(ctx.builds, SymId::QuickbarReposition) > 0;
        return u8::from(has_repos);
    }
    SET_POS_FN.store(
        core::ptr::with_exposed_provenance_mut(set_pos as usize),
        Ordering::Release,
    );

    let orig = ctx.hooks.install_sym(
        SymId::QuickbarReposition,
        on_reposition as *const () as usize as isize,
    );
    let hooked = store_trampoline(&REPOS_ORIG, orig);
    u8::from(hooked) | 2u8
}

/// Verify CX quickbar unit prerequisites and arm `QuickbarClickButton`, `GuiObjectHitCheck` (priority 10),
/// and `GuiManShowTooltipText` (priority 10).
pub fn init_native(
    ctx: &mut HostContext<'_>,
    hit_cb: Option<QuickbarHitCb>,
    catch_tip_cb: Option<QuickbarCatchTipCb>,
) -> bool {
    cache_globals(ctx);
    store_opt_fn(&HIT_CB, hit_cb);
    store_opt_fn(&CATCH_TIP_CB, catch_tip_cb);

    if !require_syms(
        ctx,
        &[
            SymId::QuickbarClickButton,
            SymId::QuickButtonHandleLeftButton,
            SymId::GuiObjectHitCheck,
            SymId::GuiMan,
            SymId::GuiManShowTooltipText,
        ],
        "CX quickbar",
    ) {
        return false;
    }
    if !require_classes(
        ctx,
        &[
            "CGuiQuickButton",
            "CGuiButton",
            "CGuiObject",
            "CGuiIcon",
            "CPanelQuickBar",
            "CGuiInGame",
            "CGuiDragSource",
            "CGuiMan",
        ],
        "CX quickbar",
    ) {
        return false;
    }

    let click_orig = ctx.hooks.install_sym(
        SymId::QuickbarClickButton,
        on_click_button as *const () as usize as isize,
    );
    if !store_trampoline(&CLICK_ORIG, click_orig) {
        return false;
    }

    let hit_slot = ctx.hooks.chain_sym(
        SymId::GuiObjectHitCheck,
        on_gui_object_hit_check as *const () as usize as isize,
        HIT_PRIORITY,
    );
    HIT_SLOT.store(hit_slot.cast::<c_void>(), Ordering::Release);
    if hit_slot.is_null() {
        return false;
    }

    let show_slot = ctx.hooks.chain_sym(
        SymId::GuiManShowTooltipText,
        on_show_tooltip_text as *const () as usize as isize,
        SHOW_TIP_PRIORITY,
    );
    SHOW_TIP_SLOT.store(show_slot.cast::<c_void>(), Ordering::Release);
    !show_slot.is_null()
}

/// True when CX owns the quickbar (armed, master on, `quickbar.replace` on).
#[inline]
pub fn cx_active() -> bool {
    CX_ARMED.load(Ordering::Acquire) && K_ENABLED.bool_or(true) && K_REPLACE.bool_or(false)
}

/// True when the CX quickbar is visible on screen (active, not hidden, in game).
#[inline]
pub fn cx_showing() -> bool {
    cx_active() && !K_HIDDEN.bool_or(false) && game_gate::in_game()
}

#[inline]
pub fn set_cx_armed(v: bool) {
    CX_ARMED.store(v, Ordering::Release);
}

#[inline]
pub fn set_catching_tip(v: bool) {
    CATCHING_TIP.store(v, Ordering::Release);
}

#[inline]
pub fn mark_dirty() {
    DIRTY.store(true, Ordering::Release);
}

#[inline]
pub fn take_dirty() -> bool {
    DIRTY.swap(false, Ordering::AcqRel)
}

#[inline]
pub fn viewport() -> (i32, i32) {
    (VP_W.load(Ordering::Acquire), VP_H.load(Ordering::Acquire))
}

/// Poll `CGuiMan` viewport dimensions and update `VP_W`/`VP_H`; returns `(w, h, changed)`.
pub unsafe fn refresh_viewport() -> (i32, i32, bool) {
    let mut w = 0;
    let mut h = 0;
    let sym = GUI_MAN_SYM.load(Ordering::Acquire);
    if !sym.is_null() {
        let gm = unsafe { core::ptr::read_unaligned(sym.cast::<isize>()) };
        if gm != 0 {
            let man = CGuiMan::new(gm);
            w = unsafe { man.vp_width() };
            h = unsafe { man.vp_height() };
        }
    }
    let old_w = VP_W.swap(w, Ordering::AcqRel);
    let old_h = VP_H.swap(h, Ordering::AcqRel);
    let changed = w != old_w || h != old_h;
    if changed {
        DIRTY.store(true, Ordering::Release);
    }
    (w, h, changed)
}

/// Walk `*g_pAppManager -> Internal -> InGameGui -> Quickbar`, or `0`.
pub unsafe fn live_panel() -> isize {
    let intern = unsafe { live_internal(&APP_MGR_SYM) };
    if intern.is_null() {
        return 0;
    }
    let gui = unsafe { intern.in_game_gui() };
    if gui.is_null() {
        return 0;
    }
    unsafe { gui.quickbar() }
}

/// Pointer to engine button `b` (`0..36`) inside `panel`, or `0`.
#[inline]
pub fn button_ptr(panel: isize, b: i32) -> isize {
    if panel == 0 || !(0..BUTTONS).contains(&b) {
        return 0;
    }
    let base = builds::offset(LayoutId::QuickbarButtons);
    let stride = builds::offset(LayoutId::QuickbarButtonStride);
    if base < 0 || stride <= 0 {
        return 0;
    }
    panel + base + (b as isize) * stride
}

/// Button index (`0..35`) of `button` inside `panel`, or `-1`.
#[inline]
pub fn button_index(panel: isize, button: isize) -> i32 {
    if panel == 0 || button == 0 {
        return -1;
    }
    let base = builds::offset(LayoutId::QuickbarButtons);
    let stride = builds::offset(LayoutId::QuickbarButtonStride);
    if base < 0 || stride <= 0 {
        return -1;
    }
    button_index_from_offset(
        (button as i64) - (panel as i64) - (base as i64),
        stride as i32,
    )
}

/// Apply the single position rule to `qbar` via `CGuiPanel::SetPositionScreen`.
pub unsafe fn place_panel(qbar: isize, vp_w: i32, gui_scale: f32) {
    if qbar == 0 {
        return;
    }
    let Some(set_pos) = (unsafe { read_trampoline::<SetPositionScreenFn>(&SET_POS_FN) }) else {
        return;
    };
    let enabled = K_ENABLED.bool_or(true);
    if enabled && (K_HIDDEN.bool_or(false) || cx_active()) {
        unsafe { set_pos(qbar, -9999, -9999) };
        return;
    }
    let align = K_ALIGN.i32_or(ALIGN_CENTER);
    let gx = aligned_gui_x(vp_w, gui_scale, enabled, align);
    unsafe { set_pos(qbar, gx, 0) };
}

/// Reposition the live quickbar panel using the last known viewport width and `gui_scale`.
pub unsafe fn reposition_live(gui_scale: f32) {
    let qbar = unsafe { live_panel() };
    if qbar == 0 {
        return;
    }
    unsafe { place_panel(qbar, VP_W.load(Ordering::Acquire), gui_scale) };
}

#[inline]
unsafe fn current_game_ui_scale() -> f32 {
    if let Some(cb) = unsafe { read_trampoline::<QuickbarScaleCb>(&SCALE_CB) } {
        unsafe { cb() }
    } else {
        1.0
    }
}

unsafe extern "C" fn on_reposition(self_ptr: isize) {
    let mut vp_w = 0;
    let sym = GUI_MAN_SYM.load(Ordering::Acquire);
    if !sym.is_null() {
        let gm = unsafe { core::ptr::read_unaligned(sym.cast::<isize>()) };
        if gm != 0 {
            let man = CGuiMan::new(gm);
            vp_w = unsafe { man.vp_width() };
            VP_H.store(unsafe { man.vp_height() }, Ordering::Release);
        }
    }
    VP_W.store(vp_w, Ordering::Release);

    let scale = unsafe { current_game_ui_scale() };
    unsafe { place_panel(self_ptr, vp_w, scale) };
    DIRTY.store(true, Ordering::Release);
}

unsafe extern "C" fn on_click_button(panel: isize, slot: u8) {
    if cx_active() {
        return;
    }
    if let Some(orig) = unsafe { read_trampoline::<QuickbarClickButtonFn>(&CLICK_ORIG) } {
        unsafe { orig(panel, slot) };
    }
}

unsafe extern "C" fn on_gui_object_hit_check(
    self_ptr: isize,
    x: i32,
    y: i32,
    fresh: i32,
    mask: i32,
) -> isize {
    let hit = if let Some(next) = unsafe { read_slot::<GuiObjectHitCheckFn>(&HIT_SLOT) } {
        unsafe { next(self_ptr, x, y, fresh, mask) }
    } else {
        0
    };
    if !cx_showing() || self_ptr == 0 || mask == WHEEL_MASK {
        return hit;
    }
    let Some(cb) = (unsafe { read_trampoline::<QuickbarHitCb>(&HIT_CB) }) else {
        return hit;
    };
    let sy = unsafe { CGuiMan::new(self_ptr).vp_height() } - y;
    let res = unsafe { cb(x, sy) };
    if res == HIT_SUPPRESS {
        return 0;
    }
    if (0..BUTTONS).contains(&res) {
        let btn = button_ptr(unsafe { live_panel() }, res);
        if btn != 0 {
            return btn;
        }
    }
    hit
}

unsafe extern "C" fn on_show_tooltip_text(self_ptr: isize, text: isize, instant: i32) {
    if CATCHING_TIP.load(Ordering::Acquire) {
        if let Some(cb) = unsafe { read_trampoline::<QuickbarCatchTipCb>(&CATCH_TIP_CB) } {
            unsafe { cb(text) };
        }
        return;
    }
    if cx_showing() && self_ptr != 0 {
        let tip_obj = unsafe { CGuiMan::new(self_ptr).tooltip_object() };
        if button_index(unsafe { live_panel() }, tip_obj) >= 0 {
            return;
        }
    }
    if let Some(next) = unsafe { read_slot::<GuiManShowTooltipTextFn>(&SHOW_TIP_SLOT) } {
        unsafe { next(self_ptr, text, instant) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quickbar_atomics_and_null_safety() {
        set_cx_armed(false);
        assert!(!cx_active());
        assert!(!cx_showing());

        set_catching_tip(true);
        assert!(CATCHING_TIP.load(Ordering::Acquire));
        set_catching_tip(false);

        mark_dirty();
        assert!(take_dirty());
        assert!(!take_dirty());

        assert_eq!(button_ptr(0, 0), 0);
        assert_eq!(button_ptr(0x1000, -1), 0);
        assert_eq!(button_ptr(0x1000, BUTTONS), 0);
        assert_eq!(button_index(0, 0x1000), -1);
        assert_eq!(button_index(0x1000, 0), -1);

        unsafe {
            assert_eq!(live_panel(), 0);
            place_panel(0, 1920, 1.0);
            reposition_live(1.0);
        }
    }
}
