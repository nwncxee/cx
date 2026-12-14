extern crate alloc;

use alloc::vec::Vec;

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

#[cfg(verus_keep_ghost)]
use super::types::glsl_opaque_span_wf;
use super::types::{GlslOpaqueSpan, BIND_SAMPLED, BIND_STORAGE_IMAGE};

// ===========================================================================
// 3. VkGlsl — Verus-verified GLSL lexer, comment masker & opaque scanner
// ===========================================================================

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (b == b' ' || b == b'\t' || b == b'\r' || b == b'\n' || b == 0x0b || b == 0x0c),
))]
pub(super) const fn is_glsl_ws(b: u8) -> bool {
    b == b' ' || b == b'\t' || b == b'\r' || b == b'\n' || b == 0x0b || b == 0x0c
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (b == b' ' || b == b'\t' || b == b'\r'),
))]
pub(super) const fn is_horiz_ws(b: u8) -> bool {
    b == b' ' || b == b'\t' || b == b'\r'
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == ((b >= b'a' && b <= b'z') || (b >= b'A' && b <= b'Z') || b == b'_'),
))]
const fn is_ident_start(b: u8) -> bool {
    (b >= b'a' && b <= b'z') || (b >= b'A' && b <= b'Z') || b == b'_'
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == ((b >= b'a' && b <= b'z') || (b >= b'A' && b <= b'Z') || (b >= b'0' && b <= b'9') || b == b'_'),
))]
pub(super) const fn is_ident_cont(b: u8) -> bool {
    (b >= b'a' && b <= b'z') || (b >= b'A' && b <= b'Z') || (b >= b'0' && b <= b'9') || b == b'_'
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (b >= b'0' && b <= b'9'),
))]
pub(super) const fn is_ascii_digit(b: u8) -> bool {
    b >= b'0' && b <= b'9'
}

/// Skip ASCII whitespace, `//` line comments, and `/* ... */` block comments starting at `pos`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        pos <= src.len(),
    ensures
        pos <= r <= src.len(),
))]
pub fn glsl_skip_ws_and_comments(src: &[u8], pos: usize) -> usize {
    let n = src.len();
    let mut i = pos;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                pos <= i <= n,
                n == src.len(),
            ]);
            verus_builtin::decreases(n - i);
        });
        let b = src[i];
        if is_glsl_ws(b) {
            i += 1;
        } else if b == b'/' && i + 1 < n && src[i + 1] == b'/' {
            #[cfg(verus_keep_ghost)]
            let start_i = i;
            i += 2;
            while i < n && src[i] != b'\n' {
                #[cfg(verus_keep_ghost)]
                verus_builtin_macros::verus_proof_expr!({
                    verus_builtin::invariant([
                        pos <= start_i,
                        start_i + 2 <= i <= n,
                        n == src.len(),
                    ]);
                    verus_builtin::decreases(n - i);
                });
                i += 1;
            }
        } else if b == b'/' && n - i >= 2 && src[i + 1] == b'*' {
            #[cfg(verus_keep_ghost)]
            let start_i = i;
            i += 2;
            while n - i >= 2 && !(src[i] == b'*' && src[i + 1] == b'/') {
                #[cfg(verus_keep_ghost)]
                verus_builtin_macros::verus_proof_expr!({
                    verus_builtin::invariant([
                        pos <= start_i,
                        start_i + 2 <= i <= n,
                        n == src.len(),
                    ]);
                    verus_builtin::decreases(n - i);
                });
                i += 1;
            }
            if n - i >= 2 {
                i += 2;
            } else {
                i = n;
            }
        } else {
            break;
        }
    }
    i
}

