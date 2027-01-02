//! Dangly Physics (`Alloy/Physics/DanglyRig*`, `DanglyJoints`, `DanglyColliders`,
//! `DanglyAir`, `VanillaDangly`, `DanglyBody`): Verus-verified rig grid/topology/index/substep/
//! collider/capsule bounds + NaN-safe `#![no_std]` Verlet/joint/collider/wind/vanilla solvers.

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

use crate::math::{
    abs_f32, acos_f32, ceil_f32, clamp_f32, cos_f32, floor_f32, max_f32, min_f32,
    round_ties_even_f32, sin_f32, sqrt_f32,
};

use super::types::*;

// ===========================================================================
// Dangly Physics (Verus-verified topology/bounds/planners)
// ===========================================================================

/// Compute and clamp a dangly rig's grid dimensions, joint count, and bone count.
/// Guarantees `joint_count <= DANGLY_MAX_JOINTS (28)` and `bone_count <= DANGLY_MAX_BONES (25)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        1 <= r.columns && r.columns <= DANGLY_MAX_COLUMNS as u32,
        1 <= r.segments && r.segments <= DANGLY_MAX_SEGMENTS as u32,
        r.joint_count == r.columns * (r.segments + 1),
        r.bone_count == r.columns * r.segments + 1,
        r.joint_count <= DANGLY_MAX_JOINTS as u32,
        r.bone_count <= DANGLY_MAX_BONES as u32,
        !is_swing ==> (r.columns == 1 && r.segments == 1 && r.joint_count == 2 && r.bone_count == 2),
        is_swing ==> (DANGLY_MIN_SEGMENTS as u32 <= r.segments && r.segments <= DANGLY_MAX_SEGMENTS as u32),
))]
pub fn dangly_grid_plan(is_swing: bool, raw_cols: i32, raw_segs: i32) -> DanglyGridPlan {
    if !is_swing {
        return DanglyGridPlan {
            columns: 1,
            segments: 1,
            joint_count: 2,
            bone_count: 2,
        };
    }
    let cols: u32 = if raw_cols < 1 {
        1
    } else if raw_cols > DANGLY_MAX_COLUMNS as i32 {
        DANGLY_MAX_COLUMNS as u32
    } else {
        raw_cols as u32
    };
    let segs: u32 = if raw_segs < DANGLY_MIN_SEGMENTS as i32 {
        DANGLY_MIN_SEGMENTS as u32
    } else if raw_segs > DANGLY_MAX_SEGMENTS as i32 {
        DANGLY_MAX_SEGMENTS as u32
    } else {
        raw_segs as u32
    };
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(cols * (segs + 1) <= 28u32 && cols * segs + 1 <= 25u32) by(nonlinear_arith)
            requires 1 <= cols <= 4, 2 <= segs <= 6;
    }
    DanglyGridPlan {
        columns: cols,
        segments: segs,
        joint_count: cols * (segs + 1),
        bone_count: cols * segs + 1,
    }
}

/// Compute joint index and parent index for `(col, seg)` in a Swing grid.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        columns >= 1 && columns <= DANGLY_MAX_COLUMNS,
        segments >= 1 && segments <= DANGLY_MAX_SEGMENTS,
        col < columns,
        seg <= segments,
    ensures
        r.0 < columns * (segments + 1),
        r.0 < DANGLY_MAX_JOINTS,
        seg == 0 ==> r.1 == -1,
        seg > 0 ==> (r.1 >= 0 && (r.1 as usize) + 1 == r.0),
))]
#[allow(unused_variables)]
pub fn dangly_joint_index_and_parent(
    col: usize,
    seg: usize,
    columns: usize,
    segments: usize,
) -> (usize, i32) {
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(col * (segments + 1) + seg < columns * (segments + 1) && columns * (segments + 1) <= 28) by(nonlinear_arith)
            requires 1 <= columns <= 4, 1 <= segments <= 6, col < columns, seg <= segments;
    }
    let idx = col * (segments + 1) + seg;
    let parent = if seg == 0 { -1 } else { (idx - 1) as i32 };
    (idx, parent)
}

/// Map `(col, seg)` (`1 <= seg <= segments`) to `(bone_index, joint_index)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        columns >= 1 && columns <= DANGLY_MAX_COLUMNS,
        segments >= 1 && segments <= DANGLY_MAX_SEGMENTS,
        col < columns,
        seg >= 1 && seg <= segments,
    ensures
        1 <= r.0 && r.0 < columns * segments + 1,
        r.0 < DANGLY_MAX_BONES,
        1 <= r.1 && r.1 < columns * (segments + 1),
        r.1 < DANGLY_MAX_JOINTS,
))]
#[allow(unused_variables)]
pub fn dangly_bone_and_joint(
    col: usize,
    seg: usize,
    columns: usize,
    segments: usize,
) -> (usize, usize) {
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(
            1 <= col * segments + seg
                && col * segments + seg < columns * segments + 1
                && columns * segments + 1 <= 25
                && 1 <= col * (segments + 1) + seg
                && col * (segments + 1) + seg < columns * (segments + 1)
                && columns * (segments + 1) <= 28
        ) by(nonlinear_arith)
            requires 1 <= columns <= 4, 1 <= segments <= 6, col < columns, 1 <= seg <= segments;
    }
    let bone = col * segments + seg;
    let joint = col * (segments + 1) + seg;
    (bone, joint)
}

/// Clamp `DanglyJoints` substep count into `1..=DANGLY_MAX_SUBSTEPS (12)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        1 <= r && r <= DANGLY_MAX_SUBSTEPS,
        raw_steps <= 1 ==> r == 1,
        raw_steps >= DANGLY_MAX_SUBSTEPS as i32 ==> r == DANGLY_MAX_SUBSTEPS,
        (raw_steps > 1 && raw_steps < DANGLY_MAX_SUBSTEPS as i32) ==> r == raw_steps as usize,
))]
pub const fn dangly_substep_count(raw_steps: i32) -> usize {
    if raw_steps <= 1 {
        1
    } else if raw_steps >= DANGLY_MAX_SUBSTEPS as i32 {
        DANGLY_MAX_SUBSTEPS
    } else {
        raw_steps as usize
    }
}

/// Clamp `VanillaDangly` step count into `0..=VANILLA_MAX_STEPS (4)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <= VANILLA_MAX_STEPS,
        raw_steps <= 0 ==> r == 0,
        raw_steps >= VANILLA_MAX_STEPS as i32 ==> r == VANILLA_MAX_STEPS,
        (raw_steps > 0 && raw_steps < VANILLA_MAX_STEPS as i32) ==> r == raw_steps as usize,
))]
pub const fn vanilla_step_count(raw_steps: i32) -> usize {
    if raw_steps <= 0 {
        0
    } else if raw_steps >= VANILLA_MAX_STEPS as i32 {
        VANILLA_MAX_STEPS
    } else {
        raw_steps as usize
    }
}

/// Validate a dangly rig's joint count, parent indices (strictly topological/acyclic), and Swing grid dimensions.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        ok ==> (
            nj >= 1 && nj <= DANGLY_MAX_JOINTS
                && parents.len() >= nj
                && (!is_swing || (columns >= 1 && columns <= DANGLY_MAX_COLUMNS
                    && segments >= 1 && segments <= DANGLY_MAX_SEGMENTS
                    && columns * (segments + 1) <= nj))
                && forall|j: int| 0 <= j < nj as int ==> (
                    parents@[j] == -1 || (0 <= parents@[j] && (parents@[j] as int) < j)
                )
        ),
))]
pub fn dangly_validate_topology(
    nj: usize,
    columns: usize,
    segments: usize,
    is_swing: bool,
    parents: &[i32],
) -> bool {
    if nj == 0 || nj > DANGLY_MAX_JOINTS || parents.len() < nj {
        return false;
    }
    if is_swing {
        if columns == 0 || columns > DANGLY_MAX_COLUMNS || segments == 0 || segments > DANGLY_MAX_SEGMENTS {
            return false;
        }
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(columns * (segments + 1) <= 28) by(nonlinear_arith)
                requires 1 <= columns <= 4, 1 <= segments <= 6;
        }
        if columns * (segments + 1) > nj {
            return false;
        }
    }
    let mut j: usize = 0;
    while j < nj {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                j <= nj,
                nj <= DANGLY_MAX_JOINTS,
                nj <= parents.len(),
                forall|k: int| 0 <= k < j as int ==> (
                    parents@[k] == -1 || (0 <= parents@[k] && (parents@[k] as int) < k)
                ),
            ]);
            verus_builtin::decreases(nj - j);
        });
        let p = parents[j];
        if p != -1 && (p < 0 || (p as usize) >= j) {
            return false;
        }
        j += 1;
    }
    true
}

/// Checked slice range `[start, end)` into `DanglyColliders.PairFace` for `joint`.
/// Prevents signed overflow or OOB on corrupted `first`/`count` tables.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.0 <= r.1 && r.1 <= pairs_len,
))]
pub fn dangly_collider_pair_range(
    joint: usize,
    first: &[i32],
    count: &[i32],
    pairs_len: usize,
) -> (usize, usize) {
    if joint >= first.len() || joint >= count.len() {
        return (0, 0);
    }
    let f = first[joint];
    let c = count[joint];
    if f < 0 || c <= 0 {
        return (0, 0);
    }
    let start = f as usize;
    let cnt = c as usize;
    if start >= pairs_len {
        return (0, 0);
    }
    let avail = pairs_len - start;
    let clamped = if cnt <= avail { cnt } else { avail };
    (start, start + clamped)
}

