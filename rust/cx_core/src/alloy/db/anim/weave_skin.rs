//! Verus-verified skin palette slot/tail bounds, bone-map inversion, boundary-stitch pair and cell keys and packing, and
//! NaN/Inf-safe weave geometry math (`alloy::db::skins`, `DbAnim.Stitch.cs`).

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

use crate::alloy::sims::{Mat4F, Vec3F, Vec4F};
use crate::math::{abs_f32, acos_f32, clamp_f32, floor_f32, sqrt_f32};

use super::types::*;

// ===========================================================================
// Verus-Verified Skin Palette, Bone Map & Stitch Logic
// ===========================================================================

/// Overflow-safe bone-map slot count (`max(map) + 1`, or `0` if empty/all negative).
/// Fixes C# signed overflow when a corrupt map entry equals `i32::MAX`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(count =>
    ensures
        count >= 0,
        map@.len() == 0 ==> count == 0,
        forall|i: int| 0 <= i < map@.len() ==> (map@[i] < i32::MAX ==> map@[i] < count),
))]
pub fn skin_slot_count(map: &[i32]) -> i32 {
    let n = map.len();
    let mut max_val: i32 = -1;
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n == map@.len(),
                -1 <= max_val && max_val < i32::MAX,
                i == 0 ==> max_val == -1,
                forall|k: int| 0 <= k < i as int ==> map@[k] <= max_val,
            ]);
            verus_builtin::decreases(n - i);
        });
        let v = map[i];
        if v == i32::MAX {
            return i32::MAX;
        }
        if v > max_val {
            max_val = v;
        }
        i += 1;
    }
    max_val + 1
}

/// Compute whether `FillBonePalette` must zero/identity-fill `[limit, ANIM_BONE_COUNT)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(plan =>
    requires
        limit <= ANIM_BONE_COUNT as u32,
    ensures
        plan.fill_tail <= 1u8,
        plan.fill_start == limit,
        plan.fill_start + plan.fill_count == ANIM_BONE_COUNT as u32,
        limit == ANIM_BONE_COUNT as u32 ==> plan.fill_tail == 0u8,
        plan.next_tail_limit <= ANIM_BONE_COUNT as u32,
))]
pub const fn skin_palette_tail_plan(
    limit: u32,
    slot: i32,
    fresh_slot: bool,
    tail_slot: i32,
    tail_limit: u32,
) -> SkinTailPlan {
    let rem = (ANIM_BONE_COUNT as u32) - limit;
    let clamped_prev = if tail_limit <= ANIM_BONE_COUNT as u32 {
        tail_limit
    } else {
        ANIM_BONE_COUNT as u32
    };
    if slot < 0 {
        return SkinTailPlan {
            fill_tail: if rem > 0 { 1 } else { 0 },
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
            fill_start: limit,
            fill_count: rem,
            next_tail_slot: tail_slot,
            next_tail_limit: clamped_prev,
        };
    }
    if fresh_slot || tail_slot != slot || limit < clamped_prev {
        SkinTailPlan {
            fill_tail: if rem > 0 { 1 } else { 0 },
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
            fill_start: limit,
            fill_count: rem,
            next_tail_slot: slot,
            next_tail_limit: limit,
        }
    } else if limit > clamped_prev {
        SkinTailPlan {
            fill_tail: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
            fill_start: limit,
            fill_count: rem,
            next_tail_slot: tail_slot,
            next_tail_limit: limit,
        }
    } else {
        SkinTailPlan {
            fill_tail: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
            fill_start: limit,
            fill_count: rem,
            next_tail_slot: tail_slot,
            next_tail_limit: clamped_prev,
        }
    }
}

