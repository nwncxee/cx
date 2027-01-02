extern crate alloc;

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::graphics::vk::glsl::glsl_mask_comments;

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

use super::inline_lighting::only_adds_after_lighting;
use super::types::*;
use super::vanilla_shader::ac_parse_include_line;

// ===========================================================================
// 1. Verus-Verified GLSL Byte Lexer & ContentStage Primitives
// ===========================================================================

/// True iff `b` may start a GLSL identifier (`[A-Za-z_]`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures r <==> spec_is_ident_start(b),
))]
pub const fn ac_is_ident_start(b: u8) -> bool {
    (b >= b'A' && b <= b'Z') || (b >= b'a' && b <= b'z') || b == b'_'
}

/// True iff `b` may continue a GLSL identifier (`[A-Za-z0-9_]`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures r <==> spec_is_ident_cont(b),
))]
pub const fn ac_is_ident_cont(b: u8) -> bool {
    ac_is_ident_start(b) || (b >= b'0' && b <= b'9')
}

/// True iff `b` is ASCII whitespace (`' '`, `'\t'`, `'\r'`, `'\n'`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures r <==> spec_is_ascii_ws(b),
))]
pub const fn ac_is_ascii_ws(b: u8) -> bool {
    b == b' ' || b == b'\t' || b == b'\r' || b == b'\n'
}

/// True iff `b` is an ASCII decimal digit (`'0'..='9'`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures r <==> (b >= b'0' && b <= b'9'),
))]
pub const fn ac_is_ascii_digit(b: u8) -> bool {
    b >= b'0' && b <= b'9'
}

/// ASCII lowercase fold (`'A'..='Z'` -> `'a'..='z'`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        (b >= b'A' && b <= b'Z') ==> r == b + 32u8,
        !(b >= b'A' && b <= b'Z') ==> r == b,
))]
pub const fn ac_to_ascii_lower(b: u8) -> u8 {
    if b >= b'A' && b <= b'Z' {
        b + 32
    } else {
        b
    }
}

/// True iff `b` is a GLSL vector swizzle letter (`r,g,b,a,x,y,z,w`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures r <==> (
        b == b'r' || b == b'g' || b == b'b' || b == b'a'
        || b == b'x' || b == b'y' || b == b'z' || b == b'w'
    ),
))]
pub const fn ac_is_swizzle_char(b: u8) -> bool {
    b == b'r'
        || b == b'g'
        || b == b'b'
        || b == b'a'
        || b == b'x'
        || b == b'y'
        || b == b'z'
        || b == b'w'
}

/// True iff `b` is an alpha swizzle channel (`a` or `w`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures r <==> (b == b'a' || b == b'w'),
))]
pub const fn ac_is_alpha_swizzle_char(b: u8) -> bool {
    b == b'a' || b == b'w'
}

/// Blank all GLSL `//` and `/* ... */` comments (including unclosed `/*` to EOF) to ASCII spaces
/// while preserving byte length and every `\n` byte position.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
    ensures
        out@.len() == src@.len(),
        forall|k: int| 0 <= k < src@.len() ==> (src@[k] == b'\n' ==> out@[k] == b'\n'),
))]
pub fn ac_blank_comments(src: &[u8]) -> Vec<u8> {
    glsl_mask_comments(src)
}

/// Find the closing `}` matching the opening `{` at `open` in comment-blanked `blank`, or `None`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    requires
        open < blank.len(),
        blank[open as int] == b'{',
    ensures
        res.is_some() ==> (
            open < res.unwrap()
            && res.unwrap() < blank.len()
            && blank[res.unwrap() as int] == b'}'
        ),
))]
pub fn ac_find_matching_brace(blank: &[u8], open: usize) -> Option<usize> {
    let n = blank.len();
    if open >= n || blank[open] != b'{' {
        return None;
    }
    let mut depth: usize = 0;
    let mut i: usize = open;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                open <= i <= n,
                n == blank.len(),
                blank[open as int] == b'{',
                depth <= i - open,
                i == open ==> depth == 0,
                i > open ==> depth >= 1,
            ]);
            verus_builtin::decreases(n - i);
        });
        let b = blank[i];
        if b == b'{' {
            depth += 1;
        } else if b == b'}' {
            if depth > 0 {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
        }
        i += 1;
    }
    None
}

/// True iff comment-blanked `blank` has equal counts of `{` and `}`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        blank.len() == 0 ==> r,
))]
pub fn ac_braces_balanced(blank: &[u8]) -> bool {
    let n = blank.len();
    let mut opens: usize = 0;
    let mut closes: usize = 0;
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n == blank.len(),
                opens <= i,
                closes <= i,
            ]);
            verus_builtin::decreases(n - i);
        });
        let b = blank[i];
        if b == b'{' {
            opens += 1;
        } else if b == b'}' {
            closes += 1;
        }
        i += 1;
    }
    opens == closes
}

/// Net `{` minus `}` delta of a single line (clamped to `[-i32::MAX, i32::MAX]`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        code.len() == 0 ==> r == 0,
        r >= -i32::MAX && r <= i32::MAX,
))]
pub fn ac_brace_delta(code: &[u8]) -> i32 {
    let n = code.len();
    let mut d: i32 = 0;
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n == code.len(),
                n == 0 ==> d == 0,
                d >= -i32::MAX && d <= i32::MAX,
            ]);
            verus_builtin::decreases(n - i);
        });
        let b = code[i];
        if b == b'{' {
            if d < i32::MAX {
                d += 1;
            }
        } else if b == b'}' {
            if d > -i32::MAX {
                d -= 1;
            }
        }
        i += 1;
    }
    d
}

/// Skip leading whitespace and `#...` preprocessor lines within `blank[s..e]`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        s <= e,
        e <= blank.len(),
    ensures
        s <= r <= e,
))]
pub fn ac_skip_ws_and_pp(blank: &[u8], s: usize, e: usize) -> usize {
    let mut cur = s;
    while cur < e {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                s <= cur <= e,
                e <= blank.len(),
            ]);
            verus_builtin::decreases(e - cur);
        });
        #[cfg(verus_keep_ghost)]
        let start_cur = cur;
        while cur < e && ac_is_ascii_ws(blank[cur]) {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    s <= start_cur <= cur <= e,
                    e <= blank.len(),
                ]);
                verus_builtin::decreases(e - cur);
            });
            cur += 1;
        }
        if cur >= e || blank[cur] != b'#' {
            return cur;
        }
        cur += 1;
        while cur < e && blank[cur] != b'\n' {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    s <= start_cur < cur <= e,
                    e <= blank.len(),
                ]);
                verus_builtin::decreases(e - cur);
            });
            cur += 1;
        }
    }
    cur
}

/// Locate the comma or semicolon ending a declarator starting at `name` (outside `()`/`[]`),
/// saturating paren/bracket depth at 0 so malformed inputs never underflow.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        name <= blank.len(),
    ensures
        name <= r <= blank.len(),
))]
pub fn ac_declarator_end(blank: &[u8], name: usize) -> usize {
    let n = blank.len();
    let mut depth: usize = 0;
    let mut i = name;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                name <= i <= n,
                n == blank.len(),
                depth <= i - name,
            ]);
            verus_builtin::decreases(n - i);
        });
        let c = blank[i];
        if c == b'(' || c == b'[' {
            depth += 1;
        } else if c == b')' || c == b']' {
            if depth > 0 {
                depth -= 1;
            }
        } else if depth == 0 && (c == b',' || c == b';') {
            return i;
        }
        i += 1;
    }
    n
}

/// Parse leading `<version>.<revision>` from a client build string (e.g. `"8193.37-17"`),
/// returning `(0, 0)` on malformed or overflowing decimal digits.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.version >= 0,
        r.revision >= 0,
        name.len() == 0 ==> (r.version == 0 && r.revision == 0),
))]
pub fn ac_parse_build_version(name: &[u8]) -> BuildVersion {
    let n = name.len();
    let mut i: usize = 0;
    let mut ver: i32 = 0;
    let mut ver_digits: usize = 0;
    while i < n && ac_is_ascii_digit(name[i]) {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n == name.len(),
                ver >= 0,
                ver_digits <= i,
            ]);
            verus_builtin::decreases(n - i);
        });
        let d = (name[i] - b'0') as i32;
        if ver > (i32::MAX - d) / 10 {
            return BuildVersion {
                version: 0,
                revision: 0,
            };
        }
        ver = ver * 10 + d;
        ver_digits += 1;
        i += 1;
    }
    if ver_digits == 0 || i >= n || name[i] != b'.' {
        return BuildVersion {
            version: 0,
            revision: 0,
        };
    }
    i += 1;
    let mut rev: i32 = 0;
    let mut rev_digits: usize = 0;
    while i < n && ac_is_ascii_digit(name[i]) {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n == name.len(),
                ver >= 0,
                rev >= 0,
                rev_digits <= i,
            ]);
            verus_builtin::decreases(n - i);
        });
        let d = (name[i] - b'0') as i32;
        if rev > (i32::MAX - d) / 10 {
            return BuildVersion {
                version: 0,
                revision: 0,
            };
        }
        rev = rev * 10 + d;
        rev_digits += 1;
        i += 1;
    }
    if rev_digits == 0 {
        return BuildVersion {
            version: 0,
            revision: 0,
        };
    }
    BuildVersion {
        version: ver,
        revision: rev,
    }
}

/// Include recursion/cycle/count guard.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        is_cycle ==> !ok,
        depth >= max_depth ==> !ok,
        count >= max_includes ==> !ok,
        ok <==> (!is_cycle && depth + 1 < max_depth && count < max_includes),
))]
pub const fn ac_include_allowed(
    depth: usize,
    count: usize,
    is_cycle: bool,
    max_depth: usize,
    max_includes: usize,
) -> bool {
    !is_cycle && depth < max_depth && depth + 1 < max_depth && count < max_includes
}

/// True iff `src[pos..end]` begins with `pat`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    requires
        pos <= end,
        end <= src.len(),
    ensures
        ok ==> pos + pat.len() <= end,
        ok ==> forall|k: int| 0 <= k < pat.len() ==> src[pos as int + k] == pat[k],
))]
pub fn ac_starts_with_range(src: &[u8], pos: usize, end: usize, pat: &[u8]) -> bool {
    let pn = pat.len();
    if pn > end - pos {
        return false;
    }
    let mut k: usize = 0;
    while k < pn {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                k <= pn,
                pos + pn <= end,
                end <= src.len(),
                pn == pat.len(),
                forall|j: int| 0 <= j < k as int ==> src[pos as int + j] == pat[j],
            ]);
            verus_builtin::decreases(pn - k);
        });
        if src[pos + k] != pat[k] {
            return false;
        }
        k += 1;
    }
    true
}

/// True iff `src[pos..]` begins with `pat`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    requires
        pos <= src.len(),
    ensures
        ok ==> pos + pat.len() <= src.len(),
        ok ==> forall|k: int| 0 <= k < pat.len() ==> src[pos as int + k] == pat[k],
))]
pub fn ac_starts_with_at(src: &[u8], pos: usize, pat: &[u8]) -> bool {
    ac_starts_with_range(src, pos, src.len(), pat)
}

/// Find first occurrence of `needle` in `haystack[from..]`, or `None`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    requires
        from <= haystack.len(),
    ensures
        needle.len() == 0 ==> res == Some(from),
        res.is_some() ==> (
            from <= res.unwrap()
            && res.unwrap() + needle.len() <= haystack.len()
        ),
))]
pub fn ac_find_subslice(haystack: &[u8], from: usize, needle: &[u8]) -> Option<usize> {
    let hn = haystack.len();
    let nn = needle.len();
    if nn == 0 {
        return Some(from);
    }
    if nn > hn - from {
        return None;
    }
    let last = hn - nn;
    let mut i = from;
    while i <= last {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                from <= i,
                nn >= 1,
                i <= last + 1,
                last == hn - nn,
                hn == haystack.len(),
                nn == needle.len(),
            ]);
            verus_builtin::decreases(last + 1 - i);
        });
        if ac_starts_with_at(haystack, i, needle) {
            return Some(i);
        }
        i += 1;
    }
    None
}

/// True iff `name` occurs in `src` as a whole ASCII identifier (`ShaderContract.HasIdent`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        name.len() == 0 ==> !ok,
        name.len() > src.len() ==> !ok,
))]
pub fn ac_has_ident(src: &[u8], name: &[u8]) -> bool {
    let sn = src.len();
    let nn = name.len();
    if nn == 0 || nn > sn {
        return false;
    }
    let last = sn - nn;
    let mut i: usize = 0;
    while i <= last {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                nn >= 1,
                i <= last + 1,
                last == sn - nn,
                sn == src.len(),
                nn == name.len(),
            ]);
            verus_builtin::decreases(last + 1 - i);
        });
        if ac_starts_with_at(src, i, name) {
            let left_ok = i == 0 || !ac_is_ident_cont(src[i - 1]);
            let right_ok = i + nn == sn || !ac_is_ident_cont(src[i + nn]);
            if left_ok && right_ok {
                return true;
            }
        }
        i += 1;
    }
    false
}

/// Helper: check `#define <macro_name> <digits>` on `buf[start..end]`, returning
/// `Some(parsed_value)` (`i32::MAX` on overflow) or `None`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    requires
        start <= end,
        end <= buf.len(),
    ensures
        res.is_some() ==> res.unwrap() >= 0,
))]
fn parse_define_uint_range(buf: &[u8], start: usize, end: usize, macro_name: &[u8]) -> Option<i32> {
    let mut i: usize = start;
    while i < end && (buf[i] == b' ' || buf[i] == b'\t') {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([start <= i <= end, end <= buf.len()]);
            verus_builtin::decreases(end - i);
        });
        i += 1;
    }
    if i >= end || buf[i] != b'#' {
        return None;
    }
    i += 1;
    while i < end && (buf[i] == b' ' || buf[i] == b'\t') {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([start < i <= end, end <= buf.len()]);
            verus_builtin::decreases(end - i);
        });
        i += 1;
    }
    if !ac_starts_with_range(buf, i, end, b"define") {
        return None;
    }
    i += 6;
    let ws0 = i;
    while i < end && (buf[i] == b' ' || buf[i] == b'\t') {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([ws0 <= i <= end, end <= buf.len()]);
            verus_builtin::decreases(end - i);
        });
        i += 1;
    }
    if i == ws0 || !ac_starts_with_range(buf, i, end, macro_name) {
        return None;
    }
    i += macro_name.len();
    let ws1 = i;
    while i < end && (buf[i] == b' ' || buf[i] == b'\t') {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([ws1 <= i <= end, end <= buf.len()]);
            verus_builtin::decreases(end - i);
        });
        i += 1;
    }
    if i == ws1 || i >= end || !ac_is_ascii_digit(buf[i]) {
        return None;
    }
    let mut val: i32 = 0;
    let mut overflow = false;
    while i < end && ac_is_ascii_digit(buf[i]) {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([ws1 < i <= end, end <= buf.len(), val >= 0]);
            verus_builtin::decreases(end - i);
        });
        let d = (buf[i] - b'0') as i32;
        if !overflow {
            if val > (i32::MAX - d) / 10 {
                overflow = true;
                val = i32::MAX;
            } else {
                val = val * 10 + d;
            }
        }
        i += 1;
    }
    if i < end && ac_is_ident_cont(buf[i]) {
        return None;
    }
    Some(val)
}

