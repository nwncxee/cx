extern crate alloc;

use alloc::vec;
use alloc::vec::Vec;

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

use crate::math::{abs_f32, cos_f32, sin_f32, sqrt_f32};

use super::types::*;

// ===========================================================================
// 2. MdlAscii & MdlPost Structural Validators, Graph & Geometry Helpers
// ===========================================================================

/// Cap a declared ASCII array count against remaining bytes (`MdlAscii.Cap`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.count >= 0,
        declared <= 0 ==> (r.count == 0 && r.clamped == 0),
        declared > 0 ==> r.count <= declared,
        r.clamped == 0 || r.clamped == 1,
))]
pub fn mdl_cap_elements(
    declared: i32,
    remaining_bytes: usize,
    stride: i32,
    is_blob: bool,
) -> MdlCapResult {
    if declared <= 0 {
        return MdlCapResult {
            count: 0,
            clamped: 0,
            _pad: [0; 3],
        };
    }
    let room = remaining_bytes as u64;
    let eff_stride: u64 = if stride > 1 { stride as u64 } else { 1 };
    let most: u64 = if is_blob {
        room / eff_stride
    } else if room < u64::MAX {
        (room + 1) / 2
    } else {
        u64::MAX / 2
    };
    let dec_u = declared as u64;
    if dec_u <= most {
        MdlCapResult {
            count: declared,
            clamped: 0,
            _pad: [0; 3],
        }
    } else {
        let capped = if most > i32::MAX as u64 {
            i32::MAX
        } else {
            most as i32
        };
        MdlCapResult {
            count: capped,
            clamped: 1,
            _pad: [0; 3],
        }
    }
}

/// Overflow-free check that a raw blob of `count * stride` bytes fits inside `data_len` starting at `at`.
/// Fixes `MdlAscii.Blob` signed `long` wraparound when `n` is near `i64::MAX`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.is_some() ==> (at <= data_len && r.unwrap() <= data_len - at),
        (count < 0 || stride <= 0 || at > data_len) ==> r.is_none(),
))]
pub fn mdl_blob_slice_fits(at: usize, data_len: usize, count: i32, stride: i32) -> Option<usize> {
    if count < 0 || stride <= 0 || at > data_len {
        return None;
    }
    let c = count as u64;
    let s = stride as u64;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((c as int) * (s as int) <= (u64::MAX as int)) by (nonlinear_arith)
            requires 0 <= c <= (i32::MAX as u64), 1 <= s <= (i32::MAX as u64);
    }
    let need = c * s;
    let room = (data_len - at) as u64;
    if need > room || need > i32::MAX as u64 {
        None
    } else {
        Some(need as usize)
    }
}

/// Verify a parsed controller track's width and value array length (`MdlBinary.TrackFits`), overflow-free.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        key_count == 0 ==> ok,
        (key_count > 0 && columns < 0) ==> !ok,
        (key_count > 0 && ctl_type == MDL_CTL_POSITION && columns < 3) ==> !ok,
        (key_count > 0 && ctl_type == MDL_CTL_ORIENTATION && columns < 4) ==> !ok,
))]
pub fn mdl_track_fits(
    ctl_type: i32,
    columns: i32,
    bezier: bool,
    key_count: usize,
    value_count: usize,
) -> bool {
    if key_count == 0 {
        return true;
    }
    if columns < 0 {
        return false;
    }
    let mult: u64 = if bezier { 3 } else { 1 };
    let cols_u = columns as u64;
    let st = cols_u * mult;
    let keys_u = key_count as u64;
    if st > 0 && keys_u > u64::MAX / st {
        return false;
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(st == 0 || (keys_u as int) * (st as int) <= (u64::MAX as int)) by (nonlinear_arith)
            requires st == 0 || (st >= 1 && keys_u <= u64::MAX / st), 0 <= keys_u <= u64::MAX;
    }
    let needed = keys_u * st;
    if (value_count as u64) < needed {
        return false;
    }
    if ctl_type == MDL_CTL_POSITION && columns < 3 {
        return false;
    }
    if ctl_type == MDL_CTL_ORIENTATION && columns < 4 {
        return false;
    }
    true
}

