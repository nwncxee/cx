//! Live pure-Rust `RustService` implementations for `UiHostService` (`SwapBuffers`, `nk_sdl_render`,
//! `Camera::RenderScene`, resize-at schedule, GUI scale sync, game-gate walk, gear gating, GL hand-back)
//! AND `EngineTtfGuard` (`CAuroraTTFTexture::Load` hook validating untrusted `.ttf` directly via
//! `cx_core::var_font` without bouncing through C#).

use alloc::format;
use core::ffi::c_void;
use core::sync::atomic::{AtomicBool, AtomicPtr, Ordering};

use cx_core::ui::host::{
    RESIZE_ACT_ARM, RESIZE_ACT_HALVE, RESIZE_ACT_NONE, RESIZE_ACT_RESTORE, TTF_ACT_ALLOW_UNVALIDATED,
    TTF_ACT_ALLOW_VALIDATED, TTF_ACT_REFUSE, game_gate_compute, gear_surface_active as core_gear_surface,
    gui_scale_sync, resize_schedule_step, resize_target_width, ttf_bake_params_valid_bits,
    ttf_guard_decision, ttf_resource_size_valid,
};
use cx_core::formats::var_font::sfnt_validate_untrusted_font;

use crate::engine::builds;
use crate::platform::clock::{monotonic_ticks, tick_frequency};
use crate::engine::engine_gen::fns::{AuroraTtfLoadFn, CameraRenderSceneFn, NkSdlRenderFn, SwapBuffersFn};
use crate::engine::engine_gen::views::{CAuroraTTFTexture, CGuiInGame, CGuiPanel, Camera};
use crate::engine::engine_gen::{LayoutId, SymId, fns};
use crate::runtime::game_gate;
use crate::runtime::log::{global_always, global_info};
use crate::runtime::service::{HostContext, RustService};
use crate::platform::sync::{LazyGlobal, SpinMutex};

/// Outside Alloy's camera priority, so world-anchored windows draw after the view finishes.
pub const VIEW_CHAIN_PRIORITY: i32 = 20;

/// Nuklear flush chain priority (below-NUI before flush, above-NUI/popup after flush).
pub const NK_CHAIN_PRIORITY: i32 = 20;

/// `GL_ARRAY_BUFFER` enum value passed to `RenderInterface::BindBuffer(GL_ARRAY_BUFFER, 0)`.
const GL_ARRAY_BUFFER: u32 = 0x8892;

/// `CGuiModalPanel::Deactivate` plain-close code (same as Options panel Resume button).
const PLAIN_CLOSE: i32 = 0;

/// Managed frame-present callback: `(window, nk_hooked, under_drawn)`.
pub type OnSwapFrameCb = unsafe extern "C" fn(isize, u8, u8);

/// Managed nuklear-flush callback: `(aa, under_drawn) -> handled (1 = Alloy off flushed, 0 = Alloy on)`.
pub type OnNkFlushCb = unsafe extern "C" fn(f32, u8) -> u8;

/// Managed world-view under-GUI callback: `() -> drew (1 = Alloy off drew UnderGui, 0 = Alloy on)`.
pub type OnWorldUnderGuiCb = unsafe extern "C" fn() -> u8;

#[repr(C)]
#[derive(Copy, Clone, Default)]
pub struct UiHostManagedCallbacks {
    pub on_swap_frame: usize,
    pub on_nk_flush: usize,
    pub on_world_under_gui: usize,
}

#[derive(Copy, Clone, Default)]
struct ResizeHostState {
    resize_at: i32,
    step: u8,
    saved_w: i32,
    start_ticks: i64,
    armed: bool,
    disabled: bool,
}

#[derive(Copy, Clone, Default, Eq, PartialEq)]
struct GateSig {
    win: isize,
    opt: bool,
    hud: bool,
    fade: bool,
    menu: bool,
    options: bool,
}

// ---- UiHostService statics ----

static APP_MANAGER_SYM: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static ORIG_SWAP: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static SLOT_NK_RENDER: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static SLOT_CAMERA_RENDER: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

