//! Verus-verified update manifest parser, semantic version comparator, and capability version packer
//! (`managed/Services/Update/{UpdateManifest, UpdateNotice}.cs` and `managed/Framework/Capabilities.cs`).

extern crate alloc;

use alloc::vec::Vec;

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SHA256_HEX_LEN: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SemVer3 {
    pub major: i32,
    pub minor: i32,
    pub patch: i32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ParsedManifest {
    pub version: Vec<u8>,
    pub changes: Vec<Vec<u8>>,
    pub sums: Vec<(Vec<u8>, Vec<u8>)>,
}

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExSemVer3(SemVer3);

    #[verifier::external_type_specification]
    pub struct ExParsedManifest(ParsedManifest);

    pub open spec fn spec_is_digit(b: u8) -> bool {
        b'0' <= b && b <= b'9'
    }

    pub open spec fn spec_is_lower_hex(b: u8) -> bool {
        (b'0' <= b && b <= b'9') || (b'a' <= b && b <= b'f')
    }

    pub open spec fn spec_is_64_lower_hex(s: Seq<u8>) -> bool {
        s.len() == SHA256_HEX_LEN
            && (forall|k: int| 0 <= k < s.len() ==> spec_is_lower_hex(s[k]))
    }

    pub open spec fn spec_semver_lt(a: SemVer3, b: SemVer3) -> bool {
        a.major < b.major
            || (a.major == b.major && (a.minor < b.minor || (a.minor == b.minor && a.patch < b.patch)))
    }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> spec_is_digit(b),
))]
const fn is_digit(b: u8) -> bool {
    b >= b'0' && b <= b'9'
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> spec_is_lower_hex(b),
))]
const fn is_lower_hex(b: u8) -> bool {
    (b >= b'0' && b <= b'9') || (b >= b'a' && b <= b'f')
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r => ensures true))]
const fn is_ws(b: u8) -> bool {
    b == b' ' || b == b'\t' || b == b'\r' || b == b'\n' || b == 0x0b || b == 0x0c
}

#[cfg_attr(verus_keep_ghost, verifier::external_body)]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        start <= end <= s@.len(),
    ensures
        r@ =~= s@.subrange(start as int, end as int),
))]
fn subslice(s: &[u8], start: usize, end: usize) -> &[u8] {
    &s[start..end]
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r@ =~= s@,
))]
fn clone_bytes(s: &[u8]) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::with_capacity(s.len());
    let mut i: usize = 0;
    while i < s.len() {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= s.len(),
                out@.len() == i,
                forall|k: int| 0 <= k < i ==> out@[k] == s@[k],
            ]);
            verus_builtin::decreases(s.len() - i);
        });
        out.push(s[i]);
        i += 1;
    }
    out
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (a@.len() == b@.len() && forall|k: int| 0 <= k < a@.len() ==> a@[k] == b@[k]),
))]
fn bytes_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut i: usize = 0;
    while i < a.len() {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= a.len(),
                a.len() == b.len(),
                forall|k: int| 0 <= k < i ==> a@[k] == b@[k],
            ]);
            verus_builtin::decreases(a.len() - i);
        });
        if a[i] != b[i] {
            return false;
        }
        i += 1;
    }
    true
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.0 <= r.1 <= s@.len(),
))]
fn trim_bounds(s: &[u8]) -> (usize, usize) {
    let mut lo: usize = 0;
    let mut hi: usize = s.len();
    while lo < hi && is_ws(s[lo]) {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([lo <= hi <= s.len()]);
            verus_builtin::decreases(hi - lo);
        });
        lo += 1;
    }
    while hi > lo && is_ws(s[hi - 1]) {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([lo <= hi <= s.len()]);
            verus_builtin::decreases(hi - lo);
        });
        hi -= 1;
    }
    (lo, hi)
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        match r {
            Some(v) => v >= 0,
            None => true,
        },
))]
fn parse_nonneg_i32_int_tryparse(raw: &[u8]) -> Option<i32> {
    let (lo, hi) = trim_bounds(raw);
    if lo >= hi {
        return None;
    }
    let mut s = lo;
    if raw[s] == b'+' {
        s += 1;
    }
    if s >= hi {
        return None;
    }
    let mut acc: i64 = 0;
    while s < hi {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                s <= hi <= raw.len(),
                0 <= acc && acc <= 2147483647i64,
            ]);
            verus_builtin::decreases(hi - s);
        });
        let b = raw[s];
        if !is_digit(b) {
            return None;
        }
        let d = (b - b'0') as i64;
        if acc > 214748364i64 {
            return None;
        }
        acc = acc * 10 + d;
        if acc > 2147483647i64 {
            return None;
        }
        s += 1;
    }
    Some(acc as i32)
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        match r {
            Some(v) => 0 <= v && v <= 999,
            None => true,
        },
))]
fn parse_cap_part(raw: &[u8]) -> Option<i32> {
    if raw.is_empty() {
        return None;
    }
    let mut acc: i32 = 0;
    let mut i: usize = 0;
    while i < raw.len() {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= raw.len(),
                0 <= acc && acc <= 999i32,
            ]);
            verus_builtin::decreases(raw.len() - i);
        });
        let b = raw[i];
        if !is_digit(b) {
            return None;
        }
        let d = (b - b'0') as i32;
        if acc > 99i32 {
            return None;
        }
        acc = acc * 10 + d;
        if acc > 999i32 {
            return None;
        }
        i += 1;
    }
    Some(acc)
}

