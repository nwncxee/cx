//! Verus-verified `AlloyLights` light ranking, shadow-slot bit-128 encoding, adaptive per-froxel
//! bin cap with hysteresis, cluster indexing, and NaN/Inf-safe attenuation/radius math
//! (`managed/Alloy/Pass/AlloyLights.cs`).

use crate::math::{abs_f32, clamp_f32, max_f32, min_f32};

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

use super::types::{
    LIGHTS_ADAPTIVE_CAP_HI, LIGHTS_ADAPTIVE_CAP_LO, LIGHTS_ADAPTIVE_ENTER_HI,
    LIGHTS_ADAPTIVE_ENTER_LO, LIGHTS_ADAPTIVE_EXIT_HI, LIGHTS_ADAPTIVE_EXIT_LO,
    LIGHTS_GRID_X, LIGHTS_GRID_Y, LIGHTS_GRID_Z, LIGHTS_GROUP_SIZE,
    LIGHTS_SET_STRIDE, LIGHTS_SLOT_AMBIENT, LIGHTS_SORT_CAP,
    LIGHTS_SRGB_GAMMA, LIGHTS_STATIC_OFFSET, LIGHTS_STATIC_THRESHOLD, LIGHTS_W_ROW_EPSILON,
    LightAttenPair, LightOrderOut, LightPerspectiveOut,
};

#[cfg(verus_keep_ghost)]
use super::types::{
    LIGHTS_ADAPTIVE_MID, LIGHTS_ADAPTIVE_START, LIGHTS_CLUSTERS, LIGHTS_SET_MAX, LIGHTS_SET_MIN,
    LIGHTS_SLOT_MAX, LIGHTS_SLOT_NONE,
};

// ===========================================================================
// 1. Adaptive Bin Cap, Cluster Indexing & CxLightIsStatic / Bit 128 (Verus)
// ===========================================================================

/// Effective per-froxel light cap (`AlloyLights.EffectiveBinCapFor`), clamped to
/// `min(LIGHTS_SORT_CAP, cluster_cap)` with monotonic enter/exit hysteresis:
/// - explicit `configured > 0` honored and clamped
/// - uncapped (`0`) below `73` lights
/// - steps to `32` at `>= 73` (holds until `<= 56`)
/// - steps to `24` at `>= 209` (holds until `<= 176`, never below Medium's 24)
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(cap =>
    ensures
        cap >= 0,
        cluster_cap <= 0 ==> cap == 0,
        cluster_cap > 0 ==> cap <= LIGHTS_SORT_CAP && cap <= cluster_cap,
        (configured > 0 && cluster_cap > 0) ==> ({
            let max_cap = if cluster_cap < LIGHTS_SORT_CAP { cluster_cap } else { LIGHTS_SORT_CAP };
            cap == if configured < max_cap { configured } else { max_cap }
        }),
        (configured <= 0 && cluster_cap >= LIGHTS_SORT_CAP && prev_adaptive <= 0) ==> (
            cap == if light_count >= LIGHTS_ADAPTIVE_ENTER_HI { LIGHTS_ADAPTIVE_CAP_HI }
                   else if light_count >= LIGHTS_ADAPTIVE_ENTER_LO { LIGHTS_ADAPTIVE_CAP_LO }
                   else { 0 }
        ),
        (configured <= 0 && cluster_cap >= LIGHTS_SORT_CAP && prev_adaptive > 0 && prev_adaptive <= LIGHTS_ADAPTIVE_CAP_HI) ==> (
            cap == if light_count > LIGHTS_ADAPTIVE_EXIT_HI { LIGHTS_ADAPTIVE_CAP_HI }
                   else if light_count > LIGHTS_ADAPTIVE_EXIT_LO { LIGHTS_ADAPTIVE_CAP_LO }
                   else { 0 }
        ),
        (configured <= 0 && cluster_cap >= LIGHTS_SORT_CAP && prev_adaptive > LIGHTS_ADAPTIVE_CAP_HI) ==> (
            cap == if light_count >= LIGHTS_ADAPTIVE_ENTER_HI { LIGHTS_ADAPTIVE_CAP_HI }
                   else if light_count > LIGHTS_ADAPTIVE_EXIT_LO { LIGHTS_ADAPTIVE_CAP_LO }
                   else { 0 }
        ),
))]
pub const fn lights_effective_bin_cap(
    configured: i32,
    light_count: i32,
    prev_adaptive: i32,
    cluster_cap: i32,
) -> i32 {
    if cluster_cap <= 0 {
        return 0;
    }
    let max_cap = if cluster_cap < LIGHTS_SORT_CAP {
        cluster_cap
    } else {
        LIGHTS_SORT_CAP
    };
    if configured > 0 {
        return if configured < max_cap {
            configured
        } else {
            max_cap
        };
    }
    let cap_lo = if LIGHTS_ADAPTIVE_CAP_LO < max_cap {
        LIGHTS_ADAPTIVE_CAP_LO
    } else {
        max_cap
    };
    let cap_hi = if LIGHTS_ADAPTIVE_CAP_HI < max_cap {
        LIGHTS_ADAPTIVE_CAP_HI
    } else {
        max_cap
    };
    if prev_adaptive > 0 {
        if prev_adaptive <= cap_hi {
            if light_count > LIGHTS_ADAPTIVE_EXIT_HI {
                return cap_hi;
            }
            if light_count > LIGHTS_ADAPTIVE_EXIT_LO {
                return cap_lo;
            }
            return 0;
        }
        if light_count >= LIGHTS_ADAPTIVE_ENTER_HI {
            return cap_hi;
        }
        if light_count > LIGHTS_ADAPTIVE_EXIT_LO {
            return cap_lo;
        }
        return 0;
    }
    if light_count >= LIGHTS_ADAPTIVE_ENTER_HI {
        cap_hi
    } else if light_count >= LIGHTS_ADAPTIVE_ENTER_LO {
        cap_lo
    } else {
        0
    }
}