static CB_ON_SWAP: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static CB_ON_NK_FLUSH: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static CB_ON_WORLD_UNDER_GUI: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

static SWAP_HOOKED: AtomicBool = AtomicBool::new(false);
static NK_HOOKED: AtomicBool = AtomicBool::new(false);
static VIEW_HOOKED: AtomicBool = AtomicBool::new(false);
static UNDER_DRAWN: AtomicBool = AtomicBool::new(false);
static HAND_BACK_OWED: AtomicBool = AtomicBool::new(false);

static RESIZE_STATE: LazyGlobal<SpinMutex<ResizeHostState>> = LazyGlobal::new();
static GATE_SIG: LazyGlobal<SpinMutex<GateSig>> = LazyGlobal::new();

// ---- EngineTtfGuard statics ----

static ORIG_TTF_LOAD: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static TTF_RES_MAN_SYM: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static TTF_CAN_VALIDATE: AtomicBool = AtomicBool::new(false);
static TTF_WARNED_SKIP: AtomicBool = AtomicBool::new(false);
static TTF_HOOKED: AtomicBool = AtomicBool::new(false);

#[inline]
fn resize_state() -> &'static SpinMutex<ResizeHostState> {
    RESIZE_STATE.get_or_init(|| {
        SpinMutex::new(ResizeHostState {
            resize_at: -1,
            step: 0,
            saved_w: 0,
            start_ticks: 0,
            armed: false,
            disabled: false,
        })
    })
}

#[inline]
fn gate_sig() -> &'static SpinMutex<GateSig> {
    GATE_SIG.get_or_init(|| SpinMutex::new(GateSig::default()))
}

#[inline]
fn store_cb(slot: &AtomicPtr<c_void>, addr: usize) {
    slot.store(core::ptr::with_exposed_provenance_mut(addr), Ordering::Release);
}

pub fn set_callbacks(cbs: &UiHostManagedCallbacks) {
    store_cb(&CB_ON_SWAP, cbs.on_swap_frame);
    store_cb(&CB_ON_NK_FLUSH, cbs.on_nk_flush);
    store_cb(&CB_ON_WORLD_UNDER_GUI, cbs.on_world_under_gui);
}

#[inline]
pub fn swap_hooked() -> bool {
    SWAP_HOOKED.load(Ordering::Acquire)
}

#[inline]
pub fn nk_hooked() -> bool {
    NK_HOOKED.load(Ordering::Acquire)
}

#[inline]
pub fn view_hooked() -> bool {
    VIEW_HOOKED.load(Ordering::Acquire)
}

#[inline]
pub fn ttf_guard_hooked() -> bool {
    TTF_HOOKED.load(Ordering::Acquire)
}

#[inline]
pub fn call_swap_orig(window: isize) {
    if let Some(orig) = unsafe { crate::services::read_trampoline::<SwapBuffersFn>(&ORIG_SWAP) } {
        unsafe { orig(window) };
    }
}

#[inline]
pub fn call_nk_next(aa: f32) {
    if let Some(next) = unsafe { crate::services::read_slot::<NkSdlRenderFn>(&SLOT_NK_RENDER) } {
        unsafe { next(aa) };
    }
}

#[inline]
pub fn owe_hand_back() {
    HAND_BACK_OWED.store(true, Ordering::Release);
}

#[inline]
pub fn hand_back_owed() -> bool {
    HAND_BACK_OWED.load(Ordering::Acquire)
}

/// Resync `GLRender`'s shadow state cache and unbind `GL_ARRAY_BUFFER` after raw GL in the engine context.
pub fn hand_back() {
    HAND_BACK_OWED.store(false, Ordering::Release);
    if let Some(reset) = fns::ri_reset_render_states() {
        unsafe { reset() };
    }
    if let Some(bind) = fns::ri_bind_buffer() {
        unsafe { bind(GL_ARRAY_BUFFER, 0) };
    }
}

