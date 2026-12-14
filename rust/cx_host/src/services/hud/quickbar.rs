//! Pure-Rust quickbar hook seams (`CPanelQuickBar::Reposition`, `QuickbarClickButton`,
//! `CGuiMan::GuiObjectHitCheck` chain, `CGuiMan::ShowTooltipText` chain)
//! (`managed/Services/Quickbar/QuickbarService.cs`, `QuickbarNative.cs`).

use alloc::boxed::Box;
use alloc::vec::Vec;
use core::ffi::c_void;
use core::sync::atomic::{AtomicBool, AtomicI32, AtomicPtr, Ordering};

use cx_core::services::quickbar::{
    ALIGN_CENTER, BUTTONS, TYPE_COMMAND_LINE, aligned_gui_x, button_index_from_offset,
    command_sig_hash, movable_slot_type, snapshot_slot_type,
};

use crate::engine::builds;
use crate::engine::engine_gen::fns::{
    self, ExoStringDtorFn, ExoStringInitFn, GuiManShowTooltipTextFn, GuiObjectHitCheckFn,
    QuickButtonSetCommandFn, QuickButtonSetSlaFn, QuickButtonSetSpellFn, QuickbarClickButtonFn,
    QuickbarSendButtonFn, QuickbarSetAssociateFn, QuickbarSetAttackFn, QuickbarSetBarterFn,
    QuickbarSetCancelPolyFn, QuickbarSetDialogFn, QuickbarSetEmoteFn, QuickbarSetEmptyFn,
    QuickbarSetExamineFn, QuickbarSetFamiliarFn, QuickbarSetFeatFn, QuickbarSetItemFn,
    QuickbarSetModeToggleFn, QuickbarSetQuickChatFn, QuickbarSetRollDieFn, QuickbarSetSkillFn,
    SetPositionScreenFn,
};
use crate::engine::engine_gen::views::CGuiMan;
use crate::engine::engine_gen::{LayoutId, SymId};
use crate::platform::native::{MAX_EXO_LEN, read_exo_bytes};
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

// ---- slot swap & command-line signature ----

/// Result of [`swap_slots`]: `status` is `0` (refused / untouched), `1` (swapped cleanly),
/// or `2` (swapped, but one or both resulting slot types differed from what was requested).
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
pub struct QuickbarSwapResult {
    pub status: u8,
    pub got_a: u8,
    pub got_b: u8,
    pub want_a: u8,
    pub want_b: u8,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ButtonContent {
    slot_type: u8,
    item: u32,
    item2: u32,
    param: i32,
    spell: i64,
    target: u32,
    label: Vec<u8>,
    command: Vec<u8>,
}

#[derive(Copy, Clone)]
struct ButtonLayout {
    buttons: isize,
    stride: isize,
    send_gate: isize,
    btn_type: isize,
    item: isize,
    item2: isize,
    param: isize,
    spell: isize,
    target: isize,
    command: isize,
    command_label: isize,
}

impl ButtonLayout {
    fn live() -> Option<Self> {
        let req = |id: LayoutId| -> Option<isize> {
            if !builds::has_offset(id) {
                return None;
            }
            let off = builds::offset(id);
            (off >= 0).then_some(off)
        };
        let stride = req(LayoutId::QuickbarButtonStride)?;
        if stride <= 0 {
            return None;
        }
        Some(Self {
            buttons: req(LayoutId::QuickbarButtons)?,
            stride,
            send_gate: req(LayoutId::QuickbarSendGate)?,
            btn_type: req(LayoutId::QuickButtonType)?,
            item: req(LayoutId::QuickButtonItem)?,
            item2: req(LayoutId::QuickButtonItem2)?,
            param: req(LayoutId::QuickButtonParam)?,
            spell: req(LayoutId::QuickButtonSpell)?,
            target: req(LayoutId::QuickButtonTarget)?,
            command: req(LayoutId::QuickButtonCommand)?,
            command_label: req(LayoutId::QuickButtonCommandLabel)?,
        })
    }

