//! Verus-verified server policy store, refusal ring, line scanner, and longest-prefix matcher
//! (`managed/Framework/ServerPolicy.cs`, `PolicyRefusals.cs`, `PrefixTable.cs`).

extern crate alloc;

#[cfg(test)]
use alloc::vec;
use alloc::vec::Vec;

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_LINES: usize = 512;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_PROPS: usize = 4096;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_STAMPS: usize = 8192;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_PROP_KEY_BYTES: usize = 512;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_PROP_VALUE_BYTES: usize = 64 * 1024;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_PROP_STORE_BYTES: usize = 4 * 1024 * 1024;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_REFUSALS: usize = 64;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_REFUSAL_BYTES: usize = 8192;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_KEY_CHARS: usize = 96;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_VALUE_CHARS: usize = 64;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_REASON_CHARS: usize = 160;

#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RefusalKind {
    Line = 0,
    Knob = 1,
    Window = 2,
    Card = 3,
    Style = 4,
    Model = 5,
    Held = 6,
    Property = 7,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PolicyLineSpan {
    pub line_start: u32,
    pub line_len: u32,
    pub key_start: u32,
    pub key_len: u32,
    pub val_start: u32,
    pub val_len: u32,
    pub has_eq: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RefusalEntry {
    pub seq: i32,
    pub kind: RefusalKind,
    pub key: Vec<u8>,
    pub value: Vec<u8>,
    pub reason: Vec<u8>,
    /// The cause is the player's own machine (a typeface not installed): listed by `/policy`, never relayed to the
    /// server, which could otherwise probe local state one refusal at a time.
    pub local_only: bool,
}

#[derive(Clone, Debug, Default)]
pub struct RefusalRing {
    pub entries: Vec<RefusalEntry>,
    pub held_bytes: usize,
    pub dropped: usize,
    pub last_seq: i32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PropEntry {
    pub key_lower: Vec<u8>,
    pub key_orig: Vec<u8>,
    pub value: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StampEntry {
    pub key_lower: Vec<u8>,
    pub epoch: i32,
}

#[derive(Clone, Debug)]
pub struct PropStore {
    pub props: Vec<PropEntry>,
    pub stamps: Vec<StampEntry>,
    pub held_bytes: usize,
    pub epoch: i32,
    pub session: i32,
    pub max_props: usize,
    pub max_stamps: usize,
    pub max_bytes: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrefixItem {
    pub prefix_orig: Vec<u8>,
    pub prefix_lower: Vec<u8>,
    pub slot: u32,
}

#[derive(Clone, Debug, Default)]
pub struct PrefixMatcher {
    pub items: Vec<PrefixItem>,
}

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExRefusalKind(RefusalKind);

    #[verifier::external_type_specification]
    pub struct ExPolicyLineSpan(PolicyLineSpan);

    #[verifier::external_type_specification]
    pub struct ExRefusalEntry(RefusalEntry);

    #[verifier::external_type_specification]
    pub struct ExRefusalRing(RefusalRing);

    #[verifier::external_type_specification]
    pub struct ExPropEntry(PropEntry);

    #[verifier::external_type_specification]
    pub struct ExStampEntry(StampEntry);

    #[verifier::external_type_specification]
    pub struct ExPropStore(PropStore);

    #[verifier::external_type_specification]
    pub struct ExPrefixItem(PrefixItem);

    #[verifier::external_type_specification]
    pub struct ExPrefixMatcher(PrefixMatcher);

    pub open spec fn spec_ascii_lower(b: u8) -> u8 {
        if b'A' <= b && b <= b'Z' { (b + 32) as u8 } else { b }
    }

    pub open spec fn spec_entry_bytes(e: RefusalEntry) -> nat {
        e.key@.len() + e.value@.len() + e.reason@.len()
    }

    pub open spec fn spec_sum_bytes(s: Seq<RefusalEntry>) -> nat
        decreases s.len(),
    {
        if s.len() == 0 {
            0nat
        } else {
            spec_sum_bytes(s.drop_last()) + spec_entry_bytes(s.last())
        }
    }

    pub open spec fn refusal_entry_bounded(e: RefusalEntry) -> bool {
        e.key@.len() <= MAX_KEY_CHARS * 4
            && e.value@.len() <= MAX_VALUE_CHARS * 4
            && e.reason@.len() <= MAX_REASON_CHARS * 4
    }

    pub open spec fn refusal_ring_wf(r: &RefusalRing) -> bool {
        r.entries@.len() <= MAX_REFUSALS
            && (r.held_bytes as nat) <= (MAX_REFUSAL_BYTES as nat)
            && (r.held_bytes as nat) == spec_sum_bytes(r.entries@)
            && r.last_seq >= 0
            && (forall|i: int| 0 <= i < r.entries@.len() ==> refusal_entry_bounded(r.entries@[i]))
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

    pub open spec fn props_sorted(props: Seq<PropEntry>) -> bool {
        forall|i: int, j: int|
            0 <= i < j < props.len() ==> spec_bytes_lt(props[i].key_lower@, props[j].key_lower@)
    }

    pub open spec fn stamps_sorted(stamps: Seq<StampEntry>) -> bool {
        forall|i: int, j: int|
            0 <= i < j < stamps.len() ==> spec_bytes_lt(stamps[i].key_lower@, stamps[j].key_lower@)
    }

    pub open spec fn spec_prop_entry_bytes(e: PropEntry) -> nat {
        e.key_orig@.len() + e.value@.len()
    }

    pub open spec fn spec_prop_sum_bytes(s: Seq<PropEntry>) -> nat
        decreases s.len(),
    {
        if s.len() == 0 {
            0nat
        } else {
            spec_prop_sum_bytes(s.drop_last()) + spec_prop_entry_bytes(s.last())
        }
    }

    pub open spec fn prop_entry_bounded(e: PropEntry) -> bool {
        e.key_lower@.len() == e.key_orig@.len()
            && e.key_orig@.len() <= MAX_PROP_KEY_BYTES
            && e.value@.len() <= MAX_PROP_VALUE_BYTES
    }

    pub open spec fn prop_store_wf(s: &PropStore) -> bool {
        s.max_props <= s.max_stamps
            && s.max_stamps <= (usize::MAX / 2)
            && s.max_bytes <= (usize::MAX / 2)
            && s.props@.len() <= s.max_props
            && s.stamps@.len() <= s.max_stamps
            && (s.held_bytes as nat) <= (s.max_bytes as nat)
            && (s.held_bytes as nat) == spec_prop_sum_bytes(s.props@)
            && (forall|i: int| 0 <= i < s.props@.len() ==> prop_entry_bounded(s.props@[i]))
            && (forall|i: int| 0 <= i < s.stamps@.len() ==> s.stamps@[i].key_lower@.len() <= MAX_PROP_KEY_BYTES)
            && props_sorted(s.props@)
            && stamps_sorted(s.stamps@)
            && s.epoch >= 0
            && s.session >= 0
    }

    pub open spec fn prefix_matcher_wf(m: &PrefixMatcher) -> bool {
        (forall|i: int| 0 <= i < m.items@.len() ==> m.items@[i].prefix_lower@.len() > 0)
            && (forall|i: int, j: int|
                0 <= i < j < m.items@.len() ==>
                    m.items@[i].prefix_lower@.len() >= m.items@[j].prefix_lower@.len())
    }

    proof fn lemma_bytes_lt_irrefl(a: Seq<u8>)
        ensures
            !spec_bytes_lt(a, a),
        decreases a.len(),
    {
        if a.len() > 0 {
            lemma_bytes_lt_irrefl(a.subrange(1, a.len() as int));
        }
    }

    proof fn lemma_bytes_lt_trans(a: Seq<u8>, b: Seq<u8>, c: Seq<u8>)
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

    proof fn lemma_sum_bytes_push(s: Seq<RefusalEntry>, e: RefusalEntry)
        ensures
            spec_sum_bytes(s.push(e)) == spec_sum_bytes(s) + spec_entry_bytes(e),
    {
        let p = s.push(e);
        assert(p.drop_last() =~= s);
        assert(p.last() == e);
    }

    proof fn lemma_sum_bytes_remove(s: Seq<RefusalEntry>, idx: int)
        requires
            0 <= idx < s.len(),
        ensures
            spec_sum_bytes(s.remove(idx)) + spec_entry_bytes(s[idx]) == spec_sum_bytes(s),
            spec_sum_bytes(s.remove(idx)) <= spec_sum_bytes(s),
        decreases s.len(),
    {
        let rem = s.remove(idx);
        if idx == s.len() - 1 {
            assert(rem =~= s.drop_last());
        } else {
            let d = s.drop_last();
            assert(rem.len() == s.len() - 1);
            assert(rem.last() == s.last());
            assert(rem.drop_last() =~= d.remove(idx));
            lemma_sum_bytes_remove(d, idx);
        }
    }

    proof fn lemma_sum_bytes_elem_le(s: Seq<RefusalEntry>, idx: int)
        requires
            0 <= idx < s.len(),
        ensures
            spec_entry_bytes(s[idx]) <= spec_sum_bytes(s),
    {
        lemma_sum_bytes_remove(s, idx);
    }

    proof fn lemma_prop_sum_bytes_push(s: Seq<PropEntry>, e: PropEntry)
        ensures
            spec_prop_sum_bytes(s.push(e)) == spec_prop_sum_bytes(s) + spec_prop_entry_bytes(e),
    {
        let p = s.push(e);
        assert(p.drop_last() =~= s);
        assert(p.last() == e);
    }

    proof fn lemma_prop_sum_bytes_remove(s: Seq<PropEntry>, idx: int)
        requires
            0 <= idx < s.len(),
        ensures
            spec_prop_sum_bytes(s.remove(idx)) + spec_prop_entry_bytes(s[idx]) == spec_prop_sum_bytes(s),
            spec_prop_sum_bytes(s.remove(idx)) <= spec_prop_sum_bytes(s),
        decreases s.len(),
    {
        let rem = s.remove(idx);
        if idx == s.len() - 1 {
            assert(rem =~= s.drop_last());
        } else {
            let d = s.drop_last();
            assert(rem.len() == s.len() - 1);
            assert(rem.last() == s.last());
            assert(rem.drop_last() =~= d.remove(idx));
            lemma_prop_sum_bytes_remove(d, idx);
        }
    }

    proof fn lemma_prop_sum_bytes_insert(s: Seq<PropEntry>, idx: int, e: PropEntry)
        requires
            0 <= idx <= s.len(),
        ensures
            spec_prop_sum_bytes(s.insert(idx, e)) == spec_prop_sum_bytes(s) + spec_prop_entry_bytes(e),
        decreases s.len(),
    {
        let ins = s.insert(idx, e);
        if idx == s.len() {
            assert(ins =~= s.push(e));
            lemma_prop_sum_bytes_push(s, e);
        } else {
            let d = s.drop_last();
            assert(ins.len() == s.len() + 1);
            assert(ins.last() == s.last());
            assert(ins.drop_last() =~= d.insert(idx, e));
            lemma_prop_sum_bytes_insert(d, idx, e);
        }
    }

    proof fn lemma_prop_sum_bytes_update(s: Seq<PropEntry>, idx: int, e: PropEntry)
        requires
            0 <= idx < s.len(),
        ensures
            spec_prop_sum_bytes(s.update(idx, e)) + spec_prop_entry_bytes(s[idx])
                == spec_prop_sum_bytes(s) + spec_prop_entry_bytes(e),
        decreases s.len(),
    {
        let upd = s.update(idx, e);
        if idx == s.len() - 1 {
            assert(upd.drop_last() =~= s.drop_last());
            assert(upd.last() == e);
        } else {
            let d = s.drop_last();
            assert(upd.last() == s.last());
            assert(upd.drop_last() =~= d.update(idx, e));
            lemma_prop_sum_bytes_update(d, idx, e);
        }
    }

    proof fn lemma_prop_sum_bytes_subrange_step(s: Seq<PropEntry>, i: int)
        requires
            0 <= i < s.len(),
        ensures
            spec_prop_sum_bytes(s.subrange(0, i + 1))
                == spec_prop_sum_bytes(s.subrange(0, i)) + spec_prop_entry_bytes(s[i]),
    {
        let next = s.subrange(0, i + 1);
        assert(next.drop_last() =~= s.subrange(0, i));
        assert(next.last() == s[i]);
    }

    proof fn lemma_prop_sum_bytes_subrange_le(s: Seq<PropEntry>, i: int)
        requires
            0 <= i <= s.len(),
        ensures
            spec_prop_sum_bytes(s.subrange(0, i)) <= spec_prop_sum_bytes(s),
        decreases s.len() - i,
    {
        if i == s.len() {
            assert(s.subrange(0, i) =~= s);
        } else {
            lemma_prop_sum_bytes_subrange_step(s, i);
            lemma_prop_sum_bytes_subrange_le(s, i + 1);
        }
    }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r => ensures true))]
pub fn refusal_kind_from_u8(v: u8) -> RefusalKind {
    match v {
        0 => RefusalKind::Line,
        1 => RefusalKind::Knob,
        2 => RefusalKind::Window,
        3 => RefusalKind::Card,
        4 => RefusalKind::Style,
        5 => RefusalKind::Model,
        6 => RefusalKind::Held,
        _ => RefusalKind::Property,
    }
}

impl RefusalKind {
    #[inline]
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn from_u8(v: u8) -> Self {
        refusal_kind_from_u8(v)
    }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == spec_ascii_lower(b),
))]
const fn ascii_lower(b: u8) -> u8 {
    if b >= b'A' && b <= b'Z' { b + 32 } else { b }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r => ensures true))]