/// Helper: check `#define <macro_name>\b` on `buf[start..end]`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    requires
        start <= end,
        end <= buf.len(),
    ensures
        macro_name.len() == 0 ==> !ok,
))]
pub(super) fn range_defines_macro(buf: &[u8], start: usize, end: usize, macro_name: &[u8]) -> bool {
    if macro_name.len() == 0 {
        return false;
    }
    let mut i: usize = start;
    while i < end && (buf[i] == b' ' || buf[i] == b'\t') {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([start <= i <= end, end <= buf.len()]);
            verus_builtin::decreases(end - i);
        });
        i += 1;
    }
    if i >= end || buf[i] != b'#' {
        return false;
    }
    i += 1;
    while i < end && (buf[i] == b' ' || buf[i] == b'\t') {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([start < i <= end, end <= buf.len()]);
            verus_builtin::decreases(end - i);
        });
        i += 1;
    }
    if !ac_starts_with_range(buf, i, end, b"define") {
        return false;
    }
    i += 6;
    let ws0 = i;
    while i < end && (buf[i] == b' ' || buf[i] == b'\t') {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([ws0 <= i <= end, end <= buf.len()]);
            verus_builtin::decreases(end - i);
        });
        i += 1;
    }
    if i == ws0 || !ac_starts_with_range(buf, i, end, macro_name) {
        return false;
    }
    let m_end = i + macro_name.len();
    m_end == end || !ac_is_ident_cont(buf[m_end])
}

/// Last `#define KEYHOLING <N>` value in comment-stripped `flat`, or `-1` when absent
/// (`i32::MAX` on overflow).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures r >= -1,
))]
pub fn ac_keyholing_value(flat: &[u8]) -> i32 {
    let n = flat.len();
    let mut last: i32 = -1;
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([i <= n, n == flat.len(), last >= -1]);
            verus_builtin::decreases(n - i);
        });
        let start = i;
        while i < n && flat[i] != b'\n' {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([start <= i <= n, n == flat.len()]);
                verus_builtin::decreases(n - i);
            });
            i += 1;
        }
        if let Some(v) = parse_define_uint_range(flat, start, i, b"KEYHOLING") {
            last = v;
        }
        if i < n {
            i += 1;
        }
    }
    last
}

/// 5-bit mask of PBR map slots explicitly enabled via `#define *_MAP 1`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(bits =>
    ensures bits <= 31u32,
))]
pub fn ac_map_slot_bits(flat: &[u8]) -> u32 {
    let n = flat.len();
    let mut norm_on = false;
    let mut spec_on = false;
    let mut rough_on = false;
    let mut height_on = false;
    let mut illum_on = false;
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([i <= n, n == flat.len()]);
            verus_builtin::decreases(n - i);
        });
        let start = i;
        while i < n && flat[i] != b'\n' {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([start <= i <= n, n == flat.len()]);
                verus_builtin::decreases(n - i);
            });
            i += 1;
        }
        if let Some(v) = parse_define_uint_range(flat, start, i, b"NORMAL_MAP") {
            norm_on = v == 1;
        }
        if let Some(v) = parse_define_uint_range(flat, start, i, b"SPECULAR_MAP") {
            spec_on = v == 1;
        }
        if let Some(v) = parse_define_uint_range(flat, start, i, b"ROUGHNESS_MAP") {
            rough_on = v == 1;
        }
        if let Some(v) = parse_define_uint_range(flat, start, i, b"HEIGHT_MAP") {
            height_on = v == 1;
        }
        if let Some(v) = parse_define_uint_range(flat, start, i, b"SELF_ILLUMINATION_MAP") {
            illum_on = v == 1;
        }
        if i < n {
            i += 1;
        }
    }
    let mut bits: u32 = 0;
    if norm_on {
        bits += MAP_BIT_NORMAL;
    }
    if spec_on {
        bits += MAP_BIT_SPEC;
    }
    if rough_on {
        bits += MAP_BIT_ROUGH;
    }
    if height_on {
        bits += MAP_BIT_HEIGHT;
    }
    if illum_on {
        bits += MAP_BIT_SELFILLUM;
    }
    bits
}

/// Bitmask of `CX_ALLOY` (bit 0), `CX_SELFILLUM` (bit 1), and `CX_AO` (bit 2) `#define`d in `defs`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(mask =>
    ensures mask <= 7u32,
))]
pub fn ac_defined_cx_mask(defs: &[u8]) -> u32 {
    let n = defs.len();
    let mut has_alloy = false;
    let mut has_selfillum = false;
    let mut has_ao = false;
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([i <= n, n == defs.len()]);
            verus_builtin::decreases(n - i);
        });
        let start = i;
        while i < n && defs[i] != b'\n' {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([start <= i <= n, n == defs.len()]);
                verus_builtin::decreases(n - i);
            });
            i += 1;
        }
        if range_defines_macro(defs, start, i, b"CX_ALLOY") {
            has_alloy = true;
        }
        if range_defines_macro(defs, start, i, b"CX_SELFILLUM") {
            has_selfillum = true;
        }
        if range_defines_macro(defs, start, i, b"CX_AO") {
            has_ao = true;
        }
        if i < n {
            i += 1;
        }
    }
    let mut mask: u32 = 0;
    if has_alloy {
        mask += CX_DEF_ALLOY;
    }
    if has_selfillum {
        mask += CX_DEF_SELFILLUM;
    }
    if has_ao {
        mask += CX_DEF_AO;
    }
    mask
}

/// True iff `buf[start..end]` (trimmed of ASCII whitespace) is `FragmentColor.a`, `FragmentColor.w`,
/// `gl_FragColor.a`, `gl_FragColor.w`, or `1` / `1.0*`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    requires
        start <= end,
        end <= buf.len(),
    ensures start == end ==> !ok,
))]
pub fn ac_is_own_alpha_range(buf: &[u8], start: usize, end: usize) -> bool {
    let mut s: usize = start;
    while s < end && ac_is_ascii_ws(buf[s]) {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([start <= s <= end, end <= buf.len()]);
            verus_builtin::decreases(end - s);
        });
        s += 1;
    }
    let mut e: usize = end;
    while e > s && ac_is_ascii_ws(buf[e - 1]) {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([s <= e <= end, end <= buf.len()]);
            verus_builtin::decreases(e - s);
        });
        e -= 1;
    }
    if s >= e {
        return false;
    }
    if buf[s] == b'1' {
        let mut k = s + 1;
        if k == e {
            return true;
        }
        if buf[k] == b'.' {
            k += 1;
            while k < e && buf[k] == b'0' {
                #[cfg(verus_keep_ghost)]
                verus_builtin_macros::verus_proof_expr!({
                    verus_builtin::invariant([s < k <= e, e <= buf.len()]);
                    verus_builtin::decreases(e - k);
                });
                k += 1;
            }
            return k == e;
        }
        return false;
    }
    let after_name = if ac_starts_with_range(buf, s, e, b"FragmentColor") {
        s + 13
    } else if ac_starts_with_range(buf, s, e, b"gl_FragColor") {
        s + 12
    } else {
        return false;
    };
    let mut k = after_name;
    while k < e && ac_is_ascii_ws(buf[k]) {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([after_name <= k <= e, e <= buf.len()]);
            verus_builtin::decreases(e - k);
        });
        k += 1;
    }
    if k >= e || buf[k] != b'.' {
        return false;
    }
    k += 1;
    while k < e && ac_is_ascii_ws(buf[k]) {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([k <= e, e <= buf.len()]);
            verus_builtin::decreases(e - k);
        });
        k += 1;
    }
    k < e && e - k == 1 && ac_is_alpha_swizzle_char(buf[k])
}

/// True iff the `vec4(` constructor whose interior starts at `at` is closed and its last
/// comma-separated argument preserves alpha (`FragmentColor.a`/`.w`, `gl_FragColor.a`/`.w`, or `1`/`1.0*`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        at >= flat.len() ==> !ok,
))]
pub fn ac_keeps_alpha(flat: &[u8], at: usize) -> bool {
    let n = flat.len();
    if at >= n {
        return false;
    }
    let mut depth: usize = 1;
    let mut has_comma = false;
    let mut last_comma: usize = at;
    let mut i: usize = at;
    while i < n && depth > 0 {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                at <= i <= n,
                n == flat.len(),
                has_comma ==> (at <= last_comma < i),
                depth <= 1 + (i - at),
            ]);
            verus_builtin::decreases(n - i);
        });
        let c = flat[i];
        if c == b'(' {
            if depth == usize::MAX {
                return false;
            }
            depth += 1;
        } else if c == b')' {
            depth -= 1;
        } else if c == b',' && depth == 1 {
            has_comma = true;
            last_comma = i;
        }
        i += 1;
    }
    if depth != 0 || !has_comma || i == 0 || last_comma + 1 > i - 1 {
        return false;
    }
    ac_is_own_alpha_range(flat, last_comma + 1, i - 1)
}

/// True iff `flat[at..]` begins with `\s*1(?:\.0*)?\s*\)` (stock `vec4(1.0)` opener).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures at >= flat.len() ==> !ok,
))]
pub fn ac_is_opener_rhs(flat: &[u8], at: usize) -> bool {
    let n = flat.len();
    if at >= n {
        return false;
    }
    let mut i = at;
    while i < n && ac_is_ascii_ws(flat[i]) {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([at <= i <= n, n == flat.len()]);
            verus_builtin::decreases(n - i);
        });
        i += 1;
    }
    if i >= n || flat[i] != b'1' {
        return false;
    }
    i += 1;
    if i < n && flat[i] == b'.' {
        i += 1;
        while i < n && flat[i] == b'0' {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([at <= i <= n, n == flat.len()]);
                verus_builtin::decreases(n - i);
            });
            i += 1;
        }
    }
    while i < n && ac_is_ascii_ws(flat[i]) {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([at <= i <= n, n == flat.len()]);
            verus_builtin::decreases(n - i);
        });
        i += 1;
    }
    i < n && flat[i] == b')'
}

/// Linear, zero-backtracking scan matching `ContentStage.WritesAlpha(flat)`.
/// Detects `(FragmentColor|gl_FragColor) = vec4(...)` (not `vec4(1.0)` and not preserving alpha)
/// or any write to a swizzle carrying `a` or `w` (`FragmentColor.a =`, `gl_FragColor.ar *=`, etc.).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(writes =>
    ensures flat.len() == 0 ==> !writes,
))]
pub fn ac_writes_alpha(flat: &[u8]) -> bool {
    let n = flat.len();
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([i <= n, n == flat.len()]);
            verus_builtin::decreases(n - i);
        });
        let left_ok = i == 0 || !ac_is_ident_cont(flat[i - 1]);
        let after_name = if left_ok && ac_starts_with_at(flat, i, b"FragmentColor") {
            let e = i + 13;
            if e == n || !ac_is_ident_cont(flat[e]) {
                Some(e)
            } else {
                None
            }
        } else if left_ok && ac_starts_with_at(flat, i, b"gl_FragColor") {
            let e = i + 12;
            if e == n || !ac_is_ident_cont(flat[e]) {
                Some(e)
            } else {
                None
            }
        } else {
            None
        };

        if let Some(pos0) = after_name {
            let mut k = pos0;
            while k < n && ac_is_ascii_ws(flat[k]) {
                #[cfg(verus_keep_ghost)]
                verus_builtin_macros::verus_proof_expr!({
                    verus_builtin::invariant([pos0 <= k <= n, n == flat.len()]);
                    verus_builtin::decreases(n - k);
                });
                k += 1;
            }
            if k < n && flat[k] == b'=' {
                // Full `= vec4(` write (must not be `==`).
                if k + 1 < n && flat[k + 1] != b'=' {
                    let mut p = k + 1;
                    while p < n && ac_is_ascii_ws(flat[p]) {
                        #[cfg(verus_keep_ghost)]
                        verus_builtin_macros::verus_proof_expr!({
                            verus_builtin::invariant([k < p <= n, n == flat.len()]);
                            verus_builtin::decreases(n - p);
                        });
                        p += 1;
                    }
                    if ac_starts_with_at(flat, p, b"vec4") {
                        let mut q = p + 4;
                        while q < n && ac_is_ascii_ws(flat[q]) {
                            #[cfg(verus_keep_ghost)]
                            verus_builtin_macros::verus_proof_expr!({
                                verus_builtin::invariant([p + 4 <= q <= n, n == flat.len()]);
                                verus_builtin::decreases(n - q);
                            });
                            q += 1;
                        }
                        if q < n && flat[q] == b'(' {
                            let arg_at = q + 1;
                            if !ac_is_opener_rhs(flat, arg_at) && !ac_keeps_alpha(flat, arg_at) {
                                return true;
                            }
                        }
                    }
                }
            } else if k < n && flat[k] == b'.' {
                // Swizzle write: `. [rgbaxyzw]{1..4} (containing a or w) [+|-|*|/]?= (?!=)`
                let mut p = k + 1;
                while p < n && ac_is_ascii_ws(flat[p]) {
                    #[cfg(verus_keep_ghost)]
                    verus_builtin_macros::verus_proof_expr!({
                        verus_builtin::invariant([k < p <= n, n == flat.len()]);
                        verus_builtin::decreases(n - p);
                    });
                    p += 1;
                }
                let sw_start = p;
                let mut has_aw = false;
                while p < n && p - sw_start < 4 && ac_is_swizzle_char(flat[p]) {
                    #[cfg(verus_keep_ghost)]
                    verus_builtin_macros::verus_proof_expr!({
                        verus_builtin::invariant([sw_start <= p <= n, p - sw_start <= 4, n == flat.len()]);
                        verus_builtin::decreases(4 - (p - sw_start));
                    });
                    if ac_is_alpha_swizzle_char(flat[p]) {
                        has_aw = true;
                    }
                    p += 1;
                }
                // Swizzle must have 1..=4 letters and NOT continue with another ident char.
                let sw_valid = has_aw && p > sw_start && (p == n || !ac_is_ident_cont(flat[p]));
                if sw_valid {
                    while p < n && ac_is_ascii_ws(flat[p]) {
                        #[cfg(verus_keep_ghost)]
                        verus_builtin_macros::verus_proof_expr!({
                            verus_builtin::invariant([sw_start < p <= n, n == flat.len()]);
                            verus_builtin::decreases(n - p);
                        });
                        p += 1;
                    }
                    if p < n {
                        let c = flat[p];
                        if c == b'=' {
                            if p + 1 == n || flat[p + 1] != b'=' {
                                return true;
                            }
                        } else if (c == b'+' || c == b'-' || c == b'*' || c == b'/')
                            && p + 1 < n
                            && flat[p + 1] == b'='
                            && (p + 2 == n || flat[p + 2] != b'=')
                        {
                            return true;
                        }
                    }
                }
            }
            i = pos0;
        } else {
            i += 1;
        }
    }
    false
}

/// True iff `flat` contains `#define ENVIRONMENT_MAP 1` or `#define NO_TEXTURE 1`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures flat.len() == 0 ==> !ok,
))]
pub fn ac_has_own_coverage_define(flat: &[u8]) -> bool {
    let n = flat.len();
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([i <= n, n == flat.len()]);
            verus_builtin::decreases(n - i);
        });
        let start = i;
        while i < n && flat[i] != b'\n' {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([start <= i <= n, n == flat.len()]);
                verus_builtin::decreases(n - i);
            });
            i += 1;
        }
        if let Some(v) = parse_define_uint_range(flat, start, i, b"ENVIRONMENT_MAP") {
            if v == 1 {
                return true;
            }
        }
        if let Some(v) = parse_define_uint_range(flat, start, i, b"NO_TEXTURE") {
            if v == 1 {
                return true;
            }
        }
        if i < n {
            i += 1;
        }
    }
    false
}

/// True iff `flat` contains `#define ENVIRONMENT_MAP 1`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures flat.len() == 0 ==> !ok,
))]
pub fn ac_has_env_stage_define(flat: &[u8]) -> bool {
    let n = flat.len();
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([i <= n, n == flat.len()]);
            verus_builtin::decreases(n - i);
        });
        let start = i;
        while i < n && flat[i] != b'\n' {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([start <= i <= n, n == flat.len()]);
                verus_builtin::decreases(n - i);
            });
            i += 1;
        }
        if let Some(v) = parse_define_uint_range(flat, start, i, b"ENVIRONMENT_MAP") {
            if v == 1 {
                return true;
            }
        }
        if i < n {
            i += 1;
        }
    }
    false
}

