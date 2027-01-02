//! C ABI exports bridging `cx_core` + `cx_host` to managed framework shims (`RustHost`, `ConfigFile`, `LogParts`).

use alloc::boxed::Box;

use cx_core::framework::client_builds::{ParsedBuild, parse_build_tsv};
use cx_core::framework::cmd_registry::{CmdRegistry, cmd_registry_new, normalize_cmd_name};
use cx_core::framework::config_text::CfgSpan;
use cx_core::framework::hook_plan::{ChainLink, order_and_wire};
use cx_core::framework::image_id::is_anonymous_maps_line;
use cx_core::framework::knob_core::{
    clamp_f32, clamp_i32, is_retired_key, parse_hex_colour, parse_knob_bool, parse_swatch_hex8,
    rgba_channels, text_list_format, text_list_parse,
};

use cx_host::engine::builds;
use cx_host::runtime::frame::{FrameHost, ManagedFrameDispatchFn, NativeFrameFn};
use cx_host::runtime::hooks::{FunchookApi, HookManager};
use cx_host::runtime::log::{FfiLogCb, keep_tail_start, set_global_log, utf8_trunc_len};
use cx_host::runtime::panic_log;
use cx_host::runtime::service::HostRuntime;
use cx_host::engine::symbols;

use crate::bytes_from_raw;

#[inline]
unsafe fn slice_or_empty<'a>(ptr: *const u8, len: usize) -> &'a [u8] {
    if ptr.is_null() || len == 0 {
        &[]
    } else {
        unsafe { bytes_from_raw(ptr, len) }
    }
}

#[inline]
unsafe fn copy_bytes_out(src: &[u8], dst: *mut u8, cap: usize) -> usize {
    if !dst.is_null() && cap > 0 && !src.is_empty() {
        let n = src.len().min(cap);
        unsafe { core::ptr::copy_nonoverlapping(src.as_ptr(), dst, n) };
    }
    src.len()
}

