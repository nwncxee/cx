//! Optional package manifests (`cx-mod.toml`, `manifest.json`), git metadata helpers,
//! non-asset ignore filters, dependency/order validation, and topological auto-sorting.
//!
//! Pure `no_std + alloc` module so host, FFI, and unit tests share one deterministic implementation.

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
/// strings (`"..."` and `'...'`), signed integers (`priority`), and single/multi-line string arrays.
pub fn parse_cx_mod_toml(text: &str) -> Result<ModManifest, String> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut out = ModManifest::default();
    let mut section_active = true;
    let lines: Vec<&str> = text.lines().collect();
    let mut i = 0usize;

    while i < lines.len() {
        let stripped = strip_toml_comment(lines[i]).trim();
        i += 1;
        if stripped.is_empty() {
            continue;
        }
        if stripped.starts_with('[') && stripped.ends_with(']') && !stripped.starts_with("[[") {
            let sec = stripped[1..stripped.len() - 1].trim();
            section_active = sec.eq_ignore_ascii_case("package") || sec.eq_ignore_ascii_case("mod");
            continue;
        }
        let Some(eq_idx) = stripped.find('=') else {
            return Err(format!("invalid line in cx-mod.toml: {stripped}"));
        };
        let key = stripped[..eq_idx].trim();
        let mut val_buf = stripped[eq_idx + 1..].trim().to_string();

        // Accumulate multiline arrays until balanced outside quotes.
        if val_buf.starts_with('[') && !has_closed_array(&val_buf) {
            while i < lines.len() && !has_closed_array(&val_buf) {
                let next_s = strip_toml_comment(lines[i]).trim();
                i += 1;
                if !next_s.is_empty() {
                    val_buf.push(' ');
                    val_buf.push_str(next_s);
                }
            }
            if !has_closed_array(&val_buf) {
                return Err(format!("unclosed array for key '{key}' in cx-mod.toml"));
            }
        }

        if !section_active || key.is_empty() {
            continue;
        }

        apply_manifest_toml_field(&mut out, key, val_buf.trim())?;
    }

    Ok(out)
}

fn apply_manifest_toml_field(out: &mut ModManifest, key: &str, val: &str) -> Result<(), String> {
    match key {
        "id" => out.id = parse_opt_nonempty_toml_string(val)?,
        "name" | "title" => out.name = parse_opt_nonempty_toml_string(val)?,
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

fn strip_toml_comment(line: &str) -> &str {
    let b = line.as_bytes();
    let mut in_double = false;
    let mut in_single = false;
    let mut escape = false;
    for (idx, &ch) in b.iter().enumerate() {
        if escape {
            escape = false;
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
        } else if ch == b'"' {
            in_double = true;
        } else if ch == b'\'' {
            in_single = true;
        } else if ch == b'#' {
            return &line[..idx];
        }
    }
    line
}

fn has_closed_array(s: &str) -> bool {
    let b = s.as_bytes();
    let mut depth = 0i32;
    let mut in_double = false;
    let mut in_single = false;
    let mut escape = false;
    for &ch in b {
        if escape {
            escape = false;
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
    }
    false
}

fn parse_opt_nonempty_toml_string(val: &str) -> Result<Option<String>, String> {
    let s = parse_toml_string(val)?;
    let t = s.trim();
    Ok(if t.is_empty() { None } else { Some(t.to_string()) })
}

fn parse_toml_string(val: &str) -> Result<String, String> {
    let val = val.trim();
    if let Some(inner) = val.strip_prefix('"').and_then(|s| s.strip_suffix('"'))
        && val.len() >= 2
    {
        return unescape_quoted(inner, true);
    }
    if let Some(inner) = val.strip_prefix('\'').and_then(|s| s.strip_suffix('\''))
        && val.len() >= 2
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
        let parsed = if quote == b'"' {
            unescape_quoted(raw_item, true)?
        } else {
            raw_item.to_string()
        };
        let t = parsed.trim();
        if !t.is_empty() {
            items.push(t.to_string());
        }
    }
    Ok(items)
}

fn unescape_quoted(raw: &str, fail_on_trailing_bs: bool) -> Result<String, String> {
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
            '"' => out.push('"'),
            '\\' => out.push('\\'),
            '/' => out.push('/'),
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
                if key == "name" || out.name.is_none() {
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
            break;
        }
        return Err(String::from("expected ',' or '}' in manifest.json"));
    }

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
            return unescape_quoted(slice, true);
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
        if b[*i] == b'-' {
            *i += 1;
        }
        while *i < b.len() && b[*i].is_ascii_digit() {
            *i += 1;
        }
        let s = core::str::from_utf8(&b[start..*i]).unwrap_or("");
        return s
            .parse::<i32>()
            .map(Some)
            .map_err(|_| format!("invalid JSON integer: {s}"));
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

/// Escape double quotes and backslashes for TOML basic string output.
fn escape_toml_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => {}
            '\t' => out.push_str("\\t"),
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

/// True when a filename is VCS/editor/manifest metadata or matches `extra_patterns`.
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
        let p = pat.trim().to_ascii_lowercase();
        if p.is_empty() {
            continue;
        }
        // If caller passes just filename vs pattern containing '/', match filename if pattern has no '/'.
        let pat_leaf = p.rsplit('/').next().unwrap_or(&p);
        if simple_glob_match(pat_leaf, &lower) {
            return true;
        }
    }
    false
}

