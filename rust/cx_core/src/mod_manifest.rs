//! Optional package manifests (`cx-mod.toml`, `manifest.json`), git metadata helpers,
//! non-asset ignore filters, dependency/order validation, and topological auto-sorting.
//!
//! Pure `no_std + alloc` module so host, FFI, and unit tests share one deterministic implementation.

use alloc::borrow::Cow;
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

/// Optional package metadata parsed from `cx-mod.toml` or `manifest.json`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ModManifest {
    pub id: Option<String>,
    pub name: Option<String>,
    pub version: Option<String>,
    pub author: Option<String>,
    pub description: Option<String>,
    pub tags: Vec<String>,
    pub priority: Option<i32>,
    pub requires: Vec<String>,
    pub load_after: Vec<String>,
    pub load_before: Vec<String>,
    pub incompatible: Vec<String>,
    pub ignore: Vec<String>,
}

/// Classification of a dependency, incompatibility, or load-order diagnostic.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DepIssueKind {
    MissingRequired,
    IncompatibleActive,
    OrderViolation,
    CycleDetected,
}

/// One validation diagnostic emitted for an active mod package.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DepIssue {
    pub kind: DepIssueKind,
    pub mod_uid: String,
    pub target: String,
    pub message: String,
}

/// Input node for dependency validation and topological auto-sort.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DepNode {
    pub uid: String,
    pub manifest_id: Option<String>,
    pub display_name: String,
    pub priority: i32,
    pub requires: Vec<String>,
    pub load_after: Vec<String>,
    pub load_before: Vec<String>,
    pub incompatible: Vec<String>,
}

/// Parse an optional `cx-mod.toml` manifest (no external TOML crate required).
///
/// Supports top-level and `[package]` / `[mod]` keys, `#` comments outside quotes,
/// strings (`"..."`, `'...'`, `"""..."""`, `'''...'''`), signed integers (`priority`), and single/multi-line string arrays.
pub fn parse_cx_mod_toml(text: &str) -> Result<ModManifest, String> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut out = ModManifest::default();
    let mut section_active = true;
    let lines: Vec<&str> = text.lines().collect();
    let mut i = 0usize;

    while i < lines.len() {
        let raw_line = lines[i];
        let trim_start = raw_line.trim_start();
        if trim_start.is_empty() || trim_start.starts_with('#') {
            i += 1;
            continue;
        }
        if trim_start.starts_with('[') {
            let stripped = strip_toml_comment(trim_start).trim();
            i += 1;
            if stripped.starts_with("[[") && stripped.ends_with("]]") {
                section_active = false;
                continue;
            }
            if stripped.starts_with('[') && stripped.ends_with(']') && !stripped.starts_with("[[") {
                let sec = stripped[1..stripped.len() - 1].trim();
                section_active = sec.eq_ignore_ascii_case("package") || sec.eq_ignore_ascii_case("mod");
                continue;
            }
            if !section_active {
                continue;
            }
            return Err(format!("invalid line in cx-mod.toml: {stripped}"));
        }

        let Some(eq_idx) = raw_line.find('=') else {
            i += 1;
            if !section_active {
                continue;
            }
            let stripped = strip_toml_comment(raw_line).trim();
            return Err(format!("invalid line in cx-mod.toml: {stripped}"));
        };
        let key_part = &raw_line[..eq_idx];
        if strip_toml_comment(key_part).len() != key_part.len() {
            // '#' appeared before '=' (should have been caught above if leading, or invalid syntax).
            i += 1;
            if !section_active {
                continue;
            }
            return Err(format!("invalid line in cx-mod.toml: {}", strip_toml_comment(raw_line).trim()));
        }
        let key = key_part.trim();
        let rhs_raw = raw_line[eq_idx + 1..].trim_start();
        i += 1;

        let val_buf = if rhs_raw.starts_with("\"\"\"") || rhs_raw.starts_with("'''") {
            match collect_toml_multiline_string(rhs_raw, &lines, &mut i) {
                Ok(v) => v,
                Err(e) => {
                    if !section_active {
                        continue;
                    }
                    return Err(e);
                }
            }
        } else {
            let mut quote_state = TomlQuoteState::None;
            let first = strip_toml_comment_stateful(rhs_raw, &mut quote_state);
            let mut buf = if quote_state == TomlQuoteState::None {
                first.trim().to_string()
            } else {
                first.trim_start().to_string()
            };
            // Accumulate multiline arrays until balanced outside quotes.
            if buf.starts_with('[') && !has_closed_array(&buf) {
                while i < lines.len() && !has_closed_array(&buf) {
                    let was_multiline = quote_state != TomlQuoteState::None;
                    let stripped = strip_toml_comment_stateful(lines[i], &mut quote_state);
                    i += 1;
                    if was_multiline {
                        buf.push('\n');
                        let piece = if quote_state == TomlQuoteState::None {
                            stripped.trim_end()
                        } else {
                            stripped
                        };
                        buf.push_str(piece);
                    } else {
                        let s = stripped.trim_start();
                        let s = if quote_state == TomlQuoteState::None {
                            s.trim_end()
                        } else {
                            s
                        };
                        if !s.is_empty() || quote_state != TomlQuoteState::None {
                            buf.push(' ');
                            buf.push_str(s);
                        }
                    }
                }
                if !has_closed_array(&buf) {
                    if !section_active {
                        continue;
                    }
                    return Err(format!("unclosed array for key '{key}' in cx-mod.toml"));
                }
            }
            buf
        };

        if !section_active {
            continue;
        }
        if key.is_empty() {
            return Err(format!(
                "empty key in cx-mod.toml: {}",
                strip_toml_comment(raw_line).trim()
            ));
        }

        apply_manifest_toml_field(&mut out, key, val_buf.trim())?;
    }

    cap_manifest_lists(&mut out);
    Ok(out)
}

/// Most entries a manifest list field keeps: real packages list a handful, and the scanner tests every file
/// against every `ignore` pattern, so an unbounded list from a Workshop item would stall the boot scan.
const MAX_MANIFEST_LIST_ENTRIES: usize = 64;
/// Longest manifest list entry kept, in bytes: package ids and ignore globs are short, and glob cost grows with length.
const MAX_MANIFEST_LIST_ITEM_BYTES: usize = 128;

/// Drop over-long entries and keep at most [`MAX_MANIFEST_LIST_ENTRIES`] per list field; `ignore` patterns are
/// also normalised once here (trimmed, `\\` to `/`, lowercase) so per-file matching borrows them as they are.
fn cap_manifest_lists(out: &mut ModManifest) {
    for list in [
        &mut out.tags,
        &mut out.requires,
        &mut out.load_after,
        &mut out.load_before,
        &mut out.incompatible,
        &mut out.ignore,
    ] {
        list.retain(|s| s.len() <= MAX_MANIFEST_LIST_ITEM_BYTES);
        list.truncate(MAX_MANIFEST_LIST_ENTRIES);
    }
    for pat in &mut out.ignore {
        if let Cow::Owned(n) = normalize_ignore_pattern(pat) {
            *pat = n;
        }
    }
    out.ignore.retain(|p| !p.is_empty());
}

/// An `ignore` pattern trimmed, with `\\` as `/` and ASCII lowercase; borrowed when it already is.
fn normalize_ignore_pattern(pat: &str) -> Cow<'_, str> {
    let t = pat.trim();
    if t.len() == pat.len() && !t.bytes().any(|b| b == b'\\' || b.is_ascii_uppercase()) {
        return Cow::Borrowed(pat);
    }
    Cow::Owned(t.replace('\\', "/").to_ascii_lowercase())
}

fn collect_toml_multiline_string(
    first_rhs: &str,
    lines: &[&str],
    line_idx: &mut usize,
) -> Result<String, String> {
    let is_basic = first_rhs.starts_with("\"\"\"");
    let quote_b = if is_basic { b'"' } else { b'\'' };
    let delim = if is_basic { "\"\"\"" } else { "'''" };
    let mut raw_body = String::from(&first_rhs[3..]);

    let mut scan_pos = 0usize;
    let mut escape = false;
    loop {
        let bytes = raw_body.as_bytes();
        let mut closed_end: Option<usize> = None;
        while scan_pos < bytes.len() {
            let b = bytes[scan_pos];
            if is_basic && escape {
                escape = false;
                scan_pos += 1;
                continue;
            }
            if is_basic && b == b'\\' {
                escape = true;
                scan_pos += 1;
                continue;
            }
            if b == quote_b {
                let mut run = 1usize;
                while scan_pos + run < bytes.len() && bytes[scan_pos + run] == quote_b {
                    run += 1;
                }
                if run >= 3 {
                    if run > 5 {
                        return Err(String::from("too many consecutive quotes in multiline TOML string"));
                    }
                    closed_end = Some(scan_pos + run);
                    break;
                }
                scan_pos += run;
                continue;
            }
            scan_pos += 1;
        }

        if let Some(close_at) = closed_end {
            let trailing = raw_body[close_at..].trim();
            if !trailing.is_empty() && !trailing.starts_with('#') {
                return Err(format!("unexpected trailing tokens after multiline string: {trailing}"));
            }
            let inner_and_close = &raw_body[..close_at];
            return Ok(format!("{delim}{inner_and_close}"));
        }

        if *line_idx >= lines.len() {
            return Err(String::from("unterminated multiline string in cx-mod.toml"));
        }
        raw_body.push('\n');
        raw_body.push_str(lines[*line_idx]);
        *line_idx += 1;
        // Preserve `escape` ONLY for line-ending backslash trimming when parsing; for delimiter scanning across lines a newline resets escape.
        escape = false;
    }
}