/// Return the live `CClientExoAppInternal*`, or `0` if unresolved or null.
#[inline]
pub fn live_internal_ptr() -> isize {
    if APP_MANAGER_SYM.load(Ordering::Acquire).is_null() {
        let sym = crate::engine::symbols::resolve_sym(SymId::AppManager);
        if sym > 0 {
            APP_MANAGER_SYM.store(
                core::ptr::with_exposed_provenance_mut(sym as usize),
                Ordering::Release,
            );
        }
    }
    unsafe { crate::services::live_internal(&APP_MANAGER_SYM) }.ptr
}

#[inline]
unsafe fn shown_options_panel(gui: CGuiInGame) -> isize {
    if gui.is_null() {
        return 0;
    }
    let pnl = unsafe { gui.options_panel() };
    if pnl != 0 && unsafe { CGuiPanel::new(pnl).state() } == 1 {
        pnl
    } else {
        0
    }
}

/// Live read of `CGuiInGame::toggledOff`: true when the player has hidden the HUD (`H`),
/// avoiding the up-to-one-frame lag before `refresh_gate()` runs on render.
pub fn live_hud_hidden() -> bool {
    let intern_ptr = live_internal_ptr();
    let intern = crate::engine::engine_gen::views::CClientExoAppInternal::new(intern_ptr);
    if intern.is_null() {
        return false;
    }
    let gui = unsafe { intern.in_game_gui() };
    !gui.is_null() && unsafe { gui.toggled_off() } != 0
}

/// Recompute `GameGate` flags from the live engine pointers and publish to `crate::game_gate`.
/// Returns `true` on the `in_module: true -> false` transition (caller clears `ServerPolicy`).
pub fn refresh_gate() -> bool {
    let intern_ptr = live_internal_ptr();
    let intern = crate::engine::engine_gen::views::CClientExoAppInternal::new(intern_ptr);
    let gui = if intern.is_null() {
        CGuiInGame::new(0)
    } else {
        unsafe { intern.in_game_gui() }
    };
    let win = if gui.is_null() {
        0
    } else {
        unsafe { gui.chat_window() }
    };
    let opt = !intern.is_null() && unsafe { intern.options_panel_open() } != 0;
    let hud = !gui.is_null() && unsafe { gui.toggled_off() } != 0;
    let fade_off = builds::offset(LayoutId::InGameGuiFadePanel);
    let fade_panel = if gui.is_null() || fade_off == 0 {
        CGuiPanel::new(0)
    } else {
        unsafe { gui.fade_panel() }
    };
    let fade_shown = !fade_panel.is_null() && unsafe { fade_panel.state() } == 1;
    let has_menu = !intern.is_null() && unsafe { intern.main_menu_panel() } != 0;
    let options_shown = unsafe { shown_options_panel(gui) } != 0;

    let flags = game_gate_compute(win != 0, opt, hud, fade_shown, has_menu, options_shown);

    game_gate::set_in_game_gui(core::ptr::with_exposed_provenance_mut(gui.ptr as usize));
    game_gate::set_in_module(flags.in_module);
    game_gate::set_in_world(flags.in_world);
    game_gate::set_in_game(flags.in_game);
    game_gate::set_at_main_menu(flags.at_main_menu);
    game_gate::set_options_open(flags.options_open);
    game_gate::set_screen_fade(flags.screen_fade);

    let sig = GateSig {
        win,
        opt,
        hud,
        fade: flags.screen_fade,
        menu: flags.at_main_menu,
        options: flags.options_open,
    };
    let mut prev = gate_sig().lock();
    if *prev != sig {
        let left_module = prev.win != 0 && win == 0;
        *prev = sig;
        drop(prev);
        let reached = !intern.is_null() && unsafe { intern.reached_main_menu() } != 0;
        global_info(&format!(
            "[uigate] win=0x{:x} opt={} hud={} fade={} menu={} options={} reached={} -> inGame={} inModule={}",
            win as usize,
            opt,
            hud,
            flags.screen_fade,
            flags.at_main_menu,
            flags.options_open,
            reached,
            flags.in_game,
            flags.in_module,
        ));
        left_module
    } else {
        false
    }
}