/// Encode cube shadow slot, static bit (`+256`), ambient sentinel (`-2`), and lightmap set index
/// (`+512 * (set_index + 1)`) into the packed shader slot word (`AlloyLights.cs:752-754`),
/// enforcing the `CxLightIsStatic(w)` (`w >= 128`) contract without `i32` or `f32` mantissa overflow.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(w =>
    requires
        LIGHTS_SLOT_NONE <= slot && slot <= LIGHTS_SLOT_MAX,
        LIGHTS_SET_MIN <= set_index && set_index <= LIGHTS_SET_MAX,
    ensures
        is_ambient ==> w == LIGHTS_SLOT_AMBIENT && w < LIGHTS_STATIC_THRESHOLD,
        (!is_ambient && is_static) ==> (
            w >= LIGHTS_STATIC_THRESHOLD
            && w == slot + LIGHTS_STATIC_OFFSET + LIGHTS_SET_STRIDE * (set_index + 1)
            && w <= 16_777_215
        ),
        (!is_ambient && !is_static) ==> w == slot && w < LIGHTS_STATIC_THRESHOLD,
))]
pub const fn lights_pack_slot_word(
    slot: i32,
    is_static: bool,
    is_ambient: bool,
    set_index: i32,
) -> i32 {
    if is_ambient {
        LIGHTS_SLOT_AMBIENT
    } else if is_static {
        slot + LIGHTS_STATIC_OFFSET + LIGHTS_SET_STRIDE * (set_index + 1)
    } else {
        slot
    }
}

/// Shader `CxLightIsStatic(w)` predicate (`w >= 128`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (w >= LIGHTS_STATIC_THRESHOLD),
))]
pub const fn lights_is_static_word(w: i32) -> bool {
    w >= LIGHTS_STATIC_THRESHOLD
}

/// Decode the lightmap set index (`-1` when unbaked or non-static) from a packed slot word.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(s =>
    ensures
        w < LIGHTS_STATIC_THRESHOLD ==> s == -1,
        w >= LIGHTS_STATIC_THRESHOLD ==> s as int == ((w as int) - (LIGHTS_STATIC_THRESHOLD as int)) / (LIGHTS_SET_STRIDE as int) - 1,
))]
pub const fn lights_decode_set_index(w: i32) -> i32 {
    if w >= LIGHTS_STATIC_THRESHOLD {
        (w - LIGHTS_STATIC_THRESHOLD) / LIGHTS_SET_STRIDE - 1
    } else {
        -1
    }
}

