//! Pure-Rust server hotkey chord dispatch & vanilla chat-prompt typing observer
//! (`managed/Services/Hotkeys/HotkeyInputService.cs`).

use alloc::format;
use alloc::vec::Vec;
use core::ffi::c_void;
use core::sync::atomic::{AtomicBool, AtomicPtr, Ordering};

use cx_core::camera::solve::{HOTKEY_DEBOUNCE_MS, debounce_allows};
use cx_core::services::hotkey_code::{MOD_MASK, code_of};

use crate::engine::client_api;
use crate::platform::clock;
use crate::platform::sdl::{self, SDL_KEYDOWN, SDL_MOUSEBUTTONDOWN, SdlRawEvent};
use crate::engine::engine_gen::{SymId, fns};
use crate::runtime::hotkey_store;
use crate::runtime::knobs::KnobRef;
use crate::runtime::service::HostContext;
use crate::services::{read_slot, read_trampoline, store_trampoline};
use crate::platform::sync::SpinMutex;

const KEY_PRESS_MAJOR: u8 = 0x36;
const KEY_PRESS_MINOR: u8 = 0x40;
/// Chain priority of the observers of the stock chat prompt.
pub const PROMPT_OBSERVER_PRIORITY: i32 = 10;

static ENABLED_KNOB: KnobRef = KnobRef::new(b"hotkeys.enabled");

struct DebounceState {
    entries: Vec<(i32, u64)>,
}

impl DebounceState {
    const fn new() -> Self {
        Self { entries: Vec::new() }
    }
}

static DEBOUNCE: SpinMutex<DebounceState> = SpinMutex::new(DebounceState::new());
static TYPING: AtomicBool = AtomicBool::new(false);

static CHAT_ON_SLOT: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static CLICK_ORIG: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static ENTER_SLOT: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static ESC_ORIG: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static LOSE_ORIG: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

#[inline]
pub fn typing() -> bool {
    TYPING.load(Ordering::Acquire)
}

#[inline]
pub fn wants_key(key: i32) -> bool {
    if !ENABLED_KNOB.bool_or(false) {
        return false;
    }
    let wire = code_of(key, 0);
    let armed = hotkey_store::armed_snapshot();
    armed.iter().any(|&code| (code & !MOD_MASK) == wire)
}

/// Is the very chord of `code` armed, with its modifiers and no others, and may it be sent?
pub fn wants_code(code: i32) -> bool {
    ENABLED_KNOB.bool_or(false) && !typing() && hotkey_store::armed_snapshot().contains(&code)
}

/// Is an input event the press of an armed chord? What handles input ahead of `ui_input` passes it on, so a key of CX's
/// own does not keep a hotkey the player approved from the server.
pub fn claims(ev: SdlRawEvent) -> bool {
    let (press, mods) = match unsafe { ev.ev_type() } {
        SDL_KEYDOWN => unsafe { (ev.sym(), i32::from(ev.key_mod())) },
        SDL_MOUSEBUTTONDOWN => (-i32::from(unsafe { ev.button() }), sdl::raw_mods()),
        _ => return false,
    };
    wants_code(code_of(press, mods))
}

fn format_i32_ascii(v: i32, buf: &mut [u8; 16]) -> &[u8] {
    if v == 0 {
        buf[0] = b'0';
        return &buf[..1];
    }
    let neg = v < 0;
    let mut mag: u32 = if neg {
        v.wrapping_neg() as u32
    } else {
        v as u32
    };
    let mut pos = buf.len();
    while mag > 0 {
        pos -= 1;
        buf[pos] = b'0' + (mag % 10) as u8;
        mag /= 10;
    }
    if neg {
        pos -= 1;
        buf[pos] = b'-';
    }
    &buf[pos..]
}

pub fn emit(code: i32) -> bool {
    if !wants_code(code) {
        return false;
    }
    let now = clock::monotonic_ms();
    {
        let mut st = DEBOUNCE.lock();
        let existing = st.entries.iter().position(|&(c, _)| c == code);
        let (has_prev, prev) = match existing {
            Some(idx) => (true, st.entries[idx].1),
            None => (false, 0),
        };
        if !debounce_allows(has_prev, prev, now, HOTKEY_DEBOUNCE_MS) {
            return false;
        }
        match existing {
            Some(idx) => st.entries[idx].1 = now,
            None => st.entries.push((code, now)),
        }
    }
    crate::runtime::log::global_info(&format!("HotkeyInput: sending code {code} to server"));
    let mut buf = [0u8; 16];
    let payload = format_i32_ascii(code, &mut buf);
    client_api::send_ascii(KEY_PRESS_MAJOR, KEY_PRESS_MINOR, payload)
}