/// Close the in-game Options panel via `CGuiModalPanel::Deactivate(pnl, 0)` (gear release resume).
pub fn resume_from_options() -> bool {
    let intern_ptr = live_internal_ptr();
    let intern = crate::engine::engine_gen::views::CClientExoAppInternal::new(intern_ptr);
    let gui = if intern.is_null() {
        CGuiInGame::new(0)
    } else {
        unsafe { intern.in_game_gui() }
    };
    let pnl = if !gui.is_null() && unsafe { gui.chat_window() } != 0 {
        unsafe { shown_options_panel(gui) }
    } else {
        0
    };
    if pnl == 0 {
        return false;
    }
    let Some(deactivate) = fns::gui_modal_panel_deactivate() else {
        global_always(
            "UiHostService: !! CGuiModalPanel::Deactivate unresolved -- the gear cannot close the game menu",
        );
        return false;
    };
    global_info("UiHostService: gear released over the Options panel -- resuming the game");
    unsafe { deactivate(pnl, PLAIN_CLOSE) };
    true
}

/// Read live `CAurora::GetGUIScale()` and sync with `current_scale` (floor 1.0, hysteresis 0.001).
pub fn sync_gui_scale(current_scale: f32) -> f32 {
    let Some(get_scale) = fns::get_gui_scale() else {
        return current_scale;
    };
    let raw = unsafe { get_scale() };
    gui_scale_sync(raw, current_scale)
}

/// True when the settings gear surface is active (main menu or in-game Options panel).
#[inline]
pub fn gear_surface_active() -> bool {
    core_gear_surface(game_gate::at_main_menu(), game_gate::options_open())
}

/// Pull the engine's resize path on the `general.resizeat` schedule (halve width, then restore).
pub fn resize_tick(window: isize, boot_resize_at: i32) {
    let mut st = resize_state().lock();
    if st.disabled {
        return;
    }
    if st.resize_at < 0 {
        st.resize_at = boot_resize_at.clamp(0, 3600);
    }
    let now = monotonic_ticks();
    let freq = tick_frequency().clamp(1, 10_000_000_000);
    let elapsed = if st.armed { now.saturating_sub(st.start_ticks) } else { 0 };
    let act = resize_schedule_step(st.resize_at, st.step, window != 0, st.armed, elapsed, freq);
    match act {
        RESIZE_ACT_NONE => {}
        RESIZE_ACT_ARM => {
            st.start_ticks = now;
            st.armed = true;
        }
        RESIZE_ACT_HALVE | RESIZE_ACT_RESTORE => {
            let half = act == RESIZE_ACT_HALVE;
            st.step = st.step.saturating_add(1);
            let (Some(get_sz), Some(set_sz)) = (fns::sdl_get_window_size(), fns::sdl_set_window_size()) else {
                st.resize_at = 0;
                st.disabled = true;
                drop(st);
                global_always(
                    "[resizeat] SDL_SetWindowSize/SDL_GetWindowSize did not resolve -- no resize this run",
                );
                return;
            };
            let mut w = 0i32;
            let mut h = 0i32;
            unsafe { get_sz(window, &mut w, &mut h) };
            let (new_w, new_saved) = resize_target_width(half, w.max(0), st.saved_w.max(0));
            st.saved_w = new_saved;
            drop(st);
            let verb = if half { "halving" } else { "restoring" };
            global_always(&format!(
                "[resizeat] {verb}: window -> {new_w}x{h} (SDL_SetWindowSize)"
            ));
            unsafe { set_sz(window, new_w, h) };
        }
        _ => {}
    }
}

// ---- Native Hook Trampolines: UiHostService ----

unsafe extern "C" fn on_swap_buffers(window: isize) {
    let nk_is_hooked = NK_HOOKED.load(Ordering::Acquire);
    let under_was_drawn = UNDER_DRAWN.swap(false, Ordering::AcqRel);
    if let Some(cb) = unsafe { crate::services::read_trampoline::<OnSwapFrameCb>(&CB_ON_SWAP) } {
        unsafe { cb(window, u8::from(nk_is_hooked), u8::from(under_was_drawn)) };
    } else {
        call_swap_orig(window);
    }
}