const fn is_ws(b: u8) -> bool {
    b == b' ' || b == b'\t' || b == b'\r' || b == 0x0b || b == 0x0c
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r => ensures true))]
const fn refusal_kind_to_u8(k: RefusalKind) -> u8 {
    match k {
        RefusalKind::Line => 0,
        RefusalKind::Knob => 1,
        RefusalKind::Window => 2,
        RefusalKind::Card => 3,
        RefusalKind::Style => 4,
        RefusalKind::Model => 5,
        RefusalKind::Held => 6,
        RefusalKind::Property => 7,
    }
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

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r => ensures true))]
const fn sanitize_byte(b: u8) -> u8 {
    if b < b' ' || b == b';' { b' ' } else { b }
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (a@.len() == b@.len()
            && forall|k: int| 0 <= k < a@.len() ==> spec_ascii_lower(a@[k]) == spec_ascii_lower(b@[k])),
))]
fn ascii_eq_ignore_case(a: &[u8], b: &[u8]) -> bool {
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
        r == true <==> a@ =~= b@,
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
        (r < 0) <==> spec_bytes_lt(a@, b@),
        (r > 0) <==> spec_bytes_lt(b@, a@),
        (r == 0) <==> (a@ =~= b@),
))]
fn bytes_cmp(a: &[u8], b: &[u8]) -> i8 {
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

#[cfg(verus_keep_ghost)]
verus! {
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
            let a1 = a.subrange(1, a.len() as int);
            let b1 = b.subrange(1, b.len() as int);
            proof_cmp_at_mismatch(a1, b1, i - 1);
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
            let a1 = a.subrange(1, a.len() as int);
            let b1 = b.subrange(1, b.len() as int);
            proof_cmp_at_prefix(a1, b1, m - 1);
        }
    }
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (prefix@.len() <= s@.len()
            && forall|k: int| 0 <= k < prefix@.len() ==> spec_ascii_lower(s@[k]) == spec_ascii_lower(prefix@[k])),
))]
pub fn ascii_starts_with_ignore_case(s: &[u8], prefix: &[u8]) -> bool {
    if s.len() < prefix.len() {
        return false;
    }
    let mut i: usize = 0;
    while i < prefix.len() {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= prefix.len(),
                prefix.len() <= s.len(),
                forall|k: int| 0 <= k < i ==> spec_ascii_lower(s@[k]) == spec_ascii_lower(prefix@[k]),
            ]);
            verus_builtin::decreases(prefix.len() - i);
        });
        if ascii_lower(s[i]) != ascii_lower(prefix[i]) {
            return false;
        }
        i += 1;
    }
    true
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r@.len() == s@.len(),
        forall|i: int| 0 <= i < r@.len() ==> r@[i] == spec_ascii_lower(s@[i]),
))]
pub fn ascii_to_lower(s: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(s.len());
    let mut i: usize = 0;
    while i < s.len() {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= s.len(),
                out@.len() == i,
                forall|k: int| 0 <= k < i ==> out@[k] == spec_ascii_lower(s@[k]),
            ]);
            verus_builtin::decreases(s.len() - i);
        });
        out.push(ascii_lower(s[i]));
        i += 1;
    }
    out
}

