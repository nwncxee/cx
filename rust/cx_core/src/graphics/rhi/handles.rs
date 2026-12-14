//! Verus-verified generational handle table (`managed/Rhi/Handles.cs`).
//!
//! Stores a 20-bit slot index under a 12-bit generation (1..=4095) so handle `0` is
//! reserved as null, freed slots return under a bumped generation, and stale handles
//! are always refused.

extern crate alloc;

use alloc::vec;
use alloc::vec::Vec;

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const INDEX_BITS: u32 = 20;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const INDEX_MASK: u32 = 0x000F_FFFF;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GEN_MAX: u32 = 0x0000_0FFF;

#[derive(Debug)]
pub struct HandleTable {
    pub slot_gen: Vec<u32>,
    pub live: Vec<bool>,
    pub free: Vec<u32>,
    pub next: usize,
    pub count: usize,
}

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExHandleTable(HandleTable);

    pub open spec fn spec_pack(g: u32, idx: u32) -> u32 {
        (g << INDEX_BITS) | idx
    }

    pub open spec fn spec_index(h: u32) -> usize {
        (h & INDEX_MASK) as usize
    }

    pub open spec fn spec_gen(h: u32) -> u32 {
        h >> INDEX_BITS
    }

    pub open spec fn count_live(live: Seq<bool>, n: int) -> nat
        decreases n,
    {
        if n <= 0 {
            0nat
        } else {
            count_live(live, n - 1) + if live[n - 1] { 1nat } else { 0nat }
        }
    }

    pub open spec fn free_distinct(free: Seq<u32>) -> bool {
        forall|a: int, b: int|
            0 <= a < free.len() && 0 <= b < free.len() && a != b
                ==> free[a] != free[b]
    }

    pub open spec fn handle_table_wf(t: &HandleTable) -> bool {
        t.slot_gen.len() == t.live.len()
            && 1 <= t.next
            && t.next <= t.slot_gen.len()
            && t.next <= (INDEX_MASK as usize) + 1
            && !t.live[0]
            && (forall|i: int| 1 <= i < t.next as int ==> 1u32 <= t.slot_gen[i] && t.slot_gen[i] <= GEN_MAX)
            && (forall|i: int| t.next as int <= i < t.live.len() as int ==> !t.live[i])
            && (forall|k: int| 0 <= k < t.free.len() as int ==>
                1u32 <= t.free[k]
                    && (t.free[k] as usize) < t.next
                    && !t.live[t.free[k] as int])
            && free_distinct(t.free@)
            && t.count as nat == count_live(t.live@, t.next as int)
            && (t.count as nat) + (t.free.len() as nat) == (t.next as nat) - 1
    }

    pub open spec fn spec_try_get(t: &HandleTable, h: u32) -> Option<usize> {
        let i = spec_index(h);
        if h == 0 || i == 0 || i >= t.next || !t.live[i as int] || t.slot_gen[i as int] != spec_gen(h) {
            None
        } else {
            Some(i)
        }
    }

    proof fn lemma_pack_unpack(g: u32, i: u32)
        requires
            1u32 <= g <= GEN_MAX,
            1u32 <= i <= INDEX_MASK,
        ensures
            spec_pack(g, i) != 0u32,
            spec_index(spec_pack(g, i)) == i as usize,
            spec_gen(spec_pack(g, i)) == g,
    {
        assert(INDEX_BITS == 20u32);
        assert(INDEX_MASK == 0xFFFFFu32) by (bit_vector);
        assert(GEN_MAX == 0xFFFu32) by (bit_vector);
        assert((((g << 20u32) | i) & 0xFFFFFu32) == i) by (bit_vector)
            requires
                1u32 <= g <= 0xFFFu32,
                1u32 <= i <= 0xFFFFFu32;
        assert((((g << 20u32) | i) >> 20u32) == g) by (bit_vector)
            requires
                1u32 <= g <= 0xFFFu32,
                1u32 <= i <= 0xFFFFFu32;
        assert(((g << 20u32) | i) != 0u32) by (bit_vector)
            requires
                1u32 <= g <= 0xFFFu32,
                1u32 <= i <= 0xFFFFFu32;
    }

    proof fn lemma_count_live_eq(a: Seq<bool>, b: Seq<bool>, n: int)
        requires
            0 <= n <= a.len(),
            n <= b.len(),
            forall|k: int| 0 <= k < n ==> a[k] == b[k],
        ensures
            count_live(a, n) == count_live(b, n),
        decreases n,
    {
        if n > 0 {
            lemma_count_live_eq(a, b, n - 1);
        }
    }

    proof fn lemma_count_live_flip_true(a: Seq<bool>, b: Seq<bool>, n: int, idx: int)
        requires
            0 <= idx < n <= a.len(),
            n <= b.len(),
            !a[idx],
            b[idx],
            forall|k: int| 0 <= k < n && k != idx ==> a[k] == b[k],
        ensures
            count_live(b, n) == count_live(a, n) + 1,
        decreases n,
    {
        if n - 1 == idx {
            lemma_count_live_eq(a, b, n - 1);
        } else {
            lemma_count_live_flip_true(a, b, n - 1, idx);
        }
    }

    proof fn lemma_count_live_flip_false(a: Seq<bool>, b: Seq<bool>, n: int, idx: int)
        requires
            0 <= idx < n <= a.len(),
            n <= b.len(),
            a[idx],
            !b[idx],
            forall|k: int| 0 <= k < n && k != idx ==> a[k] == b[k],
        ensures
            count_live(b, n) + 1 == count_live(a, n),
        decreases n,
    {
        if n - 1 == idx {
            lemma_count_live_eq(a, b, n - 1);
        } else {
            lemma_count_live_flip_false(a, b, n - 1, idx);
        }
    }

    proof fn lemma_count_live_mono(live: Seq<bool>, a: int, b: int)
        requires
            0 <= a <= b <= live.len(),
        ensures
            count_live(live, a) <= count_live(live, b),
        decreases b - a,
    {
        if a < b {
            lemma_count_live_mono(live, a, b - 1);
        }
    }
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        handle_table_wf(&r),
        r.count == 0,
        r.next == 1,
))]
pub fn new_handle_table() -> HandleTable {
    let t = HandleTable {
        slot_gen: vec![0u32; 16],
        live: vec![false; 16],
        free: Vec::new(),
        next: 1,
        count: 0,
    };
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(count_live(t.live@, 0) == 0nat);
        assert(!t.live@[0]);
        assert(count_live(t.live@, 1) == 0nat);
    }
    t
}