/// Blank all GLSL `//` and `/* ... */` comments to ASCII spaces while preserving newlines and length.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
    ensures
        out@.len() == src@.len(),
        forall|k: int| 0 <= k < src@.len() ==> (src@[k] == b'\n' ==> out@[k] == b'\n'),
))]
pub fn glsl_mask_comments(src: &[u8]) -> Vec<u8> {
    let n = src.len();
    let mut out: Vec<u8> = Vec::with_capacity(n);
    let mut k: usize = 0;
    while k < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                k <= n,
                n == src.len(),
                out@.len() == k as int,
                forall|j: int| 0 <= j < k as int ==> out@[j] == src@[j],
            ]);
            verus_builtin::decreases(n - k);
        });
        out.push(src[k]);
        k += 1;
    }

    let mut i: usize = 0;
    while n - i >= 2 {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n == src.len(),
                out@.len() == n as int,
                forall|j: int| 0 <= j < n as int ==> (src@[j] == b'\n' ==> out@[j] == b'\n'),
            ]);
            verus_builtin::decreases(n - i);
        });
        if out[i] == b'/' && out[i + 1] == b'/' {
            #[cfg(verus_keep_ghost)]
            let start_i = i;
            out[i] = b' ';
            out[i + 1] = b' ';
            i += 2;
            while i < n && out[i] != b'\n' {
                #[cfg(verus_keep_ghost)]
                verus_builtin_macros::verus_proof_expr!({
                    verus_builtin::invariant([
                        start_i + 2 <= i <= n,
                        n == src.len(),
                        out@.len() == n as int,
                        forall|j: int| 0 <= j < n as int ==> (src@[j] == b'\n' ==> out@[j] == b'\n'),
                    ]);
                    verus_builtin::decreases(n - i);
                });
                out[i] = b' ';
                i += 1;
            }
            if i < n {
                i += 1;
            }
        } else if out[i] == b'/' && out[i + 1] == b'*' {
            #[cfg(verus_keep_ghost)]
            let start_i = i;
            out[i] = b' ';
            out[i + 1] = b' ';
            i += 2;
            while n - i >= 2 && !(out[i] == b'*' && out[i + 1] == b'/') {
                #[cfg(verus_keep_ghost)]
                verus_builtin_macros::verus_proof_expr!({
                    verus_builtin::invariant([
                        start_i + 2 <= i <= n,
                        n == src.len(),
                        out@.len() == n as int,
                        forall|j: int| 0 <= j < n as int ==> (src@[j] == b'\n' ==> out@[j] == b'\n'),
                    ]);
                    verus_builtin::decreases(n - i);
                });
                if out[i] != b'\n' {
                    out[i] = b' ';
                }
                i += 1;
            }
            if n - i >= 2 {
                out[i] = b' ';
                out[i + 1] = b' ';
                i += 2;
            } else {
                if i < n && out[i] != b'\n' {
                    out[i] = b' ';
                }
                i = n;
            }
        } else {
            i += 1;
        }
    }
    out
}

/// Lex an ASCII identifier `[A-Za-z_][A-Za-z0-9_]*` starting at `pos`; returns end index (`pos` if none).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        pos <= src.len(),
    ensures
        pos <= r <= src.len(),
))]
pub fn glsl_lex_ident(src: &[u8], pos: usize) -> usize {
    let n = src.len();
    if pos >= n || !is_ident_start(src[pos]) {
        return pos;
    }
    let mut i = pos + 1;
    while i < n && is_ident_cont(src[i]) {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                pos < i <= n,
                n == src.len(),
            ]);
            verus_builtin::decreases(n - i);
        });
        i += 1;
    }
    i
}

/// Lex an unsigned decimal integer `[0-9]+` fitting in `u32` starting at `pos`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        pos <= src.len(),
    ensures
        r.is_some() ==> pos < r.unwrap().1 <= src.len(),
))]
pub fn glsl_lex_uint(src: &[u8], pos: usize) -> Option<(u32, usize)> {
    let n = src.len();
    if pos >= n || !is_ascii_digit(src[pos]) {
        return None;
    }
    let mut i = pos;
    let mut acc: u64 = 0;
    while i < n && is_ascii_digit(src[i]) {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                pos <= i <= n,
                n == src.len(),
                acc <= u32::MAX as u64,
            ]);
            verus_builtin::decreases(n - i);
        });
        let d = (src[i] - b'0') as u64;
        let next = acc * 10 + d;
        if next > u32::MAX as u64 {
            return None;
        }
        acc = next;
        i += 1;
    }
    Some((acc as u32, i))
}

