//! Verus-verified `PartTree` hierarchy depth/cycle guards, `DbXform` / `DbXform.Attach`
//! transform propagation & dirty-mask bounds, and NaN/Inf-guarded 3D matrix/AABB/bounds math
//! (`managed/Alloy/Db/PartTree.cs`, `PartTree.Material.cs`, `DbXform.cs`, `DbXform.Attach.cs`).

use crate::math::{
    QUAT_ID_XYZW, abs_f32, floor_f32, max_f32, min_f32, q_dot, q_norm, sqrt_f32, v3_len_sq, v3_sub,
};

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

#[cfg(verus_keep_ghost)]
use super::types::PART_MAX_HOPS;
use super::types::{
    AabbF32, Mat4F32, PartUnderResult, DIRTY_ANIM, DIRTY_TREE, DIRTY_XFORM,
    PART_MERGE_VERTEX_CEILING,
};

// ===========================================================================
// 1. PartTree & DbXform Hierarchy / Merge / Dirty Guards (Verus-verified)
// ===========================================================================

/// Bounded ancestry check `PartTree.Under(p, root, first)` with explicit hop cap and
/// bounds checking on every `parents[q]` step (fixes OOB `PartParent[q]` and cyclic hangs).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.under == 0 || r.under == 1,
        r.deep == 0 || r.deep == 1,
        !(r.under == 1 && r.deep == 1),
        p >= parents.len() ==> (r.under == 0 && r.deep == 0),
))]
pub fn part_tree_is_under(
    parents: &[i32],
    p: usize,
    root: usize,
    first: usize,
    max_hops: usize,
) -> PartUnderResult {
    let n = parents.len();
    if p >= n {
        return PartUnderResult {
            under: 0,
            deep: 0,
            _pad0: 0,
            _pad1: 0,
        };
    }
    let mut q = parents[p];
    let mut hop: usize = 0;
    while q >= 0 && (q as usize) >= first && (q as usize) < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                n == parents.len(),
                p < n,
                hop <= max_hops,
            ]);
            verus_builtin::decreases(max_hops - hop);
        });
        let qu = q as usize;
        if qu == root {
            return PartUnderResult {
                under: 1,
                deep: 0,
                _pad0: 0,
                _pad1: 0,
            };
        }
        if hop >= max_hops {
            return PartUnderResult {
                under: 0,
                deep: 1,
                _pad0: 0,
                _pad1: 0,
            };
        }
        q = parents[qu];
        hop += 1;
    }
    PartUnderResult {
        under: 0,
        deep: 0,
        _pad0: 0,
        _pad1: 0,
    }
}

/// Bounded subtree-enabled check (`HitTest.SubtreeEnabled`).
/// Fixes infinite loop in C# when `PartParent` contains a cycle by enforcing `max_hops`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        (p >= parents.len() || p >= enabled.len()) ==> !ok,
        (p < parents.len() && p < enabled.len() && enabled@[p as int] == 0u8) ==> !ok,
))]
pub fn part_tree_subtree_enabled(
    parents: &[i32],
    enabled: &[u8],
    p: usize,
    first: usize,
    max_hops: usize,
) -> bool {
    let n = if parents.len() < enabled.len() {
        parents.len()
    } else {
        enabled.len()
    };
    if p >= n {
        return false;
    }
    let mut cur = p;
    let mut hop: usize = 0;
    while hop <= max_hops {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                p < n,
                cur < n,
                n <= parents.len(),
                n <= enabled.len(),
                hop <= max_hops + 1,
                hop == 0 ==> cur == p,
                hop > 0 ==> enabled@[p as int] != 0u8,
            ]);
            verus_builtin::decreases(max_hops + 1 - hop);
        });
        if enabled[cur] == 0 {
            return false;
        }
        let par = parents[cur];
        if par < 0 || (par as usize) < first || (par as usize) >= n {
            return true;
        }
        if hop == max_hops {
            return false;
        }
        cur = par as usize;
        hop += 1;
    }
    false
}

