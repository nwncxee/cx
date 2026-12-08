//! Verus-verified per-server hotkey consent store, section parser, and arm-set planner
//! (`managed/Services/Hotkeys/{HotkeyStore, HotkeyServerLinkService}.cs`).
//!
//! Proves fail-closed capability guarantees:
//! - Tokens are validated as 32 lowercase hex digits; unrecognized or malformed tokens clear active state.
//! - Config sections with non-minted headers are never admitted into the section list.
//! - `capture` updates only `armed`, never mutating consented keys or stored sections.
//! - Over-cap `ArmSet` proposals reject wholesale with empty capture and additions.
//! - Accepted proposals never capture unconsented keys (`capture ⊆ consented ∩ proposed`).

extern crate alloc;

use alloc::vec::Vec;

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TOKEN_LEN: usize = 32;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_ARMED: usize = 256;

#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActivateOutcome {
    Recognized = 0,
    Unknown = 1,
    Malformed = 2,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HotkeySection {
    pub token: Vec<u8>,
    pub keys: Vec<i32>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ParsedHotkeyCfg {
    pub sections: Vec<HotkeySection>,
    pub legacy_count: usize,
    pub malformed_count: usize,
}

#[derive(Clone, Debug, Default)]
pub struct HotkeySessionStore {
    pub sections: Vec<HotkeySection>,
    pub active_token: Option<Vec<u8>>,
    pub consented: Vec<i32>,
    pub armed: Vec<i32>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ArmPlan {
    pub rejected: bool,
    pub capture: Vec<i32>,
    pub additions: Vec<i32>,
}

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExActivateOutcome(ActivateOutcome);

    #[verifier::external_type_specification]
    pub struct ExHotkeySection(HotkeySection);

    #[verifier::external_type_specification]
    pub struct ExParsedHotkeyCfg(ParsedHotkeyCfg);

    #[verifier::external_type_specification]
    pub struct ExHotkeySessionStore(HotkeySessionStore);

    #[verifier::external_type_specification]
    pub struct ExArmPlan(ArmPlan);

    pub open spec fn spec_is_lower_hex(b: u8) -> bool {
        (b'0' <= b && b <= b'9') || (b'a' <= b && b <= b'f')
    }

    pub open spec fn spec_valid_token(t: Seq<u8>) -> bool {
        t.len() == TOKEN_LEN
            && (forall|k: int| 0 <= k < t.len() ==> spec_is_lower_hex(t[k]))
    }

    pub open spec fn store_wf(s: &HotkeySessionStore) -> bool {
        (forall|i: int| 0 <= i < s.sections@.len() ==> spec_valid_token(s.sections@[i].token@))
            && (match s.active_token {
                Some(ref t) => spec_valid_token(t@),
                None => true,
            })
    }

    pub open spec fn spec_contains_i32(list: Seq<i32>, x: i32) -> bool {
        exists|k: int| 0 <= k < list.len() && list[k] == x
    }

    pub open spec fn spec_opt_bytes_eq(a: Option<Vec<u8>>, b: Option<Vec<u8>>) -> bool {
        match (a, b) {
            (None, None) => true,
            (Some(va), Some(vb)) => va@ =~= vb@,
            _ => false,
        }
    }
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

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == ((b >= b'0' && b <= b'9') || (b >= b'a' && b <= b'f')),
))]
const fn is_lower_hex(b: u8) -> bool {
    (b >= b'0' && b <= b'9') || (b >= b'a' && b <= b'f')
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r => ensures true))]
const fn is_ws(b: u8) -> bool {
    b == b' ' || b == b'\t' || b == b'\r' || b == b'\n' || b == 0x0b || b == 0x0c
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r => ensures true))]
const fn ascii_lower(b: u8) -> u8 {
    if b >= b'A' && b <= b'Z' { b + 32 } else { b }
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
        r@ =~= s@,
))]
fn clone_i32s(s: &[i32]) -> Vec<i32> {
    let mut out: Vec<i32> = Vec::with_capacity(s.len());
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
        r <==> spec_contains_i32(list@, val),
))]
fn contains_i32(list: &[i32], val: i32) -> bool {
    let mut i: usize = 0;
    while i < list.len() {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= list.len(),
                forall|k: int| 0 <= k < i ==> list@[k] != val,
            ]);
            verus_builtin::decreases(list.len() - i);
        });
        if list[i] == val {
            return true;
        }
        i += 1;
    }
    false
}