// ---- Config & Log (cx_core.csproj P/Invokes) ----

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_cfg_scan_pairs(
    text_ptr: *const u8,
    text_len: usize,
    out_spans: *mut CfgSpan,
    cap: usize,
) -> usize {
    let bytes = unsafe { slice_or_empty(text_ptr, text_len) };
    if bytes.is_empty() {
        return 0;
    }
    let spans = cx_core::framework::config_text::scan_cfg_pairs(bytes);
    if !out_spans.is_null() && cap > 0 && !spans.is_empty() {
        let count = spans.len().min(cap);
        unsafe { core::ptr::copy_nonoverlapping(spans.as_ptr(), out_spans, count) };
    }
    spans.len()
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_log_utf8_trunc_len(ptr: *const u8, len: usize, cap: usize) -> usize {
    let bytes = unsafe { slice_or_empty(ptr, len) };
    utf8_trunc_len(bytes, cap)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_log_keep_tail_start(ptr: *const u8, len: usize) -> usize {
    let bytes = unsafe { slice_or_empty(ptr, len) };
    keep_tail_start(bytes)
}

/// The managed logger is about to open cx.log: the line of a Rust panic waits until it is done.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_panic_log_writer_starts() {
    panic_log::writer_starts();
}

/// It has closed cx.log. The path is the part lines go to now, or empty when that is the same as before.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_panic_log_writer_ends(ptr: *const u8, len: usize) {
    let path = unsafe { slice_or_empty(ptr, len) };
    panic_log::writer_ends(core::str::from_utf8(path).unwrap_or(""));
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_fs_file_id_path(
    path_ptr: *const u8,
    path_len: usize,
    out_volume: *mut u64,
    out_index: *mut u64,
) -> u8 {
    let bytes = unsafe { slice_or_empty(path_ptr, path_len) };
    if bytes.is_empty() {
        return 0;
    }
    let Ok(path) = core::str::from_utf8(bytes) else {
        return 0;
    };
    let Some(id) = cx_host::platform::fs_os::file_identity_of_path(path) else {
        return 0;
    };
    if !out_volume.is_null() {
        unsafe { *out_volume = id.volume };
    }
    if !out_index.is_null() {
        unsafe { *out_index = id.index };
    }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_fs_file_id_handle(
    handle: isize,
    out_volume: *mut u64,
    out_index: *mut u64,
) -> u8 {
    let Some(id) = cx_host::platform::fs_os::file_identity_of_handle(handle) else {
        return 0;
    };
    if !out_volume.is_null() {
        unsafe { *out_volume = id.volume };
    }
    if !out_index.is_null() {
        unsafe { *out_index = id.index };
    }
    1
}

// ---- Image Identity ----

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_image_detect(
    out_key: *mut u8,
    key_cap: usize,
    out_lo: *mut u64,
    out_hi: *mut u64,
    out_stamp: *mut u32,
    out_base: *mut usize,
) -> usize {
    let id = &builds::global().identity;
    if !out_lo.is_null() {
        unsafe { *out_lo = id.image_lo };
    }
    if !out_hi.is_null() {
        unsafe { *out_hi = id.image_hi };
    }
    if !out_stamp.is_null() {
        unsafe { *out_stamp = id.pe_stamp };
    }
    if !out_base.is_null() {
        unsafe { *out_base = id.base };
    }
    unsafe { copy_bytes_out(id.key.as_bytes(), out_key, key_cap) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_image_is_anon_maps(ptr: *const u8, len: usize) -> u8 {
    let bytes = unsafe { slice_or_empty(ptr, len) };
    u8::from(is_anonymous_maps_line(bytes))
}

// ---- Build Table Parsing & Current Build Parity ----

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_builds_parse_tsv(
    text_ptr: *const u8,
    text_len: usize,
    res_ptr: *const u8,
    res_len: usize,
) -> *mut ParsedBuild {
    let text = unsafe { slice_or_empty(text_ptr, text_len) };
    let res = unsafe { slice_or_empty(res_ptr, res_len) };
    Box::into_raw(Box::new(parse_build_tsv(text, res)))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_builds_free(h: *mut ParsedBuild) {
    if !h.is_null() {
        unsafe { drop(Box::from_raw(h)) };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_builds_meta(
    h: *const ParsedBuild,
    out_stamp: *mut u32,
    out_off_count: *mut usize,
    out_rva_count: *mut usize,
    out_lva_count: *mut usize,
    out_err_count: *mut usize,
) -> i32 {
    if h.is_null() {
        return 0;
    }
    let b = unsafe { &*h };
    if !out_stamp.is_null() {
        unsafe { *out_stamp = b.stamp };
    }
    if !out_off_count.is_null() {
        unsafe { *out_off_count = b.offsets.len() };
    }
    if !out_rva_count.is_null() {
        unsafe { *out_rva_count = b.rvas.len() };
    }
    if !out_lva_count.is_null() {
        unsafe { *out_lva_count = b.lvas.len() };
    }
    if !out_err_count.is_null() {
        unsafe { *out_err_count = b.errors.len() };
    }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_builds_name(h: *const ParsedBuild, buf: *mut u8, cap: usize) -> usize {
    if h.is_null() {
        return 0;
    }
    let b = unsafe { &*h };
    unsafe { copy_bytes_out(&b.name, buf, cap) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_builds_linux_key(h: *const ParsedBuild, buf: *mut u8, cap: usize) -> usize {
    if h.is_null() {
        return 0;
    }
    let b = unsafe { &*h };
    unsafe { copy_bytes_out(&b.linux_key, buf, cap) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_builds_windows_key(h: *const ParsedBuild, buf: *mut u8, cap: usize) -> usize {
    if h.is_null() {
        return 0;
    }
    let b = unsafe { &*h };
    unsafe { copy_bytes_out(&b.windows_key, buf, cap) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_builds_offset_at(
    h: *const ParsedBuild,
    idx: usize,
    cls_buf: *mut u8,
    cls_cap: usize,
    cls_len: *mut usize,
    fld_buf: *mut u8,
    fld_cap: usize,
    fld_len: *mut usize,
    out_has_lin: *mut u8,
    out_lin: *mut i32,
    out_has_win: *mut u8,
    out_win: *mut i32,
) -> i32 {
    if h.is_null() {
        return 0;
    }
    let b = unsafe { &*h };
    let Some(e) = b.offsets.get(idx) else {
        return 0;
    };
    let cl = unsafe { copy_bytes_out(&e.class_name, cls_buf, cls_cap) };
    let fl = unsafe { copy_bytes_out(&e.field_name, fld_buf, fld_cap) };
    if !cls_len.is_null() {
        unsafe { *cls_len = cl };
    }
    if !fld_len.is_null() {
        unsafe { *fld_len = fl };
    }
    if !out_has_lin.is_null() {
        unsafe { *out_has_lin = u8::from(e.linux.is_some()) };
    }
    if !out_lin.is_null() {
        unsafe { *out_lin = e.linux.unwrap_or(0) };
    }
    if !out_has_win.is_null() {
        unsafe { *out_has_win = u8::from(e.windows.is_some()) };
    }
    if !out_win.is_null() {
        unsafe { *out_win = e.windows.unwrap_or(0) };
    }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_builds_rva_at(
    h: *const ParsedBuild,
    idx: usize,
    name_buf: *mut u8,
    cap: usize,
    name_len: *mut usize,
    out_val: *mut i32,
) -> i32 {
    if h.is_null() {
        return 0;
    }
    let b = unsafe { &*h };
    let Some(e) = b.rvas.get(idx) else {
        return 0;
    };
    let nl = unsafe { copy_bytes_out(&e.name, name_buf, cap) };
    if !name_len.is_null() {
        unsafe { *name_len = nl };
    }
    if !out_val.is_null() {
        unsafe { *out_val = e.value };
    }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_builds_lva_at(
    h: *const ParsedBuild,
    idx: usize,
    name_buf: *mut u8,
    cap: usize,
    name_len: *mut usize,
    out_val: *mut i32,
) -> i32 {
    if h.is_null() {
        return 0;
    }
    let b = unsafe { &*h };
    let Some(e) = b.lvas.get(idx) else {
        return 0;
    };
    let nl = unsafe { copy_bytes_out(&e.name, name_buf, cap) };
    if !name_len.is_null() {
        unsafe { *name_len = nl };
    }
    if !out_val.is_null() {
        unsafe { *out_val = e.value };
    }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_builds_error_at(
    h: *const ParsedBuild,
    idx: usize,
    buf: *mut u8,
    cap: usize,
) -> usize {
    if h.is_null() {
        return 0;
    }
    let b = unsafe { &*h };
    let Some(msg) = b.errors.get(idx) else {
        return 0;
    };
    unsafe { copy_bytes_out(msg, buf, cap) }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_builds_embedded_count() -> usize {
    cx_host::engine::engine_gen::EMBEDDED_BUILDS.len()
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_builds_current_meta(
    out_ok: *mut u8,
    out_stamp: *mut u32,
    out_unresolved_win: *mut usize,
    out_missing_os: *mut usize,
    name_buf: *mut u8,
    name_cap: usize,
) -> usize {
    let reg = builds::global();
    if !out_ok.is_null() {
        unsafe { *out_ok = u8::from(reg.is_key_ok()) };
    }
    if !out_stamp.is_null() {
        unsafe { *out_stamp = reg.current_stamp() };
    }
    if !out_unresolved_win.is_null() {
        unsafe { *out_unresolved_win = reg.unresolved_win_count };
    }
    if !out_missing_os.is_null() {
        unsafe { *out_missing_os = reg.missing_os_count };
    }
    unsafe { copy_bytes_out(reg.current_name().as_bytes(), name_buf, name_cap) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_builds_offset_by_name(
    cls_ptr: *const u8,
    cls_len: usize,
    fld_ptr: *const u8,
    fld_len: usize,
    out_has_lin: *mut u8,
    out_lin: *mut i32,
    out_has_win: *mut u8,
    out_win: *mut i32,
) -> i32 {
    let cls = unsafe { slice_or_empty(cls_ptr, cls_len) };
    let fld = unsafe { slice_or_empty(fld_ptr, fld_len) };
    let (lin, win) = builds::global().offset_by_name(cls, fld);
    if !out_has_lin.is_null() {
        unsafe { *out_has_lin = u8::from(lin.is_some()) };
    }
    if !out_lin.is_null() {
        unsafe { *out_lin = lin.unwrap_or(0) };
    }
    if !out_has_win.is_null() {
        unsafe { *out_has_win = u8::from(win.is_some()) };
    }
    if !out_win.is_null() {
        unsafe { *out_win = win.unwrap_or(0) };
    }
    i32::from(lin.is_some() || win.is_some())
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_builds_rva_by_name(sym_ptr: *const u8, sym_len: usize) -> i32 {
    let sym = unsafe { slice_or_empty(sym_ptr, sym_len) };
    builds::global().rva_by_name(sym)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_builds_lva_by_name(sym_ptr: *const u8, sym_len: usize) -> i32 {
    let sym = unsafe { slice_or_empty(sym_ptr, sym_len) };
    builds::global().lva_by_name(sym)
}

// ---- Symbols ----

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_host_resolve_symbol(name_ptr: *const u8, name_len: usize) -> isize {
    let bytes = unsafe { slice_or_empty(name_ptr, name_len) };
    if bytes.is_empty() {
        return 0;
    }
    match core::str::from_utf8(bytes) {
        Ok(s) => symbols::resolve_by_name(s),
        Err(_) => 0,
    }
}

// ---- Hooks ----

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_hooks_create(api: *const FunchookApi) -> *mut HookManager {
    let table = if api.is_null() {
        FunchookApi::default()
    } else {
        unsafe { *api }
    };
    Box::into_raw(Box::new(HookManager::new(table)))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_hooks_destroy(h: *mut HookManager) {
    if !h.is_null() {
        unsafe { drop(Box::from_raw(h)) };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_hooks_install_at(
    h: *mut HookManager,
    target: isize,
    handler: isize,
    out_rc: *mut i32,
) -> isize {
    if h.is_null() {
        return 0;
    }
    let mut rc = 0;
    let tramp = unsafe { &mut *h }.install_at(target, handler, &mut rc);
    if !out_rc.is_null() {
        unsafe { *out_rc = rc };
    }
    tramp
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_hooks_chain_at(
    h: *mut HookManager,
    target: isize,
    handler: isize,
    priority: i32,
    out_layer: *mut i32,
) -> *mut isize {
    if h.is_null() {
        return core::ptr::null_mut();
    }
    let mut layer = 0;
    let slot = unsafe { &mut *h }.chain_at(target, handler, priority, &mut layer);
    if !out_layer.is_null() {
        unsafe { *out_layer = layer };
    }
    slot
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_hooks_commit(h: *mut HookManager) -> i32 {
    if h.is_null() {
        return 0;
    }
    unsafe { &mut *h }.commit()
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_hooks_order_and_wire(
    links: *mut ChainLink,
    count: usize,
    tramp: u64,
) -> usize {
    if links.is_null() || count == 0 {
        return 0;
    }
    let slice = unsafe { core::slice::from_raw_parts_mut(links, count) };
    let steps = order_and_wire(slice, tramp);
    for st in &steps {
        if st.slot_addr != 0 {
            unsafe {
                *core::ptr::with_exposed_provenance_mut::<isize>(st.slot_addr as usize) =
                    st.next_target as usize as isize;
            }
        }
    }
    steps.len()
}

// ---- Frame Host ----

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_frame_create() -> *mut FrameHost {
    Box::into_raw(Box::new(FrameHost::new()))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_frame_destroy(h: *mut FrameHost) {
    if !h.is_null() {
        unsafe { drop(Box::from_raw(h)) };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_frame_is_sealed(h: *const FrameHost) -> u8 {
    if h.is_null() {
        return 0;
    }
    u8::from(unsafe { &*h }.is_sealed())
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_frame_register_native(
    h: *mut FrameHost,
    phase: usize,
    priority: i32,
    fn_ptr: usize,
    ctx: usize,
    name_ptr: *const u8,
    name_len: usize,
) -> u8 {
    if h.is_null() || fn_ptr == 0 {
        return 0;
    }
    let name_bytes = unsafe { slice_or_empty(name_ptr, name_len) };
    let name = core::str::from_utf8(name_bytes).unwrap_or("");
    let fp = core::ptr::with_exposed_provenance::<()>(fn_ptr);
    let f: NativeFrameFn = unsafe { core::mem::transmute::<*const (), NativeFrameFn>(fp) };
    u8::from(unsafe { &mut *h }.register_native(phase, priority, f, ctx, name))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_frame_register_managed(
    h: *mut FrameHost,
    phase: usize,
    priority: i32,
    slot: usize,
    name_ptr: *const u8,
    name_len: usize,
) -> u8 {
    if h.is_null() {
        return 0;
    }
    let name_bytes = unsafe { slice_or_empty(name_ptr, name_len) };
    let name = core::str::from_utf8(name_bytes).unwrap_or("");
    u8::from(unsafe { &mut *h }.register_managed(phase, priority, slot, name))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_frame_seal(h: *mut FrameHost) {
    if !h.is_null() {
        unsafe { &mut *h }.seal();
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_frame_run(h: *const FrameHost, phase: usize, managed_dispatch: usize) {
    if h.is_null() {
        return;
    }
    let dispatch = if managed_dispatch == 0 {
        None
    } else {
        let fp = core::ptr::with_exposed_provenance::<()>(managed_dispatch);
        Some(unsafe { core::mem::transmute::<*const (), ManagedFrameDispatchFn>(fp) })
    };
    unsafe { &*h }.run_phase(phase, dispatch);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_frame_ordered_count(h: *const FrameHost, phase: usize) -> usize {
    if h.is_null() {
        return 0;
    }
    unsafe { &*h }.ordered_entries(phase).len()
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_frame_ordered_name_at(
    h: *const FrameHost,
    phase: usize,
    idx: usize,
    buf: *mut u8,
    cap: usize,
) -> usize {
    if h.is_null() {
        return 0;
    }
    let names = unsafe { &*h }.ordered_names(phase);
    let Some(name) = names.get(idx) else {
        return 0;
    };
    unsafe { copy_bytes_out(name.as_bytes(), buf, cap) }
}

// ---- Lifecycle ----

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_host_init(log_cb: usize, log_ctx: usize) -> u8 {
    if log_cb == 0 {
        set_global_log(None, 0);
    } else {
        let fp = core::ptr::with_exposed_provenance::<()>(log_cb);
        let cb: FfiLogCb = unsafe { core::mem::transmute::<*const (), FfiLogCb>(fp) };
        set_global_log(Some(cb), log_ctx);
    }
    u8::from(builds::global().is_key_ok())
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_native_std_string(
    s: *const u8,
    is_windows: u8,
    out: *mut cx_host::platform::native::StdStringParts,
) -> u8 {
    if out.is_null() {
        return 0;
    }
    let parts = unsafe { cx_host::platform::native::std_string_parts(s, is_windows != 0) };
    unsafe { core::ptr::write_unaligned(out, parts) };
    u8::from(!parts.buf.is_null())
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_client_api_get_live_message() -> *mut core::ffi::c_void {
    cx_host::engine::client_api::live_message()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_client_api_set_live_message(ptr: *mut core::ffi::c_void) {
    cx_host::engine::client_api::set_live_message(ptr);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_client_api_get_live_exo_app() -> *mut core::ffi::c_void {
    cx_host::engine::client_api::live_exo_app()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_client_api_set_live_exo_app(ptr: *mut core::ffi::c_void) {
    cx_host::engine::client_api::set_live_exo_app(ptr);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_client_api_advertise_prop(
    msg: *mut core::ffi::c_void,
    name_ptr: *const u8,
    name_len: usize,
    value: i32,
) -> u8 {
    let name = unsafe { slice_or_empty(name_ptr, name_len) };
    u8::from(cx_host::engine::client_api::advertise_device_property(msg, name, value))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_game_gate_get_flags() -> u8 {
    u8::from(cx_host::runtime::game_gate::in_game())
        | (u8::from(cx_host::runtime::game_gate::in_module()) << 1)
        | (u8::from(cx_host::runtime::game_gate::at_main_menu()) << 2)
        | (u8::from(cx_host::runtime::game_gate::options_open()) << 3)
        | (u8::from(cx_host::runtime::game_gate::in_world()) << 4)
        | (u8::from(cx_host::runtime::game_gate::screen_fade()) << 5)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_game_gate_set_flag(which: u8, val: u8) {
    let b = val != 0;
    match which {
        0 => cx_host::runtime::game_gate::set_in_game(b),
        1 => cx_host::runtime::game_gate::set_in_module(b),
        2 => cx_host::runtime::game_gate::set_at_main_menu(b),
        3 => cx_host::runtime::game_gate::set_options_open(b),
        4 => cx_host::runtime::game_gate::set_in_world(b),
        5 => cx_host::runtime::game_gate::set_screen_fade(b),
        _ => {}
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_game_gate_get_in_game_gui() -> *mut core::ffi::c_void {
    cx_host::runtime::game_gate::in_game_gui()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_game_gate_set_in_game_gui(ptr: *mut core::ffi::c_void) {
    cx_host::runtime::game_gate::set_in_game_gui(ptr);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_cmd_create() -> *mut CmdRegistry {
    Box::into_raw(Box::new(cmd_registry_new()))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_cmd_destroy(h: *mut CmdRegistry) {
    if !h.is_null() {
        drop(unsafe { Box::from_raw(h) });
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_cmd_norm(
    raw_ptr: *const u8,
    raw_len: usize,
    out_buf: *mut u8,
    cap: usize,
) -> usize {
    let raw = unsafe { slice_or_empty(raw_ptr, raw_len) };
    if raw.len() == usize::MAX {
        return 0;
    }
    let norm = normalize_cmd_name(raw);
    unsafe { copy_bytes_out(&norm, out_buf, cap) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_cmd_register(
    h: *mut CmdRegistry,
    name_ptr: *const u8,
    name_len: usize,
    aliases_packed_ptr: *const u8,
    aliases_packed_len: usize,
    exempt: u8,
    out_slot: *mut usize,
    conflict_taken_buf: *mut u8,
    taken_cap: usize,
    out_taken_len: *mut usize,
    conflict_owner_buf: *mut u8,
    owner_cap: usize,
    out_owner_len: *mut usize,
) -> u8 {
    if h.is_null() || name_len == usize::MAX {
        return 0;
    }
    let name = unsafe { slice_or_empty(name_ptr, name_len) };
    let packed = unsafe { slice_or_empty(aliases_packed_ptr, aliases_packed_len) };
    let mut aliases: alloc::vec::Vec<&[u8]> = alloc::vec::Vec::new();
    let mut pos = 0usize;
    while pos + 4 <= packed.len() {
        let len = u32::from_le_bytes([packed[pos], packed[pos + 1], packed[pos + 2], packed[pos + 3]]) as usize;
        pos += 4;
        if pos + len > packed.len() || len == usize::MAX {
            break;
        }
        aliases.push(&packed[pos..pos + len]);
        pos += len;
    }
    match unsafe { &mut *h }.register(name, &aliases, exempt != 0) {
        Ok(slot) => {
            if !out_slot.is_null() {
                unsafe { *out_slot = slot };
            }
            1
        }
        Err(conflict) => {
            if !out_taken_len.is_null() {
                unsafe { *out_taken_len = conflict.taken.len() };
            }
            if !out_owner_len.is_null() {
                unsafe { *out_owner_len = conflict.owner.len() };
            }
            let _ = unsafe { copy_bytes_out(&conflict.taken, conflict_taken_buf, taken_cap) };
            let _ = unsafe { copy_bytes_out(&conflict.owner, conflict_owner_buf, owner_cap) };
            0
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_cmd_lookup(
    h: *const CmdRegistry,
    line_ptr: *const u8,
    line_len: usize,
    gate_open: u8,
    out_slot: *mut usize,
    out_full_buf: *mut u8,
    full_cap: usize,
    out_full_len: *mut usize,
    out_args_start: *mut usize,
    out_has_space: *mut u8,
) -> u8 {
    if h.is_null() {
        return 0;
    }
    let line = unsafe { slice_or_empty(line_ptr, line_len) };
    let Some(m) = unsafe { &*h }.lookup(line, gate_open != 0) else {
        return 0;
    };
    if !out_slot.is_null() {
        unsafe { *out_slot = m.slot };
    }
    if !out_args_start.is_null() {
        unsafe { *out_args_start = m.args_start };
    }
    if !out_has_space.is_null() {
        unsafe { *out_has_space = u8::from(m.has_space) };
    }
    if !out_full_len.is_null() {
        unsafe { *out_full_len = m.full.len() };
    }
    let _ = unsafe { copy_bytes_out(&m.full, out_full_buf, full_cap) };
    1
}

#[repr(C)]
pub struct BootHoldRaw {
    pub holding: core::sync::atomic::AtomicU8,
    pub first_run_pending: core::sync::atomic::AtomicU8,
    pub _pad: u16,
    pub held_arms: core::sync::atomic::AtomicI32,
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_boot_hold_arm(s: *mut BootHoldRaw) -> u8 {
    use core::sync::atomic::Ordering;
    if s.is_null() {
        return 1;
    }
    let st = unsafe { &*s };
    if st.holding.load(Ordering::Acquire) == 0 {
        return 1;
    }
    st.held_arms.fetch_add(1, Ordering::AcqRel);
    0
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_boot_hold_arm_first_run(s: *mut BootHoldRaw) {
    if !s.is_null() {
        unsafe { &*s }
            .first_run_pending
            .store(1, core::sync::atomic::Ordering::Release);
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_boot_hold_end(s: *mut BootHoldRaw) -> u8 {
    use core::sync::atomic::Ordering;
    if s.is_null() {
        return 0;
    }
    let st = unsafe { &*s };
    if st
        .holding
        .compare_exchange(1, 0, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return 0;
    }
    u8::from(st.first_run_pending.load(Ordering::Acquire) != 0)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_hex_colour_parse(
    ptr: *const u8,
    len: usize,
    out_rgba: *mut u32,
) -> u8 {
    let bytes = unsafe { slice_or_empty(ptr, len) };
    if !out_rgba.is_null() {
        unsafe { *out_rgba = 0 };
    }
    let Some(c) = parse_hex_colour(bytes) else {
        return 0;
    };
    if !out_rgba.is_null() {
        unsafe { *out_rgba = c };
    }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_hex_colour_channels(rgba: u32, out_rgba: *mut f32) {
    if out_rgba.is_null() {
        return;
    }
    let ch = rgba_channels(rgba);
    unsafe { core::ptr::copy_nonoverlapping(ch.as_ptr(), out_rgba, 4) };
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_text_list_format(
    packed_ptr: *const u8,
    packed_len: usize,
    out_buf: *mut u8,
    cap: usize,
) -> usize {
    let packed = unsafe { slice_or_empty(packed_ptr, packed_len) };
    let mut items: alloc::vec::Vec<&[u8]> = alloc::vec::Vec::new();
    let mut pos = 0usize;
    while pos + 4 <= packed.len() {
        let len = u32::from_le_bytes([packed[pos], packed[pos + 1], packed[pos + 2], packed[pos + 3]]) as usize;
        pos += 4;
        if pos + len > packed.len() {
            break;
        }
        items.push(&packed[pos..pos + len]);
        pos += len;
    }
    let formatted = text_list_format(&items);
    unsafe { copy_bytes_out(&formatted, out_buf, cap) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_text_list_parse(
    raw_ptr: *const u8,
    raw_len: usize,
    out_packed: *mut u8,
    cap: usize,
) -> usize {
    let raw = unsafe { slice_or_empty(raw_ptr, raw_len) };
    let parsed = text_list_parse(raw);
    let mut packed: alloc::vec::Vec<u8> = alloc::vec::Vec::new();
    for item in parsed {
        let len = (item.len() as u32).to_le_bytes();
        packed.extend_from_slice(&len);
        packed.extend_from_slice(&item);
    }
    unsafe { copy_bytes_out(&packed, out_packed, cap) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_settings_is_retired_key(ptr: *const u8, len: usize) -> u8 {
    let bytes = unsafe { slice_or_empty(ptr, len) };
    u8::from(is_retired_key(bytes))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_knob_parse_bool(ptr: *const u8, len: usize, out_val: *mut u8) -> u8 {
    let bytes = unsafe { slice_or_empty(ptr, len) };
    let Some(b) = parse_knob_bool(bytes) else {
        return 0;
    };
    if !out_val.is_null() {
        unsafe { *out_val = u8::from(b) };
    }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_knob_parse_swatch_hex8(
    ptr: *const u8,
    len: usize,
    out_rgba: *mut u32,
) -> u8 {
    let bytes = unsafe { slice_or_empty(ptr, len) };
    let Some(c) = parse_swatch_hex8(bytes) else {
        return 0;
    };
    if !out_rgba.is_null() {
        unsafe { *out_rgba = c };
    }
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_knob_clamp_i32(v: i32, lo: i32, hi: i32) -> i32 {
    if lo <= hi {
        clamp_i32(v, lo, hi)
    } else {
        v
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_knob_clamp_f32(v: f32, lo: f32, hi: f32) -> f32 {
    clamp_f32(v, lo, hi)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_host_selfcheck() -> u8 {
    u8::from(HostRuntime::selfcheck())
}

fn unpack_vec_strings(packed: &[u8]) -> alloc::vec::Vec<alloc::vec::Vec<u8>> {
    let mut items = alloc::vec::Vec::new();
    let mut pos = 0usize;
    while pos + 4 <= packed.len() {
        let len = u32::from_le_bytes([packed[pos], packed[pos + 1], packed[pos + 2], packed[pos + 3]]) as usize;
        pos += 4;
        if pos + len > packed.len() {
            break;
        }
        items.push(packed[pos..pos + len].to_vec());
        pos += len;
    }
    items
}

fn unpack_vec_pairs(packed: &[u8]) -> alloc::vec::Vec<(alloc::vec::Vec<u8>, alloc::vec::Vec<u8>)> {
    let mut items = alloc::vec::Vec::new();
    let mut pos = 0usize;
    while pos + 4 <= packed.len() {
        let kl = u32::from_le_bytes([packed[pos], packed[pos + 1], packed[pos + 2], packed[pos + 3]]) as usize;
        pos += 4;
        if pos + kl + 4 > packed.len() {
            break;
        }
        let k = packed[pos..pos + kl].to_vec();
        pos += kl;
        let vl = u32::from_le_bytes([packed[pos], packed[pos + 1], packed[pos + 2], packed[pos + 3]]) as usize;
        pos += 4;
        if pos + vl > packed.len() {
            break;
        }
        let v = packed[pos..pos + vl].to_vec();
        pos += vl;
        items.push((k, v));
    }
    items
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_knob_file_compose(
    header_ptr: *const u8,
    header_len: usize,
    declared_ptr: *const u8,
    declared_len: usize,
    off_default_ptr: *const u8,
    off_default_len: usize,
    bag_prefixes_ptr: *const u8,
    bag_prefixes_len: usize,
    bag_pairs_ptr: *const u8,
    bag_pairs_len: usize,
    settings_ptr: *const u8,
    settings_len: usize,
    out_buf: *mut u8,
    cap: usize,
    out_keys: *mut usize,
) -> usize {
    let header = unsafe { slice_or_empty(header_ptr, header_len) };
    let declared = unpack_vec_strings(unsafe { slice_or_empty(declared_ptr, declared_len) });
    let off_default = unpack_vec_pairs(unsafe { slice_or_empty(off_default_ptr, off_default_len) });
    let bag_prefixes = unpack_vec_strings(unsafe { slice_or_empty(bag_prefixes_ptr, bag_prefixes_len) });
    let bag_pairs = unpack_vec_pairs(unsafe { slice_or_empty(bag_pairs_ptr, bag_pairs_len) });
    let settings = unpack_vec_pairs(unsafe { slice_or_empty(settings_ptr, settings_len) });
    let (composed, count) = cx_core::framework::knob_file::compose(
        header,
        &declared,
        &off_default,
        &bag_prefixes,
        &bag_pairs,
        &settings,
    );
    if !out_keys.is_null() {
        unsafe { *out_keys = count };
    }
    unsafe { copy_bytes_out(&composed, out_buf, cap) }
}

/// The settings text for packed `(key, value)` pairs (`cx_core::framework::settings_share::compose`): its length,
/// the bytes in `out_buf` up to `cap`, and its line count in `out_count`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_settings_share_compose(
    off_default_ptr: *const u8,
    off_default_len: usize,
    bag_pairs_ptr: *const u8,
    bag_pairs_len: usize,
    out_buf: *mut u8,
    cap: usize,
    out_count: *mut usize,
) -> usize {
    let off_default = unpack_vec_pairs(unsafe { slice_or_empty(off_default_ptr, off_default_len) });
    let bag_pairs = unpack_vec_pairs(unsafe { slice_or_empty(bag_pairs_ptr, bag_pairs_len) });
    let (text, count) = cx_core::framework::settings_share::compose(&off_default, &bag_pairs);
    if !out_count.is_null() {
        unsafe { *out_count = count };
    }
    unsafe { copy_bytes_out(&text, out_buf, cap) }
}

/// Read a pasted settings text (`cx_core::framework::settings_share::take`): the settings to apply as `key=value`
/// lines in `out_buf` up to `cap`, their length, the `Verdict` and how many other keys the text named.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_settings_share_take(
    text_ptr: *const u8,
    text_len: usize,
    shared_ptr: *const u8,
    shared_len: usize,
    bag_prefixes_ptr: *const u8,
    bag_prefixes_len: usize,
    renames_ptr: *const u8,
    renames_len: usize,
    out_buf: *mut u8,
    cap: usize,
    out_verdict: *mut u8,
    out_unused: *mut usize,
) -> usize {
    let text = unsafe { slice_or_empty(text_ptr, text_len) };
    let shared = unpack_vec_strings(unsafe { slice_or_empty(shared_ptr, shared_len) });
    let bag_prefixes = unpack_vec_strings(unsafe { slice_or_empty(bag_prefixes_ptr, bag_prefixes_len) });
    let renames = unpack_vec_pairs(unsafe { slice_or_empty(renames_ptr, renames_len) });
    let taken = cx_core::framework::settings_share::take(text, &shared, &bag_prefixes, &renames);
    let mut lines = alloc::vec::Vec::new();
    for (k, v) in &taken.pairs {
        lines.extend_from_slice(k);
        lines.push(b'=');
        lines.extend_from_slice(v);
        lines.push(b'\n');
    }
    if !out_verdict.is_null() {
        unsafe { *out_verdict = taken.verdict as u8 };
    }
    if !out_unused.is_null() {
        unsafe { *out_unused = taken.unused };
    }
    unsafe { copy_bytes_out(&lines, out_buf, cap) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::ffi::c_void;
    use core::sync::atomic::{AtomicI32, Ordering};

    static FRAME_ACC: AtomicI32 = AtomicI32::new(0);

    unsafe extern "C" fn nat_tick(ctx: usize) {
        FRAME_ACC.fetch_add(ctx as i32 * 10, Ordering::Relaxed);
    }

    unsafe extern "C" fn mgr_tick(slot: usize) {
        FRAME_ACC.fetch_add(slot as i32 + 1, Ordering::Relaxed);
    }

    unsafe extern "C" fn fake_create() -> *mut c_void {
        0x42usize as *mut c_void
    }

    unsafe extern "C" fn fake_prepare(_fh: *mut c_void, target: *mut usize, _hook: usize) -> i32 {
        unsafe { *target = (*target).wrapping_add(1) };
        0
    }

    #[test]
    fn host_ffi_handles_are_null_safe_and_miri_clean() {
        unsafe {
            assert_eq!(cxrs_cfg_scan_pairs(core::ptr::null(), 5, core::ptr::null_mut(), 0), 0);
            let cfg = b"a=1\n  b  = two \nnosep\n";
            let mut spans = [CfgSpan::default(); 4];
            assert_eq!(cxrs_cfg_scan_pairs(cfg.as_ptr(), cfg.len(), spans.as_mut_ptr(), 4), 2);
            assert_eq!(&cfg[spans[0].key_start as usize..(spans[0].key_start + spans[0].key_len) as usize], b"a");
            assert_eq!(&cfg[spans[1].val_start as usize..(spans[1].val_start + spans[1].val_len) as usize], b"two");

            assert_eq!(cxrs_log_utf8_trunc_len("x😀".as_bytes().as_ptr(), 5, 4), 1);
            assert_eq!(cxrs_log_keep_tail_start(b"abc\ndef".as_ptr(), 7), 4);
            cxrs_panic_log_writer_starts();
            cxrs_panic_log_writer_ends(core::ptr::null(), 5);
            cxrs_panic_log_writer_ends(b"\xff".as_ptr(), 1);
            let (mut vol, mut idx) = (0u64, 0u64);
            assert_eq!(cxrs_fs_file_id_path(core::ptr::null(), 0, &mut vol, &mut idx), 0);
            assert_eq!(cxrs_fs_file_id_handle(-1, &mut vol, &mut idx), 0);
            assert_eq!(cxrs_image_is_anon_maps(b"0040-0050 r-xp 00 00:00 0".as_ptr(), 25), 1);

            let tsv = b"name\tt\nlinux\tk1\noffset\tC\tf\t0x10\t-\nrva\t_Zsym\t0x20\nlva\tnk_x\t0x40\n";
            let res = b"builds/t.tsv";
            let hb = cxrs_builds_parse_tsv(tsv.as_ptr(), tsv.len(), res.as_ptr(), res.len());
            assert!(!hb.is_null());
            let mut stamp = 0;
            let (mut offc, mut rvac, mut lvac, mut errc) = (0, 0, 0, 0);
            assert_eq!(cxrs_builds_meta(hb, &mut stamp, &mut offc, &mut rvac, &mut lvac, &mut errc), 1);
            assert_eq!((offc, rvac, lvac, errc), (1, 1, 1, 0));
            cxrs_builds_free(hb);

            let mut slots = [0isize; 2];
            let mut links = [
                ChainLink { priority: 10, _pad: 0, seq: 0, handler: 0xA0, slot_addr: (&raw mut slots[0]) as usize as u64 },
                ChainLink { priority: 90, _pad: 0, seq: 1, handler: 0xB0, slot_addr: (&raw mut slots[1]) as usize as u64 },
            ];
            assert_eq!(cxrs_hooks_order_and_wire(links.as_mut_ptr(), 2, 0xEE), 2);
            assert_eq!((links[0].handler, slots[1], slots[0]), (0xB0, 0xA0, 0xEE));

            let api = FunchookApi { create: Some(fake_create), prepare: Some(fake_prepare), ..Default::default() };
            let hh = cxrs_hooks_create(&api);
            let mut rc = 0;
            assert_eq!(cxrs_hooks_install_at(hh, 0x1000, 0x2000, &mut rc), 0x1001);
            let mut layer = 0;
            let sl = cxrs_hooks_chain_at(hh, 0x3000, 0x4000, 5, &mut layer);
            assert!(!sl.is_null() && layer == 1);
            assert_eq!(cxrs_hooks_commit(hh), 0);
            assert_eq!(*sl, 0x3001);
            cxrs_hooks_destroy(hh);

            FRAME_ACC.store(0, Ordering::Relaxed);
            let fh = cxrs_frame_create();
            assert_eq!(cxrs_frame_is_sealed(fh), 0);
            assert_eq!(cxrs_frame_register_native(fh, 1, 5, nat_tick as *const () as usize, 3, b"nat".as_ptr(), 3), 1);
            assert_eq!(cxrs_frame_register_managed(fh, 1, 1, 2, b"mgr".as_ptr(), 3), 1);
            cxrs_frame_seal(fh);
            assert_eq!(cxrs_frame_is_sealed(fh), 1);
            assert_eq!(cxrs_frame_ordered_count(fh, 1), 2);
            let mut nbuf = [0u8; 16];
            assert_eq!(cxrs_frame_ordered_name_at(fh, 1, 0, nbuf.as_mut_ptr(), 16), 3);
            assert_eq!(&nbuf[..3], b"mgr");
            cxrs_frame_run(fh, 1, mgr_tick as *const () as usize);
            assert_eq!(FRAME_ACC.load(Ordering::Relaxed), 33);
            cxrs_frame_destroy(fh);

            assert_eq!(cxrs_native_std_string(core::ptr::null(), 0, core::ptr::null_mut()), 0);
            let mut sbuf = [0u8; 32];
            let inline_ptr = sbuf.as_mut_ptr().add(0x10);
            core::ptr::write_unaligned(sbuf.as_mut_ptr().cast::<*mut u8>(), inline_ptr);
            core::ptr::write_unaligned(sbuf.as_mut_ptr().add(8).cast::<u64>(), 3);
            let mut parts = cx_host::platform::native::StdStringParts {
                buf: core::ptr::null(),
                len: 0,
                _pad: 0,
                heap: core::ptr::null_mut(),
            };
            assert_eq!(cxrs_native_std_string(sbuf.as_ptr(), 0, &mut parts), 1);
            assert_eq!(parts.len, 3);
            assert!(parts.heap.is_null());

            let mut msg_dummy = 1u8;
            let msg_ptr = (&raw mut msg_dummy).cast::<core::ffi::c_void>();
            cxrs_client_api_set_live_message(msg_ptr);
            assert_eq!(cxrs_client_api_get_live_message(), msg_ptr);
            cxrs_client_api_set_live_message(core::ptr::null_mut());
            cxrs_client_api_set_live_exo_app(msg_ptr);
            assert_eq!(cxrs_client_api_get_live_exo_app(), msg_ptr);
            cxrs_client_api_set_live_exo_app(core::ptr::null_mut());
            assert_eq!(
                cxrs_client_api_advertise_prop(core::ptr::null_mut(), b"CX".as_ptr(), 2, 1),
                0
            );

            cxrs_game_gate_set_flag(0, 1);
            cxrs_game_gate_set_flag(3, 1);
            cxrs_game_gate_set_flag(4, 1);
            cxrs_game_gate_set_flag(5, 1);
            assert_eq!(cxrs_game_gate_get_flags(), 0b111001);
            cxrs_game_gate_set_flag(0, 0);
            cxrs_game_gate_set_flag(3, 0);
            cxrs_game_gate_set_flag(4, 0);
            cxrs_game_gate_set_flag(5, 0);
            cxrs_game_gate_set_in_game_gui(msg_ptr);
            assert_eq!(cxrs_game_gate_get_in_game_gui(), msg_ptr);
            cxrs_game_gate_set_in_game_gui(core::ptr::null_mut());

            assert_eq!(cxrs_host_selfcheck(), 1);
        }
    }

    #[test]
    fn cmd_and_knob_ffi_roundtrip_and_null_safe() {
        unsafe {
            assert_eq!(cxrs_cmd_lookup(core::ptr::null(), b"/x".as_ptr(), 2, 1, core::ptr::null_mut(), core::ptr::null_mut(), 0, core::ptr::null_mut(), core::ptr::null_mut(), core::ptr::null_mut()), 0);
            let cr = cxrs_cmd_create();
            let mut slot = 0usize;
            let mut packed = alloc::vec::Vec::new();
            packed.extend_from_slice(&2u32.to_le_bytes());
            packed.extend_from_slice(b"pb");
            assert_eq!(
                cxrs_cmd_register(
                    cr, b"Probe".as_ptr(), 5, packed.as_ptr(), packed.len(), 0,
                    &mut slot, core::ptr::null_mut(), 0, core::ptr::null_mut(), core::ptr::null_mut(), 0, core::ptr::null_mut()
                ),
                1
            );
            let mut full = [0u8; 32];
            let (mut flen, mut astart, mut hsp) = (0, 0, 0);
            assert_eq!(cxrs_cmd_lookup(cr, b"/PB hi".as_ptr(), 6, 0, &mut slot, full.as_mut_ptr(), 32, &mut flen, &mut astart, &mut hsp), 0);
            assert_eq!(cxrs_cmd_lookup(cr, b"/PB hi".as_ptr(), 6, 1, &mut slot, full.as_mut_ptr(), 32, &mut flen, &mut astart, &mut hsp), 1);
            assert_eq!((slot, &full[astart..flen], hsp), (0, b"hi".as_slice(), 1));
            cxrs_cmd_destroy(cr);

            let mut bh = BootHoldRaw {
                holding: core::sync::atomic::AtomicU8::new(1),
                first_run_pending: core::sync::atomic::AtomicU8::new(0),
                _pad: 0,
                held_arms: core::sync::atomic::AtomicI32::new(0),
            };
            assert_eq!(cxrs_boot_hold_arm(&mut bh), 0);
            cxrs_boot_hold_arm_first_run(&mut bh);
            assert_eq!(cxrs_boot_hold_end(&mut bh), 1);
            assert_eq!(cxrs_boot_hold_end(&mut bh), 0);
            assert_eq!(cxrs_boot_hold_arm(&mut bh), 1);

            let mut rgba = 0u32;
            assert_eq!(cxrs_hex_colour_parse(b"#112233".as_ptr(), 7, &mut rgba), 1);
            assert_eq!(rgba, 0x112233FF);
            assert_eq!(cxrs_settings_is_retired_key(b"Walls.Radius".as_ptr(), 12), 1);
            assert_eq!(cxrs_settings_is_retired_key(b"Water.Rect".as_ptr(), 10), 1);
            assert_eq!(cxrs_knob_clamp_i32(5, 0, 3), 3);
            assert_eq!(cxrs_knob_clamp_f32(-1.0, 0.0, 2.0), 0.0);

            let mut out_keys = 99usize;
            let mut empty_buf = [0u8; 32];
            let need0 = cxrs_knob_file_compose(
                core::ptr::null(),
                0,
                core::ptr::null(),
                0,
                core::ptr::null(),
                0,
                core::ptr::null(),
                0,
                core::ptr::null(),
                0,
                core::ptr::null(),
                0,
                empty_buf.as_mut_ptr(),
                empty_buf.len(),
                &mut out_keys,
            );
            assert_eq!((need0, out_keys, empty_buf[0]), (1, 0, b'\n'));

            let pack_s = |items: &[&[u8]]| {
                let mut v = alloc::vec::Vec::new();
                for &it in items {
                    v.extend_from_slice(&(it.len() as u32).to_le_bytes());
                    v.extend_from_slice(it);
                }
                v
            };
            let pack_p = |pairs: &[(&[u8], &[u8])]| {
                let mut v = alloc::vec::Vec::new();
                for &(k, val) in pairs {
                    v.extend_from_slice(&(k.len() as u32).to_le_bytes());
                    v.extend_from_slice(k);
                    v.extend_from_slice(&(val.len() as u32).to_le_bytes());
                    v.extend_from_slice(val);
                }
                v
            };
            let hdr = b"# hdr";
            let decl = pack_s(&[b"Alpha.Beta"]);
            let off = pack_p(&[(b"Alpha.Beta", b"1")]);
            let bpref = pack_s(&[b"Chat.w"]);
            let bpairs = pack_p(&[(b"Chat.w0.x", b"9")]);
            let sets = pack_p(&[(b"alpha.beta", b"old"), (b"chat.w1.y", b"drop"), (b"Misc.Z", b"ok")]);
            let mut small = [0u8; 4];
            let need = cxrs_knob_file_compose(
                hdr.as_ptr(), hdr.len(),
                decl.as_ptr(), decl.len(),
                off.as_ptr(), off.len(),
                bpref.as_ptr(), bpref.len(),
                bpairs.as_ptr(), bpairs.len(),
                sets.as_ptr(), sets.len(),
                small.as_mut_ptr(), small.len(),
                &mut out_keys,
            );
            assert_eq!(out_keys, 3);
            let mut full_out = alloc::vec![0u8; need];
            let wrote = cxrs_knob_file_compose(
                hdr.as_ptr(), hdr.len(),
                decl.as_ptr(), decl.len(),
                off.as_ptr(), off.len(),
                bpref.as_ptr(), bpref.len(),
                bpairs.as_ptr(), bpairs.len(),
                sets.as_ptr(), sets.len(),
                full_out.as_mut_ptr(), full_out.len(),
                &mut out_keys,
            );
            assert_eq!(wrote, need);
            assert_eq!(full_out, b"# hdr\nAlpha.Beta=1\nChat.w0.x=9\nMisc.Z=ok\n");

            let mut count = 0usize;
            let need = cxrs_settings_share_compose(
                off.as_ptr(), off.len(), bpairs.as_ptr(), bpairs.len(),
                core::ptr::null_mut(), 0, &mut count,
            );
            assert_eq!(count, 2);
            let mut shared_text = alloc::vec![0u8; need];
            cxrs_settings_share_compose(
                off.as_ptr(), off.len(), bpairs.as_ptr(), bpairs.len(),
                shared_text.as_mut_ptr(), need, core::ptr::null_mut(),
            );
            let mut lines = [0u8; 64];
            let (mut verdict, mut unused) = (99u8, 99usize);
            let n = cxrs_settings_share_take(
                shared_text.as_ptr(), shared_text.len(),
                decl.as_ptr(), decl.len(),
                core::ptr::null(), 0,
                core::ptr::null(), 0,
                lines.as_mut_ptr(), lines.len(),
                &mut verdict, &mut unused,
            );
            assert_eq!((&lines[..n], verdict, unused), (&b"Alpha.Beta=1\n"[..], 0, 1));
            let n = cxrs_settings_share_take(
                core::ptr::null(), 0, core::ptr::null(), 0, core::ptr::null(), 0, core::ptr::null(), 0,
                core::ptr::null_mut(), 0, &mut verdict, core::ptr::null_mut(),
            );
            assert_eq!((n, verdict), (0, 1));
        }
    }
}
