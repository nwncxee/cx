//! Verus-verified model-space BVH builder and stack-bounded overlap traversal
//! (`managed/Alloy/Db/MeshBvh.cs`).
//!
//! Uses IEEE-754 sortable `u32` keys (with `-0.0` normalized to `+0.0`) so Quickselect
//! median partitioning operates over a total order even on hostile/NaN mesh coordinates,
//! guaranteeing termination, permutation preservation on `order[0..n)`, acyclicity
//! (`left[u] > u`), and strict node/stack bounds.

extern crate alloc;

use alloc::vec;
use alloc::vec::Vec;

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LEAF_FACES: usize = 4;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_DEPTH: usize = 128;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SPLIT_MAX_DEPTH: u32 = 48;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_FACES: usize = 65536;

/// Ordered-float bit representation (`u32`) of a 3D point or bound.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OrdVec3 {
    pub x: u32,
    pub y: u32,
    pub z: u32,
}

/// Per-face bounds and centroid in total-order `u32` coordinates.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FaceOrdBounds {
    pub bmin: OrdVec3,
    pub bmax: OrdVec3,
    pub centroid: OrdVec3,
}

/// Convert raw IEEE-754 `f32` bits into a total-order `u32` key (with `-0.0` normalized to `+0.0`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        true,
))]
pub fn f32_bits_to_ord(raw_bits: u32) -> u32 {
    let bits = if raw_bits == 0x8000_0000u32 { 0u32 } else { raw_bits };
    if (bits & 0x8000_0000u32) != 0 {
        !bits
    } else {
        bits ^ 0x8000_0000u32
    }
}

/// Invert `f32_bits_to_ord` back into IEEE-754 `f32` bits.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        true,
))]
pub fn ord_to_f32_bits(ord: u32) -> u32 {
    if (ord & 0x8000_0000u32) != 0 {
        ord ^ 0x8000_0000u32
    } else {
        !ord
    }
}

/// Pick the widest axis (`0`, `1`, or `2`) of an AABB given ordered-float bounds.
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r < 3,
))]
pub fn widest_axis(lo: OrdVec3, hi: OrdVec3) -> usize {
    let dx = f32::from_bits(ord_to_f32_bits(hi.x)) - f32::from_bits(ord_to_f32_bits(lo.x));
    let dy = f32::from_bits(ord_to_f32_bits(hi.y)) - f32::from_bits(ord_to_f32_bits(lo.y));
    let dz = f32::from_bits(ord_to_f32_bits(hi.z)) - f32::from_bits(ord_to_f32_bits(lo.z));
    if dx >= dy && dx >= dz {
        0
    } else if dy >= dz {
        1
    } else {
        2
    }
}

#[derive(Debug)]
pub struct BvhTree {
    pub bmin: Vec<OrdVec3>,
    pub bmax: Vec<OrdVec3>,
    pub left: Vec<i32>,
    pub start: Vec<u32>,
    pub count: Vec<u32>,
    pub order: Vec<u32>,
    pub nodes: usize,
    pub degraded: u64,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OverlapResult {
    pub count: usize,
    pub full: u8,
    pub stack_full: u64,
}

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExOrdVec3(OrdVec3);

    #[verifier::external_type_specification]
    pub struct ExFaceOrdBounds(FaceOrdBounds);

    #[verifier::external_type_specification]
    pub struct ExBvhTree(BvhTree);

    #[verifier::external_type_specification]
    pub struct ExOverlapResult(OverlapResult);

    pub open spec fn order_valid(order: Seq<u32>, n: usize) -> bool {
        order.len() == n
            && (forall|i: int| 0 <= i < n as int ==> (order[i] as usize) < n)
            && (forall|a: int, b: int|
                0 <= a < n as int && 0 <= b < n as int && a != b
                    ==> order[a] != order[b])
    }

