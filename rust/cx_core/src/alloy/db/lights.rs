//! Verus-verified `DbLights` & `CxLightIsStatic` / bit 128 contract, plus NaN/Inf-safe
//! light admission, FNV-1a hashing, and overbright radius/colour adjustment math
//! (`managed/Alloy/Db/DbLights.cs`).

use crate::math::max_f32;

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

#[cfg(verus_keep_ghost)]
use super::types::{LIGHT_SET_MAX, LIGHT_SET_MIN, LIGHT_SLOT_MAX, LIGHT_SLOT_NONE};
use super::types::{
    LightAdjustedF32, LightSlotDecoded, CX_LIGHT_SET, CX_LIGHT_STATIC, CX_LIGHT_STATIC_THRESHOLD,
    LIGHT_ADMIT_DIR, LIGHT_ADMIT_LOCAL, LIGHT_ADMIT_REJECT, LIGHT_FNV1A_PRIME, LIGHT_RESYNC_PERIOD,
    LIGHT_SLOT_AMBIENT, LIGHT_SRGB_GAMMA,
};

// ===========================================================================
// 4. DbLights & CxLightIsStatic / Bit 128 Contract (Verus-verified)
// ===========================================================================

/// Encode light cube slot, static flag, ambient flag, and lightmap set index into the shader
/// slot word (`AlloyLights.cs:752-754`, `cx_lightfrag.glsl:416-428`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(w =>
    requires
        LIGHT_SLOT_NONE <= slot && slot <= LIGHT_SLOT_MAX,
        LIGHT_SET_MIN <= set_index && set_index <= LIGHT_SET_MAX,
    ensures
        is_ambient ==> w == LIGHT_SLOT_AMBIENT && w < CX_LIGHT_STATIC_THRESHOLD,
        !is_ambient && is_static ==> w >= CX_LIGHT_STATIC_THRESHOLD
            && w == slot + CX_LIGHT_STATIC + CX_LIGHT_SET * (set_index + 1),
        !is_ambient && !is_static ==> w == slot && w < CX_LIGHT_STATIC_THRESHOLD,
))]
pub const fn light_pack_slot_word(
    slot: i32,
    is_static: bool,
    is_ambient: bool,
    set_index: i32,
) -> i32 {
    if is_ambient {
        LIGHT_SLOT_AMBIENT
    } else if is_static {
        slot + CX_LIGHT_STATIC + CX_LIGHT_SET * (set_index + 1)
    } else {
        slot
    }
}

/// Shader `CxLightIsStatic(w)` predicate (`w >= 128`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (w >= CX_LIGHT_STATIC_THRESHOLD),
))]
pub const fn light_is_static_word(w: i32) -> bool {
    w >= CX_LIGHT_STATIC_THRESHOLD
}

/// Decode `CxLightIsStatic`, `CxLightSet`, and `CxLightSlot` from the packed shader slot word.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(d =>
    ensures
        d.is_static == (if w >= CX_LIGHT_STATIC_THRESHOLD { 1u8 } else { 0u8 }),
        d.is_ambient == (if w == LIGHT_SLOT_AMBIENT { 1u8 } else { 0u8 }),
        w < CX_LIGHT_STATIC_THRESHOLD ==> d.slot == w && d.set_index == -1,
        w >= CX_LIGHT_STATIC_THRESHOLD ==> (
            (d.set_index as int) == ((w as int) - (CX_LIGHT_STATIC_THRESHOLD as int)) / (CX_LIGHT_SET as int) - 1
                && (d.slot as int) == (w as int) - (CX_LIGHT_STATIC as int) - (CX_LIGHT_SET as int) * ((d.set_index as int) + 1)
        ),
))]
pub const fn light_decode_slot_word(w: i32) -> LightSlotDecoded {
    if w >= CX_LIGHT_STATIC_THRESHOLD {
        let set_index = (w - CX_LIGHT_STATIC_THRESHOLD) / CX_LIGHT_SET - 1;
        let slot = w - CX_LIGHT_STATIC - CX_LIGHT_SET * (set_index + 1);
        LightSlotDecoded {
            is_static: 1,
            is_ambient: 0,
            _pad0: 0,
            _pad1: 0,
            slot,
            set_index,
        }
    } else if w == LIGHT_SLOT_AMBIENT {
        LightSlotDecoded {
            is_static: 0,
            is_ambient: 1,
            _pad0: 0,
            _pad1: 0,
            slot: LIGHT_SLOT_AMBIENT,
            set_index: -1,
        }
    } else {
        LightSlotDecoded {
            is_static: 0,
            is_ambient: 0,
            _pad0: 0,
            _pad1: 0,
            slot: w,
            set_index: -1,
        }
    }
}

