//! Behavior & Anim (`Alloy/Behavior/BehaviorMath`, `BehaviorSolvers`, `Alloy/Anim/AnimKeys`,
//! `AnimHierarchy`): Verus-verified sorted keyframe binary search, morph frame selection, bounded
//! cycle-free hierarchy traversal, viewport span clamping, and exact-parity quaternion/solver math.

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

use crate::math::{abs_f32, acos_f32, atan2_f32, cos_f32, max_f32, min_f32, sin_f32, sqrt_f32};
use crate::services::sound::exp_f64;

use super::dangly::v3_cross;
use super::types::*;

// ===========================================================================
// Anim & Behavior (Verus-verified binary search, morph frames, hierarchy)
// ===========================================================================

/// Verus-verified lower-bound binary search over a sorted `i64` key array.
/// Returns the smallest index `idx` in `0..=keys.len()` with `keys[idx] >= target`
/// (or `keys.len()` if all keys are `< target`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(idx =>
    requires
        spec_sorted_i64(keys@),
    ensures
        idx <= keys.len(),
        forall|k: int| 0 <= k < idx as int ==> keys@[k] < target,
        idx < keys.len() ==> keys@[idx as int] >= target,
))]
pub fn anim_lower_bound_i64(keys: &[i64], target: i64) -> usize {
    let n = keys.len();
    let mut lo: usize = 0;
    let mut hi: usize = n;
    while lo < hi {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                lo <= hi,
                hi <= n,
                n == keys.len(),
                spec_sorted_i64(keys@),
                forall|k: int| 0 <= k < lo as int ==> keys@[k] < target,
                forall|k: int| hi as int <= k < n as int ==> keys@[k] >= target,
            ]);
            verus_builtin::decreases(hi - lo);
        });
        let mid = lo + (hi - lo) / 2;
        if keys[mid] < target {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    lo
}

/// Verus-verified `AnimHierarchy.Frames`: shared morph-frame selection for position (`vf`) and UV (`tf`) pools.
/// Fixes negative `vf`/`tf` and `tf == 0` underflow (`uvFrame = -1` in C#) while matching every
/// engine parity row in `AnimMathCheck.MorphFrames`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.lerp_pos <= 1u8,
        r.lerp_uv <= 1u8,
        vf > 0 ==> (0 <= r.pos_frame && r.pos_frame < vf),
        vf > 0 ==> ((r.lerp_pos == 1u8) <==> (frame >= 0 && frame < vf - 1)),
        vf <= 0 ==> (r.pos_frame == frame && r.lerp_pos == 0u8),
        tf > 0 ==> (0 <= r.uv_frame && r.uv_frame < tf),
        tf > 0 ==> (r.lerp_uv == 1u8 ==> r.uv_frame + 1 < tf),
        tf <= 0 ==> (r.uv_frame == 0 && r.lerp_uv == 0u8),
))]
pub const fn anim_morph_frames(frame: i32, vf: i32, tf: i32) -> MorphFrameResult {
    let mut pos_frame = frame;
    let mut lerp_pos: u8 = 0;
    if vf > 0 {
        if pos_frame < 0 {
            pos_frame = 0;
        } else if pos_frame < vf - 1 {
            lerp_pos = 1;
        } else if pos_frame >= vf {
            pos_frame = vf - 1;
        }
    }
    if tf <= 0 {
        return MorphFrameResult {
            pos_frame,
            uv_frame: 0,
            lerp_pos,
            lerp_uv: 0,
            _pad: [0; 2],
        };
    }
    let uf = if pos_frame < 0 { 0 } else { pos_frame };
    let lerp_uv: u8 = if pos_frame >= 0 && uf < tf - 1 { 1 } else { 0 };
    let uv_frame = if lerp_uv != 0 {
        uf
    } else if uf < tf - 1 {
        uf
    } else {
        tf - 1
    };
    MorphFrameResult {
        pos_frame,
        uv_frame,
        lerp_pos,
        lerp_uv,
        _pad: [0; 2],
    }
}