/// Prefix classifier matching `PolicyRefusals.KindOf`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r => ensures true))]
pub fn refusal_kind_of(key: &[u8]) -> RefusalKind {
    if ascii_starts_with_ignore_case(key, b"model.") {
        RefusalKind::Model
    } else if ascii_starts_with_ignore_case(key, b"nui.") {
        RefusalKind::Window
    } else if ascii_starts_with_ignore_case(key, b"cardstyle")
        || ascii_starts_with_ignore_case(key, b"nameplatestyle")
    {
        RefusalKind::Style
    } else if ascii_starts_with_ignore_case(key, b"card.") {
        RefusalKind::Card
    } else if ascii_starts_with_ignore_case(key, b"held.") {
        RefusalKind::Held
    } else {
        RefusalKind::Property
    }
}

/// Sanitize (`< ' '` or `';'` -> `' '`) and truncate `raw` to at most `max_chars` UTF-8 scalars.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        max_chars <= 1024,
    ensures
        r@.len() <= max_chars * 4,
))]
pub fn sanitize_truncate_utf8(raw: &[u8], max_chars: usize) -> Vec<u8> {
    let cap = max_chars * 4;
    let init_cap = if raw.len() < cap { raw.len() } else { cap };
    let mut out = Vec::with_capacity(init_cap);
    let mut i: usize = 0;
    let mut chars: usize = 0;
    while i < raw.len() && chars < max_chars {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= raw.len(),
                chars <= max_chars,
                max_chars <= 1024,
                out@.len() <= chars * 4,
            ]);
            verus_builtin::decreases(raw.len() - i);
        });
        let b = raw[i];
        if b < 0x80 {
            out.push(sanitize_byte(b));
            i += 1;
            chars += 1;
        } else if (b & 0xE0) == 0xC0 && raw.len() - i > 1 && (raw[i + 1] & 0xC0) == 0x80 {
            out.push(b);
            out.push(raw[i + 1]);
            i += 2;
            chars += 1;
        } else if (b & 0xF0) == 0xE0
            && raw.len() - i > 2
            && (raw[i + 1] & 0xC0) == 0x80
            && (raw[i + 2] & 0xC0) == 0x80
        {
            out.push(b);
            out.push(raw[i + 1]);
            out.push(raw[i + 2]);
            i += 3;
            chars += 1;
        } else if (b & 0xF8) == 0xF0
            && raw.len() - i > 3
            && (raw[i + 1] & 0xC0) == 0x80
            && (raw[i + 2] & 0xC0) == 0x80
            && (raw[i + 3] & 0xC0) == 0x80
        {
            out.push(b);
            out.push(raw[i + 1]);
            out.push(raw[i + 2]);
            out.push(raw[i + 3]);
            i += 4;
            chars += 1;
        } else {
            out.push(sanitize_byte(b));
            i += 1;
            chars += 1;
        }
    }
    out
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        refusal_ring_wf(&r),
        r.entries@.len() == 0,
        r.dropped == 0,
        r.last_seq == 0,
))]
pub fn refusal_ring_new() -> RefusalRing {
    RefusalRing {
        entries: Vec::new(),
        held_bytes: 0,
        dropped: 0,
        last_seq: 0,
    }
}

impl RefusalRing {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn new() -> Self {
        refusal_ring_new()
    }

    /// Add or replace the refusal for `key`; `local_only` keeps it off the relay to the server (see
    /// [`RefusalEntry::local_only`]). Returns `false` with no state mutation if an identical refusal is held.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            refusal_ring_wf(old(self)),
        ensures
            refusal_ring_wf(final(self)),
            !r ==> (final(self).entries@ =~= old(self).entries@ && final(self).last_seq == old(self).last_seq && final(self).dropped == old(self).dropped),
            r ==> (final(self).entries@.len() >= 1 && final(self).entries@[final(self).entries@.len() - 1].kind == kind),
    ))]
    pub fn add(
        &mut self,
        kind: RefusalKind,
        key: &[u8],
        value: &[u8],
        reason: &[u8],
        local_only: bool,
    ) -> bool {
        let sk = sanitize_truncate_utf8(key, MAX_KEY_CHARS);
        let sv = sanitize_truncate_utf8(value, MAX_VALUE_CHARS);
        let sr = sanitize_truncate_utf8(reason, MAX_REASON_CHARS);

        let mut i: usize = 0;
        let n = self.entries.len();
        let mut match_idx: Option<usize> = None;
        while i < n && match_idx.is_none() {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    i <= n,
                    n == self.entries.len(),
                    refusal_ring_wf(self),
                    self.entries@ =~= old(self).entries@,
                    self.held_bytes == old(self).held_bytes,
                    self.last_seq == old(self).last_seq,
                    self.dropped == old(self).dropped,
                    match match_idx { Some(rm) => rm < n, None => true },
                ]);
                verus_builtin::decreases(n - i);
            });
            if ascii_eq_ignore_case(&self.entries[i].key, &sk) {
                if refusal_kind_to_u8(self.entries[i].kind) == refusal_kind_to_u8(kind)
                    && self.entries[i].local_only == local_only
                    && bytes_eq(&self.entries[i].value, &sv)
                    && bytes_eq(&self.entries[i].reason, &sr)
                {
                    return false;
                }
                match_idx = Some(i);
            }
            i += 1;
        }
        if let Some(rm) = match_idx {
            let removed_bytes =
                self.entries[rm].key.len() + self.entries[rm].value.len() + self.entries[rm].reason.len();
            #[cfg(verus_keep_ghost)]
            proof! {
                lemma_sum_bytes_remove(self.entries@, rm as int);
            }
            self.held_bytes = self.held_bytes - removed_bytes;
            self.entries.remove(rm);
        }

        let next_seq = if self.last_seq < i32::MAX {
            self.last_seq + 1
        } else {
            1
        };
        self.last_seq = next_seq;
        let entry = RefusalEntry {
            seq: next_seq,
            kind,
            key: sk,
            value: sv,
            reason: sr,
            local_only,
        };
        let add_bytes = entry.key.len() + entry.value.len() + entry.reason.len();
        #[cfg(verus_keep_ghost)]
        proof! {
            lemma_sum_bytes_push(self.entries@, entry);
        }
        self.entries.push(entry);
        self.held_bytes = self.held_bytes + add_bytes;

        while self.entries.len() > MAX_REFUSALS || self.held_bytes > MAX_REFUSAL_BYTES {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    self.entries@.len() > 0,
                    self.entries@.len() <= MAX_REFUSALS + 1,
                    (self.held_bytes as nat) == spec_sum_bytes(self.entries@),
                    (self.held_bytes as nat) <= (MAX_REFUSAL_BYTES + 1280) as nat,
                    self.last_seq >= 0,
                    forall|k: int| 0 <= k < self.entries@.len() ==> refusal_entry_bounded(self.entries@[k]),
                    self.entries@[self.entries@.len() - 1].kind == kind,
                ]);
                verus_builtin::decreases(self.entries.len());
            });
            #[cfg(verus_keep_ghost)]
            proof! {
                if self.entries.len() == 1 {
                    lemma_sum_bytes_remove(self.entries@, 0);
                    assert(self.entries@.remove(0).len() == 0);
                    assert(self.entries@.remove(0) =~= Seq::empty());
                    assert(spec_sum_bytes(self.entries@) == spec_entry_bytes(self.entries@[0]));
                    assert(false);
                }
                assert(self.entries@.len() >= 2);
            }
            let head_bytes =
                self.entries[0].key.len() + self.entries[0].value.len() + self.entries[0].reason.len();
            #[cfg(verus_keep_ghost)]
            proof! {
                lemma_sum_bytes_remove(self.entries@, 0);
            }
            self.held_bytes = self.held_bytes - head_bytes;
            self.entries.remove(0);
            if self.dropped < usize::MAX {
                self.dropped += 1;
            }
        }
        true
    }

    /// Forget any refusal whose key matches `key` (ASCII case-insensitive).
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            refusal_ring_wf(old(self)),
        ensures
            refusal_ring_wf(final(self)),
            final(self).entries@.len() <= old(self).entries@.len(),
    ))]
    pub fn forget(&mut self, key: &[u8]) {
        let mut i = self.entries.len();
        while i > 0 {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    i <= self.entries.len(),
                    self.entries@.len() <= old(self).entries@.len(),
                    refusal_ring_wf(self),
                ]);
                verus_builtin::decreases(i);
            });
            i -= 1;
            if ascii_eq_ignore_case(&self.entries[i].key, key) {
                let b = self.entries[i].key.len() + self.entries[i].value.len() + self.entries[i].reason.len();
                #[cfg(verus_keep_ghost)]
                proof! {
                    lemma_sum_bytes_remove(self.entries@, i as int);
                }
                self.held_bytes = self.held_bytes - b;
                self.entries.remove(i);
            }
        }
    }

    /// Forget all entries starting with `prefix`; empty prefix resets the entire ring (new session).
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            refusal_ring_wf(old(self)),
        ensures
            refusal_ring_wf(final(self)),
            prefix@.len() == 0 ==> (final(self).entries@.len() == 0 && final(self).dropped == 0 && final(self).last_seq == 0),
    ))]
    pub fn forget_prefix(&mut self, prefix: &[u8]) {
        if prefix.is_empty() {
            self.entries.clear();
            self.held_bytes = 0;
            self.dropped = 0;
            self.last_seq = 0;
            return;
        }
        let mut i = self.entries.len();
        while i > 0 {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    i <= self.entries.len(),
                    refusal_ring_wf(self),
                ]);
                verus_builtin::decreases(i);
            });
            i -= 1;
            if ascii_starts_with_ignore_case(&self.entries[i].key, prefix) {
                let b = self.entries[i].key.len() + self.entries[i].value.len() + self.entries[i].reason.len();
                #[cfg(verus_keep_ghost)]
                proof! {
                    lemma_sum_bytes_remove(self.entries@, i as int);
                }
                self.held_bytes = self.held_bytes - b;
                self.entries.remove(i);
            }
        }
    }
}