    #[inline]
    fn button_ptr(&self, panel: isize, slot: i32) -> isize {
        if panel == 0 || !(0..BUTTONS).contains(&slot) {
            0
        } else {
            panel + self.buttons + (slot as isize) * self.stride
        }
    }
}

#[derive(Copy, Clone)]
struct SwapOps {
    send_button: QuickbarSendButtonFn,
    set_empty: QuickbarSetEmptyFn,
    set_item: QuickbarSetItemFn,
    set_skill: QuickbarSetSkillFn,
    set_feat: QuickbarSetFeatFn,
    set_dialog: QuickbarSetDialogFn,
    set_attack: QuickbarSetAttackFn,
    set_emote: QuickbarSetEmoteFn,
    set_mode_toggle: QuickbarSetModeToggleFn,
    set_quick_chat: QuickbarSetQuickChatFn,
    set_cancel_poly: QuickbarSetCancelPolyFn,
    set_familiar: QuickbarSetFamiliarFn,
    set_examine: QuickbarSetExamineFn,
    set_barter: QuickbarSetBarterFn,
    set_roll_die: QuickbarSetRollDieFn,
    set_associate: QuickbarSetAssociateFn,
    set_spell: QuickButtonSetSpellFn,
    set_sla: QuickButtonSetSlaFn,
    set_command: QuickButtonSetCommandFn,
    exo_init: ExoStringInitFn,
    exo_dtor: ExoStringDtorFn,
}

impl SwapOps {
    fn live() -> Option<Self> {
        Some(Self {
            send_button: fns::quickbar_send_button()?,
            set_empty: fns::quickbar_set_empty()?,
            set_item: fns::quickbar_set_item()?,
            set_skill: fns::quickbar_set_skill()?,
            set_feat: fns::quickbar_set_feat()?,
            set_dialog: fns::quickbar_set_dialog()?,
            set_attack: fns::quickbar_set_attack()?,
            set_emote: fns::quickbar_set_emote()?,
            set_mode_toggle: fns::quickbar_set_mode_toggle()?,
            set_quick_chat: fns::quickbar_set_quick_chat()?,
            set_cancel_poly: fns::quickbar_set_cancel_poly()?,
            set_familiar: fns::quickbar_set_familiar()?,
            set_examine: fns::quickbar_set_examine()?,
            set_barter: fns::quickbar_set_barter()?,
            set_roll_die: fns::quickbar_set_roll_die()?,
            set_associate: fns::quickbar_set_associate()?,
            set_spell: fns::quick_button_set_spell()?,
            set_sla: fns::quick_button_set_sla()?,
            set_command: fns::quick_button_set_command()?,
            exo_init: fns::exo_string_init()?,
            exo_dtor: fns::exo_string_dtor()?,
        })
    }
}

#[repr(C)]
struct ExoShell {
    buf: *mut u8,
    len: u32,
    cap: u32,
}

struct ScopedExo {
    shell: *mut ExoShell,
    dtor: ExoStringDtorFn,
}

impl ScopedExo {
    unsafe fn new(raw: &[u8], init: ExoStringInitFn, dtor: ExoStringDtorFn) -> Self {
        let shell = Box::into_raw(Box::new(ExoShell {
            buf: core::ptr::null_mut(),
            len: 0,
            cap: 0,
        }));
        let addr = shell.expose_provenance() as isize;
        if raw.is_empty() {
            let mut empty = [0u8; 1];
            unsafe { init(addr, empty.as_mut_ptr(), 0) };
        } else {
            let len = raw.len().min(u32::MAX as usize) as u32;
            unsafe { init(addr, raw.as_ptr().cast_mut(), len) };
        }
        Self { shell, dtor }
    }