unsafe extern "C" fn on_nk_render(aa: f32) {
    if let Some(cb) = unsafe { crate::services::read_trampoline::<OnNkFlushCb>(&CB_ON_NK_FLUSH) } {
        let under = UNDER_DRAWN.load(Ordering::Acquire);
        if unsafe { cb(aa, u8::from(under)) } != 0 {
            UNDER_DRAWN.store(true, Ordering::Release);
            return;
        }
    }
    call_nk_next(aa);
}

unsafe extern "C" fn on_render_scene(cam: isize) {
    if let Some(next) = unsafe { crate::services::read_slot::<CameraRenderSceneFn>(&SLOT_CAMERA_RENDER) } {
        unsafe { next(cam) };
    }
    if cam == 0 {
        return;
    }
    let scene = unsafe { Camera::new(cam).scene() };
    if scene.is_null() || unsafe { scene.bsp_root() } == 0 {
        return;
    }
    if UNDER_DRAWN.load(Ordering::Acquire) {
        return;
    }
    if let Some(cb) = unsafe { crate::services::read_trampoline::<OnWorldUnderGuiCb>(&CB_ON_WORLD_UNDER_GUI) }
        && unsafe { cb() } != 0
    {
        UNDER_DRAWN.store(true, Ordering::Release);
    }
}

// ---- Native Hook Trampoline: EngineTtfGuard (100% pure Rust, zero C# bounce) ----

#[inline]
unsafe fn refuse_ttf(out_data: isize, reason: &str) {
    global_always(&format!(
        "EngineTtfGuard: refused CAuroraTTFTexture::Load -- {reason}"
    ));
    if out_data != 0 {
        unsafe {
            core::ptr::write_unaligned(
                core::ptr::with_exposed_provenance_mut::<isize>(out_data as usize),
                0,
            )
        };
    }
}

#[allow(clippy::too_many_arguments)]
unsafe extern "C" fn on_aurora_ttf_load(
    self_ptr: isize,
    height: f32,
    codepoints: *mut i32,
    count: i32,
    contrast: f32,
    outline_bright: f32,
    outline_opacity: f32,
    out_data: isize,
) {
    let Some(orig) = (unsafe { crate::services::read_trampoline::<AuroraTtfLoadFn>(&ORIG_TTF_LOAD) }) else {
        return;
    };
    let params_ok = ttf_bake_params_valid_bits(height.to_bits(), count);
    if !params_ok {
        unsafe {
            refuse_ttf(
                out_data,
                &format!("invalid bake parameters (height={height}, count={count})"),
            )
        };
        return;
    }
    let can_val = TTF_CAN_VALIDATE.load(Ordering::Acquire);
    let mut has_res = false;
    let mut sfnt_ok = false;
    let mut res_size = 0i32;
    let mut res_tag = 0u32;

    if self_ptr != 0 && can_val {
        let sym_ptr = TTF_RES_MAN_SYM.load(Ordering::Acquire);
        let res_man = if !sym_ptr.is_null() {
            unsafe { core::ptr::read_unaligned(sym_ptr.cast::<isize>()) }
        } else {
            0
        };
        let res = unsafe { CAuroraTTFTexture::new(self_ptr).res() };
        if res_man != 0 && !res.is_null() {
            has_res = true;
            if let Some(demand) = fns::res_man_demand() {
                unsafe { demand(res_man, res.ptr) };
            }
            let data = unsafe { res.data() };
            let size = unsafe { res.size() };
            res_size = size;
            sfnt_ok = if ttf_resource_size_valid(data != 0, size) {
                let slice = unsafe {
                    core::slice::from_raw_parts(
                        core::ptr::with_exposed_provenance::<u8>(data as usize),
                        size as usize,
                    )
                };
                if slice.len() >= 4 {
                    res_tag = u32::from_be_bytes([slice[0], slice[1], slice[2], slice[3]]);
                }
                sfnt_validate_untrusted_font(slice)
            } else {
                false
            };
            if let Some(release) = fns::res_man_release() {
                unsafe { release(res_man, res.ptr) };
            }
        }
    }

    match ttf_guard_decision(params_ok, can_val, has_res, sfnt_ok) {
        TTF_ACT_REFUSE => {
            unsafe {
                refuse_ttf(
                    out_data,
                    &format!("TTF resource failed SFNT validation ({res_size} bytes, tag=0x{res_tag:08x})"),
                )
            };
            return;
        }
        TTF_ACT_ALLOW_UNVALIDATED => {
            if can_val && !TTF_WARNED_SKIP.swap(true, Ordering::AcqRel) {
                global_always(
                    "EngineTtfGuard: a CAuroraTTFTexture::Load ran unvalidated -- no texture, resman or resource to read (logged once)",
                );
            }
        }
        TTF_ACT_ALLOW_VALIDATED | _ => {}
    }

    unsafe {
        orig(
            self_ptr,
            height,
            codepoints,
            count,
            contrast,
            outline_bright,
            outline_opacity,
            out_data,
        )
    };
}

