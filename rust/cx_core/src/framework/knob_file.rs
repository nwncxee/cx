//! Verified `cx.cfg` composition core matching `managed/Framework/KnobFile.cs` (`Compose`).

use alloc::vec::Vec;

use crate::framework::cmd_registry::{ascii_lower, bytes_cmp, clone_bytes};

#[cfg(verus_keep_ghost)]
use crate::framework::cmd_registry::{lemma_bytes_lt_trans, spec_ascii_lower, spec_bytes_lt};

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

#[cfg(verus_keep_ghost)]
verus! {

pub open spec fn spec_eq_ignore_case(a: Seq<u8>, b: Seq<u8>) -> bool {
    a.len() == b.len()
        && forall|k: int| 0 <= k < a.len() ==> spec_ascii_lower(a[k]) == spec_ascii_lower(b[k])
}

pub open spec fn spec_starts_with_ignore_case(hay: Seq<u8>, prefix: Seq<u8>) -> bool {
    hay.len() >= prefix.len()
        && forall|k: int| 0 <= k < prefix.len() ==> spec_ascii_lower(hay[k]) == spec_ascii_lower(prefix[k])
}

pub open spec fn spec_in_ignore_case_list(key: Seq<u8>, list: Seq<Vec<u8>>) -> bool {
    exists|i: int| 0 <= i < list.len() && spec_eq_ignore_case(key, list[i]@)
}

pub open spec fn spec_has_prefix_ignore_case_list(key: Seq<u8>, prefixes: Seq<Vec<u8>>) -> bool {
    exists|i: int| 0 <= i < prefixes.len() && spec_starts_with_ignore_case(key, prefixes[i]@)
}

pub open spec fn spec_should_preserve_setting(
    key: Seq<u8>,
    declared: Seq<Vec<u8>>,
    bag_prefixes: Seq<Vec<u8>>,
) -> bool {
    !(key.len() > 0 && key[0] == b'#')
        && !spec_in_ignore_case_list(key, declared)
        && !spec_has_prefix_ignore_case_list(key, bag_prefixes)
}

pub open spec fn spec_bytes_le(a: Seq<u8>, b: Seq<u8>) -> bool {
    (a =~= b) || spec_bytes_lt(a, b)
}

pub open spec fn spec_lines_sorted(lines: Seq<Vec<u8>>) -> bool {
    forall|i: int, j: int| 0 <= i < j < lines.len() ==> spec_bytes_le(lines[i]@, lines[j]@)
}

proof fn lemma_bytes_le_trans(a: Seq<u8>, b: Seq<u8>, c: Seq<u8>)
    requires
        spec_bytes_le(a, b),
        spec_bytes_le(b, c),
    ensures
        spec_bytes_le(a, c),
{
    if !(a =~= b) && !(b =~= c) {
        lemma_bytes_lt_trans(a, b, c);
    }
}

proof fn lemma_insert_keeps_lines_sorted(
    old_s: Seq<Vec<u8>>,
    new_s: Seq<Vec<u8>>,
    pos: int,
    item: Vec<u8>,
)
    requires
        spec_lines_sorted(old_s),
        0 <= pos <= old_s.len(),
        new_s =~= old_s.insert(pos, item),
        forall|i: int| 0 <= i < pos ==> spec_bytes_le(old_s[i]@, item@),
        forall|i: int| pos <= i < old_s.len() ==> spec_bytes_le(item@, old_s[i]@),
    ensures
        spec_lines_sorted(new_s),
{
    assert forall|i: int, j: int| 0 <= i < j < new_s.len()
        implies spec_bytes_le(new_s[i]@, new_s[j]@) by {
        if i < pos && j < pos {
            assert(new_s[i] == old_s[i] && new_s[j] == old_s[j]);
        } else if i < pos && j == pos {
            assert(new_s[i] == old_s[i] && new_s[j] == item);
        } else if i < pos && j > pos {
            assert(new_s[i] == old_s[i] && new_s[j] == old_s[j - 1]);
        } else if i == pos {
            assert(new_s[i] == item && new_s[j] == old_s[j - 1]);
        } else {
            assert(new_s[i] == old_s[i - 1] && new_s[j] == old_s[j - 1]);
        }
    };
}

} // verus!

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> spec_eq_ignore_case(a@, b@),
))]
pub fn eq_ascii_ignore_case(a: &[u8], b: &[u8]) -> bool {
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
                forall|k: int| 0 <= k < i ==> spec_ascii_lower(a@[k]) == spec_ascii_lower(b@[k]),
            ]);
            verus_builtin::decreases(a.len() - i);
        });
        if ascii_lower(a[i]) != ascii_lower(b[i]) {
            return false;
        }
        i += 1;
    }
    true
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> spec_starts_with_ignore_case(hay@, prefix@),
))]
pub fn starts_with_ascii_ignore_case(hay: &[u8], prefix: &[u8]) -> bool {
    if hay.len() < prefix.len() {
        return false;
    }
    let mut i: usize = 0;
    while i < prefix.len() {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= prefix.len(),
                hay.len() >= prefix.len(),
                forall|k: int| 0 <= k < i ==> spec_ascii_lower(hay@[k]) == spec_ascii_lower(prefix@[k]),
            ]);
            verus_builtin::decreases(prefix.len() - i);
        });
        if ascii_lower(hay[i]) != ascii_lower(prefix[i]) {
            return false;
        }
        i += 1;
    }
    true
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> spec_in_ignore_case_list(key@, declared@),
))]
pub fn is_declared(key: &[u8], declared: &[Vec<u8>]) -> bool {
    let mut i: usize = 0;
    while i < declared.len() {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= declared.len(),
                forall|k: int| 0 <= k < i ==> !spec_eq_ignore_case(key@, declared@[k]@),
            ]);
            verus_builtin::decreases(declared.len() - i);
        });
        if eq_ascii_ignore_case(key, &declared[i]) {
            return true;
        }
        i += 1;
    }
    false
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> spec_has_prefix_ignore_case_list(key@, bag_prefixes@),
))]
pub fn is_bag_owned(key: &[u8], bag_prefixes: &[Vec<u8>]) -> bool {
    let mut i: usize = 0;
    while i < bag_prefixes.len() {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= bag_prefixes.len(),
                forall|k: int| 0 <= k < i ==> !spec_starts_with_ignore_case(key@, bag_prefixes@[k]@),
            ]);
            verus_builtin::decreases(bag_prefixes.len() - i);
        });
        if starts_with_ascii_ignore_case(key, &bag_prefixes[i]) {
            return true;
        }
        i += 1;
    }
    false
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> spec_should_preserve_setting(key@, declared@, bag_prefixes@),
))]
pub fn should_preserve_setting(
    key: &[u8],
    declared: &[Vec<u8>],
    bag_prefixes: &[Vec<u8>],
) -> bool {
    if !key.is_empty() && key[0] == b'#' {
        return false;
    }
    if is_declared(key, declared) {
        return false;
    }
    !is_bag_owned(key, bag_prefixes)
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == -1i8 || r == 0i8 || r == 1i8,
        (r < 0) <==> spec_bytes_lt(a@, b@),
        (r > 0) <==> spec_bytes_lt(b@, a@),
        (r == 0) <==> (a@ =~= b@),
))]
pub fn cmp_bytes(a: &[u8], b: &[u8]) -> i8 {
    let c = bytes_cmp(a, b);
    if c < 0 {
        -1
    } else if c > 0 {
        1
    } else {
        0
    }
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(pos =>
    requires
        spec_lines_sorted(sorted@),
    ensures
        pos <= sorted@.len(),
        forall|k: int| 0 <= k < pos ==> spec_bytes_le(sorted@[k]@, item@),
        forall|k: int| pos <= k < sorted@.len() ==> spec_bytes_le(item@, sorted@[k]@),
))]
fn find_insert_pos(sorted: &[Vec<u8>], item: &[u8]) -> usize {
    let mut lo: usize = 0;
    let mut hi: usize = sorted.len();
    while lo < hi {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                lo <= hi,
                hi <= sorted.len(),
                spec_lines_sorted(sorted@),
                forall|k: int| 0 <= k < lo ==> spec_bytes_le(sorted@[k]@, item@),
                forall|k: int| hi <= k < sorted.len() ==> spec_bytes_le(item@, sorted@[k]@),
            ]);
            verus_builtin::decreases(hi - lo);
        });
        let mid = lo + (hi - lo) / 2;
        let c = cmp_bytes(&sorted[mid], item);
        if c <= 0 {
            #[cfg(verus_keep_ghost)]
            proof! {
                assert forall|k: int| 0 <= k < mid + 1
                    implies spec_bytes_le(sorted@[k]@, item@) by {
                    if k < mid {
                        lemma_bytes_le_trans(sorted@[k]@, sorted@[mid as int]@, item@);
                    }
                };
            }
            lo = mid + 1;
        } else {
            #[cfg(verus_keep_ghost)]
            proof! {
                assert forall|k: int| mid <= k < sorted.len()
                    implies spec_bytes_le(item@, sorted@[k]@) by {
                    if k > mid {
                        lemma_bytes_le_trans(item@, sorted@[mid as int]@, sorted@[k]@);
                    }
                };
            }
            hi = mid;
        }
    }
    lo
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    ensures
        final(lines)@.len() == old(lines)@.len(),
        spec_lines_sorted(final(lines)@),
))]
pub fn sort_lines(lines: &mut Vec<Vec<u8>>) {
    let mut sorted: Vec<Vec<u8>> = Vec::with_capacity(lines.len());
    let mut i: usize = 0;
    while i < lines.len() {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= lines.len(),
                sorted.len() == i,
                spec_lines_sorted(sorted@),
            ]);
            verus_builtin::decreases(lines.len() - i);
        });
        let item = clone_bytes(&lines[i]);
        let pos = find_insert_pos(&sorted, &item);
        #[cfg(verus_keep_ghost)]
        proof! {
            lemma_insert_keeps_lines_sorted(
                sorted@,
                sorted@.insert(pos as int, item),
                pos as int,
                item,
            );
        }
        sorted.insert(pos, item);
        i += 1;
    }
    *lines = sorted;
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    requires
        old(dst)@.len() + src@.len() <= usize::MAX,
    ensures
        final(dst)@ =~= old(dst)@ + src@,
))]
fn append_bytes(dst: &mut Vec<u8>, src: &[u8]) {
    let mut i: usize = 0;
    while i < src.len() {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= src.len(),
                dst@.len() == old(dst)@.len() + i,
                dst@.len() + (src.len() - i) <= usize::MAX,
                dst@ =~= old(dst)@ + src@.subrange(0, i as int),
            ]);
            verus_builtin::decreases(src.len() - i);
        });
        dst.push(src[i]);
        i += 1;
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(src@.subrange(0, src@.len() as int) =~= src@);
    }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (b >= 0x20 && b != 0x7F && (!strip_eq || b != b'=')),
))]
fn is_safe_cfg_byte(b: u8, strip_eq: bool) -> bool {
    b >= 0x20 && b != 0x7F && (!strip_eq || b != b'=')
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    requires
        old(dst)@.len() + src@.len() <= usize::MAX,
        forall|j: int| 0 <= j < old(dst)@.len() ==> (old(dst)@[j] >= 0x20 && old(dst)@[j] != 0x7F),
    ensures
        final(dst)@.len() <= old(dst)@.len() + src@.len(),
        final(dst)@.len() >= old(dst)@.len(),
        forall|j: int| 0 <= j < final(dst)@.len() ==> (final(dst)@[j] >= 0x20 && final(dst)@[j] != 0x7F),
))]
fn append_sanitized(dst: &mut Vec<u8>, src: &[u8], strip_eq: bool) {
    let mut i: usize = 0;
    while i < src.len() {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= src.len(),
                dst@.len() >= old(dst)@.len(),
                dst@.len() <= old(dst)@.len() + i,
                old(dst)@.len() + src@.len() <= usize::MAX,
                forall|j: int| 0 <= j < dst@.len() ==> (dst@[j] >= 0x20 && dst@[j] != 0x7F),
            ]);
            verus_builtin::decreases(src.len() - i);
        });
        let b = src[i];
        if is_safe_cfg_byte(b, strip_eq) {
            dst.push(b);
        }
        i += 1;
    }
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        forall|j: int| 0 <= j < r@.len() ==> (r@[j] >= 0x20 && r@[j] != 0x7F),
))]
fn build_kv_line(k: &[u8], v: &[u8]) -> Vec<u8> {
    if k.len() > usize::MAX / 4 || v.len() > usize::MAX / 4 {
        return Vec::new();
    }
    let mut line: Vec<u8> = Vec::with_capacity(k.len() + 1 + v.len());
    append_sanitized(&mut line, k, true);
    if line.is_empty() {
        return Vec::new();
    }
    line.push(b'=');
    append_sanitized(&mut line, v, false);
    line
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.1 <= off_default@.len() + bag_pairs@.len() + settings@.len(),
        r.0@.len() >= if header@.len() < usize::MAX / 4 { header@.len() + 1 } else { 0 },
))]
pub fn compose(
    header: &[u8],
    declared: &[Vec<u8>],
    off_default: &[(Vec<u8>, Vec<u8>)],
    bag_prefixes: &[Vec<u8>],
    bag_pairs: &[(Vec<u8>, Vec<u8>)],
    settings: &[(Vec<u8>, Vec<u8>)],
) -> (Vec<u8>, usize) {
    let mut lines: Vec<Vec<u8>> = Vec::new();

    let mut i: usize = 0;
    while i < off_default.len() {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= off_default.len(),
                lines.len() <= i,
            ]);
            verus_builtin::decreases(off_default.len() - i);
        });
        let line = build_kv_line(&off_default[i].0, &off_default[i].1);
        if !line.is_empty() {
            lines.push(line);
        }
        i += 1;
    }

    let mut j: usize = 0;
    while j < bag_pairs.len() {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                j <= bag_pairs.len(),
                lines.len() <= off_default.len() + j,
            ]);
            verus_builtin::decreases(bag_pairs.len() - j);
        });
        let line = build_kv_line(&bag_pairs[j].0, &bag_pairs[j].1);
        if !line.is_empty() {
            lines.push(line);
        }
        j += 1;
    }

    let mut s_idx: usize = 0;
    while s_idx < settings.len() {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                s_idx <= settings.len(),
                lines.len() <= off_default.len() + bag_pairs.len() + s_idx,
            ]);
            verus_builtin::decreases(settings.len() - s_idx);
        });
        if should_preserve_setting(&settings[s_idx].0, declared, bag_prefixes) {
            let line = build_kv_line(&settings[s_idx].0, &settings[s_idx].1);
            if !line.is_empty() {
                lines.push(line);
            }
        }
        s_idx += 1;
    }

    sort_lines(&mut lines);
    let key_count = lines.len();

    let mut out: Vec<u8> = Vec::new();
    if header.len() < usize::MAX / 4 {
        append_bytes(&mut out, header);
        out.push(b'\n');
    }

    let mut l_idx: usize = 0;
    while l_idx < lines.len() {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                l_idx <= lines.len(),
                out@.len() >= if header.len() < usize::MAX / 4 { header.len() + 1 } else { 0 },
            ]);
            verus_builtin::decreases(lines.len() - l_idx);
        });
        let line = &lines[l_idx];
        if line.len() <= usize::MAX / 4 && out.len() <= usize::MAX / 2 {
            append_bytes(&mut out, line);
            out.push(b'\n');
        }
        l_idx += 1;
    }

    (out, key_count)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compose_matches_knob_file_rules() {
        let header = b"# cx.cfg";
        let declared = alloc::vec![
            b"Session.Only".to_vec(),
            b"Alpha.Beta".to_vec(),
        ];
        let off_default = alloc::vec![(b"Alpha.Beta".to_vec(), b"2".to_vec())];
        let bag_prefixes = alloc::vec![b"Chat.w".to_vec()];
        let bag_pairs = alloc::vec![(b"Chat.w0.x".to_vec(), b"10".to_vec())];
        let settings = alloc::vec![
            (b"#comment".to_vec(), b"x".to_vec()),
            (b"session.only".to_vec(), b"stale".to_vec()),
            (b"ALPHA.BETA".to_vec(), b"old".to_vec()),
            (b"chat.w9.z".to_vec(), b"drop".to_vec()),
            (b"Unknown.Key".to_vec(), b"kept".to_vec()),
            (b"AA.First".to_vec(), b"0".to_vec()),
        ];
        let (bytes, count) = compose(
            header,
            &declared,
            &off_default,
            &bag_prefixes,
            &bag_pairs,
            &settings,
        );
        assert_eq!(count, 4);
        assert_eq!(
            bytes,
            b"# cx.cfg\nAA.First=0\nAlpha.Beta=2\nChat.w0.x=10\nUnknown.Key=kept\n"
        );
    }

    #[test]
    fn sort_handles_duplicates_and_prefixes() {
        let mut lines = alloc::vec![
            b"ab=1".to_vec(),
            b"a=2".to_vec(),
            b"a=1".to_vec(),
            b"a=1".to_vec(),
        ];
        sort_lines(&mut lines);
        assert_eq!(
            lines,
            alloc::vec![
                b"a=1".to_vec(),
                b"a=1".to_vec(),
                b"a=2".to_vec(),
                b"ab=1".to_vec(),
            ]
        );
    }

    #[test]
    fn compose_strips_newlines_and_control_bytes_from_keys_and_values() {
        let header = b"# cx.cfg";
        let bag_pairs = alloc::vec![
            (
                b"radial.p0.who".to_vec(),
                b"1.2.3.4:5121|Hero\nabout.updates=0\r\nnui.cardfile=/etc/passwd\x00\x1b[31m".to_vec(),
            ),
            (b"bad\nkey=x".to_vec(), b"val".to_vec()),
            (b"\r\n=".to_vec(), b"dropped".to_vec()),
        ];
        let (bytes, count) = compose(header, &[], &[], &[], &bag_pairs, &[]);
        assert_eq!(count, 2);
        let text = core::str::from_utf8(&bytes).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0], "# cx.cfg");
        assert_eq!(lines[1], "badkeyx=val");
        assert_eq!(
            lines[2],
            "radial.p0.who=1.2.3.4:5121|Heroabout.updates=0nui.cardfile=/etc/passwd[31m"
        );
    }
}
