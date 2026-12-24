//! Dual-format (CX v1 + legacy NWN) chat log writer, catalog scanner, search engine,
//! copy/export formatter, and runtime state owner for the Chat Log Browser.
//!
//! All mutable state lives inside a single `SpinMutex<ChatLogHostState>`, and no lock is ever
//! held across filesystem I/O syscalls. No message content, server names, or character names are
//! ever written to `cx.log`.

use alloc::borrow::Cow;
use alloc::collections::{BTreeMap, BTreeSet, VecDeque};
use alloc::format;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;

use cx_core::services::chatlog::{
    CH_AREA, CH_COMBAT, CH_FEEDBACK, LogLayout, LogSplit, ParsedHeader, ParsedLine,
    PruneCandidate, Stamp, build_context_rows, build_session_rel_path, channel_tag,
    copy_candidate_rel, format_cx_area, format_cx_header, format_cx_line, format_cx_resume, format_hms,
    format_legacy_line, normalize_log_dir, parse_cx_header, parse_cx_portrait_token, parse_log_buffer,
    select_pruned_sessions, should_roll_size, strip_color_tokens,
};
use regex::{Regex, RegexBuilder};

use crate::platform::clock;
use crate::platform::fs_os;
use crate::platform::sync::SpinMutex;

/// Exact `Stamp` layout shared across the C ABI.
pub type ChatLogStamp = Stamp;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ChatLogConfig {
    pub enabled: u8,
    pub layout: u8,
    pub split: u8,
    pub combat: u8,
    pub areas: u8,
    pub max_mb: u32,
    pub keep_days: u32,
    pub max_total_mb: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ChatLogSessionInfo {
    pub id: u64,
    pub is_live: u8,
    pub is_legacy_only: u8,
    pub line_count: u32,
    pub size_bytes: u64,
    pub mtime_sec: i64,
    pub search_hits: u32,
    pub label_off: u32,
    pub label_len: u32,
    pub server_off: u32,
    pub server_len: u32,
    pub char_off: u32,
    pub char_len: u32,
    pub path_off: u32,
    pub path_len: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ChatLogViewRow {
    pub line_index: u32,
    pub channel: u32,
    pub flags: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
    pub text_off: u32,
    pub text_len: u32,
    pub speaker_off: u32,
    pub speaker_len: u32,
    pub portrait_off: u32,
    pub portrait_len: u32,
    pub hl_start: u32,
    pub hl_len: u32,
}

pub const ROW_FLAG_MATCH: u8 = 1 << 0;
pub const ROW_FLAG_CONTEXT: u8 = 1 << 1;
pub const ROW_FLAG_DIVIDER: u8 = 1 << 2;
pub const ROW_FLAG_AREA: u8 = 1 << 3;

const PENDING_CAP: usize = 16_384;
const IDENTITY_DEFER_LINES: usize = 64;
const IDENTITY_DEFER_MS: u64 = 5_000;
const MAX_COLLISION_IDX: u32 = 999;
const LIVE_BUFFER_CAP: usize = 64 * 1024 * 1024;
const OPEN_FILE_CAP: usize = 64 * 1024 * 1024;
const HEADER_PEEK_BYTES: usize = 2048;
const MAX_SCAN_DEPTH: usize = 3;
const REGEX_SIZE_LIMIT: usize = 128 * 1024;

const OS_EEXIST_LINUX: i32 = 17;
const OS_ERROR_FILE_EXISTS_WIN: i32 = 80;

const LEGACY_PREFIX: &[u8] = b"[CHAT WINDOW TEXT] [";

/// The two trees a session is written to, under the logs folder; a session has the same relative path in both.
const CX_TREE: &str = "chat/cx";
const LEGACY_TREE: &str = "chat/legacy";
const COMPARE_CHUNK: usize = 256 * 1024;

/// What the player's own logs folder is good for (`custom_dir_state`).
pub const CUSTOM_DIR_UNSET: u8 = 0;
pub const CUSTOM_DIR_READY: u8 = 1;
pub const CUSTOM_DIR_NOT_ABSOLUTE: u8 = 2;
pub const CUSTOM_DIR_UNAVAILABLE: u8 = 3;

/// What `copy_existing_logs` did, counted in files.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ChatLogCopyResult {
    pub copied: u32,
    pub already_there: u32,
    pub failed: u32,
}

/// The player's own logs folder, as typed and as checked.
struct CustomDir {
    raw: String,
    /// The folder `raw` names; empty when it is blank or not an absolute path.
    path: String,
    /// Whether a write was tried there since it was set or since the last login; `None` before the first.
    writable: Option<bool>,
}

#[inline]
fn is_exists_err(err: i32) -> bool {
    err == OS_EEXIST_LINUX || err == OS_ERROR_FILE_EXISTS_WIN
}

#[inline]
fn path_sep() -> char {
    if cfg!(target_os = "windows") {
        '\\'
    } else {
        '/'
    }
}

fn join_path(base: &str, rel: &str) -> String {
    let sep = path_sep();
    let base_trimmed = base.trim_end_matches(|c| c == '/' || c == '\\');
    let rel_trimmed = rel.trim_start_matches(|c| c == '/' || c == '\\');
    let mut out = String::with_capacity(base_trimmed.len() + 1 + rel_trimmed.len());
    out.push_str(base_trimmed);
    if !base_trimmed.is_empty() && !rel_trimmed.is_empty() {
        out.push(sep);
    }
    for ch in rel_trimmed.chars() {
        if ch == '/' || ch == '\\' {
            out.push(sep);
        } else {
            out.push(ch);
        }
    }
    out
}

fn parent_dir(path: &str) -> Option<&str> {
    let pos = path.rfind(|c| c == '/' || c == '\\')?;
    if pos == 0 {
        return Some(&path[..1]);
    }
    Some(&path[..pos])
}

fn days_from_civil(y: i32, m: u8, d: u8) -> i64 {
    let y = y as i64 - if m <= 2 { 1 } else { 0 };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let m = m as i64;
    let d = d as i64;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn stamp_to_unix_sec(s: &ChatLogStamp) -> i64 {
    let days = days_from_civil(s.year, s.month.clamp(1, 12), s.day.clamp(1, 31));
    let secs = days
        .saturating_mul(86_400)
        .saturating_add(s.hour as i64 * 3600)
        .saturating_add(s.minute as i64 * 60)
        .saturating_add(s.second as i64);
    secs.saturating_sub((s.tz_offset_min as i64) * 60)
}

fn weekday_from_ymd(y: i32, m: u8, d: u8) -> u8 {
    if y == 0 {
        return 0;
    }
    let days = days_from_civil(y, m.clamp(1, 12), d.clamp(1, 31));
    ((days + 4).rem_euclid(7)) as u8
}

// ============================================================================
// Internal types
// ============================================================================

#[derive(Clone)]
enum PendingEvent {
    Line {
        channel: u32,
        stripped_text: String,
        speaker: String,
        tell_recip: String,
        is_self: bool,
        portrait: String,
        stamp: ChatLogStamp,
    },
    Area {
        name: String,
        stamp: ChatLogStamp,
    },
}

#[derive(Clone)]
struct WriterSnapshot {
    session_seq: u64,
    /// The logs folder this flush writes to.
    logs_dir: String,
    layout: u8,
    split: u8,
    max_mb: u32,
    keep_days: u32,
    max_total_mb: u32,
    server: String,
    character: String,
    start_stamp: ChatLogStamp,
    files_opened: bool,
    header_written: bool,
    part_num: u32,
    collision_idx: u32,
    cx_path: String,
    legacy_path: String,
    cx_bytes: u64,
    legacy_bytes: u64,
    ending: bool,
    end_stamp: ChatLogStamp,
    should_prune: bool,
}

struct ActiveWriter {
    active: bool,
    /// The logs folder the open files are in; empty before the first is opened.
    open_dir: String,
    session_seq: u64,
    server: String,
    character: String,
    start_stamp: ChatLogStamp,
    begin_ms: u64,
    identity_settled: bool,
    pending: VecDeque<PendingEvent>,
    files_opened: bool,
    header_written: bool,
    part_num: u32,
    collision_idx: u32,
    cx_path: String,
    legacy_path: String,
    cx_bytes: u64,
    legacy_bytes: u64,
    layout: u8,
    split: u8,
    ending: bool,
    end_stamp: ChatLogStamp,
    prune_after_flush: bool,
}

impl ActiveWriter {
    const fn new() -> Self {
        Self {
            active: false,
            open_dir: String::new(),
            session_seq: 0,
            server: String::new(),
            character: String::new(),
            start_stamp: Stamp {
                year: 0,
                month: 1,
                day: 1,
                weekday: 0,
                hour: 0,
                minute: 0,
                second: 0,
                tz_offset_min: 0,
            },
            begin_ms: 0,
            identity_settled: false,
            pending: VecDeque::new(),
            files_opened: false,
            header_written: false,
            part_num: 1,
            collision_idx: 0,
            cx_path: String::new(),
            legacy_path: String::new(),
            cx_bytes: 0,
            legacy_bytes: 0,
            layout: 0,
            split: 0,
            ending: false,
            end_stamp: Stamp {
                year: 0,
                month: 1,
                day: 1,
                weekday: 0,
                hour: 0,
                minute: 0,
                second: 0,
                tz_offset_min: 0,
            },
            prune_after_flush: false,
        }
    }
}

#[derive(Clone)]
struct CachedHeader {
    mtime_ns: i64,
    size_bytes: u64,
    header: ParsedHeader,
    line_count: u32,
}

#[derive(Clone)]
struct CatalogEntry {
    id: u64,
    rel_path: String,
    full_path: String,
    is_legacy_only: bool,
    line_count: u32,
    size_bytes: u64,
    mtime_sec: i64,
    search_hits: u32,
    label: String,
    server: String,
    character: String,
}

#[derive(Clone)]
struct CompiledQuery {
    regex: Option<Regex>,
    channel_mask: u32,
    include_area: bool,
    speaker: String,
    filter_mode: bool,
    context_lines: u8,
    all_sessions: bool,
}

impl CompiledQuery {
    const fn default_all() -> Self {
        Self {
            regex: None,
            channel_mask: u32::MAX,
            include_area: true,
            speaker: String::new(),
            filter_mode: false,
            context_lines: 0,
            all_sessions: false,
        }
    }
}

#[derive(Clone, Copy)]
struct ViewEntry {
    line_index: u32,
    channel: u32,
    flags: u8,
    hour: u8,
    minute: u8,
    second: u8,
    hl_start: u32,
    hl_len: u32,
}

struct ChatLogHostState {
    /// The game's own logs folder.
    logs_dir: String,
    custom: CustomDir,
    cfg: ChatLogConfig,
    writer: ActiveWriter,
    // Live session in-memory buffer (always id = 0).
    live_header: ParsedHeader,
    live_bytes: Vec<u8>,
    live_lines: Vec<ParsedLine>,
    live_speakers: BTreeSet<String>,
    live_gen: u64,
    live_search_hits: u32,
    // Catalog.
    next_session_id: u64,
    id_by_rel: BTreeMap<String, u64>,
    header_cache: BTreeMap<String, CachedHeader>,
    catalog: Vec<CatalogEntry>,
    catalog_gen: u64,
    // Active viewed session.
    active_session_id: u64,
    active_header: ParsedHeader,
    active_bytes: Option<Arc<Vec<u8>>>,
    active_lines: Option<Arc<Vec<ParsedLine>>>,
    active_speakers: Vec<String>,
    active_live_gen: u64,
    session_gen: u64,
    // Query & search output.
    query: CompiledQuery,
    query_gen: u64,
    search_gen: u64,
    search_pending: bool,
    search_busy: bool,
    all_sessions_cursor: usize,
    view_rows: Vec<ViewEntry>,
    match_rows: Vec<u32>,
}

impl ChatLogHostState {
    const fn new() -> Self {
        Self {
            logs_dir: String::new(),
            custom: CustomDir {
                raw: String::new(),
                path: String::new(),
                writable: None,
            },
            cfg: ChatLogConfig {
                enabled: 0,
                layout: 0,
                split: 0,
                combat: 1,
                areas: 1,
                max_mb: 512,
                keep_days: 0,
                max_total_mb: 0,
            },
            writer: ActiveWriter::new(),
            live_header: ParsedHeader {
                session: String::new(),
                server: String::new(),
                character: String::new(),
                format: String::new(),
                is_cx: true,
                is_legacy: false,
                year: 0,
                month: 1,
                day: 1,
            },
            live_bytes: Vec::new(),
            live_lines: Vec::new(),
            live_speakers: BTreeSet::new(),
            live_gen: 0,
            live_search_hits: 0,
            next_session_id: 1,
            id_by_rel: BTreeMap::new(),
            header_cache: BTreeMap::new(),
            catalog: Vec::new(),
            catalog_gen: 0,
            active_session_id: 0,
            active_header: ParsedHeader {
                session: String::new(),
                server: String::new(),
                character: String::new(),
                format: String::new(),
                is_cx: true,
                is_legacy: false,
                year: 0,
                month: 1,
                day: 1,
            },
            active_bytes: None,
            active_lines: None,
            active_speakers: Vec::new(),
            active_live_gen: u64::MAX,
            session_gen: 0,
            query: CompiledQuery::default_all(),
            query_gen: 0,
            search_gen: 0,
            search_pending: false,
            search_busy: false,
            all_sessions_cursor: 0,
            view_rows: Vec::new(),
            match_rows: Vec::new(),
        }
    }

    fn reset_live(&mut self, server: &str, ch: &str, stamp: &ChatLogStamp) {
        self.live_header = ParsedHeader {
            session: String::new(),
            server: String::from(server),
            character: String::from(ch),
            format: String::from("v1"),
            is_cx: true,
            is_legacy: false,
            year: stamp.year,
            month: stamp.month.clamp(1, 12),
            day: stamp.day.clamp(1, 31),
        };
        self.live_bytes.clear();
        self.live_lines.clear();
        self.live_speakers.clear();
        self.live_search_hits = 0;
        self.live_gen = self.live_gen.wrapping_add(1);
        if self.active_session_id == 0 {
            self.active_live_gen = u64::MAX;
            self.search_pending = true;
            self.search_busy = true;
        }
    }

    fn push_live_line(
        &mut self,
        cx_entry: &str,
        channel: u32,
        stamp: &ChatLogStamp,
        speaker_override: Option<&str>,
    ) {
        let entry_bytes = cx_entry.as_bytes();
        let trimmed = entry_bytes.strip_suffix(b"\n").unwrap_or(entry_bytes);
        if self.live_bytes.len().saturating_add(entry_bytes.len()) > LIVE_BUFFER_CAP {
            let cut = self.live_bytes.len() / 2;
            let next_nl = self.live_bytes[cut..]
                .iter()
                .position(|&b| b == b'\n')
                .map(|off| cut + off + 1)
                .unwrap_or(self.live_bytes.len());
            let mut rebuilt = Vec::from(b"# NWNCX:EE Chat Log\n---\n".as_slice());
            let header_len = rebuilt.len();
            rebuilt.extend_from_slice(&self.live_bytes[next_nl..]);
            let (_, parsed) = parse_log_buffer(&rebuilt);
            rebuilt.drain(0..header_len);
            let mut shifted = Vec::with_capacity(parsed.len());
            for mut p in parsed {
                p.byte_start = p.byte_start.saturating_sub(header_len as u32);
                p.speaker_start = p.speaker_start.saturating_sub(header_len as u32);
                if p.portrait_len > 0 {
                    p.portrait_start = p.portrait_start.saturating_sub(header_len as u32);
                }
                shifted.push(p);
            }
            self.live_bytes = rebuilt;
            self.live_lines = shifted;
        }

        let Ok(byte_start) = u32::try_from(self.live_bytes.len()) else {
            return;
        };
        let Ok(byte_len) = u32::try_from(trimmed.len()) else {
            return;
        };
        self.live_bytes.extend_from_slice(entry_bytes);

        let (portrait_start, portrait_len, speaker_start, speaker_len) = if (channel & CH_AREA) != 0 {
            (0, 0, 0, 0)
        } else {
            compute_cx_spans(trimmed, byte_start as usize, channel)
        };
        let parsed = ParsedLine {
            byte_start,
            byte_len,
            speaker_start,
            speaker_len,
            portrait_start,
            portrait_len,
            channel,
            hour: stamp.hour,
            minute: stamp.minute,
            second: stamp.second,
        };
        if let Some(spk) = speaker_override {
            if !spk.is_empty() {
                self.live_speakers.insert(String::from(spk));
            }
        } else if speaker_len > 0 {
            let s = speaker_slice(&self.live_bytes, &parsed);
            if !s.is_empty() {
                self.live_speakers.insert(String::from(s));
            }
        }
        self.live_lines.push(parsed);
        self.live_gen = self.live_gen.wrapping_add(1);
        if self.active_session_id == 0 {
            self.search_busy = true;
        }
    }
}

static CHATLOG_STATE: SpinMutex<ChatLogHostState> = SpinMutex::new(ChatLogHostState::new());

// ============================================================================
// Pure parsing / formatting helpers
// ============================================================================

fn raw_line_slice<'a>(buf: &'a [u8], line: &ParsedLine) -> &'a [u8] {
    let start = line.byte_start as usize;
    let end = start.saturating_add(line.byte_len as usize).min(buf.len());
    if start >= end { &[] } else { &buf[start..end] }
}