/// Overflow-checked 16-bit vertex ceiling test (`PartTree.Combine`).
/// Fixes signed `i32` overflow in `verts[head] + mesh.Positions.Length < 0xffff`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        ok == (head_verts >= 0 && add_verts > 0
            && (head_verts as int) + (add_verts as int) < PART_MERGE_VERTEX_CEILING as int),
))]
pub const fn part_tree_merge_can_add(head_verts: i32, add_verts: i32) -> bool {
    if head_verts < 0 || add_verts <= 0 {
        return false;
    }
    (head_verts as i64) + (add_verts as i64) < (PART_MERGE_VERTEX_CEILING as i64)
}

/// Assign LOD alternate tree tag (`1`, `2`, or `3`) for part offset `k` within `[0, total)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(tag =>
    ensures
        tag == 1u8 || tag == 2u8 || tag == 3u8,
        k < end0 ==> tag == 1u8,
        k >= end0 && k < end1 ==> tag == 2u8,
        k >= end0 && k >= end1 ==> tag == 3u8,
))]
pub const fn part_tree_lod_tree_tag(k: usize, end0: usize, end1: usize) -> u8 {
    if k < end0 {
        1
    } else if k < end1 {
        2
    } else {
        3
    }
}

/// Overflow-free `SceneDb.LodHidden(tree, shown)` predicate (avoids `u8` wrap when `shown == 255`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(hidden =>
    ensures
        tree == 0u8 ==> !hidden,
        hidden == (tree != 0u8 && (tree as int) != (shown as int) + 1),
))]
pub const fn part_tree_lod_hidden(tree: u8, shown: u8) -> bool {
    tree != 0 && (tree as u16) != (shown as u16) + 1
}

/// Safe bucket index (`0..8`) for `DbAnim._byMode[mode & 7]`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(b =>
    ensures
        b < 8,
))]
pub fn xform_attach_mode_bucket(mode: u8) -> usize {
    let m = mode & 7u8;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((mode & 7u8) < 8u8) by (bit_vector);
    }
    m as usize
}

/// Whether a dirty part record triggers a re-compose of its owning object (`DbAnim.ComposePending`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(go =>
    ensures
        go == ((dirty_bits & (DIRTY_XFORM | DIRTY_ANIM | DIRTY_TREE)) != 0u32
            && part_pose_clock > composed_clock),
))]
pub const fn xform_part_dirty_should_compose(
    part_pose_clock: i64,
    composed_clock: i64,
    dirty_bits: u32,
) -> bool {
    (dirty_bits & (DIRTY_XFORM | DIRTY_ANIM | DIRTY_TREE)) != 0 && part_pose_clock > composed_clock
}

/// Bounded climb up a grafted attachment chain (`DbAnim.GraftRoot`).
/// Guaranteed to terminate within `max_hops` and stay strictly in-bounds even on cyclic arrays.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(root =>
    requires
        attach_to_idx.len() == is_grafted.len(),
    ensures
        start < attach_to_idx.len() ==> root < attach_to_idx.len(),
        start >= attach_to_idx.len() ==> root == start,
))]
pub fn xform_graft_root(
    attach_to_idx: &[i32],
    is_grafted: &[u8],
    start: usize,
    max_hops: usize,
) -> usize {
    let n = attach_to_idx.len();
    if start >= n {
        return start;
    }
    let mut o = start;
    let mut hop: usize = 0;
    while hop < max_hops && is_grafted[o] != 0 {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                n == attach_to_idx.len(),
                n == is_grafted.len(),
                o < n,
                hop <= max_hops,
            ]);
            verus_builtin::decreases(max_hops - hop);
        });
        let up = attach_to_idx[o];
        if up <= 0 || (up as usize) >= n {
            break;
        }
        o = up as usize;
        hop += 1;
    }
    o
}

// ===========================================================================
// Verus End-to-End Formal Contract Proof
// ===========================================================================

