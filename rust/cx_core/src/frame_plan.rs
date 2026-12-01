//! Verus-verified 3-phase frame walk planner (`managed/Framework/FrameRegistry.cs`).
//!
//! Guarantees monotonic sealing (post-seal `register` is refused), deterministic sorting by
//! `(priority ASC, seq ASC)`, and read-only slice access over sealed phase walks with zero
//! per-frame heap allocation.

extern crate alloc;

use alloc::vec::Vec;

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PHASE_COUNT: usize = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const KIND_NATIVE: u32 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const KIND_MANAGED: u32 = 1;

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct FrameEntry {
    pub priority: i32,
    pub kind: u32,
    pub seq: u64,
    pub fn_or_slot: usize,
    pub ctx: usize,
}

pub struct FramePlanner {
    pub pending0: Vec<FrameEntry>,
    pub pending1: Vec<FrameEntry>,
    pub pending2: Vec<FrameEntry>,
    pub sealed0: Vec<FrameEntry>,
    pub sealed1: Vec<FrameEntry>,
    pub sealed2: Vec<FrameEntry>,
    pub next_seq: u64,
    pub sealed_flag: bool,
}

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExFrameEntry(FrameEntry);

    #[verifier::external_type_specification]
    pub struct ExFramePlanner(FramePlanner);

    pub open spec fn entry_le(a: FrameEntry, b: FrameEntry) -> bool {
        a.priority < b.priority || (a.priority == b.priority && a.seq <= b.seq)
    }

    pub open spec fn entries_sorted_up_to(s: Seq<FrameEntry>, len: int) -> bool {
        forall|i: int, j: int| 0 <= i && i < j && j < len ==> #[trigger] entry_le(s[i], s[j])
    }

    pub open spec fn entries_sorted(s: Seq<FrameEntry>) -> bool {
        entries_sorted_up_to(s, s.len() as int)
    }

    pub open spec fn planner_wf(p: &FramePlanner) -> bool {
        p.sealed_flag ==> (
            entries_sorted(p.sealed0@)
            && entries_sorted(p.sealed1@)
            && entries_sorted(p.sealed2@)
        )
    }
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        planner_wf(&r),
        !r.sealed_flag,
))]
pub fn new_frame_planner() -> FramePlanner {
    FramePlanner {
        pending0: Vec::new(),
        pending1: Vec::new(),
        pending2: Vec::new(),
        sealed0: Vec::new(),
        sealed1: Vec::new(),
        sealed2: Vec::new(),
        next_seq: 0,
        sealed_flag: false,
    }
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    ensures
        entries_sorted(final(v)@),
        final(v)@.len() == old(v)@.len(),
))]
fn sort_entries(v: &mut [FrameEntry]) {
    let n = v.len();
    if n <= 1 {
        return;
    }
    let mut i: usize = 1;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                n == v.len(),
                1 <= i && i <= n,
                entries_sorted_up_to(v@, i as int),
            ]);
            verus_builtin::decreases(n - i);
        });
        let key = v[i];
        let mut j: usize = i;
        let mut done = false;
        while j > 0 && !done {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    v.len() == n,
                    j <= i && i < n,
                    done ==> (j > 0 && entry_le(v@[j as int - 1], key)),
                    forall|b: int| j < b && b <= i ==> (!#[trigger] entry_le(v@[b], key) && entry_le(key, v@[b])),
                    forall|a: int, b: int| 0 <= a && a < b && b <= i && a != j && b != j ==> #[trigger] entry_le(v@[a], v@[b]),
                ]);
                verus_builtin::decreases(j + (if done { 0usize } else { 1usize }));
            });
            let prev = v[j - 1];
            let in_order = prev.priority < key.priority || (prev.priority == key.priority && prev.seq <= key.seq);
            if in_order {
                done = true;
            } else {
                v[j] = prev;
                j = j - 1;
            }
        }
        #[cfg(verus_keep_ghost)]
        proof! {
            let jj = j as int;
            assert forall|a: int| 0 <= a && a < jj implies #[trigger] entry_le(v@[a], key) by {
                if a < jj - 1 {
                    assert(entry_le(v@[a], v@[jj - 1]));
                }
            }
            let updated = v@.update(jj, key);
            assert forall|a: int, b: int| 0 <= a && a < b && b <= i as int implies #[trigger] entry_le(updated[a], updated[b]) by {
                if b == jj {
                    assert(updated[a] == v@[a]);
                    assert(updated[b] == key);
                    assert(entry_le(v@[a], key));
                } else if a == jj {
                    assert(updated[a] == key);
                    assert(updated[b] == v@[b]);
                    assert(!entry_le(v@[b], key));
                } else {
                    assert(updated[a] == v@[a]);
                    assert(updated[b] == v@[b]);
                    assert(entry_le(v@[a], v@[b]));
                }
            }
        }
        v[j] = key;
        i = i + 1;
    }
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
    ensures
        out@.len() == src.len(),
        entries_sorted(out@),
))]
fn clone_and_sort(src: &[FrameEntry]) -> Vec<FrameEntry> {
    let n = src.len();
    let mut out: Vec<FrameEntry> = Vec::new();
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n == src.len(),
                out.len() == i,
            ]);
            verus_builtin::decreases(n - i);
        });
        out.push(src[i]);
        i = i + 1;
    }
    sort_entries(out.as_mut_slice());
    out
}

