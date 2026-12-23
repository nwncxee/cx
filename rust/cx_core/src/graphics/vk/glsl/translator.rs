extern crate alloc;

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use super::bounds::bounds_inside_i64;
use super::lexer::{
    glsl_body_start, glsl_find_close_delim, glsl_is_builtin_type, glsl_is_loose_type,
    glsl_lex_ident, glsl_mask_comments, glsl_opaque_bind_kind, is_ascii_digit, is_decl_lead_qual,
    is_glsl_ws, is_horiz_ws, is_ident_cont, range_starts_decl,
};
use super::types::{
    BIND_STORAGE_BLOCK, BIND_UNIFORM_BLOCK, GLSL_BINDLESS_CAP_CONST, GLSL_LOOSE_BINDING,
    GLSL_MAX_LOCATIONS, GLSL_PUSH_MAX_BYTES, GLSL_PUSH_TAIL_AT, GLSL_PUSH_WORD,
    GLSL_VIZ_ON_CONST, PUSH_FILL_FLOAT, PUSH_FILL_INT, PUSH_FILL_UINT, VK_BINDLESS_SET,
};

// ===========================================================================
// 5. The GL 4.6 -> Vulkan 1.3 GLSL Translator (external to Verus)
// ===========================================================================

#[cfg_attr(verus_keep_ghost, verifier::external)]
const FIXED_PUSH: [(&str, &str); 8] = [
    ("int", "uDrawBase"),
    ("float", "uAlphaCut"),
    ("int", "uSsaoOn"),
    ("float", "uAoDirect"),
    ("int", "uDecal"),
    ("int", "uSolid"),
    ("int", "uOitGob"),
    ("float", "uPull"),
];

#[cfg_attr(verus_keep_ghost, verifier::external)]
const VIZ_UNIFORM: &str = "uViz";
#[cfg_attr(verus_keep_ghost, verifier::external)]
const VIZ_MEMBER: &str = "cxVizLive";
#[cfg_attr(verus_keep_ghost, verifier::external)]
const VIZ_ON: &str = "cxVizOn";
#[cfg_attr(verus_keep_ghost, verifier::external)]
const LAYOUT_MACRO: &str = "CX_ENGBLK";