/// Three-color cycle breaker over `parents[0..n]` (`MdlAscii.BreakParentCycles`).
/// Cuts back-edges (and any self-loop or out-of-range parent) to `-1`.
/// Returns the exact number of cut edges (`<= parents.len()`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(cuts =>
    requires
        parents.len() <= i32::MAX as usize,
    ensures
        final(parents).len() == old(parents).len(),
        cuts <= old(parents).len(),
        (cuts as int) == spec_cut_count(old(parents)@, final(parents)@, old(parents).len() as int),
        forall|k: int| 0 <= k < final(parents).len() as int ==>
            final(parents)@[k] == -1
                || (0 <= final(parents)@[k]
                    && (final(parents)@[k] as int) < final(parents).len() as int
                    && (final(parents)@[k] as int) != k),
))]
pub fn mdl_break_parent_cycles(parents: &mut [i32]) -> usize {
    let n = parents.len();
    if n == 0 {
        return 0;
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        lemma_cut_count_eq_init(old(parents)@, n as int);
    }
    let mut cuts: usize = 0;
    let mut idx: usize = 0;
    while idx < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                idx <= n,
                n == parents.len(),
                n == old(parents).len(),
                n <= i32::MAX as usize,
                cuts <= idx,
                (cuts as int) == spec_cut_count(old(parents)@, parents@, n as int),
                forall|k: int| 0 <= k < n as int ==>
                    (parents@[k] == old(parents)@[k] || parents@[k] == -1),
                forall|k: int| 0 <= k < idx as int ==>
                    parents@[k] == -1
                        || (0 <= parents@[k] && (parents@[k] as int) < n as int && (parents@[k] as int) != k),
            ]);
            verus_builtin::decreases(n - idx);
        });
        let p = parents[idx];
        if p < -1 || (p >= 0 && (p as usize) >= n) || (p >= 0 && (p as usize) == idx) {
            #[cfg(verus_keep_ghost)]
            proof! {
                assert(p != -1);
                assert(old(parents)@[idx as int] != -1);
                lemma_cut_count_update_to_neg1(old(parents)@, parents@, idx as int, n as int);
            }
            parents[idx] = -1;
            cuts += 1;
        }
        idx += 1;
    }

    let mut state: Vec<u8> = vec![0u8; n];
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n == parents.len(),
                n == old(parents).len(),
                n <= i32::MAX as usize,
                state.len() == n,
                cuts <= n,
                (cuts as int) == spec_cut_count(old(parents)@, parents@, n as int),
                forall|k: int| 0 <= k < n as int ==>
                    (parents@[k] == old(parents)@[k] || parents@[k] == -1),
                forall|k: int| 0 <= k < n as int ==>
                    parents@[k] == -1
                        || (0 <= parents@[k] && (parents@[k] as int) < n as int && (parents@[k] as int) != k),
            ]);
            verus_builtin::decreases(n - i);
        });
        let mut at: i32 = i as i32;
        let mut steps: usize = 0;
        while at >= 0 && (at as usize) < n && state[at as usize] == 0 && steps <= n {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    n == parents.len(),
                    n == old(parents).len(),
                    n <= i32::MAX as usize,
                    state.len() == n,
                    steps <= n + 1,
                    cuts <= n,
                    (cuts as int) == spec_cut_count(old(parents)@, parents@, n as int),
                    forall|k: int| 0 <= k < n as int ==>
                        (parents@[k] == old(parents)@[k] || parents@[k] == -1),
                    forall|k: int| 0 <= k < n as int ==>
                        parents@[k] == -1
                            || (0 <= parents@[k] && (parents@[k] as int) < n as int && (parents@[k] as int) != k),
                ]);
                verus_builtin::decreases(n + 1 - steps);
            });
            let u = at as usize;
            state[u] = 1;
            let up = parents[u];
            if up >= 0 && (up as usize) < n && state[up as usize] == 1 {
                #[cfg(verus_keep_ghost)]
                proof! {
                    assert(parents@[u as int] != -1);
                    assert(old(parents)@[u as int] != -1);
                    lemma_cut_count_update_to_neg1(old(parents)@, parents@, u as int, n as int);
                    lemma_cut_count_bounds(old(parents)@, parents@.update(u as int, -1i32), n as int);
                }
                parents[u] = -1;
                cuts += 1;
                break;
            }
            at = up;
            steps += 1;
        }
        let mut cur: i32 = i as i32;
        let mut mark_steps: usize = 0;
        while cur >= 0 && (cur as usize) < n && state[cur as usize] == 1 && mark_steps <= n {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    n == parents.len(),
                    n == old(parents).len(),
                    n <= i32::MAX as usize,
                    state.len() == n,
                    mark_steps <= n + 1,
                    cuts <= n,
                    (cuts as int) == spec_cut_count(old(parents)@, parents@, n as int),
                    forall|k: int| 0 <= k < n as int ==>
                        (parents@[k] == old(parents)@[k] || parents@[k] == -1),
                    forall|k: int| 0 <= k < n as int ==>
                        parents@[k] == -1
                            || (0 <= parents@[k] && (parents@[k] as int) < n as int && (parents@[k] as int) != k),
                ]);
                verus_builtin::decreases(n + 1 - mark_steps);
            });
            let u = cur as usize;
            state[u] = 2;
            cur = parents[u];
            mark_steps += 1;
        }
        i += 1;
    }
    cuts
}