/// Find the matching closing delimiter (`close_ch`) for `open_ch` starting at `open`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        open <= src.len(),
    ensures
        r.is_some() ==> open <= r.unwrap() < src.len(),
))]
pub fn glsl_find_close_delim(src: &[u8], open: usize, open_ch: u8, close_ch: u8) -> Option<usize> {
    let n = src.len();
    let mut depth: usize = 0;
    let mut i = open;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                open <= i <= n,
                n == src.len(),
                depth <= i - open,
            ]);
            verus_builtin::decreases(n - i);
        });
        let c = src[i];
        if c == open_ch {
            depth += 1;
        } else if c == close_ch && depth > 0 {
            depth -= 1;
            if depth == 0 {
                return Some(i);
            }
        }
        i += 1;
    }
    None
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        start <= end <= buf.len(),
    ensures
        r ==> (end - start == lit.len()),
))]
fn range_eq_lit(buf: &[u8], start: usize, end: usize, lit: &[u8]) -> bool {
    let len = end - start;
    if len != lit.len() {
        return false;
    }
    let mut i: usize = 0;
    while i < len {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= len,
                len == end - start,
                start <= end <= buf.len(),
                len == lit.len(),
            ]);
            verus_builtin::decreases(len - i);
        });
        if buf[start + i] != lit[i] {
            return false;
        }
        i += 1;
    }
    true
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        pos <= end <= buf.len(),
    ensures
        r ==> pos + lit.len() <= end,
))]
fn range_starts_with(buf: &[u8], pos: usize, end: usize, lit: &[u8]) -> bool {
    let rem = end - pos;
    if rem < lit.len() {
        return false;
    }
    range_eq_lit(buf, pos, pos + lit.len(), lit)
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        start <= end <= buf.len(),
))]
fn range_all_ident_cont(buf: &[u8], start: usize, end: usize) -> bool {
    let mut i = start;
    while i < end {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                start <= i <= end <= buf.len(),
            ]);
            verus_builtin::decreases(end - i);
        });
        if !is_ident_cont(buf[i]) {
            return false;
        }
        i += 1;
    }
    true
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        start <= end <= buf.len(),
    ensures
        start >= end ==> !r,
))]
fn range_is_opaque_type(buf: &[u8], start: usize, end: usize) -> bool {
    if start >= end {
        return false;
    }
    let direct = (range_starts_with(buf, start, end, b"sampler") && range_all_ident_cont(buf, start + 7, end))
        || (range_starts_with(buf, start, end, b"image") && range_all_ident_cont(buf, start + 5, end))
        || (range_starts_with(buf, start, end, b"texture") && range_all_ident_cont(buf, start + 7, end));
    if direct {
        return true;
    }
    let b0 = buf[start];
    if (b0 == b'i' || b0 == b'u') && start + 1 < end {
        let p = start + 1;
        return (range_starts_with(buf, p, end, b"sampler") && range_all_ident_cont(buf, p + 7, end))
            || (range_starts_with(buf, p, end, b"image") && range_all_ident_cont(buf, p + 5, end))
            || (range_starts_with(buf, p, end, b"texture") && range_all_ident_cont(buf, p + 7, end));
    }
    false
}

/// True iff `ty` matches GLSL opaque types `^[iu]?(sampler|image|texture)\w*$`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        ty@.len() == 0 ==> !r,
))]
pub fn glsl_is_opaque_type(ty: &[u8]) -> bool {
    range_is_opaque_type(ty, 0, ty.len())
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        start <= end <= buf.len(),
    ensures
        r == BIND_SAMPLED || r == BIND_STORAGE_IMAGE,
))]
fn range_opaque_bind_kind(buf: &[u8], start: usize, end: usize) -> u8 {
    let mut i = start;
    while end - i >= 5 {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                start <= i <= end <= buf.len(),
            ]);
            verus_builtin::decreases(end - i);
        });
        if buf[i] == b'i'
            && buf[i + 1] == b'm'
            && buf[i + 2] == b'a'
            && buf[i + 3] == b'g'
            && buf[i + 4] == b'e'
        {
            return BIND_STORAGE_IMAGE;
        }
        i += 1;
    }
    BIND_SAMPLED
}

/// Bind kind for an opaque GLSL type: `BIND_STORAGE_IMAGE` if it contains `"image"`, else `BIND_SAMPLED`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == BIND_SAMPLED || r == BIND_STORAGE_IMAGE,
))]
pub fn glsl_opaque_bind_kind(ty: &[u8]) -> u8 {
    range_opaque_bind_kind(ty, 0, ty.len())
}

/// True iff `ty` matches GLSL built-in scalar, vector, or matrix types.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        ty@.len() < 3 ==> !r,
))]
pub fn glsl_is_builtin_type(ty: &[u8]) -> bool {
    let n = ty.len();
    if range_eq_lit(ty, 0, n, b"bool")
        || range_eq_lit(ty, 0, n, b"int")
        || range_eq_lit(ty, 0, n, b"uint")
        || range_eq_lit(ty, 0, n, b"float")
        || range_eq_lit(ty, 0, n, b"double")
    {
        return true;
    }
    if n == 4 && ty[0] == b'v' && ty[1] == b'e' && ty[2] == b'c' && ty[3] >= b'2' && ty[3] <= b'4' {
        return true;
    }
    if n == 5
        && (ty[0] == b'b' || ty[0] == b'i' || ty[0] == b'u' || ty[0] == b'd')
        && ty[1] == b'v'
        && ty[2] == b'e'
        && ty[3] == b'c'
        && ty[4] >= b'2'
        && ty[4] <= b'4'
    {
        return true;
    }
    if n >= 4 && n <= 7 {
        let m0: usize = if ty[0] == b'd' { 1 } else { 0 };
        if n >= m0 + 4
            && ty[m0] == b'm'
            && ty[m0 + 1] == b'a'
            && ty[m0 + 2] == b't'
            && ty[m0 + 3] >= b'2'
            && ty[m0 + 3] <= b'4'
        {
            if n == m0 + 4 {
                return true;
            }
            if n == m0 + 6 && ty[m0 + 4] == b'x' && ty[m0 + 5] >= b'2' && ty[m0 + 5] <= b'4' {
                return true;
            }
        }
    }
    false
}