/// True iff `src` contains a `void main([void])` header.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures src.len() < 11 ==> !ok,
))]
pub fn ac_has_main_fn(src: &[u8]) -> bool {
    let n = src.len();
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([i <= n, n == src.len()]);
            verus_builtin::decreases(n - i);
        });
        if (i == 0 || !ac_is_ident_cont(src[i - 1])) && ac_starts_with_at(src, i, b"void") {
            let mut k = i + 4;
            let ws0 = k;
            while k < n && ac_is_ascii_ws(src[k]) {
                #[cfg(verus_keep_ghost)]
                verus_builtin_macros::verus_proof_expr!({
                    verus_builtin::invariant([ws0 <= k <= n, n == src.len()]);
                    verus_builtin::decreases(n - k);
                });
                k += 1;
            }
            if k > ws0 && ac_starts_with_at(src, k, b"main") {
                let mut p = k + 4;
                if p < n && !ac_is_ident_cont(src[p]) {
                    while p < n && ac_is_ascii_ws(src[p]) {
                        #[cfg(verus_keep_ghost)]
                        verus_builtin_macros::verus_proof_expr!({
                            verus_builtin::invariant([k + 4 <= p <= n, n == src.len()]);
                            verus_builtin::decreases(n - p);
                        });
                        p += 1;
                    }
                    if p < n && src[p] == b'(' {
                        p += 1;
                        while p < n && ac_is_ascii_ws(src[p]) {
                            #[cfg(verus_keep_ghost)]
                            verus_builtin_macros::verus_proof_expr!({
                                verus_builtin::invariant([k + 4 < p <= n, n == src.len()]);
                                verus_builtin::decreases(n - p);
                            });
                            p += 1;
                        }
                        if ac_starts_with_at(src, p, b"void")
                            && (p + 4 == n || !ac_is_ident_cont(src[p + 4]))
                        {
                            p += 4;
                            while p < n && ac_is_ascii_ws(src[p]) {
                                #[cfg(verus_keep_ghost)]
                                verus_builtin_macros::verus_proof_expr!({
                                    verus_builtin::invariant([k + 4 < p <= n, n == src.len()]);
                                    verus_builtin::decreases(n - p);
                                });
                                p += 1;
                            }
                        }
                        if p < n && src[p] == b')' {
                            return true;
                        }
                    }
                }
            }
        }
        i += 1;
    }
    false
}

/// True iff `flat` invokes `AlphaDiscard(`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures flat.len() < 13 ==> !ok,
))]
pub fn ac_has_alpha_discard_call(flat: &[u8]) -> bool {
    let n = flat.len();
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([i <= n, n == flat.len()]);
            verus_builtin::decreases(n - i);
        });
        if (i == 0 || !ac_is_ident_cont(flat[i - 1])) && ac_starts_with_at(flat, i, b"AlphaDiscard")
        {
            let mut p = i + 12;
            while p < n && ac_is_ascii_ws(flat[p]) {
                #[cfg(verus_keep_ghost)]
                verus_builtin_macros::verus_proof_expr!({
                    verus_builtin::invariant([i + 12 <= p <= n, n == flat.len()]);
                    verus_builtin::decreases(n - p);
                });
                p += 1;
            }
            if p < n && flat[p] == b'(' {
                return true;
            }
        }
        i += 1;
    }
    false
}

/// True iff `buf[start..end]` contains `name` as a whole ASCII identifier.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    requires
        start <= end,
        end <= buf.len(),
    ensures
        name.len() == 0 ==> !ok,
        name.len() > end - start ==> !ok,
))]
fn ac_has_ident_range(buf: &[u8], start: usize, end: usize, name: &[u8]) -> bool {
    let nn = name.len();
    if nn == 0 || nn > end - start {
        return false;
    }
    let last = end - nn;
    let mut i: usize = start;
    while i <= last {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                start <= i,
                nn >= 1,
                i <= last + 1,
                last == end - nn,
                end <= buf.len(),
                nn == name.len(),
            ]);
            verus_builtin::decreases(last + 1 - i);
        });
        if ac_starts_with_range(buf, i, end, name) {
            let left_ok = i == start || !ac_is_ident_cont(buf[i - 1]);
            let right_ok = i + nn == end || !ac_is_ident_cont(buf[i + nn]);
            if left_ok && right_ok {
                return true;
            }
        }
        i += 1;
    }
    false
}

/// True iff `a[a_start..a_end]` equals `b[b_start..b_end]` byte-for-byte.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    requires
        a_start <= a_end,
        a_end <= a.len(),
        b_start <= b_end,
        b_end <= b.len(),
    ensures (a_end - a_start != b_end - b_start) ==> !ok,
))]
fn ranges_eq(a: &[u8], a_start: usize, a_end: usize, b: &[u8], b_start: usize, b_end: usize) -> bool {
    let len = a_end - a_start;
    if len != b_end - b_start {
        return false;
    }
    let mut k: usize = 0;
    while k < len {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                k <= len,
                len == a_end - a_start,
                len == b_end - b_start,
                a_end <= a.len(),
                b_end <= b.len(),
            ]);
            verus_builtin::decreases(len - k);
        });
        if a[a_start + k] != b[b_start + k] {
            return false;
        }
        k += 1;
    }
    true
}

/// True iff `buf[start..end]` equals `lit`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    requires
        start <= end,
        end <= buf.len(),
))]
fn range_eq_lit(buf: &[u8], start: usize, end: usize, lit: &[u8]) -> bool {
    end - start == lit.len() && ac_starts_with_range(buf, start, end, lit)
}

/// True iff the macro name `buf[start..end]` is a host, compiler, or engine prologue macro
/// that may be defined outside the shader's own text and resolved includes.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    requires
        start <= end,
        end <= buf.len(),
))]
fn is_known_host_macro_range(buf: &[u8], start: usize, end: usize) -> bool {
    if ac_starts_with_range(buf, start, end, b"CX_")
        || ac_starts_with_range(buf, start, end, b"GL_")
        || ac_starts_with_range(buf, start, end, b"__")
    {
        return true;
    }
    range_eq_lit(buf, start, end, b"SHADER_TYPE")
        || range_eq_lit(buf, start, end, b"LIGHTING")
        || range_eq_lit(buf, start, end, b"FRAGMENT_LIGHTING")
        || range_eq_lit(buf, start, end, b"GAMMA_CORRECTION")
        || range_eq_lit(buf, start, end, b"SHADER_QUALITY_MODE")
        || range_eq_lit(buf, start, end, b"KEYHOLING_ENABLED")
        || range_eq_lit(buf, start, end, b"SHADER_DEBUG_MODE")
        || range_eq_lit(buf, start, end, b"NO_DISCARD")
        || range_eq_lit(buf, start, end, b"POSTPROCESSING_TYPES_ENABLED")
        || range_eq_lit(buf, start, end, b"BUILD_VERSION")
        || range_eq_lit(buf, start, end, b"BUILD_REVISION")
        || range_eq_lit(buf, start, end, b"MAX_NUM_LIGHTS")
        || range_eq_lit(buf, start, end, b"MAX_NUM_BONES")
        || range_eq_lit(buf, start, end, b"POSITION_WORLD")
        || range_eq_lit(buf, start, end, b"POSITION_VIEW")
        || range_eq_lit(buf, start, end, b"SPECULAR_LIGHT")
        || range_eq_lit(buf, start, end, b"FRAGMENT_NORMAL")
        || range_eq_lit(buf, start, end, b"PI")
        || range_eq_lit(buf, start, end, b"INC_STANDARD")
        || range_eq_lit(buf, start, end, b"INC_CONFIG")
        || range_eq_lit(buf, start, end, b"COLOR_WHITE")
        || range_eq_lit(buf, start, end, b"COLOR_BLACK")
        || range_eq_lit(buf, start, end, b"COLOR_GREY")
        || range_eq_lit(buf, start, end, b"COLOR_RED")
        || range_eq_lit(buf, start, end, b"COLOR_GREEN")
        || range_eq_lit(buf, start, end, b"COLOR_BLUE")
        || range_eq_lit(buf, start, end, b"COLOR_MAGENTA")
        || range_eq_lit(buf, start, end, b"COLOR_YELLOW")
        || range_eq_lit(buf, start, end, b"COLOR_CYAN")
}

/// True iff any line in `buf` contains `#define <name_buf[ns..ne]>`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    requires
        ns <= ne,
        ne <= name_buf.len(),
    ensures ns == ne ==> !ok,
))]
fn buf_defines_macro_range(buf: &[u8], name_buf: &[u8], ns: usize, ne: usize) -> bool {
    if ns == ne {
        return false;
    }
    let n = buf.len();
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([i <= n, n == buf.len(), ns < ne, ne <= name_buf.len()]);
            verus_builtin::decreases(n - i);
        });
        let start = i;
        while i < n && buf[i] != b'\n' {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([start <= i <= n, n == buf.len()]);
                verus_builtin::decreases(n - i);
            });
            i += 1;
        }
        let mut p = start;
        while p < i && (buf[p] == b' ' || buf[p] == b'\t') {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([start <= p <= i, i <= n, n == buf.len()]);
                verus_builtin::decreases(i - p);
            });
            p += 1;
        }
        if p < i && buf[p] == b'#' {
            p += 1;
            while p < i && (buf[p] == b' ' || buf[p] == b'\t') {
                #[cfg(verus_keep_ghost)]
                verus_builtin_macros::verus_proof_expr!({
                    verus_builtin::invariant([start < p <= i, i <= n, n == buf.len()]);
                    verus_builtin::decreases(i - p);
                });
                p += 1;
            }
            if ac_starts_with_range(buf, p, i, b"define") {
                p += 6;
                let ws0 = p;
                while p < i && (buf[p] == b' ' || buf[p] == b'\t') {
                    #[cfg(verus_keep_ghost)]
                    verus_builtin_macros::verus_proof_expr!({
                        verus_builtin::invariant([ws0 <= p <= i, i <= n, n == buf.len()]);
                        verus_builtin::decreases(i - p);
                    });
                    p += 1;
                }
                if p > ws0 && p < i && ac_is_ident_start(buf[p]) {
                    let ms = p;
                    while p < i && ac_is_ident_cont(buf[p]) {
                        #[cfg(verus_keep_ghost)]
                        verus_builtin_macros::verus_proof_expr!({
                            verus_builtin::invariant([ms <= p <= i, i <= n, n == buf.len()]);
                            verus_builtin::decreases(i - p);
                        });
                        p += 1;
                    }
                    if ranges_eq(buf, ms, p, name_buf, ns, ne) {
                        return true;
                    }
                }
            }
        }
        if i < n {
            i += 1;
        }
    }
    false
}

/// Classify a preprocessor conditional directive on line `buf[start..end]`:
/// `0` = not a conditional, `1` = `#ifdef NAME` / `#if defined(NAME)` (returns `(1, ns, ne)`),
/// `2` = other `#if` / `#ifndef`, `3` = `#else`, `4` = `#elif`, `5` = `#endif`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    requires
        start <= end,
        end <= buf.len(),
    ensures
        res.0 <= 5u8,
        res.0 == 1u8 ==> (start <= res.1 && res.1 < res.2 && res.2 <= end),
))]
fn parse_pp_cond_range(buf: &[u8], start: usize, end: usize) -> (u8, usize, usize) {
    let mut p = start;
    while p < end && (buf[p] == b' ' || buf[p] == b'\t') {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([start <= p <= end, end <= buf.len()]);
            verus_builtin::decreases(end - p);
        });
        p += 1;
    }
    if p >= end || buf[p] != b'#' {
        return (0, 0, 0);
    }
    p += 1;
    while p < end && (buf[p] == b' ' || buf[p] == b'\t') {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([start < p <= end, end <= buf.len()]);
            verus_builtin::decreases(end - p);
        });
        p += 1;
    }
    let ws = p;
    while p < end && ac_is_ident_cont(buf[p]) {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([start < ws, ws <= p <= end, end <= buf.len()]);
            verus_builtin::decreases(end - p);
        });
        p += 1;
    }
    if range_eq_lit(buf, ws, p, b"ifdef") {
        let gap = p;
        while p < end && (buf[p] == b' ' || buf[p] == b'\t') {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([gap <= p <= end, end <= buf.len()]);
                verus_builtin::decreases(end - p);
            });
            p += 1;
        }
        if p > gap && p < end && ac_is_ident_start(buf[p]) {
            let ns = p;
            while p < end && ac_is_ident_cont(buf[p]) {
                #[cfg(verus_keep_ghost)]
                verus_builtin_macros::verus_proof_expr!({
                    verus_builtin::invariant([start <= ns, ns <= p <= end, end <= buf.len()]);
                    verus_builtin::decreases(end - p);
                });
                p += 1;
            }
            let ne = p;
            while p < end && ac_is_ascii_ws(buf[p]) {
                #[cfg(verus_keep_ghost)]
                verus_builtin_macros::verus_proof_expr!({
                    verus_builtin::invariant([ne <= p <= end, end <= buf.len()]);
                    verus_builtin::decreases(end - p);
                });
                p += 1;
            }
            if p == end && ns < ne {
                return (1, ns, ne);
            }
        }
        return (2, 0, 0);
    }
    if range_eq_lit(buf, ws, p, b"if") {
        // Also recognize `#if defined(NAME)` / `#if defined NAME` with nothing else on the line.
        let gap = p;
        while p < end && (buf[p] == b' ' || buf[p] == b'\t') {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([gap <= p <= end, end <= buf.len()]);
                verus_builtin::decreases(end - p);
            });
            p += 1;
        }
        if p > gap && ac_starts_with_range(buf, p, end, b"defined") {
            let after_def = p + 7;
            if after_def < end && !ac_is_ident_cont(buf[after_def]) {
                p = after_def;
                while p < end && (buf[p] == b' ' || buf[p] == b'\t') {
                    #[cfg(verus_keep_ghost)]
                    verus_builtin_macros::verus_proof_expr!({
                        verus_builtin::invariant([after_def <= p <= end, end <= buf.len()]);
                        verus_builtin::decreases(end - p);
                    });
                    p += 1;
                }
                let has_paren = p < end && buf[p] == b'(';
                if has_paren {
                    p += 1;
                    while p < end && (buf[p] == b' ' || buf[p] == b'\t') {
                        #[cfg(verus_keep_ghost)]
                        verus_builtin_macros::verus_proof_expr!({
                            verus_builtin::invariant([after_def < p <= end, end <= buf.len()]);
                            verus_builtin::decreases(end - p);
                        });
                        p += 1;
                    }
                }
                if p < end && ac_is_ident_start(buf[p]) {
                    let ns = p;
                    while p < end && ac_is_ident_cont(buf[p]) {
                        #[cfg(verus_keep_ghost)]
                        verus_builtin_macros::verus_proof_expr!({
                            verus_builtin::invariant([start <= ns, ns <= p <= end, end <= buf.len()]);
                            verus_builtin::decreases(end - p);
                        });
                        p += 1;
                    }
                    let ne = p;
                    while p < end && (buf[p] == b' ' || buf[p] == b'\t') {
                        #[cfg(verus_keep_ghost)]
                        verus_builtin_macros::verus_proof_expr!({
                            verus_builtin::invariant([ne <= p <= end, end <= buf.len()]);
                            verus_builtin::decreases(end - p);
                        });
                        p += 1;
                    }
                    let mut paren_ok = !has_paren;
                    if has_paren && p < end && buf[p] == b')' {
                        p += 1;
                        paren_ok = true;
                    }
                    while p < end && ac_is_ascii_ws(buf[p]) {
                        #[cfg(verus_keep_ghost)]
                        verus_builtin_macros::verus_proof_expr!({
                            verus_builtin::invariant([ne <= p <= end, end <= buf.len()]);
                            verus_builtin::decreases(end - p);
                        });
                        p += 1;
                    }
                    if paren_ok && p == end && ns < ne {
                        return (1, ns, ne);
                    }
                }
            }
        }
        return (2, 0, 0);
    }
    if range_eq_lit(buf, ws, p, b"ifndef") {
        return (2, 0, 0);
    }
    if range_eq_lit(buf, ws, p, b"else") {
        return (3, 0, 0);
    }
    if range_eq_lit(buf, ws, p, b"elif") {
        return (4, 0, 0);
    }
    if range_eq_lit(buf, ws, p, b"endif") {
        return (5, 0, 0);
    }
    (0, 0, 0)
}

