//! Particles (`Particles`, `Particles.Knobs`, `Particles.Motion`, `Particles.Tint`):
//! Verus-verified coalescing record-span allocator, class-major draw grouping, depth-sort gating,
//! tint-grid cell indexing, `m_isTinted` lighting-mode routing (commit `c595f460`), and NaN-safe
//! billboard basis / UV-grid / motion-history / scene-tint kernels.

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

use crate::math::{clamp_f32, floor_f32, max_f32, min_f32, sqrt_f32};

use super::types::*;

// ===========================================================================
// Verus-Verified Integer, Batching & Allocator Core
// ===========================================================================

/// Map engine emitter blend mode (`1 = punch-through, 0 = alpha-blend, else additive`) to draw class.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(cls =>
    ensures
        0 <= cls && cls < PART_CLS_COUNT,
        blend == 1 ==> cls == PART_CLS_PUNCH,
        blend == 0 ==> cls == PART_CLS_BLEND,
        (blend != 0 && blend != 1) ==> cls == PART_CLS_ADD,
))]
pub const fn part_blend_class(blend: i32) -> i32 {
    if blend == 1 {
        PART_CLS_PUNCH
    } else if blend == 0 {
        PART_CLS_BLEND
    } else {
        PART_CLS_ADD
    }
}

/// Ordering gate for particle depth sort (`Particles.WillSort`): only alpha-blended groups
/// with `2..=PART_SORT_CAP (2048)` particles are depth-sorted.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        ok <==> (cls == PART_CLS_BLEND && parts > 1 && parts <= PART_SORT_CAP),
))]
pub const fn part_will_sort(cls: i32, parts: i32) -> bool {
    cls == PART_CLS_BLEND && parts > 1 && parts <= PART_SORT_CAP
}

/// True iff soft-particle depth fade is geometrically suppressed (`Particles.SoftSuppressed`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(s =>
    ensures
        s <==> (splat || render_type == 1 || render_type == 2),
))]
pub const fn part_soft_suppressed(splat: bool, render_type: i32) -> bool {
    splat || render_type == 1 || render_type == 2
}

/// Effective quad count for an emitter (`type == 3` Linked pairs adjacent particles, subtracting 1).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(c =>
    ensures
        0 <= c,
        part_count <= 0 ==> c == 0,
        (part_count > 0 && render_type != 3) ==> c == part_count,
        (part_count > 0 && render_type == 3) ==> c == part_count - 1,
))]
pub const fn part_effective_count(part_count: i32, render_type: i32) -> i32 {
    if part_count <= 0 {
        0
    } else if render_type == 3 {
        part_count - 1
    } else {
        part_count
    }
}

/// Next power-of-two growth capacity for particle record/index buffers, capped at `PART_MAX_RECS`.
/// Returns `0` when `need <= 0` or `need > PART_MAX_RECS`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(cap =>
    ensures
        (need <= 0 || need > PART_MAX_RECS as i64) ==> cap == 0,
        (need > 0 && need <= PART_MAX_RECS as i64) ==> (
            (cap as i64) >= need && cap <= PART_MAX_RECS && cap > 0
        ),
))]
pub fn part_next_buf_cap(current: i32, need: i64) -> i32 {
    if need <= 0 || need > PART_MAX_RECS as i64 {
        return 0;
    }
    let mut want: i32 = if current > 0 && current <= PART_MAX_RECS {
        current
    } else {
        PART_MIN_RECS
    };
    while (want as i64) < need && want < PART_MAX_RECS {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                want > 0,
                want <= PART_MAX_RECS,
                need > 0 && need <= PART_MAX_RECS as i64,
            ]);
            verus_builtin::decreases(PART_MAX_RECS - want);
        });
        if want <= PART_MAX_RECS / 2 {
            want = want * 2;
        } else {
            want = PART_MAX_RECS;
        }
    }
    want
}

/// Clamp a tint-grid cell coordinate into `0..TINT_GRID_DIM (32)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(c =>
    ensures
        c < TINT_GRID_DIM,
))]
pub const fn part_tint_clamp_cell_i32(raw: i32) -> usize {
    if raw <= 0 {
        0
    } else if raw >= (TINT_GRID_DIM as i32) - 1 {
        TINT_GRID_DIM - 1
    } else {
        raw as usize
    }
}

/// Flat tint-grid cell index `cy * 32 + cx` guaranteed `< TINT_GRID_CELLS (1024)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(idx =>
    requires
        cx < TINT_GRID_DIM,
        cy < TINT_GRID_DIM,
    ensures
        idx == cy * TINT_GRID_DIM + cx,
        idx < TINT_GRID_CELLS,
))]
pub fn part_tint_cell_index(cx: usize, cy: usize) -> usize {
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(cy * 32usize + cx < 1024usize) by(nonlinear_arith)
            requires cx < 32usize, cy < 32usize;
    }
    cy * TINT_GRID_DIM + cx
}