/// Scope an animation tree to `root_idx` (`MdlAscii.PruneToAnimRoot`).
/// Marks descendants of `root_idx` in `out_keep`, marks ancestors of `root_idx` in `out_keep` + `out_clear_ctl`,
/// and populates `out_remap[i]` with `-1` or the compacted index `< kept_count`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(kept =>
    requires
        parents.len() <= i32::MAX as usize,
        out_keep.len() == parents.len(),
        out_clear_ctl.len() == parents.len(),
        out_remap.len() == parents.len(),
    ensures
        kept <= parents.len(),
        final(out_keep).len() == parents.len(),
        final(out_clear_ctl).len() == parents.len(),
        final(out_remap).len() == parents.len(),
        forall|k: int| 0 <= k < parents.len() as int ==>
            final(out_remap)@[k] == -1 || (0 <= final(out_remap)@[k] && (final(out_remap)@[k] as int) < kept as int),
))]
pub fn mdl_prune_to_anim_root(
    parents: &[i32],
    root_idx: i32,
    out_keep: &mut [u8],
    out_clear_ctl: &mut [u8],
    out_remap: &mut [i32],
) -> usize {
    let n = parents.len();
    let mut z: usize = 0;
    while z < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                z <= n,
                n == parents.len(),
                n <= i32::MAX as usize,
                out_keep.len() == n,
                out_clear_ctl.len() == n,
                out_remap.len() == n,
            ]);
            verus_builtin::decreases(n - z);
        });
        out_keep[z] = 0;
        out_clear_ctl[z] = 0;
        out_remap[z] = -1;
        z += 1;
    }
    if root_idx < 0 || (root_idx as usize) >= n {
        let mut i: usize = 0;
        while i < n {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    i <= n,
                    n == parents.len(),
                    n <= i32::MAX as usize,
                    out_keep.len() == n,
                    out_clear_ctl.len() == n,
                    out_remap.len() == n,
                    forall|k: int| 0 <= k < i as int ==>
                        out_remap@[k] == -1 || (0 <= out_remap@[k] && (out_remap@[k] as int) < n as int),
                ]);
                verus_builtin::decreases(n - i);
            });
            out_keep[i] = 1;
            out_remap[i] = i as i32;
            i += 1;
        }
        return n;
    }

    let r = root_idx as usize;
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n == parents.len(),
                n <= i32::MAX as usize,
                out_keep.len() == n,
                out_clear_ctl.len() == n,
                out_remap.len() == n,
            ]);
            verus_builtin::decreases(n - i);
        });
        let mut p: i32 = i as i32;
        let mut hops: usize = 0;
        while p >= 0 && (p as usize) < n && hops <= n {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    i < n,
                    hops <= n + 1,
                    n == parents.len(),
                    n <= i32::MAX as usize,
                    out_keep.len() == n,
                ]);
                verus_builtin::decreases(n + 1 - hops);
            });
            if (p as usize) == r {
                out_keep[i] = 1;
                break;
            }
            p = parents[p as usize];
            hops += 1;
        }
        i += 1;
    }

    let mut anc: i32 = parents[r];
    let mut hops: usize = 0;
    while anc >= 0 && (anc as usize) < n && hops <= n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                hops <= n + 1,
                n == parents.len(),
                n <= i32::MAX as usize,
                out_keep.len() == n,
                out_clear_ctl.len() == n,
            ]);
            verus_builtin::decreases(n + 1 - hops);
        });
        let u = anc as usize;
        out_keep[u] = 1;
        out_clear_ctl[u] = 1;
        anc = parents[u];
        hops += 1;
    }

    let mut kept: usize = 0;
    let mut k: usize = 0;
    while k < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                k <= n,
                kept <= k,
                n == parents.len(),
                n <= i32::MAX as usize,
                out_keep.len() == n,
                out_clear_ctl.len() == n,
                out_remap.len() == n,
                forall|j: int| 0 <= j < k as int ==>
                    out_remap@[j] == -1 || (0 <= out_remap@[j] && (out_remap@[j] as int) < kept as int),
            ]);
            verus_builtin::decreases(n - k);
        });
        if out_keep[k] != 0 {
            out_remap[k] = kept as i32;
            kept += 1;
        } else {
            out_remap[k] = -1;
        }
        k += 1;
    }
    kept
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        is_mesh.len() == trans_hint.len(),
    ensures
        r == spec_child_less(a, b, is_mesh@, trans_hint@),
))]
fn child_less(a: i32, b: i32, is_mesh: &[u8], trans_hint: &[i32]) -> bool {
    let ma = a >= 0 && (a as usize) < is_mesh.len() && is_mesh[a as usize] != 0;
    let mb = b >= 0 && (b as usize) < is_mesh.len() && is_mesh[b as usize] != 0;
    if !ma && !mb {
        return false;
    }
    if ma {
        mb && trans_hint[a as usize] < trans_hint[b as usize]
    } else {
        true
    }
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    requires
        i < a.len(),
        is_mesh.len() == trans_hint.len(),
    ensures
        final(a).len() == old(a).len(),
))]
fn guarded_linear_insert(a: &mut [i32], mut i: usize, is_mesh: &[u8], trans_hint: &[i32]) {
    let v = a[i];
    // Guard `i > 0` fixes the C# `MdlAscii.LinearInsert` out-of-bounds crash when introsort hits depth 0.
    while i > 0 && child_less(v, a[i - 1], is_mesh, trans_hint) {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i < a.len(),
                a.len() == old(a).len(),
                is_mesh.len() == trans_hint.len(),
            ]);
            verus_builtin::decreases(i);
        });
        a[i] = a[i - 1];
        i -= 1;
    }
    a[i] = v;
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    requires
        first <= last && last <= a.len(),
        is_mesh.len() == trans_hint.len(),
    ensures
        final(a).len() == old(a).len(),
))]
fn child_insertion_sort(a: &mut [i32], first: usize, last: usize, is_mesh: &[u8], trans_hint: &[i32]) {
    if first >= last {
        return;
    }
    let mut i = first + 1;
    while i < last {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                first < i && i <= last && last <= a.len(),
                a.len() == old(a).len(),
                is_mesh.len() == trans_hint.len(),
            ]);
            verus_builtin::decreases(last - i);
        });
        if child_less(a[i], a[first], is_mesh, trans_hint) {
            let v = a[i];
            let mut j = i;
            while j > first {
                #[cfg(verus_keep_ghost)]
                verus_builtin_macros::verus_proof_expr!({
                    verus_builtin::invariant([
                        first <= j && j <= i && i < last && last <= a.len(),
                        a.len() == old(a).len(),
                    ]);
                    verus_builtin::decreases(j - first);
                });
                a[j] = a[j - 1];
                j -= 1;
            }
            a[first] = v;
        } else {
            guarded_linear_insert(a, i, is_mesh, trans_hint);
        }
        i += 1;
    }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    requires
        i < a.len(),
        j < a.len(),
    ensures
        final(a).len() == old(a).len(),
))]
fn swap_i32(a: &mut [i32], i: usize, j: usize) {
    let t = a[i];
    a[i] = a[j];
    a[j] = t;
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(cut =>
    requires
        first < last && last - first > 2 && last <= a.len(),
        is_mesh.len() == trans_hint.len(),
    ensures
        final(a).len() == old(a).len(),
        first < cut && cut <= last,
))]
fn child_partition_pivot(
    a: &mut [i32],
    first: usize,
    last: usize,
    is_mesh: &[u8],
    trans_hint: &[i32],
) -> usize {
    let mid = first + (last - first) / 2;
    let ia = first + 1;
    let ib = mid;
    let ic = last - 1;
    if child_less(a[ia], a[ib], is_mesh, trans_hint) {
        if child_less(a[ib], a[ic], is_mesh, trans_hint) {
            swap_i32(a, first, ib);
        } else if child_less(a[ia], a[ic], is_mesh, trans_hint) {
            swap_i32(a, first, ic);
        } else {
            swap_i32(a, first, ia);
        }
    } else if child_less(a[ia], a[ic], is_mesh, trans_hint) {
        swap_i32(a, first, ia);
    } else if child_less(a[ib], a[ic], is_mesh, trans_hint) {
        swap_i32(a, first, ic);
    } else {
        swap_i32(a, first, ib);
    }

    let pivot = first;
    let mut lo = first + 1;
    let mut hi = last;
    while lo < hi {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                pivot == first,
                first < lo && lo <= last,
                first < hi && hi <= last,
                last <= a.len(),
                a.len() == old(a).len(),
                is_mesh.len() == trans_hint.len(),
            ]);
            verus_builtin::decreases(hi - lo);
        });
        #[cfg(verus_keep_ghost)]
        let orig_lo = lo;
        #[cfg(verus_keep_ghost)]
        let orig_hi = hi;
        while lo < hi && child_less(a[lo], a[pivot], is_mesh, trans_hint) {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    pivot == first,
                    orig_lo <= lo && hi == orig_hi,
                    first < lo && lo <= hi && hi <= last && last <= a.len(),
                    first + 1 < hi,
                    a.len() == old(a).len(),
                    is_mesh.len() == trans_hint.len(),
                ]);
                verus_builtin::decreases(hi - lo);
            });
            lo += 1;
        }
        hi -= 1;
        while hi > lo && child_less(a[pivot], a[hi], is_mesh, trans_hint) {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    pivot == first,
                    orig_lo <= lo && hi < orig_hi,
                    first < lo && lo <= last,
                    first < hi && hi < last && last <= a.len(),
                    a.len() == old(a).len(),
                    is_mesh.len() == trans_hint.len(),
                ]);
                verus_builtin::decreases(hi);
            });
            hi -= 1;
        }
        if lo >= hi {
            return lo;
        }
        swap_i32(a, lo, hi);
        lo += 1;
    }
    lo
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    requires
        first <= last && last <= a.len(),
        is_mesh.len() == trans_hint.len(),
    ensures
        final(a).len() == old(a).len(),
    decreases depth_in,
))]
fn child_introsort(
    a: &mut [i32],
    first: usize,
    mut last: usize,
    depth_in: usize,
    is_mesh: &[u8],
    trans_hint: &[i32],
) {
    let mut depth = depth_in;
    while last > first && last - first > MDL_INTROSORT_THRESHOLD {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                depth <= depth_in,
                first <= last && last <= a.len(),
                a.len() == old(a).len(),
                is_mesh.len() == trans_hint.len(),
            ]);
            verus_builtin::decreases(depth);
        });
        if depth == 0 {
            return;
        }
        depth -= 1;
        let cut = child_partition_pivot(a, first, last, is_mesh, trans_hint);
        if cut < last {
            child_introsort(a, cut, last, depth, is_mesh, trans_hint);
        }
        last = cut;
    }
}