/// Invert a compiled binary bone map `node -> slot` into `slot -> first node`.
/// Proves every assigned entry is in bounds of `map`, matches its slot, and is the FIRST node naming that slot.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    requires
        map.len() <= i32::MAX as usize,
    ensures
        final(out)@.len() == old(out)@.len(),
        forall|s: int| 0 <= s < final(out)@.len() ==> (
            final(out)@[s] == -1
                || (0 <= final(out)@[s]
                    && (final(out)@[s] as int) < map@.len()
                    && map@[final(out)@[s] as int] == s)
        ),
        forall|s: int, k: int| 0 <= s < final(out)@.len() && 0 <= k < map@.len() && #[trigger] map@[k] == s
            ==> 0 <= #[trigger] final(out)@[s] <= k,
))]
pub fn skin_build_slot_nodes(map: &[i32], out: &mut [i32]) {
    let slots = out.len();
    let mut s: usize = 0;
    while s < slots {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                s <= slots,
                slots == out@.len(),
                forall|k: int| 0 <= k < s as int ==> out@[k] == -1,
            ]);
            verus_builtin::decreases(slots - s);
        });
        out[s] = -1;
        s += 1;
    }
    let m_len = map.len();
    let mut n: usize = 0;
    while n < m_len {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                n <= m_len,
                m_len == map@.len(),
                m_len <= i32::MAX as usize,
                slots == out@.len(),
                forall|k: int| 0 <= k < slots as int ==> (
                    out@[k] == -1
                        || (0 <= out@[k]
                            && (out@[k] as int) < n as int
                            && map@[out@[k] as int] == k)
                ),
                forall|s: int, k: int| 0 <= s < slots as int && 0 <= k < n as int && #[trigger] map@[k] == s
                    ==> 0 <= #[trigger] out@[s] <= k,
            ]);
            verus_builtin::decreases(m_len - n);
        });
        let slot = map[n];
        if slot >= 0 {
            let su = slot as usize;
            if su < slots && out[su] < 0 {
                out[su] = n as i32;
            }
        }
        n += 1;
    }
}

/// Where a pair of sewn pieces is noted, in whatever order the two are named: a row by the lower and a bit in it by the higher.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(at =>
    requires
        a < ANIM_MAX_STITCH_PARTS,
        b < ANIM_MAX_STITCH_PARTS,
    ensures
        at.0 == (if a < b { a } else { b }),
        at.1 == 1u32 << ((if a < b { b } else { a }) as u32),
        at.1 != 0u32,
))]
pub const fn stitch_pair_bit(a: usize, b: usize) -> (usize, u32) {
    let (lo, hi) = if a < b { (a, b as u32) } else { (b, a as u32) };
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((1u32 << hi) != 0u32) by (bit_vector)
            requires hi < 32u32;
    }
    (lo, 1 << hi)
}

#[cfg(verus_keep_ghost)]
verus! {
    /// A pair is noted in one place, and no other pair is noted there.
    pub fn prove_stitch_pairs_are_told_apart(a: usize, b: usize, c: usize, d: usize)
        requires
            a < ANIM_MAX_STITCH_PARTS,
            b < ANIM_MAX_STITCH_PARTS,
            c < ANIM_MAX_STITCH_PARTS,
            d < ANIM_MAX_STITCH_PARTS,
    {
        let ab = stitch_pair_bit(a, b);
        let ba = stitch_pair_bit(b, a);
        assert(ab == ba);
        let cd = stitch_pair_bit(c, d);
        let ghost x: u32 = (if a < b { b } else { a }) as u32;
        let ghost y: u32 = (if c < d { d } else { c }) as u32;
        assert((1u32 << x) == (1u32 << y) ==> x == y) by (bit_vector)
            requires x < 32u32, y < 32u32;
        assert(ab == cd ==> (a == c && b == d) || (a == d && b == c));
    }
}

/// Pack three signed integer cell coordinates into a 63-bit key (21 bits per axis).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(key =>
    ensures
        key >= 0,
        ((key >> 42) & 0x1F_FFFFi64) == ((ix as i64) & 0x1F_FFFFi64),
        ((key >> 21) & 0x1F_FFFFi64) == ((iy as i64) & 0x1F_FFFFi64),
        (key & 0x1F_FFFFi64) == ((iz as i64) & 0x1F_FFFFi64),
))]
pub fn stitch_cell_key_i64(ix: i32, iy: i32, iz: i32) -> i64 {
    let ix64 = ix as i64;
    let iy64 = iy as i64;
    let iz64 = iz as i64;
    let x = ix64 & 0x1F_FFFFi64;
    let y = iy64 & 0x1F_FFFFi64;
    let z = iz64 & 0x1F_FFFFi64;
    let key = (x << 42i64) | (y << 21i64) | z;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(
            key >= 0i64
                && ((key >> 42i64) & 0x1F_FFFFi64) == x
                && ((key >> 21i64) & 0x1F_FFFFi64) == y
                && (key & 0x1F_FFFFi64) == z
        ) by (bit_vector)
            requires
                x == (ix64 & 0x1F_FFFFi64),
                y == (iy64 & 0x1F_FFFFi64),
                z == (iz64 & 0x1F_FFFFi64),
                key == ((x << 42i64) | (y << 21i64) | z);
    }
    key
}