fn apply_manifest_toml_field(out: &mut ModManifest, key: &str, val: &str) -> Result<(), String> {
    match key {
        "id" => out.id = parse_opt_nonempty_toml_string(val)?,
        "name" => {
            if let Some(n) = parse_opt_nonempty_toml_string(val)? {
                out.name = Some(n);
            }
        }
        "title" => {
            let t = parse_opt_nonempty_toml_string(val)?;
            if out.name.is_none() {
                out.name = t;
            }
        }
        "version" => out.version = parse_opt_nonempty_toml_string(val)?,
        "author" => out.author = parse_opt_nonempty_toml_string(val)?,
        "description" => out.description = parse_opt_nonempty_toml_string(val)?,
        "priority" => {
            let n = val
                .parse::<i32>()
                .map_err(|_| format!("invalid integer for priority: {val}"))?;
            out.priority = Some(n);
        }
        "tags" => {
            out.tags = if val.starts_with('[') {
                parse_toml_string_array(val)?
            } else {
                split_csv_nonempty(&parse_toml_string(val)?)
            };
        }
        "requires" | "dependencies" => out.requires = parse_toml_string_array(val)?,
        "load_after" | "loadAfter" => out.load_after = parse_toml_string_array(val)?,
        "load_before" | "loadBefore" => out.load_before = parse_toml_string_array(val)?,
        "incompatible" | "conflicts" => out.incompatible = parse_toml_string_array(val)?,
        "ignore" => out.ignore = parse_toml_string_array(val)?,
        _ => {}
    }
    Ok(())
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TomlQuoteState {
    None,
    TripleDouble,
    TripleSingle,
}

fn strip_toml_comment(line: &str) -> &str {
    let mut state = TomlQuoteState::None;
    strip_toml_comment_stateful(line, &mut state)
}

fn strip_toml_comment_stateful<'a>(line: &'a str, state: &mut TomlQuoteState) -> &'a str {
    let b = line.as_bytes();
    let mut in_double = false;
    let mut in_single = false;
    let mut escape = false;
    let mut idx = 0usize;
    while idx < b.len() {
        let ch = b[idx];
        if escape {
            escape = false;
            idx += 1;
            continue;
        }
        match *state {
            TomlQuoteState::TripleDouble => {
                if ch == b'\\' {
                    escape = true;
                    idx += 1;
                } else if b[idx..].starts_with(b"\"\"\"") {
                    while idx < b.len() && b[idx] == b'"' {
                        idx += 1;
                    }
                    *state = TomlQuoteState::None;
                } else {
                    idx += 1;
                }
                continue;
            }
            TomlQuoteState::TripleSingle => {
                if b[idx..].starts_with(b"'''") {
                    while idx < b.len() && b[idx] == b'\'' {
                        idx += 1;
                    }
                    *state = TomlQuoteState::None;
                } else {
                    idx += 1;
                }
                continue;
            }
            TomlQuoteState::None => {}
        }
        if in_double {
            if ch == b'\\' {
                escape = true;
            } else if ch == b'"' {
                in_double = false;
            }
        } else if in_single {
            if ch == b'\'' {
                in_single = false;
            }
        } else if b[idx..].starts_with(b"\"\"\"") {
            *state = TomlQuoteState::TripleDouble;
            idx += 3;
            continue;
        } else if b[idx..].starts_with(b"'''") {
            *state = TomlQuoteState::TripleSingle;
            idx += 3;
            continue;
        } else if ch == b'"' {
            in_double = true;
        } else if ch == b'\'' {
            in_single = true;
        } else if ch == b'#' {
            return &line[..idx];
        }
        idx += 1;
    }
    line
}

fn has_closed_array(s: &str) -> bool {
    let b = s.as_bytes();
    let mut depth = 0i32;
    let mut in_double = false;
    let mut in_single = false;
    let mut in_triple_double = false;
    let mut in_triple_single = false;
    let mut escape = false;
    let mut k = 0usize;
    while k < b.len() {
        let ch = b[k];
        if escape {
            escape = false;
            k += 1;
            continue;
        }
        if in_triple_double {
            if ch == b'\\' {
                escape = true;
                k += 1;
            } else if b[k..].starts_with(b"\"\"\"") {
                while k < b.len() && b[k] == b'"' {
                    k += 1;
                }
                in_triple_double = false;
            } else {
                k += 1;
            }
            continue;
        }
        if in_triple_single {
            if b[k..].starts_with(b"'''") {
                while k < b.len() && b[k] == b'\'' {
                    k += 1;
                }
                in_triple_single = false;
            } else {
                k += 1;
            }
            continue;
        }
        if in_double {
            if ch == b'\\' {
                escape = true;
            } else if ch == b'"' {
                in_double = false;
            }
        } else if in_single {
            if ch == b'\'' {
                in_single = false;
            }
        } else if b[k..].starts_with(b"\"\"\"") {
            in_triple_double = true;
            k += 3;
            continue;
        } else if b[k..].starts_with(b"'''") {
            in_triple_single = true;
            k += 3;
            continue;
        } else {
            match ch {
                b'"' => in_double = true,
                b'\'' => in_single = true,
                b'[' => depth += 1,
                b']' => {
                    depth -= 1;
                    if depth == 0 {
                        return true;
                    }
                }
                _ => {}
            }
        }
        k += 1;
    }
    false
}

fn parse_opt_nonempty_toml_string(val: &str) -> Result<Option<String>, String> {
    let s = parse_toml_string(val)?;
    let t = s.trim();
    Ok(if t.is_empty() { None } else { Some(t.to_string()) })
}

fn has_unescaped_triple_quote(inner: &str, quote: u8, allow_escapes: bool) -> bool {
    let b = inner.as_bytes();
    let mut esc = false;
    let mut run = 0usize;
    for &ch in b {
        if allow_escapes && esc {
            esc = false;
            run = 0;
            continue;
        }
        if allow_escapes && ch == b'\\' {
            esc = true;
            run = 0;
            continue;
        }
        if ch == quote {
            run += 1;
            if run >= 3 {
                return true;
            }
        } else {
            run = 0;
        }
    }
    false
}

fn parse_toml_string(val: &str) -> Result<String, String> {
    let val = val.trim();
    if let Some(inner) = val.strip_prefix("\"\"\"").and_then(|s| s.strip_suffix("\"\"\""))
        && val.len() >= 6
    {
        if has_unescaped_triple_quote(inner, b'"', true) {
            return Err(format!("unexpected triple quote inside string: {val}"));
        }
        return unescape_quoted(
            inner.strip_prefix('\n').or_else(|| inner.strip_prefix("\r\n")).unwrap_or(inner),
            true,
            true,
        );
    }
    if let Some(inner) = val.strip_prefix("'''").and_then(|s| s.strip_suffix("'''"))
        && val.len() >= 6
    {
        if has_unescaped_triple_quote(inner, b'\'', false) {
            return Err(format!("unexpected triple quote inside literal string: {val}"));
        }
        let trimmed = inner.strip_prefix('\n').or_else(|| inner.strip_prefix("\r\n")).unwrap_or(inner);
        return Ok(trimmed.to_string());
    }
    if let Some(inner) = val.strip_prefix('"').and_then(|s| s.strip_suffix('"'))
        && val.len() >= 2
    {
        let mut esc = false;
        for ch in inner.bytes() {
            if esc {
                esc = false;
            } else if ch == b'\\' {
                esc = true;
            } else if ch == b'"' {
                return Err(format!("unexpected quote inside string: {val}"));
            }
        }
        if esc {
            return Err(format!("dangling backslash in string: {val}"));
        }
        return unescape_quoted(inner, true, false);
    }
    if let Some(inner) = val.strip_prefix('\'').and_then(|s| s.strip_suffix('\''))
        && val.len() >= 2
        && !inner.contains('\'')
    {
        return Ok(inner.to_string());
    }
    Err(format!("expected quoted string, got: {val}"))
}

