extern crate alloc;

use alloc::collections::BTreeSet;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

use super::content_stage::{
    ac_blank_comments, ac_find_subslice, ac_has_main_fn, ac_is_ascii_ws, ac_is_ident_cont,
    ac_starts_with_at, ac_starts_with_range, ac_to_working_colour, collect_call_names,
    range_defines_macro, replace_frag_out,
};
use super::types::*;

// ===========================================================================
// 2. Verus-Verified VanillaShader Scanners
// ===========================================================================

/// Parse `#include "name"` on a single line (allowing optional spaces/tabs around `#` and `include`).
/// Rejects empty `""` names and proves all returned offsets stay within `line.len()`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.found != 0 ==> (
            r.name_len > 0
            && (r.name_start as usize) + (r.name_len as usize) <= line.len()
        ),
        r.found == 0 ==> (r.name_start == 0 && r.name_len == 0),
))]
pub fn ac_parse_include_line(line: &[u8]) -> IncludeSpan {
    let n = line.len();
    if n > u32::MAX as usize {
        return IncludeSpan {
            found: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
            name_start: 0,
            name_len: 0,
        };
    }
    let mut i: usize = 0;
    while i < n && (line[i] == b' ' || line[i] == b'\t') {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([i <= n, n == line.len()]);
            verus_builtin::decreases(n - i);
        });
        i += 1;
    }
    if i >= n || line[i] != b'#' {
        return IncludeSpan {
            found: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
            name_start: 0,
            name_len: 0,
        };
    }
    i += 1;
    while i < n && (line[i] == b' ' || line[i] == b'\t') {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([i <= n, n == line.len()]);
            verus_builtin::decreases(n - i);
        });
        i += 1;
    }
    if !ac_starts_with_at(line, i, b"include") {
        return IncludeSpan {
            found: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
            name_start: 0,
            name_len: 0,
        };
    }
    i += 7;
    if i < n && ac_is_ident_cont(line[i]) {
        return IncludeSpan {
            found: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
            name_start: 0,
            name_len: 0,
        };
    }
    while i < n && (line[i] == b' ' || line[i] == b'\t') {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([i <= n, n == line.len()]);
            verus_builtin::decreases(n - i);
        });
        i += 1;
    }
    if i >= n || line[i] != b'"' {
        return IncludeSpan {
            found: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
            name_start: 0,
            name_len: 0,
        };
    }
    let start = i + 1;
    let mut end = start;
    while end < n && line[end] != b'"' && line[end] != b'\n' && line[end] != b'\r' {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([start <= end <= n, n == line.len()]);
            verus_builtin::decreases(n - end);
        });
        end += 1;
    }
    if end >= n || line[end] != b'"' || end == start {
        return IncludeSpan {
            found: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
            name_start: 0,
            name_len: 0,
        };
    }
    IncludeSpan {
        found: 1,
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
        name_start: start as u32,
        name_len: (end - start) as u32,
    }
}

/// True iff `src` contains any `$VANILLA*` splice region marker (`VanillaShader.HasSplice`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures src.len() < 12 ==> !ok,
))]
pub fn ac_has_splice(src: &[u8]) -> bool {
    ac_find_subslice(src, 0, b"// $VANILLA ").is_some()
        || ac_find_subslice(src, 0, b"// $VANILLA-OVERRIDE ").is_some()
        || ac_find_subslice(src, 0, b"// $VANILLA-MAIN ").is_some()
        || ac_find_subslice(src, 0, b"// $VANILLA-CONTENT ").is_some()
        || ac_find_subslice(src, 0, b"// $VANILLA-CONTENT-VS ").is_some()
        || ac_find_subslice(src, 0, b"// $VANILLA-SKY ").is_some()
        || ac_find_subslice(src, 0, b"// $VANILLA-SKY-VS ").is_some()
}

