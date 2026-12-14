//! Pure-Rust NPC dialog hooks (`ShowDialogEntry`, `ShowDialogReplies`, `ShowReplyChosen`,
//! `CloseDialog`, `ForceDialogVisible`), stock-panel handover checks, reply sending, and
//! portrait resolution (`managed/Services/Dialog/DialogService.cs`).

use alloc::format;
use core::ffi::c_void;
use core::sync::atomic::{AtomicBool, AtomicPtr, Ordering};

use cx_core::services::dialog::{PaintBlockReason, paint_block_message, paint_block_reason};

use crate::engine::client_api;
use crate::engine::engine_gen::SymId;
use crate::engine::engine_gen::fns::{
    CloseDialogFn, ForceDialogVisibleFn, ShowDialogEntryFn, ShowDialogRepliesFn, ShowReplyChosenFn,
};
use crate::engine::engine_gen::views::{CClientExoApp, CGuiInGame, CNWCObject};
use crate::runtime::knobs::KnobRef;
use crate::platform::native::{MAX_EXO_LEN, read_exo_bytes};
use crate::runtime::service::HostContext;
use crate::services::{live_exo_app, read_trampoline, require_classes, require_syms, store_opt_fn, store_trampoline};
use crate::engine::symbols;

/// Portrait size byte for dialog speaker portraits (`DialogService.PortraitSizeMedium`: 3 = MEDIUM).
pub const PORTRAIT_SIZE_MEDIUM: u8 = 3;

/// `CExoString` stride in bytes (`sizeof(ExoStringRec) == 16`).
pub const EXO_STRING_STRIDE: usize = 16;

pub type ConvOpenedCb = unsafe extern "C" fn(dialog_id: u32);
pub type BoolQueryCb = unsafe extern "C" fn() -> u8;
pub type SoftCloseCb = unsafe extern "C" fn();
pub type EntryCb = unsafe extern "C" fn(
    self_ptr: isize,
    text_ptr: *const u8,
    text_len: usize,
    dialog_id: u32,
    speaker_id: u32,
);
pub type RepliesCb = unsafe extern "C" fn(
    self_ptr: isize,
    num_replies: i32,
    replies: isize,
    indices: isize,
    num_old_replies: i32,
    page_id: u32,
    continue_flag: i32,
);

/// C ABI callback table passed by `DialogService.Initialize`.
#[repr(C)]
#[derive(Copy, Clone, Default)]
pub struct DialogCallbacks {
    pub on_conv_opened: usize,
    pub has_atlas: usize,
    pub is_visible: usize,
    pub on_soft_close: usize,
    pub on_entry: usize,
    pub on_replies: usize,
}

static K_ENABLED: KnobRef = KnobRef::new(b"dialog.enabled");

static APP_MGR_SYM: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static ENGINE_OWNS: AtomicBool = AtomicBool::new(false);

static ENTRY_ORIG: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static REPLIES_ORIG: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static CHOSEN_ORIG: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static CLOSE_ORIG: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static FORCE_ORIG: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

static CB_CONV_OPENED: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static CB_HAS_ATLAS: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static CB_IS_VISIBLE: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static CB_SOFT_CLOSE: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static CB_ENTRY: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static CB_REPLIES: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

const REQUIRED_SYMS: &[SymId] = &[
    SymId::ShowDialogEntry,
    SymId::ShowDialogReplies,
    SymId::ShowReplyChosen,
    SymId::CloseDialog,
    SymId::SendDialogReply,
    SymId::AppManager,
    SymId::ExoStringDtor,
];

const REQUIRED_CLASSES: &[&str] = &["CNWCObject", "CGuiInGame"];

#[inline]
unsafe fn addr_to_opt_fn<T: Copy>(addr: usize) -> Option<T> {
    if addr == 0 || core::mem::size_of::<T>() != core::mem::size_of::<usize>() {
        None
    } else {
        let p = core::ptr::with_exposed_provenance::<()>(addr);
        Some(unsafe { core::mem::transmute_copy::<*const (), T>(&p) })
    }
}