/// Minimal ASCII `*` / `?` wildcard matcher (used by manifest `ignore` patterns).
pub fn simple_glob_match(pat: &str, text: &str) -> bool {
    let (p, s) = (pat.as_bytes(), text.as_bytes());
    let (mut pi, mut si) = (0usize, 0usize);
    let mut star_pi: Option<usize> = None;
    let mut star_si = 0usize;
    while si < s.len() {
        if pi < p.len() && (p[pi] == b'?' || p[pi] == s[si]) {
            pi += 1;
            si += 1;
        } else if pi < p.len() && p[pi] == b'*' {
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
    while pi < p.len() && p[pi] == b'*' {
        pi += 1;
    }
    pi == p.len()
}

fn dep_lookup_map(nodes: &[DepNode]) -> BTreeMap<String, usize> {
    let mut map = BTreeMap::new();
    for (idx, n) in nodes.iter().enumerate() {
        map.entry(n.uid.to_ascii_lowercase()).or_insert(idx);
        if let Some(mid) = &n.manifest_id {
            let k = mid.trim().to_ascii_lowercase();
            if !k.is_empty() {
                map.entry(k).or_insert(idx);
            }
        }
    }
    map
}

/// Validate `requires`, `incompatible`, and `load_after` / `load_before` constraints across active mods.
///
/// Active list order uses CX "top wins" semantics: index `0` has highest priority.
/// Therefore `A.load_after = ["B"]` expects `pos(A) < pos(B)`.
pub fn validate_dependencies(active: &[DepNode], all: &[DepNode]) -> Vec<DepIssue> {
    let active_map = dep_lookup_map(active);
    let all_map = dep_lookup_map(all);
    let mut issues = Vec::new();
    let mut incomp_seen: BTreeSet<(usize, usize)> = BTreeSet::new();
    // Directed edges u -> v meaning u must precede v.
    let n = active.len();
    let mut edges: Vec<BTreeSet<usize>> = alloc::vec![BTreeSet::new(); n];

    for (idx, node) in active.iter().enumerate() {
        for req in &node.requires {
            let key = req.trim().to_ascii_lowercase();
            if key.is_empty() || active_map.contains_key(&key) {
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
            if let Some(&other_idx) = active_map.get(&key) {
                if other_idx == idx {
                    continue;
                }
                let pair = if idx < other_idx {
                    (idx, other_idx)
                } else {
                    (other_idx, idx)
                };
                if incomp_seen.insert(pair) {
                    issues.push(DepIssue {
                        kind: DepIssueKind::IncompatibleActive,
                        mod_uid: node.uid.clone(),
                        target: active[other_idx].uid.clone(),
                        message: format!(
                            "'{}' is marked incompatible with '{}'",
                            node.display_name, active[other_idx].display_name
                        ),
                    });
                }
            }
        }

        for target in &node.load_after {
            let key = target.trim().to_ascii_lowercase();
            if let Some(&other_idx) = active_map.get(&key) {
                if other_idx == idx {
                    continue;
                }
                edges[idx].insert(other_idx);
                if idx > other_idx {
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

        for target in &node.load_before {
            let key = target.trim().to_ascii_lowercase();
            if let Some(&other_idx) = active_map.get(&key) {
                if other_idx == idx {
                    continue;
                }
                edges[other_idx].insert(idx);
                if idx < other_idx {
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
    }

    // Detect directed cycles using Kahn peeling.
    let mut indeg = alloc::vec![0usize; n];
    for adj in &edges {
        for &v in adj {
            indeg[v] += 1;
        }
    }
    let mut queue = Vec::new();
    for (u, &d) in indeg.iter().enumerate() {
        if d == 0 {
            queue.push(u);
        }
    }
    let mut visited = 0usize;
    let mut qi = 0usize;
    while qi < queue.len() {
        let u = queue[qi];
        qi += 1;
        visited += 1;
        for &v in &edges[u] {
            indeg[v] -= 1;
            if indeg[v] == 0 {
                queue.push(v);
            }
        }
    }
    if visited < n {
        for (idx, &d) in indeg.iter().enumerate() {
            if d > 0 {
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
    }

    issues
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
            if let Some(&other) = map.get(&t.trim().to_ascii_lowercase())
                && other != idx
            {
                edges[idx].insert(other);
            }
        }
        for t in &m.load_before {
            if let Some(&other) = map.get(&t.trim().to_ascii_lowercase())
                && other != idx
            {
                edges[other].insert(idx);
            }
        }
    }

    // Soft dependency hint from `requires` (A overrides required B -> A -> B) unless B already precedes A.
    for (idx, m) in mods.iter().enumerate() {
        for r in &m.requires {
            if let Some(&other) = map.get(&r.trim().to_ascii_lowercase())
                && other != idx
                && !edges[other].contains(&idx)
            {
                edges[idx].insert(other);
            }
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

    while !ready.is_empty() {
        // Choose highest priority descending, then lowest original index.
        ready.sort_by(|&a, &b| mods[b].priority.cmp(&mods[a].priority).then(a.cmp(&b)));
        let u = ready.remove(0);
        if picked[u] {
            continue;
        }
        picked[u] = true;
        out_indices.push(u);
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
    if out_indices.len() < n {
        let mut cyc_names = Vec::new();
        for (idx, &was_picked) in picked.iter().enumerate() {
            if !was_picked {
                cyc_names.push(mods[idx].display_name.clone());
                out_indices.push(idx);
            }
        }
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
}