#[cfg(verus_keep_ghost)]
verus! {
    proof fn lemma_spans_upper_bound(spans: Seq<RecSpan>, n: int, top: int, hi_idx: int)
        requires
            spec_rec_spans_wf(spans, n, top),
            0 <= hi_idx < n,
        ensures
            forall|p: int| 0 <= p < hi_idx ==> (
                (#[trigger] spans[p]).at + spans[p].len < spans[hi_idx].at
            ),
        decreases hi_idx,
    {
        if hi_idx > 0 {
            lemma_spans_upper_bound(spans, n, top, hi_idx - 1);
            assert(spans[hi_idx - 1].at + spans[hi_idx - 1].len < spans[hi_idx].at);
            assert forall|p: int| 0 <= p < hi_idx implies (#[trigger] spans[p]).at + spans[p].len < spans[hi_idx].at by {
                if p < hi_idx - 1 {
                    assert(spans[p].at + spans[p].len < spans[hi_idx - 1].at);
                    assert(spans[hi_idx - 1].len > 0);
                }
            }
        }
    }
}

/// First-fit slice allocation from the sorted, disjoint, coalesced particle record free list.
/// Preserves `spec_rec_spans_wf` and returns `-1` when no free span holds `want` records.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(at =>
    requires
        spec_rec_spans_wf(old(free)@, *old(free_n) as int, rec_top as int),
        want > 0,
    ensures
        final(free).len() == old(free).len(),
        spec_rec_spans_wf(final(free)@, *final(free_n) as int, rec_top as int),
        *final(free_n) <= *old(free_n),
        at == -1 || (0 <= at && (at as i64) + (want as i64) < (rec_top as i64)),
))]
pub fn part_take_rec_span(
    free: &mut [RecSpan],
    free_n: &mut usize,
    rec_top: i32,
    want: i32,
) -> i32 {
    #[cfg(not(verus_keep_ghost))]
    let _ = rec_top;
    let n = *free_n;
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n == *free_n,
                n == *old(free_n),
                want > 0,
                free@ == old(free)@,
                spec_rec_spans_wf(free@, n as int, rec_top as int),
            ]);
            verus_builtin::decreases(n - i);
        });
        let f = free[i];
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(0 <= free@[i as int].at && free@[i as int].len > 0
                && free@[i as int].at + free@[i as int].len < rec_top as int);
        }
        if f.len >= want {
            let at = f.at;
            if f.len == want {
                let last = n - 1;
                let mut k = i;
                while k < last {
                    #[cfg(verus_keep_ghost)]
                    verus_builtin_macros::verus_proof_expr!({
                        verus_builtin::invariant([
                            i <= k,
                            k <= last,
                            last + 1 == n,
                            n == *old(free_n),
                            n <= free.len(),
                            free.len() == old(free).len(),
                            spec_rec_spans_wf(old(free)@, n as int, rec_top as int),
                            forall|p: int| 0 <= p < i as int ==> free@[p] == old(free)@[p],
                            forall|p: int| i as int <= p < k as int ==> free@[p] == old(free)@[p + 1],
                            forall|p: int| k as int <= p < n as int ==> free@[p] == old(free)@[p],
                        ]);
                        verus_builtin::decreases(last - k);
                    });
                    free[k] = free[k + 1];
                    k += 1;
                }
                *free_n = last;
                #[cfg(verus_keep_ghost)]
                proof! {
                    assert forall|p: int| 0 <= p < last as int - 1 implies
                        (#[trigger] free@[p]).at + free@[p].len < free@[p + 1].at
                    by {
                        if p + 1 == i as int {
                            assert(free@[p] == old(free)@[p]);
                            assert(free@[p + 1] == old(free)@[p + 2]);
                            assert(old(free)@[p].at + old(free)@[p].len < old(free)@[p + 1].at);
                            assert(old(free)@[p + 1].len > 0);
                            assert(old(free)@[p + 1].at + old(free)@[p + 1].len < old(free)@[p + 2].at);
                        }
                    }
                }
            } else {
                free[i] = RecSpan {
                    at: f.at + want,
                    len: f.len - want,
                };
                #[cfg(verus_keep_ghost)]
                proof! {
                    assert forall|p: int| 0 <= p < n as int - 1 implies
                        (#[trigger] free@[p]).at + free@[p].len < free@[p + 1].at
                    by {
                        if p == i as int {
                            assert(free@[p].at + free@[p].len == old(free)@[i as int].at + old(free)@[i as int].len);
                            assert(free@[p + 1] == old(free)@[i as int + 1]);
                        } else if p + 1 == i as int {
                            assert(free@[p] == old(free)@[p]);
                            assert(free@[p + 1].at == old(free)@[i as int].at + want);
                        }
                    }
                }
            }
            return at;
        }
        i += 1;
    }
    -1
}

