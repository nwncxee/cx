//! Pure-Rust hook owner and runtime state for CX Chat
//! (`managed/Services/Chat/ChatService.cs`, `ChatService.Edit.cs`, `ChatService.ServerChat.cs`).
//!
//! Owns all 12/13 engine hooks (inbound tap, server-chat minor latch, vanilla suppression +
//! Windows inlined-Show fix-ups, and chat prompt openers) plus thread-safe singletons for
//! `TypingLatch`, `ChatAnimState`, and `TellEchoLedger`.
//!
//! Hooks go in once, at boot, so they are always installed: while the chatbox is off ([`active`]) every one of them
//! hands its call to the engine, and the stock chat runs as if they were not there.

use alloc::format;
use alloc::vec::Vec;
use core::ffi::c_void;
use core::sync::atomic::{AtomicBool, AtomicI32, AtomicPtr, Ordering};

use cx_core::services::chat::{
    CH_FLAG_CONSOLE, ChatAnimState, MAX_CONSOLE_REPLY_BYTES, NO_MINOR, TellEchoLedger, TypingLatch,
    UNKNOWN_MINOR, chat_active_next, filed_channel, format_console_reply_bytes, prepare_console_cmd_bytes,
};

#[cfg(target_os = "windows")]
use crate::engine::engine_gen::views::{CGuiInGameChatPrompt, CGuiInGameChatWindow};
use crate::engine::engine_gen::views::{CClientExoApp, CGuiInGame, CNWCPlayer};
use crate::engine::engine_gen::{SymId, fns};
use crate::platform::native::OwnedExoString;
use crate::runtime::service::HostContext;
use crate::services::{read_slot, read_trampoline, store_opt_fn, store_trampoline};
use crate::platform::sync::SpinMutex;

/// Maximum bytes copied out of an engine chat `CExoString` (64 KiB; prevents multi-MiB chat line DoS).
const MAX_EXO_LEN: usize = 64 * 1024;

/// Chain priority for `HandleServerToPlayerChat` (below nameplate latch; read-only).
pub const SERVER_CHAT_PRIORITY: i32 = 10;

/// Chain priority on `SetFocusChatPrompt`: outside the server hotkeys' typing observer, which must hear of the stock
/// prompt taking the keyboard and never of the chatbox doing it.
const OPEN_FOCUS_PRIORITY: i32 = 90;
const _: () = assert!(OPEN_FOCUS_PRIORITY > crate::services::hotkeys::input::PROMPT_OBSERVER_PRIORITY);

/// Managed callback invoked after `AppendToMsgBuffer` forwards to original.
pub type IngestCb = unsafe extern "C" fn(
    raw_ptr: *const u8,
    raw_len: usize,
    engine_channel: u32,
    filed_channel: u32,
    minor: i32,
    player_id: u32,
    has_portrait: i32,
    portrait_ptr: *const u8,
    portrait_len: usize,
);

/// Managed callback invoked by `SetFocusChatPrompt` and `ShowChatPrompt` in the engine's place.
pub type OpenCb = unsafe extern "C" fn();

/// Managed callback invoked by `PrepChatPromptForTell` in the engine's place with the player (account) name; empty when unset.
pub type OpenTellCb = unsafe extern "C" fn(name_ptr: *const u8, name_len: usize, player_id: u32);

/// Managed callback invoked by `ChatPromptSetFocus` in the engine's place.
pub type OpenSetFocusCb = unsafe extern "C" fn(text_ptr: *const u8, text_len: usize);

/// `(this, CExoString, channel, player, has_portrait, CResRef)`: `CGuiInGame::AppendToMsgBuffer` and
/// `CGuiInGameChatWindow::AppendToChatBuffer` share it. The callee frees the string on Win64, the caller on SysV.
#[cfg(target_os = "windows")]
type AppendMsgWinFn = unsafe extern "C" fn(isize, isize, u32, u32, i32, *const u8);

#[cfg(not(target_os = "windows"))]
#[repr(C)]
#[derive(Copy, Clone)]
struct CResRef24 {
    a: u64,
    b: u64,
    c: u64,
}

#[cfg(not(target_os = "windows"))]
type AppendMsgSysVFn = unsafe extern "C" fn(isize, isize, u32, u32, i32, CResRef24);

static TAP_ORIG: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static SERVER_CHAT_NEXT: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
/// [`UNKNOWN_MINOR`] until the latch is in.
static SERVER_CHAT_MINOR: AtomicI32 = AtomicI32::new(UNKNOWN_MINOR);

#[cfg(target_os = "windows")]
static PROMPT_CTOR_ORIG: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
#[cfg(target_os = "windows")]
static SPLIT_ORIG: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

/// The hooks that stand in for the stock chat: whether they do, and what each forwards to while they do not.
struct StockChatHooks {
    installed: AtomicBool,
    active: AtomicBool,
    append: AtomicPtr<c_void>,
    set_filter: AtomicPtr<c_void>,
    window_show: AtomicPtr<c_void>,
    prompt_show: AtomicPtr<c_void>,
    show_prompt: AtomicPtr<c_void>,
    prep_tell: AtomicPtr<c_void>,
    prompt_focus: AtomicPtr<c_void>,
    /// A chain cell, not a trampoline: [`OPEN_FOCUS_PRIORITY`].
    open_focus: AtomicPtr<c_void>,
}

impl StockChatHooks {
    const fn new() -> Self {
        const NONE: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
        Self {
            installed: AtomicBool::new(false),
            active: AtomicBool::new(false),
            append: NONE,
            set_filter: NONE,
            window_show: NONE,
            prompt_show: NONE,
            show_prompt: NONE,
            prep_tell: NONE,
            prompt_focus: NONE,
            open_focus: NONE,
        }
    }
}