impl HandleTable {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn new() -> Self {
        new_handle_table()
    }

    /// Allocate a slot and return its non-zero generational handle, or `0` when all `INDEX_MASK` slots are in use.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            handle_table_wf(old(self)),
        ensures
            handle_table_wf(final(self)),
            r == 0u32 ==> (
                final(self).count == old(self).count
                    && final(self).next == old(self).next
                    && old(self).free.len() == 0
                    && old(self).next > INDEX_MASK as usize
            ),
            r != 0u32 ==> (
                final(self).count == old(self).count + 1
                    && spec_try_get(final(self), r) == Some(spec_index(r))
                    && 1 <= spec_index(r)
                    && spec_index(r) < final(self).next
            ),
    ))]
    pub fn add(&mut self) -> u32 {
        let i: usize;
        if let Some(reused) = self.free.pop() {
            i = reused as usize;
            self.live[i] = true;
            self.count += 1;
            let g = self.slot_gen[i];
            let h = (g << INDEX_BITS) | (i as u32);
            #[cfg(verus_keep_ghost)]
            proof! {
                lemma_count_live_flip_true(old(self).live@, self.live@, self.next as int, i as int);
                lemma_pack_unpack(g, i as u32);
                assert forall|k: int| 0 <= k < self.free.len() as int implies
                    1u32 <= self.free[k]
                        && (self.free[k] as usize) < self.next
                        && !self.live[self.free[k] as int]
                by {
                    assert(self.free[k] == old(self).free[k]);
                    assert(self.free[k] != reused);
                };
            }
            return h;
        }

        if self.next > INDEX_MASK as usize {
            return 0;
        }

        i = self.next;
        if i >= self.slot_gen.len() {
            let old_len = self.slot_gen.len();
            let max_len: usize = (INDEX_MASK as usize) + 1;
            let add_len = if old_len <= max_len - old_len {
                old_len
            } else {
                max_len - old_len
            };
            #[allow(unused_variables)]
            let target = old_len + add_len;
            let mut k: usize = 0;
            while k < add_len {
                #[cfg(verus_keep_ghost)]
                verus_builtin_macros::verus_proof_expr!({
                    verus_builtin::invariant([
                        old_len == old(self).slot_gen.len(),
                        old_len == old(self).live.len(),
                        old_len == self.next,
                        self.slot_gen.len() == old_len + k,
                        self.live.len() == old_len + k,
                        k <= add_len,
                        add_len == target - old_len,
                        target > i,
                        target <= max_len,
                        max_len == (INDEX_MASK as usize) + 1,
                        self.next == i,
                        self.free@ == old(self).free@,
                        self.count == old(self).count,
                        forall|m: int| 0 <= m < old_len as int ==> self.live[m] == old(self).live[m],
                        forall|m: int| 1 <= m < self.next as int ==> 1u32 <= self.slot_gen[m] && self.slot_gen[m] <= GEN_MAX,
                        forall|m: int| self.next as int <= m < self.live.len() as int ==> !self.live[m],
                    ]);
                    verus_builtin::decreases(add_len - k);
                });
                self.slot_gen.push(0);
                self.live.push(false);
                k += 1;
            }
        }

        self.next = i + 1;
        self.slot_gen[i] = 1;
        self.live[i] = true;
        self.count += 1;
        let h = (1u32 << INDEX_BITS) | (i as u32);
        #[cfg(verus_keep_ghost)]
        proof! {
            lemma_count_live_eq(old(self).live@, self.live@, i as int);
            assert(count_live(self.live@, (i + 1) as int) == count_live(self.live@, i as int) + 1nat);
            lemma_pack_unpack(1u32, i as u32);
        }
        h
    }

    /// Resolve handle `h` to its slot index, or `-1` if null, out of range, freed, or stale.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            handle_table_wf(self),
        ensures
            r < 0 ==> spec_try_get(self, h).is_none(),
            r >= 0 ==> (
                spec_try_get(self, h) == Some(r as usize)
                    && 1 <= r
                    && (r as usize) < self.next
                    && self.live[r as int]
            ),
    ))]
    pub fn try_get(&self, h: u32) -> i32 {
        let i = (h & INDEX_MASK) as usize;
        if h == 0 || i == 0 || i >= self.next || !self.live[i] || self.slot_gen[i] != (h >> INDEX_BITS) {
            return -1;
        }
        i as i32
    }

    /// Free handle `h`, bumping its slot generation so every existing copy becomes stale.
    /// Returns the freed slot index, or `-1` when `h` was not live.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            handle_table_wf(old(self)),
        ensures
            handle_table_wf(final(self)),
            r < 0 ==> (
                spec_try_get(old(self), h).is_none()
                    && final(self).count == old(self).count
            ),
            r >= 0 ==> (
                spec_try_get(old(self), h) == Some(r as usize)
                    && spec_try_get(final(self), h).is_none()
                    && final(self).count + 1 == old(self).count
                    && !final(self).live[r as int]
            ),
    ))]
    pub fn remove(&mut self, h: u32) -> i32 {
        let idx = self.try_get(h);
        if idx < 0 {
            return -1;
        }
        let i = idx as usize;
        let old_gen = self.slot_gen[i];
        let next_gen = if old_gen == GEN_MAX { 1 } else { old_gen + 1 };
        self.live[i] = false;
        self.slot_gen[i] = next_gen;
        self.free.push(i as u32);
        #[cfg(verus_keep_ghost)]
        proof! {
            lemma_count_live_flip_false(old(self).live@, self.live@, self.next as int, i as int);
            assert forall|k: int| 0 <= k < old(self).free.len() as int implies
                old(self).free[k] != (i as u32)
            by {
                assert(!old(self).live[old(self).free[k] as int]);
                assert(old(self).live[i as int]);
            };
        }
        self.count -= 1;
        idx
    }

    /// Collect all live slot indices in ascending slot order into `out`, returning the number written.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            handle_table_wf(self),
        ensures
            r <= old(out).len(),
            r <= self.count,
            forall|k: int| 0 <= k < r as int ==>
                1u32 <= final(out)[k]
                    && (final(out)[k] as usize) < self.next
                    && self.live[final(out)[k] as int],
    ))]
    pub fn live_slots(&self, out: &mut [u32]) -> usize {
        let mut n: usize = 0;
        let mut i: usize = 1;
        #[cfg(verus_keep_ghost)]
        proof! {
            lemma_count_live_mono(self.live@, 1, self.next as int);
        }
        while i < self.next {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    handle_table_wf(self),
                    out.len() == old(out).len(),
                    1 <= i <= self.next,
                    n <= out.len(),
                    n as nat <= count_live(self.live@, i as int),
                    count_live(self.live@, i as int) <= count_live(self.live@, self.next as int),
                    forall|k: int| 0 <= k < n as int ==>
                        1u32 <= out[k]
                            && (out[k] as usize) < self.next
                            && self.live[out[k] as int],
                ]);
                verus_builtin::decreases(self.next - i);
            });
            #[cfg(verus_keep_ghost)]
            proof! {
                lemma_count_live_mono(self.live@, (i + 1) as int, self.next as int);
            }
            if self.live[i] {
                if n < out.len() {
                    out[n] = i as u32;
                    n += 1;
                }
            }
            i += 1;
        }
        n
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            handle_table_wf(self),
        ensures
            r == self.count,
    ))]
    pub fn count(&self) -> usize {
        self.count
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            handle_table_wf(self),
        ensures
            r == self.next,
    ))]
    pub fn next_slot(&self) -> usize {
        self.next
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn add_get_remove_reuse_generation() {
        let mut t = HandleTable::new();
        let a = t.add();
        let b = t.add();
        assert_ne!(a, 0);
        assert_ne!(b, 0);
        assert_ne!(a, b);
        assert_eq!(t.try_get(a), 1);
        assert_eq!(t.try_get(b), 2);
        assert_eq!(t.count(), 2);

        assert_eq!(t.remove(a), 1);
        assert_eq!(t.try_get(a), -1);
        assert_eq!(t.remove(a), -1);
        assert_eq!(t.try_get(0), -1);
        assert_eq!(t.count(), 1);

        let c = t.add();
        assert_eq!(c & INDEX_MASK, a & INDEX_MASK);
        assert_ne!(c, a);
        assert_eq!(t.try_get(a), -1);
        assert_eq!(t.try_get(c), 1);

        let mut live = [0u32; 4];
        let n = t.live_slots(&mut live);
        assert_eq!(n, 2);
        assert_eq!(&live[..2], &[1, 2]);
    }

    #[test]
    fn generation_wraps_without_zero() {
        let mut t = HandleTable::new();
        let mut h = t.add();
        for _ in 0..(GEN_MAX + 5) {
            assert_ne!(h >> INDEX_BITS, 0);
            assert_eq!(t.try_get(h), 1);
            assert_eq!(t.remove(h), 1);
            assert_eq!(t.try_get(h), -1);
            h = t.add();
        }
        assert_eq!(t.try_get(h), 1);
    }

    #[test]
    fn grows_past_initial_capacity() {
        let mut t = HandleTable::new();
        let mut hs = Vec::new();
        for i in 1..=64 {
            let h = t.add();
            assert_eq!(t.try_get(h), i);
            hs.push(h);
        }
        assert_eq!(t.count(), 64);
        for (idx, &h) in hs.iter().enumerate() {
            assert_eq!(t.try_get(h), (idx + 1) as i32);
        }
    }
}
