#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

use super::types::*;

// ===========================================================================
// 1. MdlTokens (`managed/Alloy/Mdl/MdlTokens.cs`) -- Verus-verified
// ===========================================================================

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        at <= limit && limit <= s.len(),
    ensures
        r ==> limit - at >= 3,
))]
pub(super) fn icase_at_3(s: &[u8], at: usize, limit: usize, c0: u8, c1: u8, c2: u8) -> bool {
    limit - at >= 3
        && mdl_ascii_lower(s[at]) == c0
        && mdl_ascii_lower(s[at + 1]) == c1
        && mdl_ascii_lower(s[at + 2]) == c2
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        at <= limit && limit <= s.len(),
    ensures
        r ==> limit - at >= 4,
))]
pub(super) fn icase_at_4(s: &[u8], at: usize, limit: usize, c0: u8, c1: u8, c2: u8, c3: u8) -> bool {
    limit - at >= 4
        && mdl_ascii_lower(s[at]) == c0
        && mdl_ascii_lower(s[at + 1]) == c1
        && mdl_ascii_lower(s[at + 2]) == c2
        && mdl_ascii_lower(s[at + 3]) == c3
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        at <= limit && limit <= s.len(),
    ensures
        r ==> limit - at >= 5,
))]
pub(super) fn icase_at_5(s: &[u8], at: usize, limit: usize, c0: u8, c1: u8, c2: u8, c3: u8, c4: u8) -> bool {
    limit - at >= 5
        && mdl_ascii_lower(s[at]) == c0
        && mdl_ascii_lower(s[at + 1]) == c1
        && mdl_ascii_lower(s[at + 2]) == c2
        && mdl_ascii_lower(s[at + 3]) == c3
        && mdl_ascii_lower(s[at + 4]) == c4
}

/// Separators `firstword` stops on: NUL, tab, LF, CR, space.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == spec_is_sep(c),
))]
pub const fn mdl_is_sep(c: u8) -> bool {
    c == 0 || c == b'\t' || c == b'\n' || c == b'\r' || c == b' '
}

/// Whitespace `sscanf` skips before a conversion and `%s` stops on.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == spec_is_space(c),
))]
pub const fn mdl_is_space(c: u8) -> bool {
    c == b' ' || (c >= 0x09 && c <= 0x0d)
}

/// ASCII lowercase conversion (`'A'..='Z'` -> `'a'..='z'`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == spec_ascii_lower(c),
))]
pub const fn mdl_ascii_lower(c: u8) -> u8 {
    if c >= b'A' && c <= b'Z' {
        c + 32
    } else {
        c
    }
}

/// Length up to the first NUL byte, or `s.len()` when no NUL is present (`MdlTok.Cstr`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <= s.len(),
        forall|k: int| 0 <= k < r as int ==> s@[k] != 0u8,
        r < s.len() ==> s@[r as int] == 0u8,
))]
pub fn mdl_cstr_len(s: &[u8]) -> usize {
    let n = s.len();
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n == s.len(),
                forall|k: int| 0 <= k < i as int ==> s@[k] != 0u8,
            ]);
            verus_builtin::decreases(n - i);
        });
        if s[i] == 0 {
            return i;
        }
        i += 1;
    }
    n
}