    pub open spec fn bvh_wf(t: &BvhTree, n: usize) -> bool {
        n <= MAX_FACES
            && order_valid(t.order@, n)
            && t.bmin.len() == t.bmax.len()
            && t.bmin.len() == t.left.len()
            && t.bmin.len() == t.start.len()
            && t.bmin.len() == t.count.len()
            && t.bmin.len() <= 2 * MAX_FACES + 2
            && t.nodes <= t.bmin.len()
            && (forall|u: int| 0 <= u < t.nodes as int ==>
                (t.start[u] as usize) + (t.count[u] as usize) <= n
                    && (t.left[u] < 0 || (
                        u < (t.left[u] as int)
                            && (t.left[u] as usize) + 1 < t.nodes
                    )))
    }
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        axis < 3,
    ensures
        true,
))]
fn axis_key(v: OrdVec3, axis: usize) -> u32 {
    if axis == 0 {
        v.x
    } else if axis == 1 {
        v.y
    } else {
        v.z
    }
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    requires
        order_valid(old(order)@, old(order).len()),
        i < old(order).len(),
        j < old(order).len(),
    ensures
        order_valid(final(order)@, old(order).len()),
        final(order).len() == old(order).len(),
        final(order)[i as int] == old(order)[j as int],
        final(order)[j as int] == old(order)[i as int],
        forall|m: int| 0 <= m < final(order).len() as int && m != i as int && m != j as int
            ==> final(order)[m] == old(order)[m],
))]
fn swap_order(order: &mut Vec<u32>, i: usize, j: usize) {
    if i == j {
        return;
    }
    let a = order[i];
    let b = order[j];
    order[i] = b;
    order[j] = a;
}

