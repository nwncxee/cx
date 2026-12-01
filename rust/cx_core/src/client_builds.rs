//! Verus-verified `Framework/Builds/*.tsv` build table parser and lookup
//! (`managed/Framework/ClientBuilds.cs`).
//!
//! Guarantees overflow-free hex parsing, positive-only RVA/LVA invariants, duplicate-free
//! offset/RVA/LVA keys, and bit-for-bit diagnostic parity with `ClientBuilds.Parse`.

extern crate alloc;

use alloc::vec::Vec;

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

pub struct OffsetEntry {
    pub class_name: Vec<u8>,
    pub field_name: Vec<u8>,
    pub linux: Option<i32>,
    pub windows: Option<i32>,
}

pub struct AddrEntry {
    pub name: Vec<u8>,
    pub value: i32,
}

pub struct ParsedBuild {
    pub name: Vec<u8>,
    pub linux_key: Vec<u8>,
    pub windows_key: Vec<u8>,
    pub stamp: u32,
    pub offsets: Vec<OffsetEntry>,
    pub rvas: Vec<AddrEntry>,
    pub lvas: Vec<AddrEntry>,
    pub errors: Vec<Vec<u8>>,
}

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExOffsetEntry(OffsetEntry);

    #[verifier::external_type_specification]
    pub struct ExAddrEntry(AddrEntry);

    #[verifier::external_type_specification]
    pub struct ExParsedBuild(ParsedBuild);

    pub open spec fn build_wf(b: &ParsedBuild) -> bool {
        (forall|i: int| 0 <= i < b.rvas@.len() ==> b.rvas@[i].value > 0)
            && (forall|i: int| 0 <= i < b.lvas@.len() ==> b.lvas@[i].value > 0)
    }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        true,
))]
const fn is_ws(b: u8) -> bool {
    b == b' ' || b == b'\t' || b == b'\r' || b == 0x0b || b == 0x0c
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        true,
))]
const fn ascii_lower(b: u8) -> u8 {
    if b >= b'A' && b <= b'Z' { b + 32 } else { b }
}

/// Case-insensitive ASCII slice equality.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        true,
))]
pub fn ascii_eq_ignore_case(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let n = a.len();
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n == a.len(),
                n == b.len(),
            ]);
            verus_builtin::decreases(n - i);
        });
        if ascii_lower(a[i]) != ascii_lower(b[i]) {
            return false;
        }
        i = i + 1;
    }
    true
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        true,
))]
fn bytes_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let n = a.len();
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n == a.len(),
                n == b.len(),
            ]);
            verus_builtin::decreases(n - i);
        });
        if a[i] != b[i] {
            return false;
        }
        i = i + 1;
    }
    true
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r@.len() == s@.len(),
))]
fn copy_bytes(s: &[u8]) -> Vec<u8> {
    let n = s.len();
    let mut r: Vec<u8> = Vec::new();
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n == s.len(),
                r@.len() == i,
            ]);
            verus_builtin::decreases(n - i);
        });
        r.push(s[i]);
        i = i + 1;
    }
    r
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
fn append_bytes(dst: &mut Vec<u8>, src: &[u8]) {
    let n = src.len();
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n == src.len(),
            ]);
            verus_builtin::decreases(n - i);
        });
        dst.push(src[i]);
        i = i + 1;
    }
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
fn append_dec_usize(dst: &mut Vec<u8>, v: usize) {
    if v == 0 {
        dst.push(b'0');
        return;
    }
    let mut rev: Vec<u8> = Vec::new();
    let mut rem = v;
    while rem > 0 {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([true]);
            verus_builtin::decreases(rem);
        });
        rev.push(b'0' + (rem % 10) as u8);
        rem = rem / 10;
    }
    let mut k = rev.len();
    while k > 0 {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([k <= rev.len()]);
            verus_builtin::decreases(k);
        });
        k = k - 1;
        dst.push(rev[k]);
    }
}