fn parse_toml_string_array(val: &str) -> Result<Vec<String>, String> {
    let val = val.trim();
    let inner = val
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .ok_or_else(|| format!("expected array [...], got: {val}"))?;
    let mut items = Vec::new();
    let b = inner.as_bytes();
    let mut idx = 0usize;
    while idx < b.len() {
        while idx < b.len() && (b[idx].is_ascii_whitespace() || b[idx] == b',') {
            idx += 1;
        }
        if idx >= b.len() {
            break;
        }
        let quote = b[idx];
        if quote != b'"' && quote != b'\'' {
            return Err(format!("expected quoted array item near: {}", &inner[idx..]));
        }
        let parsed = if b[idx..].starts_with(b"\"\"\"") || b[idx..].starts_with(b"'''") {
            let is_basic = quote == b'"';
            idx += 3;
            let start = idx;
            let mut escape = false;
            let mut closed_inner_end: Option<usize> = None;
            while idx < b.len() {
                if is_basic && escape {
                    escape = false;
                    idx += 1;
                    continue;
                }
                if is_basic && b[idx] == b'\\' {
                    escape = true;
                    idx += 1;
                    continue;
                }
                if b[idx] == quote {
                    let mut run = 1usize;
                    while idx + run < b.len() && b[idx + run] == quote {
                        run += 1;
                    }
                    if run >= 3 {
                        if run > 5 {
                            return Err(String::from("too many consecutive quotes in array string"));
                        }
                        closed_inner_end = Some(idx + (run - 3));
                        idx += run;
                        break;
                    }
                    idx += run;
                    continue;
                }
                idx += 1;
            }
            let inner_end = closed_inner_end
                .ok_or_else(|| String::from("unterminated multiline string inside array"))?;
            let raw_item = inner[start..inner_end]
                .strip_prefix('\n')
                .or_else(|| inner[start..inner_end].strip_prefix("\r\n"))
                .unwrap_or(&inner[start..inner_end]);
            if is_basic {
                unescape_quoted(raw_item, true, true)?
            } else {
                raw_item.to_string()
            }
        } else {
            idx += 1;
            let start = idx;
            let mut escape = false;
            while idx < b.len() {
                if quote == b'"' && escape {
                    escape = false;
                    idx += 1;
                    continue;
                }
                if quote == b'"' && b[idx] == b'\\' {
                    escape = true;
                    idx += 1;
                    continue;
                }
                if b[idx] == quote {
                    break;
                }
                idx += 1;
            }
            if idx >= b.len() {
                return Err(String::from("unterminated string inside array"));
            }
            let raw_item = &inner[start..idx];
            idx += 1;
            if quote == b'"' {
                unescape_quoted(raw_item, true, false)?
            } else {
                raw_item.to_string()
            }
        };
        let t = parsed.trim();
        if !t.is_empty() {
            items.push(t.to_string());
        }
    }
    Ok(items)
}

fn parse_hex4(chars: &mut core::str::Chars<'_>) -> Option<u16> {
    let mut v = 0u16;
    for _ in 0..4 {
        let ch = chars.next()?;
        let d = ch.to_digit(16)? as u16;
        v = (v << 4) | d;
    }
    Some(v)
}

fn unescape_quoted(raw: &str, fail_on_trailing_bs: bool, allow_line_cont: bool) -> Result<String, String> {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars();
    while let Some(ch) = chars.next() {
        if ch != '\\' {
            out.push(ch);
            continue;
        }
        let Some(esc) = chars.next() else {
            if fail_on_trailing_bs {
                return Err(String::from("dangling backslash in string"));
            }
            out.push('\\');
            break;
        };
        match esc {
            'n' => out.push('\n'),
            'r' => out.push('\r'),
            't' => out.push('\t'),
            'b' => out.push('\x08'),
            'f' => out.push('\x0c'),
            '"' => out.push('"'),
            '\\' => out.push('\\'),
            '/' => out.push('/'),
            'u' => {
                let u1 = parse_hex4(&mut chars)
                    .ok_or_else(|| String::from("invalid \\uXXXX escape in string"))?;
                if (0xD800..=0xDBFF).contains(&u1) {
                    let save = chars.clone();
                    if chars.next() == Some('\\')
                        && chars.next() == Some('u')
                        && let Some(u2) = parse_hex4(&mut chars)
                        && (0xDC00..=0xDFFF).contains(&u2)
                    {
                        let cp = 0x10000 + (((u1 as u32 - 0xD800) << 10) | (u2 as u32 - 0xDC00));
                        if let Some(c) = char::from_u32(cp) {
                            out.push(c);
                        }
                    } else {
                        chars = save;
                        out.push('\u{FFFD}');
                    }
                } else if let Some(c) = char::from_u32(u1 as u32) {
                    out.push(c);
                } else {
                    out.push('\u{FFFD}');
                }
            }
            'U' => {
                let hi = parse_hex4(&mut chars)
                    .ok_or_else(|| String::from("invalid \\UXXXXXXXX escape in string"))?
                    as u32;
                let lo = parse_hex4(&mut chars)
                    .ok_or_else(|| String::from("invalid \\UXXXXXXXX escape in string"))?
                    as u32;
                let cp = (hi << 16) | lo;
                let ch = char::from_u32(cp)
                    .ok_or_else(|| format!("invalid \\U{cp:08X} unicode scalar in string"))?;
                out.push(ch);
            }
            c if allow_line_cont && matches!(c, ' ' | '\t' | '\r' | '\n') => {
                let mut rest = chars.clone();
                let mut saw_nl = c == '\n';
                if !saw_nl {
                    if c == '\r' {
                        if rest.clone().next() == Some('\n') {
                            rest.next();
                            saw_nl = true;
                        }
                    } else {
                        while let Some(next) = rest.clone().next() {
                            if matches!(next, ' ' | '\t') {
                                rest.next();
                            } else {
                                break;
                            }
                        }
                        if rest.clone().next() == Some('\n') {
                            rest.next();
                            saw_nl = true;
                        } else if rest.clone().next() == Some('\r') {
                            rest.next();
                            if rest.clone().next() == Some('\n') {
                                rest.next();
                                saw_nl = true;
                            }
                        }
                    }
                }
                if saw_nl {
                    while let Some(next) = rest.clone().next() {
                        if matches!(next, ' ' | '\t' | '\r' | '\n') {
                            rest.next();
                        } else {
                            break;
                        }
                    }
                    chars = rest;
                } else {
                    out.push('\\');
                    out.push(c);
                }
            }
            other => {
                out.push('\\');
                out.push(other);
            }
        }
    }
    Ok(out)
}

fn split_csv_nonempty(s: &str) -> Vec<String> {
    s.split(',')
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(str::to_string)
        .collect()
}

/// Parse a `manifest.json` object into [`ModManifest`].
pub fn parse_manifest_json(text: &str) -> Result<ModManifest, String> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text).trim();
    let b = text.as_bytes();
    if !b.starts_with(b"{") {
        return Err(String::from("manifest.json root must be a JSON object"));
    }
    let mut out = ModManifest::default();
    let mut i = 1usize;
    skip_ws(b, &mut i);
    if i < b.len() && b[i] == b'}' {
        i += 1;
        skip_ws(b, &mut i);
        if i != b.len() {
            return Err(format!("unexpected trailing tokens in manifest.json: {}", &text[i..]));
        }
        return Ok(out);
    }

    loop {
        skip_ws(b, &mut i);
        let key = parse_json_str(b, &mut i)?;
        skip_ws(b, &mut i);
        if i >= b.len() || b[i] != b':' {
            return Err(format!("expected ':' after key '{key}' in manifest.json"));
        }
        i += 1;
        skip_ws(b, &mut i);
        match key.as_str() {
            "id" => out.id = parse_json_opt_str_or_skip(b, &mut i)?,
            "name" | "title" => {
                let val = parse_json_opt_str_or_skip(b, &mut i)?;
                if val.is_some() && (key == "name" || out.name.is_none()) {
                    out.name = val;
                }
            }
            "version" => out.version = parse_json_opt_str_or_skip(b, &mut i)?,
            "author" => out.author = parse_json_opt_str_or_skip(b, &mut i)?,
            "description" => out.description = parse_json_opt_str_or_skip(b, &mut i)?,
            "priority" => out.priority = parse_json_opt_i32_or_skip(b, &mut i)?,
            "tags" => {
                if i < b.len() && b[i] == b'"' {
                    let s = parse_json_str(b, &mut i)?;
                    out.tags = split_csv_nonempty(&s);
                } else {
                    out.tags = parse_json_str_array(b, &mut i)?;
                }
            }
            "requires" | "dependencies" => out.requires = parse_json_str_array(b, &mut i)?,
            "load_after" | "loadAfter" => out.load_after = parse_json_str_array(b, &mut i)?,
            "load_before" | "loadBefore" => out.load_before = parse_json_str_array(b, &mut i)?,
            "incompatible" | "conflicts" => out.incompatible = parse_json_str_array(b, &mut i)?,
            "ignore" => out.ignore = parse_json_str_array(b, &mut i)?,
            _ => skip_json_value(b, &mut i)?,
        }
        skip_ws(b, &mut i);
        if i >= b.len() {
            return Err(String::from("unexpected EOF inside manifest.json"));
        }
        if b[i] == b',' {
            i += 1;
            continue;
        }
        if b[i] == b'}' {
            i += 1;
            skip_ws(b, &mut i);
            if i != b.len() {
                return Err(format!("unexpected trailing tokens in manifest.json: {}", &text[i..]));
            }
            break;
        }
        return Err(String::from("expected ',' or '}' in manifest.json"));
    }

    cap_manifest_lists(&mut out);
    Ok(out)
}

