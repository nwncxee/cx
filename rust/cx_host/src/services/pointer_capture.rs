//! Pure-Rust cursor capture service for mouse-look and free camera (`managed/Services/Camera/PointerCapture.cs`).
//!
//! Linux chains `SDL_ShowCursor` and tracks motion with `cx_core::pointer_track` (avoiding SDL 2.0.8 warp echoes);
//! Windows uses SDL relative mouse mode (`SDL_SetRelativeMouseMode`).

use core::ffi::c_void;
use core::sync::atomic::{AtomicBool, AtomicPtr, Ordering};

use cx_core::pointer_track::{CursorHoldState, PointerTrackState, cursor_hold_new, pointer_track_new};

use crate::engine_gen::{SymId, fns};
use crate::sdl::{SdlRawEvent, viewport_size};
use crate::service::HostContext;
use crate::sync::SpinMutex;

const OWN_TRACK: bool = !cfg!(target_os = "windows");

struct CaptureState {
    track: PointerTrackState,
    hold: CursorHoldState,
    window: isize,
    grab: i32,
    active: bool,
    chained: bool,
}

impl CaptureState {
    const fn new() -> Self {
        Self {
            track: PointerTrackState {
                last_x: 0,
                last_y: 0,
                w: 1,
                h: 1,
                target_x: 0,
                target_y: 0,
                stale: 0,
                lost: 0,
                warps: 0,
                dropped: 0,
                lost_total: 0,
                awaiting: 0,
                late: 0,
                warping: 0,
                reported: 0,
            },
            hold: CursorHoldState { want: 0, held: 0 },
            window: 0,
            grab: 0,
            active: false,
            chained: false,
        }
    }
}

static STATE: SpinMutex<CaptureState> = SpinMutex::new(CaptureState::new());
static NEXT_SHOW_CURSOR: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static HELD_FLAG: AtomicBool = AtomicBool::new(false);

#[repr(C)]
#[derive(Copy, Clone, Default)]
pub struct PointerCaptureStats {
    pub warps: i32,
    pub dropped: i32,
    pub lost_total: i32,
    pub own_track: u8,
    pub active: u8,
    pub held: u8,
    pub want_shown: i32,
}

#[inline]
fn show_raw(toggle: i32) -> i32 {
    if let Some(next) = unsafe { super::read_slot::<fns::SdlShowCursorFn>(&NEXT_SHOW_CURSOR) } {
        unsafe { next(toggle) }
    } else if let Some(f) = fns::sdl_show_cursor() {
        unsafe { f(toggle) }
    } else {
        0
    }
}

fn window_size_for(win: isize) -> (i32, i32) {
    let target = if win != 0 {
        win
    } else {
        fns::sdl_get_keyboard_focus().map_or(0, |f| unsafe { f() })
    };
    let (mut w, mut h) = (0i32, 0i32);
    if target != 0
        && let Some(get_sz) = fns::sdl_get_window_size()
    {
        unsafe { get_sz(target, &mut w, &mut h) };
    }
    if w <= 0 || h <= 0 {
        viewport_size()
    } else {
        (w, h)
    }
}

/// Chain `SDL_ShowCursor` once on Linux so cursor updates mid-look are deferred until release.
pub fn init(ctx: &mut HostContext<'_>) {
    if !OWN_TRACK {
        return;
    }
    let already = {
        let mut s = STATE.lock();
        if s.chained {
            true
        } else {
            s.chained = true;
            false
        }
    };
    if already {
        return;
    }
    if ctx.symbols.resolve(ctx.builds, SymId::SdlShowCursor) <= 0 {
        ctx.log.info("PointerCapture: SDL_ShowCursor unresolved -- the engine's cursor can show mid-look");
        return;
    }
    let next = ctx
        .hooks
        .chain_sym(SymId::SdlShowCursor, on_show_cursor as *const () as usize as isize, 0);
    NEXT_SHOW_CURSOR.store(next.cast::<c_void>(), Ordering::Release);
    if next.is_null() {
        ctx.log.info("PointerCapture: SDL_ShowCursor chain refused -- the engine's cursor can show mid-look");
    }
}

