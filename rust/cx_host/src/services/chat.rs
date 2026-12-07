//! Pure-Rust hook owner and runtime state for CX Chat
//! (`managed/Services/Chat/ChatService.cs`, `ChatService.Edit.cs`, `ChatService.ServerChat.cs`).
//!
//! Owns all 12/13 engine hooks (inbound tap, server-chat minor latch, vanilla suppression +
//! Windows inlined-Show fix-ups, and chat prompt openers) plus thread-safe singletons for
//! `TypingLatch`, `ChatAnimState`, and `TellEchoLedger`.

use alloc::format;
use alloc::vec::Vec;
use core::ffi::c_void;
use core::sync::atomic::{AtomicI32, AtomicPtr, Ordering};

use cx_core::chat_core::{
    ChatAnimState, NO_MINOR, TellEchoLedger, TypingLatch, filed_channel,
};

#[cfg(target_os = "windows")]
use crate::engine_gen::views::{CGuiInGameChatPrompt, CGuiInGameChatWindow};
use crate::engine_gen::views::CNWCPlayer;
use crate::engine_gen::{SymId, fns};
use crate::service::HostContext;
use crate::services::{read_slot, read_trampoline, store_opt_fn, store_trampoline};
use crate::sync::SpinMutex;

/// Maximum bytes copied out of an engine `CExoString` (matches `Native.MaxExoLen` = 10 MiB).
const MAX_EXO_LEN: usize = 10 * 1024 * 1024;

/// Chain priority for `HandleServerToPlayerChat` (below nameplate latch; read-only).
pub const SERVER_CHAT_PRIORITY: i32 = 10;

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

/// Managed callback invoked by skip-original `SetFocusChatPrompt` and `ShowChatPrompt`.
pub type OpenCb = unsafe extern "C" fn();

/// Managed callback invoked by skip-original `PrepChatPromptForTell` when player name is valid.
pub type OpenTellCb = unsafe extern "C" fn(name_ptr: *const u8, name_len: usize, player_id: u32);

/// Managed callback invoked by skip-original `ChatPromptSetFocus`.
pub type OpenSetFocusCb = unsafe extern "C" fn(text_ptr: *const u8, text_len: usize);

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
static SERVER_CHAT_MINOR: AtomicI32 = AtomicI32::new(NO_MINOR);

#[cfg(target_os = "windows")]
static PROMPT_CTOR_ORIG: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
#[cfg(target_os = "windows")]
static SPLIT_ORIG: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

static INGEST_CB: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static OPEN_CB: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static OPEN_TELL_CB: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static OPEN_SET_FOCUS_CB: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

static TYPING_LATCH: SpinMutex<TypingLatch> = SpinMutex::new(TypingLatch::new());
static CHAT_ANIM: SpinMutex<ChatAnimState> = SpinMutex::new(ChatAnimState::new());
static TELL_LEDGER: SpinMutex<TellEchoLedger> = SpinMutex::new(TellEchoLedger::new());