/// Whether a light record qualifies as a static lightmap source (`DbLights.IsStaticLightSource`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (is_tile && !dynamic && !ambient_only && !lens_flare && !shadow_caster),
))]
pub const fn light_static_source_eligible(
    is_tile: bool,
    dynamic: bool,
    ambient_only: bool,
    lens_flare: bool,
    shadow_caster: bool,
) -> bool {
    is_tile && !dynamic && !ambient_only && !lens_flare && !shadow_caster
}

/// Whether the periodic full-table resync is due (`DbLights.ResyncPeriod`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(due =>
    ensures
        due == (since_resync >= LIGHT_RESYNC_PERIOD),
))]
pub const fn light_resync_due(since_resync: i32) -> bool {
    since_resync >= LIGHT_RESYNC_PERIOD
}

/// Adaptive per-froxel light bin cap (`AlloyLights.EffectiveBinCapFor`), bounded in `[16, 256]`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(cap =>
    ensures
        16 <= cap && cap <= 256,
))]
pub const fn light_effective_bin_cap(configured: i32, light_count: i32, prev_cap: i32) -> i32 {
    if configured > 0 {
        if configured < 16 {
            16
        } else if configured > 256 {
            256
        } else {
            configured
        }
    } else {
        let want = if light_count <= 32 {
            32
        } else if light_count <= 64 {
            64
        } else if light_count <= 128 {
            128
        } else {
            256
        };
        if prev_cap >= 16 && prev_cap <= 256 && want < prev_cap {
            // Hysteresis: hold previous cap until light count drops well below step boundary.
            if light_count > (prev_cap / 2) {
                prev_cap
            } else {
                want
            }
        } else {
            want
        }
    }
}

// ===========================================================================
// Verus End-to-End Formal Contract Proof
// ===========================================================================

#[cfg(verus_keep_ghost)]
verus! {
    /// Proves bijective round-trip of `light_pack_slot_word` / `light_decode_slot_word`
    /// and the `CxLightIsStatic` (bit 128) invariant across all valid slots and sets.
    pub fn prove_light_slot_word_roundtrip(
        slot: i32,
        is_static: bool,
        is_ambient: bool,
        set_index: i32,
    )
        requires
            LIGHT_SLOT_NONE <= slot && slot <= LIGHT_SLOT_MAX,
            LIGHT_SET_MIN <= set_index && set_index <= LIGHT_SET_MAX,
    {
        let w = light_pack_slot_word(slot, is_static, is_ambient, set_index);
        let d = light_decode_slot_word(w);
        let is_st = light_is_static_word(w);
        if is_ambient {
            assert(!is_st);
            assert(d.is_static == 0u8);
            assert(d.is_ambient == 1u8);
            assert(d.slot == LIGHT_SLOT_AMBIENT);
        } else if is_static {
            assert(is_st);
            assert(d.is_static == 1u8);
            assert(d.is_ambient == 0u8);
            assert(d.set_index == set_index);
            assert(d.slot == slot);
        } else {
            assert(!is_st);
            assert(d.is_static == 0u8);
            assert(d.is_ambient == 0u8);
            assert(d.slot == slot);
            assert(d.set_index == -1);
        }
    }
}

// ===========================================================================
// NaN/Inf-Safe Float Math (`verifier::external`)
// ===========================================================================

/// FNV-1a 64-bit step (`DbLights.Mix`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub const fn light_fnv1a_mix(h: u64, v: u64) -> u64 {
    (h ^ v).wrapping_mul(LIGHT_FNV1A_PRIME)
}