/// True iff `tok` is strictly 32 lowercase ASCII hex characters (matches `HotkeyStore.IsToken`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> spec_valid_token(tok@),
))]
pub fn is_valid_token(tok: &[u8]) -> bool {
    if tok.len() != TOKEN_LEN {
        return false;
    }
    let mut i: usize = 0;
    while i < TOKEN_LEN {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= TOKEN_LEN,
                tok@.len() == TOKEN_LEN,
                forall|k: int| 0 <= k < i ==> spec_is_lower_hex(tok@[k]),
            ]);
            verus_builtin::decreases(TOKEN_LEN - i);
        });
        if !is_lower_hex(tok[i]) {
            return false;
        }
        i += 1;
    }
    true
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        match r {
            Some(v) => spec_valid_token(v@),
            None => true,
        },
))]
fn normalize_token(raw: &[u8]) -> Option<Vec<u8>> {
    let mut s = 0usize;
    let mut e = raw.len();
    while s < e && is_ws(raw[s]) {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([s <= e <= raw.len()]);
            verus_builtin::decreases(e - s);
        });
        s += 1;
    }
    while e > s && is_ws(raw[e - 1]) {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([s <= e <= raw.len()]);
            verus_builtin::decreases(e - s);
        });
        e -= 1;
    }
    if e - s != TOKEN_LEN {
        return None;
    }
    let mut out: Vec<u8> = Vec::with_capacity(TOKEN_LEN);
    let mut i = s;
    while i < e {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                s <= i <= e,
                e <= raw.len(),
                e - s == TOKEN_LEN,
                out@.len() == i - s,
                forall|k: int| 0 <= k < out@.len() ==> spec_is_lower_hex(out@[k]),
            ]);
            verus_builtin::decreases(e - i);
        });
        let b = ascii_lower(raw[i]);
        if !is_lower_hex(b) {
            return None;
        }
        out.push(b);
        i += 1;
    }
    Some(out)
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r => ensures true))]
pub fn parse_i32_ascii(raw: &[u8]) -> Option<i32> {
    if raw.is_empty() {
        return None;
    }
    let mut s = 0usize;
    let mut neg = false;
    if raw[0] == b'-' {
        neg = true;
        s = 1;
    } else if raw[0] == b'+' {
        s = 1;
    }
    if s >= raw.len() {
        return None;
    }
    let mut acc: i64 = 0;
    while s < raw.len() {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                s <= raw.len(),
                0 <= acc && acc <= 2147483648i64,
                !neg ==> acc <= 2147483647i64,
            ]);
            verus_builtin::decreases(raw.len() - s);
        });
        let b = raw[s];
        if b < b'0' || b > b'9' {
            return None;
        }
        let d = (b - b'0') as i64;
        if acc > 214748364i64 {
            return None;
        }
        acc = acc * 10 + d;
        if (!neg && acc > 2147483647i64) || (neg && acc > 2147483648i64) {
            return None;
        }
        s += 1;
    }
    let signed = if neg { -acc } else { acc };
    Some(signed as i32)
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        forall|k: int| 0 <= k < r@.len() ==> spec_contains_i32(list@, r@[k]),
))]
fn dedup_i32(list: &[i32]) -> Vec<i32> {
    let mut out: Vec<i32> = Vec::with_capacity(list.len());
    let mut i: usize = 0;
    while i < list.len() {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= list.len(),
                forall|k: int| 0 <= k < out@.len() ==> spec_contains_i32(list@, out@[k]),
            ]);
            verus_builtin::decreases(list.len() - i);
        });
        let v = list[i];
        if !contains_i32(&out, v) {
            out.push(v);
        }
        i += 1;
    }
    out
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        forall|i: int| 0 <= i < r.sections@.len() ==> spec_valid_token(r.sections@[i].token@),
))]
pub fn parse_cfg_text(text: &[u8]) -> ParsedHotkeyCfg {
    let mut sections: Vec<HotkeySection> = Vec::new();
    let mut legacy_count: usize = 0;
    let mut malformed_count: usize = 0;
    let mut cur_idx: Option<usize> = None;
    let mut in_section = false;
    let n = text.len();
    let mut pos: usize = 0;
    while pos < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                pos <= n,
                n == text.len(),
                forall|k: int| 0 <= k < sections@.len() ==> spec_valid_token(sections@[k].token@),
                match cur_idx { Some(ci) => ci < sections@.len(), None => true },
            ]);
            verus_builtin::decreases(n - pos);
        });
        let mut nl = pos;
        while nl < n && text[nl] != b'\n' {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([pos <= nl <= n, n == text.len()]);
                verus_builtin::decreases(n - nl);
            });
            nl += 1;
        }
        let mut end = nl;
        let mut h = pos;
        while h < nl && text[h] != b'#' {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([pos <= h <= nl, nl <= n, n == text.len()]);
                verus_builtin::decreases(nl - h);
            });
            h += 1;
        }
        if h < end {
            end = h;
        }
        let mut ls = pos;
        while ls < end && is_ws(text[ls]) {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([pos <= ls <= end, end <= n, n == text.len()]);
                verus_builtin::decreases(end - ls);
            });
            ls += 1;
        }
        while end > ls && is_ws(text[end - 1]) {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([pos <= ls <= end, end <= n, n == text.len()]);
                verus_builtin::decreases(end - ls);
            });
            end -= 1;
        }
        let line_len = end - ls;
        if line_len > 0 {
            let line = subslice(text, ls, end);
            if line_len >= 8
                && line[0] == b'['
                && line[1] == b't'
                && line[2] == b'o'
                && line[3] == b'k'
                && line[4] == b'e'
                && line[5] == b'n'
                && line[6] == b'='
                && line[line_len - 1] == b']'
            {
                in_section = true;
                let inner = subslice(line, 7, line_len - 1);
                if let Some(tok) = normalize_token(inner) {
                    let mut existing: Option<usize> = None;
                    let mut si = 0usize;
                    while si < sections.len() && existing.is_none() {
                        #[cfg(verus_keep_ghost)]
                        verus_builtin_macros::verus_proof_expr!({
                            verus_builtin::invariant([
                                si <= sections.len(),
                                match existing { Some(ei) => ei < sections@.len(), None => true },
                            ]);
                            verus_builtin::decreases(sections.len() - si);
                        });
                        if bytes_eq(&sections[si].token, &tok) {
                            existing = Some(si);
                        }
                        si += 1;
                    }
                    if let Some(ei) = existing {
                        let t_clone = clone_bytes(&sections[ei].token);
                        sections[ei] = HotkeySection {
                            token: t_clone,
                            keys: Vec::new(),
                        };
                        cur_idx = Some(ei);
                    } else {
                        let idx = sections.len();
                        sections.push(HotkeySection {
                            token: tok,
                            keys: Vec::new(),
                        });
                        cur_idx = Some(idx);
                    }
                } else {
                    cur_idx = None;
                    if malformed_count < usize::MAX {
                        malformed_count += 1;
                    }
                }
            } else if let Some(vk) = parse_i32_ascii(line) {
                if let Some(ci) = cur_idx {
                    if !contains_i32(&sections[ci].keys, vk) {
                        let t_clone = clone_bytes(&sections[ci].token);
                        let mut k_clone = clone_i32s(&sections[ci].keys);
                        k_clone.push(vk);
                        sections[ci] = HotkeySection {
                            token: t_clone,
                            keys: k_clone,
                        };
                    }
                } else if !in_section && legacy_count < usize::MAX {
                    legacy_count += 1;
                }
            }
        }
        pos = if nl < n { nl + 1 } else { nl };
    }
    ParsedHotkeyCfg {
        sections,
        legacy_count,
        malformed_count,
    }
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        store_wf(&r),
        r.sections@.len() == 0,
        r.active_token.is_none(),
        r.consented@.len() == 0,
        r.armed@.len() == 0,
))]
pub fn hotkey_store_new() -> HotkeySessionStore {
    HotkeySessionStore {
        sections: Vec::new(),
        active_token: None,
        consented: Vec::new(),
        armed: Vec::new(),
    }
}