/// True iff uniform type `ty` belongs in the loose uniform block (`!opaque && != "atomic_uint"`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        true,
))]
pub fn glsl_is_loose_type(ty: &[u8]) -> bool {
    !glsl_is_opaque_type(ty) && !range_eq_lit(ty, 0, ty.len(), b"atomic_uint")
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        start <= end <= buf.len(),
))]
pub(super) fn is_decl_lead_qual(buf: &[u8], start: usize, end: usize) -> bool {
    range_eq_lit(buf, start, end, b"flat")
        || range_eq_lit(buf, start, end, b"smooth")
        || range_eq_lit(buf, start, end, b"noperspective")
        || range_eq_lit(buf, start, end, b"invariant")
        || range_eq_lit(buf, start, end, b"centroid")
        || range_eq_lit(buf, start, end, b"sample")
        || range_eq_lit(buf, start, end, b"precise")
        || range_eq_lit(buf, start, end, b"highp")
        || range_eq_lit(buf, start, end, b"mediump")
        || range_eq_lit(buf, start, end, b"lowp")
        || range_eq_lit(buf, start, end, b"readonly")
        || range_eq_lit(buf, start, end, b"writeonly")
        || range_eq_lit(buf, start, end, b"coherent")
        || range_eq_lit(buf, start, end, b"volatile")
        || range_eq_lit(buf, start, end, b"restrict")
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        start <= end <= buf.len(),
))]
pub(super) fn range_starts_decl(buf: &[u8], start: usize, end: usize) -> bool {
    let mut sp = start;
    while sp < end
        && ((buf[sp] >= b'a' && buf[sp] <= b'z')
            || (buf[sp] >= b'A' && buf[sp] <= b'Z')
            || buf[sp] == b'_')
    {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                start <= sp <= end <= buf.len(),
            ]);
            verus_builtin::decreases(end - sp);
        });
        sp += 1;
    }
    range_eq_lit(buf, start, sp, b"layout")
        || range_eq_lit(buf, start, sp, b"uniform")
        || range_eq_lit(buf, start, sp, b"in")
        || range_eq_lit(buf, start, sp, b"out")
        || range_eq_lit(buf, start, sp, b"buffer")
        || range_eq_lit(buf, start, sp, b"flat")
        || range_eq_lit(buf, start, sp, b"smooth")
        || range_eq_lit(buf, start, sp, b"noperspective")
        || range_eq_lit(buf, start, sp, b"centroid")
        || range_eq_lit(buf, start, sp, b"sample")
        || range_eq_lit(buf, start, sp, b"readonly")
        || range_eq_lit(buf, start, sp, b"writeonly")
        || range_eq_lit(buf, start, sp, b"coherent")
        || range_eq_lit(buf, start, sp, b"volatile")
        || range_eq_lit(buf, start, sp, b"restrict")
        || range_eq_lit(buf, start, sp, b"highp")
        || range_eq_lit(buf, start, sp, b"mediump")
        || range_eq_lit(buf, start, sp, b"lowp")
}

/// Extract a literal `u32` qualifier value `\b<key>\s*=\s*(\w+)` inside `buf[start..end]`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        start <= end <= buf.len(),
        key.len() > 0,
))]
fn find_layout_qual_u32(buf: &[u8], start: usize, end: usize, key: &[u8]) -> Option<u32> {
    let klen = key.len();
    let mut i = start;
    while end - i >= klen {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                start <= i <= end <= buf.len(),
                klen == key.len(),
                klen > 0,
            ]);
            verus_builtin::decreases(end - i);
        });
        let prev_ok = i == start || !is_ident_cont(buf[i - 1]);
        let next_pos = i + klen;
        let next_ok = next_pos == end || !is_ident_cont(buf[next_pos]);
        if prev_ok && next_ok && range_eq_lit(buf, i, next_pos, key) {
            let mut j = next_pos;
            while j < end && is_glsl_ws(buf[j]) {
                #[cfg(verus_keep_ghost)]
                verus_builtin_macros::verus_proof_expr!({
                    verus_builtin::invariant([
                        next_pos <= j <= end <= buf.len(),
                    ]);
                    verus_builtin::decreases(end - j);
                });
                j += 1;
            }
            if j < end && buf[j] == b'=' {
                j += 1;
                while j < end && is_glsl_ws(buf[j]) {
                    #[cfg(verus_keep_ghost)]
                    verus_builtin_macros::verus_proof_expr!({
                        verus_builtin::invariant([
                            next_pos <= j <= end <= buf.len(),
                        ]);
                        verus_builtin::decreases(end - j);
                    });
                    j += 1;
                }
                let val_start = j;
                while j < end && is_ident_cont(buf[j]) {
                    #[cfg(verus_keep_ghost)]
                    verus_builtin_macros::verus_proof_expr!({
                        verus_builtin::invariant([
                            val_start <= j <= end <= buf.len(),
                        ]);
                        verus_builtin::decreases(end - j);
                    });
                    j += 1;
                }
                if j > val_start {
                    match glsl_lex_uint(buf, val_start) {
                        Some((v, v_end)) if v_end == j => return Some(v),
                        _ => return None,
                    }
                }
            }
        }
        i += 1;
    }
    None
}

