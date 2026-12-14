//! Pure-Rust cursor capture service for mouse-look, free camera, HUD-hidden cursor hiding, and
//! software-cursor OS pointer suppression (`managed/Services/Camera/PointerCapture.cs`).
//!
//! Both Linux and Windows chain `SDL_ShowCursor` so engine cursor updates stay deferred while the
//! cursor is held hidden (during mouse-look on Linux, while HUD-hidden cursor suppression is
//! active on either OS, or while the engine's software cursor `gui_mouse` is active on either OS).
//! Linux tracks capture motion with `cx_core::pointer_track` (avoiding SDL 2.0.8 warp echoes);
//! Windows uses SDL relative mouse mode (`SDL_SetRelativeMouseMode`).

use core::ffi::c_void;
use core::sync::atomic::{AtomicBool, AtomicPtr, Ordering};

use cx_core::ui::pointer_track::{CursorHoldState, PointerTrackState, cursor_hold_new, pointer_track_new};

use crate::engine::engine_gen::{SymId, fns};
use crate::platform::sdl::{SdlRawEvent, viewport_size};
use crate::runtime::service::HostContext;
use crate::platform::sync::SpinMutex;

const OWN_TRACK: bool = !cfg!(target_os = "windows");

struct CaptureState {
    track: PointerTrackState,
    hold: CursorHoldState,
    window: isize,
    grab: i32,
    active: bool,
    hud_hidden: bool,
    software_cursor: bool,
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
            hud_hidden: false,
            software_cursor: false,
            chained: false,
        }
    }
}

static STATE: SpinMutex<CaptureState> = SpinMutex::new(CaptureState::new());
static NEXT_SHOW_CURSOR: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static NEXT_REFRESH_MOUSE_MODEL: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static HELD_FLAG: AtomicBool = AtomicBool::new(false);
static HUD_HIDDEN_FLAG: AtomicBool = AtomicBool::new(false);
static SOFTWARE_CURSOR_FLAG: AtomicBool = AtomicBool::new(false);

#[inline]
pub(crate) const fn cursor_should_hold(
    own_track: bool,
    capture_active: bool,
    hud_hidden: bool,
    software_cursor: bool,
) -> bool {
    (own_track && capture_active) || hud_hidden || software_cursor
}

#[inline]
pub fn hud_hidden() -> bool {
    HUD_HIDDEN_FLAG.load(Ordering::Acquire)
}

