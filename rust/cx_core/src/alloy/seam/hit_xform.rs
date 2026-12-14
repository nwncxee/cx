//! Period clock, `SeamHit` capacity & bitset bounds, and pure float math, hashing, and bounds
//! validation for `SeamHit` and `VisualXform`.

use crate::math::quat_transform;

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

use super::types::*;

// ===========================================================================
// 4. Period Clock & SeamHit Capacity / Bitset Bounds (Verus-verified)
// ===========================================================================

/// Step a periodic frame counter (`SeamService.Period`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        period > 0,
    ensures
        r.0 < period,
        (frames < period - 1) ==> (!r.1 && r.0 == frames + 1),
        (frames >= period - 1) ==> (r.1 && r.0 == 0),
))]
pub const fn period_tick(frames: u32, period: u32) -> (u32, bool) {
    if frames >= period - 1 {
        (0, true)
    } else {
        (frames + 1, false)
    }
}

/// Overflow-free power-of-two capacity growth for `SeamHit.SetIgnore`, capped at `HIT_IGNORE_MAX_CAP`.
/// Returns `0` when `need > HIT_IGNORE_MAX_CAP` (refuses corrupted native counts instead of hanging).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        need > HIT_IGNORE_MAX_CAP ==> r == 0,
        (need > 0 && need <= HIT_IGNORE_MAX_CAP) ==> (need <= r && r <= HIT_IGNORE_MAX_CAP),
        need == 0 ==> r == current_cap,
))]
pub fn next_ignore_cap(current_cap: usize, need: usize) -> usize {
    if need == 0 {
        return current_cap;
    }
    if need > HIT_IGNORE_MAX_CAP {
        return 0;
    }
    let mut cap: usize = if current_cap < 64 {
        64
    } else if current_cap > HIT_IGNORE_MAX_CAP {
        HIT_IGNORE_MAX_CAP
    } else {
        current_cap
    };
    while cap < need {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                64 <= cap,
                cap <= HIT_IGNORE_MAX_CAP,
                need <= HIT_IGNORE_MAX_CAP,
            ]);
            verus_builtin::decreases(HIT_IGNORE_MAX_CAP - cap);
        });
        if cap >= HIT_IGNORE_MAX_CAP / 2 {
            cap = HIT_IGNORE_MAX_CAP;
        } else {
            cap = cap * 2;
        }
    }
    cap
}

/// Bounds-checked bit coordinates into `SeamHit`'s per-object ignore bitset.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.valid == 0 || r.valid == 1,
        r.valid == 1 ==> (obj_index >= 0 && (r.word as usize) < bitset_words),
        obj_index < 0 ==> r.valid == 0,
))]
pub const fn hit_ignore_bit_coords(obj_index: i32, bitset_words: usize) -> HitIgnoreBitCoords {
    if obj_index < 0 {
        return HitIgnoreBitCoords {
            mask: 0,
            word: 0,
            valid: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
        };
    }
    let idx = obj_index as usize;
    let word = idx / 64;
    let bit = (idx % 64) as u32;
    if word >= bitset_words || word > (u32::MAX as usize) {
        return HitIgnoreBitCoords {
            mask: 0,
            word: 0,
            valid: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
        };
    }
    HitIgnoreBitCoords {
        mask: 1u64 << bit,
        word: word as u32,
        valid: 1,
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
    }
}

/// Whether `SeamHit` may consult/populate its outermost-cast memo (`depth == 0 && eff_ignore <= 512`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (depth == 0 && eff_ignore <= HIT_MEMO_MAX_IGNORE),
))]
pub const fn hit_memo_can_use(depth: usize, eff_ignore: usize) -> bool {
    depth == 0 && eff_ignore <= HIT_MEMO_MAX_IGNORE
}

