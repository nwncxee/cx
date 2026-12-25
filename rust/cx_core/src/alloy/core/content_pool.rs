extern crate alloc;

use alloc::vec;
use alloc::vec::Vec;

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const INITIAL_ROWS: usize = 256;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_ROWS: usize = 1_048_576; // 1 << 20
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CONTENT_LANES: u32 = 1024;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LANES_PER_MASK: u32 = 128;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_POOL: u32 = 16_777_216; // 1 << 24

/// One free half-open entry range `[at, at + len)` below `pool_top`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FreeSpan {
    pub at: u32,
    pub len: u32,
}

/// Verified pool-span allocator for `ContentTable`: owns each row's `[at, at + len)`
/// slice of the GPU lane pool and a sorted, fully-coalesced free list below `pool_top`.
#[derive(Clone, Debug)]
pub struct ContentPool {
    pub row_at: Vec<u32>,
    pub row_len: Vec<u32>,
    pub free: Vec<FreeSpan>,
    pub pool_top: u32,
    pub limit: u32,
}

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExFreeSpan(FreeSpan);

    #[verifier::external_type_specification]
    pub struct ExContentPool(ContentPool);

    pub spec const SPEC_INITIAL_ROWS: int = 256;
    pub spec const SPEC_MAX_ROWS: int = 1_048_576;
    pub spec const SPEC_CONTENT_LANES: int = 1024;
    pub spec const SPEC_LANES_PER_MASK: int = 128;
    pub spec const SPEC_MAX_POOL: int = 16_777_216;

    pub open spec fn disjoint(a_at: int, a_len: int, b_at: int, b_len: int) -> bool {
        a_at + a_len <= b_at || b_at + b_len <= a_at
    }

    pub open spec fn sum_free(s: Seq<FreeSpan>) -> int
        decreases s.len(),
    {
        if s.len() == 0 {
            0
        } else {
            sum_free(s.drop_last()) + s.last().len as int
        }
    }

    pub open spec fn sum_u32(s: Seq<u32>) -> int
        decreases s.len(),
    {
        if s.len() == 0 {
            0
        } else {
            sum_u32(s.drop_last()) + s.last() as int
        }
    }

    pub proof fn lemma_sum_free_nonneg(s: Seq<FreeSpan>)
        ensures
            sum_free(s) >= 0,
        decreases s.len(),
    {
        if s.len() > 0 {
            lemma_sum_free_nonneg(s.drop_last());
        }
    }

    pub proof fn lemma_sum_free_insert(s: Seq<FreeSpan>, i: int, x: FreeSpan)
        requires
            0 <= i <= s.len(),
        ensures
            sum_free(s.insert(i, x)) == sum_free(s) + x.len as int,
        decreases s.len() - i,
    {
        let ins = s.insert(i, x);
        if i == s.len() {
            assert(ins.drop_last() =~= s);
            assert(ins.last() == x);
        } else {
            assert(ins.drop_last() =~= s.drop_last().insert(i, x));
            assert(ins.last() == s.last());
            lemma_sum_free_insert(s.drop_last(), i, x);
        }
    }

    pub proof fn lemma_sum_free_remove(s: Seq<FreeSpan>, i: int)
        requires
            0 <= i < s.len(),
        ensures
            sum_free(s.remove(i)) + s[i].len as int == sum_free(s),
        decreases s.len() - i,
    {
        let rem = s.remove(i);
        if i == s.len() - 1 {
            assert(rem =~= s.drop_last());
        } else {
            assert(rem.drop_last() =~= s.drop_last().remove(i));
            assert(rem.last() == s.last());
            lemma_sum_free_remove(s.drop_last(), i);
        }
    }

    pub proof fn lemma_sum_free_update(s: Seq<FreeSpan>, i: int, x: FreeSpan)
        requires
            0 <= i < s.len(),
        ensures
            sum_free(s.update(i, x)) + s[i].len as int == sum_free(s) + x.len as int,
        decreases s.len() - i,
    {
        let upd = s.update(i, x);
        if i == s.len() - 1 {
            assert(upd.drop_last() =~= s.drop_last());
            assert(upd.last() == x);
        } else {
            assert(upd.drop_last() =~= s.drop_last().update(i, x));
            assert(upd.last() == s.last());
            lemma_sum_free_update(s.drop_last(), i, x);
        }
    }

    pub proof fn lemma_sum_u32_update(s: Seq<u32>, i: int, v: u32)
        requires
            0 <= i < s.len(),
        ensures
            sum_u32(s.update(i, v)) + s[i] as int == sum_u32(s) + v as int,
        decreases s.len() - i,
    {
        let upd = s.update(i, v);
        if i == s.len() - 1 {
            assert(upd.drop_last() =~= s.drop_last());
            assert(upd.last() == v);
        } else {
            assert(upd.drop_last() =~= s.drop_last().update(i, v));
            assert(upd.last() == s.last());
            lemma_sum_u32_update(s.drop_last(), i, v);
        }
    }

    pub proof fn lemma_sum_u32_zeros(n: nat)
        ensures
            sum_u32(Seq::new(n, |_i: int| 0u32)) == 0,
        decreases n,
    {
        if n > 0 {
            let s = Seq::new(n, |_i: int| 0u32);
            let prev = Seq::new((n - 1) as nat, |_i: int| 0u32);
            assert(s.drop_last() =~= prev);
            lemma_sum_u32_zeros((n - 1) as nat);
        }
    }

    pub proof fn lemma_sum_u32_all_zero(s: Seq<u32>)
        requires
            forall|i: int| 0 <= i < s.len() ==> s[i] == 0,
        ensures
            sum_u32(s) == 0,
        decreases s.len(),
    {
        if s.len() > 0 {
            lemma_sum_u32_all_zero(s.drop_last());
        }
    }

    pub proof fn lemma_sum_u32_push_zero(s: Seq<u32>)
        ensures
            sum_u32(s.push(0u32)) == sum_u32(s),
    {
        let p = s.push(0u32);
        assert(p.drop_last() =~= s);
        assert(p.last() == 0u32);
    }

    pub proof fn lemma_sum_free_strict_bound(s: Seq<FreeSpan>, hi: int)
        requires
            hi >= 0,
            forall|i: int| 0 <= i < s.len() ==> (#[trigger] s[i]).len > 0 && (s[i].at as int) + (s[i].len as int) < hi,
            forall|i: int, j: int| 0 <= i < j < s.len() ==> ((#[trigger] s[i]).at as int) + (s[i].len as int) < ((#[trigger] s[j]).at as int),
        ensures
            s.len() > 0 ==> sum_free(s) < hi,
        decreases s.len(),
    {
        if s.len() == 1 {
            assert(sum_free(s.drop_last()) == 0);
            assert((s[0].at as int) + (s[0].len as int) < hi);
        } else if s.len() > 1 {
            let prev = s.drop_last();
            let last = s.last();
            lemma_sum_free_strict_bound(prev, last.at as int);
            assert(sum_free(prev) < (last.at as int));
            assert((last.at as int) + (last.len as int) < hi);
        }
    }

    #[verifier::opaque]
    pub open spec fn free_list_wf(free: Seq<FreeSpan>, pool_top: int) -> bool {
        &&& forall|i: int| 0 <= i < free.len() ==>
            (#[trigger] free[i]).len > 0 && (free[i].at as int) + (free[i].len as int) < pool_top
        &&& forall|i: int, j: int| 0 <= i < j < free.len() ==>
            ((#[trigger] free[i]).at as int) + (free[i].len as int) < ((#[trigger] free[j]).at as int)
    }

    pub proof fn lemma_free_list_empty(pool_top: int)
        ensures
            free_list_wf(Seq::empty(), pool_top),
    {
        reveal(free_list_wf);
    }

    pub proof fn lemma_free_list_elem(free: Seq<FreeSpan>, pool_top: int, i: int)
        requires
            free_list_wf(free, pool_top),
            0 <= i < free.len(),
        ensures
            free[i].len > 0,
            (free[i].at as int) + (free[i].len as int) < pool_top,
    {
        reveal(free_list_wf);
    }

    pub proof fn lemma_free_list_order(free: Seq<FreeSpan>, pool_top: int, i: int, j: int)
        requires
            free_list_wf(free, pool_top),
            0 <= i < j < free.len(),
        ensures
            (free[i].at as int) + (free[i].len as int) < (free[j].at as int),
    {
        reveal(free_list_wf);
    }

    pub proof fn lemma_free_list_weaken_top(free: Seq<FreeSpan>, top1: int, top2: int)
        requires
            free_list_wf(free, top1),
            top1 <= top2,
        ensures
            free_list_wf(free, top2),
    {
        reveal(free_list_wf);
    }

    pub proof fn lemma_free_list_remove(free: Seq<FreeSpan>, pool_top: int, i: int)
        requires
            free_list_wf(free, pool_top),
            0 <= i < free.len(),
        ensures
            free_list_wf(free.remove(i), pool_top),
    {
        reveal(free_list_wf);
        let fa = free.remove(i);
        assert forall|k: int, j: int| 0 <= k < j < fa.len() implies
            (fa[k].at as int) + (fa[k].len as int) < (fa[j].at as int) by {
            let ok = if k < i { k } else { k + 1 };
            let oj = if j < i { j } else { j + 1 };
            assert(fa[k] == free[ok] && fa[j] == free[oj]);
        }
    }

    pub proof fn lemma_free_list_update_tail(free: Seq<FreeSpan>, pool_top: int, i: int, rem: FreeSpan)
        requires
            free_list_wf(free, pool_top),
            0 <= i < free.len(),
            rem.len > 0,
            (rem.at as int) > (free[i].at as int),
            (rem.at as int) + (rem.len as int) == (free[i].at as int) + (free[i].len as int),
        ensures
            free_list_wf(free.update(i, rem), pool_top),
    {
        reveal(free_list_wf);
    }

    pub proof fn lemma_free_list_insert(free: Seq<FreeSpan>, pool_top: int, i: int, span: FreeSpan)
        requires
            free_list_wf(free, pool_top),
            0 <= i <= free.len(),
            span.len > 0,
            (span.at as int) + (span.len as int) < pool_top,
            i > 0 ==> (free[i - 1].at as int) + (free[i - 1].len as int) < (span.at as int),
            i < free.len() ==> (span.at as int) + (span.len as int) < (free[i].at as int),
        ensures
            free_list_wf(free.insert(i, span), pool_top),
    {
        reveal(free_list_wf);
        let fa = free.insert(i, span);
        assert forall|k: int, j: int| 0 <= k < j < fa.len() implies
            (fa[k].at as int) + (fa[k].len as int) < (fa[j].at as int) by {
            if k == i {
                let oj = j - 1;
                assert(fa[j] == free[oj]);
                if oj > i {
                    assert((free[i].at as int) + (free[i].len as int) < (free[oj].at as int));
                }
            } else if j == i {
                assert(fa[k] == free[k]);
                if k < i - 1 {
                    assert((free[k].at as int) + (free[k].len as int) < (free[i - 1].at as int));
                }
            } else {
                let ok = if k < i { k } else { k - 1 };
                let oj = if j < i { j } else { j - 1 };
                assert(fa[k] == free[ok] && fa[j] == free[oj]);
            }
        }
    }

    pub proof fn lemma_free_list_shrink_top(free: Seq<FreeSpan>, old_top: int, new_top: int)
        requires
            free_list_wf(free, old_top),
            forall|k: int| 0 <= k < free.len() ==> (free[k].at as int) + (free[k].len as int) < new_top,
        ensures
            free_list_wf(free, new_top),
    {
        reveal(free_list_wf);
    }

    pub open spec fn point_in_union(p: int, free: Seq<FreeSpan>, at: int, len: int) -> bool {
        (at <= p < at + len)
        || exists|k: int| 0 <= k < free.len() && (#[trigger] free[k]).at as int <= p < (free[k].at as int) + (free[k].len as int)
    }

    #[verifier::opaque]
    pub open spec fn interval_in_union(
        x_at: int, x_len: int,
        free: Seq<FreeSpan>, at: int, len: int,
    ) -> bool {
        forall|p: int| x_at <= p < x_at + x_len ==> #[trigger] point_in_union(p, free, at, len)
    }

    pub proof fn lemma_interval_in_union_base(free: Seq<FreeSpan>, at: int, len: int)
        ensures
            interval_in_union(at, len, free, at, len),
    {
        reveal(interval_in_union);
    }

    pub proof fn lemma_interval_in_union_elem(free: Seq<FreeSpan>, k: int, at: int, len: int)
        requires
            0 <= k < free.len(),
        ensures
            interval_in_union(free[k].at as int, free[k].len as int, free, at, len),
    {
        reveal(interval_in_union);
        assert forall|p: int| free[k].at as int <= p < (free[k].at as int) + (free[k].len as int) implies
            point_in_union(p, free, at, len) by {
            assert(free[k] == free[k]);
        }
    }

    pub proof fn lemma_interval_in_union_concat(
        a: int, la: int, lb: int,
        free: Seq<FreeSpan>, at: int, len: int,
    )
        requires
            la >= 0,
            lb >= 0,
            interval_in_union(a, la, free, at, len),
            interval_in_union(a + la, lb, free, at, len),
        ensures
            interval_in_union(a, la + lb, free, at, len),
    {
        reveal(interval_in_union);
    }

    pub proof fn lemma_disjoint_from_union(
        r_at: int, r_len: int,
        x_at: int, x_len: int,
        free: Seq<FreeSpan>, at: int, len: int,
    )
        requires
            r_len > 0,
            x_len > 0,
            disjoint(r_at, r_len, at, len),
            forall|k: int| 0 <= k < free.len() ==> disjoint(r_at, r_len, free[k].at as int, free[k].len as int),
            interval_in_union(x_at, x_len, free, at, len),
        ensures
            disjoint(r_at, r_len, x_at, x_len),
    {
        reveal(interval_in_union);
        if !(r_at + r_len <= x_at || x_at + x_len <= r_at) {
            let p = if r_at >= x_at { r_at } else { x_at };
            assert(r_at <= p < r_at + r_len);
            assert(x_at <= p < x_at + x_len);
            assert(point_in_union(p, free, at, len));
            if at <= p < at + len {
                assert(false);
            } else {
                let k = choose|k: int| 0 <= k < free.len() && (#[trigger] free[k]).at as int <= p < (free[k].at as int) + (free[k].len as int);
                assert(disjoint(r_at, r_len, free[k].at as int, free[k].len as int));
                assert(false);
            }
        }
    }

    impl ContentPool {
        pub open spec fn wf(&self) -> bool {
            &&& self.row_at@.len() == self.row_len@.len()
            &&& self.row_len@.len() <= SPEC_MAX_ROWS
            &&& (self.pool_top as int) <= (self.limit as int)
            &&& (self.limit as int) <= SPEC_MAX_POOL
            &&& free_list_wf(self.free@, self.pool_top as int)
            // Live rows: strictly inside [0, pool_top].
            &&& forall|r: int| 0 <= r < self.row_len@.len() && self.row_len@[r] > 0 ==>
                (self.row_at@[r] as int) + (self.row_len@[r] as int) <= (self.pool_top as int)
            // Pairwise disjointness: live rows vs live rows, and live rows vs free spans.
            &&& forall|r1: int, r2: int|
                0 <= r1 < self.row_len@.len() && 0 <= r2 < self.row_len@.len() && r1 != r2
                && self.row_len@[r1] > 0 && self.row_len@[r2] > 0 ==>
                disjoint(
                    self.row_at@[r1] as int, self.row_len@[r1] as int,
                    self.row_at@[r2] as int, self.row_len@[r2] as int,
                )
            &&& forall|r: int, i: int|
                0 <= r < self.row_len@.len() && 0 <= i < self.free@.len() && self.row_len@[r] > 0 ==>
                disjoint(
                    self.row_at@[r] as int, self.row_len@[r] as int,
                    self.free@[i].at as int, self.free@[i].len as int,
                )
            // Exact entry conservation: no leaked pool entries.
            &&& sum_u32(self.row_len@) + sum_free(self.free@) == self.pool_top as int
        }

        /// Conservation corollary: once every row releases its span, `pool_top == 0` and `free` is empty.
        pub proof fn lemma_empty_rows_implies_empty_pool(&self)
            requires
                self.wf(),
                forall|r: int| 0 <= r < self.row_len@.len() ==> self.row_len@[r] == 0,
            ensures
                self.pool_top == 0,
                self.free@.len() == 0,
        {
            lemma_sum_u32_all_zero(self.row_len@);
            if self.free@.len() > 0 {
                reveal(free_list_wf);
                lemma_sum_free_strict_bound(self.free@, self.pool_top as int);
                assert(sum_free(self.free@) < self.pool_top as int);
                assert(false);
            }
            assert(sum_free(self.free@) == 0);
        }
    }
}

/// Pool entries a row of `lanes` lanes occupies: `ceil(lanes / 128)` on-mask entries, then `lanes` lanes.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        lanes <= 1024,
    ensures
        lanes == 0 ==> r == 0,
        lanes > 0 ==> r as int == ((lanes as int + 127) / 128) + lanes as int,
        r <= 1032,
        lanes > 0 ==> forall|lane: int| 0 <= lane < lanes as int ==>
            #[trigger] (lane / 128) < ((lanes as int + 127) / 128)
            && ((lanes as int + 127) / 128) + lane < r as int,
))]
pub fn span_of(lanes: u32) -> u32 {
    if lanes == 0 {
        0
    } else {
        (lanes + 127) / 128 + lanes
    }
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(i =>
    requires
        free_list_wf(free@, pool_top as int),
    ensures
        i <= free@.len(),
        forall|k: int| 0 <= k < i as int ==> free@[k].at < at,
        forall|k: int| i as int <= k < free@.len() ==> free@[k].at >= at,
))]
fn find_insert_pos(free: &Vec<FreeSpan>, at: u32, pool_top: u32) -> usize {
    let mut i: usize = 0;
    let n = free.len();
    while i < n && free[i].at < at {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n == free@.len(),
                free_list_wf(free@, pool_top as int),
                forall|k: int| 0 <= k < i as int ==> free@[k].at < at,
            ]);
            verus_builtin::decreases(n - i);
        });
        i += 1;
    }
        #[cfg(verus_keep_ghost)]
        proof! {
            if i < n {
                assert(free@[i as int].at >= at);
                assert forall|k: int| i as int <= k < free@.len() implies free@[k].at >= at by {
                    if k > i as int {
                        lemma_free_list_order(free@, pool_top as int, i as int, k);
                    }
                }
            }
        }
    let _ = pool_top;
    i
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(removed =>
    requires
        free_list_wf(old(free)@, pool_top as int),
        i < old(free)@.len(),
    ensures
        removed == old(free)@[i as int],
        removed.len > 0,
        (removed.at as int) + (removed.len as int) < pool_top as int,
        final(free)@.len() == old(free)@.len() - 1,
        free_list_wf(final(free)@, pool_top as int),
        sum_free(final(free)@) + removed.len as int == sum_free(old(free)@),
        forall|k: int| 0 <= k < i as int ==> #[trigger] final(free)@[k] == old(free)@[k],
        forall|k: int| i as int <= k < final(free)@.len() ==> #[trigger] final(free)@[k] == old(free)@[k + 1],
))]
fn remove_free_at(free: &mut Vec<FreeSpan>, i: usize, pool_top: u32) -> FreeSpan {
    let removed = free[i];
    #[cfg(verus_keep_ghost)]
    proof! {
        lemma_free_list_elem(free@, pool_top as int, i as int);
        lemma_sum_free_remove(free@, i as int);
        lemma_free_list_remove(free@, pool_top as int, i as int);
    }
    free.remove(i);
    let _ = pool_top;
    removed
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    requires
        free_list_wf(old(free)@, *old(pool_top) as int),
        i <= old(free)@.len(),
        len > 0,
        (at as int) + (len as int) <= (*old(pool_top) as int),
        i > 0 ==> (old(free)@[i as int - 1].at as int) + (old(free)@[i as int - 1].len as int) < (at as int),
        i < old(free)@.len() ==> (at as int) + (len as int) < (old(free)@[i as int].at as int),
    ensures
        free_list_wf(final(free)@, *final(pool_top) as int),
        (*final(pool_top) as int) <= (*old(pool_top) as int),
        sum_free(final(free)@) + ((*old(pool_top) as int) - (*final(pool_top) as int))
            == sum_free(old(free)@) + (len as int),
        (*final(pool_top) as int) < (*old(pool_top) as int) ==>
            *final(pool_top) == at
            && (*old(pool_top) as int) - (*final(pool_top) as int) == len as int
            && final(free)@ == old(free)@,
        (*final(pool_top) as int) == (*old(pool_top) as int) ==>
            final(free)@.len() == old(free)@.len() + 1
            && final(free)@[i as int] == (FreeSpan { at, len })
            && (forall|k: int| 0 <= k < i as int ==> #[trigger] final(free)@[k] == old(free)@[k])
            && (forall|k: int| i as int + 1 <= k < final(free)@.len() ==> #[trigger] final(free)@[k] == old(free)@[k - 1]),
))]
fn finish_return_free_span(free: &mut Vec<FreeSpan>, pool_top: &mut u32, i: usize, at: u32, len: u32) {
    if at + len == *pool_top {
        let _old_top = *pool_top;
        *pool_top = at;
        #[cfg(verus_keep_ghost)]
        proof! {
            assert forall|k: int| 0 <= k < free@.len() implies
                (free@[k].at as int) + (free@[k].len as int) < (*pool_top as int) by {
                if k < (i as int) - 1 {
                    lemma_free_list_order(free@, _old_top as int, k, (i as int) - 1);
                } else if k == (i as int) - 1 {
                    assert((free@[k].at as int) + (free@[k].len as int) < at as int);
                } else if k == i as int {
                    lemma_free_list_elem(free@, _old_top as int, i as int);
                    assert(false);
                } else {
                    lemma_free_list_elem(free@, _old_top as int, i as int);
                    lemma_free_list_order(free@, _old_top as int, i as int, k);
                    assert(false);
                }
            }
            lemma_free_list_shrink_top(free@, _old_top as int, *pool_top as int);
        }
    } else {
        let span = FreeSpan { at, len };
        #[cfg(verus_keep_ghost)]
        proof! {
            lemma_sum_free_insert(free@, i as int, span);
            lemma_free_list_insert(free@, *pool_top as int, i as int, span);
        }
        free.insert(i, span);
    }
}

