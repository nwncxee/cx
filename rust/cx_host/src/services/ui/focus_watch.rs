//! Asks Windows about the game's window while the game takes itself to be in the background, and writes the
//! [`FocusWatchState`] line. Windows only: that is where a window that draws and takes no input was reported.

use alloc::format;

use cx_core::ui::focus_watch::{FocusWatchState, HOLD_MS, Seen};

use crate::platform::clock::monotonic_ms;
use crate::platform::sync::SpinMutex;
use crate::runtime::service::HostContext;
use crate::services::ui::ui_input::app_focused;

const PHASE_START: usize = 0;
const FRAME_PRIORITY: i32 = 60;

const QS_KEY: u32 = 0x0001;
const QS_MOUSEBUTTON: u32 = 0x0004;
const QS_POSTMESSAGE: u32 = 0x0008;

#[link(name = "user32")]
unsafe extern "system" {
    fn GetForegroundWindow() -> isize;
    fn GetWindowThreadProcessId(wnd: isize, process: *mut u32) -> u32;
    fn GetQueueStatus(flags: u32) -> u32;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetCurrentThreadId() -> u32;
}

static WATCH: SpinMutex<FocusWatchState> = SpinMutex::new(FocusWatchState::new());

pub(super) fn init(ctx: &mut HostContext<'_>) {
    if !ctx.frames.register_native(PHASE_START, FRAME_PRIORITY, on_frame, 0, "FocusWatch") {
        ctx.log.info("FocusWatch: no frame hook -- cx.log will not say when the game is left without input");
    }
}

unsafe extern "C" fn on_frame(_ctx: usize) {
    if app_focused() {
        WATCH.lock().focused();
        return;
    }
    // SAFETY: plain queries. No window in front is 0, which no thread owns.
    let (front, queue) = unsafe {
        let owner = GetWindowThreadProcessId(GetForegroundWindow(), core::ptr::null_mut());
        (owner == GetCurrentThreadId(), GetQueueStatus(QS_KEY | QS_MOUSEBUTTON | QS_POSTMESSAGE) >> 16)
    };
    let input_waits = queue & (QS_KEY | QS_MOUSEBUTTON) != 0;
    if WATCH.lock().background(monotonic_ms(), Seen { front, input_waits }) {
        crate::runtime::log::global_always(&format!(
            "window: the game was not told it has the focus back, yet for {HOLD_MS} ms Windows says otherwise: in front {front}, keys or clicks unread {input_waits}, posted messages unread {}",
            queue & QS_POSTMESSAGE != 0
        ));
    }
}