/// True iff `ahead` declares `vec4 CxVanOut;` at line start (`VanillaShader.HasMainOut`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures ahead.len() < 14 ==> !ok,
))]
pub fn ac_has_main_out(ahead: &[u8]) -> bool {
    let n = ahead.len();
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([i <= n, n == ahead.len()]);
            verus_builtin::decreases(n - i);
        });
        let line_start = i;
        while i < n && ahead[i] != b'\n' {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([line_start <= i <= n, n == ahead.len()]);
                verus_builtin::decreases(n - i);
            });
            i += 1;
        }
        let line_end = i;
        let mut p = line_start;
        while p < line_end && ac_is_ascii_ws(ahead[p]) {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([line_start <= p <= line_end, line_end <= n, n == ahead.len()]);
                verus_builtin::decreases(line_end - p);
            });
            p += 1;
        }
        if ac_starts_with_range(ahead, p, line_end, b"vec4") {
            let mut q = p + 4;
            let ws0 = q;
            while q < line_end && ac_is_ascii_ws(ahead[q]) {
                #[cfg(verus_keep_ghost)]
                verus_builtin_macros::verus_proof_expr!({
                    verus_builtin::invariant([ws0 <= q <= line_end, line_end <= n, n == ahead.len()]);
                    verus_builtin::decreases(line_end - q);
                });
                q += 1;
            }
            if q > ws0 && ac_starts_with_range(ahead, q, line_end, b"CxVanOut") {
                let mut r = q + 8;
                while r < line_end && ac_is_ascii_ws(ahead[r]) {
                    #[cfg(verus_keep_ghost)]
                    verus_builtin_macros::verus_proof_expr!({
                        verus_builtin::invariant([q + 8 <= r <= line_end, line_end <= n, n == ahead.len()]);
                        verus_builtin::decreases(line_end - r);
                    });
                    r += 1;
                }
                if r < line_end && ahead[r] == b';' {
                    return true;
                }
            }
        }
        if i < n {
            i += 1;
        }
    }
    false
}

/// Scan the next `// $VANILLA*` marker starting at or after `from`.
/// Fixes two C# bugs in `VanillaShader.Splice`:
/// 1. Searches for `// $VANILLA-END` strictly after `eol + 1` (preventing `eol + 1 > end` panic).
/// 2. Trims ASCII whitespace including `\r`/`\t` when splitting `resref` and `partner` tokens.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        from <= src.len(),
        src.len() <= u32::MAX as usize,
    ensures
        r.kind <= SPLICE_KIND_SKIP,
        r.kind != SPLICE_KIND_NONE ==> (
            from <= (r.marker_at as usize)
            && (r.marker_at as usize) <= (r.name_at as usize)
            && (r.name_at as usize) <= (r.eol as usize)
            && (r.eol as usize) <= src.len()
            && (r.resref_start as usize) + (r.resref_len as usize) <= (r.eol as usize)
            && (r.partner_start as usize) + (r.partner_len as usize) <= (r.eol as usize)
        ),
        r.has_end != 0 ==> (
            (r.eol as usize) + 1 <= (r.end_at as usize)
            && (r.end_at as usize) <= src.len()
        ),
))]
pub fn ac_parse_splice_marker(src: &[u8], from: usize) -> SpliceMarkerSpan {
    let n = src.len();
    let mut cur = from;
    while cur < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([from <= cur <= n, n == src.len(), n <= u32::MAX as usize]);
            verus_builtin::decreases(n - cur);
        });
        let found = ac_find_subslice(src, cur, b"// $VANILLA");
        let at = match found {
            Some(p) => p,
            None => break,
        };
        let (kind, prefix_len): (u8, usize) = if ac_starts_with_at(src, at, b"// $VANILLA-SKY-VS ") {
            (SPLICE_KIND_SKY_VS, 19)
        } else if ac_starts_with_at(src, at, b"// $VANILLA-SKY ") {
            (SPLICE_KIND_SKY, 16)
        } else if ac_starts_with_at(src, at, b"// $VANILLA-CONTENT-VS ") {
            (SPLICE_KIND_CONTENT_VS, 23)
        } else if ac_starts_with_at(src, at, b"// $VANILLA-CONTENT ") {
            (SPLICE_KIND_CONTENT, 20)
        } else if ac_starts_with_at(src, at, b"// $VANILLA-MAIN ") {
            (SPLICE_KIND_MAIN, 17)
        } else if ac_starts_with_at(src, at, b"// $VANILLA-OVERRIDE ") {
            (SPLICE_KIND_OVERRIDE, 21)
        } else if ac_starts_with_at(src, at, b"// $VANILLA ") {
            (SPLICE_KIND_BEGIN, 12)
        } else if ac_starts_with_at(src, at, b"// $VANILLA-SKIP ") {
            (SPLICE_KIND_SKIP, 17)
        } else {
            cur = at + 11;
            continue;
        };

        let name_at = at + prefix_len;
        let mut eol = name_at;
        while eol < n && src[eol] != b'\n' {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([name_at <= eol <= n, n == src.len()]);
                verus_builtin::decreases(n - eol);
            });
            eol += 1;
        }

        // Extract first two whitespace-delimited tokens in `src[name_at..eol]`.
        let mut p = name_at;
        while p < eol && ac_is_ascii_ws(src[p]) {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([name_at <= p <= eol, eol <= n, n == src.len()]);
                verus_builtin::decreases(eol - p);
            });
            p += 1;
        }
        let r_start = p;
        while p < eol && !ac_is_ascii_ws(src[p]) {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([r_start <= p <= eol, eol <= n, n == src.len()]);
                verus_builtin::decreases(eol - p);
            });
            p += 1;
        }
        let r_len = p - r_start;

        while p < eol && ac_is_ascii_ws(src[p]) {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([r_start <= p <= eol, eol <= n, n == src.len()]);
                verus_builtin::decreases(eol - p);
            });
            p += 1;
        }
        let p_start = p;
        while p < eol && !ac_is_ascii_ws(src[p]) {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([p_start <= p <= eol, eol <= n, n == src.len()]);
                verus_builtin::decreases(eol - p);
            });
            p += 1;
        }
        let p_len = p - p_start;

        let (has_end, end_at) = if kind == SPLICE_KIND_SKIP || eol >= n {
            (0u8, 0u32)
        } else {
            match ac_find_subslice(src, eol + 1, b"// $VANILLA-END") {
                Some(ep) => (1u8, ep as u32),
                None => (0u8, 0u32),
            }
        };

        return SpliceMarkerSpan {
            kind,
            has_end,
            _pad0: 0,
            _pad1: 0,
            marker_at: at as u32,
            name_at: name_at as u32,
            eol: eol as u32,
            end_at,
            resref_start: r_start as u32,
            resref_len: r_len as u32,
            partner_start: p_start as u32,
            partner_len: p_len as u32,
        };
    }

    SpliceMarkerSpan {
        kind: SPLICE_KIND_NONE,
        has_end: 0,
        _pad0: 0,
        _pad1: 0,
        marker_at: 0,
        name_at: 0,
        eol: 0,
        end_at: 0,
        resref_start: 0,
        resref_len: 0,
        partner_start: 0,
        partner_len: 0,
    }
}