/// Return a detached span `[at_in, at_in + len_in)` to the sorted, coalesced free list (or shrink `pool_top`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    requires
        free_list_wf(old(free)@, *old(pool_top) as int),
        len_in > 0,
        (at_in as int) + (len_in as int) <= (*old(pool_top) as int),
        forall|i: int| 0 <= i < old(free)@.len() ==>
            disjoint(old(free)@[i].at as int, old(free)@[i].len as int, at_in as int, len_in as int),
    ensures
        free_list_wf(final(free)@, *final(pool_top) as int),
        (*final(pool_top) as int) <= (*old(pool_top) as int),
        sum_free(final(free)@) + ((*old(pool_top) as int) - (*final(pool_top) as int))
            == sum_free(old(free)@) + (len_in as int),
        forall|k: int| 0 <= k < final(free)@.len() ==>
            interval_in_union(
                final(free)@[k].at as int, final(free)@[k].len as int,
                old(free)@, at_in as int, len_in as int,
            ),
        (*final(pool_top) as int) < (*old(pool_top) as int) ==>
            interval_in_union(
                *final(pool_top) as int, (*old(pool_top) as int) - (*final(pool_top) as int),
                old(free)@, at_in as int, len_in as int,
            ),
))]
pub(crate) fn return_free_span(free: &mut Vec<FreeSpan>, pool_top: &mut u32, at_in: u32, len_in: u32) {
    let mut at = at_in;
    let mut len = len_in;
    let top = *pool_top;
    let mut i = find_insert_pos(free, at, top);

    #[cfg(verus_keep_ghost)]
    proof! {
        lemma_interval_in_union_base(old(free)@, at_in as int, len_in as int);
        assert forall|k: int| 0 <= k < free@.len() implies
            interval_in_union(free@[k].at as int, free@[k].len as int, old(free)@, at_in as int, len_in as int) by {
            lemma_interval_in_union_elem(old(free)@, k, at_in as int, len_in as int);
        }
        if i > 0 {
            assert(disjoint(free@[i as int - 1].at as int, free@[i as int - 1].len as int, at as int, len as int));
        }
        if i < free@.len() {
            assert(disjoint(free@[i as int].at as int, free@[i as int].len as int, at as int, len as int));
        }
    }

    // Merge with left neighbour if touching.
    if i > 0 {
        #[cfg(verus_keep_ghost)]
        proof! {
            lemma_free_list_elem(free@, top as int, i as int - 1);
            if i >= 2 {
                lemma_free_list_order(free@, top as int, i as int - 2, i as int - 1);
            }
        }
        if free[i - 1].at + free[i - 1].len == at {
            i -= 1;
            let prev = remove_free_at(free, i, top);
            #[cfg(verus_keep_ghost)]
            proof! {
                lemma_interval_in_union_concat(prev.at as int, prev.len as int, len as int, old(free)@, at_in as int, len_in as int);
            }
            at = prev.at;
            len += prev.len;
        }
    }

    // Merge with right neighbour if touching.
    if i < free.len() {
        #[cfg(verus_keep_ghost)]
        proof! {
            lemma_free_list_elem(free@, top as int, i as int);
            if i + 1 < free@.len() {
                lemma_free_list_order(free@, top as int, i as int, i as int + 1);
            }
        }
        if at + len == free[i].at {
            let next = remove_free_at(free, i, top);
            #[cfg(verus_keep_ghost)]
            proof! {
                lemma_interval_in_union_concat(at as int, len as int, next.len as int, old(free)@, at_in as int, len_in as int);
            }
            len += next.len;
        }
    }

    finish_return_free_span(free, pool_top, i, at, len);
}