#[cfg(verus_keep_ghost)]
verus! {
    proof fn lemma_insert_keeps_props_sorted(
        old_s: Seq<PropEntry>,
        new_s: Seq<PropEntry>,
        pos: int,
        entry: PropEntry,
    )
        requires
            props_sorted(old_s),
            0 <= pos <= old_s.len(),
            new_s =~= old_s.insert(pos, entry),
            forall|i: int| 0 <= i < pos ==> spec_bytes_lt(old_s[i].key_lower@, entry.key_lower@),
            forall|i: int| pos <= i < old_s.len() ==> spec_bytes_lt(entry.key_lower@, old_s[i].key_lower@),
        ensures
            props_sorted(new_s),
    {
        assert forall|i: int, j: int| 0 <= i < j < new_s.len()
            implies spec_bytes_lt(new_s[i].key_lower@, new_s[j].key_lower@) by {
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

    proof fn lemma_insert_keeps_stamps_sorted(
        old_s: Seq<StampEntry>,
        new_s: Seq<StampEntry>,
        pos: int,
        entry: StampEntry,
    )
        requires
            stamps_sorted(old_s),
            0 <= pos <= old_s.len(),
            new_s =~= old_s.insert(pos, entry),
            forall|i: int| 0 <= i < pos ==> spec_bytes_lt(old_s[i].key_lower@, entry.key_lower@),
            forall|i: int| pos <= i < old_s.len() ==> spec_bytes_lt(entry.key_lower@, old_s[i].key_lower@),
        ensures
            stamps_sorted(new_s),
    {
        assert forall|i: int, j: int| 0 <= i < j < new_s.len()
            implies spec_bytes_lt(new_s[i].key_lower@, new_s[j].key_lower@) by {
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

    proof fn lemma_remove_keeps_props_sorted(old_s: Seq<PropEntry>, new_s: Seq<PropEntry>, pos: int)
        requires
            props_sorted(old_s),
            0 <= pos < old_s.len(),
            new_s =~= old_s.remove(pos),
        ensures
            props_sorted(new_s),
    {
        assert forall|i: int, j: int| 0 <= i < j < new_s.len()
            implies spec_bytes_lt(new_s[i].key_lower@, new_s[j].key_lower@) by {
            let oi = if i < pos { i } else { i + 1 };
            let oj = if j < pos { j } else { j + 1 };
            assert(new_s[i] == old_s[oi] && new_s[j] == old_s[oj]);
        };
    }
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        props_sorted(props@),
    ensures
        match r {
            Ok(idx) => idx < props@.len() && props@[idx as int].key_lower@ =~= key_lower@,
            Err(ins) => ins <= props@.len()
                && (forall|k: int| 0 <= k < ins ==> spec_bytes_lt(props@[k].key_lower@, key_lower@))
                && (forall|k: int| ins <= k < props@.len() ==> spec_bytes_lt(key_lower@, props@[k].key_lower@)),
        },
))]
fn find_prop_slot(props: &[PropEntry], key_lower: &[u8]) -> Result<usize, usize> {
    let mut lo: usize = 0;
    let mut hi: usize = props.len();
    while lo < hi {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                lo <= hi <= props.len(),
                props_sorted(props@),
                forall|k: int| 0 <= k < lo ==> spec_bytes_lt(props@[k].key_lower@, key_lower@),
                forall|k: int| hi <= k < props.len() ==> spec_bytes_lt(key_lower@, props@[k].key_lower@),
            ]);
            verus_builtin::decreases(hi - lo);
        });
        let mid = lo + (hi - lo) / 2;
        let c = bytes_cmp(&props[mid].key_lower, key_lower);
        if c < 0 {
            #[cfg(verus_keep_ghost)]
            proof! {
                assert forall|k: int| 0 <= k < mid + 1 implies spec_bytes_lt(props@[k].key_lower@, key_lower@) by {
                    if k < mid {
                        lemma_bytes_lt_trans(props@[k].key_lower@, props@[mid as int].key_lower@, key_lower@);
                    }
                };
            }
            lo = mid + 1;
        } else if c > 0 {
            #[cfg(verus_keep_ghost)]
            proof! {
                assert forall|k: int| mid <= k < props.len() implies spec_bytes_lt(key_lower@, props@[k].key_lower@) by {
                    if k > mid {
                        lemma_bytes_lt_trans(key_lower@, props@[mid as int].key_lower@, props@[k].key_lower@);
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

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        stamps_sorted(stamps@),
    ensures
        match r {
            Ok(idx) => idx < stamps@.len() && stamps@[idx as int].key_lower@ =~= key_lower@,
            Err(ins) => ins <= stamps@.len()
                && (forall|k: int| 0 <= k < ins ==> spec_bytes_lt(stamps@[k].key_lower@, key_lower@))
                && (forall|k: int| ins <= k < stamps.len() ==> spec_bytes_lt(key_lower@, stamps@[k].key_lower@)),
        },
))]
fn find_stamp_slot(stamps: &[StampEntry], key_lower: &[u8]) -> Result<usize, usize> {
    let mut lo: usize = 0;
    let mut hi: usize = stamps.len();
    while lo < hi {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                lo <= hi <= stamps.len(),
                stamps_sorted(stamps@),
                forall|k: int| 0 <= k < lo ==> spec_bytes_lt(stamps@[k].key_lower@, key_lower@),
                forall|k: int| hi <= k < stamps.len() ==> spec_bytes_lt(key_lower@, stamps@[k].key_lower@),
            ]);
            verus_builtin::decreases(hi - lo);
        });
        let mid = lo + (hi - lo) / 2;
        let c = bytes_cmp(&stamps[mid].key_lower, key_lower);
        if c < 0 {
            #[cfg(verus_keep_ghost)]
            proof! {
                assert forall|k: int| 0 <= k < mid + 1 implies spec_bytes_lt(stamps@[k].key_lower@, key_lower@) by {
                    if k < mid {
                        lemma_bytes_lt_trans(stamps@[k].key_lower@, stamps@[mid as int].key_lower@, key_lower@);
                    }
                };
            }
            lo = mid + 1;
        } else if c > 0 {
            #[cfg(verus_keep_ghost)]
            proof! {
                assert forall|k: int| mid <= k < stamps.len() implies spec_bytes_lt(key_lower@, stamps@[k].key_lower@) by {
                    if k > mid {
                        lemma_bytes_lt_trans(key_lower@, stamps@[mid as int].key_lower@, stamps@[k].key_lower@);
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

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        max_props <= max_stamps,
        max_stamps <= (usize::MAX / 2),
        max_bytes <= (usize::MAX / 2),
    ensures
        prop_store_wf(&r),
        r.props@.len() == 0,
        r.stamps@.len() == 0,
))]
pub fn prop_store_with_byte_limit(max_props: usize, max_stamps: usize, max_bytes: usize) -> PropStore {
    PropStore {
        props: Vec::new(),
        stamps: Vec::new(),
        held_bytes: 0,
        epoch: 0,
        session: 0,
        max_props,
        max_stamps,
        max_bytes,
    }
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        max_props <= max_stamps,
        max_stamps <= (usize::MAX / 2),
    ensures
        prop_store_wf(&r),
        r.props@.len() == 0,
        r.stamps@.len() == 0,
))]
pub fn prop_store_with_limits(max_props: usize, max_stamps: usize) -> PropStore {
    prop_store_with_byte_limit(max_props, max_stamps, MAX_PROP_STORE_BYTES)
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        prop_store_wf(&r),
))]
pub fn prop_store_new() -> PropStore {
    prop_store_with_limits(MAX_PROPS, MAX_STAMPS)
}