/// True iff `flat` contains `gl_FragDepth` outside any `#ifdef NAME` / `#if defined(NAME)` block
/// whose `NAME` is neither defined in `text`/`flat` nor a known host/engine macro.
/// Conservatively returns `true` if conditionals are unbalanced or nested deeper than 64.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures flat.len() < 12 ==> !ok,
))]
pub fn ac_has_live_frag_depth(text: &[u8], flat: &[u8]) -> bool {
    if !ac_has_ident(flat, b"gl_FragDepth") {
        return false;
    }
    let mut parent_active: [bool; 64] = [true; 64];
    let mut sp: usize = 0;
    let mut cur_active: bool = true;
    let n = flat.len();
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([i <= n, n == flat.len(), n >= 12, sp <= 64]);
            verus_builtin::decreases(n - i);
        });
        let start = i;
        while i < n && flat[i] != b'\n' {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([start <= i <= n, n == flat.len()]);
                verus_builtin::decreases(n - i);
            });
            i += 1;
        }
        let (kind, ns, ne) = parse_pp_cond_range(flat, start, i);
        if kind == 1 {
            if sp >= 64 {
                return true;
            }
            let dead = !is_known_host_macro_range(flat, ns, ne)
                && !buf_defines_macro_range(text, flat, ns, ne)
                && !buf_defines_macro_range(flat, flat, ns, ne);
            parent_active[sp] = cur_active;
            cur_active = cur_active && !dead;
            sp += 1;
        } else if kind == 2 {
            if sp >= 64 {
                return true;
            }
            parent_active[sp] = cur_active;
            sp += 1;
        } else if kind == 3 || kind == 4 {
            if sp == 0 {
                return true;
            }
            cur_active = parent_active[sp - 1];
        } else if kind == 5 {
            if sp == 0 {
                return true;
            }
            sp -= 1;
            cur_active = parent_active[sp];
        } else if cur_active && ac_has_ident_range(flat, start, i, b"gl_FragDepth") {
            return true;
        }
        if i < n {
            i += 1;
        }
    }
    sp != 0
}

/// Extract all stage facts from comment-stripped `flat` and resolved `text` in one pass.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.map_slot_bits <= 31u32,
        !fragment ==> (r.reads_lights == 0 && r.cuts == 0 && r.no_keyhole == 0 && r.self_illum == 0 && r.ao == 0 && r.writes_depth == 0),
        sky ==> r.writes_depth == 0,
))]
pub fn ac_stage_facts(text: &[u8], flat: &[u8], fragment: bool, sky: bool) -> StageFacts {
    let has_main = if ac_has_main_fn(text) { 1u8 } else { 0u8 };
    let pass_builtins = if !fragment
        && (ac_has_ident(flat, b"gl_Layer") || ac_has_ident(flat, b"gl_ViewportIndex"))
    {
        1u8
    } else {
        0u8
    };
    let reads_plt = if ac_has_ident(flat, b"PLTscheme") {
        1u8
    } else {
        0u8
    };
    let reads_lights = if fragment
        && (ac_has_ident(flat, b"numLights")
            || ac_has_ident(flat, b"lightPosition")
            || ac_has_ident(flat, b"lightColor")
            || ac_has_ident(flat, b"lightDiffuse")
            || ac_has_ident(flat, b"lightAmbient")
            || ac_has_ident(flat, b"lightQuadraticAtten"))
    {
        1u8
    } else {
        0u8
    };
    let cuts = if fragment
        && (ac_has_ident(flat, b"discard")
            || ac_has_alpha_discard_call(flat)
            || ac_writes_alpha(flat)
            || ac_has_own_coverage_define(flat))
    {
        1u8
    } else {
        0u8
    };
    let no_keyhole = if fragment && ac_keyholing_value(flat) == 0 {
        1u8
    } else {
        0u8
    };
    let self_illum = if fragment && ac_has_ident(flat, b"cxSelfIllum") {
        1u8
    } else {
        0u8
    };
    let ao = if fragment && ac_has_ident(flat, b"cxAo") {
        1u8
    } else {
        0u8
    };
    let writes_depth = if fragment && !sky && ac_has_live_frag_depth(text, flat) {
        1u8
    } else {
        0u8
    };
    let env_stage = if ac_has_env_stage_define(flat) {
        1u8
    } else {
        0u8
    };
    let map_slot_bits = ac_map_slot_bits(flat);
    StageFacts {
        has_main,
        pass_builtins,
        reads_plt,
        reads_lights,
        cuts,
        no_keyhole,
        self_illum,
        writes_depth,
        env_stage,
        ao,
        _pad1: 0,
        _pad2: 0,
        map_slot_bits,
    }
}

// ===========================================================================
// 6. Zero-Regex GLSL Stage Splitters & Transformers (`ContentStage`)
// ===========================================================================

/// Result of `ac_split_main`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct SplitMainOut {
    pub text: String,
    pub post: bool,
    pub alpha_post: bool,
    pub unlit_post: bool,
    pub sets_alpha: bool,
    pub cuts: bool,
    pub self_illum: bool,
    pub notes: Vec<String>,
    pub refused: Option<String>,
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[derive(Clone, Debug)]
pub(super) struct FnInfo {
    params: Vec<String>,
    pub(super) body: String,
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[derive(Copy, Clone, Debug)]
struct CondFrame {
    ours: bool,
    parent: bool,
    on: bool,
    taken: bool,
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn is_keyword(s: &str) -> bool {
    STMT_KEYWORDS.contains(&s)
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn is_pure_alpha_call(s: &str) -> bool {
    PURE_ALPHA_CALLS.contains(&s)
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn is_glsl_scalar_or_vec_type(s: &str) -> bool {
    matches!(
        s,
        "float"
            | "int"
            | "uint"
            | "bool"
            | "vec2"
            | "vec3"
            | "vec4"
            | "ivec2"
            | "ivec3"
            | "ivec4"
            | "uvec2"
            | "uvec3"
            | "uvec4"
            | "bvec2"
            | "bvec3"
            | "bvec4"
            | "mat2"
            | "mat3"
            | "mat4"
    )
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
pub(in crate::alloy) fn is_glsl_fn_ret_type(s: &str) -> bool {
    matches!(
        s,
        "void"
            | "float"
            | "double"
            | "int"
            | "uint"
            | "bool"
            | "vec2"
            | "vec3"
            | "vec4"
            | "ivec2"
            | "ivec3"
            | "ivec4"
            | "uvec2"
            | "uvec3"
            | "uvec4"
            | "bvec2"
            | "bvec3"
            | "bvec4"
            | "dvec2"
            | "dvec3"
            | "dvec4"
            | "mat2"
            | "mat3"
            | "mat4"
            | "mat2x2"
            | "mat2x3"
            | "mat2x4"
            | "mat3x2"
            | "mat3x3"
            | "mat3x4"
            | "mat4x2"
            | "mat4x3"
            | "mat4x4"
            | "dmat2"
            | "dmat3"
            | "dmat4"
            | "dmat2x2"
            | "dmat2x3"
            | "dmat2x4"
            | "dmat3x2"
            | "dmat3x3"
            | "dmat3x4"
            | "dmat4x2"
            | "dmat4x3"
            | "dmat4x4"
    )
}

/// Replace every `//...` and `/*...*/` (including unclosed `/*` to EOF) with a single space `" "`
/// (matching `ContentStage.Comments.Replace(text, " ")`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn ac_strip_comments_to_space(text: &str) -> String {
    let b = text.as_bytes();
    let n = b.len();
    let mut out = Vec::with_capacity(n);
    let mut i = 0usize;
    while i < n {
        if i + 1 < n && b[i] == b'/' && b[i + 1] == b'/' {
            out.push(b' ');
            i += 2;
            while i < n && b[i] != b'\n' {
                i += 1;
            }
        } else if i + 1 < n && b[i] == b'/' && b[i + 1] == b'*' {
            out.push(b' ');
            i += 2;
            while i + 1 < n && !(b[i] == b'*' && b[i + 1] == b'/') {
                i += 1;
            }
            if i + 1 < n {
                i += 2;
            } else {
                i = n;
            }
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| text.to_string())
}

/// Strip `#version` and `#extension` preprocessor lines (`ContentStage.Directive.Replace(text, "")`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn ac_strip_directives(text: &str) -> String {
    let b = text.as_bytes();
    let n = b.len();
    let mut out = Vec::with_capacity(n);
    let mut i = 0usize;
    while i < n {
        let start = i;
        while i < n && b[i] != b'\n' {
            i += 1;
        }
        let line = &b[start..i];
        let mut p = 0usize;
        while p < line.len() && (line[p] == b' ' || line[p] == b'\t') {
            p += 1;
        }
        let mut strip = false;
        if p < line.len() && line[p] == b'#' {
            p += 1;
            while p < line.len() && (line[p] == b' ' || line[p] == b'\t') {
                p += 1;
            }
            if ac_starts_with_at(line, p, b"version")
                && (p + 7 == line.len() || !ac_is_ident_cont(line[p + 7]))
            {
                strip = true;
            } else if ac_starts_with_at(line, p, b"extension")
                && (p + 9 == line.len() || !ac_is_ident_cont(line[p + 9]))
            {
                strip = true;
            }
        }
        if !strip {
            out.extend_from_slice(line);
        }
        if i < n {
            out.push(b'\n');
            i += 1;
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| text.to_string())
}

/// Strip comments from a single line, carrying `in_block` across lines.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn ac_strip_line_comments(line: &str, in_block: &mut bool) -> String {
    let b = line.as_bytes();
    let n = b.len();
    let mut out = Vec::with_capacity(n);
    let mut i = 0usize;
    while i < n {
        if *in_block {
            if i + 1 < n && b[i] == b'*' && b[i + 1] == b'/' {
                *in_block = false;
                i += 2;
            } else {
                i += 1;
            }
            continue;
        }
        if i + 1 < n && b[i] == b'/' && b[i + 1] == b'/' {
            break;
        }
        if i + 1 < n && b[i] == b'/' && b[i + 1] == b'*' {
            *in_block = true;
            i += 2;
            continue;
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_default()
}

/// Parse a preprocessor conditional directive line `^\s*#\s*(if|ifdef|ifndef|elif|else|endif)\b(.*)$`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub(in crate::alloy) fn parse_cond_line(line: &str) -> Option<(&str, &str)> {
    let b = line.as_bytes();
    let n = b.len();
    let mut i = 0usize;
    while i < n && ac_is_ascii_ws(b[i]) {
        i += 1;
    }
    if i >= n || b[i] != b'#' {
        return None;
    }
    i += 1;
    while i < n && ac_is_ascii_ws(b[i]) {
        i += 1;
    }
    let w_start = i;
    while i < n && ac_is_ident_cont(b[i]) {
        i += 1;
    }
    let word = &line[w_start..i];
    if matches!(word, "if" | "ifdef" | "ifndef" | "elif" | "else" | "endif") {
        Some((word, &line[i..]))
    } else {
        None
    }
}

/// Strip `//...` and closed `/*...*/` comments from a conditional directive tail without dropping
/// trailing tokens after an inline block comment (fixing `#if defined(CX_ALLOY) /* c */ && FOO`).
/// Returns `None` if a block comment is unclosed on the line.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn strip_cond_comments(rest: &str) -> Option<String> {
    let b = rest.as_bytes();
    let n = b.len();
    let mut out = Vec::with_capacity(n);
    let mut i = 0usize;
    while i < n {
        if i + 1 < n && b[i] == b'/' && b[i + 1] == b'/' {
            break;
        }
        if i + 1 < n && b[i] == b'/' && b[i + 1] == b'*' {
            i += 2;
            let mut closed = false;
            while i + 1 < n {
                if b[i] == b'*' && b[i + 1] == b'/' {
                    i += 2;
                    closed = true;
                    break;
                }
                i += 1;
            }
            if !closed {
                return None;
            }
            out.push(b' ');
            continue;
        }
        out.push(b[i]);
        i += 1;
    }
    let s = core::str::from_utf8(&out).ok()?;
    Some(s.trim().to_string())
}

/// Update multi-line block-comment state across one line and return whether the line began inside `/*`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn advance_block_comment_line(line: &str, in_block: &mut bool) -> bool {
    let started_in_block = *in_block;
    let b = line.as_bytes();
    let n = b.len();
    let mut i = 0usize;
    while i < n {
        if *in_block {
            if i + 1 < n && b[i] == b'*' && b[i + 1] == b'/' {
                *in_block = false;
                i += 2;
            } else {
                i += 1;
            }
        } else if i + 1 < n && b[i] == b'/' && b[i + 1] == b'/' {
            break;
        } else if i + 1 < n && b[i] == b'/' && b[i + 1] == b'*' {
            *in_block = true;
            i += 2;
        } else {
            i += 1;
        }
    }
    started_in_block
}

/// Replace first `#<ws>elif\b` with `#<ws>if`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn replace_elif_with_if(line: &str) -> String {
    let b = line.as_bytes();
    let n = b.len();
    let mut i = 0usize;
    while i < n {
        if b[i] == b'#' {
            let mut p = i + 1;
            while p < n && ac_is_ascii_ws(b[p]) {
                p += 1;
            }
            if ac_starts_with_at(b, p, b"elif") && (p + 4 == n || !ac_is_ident_cont(b[p + 4])) {
                let mut out = String::with_capacity(line.len());
                out.push_str(&line[..p]);
                out.push_str("if");
                out.push_str(&line[p + 4..]);
                return out;
            }
        }
        i += 1;
    }
    line.to_string()
}

/// Evaluate `^\s*(?:\(\s*)?SHADER_TYPE\s*(==|!=)\s*([12])(?:\s*\))?\s*$` with balanced parens.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn eval_stage_type(rest: &str, fragment: bool) -> Option<bool> {
    let cleaned = strip_cond_comments(rest)?;
    let mut s = cleaned.as_str();
    if let Some(after_open) = s.strip_prefix('(') {
        s = after_open.strip_suffix(')')?.trim();
    } else if s.ends_with(')') {
        return None;
    }
    let s = s.strip_prefix("SHADER_TYPE")?.trim_start();
    let (eq, tail) = if let Some(t) = s.strip_prefix("==") {
        (true, t.trim_start())
    } else if let Some(t) = s.strip_prefix("!=") {
        (false, t.trim_start())
    } else {
        return None;
    };
    let want = match tail {
        "1" => 1,
        "2" => 2,
        _ => return None,
    };
    let cur = if fragment { 2 } else { 1 };
    Some(if eq { cur == want } else { cur != want })
}

/// Settle conditionals on `SHADER_TYPE` alone for vertex (`fragment = false`) or fragment (`true`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn ac_stage_branch(text: &str, fragment: bool) -> String {
    if !text.contains("SHADER_TYPE") {
        return text.to_string();
    }
    let mut lines: Vec<String> = text.split('\n').map(|s| s.to_string()).collect();
    let mut stack: Vec<CondFrame> = Vec::new();
    let mut in_block = false;
    for line in &mut lines {
        let active = stack.last().map(|c| c.on).unwrap_or(true);
        let started_in_block = advance_block_comment_line(line, &mut in_block);
        if started_in_block {
            if !active {
                line.clear();
            }
            continue;
        }
        let parsed = parse_cond_line(line).map(|(w, r)| (w.to_string(), r.to_string()));
        let (word, rest) = match parsed {
            Some(p) => p,
            None => {
                if !active {
                    line.clear();
                }
                continue;
            }
        };
        if word == "if" || word == "ifdef" || word == "ifndef" {
            let on = if word == "if" {
                eval_stage_type(&rest, fragment)
            } else {
                None
            };
            if let Some(st) = on {
                stack.push(CondFrame {
                    ours: true,
                    parent: active,
                    on: active && st,
                    taken: st,
                });
                line.clear();
            } else {
                stack.push(CondFrame {
                    ours: false,
                    parent: active,
                    on: active,
                    taken: false,
                });
                if !active {
                    line.clear();
                }
            }
            continue;
        }
        let c = match stack.last().copied() {
            Some(c) => c,
            None => return text.to_string(),
        };
        if word == "endif" {
            stack.pop();
        } else if c.ours && word == "else" {
            if let Some(top) = stack.last_mut() {
                top.on = c.parent && !c.taken;
                top.taken = true;
            }
        } else if c.ours && c.taken {
            if let Some(top) = stack.last_mut() {
                top.on = false;
            }
        } else if c.ours {
            if let Some(st) = eval_stage_type(&rest, fragment) {
                if let Some(top) = stack.last_mut() {
                    top.on = c.parent && st;
                    top.taken = st;
                }
            } else {
                if let Some(top) = stack.last_mut() {
                    *top = CondFrame {
                        ours: false,
                        parent: c.parent,
                        on: c.parent,
                        taken: false,
                    };
                }
                if c.parent {
                    *line = replace_elif_with_if(line);
                    continue;
                }
            }
        }
        if c.ours || !c.parent {
            line.clear();
        }
    }
    if stack.is_empty() {
        lines.join("\n")
    } else {
        text.to_string()
    }
}