/// Pack per-vertex 4-slot `u16` bone indices into `u32` byte-packed words,
/// clamping any out-of-palette index (`>= ANIM_BONE_COUNT`) to `0` so GPU vertex reads stay in `[0, 64)`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    requires
        out_packed.len() <= u32::MAX as usize,
        indices.len() / 4 <= u32::MAX as usize,
    ensures
        final(out_packed)@.len() == old(out_packed)@.len(),
        (res.written as usize) <= old(out_packed).len(),
        (res.written as usize) * 4 <= indices.len(),
        forall|i: int| 0 <= i < res.written as int ==> (
            (final(out_packed)@[i] & 0xFFu32) < ANIM_BONE_COUNT as u32
                && ((final(out_packed)@[i] >> 8u32) & 0xFFu32) < ANIM_BONE_COUNT as u32
                && ((final(out_packed)@[i] >> 16u32) & 0xFFu32) < ANIM_BONE_COUNT as u32
                && ((final(out_packed)@[i] >> 24u32) & 0xFFu32) < ANIM_BONE_COUNT as u32
        ),
))]
pub fn stitch_pack_bone_indices(indices: &[u16], out_packed: &mut [u32]) -> StitchPackResult {
    let n_in = indices.len();
    let n_out = out_packed.len();
    let nv_in = n_in / 4;
    let nv = if nv_in < n_out { nv_in } else { n_out };
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((nv as int) * 4 <= n_in as int) by (nonlinear_arith)
            requires
                nv <= nv_in,
                nv_in == n_in / 4;
    }
    let mut clamped: u32 = 0;
    let mut i: usize = 0;
    while i < nv {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= nv,
                n_in == indices@.len(),
                n_out == out_packed@.len(),
                n_out == old(out_packed)@.len(),
                nv <= n_out,
                (nv as int) * 4 <= n_in as int,
                nv <= u32::MAX as usize,
                forall|k: int| 0 <= k < i as int ==> (
                    (out_packed@[k] & 0xFFu32) < 64u32
                        && ((out_packed@[k] >> 8u32) & 0xFFu32) < 64u32
                        && ((out_packed@[k] >> 16u32) & 0xFFu32) < 64u32
                        && ((out_packed@[k] >> 24u32) & 0xFFu32) < 64u32
                ),
            ]);
            verus_builtin::decreases(nv - i);
        });
        #[cfg(verus_keep_ghost)]
        proof! {
            assert((i as int) * 4 + 3 < n_in as int);
        }
        let base = i * 4;
        let r0 = indices[base];
        let r1 = indices[base + 1];
        let r2 = indices[base + 2];
        let r3 = indices[base + 3];
        let b0: u32 = if (r0 as usize) < ANIM_BONE_COUNT { r0 as u32 } else { if clamped < u32::MAX { clamped += 1; } 0 };
        let b1: u32 = if (r1 as usize) < ANIM_BONE_COUNT { r1 as u32 } else { if clamped < u32::MAX { clamped += 1; } 0 };
        let b2: u32 = if (r2 as usize) < ANIM_BONE_COUNT { r2 as u32 } else { if clamped < u32::MAX { clamped += 1; } 0 };
        let b3: u32 = if (r3 as usize) < ANIM_BONE_COUNT { r3 as u32 } else { if clamped < u32::MAX { clamped += 1; } 0 };
        let word = b0 | (b1 << 8) | (b2 << 16) | (b3 << 24);
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(
                (word & 0xFFu32) < 64u32
                    && ((word >> 8u32) & 0xFFu32) < 64u32
                    && ((word >> 16u32) & 0xFFu32) < 64u32
                    && ((word >> 24u32) & 0xFFu32) < 64u32
            ) by (bit_vector)
                requires b0 < 64u32, b1 < 64u32, b2 < 64u32, b3 < 64u32,
                    word == (b0 | (b1 << 8u32) | (b2 << 16u32) | (b3 << 24u32));
        }
        out_packed[i] = word;
        i += 1;
    }
    StitchPackResult {
        written: nv as u32,
        clamped_indices: clamped,
    }
}

// ===========================================================================
// NaN/Inf-Safe Float & Hash Kernels (`verifier::external`)
// ===========================================================================