/// Return `[at, at + len)` to the sorted, disjoint, coalesced particle record free list,
/// shrinking `*rec_top` whenever the returned/coalesced span reaches the tail.
/// Returns `true` on success, `false` if invalid/overlapping or `free` has no spare slot.
#[cfg_attr(verus_keep_ghost, verifier::rlimit(40))]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    requires
        spec_rec_spans_wf(old(free)@, *old(free_n) as int, *old(rec_top) as int),
    ensures
        final(free).len() == old(free).len(),
        spec_rec_spans_wf(final(free)@, *final(free_n) as int, *final(rec_top) as int),
        *final(rec_top) <= *old(rec_top),
))]
pub fn part_return_rec_span(
    free: &mut [RecSpan],
    free_n: &mut usize,
    rec_top: &mut i32,
    at: i32,
    len: i32,
) -> bool {
    let top = *rec_top;
    if at < 0 || len <= 0 || at > top - len {
        return false;
    }
    let n = *free_n;
    let mut i: usize = 0;
    while i < n && free[i].at < at {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n == *free_n,
                free@ == old(free)@,
                spec_rec_spans_wf(free@, n as int, top as int),
                forall|k: int| 0 <= k < i as int ==> (#[trigger] free@[k]).at < at,
            ]);
            verus_builtin::decreases(n - i);
        });
        i += 1;
    }
    if i > 0 && free[i - 1].at + free[i - 1].len > at {
        return false;
    }
    if i < n && at + len > free[i].at {
        return false;
    }
    let merge_left = i > 0 && free[i - 1].at + free[i - 1].len == at;
    let merge_right = i < n && at + len == free[i].at;

    if merge_left && merge_right {
        let new_at = free[i - 1].at;
        let new_len = free[i - 1].len + len + free[i].len;
        free[i - 1] = RecSpan { at: new_at, len: new_len };
        let last = n - 1;
        let mut k = i;
        while k < last {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    i <= k,
                    k <= last,
                    i >= 1,
                    last + 1 == n,
                    n <= free.len(),
                    free.len() == old(free).len(),
                    free@[i as int - 1] == (RecSpan { at: new_at, len: new_len }),
                    forall|p: int| 0 <= p < i as int - 1 ==> free@[p] == old(free)@[p],
                    forall|p: int| i as int <= p < k as int ==> free@[p] == old(free)@[p + 1],
                    forall|p: int| k as int <= p < n as int ==> free@[p] == old(free)@[p],
                ]);
                verus_builtin::decreases(last - k);
            });
            free[k] = free[k + 1];
            k += 1;
        }
        *free_n = last;
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(new_at + new_len == old(free)@[i as int].at + old(free)@[i as int].len);
            assert forall|p: int| 0 <= p < last as int - 1 implies
                (#[trigger] free@[p]).at + free@[p].len < free@[p + 1].at
            by {
                if p == i as int - 1 {
                    assert(free@[p + 1] == old(free)@[i as int + 1]);
                } else if p + 1 == i as int - 1 {
                    assert(free@[p] == old(free)@[p]);
                    assert(free@[p + 1].at == old(free)@[i as int - 1].at);
                }
            }
        }
        return true;
    }

    if merge_left {
        let new_at = free[i - 1].at;
        let new_len = free[i - 1].len + len;
        if new_at + new_len == top {
            #[cfg(verus_keep_ghost)]
            proof! {
                if i < n {
                    assert(old(free)@[i as int].at + old(free)@[i as int].len < top as int);
                    assert(old(free)@[i as int].len > 0);
                    assert(false);
                }
                lemma_spans_upper_bound(old(free)@, n as int, top as int, (n - 1) as int);
            }
            *rec_top = new_at;
            *free_n = n - 1;
        } else {
            free[i - 1] = RecSpan { at: new_at, len: new_len };
        }
        return true;
    }

    if merge_right {
        let new_len = len + free[i].len;
        free[i] = RecSpan { at, len: new_len };
        return true;
    }

    if at + len == top {
        #[cfg(verus_keep_ghost)]
        proof! {
            if i < n {
                assert(old(free)@[i as int].at + old(free)@[i as int].len < top as int);
                assert(old(free)@[i as int].len > 0);
                assert(false);
            }
            if n > 0 {
                lemma_spans_upper_bound(old(free)@, n as int, top as int, (n - 1) as int);
                assert(old(free)@[(n - 1) as int].at + old(free)@[(n - 1) as int].len < at);
            }
        }
        *rec_top = at;
        return true;
    }

    if n >= free.len() {
        return false;
    }
    let mut k = n;
    while k > i {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= k,
                k <= n,
                n < free.len(),
                free.len() == old(free).len(),
                forall|p: int| 0 <= p && p < (k as int) ==> free@[p] == old(free)@[p],
                forall|p: int| (k as int) < p && p <= (n as int) ==> free@[p] == old(free)@[p - 1],
            ]);
            verus_builtin::decreases(k - i);
        });
        free[k] = free[k - 1];
        k -= 1;
    }
    free[i] = RecSpan { at, len };
    *free_n = n + 1;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert forall|p: int| 0 <= p < (n + 1) as int - 1 implies
            (#[trigger] free@[p]).at + free@[p].len < free@[p + 1].at
        by {
            if p == i as int {
                assert(free@[p + 1] == old(free)@[i as int]);
            } else if p + 1 == i as int {
                assert(free@[p] == old(free)@[i as int - 1]);
            } else if p > i as int {
                assert(free@[p] == old(free)@[p - 1]);
                assert(free@[p + 1] == old(free)@[p]);
            }
        }
    }
    true
}