    #[inline]
    fn as_isize(&self) -> isize {
        self.shell.expose_provenance() as isize
    }
}

impl Drop for ScopedExo {
    fn drop(&mut self) {
        let addr = self.shell.expose_provenance() as isize;
        unsafe {
            (self.dtor)(addr);
            drop(Box::from_raw(self.shell));
        }
    }
}

unsafe fn command_button_sig_at(button: isize, lbl_off: isize, cmd_off: isize) -> u64 {
    if button == 0 || lbl_off < 0 || cmd_off < 0 {
        return 0;
    }
    let lbl_p = core::ptr::with_exposed_provenance::<u8>((button + lbl_off) as usize);
    let cmd_p = core::ptr::with_exposed_provenance::<u8>((button + cmd_off) as usize);
    let (lbl, _) = unsafe { read_exo_bytes(lbl_p, MAX_EXO_LEN) };
    let (cmd, _) = unsafe { read_exo_bytes(cmd_p, MAX_EXO_LEN) };
    command_sig_hash(lbl, cmd)
}

/// FNV-1a signature over a command-line button's raw label and command bytes (`0` when unavailable).
/// Zero-allocation; safe to call per frame for tooltip cache invalidation.
pub unsafe fn command_button_sig(button: isize) -> u64 {
    if button == 0
        || !builds::has_offset(LayoutId::QuickButtonCommandLabel)
        || !builds::has_offset(LayoutId::QuickButtonCommand)
    {
        return 0;
    }
    let lbl_off = builds::offset(LayoutId::QuickButtonCommandLabel);
    let cmd_off = builds::offset(LayoutId::QuickButtonCommand);
    unsafe { command_button_sig_at(button, lbl_off, cmd_off) }
}

unsafe fn take_button_with(button: isize, lay: &ButtonLayout) -> ButtonContent {
    let slot_type = unsafe {
        core::ptr::read_unaligned(core::ptr::with_exposed_provenance::<u8>(
            (button + lay.btn_type) as usize,
        ))
    };
    let item = unsafe {
        core::ptr::read_unaligned(core::ptr::with_exposed_provenance::<u32>(
            (button + lay.item) as usize,
        ))
    };
    let item2 = unsafe {
        core::ptr::read_unaligned(core::ptr::with_exposed_provenance::<u32>(
            (button + lay.item2) as usize,
        ))
    };
    let param = unsafe {
        core::ptr::read_unaligned(core::ptr::with_exposed_provenance::<i32>(
            (button + lay.param) as usize,
        ))
    };
    let spell = unsafe {
        core::ptr::read_unaligned(core::ptr::with_exposed_provenance::<i64>(
            (button + lay.spell) as usize,
        ))
    };
    let target = unsafe {
        core::ptr::read_unaligned(core::ptr::with_exposed_provenance::<u32>(
            (button + lay.target) as usize,
        ))
    };
    let (label, command) = if slot_type == TYPE_COMMAND_LINE {
        let lbl_p = core::ptr::with_exposed_provenance::<u8>((button + lay.command_label) as usize);
        let cmd_p = core::ptr::with_exposed_provenance::<u8>((button + lay.command) as usize);
        let (l, _) = unsafe { read_exo_bytes(lbl_p, MAX_EXO_LEN) };
        let (c, _) = unsafe { read_exo_bytes(cmd_p, MAX_EXO_LEN) };
        (l.to_vec(), c.to_vec())
    } else {
        (Vec::new(), Vec::new())
    };
    ButtonContent {
        slot_type,
        item,
        item2,
        param,
        spell,
        target,
        label,
        command,
    }
}

unsafe fn put_button_with(
    panel: isize,
    slot: u8,
    button: isize,
    c: &ButtonContent,
    ops: &SwapOps,
) {
    // SetButtonItem pairs into a slot already holding an item instead of replacing it, so clear first.
    unsafe { (ops.set_empty)(panel, slot) };
    match c.slot_type {
        1 => unsafe { (ops.set_item)(panel, slot, c.item, c.param, c.item2) },
        2 => unsafe { (ops.set_spell)(button, c.spell) },
        3 => unsafe { (ops.set_skill)(panel, slot, c.param) },
        4 => unsafe { (ops.set_feat)(panel, slot, c.param) },
        6 => unsafe { (ops.set_dialog)(panel, slot) },
        7 => unsafe { (ops.set_attack)(panel, slot) },
        8 => unsafe { (ops.set_emote)(panel, slot, c.param) },
        0x0a => unsafe { (ops.set_mode_toggle)(panel, slot, c.param) },
        TYPE_COMMAND_LINE => {
            let lbl = unsafe { ScopedExo::new(&c.label, ops.exo_init, ops.exo_dtor) };
            let cmd = unsafe { ScopedExo::new(&c.command, ops.exo_init, ops.exo_dtor) };
            unsafe { (ops.set_command)(button, lbl.as_isize(), cmd.as_isize()) };
        }
        0x25 => unsafe { (ops.set_roll_die)(panel, slot, c.param) },
        0x26 => unsafe { (ops.set_familiar)(panel, slot) },
        0x27 => unsafe { (ops.set_associate)(panel, slot, c.param >> 16, c.param as u16, c.target) },
        0x28 => unsafe { (ops.set_examine)(panel, slot) },
        0x29 => unsafe { (ops.set_barter)(panel, slot) },
        0x2a => unsafe { (ops.set_quick_chat)(panel, slot, c.param) },
        0x2b => unsafe { (ops.set_cancel_poly)(panel, slot, c.param) },
        0x2c => unsafe { (ops.set_sla)(button, c.spell) },
        _ => {}
    }
}

unsafe fn swap_slots_with(
    panel: isize,
    a: i32,
    b: i32,
    lay: &ButtonLayout,
    ops: &SwapOps,
) -> QuickbarSwapResult {
    let pa = lay.button_ptr(panel, a);
    let pb = lay.button_ptr(panel, b);
    if pa == 0 || pb == 0 || a == b {
        return QuickbarSwapResult::default();
    }
    let ca = unsafe { take_button_with(pa, lay) };
    let cb = unsafe { take_button_with(pb, lay) };
    if !movable_slot_type(ca.slot_type) || !movable_slot_type(cb.slot_type) {
        return QuickbarSwapResult::default();
    }
    let gate_ptr = core::ptr::with_exposed_provenance_mut::<i32>((panel + lay.send_gate) as usize);
    let gate = unsafe { core::ptr::read_unaligned(gate_ptr) };
    unsafe { core::ptr::write_unaligned(gate_ptr, 0) };
    unsafe {
        put_button_with(panel, a as u8, pa, &cb, ops);
        put_button_with(panel, b as u8, pb, &ca, ops);
        core::ptr::write_unaligned(gate_ptr, gate);
        (ops.send_button)(panel, pa);
        (ops.send_button)(panel, pb);
    }
    let got_a = unsafe {
        core::ptr::read_unaligned(core::ptr::with_exposed_provenance::<u8>(
            (pa + lay.btn_type) as usize,
        ))
    };
    let got_b = unsafe {
        core::ptr::read_unaligned(core::ptr::with_exposed_provenance::<u8>(
            (pb + lay.btn_type) as usize,
        ))
    };
    QuickbarSwapResult {
        status: if got_a == cb.slot_type && got_b == ca.slot_type { 1 } else { 2 },
        got_a,
        got_b,
        want_a: cb.slot_type,
        want_b: ca.slot_type,
    }
}

/// Swap engine quickbar slots `a` and `b` on `panel` (handling command-line macros by copying both owned
/// `CExoString`s before resetting) with `SendGate` suppressed around the setters and one server sync each.
pub unsafe fn swap_slots(panel: isize, a: i32, b: i32) -> QuickbarSwapResult {
    let Some(lay) = ButtonLayout::live() else {
        return QuickbarSwapResult::default();
    };
    let Some(ops) = SwapOps::live() else {
        return QuickbarSwapResult::default();
    };
    unsafe { swap_slots_with(panel, a, b, &lay, &ops) }
}

/// Write one non-string snapshot slot onto `panel`/`button` using the shared engine setter table.
/// Refuses non-snapshotable types (including command-line macros and DM buttons).
#[allow(clippy::too_many_arguments)]
pub unsafe fn put_snapshot_slot(
    panel: isize,
    slot: u8,
    button: isize,
    slot_type: u8,
    item: u32,
    item2: u32,
    param: i32,
    spell: i64,
    target: u32,
) -> bool {
    if panel == 0 || button == 0 || i32::from(slot) >= BUTTONS || !snapshot_slot_type(slot_type) {
        return false;
    }
    let Some(ops) = SwapOps::live() else {
        return false;
    };
    let c = ButtonContent {
        slot_type,
        item,
        item2,
        param,
        spell,
        target,
        label: Vec::new(),
        command: Vec::new(),
    };
    unsafe { put_button_with(panel, slot, button, &c, &ops) };
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::sync::atomic::AtomicUsize;

    const TEST_BUTTONS_OFF: isize = 0x10;
    const TEST_STRIDE: isize = 0x80;
    const TEST_SEND_GATE: isize = TEST_BUTTONS_OFF + (BUTTONS as isize) * TEST_STRIDE;
    const TEST_LAYOUT: ButtonLayout = ButtonLayout {
        buttons: TEST_BUTTONS_OFF,
        stride: TEST_STRIDE,
        send_gate: TEST_SEND_GATE,
        btn_type: 0x00,
        item: 0x04,
        item2: 0x08,
        param: 0x0c,
        spell: 0x10,
        target: 0x18,
        command: 0x20,
        command_label: 0x30,
    };

    static LIVE_EXO_ALLOCS: AtomicUsize = AtomicUsize::new(0);
    static SEND_COUNT: AtomicUsize = AtomicUsize::new(0);
    static SEND_SAW_GATE_NONZERO: AtomicUsize = AtomicUsize::new(0);
    static REFUSE_NEXT_CMD: AtomicBool = AtomicBool::new(false);

    unsafe extern "C" fn fake_exo_init(exo: isize, src: *mut u8, len: u32) {
        let p = core::ptr::with_exposed_provenance_mut::<u8>(exo as usize);
        let old = unsafe { core::ptr::read_unaligned(p.cast::<*mut u8>()) };
        let old_cap = unsafe { core::ptr::read_unaligned(p.add(12).cast::<u32>()) } as usize;
        if !old.is_null() && old_cap > 0 {
            let _ = unsafe { Box::from_raw(core::ptr::slice_from_raw_parts_mut(old, old_cap)) };
            LIVE_EXO_ALLOCS.fetch_sub(1, Ordering::Relaxed);
        }
        unsafe { core::ptr::write_bytes(p, 0, 16) };
        if len == 0 || src.is_null() || unsafe { *src } == 0 {
            return;
        }
        let n = len as usize;
        let mut buf = alloc::vec![0u8; n + 1].into_boxed_slice();
        unsafe { core::ptr::copy_nonoverlapping(src, buf.as_mut_ptr(), n) };
        buf[n] = 0;
        let raw_ptr = Box::into_raw(buf).cast::<u8>();
        LIVE_EXO_ALLOCS.fetch_add(1, Ordering::Relaxed);
        unsafe {
            core::ptr::write_unaligned(p.cast::<*mut u8>(), raw_ptr);
            core::ptr::write_unaligned(p.add(8).cast::<u32>(), len);
            core::ptr::write_unaligned(p.add(12).cast::<u32>(), (n + 1) as u32);
        }
    }

    unsafe extern "C" fn fake_exo_dtor(exo: isize) {
        let p = core::ptr::with_exposed_provenance_mut::<u8>(exo as usize);
        let old = unsafe { core::ptr::read_unaligned(p.cast::<*mut u8>()) };
        let old_cap = unsafe { core::ptr::read_unaligned(p.add(12).cast::<u32>()) } as usize;
        if !old.is_null() && old_cap > 0 {
            let _ = unsafe { Box::from_raw(core::ptr::slice_from_raw_parts_mut(old, old_cap)) };
            LIVE_EXO_ALLOCS.fetch_sub(1, Ordering::Relaxed);
        }
        unsafe { core::ptr::write_bytes(p, 0, 16) };
    }

    unsafe extern "C" fn fake_send_button(panel: isize, _button: isize) {
        let gate = unsafe {
            core::ptr::read_unaligned(core::ptr::with_exposed_provenance::<i32>(
                (panel + TEST_LAYOUT.send_gate) as usize,
            ))
        };
        if gate != 0 {
            SEND_SAW_GATE_NONZERO.fetch_add(1, Ordering::Relaxed);
            SEND_COUNT.fetch_add(1, Ordering::Relaxed);
        }
    }

    unsafe extern "C" fn fake_set_empty(panel: isize, slot: u8) {
        let b = TEST_LAYOUT.button_ptr(panel, i32::from(slot));
        unsafe {
            core::ptr::write_unaligned(
                core::ptr::with_exposed_provenance_mut::<u8>((b + TEST_LAYOUT.btn_type) as usize),
                0,
            );
            core::ptr::write_unaligned(
                core::ptr::with_exposed_provenance_mut::<i32>((b + TEST_LAYOUT.param) as usize),
                0,
            );
        }
        unsafe { fake_send_button(panel, b) };
    }

    unsafe extern "C" fn fake_set_feat(panel: isize, slot: u8, feat: i32) {
        let b = TEST_LAYOUT.button_ptr(panel, i32::from(slot));
        unsafe {
            core::ptr::write_unaligned(
                core::ptr::with_exposed_provenance_mut::<u8>((b + TEST_LAYOUT.btn_type) as usize),
                4,
            );
            core::ptr::write_unaligned(
                core::ptr::with_exposed_provenance_mut::<i32>((b + TEST_LAYOUT.param) as usize),
                feat,
            );
        }
        unsafe { fake_send_button(panel, b) };
    }

    unsafe extern "C" fn fake_set_command(button: isize, label: isize, command: isize) {
        if REFUSE_NEXT_CMD.swap(false, Ordering::Relaxed) {
            return;
        }
        let lbl_p = core::ptr::with_exposed_provenance::<u8>(label as usize);
        let cmd_p = core::ptr::with_exposed_provenance::<u8>(command as usize);
        let (lbl_bytes, _) = unsafe { read_exo_bytes(lbl_p, MAX_EXO_LEN) };
        let (cmd_bytes, _) = unsafe { read_exo_bytes(cmd_p, MAX_EXO_LEN) };
        let mut empty = [0u8; 1];
        unsafe {
            core::ptr::write_unaligned(
                core::ptr::with_exposed_provenance_mut::<u8>((button + TEST_LAYOUT.btn_type) as usize),
                TYPE_COMMAND_LINE,
            );
            fake_exo_init(
                button + TEST_LAYOUT.command_label,
                if lbl_bytes.is_empty() { empty.as_mut_ptr() } else { lbl_bytes.as_ptr().cast_mut() },
                lbl_bytes.len() as u32,
            );
            fake_exo_init(
                button + TEST_LAYOUT.command,
                if cmd_bytes.is_empty() { empty.as_mut_ptr() } else { cmd_bytes.as_ptr().cast_mut() },
                cmd_bytes.len() as u32,
            );
        }
    }

    unsafe extern "C" fn noop_item(_: isize, _: u8, _: u32, _: i32, _: u32) {}
    unsafe extern "C" fn noop_i32(_: isize, _: u8, _: i32) {}
    unsafe extern "C" fn noop_slot(_: isize, _: u8) {}
    unsafe extern "C" fn noop_assoc(_: isize, _: u8, _: i32, _: u16, _: u32) {}
    unsafe extern "C" fn noop_spell(_: isize, _: i64) {}

    fn test_ops() -> SwapOps {
        SwapOps {
            send_button: fake_send_button,
            set_empty: fake_set_empty,
            set_item: noop_item,
            set_skill: noop_i32,
            set_feat: fake_set_feat,
            set_dialog: noop_slot,
            set_attack: noop_slot,
            set_emote: noop_i32,
            set_mode_toggle: noop_i32,
            set_quick_chat: noop_i32,
            set_cancel_poly: noop_i32,
            set_familiar: noop_slot,
            set_examine: noop_slot,
            set_barter: noop_slot,
            set_roll_die: noop_i32,
            set_associate: noop_assoc,
            set_spell: noop_spell,
            set_sla: noop_spell,
            set_command: fake_set_command,
            exo_init: fake_exo_init,
            exo_dtor: fake_exo_dtor,
        }
    }

    fn seed_command(panel: isize, slot: i32, label: &[u8], command: &[u8]) {
        let b = TEST_LAYOUT.button_ptr(panel, slot);
        let mut empty = [0u8; 1];
        unsafe {
            core::ptr::write_unaligned(
                core::ptr::with_exposed_provenance_mut::<u8>((b + TEST_LAYOUT.btn_type) as usize),
                TYPE_COMMAND_LINE,
            );
            fake_exo_init(
                b + TEST_LAYOUT.command_label,
                if label.is_empty() { empty.as_mut_ptr() } else { label.as_ptr().cast_mut() },
                label.len() as u32,
            );
            fake_exo_init(
                b + TEST_LAYOUT.command,
                if command.is_empty() { empty.as_mut_ptr() } else { command.as_ptr().cast_mut() },
                command.len() as u32,
            );
        }
    }

    fn cleanup_panel_exos(panel: isize) {
        for slot in 0..BUTTONS {
            let b = TEST_LAYOUT.button_ptr(panel, slot);
            unsafe {
                fake_exo_dtor(b + TEST_LAYOUT.command_label);
                fake_exo_dtor(b + TEST_LAYOUT.command);
            }
        }
    }

    #[test]
    fn swap_command_line_macros_preserves_bytes_and_gates_sync() {
        let mut mem = alloc::vec![0u8; (TEST_SEND_GATE as usize) + 16];
        let panel = mem.as_mut_ptr().expose_provenance() as isize;
        let ops = test_ops();
        unsafe {
            core::ptr::write_unaligned(
                core::ptr::with_exposed_provenance_mut::<i32>((panel + TEST_LAYOUT.send_gate) as usize),
                1,
            );
        }

        // 1. Macro <-> Empty (with raw colour token & high Latin-1 bytes preserved byte-for-byte)
        let lbl_a: &[u8] = b"\x63\xfe\x80\x80Sit\x63\xfe\xfe\xfe";
        let cmd_a: &[u8] = b"/e sits by the caf\xe9";
        seed_command(panel, 0, lbl_a, cmd_a);
        SEND_COUNT.store(0, Ordering::Relaxed);
        SEND_SAW_GATE_NONZERO.store(0, Ordering::Relaxed);

        let r1 = unsafe { swap_slots_with(panel, 0, 5, &TEST_LAYOUT, &ops) };
        assert_eq!(r1, QuickbarSwapResult { status: 1, got_a: 0, got_b: TYPE_COMMAND_LINE, want_a: 0, want_b: TYPE_COMMAND_LINE });
        assert_eq!(SEND_COUNT.load(Ordering::Relaxed), 2);
        assert_eq!(SEND_SAW_GATE_NONZERO.load(Ordering::Relaxed), 2);

        let moved = unsafe { take_button_with(TEST_LAYOUT.button_ptr(panel, 5), &TEST_LAYOUT) };
        assert_eq!(moved.slot_type, TYPE_COMMAND_LINE);
        assert_eq!(moved.label, lbl_a);
        assert_eq!(moved.command, cmd_a);
        let cleared = unsafe { take_button_with(TEST_LAYOUT.button_ptr(panel, 0), &TEST_LAYOUT) };
        assert_eq!(cleared.slot_type, 0);

        // 2. Macro <-> Macro (must copy both strings before overwriting either button)
        seed_command(panel, 2, b"Wave", b"/e waves");
        let r2 = unsafe { swap_slots_with(panel, 5, 2, &TEST_LAYOUT, &ops) };
        assert_eq!(r2.status, 1);
        let at5 = unsafe { take_button_with(TEST_LAYOUT.button_ptr(panel, 5), &TEST_LAYOUT) };
        let at2 = unsafe { take_button_with(TEST_LAYOUT.button_ptr(panel, 2), &TEST_LAYOUT) };
        assert_eq!((at5.label.as_slice(), at5.command.as_slice()), (&b"Wave"[..], &b"/e waves"[..]));
        assert_eq!((at2.label.as_slice(), at2.command.as_slice()), (lbl_a, cmd_a));

        // 3. Macro <-> Feat
        unsafe { fake_set_feat(panel, 7, 42) };
        let r3 = unsafe { swap_slots_with(panel, 5, 7, &TEST_LAYOUT, &ops) };
        assert_eq!(r3.status, 1);
        let feat_now = unsafe { take_button_with(TEST_LAYOUT.button_ptr(panel, 5), &TEST_LAYOUT) };
        let macro_now = unsafe { take_button_with(TEST_LAYOUT.button_ptr(panel, 7), &TEST_LAYOUT) };
        assert_eq!((feat_now.slot_type, feat_now.param), (4, 42));
        assert_eq!((macro_now.slot_type, macro_now.label.as_slice(), macro_now.command.as_slice()), (TYPE_COMMAND_LINE, &b"Wave"[..], &b"/e waves"[..]));

        // 4. Empty-label / empty-command macro swaps without null-deref
        seed_command(panel, 8, b"", b"");
        let r4 = unsafe { swap_slots_with(panel, 8, 9, &TEST_LAYOUT, &ops) };
        assert_eq!(r4.status, 1);
        let at9 = unsafe { take_button_with(TEST_LAYOUT.button_ptr(panel, 9), &TEST_LAYOUT) };
        assert_eq!((at9.slot_type, at9.label.as_slice(), at9.command.as_slice()), (TYPE_COMMAND_LINE, &b""[..], &b""[..]));

        // 5. Macro <-> DM button (0x13) is refused untouched
        let dm_btn = TEST_LAYOUT.button_ptr(panel, 10);
        unsafe {
            core::ptr::write_unaligned(
                core::ptr::with_exposed_provenance_mut::<u8>((dm_btn + TEST_LAYOUT.btn_type) as usize),
                0x13,
            );
        }
        SEND_COUNT.store(0, Ordering::Relaxed);
        let r5 = unsafe { swap_slots_with(panel, 7, 10, &TEST_LAYOUT, &ops) };
        assert_eq!(r5.status, 0);
        assert_eq!(SEND_COUNT.load(Ordering::Relaxed), 0);

        // 6. Setter refusal reports status 2 with actual vs wanted types
        REFUSE_NEXT_CMD.store(true, Ordering::Relaxed);
        let r6 = unsafe { swap_slots_with(panel, 7, 11, &TEST_LAYOUT, &ops) };
        assert_eq!(r6, QuickbarSwapResult { status: 2, got_a: 0, got_b: 0, want_a: 0, want_b: TYPE_COMMAND_LINE });

        // 7. Command signature hash detects label and command edits
        let btn2 = TEST_LAYOUT.button_ptr(panel, 2);
        let sig1 = unsafe { command_button_sig_at(btn2, TEST_LAYOUT.command_label, TEST_LAYOUT.command) };
        seed_command(panel, 2, lbl_a, b"/e dances");
        let sig2 = unsafe { command_button_sig_at(btn2, TEST_LAYOUT.command_label, TEST_LAYOUT.command) };
        assert_ne!(sig1, sig2);

        cleanup_panel_exos(panel);
        assert_eq!(LIVE_EXO_ALLOCS.load(Ordering::Relaxed), 0);
    }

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
