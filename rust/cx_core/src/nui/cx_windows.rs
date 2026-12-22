//! Verus-verified `StdAbi` (libstdc++ vs MSVC C++ container layouts), bounded `nlohmann::json`
//! formatting, minimal RFC 8259 JSON DOM, and `CxTranslate` JSON-to-policy planner
//! (`managed/Framework/Engine/NuiStdLayouts.cs`, `managed/Services/Nui/Cx/{CxTranslate,CxWindows,NuiJsonRead,CxEvent}.cs`).

extern crate alloc;

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::framework::policy_store::{
    MAX_LINES, MAX_PROP_KEY_BYTES, RefusalKind, refusal_kind_of, scan_policy_lines,
};

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

/// `NuiJsonRead` traversal limits.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const JSON_MAX_NODES: usize = 20_000;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const JSON_MAX_DEPTH: usize = 64;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const JSON_MAX_TEXT: usize = 200_000;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const JSON_VALUE_BYTES: usize = 16;

/// `NuiStdString` geometry.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STD_STRING_BYTES: usize = 32;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STD_STRING_INLINE_MAX: usize = 15;

/// `NuiBindQueue` (`std::deque<Nui::JSON::BindUpdate>`) limits.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DEQUE_CAP: usize = 4096;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DEQUE_GCC_PER_NODE: usize = 8;

/// `CxWindows` & `CxEvent` limits.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CX_STALE_MS: u64 = 3000;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CX_MAX_WINDOWS: usize = 64;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CX_MAX_OUTBOX: usize = 16;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CX_EVENTS_PER_TICK: usize = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CX_MAX_BINDS: usize = 64;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CX_EVENT_MAX_TEXT: usize = 200;

/// `nlohmann::json::value_t` tags (`NuiJsonRead`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const JTYPE_NULL: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const JTYPE_OBJECT: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const JTYPE_ARRAY: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const JTYPE_STRING: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const JTYPE_BOOL: u8 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const JTYPE_INT: u8 = 5;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const JTYPE_UINT: u8 = 6;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const JTYPE_FLOAT: u8 = 7;

/// Compiler ABI layout parameters for `std::string` and `std::map` (`NuiStdLayouts.cs`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct StdAbiLayout {
    pub is_msvc: bool,
    pub str_size_at: usize,
    pub str_cap_at: isize,
    pub str_inline_at: usize,
    pub map_head_node: bool,
    pub map_root_at: usize,
    pub map_head_parent_at: usize,
    pub node_left_at: usize,
    pub node_parent_at: usize,
    pub node_right_at: usize,
    pub node_nil_at: usize,
}

impl StdAbiLayout {
    pub const GCC: Self = Self {
        is_msvc: false,
        str_size_at: 8,
        str_cap_at: -1,
        str_inline_at: 16,
        map_head_node: false,
        map_root_at: 16,
        map_head_parent_at: 0,
        node_left_at: 16,
        node_parent_at: 8,
        node_right_at: 24,
        node_nil_at: 0,
    };

    pub const MSVC: Self = Self {
        is_msvc: true,
        str_size_at: 16,
        str_cap_at: 24,
        str_inline_at: 0,
        map_head_node: true,
        map_root_at: 0,
        map_head_parent_at: 8,
        node_left_at: 0,
        node_parent_at: 8,
        node_right_at: 16,
        node_nil_at: 25,
    };
}

/// Verified check that a `std::vector<nlohmann::json>` byte span `[first, last]` is ordered and bounded.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (last >= first && ((last - first) as int) / (JSON_VALUE_BYTES as int) <= JSON_MAX_NODES as int),
))]
pub const fn json_array_range_valid(first: usize, last: usize) -> bool {
    last >= first && (last - first) / JSON_VALUE_BYTES <= JSON_MAX_NODES
}

/// Verified MSVC `std::string` inline-buffer predicate (`cap < 16` => SSO inline at `+0`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (cap <= STD_STRING_INLINE_MAX as u64),
))]
pub const fn msvc_string_is_inline(cap: u64) -> bool {
    cap < (STD_STRING_INLINE_MAX as u64 + 1)
}

/// Verified MSVC deque bounded element count (`0` if invalid or over `DEQUE_CAP`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <= DEQUE_CAP as u64,
        (map_null || size > DEQUE_CAP as u64) ==> r == 0,
))]
pub const fn msvc_deque_bounded_size(size: u64, map_null: bool) -> u64 {
    if map_null || size > DEQUE_CAP as u64 {
        0
    } else {
        size
    }
}

/// Verified check for whether a refusal can be queued into a window outbox (`len < CX_MAX_OUTBOX && !dup`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (outbox_len < CX_MAX_OUTBOX && !dup),
))]
pub const fn can_queue_outbox(outbox_len: usize, dup: bool) -> bool {
    outbox_len < CX_MAX_OUTBOX && !dup
}

/// Lowercase ASCII hex nibble `0..=15 -> '0'..='9' | 'a'..='f'`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        v < 16,
    ensures
        (b'0' <= r && r <= b'9') || (b'a' <= r && r <= b'f'),
))]
pub const fn hex_nibble_lower(v: u8) -> u8 {
    if v < 10 {
        b'0' + v
    } else {
        b'a' + (v - 10)
    }
}

/// Escape `s` matching `.NET`'s `JavaScriptEncoder.UnsafeRelaxedJsonEscaping` wrapped in double quotes.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn write_json_quoted(out: &mut String, s: &str) {
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\x08' => out.push_str("\\b"),
            '\x0c' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 || c == '\x7f' => {
                let v = c as u32;
                out.push_str("\\u00");
                out.push(hex_nibble_lower(((v >> 4) & 0xF) as u8) as char);
                out.push(hex_nibble_lower((v & 0xF) as u8) as char);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

/// Format an IEEE-754 `f64` cleanly for compact JSON (`"null"` if non-finite).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn fmt_json_float(out: &mut String, d: f64) {
    if !d.is_finite() {
        out.push_str("null");
    } else if d == 0.0 {
        out.push('0');
    } else {
        out.push_str(&format!("{d}"));
    }
}

// ---------------------------------------------------------------------------
// Minimal RFC 8259 JSON parser (preserving source byte ranges for GetRawText)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub enum JsonKind {
    Null,
    Bool(bool),
    Num,
    Str(String),
    Arr(Vec<JsonNode>),
    Obj(Vec<(String, JsonNode)>),
}