fn skip_ws(b: &[u8], i: &mut usize) {
    while *i < b.len() && b[*i].is_ascii_whitespace() {
        *i += 1;
    }
}

fn parse_json_str(b: &[u8], i: &mut usize) -> Result<String, String> {
    if *i >= b.len() || b[*i] != b'"' {
        return Err(String::from("expected JSON string"));
    }
    *i += 1;
    let start = *i;
    let mut esc = false;
    while *i < b.len() {
        if esc {
            esc = false;
            *i += 1;
            continue;
        }
        if b[*i] == b'\\' {
            esc = true;
            *i += 1;
            continue;
        }
        if b[*i] == b'"' {
            let slice = core::str::from_utf8(&b[start..*i])
                .map_err(|_| String::from("invalid UTF-8 in JSON string"))?;
            *i += 1;
            return unescape_quoted(slice, true, false);
        }
        *i += 1;
    }
    Err(String::from("unterminated JSON string"))
}

fn parse_json_opt_str_or_skip(b: &[u8], i: &mut usize) -> Result<Option<String>, String> {
    if *i < b.len() && b[*i] == b'"' {
        let s = parse_json_str(b, i)?;
        let t = s.trim();
        Ok(if t.is_empty() { None } else { Some(t.to_string()) })
    } else {
        skip_json_value(b, i)?;
        Ok(None)
    }
}

fn parse_json_opt_i32_or_skip(b: &[u8], i: &mut usize) -> Result<Option<i32>, String> {
    if *i < b.len() && (b[*i] == b'-' || b[*i].is_ascii_digit()) {
        let start = *i;
        while *i < b.len()
            && !b[*i].is_ascii_whitespace()
            && b[*i] != b','
            && b[*i] != b'}'
            && b[*i] != b']'
        {
            *i += 1;
        }
        let s = core::str::from_utf8(&b[start..*i]).unwrap_or("");
        if let Ok(n) = s.parse::<i32>() {
            return Ok(Some(n));
        }
        if s.contains('.') || s.contains('e') || s.contains('E') {
            return Ok(None);
        }
        return Err(format!("invalid JSON integer: {s}"));
    }
    skip_json_value(b, i)?;
    Ok(None)
}

fn parse_json_str_array(b: &[u8], i: &mut usize) -> Result<Vec<String>, String> {
    if *i >= b.len() || b[*i] != b'[' {
        skip_json_value(b, i)?;
        return Ok(Vec::new());
    }
    *i += 1;
    let mut out = Vec::new();
    skip_ws(b, i);
    if *i < b.len() && b[*i] == b']' {
        *i += 1;
        return Ok(out);
    }
    loop {
        skip_ws(b, i);
        if *i < b.len() && b[*i] == b'"' {
            let s = parse_json_str(b, i)?;
            let t = s.trim();
            if !t.is_empty() {
                out.push(t.to_string());
            }
        } else {
            skip_json_value(b, i)?;
        }
        skip_ws(b, i);
        if *i >= b.len() {
            return Err(String::from("unterminated JSON array"));
        }
        if b[*i] == b',' {
            *i += 1;
            continue;
        }
        if b[*i] == b']' {
            *i += 1;
            return Ok(out);
        }
        return Err(String::from("expected ',' or ']' in JSON array"));
    }
}

fn skip_json_value(b: &[u8], i: &mut usize) -> Result<(), String> {
    skip_ws(b, i);
    if *i >= b.len() {
        return Err(String::from("unexpected EOF in JSON value"));
    }
    match b[*i] {
        b'"' => {
            let _ = parse_json_str(b, i)?;
            Ok(())
        }
        b'{' | b'[' => {
            let mut depth = 0i32;
            let mut in_str = false;
            let mut esc = false;
            while *i < b.len() {
                let c = b[*i];
                *i += 1;
                if esc {
                    esc = false;
                    continue;
                }
                if in_str {
                    if c == b'\\' {
                        esc = true;
                    } else if c == b'"' {
                        in_str = false;
                    }
                    continue;
                }
                match c {
                    b'"' => in_str = true,
                    b'{' | b'[' => depth += 1,
                    b'}' | b']' => {
                        depth -= 1;
                        if depth == 0 {
                            return Ok(());
                        }
                    }
                    _ => {}
                }
            }
            Err(String::from("unterminated JSON container"))
        }
        _ => {
            let start = *i;
            while *i < b.len()
                && !b[*i].is_ascii_whitespace()
                && b[*i] != b','
                && b[*i] != b'}'
                && b[*i] != b']'
            {
                *i += 1;
            }
            if *i == start {
                return Err(String::from("empty JSON token"));
            }
            Ok(())
        }
    }
}

/// Escape double quotes, backslashes, and control characters for TOML basic string output.
fn escape_toml_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

/// Render a clean starter `cx-mod.toml` file for a package folder.
pub fn generate_starter_toml(slug: &str, display_title: &str) -> String {
    let clean_slug = escape_toml_str(slug.trim());
    let clean_title = escape_toml_str(if display_title.trim().is_empty() {
        slug.trim()
    } else {
        display_title.trim()
    });
    format!(
        "# CX Mod & Asset Manager manifest\n\
         # Load-order note: CX uses top-wins priority. `load_after = [\"other\"]` places this mod ABOVE \"other\".\n\
         id = \"{clean_slug}\"\n\
         name = \"{clean_title}\"\n\
         version = \"0.1.0\"\n\
         author = \"\"\n\
         description = \"\"\n\
         tags = []\n\
         # priority = 0\n\
         # requires = []\n\
         # load_after = []\n\
         # load_before = []\n\
         # incompatible = []\n\
         # ignore = [\"*.psd\", \"docs/*\"]\n"
    )
}

/// Extract a git branch or 7-char short SHA from the contents of `.git/HEAD`.
pub fn parse_git_head(content: &str) -> Option<String> {
    let s = content.trim();
    if s.is_empty() {
        return None;
    }
    if let Some(rest) = s.strip_prefix("ref:") {
        let r = rest.trim();
        let branch = r
            .strip_prefix("refs/heads/")
            .or_else(|| r.strip_prefix("refs/"))
            .unwrap_or(r)
            .trim();
        return if branch.is_empty() {
            None
        } else {
            Some(branch.to_string())
        };
    }
    if s.len() >= 7 && s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Some(s[..7].to_ascii_lowercase());
    }
    None
}

/// Parse a `.git` worktree/submodule file's `gitdir: <path>` pointer.
pub fn parse_gitdir_pointer(content: &str) -> Option<String> {
    for line in content.lines() {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix("gitdir:") {
            let p = rest.trim();
            if !p.is_empty() {
                return Some(p.to_string());
            }
        }
    }
    None
}

/// True when a directory entry name should never be descended into by package scanners/watchers.
pub fn is_ignored_dir_name(name: &str) -> bool {
    let t = name.trim();
    t.is_empty()
        || t.starts_with('.')
        || t.eq_ignore_ascii_case("node_modules")
        || t.eq_ignore_ascii_case("__MACOSX")
        || t.eq_ignore_ascii_case("__pycache__")
}

/// True when a filename is VCS/editor/manifest metadata or matches a leaf pattern in `extra_patterns`.
pub fn is_ignored_file_name(name: &str, extra_patterns: &[String]) -> bool {
    let t = name.trim();
    if t.is_empty() || t.starts_with('.') {
        return true;
    }
    if t.eq_ignore_ascii_case("cx-mod.toml") || t.eq_ignore_ascii_case("manifest.json") {
        return true;
    }
    if t.ends_with('~') || (t.starts_with('#') && t.ends_with('#') && t.len() > 1) {
        return true;
    }
    let lower = t.to_ascii_lowercase();
    for ext in [".swp", ".swo", ".tmp", ".bak", ".orig", ".part"] {
        if lower.ends_with(ext) {
            return true;
        }
    }
    for pat in extra_patterns {
        let p = normalize_ignore_pattern(pat);
        if p.is_empty() || p.contains('/') {
            continue;
        }
        if simple_glob_match(&p, &lower) {
            return true;
        }
    }
    false
}

