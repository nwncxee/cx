//! Phase 14 Track 1 FFI exports: Chat & VoiceMenu host hooks + pure Rust cores.

use alloc::boxed::Box;
use alloc::vec::Vec;
use core::mem::size_of;

use cx_core::services::chat::{
    ColorRunSpan, CompletionToken, LineSpan, ParsedCommand, RustEditBuffer, SnippetSpan,
    StoreRingState, TellDecision, chat_fade_alpha, chat_mode_of, choose_next_store_source,
    classify_markup_u16, clean_name_u16, completer_step_index, filed_channel,
    find_completion_token_u16, line_matches_filter, lookup_snippet_u16, match_candidates_u16,
    parse_chat_command_u16, parse_color_runs_u16, parse_console_command_u16, parse_snippet_u16,
    resolve_tell_target_kind, ring_slot_back, route_tell, should_notify, tell_tab_unread,
    truncate_notify_u16, wrap_runes,
};
use cx_core::services::chat_voice::{
    VoicePanelCore, VoicePanelSnapshot, VoicePressResult, VoiceReleaseResult,
};
use cx_host::runtime::frame::FrameHost;
use cx_host::runtime::hooks::HookManager;
use cx_host::services::hud::chat::{self, IngestCb, OpenCb, OpenSetFocusCb, OpenTellCb};
use cx_host::services::hud::chat_filter::{FilterError, FilterKind, LineFilter, names_speaker};
use cx_host::services::hud::voice_menu::{self, OpenedCb};

use crate::host::services::with_ffi_host_ctx;

#[inline]
unsafe fn opt_fn<T: Copy>(addr: usize) -> Option<T> {
    if addr == 0 || size_of::<T>() != size_of::<usize>() {
        None
    } else {
        let p = core::ptr::with_exposed_provenance::<()>(addr);
        Some(unsafe { core::mem::transmute_copy::<*const (), T>(&p) })
    }
}

#[inline]
unsafe fn slice_u16_or_empty<'a>(ptr: *const u16, len: usize) -> &'a [u16] {
    if ptr.is_null() || len == 0 {
        &[]
    } else {
        unsafe { core::slice::from_raw_parts(ptr, len) }
    }
}

#[inline]
unsafe fn copy_out_u16(src: &[u16], dst: *mut u16, cap: usize) -> usize {
    if !dst.is_null() && cap > 0 && !src.is_empty() {
        let n = src.len().min(cap);
        unsafe { core::ptr::copy_nonoverlapping(src.as_ptr(), dst, n) };
    }
    src.len()
}

unsafe fn unpack_u16_list<'a>(
    packed: *const u16,
    packed_len: usize,
    offsets: *const u32,
    lens: *const u32,
    count: usize,
) -> Vec<&'a [u16]> {
    if count == 0 || offsets.is_null() || lens.is_null() {
        return Vec::new();
    }
    let buf = unsafe { slice_u16_or_empty(packed, packed_len) };
    let offs = unsafe { core::slice::from_raw_parts(offsets, count) };
    let ls = unsafe { core::slice::from_raw_parts(lens, count) };
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let a = offs[i] as usize;
        let l = ls[i] as usize;
        if a <= buf.len() && l <= buf.len() - a {
            out.push(&buf[a..a + l]);
        } else {
            out.push(&[]);
        }
    }
    out
}

// ============================================================================
// Host service hooks: Chat + VoiceMenu
// ============================================================================

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_chat_init(
    hooks: *mut HookManager,
    frames: *mut FrameHost,
    on: u8,
    ingest_cb: usize,
    open_cb: usize,
    open_tell_cb: usize,
    open_set_focus_cb: usize,
) -> u8 {
    let ingest = unsafe { opt_fn::<IngestCb>(ingest_cb) };
    let open = unsafe { opt_fn::<OpenCb>(open_cb) };
    let open_tell = unsafe { opt_fn::<OpenTellCb>(open_tell_cb) };
    let open_set_focus = unsafe { opt_fn::<OpenSetFocusCb>(open_set_focus_cb) };
    unsafe {
        with_ffi_host_ctx(hooks, frames, |ctx| {
            chat::init(ctx, on != 0, ingest, open, open_tell, open_set_focus)
        })
    }
    .map(u8::from)
    .unwrap_or(0)
}

/// Whether the CX chatbox is the chat now.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_chat_active() -> u8 {
    u8::from(chat::active())
}