/// Decode the local shadow cube slot (`-2` ambient, `-1` none, `0..127` cube slot) from a packed word.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(slot =>
    ensures
        w < LIGHTS_STATIC_THRESHOLD ==> slot == w,
        w >= LIGHTS_STATIC_THRESHOLD ==> ({
            let set_idx: int = ((w as int) - (LIGHTS_STATIC_THRESHOLD as int)) / (LIGHTS_SET_STRIDE as int) - 1;
            slot as int == (w as int) - (LIGHTS_STATIC_OFFSET as int) - (LIGHTS_SET_STRIDE as int) * (set_idx + 1)
        }),
))]
pub const fn lights_decode_slot(w: i32) -> i32 {
    if w >= LIGHTS_STATIC_THRESHOLD {
        let set_idx = (w - LIGHTS_STATIC_THRESHOLD) / LIGHTS_SET_STRIDE - 1;
        w - LIGHTS_STATIC_OFFSET - LIGHTS_SET_STRIDE * (set_idx + 1)
    } else {
        w
    }
}

/// Linear cluster index `x + GridX * (y + GridY * z)`, or `-1` if any coordinate is out of bounds.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(idx =>
    ensures
        (0 <= x && x < LIGHTS_GRID_X && 0 <= y && y < LIGHTS_GRID_Y && 0 <= z && z < LIGHTS_GRID_Z)
            ==> (0 <= idx && idx < LIGHTS_CLUSTERS),
        !(0 <= x && x < LIGHTS_GRID_X && 0 <= y && y < LIGHTS_GRID_Y && 0 <= z && z < LIGHTS_GRID_Z)
            ==> idx == -1,
))]
pub const fn lights_cluster_index(x: i32, y: i32, z: i32) -> i32 {
    if x < 0 || x >= LIGHTS_GRID_X || y < 0 || y >= LIGHTS_GRID_Y || z < 0 || z >= LIGHTS_GRID_Z {
        return -1;
    }
    x + LIGHTS_GRID_X * (y + LIGHTS_GRID_Y * z)
}

/// Whether viewport `(vp_w, vp_h)` is at least one pixel per froxel tile (`AlloyLights.Build`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        ok == (vp_w >= LIGHTS_GRID_X && vp_h >= LIGHTS_GRID_Y),
))]
pub const fn lights_bounds_ok(vp_w: i32, vp_h: i32) -> bool {
    vp_w >= LIGHTS_GRID_X && vp_h >= LIGHTS_GRID_Y
}

/// 1D compute workgroup count for `cluster_count` froxels at `GroupSize = 64`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(g =>
    requires
        cluster_count <= LIGHTS_CLUSTERS,
    ensures
        cluster_count <= 0 ==> g == 0,
        cluster_count > 0 ==> (g >= 1 && g * LIGHTS_GROUP_SIZE >= cluster_count && (g - 1) * LIGHTS_GROUP_SIZE < cluster_count),
))]
pub const fn lights_cluster_dispatch_groups(cluster_count: i32) -> i32 {
    if cluster_count <= 0 {
        0
    } else {
        (cluster_count + LIGHTS_GROUP_SIZE - 1) / LIGHTS_GROUP_SIZE
    }
}

// ===========================================================================
// 2. End-to-End Verus Formal Contract Proofs
// ===========================================================================