#[inline]
pub fn software_cursor() -> bool {
    SOFTWARE_CURSOR_FLAG.load(Ordering::Acquire)
}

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
    if let Some(next) = unsafe { crate::services::read_slot::<fns::SdlShowCursorFn>(&NEXT_SHOW_CURSOR) } {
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

/// Chain `SDL_ShowCursor` and `CGuiMan::RefreshMouseModel` once so engine cursor updates stay
/// deferred while held hidden and the OS pointer stays hidden while the software cursor is active.
pub fn init(ctx: &mut HostContext<'_>) {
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
    if ctx.symbols.resolve(ctx.builds, SymId::ExoInput) <= 0
        || ctx.symbols.resolve(ctx.builds, SymId::GetMouseMode) <= 0
        || ctx.symbols.resolve(ctx.builds, SymId::GuiManRefreshMouseModel) <= 0
    {
        ctx.log.info("PointerCapture: software-cursor OS pointer suppression unavailable (mouse-mode symbols unresolved)");
        return;
    }
    let next_refresh = ctx.hooks.chain_sym(
        SymId::GuiManRefreshMouseModel,
        on_refresh_mouse_model as *const () as usize as isize,
        0,
    );
    NEXT_REFRESH_MOUSE_MODEL.store(next_refresh.cast::<c_void>(), Ordering::Release);
    if next_refresh.is_null() {
        ctx.log.info("PointerCapture: CGuiMan::RefreshMouseModel chain refused -- windowed software cursor may show the OS pointer");
    }
}

fn acquire_cursor_hold() {
    let shown = show_raw(-1);
    show_raw(0);
    let undo = {
        let mut s = STATE.lock();
        if s.hold.held == 0 && cursor_should_hold(OWN_TRACK, s.active, s.hud_hidden, s.software_cursor) {
            s.hold.begin(shown);
            HELD_FLAG.store(true, Ordering::Release);
            None
        } else if s.hold.held == 0 {
            Some(shown)
        } else {
            None
        }
    };
    if let Some(prev) = undo {
        show_raw(prev);
    }
}

fn sync_hold_after_change(need_acquire: bool, release_want: Option<i32>) {
    if need_acquire {
        acquire_cursor_hold();
    } else if let Some(want) = release_want {
        show_raw(want);
    }
}

fn compute_hold_transition(s: &mut CaptureState) -> (bool, Option<i32>) {
    let want_hold = cursor_should_hold(OWN_TRACK, s.active, s.hud_hidden, s.software_cursor);
    if want_hold && s.hold.held == 0 {
        (true, None)
    } else if !want_hold && s.hold.held != 0 {
        HELD_FLAG.store(false, Ordering::Release);
        (false, Some(s.hold.end()))
    } else {
        (false, None)
    }
}

/// Hold or release the OS cursor for HUD-hidden cursor suppression without affecting pointer capture.
pub fn set_hud_hidden(hidden: bool) {
    if HUD_HIDDEN_FLAG.load(Ordering::Acquire) == hidden {
        return;
    }
    let (need_acquire, release_want) = {
        let mut s = STATE.lock();
        if s.hud_hidden == hidden {
            HUD_HIDDEN_FLAG.store(hidden, Ordering::Release);
            return;
        }
        s.hud_hidden = hidden;
        HUD_HIDDEN_FLAG.store(hidden, Ordering::Release);
        compute_hold_transition(&mut s)
    };
    sync_hold_after_change(need_acquire, release_want);
}

/// Hold or release the OS cursor while the engine's software cursor (`gui_mouse`) is active.
///
/// `CClientExoAppInternal::SetMouseMode` only calls `CGuiMan::HideMouse` when fullscreen, so in
/// windowed mode `SDL_ShowCursor` remains enabled and leaves the OS hardware pointer visible on
/// top of the rendered software cursor.
pub fn set_software_cursor(active: bool) {
    if SOFTWARE_CURSOR_FLAG.load(Ordering::Acquire) == active {
        return;
    }
    let (need_acquire, release_want) = {
        let mut s = STATE.lock();
        if s.software_cursor == active {
            SOFTWARE_CURSOR_FLAG.store(active, Ordering::Release);
            return;
        }
        s.software_cursor = active;
        SOFTWARE_CURSOR_FLAG.store(active, Ordering::Release);
        compute_hold_transition(&mut s)
    };
    sync_hold_after_change(need_acquire, release_want);
}

/// Begin capturing motion around `(x, y)`; `warped` records whether the cursor was warped to center first.
pub fn begin(x: i32, y: i32, warped: bool) {
    if !OWN_TRACK {
        if let Some(rel) = fns::sdl_set_relative_mouse_mode() {
            unsafe { rel(1) };
        }
        return;
    }
    let (need_activate, need_hold, prev_win) = {
        let s = STATE.lock();
        (!s.active, s.hold.held == 0, s.window)
    };
    if need_activate {
        let shown = if need_hold {
            let sh = show_raw(-1);
            show_raw(0);
            Some(sh)
        } else {
            None
        };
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
        if let Some(sh) = shown && s.hold.held == 0 {
            s.hold.begin(sh);
            HELD_FLAG.store(true, Ordering::Release);
        }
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

/// Release pointer capture and restore the cursor visibility (unless HUD-hidden holds it) and window grab state.
pub fn end() {
    if !OWN_TRACK {
        if let Some(rel) = fns::sdl_set_relative_mouse_mode() {
            unsafe { rel(0) };
        }
        return;
    }
    let (release_want, win, grab) = {
        let mut s = STATE.lock();
        if !s.active {
            return;
        }
        s.active = false;
        let release_want =
            if !cursor_should_hold(OWN_TRACK, s.active, s.hud_hidden, s.software_cursor)
                && s.hold.held != 0
            {
                HELD_FLAG.store(false, Ordering::Release);
                Some(s.hold.end())
            } else {
                None
            };
        let win = s.window;
        let grab = s.grab;
        s.window = 0;
        (release_want, win, grab)
    };
    if let Some(want) = release_want {
        show_raw(want);
    }
    if win != 0
        && let Some(set_grab) = fns::sdl_set_window_grab()
    {
        unsafe { set_grab(win, grab) };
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
        crate::runtime::log::global_info(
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
    s.hud_hidden = false;
    s.software_cursor = false;
    s.chained = false;
    HELD_FLAG.store(false, Ordering::Release);
    HUD_HIDDEN_FLAG.store(false, Ordering::Release);
    SOFTWARE_CURSOR_FLAG.store(false, Ordering::Release);
    NEXT_SHOW_CURSOR.store(core::ptr::null_mut(), Ordering::Release);
    NEXT_REFRESH_MOUSE_MODEL.store(core::ptr::null_mut(), Ordering::Release);
}

unsafe extern "C" fn on_show_cursor(toggle: i32) -> i32 {
    if HELD_FLAG.load(Ordering::Acquire) {
        return STATE.lock().hold.ask(toggle);
    }
    show_raw(toggle)
}

unsafe extern "C" fn on_refresh_mouse_model(gui_man: isize) {
    if let Some(next) =
        unsafe { crate::services::read_slot::<fns::GuiManRefreshMouseModelFn>(&NEXT_REFRESH_MOUSE_MODEL) }
    {
        unsafe { next(gui_man) };
    }
    set_software_cursor(crate::platform::sdl::software_cursor_active());
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::sync::atomic::AtomicI32;

    static TEST_LOCK: SpinMutex<()> = SpinMutex::new(());
    static FAKE_CURSOR_SHOWN: AtomicI32 = AtomicI32::new(1);

    unsafe extern "C" fn fake_show_cursor(toggle: i32) -> i32 {
        if toggle < 0 {
            return FAKE_CURSOR_SHOWN.load(Ordering::Acquire);
        }
        let v = if toggle > 0 { 1 } else { 0 };
        FAKE_CURSOR_SHOWN.store(v, Ordering::Release);
        v
    }

    #[test]
    fn cursor_should_hold_covers_linux_and_windows_matrix() {
        for own_track in [true, false] {
            for capture_active in [false, true] {
                for hud_hidden in [false, true] {
                    for software_cursor in [false, true] {
                        let expected =
                            (own_track && capture_active) || hud_hidden || software_cursor;
                        assert_eq!(
                            cursor_should_hold(
                                own_track,
                                capture_active,
                                hud_hidden,
                                software_cursor,
                            ),
                            expected,
                            "own_track={own_track} capture={capture_active} hud={hud_hidden} sw={software_cursor}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn hud_hidden_hold_survives_capture_toggle_and_engine_show_cursor() {
        let _guard = TEST_LOCK.lock();
        reset_for_test();
        FAKE_CURSOR_SHOWN.store(1, Ordering::Release);
        let mut slot: isize = (fake_show_cursor as *const () as usize) as isize;
        NEXT_SHOW_CURSOR.store((&raw mut slot).cast::<c_void>(), Ordering::Release);

        // Sequence A: HUD hidden -> engine tries to show cursor -> capture begin/end (Alt) -> HUD shown.
        set_hud_hidden(true);
        assert!(hud_hidden());
        assert_eq!(FAKE_CURSOR_SHOWN.load(Ordering::Acquire), 0);
        assert_eq!((stats().held, stats().want_shown), (1, 1));

        // Engine SetMouseCursor calls SDL_ShowCursor(1) on hover: must stay hidden and remember want=1.
        assert_eq!(unsafe { on_show_cursor(1) }, 0);
        assert_eq!(FAKE_CURSOR_SHOWN.load(Ordering::Acquire), 0);
        assert_eq!(stats().want_shown, 1);

        // Entering and leaving capture while HUD is hidden must not clobber want=1 or unhide the cursor.
        begin(500, 300, false);
        assert_eq!(FAKE_CURSOR_SHOWN.load(Ordering::Acquire), 0);
        assert_eq!((stats().held, stats().want_shown), (1, 1));
        end();
        assert_eq!(FAKE_CURSOR_SHOWN.load(Ordering::Acquire), 0);
        assert_eq!((stats().held, stats().want_shown), (1, 1));

        // Unhiding HUD restores cursor to want=1.
        set_hud_hidden(false);
        assert!(!hud_hidden());
        assert_eq!(FAKE_CURSOR_SHOWN.load(Ordering::Acquire), 1);
        assert_eq!(stats().held, 0);

        // Sequence B (Linux capture + HUD hide): capture begins -> HUD hides -> Alt releases capture -> cursor stays hidden until HUD returns.
        if OWN_TRACK {
            begin(500, 300, false);
            assert_eq!(FAKE_CURSOR_SHOWN.load(Ordering::Acquire), 0);
            set_hud_hidden(true);
            end();
            assert_eq!(FAKE_CURSOR_SHOWN.load(Ordering::Acquire), 0);
            assert_eq!((stats().held, stats().want_shown), (1, 1));
            set_hud_hidden(false);
            assert_eq!(FAKE_CURSOR_SHOWN.load(Ordering::Acquire), 1);
            assert_eq!(stats().held, 0);

            // Sequence C: capture begins -> HUD hides -> HUD returns while capture still active -> stays hidden until capture ends.
            begin(500, 300, false);
            set_hud_hidden(true);
            set_hud_hidden(false);
            assert_eq!(FAKE_CURSOR_SHOWN.load(Ordering::Acquire), 0);
            assert_eq!(stats().held, 1);
            end();
            assert_eq!(FAKE_CURSOR_SHOWN.load(Ordering::Acquire), 1);
            assert_eq!(stats().held, 0);
        }

        reset_for_test();
    }

    #[test]
    fn software_cursor_hides_os_pointer_and_survives_capture_and_hud_toggles() {
        let _guard = TEST_LOCK.lock();
        reset_for_test();
        FAKE_CURSOR_SHOWN.store(1, Ordering::Release);
        let mut slot: isize = (fake_show_cursor as *const () as usize) as isize;
        NEXT_SHOW_CURSOR.store((&raw mut slot).cast::<c_void>(), Ordering::Release);

        // Windowed boot/toggle into software cursor: SDL_ShowCursor starts at 1 and must be forced to 0.
        set_software_cursor(true);
        assert!(software_cursor());
        assert_eq!(FAKE_CURSOR_SHOWN.load(Ordering::Acquire), 0);
        assert_eq!((stats().held, stats().want_shown), (1, 1));

        // Stray SDL_ShowCursor(1) while in software cursor mode stays suppressed.
        assert_eq!(unsafe { on_show_cursor(1) }, 0);
        assert_eq!(FAKE_CURSOR_SHOWN.load(Ordering::Acquire), 0);

        // HUD-hidden and mouse-look capture toggles must not leak the OS pointer when they end.
        set_hud_hidden(true);
        set_hud_hidden(false);
        assert_eq!(FAKE_CURSOR_SHOWN.load(Ordering::Acquire), 0);
        assert_eq!(stats().held, 1);
        begin(500, 300, false);
        end();
        assert_eq!(FAKE_CURSOR_SHOWN.load(Ordering::Acquire), 0);
        assert_eq!(stats().held, 1);

        // Switching back to hardware cursor while HUD is hidden keeps OS pointer hidden until HUD returns.
        set_hud_hidden(true);
        set_software_cursor(false);
        assert!(!software_cursor());
        assert_eq!(FAKE_CURSOR_SHOWN.load(Ordering::Acquire), 0);
        assert_eq!(stats().held, 1);
        assert_eq!(unsafe { on_show_cursor(1) }, 0);
        set_hud_hidden(false);
        assert_eq!(FAKE_CURSOR_SHOWN.load(Ordering::Acquire), 1);
        assert_eq!(stats().held, 0);

        // Fullscreen mode switch (engine already called HideMouse -> SDL_ShowCursor(0) before RefreshMouseModel):
        // releasing software cursor keeps 0 until the engine's RefreshMouseCursor calls SDL_ShowCursor(1).
        FAKE_CURSOR_SHOWN.store(0, Ordering::Release);
        set_software_cursor(true);
        assert_eq!((FAKE_CURSOR_SHOWN.load(Ordering::Acquire), stats().held, stats().want_shown), (0, 1, 0));
        set_software_cursor(false);
        assert_eq!((FAKE_CURSOR_SHOWN.load(Ordering::Acquire), stats().held), (0, 0));
        assert_eq!(unsafe { on_show_cursor(1) }, 1);
        assert_eq!(FAKE_CURSOR_SHOWN.load(Ordering::Acquire), 1);

        reset_for_test();
    }
}
