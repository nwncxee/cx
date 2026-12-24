//! C ABI exports for the Chat Log Browser (`cx_host::services::hud::chatlog`).

use alloc::borrow::Cow;

use cx_host::services::hud::chatlog::{
    self, ChatLogConfig, ChatLogCopyResult, ChatLogSessionInfo, ChatLogStamp, ChatLogViewRow,
};

#[inline]
unsafe fn bytes_or_empty<'a>(ptr: *const u8, len: usize) -> &'a [u8] {
    if ptr.is_null() || len == 0 {
        &[]
    } else {
        unsafe { core::slice::from_raw_parts(ptr, len) }
    }
}

#[inline]
unsafe fn utf8_lossy<'a>(ptr: *const u8, len: usize) -> Cow<'a, str> {
    alloc::string::String::from_utf8_lossy(unsafe { bytes_or_empty(ptr, len) })
}

#[inline]
unsafe fn stamp_or_default(ptr: *const ChatLogStamp) -> ChatLogStamp {
    if ptr.is_null() {
        ChatLogStamp::default()
    } else {
        unsafe { ptr.read_unaligned() }
    }
}

#[inline]
unsafe fn copy_bytes(src: &[u8], dst: *mut u8, cap: usize) -> usize {
    if !dst.is_null() && cap > 0 && !src.is_empty() {
        let n = src.len().min(cap);
        unsafe { core::ptr::copy_nonoverlapping(src.as_ptr(), dst, n) };
    }
    src.len()
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_chatlog_configure(
    logs_dir: *const u8,
    logs_dir_len: usize,
    custom_dir: *const u8,
    custom_dir_len: usize,
    cfg: *const ChatLogConfig,
) {
    if cfg.is_null() {
        return;
    }
    let dir = unsafe { utf8_lossy(logs_dir, logs_dir_len) };
    let custom = unsafe { utf8_lossy(custom_dir, custom_dir_len) };
    let cfg_val = unsafe { cfg.read_unaligned() };
    chatlog::configure(&dir, &custom, cfg_val);
}

/// The player's own logs folder: 0 not set, 1 in use, 2 not an absolute path, 3 cannot be written to.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_chatlog_custom_dir_state() -> u8 {
    chatlog::custom_dir_state()
}

/// The UTF-8 length of the logs folder in use, written to `out` up to `cap` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_chatlog_current_logs_dir(out: *mut u8, cap: usize) -> usize {
    // SAFETY: the caller passes `out` writable for `cap` bytes, or null.
    unsafe { copy_bytes(chatlog::current_logs_dir().as_bytes(), out, cap) }
}