impl HotkeySessionStore {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn new() -> Self {
        hotkey_store_new()
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            store_wf(old(self)),
        ensures
            store_wf(final(self)),
            final(self).sections@ =~= old(self).sections@,
            final(self).active_token.is_none(),
            final(self).consented@.len() == 0,
            final(self).armed@.len() == 0,
    ))]
    pub fn begin_session(&mut self) {
        self.active_token = None;
        self.consented.clear();
        self.armed.clear();
    }

    /// Replace all loaded token sections and reset active session state (fail-closed on startup load).
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            forall|i: int| 0 <= i < sections@.len() ==> spec_valid_token(sections@[i].token@),
        ensures
            store_wf(final(self)),
            final(self).active_token.is_none(),
            final(self).consented@.len() == 0,
            final(self).armed@.len() == 0,
    ))]
    pub fn load_sections(&mut self, sections: Vec<HotkeySection>) {
        self.sections = sections;
        self.active_token = None;
        self.consented.clear();
        self.armed.clear();
    }

    /// Verify and activate a presented token. Malformed or ungranted tokens clear active state.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            store_wf(old(self)),
        ensures
            store_wf(final(self)),
            final(self).sections@ =~= old(self).sections@,
            r != ActivateOutcome::Recognized ==> (
                final(self).active_token.is_none()
                    && final(self).consented@.len() == 0
                    && final(self).armed@.len() == 0
            ),
            r == ActivateOutcome::Recognized ==> final(self).active_token.is_some(),
    ))]
    pub fn activate(&mut self, raw_tok: &[u8]) -> ActivateOutcome {
        let tok = match normalize_token(raw_tok) {
            Some(t) => t,
            None => {
                self.active_token = None;
                self.consented.clear();
                self.armed.clear();
                return ActivateOutcome::Malformed;
            }
        };
        let mut i: usize = 0;
        let mut found: Option<usize> = None;
        while i < self.sections.len() && found.is_none() {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    i <= self.sections.len(),
                    match found { Some(fi) => fi < self.sections@.len(), None => true },
                ]);
                verus_builtin::decreases(self.sections.len() - i);
            });
            if bytes_eq(&self.sections[i].token, &tok) {
                found = Some(i);
            }
            i += 1;
        }
        let idx = match found {
            Some(si) => si,
            None => {
                self.active_token = None;
                self.consented.clear();
                self.armed.clear();
                return ActivateOutcome::Unknown;
            }
        };
        self.active_token = Some(tok);
        self.consented = clone_i32s(&self.sections[idx].keys);
        self.armed = clone_i32s(&self.sections[idx].keys);
        ActivateOutcome::Recognized
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            store_wf(old(self)),
        ensures
            store_wf(final(self)),
            final(self).consented@ =~= old(self).consented@,
            final(self).sections@ =~= old(self).sections@,
            spec_opt_bytes_eq(final(self).active_token, old(self).active_token),
    ))]
    pub fn capture(&mut self, keys: &[i32]) {
        self.armed = dedup_i32(keys);
    }

    /// Record explicit player grant under the active token (or mint `minted_tok` when none active).
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            store_wf(old(self)),
        ensures
            store_wf(final(self)),
            r.is_some() ==> spec_valid_token(r.unwrap()@),
    ))]
    pub fn grant(&mut self, keys: &[i32], minted_tok: &[u8]) -> Option<Vec<u8>> {
        let tok = match self.active_token {
            Some(ref active) => clone_bytes(active),
            None => match normalize_token(minted_tok) {
                Some(norm) => {
                    self.active_token = Some(clone_bytes(&norm));
                    norm
                }
                None => return None,
            },
        };
        let mut idx: Option<usize> = None;
        let mut i: usize = 0;
        while i < self.sections.len() && idx.is_none() {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    i <= self.sections.len(),
                    match idx { Some(si) => si < self.sections@.len(), None => true },
                ]);
                verus_builtin::decreases(self.sections.len() - i);
            });
            if bytes_eq(&self.sections[i].token, &tok) {
                idx = Some(i);
            }
            i += 1;
        }
        let sec_idx = match idx {
            Some(si) => si,
            None => {
                let new_idx = self.sections.len();
                self.sections.push(HotkeySection {
                    token: clone_bytes(&tok),
                    keys: Vec::new(),
                });
                new_idx
            }
        };
        let mut sec_keys = clone_i32s(&self.sections[sec_idx].keys);
        let mut k_i: usize = 0;
        while k_i < keys.len() {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    k_i <= keys.len(),
                    sec_idx < self.sections@.len(),
                    store_wf(self),
                    spec_valid_token(tok@),
                ]);
                verus_builtin::decreases(keys.len() - k_i);
            });
            let code = keys[k_i];
            if !contains_i32(&sec_keys, code) {
                sec_keys.push(code);
            }
            if !contains_i32(&self.armed, code) {
                self.armed.push(code);
            }
            k_i += 1;
        }
        let t_copy = clone_bytes(&self.sections[sec_idx].token);
        self.sections[sec_idx] = HotkeySection {
            token: t_copy,
            keys: clone_i32s(&sec_keys),
        };
        self.consented = sec_keys;
        Some(tok)
    }

    /// Replace the active server's consented & armed keys wholesale (player revocation); no-op without an active token.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            store_wf(old(self)),
        ensures
            store_wf(final(self)),
    ))]
    pub fn set_active(&mut self, keys: &[i32]) {
        let tok_copy = match self.active_token {
            Some(ref tok) => clone_bytes(tok),
            None => return,
        };
        let uniq = dedup_i32(keys);
        let mut i: usize = 0;
        let mut found: Option<usize> = None;
        while i < self.sections.len() && found.is_none() {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    i <= self.sections.len(),
                    match found { Some(fi) => fi < self.sections@.len(), None => true },
                ]);
                verus_builtin::decreases(self.sections.len() - i);
            });
            if bytes_eq(&self.sections[i].token, &tok_copy) {
                found = Some(i);
            }
            i += 1;
        }
        match found {
            Some(fi) => {
                self.sections[fi] = HotkeySection {
                    token: tok_copy,
                    keys: clone_i32s(&uniq),
                };
            }
            None => {
                self.sections.push(HotkeySection {
                    token: tok_copy,
                    keys: clone_i32s(&uniq),
                });
            }
        }
        self.consented = clone_i32s(&uniq);
        self.armed = uniq;
    }

    /// Wipe every server section and empty session key sets while keeping `active_token`.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            store_wf(old(self)),
        ensures
            store_wf(final(self)),
            final(self).sections@.len() == 0,
            final(self).consented@.len() == 0,
            final(self).armed@.len() == 0,
            spec_opt_bytes_eq(final(self).active_token, old(self).active_token),
    ))]
    pub fn forget_all(&mut self) {
        self.sections.clear();
        self.consented.clear();
        self.armed.clear();
    }
}