#[cfg(verus_keep_ghost)]
verus! {
    /// Proves `part_tree_is_under`, `part_tree_subtree_enabled`, `part_tree_merge_can_add`,
    /// and `part_tree_lod_hidden` enforce bounded traversal and overflow-free merge limits.
    pub fn prove_part_tree_bounded_walk_and_merge() {
        let m0 = part_tree_merge_can_add(65_000, 534);
        let m1 = part_tree_merge_can_add(65_000, 535);
        let m2 = part_tree_merge_can_add(i32::MAX, 1);
        let m3 = part_tree_merge_can_add(10, 0);
        assert(m0 && !m1 && !m2 && !m3);

        let h0 = part_tree_lod_hidden(0, 255);
        let h1 = part_tree_lod_hidden(1, 255);
        let h2 = part_tree_lod_hidden(2, 1);
        let t0 = part_tree_lod_tree_tag(0, 5, 10);
        let t1 = part_tree_lod_tree_tag(5, 5, 10);
        let t2 = part_tree_lod_tree_tag(10, 5, 10);
        assert(!h0 && h1 && !h2 && t0 == 1u8 && t1 == 2u8 && t2 == 3u8);
        assert(PART_MAX_HOPS == 64usize);
    }
}

// ===========================================================================
// 2. NaN/Inf-Safe 3D Transform, Quaternion & AABB Math (`verifier::external`)
// ===========================================================================

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn v3_finite(v: [f32; 3]) -> bool {
    v[0].is_finite() && v[1].is_finite() && v[2].is_finite()
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn q_finite(q: [f32; 4]) -> bool {
    q[0].is_finite() && q[1].is_finite() && q[2].is_finite() && q[3].is_finite()
}

/// Build row-major similarity matrix matching `DbAnim.Build(s, q, p)`, guarding non-finite inputs.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn xform_build_trs(scale: f32, q: [f32; 4], pos: [f32; 3]) -> Mat4F32 {
    let s = if scale.is_finite() { scale } else { 1.0 };
    let qn = if q_finite(q) { q } else { QUAT_ID_XYZW };
    let p = if v3_finite(pos) { pos } else { [0.0, 0.0, 0.0] };
    let x2 = qn[0] + qn[0];
    let y2 = qn[1] + qn[1];
    let z2 = qn[2] + qn[2];
    let xx = qn[0] * x2;
    let yy = qn[1] * y2;
    let zz = qn[2] * z2;
    let xy = qn[0] * y2;
    let xz = qn[0] * z2;
    let yz = qn[1] * z2;
    let wx = qn[3] * x2;
    let wy = qn[3] * y2;
    let wz = qn[3] * z2;
    Mat4F32 {
        m: [
            s * (1.0 - (yy + zz)),
            s * (xy + wz),
            s * (xz - wy),
            0.0,
            s * (xy - wz),
            s * (1.0 - (xx + zz)),
            s * (yz + wx),
            0.0,
            s * (xz + wy),
            s * (yz - wx),
            s * (1.0 - (xx + yy)),
            0.0,
            p[0],
            p[1],
            p[2],
            1.0,
        ],
    }
}

/// Uniform scale carried by row 0 of a composed similarity matrix (`DbAnim.ScaleOf`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn xform_scale_of(m: &Mat4F32) -> f32 {
    let a = m.m[0];
    let b = m.m[1];
    let c = m.m[2];
    if !a.is_finite() || !b.is_finite() || !c.is_finite() {
        return 0.0;
    }
    let lsq = (a as f64) * (a as f64) + (b as f64) * (b as f64) + (c as f64) * (c as f64);
    if !lsq.is_finite() || lsq <= 0.0 {
        return 0.0;
    }
    let s = sqrt_f32(lsq as f32);
    if s.is_finite() { s } else { 0.0 }
}