/// Copy the game's logs folder into the player's own. 0 when there is no usable folder to copy to.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_chatlog_copy_existing(out: *mut ChatLogCopyResult) -> u8 {
    let Some(done) = chatlog::copy_existing_logs() else {
        return 0;
    };
    if !out.is_null() {
        // SAFETY: the caller passes `out` writable for one record.
        unsafe { out.write_unaligned(done) };
    }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_chatlog_session_begin(
    server: *const u8,
    server_len: usize,
    ch: *const u8,
    ch_len: usize,
    stamp: *const ChatLogStamp,
) {
    let srv = unsafe { utf8_lossy(server, server_len) };
    let chr = unsafe { utf8_lossy(ch, ch_len) };
    let st = unsafe { stamp_or_default(stamp) };
    chatlog::session_begin(&srv, &chr, st);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_chatlog_session_identity(
    server: *const u8,
    server_len: usize,
    ch: *const u8,
    ch_len: usize,
) {
    let srv = unsafe { utf8_lossy(server, server_len) };
    let chr = unsafe { utf8_lossy(ch, ch_len) };
    chatlog::session_identity(&srv, &chr);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_chatlog_session_end(stamp: *const ChatLogStamp) {
    let st = unsafe { stamp_or_default(stamp) };
    chatlog::session_end(st);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_chatlog_push_line(
    channel: u32,
    raw_utf8: *const u8,
    raw_len: usize,
    speaker: *const u8,
    speaker_len: usize,
    tell_recip: *const u8,
    tell_recip_len: usize,
    is_self: u8,
    portrait: *const u8,
    portrait_len: usize,
    stamp: *const ChatLogStamp,
) {
    let raw = unsafe { utf8_lossy(raw_utf8, raw_len) };
    let spk = unsafe { utf8_lossy(speaker, speaker_len) };
    let recip = unsafe { utf8_lossy(tell_recip, tell_recip_len) };
    let po = unsafe { utf8_lossy(portrait, portrait_len) };
    let st = unsafe { stamp_or_default(stamp) };
    chatlog::push_line(channel, &raw, &spk, &recip, is_self != 0, &po, st);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_chatlog_push_area(
    area_utf8: *const u8,
    area_len: usize,
    stamp: *const ChatLogStamp,
) {
    let area = unsafe { utf8_lossy(area_utf8, area_len) };
    let st = unsafe { stamp_or_default(stamp) };
    chatlog::push_area(&area, st);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_chatlog_flush_tick(force_all: u8) -> u32 {
    chatlog::flush_tick(force_all != 0)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_chatlog_scan_sessions() -> u64 {
    chatlog::scan_sessions()
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_chatlog_sessions_snapshot(
    out_infos: *mut ChatLogSessionInfo,
    cap: usize,
    out_str: *mut u8,
    str_cap: usize,
    out_str_need: *mut usize,
) -> usize {
    let safe_cap = if out_infos.is_null() { 0 } else { cap };
    let safe_str_cap = if out_str.is_null() { 0 } else { str_cap };
    let (total, infos, str_buf, str_need) = chatlog::sessions_snapshot(safe_cap, safe_str_cap);
    if !out_infos.is_null() && !infos.is_empty() {
        unsafe { core::ptr::copy_nonoverlapping(infos.as_ptr(), out_infos, infos.len()) };
    }
    if !out_str.is_null() && !str_buf.is_empty() {
        let n = str_buf.len().min(str_cap);
        unsafe { core::ptr::copy_nonoverlapping(str_buf.as_ptr(), out_str, n) };
    }
    if !out_str_need.is_null() {
        unsafe { out_str_need.write_unaligned(str_need) };
    }
    total
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_chatlog_open_session(session_id: u64) -> u64 {
    chatlog::open_session(session_id)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_chatlog_speakers_snapshot(
    out_offs: *mut u32,
    out_lens: *mut u32,
    cap: usize,
    out_str: *mut u8,
    str_cap: usize,
    out_str_need: *mut usize,
) -> usize {
    let safe_cap = if out_offs.is_null() || out_lens.is_null() {
        0
    } else {
        cap
    };
    let safe_str_cap = if out_str.is_null() { 0 } else { str_cap };
    let (total, offs, lens, str_buf, str_need) =
        chatlog::speakers_snapshot(safe_cap, safe_str_cap);
    if !out_offs.is_null() && !out_lens.is_null() && !offs.is_empty() {
        unsafe { core::ptr::copy_nonoverlapping(offs.as_ptr(), out_offs, offs.len()) };
        unsafe { core::ptr::copy_nonoverlapping(lens.as_ptr(), out_lens, lens.len()) };
    }
    if !out_str.is_null() && !str_buf.is_empty() {
        let n = str_buf.len().min(str_cap);
        unsafe { core::ptr::copy_nonoverlapping(str_buf.as_ptr(), out_str, n) };
    }
    if !out_str_need.is_null() {
        unsafe { out_str_need.write_unaligned(str_need) };
    }
    total
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_chatlog_set_query(
    query: *const u8,
    query_len: usize,
    channel_mask: u32,
    include_area: u8,
    speaker: *const u8,
    speaker_len: usize,
    case_sensitive: u8,
    is_regex: u8,
    filter_mode: u8,
    context_lines: u8,
    all_sessions: u8,
    err_buf: *mut u8,
    err_cap: usize,
    out_err_len: *mut usize,
) -> u64 {
    let q = unsafe { utf8_lossy(query, query_len) };
    let spk = unsafe { utf8_lossy(speaker, speaker_len) };
    let (qgen, err) = chatlog::set_query(
        &q,
        channel_mask,
        include_area != 0,
        &spk,
        case_sensitive != 0,
        is_regex != 0,
        filter_mode != 0,
        context_lines,
        all_sessions != 0,
    );
    let err_len = match err {
        Some(ref msg) => unsafe { copy_bytes(msg.as_bytes(), err_buf, err_cap) },
        None => 0,
    };
    if !out_err_len.is_null() {
        unsafe { out_err_len.write_unaligned(err_len) };
    }
    qgen
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_chatlog_run_search_step() -> u64 {
    chatlog::run_search_step()
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_chatlog_view_meta(
    out_row_count: *mut u32,
    out_match_count: *mut u32,
    out_live_gen: *mut u64,
    out_search_gen: *mut u64,
    out_search_busy: *mut u8,
) {
    let (rc, mc, lg, sg, busy) = chatlog::view_meta();
    if !out_row_count.is_null() {
        unsafe { out_row_count.write_unaligned(rc) };
    }
    if !out_match_count.is_null() {
        unsafe { out_match_count.write_unaligned(mc) };
    }
    if !out_live_gen.is_null() {
        unsafe { out_live_gen.write_unaligned(lg) };
    }
    if !out_search_gen.is_null() {
        unsafe { out_search_gen.write_unaligned(sg) };
    }
    if !out_search_busy.is_null() {
        unsafe { out_search_busy.write_unaligned(busy) };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_chatlog_view_rows(
    start: u32,
    count: u32,
    out_rows: *mut ChatLogViewRow,
    out_str: *mut u8,
    str_cap: usize,
    out_str_need: *mut usize,
) -> u32 {
    let safe_str_cap = if out_str.is_null() { 0 } else { str_cap };
    let (rows, str_buf, str_need) = chatlog::view_rows(start, count, safe_str_cap);
    if !out_rows.is_null() && !rows.is_empty() {
        unsafe { core::ptr::copy_nonoverlapping(rows.as_ptr(), out_rows, rows.len()) };
    }
    if !out_str.is_null() && !str_buf.is_empty() {
        let n = str_buf.len().min(str_cap);
        unsafe { core::ptr::copy_nonoverlapping(str_buf.as_ptr(), out_str, n) };
    }
    if !out_str_need.is_null() {
        unsafe { out_str_need.write_unaligned(str_need) };
    }
    rows.len().min(u32::MAX as usize) as u32
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_chatlog_match_row_index(match_ordinal: u32) -> i32 {
    chatlog::match_row_index(match_ordinal)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_chatlog_format_copy(
    start_row: u32,
    end_row: u32,
    legacy_fmt: u8,
    out_buf: *mut u8,
    cap: usize,
) -> usize {
    let formatted = chatlog::format_copy(start_row, end_row, legacy_fmt != 0);
    unsafe { copy_bytes(formatted.as_bytes(), out_buf, cap) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_chatlog_export_snippet(
    start_row: u32,
    end_row: u32,
    legacy_fmt: u8,
    stamp: *const ChatLogStamp,
    out_path: *mut u8,
    path_cap: usize,
) -> usize {
    let st = unsafe { stamp_or_default(stamp) };
    match chatlog::export_snippet(start_row, end_row, legacy_fmt != 0, st) {
        Some(path) => unsafe { copy_bytes(path.as_bytes(), out_path, path_cap) },
        None => 0,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_chatlog_reset_for_test() {
    chatlog::reset_for_test();
}