/// Parse the leading `X.Y.Z` (with optional single leading `'v'` and optional `-...` suffix).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r => ensures true))]
pub fn parse_semver3(v: &[u8]) -> Option<SemVer3> {
    let mut s: usize = 0;
    if !v.is_empty() && v[0] == b'v' {
        s = 1;
    }
    let mut end: usize = s;
    while end < v.len() && v[end] != b'-' {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([s <= end <= v.len()]);
            verus_builtin::decreases(v.len() - end);
        });
        end += 1;
    }
    let mut dot1: Option<usize> = None;
    let mut dot2: Option<usize> = None;
    let mut i = s;
    while i < end {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                s <= i <= end <= v.len(),
                match dot1 {
                    Some(d1) => s <= d1 < i && match dot2 { Some(d2) => d1 < d2 < i, None => true },
                    None => dot2.is_none(),
                },
            ]);
            verus_builtin::decreases(end - i);
        });
        if v[i] == b'.' {
            match (dot1, dot2) {
                (None, _) => dot1 = Some(i),
                (Some(_), None) => dot2 = Some(i),
                (Some(_), Some(_)) => return None,
            }
        }
        i += 1;
    }
    let d1 = match dot1 {
        Some(x) => x,
        None => return None,
    };
    let d2 = match dot2 {
        Some(x) => x,
        None => return None,
    };
    let a = match parse_nonneg_i32_int_tryparse(subslice(v, s, d1)) {
        Some(x) => x,
        None => return None,
    };
    let b = match parse_nonneg_i32_int_tryparse(subslice(v, d1 + 1, d2)) {
        Some(x) => x,
        None => return None,
    };
    let c = match parse_nonneg_i32_int_tryparse(subslice(v, d2 + 1, end)) {
        Some(x) => x,
        None => return None,
    };
    Some(SemVer3 { major: a, minor: b, patch: c })
}

/// Compare two parsed `SemVer3` versions (`f > r`), matching `spec_semver_lt(r, f)`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ret =>
    ensures
        ret <==> spec_semver_lt(r, f),
))]
pub fn semver_gt(f: SemVer3, r: SemVer3) -> bool {
    if f.major != r.major {
        f.major > r.major
    } else if f.minor != r.minor {
        f.minor > r.minor
    } else {
        f.patch > r.patch
    }
}

/// True iff `found` and `running` both parse as `X.Y.Z` and `found > running`.
/// Uses verified irreflexive and asymmetric `semver_gt` comparison.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ret => ensures true))]
pub fn is_newer(found: &[u8], running: &[u8]) -> bool {
    let f = match parse_semver3(found) {
        Some(x) => x,
        None => return false,
    };
    let r = match parse_semver3(running) {
        Some(x) => x,
        None => return false,
    };
    semver_gt(f, r)
}

#[cfg(verus_keep_ghost)]
verus! {
    proof fn lemma_is_newer_strict_order(a: SemVer3, b: SemVer3)
        ensures
            !spec_semver_lt(a, a),
            spec_semver_lt(a, b) ==> !spec_semver_lt(b, a),
    {
    }
}