/// Edge-cache invalidation predicate (`VanillaShader.GetCachedEngineText`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(clear =>
    ensures clear <==> (cur_edge != req_edge),
))]
pub const fn ac_edge_cache_should_clear(cur_edge: i64, req_edge: i64) -> bool {
    cur_edge != req_edge
}

/// Rewrite GL window depth reads (`texFBDepth`, `gl_FragCoord.z`) for reversed-Z (`VanillaShader.GlDepth`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn ac_gl_depth(text: &str) -> String {
    let b = text.as_bytes();
    let n = b.len();
    let mut out = String::with_capacity(n + 32);
    let mut cursor = 0usize;
    let mut i = 0usize;
    while i < n {
        let left_ok = i == 0 || !ac_is_ident_cont(b[i - 1]);
        if left_ok {
            // Check `(texture2D|texture|textureLod|texelFetch)\s*\(\s*texFBDepth\s*,`
            let fn_match: Option<(usize, &str)> = if ac_starts_with_at(b, i, b"texture2D")
                && (i + 9 == n || !ac_is_ident_cont(b[i + 9]))
            {
                Some((i + 9, "CxGlDepth(texFBDepth,"))
            } else if ac_starts_with_at(b, i, b"textureLod")
                && (i + 10 == n || !ac_is_ident_cont(b[i + 10]))
            {
                Some((i + 10, "CxGlDepthLod(texFBDepth,"))
            } else if ac_starts_with_at(b, i, b"texelFetch")
                && (i + 10 == n || !ac_is_ident_cont(b[i + 10]))
            {
                Some((i + 10, "CxGlDepthFetch(texFBDepth,"))
            } else if ac_starts_with_at(b, i, b"texture")
                && (i + 7 == n || !ac_is_ident_cont(b[i + 7]))
            {
                Some((i + 7, "CxGlDepth(texFBDepth,"))
            } else {
                None
            };
            if let Some((after_fn, repl)) = fn_match {
                let mut p = after_fn;
                while p < n && ac_is_ascii_ws(b[p]) {
                    p += 1;
                }
                if p < n && b[p] == b'(' {
                    p += 1;
                    while p < n && ac_is_ascii_ws(b[p]) {
                        p += 1;
                    }
                    if ac_starts_with_at(b, p, b"texFBDepth")
                        && (p + 10 == n || !ac_is_ident_cont(b[p + 10]))
                    {
                        p += 10;
                        while p < n && ac_is_ascii_ws(b[p]) {
                            p += 1;
                        }
                        if p < n && b[p] == b',' {
                            out.push_str(&text[cursor..i]);
                            out.push_str(repl);
                            i = p + 1;
                            cursor = i;
                            continue;
                        }
                    }
                }
            }
            // Check `gl_FragCoord\s*\.\s*z\b`
            if ac_starts_with_at(b, i, b"gl_FragCoord")
                && (i + 12 == n || !ac_is_ident_cont(b[i + 12]))
            {
                let mut p = i + 12;
                while p < n && ac_is_ascii_ws(b[p]) {
                    p += 1;
                }
                if p < n && b[p] == b'.' {
                    p += 1;
                    while p < n && ac_is_ascii_ws(b[p]) {
                        p += 1;
                    }
                    if p < n && b[p] == b'z' && (p + 1 == n || !ac_is_ident_cont(b[p + 1])) {
                        out.push_str(&text[cursor..i]);
                        out.push_str(GL_FRAG_Z);
                        i = p + 1;
                        cursor = i;
                        continue;
                    }
                }
            }
        }
        i += 1;
    }
    out.push_str(&text[cursor..]);
    out
}