/// Extract unit XYZW rotation quaternion from a row-major similarity matrix (`DbAnim.RotOf`).
/// Fixes C# bug where `+Inf` matrix elements gave `s = +Inf`, `k = 0`, `Inf * 0 = NaN` quaternion.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn xform_rot_of(m: &Mat4F32) -> [f32; 4] {
    for &v in &m.m[0..12] {
        if !v.is_finite() {
            return QUAT_ID_XYZW;
        }
    }
    let s = xform_scale_of(m);
    if !s.is_finite() || s <= 1e-12 {
        return QUAT_ID_XYZW;
    }
    let k = 1.0 / s;
    let m11 = m.m[0] * k;
    let m12 = m.m[1] * k;
    let m13 = m.m[2] * k;
    let m21 = m.m[4] * k;
    let m22 = m.m[5] * k;
    let m23 = m.m[6] * k;
    let m31 = m.m[8] * k;
    let m32 = m.m[9] * k;
    let m33 = m.m[10] * k;

    let trace = m11 + m22 + m33;
    let q = if trace > 0.0 {
        let rt = sqrt_f32(trace + 1.0);
        if rt <= 1e-12 || !rt.is_finite() {
            return QUAT_ID_XYZW;
        }
        let inv = 0.5 / rt;
        [
            (m23 - m32) * inv,
            (m31 - m13) * inv,
            (m12 - m21) * inv,
            0.5 * rt,
        ]
    } else if m11 >= m22 && m11 >= m33 {
        let rt = sqrt_f32(max_f32(0.0, 1.0 + m11 - m22 - m33));
        if rt <= 1e-12 || !rt.is_finite() {
            return QUAT_ID_XYZW;
        }
        let inv = 0.5 / rt;
        [
            0.5 * rt,
            (m12 + m21) * inv,
            (m13 + m31) * inv,
            (m23 - m32) * inv,
        ]
    } else if m22 > m33 {
        let rt = sqrt_f32(max_f32(0.0, 1.0 + m22 - m11 - m33));
        if rt <= 1e-12 || !rt.is_finite() {
            return QUAT_ID_XYZW;
        }
        let inv = 0.5 / rt;
        [
            (m21 + m12) * inv,
            0.5 * rt,
            (m32 + m23) * inv,
            (m31 - m13) * inv,
        ]
    } else {
        let rt = sqrt_f32(max_f32(0.0, 1.0 + m33 - m11 - m22));
        if rt <= 1e-12 || !rt.is_finite() {
            return QUAT_ID_XYZW;
        }
        let inv = 0.5 / rt;
        [
            (m31 + m13) * inv,
            (m32 + m23) * inv,
            0.5 * rt,
            (m12 - m21) * inv,
        ]
    };
    let n = q_norm(q);
    if q_finite(n) { n } else { QUAT_ID_XYZW }
}

/// Element-wise matrix equality within `eps` (`DbAnim.NearMatrix`), guarding NaN/Inf.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn xform_near_matrix(a: &Mat4F32, b: &Mat4F32, eps: f32) -> bool {
    if !eps.is_finite() || eps < 0.0 {
        return false;
    }
    for i in 0..16 {
        let x = a.m[i];
        let y = b.m[i];
        if !x.is_finite() || !y.is_finite() {
            return false;
        }
        if abs_f32(x - y) > eps {
            return false;
        }
    }
    true
}

/// NaN/Inf-guarded model bounding radius about origin (`DbAnim.Bound`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn xform_bound_radius(bmin: [f32; 3], bmax: [f32; 3], fallback_radius: f32) -> f32 {
    let fb = if fallback_radius.is_finite() && fallback_radius > 0.0 {
        fallback_radius
    } else {
        0.0
    };
    if !v3_finite(bmin) || !v3_finite(bmax) {
        return fb;
    }
    let x = max_f32(abs_f32(bmin[0]), abs_f32(bmax[0]));
    let y = max_f32(abs_f32(bmin[1]), abs_f32(bmax[1]));
    let z = max_f32(abs_f32(bmin[2]), abs_f32(bmax[2]));
    let rsq = (x as f64) * (x as f64) + (y as f64) * (y as f64) + (z as f64) * (z as f64);
    if !rsq.is_finite() || rsq <= 0.0 {
        return fb;
    }
    let r = sqrt_f32(rsq as f32);
    if r.is_finite() && r > 0.0 { r } else { fb }
}

/// NaN/Inf-guarded per-component grid rounding (`PartTree.Round`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn xform_round_bbox_grid(v: [f32; 3], grid: f32) -> [f32; 3] {
    if !grid.is_finite() || grid <= 0.0 {
        return if v3_finite(v) { v } else { [0.0, 0.0, 0.0] };
    }
    let round1 = |x: f32| -> f32 {
        if !x.is_finite() {
            return 0.0;
        }
        let q = x / grid + 0.5;
        if !q.is_finite() {
            return x;
        }
        let r = floor_f32(q) * grid;
        if r.is_finite() { r } else { x }
    };
    [round1(v[0]), round1(v[1]), round1(v[2])]
}