/// True iff collider face index `f` is valid within `faces` (`<= DANGLY_MAX_FACES`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        ok <==> (f >= 0 && (f as usize) < faces && faces <= DANGLY_MAX_FACES),
))]
pub const fn dangly_collider_face_valid(f: i32, faces: usize) -> bool {
    faces <= DANGLY_MAX_FACES && f >= 0 && (f as usize) < faces
}

/// True iff `DanglyBody` has room for another capsule (`count < DANGLY_MAX_CAPSULES`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        ok <==> count < DANGLY_MAX_CAPSULES,
))]
pub const fn dangly_body_can_add(count: usize) -> bool {
    count < DANGLY_MAX_CAPSULES
}

/// Compute non-overlapping prefix sums `first_out[j] = sum_{k < j} counts[k]` clamped within `total_cap`.
/// Used by `DanglyGather.Finish` to pack per-joint collider pair runs safely.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(total =>
    requires
        counts@.len() == old(first_out)@.len(),
        counts@.len() <= DANGLY_MAX_JOINTS,
        total_cap <= DANGLY_MAX_PAIRS as u32,
    ensures
        final(first_out)@.len() == counts@.len(),
        total <= total_cap,
        forall|j: int| 0 <= j < counts@.len() ==> final(first_out)@[j] <= total,
))]
pub fn dangly_gather_prefix_sums(
    counts: &[u32],
    first_out: &mut [u32],
    total_cap: u32,
) -> u32 {
    let n = counts.len();
    let mut at: u32 = 0;
    let mut j: usize = 0;
    while j < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                j <= n,
                n == counts@.len(),
                n == first_out@.len(),
                at <= total_cap,
                forall|k: int| 0 <= k < j as int ==> first_out@[k] <= at,
            ]);
            verus_builtin::decreases(n - j);
        });
        first_out[j] = at;
        let c = counts[j];
        let rem = total_cap - at;
        if c <= rem {
            at += c;
        } else {
            at = total_cap;
        }
        j += 1;
    }
    at
}