/// NaN/Inf-safe rest-pose spatial cell key.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn stitch_cell_key_f32(pos: Vec3F, dx: f32, dy: f32, dz: f32) -> i64 {
    let quant = |p: f32, d: f32| -> i32 {
        let sum = p + d;
        if !sum.is_finite() {
            return 0;
        }
        let q = floor_f32(sum / STITCH_CELL);
        if !q.is_finite() {
            return 0;
        }
        if q < (i32::MIN as f32) {
            i32::MIN
        } else if q > 2_147_483_520.0f32 {
            i32::MAX
        } else {
            q as i32
        }
    };
    stitch_cell_key_i64(quant(pos.x, dx), quant(pos.y, dy), quant(pos.z, dz))
}

/// Affine 12-element L1 bind-matrix equality within `WEAVE_MATRIX_NEAR_EPS (1e-5)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn weave_matrix_near(a: &Mat4F, b: &Mat4F) -> bool {
    let idx = [0usize, 1, 2, 4, 5, 6, 8, 9, 10, 12, 13, 14];
    let mut sum = 0.0f32;
    let mut i = 0;
    while i < 12 {
        let k = idx[i];
        let va = a.m[k];
        let vb = b.m[k];
        if !va.is_finite() || !vb.is_finite() {
            return false;
        }
        sum += abs_f32(va - vb);
        i += 1;
    }
    sum < WEAVE_MATRIX_NEAR_EPS
}

/// Evaluate whether a smoothed normal differs meaningfully from the authored normal.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn weave_normal_changed(nv: Vec3F, n_avg: Vec3F) -> WeaveNormalOut {
    if !nv.x.is_finite()
        || !nv.y.is_finite()
        || !nv.z.is_finite()
        || !n_avg.x.is_finite()
        || !n_avg.y.is_finite()
        || !n_avg.z.is_finite()
    {
        return WeaveNormalOut::default();
    }
    if (nv.x == 0.0 && nv.y == 0.0 && nv.z == 0.0)
        || (n_avg.x == 0.0 && n_avg.y == 0.0 && n_avg.z == 0.0)
    {
        return WeaveNormalOut::default();
    }
    let dot = nv.x * n_avg.x + nv.y * n_avg.y + nv.z * n_avg.z;
    if !(dot < WEAVE_NORMAL_SAME_COS) {
        return WeaveNormalOut::default();
    }
    let ang = acos_f32(clamp_f32(dot, -1.0, 1.0));
    let over = if ang > WEAVE_DEGREE_RAD { 1 } else { 0 };
    WeaveNormalOut {
        changed: 1,
        over_one_deg: over,
        _pad: [0; 2],
        angle_deg: ang / WEAVE_DEGREE_RAD,
    }
}

/// Re-orthogonalize an authored tangent against a smoothed local normal.
/// Returns `w == 0` when degenerate or non-finite.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn weave_reortho_tangent(n_local: Vec3F, t_auth: Vec4F) -> Vec4F {
    if !n_local.x.is_finite()
        || !n_local.y.is_finite()
        || !n_local.z.is_finite()
        || !t_auth.x.is_finite()
        || !t_auth.y.is_finite()
        || !t_auth.z.is_finite()
        || !t_auth.w.is_finite()
        || t_auth.w == 0.0
    {
        return Vec4F::default();
    }
    let d = n_local.x * t_auth.x + n_local.y * t_auth.y + n_local.z * t_auth.z;
    let ox = t_auth.x - n_local.x * d;
    let oy = t_auth.y - n_local.y * d;
    let oz = t_auth.z - n_local.z * d;
    let len = sqrt_f32(ox * ox + oy * oy + oz * oz);
    if !(len > 1e-12) || !len.is_finite() {
        return Vec4F::default();
    }
    Vec4F {
        x: ox / len,
        y: oy / len,
        z: oz / len,
        w: if t_auth.w < 0.0 { -1.0 } else { 1.0 },
    }
}

/// Store a 4x4 affine bone matrix into `GLRender::m_bones` column-major affine form.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn skin_store_affine(w: &Mat4F) -> Mat4F {
    Mat4F {
        m: [
            w.m[0], w.m[1], w.m[2], 0.0,
            w.m[4], w.m[5], w.m[6], 0.0,
            w.m[8], w.m[9], w.m[10], 0.0,
            w.m[12], w.m[13], w.m[14], 1.0,
        ],
    }
}