/// Floor of `log2(n)` for `n >= 1`, verified in Verus.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(lg =>
    requires
        n >= 1,
    ensures
        lg <= 64,
))]
fn floor_log2_usize(mut n: usize) -> usize {
    let mut lg: usize = 0;
    while n > 1 && lg < 64 {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                n >= 1,
                lg <= 64,
            ]);
            verus_builtin::decreases(n);
        });
        n /= 2;
        lg += 1;
    }
    lg
}

/// Reorder a node's child list matching `MdlNode::ReorderChildren` (`MdlAscii.ReorderKids`).
/// Only sorts when at least one mesh child has `transparency_hint >= 1`.
/// Uses guarded linear insertion so hostile inputs hitting `depth == 0` can never index `a[0 - 1]`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(sorted =>
    requires
        is_mesh.len() == trans_hint.len(),
    ensures
        final(children).len() == old(children).len(),
))]
pub fn mdl_reorder_children(
    children: &mut [i32],
    is_mesh: &[u8],
    trans_hint: &[i32],
) -> bool {
    let n = children.len();
    if n < 2 {
        return false;
    }
    let mut need_sort = false;
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n == children.len(),
                is_mesh.len() == trans_hint.len(),
            ]);
            verus_builtin::decreases(n - i);
        });
        let c = children[i];
        if c >= 0 && (c as usize) < is_mesh.len() && is_mesh[c as usize] != 0 && trans_hint[c as usize] >= 1 {
            need_sort = true;
            break;
        }
        i += 1;
    }
    if !need_sort {
        return false;
    }
    let depth = 2 * floor_log2_usize(n);
    child_introsort(children, 0, n, depth, is_mesh, trans_hint);
    if n <= MDL_INTROSORT_THRESHOLD {
        child_insertion_sort(children, 0, n, is_mesh, trans_hint);
    } else {
        child_insertion_sort(children, 0, MDL_INTROSORT_THRESHOLD, is_mesh, trans_hint);
        let mut k = MDL_INTROSORT_THRESHOLD;
        while k < n {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    MDL_INTROSORT_THRESHOLD <= k && k <= n,
                    n == children.len(),
                    n == old(children).len(),
                    is_mesh.len() == trans_hint.len(),
                ]);
                verus_builtin::decreases(n - k);
            });
            guarded_linear_insert(children, k, is_mesh, trans_hint);
            k += 1;
        }
    }
    true
}

