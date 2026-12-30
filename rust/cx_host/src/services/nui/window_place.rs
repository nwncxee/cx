//! Snap and screen fit of server NUI windows: reads each frame's focused nuklear window and writes what
//! `cx_core::nui::window_place` answers (a dragged window's snapped place, a resized one's snapped size, a
//! fitted rectangle).
//!
//! Runs from `NuiHitTest`'s hook on `Nui::JSON::JsonWindow::Render`, before every server window's builder:
//! the first call of a frame (`nk_context.seq` moved) does the frame's one pass.

use core::ffi::c_void;
use core::sync::atomic::AtomicPtr;

use cx_core::nui::hit::MAX_WINDOWS;
use cx_core::nui::window_place::{
    FitLedger, MAX_SNAP_RECTS, NK_WIN_MOVABLE, PlaceFrame, PlaceRect, PlaceTracker, SnapRules, fit_to_screen,
};
use cx_core::ui::arbiter::{NK_WIN_CLOSED, NK_WIN_HIDDEN, NK_WIN_MINIMIZED, has_json_window_prefix};

use crate::engine::engine_gen::SymId;
use crate::engine::engine_gen::views::{NkContext, NkWindow};
use crate::engine::symbols::resolve_sym;
use crate::platform::sdl;
use crate::platform::sync::{LazyGlobal, SpinMutex};
use crate::runtime::knobs::KnobRef;
use crate::runtime::service::HostContext;
use crate::services::{read_trampoline, store_opt_fn};

/// Fills `out` with the screen rectangles of CX's own shown windows; answers how many it wrote.
pub type SnapRectsCb = unsafe extern "C" fn(out: *mut PlaceRect, cap: usize) -> usize;

static K_ENABLED: KnobRef = KnobRef::new(b"nui.enabled");
static K_SNAP: KnobRef = KnobRef::new(b"nui.snap");
static K_FIT: KnobRef = KnobRef::new(b"nui.fitscreen");
static K_EDGE_SNAP: KnobRef = KnobRef::new(b"ui.edgesnap");
static K_GRID_SNAP: KnobRef = KnobRef::new(b"ui.snap");
static K_GRID_PX: KnobRef = KnobRef::new(b"ui.gridpx");

static RECTS_CB: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

/// Where the press position waits while a drag is placed here: on no window, and far from every screen.
const PARKED_CLICK: f32 = -32768.0;

struct WindowPlaceState {
    armed: bool,
    /// The `nk_context.seq` the frame's pass last ran for.
    seq: Option<u32>,
    tracker: PlaceTracker,
    fits: FitLedger,
    rects: [PlaceRect; MAX_SNAP_RECTS],
    rect_count: usize,
}

impl WindowPlaceState {
    const fn new() -> Self {
        Self {
            armed: false,
            seq: None,
            tracker: PlaceTracker::new(),
            fits: FitLedger::new(),
            rects: [PlaceRect { x: 0.0, y: 0.0, w: 0.0, h: 0.0 }; MAX_SNAP_RECTS],
            rect_count: 0,
        }
    }
}

static STATE: LazyGlobal<SpinMutex<WindowPlaceState>> = LazyGlobal::new();

#[inline]
fn state_lock() -> &'static SpinMutex<WindowPlaceState> {
    STATE.get_or_init(|| SpinMutex::new(WindowPlaceState::new()))
}

/// Arms the placement pass; `rects_cb` supplies CX's own windows as snap neighbours.
pub fn init(ctx: &mut HostContext<'_>, rects_cb: Option<SnapRectsCb>) -> bool {
    store_opt_fn(&RECTS_CB, rects_cb);
    let ok = crate::services::require_classes(ctx, &["NkContext", "NkWindow"], "NuiWindowPlace");
    if !ok {
        ctx.log.always(
            "NuiWindowPlace: nuklear's layout rows did not resolve -- server windows neither snap nor fit the screen",
        );
    }
    state_lock().lock().armed = ok;
    ok
}

/// True while the player is moving or resizing a server window that snaps.
pub fn placing() -> bool {
    state_lock().try_lock().is_some_and(|st| st.tracker.placing() != 0)
}