/// First file-scope non-preprocessor line outside `#if..#endif` conditionals (`VkGlsl.BodyStart`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <= src@.len(),
))]
pub fn glsl_body_start(src: &[u8]) -> usize {
    let mask = glsl_mask_comments(src);
    let n = mask.len();
    let mut depth: i32 = 0;
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n == mask@.len(),
                n == src@.len(),
            ]);
            verus_builtin::decreases(n - i);
        });
        let mut eol = i;
        while eol < n && mask[eol] != b'\n' {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    i <= eol <= n,
                    n == mask@.len(),
                ]);
                verus_builtin::decreases(n - eol);
            });
            eol += 1;
        }
        let mut ts = i;
        while ts < eol && is_glsl_ws(mask[ts]) {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    i <= ts <= eol <= n,
                    n == mask@.len(),
                ]);
                verus_builtin::decreases(eol - ts);
            });
            ts += 1;
        }
        if ts < eol && mask[ts] == b'#' {
            let mut d = ts + 1;
            while d < eol && is_glsl_ws(mask[d]) {
                #[cfg(verus_keep_ghost)]
                verus_builtin_macros::verus_proof_expr!({
                    verus_builtin::invariant([
                        ts < d <= eol <= n,
                        n == mask@.len(),
                    ]);
                    verus_builtin::decreases(eol - d);
                });
                d += 1;
            }
            if range_starts_with(mask.as_slice(), d, eol, b"if") {
                if depth < i32::MAX {
                    depth += 1;
                }
            } else if range_starts_with(mask.as_slice(), d, eol, b"endif") {
                if depth > i32::MIN {
                    depth -= 1;
                }
            }
        } else if ts < eol && depth == 0 {
            return i;
        }
        i = if eol < n { eol + 1 } else { n };
    }
    n
}

