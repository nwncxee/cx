//! Pure-Rust hook owner and output-directory writer for Alloy compiled model dumping:
//! hooks `compileloadedasciimodels`, `compileloadedmodels`, and `compilemodel` so vanilla's
//! `##compileloadedasciimodels`, `##compileloadedmodels`, and `##compilemodel <name>` console
//! commands serialize models directly out of Alloy's `ModelCache` to `<MODELCOMPILER>/<name>.mdl`.

extern crate alloc;

use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use core::ffi::c_void;
use core::sync::atomic::AtomicPtr;

use cx_core::formats::mdl_binary_write::sanitize_mdl_stem;

use crate::engine::engine_gen::views::CExoBase;
use crate::engine::engine_gen::{SymId, fns};
use crate::engine::symbols;
use crate::platform::{fs_os, native};
use crate::platform::sync::{LazyGlobal, SpinMutex};
use crate::runtime::service::{HostContext, RustService};
use crate::services::{read_trampoline, store_opt_fn, store_trampoline};

/// Compile command mode passed to the managed callback.
pub const MODE_LOADED_ASCII: u8 = 0;
pub const MODE_LOADED_ALL: u8 = 1;
pub const MODE_SINGLE: u8 = 2;

/// Capacity of the static NUL-terminated console reply buffer returned to `FuncInterp`.
pub const REPLY_BUF_CAP: usize = 512;

/// Maximum argument bytes read from `compilemodel(char*)`.
const MAX_ARG_BYTES: usize = 256;

/// Managed callback invoked by the three `compile*` console-command hooks.
///
/// Writes a NUL-terminated reply into `reply_buf[..reply_cap]` and returns `1` when Alloy handled
/// the command, or `0` to fall through to the engine's original handler (e.g., when Alloy stood down).
pub type ModelCompileCb = unsafe extern "C" fn(
    mode: u8,
    arg_ptr: *const u8,
    arg_len: usize,
    reply_buf: *mut u8,
    reply_cap: usize,
) -> u8;

/// Heap-pinned NUL-terminated C-string buffer whose address stays stable across mutex unlocks
/// (required because `FuncInterp` reads the returned `const char*` after our hook returns).
struct ReplySlot {
    ptr: *mut u8,
}

// SAFETY: Access to the pointed-to `[u8; REPLY_BUF_CAP]` is serialized through `SpinMutex<ModelCompileState>`.
unsafe impl Send for ReplySlot {}

impl ReplySlot {
    fn new() -> Self {
        let buf = Box::new([0u8; REPLY_BUF_CAP]);
        Self {
            ptr: Box::into_raw(buf).cast::<u8>(),
        }
    }

    fn write_bytes(&mut self, msg: &[u8]) -> *mut u8 {
        let n = msg.len().min(REPLY_BUF_CAP - 1);
        unsafe {
            core::ptr::copy_nonoverlapping(msg.as_ptr(), self.ptr, n);
            *self.ptr.add(n) = 0;
        }
        self.ptr
    }
}

impl Drop for ReplySlot {
    fn drop(&mut self) {
        if !self.ptr.is_null() {
            unsafe {
                drop(Box::from_raw(self.ptr.cast::<[u8; REPLY_BUF_CAP]>()));
            }
            self.ptr = core::ptr::null_mut();
        }
    }
}

struct ModelCompileState {
    reply: ReplySlot,
    installed: bool,
}

impl ModelCompileState {
    fn new() -> Self {
        Self {
            reply: ReplySlot::new(),
            installed: false,
        }
    }
}

static STATE: LazyGlobal<SpinMutex<ModelCompileState>> = LazyGlobal::new();
static ORIG_ASCII: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static ORIG_ALL: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static ORIG_ONE: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static CALLBACK: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

#[inline]
fn state_lock() -> &'static SpinMutex<ModelCompileState> {
    STATE.get_or_init(|| SpinMutex::new(ModelCompileState::new()))
}

/// Register the managed callback that compiles models from `ModelCache`.
pub fn set_callback(cb: Option<ModelCompileCb>) {
    store_opt_fn(&CALLBACK, cb);
}

/// Live `RustService` owning the `compileloadedasciimodels`, `compileloadedmodels`, and
/// `compilemodel` console-command hooks.
pub struct ModelCompileRustService;