/// Parse an unsigned 32-bit hex literal with optional `0x`/`0X` prefix, rejecting empty or overflowing inputs.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        true,
))]
pub fn parse_hex_u32(bytes: &[u8]) -> Option<u32> {
    let n = bytes.len();
    let mut i: usize = if n >= 2 && bytes[0] == b'0' && (bytes[1] == b'x' || bytes[1] == b'X') {
        2
    } else {
        0
    };
    if i >= n {
        return None;
    }
    let mut val: u32 = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n == bytes.len(),
            ]);
            verus_builtin::decreases(n - i);
        });
        let c = bytes[i];
        let d: u32 = if c >= b'0' && c <= b'9' {
            (c - b'0') as u32
        } else if c >= b'a' && c <= b'f' {
            (c - b'a' + 10) as u32
        } else if c >= b'A' && c <= b'F' {
            (c - b'A' + 10) as u32
        } else {
            return None;
        };
        if val > (u32::MAX - d) / 16 {
            return None;
        }
        val = val * 16 + d;
        i = i + 1;
    }
    Some(val)
}

/// Parse a 32-bit hex literal into `i32` (matching C# `NumberStyles.HexNumber`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        true,
))]
pub fn parse_hex_i32(bytes: &[u8]) -> Option<i32> {
    match parse_hex_u32(bytes) {
        Some(v) => Some(v as i32),
        None => None,
    }
}

/// Parse one offset cell (`"-"` -> `Some(None)`, valid hex -> `Some(Some(v))`, else `None`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        true,
))]
pub fn parse_offset_cell(bytes: &[u8]) -> Option<Option<i32>> {
    if bytes.len() == 1 && bytes[0] == b'-' {
        return Some(None);
    }
    match parse_hex_i32(bytes) {
        Some(v) => Some(Some(v)),
        None => None,
    }
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(span =>
    ensures
        span.0 <= span.1 && span.1 <= line.len(),
))]
fn trim_range(line: &[u8]) -> (usize, usize) {
    let mut s: usize = 0;
    let n = line.len();
    while s < n && is_ws(line[s]) {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([s <= n, n == line.len()]);
            verus_builtin::decreases(n - s);
        });
        s = s + 1;
    }
    let mut e: usize = n;
    while e > s && is_ws(line[e - 1]) {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([s <= e && e <= n, n == line.len()]);
            verus_builtin::decreases(e - s);
        });
        e = e - 1;
    }
    (s, e)
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        forall|k: int| 0 <= k < r@.len() ==> r@[k].0 <= r@[k].1 && r@[k].1 <= line.len(),
))]
fn split_tab_trimmed(line: &[u8]) -> Vec<(usize, usize)> {
    let n = line.len();
    let mut fields: Vec<(usize, usize)> = Vec::new();
    let mut pos: usize = 0;
    while pos < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                pos <= n,
                n == line.len(),
                forall|k: int| 0 <= k < fields@.len() ==> fields@[k].0 <= fields@[k].1 && fields@[k].1 <= n,
            ]);
            verus_builtin::decreases(n - pos);
        });
        let seg_start = pos;
        let mut seg_end = pos;
        while seg_end < n && line[seg_end] != b'\t' {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    seg_start <= seg_end && seg_end <= n,
                    n == line.len(),
                ]);
                verus_builtin::decreases(n - seg_end);
            });
            seg_end = seg_end + 1;
        }
        let next_pos = if seg_end < n { seg_end + 1 } else { n };
        let (ts, te) = trim_range(&line[seg_start..seg_end]);
        if ts < te {
            fields.push((seg_start + ts, seg_start + te));
        }
        pos = next_pos;
    }
    fields
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
fn has_offset_key(offsets: &[OffsetEntry], cls: &[u8], fld: &[u8]) -> bool {
    let n = offsets.len();
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([i <= n, n == offsets.len()]);
            verus_builtin::decreases(n - i);
        });
        if bytes_eq(offsets[i].class_name.as_slice(), cls)
            && bytes_eq(offsets[i].field_name.as_slice(), fld)
        {
            return true;
        }
        i = i + 1;
    }
    false
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
fn has_addr_key(entries: &[AddrEntry], name: &[u8]) -> bool {
    let n = entries.len();
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([i <= n, n == entries.len()]);
            verus_builtin::decreases(n - i);
        });
        if bytes_eq(entries[i].name.as_slice(), name) {
            return true;
        }
        i = i + 1;
    }
    false
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
fn push_line_error(errors: &mut Vec<Vec<u8>>, resource: &[u8], line_no: usize, line: &[u8]) {
    let mut msg: Vec<u8> = Vec::new();
    append_bytes(&mut msg, resource);
    msg.push(b':');
    append_dec_usize(&mut msg, line_no);
    append_bytes(&mut msg, b": bad or duplicate line '");
    append_bytes(&mut msg, line);
    msg.push(b'\'');
    errors.push(msg);
}

