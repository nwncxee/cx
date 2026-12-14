//! C ABI exports for the multi-source CX Mod & Asset Manager and Dev Hot-Reload watchdog
//! (`rust/cx_host/src/services/workshop.rs`).

use cx_host::runtime::frame::FrameHost;
use cx_host::runtime::hooks::HookManager;
use cx_host::services::workshop::service::{
    ReloadCallbackFn, WorkshopRustService, activate_mod_at, activate_mod_uid_at_slot,
    add_separator, auto_sort_tier, clear_all_file_pins_host, clear_file_pin_host,
    configure_ext, create_manifest_uid, encode_snapshot, find_tileset_culprits_text,
    force_dev_reload,
    ingest_steam_details_json, link_add, link_remove, missing_meta_ids, move_mod, move_mod_to,
    move_mod_uid_delta, poll_dev_watch, profile_create, profile_delete, profile_export_code,
    profile_import_code, profile_select, remove_separator, report_text, request_reload,
    reset_order, reset_order_tier, set_all_enabled, set_all_enabled_tier,
    set_cfg_dir_and_reload_cb, set_dev_master_off, set_file_pin_host, set_mod_enabled,
    set_mod_enabled_uid, set_mod_title, set_mod_title_uid, set_separator_collapsed,
    set_separator_color, status_line, take_hot_reload_batch_encoded,
};

use crate::host::services::{init_rust_service, slice_or_empty};

#[inline]
unsafe fn write_out_slice(src: &[u8], out_buf: *mut u8, cap: usize) -> usize {
    if !out_buf.is_null() && cap > 0 && !src.is_empty() {
        let n = src.len().min(cap);
        unsafe { core::ptr::copy_nonoverlapping(src.as_ptr(), out_buf, n) };
    }
    src.len()
}

