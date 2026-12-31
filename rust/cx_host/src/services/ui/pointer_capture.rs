//! Pure-Rust cursor capture service for mouse-look, free camera, HUD-hidden cursor hiding, and
//! software-cursor OS pointer suppression (`managed/Services/Camera/PointerCapture.cs`).
//!
//! Both Linux and Windows chain `SDL_ShowCursor` so engine cursor updates stay deferred while the
//! cursor is held hidden (during mouse-look on Linux, while HUD-hidden cursor suppression is
//! active on either OS, or while the engine's software cursor `gui_mouse` is active on either OS).
//!
//! On Linux, relative capture reads XInput2 `XI_RawMotion` on a dedicated X11 display connection
//! (per-`sourceid` relative gating + Verus-verified subpixel accumulation) so zero mid-drag
//! `XWarpPointer` calls are needed once locked; when XInput2 is unavailable or an absolute pointing
//! device is active, it falls back seamlessly to Verus-verified `PointerTrackState` (single
//! in-flight warp, XWayland unemulated snapback recovery, cross-drag release-warp fencing).
//! Release ordering is enforced by Verus-verified `plan_capture_end`: Linux warps back to the
//! restore position *while still hidden and grabbed* so XWayland commits `set_cursor_position_hint`
//! before destroying `zwp_locked_pointer_v1`; Windows exits `SDL_SetRelativeMouseMode(0)` first.

use alloc::format;
use core::ffi::c_void;
use core::sync::atomic::{AtomicBool, AtomicPtr, Ordering};

use cx_core::ui::pointer_track::{
    CursorHoldState, PointerTrackState, RawAccumState, cursor_hold_new, plan_capture_end,
    pointer_track_new, raw_accum_new,
};

use crate::engine::engine_gen::{SymId, fns};
use crate::platform::clock::monotonic_ms;
use crate::platform::sdl::{SdlRawEvent, viewport_size};
use crate::platform::sync::SpinMutex;
use crate::platform::x11_raw::X11RawPointer;
use crate::runtime::service::HostContext;

const OWN_TRACK: bool = !cfg!(target_os = "windows");

/// Motions to defer fallback edge-warps at the start of a drag when XInput2 is ready, giving
/// KWin/XWayland time to switch from `xwayland-pointer` (absolute) to `xwayland-relative-pointer`.
const XI2_WARMUP_MOTIONS: i32 = 4;

/// One pointer step this long, in pixels on either axis, is reported as a jump.
const JUMP_PX: i32 = 150;

/// How long after a drag's release a jump of the pointer is still put down to that release.
const RELEASE_WATCH_MS: u64 = 500;

/// A jump is reported only once it has lasted this long: positions queued before the release warp
/// are read just after it, and the warp's own motion then takes them back.
const JUMP_SETTLE_MS: u64 = 50;

/// SDL stamps an event when it queues it, and the game polls until the queue is empty. A press stamped
/// this soon after the release came in the same round, so it may carry the position from before the
/// pointer was put back. No hand presses again that fast.
const SAME_PUMP_MS: u32 = 20;

#[inline]
fn apart(a: (i32, i32), b: (i32, i32), px: i32) -> bool {
    a.0.abs_diff(b.0).max(a.1.abs_diff(b.1)) >= px.unsigned_abs()
}

/// Follows the pointer for a moment after a drag put it back.
#[derive(Clone, Copy, Debug)]
struct ReleaseWatch {
    armed: bool,
    /// The pointer was seen at the restore point.
    settled: bool,
    moved: bool,
    at_ms: u64,
    /// SDL's timestamp of the button release that ended the drag; 0 when something else ended it.
    stamp: u32,
    home: (i32, i32),
    last: (i32, i32),
    /// The step under suspicion: from, to, and milliseconds after the release.
    jump: Option<((i32, i32), (i32, i32), u64)>,
}

impl ReleaseWatch {
    const fn new() -> Self {
        Self {
            armed: false,
            settled: false,
            moved: false,
            at_ms: 0,
            stamp: 0,
            home: (0, 0),
            last: (0, 0),
            jump: None,
        }
    }

    fn arm(&mut self, home: (i32, i32), now: u64) {
        *self = Self { armed: true, at_ms: now, home, last: home, ..Self::new() };
    }

