//! Pure-Rust vanilla chat prompt command dispatch (`managed/Services/Chat/PromptCommandService.cs`).

use core::ffi::c_void;
use core::sync::atomic::{AtomicPtr, Ordering};

use crate::engine::engine_gen::SymId;
use crate::engine::engine_gen::fns::ChatHandleEnterFn;
use crate::engine::engine_gen::views::{CGuiEdit, CGuiInGameChatPrompt};
use crate::runtime::service::{HostContext, RustService};

pub const ENTER_PRIORITY: i32 = 0;
const MAX_LINE_BYTES: usize = 4096;

pub type KnowsCb = unsafe extern "C" fn(ptr: *const u8, len: usize) -> u8;
pub type DispatchCb = unsafe extern "C" fn(ptr: *const u8, len: usize);

static SLOT_ENTER: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static APP_MANAGER_SYM: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static KNOWS_CB: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static DISPATCH_CB: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

const REQUIRED_SYMS: [SymId; 7] = [
    SymId::ChatHandleEnter,
    SymId::ChatHandleEsc,
    SymId::GuiEditGetText,
    SymId::AppendToMsgBuffer,
    SymId::AppManager,
    SymId::ExoStringInit,
    SymId::ExoStringDtor,
];

const REQUIRED_CLASSES: [&str; 4] = [
    "CGuiInGameChatPrompt",
    "CGuiEdit",
    "CClientExoApp",
    "CClientExoAppInternal",
];

pub fn set_callbacks(knows: Option<KnowsCb>, dispatch: Option<DispatchCb>) {
    crate::services::store_opt_fn(&KNOWS_CB, knows);
    crate::services::store_opt_fn(&DISPATCH_CB, dispatch);
}

fn read_line_into(edit: CGuiEdit, dst: &mut [u8; MAX_LINE_BYTES]) -> usize {
    let mut exo = [0u8; 16];
    unsafe { edit.gui_edit_get_text(exo.as_mut_ptr().cast()) };
    let buf = unsafe { core::ptr::read_unaligned(exo.as_ptr().cast::<*const u8>()) };
    let len = unsafe { core::ptr::read_unaligned(exo.as_ptr().add(8).cast::<u32>()) } as usize;
    let mut out_len = 0usize;
    if !buf.is_null() && len > 0 {
        let take = len.min(MAX_LINE_BYTES);
        let slice = unsafe { core::slice::from_raw_parts(buf, take) };
        while out_len < slice.len() {
            let b = slice[out_len];
            if b == b'\n' || b == b'\r' {
                break;
            }
            dst[out_len] = b;
            out_len += 1;
        }
    }
    unsafe { crate::platform::native::destroy_exo_string(exo.as_mut_ptr().cast()) };
    out_len
}

/// The prompt's Enter. A CX command closes the prompt as Escape does, which clears the line, drops the focus and tells
/// the server the same as Enter, and sends nothing. The engine's own body does it because the line's text object is
/// CX's while Alloy runs and the engine's otherwise.
unsafe extern "C" fn on_enter(prompt: isize) {
    let mut line_buf = [0u8; MAX_LINE_BYTES];
    if prompt != 0
        && let Some(close) = crate::engine::engine_gen::fns::chat_handle_esc()
        && let Some(knows) = unsafe { crate::services::read_trampoline::<KnowsCb>(&KNOWS_CB) }
        && let Some(dispatch) = unsafe { crate::services::read_trampoline::<DispatchCb>(&DISPATCH_CB) }
    {
        let len = read_line_into(CGuiInGameChatPrompt::new(prompt).edit(), &mut line_buf);
        if unsafe { knows(line_buf.as_ptr(), len) } != 0 {
            unsafe { close(prompt) };
            unsafe { dispatch(line_buf.as_ptr(), len) };
            return;
        }
    }
    if let Some(next) = unsafe { crate::services::read_slot::<ChatHandleEnterFn>(&SLOT_ENTER) } {
        unsafe { next(prompt) };
    }
}

/// Echo UTF-8 command output line-by-line into the vanilla chat message buffer.
pub fn echo(reply_utf8: &[u8]) {
    let internal = unsafe { crate::services::live_internal(&APP_MANAGER_SYM) };
    if internal.is_null() {
        return;
    }
    let gui = unsafe { internal.in_game_gui() };
    if gui.is_null() {
        return;
    }
    let append_addr = crate::engine::symbols::resolve_sym(SymId::AppendToMsgBuffer);
    if append_addr == 0 {
        return;
    }

    for line in reply_utf8.split(|&b| b == b'\n') {
        let exo = crate::platform::native::OwnedExoString::new(line);
        unsafe { super::chat::append_console_exo(gui.ptr, append_addr, exo) };
    }
}

pub struct PromptCommandRustService;

impl RustService for PromptCommandRustService {
    fn name(&self) -> &'static str {
        "PromptCommandService"
    }

    fn initialize(&mut self, ctx: &mut HostContext<'_>) -> Result<(), &'static str> {
        if !crate::services::require_syms(ctx, &REQUIRED_SYMS, "PromptCommandService") {
            return Err("missing required prompt command symbol");
        }
        if !ctx.builds.require_classes(&REQUIRED_CLASSES) {
            ctx.log.always(
                "PromptCommandService: standing down as a unit -- required engine layout offset missing",
            );
            return Err("missing required prompt command layout");
        }
        let app_mgr = ctx.symbols.resolve(ctx.builds, SymId::AppManager);
        APP_MANAGER_SYM.store(
            core::ptr::with_exposed_provenance_mut(app_mgr as usize),
            Ordering::Release,
        );

        let slot = unsafe { ctx.hooks.chain_chat_handle_enter(on_enter, ENTER_PRIORITY) };
        if slot.is_null() {
            ctx.log.info("PromptCommandService: HandleEnter chain refused (single-owner hook on the symbol)");
            return Err("HandleEnter chain refused");
        }
        SLOT_ENTER.store(slot.cast(), Ordering::Release);
        ctx.log.info("PromptCommandService: vanilla prompt dispatch chained on HandleEnter");
        Ok(())
    }
}