impl PropStore {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn with_byte_limit(max_props: usize, max_stamps: usize, max_bytes: usize) -> Self {
        prop_store_with_byte_limit(max_props, max_stamps, max_bytes)
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn with_limits(max_props: usize, max_stamps: usize) -> Self {
        prop_store_with_limits(max_props, max_stamps)
    }

    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn new() -> Self {
        prop_store_new()
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            prop_store_wf(old(self)),
        ensures
            prop_store_wf(final(self)),
            final(self).props@ =~= old(self).props@,
            final(self).stamps@ =~= old(self).stamps@,
    ))]
    pub fn bump_epoch(&mut self) -> i32 {
        self.epoch = if self.epoch < i32::MAX { self.epoch + 1 } else { 1 };
        self.epoch
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            prop_store_wf(old(self)),
        ensures
            prop_store_wf(final(self)),
            final(self).props@ =~= old(self).props@,
            final(self).stamps@ =~= old(self).stamps@,
    ))]
    pub fn bump_session(&mut self) -> i32 {
        self.session = if self.session < i32::MAX { self.session + 1 } else { 1 };
        self.session
    }

    /// Garbage-collect stamps whose keys are no longer held in `props` using sorted merge.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            prop_store_wf(old(self)),
        ensures
            prop_store_wf(final(self)),
            final(self).stamps@.len() <= final(self).props@.len(),
            final(self).props@ =~= old(self).props@,
    ))]
    fn forget_stamps(&mut self) {
        let mut kept: Vec<StampEntry> = Vec::new();
        let mut si: usize = 0;
        let mut pi: usize = 0;
        while si < self.stamps.len() && pi < self.props.len() {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    si <= self.stamps.len(),
                    pi <= self.props.len(),
                    kept@.len() <= pi,
                    stamps_sorted(self.stamps@),
                    props_sorted(self.props@),
                    stamps_sorted(kept@),
                    forall|k: int| 0 <= k < self.stamps@.len() ==> self.stamps@[k].key_lower@.len() <= MAX_PROP_KEY_BYTES,
                    forall|k: int| 0 <= k < kept@.len() ==> kept@[k].key_lower@.len() <= MAX_PROP_KEY_BYTES,
                    forall|k: int| 0 <= k < kept@.len() ==>
                        spec_bytes_lt(kept@[k].key_lower@, self.stamps@[si as int].key_lower@)
                            || (si == self.stamps.len()),
                ]);
                verus_builtin::decreases((self.stamps.len() - si) + (self.props.len() - pi));
            });
            let c = bytes_cmp(&self.stamps[si].key_lower, &self.props[pi].key_lower);
            if c < 0 {
                #[cfg(verus_keep_ghost)]
                proof! {
                    if si + 1 < self.stamps.len() {
                        assert forall|k: int| 0 <= k < kept@.len()
                            implies spec_bytes_lt(kept@[k].key_lower@, self.stamps@[(si + 1) as int].key_lower@) by {
                            lemma_bytes_lt_trans(
                                kept@[k].key_lower@,
                                self.stamps@[si as int].key_lower@,
                                self.stamps@[(si + 1) as int].key_lower@,
                            );
                        };
                    }
                }
                si += 1;
            } else if c > 0 {
                pi += 1;
            } else {
                let entry = StampEntry {
                    key_lower: clone_bytes(&self.stamps[si].key_lower),
                    epoch: self.stamps[si].epoch,
                };
                #[cfg(verus_keep_ghost)]
                proof! {
                    if si + 1 < self.stamps.len() {
                        assert forall|k: int| 0 <= k < kept@.len()
                            implies spec_bytes_lt(kept@[k].key_lower@, self.stamps@[(si + 1) as int].key_lower@) by {
                            lemma_bytes_lt_trans(
                                kept@[k].key_lower@,
                                self.stamps@[si as int].key_lower@,
                                self.stamps@[(si + 1) as int].key_lower@,
                            );
                        };
                    }
                }
                kept.push(entry);
                si += 1;
                pi += 1;
            }
        }
        self.stamps = kept;
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            prop_store_wf(old(self)),
            key_lower@.len() <= MAX_PROP_KEY_BYTES,
        ensures
            prop_store_wf(final(self)),
            final(self).props@ =~= old(self).props@,
    ))]
    fn set_stamp(&mut self, key_lower: Vec<u8>, epoch_val: i32) {
        match find_stamp_slot(&self.stamps, &key_lower) {
            Ok(idx) => {
                let kl = clone_bytes(&self.stamps[idx].key_lower);
                self.stamps[idx] = StampEntry { key_lower: kl, epoch: epoch_val };
            }
            Err(ins) => {
                if self.stamps.len() >= self.max_stamps {
                    self.forget_stamps();
                    if let Err(ins2) = find_stamp_slot(&self.stamps, &key_lower) {
                        if self.stamps.len() < self.max_stamps {
                            let entry = StampEntry { key_lower, epoch: epoch_val };
                            #[cfg(verus_keep_ghost)]
                            proof! {
                                lemma_insert_keeps_stamps_sorted(self.stamps@, self.stamps@.insert(ins2 as int, entry), ins2 as int, entry);
                            }
                            self.stamps.insert(ins2, entry);
                        }
                    } else if let Ok(idx2) = find_stamp_slot(&self.stamps, &key_lower) {
                        let kl = clone_bytes(&self.stamps[idx2].key_lower);
                        self.stamps[idx2] = StampEntry { key_lower: kl, epoch: epoch_val };
                    }
                } else {
                    let entry = StampEntry { key_lower, epoch: epoch_val };
                    #[cfg(verus_keep_ghost)]
                    proof! {
                        lemma_insert_keeps_stamps_sorted(self.stamps@, self.stamps@.insert(ins as int, entry), ins as int, entry);
                    }
                    self.stamps.insert(ins, entry);
                }
            }
        }
    }

    /// Set or release (`value.is_empty()`) a property key. Returns `false` if key/value exceeds per-entry
    /// byte ceilings, total stored bytes would exceed `max_bytes`, or `max_props` is full for a new key.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            prop_store_wf(old(self)),
        ensures
            prop_store_wf(final(self)),
            !r ==> final(self).props@ =~= old(self).props@,
    ))]
    pub fn set(&mut self, key: &[u8], value: &[u8]) -> bool {
        if key.len() > MAX_PROP_KEY_BYTES || value.len() > MAX_PROP_VALUE_BYTES {
            return false;
        }
        let key_lower = ascii_to_lower(key);
        let slot = find_prop_slot(&self.props, &key_lower);
        if value.is_empty() {
            if let Ok(idx) = slot {
                #[cfg(verus_keep_ghost)]
                proof! {
                    lemma_prop_sum_bytes_remove(self.props@, idx as int);
                    lemma_remove_keeps_props_sorted(self.props@, self.props@.remove(idx as int), idx as int);
                }
                let old_bytes = self.props[idx].key_orig.len() + self.props[idx].value.len();
                self.held_bytes -= old_bytes;
                self.props.remove(idx);
            }
            let e = self.bump_epoch();
            self.set_stamp(key_lower, e);
            return true;
        }
        match slot {
            Ok(idx) => {
                let old_bytes = self.props[idx].key_orig.len() + self.props[idx].value.len();
                let new_bytes = self.props[idx].key_orig.len() + value.len();
                #[cfg(verus_keep_ghost)]
                proof! {
                    lemma_prop_sum_bytes_remove(self.props@, idx as int);
                }
                let base_bytes = self.held_bytes - old_bytes;
                if new_bytes > self.max_bytes - base_bytes {
                    return false;
                }
                let kl = clone_bytes(&self.props[idx].key_lower);
                let ko = clone_bytes(&self.props[idx].key_orig);
                let entry = PropEntry {
                    key_lower: kl,
                    key_orig: ko,
                    value: clone_bytes(value),
                };
                #[cfg(verus_keep_ghost)]
                proof! {
                    lemma_prop_sum_bytes_update(self.props@, idx as int, entry);
                }
                self.held_bytes = base_bytes + new_bytes;
                self.props[idx] = entry;
            }
            Err(ins) => {
                if self.props.len() >= self.max_props {
                    return false;
                }
                let new_bytes = key.len() + value.len();
                if new_bytes > self.max_bytes - self.held_bytes {
                    return false;
                }
                let entry = PropEntry {
                    key_lower: clone_bytes(&key_lower),
                    key_orig: clone_bytes(key),
                    value: clone_bytes(value),
                };
                #[cfg(verus_keep_ghost)]
                proof! {
                    lemma_prop_sum_bytes_insert(self.props@, ins as int, entry);
                    lemma_insert_keeps_props_sorted(self.props@, self.props@.insert(ins as int, entry), ins as int, entry);
                }
                self.held_bytes += new_bytes;
                self.props.insert(ins, entry);
            }
        }
        let e = self.bump_epoch();
        self.set_stamp(key_lower, e);
        true
    }

    /// Release every property matching `prefix` (empty prefix releases all), updating their stamps to `epoch + 1`.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            prop_store_wf(old(self)),
        ensures
            prop_store_wf(final(self)),
            prefix@.len() == 0 ==> final(self).props@.len() == 0,
    ))]
    pub fn release_prefix(&mut self, prefix: &[u8]) {
        let p_lower = ascii_to_lower(prefix);
        let stamp_epoch = if self.epoch < i32::MAX { self.epoch + 1 } else { 1 };
        let mut dropped: Vec<Vec<u8>> = Vec::new();
        let mut kept: Vec<PropEntry> = Vec::with_capacity(self.props.len());
        let mut kept_bytes: usize = 0;
        let mut i: usize = 0;
        while i < self.props.len() {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    i <= self.props.len(),
                    kept@.len() <= i,
                    props_sorted(self.props@),
                    props_sorted(kept@),
                    prop_store_wf(self),
                    (kept_bytes as nat) == spec_prop_sum_bytes(kept@),
                    (kept_bytes as nat) <= spec_prop_sum_bytes(self.props@.subrange(0, i as int)),
                    forall|k: int| 0 <= k < kept@.len() ==> prop_entry_bounded(kept@[k]),
                    forall|k: int| 0 <= k < dropped@.len() ==> dropped@[k]@.len() <= MAX_PROP_KEY_BYTES,
                    forall|k: int| 0 <= k < kept@.len() ==>
                        spec_bytes_lt(kept@[k].key_lower@, self.props@[i as int].key_lower@)
                            || i == self.props.len(),
                    p_lower@.len() == 0 ==> kept@.len() == 0 && kept_bytes == 0,
                ]);
                verus_builtin::decreases(self.props.len() - i);
            });
            #[cfg(verus_keep_ghost)]
            proof! {
                lemma_prop_sum_bytes_subrange_step(self.props@, i as int);
                lemma_prop_sum_bytes_subrange_le(self.props@, (i + 1) as int);
                if i + 1 < self.props.len() {
                    assert forall|k: int| 0 <= k < kept@.len()
                        implies spec_bytes_lt(kept@[k].key_lower@, self.props@[(i + 1) as int].key_lower@) by {
                        lemma_bytes_lt_trans(
                            kept@[k].key_lower@,
                            self.props@[i as int].key_lower@,
                            self.props@[(i + 1) as int].key_lower@,
                        );
                    };
                }
            }
            if ascii_starts_with_ignore_case(&self.props[i].key_lower, &p_lower) {
                dropped.push(clone_bytes(&self.props[i].key_lower));
            } else {
                let entry_bytes = self.props[i].key_orig.len() + self.props[i].value.len();
                let entry = PropEntry {
                    key_lower: clone_bytes(&self.props[i].key_lower),
                    key_orig: clone_bytes(&self.props[i].key_orig),
                    value: clone_bytes(&self.props[i].value),
                };
                #[cfg(verus_keep_ghost)]
                proof! {
                    lemma_prop_sum_bytes_push(kept@, entry);
                }
                kept_bytes += entry_bytes;
                kept.push(entry);
            }
            i += 1;
        }
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(self.props@.subrange(0, self.props@.len() as int) =~= self.props@);
        }
        self.props = kept;
        self.held_bytes = kept_bytes;
        let mut di: usize = 0;
        while di < dropped.len() {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    di <= dropped.len(),
                    prop_store_wf(self),
                    forall|k: int| 0 <= k < dropped@.len() ==> dropped@[k]@.len() <= MAX_PROP_KEY_BYTES,
                    prefix@.len() == 0 ==> self.props@.len() == 0,
                ]);
                verus_builtin::decreases(dropped.len() - di);
            });
            self.set_stamp(clone_bytes(&dropped[di]), stamp_epoch);
            di += 1;
        }
        self.epoch = stamp_epoch;
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            prop_store_wf(old(self)),
        ensures
            prop_store_wf(final(self)),
            final(self).props@.len() == 0,
    ))]
    pub fn clear(&mut self) {
        self.release_prefix(b"");
        self.bump_session();
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            prop_store_wf(self),
        ensures
            true,
    ))]
    pub fn get(&self, key: &[u8]) -> Option<&[u8]> {
        let key_lower = ascii_to_lower(key);
        match find_prop_slot(&self.props, &key_lower) {
            Ok(idx) => Some(&self.props[idx].value),
            Err(_) => None,
        }
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            prop_store_wf(self),
        ensures
            true,
    ))]
    pub fn stamp(&self, key: &[u8]) -> i32 {
        let key_lower = ascii_to_lower(key);
        match find_stamp_slot(&self.stamps, &key_lower) {
            Ok(idx) => self.stamps[idx].epoch,
            Err(_) => 0,
        }
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            prop_store_wf(self),
        ensures
            true,
    ))]
    pub fn has_prefix(&self, prefix: &[u8]) -> bool {
        let mut i: usize = 0;
        while i < self.props.len() {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([i <= self.props.len()]);
                verus_builtin::decreases(self.props.len() - i);
            });
            if ascii_starts_with_ignore_case(&self.props[i].key_lower, prefix) {
                return true;
            }
            i += 1;
        }
        false
    }
}

