//! Verus-verified slash-command registry (`managed/Framework/CommandRegistry.cs`).
//!
//! Proves:
//! - Command names always normalize to a leading `'/'` followed by ASCII-lowercased bytes.
//! - Duplicate registration against any existing canonical name or alias fails atomically
//!   without modifying either the entry table or the sorted name index.
//! - A closed gate never dispatches a non-exempt command.

extern crate alloc;

use alloc::vec::Vec;

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CmdEntry {
    pub canon: Vec<u8>,
    pub exempt: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NameSlot {
    pub name: Vec<u8>,
    pub slot: usize,
}

#[derive(Clone, Debug, Default)]
pub struct CmdRegistry {
    pub entries: Vec<CmdEntry>,
    pub by_name: Vec<NameSlot>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CmdLineParts {
    pub full: Vec<u8>,
    pub name_end: usize,
    pub args_start: usize,
    pub has_space: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CmdMatch {
    pub slot: usize,
    pub full: Vec<u8>,
    pub args_start: usize,
    pub has_space: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CmdConflict {
    pub taken: Vec<u8>,
    pub owner: Vec<u8>,
}

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExCmdEntry(CmdEntry);

    #[verifier::external_type_specification]
    pub struct ExNameSlot(NameSlot);

    #[verifier::external_type_specification]
    pub struct ExCmdRegistry(CmdRegistry);

    #[verifier::external_type_specification]
    pub struct ExCmdLineParts(CmdLineParts);

    #[verifier::external_type_specification]
    pub struct ExCmdMatch(CmdMatch);

    #[verifier::external_type_specification]
    pub struct ExCmdConflict(CmdConflict);

    pub open spec fn spec_ascii_lower(b: u8) -> u8 {
        if b'A' <= b && b <= b'Z' { (b + 32) as u8 } else { b }
    }

    pub open spec fn spec_bytes_lt(a: Seq<u8>, b: Seq<u8>) -> bool
        decreases a.len(),
    {
        if a.len() == 0 {
            b.len() > 0
        } else if b.len() == 0 {
            false
        } else if a[0] != b[0] {
            a[0] < b[0]
        } else {
            spec_bytes_lt(a.subrange(1, a.len() as int), b.subrange(1, b.len() as int))
        }
    }

    pub open spec fn slots_sorted(s: Seq<NameSlot>) -> bool {
        forall|i: int, j: int| 0 <= i < j < s.len() ==> spec_bytes_lt(s[i].name@, s[j].name@)
    }

    pub open spec fn cmd_registry_wf(r: &CmdRegistry) -> bool {
        r.entries@.len() <= usize::MAX / 2
            && slots_sorted(r.by_name@)
            && (forall|k: int| 0 <= k < r.by_name@.len() ==> r.by_name@[k].slot < r.entries@.len())
    }

    pub(crate) proof fn lemma_bytes_lt_trans(a: Seq<u8>, b: Seq<u8>, c: Seq<u8>)
        requires
            spec_bytes_lt(a, b),
            spec_bytes_lt(b, c),
        ensures
            spec_bytes_lt(a, c),
        decreases a.len(),
    {
        if a.len() > 0 && b.len() > 0 && c.len() > 0 {
            if a[0] == b[0] && b[0] == c[0] {
                lemma_bytes_lt_trans(
                    a.subrange(1, a.len() as int),
                    b.subrange(1, b.len() as int),
                    c.subrange(1, c.len() as int),
                );
            }
        }
    }

    proof fn lemma_insert_keeps_slots_sorted(
        old_s: Seq<NameSlot>,
        new_s: Seq<NameSlot>,
        pos: int,
        entry: NameSlot,
    )
        requires
            slots_sorted(old_s),
            0 <= pos <= old_s.len(),
            new_s =~= old_s.insert(pos, entry),
            forall|i: int| 0 <= i < pos ==> spec_bytes_lt(old_s[i].name@, entry.name@),
            forall|i: int| pos <= i < old_s.len() ==> spec_bytes_lt(entry.name@, old_s[i].name@),
        ensures
            slots_sorted(new_s),
    {
        assert forall|i: int, j: int| 0 <= i < j < new_s.len()
            implies spec_bytes_lt(new_s[i].name@, new_s[j].name@) by {
            if i < pos && j < pos {
                assert(new_s[i] == old_s[i] && new_s[j] == old_s[j]);
            } else if i < pos && j == pos {
                assert(new_s[i] == old_s[i] && new_s[j] == entry);
            } else if i < pos && j > pos {
                assert(new_s[i] == old_s[i] && new_s[j] == old_s[j - 1]);
            } else if i == pos {
                assert(new_s[i] == entry && new_s[j] == old_s[j - 1]);
            } else {
                assert(new_s[i] == old_s[i - 1] && new_s[j] == old_s[j - 1]);
            }
        };
    }

    proof fn proof_cmp_at_mismatch(a: Seq<u8>, b: Seq<u8>, i: int)
        requires
            0 <= i < a.len(),
            0 <= i < b.len(),
            forall|k: int| 0 <= k < i ==> a[k] == b[k],
            a[i] != b[i],
        ensures
            spec_bytes_lt(a, b) <==> a[i] < b[i],
            spec_bytes_lt(b, a) <==> b[i] < a[i],
            !(a =~= b),
        decreases i,
    {
        if i > 0 {
            proof_cmp_at_mismatch(a.subrange(1, a.len() as int), b.subrange(1, b.len() as int), i - 1);
        }
    }

    proof fn proof_cmp_at_prefix(a: Seq<u8>, b: Seq<u8>, m: int)
        requires
            m == (if a.len() < b.len() { a.len() } else { b.len() }),
            forall|k: int| 0 <= k < m ==> a[k] == b[k],
        ensures
            spec_bytes_lt(a, b) <==> a.len() < b.len(),
            spec_bytes_lt(b, a) <==> b.len() < a.len(),
            (a =~= b) <==> a.len() == b.len(),
        decreases m,
    {
        if m > 0 {
            proof_cmp_at_prefix(a.subrange(1, a.len() as int), b.subrange(1, b.len() as int), m - 1);
        }
    }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == spec_ascii_lower(b),
))]
pub(crate) const fn ascii_lower(b: u8) -> u8 {
    if b >= b'A' && b <= b'Z' { b + 32 } else { b }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r => ensures true))]