/// Pack `v0.7.0-12-gabc` / `1.12.3` / `2.1` into `a * 1_000_000 + b * 1_000 + c`; `0` on invalid input.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        0 <= r && r <= 999_999_999i32,
))]
pub fn pack_capability_version(v: &[u8]) -> i32 {
    let mut s: usize = 0;
    while s < v.len() && (v[s] == b'v' || v[s] == b'V') {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([s <= v.len()]);
            verus_builtin::decreases(v.len() - s);
        });
        s += 1;
    }
    let mut end: usize = s;
    while end < v.len() && v[end] != b'-' {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([s <= end <= v.len()]);
            verus_builtin::decreases(v.len() - end);
        });
        end += 1;
    }
    if s >= end {
        return 0;
    }
    let mut dot1: Option<usize> = None;
    let mut dot2: Option<usize> = None;
    let mut i = s;
    while i < end {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                s <= i <= end <= v.len(),
                match dot1 {
                    Some(d1) => s <= d1 < i && match dot2 { Some(d2) => d1 < d2 < i, None => true },
                    None => dot2.is_none(),
                },
            ]);
            verus_builtin::decreases(end - i);
        });
        if v[i] == b'.' {
            match (dot1, dot2) {
                (None, _) => dot1 = Some(i),
                (Some(_), None) => dot2 = Some(i),
                (Some(_), Some(_)) => return 0,
            }
        }
        i += 1;
    }
    match (dot1, dot2) {
        (None, _) => match parse_cap_part(subslice(v, s, end)) {
            Some(a) => a * 1_000_000,
            None => 0,
        },
        (Some(d1), None) => {
            let a = match parse_cap_part(subslice(v, s, d1)) {
                Some(x) => x,
                None => return 0,
            };
            let b = match parse_cap_part(subslice(v, d1 + 1, end)) {
                Some(x) => x,
                None => return 0,
            };
            a * 1_000_000 + b * 1_000
        }
        (Some(d1), Some(d2)) => {
            let a = match parse_cap_part(subslice(v, s, d1)) {
                Some(x) => x,
                None => return 0,
            };
            let b = match parse_cap_part(subslice(v, d1 + 1, d2)) {
                Some(x) => x,
                None => return 0,
            };
            let c = match parse_cap_part(subslice(v, d2 + 1, end)) {
                Some(x) => x,
                None => return 0,
            };
            a * 1_000_000 + b * 1_000 + c
        }
    }
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        forall|k: int| 0 <= k < r@.len() ==> r@[k] != b'\r',
))]
fn strip_cr(text: &[u8]) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::with_capacity(text.len());
    let mut i: usize = 0;
    while i < text.len() {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= text.len(),
                forall|k: int| 0 <= k < out@.len() ==> out@[k] != b'\r',
            ]);
            verus_builtin::decreases(text.len() - i);
        });
        if text[i] != b'\r' {
            out.push(text[i]);
        }
        i += 1;
    }
    out
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        match r {
            Some(pair) => pair.0@.len() > 0 && spec_is_64_lower_hex(pair.1@),
            None => true,
        },
))]
fn try_parse_sha256_line(line: &[u8]) -> Option<(Vec<u8>, Vec<u8>)> {
    if line.len() <= 72 {
        return None;
    }
    if line[0] != b's'
        || line[1] != b'h'
        || line[2] != b'a'
        || line[3] != b'2'
        || line[4] != b'5'
        || line[5] != b'6'
        || line[6] != b' '
        || line[71] != b' '
    {
        return None;
    }
    let mut sum: Vec<u8> = Vec::with_capacity(SHA256_HEX_LEN);
    let mut i: usize = 7;
    while i < 71 {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                7 <= i <= 71,
                line.len() > 72,
                sum@.len() == i - 7,
                forall|k: int| 0 <= k < sum@.len() ==> spec_is_lower_hex(sum@[k]),
            ]);
            verus_builtin::decreases(71 - i);
        });
        let b = line[i];
        if !is_lower_hex(b) {
            return None;
        }
        sum.push(b);
        i += 1;
    }
    let mut j: usize = 72;
    while j < line.len() {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([72 <= j <= line.len()]);
            verus_builtin::decreases(line.len() - j);
        });
        if line[j] == b' ' {
            return None;
        }
        j += 1;
    }
    let zip = clone_bytes(subslice(line, 72, line.len()));
    Some((zip, sum))
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r => ensures true))]
fn contains_sum_zip(sums: &[(Vec<u8>, Vec<u8>)], zip: &[u8]) -> bool {
    let mut i: usize = 0;
    while i < sums.len() {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([i <= sums.len()]);
            verus_builtin::decreases(sums.len() - i);
        });
        if bytes_eq(&sums[i].0, zip) {
            return true;
        }
        i += 1;
    }
    false
}