/// 3-way Dutch-National-Flag Quickselect over total-order `u32` keys.
/// Guaranteed to terminate in bounded steps even when all keys are equal (or from NaN centroids)
/// and preserves `order` as a valid permutation of `0..faces.len()`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    requires
        order_valid(old(order)@, faces.len()),
        init_lo <= k,
        k <= init_hi,
        init_hi < faces.len(),
        axis < 3,
    ensures
        order_valid(final(order)@, faces.len()),
        final(order).len() == faces.len(),
        forall|m: int| 0 <= m < init_lo as int ==> final(order)[m] == old(order)[m],
        forall|m: int| (init_hi as int) < m < faces.len() as int ==> final(order)[m] == old(order)[m],
))]
fn quickselect_ord(
    order: &mut Vec<u32>,
    faces: &[FaceOrdBounds],
    init_lo: usize,
    init_hi: usize,
    k: usize,
    axis: usize,
) {
    let mut lo = init_lo;
    let mut hi = init_hi;
    while lo < hi {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                order_valid(order@, faces.len()),
                old(order).len() == faces.len(),
                init_lo <= lo,
                lo <= k,
                k <= hi,
                hi <= init_hi,
                init_hi < faces.len(),
                axis < 3,
                forall|m: int| 0 <= m < init_lo as int ==> order[m] == old(order)[m],
                forall|m: int| (init_hi as int) < m < faces.len() as int ==> order[m] == old(order)[m],
            ]);
            verus_builtin::decreases(hi - lo);
        });
        let mid = lo + (hi - lo) / 2;
        let pivot = axis_key(faces[order[mid] as usize].centroid, axis);
        let mut lt = lo;
        let mut i = lo;
        let mut gt = hi;

        while i <= gt {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    order_valid(order@, faces.len()),
                    old(order).len() == faces.len(),
                    init_lo <= lo,
                    lo <= lt,
                    lt <= i,
                    i <= gt + 1,
                    gt <= hi,
                    hi <= init_hi,
                    init_hi < faces.len(),
                    axis < 3,
                    forall|m: int| 0 <= m < init_lo as int ==> order[m] == old(order)[m],
                    forall|m: int| (init_hi as int) < m < faces.len() as int ==> order[m] == old(order)[m],
                ]);
                verus_builtin::decreases((gt as int) + 1 - (i as int));
            });
            let v = axis_key(faces[order[i] as usize].centroid, axis);
            if v < pivot {
                swap_order(order, lt, i);
                lt += 1;
                i += 1;
            } else if v > pivot {
                swap_order(order, i, gt);
                if gt == 0 {
                    break;
                }
                gt -= 1;
            } else {
                i += 1;
            }
        }

        if k < lt {
            if lt == 0 || lt - 1 >= hi {
                return;
            }
            hi = lt - 1;
        } else if k > gt {
            if gt + 1 <= lo {
                return;
            }
            lo = gt + 1;
        } else {
            return;
        }
    }
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    requires
        bvh_wf(old(tree), faces.len()),
        node < old(tree).nodes,
        start + count <= faces.len(),
        count > 0,
        depth <= SPLIT_MAX_DEPTH + 1,
        old(tree).left[node as int] < 0,
    ensures
        bvh_wf(final(tree), faces.len()),
        final(tree).nodes >= old(tree).nodes,
        final(tree).bmin.len() == old(tree).bmin.len(),
        forall|u: int| 0 <= u < old(tree).nodes as int && u != node as int ==> (
            final(tree).left[u] == old(tree).left[u]
                && final(tree).start[u] == old(tree).start[u]
                && final(tree).count[u] == old(tree).count[u]
                && final(tree).bmin[u] == old(tree).bmin[u]
                && final(tree).bmax[u] == old(tree).bmax[u]
        ),
    decreases (SPLIT_MAX_DEPTH + 2) - depth,
))]
fn split_node(
    tree: &mut BvhTree,
    faces: &[FaceOrdBounds],
    node: usize,
    start: usize,
    count: usize,
    depth: u32,
) {
    let first_face = tree.order[start] as usize;
    let mut lo = faces[first_face].bmin;
    let mut hi = faces[first_face].bmax;

    let mut idx = start + 1;
    let end = start + count;
    while idx < end {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                bvh_wf(tree, faces.len()),
                start < idx,
                idx <= end,
                end == start + count,
                end <= faces.len(),
            ]);
            verus_builtin::decreases(end - idx);
        });
        let f = &faces[tree.order[idx] as usize];
        if f.bmin.x < lo.x { lo.x = f.bmin.x; }
        if f.bmin.y < lo.y { lo.y = f.bmin.y; }
        if f.bmin.z < lo.z { lo.z = f.bmin.z; }
        if f.bmax.x > hi.x { hi.x = f.bmax.x; }
        if f.bmax.y > hi.y { hi.y = f.bmax.y; }
        if f.bmax.z > hi.z { hi.z = f.bmax.z; }
        idx += 1;
    }

    tree.bmin[node] = lo;
    tree.bmax[node] = hi;
    tree.start[node] = start as u32;
    tree.count[node] = count as u32;

    if count <= LEAF_FACES || depth > SPLIT_MAX_DEPTH {
        tree.left[node] = -1;
        return;
    }
    if tree.bmin.len() < 2 || tree.nodes > tree.bmin.len() - 2 {
        tree.left[node] = -1;
        tree.degraded = tree.degraded.saturating_add(1);
        return;
    }

    let axis = widest_axis(lo, hi);
    let mid = start + count / 2;
    quickselect_ord(&mut tree.order, faces, start, start + count - 1, mid, axis);

    let child_left = tree.nodes;
    let child_right = child_left + 1;
    tree.nodes = child_left + 2;
    tree.left[child_left] = -1;
    tree.start[child_left] = 0;
    tree.count[child_left] = 0;
    tree.left[child_right] = -1;
    tree.start[child_right] = 0;
    tree.count[child_right] = 0;
    tree.left[node] = child_left as i32;

    #[cfg(verus_keep_ghost)]
    proof! {
        assert(bvh_wf(tree, faces.len()));
    }

    split_node(tree, faces, child_left, start, mid - start, depth + 1);
    split_node(tree, faces, child_right, mid, start + count - mid, depth + 1);
}