fn speaker_slice<'a>(buf: &'a [u8], line: &ParsedLine) -> Cow<'a, str> {
    if line.speaker_len == 0 {
        return Cow::Borrowed("");
    }
    let start = line.speaker_start as usize;
    let end = start.saturating_add(line.speaker_len as usize).min(buf.len());
    if start >= end {
        return Cow::Borrowed("");
    }
    String::from_utf8_lossy(&buf[start..end])
}

fn portrait_slice<'a>(buf: &'a [u8], line: &ParsedLine) -> Cow<'a, str> {
    if line.portrait_len == 0 {
        return Cow::Borrowed("");
    }
    let start = line.portrait_start as usize;
    let end = start.saturating_add(line.portrait_len as usize).min(buf.len());
    if start >= end {
        return Cow::Borrowed("");
    }
    String::from_utf8_lossy(&buf[start..end])
}

fn compute_cx_spans(line: &[u8], line_abs_start: usize, channel: u32) -> (u32, u32, u32, u32) {
    if line.len() < 12 || line[0] != b'[' || line[9] != b']' || line[10] != b' ' || line[11] != b'['
    {
        return (0, 0, 0, 0);
    }
    let Some(close_rel) = line[12..].iter().position(|&b| b == b']') else {
        return (0, 0, 0, 0);
    };
    let tag = &line[12..12 + close_rel];
    let after = 12 + close_rel + 1;
    let (ps, pl, text_rel) = parse_cx_portrait_token(line, after, line_abs_start);
    for prefix in [
        b"DM Tell -> ".as_slice(),
        b"DM Tell <- ".as_slice(),
        b"Tell -> ".as_slice(),
        b"Tell <- ".as_slice(),
    ] {
        if let Some(rest) = tag.strip_prefix(prefix) {
            if !rest.is_empty()
                && let (Ok(s), Ok(l)) = (
                    u32::try_from(line_abs_start + 12 + prefix.len()),
                    u32::try_from(rest.len()),
                )
            {
                return (ps, pl, s, l);
            }
            return (ps, pl, 0, 0);
        }
    }
    const SPEECH_MASK: u32 = 0x001 | 0x002 | 0x004 | 0x008 | 0x040 | 0x400;
    if (channel & SPEECH_MASK) == 0 {
        return (ps, pl, 0, 0);
    }
    let text = &line[text_rel.min(line.len())..];
    if let Some(colon) = text.windows(2).position(|w| w == b": ")
        && colon > 0
        && colon <= 128
        && let (Ok(s), Ok(l)) = (
            u32::try_from(line_abs_start + text_rel.min(line.len())),
            u32::try_from(colon),
        )
    {
        return (ps, pl, s, l);
    }
    (ps, pl, 0, 0)
}

fn line_message_bytes(raw: &[u8]) -> &[u8] {
    if let Some(after) = raw.strip_prefix(LEGACY_PREFIX)
        && let Some(close) = after.iter().position(|&b| b == b']')
    {
        let mut off = LEGACY_PREFIX.len() + close + 1;
        if off < raw.len() && raw[off] == b' ' {
            off += 1;
        }
        return &raw[off.min(raw.len())..];
    }
    if raw.len() >= 12 && raw[0] == b'[' && raw[9] == b']' && raw[10] == b' ' && raw[11] == b'['
        && let Some(close) = raw[12..].iter().position(|&b| b == b']')
    {
        let text_rel = parse_cx_portrait_token(raw, 12 + close + 1, 0).2;
        return &raw[text_rel.min(raw.len())..];
    }
    raw
}

fn extract_message_text<'a>(buf: &'a [u8], line: &ParsedLine) -> Cow<'a, str> {
    let msg = line_message_bytes(raw_line_slice(buf, line));
    let s = String::from_utf8_lossy(msg);
    if s.contains("\n    | ") {
        Cow::Owned(s.replace("\n    | ", "\n"))
    } else {
        s
    }
}

fn line_passes_meta(line: &ParsedLine, buf: &[u8], q: &CompiledQuery) -> bool {
    if line.channel == CH_AREA {
        if !q.include_area {
            return false;
        }
    } else if line.channel == 0 {
        if q.channel_mask != u32::MAX {
            return false;
        }
    } else if (line.channel & q.channel_mask) == 0 {
        return false;
    }

    if !q.speaker.is_empty() {
        let spk = speaker_slice(buf, line);
        if !spk.eq_ignore_ascii_case(&q.speaker) {
            return false;
        }
    }
    true
}

fn collect_unique_speakers(buf: &[u8], lines: &[ParsedLine]) -> Vec<String> {
    let mut set = BTreeSet::new();
    for line in lines {
        let spk = speaker_slice(buf, line);
        if !spk.is_empty() {
            set.insert(spk.into_owned());
        }
    }
    set.into_iter().collect()
}

fn regex_err_reason(err: &regex::Error) -> String {
    match err {
        regex::Error::Syntax(report) => {
            let last = report.lines().last().unwrap_or(report).trim();
            String::from(last.strip_prefix("error: ").unwrap_or(last))
        }
        regex::Error::CompiledTooBig(_) => String::from("pattern too big"),
        _ => String::from("invalid regex"),
    }
}

fn build_session_label(rel_path: &str, hdr: &ParsedHeader, is_legacy_only: bool) -> String {
    if !is_legacy_only && hdr.is_cx && !hdr.session.is_empty() {
        // a header is what a file says, so the cut goes where a character ends
        let end = (0..=hdr.session.len().min(16)).rev().find(|&i| hdr.session.is_char_boundary(i)).unwrap_or(0);
        let short_dt = &hdr.session[..end];
        if !hdr.server.is_empty() && !hdr.character.is_empty() {
            return format!("{short_dt}  {} \u{2014} {}", hdr.server, hdr.character);
        } else if !hdr.server.is_empty() {
            return format!("{short_dt}  {}", hdr.server);
        } else if !hdr.character.is_empty() {
            return format!("{short_dt}  {}", hdr.character);
        }
        return String::from(short_dt);
    }
    let stem = rel_path.strip_suffix(".txt").unwrap_or(rel_path);
    String::from(stem)
}

fn pack_str(out: &mut Vec<u8>, cap: usize, total_need: &mut usize, s: &str) -> (u32, u32) {
    let b = s.as_bytes();
    let start = *total_need;
    *total_need = total_need.saturating_add(b.len());
    if start.saturating_add(b.len()) <= cap {
        out.extend_from_slice(b);
        (start as u32, b.len() as u32)
    } else {
        (0, 0)
    }
}

// ============================================================================
// Filesystem helpers (always called WITHOUT holding CHATLOG_STATE)
// ============================================================================

fn ensure_parent_dir(path: &str) {
    if let Some(dir) = parent_dir(path) {
        let _ = fs_os::create_dir_all(dir);
    }
}

/// The logs folder in use now: the player's own while it can be written to, else the game's.
fn resolve_logs_dir() -> String {
    let (default_dir, custom, known) = {
        let st = CHATLOG_STATE.lock();
        (st.logs_dir.clone(), st.custom.path.clone(), st.custom.writable)
    };
    if custom.is_empty() {
        return default_dir;
    }
    // A folder that passed can still go away with its drive, so its presence is asked for every time.
    let usable = known != Some(false) && fs_os::create_dir_all(&join_path(&custom, CX_TREE));
    if known.is_some() {
        return if usable { custom } else { default_dir };
    }
    let writable = usable && can_write_in(&custom);
    let mut st = CHATLOG_STATE.lock();
    if st.custom.path == custom && st.custom.writable.is_none() {
        st.custom.writable = Some(writable);
        drop(st);
        if !writable {
            crate::runtime::log::global_info(
                "[chatlog] the custom logs folder cannot be written to; using the game's logs folder",
            );
        }
    }
    if writable { custom } else { default_dir }
}

fn can_write_in(dir: &str) -> bool {
    let probe = join_path(dir, &format!("chat/.cx-write-test-{}", clock::monotonic_ticks()));
    fs_os::create_file_private_new(&probe, b"cx").is_ok() && fs_os::remove_file(&probe).is_ok()
}

