//! Verus-verified uniform XY spatial hash grid for `HitGrid` (`managed/Alloy/Db/HitGrid.cs`).
//!
//! Proves:
//! - Exact filing completeness: a cell-filed object `o` is present in `buckets[bucket(cx, cy)]`
//!   for every cell `(cx, cy)` in its rectangle `[x0..=x1] x [y0..=y1]`, and nowhere else.
//! - Mutual exclusion: no object is both cell-filed and on the oversize list.
//! - Exact entry conservation: `entries_live == sum_b buckets[b].len() <= entry_cap`.
//! - Starvation safety: when the entry pool cannot fit an object's cells, it is cleanly routed
//!   to `oversize` with zero partial bucket entries left behind.
//! - Query deduplication & bounds: `begin_query` and `gather_cell` never write past `out.len()`,
//!   never emit duplicate objects within a stamp epoch, and clear stamps safely on wraparound.

extern crate alloc;

use alloc::vec;
use alloc::vec::Vec;

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BUCKETS: usize = 16384;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_CELLS_PER_OBJECT: usize = 32;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_OBJECTS_LIMIT: usize = 1_048_576;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FILE_REMOVED: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FILE_UNCHANGED: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FILE_CELLS: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FILE_OVERSIZE: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FILE_STARVED: u8 = 4;

#[derive(Debug)]
pub struct HitGrid {
    pub max_objects: usize,
    pub entry_cap: usize,
    pub buckets: Vec<Vec<u32>>,
    pub entries_live: usize,
    pub obj_filed: Vec<bool>,
    pub obj_oversize: Vec<bool>,
    pub obj_x0: Vec<i32>,
    pub obj_y0: Vec<i32>,
    pub obj_x1: Vec<i32>,
    pub obj_y1: Vec<i32>,
    pub oversize: Vec<u32>,
    pub stamp: Vec<u32>,
    pub stamp_now: u32,
    pub filed_total: u32,
    pub refiles: u64,
    pub refiles_skipped: u64,
    pub truncated: u64,
    pub starved_objects: u64,
}

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExHitGrid(HitGrid);

    #[verifier::opaque]
    pub open spec fn spec_bucket(cx: i32, cy: i32) -> int {
        let ux = cx as u32;
        let uy = cy as u32;
        let hx = ((ux as int * 0x9E37_79B1int) % 0x1_0000_0000int) as u32;
        let hy = ((uy as int * 0x85EB_CA77int) % 0x1_0000_0000int) as u32;
        (((hx ^ hy) >> 2u32) & 0x3FFFu32) as int
    }

    pub proof fn lemma_spec_bucket_range(cx: i32, cy: i32)
        ensures
            0 <= spec_bucket(cx, cy) < BUCKETS as int,
    {
        reveal(spec_bucket);
        let ux = cx as u32;
        let uy = cy as u32;
        let hx = ((ux as int * 0x9E37_79B1int) % 0x1_0000_0000int) as u32;
        let hy = ((uy as int * 0x85EB_CA77int) % 0x1_0000_0000int) as u32;
        let r = ((hx ^ hy) >> 2u32) & 0x3FFFu32;
        assert(r < 16384u32) by (bit_vector)
            requires r == (((hx ^ hy) >> 2u32) & 0x3FFFu32);
    }

    pub open spec fn vec_distinct(v: Seq<u32>) -> bool {
        forall|i: int, j: int| 0 <= i < v.len() && 0 <= j < v.len() && i != j ==> v[i] != v[j]
    }

    pub open spec fn vec_contains_u32(v: Seq<u32>, x: u32) -> bool {
        exists|i: int| 0 <= i < v.len() && v[i] == x
    }

    pub open spec fn rect_hits_bucket(x0: i32, y0: i32, x1: i32, y1: i32, b: int) -> bool {
        exists|cx: i32, cy: i32|
            x0 <= cx && cx <= x1 && y0 <= cy && cy <= y1 && spec_bucket(cx, cy) == b
    }

    pub open spec fn sum_bucket_lens(buckets: Seq<Vec<u32>>, n: int) -> int
        decreases n,
    {
        if n <= 0 {
            0
        } else {
            sum_bucket_lens(buckets, n - 1) + buckets[n - 1]@.len() as int
        }
    }

    proof fn lemma_sum_bucket_lens_nonneg(buckets: Seq<Vec<u32>>, n: int)
        requires
            0 <= n <= buckets.len(),
        ensures
            sum_bucket_lens(buckets, n) >= 0,
        decreases n,
    {
        if n > 0 {
            lemma_sum_bucket_lens_nonneg(buckets, n - 1);
        }
    }

    proof fn lemma_sum_bucket_lens_zero(buckets: Seq<Vec<u32>>, n: int)
        requires
            0 <= n <= buckets.len(),
            forall|b: int| 0 <= b < n ==> buckets[b]@.len() == 0,
        ensures
            sum_bucket_lens(buckets, n) == 0,
        decreases n,
    {
        if n > 0 {
            lemma_sum_bucket_lens_zero(buckets, n - 1);
        }
    }

    proof fn lemma_sum_bucket_lens_eq(a: Seq<Vec<u32>>, b: Seq<Vec<u32>>, n: int)
        requires
            0 <= n <= a.len(),
            n <= b.len(),
            forall|i: int| 0 <= i < n ==> a[i]@.len() == b[i]@.len(),
        ensures
            sum_bucket_lens(a, n) == sum_bucket_lens(b, n),
        decreases n,
    {
        if n > 0 {
            lemma_sum_bucket_lens_eq(a, b, n - 1);
        }
    }

    proof fn lemma_sum_bucket_lens_update(
        old_b: Seq<Vec<u32>>,
        new_b: Seq<Vec<u32>>,
        n: int,
        idx: int,
    )
        requires
            0 <= idx < n <= old_b.len(),
            n <= new_b.len(),
            forall|i: int| 0 <= i < n && i != idx ==> new_b[i]@.len() == old_b[i]@.len(),
        ensures
            sum_bucket_lens(new_b, n)
                == sum_bucket_lens(old_b, n)
                    + new_b[idx]@.len() as int
                    - old_b[idx]@.len() as int,
        decreases n,
    {
        if n - 1 == idx {
            lemma_sum_bucket_lens_eq(new_b, old_b, n - 1);
        } else {
            lemma_sum_bucket_lens_update(old_b, new_b, n - 1, idx);
        }
    }

    proof fn lemma_sum_bucket_lens_elem_le(buckets: Seq<Vec<u32>>, n: int, idx: int)
        requires
            0 <= idx < n <= buckets.len(),
        ensures
            buckets[idx]@.len() as int <= sum_bucket_lens(buckets, n),
        decreases n,
    {
        if idx == n - 1 {
            lemma_sum_bucket_lens_nonneg(buckets, n - 1);
        } else {
            lemma_sum_bucket_lens_elem_le(buckets, n - 1, idx);
        }
    }

    #[verifier::opaque]
    pub open spec fn lengths_ok(g: &HitGrid) -> bool {
        1 <= g.max_objects <= MAX_OBJECTS_LIMIT
            && g.entry_cap == g.max_objects * 2
            && g.buckets@.len() == BUCKETS
            && g.obj_filed@.len() == g.max_objects
            && g.obj_oversize@.len() == g.max_objects
            && g.obj_x0@.len() == g.max_objects
            && g.obj_y0@.len() == g.max_objects
            && g.obj_x1@.len() == g.max_objects
            && g.obj_y1@.len() == g.max_objects
            && g.stamp@.len() == g.max_objects
            && g.entries_live <= g.entry_cap
            && g.entries_live as int == sum_bucket_lens(g.buckets@, BUCKETS as int)
    }

    #[verifier::opaque]
    pub open spec fn objects_ok(
        max_objects: usize,
        obj_filed: Seq<bool>,
        obj_oversize: Seq<bool>,
        obj_x0: Seq<i32>,
        obj_y0: Seq<i32>,
        obj_x1: Seq<i32>,
        obj_y1: Seq<i32>,
    ) -> bool {
        obj_filed.len() == max_objects
            && obj_oversize.len() == max_objects
            && obj_x0.len() == max_objects
            && obj_y0.len() == max_objects
            && obj_x1.len() == max_objects
            && obj_y1.len() == max_objects
            && (forall|o: int| 0 <= o < max_objects as int ==> {
                !(obj_filed[o] && obj_oversize[o])
                && (obj_filed[o] ==> {
                    obj_x0[o] <= obj_x1[o]
                    && obj_y0[o] <= obj_y1[o]
                    && (obj_x1[o] as int - obj_x0[o] as int + 1) <= MAX_CELLS_PER_OBJECT as int
                    && (obj_y1[o] as int - obj_y0[o] as int + 1) <= MAX_CELLS_PER_OBJECT as int
                    && (obj_x1[o] as int - obj_x0[o] as int + 1)
                        * (obj_y1[o] as int - obj_y0[o] as int + 1) <= MAX_CELLS_PER_OBJECT as int
                })
            })
    }

    #[verifier::opaque]
    pub open spec fn oversize_ok(
        oversize: Seq<u32>,
        obj_oversize: Seq<bool>,
        max_objects: usize,
    ) -> bool {
        obj_oversize.len() == max_objects
            && vec_distinct(oversize)
            && (forall|i: int| 0 <= i < oversize.len() ==>
                (oversize[i] as int) < max_objects as int && obj_oversize[oversize[i] as int])
            && (forall|o: int| 0 <= o < max_objects as int && obj_oversize[o] ==>
                exists|i: int| 0 <= i < oversize.len() && oversize[i] as int == o)
    }

    #[verifier::opaque]
    pub open spec fn buckets_ok(
        buckets: Seq<Vec<u32>>,
        max_objects: usize,
        obj_filed: Seq<bool>,
        obj_x0: Seq<i32>,
        obj_y0: Seq<i32>,
        obj_x1: Seq<i32>,
        obj_y1: Seq<i32>,
    ) -> bool {
        buckets.len() == BUCKETS
            && obj_filed.len() == max_objects
            && obj_x0.len() == max_objects
            && obj_y0.len() == max_objects
            && obj_x1.len() == max_objects
            && obj_y1.len() == max_objects
            && (forall|b: int| 0 <= b < BUCKETS as int ==> {
                vec_distinct(buckets[b]@)
                && (forall|i: int| 0 <= i < buckets[b]@.len() ==> {
                    let o = (#[trigger] buckets[b]@[i]) as int;
                    0 <= o < max_objects as int
                        && obj_filed[o]
                        && rect_hits_bucket(obj_x0[o], obj_y0[o], obj_x1[o], obj_y1[o], b)
                })
            })
            && (forall|o: int, cx: i32, cy: i32|
                0 <= o < max_objects as int
                && obj_filed[o]
                && obj_x0[o] <= cx && cx <= obj_x1[o]
                && obj_y0[o] <= cy && cy <= obj_y1[o]
                ==> vec_contains_u32(buckets[spec_bucket(cx, cy)]@, o as u32))
    }

    pub open spec fn hit_grid_wf(g: &HitGrid) -> bool {
        lengths_ok(g)
            && objects_ok(
                g.max_objects,
                g.obj_filed@,
                g.obj_oversize@,
                g.obj_x0@,
                g.obj_y0@,
                g.obj_x1@,
                g.obj_y1@,
            )
            && oversize_ok(g.oversize@, g.obj_oversize@, g.max_objects)
            && buckets_ok(
                g.buckets@,
                g.max_objects,
                g.obj_filed@,
                g.obj_x0@,
                g.obj_y0@,
                g.obj_x1@,
                g.obj_y1@,
            )
    }

    /// Exact hash equality between exec wrapping multiplication and `spec_bucket`.
    proof fn lemma_u32_wrapping_mul_mod(a: u32, b: u32)
        ensures
            ((a as int * b as int) % 0x1_0000_0000int) as u32 == a.wrapping_mul(b),
    {
        // vstd defines wrapping_mul as ((a * b) % (u32::MAX + 1)) as u32.
    }
}