    /// Feed a motion outside any drag; returns a jump that lasted, once.
    fn motion(&mut self, at: (i32, i32), now: u64) -> Option<((i32, i32), (i32, i32), u64)> {
        if !self.armed {
            return None;
        }
        let since = now.saturating_sub(self.at_ms);
        if let Some(jump) = self.jump {
            if !apart(jump.0, at, JUMP_PX) {
                self.jump = None;
            } else if since >= JUMP_SETTLE_MS {
                self.armed = false;
                return Some(jump);
            }
        } else if since > RELEASE_WATCH_MS {
            self.armed = false;
            return None;
        } else if apart(self.last, at, JUMP_PX) {
            self.jump = Some((self.last, at, since));
        }
        self.settled |= !apart(self.home, at, 3);
        self.moved = true;
        self.last = at;
        None
    }

    /// Where the pointer was put back, for a press at `at` that SDL queued before that happened.
    fn same_pump(&self, at: (i32, i32), stamp: u32) -> Option<(i32, i32)> {
        let same = self.armed
            && !self.settled
            && self.stamp != 0
            && stamp.wrapping_sub(self.stamp) < SAME_PUMP_MS
            && apart(self.home, at, 3);
        same.then_some(self.home)
    }

    /// A new drag starts at `at`; returns the restore point and the milliseconds since the release
    /// when the press still carries a position from before the pointer was put back.
    fn press(&mut self, at: (i32, i32), now: u64) -> Option<((i32, i32), u64)> {
        let since = now.saturating_sub(self.at_ms);
        let stale = self.armed
            && since <= RELEASE_WATCH_MS
            && !self.settled
            && (!self.moved || self.jump.is_some())
            && apart(self.home, at, 3);
        self.armed = false;
        stale.then_some((self.home, since))
    }
}

struct CaptureState {
    track: PointerTrackState,
    hold: CursorHoldState,
    raw: X11RawPointer,
    raw_accum: RawAccumState,
    window: isize,
    grab: i32,
    active: bool,
    hud_hidden: bool,
    software_cursor: bool,
    chained: bool,
    watch: ReleaseWatch,
    /// A long single step in this drag may still be logged (once a drag, never for a warped start).
    step_unlogged: bool,
}

