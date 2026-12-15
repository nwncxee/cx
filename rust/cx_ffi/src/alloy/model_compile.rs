//! C ABI bridge for `cx_host::services::alloy::model_compile` and headless CLI parsing.

extern crate alloc;

use alloc::vec::Vec;
use core::mem::size_of;

use cx_core::formats::mdl_binary_write::{COMPILE_MODE_NONE, parse_headless_compile_args};
use cx_host::runtime::frame::FrameHost;
use cx_host::runtime::hooks::HookManager;
use cx_host::services::alloy::model_compile::{
    HeadlessCompileCb, ModelCompileCb, ModelCompileRustService, is_headless,
    resolve_model_compiler_dir, set_callback, set_headless, set_headless_callback,
    write_compiled_mdl,
};

use crate::bytes_from_raw;
use crate::host::services::init_rust_service;

#[inline]
fn mut_ptr_ok<T>(p: *mut T) -> bool {
    !p.is_null() && p.is_aligned()
}

#[inline]
unsafe fn opt_fn<T: Copy>(addr: usize) -> Option<T> {
    if addr == 0 || size_of::<T>() != size_of::<usize>() {
        None
    } else {
        let p = core::ptr::with_exposed_provenance::<()>(addr);
        Some(unsafe { core::mem::transmute_copy::<*const (), T>(&p) })
    }
}