#[derive(Clone, Debug)]
pub struct JsonNode {
    pub start: usize,
    pub end: usize,
    pub kind: JsonKind,
}

impl JsonNode {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn raw<'a>(&self, src: &'a str) -> &'a str {
        src.get(self.start..self.end).unwrap_or("")
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn get_prop(&self, key: &str) -> Option<&JsonNode> {
        let JsonKind::Obj(entries) = &self.kind else {
            return None;
        };
        entries.iter().rev().find(|(k, _)| k == key).map(|(_, v)| v)
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn bound_text(&self, src: &str) -> String {
        match &self.kind {
            JsonKind::Str(s) => s.clone(),
            JsonKind::Num => String::from(self.raw(src)),
            JsonKind::Bool(true) => String::from("1"),
            JsonKind::Bool(false) => String::from("0"),
            _ => String::new(),
        }
    }
}

struct Parser<'a> {
    src: &'a str,
    b: &'a [u8],
    i: usize,
}

impl<'a> Parser<'a> {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn skip_ws(&mut self) {
        while self.i < self.b.len() && matches!(self.b[self.i], b' ' | b'\t' | b'\r' | b'\n') {
            self.i += 1;
        }
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn parse_val(&mut self, depth: usize) -> Result<JsonNode, ()> {
        if depth > JSON_MAX_DEPTH {
            return Err(());
        }
        self.skip_ws();
        let start = self.i;
        let ch = *self.b.get(self.i).ok_or(())?;
        let kind = match ch {
            b'{' => self.parse_obj(depth)?,
            b'[' => self.parse_arr(depth)?,
            b'"' => JsonKind::Str(self.parse_str()?),
            b't' => {
                self.expect_lit(b"true")?;
                JsonKind::Bool(true)
            }
            b'f' => {
                self.expect_lit(b"false")?;
                JsonKind::Bool(false)
            }
            b'n' => {
                self.expect_lit(b"null")?;
                JsonKind::Null
            }
            b'-' | b'0'..=b'9' => {
                self.skip_num()?;
                JsonKind::Num
            }
            _ => return Err(()),
        };
        Ok(JsonNode {
            start,
            end: self.i,
            kind,
        })
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn expect_lit(&mut self, lit: &[u8]) -> Result<(), ()> {
        if self.b.get(self.i..self.i + lit.len()) == Some(lit) {
            self.i += lit.len();
            Ok(())
        } else {
            Err(())
        }
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn skip_num(&mut self) -> Result<(), ()> {
        if self.b.get(self.i) == Some(&b'-') {
            self.i += 1;
        }
        match self.b.get(self.i) {
            Some(b'0') => self.i += 1,
            Some(b'1'..=b'9') => {
                while self.i < self.b.len() && self.b[self.i].is_ascii_digit() {
                    self.i += 1;
                }
            }
            _ => return Err(()),
        }
        if self.b.get(self.i) == Some(&b'.') {
            self.i += 1;
            if !matches!(self.b.get(self.i), Some(b'0'..=b'9')) {
                return Err(());
            }
            while self.i < self.b.len() && self.b[self.i].is_ascii_digit() {
                self.i += 1;
            }
        }
        if matches!(self.b.get(self.i), Some(b'e' | b'E')) {
            self.i += 1;
            if matches!(self.b.get(self.i), Some(b'+' | b'-')) {
                self.i += 1;
            }
            if !matches!(self.b.get(self.i), Some(b'0'..=b'9')) {
                return Err(());
            }
            while self.i < self.b.len() && self.b[self.i].is_ascii_digit() {
                self.i += 1;
            }
        }
        Ok(())
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn parse_hex4(&mut self) -> Result<u16, ()> {
        let mut val = 0u16;
        for _ in 0..4 {
            let b = *self.b.get(self.i).ok_or(())?;
            self.i += 1;
            let d = match b {
                b'0'..=b'9' => (b - b'0') as u16,
                b'a'..=b'f' => (b - b'a' + 10) as u16,
                b'A'..=b'F' => (b - b'A' + 10) as u16,
                _ => return Err(()),
            };
            val = (val << 4) | d;
        }
        Ok(val)
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn parse_str(&mut self) -> Result<String, ()> {
        if self.b.get(self.i) != Some(&b'"') {
            return Err(());
        }
        self.i += 1;
        let mut out = String::new();
        while self.i < self.b.len() {
            let b = self.b[self.i];
            if b == b'"' {
                self.i += 1;
                return Ok(out);
            }
            if b < 0x20 {
                return Err(());
            }
            if b == b'\\' {
                self.i += 1;
                let esc = *self.b.get(self.i).ok_or(())?;
                self.i += 1;
                match esc {
                    b'"' => out.push('"'),
                    b'\\' => out.push('\\'),
                    b'/' => out.push('/'),
                    b'b' => out.push('\x08'),
                    b'f' => out.push('\x0c'),
                    b'n' => out.push('\n'),
                    b'r' => out.push('\r'),
                    b't' => out.push('\t'),
                    b'u' => {
                        let u = self.parse_hex4()?;
                        if (0xD800..=0xDBFF).contains(&u) {
                            if self.b.get(self.i..self.i + 2) != Some(b"\\u") {
                                return Err(());
                            }
                            self.i += 2;
                            let lo = self.parse_hex4()?;
                            if !(0xDC00..=0xDFFF).contains(&lo) {
                                return Err(());
                            }
                            let cp = 0x10000 + (((u as u32 - 0xD800) << 10) | (lo as u32 - 0xDC00));
                            out.push(char::from_u32(cp).ok_or(())?);
                        } else {
                            out.push(char::from_u32(u as u32).ok_or(())?);
                        }
                    }
                    _ => return Err(()),
                }
            } else if b < 0x80 {
                let start = self.i;
                while self.i < self.b.len() {
                    let c = self.b[self.i];
                    if c < 0x20 || c >= 0x80 || c == b'"' || c == b'\\' {
                        break;
                    }
                    self.i += 1;
                }
                out.push_str(self.src.get(start..self.i).ok_or(())?);
            } else {
                let ch = self.src.get(self.i..).and_then(|s| s.chars().next()).ok_or(())?;
                out.push(ch);
                self.i += ch.len_utf8();
            }
        }
        Err(())
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn parse_arr(&mut self, depth: usize) -> Result<JsonKind, ()> {
        self.i += 1; // '['
        let mut items = Vec::new();
        self.skip_ws();
        if self.b.get(self.i) == Some(&b']') {
            self.i += 1;
            return Ok(JsonKind::Arr(items));
        }
        loop {
            items.push(self.parse_val(depth + 1)?);
            self.skip_ws();
            match self.b.get(self.i) {
                Some(b',') => self.i += 1,
                Some(b']') => {
                    self.i += 1;
                    return Ok(JsonKind::Arr(items));
                }
                _ => return Err(()),
            }
        }
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn parse_obj(&mut self, depth: usize) -> Result<JsonKind, ()> {
        self.i += 1; // '{'
        let mut entries = Vec::new();
        self.skip_ws();
        if self.b.get(self.i) == Some(&b'}') {
            self.i += 1;
            return Ok(JsonKind::Obj(entries));
        }
        loop {
            self.skip_ws();
            let k = self.parse_str()?;
            self.skip_ws();
            if self.b.get(self.i) != Some(&b':') {
                return Err(());
            }
            self.i += 1;
            let v = self.parse_val(depth + 1)?;
            entries.push((k, v));
            self.skip_ws();
            match self.b.get(self.i) {
                Some(b',') => self.i += 1,
                Some(b'}') => {
                    self.i += 1;
                    return Ok(JsonKind::Obj(entries));
                }
                _ => return Err(()),
            }
        }
    }
}

/// Parse complete UTF-8 JSON document (`depth <= JSON_MAX_DEPTH`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn parse_json(src: &str) -> Result<JsonNode, ()> {
    let mut p = Parser {
        src,
        b: src.as_bytes(),
        i: 0,
    };
    let root = p.parse_val(0)?;
    p.skip_ws();
    if p.i != p.b.len() {
        return Err(());
    }
    Ok(root)
}

// ---------------------------------------------------------------------------
// CxTranslate (`managed/Services/Nui/Cx/CxTranslate.cs`)
// ---------------------------------------------------------------------------

pub const CX_MEMBER: &str = "cx";
pub const CX_POLICY_MEMBER: &str = "cx_policy";

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CxSet {
    pub key: String,
    pub value: String,
    pub bind: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CxRefusal {
    pub kind: RefusalKind,
    pub key: String,
    pub value: String,
    pub reason: String,
}

#[derive(Clone, Debug, Default)]
pub struct CxPlan {
    pub sets: Vec<CxSet>,
    pub refused: Vec<CxRefusal>,
    pub headless: bool,
    pub payload_bind: Option<String>,
    /// Window `cx` entries dropped past `CX_MAX_PLAN_ENTRIES`.
    pub dropped: usize,
}

/// Most sets plus refusals one window's `cx` members yield: a real window declares a handful of settings, so
/// 512 is far above real content and bounds what a server-built window can make the client copy and log.
/// A headless `cx_policy` plan is not held to it: `MAX_LINES` and the policy packet cap bound that path.
pub const CX_MAX_PLAN_ENTRIES: usize = 512;

/// Bytes of an over-long key a refusal keeps, so a refused key never carries the server's whole string.
pub const CX_REFUSED_KEY_PREVIEW: usize = 64;

/// Whether `plan` has room for one more window entry; counts the drop when it does not.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn room(plan: &mut CxPlan) -> bool {
    if plan.headless || plan.sets.len() + plan.refused.len() < CX_MAX_PLAN_ENTRIES {
        true
    } else {
        plan.dropped += 1;
        false
    }
}

/// Whether the key the `parts` compose stays within `MAX_PROP_KEY_BYTES`, checked before composing it.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn key_fits(parts: &[&str]) -> bool {
    parts.iter().map(|p| p.len()).sum::<usize>() <= MAX_PROP_KEY_BYTES
}

/// The head of `s`, at most `CX_REFUSED_KEY_PREVIEW` bytes on a char boundary, marked when cut.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn clip_key(s: &str) -> String {
    if s.len() <= CX_REFUSED_KEY_PREVIEW {
        return String::from(s);
    }
    let mut e = CX_REFUSED_KEY_PREVIEW;
    while e > 0 && !s.is_char_boundary(e) {
        e -= 1;
    }
    format!("{}...", &s[..e])
}

/// Refuse a key the `parts` would compose past `MAX_PROP_KEY_BYTES`, naming only its clipped head.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn refuse_long_key(plan: &mut CxPlan, parts: &[&str], what: &str) {
    let mut head = String::new();
    'parts: for p in parts {
        for c in p.chars() {
            if head.len() >= CX_REFUSED_KEY_PREVIEW {
                head.push_str("...");
                break 'parts;
            }
            head.push(c);
        }
    }
    let reason = format!("{what} is longer than {MAX_PROP_KEY_BYTES} bytes");
    refuse(plan, head, String::new(), &reason);
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn refuse(plan: &mut CxPlan, key: String, value: String, reason: &str) {
    if !room(plan) {
        return;
    }
    let key = if key.len() > MAX_PROP_KEY_BYTES { clip_key(&key) } else { key };
    let kind = refusal_kind_of(key.as_bytes());
    plan.refused.push(CxRefusal {
        kind,
        key,
        value,
        reason: String::from(reason),
    });
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn model_key_from_str(s: &str) -> Option<String> {
    const PREFIX: &str = "@model:";
    if s.len() > PREFIX.len() && s.starts_with(PREFIX) {
        Some(String::from(&s[PREFIX.len()..]))
    } else {
        None
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn model_key(owner: &JsonNode) -> Option<String> {
    let JsonKind::Obj(entries) = &owner.kind else {
        return None;
    };
    for (name, val) in entries {
        if name == CX_MEMBER {
            continue;
        }
        match &val.kind {
            JsonKind::Obj(inner) => {
                for (_, q) in inner {
                    if let JsonKind::Str(s) = &q.kind
                        && let Some(k) = model_key_from_str(s)
                    {
                        return Some(k);
                    }
                }
            }
            JsonKind::Str(s) => {
                if let Some(k) = model_key_from_str(s) {
                    return Some(k);
                }
            }
            _ => {}
        }
    }
    None
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn scalar_with_mode(
    plan: &mut CxPlan,
    key: String,
    v: &JsonNode,
    src: &str,
    release_null: bool,
    allow_binds: bool,
    invalid_reason: &str,
) {
    if !room(plan) {
        return;
    }
    match &v.kind {
        JsonKind::Str(_) | JsonKind::Num | JsonKind::Bool(_) => {
            plan.sets.push(CxSet {
                key,
                value: v.bound_text(src),
                bind: None,
            });
        }
        JsonKind::Null if release_null => {
            plan.sets.push(CxSet {
                key,
                value: String::new(),
                bind: None,
            });
        }
        JsonKind::Arr(elems) => {
            let mut sb = String::new();
            for c in elems {
                if !matches!(c.kind, JsonKind::Num) {
                    refuse(plan, key, String::from(v.raw(src)), "a list holds numbers only");
                    return;
                }
                if !sb.is_empty() {
                    sb.push(',');
                }
                sb.push_str(c.raw(src));
            }
            plan.sets.push(CxSet {
                key,
                value: sb,
                bind: None,
            });
        }
        JsonKind::Obj(_) => {
            if let Some(bnode) = v.get_prop("bind") {
                if !allow_binds {
                    refuse(
                        plan,
                        key,
                        String::from(v.raw(src)),
                        "a bound policy update cannot declare another bind",
                    );
                    return;
                }
                if let JsonKind::Str(b) = &bnode.kind
                    && !b.is_empty()
                {
                    plan.sets.push(CxSet {
                        key,
                        value: String::new(),
                        bind: Some(b.clone()),
                    });
                    return;
                }
            }
            refuse(plan, key, String::from(v.raw(src)), invalid_reason);
        }
        JsonKind::Null => {
            refuse(plan, key, String::from(v.raw(src)), invalid_reason);
        }
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn scalar(plan: &mut CxPlan, key: String, v: &JsonNode, src: &str) {
    scalar_with_mode(
        plan,
        key,
        v,
        src,
        false,
        true,
        "a setting is a number, text, a list of numbers or {\"bind\": name}",
    );
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn is_raw_json_policy_key(key: &str) -> bool {
    key.eq_ignore_ascii_case("cardstyle")
        || key.eq_ignore_ascii_case("nameplatestyle")
        || (key.len() > 5 && key.as_bytes()[..5].eq_ignore_ascii_case(b"card."))
        || (key.len() > 4 && key.as_bytes()[..4].eq_ignore_ascii_case(b"sky."))
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn policy_scalar(plan: &mut CxPlan, key: String, v: &JsonNode, src: &str, allow_binds: bool) {
    if is_raw_json_policy_key(&key) && matches!(v.kind, JsonKind::Obj(_) | JsonKind::Arr(_)) {
        let is_bind = matches!(&v.kind, JsonKind::Obj(entries) if entries.len() == 1 && entries[0].0 == "bind");
        if !is_bind {
            plan.sets.push(CxSet {
                key,
                value: String::from(v.raw(src)),
                bind: None,
            });
            return;
        }
    }
    let reason = if allow_binds {
        "a policy value is a number, text, bool, null, list of numbers or {\"bind\": name}"
    } else {
        "a policy value is a number, text, bool, null or list of numbers"
    };
    scalar_with_mode(plan, key, v, src, true, allow_binds, reason);
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn translate_policy_lines(plan: &mut CxPlan, text: &str) {
    match scan_policy_lines(text.as_bytes()) {
        Err(total) => {
            plan.refused.push(CxRefusal {
                kind: RefusalKind::Line,
                key: String::from("(whole message)"),
                value: format!("{total} lines"),
                reason: format!("more than {MAX_LINES} lines"),
            });
        }
        Ok(spans) => {
            for s in spans {
                if s.has_eq == 0 {
                    let ls = s.line_start as usize;
                    let le = ls + s.line_len as usize;
                    plan.refused.push(CxRefusal {
                        kind: RefusalKind::Line,
                        key: String::from(&text[ls..le]),
                        value: String::new(),
                        reason: String::from("no '=' in the line"),
                    });
                } else {
                    let ks = s.key_start as usize;
                    let ke = ks + s.key_len as usize;
                    let vs = s.val_start as usize;
                    let ve = vs + s.val_len as usize;
                    plan.sets.push(CxSet {
                        key: String::from(&text[ks..ke]),
                        value: String::from(&text[vs..ve]),
                        bind: None,
                    });
                }
            }
        }
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn translate_policy_node(plan: &mut CxPlan, node: &JsonNode, src: &str, allow_binds: bool) {
    match &node.kind {
        JsonKind::Obj(entries) => {
            if allow_binds && entries.len() == 1 && entries[0].0 == "bind" {
                if let JsonKind::Str(b) = &entries[0].1.kind
                    && !b.is_empty()
                {
                    plan.payload_bind = Some(b.clone());
                } else {
                    refuse(
                        plan,
                        String::from(CX_POLICY_MEMBER),
                        String::from(node.raw(src)),
                        "bind name must be non-empty text",
                    );
                }
                return;
            }
            // Emit global wildcard, prefix wildcards, then regular entries so resets precede sets.
            for (k, v) in entries {
                if k == "*" {
                    policy_scalar(plan, k.clone(), v, src, allow_binds);
                }
            }
            for (k, v) in entries {
                if k != "*" && k.ends_with(".*") {
                    policy_scalar(plan, k.clone(), v, src, allow_binds);
                }
            }
            for (k, v) in entries {
                if k == "*" || k.ends_with(".*") {
                    continue;
                }
                if k.is_empty() {
                    plan.refused.push(CxRefusal {
                        kind: RefusalKind::Line,
                        key: String::from(CX_POLICY_MEMBER),
                        value: String::from(v.raw(src)),
                        reason: String::from("policy key cannot be empty"),
                    });
                } else {
                    policy_scalar(plan, k.clone(), v, src, allow_binds);
                }
            }
        }
        JsonKind::Str(s) => translate_policy_lines(plan, s),
        JsonKind::Null if !allow_binds => {}
        _ => {
            let reason = if allow_binds {
                "cx_policy must be an object, PolicySet text or {\"bind\": name}"
            } else {
                "cx_policy payload must be an object, PolicySet text or null"
            };
            refuse(
                plan,
                String::from(CX_POLICY_MEMBER),
                String::from(node.raw(src)),
                reason,
            );
        }
    }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn raw_preview(json: &str) -> &str {
    if json.len() > 64 {
        let mut e = 64;
        while e > 0 && !json.is_char_boundary(e) {
            e -= 1;
        }
        &json[..e]
    } else {
        json
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn translate_window(plan: &mut CxPlan, window_id: &str, cx: &JsonNode, src: &str) {
    let JsonKind::Obj(entries) = &cx.kind else {
        refuse(
            plan,
            String::from("cx"),
            String::from(cx.raw(src)),
            "the window's cx member must be an object",
        );
        return;
    };
    if !key_fits(&["nui.", window_id, "."]) {
        refuse_long_key(plan, &["nui.", window_id], "the window id");
        return;
    }
    for (name, val) in entries {
        match name.as_str() {
            "cardstyle" => {
                if matches!(val.kind, JsonKind::Obj(_)) {
                    if !room(plan) {
                        continue;
                    }
                    plan.sets.push(CxSet {
                        key: String::from("cardstyle"),
                        value: String::from(val.raw(src)),
                        bind: None,
                    });
                } else {
                    refuse(
                        plan,
                        String::from("cardstyle"),
                        String::from(val.raw(src)),
                        "cardstyle must be an object",
                    );
                }
            }
            "held" => {
                if let JsonKind::Obj(held_entries) = &val.kind {
                    for (hn, hv) in held_entries {
                        if key_fits(&["held.", hn]) {
                            scalar(plan, format!("held.{hn}"), hv, src);
                        } else {
                            refuse_long_key(plan, &["held.", hn], "the held key");
                        }
                    }
                } else {
                    refuse(
                        plan,
                        String::from("held"),
                        String::from(val.raw(src)),
                        "held must be an object",
                    );
                }
            }
            other => {
                if key_fits(&["nui.", window_id, ".", other]) {
                    scalar(plan, format!("nui.{window_id}.{other}"), val, src);
                } else {
                    refuse_long_key(plan, &["nui.", window_id, ".", other], "the window key");
                }
            }
        }
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn translate_model(plan: &mut CxPlan, owner: &JsonNode, settings: &JsonNode, src: &str) {
    let Some(key) = model_key(owner) else {
        refuse(
            plan,
            String::from("model"),
            String::new(),
            "the element names no @model:<key> image",
        );
        return;
    };
    if !key_fits(&["model.", &key, "."]) {
        refuse_long_key(plan, &["model.", &key], "the model key");
        return;
    }
    let JsonKind::Obj(entries) = &settings.kind else {
        refuse(
            plan,
            format!("model.{key}"),
            String::from(settings.raw(src)),
            "model must be an object",
        );
        return;
    };
    for (name, val) in entries {
        if key_fits(&["model.", &key, ".", name]) {
            scalar(plan, format!("model.{key}.{name}"), val, src);
        } else {
            refuse_long_key(plan, &["model.", &key, ".", name], "the model key");
        }
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn translate_element(plan: &mut CxPlan, owner: &JsonNode, cx: &JsonNode, src: &str) {
    let JsonKind::Obj(entries) = &cx.kind else {
        refuse(
            plan,
            String::from("cx"),
            String::from(cx.raw(src)),
            "an element's cx member must be an object",
        );
        return;
    };
    let id = owner.get_prop("id").and_then(|v| match &v.kind {
        JsonKind::Str(s) if !s.is_empty() => Some(s.as_str()),
        _ => None,
    });
    if let Some(id_str) = id
        && !key_fits(&["held.pick.", id_str])
    {
        refuse_long_key(plan, &["cx.", id_str], "the element id");
        return;
    }
    for (name, val) in entries {
        match name.as_str() {
            "model" => translate_model(plan, owner, val, src),
            "card" => {
                if let Some(id_str) = id {
                    if matches!(val.kind, JsonKind::Obj(_) | JsonKind::Arr(_)) {
                        if !room(plan) {
                            continue;
                        }
                        plan.sets.push(CxSet {
                            key: format!("card.{id_str}"),
                            value: String::from(val.raw(src)),
                            bind: None,
                        });
                    } else {
                        refuse(
                            plan,
                            format!("card.{id_str}"),
                            String::from(val.raw(src)),
                            "card must be a card object or an array of them",
                        );
                    }
                } else {
                    refuse(
                        plan,
                        String::from("card"),
                        String::new(),
                        "a card needs the element to have an id",
                    );
                }
            }
            "pick" => {
                if let Some(id_str) = id {
                    scalar(plan, format!("held.pick.{id_str}"), val, src);
                } else {
                    refuse(
                        plan,
                        String::from("pick"),
                        String::new(),
                        "a pick needs the element to have an id",
                    );
                }
            }
            other => {
                refuse(
                    plan,
                    format!("cx.{other}"),
                    String::from(val.raw(src)),
                    "not a cx member an element reads",
                );
            }
        }
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn walk_elements(plan: &mut CxPlan, node: &JsonNode, src: &str) {
    match &node.kind {
        JsonKind::Arr(items) => {
            for item in items {
                walk_elements(plan, item, src);
            }
        }
        JsonKind::Obj(entries) => {
            for (name, val) in entries {
                if name == CX_MEMBER {
                    translate_element(plan, node, val, src);
                } else {
                    walk_elements(plan, val, src);
                }
            }
        }
        _ => {}
    }
}

/// Translate NUI window JSON `cx` or headless `cx_policy` members into policy sets and refusals (`CxTranslate.Translate`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn translate(window_id: &str, json: &str) -> CxPlan {
    let mut plan = CxPlan::default();
    let root = match parse_json(json) {
        Ok(r) => r,
        Err(()) => {
            refuse(
                &mut plan,
                String::from("cx"),
                String::from(raw_preview(json)),
                "the window JSON could not be read",
            );
            return plan;
        }
    };
    let JsonKind::Obj(entries) = &root.kind else {
        return plan;
    };
    if let Some(pol) = root.get_prop(CX_POLICY_MEMBER) {
        plan.headless = true;
        translate_policy_node(&mut plan, pol, json, true);
        return plan;
    }
    if let Some(wcx) = root.get_prop(CX_MEMBER) {
        translate_window(&mut plan, window_id, wcx, json);
    }
    for (name, val) in entries {
        if name != CX_MEMBER {
            walk_elements(&mut plan, val, json);
        }
    }
    if plan.dropped > 0 {
        plan.refused.push(CxRefusal {
            kind: refusal_kind_of(b"cx"),
            key: String::from("cx"),
            value: format!("{} more", plan.dropped),
            reason: format!("more than {CX_MAX_PLAN_ENTRIES} cx settings in one window"),
        });
    }
    plan
}

/// Translate a bound `cx_policy` update JSON payload (`NuiSetBind` object, `PolicySet` text, or `null`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn translate_policy_update(json: &str) -> CxPlan {
    let mut plan = CxPlan {
        headless: true,
        ..CxPlan::default()
    };
    let root = match parse_json(json) {
        Ok(r) => r,
        Err(()) => {
            refuse(
                &mut plan,
                String::from(CX_POLICY_MEMBER),
                String::from(raw_preview(json)),
                "the policy update JSON could not be read",
            );
            return plan;
        }
    };
    translate_policy_node(&mut plan, &root, json, false);
    plan
}

/// Extract scalar policy text from a bound update JSON payload (`CxTranslate.BoundText`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn bound_text_from_json(json: &str) -> Option<String> {
    parse_json(json).ok().map(|n| n.bound_text(json))
}

/// Extract a per-key bound policy value from an update JSON payload.
/// For raw-JSON card keys (`card.*`, `cardstyle`), JSON objects and arrays preserve their raw JSON
/// slice; `null` clears/releases the key (`""`); scalars and all other keys use [`JsonNode::bound_text`].
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn bound_policy_value_from_json(key: &str, json: &str) -> Option<String> {
    let node = parse_json(json).ok()?;
    if is_raw_json_policy_key(key) && matches!(node.kind, JsonKind::Obj(_) | JsonKind::Arr(_)) {
        return Some(String::from(node.raw(json)));
    }
    Some(node.bound_text(json))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_json_large_utf8_window_is_linear_and_exact() {
        const TARGET: usize = if cfg!(miri) { 4_000 } else { 120_000 };
        let mut s = String::from(r#"{"type":"window","title":"café — 日本語","cx":{"fadein":120},"text":""#);
        let filler = "alpha beta café — 日本語 ";
        while s.len() < TARGET {
            s.push_str(filler);
        }
        s.push_str("\"}\n");

        let root = parse_json(&s).expect("valid large utf8 json");
        let title = root.get_prop("title").expect("title");
        assert_eq!(title.bound_text(&s), "café — 日本語");
        let text = root.get_prop("text").expect("text");
        let text_val = text.bound_text(&s);
        assert!(text_val.starts_with("alpha beta café — 日本語"));
        assert!(text_val.len() >= TARGET - 1_000);
    }

    #[test]
    fn cx_policy_object_types_wildcards_and_binds() {
        let p = translate(
            "",
            r#"{"cx_policy":{
                "vfog.haze":0.3,
                "vfog.enabled":true,
                "vfog.lightshadows":false,
                "air.place":"crypt",
                "vfog.top":40,
                "custom.arr":[0,90,0],
                "ui.look":"",
                "vfog.*":null,
                "air.dust":null,
                "vfog.sun":{"bind":"sun_b"},
                "*":null
            }}"#,
        );
        assert!(p.headless);
        assert_eq!(p.payload_bind, None);
        assert!(p.refused.is_empty(), "refused: {:?}", p.refused);

        // Global wildcard '*', then 'vfog.*', then remaining entries in insertion order.
        assert_eq!(p.sets[0], CxSet { key: "*".into(), value: "".into(), bind: None });
        assert_eq!(p.sets[1], CxSet { key: "vfog.*".into(), value: "".into(), bind: None });
        assert!(p.sets.contains(&CxSet { key: "vfog.haze".into(), value: "0.3".into(), bind: None }));
        assert!(p.sets.contains(&CxSet { key: "vfog.enabled".into(), value: "1".into(), bind: None }));
        assert!(p.sets.contains(&CxSet { key: "vfog.lightshadows".into(), value: "0".into(), bind: None }));
        assert!(p.sets.contains(&CxSet { key: "air.place".into(), value: "crypt".into(), bind: None }));
        assert!(p.sets.contains(&CxSet { key: "vfog.top".into(), value: "40".into(), bind: None }));
        assert!(p.sets.contains(&CxSet { key: "custom.arr".into(), value: "0,90,0".into(), bind: None }));
        assert!(p.sets.contains(&CxSet { key: "ui.look".into(), value: "".into(), bind: None }));
        assert!(p.sets.contains(&CxSet { key: "air.dust".into(), value: "".into(), bind: None }));
        assert!(p.sets.contains(&CxSet {
            key: "vfog.sun".into(),
            value: String::new(),
            bind: Some("sun_b".into()),
        }));
    }

    #[test]
    fn cx_policy_whole_payload_bind_and_empty_object() {
        let p = translate("cx_policy", r#"{"cx_policy":{"bind":"pol"}}"#);
        assert!(p.headless);
        assert_eq!(p.payload_bind.as_deref(), Some("pol"));
        assert!(p.sets.is_empty());
        assert!(p.refused.is_empty());

        let empty = translate("", r#"{"cx_policy":{}}"#);
        assert!(empty.headless);
        assert_eq!(empty.payload_bind, None);
        assert!(empty.sets.is_empty());
        assert!(empty.refused.is_empty());
    }

    #[test]
    fn cx_policy_string_lines_preserves_order_and_refuses_bad_lines() {
        let p = translate("", r#"{"cx_policy":"vfog.*=\nvfog.enabled=1\nbadline\n=nokey\nvfog.haze=0.3\n"}"#);
        assert!(p.headless);
        assert_eq!(
            p.sets,
            vec![
                CxSet { key: "vfog.*".into(), value: "".into(), bind: None },
                CxSet { key: "vfog.enabled".into(), value: "1".into(), bind: None },
                CxSet { key: "vfog.haze".into(), value: "0.3".into(), bind: None },
            ]
        );
        assert_eq!(p.refused.len(), 2);
        assert_eq!(p.refused[0].kind, RefusalKind::Line);
        assert_eq!(p.refused[0].key, "badline");
        assert_eq!(p.refused[0].reason, "no '=' in the line");
        assert_eq!(p.refused[1].key, "=nokey");

        let mut too_many = String::from(r#"{"cx_policy":""#);
        for i in 0..=MAX_LINES {
            too_many.push_str(&format!("k{i}=1\\n"));
        }
        too_many.push_str(r#""}"#);
        let overflow = translate("", &too_many);
        assert!(overflow.headless);
        assert!(overflow.sets.is_empty());
        assert_eq!(overflow.refused.len(), 1);
        assert_eq!(overflow.refused[0].kind, RefusalKind::Line);
        assert_eq!(overflow.refused[0].key, "(whole message)");
    }

    #[test]
    fn cx_policy_malformed_still_sets_headless_and_refuses() {
        let num = translate("", r#"{"cx_policy":42}"#);
        assert!(num.headless);
        assert!(num.sets.is_empty());
        assert_eq!(num.refused.len(), 1);

        let empty_bind = translate("", r#"{"cx_policy":{"bind":""}}"#);
        assert!(empty_bind.headless);
        assert!(empty_bind.sets.is_empty());
        assert_eq!(empty_bind.refused.len(), 1);
        assert_eq!(empty_bind.refused[0].reason, "bind name must be non-empty text");

        let empty_key = translate("", r#"{"cx_policy":{"":1}}"#);
        assert!(empty_key.headless);
        assert!(empty_key.sets.is_empty());
        assert_eq!(empty_key.refused.len(), 1);
        assert_eq!(empty_key.refused[0].reason, "policy key cannot be empty");
    }

    #[test]
    fn cx_policy_update_handles_obj_string_null_and_errors() {
        let obj = translate_policy_update(r#"{"vfog.haze":0.25,"vfog.*":null}"#);
        assert!(obj.headless);
        assert_eq!(obj.sets.len(), 2);
        assert_eq!(obj.sets[0], CxSet { key: "vfog.*".into(), value: "".into(), bind: None });
        assert_eq!(obj.sets[1], CxSet { key: "vfog.haze".into(), value: "0.25".into(), bind: None });

        let text = translate_policy_update(r#""air.place=swamp\nair.enabled=1""#);
        assert!(text.headless);
        assert_eq!(text.sets.len(), 2);
        assert!(text.refused.is_empty());

        let nil = translate_policy_update("null");
        assert!(nil.headless);
        assert!(nil.sets.is_empty());
        assert!(nil.refused.is_empty());

        let nested_bind = translate_policy_update(r#"{"vfog.haze":{"bind":"x"}}"#);
        assert!(nested_bind.sets.is_empty());
        assert_eq!(nested_bind.refused.len(), 1);
        assert_eq!(nested_bind.refused[0].reason, "a bound policy update cannot declare another bind");

        let bad_val = translate_policy_update(r#"{"vfog.haze":{"x":1}}"#);
        assert!(bad_val.sets.is_empty());
        assert_eq!(bad_val.refused.len(), 1);

        let bad_arr = translate_policy_update(r#"{"custom.arr":[1,"x"]}"#);
        assert!(bad_arr.sets.is_empty());
        assert_eq!(bad_arr.refused.len(), 1);

        let bad_json = translate_policy_update("{bad");
        assert_eq!(bad_json.refused.len(), 1);
    }

    #[test]
    fn cx_policy_card_keys_emit_raw_json_objects_and_arrays() {
        let p = translate(
            "",
            r##"{"cx_policy":{
                "cardstyle":{"bg":"#14171d","border":"#a58a52"},
                "card.@item:1234":[{"width":260,"blocks":[{"type":"text","text":"Sword"}]}],
                "card.@item:*":{"width":220,"blocks":[{"type":"loading","text":"Loading..."}]},
                "card.@item:5678":[],
                "card.bound":{"bind":"card_b"},
                "card.@item:9999":null,
                "card.*":null
            }}"##,
        );
        assert!(p.headless);
        assert!(p.refused.is_empty(), "refused: {:?}", p.refused);
        assert_eq!(p.sets[0], CxSet { key: "card.*".into(), value: "".into(), bind: None });
        assert!(p.sets.contains(&CxSet {
            key: "cardstyle".into(),
            value: r##"{"bg":"#14171d","border":"#a58a52"}"##.into(),
            bind: None,
        }));
        assert!(p.sets.contains(&CxSet {
            key: "card.@item:1234".into(),
            value: r#"[{"width":260,"blocks":[{"type":"text","text":"Sword"}]}]"#.into(),
            bind: None,
        }));
        assert!(p.sets.contains(&CxSet {
            key: "card.@item:*".into(),
            value: r#"{"width":220,"blocks":[{"type":"loading","text":"Loading..."}]}"#.into(),
            bind: None,
        }));
        assert!(p.sets.contains(&CxSet {
            key: "card.@item:5678".into(),
            value: "[]".into(),
            bind: None,
        }));
        assert!(p.sets.contains(&CxSet {
            key: "card.bound".into(),
            value: String::new(),
            bind: Some("card_b".into()),
        }));
        assert!(p.sets.contains(&CxSet {
            key: "card.@item:9999".into(),
            value: String::new(),
            bind: None,
        }));

        // Bound policy update also accepts raw JSON objects/arrays for card.* and cardstyle.
        let upd = translate_policy_update(
            r#"{"cardstyle":{"pad":8},"card.@item:abcd":[{"blocks":[{"text":"Helm"}]}]}"#,
        );
        assert!(upd.refused.is_empty(), "refused: {:?}", upd.refused);
        assert_eq!(upd.sets.len(), 2);
        assert_eq!(upd.sets[0].value, r#"{"pad":8}"#);
        assert_eq!(upd.sets[1].value, r#"[{"blocks":[{"text":"Helm"}]}]"#);
    }

    #[test]
    fn cx_policy_sky_keys_emit_raw_json_objects() {
        let p = translate(
            "",
            r#"{"cx_policy":{"sky.driver":"server","sky.look":"avernus","sky.sun":{"dir":[0,1,0],"rate":0.5},"sky.profile.dusk":{"CLOUDS":1}}}"#,
        );
        assert!(p.refused.is_empty(), "refused: {:?}", p.refused);
        assert!(p.sets.contains(&CxSet { key: "sky.driver".into(), value: "server".into(), bind: None }));
        assert!(
            p.sets.contains(&CxSet { key: "sky.look".into(), value: "avernus".into(), bind: None }),
            "sky.look is a plain word, as sky.driver is"
        );
        assert!(p.sets.contains(&CxSet { key: "sky.sun".into(), value: r#"{"dir":[0,1,0],"rate":0.5}"#.into(), bind: None }));
        assert!(p.sets.contains(&CxSet { key: "sky.profile.dusk".into(), value: r#"{"CLOUDS":1}"#.into(), bind: None }));
        assert_eq!(
            bound_policy_value_from_json("SKY.weather", r#"{"cover":0.5}"#).as_deref(),
            Some(r#"{"cover":0.5}"#)
        );
        // the bare prefix is no key
        assert!(!is_raw_json_policy_key("sky."));
        assert!(is_raw_json_policy_key("sky.scene"), "the simple key takes its object raw, as every sky. key does");
    }

    #[test]
    fn bound_policy_value_from_json_preserves_raw_json_for_card_keys() {
        let arr = r#"[{"width":260,"blocks":[{"type":"text","text":"Sword"}]}]"#;
        let obj = r#"{"width":220,"blocks":[{"type":"loading","text":"Loading..."}]}"#;
        let style = r##"{"bg":"#14171d","border":"#a58a52"}"##;

        assert_eq!(
            bound_policy_value_from_json("card.@item:1234", arr).as_deref(),
            Some(arr)
        );
        assert_eq!(
            bound_policy_value_from_json("card.@item:*", obj).as_deref(),
            Some(obj)
        );
        assert_eq!(
            bound_policy_value_from_json("cardstyle", style).as_deref(),
            Some(style)
        );
        assert_eq!(
            bound_policy_value_from_json("card.@item:5678", "[]").as_deref(),
            Some("[]")
        );
        assert_eq!(
            bound_policy_value_from_json("card.@item:5678", "null").as_deref(),
            Some("")
        );
        assert_eq!(
            bound_policy_value_from_json("cardstyle", "null").as_deref(),
            Some("")
        );
        // Non-card keys keep scalar bound_text behavior.
        assert_eq!(
            bound_policy_value_from_json("vfog.haze", "0.25").as_deref(),
            Some("0.25")
        );
        assert_eq!(
            bound_policy_value_from_json("vfog.enabled", "true").as_deref(),
            Some("1")
        );
        assert_eq!(
            bound_policy_value_from_json("vfog.haze", r#"{"x":1}"#).as_deref(),
            Some("")
        );
        assert_eq!(bound_policy_value_from_json("card.@item:1", "{bad"), None);
    }

    #[test]
    fn visual_cx_window_is_not_headless() {
        let w = translate("w1", r#"{"type":"window","cx":{"fadein":120}}"#);
        assert!(!w.headless);
        assert_eq!(w.payload_bind, None);
        assert_eq!(w.sets, vec![CxSet { key: "nui.w1.fadein".into(), value: "120".into(), bind: None }]);
    }

    fn members(n: usize) -> String {
        let mut s = String::new();
        for i in 0..n {
            if i > 0 {
                s.push(',');
            }
            s.push_str(&format!("\"m{i}\":1"));
        }
        s
    }

    #[test]
    fn long_window_id_refuses_the_window_cx_block_once() {
        let id = "w".repeat(MAX_PROP_KEY_BYTES);
        let json = format!(r#"{{"type":"window","cx":{{{}}}}}"#, members(100));
        let p = translate(&id, &json);
        assert!(p.sets.is_empty());
        assert_eq!(p.refused.len(), 1);
        assert!(p.refused[0].key.len() <= CX_REFUSED_KEY_PREVIEW + 3);
        assert!(p.refused[0].key.starts_with("nui.www"));
        // A window id that fits keeps its members.
        let p = translate("w1", &json);
        assert_eq!(p.sets.len(), 100);
        assert!(p.refused.is_empty());
    }

    #[test]
    fn long_model_key_refuses_the_model_block_once() {
        let key = "k".repeat(MAX_PROP_KEY_BYTES);
        let json = format!(
            r#"{{"type":"window","root":{{"value":"@model:{key}","cx":{{"model":{{{}}}}}}}}}"#,
            members(100)
        );
        let p = translate("w1", &json);
        assert!(p.sets.is_empty());
        assert_eq!(p.refused.len(), 1);
        assert!(p.refused[0].key.starts_with("model.kkk"));
        assert!(p.refused[0].key.len() <= CX_REFUSED_KEY_PREVIEW + 3);
        let p = translate("w1", r#"{"root":{"value":"@model:orb","cx":{"model":{"spin":2}}}}"#);
        assert_eq!(p.sets, vec![CxSet { key: "model.orb.spin".into(), value: "2".into(), bind: None }]);
    }

    #[test]
    fn long_element_id_refuses_the_element_cx_block() {
        let id = "e".repeat(MAX_PROP_KEY_BYTES);
        let json = format!(r#"{{"root":{{"id":"{id}","cx":{{"pick":1,"card":{{}}}}}}}}"#);
        let p = translate("w1", &json);
        assert!(p.sets.is_empty());
        assert_eq!(p.refused.len(), 1);
        assert!(p.refused[0].key.len() <= CX_REFUSED_KEY_PREVIEW + 3);
    }

    #[test]
    fn window_cx_entries_stop_at_the_plan_cap() {
        let json = format!(r#"{{"type":"window","cx":{{{}}}}}"#, members(CX_MAX_PLAN_ENTRIES + 100));
        let p = translate("w1", &json);
        assert_eq!(p.sets.len(), CX_MAX_PLAN_ENTRIES);
        assert_eq!(p.dropped, 100);
        assert_eq!(p.refused.len(), 1);
        assert_eq!(p.refused[0].value, "100 more");
        // Headless policy plans are bounded by MAX_LINES and the packet cap, not this one.
        let mut obj = String::new();
        for i in 0..(CX_MAX_PLAN_ENTRIES + 10) {
            if i > 0 {
                obj.push(',');
            }
            obj.push_str(&format!("\"k{i}\":1"));
        }
        let p = translate("w1", &format!(r#"{{"cx_policy":{{{obj}}}}}"#));
        assert_eq!(p.sets.len(), CX_MAX_PLAN_ENTRIES + 10);
        assert_eq!(p.dropped, 0);
    }

    #[test]
    fn clip_key_cuts_on_a_char_boundary() {
        assert_eq!(clip_key("short"), "short");
        let s = "\u{e9}".repeat(CX_REFUSED_KEY_PREVIEW);
        let c = clip_key(&s);
        assert!(c.ends_with("..."));
        assert!(c.len() <= CX_REFUSED_KEY_PREVIEW + 3);
    }

    #[test]
    fn cx_policy_passes_nameplatestyle_json_verbatim() {
        let p = translate(
            "w1",
            r#"{"cx_policy":{"nameplatestyle":{"look":"flat","bg":"@panelbg/cc"}}}"#,
        );
        assert!(p.refused.is_empty());
        assert_eq!(p.sets.len(), 1);
        assert_eq!(p.sets[0].key, "nameplatestyle");
        assert_eq!(p.sets[0].value, r#"{"look":"flat","bg":"@panelbg/cc"}"#);
    }
}