impl CaptureState {
    const fn new() -> Self {
        Self {
            track: PointerTrackState::new(),
            hold: CursorHoldState::new(),
            raw: X11RawPointer::new(),
            raw_accum: RawAccumState::new(),
            window: 0,
            grab: 0,
            active: false,
            hud_hidden: false,
            software_cursor: false,
            chained: false,
            watch: ReleaseWatch::new(),
            step_unlogged: false,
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
    pub snapbacks: i32,
    pub raw_events: i32,
    pub own_track: u8,
    pub active: u8,
    pub held: u8,
    pub raw_ready: u8,
    pub raw_active: u8,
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

fn resolve_window(win: isize) -> isize {
    if win != 0 {
        win
    } else {
        fns::sdl_get_keyboard_focus().map_or(0, |f| unsafe { f() })
    }
}

fn warp_in_window(win: isize, x: i32, y: i32) {
    let target = resolve_window(win);
    if let Some(warp_fn) = fns::sdl_warp_mouse_in_window() {
        unsafe { warp_fn(target, x, y) };
    }
}

fn window_size_for(win: isize) -> (i32, i32) {
    let target = resolve_window(win);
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
    if OWN_TRACK {
        let xi_ready = STATE.lock().raw.ensure_init();
        ctx.log.info(if xi_ready {
            "PointerCapture: XInput2 XI_RawMotion active (no mid-drag warps; verified PointerTrack fallback)"
        } else {
            "PointerCapture: XInput2 unavailable -- using verified PointerTrack"
        });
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

/// Begin capturing motion around `(x, y)`; `warped` records whether the cursor is warped to center first.
pub fn begin(x: i32, y: i32, warped: bool) {
    let stale = {
        let mut s = STATE.lock();
        s.step_unlogged = !warped;
        s.watch.press((x, y), monotonic_ms())
    };
    if let Some(((hx, hy), ms)) = stale
        && !warped
    {
        crate::runtime::log::global_info(&format!(
            "PointerCapture: a drag began at ({x},{y}) {ms} ms after the last one, before the pointer was seen back at ({hx},{hy})"
        ));
    }
    if !OWN_TRACK {
        let win = resolve_window(0);
        {
            let mut s = STATE.lock();
            s.active = true;
            s.window = win;
        }
        if let Some(rel) = fns::sdl_set_relative_mouse_mode() {
            unsafe { rel(1) };
        }
        return;
    }
    let (need_activate, need_hold, prev_win) = {
        let mut s = STATE.lock();
        s.raw.ensure_init();
        if s.raw.ready() {
            s.raw.set_listening(true);
        }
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
        let win = resolve_window(0);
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
        if let Some(sh) = shown
            && s.hold.held == 0
        {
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
        s.raw_accum.reset();
        s.track.begin(x, y, w, h, warped);
        if s.raw.ready() && !warped {
            s.track.set_warmup_cooldown(XI2_WARMUP_MOTIONS);
        }
    }
    if warped {
        warp_in_window(win, x, y);
    }
}

fn end_inner(restore: Option<(i32, i32)>) {
    let (plan, win, grab) = {
        let mut s = STATE.lock();
        let was_active = s.active;
        if !was_active {
            return;
        }
        s.active = false;
        let still_held = cursor_should_hold(OWN_TRACK, s.active, s.hud_hidden, s.software_cursor);
        let was_held = s.hold.held != 0;
        let want_shown = if OWN_TRACK && was_held && !still_held {
            HELD_FLAG.store(false, Ordering::Release);
            s.hold.end()
        } else {
            s.hold.want
        };
        let plan = plan_capture_end(
            OWN_TRACK,
            was_active,
            restore.is_some(),
            still_held,
            was_held,
            want_shown,
        );
        if plan.warp_before_release != 0
            && let Some((rx, ry)) = restore
        {
            s.track.arm_release_warp(rx, ry);
        }
        if let Some(home) = restore {
            s.watch.arm(home, monotonic_ms());
        }
        let win = s.window;
        let grab = s.grab;
        s.window = 0;
        (plan, win, grab)
    };

    // Linux: warp BEFORE ungrabbing & unhiding so XWayland commits `set_cursor_position_hint`
    // while `zwp_locked_pointer_v1` is still active.
    if plan.warp_before_release != 0
        && let Some((rx, ry)) = restore
    {
        warp_in_window(win, rx, ry);
    }

    if plan.release_grab != 0 {
        if OWN_TRACK {
            if win != 0
                && let Some(set_grab) = fns::sdl_set_window_grab()
            {
                unsafe { set_grab(win, grab) };
            }
        } else if let Some(rel) = fns::sdl_set_relative_mouse_mode() {
            unsafe { rel(0) };
        }
    }

    if plan.restore_cursor != 0 {
        show_raw(plan.show_value);
    }

    // Windows: warp AFTER exiting `SDL_SetRelativeMouseMode(0)`.
    if plan.warp_after_release != 0
        && let Some((rx, ry)) = restore
    {
        warp_in_window(win, rx, ry);
    }

    if OWN_TRACK {
        let mut s = STATE.lock();
        s.raw.set_listening(false);
        s.raw_accum.reset();
    }
}

/// Release pointer capture without moving the cursor to a specific restore point.
pub fn end() {
    end_inner(None);
}

/// Release pointer capture and restore the cursor to `(x, y)` in the Verus-verified OS order.
pub fn end_at(x: i32, y: i32) {
    end_inner(Some((x, y)));
}

/// Drain any queued XInput2 `XI_RawMotion` deltas while capture is active (handles motion even
/// when the confined X11 pointer is clamped against a window border and SDL emits no `MotionNotify`).
pub fn drain_raw() -> Option<(i32, i32)> {
    if !OWN_TRACK {
        return None;
    }
    let mut guard = STATE.lock();
    let s = &mut *guard;
    if !s.active || !s.raw.ready() {
        return None;
    }
    let (dx, dy, _saw) = s.raw.drain(&mut s.raw_accum);
    if dx != 0 || dy != 0 {
        Some((dx, dy))
    } else {
        None
    }
}

/// Note the button release `ev` that ended a drag, after `end_at` put the pointer back.
pub fn released_by(ev: SdlRawEvent) {
    let mut s = STATE.lock();
    if s.watch.armed {
        s.watch.stamp = unsafe { ev.timestamp() };
    }
}

/// Move the button press `ev` to where the last drag put the pointer back, when SDL queued both in
/// one round of polling: the press then carries the hidden pointer's position, and a drag from there would turn
/// the camera back and leave the pointer there.
pub fn correct_press(ev: SdlRawEvent) {
    let (x, y, stamp) = unsafe { (ev.mouse_x(), ev.mouse_y(), ev.timestamp()) };
    let home = STATE.lock().watch.same_pump((x, y), stamp);
    if let Some((hx, hy)) = home {
        unsafe {
            ev.set_x(hx);
            ev.set_y(hy);
        }
        crate::runtime::log::global_info(&format!(
            "PointerCapture: a press right after a drag's release carried ({x},{y}); used ({hx},{hy}), where the pointer was put back"
        ));
    }
}

/// Note a motion outside any drag, and log it when the pointer jumped away after a drag's release.
pub fn watch_motion(x: i32, y: i32) {
    let jump = {
        let mut s = STATE.lock();
        if !s.watch.armed {
            return;
        }
        s.watch.motion((x, y), monotonic_ms()).map(|j| (j, s.watch.home, s.track.warps, s.window))
    };
    if let Some((((ax, ay), (bx, by), ms), (hx, hy), warps, win)) = jump {
        let (w, h) = window_size_for(win);
        crate::runtime::log::global_info(&format!(
            "PointerCapture: {ms} ms after a drag put the pointer back at ({hx},{hy}) it jumped from ({ax},{ay}) to ({bx},{by}); window {w}x{h}, {warps} warps in that drag"
        ));
    }
}

/// Log the first long single step of a drag: a camera that snaps shows up here.
fn note_step(dx: i32, dy: i32, source: &str) {
    if !apart((0, 0), (dx, dy), JUMP_PX) {
        return;
    }
    let first = core::mem::replace(&mut STATE.lock().step_unlogged, false);
    if first {
        crate::runtime::log::global_info(&format!(
            "PointerCapture: one {source} motion turned the camera by ({dx},{dy}) px"
        ));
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
        note_step(dx, dy, "relative");
        return Some((dx, dy));
    }

    // Prefer XInput2 XI_RawMotion once a verified relative source has spoken in this capture.
    let raw_out = {
        let mut guard = STATE.lock();
        let s = &mut *guard;
        if s.raw.ready() {
            let (rdx, rdy, _saw) = s.raw.drain(&mut s.raw_accum);
            if s.raw_accum.active != 0 {
                Some((rdx, rdy))
            } else {
                None
            }
        } else {
            None
        }
    };
    if let Some((rdx, rdy)) = raw_out {
        return if rdx != 0 || rdy != 0 {
            Some((rdx, rdy))
        } else {
            None
        };
    }

    let win = STATE.lock().window;
    let (w, h) = window_size_for(win);
    let x = unsafe { raw.mouse_x() };
    let y = unsafe { raw.mouse_y() };
    let (res, log_ignored) = {
        let mut s = STATE.lock();
        s.track.size(w, h);
        let res = s.track.feed(x, y);
        let ignored = s.track.warping == 0 && s.track.lost >= 1 && s.track.reported == 0;
        if ignored {
            s.track.reported = 1;
        }
        (res, ignored)
    };
    if res.warp != 0 {
        warp_in_window(win, res.wx, res.wy);
    }
    if log_ignored {
        crate::runtime::log::global_info(
            "PointerCapture: the window system ignored cursor warps; a look now stops at the window edge",
        );
    }
    if res.moved != 0 {
        note_step(res.dx, res.dy, "absolute");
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
        snapbacks: s.track.snapbacks,
        raw_events: s.raw_accum.events,
        own_track: u8::from(OWN_TRACK),
        active: u8::from(s.active),
        held: s.hold.held,
        raw_ready: u8::from(s.raw.ready()),
        raw_active: s.raw_accum.active,
        want_shown: s.hold.want,
    }
}

pub fn reset_for_test() {
    let mut s = STATE.lock();
    s.raw.shutdown();
    s.raw_accum = raw_accum_new();
    s.track = pointer_track_new();
    s.hold = cursor_hold_new();
    s.window = 0;
    s.grab = 0;
    s.active = false;
    s.hud_hidden = false;
    s.software_cursor = false;
    s.chained = false;
    s.watch = ReleaseWatch::new();
    s.step_unlogged = false;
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
pub(crate) mod tests {
    use super::*;
    use core::sync::atomic::AtomicI32;

    pub(crate) static TEST_LOCK: SpinMutex<()> = SpinMutex::new(());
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
        end_at(500, 300);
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
            end_at(500, 300);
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
            end_at(500, 300);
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
        end_at(500, 300);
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

    #[test]
    fn release_watch_reports_a_jump_that_lasts() {
        let mut w = ReleaseWatch::new();
        assert_eq!(w.motion((900, 500), 10), None, "nothing to watch before a release");
        w.arm((600, 500), 1000);
        assert_eq!(w.motion((600, 500), 1002), None);
        assert_eq!(w.motion((1200, 505), 1010), None, "not yet known to last");
        assert_eq!(w.motion((1203, 505), 1060), Some(((600, 500), (1200, 505), 10)));
        assert_eq!(w.motion((100, 100), 1070), None, "one line a release");
    }

    #[test]
    fn release_watch_ignores_hand_movement_and_positions_queued_before_the_warp() {
        let mut w = ReleaseWatch::new();
        w.arm((600, 500), 1000);
        for i in 0..40 {
            assert_eq!(w.motion((600 + i * 20, 500), 1000 + (i as u64) * 8), None);
        }
        // Read after the release but queued before it; the warp's own motion follows.
        w.arm((600, 500), 2000);
        assert_eq!(w.motion((1200, 500), 2000), None);
        assert_eq!(w.motion((1210, 500), 2000), None);
        assert_eq!(w.motion((600, 500), 2016), None);
        assert_eq!(w.motion((620, 500), 2100), None);
        assert_eq!(w.motion((1300, 500), 2700), None, "past the watch");
    }

    #[test]
    fn release_watch_tells_a_stale_press_from_a_moved_one() {
        let mut w = ReleaseWatch::new();
        w.arm((600, 500), 1000);
        assert_eq!(w.press((1200, 500), 1001), Some(((600, 500), 1)));
        w.arm((600, 500), 1000);
        assert_eq!(w.press((600, 500), 1090), None, "pressed where it was put back");
        w.arm((600, 500), 1000);
        w.motion((640, 500), 1050);
        assert_eq!(w.press((640, 500), 1090), None, "the hand moved it there");
        w.arm((600, 500), 1000);
        assert_eq!(w.press((1200, 500), 9000), None, "too long ago");
    }

    #[test]
    fn same_pump_takes_only_a_press_queued_before_the_warp() {
        let mut w = ReleaseWatch::new();
        w.arm((600, 500), 1000);
        assert_eq!(w.same_pump((1200, 500), 5001), None, "no button release ended the drag");
        w.stamp = 5000;
        assert_eq!(w.same_pump((1200, 500), 5001), Some((600, 500)));
        assert_eq!(w.same_pump((640, 500), 5090), None, "a hand's press, wherever it moved to");
        assert_eq!(w.same_pump((601, 500), 5001), None, "already there");
        w.stamp = u32::MAX;
        assert_eq!(w.same_pump((1200, 500), 1), Some((600, 500)), "SDL's clock wraps");
        w.motion((600, 500), 1001);
        assert_eq!(w.same_pump((640, 500), 1), None, "the pointer was seen back");
    }

    #[test]
    fn end_at_arms_release_warp_fence_on_linux() {
        let _guard = TEST_LOCK.lock();
        reset_for_test();
        FAKE_CURSOR_SHOWN.store(1, Ordering::Release);
        let mut slot: isize = (fake_show_cursor as *const () as usize) as isize;
        NEXT_SHOW_CURSOR.store((&raw mut slot).cast::<c_void>(), Ordering::Release);

        begin(150, 500, false);
        end_at(150, 500);
        if OWN_TRACK {
            let s = STATE.lock();
            assert_eq!((s.track.release_pending, s.track.release_x, s.track.release_y), (1, 150, 500));
        }

        reset_for_test();
    }
}