/// Parse a `cx-update 1` manifest. Returns `None` if header or leading version is invalid.
/// Proven every accepted `(zip, sum)` entry has non-empty `zip` and a 64-byte lowercase hex digest.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        match r {
            Some(m) => forall|k: int| 0 <= k < m.sums@.len() ==>
                (m.sums@[k].0@.len() > 0 && spec_is_64_lower_hex(m.sums@[k].1@)),
            None => true,
        },
))]
pub fn parse_manifest(text: &[u8]) -> Option<ParsedManifest> {
    let clean = strip_cr(text);
    let clean_s = clean.as_slice();
    let n = clean_s.len();
    let mut nl: usize = 0;
    while nl < n && clean_s[nl] != b'\n' {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([nl <= n, n == clean_s.len()]);
            verus_builtin::decreases(n - nl);
        });
        nl += 1;
    }
    let hdr = subslice(clean_s, 0, nl);
    if hdr.len() != 11
        || hdr[0] != b'c'
        || hdr[1] != b'x'
        || hdr[2] != b'-'
        || hdr[3] != b'u'
        || hdr[4] != b'p'
        || hdr[5] != b'd'
        || hdr[6] != b'a'
        || hdr[7] != b't'
        || hdr[8] != b'e'
        || hdr[9] != b' '
        || hdr[10] != b'1'
    {
        return None;
    }

    let mut pos: usize = if nl < n { nl + 1 } else { n };
    let mut version: Option<Vec<u8>> = None;
    let mut changes: Vec<Vec<u8>> = Vec::new();
    let mut sums: Vec<(Vec<u8>, Vec<u8>)> = Vec::new();

    while pos < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                pos <= n,
                n == clean_s.len(),
                forall|k: int| 0 <= k < sums@.len() ==>
                    (sums@[k].0@.len() > 0 && spec_is_64_lower_hex(sums@[k].1@)),
            ]);
            verus_builtin::decreases(n - pos);
        });
        let mut end = pos;
        while end < n && clean_s[end] != b'\n' {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([pos <= end <= n, n == clean_s.len()]);
                verus_builtin::decreases(n - end);
            });
            end += 1;
        }
        let line = subslice(clean_s, pos, end);
        if line.len() >= 8
            && line[0] == b'v'
            && line[1] == b'e'
            && line[2] == b'r'
            && line[3] == b's'
            && line[4] == b'i'
            && line[5] == b'o'
            && line[6] == b'n'
            && line[7] == b' '
        {
            if version.is_none() {
                let tail = subslice(line, 8, line.len());
                let (lo, hi) = trim_bounds(tail);
                version = Some(clone_bytes(subslice(tail, lo, hi)));
            }
        } else if line.len() >= 7
            && line[0] == b'c'
            && line[1] == b'h'
            && line[2] == b'a'
            && line[3] == b'n'
            && line[4] == b'g'
            && line[5] == b'e'
            && line[6] == b' '
        {
            let tail = subslice(line, 7, line.len());
            let (lo, hi) = trim_bounds(tail);
            changes.push(clone_bytes(subslice(tail, lo, hi)));
        } else if let Some((zip, sum)) = try_parse_sha256_line(line) {
            if !contains_sum_zip(sums.as_slice(), zip.as_slice()) {
                sums.push((zip, sum));
            }
        }
        pos = if end < n { end + 1 } else { n };
    }

    let ver = match version {
        Some(v) => v,
        None => return None,
    };
    match parse_semver3(&ver) {
        Some(_) => Some(ParsedManifest { version: ver, changes, sums }),
        None => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_ordering_pack_version_and_manifest_match_selfchecks() {
        assert!(!is_newer(b"v0.14.0", b"v0.14.0"));
        assert!(is_newer(b"v0.14.0", b"v0.13.11-3-g27e6276a"));
        assert!(!is_newer(b"v0.9.0", b"v0.13.2"));
        assert!(is_newer(b"v0.13.10", b"v0.13.9"));
        assert!(is_newer(b"v1.0.0", b"v0.99.99"));
        assert!(!is_newer(b"v9.9.9", b"unknown"));

        assert_eq!(pack_capability_version(b"v0.7.0-12-gabc1234"), 7000);
        assert_eq!(pack_capability_version(b"1.12.3"), 1_012_003);
        assert_eq!(pack_capability_version(b"unknown"), 0);
        assert_eq!(pack_capability_version(b""), 0);
        assert_eq!(pack_capability_version(b"2.1"), 2_001_000);
        assert_eq!(pack_capability_version(b"1.2.3.4"), 0);

        let good = b"caf90169eefa5f807d577486b9f795ab86ae2983c5c20806cff959117e90af18";
        let m = parse_manifest(
            b"cx-update 1\r\nversion v0.14.0\r\nchange first line\r\nsha256 caf90169eefa5f807d577486b9f795ab86ae2983c5c20806cff959117e90af18 cx-linux-x64-v0.14.0.zip\r\nsha256 CAF90169EEFA5F807D577486B9F795AB86AE2983C5C20806CFF959117E90AF18 bad.zip\r\n",
        )
        .unwrap();
        assert_eq!(m.version, b"v0.14.0");
        assert_eq!(m.changes, alloc::vec![b"first line".to_vec()]);
        assert_eq!(m.sums.len(), 1);
        assert_eq!(m.sums[0].0, b"cx-linux-x64-v0.14.0.zip");
        assert_eq!(m.sums[0].1, good);
        assert!(parse_manifest(b"wrong-header\nversion v0.14.0\n").is_none());
        assert!(parse_manifest(b"cx-update 1\nversion bad\n").is_none());
    }
}