/// True when a package-relative path (components separated by `/`) matches an ignored dir/file or path-scoped pattern in `extra_patterns`.
pub fn is_ignored_rel_path(rel_path: &str, extra_patterns: &[String]) -> bool {
    let norm = rel_path.trim().replace('\\', "/");
    let norm = norm.trim_start_matches('/').to_ascii_lowercase();
    if norm.is_empty() {
        return false;
    }
    let parts: Vec<&str> = norm.split('/').filter(|s| !s.is_empty()).collect();
    if parts.is_empty() {
        return false;
    }
    for &dir in &parts[..parts.len() - 1] {
        if is_ignored_dir_name(dir) {
            return true;
        }
    }
    let leaf = parts[parts.len() - 1];
    if is_ignored_file_name(leaf, &[]) {
        return true;
    }
    let norm_clean = parts.join("/");
    for pat in extra_patterns {
        let p = normalize_ignore_pattern(pat);
        let p = p.trim_start_matches('/');
        if p.is_empty() {
            continue;
        }
        if p.contains('/') {
            if simple_glob_match(p, &norm_clean) {
                return true;
            }
            if let Some(dir_prefix) = p.strip_suffix("/*").or_else(|| p.strip_suffix('/')) {
                let dir_prefix = dir_prefix.trim_end_matches('/');
                if !dir_prefix.is_empty()
                    && (norm_clean == dir_prefix
                        || (norm_clean.starts_with(dir_prefix)
                            && norm_clean.as_bytes().get(dir_prefix.len()) == Some(&b'/')))
                {
                    return true;
                }
            }
        } else if simple_glob_match(p, leaf) {
            return true;
        }
    }
    false
}