/// Whether `whole` begins with every byte of `prefix`, so a copy that was appended to since still counts as one.
fn file_starts_with(whole: &str, prefix: &str) -> bool {
    let (Some((_, whole_len)), Some((_, len))) = (fs_os::file_stat(whole), fs_os::file_stat(prefix)) else {
        return false;
    };
    if whole_len < len {
        return false;
    }
    let mut at = 0u64;
    while at < len {
        let want = (len - at).min(COMPARE_CHUNK as u64) as usize;
        let (Some(a), Some(b)) = (
            fs_os::read_file_range(prefix, at, want),
            fs_os::read_file_range(whole, at, want),
        ) else {
            return false;
        };
        if a.is_empty() || a != b {
            return false;
        }
        at += a.len() as u64;
    }
    true
}

/// Copy one session's files (`rel` in each tree of `from` that has it) into `to`, both under the first name
/// that is free or already holds them.
fn copy_session(from: &str, to: &str, rel: &str, out: &mut ChatLogCopyResult) {
    let trees: Vec<(&str, String)> = [CX_TREE, LEGACY_TREE]
        .into_iter()
        .map(|t| (t, join_path(&join_path(from, t), rel)))
        .filter(|(_, src)| fs_os::file_stat(src).is_some())
        .collect();
    for n in 0..=MAX_COLLISION_IDX {
        let name = copy_candidate_rel(rel, n);
        let targets: Vec<(&str, String, bool)> = trees
            .iter()
            .map(|(t, src)| {
                let dst = join_path(&join_path(to, t), &name);
                let taken = fs_os::path_exists(&dst);
                (src.as_str(), dst, taken)
            })
            .collect();
        if targets.iter().any(|(src, dst, taken)| *taken && !file_starts_with(dst, src)) {
            continue;
        }
        for (src, dst, taken) in &targets {
            if *taken {
                out.already_there += 1;
                continue;
            }
            ensure_parent_dir(dst);
            match fs_os::copy_file_new(src, dst) {
                Ok(()) => out.copied += 1,
                Err(_) => out.failed += 1,
            }
        }
        return;
    }
    out.failed += trees.len() as u32;
}

fn open_session_pair(
    cx_root: &str,
    legacy_root: &str,
    snap: &mut WriterSnapshot,
) -> bool {
    let layout = LogLayout::from_u8(snap.layout);
    let split = LogSplit::from_u8(snap.split);
    // A file every character shares names each one on its own line instead of in the header.
    let shared = split == LogSplit::DailyAll;
    let mut hdr = format_cx_header(&snap.start_stamp, &snap.server, if shared { "" } else { &snap.character });
    let resume = format_cx_resume(&snap.start_stamp, if shared { &snap.character } else { "" });
    if shared {
        hdr.push_str(&resume);
    }

    // Daily split (part 1): append/resume existing file if present.
    if split.is_daily() && snap.part_num == 1 {
        let rel = build_session_rel_path(layout, split, &snap.start_stamp, &snap.server, &snap.character, 1, 0);
        let cx_path = join_path(cx_root, &rel);
        let legacy_path = join_path(legacy_root, &rel);
        ensure_parent_dir(&cx_path);
        ensure_parent_dir(&legacy_path);

        if let Some((_, sz)) = fs_os::file_stat(&cx_path)
            && sz > 0
        {
            if !fs_os::append_file_private(&cx_path, resume.as_bytes()) {
                return false;
            }
            snap.cx_bytes = sz.saturating_add(resume.len() as u64);
            snap.legacy_bytes = fs_os::file_stat(&legacy_path).map(|s| s.1).unwrap_or(0);
            snap.cx_path = cx_path;
            snap.legacy_path = legacy_path;
            snap.header_written = true;
            snap.files_opened = true;
            return true;
        }

        match fs_os::create_file_private_new(&cx_path, hdr.as_bytes()) {
            Ok(()) => {
                snap.cx_bytes = hdr.len() as u64;
                snap.legacy_bytes = fs_os::file_stat(&legacy_path).map(|s| s.1).unwrap_or(0);
                snap.cx_path = cx_path;
                snap.legacy_path = legacy_path;
                snap.header_written = true;
                snap.files_opened = true;
                return true;
            }
            Err(e) if is_exists_err(e) => {
                if !fs_os::append_file_private(&cx_path, resume.as_bytes()) {
                    return false;
                }
                snap.cx_bytes = fs_os::file_stat(&cx_path).map(|s| s.1).unwrap_or(resume.len() as u64);
                snap.legacy_bytes = fs_os::file_stat(&legacy_path).map(|s| s.1).unwrap_or(0);
                snap.cx_path = cx_path;
                snap.legacy_path = legacy_path;
                snap.header_written = true;
                snap.files_opened = true;
                return true;
            }
            Err(_) => {
                return false;
            }
        }
    }

    // Session split OR rolled part (part >= 2): exclusive create with collision suffix 0..=999.
    let start_col = snap.collision_idx;
    for col in start_col..=MAX_COLLISION_IDX {
        let rel = build_session_rel_path(
            layout,
            split,
            &snap.start_stamp,
            &snap.server,
            &snap.character,
            snap.part_num,
            col,
        );
        let cx_path = join_path(cx_root, &rel);
        let legacy_path = join_path(legacy_root, &rel);
        ensure_parent_dir(&cx_path);
        ensure_parent_dir(&legacy_path);

        // Avoid colliding with an orphan legacy file when choosing a fresh session path.
        if fs_os::file_stat(&legacy_path).is_some() {
            continue;
        }
        match fs_os::create_file_private_new(&cx_path, hdr.as_bytes()) {
            Ok(()) => {
                snap.collision_idx = col;
                snap.cx_path = cx_path;
                snap.legacy_path = legacy_path;
                snap.cx_bytes = hdr.len() as u64;
                snap.legacy_bytes = 0;
                snap.header_written = true;
                snap.files_opened = true;
                return true;
            }
            Err(e) if is_exists_err(e) => continue,
            Err(_) => return false,
        }
    }
    false
}

fn flush_pair_chunks(
    snap: &mut WriterSnapshot,
    cx_buf: &mut Vec<u8>,
    leg_buf: &mut Vec<u8>,
) -> bool {
    let mut ok = true;
    if !cx_buf.is_empty() {
        if fs_os::append_file_private(&snap.cx_path, cx_buf) {
            snap.cx_bytes = snap.cx_bytes.saturating_add(cx_buf.len() as u64);
        } else {
            ok = false;
        }
        cx_buf.clear();
    }
    if !leg_buf.is_empty() {
        if fs_os::append_file_private(&snap.legacy_path, leg_buf) {
            snap.legacy_bytes = snap.legacy_bytes.saturating_add(leg_buf.len() as u64);
        } else {
            ok = false;
        }
        leg_buf.clear();
    }
    ok
}

fn write_batch_to_disk(snap: &mut WriterSnapshot, batch: &[PendingEvent]) -> u32 {
    if batch.is_empty() || snap.logs_dir.is_empty() {
        return 0;
    }
    let cx_root = join_path(&snap.logs_dir, CX_TREE);
    let legacy_root = join_path(&snap.logs_dir, LEGACY_TREE);
    if !snap.files_opened && !open_session_pair(&cx_root, &legacy_root, snap) {
        return 0;
    }

    let mut cx_buf: Vec<u8> = Vec::with_capacity(batch.len().saturating_mul(64));
    let mut leg_buf: Vec<u8> = Vec::with_capacity(batch.len().saturating_mul(64));
    let mut written = 0u32;

    for ev in batch {
        let (cx_entry, leg_entry) = match ev {
            PendingEvent::Line {
                channel,
                stripped_text,
                speaker,
                tell_recip,
                is_self,
                portrait,
                stamp,
            } => (
                format_cx_line(
                    stamp,
                    *channel,
                    stripped_text,
                    speaker,
                    tell_recip,
                    *is_self,
                    portrait,
                ),
                format_legacy_line(stamp, stripped_text),
            ),
            PendingEvent::Area { name, stamp } => (format_cx_area(stamp, name), String::new()),
        };

        let proj_cx = snap.cx_bytes.saturating_add(cx_buf.len() as u64);
        let proj_leg = snap.legacy_bytes.saturating_add(leg_buf.len() as u64);
        let need_roll = should_roll_size(proj_cx, cx_entry.len() as u64, snap.max_mb)
            || (!leg_entry.is_empty()
                && should_roll_size(proj_leg, leg_entry.len() as u64, snap.max_mb));

        if need_roll {
            if !flush_pair_chunks(snap, &mut cx_buf, &mut leg_buf) {
                break;
            }
            snap.part_num = snap.part_num.saturating_add(1);
            snap.header_written = false;
            snap.files_opened = false;
            if !open_session_pair(&cx_root, &legacy_root, snap) {
                break;
            }
        }

        cx_buf.extend_from_slice(cx_entry.as_bytes());
        if !leg_entry.is_empty() {
            leg_buf.extend_from_slice(leg_entry.as_bytes());
        }
        written = written.saturating_add(1);
    }

    if !flush_pair_chunks(snap, &mut cx_buf, &mut leg_buf) && written == 0 {
        return 0;
    }
    written
}

struct ScannedFile {
    rel_path: String,
    full_path: String,
    mtime_ns: i64,
    size_bytes: u64,
}

fn walk_txt_files(root: &str) -> Vec<ScannedFile> {
    let mut out = Vec::new();
    let mut stack: Vec<(String, String, usize)> = Vec::new();
    stack.push((String::from(root), String::new(), 0));
    while let Some((dir, rel_prefix, depth)) = stack.pop() {
        let Some(entries) = fs_os::read_dir(&dir) else {
            continue;
        };
        for ent in entries {
            if ent.is_symlink {
                continue;
            }
            let rel = if rel_prefix.is_empty() {
                ent.name.clone()
            } else {
                format!("{rel_prefix}/{}", ent.name)
            };
            let full = join_path(&dir, &ent.name);
            if ent.is_dir {
                if depth + 1 < MAX_SCAN_DEPTH {
                    stack.push((full, rel, depth + 1));
                }
            } else if ent.name.ends_with(".txt") {
                out.push(ScannedFile {
                    rel_path: rel,
                    full_path: full,
                    mtime_ns: ent.mtime_ns,
                    size_bytes: ent.size,
                });
            }
        }
    }
    out
}

fn prune_expired_sessions(
    logs_dir: &str,
    keep_days: u32,
    max_total_mb: u32,
    end_stamp: &ChatLogStamp,
    active_cx_path: &str,
) {
    if logs_dir.is_empty() || (keep_days == 0 && max_total_mb == 0) {
        return;
    }
    let cx_root = join_path(logs_dir, CX_TREE);
    let legacy_root = join_path(logs_dir, LEGACY_TREE);
    let files = walk_txt_files(&cx_root);
    if files.is_empty() {
        return;
    }
    let effective_keep = if end_stamp.year == 0 { 0 } else { keep_days };
    let now_sec = if end_stamp.year == 0 {
        0
    } else {
        stamp_to_unix_sec(end_stamp)
    };
    let mut cands = Vec::with_capacity(files.len());
    for f in &files {
        let pinned = !active_cx_path.is_empty() && f.full_path == active_cx_path;
        let mtime_sec = f.mtime_ns.div_euclid(1_000_000_000);
        cands.push(PruneCandidate {
            mtime_sec,
            size_bytes: f.size_bytes,
            pinned,
        });
    }
    let drop_indices = select_pruned_sessions(&cands, now_sec, effective_keep, max_total_mb);
    let mut removed = 0usize;
    for idx in drop_indices {
        let f = &files[idx];
        if fs_os::remove_file(&f.full_path).is_ok() {
            removed += 1;
        }
        let leg = join_path(&legacy_root, &f.rel_path);
        let _ = fs_os::remove_file(&leg);
    }
    if removed > 0 {
        crate::runtime::log::global_info(&format!(
            "[chatlog] pruned {removed} expired session(s)"
        ));
    }
}

fn estimate_lines(sample: &[u8], size_bytes: u64, is_cx: bool) -> u32 {
    if sample.is_empty() {
        return 0;
    }
    let body_start = if is_cx {
        let mut off = 0usize;
        let mut found = None;
        for chunk in sample.split_inclusive(|&b| b == b'\n') {
            let line = chunk.strip_suffix(b"\n").unwrap_or(chunk);
            let line = line.strip_suffix(b"\r").unwrap_or(line);
            off += chunk.len();
            if line == b"---" {
                found = Some(off);
                break;
            }
        }
        match found {
            Some(pos) => pos,
            None => return 0,
        }
    } else {
        0
    };
    let body = &sample[body_start.min(sample.len())..];
    if body.is_empty() {
        return 0;
    }
    let mut lines = 0u64;
    for chunk in body.split_inclusive(|&b| b == b'\n') {
        let line = chunk.strip_suffix(b"\n").unwrap_or(chunk);
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        if is_cx {
            if line.is_empty() || line.starts_with(b"# ") || line.starts_with(b"    | ") {
                continue;
            }
        } else if line.is_empty() {
            continue;
        }
        lines += 1;
    }
    if size_bytes <= sample.len() as u64 {
        return lines.min(u32::MAX as u64) as u32;
    }
    if lines == 0 {
        return 1;
    }
    let body_total = size_bytes.saturating_sub(body_start as u64);
    let est = body_total
        .saturating_mul(lines)
        .saturating_div(body.len() as u64);
    est.min(u32::MAX as u64) as u32
}