#[inline]
fn ensure_app_mgr_sym() -> isize {
    let cur = APP_MGR_SYM.load(Ordering::Acquire);
    if !cur.is_null() {
        return cur as usize as isize;
    }
    let sym = symbols::resolve_sym(SymId::AppManager);
    if sym > 0 {
        APP_MGR_SYM.store(
            core::ptr::with_exposed_provenance_mut(sym as usize),
            Ordering::Release,
        );
    }
    sym
}

/// Register managed callbacks without installing hooks (used by both `init` and off-device SelfChecks).
pub fn register_callbacks(cbs: DialogCallbacks) {
    store_opt_fn(&CB_CONV_OPENED, unsafe {
        addr_to_opt_fn::<ConvOpenedCb>(cbs.on_conv_opened)
    });
    store_opt_fn(&CB_HAS_ATLAS, unsafe {
        addr_to_opt_fn::<BoolQueryCb>(cbs.has_atlas)
    });
    store_opt_fn(&CB_IS_VISIBLE, unsafe {
        addr_to_opt_fn::<BoolQueryCb>(cbs.is_visible)
    });
    store_opt_fn(&CB_SOFT_CLOSE, unsafe {
        addr_to_opt_fn::<SoftCloseCb>(cbs.on_soft_close)
    });
    store_opt_fn(&CB_ENTRY, unsafe {
        addr_to_opt_fn::<EntryCb>(cbs.on_entry)
    });
    store_opt_fn(&CB_REPLIES, unsafe {
        addr_to_opt_fn::<RepliesCb>(cbs.on_replies)
    });
}

/// Whether the vanilla stock dialog panel currently owns the conversation.
#[inline]
pub fn engine_owns() -> bool {
    ENGINE_OWNS.load(Ordering::Acquire)
}

/// Override the stock-panel ownership flag (used by `DialogService` self-checks).
#[inline]
pub fn set_engine_owns(v: bool) {
    ENGINE_OWNS.store(v, Ordering::Release);
}

/// Directly run the `ShowDialogEntry` hook body (used by off-device `EscapeSelfCheck`).
pub unsafe fn dispatch_show_entry(self_ptr: isize, text: isize, dialog_id: u32, speaker_id: u32) -> i64 {
    unsafe { on_show_entry(self_ptr, text, dialog_id, speaker_id) }
}

/// Directly run the `ShowDialogReplies` hook body (used by off-device `EscapeSelfCheck`).
pub unsafe fn dispatch_show_replies(
    self_ptr: isize,
    num_replies: i32,
    replies: isize,
    indices: isize,
    num_old_replies: i32,
    page_id: u32,
    continue_flag: i32,
) -> i64 {
    unsafe {
        on_show_replies(
            self_ptr,
            num_replies,
            replies,
            indices,
            num_old_replies,
            page_id,
            continue_flag,
        )
    }
}

/// Install the 5 dialog hooks (`ForceDialogVisible` is optional).
pub fn init(ctx: &mut HostContext<'_>, cbs: DialogCallbacks) -> bool {
    register_callbacks(cbs);

    if !require_syms(ctx, REQUIRED_SYMS, "DialogService") {
        return false;
    }
    if !require_classes(ctx, REQUIRED_CLASSES, "DialogService") {
        return false;
    }

    let app_mgr = ctx.symbols.resolve(ctx.builds, SymId::AppManager);
    if app_mgr > 0 {
        APP_MGR_SYM.store(
            core::ptr::with_exposed_provenance_mut(app_mgr as usize),
            Ordering::Release,
        );
    }

    let _ = store_trampoline(
        &ENTRY_ORIG,
        ctx.hooks.install_sym(
            SymId::ShowDialogEntry,
            on_show_entry as *const () as usize as isize,
        ),
    );
    let _ = store_trampoline(
        &REPLIES_ORIG,
        ctx.hooks.install_sym(
            SymId::ShowDialogReplies,
            on_show_replies as *const () as usize as isize,
        ),
    );
    let _ = store_trampoline(
        &CHOSEN_ORIG,
        ctx.hooks.install_sym(
            SymId::ShowReplyChosen,
            on_reply_chosen as *const () as usize as isize,
        ),
    );
    let _ = store_trampoline(
        &CLOSE_ORIG,
        ctx.hooks.install_sym(
            SymId::CloseDialog,
            on_close_dialog as *const () as usize as isize,
        ),
    );
    // Optional: empty body on both builds, no Windows anchor.
    let _ = store_trampoline(
        &FORCE_ORIG,
        ctx.hooks.install_sym(
            SymId::ForceDialogVisible,
            on_force_visible as *const () as usize as isize,
        ),
    );

    if crate::engine::engine_gen::fns::send_dialog_reply().is_some() {
        ctx.log.info(
            "DialogService: hooks installed (Entry/Replies capture, ReplyChosen skip, CloseDialog call-through)",
        );
    } else {
        ctx.log.info(
            "DialogService: hooks attempted but reply sender unresolved (run-demo / non-Linux) -- render only",
        );
    }
    true
}