/// Pass 1 of `MdlPost.BuildTouch`: count incident faces per vertex and compute prefix sums into `out_at`.
/// Returns `Some(total_entries)` when overflow-free, or `None` if `out_at.len() != verts + 1` or total overflows `i32`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    requires
        v0.len() == v1.len(),
        v1.len() == v2.len(),
    ensures
        final(out_at).len() == old(out_at).len(),
        res.is_some() ==> (
            old(out_at).len() == verts + 1
            && (res.unwrap() as int) == (final(out_at)@[verts as int] as int)
            && res.unwrap() <= i32::MAX as usize
        ),
))]
pub fn mdl_build_touch_counts(
    v0: &[i32],
    v1: &[i32],
    v2: &[i32],
    verts: usize,
    out_at: &mut [i32],
) -> Option<usize> {
    if verts > i32::MAX as usize || out_at.len() != verts + 1 {
        return None;
    }
    let fcount = v0.len();
    if fcount > (i32::MAX as usize) / 3 {
        return None;
    }
    let mut z: usize = 0;
    while z <= verts {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                z <= verts + 1,
                old(out_at).len() == verts + 1,
                out_at.len() == old(out_at).len(),
                forall|k: int| 0 <= k < z as int ==> out_at@[k] == 0,
            ]);
            verus_builtin::decreases(verts + 1 - z);
        });
        out_at[z] = 0;
        z += 1;
    }

    let mut i: usize = 0;
    while i < fcount {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= fcount,
                fcount == v0.len(),
                v0.len() == v1.len(),
                v1.len() == v2.len(),
                fcount <= (i32::MAX as usize) / 3,
                old(out_at).len() == verts + 1,
                out_at.len() == old(out_at).len(),
                out_at@[0] == 0,
                forall|k: int| 0 <= k <= verts as int ==> 0 <= out_at@[k] && (out_at@[k] as int) <= 3 * (i as int),
            ]);
            verus_builtin::decreases(fcount - i);
        });
        let a = v0[i];
        let b = v1[i];
        let c = v2[i];
        if a >= 0 && (a as usize) < verts {
            let ua = a as usize;
            out_at[ua + 1] += 1;
        }
        if b >= 0 && (b as usize) < verts {
            let ub = b as usize;
            out_at[ub + 1] += 1;
        }
        if c >= 0 && (c as usize) < verts {
            let uc = c as usize;
            out_at[uc + 1] += 1;
        }
        i += 1;
    }

    let mut running: usize = 0;
    let mut v: usize = 0;
    while v < verts {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                v <= verts,
                old(out_at).len() == verts + 1,
                out_at.len() == old(out_at).len(),
                running <= i32::MAX as usize,
                out_at@[v as int] >= 0,
                (out_at@[v as int] as int) == (running as int),
                forall|k: int| v as int + 1 <= k <= verts as int ==> out_at@[k] >= 0,
            ]);
            verus_builtin::decreases(verts - v);
        });
        let add = out_at[v + 1] as usize;
        if add > (i32::MAX as usize) - running {
            return None;
        }
        running += add;
        out_at[v + 1] = running as i32;
        v += 1;
    }
    Some(running)
}