/// Verus-verified cycle-free bounded parent-chain walker (`AuthoredDown` / node hierarchies).
/// Visits at most `min(parents.len(), max_hops)` nodes, guaranteeing termination even on cyclic graphs.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        parents.len() <= u32::MAX as usize,
        max_hops <= u32::MAX as usize,
    ensures
        (r.hops as usize) <= parents.len(),
        (r.hops as usize) <= max_hops,
        r.reached_root <= 1u8,
        r.cyclic_or_oob <= 1u8,
        !(r.reached_root == 1u8 && r.cyclic_or_oob == 1u8),
))]
pub fn anim_walk_parent_chain(parents: &[i32], start: i32, max_hops: usize) -> ParentChainWalk {
    let n = parents.len();
    let limit = if max_hops < n { max_hops } else { n };
    if start < 0 {
        return ParentChainWalk {
            hops: 0,
            reached_root: 1,
            cyclic_or_oob: 0,
            _pad: [0; 2],
        };
    }
    let mut cur = start;
    let mut hops: usize = 0;
    while hops < limit {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                hops <= limit,
                limit <= n,
                limit <= max_hops,
                n == parents.len(),
                n <= u32::MAX as usize,
                cur >= 0,
            ]);
            verus_builtin::decreases(limit - hops);
        });
        let idx = cur as usize;
        if idx >= n {
            return ParentChainWalk {
                hops: hops as u32,
                reached_root: 0,
                cyclic_or_oob: 1,
                _pad: [0; 2],
            };
        }
        let next = parents[idx];
        hops += 1;
        if next < 0 {
            return ParentChainWalk {
                hops: hops as u32,
                reached_root: 1,
                cyclic_or_oob: 0,
                _pad: [0; 2],
            };
        }
        cur = next;
    }
    ParentChainWalk {
        hops: hops as u32,
        reached_root: 0,
        cyclic_or_oob: 1,
        _pad: [0; 2],
    }
}

/// Ensure a subwindow viewport span in pixels never collapses below `1` (`BehaviorSolvers.ViewportSpan`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r >= 1,
        rounded >= 1 ==> r == rounded,
        rounded < 1 ==> r == 1,
))]
pub const fn behavior_viewport_span_clamp(rounded: i32) -> i32 {
    if rounded >= 1 { rounded } else { 1 }
}

// ===========================================================================
// Anim & Behavior Float Kernels (Exact Parity, External to Verus)
// ===========================================================================

/// Binary-search keyframe index and alpha (`AnimKeys.Key`), exact parity with `AnimMathCheck`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn anim_key_sample(times: &[f32], t: f32) -> AnimKeyResult {
    let n = times.len();
    if n == 0 || !(t > times[0]) {
        return AnimKeyResult { idx: 0, alpha: 1.0 };
    }
    let mut lo: usize = 1;
    let mut hi: usize = n - 1;
    while lo <= hi {
        let mid = lo + ((hi - lo) >> 1);
        if times[mid] < t {
            lo = mid + 1;
        } else {
            if mid == 0 {
                break;
            }
            hi = mid - 1;
        }
    }
    if lo >= n {
        return AnimKeyResult { idx: n as i32, alpha: 1.0 };
    }
    let t0 = times[lo - 1];
    let span = times[lo] - t0;
    if !(span > 0.0) || !span.is_finite() {
        return AnimKeyResult { idx: lo as i32, alpha: 1.0 };
    }
    AnimKeyResult {
        idx: lo as i32,
        alpha: (t - t0) / span,
    }
}

/// What [`anim_slerp`] takes of its two ends whatever the share is: an arc cosine and a sine.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[derive(Clone, Copy, Debug, PartialEq)]
#[repr(C)]
pub struct SlerpWay {
    /// How far they are apart; 0 when it is the first all the way.
    angle: f32,
    /// The sine of that, below 0 when the first is taken from its other side.
    sine: f32,
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
impl SlerpWay {
    /// None that [`Self::of`] gives.
    pub const UNMADE: Self = Self { angle: -1.0, sine: 0.0 };

    #[inline]
    pub fn of(a: QuatWxyz, b: QuatWxyz) -> Self {
        let mut d = behavior_quat_dot(a, b);
        let mut side = 1.0;
        if 0.0 > d {
            side = -1.0;
            d = behavior_quat_dot(negated(a), b);
        }
        let ad = abs_f32(d);
        if !(ad < 1.0) {
            return Self { angle: 0.0, sine: side };
        }
        let angle = acos_f32(ad);
        if angle == 0.0 { Self { angle, sine: side } } else { Self { angle, sine: side * sin_f32(angle) } }
    }

