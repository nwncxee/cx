//! Live pure-Rust `FramePumpRustService` and `sdl_window` native-handle bridge
//! (`managed/Graphics/FramePump.cs`, `managed/Graphics/SdlWindow.cs`).
//!
//! Registers a native `PrePresent` priority-10 callback (`"FramePump.deferred"`) onto
//! `FrameHost`, drives the Verus-verified `FramePumpState`, invokes the registered managed
//! deferred-work callback when work is due, and resolves `SDL_GetVersion` / `SDL_GetWindowWMInfo`
//! directly through `cx_host::symbols` for Vulkan surface creation on Linux X11 and Windows.

use core::ffi::c_void;
use core::sync::atomic::{AtomicBool, AtomicPtr, Ordering};

use cx_core::graphics::infra::{
    FramePumpState, clear_work_ran, mark_work_ran, new_frame_pump_state, on_frame_step, work_due as core_work_due,
};

use crate::runtime::service::{HostContext, RustService};
use crate::services::{read_trampoline, store_opt_fn};
use crate::platform::sync::{LazyGlobal, SpinMutex};

/// `FramePhase.PrePresent` index in `FrameHost`.
pub const PHASE_PRE_PRESENT: usize = 1;

/// Priority on `PrePresent`: runs after every other pre-present participant has had its say.
pub const FRAME_PUMP_PRIORITY: i32 = 10;

/// Managed deferred-work callback invoked at most once per frame.
pub type DeferredWorkCb = unsafe extern "C" fn();

static STATE: LazyGlobal<SpinMutex<FramePumpState>> = LazyGlobal::new();
static DEBUG_MODE: AtomicBool = AtomicBool::new(false);
static DEFERRED_CB: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

#[inline]
fn state_lock() -> &'static SpinMutex<FramePumpState> {
    STATE.get_or_init(|| SpinMutex::new(new_frame_pump_state()))
}

/// Live `RustService` backing `CX.Graphics.FramePump`.
pub struct FramePumpRustService;

impl RustService for FramePumpRustService {
    fn name(&self) -> &'static str {
        "FramePump"
    }

    fn initialize(&mut self, ctx: &mut HostContext<'_>) -> Result<(), &'static str> {
        let ok = ctx.frames.register_native(
            PHASE_PRE_PRESENT,
            FRAME_PUMP_PRIORITY,
            on_frame_tick,
            0,
            "FramePump.deferred",
        );
        if !ok {
            return Err("FramePump: FrameHost already sealed");
        }
        ctx.log
            .info("FramePump: armed -- the frame's deferred work runs at the present");
        Ok(())
    }
}

unsafe extern "C" fn on_frame_tick(_ctx: usize) {
    on_frame();
}

/// True once the first present has occurred (`FramePump.Available`).
#[inline]
pub fn available() -> bool {
    state_lock().lock().available
}

/// Set `available` (bridge setter for managed callers).
#[inline]
pub fn set_available(v: bool) {
    state_lock().lock().available = v;
}

/// Presents counted since boot (`FramePump.Presents`).
#[inline]
pub fn presents() -> i32 {
    state_lock().lock().presents
}

/// True while deferred work has not yet run this frame (`FramePump.WorkDue`).
#[inline]
pub fn work_due() -> bool {
    let st = state_lock().lock();
    core_work_due(&st)
}

/// Session-locked GPU debug flag (`alloy.gpudebug=1`, `FramePump.Debug`).
#[inline]
pub fn debug() -> bool {
    DEBUG_MODE.load(Ordering::Acquire)
}

/// Set session-locked GPU debug flag (`FramePump.Initialize`).
#[inline]
pub fn set_debug(v: bool) {
    DEBUG_MODE.store(v, Ordering::Release);
}

/// Install or clear the managed deferred-work callback (`FramePump.Deferred`).
#[inline]
pub fn set_deferred_cb(cb: Option<DeferredWorkCb>) {
    store_opt_fn(&DEFERRED_CB, cb);
}

/// Override the per-frame `work_ran` latch (used by `FramePump.SelfCheck`).
#[inline]
pub fn set_work_ran_for_selfcheck(ran: bool) {
    let mut st = state_lock().lock();
    if ran {
        mark_work_ran(&mut st);
    } else {
        clear_work_ran(&mut st);
    }
}

/// Run the registered deferred-work callback and mark work ran for the current frame.
/// Returns `true` iff a callback was installed and executed; returns `false` without marking
/// `work_ran` when no callback is installed.
pub fn run_deferred() -> bool {
    let Some(cb) = (unsafe { read_trampoline::<DeferredWorkCb>(&DEFERRED_CB) }) else {
        return false;
    };
    unsafe { cb() };
    let mut st = state_lock().lock();
    mark_work_ran(&mut st);
    true
}

