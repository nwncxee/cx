//! Verus-verified `.cfg` line-pair scanner and bounded UTF-8 log slicing/tail helpers
//! (`managed/Framework/ConfigFile.cs`, `managed/Framework/LogParts.cs`).
//!
//! Guarantees bounds-safe span slicing (`key_len >= 1`, no `=` in key), codepoint-safe
//! UTF-8 truncation, and overflow-free log tail offset calculation.

extern crate alloc;

use alloc::vec::Vec;

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct CfgSpan {
    pub key_start: u32,
    pub key_len: u32,
    pub val_start: u32,
    pub val_len: u32,
}

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExCfgSpan(CfgSpan);

    pub open spec fn is_cfg_ws_spec(b: u8) -> bool {
        b == b' ' || b == b'\t' || b == b'\r' || b == 0x0b || b == 0x0c
    }

    pub open spec fn cfg_span_wf(s: &CfgSpan, text_len: int) -> bool {
        s.key_len >= 1
            && (s.key_start as int) + (s.key_len as int) <= text_len
            && (s.val_start as int) + (s.val_len as int) <= text_len
    }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == is_cfg_ws_spec(b),
))]
const fn is_cfg_ws(b: u8) -> bool {
    b == b' ' || b == b'\t' || b == b'\r' || b == 0x0b || b == 0x0c
}

/// Scan `key=value` spans from `.cfg` bytes (`ConfigFile.ForEachPair`), skipping lines with no
/// separator or an empty key and trimming surrounding ASCII whitespace on both halves.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
    ensures
        forall|k: int| 0 <= k < out.len() as int ==> cfg_span_wf(&out[k], text.len() as int),
))]
pub fn scan_cfg_pairs(text: &[u8]) -> Vec<CfgSpan> {
    let mut out: Vec<CfgSpan> = Vec::new();
    let n = text.len();
    if n > i32::MAX as usize {
        return out;
    }
    let mut pos: usize = 0;
    while pos < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                pos <= n,
                n == text.len(),
                n <= i32::MAX as usize,
                forall|k: int| 0 <= k < out.len() as int ==> cfg_span_wf(&out[k], n as int),
            ]);
            verus_builtin::decreases(n - pos);
        });

        let line_start = pos;
        let mut line_end = pos;
        while line_end < n && text[line_end] != b'\n' {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    line_start <= line_end && line_end <= n,
                    n == text.len(),
                ]);
                verus_builtin::decreases(n - line_end);
            });
            line_end = line_end + 1;
        }
        let next_pos = if line_end < n { line_end + 1 } else { n };

        let mut t_start = line_start;
        while t_start < line_end && is_cfg_ws(text[t_start]) {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    line_start <= t_start && t_start <= line_end && line_end <= n,
                    n == text.len(),
                ]);
                verus_builtin::decreases(line_end - t_start);
            });
            t_start = t_start + 1;
        }
        let mut t_end = line_end;
        while t_end > t_start && is_cfg_ws(text[t_end - 1]) {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    t_start <= t_end && t_end <= line_end && line_end <= n,
                    n == text.len(),
                ]);
                verus_builtin::decreases(t_end - t_start);
            });
            t_end = t_end - 1;
        }

        if t_start < t_end {
            let mut eq = t_start;
            let mut found_eq = false;
            while eq < t_end && !found_eq {
                #[cfg(verus_keep_ghost)]
                verus_builtin_macros::verus_proof_expr!({
                    verus_builtin::invariant([
                        t_start <= eq && eq <= t_end && t_end <= n,
                        n == text.len(),
                        found_eq ==> eq < t_end,
                    ]);
                    verus_builtin::decreases(t_end - eq + (if found_eq { 0usize } else { 1usize }));
                });
                if text[eq] == b'=' {
                    found_eq = true;
                } else {
                    eq = eq + 1;
                }
            }
            if found_eq && eq > t_start {
                let mut k_end = eq;
                while k_end > t_start && is_cfg_ws(text[k_end - 1]) {
                    #[cfg(verus_keep_ghost)]
                    verus_builtin_macros::verus_proof_expr!({
                        verus_builtin::invariant([
                            t_start <= k_end && k_end <= eq && eq < t_end && t_end <= n,
                            n == text.len(),
                        ]);
                        verus_builtin::decreases(k_end - t_start);
                    });
                    k_end = k_end - 1;
                }
                let mut v_start = eq + 1;
                while v_start < t_end && is_cfg_ws(text[v_start]) {
                    #[cfg(verus_keep_ghost)]
                    verus_builtin_macros::verus_proof_expr!({
                        verus_builtin::invariant([
                            eq + 1 <= v_start && v_start <= t_end && t_end <= n,
                            n == text.len(),
                        ]);
                        verus_builtin::decreases(t_end - v_start);
                    });
                    v_start = v_start + 1;
                }
                if k_end > t_start {
                    out.push(CfgSpan {
                        key_start: t_start as u32,
                        key_len: (k_end - t_start) as u32,
                        val_start: v_start as u32,
                        val_len: (t_end - v_start) as u32,
                    });
                }
            }
        }

        pos = next_pos;
    }
    out
}