/// Parse delimiter-separated ASCII keycode integers (excludes delimiter `, ; SP CR LF TAB`).
/// Stops once more than `MAX_ARMED` distinct keys are parsed so hostile payloads cannot trigger
/// quadratic deduplication while still allowing callers to detect an oversized arm set.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.len() <= MAX_ARMED + 1,
))]
pub fn parse_arm_set_payload(payload: &[u8]) -> Vec<i32> {
    let mut out: Vec<i32> = Vec::new();
    let n = payload.len();
    let mut i: usize = 0;
    while i < n && out.len() <= MAX_ARMED {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([i <= n, n == payload.len(), out.len() <= MAX_ARMED + 1]);
            verus_builtin::decreases(n - i);
        });
        let _iter_start = i;
        while i < n && is_arm_sep(payload[i]) {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    _iter_start <= i <= n,
                    _iter_start < n,
                    n == payload.len(),
                ]);
                verus_builtin::decreases(n - i);
            });
            i += 1;
        }
        let start = i;
        while i < n && !is_arm_sep(payload[i]) {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    _iter_start <= start <= i <= n,
                    _iter_start < n,
                    n == payload.len(),
                    i > _iter_start || (
                        i < n
                        && payload@[i as int] != b','
                        && payload@[i as int] != b';'
                        && payload@[i as int] != b' '
                        && payload@[i as int] != b'\n'
                        && payload@[i as int] != b'\r'
                        && payload@[i as int] != b'\t'
                    ),
                ]);
                verus_builtin::decreases(n - i);
            });
            i += 1;
        }
        if start < i {
            if let Some(vk) = parse_i32_ascii(subslice(payload, start, i)) {
                if !contains_i32(&out, vk) {
                    out.push(vk);
                }
            }
        }
    }
    out
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (b == b',' || b == b';' || b == b' ' || b == b'\n' || b == b'\r' || b == b'\t'),
))]
const fn is_arm_sep(b: u8) -> bool {
    b == b',' || b == b';' || b == b' ' || b == b'\n' || b == b'\r' || b == b'\t'
}