impl Default for ContentPool {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    fn default() -> Self {
        Self::new()
    }
}

impl ContentPool {
    pub fn new() -> ContentPool {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::ensures(|r: ContentPool|
                r.wf() && r.pool_top == 0 && r.free@.len() == 0 && r.limit == 16_777_216
            );
        });
        let row_at = vec![0u32; INITIAL_ROWS];
        let row_len = vec![0u32; INITIAL_ROWS];
        let free: Vec<FreeSpan> = Vec::new();
        #[cfg(verus_keep_ghost)]
        proof! {
            lemma_free_list_empty(0);
            assert(row_len@ =~= Seq::new(SPEC_INITIAL_ROWS as nat, |_i: int| 0u32));
            lemma_sum_u32_zeros(SPEC_INITIAL_ROWS as nat);
            assert(sum_free(free@) == 0);
        }
        ContentPool {
            row_at,
            row_len,
            free,
            pool_top: 0,
            limit: MAX_POOL,
        }
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires self.wf(),
        ensures r == self.pool_top,
    ))]
    pub fn pool_top(&self) -> u32 {
        self.pool_top
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires self.wf(),
        ensures r == self.free@.len(),
    ))]
    pub fn free_count(&self) -> usize {
        self.free.len()
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            self.wf(),
        ensures
            row >= self.row_len@.len() ==> r == 0,
            row < self.row_len@.len() ==> r == self.row_len@[row as int],
    ))]
    pub fn row_len(&self, row: usize) -> u32 {
        if row >= self.row_len.len() {
            0
        } else {
            self.row_len[row]
        }
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            self.wf(),
        ensures
            row >= self.row_at@.len() ==> r == 0,
            row < self.row_at@.len() ==> r == self.row_at@[row as int],
    ))]
    pub fn row_at(&self, row: usize) -> u32 {
        if row >= self.row_at.len() {
            0
        } else {
            self.row_at[row]
        }
    }

    /// Grow `row_at` / `row_len` up to at least `min_rows`, preserving `wf()`.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            old(self).wf(),
            min_rows <= MAX_ROWS,
        ensures
            final(self).wf(),
            final(self).row_len@.len() >= min_rows,
            final(self).row_len@.len() >= old(self).row_len@.len(),
            final(self).pool_top == old(self).pool_top,
            final(self).limit == old(self).limit,
            final(self).free@ == old(self).free@,
            forall|r: int| 0 <= r < old(self).row_len@.len() ==>
                final(self).row_at@[r] == old(self).row_at@[r]
                && final(self).row_len@[r] == old(self).row_len@[r],
            forall|r: int| old(self).row_len@.len() <= r < final(self).row_len@.len() ==>
                final(self).row_at@[r] == 0 && final(self).row_len@[r] == 0,
    ))]
    fn ensure_rows(&mut self, min_rows: usize) {
        if self.row_len.len() >= min_rows {
            return;
        }
        let mut target = if self.row_len.len() < INITIAL_ROWS {
            INITIAL_ROWS
        } else {
            self.row_len.len()
        };
        if target > MAX_ROWS {
            target = MAX_ROWS;
        }
        while target < min_rows {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    target <= MAX_ROWS,
                    target >= 1,
                    min_rows <= MAX_ROWS,
                ]);
                verus_builtin::decreases(MAX_ROWS - target);
            });
            if target >= MAX_ROWS / 2 {
                target = MAX_ROWS;
            } else {
                target *= 2;
            }
        }
        while self.row_len.len() < target {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    self.wf(),
                    target <= MAX_ROWS,
                    target >= min_rows,
                    self.row_len@.len() >= old(self).row_len@.len(),
                    self.pool_top == old(self).pool_top,
                    self.limit == old(self).limit,
                    self.free@ == old(self).free@,
                    forall|r: int| 0 <= r < old(self).row_len@.len() ==>
                        self.row_at@[r] == old(self).row_at@[r]
                        && self.row_len@[r] == old(self).row_len@[r],
                    forall|r: int| old(self).row_len@.len() <= r < self.row_len@.len() ==>
                        self.row_at@[r] == 0 && self.row_len@[r] == 0,
                ]);
                verus_builtin::decreases(if target > self.row_len@.len() { target - self.row_len@.len() } else { 0 });
            });
            #[cfg(verus_keep_ghost)]
            proof! {
                lemma_sum_u32_push_zero(self.row_len@);
            }
            self.row_at.push(0);
            self.row_len.push(0);
        }
    }

    /// Memory for the books of `rows` rows, asked for so that giving a span out or taking one back needs none: between two
    /// free spans lies a row's, so there are never more of them than rows. False when the machine has none.
    #[cfg_attr(verus_keep_ghost, verifier::external_body)]
    pub fn reserve_rows(&mut self, rows: usize) -> bool {
        fn room<T>(v: &mut Vec<T>, to: usize) -> bool {
            v.try_reserve_exact(to.saturating_sub(v.len())).is_ok()
        }
        let to = rows.next_power_of_two().min(MAX_ROWS); // what `ensure_rows` grows to
        rows <= MAX_ROWS && room(&mut self.row_at, to) && room(&mut self.row_len, to) && room(&mut self.free, to + 1)
    }

    /// Cap the pool at its current `pool_top` (for spill self-checks without breaking pool invariants).
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            old(self).wf(),
        ensures
            final(self).wf(),
            final(self).limit == final(self).pool_top,
            final(self).pool_top == old(self).pool_top,
    ))]
    pub fn freeze_limit_at_top(&mut self) {
        self.limit = self.pool_top;
    }

    /// Release row `row`'s current pool span back to the free list (no-op if out of bounds or `row_len[row] == 0`).
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            old(self).wf(),
        ensures
            final(self).wf(),
            final(self).row_len@.len() == old(self).row_len@.len(),
            row < final(self).row_len@.len() ==> final(self).row_len@[row as int] == 0,
            forall|r: int| 0 <= r < final(self).row_len@.len() && r != row as int ==>
                final(self).row_at@[r] == old(self).row_at@[r]
                && final(self).row_len@[r] == old(self).row_len@[r],
            final(self).limit == old(self).limit,
    ))]
    pub fn release_span(&mut self, row: usize) {
        if row >= self.row_len.len() {
            return;
        }
        let len = self.row_len[row];
        if len == 0 {
            return;
        }
        let at = self.row_at[row];
        #[cfg(verus_keep_ghost)]
        proof! {
            lemma_sum_u32_update(self.row_len@, row as int, 0);
            assert forall|i: int| 0 <= i < self.free@.len() implies
                disjoint(self.free@[i].at as int, self.free@[i].len as int, at as int, len as int) by {
                assert(disjoint(self.row_at@[row as int] as int, self.row_len@[row as int] as int,
                    self.free@[i].at as int, self.free@[i].len as int));
            }
        }
        self.row_len[row] = 0;
        return_free_span(&mut self.free, &mut self.pool_top, at, len);
        #[cfg(verus_keep_ghost)]
        proof! {
            assert forall|r: int, k: int|
                0 <= r < self.row_len@.len() && 0 <= k < self.free@.len() && self.row_len@[r] > 0 implies
                disjoint(self.row_at@[r] as int, self.row_len@[r] as int, self.free@[k].at as int, self.free@[k].len as int) by {
                lemma_free_list_elem(self.free@, self.pool_top as int, k);
                assert(disjoint(self.row_at@[r] as int, self.row_len@[r] as int, at as int, len as int));
                lemma_disjoint_from_union(
                    self.row_at@[r] as int, self.row_len@[r] as int,
                    self.free@[k].at as int, self.free@[k].len as int,
                    old(self).free@, at as int, len as int,
                );
            }
            if (self.pool_top as int) < (old(self).pool_top as int) {
                assert forall|r: int| 0 <= r < self.row_len@.len() && self.row_len@[r] > 0 implies
                    (self.row_at@[r] as int) + (self.row_len@[r] as int) <= (self.pool_top as int) by {
                    assert(disjoint(self.row_at@[r] as int, self.row_len@[r] as int, at as int, len as int));
                    lemma_disjoint_from_union(
                        self.row_at@[r] as int, self.row_len@[r] as int,
                        self.pool_top as int, (old(self).pool_top as int) - (self.pool_top as int),
                        old(self).free@, at as int, len as int,
                    );
                }
            }
        }
    }

    /// Ensure row `row` owns a pool span of at least `len` entries, returning `Some(at)` or `None` on spill.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
        requires
            old(self).wf(),
            row < 1_048_576,
            len <= 1032,
        ensures
            final(self).wf(),
            final(self).limit == old(self).limit,
            (row as int) < final(self).row_len@.len(),
            match res {
                Some(at) => {
                    &&& final(self).row_at@[row as int] == at
                    &&& final(self).row_len@[row as int] >= len
                    &&& (len > 0 ==> (at as int) + (final(self).row_len@[row as int] as int) <= (final(self).pool_top as int))
                }
                None => final(self).row_len@[row as int] == 0,
            },
            forall|r: int| 0 <= r < old(self).row_len@.len() && r != row as int ==>
                final(self).row_at@[r] == old(self).row_at@[r]
                && final(self).row_len@[r] == old(self).row_len@[r],
    ))]
    pub fn take_span(&mut self, row: usize, len: u32) -> Option<u32> {
        if row >= self.row_len.len() {
            self.ensure_rows(row + 1);
        }
        if self.row_len[row] >= len {
            return Some(self.row_at[row]);
        }
        self.release_span(row);

        let n = self.free.len();
        let mut i: usize = 0;
        while i < n {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    i <= n,
                    n == self.free@.len(),
                    row < self.row_len@.len(),
                    self.row_len@.len() >= old(self).row_len@.len(),
                    self.wf(),
                    self.row_len@[row as int] == 0,
                    0 < len <= 1032,
                    self.limit == old(self).limit,
                    forall|r: int| 0 <= r < old(self).row_len@.len() && r != row as int ==>
                        self.row_at@[r] == old(self).row_at@[r]
                        && self.row_len@[r] == old(self).row_len@[r],
                ]);
                verus_builtin::decreases(n - i);
            });
            let f = self.free[i];
            if f.len >= len {
                let at = f.at;
                #[cfg(verus_keep_ghost)]
                proof! {
                    lemma_free_list_elem(self.free@, self.pool_top as int, i as int);
                    assert forall|r: int| 0 <= r < self.row_len@.len() && self.row_len@[r] > 0 implies
                        disjoint(self.row_at@[r] as int, self.row_len@[r] as int, at as int, len as int) by {
                        assert(disjoint(self.row_at@[r] as int, self.row_len@[r] as int,
                            self.free@[i as int].at as int, self.free@[i as int].len as int));
                    }
                }
                if f.len == len {
                    #[cfg(verus_keep_ghost)]
                    proof! {
                        let fb = self.free@;
                        let fa = fb.remove(i as int);
                        lemma_sum_free_remove(fb, i as int);
                        lemma_free_list_remove(fb, self.pool_top as int, i as int);
                        assert forall|r: int, k: int|
                            0 <= r < self.row_len@.len() && 0 <= k < fa.len() && self.row_len@[r] > 0 implies
                            disjoint(self.row_at@[r] as int, self.row_len@[r] as int, fa[k].at as int, fa[k].len as int) by {
                            let ok = if k < i as int { k } else { k + 1 };
                            assert(fa[k] == fb[ok]);
                        }
                        assert forall|k: int| 0 <= k < fa.len() implies
                            disjoint(at as int, len as int, fa[k].at as int, fa[k].len as int) by {
                            let ok = if k < i as int { k } else { k + 1 };
                            assert(fa[k] == fb[ok]);
                            if ok < i as int {
                                lemma_free_list_order(fb, self.pool_top as int, ok, i as int);
                            } else {
                                lemma_free_list_order(fb, self.pool_top as int, i as int, ok);
                            }
                        }
                    }
                    self.free.remove(i);
                } else {
                    let rem = FreeSpan {
                        at: f.at + len,
                        len: f.len - len,
                    };
                    #[cfg(verus_keep_ghost)]
                    proof! {
                        lemma_sum_free_update(self.free@, i as int, rem);
                        lemma_free_list_update_tail(self.free@, self.pool_top as int, i as int, rem);
                        let fa = self.free@.update(i as int, rem);
                        assert forall|k: int| 0 <= k < fa.len() implies
                            disjoint(at as int, len as int, fa[k].at as int, fa[k].len as int) by {
                            if k == i as int {
                                assert(fa[k] == rem);
                            } else if k < i as int {
                                assert(fa[k] == self.free@[k]);
                                lemma_free_list_order(self.free@, self.pool_top as int, k, i as int);
                            } else {
                                assert(fa[k] == self.free@[k]);
                                lemma_free_list_order(self.free@, self.pool_top as int, i as int, k);
                            }
                        }
                        assert forall|r: int, k: int|
                            0 <= r < self.row_len@.len() && 0 <= k < fa.len() && self.row_len@[r] > 0 implies
                            disjoint(self.row_at@[r] as int, self.row_len@[r] as int, fa[k].at as int, fa[k].len as int) by {
                            if k == i as int {
                                assert(disjoint(self.row_at@[r] as int, self.row_len@[r] as int,
                                    self.free@[i as int].at as int, self.free@[i as int].len as int));
                            } else {
                                assert(fa[k] == self.free@[k]);
                            }
                        }
                    }
                    self.free[i] = rem;
                }
                #[cfg(verus_keep_ghost)]
                proof! {
                    lemma_sum_u32_update(self.row_len@, row as int, len);
                }
                self.row_at[row] = at;
                self.row_len[row] = len;
                return Some(at);
            }
            i += 1;
        }

        if self.pool_top + len > self.limit {
            return None;
        }
        let at = self.pool_top;
        self.pool_top = at + len;
        #[cfg(verus_keep_ghost)]
        proof! {
            lemma_free_list_weaken_top(self.free@, at as int, self.pool_top as int);
            assert forall|k: int| 0 <= k < self.free@.len() implies
                disjoint(at as int, len as int, self.free@[k].at as int, self.free@[k].len as int) by {
                lemma_free_list_elem(self.free@, at as int, k);
            }
            lemma_sum_u32_update(self.row_len@, row as int, len);
        }
        self.row_at[row] = at;
        self.row_len[row] = len;
        Some(at)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn span_of_matches_std430_masks_plus_lanes() {
        assert_eq!(span_of(0), 0);
        assert_eq!(span_of(1), 2);
        assert_eq!(span_of(128), 129);
        assert_eq!(span_of(129), 131);
        assert_eq!(span_of(1024), 1032);
    }

    #[test]
    fn pool_coalesces_splits_shrinks_and_spills() {
        let mut p = ContentPool::new();
        for r in 0..3 {
            assert_eq!(p.take_span(r, 82), Some((r as u32) * 82));
        }
        assert_eq!(p.pool_top(), 246);

        p.release_span(1);
        p.release_span(0);
        assert_eq!(p.take_span(3, 164), Some(0));
        assert_eq!(p.pool_top(), 246);

        p.release_span(3);
        assert_eq!(p.take_span(4, 10), Some(0));
        assert_eq!(p.take_span(5, 10), Some(10));
        assert_eq!(p.pool_top(), 246);

        p.release_span(2);
        assert_eq!(p.pool_top(), 20);
        p.release_span(5);
        p.release_span(4);
        assert_eq!(p.pool_top(), 0);
        assert_eq!(p.free_count(), 0);

        // Out-of-order three-way merge.
        for r in 0..4 {
            p.take_span(r, 82);
        }
        p.release_span(2);
        p.release_span(0);
        p.release_span(1);
        assert_eq!(p.take_span(4, 246), Some(0));
        assert_eq!(p.pool_top(), 328);
        p.release_span(4);
        p.release_span(3);
        assert_eq!(p.pool_top(), 0);

        // Spill test.
        assert_eq!(p.take_span(0, 82), Some(0));
        p.freeze_limit_at_top();
        assert_eq!(p.take_span(6, 4), None);
        assert_eq!(p.row_len(6), 0);
    }

    #[test]
    fn high_row_indices_grow_past_initial_and_8192() {
        let mut p = ContentPool::new();
        assert_eq!(p.row_len(20_000), 0);
        assert_eq!(p.row_at(20_000), 0);
        p.release_span(20_000);

        assert_eq!(p.take_span(4096, 17), Some(0));
        assert_eq!(p.take_span(20_000, 20), Some(17));
        assert_eq!(p.row_at(4096), 0);
        assert_eq!(p.row_len(4096), 17);
        assert_eq!(p.row_at(20_000), 17);
        assert_eq!(p.row_len(20_000), 20);
        assert_eq!(p.pool_top(), 37);

        p.release_span(4096);
        p.release_span(20_000);
        assert_eq!(p.pool_top(), 0);
        assert_eq!(p.free_count(), 0);
    }
}