// ---- RustService Implementations ----

pub struct EngineTtfGuardRustService;

impl RustService for EngineTtfGuardRustService {
    fn name(&self) -> &'static str {
        "EngineTtfGuard"
    }

    fn initialize(&mut self, ctx: &mut HostContext<'_>) -> Result<(), &'static str> {
        let res_man_sym = ctx.symbols.resolve(ctx.builds, SymId::ExoResMan);
        TTF_RES_MAN_SYM.store(
            if res_man_sym > 0 {
                core::ptr::with_exposed_provenance_mut(res_man_sym as usize)
            } else {
                core::ptr::null_mut()
            },
            Ordering::Release,
        );
        let can_val = res_man_sym > 0
            && fns::res_man_demand().is_some()
            && fns::res_man_release().is_some();
        TTF_CAN_VALIDATE.store(can_val, Ordering::Release);

        let orig = unsafe { ctx.hooks.install_aurora_ttf_load(on_aurora_ttf_load) };
        crate::services::store_opt_fn(&ORIG_TTF_LOAD, orig);
        let hooked = orig.is_some();
        TTF_HOOKED.store(hooked, Ordering::Release);

        if !hooked {
            ctx.log.always(
                "EngineTtfGuard: NOT active -- CAuroraTTFTexture::Load could not be hooked; server .ttf reach stb_truetype unvalidated",
            );
        } else if !can_val {
            ctx.log.always(
                "EngineTtfGuard: NOT active -- CExoResMan global or Demand/Release unresolved; server .ttf reach stb_truetype unvalidated",
            );
        } else {
            ctx.log
                .info("EngineTtfGuard: CAuroraTTFTexture::Load guarded with SFNT validation");
        }
        Ok(())
    }
}

pub struct UiHostRustService;

