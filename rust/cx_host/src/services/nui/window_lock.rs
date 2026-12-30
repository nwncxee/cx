//! Server NUI windows locked in place, one by one (`nui.lockedwindows`) or all at once (`ui.lockwindows`).
//!
//! nuklear drags a window by its title bar only while the flags its begin is given say the window is movable, so a
//! locked window is drawn with that flag off. `Nui::Window` reads its own copy of the flag when it saves and
//! restores a window's place, so the flag is put back as soon as the window is drawn: its place is still
//! remembered, and unlocking needs nothing undone.

use core::ffi::c_void;
use core::sync::atomic::AtomicPtr;

use cx_core::nui::hit::{MAX_WINDOWS, WIN_OUT_OF_PLAY, contains};
use cx_core::nui::window_lock::LockList;
use cx_core::nui::window_place::NK_WIN_MOVABLE;
use cx_core::ui::arbiter::{NK_WIN_CLOSED, NK_WIN_MINIMIZED};

use crate::engine::engine_gen::SymId;
use crate::engine::engine_gen::fns::NuiWindowRenderWindowFn;
use crate::engine::engine_gen::views::{NkContext, NkPanel, NkWindow, Nui__JSON__JsonWindow};
use crate::platform::native::std_string_parts;
use crate::platform::sync::{LazyGlobal, SpinMutex};
use crate::runtime::knobs::KnobRef;
use crate::runtime::service::HostContext;
use crate::services::{read_trampoline, store_trampoline};

use super::hit_test::WindowId;

static K_ENABLED: KnobRef = KnobRef::new(b"nui.enabled");
static K_LOCK_ALL: KnobRef = KnobRef::new(b"ui.lockwindows");

static RENDER_ORIG: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

/// A shown window's title bar, as its last draw left it.
#[derive(Copy, Clone)]
struct TitleBar {
    window: isize,
    height: f32,
}

struct WindowLockState {
    armed: bool,
    list: LockList,
    bars: [TitleBar; MAX_WINDOWS],
    /// Where the next window not seen before goes; the oldest entry gives way.
    next_bar: usize,
}

impl WindowLockState {
    const fn new() -> Self {
        Self {
            armed: false,
            list: LockList::new(),
            bars: [TitleBar { window: 0, height: 0.0 }; MAX_WINDOWS],
            next_bar: 0,
        }
    }

    fn note_bar(&mut self, window: isize, height: f32) {
        if let Some(b) = self.bars.iter_mut().find(|b| b.window == window) {
            b.height = height;
            return;
        }
        self.bars[self.next_bar] = TitleBar { window, height };
        self.next_bar = (self.next_bar + 1) % MAX_WINDOWS;
    }

    fn bar_height(&self, window: isize) -> f32 {
        self.bars.iter().find(|b| b.window == window).map_or(0.0, |b| b.height)
    }
}

static STATE: LazyGlobal<SpinMutex<WindowLockState>> = LazyGlobal::new();

#[inline]
fn state_lock() -> &'static SpinMutex<WindowLockState> {
    STATE.get_or_init(|| SpinMutex::new(WindowLockState::new()))
}

/// Hooks the draw of every `Nui::Window`.
pub fn init(ctx: &mut HostContext<'_>) -> bool {
    let ok = crate::services::require_syms(ctx, &[SymId::NuiWindowRenderWindow], "NuiWindowLock")
        && crate::services::require_classes(ctx, &["Nui::JSON::JsonWindow", "NkContext", "NkWindow", "NkPanel"], "NuiWindowLock")
        && {
            let orig = ctx.hooks.install_sym(
                SymId::NuiWindowRenderWindow,
                on_render_window as *const () as usize as isize,
            );
            store_trampoline(&RENDER_ORIG, orig)
        };
    if !ok {
        ctx.log.always("NuiWindowLock: Nui::Window::RenderWindow did not hook -- server windows cannot be locked in place");
    }
    state_lock().lock().armed = ok;
    ok
}

/// Takes the locked windows from the setting's text.
pub fn load(text: &[u8]) {
    let list = LockList::parse(text);
    state_lock().lock().list = list;
}

/// Locks or unlocks one window; the setting's new text.
pub fn toggle(id: &[u8]) -> alloc::string::String {
    let mut st = state_lock().lock();
    st.list.toggle(id);
    st.list.to_text()
}