/// Evaluate `defined(NAME)` / `!defined(NAME)` / `defined NAME` / `!defined NAME` against `cx_mask`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn eval_alloy_if(rest: &str, cx_mask: u32) -> Option<bool> {
    let cleaned = strip_cond_comments(rest)?;
    let s = cleaned.as_str();
    if s.is_empty() {
        return None;
    }
    let (neg, after_bang) = if let Some(t) = s.strip_prefix('!') {
        (true, t.trim_start())
    } else {
        (false, s)
    };
    let after_def = after_bang.strip_prefix("defined")?;
    let name = if let Some(inner) = after_def.trim_start().strip_prefix('(') {
        inner.strip_suffix(')')?.trim()
    } else {
        // Must have at least one whitespace between `defined` and `NAME`.
        if after_def.is_empty() || !ac_is_ascii_ws(after_def.as_bytes()[0]) {
            return None;
        }
        after_def.trim()
    };
    let known = match name {
        "CX_ALLOY" => (cx_mask & CX_DEF_ALLOY) != 0,
        "CX_SELFILLUM" => (cx_mask & CX_DEF_SELFILLUM) != 0,
        "CX_AO" => (cx_mask & CX_DEF_AO) != 0,
        _ => false,
    };
    if known {
        Some(!neg)
    } else {
        None
    }
}

/// Evaluate `#ifdef NAME` / `#ifndef NAME` against `cx_mask`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn eval_alloy_ifdef(word: &str, rest: &str, cx_mask: u32) -> Option<bool> {
    let cleaned = strip_cond_comments(rest)?;
    let name = cleaned.as_str();
    let known = match name {
        "CX_ALLOY" => (cx_mask & CX_DEF_ALLOY) != 0,
        "CX_SELFILLUM" => (cx_mask & CX_DEF_SELFILLUM) != 0,
        "CX_AO" => (cx_mask & CX_DEF_AO) != 0,
        _ => false,
    };
    if known {
        Some(word == "ifdef")
    } else {
        None
    }
}

/// Settle conditionals on `CX_ALLOY` / `CX_SELFILLUM` / `CX_AO` (`cx_mask`) as defined.
/// Also settles `#elif [!]defined(CX_*)` when a preceding CX branch was skipped (fixing a C# omission).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn ac_alloy_branch(text: &str, cx_mask: u32) -> String {
    let has_any = ((cx_mask & CX_DEF_ALLOY) != 0 && text.contains("CX_ALLOY"))
        || ((cx_mask & CX_DEF_SELFILLUM) != 0 && text.contains("CX_SELFILLUM"))
        || ((cx_mask & CX_DEF_AO) != 0 && text.contains("CX_AO"));
    if !has_any {
        return text.to_string();
    }
    let mut lines: Vec<String> = text.split('\n').map(|s| s.to_string()).collect();
    let mut stack: Vec<CondFrame> = Vec::new();
    let mut in_block = false;
    for line in &mut lines {
        let active = stack.last().map(|c| c.on).unwrap_or(true);
        let started_in_block = advance_block_comment_line(line, &mut in_block);
        if started_in_block {
            if !active {
                line.clear();
            }
            continue;
        }
        let parsed = parse_cond_line(line).map(|(w, r)| (w.to_string(), r.to_string()));
        let (word, rest) = match parsed {
            Some(p) => p,
            None => {
                if !active {
                    line.clear();
                }
                continue;
            }
        };
        if word == "if" || word == "ifdef" || word == "ifndef" {
            let on = if word == "if" {
                eval_alloy_if(&rest, cx_mask)
            } else {
                eval_alloy_ifdef(&word, &rest, cx_mask)
            };
            if let Some(cx) = on {
                stack.push(CondFrame {
                    ours: true,
                    parent: active,
                    on: active && cx,
                    taken: cx,
                });
                line.clear();
            } else {
                stack.push(CondFrame {
                    ours: false,
                    parent: active,
                    on: active,
                    taken: false,
                });
                if !active {
                    line.clear();
                }
            }
            continue;
        }
        let c = match stack.last().copied() {
            Some(c) => c,
            None => return text.to_string(),
        };
        if word == "endif" {
            stack.pop();
        } else if c.ours && word == "else" {
            if let Some(top) = stack.last_mut() {
                top.on = c.parent && !c.taken;
                top.taken = true;
            }
        } else if c.ours && c.taken {
            if let Some(top) = stack.last_mut() {
                top.on = false;
            }
        } else if c.ours {
            if let Some(cx) = eval_alloy_if(&rest, cx_mask) {
                if let Some(top) = stack.last_mut() {
                    top.on = c.parent && cx;
                    top.taken = cx;
                }
            } else {
                if let Some(top) = stack.last_mut() {
                    *top = CondFrame {
                        ours: false,
                        parent: c.parent,
                        on: c.parent,
                        taken: false,
                    };
                }
                if c.parent {
                    *line = replace_elif_with_if(line);
                    continue;
                }
            }
        }
        if c.ours || !c.parent {
            line.clear();
        }
    }
    if stack.is_empty() {
        lines.join("\n")
    } else {
        text.to_string()
    }
}

/// True iff `text` adds nothing to its stock counterpart (`ContentStage.StockShaped`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn ac_stock_shaped(text: &str, fragment: bool) -> bool {
    let code = ac_strip_comments_to_space(text);
    // 1. Check all `#include "..."` lines.
    let mut non_pp = String::with_capacity(code.len());
    for line in code.split('\n') {
        let trimmed = line.trim_start_matches([' ', '\t']);
        if trimmed.starts_with('#') {
            let inc = ac_parse_include_line(line.as_bytes());
            if inc.found != 0 {
                let s = inc.name_start as usize;
                let e = s + inc.name_len as usize;
                let name_lower = line[s..e].to_ascii_lowercase();
                if name_lower != "inc_standard"
                    && name_lower != "inc_scriptable"
                    && !DROPPED_INCLUDES.contains(&name_lower.as_str())
                {
                    return false;
                }
            }
            non_pp.push(' ');
            non_pp.push('\n');
        } else {
            non_pp.push_str(line);
            non_pp.push('\n');
        }
    }
    // 2. Match `^\s*void\s+main\s*\(\s*(?:void)?\s*\)\s*\{(.*)\}\s*$`.
    let trimmed = non_pp.trim();
    let rest = match trimmed.strip_prefix("void") {
        Some(r) if !r.is_empty() && ac_is_ascii_ws(r.as_bytes()[0]) => r.trim_start(),
        _ => return false,
    };
    let rest = match rest.strip_prefix("main") {
        Some(r) if r.is_empty() || !ac_is_ident_cont(r.as_bytes()[0]) => r.trim_start(),
        _ => return false,
    };
    let rest = match rest.strip_prefix('(') {
        Some(r) => r.trim_start(),
        None => return false,
    };
    let rest = if let Some(r) = rest.strip_prefix("void") {
        if r.is_empty() || !ac_is_ident_cont(r.as_bytes()[0]) {
            r.trim_start()
        } else {
            rest
        }
    } else {
        rest
    };
    let rest = match rest.strip_prefix(')') {
        Some(r) => r.trim_start(),
        None => return false,
    };
    let rest = match rest.strip_prefix('{') {
        Some(r) => r,
        None => return false,
    };
    let body = match rest.strip_suffix('}') {
        Some(r) => r,
        None => return false,
    };
    for stmt in body.split(';') {
        let compact: String = stmt.chars().filter(|c| !c.is_whitespace()).collect();
        if compact.is_empty() || compact == "ApplyStandardShader()" {
            continue;
        }
        if !fragment {
            return false;
        }
        if matches!(
            compact.as_str(),
            "SetupStandardShaderInputs()"
                | "FragmentColor=vec4(1.0)"
                | "FragmentColor=vec4(1)"
                | "FragmentColor=COLOR_WHITE"
                | "gl_FragColor=FragmentColor"
        ) {
            continue;
        }
        return false;
    }
    true
}

/// True iff `blank[..open]` ends with `\bstruct\s+\w+\s*$`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn is_struct_body(blank: &[u8], open: usize) -> bool {
    let mut i = open;
    while i > 0 && ac_is_ascii_ws(blank[i - 1]) {
        i -= 1;
    }
    let name_end = i;
    while i > 0 && ac_is_ident_cont(blank[i - 1]) {
        i -= 1;
    }
    if i == name_end {
        return false;
    }
    let ws_end = i;
    while i > 0 && ac_is_ascii_ws(blank[i - 1]) {
        i -= 1;
    }
    if i == ws_end || i < 6 {
        return false;
    }
    let st = i - 6;
    ac_starts_with_at(blank, st, b"struct") && (st == 0 || !ac_is_ident_cont(blank[st - 1]))
}

/// True iff the comma at `comma` sits between two declarators of one declaration, not call args.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn in_declaration_at_comma(blank: &[u8], comma: usize) -> bool {
    let mut start = comma;
    while start > 0 {
        let c = blank[start - 1];
        if c == b';' || c == b'{' || c == b'}' {
            break;
        }
        start -= 1;
    }
    let head = &blank[start..comma];
    // Balanced parens in head.
    let mut opens = 0usize;
    let mut closes = 0usize;
    for &c in head {
        if c == b'(' {
            opens += 1;
        } else if c == b')' {
            closes += 1;
        }
    }
    if opens != closes {
        return false;
    }
    // Skip leading whitespace and preprocessor lines (`#ifdef FOO\nvec4 a = 1, FragmentColor = 2;`).
    let mut p = ac_skip_ws_and_pp(head, 0, head.len());
    while p < head.len() && ac_is_ascii_ws(head[p]) {
        p += 1;
    }
    loop {
        let tok_s = p;
        while p < head.len() && ac_is_ident_cont(head[p]) {
            p += 1;
        }
        if p == tok_s {
            return false;
        }
        let tok = core::str::from_utf8(&head[tok_s..p]).unwrap_or("");
        let ws_s = p;
        while p < head.len() && ac_is_ascii_ws(head[p]) {
            p += 1;
        }
        if p == ws_s {
            return false;
        }
        if matches!(tok, "const" | "highp" | "mediump" | "lowp") {
            continue;
        }
        return is_glsl_scalar_or_vec_type(tok) && p < head.len() && ac_is_ident_cont(head[p]);
    }
}

/// Scope end of a `FragmentColor` declaration at `at`: `(end, is_param)` or `None`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn shadow_scope(blank: &[u8], at: usize) -> Option<(usize, bool)> {
    let mut open: Vec<usize> = Vec::new();
    let mut paren: usize = 0;
    for (i, &c) in blank[..at].iter().enumerate() {
        if c == b'{' {
            open.push(i);
        } else if c == b'}' {
            open.pop();
        } else if open.is_empty() && c == b'(' {
            paren += 1;
        } else if open.is_empty() && c == b')' {
            if paren > 0 {
                paren -= 1;
            }
        }
    }
    if let Some(&top) = open.last() {
        if is_struct_body(blank, top) {
            return None;
        }
        return ac_find_matching_brace(blank, top).map(|end| (end, false));
    }
    if paren == 0 {
        return None;
    }
    let mut close = at;
    let mut depth = paren;
    while close < blank.len() && depth > 0 {
        if blank[close] == b'(' {
            depth += 1;
        } else if blank[close] == b')' {
            depth -= 1;
        }
        close += 1;
    }
    if depth != 0 {
        return None;
    }
    let mut body = close;
    while body < blank.len() && ac_is_ascii_ws(blank[body]) {
        body += 1;
    }
    if body < blank.len() && blank[body] == b'{' {
        ac_find_matching_brace(blank, body).map(|end| (end, true))
    } else {
        None
    }
}

/// Rename every local or parameter named `FragmentColor` to `cxOwnFragmentColor` within its scope.
/// Unbalanced braces return `text` unchanged.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn ac_unshadow(text: &str) -> String {
    let blank = ac_blank_comments(text.as_bytes());
    if !ac_braces_balanced(&blank) {
        return text.to_string();
    }
    let n = blank.len();
    let shadowed = SHADOWED_NAME.as_bytes();
    let slen = shadowed.len();
    let mut scopes: Vec<(usize, usize)> = Vec::new();

    // Find every `FragmentColor\b(?=\s*[=;,)\[])` preceded by either `<ShadowType>\s+` or `,\s*`.
    let mut i = 0usize;
    while i + slen <= n {
        if (i == 0 || !ac_is_ident_cont(blank[i - 1]))
            && ac_starts_with_at(&blank, i, shadowed)
            && (i + slen == n || !ac_is_ident_cont(blank[i + slen]))
        {
            // Lookahead `\s*[=;,)\[]`.
            let mut after = i + slen;
            while after < n && ac_is_ascii_ws(blank[after]) {
                after += 1;
            }
            let next_ok =
                after < n && matches!(blank[after], b'=' | b';' | b',' | b')' | b'[');
            if next_ok {
                // Lookbehind: skip whitespace before `i`.
                let mut prev = i;
                while prev > 0 && ac_is_ascii_ws(blank[prev - 1]) {
                    prev -= 1;
                }
                let match_at = if prev > 0 && blank[prev - 1] == b',' {
                    let comma = prev - 1;
                    if in_declaration_at_comma(&blank, comma) {
                        Some(comma)
                    } else {
                        None
                    }
                } else if prev < i {
                    // Must have at least one whitespace after type token.
                    let tok_end = prev;
                    let mut tok_start = tok_end;
                    while tok_start > 0 && ac_is_ident_cont(blank[tok_start - 1]) {
                        tok_start -= 1;
                    }
                    let tok = core::str::from_utf8(&blank[tok_start..tok_end]).unwrap_or("");
                    if is_glsl_scalar_or_vec_type(tok) {
                        Some(tok_start)
                    } else {
                        None
                    }
                } else {
                    None
                };

                if let Some(at) = match_at {
                    if let Some((end, is_param)) = shadow_scope(&blank, at) {
                        scopes.push((i, i));
                        let from = if is_param {
                            i
                        } else {
                            ac_declarator_end(&blank, i)
                        };
                        scopes.push((from, end));
                    }
                }
            }
            i += slen;
        } else {
            i += 1;
        }
    }

    if scopes.is_empty() {
        return text.to_string();
    }

    let mut out = String::with_capacity(text.len() + 32 * scopes.len());
    let mut cursor = 0usize;
    let mut p = 0usize;
    while p + slen <= n {
        if (p == 0 || (!ac_is_ident_cont(blank[p - 1]) && blank[p - 1] != b'.'))
            && ac_starts_with_at(&blank, p, shadowed)
            && (p + slen == n || !ac_is_ident_cont(blank[p + slen]))
        {
            if scopes.iter().any(|&(s, e)| p >= s && p <= e) {
                out.push_str(&text[cursor..p]);
                out.push_str(SHADOW_NAME);
                cursor = p + slen;
            }
            p += slen;
        } else {
            p += 1;
        }
    }
    out.push_str(&text[cursor..]);
    out
}