impl RustService for UiHostRustService {
    fn name(&self) -> &'static str {
        "UiHostService"
    }

    fn initialize(&mut self, ctx: &mut HostContext<'_>) -> Result<(), &'static str> {
        let app_mgr = ctx.symbols.resolve(ctx.builds, SymId::AppManager);
        APP_MANAGER_SYM.store(
            if app_mgr > 0 {
                core::ptr::with_exposed_provenance_mut(app_mgr as usize)
            } else {
                core::ptr::null_mut()
            },
            Ordering::Release,
        );
        // Warm cold-resolved engine function pointers once at init.
        let _ = ctx.symbols.resolve(ctx.builds, SymId::GetGuiScale);
        let _ = ctx.symbols.resolve(ctx.builds, SymId::RiResetRenderStates);
        let _ = ctx.symbols.resolve(ctx.builds, SymId::RiBindBuffer);
        let _ = ctx.symbols.resolve(ctx.builds, SymId::SdlGetWindowSize);
        let _ = ctx.symbols.resolve(ctx.builds, SymId::SdlSetWindowSize);
        let _ = ctx.symbols.resolve(ctx.builds, SymId::GuiModalPanelDeactivate);

        let swap_orig = unsafe { ctx.hooks.install_swap_buffers(on_swap_buffers) };
        crate::services::store_opt_fn(&ORIG_SWAP, swap_orig);
        let swap_ok = swap_orig.is_some();
        SWAP_HOOKED.store(swap_ok, Ordering::Release);
        ctx.log.info(if swap_ok {
            "UiHostService: frame present owned (SwapBuffers) -- driving the window registry"
        } else {
            "UiHostService: frame present not installed (Install returned Zero: symbol unresolved or already hooked)"
        });

        let nk_slot = unsafe { ctx.hooks.chain_nk_sdl_render(on_nk_render, NK_CHAIN_PRIORITY) };
        SLOT_NK_RENDER.store(nk_slot.cast(), Ordering::Release);
        let nk_ok = !nk_slot.is_null();
        NK_HOOKED.store(nk_ok, Ordering::Release);
        ctx.log.info(if nk_ok {
            "UiHostService: window roll-call straddles NUI (chained on nk_sdl_render)"
        } else {
            "UiHostService: nk_sdl_render unavailable -- every layer draws at the present (above NUI)"
        });

        let view_slot = unsafe {
            ctx.hooks
                .chain_camera_render_scene(on_render_scene, VIEW_CHAIN_PRIORITY)
        };
        SLOT_CAMERA_RENDER.store(view_slot.cast(), Ordering::Release);
        let view_ok = !view_slot.is_null();
        VIEW_HOOKED.store(view_ok, Ordering::Release);
        ctx.log.info(if view_ok {
            "UiHostService: world-anchored windows draw on the world view, under the game's panels"
        } else {
            "UiHostService: Camera::RenderScene unavailable -- world-anchored windows draw over the game's panels"
        });

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ui_host_service_flags_hand_back_and_gear_gating() {
        owe_hand_back();
        assert!(hand_back_owed());
        hand_back();
        assert!(!hand_back_owed());

        game_gate::set_at_main_menu(false);
        game_gate::set_options_open(false);
        assert!(!gear_surface_active());
        game_gate::set_at_main_menu(true);
        assert!(gear_surface_active());
        game_gate::set_at_main_menu(false);
        game_gate::set_options_open(true);
        assert!(gear_surface_active());
        game_gate::set_options_open(false);
    }

    #[test]
    fn ttf_guard_trampoline_rejects_bad_params_and_clears_out_data() {
        static CALLED: AtomicBool = AtomicBool::new(false);
        unsafe extern "C" fn fake_orig(
            _: isize,
            _: f32,
            _: *mut i32,
            _: i32,
            _: f32,
            _: f32,
            _: f32,
            _: isize,
        ) {
            CALLED.store(true, Ordering::Release);
        }
        CALLED.store(false, Ordering::Release);
        crate::services::store_opt_fn(&ORIG_TTF_LOAD, Some(fake_orig as AuroraTtfLoadFn));
        TTF_CAN_VALIDATE.store(false, Ordering::Release);

        let mut out_val: isize = 0x1234;
        let out_ptr = (&raw mut out_val) as isize;
        // Invalid height (> 1024) must refuse and zero out_data without calling orig.
        unsafe {
            on_aurora_ttf_load(0, 2048.0, core::ptr::null_mut(), 16, 0.0, 0.0, 0.0, out_ptr);
        }
        assert!(!CALLED.load(Ordering::Acquire));
        assert_eq!(out_val, 0);

        // Invalid count (< 0) must refuse.
        out_val = 0x5678;
        unsafe {
            on_aurora_ttf_load(0, 16.0, core::ptr::null_mut(), -1, 0.0, 0.0, 0.0, out_ptr);
        }
        assert!(!CALLED.load(Ordering::Acquire));
        assert_eq!(out_val, 0);

        // Valid params with can_validate=false calls orig.
        unsafe {
            on_aurora_ttf_load(0, 16.0, core::ptr::null_mut(), 16, 0.0, 0.0, 0.0, out_ptr);
        }
        assert!(CALLED.load(Ordering::Acquire));
        ORIG_TTF_LOAD.store(core::ptr::null_mut(), Ordering::Release);
    }
}