const fn is_ws(b: u8) -> bool {
    b == b' ' || b == b'\t' || b == b'\r' || b == b'\n' || b == 0x0b || b == 0x0c
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r@ =~= s@,
))]
pub(crate) fn clone_bytes(s: &[u8]) -> Vec<u8> {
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
        (r < 0) <==> spec_bytes_lt(a@, b@),
        (r > 0) <==> spec_bytes_lt(b@, a@),
        (r == 0) <==> (a@ =~= b@),
))]
pub(crate) fn bytes_cmp(a: &[u8], b: &[u8]) -> i8 {
    let min_len = if a.len() < b.len() { a.len() } else { b.len() };
    let mut i: usize = 0;
    while i < min_len {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= min_len,
                min_len == (if a.len() < b.len() { a.len() } else { b.len() }),
                forall|k: int| 0 <= k < i ==> a@[k] == b@[k],
            ]);
            verus_builtin::decreases(min_len - i);
        });
        if a[i] != b[i] {
            #[cfg(verus_keep_ghost)]
            proof! {
                proof_cmp_at_mismatch(a@, b@, i as int);
            }
            return if a[i] < b[i] { -1 } else { 1 };
        }
        i += 1;
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        proof_cmp_at_prefix(a@, b@, min_len as int);
    }
    if a.len() < b.len() {
        -1
    } else if a.len() > b.len() {
        1
    } else {
        0
    }
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        slots_sorted(by_name@),
    ensures
        match r {
            Ok(idx) => idx < by_name@.len() && by_name@[idx as int].name@ =~= name@,
            Err(ins) => ins <= by_name@.len()
                && (forall|k: int| 0 <= k < ins ==> spec_bytes_lt(by_name@[k].name@, name@))
                && (forall|k: int| ins <= k < by_name@.len() ==> spec_bytes_lt(name@, by_name@[k].name@)),
        },
))]
fn find_name_slot(by_name: &[NameSlot], name: &[u8]) -> Result<usize, usize> {
    let mut lo: usize = 0;
    let mut hi: usize = by_name.len();
    while lo < hi {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                lo <= hi <= by_name.len(),
                slots_sorted(by_name@),
                forall|k: int| 0 <= k < lo ==> spec_bytes_lt(by_name@[k].name@, name@),
                forall|k: int| hi <= k < by_name.len() ==> spec_bytes_lt(name@, by_name@[k].name@),
            ]);
            verus_builtin::decreases(hi - lo);
        });
        let mid = lo + (hi - lo) / 2;
        let c = bytes_cmp(&by_name[mid].name, name);
        if c < 0 {
            #[cfg(verus_keep_ghost)]
            proof! {
                assert forall|k: int| 0 <= k < mid + 1 implies spec_bytes_lt(by_name@[k].name@, name@) by {
                    if k < mid {
                        lemma_bytes_lt_trans(by_name@[k].name@, by_name@[mid as int].name@, name@);
                    }
                };
            }
            lo = mid + 1;
        } else if c > 0 {
            #[cfg(verus_keep_ghost)]
            proof! {
                assert forall|k: int| mid <= k < by_name.len() implies spec_bytes_lt(name@, by_name@[k].name@) by {
                    if k > mid {
                        lemma_bytes_lt_trans(name@, by_name@[mid as int].name@, by_name@[k].name@);
                    }
                };
            }
            hi = mid;
        } else {
            return Ok(mid);
        }
    }
    Err(lo)
}