/// Minimal `*` / `?` wildcard matcher over Unicode scalar values (used by manifest `ignore` patterns).
pub fn simple_glob_match(pat: &str, text: &str) -> bool {
    let p: Vec<char> = pat.chars().collect();
    let s: Vec<char> = text.chars().collect();
    let (mut pi, mut si) = (0usize, 0usize);
    let mut star_pi: Option<usize> = None;
    let mut star_si = 0usize;
    while si < s.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == s[si]) {
            pi += 1;
            si += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star_pi = Some(pi);
            pi += 1;
            star_si = si;
        } else if let Some(sp) = star_pi {
            pi = sp + 1;
            star_si += 1;
            si = star_si;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

fn dep_lookup_map(nodes: &[DepNode]) -> BTreeMap<String, Vec<usize>> {
    let mut map: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (idx, n) in nodes.iter().enumerate() {
        let uid_k = n.uid.to_ascii_lowercase();
        let entry = map.entry(uid_k).or_default();
        if !entry.contains(&idx) {
            entry.push(idx);
        }
    }
    for (idx, n) in nodes.iter().enumerate() {
        if let Some(mid) = &n.manifest_id {
            let k = mid.trim().to_ascii_lowercase();
            if !k.is_empty() {
                let entry = map.entry(k).or_default();
                if !entry.contains(&idx) {
                    entry.push(idx);
                }
            }
        }
    }
    map
}

fn can_reach(edges: &[BTreeSet<usize>], start: usize, goal: usize) -> bool {
    let mut stack = Vec::new();
    let mut visited = alloc::vec![false; edges.len()];
    stack.push(start);
    visited[start] = true;
    while let Some(u) = stack.pop() {
        if u == goal {
            return true;
        }
        for &v in &edges[u] {
            if !visited[v] {
                visited[v] = true;
                stack.push(v);
            }
        }
    }
    false
}

/// Validate `requires`, `incompatible`, and `load_after` / `load_before` constraints across active mods.
///
/// Active list order uses CX "top wins" semantics: index `0` has highest priority.
/// Therefore `A.load_after = ["B"]` expects `pos(A) < pos(B)`.
pub fn validate_dependencies(active: &[DepNode], all: &[DepNode]) -> Vec<DepIssue> {
    validate_dependencies_with_active_universe(active, active, all)
}

/// Validate `load_after`/`load_before`/cycles within `active`, and `requires`/`incompatible` against
/// `all_active` (the active union across Override and Development tiers).
pub fn validate_dependencies_with_active_universe(
    active: &[DepNode],
    all_active: &[DepNode],
    all: &[DepNode],
) -> Vec<DepIssue> {
    let mut incomp_seen = BTreeSet::new();
    validate_tier_dependencies(active, all_active, all, None, &mut incomp_seen)
}

/// Validate one tier against the full active universe, checking cross-tier `load_after`/`load_before`
/// impossibilities when `other_tier_outranks_me` is specified and deduplicating `incompatible` pairs
/// across tiers via `incomp_seen`.
pub fn validate_tier_dependencies(
    active: &[DepNode],
    all_active: &[DepNode],
    all: &[DepNode],
    other_tier_outranks_me: Option<bool>,
    incomp_seen: &mut BTreeSet<(String, String)>,
) -> Vec<DepIssue> {
    let active_map = dep_lookup_map(active);
    let global_active_map = dep_lookup_map(all_active);
    let all_map = dep_lookup_map(all);
    let mut issues = Vec::new();
    let mut order_seen: BTreeSet<(usize, &str, usize)> = BTreeSet::new();
    let mut cross_order_seen: BTreeSet<(usize, &str, usize)> = BTreeSet::new();
    // Directed edges u -> v meaning u must precede v.
    let n = active.len();
    let mut edges: Vec<BTreeSet<usize>> = alloc::vec![BTreeSet::new(); n];

    for (idx, node) in active.iter().enumerate() {
        for req in &node.requires {
            let key = req.trim().to_ascii_lowercase();
            if key.is_empty() || global_active_map.contains_key(&key) {
                continue;
            }
            let detail = if all_map.contains_key(&key) {
                "is inactive/disabled"
            } else {
                "is not installed"
            };
            issues.push(DepIssue {
                kind: DepIssueKind::MissingRequired,
                mod_uid: node.uid.clone(),
                target: req.clone(),
                message: format!("'{}' requires '{}' ({detail})", node.display_name, req),
            });
        }

        for inc in &node.incompatible {
            let key = inc.trim().to_ascii_lowercase();
            if let Some(matches) = global_active_map.get(&key) {
                for &other_idx in matches {
                    let other = &all_active[other_idx];
                    if other.uid.eq_ignore_ascii_case(&node.uid) {
                        continue;
                    }
                    let a = node.uid.to_ascii_lowercase();
                    let b = other.uid.to_ascii_lowercase();
                    let pair = if a < b { (a, b) } else { (b, a) };
                    if incomp_seen.insert(pair) {
                        issues.push(DepIssue {
                            kind: DepIssueKind::IncompatibleActive,
                            mod_uid: node.uid.clone(),
                            target: other.uid.clone(),
                            message: format!(
                                "'{}' is marked incompatible with '{}'",
                                node.display_name, other.display_name
                            ),
                        });
                    }
                }
            }
        }

        for target in &node.load_after {
            let key = target.trim().to_ascii_lowercase();
            if let Some(matches) = active_map.get(&key) {
                for &other_idx in matches {
                    if other_idx == idx {
                        continue;
                    }
                    edges[idx].insert(other_idx);
                    if idx > other_idx && order_seen.insert((idx, "after", other_idx)) {
                        issues.push(DepIssue {
                            kind: DepIssueKind::OrderViolation,
                            mod_uid: node.uid.clone(),
                            target: active[other_idx].uid.clone(),
                            message: format!(
                                "'{}' wants load_after '{}' (move '{}' higher in Active list)",
                                node.display_name, active[other_idx].display_name, node.display_name
                            ),
                        });
                    }
                }
            }
            if other_tier_outranks_me == Some(true)
                && let Some(matches) = global_active_map.get(&key)
            {
                for &other_idx in matches {
                    let other = &all_active[other_idx];
                    if !other.uid.eq_ignore_ascii_case(&node.uid)
                        && !active.iter().any(|a| a.uid.eq_ignore_ascii_case(&other.uid))
                        && cross_order_seen.insert((idx, "after", other_idx))
                    {
                        issues.push(DepIssue {
                            kind: DepIssueKind::OrderViolation,
                            mod_uid: node.uid.clone(),
                            target: other.uid.clone(),
                            message: format!(
                                "'{}' (Override) wants load_after '{}' (Development tier always overrides Override)",
                                node.display_name, other.display_name
                            ),
                        });
                    }
                }
            }
        }

        for target in &node.load_before {
            let key = target.trim().to_ascii_lowercase();
            if let Some(matches) = active_map.get(&key) {
                for &other_idx in matches {
                    if other_idx == idx {
                        continue;
                    }
                    edges[other_idx].insert(idx);
                    if idx < other_idx && order_seen.insert((idx, "before", other_idx)) {
                        issues.push(DepIssue {
                            kind: DepIssueKind::OrderViolation,
                            mod_uid: node.uid.clone(),
                            target: active[other_idx].uid.clone(),
                            message: format!(
                                "'{}' wants load_before '{}' (move '{}' lower in Active list)",
                                node.display_name, active[other_idx].display_name, node.display_name
                            ),
                        });
                    }
                }
            }
            if other_tier_outranks_me == Some(false)
                && let Some(matches) = global_active_map.get(&key)
            {
                for &other_idx in matches {
                    let other = &all_active[other_idx];
                    if !other.uid.eq_ignore_ascii_case(&node.uid)
                        && !active.iter().any(|a| a.uid.eq_ignore_ascii_case(&other.uid))
                        && cross_order_seen.insert((idx, "before", other_idx))
                    {
                        issues.push(DepIssue {
                            kind: DepIssueKind::OrderViolation,
                            mod_uid: node.uid.clone(),
                            target: other.uid.clone(),
                            message: format!(
                                "'{}' (Development) wants load_before '{}' (Development tier always overrides Override)",
                                node.display_name, other.display_name
                            ),
                        });
                    }
                }
            }
        }
    }

    for (idx, adj) in edges.iter().enumerate() {
        let in_cycle = adj.iter().any(|&v| v == idx || can_reach(&edges, v, idx));
        if in_cycle {
            issues.push(DepIssue {
                kind: DepIssueKind::CycleDetected,
                mod_uid: active[idx].uid.clone(),
                target: String::new(),
                message: format!(
                    "'{}' participates in a load_after/load_before cycle",
                    active[idx].display_name
                ),
            });
        }
    }

    issues
}

fn compute_sccs(edges: &[BTreeSet<usize>]) -> (usize, Vec<usize>) {
    let n = edges.len();
    let mut visited = alloc::vec![false; n];
    let mut finish_order = Vec::with_capacity(n);

    for start in 0..n {
        if visited[start] {
            continue;
        }
        visited[start] = true;
        let mut stack: Vec<(usize, Vec<usize>, usize)> = alloc::vec![(start, edges[start].iter().copied().collect(), 0)];
        while let Some((u, adj, next_pos)) = stack.last_mut() {
            if *next_pos < adj.len() {
                let v = adj[*next_pos];
                *next_pos += 1;
                if !visited[v] {
                    visited[v] = true;
                    stack.push((v, edges[v].iter().copied().collect(), 0));
                }
            } else {
                let done = *u;
                stack.pop();
                finish_order.push(done);
            }
        }
    }

    let mut rev: Vec<Vec<usize>> = alloc::vec![Vec::new(); n];
    for (u, adj) in edges.iter().enumerate() {
        for &v in adj {
            rev[v].push(u);
        }
    }

    let mut scc_id = alloc::vec![usize::MAX; n];
    let mut scc_count = 0usize;
    while let Some(seed) = finish_order.pop() {
        if scc_id[seed] != usize::MAX {
            continue;
        }
        let cid = scc_count;
        scc_count += 1;
        scc_id[seed] = cid;
        let mut stack = alloc::vec![seed];
        while let Some(u) = stack.pop() {
            for &prev in &rev[u] {
                if scc_id[prev] == usize::MAX {
                    scc_id[prev] = cid;
                    stack.push(prev);
                }
            }
        }
    }

    (scc_count, scc_id)
}

/// Topologically sort `mods` using Kahn's algorithm honoring `requires`, `load_after`, and `load_before`.
///
/// Edge `u -> v` places `u` BEFORE (higher priority than) `v`.
/// Ties break by higher `priority` first, then original slice order.
/// Returns `(sorted_uids, cycle_diagnostics)`.
pub fn auto_sort_order(mods: &[DepNode]) -> (Vec<String>, Vec<String>) {
    let n = mods.len();
    if n == 0 {
        return (Vec::new(), Vec::new());
    }
    let map = dep_lookup_map(mods);
    let mut edges: Vec<BTreeSet<usize>> = alloc::vec![BTreeSet::new(); n];

    // Hard ordering constraints first.
    for (idx, m) in mods.iter().enumerate() {
        for t in &m.load_after {
            if let Some(matches) = map.get(&t.trim().to_ascii_lowercase()) {
                for &other in matches {
                    if other != idx {
                        edges[idx].insert(other);
                    }
                }
            }
        }
        for t in &m.load_before {
            if let Some(matches) = map.get(&t.trim().to_ascii_lowercase()) {
                for &other in matches {
                    if other != idx {
                        edges[other].insert(idx);
                    }
                }
            }
        }
    }

    // Soft dependency hint from `requires` (A overrides required B -> A -> B) unless B already precedes A transitively.
    for (idx, m) in mods.iter().enumerate() {
        for r in &m.requires {
            if let Some(matches) = map.get(&r.trim().to_ascii_lowercase()) {
                for &other in matches {
                    if other != idx && !can_reach(&edges, other, idx) {
                        edges[idx].insert(other);
                    }
                }
            }
        }
    }

    let in_cycle: Vec<bool> = (0..n)
        .map(|u| edges[u].iter().any(|&v| v == u || can_reach(&edges, v, u)))
        .collect();

    let (scc_count, scc_id) = compute_sccs(&edges);
    let mut scc_remaining = alloc::vec![0usize; scc_count];
    for &cid in &scc_id {
        scc_remaining[cid] += 1;
    }
    let mut scc_edges: Vec<BTreeSet<usize>> = alloc::vec![BTreeSet::new(); scc_count];
    for (u, adj) in edges.iter().enumerate() {
        for &v in adj {
            if scc_id[u] != scc_id[v] {
                scc_edges[scc_id[u]].insert(scc_id[v]);
            }
        }
    }
    let mut scc_indeg = alloc::vec![0usize; scc_count];
    for adj in &scc_edges {
        for &sv in adj {
            scc_indeg[sv] += 1;
        }
    }

    let mut indeg = alloc::vec![0usize; n];
    for adj in &edges {
        for &v in adj {
            indeg[v] += 1;
        }
    }

    let mut picked = alloc::vec![false; n];
    let mut ready: Vec<usize> = (0..n).filter(|&i| indeg[i] == 0).collect();
    let mut out_indices = Vec::with_capacity(n);

    while out_indices.len() < n {
        if ready.is_empty() {
            // Break only inside a source SCC (all upstream SCCs finished) so cross-SCC ordering holds.
            let next_break = (0..n)
                .filter(|&i| !picked[i] && scc_indeg[scc_id[i]] == 0)
                .min_by_key(|&i| (!in_cycle[i], indeg[i], i))
                .or_else(|| (0..n).filter(|&i| !picked[i]).min_by_key(|&i| (!in_cycle[i], indeg[i], i)))
                .expect("unpicked node must exist");
            ready.push(next_break);
        }
        // Choose highest priority descending, then lowest original index.
        ready.sort_by(|&a, &b| mods[b].priority.cmp(&mods[a].priority).then(a.cmp(&b)));
        let u = ready.remove(0);
        if picked[u] {
            continue;
        }
        picked[u] = true;
        out_indices.push(u);
        let su = scc_id[u];
        scc_remaining[su] = scc_remaining[su].saturating_sub(1);
        if scc_remaining[su] == 0 {
            for &sv in &scc_edges[su] {
                scc_indeg[sv] = scc_indeg[sv].saturating_sub(1);
            }
        }
        for &v in &edges[u] {
            if indeg[v] > 0 {
                indeg[v] -= 1;
                if indeg[v] == 0 && !picked[v] {
                    ready.push(v);
                }
            }
        }
    }

    let mut notes = Vec::new();
    let cyc_names: Vec<String> = (0..n)
        .filter(|&i| in_cycle[i])
        .map(|i| mods[i].display_name.clone())
        .collect();
    if !cyc_names.is_empty() {
        notes.push(format!(
            "Dependency cycle detected involving: {} (preserved relative order)",
            cyc_names.join(", ")
        ));
    }

    let sorted_uids = out_indices
        .into_iter()
        .map(|i| mods[i].uid.clone())
        .collect();
    (sorted_uids, notes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    #[test]
    fn toml_parses_multiline_comments_and_priority() {
        let src = r##"
# Header comment
[package]
id = "cep_hd"
name = "CEP \"HD\" Pack" # inline comment
version = '3.2.1'
author = "Tester"
priority = -15
tags = ["override", "models"]
requires = [
  "base_pack",
  "shared_tex", # trailing item comment
]
load_after = ["base_pack"]
ignore = ["*.psd", "#*#"]
"##;
        let m = parse_cx_mod_toml(src).expect("toml parses cleanly");
        assert_eq!(m.id.as_deref(), Some("cep_hd"));
        assert_eq!(m.name.as_deref(), Some("CEP \"HD\" Pack"));
        assert_eq!(m.version.as_deref(), Some("3.2.1"));
        assert_eq!(m.author.as_deref(), Some("Tester"));
        assert_eq!(m.priority, Some(-15));
        assert_eq!(m.tags, vec!["override", "models"]);
        assert_eq!(m.requires, vec!["base_pack", "shared_tex"]);
        assert_eq!(m.load_after, vec!["base_pack"]);
        assert_eq!(m.ignore, vec!["*.psd", "#*#"]);
    }

    #[test]
    fn json_parses_manifest() {
        let src = r#"{
          "id": "ui_scale",
          "title": "UI Scale Fix",
          "priority": 42,
          "tags": "ui, override",
          "loadAfter": ["gui_base"],
          "incompatible": ["old_gui"],
          "extraUnknown": { "nested": [1, 2, 3] }
        }"#;
        let m = parse_manifest_json(src).expect("json parses cleanly");
        assert_eq!(m.id.as_deref(), Some("ui_scale"));
        assert_eq!(m.name.as_deref(), Some("UI Scale Fix"));
        assert_eq!(m.priority, Some(42));
        assert_eq!(m.tags, vec!["ui", "override"]);
        assert_eq!(m.load_after, vec!["gui_base"]);
        assert_eq!(m.incompatible, vec!["old_gui"]);
    }

    #[test]
    fn git_head_and_gitdir_parsing() {
        assert_eq!(parse_git_head("ref: refs/heads/feat/hd-trees\n").as_deref(), Some("feat/hd-trees"));
        assert_eq!(
            parse_git_head("A1B2C3D4E5F607182930AABBCCDDEEFF00112233\n").as_deref(),
            Some("a1b2c3d")
        );
        assert_eq!(parse_git_head("garbage"), None);
        assert_eq!(
            parse_gitdir_pointer("gitdir: ../.git/worktrees/hd-trees\n").as_deref(),
            Some("../.git/worktrees/hd-trees")
        );
    }

    #[test]
    fn ignore_filters_match_expected() {
        assert!(is_ignored_dir_name(".git"));
        assert!(is_ignored_dir_name(".github"));
        assert!(is_ignored_dir_name("node_modules"));
        assert!(is_ignored_dir_name("__MACOSX"));
        assert!(!is_ignored_dir_name("textures"));

        let extra = vec![String::from("*.psd")];
        assert!(is_ignored_file_name(".gitignore", &extra));
        assert!(is_ignored_file_name("foo.tga~", &extra));
        assert!(is_ignored_file_name("foo.swp", &extra));
        assert!(is_ignored_file_name("#autosave#", &extra));
        assert!(is_ignored_file_name("cx-mod.toml", &extra));
        assert!(is_ignored_file_name("source.PSD", &extra));
        assert!(!is_ignored_file_name("gui_panel.tga", &extra));
    }

    #[test]
    fn dep_validation_and_autosort_with_ties_and_cycles() {
        let a = DepNode {
            uid: "dev:addon".into(),
            manifest_id: Some("addon".into()),
            display_name: "Addon".into(),
            priority: 1,
            requires: vec!["core".into(), "missing_mod".into()],
            load_after: vec!["core".into()],
            incompatible: vec!["conflict".into()],
            ..Default::default()
        };
        let core = DepNode {
            uid: "ovr:core".into(),
            manifest_id: Some("core".into()),
            display_name: "Core".into(),
            priority: 50,
            ..Default::default()
        };
        let conflict = DepNode {
            uid: "ws:999".into(),
            manifest_id: Some("conflict".into()),
            display_name: "Conflict".into(),
            priority: 100,
            ..Default::default()
        };
        let issues = validate_dependencies(&[core.clone(), a.clone(), conflict.clone()], &[core.clone(), a.clone(), conflict.clone()]);
        assert!(issues.iter().any(|i| i.kind == DepIssueKind::MissingRequired && i.target == "missing_mod"));
        assert!(issues.iter().any(|i| i.kind == DepIssueKind::IncompatibleActive));
        assert!(issues.iter().any(|i| i.kind == DepIssueKind::OrderViolation && i.mod_uid == "dev:addon"));

        let (sorted, notes) = auto_sort_order(&[core, a, conflict]);
        assert!(notes.is_empty());
        // conflict has prio 100 and no constraint forcing it below addon -> first; addon precedes core despite lower prio!
        assert_eq!(sorted, vec!["ws:999", "dev:addon", "ovr:core"]);

        // Cycle test preserves relative order without hanging
        let c1 = DepNode {
            uid: "a".into(),
            display_name: "A".into(),
            load_after: vec!["b".into()],
            ..Default::default()
        };
        let c2 = DepNode {
            uid: "b".into(),
            display_name: "B".into(),
            load_after: vec!["a".into()],
            ..Default::default()
        };
        let (cyc_sorted, cyc_notes) = auto_sort_order(&[c1, c2]);
        assert_eq!(cyc_sorted, vec!["a", "b"]);
        assert_eq!(cyc_notes.len(), 1);
    }

    #[test]
    fn starter_toml_roundtrips_through_parser() {
        let toml = generate_starter_toml("my_dev_pack", "My \"Dev\" Pack");
        let parsed = parse_cx_mod_toml(&toml).expect("generated starter toml must parse");
        assert_eq!(parsed.id.as_deref(), Some("my_dev_pack"));
        assert_eq!(parsed.name.as_deref(), Some("My \"Dev\" Pack"));
    }

    #[test]
    fn ignore_rel_path_handles_subdir_globs_without_emptying_mod() {
        let extra = vec![String::from("*.psd"), String::from("docs/*")];
        assert!(!is_ignored_file_name("hero.tga", &extra));
        assert!(is_ignored_file_name("raw.PSD", &extra));
        assert!(is_ignored_rel_path("docs/readme.txt", &extra));
        assert!(is_ignored_rel_path("docs\\sub\\pic.tga", &extra));
        assert!(!is_ignored_rel_path("override/hero.tga", &extra));
        assert!(simple_glob_match("a?c", "aéc"));
        assert!(!simple_glob_match("a?c", "aeec"));
    }

    #[test]
    fn toml_and_json_edge_cases_and_dep_cycle_precision() {
        let toml = r#"
name = "Real Name"
title = "Fallback Title"
[[authors]]
name = "ignored"
[extra]
notes = """
multiline inside unknown section
"""
"#;
        let m = parse_cx_mod_toml(toml).expect("toml with [[table]] and unknown multiline parses");
        assert_eq!(m.name.as_deref(), Some("Real Name"));
        assert!(parse_cx_mod_toml("name = \"a\" garbage \"b\"").is_err());

        let json = r#"{"title":"Good","name":null,"priority":10.0,"description":"A\u2014B \uD83D\uDE00\b\fZ"}"#;
        let mj = parse_manifest_json(json).expect("json float and unicode unescape parse");
        assert_eq!(mj.name.as_deref(), Some("Good"));
        assert_eq!(mj.priority, None);
        assert_eq!(mj.description.as_deref(), Some("A\u{2014}B \u{1F600}\x08\x0cZ"));

        // Soft requires must not create multi-hop cycle in acyclic C -> B -> A.
        let n_a = DepNode {
            uid: "a".into(),
            display_name: "A".into(),
            requires: vec!["c".into()],
            load_before: vec!["b".into()],
            ..Default::default()
        };
        let n_b = DepNode {
            uid: "b".into(),
            display_name: "B".into(),
            load_before: vec!["c".into()],
            ..Default::default()
        };
        let n_c = DepNode {
            uid: "c".into(),
            display_name: "C".into(),
            ..Default::default()
        };
        let (_, notes) = auto_sort_order(&[n_a, n_b, n_c]);
        assert!(notes.is_empty(), "soft requires should not induce cycle: {notes:?}");

        // Cycle A <-> B feeding downstream C -> D should only report A and B as CycleDetected.
        let ca = DepNode { uid: "a".into(), display_name: "A".into(), load_after: vec!["b".into()], ..Default::default() };
        let cb = DepNode { uid: "b".into(), display_name: "B".into(), load_after: vec!["a".into()], ..Default::default() };
        let cc = DepNode { uid: "c".into(), display_name: "C".into(), load_before: vec!["b".into()], load_after: vec!["d".into()], ..Default::default() };
        let cd = DepNode { uid: "d".into(), display_name: "D".into(), ..Default::default() };
        let issues = validate_dependencies(&[ca.clone(), cb.clone(), cd.clone(), cc.clone()], &[ca.clone(), cb.clone(), cd.clone(), cc.clone()]);
        let cyc_uids: Vec<&str> = issues
            .iter()
            .filter(|i| i.kind == DepIssueKind::CycleDetected)
            .map(|i| i.mod_uid.as_str())
            .collect();
        assert_eq!(cyc_uids, vec!["a", "b"]);
        let (sorted, _) = auto_sort_order(&[ca, cb, cd, cc]);
        let pos_c = sorted.iter().position(|u| u == "c").unwrap();
        let pos_d = sorted.iter().position(|u| u == "d").unwrap();
        assert!(pos_c < pos_d);
    }

    #[test]
    fn toml_multiline_edge_cases_manifest_collisions_and_cross_scc() {
        let toml = r####"
title = "Keep Title"
name = ""
description = """
Line with "quote" and # hash
Escaped \""" quotes
""" # trailing comment after close
author = '''
Literal 'quote' and # hash
''' # another trailing comment
"####;
        let m = parse_cx_mod_toml(toml).expect("valid TOML multiline strings parse cleanly");
        assert_eq!(m.name.as_deref(), Some("Keep Title"));
        assert!(m.description.as_deref().unwrap().contains("# hash"));
        assert!(m.description.as_deref().unwrap().contains("Escaped \"\"\" quotes"));
        assert_eq!(m.author.as_deref(), Some("Literal 'quote' and # hash"));

        assert!(parse_cx_mod_toml("description = \"\"\"foo\"\"\" trailing").is_err());
        assert!(parse_cx_mod_toml("description = \"\"\"foo\"\"\" garbage \"\"\"").is_err());
        assert!(parse_cx_mod_toml("description = \"\"\"unclosed").is_err());

        let starter = generate_starter_toml("slug\x07", "Title\rLine2");
        assert!(starter.contains("\\u0007"));
        assert!(starter.contains("\\r"));

        // Duplicate manifest_id across two mods must still report conflict & cross-tier deps accurately.
        let dup1 = DepNode { uid: "ovr:dup1".into(), manifest_id: Some("shared".into()), display_name: "Dup1".into(), ..Default::default() };
        let dup2 = DepNode { uid: "ovr:dup2".into(), manifest_id: Some("shared".into()), display_name: "Dup2".into(), ..Default::default() };
        let taker = DepNode {
            uid: "ovr:taker".into(),
            display_name: "Taker".into(),
            load_after: vec!["shared".into()],
            incompatible: vec!["shared".into()],
            ..Default::default()
        };
        let active = vec![dup1.clone(), dup2.clone(), taker.clone()];
        let issues = validate_dependencies(&active, &active);
        assert_eq!(issues.iter().filter(|i| i.kind == DepIssueKind::IncompatibleActive).count(), 2);
        assert_eq!(issues.iter().filter(|i| i.kind == DepIssueKind::OrderViolation).count(), 2);

        // Two separate cycles with inter-cycle edge: Cycle1 (c1a <-> c1b) -> Cycle2 (c2a <-> c2b).
        let c1a = DepNode { uid: "c1a".into(), display_name: "C1A".into(), load_after: vec!["c1b".into()], ..Default::default() };
        let c1b = DepNode { uid: "c1b".into(), display_name: "C1B".into(), load_after: vec!["c1a".into(), "c2a".into()], ..Default::default() };
        let c2a = DepNode { uid: "c2a".into(), display_name: "C2A".into(), load_after: vec!["c2b".into()], ..Default::default() };
        let c2b = DepNode { uid: "c2b".into(), display_name: "C2B".into(), load_after: vec!["c2a".into()], ..Default::default() };
        let (scc_sorted, _) = auto_sort_order(&[c2a, c2b, c1a, c1b]);
        let max_c1 = scc_sorted.iter().position(|u| u == "c1a").unwrap().max(scc_sorted.iter().position(|u| u == "c1b").unwrap());
        let min_c2 = scc_sorted.iter().position(|u| u == "c2a").unwrap().min(scc_sorted.iter().position(|u| u == "c2b").unwrap());
        assert!(max_c1 < min_c2, "upstream SCC must finish before downstream SCC: {scc_sorted:?}");

        // Reject empty key in active TOML section, trailing JSON tokens, and support line continuation + dir '/' ignore.
        assert!(parse_cx_mod_toml("[package]\n= \"x\"").is_err());
        assert!(parse_manifest_json("{\"name\":\"x\"} trailing").is_err());
        assert!(parse_manifest_json("{} extra").is_err());
        let cont = parse_cx_mod_toml(
            "[mod]\ndescription = \"\"\"\nhello \\\n   world\"\"\"\ntags = [\"\"\"alpha\"\"\", '''beta''']\n",
        )
        .expect("multiline line-cont and triple-quoted array");
        assert_eq!(cont.description.as_deref(), Some("hello world"));
        assert_eq!(cont.tags, vec!["alpha", "beta"]);
        assert!(is_ignored_rel_path("sub/foo.tga", &[String::from("sub/")]));
        assert!(!is_ignored_rel_path("sub/foo.tga", &[String::from("/")]));

        // Deduplicate cross-tier OrderViolation when the same target matches both uid and manifest_id.
        let dev = DepNode {
            uid: "dev:shared".into(),
            manifest_id: Some("shared".into()),
            display_name: "Dev".into(),
            ..Default::default()
        };
        let ovr = DepNode {
            uid: "ovr:x".into(),
            display_name: "Ovr".into(),
            load_after: vec!["dev:shared".into(), "shared".into()],
            ..Default::default()
        };
        let all_act = vec![ovr.clone(), dev.clone()];
        let mut inc_seen = BTreeSet::new();
        let cross_issues = validate_tier_dependencies(
            &[ovr],
            &all_act,
            &all_act,
            Some(true),
            &mut inc_seen,
        );
        assert_eq!(cross_issues.iter().filter(|i| i.kind == DepIssueKind::OrderViolation).count(), 1);

        // Stateful TOML comment stripping across multiline arrays + \UXXXXXXXX escapes.
        let m_arr = parse_cx_mod_toml(concat!(
            "description = \"\"\"star \\U0001F600 \\U00000041\"\"\"\n",
            "ignore = [\n",
            "  \"\"\"\nline1\n# keep hash\n\nline2\"\"\", # trailing comment\n",
            "  '''\nlit1\n# keep lit''',\n",
            "]\n",
        ))
        .expect("multiline array triple-quoted strings and \\U escape parse cleanly");
        assert_eq!(m_arr.description.as_deref(), Some("star \u{1F600} A"));
        assert_eq!(
            m_arr.ignore,
            vec![
                String::from("line1\n# keep hash\n\nline2"),
                String::from("lit1\n# keep lit"),
            ]
        );
        assert!(parse_cx_mod_toml("description = \"\\U0041\"").is_err());
        assert!(parse_cx_mod_toml("description = \"\\U00110000\"").is_err());

        let m_single = parse_cx_mod_toml(concat!(
            "ignore = [\"\"\"foo\" #bar\"\"\"] # comment\n",
            "tags = ['''foo' #bar'''] # comment 2\n",
        ))
        .expect("single-line triple-quoted array elements with # inside quotes");
        assert_eq!(m_single.ignore, vec![String::from("foo\" #bar")]);
        assert_eq!(m_single.tags, vec![String::from("foo' #bar")]);
    }

    #[test]
    fn manifest_lists_are_capped_and_ignore_normalised() {
        let long = "x".repeat(MAX_MANIFEST_LIST_ITEM_BYTES + 1);
        let many: Vec<String> = (0..1000).map(|n| format!("\"p{n}\"")).collect();
        let toml = format!("ignore = [\"{long}\", {}]\nrequires = [{}]\n", many.join(", "), many.join(", "));
        let m = parse_cx_mod_toml(&toml).expect("long lists still parse");
        assert_eq!(m.ignore.len(), MAX_MANIFEST_LIST_ENTRIES);
        assert_eq!(m.ignore[0], "p0", "over-long entry is dropped, not truncated");
        assert_eq!(m.requires.len(), MAX_MANIFEST_LIST_ENTRIES);
        let json = format!("{{\"ignore\": [{}], \"loadAfter\": [{}]}}", many.join(","), many.join(","));
        let j = parse_manifest_json(&json).expect("long JSON lists still parse");
        assert_eq!(j.ignore.len(), MAX_MANIFEST_LIST_ENTRIES);
        assert_eq!(j.load_after.len(), MAX_MANIFEST_LIST_ENTRIES);

        // Normalised once at parse time; matching keeps the same answers as for the raw pattern.
        let n = parse_cx_mod_toml("ignore = [\"  Docs\\\\*  \", \"*.PSD\", \"   \"]\n").expect("parses");
        assert_eq!(n.ignore, vec!["docs/*", "*.psd"]);
        assert!(is_ignored_rel_path("docs/a.tga", &n.ignore));
        assert!(is_ignored_rel_path("x/raw.psd", &n.ignore));
        assert!(is_ignored_rel_path("Docs/a.tga", &[String::from(" Docs\\*")]));
        assert!(!is_ignored_rel_path("docsx/a.tga", &[String::from("docs/")]));
    }
}