/// Build a median-split BVH over `faces` (refused with `nodes == 0` when empty or `> MAX_FACES`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        faces.len() == 0 || faces.len() > MAX_FACES ==> r.nodes == 0,
        faces.len() > 0 && faces.len() <= MAX_FACES ==> (
            bvh_wf(&r, faces.len())
                && r.nodes >= 1
                && r.nodes <= 2 * faces.len() + 2
        ),
))]
pub fn build_bvh(faces: &[FaceOrdBounds]) -> BvhTree {
    let n = faces.len();
    if n == 0 || n > MAX_FACES {
        return BvhTree {
            bmin: Vec::new(),
            bmax: Vec::new(),
            left: Vec::new(),
            start: Vec::new(),
            count: Vec::new(),
            order: Vec::new(),
            nodes: 0,
            degraded: 0,
        };
    }

    let mut order = Vec::with_capacity(n);
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                order.len() == i,
                forall|k: int| 0 <= k < i as int ==> order[k] == k as u32,
            ]);
            verus_builtin::decreases(n - i);
        });
        order.push(i as u32);
        i += 1;
    }

    let cap = 2 * n + 2;
    let zero = OrdVec3 { x: 0, y: 0, z: 0 };
    let mut tree = BvhTree {
        bmin: vec![zero; cap],
        bmax: vec![zero; cap],
        left: vec![-1i32; cap],
        start: vec![0u32; cap],
        count: vec![0u32; cap],
        order,
        nodes: 1,
        degraded: 0,
    };
    split_node(&mut tree, faces, 0, 0, n, 0);
    tree
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (alo.x <= bhi.x && ahi.x >= blo.x
            && alo.y <= bhi.y && ahi.y >= blo.y
            && alo.z <= bhi.z && ahi.z >= blo.z),
))]
pub fn boxes_touch(alo: OrdVec3, ahi: OrdVec3, blo: OrdVec3, bhi: OrdVec3) -> bool {
    alo.x <= bhi.x
        && ahi.x >= blo.x
        && alo.y <= bhi.y
        && ahi.y >= blo.y
        && alo.z <= bhi.z
        && ahi.z >= blo.z
}

/// Stack-bounded AABB overlap query over flat BVH arrays, guaranteed never to overflow the stack
/// or read/write out of bounds.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        nodes <= bmin.len(),
        nodes <= bmax.len(),
        nodes <= left.len(),
        nodes <= start.len(),
        nodes <= count.len(),
    ensures
        r.count <= old(out_faces).len(),
        r.full == 0 || r.full == 1,
        forall|k: int| 0 <= k < r.count as int ==>
            0 <= final(out_faces)[k] && (final(out_faces)[k] as usize) < order.len(),
))]
pub fn overlap_flat(
    bmin: &[OrdVec3],
    bmax: &[OrdVec3],
    left: &[i32],
    start: &[u32],
    count: &[u32],
    order: &[u32],
    nodes: usize,
    qlo: OrdVec3,
    qhi: OrdVec3,
    out_faces: &mut [i32],
) -> OverlapResult {
    if nodes == 0 || order.len() == 0 {
        return OverlapResult { count: 0, full: 0, stack_full: 0 };
    }
    let max_visits: usize = if nodes <= (usize::MAX / 2) { nodes * 2 } else { usize::MAX };
    let mut stack = [0usize; MAX_DEPTH];
    let mut sp: usize = 1;
    let mut n: usize = 0;
    let mut full: u8 = 0;
    let mut stack_full: u64 = 0;
    let mut visits: usize = 0;

    while sp > 0 && visits < max_visits {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                nodes <= bmin.len(),
                nodes <= bmax.len(),
                nodes <= left.len(),
                nodes <= start.len(),
                nodes <= count.len(),
                out_faces.len() == old(out_faces).len(),
                sp <= MAX_DEPTH,
                n <= out_faces.len(),
                full == 0 || full == 1,
                visits <= max_visits,
                forall|s: int| 0 <= s < sp as int ==> stack[s] < nodes,
                forall|k: int| 0 <= k < n as int ==>
                    0 <= out_faces[k] && (out_faces[k] as usize) < order.len(),
            ]);
            verus_builtin::decreases(max_visits - visits);
        });
        visits += 1;
        sp -= 1;
        let node = stack[sp];
        if !boxes_touch(bmin[node], bmax[node], qlo, qhi) {
            continue;
        }
        let l = left[node];
        if l >= 0 {
            let li = l as usize;
            if li + 1 < nodes {
                if sp + 2 <= MAX_DEPTH {
                    stack[sp] = li;
                    stack[sp + 1] = li + 1;
                    sp += 2;
                } else {
                    stack_full = stack_full.saturating_add(1);
                    full = 1;
                }
            }
            continue;
        }
        let st = start[node] as usize;
        let cnt = count[node] as usize;
        if cnt > out_faces.len() - n {
            full = 1;
            break;
        }
        if st > order.len() || cnt > order.len() - st {
            continue;
        }
        let mut k: usize = 0;
        while k < cnt {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    k <= cnt,
                    st + cnt <= order.len(),
                    out_faces.len() == old(out_faces).len(),
                    n + (cnt - k) <= out_faces.len(),
                    forall|j: int| 0 <= j < n as int ==>
                        0 <= out_faces[j] && (out_faces[j] as usize) < order.len(),
                ]);
                verus_builtin::decreases(cnt - k);
            });
            let f = order[st + k] as usize;
            if f < order.len() && f <= (i32::MAX as usize) {
                out_faces[n] = f as i32;
                n += 1;
            }
            k += 1;
        }
    }

    OverlapResult { count: n, full, stack_full }
}