/// Exact XY cell-coordinate hash matching `HitGrid.Bucket(cx, cy)`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(b =>
    ensures
        b < BUCKETS,
        b as int == spec_bucket(cx, cy),
))]
pub fn bucket_index(cx: i32, cy: i32) -> usize {
    let hx = (cx as u32).wrapping_mul(0x9E37_79B1u32);
    let hy = (cy as u32).wrapping_mul(0x85EB_CA77u32);
    let r = ((hx ^ hy) >> 2u32) & 0x3FFFu32;
    #[cfg(verus_keep_ghost)]
    proof! {
        reveal(spec_bucket);
        lemma_u32_wrapping_mul_mod(cx as u32, 0x9E37_79B1u32);
        lemma_u32_wrapping_mul_mod(cy as u32, 0x85EB_CA77u32);
        assert(r < 16384u32) by (bit_vector)
            requires r == (((hx ^ hy) >> 2u32) & 0x3FFFu32);
    }
    r as usize
}

/// Insert `val` into `v` if not already present. Returns `true` iff newly inserted.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(added =>
    requires
        vec_distinct(old(v)@),
    ensures
        vec_distinct(final(v)@),
        vec_contains_u32(final(v)@, val),
        forall|x: u32| vec_contains_u32(final(v)@, x)
            <==> (vec_contains_u32(old(v)@, x) || x == val),
        added <==> !vec_contains_u32(old(v)@, val),
        final(v)@.len() == old(v)@.len() + if added { 1int } else { 0int },
))]
fn vec_insert_unique(v: &mut Vec<u32>, val: u32) -> bool {
    let len = v.len();
    let mut i: usize = 0;
    while i < len {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= len,
                len == v@.len(),
                v@ == old(v)@,
                vec_distinct(v@),
                forall|j: int| 0 <= j < i as int ==> v@[j] != val,
            ]);
            verus_builtin::decreases(len - i);
        });
        if v[i] == val {
            return false;
        }
        i += 1;
    }
    v.push(val);
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(v@[len as int] == val);
        assert forall|x: u32| vec_contains_u32(v@, x)
            <==> (vec_contains_u32(old(v)@, x) || x == val) by {
            if vec_contains_u32(v@, x) {
                let k = choose|k: int| 0 <= k < v@.len() && v@[k] == x;
                if k < len as int {
                    assert(old(v)@[k] == x);
                }
            } else if vec_contains_u32(old(v)@, x) {
                let k = choose|k: int| 0 <= k < old(v)@.len() && old(v)@[k] == x;
                assert(v@[k] == x);
            }
        };
    }
    true
}