#[cfg(verus_keep_ghost)]
verus! {
    /// Proves adaptive per-froxel cap hysteresis, monotonicity, and `ClusterCap`/`SortCap` bounds
    /// matching `AlloyLights.SelfCheck` lines 507-520.
    pub fn prove_lights_bin_cap_hysteresis(cluster_cap: i32)
        requires
            cluster_cap >= LIGHTS_SORT_CAP,
    {
        let c0 = lights_effective_bin_cap(0, 10, 0, cluster_cap);
        let c1 = lights_effective_bin_cap(0, LIGHTS_ADAPTIVE_START, 0, cluster_cap);
        let c2 = lights_effective_bin_cap(0, LIGHTS_ADAPTIVE_ENTER_LO, 0, cluster_cap);
        let c3 = lights_effective_bin_cap(0, LIGHTS_ADAPTIVE_ENTER_HI, 0, cluster_cap);
        assert(c0 == 0 && c1 == 0 && c2 == LIGHTS_ADAPTIVE_CAP_LO && c3 == LIGHTS_ADAPTIVE_CAP_HI);
        // Hysteresis holds at 64 and exits at 56.
        let h_lo_hold = lights_effective_bin_cap(0, LIGHTS_ADAPTIVE_START, LIGHTS_ADAPTIVE_CAP_LO, cluster_cap);
        let h_lo_exit = lights_effective_bin_cap(0, LIGHTS_ADAPTIVE_EXIT_LO, LIGHTS_ADAPTIVE_CAP_LO, cluster_cap);
        assert(h_lo_hold == LIGHTS_ADAPTIVE_CAP_LO && h_lo_exit == 0);
        // Hysteresis holds at 192 and exits at 176.
        let h_hi_hold = lights_effective_bin_cap(0, LIGHTS_ADAPTIVE_MID, LIGHTS_ADAPTIVE_CAP_HI, cluster_cap);
        let h_hi_exit = lights_effective_bin_cap(0, LIGHTS_ADAPTIVE_EXIT_HI, LIGHTS_ADAPTIVE_CAP_HI, cluster_cap);
        assert(h_hi_hold == LIGHTS_ADAPTIVE_CAP_HI && h_hi_exit == LIGHTS_ADAPTIVE_CAP_LO);
        // Explicit caps clamp to SortCap.
        let c_exp = lights_effective_bin_cap(LIGHTS_SORT_CAP + 8, 500, 0, cluster_cap);
        assert(c_exp == LIGHTS_SORT_CAP);
    }

    /// Proves bijective round-trip of `lights_pack_slot_word` with `CxLightIsStatic` (bit 128)
    /// and exact IEEE-754 `f32` mantissa representability (`<= 2^24 - 1`).
    pub fn prove_lights_static_bit128_contract(
        slot: i32,
        is_static: bool,
        is_ambient: bool,
        set_index: i32,
    )
        requires
            LIGHTS_SLOT_NONE <= slot && slot <= LIGHTS_SLOT_MAX,
            LIGHTS_SET_MIN <= set_index && set_index <= LIGHTS_SET_MAX,
    {
        let w = lights_pack_slot_word(slot, is_static, is_ambient, set_index);
        let st = lights_is_static_word(w);
        let dec_slot = lights_decode_slot(w);
        let dec_set = lights_decode_set_index(w);
        if is_ambient {
            assert(!st);
            assert(dec_slot == LIGHTS_SLOT_AMBIENT);
            assert(dec_set == -1);
        } else if is_static {
            assert(st);
            assert(dec_slot == slot);
            assert(dec_set == set_index);
            assert(w <= 16_777_215);
        } else {
            assert(!st);
            assert(dec_slot == slot);
            assert(dec_set == -1);
        }
    }

    /// Proves cluster index bounds and dispatch group coverage for the full 32x18x24 grid.
    pub fn prove_lights_cluster_index_bounds(x: i32, y: i32, z: i32) {
        let idx = lights_cluster_index(x, y, z);
        if 0 <= x && x < LIGHTS_GRID_X && 0 <= y && y < LIGHTS_GRID_Y && 0 <= z && z < LIGHTS_GRID_Z {
            assert(0 <= idx && idx < LIGHTS_CLUSTERS);
        } else {
            assert(idx == -1);
        }
        let g = lights_cluster_dispatch_groups(LIGHTS_CLUSTERS);
        assert(g == 216);
    }
}

// ===========================================================================
// 3. `#![no_std]` Transcendental & NaN/Inf-Safe Lighting Math (`verifier::external`)
// ===========================================================================

/// High-precision `#![no_std]` natural logarithm for positive finite `f64`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub(super) fn ln_f64(x: f64) -> f64 {
    if !x.is_finite() || x <= 0.0 {
        return f64::NAN;
    }
    let bits = x.to_bits();
    let exp = ((bits >> 52) & 0x7FF) as i32 - 1023;
    let mant_bits = (bits & 0x000F_FFFF_FFFF_FFFFu64) | (1023u64 << 52);
    let mut m = f64::from_bits(mant_bits);
    let mut k = exp as f64;
    if m > 1.414_213_562_373_095_1 {
        m *= 0.5;
        k += 1.0;
    }
    let y = (m - 1.0) / (m + 1.0);
    let y2 = y * y;
    let mut term = y;
    let mut sum = y;
    let mut d = 3.0;
    while d <= 17.0 {
        term *= y2;
        sum += term / d;
        d += 2.0;
    }
    2.0 * sum + k * core::f64::consts::LN_2
}