/// Next line of `data` from `at`, trimmed as `dofile` trims it (`MdlTok.NextLine`).
/// Safe for arbitrary `at` (clamped at `data.len()`). Strictly advances `next_at` whenever `at < data.len()`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.next_at <= data.len(),
        at < data.len() ==> r.next_at > at,
        r.start <= r.end && r.end <= data.len(),
        r.dropped == 0 ==> (r.start < r.end && data@[r.start as int] != b'#'),
))]
pub fn mdl_next_line(data: &[u8], at: usize) -> MdlLineSpan {
    let n = data.len();
    if at >= n {
        return MdlLineSpan {
            start: n,
            end: n,
            next_at: n,
            dropped: 1,
            _pad: [0; 7],
        };
    }
    let mut start = at;
    let mut end = start;
    while end < n && data[end] != b'\n' && data[end] != b'\r' {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                at <= end && end <= n,
                n == data.len(),
                start == at,
            ]);
            verus_builtin::decreases(n - end);
        });
        end += 1;
    }
    let mut after = end;
    while after < n && data[after] == b'\r' {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                end <= after && after <= n,
                n == data.len(),
                after > end || after == end,
            ]);
            verus_builtin::decreases(n - after);
        });
        after += 1;
    }
    if after < n && data[after] == b'\n' {
        after += 1;
    }
    while start < end && (data[start] == b' ' || data[start] == b'\t') {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                at <= start && start <= end && end <= n,
                n == data.len(),
            ]);
            verus_builtin::decreases(end - start);
        });
        start += 1;
    }
    while end > start && mdl_is_space(data[end - 1]) {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                start <= end && end <= n,
                n == data.len(),
            ]);
            verus_builtin::decreases(end - start);
        });
        end -= 1;
    }
    if start >= end || data[start] == b'#' {
        MdlLineSpan {
            start: end,
            end,
            next_at: after,
            dropped: 1,
            _pad: [0; 7],
        }
    } else {
        MdlLineSpan {
            start,
            end,
            next_at: after,
            dropped: 0,
            _pad: [0; 7],
        }
    }
}

/// End index of the line's first word (`MdlTok.First`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <= line.len(),
        forall|k: int| 0 <= k < r as int ==> !spec_is_sep(line@[k]),
))]
pub fn mdl_first_word_end(line: &[u8]) -> usize {
    let n = line.len();
    let mut i: usize = 0;
    while i < n && !mdl_is_sep(line[i]) {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n == line.len(),
                forall|k: int| 0 <= k < i as int ==> !spec_is_sep(line@[k]),
            ]);
            verus_builtin::decreases(n - i);
        });
        i += 1;
    }
    i
}

/// Leading spaces and tabs skipped (`MdlAscii.Skip` / `MaterialExtraSlots.SkipBlanks`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <= s.len(),
))]
pub fn mdl_skip_blanks(s: &[u8]) -> usize {
    let n = s.len();
    let mut i: usize = 0;
    while i < n && (s[i] == b' ' || s[i] == b'\t') {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n == s.len(),
            ]);
            verus_builtin::decreases(n - i);
        });
        i += 1;
    }
    i
}

/// Case-insensitive ASCII equality (`MdlTok.Is` / `strcasecmp`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(eq =>
    ensures
        eq <==> (a.len() == b.len()
            && forall|k: int| 0 <= k < a.len() as int ==> spec_ascii_lower(a@[k]) == spec_ascii_lower(b@[k])),
))]
pub fn mdl_eq_ascii_icase(a: &[u8], b: &[u8]) -> bool {
    let n = a.len();
    if n != b.len() {
        return false;
    }
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n == a.len(),
                n == b.len(),
                forall|k: int| 0 <= k < i as int ==> spec_ascii_lower(a@[k]) == spec_ascii_lower(b@[k]),
            ]);
            verus_builtin::decreases(n - i);
        });
        if mdl_ascii_lower(a[i]) != mdl_ascii_lower(b[i]) {
            return false;
        }
        i += 1;
    }
    true
}

/// Exact case-sensitive prefix match (`MdlAscii.Starts`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        ok ==> prefix.len() <= s.len(),
        ok <==> (prefix.len() <= s.len()
            && forall|k: int| 0 <= k < prefix.len() as int ==> s@[k] == prefix@[k]),
))]
pub fn mdl_starts_with_exact(s: &[u8], prefix: &[u8]) -> bool {
    let plen = prefix.len();
    if s.len() < plen {
        return false;
    }
    let mut i: usize = 0;
    while i < plen {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= plen,
                plen == prefix.len(),
                plen <= s.len(),
                forall|k: int| 0 <= k < i as int ==> s@[k] == prefix@[k],
            ]);
            verus_builtin::decreases(plen - i);
        });
        if s[i] != prefix[i] {
            return false;
        }
        i += 1;
    }
    true
}