/// Swap-remove `val` from `v` if present. Returns `true` iff removed.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(removed =>
    requires
        vec_distinct(old(v)@),
    ensures
        vec_distinct(final(v)@),
        !vec_contains_u32(final(v)@, val),
        forall|x: u32| vec_contains_u32(final(v)@, x)
            <==> (vec_contains_u32(old(v)@, x) && x != val),
        removed <==> vec_contains_u32(old(v)@, val),
        final(v)@.len() == old(v)@.len() - if removed { 1int } else { 0int },
))]
fn vec_remove_unique(v: &mut Vec<u32>, val: u32) -> bool {
    let len = v.len();
    let mut idx: usize = 0;
    let mut found: bool = false;
    while idx < len && !found {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                idx <= len,
                len == v@.len(),
                v@ == old(v)@,
                vec_distinct(v@),
                !found ==> forall|j: int| 0 <= j < idx as int ==> v@[j] != val,
                found ==> (idx < len && v@[idx as int] == val),
            ]);
            verus_builtin::decreases((len - idx, if found { 0int } else { 1int }));
        });
        if v[idx] == val {
            found = true;
        } else {
            idx += 1;
        }
    }
    if !found {
        return false;
    }
    let last = v.pop();
    if idx < v.len() {
        if let Some(last_v) = last {
            v[idx] = last_v;
        }
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        let ov = old(v)@;
        assert(v@.len() == ov.len() - 1);
        assert(vec_distinct(v@)) by {
            assert forall|i: int, j: int|
                0 <= i < v@.len() && 0 <= j < v@.len() && i != j
                implies v@[i] != v@[j] by {
                let oi = if i == idx as int { ov.len() - 1 } else { i };
                let oj = if j == idx as int { ov.len() - 1 } else { j };
                assert(0 <= oi < ov.len() && 0 <= oj < ov.len() && oi != oj);
                assert(v@[i] == ov[oi] && v@[j] == ov[oj]);
            };
        };
        assert forall|x: u32| vec_contains_u32(v@, x)
            <==> (vec_contains_u32(ov, x) && x != val) by {
            if vec_contains_u32(v@, x) {
                let k = choose|k: int| 0 <= k < v@.len() && v@[k] == x;
                let ok = if k == idx as int { ov.len() - 1 } else { k };
                assert(0 <= ok < ov.len() && ok != idx as int);
                assert(ov[ok] == x);
                assert(ov[ok] != ov[idx as int]);
            }
            if vec_contains_u32(ov, x) && x != val {
                let ok = choose|ok: int| 0 <= ok < ov.len() && ov[ok] == x;
                assert(ok != idx as int);
                if ok == ov.len() - 1 {
                    assert(idx < v@.len());
                    assert(v@[idx as int] == x);
                } else {
                    assert(ok < v@.len());
                    assert(v@[ok] == x);
                }
            }
        };
    }
    true
}

/// Insert `o_u32` into `buckets[b]` if not already present, updating `entries_live`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    requires
        old(buckets)@.len() == BUCKETS,
        b < BUCKETS,
        vec_distinct(old(buckets)@[b as int]@),
        *old(entries_live) as int == sum_bucket_lens(old(buckets)@, BUCKETS as int),
        *old(entries_live) < usize::MAX,
    ensures
        final(buckets)@.len() == BUCKETS,
        forall|i: int| 0 <= i < BUCKETS as int && i != b as int ==>
            final(buckets)@[i]@ == old(buckets)@[i]@,
        vec_distinct(final(buckets)@[b as int]@),
        vec_contains_u32(final(buckets)@[b as int]@, o_u32),
        forall|x: u32| vec_contains_u32(final(buckets)@[b as int]@, x)
            <==> (vec_contains_u32(old(buckets)@[b as int]@, x) || x == o_u32),
        *final(entries_live) as int == sum_bucket_lens(final(buckets)@, BUCKETS as int),
        *final(entries_live) <= *old(entries_live) + 1,
))]
fn buckets_insert_cell(buckets: &mut Vec<Vec<u32>>, entries_live: &mut usize, b: usize, o_u32: u32) {
    let added = vec_insert_unique(&mut buckets[b], o_u32);
    #[cfg(verus_keep_ghost)]
    proof! {
        lemma_sum_bucket_lens_update(old(buckets)@, buckets@, BUCKETS as int, b as int);
    }
    if added {
        *entries_live = *entries_live + 1;
    }
}

/// Remove `o_u32` from `buckets[b]` if present, updating `entries_live`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    requires
        old(buckets)@.len() == BUCKETS,
        b < BUCKETS,
        vec_distinct(old(buckets)@[b as int]@),
        *old(entries_live) as int == sum_bucket_lens(old(buckets)@, BUCKETS as int),
    ensures
        final(buckets)@.len() == BUCKETS,
        forall|i: int| 0 <= i < BUCKETS as int && i != b as int ==>
            final(buckets)@[i]@ == old(buckets)@[i]@,
        vec_distinct(final(buckets)@[b as int]@),
        !vec_contains_u32(final(buckets)@[b as int]@, o_u32),
        forall|x: u32| vec_contains_u32(final(buckets)@[b as int]@, x)
            <==> (vec_contains_u32(old(buckets)@[b as int]@, x) && x != o_u32),
        *final(entries_live) as int == sum_bucket_lens(final(buckets)@, BUCKETS as int),
        *final(entries_live) <= *old(entries_live),
))]
fn buckets_remove_cell(buckets: &mut Vec<Vec<u32>>, entries_live: &mut usize, b: usize, o_u32: u32) {
    let removed = vec_remove_unique(&mut buckets[b], o_u32);
    #[cfg(verus_keep_ghost)]
    proof! {
        lemma_sum_bucket_lens_update(old(buckets)@, buckets@, BUCKETS as int, b as int);
        if removed {
            lemma_sum_bucket_lens_elem_le(old(buckets)@, BUCKETS as int, b as int);
            assert(old(buckets)@[b as int]@.len() >= 1);
        }
    }
    if removed {
        *entries_live = *entries_live - 1;
    }
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(g =>
    requires
        1 <= max_objects <= MAX_OBJECTS_LIMIT,
    ensures
        hit_grid_wf(&g),
        g.max_objects == max_objects,
        g.entries_live == 0,
        g.oversize@.len() == 0,
))]
pub fn new_hit_grid(max_objects: usize) -> HitGrid {
    let mut buckets: Vec<Vec<u32>> = Vec::with_capacity(BUCKETS);
    let mut b: usize = 0;
    while b < BUCKETS {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                b <= BUCKETS,
                buckets@.len() == b as int,
                forall|i: int| 0 <= i < b as int ==> buckets@[i]@.len() == 0,
            ]);
            verus_builtin::decreases(BUCKETS - b);
        });
        buckets.push(Vec::new());
        b += 1;
    }
    let g = HitGrid {
        max_objects,
        entry_cap: max_objects * 2,
        buckets,
        entries_live: 0,
        obj_filed: vec![false; max_objects],
        obj_oversize: vec![false; max_objects],
        obj_x0: vec![0i32; max_objects],
        obj_y0: vec![0i32; max_objects],
        obj_x1: vec![0i32; max_objects],
        obj_y1: vec![0i32; max_objects],
        oversize: Vec::new(),
        stamp: vec![0u32; max_objects],
        stamp_now: 0,
        filed_total: 0,
        refiles: 0,
        refiles_skipped: 0,
        truncated: 0,
        starved_objects: 0,
    };
    #[cfg(verus_keep_ghost)]
    proof! {
        lemma_sum_bucket_lens_zero(g.buckets@, BUCKETS as int);
        reveal(lengths_ok);
        reveal(objects_ok);
        reveal(oversize_ok);
        reveal(buckets_ok);
    }
    g
}

impl HitGrid {
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn new(max_objects: usize) -> Self {
        let clamped = if max_objects < 1 {
            1
        } else if max_objects > MAX_OBJECTS_LIMIT {
            MAX_OBJECTS_LIMIT
        } else {
            max_objects
        };
        new_hit_grid(clamped)
    }

