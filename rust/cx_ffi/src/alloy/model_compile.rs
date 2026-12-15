//! C ABI bridge for `cx_host::services::alloy::model_compile`.

use core::mem::size_of;

use cx_host::runtime::frame::FrameHost;
use cx_host::runtime::hooks::HookManager;
use cx_host::services::alloy::model_compile::{
    ModelCompileCb, ModelCompileRustService, resolve_model_compiler_dir, set_callback,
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
) -> u8 {
    if !mut_ptr_ok(hooks) || !mut_ptr_ok(frames) {
        return 0;
    }
    set_callback(unsafe { opt_fn::<ModelCompileCb>(cb) });
    let mut svc = ModelCompileRustService;
    unsafe { init_rust_service(&mut svc, hooks, frames) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_mdl_compile_set_cb(cb: usize) {
    set_callback(unsafe { opt_fn::<ModelCompileCb>(cb) });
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
