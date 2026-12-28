//! Pure-Rust `#![no_std]` + `alloc` formatting, path building, size/retention policy,
//! flat-buffer parsing, and search-context row planning for CX chat logs.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

// ============================================================================
// Channel bit constants (matching CX engine & chat service flags)
// ============================================================================

pub const CH_TALK: u32 = 0x001;
pub const CH_TELL: u32 = 0x002;
pub const CH_SHOUT: u32 = 0x004;
pub const CH_WHISPER: u32 = 0x008;
pub const CH_COMBAT: u32 = 0x010;
pub const CH_SERVER: u32 = 0x020;
pub const CH_PARTY: u32 = 0x040;
pub const CH_FEEDBACK: u32 = 0x080;
pub const CH_DM: u32 = 0x400;
pub const CH_CONSOLE: u32 = 0x1000_0000;
pub const CH_AREA: u32 = 0x8000_0000;

pub const DEFAULT_MAX_MB: u32 = 512;
pub const MAX_CAP_MB: u32 = 512;

const SPEECH_CHANNELS: u32 = CH_TALK | CH_TELL | CH_SHOUT | CH_WHISPER | CH_PARTY | CH_DM;

const WEEKDAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

// ============================================================================
// Shared FFI-friendly types
// ============================================================================

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stamp {
    pub year: i32,
    pub month: u8,
    pub day: u8,
    pub weekday: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
    pub tz_offset_min: i16,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LogLayout {
    Server = 0,
    ServerChar = 1,
    Flat = 2,
}

impl LogLayout {
    #[inline]
    pub const fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::ServerChar,
            2 => Self::Flat,
            _ => Self::Server,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LogSplit {
    Session = 0,
    Daily = 1,
    /// One file per server and day, whichever character is played.
    DailyAll = 2,
}

impl LogSplit {
    #[inline]
    pub const fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Daily,
            2 => Self::DailyAll,
            _ => Self::Session,
        }
    }

    /// Whether a same-day relog appends to the day's file instead of starting one.
    #[inline]
    pub const fn is_daily(self) -> bool {
        matches!(self, Self::Daily | Self::DailyAll)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PruneCandidate {
    pub mtime_sec: i64,
    pub size_bytes: u64,
    pub pinned: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ParsedHeader {
    pub session: String,
    pub server: String,
    pub character: String,
    pub format: String,
    pub is_cx: bool,
    pub is_legacy: bool,
    pub year: i32,
    pub month: u8,
    pub day: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ParsedLine {
    pub byte_start: u32,
    pub byte_len: u32,
    pub speaker_start: u32,
    pub speaker_len: u32,
    pub portrait_start: u32,
    pub portrait_len: u32,
    pub channel: u32,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ContextRow {
    pub line_index: u32,
    pub is_match: bool,
    pub is_context: bool,
    pub is_divider: bool,
}

// ============================================================================
// Timestamps & sanitization
// ============================================================================

/// Format a stamp in exact `ctime` `%.19s` English format, e.g. `"Sat Dec 19 16:56:27"`.
pub fn format_legacy_timestamp(s: &Stamp) -> String {
    let wday = WEEKDAYS.get(s.weekday as usize).copied().unwrap_or("Sun");
    let mon = MONTHS
        .get((s.month as usize).wrapping_sub(1))
        .copied()
        .unwrap_or("Jan");
    format!(
        "{wday} {mon} {:2} {:02}:{:02}:{:02}",
        s.day, s.hour, s.minute, s.second
    )
}

/// Format a stamp as `"YYYY-MM-DD HH:MM:SS +HH:MM"` (or `-HH:MM`).
pub fn format_iso_stamp(s: &Stamp) -> String {
    let sign = if s.tz_offset_min < 0 { '-' } else { '+' };
    let abs_min = (s.tz_offset_min as i32).unsigned_abs();
    let tz_h = abs_min / 60;
    let tz_m = abs_min % 60;
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02} {sign}{tz_h:02}:{tz_m:02}",
        s.year, s.month, s.day, s.hour, s.minute, s.second
    )
}

/// Format a stamp as `"HH:MM:SS"`.
pub fn format_hms(s: &Stamp) -> String {
    format!("{:02}:{:02}:{:02}", s.hour, s.minute, s.second)
}

#[inline]
fn is_cp1252_high_char(c: char) -> bool {
    matches!(
        c,
        '\u{20AC}'
            | '\u{201A}'
            | '\u{0192}'
            | '\u{201E}'
            | '\u{2026}'
            | '\u{2020}'
            | '\u{2021}'
            | '\u{02C6}'
            | '\u{2030}'
            | '\u{0160}'
            | '\u{2039}'
            | '\u{0152}'
            | '\u{017D}'
            | '\u{2018}'
            | '\u{2019}'
            | '\u{201C}'
            | '\u{201D}'
            | '\u{2022}'
            | '\u{2013}'
            | '\u{2014}'
            | '\u{02DC}'
            | '\u{2122}'
            | '\u{0161}'
            | '\u{203A}'
            | '\u{0153}'
            | '\u{017E}'
            | '\u{0178}'
    )
}

#[inline]
fn is_aurora_color_char(c: char) -> bool {
    c != '\n' && c != '\r' && ((c as u32) <= 0xFF || is_cp1252_high_char(c))
}

#[inline]
fn is_disallowed_control(c: char) -> bool {
    let u = c as u32;
    (u < 0x20 && c != '\n' && c != '\t') || u == 0x7F || (0x80..=0x9F).contains(&u)
}

/// Strip Aurora `<cRGB>` / `</c>` color tokens, normalize `\r\n`/`\r` to `\n`, and remove
/// C0 control characters (except `\n` and `\t`), DEL (`0x7F`), and C1 controls (`U+0080..=U+009F`).
pub fn strip_color_tokens(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut it = input.char_indices().peekable();
    while let Some((_, ch)) = it.next() {
        if ch == '<' {
            let mut look = it.clone();
            if let Some((_, c1)) = look.next() {
                if c1 == '/' {
                    if let (Some((_, 'c')), Some((_, '>'))) = (look.next(), look.next()) {
                        it = look;
                        continue;
                    }
                } else if c1 == 'c'
                    && let (
                        Some((_, r)),
                        Some((_, g)),
                        Some((_, b)),
                        Some((_, '>')),
                    ) = (look.next(), look.next(), look.next(), look.next())
                    && is_aurora_color_char(r)
                    && is_aurora_color_char(g)
                    && is_aurora_color_char(b)
                {
                    it = look;
                    continue;
                }
            }
            out.push('<');
            continue;
        }
        if ch == '\r' {
            if let Some(&(_, '\n')) = it.peek() {
                it.next();
            }
            out.push('\n');
            continue;
        }
        if is_disallowed_control(ch) {
            continue;
        }
        out.push(ch);
    }
    out
}

fn sanitize_header_val(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut pending_space = false;
    for ch in raw.chars() {
        if ch == '\r' || ch == '\n' || ch == '\t' {
            if !out.is_empty() {
                pending_space = true;
            }
            continue;
        }
        if is_disallowed_control(ch) {
            continue;
        }
        if pending_space {
            if ch != ' ' {
                out.push(' ');
            }
            pending_space = false;
        }
        out.push(ch);
    }
    let trimmed = out.trim();
    if trimmed.len() == out.len() {
        out
    } else {
        String::from(trimmed)
    }
}

fn sanitize_tag_name(raw: &str) -> String {
    let mut out = sanitize_header_val(raw);
    if out.contains(']') {
        out = out.replace(']', ")");
    }
    out
}

// ============================================================================
// Formatting (Legacy + CX v1)
// ============================================================================

/// Format a legacy NWN client chat log line.
pub fn format_legacy_line(s: &Stamp, stripped_text: &str) -> String {
    format!(
        "[CHAT WINDOW TEXT] [{}] {stripped_text}\n",
        format_legacy_timestamp(s)
    )
}

/// Format the CX v1 session header block.
pub fn format_cx_header(s: &Stamp, server: &str, character: &str) -> String {
    let srv = sanitize_header_val(server);
    let chr = sanitize_header_val(character);
    format!(
        "# NWNCX:EE Chat Log\n# Session: {}\n# Server: {srv}\n# Character: {chr}\n# Format: v1\n---\n",
        format_iso_stamp(s)
    )
}

/// Format a CX v1 session resume divider line, naming the character when `character` is not empty.
pub fn format_cx_resume(s: &Stamp, character: &str) -> String {
    let chr = sanitize_header_val(character);
    let who = if chr.is_empty() { String::new() } else { format!(" as {chr}") };
    format!(
        "# --- Session resumed {:04}-{:02}-{:02} {:02}:{:02}:{:02}{who} ---\n",
        s.year, s.month, s.day, s.hour, s.minute, s.second
    )
}

/// Compute the channel bracket tag for a CX v1 log entry.
pub fn channel_tag(channel: u32, speaker: &str, tell_recip: &str, is_self: bool) -> String {
    if (channel & CH_AREA) != 0 {
        return String::from("Area");
    }
    if (channel & CH_TELL) != 0 {
        let prefix = if (channel & CH_DM) != 0 {
            "DM Tell"
        } else {
            "Tell"
        };
        if is_self && !tell_recip.is_empty() {
            let name = sanitize_tag_name(tell_recip);
            if !name.is_empty() {
                return format!("{prefix} -> {name}");
            }
        } else if !is_self && !speaker.is_empty() {
            let name = sanitize_tag_name(speaker);
            if !name.is_empty() {
                return format!("{prefix} <- {name}");
            }
        }
        return String::from(prefix);
    }
    let tag = if (channel & CH_DM) != 0 {
        "DM"
    } else if (channel & CH_PARTY) != 0 {
        "Party"
    } else if (channel & CH_WHISPER) != 0 {
        "Whisper"
    } else if (channel & CH_SHOUT) != 0 {
        "Shout"
    } else if (channel & CH_TALK) != 0 {
        "Talk"
    } else if (channel & CH_COMBAT) != 0 {
        "Combat"
    } else if (channel & CH_SERVER) != 0 {
        "Server"
    } else if (channel & CH_FEEDBACK) != 0 {
        "Feedback"
    } else if (channel & CH_CONSOLE) != 0 {
        "Console"
    } else {
        "Other"
    };
    String::from(tag)
}

/// Sanitize a NWN portrait resref to safe ASCII (`[A-Za-z0-9_-]`, max 16 bytes).
pub fn sanitize_portrait_resref(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len().min(16));
    for b in raw.bytes() {
        if b.is_ascii_alphanumeric() || b == b'_' || b == b'-' {
            out.push(b as char);
            if out.len() == 16 {
                break;
            }
        }
    }
    out
}

/// Parse an optional `[@resref]` token immediately following a CX v1 `[Channel]` tag.
/// Returns `(portrait_start, portrait_len, text_rel)` where `text_rel` is the offset into `line`
/// of the message body start.
pub fn parse_cx_portrait_token(line: &[u8], after_tag: usize, line_abs_start: usize) -> (u32, u32, usize) {
    let cur = if after_tag < line.len() && line[after_tag] == b' ' {
        after_tag + 1
    } else {
        after_tag
    };
    if cur + 3 < line.len() && line[cur] == b'[' && line[cur + 1] == b'@' {
        let rest = &line[cur + 2..];
        let limit = rest.len().min(17);
        let mut close_pos = None;
        for (idx, &b) in rest[..limit].iter().enumerate() {
            if b == b']' {
                if idx >= 1 {
                    close_pos = Some(idx);
                }
                break;
            }
            if !(b.is_ascii_alphanumeric() || b == b'_' || b == b'-') {
                break;
            }
        }
        if let Some(res_len) = close_pos {
            let (ps, pl) = span_u32(line_abs_start + cur + 2, res_len).unwrap_or((0, 0));
            let after_tok = cur + 2 + res_len + 1;
            let text_rel = if after_tok < line.len() && line[after_tok] == b' ' {
                after_tok + 1
            } else {
                after_tok
            };
            return (ps, pl, text_rel);
        }
    }
    (0, 0, cur)
}

/// Format a CX v1 log entry, prefixing continuation lines with `"    | "`.
pub fn format_cx_line(
    s: &Stamp,
    channel: u32,
    stripped_text: &str,
    speaker: &str,
    tell_recip: &str,
    is_self: bool,
    portrait: &str,
) -> String {
    let hms = format_hms(s);
    let tag = channel_tag(channel, speaker, tell_recip, is_self);
    let po = sanitize_portrait_resref(portrait);
    let trimmed = stripped_text.strip_suffix('\n').unwrap_or(stripped_text);
    let mut out = String::with_capacity(hms.len() + tag.len() + po.len() + trimmed.len() + 20);
    let mut lines = trimmed.split('\n');
    let first = lines.next().unwrap_or("");
    out.push('[');
    out.push_str(&hms);
    out.push_str("] [");
    out.push_str(&tag);
    out.push_str("] ");
    if !po.is_empty() {
        out.push_str("[@");
        out.push_str(&po);
        out.push_str("] ");
    }
    out.push_str(first);
    out.push('\n');
    for cont in lines {
        out.push_str("    | ");
        out.push_str(cont);
        out.push('\n');
    }
    out
}

/// Format a CX v1 area transition line.
pub fn format_cx_area(s: &Stamp, area: &str) -> String {
    format!(
        "[{}] [Area] {}\n",
        format_hms(s),
        sanitize_header_val(area)
    )
}

// ============================================================================
// Filename sanitization & relative path building
// ============================================================================

fn is_windows_reserved_name(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or(name);
    let b = stem.as_bytes();
    if b.len() == 3 {
        return stem.eq_ignore_ascii_case("CON")
            || stem.eq_ignore_ascii_case("PRN")
            || stem.eq_ignore_ascii_case("AUX")
            || stem.eq_ignore_ascii_case("NUL");
    }
    if b.len() == 4 {
        let prefix = &b[..3];
        let d = b[3];
        if (b'1'..=b'9').contains(&d)
            && (prefix.eq_ignore_ascii_case(b"COM") || prefix.eq_ignore_ascii_case(b"LPT"))
        {
            return true;
        }
    }
    false
}

fn truncate_utf8_bytes(s: &str, max_len: usize) -> &str {
    if s.len() <= max_len {
        return s;
    }
    let mut end = max_len;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

/// Sanitize a single path component for safe cross-platform (Linux + Windows) filenames.
pub fn sanitize_filename_part(raw: &str, fallback: &str, max_len: usize) -> String {
    let mut tmp = String::with_capacity(raw.len());
    let mut prev_us = false;
    for ch in raw.chars() {
        if is_disallowed_control(ch) {
            continue;
        }
        let mapped = match ch {
            ' ' | '\t' | '\n' | '\r' | '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            other => other,
        };
        if mapped == '_' {
            if !prev_us {
                tmp.push('_');
                prev_us = true;
            }
        } else {
            tmp.push(mapped);
            prev_us = false;
        }
    }
    let mut cleaned = tmp.trim_matches(|c| c == '.' || c == ' ' || c == '_');
    if cleaned.is_empty() || cleaned == "." || cleaned == ".." {
        return String::from(fallback);
    }
    let mut out = if is_windows_reserved_name(cleaned) {
        let mut prefixed = String::with_capacity(cleaned.len() + 1);
        prefixed.push('_');
        prefixed.push_str(cleaned);
        prefixed
    } else {
        String::from(cleaned)
    };
    if out.len() > max_len {
        let cut = truncate_utf8_bytes(&out, max_len);
        cleaned = cut.trim_end_matches(|c| c == '.' || c == ' ' || c == '_');
        if cleaned.is_empty() || cleaned == "." || cleaned == ".." {
            return String::from(fallback);
        }
        out = if is_windows_reserved_name(cleaned) && cleaned.len() + 1 <= max_len {
            let mut prefixed = String::with_capacity(cleaned.len() + 1);
            prefixed.push('_');
            prefixed.push_str(cleaned);
            prefixed
        } else {
            String::from(cleaned)
        };
    }
    out
}

/// Build a forward-slash relative path shared identically between `cx/` and `legacy/` subtrees.
pub fn build_session_rel_path(
    layout: LogLayout,
    split: LogSplit,
    s: &Stamp,
    server: &str,
    character: &str,
    part: u32,
    collision_idx: u32,
) -> String {
    let srv = sanitize_filename_part(server, "UnknownServer", 64);
    let chr = sanitize_filename_part(character, "Unknown", 64);
    let date = format!(
        "{:04}-{:02}-{:02}",
        s.year,
        s.month.clamp(1, 12),
        s.day.clamp(1, 31)
    );
    let mut suffix = String::new();
    if collision_idx >= 1 {
        suffix.push('_');
        suffix.push_str(&format!("{collision_idx}"));
    }
    if part >= 2 {
        suffix.push_str("_part");
        suffix.push_str(&format!("{part}"));
    }
    match split {
        LogSplit::Session => {
            let hhmm = format!("{:02}{:02}", s.hour.min(23), s.minute.min(59));
            match layout {
                LogLayout::Server => format!("{srv}/{date}_{hhmm}_{chr}{suffix}.txt"),
                LogLayout::ServerChar => format!("{srv}/{chr}/{date}_{hhmm}{suffix}.txt"),
                LogLayout::Flat => format!("{date}_{hhmm}_{srv}_{chr}{suffix}.txt"),
            }
        }
        LogSplit::Daily => match layout {
            LogLayout::Server => format!("{srv}/{date}_{chr}{suffix}.txt"),
            LogLayout::ServerChar => format!("{srv}/{chr}/{date}{suffix}.txt"),
            LogLayout::Flat => format!("{date}_{srv}_{chr}{suffix}.txt"),
        },
        LogSplit::DailyAll => match layout {
            LogLayout::Server | LogLayout::ServerChar => format!("{srv}/{date}{suffix}.txt"),
            LogLayout::Flat => format!("{date}_{srv}{suffix}.txt"),
        },
    }
}

/// The folder a player typed for their logs, cleaned: surrounding blanks and the quotes a file manager's
/// "Copy as path" adds are dropped, and so are trailing separators. `None` unless it is an absolute path below
/// the root (`C:\...` or a drive such as `D:\` on Windows; `/...` elsewhere). A Windows network path
/// (`\\server\share`) is refused: opening one signs the player in to a server a stranger may have named, and
/// the logs hold private tells. A share the player mapped to a drive letter is theirs to use.
pub fn normalize_log_dir(raw: &str, windows: bool) -> Option<String> {
    let mut s = raw.trim();
    if s.len() >= 2 && s.starts_with('"') && s.ends_with('"') {
        s = s[1..s.len() - 1].trim();
    }
    if s.chars().any(is_disallowed_control) {
        return None;
    }
    let is_sep = |c: char| c == '/' || (windows && c == '\\');
    let trimmed = s.trim_end_matches(is_sep);
    let b = trimmed.as_bytes();
    let absolute = if windows {
        let drive = b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':';
        // "D:" alone means the drive's current folder; only "D:\" names its root.
        let rooted = s.as_bytes().get(2).is_some_and(|&c| is_sep(c as char));
        drive && rooted
    } else {
        b.first() == Some(&b'/')
    };
    absolute.then(|| String::from(trimmed))
}

/// The `n`th name to try for a copied log: `rel` itself for 0, then `name_copy1.txt`, `name_copy2.txt`...
pub fn copy_candidate_rel(rel: &str, n: u32) -> String {
    if n == 0 {
        return String::from(rel);
    }
    let stem = rel.strip_suffix(".txt").unwrap_or(rel);
    format!("{stem}_copy{n}.txt")
}

// ============================================================================
// Rotation & retention policy
// ============================================================================

/// Returns `true` when appending `add_bytes` to a non-empty file of `cur_bytes` would exceed the
/// capped MB limit (`0` disables size rolling).
#[inline]
pub fn should_roll_size(cur_bytes: u64, add_bytes: u64, max_mb: u32) -> bool {
    if max_mb == 0 {
        return false;
    }
    let limit = (max_mb.min(MAX_CAP_MB) as u64) * 1024 * 1024;
    cur_bytes > 0 && cur_bytes.saturating_add(add_bytes) > limit
}

/// Select indices of sessions to delete (oldest-first), never selecting pinned sessions.
pub fn select_pruned_sessions(
    sessions: &[PruneCandidate],
    now_sec: i64,
    keep_days: u32,
    max_total_mb: u32,
) -> Vec<usize> {
    if sessions.is_empty() || (keep_days == 0 && max_total_mb == 0) {
        return Vec::new();
    }
    let mut order: Vec<usize> = (0..sessions.len()).collect();
    order.sort_by_key(|&i| (sessions[i].mtime_sec, i));

    let mut dropped = alloc::vec![false; sessions.len()];
    let mut result = Vec::new();

    if keep_days > 0 {
        let max_age_sec = (keep_days as i64).saturating_mul(86_400);
        for &idx in &order {
            let c = &sessions[idx];
            if !c.pinned && now_sec.saturating_sub(c.mtime_sec) > max_age_sec {
                dropped[idx] = true;
                result.push(idx);
            }
        }
    }

    if max_total_mb > 0 {
        let cap = (max_total_mb as u64).saturating_mul(1024 * 1024);
        let mut total = 0u64;
        for (idx, c) in sessions.iter().enumerate() {
            if !dropped[idx] {
                total = total.saturating_add(c.size_bytes);
            }
        }
        if total > cap {
            for &idx in &order {
                if total <= cap {
                    break;
                }
                let c = &sessions[idx];
                if !dropped[idx] && !c.pinned {
                    dropped[idx] = true;
                    result.push(idx);
                    total = total.saturating_sub(c.size_bytes);
                }
            }
        }
    }

    result
}

// ============================================================================
// Flat-buffer log parsing (zero per-line String allocation)
// ============================================================================

fn strip_bom(bytes: &[u8]) -> usize {
    if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        3
    } else {
        0
    }
}

fn next_line(bytes: &[u8], pos: usize) -> Option<(usize, usize, usize)> {
    if pos >= bytes.len() {
        return None;
    }
    let mut end = pos;
    while end < bytes.len() && bytes[end] != b'\n' {
        end += 1;
    }
    let next = if end < bytes.len() { end + 1 } else { end };
    let trimmed_end = if end > pos && bytes[end - 1] == b'\r' {
        end - 1
    } else {
        end
    };
    Some((pos, trimmed_end, next))
}

fn parse_two_digits(b: &[u8]) -> Option<u8> {
    if b.len() >= 2 && b[0].is_ascii_digit() && b[1].is_ascii_digit() {
        Some((b[0] - b'0') * 10 + (b[1] - b'0'))
    } else {
        None
    }
}

fn parse_four_digits(b: &[u8]) -> Option<i32> {
    if b.len() >= 4
        && b[0].is_ascii_digit()
        && b[1].is_ascii_digit()
        && b[2].is_ascii_digit()
        && b[3].is_ascii_digit()
    {
        Some(
            (b[0] - b'0') as i32 * 1000
                + (b[1] - b'0') as i32 * 100
                + (b[2] - b'0') as i32 * 10
                + (b[3] - b'0') as i32,
        )
    } else {
        None
    }
}

fn parse_hms_bytes(b: &[u8]) -> Option<(u8, u8, u8)> {
    if b.len() >= 8 && b[2] == b':' && b[5] == b':' {
        Some((
            parse_two_digits(&b[0..2])?,
            parse_two_digits(&b[3..5])?,
            parse_two_digits(&b[6..8])?,
        ))
    } else {
        None
    }
}

fn find_subslice(hay: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() {
        return Some(0);
    }
    hay.windows(needle.len()).position(|w| w == needle)
}

fn decode_cx_tag(tag: &[u8], tag_abs_start: usize) -> (u32, Option<(u32, u32)>) {
    if tag == b"Area" {
        return (CH_AREA, None);
    }
    if let Some(rest) = tag.strip_prefix(b"DM Tell -> ") {
        let start = tag_abs_start + 11;
        return (
            CH_DM | CH_TELL,
            span_u32(start, rest.len()),
        );
    }
    if let Some(rest) = tag.strip_prefix(b"DM Tell <- ") {
        let start = tag_abs_start + 11;
        return (
            CH_DM | CH_TELL,
            span_u32(start, rest.len()),
        );
    }
    if tag == b"DM Tell" {
        return (CH_DM | CH_TELL, None);
    }
    if let Some(rest) = tag.strip_prefix(b"Tell -> ") {
        let start = tag_abs_start + 8;
        return (CH_TELL, span_u32(start, rest.len()));
    }
    if let Some(rest) = tag.strip_prefix(b"Tell <- ") {
        let start = tag_abs_start + 8;
        return (CH_TELL, span_u32(start, rest.len()));
    }
    if tag == b"Tell" {
        return (CH_TELL, None);
    }
    let ch = match tag {
        b"DM" => CH_DM,
        b"Party" => CH_PARTY,
        b"Whisper" => CH_WHISPER,
        b"Shout" => CH_SHOUT,
        b"Talk" => CH_TALK,
        b"Combat" => CH_COMBAT,
        b"Server" => CH_SERVER,
        b"Feedback" => CH_FEEDBACK,
        b"Console" => CH_CONSOLE,
        _ => 0,
    };
    (ch, None)
}

#[inline]
fn span_u32(start: usize, len: usize) -> Option<(u32, u32)> {
    if len == 0 {
        return None;
    }
    Some((u32::try_from(start).ok()?, u32::try_from(len).ok()?))
}

fn extract_speaker_span(text: &[u8], text_abs_start: usize, channel: u32) -> (u32, u32) {
    if (channel & SPEECH_CHANNELS) == 0 {
        return (0, 0);
    }
    if let Some(colon) = find_subslice(text, b": ")
        && colon > 0
        && colon <= 128
        && let Some(s) = span_u32(text_abs_start, colon)
    {
        return s;
    }
    (0, 0)
}

fn parse_cx_header_with_end(bytes: &[u8]) -> (ParsedHeader, usize) {
    let mut header = ParsedHeader::default();
    let mut pos = strip_bom(bytes);
    let Some((s0, e0, n0)) = next_line(bytes, pos) else {
        return (header, 0);
    };
    if &bytes[s0..e0] != b"# NWNCX:EE Chat Log" {
        return (header, 0);
    }
    header.is_cx = true;
    pos = n0;
    while let Some((ls, le, next)) = next_line(bytes, pos) {
        let line = &bytes[ls..le];
        if line == b"---" {
            return (header, next);
        }
        if let Some(v) = line.strip_prefix(b"# Session: ") {
            header.session = String::from_utf8_lossy(v).into_owned();
            if v.len() >= 10
                && v[4] == b'-'
                && v[7] == b'-'
                && let (Some(y), Some(m), Some(d)) = (
                    parse_four_digits(&v[0..4]),
                    parse_two_digits(&v[5..7]),
                    parse_two_digits(&v[8..10]),
                )
            {
                header.year = y;
                header.month = m;
                header.day = d;
            }
        } else if let Some(v) = line.strip_prefix(b"# Server: ") {
            header.server = String::from_utf8_lossy(v).into_owned();
        } else if let Some(v) = line.strip_prefix(b"# Character: ") {
            header.character = String::from_utf8_lossy(v).into_owned();
        } else if let Some(v) = line.strip_prefix(b"# Format: ") {
            header.format = String::from_utf8_lossy(v).into_owned();
        } else if !line.starts_with(b"#") {
            return (header, ls);
        }
        pos = next;
    }
    (header, pos)
}

/// Parse the header block of a CX v1 chat log buffer.
pub fn parse_cx_header(bytes: &[u8]) -> ParsedHeader {
    parse_cx_header_with_end(bytes).0
}

fn classify_legacy_channel(text: &[u8]) -> u32 {
    if find_subslice(text, b": [DM Tell]").is_some() {
        CH_DM | CH_TELL
    } else if find_subslice(text, b": [Tell]").is_some() {
        CH_TELL
    } else if find_subslice(text, b": [Whisper]").is_some() {
        CH_WHISPER
    } else if find_subslice(text, b": [Shout]").is_some() {
        CH_SHOUT
    } else if find_subslice(text, b": [Party]").is_some() {
        CH_PARTY
    } else if find_subslice(text, b": [DM]").is_some() {
        CH_DM
    } else if find_subslice(text, b" attacks ").is_some() || find_subslice(text, b"Damage").is_some()
    {
        CH_COMBAT
    } else if text.starts_with(b"Experience Gained:")
        || text.starts_with(b"Acquired Item:")
        || text.starts_with(b"Lost Item:")
    {
        CH_FEEDBACK
    } else if find_subslice(text, b": ").is_some() {
        CH_TALK
    } else {
        CH_SERVER
    }
}

/// Parse a CX v1 or legacy NWN chat log buffer into a header and compact byte-span line table.
/// Never panics on invalid UTF-8, truncated lines, or empty buffers.
pub fn parse_log_buffer(bytes: &[u8]) -> (ParsedHeader, Vec<ParsedLine>) {
    let (mut header, body_start) = parse_cx_header_with_end(bytes);
    let mut lines: Vec<ParsedLine> = Vec::new();

    if header.is_cx {
        let mut pos = body_start;
        while let Some((ls, le, next)) = next_line(bytes, pos) {
            pos = next;
            let line = &bytes[ls..le];
            if line.is_empty() {
                continue;
            }
            if line.starts_with(b"    | ") {
                if let Some(last) = lines.last_mut() {
                    let end = u32::try_from(le).unwrap_or(u32::MAX);
                    if end >= last.byte_start {
                        last.byte_len = end - last.byte_start;
                    }
                }
                continue;
            }
            if line.starts_with(b"# ") {
                continue;
            }
            if line.len() < 12 || line[0] != b'[' || line[9] != b']' || line[10] != b' ' || line[11] != b'[' {
                continue;
            }
            let Some((hour, minute, second)) = parse_hms_bytes(&line[1..9]) else {
                continue;
            };
            let Some(close_rel) = line[12..].iter().position(|&b| b == b']') else {
                continue;
            };
            let tag = &line[12..12 + close_rel];
            let (channel, tag_speaker) = decode_cx_tag(tag, ls + 12);
            let after_bracket = 12 + close_rel + 1;
            let (portrait_start, portrait_len, text_rel) =
                parse_cx_portrait_token(line, after_bracket, ls);
            let text = &line[text_rel.min(line.len())..];
            let (speaker_start, speaker_len) = match tag_speaker {
                Some(s) => s,
                None => extract_speaker_span(text, ls + text_rel.min(line.len()), channel),
            };
            let (Ok(byte_start), Ok(byte_len)) = (u32::try_from(ls), u32::try_from(le - ls)) else {
                continue;
            };
            lines.push(ParsedLine {
                byte_start,
                byte_len,
                speaker_start,
                speaker_len,
                portrait_start,
                portrait_len,
                channel,
                hour,
                minute,
                second,
            });
        }
        return (header, lines);
    }

    // Legacy NWN log: `[CHAT WINDOW TEXT] [Day Mon DD HH:MM:SS] <text>`
    const LEGACY_PREFIX: &[u8] = b"[CHAT WINDOW TEXT] [";
    let mut pos = strip_bom(bytes);
    while let Some((ls, le, next)) = next_line(bytes, pos) {
        pos = next;
        let line = &bytes[ls..le];
        if !line.starts_with(LEGACY_PREFIX) {
            continue;
        }
        let after_prefix = &line[LEGACY_PREFIX.len()..];
        let Some(close_rel) = after_prefix.iter().position(|&b| b == b']') else {
            continue;
        };
        let ts = &after_prefix[..close_rel];
        let (hour, minute, second) = if ts.len() >= 8 {
            parse_hms_bytes(&ts[ts.len() - 8..]).unwrap_or((0, 0, 0))
        } else {
            (0, 0, 0)
        };
        header.is_legacy = true;
        let after_ts = LEGACY_PREFIX.len() + close_rel + 1;
        let text_rel = if after_ts < line.len() && line[after_ts] == b' ' {
            after_ts + 1
        } else {
            after_ts
        };
        let text_abs = ls + text_rel.min(line.len());
        let text = &line[text_rel.min(line.len())..];
        let channel = classify_legacy_channel(text);
        let (speaker_start, speaker_len) = extract_speaker_span(text, text_abs, channel);
        let (Ok(byte_start), Ok(byte_len)) = (u32::try_from(ls), u32::try_from(le - ls)) else {
            continue;
        };
        lines.push(ParsedLine {
            byte_start,
            byte_len,
            speaker_start,
            speaker_len,
            portrait_start: 0,
            portrait_len: 0,
            channel,
            hour,
            minute,
            second,
        });
    }

    (header, lines)
}

// ============================================================================
// Search context row builder
// ============================================================================

/// Expand sorted ascending unique `matches` by `context` lines on each side, merging overlapping or
/// adjacent spans and inserting divider rows (`line_index == u32::MAX`) between gaps.
pub fn build_context_rows(total: u32, matches: &[u32], context: u8) -> Vec<ContextRow> {
    if total == 0 || matches.is_empty() {
        return Vec::new();
    }
    let ctx = context as u32;
    let mut ranges: Vec<(u32, u32)> = Vec::new();
    for &m in matches {
        if m >= total {
            continue;
        }
        let start = m.saturating_sub(ctx);
        let end = m.saturating_add(ctx).saturating_add(1).min(total);
        if let Some(last) = ranges.last_mut()
            && start <= last.1
        {
            if end > last.1 {
                last.1 = end;
            }
        } else {
            ranges.push((start, end));
        }
    }
    if ranges.is_empty() {
        return Vec::new();
    }

    let mut out = Vec::new();
    let mut m_idx = 0usize;
    for (r_idx, (start, end)) in ranges.into_iter().enumerate() {
        if r_idx > 0 {
            out.push(ContextRow {
                line_index: u32::MAX,
                is_match: false,
                is_context: false,
                is_divider: true,
            });
        }
        while m_idx < matches.len() && matches[m_idx] < start {
            m_idx += 1;
        }
        for line_index in start..end {
            while m_idx < matches.len() && matches[m_idx] < line_index {
                m_idx += 1;
            }
            let is_match = m_idx < matches.len() && matches[m_idx] == line_index;
            out.push(ContextRow {
                line_index,
                is_match,
                is_context: !is_match,
                is_divider: false,
            });
        }
    }
    out
}

// ============================================================================
// Unit tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    fn sample_stamp() -> Stamp {
        Stamp {
            year: 2026,
            month: 12,
            day: 5,
            weekday: 6,
            hour: 16,
            minute: 7,
            second: 9,
            tz_offset_min: -300,
        }
    }

    #[test]
    fn timestamps_format_exact() {
        let s = sample_stamp();
        assert_eq!(format_legacy_timestamp(&s), "Sat Dec  5 16:07:09");
        assert_eq!(format_iso_stamp(&s), "2026-12-05 16:07:09 -05:00");
        assert_eq!(format_hms(&s), "16:07:09");

        let pos = Stamp {
            day: 19,
            tz_offset_min: 330,
            ..s
        };
        assert_eq!(format_legacy_timestamp(&pos), "Sat Dec 19 16:07:09");
        assert_eq!(format_iso_stamp(&pos), "2026-12-19 16:07:09 +05:30");

        let zero = Stamp {
            weekday: 0,
            month: 1,
            day: 1,
            tz_offset_min: 0,
            ..s
        };
        assert_eq!(format_legacy_timestamp(&zero), "Sun Jan  1 16:07:09");
        assert_eq!(format_iso_stamp(&zero), "2026-01-01 16:07:09 +00:00");

        let min_tz = Stamp {
            tz_offset_min: i16::MIN,
            ..s
        };
        assert!(format_iso_stamp(&min_tz).contains("-546:08"));
    }

    #[test]
    fn strip_color_tokens_handles_utf8_controls_and_newlines() {
        let raw = "<cRGB>Hello</c> <cat> a < b <c\u{00FF}\u{0080}\u{0000}>café</c>\r\nline\r2\t\x07\x7f\u{0085}<c😀😀😀>ok</c>";
        let got = strip_color_tokens(raw);
        assert_eq!(got, "Hello <cat> a < b café\nline\n2\t<c😀😀😀>ok");

        // Control chars inside color tokens must not leave dangling `<c>`.
        assert_eq!(strip_color_tokens("<c\x01\x02\x03>Hi</c>"), "Hi");
        // CP1252-decoded high byte chars inside <cRGB>.
        assert_eq!(strip_color_tokens("<c\u{20AC}\u{00FF}\u{0020}>Gold</c>"), "Gold");
        // Truncated token at EOF.
        assert_eq!(strip_color_tokens("abc<c12"), "abc<c12");
        assert_eq!(strip_color_tokens("abc</c"), "abc</c");
    }

    #[test]
    fn formatting_legacy_and_cx_entries() {
        let s = sample_stamp();
        assert_eq!(
            format_legacy_line(&s, "Alice: Hi"),
            "[CHAT WINDOW TEXT] [Sat Dec  5 16:07:09] Alice: Hi\n"
        );

        let hdr = format_cx_header(&s, "TestRealm\r\nEvil", "Hero\tOne");
        assert_eq!(
            hdr,
            "# NWNCX:EE Chat Log\n# Session: 2026-12-05 16:07:09 -05:00\n# Server: TestRealm Evil\n# Character: Hero One\n# Format: v1\n---\n"
        );
        assert_eq!(
            format_cx_resume(&s, ""),
            "# --- Session resumed 2026-12-05 16:07:09 ---\n"
        );
        assert_eq!(
            format_cx_resume(&s, "Hero\nOne"),
            "# --- Session resumed 2026-12-05 16:07:09 as Hero One ---\n"
        );

        assert_eq!(channel_tag(CH_AREA, "", "", false), "Area");
        assert_eq!(channel_tag(CH_TELL, "Alice", "Bob", true), "Tell -> Bob");
        assert_eq!(channel_tag(CH_TELL, "Alice", "Bob", false), "Tell <- Alice");
        assert_eq!(channel_tag(CH_TELL, "", "", false), "Tell");
        assert_eq!(channel_tag(CH_DM | CH_TELL, "DM", "Hero", true), "DM Tell -> Hero");
        assert_eq!(channel_tag(CH_DM | CH_TELL, "DM Bob", "", false), "DM Tell <- DM Bob");
        assert_eq!(channel_tag(CH_DM, "", "", false), "DM");
        assert_eq!(channel_tag(CH_PARTY, "", "", false), "Party");
        assert_eq!(channel_tag(CH_WHISPER, "", "", false), "Whisper");
        assert_eq!(channel_tag(CH_SHOUT, "", "", false), "Shout");
        assert_eq!(channel_tag(CH_TALK, "", "", false), "Talk");
        assert_eq!(channel_tag(CH_COMBAT, "", "", false), "Combat");
        assert_eq!(channel_tag(CH_SERVER, "", "", false), "Server");
        assert_eq!(channel_tag(CH_FEEDBACK, "", "", false), "Feedback");
        assert_eq!(channel_tag(CH_CONSOLE, "", "", false), "Console");
        assert_eq!(channel_tag(0, "", "", false), "Other");

        let entry = format_cx_line(&s, CH_TALK, "Alice: Line 1\nLine 2\nLine 3", "Alice", "", false, "");
        assert_eq!(
            entry,
            "[16:07:09] [Talk] Alice: Line 1\n    | Line 2\n    | Line 3\n"
        );
        let po_entry = format_cx_line(&s, CH_TALK, "Alice: Hi", "Alice", "", false, "po_hu_f_01_t");
        assert_eq!(po_entry, "[16:07:09] [Talk] [@po_hu_f_01_t] Alice: Hi\n");
        assert_eq!(sanitize_portrait_resref("po_]hu f\n01-t_extra_long"), "po_huf01-t_extra");
        assert_eq!(
            format_cx_area(&s, "Main\nSquare"),
            "[16:07:09] [Area] Main Square\n"
        );
    }

    #[test]
    fn sanitize_filename_and_paths() {
        assert_eq!(sanitize_filename_part("  Hello World!  ", "fb", 64), "Hello_World!");
        assert_eq!(sanitize_filename_part("a<>:\"/\\|?*b", "fb", 64), "a_b");
        assert_eq!(sanitize_filename_part("...", "fb", 64), "fb");
        assert_eq!(sanitize_filename_part("..", "fb", 64), "fb");
        assert_eq!(sanitize_filename_part("CON", "fb", 64), "_CON");
        assert_eq!(sanitize_filename_part("lpt9.txt", "fb", 64), "_lpt9.txt");
        assert_eq!(sanitize_filename_part("aux", "fb", 64), "_aux");
        assert_eq!(sanitize_filename_part("ééé", "fb", 5), "éé");
        assert_eq!(sanitize_filename_part("my..name.", "fb", 64), "my..name");
        assert_eq!(sanitize_filename_part("___", "fb", 64), "fb");

        let s = sample_stamp();
        assert_eq!(
            build_session_rel_path(LogLayout::Server, LogSplit::Session, &s, "My Server", "Hero", 1, 0),
            "My_Server/2026-12-05_1607_Hero.txt"
        );
        assert_eq!(
            build_session_rel_path(LogLayout::ServerChar, LogSplit::Session, &s, "My Server", "Hero", 2, 1),
            "My_Server/Hero/2026-12-05_1607_1_part2.txt"
        );
        assert_eq!(
            build_session_rel_path(LogLayout::Flat, LogSplit::Session, &s, "My Server", "Hero", 1, 3),
            "2026-12-05_1607_My_Server_Hero_3.txt"
        );
        assert_eq!(
            build_session_rel_path(LogLayout::Server, LogSplit::Daily, &s, "My Server", "Hero", 1, 0),
            "My_Server/2026-12-05_Hero.txt"
        );
        assert_eq!(
            build_session_rel_path(LogLayout::ServerChar, LogSplit::Daily, &s, "My Server", "Hero", 3, 0),
            "My_Server/Hero/2026-12-05_part3.txt"
        );
        assert_eq!(
            build_session_rel_path(LogLayout::Flat, LogSplit::Daily, &s, "My Server", "Hero", 2, 2),
            "2026-12-05_My_Server_Hero_2_part2.txt"
        );

        assert_eq!(
            build_session_rel_path(LogLayout::Server, LogSplit::DailyAll, &s, "My Server", "Hero", 1, 0),
            "My_Server/2026-12-05.txt"
        );
        assert_eq!(
            build_session_rel_path(LogLayout::ServerChar, LogSplit::DailyAll, &s, "My Server", "Hero", 2, 0),
            "My_Server/2026-12-05_part2.txt"
        );
        assert_eq!(
            build_session_rel_path(LogLayout::Flat, LogSplit::DailyAll, &s, "My Server", "Hero", 1, 0),
            "2026-12-05_My_Server.txt"
        );
        assert_eq!(LogSplit::from_u8(2), LogSplit::DailyAll);
        assert!(LogSplit::DailyAll.is_daily() && LogSplit::Daily.is_daily() && !LogSplit::Session.is_daily());

        assert_eq!(LogLayout::from_u8(0), LogLayout::Server);
        assert_eq!(LogLayout::from_u8(1), LogLayout::ServerChar);
        assert_eq!(LogLayout::from_u8(2), LogLayout::Flat);
        assert_eq!(LogLayout::from_u8(99), LogLayout::Server);
        assert_eq!(LogSplit::from_u8(0), LogSplit::Session);
        assert_eq!(LogSplit::from_u8(1), LogSplit::Daily);
        assert_eq!(LogSplit::from_u8(99), LogSplit::Session);
    }

    #[test]
    fn log_dir_takes_absolute_paths_only() {
        let win = |s| normalize_log_dir(s, true);
        assert_eq!(win("D:\\NWN Logs\\").as_deref(), Some("D:\\NWN Logs"));
        assert_eq!(win("  \"D:\\NWN Logs\" ").as_deref(), Some("D:\\NWN Logs"));
        assert_eq!(win("D:/Logs").as_deref(), Some("D:/Logs"));
        assert_eq!(win("D:\\").as_deref(), Some("D:"));
        for bad in ["", "   ", "\"\"", "D:", "D:logs", "logs", "\\logs", "/logs", "\\\\", "D:\\a\u{7}b"] {
            assert_eq!(win(bad), None, "{bad:?}");
        }
        for network in ["\\\\nas\\logs", "//nas/logs", "\\/nas/logs", " \"\\\\nas\\logs\" ", "\\\\?\\UNC\\nas\\logs", "\\\\.\\UNC\\nas\\logs"] {
            assert_eq!(win(network), None, "{network:?}");
        }
        let nix = |s| normalize_log_dir(s, false);
        assert_eq!(nix("/srv/logs//").as_deref(), Some("/srv/logs"));
        for bad in ["", "/", "~/logs", "logs", "D:\\logs"] {
            assert_eq!(nix(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn copy_names_keep_the_folder_and_extension() {
        assert_eq!(copy_candidate_rel("Srv/2026-12-05_Hero.txt", 0), "Srv/2026-12-05_Hero.txt");
        assert_eq!(copy_candidate_rel("Srv/2026-12-05_Hero.txt", 2), "Srv/2026-12-05_Hero_copy2.txt");
    }

    #[test]
    fn size_roll_and_pruning() {
        let mb = 1024u64 * 1024;
        assert!(!should_roll_size(0, 1000 * mb, 512));
        assert!(!should_roll_size(1000 * mb, 100, 0));
        assert!(!should_roll_size(512 * mb, 0, 512));
        assert!(should_roll_size(512 * mb, 1, 512));
        // Capped at MAX_CAP_MB (512).
        assert!(should_roll_size(512 * mb, 1, 2048));

        let now = 10 * 86_400;
        let sessions = [
            PruneCandidate { mtime_sec: 1 * 86_400, size_bytes: 2 * mb, pinned: true },
            PruneCandidate { mtime_sec: 2 * 86_400, size_bytes: 2 * mb, pinned: false },
            PruneCandidate { mtime_sec: 8 * 86_400, size_bytes: 2 * mb, pinned: false },
            PruneCandidate { mtime_sec: 9 * 86_400, size_bytes: 2 * mb, pinned: false },
        ];
        // keep_days = 5 drops idx 1 (age 8d), spares idx 0 (pinned).
        // Remaining bytes = 6 MB (idx 0, 2, 3). max_total_mb = 4 drops idx 2 (oldest unpinned).
        let pruned = select_pruned_sessions(&sessions, now, 5, 4);
        assert_eq!(pruned, vec![1, 2]);
        assert!(select_pruned_sessions(&sessions, now, 0, 0).is_empty());
    }

    #[test]
    fn parse_cx_and_legacy_and_fuzz_safety() {
        let s = sample_stamp();
        let mut buf = Vec::from(b"\xEF\xBB\xBF".as_slice());
        buf.extend_from_slice(format_cx_header(&s, "TestRealm", "Valen").as_bytes());
        buf.extend_from_slice(format_cx_resume(&s, "").as_bytes());
        buf.extend_from_slice(
            format_cx_line(&s, CH_TALK, "Valen: Hello\nworld", "Valen", "", true, "po_el_m_02_t").as_bytes(),
        );
        buf.extend_from_slice(
            format_cx_line(&s, CH_DM | CH_TELL, "Watch out", "DM Bob", "", false, "").as_bytes(),
        );
        buf.extend_from_slice(format_cx_area(&s, "Tavern").as_bytes());

        let (hdr, lines) = parse_log_buffer(&buf);
        assert!(hdr.is_cx && !hdr.is_legacy);
        assert_eq!(hdr.server, "TestRealm");
        assert_eq!(hdr.character, "Valen");
        assert_eq!(hdr.format, "v1");
        assert_eq!((hdr.year, hdr.month, hdr.day), (2026, 12, 5));
        assert_eq!(lines.len(), 3);

        let l0 = &lines[0];
        assert_eq!(l0.channel, CH_TALK);
        assert_eq!((l0.hour, l0.minute, l0.second), (16, 7, 9));
        let l0_text = &buf[l0.byte_start as usize..(l0.byte_start + l0.byte_len) as usize];
        assert_eq!(l0_text, b"[16:07:09] [Talk] [@po_el_m_02_t] Valen: Hello\n    | world");
        let l0_po = &buf[l0.portrait_start as usize..(l0.portrait_start + l0.portrait_len) as usize];
        assert_eq!(l0_po, b"po_el_m_02_t");
        let l0_spk = &buf[l0.speaker_start as usize..(l0.speaker_start + l0.speaker_len) as usize];
        assert_eq!(l0_spk, b"Valen");

        let l1 = &lines[1];
        assert_eq!(l1.channel, CH_DM | CH_TELL);
        assert_eq!(l1.portrait_len, 0);
        let l1_spk = &buf[l1.speaker_start as usize..(l1.speaker_start + l1.speaker_len) as usize];
        assert_eq!(l1_spk, b"DM Bob");

        assert_eq!(lines[2].channel, CH_AREA);

        let legacy = b"[CHAT WINDOW TEXT] [Sat Dec  5 16:07:09] Alice: Hi there\r\n\
[CHAT WINDOW TEXT] [Sat Dec  5 16:07:10] Bob attacks Goblin: *hit*\n\
[CHAT WINDOW TEXT] [Sat Dec  5 16:07:11] Eve: [Whisper] psst\n\
[CHAT WINDOW TEXT] [Sat Dec  5 16:07:12] Experience Gained: 50\n\
[CHAT WINDOW TEXT] [Sat Dec  5 16:07:13] Server restart in 5m\n\
[CHAT WINDOW TEXT] [Sat Dec  5 16:07:14] Invalid \xFF\xFE bytes: ok\n";
        let (lhdr, llines) = parse_log_buffer(legacy);
        assert!(!lhdr.is_cx && lhdr.is_legacy);
        assert_eq!(llines.len(), 6);
        assert_eq!(llines[0].channel, CH_TALK);
        assert_eq!(
            &legacy[llines[0].speaker_start as usize..(llines[0].speaker_start + llines[0].speaker_len) as usize],
            b"Alice"
        );
        assert_eq!(llines[1].channel, CH_COMBAT);
        assert_eq!(llines[2].channel, CH_WHISPER);
        assert_eq!(
            &legacy[llines[2].speaker_start as usize..(llines[2].speaker_start + llines[2].speaker_len) as usize],
            b"Eve"
        );
        assert_eq!(llines[3].channel, CH_FEEDBACK);
        assert_eq!(llines[4].channel, CH_SERVER);

        // Edge cases: empty, truncated, invalid UTF-8.
        let (eh, el) = parse_log_buffer(b"");
        assert!(!eh.is_cx && !eh.is_legacy && el.is_empty());
        let (_, _) = parse_log_buffer(b"# NWNCX:EE Chat Log\n# Server: \xFF\n[12");
        let (_, _) = parse_log_buffer(b"[CHAT WINDOW TEXT] [");
        let (_, _) = parse_log_buffer(b"[01:02:03] [Talk");
    }

    #[test]
    fn context_rows_merge_and_insert_dividers() {
        assert!(build_context_rows(0, &[0], 2).is_empty());
        assert!(build_context_rows(10, &[], 2).is_empty());

        let rows = build_context_rows(10, &[1, 3, 8], 1);
        let compact: Vec<(u32, bool, bool, bool)> = rows
            .iter()
            .map(|r| (r.line_index, r.is_match, r.is_context, r.is_divider))
            .collect();
        assert_eq!(
            compact,
            vec![
                (0, false, true, false),
                (1, true, false, false),
                (2, false, true, false),
                (3, true, false, false),
                (4, false, true, false),
                (u32::MAX, false, false, true),
                (7, false, true, false),
                (8, true, false, false),
                (9, false, true, false),
            ]
        );
    }
}