/// Validate that every function defined in `stub` appears as `<name>(` in comment-blanked `text`
/// (`VanillaShader.Validate`). Returns `Some(missing_fn_name)` or `None` when valid.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn ac_validate_stub(text: &str, stub: &str) -> Option<String> {
    let blank_text = ac_blank_comments(text.as_bytes());
    let blank_str = core::str::from_utf8(&blank_text).unwrap_or(text);
    let calls: BTreeSet<String> = collect_call_names(blank_str).into_iter().collect();

    // StubFn: `(?m)^\s*(?:\w+\s+)+(\w+)\s*\([^)]*\)\s*\{`
    for line in stub.split('\n') {
        let b = line.as_bytes();
        let n = b.len();
        let mut p = 0usize;
        while p < n && ac_is_ascii_ws(b[p]) {
            p += 1;
        }
        let mut words: Vec<&str> = Vec::new();
        while p < n && ac_is_ident_cont(b[p]) {
            let s = p;
            while p < n && ac_is_ident_cont(b[p]) {
                p += 1;
            }
            words.push(&line[s..p]);
            let ws = p;
            while p < n && ac_is_ascii_ws(b[p]) {
                p += 1;
            }
            if p < n && b[p] == b'(' {
                break;
            }
            if p == ws {
                words.clear();
                break;
            }
        }
        if words.len() < 2 || p >= n || b[p] != b'(' {
            continue;
        }
        let fn_name = words[words.len() - 1];
        p += 1;
        while p < n && b[p] != b')' {
            p += 1;
        }
        if p >= n || b[p] != b')' {
            continue;
        }
        p += 1;
        while p < n && ac_is_ascii_ws(b[p]) {
            p += 1;
        }
        if p < n && b[p] == b'{' && !calls.contains(fn_name) {
            return Some(fn_name.to_string());
        }
    }
    None
}

/// Extract `#define <name>` macro names in order (deduplicated).
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn extract_own_defines(src: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen = BTreeSet::new();
    for line in src.split('\n') {
        let b = line.as_bytes();
        let n = b.len();
        let mut p = 0usize;
        while p < n && (b[p] == b' ' || b[p] == b'\t') {
            p += 1;
        }
        if p >= n || b[p] != b'#' {
            continue;
        }
        p += 1;
        while p < n && (b[p] == b' ' || b[p] == b'\t') {
            p += 1;
        }
        if !ac_starts_with_at(b, p, b"define") {
            continue;
        }
        p += 6;
        let ws = p;
        while p < n && (b[p] == b' ' || b[p] == b'\t') {
            p += 1;
        }
        if p == ws {
            continue;
        }
        let ns = p;
        while p < n && ac_is_ident_cont(b[p]) {
            p += 1;
        }
        if p > ns {
            let name = line[ns..p].to_string();
            if seen.insert(name.clone()) {
                out.push(name);
            }
        }
    }
    out
}