/// Pure fail-closed consent planner (`HotkeyServerLinkService.Plan`):
/// - If `proposed.len() > cap`: rejects wholesale (`rejected = true, capture = [], additions = []`).
/// - Otherwise partitions unique proposed keys into `capture = consented ∩ proposed` and `additions = proposed \ consented`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        proposed@.len() > cap ==> (r.rejected && r.capture@.len() == 0 && r.additions@.len() == 0),
        proposed@.len() <= cap ==> (
            !r.rejected
                && (forall|k: int| 0 <= k < r.capture@.len() ==>
                    spec_contains_i32(consented@, r.capture@[k]) && spec_contains_i32(proposed@, r.capture@[k]))
                && (forall|k: int| 0 <= k < r.additions@.len() ==>
                    !spec_contains_i32(consented@, r.additions@[k]) && spec_contains_i32(proposed@, r.additions@[k]))
        ),
))]
pub fn plan_arm_set(consented: &[i32], proposed: &[i32], cap: usize) -> ArmPlan {
    if proposed.len() > cap {
        return ArmPlan {
            rejected: true,
            capture: Vec::new(),
            additions: Vec::new(),
        };
    }
    let mut capture: Vec<i32> = Vec::new();
    let mut additions: Vec<i32> = Vec::new();
    let mut i: usize = 0;
    while i < proposed.len() {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= proposed.len(),
                forall|k: int| 0 <= k < capture@.len() ==>
                    spec_contains_i32(consented@, capture@[k]) && spec_contains_i32(proposed@, capture@[k]),
                forall|k: int| 0 <= k < additions@.len() ==>
                    !spec_contains_i32(consented@, additions@[k]) && spec_contains_i32(proposed@, additions@[k]),
            ]);
            verus_builtin::decreases(proposed.len() - i);
        });
        let vk = proposed[i];
        if contains_i32(consented, vk) {
            if !contains_i32(&capture, vk) {
                capture.push(vk);
            }
        } else if !contains_i32(&additions, vk) {
            additions.push(vk);
        }
        i += 1;
    }
    ArmPlan {
        rejected: false,
        capture,
        additions,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hotkey_store_and_planner_fail_closed() {
        assert!(!is_valid_token(b"0123456789abcdef0123456789abcde"));
        assert!(!is_valid_token(b"0123456789abcdef0123456789abcdeg"));
        assert!(!is_valid_token(b"0123456789ABCDEF0123456789ABCDEF"));
        assert!(is_valid_token(b"0123456789abcdef0123456789abcdef"));

        let parsed = parse_cfg_text(
            b"[token=x]\n102\n[token=0123456789abcdef0123456789abcdef]\n1073741882\n[token=y]\n103\n",
        );
        assert_eq!(parsed.sections.len(), 1);
        assert_eq!(parsed.sections[0].token, b"0123456789abcdef0123456789abcdef");
        assert_eq!(parsed.sections[0].keys, alloc::vec![1073741882]);
        assert_eq!((parsed.malformed_count, parsed.legacy_count), (2, 0));

        let mut store = HotkeySessionStore::new();
        store.load_sections(parsed.sections);
        assert_eq!(store.activate(&[b'f'; 32]), ActivateOutcome::Unknown);
        assert!(store.active_token.is_none() && store.armed.is_empty());
        assert_eq!(store.activate(b"x]\n102\n[token=y"), ActivateOutcome::Malformed);
        assert_eq!(store.activate(b"0123456789ABCDEF0123456789ABCDEF"), ActivateOutcome::Recognized);
        assert_eq!(store.consented, alloc::vec![1073741882]);

        let p1 = plan_arm_set(&[1, 2, 3], &[1, 2, 3, 4], MAX_ARMED);
        assert!(!p1.rejected && p1.capture == alloc::vec![1, 2, 3] && p1.additions == alloc::vec![4]);
        let p_over = plan_arm_set(&[1, 2, 3], &[1, 2, 3, 4, 5], 4);
        assert!(p_over.rejected && p_over.capture.is_empty() && p_over.additions.is_empty());

        let mut big = Vec::new();
        for k in 0..1000 {
            if k > 0 { big.push(b','); }
            big.extend_from_slice(alloc::format!("{k}").as_bytes());
        }
        let parsed_big = parse_arm_set_payload(&big);
        assert_eq!(parsed_big.len(), MAX_ARMED + 1);
    }
}