impl FramePlanner {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn new() -> Self {
        new_frame_planner()
    }

    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        ensures
            r == self.sealed_flag,
    ))]
    pub fn is_sealed(&self) -> bool {
        self.sealed_flag
    }

    /// Queue a native (`KIND_NATIVE`) or managed (`KIND_MANAGED`) callback for `phase`.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
        requires
            planner_wf(old(self)),
        ensures
            planner_wf(final(self)),
            final(self).sealed_flag == old(self).sealed_flag,
            old(self).sealed_flag ==> (!ok
                && final(self).sealed0@ == old(self).sealed0@
                && final(self).sealed1@ == old(self).sealed1@
                && final(self).sealed2@ == old(self).sealed2@
            ),
    ))]
    pub fn register(
        &mut self,
        phase: usize,
        priority: i32,
        kind: u32,
        fn_or_slot: usize,
        ctx: usize,
    ) -> bool {
        if self.sealed_flag || phase >= PHASE_COUNT {
            return false;
        }
        if kind == KIND_NATIVE && fn_or_slot == 0 {
            return false;
        }
        if kind != KIND_NATIVE && kind != KIND_MANAGED {
            return false;
        }
        if self.next_seq == u64::MAX {
            return false;
        }
        let seq = self.next_seq;
        self.next_seq = seq + 1;
        let entry = FrameEntry {
            priority,
            kind,
            seq,
            fn_or_slot,
            ctx,
        };
        if phase == 0 {
            self.pending0.push(entry);
        } else if phase == 1 {
            self.pending1.push(entry);
        } else {
            self.pending2.push(entry);
        }
        true
    }

    /// Sort pending entries into immutable sealed buffers. Idempotent.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            planner_wf(old(self)),
        ensures
            planner_wf(final(self)),
            final(self).sealed_flag,
            old(self).sealed_flag ==> (
                final(self).sealed0@ == old(self).sealed0@
                && final(self).sealed1@ == old(self).sealed1@
                && final(self).sealed2@ == old(self).sealed2@
            ),
    ))]
    pub fn seal(&mut self) {
        if self.sealed_flag {
            return;
        }
        self.sealed0 = clone_and_sort(self.pending0.as_slice());
        self.sealed1 = clone_and_sort(self.pending1.as_slice());
        self.sealed2 = clone_and_sort(self.pending2.as_slice());
        self.sealed_flag = true;
    }

    /// Read-only slice of sealed entries in walk order for `phase` (empty while unsealed).
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
        requires
            planner_wf(self),
        ensures
            self.sealed_flag && phase < PHASE_COUNT ==> entries_sorted(out@),
            !self.sealed_flag || phase >= PHASE_COUNT ==> out@.len() == 0,
    ))]
    pub fn sealed_slice(&self, phase: usize) -> &[FrameEntry] {
        if !self.sealed_flag {
            return &[];
        }
        if phase == 0 {
            self.sealed0.as_slice()
        } else if phase == 1 {
            self.sealed1.as_slice()
        } else if phase == 2 {
            self.sealed2.as_slice()
        } else {
            &[]
        }
    }

    /// Ordered snapshot of `phase`'s entries (for diagnostics before or after `seal`).
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
        requires
            planner_wf(self),
        ensures
            entries_sorted(out@),
    ))]
    pub fn ordered_entries(&self, phase: usize) -> Vec<FrameEntry> {
        if phase >= PHASE_COUNT {
            return Vec::new();
        }
        if self.sealed_flag {
            if phase == 0 {
                clone_and_sort(self.sealed0.as_slice())
            } else if phase == 1 {
                clone_and_sort(self.sealed1.as_slice())
            } else {
                clone_and_sort(self.sealed2.as_slice())
            }
        } else if phase == 0 {
            clone_and_sort(self.pending0.as_slice())
        } else if phase == 1 {
            clone_and_sort(self.pending1.as_slice())
        } else {
            clone_and_sort(self.pending2.as_slice())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interleaves_native_and_managed_and_seals_monotonically() {
        let mut p = FramePlanner::new();
        assert!(!p.is_sealed());
        assert!(p.register(2, 20, KIND_MANAGED, 0, 0));
        assert!(p.register(2, 0, KIND_NATIVE, 0x1000, 1));
        assert!(p.register(2, 10, KIND_MANAGED, 1, 0));
        assert!(p.register(2, 10, KIND_NATIVE, 0x2000, 2));
        assert!(p.register(0, 0, KIND_MANAGED, 2, 0));
        assert!(p.register(1, 0, KIND_NATIVE, 0x3000, 3));
        assert!(!p.register(0, 0, KIND_NATIVE, 0, 0));
        assert!(!p.register(3, 0, KIND_MANAGED, 0, 0));

        let pre = p.ordered_entries(2);
        assert_eq!(pre.len(), 4);
        assert_eq!(pre[0].fn_or_slot, 0x1000);
        assert_eq!(pre[1].fn_or_slot, 1);
        assert_eq!(pre[2].fn_or_slot, 0x2000);
        assert_eq!(pre[3].fn_or_slot, 0);

        p.seal();
        assert!(p.is_sealed());
        assert!(!p.register(0, 0, KIND_MANAGED, 99, 0));
        assert_eq!(p.sealed_slice(2), pre.as_slice());
        assert_eq!(p.sealed_slice(3), &[]);
    }
}