static STOCK: StockChatHooks = StockChatHooks::new();

/// Whether the CX chatbox is the chat now. Off, the stock chat window and prompt are.
pub fn active() -> bool {
    STOCK.active.load(Ordering::Acquire)
}

/// Follow `chat.enabled` (`wanted`) while the main menu is up, where the engine has no chat window or prompt; a change
/// made in a running game waits. Returns `true` when the chat changed hands.
pub fn follow(wanted: bool, at_main_menu: bool) -> bool {
    let was = active();
    let next = STOCK.installed.load(Ordering::Acquire) && chat_active_next(was, wanted, at_main_menu);
    if next == was {
        return false;
    }
    STOCK.active.store(next, Ordering::Release);
    // What the other chat was in the middle of went with its module.
    crate::services::hotkeys::input::typing_over();
    super::voice_menu::reset();
    true
}

static INGEST_CB: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static LOG_INGEST_CB: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static OPEN_CB: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static OPEN_TELL_CB: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static OPEN_SET_FOCUS_CB: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

struct TapState {
    installed: bool,
}

static TAP_STATE: SpinMutex<TapState> = SpinMutex::new(TapState { installed: false });
static TYPING_LATCH: SpinMutex<TypingLatch> = SpinMutex::new(TypingLatch::new());
static CHAT_ANIM: SpinMutex<ChatAnimState> = SpinMutex::new(ChatAnimState::new());
static TELL_LEDGER: SpinMutex<TellEchoLedger> = SpinMutex::new(TellEchoLedger::new());

static TRUNCATED_LOGGED: AtomicBool = AtomicBool::new(false);

/// Read raw bytes from a `CExoString*` (`{ char* buf @ 0; uint len @ 8 }`).
unsafe fn read_exo_raw(exo: isize, cap: usize) -> Vec<u8> {
    if exo == 0 {
        return Vec::new();
    }
    let p = core::ptr::with_exposed_provenance::<u8>(exo as usize);
    let (bytes, was_cut) = unsafe { crate::platform::native::read_exo_bytes(p, cap) };
    if was_cut && !TRUNCATED_LOGGED.swap(true, Ordering::AcqRel) {
        crate::runtime::log::global_info(&format!(
            "[chat] truncated an engine string to {cap} bytes"
        ));
    }
    bytes.to_vec()
}

fn resref_len(bytes: &[u8; 16]) -> usize {
    let mut n = 0usize;
    while n < 16 && bytes[n] != 0 {
        n += 1;
    }
    n
}

fn dispatch_ingest(
    raw: &[u8],
    channel: u32,
    player_id: u32,
    has_portrait: i32,
    portrait: &[u8; 16],
) {
    let minor = SERVER_CHAT_MINOR.load(Ordering::Acquire);
    let filed = filed_channel(channel, minor);
    let plen = if has_portrait != 0 {
        resref_len(portrait)
    } else {
        0
    };
    let rptr = if raw.is_empty() {
        core::ptr::null()
    } else {
        raw.as_ptr()
    };
    let pptr = if plen == 0 {
        core::ptr::null()
    } else {
        portrait.as_ptr()
    };
    // Invoke log ingest callback FIRST so ChatLogService can tell_peek_echo before ChatService consumes TELL_LEDGER.
    if let Some(cb) = unsafe { read_trampoline::<IngestCb>(&LOG_INGEST_CB) } {
        unsafe {
            cb(
                rptr,
                raw.len(),
                channel,
                filed,
                minor,
                player_id,
                has_portrait,
                pptr,
                plen,
            )
        };
    }
    if active() && let Some(cb) = unsafe { read_trampoline::<IngestCb>(&INGEST_CB) } {
        unsafe {
            cb(
                rptr,
                raw.len(),
                channel,
                filed,
                minor,
                player_id,
                has_portrait,
                pptr,
                plen,
            )
        };
    }
}

#[cfg(target_os = "windows")]
unsafe extern "C" fn on_append_win(
    self_ptr: isize,
    text: isize,
    channel: u32,
    player_id: u32,
    has_portrait: i32,
    portrait_ptr: *const u8,
) {
    let mut portrait = [0u8; 16];
    if !portrait_ptr.is_null() {
        unsafe { core::ptr::copy_nonoverlapping(portrait_ptr, portrait.as_mut_ptr(), 16) };
    }
    // Read BEFORE forwarding: Win64 callee destroys its by-value CExoString.
    let raw = unsafe { read_exo_raw(text, MAX_EXO_LEN) };
    if let Some(orig) = unsafe { read_trampoline::<AppendMsgWinFn>(&TAP_ORIG) } {
        unsafe { orig(self_ptr, text, channel, player_id, has_portrait, portrait_ptr) };
    }
    dispatch_ingest(&raw, channel, player_id, has_portrait, &portrait);
}

#[cfg(not(target_os = "windows"))]
unsafe extern "C" fn on_append_sysv(
    self_ptr: isize,
    text: isize,
    channel: u32,
    player_id: u32,
    has_portrait: i32,
    portrait: CResRef24,
) {
    let raw = unsafe { read_exo_raw(text, MAX_EXO_LEN) };
    if let Some(orig) = unsafe { read_trampoline::<AppendMsgSysVFn>(&TAP_ORIG) } {
        unsafe { orig(self_ptr, text, channel, player_id, has_portrait, portrait) };
    }
    let mut pbytes = [0u8; 16];
    pbytes[0..8].copy_from_slice(&portrait.a.to_le_bytes());
    pbytes[8..16].copy_from_slice(&portrait.b.to_le_bytes());
    dispatch_ingest(&raw, channel, player_id, has_portrait, &pbytes);
}