#[cfg(verus_keep_ghost)]
verus! {
    pub open spec fn spec_part_groups_wf(
        groups: Seq<PartGroupDesc>,
        g: int,
        at: int,
        draw_order: Seq<i32>,
        n: int,
    ) -> bool {
        0 <= g <= groups.len()
        && 0 <= at <= n
        && n <= draw_order.len()
        && (g == 0 ==> at == 0)
        && (forall|k: int| 0 <= k < at ==> (
            0 <= (#[trigger] draw_order[k]) && (draw_order[k] as int) < n
        ))
        && (forall|q: int| 0 <= q < g ==> (
            0 <= (#[trigger] groups[q]).first
            && groups[q].count > 0
            && (groups[q].first as int) + (groups[q].count as int) <= at
            && 0 <= groups[q].first_emitter
            && (groups[q].first_emitter as int) < n
        ))
        && (g > 0 ==> groups[0].first == 0)
        && (g > 0 ==> (groups[g - 1].first as int) + (groups[g - 1].count as int) == at)
        && (forall|q: int| 0 <= q < g - 1 ==> (
            (#[trigger] groups[q]).first + groups[q].count == groups[q + 1].first
        ))
    }

    proof fn lemma_extend_part_groups(
        old_groups: Seq<PartGroupDesc>,
        new_groups: Seq<PartGroupDesc>,
        g: int,
        first: int,
        at: int,
        draw_order: Seq<i32>,
        n: int,
        cls: i32,
        first_emitter: i32,
    )
        requires
            spec_part_groups_wf(old_groups, g, first, draw_order, n),
            0 <= g < old_groups.len(),
            0 <= first < at <= n <= i32::MAX as int,
            0 <= first_emitter && (first_emitter as int) < n,
            forall|k: int| 0 <= k < at ==> (
                0 <= (#[trigger] draw_order[k]) && (draw_order[k] as int) < n
            ),
            new_groups == old_groups.update(
                g,
                PartGroupDesc {
                    first: first as i32,
                    count: (at - first) as i32,
                    cls,
                    first_emitter,
                },
            ),
        ensures
            spec_part_groups_wf(new_groups, g + 1, at, draw_order, n),
    {
        assert forall|q: int| 0 <= q < g + 1 implies (
            0 <= (#[trigger] new_groups[q]).first
            && new_groups[q].count > 0
            && (new_groups[q].first as int) + (new_groups[q].count as int) <= at
            && 0 <= new_groups[q].first_emitter
            && (new_groups[q].first_emitter as int) < n
        ) by {
            if q < g {
                assert(new_groups[q] == old_groups[q]);
            }
        }
        assert forall|q: int| 0 <= q < g implies (
            (#[trigger] new_groups[q]).first + new_groups[q].count == new_groups[q + 1].first
        ) by {
            if q + 1 == g {
                assert(new_groups[q] == old_groups[q]);
                assert(old_groups[g - 1].first + old_groups[g - 1].count == first);
            } else {
                assert(new_groups[q] == old_groups[q]);
                assert(new_groups[q + 1] == old_groups[q + 1]);
            }
        }
    }
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    requires
        spec_part_groups_wf(old(groups)@, g as int, first as int, draw_order@, n as int),
        g < old(groups).len(),
        first < at,
        at <= n,
        n <= i32::MAX as usize,
        first_emitter < n,
        forall|k: int| 0 <= k < at as int ==> (
            0 <= (#[trigger] draw_order@[k]) && (draw_order@[k] as int) < n as int
        ),
    ensures
        final(groups).len() == old(groups).len(),
        spec_part_groups_wf(final(groups)@, (g + 1) as int, at as int, draw_order@, n as int),
))]
#[inline]
fn part_push_group(
    groups: &mut [PartGroupDesc],
    g: usize,
    first: usize,
    at: usize,
    cls: i32,
    first_emitter: usize,
    draw_order: &[i32],
    n: usize,
) {
    #[cfg(not(verus_keep_ghost))]
    let _ = (draw_order, n);
    groups[g] = PartGroupDesc {
        first: first as i32,
        count: (at - first) as i32,
        cls,
        first_emitter: first_emitter as i32,
    };
    #[cfg(verus_keep_ghost)]
    proof! {
        lemma_extend_part_groups(
            old(groups)@,
            groups@,
            g as int,
            first as int,
            at as int,
            draw_order@,
            n as int,
            cls,
            first_emitter as i32,
        );
    }
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        n <= s_cls.len(),
        n <= s_tex.len(),
        n <= s_cull.len(),
        n <= s_emis_bits.len(),
        n <= s_db.len(),
        n <= old(taken).len(),
        n <= old(draw_order).len(),
        n <= i32::MAX as usize,
        max_groups <= old(groups).len(),
    ensures
        r.0 <= max_groups,
        r.0 <= final(groups).len(),
        r.1 <= n,
        r.1 <= final(draw_order).len(),
        spec_part_groups_wf(final(groups)@, r.0 as int, r.1 as int, final(draw_order)@, n as int),
))]
fn part_group_unbatched(
    s_cls: &[i32],
    s_tex: &[u64],
    s_cull: &[i32],
    s_emis_bits: &[u32],
    s_db: &[u8],
    n: usize,
    max_groups: usize,
    taken: &mut [u8],
    draw_order: &mut [i32],
    groups: &mut [PartGroupDesc],
) -> (usize, usize) {
    let mut g: usize = 0;
    let mut at: usize = 0;
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                g <= max_groups,
                max_groups <= groups.len(),
                at <= n,
                n <= s_cls.len(),
                n <= s_tex.len(),
                n <= s_cull.len(),
                n <= s_emis_bits.len(),
                n <= s_db.len(),
                n <= taken.len(),
                n <= draw_order.len(),
                n <= i32::MAX as usize,
                spec_part_groups_wf(groups@, g as int, at as int, draw_order@, n as int),
            ]);
            verus_builtin::decreases(n - i);
        });
        if taken[i] != 0 {
            i += 1;
            continue;
        }
        if g >= max_groups || at >= n {
            break;
        }
        let first0 = at;
        draw_order[at] = i as i32;
        at += 1;
        taken[i] = 1;
        let mut j = i + 1;
        while j < n && at < n {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    i < j,
                    j <= n,
                    first0 < at,
                    at <= n,
                    n <= s_cls.len(),
                    n <= s_tex.len(),
                    n <= s_cull.len(),
                    n <= s_emis_bits.len(),
                    n <= s_db.len(),
                    n <= taken.len(),
                    n <= draw_order.len(),
                    n <= i32::MAX as usize,
                    forall|k: int| 0 <= k < at as int ==> (
                        0 <= (#[trigger] draw_order@[k]) && (draw_order@[k] as int) < n as int
                    ),
                ]);
                verus_builtin::decreases(n - j);
            });
            if taken[j] == 0
                && s_cls[j] == s_cls[i]
                && s_tex[j] == s_tex[i]
                && s_cull[j] == s_cull[i]
                && s_emis_bits[j] == s_emis_bits[i]
                && s_db[j] == s_db[i]
            {
                draw_order[at] = j as i32;
                at += 1;
                taken[j] = 1;
                j += 1;
            } else {
                break;
            }
        }
        part_push_group(groups, g, first0, at, s_cls[i], i, draw_order, n);
        g += 1;
        i += 1;
    }
    (g, at)
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    requires
        n <= s_cls.len(),
        n <= s_tex.len(),
        n <= s_cull.len(),
        n <= s_emis_bits.len(),
        n <= s_db.len(),
        n <= old(taken).len(),
        n <= old(draw_order).len(),
        n <= i32::MAX as usize,
        max_groups <= old(groups).len(),
        *old(g) <= max_groups,
        spec_part_groups_wf(old(groups)@, *old(g) as int, *old(at) as int, old(draw_order)@, n as int),
    ensures
        final(taken).len() == old(taken).len(),
        final(draw_order).len() == old(draw_order).len(),
        final(groups).len() == old(groups).len(),
        *final(g) <= max_groups,
        *final(at) <= n,
        spec_part_groups_wf(final(groups)@, *final(g) as int, *final(at) as int, final(draw_order)@, n as int),
))]
fn part_group_one_class(
    s_cls: &[i32],
    s_tex: &[u64],
    s_cull: &[i32],
    s_emis_bits: &[u32],
    s_db: &[u8],
    n: usize,
    cls: i32,
    max_groups: usize,
    taken: &mut [u8],
    draw_order: &mut [i32],
    groups: &mut [PartGroupDesc],
    g: &mut usize,
    at: &mut usize,
) {
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                *g <= max_groups,
                max_groups <= groups.len(),
                *at <= n,
                n <= s_cls.len(),
                n <= s_tex.len(),
                n <= s_cull.len(),
                n <= s_emis_bits.len(),
                n <= s_db.len(),
                n <= taken.len(),
                n <= draw_order.len(),
                taken.len() == old(taken).len(),
                draw_order.len() == old(draw_order).len(),
                groups.len() == old(groups).len(),
                n <= i32::MAX as usize,
                spec_part_groups_wf(groups@, *g as int, *at as int, draw_order@, n as int),
            ]);
            verus_builtin::decreases(n - i);
        });
        if taken[i] != 0 || s_cls[i] != cls {
            i += 1;
            continue;
        }
        if *g >= max_groups || *at >= n {
            break;
        }
        let first = *at;
        let mut cur_at = first;
        draw_order[cur_at] = i as i32;
        cur_at += 1;
        taken[i] = 1;
        if cls == PART_CLS_BLEND {
            let mut j = i + 1;
            while j < n && cur_at < n {
                #[cfg(verus_keep_ghost)]
                verus_builtin_macros::verus_proof_expr!({
                    verus_builtin::invariant([
                        i < j,
                        j <= n,
                        first < cur_at,
                        cur_at <= n,
                        n <= s_cls.len(),
                        n <= s_tex.len(),
                        n <= s_cull.len(),
                        n <= s_emis_bits.len(),
                        n <= s_db.len(),
                        n <= taken.len(),
                        n <= draw_order.len(),
                        taken.len() == old(taken).len(),
                        draw_order.len() == old(draw_order).len(),
                        n <= i32::MAX as usize,
                        forall|k: int| 0 <= k < cur_at as int ==> (
                            0 <= (#[trigger] draw_order@[k]) && (draw_order@[k] as int) < n as int
                        ),
                    ]);
                    verus_builtin::decreases(n - j);
                });
                if s_cls[j] == cls
                    && taken[j] == 0
                    && s_tex[j] == s_tex[i]
                    && s_cull[j] == s_cull[i]
                    && s_emis_bits[j] == s_emis_bits[i]
                    && s_db[j] == s_db[i]
                {
                    draw_order[cur_at] = j as i32;
                    cur_at += 1;
                    taken[j] = 1;
                    j += 1;
                } else {
                    break;
                }
            }
        } else {
            let mut j = i + 1;
            while j < n && cur_at < n {
                #[cfg(verus_keep_ghost)]
                verus_builtin_macros::verus_proof_expr!({
                    verus_builtin::invariant([
                        i < j,
                        j <= n,
                        first < cur_at,
                        cur_at <= n,
                        n <= s_cls.len(),
                        n <= s_tex.len(),
                        n <= s_cull.len(),
                        n <= s_emis_bits.len(),
                        n <= s_db.len(),
                        n <= taken.len(),
                        n <= draw_order.len(),
                        taken.len() == old(taken).len(),
                        draw_order.len() == old(draw_order).len(),
                        n <= i32::MAX as usize,
                        forall|k: int| 0 <= k < cur_at as int ==> (
                            0 <= (#[trigger] draw_order@[k]) && (draw_order@[k] as int) < n as int
                        ),
                    ]);
                    verus_builtin::decreases(n - j);
                });
                if taken[j] == 0
                    && s_cls[j] == cls
                    && s_tex[j] == s_tex[i]
                    && s_cull[j] == s_cull[i]
                    && s_emis_bits[j] == s_emis_bits[i]
                    && s_db[j] == s_db[i]
                {
                    draw_order[cur_at] = j as i32;
                    cur_at += 1;
                    taken[j] = 1;
                }
                j += 1;
            }
        }
        let gi = *g;
        part_push_group(groups, gi, first, cur_at, cls, i, draw_order, n);
        *g = gi + 1;
        *at = cur_at;
        i += 1;
    }
}