/// Per-frame present entry (`FramePump.OnFrame`): advances `presents`, latches `available`,
/// runs deferred work if still owed, and resets the latch for the next frame.
pub fn on_frame() {
    let out = {
        let mut st = state_lock().lock();
        on_frame_step(&mut st)
    };
    if out.became_available {
        crate::runtime::log::global_always(
            "FramePump: the render device is up -- the frame's deferred work runs from here",
        );
    }
    if out.should_run_deferred {
        let _ = run_deferred();
        let mut st = state_lock().lock();
        clear_work_ran(&mut st);
    }
}

/// Reset global `FramePump` state (unit tests only).
#[cfg(test)]
pub fn reset_for_test() {
    *state_lock().lock() = new_frame_pump_state();
    DEBUG_MODE.store(false, Ordering::Release);
    set_deferred_cb(None);
}

/// Native SDL window tracker and WM handle extractor (`managed/Graphics/SdlWindow.cs`).
pub mod sdl_window {
    use core::sync::atomic::{AtomicUsize, Ordering};

    use cx_core::graphics::infra::{
        SDL_WM_ERR_NO_WINDOW, SDL_WM_ERR_REFUSED, SDL_WM_ERR_UNRESOLVED, SdlWmResult,
        sdl_wm_extract,
    };

    use crate::engine::engine_gen::SymId;

    /// C signature of `SDL_GetVersion(SDL_version *ver)`.
    pub type SdlGetVersionFn = unsafe extern "C" fn(ver: *mut u8);

    /// C signature of `SDL_GetWindowWMInfo(SDL_Window *window, SDL_SysWMinfo *info)`.
    pub type SdlGetWindowWmInfoFn = unsafe extern "C" fn(window: usize, info: *mut u8) -> i32;

    /// ABI-compatible `SDL_SysWMinfo` layout for Linux x86_64 (X11) and Windows x86_64 (HWND),
    /// matching `SdlWindow.SysWmInfo` with 64-byte union tail.
    #[repr(C)]
    #[derive(Copy, Clone, Default)]
    pub struct SysWmInfo {
        pub major: u8,
        pub minor: u8,
        pub patch: u8,
        pub subsystem: i32,
        pub h0: usize,
        pub h1: usize,
        pub rest: [u64; 6],
    }

    static NOTED_WINDOW: AtomicUsize = AtomicUsize::new(0);

    /// Record the non-null `SDL_Window*` passed to the engine's swap (`SdlWindow.Note`).
    #[inline]
    pub fn note_window(window: usize) {
        if window != 0 {
            NOTED_WINDOW.store(window, Ordering::Release);
        }
    }

    /// Return the last noted `SDL_Window*` (or `0` if none yet).
    #[inline]
    pub fn noted_window() -> usize {
        NOTED_WINDOW.load(Ordering::Acquire)
    }

    /// Clear the noted `SDL_Window*` (unit tests only).
    #[cfg(test)]
    pub fn clear_window_for_test() {
        NOTED_WINDOW.store(0, Ordering::Release);
    }

    /// Query native window handles using explicit `SDL_GetVersion` / `SDL_GetWindowWMInfo`
    /// function pointers and platform selector.
    pub fn native_handles_with(
        win: usize,
        ver_fn: SdlGetVersionFn,
        info_fn: SdlGetWindowWmInfoFn,
        is_windows: bool,
    ) -> SdlWmResult {
        if win == 0 {
            return SdlWmResult {
                err: SDL_WM_ERR_NO_WINDOW,
                _pad0: 0,
                _pad1: 0,
                _pad2: 0,
                subsystem: 0,
                display: 0,
                window: 0,
            };
        }
        let mut info = SysWmInfo::default();
        unsafe {
            ver_fn((&mut info as *mut SysWmInfo).cast::<u8>());
            if info_fn(win, (&mut info as *mut SysWmInfo).cast::<u8>()) == 0 {
                return SdlWmResult {
                    err: SDL_WM_ERR_REFUSED,
                    _pad0: 0,
                    _pad1: 0,
                    _pad2: 0,
                    subsystem: 0,
                    display: 0,
                    window: 0,
                };
            }
        }
        sdl_wm_extract(is_windows, info.subsystem, info.h0, info.h1)
    }