/// Evaluate whether CX can paint a dialog node arriving on `gui_ptr` (`DialogService.PaintBlocked`).
pub fn paint_blocked_reason(gui_ptr: isize, has_atlas: bool) -> PaintBlockReason {
    if gui_ptr == 0 {
        return paint_block_reason(true, false, has_atlas);
    }
    let gui = CGuiInGame::new(gui_ptr);
    let chat_null = unsafe { gui.chat_window() } == 0;
    paint_block_reason(false, chat_null, has_atlas)
}

/// Resolve a speaker object id to its medium portrait resref (`DialogService.ResolvePortrait`).
pub fn resolve_portrait(speaker_id: u32, out: &mut [u8]) -> usize {
    if out.is_empty() || ensure_app_mgr_sym() <= 0 {
        return 0;
    }
    let app = unsafe { live_exo_app(&APP_MGR_SYM) };
    if app == 0 {
        return 0;
    }
    let Some(obj) = (unsafe { CClientExoApp::new(app).get_game_object(speaker_id) }) else {
        return 0;
    };
    if obj.is_null() {
        return 0;
    }
    let vtbl = unsafe {
        core::ptr::read_unaligned(core::ptr::with_exposed_provenance::<isize>(obj.ptr as usize))
    };
    if vtbl == 0 {
        return 0;
    }
    let o = CNWCObject::new(obj.ptr);
    if unsafe { o.get_portrait_fn() } == 0 {
        return 0;
    }
    // CResRef is 17 bytes; 32-byte zeroed scratch prevents stack canary smash.
    let mut buf = [0u8; 32];
    unsafe { o.get_portrait(buf.as_mut_ptr().cast::<c_void>(), PORTRAIT_SIZE_MEDIUM) };
    let mut n = 0usize;
    while n < 16 && buf[n] != 0 {
        n += 1;
    }
    let copy = n.min(out.len());
    out[..copy].copy_from_slice(&buf[..copy]);
    copy
}

/// Send a dialog reply on the live `CNWCMessage*` (`DialogService.SendReply`).
///
/// Returns `0` when sent, `-1` when `SendDialogReply` is unresolved, `-2` when there is no live `CNWCMessage`.
pub fn send_reply(dialog_id: u32, reply_index: u32, is_abort: u8, page_id: u32) -> i32 {
    let Some(send_fn) = crate::engine::engine_gen::fns::send_dialog_reply() else {
        return -1;
    };
    let msg = client_api::live_message();
    if msg.is_null() {
        return -2;
    }
    unsafe { send_fn(msg as usize as isize, dialog_id, reply_index, is_abort, page_id) };
    0
}