/// Pass 2 of `MdlPost.BuildTouch`: fill CSR face-index runs (deduplicating repeated corners per face)
/// and pad unused tails with `-1`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    requires
        v0.len() == v1.len(),
        v1.len() == v2.len(),
    ensures
        final(out_list).len() == old(out_list).len(),
))]
pub fn mdl_build_touch_fill(
    v0: &[i32],
    v1: &[i32],
    v2: &[i32],
    verts: usize,
    at: &[i32],
    out_list: &mut [i32],
) -> bool {
    if verts > i32::MAX as usize || at.len() != verts + 1 {
        return false;
    }
    let fcount = v0.len();
    if fcount > i32::MAX as usize {
        return false;
    }
    let mut chk: usize = 0;
    while chk < verts {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                chk <= verts,
                at.len() == verts + 1,
                forall|k: int| 0 <= k < chk as int ==>
                    0 <= #[trigger] at@[k] && at@[k] <= at@[k + 1] && (at@[k + 1] as usize) <= out_list.len(),
            ]);
            verus_builtin::decreases(verts - chk);
        });
        if at[chk] < 0 || at[chk + 1] < at[chk] || (at[chk + 1] as usize) > out_list.len() {
            return false;
        }
        chk += 1;
    }

    let mut fill: Vec<usize> = vec![0usize; verts];
    let mut i: usize = 0;
    while i < fcount {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= fcount,
                fcount == v0.len(),
                v0.len() == v1.len(),
                v1.len() == v2.len(),
                fcount <= i32::MAX as usize,
                at.len() == verts + 1,
                fill.len() == verts,
                out_list.len() == old(out_list).len(),
                forall|k: int| 0 <= k < verts as int ==>
                    0 <= #[trigger] at@[k] && at@[k] <= at@[k + 1] && (at@[k + 1] as usize) <= out_list.len(),
                forall|k: int| 0 <= k < verts as int ==>
                    #[trigger] fill@[k] <= (at@[k + 1] - at@[k]) as usize,
            ]);
            verus_builtin::decreases(fcount - i);
        });
        let mut c: usize = 0;
        while c < 3 {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    c <= 3,
                    i < fcount && fcount <= i32::MAX as usize,
                    fcount == v0.len(),
                    v0.len() == v1.len(),
                    v1.len() == v2.len(),
                    at.len() == verts + 1,
                    fill.len() == verts,
                    out_list.len() == old(out_list).len(),
                    forall|k: int| 0 <= k < verts as int ==>
                        0 <= #[trigger] at@[k] && at@[k] <= at@[k + 1] && (at@[k + 1] as usize) <= out_list.len(),
                    forall|k: int| 0 <= k < verts as int ==>
                        #[trigger] fill@[k] <= (at@[k + 1] - at@[k]) as usize,
                ]);
                verus_builtin::decreases(3 - c);
            });
            let v = if c == 0 {
                v0[i]
            } else if c == 1 {
                v1[i]
            } else {
                v2[i]
            };
            if v >= 0 && (v as usize) < verts {
                let uv = v as usize;
                let base = at[uv] as usize;
                let end = at[uv + 1] as usize;
                let used = fill[uv];
                if used < end - base {
                    let slot = base + used;
                    if used == 0 || out_list[slot - 1] != (i as i32) {
                        out_list[slot] = i as i32;
                        fill[uv] = used + 1;
                    }
                }
            }
            c += 1;
        }
        i += 1;
    }

    let mut v: usize = 0;
    while v < verts {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                v <= verts,
                at.len() == verts + 1,
                fill.len() == verts,
                out_list.len() == old(out_list).len(),
                forall|k: int| 0 <= k < verts as int ==>
                    0 <= #[trigger] at@[k] && at@[k] <= at@[k + 1] && (at@[k + 1] as usize) <= out_list.len(),
                forall|k: int| 0 <= k < verts as int ==>
                    #[trigger] fill@[k] <= (at@[k + 1] - at@[k]) as usize,
            ]);
            verus_builtin::decreases(verts - v);
        });
        let base = at[v] as usize;
        let end = at[v + 1] as usize;
        let mut k = base + fill[v];
        while k < end {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    k <= end && end <= out_list.len(),
                    out_list.len() == old(out_list).len(),
                ]);
                verus_builtin::decreases(end - k);
            });
            out_list[k] = -1;
            k += 1;
        }
        v += 1;
    }
    true
}