/// Begin capturing motion around `(x, y)`; `warped` records whether the cursor was warped to center first.
pub fn begin(x: i32, y: i32, warped: bool) {
    if !OWN_TRACK {
        if let Some(rel) = fns::sdl_set_relative_mouse_mode() {
            unsafe { rel(1) };
        }
        return;
    }
    let (need_activate, prev_win) = {
        let s = STATE.lock();
        (!s.active, s.window)
    };
    if need_activate {
        let shown = show_raw(-1);
        show_raw(0);
        let win = fns::sdl_get_keyboard_focus().map_or(0, |f| unsafe { f() });
        let grab = if win != 0 {
            let g = fns::sdl_get_window_grab().map_or(0, |f| unsafe { f(win) });
            if let Some(set_grab) = fns::sdl_set_window_grab() {
                unsafe { set_grab(win, 1) };
            }
            g
        } else {
            0
        };
        let mut s = STATE.lock();
        s.active = true;
        s.hold.begin(shown);
        HELD_FLAG.store(true, Ordering::Release);
        s.window = win;
        s.grab = grab;
    }
    let win = if prev_win != 0 { prev_win } else { STATE.lock().window };
    let (w, h) = window_size_for(win);
    {
        let mut s = STATE.lock();
        s.track.begin(x, y, w, h, warped);
    }
    if warped && let Some(warp_fn) = fns::sdl_warp_mouse_in_window() {
        unsafe { warp_fn(0, x, y) };
    }
}

/// Release pointer capture and restore the cursor visibility and window grab state.
pub fn end() {
    if !OWN_TRACK {
        if let Some(rel) = fns::sdl_set_relative_mouse_mode() {
            unsafe { rel(0) };
        }
        return;
    }
    let restore = {
        let mut s = STATE.lock();
        if !s.active {
            return;
        }
        s.active = false;
        HELD_FLAG.store(false, Ordering::Release);
        let want = s.hold.end();
        let win = s.window;
        let grab = s.grab;
        s.window = 0;
        (want, win, grab)
    };
    show_raw(restore.0);
    if restore.1 != 0
        && let Some(set_grab) = fns::sdl_set_window_grab()
    {
        unsafe { set_grab(restore.1, restore.2) };
    }
}

/// Read one captured motion event delta `(dx, dy)` in pixels; `None` for stale/lost warp echoes.
pub fn delta(ev: isize) -> Option<(i32, i32)> {
    if ev == 0 {
        return None;
    }
    let raw = SdlRawEvent::new(ev);
    if !OWN_TRACK {
        let dx = unsafe { raw.xrel() };
        let dy = unsafe { raw.yrel() };
        return Some((dx, dy));
    }
    let win = STATE.lock().window;
    let (w, h) = window_size_for(win);
    let x = unsafe { raw.mouse_x() };
    let y = unsafe { raw.mouse_y() };
    let (res, log_ignored) = {
        let mut s = STATE.lock();
        s.track.size(w, h);
        let res = s.track.feed(x, y);
        let ignored = s.track.lost >= 2 && s.track.warping == 0 && s.track.reported == 0;
        if ignored {
            s.track.reported = 1;
        }
        (res, ignored)
    };
    if res.warp != 0
        && let Some(warp_fn) = fns::sdl_warp_mouse_in_window()
    {
        unsafe { warp_fn(0, res.wx, res.wy) };
    }
    if log_ignored {
        crate::log::global_info(
            "PointerCapture: the window system ignored cursor warps; a look now stops at the window edge",
        );
    }
    if res.moved != 0 {
        Some((res.dx, res.dy))
    } else {
        None
    }
}

pub fn stats() -> PointerCaptureStats {
    let s = STATE.lock();
    PointerCaptureStats {
        warps: s.track.warps,
        dropped: s.track.dropped,
        lost_total: s.track.lost_total,
        own_track: u8::from(OWN_TRACK),
        active: u8::from(s.active),
        held: s.hold.held,
        want_shown: s.hold.want,
    }
}

pub fn reset_for_test() {
    let mut s = STATE.lock();
    s.track = pointer_track_new();
    s.hold = cursor_hold_new();
    s.window = 0;
    s.grab = 0;
    s.active = false;
    s.chained = false;
    HELD_FLAG.store(false, Ordering::Release);
    NEXT_SHOW_CURSOR.store(core::ptr::null_mut(), Ordering::Release);
}

unsafe extern "C" fn on_show_cursor(toggle: i32) -> i32 {
    if HELD_FLAG.load(Ordering::Acquire) {
        return STATE.lock().hold.ask(toggle);
    }
    show_raw(toggle)
}