/// Read raw bytes from a `CExoString*` (`{ char* buf @ 0; uint len @ 8 }`).
unsafe fn read_exo_raw(exo: isize, cap: usize) -> Vec<u8> {
    if exo == 0 {
        return Vec::new();
    }
    let p = core::ptr::with_exposed_provenance::<u8>(exo as usize);
    let buf = unsafe { core::ptr::read_unaligned(p.cast::<*const u8>()) };
    let mut len = unsafe { core::ptr::read_unaligned(p.add(8).cast::<u32>()) } as usize;
    if buf.is_null() || len == 0 {
        return Vec::new();
    }
    if len > cap {
        crate::log::global_info(&format!(
            "[chat] truncated an engine string of {len} bytes to {cap}"
        ));
        len = cap;
    }
    unsafe { core::slice::from_raw_parts(buf, len) }.to_vec()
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
    if let Some(cb) = unsafe { read_trampoline::<IngestCb>(&INGEST_CB) } {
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

unsafe extern "C" fn on_suppressed(_self_ptr: isize) -> i64 {
    0
}

unsafe extern "C" fn on_suppressed_exo(_self_ptr: isize, exo: isize) -> i64 {
    #[cfg(target_os = "windows")]
    {
        if exo != 0 {
            unsafe {
                crate::native::destroy_exo_string(core::ptr::with_exposed_provenance_mut(
                    exo as usize,
                ));
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    let _ = exo;
    0
}

#[cfg(target_os = "windows")]
unsafe extern "C" fn on_prompt_ctor(self_ptr: isize) -> isize {
    let r = if let Some(orig) = unsafe { read_trampoline::<fns::ChatPromptCtorFn>(&PROMPT_CTOR_ORIG) } {
        unsafe { orig(self_ptr) }
    } else {
        self_ptr
    };
    if self_ptr != 0 {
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
    if self_ptr == 0 {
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
        crate::log::global_info(
            "ChatService: split-off vanilla chat window un-shown (DoSplitScreen inlines Show on Windows)",
        );
    }
}

unsafe extern "C" fn on_open_focus(_self_ptr: isize) {
    if let Some(cb) = unsafe { read_trampoline::<OpenCb>(&OPEN_CB) } {
        unsafe { cb() };
    }
}

unsafe extern "C" fn on_open_show(_self_ptr: isize) {
    if let Some(cb) = unsafe { read_trampoline::<OpenCb>(&OPEN_CB) } {
        unsafe { cb() };
    }
}

unsafe extern "C" fn on_open_tell(_self_ptr: isize, player: isize) {
    if player != 0 {
        let plr = CNWCPlayer::new(player);
        let buf = unsafe { plr.creature_name() };
        let len = unsafe { plr.creature_name_len() } as usize;
        if buf != 0 && len > 0 && len <= 128 {
            let pid = unsafe { plr.player_id() };
            if let Some(cb) = unsafe { read_trampoline::<OpenTellCb>(&OPEN_TELL_CB) } {
                let ptr = core::ptr::with_exposed_provenance::<u8>(buf as usize);
                unsafe { cb(ptr, len, pid) };
                return;
            }
        }
    }
    if let Some(cb) = unsafe { read_trampoline::<OpenCb>(&OPEN_CB) } {
        unsafe { cb() };
    }
}

unsafe extern "C" fn on_open_set_focus(_self_ptr: isize, exo: isize) {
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
        #[cfg(target_os = "windows")]
        unsafe {
            crate::native::destroy_exo_string(core::ptr::with_exposed_provenance_mut(exo as usize));
        }
    }
    if let Some(cb) = unsafe { read_trampoline::<OpenSetFocusCb>(&OPEN_SET_FOCUS_CB) } {
        let ptr = if copy_len == 0 {
            core::ptr::null()
        } else {
            stack_buf.as_ptr()
        };
        unsafe { cb(ptr, copy_len) };
    }
}

/// Install all Chat hooks (inbound tap, server-chat minor latch, vanilla suppression, and openers).
pub fn init(
    ctx: &mut HostContext<'_>,
    ingest_cb: Option<IngestCb>,
    open_cb: Option<OpenCb>,
    open_tell_cb: Option<OpenTellCb>,
    open_set_focus_cb: Option<OpenSetFocusCb>,
) -> bool {
    store_opt_fn(&INGEST_CB, ingest_cb);
    store_opt_fn(&OPEN_CB, open_cb);
    store_opt_fn(&OPEN_TELL_CB, open_tell_cb);
    store_opt_fn(&OPEN_SET_FOCUS_CB, open_set_focus_cb);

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
        ctx.log
            .info("ChatService: chat minor latched (HandleServerToPlayerChat)");
    } else {
        ctx.log.info(
            "ChatService: chat minor not latched (symbol unresolved): DM-channel lines file as Shout",
        );
    }

    // 3. Vanilla chat suppression + Windows inlined-Show fix-ups.
    let _ = unsafe { ctx.hooks.install_append_to_chat_buffer(on_suppressed_exo) };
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
    let _ = unsafe { ctx.hooks.install_chat_window_set_filter(on_suppressed) };
    let _ = unsafe { ctx.hooks.install_chat_window_show(on_suppressed) };
    let _ = unsafe { ctx.hooks.install_chat_prompt_show(on_suppressed) };
    ctx.log.info(
        "ChatService: vanilla chat suppressed (text: AppendToChatBuffer+SetFilter; chrome: Window/Prompt Show)",
    );

    // 4. Skip-original chat openers.
    let _ = unsafe { ctx.hooks.install_set_focus_chat_prompt(on_open_focus) };
    let _ = unsafe { ctx.hooks.install_show_chat_prompt(on_open_show) };
    let _ = unsafe { ctx.hooks.install_prep_chat_prompt_for_tell(on_open_tell) };
    let _ = unsafe { ctx.hooks.install_chat_prompt_set_focus(on_open_set_focus) };

    tap_ok
}

/// Current latched server chat minor (`NO_MINOR` = -1 outside `HandleServerToPlayerChat`).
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

    #[test]
    fn suppressed_handlers_return_zero_on_null() {
        assert_eq!(unsafe { on_suppressed(0) }, 0);
        assert_eq!(unsafe { on_suppressed_exo(0, 0) }, 0);
    }

    #[test]
    fn open_handlers_are_null_safe_without_callbacks() {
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
        assert_eq!(tell_take_echo(&echo).as_deref(), Some(alice.as_slice()));
        tell_clear();
    }
}