/// Exact case-sensitive equality (`MdlAscii.Eq`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        ok <==> (a.len() == b.len() && forall|k: int| 0 <= k < a.len() as int ==> a@[k] == b@[k]),
))]
pub fn mdl_eq_exact(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && mdl_starts_with_exact(a, b)
}

/// Scan one `%s` whitespace-delimited word from `s` starting at `at` (stopping at NUL).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.start <= r.end && r.end <= s.len(),
        r.found != 0 ==> (r.start < r.end && r.start >= at),
))]
pub fn mdl_scan_word(s: &[u8], at: usize) -> MdlWordSpan {
    let limit = mdl_cstr_len(s);
    if at >= limit {
        return MdlWordSpan {
            start: limit,
            end: limit,
            found: 0,
            _pad: [0; 7],
        };
    }
    let mut cur = at;
    while cur < limit && mdl_is_space(s[cur]) {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                at <= cur && cur <= limit && limit <= s.len(),
            ]);
            verus_builtin::decreases(limit - cur);
        });
        cur += 1;
    }
    let start = cur;
    while cur < limit && !mdl_is_space(s[cur]) {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                at <= start && start <= cur && cur <= limit && limit <= s.len(),
            ]);
            verus_builtin::decreases(limit - cur);
        });
        cur += 1;
    }
    if cur == start {
        MdlWordSpan {
            start: cur,
            end: cur,
            found: 0,
            _pad: [0; 7],
        }
    } else {
        MdlWordSpan {
            start,
            end: cur,
            found: 1,
            _pad: [0; 7],
        }
    }
}

/// 0-based whitespace-delimited word of `s` (NUL-bounded; negative `idx` returns not-found).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        idx < 0 ==> r.found == 0,
        r.start <= r.end && r.end <= s.len(),
        r.found != 0 ==> r.start < r.end,
))]
pub fn mdl_word_at(s: &[u8], idx: i32) -> MdlWordSpan {
    if idx < 0 {
        return MdlWordSpan {
            start: 0,
            end: 0,
            found: 0,
            _pad: [0; 7],
        };
    }
    let limit = mdl_cstr_len(s);
    let mut at: usize = 0;
    let mut rem: i32 = idx;
    while at < limit {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                idx >= 0,
                at <= limit && limit <= s.len(),
                rem >= 0,
            ]);
            verus_builtin::decreases(limit - at);
        });
        #[cfg(verus_keep_ghost)]
        let start_at = at;
        while at < limit && mdl_is_space(s[at]) {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    start_at <= at && at <= limit && limit <= s.len(),
                ]);
                verus_builtin::decreases(limit - at);
            });
            at += 1;
        }
        if at >= limit {
            break;
        }
        let start = at;
        at += 1;
        while at < limit && !mdl_is_space(s[at]) {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    start_at <= start && start < at && at <= limit && limit <= s.len(),
                ]);
                verus_builtin::decreases(limit - at);
            });
            at += 1;
        }
        if rem == 0 {
            return MdlWordSpan {
                start,
                end: at,
                found: 1,
                _pad: [0; 7],
            };
        }
        rem -= 1;
    }
    MdlWordSpan {
        start: 0,
        end: 0,
        found: 0,
        _pad: [0; 7],
    }
}