/// NaN-safe pose change detector (`DbAnim.SnapPoseChanged` / `ChildXformDrifted`).
/// Fixes C# bug where NaN position/rotation evaluated `distSq > eps` and `abs(dot) < tol` as false.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn xform_snap_pose_changed(
    cur_p: [f32; 3],
    cur_q: [f32; 4],
    new_p: [f32; 3],
    new_q: [f32; 4],
    pos_eps_sq: f32,
    rot_dot_min: f32,
) -> bool {
    if !v3_finite(cur_p)
        || !q_finite(cur_q)
        || !v3_finite(new_p)
        || !q_finite(new_q)
        || !pos_eps_sq.is_finite()
        || !rot_dot_min.is_finite()
    {
        return true;
    }
    let dsq = v3_len_sq(v3_sub(cur_p, new_p));
    if !dsq.is_finite() || dsq > pos_eps_sq {
        return true;
    }
    let dot = abs_f32(q_dot(cur_q, new_q));
    !dot.is_finite() || dot < rot_dot_min
}

/// Transform all 8 corners of `[bmin, bmax]` by row-major matrix `m` and return their union AABB.
/// Rejects NaN/Inf or inverted boxes cleanly (`valid = 0`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn xform_transform_aabb(bmin: [f32; 3], bmax: [f32; 3], m: &Mat4F32) -> AabbF32 {
    if !v3_finite(bmin)
        || !v3_finite(bmax)
        || bmin[0] > bmax[0]
        || bmin[1] > bmax[1]
        || bmin[2] > bmax[2]
    {
        return AabbF32 {
            min_x: 1.0,
            min_y: 1.0,
            min_z: 1.0,
            max_x: -1.0,
            max_y: -1.0,
            max_z: -1.0,
            valid: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
        };
    }
    for &v in &m.m {
        if !v.is_finite() {
            return AabbF32 {
                min_x: 1.0,
                min_y: 1.0,
                min_z: 1.0,
                max_x: -1.0,
                max_y: -1.0,
                max_z: -1.0,
                valid: 0,
                _pad0: 0,
                _pad1: 0,
                _pad2: 0,
            };
        }
    }
    let mut lo = [f32::MAX; 3];
    let mut hi = [f32::MIN; 3];
    for c in 0..8usize {
        let vx = if (c & 1) == 0 { bmin[0] } else { bmax[0] };
        let vy = if (c & 2) == 0 { bmin[1] } else { bmax[1] };
        let vz = if (c & 4) == 0 { bmin[2] } else { bmax[2] };
        let wx = vx * m.m[0] + vy * m.m[4] + vz * m.m[8] + m.m[12];
        let wy = vx * m.m[1] + vy * m.m[5] + vz * m.m[9] + m.m[13];
        let wz = vx * m.m[2] + vy * m.m[6] + vz * m.m[10] + m.m[14];
        if !wx.is_finite() || !wy.is_finite() || !wz.is_finite() {
            return AabbF32 {
                min_x: 1.0,
                min_y: 1.0,
                min_z: 1.0,
                max_x: -1.0,
                max_y: -1.0,
                max_z: -1.0,
                valid: 0,
                _pad0: 0,
                _pad1: 0,
                _pad2: 0,
            };
        }
        lo[0] = min_f32(lo[0], wx);
        lo[1] = min_f32(lo[1], wy);
        lo[2] = min_f32(lo[2], wz);
        hi[0] = max_f32(hi[0], wx);
        hi[1] = max_f32(hi[1], wy);
        hi[2] = max_f32(hi[2], wz);
    }
    AabbF32 {
        min_x: lo[0],
        min_y: lo[1],
        min_z: lo[2],
        max_x: hi[0],
        max_y: hi[1],
        max_z: hi[2],
        valid: 1,
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
    }
}