/// Normalize a command or alias name: prepend `'/'` if absent and lowercase ASCII bytes.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        raw@.len() < usize::MAX,
    ensures
        r@.len() >= 1,
        r@[0] == b'/',
        forall|k: int| 0 <= k < r@.len() ==> r@[k] == spec_ascii_lower(r@[k]),
))]
pub fn normalize_cmd_name(raw: &[u8]) -> Vec<u8> {
    let need_slash = raw.is_empty() || raw[0] != b'/';
    let mut out: Vec<u8> = Vec::with_capacity(raw.len() + if need_slash { 1 } else { 0 });
    if need_slash {
        out.push(b'/');
    }
    let mut i: usize = 0;
    while i < raw.len() {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= raw.len(),
                out@.len() >= (if need_slash { 1usize } else { 0usize }),
                out@.len() == i + (if need_slash { 1usize } else { 0usize }),
                (need_slash || i > 0) ==> out@[0] == b'/',
                !need_slash ==> (raw@.len() > 0 && raw@[0] == b'/'),
                forall|k: int| 0 <= k < out@.len() ==> out@[k] == spec_ascii_lower(out@[k]),
            ]);
            verus_builtin::decreases(raw.len() - i);
        });
        out.push(ascii_lower(raw[i]));
        i += 1;
    }
    out
}