/// Count whitespace-separated words before the first NUL (`MdlTok.Words`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(count =>
    ensures
        count <= s.len(),
))]
pub fn mdl_count_words(s: &[u8]) -> usize {
    let limit = mdl_cstr_len(s);
    let mut at: usize = 0;
    let mut count: usize = 0;
    while at < limit {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                at <= limit && limit <= s.len(),
                count <= at,
            ]);
            verus_builtin::decreases(limit - at);
        });
        #[cfg(verus_keep_ghost)]
        let start_at = at;
        while at < limit && mdl_is_space(s[at]) {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    start_at <= at && at <= limit && limit <= s.len(),
                    count <= at,
                ]);
                verus_builtin::decreases(limit - at);
            });
            at += 1;
        }
        if at >= limit {
            break;
        }
        #[cfg(verus_keep_ghost)]
        let start = at;
        at += 1;
        while at < limit && !mdl_is_space(s[at]) {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    start_at <= start && start < at && at <= limit && limit <= s.len(),
                    count <= start,
                ]);
                verus_builtin::decreases(limit - at);
            });
            at += 1;
        }
        count += 1;
    }
    count
}

/// Scan one `%d` signed 32-bit integer at `at` (NUL-bounded, saturating on overflow to `i32::MIN`/`i32::MAX`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.next_at <= s.len(),
        r.matched == 0 ==> r.value == old_val,
        (at <= s.len() && r.matched != 0) ==> r.next_at > at,
))]
pub fn mdl_scan_int(s: &[u8], at: usize, old_val: i32) -> MdlIntScan {
    let limit = mdl_cstr_len(s);
    if at >= limit {
        return MdlIntScan {
            value: old_val,
            matched: 0,
            _pad: [0; 3],
            next_at: if at <= s.len() { at } else { s.len() },
        };
    }
    let mut i = at;
    while i < limit && mdl_is_space(s[i]) {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                at <= i && i <= limit && limit <= s.len(),
            ]);
            verus_builtin::decreases(limit - i);
        });
        i += 1;
    }
    let mut neg = false;
    if i < limit && (s[i] == b'+' || s[i] == b'-') {
        neg = s[i] == b'-';
        i += 1;
    }
    let digits_start = i;
    let mut acc: u64 = 0;
    let max_mag: u64 = if neg { 2_147_483_648u64 } else { 2_147_483_647u64 };
    while i < limit && s[i] >= b'0' && s[i] <= b'9' {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                at <= digits_start && digits_start <= i && i <= limit && limit <= s.len(),
                acc <= max_mag,
                max_mag <= 2_147_483_648u64,
            ]);
            verus_builtin::decreases(limit - i);
        });
        let d = (s[i] - b'0') as u64;
        if acc < max_mag {
            let next = acc * 10 + d;
            acc = if next > max_mag { max_mag } else { next };
        }
        i += 1;
    }
    if i == digits_start {
        return MdlIntScan {
            value: old_val,
            matched: 0,
            _pad: [0; 3],
            next_at: at,
        };
    }
    let value: i32 = if neg {
        if acc >= 2_147_483_648u64 {
            i32::MIN
        } else {
            -(acc as i32)
        }
    } else {
        acc as i32
    };
    MdlIntScan {
        value,
        matched: 1,
        _pad: [0; 3],
        next_at: i,
    }
}

/// `MdlTok.Int(s, old)`: `%d`, else case-insensitive `"true"` -> `1` / `"false"` -> `0`, else `old`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        s.len() == 0 ==> r == old_val,
))]
pub fn mdl_parse_int_or_bool(s: &[u8], old_val: i32) -> i32 {
    let sc = mdl_scan_int(s, 0, old_val);
    if sc.matched != 0 {
        return sc.value;
    }
    let w = mdl_word_at(s, 0);
    if w.found == 0 {
        return old_val;
    }
    let wlen = w.end - w.start;
    if wlen == 4 && icase_at_4(s, w.start, w.end, b't', b'r', b'u', b'e') {
        1
    } else if wlen == 5 && icase_at_5(s, w.start, w.end, b'f', b'a', b'l', b's', b'e') {
        0
    } else {
        old_val
    }
}