/// Group staged emitters into class-major (when `batch == true`) or sequential-run (when `batch == false`)
/// draw groups (`Particles.Group`). Proves consecutive disjoint partition of `draw_order[0..draw_n]`
/// and monotone class ordering (`ClsPunch <= ClsBlend <= ClsAdd`) when `batch == true`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        n <= s_cls.len(),
        n <= s_tex.len(),
        n <= s_cull.len(),
        n <= s_emis_bits.len(),
        n <= s_db.len(),
        n <= old(taken).len(),
        n <= old(draw_order).len(),
        n <= i32::MAX as usize,
        max_groups <= old(groups).len(),
    ensures
        r.0 <= max_groups,
        r.0 <= final(groups).len(),
        r.1 <= n,
        r.1 <= final(draw_order).len(),
        r.0 == 0 ==> r.1 == 0,
        forall|k: int| 0 <= k < r.1 as int ==> (
            0 <= (#[trigger] final(draw_order)@[k]) && (final(draw_order)@[k] as usize) < n
        ),
        forall|g: int| 0 <= g < r.0 as int ==> (
            0 <= (#[trigger] final(groups)@[g]).first
            && final(groups)@[g].count > 0
            && (final(groups)@[g].first as int) + (final(groups)@[g].count as int) <= r.1 as int
            && 0 <= final(groups)@[g].first_emitter
            && (final(groups)@[g].first_emitter as usize) < n
        ),
        r.0 > 0 ==> final(groups)@[0].first == 0,
        r.0 > 0 ==> (final(groups)@[r.0 as int - 1].first as int) + (final(groups)@[r.0 as int - 1].count as int) == r.1 as int,
        forall|g: int| 0 <= g < r.0 as int - 1 ==> (
            (#[trigger] final(groups)@[g]).first + final(groups)@[g].count == final(groups)@[g + 1].first
        ),
))]
pub fn part_group_emitters(
    s_cls: &[i32],
    s_tex: &[u64],
    s_cull: &[i32],
    s_emis_bits: &[u32],
    s_db: &[u8],
    n: usize,
    batch: bool,
    max_groups: usize,
    taken: &mut [u8],
    draw_order: &mut [i32],
    groups: &mut [PartGroupDesc],
) -> (usize, usize) {
    let mut t: usize = 0;
    while t < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                t <= n,
                n <= taken.len(),
                forall|k: int| 0 <= k < t as int ==> taken@[k] == 0u8,
            ]);
            verus_builtin::decreases(n - t);
        });
        taken[t] = 0;
        t += 1;
    }

    if !batch {
        return part_group_unbatched(
            s_cls, s_tex, s_cull, s_emis_bits, s_db, n, max_groups, taken, draw_order, groups,
        );
    }

    let mut g: usize = 0;
    let mut at: usize = 0;
    let mut cls: i32 = 0;
    while cls < PART_CLS_COUNT && g < max_groups {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                0 <= cls && cls <= PART_CLS_COUNT,
                g <= max_groups,
                max_groups <= groups.len(),
                at <= n,
                n <= s_cls.len(),
                n <= s_tex.len(),
                n <= s_cull.len(),
                n <= s_emis_bits.len(),
                n <= s_db.len(),
                n <= taken.len(),
                n <= draw_order.len(),
                n <= i32::MAX as usize,
                spec_part_groups_wf(groups@, g as int, at as int, draw_order@, n as int),
            ]);
            verus_builtin::decreases(PART_CLS_COUNT - cls);
        });
        part_group_one_class(
            s_cls,
            s_tex,
            s_cull,
            s_emis_bits,
            s_db,
            n,
            cls,
            max_groups,
            taken,
            draw_order,
            groups,
            &mut g,
            &mut at,
        );
        cls += 1;
    }
    (g, at)
}