/// High-precision `#![no_std]` `exp(x)` for `f64` (returns `+inf` on overflow, `0.0` on underflow).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub(super) fn exp_f64(x: f64) -> f64 {
    if x.is_nan() {
        return f64::NAN;
    }
    if x > 709.0 {
        return f64::INFINITY;
    }
    if x < -745.0 {
        return 0.0;
    }
    let kf = x * core::f64::consts::LOG2_E;
    let k = if kf >= 0.0 {
        (kf + 0.5) as i32
    } else {
        (kf - 0.5) as i32
    };
    let r = x - (k as f64) * core::f64::consts::LN_2;
    let mut sum = 1.0;
    let mut term = 1.0;
    let mut i = 1.0;
    while i <= 14.0 {
        term *= r / i;
        sum += term;
        i += 1.0;
    }
    let biased = k + 1023;
    if biased <= 0 {
        // Subnormal scaling via two steps
        let shift = (k + 500 + 1023).clamp(1, 2046) as u64;
        let s1 = sum * f64::from_bits(shift << 52);
        s1 * f64::from_bits((523u64) << 52)
    } else if biased >= 2047 {
        f64::INFINITY
    } else {
        sum * f64::from_bits((biased as u64) << 52)
    }
}

/// Positive-base `pow(base, exp)` in `#![no_std]`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub(super) fn pow_pos_f32(base: f32, exp: f32) -> f32 {
    if !base.is_finite() || !exp.is_finite() || base <= 0.0 {
        return 0.0;
    }
    if base == 1.0 || exp == 0.0 {
        return 1.0;
    }
    exp_f64((exp as f64) * ln_f64(base as f64)) as f32
}

/// Validate and compute engine attenuation pair `(mi, ff)` (`AlloyLights.LatchAtten`).
/// Fixes C# `+Infinity` leak when tiny `minIntensity` or huge `cutoffMult` overflows `Pow`/`ff`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn lights_latch_atten(
    min_intensity: f32,
    max_intensity: f32,
    cutoff_mult: f32,
) -> LightAttenPair {
    if !min_intensity.is_finite()
        || !max_intensity.is_finite()
        || !cutoff_mult.is_finite()
        || min_intensity <= 0.0
        || max_intensity <= 0.0
        || cutoff_mult <= 0.0
    {
        return LightAttenPair::default();
    }
    let mi = pow_pos_f32(max_intensity, -LIGHTS_SRGB_GAMMA);
    let min_inv = pow_pos_f32(min_intensity, -LIGHTS_SRGB_GAMMA);
    let ff = cutoff_mult * cutoff_mult * (min_inv - mi);
    if !mi.is_finite() || !ff.is_finite() || mi <= 0.0 || ff < 0.0 {
        return LightAttenPair::default();
    }
    LightAttenPair {
        valid: 1,
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
        mi,
        ff,
    }
}

/// Subsurface energy-preservation factor `2 / (2 + PI * w)` (`AlloyLights.SssK`).
/// Fixes C# negative/NaN `w` div-by-zero or negative factor.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn lights_sss_k(w: f32) -> f32 {
    let safe_w = if w.is_finite() && w > 0.0 { w } else { 0.0 };
    2.0 / (2.0 + core::f32::consts::PI * safe_w)
}

/// Daylight lamp dimmer (`AlloyLights.DayDim`), guarded against non-finite inputs and `daylight <= 0`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn lights_day_dim(
    interior: bool,
    has_area_diffuse: bool,
    diffuse: [f32; 3],
    day_low: f32,
    day_high: f32,
    daylight: f32,
) -> f32 {
    if interior || !has_area_diffuse {
        return 1.0;
    }
    if !diffuse[0].is_finite()
        || !diffuse[1].is_finite()
        || !diffuse[2].is_finite()
        || !day_low.is_finite()
        || !day_high.is_finite()
        || !daylight.is_finite()
    {
        return 1.0;
    }
    let lum = 0.2126 * diffuse[0] + 0.7152 * diffuse[1] + 0.0722 * diffuse[2];
    let lo = day_low;
    let hi = max_f32(day_high, lo + 1e-3);
    let t = clamp_f32((lum - lo) / (hi - lo), 0.0, 1.0);
    let dl = max_f32(daylight, 1e-3);
    let denom = 1.0 + (dl - 1.0) * t * t * (3.0 - 2.0 * t);
    if !denom.is_finite() || denom <= 1e-6 {
        1.0
    } else {
        1.0 / denom
    }
}