/// `MdlTok.Bool(s, old)`: strictly `"true"`, `"1"`, `"false"`, `"0"` (case-insensitive whole word).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        s.len() == 0 ==> r == old_val,
))]
pub fn mdl_parse_bool(s: &[u8], old_val: bool) -> bool {
    let w = mdl_word_at(s, 0);
    if w.found == 0 {
        return old_val;
    }
    let wlen = w.end - w.start;
    if (wlen == 4 && icase_at_4(s, w.start, w.end, b't', b'r', b'u', b'e'))
        || (wlen == 1 && s[w.start] == b'1')
    {
        true
    } else if (wlen == 5 && icase_at_5(s, w.start, w.end, b'f', b'a', b'l', b's', b'e'))
        || (wlen == 1 && s[w.start] == b'0')
    {
        false
    } else {
        old_val
    }
}

/// Longest `strtof`-compatible float prefix end from `at` (NUL-bounded, overflow-free `MdlTok.FloatEnd`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(end =>
    ensures
        end <= s.len(),
        at <= s.len() ==> (at <= end && end <= s.len()),
))]
pub fn mdl_float_prefix_end(s: &[u8], at: usize) -> usize {
    let limit = mdl_cstr_len(s);
    if at >= limit {
        return if at <= s.len() { at } else { s.len() };
    }
    let mut i = at;
    if i < limit && (s[i] == b'+' || s[i] == b'-') {
        i += 1;
    }
    if limit - i >= 8
        && icase_at_4(s, i, limit, b'i', b'n', b'f', b'i')
        && icase_at_4(s, i + 4, limit, b'n', b'i', b't', b'y')
    {
        return i + 8;
    }
    if icase_at_3(s, i, limit, b'i', b'n', b'f') {
        return i + 3;
    }
    if icase_at_3(s, i, limit, b'n', b'a', b'n') {
        return i + 3;
    }
    let mut int_digits: usize = 0;
    while i < limit && s[i] >= b'0' && s[i] <= b'9' {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                at <= i && i <= limit && limit <= s.len(),
                int_digits <= i - at,
            ]);
            verus_builtin::decreases(limit - i);
        });
        i += 1;
        int_digits += 1;
    }
    let mut frac_digits: usize = 0;
    if i < limit && s[i] == b'.' {
        let dot = i;
        i += 1;
        while i < limit && s[i] >= b'0' && s[i] <= b'9' {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    at <= dot && dot < i && i <= limit && limit <= s.len(),
                    frac_digits <= i - dot,
                ]);
                verus_builtin::decreases(limit - i);
            });
            i += 1;
            frac_digits += 1;
        }
        if int_digits == 0 && frac_digits == 0 {
            i = dot;
        }
    }
    if int_digits == 0 && frac_digits == 0 {
        return at;
    }
    let mut mantissa = i;
    if i < limit && (s[i] == b'e' || s[i] == b'E') {
        i += 1;
        if i < limit && (s[i] == b'+' || s[i] == b'-') {
            i += 1;
        }
        let mut exp_digits: usize = 0;
        while i < limit && s[i] >= b'0' && s[i] <= b'9' {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    at <= mantissa && mantissa < i && i <= limit && limit <= s.len(),
                    exp_digits <= i - mantissa,
                ]);
                verus_builtin::decreases(limit - i);
            });
            i += 1;
            exp_digits += 1;
        }
        if exp_digits != 0 {
            mantissa = i;
        }
    }
    mantissa
}