/// The block [`LAYOUT_MACRO`] lays out, whose bytes are staged in the device's layout and no other.
const LAYOUT_BLOCK: &str = "CxEngine";
#[cfg_attr(verus_keep_ghost, verifier::external)]
const GL_FRAG_Z: &str = "cxGlFragZ";

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PushTailMember<'a> {
    pub glsl_type: &'a str,
    pub name: &'a str,
    pub at: i32,
    pub fill_kind: u8,
    pub fill_name: &'a str,
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GlslLooseOut {
    pub ty: String,
    pub name: String,
    pub array: String,
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
impl GlslLooseOut {
    /// Its elements: the literal in [`Self::array`]'s brackets, 1 for no array.
    pub fn count(&self) -> i32 {
        self.array.trim_matches(['[', ']']).parse().unwrap_or(1)
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GlslOpaqueOut {
    pub name: String,
    pub ty: String,
    pub set: u32,
    pub binding: u32,
    pub kind: u8,
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct GlslProgramOut {
    pub vs: String,
    pub fs: String,
    pub cs: String,
    pub ts: String,
    pub ms: String,
    pub loose: Vec<GlslLooseOut>,
    pub opaques: Vec<GlslOpaqueOut>,
    pub initializers: Vec<String>,
    pub error: Option<String>,
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[derive(Clone, Debug)]
struct Stmt {
    start: usize,
    end: usize,
    masked: String,
    term: u8,
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[derive(Clone, Debug)]
struct Decl {
    layout_inner: String,
    has_layout: bool,
    quals: String,
    storage: String,
    ty: String,
    names: Vec<(String, String, Option<String>)>,
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn spelling(name: &str) -> &str {
    if name == VIZ_UNIFORM { VIZ_MEMBER } else { name }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn tail_error(members: &[PushTailMember<'_>], tail_bytes: i32) -> Option<String> {
    for (i, m) in members.iter().enumerate() {
        let valid_type = matches!(m.glsl_type, "int" | "uint" | "float" | "bool");
        if !valid_type {
            return Some(format!(
                "push member {} is {}; the block carries scalars only",
                m.name, m.glsl_type
            ));
        }
        let fill_ok = match m.glsl_type {
            "int" => m.fill_kind == PUSH_FILL_INT,
            "uint" => m.fill_kind == PUSH_FILL_UINT,
            "float" => m.fill_kind == PUSH_FILL_FLOAT,
            "bool" => m.fill_kind == PUSH_FILL_INT || m.fill_kind == PUSH_FILL_UINT,
            _ => false,
        };
        if !fill_ok {
            return Some(format!(
                "push member {} is {} in the block and {} in the struct that stages it",
                m.name, m.glsl_type, m.fill_name
            ));
        }
        if FIXED_PUSH.iter().any(|&(_, n)| n == m.name) {
            return Some(format!(
                "push member {} is already one of the fixed per-batch values",
                m.name
            ));
        }
        for prev in &members[..i] {
            if prev.name == m.name {
                return Some(format!("push member {} is declared twice in the tail", m.name));
            }
        }
        let expected_at = (i as i32).saturating_mul(GLSL_PUSH_WORD);
        if m.at != expected_at {
            return Some(format!(
                "push member {} is member {} of the tail, at {}, and its field stages {}",
                m.name, i, expected_at, m.at
            ));
        }
    }
    let tail_sz = (members.len() as i64) * (GLSL_PUSH_WORD as i64);
    if !members.is_empty() && (tail_bytes as i64) != tail_sz {
        return Some(format!(
            "the push tail's {} members are {} bytes, the struct staging them {}",
            members.len(),
            tail_sz,
            tail_bytes
        ));
    }
    let total = (GLSL_PUSH_TAIL_AT as i64) + tail_sz;
    if !bounds_inside_i64(GLSL_PUSH_TAIL_AT as i64, tail_sz, GLSL_PUSH_MAX_BYTES as i64) {
        return Some(format!(
            "the push block would be {} bytes, past the {} the pipeline layout declares",
            total, GLSL_PUSH_MAX_BYTES
        ));
    }
    None
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn strip_bindless_ext(src: &str) -> String {
    let mut out = String::with_capacity(src.len());
    let bytes = src.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        let line_start = i;
        while i < bytes.len() && bytes[i] != b'\n' {
            i += 1;
        }
        let line_end = if i < bytes.len() { i + 1 } else { i };
        let line = &bytes[line_start..line_end];

        let mut p = 0usize;
        while p < line.len() && (line[p] == b' ' || line[p] == b'\t') {
            p += 1;
        }
        let mut is_ext = false;
        if line[p..].starts_with(b"#extension") {
            p += 10;
            let ws_start = p;
            while p < line.len() && is_horiz_ws(line[p]) {
                p += 1;
            }
            if p > ws_start && line[p..].starts_with(b"GL_ARB_bindless_texture") {
                let after = p + 23;
                if after == line.len() || !is_ident_cont(line[after]) {
                    is_ext = true;
                }
            }
        }
        if !is_ext {
            out.push_str(&src[line_start..line_end]);
        }
        i = line_end;
    }
    out
}

/// Rewrite every `sampler2D(handle)` construction into a nonuniform bindless array access and
/// strip `#extension GL_ARB_bindless_texture`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn glsl_bindless_rewrite(src: &str) -> Result<(String, bool, Option<String>), String> {
    let mut used = false;
    let s = strip_bindless_ext(src);
    let mask = glsl_mask_comments(s.as_bytes());
    let mut sb = String::with_capacity(s.len() + 256);
    let mut at = 0usize;

    let mut pos = 0usize;
    while pos < mask.len() {
        let prev_ok = pos == 0 || !is_ident_cont(mask[pos - 1]);
        if prev_ok && mask[pos..].starts_with(b"sampler2D") {
            let mut q = pos + 9;
            while q < mask.len() && is_glsl_ws(mask[q]) {
                q += 1;
            }
            if q < mask.len() && mask[q] == b'(' {
                let open = q;
                let Some(close) = glsl_find_close_delim(&mask, open, b'(', b')') else {
                    return Err(format!("an unclosed sampler2D( construction at {}", pos));
                };
                sb.push_str(&s[at..pos]);
                sb.push_str("cxTex2D[nonuniformEXT(cxTex2DAt((");
                sb.push_str(&s[open + 1..close]);
                sb.push_str(").x))]");
                at = close + 1;
                pos = at;
                used = true;
                continue;
            }
        }
        pos += 1;
    }
    sb.push_str(&s[at..]);

    let mask_o = glsl_mask_comments(sb.as_bytes());
    let mut err: Option<String> = None;
    let mut k = 0usize;
    while k < mask_o.len() {
        let prev_ok = k == 0 || !is_ident_cont(mask_o[k - 1]);
        if prev_ok {
            let base = if (mask_o[k] == b'i' || mask_o[k] == b'u') && k + 1 < mask_o.len() {
                k + 1
            } else {
                k
            };
            if mask_o[base..].starts_with(b"sampler") {
                let after_s = base + 7;
                let mut w_end = after_s;
                while w_end < mask_o.len() && is_ident_cont(mask_o[w_end]) {
                    w_end += 1;
                }
                if w_end > after_s {
                    let mut q = w_end;
                    while q < mask_o.len() && is_glsl_ws(mask_o[q]) {
                        q += 1;
                    }
                    if q < mask_o.len() && mask_o[q] == b'(' {
                        let raw_name = &sb[k..=q];
                        let trimmed = raw_name.trim_end_matches(|c| c == '(' || c == ' ');
                        err = Some(format!(
                            "a bindless construction of {}: set {} holds 2D samplers only",
                            trimmed, VK_BINDLESS_SET
                        ));
                        break;
                    }
                }
            }
        }
        k += 1;
    }

    Ok((sb, used, err))
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn replace_word(src: &str, needle: &str, repl: &str) -> String {
    let b = src.as_bytes();
    let nb = needle.as_bytes();
    if nb.is_empty() || b.len() < nb.len() {
        return src.to_string();
    }
    let mut out = String::with_capacity(src.len());
    let mut last = 0usize;
    let mut i = 0usize;
    while i + nb.len() <= b.len() {
        let prev_ok = i == 0 || !is_ident_cont(b[i - 1]);
        let next_pos = i + nb.len();
        let next_ok = next_pos == b.len() || !is_ident_cont(b[next_pos]);
        if prev_ok && next_ok && &b[i..next_pos] == nb {
            out.push_str(&src[last..i]);
            out.push_str(repl);
            last = next_pos;
            i = next_pos;
        } else {
            i += 1;
        }
    }
    out.push_str(&src[last..]);
    out
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn builtins_rewrite(src: &str) -> (String, bool) {
    let s = replace_word(src, "gl_DrawID", "gl_DrawIDARB");
    let s = replace_word(&s, "gl_BaseInstance", "gl_BaseInstanceARB");
    let s = replace_word(&s, "gl_BaseVertex", "gl_BaseVertexARB");
    let s = replace_word(&s, "gl_InstanceID", "(gl_InstanceIndex - gl_BaseInstanceARB)");
    let s = replace_word(&s, "gl_VertexID", "gl_VertexIndex");
    let draw_params = s.contains("gl_DrawIDARB")
        || s.contains("gl_BaseInstanceARB")
        || s.contains("gl_BaseVertexARB");
    (s, draw_params)
}

/// The uniform blocks `src` declares through a macro: a line `#define NAME layout(.. binding = B ..) uniform Block {`,
/// with `B` a literal or a `#define` of one. A stage hosted through the content translator declares a block this
/// way so that translator leaves it alone; the statement scan sees only `NAME;`, so without this the block is in the
/// compiled module and in no opaque list, and nothing binds it.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn macro_uniform_blocks(src: &str) -> Vec<(String, u32)> {
    let mut out: Vec<(String, u32)> = Vec::new();
    for line in src.lines() {
        let Some(rest) = line.trim_start().strip_prefix("#define") else { continue };
        let rest = rest.trim_start();
        let name_len = rest.bytes().take_while(|&b| is_ident_cont(b)).count();
        let Some(body) = rest[name_len..].trim_start().strip_prefix("layout") else { continue };
        let Some(body) = body.trim_start().strip_prefix('(') else { continue };
        let Some(close) = body.find(')') else { continue };
        let Some(decl) = body[close + 1..].trim_start().strip_prefix("uniform") else { continue };
        let decl = decl.trim_start();
        let block_len = decl.bytes().take_while(|&b| is_ident_cont(b)).count();
        if block_len == 0 || !decl[block_len..].trim_start().starts_with('{') {
            continue;
        }
        let Some(word) = extract_layout_qual_word(&body[..close], "binding") else { continue };
        let Some(b) = glsl_resolve_int(word, src).and_then(|v| u32::try_from(v).ok()) else { continue };
        let block = decl[..block_len].to_string();
        if !out.iter().any(|(n, _)| *n == block) {
            out.push((block, b));
        }
    }
    out
}

/// Resolve a decimal literal, `#define NAME N`, or `const u?int NAME = N` inside `src`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn glsl_resolve_int(expr: &str, src: &str) -> Option<i32> {
    let e = expr.trim().trim_end_matches(|c| c == 'u' || c == 'U');
    if let Ok(v) = e.parse::<i32>() {
        return Some(v);
    }
    let eb = e.as_bytes();
    if eb.is_empty() || !eb.iter().all(|&b| is_ident_cont(b)) {
        return None;
    }
    let sb = src.as_bytes();
    let n = sb.len();
    let mut i = 0usize;
    while i < n {
        // Pattern 1: `#define\s+<e>\s+(\d+)u?\b`
        if sb[i] == b'#' && sb[i..].starts_with(b"#define") {
            let mut p = i + 7;
            let ws1 = p;
            while p < n && is_glsl_ws(sb[p]) {
                p += 1;
            }
            if p > ws1 && sb[p..].starts_with(eb) {
                p += eb.len();
                let ws2 = p;
                while p < n && is_glsl_ws(sb[p]) {
                    p += 1;
                }
                if p > ws2 {
                    let d_start = p;
                    while p < n && is_ascii_digit(sb[p]) {
                        p += 1;
                    }
                    if p > d_start {
                        let d_end = p;
                        if p < n && sb[p] == b'u' {
                            p += 1;
                        }
                        if p == n || !is_ident_cont(sb[p]) {
                            return src[d_start..d_end].parse::<i32>().ok();
                        }
                    }
                }
            }
        }
        // Pattern 2: `const\s+u?int\s+<e>\s*=\s*(\d+)u?\s*[;,]`
        if sb[i] == b'c' && sb[i..].starts_with(b"const") {
            let mut p = i + 5;
            let ws1 = p;
            while p < n && is_glsl_ws(sb[p]) {
                p += 1;
            }
            if p > ws1 {
                if p < n && sb[p] == b'u' {
                    p += 1;
                }
                if sb[p..].starts_with(b"int") {
                    p += 3;
                    let ws2 = p;
                    while p < n && is_glsl_ws(sb[p]) {
                        p += 1;
                    }
                    if p > ws2 && sb[p..].starts_with(eb) {
                        p += eb.len();
                        while p < n && is_glsl_ws(sb[p]) {
                            p += 1;
                        }
                        if p < n && sb[p] == b'=' {
                            p += 1;
                            while p < n && is_glsl_ws(sb[p]) {
                                p += 1;
                            }
                            let d_start = p;
                            while p < n && is_ascii_digit(sb[p]) {
                                p += 1;
                            }
                            if p > d_start {
                                let d_end = p;
                                if p < n && sb[p] == b'u' {
                                    p += 1;
                                }
                                while p < n && is_glsl_ws(sb[p]) {
                                    p += 1;
                                }
                                if p < n && (sb[p] == b';' || sb[p] == b',') {
                                    return src[d_start..d_end].parse::<i32>().ok();
                                }
                            }
                        }
                    }
                }
            }
        }
        i += 1;
    }
    None
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn statements(src: &str) -> Vec<Stmt> {
    let mask_bytes = glsl_mask_comments(src.as_bytes());
    let m = mask_bytes.as_slice();
    let n = m.len();
    let mut list = Vec::new();
    let mut brace: i32 = 0;
    let mut paren: i32 = 0;
    let mut i = 0usize;

    while i < n {
        let mut eol = i;
        while eol < n && m[eol] != b'\n' {
            eol += 1;
        }
        let mut ts = i;
        while ts < eol && is_glsl_ws(m[ts]) {
            ts += 1;
        }
        if ts < eol && m[ts] == b'#' {
            i = if eol < n { eol + 1 } else { n };
            continue;
        }
        if brace == 0 && paren == 0 && range_starts_decl(m, ts, eol) {
            let mut term = i;
            while term < n && m[term] != b';' && m[term] != b'{' {
                term += 1;
            }
            if term < n && term > 0 {
                let masked_str = core::str::from_utf8(&m[i..term]).unwrap_or("").to_string();
                let ch = m[term];
                list.push(Stmt {
                    start: i,
                    end: term + 1,
                    masked: masked_str,
                    term: ch,
                });
                if ch == b'{' {
                    if let Some(close) = glsl_find_close_delim(m, term, b'{', b'}') {
                        let mut semi = close;
                        while semi < n && m[semi] != b';' {
                            semi += 1;
                        }
                        if semi < n && semi > 0 {
                            let mut nl = semi;
                            while nl < n && m[nl] != b'\n' {
                                nl += 1;
                            }
                            i = if nl < n { nl + 1 } else { n };
                            continue;
                        }
                    }
                } else if eol < n && term > eol {
                    let mut nl = term;
                    while nl < n && m[nl] != b'\n' {
                        nl += 1;
                    }
                    i = if nl < n { nl + 1 } else { n };
                    continue;
                }
            }
        }
        for &c in &m[i..eol] {
            match c {
                b'{' => brace += 1,
                b'}' => brace -= 1,
                b'(' => paren += 1,
                b')' => paren -= 1,
                _ => {}
            }
        }
        i = if eol < n { eol + 1 } else { n };
    }
    list
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn split_top(s: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut depth: i32 = 0;
    let mut from = 0usize;
    let b = s.as_bytes();
    for (i, &c) in b.iter().enumerate() {
        if c == b'(' || c == b'[' {
            depth += 1;
        } else if c == b')' || c == b']' {
            depth -= 1;
        } else if c == b',' && depth == 0 {
            parts.push(&s[from..i]);
            from = i + 1;
        }
    }
    parts.push(&s[from..]);
    parts
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn parse_decl(st: &Stmt) -> Option<Decl> {
    let s = st.masked.as_str();
    let b = s.as_bytes();
    let n = b.len();
    let mut p = 0usize;
    while p < n && is_glsl_ws(b[p]) {
        p += 1;
    }

    let mut has_layout = false;
    let mut lq = "";
    if b[p..].starts_with(b"layout") {
        let mut q = p + 6;
        while q < n && is_glsl_ws(b[q]) {
            q += 1;
        }
        if q < n && b[q] == b'(' {
            let mut r = q + 1;
            while r < n && b[r] != b'(' && b[r] != b')' {
                r += 1;
            }
            if r < n && b[r] == b')' {
                has_layout = true;
                lq = s[q + 1..r].trim();
                p = r + 1;
                while p < n && is_glsl_ws(b[p]) {
                    p += 1;
                }
            } else {
                return None;
            }
        }
    }

    let q_start = p;
    while p < n {
        let w_end = glsl_lex_ident(b, p);
        if w_end <= p || w_end >= n || !is_glsl_ws(b[w_end]) {
            break;
        }
        if !is_decl_lead_qual(b, p, w_end) {
            break;
        }
        p = w_end;
        while p < n && is_glsl_ws(b[p]) {
            p += 1;
        }
    }
    let mut quals = s[q_start..p].to_string();

    let st_end = glsl_lex_ident(b, p);
    if st_end <= p {
        return None;
    }
    let storage = &s[p..st_end];
    if !matches!(storage, "uniform" | "in" | "out" | "buffer") {
        return None;
    }
    let mut rest = &s[st_end..];
    loop {
        let rb = rest.as_bytes();
        let mut k = 0usize;
        while k < rb.len() && is_glsl_ws(rb[k]) {
            k += 1;
        }
        let w_end = glsl_lex_ident(rb, k);
        if w_end <= k || w_end >= rb.len() || !is_glsl_ws(rb[w_end]) {
            break;
        }
        if !is_decl_lead_qual(rb, k, w_end) {
            break;
        }
        quals.push_str(&rest[k..w_end]);
        quals.push(' ');
        let mut after = w_end;
        while after < rb.len() && is_glsl_ws(rb[after]) {
            after += 1;
        }
        rest = &rest[after..];
    }
    let rest = rest.trim();

    if st.term == b'{' {
        if rest.is_empty() {
            return None;
        }
        return Some(Decl {
            layout_inner: lq.to_string(),
            has_layout,
            quals,
            storage: storage.to_string(),
            ty: rest.to_string(),
            names: Vec::new(),
        });
    }
    if rest.is_empty() {
        return Some(Decl {
            layout_inner: lq.to_string(),
            has_layout,
            quals,
            storage: storage.to_string(),
            ty: String::new(),
            names: Vec::new(),
        });
    }

    let rb = rest.as_bytes();
    let mut sp = 0usize;
    while sp < rb.len() && is_ident_cont(rb[sp]) {
        sp += 1;
    }
    let ty = &rest[..sp];
    if ty.is_empty() {
        return None;
    }

    let mut names = Vec::new();
    for part in split_top(&rest[sp..]) {
        let pb = part.as_bytes();
        let mut k = 0usize;
        while k < pb.len() && is_glsl_ws(pb[k]) {
            k += 1;
        }
        let n_start = k;
        while k < pb.len() && is_ident_cont(pb[k]) {
            k += 1;
        }
        if k <= n_start {
            return None;
        }
        let name = part[n_start..k].to_string();
        while k < pb.len() && is_glsl_ws(pb[k]) {
            k += 1;
        }
        let mut arr = String::new();
        if k < pb.len() && pb[k] == b'[' {
            let a_start = k;
            k += 1;
            while k < pb.len() && pb[k] != b']' {
                k += 1;
            }
            if k >= pb.len() {
                return None;
            }
            for ch in part[a_start..=k].chars() {
                if ch != ' ' {
                    arr.push(ch);
                }
            }
            k += 1;
            while k < pb.len() && is_glsl_ws(pb[k]) {
                k += 1;
            }
        }
        let mut init: Option<String> = None;
        if k < pb.len() {
            if pb[k] == b'=' {
                k += 1;
                while k < pb.len() && is_glsl_ws(pb[k]) {
                    k += 1;
                }
                if k >= pb.len() {
                    return None;
                }
                init = Some(part[k..].to_string());
            } else {
                return None;
            }
        }
        names.push((name, arr, init));
    }

    if names.is_empty() {
        return None;
    }
    Some(Decl {
        layout_inner: lq.to_string(),
        has_layout,
        quals,
        storage: storage.to_string(),
        ty: ty.to_string(),
        names,
    })
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn extract_layout_qual_word<'a>(layout_inner: &'a str, key: &str) -> Option<&'a str> {
    let b = layout_inner.as_bytes();
    let kb = key.as_bytes();
    let n = b.len();
    let mut i = 0usize;
    while i + kb.len() <= n {
        let prev_ok = i == 0 || !is_ident_cont(b[i - 1]);
        let next_pos = i + kb.len();
        let next_ok = next_pos == n || !is_ident_cont(b[next_pos]);
        if prev_ok && next_ok && &b[i..next_pos] == kb {
            let mut j = next_pos;
            while j < n && is_glsl_ws(b[j]) {
                j += 1;
            }
            if j < n && b[j] == b'=' {
                j += 1;
                while j < n && is_glsl_ws(b[j]) {
                    j += 1;
                }
                let vs = j;
                while j < n && is_ident_cont(b[j]) {
                    j += 1;
                }
                if j > vs {
                    return Some(&layout_inner[vs..j]);
                }
            }
        }
        i += 1;
    }
    None
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn push_type_of<'a>(tail: &'a [PushTailMember<'a>], name: &str) -> Option<&'a str> {
    for &(t, n) in &FIXED_PUSH {
        if n == name {
            return Some(t);
        }
    }
    for m in tail {
        if m.name == name {
            return Some(m.glsl_type);
        }
    }
    None
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn add_opaque(r: &mut GlslProgramOut, o: GlslOpaqueOut) {
    if !r.opaques.contains(&o) {
        r.opaques.push(o);
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn gather(
    stmts: &[Stmt],
    both: &str,
    tail: &[PushTailMember<'_>],
    r: &mut GlslProgramOut,
    idx: &mut BTreeMap<String, usize>,
) -> Result<(), String> {
    for st in stmts {
        if st.term != b';' {
            continue;
        }
        let Some(d) = parse_decl(st) else {
            continue;
        };
        if d.storage != "uniform" || !glsl_is_loose_type(d.ty.as_bytes()) {
            continue;
        }
        for (name, arr, init) in d.names {
            let a = if arr.is_empty() {
                String::new()
            } else {
                let inner = &arr[1..arr.len() - 1];
                let Some(v) = glsl_resolve_int(inner, both) else {
                    return Err(format!(
                        "loose uniform {}{}: the size does not resolve to a literal",
                        name, arr
                    ));
                };
                format!("[{}]", v)
            };
            if let Some(init_text) = init {
                r.initializers.push(format!("{} = {}", name, init_text.trim()));
            }
            if let Some(pt) = push_type_of(tail, &name) {
                if pt != d.ty || !a.is_empty() {
                    if r.error.is_none() {
                        r.error = Some(format!(
                            "{} is {}{}, the push block's is {}",
                            name, d.ty, a, pt
                        ));
                    }
                }
                continue;
            }
            if let Some(&i) = idx.get(&name) {
                if r.loose[i].ty != d.ty || r.loose[i].array != a {
                    if r.error.is_none() {
                        r.error = Some(format!(
                            "loose uniform {} is declared as both {}{} and {}{}",
                            name, r.loose[i].ty, r.loose[i].array, d.ty, a
                        ));
                    }
                }
                continue;
            }
            if !glsl_is_builtin_type(d.ty.as_bytes()) {
                if r.error.is_none() {
                    r.error = Some(format!(
                        "loose uniform {} is of type {}, which a block cannot carry ahead of its declaration",
                        name, d.ty
                    ));
                }
            }
            idx.insert(name.clone(), r.loose.len());
            r.loose.push(GlslLooseOut {
                ty: d.ty.clone(),
                name,
                array: a,
            });
        }
    }
    Ok(())
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn has_viz(r: &GlslProgramOut, tail: &[PushTailMember<'_>]) -> bool {
    r.loose.iter().any(|l| l.name == VIZ_UNIFORM) || tail.iter().any(|m| m.name == VIZ_UNIFORM)
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn viz_decl(r: &GlslProgramOut, tail: &[PushTailMember<'_>]) -> String {
    if has_viz(r, tail) {
        format!(
            "layout(constant_id = {}) const bool {} = false;\n#define {} ({} ? {} : 0)\n",
            GLSL_VIZ_ON_CONST, VIZ_ON, VIZ_UNIFORM, VIZ_ON, VIZ_MEMBER
        )
    } else {
        String::new()
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn shared_decls(bindless: bool, tail: &[PushTailMember<'_>], r: &mut GlslProgramOut) -> String {
    let mut sb = String::from("// VkGlsl: declarations shared by both stages\n");
    if bindless {
        sb.push_str(&format!(
            "layout(set = {}, binding = 0) uniform sampler2D cxTex2D[];\n",
            VK_BINDLESS_SET
        ));
        sb.push_str(&format!(
            "layout(constant_id = {}) const uint cxBindlessCap = 1u;\n",
            GLSL_BINDLESS_CAP_CONST
        ));
        sb.push_str("uint cxTex2DAt(uint i) { return i < cxBindlessCap ? i : 0u; }\n");
    }
    sb.push_str("layout(push_constant) uniform CxBatch {");
    for &(t, n) in &FIXED_PUSH {
        sb.push(' ');
        sb.push_str(t);
        sb.push(' ');
        sb.push_str(n);
        sb.push(';');
    }
    for m in tail {
        sb.push(' ');
        sb.push_str(m.glsl_type);
        sb.push(' ');
        sb.push_str(spelling(m.name));
        sb.push(';');
    }
    sb.push_str(" };\n");
    if !r.loose.is_empty() {
        add_opaque(
            r,
            GlslOpaqueOut {
                name: String::from("CxLoose"),
                ty: String::from("CxLoose"),
                set: 0,
                binding: GLSL_LOOSE_BINDING,
                kind: BIND_UNIFORM_BLOCK,
            },
        );
        sb.push_str(&format!(
            "layout(std140, binding = {}) uniform CxLoose {{\n",
            GLSL_LOOSE_BINDING
        ));
        for l in &r.loose {
            sb.push_str("    ");
            sb.push_str(&l.ty);
            sb.push(' ');
            sb.push_str(spelling(&l.name));
            sb.push_str(&l.array);
            sb.push_str(";\n");
        }
        sb.push_str("};\n");
    }
    sb.push_str(&viz_decl(r, tail));
    sb
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn slots_for(ty: &str, arr: &str, src: &str) -> Result<i32, String> {
    let tb = ty.as_bytes();
    let cols: i32 = if ty.starts_with("mat") && tb.len() >= 4 && is_ascii_digit(tb[3]) {
        (tb[3] - b'0') as i32
    } else if ty.starts_with("dmat") && tb.len() >= 5 && is_ascii_digit(tb[4]) {
        (tb[4] - b'0') as i32
    } else {
        1
    };
    let n: i32 = if arr.is_empty() {
        1
    } else {
        glsl_resolve_int(&arr[1..arr.len() - 1], src).unwrap_or(1)
    };
    if n < 1 || n > GLSL_MAX_LOCATIONS {
        return Err(format!(
            "an array of {} varyings: a stage may use {} locations",
            n, GLSL_MAX_LOCATIONS
        ));
    }
    Ok(cols * n)
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn taken_any(used: &BTreeSet<i32>, at: i32, n: i32) -> bool {
    for k in 0..n {
        if used.contains(&(at + k)) {
            return true;
        }
    }
    false
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn after_version(src: &str, lines: &str) -> String {
    if lines.is_empty() {
        return src.to_string();
    }
    if let Some(v) = src.find("#version") {
        if let Some(rel_e) = src[v..].find('\n') {
            let split = v + rel_e + 1;
            let mut out = String::with_capacity(src.len() + lines.len());
            out.push_str(&src[..split]);
            out.push_str(lines);
            out.push_str(&src[split..]);
            return out;
        }
    }
    let mut out = String::with_capacity(src.len() + lines.len());
    out.push_str(lines);
    out.push_str(src);
    out
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn find_viz_redefines(src: &str) -> Vec<usize> {
    let mut hits = Vec::new();
    let b = src.as_bytes();
    let n = b.len();
    let mut i = 0usize;
    while i < n {
        let line_start = i;
        let mut p = i;
        while p < n && (b[p] == b' ' || b[p] == b'\t') {
            p += 1;
        }
        if b[p..].starts_with(b"#define") {
            p += 7;
            let ws = p;
            while p < n && (b[p] == b' ' || b[p] == b'\t') {
                p += 1;
            }
            if p > ws && b[p..].starts_with(VIZ_UNIFORM.as_bytes()) {
                let after = p + VIZ_UNIFORM.len();
                if after == n || !is_ident_cont(b[after]) {
                    hits.push(line_start);
                }
            }
        }
        while i < n && b[i] != b'\n' {
            i += 1;
        }
        if i < n {
            i += 1;
        }
    }
    hits
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[allow(clippy::too_many_arguments)]
fn emit_stage(
    src: &str,
    stmts: &[Stmt],
    vertex: bool,
    bindless: bool,
    draw_params: bool,
    scalar_blocks: bool,
    units: &BTreeMap<String, u32>,
    tail: &[PushTailMember<'_>],
    out_loc: &mut BTreeMap<String, i32>,
    r: &mut GlslProgramOut,
) -> Result<String, String> {
    let mut edits: Vec<(usize, usize, String)> = Vec::new();
    let mut reserved: BTreeSet<i32> = BTreeSet::new();
    let mut pending: Vec<(Stmt, Decl)> = Vec::new();

    for (name, binding) in macro_uniform_blocks(src) {
        add_opaque(r, GlslOpaqueOut { name: name.clone(), ty: name, set: 0, binding, kind: BIND_UNIFORM_BLOCK });
    }
    for st in stmts {
        let Some(d) = parse_decl(st) else {
            continue;
        };
        if st.term == b'{' {
            if d.storage == "uniform" || d.storage == "buffer" {
                let name = d.ty.clone();
                // a text that spells another layout than the staged bytes' would read every member after the first array wrong
                if scalar_blocks && name == LAYOUT_BLOCK && !d.layout_inner.contains(LAYOUT_MACRO) {
                    return Err(format!("block {name} is not laid out by {LAYOUT_MACRO}, which this device has as scalar"));
                }
                let b_val = extract_layout_qual_word(&d.layout_inner, "binding")
                    .and_then(|w| w.parse::<u32>().ok());
                let Some(b) = b_val else {
                    if r.error.is_none() {
                        r.error = Some(format!("block {} has no literal binding", name));
                    }
                    continue;
                };
                let set = extract_layout_qual_word(&d.layout_inner, "set")
                    .and_then(|w| w.parse::<u32>().ok())
                    .unwrap_or(0);
                let kind = if d.storage == "buffer" {
                    BIND_STORAGE_BLOCK
                } else {
                    BIND_UNIFORM_BLOCK
                };
                add_opaque(
                    r,
                    GlslOpaqueOut {
                        name: name.clone(),
                        ty: name,
                        set,
                        binding: b,
                        kind,
                    },
                );
            }
            continue;
        }
        if d.storage == "uniform" && glsl_is_loose_type(d.ty.as_bytes()) {
            edits.push((st.start, st.end, String::new()));
        } else if d.storage == "uniform" {
            let kind = glsl_opaque_bind_kind(d.ty.as_bytes());
            let bm = extract_layout_qual_word(&d.layout_inner, "binding");
            let set = extract_layout_qual_word(&d.layout_inner, "set")
                .and_then(|w| w.parse::<u32>().ok())
                .unwrap_or(0);
            let mut sb = String::new();
            let mut failed = false;
            for (name, arr, _) in &d.names {
                let (b, inner): (u32, String) = if let Some(b_word) = bm {
                    let Ok(bv) = b_word.parse::<u32>() else {
                        if r.error.is_none() {
                            r.error = Some(format!("{}'s binding {} is not a literal", name, b_word));
                        }
                        failed = true;
                        break;
                    };
                    (bv, d.layout_inner.clone())
                } else {
                    let Some(&bv) = units.get(name) else {
                        if r.error.is_none() {
                            r.error = Some(format!(
                                "{} {} has no binding and the unit table does not name it",
                                d.ty, name
                            ));
                        }
                        failed = true;
                        break;
                    };
                    let inn = if d.has_layout {
                        format!("{}, binding = {}", d.layout_inner, bv)
                    } else {
                        format!("binding = {}", bv)
                    };
                    (bv, inn)
                };
                add_opaque(
                    r,
                    GlslOpaqueOut {
                        name: name.clone(),
                        ty: d.ty.clone(),
                        set,
                        binding: b,
                        kind,
                    },
                );
                sb.push_str(&format!(
                    "layout({}) {}uniform {} {}{}; ",
                    inner, d.quals, d.ty, name, arr
                ));
            }
            edits.push((
                st.start,
                st.end,
                if failed {
                    String::new()
                } else {
                    sb.trim_end().to_string()
                },
            ));
        } else if (d.storage == "in" || d.storage == "out")
            && !d.names.is_empty()
            && (!vertex || d.storage == "out")
        {
            if let Some(lm) = extract_layout_qual_word(&d.layout_inner, "location") {
                let at = glsl_resolve_int(lm, src).unwrap_or(0);
                if at < 0 || at > GLSL_MAX_LOCATIONS {
                    return Err(format!(
                        "{} is at location {}, past the {} a stage may use",
                        d.names[0].0, at, GLSL_MAX_LOCATIONS
                    ));
                }
                let one_slots = slots_for(&d.ty, &d.names[0].1, src)?;
                let span = (one_slots as i64) * (d.names.len() as i64);
                if span > GLSL_MAX_LOCATIONS as i64 {
                    return Err(format!(
                        "{} and its row take {} locations, past the {} a stage may use",
                        d.names[0].0, span, GLSL_MAX_LOCATIONS
                    ));
                }
                for k in 0..(span as i32) {
                    reserved.insert(at + k);
                }
                if vertex {
                    for (name, _, _) in &d.names {
                        out_loc.insert(name.clone(), at);
                    }
                }
            } else {
                pending.push((st.clone(), d));
            }
        }
    }

    let mut next: i32 = 0;
    let mut unlocated_outs: i32 = 0;
    let mut taken_in: BTreeSet<i32> = reserved.clone();
    if !vertex && !out_loc.is_empty() {
        for &vl in out_loc.values() {
            taken_in.insert(vl);
        }
        for (_, d) in &pending {
            if d.storage != "out" {
                for (name, arr, _) in &d.names {
                    if let Some(&l) = out_loc.get(name) {
                        let n = slots_for(&d.ty, arr, src)?;
                        for k in 0..n {
                            taken_in.insert(l + k);
                        }
                    }
                }
            }
        }
    }
    for (_, d) in &pending {
        if !vertex && d.storage == "out" {
            unlocated_outs += 1;
        }
    }
    for (st, d) in &pending {
        let mut sb = String::new();
        for (name, arr, _) in &d.names {
            let loc: i32;
            if !vertex && d.storage == "out" {
                if unlocated_outs > 1 || reserved.contains(&0) {
                    if r.error.is_none() {
                        r.error = Some(format!(
                            "fragment output {} has no location and is not the stage's only output",
                            name
                        ));
                    }
                    return Ok(src.to_string());
                }
                loc = 0;
            } else if !vertex && out_loc.contains_key(name) {
                loc = out_loc[name];
            } else {
                let n = slots_for(&d.ty, arr, src)?;
                let slots_set = if d.storage == "out" {
                    &mut reserved
                } else {
                    &mut taken_in
                };
                while taken_any(slots_set, next, n) {
                    next += 1;
                }
                loc = next;
                for k in 0..n {
                    slots_set.insert(loc + k);
                }
                if vertex {
                    out_loc.insert(name.clone(), loc);
                }
            }
            let lq = if d.has_layout {
                format!("{}, ", d.layout_inner)
            } else {
                String::new()
            };
            sb.push_str(&format!(
                "layout({}location = {}) {}{} {} {}{}; ",
                lq, loc, d.quals, d.storage, d.ty, name, arr
            ));
        }
        edits.push((st.start, st.end, sb.trim_end().to_string()));
    }

    let bs = glsl_body_start(src.as_bytes());
    let shared = shared_decls(bindless, tail, r);
    edits.push((bs, bs, shared));
    if has_viz(r, tail) {
        for idx in find_viz_redefines(src) {
            edits.push((idx, idx, format!("#undef {}\n", VIZ_UNIFORM)));
        }
    }
    edits.sort_by(|a, b| {
        if a.0 != b.0 {
            b.0.cmp(&a.0)
        } else {
            (b.1 - b.0).cmp(&(a.1 - a.0))
        }
    });
    let mut o = src.to_string();
    for (s, e, t) in edits {
        o.replace_range(s..e, &t);
    }

    let mut ext = String::new();
    if bindless {
        ext.push_str("#extension GL_EXT_nonuniform_qualifier : require\n");
    }
    if draw_params {
        ext.push_str("#extension GL_ARB_shader_draw_parameters : require\n");
    }
    if scalar_blocks && src.contains(LAYOUT_MACRO) {
        ext.push_str("#extension GL_EXT_scalar_block_layout : require\n#define ");
        ext.push_str(LAYOUT_MACRO);
        ext.push_str(" scalar\n");
    }
    Ok(after_version(&o, &ext))
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn find_main_decl(masked: &[u8]) -> Option<(usize, usize)> {
    let n = masked.len();
    let mut i = 0usize;
    while i + 4 <= n {
        let prev_ok = i == 0 || !is_ident_cont(masked[i - 1]);
        if prev_ok && &masked[i..i + 4] == b"void" {
            let mut p = i + 4;
            let ws1 = p;
            while p < n && is_glsl_ws(masked[p]) {
                p += 1;
            }
            if p > ws1 && masked[p..].starts_with(b"main") {
                p += 4;
                while p < n && is_glsl_ws(masked[p]) {
                    p += 1;
                }
                if p < n && masked[p] == b'(' {
                    p += 1;
                    while p < n && is_glsl_ws(masked[p]) {
                        p += 1;
                    }
                    if masked[p..].starts_with(b"void")
                        && (p + 4 == n || !is_ident_cont(masked[p + 4]))
                    {
                        p += 4;
                        while p < n && is_glsl_ws(masked[p]) {
                            p += 1;
                        }
                    }
                    if p < n && masked[p] == b')' {
                        return Some((i, p + 1));
                    }
                }
            }
        }
        i += 1;
    }
    None
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn after_main(vs: &str, inner: &str, step: &str, what: &str, r: &mut GlslProgramOut) -> String {
    let mask = glsl_mask_comments(vs.as_bytes());
    let Some((start, end)) = find_main_decl(&mask) else {
        if r.error.is_none() {
            r.error = Some(format!("the vertex stage has no main to follow with {}", what));
        }
        return vs.to_string();
    };
    format!(
        "{}void {}(){}\nvoid main()\n{{\n    {}();\n    {}\n}}\n",
        &vs[..start],
        inner,
        &vs[end..],
        inner,
        step
    )
}

/// Translate a vertex + fragment program from GL 4.6 GLSL to Vulkan 1.3 GLSL.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[allow(clippy::too_many_arguments)]
pub fn glsl_translate_graphics(
    vs: &str,
    fs: &str,
    units: &BTreeMap<String, u32>,
    gl_depth: bool,
    tail: &[PushTailMember<'_>],
    tail_bytes: i32,
    pull: bool,
    scalar_blocks: bool,
) -> GlslProgramOut {
    let mut r = GlslProgramOut::default();
    if let Some(te) = tail_error(tail, tail_bytes) {
        r.error = Some(te);
        return r;
    }
    let (bv_text, bv, bv_err) = match glsl_bindless_rewrite(vs) {
        Ok(x) => x,
        Err(e) => {
            r.error = Some(e);
            return r;
        }
    };
    if let Some(e) = bv_err {
        if r.error.is_none() {
            r.error = Some(e);
        }
    }
    let (tv, dv) = builtins_rewrite(&bv_text);

    let fs_depth = fs.replace(
        GL_FRAG_Z,
        if gl_depth { "gl_FragCoord.z" } else { "(1.0 - gl_FragCoord.z)" },
    );
    let (bf_text, bf, bf_err) = match glsl_bindless_rewrite(&fs_depth) {
        Ok(x) => x,
        Err(e) => {
            r.error = Some(e);
            return r;
        }
    };
    if let Some(e) = bf_err {
        if r.error.is_none() {
            r.error = Some(e);
        }
    }
    let (tf, df) = builtins_rewrite(&bf_text);
    if r.error.is_some() {
        return r;
    }

    let sv = statements(&tv);
    let sf = statements(&tf);
    let both = format!("{}\n{}", tv, tf);
    let mut loose_idx = BTreeMap::new();
    if let Err(e) = gather(&sv, &both, tail, &mut r, &mut loose_idx) {
        r.error = Some(e);
        return r;
    }
    if let Err(e) = gather(&sf, &both, tail, &mut r, &mut loose_idx) {
        r.error = Some(e);
        return r;
    }
    if r.error.is_some() {
        return r;
    }

    let mut out_loc = BTreeMap::new();
    r.vs = match emit_stage(&tv, &sv, true, bv, dv, scalar_blocks, units, tail, &mut out_loc, &mut r) {
        Ok(s) => s,
        Err(e) => {
            r.error = Some(e);
            return r;
        }
    };
    r.fs = match emit_stage(&tf, &sf, false, bf, df, scalar_blocks, units, tail, &mut out_loc, &mut r) {
        Ok(s) => s,
        Err(e) => {
            r.error = Some(e);
            return r;
        }
    };
    if pull && r.error.is_none() {
        let cur = core::mem::take(&mut r.vs);
        r.vs = after_main(&cur, "cxPullMain", "gl_Position.z += uPull;", "the eye pull", &mut r);
    }
    if gl_depth && r.error.is_none() {
        let cur = core::mem::take(&mut r.vs);
        r.vs = after_main(
            &cur,
            "cxGlMain",
            "gl_Position.z = (gl_Position.z + gl_Position.w) * 0.5;",
            "the depth remap",
            &mut r,
        );
    }
    r
}

/// Translate a compute stage from GL 4.6 GLSL to Vulkan 1.3 GLSL.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn glsl_translate_compute(
    cs: &str,
    units: &BTreeMap<String, u32>,
    tail: &[PushTailMember<'_>],
    tail_bytes: i32,
    scalar_blocks: bool,
) -> GlslProgramOut {
    let mut r = GlslProgramOut::default();
    if let Some(te) = tail_error(tail, tail_bytes) {
        r.error = Some(te);
        return r;
    }
    let (b_text, bindless, b_err) = match glsl_bindless_rewrite(cs) {
        Ok(x) => x,
        Err(e) => {
            r.error = Some(e);
            return r;
        }
    };
    if let Some(e) = b_err {
        r.error = Some(e);
        return r;
    }
    let (t, draw_params) = builtins_rewrite(&b_text);
    if r.error.is_some() {
        return r;
    }
    let stmts = statements(&t);
    let mut loose_idx = BTreeMap::new();
    if let Err(e) = gather(&stmts, &t, tail, &mut r, &mut loose_idx) {
        r.error = Some(e);
        return r;
    }
    if r.error.is_some() {
        return r;
    }
    if has_viz(&r, tail) {
        r.error = Some(format!(
            "{} in a compute stage: the diagnostic-view selector is a specialization constant the graphics pipelines carry, and a compute pipeline would keep whichever value it was built with",
            VIZ_UNIFORM
        ));
        return r;
    }
    let mut out_loc = BTreeMap::new();
    r.cs = match emit_stage(&t, &stmts, false, bindless, draw_params, scalar_blocks, units, tail, &mut out_loc, &mut r) {
        Ok(s) => s,
        Err(e) => {
            r.error = Some(e);
            return r;
        }
    };
    r
}

/// Translate task + mesh + fragment stages from GL 4.6 GLSL to Vulkan 1.3 GLSL.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn glsl_translate_mesh(
    ts: &str,
    ms: &str,
    fs: &str,
    units: &BTreeMap<String, u32>,
    scalar_blocks: bool,
) -> GlslProgramOut {
    let mut r = GlslProgramOut::default();
    let (bt_text, bt, bt_err) = match glsl_bindless_rewrite(ts) {
        Ok(x) => x,
        Err(e) => {
            r.error = Some(e);
            return r;
        }
    };
    if let Some(e) = bt_err {
        if r.error.is_none() {
            r.error = Some(e);
        }
    }
    let (tt, dt) = builtins_rewrite(&bt_text);

    let (bm_text, bm, bm_err) = match glsl_bindless_rewrite(ms) {
        Ok(x) => x,
        Err(e) => {
            r.error = Some(e);
            return r;
        }
    };
    if let Some(e) = bm_err {
        if r.error.is_none() {
            r.error = Some(e);
        }
    }
    let (tm, dm) = builtins_rewrite(&bm_text);

    let fs_depth = fs.replace(GL_FRAG_Z, "(1.0 - gl_FragCoord.z)");
    let (bf_text, bf, bf_err) = match glsl_bindless_rewrite(&fs_depth) {
        Ok(x) => x,
        Err(e) => {
            r.error = Some(e);
            return r;
        }
    };
    if let Some(e) = bf_err {
        if r.error.is_none() {
            r.error = Some(e);
        }
    }
    let (tf, df) = builtins_rewrite(&bf_text);
    if r.error.is_some() {
        return r;
    }

    let st = statements(&tt);
    let sm = statements(&tm);
    let sf = statements(&tf);
    let all = format!("{}\n{}\n{}", tt, tm, tf);
    let mut loose_idx = BTreeMap::new();
    let empty_tail: [PushTailMember<'_>; 0] = [];
    if let Err(e) = gather(&st, &all, &empty_tail, &mut r, &mut loose_idx) {
        r.error = Some(e);
        return r;
    }
    if let Err(e) = gather(&sm, &all, &empty_tail, &mut r, &mut loose_idx) {
        r.error = Some(e);
        return r;
    }
    if let Err(e) = gather(&sf, &all, &empty_tail, &mut r, &mut loose_idx) {
        r.error = Some(e);
        return r;
    }
    if r.error.is_some() {
        return r;
    }

    let mut ts_loc = BTreeMap::new();
    let mut out_loc = BTreeMap::new();
    r.ts = match emit_stage(&tt, &st, true, bt, dt, scalar_blocks, units, &empty_tail, &mut ts_loc, &mut r) {
        Ok(s) => s,
        Err(e) => {
            r.error = Some(e);
            return r;
        }
    };
    r.ms = match emit_stage(&tm, &sm, true, bm, dm, scalar_blocks, units, &empty_tail, &mut out_loc, &mut r) {
        Ok(s) => s,
        Err(e) => {
            r.error = Some(e);
            return r;
        }
    };
    r.fs = match emit_stage(&tf, &sf, false, bf, df, scalar_blocks, units, &empty_tail, &mut out_loc, &mut r) {
        Ok(s) => s,
        Err(e) => {
            r.error = Some(e);
            return r;
        }
    };
    r
}