/// Read the `idx`-th reply `CExoString` slice and server reply index from `ShowDialogReplies`'s raw arrays.
///
/// # Safety
/// `replies` must point to at least `idx + 1` valid `CExoString` records when non-zero; `indices`
/// must point to at least `idx + 1` readable `u32` values when non-zero.
pub unsafe fn read_reply_entry<'a>(
    replies: isize,
    indices: isize,
    idx: usize,
) -> (&'a [u8], u32) {
    let text = if replies != 0 {
        let rec_addr = (replies as usize).wrapping_add(idx.wrapping_mul(EXO_STRING_STRIDE));
        let (slice, _) = unsafe {
            read_exo_bytes(
                core::ptr::with_exposed_provenance::<u8>(rec_addr),
                MAX_EXO_LEN,
            )
        };
        slice
    } else {
        &[]
    };
    let server_idx = if indices != 0 {
        let idx_addr = (indices as usize).wrapping_add(idx.wrapping_mul(core::mem::size_of::<u32>()));
        unsafe { core::ptr::read_unaligned(core::ptr::with_exposed_provenance::<u32>(idx_addr)) }
    } else {
        u32::MAX
    };
    (text, server_idx)
}

unsafe extern "C" fn on_show_entry(
    self_ptr: isize,
    text: isize,
    dialog_id: u32,
    speaker_id: u32,
) -> i64 {
    if let Some(cb) = unsafe { read_trampoline::<ConvOpenedCb>(&CB_CONV_OPENED) } {
        unsafe { cb(dialog_id) };
    }

    let enabled = K_ENABLED.bool_or(true);
    let has_atlas = unsafe { read_trampoline::<BoolQueryCb>(&CB_HAS_ATLAS) }
        .map(|f| unsafe { f() } != 0)
        .unwrap_or(false);
    let blocked = if enabled {
        paint_blocked_reason(self_ptr, has_atlas)
    } else {
        PaintBlockReason::None
    };

    if !enabled || blocked != PaintBlockReason::None {
        if let Some(msg) = paint_block_message(blocked) {
            crate::runtime::log::global_info(&format!(
                "[dialog] stock panel takes this node -- {msg} (dlg={dialog_id} spk={speaker_id})"
            ));
        }
        ENGINE_OWNS.store(true, Ordering::Release);
        let visible = unsafe { read_trampoline::<BoolQueryCb>(&CB_IS_VISIBLE) }
            .map(|f| unsafe { f() } != 0)
            .unwrap_or(false);
        if visible
            && let Some(sc) = unsafe { read_trampoline::<SoftCloseCb>(&CB_SOFT_CLOSE) }
        {
            unsafe { sc() };
        }
        return if self_ptr != 0
            && let Some(orig) = unsafe { read_trampoline::<ShowDialogEntryFn>(&ENTRY_ORIG) }
        {
            unsafe { orig(self_ptr, text, dialog_id, speaker_id) }
        } else {
            0
        };
    }

    if ENGINE_OWNS.swap(false, Ordering::AcqRel)
        && self_ptr != 0
        && unsafe { CGuiInGame::new(self_ptr).dialog() } != 0
        && let Some(close) = unsafe { read_trampoline::<CloseDialogFn>(&CLOSE_ORIG) }
    {
        unsafe { close(self_ptr) };
    }

    let (text_slice, _) = if text != 0 {
        unsafe {
            read_exo_bytes(
                core::ptr::with_exposed_provenance::<u8>(text as usize),
                MAX_EXO_LEN,
            )
        }
    } else {
        (&[][..], false)
    };
    if let Some(cb) = unsafe { read_trampoline::<EntryCb>(&CB_ENTRY) } {
        unsafe {
            cb(
                self_ptr,
                text_slice.as_ptr(),
                text_slice.len(),
                dialog_id,
                speaker_id,
            )
        };
    }
    0
}

unsafe extern "C" fn on_show_replies(
    self_ptr: isize,
    num_replies: i32,
    replies: isize,
    indices: isize,
    num_old_replies: i32,
    page_id: u32,
    continue_flag: i32,
) -> i64 {
    if ENGINE_OWNS.load(Ordering::Acquire) {
        return if let Some(orig) = unsafe { read_trampoline::<ShowDialogRepliesFn>(&REPLIES_ORIG) }
        {
            unsafe {
                orig(
                    self_ptr,
                    num_replies,
                    replies,
                    indices,
                    num_old_replies,
                    page_id,
                    continue_flag,
                )
            }
        } else {
            0
        };
    }

    if let Some(cb) = unsafe { read_trampoline::<RepliesCb>(&CB_REPLIES) } {
        unsafe {
            cb(
                self_ptr,
                num_replies,
                replies,
                indices,
                num_old_replies,
                page_id,
                continue_flag,
            )
        };
    }
    0
}