/// Classify a node-type keyword (`MdlAscii.TypeOf`), returning a `NodeKind` ordinal (`0..=9`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(k =>
    ensures
        k <= MDL_NODE_AABB,
))]
pub fn mdl_classify_node_kind(w: &[u8]) -> u8 {
    let n = w.len();
    if n == 6
        && mdl_ascii_lower(w[0]) == b'c'
        && mdl_ascii_lower(w[1]) == b'a'
        && mdl_ascii_lower(w[2]) == b'm'
        && mdl_ascii_lower(w[3]) == b'e'
        && mdl_ascii_lower(w[4]) == b'r'
        && mdl_ascii_lower(w[5]) == b'a'
    {
        MDL_NODE_CAMERA
    } else if n == 7
        && mdl_ascii_lower(w[0]) == b'e'
        && mdl_ascii_lower(w[1]) == b'm'
        && mdl_ascii_lower(w[2]) == b'i'
        && mdl_ascii_lower(w[3]) == b't'
        && mdl_ascii_lower(w[4]) == b't'
        && mdl_ascii_lower(w[5]) == b'e'
        && mdl_ascii_lower(w[6]) == b'r'
    {
        MDL_NODE_EMITTER
    } else if n == 5 && icase_at_5(w, 0, n, b'l', b'i', b'g', b'h', b't') {
        MDL_NODE_LIGHT
    } else if n == 7
        && icase_at_3(w, 0, n, b't', b'r', b'i')
        && icase_at_4(w, 3, n, b'm', b'e', b's', b'h')
    {
        MDL_NODE_TRIMESH
    } else if n == 8
        && icase_at_4(w, 0, n, b'a', b'n', b'i', b'm')
        && icase_at_4(w, 4, n, b'm', b'e', b's', b'h')
    {
        MDL_NODE_ANIMMESH
    } else if n == 10
        && icase_at_3(w, 0, n, b'd', b'a', b'n')
        && icase_at_3(w, 3, n, b'g', b'l', b'y')
        && icase_at_4(w, 6, n, b'm', b'e', b's', b'h')
    {
        MDL_NODE_DANGLY
    } else if n == 9
        && icase_at_5(w, 0, n, b'r', b'e', b'f', b'e', b'r')
        && icase_at_4(w, 5, n, b'e', b'n', b'c', b'e')
    {
        MDL_NODE_REFERENCE
    } else if n == 4 && icase_at_4(w, 0, n, b'a', b'a', b'b', b'b') {
        MDL_NODE_AABB
    } else if n == 4 && icase_at_4(w, 0, n, b's', b'k', b'i', b'n') {
        MDL_NODE_SKIN
    } else {
        MDL_NODE_DUMMY
    }
}

/// Classify a `classification` argument (`MdlAscii.Command`: tile=2, character=4, effect(s)=1, door=8).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(c =>
    ensures
        c == 0 || c == 1 || c == 2 || c == 4 || c == 8,
))]
pub fn mdl_classify_model_type(args: &[u8]) -> u8 {
    let n = args.len();
    if n == 4 && icase_at_4(args, 0, n, b't', b'i', b'l', b'e') {
        2
    } else if n == 9
        && icase_at_5(args, 0, n, b'c', b'h', b'a', b'r', b'a')
        && icase_at_4(args, 5, n, b'c', b't', b'e', b'r')
    {
        4
    } else if (n == 6 || (n == 7 && mdl_ascii_lower(args[6]) == b's'))
        && icase_at_3(args, 0, n, b'e', b'f', b'f')
        && icase_at_3(args, 3, n, b'e', b'c', b't')
    {
        1
    } else if n == 4 && icase_at_4(args, 0, n, b'd', b'o', b'o', b'r') {
        8
    } else {
        0
    }
}

/// Classify a `renderhint` string (`none`=1, `normalandspecmapped`=2, `normaltangents`=3, else 0).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(id =>
    ensures
        0 <= id && id <= 3,
))]
pub fn mdl_classify_render_hint(w: &[u8]) -> i32 {
    let n = w.len();
    if n == 19
        && icase_at_5(w, 0, n, b'n', b'o', b'r', b'm', b'a')
        && icase_at_4(w, 5, n, b'l', b'a', b'n', b'd')
        && icase_at_5(w, 9, n, b's', b'p', b'e', b'c', b'm')
        && icase_at_5(w, 14, n, b'a', b'p', b'p', b'e', b'd')
    {
        2
    } else if n == 14
        && icase_at_5(w, 0, n, b'n', b'o', b'r', b'm', b'a')
        && icase_at_5(w, 5, n, b'l', b't', b'a', b'n', b'g')
        && icase_at_4(w, 10, n, b'e', b'n', b't', b's')
    {
        3
    } else if n == 4 && icase_at_4(w, 0, n, b'n', b'o', b'n', b'e') {
        1
    } else {
        0
    }
}