unsafe extern "C" fn on_chat_on(self_ptr: isize) {
    TYPING.store(true, Ordering::Release);
    if let Some(next) = unsafe { read_slot::<fns::SetFocusChatPromptFn>(&CHAT_ON_SLOT) } {
        unsafe { next(self_ptr) };
    }
}

unsafe extern "C" fn on_chat_click(self_ptr: isize) {
    TYPING.store(true, Ordering::Release);
    if let Some(orig) = unsafe { read_trampoline::<fns::ChatHandleLMouseDownFn>(&CLICK_ORIG) } {
        unsafe { orig(self_ptr) };
    }
}

unsafe extern "C" fn on_chat_enter(self_ptr: isize) {
    TYPING.store(false, Ordering::Release);
    if let Some(slot) = unsafe { read_slot::<fns::ChatHandleEnterFn>(&ENTER_SLOT) } {
        unsafe { slot(self_ptr) };
    }
}

unsafe extern "C" fn on_chat_esc(self_ptr: isize) {
    TYPING.store(false, Ordering::Release);
    if let Some(orig) = unsafe { read_trampoline::<fns::ChatHandleEscFn>(&ESC_ORIG) } {
        unsafe { orig(self_ptr) };
    }
}

unsafe extern "C" fn on_chat_lose(self_ptr: isize) {
    TYPING.store(false, Ordering::Release);
    if let Some(orig) = unsafe { read_trampoline::<fns::ChatHandleLoseFocusFn>(&LOSE_ORIG) } {
        unsafe { orig(self_ptr) };
    }
}

/// The stock prompt the player was typing in is gone, closed by no key or click: its module ended.
pub fn typing_over() {
    TYPING.store(false, Ordering::Release);
}

/// Observe the stock chat prompt, so an armed chord typed into it stays with it. The chatbox answers the opener before
/// the observer hears it (`hud::chat`), so with the chatbox on nothing here ever fires.
pub fn init(ctx: &mut HostContext<'_>) -> bool {
    if !crate::services::require_syms(
        ctx,
        &[
            SymId::SetFocusChatPrompt,
            SymId::ChatHandleLMouseDown,
            SymId::ChatHandleEnter,
            SymId::ChatHandleEsc,
            SymId::ChatHandleLoseFocus,
        ],
        "HotkeyInputService",
    ) {
        return false;
    }
    ctx.log
        .info("HotkeyInputService: registered as a chord consumer (framework owns raw capture)");
    let a = unsafe { ctx.hooks.chain_set_focus_chat_prompt(on_chat_on, PROMPT_OBSERVER_PRIORITY) };
    let b = ctx.hooks.install_sym(
        SymId::ChatHandleLMouseDown,
        on_chat_click as *const () as usize as isize,
    );
    let c = ctx.hooks.chain_sym(
        SymId::ChatHandleEnter,
        on_chat_enter as *const () as usize as isize,
        PROMPT_OBSERVER_PRIORITY,
    );
    let d = ctx
        .hooks
        .install_sym(SymId::ChatHandleEsc, on_chat_esc as *const () as usize as isize);
    let e = ctx.hooks.install_sym(
        SymId::ChatHandleLoseFocus,
        on_chat_lose as *const () as usize as isize,
    );
    CHAT_ON_SLOT.store(a.cast::<c_void>(), Ordering::Release);
    ENTER_SLOT.store(c.cast::<c_void>(), Ordering::Release);
    for (slot, tramp) in [(&CLICK_ORIG, b), (&ESC_ORIG, d), (&LOSE_ORIG, e)] {
        let _ = store_trampoline(slot, tramp);
    }
    true
}

pub fn reset_for_test() {
    DEBOUNCE.lock().entries.clear();
    TYPING.store(false, Ordering::Release);
    CHAT_ON_SLOT.store(core::ptr::null_mut(), Ordering::Release);
    CLICK_ORIG.store(core::ptr::null_mut(), Ordering::Release);
    ENTER_SLOT.store(core::ptr::null_mut(), Ordering::Release);
    ESC_ORIG.store(core::ptr::null_mut(), Ordering::Release);
    LOSE_ORIG.store(core::ptr::null_mut(), Ordering::Release);
}