/// Overbright centre-intensity scale (`AlloyLights.OverbrightK`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn lights_overbright_k(maxc: f32, overbright_scale: f32) -> f32 {
    if !maxc.is_finite() || !overbright_scale.is_finite() || maxc <= 1.0 {
        return 1.0;
    }
    let boost = max_f32(1.0 + (maxc - 1.0) * overbright_scale, 0.0);
    if boost <= 0.0 {
        0.0
    } else if boost == 1.0 {
        1.0 / maxc
    } else {
        let k = pow_pos_f32(boost, 1.0 / LIGHTS_SRGB_GAMMA) / maxc;
        if k.is_finite() { k } else { 1.0 }
    }
}

/// Karis sphere-light GGX lobe widening (`AlloyLights.SphereAlpha`), NaN-safe.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn lights_sphere_alpha(alpha: f32, radius: f32, dist: f32) -> f32 {
    if !alpha.is_finite() || !radius.is_finite() || !dist.is_finite() {
        return 1.0;
    }
    let a = clamp_f32(alpha, 0.0, 1.0);
    let add = if radius <= 0.0 {
        0.0
    } else {
        radius * 0.5 / max_f32(dist, 1e-3)
    };
    min_f32(a + add, 1.0)
}

/// Sphere-light energy ratio `(alpha / alpha')^2` (`AlloyLights.SphereEnergy`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn lights_sphere_energy(alpha: f32, alpha_p: f32) -> f32 {
    if !alpha.is_finite() || !alpha_p.is_finite() {
        return 0.0;
    }
    let k = alpha / max_f32(alpha_p, 1e-4);
    k * k
}

/// Sphere-light peak `alpha^2 / alpha'^4` (`AlloyLights.SpherePeak`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn lights_sphere_peak(alpha: f32, alpha_p: f32) -> f32 {
    if !alpha.is_finite() || !alpha_p.is_finite() {
        return 0.0;
    }
    let a2 = alpha_p * alpha_p;
    (alpha * alpha) / max_f32(a2 * a2, 1e-20)
}

/// Perspective projection extractor (`AlloyLights.TryPerspective`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn lights_try_perspective(
    m11: f32,
    m22: f32,
    m33: f32,
    m34: f32,
    m43: f32,
) -> LightPerspectiveOut {
    if !m11.is_finite()
        || !m22.is_finite()
        || !m33.is_finite()
        || !m34.is_finite()
        || !m43.is_finite()
        || m11 <= 0.0
        || m22 <= 0.0
    {
        return LightPerspectiveOut::default();
    }
    if abs_f32(m34 + 1.0) > LIGHTS_W_ROW_EPSILON {
        return LightPerspectiveOut::default();
    }
    let da = m33 - 1.0;
    let db = m33 + 1.0;
    if abs_f32(da) < 1e-6 || abs_f32(db) < 1e-6 {
        return LightPerspectiveOut::default();
    }
    let near = m43 / da;
    let far = m43 / db;
    if !near.is_finite() || !far.is_finite() || near <= 0.0 || far <= near {
        return LightPerspectiveOut::default();
    }
    LightPerspectiveOut {
        valid: 1,
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
        p00: m11,
        p11: m22,
        near,
        far,
    }
}

/// Light priority sort key (`AlloyLights.OrderLights` `PriorityKey`).
/// Always returns a finite `f32` (most negative = highest priority).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn lights_priority_key(
    pos_range: [f32; 4],
    color: [f32; 3],
    is_ambient: bool,
    focus: [f32; 3],
) -> f32 {
    if !pos_range[0].is_finite()
        || !pos_range[1].is_finite()
        || !pos_range[2].is_finite()
        || !pos_range[3].is_finite()
        || !color[0].is_finite()
        || !color[1].is_finite()
        || !color[2].is_finite()
        || !focus[0].is_finite()
        || !focus[1].is_finite()
        || !focus[2].is_finite()
    {
        return if is_ambient { -1e10 } else { 0.0 };
    }
    let luma = 0.299 * abs_f32(color[0]) + 0.587 * abs_f32(color[1]) + 0.114 * abs_f32(color[2]);
    let dx = pos_range[0] - focus[0];
    let dy = pos_range[1] - focus[1];
    let dz = pos_range[2] - focus[2];
    let d2 = dx * dx + dy * dy + dz * dz;
    let r2 = max_f32(pos_range[3] * pos_range[3], 1e-4);
    let score = luma / (0.25 + d2 / r2);
    let safe_score = if score.is_finite() { score } else { 0.0 };
    if is_ambient {
        -1e10 - safe_score
    } else {
        -safe_score
    }
}