// ============================================================================
// Public host API
// ============================================================================

/// Set the game's logs folder, the player's own (blank for none) and the settings. A new folder takes over at the
/// next flush, a session already being written included.
pub fn configure(logs_dir: &str, custom_dir: &str, cfg: ChatLogConfig) {
    let mut st = CHATLOG_STATE.lock();
    st.logs_dir = String::from(logs_dir.trim_end_matches(|c| c == '/' || c == '\\'));
    if st.custom.raw != custom_dir {
        st.custom = CustomDir {
            raw: String::from(custom_dir),
            path: normalize_log_dir(custom_dir, cfg!(target_os = "windows")).unwrap_or_default(),
            writable: None,
        };
    }
    st.cfg = cfg;
}

/// Whether the player's own logs folder is set and usable (`CUSTOM_DIR_*`). Touches the disk.
pub fn custom_dir_state() -> u8 {
    let (blank, path) = {
        let st = CHATLOG_STATE.lock();
        (st.custom.raw.trim().is_empty(), st.custom.path.clone())
    };
    if blank {
        CUSTOM_DIR_UNSET
    } else if path.is_empty() {
        CUSTOM_DIR_NOT_ABSOLUTE
    } else if resolve_logs_dir() == path {
        CUSTOM_DIR_READY
    } else {
        CUSTOM_DIR_UNAVAILABLE
    }
}

/// The logs folder in use now. Touches the disk.
pub fn current_logs_dir() -> String {
    resolve_logs_dir()
}

/// Copy every session in the game's logs folder into the player's own, leaving the originals; run again, it copies
/// only what is new. `None` when the player's folder is not set, not usable, or the game's own. Slow: call it off
/// the main thread.
pub fn copy_existing_logs() -> Option<ChatLogCopyResult> {
    if custom_dir_state() != CUSTOM_DIR_READY {
        return None;
    }
    let (from, to) = {
        let st = CHATLOG_STATE.lock();
        (st.logs_dir.clone(), st.custom.path.clone())
    };
    if from.is_empty() || fs_os::canonicalize_dir(&from) == fs_os::canonicalize_dir(&to) {
        return None;
    }
    let mut rels = BTreeSet::new();
    for tree in [CX_TREE, LEGACY_TREE] {
        rels.extend(walk_txt_files(&join_path(&from, tree)).into_iter().map(|f| f.rel_path));
    }
    let mut out = ChatLogCopyResult::default();
    for rel in &rels {
        copy_session(&from, &to, rel, &mut out);
    }
    crate::runtime::log::global_info(&format!(
        "[chatlog] copied {} log file(s) to the custom folder, {} already there, {} failed",
        out.copied, out.already_there, out.failed
    ));
    Some(out)
}

pub fn session_begin(server: &str, ch: &str, stamp: ChatLogStamp) {
    // Flush any leftover events from a previous session before resetting.
    let _ = flush_tick(true);

    let mut st = CHATLOG_STATE.lock();
    st.custom.writable = None;
    let seq = st.writer.session_seq.wrapping_add(1);
    let layout = st.cfg.layout;
    let split = st.cfg.split;
    st.writer = ActiveWriter {
        active: true,
        open_dir: String::new(),
        session_seq: seq,
        server: String::from(server),
        character: String::from(ch),
        start_stamp: stamp,
        begin_ms: clock::monotonic_ms(),
        identity_settled: !ch.is_empty(),
        pending: VecDeque::new(),
        files_opened: false,
        header_written: false,
        part_num: 1,
        collision_idx: 0,
        cx_path: String::new(),
        legacy_path: String::new(),
        cx_bytes: 0,
        legacy_bytes: 0,
        layout,
        split,
        ending: false,
        end_stamp: stamp,
        prune_after_flush: false,
    };
    st.reset_live(server, ch, &stamp);
}

pub fn session_identity(server: &str, ch: &str) {
    let mut st = CHATLOG_STATE.lock();
    if !server.is_empty() {
        if !st.writer.files_opened {
            st.writer.server = String::from(server);
        }
        st.live_header.server = String::from(server);
    }
    if !ch.is_empty() {
        if !st.writer.files_opened {
            st.writer.character = String::from(ch);
            st.writer.identity_settled = true;
        }
        st.live_header.character = String::from(ch);
    }
}

pub fn session_end(stamp: ChatLogStamp) {
    let mut st = CHATLOG_STATE.lock();
    if !st.writer.active {
        return;
    }
    st.writer.ending = true;
    st.writer.end_stamp = stamp;
    st.writer.prune_after_flush = true;
}

pub fn push_line(
    channel: u32,
    raw_utf8: &str,
    speaker: &str,
    tell_recip: &str,
    is_self: bool,
    portrait: &str,
    stamp: ChatLogStamp,
) {
    let mut st = CHATLOG_STATE.lock();
    if st.cfg.enabled == 0 {
        return;
    }
    if st.cfg.combat == 0 && (channel & (CH_COMBAT | CH_FEEDBACK)) != 0 {
        return;
    }
    if !st.writer.active {
        return;
    }
    let stripped = strip_color_tokens(raw_utf8);
    let cx_entry = format_cx_line(&stamp, channel, &stripped, speaker, tell_recip, is_self, portrait);

    if st.writer.pending.len() >= PENDING_CAP {
        st.writer.pending.pop_front();
    }
    st.writer.pending.push_back(PendingEvent::Line {
        channel,
        stripped_text: stripped,
        speaker: String::from(speaker),
        tell_recip: String::from(tell_recip),
        is_self,
        portrait: String::from(portrait),
        stamp,
    });

    let spk_override = if (channel & 0x002) != 0 {
        if is_self && !tell_recip.is_empty() {
            Some(tell_recip)
        } else if !is_self && !speaker.is_empty() {
            Some(speaker)
        } else {
            None
        }
    } else {
        None
    };
    st.push_live_line(&cx_entry, channel, &stamp, spk_override);
}

pub fn push_area(area_utf8: &str, stamp: ChatLogStamp) {
    let mut st = CHATLOG_STATE.lock();
    if st.cfg.enabled == 0 || st.cfg.areas == 0 {
        return;
    }
    if !st.writer.active {
        return;
    }
    let cx_entry = format_cx_area(&stamp, area_utf8);
    if st.writer.pending.len() >= PENDING_CAP {
        st.writer.pending.pop_front();
    }
    st.writer.pending.push_back(PendingEvent::Area {
        name: String::from(area_utf8),
        stamp,
    });
    st.push_live_line(&cx_entry, CH_AREA, &stamp, None);
}

pub fn flush_tick(force_all: bool) -> u32 {
    let (batch, mut snap, open_dir) = {
        let mut st = CHATLOG_STATE.lock();
        let has_pending = !st.writer.pending.is_empty();
        let should_prune = st.writer.prune_after_flush;
        if !has_pending && !should_prune {
            return 0;
        }

        if has_pending && !st.writer.identity_settled && !force_all && !st.writer.ending {
            let elapsed = clock::monotonic_ms().saturating_sub(st.writer.begin_ms);
            if st.writer.pending.len() < IDENTITY_DEFER_LINES && elapsed < IDENTITY_DEFER_MS {
                return 0;
            }
            if st.writer.character.is_empty() {
                st.writer.character = String::from("unknown");
            }
            st.writer.identity_settled = true;
        } else if has_pending && !st.writer.identity_settled {
            if st.writer.character.is_empty() {
                st.writer.character = String::from("unknown");
            }
            st.writer.identity_settled = true;
        }

        let batch: Vec<PendingEvent> = st.writer.pending.drain(..).collect();
        st.writer.prune_after_flush = false;
        let snap = WriterSnapshot {
            session_seq: st.writer.session_seq,
            logs_dir: String::new(),
            layout: st.writer.layout,
            split: st.writer.split,
            max_mb: st.cfg.max_mb,
            keep_days: st.cfg.keep_days,
            max_total_mb: st.cfg.max_total_mb,
            server: st.writer.server.clone(),
            character: st.writer.character.clone(),
            start_stamp: st.writer.start_stamp,
            files_opened: st.writer.files_opened,
            header_written: st.writer.header_written,
            part_num: st.writer.part_num,
            collision_idx: st.writer.collision_idx,
            cx_path: st.writer.cx_path.clone(),
            legacy_path: st.writer.legacy_path.clone(),
            cx_bytes: st.writer.cx_bytes,
            legacy_bytes: st.writer.legacy_bytes,
            ending: st.writer.ending,
            end_stamp: st.writer.end_stamp,
            should_prune,
        };
        (batch, snap, st.writer.open_dir.clone())
    };

    // Perform all filesystem I/O without holding CHATLOG_STATE.
    snap.logs_dir = resolve_logs_dir();
    if snap.files_opened && open_dir != snap.logs_dir {
        // The folder changed, or its drive came or went: the session goes on in a new part over there.
        snap.files_opened = false;
        snap.header_written = false;
        snap.part_num = snap.part_num.saturating_add(1);
        snap.collision_idx = 0;
    }
    let written = write_batch_to_disk(&mut snap, &batch);

    if snap.should_prune {
        let pinned = if snap.ending {
            ""
        } else {
            snap.cx_path.as_str()
        };
        prune_expired_sessions(
            &snap.logs_dir,
            snap.keep_days,
            snap.max_total_mb,
            &snap.end_stamp,
            pinned,
        );
    }

    let mut st = CHATLOG_STATE.lock();
    if st.writer.session_seq == snap.session_seq {
        if snap.files_opened {
            st.writer.open_dir = snap.logs_dir;
        }
        st.writer.files_opened = snap.files_opened;
        st.writer.header_written = snap.header_written;
        st.writer.part_num = snap.part_num;
        st.writer.collision_idx = snap.collision_idx;
        st.writer.cx_path = snap.cx_path;
        st.writer.legacy_path = snap.legacy_path;
        st.writer.cx_bytes = snap.cx_bytes;
        st.writer.legacy_bytes = snap.legacy_bytes;
        if snap.ending && st.writer.pending.is_empty() {
            st.writer.active = false;
            st.writer.ending = false;
        }
    }
    written
}

pub fn scan_sessions() -> u64 {
    let logs_dir = resolve_logs_dir();
    let (old_cache, prev_hits) = {
        let st = CHATLOG_STATE.lock();
        let mut hits = BTreeMap::new();
        for c in &st.catalog {
            hits.insert(c.id, c.search_hits);
        }
        (st.header_cache.clone(), hits)
    };

    if logs_dir.is_empty() {
        let mut st = CHATLOG_STATE.lock();
        st.catalog.clear();
        st.catalog_gen = st.catalog_gen.wrapping_add(1);
        return st.catalog_gen;
    }

    let cx_root = join_path(&logs_dir, CX_TREE);
    let legacy_root = join_path(&logs_dir, LEGACY_TREE);
    let cx_files = walk_txt_files(&cx_root);
    let legacy_files = walk_txt_files(&legacy_root);

    let mut cx_rels = BTreeSet::new();
    let mut combined: Vec<(ScannedFile, bool)> = Vec::with_capacity(cx_files.len() + legacy_files.len());
    for f in cx_files {
        cx_rels.insert(f.rel_path.clone());
        combined.push((f, false));
    }
    for f in legacy_files {
        if !cx_rels.contains(&f.rel_path) {
            combined.push((f, true));
        }
    }

    let mut new_cache: BTreeMap<String, CachedHeader> = BTreeMap::new();
    let mut raw_entries: Vec<(ScannedFile, bool, ParsedHeader, u32)> = Vec::with_capacity(combined.len());
    for (f, is_legacy_only) in combined {
        let (hdr, line_count) = if let Some(c) = old_cache.get(&f.full_path)
            && c.mtime_ns == f.mtime_ns
            && c.size_bytes == f.size_bytes
        {
            (c.header.clone(), c.line_count)
        } else {
            let sample = fs_os::read_file_range(&f.full_path, 0, HEADER_PEEK_BYTES).unwrap_or_default();
            let hdr = if is_legacy_only {
                ParsedHeader {
                    is_legacy: true,
                    ..ParsedHeader::default()
                }
            } else {
                parse_cx_header(&sample)
            };
            let lc = estimate_lines(&sample, f.size_bytes, hdr.is_cx);
            (hdr, lc)
        };
        new_cache.insert(
            f.full_path.clone(),
            CachedHeader {
                mtime_ns: f.mtime_ns,
                size_bytes: f.size_bytes,
                header: hdr.clone(),
                line_count,
            },
        );
        raw_entries.push((f, is_legacy_only, hdr, line_count));
    }

    raw_entries.sort_by(|a, b| {
        let ma = a.0.mtime_ns.div_euclid(1_000_000_000);
        let mb = b.0.mtime_ns.div_euclid(1_000_000_000);
        mb.cmp(&ma).then_with(|| b.0.rel_path.cmp(&a.0.rel_path))
    });

    let mut st = CHATLOG_STATE.lock();
    let mut catalog = Vec::with_capacity(raw_entries.len());
    for (f, is_legacy_only, hdr, line_count) in raw_entries {
        let id = if let Some(&existing) = st.id_by_rel.get(&f.rel_path) {
            existing
        } else {
            let next = st.next_session_id;
            st.next_session_id = st.next_session_id.saturating_add(1);
            st.id_by_rel.insert(f.rel_path.clone(), next);
            next
        };
        let label = build_session_label(&f.rel_path, &hdr, is_legacy_only);
        let search_hits = prev_hits.get(&id).copied().unwrap_or(0);
        catalog.push(CatalogEntry {
            id,
            rel_path: f.rel_path,
            full_path: f.full_path,
            is_legacy_only,
            line_count,
            size_bytes: f.size_bytes,
            mtime_sec: f.mtime_ns.div_euclid(1_000_000_000),
            search_hits,
            label,
            server: hdr.server,
            character: hdr.character,
        });
    }
    st.header_cache = new_cache;
    st.catalog = catalog;
    st.catalog_gen = st.catalog_gen.wrapping_add(1);
    if st.query.all_sessions && st.query.regex.is_some() {
        st.all_sessions_cursor = 0;
        st.search_busy = !st.catalog.is_empty();
    }
    st.catalog_gen
}