#[cfg(verus_keep_ghost)]
verus! {
    pub open spec fn bytes_cmp_spec_eq(a: Seq<u8>, b: Seq<u8>) -> bool {
        a =~= b
    }
}

/// Scan a policy payload into trimmed non-empty lines (`MAX_LINES` max), splitting at the first `'='`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        payload@.len() <= u32::MAX as usize,
    ensures
        match r {
            Ok(v) => v@.len() <= MAX_LINES
                && (forall|k: int| 0 <= k < v@.len() ==>
                    v@[k].line_start as int + v@[k].line_len as int <= payload@.len()
                    && v@[k].key_start as int + v@[k].key_len as int <= payload@.len()
                    && v@[k].val_start as int + v@[k].val_len as int <= payload@.len()),
            Err(total) => total > MAX_LINES,
        },
))]
pub fn scan_policy_lines(payload: &[u8]) -> Result<Vec<PolicyLineSpan>, usize> {
    let n = payload.len();
    let mut out: Vec<PolicyLineSpan> = Vec::new();
    let mut pos: usize = 0;
    while pos < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                pos <= n,
                n == payload.len(),
                n <= u32::MAX as usize,
                out@.len() <= MAX_LINES,
                forall|k: int| 0 <= k < out@.len() ==>
                    out@[k].line_start as int + out@[k].line_len as int <= payload@.len()
                    && out@[k].key_start as int + out@[k].key_len as int <= payload@.len()
                    && out@[k].val_start as int + out@[k].val_len as int <= payload@.len(),
            ]);
            verus_builtin::decreases(n - pos);
        });
        let mut nl = pos;
        while nl < n && payload[nl] != b'\n' {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([pos <= nl <= n, n == payload@.len()]);
                verus_builtin::decreases(n - nl);
            });
            nl += 1;
        }
        let mut ls = pos;
        let mut le = nl;
        while ls < le && is_ws(payload[ls]) {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([pos <= ls <= le <= nl, nl <= n, n == payload@.len()]);
                verus_builtin::decreases(le - ls);
            });
            ls += 1;
        }
        while le > ls && is_ws(payload[le - 1]) {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([pos <= ls <= le <= nl, nl <= n, n == payload@.len()]);
                verus_builtin::decreases(le - ls);
            });
            le -= 1;
        }
        if ls < le {
            if out.len() >= MAX_LINES {
                let mut rest_count: usize = out.len() + 1;
                let mut rp = if nl < n { nl + 1 } else { nl };
                while rp < n && rest_count <= usize::MAX - 1 {
                    #[cfg(verus_keep_ghost)]
                    verus_builtin_macros::verus_proof_expr!({
                        verus_builtin::invariant([rp <= n, n == payload@.len(), rest_count > MAX_LINES]);
                        verus_builtin::decreases(n - rp);
                    });
                    let mut rnl = rp;
                    while rnl < n && payload[rnl] != b'\n' {
                        #[cfg(verus_keep_ghost)]
                        verus_builtin_macros::verus_proof_expr!({
                            verus_builtin::invariant([rp <= rnl <= n, n == payload@.len()]);
                            verus_builtin::decreases(n - rnl);
                        });
                        rnl += 1;
                    }
                    let mut rls = rp;
                    while rls < rnl && is_ws(payload[rls]) {
                        #[cfg(verus_keep_ghost)]
                        verus_builtin_macros::verus_proof_expr!({
                            verus_builtin::invariant([rp <= rls <= rnl, rnl <= n, n == payload@.len()]);
                            verus_builtin::decreases(rnl - rls);
                        });
                        rls += 1;
                    }
                    if rls < rnl {
                        rest_count += 1;
                    }
                    rp = if rnl < n { rnl + 1 } else { rnl };
                }
                return Err(rest_count);
            }
            let mut eq = ls;
            while eq < le && payload[eq] != b'=' {
                #[cfg(verus_keep_ghost)]
                verus_builtin_macros::verus_proof_expr!({
                    verus_builtin::invariant([ls <= eq <= le, le <= nl, nl <= n, n == payload@.len()]);
                    verus_builtin::decreases(le - eq);
                });
                eq += 1;
            }
            let (ks, kl, vs, vl, has_eq) = if eq < le && eq > ls {
                let ks = ls;
                let mut ke = eq;
                while ke > ks && is_ws(payload[ke - 1]) {
                    #[cfg(verus_keep_ghost)]
                    verus_builtin_macros::verus_proof_expr!({
                        verus_builtin::invariant([ls <= ks <= ke <= eq, eq < le, le <= n, n == payload@.len()]);
                        verus_builtin::decreases(ke - ks);
                    });
                    ke -= 1;
                }
                let mut vs = eq + 1;
                let ve = le;
                while vs < ve && is_ws(payload[vs]) {
                    #[cfg(verus_keep_ghost)]
                    verus_builtin_macros::verus_proof_expr!({
                        verus_builtin::invariant([eq + 1 <= vs <= ve <= le, le <= n, n == payload@.len()]);
                        verus_builtin::decreases(ve - vs);
                    });
                    vs += 1;
                }
                (ks as u32, (ke - ks) as u32, vs as u32, (ve - vs) as u32, 1u8)
            } else {
                (ls as u32, (le - ls) as u32, 0u32, 0u32, 0u8)
            };
            out.push(PolicyLineSpan {
                line_start: ls as u32,
                line_len: (le - ls) as u32,
                key_start: ks,
                key_len: kl,
                val_start: vs,
                val_len: vl,
                has_eq,
                _pad0: 0,
                _pad1: 0,
                _pad2: 0,
            });
        }
        pos = if nl < n { nl + 1 } else { nl };
    }
    Ok(out)
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r => ensures true))]
pub fn parse_policy_bool(v: &[u8]) -> Option<bool> {
    if ascii_eq_ignore_case(v, b"1")
        || ascii_eq_ignore_case(v, b"true")
        || ascii_eq_ignore_case(v, b"on")
        || ascii_eq_ignore_case(v, b"yes")
    {
        Some(true)
    } else if ascii_eq_ignore_case(v, b"0")
        || ascii_eq_ignore_case(v, b"false")
        || ascii_eq_ignore_case(v, b"off")
        || ascii_eq_ignore_case(v, b"no")
    {
        Some(false)
    } else {
        None
    }
}