unsafe extern "C" fn on_server_chat(self_ptr: isize, minor: u8) {
    let prev = SERVER_CHAT_MINOR.swap(minor as i32, Ordering::AcqRel);
    if let Some(next) = unsafe { read_slot::<fns::HandleServerToPlayerChatFn>(&SERVER_CHAT_NEXT) } {
        unsafe { next(self_ptr, minor) };
    }
    SERVER_CHAT_MINOR.store(prev, Ordering::Release);
}

/// The original in `slot`, or `None` while the chatbox stands in for the stock chat.
unsafe fn stock<T: Copy>(slot: &AtomicPtr<c_void>) -> Option<T> {
    if active() { None } else { unsafe { read_trampoline::<T>(slot) } }
}

/// Free a by-value `CExoString` argument we did not forward: its callee's to free on Win64, its caller's on SysV.
unsafe fn drop_exo_arg(exo: isize) {
    #[cfg(target_os = "windows")]
    if exo != 0 {
        unsafe {
            crate::platform::native::destroy_exo_string(core::ptr::with_exposed_provenance_mut(exo as usize));
        }
    }
    #[cfg(not(target_os = "windows"))]
    let _ = exo;
}

#[cfg(target_os = "windows")]
unsafe extern "C" fn on_chat_line_win(
    self_ptr: isize,
    text: isize,
    channel: u32,
    player_id: u32,
    has_portrait: i32,
    portrait: *const u8,
) {
    match unsafe { stock::<AppendMsgWinFn>(&STOCK.append) } {
        Some(orig) => unsafe { orig(self_ptr, text, channel, player_id, has_portrait, portrait) },
        None => unsafe { drop_exo_arg(text) },
    }
}

#[cfg(not(target_os = "windows"))]
unsafe extern "C" fn on_chat_line_sysv(
    self_ptr: isize,
    text: isize,
    channel: u32,
    player_id: u32,
    has_portrait: i32,
    portrait: CResRef24,
) {
    match unsafe { stock::<AppendMsgSysVFn>(&STOCK.append) } {
        Some(orig) => unsafe { orig(self_ptr, text, channel, player_id, has_portrait, portrait) },
        None => unsafe { drop_exo_arg(text) },
    }
}

unsafe extern "C" fn on_set_filter(self_ptr: isize, mask: u32, messages: isize, count: u32) {
    if let Some(orig) = unsafe { stock::<fns::ChatWindowSetFilterFn>(&STOCK.set_filter) } {
        unsafe { orig(self_ptr, mask, messages, count) };
    }
}

unsafe extern "C" fn on_window_show(self_ptr: isize) {
    if let Some(orig) = unsafe { stock::<fns::ChatWindowShowFn>(&STOCK.window_show) } {
        unsafe { orig(self_ptr) };
    }
}

unsafe extern "C" fn on_prompt_show(self_ptr: isize) {
    if let Some(orig) = unsafe { stock::<fns::ChatPromptShowFn>(&STOCK.prompt_show) } {
        unsafe { orig(self_ptr) };
    }
}

#[cfg(target_os = "windows")]
unsafe extern "C" fn on_prompt_ctor(self_ptr: isize) -> isize {
    let r = if let Some(orig) = unsafe { read_trampoline::<fns::ChatPromptCtorFn>(&PROMPT_CTOR_ORIG) } {
        unsafe { orig(self_ptr) }
    } else {
        self_ptr
    };
    if self_ptr != 0 && active() {
        let prompt = CGuiInGameChatPrompt::new(self_ptr);
        if unsafe { prompt.shown() } != 0 {
            if let Some(deact) = fns::gui_panel_deactivate() {
                unsafe { deact(self_ptr, 0) };
                unsafe { prompt.set_shown(0) };
            }
        }
    }
    r
}

#[cfg(target_os = "windows")]
unsafe extern "C" fn on_split_screen(self_ptr: isize, arg: i32) {
    if let Some(orig) = unsafe { read_trampoline::<fns::ChatWindowDoSplitScreenFn>(&SPLIT_ORIG) } {
        unsafe { orig(self_ptr, arg) };
    }
    if self_ptr == 0 || !active() {
        return;
    }
    let win = CGuiInGameChatWindow::new(self_ptr);
    if !unsafe { win.parent() }.is_null() {
        return;
    }
    let split = unsafe { win.split() };
    if split.is_null() || unsafe { split.shown() } == 0 {
        return;
    }
    if let Some(deact) = fns::gui_panel_deactivate() {
        unsafe { deact(split.ptr, 0) };
        unsafe { split.set_shown(0) };
        crate::runtime::log::global_info(
            "ChatService: split-off vanilla chat window un-shown (DoSplitScreen inlines Show on Windows)",
        );
    }
}

unsafe extern "C" fn on_open_focus(self_ptr: isize) {
    if !active() {
        if let Some(next) = unsafe { read_slot::<fns::SetFocusChatPromptFn>(&STOCK.open_focus) } {
            unsafe { next(self_ptr) };
        }
        return;
    }
    if let Some(cb) = unsafe { read_trampoline::<OpenCb>(&OPEN_CB) } {
        unsafe { cb() };
    }
}

unsafe extern "C" fn on_open_show(self_ptr: isize) {
    if let Some(orig) = unsafe { stock::<fns::ShowChatPromptFn>(&STOCK.show_prompt) } {
        unsafe { orig(self_ptr) };
        return;
    }
    if !active() {
        return;
    }
    if let Some(cb) = unsafe { read_trampoline::<OpenCb>(&OPEN_CB) } {
        unsafe { cb() };
    }
}