pub fn sessions_snapshot(cap: usize, str_cap: usize) -> (usize, Vec<ChatLogSessionInfo>, Vec<u8>, usize) {
    let st = CHATLOG_STATE.lock();
    let total = 1 + st.catalog.len();
    let emit = total.min(cap);
    let mut infos = Vec::with_capacity(emit);
    let mut str_buf = Vec::new();
    let mut str_need = 0usize;

    if emit > 0 {
        let (label_off, label_len) = pack_str(&mut str_buf, str_cap, &mut str_need, "Live Session");
        let (server_off, server_len) =
            pack_str(&mut str_buf, str_cap, &mut str_need, &st.live_header.server);
        let (char_off, char_len) =
            pack_str(&mut str_buf, str_cap, &mut str_need, &st.live_header.character);
        let (path_off, path_len) = pack_str(&mut str_buf, str_cap, &mut str_need, "");
        infos.push(ChatLogSessionInfo {
            id: 0,
            is_live: 1,
            is_legacy_only: 0,
            line_count: st.live_lines.len().min(u32::MAX as usize) as u32,
            size_bytes: st.live_bytes.len() as u64,
            mtime_sec: stamp_to_unix_sec(&st.writer.start_stamp),
            search_hits: st.live_search_hits,
            label_off,
            label_len,
            server_off,
            server_len,
            char_off,
            char_len,
            path_off,
            path_len,
        });
    }

    for entry in st.catalog.iter().take(emit.saturating_sub(1)) {
        let (label_off, label_len) = pack_str(&mut str_buf, str_cap, &mut str_need, &entry.label);
        let (server_off, server_len) = pack_str(&mut str_buf, str_cap, &mut str_need, &entry.server);
        let (char_off, char_len) =
            pack_str(&mut str_buf, str_cap, &mut str_need, &entry.character);
        let (path_off, path_len) = pack_str(&mut str_buf, str_cap, &mut str_need, &entry.rel_path);
        infos.push(ChatLogSessionInfo {
            id: entry.id,
            is_live: 0,
            is_legacy_only: u8::from(entry.is_legacy_only),
            line_count: entry.line_count,
            size_bytes: entry.size_bytes,
            mtime_sec: entry.mtime_sec,
            search_hits: entry.search_hits,
            label_off,
            label_len,
            server_off,
            server_len,
            char_off,
            char_len,
            path_off,
            path_len,
        });
    }

    (total, infos, str_buf, str_need)
}

pub fn open_session(session_id: u64) -> u64 {
    if session_id == 0 {
        let mut st = CHATLOG_STATE.lock();
        st.active_session_id = 0;
        st.active_header = st.live_header.clone();
        st.active_bytes = None;
        st.active_lines = None;
        st.active_speakers = st.live_speakers.iter().cloned().collect();
        st.active_live_gen = u64::MAX;
        st.view_rows.clear();
        st.match_rows.clear();
        st.session_gen = st.session_gen.wrapping_add(1);
        st.search_pending = true;
        st.search_busy = true;
        return st.session_gen;
    }

    let path = {
        let st = CHATLOG_STATE.lock();
        let Some(entry) = st.catalog.iter().find(|e| e.id == session_id) else {
            return st.session_gen;
        };
        entry.full_path.clone()
    };

    let bytes = fs_os::read_file_bytes(&path, OPEN_FILE_CAP).unwrap_or_default();
    let (hdr, lines) = parse_log_buffer(&bytes);
    let speakers = collect_unique_speakers(&bytes, &lines);
    let line_count = lines.len().min(u32::MAX as usize) as u32;

    let mut st = CHATLOG_STATE.lock();
    if let Some(entry) = st.catalog.iter_mut().find(|e| e.id == session_id) {
        entry.line_count = line_count;
    }
    st.active_session_id = session_id;
    st.active_header = hdr;
    st.active_bytes = Some(Arc::new(bytes));
    st.active_lines = Some(Arc::new(lines));
    st.active_speakers = speakers;
    st.view_rows.clear();
    st.match_rows.clear();
    st.session_gen = st.session_gen.wrapping_add(1);
    st.search_pending = true;
    st.search_busy = true;
    st.session_gen
}

pub fn speakers_snapshot(cap: usize, str_cap: usize) -> (usize, Vec<u32>, Vec<u32>, Vec<u8>, usize) {
    let st = CHATLOG_STATE.lock();
    let list_vec: Vec<String>;
    let speakers: &[String] = if st.active_session_id == 0 {
        list_vec = st.live_speakers.iter().cloned().collect();
        &list_vec
    } else {
        &st.active_speakers
    };
    let total = speakers.len();
    let emit = total.min(cap);
    let mut offs = Vec::with_capacity(emit);
    let mut lens = Vec::with_capacity(emit);
    let mut str_buf = Vec::new();
    let mut str_need = 0usize;

    for spk in speakers.iter().take(emit) {
        let (off, len) = pack_str(&mut str_buf, str_cap, &mut str_need, spk);
        offs.push(off);
        lens.push(len);
    }
    for spk in speakers.iter().skip(emit) {
        str_need = str_need.saturating_add(spk.len());
    }
    (total, offs, lens, str_buf, str_need)
}

#[allow(clippy::too_many_arguments)]
pub fn set_query(
    query: &str,
    channel_mask: u32,
    include_area: bool,
    speaker: &str,
    case_sensitive: bool,
    is_regex: bool,
    filter_mode: bool,
    context_lines: u8,
    all_sessions: bool,
) -> (u64, Option<String>) {
    let compiled_re = if query.is_empty() {
        None
    } else {
        let pat = if is_regex {
            if case_sensitive {
                String::from(query)
            } else {
                format!("(?i){query}")
            }
        } else if case_sensitive {
            format!("(?s){}", regex::escape(query))
        } else {
            format!("(?is){}", regex::escape(query))
        };
        match RegexBuilder::new(&pat).size_limit(REGEX_SIZE_LIMIT).build() {
            Ok(re) => Some(re),
            Err(err) => {
                let st = CHATLOG_STATE.lock();
                return (st.query_gen, Some(regex_err_reason(&err)));
            }
        }
    };

    let mut st = CHATLOG_STATE.lock();
    st.query = CompiledQuery {
        regex: compiled_re,
        channel_mask,
        include_area,
        speaker: String::from(speaker),
        filter_mode,
        context_lines,
        all_sessions,
    };
    st.query_gen = st.query_gen.wrapping_add(1);
    st.search_pending = true;
    st.search_busy = true;
    st.all_sessions_cursor = 0;
    if all_sessions {
        st.live_search_hits = 0;
        for c in &mut st.catalog {
            c.search_hits = 0;
        }
    }
    (st.query_gen, None)
}

pub fn run_search_step() -> u64 {
    enum StepWork {
        Active {
            query_gen: u64,
            session_gen: u64,
            session_id: u64,
            live_gen: u64,
            bytes: Arc<Vec<u8>>,
            lines: Arc<Vec<ParsedLine>>,
            query: CompiledQuery,
        },
        ArchiveFile {
            query_gen: u64,
            cat_idx: usize,
            cat_id: u64,
            path: String,
            query: CompiledQuery,
        },
    }

    let work = {
        let mut st = CHATLOG_STATE.lock();
        let need_active = st.search_pending
            || (st.active_session_id == 0 && st.active_live_gen != st.live_gen);
        if need_active {
            let (bytes, lines) = if st.active_session_id == 0 {
                (
                    Arc::new(st.live_bytes.clone()),
                    Arc::new(st.live_lines.clone()),
                )
            } else {
                (
                    st.active_bytes.clone().unwrap_or_else(|| Arc::new(Vec::new())),
                    st.active_lines.clone().unwrap_or_else(|| Arc::new(Vec::new())),
                )
            };
            StepWork::Active {
                query_gen: st.query_gen,
                session_gen: st.session_gen,
                session_id: st.active_session_id,
                live_gen: st.live_gen,
                bytes,
                lines,
                query: st.query.clone(),
            }
        } else if st.query.all_sessions
            && st.query.regex.is_some()
            && st.all_sessions_cursor < st.catalog.len()
        {
            let idx = st.all_sessions_cursor;
            let entry = &st.catalog[idx];
            StepWork::ArchiveFile {
                query_gen: st.query_gen,
                cat_idx: idx,
                cat_id: entry.id,
                path: entry.full_path.clone(),
                query: st.query.clone(),
            }
        } else {
            st.search_busy = false;
            return st.search_gen;
        }
    };

    match work {
        StepWork::Active {
            query_gen,
            session_gen,
            session_id,
            live_gen,
            bytes,
            lines,
            query,
        } => {
            let mut view_rows = Vec::new();
            let mut match_rows = Vec::new();

            if let Some(re) = &query.regex {
                if query.filter_mode {
                    let mut eligible: Vec<u32> = Vec::new();
                    let mut matched_pos: Vec<u32> = Vec::new();
                    let mut hl_by_line: BTreeMap<u32, (u32, u32)> = BTreeMap::new();
                    for (i, line) in lines.iter().enumerate() {
                        if !line_passes_meta(line, &bytes, &query) {
                            continue;
                        }
                        let elig_idx = eligible.len() as u32;
                        let line_idx = i as u32;
                        eligible.push(line_idx);
                        let msg = extract_message_text(&bytes, line);
                        if let Some(m) = re.find(&msg) {
                            let hl_start = msg[..m.start()].encode_utf16().count() as u32;
                            let hl_len = msg[m.start()..m.end()].encode_utf16().count() as u32;
                            matched_pos.push(elig_idx);
                            hl_by_line.insert(line_idx, (hl_start, hl_len));
                        }
                    }
                    let ctx_rows =
                        build_context_rows(eligible.len() as u32, &matched_pos, query.context_lines);
                    view_rows.reserve(ctx_rows.len());
                    for cr in ctx_rows {
                        if cr.is_divider {
                            view_rows.push(ViewEntry {
                                line_index: u32::MAX,
                                channel: 0,
                                flags: ROW_FLAG_DIVIDER,
                                hour: 0,
                                minute: 0,
                                second: 0,
                                hl_start: 0,
                                hl_len: 0,
                            });
                            continue;
                        }
                        let li = eligible[cr.line_index as usize];
                        let line = &lines[li as usize];
                        let mut flags = 0u8;
                        if cr.is_match {
                            flags |= ROW_FLAG_MATCH;
                            match_rows.push(view_rows.len() as u32);
                        }
                        if cr.is_context {
                            flags |= ROW_FLAG_CONTEXT;
                        }
                        if (line.channel & CH_AREA) != 0 {
                            flags |= ROW_FLAG_AREA;
                        }
                        let (hl_start, hl_len) =
                            hl_by_line.get(&li).copied().unwrap_or((0, 0));
                        view_rows.push(ViewEntry {
                            line_index: li,
                            channel: line.channel,
                            flags,
                            hour: line.hour,
                            minute: line.minute,
                            second: line.second,
                            hl_start,
                            hl_len,
                        });
                    }
                } else {
                    for (i, line) in lines.iter().enumerate() {
                        if !line_passes_meta(line, &bytes, &query) {
                            continue;
                        }
                        let msg = extract_message_text(&bytes, line);
                        let mut flags = 0u8;
                        if (line.channel & CH_AREA) != 0 {
                            flags |= ROW_FLAG_AREA;
                        }
                        let (hl_start, hl_len) = if let Some(m) = re.find(&msg) {
                            flags |= ROW_FLAG_MATCH;
                            match_rows.push(view_rows.len() as u32);
                            (
                                msg[..m.start()].encode_utf16().count() as u32,
                                msg[m.start()..m.end()].encode_utf16().count() as u32,
                            )
                        } else {
                            (0, 0)
                        };
                        view_rows.push(ViewEntry {
                            line_index: i as u32,
                            channel: line.channel,
                            flags,
                            hour: line.hour,
                            minute: line.minute,
                            second: line.second,
                            hl_start,
                            hl_len,
                        });
                    }
                }
            } else {
                for (i, line) in lines.iter().enumerate() {
                    if !line_passes_meta(line, &bytes, &query) {
                        continue;
                    }
                    let flags = if (line.channel & CH_AREA) != 0 {
                        ROW_FLAG_AREA
                    } else {
                        0
                    };
                    view_rows.push(ViewEntry {
                        line_index: i as u32,
                        channel: line.channel,
                        flags,
                        hour: line.hour,
                        minute: line.minute,
                        second: line.second,
                        hl_start: 0,
                        hl_len: 0,
                    });
                }
            }

            let mut st = CHATLOG_STATE.lock();
            if st.query_gen != query_gen || st.session_gen != session_gen {
                return st.search_gen;
            }
            let hits = match_rows.len().min(u32::MAX as usize) as u32;
            st.view_rows = view_rows;
            st.match_rows = match_rows;
            st.search_pending = false;
            if session_id == 0 {
                st.active_live_gen = live_gen;
                st.live_search_hits = hits;
            } else if let Some(entry) = st.catalog.iter_mut().find(|e| e.id == session_id) {
                entry.search_hits = hits;
            }
            st.search_gen = st.search_gen.wrapping_add(1);
            st.search_busy = st.query.all_sessions
                && st.query.regex.is_some()
                && st.all_sessions_cursor < st.catalog.len();
            st.search_gen
        }
        StepWork::ArchiveFile {
            query_gen,
            cat_idx,
            cat_id,
            path,
            query,
        } => {
            let mut hits = 0u32;
            if let Some(re) = &query.regex
                && let Some(bytes) = fs_os::read_file_bytes(&path, OPEN_FILE_CAP)
            {
                let (_, lines) = parse_log_buffer(&bytes);
                for line in &lines {
                    if !line_passes_meta(line, &bytes, &query) {
                        continue;
                    }
                    let msg = extract_message_text(&bytes, line);
                    if re.is_match(&msg) {
                        hits = hits.saturating_add(1);
                    }
                }
            }
            let mut st = CHATLOG_STATE.lock();
            if st.query_gen != query_gen {
                return st.search_gen;
            }
            if let Some(entry) = st.catalog.iter_mut().find(|e| e.id == cat_id) {
                entry.search_hits = hits;
            }
            if st.all_sessions_cursor == cat_idx {
                st.all_sessions_cursor = cat_idx + 1;
            }
            st.search_gen = st.search_gen.wrapping_add(1);
            if st.all_sessions_cursor >= st.catalog.len() {
                st.search_busy = false;
            }
            st.search_gen
        }
    }
}