/// Follow `chat.enabled` at the main menu; 1 when the chat changed hands.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_chat_follow(wanted: u8, at_main_menu: u8) -> u8 {
    u8::from(chat::follow(wanted != 0, at_main_menu != 0))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_chat_init_tap(
    hooks: *mut HookManager,
    frames: *mut FrameHost,
) -> u8 {
    unsafe { with_ffi_host_ctx(hooks, frames, |ctx| chat::init_tap(ctx)) }
        .map(u8::from)
        .unwrap_or(0)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_chat_set_log_ingest_cb(cb: usize) {
    let f = unsafe { opt_fn::<IngestCb>(cb) };
    chat::set_log_ingest_cb(f);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_chat_server_minor() -> i32 {
    chat::server_chat_minor()
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_voice_menu_init(
    hooks: *mut HookManager,
    frames: *mut FrameHost,
    opened_cb: usize,
) -> u8 {
    let cb = unsafe { opt_fn::<OpenedCb>(opened_cb) };
    unsafe { with_ffi_host_ctx(hooks, frames, |ctx| voice_menu::init(ctx, cb)) }
        .map(u8::from)
        .unwrap_or(0)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_voice_menu_reset() {
    voice_menu::reset();
}

// ============================================================================
// InboundChannel + SpeechNotify + TypingSignal + TellRouter + TellTarget
// ============================================================================

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_chat_filed_channel(flag: u32, minor: i32) -> u32 {
    filed_channel(flag, minor)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_chat_should_notify(
    channel: u32,
    player_id: u32,
    has_local: u8,
    local_id: u32,
    background: u8,
) -> u8 {
    u8::from(should_notify(
        channel,
        player_id,
        has_local != 0,
        local_id,
        background != 0,
    ))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_chat_truncate_notify_u16(
    src: *const u16,
    src_len: usize,
    dst: *mut u16,
    dst_cap: usize,
) -> usize {
    let s = unsafe { slice_u16_or_empty(src, src_len) };
    let cut = truncate_notify_u16(s);
    unsafe { copy_out_u16(&cut, dst, dst_cap) }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_chat_typing_focused() -> u8 {
    u8::from(chat::typing_focused())
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_chat_typing_focus() -> u8 {
    u8::from(chat::typing_focus())
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_chat_typing_unfocus() -> u8 {
    u8::from(chat::typing_unfocus())
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_chat_typing_reset() {
    chat::typing_reset();
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_chat_typing_mode_of(channel_tag: i32) -> i32 {
    chat_mode_of(channel_tag)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_chat_route_tell(
    mode: i32,
    focused_index: i32,
    window_count: i32,
    first_tells_here: i32,
    existing_win: i32,
    existing_tab: i32,
    out: *mut TellDecision,
) {
    if out.is_null() {
        return;
    }
    unsafe {
        *out = route_tell(
            mode,
            focused_index,
            window_count,
            first_tells_here,
            existing_win,
            existing_tab,
        );
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_chat_tell_tab_unread(
    incoming_tell: u8,
    is_active: u8,
    tell_tab: u8,
    matches: u8,
    shown_on_active: u8,
) -> u8 {
    u8::from(tell_tab_unread(
        incoming_tell != 0,
        is_active != 0,
        tell_tab != 0,
        matches != 0,
        shown_on_active != 0,
    ))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_chat_tell_target_kind(has_typed: u8, has_pin: u8) -> i32 {
    resolve_tell_target_kind(has_typed != 0, has_pin != 0)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_chat_tell_sent(
    recip: *const u16,
    recip_len: usize,
    wire: *const u16,
    wire_len: usize,
) {
    let r = unsafe { slice_u16_or_empty(recip, recip_len) };
    let w = unsafe { slice_u16_or_empty(wire, wire_len) };
    chat::tell_sent(r, w);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_chat_tell_peek_echo(
    raw: *const u16,
    raw_len: usize,
    dst: *mut u16,
    dst_cap: usize,
) -> usize {
    if dst.is_null() || dst_cap == 0 {
        return 0;
    }
    let s = unsafe { slice_u16_or_empty(raw, raw_len) };
    match chat::tell_peek_echo(s) {
        Some(name) => {
            let n = name.len().min(dst_cap);
            if n > 0 {
                unsafe { core::ptr::copy_nonoverlapping(name.as_ptr(), dst, n) };
            }
            n
        }
        None => 0,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_chat_tell_take_echo(
    raw: *const u16,
    raw_len: usize,
    dst: *mut u16,
    dst_cap: usize,
) -> usize {
    if dst.is_null() || dst_cap == 0 {
        return 0;
    }
    let s = unsafe { slice_u16_or_empty(raw, raw_len) };
    match chat::tell_take_echo(s) {
        Some(name) => {
            let n = name.len().min(dst_cap);
            if n > 0 {
                unsafe { core::ptr::copy_nonoverlapping(name.as_ptr(), dst, n) };
            }
            n
        }
        None => 0,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_chat_tell_clear() {
    chat::tell_clear();
}

// ============================================================================
// ChatStore ring & merge-walk helpers
// ============================================================================

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_chat_store_advance_ring(state: *mut StoreRingState) -> usize {
    if state.is_null() {
        return 0;
    }
    let s = unsafe { &mut *state };
    if s.next >= cx_core::services::chat::STORE_CAPACITY {
        s.next %= cx_core::services::chat::STORE_CAPACITY;
    }
    if s.size > cx_core::services::chat::STORE_CAPACITY {
        s.size = cx_core::services::chat::STORE_CAPACITY;
    }
    s.advance_ring()
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_chat_store_add_tell(state: *mut StoreRingState) -> i64 {
    if state.is_null() {
        return 0;
    }
    unsafe { (*state).add_tell_mark() }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_chat_store_clear(state: *mut StoreRingState) {
    if !state.is_null() {
        unsafe { (*state).clear() };
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_chat_store_ring_slot_back(next: usize, seen: usize) -> usize {
    ring_slot_back(
        next % cx_core::services::chat::STORE_CAPACITY,
        seen % cx_core::services::chat::STORE_CAPACITY,
    )
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_chat_store_choose_source(
    t_idx: isize,
    tell_mark: i64,
    seen: usize,
    size: usize,
    written: i64,
) -> i32 {
    let seen_clamped = seen.min(cx_core::services::chat::STORE_CAPACITY);
    let size_clamped = size.min(cx_core::services::chat::STORE_CAPACITY);
    if written < seen_clamped as i64 {
        return if t_idx >= 0 { 1 } else { 0 };
    }
    choose_next_store_source(t_idx, tell_mark, seen_clamped, size_clamped, written)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_chat_store_line_matches(
    channel_mask: u32,
    line_channel: u32,
    has_pid: u8,
    filter_pid: u32,
    line_pid: u32,
    has_pin: u8,
    has_recip: u8,
    recip_matches: u8,
    has_sender: u8,
    sender_matches: u8,
) -> u8 {
    u8::from(line_matches_filter(
        channel_mask,
        line_channel,
        has_pid != 0,
        filter_pid,
        line_pid,
        has_pin != 0,
        has_recip != 0,
        recip_matches != 0,
        has_sender != 0,
        sender_matches != 0,
    ))
}

// ============================================================================
// ColorRunParser + ChatAnim + ChatCommands + InputMarkup + Snippets
// ============================================================================

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_chat_parse_color_runs_u16(
    src: *const u16,
    src_len: usize,
    cp_table: *const u16,
    out: *mut ColorRunSpan,
    out_cap: usize,
) -> usize {
    let s = unsafe { slice_u16_or_empty(src, src_len) };
    let table: Option<&[u16; 128]> = if cp_table.is_null() {
        None
    } else {
        Some(unsafe { &*(cp_table as *const [u16; 128]) })
    };
    let runs = parse_color_runs_u16(s, table);
    if !out.is_null() && out_cap > 0 && !runs.is_empty() {
        let n = runs.len().min(out_cap);
        unsafe { core::ptr::copy_nonoverlapping(runs.as_ptr(), out, n) };
    }
    runs.len()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_chat_anim_residual() -> f32 {
    chat::anim_residual()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_chat_anim_set_residual(v: f32) {
    chat::anim_set_residual(v);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_chat_anim_add_residual(px: f32) {
    chat::anim_add_residual(px);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_chat_anim_tick(now_ms: i64, tau_ms: f32) -> f32 {
    chat::anim_tick(now_ms, tau_ms)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_chat_anim_reset(residual: f32) {
    chat::anim_reset(residual);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_chat_anim_fade_alpha(
    now_ticks: i64,
    ts_ticks: i64,
    last_scroll_ticks: i64,
    enabled: u8,
    hold_sec: f64,
    fade_sec: f64,
) -> f32 {
    chat_fade_alpha(
        now_ticks,
        ts_ticks,
        last_scroll_ticks,
        enabled != 0,
        hold_sec,
        fade_sec,
    )
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_chat_parse_command_u16(
    src: *const u16,
    src_len: usize,
    out: *mut ParsedCommand,
) {
    if out.is_null() {
        return;
    }
    let s = unsafe { slice_u16_or_empty(src, src_len) };
    unsafe { *out = parse_chat_command_u16(s) };
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_chat_parse_console_u16(
    src: *const u16,
    src_len: usize,
    out_start: *mut u32,
    out_len: *mut u32,
) -> u8 {
    let s = unsafe { slice_u16_or_empty(src, src_len) };
    let Some(cmd) = parse_console_command_u16(s) else {
        return 0;
    };
    if !out_start.is_null() {
        unsafe { *out_start = 2 };
    }
    if !out_len.is_null() {
        unsafe { *out_len = cmd.len() as u32 };
    }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_chat_run_console_utf8(cmd: *const u8, cmd_len: usize) -> u8 {
    let bytes = if cmd.is_null() || cmd_len == 0 {
        &[]
    } else {
        unsafe { core::slice::from_raw_parts(cmd, cmd_len) }
    };
    u8::from(chat::run_console_command(bytes))
}

/// Whether vanilla's `/d` console command may run for this client (game master, or debug mode).
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_chat_console_allowed() -> u8 {
    u8::from(chat::console_allowed())
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_chat_classify_markup_u16(
    src: *const u16,
    src_len: usize,
    out: *mut u8,
    out_len: usize,
) {
    if out.is_null() || out_len == 0 {
        return;
    }
    let s = unsafe { slice_u16_or_empty(src, src_len) };
    let dst = unsafe { core::slice::from_raw_parts_mut(out, out_len) };
    classify_markup_u16(s, dst);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_chat_parse_snippet_u16(
    src: *const u16,
    src_len: usize,
    out: *mut SnippetSpan,
) -> u8 {
    let s = unsafe { slice_u16_or_empty(src, src_len) };
    match parse_snippet_u16(s) {
        Some(span) => {
            if !out.is_null() {
                unsafe { *out = span };
            }
            1
        }
        None => 0,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_chat_lookup_snippet_u16(
    token: *const u16,
    token_len: usize,
    packed_slots: *const u16,
    packed_len: usize,
    slot_offsets: *const u32,
    slot_lens: *const u32,
    slot_count: usize,
    out_slot_idx: *mut usize,
    out_span: *mut SnippetSpan,
) -> u8 {
    let tok = unsafe { slice_u16_or_empty(token, token_len) };
    let slots = unsafe { unpack_u16_list(packed_slots, packed_len, slot_offsets, slot_lens, slot_count) };
    match lookup_snippet_u16(tok, &slots) {
        Some((idx, span)) => {
            if !out_slot_idx.is_null() {
                unsafe { *out_slot_idx = idx };
            }
            if !out_span.is_null() {
                unsafe { *out_span = span };
            }
            1
        }
        None => 0,
    }
}

// ============================================================================
// NameCompleter + TextWrapper
// ============================================================================

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_chat_completer_step_index(idx: usize, len: usize, back: u8) -> usize {
    if len == 0 {
        return 0;
    }
    completer_step_index(idx % len, len, back != 0)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_chat_completer_token_u16(
    src: *const u16,
    src_len: usize,
    caret: i32,
    out: *mut CompletionToken,
) {
    if out.is_null() {
        return;
    }
    let s = unsafe { slice_u16_or_empty(src, src_len) };
    unsafe { *out = find_completion_token_u16(s, caret) };
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_chat_completer_clean_u16(
    src: *const u16,
    src_len: usize,
    dst: *mut u16,
    dst_cap: usize,
) -> usize {
    let s = unsafe { slice_u16_or_empty(src, src_len) };
    let cleaned = clean_name_u16(s);
    unsafe { copy_out_u16(&cleaned, dst, dst_cap) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_chat_completer_match_u16(
    prefix: *const u16,
    prefix_len: usize,
    packed_cands: *const u16,
    packed_len: usize,
    cand_offsets: *const u32,
    cand_lens: *const u32,
    cand_count: usize,
    out_u16: *mut u16,
    out_u16_cap: usize,
    out_lens: *mut u32,
    out_lens_cap: usize,
    out_total_u16: *mut usize,
) -> usize {
    let pref = unsafe { slice_u16_or_empty(prefix, prefix_len) };
    let cands =
        unsafe { unpack_u16_list(packed_cands, packed_len, cand_offsets, cand_lens, cand_count) };
    let matches = match_candidates_u16(pref, &cands);
    let total_u16: usize = matches.iter().map(|m| m.len()).sum();
    if !out_total_u16.is_null() {
        unsafe { *out_total_u16 = total_u16 };
    }
    if !out_lens.is_null() && out_lens_cap >= matches.len() && !matches.is_empty() {
        let mut cursor = 0usize;
        let write_chars = !out_u16.is_null() && out_u16_cap >= total_u16;
        for (i, m) in matches.iter().enumerate() {
            unsafe { *out_lens.add(i) = m.len() as u32 };
            if write_chars && !m.is_empty() {
                unsafe { core::ptr::copy_nonoverlapping(m.as_ptr(), out_u16.add(cursor), m.len()) };
                cursor += m.len();
            }
        }
    }
    matches.len()
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_chat_wrap_runes(
    codepoints: *const u32,
    advances: *const f32,
    count: usize,
    max_width: f32,
    out_spans: *mut LineSpan,
    out_cap: usize,
) -> usize {
    let cps = if codepoints.is_null() || count == 0 {
        &[]
    } else {
        unsafe { core::slice::from_raw_parts(codepoints, count) }
    };
    let advs = if advances.is_null() || count == 0 {
        &[]
    } else {
        unsafe { core::slice::from_raw_parts(advances, count) }
    };
    let spans = wrap_runes(cps, advs, max_width);
    if !out_spans.is_null() && out_cap > 0 && !spans.is_empty() {
        let n = spans.len().min(out_cap);
        unsafe { core::ptr::copy_nonoverlapping(spans.as_ptr(), out_spans, n) };
    }
    spans.len()
}

// ============================================================================
// LineFilter opaque handle (a chat tab's per-channel text filter)
// ============================================================================

/// `cxrs_chat_filter_new` results past success: the pattern is not a regular expression (`err` holds why),
/// is too long or compiles too large, is not UTF-16 text, or `kind` is no `FilterKind`.
pub const CHAT_FILTER_OK: i32 = 0;
pub const CHAT_FILTER_SYNTAX: i32 = 1;
pub const CHAT_FILTER_TOO_BIG: i32 = 2;
pub const CHAT_FILTER_NOT_TEXT: i32 = 3;
pub const CHAT_FILTER_BAD_KIND: i32 = 4;

/// Compile a pattern, read as `kind` (a `FilterKind` value: a regular expression, or a text the message starts
/// with, contains or ends with), into a filter the caller frees with `cxrs_chat_filter_free`; null when it does
/// not compile. `status` takes a `CHAT_FILTER_*` value, and on a syntax error `err` takes the parser's reason as
/// ASCII, cut to `err_cap`; the return of `err_len` is the bytes written.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_chat_filter_new(
    kind: i32,
    pattern: *const u16,
    pattern_len: usize,
    status: *mut i32,
    err: *mut u8,
    err_cap: usize,
    err_len: *mut usize,
) -> *mut LineFilter {
    let pattern = unsafe { slice_u16_or_empty(pattern, pattern_len) };
    let mut message = alloc::string::String::new();
    let compiled = FilterKind::from_i32(kind).map(|kind| LineFilter::compile(kind, pattern, &mut message));
    let (filter, code) = match compiled {
        Some(Ok(filter)) => (Box::into_raw(Box::new(filter)), CHAT_FILTER_OK),
        Some(Err(FilterError::Syntax)) => (core::ptr::null_mut(), CHAT_FILTER_SYNTAX),
        Some(Err(FilterError::TooBig)) => (core::ptr::null_mut(), CHAT_FILTER_TOO_BIG),
        Some(Err(FilterError::NotText)) => (core::ptr::null_mut(), CHAT_FILTER_NOT_TEXT),
        None => (core::ptr::null_mut(), CHAT_FILTER_BAD_KIND),
    };
    let mut written = 0;
    if !err.is_null() {
        for b in message.bytes().filter(u8::is_ascii).take(err_cap) {
            unsafe { *err.add(written) = b };
            written += 1;
        }
    }
    if !status.is_null() {
        unsafe { *status = code };
    }
    if !err_len.is_null() {
        unsafe { *err_len = written };
    }
    filter
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_chat_filter_free(h: *mut LineFilter) {
    if !h.is_null() {
        drop(unsafe { Box::from_raw(h) });
    }
}

/// Whether the filter passes the UTF-16 line `text` that arrived on `channel`: its message, which on a speech
/// channel is what follows the speaker's name, or with a non-zero `with_name` the whole line. A null filter
/// passes nothing.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_chat_filter_matches(
    h: *const LineFilter,
    text: *const u16,
    text_len: usize,
    channel: u32,
    with_name: u8,
) -> u8 {
    if h.is_null() {
        return 0;
    }
    u8::from(unsafe { (*h).matches(slice_u16_or_empty(text, text_len), channel, with_name != 0) })
}

/// Whether a line on `channel` opens with its speaker's name, so a filter there can be told to read it too.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_chat_filter_names_speaker(channel: u32) -> u8 {
    u8::from(names_speaker(channel))
}

// ============================================================================
// EditBuffer opaque handle
// ============================================================================

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_chat_edit_new() -> *mut RustEditBuffer {
    Box::into_raw(Box::new(RustEditBuffer::new()))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_chat_edit_free(h: *mut RustEditBuffer) {
    if !h.is_null() {
        drop(unsafe { Box::from_raw(h) });
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_chat_edit_cursor(h: *const RustEditBuffer) -> i32 {
    if h.is_null() {
        0
    } else {
        unsafe { (*h).cursor() as i32 }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_chat_edit_length(h: *const RustEditBuffer) -> i32 {
    if h.is_null() {
        0
    } else {
        unsafe { (*h).length() as i32 }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_chat_edit_text(
    h: *const RustEditBuffer,
    dst: *mut u16,
    cap: usize,
) -> usize {
    if h.is_null() {
        return 0;
    }
    unsafe { copy_out_u16((*h).text(), dst, cap) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_chat_edit_has_selection(h: *const RustEditBuffer) -> u8 {
    if h.is_null() {
        0
    } else {
        u8::from(unsafe { (*h).has_selection() })
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_chat_edit_selection(
    h: *const RustEditBuffer,
    out_start: *mut i32,
    out_end: *mut i32,
) -> u8 {
    if h.is_null() {
        return 0;
    }
    match unsafe { (*h).selection() } {
        Some((a, b)) => {
            if !out_start.is_null() {
                unsafe { *out_start = a as i32 };
            }
            if !out_end.is_null() {
                unsafe { *out_end = b as i32 };
            }
            1
        }
        None => 0,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_chat_edit_selected_text(
    h: *const RustEditBuffer,
    dst: *mut u16,
    cap: usize,
) -> usize {
    if h.is_null() {
        return 0;
    }
    unsafe { copy_out_u16((*h).selected_text(), dst, cap) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_chat_edit_history_count(h: *const RustEditBuffer) -> usize {
    if h.is_null() {
        0
    } else {
        unsafe { (*h).history().len() }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_chat_edit_history_item(
    h: *const RustEditBuffer,
    idx: usize,
    dst: *mut u16,
    cap: usize,
) -> usize {
    if h.is_null() {
        return 0;
    }
    let hist = unsafe { (*h).history() };
    if idx >= hist.len() {
        return 0;
    }
    unsafe { copy_out_u16(&hist[idx], dst, cap) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_chat_edit_insert(
    h: *mut RustEditBuffer,
    s: *const u16,
    len: usize,
) {
    if !h.is_null() {
        let slice = unsafe { slice_u16_or_empty(s, len) };
        unsafe { (*h).insert(slice) };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_chat_edit_type(
    h: *mut RustEditBuffer,
    s: *const u16,
    len: usize,
    pairs: u8,
) {
    if !h.is_null() {
        let slice = unsafe { slice_u16_or_empty(s, len) };
        unsafe { (*h).type_text(slice, pairs != 0) };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_chat_edit_backspace(h: *mut RustEditBuffer) {
    if !h.is_null() {
        unsafe { (*h).backspace() };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_chat_edit_delete(h: *mut RustEditBuffer) {
    if !h.is_null() {
        unsafe { (*h).delete() };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_chat_edit_delete_word_left(h: *mut RustEditBuffer) {
    if !h.is_null() {
        unsafe { (*h).delete_word_left() };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_chat_edit_delete_word_right(h: *mut RustEditBuffer) {
    if !h.is_null() {
        unsafe { (*h).delete_word_right() };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_chat_edit_move_left(h: *mut RustEditBuffer, extend: u8) {
    if !h.is_null() {
        unsafe { (*h).move_left(extend != 0) };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_chat_edit_move_right(h: *mut RustEditBuffer, extend: u8) {
    if !h.is_null() {
        unsafe { (*h).move_right(extend != 0) };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_chat_edit_move_word_left(h: *mut RustEditBuffer, extend: u8) {
    if !h.is_null() {
        unsafe { (*h).move_word_left(extend != 0) };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_chat_edit_move_word_right(h: *mut RustEditBuffer, extend: u8) {
    if !h.is_null() {
        unsafe { (*h).move_word_right(extend != 0) };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_chat_edit_set_caret(h: *mut RustEditBuffer, pos: i32, extend: u8) {
    if !h.is_null() {
        unsafe { (*h).set_caret(pos, extend != 0) };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_chat_edit_select_word_at(h: *mut RustEditBuffer, idx: i32) {
    if !h.is_null() {
        unsafe { (*h).select_word_at(idx) };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_chat_edit_select_all(h: *mut RustEditBuffer) {
    if !h.is_null() {
        unsafe { (*h).select_all() };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_chat_edit_home(h: *mut RustEditBuffer, extend: u8) {
    if !h.is_null() {
        unsafe { (*h).home(extend != 0) };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_chat_edit_end(h: *mut RustEditBuffer, extend: u8) {
    if !h.is_null() {
        unsafe { (*h).end(extend != 0) };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_chat_edit_replace_range(
    h: *mut RustEditBuffer,
    start: i32,
    end: i32,
    with: *const u16,
    len: usize,
) {
    if !h.is_null() {
        let slice = unsafe { slice_u16_or_empty(with, len) };
        unsafe { (*h).replace_range(start, end, slice) };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_chat_edit_expand_range(
    h: *const RustEditBuffer,
    out_start: *mut i32,
    out_end: *mut i32,
) -> u8 {
    if h.is_null() {
        return 0;
    }
    match unsafe { (*h).expand_candidate_range() } {
        Some((a, b)) => {
            if !out_start.is_null() {
                unsafe { *out_start = a as i32 };
            }
            if !out_end.is_null() {
                unsafe { *out_end = b as i32 };
            }
            1
        }
        None => 0,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_chat_edit_commit_expand(
    h: *mut RustEditBuffer,
    start: i32,
    exp: *const u16,
    len: usize,
) -> u8 {
    if h.is_null() || start < 0 {
        return 0;
    }
    let slice = unsafe { slice_u16_or_empty(exp, len) };
    u8::from(unsafe { (*h).commit_expand(start as usize, slice) })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_chat_edit_undo(h: *mut RustEditBuffer) -> u8 {
    if h.is_null() {
        0
    } else {
        u8::from(unsafe { (*h).undo() })
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_chat_edit_redo(h: *mut RustEditBuffer) -> u8 {
    if h.is_null() {
        0
    } else {
        u8::from(unsafe { (*h).redo() })
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_chat_edit_history_prev(
    h: *mut RustEditBuffer,
    prefix_search: u8,
) {
    if !h.is_null() {
        unsafe { (*h).history_prev(prefix_search != 0) };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_chat_edit_history_next(h: *mut RustEditBuffer) {
    if !h.is_null() {
        unsafe { (*h).history_next() };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_chat_edit_load_history(
    h: *mut RustEditBuffer,
    packed: *const u16,
    packed_len: usize,
    offsets: *const u32,
    lens: *const u32,
    count: usize,
) {
    if h.is_null() {
        return;
    }
    let list = unsafe { unpack_u16_list(packed, packed_len, offsets, lens, count) };
    unsafe { (*h).load_history(&list) };
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_chat_edit_submit(
    h: *mut RustEditBuffer,
    dst: *mut u16,
    cap: usize,
) -> usize {
    if h.is_null() {
        return 0;
    }
    let s = unsafe { (*h).submit() };
    unsafe { copy_out_u16(&s, dst, cap) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_chat_edit_load(h: *mut RustEditBuffer, s: *const u16, len: usize) {
    if !h.is_null() {
        let slice = unsafe { slice_u16_or_empty(s, len) };
        unsafe { (*h).load(slice) };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_chat_edit_clear(h: *mut RustEditBuffer) {
    if !h.is_null() {
        unsafe { (*h).clear() };
    }
}

// ============================================================================
// VoicePanel opaque handle
// ============================================================================

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_voice_panel_new() -> *mut VoicePanelCore {
    Box::into_raw(Box::new(VoicePanelCore::new()))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_voice_panel_free(h: *mut VoicePanelCore) {
    if !h.is_null() {
        drop(unsafe { Box::from_raw(h) });
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_voice_panel_set_flags(
    h: *mut VoicePanelCore,
    open: u8,
    hidden: u8,
    floating: u8,
) {
    if !h.is_null() {
        let p = unsafe { &mut *h };
        p.open = open != 0;
        p.hidden = hidden != 0;
        p.floating = floating != 0;
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_voice_panel_show(h: *mut VoicePanelCore, entry_count: usize) {
    if !h.is_null() {
        unsafe { (*h).show(entry_count) };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_voice_panel_cancel_grab(h: *mut VoicePanelCore) {
    if !h.is_null() {
        unsafe { (*h).cancel_grab() };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_voice_panel_step(h: *mut VoicePanelCore, now_ms: i64) {
    if !h.is_null() {
        unsafe { (*h).step(now_ms) };
    }
}

#[allow(clippy::too_many_arguments)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_voice_panel_layout(
    h: *mut VoicePanelCore,
    line_h: f32,
    key_w: f32,
    text_w: f32,
    title_w: f32,
    chat_x: f32,
    chat_y: f32,
    chat_w: f32,
    chat_h: f32,
    has_spot: u8,
    spot_x: f32,
    spot_y: f32,
    spot_bottom: f32,
    user_w: f32,
    grow_up: u8,
    vp_w: f32,
    vp_h: f32,
) {
    if !h.is_null() {
        unsafe {
            (*h).layout(
                line_h,
                key_w,
                text_w,
                title_w,
                chat_x,
                chat_y,
                chat_w,
                chat_h,
                has_spot != 0,
                spot_x,
                spot_y,
                spot_bottom,
                user_w,
                grow_up != 0,
                vp_w,
                vp_h,
            );
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_voice_panel_hit(
    h: *const VoicePanelCore,
    x: f32,
    y: f32,
) -> u8 {
    if h.is_null() {
        0
    } else {
        u8::from(unsafe { (*h).hit(x, y) })
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_voice_panel_row_at(h: *const VoicePanelCore, y: f32) -> i32 {
    if h.is_null() {
        -1
    } else {
        unsafe { (*h).row_at(y) }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_voice_panel_press(
    h: *mut VoicePanelCore,
    x: f32,
    y: f32,
    out: *mut VoicePressResult,
) {
    if h.is_null() {
        if !out.is_null() {
            unsafe { *out = VoicePressResult { handled: 0, select_row: -1 } };
        }
        return;
    }
    let res = unsafe { (*h).press(x, y) };
    if !out.is_null() {
        unsafe { *out = res };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_voice_panel_motion(
    h: *mut VoicePanelCore,
    x: f32,
    y: f32,
) -> u8 {
    if h.is_null() {
        0
    } else {
        u8::from(unsafe { (*h).motion(x, y) })
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_voice_panel_wheel(h: *mut VoicePanelCore, dy: i32) -> u8 {
    if h.is_null() {
        0
    } else {
        u8::from(unsafe { (*h).wheel(dy) })
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_voice_panel_release(
    h: *mut VoicePanelCore,
    x: f32,
    y: f32,
    out: *mut VoiceReleaseResult,
) {
    if h.is_null() {
        if !out.is_null() {
            unsafe { *out = VoiceReleaseResult::default() };
        }
        return;
    }
    let res = unsafe { (*h).release(x, y) };
    if !out.is_null() {
        unsafe { *out = res };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_voice_panel_snapshot(
    h: *const VoicePanelCore,
    out: *mut VoicePanelSnapshot,
) {
    if out.is_null() {
        return;
    }
    if h.is_null() {
        unsafe { *out = VoicePanelSnapshot::default() };
    } else {
        unsafe { *out = (*h).snapshot() };
    }
}

// ============================================================================
// Null-safe & Miri-clean FFI tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;
    use core::ptr;

    #[test]
    fn line_filter_handle_compiles_matches_and_reports() {
        const FEEDBACK: u32 = 0x080;
        const TALK: u32 = 0x001;
        let pat: Vec<u16> = "^Experience Gained:".encode_utf16().collect();
        let xp: Vec<u16> = "Experience Gained: 25".encode_utf16().collect();
        let loot: Vec<u16> = "Acquired Item: Rope".encode_utf16().collect();
        let (mut status, mut err, mut err_len) = (-1i32, [0u8; 64], usize::MAX);
        unsafe {
            let h = cxrs_chat_filter_new(0, pat.as_ptr(), pat.len(), &mut status, err.as_mut_ptr(), err.len(), &mut err_len);
            assert!(!h.is_null());
            assert_eq!((status, err_len), (CHAT_FILTER_OK, 0));
            assert_eq!(cxrs_chat_filter_matches(h, xp.as_ptr(), xp.len(), FEEDBACK, 0), 1);
            assert_eq!(cxrs_chat_filter_matches(h, loot.as_ptr(), loot.len(), FEEDBACK, 0), 0);
            assert_eq!(cxrs_chat_filter_matches(h, ptr::null(), 0, FEEDBACK, 0), 0);
            cxrs_chat_filter_free(h);

            // Kind 1 = starts with: plain text, capitals ignored, and on Talk read after the speaker's name.
            let acq: Vec<u16> = "acquired item".encode_utf16().collect();
            let said: Vec<u16> = "Bob: Acquired Item: Rope".encode_utf16().collect();
            let h = cxrs_chat_filter_new(1, acq.as_ptr(), acq.len(), &mut status, ptr::null_mut(), 0, ptr::null_mut());
            assert_eq!(status, CHAT_FILTER_OK);
            assert_eq!(cxrs_chat_filter_matches(h, loot.as_ptr(), loot.len(), FEEDBACK, 0), 1);
            assert_eq!(cxrs_chat_filter_matches(h, xp.as_ptr(), xp.len(), FEEDBACK, 0), 0);
            assert_eq!(cxrs_chat_filter_matches(h, said.as_ptr(), said.len(), TALK, 0), 1);
            assert_eq!(cxrs_chat_filter_matches(h, said.as_ptr(), said.len(), FEEDBACK, 0), 0);
            // With the name read too, the Talk line starts with its speaker.
            assert_eq!(cxrs_chat_filter_matches(h, said.as_ptr(), said.len(), TALK, 1), 0);
            assert_eq!((cxrs_chat_filter_names_speaker(TALK), cxrs_chat_filter_names_speaker(FEEDBACK)), (1, 0));
            cxrs_chat_filter_free(h);

            let bad: Vec<u16> = "ab(cd".encode_utf16().collect();
            let h = cxrs_chat_filter_new(0, bad.as_ptr(), bad.len(), &mut status, err.as_mut_ptr(), err.len(), &mut err_len);
            assert!(h.is_null());
            assert_eq!(status, CHAT_FILTER_SYNTAX);
            assert_eq!(&err[..err_len], b"unclosed group");
            // The reason is cut to the buffer, and every out pointer may be null.
            let h = cxrs_chat_filter_new(0, bad.as_ptr(), bad.len(), &mut status, err.as_mut_ptr(), 4, &mut err_len);
            assert!(h.is_null());
            assert_eq!(&err[..err_len], b"uncl");
            assert!(cxrs_chat_filter_new(0, bad.as_ptr(), bad.len(), ptr::null_mut(), ptr::null_mut(), 0, ptr::null_mut()).is_null());
            // The same text is no error as plain text (kind 2 = contains).
            let h = cxrs_chat_filter_new(2, bad.as_ptr(), bad.len(), &mut status, ptr::null_mut(), 0, ptr::null_mut());
            assert_eq!(status, CHAT_FILTER_OK);
            cxrs_chat_filter_free(h);

            let lone = [0x61u16, 0xdc00];
            assert!(cxrs_chat_filter_new(0, lone.as_ptr(), lone.len(), &mut status, ptr::null_mut(), 0, ptr::null_mut()).is_null());
            assert_eq!(status, CHAT_FILTER_NOT_TEXT);
            assert!(cxrs_chat_filter_new(9, pat.as_ptr(), pat.len(), &mut status, ptr::null_mut(), 0, ptr::null_mut()).is_null());
            assert_eq!(status, CHAT_FILTER_BAD_KIND);

            // An empty pattern is a filter that passes every line.
            let h = cxrs_chat_filter_new(0, ptr::null(), 0, &mut status, ptr::null_mut(), 0, ptr::null_mut());
            assert_eq!(status, CHAT_FILTER_OK);
            assert_eq!(cxrs_chat_filter_matches(h, loot.as_ptr(), loot.len(), FEEDBACK, 0), 1);
            cxrs_chat_filter_free(h);

            cxrs_chat_filter_free(ptr::null_mut());
            assert_eq!(cxrs_chat_filter_matches(ptr::null(), xp.as_ptr(), xp.len(), FEEDBACK, 0), 0);
        }
    }

    #[test]
    fn null_handles_and_buffers_never_ub() {
        unsafe {
            assert_eq!(cxrs_chat_init(ptr::null_mut(), ptr::null_mut(), 1, 0, 0, 0, 0), 0);
            assert_eq!(cxrs_voice_menu_init(ptr::null_mut(), ptr::null_mut(), 0), 0);
            cxrs_chat_route_tell(0, 0, 1, -1, -1, 0, ptr::null_mut());
            cxrs_chat_parse_command_u16(ptr::null(), 0, ptr::null_mut());
            assert_eq!(
                cxrs_chat_parse_console_u16(ptr::null(), 0, ptr::null_mut(), ptr::null_mut()),
                0
            );
            assert_eq!(cxrs_chat_run_console_utf8(ptr::null(), 0), 0);
            cxrs_chat_classify_markup_u16(ptr::null(), 0, ptr::null_mut(), 0);
            assert_eq!(cxrs_chat_parse_snippet_u16(ptr::null(), 0, ptr::null_mut()), 0);
            cxrs_chat_completer_token_u16(ptr::null(), 0, 0, ptr::null_mut());
            assert_eq!(cxrs_chat_completer_clean_u16(ptr::null(), 0, ptr::null_mut(), 0), 0);
            assert_eq!(cxrs_chat_wrap_runes(ptr::null(), ptr::null(), 0, 10.0, ptr::null_mut(), 0), 1);

            assert_eq!(cxrs_chat_edit_cursor(ptr::null()), 0);
            assert_eq!(cxrs_chat_edit_length(ptr::null()), 0);
            assert_eq!(cxrs_chat_edit_text(ptr::null(), ptr::null_mut(), 0), 0);
            cxrs_chat_edit_insert(ptr::null_mut(), ptr::null(), 0);
            cxrs_chat_edit_free(ptr::null_mut());

            assert_eq!(cxrs_voice_panel_hit(ptr::null(), 0.0, 0.0), 0);
            assert_eq!(cxrs_voice_panel_row_at(ptr::null(), 0.0), -1);
            cxrs_voice_panel_snapshot(ptr::null(), ptr::null_mut());
            cxrs_voice_panel_free(ptr::null_mut());
        }
    }

    #[test]
    fn edit_and_voice_handles_miri_round_trip() {
        unsafe {
            let e = cxrs_chat_edit_new();
            let hi: Vec<u16> = "hi".encode_utf16().collect();
            cxrs_chat_edit_insert(e, hi.as_ptr(), hi.len());
            assert_eq!(cxrs_chat_edit_length(e), 2);
            let mut out = vec![0u16; 8];
            let n = cxrs_chat_edit_submit(e, out.as_mut_ptr(), out.len());
            assert_eq!(n, 2);
            assert_eq!(&out[..2], hi.as_slice());
            assert_eq!(cxrs_chat_edit_length(e), 0);
            cxrs_chat_edit_free(e);

            let v = cxrs_voice_panel_new();
            cxrs_voice_panel_set_flags(v, 1, 0, 0);
            cxrs_voice_panel_show(v, 2);
            cxrs_voice_panel_step(v, 0);
            cxrs_voice_panel_step(v, 200);
            cxrs_voice_panel_layout(
                v, 20.0, 16.0, 100.0, 80.0, 10.0, 10.0, 400.0, 200.0, 0, 0.0, 0.0, 0.0, 0.0, 0,
                1280.0, 720.0,
            );
            let mut snap = VoicePanelSnapshot::default();
            cxrs_voice_panel_snapshot(v, &mut snap);
            assert_eq!(snap.alpha, 1.0);
            assert_eq!(snap.open, 1);
            cxrs_voice_panel_free(v);
        }
    }

    #[test]
    fn stateless_ffi_exports_miri_round_trip() {
        unsafe {
            assert_eq!(cxrs_chat_filed_channel(0x004, 0x0e), 0x400);
            assert_eq!(cxrs_chat_should_notify(0x1, 12, 1, 5, 1), 1);
            assert_eq!(cxrs_chat_typing_mode_of(2), 2);

            let mut d = TellDecision::default();
            cxrs_chat_route_tell(1, 1, 2, 0, -1, 0, &mut d);
            assert_eq!(d.action, 2);
            assert_eq!(d.window_index, 0);

            assert_eq!(cxrs_chat_tell_tab_unread(1, 0, 1, 1, 1), 1);
            assert_eq!(cxrs_chat_tell_tab_unread(1, 0, 0, 1, 1), 0);
            assert_eq!(cxrs_chat_tell_tab_unread(2, 0, 0, 1, 0), 1);
            assert_eq!(cxrs_chat_tell_tab_unread(0, 0, 1, 1, 0), 0);

            let mut st = StoreRingState::new();
            assert_eq!(cxrs_chat_store_advance_ring(&mut st), 0);
            assert_eq!(cxrs_chat_store_add_tell(&mut st), 1);
            cxrs_chat_store_clear(&mut st);
            assert_eq!(st.size, 0);
            assert_eq!(st.tell_count, 0);

            // Unpinned Tell tab accepts any Tell; pinned Tell tab enforces recipient/sender name before PID fallback.
            assert_eq!(cxrs_chat_store_line_matches(0x002, 0x002, 0, 0, 99, 0, 0, 0, 0, 0), 1);
            assert_eq!(cxrs_chat_store_line_matches(0x002, 0x002, 0, 0, 99, 1, 0, 0, 1, 0), 0);
            assert_eq!(cxrs_chat_store_line_matches(0x002, 0x002, 0, 0, 99, 1, 0, 0, 1, 1), 1);
            assert_eq!(cxrs_chat_store_line_matches(0x002, 0x002, 0, 0, 1, 1, 1, 1, 1, 0), 1);
            assert_eq!(cxrs_chat_store_line_matches(0x002, 0x002, 1, 1, 1, 1, 1, 0, 1, 1), 0);
            assert_eq!(cxrs_chat_store_line_matches(0x002, 0x002, 1, 17, 17, 1, 0, 0, 1, 0), 0);
            assert_eq!(cxrs_chat_store_line_matches(0x002, 0x002, 1, 42, 42, 1, 0, 0, 0, 0), 1);
            assert_eq!(cxrs_chat_store_line_matches(0x002, 0x002, 1, 42, 99, 1, 0, 0, 0, 0), 0);

            let cmd: Vec<u16> = "/s hello".encode_utf16().collect();
            let mut parsed = ParsedCommand::default();
            cxrs_chat_parse_command_u16(cmd.as_ptr(), cmd.len(), &mut parsed);
            assert_eq!(parsed.channel, 2);
            assert_eq!(parsed.rest_start, 3);
            assert_eq!(parsed.rest_len, 5);

            let con: Vec<u16> = "##DebugMode 1".encode_utf16().collect();
            let (mut c_start, mut c_len) = (0u32, 0u32);
            assert_eq!(
                cxrs_chat_parse_console_u16(con.as_ptr(), con.len(), &mut c_start, &mut c_len),
                1
            );
            assert_eq!((c_start, c_len), (2, 11));
            let non_con: Vec<u16> = "#DebugMode 1".encode_utf16().collect();
            assert_eq!(
                cxrs_chat_parse_console_u16(non_con.as_ptr(), non_con.len(), &mut c_start, &mut c_len),
                0
            );
        }
    }
}