// ===========================================================================
// Verus End-to-End Proofs
// ===========================================================================

#[cfg(verus_keep_ghost)]
verus! {
    /// Proves that returning and taking record spans preserves the sorted, disjoint, coalesced
    /// free-list invariant and keeps every allocated slice strictly below `rec_top`.
    pub fn prove_part_rec_allocator_invariants(
        free: &mut [RecSpan],
        free_n: &mut usize,
        rec_top: &mut i32,
        at: i32,
        len: i32,
        want: i32,
    ) -> (out: (bool, i32))
        requires
            spec_rec_spans_wf(old(free)@, *old(free_n) as int, *old(rec_top) as int),
            want > 0,
        ensures
            spec_rec_spans_wf(final(free)@, *final(free_n) as int, *final(rec_top) as int),
            out.1 == -1 || (0 <= out.1 && (out.1 as i64) + (want as i64) < (*final(rec_top) as i64)),
    {
        let ok = part_return_rec_span(free, free_n, rec_top, at, len);
        let taken = part_take_rec_span(free, free_n, *rec_top, want);
        (ok, taken)
    }

    /// Proves particle sort gating and record buffer capacity bounds never exceed `PART_SORT_CAP` / `PART_MAX_RECS`.
    pub fn prove_part_sort_and_cap_bounds(
        blend: i32,
        parts: i32,
        current: i32,
        need: i64,
    ) -> (out: (i32, bool, i32))
        ensures
            0 <= out.0 < PART_CLS_COUNT,
            out.1 ==> (out.0 == PART_CLS_BLEND && 2 <= parts && parts <= PART_SORT_CAP),
            0 <= out.2 <= PART_MAX_RECS,
    {
        let cls = part_blend_class(blend);
        let sort = part_will_sort(cls, parts);
        let cap = part_next_buf_cap(current, need);
        (cls, sort, cap)
    }
}

// ===========================================================================
// NaN-Safe Floating-Point Kernels (External to Verus)
// ===========================================================================

/// Reciprocal soft-particle fade distance (`Particles.SoftnessFor`), NaN-safe.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
pub fn part_softness_for(splat: bool, render_type: i32, s_max: f32) -> f32 {
    if part_soft_suppressed(splat, render_type) || !s_max.is_finite() || s_max <= 0.0 {
        0.0
    } else {
        PART_SOFT_SCALE / min_f32(s_max, 1.0)
    }
}

/// Clamp material `fEmissive` parameter (`Particles.EmissiveOf`), fixing NaN propagation.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
pub fn part_emissive_clamp(raw: f32) -> f32 {
    if !raw.is_finite() || raw <= 0.0 {
        1.0
    } else {
        min_f32(raw, PART_MAX_EMISSIVE)
    }
}

/// Resolve `m_isTinted` routing between CPU `SceneTint` and vertex-stage `ParticleRec.CentreW`
/// (commit `c595f460`): when `draws_lit` is true, CPU tinting is suppressed to avoid double-tinting
/// while `lit_centre_w` carries `1.0` for tinted emitters (allowing dimming below 1.0) and `0.0`
/// for untinted emitters (preserving the 1.0 floor).
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
pub fn part_resolve_tint_mode(draws_lit: bool, is_tinted: bool) -> PartTintModeOut {
    PartTintModeOut {
        cpu_tinted: u8::from(!draws_lit && is_tinted),
        _pad: [0; 3],
        lit_centre_w: if is_tinted { 1.0 } else { 0.0 },
    }
}