    /// Query native X11 `(display, window)` or Windows `(0, HWND)` for the noted `SDL_Window*`
    /// via resolved `SymId::SdlGetVersion` and `SymId::SdlGetWindowWmInfo`.
    pub fn native_handles() -> SdlWmResult {
        let win = NOTED_WINDOW.load(Ordering::Acquire);
        if win == 0 {
            return SdlWmResult {
                err: SDL_WM_ERR_NO_WINDOW,
                _pad0: 0,
                _pad1: 0,
                _pad2: 0,
                subsystem: 0,
                display: 0,
                window: 0,
            };
        }
        let ver_addr = crate::engine::symbols::resolve_sym(SymId::SdlGetVersion);
        let info_addr = crate::engine::symbols::resolve_sym(SymId::SdlGetWindowWmInfo);
        if ver_addr <= 0 || info_addr <= 0 {
            return SdlWmResult {
                err: SDL_WM_ERR_UNRESOLVED,
                _pad0: 0,
                _pad1: 0,
                _pad2: 0,
                subsystem: 0,
                display: 0,
                window: 0,
            };
        }
        let ver_fn: SdlGetVersionFn = unsafe {
            core::mem::transmute::<*const (), SdlGetVersionFn>(
                core::ptr::with_exposed_provenance::<()>(ver_addr as usize),
            )
        };
        let info_fn: SdlGetWindowWmInfoFn = unsafe {
            core::mem::transmute::<*const (), SdlGetWindowWmInfoFn>(
                core::ptr::with_exposed_provenance::<()>(info_addr as usize),
            )
        };
        native_handles_with(win, ver_fn, info_fn, cfg!(target_os = "windows"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::mem::{offset_of, size_of};
    use core::sync::atomic::AtomicI32;

    use cx_core::graphics::infra::{
        SDL_SYSWM_WINDOWS, SDL_SYSWM_X11, SDL_WM_ERR_NO_WINDOW, SDL_WM_ERR_NULL_HANDLE,
        SDL_WM_ERR_REFUSED, SDL_WM_ERR_WRONG_SUBSYSTEM, SDL_WM_OK,
    };

    use crate::runtime::hooks::FunchookApi;
    use crate::runtime::log::NullLogSink;
    use crate::platform::image::ImageIdentity;
    use crate::runtime::service::HostRuntime;

    static DEFERRED_CALLS: AtomicI32 = AtomicI32::new(0);

    unsafe extern "C" fn test_deferred_cb() {
        DEFERRED_CALLS.fetch_add(1, Ordering::AcqRel);
    }

    unsafe extern "C" fn mock_sdl_version(ver: *mut u8) {
        unsafe {
            *ver = 2;
            *ver.add(1) = 28;
            *ver.add(2) = 5;
        }
    }

    unsafe extern "C" fn mock_sdl_wm_x11(_win: usize, info: *mut u8) -> i32 {
        let p = info.cast::<sdl_window::SysWmInfo>();
        unsafe {
            assert_eq!((*p).major, 2);
            (*p).subsystem = SDL_SYSWM_X11;
            (*p).h0 = 0x1000_2000;
            (*p).h1 = 0x0000_4242;
        }
        1
    }

    unsafe extern "C" fn mock_sdl_wm_win(_win: usize, info: *mut u8) -> i32 {
        let p = info.cast::<sdl_window::SysWmInfo>();
        unsafe {
            (*p).subsystem = SDL_SYSWM_WINDOWS;
            (*p).h0 = 0xDEAD_BEEF;
            (*p).h1 = 0x1234_5678;
        }
        1
    }

    unsafe extern "C" fn mock_sdl_wm_null_x11(_win: usize, info: *mut u8) -> i32 {
        let p = info.cast::<sdl_window::SysWmInfo>();
        unsafe {
            (*p).subsystem = SDL_SYSWM_X11;
            (*p).h0 = 0x1000_2000;
            (*p).h1 = 0;
        }
        1
    }

    unsafe extern "C" fn mock_sdl_wm_refuse(_win: usize, _info: *mut u8) -> i32 {
        0
    }

    #[test]
    fn frame_pump_service_registers_and_runs_deferred_contract() {
        reset_for_test();
        DEFERRED_CALLS.store(0, Ordering::Release);

        let id = ImageIdentity {
            key: alloc::string::String::from(if cfg!(target_os = "windows") {
                "29431F05E0F2461A8BECCFC9E80D8F271"
            } else {
                "3e2500a82e0c32008d24c3e74bbff3021da5e1b7"
            }),
            image_lo: 0x0040_0000,
            image_hi: 0x0400_0000,
            pe_stamp: 0x68E4_08BC,
            base: 0x0040_0000,
        };
        let mut rt = HostRuntime::with_sources(
            &[(
                "builds/test.tsv",
                "name\t8193.37-17\nlinux\t3e2500a82e0c32008d24c3e74bbff3021da5e1b7\nwindows\t29431F05E0F2461A8BECCFC9E80D8F271\n",
            )],
            id,
            FunchookApi::default(),
        );
        let mut svc = FramePumpRustService;
        assert_eq!(rt.init_services(&mut [&mut svc], &NullLogSink), 1);
        assert_eq!(rt.frames.ordered_names(PHASE_PRE_PRESENT), ["FramePump.deferred"]);

        // Debug flag toggle.
        assert!(!debug());
        set_debug(true);
        assert!(debug());
        set_debug(false);

        // No deferred callback: run_deferred does not mark work ran.
        assert!(work_due());
        assert!(!run_deferred());
        assert!(work_due());

        // SelfCheck contract: work owed -> runs once -> no longer owed -> boundary re-owes.
        set_deferred_cb(Some(test_deferred_cb));
        assert!(run_deferred());
        assert_eq!(DEFERRED_CALLS.load(Ordering::Acquire), 1);
        assert!(!work_due());

        // Seal and run PrePresent: work already ran this frame so deferred is NOT called again,
        // available latches true, presents increments to 1, and work is owed again for next frame.
        rt.seal_frames();
        rt.frames.run_phase(PHASE_PRE_PRESENT, None);
        assert!(available());
        assert_eq!(presents(), 1);
        assert_eq!(DEFERRED_CALLS.load(Ordering::Acquire), 1);
        assert!(work_due());

        // Next PrePresent: work was owed, so deferred runs once and is owed again afterwards.
        rt.frames.run_phase(PHASE_PRE_PRESENT, None);
        assert_eq!(presents(), 2);
        assert_eq!(DEFERRED_CALLS.load(Ordering::Acquire), 2);
        assert!(work_due());

        // Selfcheck helper overrides work_ran directly.
        set_work_ran_for_selfcheck(true);
        assert!(!work_due());
        set_work_ran_for_selfcheck(false);
        assert!(work_due());

        reset_for_test();
    }

    #[test]
    fn sdl_window_layout_and_handle_extraction() {
        assert_eq!(offset_of!(sdl_window::SysWmInfo, subsystem), 4);
        assert_eq!(offset_of!(sdl_window::SysWmInfo, h0), 8);
        assert_eq!(offset_of!(sdl_window::SysWmInfo, h1), 16);
        assert_eq!(size_of::<sdl_window::SysWmInfo>(), 72);

        sdl_window::clear_window_for_test();
        assert_eq!(sdl_window::noted_window(), 0);
        assert_eq!(sdl_window::native_handles().err, SDL_WM_ERR_NO_WINDOW);

        sdl_window::note_window(0);
        assert_eq!(sdl_window::noted_window(), 0);
        sdl_window::note_window(0xCAFE);
        assert_eq!(sdl_window::noted_window(), 0xCAFE);

        let x_ok = sdl_window::native_handles_with(0xCAFE, mock_sdl_version, mock_sdl_wm_x11, false);
        assert_eq!(x_ok.err, SDL_WM_OK);
        assert_eq!(x_ok.display, 0x1000_2000);
        assert_eq!(x_ok.window, 0x0000_4242);

        let w_ok = sdl_window::native_handles_with(0xCAFE, mock_sdl_version, mock_sdl_wm_win, true);
        assert_eq!(w_ok.err, SDL_WM_OK);
        assert_eq!(w_ok.display, 0);
        assert_eq!(w_ok.window, 0xDEAD_BEEF);

        let wrong = sdl_window::native_handles_with(0xCAFE, mock_sdl_version, mock_sdl_wm_x11, true);
        assert_eq!(wrong.err, SDL_WM_ERR_WRONG_SUBSYSTEM);
        assert_eq!(wrong.subsystem, SDL_SYSWM_X11);

        let null_h =
            sdl_window::native_handles_with(0xCAFE, mock_sdl_version, mock_sdl_wm_null_x11, false);
        assert_eq!(null_h.err, SDL_WM_ERR_NULL_HANDLE);

        let refused =
            sdl_window::native_handles_with(0xCAFE, mock_sdl_version, mock_sdl_wm_refuse, false);
        assert_eq!(refused.err, SDL_WM_ERR_REFUSED);

        sdl_window::clear_window_for_test();
    }
}