/// Scan every file-scope opaque (`sampler*`, `image*`, `texture*`) uniform declaration in `src`,
/// matching `VkGlsl.Opaques`: handles single-line & block comments, doubled spaces, leading/trailing
/// qualifiers, multiple declarators on one line, array types, and `layout(set = S, binding = N)`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
    ensures
        forall|k: int| 0 <= k < out@.len() ==> glsl_opaque_span_wf(&out@[k], src@.len() as int),
))]
pub fn glsl_scan_opaques(src: &[u8]) -> Vec<GlslOpaqueSpan> {
    let mut out: Vec<GlslOpaqueSpan> = Vec::new();
    let n = src.len();
    if n > i32::MAX as usize {
        return out;
    }
    let mask = glsl_mask_comments(src);
    let m = mask.as_slice();
    let mut brace: i32 = 0;
    let mut paren: i32 = 0;
    let mut i: usize = 0;

    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n == src@.len(),
                n == mask@.len(),
                m.len() == n,
                n <= i32::MAX as usize,
                forall|k: int| 0 <= k < out@.len() ==> glsl_opaque_span_wf(&out@[k], n as int),
            ]);
            verus_builtin::decreases(n - i);
        });
        let mut eol = i;
        while eol < n && m[eol] != b'\n' {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    i <= eol <= n,
                    n == m.len(),
                ]);
                verus_builtin::decreases(n - eol);
            });
            eol += 1;
        }
        let mut ts = i;
        while ts < eol && is_glsl_ws(m[ts]) {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    i <= ts <= eol <= n,
                    n == m.len(),
                ]);
                verus_builtin::decreases(eol - ts);
            });
            ts += 1;
        }
        if ts < eol && m[ts] == b'#' {
            i = if eol < n { eol + 1 } else { n };
            continue;
        }
        let mut jumped = false;
        let mut next_i = if eol < n { eol + 1 } else { n };

        if brace == 0 && paren == 0 && range_starts_decl(m, ts, eol) {
            let mut term = i;
            while term < n && m[term] != b';' && m[term] != b'{' {
                #[cfg(verus_keep_ghost)]
                verus_builtin_macros::verus_proof_expr!({
                    verus_builtin::invariant([
                        i <= term <= n,
                        n == m.len(),
                    ]);
                    verus_builtin::decreases(n - term);
                });
                term += 1;
            }
            if term < n && term > 0 {
                if m[term] == b';' {
                    parse_opaque_stmt_into(m, i, term, &mut out);
                    if term > eol {
                        let mut nl = term;
                        while nl < n && m[nl] != b'\n' {
                            #[cfg(verus_keep_ghost)]
                            verus_builtin_macros::verus_proof_expr!({
                                verus_builtin::invariant([
                                    i <= eol < term <= nl <= n,
                                    n == m.len(),
                                ]);
                                verus_builtin::decreases(n - nl);
                            });
                            nl += 1;
                        }
                        next_i = if nl < n { nl + 1 } else { n };
                        jumped = true;
                    }
                } else {
                    // Block statement '{': skip past matching '}' and trailing ';'.
                    if let Some(close) = glsl_find_close_delim(m, term, b'{', b'}') {
                        let mut semi = close;
                        while semi < n && m[semi] != b';' {
                            #[cfg(verus_keep_ghost)]
                            verus_builtin_macros::verus_proof_expr!({
                                verus_builtin::invariant([
                                    i <= term <= close <= semi <= n,
                                    n == m.len(),
                                ]);
                                verus_builtin::decreases(n - semi);
                            });
                            semi += 1;
                        }
                        if semi < n && semi > 0 {
                            let mut nl = semi;
                            while nl < n && m[nl] != b'\n' {
                                #[cfg(verus_keep_ghost)]
                                verus_builtin_macros::verus_proof_expr!({
                                    verus_builtin::invariant([
                                        i <= semi <= nl <= n,
                                        n == m.len(),
                                    ]);
                                    verus_builtin::decreases(n - nl);
                                });
                                nl += 1;
                            }
                            next_i = if nl < n { nl + 1 } else { n };
                            jumped = true;
                        }
                    }
                }
            }
        }

        if !jumped {
            let mut p = i;
            while p < eol {
                #[cfg(verus_keep_ghost)]
                verus_builtin_macros::verus_proof_expr!({
                    verus_builtin::invariant([
                        i <= p <= eol <= n,
                        n == m.len(),
                    ]);
                    verus_builtin::decreases(eol - p);
                });
                let c = m[p];
                if c == b'{' && brace < i32::MAX {
                    brace += 1;
                } else if c == b'}' && brace > i32::MIN {
                    brace -= 1;
                } else if c == b'(' && paren < i32::MAX {
                    paren += 1;
                } else if c == b')' && paren > i32::MIN {
                    paren -= 1;
                }
                p += 1;
            }
        }
        i = next_i;
    }

    out
}