unsafe extern "C" fn on_open_tell(self_ptr: isize, player: isize) {
    if let Some(orig) = unsafe { stock::<fns::PrepChatPromptForTellFn>(&STOCK.prep_tell) } {
        unsafe { orig(self_ptr, player) };
        return;
    }
    // The engine does nothing for a null player, and for any other formats the PLAYER (account) name into its
    // `/tp` prefill, never the character name; an unset name prefills an empty one.
    if player == 0 || !active() {
        return;
    }
    let plr = CNWCPlayer::new(player);
    let buf = unsafe { plr.player_name() };
    let len = unsafe { plr.player_name_len() } as usize;
    let named = buf != 0 && len > 0 && len <= 128;
    let pid = unsafe { plr.player_id() };
    if let Some(cb) = unsafe { read_trampoline::<OpenTellCb>(&OPEN_TELL_CB) } {
        let ptr = if named {
            core::ptr::with_exposed_provenance::<u8>(buf as usize)
        } else {
            core::ptr::null()
        };
        unsafe { cb(ptr, if named { len } else { 0 }, pid) };
    } else if let Some(cb) = unsafe { read_trampoline::<OpenCb>(&OPEN_CB) } {
        unsafe { cb() };
    }
}

unsafe extern "C" fn on_open_set_focus(self_ptr: isize, exo: isize) {
    if let Some(orig) = unsafe { stock::<fns::ChatPromptSetFocusFn>(&STOCK.prompt_focus) } {
        unsafe { orig(self_ptr, exo) };
        return;
    }
    let mut stack_buf = [0u8; 256];
    let mut copy_len = 0usize;
    if exo != 0 {
        let p = core::ptr::with_exposed_provenance::<u8>(exo as usize);
        let buf = unsafe { core::ptr::read_unaligned(p.cast::<*const u8>()) };
        let len = unsafe { core::ptr::read_unaligned(p.add(8).cast::<u32>()) } as usize;
        if !buf.is_null() && len > 0 && len <= 256 {
            unsafe { core::ptr::copy_nonoverlapping(buf, stack_buf.as_mut_ptr(), len) };
            copy_len = len;
        }
        unsafe { drop_exo_arg(exo) };
    }
    if active() && let Some(cb) = unsafe { read_trampoline::<OpenSetFocusCb>(&OPEN_SET_FOCUS_CB) } {
        let ptr = if copy_len == 0 {
            core::ptr::null()
        } else {
            stack_buf.as_ptr()
        };
        unsafe { cb(ptr, copy_len) };
    }
}

/// Register (or clear) the passive log-ingest callback invoked before the UI ingest callback.
pub fn set_log_ingest_cb(cb: Option<IngestCb>) {
    store_opt_fn(&LOG_INGEST_CB, cb);
}

/// Idempotently install the read-only inbound tap (`AppendToMsgBuffer`) and server-chat minor latch
/// (`HandleServerToPlayerChat`, priority 10). Returns `true` if the tap is installed.
pub fn init_tap(ctx: &mut HostContext<'_>) -> bool {
    if TAP_STATE.lock().installed {
        return true;
    }

    // 1. Inbound tap on AppendToMsgBuffer (OS-specific CResRef ABI).
    #[cfg(target_os = "windows")]
    let tap_handler = on_append_win as *const () as usize as isize;
    #[cfg(not(target_os = "windows"))]
    let tap_handler = on_append_sysv as *const () as usize as isize;

    let tap_ok = store_trampoline(
        &TAP_ORIG,
        ctx.hooks.install_sym(SymId::AppendToMsgBuffer, tap_handler),
    );
    if tap_ok {
        #[cfg(target_os = "windows")]
        ctx.log
            .info("ChatService: inbound tap installed (AppendToMsgBuffer, Win64 CResRef* ABI)");
        #[cfg(not(target_os = "windows"))]
        ctx.log
            .info("ChatService: inbound tap installed (AppendToMsgBuffer)");
    } else {
        ctx.log.info(
            "ChatService: inbound tap not installed (Install returned Zero: symbol unresolved or already hooked)",
        );
    }

    // 2. Server chat minor latch (chained at priority 10).
    let next_slot = unsafe {
        ctx.hooks
            .chain_handle_server_to_player_chat(on_server_chat, SERVER_CHAT_PRIORITY)
    };
    SERVER_CHAT_NEXT.store(next_slot.cast::<c_void>(), Ordering::Release);
    if !next_slot.is_null() {
        SERVER_CHAT_MINOR.store(NO_MINOR, Ordering::Release);
        ctx.log
            .info("ChatService: chat minor latched (HandleServerToPlayerChat)");
    } else {
        ctx.log.info(
            "ChatService: chat minor not latched (symbol unresolved): DM-channel lines file as Shout, voice commands as Tell",
        );
    }

    if tap_ok {
        TAP_STATE.lock().installed = true;
    }
    tap_ok
}