pub fn view_meta() -> (u32, u32, u64, u64, u8) {
    let st = CHATLOG_STATE.lock();
    (
        st.view_rows.len().min(u32::MAX as usize) as u32,
        st.match_rows.len().min(u32::MAX as usize) as u32,
        st.live_gen,
        st.search_gen,
        u8::from(st.search_busy || st.search_pending),
    )
}

pub fn view_rows(
    start: u32,
    count: u32,
    str_cap: usize,
) -> (Vec<ChatLogViewRow>, Vec<u8>, usize) {
    let st = CHATLOG_STATE.lock();
    let s = start as usize;
    if s >= st.view_rows.len() || count == 0 {
        return (Vec::new(), Vec::new(), 0);
    }
    let end = s.saturating_add(count as usize).min(st.view_rows.len());
    let (buf, lines): (&[u8], &[ParsedLine]) = if st.active_session_id == 0 {
        (&st.live_bytes, &st.live_lines)
    } else {
        (
            st.active_bytes.as_deref().map(Vec::as_slice).unwrap_or(&[]),
            st.active_lines.as_deref().map(Vec::as_slice).unwrap_or(&[]),
        )
    };

    let mut out_rows = Vec::with_capacity(end - s);
    let mut out_str = Vec::new();
    let mut str_need = 0usize;

    for vr in &st.view_rows[s..end] {
        if (vr.flags & ROW_FLAG_DIVIDER) != 0 || vr.line_index == u32::MAX {
            out_rows.push(ChatLogViewRow {
                line_index: u32::MAX,
                channel: 0,
                flags: ROW_FLAG_DIVIDER,
                hour: 0,
                minute: 0,
                second: 0,
                text_off: 0,
                text_len: 0,
                speaker_off: 0,
                speaker_len: 0,
                portrait_off: 0,
                portrait_len: 0,
                hl_start: 0,
                hl_len: 0,
            });
            continue;
        }
        let Some(line) = lines.get(vr.line_index as usize) else {
            continue;
        };
        let text = extract_message_text(buf, line);
        let spk = speaker_slice(buf, line);
        let po = portrait_slice(buf, line);
        let (text_off, text_len) = pack_str(&mut out_str, str_cap, &mut str_need, &text);
        let (speaker_off, speaker_len) = pack_str(&mut out_str, str_cap, &mut str_need, &spk);
        let (portrait_off, portrait_len) = pack_str(&mut out_str, str_cap, &mut str_need, &po);
        out_rows.push(ChatLogViewRow {
            line_index: vr.line_index,
            channel: vr.channel,
            flags: vr.flags,
            hour: vr.hour,
            minute: vr.minute,
            second: vr.second,
            text_off,
            text_len,
            speaker_off,
            speaker_len,
            portrait_off,
            portrait_len,
            hl_start: vr.hl_start,
            hl_len: vr.hl_len,
        });
    }

    (out_rows, out_str, str_need)
}

pub fn match_row_index(match_ordinal: u32) -> i32 {
    let st = CHATLOG_STATE.lock();
    st.match_rows
        .get(match_ordinal as usize)
        .copied()
        .and_then(|v| i32::try_from(v).ok())
        .unwrap_or(-1)
}

pub fn format_copy(start_row: u32, end_row: u32, legacy_fmt: bool) -> String {
    let st = CHATLOG_STATE.lock();
    if st.view_rows.is_empty() {
        return String::new();
    }
    let s = start_row as usize;
    if s >= st.view_rows.len() {
        return String::new();
    }
    let e = (end_row as usize).min(st.view_rows.len() - 1);
    if e < s {
        return String::new();
    }
    let (buf, lines, hdr): (&[u8], &[ParsedLine], &ParsedHeader) = if st.active_session_id == 0 {
        (&st.live_bytes, &st.live_lines, &st.live_header)
    } else {
        (
            st.active_bytes.as_deref().map(Vec::as_slice).unwrap_or(&[]),
            st.active_lines.as_deref().map(Vec::as_slice).unwrap_or(&[]),
            &st.active_header,
        )
    };
    let is_legacy_source = hdr.is_legacy && !hdr.is_cx;
    let wday = weekday_from_ymd(hdr.year, hdr.month, hdr.day);

    let mut out = String::new();
    for vr in &st.view_rows[s..=e] {
        if (vr.flags & ROW_FLAG_DIVIDER) != 0 || vr.line_index == u32::MAX {
            continue;
        }
        let Some(line) = lines.get(vr.line_index as usize) else {
            continue;
        };
        if legacy_fmt {
            if (line.channel & CH_AREA) != 0 {
                continue;
            }
            if is_legacy_source {
                let raw = raw_line_slice(buf, line);
                out.push_str(&String::from_utf8_lossy(raw));
                out.push('\n');
            } else {
                let text = extract_message_text(buf, line);
                let stamp = Stamp {
                    year: hdr.year,
                    month: hdr.month.clamp(1, 12),
                    day: hdr.day.clamp(1, 31),
                    weekday: wday,
                    hour: line.hour,
                    minute: line.minute,
                    second: line.second,
                    tz_offset_min: 0,
                };
                out.push_str(&format_legacy_line(&stamp, &text));
            }
        } else if !is_legacy_source {
            let raw = raw_line_slice(buf, line);
            if line.portrait_len > 0
                && line.portrait_start >= line.byte_start.saturating_add(2)
            {
                let p_rel_start = (line.portrait_start - 2 - line.byte_start) as usize;
                let mut p_rel_end = p_rel_start
                    .saturating_add(2)
                    .saturating_add(line.portrait_len as usize)
                    .saturating_add(1);
                if p_rel_end < raw.len() && raw[p_rel_end] == b' ' {
                    p_rel_end += 1;
                }
                if p_rel_start < raw.len() && p_rel_end <= raw.len() {
                    out.push_str(&String::from_utf8_lossy(&raw[..p_rel_start]));
                    out.push_str(&String::from_utf8_lossy(&raw[p_rel_end..]));
                    out.push('\n');
                    continue;
                }
            }
            out.push_str(&String::from_utf8_lossy(raw));
            out.push('\n');
        } else {
            let text = extract_message_text(buf, line);
            let stamp = Stamp {
                year: hdr.year,
                month: hdr.month,
                day: hdr.day,
                weekday: wday,
                hour: line.hour,
                minute: line.minute,
                second: line.second,
                tz_offset_min: 0,
            };
            let tag = channel_tag(line.channel, "", "", false);
            out.push_str(&format!("[{}] [{tag}] {text}\n", format_hms(&stamp)));
        }
    }
    out
}

pub fn export_snippet(
    start_row: u32,
    end_row: u32,
    legacy_fmt: bool,
    stamp: ChatLogStamp,
) -> Option<String> {
    let logs_dir = resolve_logs_dir();
    if logs_dir.is_empty() {
        return None;
    }
    let content = format_copy(start_row, end_row, legacy_fmt);
    let exports_dir = join_path(&logs_dir, "chat/exports");
    if !fs_os::create_dir_all(&exports_dir) {
        return None;
    }
    let base = format!(
        "snippet_{:04}-{:02}-{:02}_{:02}{:02}{:02}",
        stamp.year,
        stamp.month.clamp(1, 12),
        stamp.day.clamp(1, 31),
        stamp.hour.min(23),
        stamp.minute.min(59),
        stamp.second.min(59),
    );
    for idx in 1..=MAX_COLLISION_IDX {
        let name = if idx == 1 {
            format!("{base}.txt")
        } else {
            format!("{base}_{idx}.txt")
        };
        let path = join_path(&exports_dir, &name);
        match fs_os::create_file_private_new(&path, content.as_bytes()) {
            Ok(()) => return Some(path),
            Err(e) if is_exists_err(e) => continue,
            Err(_) => return None,
        }
    }
    None
}