/// Advance the round-robin memo cursor into `0..HIT_MEMO_SLOTS`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r < HIT_MEMO_SLOTS,
))]
pub const fn hit_memo_next_slot(cur: usize) -> usize {
    ((cur % HIT_MEMO_SLOTS) + 1) % HIT_MEMO_SLOTS
}

/// Overflow-free memo ignore-buffer capacity (`SeamHit.SaveMemo`), bounded to `HIT_MEMO_MAX_IGNORE`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <= HIT_MEMO_MAX_IGNORE,
        eff_ignore <= HIT_MEMO_MAX_IGNORE ==> r >= eff_ignore,
        r >= 64,
))]
pub const fn hit_memo_buf_cap(cur_len: usize, eff_ignore: usize) -> usize {
    if eff_ignore >= HIT_MEMO_MAX_IGNORE {
        return HIT_MEMO_MAX_IGNORE;
    }
    let doubled = if cur_len >= HIT_MEMO_MAX_IGNORE / 2 {
        HIT_MEMO_MAX_IGNORE
    } else {
        cur_len * 2
    };
    let mut cap = if eff_ignore > doubled { eff_ignore } else { doubled };
    if cap < 64 {
        cap = 64;
    }
    if cap > HIT_MEMO_MAX_IGNORE {
        HIT_MEMO_MAX_IGNORE
    } else {
        cap
    }
}

// ===========================================================================
// 5. Pure Float Math, Hashing & Bounds Validation (`SeamHit` / `VisualXform`)
// ===========================================================================

/// FNV-1a 64-bit hash over an array of native ignore-list pointers (`SeamHit.HashIgnore`).
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn hit_ignore_hash(ptrs: &[u64]) -> u64 {
    if ptrs.is_empty() {
        return 0;
    }
    let mut h: u64 = 14695981039346656037;
    for &p in ptrs {
        h ^= p;
        h = h.wrapping_mul(1099511628211);
    }
    h
}

/// True iff all three components of a `Vector3` are finite (neither NaN nor ±Inf).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn is_finite_vec3(v: [f32; 3]) -> bool {
    v[0].is_finite() && v[1].is_finite() && v[2].is_finite()
}

/// True iff all four components of a `Quaternion` are finite.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn is_finite_quat(q: [f32; 4]) -> bool {
    q[0].is_finite() && q[1].is_finite() && q[2].is_finite() && q[3].is_finite()
}

/// True iff both ray endpoints are finite (`SeamHit.Cast`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn hit_ray_is_valid(from: [f32; 3], to: [f32; 3]) -> bool {
    is_finite_vec3(from) && is_finite_vec3(to)
}

/// True iff an AABB `[bmin, bmax]` is non-finite, inverted (`bmax < bmin`), or zero-volume/collapsed.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn aabb_is_degenerate(bmin: [f32; 3], bmax: [f32; 3]) -> bool {
    if !is_finite_vec3(bmin) || !is_finite_vec3(bmax) {
        return true;
    }
    let dx = bmax[0] - bmin[0];
    let dy = bmax[1] - bmin[1];
    let dz = bmax[2] - bmin[2];
    if !dx.is_finite() || !dy.is_finite() || !dz.is_finite() {
        return true;
    }
    dx <= 0.0 || dy <= 0.0 || dz <= 0.0
}

/// Surface area `2 * (dx*dy + dy*dz + dz*dx)` of an AABB, returning `0.0` for non-finite or inverted boxes
/// (`SeamService.cs` `SeamBridge.PartArea` — guards against NaN/negative area).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn aabb_surface_area(bmin: [f32; 3], bmax: [f32; 3]) -> f32 {
    if !is_finite_vec3(bmin) || !is_finite_vec3(bmax) {
        return 0.0;
    }
    let dx = bmax[0] - bmin[0];
    let dy = bmax[1] - bmin[1];
    let dz = bmax[2] - bmin[2];
    if !dx.is_finite() || !dy.is_finite() || !dz.is_finite() || dx < 0.0 || dy < 0.0 || dz < 0.0 {
        return 0.0;
    }
    let area = 2.0 * (dx * dy + dy * dz + dz * dx);
    if area.is_finite() && area >= 0.0 { area } else { 0.0 }
}