/// Zero-allocation stack-bounded AABB overlap over raw IEEE-754 `u32` coordinate triplets
/// (`bmin_raw[3*node..3*node+3]`, `bmax_raw[3*node..3*node+3]`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        nodes <= left.len(),
        nodes <= start.len(),
        nodes <= count.len(),
        nodes <= usize::MAX / 3,
        nodes * 3 <= bmin_raw.len(),
        nodes * 3 <= bmax_raw.len(),
    ensures
        r.count <= old(out_faces).len(),
        r.full == 0 || r.full == 1,
        forall|k: int| 0 <= k < r.count as int ==>
            0 <= final(out_faces)[k] && (final(out_faces)[k] as usize) < order.len(),
))]
pub fn overlap_raw_bits(
    bmin_raw: &[u32],
    bmax_raw: &[u32],
    left: &[i32],
    start: &[i32],
    count: &[i32],
    order: &[i32],
    nodes: usize,
    qlo: OrdVec3,
    qhi: OrdVec3,
    out_faces: &mut [i32],
) -> OverlapResult {
    if nodes == 0 || order.len() == 0 {
        return OverlapResult { count: 0, full: 0, stack_full: 0 };
    }
    let max_visits: usize = if nodes <= (usize::MAX / 2) { nodes * 2 } else { usize::MAX };
    let mut stack = [0usize; MAX_DEPTH];
    let mut sp: usize = 1;
    let mut n: usize = 0;
    let mut full: u8 = 0;
    let mut stack_full: u64 = 0;
    let mut visits: usize = 0;

    while sp > 0 && visits < max_visits {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                nodes <= left.len(),
                nodes <= start.len(),
                nodes <= count.len(),
                nodes <= usize::MAX / 3,
                nodes * 3 <= bmin_raw.len(),
                nodes * 3 <= bmax_raw.len(),
                out_faces.len() == old(out_faces).len(),
                sp <= MAX_DEPTH,
                n <= out_faces.len(),
                full == 0 || full == 1,
                visits <= max_visits,
                forall|s: int| 0 <= s < sp as int ==> stack[s] < nodes,
                forall|k: int| 0 <= k < n as int ==>
                    0 <= out_faces[k] && (out_faces[k] as usize) < order.len(),
            ]);
            verus_builtin::decreases(max_visits - visits);
        });
        visits += 1;
        sp -= 1;
        let node = stack[sp];
        let base = node * 3;
        let alo = OrdVec3 {
            x: f32_bits_to_ord(bmin_raw[base]),
            y: f32_bits_to_ord(bmin_raw[base + 1]),
            z: f32_bits_to_ord(bmin_raw[base + 2]),
        };
        let ahi = OrdVec3 {
            x: f32_bits_to_ord(bmax_raw[base]),
            y: f32_bits_to_ord(bmax_raw[base + 1]),
            z: f32_bits_to_ord(bmax_raw[base + 2]),
        };
        if !boxes_touch(alo, ahi, qlo, qhi) {
            continue;
        }
        let l = left[node];
        if l >= 0 {
            let li = l as usize;
            if li + 1 < nodes {
                if sp + 2 <= MAX_DEPTH {
                    stack[sp] = li;
                    stack[sp + 1] = li + 1;
                    sp += 2;
                } else {
                    stack_full = stack_full.saturating_add(1);
                    full = 1;
                }
            }
            continue;
        }
        let st_i = start[node];
        let cnt_i = count[node];
        if st_i < 0 || cnt_i < 0 {
            continue;
        }
        let st = st_i as usize;
        let cnt = cnt_i as usize;
        if cnt > out_faces.len() - n {
            full = 1;
            break;
        }
        if st > order.len() || cnt > order.len() - st {
            continue;
        }
        let mut k: usize = 0;
        while k < cnt {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    k <= cnt,
                    st + cnt <= order.len(),
                    out_faces.len() == old(out_faces).len(),
                    n + (cnt - k) <= out_faces.len(),
                    forall|j: int| 0 <= j < n as int ==>
                        0 <= out_faces[j] && (out_faces[j] as usize) < order.len(),
                ]);
                verus_builtin::decreases(cnt - k);
            });
            let f = order[st + k];
            if f >= 0 && (f as usize) < order.len() {
                out_faces[n] = f;
                n += 1;
            }
            k += 1;
        }
    }

    OverlapResult { count: n, full, stack_full }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_ord(x: f32, y: f32, z: f32) -> OrdVec3 {
        OrdVec3 {
            x: f32_bits_to_ord(x.to_bits()),
            y: f32_bits_to_ord(y.to_bits()),
            z: f32_bits_to_ord(z.to_bits()),
        }
    }

    #[test]
    fn ord_roundtrip_and_order() {
        let vals = [-1e9f32, -10.0, -0.0, 0.0, 0.5, 10.0, 1e9];
        for w in vals.windows(2) {
            assert!(f32_bits_to_ord(w[0].to_bits()) <= f32_bits_to_ord(w[1].to_bits()));
        }
        assert_eq!(f32_bits_to_ord((-0.0f32).to_bits()), f32_bits_to_ord(0.0f32.to_bits()));
        for &v in &vals {
            let back = f32::from_bits(ord_to_f32_bits(f32_bits_to_ord(v.to_bits())));
            assert_eq!(back, v);
        }
    }

    #[test]
    fn build_and_overlap_with_nan_and_equal_centroids() {
        let mut faces = Vec::new();
        for i in 0..32 {
            let x = i as f32;
            faces.push(FaceOrdBounds {
                bmin: mk_ord(x, 0.0, 0.0),
                bmax: mk_ord(x + 1.0, 1.0, 1.0),
                centroid: mk_ord(x + 0.5, 0.5, 0.5),
            });
        }
        faces[7].centroid.x = f32_bits_to_ord(f32::NAN.to_bits());

        let tree = build_bvh(&faces);
        assert!(tree.nodes >= 1 && tree.nodes <= 2 * faces.len() + 2);
        let mut sorted = tree.order.clone();
        sorted.sort();
        assert_eq!(sorted, (0..32u32).collect::<Vec<_>>());

        let mut out = [0i32; 64];
        let res = overlap_flat(
            &tree.bmin,
            &tree.bmax,
            &tree.left,
            &tree.start,
            &tree.count,
            &tree.order,
            tree.nodes,
            mk_ord(10.2, 0.0, 0.0),
            mk_ord(12.8, 1.0, 1.0),
            &mut out,
        );
        assert_eq!(res.full, 0);
        assert!(res.count >= 3);
        let hits = &out[..res.count];
        assert!(hits.contains(&10) && hits.contains(&11) && hits.contains(&12));
    }
}