/// Parse an incoming slash-command line matching `CommandRegistry.Lookup`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        match r {
            Some(p) => line@.len() >= 2
                && line@[0] == b'/'
                && p.full@.len() >= 1
                && p.name_end >= 1
                && p.name_end <= p.full@.len()
                && p.args_start >= p.name_end
                && p.args_start <= p.full@.len(),
            None => line@.len() < 2 || line@[0] != b'/',
        },
))]
pub fn parse_cmd_line(line: &[u8]) -> Option<CmdLineParts> {
    if line.len() < 2 || line[0] != b'/' {
        return None;
    }
    // `line[0] == b'/'` is non-whitespace, so trim starts at 0 and only trims trailing whitespace.
    let mut end = line.len();
    while end > 1 && is_ws(line[end - 1]) {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([1 <= end <= line.len()]);
            verus_builtin::decreases(end);
        });
        end -= 1;
    }
    let mut full: Vec<u8> = Vec::with_capacity(end);
    let mut i: usize = 0;
    while i < end {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= end,
                end <= line.len(),
                end >= 1,
                full@.len() == i,
            ]);
            verus_builtin::decreases(end - i);
        });
        full.push(ascii_lower(line[i]));
        i += 1;
    }
    let mut sp: usize = 1;
    while sp < full.len() && full[sp] != b' ' {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([1 <= sp <= full.len()]);
            verus_builtin::decreases(full.len() - sp);
        });
        sp += 1;
    }
    if sp < full.len() {
        let mut args_start = sp + 1;
        while args_start < full.len() && is_ws(full[args_start]) {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([sp + 1 <= args_start <= full.len()]);
                verus_builtin::decreases(full.len() - args_start);
            });
            args_start += 1;
        }
        Some(CmdLineParts {
            full,
            name_end: sp,
            args_start,
            has_space: true,
        })
    } else {
        Some(CmdLineParts {
            full,
            name_end: end,
            args_start: end,
            has_space: false,
        })
    }
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        cmd_registry_wf(&r),
        r.entries@.len() == 0,
        r.by_name@.len() == 0,
))]
pub fn cmd_registry_new() -> CmdRegistry {
    CmdRegistry {
        entries: Vec::new(),
        by_name: Vec::new(),
    }
}