/// Zero-allocation in-place heapsort of parallel `(keys, vals)` slices by ascending `f32` key.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn sort_by_key_f32(keys: &mut [f32], vals: &mut [i32]) {
    let n = keys.len().min(vals.len());
    if n <= 1 {
        return;
    }
    let sift_down = |keys: &mut [f32], vals: &mut [i32], mut root: usize, end: usize| {
        loop {
            let left = 2 * root + 1;
            if left >= end {
                break;
            }
            let right = left + 1;
            let mut largest = root;
            if keys[left] > keys[largest] {
                largest = left;
            }
            if right < end && keys[right] > keys[largest] {
                largest = right;
            }
            if largest == root {
                break;
            }
            keys.swap(root, largest);
            vals.swap(root, largest);
            root = largest;
        }
    };
    let mut start = n / 2;
    while start > 0 {
        start -= 1;
        sift_down(keys, vals, start, n);
    }
    let mut end = n;
    while end > 1 {
        end -= 1;
        keys.swap(0, end);
        vals.swap(0, end);
        sift_down(keys, vals, 0, end);
    }
}

/// Partition and rank lights (`AlloyLights.OrderLights`):
/// 1. Drops non-positive or non-finite radius lights.
/// 2. Packs cube-shadowed lights (`!ambient && slot >= 0`) into `0..cube_count`.
/// 3. Packs ambient and unshadowed lights into `cube_count..kept`.
/// 4. Sorts each partition strongest/nearest to `focus` first (ambient leading unshadowed tail).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn lights_order(
    pos_ranges: &[[f32; 4]],
    colors: &[[f32; 3]],
    slots: &[i32],
    ambients: &[u8],
    focus: [f32; 3],
    out_order: &mut [i32],
    scratch_keys: &mut [f32],
) -> LightOrderOut {
    let count = pos_ranges
        .len()
        .min(colors.len())
        .min(slots.len())
        .min(ambients.len())
        .min(out_order.len())
        .min(scratch_keys.len())
        .min(i32::MAX as usize);
    let mut cubes: usize = 0;
    let mut tail: usize = count;
    for i in 0..count {
        let r = pos_ranges[i][3];
        if !r.is_finite() || r <= 0.0 {
            continue;
        }
        if ambients[i] == 0 && slots[i] >= 0 {
            out_order[cubes] = i as i32;
            cubes += 1;
        } else {
            tail -= 1;
            out_order[tail] = i as i32;
        }
    }
    let other_count = count - tail;
    if other_count > 0 && tail != cubes {
        for k in 0..other_count {
            out_order[cubes + k] = out_order[tail + k];
        }
    }
    let total = cubes + other_count;
    if total <= 1 {
        return LightOrderOut {
            kept: total as i32,
            cube_count: cubes as i32,
        };
    }
    if cubes > 1 {
        for k in 0..cubes {
            let idx = out_order[k] as usize;
            scratch_keys[k] = lights_priority_key(pos_ranges[idx], colors[idx], false, focus);
        }
        sort_by_key_f32(&mut scratch_keys[..cubes], &mut out_order[..cubes]);
    }
    if other_count > 1 {
        for k in 0..other_count {
            let idx = out_order[cubes + k] as usize;
            scratch_keys[cubes + k] =
                lights_priority_key(pos_ranges[idx], colors[idx], ambients[idx] != 0, focus);
        }
        sort_by_key_f32(
            &mut scratch_keys[cubes..cubes + other_count],
            &mut out_order[cubes..cubes + other_count],
        );
    }
    LightOrderOut {
        kept: total as i32,
        cube_count: cubes as i32,
    }
}