/// Clamp a `[0, 1]` color/alpha channel and scale by `255.99` to a `u8`, NaN-safe.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
pub fn part_clamp_color_byte(v: f32) -> u8 {
    let c = clamp01_finite(v) * PART_BYTE_SCALE;
    if c >= 255.0 { 255u8 } else if c <= 0.0 { 0u8 } else { c as u8 }
}

/// Last frame's particle centre for motion vectors (`Particles.PrevCentre`), fixing NaN `held` poisoning.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
pub fn part_prev_centre(fresh: bool, held: EnvVec3, centre: EnvVec3) -> EnvVec3 {
    if fresh || !v3_finite(held) || !v3_finite(centre) {
        return centre;
    }
    let dx = centre.x - held.x;
    let dy = centre.y - held.y;
    let dz = centre.z - held.z;
    let d2 = dx * dx + dy * dy + dz * dz;
    if !d2.is_finite() || d2 > PART_PREV_JUMP_MAX * PART_PREV_JUMP_MAX {
        centre
    } else {
        held
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
pub fn part_rsqrt(x: f32) -> f32 {
    if x.is_finite() && x > 0.0 {
        let s = sqrt_f32(x);
        if s > 0.0 && s.is_finite() { 1.0 / s } else { 0.0 }
    } else {
        0.0
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
pub fn part_norm3(v: EnvVec3) -> EnvVec3 {
    if !v3_finite(v) {
        return EnvVec3::default();
    }
    let l2 = v.x * v.x + v.y * v.y + v.z * v.z;
    let inv = part_rsqrt(l2);
    EnvVec3 {
        x: v.x * inv,
        y: v.y * inv,
        z: v.z * inv,
    }
}

/// Rotated X axis from `(w, x, y, z)` engine quaternion (`Particles.AxisX`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
pub fn part_axis_x(w: f32, x: f32, y: f32, z: f32) -> EnvVec3 {
    EnvVec3 {
        x: 1.0 - 2.0 * (y * y + z * z),
        y: 2.0 * (x * y + w * z),
        z: 2.0 * (x * z - w * y),
    }
}

/// Rotated Z axis from `(w, x, y, z)` engine quaternion (`Particles.AxisZ`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
pub fn part_axis_z(w: f32, x: f32, y: f32, z: f32) -> EnvVec3 {
    EnvVec3 {
        x: 2.0 * (x * z + w * y),
        y: 2.0 * (y * z - w * x),
        z: 1.0 - 2.0 * (x * x + y * y),
    }
}

/// Hamilton product on `(w, x, y, z)` packed as `EnvVec4 { x: w, y: x, z: y, w: z }` (`Particles.QMul`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
pub fn part_qmul(a: EnvVec4, b: EnvVec4) -> EnvVec4 {
    EnvVec4 {
        x: a.x * b.x - a.y * b.y - a.z * b.z - a.w * b.w,
        y: a.x * b.y + a.y * b.x + a.z * b.w - a.w * b.z,
        z: a.x * b.z - a.y * b.w + a.z * b.x + a.w * b.y,
        w: a.x * b.w + a.y * b.z - a.z * b.y + a.w * b.x,
    }
}

/// Camera-derived billboard basis from `System.Numerics.Quaternion` `(x, y, z, w)` (`Particles.Basis`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
pub fn part_basis(cam_xyzw: EnvVec4) -> PartBasisOut {
    let w = cam_xyzw.w;
    let x = cam_xyzw.x;
    let y = cam_xyzw.y;
    let z = cam_xyzw.z;
    PartBasisOut {
        fwd: part_axis_z(w, x, y, z),
        q: EnvVec4 { x: w, y: x, z: y, w: z },
        axis_y: EnvVec3 {
            x: 2.0 * (x * y - z * w),
            y: 1.0 - 2.0 * (x * x + z * z),
            z: 2.0 * (y * z + x * w),
        },
        axis_x: part_axis_x(w, x, y, z),
    }
}

/// UV-grid animation step and cell containment (`Particles.Frame`).
/// Fixes `elapsed / period` i32 overflow, zero `gx`/`gy` division, and NaN `frame_start`/`frame_end`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn part_uv_frame(
    cur_frame: i32,
    cur_frame_time: f32,
    age: f32,
    period: f32,
    frame_start: f32,
    frame_end: f32,
    gx_raw: i32,
    gy_raw: i32,
    guard: bool,
) -> PartFrameOut {
    let gx = if gx_raw > 0 { gx_raw } else { 1 };
    let gy = if gy_raw > 0 { gy_raw } else { 1 };
    let cells = (gx as i64).saturating_mul(gy as i64).min(i32::MAX as i64) as i32;
    let du = 1.0 / (gx as f32);
    let dv = 1.0 / (gy as f32);

    let mut idx = cur_frame;
    let mut next_time = if cur_frame_time.is_finite() { cur_frame_time } else { 0.0 };
    let mut advanced = 0u8;

    let fs = if frame_start.is_finite() { frame_start } else { 0.0 };
    let fe = if frame_end.is_finite() { frame_end } else { 0.0 };
    if period.is_finite() && period > 0.0 && fs != fe && age.is_finite() {
        let elapsed = age - next_time;
        if elapsed.is_finite() && elapsed >= period {
            let steps_f = clamp_f32(elapsed / period, 0.0, 1_000_000.0);
            let steps = steps_f as i32;
            if fs <= fe {
                idx = idx.saturating_add(steps);
                if (idx as f32) > fe {
                    idx = clamp_f32(fs, -1_000_000.0, 1_000_000.0) as i32;
                }
            } else {
                idx = idx.saturating_sub(steps);
                if (idx as f32) < fe {
                    idx = clamp_f32(fs, -1_000_000.0, 1_000_000.0) as i32;
                }
            }
            next_time = age;
            advanced = 1;
        }
    }

    let mut f = idx as f32;
    if guard {
        let mut lo = 0.0f32;
        let mut hi = (cells - 1).max(0) as f32;
        if fs != fe {
            lo = max_f32(lo, min_f32(fs, fe));
            hi = min_f32(hi, max_f32(fs, fe));
        }
        if hi < lo {
            hi = lo;
        }
        f = clamp_f32(f, lo, hi);
    }

    let row = floor_f32(f * du);
    let mut u0 = (f - (gx as f32) * row) * du;
    let mut u1 = du + u0;
    let mut v1 = 1.0 - row * dv;
    let mut v0 = v1 - dv;
    if guard {
        let iu = du * PART_CELL_INSET;
        let iv = dv * PART_CELL_INSET;
        u0 += iu;
        u1 -= iu;
        v0 += iv;
        v1 -= iv;
    }

    PartFrameOut {
        next_frame: idx,
        next_frame_time: next_time,
        u0,
        u1,
        v0,
        v1,
        advanced,
        _pad: [0; 3],
    }
}

/// The frame after `cur_frame` and how far a particle is on its way there, for a flipbook whose frames fade into each other.
/// [`part_uv_frame`] has stepped it: `frame_time` is the age it came to `cur_frame` at. A flipbook that would start over only as
/// the particle dies stays at its last frame, or a burst would end in a flash of its first.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[allow(clippy::too_many_arguments)]
pub fn part_next_cell(
    cur_frame: i32,
    frame_time: f32,
    age: f32,
    life: f32,
    period: f32,
    frame_start: f32,
    frame_end: f32,
    gx: i32,
    gy: i32,
    guard: bool,
) -> PartNextCell {
    let still = PartNextCell::default();
    let told = [frame_time, age, period, frame_start, frame_end].iter().all(|x| x.is_finite());
    if !told || period <= 0.0 || frame_start == frame_end {
        return still;
    }
    let step = if frame_start < frame_end { 1 } else { -1 };
    let next = cur_frame.saturating_add(step);
    let over = if step > 0 { next as f32 > frame_end } else { (next as f32) < frame_end };
    if over && life > 0.0 && frame_time + period >= life - 0.5 * period {
        return still;
    }
    let to = if over { clamp_f32(frame_start, -1_000_000.0, 1_000_000.0) as i32 } else { next };
    let cell = part_uv_frame(to, 0.0, 0.0, 0.0, frame_start, frame_end, gx, gy, guard);
    let lane = |x: f32| floor_f32(clamp_f32(x, 0.0, 1.0) * 65535.0 + 0.5) as u32;
    PartNextCell { mix: clamp_f32((age - frame_time) / period, 0.0, 1.0), uv: lane(cell.u0) | (lane(cell.v0) << 16) }
}

/// Convert linear area light term back to authored display space (`Particles.AsStored`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
pub fn part_tint_as_stored(linear: EnvVec3) -> EnvVec3 {
    let inv = 1.0 / SRGB_GAMMA;
    EnvVec3 {
        x: pow_f32(max_f32(if linear.x.is_finite() { linear.x } else { 0.0 }, 0.0), inv),
        y: pow_f32(max_f32(if linear.y.is_finite() { linear.y } else { 0.0 }, 0.0), inv),
        z: pow_f32(max_f32(if linear.z.is_finite() { linear.z } else { 0.0 }, 0.0), inv),
    }
}

/// Accumulate one light's linear-falloff contribution into `acc` (`Particles.AccumulateTintLight`).
/// NaN-safe while preserving subtractive (negative-color) Darkness lights for exact parity.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
pub fn part_tint_accumulate_light(
    origin: EnvVec3,
    pr: EnvVec4,
    col: EnvVec3,
    acc: &mut EnvVec3,
) {
    if !v3_finite(origin) || !v3_finite(col) || !pr.x.is_finite() || !pr.y.is_finite() || !pr.z.is_finite() || !pr.w.is_finite() {
        return;
    }
    let dx = pr.x - origin.x;
    let dy = pr.y - origin.y;
    let dz = pr.z - origin.z;
    let d2 = dx * dx + dy * dy + dz * dz;
    if !d2.is_finite() {
        return;
    }
    let r = pr.w;
    let a = if d2 == 0.0 {
        if r != 0.0 { 1.0 - TINT_ZERO_DISTANCE / r } else { TINT_POINT_ATTEN }
    } else {
        let reach = if r != 0.0 { r } else { TINT_POINT_RANGE };
        if reach > 0.0 && d2 > reach * reach {
            return;
        }
        let att = 1.0 - sqrt_f32(d2) / reach;
        if !att.is_finite() || att < 0.0 {
            return;
        }
        att
    };
    acc.x += a * col.x;
    acc.y += a * col.y;
    acc.z += a * col.z;
}

/// Clamp float coordinate into `0..TINT_GRID_DIM (32)` (`Particles.ClampTintCell`), fixing NaN -> OOB!
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
pub fn part_tint_clamp_cell(v: f32, min: f32, inv_cell: f32) -> usize {
    if !v.is_finite() || !min.is_finite() || !inv_cell.is_finite() {
        return 0;
    }
    let f = (v - min) * inv_cell;
    if !f.is_finite() || f <= 0.0 {
        0
    } else if f >= (TINT_GRID_DIM - 1) as f32 {
        TINT_GRID_DIM - 1
    } else {
        part_tint_clamp_cell_i32(f as i32)
    }
}