/// Replace `gl_FragColor` and `gl_FragData[0]` with `target`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub(super) fn replace_frag_out(text: &str, target: &str) -> String {
    let b = text.as_bytes();
    let n = b.len();
    let mut out = String::with_capacity(n + 32);
    let mut cursor = 0usize;
    let mut i = 0usize;
    while i < n {
        let left_ok = i == 0 || !ac_is_ident_cont(b[i - 1]);
        if left_ok
            && ac_starts_with_at(b, i, b"gl_FragColor")
            && (i + 12 == n || !ac_is_ident_cont(b[i + 12]))
        {
            out.push_str(&text[cursor..i]);
            out.push_str(target);
            i += 12;
            cursor = i;
            continue;
        }
        if left_ok
            && ac_starts_with_at(b, i, b"gl_FragData")
            && (i + 11 == n || !ac_is_ident_cont(b[i + 11]))
        {
            let mut p = i + 11;
            while p < n && ac_is_ascii_ws(b[p]) {
                p += 1;
            }
            if p < n && b[p] == b'[' {
                p += 1;
                while p < n && ac_is_ascii_ws(b[p]) {
                    p += 1;
                }
                if p < n && b[p] == b'0' {
                    p += 1;
                    while p < n && ac_is_ascii_ws(b[p]) {
                        p += 1;
                    }
                    if p < n && b[p] == b']' {
                        out.push_str(&text[cursor..i]);
                        out.push_str(target);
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

/// Redirect `gl_FragColor`/`gl_FragData[0]` to `target` (or `FragmentColor`), unshadowing locals first.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn ac_to_working_colour(text: &str, target: Option<&str>) -> String {
    let unshadowed = ac_unshadow(text);
    replace_frag_out(&unshadowed, target.unwrap_or(SHADOWED_NAME))
}

/// Rewrite every `ident[expr]` to `call_prefix + expr + ")"`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn ac_indexed_rewrite(text: &str, ident: &str, call_prefix: &str) -> String {
    let b = text.as_bytes();
    let id = ident.as_bytes();
    let n = b.len();
    let id_len = id.len();
    if id_len == 0 {
        return text.to_string();
    }
    let mut out = String::with_capacity(n + 32);
    let mut pos = 0usize;
    let mut i = 0usize;
    while i + id_len < n {
        if (i == 0 || !ac_is_ident_cont(b[i - 1])) && ac_starts_with_at(b, i, id) {
            let mut p = i + id_len;
            while p < n && ac_is_ascii_ws(b[p]) {
                p += 1;
            }
            if p < n && b[p] == b'[' {
                let open_end = p + 1;
                let mut depth = 1usize;
                let mut k = open_end;
                while k < n && depth > 0 {
                    if b[k] == b'[' {
                        depth += 1;
                    } else if b[k] == b']' {
                        depth -= 1;
                    }
                    k += 1;
                }
                if depth != 0 {
                    break;
                }
                out.push_str(&text[pos..i]);
                out.push_str(call_prefix);
                out.push_str(&text[open_end..k - 1]);
                out.push(')');
                pos = k;
                i = k;
                continue;
            }
        }
        i += 1;
    }
    out.push_str(&text[pos..]);
    out
}

/// Extract function definition/prototype names at line start.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub(super) fn extract_fn_def_names(text: &str) -> Vec<String> {
    let stripped = ac_strip_comments_to_space(text);
    let mut names = Vec::new();
    let mut seen = BTreeSet::new();
    for line in stripped.split('\n') {
        let b = line.as_bytes();
        let n = b.len();
        let mut p = 0usize;
        while p < n && (b[p] == b' ' || b[p] == b'\t') {
            p += 1;
        }
        // Skip optional `(lowp|mediump|highp|const)\s+` qualifiers.
        let ret_ty = loop {
            let s = p;
            while p < n && ac_is_ident_cont(b[p]) {
                p += 1;
            }
            if p == s {
                break "";
            }
            let tok = &line[s..p];
            let ws = p;
            while p < n && ac_is_ascii_ws(b[p]) {
                p += 1;
            }
            if p == ws {
                break "";
            }
            if matches!(tok, "lowp" | "mediump" | "highp" | "const") {
                continue;
            }
            break tok;
        };
        if !is_glsl_fn_ret_type(ret_ty) {
            continue;
        }
        let name_s = p;
        while p < n && ac_is_ident_cont(b[p]) {
            p += 1;
        }
        if p == name_s {
            continue;
        }
        let name = &line[name_s..p];
        while p < n && ac_is_ascii_ws(b[p]) {
            p += 1;
        }
        if p < n && b[p] == b'(' {
            if seen.insert(name.to_string()) {
                names.push(name.to_string());
            }
        }
    }
    names
}

/// Replace whole-word identifier `from` with `to` in `text`.
/// When `skip_member` is true, ignores `.from` member accesses.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn replace_word(text: &str, from: &str, to: &str, skip_member: bool) -> String {
    let b = text.as_bytes();
    let f = from.as_bytes();
    let n = b.len();
    let fl = f.len();
    if fl == 0 || fl > n {
        return text.to_string();
    }
    let mut out = String::with_capacity(n + 32);
    let mut cursor = 0usize;
    let mut i = 0usize;
    while i + fl <= n {
        let left_ok = i == 0
            || (!ac_is_ident_cont(b[i - 1]) && (!skip_member || b[i - 1] != b'.'));
        if left_ok
            && ac_starts_with_at(b, i, f)
            && (i + fl == n || !ac_is_ident_cont(b[i + fl]))
        {
            out.push_str(&text[cursor..i]);
            out.push_str(to);
            i += fl;
            cursor = i;
        } else {
            i += 1;
        }
    }
    out.push_str(&text[cursor..]);
    out
}

/// Rename functions defined in both `text` and `ahead` under `CxConOwn_`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn ac_own_copies(text: &str, ahead: &str) -> String {
    if ahead.is_empty() {
        return text.to_string();
    }
    let have: BTreeSet<String> = extract_fn_def_names(ahead).into_iter().collect();
    let mut cur = text.to_string();
    for f in extract_fn_def_names(&cur) {
        if have.contains(&f) {
            let mut renamed = String::with_capacity(OWN_PREFIX.len() + f.len());
            renamed.push_str(OWN_PREFIX);
            renamed.push_str(&f);
            cur = replace_word(&cur, &f, &renamed, false);
        }
    }
    cur
}

/// Split top-level statements inside `blank[from..to]` (saturating `depth`/`paren` at 0).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub(super) fn split_statements(blank: &[u8], from: usize, to: usize) -> Vec<(usize, usize)> {
    let mut list = Vec::new();
    let mut depth = 0usize;
    let mut paren = 0usize;
    let mut start = from;
    let mut i = from;
    while i < to {
        let c = blank[i];
        if c == b'(' {
            paren += 1;
        } else if c == b')' {
            if paren > 0 {
                paren -= 1;
            }
        } else if c == b'{' {
            depth += 1;
        } else if c == b'}' {
            if depth > 0 {
                depth -= 1;
                if depth == 0 && paren == 0 {
                    list.push((ac_skip_ws_and_pp(blank, start, i + 1), i + 1));
                    start = i + 1;
                }
            }
        } else if c == b';' && depth == 0 && paren == 0 {
            list.push((ac_skip_ws_and_pp(blank, start, i + 1), i + 1));
            start = i + 1;
        }
        i += 1;
    }
    list
}

/// Split comma-separated segments outside `()`/`[]` (saturating depth at 0).
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn split_top_commas(text: &str) -> Vec<String> {
    let b = text.as_bytes();
    let mut list = Vec::new();
    let mut depth = 0usize;
    let mut start = 0usize;
    for (i, &c) in b.iter().enumerate() {
        if c == b'(' || c == b'[' {
            depth += 1;
        } else if c == b')' || c == b']' {
            if depth > 0 {
                depth -= 1;
            }
        } else if c == b',' && depth == 0 {
            list.push(text[start..i].trim().to_string());
            start = i + 1;
        }
    }
    list.push(text[start..].trim().to_string());
    list
}