#[inline]
fn read_i32_sym(id: SymId) -> i32 {
    let slot = resolve_sym(id);
    if slot == 0 {
        0
    } else {
        unsafe { core::ptr::read_unaligned(core::ptr::with_exposed_provenance::<i32>(slot as usize)) }
    }
}

/// The screen the engine clamps NUI windows to (`g_nScreenWidth` x `g_nScreenHeight`), or 0 x 0.
fn screen() -> (f32, f32) {
    let (w, h) = (read_i32_sym(SymId::ScreenWidth), read_i32_sym(SymId::ScreenHeight));
    if w > 0 && h > 0 { (w as f32, h as f32) } else { (0.0, 0.0) }
}

fn snap_rules(vp: (f32, f32)) -> SnapRules {
    if !K_SNAP.bool_or(true) {
        return SnapRules::default();
    }
    let grid = if K_GRID_SNAP.bool_or(false) { K_GRID_PX.i32_or(0).max(0) } else { 0 };
    SnapRules { grid_px: grid as f32, edges: K_EDGE_SNAP.bool_or(true), vp_w: vp.0, vp_h: vp.1 }
}

#[inline]
unsafe fn bounds_of(win: NkWindow) -> PlaceRect {
    let b = win.bounds_ptr();
    unsafe { PlaceRect { x: *b, y: *b.add(1), w: *b.add(2), h: *b.add(3) } }
}

/// A server window (`JsonWindow::*`) that was built last frame and is neither hidden nor closed.
#[inline]
unsafe fn in_play(win: NkWindow, seq: u32) -> Option<u32> {
    let flags = unsafe { win.flags() };
    let name = unsafe { core::slice::from_raw_parts(win.name_ptr(), NkWindow::NAME_COUNT) };
    let live = seq.wrapping_sub(unsafe { win.seq() }) <= 1;
    (live && (flags & (NK_WIN_HIDDEN | NK_WIN_CLOSED)) == 0 && has_json_window_prefix(name)).then_some(flags)
}

/// Writes the shown, unminimized server windows' rectangles into `out`, leaving `skip` out, and any window of no
/// height: the server hid it, and nothing should snap to what the player cannot see.
unsafe fn collect_rects(ctx: isize, skip: isize, out: &mut [PlaceRect]) -> usize {
    if ctx == 0 {
        return 0;
    }
    let c = NkContext::new(ctx);
    let seq = unsafe { c.seq() };
    let mut w = unsafe { c.window_begin() };
    let (mut n, mut seen) = (0, 0);
    while w != 0 && seen < MAX_WINDOWS && n < out.len() {
        let win = NkWindow::new(w);
        if w != skip
            && let Some(flags) = unsafe { in_play(win, seq) }
            && (flags & NK_WIN_MINIMIZED) == 0
        {
            let b = unsafe { bounds_of(win) };
            if b.h > 0.0 {
                out[n] = b;
                n += 1;
            }
        }
        w = unsafe { win.next() };
        seen += 1;
    }
    n
}

/// The shown server windows' rectangles, for a CX window's own drag to snap against.
///
/// # Safety
/// `out` must be valid for `cap` writes.
pub unsafe fn window_rects(out: *mut PlaceRect, cap: usize) -> usize {
    if out.is_null()
        || cap == 0
        || !K_ENABLED.bool_or(true)
        || !K_SNAP.bool_or(true)
        || !crate::engine::builds::require_classes(&["NkContext", "NkWindow"])
    {
        return 0;
    }
    let out = unsafe { core::slice::from_raw_parts_mut(out, cap) };
    unsafe { collect_rects(sdl::nuklear_ctx(), 0, out) }
}

unsafe fn gather_neighbours(st: &mut WindowPlaceState, ctx: isize, dragged: isize) {
    let mut n = unsafe { collect_rects(ctx, dragged, &mut st.rects) };
    if n < MAX_SNAP_RECTS
        && let Some(cb) = unsafe { read_trampoline::<SnapRectsCb>(&RECTS_CB) }
    {
        let room = MAX_SNAP_RECTS - n;
        n += unsafe { cb(st.rects.as_mut_ptr().add(n), room) }.min(room);
    }
    if n < MAX_SNAP_RECTS {
        let room = MAX_SNAP_RECTS - n;
        n += unsafe {
            crate::services::ui::native_panels::window_rects(st.rects.as_mut_ptr().add(n), room)
        }
        .min(room);
    }
    st.rect_count = n;
}

