//! Verus-verified scalar knob store model, bit codecs, and case-insensitive ASCII key lookup.
//!
//! Backs `cx_host::knobs` so Rust hot hooks read live knob scalars directly via lock-free atomics
//! without calling back into managed C#.

extern crate alloc;

#[cfg(test)]
use alloc::vec;
use alloc::vec::Vec;

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_KNOB_SLOTS: usize = 4096;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const INVALID_SLOT: u16 = u16::MAX;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_KNOB_KEY_BYTES: usize = 128;

#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KnobScalarKind {
    Bool = 0,
    I32 = 1,
    F32 = 2,
    U32 = 3,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KnobSlotState {
    pub kind: KnobScalarKind,
    pub bound: bool,
    pub enforced: bool,
    pub live: u64,
    pub boot: u64,
    pub saved_before_enforce: u64,
}

#[derive(Clone, Debug, Default)]
pub struct KnobTableModel {
    pub keys: Vec<Vec<u8>>,
    pub states: Vec<KnobSlotState>,
}

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExKnobScalarKind(KnobScalarKind);

    #[verifier::external_type_specification]
    pub struct ExKnobSlotState(KnobSlotState);

    #[verifier::external_type_specification]
    pub struct ExKnobTableModel(KnobTableModel);

    pub open spec fn spec_ascii_lower(b: u8) -> u8 {
        if 65u8 <= b && b <= 90u8 { (b + 32) as u8 } else { b }
    }

    pub open spec fn spec_ascii_eq_icase(a: Seq<u8>, b: Seq<u8>) -> bool {
        a.len() == b.len() && forall|i: int| 0 <= i < a.len() ==> spec_ascii_lower(a[i]) == spec_ascii_lower(b[i])
    }

    pub open spec fn spec_decode_bool(bits: u64) -> bool {
        (bits & 1u64) != 0u64
    }

    pub open spec fn spec_decode_i32(bits: u64) -> i32 {
        (bits as u32) as i32
    }

    pub open spec fn spec_decode_u32(bits: u64) -> u32 {
        bits as u32
    }

    pub open spec fn knob_slot_wf(s: KnobSlotState) -> bool {
        s.bound
    }

    pub open spec fn knob_table_wf(m: &KnobTableModel) -> bool {
        m.keys@.len() == m.states@.len()
            && m.keys@.len() <= MAX_KNOB_SLOTS
            && (forall|i: int| 0 <= i < m.keys@.len() ==>
                0 < (#[trigger] m.keys@[i])@.len() && m.keys@[i]@.len() <= MAX_KNOB_KEY_BYTES)
            && (forall|i: int| 0 <= i < m.states@.len() ==> knob_slot_wf(m.states@[i]))
            && (forall|i: int, j: int|
                0 <= i < j < m.keys@.len() ==>
                    !spec_ascii_eq_icase(m.keys@[i]@, m.keys@[j]@))
    }

    proof fn lemma_ascii_eq_icase_symm(a: Seq<u8>, b: Seq<u8>)
        requires
            spec_ascii_eq_icase(a, b),
        ensures
            spec_ascii_eq_icase(b, a),
    {
    }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        match r {
            Some(KnobScalarKind::Bool) => v == 0,
            Some(KnobScalarKind::I32) => v == 1,
            Some(KnobScalarKind::F32) => v == 2,
            Some(KnobScalarKind::U32) => v == 3,
            None => v > 3,
        }
))]
pub const fn kind_from_u8(v: u8) -> Option<KnobScalarKind> {
    match v {
        0 => Some(KnobScalarKind::Bool),
        1 => Some(KnobScalarKind::I32),
        2 => Some(KnobScalarKind::F32),
        3 => Some(KnobScalarKind::U32),
        _ => None,
    }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        match k {
            KnobScalarKind::Bool => r == 0,
            KnobScalarKind::I32 => r == 1,
            KnobScalarKind::F32 => r == 2,
            KnobScalarKind::U32 => r == 3,
        }
))]
pub const fn kind_to_u8(k: KnobScalarKind) -> u8 {
    match k {
        KnobScalarKind::Bool => 0,
        KnobScalarKind::I32 => 1,
        KnobScalarKind::F32 => 2,
        KnobScalarKind::U32 => 3,
    }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == spec_ascii_lower(b),
))]
pub const fn ascii_lower_byte(b: u8) -> u8 {
    if b >= b'A' && b <= b'Z' { b + 32 } else { b }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == spec_ascii_eq_icase(a@, b@),
))]
pub fn ascii_eq_ignore_case(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut i: usize = 0;
    while i < a.len() {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= a.len(),
                a@.len() == b@.len(),
                forall|k: int| 0 <= k < i ==> spec_ascii_lower(a@[k]) == spec_ascii_lower(b@[k]),
            ]);
            verus_builtin::decreases(a.len() - i);
        });
        if ascii_lower_byte(a[i]) != ascii_lower_byte(b[i]) {
            return false;
        }
        i += 1;
    }
    true
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == if v { 1u64 } else { 0u64 },
        spec_decode_bool(r) == v,
))]
pub fn encode_bool(v: bool) -> u64 {
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((1u64 & 1u64) == 1u64 && (0u64 & 1u64) == 0u64) by (bit_vector);
    }
    if v { 1u64 } else { 0u64 }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == spec_decode_bool(bits),
        r == ((bits & 1u64) != 0u64),
))]
pub const fn decode_bool(bits: u64) -> bool {
    (bits & 1u64) != 0u64
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (v as u32) as u64,
        spec_decode_i32(r) == v,
))]
pub fn encode_i32(v: i32) -> u64 {
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(((((v as u32) as u64) as u32) as i32) == v) by (bit_vector);
    }
    (v as u32) as u64
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == spec_decode_i32(bits),
))]
pub const fn decode_i32(bits: u64) -> i32 {
    (bits as u32) as i32
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (v as u64),
        spec_decode_u32(r) == v,
))]
pub const fn encode_u32(v: u32) -> u64 {
    v as u64
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == spec_decode_u32(bits),
))]
pub const fn decode_u32(bits: u64) -> u32 {
    bits as u32
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <= 0xFFFF_FFFFu64,
))]
pub fn encode_f32(v: f32) -> u64 {
    v.to_bits() as u64
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn decode_f32(bits: u64) -> f32 {
    f32::from_bits(bits as u32)
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        knob_table_wf(&r),
        r.keys@.len() == 0,
))]
pub fn knob_table_new() -> KnobTableModel {
    KnobTableModel {
        keys: Vec::new(),
        states: Vec::new(),
    }
}