/// Route value: `0` = Engine, `1` = Deny, `2` = Server.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <= 2,
))]
pub fn parse_policy_route(v: &[u8]) -> u8 {
    if ascii_eq_ignore_case(v, b"deny") {
        1
    } else if ascii_eq_ignore_case(v, b"server") {
        2
    } else {
        0
    }
}

#[cfg(verus_keep_ghost)]
verus! {
    proof fn lemma_insert_prefix_wf(old_s: Seq<PrefixItem>, new_s: Seq<PrefixItem>, pos: int, item: PrefixItem)
        requires
            0 <= pos <= old_s.len(),
            new_s =~= old_s.insert(pos, item),
            item.prefix_lower@.len() > 0,
            forall|i: int| 0 <= i < old_s.len() ==> old_s[i].prefix_lower@.len() > 0,
            forall|i: int, j: int| 0 <= i < j < old_s.len() ==> old_s[i].prefix_lower@.len() >= old_s[j].prefix_lower@.len(),
            forall|i: int| 0 <= i < pos ==> old_s[i].prefix_lower@.len() >= item.prefix_lower@.len(),
            forall|i: int| pos <= i < old_s.len() ==> item.prefix_lower@.len() >= old_s[i].prefix_lower@.len(),
        ensures
            forall|i: int| 0 <= i < new_s.len() ==> new_s[i].prefix_lower@.len() > 0,
            forall|i: int, j: int| 0 <= i < j < new_s.len() ==> new_s[i].prefix_lower@.len() >= new_s[j].prefix_lower@.len(),
    {
        assert forall|i: int, j: int| 0 <= i < j < new_s.len()
            implies new_s[i].prefix_lower@.len() >= new_s[j].prefix_lower@.len() by {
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
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r ==> a.prefix_lower@.len() >= b.prefix_lower@.len(),
        !r ==> b.prefix_lower@.len() >= a.prefix_lower@.len(),
))]
fn prefix_comes_before(a: &PrefixItem, b: &PrefixItem) -> bool {
    if a.prefix_lower.len() != b.prefix_lower.len() {
        a.prefix_lower.len() > b.prefix_lower.len()
    } else {
        bytes_cmp(&a.prefix_orig, &b.prefix_orig) < 0
    }
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        prefix_matcher_wf(&r),
))]
pub fn prefix_matcher_build(entries: &[(&[u8], u32)]) -> PrefixMatcher {
    let mut items: Vec<PrefixItem> = Vec::new();
    let mut i: usize = 0;
    while i < entries.len() {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= entries.len(),
                forall|k: int| 0 <= k < items@.len() ==> items@[k].prefix_lower@.len() > 0,
                forall|p: int, q: int| 0 <= p < q < items@.len() ==>
                    items@[p].prefix_lower@.len() >= items@[q].prefix_lower@.len(),
            ]);
            verus_builtin::decreases(entries.len() - i);
        });
        let (key, slot) = entries[i];
        if key.len() > 1 && key[key.len() - 1] == b'*' {
            let raw_pfx = &key[..key.len() - 1];
            let item = PrefixItem {
                prefix_orig: clone_bytes(raw_pfx),
                prefix_lower: ascii_to_lower(raw_pfx),
                slot,
            };
            let mut pos: usize = 0;
            while pos < items.len() && !prefix_comes_before(&item, &items[pos]) {
                #[cfg(verus_keep_ghost)]
                verus_builtin_macros::verus_proof_expr!({
                    verus_builtin::invariant([
                        pos <= items@.len(),
                        forall|k: int| 0 <= k < items@.len() ==> items@[k].prefix_lower@.len() > 0,
                        forall|p: int, q: int| 0 <= p < q < items@.len() ==>
                            items@[p].prefix_lower@.len() >= items@[q].prefix_lower@.len(),
                        forall|k: int| 0 <= k < pos ==> items@[k].prefix_lower@.len() >= item.prefix_lower@.len(),
                    ]);
                    verus_builtin::decreases(items.len() - pos);
                });
                pos += 1;
            }
            #[cfg(verus_keep_ghost)]
            proof! {
                assert forall|k: int| pos <= k < items@.len()
                    implies item.prefix_lower@.len() >= items@[k].prefix_lower@.len() by {
                    if pos < items@.len() && k > pos {
                        assert(items@[pos as int].prefix_lower@.len() >= items@[k].prefix_lower@.len());
                    }
                };
                lemma_insert_prefix_wf(items@, items@.insert(pos as int, item), pos as int, item);
            }
            items.insert(pos, item);
        }
        i += 1;
    }
    PrefixMatcher { items }
}