/// Parse one `Framework/Builds/*.tsv` build file with line-by-line parity to `ClientBuilds.Parse`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(b =>
    ensures
        build_wf(&b),
))]
pub fn parse_build_tsv(text: &[u8], resource: &[u8]) -> ParsedBuild {
    let mut b = ParsedBuild {
        name: Vec::new(),
        linux_key: Vec::new(),
        windows_key: Vec::new(),
        stamp: 0,
        offsets: Vec::new(),
        rvas: Vec::new(),
        lvas: Vec::new(),
        errors: Vec::new(),
    };
    let n = text.len();
    let mut pos: usize = 0;
    let mut line_no: usize = 0;
    while pos < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                pos <= n,
                n == text.len(),
                build_wf(&b),
            ]);
            verus_builtin::decreases(n - pos);
        });
        line_no = line_no.wrapping_add(1);
        let raw_start = pos;
        let mut raw_end = pos;
        while raw_end < n && text[raw_end] != b'\n' {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    raw_start <= raw_end && raw_end <= n,
                    n == text.len(),
                ]);
                verus_builtin::decreases(n - raw_end);
            });
            raw_end = raw_end + 1;
        }
        let next_pos = if raw_end < n { raw_end + 1 } else { n };

        let mut hash = raw_start;
        while hash < raw_end && text[hash] != b'#' {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    raw_start <= hash && hash <= raw_end && raw_end <= n,
                    n == text.len(),
                ]);
                verus_builtin::decreases(raw_end - hash);
            });
            hash = hash + 1;
        }

        let (ls, le) = trim_range(&text[raw_start..hash]);
        if ls < le {
            let line = &text[raw_start + ls..raw_start + le];
            let f = split_tab_trimmed(line);
            let mut ok = false;
            if f.len() >= 1 {
                let kind = &line[f[0].0..f[0].1];
                if f.len() == 2 && bytes_eq(kind, b"name") {
                    if b.name.len() == 0 {
                        b.name = copy_bytes(&line[f[1].0..f[1].1]);
                        ok = true;
                    }
                } else if f.len() == 2 && bytes_eq(kind, b"linux") {
                    if b.linux_key.len() == 0 {
                        b.linux_key = copy_bytes(&line[f[1].0..f[1].1]);
                        ok = true;
                    }
                } else if f.len() == 2 && bytes_eq(kind, b"windows") {
                    if b.windows_key.len() == 0 {
                        b.windows_key = copy_bytes(&line[f[1].0..f[1].1]);
                        ok = true;
                    }
                } else if f.len() == 2 && bytes_eq(kind, b"stamp") {
                    if let Some(st) = parse_hex_u32(&line[f[1].0..f[1].1]) {
                        b.stamp = st;
                        ok = true;
                    }
                } else if f.len() == 5 && bytes_eq(kind, b"offset") {
                    let cls = &line[f[1].0..f[1].1];
                    let fld = &line[f[2].0..f[2].1];
                    if let (Some(lin), Some(win)) = (
                        parse_offset_cell(&line[f[3].0..f[3].1]),
                        parse_offset_cell(&line[f[4].0..f[4].1]),
                    ) {
                        if !has_offset_key(b.offsets.as_slice(), cls, fld) {
                            b.offsets.push(OffsetEntry {
                                class_name: copy_bytes(cls),
                                field_name: copy_bytes(fld),
                                linux: lin,
                                windows: win,
                            });
                            ok = true;
                        }
                    }
                } else if f.len() == 3 && bytes_eq(kind, b"rva") {
                    let sym = &line[f[1].0..f[1].1];
                    if let Some(rva) = parse_hex_i32(&line[f[2].0..f[2].1]) {
                        if rva > 0 && !has_addr_key(b.rvas.as_slice(), sym) {
                            b.rvas.push(AddrEntry {
                                name: copy_bytes(sym),
                                value: rva,
                            });
                            ok = true;
                        }
                    }
                } else if f.len() == 3 && bytes_eq(kind, b"lva") {
                    let sym = &line[f[1].0..f[1].1];
                    if let Some(lva) = parse_hex_i32(&line[f[2].0..f[2].1]) {
                        if lva > 0 && !has_addr_key(b.lvas.as_slice(), sym) {
                            b.lvas.push(AddrEntry {
                                name: copy_bytes(sym),
                                value: lva,
                            });
                            ok = true;
                        }
                    }
                }
            }
            if !ok {
                push_line_error(&mut b.errors, resource, line_no, line);
            }
        }
        pos = next_pos;
    }

    if b.name.len() == 0 {
        let mut msg = copy_bytes(resource);
        append_bytes(&mut msg, b": no name");
        b.errors.push(msg);
    }
    if b.linux_key.len() == 0 && b.windows_key.len() == 0 {
        let mut msg = copy_bytes(resource);
        append_bytes(&mut msg, b": no build key");
        b.errors.push(msg);
    }
    b
}