/// Install all Chat hooks (inbound tap, server-chat minor latch, vanilla suppression, and openers), with the chatbox the
/// chat from the start when `on`.
pub fn init(
    ctx: &mut HostContext<'_>,
    on: bool,
    ingest_cb: Option<IngestCb>,
    open_cb: Option<OpenCb>,
    open_tell_cb: Option<OpenTellCb>,
    open_set_focus_cb: Option<OpenSetFocusCb>,
) -> bool {
    store_opt_fn(&INGEST_CB, ingest_cb);
    store_opt_fn(&OPEN_CB, open_cb);
    store_opt_fn(&OPEN_TELL_CB, open_tell_cb);
    store_opt_fn(&OPEN_SET_FOCUS_CB, open_set_focus_cb);

    let tap_ok = init_tap(ctx);

    // 3. Vanilla chat suppression + Windows inlined-Show fix-ups.
    #[cfg(target_os = "windows")]
    let line_handler = on_chat_line_win as *const () as usize as isize;
    #[cfg(not(target_os = "windows"))]
    let line_handler = on_chat_line_sysv as *const () as usize as isize;
    let _ = store_trampoline(
        &STOCK.append,
        ctx.hooks.install_sym(SymId::AppendToChatBuffer, line_handler),
    );
    #[cfg(target_os = "windows")]
    {
        let _ = store_trampoline(
            &PROMPT_CTOR_ORIG,
            ctx.hooks.install_sym(
                SymId::ChatPromptCtor,
                on_prompt_ctor as *const () as usize as isize,
            ),
        );
        let _ = store_trampoline(
            &SPLIT_ORIG,
            ctx.hooks.install_sym(
                SymId::ChatWindowDoSplitScreen,
                on_split_screen as *const () as usize as isize,
            ),
        );
    }
    store_opt_fn(&STOCK.set_filter, unsafe { ctx.hooks.install_chat_window_set_filter(on_set_filter) });
    store_opt_fn(&STOCK.window_show, unsafe { ctx.hooks.install_chat_window_show(on_window_show) });
    store_opt_fn(&STOCK.prompt_show, unsafe { ctx.hooks.install_chat_prompt_show(on_prompt_show) });

    // 4. Chat openers.
    let next = unsafe { ctx.hooks.chain_set_focus_chat_prompt(on_open_focus, OPEN_FOCUS_PRIORITY) };
    STOCK.open_focus.store(next.cast::<c_void>(), Ordering::Release);
    store_opt_fn(&STOCK.show_prompt, unsafe { ctx.hooks.install_show_chat_prompt(on_open_show) });
    store_opt_fn(&STOCK.prep_tell, unsafe { ctx.hooks.install_prep_chat_prompt_for_tell(on_open_tell) });
    store_opt_fn(&STOCK.prompt_focus, unsafe { ctx.hooks.install_chat_prompt_set_focus(on_open_set_focus) });

    // Without the tap the chatbox would stay empty, so the stock chat is the chat.
    let on = on && tap_ok;
    STOCK.active.store(on, Ordering::Release);
    STOCK.installed.store(tap_ok, Ordering::Release);
    ctx.log.info(if on {
        "ChatService: the stock chat's hooks are in; the CX chatbox stands in for it"
    } else {
        "ChatService: the stock chat's hooks are in and pass through; the stock chat runs"
    });

    // 5. Probe FuncInterp once for diagnostic visibility (resolved lazily on ## submit).
    if ctx.symbols.resolve(ctx.builds, SymId::FuncInterp) > 0 {
        ctx.log
            .info("ChatService: console commands active (## -> FuncInterp)");
    } else {
        ctx.log
            .info("ChatService: console commands unavailable (FuncInterp unresolved)");
    }

    tap_ok
}

/// Append one engine `CExoString` to `CGuiInGame::AppendToMsgBuffer` on the console channel
/// (`0x1000_0000`, `GUIINGAME_MESSAGE_CONSOLE`), handling SysV vs Win64 `CResRef` and
/// by-value `CExoString` destruction rules.
///
/// # Safety
/// `gui_ptr` must be a live `CGuiInGame*` and `append_addr` must be the resolved address of
/// `CGuiInGame::AppendToMsgBuffer`.
pub(crate) unsafe fn append_console_exo(gui_ptr: isize, append_addr: isize, exo: OwnedExoString) {
    #[cfg(target_os = "windows")]
    {
        let append: AppendMsgWinFn = unsafe {
            core::mem::transmute::<*const (), AppendMsgWinFn>(
                core::ptr::with_exposed_provenance::<()>(append_addr as usize),
            )
        };
        let resref = [0u8; 32];
        unsafe { append(gui_ptr, exo.as_isize(), CH_FLAG_CONSOLE, 0, 0, resref.as_ptr()) };
        exo.drop_shell_only();
    }
    #[cfg(not(target_os = "windows"))]
    {
        let append: AppendMsgSysVFn = unsafe {
            core::mem::transmute::<*const (), AppendMsgSysVFn>(
                core::ptr::with_exposed_provenance::<()>(append_addr as usize),
            )
        };
        unsafe {
            append(
                gui_ptr,
                exo.as_isize(),
                CH_FLAG_CONSOLE,
                0,
                0,
                CResRef24 { a: 0, b: 0, c: 0 },
            )
        };
        drop(exo);
    }
}

/// Whether vanilla's `/d` would run its console command: the server granted this client game-master
/// permission, or the client is in debug mode (`CGuiInGameChatPrompt::ParseChatString`). For anyone else
/// vanilla swallows the line.
pub fn console_allowed() -> bool {
    let app = unsafe { live_app() };
    if app == 0 {
        return false;
    }
    let internal = unsafe { CClientExoApp::new(app).internal() };
    if !internal.is_null() {
        let net = unsafe { internal.net_layer() };
        if !net.is_null() && unsafe { net.net_layer_get_game_master_permision() }.unwrap_or(0) != 0 {
            return true;
        }
    }
    fns::get_debug_mode().is_some_and(|debug_mode| unsafe { debug_mode(app) } != 0)
}

/// `*g_pAppManager -> CClientExoApp`, or 0 before the app exists.
unsafe fn live_app() -> isize {
    let sym = crate::engine::symbols::resolve_sym(SymId::AppManager);
    if sym <= 0 {
        return 0;
    }
    let mgr = unsafe {
        core::ptr::read_unaligned(core::ptr::with_exposed_provenance::<isize>(sym as usize))
    };
    if mgr == 0 {
        return 0;
    }
    unsafe { core::ptr::read_unaligned(core::ptr::with_exposed_provenance::<isize>(mgr as usize)) }
}