impl RustService for ModelCompileRustService {
    fn name(&self) -> &'static str {
        "ModelCompile"
    }

    fn init_order(&self) -> i32 {
        35
    }

    fn initialize(&mut self, ctx: &mut HostContext<'_>) -> Result<(), &'static str> {
        let mut st = state_lock().lock();
        if st.installed {
            return Ok(());
        }

        let ok_ascii = store_trampoline(
            &ORIG_ASCII,
            ctx.hooks.install_sym(
                SymId::CompileLoadedAsciiModels,
                on_compile_loaded_ascii as *const () as usize as isize,
            ),
        );
        let ok_all = store_trampoline(
            &ORIG_ALL,
            ctx.hooks.install_sym(
                SymId::CompileLoadedModels,
                on_compile_loaded_all as *const () as usize as isize,
            ),
        );
        let ok_one = store_trampoline(
            &ORIG_ONE,
            ctx.hooks.install_sym(
                SymId::CompileModel,
                on_compile_one as *const () as usize as isize,
            ),
        );

        st.installed = ok_ascii || ok_all || ok_one;
        ctx.log.info(&format!(
            "ModelCompile: hooks ascii={} all={} single={}",
            if ok_ascii { "ok" } else { "miss" },
            if ok_all { "ok" } else { "miss" },
            if ok_one { "ok" } else { "miss" },
        ));
        Ok(())
    }
}

unsafe fn dispatch_hook(
    mode: u8,
    arg: *mut u8,
    orig_slot: &AtomicPtr<c_void>,
) -> *mut u8 {
    if let Some(cb) = unsafe { read_trampoline::<ModelCompileCb>(&CALLBACK) } {
        let (arg_bytes, _) = unsafe { native::c_chars(arg.cast_const(), MAX_ARG_BYTES) };
        let mut local_reply = [0u8; REPLY_BUF_CAP];
        let handled = unsafe {
            cb(
                mode,
                arg_bytes.as_ptr(),
                arg_bytes.len(),
                local_reply.as_mut_ptr(),
                REPLY_BUF_CAP,
            )
        };
        if handled != 0 {
            let len = local_reply
                .iter()
                .position(|&b| b == 0)
                .unwrap_or(REPLY_BUF_CAP - 1);
            let mut st = state_lock().lock();
            return st.reply.write_bytes(&local_reply[..len]);
        }
    }
    if let Some(orig) = unsafe { read_trampoline::<fns::CompileModelFn>(orig_slot) } {
        unsafe { orig(arg) }
    } else {
        let mut st = state_lock().lock();
        st.reply.write_bytes(b"")
    }
}

unsafe extern "C" fn on_compile_loaded_ascii(arg: *mut u8) -> *mut u8 {
    unsafe { dispatch_hook(MODE_LOADED_ASCII, arg, &ORIG_ASCII) }
}

unsafe extern "C" fn on_compile_loaded_all(arg: *mut u8) -> *mut u8 {
    unsafe { dispatch_hook(MODE_LOADED_ALL, arg, &ORIG_ALL) }
}

unsafe extern "C" fn on_compile_one(arg: *mut u8) -> *mut u8 {
    unsafe { dispatch_hook(MODE_SINGLE, arg, &ORIG_ONE) }
}

#[inline]
fn is_plausible_ptr(p: isize) -> bool {
    (p as usize) >= 0x10000
}