/// NaN-safe light admission classifier (`DbLights.Admit`).
/// Fixes C# NaN bypass where `NaN <= 0` and `NaN >= DirectionalRange` both evaluated false.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn light_classify_admit(
    enabled: bool,
    range: f32,
    inten: f32,
    r: f32,
    g: f32,
    b: f32,
    dir_range: f32,
) -> u8 {
    if !enabled
        || !range.is_finite()
        || !inten.is_finite()
        || !r.is_finite()
        || !g.is_finite()
        || !b.is_finite()
        || !dir_range.is_finite()
    {
        return LIGHT_ADMIT_REJECT;
    }
    if range >= dir_range {
        return LIGHT_ADMIT_DIR;
    }
    if range <= 0.0 || inten <= 0.0 || (r == 0.0 && g == 0.0 && b == 0.0) {
        return LIGHT_ADMIT_REJECT;
    }
    LIGHT_ADMIT_LOCAL
}

/// NaN-safe negative-light predicate (`DbLights.Subtracts`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn light_subtracts(r: f32, g: f32, b: f32) -> bool {
    (r.is_finite() && r < 0.0) || (g.is_finite() && g < 0.0) || (b.is_finite() && b < 0.0)
}

/// NaN-safe non-negative channel clamp (`DbLights.AreaTerm`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn light_area_term_clamp(v: f32) -> f32 {
    if v.is_finite() && v > 0.0 { v } else { 0.0 }
}

/// `#![no_std]` high-precision `ln(x)` for positive finite `f64` via range reduction + atanh series.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn ln_f64(x: f64) -> f64 {
    if !x.is_finite() || x <= 0.0 {
        return 0.0;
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
    while d <= 15.0 {
        term *= y2;
        sum += term / d;
        d += 2.0;
    }
    2.0 * sum + k * core::f64::consts::LN_2
}

/// `#![no_std]` high-precision `exp(x)` for finite `f64` via `2^k * exp(r)` range reduction.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn exp_f64(x: f64) -> f64 {
    if !x.is_finite() {
        return 0.0;
    }
    if x < -700.0 {
        return 0.0;
    }
    if x > 700.0 {
        return f64::MAX;
    }
    let inv_ln2 = core::f64::consts::LOG2_E;
    let kf = x * inv_ln2;
    let k = if kf >= 0.0 {
        (kf + 0.5) as i32
    } else {
        (kf - 0.5) as i32
    };
    let r = x - (k as f64) * core::f64::consts::LN_2;
    let mut sum = 1.0;
    let mut term = 1.0;
    let mut i = 1.0;
    while i <= 12.0 {
        term *= r / i;
        sum += term;
        i += 1.0;
    }
    let scale_exp = (k + 1023).clamp(1, 2046) as u64;
    sum * f64::from_bits(scale_exp << 52)
}

/// `#![no_std]` positive-base `pow_f32(base, exp)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn pow_pos_f32(base: f32, exp: f32) -> f32 {
    if !base.is_finite() || !exp.is_finite() || base <= 0.0 {
        return 0.0;
    }
    if base == 1.0 || exp == 0.0 {
        return 1.0;
    }
    exp_f64((exp as f64) * ln_f64(base as f64)) as f32
}

/// Engine `GetLightAdjustedRadius` / `GetLightAdjustedColor` (`DbLights.Adjust`) with NaN/Inf guards.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn light_adjust(
    range: f32,
    inten: f32,
    radius_mult: f32,
    overbright_scale: f32,
    r: f32,
    g: f32,
    b: f32,
) -> LightAdjustedF32 {
    if !range.is_finite()
        || !inten.is_finite()
        || !radius_mult.is_finite()
        || !overbright_scale.is_finite()
        || !r.is_finite()
        || !g.is_finite()
        || !b.is_finite()
    {
        return LightAdjustedF32::default();
    }
    let maxc = max_f32(r, max_f32(g, b));
    let mut adj_r = range * inten * radius_mult;
    let mut out_r = r;
    let mut out_g = g;
    let mut out_b = b;
    if maxc > 1.0 {
        adj_r *= maxc;
        let boost = max_f32(1.0 + (maxc - 1.0) * overbright_scale, 0.0);
        let k = if boost <= 0.0 {
            0.0
        } else if boost == 1.0 {
            1.0 / maxc
        } else {
            pow_pos_f32(boost, 1.0 / LIGHT_SRGB_GAMMA) / maxc
        };
        out_r *= k;
        out_g *= k;
        out_b *= k;
    }
    if !adj_r.is_finite() || !out_r.is_finite() || !out_g.is_finite() || !out_b.is_finite() {
        return LightAdjustedF32::default();
    }
    LightAdjustedF32 {
        adj_radius: adj_r,
        r: out_r,
        g: out_g,
        b: out_b,
    }
}