fn copy_utf8_out(src: &str, dst: *mut u8, cap: usize) -> usize {
    let bytes = src.as_bytes();
    if dst.is_null() || cap == 0 {
        return bytes.len();
    }
    let n = bytes.len().min(cap - 1);
    unsafe {
        core::ptr::copy_nonoverlapping(bytes.as_ptr(), dst, n);
        *dst.add(n) = 0;
    }
    n
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_mdl_compile_init(
    hooks: *mut HookManager,
    frames: *mut FrameHost,
    cb: usize,
    headless_cb: usize,
) -> u8 {
    if !mut_ptr_ok(hooks) || !mut_ptr_ok(frames) {
        return 0;
    }
    set_callback(unsafe { opt_fn::<ModelCompileCb>(cb) });
    set_headless_callback(unsafe { opt_fn::<HeadlessCompileCb>(headless_cb) });
    let mut svc = ModelCompileRustService;
    unsafe { init_rust_service(&mut svc, hooks, frames) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_mdl_compile_set_cb(cb: usize) {
    set_callback(unsafe { opt_fn::<ModelCompileCb>(cb) });
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_mdl_compile_set_headless(active: u8) {
    set_headless(active != 0);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_mdl_compile_is_headless() -> u8 {
    u8::from(is_headless())
}

fn write_headless_plan(
    plan: &cx_core::formats::mdl_binary_write::HeadlessCompilePlan,
    out_dir_buf: *mut u8,
    out_dir_cap: usize,
    out_models_buf: *mut u8,
    out_models_cap: usize,
) -> u8 {
    if let Some(dir) = plan.out_dir.as_deref() {
        copy_utf8_out(dir, out_dir_buf, out_dir_cap);
    }
    if !out_models_buf.is_null() && out_models_cap > 1 && !plan.models.is_empty() {
        let mut pos = 0usize;
        for m in &plan.models {
            let mb = m.as_bytes();
            // Need room for bytes + NUL separator + final NUL sentinel.
            if pos + mb.len() + 2 > out_models_cap {
                break;
            }
            unsafe {
                core::ptr::copy_nonoverlapping(mb.as_ptr(), out_models_buf.add(pos), mb.len());
                *out_models_buf.add(pos + mb.len()) = 0;
            }
            pos += mb.len() + 1;
        }
        unsafe { *out_models_buf.add(pos) = 0 };
    }
    plan.mode
}

fn parse_nul_argv_bytes(raw: &[u8]) -> cx_core::formats::mdl_binary_write::HeadlessCompilePlan {
    let mut args: Vec<&str> = Vec::new();
    for part in raw.split(|&b| b == 0) {
        if let Ok(s) = core::str::from_utf8(part) {
            args.push(s);
        }
    }
    if args.last() == Some(&"") {
        args.pop();
    }
    parse_headless_compile_args(args)
}

/// Detect headless model-compile CLI flags from the real process command line: reads
/// `/proc/self/cmdline` on Linux (works inside `dlopen`'d `cx_managed.so` where NativeAOT's
/// `Environment.GetCommandLineArgs()` is empty) and uses the caller-supplied `fallback_nul_argv`
/// on Windows (from `GetCommandLineW` via `Environment.GetCommandLineArgs()`). Automatically
/// updates `model_compile::set_headless(plan.active())`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_mdl_compile_detect_headless(
    fallback_nul_argv: *const u8,
    fallback_nul_argv_len: usize,
    out_dir_buf: *mut u8,
    out_dir_cap: usize,
    out_models_buf: *mut u8,
    out_models_cap: usize,
) -> u8 {
    if !out_dir_buf.is_null() && out_dir_cap > 0 {
        unsafe { *out_dir_buf = 0 };
    }
    if !out_models_buf.is_null() && out_models_cap > 0 {
        unsafe { *out_models_buf = 0 };
    }
    #[cfg(target_os = "linux")]
    let proc_bytes = cx_host::platform::fs_os::read_file_bytes("/proc/self/cmdline", 65_536);
    #[cfg(not(target_os = "linux"))]
    let proc_bytes: Option<Vec<u8>> = None;

    let plan = if let Some(ref raw) = proc_bytes
        && !raw.is_empty()
    {
        parse_nul_argv_bytes(raw)
    } else {
        let raw = unsafe { bytes_from_raw(fallback_nul_argv, fallback_nul_argv_len) };
        if raw.is_empty() {
            set_headless(false);
            return COMPILE_MODE_NONE;
        }
        parse_nul_argv_bytes(raw)
    };
    set_headless(plan.active());
    write_headless_plan(&plan, out_dir_buf, out_dir_cap, out_models_buf, out_models_cap)
}

/// Parse NUL-separated process argv bytes (`arg0\0arg1\0...`) via `parse_headless_compile_args`.
///
/// Writes `out_dir` (NUL-terminated) into `out_dir_buf` and NUL-separated model names (ending in
/// an empty entry) into `out_models_buf`, returning the mode constant (`COMPILE_MODE_NONE` = 255
/// when no headless compile flag is present).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_mdl_compile_parse_args(
    nul_argv: *const u8,
    nul_argv_len: usize,
    out_dir_buf: *mut u8,
    out_dir_cap: usize,
    out_models_buf: *mut u8,
    out_models_cap: usize,
) -> u8 {
    if !out_dir_buf.is_null() && out_dir_cap > 0 {
        unsafe { *out_dir_buf = 0 };
    }
    if !out_models_buf.is_null() && out_models_cap > 0 {
        unsafe { *out_models_buf = 0 };
    }
    let raw = unsafe { bytes_from_raw(nul_argv, nul_argv_len) };
    if raw.is_empty() {
        return COMPILE_MODE_NONE;
    }
    let plan = parse_nul_argv_bytes(raw);
    write_headless_plan(&plan, out_dir_buf, out_dir_cap, out_models_buf, out_models_cap)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_mdl_compile_get_dir(out_buf: *mut u8, out_cap: usize) -> usize {
    let Some(dir) = resolve_model_compiler_dir() else {
        if !out_buf.is_null() && out_cap > 0 {
            unsafe { *out_buf = 0 };
        }
        return 0;
    };
    copy_utf8_out(&dir, out_buf, out_cap)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_mdl_compile_write_file(
    name_ptr: *const u8,
    name_len: usize,
    data_ptr: *const u8,
    data_len: usize,
    dir_ptr: *const u8,
    dir_len: usize,
    out_path: *mut u8,
    out_path_cap: usize,
    err_buf: *mut u8,
    err_cap: usize,
) -> u8 {
    let name_bytes = unsafe { bytes_from_raw(name_ptr, name_len) };
    let Ok(name) = core::str::from_utf8(name_bytes) else {
        copy_utf8_out("model name is not valid UTF-8", err_buf, err_cap);
        return 0;
    };
    let data = unsafe { bytes_from_raw(data_ptr, data_len) };
    let dir_override = if !dir_ptr.is_null() && dir_len > 0 {
        let db = unsafe { bytes_from_raw(dir_ptr, dir_len) };
        core::str::from_utf8(db).ok()
    } else {
        None
    };
    match write_compiled_mdl(name, data, dir_override) {
        Ok(full_path) => {
            copy_utf8_out(&full_path, out_path, out_path_cap);
            1
        }
        Err(why) => {
            copy_utf8_out(why, err_buf, err_cap);
            0
        }
    }
}
