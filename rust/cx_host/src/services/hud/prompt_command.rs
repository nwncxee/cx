//! Pure-Rust vanilla chat prompt command dispatch (`managed/Services/Chat/PromptCommandService.cs`).

use core::ffi::c_void;
use core::sync::atomic::{AtomicPtr, AtomicU8, Ordering};

use crate::engine::engine_gen::SymId;
use crate::engine::engine_gen::fns::ChatHandleEnterFn;
use crate::engine::engine_gen::views::{CGuiEdit, CGuiInGameChatPrompt};
use crate::runtime::service::{HostContext, RustService};

pub const ENTER_PRIORITY: i32 = 0;
const CONSOLE_CHANNEL: u32 = 0x1000_0000;
const MAX_LINE_BYTES: usize = 4096;

pub type KnowsCb = unsafe extern "C" fn(ptr: *const u8, len: usize) -> u8;
pub type DispatchCb = unsafe extern "C" fn(ptr: *const u8, len: usize);

static EMPTY_CSTR: [u8; 1] = [0];
static SLOT_ENTER: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static APP_MANAGER_SYM: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static KNOWS_CB: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static DISPATCH_CB: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static PROBE_STATE: AtomicU8 = AtomicU8::new(0); // 0=unprobed, 1=ok, 2=failed

const REQUIRED_SYMS: [SymId; 6] = [
    SymId::ChatHandleEnter,
    SymId::GuiEditGetText,
    SymId::AppendToMsgBuffer,
    SymId::AppManager,
    SymId::ExoStringInit,
    SymId::ExoStringDtor,
];

const REQUIRED_CLASSES: [&str; 5] = [
    "CGuiInGameChatPrompt",
    "CGuiEdit",
    "CAurString",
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

fn try_clear(edit: CGuiEdit) -> bool {
    let str_view = unsafe { edit.string() };
    if str_view.is_null() {
        return false;
    }
    let state = match PROBE_STATE.load(Ordering::Acquire) {
        0 => {
            let ok = unsafe { crate::engine::builds::global().probe_class("CAurString", str_view.ptr as usize) };
            let next = if ok { 1 } else { 2 };
            PROBE_STATE.store(next, Ordering::Release);
            next
        }
        s => s,
    };
    if state != 1 {
        return false;
    }
    let empty_addr = (&raw const EMPTY_CSTR).cast::<u8>() as usize as isize;
    unsafe { str_view.set_text(empty_addr) };
    true
}

unsafe extern "C" fn on_enter(prompt: isize) {
    let mut hit = false;
    let mut line_buf = [0u8; MAX_LINE_BYTES];
    let mut line_len = 0usize;

    if prompt != 0 {
        let edit = CGuiInGameChatPrompt::new(prompt).edit();
        line_len = read_line_into(edit, &mut line_buf);
        if let Some(knows) = unsafe { crate::services::read_trampoline::<KnowsCb>(&KNOWS_CB) }
            && unsafe { knows(line_buf.as_ptr(), line_len) } != 0
        {
            hit = try_clear(edit);
        }
    }

    if let Some(next) = unsafe { crate::services::read_slot::<ChatHandleEnterFn>(&SLOT_ENTER) } {
        unsafe { next(prompt) };
    }

    if hit && let Some(dispatch) = unsafe { crate::services::read_trampoline::<DispatchCb>(&DISPATCH_CB) } {
        unsafe { dispatch(line_buf.as_ptr(), line_len) };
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
        #[cfg(target_os = "windows")]
        {
            type AppendWinFn = unsafe extern "C" fn(isize, isize, u32, u32, i32, *const u8);
            let append: AppendWinFn = unsafe {
                core::mem::transmute::<*const (), AppendWinFn>(
                    core::ptr::with_exposed_provenance::<()>(append_addr as usize),
                )
            };
            let resref = [0u8; 32];
            unsafe { append(gui.ptr, exo.as_isize(), CONSOLE_CHANNEL, 0, 0, resref.as_ptr()) };
            exo.drop_shell_only();
        }
        #[cfg(not(target_os = "windows"))]
        {
            #[repr(C)]
            struct CResRef24 {
                a: u64,
                b: u64,
                c: u64,
            }
            type AppendSysVFn = unsafe extern "C" fn(isize, isize, u32, u32, i32, CResRef24);
            let append: AppendSysVFn = unsafe {
                core::mem::transmute::<*const (), AppendSysVFn>(
                    core::ptr::with_exposed_provenance::<()>(append_addr as usize),
                )
            };
            unsafe {
                append(
                    gui.ptr,
                    exo.as_isize(),
                    CONSOLE_CHANNEL,
                    0,
                    0,
                    CResRef24 { a: 0, b: 0, c: 0 },
                )
            };
            drop(exo);
        }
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
        PROBE_STATE.store(0, Ordering::Release);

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