/// Walk `*g_pAppManager -> CClientExoApp::Internal -> InGameGui` without introducing a global static.
unsafe fn live_in_game_gui() -> CGuiInGame {
    let app = unsafe { live_app() };
    if app == 0 {
        return CGuiInGame::new(0);
    }
    let internal = unsafe { CClientExoApp::new(app).internal() };
    if internal.is_null() {
        return CGuiInGame::new(0);
    }
    unsafe { internal.in_game_gui() }
}

/// Core console-command pipeline parameterized by `func_interp` and reply emitter for unit/Miri testing.
fn run_console_command_with<F: FnOnce(&[u8])>(
    cmd_utf8: &[u8],
    func_interp: fns::FuncInterpFn,
    emit: F,
) {
    let raw = crate::platform::native::engine_bytes(cmd_utf8);
    let mut cmd_buf = prepare_console_cmd_bytes(&raw);
    let reply_ptr = unsafe { func_interp(cmd_buf.as_mut_ptr()) };
    let (reply_raw, _) =
        unsafe { crate::platform::native::c_chars(reply_ptr.cast_const(), MAX_CONSOLE_REPLY_BYTES) };
    let formatted = format_console_reply_bytes(reply_raw);
    emit(&formatted);
}

/// Execute a `##`-prefixed console command (payload after `##`, UTF-8) via `FuncInterp` and echo
/// `"**Console**: <result>"` through `CGuiInGame::AppendToMsgBuffer` on `GUIINGAME_MESSAGE_CONSOLE`
/// (`0x1000_0000`), matching vanilla `CGuiInGameChatPrompt::ParseChatString` while avoiding vanilla's
/// null-pointer crash on bare `##`. Returns `true` when `FuncInterp` ran, `false` when unresolved.
pub fn run_console_command(cmd_utf8: &[u8]) -> bool {
    let Some(func_interp) = fns::func_interp() else {
        crate::runtime::log::global_info(
            "[chat] console command dropped: FuncInterp symbol unresolved",
        );
        return false;
    };
    run_console_command_with(cmd_utf8, func_interp, |formatted| {
        let gui = unsafe { live_in_game_gui() };
        let append_addr = crate::engine::symbols::resolve_sym(SymId::AppendToMsgBuffer);
        if !gui.is_null() && append_addr > 0 {
            let exo = OwnedExoString::new_raw(formatted);
            unsafe { append_console_exo(gui.ptr, append_addr, exo) };
        }
    });
    true
}

/// Current latched server chat minor (`NO_MINOR` = -1 outside `HandleServerToPlayerChat`, `UNKNOWN_MINOR` = -2 while
/// that is not hooked).
pub fn server_chat_minor() -> i32 {
    SERVER_CHAT_MINOR.load(Ordering::Acquire)
}

// ---- Singleton accessors for TypingSignal, ChatAnim, TellTarget ----

pub fn typing_focused() -> bool {
    TYPING_LATCH.lock().is_focused()
}

pub fn typing_focus() -> bool {
    TYPING_LATCH.lock().focus()
}

pub fn typing_unfocus() -> bool {
    TYPING_LATCH.lock().unfocus()
}

pub fn typing_reset() {
    TYPING_LATCH.lock().reset();
}

pub fn anim_residual() -> f32 {
    CHAT_ANIM.lock().residual
}

pub fn anim_set_residual(v: f32) {
    CHAT_ANIM.lock().residual = v;
}

pub fn anim_add_residual(px: f32) {
    CHAT_ANIM.lock().add_residual(px);
}

pub fn anim_tick(now_ms: i64, tau_ms: f32) -> f32 {
    CHAT_ANIM.lock().tick(now_ms, tau_ms)
}

pub fn anim_reset(residual: f32) {
    CHAT_ANIM.lock().reset(residual);
}

pub fn tell_sent(recipient: &[u16], wire: &[u16]) {
    TELL_LEDGER.lock().sent(recipient, wire);
}

pub fn tell_peek_echo(raw: &[u16]) -> Option<Vec<u16>> {
    TELL_LEDGER.lock().peek_echo(raw)
}

pub fn tell_take_echo(raw: &[u16]) -> Option<Vec<u16>> {
    TELL_LEDGER.lock().take_echo(raw)
}