/// Transform a resolved `$VANILLA-MAIN` shader body (`VanillaShader.MainText` post-include core).
/// Returns `None` if `text` has no `void main([void])`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn ac_main_text_transform(text: &str, stock: &str, env: &str) -> Option<String> {
    if !ac_has_main_fn(text.as_bytes()) {
        return None;
    }
    // 1. Rename first `void main([void])` -> `void CxVanMain()`.
    let b = text.as_bytes();
    let n = b.len();
    let mut renamed = String::with_capacity(n + 32);
    let mut did_rename = false;
    let mut i = 0usize;
    while i < n {
        if !did_rename && (i == 0 || !ac_is_ident_cont(b[i - 1])) && ac_starts_with_at(b, i, b"void")
        {
            let mut k = i + 4;
            let ws0 = k;
            while k < n && ac_is_ascii_ws(b[k]) {
                k += 1;
            }
            if k > ws0 && ac_starts_with_at(b, k, b"main") {
                let mut p = k + 4;
                if p < n && !ac_is_ident_cont(b[p]) {
                    while p < n && ac_is_ascii_ws(b[p]) {
                        p += 1;
                    }
                    if p < n && b[p] == b'(' {
                        p += 1;
                        while p < n && ac_is_ascii_ws(b[p]) {
                            p += 1;
                        }
                        if ac_starts_with_at(b, p, b"void")
                            && (p + 4 == n || !ac_is_ident_cont(b[p + 4]))
                        {
                            p += 4;
                            while p < n && ac_is_ascii_ws(b[p]) {
                                p += 1;
                            }
                        }
                        if p < n && b[p] == b')' {
                            renamed.push_str(&text[..i]);
                            renamed.push_str("void ");
                            renamed.push_str(MAIN_ENTRY);
                            renamed.push_str("()");
                            renamed.push_str(&text[p + 1..]);
                            did_rename = true;
                            break;
                        }
                    }
                }
            }
        }
        i += 1;
    }
    let mut cur = if did_rename {
        renamed
    } else {
        text.to_string()
    };

    // 2. Redirect fragment output to `CxVanOut` (if `env` declares it) or working colour.
    cur = if ac_has_main_out(env.as_bytes()) {
        replace_frag_out(&cur, MAIN_OUT)
    } else {
        ac_to_working_colour(&cur, None)
    };

    // 3. Strip `uniform ... <macro> [= ...];` lines where `<macro>` is defined in `env`,
    //    and strip `#define (fNDCToView|fPixelToDistanceCoeffModifier|fFOV)` lines if defined in `env`.
    let env_defs: BTreeSet<String> = extract_own_defines(env).into_iter().collect();
    let mut env_fov: BTreeSet<String> = BTreeSet::new();
    for name in ["fNDCToView", "fPixelToDistanceCoeffModifier", "fFOV"] {
        if env_defs.contains(name) {
            env_fov.insert(name.to_string());
        }
    }

    let mut filtered = String::with_capacity(cur.len());
    let cur_bytes = cur.as_bytes();
    let cn = cur_bytes.len();
    let mut pos = 0usize;
    while pos < cn {
        let line_start = pos;
        while pos < cn && cur_bytes[pos] != b'\n' {
            pos += 1;
        }
        let line_end = pos;
        let has_nl = pos < cn;
        if has_nl {
            pos += 1;
        }
        let line = &cur[line_start..line_end];
        let trimmed = line.trim_start_matches([' ', '\t']);

        let mut drop_line = false;
        if !env_defs.is_empty() && trimmed.starts_with("uniform") {
            let after_u = &trimmed[7..];
            if !after_u.is_empty() && !ac_is_ident_cont(after_u.as_bytes()[0]) {
                // Find `;` on this line, look before any `=` for the declared identifier.
                if let Some(semi) = after_u.find(';') {
                    let before_semi = &after_u[..semi];
                    let before_eq = match before_semi.find('=') {
                        Some(eq) => &before_semi[..eq],
                        None => before_semi,
                    };
                    let before_eq_trim = before_eq.trim_end_matches([' ', '\t']);
                    let bb = before_eq_trim.as_bytes();
                    let mut ns = bb.len();
                    while ns > 0 && ac_is_ident_cont(bb[ns - 1]) {
                        ns -= 1;
                    }
                    if ns < bb.len() {
                        let decl_name = &before_eq_trim[ns..];
                        if env_defs.contains(decl_name) {
                            drop_line = true;
                        }
                    }
                }
            }
        }
        if !drop_line && !env_fov.is_empty() && trimmed.starts_with('#') {
            let lb = line.as_bytes();
            for fov in &env_fov {
                if range_defines_macro(lb, 0, lb.len(), fov.as_bytes()) {
                    drop_line = true;
                    break;
                }
            }
        }
        if !drop_line {
            filtered.push_str(line);
            if has_nl {
                filtered.push('\n');
            }
        }
    }

    // 4. Bracket with `#undef` for `stock`'s own defines (excluding `env_fov`).
    let own: Vec<String> = extract_own_defines(stock)
        .into_iter()
        .filter(|n| !env_fov.contains(n))
        .collect();
    let mut sb = String::with_capacity(filtered.len() + 512);
    for name in &own {
        sb.push_str("#undef ");
        sb.push_str(name);
        sb.push('\n');
    }
    sb.push_str(&filtered);
    sb.push('\n');
    for name in &own {
        sb.push_str("#undef ");
        sb.push_str(name);
        sb.push('\n');
    }
    Some(sb)
}