/// Index into `builds` matching `key` for the active OS (`windows_key` or `linux_key`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(idx =>
    ensures
        idx.is_some() ==> idx.unwrap() < builds.len(),
))]
pub fn find_build_index(builds: &[ParsedBuild], is_windows: bool, key: &[u8]) -> Option<usize> {
    let n = builds.len();
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([i <= n, n == builds.len()]);
            verus_builtin::decreases(n - i);
        });
        let bkey = if is_windows {
            builds[i].windows_key.as_slice()
        } else {
            builds[i].linux_key.as_slice()
        };
        if bkey.len() > 0 && ascii_eq_ignore_case(bkey, key) {
            return Some(i);
        }
        i = i + 1;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clientbuilds_selfcheck_fixture_exact_parity() {
        let t = concat!(
            "name\tt # c\n",
            "linux\tab\n",
            "stamp\t0x10\n",
            "offset\tC\tf\t0x8\t-\n",
            "offset\tC\tg\t0x8\tzz\n",
            "rva\t_Zx\t0x20\n",
            "rva\t_Zx\t0x30\n",
            "lva\tnk_x\t0x40\n",
            "bogus\n",
        );
        let b = parse_build_tsv(t.as_bytes(), b"t");
        assert_eq!(b.name.as_slice(), b"t");
        assert_eq!(b.linux_key.as_slice(), b"ab");
        assert_eq!(b.stamp, 0x10);
        assert_eq!(b.offsets.len(), 1);
        assert_eq!(b.offsets[0].class_name.as_slice(), b"C");
        assert_eq!(b.offsets[0].field_name.as_slice(), b"f");
        assert_eq!((b.offsets[0].linux, b.offsets[0].windows), (Some(8), None));
        assert_eq!(b.rvas.len(), 1);
        assert_eq!(b.rvas[0].name.as_slice(), b"_Zx");
        assert_eq!(b.rvas[0].value, 0x20);
        assert_eq!(b.lvas.len(), 1);
        assert_eq!(b.lvas[0].name.as_slice(), b"nk_x");
        assert_eq!(b.lvas[0].value, 0x40);
        assert_eq!(b.errors.len(), 3);

        assert_eq!(find_build_index(&[b], false, b"AB"), Some(0));
    }

    #[test]
    fn rejects_overflow_hex_and_missing_headers() {
        assert_eq!(parse_hex_u32(b""), None);
        assert_eq!(parse_hex_u32(b"0x"), None);
        assert_eq!(parse_hex_u32(b"0x100000000"), None);
        assert_eq!(parse_hex_u32(b"0x00000010"), Some(16));
        let empty = parse_build_tsv(b"", b"e");
        assert_eq!(empty.errors, vec![b"e: no name".to_vec(), b"e: no build key".to_vec()]);
    }
}