/// Whether the player locked the window of this nuklear name, or every window.
pub fn is_locked(name: &[u8]) -> bool {
    K_ENABLED.bool_or(true)
        && (K_LOCK_ALL.bool_or(false) || state_lock().lock().list.contains(WindowId::of_name(name).as_bytes()))
}

unsafe extern "C" fn on_render_window(self_ptr: isize) {
    let Some(orig) = (unsafe { read_trampoline::<NuiWindowRenderWindowFn>(&RENDER_ORIG) }) else {
        return;
    };
    let mut held = None;
    if self_ptr != 0 {
        let win = Nui__JSON__JsonWindow::new(self_ptr);
        let flags = win.flags_ptr();
        let name = unsafe { std_string_parts(win.nk_name_ptr() as *const u8, cfg!(target_os = "windows")) };
        if unsafe { flags.read_unaligned() } & NK_WIN_MOVABLE != 0 && !name.buf.is_null() {
            let name = unsafe { core::slice::from_raw_parts(name.buf, name.len as usize) };
            if is_locked(name) {
                held = Some(flags);
            }
        }
    }
    if let Some(flags) = held {
        unsafe { flags.write_unaligned(flags.read_unaligned() & !NK_WIN_MOVABLE) };
    }
    unsafe { orig(self_ptr) };
    if let Some(flags) = held {
        unsafe { flags.write_unaligned(flags.read_unaligned() | NK_WIN_MOVABLE) };
    }
}

/// While a server window's content is built: notes how deep its title bar is, which only an open window's panel tells.
///
/// # Safety
/// `ctx` is zero or the live `nk_context`, between a window's begin and end.
pub unsafe fn note_title_bar(ctx: isize) {
    if ctx == 0 {
        return;
    }
    let window = unsafe { NkContext::new(ctx).current() };
    if window == 0 {
        return;
    }
    let win = NkWindow::new(window);
    let panel = unsafe { win.layout() };
    if panel == 0 {
        return;
    }
    let top = unsafe { *win.bounds_ptr().add(1) };
    let clip = unsafe { *NkPanel::new(panel).clip_ptr().add(1) };
    let mut st = state_lock().lock();
    if st.armed {
        st.note_bar(window, clip - top);
    }
}

/// The topmost window drawn in the last frame that holds the point, 0 for none; a minimized one is only its title bar.
unsafe fn top_window(ctx: isize, mx: f32, my: f32, st: &WindowLockState) -> isize {
    let c = NkContext::new(ctx);
    let seq = unsafe { c.seq() };
    let mut w = unsafe { c.window_begin() };
    let (mut top, mut seen) = (0, 0);
    while w != 0 && seen < MAX_WINDOWS {
        let win = NkWindow::new(w);
        let flags = unsafe { win.flags() };
        // Input comes between frames, when nuklear has already counted on to the next one.
        let live = seq.wrapping_sub(unsafe { win.seq() }) <= 1;
        if live && flags & (WIN_OUT_OF_PLAY | NK_WIN_CLOSED) == 0 {
            let b = win.bounds_ptr();
            let (x, y, bw, bh) = unsafe { (*b, *b.add(1), *b.add(2), *b.add(3)) };
            let h = if flags & NK_WIN_MINIMIZED != 0 { st.bar_height(w) } else { bh };
            if contains(x, y, bw, h, mx, my) {
                top = w;
            }
        }
        w = unsafe { win.next() };
        seen += 1;
    }
    top
}

/// The server window whose title bar is under the pointer, topmost first, and whether that window alone is locked.
/// `None` anywhere else, and over a window the server gave no id.
///
/// # Safety
/// `ctx` is zero or the live `nk_context`.
pub unsafe fn title_at_pointer(ctx: isize) -> Option<(WindowId, bool)> {
    if !K_ENABLED.bool_or(true) {
        return None;
    }
    let (mx, my) = unsafe { super::hit_test::pointer(ctx) }?;
    let st = state_lock().lock();
    if !st.armed {
        return None;
    }
    let window = unsafe { top_window(ctx, mx, my, &st) };
    if window == 0 {
        return None;
    }
    let win = NkWindow::new(window);
    if my - unsafe { *win.bounds_ptr().add(1) } >= st.bar_height(window) {
        return None;
    }
    let name = unsafe { core::slice::from_raw_parts(win.name_ptr(), NkWindow::NAME_COUNT) };
    let id = WindowId::of_name(name);
    if id.as_bytes().is_empty() {
        return None;
    }
    let locked = st.list.contains(id.as_bytes());
    Some((id, locked))
}