    /// `w` of the way from `a` to `b`, which it is of.
    #[inline]
    pub fn at(self, a: QuatWxyz, b: QuatWxyz, w: f32) -> QuatWxyz {
        let a = if self.sine < 0.0 { negated(a) } else { a };
        let ang = self.angle;
        if ang == 0.0 {
            return a;
        }
        let s = abs_f32(self.sine);
        let ka = sin_f32(ang - w * ang) / s;
        let kb = sin_f32(w * ang) / s;
        QuatWxyz {
            w: a.w * ka + b.w * kb,
            x: a.x * ka + b.x * kb,
            y: a.y * ka + b.y * kb,
            z: a.z * ka + b.z * kb,
        }
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
fn negated(q: QuatWxyz) -> QuatWxyz {
    QuatWxyz { w: -q.w, x: -q.x, y: -q.y, z: -q.z }
}

/// Engine `slerp(Quaternion a, Quaternion const& b, float w)` (`AnimKeys.Slerp` / `BehaviorMath.Slerp`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn anim_slerp(a: QuatWxyz, b: QuatWxyz, w: f32) -> QuatWxyz {
    SlerpWay::of(a, b).at(a, b, w)
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
pub fn behavior_quat_identity() -> QuatWxyz {
    QuatWxyz { w: 1.0, x: 0.0, y: 0.0, z: 0.0 }
}

/// Hamilton product in the engine's exact term grouping (`BehaviorMath.Mul`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
pub fn behavior_quat_mul(a: QuatWxyz, b: QuatWxyz) -> QuatWxyz {
    QuatWxyz {
        w: ((a.w * b.w - a.x * b.x) - a.y * b.y) - a.z * b.z,
        x: (a.w * b.x + a.x * b.w + b.z * a.y) - a.z * b.y,
        y: (a.w * b.y - b.z * a.x) + a.y * b.w + b.x * a.z,
        z: ((a.w * b.z + a.x * b.y) - a.y * b.x) + a.z * b.w,
    }
}

/// Rotate `v` by `q` preserving the engine's three exact early-outs (`BehaviorMath.Rotate`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
pub fn behavior_quat_rotate(q: QuatWxyz, v: Vec3F) -> Vec3F {
    if q.w == 1.0 {
        return v;
    }
    if v.x == 0.0 && v.y == 0.0 && v.z == 0.0 {
        return v;
    }
    if q.x == 0.0 && q.y == 0.0 && q.z == 0.0 {
        return v;
    }
    let xx = q.x * q.x;
    let yy = q.y * q.y;
    let zz = q.z * q.z;
    let xy = q.x * q.y;
    let xz = q.x * q.z;
    let yz = q.y * q.z;
    let wx = q.x * q.w;
    let wy = q.y * q.w;
    let wz = q.w * q.z;
    Vec3F {
        x: (1.0 - (yy + zz) * 2.0) * v.x + (xy - wz) * 2.0 * v.y + (xz + wy) * 2.0 * v.z,
        y: (wz + xy) * 2.0 * v.x + (1.0 - (zz + xx) * 2.0) * v.y + (yz - wx) * 2.0 * v.z,
        z: (xz - wy) * 2.0 * v.x + (wx + yz) * 2.0 * v.y + (1.0 - (xx + yy) * 2.0) * v.z,
    }
}

/// Degrees `qZ(yaw) * qX(pitch) * qY(roll)` skipping exact zeros (`BehaviorMath.YawPitchRoll`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn behavior_yaw_pitch_roll(yaw: f32, pitch: f32, roll: f32) -> QuatWxyz {
    let mut q = behavior_quat_identity();
    if yaw != 0.0 {
        let half = yaw * BEHAVIOR_DEG2RAD * 0.5;
        q = QuatWxyz { w: cos_f32(half), x: 0.0, y: 0.0, z: sin_f32(half) };
    }
    if pitch != 0.0 {
        let half = pitch * BEHAVIOR_DEG2RAD * 0.5;
        q = behavior_quat_mul(q, QuatWxyz { w: cos_f32(half), x: sin_f32(half), y: 0.0, z: 0.0 });
    }
    if roll != 0.0 {
        let half = roll * BEHAVIOR_DEG2RAD * 0.5;
        q = behavior_quat_mul(q, QuatWxyz { w: cos_f32(half), x: 0.0, y: sin_f32(half), z: 0.0 });
    }
    q
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
pub fn behavior_quat_dot(a: QuatWxyz, b: QuatWxyz) -> f32 {
    a.w * b.w + a.x * b.x + a.y * b.y + a.z * b.z
}

/// Normalize quaternion; degenerate/NaN/Inf becomes identity (`BehaviorMath.Normalize`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
pub fn behavior_quat_normalize(q: QuatWxyz) -> QuatWxyz {
    let len2 = q.w * q.w + q.x * q.x + q.y * q.y + q.z * q.z;
    if len2 == 1.0 {
        return q;
    }
    if !len2.is_finite() || !(len2 > 0.0) {
        return behavior_quat_identity();
    }
    let k = sqrt_f32(1.0 / len2);
    QuatWxyz { w: q.w * k, x: q.x * k, y: q.y * k, z: q.z * k }
}

/// Degrees about Z (`BehaviorMath.Yaw`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
pub fn behavior_quat_yaw(q: QuatWxyz) -> f32 {
    let a = (q.y * q.x - q.z * q.w) * 2.0;
    let m = 1.0 - (q.x * q.x + q.z * q.z) * 2.0;
    if a == 0.0 && m == 0.0 { 0.0 } else { atan2_f32(-a, m) * BEHAVIOR_RAD2DEG }
}

/// Degrees about X (`BehaviorMath.Pitch`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
pub fn behavior_quat_pitch(q: QuatWxyz) -> f32 {
    let up = (q.y * q.z + q.w * q.x) * 2.0;
    let a = (q.y * q.x - q.z * q.w) * 2.0;
    let m = 1.0 - (q.x * q.x + q.z * q.z) * 2.0;
    atan2_f32(up, sqrt_f32(a * a + m * m)) * BEHAVIOR_RAD2DEG
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
fn behavior_axis_angle(mut ax: f32, mut ay: f32, mut az: f32, degrees: f32) -> QuatWxyz {
    let len = sqrt_f32(ax * ax + ay * ay + az * az);
    if len > 0.0 {
        ax /= len;
        ay /= len;
        az /= len;
    }
    let half = degrees * BEHAVIOR_DEG2RAD * 0.5;
    let s = sin_f32(half);
    let c = cos_f32(half);
    QuatWxyz { w: c, x: ax * s, y: ay * s, z: az * s }
}

/// Degrees about Y (`BehaviorMath.Roll`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn behavior_quat_roll(q: QuatWxyz) -> f32 {
    let q1 = behavior_quat_mul(behavior_axis_angle(0.0, 0.0, 1.0, -behavior_quat_yaw(q)), q);
    let q2 = behavior_quat_mul(behavior_axis_angle(1.0, 0.0, 0.0, -behavior_quat_pitch(q1)), q1);
    let a = (q2.z * q2.x - q2.y * q2.w) * 2.0;
    let m = 1.0 - (q2.y * q2.y + q2.z * q2.z) * 2.0;
    atan2_f32(-a, m) * BEHAVIOR_RAD2DEG
}

/// `q * +Z` (`BehaviorMath.Forward`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
pub fn behavior_quat_forward(q: QuatWxyz) -> Vec3F {
    Vec3F {
        x: (q.x * q.z + q.w * q.y) * 2.0,
        y: (q.y * q.z - q.w * q.x) * 2.0,
        z: 1.0 - (q.x * q.x + q.y * q.y) * 2.0,
    }
}

/// Engine `max(min(v, hi), lo)` deliberately returning `lo` when bounds are crossed (`BehaviorMath.Clamp`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
pub fn behavior_clamp(v: f32, lo: f32, hi: f32) -> f32 {
    max_f32(min_f32(v, hi), lo)
}

/// Engine round-half-up `(int)(v + 1000.5f) - 1000`, overflow-safe for NaN/Inf/huge inputs (`BehaviorMath.Round`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
pub fn behavior_round(v: f32) -> i32 {
    if !v.is_finite() {
        return if v.is_nan() { 0 } else if v > 0.0 { i32::MAX } else { i32::MIN };
    }
    if v >= 1e9 {
        return 1_000_000_000;
    }
    if v <= -1e9 {
        return -1_000_000_000;
    }
    let shifted = (v as f64) + 1000.5;
    (if shifted >= 0.0 { shifted as i64 } else { (shifted as i64) - 1 } - 1000) as i32
}

/// Bearing of direction in degrees (`+Y = 0`, `+X = -90`) (`BehaviorMath.YawOf`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
pub fn behavior_yaw_of(v: Vec3F) -> f32 {
    if v.y == 0.0 && v.x == 0.0 { 0.0 } else { atan2_f32(-v.x, v.y) * BEHAVIOR_RAD2DEG }
}

/// Cross product, the engine's `cross(Vector const&, Vector const&)` @0x5b3aa0.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
pub fn behavior_cross(a: Vec3F, b: Vec3F) -> Vec3F {
    v3_cross(a, b)
}

/// Exponential zoom (`BehaviorSolvers.Zoom`): `dist * 2^(-zoom_vel * dt * 0.5)`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
pub fn behavior_zoom(dist: f32, zoom_vel: f32, dt: f32) -> f32 {
    if !dist.is_finite() || !zoom_vel.is_finite() || !dt.is_finite() {
        return if dist.is_finite() { dist } else { 0.0 };
    }
    let exp_arg = ((-zoom_vel * dt * 0.5) as f64) * core::f64::consts::LN_2;
    dist * (exp_f64(exp_arg) as f32)
}

/// Frame delta capped to `[0, MaxStep]` (`BehaviorSolvers.Step`), guarding negative/NaN `dt`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
pub fn behavior_step(dt: f32) -> f32 {
    if !dt.is_finite() || dt <= 0.0 {
        0.0
    } else {
        min_f32(dt, BEHAVIOR_MAX_STEP)
    }
}

/// Frame-rate independent lag factor `1 - 0.5^(dt * rate)` (`BehaviorSolvers.Lag`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
pub fn behavior_lag(rate: f32, dt: f32) -> f32 {
    if !rate.is_finite() || !dt.is_finite() || dt <= 0.0 || rate <= 0.0 {
        return 0.0;
    }
    1.0 - (exp_f64(-((dt * rate) as f64) * core::f64::consts::LN_2) as f32)
}

/// Camera focus interpolation step (`BehaviorSolvers.FocusStep`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
pub fn behavior_focus_step(focus: Vec3F, target: Vec3F, offset: Vec3F, a: f32) -> Vec3F {
    let keep = 1.0 - a;
    Vec3F {
        x: (target.x + offset.x) * a + focus.x * keep,
        y: (target.y + offset.y) * a + focus.y * keep,
        z: (target.z + offset.z) * a + focus.z * keep,
    }
}

/// Camera rig position `focus + dist * Forward(q)` (`BehaviorSolvers.Rig`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
pub fn behavior_rig(focus: Vec3F, dist: f32, q: QuatWxyz) -> Vec3F {
    let f = behavior_quat_forward(q);
    Vec3F {
        x: f.x * dist + focus.x,
        y: f.y * dist + focus.y,
        z: f.z * dist + focus.z,
    }
}

/// GUI-scaled point dividing X/Y by `scale` while guarding `scale == 0` / non-finite (`BehaviorSolvers.GuiScaled`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
pub fn behavior_gui_scaled(p: Vec3F, scale: f32) -> Vec3F {
    if !scale.is_finite() || scale == 0.0 {
        return p;
    }
    Vec3F { x: p.x / scale, y: p.y / scale, z: p.z }
}

/// Subwindow viewport pixel span (`BehaviorSolvers.ViewportSpan`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
pub fn behavior_viewport_span(lo: f32, hi: f32) -> i32 {
    if !lo.is_finite() || !hi.is_finite() {
        return 1;
    }
    behavior_viewport_span_clamp(behavior_round((hi - lo) / BEHAVIOR_GUI_UNIT))
}

/// Navigate forward & right basis at `yaw_deg` (`BehaviorSolvers.NavBasis`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
pub fn behavior_nav_basis(yaw_deg: f32) -> NavBasisResult {
    let rad = if yaw_deg.is_finite() { yaw_deg * BEHAVIOR_DEG2RAD } else { 0.0 };
    let s = sin_f32(rad);
    let c = cos_f32(rad);
    let fwd = Vec3F { x: -s, y: c, z: 0.0 };
    let right = behavior_cross(fwd, Vec3F { x: 0.0, y: 0.0, z: 1.0 });
    NavBasisResult { forward: fwd, right }
}