/// Resolve the engine's `MODELCOMPILER` alias directory (`CExoAliasList::GetAliasPath("MODELCOMPILER", 0)`),
/// falling back to `<CExoBase::UserDir>/modelcompiler` when the alias cannot be read.
pub fn resolve_model_compiler_dir() -> Option<String> {
    let base_sym = symbols::resolve_sym(SymId::ExoBase);
    if base_sym <= 0 {
        return None;
    }
    let exo_base_ptr = unsafe {
        core::ptr::read_unaligned(core::ptr::with_exposed_provenance::<isize>(
            base_sym as usize,
        ))
    };
    if !is_plausible_ptr(exo_base_ptr) {
        return None;
    }
    let exo_base = CExoBase::new(exo_base_ptr);

    // 1. Try `CExoAliasList::GetAliasPath("MODELCOMPILER", 0)` (honors nwn.ini [Alias]).
    let alias_list = unsafe { exo_base.alias_list() };
    if !alias_list.is_null() {
        if let Some(get_alias) = fns::alias_get_path() {
            const ALIAS_NAME: &[u8] = b"MODELCOMPILER\0";
            #[repr(C)]
            struct BorrowedExoStr {
                buf: *const u8,
                len: u32,
                cap: u32,
            }
            let query = BorrowedExoStr {
                buf: ALIAS_NAME.as_ptr(),
                len: 13,
                cap: 14,
            };
            let ret = unsafe { get_alias(alias_list.ptr, &query as *const _ as isize, 0) };
            if is_plausible_ptr(ret) {
                let (bytes, was_cut) = unsafe {
                    native::read_exo_bytes(
                        core::ptr::with_exposed_provenance::<u8>(ret as usize),
                        4096,
                    )
                };
                if !was_cut && !bytes.is_empty() {
                    let s = native::decode_engine_path_to_utf8(bytes);
                    let trimmed = s.trim_end_matches(['/', '\\']);
                    if !trimmed.is_empty() {
                        return Some(String::from(trimmed));
                    }
                }
            }
        }
    }

    // 2. Fallback: `<CExoBase::userDir>/modelcompiler`.
    let user_dir_ptr = exo_base.user_dir_ptr();
    if !user_dir_ptr.is_null() {
        let (bytes, was_cut) = unsafe { native::read_exo_bytes(user_dir_ptr.cast::<u8>(), 4096) };
        if !was_cut && !bytes.is_empty() {
            let s = native::decode_engine_path_to_utf8(bytes);
            let trimmed = s.trim_end_matches(['/', '\\']);
            if !trimmed.is_empty() {
                let sep = if cfg!(target_os = "windows") {
                    "\\"
                } else {
                    "/"
                };
                return Some(format!("{trimmed}{sep}modelcompiler"));
            }
        }
    }

    None
}

/// Write a compiled binary `.mdl` payload to `<dir>/<stem>.mdl` atomically.
/// When `dir_override` is `None`, resolves the engine's `MODELCOMPILER` alias directory.
pub fn write_compiled_mdl(
    model_name: &str,
    data: &[u8],
    dir_override: Option<&str>,
) -> Result<String, &'static str> {
    let stem = sanitize_mdl_stem(model_name).ok_or("invalid model name")?;
    let dir = match dir_override {
        Some(d) if !d.is_empty() => String::from(d.trim_end_matches(['/', '\\'])),
        _ => resolve_model_compiler_dir().ok_or("MODELCOMPILER directory unavailable")?,
    };
    if !fs_os::create_dir_all(&dir) {
        return Err("could not create modelcompiler directory");
    }
    let sep = if cfg!(target_os = "windows") {
        "\\"
    } else {
        "/"
    };
    let full = format!("{dir}{sep}{stem}.mdl");
    if !fs_os::write_file_atomic(&full, data) {
        return Err("could not write compiled .mdl file");
    }
    Ok(full)
}

#[cfg(test)]
mod tests {
    use super::*;

    unsafe extern "C" fn test_cb(
        mode: u8,
        arg_ptr: *const u8,
        arg_len: usize,
        reply_buf: *mut u8,
        reply_cap: usize,
    ) -> u8 {
        let arg = if arg_ptr.is_null() || arg_len == 0 {
            ""
        } else {
            core::str::from_utf8(unsafe { core::slice::from_raw_parts(arg_ptr, arg_len) })
                .unwrap_or("")
        };
        let msg = format!("mode={mode} arg={arg}\n");
        let n = msg.len().min(reply_cap.saturating_sub(1));
        unsafe {
            core::ptr::copy_nonoverlapping(msg.as_ptr(), reply_buf, n);
            *reply_buf.add(n) = 0;
        }
        1
    }

    #[test]
    fn hook_dispatch_writes_nul_terminated_reply() {
        set_callback(Some(test_cb));
        let mut arg = *b"c_dragon\0";
        let ptr = unsafe { on_compile_one(arg.as_mut_ptr()) };
        assert!(!ptr.is_null());
        let (bytes, _) = unsafe { native::c_chars(ptr.cast_const(), REPLY_BUF_CAP) };
        assert_eq!(bytes, b"mode=2 arg=c_dragon\n");
        set_callback(None);
    }

    #[test]
    fn write_compiled_mdl_rejects_traversal() {
        assert!(write_compiled_mdl("../escape", b"\0\0\0\0", Some("/tmp")).is_err());
    }
}