/// O(F) compaction of non-degenerate faces (`v0 != v1 && v1 != v2 && v0 != v2`).
/// Fixes the O(F^2) `List.RemoveAt` DoS in `MdlPost.Mesh`.
/// Writes surviving face indices (in ascending order) into `out_keep_indices` and returns count kept.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(kept =>
    requires
        v0.len() == v1.len(),
        v1.len() == v2.len(),
        out_keep_indices.len() >= v0.len(),
        v0.len() <= i32::MAX as usize,
    ensures
        kept <= v0.len(),
        final(out_keep_indices).len() == old(out_keep_indices).len(),
        forall|k: int| 0 <= k < kept as int ==> {
            let idx = (#[trigger] final(out_keep_indices)@[k]) as int;
            0 <= idx && idx < v0.len() as int
                && v0@[idx] != v1@[idx] && v1@[idx] != v2@[idx] && v0@[idx] != v2@[idx]
        },
        forall|a: int, b: int| 0 <= a < b < kept as int ==>
            final(out_keep_indices)@[a] < final(out_keep_indices)@[b],
))]
pub fn mdl_purge_degenerate_faces(
    v0: &[i32],
    v1: &[i32],
    v2: &[i32],
    out_keep_indices: &mut [i32],
) -> usize {
    let n = v0.len();
    let mut kept: usize = 0;
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                kept <= i,
                n == v0.len(),
                v0.len() == v1.len(),
                v1.len() == v2.len(),
                out_keep_indices.len() >= n,
                out_keep_indices.len() == old(out_keep_indices).len(),
                n <= i32::MAX as usize,
                forall|k: int| 0 <= k < kept as int ==> {
                    let idx = (#[trigger] out_keep_indices@[k]) as int;
                    0 <= idx && idx < i as int
                        && v0@[idx] != v1@[idx] && v1@[idx] != v2@[idx] && v0@[idx] != v2@[idx]
                },
                forall|a: int, b: int| 0 <= a < b < kept as int ==>
                    out_keep_indices@[a] < out_keep_indices@[b],
            ]);
            verus_builtin::decreases(n - i);
        });
        let a = v0[i];
        let b = v1[i];
        let c = v2[i];
        if a != b && b != c && a != c {
            out_keep_indices[kept] = i as i32;
            kept += 1;
        }
        i += 1;
    }
    kept
}