unsafe extern "C" fn on_reply_chosen(self_ptr: isize, a: u32, b: u32, exo: isize) -> i64 {
    if ENGINE_OWNS.load(Ordering::Acquire)
        && let Some(orig) = unsafe { read_trampoline::<ShowReplyChosenFn>(&CHOSEN_ORIG) }
    {
        return unsafe { orig(self_ptr, a, b, exo) };
    }
    // CRITICAL Win64 ABI: when skipping `ShowReplyChosen`, the skipped callee owned the by-value `CExoString` copy.
    #[cfg(target_os = "windows")]
    if exo != 0 {
        unsafe {
            crate::platform::native::destroy_exo_string(core::ptr::with_exposed_provenance_mut(exo as usize))
        };
    }
    0
}

unsafe extern "C" fn on_close_dialog(self_ptr: isize) {
    if let Some(sc) = unsafe { read_trampoline::<SoftCloseCb>(&CB_SOFT_CLOSE) } {
        unsafe { sc() };
    }
    if let Some(orig) = unsafe { read_trampoline::<CloseDialogFn>(&CLOSE_ORIG) } {
        unsafe { orig(self_ptr) };
    }
}

unsafe extern "C" fn on_force_visible(self_ptr: isize, duration: f32) -> i64 {
    if ENGINE_OWNS.load(Ordering::Acquire)
        && let Some(orig) = unsafe { read_trampoline::<ForceDialogVisibleFn>(&FORCE_ORIG) }
    {
        return unsafe { orig(self_ptr, duration) };
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::sync::atomic::AtomicU32;

    static OPENED_ID: AtomicU32 = AtomicU32::new(0);
    static SOFT_CLOSES: AtomicU32 = AtomicU32::new(0);
    static CLOSE_ORIG_CALLS: AtomicU32 = AtomicU32::new(0);

    unsafe extern "C" fn fake_conv_opened(id: u32) {
        OPENED_ID.store(id, Ordering::SeqCst);
    }

    unsafe extern "C" fn fake_soft_close() {
        SOFT_CLOSES.fetch_add(1, Ordering::SeqCst);
    }

    unsafe extern "C" fn fake_close_orig(_self_ptr: isize) {
        CLOSE_ORIG_CALLS.fetch_add(1, Ordering::SeqCst);
    }

    #[test]
    fn null_gui_and_close_dialog_call_through() {
        assert_eq!(paint_blocked_reason(0, true), PaintBlockReason::NoGui);
        let mut buf = [0u8; 32];
        assert_eq!(resolve_portrait(1, &mut buf), 0);

        OPENED_ID.store(0, Ordering::SeqCst);
        SOFT_CLOSES.store(0, Ordering::SeqCst);
        CLOSE_ORIG_CALLS.store(0, Ordering::SeqCst);
        store_opt_fn(&CB_CONV_OPENED, Some(fake_conv_opened as ConvOpenedCb));
        store_opt_fn(&CB_SOFT_CLOSE, Some(fake_soft_close as SoftCloseCb));
        CLOSE_ORIG.store(
            fake_close_orig as *const () as *mut c_void,
            Ordering::Release,
        );

        unsafe { on_close_dialog(0) };
        assert_eq!(SOFT_CLOSES.load(Ordering::SeqCst), 1);
        assert_eq!(CLOSE_ORIG_CALLS.load(Ordering::SeqCst), 1);

        // Null gui forces stock ownership and still notifies ConversationOpened.
        ENTRY_ORIG.store(core::ptr::null_mut(), Ordering::Release);
        unsafe { on_show_entry(0, 0, 77, 99) };
        assert_eq!(OPENED_ID.load(Ordering::SeqCst), 77);
        assert!(ENGINE_OWNS.load(Ordering::Acquire));

        let (slice, idx) = unsafe { read_reply_entry(0, 0, 0) };
        assert!(slice.is_empty());
        assert_eq!(idx, u32::MAX);
    }
}