/// Classify a case-sensitive top-level `.mdl` command (`MdlAscii.Command`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(cmd_id =>
    ensures
        cmd_id <= MDL_CMD_NEWANIM,
))]
pub fn mdl_classify_top_command(c: &[u8]) -> u8 {
    let n = c.len();
    if n == 8
        && c[0] == b'n' && c[1] == b'e' && c[2] == b'w' && c[3] == b'm'
        && c[4] == b'o' && c[5] == b'd' && c[6] == b'e' && c[7] == b'l'
    {
        MDL_CMD_NEWMODEL
    } else if n == 13
        && c[0] == b's' && c[1] == b'e' && c[2] == b't' && c[3] == b's'
        && c[4] == b'u' && c[5] == b'p' && c[6] == b'e' && c[7] == b'r'
        && c[8] == b'm' && c[9] == b'o' && c[10] == b'd' && c[11] == b'e' && c[12] == b'l'
    {
        MDL_CMD_SETSUPERMODEL
    } else if n == 14
        && c[0] == b'c' && c[1] == b'l' && c[2] == b'a' && c[3] == b's'
        && c[4] == b's' && c[5] == b'i' && c[6] == b'f' && c[7] == b'i'
        && c[8] == b'c' && c[9] == b'a' && c[10] == b't' && c[11] == b'i'
        && c[12] == b'o' && c[13] == b'n'
    {
        MDL_CMD_CLASSIFICATION
    } else if n == 17
        && c[0] == b's' && c[1] == b'e' && c[2] == b't' && c[3] == b'a'
        && c[4] == b'n' && c[5] == b'i' && c[6] == b'm' && c[7] == b'a'
        && c[8] == b't' && c[9] == b'i' && c[10] == b'o' && c[11] == b'n'
        && c[12] == b's' && c[13] == b'c' && c[14] == b'a' && c[15] == b'l' && c[16] == b'e'
    {
        MDL_CMD_SETANIMATIONSCALE
    } else if n == 9
        && c[0] == b'i' && c[1] == b'g' && c[2] == b'n' && c[3] == b'o'
        && c[4] == b'r' && c[5] == b'e' && c[6] == b'f' && c[7] == b'o' && c[8] == b'g'
    {
        MDL_CMD_IGNOREFOG
    } else if n == 14
        && c[0] == b'b' && c[1] == b'e' && c[2] == b'g' && c[3] == b'i'
        && c[4] == b'n' && c[5] == b'm' && c[6] == b'o' && c[7] == b'd'
        && c[8] == b'e' && c[9] == b'l' && c[10] == b'g' && c[11] == b'e'
        && c[12] == b'o' && c[13] == b'm'
    {
        MDL_CMD_BEGINMODELGEOM
    } else if n == 17
        && c[0] == b'b' && c[1] == b'e' && c[2] == b'g' && c[3] == b'i'
        && c[4] == b'n' && c[5] == b'w' && c[6] == b'a' && c[7] == b'l'
        && c[8] == b'k' && c[9] == b'm' && c[10] == b'e' && c[11] == b's'
        && c[12] == b'h' && c[13] == b'g' && c[14] == b'e' && c[15] == b'o' && c[16] == b'm'
    {
        MDL_CMD_BEGINWALKMESHGEOM
    } else if n == 7
        && c[0] == b'n' && c[1] == b'e' && c[2] == b'w' && c[3] == b'a'
        && c[4] == b'n' && c[5] == b'i' && c[6] == b'm'
    {
        MDL_CMD_NEWANIM
    } else {
        MDL_CMD_NONE
    }
}