    pub fn entry_cap(&self) -> usize { self.entry_cap }
    pub fn entries_live(&self) -> usize { self.entries_live }
    pub fn oversize_len(&self) -> usize { self.oversize.len() }
    pub fn filed_total(&self) -> u32 { self.filed_total }
    pub fn refiles(&self) -> u64 { self.refiles }
    pub fn refiles_skipped(&self) -> u64 { self.refiles_skipped }
    pub fn truncated(&self) -> u64 { self.truncated }
    pub fn starved_objects(&self) -> u64 { self.starved_objects }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires hit_grid_wf(old(self)),
        ensures hit_grid_wf(final(self)),
    ))]
    pub fn note_truncated(&mut self) {
        self.truncated = self.truncated.saturating_add(1);
        #[cfg(verus_keep_ghost)]
        proof! { reveal(lengths_ok); }
    }

    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires hit_grid_wf(self),
    ))]
    pub fn describe(&self, o: usize) -> (bool, bool, i32, i32, i32, i32) {
        #[cfg(verus_keep_ghost)]
        proof! { reveal(lengths_ok); }
        if o >= self.max_objects {
            return (false, false, 0, 0, 0, 0);
        }
        (
            self.obj_filed[o],
            self.obj_oversize[o],
            self.obj_x0[o],
            self.obj_y0[o],
            self.obj_x1[o],
            self.obj_y1[o],
        )
    }

    /// Remove object `o` from every bucket it occupies (or from `oversize`).
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            hit_grid_wf(old(self)),
        ensures
            hit_grid_wf(final(self)),
            final(self).max_objects == old(self).max_objects,
            o < final(self).max_objects ==> (
                !final(self).obj_filed@[o as int]
                && !final(self).obj_oversize@[o as int]
            ),
    ))]
    pub fn remove(&mut self, o: usize) {
        #[cfg(verus_keep_ghost)]
        proof! {
            reveal(lengths_ok);
            reveal(objects_ok);
            reveal(oversize_ok);
            reveal(buckets_ok);
        }
        if o >= self.max_objects {
            return;
        }
        let o_u32 = o as u32;
        if self.obj_oversize[o] {
            self.obj_oversize[o] = false;
            let _ = vec_remove_unique(&mut self.oversize, o_u32);
            #[cfg(verus_keep_ghost)]
            proof! {
                reveal(lengths_ok);
                reveal(objects_ok);
                reveal(oversize_ok);
                reveal(buckets_ok);
                assert forall|i: int| 0 <= i < self.oversize@.len() implies
                    (self.oversize@[i] as int) < self.max_objects as int
                    && self.obj_oversize@[self.oversize@[i] as int] by {
                    let x = self.oversize@[i];
                    assert(vec_contains_u32(self.oversize@, x));
                    assert(vec_contains_u32(old(self).oversize@, x) && x != o_u32);
                    let k = choose|k: int| 0 <= k < old(self).oversize@.len() && old(self).oversize@[k] == x;
                    assert(old(self).oversize@[k] as int == x as int);
                };
                assert forall|s: int| 0 <= s < self.max_objects as int && self.obj_oversize@[s] implies
                    exists|i: int| 0 <= i < self.oversize@.len() && self.oversize@[i] as int == s by {
                    assert(s != o as int);
                    assert(old(self).obj_oversize@[s]);
                    let k = choose|k: int| 0 <= k < old(self).oversize@.len() && old(self).oversize@[k] as int == s;
                    assert(vec_contains_u32(old(self).oversize@, s as u32));
                    assert(vec_contains_u32(self.oversize@, s as u32));
                };
            }
            return;
        }
        if !self.obj_filed[o] {
            return;
        }
        let x0 = self.obj_x0[o];
        let y0 = self.obj_y0[o];
        let x1 = self.obj_x1[o];
        let y1 = self.obj_y1[o];
        let nx = ((x1 as i64) - (x0 as i64) + 1) as usize;
        let ny = ((y1 as i64) - (y0 as i64) + 1) as usize;

        let mut dy: usize = 0;
        while dy < ny {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    dy <= ny,
                    ny <= MAX_CELLS_PER_OBJECT,
                    nx <= MAX_CELLS_PER_OBJECT,
                    nx == (x1 as int - x0 as int + 1),
                    ny == (y1 as int - y0 as int + 1),
                    o < self.max_objects,
                    o_u32 as int == o as int,
                    self.max_objects == old(self).max_objects,
                    self.entry_cap == old(self).entry_cap,
                    self.obj_filed@ == old(self).obj_filed@,
                    self.obj_oversize@ == old(self).obj_oversize@,
                    self.obj_x0@ == old(self).obj_x0@,
                    self.obj_y0@ == old(self).obj_y0@,
                    self.obj_x1@ == old(self).obj_x1@,
                    self.obj_y1@ == old(self).obj_y1@,
                    self.oversize@ == old(self).oversize@,
                    self.stamp@ == old(self).stamp@,
                    self.buckets@.len() == BUCKETS,
                    self.entries_live <= self.entry_cap,
                    self.entries_live as int == sum_bucket_lens(self.buckets@, BUCKETS as int),
                    forall|b: int| 0 <= b < BUCKETS as int ==> {
                        vec_distinct(self.buckets@[b]@)
                        && (forall|x: u32| x != o_u32 ==>
                            (vec_contains_u32(self.buckets@[b]@, x)
                                <==> vec_contains_u32(old(self).buckets@[b]@, x)))
                        && (vec_contains_u32(self.buckets@[b]@, o_u32)
                            ==> vec_contains_u32(old(self).buckets@[b]@, o_u32))
                    },
                    forall|cx: i32, cy: i32|
                        x0 <= cx && cx <= x1 && y0 <= cy && (cy as int) < (y0 as int) + (dy as int) ==>
                            !vec_contains_u32(
                                self.buckets@[#[trigger] spec_bucket(cx, cy)]@,
                                o_u32,
                            ),
                ]);
                verus_builtin::decreases(ny - dy);
            });
            let cy = (y0 as i64 + dy as i64) as i32;
            let mut dx: usize = 0;
            while dx < nx {
                #[cfg(verus_keep_ghost)]
                verus_builtin_macros::verus_proof_expr!({
                    verus_builtin::invariant([
                        dx <= nx,
                        dy < ny,
                        ny <= MAX_CELLS_PER_OBJECT,
                        nx <= MAX_CELLS_PER_OBJECT,
                        nx == (x1 as int - x0 as int + 1),
                        ny == (y1 as int - y0 as int + 1),
                        cy as int == y0 as int + dy as int,
                        o < self.max_objects,
                        o_u32 as int == o as int,
                        self.max_objects == old(self).max_objects,
                        self.entry_cap == old(self).entry_cap,
                        self.obj_filed@ == old(self).obj_filed@,
                        self.obj_oversize@ == old(self).obj_oversize@,
                        self.obj_x0@ == old(self).obj_x0@,
                        self.obj_y0@ == old(self).obj_y0@,
                        self.obj_x1@ == old(self).obj_x1@,
                        self.obj_y1@ == old(self).obj_y1@,
                        self.oversize@ == old(self).oversize@,
                        self.stamp@ == old(self).stamp@,
                        self.buckets@.len() == BUCKETS,
                        self.entries_live <= self.entry_cap,
                        self.entries_live as int == sum_bucket_lens(self.buckets@, BUCKETS as int),
                        forall|b: int| 0 <= b < BUCKETS as int ==> {
                            vec_distinct(self.buckets@[b]@)
                            && (forall|x: u32| x != o_u32 ==>
                                (vec_contains_u32(self.buckets@[b]@, x)
                                    <==> vec_contains_u32(old(self).buckets@[b]@, x)))
                            && (vec_contains_u32(self.buckets@[b]@, o_u32)
                                ==> vec_contains_u32(old(self).buckets@[b]@, o_u32))
                        },
                        forall|cx2: i32, cy2: i32|
                            x0 <= cx2 && cx2 <= x1 && y0 <= cy2 && (cy2 as int) < (y0 as int) + (dy as int) ==>
                                !vec_contains_u32(
                                    self.buckets@[#[trigger] spec_bucket(cx2, cy2)]@,
                                    o_u32,
                                ),
                        forall|cx2: i32|
                            x0 <= cx2 && (cx2 as int) < (x0 as int) + (dx as int) ==>
                                !vec_contains_u32(
                                    self.buckets@[#[trigger] spec_bucket(cx2, cy)]@,
                                    o_u32,
                                ),
                    ]);
                    verus_builtin::decreases(nx - dx);
                });
                let cx = (x0 as i64 + dx as i64) as i32;
                let b = bucket_index(cx, cy);
                buckets_remove_cell(&mut self.buckets, &mut self.entries_live, b, o_u32);
                #[cfg(verus_keep_ghost)]
                proof! {
                    assert forall|cx2: i32, cy2: i32|
                        x0 <= cx2 && cx2 <= x1 && y0 <= cy2 && (cy2 as int) < (y0 as int) + (dy as int)
                        implies !vec_contains_u32(self.buckets@[#[trigger] spec_bucket(cx2, cy2)]@, o_u32) by {
                        lemma_spec_bucket_range(cx2, cy2);
                    };
                    assert forall|cx2: i32|
                        x0 <= cx2 && (cx2 as int) < (x0 as int) + (dx as int) + 1
                        implies !vec_contains_u32(self.buckets@[#[trigger] spec_bucket(cx2, cy)]@, o_u32) by {
                        lemma_spec_bucket_range(cx2, cy);
                    };
                }
                dx += 1;
            }
            dy += 1;
        }
        self.obj_filed[o] = false;
        #[cfg(verus_keep_ghost)]
        proof! {
            reveal(lengths_ok);
            reveal(objects_ok);
            reveal(oversize_ok);
            reveal(buckets_ok);
            assert forall|b: int, i: int|
                0 <= b < BUCKETS as int && 0 <= i < self.buckets@[b]@.len() implies {
                let s = (#[trigger] self.buckets@[b]@[i]) as int;
                0 <= s < self.max_objects as int
                    && self.obj_filed@[s]
                    && rect_hits_bucket(self.obj_x0@[s], self.obj_y0@[s], self.obj_x1@[s], self.obj_y1@[s], b)
            } by {
                let x = self.buckets@[b]@[i];
                assert(vec_contains_u32(self.buckets@[b]@, x));
                if x == o_u32 {
                    assert(vec_contains_u32(old(self).buckets@[b]@, o_u32));
                    let k = choose|k: int| 0 <= k < old(self).buckets@[b]@.len() && old(self).buckets@[b]@[k] == o_u32;
                    assert(rect_hits_bucket(x0, y0, x1, y1, b));
                    let (cx, cy) = choose|cx: i32, cy: i32|
                        x0 <= cx && cx <= x1 && y0 <= cy && cy <= y1 && spec_bucket(cx, cy) == b;
                    let xx = cx as int - x0 as int;
                    let yy = cy as int - y0 as int;
                    assert(0 <= xx < nx as int && 0 <= yy < ny as int);
                    assert((x0 as int + xx) as i32 == cx && (y0 as int + yy) as i32 == cy);
                    assert(!vec_contains_u32(self.buckets@[b]@, o_u32));
                    assert(false);
                } else {
                    assert(vec_contains_u32(old(self).buckets@[b]@, x));
                    let k = choose|k: int| 0 <= k < old(self).buckets@[b]@.len() && old(self).buckets@[b]@[k] == x;
                    assert(old(self).buckets@[b]@[k] == x);
                }
            };
            assert forall|s: int, cx: i32, cy: i32|
                0 <= s < self.max_objects as int
                && self.obj_filed@[s]
                && self.obj_x0@[s] <= cx && cx <= self.obj_x1@[s]
                && self.obj_y0@[s] <= cy && cy <= self.obj_y1@[s]
                implies vec_contains_u32(self.buckets@[spec_bucket(cx, cy)]@, s as u32) by {
                assert(s != o as int);
                lemma_spec_bucket_range(cx, cy);
                assert(vec_contains_u32(old(self).buckets@[spec_bucket(cx, cy)]@, s as u32));
            };
        }
    }

    /// Add `o` (currently unfiled and non-oversize) to `oversize`.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            hit_grid_wf(old(self)),
            o < old(self).max_objects,
            !old(self).obj_filed@[o as int],
            !old(self).obj_oversize@[o as int],
        ensures
            hit_grid_wf(final(self)),
            final(self).max_objects == old(self).max_objects,
            final(self).obj_oversize@[o as int],
            !final(self).obj_filed@[o as int],
    ))]
    fn mark_oversize(&mut self, o: usize) {
        #[cfg(verus_keep_ghost)]
        proof! {
            reveal(lengths_ok);
            reveal(objects_ok);
            reveal(oversize_ok);
            reveal(buckets_ok);
        }
        let o_u32 = o as u32;
        self.obj_oversize[o] = true;
        let _ = vec_insert_unique(&mut self.oversize, o_u32);
        #[cfg(verus_keep_ghost)]
        proof! {
            reveal(lengths_ok);
            reveal(objects_ok);
            reveal(oversize_ok);
            reveal(buckets_ok);
            assert forall|i: int| 0 <= i < self.oversize@.len() implies
                (self.oversize@[i] as int) < self.max_objects as int
                && self.obj_oversize@[self.oversize@[i] as int] by {
                let x = self.oversize@[i];
                assert(vec_contains_u32(self.oversize@, x));
                if x != o_u32 {
                    assert(vec_contains_u32(old(self).oversize@, x));
                    let k = choose|k: int| 0 <= k < old(self).oversize@.len() && old(self).oversize@[k] == x;
                    assert(old(self).oversize@[k] == x);
                }
            };
            assert forall|s: int| 0 <= s < self.max_objects as int && self.obj_oversize@[s] implies
                exists|i: int| 0 <= i < self.oversize@.len() && self.oversize@[i] as int == s by {
                if s == o as int {
                    assert(vec_contains_u32(self.oversize@, o_u32));
                } else {
                    assert(old(self).obj_oversize@[s]);
                    let k = choose|k: int| 0 <= k < old(self).oversize@.len() && old(self).oversize@[k] as int == s;
                    assert(vec_contains_u32(old(self).oversize@, s as u32));
                    assert(vec_contains_u32(self.oversize@, s as u32));
                }
            };
        }
    }

    /// Insert all cells of `[x0..=x1] x [y0..=y1]` for an unfiled, non-oversize object `o`
    /// whose rectangle coordinates are already recorded and whose cell count fits `entry_cap`.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            hit_grid_wf(old(self)),
            o < old(self).max_objects,
            !old(self).obj_filed@[o as int],
            !old(self).obj_oversize@[o as int],
            old(self).obj_x0@[o as int] == x0,
            old(self).obj_y0@[o as int] == y0,
            old(self).obj_x1@[o as int] == x1,
            old(self).obj_y1@[o as int] == y1,
            x0 <= x1 && y0 <= y1,
            nx >= 1 && ny >= 1,
            nx <= MAX_CELLS_PER_OBJECT && ny <= MAX_CELLS_PER_OBJECT,
            nx * ny <= MAX_CELLS_PER_OBJECT,
            nx as int == x1 as int - x0 as int + 1,
            ny as int == y1 as int - y0 as int + 1,
            old(self).entries_live + nx * ny <= old(self).entry_cap,
        ensures
            hit_grid_wf(final(self)),
            final(self).max_objects == old(self).max_objects,
            final(self).obj_filed@[o as int],
            !final(self).obj_oversize@[o as int],
            final(self).obj_x0@[o as int] == x0,
            final(self).obj_y0@[o as int] == y0,
            final(self).obj_x1@[o as int] == x1,
            final(self).obj_y1@[o as int] == y1,
    ))]
    fn file_rect_cells(&mut self, o: usize, x0: i32, y0: i32, x1: i32, y1: i32, nx: usize, ny: usize) {
        let _ = (x1, y1);
        #[cfg(verus_keep_ghost)]
        proof! {
            reveal(lengths_ok);
            reveal(objects_ok);
            reveal(oversize_ok);
            reveal(buckets_ok);
        }
        let o_u32 = o as u32;
        #[cfg(verus_keep_ghost)]
        proof! {
            assert forall|b: int| 0 <= b < BUCKETS as int implies
                !vec_contains_u32(self.buckets@[b]@, o_u32) by {
                if vec_contains_u32(self.buckets@[b]@, o_u32) {
                    let k = choose|k: int| 0 <= k < self.buckets@[b]@.len() && self.buckets@[b]@[k] == o_u32;
                    assert(self.buckets@[b]@[k] as int == o as int);
                    assert(self.obj_filed@[o as int]);
                }
            };
        }
        let mut dy: usize = 0;
        while dy < ny {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    dy <= ny,
                    nx >= 1 && ny >= 1,
                    nx <= MAX_CELLS_PER_OBJECT && ny <= MAX_CELLS_PER_OBJECT,
                    nx * ny <= MAX_CELLS_PER_OBJECT,
                    nx == (x1 as int - x0 as int + 1),
                    ny == (y1 as int - y0 as int + 1),
                    o < self.max_objects,
                    o_u32 as int == o as int,
                    self.max_objects == old(self).max_objects,
                    self.entry_cap == self.max_objects * 2,
                    self.obj_filed@ == old(self).obj_filed@,
                    self.obj_oversize@ == old(self).obj_oversize@,
                    self.obj_x0@ == old(self).obj_x0@,
                    self.obj_y0@ == old(self).obj_y0@,
                    self.obj_x1@ == old(self).obj_x1@,
                    self.obj_y1@ == old(self).obj_y1@,
                    self.oversize@ == old(self).oversize@,
                    self.stamp@ == old(self).stamp@,
                    !self.obj_filed@[o as int] && !self.obj_oversize@[o as int],
                    self.obj_x0@[o as int] == x0 && self.obj_y0@[o as int] == y0,
                    self.obj_x1@[o as int] == x1 && self.obj_y1@[o as int] == y1,
                    self.buckets@.len() == BUCKETS,
                    self.entries_live as int == sum_bucket_lens(self.buckets@, BUCKETS as int),
                    self.entries_live as int <= old(self).entries_live as int + (dy as int) * (nx as int),
                    old(self).entries_live as int + (nx as int) * (ny as int) <= self.entry_cap as int,
                    hit_grid_wf(old(self)),
                    forall|b: int| 0 <= b < BUCKETS as int ==>
                        vec_distinct((#[trigger] self.buckets@[b])@),
                    forall|b: int, x: u32| 0 <= b < BUCKETS as int && x != o_u32 ==>
                        (vec_contains_u32(self.buckets@[b]@, x)
                            <==> vec_contains_u32(old(self).buckets@[b]@, x)),
                    forall|b: int| 0 <= b < BUCKETS as int
                        && vec_contains_u32((#[trigger] self.buckets@[b])@, o_u32) ==>
                        rect_hits_bucket(x0, y0, x1, y1, b),
                    forall|cx: i32, cy: i32|
                        x0 <= cx && cx <= x1 && y0 <= cy && (cy as int) < (y0 as int) + (dy as int) ==>
                            vec_contains_u32(
                                self.buckets@[#[trigger] spec_bucket(cx, cy)]@,
                                o_u32,
                            ),
                ]);
                verus_builtin::decreases(ny - dy);
            });
            let cy = (y0 as i64 + dy as i64) as i32;
            let mut dx: usize = 0;
            while dx < nx {
                #[cfg(verus_keep_ghost)]
                verus_builtin_macros::verus_proof_expr!({
                    verus_builtin::invariant([
                        dx <= nx,
                        dy < ny,
                        nx >= 1 && ny >= 1,
                        nx <= MAX_CELLS_PER_OBJECT && ny <= MAX_CELLS_PER_OBJECT,
                        nx * ny <= MAX_CELLS_PER_OBJECT,
                        nx == (x1 as int - x0 as int + 1),
                        ny == (y1 as int - y0 as int + 1),
                        cy as int == y0 as int + dy as int,
                        o < self.max_objects,
                        o_u32 as int == o as int,
                        self.max_objects == old(self).max_objects,
                        self.entry_cap == self.max_objects * 2,
                        self.obj_filed@ == old(self).obj_filed@,
                        self.obj_oversize@ == old(self).obj_oversize@,
                        self.obj_x0@ == old(self).obj_x0@,
                        self.obj_y0@ == old(self).obj_y0@,
                        self.obj_x1@ == old(self).obj_x1@,
                        self.obj_y1@ == old(self).obj_y1@,
                        self.oversize@ == old(self).oversize@,
                        self.stamp@ == old(self).stamp@,
                        !self.obj_filed@[o as int] && !self.obj_oversize@[o as int],
                        self.obj_x0@[o as int] == x0 && self.obj_y0@[o as int] == y0,
                        self.obj_x1@[o as int] == x1 && self.obj_y1@[o as int] == y1,
                        self.buckets@.len() == BUCKETS,
                        self.entries_live as int == sum_bucket_lens(self.buckets@, BUCKETS as int),
                        self.entries_live as int <= old(self).entries_live as int + (dy as int) * (nx as int) + dx as int,
                        old(self).entries_live as int + (nx as int) * (ny as int) <= self.entry_cap as int,
                        hit_grid_wf(old(self)),
                        forall|b: int| 0 <= b < BUCKETS as int ==>
                            vec_distinct((#[trigger] self.buckets@[b])@),
                        forall|b: int, x: u32| 0 <= b < BUCKETS as int && x != o_u32 ==>
                            (vec_contains_u32(self.buckets@[b]@, x)
                                <==> vec_contains_u32(old(self).buckets@[b]@, x)),
                        forall|b: int| 0 <= b < BUCKETS as int
                            && vec_contains_u32((#[trigger] self.buckets@[b])@, o_u32) ==>
                            rect_hits_bucket(x0, y0, x1, y1, b),
                        forall|cx2: i32, cy2: i32|
                            x0 <= cx2 && cx2 <= x1 && y0 <= cy2 && (cy2 as int) < (y0 as int) + (dy as int) ==>
                                vec_contains_u32(
                                    self.buckets@[#[trigger] spec_bucket(cx2, cy2)]@,
                                    o_u32,
                                ),
                        forall|cx2: i32|
                            x0 <= cx2 && (cx2 as int) < (x0 as int) + (dx as int) ==>
                                vec_contains_u32(
                                    self.buckets@[#[trigger] spec_bucket(cx2, cy)]@,
                                    o_u32,
                                ),
                    ]);
                    verus_builtin::decreases(nx - dx);
                });
                let cx = (x0 as i64 + dx as i64) as i32;
                let b = bucket_index(cx, cy);
                #[cfg(verus_keep_ghost)]
                proof! {
                    assert((dy as int) * (nx as int) + (dx as int) + 1 <= (nx as int) * (ny as int)) by (nonlinear_arith)
                        requires 0 <= dy < ny, 0 <= dx < nx, 1 <= nx, 1 <= ny;
                    reveal(lengths_ok);
                    assert(self.entry_cap <= MAX_OBJECTS_LIMIT * 2);
                    assert(self.entries_live < usize::MAX);
                }
                buckets_insert_cell(&mut self.buckets, &mut self.entries_live, b, o_u32);
                #[cfg(verus_keep_ghost)]
                proof! {
                    assert(x0 <= cx && cx <= x1 && y0 <= cy && cy <= y1);
                    assert(rect_hits_bucket(x0, y0, x1, y1, b as int));
                    assert forall|cx2: i32, cy2: i32|
                        x0 <= cx2 && cx2 <= x1 && y0 <= cy2 && (cy2 as int) < (y0 as int) + (dy as int)
                        implies vec_contains_u32(self.buckets@[#[trigger] spec_bucket(cx2, cy2)]@, o_u32) by {
                        lemma_spec_bucket_range(cx2, cy2);
                    };
                    assert forall|cx2: i32|
                        x0 <= cx2 && (cx2 as int) < (x0 as int) + (dx as int) + 1
                        implies vec_contains_u32(self.buckets@[#[trigger] spec_bucket(cx2, cy)]@, o_u32) by {
                        lemma_spec_bucket_range(cx2, cy);
                    };
                }
                dx += 1;
            }
            #[cfg(verus_keep_ghost)]
            proof! {
                assert((dy as int + 1) * (nx as int) == (dy as int) * (nx as int) + (nx as int)) by (nonlinear_arith);
            }
            dy += 1;
        }
        self.obj_filed[o] = true;
        #[cfg(verus_keep_ghost)]
        proof! {
            assert((ny as int) * (nx as int) == (nx as int) * (ny as int)) by (nonlinear_arith);
            reveal(lengths_ok);
            reveal(objects_ok);
            reveal(oversize_ok);
            reveal(buckets_ok);
            assert forall|b: int, i: int|
                0 <= b < BUCKETS as int && 0 <= i < self.buckets@[b]@.len() implies {
                let s = (#[trigger] self.buckets@[b]@[i]) as int;
                0 <= s < self.max_objects as int
                    && self.obj_filed@[s]
                    && rect_hits_bucket(self.obj_x0@[s], self.obj_y0@[s], self.obj_x1@[s], self.obj_y1@[s], b)
            } by {
                let x = self.buckets@[b]@[i];
                assert(vec_contains_u32(self.buckets@[b]@, x));
                if x != o_u32 {
                    assert(vec_contains_u32(old(self).buckets@[b]@, x));
                    let k = choose|k: int| 0 <= k < old(self).buckets@[b]@.len() && old(self).buckets@[b]@[k] == x;
                    assert(old(self).buckets@[b]@[k] == x);
                }
            };
            assert forall|s: int, cx: i32, cy: i32|
                0 <= s < self.max_objects as int
                && self.obj_filed@[s]
                && self.obj_x0@[s] <= cx && cx <= self.obj_x1@[s]
                && self.obj_y0@[s] <= cy && cy <= self.obj_y1@[s]
                implies vec_contains_u32(self.buckets@[spec_bucket(cx, cy)]@, s as u32) by {
                lemma_spec_bucket_range(cx, cy);
                if s == o as int {
                    let xx = cx as int - x0 as int;
                    let yy = cy as int - y0 as int;
                    assert(0 <= xx < nx as int && 0 <= yy < ny as int);
                    assert((x0 as int + xx) as i32 == cx && (y0 as int + yy) as i32 == cy);
                } else {
                    assert(vec_contains_u32(old(self).buckets@[spec_bucket(cx, cy)]@, s as u32));
                }
            };
        }
    }

    /// File or re-file object `o` over cell rectangle `[x0..=x1] x [y0..=y1]`.
    /// Passing `x0 > x1` or `y0 > y1` removes `o`.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(outcome =>
        requires
            hit_grid_wf(old(self)),
        ensures
            hit_grid_wf(final(self)),
            final(self).max_objects == old(self).max_objects,
            outcome == FILE_REMOVED || outcome == FILE_UNCHANGED || outcome == FILE_CELLS
                || outcome == FILE_OVERSIZE || outcome == FILE_STARVED,
            (o < final(self).max_objects && outcome == FILE_CELLS) ==> (
                final(self).obj_filed@[o as int]
                && !final(self).obj_oversize@[o as int]
                && final(self).obj_x0@[o as int] == x0
                && final(self).obj_y0@[o as int] == y0
                && final(self).obj_x1@[o as int] == x1
                && final(self).obj_y1@[o as int] == y1
            ),
            (o < final(self).max_objects && (outcome == FILE_OVERSIZE || outcome == FILE_STARVED)) ==> (
                final(self).obj_oversize@[o as int]
                && !final(self).obj_filed@[o as int]
            ),
    ))]
    pub fn file_rect(&mut self, o: usize, x0: i32, y0: i32, x1: i32, y1: i32) -> u8 {
        #[cfg(verus_keep_ghost)]
        proof! { reveal(lengths_ok); }
        if o >= self.max_objects {
            return FILE_REMOVED;
        }
        if x0 > x1 || y0 > y1 {
            self.remove(o);
            return FILE_REMOVED;
        }
        let had = self.obj_filed[o] || self.obj_oversize[o];
        if had
            && self.obj_x0[o] == x0
            && self.obj_y0[o] == y0
            && self.obj_x1[o] == x1
            && self.obj_y1[o] == y1
        {
            self.refiles_skipped = self.refiles_skipped.saturating_add(1);
            return FILE_UNCHANGED;
        }
        if had {
            self.refiles = self.refiles.saturating_add(1);
        }
        self.remove(o);
        #[cfg(verus_keep_ghost)]
        proof! {
            reveal(lengths_ok);
            reveal(objects_ok);
            reveal(oversize_ok);
            reveal(buckets_ok);
        }
        self.obj_x0[o] = x0;
        self.obj_y0[o] = y0;
        self.obj_x1[o] = x1;
        self.obj_y1[o] = y1;
        self.filed_total = self.filed_total.saturating_add(1);
        #[cfg(verus_keep_ghost)]
        proof! {
            reveal(lengths_ok);
            reveal(objects_ok);
            reveal(oversize_ok);
            reveal(buckets_ok);
        }

        let dx_i64 = (x1 as i64) - (x0 as i64) + 1;
        let dy_i64 = (y1 as i64) - (y0 as i64) + 1;
        if dx_i64 > MAX_CELLS_PER_OBJECT as i64 || dy_i64 > MAX_CELLS_PER_OBJECT as i64 {
            self.mark_oversize(o);
            return FILE_OVERSIZE;
        }
        let nx = dx_i64 as usize;
        let ny = dy_i64 as usize;
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(nx * ny <= MAX_CELLS_PER_OBJECT * MAX_CELLS_PER_OBJECT) by (nonlinear_arith)
                requires nx <= MAX_CELLS_PER_OBJECT, ny <= MAX_CELLS_PER_OBJECT;
        }
        let cells = nx * ny;
        if cells > MAX_CELLS_PER_OBJECT {
            self.mark_oversize(o);
            return FILE_OVERSIZE;
        }
        if self.entries_live + cells > self.entry_cap {
            self.starved_objects = self.starved_objects.saturating_add(1);
            self.mark_oversize(o);
            return FILE_STARVED;
        }
        self.file_rect_cells(o, x0, y0, x1, y1, nx, ny);
        FILE_CELLS
    }

    /// Start a new query stamp epoch (clearing `stamp` safely on 32-bit wraparound)
    /// and emit deduplicated `oversize` candidates into `out`.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(n =>
        requires
            hit_grid_wf(old(self)),
        ensures
            hit_grid_wf(final(self)),
            n <= old(out)@.len(),
            final(self).stamp_now != 0u32,
            forall|k: int| 0 <= k < n as int ==>
                0 <= (#[trigger] final(out)@[k]) < final(self).max_objects as i32,
            forall|a: int, b: int| 0 <= a < b < n as int ==> final(out)@[a] != final(out)@[b],
            forall|k: int| 0 <= k < n as int ==>
                final(self).stamp@[(#[trigger] final(out)@[k]) as int] == final(self).stamp_now,
    ))]
    pub fn begin_query(&mut self, out: &mut [i32]) -> usize {
        #[cfg(verus_keep_ghost)]
        proof! {
            reveal(lengths_ok);
            reveal(oversize_ok);
        }
        self.stamp_now = self.stamp_now.wrapping_add(1);
        if self.stamp_now == 0 {
            let max_o = self.max_objects;
            let mut k: usize = 0;
            while k < max_o {
                #[cfg(verus_keep_ghost)]
                verus_builtin_macros::verus_proof_expr!({
                    verus_builtin::invariant([
                        k <= max_o,
                        max_o == self.max_objects,
                        self.stamp@.len() == max_o,
                        self.max_objects == old(self).max_objects,
                        self.entry_cap == old(self).entry_cap,
                        self.buckets@ == old(self).buckets@,
                        self.entries_live == old(self).entries_live,
                        self.obj_filed@ == old(self).obj_filed@,
                        self.obj_oversize@ == old(self).obj_oversize@,
                        self.obj_x0@ == old(self).obj_x0@,
                        self.obj_y0@ == old(self).obj_y0@,
                        self.obj_x1@ == old(self).obj_x1@,
                        self.obj_y1@ == old(self).obj_y1@,
                        self.oversize@ == old(self).oversize@,
                        hit_grid_wf(old(self)),
                        forall|j: int| 0 <= j < k as int ==> self.stamp@[j] == 0u32,
                    ]);
                    verus_builtin::decreases(max_o - k);
                });
                self.stamp[k] = 0;
                k += 1;
            }
            self.stamp_now = 1;
        }
        let stamp = self.stamp_now;
        let olen = self.oversize.len();
        let cap = out.len();
        let mut n: usize = 0;
        let mut i: usize = 0;
        while i < olen && n < cap {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    i <= olen,
                    n <= cap,
                    cap == out@.len(),
                    cap == old(out)@.len(),
                    olen == self.oversize@.len(),
                    stamp == self.stamp_now,
                    stamp != 0u32,
                    self.stamp@.len() == self.max_objects,
                    self.max_objects == old(self).max_objects,
                    self.entry_cap == old(self).entry_cap,
                    self.buckets@ == old(self).buckets@,
                    self.entries_live == old(self).entries_live,
                    self.obj_filed@ == old(self).obj_filed@,
                    self.obj_oversize@ == old(self).obj_oversize@,
                    self.obj_x0@ == old(self).obj_x0@,
                    self.obj_y0@ == old(self).obj_y0@,
                    self.obj_x1@ == old(self).obj_x1@,
                    self.obj_y1@ == old(self).obj_y1@,
                    self.oversize@ == old(self).oversize@,
                    hit_grid_wf(old(self)),
                    forall|k: int| 0 <= k < n as int ==>
                        0 <= (#[trigger] out@[k]) < self.max_objects as i32
                        && self.stamp@[out@[k] as int] == stamp,
                    forall|a: int, b: int| 0 <= a < b < n as int ==> out@[a] != out@[b],
                ]);
                verus_builtin::decreases(olen - i);
            });
            let o = self.oversize[i] as usize;
            #[cfg(verus_keep_ghost)]
            proof! {
                reveal(lengths_ok);
                reveal(oversize_ok);
                assert(o < self.max_objects);
            }
            if self.stamp[o] != stamp {
                self.stamp[o] = stamp;
                out[n] = o as i32;
                n += 1;
            }
            i += 1;
        }
        #[cfg(verus_keep_ghost)]
        proof! {
            reveal(lengths_ok);
            reveal(objects_ok);
            reveal(oversize_ok);
            reveal(buckets_ok);
        }
        n
    }

    /// Append deduplicated candidates covering cell `(cx, cy)` into `out[n..]`.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(next_n =>
        requires
            hit_grid_wf(old(self)),
            n <= old(out)@.len(),
            forall|k: int| 0 <= k < n as int ==>
                0 <= (#[trigger] old(out)@[k]) < old(self).max_objects as i32
                && old(self).stamp@[old(out)@[k] as int] == old(self).stamp_now,
            forall|a: int, b: int| 0 <= a < b < n as int ==> old(out)@[a] != old(out)@[b],
        ensures
            hit_grid_wf(final(self)),
            n <= next_n <= old(out)@.len(),
            forall|k: int| 0 <= k < next_n as int ==>
                0 <= (#[trigger] final(out)@[k]) < final(self).max_objects as i32
                && final(self).stamp@[final(out)@[k] as int] == final(self).stamp_now,
            forall|a: int, b: int| 0 <= a < b < next_n as int ==> final(out)@[a] != final(out)@[b],
    ))]
    pub fn gather_cell(&mut self, cx: i32, cy: i32, out: &mut [i32], n: usize) -> usize {
        #[cfg(verus_keep_ghost)]
        proof! {
            reveal(lengths_ok);
            reveal(buckets_ok);
        }
        let b = bucket_index(cx, cy);
        let stamp = self.stamp_now;
        let blen = self.buckets[b].len();
        let cap = out.len();
        let mut cur = n;
        let mut i: usize = 0;
        while i < blen {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    i <= blen,
                    blen == self.buckets@[b as int]@.len(),
                    n <= cur <= cap,
                    cap == out@.len(),
                    cap == old(out)@.len(),
                    b < BUCKETS,
                    self.buckets@.len() == BUCKETS,
                    stamp == self.stamp_now,
                    self.stamp@.len() == self.max_objects,
                    self.max_objects == old(self).max_objects,
                    self.entry_cap == old(self).entry_cap,
                    self.buckets@ == old(self).buckets@,
                    self.entries_live == old(self).entries_live,
                    self.obj_filed@ == old(self).obj_filed@,
                    self.obj_oversize@ == old(self).obj_oversize@,
                    self.obj_x0@ == old(self).obj_x0@,
                    self.obj_y0@ == old(self).obj_y0@,
                    self.obj_x1@ == old(self).obj_x1@,
                    self.obj_y1@ == old(self).obj_y1@,
                    self.oversize@ == old(self).oversize@,
                    hit_grid_wf(old(self)),
                    forall|k: int| 0 <= k < cur as int ==>
                        0 <= (#[trigger] out@[k]) < self.max_objects as i32
                        && self.stamp@[out@[k] as int] == stamp,
                    forall|a: int, b2: int| 0 <= a < b2 < cur as int ==> out@[a] != out@[b2],
                ]);
                verus_builtin::decreases(blen - i);
            });
            let o = self.buckets[b][i] as usize;
            #[cfg(verus_keep_ghost)]
            proof! {
                reveal(lengths_ok);
                reveal(buckets_ok);
                assert(o < self.max_objects);
            }
            if self.stamp[o] != stamp
                && cx >= self.obj_x0[o]
                && cx <= self.obj_x1[o]
                && cy >= self.obj_y0[o]
                && cy <= self.obj_y1[o]
            {
                self.stamp[o] = stamp;
                if cur >= cap {
                    #[cfg(verus_keep_ghost)]
                    proof! {
                        reveal(lengths_ok);
                        reveal(objects_ok);
                        reveal(oversize_ok);
                        reveal(buckets_ok);
                    }
                    return cur;
                }
                out[cur] = o as i32;
                cur += 1;
            }
            i += 1;
        }
        #[cfg(verus_keep_ghost)]
        proof! {
            reveal(lengths_ok);
            reveal(objects_ok);
            reveal(oversize_ok);
            reveal(buckets_ok);
        }
        cur
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_refile_oversize_and_query_dedup() {
        let mut g = HitGrid::new(64);
        assert_eq!(g.file_rect(1, 0, 0, 1, 1), FILE_CELLS);
        assert_eq!(g.entries_live(), 4);
        assert_eq!(g.filed_total(), 1);

        // Same-cell shortcut skips refile.
        assert_eq!(g.file_rect(1, 0, 0, 1, 1), FILE_UNCHANGED);
        assert_eq!(g.refiles_skipped(), 1);
        assert_eq!(g.refiles(), 0);

        // Moving across cells refiles cleanly with no leaked entries.
        assert_eq!(g.file_rect(1, 2, 2, 2, 2), FILE_CELLS);
        assert_eq!(g.refiles(), 1);
        assert_eq!(g.entries_live(), 1);

        // Oversize object (> 32 cells).
        assert_eq!(g.file_rect(2, 0, 0, 10, 10), FILE_OVERSIZE);
        assert_eq!(g.oversize_len(), 1);

        // Query sees both oversize (2) and cell (1), deduplicated.
        let mut out = [0i32; 8];
        let mut n = g.begin_query(&mut out);
        assert_eq!(n, 1);
        assert_eq!(out[0], 2);
        n = g.gather_cell(2, 2, &mut out, n);
        assert_eq!(n, 2);
        assert_eq!(out[1], 1);
        // Repeating the same cell in the same query emits nothing.
        n = g.gather_cell(2, 2, &mut out, n);
        assert_eq!(n, 2);

        g.remove(1);
        g.remove(2);
        assert_eq!(g.entries_live(), 0);
        assert_eq!(g.oversize_len(), 0);
    }

    #[test]
    fn starvation_falls_back_to_oversize_cleanly() {
        // entry_cap = 2 * 4 = 8
        let mut g = HitGrid::new(4);
        assert_eq!(g.file_rect(0, 0, 0, 1, 3), FILE_CELLS); // 8 cells (fills pool)
        assert_eq!(g.entries_live(), 8);
        assert_eq!(g.file_rect(1, 5, 5, 5, 5), FILE_STARVED);
        assert_eq!(g.starved_objects(), 1);
        assert_eq!(g.oversize_len(), 1);
        assert_eq!(g.entries_live(), 8);
    }
}