/// Parse one `;`-terminated masked statement `m[stmt_start..stmt_end]` and push any opaque
/// declarators into `out`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    requires
        stmt_start <= stmt_end <= m.len(),
        m.len() <= i32::MAX as usize,
        forall|k: int| 0 <= k < old(out)@.len() ==> glsl_opaque_span_wf(&old(out)@[k], m@.len() as int),
    ensures
        forall|k: int| 0 <= k < final(out)@.len() ==> glsl_opaque_span_wf(&final(out)@[k], m@.len() as int),
))]
fn parse_opaque_stmt_into(
    m: &[u8],
    stmt_start: usize,
    stmt_end: usize,
    out: &mut Vec<GlslOpaqueSpan>,
) {
    let mut p = stmt_start;
    while p < stmt_end && is_glsl_ws(m[p]) {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([stmt_start <= p <= stmt_end <= m.len()]);
            verus_builtin::decreases(stmt_end - p);
        });
        p += 1;
    }

    // Optional `layout(...)`
    let mut lq_start: usize = 0;
    let mut lq_end: usize = 0;
    let mut has_layout = false;
    if range_starts_with(m, p, stmt_end, b"layout") {
        let mut q = p + 6;
        while q < stmt_end && is_glsl_ws(m[q]) {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([p + 6 <= q <= stmt_end <= m.len()]);
                verus_builtin::decreases(stmt_end - q);
            });
            q += 1;
        }
        if q < stmt_end && m[q] == b'(' {
            let mut r = q + 1;
            while r < stmt_end && m[r] != b'(' && m[r] != b')' {
                #[cfg(verus_keep_ghost)]
                verus_builtin_macros::verus_proof_expr!({
                    verus_builtin::invariant([q + 1 <= r <= stmt_end <= m.len()]);
                    verus_builtin::decreases(stmt_end - r);
                });
                r += 1;
            }
            if r < stmt_end && m[r] == b')' {
                lq_start = q + 1;
                lq_end = r;
                has_layout = true;
                p = r + 1;
                while p < stmt_end && is_glsl_ws(m[p]) {
                    #[cfg(verus_keep_ghost)]
                    verus_builtin_macros::verus_proof_expr!({
                        verus_builtin::invariant([r + 1 <= p <= stmt_end <= m.len()]);
                        verus_builtin::decreases(stmt_end - p);
                    });
                    p += 1;
                }
            } else {
                return;
            }
        }
    }

    // Optional qualifiers before storage keyword
    while p < stmt_end {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([stmt_start <= p <= stmt_end <= m.len()]);
            verus_builtin::decreases(stmt_end - p);
        });
        let p0 = p;
        let w_end = glsl_lex_ident(m, p);
        if w_end <= p0 || w_end >= stmt_end || !is_glsl_ws(m[w_end]) {
            break;
        }
        if !is_decl_lead_qual(m, p0, w_end) {
            break;
        }
        p = w_end;
        while p < stmt_end && is_glsl_ws(m[p]) {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([stmt_start <= p0 < w_end <= p <= stmt_end <= m.len()]);
                verus_builtin::decreases(stmt_end - p);
            });
            p += 1;
        }
    }

    // Storage keyword must be `uniform`
    let st_end = glsl_lex_ident(m, p);
    if st_end <= p || st_end > stmt_end || !range_eq_lit(m, p, st_end, b"uniform") {
        return;
    }
    p = st_end;
    if p < stmt_end && is_ident_cont(m[p]) {
        return;
    }

    // Skip whitespace and any post-storage lead qualifiers (`uniform readonly image2D ...`)
    while p < stmt_end && is_glsl_ws(m[p]) {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([st_end <= p <= stmt_end <= m.len()]);
            verus_builtin::decreases(stmt_end - p);
        });
        p += 1;
    }
    while p < stmt_end {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([st_end <= p <= stmt_end <= m.len()]);
            verus_builtin::decreases(stmt_end - p);
        });
        let p0 = p;
        let w_end = glsl_lex_ident(m, p);
        if w_end <= p0 || w_end >= stmt_end || !is_glsl_ws(m[w_end]) {
            break;
        }
        if !is_decl_lead_qual(m, p0, w_end) {
            break;
        }
        p = w_end;
        while p < stmt_end && is_glsl_ws(m[p]) {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([st_end <= p0 < w_end <= p <= stmt_end <= m.len()]);
                verus_builtin::decreases(stmt_end - p);
            });
            p += 1;
        }
    }

    // Type token
    let ty_start = p;
    let mut ty_end = p;
    while ty_end < stmt_end && is_ident_cont(m[ty_end]) {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([ty_start <= ty_end <= stmt_end <= m.len()]);
            verus_builtin::decreases(stmt_end - ty_end);
        });
        ty_end += 1;
    }
    if ty_end <= ty_start || !range_is_opaque_type(m, ty_start, ty_end) {
        return;
    }
    let kind = range_opaque_bind_kind(m, ty_start, ty_end);

    let (has_binding, binding) = if has_layout {
        match find_layout_qual_u32(m, lq_start, lq_end, b"binding") {
            Some(v) => (1u8, v),
            None => (0u8, 0u32),
        }
    } else {
        (0u8, 0u32)
    };
    let (has_set, set) = if has_layout {
        match find_layout_qual_u32(m, lq_start, lq_end, b"set") {
            Some(v) => (1u8, v),
            None => (0u8, 0u32),
        }
    } else {
        (0u8, 0u32)
    };

    // Split remaining declarator list on top-level commas (outside `()` and `[]`)
    let mut part_start = ty_end;
    let mut cursor = ty_end;
    let mut depth: usize = 0;
    let mut staged: Vec<GlslOpaqueSpan> = Vec::new();
    let mut all_valid = true;

    while cursor <= stmt_end {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                ty_start < ty_end <= part_start <= cursor <= stmt_end <= m.len(),
                m.len() <= i32::MAX as usize,
                kind == BIND_SAMPLED || kind == BIND_STORAGE_IMAGE,
                forall|k: int| 0 <= k < staged@.len() ==> glsl_opaque_span_wf(&staged@[k], m@.len() as int),
            ]);
            verus_builtin::decreases((stmt_end as int) + 1 - (cursor as int));
        });
        let at_end = cursor == stmt_end;
        let is_split = at_end || (m[cursor] == b',' && depth == 0);
        if is_split {
            let mut dp = part_start;
            while dp < cursor && is_glsl_ws(m[dp]) {
                #[cfg(verus_keep_ghost)]
                verus_builtin_macros::verus_proof_expr!({
                    verus_builtin::invariant([part_start <= dp <= cursor <= stmt_end <= m.len()]);
                    verus_builtin::decreases(cursor - dp);
                });
                dp += 1;
            }
            let name_start = dp;
            while dp < cursor && is_ident_cont(m[dp]) {
                #[cfg(verus_keep_ghost)]
                verus_builtin_macros::verus_proof_expr!({
                    verus_builtin::invariant([name_start <= dp <= cursor <= stmt_end <= m.len()]);
                    verus_builtin::decreases(cursor - dp);
                });
                dp += 1;
            }
            let name_end = dp;
            if name_end <= name_start {
                all_valid = false;
                break;
            }
            while dp < cursor && is_glsl_ws(m[dp]) {
                #[cfg(verus_keep_ghost)]
                verus_builtin_macros::verus_proof_expr!({
                    verus_builtin::invariant([name_end <= dp <= cursor <= stmt_end <= m.len()]);
                    verus_builtin::decreases(cursor - dp);
                });
                dp += 1;
            }
            let mut array_len: i32 = -1;
            if dp < cursor && m[dp] == b'[' {
                dp += 1;
                let mut inner_s = dp;
                while inner_s < cursor && is_glsl_ws(m[inner_s]) {
                    #[cfg(verus_keep_ghost)]
                    verus_builtin_macros::verus_proof_expr!({
                        verus_builtin::invariant([dp <= inner_s <= cursor <= stmt_end <= m.len()]);
                        verus_builtin::decreases(cursor - inner_s);
                    });
                    inner_s += 1;
                }
                while dp < cursor && m[dp] != b']' {
                    #[cfg(verus_keep_ghost)]
                    verus_builtin_macros::verus_proof_expr!({
                        verus_builtin::invariant([part_start <= dp <= cursor <= stmt_end <= m.len()]);
                        verus_builtin::decreases(cursor - dp);
                    });
                    dp += 1;
                }
                if dp >= cursor {
                    all_valid = false;
                    break;
                }
                let arr_close = dp;
                if let Some((v, ve)) = glsl_lex_uint(m, inner_s) {
                    if ve <= arr_close && v <= i32::MAX as u32 {
                        let mut tail = ve;
                        while tail < arr_close && is_glsl_ws(m[tail]) {
                            #[cfg(verus_keep_ghost)]
                            verus_builtin_macros::verus_proof_expr!({
                                verus_builtin::invariant([ve <= tail <= arr_close <= cursor <= stmt_end <= m.len()]);
                                verus_builtin::decreases(arr_close - tail);
                            });
                            tail += 1;
                        }
                        if tail == arr_close {
                            array_len = v as i32;
                        }
                    }
                }
                dp = arr_close + 1;
                while dp < cursor && is_glsl_ws(m[dp]) {
                    #[cfg(verus_keep_ghost)]
                    verus_builtin_macros::verus_proof_expr!({
                        verus_builtin::invariant([arr_close < dp <= cursor <= stmt_end <= m.len()]);
                        verus_builtin::decreases(cursor - dp);
                    });
                    dp += 1;
                }
            }
            if dp < cursor {
                if m[dp] == b'=' {
                    dp += 1;
                    while dp < cursor && is_glsl_ws(m[dp]) {
                        #[cfg(verus_keep_ghost)]
                        verus_builtin_macros::verus_proof_expr!({
                            verus_builtin::invariant([part_start <= dp <= cursor <= stmt_end <= m.len()]);
                            verus_builtin::decreases(cursor - dp);
                        });
                        dp += 1;
                    }
                    if dp >= cursor {
                        all_valid = false;
                        break;
                    }
                } else {
                    all_valid = false;
                    break;
                }
            }
            staged.push(GlslOpaqueSpan {
                type_start: ty_start as u32,
                type_len: (ty_end - ty_start) as u32,
                name_start: name_start as u32,
                name_len: (name_end - name_start) as u32,
                set,
                binding,
                array_len,
                has_set,
                has_binding,
                bind_kind: kind,
                _pad: 0,
            });
            if at_end {
                break;
            }
            cursor += 1;
            part_start = cursor;
        } else {
            let c = m[cursor];
            if (c == b'(' || c == b'[') && depth < usize::MAX {
                depth += 1;
            } else if (c == b')' || c == b']') && depth > 0 {
                depth -= 1;
            }
            cursor += 1;
        }
    }

    if all_valid && !staged.is_empty() {
        let mut s_idx: usize = 0;
        let slen = staged.len();
        while s_idx < slen {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    s_idx <= slen,
                    slen == staged@.len(),
                    forall|k: int| 0 <= k < slen as int ==> glsl_opaque_span_wf(&staged@[k], m@.len() as int),
                    forall|k: int| 0 <= k < out@.len() ==> glsl_opaque_span_wf(&out@[k], m@.len() as int),
                ]);
                verus_builtin::decreases(slen - s_idx);
            });
            out.push(staged[s_idx]);
            s_idx += 1;
        }
    }
}