#[inline]
unsafe fn read_utf8<'a>(ptr: *const u8, len: usize) -> &'a str {
    let b = unsafe { slice_or_empty(ptr, len) };
    core::str::from_utf8(b).unwrap_or("")
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_workshop_init(
    hooks: *mut HookManager,
    frames: *mut FrameHost,
    cfg_dir_ptr: *const u8,
    cfg_dir_len: usize,
    reload_cb: usize,
) -> u8 {
    if hooks.is_null() || frames.is_null() {
        return 0;
    }
    let cfg_dir = unsafe { read_utf8(cfg_dir_ptr, cfg_dir_len) };
    let cb = if reload_cb == 0 {
        None
    } else {
        let fp = core::ptr::with_exposed_provenance::<()>(reload_cb);
        Some(unsafe { core::mem::transmute::<*const (), ReloadCallbackFn>(fp) })
    };
    set_cfg_dir_and_reload_cb(cfg_dir, cb);
    let mut svc = WorkshopRustService;
    unsafe { init_rust_service(&mut svc, hooks, frames) }
}

unsafe fn write_utf8_cstr(text: &str, out_buf: *mut u8, cap: usize) -> usize {
    if out_buf.is_null() || cap == 0 {
        return 0;
    }
    let max_copy = cap - 1;
    let mut take = text.len().min(max_copy);
    while take > 0 && !text.is_char_boundary(take) {
        take -= 1;
    }
    if take > 0 {
        unsafe { core::ptr::copy_nonoverlapping(text.as_ptr(), out_buf, take) };
    }
    unsafe { *out_buf.add(take) = 0 };
    take
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_workshop_configure_ext(
    enabled_boot: u8,
    override_priority_mode: u8,
    dev_priority_mode: u8,
    recursive: u8,
    hot_reload_enabled: u8,
    custom_path_ptr: *const u8,
    custom_path_len: usize,
) {
    let custom_path = unsafe { read_utf8(custom_path_ptr, custom_path_len) };
    configure_ext(
        enabled_boot != 0,
        override_priority_mode,
        dev_priority_mode,
        recursive != 0,
        hot_reload_enabled != 0,
        custom_path,
    );
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_workshop_request_reload() -> u8 {
    request_reload()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_workshop_force_dev_reload() -> u8 {
    force_dev_reload()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_workshop_set_mod_enabled(mod_id: u64, enabled: u8) -> u8 {
    u8::from(set_mod_enabled(mod_id, enabled != 0))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_workshop_move_mod(mod_id: u64, delta: i32) -> u8 {
    u8::from(move_mod(mod_id, delta))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_workshop_move_mod_to(mod_id: u64, new_index: usize) -> u8 {
    u8::from(move_mod_to(mod_id, new_index))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_workshop_set_mod_title(
    mod_id: u64,
    title_ptr: *const u8,
    title_len: usize,
) -> u8 {
    let title = unsafe { read_utf8(title_ptr, title_len) };
    u8::from(set_mod_title(mod_id, title))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_workshop_activate_mod_at(mod_id: u64, target_active_idx: usize) -> u8 {
    u8::from(activate_mod_at(mod_id, target_active_idx))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_workshop_set_all_enabled(enabled: u8) -> u8 {
    u8::from(set_all_enabled(enabled != 0))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_workshop_set_mod_enabled_uid(
    tier: u8,
    uid_ptr: *const u8,
    uid_len: usize,
    enabled: u8,
) -> u8 {
    let uid = unsafe { read_utf8(uid_ptr, uid_len) };
    u8::from(set_mod_enabled_uid(tier, uid, enabled != 0))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_workshop_activate_mod_uid_at(
    tier: u8,
    uid_ptr: *const u8,
    uid_len: usize,
    target_active_idx: usize,
) -> u8 {
    let uid = unsafe { read_utf8(uid_ptr, uid_len) };
    u8::from(activate_mod_uid_at_slot(tier, uid, target_active_idx))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_workshop_move_mod_uid(
    tier: u8,
    uid_ptr: *const u8,
    uid_len: usize,
    delta: i32,
) -> u8 {
    let uid = unsafe { read_utf8(uid_ptr, uid_len) };
    u8::from(move_mod_uid_delta(tier, uid, delta))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_workshop_set_mod_title_uid(
    uid_ptr: *const u8,
    uid_len: usize,
    title_ptr: *const u8,
    title_len: usize,
) -> u8 {
    let uid = unsafe { read_utf8(uid_ptr, uid_len) };
    let title = unsafe { read_utf8(title_ptr, title_len) };
    u8::from(set_mod_title_uid(uid, title))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_workshop_set_tier_all_enabled(tier: u8, enabled: u8) -> u8 {
    u8::from(set_all_enabled_tier(tier, enabled != 0))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_workshop_reset_tier_order(tier: u8) -> u8 {
    u8::from(reset_order_tier(tier))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_workshop_auto_sort_tier(
    tier: u8,
    out_note: *mut u8,
    cap: usize,
) -> usize {
    let (changed, note) = auto_sort_tier(tier);
    if note.is_empty() {
        if !out_note.is_null() && cap > 0 {
            unsafe { *out_note = 0 };
        }
    } else {
        unsafe { write_utf8_cstr(&note, out_note, cap) };
    }
    usize::from(changed)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_workshop_set_dev_master_off(off: u8) -> u8 {
    u8::from(set_dev_master_off(off != 0))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_workshop_create_manifest_uid(uid_ptr: *const u8, uid_len: usize) -> u8 {
    let uid = unsafe { read_utf8(uid_ptr, uid_len) };
    u8::from(create_manifest_uid(uid))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_workshop_select_profile(name_ptr: *const u8, name_len: usize) -> u8 {
    let name = unsafe { read_utf8(name_ptr, name_len) };
    u8::from(profile_select(name))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_workshop_create_profile(
    name_ptr: *const u8,
    name_len: usize,
    clone_active: u8,
) -> u8 {
    let name = unsafe { read_utf8(name_ptr, name_len) };
    u8::from(profile_create(name, clone_active != 0))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_workshop_delete_profile(name_ptr: *const u8, name_len: usize) -> u8 {
    let name = unsafe { read_utf8(name_ptr, name_len) };
    u8::from(profile_delete(name))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_workshop_export_profile(out_buf: *mut u8, cap: usize) -> usize {
    let code = profile_export_code();
    unsafe { write_out_slice(code.as_bytes(), out_buf, cap) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_workshop_import_profile(
    code_ptr: *const u8,
    code_len: usize,
    out_msg: *mut u8,
    cap: usize,
) -> usize {
    let raw = unsafe { read_utf8(code_ptr, code_len) };
    match profile_import_code(raw) {
        Ok(name) => unsafe { write_utf8_cstr(&name, out_msg, cap) }.max(1),
        Err(err) => {
            unsafe { write_utf8_cstr(&err, out_msg, cap) };
            0
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_workshop_add_link(
    tier: u8,
    path_ptr: *const u8,
    path_len: usize,
) -> u8 {
    let path = unsafe { read_utf8(path_ptr, path_len) };
    u8::from(link_add(tier, path))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_workshop_remove_link(uid_ptr: *const u8, uid_len: usize) -> u8 {
    let uid = unsafe { read_utf8(uid_ptr, uid_len) };
    u8::from(link_remove(uid))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_workshop_poll_dev_watch() -> u8 {
    poll_dev_watch()
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_workshop_take_hot_reload(out_buf: *mut u8, cap: usize) -> usize {
    if out_buf.is_null() || cap < 2 {
        return 0;
    }
    let encoded = take_hot_reload_batch_encoded(cap);
    if encoded.is_empty() {
        return 0;
    }
    unsafe { write_out_slice(&encoded, out_buf, cap) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_workshop_missing_meta_ids(
    include_cached: u8,
    out_ids: *mut u64,
    max_ids: usize,
) -> usize {
    let ids = missing_meta_ids(include_cached != 0);
    if !out_ids.is_null() && max_ids > 0 && !ids.is_empty() {
        let n = ids.len().min(max_ids);
        unsafe { core::ptr::copy_nonoverlapping(ids.as_ptr(), out_ids, n) };
    }
    ids.len()
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_workshop_ingest_steam_json(
    json_ptr: *const u8,
    json_len: usize,
) -> usize {
    let bytes = unsafe { slice_or_empty(json_ptr, json_len) };
    if bytes.is_empty() {
        return 0;
    }
    ingest_steam_details_json(bytes)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_workshop_reset_order() -> u8 {
    u8::from(reset_order())
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_workshop_status_line(out_buf: *mut u8, cap: usize) -> usize {
    let s = status_line();
    unsafe { write_out_slice(s.as_bytes(), out_buf, cap) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_workshop_report_text(out_buf: *mut u8, cap: usize) -> usize {
    let s = report_text();
    unsafe { write_out_slice(s.as_bytes(), out_buf, cap) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_workshop_find_tileset_culprits(
    tileset_ptr: *const u8,
    tileset_len: usize,
    out_buf: *mut u8,
    cap: usize,
) -> usize {
    let tileset = unsafe { read_utf8(tileset_ptr, tileset_len) };
    let s = find_tileset_culprits_text(&tileset);
    unsafe { write_out_slice(s.as_bytes(), out_buf, cap) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_workshop_add_separator(
    tier: u8,
    title_ptr: *const u8,
    title_len: usize,
    color: u8,
    insert_at: i32,
    out_uid: *mut u8,
    cap: usize,
) -> usize {
    let title = unsafe { read_utf8(title_ptr, title_len) };
    let uid = add_separator(tier, title, color, insert_at);
    unsafe { write_utf8_cstr(&uid, out_uid, cap) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_workshop_remove_separator(
    tier: u8,
    uid_ptr: *const u8,
    uid_len: usize,
) -> u8 {
    let uid = unsafe { read_utf8(uid_ptr, uid_len) };
    u8::from(remove_separator(tier, uid))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_workshop_set_separator_collapsed(
    uid_ptr: *const u8,
    uid_len: usize,
    collapsed: u8,
) -> u8 {
    let uid = unsafe { read_utf8(uid_ptr, uid_len) };
    u8::from(set_separator_collapsed(uid, collapsed != 0))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_workshop_set_separator_color(
    uid_ptr: *const u8,
    uid_len: usize,
    color: u8,
) -> u8 {
    let uid = unsafe { read_utf8(uid_ptr, uid_len) };
    u8::from(set_separator_color(uid, color))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_workshop_set_file_pin(
    tier: u8,
    bucket_ptr: *const u8,
    bucket_len: usize,
    file_ptr: *const u8,
    file_len: usize,
    target_ptr: *const u8,
    target_len: usize,
) -> u8 {
    let bucket = unsafe { read_utf8(bucket_ptr, bucket_len) };
    let filename = unsafe { read_utf8(file_ptr, file_len) };
    let target = unsafe { read_utf8(target_ptr, target_len) };
    u8::from(set_file_pin_host(tier, bucket, filename, target))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_workshop_clear_file_pin(
    tier: u8,
    bucket_ptr: *const u8,
    bucket_len: usize,
    file_ptr: *const u8,
    file_len: usize,
) -> u8 {
    let bucket = unsafe { read_utf8(bucket_ptr, bucket_len) };
    let filename = unsafe { read_utf8(file_ptr, file_len) };
    u8::from(clear_file_pin_host(tier, bucket, filename))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_workshop_clear_all_file_pins() -> u8 {
    u8::from(clear_all_file_pins_host())
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_workshop_snapshot(out_buf: *mut u8, cap: usize) -> usize {
    let bytes = encode_snapshot();
    unsafe { write_out_slice(&bytes, out_buf, cap) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn workshop_ffi_exports_are_null_safe_and_roundtrip_v4() {
        unsafe {
            cxrs_workshop_configure_ext(1, 0, 1, 1, 0, core::ptr::null(), 0);
            assert_eq!(
                cxrs_workshop_init(
                    core::ptr::null_mut(),
                    core::ptr::null_mut(),
                    core::ptr::null(),
                    0,
                    0
                ),
                0
            );
            let mut buf = [0u8; 4096];
            let slen = cxrs_workshop_status_line(buf.as_mut_ptr(), buf.len());
            assert!(slen > 0 && slen <= buf.len());
            let rlen = cxrs_workshop_report_text(buf.as_mut_ptr(), buf.len());
            assert!(rlen > 0 && rlen <= buf.len());
            let need = cxrs_workshop_snapshot(core::ptr::null_mut(), 0);
            assert!(need >= 40);
            let got = cxrs_workshop_snapshot(buf.as_mut_ptr(), buf.len());
            assert_eq!(got, need);
            assert_eq!(&buf[0..4], b"CXWS");
            assert_eq!(u16::from_le_bytes([buf[4], buf[5]]), 4);

            assert_eq!(cxrs_workshop_activate_mod_at(999999, 0), 0);
            assert_eq!(cxrs_workshop_set_all_enabled(1), 0);
            assert_eq!(cxrs_workshop_missing_meta_ids(0, core::ptr::null_mut(), 0), 0);
            assert_eq!(cxrs_workshop_ingest_steam_json(core::ptr::null(), 0), 0);
            assert_eq!(cxrs_workshop_take_hot_reload(core::ptr::null_mut(), 0), 0);
            assert_eq!(
                cxrs_workshop_set_file_pin(0, core::ptr::null(), 0, core::ptr::null(), 0, core::ptr::null(), 0),
                0
            );
            assert_eq!(
                cxrs_workshop_clear_file_pin(0, core::ptr::null(), 0, core::ptr::null(), 0),
                0
            );
            let bkt = b"override";
            let fname = b"ffi_pin_test.tga";
            let tgt = b"ws:777";
            assert_eq!(
                cxrs_workshop_set_file_pin(0, bkt.as_ptr(), bkt.len(), fname.as_ptr(), fname.len(), tgt.as_ptr(), tgt.len()),
                1
            );
            assert_eq!(cxrs_workshop_clear_all_file_pins(), 1);
            assert_eq!(cxrs_workshop_clear_all_file_pins(), 0);

            let mut sep_buf = [0u8; 256];
            let title = b"FFI Test Section";
            let sl = cxrs_workshop_add_separator(0, title.as_ptr(), title.len(), 2, 0, sep_buf.as_mut_ptr(), sep_buf.len());
            assert!(sl > 0 && sl < sep_buf.len());
            assert_eq!(sep_buf[sl], 0);
            let mut tiny_sep = [0xFFu8; 8];
            let sl_tiny = cxrs_workshop_add_separator(0, title.as_ptr(), title.len(), 2, 0, tiny_sep.as_mut_ptr(), tiny_sep.len());
            assert_eq!(sl_tiny, 7);
            assert_eq!(tiny_sep[7], 0);
            let sep_uid = &sep_buf[..sl];
            assert_eq!(cxrs_workshop_set_separator_collapsed(sep_uid.as_ptr(), sep_uid.len(), 1), 1);
            assert_eq!(cxrs_workshop_set_separator_color(sep_uid.as_ptr(), sep_uid.len(), 4), 1);
            assert_eq!(cxrs_workshop_remove_separator(0, sep_uid.as_ptr(), sep_uid.len()), 1);

            let clen = cxrs_workshop_export_profile(buf.as_mut_ptr(), buf.len());
            assert!(clen > 0 && &buf[..8] == b"CXMODS1;");
            let bad = b"INVALID";
            assert_eq!(
                cxrs_workshop_import_profile(bad.as_ptr(), bad.len(), core::ptr::null_mut(), 0),
                0
            );
        }
    }
}