unsafe fn frame_pass(st: &mut WindowPlaceState, ctx: isize, seq: u32) {
    let on = K_ENABLED.bool_or(true);
    let vp = screen();
    let fit = on && K_FIT.bool_or(true);
    let rules = if on { snap_rules(vp) } else { SnapRules::default() };
    if !fit && !rules.any() {
        st.tracker.reset();
        return;
    }
    let c = NkContext::new(ctx);
    let active = unsafe { c.active() };
    let left_down = unsafe { c.left_down() } != 0;
    let placing = st.tracker.placing();
    let mut frame = PlaceFrame::default();
    let mut w = unsafe { c.window_begin() };
    let mut seen = 0;
    while w != 0 && seen < MAX_WINDOWS {
        let win = NkWindow::new(w);
        if let Some(flags) = unsafe { in_play(win, seq) }
            && (flags & NK_WIN_MINIMIZED) == 0
        {
            let mut b = unsafe { bounds_of(win) };
            let held = w == active && left_down;
            // A window locked in place is drawn as an unmovable one, and still has to fit.
            let movable = (flags & NK_WIN_MOVABLE) != 0
                || super::window_lock::is_locked(unsafe { core::slice::from_raw_parts(win.name_ptr(), NkWindow::NAME_COUNT) });
            if fit && movable && !held && w as usize != placing {
                match fit_to_screen(b, vp.0, vp.1) {
                    Some(r) if st.fits.allow(w as usize) => {
                        let p = win.bounds_ptr();
                        unsafe {
                            *p = r.x;
                            *p.add(1) = r.y;
                            *p.add(2) = r.w;
                            *p.add(3) = r.h;
                        }
                        b = r;
                        if w == active {
                            st.tracker.reset();
                        }
                    }
                    Some(_) => {}
                    None => st.fits.settled(w as usize),
                }
            }
            if w == active {
                let (d, m, k) = (c.delta_ptr(), c.mouse_pos_ptr(), c.clicked_ptr());
                frame = PlaceFrame {
                    win: w as usize,
                    flags,
                    bounds: b,
                    left_down,
                    delta: unsafe { (*d, *d.add(1)) },
                    pointer: unsafe { (*m, *m.add(1)) },
                    clicked: unsafe { (*k, *k.add(1)) },
                };
            }
        }
        w = unsafe { win.next() };
        seen += 1;
    }
    if !rules.any() {
        st.tracker.reset();
        return;
    }
    if st.tracker.observe(&frame) {
        unsafe { gather_neighbours(st, ctx, active) };
    }
    let rects = st.rects;
    let eff_rules = rules.effective(crate::services::ui::ui_input::snap_suppressed());
    let step = st.tracker.plan(&frame, &eff_rules, &rects[..st.rect_count]);
    let p = NkWindow::new(active).bounds_ptr();
    if let Some((x, y)) = step.pos {
        unsafe {
            *p = x;
            *p.add(1) = y;
        }
    }
    if let Some((sw, sh)) = step.size {
        unsafe {
            *p.add(2) = sw;
            *p.add(3) = sh;
        }
    }
    if step.park_click {
        // nuklear drags a window whose title bar holds the press position, and resizes one whose grip does.
        let k = c.clicked_ptr();
        unsafe {
            *k = PARKED_CLICK;
            *k.add(1) = PARKED_CLICK;
        }
    }
}

/// Before a server window is built: the frame's pass, if this is the frame's first.
///
/// # Safety
/// Main thread, inside the engine's NUI render.
pub unsafe fn before_render() {
    let ctx = sdl::nuklear_ctx();
    if ctx == 0 {
        return;
    }
    let mut st = state_lock().lock();
    if !st.armed {
        return;
    }
    let seq = unsafe { NkContext::new(ctx).seq() };
    if st.seq != Some(seq) {
        st.seq = Some(seq);
        unsafe { frame_pass(&mut st, ctx, seq) };
    }
}