pub fn tell_clear() {
    TELL_LEDGER.lock().clear();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resref_len_stops_at_nul_and_16() {
        let mut a = [0u8; 16];
        a[..5].copy_from_slice(b"po_hu");
        assert_eq!(resref_len(&a), 5);
        let b = [b'x'; 16];
        assert_eq!(resref_len(&b), 16);
    }

    static TEST_LOCK: SpinMutex<()> = SpinMutex::new(());

    /// What the fake engine functions were called with, in order.
    static CALLS: SpinMutex<Vec<(&'static str, Vec<isize>)>> = SpinMutex::new(Vec::new());

    fn called(what: &'static str, args: &[isize]) {
        CALLS.lock().push((what, args.to_vec()));
    }

    #[cfg(target_os = "windows")]
    unsafe extern "C" fn engine_line(a: isize, b: isize, c: u32, d: u32, e: i32, f: *const u8) {
        called("line", &[a, b, c as isize, d as isize, e as isize, f as isize]);
    }

    #[cfg(not(target_os = "windows"))]
    unsafe extern "C" fn engine_line(a: isize, b: isize, c: u32, d: u32, e: i32, f: CResRef24) {
        called("line", &[a, b, c as isize, d as isize, e as isize, f.a as isize, f.b as isize, f.c as isize]);
    }

    unsafe extern "C" fn engine_filter(a: isize, b: u32, c: isize, d: u32) {
        called("filter", &[a, b as isize, c, d as isize]);
    }

    unsafe extern "C" fn engine_window_show(a: isize) {
        called("window", &[a]);
    }

    unsafe extern "C" fn engine_prompt_show(a: isize) {
        called("prompt", &[a]);
    }

    unsafe extern "C" fn engine_focus(a: isize) {
        called("focus", &[a]);
    }

    unsafe extern "C" fn engine_show(a: isize) {
        called("show", &[a]);
    }

    unsafe extern "C" fn engine_tell(a: isize, b: isize) {
        called("tell", &[a, b]);
    }

    unsafe extern "C" fn engine_prompt_focus(a: isize, b: isize) {
        called("prefill", &[a, b]);
    }

    unsafe extern "C" fn cx_open() {
        called("cx", &[]);
    }

    /// Every hook of the stock chat once, as the engine calls them.
    unsafe fn call_every_hook() {
        unsafe {
            #[cfg(target_os = "windows")]
            on_chat_line_win(1, 0, 3, 4, 5, core::ptr::null());
            #[cfg(not(target_os = "windows"))]
            on_chat_line_sysv(1, 0, 3, 4, 5, CResRef24 { a: 6, b: 7, c: 8 });
            on_set_filter(1, 0x74f, 3, 4);
            on_window_show(10);
            on_prompt_show(11);
            on_open_focus(12);
            on_open_show(13);
            on_open_tell(14, 0);
            on_open_set_focus(15, 0);
        }
    }

    #[test]
    fn the_hooks_hand_every_call_on_while_the_chatbox_is_off_and_none_while_it_is_on() {
        let _lock = TEST_LOCK.lock();
        #[cfg(target_os = "windows")]
        store_opt_fn::<AppendMsgWinFn>(&STOCK.append, Some(engine_line));
        #[cfg(not(target_os = "windows"))]
        store_opt_fn::<AppendMsgSysVFn>(&STOCK.append, Some(engine_line));
        store_opt_fn::<fns::ChatWindowSetFilterFn>(&STOCK.set_filter, Some(engine_filter));
        store_opt_fn::<fns::ChatWindowShowFn>(&STOCK.window_show, Some(engine_window_show));
        store_opt_fn::<fns::ChatPromptShowFn>(&STOCK.prompt_show, Some(engine_prompt_show));
        store_opt_fn::<fns::ShowChatPromptFn>(&STOCK.show_prompt, Some(engine_show));
        store_opt_fn::<fns::PrepChatPromptForTellFn>(&STOCK.prep_tell, Some(engine_tell));
        store_opt_fn::<fns::ChatPromptSetFocusFn>(&STOCK.prompt_focus, Some(engine_prompt_focus));
        let mut cell = engine_focus as *const () as usize as isize;
        STOCK.open_focus.store((&raw mut cell).cast::<c_void>(), Ordering::Release);
        store_opt_fn::<OpenCb>(&OPEN_CB, Some(cx_open));
        CALLS.lock().clear();

        STOCK.active.store(false, Ordering::Release);
        unsafe { call_every_hook() };
        let off = core::mem::take(&mut *CALLS.lock());
        STOCK.active.store(true, Ordering::Release);
        unsafe { call_every_hook() };
        let on = core::mem::take(&mut *CALLS.lock());

        STOCK.active.store(false, Ordering::Release);
        for slot in [
            &STOCK.append, &STOCK.set_filter, &STOCK.window_show, &STOCK.prompt_show, &STOCK.show_prompt,
            &STOCK.prep_tell, &STOCK.prompt_focus, &STOCK.open_focus, &OPEN_CB,
        ] {
            slot.store(core::ptr::null_mut(), Ordering::Release);
        }

        #[cfg(target_os = "windows")]
        let line = vec![1, 0, 3, 4, 5, 0];
        #[cfg(not(target_os = "windows"))]
        let line = vec![1, 0, 3, 4, 5, 6, 7, 8];
        assert_eq!(
            off,
            [
                ("line", line),
                ("filter", vec![1, 0x74f, 3, 4]),
                ("window", vec![10]),
                ("prompt", vec![11]),
                ("focus", vec![12]),
                ("show", vec![13]),
                ("tell", vec![14, 0]),
                ("prefill", vec![15, 0]),
            ]
        );
        assert_eq!(on, [("cx", vec![]), ("cx", vec![])], "the two openers ask for the CX line, the engine hears nothing");
    }

    #[test]
    fn the_chat_changes_hands_at_the_main_menu_and_only_once_the_hooks_are_in() {
        let _lock = TEST_LOCK.lock();
        STOCK.active.store(false, Ordering::Release);
        STOCK.installed.store(false, Ordering::Release);
        assert!(!follow(true, true) && !active(), "no hooks, no chatbox");
        STOCK.installed.store(true, Ordering::Release);
        assert!(!follow(true, false) && !active(), "a running game keeps the stock chat");
        assert!(follow(true, true) && active());
        assert!(!follow(true, true) && active(), "no second change");
        assert!(!follow(false, false) && active(), "a running game keeps the chatbox");
        assert!(follow(false, true) && !active());
        STOCK.installed.store(false, Ordering::Release);
    }

    #[test]
    fn open_handlers_are_null_safe_without_callbacks() {
        let _lock = TEST_LOCK.lock();
        store_opt_fn::<OpenCb>(&OPEN_CB, None);
        store_opt_fn::<OpenTellCb>(&OPEN_TELL_CB, None);
        store_opt_fn::<OpenSetFocusCb>(&OPEN_SET_FOCUS_CB, None);
        unsafe {
            on_open_focus(0);
            on_open_show(0);
            on_open_tell(0, 0);
            on_open_set_focus(0, 0);
        }
    }

    /// The (engine, filed) channels of every line the log tap was given.
    static FILED: SpinMutex<Vec<(u32, u32)>> = SpinMutex::new(Vec::new());

    unsafe extern "C" fn keep_filed(
        _: *const u8,
        _: usize,
        engine: u32,
        filed: u32,
        _: i32,
        _: u32,
        _: i32,
        _: *const u8,
        _: usize,
    ) {
        FILED.lock().push((engine, filed));
    }

    /// The engine appending a line it flags Tell.
    unsafe fn append_tell_flagged() {
        #[cfg(target_os = "windows")]
        unsafe {
            on_append_win(1, 0, 0x002, 7, 0, core::ptr::null());
        }
        #[cfg(not(target_os = "windows"))]
        unsafe {
            on_append_sysv(1, 0, 0x002, 7, 0, CResRef24 { a: 0, b: 0, c: 0 });
        }
    }

    /// The server chat handler, which appends the line itself.
    unsafe extern "C" fn engine_server_chat(_: isize, _: u8) {
        unsafe { append_tell_flagged() };
    }

    #[test]
    fn a_voice_command_is_talk_and_a_tell_stays_a_tell() {
        let _lock = TEST_LOCK.lock();
        let mut next: fns::HandleServerToPlayerChatFn = engine_server_chat;
        SERVER_CHAT_NEXT.store((&raw mut next).cast::<c_void>(), Ordering::Release);
        set_log_ingest_cb(Some(keep_filed));
        FILED.lock().clear();

        SERVER_CHAT_MINOR.store(NO_MINOR, Ordering::Release);
        unsafe { on_server_chat(1, 0x04) };
        unsafe { append_tell_flagged() };
        // Without the latch nothing tells the two apart, so a line keeps the engine's flag.
        SERVER_CHAT_MINOR.store(UNKNOWN_MINOR, Ordering::Release);
        unsafe { append_tell_flagged() };

        set_log_ingest_cb(None);
        SERVER_CHAT_NEXT.store(core::ptr::null_mut(), Ordering::Release);
        assert_eq!(*FILED.lock(), [(0x002, 0x002), (0x002, 0x001), (0x002, 0x002)]);
    }

    #[test]
    fn singletons_round_trip() {
        typing_reset();
        assert!(!typing_focused());
        assert!(typing_focus());
        assert!(!typing_focus());
        assert!(typing_unfocus());

        anim_reset(100.0);
        assert_eq!(anim_tick(1000, 70.0), 100.0);
        assert!(anim_tick(1070, 70.0) < 100.0);
        anim_reset(0.0);

        tell_clear();
        let alice: Vec<u16> = "Alice".encode_utf16().collect();
        let hi: Vec<u16> = "hi".encode_utf16().collect();
        let echo: Vec<u16> = "Me: [Tell] hi".encode_utf16().collect();
        tell_sent(&alice, &hi);
        assert_eq!(tell_peek_echo(&echo).as_deref(), Some(alice.as_slice()));
        assert_eq!(tell_take_echo(&echo).as_deref(), Some(alice.as_slice()));
        assert_eq!(tell_peek_echo(&echo), None);
        tell_clear();
    }

    unsafe extern "C" fn fake_func_interp_echo(cmd: *mut u8) -> *mut u8 {
        assert!(!cmd.is_null(), "FuncInterp must never receive NULL");
        // SAFETY: `prepare_console_cmd_bytes` guarantees a NUL-terminated buffer.
        let (bytes, _) = unsafe { crate::platform::native::c_chars(cmd.cast_const(), 8192) };
        if bytes.is_empty() {
            b"Function  not found\0".as_ptr().cast_mut()
        } else if bytes == b"DebugMode 1" {
            b"Entered Debug Mode\0".as_ptr().cast_mut()
        } else {
            cmd
        }
    }

    unsafe extern "C" fn fake_func_interp_null(cmd: *mut u8) -> *mut u8 {
        assert!(!cmd.is_null());
        core::ptr::null_mut()
    }

    #[test]
    fn run_console_command_pipeline_formats_and_bounds_under_miri() {
        let mut emitted = Vec::new();
        run_console_command_with(b"DebugMode 1", fake_func_interp_echo, |out| {
            emitted = out.to_vec();
        });
        assert_eq!(emitted, b"**Console**: Entered Debug Mode");

        // Bare ## -> empty payload still passes a valid NUL-terminated "" buffer, never NULL.
        run_console_command_with(b"", fake_func_interp_echo, |out| {
            emitted = out.to_vec();
        });
        assert_eq!(emitted, b"**Console**: Function  not found");

        // Null return pointer from FuncInterp -> "**Console**: " without dereferencing null.
        run_console_command_with(b"dm_god", fake_func_interp_null, |out| {
            emitted = out.to_vec();
        });
        assert_eq!(emitted, b"**Console**: ");

        // Oversized input is capped to MAX_CONSOLE_CMD_BYTES before FuncInterp sees it.
        let huge = alloc::vec![b'a'; cx_core::services::chat::MAX_CONSOLE_CMD_BYTES + 500];
        run_console_command_with(&huge, fake_func_interp_echo, |out| {
            emitted = out.to_vec();
        });
        assert_eq!(
            emitted.len(),
            cx_core::services::chat::CONSOLE_REPLY_PREFIX.len()
                + cx_core::services::chat::MAX_CONSOLE_CMD_BYTES
        );

        // Without an engine binary loaded, FuncInterp is unresolved and returns false safely.
        assert!(!run_console_command(b"DebugMode 1"));
    }
}