/// Sanitize a visual-transform scale or animation-speed sample: non-finite values fall back to `1.0`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn visual_xform_sanitize_scale(raw: f32) -> f32 {
    if raw.is_finite() { raw } else { 1.0 }
}

/// Sanitize visual-transform rotation angles `(x, y, z)`: non-finite values zero out so `NaN != 0`
/// cannot spuriously trigger rotation.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn visual_xform_angles(x: f32, y: f32, z: f32) -> VisualAnglesResult {
    let rx = if x.is_finite() { x } else { 0.0 };
    let ry = if y.is_finite() { y } else { 0.0 };
    let rz = if z.is_finite() { z } else { 0.0 };
    let nz = rx != 0.0 || ry != 0.0 || rz != 0.0;
    VisualAnglesResult {
        x: rx,
        y: ry,
        z: rz,
        non_zero: u8::from(nz),
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
    }
}

/// Single-pass visual-transform adjustment matching `VisualXform.Adjust` with finite guards:
/// - `lerped9` / `target9`: channels `[ScaleX, ScaleY, ScaleZ, RotateX, RotateY, RotateZ, TranslateX, TranslateY, TranslateZ]`.
/// - `lerping`: true iff any finite channel has `lerped9[i] != target9[i]` (immune to `NaN != NaN` stuck-lerp).
/// - `pos`: adds `quat_transform(rot_xyzw, translate)` when translate is non-zero and inputs are finite.
/// - `rot_angles` + `has_rot`: finite-guarded angles for `YawPitchRoll` on the caller side.
/// - `scale`: `scale * sanitized_scale_x` (guarded finite).
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn visual_xform_adjust_step(
    pos: [f32; 3],
    rot_xyzw: [f32; 4],
    scale: f32,
    lerped9: &[f32; VISUAL_XFORM_ADJUST_CHANNELS],
    target9: &[f32; VISUAL_XFORM_ADJUST_CHANNELS],
) -> VisualXformAdjustResult {
    let mut lerping = false;
    let mut i = 0;
    while i < VISUAL_XFORM_ADJUST_CHANNELS {
        let a = lerped9[i];
        let b = target9[i];
        if a.is_finite() && b.is_finite() && a != b {
            lerping = true;
            break;
        }
        i += 1;
    }

    let tx = if lerped9[6].is_finite() { lerped9[6] } else { 0.0 };
    let ty = if lerped9[7].is_finite() { lerped9[7] } else { 0.0 };
    let tz = if lerped9[8].is_finite() { lerped9[8] } else { 0.0 };

    let mut out_pos = pos;
    if (tx != 0.0 || ty != 0.0 || tz != 0.0) && is_finite_vec3(pos) && is_finite_quat(rot_xyzw) {
        let d = quat_transform(rot_xyzw, [tx, ty, tz]);
        if is_finite_vec3(d) {
            let np = [pos[0] + d[0], pos[1] + d[1], pos[2] + d[2]];
            if is_finite_vec3(np) {
                out_pos = np;
            }
        }
    }

    let ang = visual_xform_angles(lerped9[3], lerped9[4], lerped9[5]);
    let sx = visual_xform_sanitize_scale(lerped9[0]);
    let scaled = if scale.is_finite() { scale * sx } else { scale };
    let out_scale = if scaled.is_finite() { scaled } else { scale };

    VisualXformAdjustResult {
        pos_x: out_pos[0],
        pos_y: out_pos[1],
        pos_z: out_pos[2],
        scale: out_scale,
        rot_x: ang.x,
        rot_y: ang.y,
        rot_z: ang.z,
        has_rot: ang.non_zero,
        lerping: u8::from(lerping),
        _pad0: 0,
        _pad1: 0,
    }
}