impl KnobTableModel {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn new() -> Self {
        knob_table_new()
    }

    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            knob_table_wf(self),
        ensures
            r == self.keys@.len(),
    ))]
    pub fn len(&self) -> usize {
        self.keys.len()
    }

    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            knob_table_wf(self),
        ensures
            r == (self.keys@.len() == 0),
    ))]
    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            knob_table_wf(self),
        ensures
            match r {
                Some(idx) => idx < self.keys@.len()
                    && spec_ascii_eq_icase(self.keys@[idx as int]@, key@),
                None => forall|k: int| 0 <= k < self.keys@.len() ==>
                    !spec_ascii_eq_icase(self.keys@[k]@, key@),
            }
    ))]
    pub fn find(&self, key: &[u8]) -> Option<usize> {
        let mut i: usize = 0;
        let len = self.keys.len();
        while i < len {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    i <= len,
                    len == self.keys@.len(),
                    forall|k: int| 0 <= k < i ==> !spec_ascii_eq_icase(self.keys@[k]@, key@),
                ]);
                verus_builtin::decreases(len - i);
            });
            if ascii_eq_ignore_case(self.keys[i].as_slice(), key) {
                return Some(i);
            }
            i += 1;
        }
        None
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            knob_table_wf(old(self)),
        ensures
            knob_table_wf(final(self)),
            match r {
                Some(slot) => {
                    let idx = slot as int;
                    0 < key@.len() <= MAX_KNOB_KEY_BYTES
                        && (slot as usize) < final(self).keys@.len()
                        && (slot as usize) < MAX_KNOB_SLOTS
                        && slot < INVALID_SLOT
                        && spec_ascii_eq_icase(final(self).keys@[idx]@, key@)
                        && final(self).states@[idx].kind == kind
                        && final(self).states@[idx].live == live
                        && final(self).states@[idx].boot == boot
                        && final(self).states@[idx].bound
                }
                None => {
                    final(self).keys@ == old(self).keys@
                        && final(self).states@ == old(self).states@
                        && (key@.len() == 0
                            || key@.len() > MAX_KNOB_KEY_BYTES
                            || old(self).keys@.len() == MAX_KNOB_SLOTS)
                }
            }
    ))]
    pub fn bind(&mut self, key: &[u8], kind: KnobScalarKind, live: u64, boot: u64) -> Option<u16> {
        if key.is_empty() || key.len() > MAX_KNOB_KEY_BYTES {
            return None;
        }
        if let Some(idx) = self.find(key) {
            self.states[idx] = KnobSlotState {
                kind,
                bound: true,
                enforced: false,
                live,
                boot,
                saved_before_enforce: live,
            };
            return Some(idx as u16);
        }
        if self.keys.len() >= MAX_KNOB_SLOTS {
            return None;
        }
        let mut owned_key = Vec::with_capacity(key.len());
        let mut i: usize = 0;
        while i < key.len() {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    i <= key.len(),
                    owned_key@.len() == i,
                    forall|k: int| 0 <= k < i ==> owned_key@[k] == key@[k],
                ]);
                verus_builtin::decreases(key.len() - i);
            });
            owned_key.push(key[i]);
            i += 1;
        }
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(owned_key@ =~= key@);
            assert forall|k: int| 0 <= k < self.keys@.len()
                implies !spec_ascii_eq_icase(owned_key@, self.keys@[k]@) by {
                if spec_ascii_eq_icase(owned_key@, self.keys@[k]@) {
                    lemma_ascii_eq_icase_symm(owned_key@, self.keys@[k]@);
                }
            };
        }
        let slot_idx = self.keys.len();
        self.keys.push(owned_key);
        self.states.push(KnobSlotState {
            kind,
            bound: true,
            enforced: false,
            live,
            boot,
            saved_before_enforce: live,
        });
        Some(slot_idx as u16)
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            knob_table_wf(old(self)),
        ensures
            knob_table_wf(final(self)),
            final(self).keys@ == old(self).keys@,
            final(self).states@.len() == old(self).states@.len(),
            r == ((slot as usize) < old(self).states@.len()),
            (slot as usize) < final(self).states@.len() ==> {
                &&& final(self).states@[slot as int].live == bits
                &&& final(self).states@[slot as int].boot == old(self).states@[slot as int].boot
                &&& final(self).states@[slot as int].kind == old(self).states@[slot as int].kind
            }
    ))]
    pub fn set_live(&mut self, slot: u16, bits: u64) -> bool {
        let idx = slot as usize;
        if idx >= self.states.len() {
            return false;
        }
        let mut s = self.states[idx];
        s.live = bits;
        self.states[idx] = s;
        true
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            knob_table_wf(old(self)),
        ensures
            knob_table_wf(final(self)),
            final(self).keys@ == old(self).keys@,
            final(self).states@.len() == old(self).states@.len(),
            r == ((slot as usize) < old(self).states@.len()),
            (slot as usize) < final(self).states@.len() ==> {
                &&& final(self).states@[slot as int].boot == bits
                &&& final(self).states@[slot as int].live == old(self).states@[slot as int].live
                &&& final(self).states@[slot as int].kind == old(self).states@[slot as int].kind
            }
    ))]
    pub fn set_boot(&mut self, slot: u16, bits: u64) -> bool {
        let idx = slot as usize;
        if idx >= self.states.len() {
            return false;
        }
        let mut s = self.states[idx];
        s.boot = bits;
        self.states[idx] = s;
        true
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            knob_table_wf(old(self)),
        ensures
            knob_table_wf(final(self)),
            final(self).keys@ == old(self).keys@,
            final(self).states@.len() == old(self).states@.len(),
            r == ((slot as usize) < old(self).states@.len()),
            (slot as usize) < final(self).states@.len() ==> {
                let s_new = final(self).states@[slot as int];
                let s_old = old(self).states@[slot as int];
                s_new.enforced
                    && s_new.live == bits
                    && s_new.saved_before_enforce == if s_old.enforced { s_old.saved_before_enforce } else { s_old.live }
            }
    ))]
    pub fn enforce(&mut self, slot: u16, bits: u64) -> bool {
        let idx = slot as usize;
        if idx >= self.states.len() {
            return false;
        }
        let mut s = self.states[idx];
        if !s.enforced {
            s.saved_before_enforce = s.live;
            s.enforced = true;
        }
        s.live = bits;
        self.states[idx] = s;
        true
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            knob_table_wf(old(self)),
        ensures
            knob_table_wf(final(self)),
            final(self).keys@ == old(self).keys@,
            final(self).states@.len() == old(self).states@.len(),
            r == ((slot as usize) < old(self).states@.len()),
            (slot as usize) < final(self).states@.len() ==> {
                let s_new = final(self).states@[slot as int];
                let s_old = old(self).states@[slot as int];
                !s_new.enforced
                    && s_new.live == if s_old.enforced { s_old.saved_before_enforce } else { s_old.live }
            }
    ))]
    pub fn release(&mut self, slot: u16) -> bool {
        let idx = slot as usize;
        if idx >= self.states.len() {
            return false;
        }
        let mut s = self.states[idx];
        if s.enforced {
            s.live = s.saved_before_enforce;
            s.enforced = false;
        }
        self.states[idx] = s;
        true
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            knob_table_wf(self),
        ensures
            match r {
                Some(st) => (slot as usize) < self.states@.len() && st == self.states@[slot as int],
                None => (slot as usize) >= self.states@.len(),
            }
    ))]
    pub fn get(&self, slot: u16) -> Option<KnobSlotState> {
        let idx = slot as usize;
        if idx >= self.states.len() {
            None
        } else {
            Some(self.states[idx])
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codec_roundtrips() {
        assert!(!decode_bool(encode_bool(false)));
        assert!(decode_bool(encode_bool(true)));

        for v in [i32::MIN, -1, 0, 1, 42, i32::MAX] {
            assert_eq!(decode_i32(encode_i32(v)), v);
        }
        for v in [0u32, 1, 1337, u32::MAX] {
            assert_eq!(decode_u32(encode_u32(v)), v);
        }
        for v in [0.0f32, -0.0f32, 1.5f32, -987.625f32] {
            assert_eq!(decode_f32(encode_f32(v)).to_bits(), v.to_bits());
        }
    }

    #[test]
    fn bind_lookup_and_enforce_release() {
        let mut t = KnobTableModel::new();
        assert_eq!(t.find(b"general.steplog"), None);

        let s0 = t.bind(b"General.StepLog", KnobScalarKind::Bool, 1, 0).unwrap();
        assert_eq!(s0, 0);
        assert_eq!(t.find(b"general.steplog"), Some(0));

        // Re-binding same key case-insensitively reuses the slot.
        let s0_again = t.bind(b"GENERAL.STEPLOG", KnobScalarKind::Bool, 0, 1).unwrap();
        assert_eq!(s0_again, 0);
        assert_eq!(t.len(), 1);
        assert_eq!(t.get(0).unwrap().boot, 1);

        assert!(t.set_live(0, 1));
        assert!(t.enforce(0, 0));
        assert_eq!(t.get(0).unwrap().live, 0);
        assert!(t.get(0).unwrap().enforced);

        // Second enforce preserves original saved_before_enforce.
        assert!(t.enforce(0, 1));
        assert!(t.release(0));
        assert!(!t.get(0).unwrap().enforced);
        assert_eq!(t.get(0).unwrap().live, 1);

        // Invalid keys rejected cleanly.
        assert_eq!(t.bind(b"", KnobScalarKind::Bool, 0, 0), None);
        let too_long = vec![b'a'; MAX_KNOB_KEY_BYTES + 1];
        assert_eq!(t.bind(&too_long, KnobScalarKind::Bool, 0, 0), None);
        assert!(!t.set_live(999, 1));
    }

    #[test]
    fn binds_past_legacy_1024_limit_up_to_capacity() {
        fn make_key(i: usize) -> Vec<u8> {
            let mut k = b"k.".to_vec();
            let mut n = i;
            let mut digits = [0u8; 10];
            let mut len = 0usize;
            if n == 0 {
                digits[0] = b'0';
                len = 1;
            } else {
                while n > 0 {
                    digits[len] = b'0' + (n % 10) as u8;
                    n /= 10;
                    len += 1;
                }
            }
            for idx in (0..len).rev() {
                k.push(digits[idx]);
            }
            k
        }

        let mut t = KnobTableModel::new();
        for i in 0..MAX_KNOB_SLOTS {
            let k = make_key(i);
            let slot = t.bind(&k, KnobScalarKind::I32, i as u64, (i * 2) as u64);
            assert_eq!(slot, Some(i as u16));
        }
        assert_eq!(t.len(), MAX_KNOB_SLOTS);

        for idx in [0usize, 1024, MAX_KNOB_SLOTS - 1] {
            let k = make_key(idx);
            assert_eq!(t.find(&k), Some(idx));
            let st = t.get(idx as u16).unwrap();
            assert_eq!(st.live, idx as u64);
            assert_eq!(st.boot, (idx * 2) as u64);
        }

        // Rebinding an existing key still succeeds at full capacity.
        let k1024 = make_key(1024);
        assert_eq!(t.bind(&k1024, KnobScalarKind::I32, 77, 88), Some(1024));
        assert_eq!(t.len(), MAX_KNOB_SLOTS);
        assert_eq!(t.get(1024).unwrap().live, 77);
        assert_eq!(t.get(1024).unwrap().boot, 88);

        // One more distinct key is refused without mutating table length.
        let overflow = make_key(MAX_KNOB_SLOTS);
        assert_eq!(t.bind(&overflow, KnobScalarKind::I32, 1, 1), None);
        assert_eq!(t.len(), MAX_KNOB_SLOTS);
    }
}