// ===========================================================================
// Pure `#![no_std]` Float Math Helpers (External to Verus)
// ===========================================================================

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
fn sqrt_f64(x: f64) -> f64 {
    if !(x > 0.0) || !x.is_finite() {
        return if x == 0.0 { 0.0 } else if x.is_infinite() && x > 0.0 { x } else { f64::NAN };
    }
    let mut g = sqrt_f32(x as f32) as f64;
    if !(g > 0.0) || !g.is_finite() {
        g = f64::from_bits((x.to_bits() >> 1) + (0x3ff0_0000_0000_0000u64 >> 1));
    }
    let mut i = 0;
    while i < 6 {
        g = 0.5 * (g + x / g);
        i += 1;
    }
    g
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
pub(super) fn v3_finite(v: Vec3F) -> bool {
    v.x.is_finite() && v.y.is_finite() && v.z.is_finite()
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
pub(super) fn v3_zero() -> Vec3F {
    Vec3F { x: 0.0, y: 0.0, z: 0.0 }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
fn v3_add(a: Vec3F, b: Vec3F) -> Vec3F {
    Vec3F { x: a.x + b.x, y: a.y + b.y, z: a.z + b.z }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
pub(super) fn v3_sub(a: Vec3F, b: Vec3F) -> Vec3F {
    Vec3F { x: a.x - b.x, y: a.y - b.y, z: a.z - b.z }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
fn v3_scale(a: Vec3F, s: f32) -> Vec3F {
    Vec3F { x: a.x * s, y: a.y * s, z: a.z * s }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
fn v3_dot(a: Vec3F, b: Vec3F) -> f32 {
    a.x * b.x + a.y * b.y + a.z * b.z
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
pub(super) fn v3_cross(a: Vec3F, b: Vec3F) -> Vec3F {
    Vec3F {
        x: a.y * b.z - a.z * b.y,
        y: a.z * b.x - a.x * b.z,
        z: a.x * b.y - a.y * b.x,
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
fn v3_len_sq(a: Vec3F) -> f32 {
    v3_dot(a, a)
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
pub(super) fn v3_len(a: Vec3F) -> f32 {
    sqrt_f32(v3_len_sq(a))
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
fn v3_lerp(a: Vec3F, b: Vec3F, t: f32) -> Vec3F {
    Vec3F {
        x: a.x + (b.x - a.x) * t,
        y: a.y + (b.y - a.y) * t,
        z: a.z + (b.z - a.z) * t,
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
pub(super) fn qxyzw_id() -> QuatXyzw {
    QuatXyzw { x: 0.0, y: 0.0, z: 0.0, w: 1.0 }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
fn qxyzw_conj(q: QuatXyzw) -> QuatXyzw {
    QuatXyzw { x: -q.x, y: -q.y, z: -q.z, w: q.w }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
fn qxyzw_mul(a: QuatXyzw, b: QuatXyzw) -> QuatXyzw {
    // Matches System.Numerics.Quaternion operator*
    let q1x = a.x;
    let q1y = a.y;
    let q1z = a.z;
    let q1w = a.w;
    let q2x = b.x;
    let q2y = b.y;
    let q2z = b.z;
    let q2w = b.w;
    QuatXyzw {
        x: q2x * q1w + q1x * q2w + (q1y * q2z - q1z * q2y),
        y: q2y * q1w + q1y * q2w + (q1z * q2x - q1x * q2z),
        z: q2z * q1w + q1z * q2w + (q1x * q2y - q1y * q2x),
        w: q1w * q2w - (q1x * q2x + q1y * q2y + q1z * q2z),
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
fn qxyzw_transform(v: Vec3F, q: QuatXyzw) -> Vec3F {
    let x2 = q.x + q.x;
    let y2 = q.y + q.y;
    let z2 = q.z + q.z;
    let wx2 = q.w * x2;
    let wy2 = q.w * y2;
    let wz2 = q.w * z2;
    let xx2 = q.x * x2;
    let xy2 = q.x * y2;
    let xz2 = q.x * z2;
    let yy2 = q.y * y2;
    let yz2 = q.y * z2;
    let zz2 = q.z * z2;
    Vec3F {
        x: v.x * (1.0 - yy2 - zz2) + v.y * (xy2 - wz2) + v.z * (xz2 + wy2),
        y: v.x * (xy2 + wz2) + v.y * (1.0 - xx2 - zz2) + v.z * (yz2 - wx2),
        z: v.x * (xz2 - wy2) + v.y * (yz2 + wx2) + v.z * (1.0 - xx2 - yy2),
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
fn qxyzw_slerp(a: QuatXyzw, b: QuatXyzw, t: f32) -> QuatXyzw {
    let mut cos_omega = a.x * b.x + a.y * b.y + a.z * b.z + a.w * b.w;
    let mut flip = false;
    if cos_omega < 0.0 {
        flip = true;
        cos_omega = -cos_omega;
    }
    let (s1, mut s2) = if cos_omega > 1.0 - 1e-6 {
        (1.0 - t, t)
    } else {
        let omega = acos_f32(clamp_f32(cos_omega, -1.0, 1.0));
        let inv_sin = 1.0 / sin_f32(omega);
        (sin_f32((1.0 - t) * omega) * inv_sin, sin_f32(t * omega) * inv_sin)
    };
    if flip {
        s2 = -s2;
    }
    QuatXyzw {
        x: s1 * a.x + s2 * b.x,
        y: s1 * a.y + s2 * b.y,
        z: s1 * a.z + s2 * b.z,
        w: s1 * a.w + s2 * b.w,
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
fn qxyzw_from_axis_angle(axis: Vec3F, angle: f32) -> QuatXyzw {
    let half = angle * 0.5;
    let s = sin_f32(half);
    let c = cos_f32(half);
    QuatXyzw {
        x: axis.x * s,
        y: axis.y * s,
        z: axis.z * s,
        w: c,
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
pub(super) fn mat4_identity() -> Mat4F {
    Mat4F {
        m: [
            1.0, 0.0, 0.0, 0.0,
            0.0, 1.0, 0.0, 0.0,
            0.0, 0.0, 1.0, 0.0,
            0.0, 0.0, 0.0, 1.0,
        ],
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
fn mat4_translation(t: Vec3F) -> Mat4F {
    Mat4F {
        m: [
            1.0, 0.0, 0.0, 0.0,
            0.0, 1.0, 0.0, 0.0,
            0.0, 0.0, 1.0, 0.0,
            t.x, t.y, t.z, 1.0,
        ],
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
fn mat4_from_quat(q: QuatXyzw) -> Mat4F {
    let xx = q.x * q.x;
    let yy = q.y * q.y;
    let zz = q.z * q.z;
    let xy = q.x * q.y;
    let wz = q.z * q.w;
    let xz = q.z * q.x;
    let wy = q.y * q.w;
    let yz = q.y * q.z;
    let wx = q.x * q.w;
    Mat4F {
        m: [
            1.0 - 2.0 * (yy + zz), 2.0 * (xy + wz),       2.0 * (xz - wy),       0.0,
            2.0 * (xy - wz),       1.0 - 2.0 * (zz + xx), 2.0 * (yz + wx),       0.0,
            2.0 * (xz + wy),       2.0 * (yz - wx),       1.0 - 2.0 * (yy + xx), 0.0,
            0.0,                   0.0,                   0.0,                   1.0,
        ],
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
fn mat4_mul(a: &Mat4F, b: &Mat4F) -> Mat4F {
    let mut out = [0.0f32; 16];
    let mut r = 0;
    while r < 4 {
        let mut c = 0;
        while c < 4 {
            out[r * 4 + c] = a.m[r * 4] * b.m[c]
                + a.m[r * 4 + 1] * b.m[4 + c]
                + a.m[r * 4 + 2] * b.m[8 + c]
                + a.m[r * 4 + 3] * b.m[12 + c];
            c += 1;
        }
        r += 1;
    }
    Mat4F { m: out }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
fn mat4_transpose(a: &Mat4F) -> Mat4F {
    Mat4F {
        m: [
            a.m[0], a.m[4], a.m[8],  a.m[12],
            a.m[1], a.m[5], a.m[9],  a.m[13],
            a.m[2], a.m[6], a.m[10], a.m[14],
            a.m[3], a.m[7], a.m[11], a.m[15],
        ],
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
pub(in crate::alloy) fn mat4_transform_point(v: Vec3F, m: &Mat4F) -> Vec3F {
    Vec3F {
        x: v.x * m.m[0] + v.y * m.m[4] + v.z * m.m[8] + m.m[12],
        y: v.x * m.m[1] + v.y * m.m[5] + v.z * m.m[9] + m.m[13],
        z: v.x * m.m[2] + v.y * m.m[6] + v.z * m.m[10] + m.m[14],
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
pub(super) fn mat4_transform_normal(v: Vec3F, m: &Mat4F) -> Vec3F {
    Vec3F {
        x: v.x * m.m[0] + v.y * m.m[4] + v.z * m.m[8],
        y: v.x * m.m[1] + v.y * m.m[5] + v.z * m.m[9],
        z: v.x * m.m[2] + v.y * m.m[6] + v.z * m.m[10],
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn mat4_invert(m: &Mat4F) -> Option<Mat4F> {
    let a = m.m[0] as f64;  let b = m.m[1] as f64;  let c = m.m[2] as f64;  let d = m.m[3] as f64;
    let e = m.m[4] as f64;  let f = m.m[5] as f64;  let g = m.m[6] as f64;  let h = m.m[7] as f64;
    let i = m.m[8] as f64;  let j = m.m[9] as f64;  let k = m.m[10] as f64; let l = m.m[11] as f64;
    let mm = m.m[12] as f64; let n = m.m[13] as f64; let o = m.m[14] as f64; let p = m.m[15] as f64;

    let kp_lo = k * p - l * o;
    let jp_ln = j * p - l * n;
    let jo_kn = j * o - k * n;
    let ip_lm = i * p - l * mm;
    let io_km = i * o - k * mm;
    let in_jm = i * n - j * mm;

    let a11 = f * kp_lo - g * jp_ln + h * jo_kn;
    let a12 = -(e * kp_lo - g * ip_lm + h * io_km);
    let a13 = e * jp_ln - f * ip_lm + h * in_jm;
    let a14 = -(e * jo_kn - f * io_km + g * in_jm);

    let det = a * a11 + b * a12 + c * a13 + d * a14;
    if !det.is_finite() || det == 0.0 || (if det < 0.0 { -det } else { det }) < 1e-30 {
        return None;
    }
    let inv_det = 1.0 / det;

    let gp_ho = g * p - h * o;
    let fp_hn = f * p - h * n;
    let fo_gn = f * o - g * n;
    let ep_hm = e * p - h * mm;
    let eo_gm = e * o - g * mm;
    let en_fm = e * n - f * mm;

    let gl_hk = g * l - h * k;
    let fl_hj = f * l - h * j;
    let fk_gj = f * k - g * j;
    let el_hi = e * l - h * i;
    let ek_gi = e * k - g * i;
    let ej_fi = e * j - f * i;

    let out = [
        (a11 * inv_det) as f32,
        (-(b * kp_lo - c * jp_ln + d * jo_kn) * inv_det) as f32,
        ((b * gp_ho - c * fp_hn + d * fo_gn) * inv_det) as f32,
        (-(b * gl_hk - c * fl_hj + d * fk_gj) * inv_det) as f32,
        (a12 * inv_det) as f32,
        ((a * kp_lo - c * ip_lm + d * io_km) * inv_det) as f32,
        (-(a * gp_ho - c * ep_hm + d * eo_gm) * inv_det) as f32,
        ((a * gl_hk - c * el_hi + d * ek_gi) * inv_det) as f32,
        (a13 * inv_det) as f32,
        (-(a * jp_ln - b * ip_lm + d * in_jm) * inv_det) as f32,
        ((a * fp_hn - b * ep_hm + d * en_fm) * inv_det) as f32,
        (-(a * fl_hj - b * el_hi + d * ej_fi) * inv_det) as f32,
        (a14 * inv_det) as f32,
        ((a * jo_kn - b * io_km + c * in_jm) * inv_det) as f32,
        (-(a * fo_gn - b * eo_gm + c * en_fm) * inv_det) as f32,
        ((a * fk_gj - b * ek_gi + c * ej_fi) * inv_det) as f32,
    ];
    for &v in &out {
        if !v.is_finite() {
            return None;
        }
    }
    Some(Mat4F { m: out })
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn quat_from_rotation_matrix(m: &Mat4F) -> QuatXyzw {
    let trace = m.m[0] + m.m[5] + m.m[10];
    if trace > 0.0 {
        let s = sqrt_f32(trace + 1.0);
        let inv = 0.5 / s;
        QuatXyzw {
            x: (m.m[6] - m.m[9]) * inv,
            y: (m.m[8] - m.m[2]) * inv,
            z: (m.m[1] - m.m[4]) * inv,
            w: s * 0.5,
        }
    } else if m.m[0] >= m.m[5] && m.m[0] >= m.m[10] {
        let s = sqrt_f32(max_f32(0.0, 1.0 + m.m[0] - m.m[5] - m.m[10]));
        if !(s > DANGLY_TINY) {
            return qxyzw_id();
        }
        let inv = 0.5 / s;
        QuatXyzw {
            x: 0.5 * s,
            y: (m.m[1] + m.m[4]) * inv,
            z: (m.m[2] + m.m[8]) * inv,
            w: (m.m[6] - m.m[9]) * inv,
        }
    } else if m.m[5] > m.m[10] {
        let s = sqrt_f32(max_f32(0.0, 1.0 + m.m[5] - m.m[0] - m.m[10]));
        if !(s > DANGLY_TINY) {
            return qxyzw_id();
        }
        let inv = 0.5 / s;
        QuatXyzw {
            x: (m.m[4] + m.m[1]) * inv,
            y: 0.5 * s,
            z: (m.m[9] + m.m[6]) * inv,
            w: (m.m[8] - m.m[2]) * inv,
        }
    } else {
        let s = sqrt_f32(max_f32(0.0, 1.0 + m.m[10] - m.m[0] - m.m[5]));
        if !(s > DANGLY_TINY) {
            return qxyzw_id();
        }
        let inv = 0.5 / s;
        QuatXyzw {
            x: (m.m[8] + m.m[2]) * inv,
            y: (m.m[9] + m.m[6]) * inv,
            z: 0.5 * s,
            w: (m.m[1] - m.m[4]) * inv,
        }
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
fn mat4_eq(a: &Mat4F, b: &Mat4F) -> bool {
    let mut i = 0;
    while i < 16 {
        if a.m[i] != b.m[i] {
            return false;
        }
        i += 1;
    }
    true
}

// ===========================================================================
// Dangly Float Solvers (External to Verus)
// ===========================================================================

/// Compute spring `(omega, zeta)` from authored tightness/period and mean moving constraint.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn dangly_compute_spring(
    tightness: f32,
    period: f32,
    moving: usize,
    csum: f64,
) -> DanglySpringParams {
    let tight = if tightness.is_finite() && tightness > 0.0 { tightness } else { 0.0 };
    let per = if period.is_finite() && period > 0.0 { period } else { 0.0 };
    let cbar = if moving > 0 && csum.is_finite() { (csum / (moving as f64)) as f32 } else { 0.0 };
    let ct = max_f32(cbar * tight, DANGLY_MIN_SPRING / VANILLA_STIFFNESS_GAIN);
    let omega = min_f32(sqrt_f32(VANILLA_STIFFNESS_GAIN * ct), DANGLY_MAX_OMEGA);
    let z_raw = if omega > 0.0 {
        VANILLA_DAMPING_GAIN * per / (2.0 * omega)
    } else {
        0.0
    };
    let z_stab = if omega > 0.0 {
        0.5 / (DANGLY_SUB_DT * omega)
    } else {
        DANGLY_MAX_ZETA
    };
    let zeta = min_f32(min_f32(z_raw, DANGLY_MAX_ZETA), z_stab);
    DanglySpringParams { omega, zeta }
}

/// Pearson correlation of vertex mobility with local height (`Z`); NaN-safe, returns `0` when undefined.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn dangly_height_correlation(mob: &[f32], pos: &[Vec3F]) -> f32 {
    let n = mob.len().min(pos.len());
    if n == 0 {
        return 0.0;
    }
    let mut sm = 0.0f64;
    let mut sz = 0.0f64;
    let mut valid = 0usize;
    for i in 0..n {
        let m = mob[i];
        let z = pos[i].z;
        if !m.is_finite() || !z.is_finite() {
            continue;
        }
        sm += m as f64;
        sz += z as f64;
        valid += 1;
    }
    if valid == 0 {
        return 0.0;
    }
    let mm = sm / (valid as f64);
    let mz = sz / (valid as f64);
    let mut cov = 0.0f64;
    let mut vm = 0.0f64;
    let mut vz = 0.0f64;
    for i in 0..n {
        let m = mob[i];
        let z = pos[i].z;
        if !m.is_finite() || !z.is_finite() {
            continue;
        }
        let a = (m as f64) - mm;
        let b = (z as f64) - mz;
        cov += a * b;
        vm += a * a;
        vz += b * b;
    }
    if vm > 1e-12 && vz > 1e-12 {
        (cov / sqrt_f64(vm * vz)) as f32
    } else {
        0.0
    }
}

/// Classify a dangly node's motion class (`Static=0, Sway=1, Jiggle=2, Swing=3`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn dangly_classify(moving: usize, height_corr: f32, zeta: f32) -> u8 {
    if moving == 0 {
        DANGLY_CLASS_STATIC
    } else if height_corr.is_finite() && height_corr > DANGLY_SWAY_CORRELATION {
        DANGLY_CLASS_SWAY
    } else if zeta.is_finite() && zeta > DANGLY_JIGGLE_ZETA {
        DANGLY_CLASS_JIGGLE
    } else {
        DANGLY_CLASS_SWING
    }
}

/// Compute `DanglyGridPlan` from float `width` and `length` safely without int32 cast overflow.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn dangly_grid_plan_f32(is_swing: bool, width: f32, length: f32) -> DanglyGridPlan {
    if !is_swing || !length.is_finite() || length < 1e-3 {
        return dangly_grid_plan(false, 1, 1);
    }
    let w = if width.is_finite() && width > 0.0 { width } else { 0.0 };
    let cols_f = round_ties_even_f32(clamp_f32(2.0 * w / length, 1.0, DANGLY_MAX_COLUMNS as f32));
    let segs_f = round_ties_even_f32(clamp_f32(length / 0.35, DANGLY_MIN_SEGMENTS as f32, DANGLY_MAX_SEGMENTS as f32));
    dangly_grid_plan(true, cols_f as i32, segs_f as i32)
}

const AIR_FRONTS: [[f32; 4]; 3] = [
    [0.21, 0.13, 0.0, 0.55],
    [0.47, -0.29, 1.3, 0.30],
    [1.10, 0.70, 4.1, 0.15],
];
const AIR_EDDIES: [[f32; 4]; 3] = [
    [0.7, 0.9, 0.5, 2.7],
    [-1.5, 1.9, 0.8, 6.3],
    [3.3, -2.0, 3.6, 14.1],
];
const AIR_EDDY_W: [f32; 3] = [0.5, 0.3, 0.2];

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
fn fast_sin_cos(x: f32) -> (f32, f32) {
    if !x.is_finite() {
        return (0.0, 1.0);
    }
    const PI: f32 = core::f32::consts::PI;
    const TAU: f32 = core::f32::consts::TAU;
    const INV_TAU: f32 = 1.0 / TAU;
    const B: f32 = 4.0 / PI;
    const C: f32 = -4.0 / (PI * PI);
    // Use f64 range reduction when |x| is large so parabola input always stays in [-pi, pi].
    let w = if abs_f32(x) < 1e5 {
        let r = x - round_ties_even_f32(x * INV_TAU) * TAU;
        clamp_f32(r, -PI, PI)
    } else {
        let xd = x as f64;
        let tau64 = core::f64::consts::TAU;
        let k = (xd / tau64 + if xd >= 0.0 { 0.5 } else { -0.5 }) as i64 as f64;
        clamp_f32((xd - k * tau64) as f32, -PI, PI)
    };
    let ys = B * w + C * w * abs_f32(w);
    let s = 0.225 * (ys * abs_f32(ys) - ys) + ys;
    let mut wc = w + PI * 0.5;
    if wc > PI {
        wc -= TAU;
    }
    let yc = B * wc + C * wc * abs_f32(wc);
    let c = 0.225 * (yc * abs_f32(yc) - yc) + yc;
    (s, c)
}

/// Gust envelope in `[-1, 1]` (`DanglyAir.Gust`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn dangly_air_gust(carried: f32, across: f32) -> f32 {
    if !carried.is_finite() || !across.is_finite() {
        return 0.0;
    }
    let mut g = 0.0f32;
    let mut i = 0;
    while i < 3 {
        let f = AIR_FRONTS[i];
        g += f[3] * sin_f32(f[0] * carried + f[1] * across + f[2]);
        i += 1;
    }
    g
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn dangly_air_eddy(at: Vec3F, t: f32, phase: f32) -> f32 {
    if !v3_finite(at) || !t.is_finite() {
        return 0.0;
    }
    let mut e = 0.0f32;
    let mut i = 0;
    while i < 3 {
        let k = AIR_EDDIES[i];
        e += AIR_EDDY_W[i]
            * sin_f32(k[3] * t + k[0] * at.x + k[1] * at.y + k[2] * at.z + phase * ((i + 1) as f32));
        i += 1;
    }
    e
}

/// World-space wind velocity at `at` (`DanglyAir.At`), NaN/Inf-safe.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn dangly_air_at(at: Vec3F, t: f32, mean: Vec3F, field: f32) -> Vec3F {
    if !v3_finite(at) || !t.is_finite() || !mean.x.is_finite() || !mean.y.is_finite() {
        return v3_zero();
    }
    let s = sqrt_f32(mean.x * mean.x + mean.y * mean.y);
    if !s.is_finite() || !(s > 1e-4) {
        return v3_zero();
    }
    let fld = if field.is_finite() { field } else { 0.0 };
    let dx = mean.x / s;
    let dy = mean.y / s;
    let px = -dy;
    let py = dx;
    let along = at.x * dx + at.y * dy;
    let across = at.x * px + at.y * py;
    let speed = s * (1.0 + fld * DANGLY_AIR_GUST_DEPTH * dangly_air_gust(along - s * t, across));
    let turb = fld * DANGLY_AIR_TURB_DEPTH * speed;
    let e0 = dangly_air_eddy(at, t, 0.0);
    let e1 = dangly_air_eddy(at, t, 2.1);
    let e2 = dangly_air_eddy(at, t, 4.7);
    let mag_dir = speed + turb * e0;
    let mag_side = turb * e1;
    Vec3F {
        x: dx * mag_dir + px * mag_side,
        y: dy * mag_dir + py * mag_side,
        z: 0.3 * turb * e2,
    }
}

/// Pre-sample part wind terms (`DanglyAir.SamplePart`), NaN/Inf-safe.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn dangly_air_sample_part(origin: Vec3F, t: f32, mean: Vec3F, field: f32) -> DanglyPartWind {
    if !v3_finite(origin) || !t.is_finite() || !mean.x.is_finite() || !mean.y.is_finite() {
        return DanglyPartWind::default();
    }
    let s = sqrt_f32(mean.x * mean.x + mean.y * mean.y);
    if !s.is_finite() || !(s > 1e-4) {
        return DanglyPartWind::default();
    }
    let dx = mean.x / s;
    let dy = mean.y / s;
    let px = -dy;
    let py = dx;
    let dir = Vec3F { x: dx, y: dy, z: 0.0 };
    let side = Vec3F { x: px, y: py, z: 0.0 };
    let base_z = Vec3F { x: 0.0, y: 0.0, z: 1.0 };
    if !field.is_finite() || field <= 0.0 {
        return DanglyPartWind {
            base_dir: dir,
            base_side: side,
            base_z,
            eddy_phases: v3_zero(),
            turb: 0.0,
            speed: s,
            active: 1,
            has_turb: 0,
            _pad: [0; 2],
        };
    }
    let along = origin.x * dx + origin.y * dy;
    let across = origin.x * px + origin.y * py;
    let speed = s * (1.0 + field * DANGLY_AIR_GUST_DEPTH * dangly_air_gust(along - s * t, across));
    let turb = field * DANGLY_AIR_TURB_DEPTH * speed;
    let phases = Vec3F {
        x: AIR_EDDIES[0][3] * t
            + AIR_EDDIES[0][0] * origin.x
            + AIR_EDDIES[0][1] * origin.y
            + AIR_EDDIES[0][2] * origin.z,
        y: AIR_EDDIES[1][3] * t
            + AIR_EDDIES[1][0] * origin.x
            + AIR_EDDIES[1][1] * origin.y
            + AIR_EDDIES[1][2] * origin.z,
        z: AIR_EDDIES[2][3] * t
            + AIR_EDDIES[2][0] * origin.x
            + AIR_EDDIES[2][1] * origin.y
            + AIR_EDDIES[2][2] * origin.z,
    };
    DanglyPartWind {
        base_dir: dir,
        base_side: side,
        base_z,
        eddy_phases: phases,
        turb,
        speed,
        active: 1,
        has_turb: u8::from(turb != 0.0 && turb.is_finite()),
        _pad: [0; 2],
    }
}

/// Evaluate pre-sampled part wind at joint offset `delta` (`DanglyAir.AtPart`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn dangly_air_at_part(w: &DanglyPartWind, delta: Vec3F) -> Vec3F {
    if w.active == 0 || !v3_finite(delta) {
        return v3_zero();
    }
    if w.has_turb == 0 {
        return v3_scale(w.base_dir, w.speed);
    }
    let p0 = w.eddy_phases.x
        + AIR_EDDIES[0][0] * delta.x
        + AIR_EDDIES[0][1] * delta.y
        + AIR_EDDIES[0][2] * delta.z;
    let p1 = w.eddy_phases.y
        + AIR_EDDIES[1][0] * delta.x
        + AIR_EDDIES[1][1] * delta.y
        + AIR_EDDIES[1][2] * delta.z;
    let p2 = w.eddy_phases.z
        + AIR_EDDIES[2][0] * delta.x
        + AIR_EDDIES[2][1] * delta.y
        + AIR_EDDIES[2][2] * delta.z;
    let (s0, c0) = fast_sin_cos(p0);
    let (s1, c1) = fast_sin_cos(p1);
    let (s2, c2) = fast_sin_cos(p2);

    let c21_0 = cos_f32(2.1);
    let s21_0 = sin_f32(2.1);
    let c21_1 = cos_f32(4.2);
    let s21_1 = sin_f32(4.2);
    let c21_2 = cos_f32(6.3);
    let s21_2 = sin_f32(6.3);

    let c47_0 = cos_f32(4.7);
    let s47_0 = sin_f32(4.7);
    let c47_1 = cos_f32(9.4);
    let s47_1 = sin_f32(9.4);
    let c47_2 = cos_f32(14.1);
    let s47_2 = sin_f32(14.1);

    let e0 = AIR_EDDY_W[0] * s0 + AIR_EDDY_W[1] * s1 + AIR_EDDY_W[2] * s2;
    let e1 = AIR_EDDY_W[0] * (s0 * c21_0 + c0 * s21_0)
        + AIR_EDDY_W[1] * (s1 * c21_1 + c1 * s21_1)
        + AIR_EDDY_W[2] * (s2 * c21_2 + c2 * s21_2);
    let e2 = AIR_EDDY_W[0] * (s0 * c47_0 + c0 * s47_0)
        + AIR_EDDY_W[1] * (s1 * c47_1 + c1 * s47_1)
        + AIR_EDDY_W[2] * (s2 * c47_2 + c2 * s47_2);

    v3_add(
        v3_add(
            v3_scale(w.base_dir, w.speed + w.turb * e0),
            v3_scale(w.base_side, w.turb * e1),
        ),
        v3_scale(w.base_z, 0.3 * w.turb * e2),
    )
}

/// Closest point on segment `a..b` to `p` (`DanglyBody.Closest`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn dangly_body_closest(a: Vec3F, b: Vec3F, p: Vec3F) -> Vec3F {
    let ab = v3_sub(b, a);
    let l2 = v3_len_sq(ab);
    let t = if l2.is_finite() && l2 > 1e-12 {
        clamp_f32(v3_dot(v3_sub(p, a), ab) / l2, 0.0, 1.0)
    } else {
        0.0
    };
    v3_add(a, v3_scale(ab, t))
}

/// Inscribe a limb capsule along a bounding box's longest axis (`DanglyBody.AddBox`), NaN/Inf-safe.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn dangly_body_add_box(
    lo: Vec3F,
    hi: Vec3F,
    world: &Mat4F,
    current_count: usize,
) -> DanglyBodyBoxResult {
    if !v3_finite(lo) || !v3_finite(hi) {
        return DanglyBodyBoxResult::default();
    }
    let half = v3_scale(v3_sub(hi, lo), 0.5);
    if !(half.x >= 0.0 && half.y >= 0.0 && half.z >= 0.0) {
        return DanglyBodyBoxResult::default();
    }
    let (axis, len, r) = if half.x >= half.y && half.x >= half.z {
        (Vec3F { x: 1.0, y: 0.0, z: 0.0 }, half.x, min_f32(half.y, half.z))
    } else if half.y >= half.z {
        (Vec3F { x: 0.0, y: 1.0, z: 0.0 }, half.y, min_f32(half.x, half.z))
    } else {
        (Vec3F { x: 0.0, y: 0.0, z: 1.0 }, half.z, min_f32(half.x, half.y))
    };
    let scale = v3_len(Vec3F { x: world.m[0], y: world.m[1], z: world.m[2] });
    if !scale.is_finite() || !(r * scale >= DANGLY_BODY_MIN_RADIUS) || !(2.0 * len * scale <= DANGLY_BODY_MAX_LENGTH) {
        return DanglyBodyBoxResult::default();
    }
    if !dangly_body_can_add(current_count) {
        return DanglyBodyBoxResult {
            accepted: 0,
            dropped: 1,
            _pad: [0; 2],
            a: v3_zero(),
            b: v3_zero(),
            radius: 0.0,
        };
    }
    let c = v3_scale(v3_add(lo, hi), 0.5);
    let reach = v3_scale(axis, len - r);
    let a = mat4_transform_point(v3_sub(c, reach), world);
    let b = mat4_transform_point(v3_add(c, reach), world);
    if !v3_finite(a) || !v3_finite(b) {
        return DanglyBodyBoxResult::default();
    }
    DanglyBodyBoxResult {
        accepted: 1,
        dropped: 0,
        _pad: [0; 2],
        a,
        b,
        radius: r * scale,
    }
}

/// Push moving joints out of worn-body capsules (`DanglyBody.Push`), bounds-checked & NaN-safe.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn dangly_body_push(
    cap_a: &[Vec3F],
    cap_b: &[Vec3F],
    cap_r: &[f32],
    cap_count: usize,
    x: &mut [Vec3F],
    target: &[Vec3F],
    parent: &[i32],
    nj: usize,
    shove: &mut [Vec3F],
) {
    let n_cap = cap_count
        .min(DANGLY_MAX_CAPSULES)
        .min(cap_a.len())
        .min(cap_b.len())
        .min(cap_r.len());
    let n_j = nj
        .min(DANGLY_MAX_JOINTS)
        .min(x.len())
        .min(target.len())
        .min(parent.len())
        .min(shove.len());
    for j in 0..n_j {
        if parent[j] < 0 {
            continue;
        }
        for i in 0..n_cap {
            let rr = cap_r[i] + DANGLY_BODY_CLEARANCE;
            if !rr.is_finite() || rr <= 0.0 {
                continue;
            }
            let t_closest = dangly_body_closest(cap_a[i], cap_b[i], target[j]);
            if v3_len_sq(v3_sub(target[j], t_closest)) < rr * rr {
                continue;
            }
            let q = dangly_body_closest(cap_a[i], cap_b[i], x[j]);
            let mut d = v3_sub(x[j], q);
            let mut len = v3_len(d);
            if !len.is_finite() || len >= rr {
                continue;
            }
            if len < DANGLY_TINY {
                d = v3_sub(target[j], q);
                len = v3_len(d);
                if !len.is_finite() || len < DANGLY_TINY {
                    continue;
                }
            }
            let to = v3_add(q, v3_scale(d, rr / len));
            if v3_finite(to) {
                shove[j] = v3_add(shove[j], v3_sub(to, x[j]));
                x[j] = to;
            }
        }
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
fn collider_side(e: Vec4F, p: Vec3F) -> bool {
    e.x * p.x + e.y * p.y + e.z * p.z + e.w >= -DANGLY_COLLIDER_EDGE_SLACK
}

/// Push joints out of static wall collider faces (`DanglyColliders.Push`), bounds-checked & NaN-safe.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn dangly_colliders_push(
    plane: &[Vec4F],
    e0: &[Vec4F],
    e1: &[Vec4F],
    e2: &[Vec4F],
    faces: usize,
    first: &[i32],
    count: &[i32],
    pair_face: &[i32],
    pair_clear: &[f32],
    pairs: usize,
    x: &mut [Vec3F],
    was: &[Vec3F],
    nj: usize,
) {
    let nf = faces
        .min(DANGLY_MAX_FACES)
        .min(plane.len())
        .min(e0.len())
        .min(e1.len())
        .min(e2.len());
    let np = pairs.min(DANGLY_MAX_PAIRS).min(pair_face.len()).min(pair_clear.len());
    let n_j = nj.min(DANGLY_MAX_JOINTS).min(x.len()).min(was.len());
    for j in 0..n_j {
        let (start, end) = dangly_collider_pair_range(j, first, count, np);
        for k in start..end {
            let fi = pair_face[k];
            if !dangly_collider_face_valid(fi, nf) {
                continue;
            }
            let f = fi as usize;
            let pl = plane[f];
            let n = Vec3F { x: pl.x, y: pl.y, z: pl.z };
            let c = pair_clear[k];
            let now = v3_dot(n, x[j]) + pl.w;
            if !now.is_finite() || !c.is_finite() || now >= c {
                continue;
            }
            let then = v3_dot(n, was[j]) + pl.w;
            if !then.is_finite() || then < c - DANGLY_COLLIDER_SLOP {
                continue;
            }
            let t = if then > now {
                clamp_f32((then - c) / (then - now), 0.0, 1.0)
            } else {
                0.0
            };
            let hit = v3_lerp(was[j], x[j], t);
            if !(collider_side(e0[f], hit) && collider_side(e1[f], hit) && collider_side(e2[f], hit)) {
                continue;
            }
            let depth = c - now;
            let mut p = v3_add(x[j], v3_scale(n, depth));
            let mut slide = v3_sub(p, was[j]);
            slide = v3_sub(slide, v3_scale(n, v3_dot(slide, n)));
            let sl = v3_len(slide);
            let hold = DANGLY_COLLIDER_FRICTION * depth;
            if sl.is_finite() && hold.is_finite() {
                if sl <= hold {
                    p = v3_sub(p, slide);
                } else if sl > DANGLY_TINY {
                    p = v3_sub(p, v3_scale(slide, hold / sl));
                }
            }
            if v3_finite(p) {
                x[j] = p;
            }
        }
    }
}

/// Shortest-arc XYZW quaternion turning `from` onto `to` (`DanglyJoints.Arc`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn dangly_arc_xyzw(from: Vec3F, to: Vec3F) -> QuatXyzw {
    let lf = v3_len(from);
    let lt = v3_len(to);
    if !lf.is_finite() || !lt.is_finite() || lf < DANGLY_TINY || lt < DANGLY_TINY {
        return qxyzw_id();
    }
    let a = v3_scale(from, 1.0 / lf);
    let b = v3_scale(to, 1.0 / lt);
    let dot = clamp_f32(v3_dot(a, b), -1.0, 1.0);
    if dot > 0.999_999_9 {
        return qxyzw_id();
    }
    let axis = v3_cross(a, b);
    let al = v3_len(axis);
    if !al.is_finite() || al < 1e-7 {
        if dot > 0.0 {
            return qxyzw_id();
        }
        let any = if abs_f32(a.x) < 0.9 {
            Vec3F { x: 1.0, y: 0.0, z: 0.0 }
        } else {
            Vec3F { x: 0.0, y: 1.0, z: 0.0 }
        };
        let perp = v3_cross(a, any);
        let pl = v3_len(perp);
        if pl < DANGLY_TINY {
            return qxyzw_id();
        }
        return qxyzw_from_axis_angle(v3_scale(perp, 1.0 / pl), core::f32::consts::PI);
    }
    qxyzw_from_axis_angle(v3_scale(axis, 1.0 / al), acos_f32(dot))
}

/// Turn `cur` inside cone of half-angle `acos(cos_limit)` about `rest`, preserving its length (`DanglyJoints.Within`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn dangly_within_cone(cur: Vec3F, rest: Vec3F, cos_limit: f32) -> Vec3F {
    let lr = v3_len(rest);
    let lc = v3_len(cur);
    if !lr.is_finite() || !lc.is_finite() || !cos_limit.is_finite() || lr < DANGLY_TINY || lc < DANGLY_TINY {
        return cur;
    }
    let cl = clamp_f32(cos_limit, -1.0, 1.0);
    let a = v3_scale(rest, 1.0 / lr);
    let b = v3_scale(cur, 1.0 / lc);
    let cos = v3_dot(a, b);
    if cos >= cl {
        return cur;
    }
    let side = v3_sub(b, v3_scale(a, cos));
    let ls = v3_len(side);
    if !ls.is_finite() || ls < DANGLY_TINY {
        return cur;
    }
    let sin_lim = sqrt_f32(max_f32(0.0, 1.0 - cl * cl));
    v3_scale(v3_add(v3_scale(a, cl), v3_scale(side, sin_lim / ls)), lc)
}

/// Inelastic contact velocity filter (`DanglyJoints.Contact`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn dangly_contact_vel(v: Vec3F, shove: Vec3F) -> Vec3F {
    let len = v3_len(shove);
    if !len.is_finite() || !(len > DANGLY_TINY) {
        return v;
    }
    let n = v3_scale(shove, 1.0 / len);
    let into = v3_dot(v, n);
    if into < 0.0 {
        v3_sub(v, v3_scale(n, into))
    } else {
        v
    }
}

/// Full per-frame `DanglyJoints.Step` solver with Verus-verified topology/substep bounds and
/// post-constraint NaN sanitization. Returns `true` iff bone matrices were updated and published.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn dangly_joints_step(
    p: &DanglyStepParams,
    joint_rest: &[Vec3F],
    joint_parent: &[i32],
    joint_cap: &[f32],
    drag_diag: &[Vec3F],
    drag_off: &[Vec3F],
    bone_joint: &[i32],
    hdr: &mut DanglyStateHeader,
    sx: &mut [Vec3F],
    sv: &mut [Vec3F],
    published: &mut [Vec3F],
    cached_target: &mut [Vec3F],
    // Optional static wall colliders (`wall_faces == 0` disables)
    wall_plane: &[Vec4F],
    wall_e0: &[Vec4F],
    wall_e1: &[Vec4F],
    wall_e2: &[Vec4F],
    wall_faces: usize,
    wall_first: &[i32],
    wall_count: &[i32],
    wall_pair_face: &[i32],
    wall_pair_clear: &[f32],
    wall_pairs: usize,
    // Optional worn-body capsules (`body_count == 0` disables)
    body_a: &[Vec3F],
    body_b: &[Vec3F],
    body_r: &[f32],
    body_count: usize,
    // What is known besides of a strand as wide as a cloak, which is kept out of the capsules between its joints too
    #[cfg(not(verus_keep_ghost))] sheet: Option<&super::sheet::Sheet>,
    bones_out: &mut [Mat4F],
) -> bool {
    let nj = joint_rest.len();
    let nb = bone_joint.len().min(bones_out.len());
    let world = p.part_world;
    let same_world = hdr.has_world != 0 && mat4_eq(&world, &hdr.prev_world);
    let scale = if same_world {
        hdr.prev_scale
    } else {
        v3_len(Vec3F { x: world.m[0], y: world.m[1], z: world.m[2] })
    };
    let is_swing = p.class_id == DANGLY_CLASS_SWING;
    if !dangly_validate_topology(nj, p.columns as usize, p.segments as usize, is_swing, joint_parent)
        || sx.len() < nj
        || sv.len() < nj
        || published.len() < nj
        || joint_cap.len() < nj
        || !scale.is_finite()
        || !(scale > DANGLY_TINY)
    {
        for b in 0..nb {
            bones_out[b] = mat4_identity();
        }
        return false;
    }

    let pos = Vec3F { x: world.m[12], y: world.m[13], z: world.m[14] };
    if !v3_finite(pos) {
        for b in 0..nb {
            bones_out[b] = mat4_identity();
        }
        return false;
    }

    let (rot, rot_t) = if same_world {
        (hdr.world_rot, hdr.world_rot_t)
    } else {
        let k = 1.0 / scale;
        let r = Mat4F {
            m: [
                world.m[0] * k, world.m[1] * k, world.m[2] * k, 0.0,
                world.m[4] * k, world.m[5] * k, world.m[6] * k, 0.0,
                world.m[8] * k, world.m[9] * k, world.m[10] * k, 0.0,
                0.0,            0.0,            0.0,            1.0,
            ],
        };
        (r, mat4_transpose(&r))
    };

    let dt = if p.dt.is_finite() { clamp_f32(p.dt, 0.0, DANGLY_MAX_FRAME_DT) } else { 0.0 };

    let mut target = [v3_zero(); DANGLY_MAX_JOINTS];
    let mut drift = [v3_zero(); DANGLY_MAX_JOINTS];
    let mut from = [v3_zero(); DANGLY_MAX_JOINTS];

    if same_world && cached_target.len() >= nj {
        for j in 0..nj {
            target[j] = cached_target[j];
        }
    } else {
        for j in 0..nj {
            let tv = mat4_transform_point(joint_rest[j], &world);
            target[j] = if v3_finite(tv) { tv } else { pos };
            if cached_target.len() >= nj {
                cached_target[j] = target[j];
            }
        }
    }

    let cache_world = |h: &mut DanglyStateHeader, pos: Vec3F, sc: f32, w: &Mat4F, r: &Mat4F, rt: &Mat4F| {
        h.prev_pos = pos;
        h.prev_rot = quat_from_rotation_matrix(r);
        h.prev_scale = sc;
        h.prev_world = *w;
        h.world_rot = *r;
        h.world_rot_t = *rt;
        h.inv_world = mat4_invert(w).unwrap_or_else(mat4_identity);
        h.has_world = 1;
    };

    let write_bones = |local: &[Vec3F], bones: &mut [Mat4F]| {
        if nb == 0 {
            return;
        }
        bones[0] = mat4_identity();
        for b in 1..nb {
            let ji = bone_joint[b];
            if ji < 0 || (ji as usize) >= nj {
                bones[b] = mat4_identity();
                continue;
            }
            let j = ji as usize;
            if p.shear != 0 {
                bones[b] = mat4_translation(v3_sub(local[j], joint_rest[j]));
                continue;
            }
            let upi = joint_parent[j];
            if upi < 0 || (upi as usize) >= nj {
                bones[b] = mat4_identity();
                continue;
            }
            let up = upi as usize;
            let was_seg = v3_sub(joint_rest[j], joint_rest[up]);
            let now_seg = v3_sub(local[j], local[up]);
            let t0 = mat4_translation(v3_scale(joint_rest[up], -1.0));
            let r0 = mat4_from_quat(dangly_arc_xyzw(was_seg, now_seg));
            let t1 = mat4_translation(local[up]);
            bones[b] = mat4_mul(&mat4_mul(&t0, &r0), &t1);
        }
    };

    let dist_prev = v3_len(v3_sub(pos, hdr.prev_pos));
    if hdr.seeded == 0 || !dist_prev.is_finite() || dist_prev > DANGLY_TELEPORT_DIST {
        for j in 0..nj {
            sx[j] = target[j];
            sv[j] = v3_zero();
        }
        hdr.seeded = 1;
        cache_world(hdr, pos, scale, &world, &rot, &rot_t);
        let mut seed = [v3_zero(); DANGLY_MAX_JOINTS];
        for j in 0..nj {
            seed[j] = mat4_transform_point(sx[j], &hdr.inv_world);
            published[j] = seed[j];
        }
        hdr.moved = f32::INFINITY;
        write_bones(&seed, bones_out);
        return true;
    }

    if same_world {
        for j in 0..nj {
            from[j] = target[j];
            drift[j] = v3_zero();
        }
    } else {
        let s_mat = Mat4F {
            m: [
                hdr.prev_scale, 0.0, 0.0, 0.0,
                0.0, hdr.prev_scale, 0.0, 0.0,
                0.0, 0.0, hdr.prev_scale, 0.0,
                0.0, 0.0, 0.0, 1.0,
            ],
        };
        let before = mat4_mul(&mat4_mul(&s_mat, &mat4_from_quat(hdr.prev_rot)), &mat4_translation(hdr.prev_pos));
        cache_world(hdr, pos, scale, &world, &rot, &rot_t);
        for j in 0..nj {
            from[j] = if dt > 0.0 {
                mat4_transform_point(joint_rest[j], &before)
            } else {
                target[j]
            };
            drift[j] = if dt > 0.0 {
                v3_scale(v3_sub(target[j], from[j]), 1.0 / dt)
            } else {
                v3_zero()
            };
        }
    }

    let mut air = [v3_zero(); DANGLY_MAX_JOINTS];
    let wind = dangly_air_sample_part(pos, p.time, p.mean, p.field);
    let point_safe = if v3_finite(p.point) { p.point } else { v3_zero() };
    for j in 0..nj {
        air[j] = if joint_parent[j] < 0 {
            v3_zero()
        } else {
            v3_add(dangly_air_at_part(&wind, v3_sub(target[j], pos)), point_safe)
        };
    }

    // Substep integration
    let pendulum = is_swing;
    let strand = pendulum && p.rig_strand != 0 && p.worn != 0 && p.strand_knob.is_finite() && p.strand_knob > 0.0;
    let spring = if strand {
        min_f32(DANGLY_STRAND_SPRING / p.strand_knob, DANGLY_MAX_OMEGA)
    } else {
        0.0
    };
    let om2 = if pendulum { spring * spring } else { p.omega * p.omega };
    let damp = if strand { DANGLY_STRAND_DAMPING } else { 2.0 * p.zeta * p.omega };
    let friction = if pendulum { DANGLY_CHAIN_FRICTION } else { 0.0 };
    let tilt = if p.tilt.is_finite() { p.tilt } else { 0.0 };
    let down_world = Vec3F { x: 0.0, y: 0.0, z: -1.0 };
    let mut fall = v3_scale(
        v3_sub(down_world, mat4_transform_normal(p.rest_down, &rot)),
        DANGLY_GRAVITY * tilt,
    );
    if pendulum {
        fall = v3_add(fall, v3_scale(mat4_transform_normal(p.hang, &rot), DANGLY_GRAVITY));
    }
    let wind_gain = if p.wind_gain.is_finite() { p.wind_gain } else { 0.0 };
    let k_air = p.air_gain * wind_gain;
    let raw_steps = ceil_f32(dt / DANGLY_SUB_DT);
    let steps = dangly_substep_count(if raw_steps.is_finite() { raw_steps as i32 } else { DANGLY_MAX_SUBSTEPS as i32 });
    let h = dt / (steps as f32);

    let mut now = [v3_zero(); DANGLY_MAX_JOINTS];
    let mut was = [v3_zero(); DANGLY_MAX_JOINTS];
    let mut shove = [v3_zero(); DANGLY_MAX_JOINTS];

    for step in 0..steps {
        let frac = ((step + 1) as f32) / (steps as f32);
        for j in 0..nj {
            now[j] = v3_lerp(from[j], target[j], frac);
            was[j] = sx[j];
        }
        for j in 0..nj {
            let upi = joint_parent[j];
            if upi < 0 {
                sx[j] = now[j];
                sv[j] = drift[j];
                continue;
            }
            let up = upi as usize;
            let mut acc = v3_add(
                v3_sub(
                    v3_sub(
                        v3_scale(v3_sub(now[j], sx[j]), om2),
                        v3_scale(v3_sub(sv[j], drift[j]), damp),
                    ),
                    v3_scale(v3_sub(sv[j], sv[up]), friction),
                ),
                fall,
            );
            if k_air > 0.0 {
                let turn = if p.shear != 0 {
                    qxyzw_id()
                } else {
                    dangly_arc_xyzw(v3_sub(now[j], now[up]), v3_sub(sx[j], sx[up]))
                };
                let rel_wind = v3_sub(air[j], sv[j]);
                let un_rot = qxyzw_transform(rel_wind, qxyzw_conj(turn));
                let tens = if j < drag_diag.len() && j < drag_off.len() {
                    let v = mat4_transform_normal(un_rot, &rot_t);
                    let d = drag_diag[j];
                    let o = drag_off[j];
                    let n = Vec3F {
                        x: d.x * v.x + o.x * v.y + o.y * v.z,
                        y: o.x * v.x + d.y * v.y + o.z * v.z,
                        z: o.y * v.x + o.z * v.y + d.z * v.z,
                    };
                    mat4_transform_normal(n, &rot)
                } else {
                    un_rot
                };
                let face = qxyzw_transform(tens, turn);
                acc = v3_add(acc, v3_scale(face, k_air * v3_len(face)));
            }
            sv[j] = v3_add(sv[j], v3_scale(acc, h));
            sx[j] = v3_add(sx[j], v3_scale(sv[j], h));
            if !v3_finite(sx[j]) || !v3_finite(sv[j]) {
                sx[j] = now[j];
                sv[j] = v3_zero();
            }
        }

        // Constraints
        if pendulum {
            let cols = p.columns as usize;
            let segs = p.segments as usize;
            let cone = if strand { DANGLY_STRAND_CONE } else { p.cone };
            let limit = cos_f32(cone);
            for _ in 0..DANGLY_ITERATIONS {
                for c in 0..cols {
                    for seg in 1..=segs {
                        let (at, upi) = dangly_joint_index_and_parent(c, seg, cols, segs);
                        let up = upi as usize;
                        let rest_len = v3_len(v3_sub(joint_rest[at], joint_rest[up])) * scale;
                        let d = dangly_within_cone(v3_sub(sx[at], sx[up]), v3_sub(now[at], now[up]), limit);
                        let len = v3_len(d);
                        if len.is_finite() && len > DANGLY_TINY && rest_len > DANGLY_TINY {
                            sx[at] = v3_add(sx[up], v3_scale(d, rest_len / len));
                        }
                    }
                }
                for c in 0..cols.saturating_sub(1) {
                    for seg in 1..=segs {
                        let (a, _) = dangly_joint_index_and_parent(c, seg, cols, segs);
                        let (b, _) = dangly_joint_index_and_parent(c + 1, seg, cols, segs);
                        let rest_len = v3_len(v3_sub(joint_rest[b], joint_rest[a])) * scale;
                        let d = v3_sub(sx[b], sx[a]);
                        let len = v3_len(d);
                        if !len.is_finite() || len <= DANGLY_TINY || rest_len <= DANGLY_TINY {
                            continue;
                        }
                        let fix = v3_scale(d, (rest_len - len) / len * DANGLY_NEIGHBOUR_STRENGTH * 0.5);
                        sx[a] = v3_sub(sx[a], fix);
                        sx[b] = v3_add(sx[b], fix);
                    }
                }
                if wall_faces > 0 && wall_pairs > 0 {
                    dangly_colliders_push(
                        wall_plane, wall_e0, wall_e1, wall_e2, wall_faces,
                        wall_first, wall_count, wall_pair_face, wall_pair_clear, wall_pairs,
                        sx, &was[..nj], nj,
                    );
                }
            }
        } else if p.shear == 0 {
            let limit = cos_f32(p.cone);
            for j in 0..nj {
                let upi = joint_parent[j];
                if upi >= 0 {
                    let up = upi as usize;
                    sx[j] = v3_add(
                        sx[up],
                        dangly_within_cone(v3_sub(sx[j], sx[up]), v3_sub(now[j], now[up]), limit),
                    );
                }
            }
        }

        for j in 0..nj {
            shove[j] = v3_zero();
        }
        if strand {
            #[cfg(not(verus_keep_ghost))]
            let joints_only = if let Some(s) = sheet {
                let hangs = super::sheet::Hangs { columns: p.columns as usize, segments: p.segments as usize, turned: &rot, scale, old: &was[..nj], rest: &now[..nj] };
                let n = body_count.min(DANGLY_MAX_CAPSULES).min(body_a.len()).min(body_b.len()).min(body_r.len());
                super::sheet::keeps_out(s, &hangs, (&body_a[..n], &body_b[..n], &body_r[..n]), [step as f32 / steps as f32, frac], h, sx, &mut shove[..nj]);
                false
            } else {
                true
            };
            #[cfg(verus_keep_ghost)]
            let joints_only = true;
            if joints_only && body_count > 0 {
                dangly_body_push(body_a, body_b, body_r, body_count, sx, &now[..nj], joint_parent, nj, &mut shove[..nj]);
            }
        } else if p.shear != 0 || p.worn != 0 {
            let cage_knob = if p.cage.is_finite() { p.cage } else { 0.0 };
            for j in 0..nj {
                if joint_parent[j] < 0 {
                    continue;
                }
                let cap = cage_knob * joint_cap[j] * scale;
                if !(cap >= 0.0) || !cap.is_finite() {
                    continue;
                }
                let off = v3_sub(sx[j], now[j]);
                let len = v3_len(off);
                if len.is_finite() && len > cap && len > DANGLY_TINY {
                    sx[j] = v3_add(now[j], v3_scale(off, cap / len));
                }
            }
        }

        if h > 0.0 {
            for j in 0..nj {
                if joint_parent[j] >= 0 {
                    let raw_v = v3_scale(v3_sub(v3_sub(sx[j], was[j]), shove[j]), 1.0 / h);
                    let nv = dangly_contact_vel(raw_v, shove[j]);
                    if v3_finite(sx[j]) && v3_finite(nv) {
                        sv[j] = nv;
                    } else {
                        sx[j] = now[j];
                        sv[j] = v3_zero();
                    }
                }
            }
        } else {
            for j in 0..nj {
                if !v3_finite(sx[j]) || !v3_finite(sv[j]) {
                    sx[j] = now[j];
                    sv[j] = v3_zero();
                }
            }
        }
    }

    let mut local = [v3_zero(); DANGLY_MAX_JOINTS];
    for j in 0..nj {
        local[j] = mat4_transform_point(sx[j], &hdr.inv_world);
        if !v3_finite(local[j]) {
            local[j] = joint_rest[j];
        }
    }
    let mut quiet = true;
    let mut move_sq = 0.0f32;
    let qp2 = DANGLY_QUIET_POS * DANGLY_QUIET_POS;
    let qv2 = DANGLY_QUIET_VEL * DANGLY_QUIET_VEL;
    for j in 0..nj {
        if joint_parent[j] < 0 {
            continue;
        }
        let d = v3_len_sq(v3_sub(local[j], published[j]));
        if d > move_sq {
            move_sq = d;
        }
        let v2 = v3_len_sq(v3_sub(sv[j], drift[j]));
        quiet &= d <= qp2 && v2 <= qv2;
    }
    if quiet {
        return false;
    }
    write_bones(&local, bones_out);
    for j in 0..nj {
        published[j] = local[j];
    }
    hdr.moved = sqrt_f32(move_sq);
    true
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
fn vanilla_cap(displacement: f32, c: f32) -> f32 {
    displacement * (1.0 - c / VANILLA_CONSTRAINT_MAX)
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
fn vanilla_axis(rest: f32, p: f32, off: f32, cap: f32) -> f32 {
    if !(off <= cap) {
        rest + cap
    } else if !(-cap <= off) {
        rest - cap
    } else {
        p
    }
}

/// Fixed-timestep stock dangly solver (`VanillaDangly.Run`), guarding accumulator Inf/NaN overflow
/// while preserving exact engine excursion clamping and teleport semantics.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn vanilla_dangly_run(
    rest: &[Vec3F],
    constraints: &[f32],
    displacement: f32,
    tightness: f32,
    period: f32,
    hdr: &mut VanillaStateHeader,
    cur: &mut [Vec3F],
    prev: &mut [Vec3F],
    vel: &mut [Vec3F],
    world_pos: Vec3F,
    world_rot: QuatXyzw,
    wind: Vec3F,
    dt: f32,
    dst: &mut [Vec3F],
) -> f32 {
    let n = rest
        .len()
        .min(constraints.len())
        .min(dst.len())
        .min(cur.len())
        .min(prev.len())
        .min(vel.len());
    if n == 0 {
        return 0.0;
    }

    let rot_ok = world_rot.x.is_finite()
        && world_rot.y.is_finite()
        && world_rot.z.is_finite()
        && world_rot.w.is_finite();
    let safe_rot = if rot_ok { world_rot } else { qxyzw_id() };
    let safe_wind = if v3_finite(wind) { wind } else { v3_zero() };
    let safe_disp = if displacement.is_finite() && displacement > 0.0 { displacement } else { 0.0 };
    let safe_tight = if tightness.is_finite() { tightness } else { 0.0 };
    let safe_period = if period.is_finite() { period } else { 0.0 };

    if hdr.seeded == 0 {
        for i in 0..n {
            cur[i] = rest[i];
            prev[i] = rest[i];
            vel[i] = v3_zero();
        }
        hdr.prev_pos = if v3_finite(world_pos) { world_pos } else { v3_zero() };
        hdr.prev_rot = safe_rot;
        hdr.acc = 0.0;
        hdr.seeded = 1;
    }

    let tele_dist = v3_len(v3_sub(world_pos, hdr.prev_pos));
    if !v3_finite(world_pos) || !rot_ok || !tele_dist.is_finite() || tele_dist > VANILLA_TELEPORT_DIST {
        for i in 0..n {
            cur[i] = rest[i];
            prev[i] = rest[i];
            if !v3_finite(vel[i]) {
                vel[i] = v3_zero();
            }
            dst[i] = rest[i];
        }
        hdr.prev_pos = if v3_finite(world_pos) { world_pos } else { v3_zero() };
        hdr.prev_rot = safe_rot;
        hdr.acc = 0.0;
        return f32::INFINITY;
    }

    let prev_rot_ok = hdr.prev_rot.x.is_finite()
        && hdr.prev_rot.y.is_finite()
        && hdr.prev_rot.z.is_finite()
        && hdr.prev_rot.w.is_finite();
    if !prev_rot_ok {
        hdr.prev_rot = safe_rot;
    }
    for i in 0..n {
        if !v3_finite(cur[i]) {
            cur[i] = rest[i];
        }
        if !v3_finite(prev[i]) {
            prev[i] = rest[i];
        }
        if !v3_finite(vel[i]) {
            vel[i] = v3_zero();
        }
        if !v3_finite(dst[i]) {
            dst[i] = rest[i];
        }
    }

    if !hdr.acc.is_finite() || hdr.acc < 0.0 {
        hdr.acc = 0.0;
    }
    let steps: usize;
    if dt.is_finite() && dt > 0.0 {
        let added = hdr.acc + dt;
        let max_span = (VANILLA_MAX_STEPS as f32) * VANILLA_STEP_DT;
        if !added.is_finite() || added >= max_span {
            // Exact cap to VANILLA_MAX_STEPS without 1-ULP loop under-stepping.
            steps = VANILLA_MAX_STEPS;
            hdr.acc = if added.is_finite() {
                let q = floor_f32(added / VANILLA_STEP_DT);
                clamp_f32(added - q * VANILLA_STEP_DT, 0.0, VANILLA_STEP_DT)
            } else {
                0.0
            };
        } else {
            hdr.acc = added;
            let mut raw_steps = 0i32;
            while hdr.acc >= VANILLA_STEP_DT && raw_steps < VANILLA_MAX_STEPS as i32 {
                hdr.acc -= VANILLA_STEP_DT;
                raw_steps += 1;
            }
            steps = vanilla_step_count(raw_steps);
        }
    } else {
        let mut raw_steps = 0i32;
        while hdr.acc >= VANILLA_STEP_DT && raw_steps < VANILLA_MAX_STEPS as i32 {
            hdr.acc -= VANILLA_STEP_DT;
            raw_steps += 1;
        }
        steps = vanilla_step_count(raw_steps);
    }
    if hdr.acc >= VANILLA_STEP_DT || !hdr.acc.is_finite() || hdr.acc < 0.0 {
        let q = if hdr.acc.is_finite() && hdr.acc > 0.0 {
            floor_f32(hdr.acc / VANILLA_STEP_DT)
        } else {
            0.0
        };
        hdr.acc = if hdr.acc.is_finite() && hdr.acc > 0.0 {
            clamp_f32(hdr.acc - q * VANILLA_STEP_DT, 0.0, VANILLA_STEP_DT)
        } else {
            0.0
        };
    }

    let mut from_pos = hdr.prev_pos;
    let mut from_rot = hdr.prev_rot;
    for k in 0..steps {
        let frac = ((k + 1) as f32) / (steps as f32);
        let to_pos = v3_lerp(hdr.prev_pos, world_pos, frac);
        let to_rot = qxyzw_slerp(hdr.prev_rot, safe_rot, frac);
        for i in 0..n {
            prev[i] = cur[i];
        }
        let inv = qxyzw_conj(to_rot);
        let d = qxyzw_mul(inv, from_rot);
        let t_local = qxyzw_transform(v3_sub(from_pos, to_pos), qxyzw_conj(from_rot));
        let wind20 = v3_scale(qxyzw_transform(safe_wind, inv), VANILLA_WIND_SCALE);
        let spring = VANILLA_STIFFNESS_GAIN * safe_tight * VANILLA_STEP_DT;
        let damp = VANILLA_DAMPING_GAIN * safe_period * VANILLA_STEP_DT;

        for i in 0..n {
            let c = constraints[i];
            if !(c > 0.0) || !c.is_finite() {
                continue;
            }
            let r = rest[i];
            let mut p = qxyzw_transform(v3_add(cur[i], t_local), d);
            let mut v = qxyzw_transform(vel[i], d);
            v = v3_sub(v3_add(v, v3_scale(v3_sub(r, p), c * spring)), v3_scale(v, damp));
            if !v3_finite(v) {
                vel[i] = v3_zero();
                cur[i] = r;
                continue;
            }
            vel[i] = v;
            p = v3_add(p, v3_scale(v, VANILLA_STEP_DT));
            let cap = vanilla_cap(safe_disp, c);
            p = v3_add(p, v3_scale(wind20, cap));

            let off = v3_sub(p, r);
            let blown = !v3_finite(p)
                || off.x < -VANILLA_BLOWN
                || off.y < -VANILLA_BLOWN
                || off.z < -VANILLA_BLOWN
                || off.x > VANILLA_BLOWN
                || off.y > VANILLA_BLOWN
                || off.z > VANILLA_BLOWN;
            cur[i] = if blown {
                vel[i] = v3_zero();
                r
            } else {
                Vec3F {
                    x: vanilla_axis(r.x, p.x, off.x, cap),
                    y: vanilla_axis(r.y, p.y, off.y, cap),
                    z: vanilla_axis(r.z, p.z, off.z, cap),
                }
            };
        }
        from_pos = to_pos;
        from_rot = to_rot;
    }

    if steps > 0 {
        hdr.prev_pos = world_pos;
        hdr.prev_rot = safe_rot;
    }

    let alpha = clamp_f32(hdr.acc / VANILLA_STEP_DT, 0.0, 1.0);
    let mut max_sq = 0.0f32;
    for i in 0..n {
        let p = v3_lerp(prev[i], cur[i], alpha);
        let moved = v3_len_sq(v3_sub(p, dst[i]));
        if moved > max_sq {
            max_sq = moved;
        }
        dst[i] = p;
    }
    sqrt_f32(max_sq)
}