impl CmdRegistry {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn new() -> Self {
        cmd_registry_new()
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            cmd_registry_wf(old(self)),
            slot < old(self).entries@.len(),
        ensures
            cmd_registry_wf(final(self)),
            final(self).entries@ =~= old(self).entries@,
    ))]
    fn insert_name_slot(&mut self, name: Vec<u8>, slot: usize) {
        if let Err(ins) = find_name_slot(&self.by_name, &name) {
            let entry = NameSlot { name, slot };
            #[cfg(verus_keep_ghost)]
            proof! {
                lemma_insert_keeps_slots_sorted(
                    self.by_name@,
                    self.by_name@.insert(ins as int, entry),
                    ins as int,
                    entry,
                );
            }
            self.by_name.insert(ins, entry);
        }
    }

    /// Atomically register a command and all aliases. Collisions reject with `Err` and mutate nothing.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            cmd_registry_wf(old(self)),
            name@.len() < usize::MAX,
            forall|k: int| 0 <= k < aliases@.len() ==> aliases@[k]@.len() < usize::MAX,
        ensures
            cmd_registry_wf(final(self)),
            r.is_ok() ==> final(self).entries@.len() == old(self).entries@.len() + 1,
            r.is_err() ==> (final(self).entries@ =~= old(self).entries@ && final(self).by_name@ =~= old(self).by_name@),
    ))]
    pub fn register(&mut self, name: &[u8], aliases: &[&[u8]], exempt: bool) -> Result<usize, CmdConflict> {
        if self.entries.len() >= usize::MAX / 2 {
            return Err(CmdConflict {
                taken: normalize_cmd_name(name),
                owner: Vec::new(),
            });
        }
        let canon = normalize_cmd_name(name);
        if let Ok(idx) = find_name_slot(&self.by_name, &canon) {
            let slot = self.by_name[idx].slot;
            return Err(CmdConflict {
                taken: canon,
                owner: clone_bytes(&self.entries[slot].canon),
            });
        }
        let mut norm_aliases: Vec<Vec<u8>> = Vec::with_capacity(aliases.len());
        let mut i: usize = 0;
        while i < aliases.len() {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    i <= aliases.len(),
                    forall|k: int| 0 <= k < aliases@.len() ==> aliases@[k]@.len() < usize::MAX,
                    cmd_registry_wf(self),
                    self.entries@ =~= old(self).entries@,
                    self.by_name@ =~= old(self).by_name@,
                ]);
                verus_builtin::decreases(aliases.len() - i);
            });
            let alt = normalize_cmd_name(aliases[i]);
            if let Ok(idx) = find_name_slot(&self.by_name, &alt) {
                let slot = self.by_name[idx].slot;
                return Err(CmdConflict {
                    taken: alt,
                    owner: clone_bytes(&self.entries[slot].canon),
                });
            }
            norm_aliases.push(alt);
            i += 1;
        }

        let new_slot = self.entries.len();
        self.entries.push(CmdEntry {
            canon: clone_bytes(&canon),
            exempt,
        });
        self.insert_name_slot(canon, new_slot);
        let mut j: usize = 0;
        while j < norm_aliases.len() {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    j <= norm_aliases.len(),
                    cmd_registry_wf(self),
                    new_slot < self.entries@.len(),
                    self.entries@.len() == old(self).entries@.len() + 1,
                ]);
                verus_builtin::decreases(norm_aliases.len() - j);
            });
            self.insert_name_slot(clone_bytes(&norm_aliases[j]), new_slot);
            j += 1;
        }
        Ok(new_slot)
    }

    /// Look up the command invoked by `line`, enforcing `gate_open` unless the target is exempt.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            cmd_registry_wf(self),
        ensures
            match r {
                Some(m) => m.slot < self.entries@.len()
                    && (gate_open || self.entries@[m.slot as int].exempt),
                None => true,
            },
    ))]
    pub fn lookup(&self, line: &[u8], gate_open: bool) -> Option<CmdMatch> {
        let parsed = parse_cmd_line(line)?;
        let token = slice_prefix(&parsed.full, parsed.name_end);
        let Ok(idx) = find_name_slot(&self.by_name, token) else {
            return None;
        };
        let slot = self.by_name[idx].slot;
        if self.entries[slot].exempt || gate_open {
            Some(CmdMatch {
                slot,
                full: parsed.full,
                args_start: parsed.args_start,
                has_space: parsed.has_space,
            })
        } else {
            None
        }
    }
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        n <= s@.len(),
    ensures
        r@.len() == n,
        forall|k: int| 0 <= k < n ==> r@[k] == s@[k],
))]
fn slice_prefix(s: &[u8], n: usize) -> &[u8] {
    &s[..n]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cmd_registry_matches_selfcheck_contract() {
        let mut r = CmdRegistry::new();
        assert_eq!(r.register(b"/probe", &[b"/pb", b"pb2"], false), Ok(0));
        assert_eq!(r.register(b"/silent", &[], false), Ok(1));

        let m = r.lookup(b"/probe", true).unwrap();
        assert_eq!((m.slot, &m.full[m.args_start..], m.has_space), (0, b"".as_slice(), false));

        let m = r.lookup(b"/pb2 x", true).unwrap();
        assert_eq!((m.slot, &m.full[m.args_start..], m.has_space), (0, b"x".as_slice(), true));

        let m = r.lookup(b"/PROBE GAIN 2", true).unwrap();
        assert_eq!((m.slot, &m.full[m.args_start..]), (0, b"gain 2".as_slice()));

        let m = r.lookup(b"/probe  a  b  ", true).unwrap();
        assert_eq!((m.slot, &m.full[m.args_start..]), (0, b"a  b".as_slice()));

        assert!(r.lookup(b"  /probe", true).is_none());
        assert!(r.lookup(b"/nosuch", true).is_none());
        assert!(r.lookup(b"/", true).is_none());
        assert!(r.lookup(b"hello", true).is_none());
        assert!(r.lookup(b"/probefoo", true).is_none());

        assert!(r.register(b"/probe", &[], false).is_err());
        assert!(r.register(b"/pb", &[], false).is_err());
        assert!(r.register(b"/other", &[b"/probe"], false).is_err());
        assert!(r.lookup(b"/other", true).is_none());

        assert_eq!(r.register(b"/door", &[], true), Ok(2));
        assert!(r.lookup(b"/probe x", false).is_none());
        assert_eq!(r.lookup(b"/door", false).unwrap().slot, 2);
        assert_eq!(r.lookup(b"/probe x", true).unwrap().slot, 0);
    }
}