/// Largest byte prefix length `<= cap` that does not end inside a multi-byte UTF-8 sequence.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(n =>
    ensures
        n <= cap,
        n <= bytes.len(),
        n == 0 || n == bytes.len() || (bytes[n as int] & 0xC0u8) != 0x80u8,
))]
pub fn utf8_trunc_len(bytes: &[u8], cap: usize) -> usize {
    if bytes.len() <= cap {
        return bytes.len();
    }
    let mut n = cap;
    while n > 0 && (bytes[n] & 0xC0) == 0x80 {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                n <= cap,
                n < bytes.len(),
            ]);
            verus_builtin::decreases(n);
        });
        n = n - 1;
    }
    n
}

/// Byte offset after the first `\n` in `tail` (matching `LogParts.KeepTail`), else `1` if non-empty.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(start =>
    ensures
        start <= tail.len(),
))]
pub fn log_keep_tail_start(tail: &[u8]) -> usize {
    let n = tail.len();
    if n == 0 {
        return 0;
    }
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n == tail.len(),
            ]);
            verus_builtin::decreases(n - i);
        });
        if tail[i] == b'\n' {
            return i + 1;
        }
        i = i + 1;
    }
    1
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::string::String;

    fn extract(text: &[u8]) -> Vec<(String, String)> {
        scan_cfg_pairs(text)
            .into_iter()
            .map(|s| {
                let ks = s.key_start as usize;
                let ke = ks + s.key_len as usize;
                let vs = s.val_start as usize;
                let ve = vs + s.val_len as usize;
                (
                    String::from_utf8_lossy(&text[ks..ke]).into_owned(),
                    String::from_utf8_lossy(&text[vs..ve]).into_owned(),
                )
            })
            .collect()
    }

    #[test]
    fn cfg_matches_selfcheck_vectors() {
        assert_eq!(
            extract(b"a=1\nb=two\n  c  =  three  \n"),
            vec![
                ("a".into(), "1".into()),
                ("b".into(), "two".into()),
                ("c".into(), "three".into()),
            ]
        );
        assert_eq!(
            extract(b"nosep\n=leadingeq\n\n   \nk=v\r\nempty=\nx=a=b\n"),
            vec![
                ("k".into(), "v".into()),
                ("empty".into(), "".into()),
                ("x".into(), "a=b".into()),
            ]
        );
        assert!(extract(b"").is_empty());
    }

    #[test]
    fn utf8_trunc_never_splits_codepoints() {
        let s = "€".repeat(50);
        let b = s.as_bytes();
        let cut = utf8_trunc_len(b, 99);
        assert_eq!(cut, 99);
        assert!(core::str::from_utf8(&b[..cut]).is_ok());

        let s4 = "😀".repeat(40);
        let b4 = s4.as_bytes();
        let cut4 = utf8_trunc_len(b4, 99);
        assert_eq!(cut4, 96);
        assert!(core::str::from_utf8(&b4[..cut4]).is_ok());

        assert_eq!(utf8_trunc_len("😀".as_bytes(), 3), 0);
        assert_eq!(utf8_trunc_len("x😀".as_bytes(), 4), 1);
        assert_eq!(utf8_trunc_len("x😀".as_bytes(), 5), 5);
    }

    #[test]
    fn keep_tail_start_matches_logparts_edges() {
        assert_eq!(log_keep_tail_start(b""), 0);
        assert_eq!(log_keep_tail_start(b"\nhello"), 1);
        assert_eq!(log_keep_tail_start(b"abc\ndef"), 4);
        assert_eq!(log_keep_tail_start(b"no_newline"), 1);
    }
}