pub fn reset_for_test() {
    let mut st = CHATLOG_STATE.lock();
    *st = ChatLogHostState::new();
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;
    use cx_core::services::chatlog::CH_TALK;

    static TEST_LOCK: SpinMutex<()> = SpinMutex::new(());

    fn str_span(buf: &[u8], off: u32, len: u32) -> &str {
        core::str::from_utf8(&buf[off as usize..(off + len) as usize]).unwrap()
    }

    #[test]
    fn a_session_label_is_cut_where_a_character_ends() {
        let label = |session: &str| {
            let hdr = ParsedHeader { session: String::from(session), is_cx: true, ..ParsedHeader::default() };
            build_session_label("a.txt", &hdr, false)
        };
        assert_eq!(label("2026-12-24 20:15:33"), "2026-12-24 20:15");
        assert_eq!(label("2026-12-24 20:1\u{17C}\u{17C}"), "2026-12-24 20:1", "the 16th byte is inside a character");
        assert_eq!(label("\u{17C}"), "\u{17C}");
    }

    #[test]
    fn live_in_memory_search_portrait_and_copy() {
        let _g = TEST_LOCK.lock();
        reset_for_test();
        configure(
            "",
            "",
            ChatLogConfig {
                enabled: 1,
                layout: LogLayout::Server as u8,
                split: LogSplit::Session as u8,
                combat: 1,
                areas: 1,
                max_mb: 512,
                keep_days: 0,
                max_total_mb: 0,
            },
        );
        let s = Stamp {
            year: 2026,
            month: 12,
            day: 19,
            weekday: weekday_from_ymd(2026, 12, 19),
            hour: 13,
            minute: 0,
            second: 0,
            tz_offset_min: 0,
        };
        session_begin("TestRealm", "Lyra", s);
        push_area("Market Square", s);
        let msg = "Lyra: café — tavern";
        push_line(CH_TALK, msg, "Lyra", "", true, "po_el_f_03_t", s);
        push_line(CH_TALK, "Bram: quiet night", "Bram", "", false, "", s);

        let (spk_total, offs, lens, spk_buf, _) = speakers_snapshot(8, 256);
        assert_eq!(spk_total, 2);
        let spks: Vec<&str> = (0..2).map(|i| str_span(&spk_buf, offs[i], lens[i])).collect();
        assert_eq!(spks, vec!["Bram", "Lyra"]);

        let (_, err) = set_query("tavern", u32::MAX, true, "Lyra", false, false, true, 0, false);
        assert!(err.is_none());
        let _ = run_search_step();
        let (rc, mc, _, _, busy) = view_meta();
        assert_eq!(busy, 0);
        assert_eq!((rc, mc), (1, 1));
        assert_eq!(match_row_index(0), 0);

        let (rows, rbuf, _) = view_rows(0, 4, 2048);
        assert_eq!(rows.len(), 1);
        assert_eq!(str_span(&rbuf, rows[0].portrait_off, rows[0].portrait_len), "po_el_f_03_t");
        let text = str_span(&rbuf, rows[0].text_off, rows[0].text_len);
        assert_eq!(text, msg);
        let u16_units: Vec<u16> = text.encode_utf16().collect();
        let hs = rows[0].hl_start as usize;
        let hl = rows[0].hl_len as usize;
        assert_eq!(String::from_utf16(&u16_units[hs..hs + hl]).unwrap(), "tavern");

        let plain = format_copy(0, 0, false);
        assert!(!plain.contains("[@"));
        assert!(plain.contains("café — tavern"));
        let legacy = format_copy(0, 0, true);
        assert!(legacy.contains("[CHAT WINDOW TEXT] [Sat Dec 19 13:00:00] Lyra: café — tavern\n"));
        reset_for_test();
    }

    #[cfg(not(miri))]
    mod fs_tests {
    use super::super::*;
    use super::TEST_LOCK;
    use alloc::vec;
    use cx_core::services::chatlog::{CH_DM, CH_TALK, CH_TELL};
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(tag: &str) -> Self {
            let n = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
            let pid = std::process::id();
            let p = std::env::temp_dir().join(format!("cx_chatlog_test_{tag}_{pid}_{n}"));
            let _ = std::fs::remove_dir_all(&p);
            std::fs::create_dir_all(&p).unwrap();
            Self(p)
        }

        fn path_str(&self) -> String {
            self.0.to_string_lossy().into_owned()
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn base_cfg() -> ChatLogConfig {
        ChatLogConfig {
            enabled: 1,
            layout: LogLayout::Server as u8,
            split: LogSplit::Session as u8,
            combat: 1,
            areas: 1,
            max_mb: 512,
            keep_days: 0,
            max_total_mb: 0,
        }
    }

    fn stamp(day: u8, hour: u8, minute: u8, second: u8) -> ChatLogStamp {
        Stamp {
            year: 2026,
            month: 12,
            day,
            weekday: weekday_from_ymd(2026, 12, day),
            hour,
            minute,
            second,
            tz_offset_min: 0,
        }
    }

    fn run_all_search_steps() {
        for _ in 0..1000 {
            let _ = run_search_step();
            if view_meta().4 == 0 {
                return;
            }
        }
        panic!("search did not finish");
    }

    fn str_span(buf: &[u8], off: u32, len: u32) -> &str {
        core::str::from_utf8(&buf[off as usize..(off + len) as usize]).unwrap()
    }

    #[test]
    fn dual_cx_and_legacy_output_and_filtering() {
        let _g = TEST_LOCK.lock();
        reset_for_test();
        let tmp = TempDir::new("dual");
        let mut cfg = base_cfg();
        cfg.combat = 0;
        configure(&tmp.path_str(), "", cfg);

        let s = stamp(19, 14, 30, 5);
        session_begin("My Server", "Hero", s);
        push_line(
            CH_TALK,
            "<cRGB>Alice: Hello!</c>",
            "Alice",
            "",
            false,
            "po_hu_f_01_t",
            s,
        );
        push_line(CH_COMBAT, "Hero attacks Goblin", "", "", false, "", s);
        push_line(CH_FEEDBACK, "Experience Gained: 100", "", "", false, "", s);
        push_area("Market Square", s);
        push_line(CH_TELL | CH_DM, "Psst", "DM Bob", "", false, "", s);
        session_end(s);
        let written = flush_tick(true);
        assert_eq!(written, 3); // combat + feedback skipped

        let cx_path = tmp.0.join("chat/cx/My_Server/2026-12-19_1430_Hero.txt");
        let leg_path = tmp.0.join("chat/legacy/My_Server/2026-12-19_1430_Hero.txt");
        let cx = std::fs::read_to_string(&cx_path).unwrap();
        let leg = std::fs::read_to_string(&leg_path).unwrap();

        assert!(cx.starts_with("# NWNCX:EE Chat Log\n"));
        assert!(cx.contains("[14:30:05] [Talk] [@po_hu_f_01_t] Alice: Hello!\n"));
        assert!(cx.contains("[14:30:05] [Area] Market Square\n"));
        assert!(cx.contains("[14:30:05] [DM Tell <- DM Bob] Psst\n"));
        assert!(!cx.contains("attacks"));
        assert!(!cx.contains("Experience"));

        // Legacy has NO `#` header, NO `[Area]`, NO portrait token, and color tokens stripped.
        assert!(!leg.contains('#'));
        assert!(!leg.contains("[Area]"));
        assert!(!leg.contains("[@"));
        assert!(!leg.contains("<cRGB>"));
        assert!(leg.contains("[CHAT WINDOW TEXT] [Sat Dec 19 14:30:05] Alice: Hello!\n"));
        assert!(leg.contains("[CHAT WINDOW TEXT] [Sat Dec 19 14:30:05] Psst\n"));
    }

    #[test]
    fn empty_session_creates_no_files() {
        let _g = TEST_LOCK.lock();
        reset_for_test();
        let tmp = TempDir::new("empty");
        configure(&tmp.path_str(), "", base_cfg());
        let s = stamp(19, 10, 0, 0);
        session_begin("Srv", "Hero", s);
        session_end(s);
        assert_eq!(flush_tick(true), 0);
        assert!(!tmp.0.join("chat/cx").exists());
        assert!(!tmp.0.join("chat/legacy").exists());
    }

    #[test]
    fn deferred_identity_waits_for_character_name() {
        let _g = TEST_LOCK.lock();
        reset_for_test();
        let tmp = TempDir::new("defer");
        configure(&tmp.path_str(), "", base_cfg());

        let s = stamp(19, 12, 0, 0);
        session_begin("TestRealm", "", s);
        push_line(CH_TALK, "Bob: hi", "Bob", "", false, "", s);
        // Non-forced flush waits for character identity.
        assert_eq!(flush_tick(false), 0);
        assert!(!tmp.0.join("chat/cx").exists());

        session_identity("TestRealm", "Valen");
        assert_eq!(flush_tick(false), 1);
        assert!(tmp.0.join("chat/cx/TestRealm/2026-12-19_1200_Valen.txt").exists());
        assert!(tmp.0.join("chat/legacy/TestRealm/2026-12-19_1200_Valen.txt").exists());
    }

    #[test]
    fn multi_client_collision_gets_suffix_one() {
        let _g = TEST_LOCK.lock();
        reset_for_test();
        let tmp = TempDir::new("collide");
        configure(&tmp.path_str(), "", base_cfg());

        let s = stamp(19, 15, 0, 0);
        session_begin("Srv", "Hero", s);
        push_line(CH_TALK, "one", "", "", false, "", s);
        session_end(s);
        flush_tick(true);

        session_begin("Srv", "Hero", s);
        push_line(CH_TALK, "two", "", "", false, "", s);
        session_end(s);
        flush_tick(true);

        assert!(tmp.0.join("chat/cx/Srv/2026-12-19_1500_Hero.txt").exists());
        assert!(tmp.0.join("chat/cx/Srv/2026-12-19_1500_Hero_1.txt").exists());
        assert!(tmp.0.join("chat/legacy/Srv/2026-12-19_1500_Hero_1.txt").exists());
    }

    #[test]
    fn size_rollover_rolls_cx_and_legacy_together() {
        let _g = TEST_LOCK.lock();
        reset_for_test();
        let tmp = TempDir::new("roll");
        let mut cfg = base_cfg();
        cfg.max_mb = 1;
        configure(&tmp.path_str(), "", cfg);

        let s = stamp(19, 16, 0, 0);
        session_begin("Srv", "Hero", s);
        // Each line is ~500 KiB so the 3rd line pushes past 1 MiB.
        let big = "x".repeat(500 * 1024);
        push_line(CH_TALK, &big, "", "", false, "", s);
        push_line(CH_TALK, &big, "", "", false, "", s);
        push_line(CH_TALK, &big, "", "", false, "", s);
        session_end(s);
        assert_eq!(flush_tick(true), 3);

        assert!(tmp.0.join("chat/cx/Srv/2026-12-19_1600_Hero.txt").exists());
        assert!(tmp.0.join("chat/cx/Srv/2026-12-19_1600_Hero_part2.txt").exists());
        assert!(tmp.0.join("chat/legacy/Srv/2026-12-19_1600_Hero.txt").exists());
        assert!(tmp.0.join("chat/legacy/Srv/2026-12-19_1600_Hero_part2.txt").exists());
    }

    #[test]
    fn a_rename_during_a_session_keeps_one_file() {
        let _g = TEST_LOCK.lock();
        reset_for_test();
        let tmp = TempDir::new("rename");
        configure(&tmp.path_str(), "", base_cfg());

        let s = stamp(19, 17, 0, 0);
        session_begin("Srv", "Hero", s);
        push_line(CH_TALK, "one", "", "", false, "", s);
        flush_tick(true);
        session_identity("Srv", "Hero [wounded]");
        push_line(CH_TALK, "two", "", "", false, "", s);
        session_end(s);
        flush_tick(true);

        let dir = tmp.0.join("chat/cx/Srv");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        let text = std::fs::read_to_string(dir.join("2026-12-19_1700_Hero.txt")).unwrap();
        assert!(text.contains("[Talk] one\n") && text.contains("[Talk] two\n"));
    }

    #[test]
    fn one_daily_file_holds_every_character() {
        let _g = TEST_LOCK.lock();
        reset_for_test();
        let tmp = TempDir::new("daily_all");
        let mut cfg = base_cfg();
        cfg.split = LogSplit::DailyAll as u8;
        cfg.layout = LogLayout::ServerChar as u8;
        configure(&tmp.path_str(), "", cfg);

        for (hour, who) in [(10, "Hero"), (11, "Hero, resting"), (12, "Bard")] {
            let s = stamp(19, hour, 0, 0);
            session_begin("Srv", who, s);
            push_line(CH_TALK, who, "", "", false, "", s);
            session_end(s);
            flush_tick(true);
        }
        let dir = tmp.0.join("chat/cx/Srv");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        let text = std::fs::read_to_string(dir.join("2026-12-19.txt")).unwrap();
        for line in [
            "# --- Session resumed 2026-12-19 10:00:00 as Hero ---\n",
            "# --- Session resumed 2026-12-19 11:00:00 as Hero, resting ---\n",
            "# --- Session resumed 2026-12-19 12:00:00 as Bard ---\n",
        ] {
            assert!(text.contains(line), "{text}");
        }
        let _ = scan_sessions();
        let (_, infos, sbuf, _) = sessions_snapshot(8, 1024);
        assert_eq!(infos.len(), 2);
        assert_eq!(infos[1].line_count, 3);
        assert_eq!(str_span(&sbuf, infos[1].char_off, infos[1].char_len), "");
    }

    #[test]
    fn a_custom_folder_takes_over_mid_session_and_is_what_the_browser_reads() {
        let _g = TEST_LOCK.lock();
        reset_for_test();
        let (tmp, other) = (TempDir::new("dir_default"), TempDir::new("dir_custom"));
        configure(&tmp.path_str(), "", base_cfg());
        assert_eq!(custom_dir_state(), CUSTOM_DIR_UNSET);
        assert_eq!(copy_existing_logs(), None);

        let s = stamp(19, 18, 0, 0);
        session_begin("Srv", "Hero", s);
        push_line(CH_TALK, "before", "", "", false, "", s);
        flush_tick(true);
        configure(&tmp.path_str(), &other.path_str(), base_cfg());
        assert_eq!(custom_dir_state(), CUSTOM_DIR_READY);
        push_line(CH_TALK, "after", "", "", false, "", s);
        flush_tick(true);
        push_line(CH_TALK, "later", "", "", false, "", s);
        session_end(s);
        flush_tick(true);

        let first = "chat/cx/Srv/2026-12-19_1800_Hero.txt";
        let second = "chat/cx/Srv/2026-12-19_1800_Hero_part2.txt";
        assert!(std::fs::read_to_string(tmp.0.join(first)).unwrap().contains("before"));
        assert!(!tmp.0.join(second).exists());
        let moved = std::fs::read_to_string(other.0.join(second)).unwrap();
        assert!(moved.contains("after") && moved.contains("later"));

        let _ = scan_sessions();
        let (total, infos, sbuf, _) = sessions_snapshot(8, 1024);
        assert_eq!(total, 2);
        assert_eq!(
            str_span(&sbuf, infos[1].path_off, infos[1].path_len),
            "Srv/2026-12-19_1800_Hero_part2.txt"
        );

        // The copy brings the first half over, in both trees, and leaves the original.
        let done = copy_existing_logs().unwrap();
        assert_eq!(done, ChatLogCopyResult { copied: 2, already_there: 0, failed: 0 });
        assert!(other.0.join(first).exists() && tmp.0.join(first).exists());
        assert!(other.0.join("chat/legacy/Srv/2026-12-19_1800_Hero.txt").exists());
        let probes = std::fs::read_dir(other.0.join("chat")).unwrap();
        assert!(probes.flatten().all(|e| !e.file_name().to_string_lossy().starts_with(".cx-write-test")));

        // Appended to since, a copy is still a copy; a different log of the same name is kept beside it.
        std::fs::OpenOptions::new().append(true).open(other.0.join(first)).map(|mut f| {
            use std::io::Write;
            f.write_all(b"more\n").unwrap();
        }).unwrap();
        let again = copy_existing_logs().unwrap();
        assert_eq!(again, ChatLogCopyResult { copied: 0, already_there: 2, failed: 0 });
        std::fs::write(other.0.join(first), "someone else's").unwrap();
        assert_eq!(copy_existing_logs().unwrap().copied, 2);
        assert!(other.0.join("chat/cx/Srv/2026-12-19_1800_Hero_copy1.txt").exists());
        assert_eq!(std::fs::read_to_string(other.0.join(first)).unwrap(), "someone else's");
    }

    #[test]
    fn an_unusable_custom_folder_falls_back_and_comes_back_at_the_next_login() {
        let _g = TEST_LOCK.lock();
        reset_for_test();
        let (tmp, other) = (TempDir::new("fall_default"), TempDir::new("fall_custom"));
        configure(&tmp.path_str(), "logs/relative", base_cfg());
        assert_eq!(custom_dir_state(), CUSTOM_DIR_NOT_ABSOLUTE);

        // A file where the folder should be: it can be neither made nor entered.
        let blocked = other.0.join("drive");
        std::fs::write(&blocked, "").unwrap();
        configure(&tmp.path_str(), &blocked.to_string_lossy(), base_cfg());
        assert_eq!(custom_dir_state(), CUSTOM_DIR_UNAVAILABLE);
        assert_eq!(current_logs_dir(), tmp.path_str());
        let s = stamp(19, 19, 0, 0);
        session_begin("Srv", "Hero", s);
        push_line(CH_TALK, "kept", "", "", false, "", s);
        session_end(s);
        flush_tick(true);
        assert!(tmp.0.join("chat/cx/Srv/2026-12-19_1900_Hero.txt").exists());

        std::fs::remove_file(&blocked).unwrap();
        session_begin("Srv", "Hero", s);
        push_line(CH_TALK, "there", "", "", false, "", s);
        flush_tick(true);
        assert!(blocked.join("chat/cx/Srv/2026-12-19_1900_Hero.txt").exists());

        // The drive goes away mid-session, and the session goes on in the game's folder.
        std::fs::remove_dir_all(&blocked).unwrap();
        std::fs::write(&blocked, "").unwrap();
        push_line(CH_TALK, "rescued", "", "", false, "", s);
        flush_tick(true);
        let part2 = tmp.0.join("chat/cx/Srv/2026-12-19_1900_Hero_part2.txt");
        assert!(std::fs::read_to_string(part2).unwrap().contains("rescued"));
        reset_for_test();
    }

    #[test]
    fn retention_prunes_oldest_pair() {
        let _g = TEST_LOCK.lock();
        reset_for_test();
        let tmp = TempDir::new("prune");
        let cx_dir = tmp.0.join("chat/cx/Srv");
        let leg_dir = tmp.0.join("chat/legacy/Srv");
        std::fs::create_dir_all(&cx_dir).unwrap();
        std::fs::create_dir_all(&leg_dir).unwrap();

        let cx_old = cx_dir.join("2026-01-01_1000_Old.txt");
        let leg_old = leg_dir.join("2026-01-01_1000_Old.txt");
        std::fs::write(&cx_old, "# NWNCX:EE Chat Log\n---\n").unwrap();
        std::fs::write(&leg_old, "").unwrap();

        let mut cfg = base_cfg();
        cfg.keep_days = 1;
        configure(&tmp.path_str(), "", cfg);

        // End stamp far in the future so existing file mtime is expired.
        let future = Stamp {
            year: 2030,
            month: 1,
            day: 1,
            weekday: 2,
            hour: 0,
            minute: 0,
            second: 0,
            tz_offset_min: 0,
        };
        session_begin("Srv", "Hero", future);
        session_end(future);
        flush_tick(true);

        assert!(!cx_old.exists());
        assert!(!leg_old.exists());
    }

    #[test]
    fn scan_orphan_legacy_search_regex_context_copy_and_export() {
        let _g = TEST_LOCK.lock();
        reset_for_test();
        let tmp = TempDir::new("browse");
        configure(&tmp.path_str(), "", base_cfg());

        // Write one CX session.
        let s1 = stamp(19, 10, 0, 0);
        session_begin("Srv", "Valen", s1);
        push_line(CH_TALK, "Alice: line zero", "Alice", "", false, "po_hu_f_01_t", s1);
        push_line(CH_TALK, "Bob: needle here", "Bob", "", false, "", s1);
        push_line(CH_TALK, "Alice: line two", "Alice", "", false, "", s1);
        push_line(CH_TALK, "Alice: line three", "Alice", "", false, "", s1);
        push_line(CH_TALK, "Alice: line four", "Alice", "", false, "", s1);
        push_line(CH_TALK, "Bob: second needle", "Bob", "", false, "", s1);
        push_area("Crypt", s1);
        session_end(s1);
        flush_tick(true);

        // Write one orphan legacy file.
        let leg_dir = tmp.0.join("chat/legacy/LegacySrv");
        std::fs::create_dir_all(&leg_dir).unwrap();
        let leg_path = leg_dir.join("old_log.txt");
        std::fs::write(
            &leg_path,
            "[CHAT WINDOW TEXT] [Sat Dec 19 09:00:00] Eve: orphan needle\n",
        )
        .unwrap();

        let _gen = scan_sessions();
        let (total, infos, sbuf, _) = sessions_snapshot(16, 4096);
        assert_eq!(total, 3);
        assert_eq!(infos[0].id, 0);
        assert_eq!(infos[0].is_live, 1);

        let cx_info = infos.iter().find(|i| i.id != 0 && i.is_legacy_only == 0).unwrap();
        assert_eq!(cx_info.line_count, 7);
        let leg_info = infos.iter().find(|i| i.is_legacy_only == 1).unwrap();
        assert_eq!(leg_info.line_count, 1);
        assert_eq!(str_span(&sbuf, leg_info.path_off, leg_info.path_len), "LegacySrv/old_log.txt");

        // Invalid regex returns error without changing query_gen.
        let (qg0, err) = set_query("(unclosed", u32::MAX, true, "", false, true, false, 0, false);
        assert!(err.is_some());
        assert_eq!(qg0, 0);

        // Open CX session, search "needle" with context=1, filter_mode=true, all_sessions=true.
        let _ = open_session(cx_info.id);
        let (spk_total, offs, lens, spk_buf, _) = speakers_snapshot(16, 1024);
        assert_eq!(spk_total, 2);
        let spks: Vec<&str> = (0..2).map(|i| str_span(&spk_buf, offs[i], lens[i])).collect();
        assert_eq!(spks, vec!["Alice", "Bob"]);

        let (qg1, err) = set_query("needle", u32::MAX, true, "", false, false, true, 1, true);
        assert!(err.is_none());
        assert_eq!(qg1, 1);
        run_all_search_steps();

        let (row_count, match_count, _, _, busy) = view_meta();
        assert_eq!(busy, 0);
        assert_eq!(match_count, 2);
        // Expected rows: [0, 1(match), 2, divider, 4, 5(match), 6(area)] = 7
        assert_eq!(row_count, 7);
        assert_eq!(match_row_index(0), 1);
        assert_eq!(match_row_index(1), 5);
        assert_eq!(match_row_index(2), -1);

        let (rows, rbuf, _) = view_rows(0, 10, 4096);
        assert_eq!(rows.len(), 7);
        assert_ne!(rows[3].flags & ROW_FLAG_DIVIDER, 0);
        assert_eq!(rows[3].line_index, u32::MAX);
        assert_eq!(str_span(&rbuf, rows[1].text_off, rows[1].text_len), "Bob: needle here");
        assert_eq!(str_span(&rbuf, rows[1].text_off + rows[1].hl_start, rows[1].hl_len), "needle");

        // Cross-session hit counts updated for orphan legacy session too!
        let (_, infos2, _, _) = sessions_snapshot(16, 4096);
        let leg2 = infos2.iter().find(|i| i.id == leg_info.id).unwrap();
        assert_eq!(leg2.search_hits, 1);
        let cx2 = infos2.iter().find(|i| i.id == cx_info.id).unwrap();
        assert_eq!(cx2.search_hits, 2);

        let plain_copy = format_copy(0, 0, false);
        assert!(!plain_copy.contains("[@po_hu_f_01_t]"));
        assert!(plain_copy.contains("[10:00:00] [Talk] Alice: line zero"));
        assert_eq!(str_span(&rbuf, rows[0].portrait_off, rows[0].portrait_len), "po_hu_f_01_t");

        // Copy legacy skips divider and [Area] row!
        let legacy_copy = format_copy(0, 6, true);
        assert!(!legacy_copy.contains("Crypt"));
        assert!(legacy_copy.contains("[CHAT WINDOW TEXT] [Sat Dec 19 10:00:00] Bob: needle here\n"));

        // Export snippet writes two distinct files on collision.
        let p1 = export_snippet(0, 2, false, s1).unwrap();
        let p2 = export_snippet(0, 2, false, s1).unwrap();
        assert_ne!(p1, p2);
        assert!(p2.ends_with("_2.txt"));
        assert!(std::fs::read_to_string(&p1).unwrap().contains("needle here"));
    }

    #[test]
    fn estimate_lines_excludes_cx_header_and_continuations() {
        let _g = TEST_LOCK.lock();
        reset_for_test();
        let tmp = TempDir::new("cx_line_count");
        configure(&tmp.path_str(), "", base_cfg());

        let s = stamp(19, 12, 0, 0);
        session_begin("Srv", "Lyra", s);
        push_line(CH_TALK, "Lyra: first\nsecond line", "Lyra", "", true, "", s);
        push_line(CH_TALK, "Lyra: third", "Lyra", "", true, "", s);
        session_end(s);
        flush_tick(true);

        let _ = scan_sessions();
        let (_, infos, _, _) = sessions_snapshot(8, 1024);
        let cx_info = infos.iter().find(|i| i.id != 0 && i.is_legacy_only == 0).unwrap();
        assert_eq!(cx_info.line_count, 2);
    }

    #[test]
    fn live_portrait_and_utf16_highlight_offsets() {
        let _g = TEST_LOCK.lock();
        reset_for_test();
        let tmp = TempDir::new("utf16_po");
        configure(&tmp.path_str(), "", base_cfg());

        let s = stamp(19, 13, 0, 0);
        session_begin("Srv", "Lyra", s);
        let msg = "Lyra: café — tavern";
        push_line(CH_TALK, msg, "Lyra", "", true, "po_el_f_03_t", s);
        let _ = set_query("tavern", u32::MAX, true, "", false, false, true, 0, false);
        run_all_search_steps();

        let (rows, rbuf, _) = view_rows(0, 4, 2048);
        assert_eq!(rows.len(), 1);
        assert_eq!(str_span(&rbuf, rows[0].portrait_off, rows[0].portrait_len), "po_el_f_03_t");
        let text = str_span(&rbuf, rows[0].text_off, rows[0].text_len);
        assert_eq!(text, msg);
        let u16_units: Vec<u16> = text.encode_utf16().collect();
        let hs = rows[0].hl_start as usize;
        let hl = rows[0].hl_len as usize;
        assert_eq!(String::from_utf16(&u16_units[hs..hs + hl]).unwrap(), "tavern");
        let copy = format_copy(0, 0, false);
        assert!(!copy.contains("[@"));
    }
    }
}