/// Overflow-free `v * 4 + slot` index into `SkinDef.BoneIndices` (`MdlPost.Bone` / `CompactSkin`).
/// Fixes C# signed 32-bit `v * 4 + k` wraparound OOB read on hostile vertex indices.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.is_some() ==> (
            vert_idx >= 0 && slot >= 0 && slot < 4
            && (r.unwrap() as int) == (vert_idx as int) * 4 + (slot as int)
            && r.unwrap() < bone_indices_len
        ),
        (vert_idx < 0 || slot < 0 || slot >= 4) ==> r.is_none(),
))]
pub const fn mdl_skin_bone_slot_index(
    vert_idx: i32,
    slot: i32,
    bone_indices_len: usize,
) -> Option<usize> {
    if vert_idx < 0 || slot < 0 || slot >= 4 {
        return None;
    }
    let idx_u64 = (vert_idx as u64) * 4 + (slot as u64);
    if idx_u64 >= bone_indices_len as u64 || idx_u64 > usize::MAX as u64 {
        None
    } else {
        Some(idx_u64 as usize)
    }
}

/// Pure `no_std` engine-exact `Vector::Normalize` (`MdlPost.Normalize`).
/// Leaves length^2 within `[0.99999, 1.00001]` untouched, maps zero (or non-finite) to `(1, 0, 0)`,
/// and scales by `sqrt(1 / len2)` to match engine rounding.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn mdl_normalize_vec3(v: [f32; 3]) -> [f32; 3] {
    let len2 = v[0] * v[0] + v[1] * v[1] + v[2] * v[2];
    if !len2.is_finite() {
        return [1.0, 0.0, 0.0];
    }
    if len2 == 1.0 || (len2 >= 0.99999 && len2 <= 1.00001) {
        return v;
    }
    if len2 == 0.0 {
        return [1.0, 0.0, 0.0];
    }
    let s = sqrt_f32(1.0 / len2);
    if !s.is_finite() {
        return [1.0, 0.0, 0.0];
    }
    [v[0] * s, v[1] * s, v[2] * s]
}

/// Pure `no_std` walkmesh AABB split-plane derivation (`MdlAscii.DerivePlane`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn mdl_derive_aabb_plane(
    c0_min: [f32; 3],
    c0_max: [f32; 3],
    c1_min: [f32; 3],
    c1_max: [f32; 3],
) -> i32 {
    let dx = (c1_min[0] + c1_max[0]) - (c0_min[0] + c0_max[0]);
    let dy = (c1_min[1] + c1_max[1]) - (c0_min[1] + c0_max[1]);
    let dz = (c1_min[2] + c1_max[2]) - (c0_min[2] + c0_max[2]);
    let ax = abs_f32(dx);
    let ay = abs_f32(dy);
    let az = abs_f32(dz);
    if ax > ay && ax > az {
        if dx > 0.0 { 1 } else { 8 }
    } else if ay > az {
        if dy > 0.0 { 2 } else { 0x10 }
    } else if dz > 0.0 {
        4
    } else {
        0x20
    }
}

/// Pure `no_std` axis-angle to quaternion conversion (`MdlAscii.AxisAngle`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn mdl_axis_angle_to_quat(x: f32, y: f32, z: f32, angle: f32) -> [f32; 4] {
    let half = angle * 0.5;
    let s = sin_f32(half);
    let c = cos_f32(half);
    let n = mdl_normalize_vec3([x, y, z]);
    [n[0] * s, n[1] * s, n[2] * s, c]
}

/// Pure `no_std` vertex color packing (`MdlPost.Pack`: `0xff000000 | B<<16 | G<<8 | R`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn mdl_pack_color_rgb(c: [f32; 3]) -> u32 {
    #[inline]
    fn round8(f: f32) -> u32 {
        if !f.is_finite() {
            return 0;
        }
        let scaled = f * 255.0 + 0.5;
        let clamped = if scaled < -2_147_483_648.0 {
            -2_147_483_648.0
        } else if scaled > 2_147_483_520.0 {
            2_147_483_520.0
        } else {
            scaled
        };
        ((clamped as i32) & 0xFF) as u32
    }
    0xFF00_0000u32 | (round8(c[2]) << 16) | (round8(c[1]) << 8) | round8(c[0])
}