/// Remove `FragmentColor = FragmentColor;` hand-offs.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn strip_handoff(text: &str) -> String {
    let b = text.as_bytes();
    let n = b.len();
    let mut out = String::with_capacity(n);
    let mut cursor = 0usize;
    let mut i = 0usize;
    while i < n {
        if (i == 0 || !ac_is_ident_cont(b[i - 1]))
            && ac_starts_with_at(b, i, b"FragmentColor")
            && (i + 13 == n || !ac_is_ident_cont(b[i + 13]))
        {
            let mut p = i + 13;
            while p < n && ac_is_ascii_ws(b[p]) {
                p += 1;
            }
            if p < n && b[p] == b'=' {
                p += 1;
                while p < n && ac_is_ascii_ws(b[p]) {
                    p += 1;
                }
                if ac_starts_with_at(b, p, b"FragmentColor")
                    && (p + 13 == n || !ac_is_ident_cont(b[p + 13]))
                {
                    p += 13;
                    while p < n && ac_is_ascii_ws(b[p]) {
                        p += 1;
                    }
                    if p < n && b[p] == b';' {
                        out.push_str(&text[cursor..i]);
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

/// Check if `blank[from..to]` does anything beyond `FragmentColor = FragmentColor;`, preprocessor
/// lines, whitespace, semicolons, and braces.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn edits_after(blank: &str, from: usize, to: usize) -> bool {
    let tail = strip_handoff(&blank[from..to]);
    for line in tail.split('\n') {
        let trimmed = line.trim_start_matches([' ', '\t']);
        if trimmed.starts_with('#') {
            continue;
        }
        if !trimmed
            .trim_matches([' ', '\t', '\r', '\n', ';', '{', '}'])
            .is_empty()
        {
            return true;
        }
    }
    false
}

/// Replace `FragmentColor = vec4(FragmentColor.rgb,` -> `cxHeld = vec4(` and `FragmentColor.a` -> `cxHeld`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn rewrite_alpha_only_held(post: &str) -> String {
    let stripped = strip_handoff(post);
    // Pass 1: `FragmentColor\s*=\s*vec4\s*\(\s*FragmentColor\s*\.\s*rgb\s*,` -> `cxHeld = vec4(`
    let b = stripped.as_bytes();
    let n = b.len();
    let mut mid = String::with_capacity(n);
    let mut cursor = 0usize;
    let mut i = 0usize;
    while i < n {
        if (i == 0 || !ac_is_ident_cont(b[i - 1]))
            && ac_starts_with_at(b, i, b"FragmentColor")
            && (i + 13 == n || !ac_is_ident_cont(b[i + 13]))
        {
            let mut p = i + 13;
            while p < n && ac_is_ascii_ws(b[p]) {
                p += 1;
            }
            if p < n && b[p] == b'=' {
                p += 1;
                while p < n && ac_is_ascii_ws(b[p]) {
                    p += 1;
                }
                if ac_starts_with_at(b, p, b"vec4")
                    && (p + 4 == n || !ac_is_ident_cont(b[p + 4]))
                {
                    p += 4;
                    while p < n && ac_is_ascii_ws(b[p]) {
                        p += 1;
                    }
                    if p < n && b[p] == b'(' {
                        p += 1;
                        while p < n && ac_is_ascii_ws(b[p]) {
                            p += 1;
                        }
                        if ac_starts_with_at(b, p, b"FragmentColor")
                            && (p + 13 == n || !ac_is_ident_cont(b[p + 13]))
                        {
                            p += 13;
                            while p < n && ac_is_ascii_ws(b[p]) {
                                p += 1;
                            }
                            if p < n && b[p] == b'.' {
                                p += 1;
                                while p < n && ac_is_ascii_ws(b[p]) {
                                    p += 1;
                                }
                                if ac_starts_with_at(b, p, b"rgb")
                                    && (p + 3 == n || !ac_is_ident_cont(b[p + 3]))
                                {
                                    p += 3;
                                    while p < n && ac_is_ascii_ws(b[p]) {
                                        p += 1;
                                    }
                                    if p < n && b[p] == b',' {
                                        mid.push_str(&stripped[cursor..i]);
                                        mid.push_str("cxHeld = vec4(");
                                        i = p + 1;
                                        cursor = i;
                                        continue;
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        i += 1;
    }
    mid.push_str(&stripped[cursor..]);

    // Pass 2: `FragmentColor\s*\.\s*a\b` -> `cxHeld`
    let b = mid.as_bytes();
    let n = b.len();
    let mut out = String::with_capacity(n);
    cursor = 0;
    i = 0;
    while i < n {
        if (i == 0 || !ac_is_ident_cont(b[i - 1]))
            && ac_starts_with_at(b, i, b"FragmentColor")
            && (i + 13 == n || !ac_is_ident_cont(b[i + 13]))
        {
            let mut p = i + 13;
            while p < n && ac_is_ascii_ws(b[p]) {
                p += 1;
            }
            if p < n && b[p] == b'.' {
                p += 1;
                while p < n && ac_is_ascii_ws(b[p]) {
                    p += 1;
                }
                if p < n && b[p] == b'a' && (p + 1 == n || !ac_is_ident_cont(b[p + 1])) {
                    out.push_str(&mid[cursor..i]);
                    out.push_str("cxHeld");
                    i = p + 1;
                    cursor = i;
                    continue;
                }
            }
        }
        i += 1;
    }
    out.push_str(&mid[cursor..]);
    out
}

/// True iff `post` touches nothing but alpha, its own locals, and pure GLSL calls.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn is_alpha_only(post: &str) -> bool {
    let held = rewrite_alpha_only_held(post);
    if ac_has_ident(held.as_bytes(), b"FragmentColor") {
        return false;
    }
    let b = held.as_bytes();
    let n = b.len();
    // Collect local variable declarations: `(float|int|uint|bool|vec[234]|mat[234])\s+([A-Za-z_]\w*)`
    let mut locals: BTreeSet<&str> = BTreeSet::new();
    locals.insert("cxHeld");
    let mut i = 0usize;
    while i < n {
        if ac_is_ident_start(b[i]) {
            let ts = i;
            while i < n && ac_is_ident_cont(b[i]) {
                i += 1;
            }
            let tok = &held[ts..i];
            if matches!(
                tok,
                "float"
                    | "int"
                    | "uint"
                    | "bool"
                    | "vec2"
                    | "vec3"
                    | "vec4"
                    | "mat2"
                    | "mat3"
                    | "mat4"
            ) {
                let mut p = i;
                while p < n && ac_is_ascii_ws(b[p]) {
                    p += 1;
                }
                if p > i && p < n && ac_is_ident_start(b[p]) {
                    let ns = p;
                    while p < n && ac_is_ident_cont(b[p]) {
                        p += 1;
                    }
                    locals.insert(&held[ns..p]);
                }
            }
        } else {
            i += 1;
        }
    }
    // Check all assignments (`ident (.w | [...])? [+|-|*|/]?=(?!=)`) target locals,
    // and all calls (`ident(`) are in `PURE_ALPHA_CALLS`.
    i = 0;
    while i < n {
        if ac_is_ident_start(b[i]) {
            let s = i;
            while i < n && ac_is_ident_cont(b[i]) {
                i += 1;
            }
            let name = &held[s..i];
            let mut p = i;
            while p < n && ac_is_ascii_ws(b[p]) {
                p += 1;
            }
            if p < n && b[p] == b'(' {
                if !is_pure_alpha_call(name) {
                    return false;
                }
            } else {
                // Optional `.field` or `[...]`
                let mut q = p;
                if q < n && b[q] == b'.' {
                    q += 1;
                    while q < n && ac_is_ascii_ws(b[q]) {
                        q += 1;
                    }
                    let fs = q;
                    while q < n && ac_is_ident_cont(b[q]) {
                        q += 1;
                    }
                    if q > fs {
                        while q < n && ac_is_ascii_ws(b[q]) {
                            q += 1;
                        }
                    } else {
                        q = p;
                    }
                } else if q < n && b[q] == b'[' {
                    q += 1;
                    while q < n && b[q] != b']' {
                        q += 1;
                    }
                    if q < n && b[q] == b']' {
                        q += 1;
                        while q < n && ac_is_ascii_ws(b[q]) {
                            q += 1;
                        }
                    } else {
                        q = p;
                    }
                }
                if q < n {
                    let is_assign = (b[q] == b'=' && (q + 1 == n || b[q + 1] != b'='))
                        || ((b[q] == b'+' || b[q] == b'-' || b[q] == b'*' || b[q] == b'/')
                            && q + 1 < n
                            && b[q + 1] == b'='
                            && (q + 2 == n || b[q + 2] != b'='));
                    if is_assign && !locals.contains(name) {
                        return false;
                    }
                }
            }
        } else {
            i += 1;
        }
    }
    true
}

/// Extract all top-level function definitions from comment-blanked `blank`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub(super) fn top_level_functions(blank: &str) -> BTreeMap<String, Vec<FnInfo>> {
    let b = blank.as_bytes();
    let n = b.len();
    let mut map: BTreeMap<String, Vec<FnInfo>> = BTreeMap::new();
    let mut depth = 0usize;
    let mut i = 0usize;
    while i < n {
        let line_start = i;
        let line_depth = depth;
        while i < n && b[i] != b'\n' {
            if b[i] == b'{' {
                depth += 1;
            } else if b[i] == b'}' && depth > 0 {
                depth -= 1;
            }
            i += 1;
        }
        let line_end = i;
        if line_depth == 0 {
            // Try `^[ \t]*(?:(?:lowp|mediump|highp)\s+)?[A-Za-z_]\w*\s+([A-Za-z_]\w*)\s*\(([^)]*)\)\s*\{`
            let mut p = line_start;
            while p < line_end && (b[p] == b' ' || b[p] == b'\t') {
                p += 1;
            }
            if p < line_end && ac_is_ident_start(b[p]) {
                let t0s = p;
                while p < line_end && ac_is_ident_cont(b[p]) {
                    p += 1;
                }
                let t0 = &blank[t0s..p];
                let ws0 = p;
                while p < n && ac_is_ascii_ws(b[p]) {
                    p += 1;
                }
                if p > ws0 {
                    if matches!(t0, "lowp" | "mediump" | "highp") {
                        let t1s = p;
                        while p < n && ac_is_ident_cont(b[p]) {
                            p += 1;
                        }
                        if p > t1s {
                            let ws1 = p;
                            while p < n && ac_is_ascii_ws(b[p]) {
                                p += 1;
                            }
                            if p == ws1 {
                                p = n;
                            }
                        } else {
                            p = n;
                        }
                    }
                    if p < n && ac_is_ident_start(b[p]) {
                        let ns = p;
                        while p < n && ac_is_ident_cont(b[p]) {
                            p += 1;
                        }
                        let name = &blank[ns..p];
                        if name != PRE_FN && !is_keyword(name) {
                            while p < n && ac_is_ascii_ws(b[p]) {
                                p += 1;
                            }
                            if p < n && b[p] == b'(' {
                                let ps_start = p + 1;
                                p = ps_start;
                                while p < n && b[p] != b')' {
                                    p += 1;
                                }
                                if p < n && b[p] == b')' {
                                    let ps_end = p;
                                    p += 1;
                                    while p < n && ac_is_ascii_ws(b[p]) {
                                        p += 1;
                                    }
                                    if p < n && b[p] == b'{' {
                                        if let Some(close) = ac_find_matching_brace(b, p) {
                                            let mut ps = split_top_commas(&blank[ps_start..ps_end]);
                                            if ps.len() == 1
                                                && (ps[0].is_empty() || ps[0] == "void")
                                            {
                                                ps.clear();
                                            }
                                            map.entry(name.to_string()).or_default().push(FnInfo {
                                                params: ps,
                                                body: blank[p + 1..close].to_string(),
                                            });
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        if i < n {
            i += 1;
        }
    }
    map
}

/// Collect all identifiers (excluding `.member`) in `span`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn collect_idents(span: &str) -> BTreeSet<String> {
    let b = span.as_bytes();
    let n = b.len();
    let mut set = BTreeSet::new();
    let mut i = 0usize;
    while i < n {
        if ac_is_ident_start(b[i]) && (i == 0 || (!ac_is_ident_cont(b[i - 1]) && b[i - 1] != b'.'))
        {
            let s = i;
            while i < n && ac_is_ident_cont(b[i]) {
                i += 1;
            }
            set.insert(span[s..i].to_string());
        } else {
            i += 1;
        }
    }
    set
}

/// True iff `span` uses `target` as a non-member identifier.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub(super) fn uses_target_ident(span: &str, target: &str) -> bool {
    let b = span.as_bytes();
    let t = target.as_bytes();
    let n = b.len();
    let tl = t.len();
    if tl == 0 || tl > n {
        return false;
    }
    let mut i = 0usize;
    while i + tl <= n {
        if (i == 0 || (!ac_is_ident_cont(b[i - 1]) && b[i - 1] != b'.'))
            && ac_starts_with_at(b, i, t)
            && (i + tl == n || !ac_is_ident_cont(b[i + tl]))
        {
            return true;
        }
        i += 1;
    }
    false
}

/// Collect all function call names `ident(` in `span`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub(super) fn collect_call_names(span: &str) -> Vec<String> {
    let b = span.as_bytes();
    let n = b.len();
    let mut calls = Vec::new();
    let mut i = 0usize;
    while i < n {
        if ac_is_ident_start(b[i]) {
            let s = i;
            while i < n && ac_is_ident_cont(b[i]) {
                i += 1;
            }
            let mut p = i;
            while p < n && ac_is_ascii_ws(b[p]) {
                p += 1;
            }
            if p < n && b[p] == b'(' {
                calls.push(span[s..i].to_string());
            }
        } else {
            i += 1;
        }
    }
    calls
}

/// Iterative worklist computing every function reading global `FragmentColor` directly or transitively
/// (safe for 6,000+ deep call chains without stack recursion).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub(super) fn fragment_readers(fns: &BTreeMap<String, Vec<FnInfo>>) -> BTreeSet<String> {
    let mut readers = BTreeSet::new();
    readers.insert("ApplyStandardShader".to_string());
    readers.insert("SetupStandardShaderInputs".to_string());
    let mut work: Vec<String> = readers.iter().cloned().collect();
    let mut callers: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (name, ovs) in fns {
        for ov in ovs {
            if uses_target_ident(&ov.body, SHADOWED_NAME) && readers.insert(name.clone()) {
                work.push(name.clone());
            }
            for callee in collect_call_names(&ov.body) {
                if is_keyword(&callee) {
                    continue;
                }
                callers.entry(callee).or_default().push(name.clone());
            }
        }
    }
    while let Some(cur) = work.pop() {
        if let Some(up) = callers.get(&cur) {
            for caller in up {
                if readers.insert(caller.clone()) {
                    work.push(caller.clone());
                }
            }
        }
    }
    readers
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
pub(super) fn calls_fragment_reader(span: &str, readers: &BTreeSet<String>) -> bool {
    collect_call_names(span)
        .iter()
        .any(|c| readers.contains(c))
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn has_cond_directive(body: &str) -> bool {
    body.split('\n').any(|l| parse_cond_line(l).is_some())
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
pub(super) fn parse_top_call(st: &str) -> Option<(String, Vec<String>)> {
    let b = st.as_bytes();
    let n = b.len();
    if n == 0 || !ac_is_ident_start(b[0]) {
        return None;
    }
    let mut p = 0usize;
    while p < n && ac_is_ident_cont(b[p]) {
        p += 1;
    }
    let fn_name = &st[..p];
    if is_keyword(fn_name) {
        return None;
    }
    while p < n && ac_is_ascii_ws(b[p]) {
        p += 1;
    }
    if p >= n || b[p] != b'(' {
        return None;
    }
    let open = p;
    let mut depth = 1usize;
    let mut i = open + 1;
    while i < n && depth > 0 {
        if b[i] == b'(' {
            depth += 1;
        } else if b[i] == b')' {
            depth -= 1;
        }
        i += 1;
    }
    if depth != 0 || st[i..].trim() != ";" {
        return None;
    }
    let inside = st[open + 1..i - 1].trim();
    let args = if inside.is_empty() {
        Vec::new()
    } else {
        split_top_commas(inside)
    };
    Some((fn_name.to_string(), args))
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn parse_out_vec4_param(param: &str) -> Option<String> {
    let s = param.trim();
    let rest = if let Some(r) = s.strip_prefix("inout") {
        r
    } else if let Some(r) = s.strip_prefix("out") {
        r
    } else {
        return None;
    };
    if rest.is_empty() || !ac_is_ascii_ws(rest.as_bytes()[0]) {
        return None;
    }
    let mut rest = rest.trim_start();
    for prec in ["lowp", "mediump", "highp"] {
        if let Some(r) = rest.strip_prefix(prec) {
            if !r.is_empty() && ac_is_ascii_ws(r.as_bytes()[0]) {
                rest = r.trim_start();
                break;
            }
        }
    }
    let rest = rest.strip_prefix("vec4")?;
    if rest.is_empty() || !ac_is_ascii_ws(rest.as_bytes()[0]) {
        return None;
    }
    let name = rest.trim();
    if name.is_empty()
        || !ac_is_ident_start(name.as_bytes()[0])
        || !name.bytes().all(ac_is_ident_cont)
    {
        return None;
    }
    Some(name.to_string())
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn is_opaque_vec4_rhs(rhs: &str) -> bool {
    let b = rhs.as_bytes();
    let n = b.len();
    if !ac_starts_with_at(b, 0, b"vec4") {
        return false;
    }
    let mut p = 4usize;
    while p < n && ac_is_ascii_ws(b[p]) {
        p += 1;
    }
    if p >= n || b[p] != b'(' {
        return false;
    }
    let open = p;
    let mut depth = 1usize;
    let mut i = open + 1;
    while i < n && depth > 0 {
        if b[i] == b'(' {
            depth += 1;
        } else if b[i] == b')' {
            depth -= 1;
        }
        i += 1;
    }
    if depth != 0 || i != n {
        return false;
    }
    ac_is_opener_rhs(b, open + 1) || ac_keeps_alpha(b, open + 1)
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn parse_direct_assign<'a>(st: &'a str, target: &str) -> Option<&'a str> {
    let rest = st.strip_prefix(target)?;
    if !rest.is_empty() && ac_is_ident_cont(rest.as_bytes()[0]) {
        return None;
    }
    let rest = rest.trim_start();
    let rest = rest.strip_prefix('=')?;
    if rest.starts_with('=') {
        return None;
    }
    let body = rest.trim_end().strip_suffix(';')?;
    Some(body.trim())
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn alters_target_alpha(st: &str, target: &str) -> bool {
    let b = st.as_bytes();
    let t = target.as_bytes();
    let n = b.len();
    let tl = t.len();
    if n == 0 || tl == 0 {
        return false;
    }
    // Check swizzle write on `target` carrying `a` or `w`.
    let mut i = 0usize;
    while i + tl <= n {
        if (i == 0 || (!ac_is_ident_cont(b[i - 1]) && b[i - 1] != b'.'))
            && ac_starts_with_at(b, i, t)
            && (i + tl == n || !ac_is_ident_cont(b[i + tl]))
        {
            let mut p = i + tl;
            while p < n && ac_is_ascii_ws(b[p]) {
                p += 1;
            }
            if p < n && b[p] == b'.' {
                p += 1;
                while p < n && ac_is_ascii_ws(b[p]) {
                    p += 1;
                }
                let sw_s = p;
                let mut has_aw = false;
                while p < n && ac_is_swizzle_char(b[p]) {
                    if ac_is_alpha_swizzle_char(b[p]) {
                        has_aw = true;
                    }
                    p += 1;
                }
                if has_aw && p > sw_s && (p == n || !ac_is_ident_cont(b[p])) {
                    while p < n && ac_is_ascii_ws(b[p]) {
                        p += 1;
                    }
                    if p < n {
                        let is_assign = (b[p] == b'=' && (p + 1 == n || b[p + 1] != b'='))
                            || (matches!(b[p], b'+' | b'-' | b'*' | b'/')
                                && p + 1 < n
                                && b[p + 1] == b'='
                                && (p + 2 == n || b[p + 2] != b'='));
                        if is_assign {
                            return true;
                        }
                    }
                }
            }
            i += tl;
        } else {
            i += 1;
        }
    }
    if b[n - 1] != b';' {
        return false;
    }
    // Check assignment `(?<!\.)\b<target>\s*=(?!=)\s*(.+);\s*$`
    i = 0;
    while i + tl <= n {
        if (i == 0 || (!ac_is_ident_cont(b[i - 1]) && b[i - 1] != b'.'))
            && ac_starts_with_at(b, i, t)
            && (i + tl == n || !ac_is_ident_cont(b[i + tl]))
        {
            let mut p = i + tl;
            while p < n && ac_is_ascii_ws(b[p]) {
                p += 1;
            }
            if p < n && b[p] == b'=' && (p + 1 == n || b[p + 1] != b'=') {
                let rhs = st[p + 1..n - 1].trim();
                if !is_opaque_vec4_rhs(rhs) {
                    return true;
                }
            }
            i += tl;
        } else {
            i += 1;
        }
    }
    false
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn overwrites_target(
    body: &str,
    target: &str,
    fns: &BTreeMap<String, Vec<FnInfo>>,
    readers: &BTreeSet<String>,
    is_global_fc: bool,
    cuts_alpha: &mut bool,
) -> bool {
    *cuts_alpha = false;
    if has_cond_directive(body) {
        return false;
    }
    let owned_code = if is_global_fc {
        strip_handoff(body)
    } else {
        body.to_string()
    };
    let stmts = split_statements(owned_code.as_bytes(), 0, owned_code.len());
    let mut written = false;
    for (s, e) in stmts {
        let st = owned_code[s..e].trim();
        if st.is_empty() || st == ";" {
            continue;
        }
        if !written {
            if let Some(rhs) = parse_direct_assign(st, target) {
                if uses_target_ident(rhs, target)
                    || (!is_global_fc && uses_target_ident(rhs, SHADOWED_NAME))
                    || calls_fragment_reader(rhs, readers)
                {
                    return false;
                }
                *cuts_alpha = !is_opaque_vec4_rhs(rhs);
                written = true;
                continue;
            }
            if is_global_fc {
                if let Some((fn_name, args)) = parse_top_call(st) {
                    let mut fc_idx: Option<usize> = None;
                    let mut arg_bad = false;
                    for (idx, a) in args.iter().enumerate() {
                        let at = a.trim();
                        if at == SHADOWED_NAME {
                            if fc_idx.is_some() {
                                arg_bad = true;
                                break;
                            }
                            fc_idx = Some(idx);
                        } else if uses_target_ident(at, SHADOWED_NAME)
                            || calls_fragment_reader(at, readers)
                        {
                            arg_bad = true;
                            break;
                        }
                    }
                    if let Some(fci) = fc_idx {
                        let ovs = match fns.get(&fn_name) {
                            Some(v) if !arg_bad => v,
                            _ => return false,
                        };
                        let mut matched = 0usize;
                        let mut any_cuts = false;
                        for ov in ovs {
                            if ov.params.len() != args.len() {
                                continue;
                            }
                            matched += 1;
                            let pname = match parse_out_vec4_param(&ov.params[fci]) {
                                Some(n) => n,
                                None => return false,
                            };
                            if uses_target_ident(&ov.body, SHADOWED_NAME)
                                || calls_fragment_reader(&ov.body, readers)
                            {
                                return false;
                            }
                            let mut ov_cuts = false;
                            if !overwrites_target(
                                &ov.body,
                                &pname,
                                fns,
                                readers,
                                false,
                                &mut ov_cuts,
                            ) {
                                return false;
                            }
                            any_cuts |= ov_cuts;
                        }
                        if matched == 0 {
                            return false;
                        }
                        *cuts_alpha = any_cuts;
                        written = true;
                        continue;
                    }
                }
            }
            if ac_has_ident(st.as_bytes(), b"return")
                || uses_target_ident(st, target)
                || (!is_global_fc && uses_target_ident(st, SHADOWED_NAME))
                || calls_fragment_reader(st, readers)
            {
                return false;
            }
        } else if alters_target_alpha(st, target) {
            *cuts_alpha = true;
        }
    }
    written
}

/// Find `void CxContentMain()` header in `blank`, returning `(start, end)`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub(super) fn find_pre_fn_head(blank: &str) -> Option<(usize, usize)> {
    let b = blank.as_bytes();
    let n = b.len();
    let mut i = 0usize;
    while i < n {
        if (i == 0 || !ac_is_ident_cont(b[i - 1])) && ac_starts_with_at(b, i, b"void") {
            let mut p = i + 4;
            let ws0 = p;
            while p < n && ac_is_ascii_ws(b[p]) {
                p += 1;
            }
            if p > ws0
                && ac_starts_with_at(b, p, PRE_FN.as_bytes())
                && (p + PRE_FN.len() == n || !ac_is_ident_cont(b[p + PRE_FN.len()]))
            {
                p += PRE_FN.len();
                while p < n && ac_is_ascii_ws(b[p]) {
                    p += 1;
                }
                if p < n && b[p] == b'(' {
                    p += 1;
                    while p < n && ac_is_ascii_ws(b[p]) {
                        p += 1;
                    }
                    if p < n && b[p] == b')' {
                        return Some((i, p + 1));
                    }
                }
            }
        }
        i += 1;
    }
    None
}

/// Find first `ApplyStandardShader()` in `span`, returning `(start, end_after_paren)`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn find_apply_call_any(span: &str) -> Option<(usize, usize)> {
    let b = span.as_bytes();
    let n = b.len();
    let target = b"ApplyStandardShader";
    let tl = target.len();
    let mut i = 0usize;
    while i + tl <= n {
        if (i == 0 || !ac_is_ident_cont(b[i - 1]))
            && ac_starts_with_at(b, i, target)
            && (i + tl == n || !ac_is_ident_cont(b[i + tl]))
        {
            let mut p = i + tl;
            while p < n && ac_is_ascii_ws(b[p]) {
                p += 1;
            }
            if p < n && b[p] == b'(' {
                p += 1;
                while p < n && ac_is_ascii_ws(b[p]) {
                    p += 1;
                }
                if p < n && b[p] == b')' {
                    return Some((i, p + 1));
                }
            }
            i += tl;
        } else {
            i += 1;
        }
    }
    None
}

/// True iff `stmt` (already trimmed on the right) is exactly `ApplyStandardShader();`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn is_exact_apply_stmt(stmt: &str) -> bool {
    let trimmed = stmt.trim_end();
    if let Some((0, after_paren)) = find_apply_call_any(trimmed) {
        let rest = trimmed[after_paren..].trim_start();
        rest == ";"
    } else {
        false
    }
}

/// Parse a local variable declaration statement anchored at start of `stmt`.
/// Returns `(prefix, type_name, declarator_list, decl_end_len)`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub(super) fn parse_local_decl<'a>(stmt: &'a str) -> Option<(&'a str, &'a str, &'a str, usize)> {
    let trimmed = stmt.trim_end();
    if !trimmed.ends_with(';') {
        return None;
    }
    let body = &trimmed[..trimmed.len() - 1];
    let b = body.as_bytes();
    let n = b.len();
    let mut p = 0usize;
    // Skip zero or more `(const|lowp|mediump|highp)\s+`
    let mut prefix_end = 0usize;
    loop {
        let s = p;
        while p < n && ac_is_ident_cont(b[p]) {
            p += 1;
        }
        if p == s {
            return None;
        }
        let tok = &body[s..p];
        let ws = p;
        while p < n && ac_is_ascii_ws(b[p]) {
            p += 1;
        }
        if p == ws {
            return None;
        }
        if matches!(tok, "const" | "lowp" | "mediump" | "highp") {
            prefix_end = p;
            continue;
        }
        if is_keyword(tok) || !ac_is_ident_start(tok.as_bytes()[0]) {
            return None;
        }
        // `tok` is the type; rest must begin with an identifier (declarator name) followed by
        // optional `[...]`, then either end, `=`, or `,`.
        let list_start = p;
        if p >= n || !ac_is_ident_start(b[p]) {
            return None;
        }
        while p < n && ac_is_ident_cont(b[p]) {
            p += 1;
        }
        while p < n && ac_is_ascii_ws(b[p]) {
            p += 1;
        }
        if p < n && b[p] == b'[' {
            p += 1;
            while p < n && b[p] != b']' {
                p += 1;
            }
            if p >= n || b[p] != b']' {
                return None;
            }
            p += 1;
            while p < n && ac_is_ascii_ws(b[p]) {
                p += 1;
            }
        }
        if p < n && b[p] != b'=' && b[p] != b',' {
            return None;
        }
        return Some((&body[..prefix_end], tok, &body[list_start..], trimmed.len()));
    }
}

/// Parse one declarator `name [arr] [= init]`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn parse_declarator(part: &str) -> Option<(String, Option<String>, Option<String>)> {
    let s = part.trim();
    let b = s.as_bytes();
    let n = b.len();
    if n == 0 || !ac_is_ident_start(b[0]) {
        return None;
    }
    let mut p = 0usize;
    while p < n && ac_is_ident_cont(b[p]) {
        p += 1;
    }
    let name = s[..p].to_string();
    while p < n && ac_is_ascii_ws(b[p]) {
        p += 1;
    }
    let arr = if p < n && b[p] == b'[' {
        let a_s = p;
        while p < n && b[p] != b']' {
            p += 1;
        }
        if p >= n {
            return None;
        }
        p += 1;
        let res = Some(s[a_s..p].to_string());
        while p < n && ac_is_ascii_ws(b[p]) {
            p += 1;
        }
        res
    } else {
        None
    };
    let init = if p < n {
        if b[p] != b'=' {
            return None;
        }
        Some(s[p + 1..].trim().to_string())
    } else {
        None
    };
    Some((name, arr, init))
}

/// Blank lines inside `#ifdef NAME` / `#if defined(NAME)` blocks of `slice` whose `NAME` is
/// neither defined in `full_src` nor a known host/engine macro. Returns `slice` unchanged if
/// conditionals are unbalanced or nested deeper than 64.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn blank_dead_ifdefs(full_src: &str, slice: &str) -> String {
    if !slice.contains('#') {
        return slice.to_string();
    }
    let full_b = full_src.as_bytes();
    let b = slice.as_bytes();
    let n = b.len();
    let mut parent_active: [bool; 64] = [true; 64];
    let mut sp: usize = 0;
    let mut cur_active = true;
    let mut out = String::with_capacity(n);
    let mut i: usize = 0;
    while i < n {
        let start = i;
        while i < n && b[i] != b'\n' {
            i += 1;
        }
        let line_end = i;
        let has_nl = i < n;
        if has_nl {
            i += 1;
        }
        let (kind, ns, ne) = parse_pp_cond_range(b, start, line_end);
        if kind == 1 {
            if sp >= 64 {
                return slice.to_string();
            }
            let dead = !is_known_host_macro_range(b, ns, ne)
                && !buf_defines_macro_range(full_b, b, ns, ne);
            parent_active[sp] = cur_active;
            cur_active = cur_active && !dead;
            sp += 1;
        } else if kind == 2 {
            if sp >= 64 {
                return slice.to_string();
            }
            parent_active[sp] = cur_active;
            sp += 1;
        } else if kind == 3 || kind == 4 {
            if sp == 0 {
                return slice.to_string();
            }
            cur_active = parent_active[sp - 1];
        } else if kind == 5 {
            if sp == 0 {
                return slice.to_string();
            }
            sp -= 1;
            cur_active = parent_active[sp];
        } else if cur_active {
            out.push_str(&slice[start..line_end]);
        }
        if has_nl {
            out.push('\n');
        }
    }
    if sp != 0 {
        return slice.to_string();
    }
    out
}

/// Does the stage call the engine's `ComputeLighting()` itself, as a renamed or inlined copy of
/// `ApplyStandardShader()` does? One that defines its own lights itself.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn lights_inline(text: &str, blank: &str) -> bool {
    let name = "ComputeLighting";
    collect_call_names(blank).iter().any(|n| n == name)
        && !extract_fn_def_names(text).iter().any(|n| n == name)
}

/// The stage's `main` (header at `head_start..head_end`) as a function the surface body runs for what it hands
/// `ComputeLighting()`. One that only `adds` to the lit colour is done then: the call answers black, so the colour
/// it ends on is its self-illumination. Any other runs again as the post body, with the call answering the lit
/// colour. The helpers are `cx_content_f.glsl`'s.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn lit_at_own_call(text: &str, head_start: usize, head_end: usize, adds: bool) -> String {
    let (run, post) = if adds {
        ("CX_LIT_ADDS", "    FragmentColor.a = cxConLit.a;\n".to_string())
    } else {
        ("CX_LIT_SURFACE", alloc::format!("    CxConLitReplay();\n    {RUN_FN}();\n"))
    };
    alloc::format!(
        "{}void {RUN_FN}(){}\n\
         void {PRE_FN}()\n{{\n    CxConLitBegin({run});\n    {RUN_FN}();\n    CxConLitEnd();\n}}\n\
         void {POST_FN}()\n{{\n{post}}}\n",
        &text[..head_start],
        &text[head_end..],
    )
}

/// Split a fragment half's `CxContentMain()` at its top-level `ApplyStandardShader()` call,
/// classifying `Post`, `AlphaPost`, `UnlitPost`, `SetsAlpha`, `Cuts` and hoisting locals shared
/// with the post body.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn ac_split_main(text: &str, reads_lights: bool, writes_depth: bool) -> SplitMainOut {
    let mut out = SplitMainOut {
        text: text.to_string(),
        ..SplitMainOut::default()
    };
    let blank_bytes = ac_blank_comments(text.as_bytes());
    let blank = match core::str::from_utf8(&blank_bytes) {
        Ok(s) => s,
        Err(_) => return out,
    };
    let (head_start, head_end) = match find_pre_fn_head(blank) {
        Some(h) => h,
        None => return out,
    };
    let open = match blank[head_end..].find('{') {
        Some(off) => head_end + off,
        None => {
            out.refused = Some("its main() has no closing brace".to_string());
            return out;
        }
    };
    let close = match ac_find_matching_brace(&blank_bytes, open) {
        Some(c) => c,
        None => {
            out.refused = Some("its main() has no closing brace".to_string());
            return out;
        }
    };
    let b0 = open + 1;
    let stmts = split_statements(&blank_bytes, b0, close);
    let mut apply: Option<(usize, usize)> = None;
    for &(s, e) in &stmts {
        if is_exact_apply_stmt(&blank[s..e]) {
            apply = Some((s, e));
            break;
        }
    }
    let nested_call = find_apply_call_any(&blank[b0..close]);
    if apply.is_none() {
        if let Some((_, nested_end)) = nested_call {
            if edits_after(blank, b0 + nested_end, close) {
                out.notes.push(
                    "edits its colour after an ApplyStandardShader() it makes inside a block, which under Alloy lands on the surface colour before the lighting"
                        .to_string(),
                );
            }
            return out;
        }
    }
    if let Some((_, apply_end)) = apply {
        if !edits_after(blank, apply_end, close) {
            return out;
        }
    }

    if apply.is_none() && lights_inline(text, blank) {
        let adds = only_adds_after_lighting(blank);
        out.post = true;
        out.alpha_post = adds;
        out.self_illum = adds;
        out.sets_alpha = adds || ac_writes_alpha(blank[b0..close].as_bytes());
        out.notes.push(
            if adds {
                "calls ComputeLighting() itself: Alloy lights it at that call, and what it adds after it is its self-illumination"
            } else {
                "calls ComputeLighting() itself: Alloy lights it at that call, and its main() runs twice to edit the lit colour"
            }
            .to_string(),
        );
        out.text = lit_at_own_call(text, head_start, head_end, adds);
        return out;
    }

    let (post_from, pre_to) = match apply {
        Some((s, e)) => (e, s),
        None => (b0, b0),
    };
    out.post = true;
    let live_post = blank_dead_ifdefs(blank, &blank[post_from..close]);
    out.alpha_post = apply.is_some() && is_alpha_only(&live_post);
    let mut unlit_cuts = false;
    if apply.is_some() && !out.alpha_post && !reads_lights && !writes_depth {
        let fns = top_level_functions(blank);
        let readers = fragment_readers(&fns);
        out.unlit_post = overwrites_target(
            &blank[post_from..close],
            SHADOWED_NAME,
            &fns,
            &readers,
            true,
            &mut unlit_cuts,
        );
    }
    out.sets_alpha =
        out.alpha_post || out.unlit_post || ac_writes_alpha(blank[post_from..close].as_bytes());
    if unlit_cuts {
        out.cuts = true;
    }
    if apply.is_none() {
        out.notes.push(
            "never calls ApplyStandardShader(), so it lights itself: its colour is drawn as it leaves it"
                .to_string(),
        );
    }

    let used = collect_idents(&blank[post_from..close]);
    let mut hoist: Vec<(String, String, Option<String>)> = Vec::new();
    let mut pre = String::new();
    let mut at = b0;
    for &(s, e) in &stmts {
        if e > pre_to {
            break;
        }
        let Some((prefix, ty, decl_list, decl_len)) = parse_local_decl(&blank[s..e]) else {
            continue;
        };
        // Bail out if ANY declarator fails to parse (e.g. multi-dim array `b[2][2]`) so we never
        // silently delete unparsed declarators when rewriting a multi-declarator statement.
        let Some(items) = split_top_commas(decl_list)
            .into_iter()
            .map(|p| parse_declarator(&p))
            .collect::<Option<Vec<_>>>()
        else {
            continue;
        };
        if !items.iter().any(|(name, _, _)| used.contains(name)) {
            continue;
        }
        pre.push_str(&text[at..s]);
        let mut keep: Vec<String> = Vec::new();
        for (name, arr, init) in items {
            if !used.contains(&name) {
                let mut k = name;
                if let Some(a) = arr {
                    k.push_str(&a);
                }
                if let Some(iv) = init {
                    k.push_str(" = ");
                    k.push_str(&iv);
                }
                keep.push(k);
                continue;
            }
            hoist.push((ty.to_string(), name.clone(), arr));
            if let Some(iv) = init {
                pre.push_str("cxHoist_");
                pre.push_str(&name);
                pre.push_str(" = ");
                pre.push_str(&iv);
                pre.push_str("; ");
            }
        }
        if !keep.is_empty() {
            pre.push_str(prefix);
            pre.push_str(ty);
            pre.push(' ');
            pre.push_str(&keep.join(", "));
            pre.push(';');
        }
        at = s + decl_len;
    }
    pre.push_str(&text[at..pre_to]);
    let mut pre_text = pre;
    let mut post_text = text[post_from..close].to_string();
    for (_, name, _) in &hoist {
        let mut hn = String::with_capacity(8 + name.len());
        hn.push_str("cxHoist_");
        hn.push_str(name);
        pre_text = replace_word(&pre_text, name, &hn, true);
        post_text = replace_word(&post_text, name, &hn, true);
    }

    let mut sb = String::with_capacity(text.len() + 256);
    sb.push_str(&text[..head_start]);
    for (ty, name, arr) in &hoist {
        sb.push_str(ty);
        sb.push_str(" cxHoist_");
        sb.push_str(name);
        if let Some(a) = arr {
            sb.push_str(a);
        }
        sb.push_str(";\n");
    }
    sb.push_str("void ");
    sb.push_str(PRE_FN);
    sb.push_str("()\n{");
    sb.push_str(&pre_text);
    sb.push_str("\n}\nvoid ");
    sb.push_str(POST_FN);
    sb.push_str("()\n{");
    sb.push_str(&post_text);
    sb.push_str("\n}");
    sb.push_str(&text[close + 1..]);
    out.text = sb;
    out
}