impl PrefixMatcher {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn build(entries: &[(&[u8], u32)]) -> Self {
        prefix_matcher_build(entries)
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            prefix_matcher_wf(self),
        ensures
            match r {
                Some(slot) => exists|i: int| 0 <= i < self.items@.len() && self.items@[i].slot == slot
                    && self.items@[i].prefix_lower@.len() <= id@.len(),
                None => true,
            },
    ))]
    pub fn find(&self, id: &[u8]) -> Option<u32> {
        let mut i: usize = 0;
        while i < self.items.len() {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([i <= self.items.len(), prefix_matcher_wf(self)]);
                verus_builtin::decreases(self.items.len() - i);
            });
            if ascii_starts_with_ignore_case(id, &self.items[i].prefix_lower) {
                return Some(self.items[i].slot);
            }
            i += 1;
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prop_store_and_refusals_match_policy_selfcheck() {
        let cap: usize = if cfg!(miri) { 32 } else { 4096 };
        let stamp_cap: usize = cap * 2;
        let mut s = PropStore::with_limits(cap, stamp_cap);
        let mut took = 0;
        for i in 0..=cap {
            let k = alloc::format!("p{i}");
            if s.set(k.as_bytes(), b"1") {
                took += 1;
            }
        }
        assert_eq!(took, cap);
        assert_eq!(s.props.len(), cap);
        assert!(s.set(b"p0", b"2"));
        assert_eq!(s.get(b"P0"), Some(b"2".as_slice()));
        s.release_prefix(b"");
        assert_eq!(s.props.len(), 0);
        let churn: usize = if cfg!(miri) { 100 } else { 10_000 };
        for i in 0..churn {
            let k = alloc::format!("q{i}");
            assert!(s.set(k.as_bytes(), b"1"));
            assert!(s.set(k.as_bytes(), b""));
        }
        assert!(s.stamps.len() <= stamp_cap);

        let mut ring = RefusalRing::new();
        assert!(ring.add(RefusalKind::Held, b"held.opacity", b"abc", b"not a number", false));
        assert!(!ring.add(RefusalKind::Held, b"HELD.opacity", b"abc", b"not a number", false));
        assert_eq!(ring.entries.len(), 1);
        assert!(!ring.entries[0].local_only);
        assert!(ring.add(RefusalKind::Knob, b"ui.typeface", b"Nope", b"not in the local list", true));
        assert!(!ring.add(RefusalKind::Knob, b"ui.typeface", b"Nope", b"not in the local list", true));
        assert!(ring.entries[1].local_only, "a local-only refusal keeps its flag");
        assert!(ring.add(RefusalKind::Knob, b"ui.typeface", b"Nope", b"not in the local list", false));
        assert_eq!(ring.entries.len(), 2, "the same key with the other flag replaces, not duplicates");
        assert!(!ring.entries[1].local_only);
        ring.forget_prefix(b"");
        let n_refusals: usize = if cfg!(miri) { 120 } else { 1000 };
        for i in 0..n_refusals {
            let k = alloc::format!("k{i}");
            ring.add(RefusalKind::Property, k.as_bytes(), b"v", b"r", false);
        }
        assert_eq!(ring.entries.len(), 64);
        assert_eq!(ring.dropped, n_refusals - 64);
        let first_expected = alloc::format!("k{}", n_refusals - 64);
        assert_eq!(ring.entries[0].key, first_expected.as_bytes());

        let big = vec![b'x'; if cfg!(miri) { 200 } else { 5000 }];
        ring.forget_prefix(b"");
        let n_big: usize = if cfg!(miri) { 25 } else { 100 };
        for i in 0..n_big {
            let mut k = big.clone();
            k.extend_from_slice(alloc::format!("{i}").as_bytes());
            ring.add(RefusalKind::Property, &k, &big, &big, false);
        }
        assert!(ring.held_bytes <= 8192);
        assert!(ring.entries.len() <= 64);
        assert_eq!(ring.entries[0].key.len(), 96);
        assert_eq!(ring.entries[0].value.len(), 64);
        assert_eq!(ring.entries[0].reason.len(), 160);
    }

    #[test]
    fn scan_lines_and_prefix_matcher_work() {
        let lines = scan_policy_lines(b"inv.gold.visible=0\ninv.title=Pack\nbad line\nother.x=2.5\n").unwrap();
        assert_eq!(lines.len(), 4);
        assert_eq!(lines[0].has_eq, 1);
        assert_eq!(lines[2].has_eq, 0);

        let over = b"a=1\n".repeat(513);
        assert_eq!(scan_policy_lines(&over), Err(513));

        let m = PrefixMatcher::build(&[(b"a.*", 1), (b"a.b.*", 2), (b"exact", 3), (b"*", 4)]);
        assert_eq!(m.find(b"A.B.c"), Some(2));
        assert_eq!(m.find(b"a.z"), Some(1));
        assert_eq!(m.find(b"exact"), None);
    }

    #[test]
    fn prop_store_enforces_byte_ceilings() {
        let mut s = PropStore::with_byte_limit(16, 32, 64);
        let long_key = vec![b'k'; MAX_PROP_KEY_BYTES + 1];
        assert!(!s.set(&long_key, b"v"));
        let long_val = vec![b'v'; MAX_PROP_VALUE_BYTES + 1];
        assert!(!s.set(b"a", &long_val));

        // 4 + 28 = 32 bytes fits; second 32 bytes fits (64 total); third fails.
        let v28 = vec![b'a'; 28];
        assert!(s.set(b"key1", &v28));
        assert_eq!(s.held_bytes, 32);
        assert!(s.set(b"key2", &v28));
        assert_eq!(s.held_bytes, 64);
        assert!(!s.set(b"key3", b"x"));
        // Updating key1 to a smaller value frees space for key3.
        assert!(s.set(b"key1", b"ok"));
        assert_eq!(s.held_bytes, 38);
        assert!(s.set(b"key3", b"123456"));
        assert_eq!(s.held_bytes, 48);
        // Release prefix reclaims bytes accurately.
        s.release_prefix(b"key");
        assert_eq!(s.held_bytes, 0);
        assert_eq!(s.props.len(), 0);
    }

    #[test]
    fn refusal_kind_classifies_nameplatestyle_as_style() {
        assert_eq!(refusal_kind_of(b"nameplatestyle"), RefusalKind::Style);
        assert_eq!(refusal_kind_of(b"NameplateStyle"), RefusalKind::Style);
        assert_eq!(refusal_kind_of(b"cardstyle"), RefusalKind::Style);
    }
}
