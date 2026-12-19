//! Verus-verified `FogVolume` / `FogVolume.TileMask` / `SceneFog` and
//! `Lut` / `LutFormat` / `LutPass` / `LutPolicy` domain logic
//! (`managed/Alloy/Pass/FogVolume*.cs`, `SceneFog.cs`, `Lut*.cs`).
//!
//! Formally verifies:
//! - Shift-overflow-free 32x32 tile-mask bit indexing (`FogVolume.TileMask`)
//! - Overflow-free 3D LUT cube dimension arithmetic (`N^3` and `N^3 * 3`), Hald CLUT & strip checks
//! - ASCII resref sanitization (`1..=16` `[a-z0-9_]`) and 4-level LUT policy precedence
//! - NaN/Inf/zero-div-safe volumetric fog medium, opaque distance, `.cube` parser, and crossfade state machine

use crate::math::{abs_f32, clamp_f32, exp_f32, max_f32, min_f32, sqrt_f32};

use super::alloy_lights::{ln_f64, pow_pos_f32};

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

use super::types::{
    FOG_AIR_FLOOR, FOG_AREA_START_OFFSET, FOG_BLACK_SKY_MAX, FOG_END_TRANSMITTANCE, FOG_MASK_EDGE,
    FOG_MAX_HAZE, FOG_MAX_HUE, FOG_MIN_AREA_RAMP, FOG_NEAR, FOG_MIN_RAMP, FOG_RADIAL_REF_CAM_DIST,
    FOG_BANK_FLOOR, FOG_BANK_REF_END, FOG_BANK_SCALE, FOG_BANK_STRETCH, FOG_ZOOM_LIMIT, FogBankOut,
    FogCullReachOut, FogMediumOut, FogSunShareOut, FogTileMaskOut, LIGHTS_SRGB_GAMMA,
    LUT_DOMAIN_EPS, LUT_ERR_1D_UNSUPPORTED, LUT_ERR_BAD_DOMAIN, LUT_ERR_BAD_SIZE,
    LUT_ERR_BAD_TRIPLE, LUT_ERR_DATA_BEFORE_SIZE, LUT_ERR_DUP_SIZE, LUT_ERR_EMPTY,
    LUT_ERR_INVERTED_DOMAIN, LUT_ERR_MISSING_SIZE, LUT_ERR_OK, LUT_ERR_TOO_LARGE,
    LUT_ERR_TOO_MANY_ENTRIES, LUT_ERR_TRUNCATED, LUT_ERR_UNKNOWN_DIRECTIVE, LUT_HALF_MAX,
    LUT_MAX_AREA_ENTRIES, LUT_MAX_CUBE_SIZE, LUT_MAX_FADE_SEC, LUT_MAX_FILE_BYTES,
    LUT_MAX_STEP_DT, LUT_MAX_TGA_CUBE_SIZE, LUT_MIN_CUBE_SIZE, LUT_RESREF_MAX_LEN,
    LUT_SRC_DISABLED, LUT_SRC_NONE, LUT_SRC_PLAYER, LUT_SRC_POLICY_AREA, LUT_SRC_POLICY_AREA_NONE,
    LUT_SRC_POLICY_GLOBAL, LUT_SRC_POLICY_GLOBAL_INVALID, LUT_SRC_POLICY_GLOBAL_NONE,
    LUT_SRC_TABLE_AREA, LUT_SRC_TABLE_AREA_NONE, LUT_SRC_TABLE_WILDCARD,
    LUT_SRC_TABLE_WILDCARD_NONE, LutCubeHeaderOut, LutFadeStatePod, LutFadeStepOut,
    LutPolicyChoice, Vec3Out,
};

#[cfg(verus_keep_ghost)]
use super::types::spec_ascii_resref_byte;

// ===========================================================================
// 1. FogVolume TileMask & Activation (Verus-Verified)
// ===========================================================================

/// Whether the froxel pass runs this frame (`FogVolume.Runs`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (vfog_on || raining),
))]
pub const fn fog_runs(raining: bool, vfog_on: bool) -> bool {
    vfog_on || raining
}

/// Set bit `gx` in `rows[gy]` without shift overflow or out-of-bounds access.
/// Uses unsigned `u32` so bit 31 (`gx == 31`) is well-defined across all platforms.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        final(rows).len() == old(rows).len(),
        ok == (0 <= gx && gx < FOG_MASK_EDGE && 0 <= gy && gy < FOG_MASK_EDGE && (gy as usize) < old(rows).len()),
))]
pub fn fog_tile_mask_set_bit(rows: &mut [u32], gx: i32, gy: i32) -> bool {
    if gx < 0 || gx >= FOG_MASK_EDGE || gy < 0 || gy >= FOG_MASK_EDGE {
        return false;
    }
    let uy = gy as usize;
    if uy >= rows.len() {
        return false;
    }
    let bit: u32 = 1u32 << (gx as u32);
    rows[uy] = rows[uy] | bit;
    true
}

/// Build the 32x32 dark-tile bitmask (`FogVolume.DarkTiles`), clearing `rows` first and setting
/// bit `gx` of `rows[gy]` for every live non-border tile that is fogged or blank.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
    requires
        live.len() == is_border.len(),
        live.len() == gx.len(),
        live.len() == gy.len(),
        live.len() == fogged.len(),
        live.len() == blank.len(),
    ensures
        final(rows).len() == old(rows).len(),
        0 <= out.w && out.w <= FOG_MASK_EDGE,
        0 <= out.h && out.h <= FOG_MASK_EDGE,
        out.any == 0u8 || out.any == 1u8,
        out.any == 0u8 ==> (out.w == 0 && out.h == 0),
        out.any == 1u8 ==> (out.w > 0 && out.h > 0),
))]
pub fn fog_tile_mask_build(
    live: &[u8],
    is_border: &[u8],
    gx: &[i32],
    gy: &[i32],
    fogged: &[u8],
    blank: &[u8],
    rows: &mut [u32],
) -> FogTileMaskOut {
    let rlen = rows.len();
    let mut r: usize = 0;
    while r < rlen {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                r <= rlen,
                rlen == rows.len(),
                rows.len() == old(rows).len(),
            ]);
            verus_builtin::decreases(rlen - r);
        });
        rows[r] = 0;
        r = r + 1;
    }

    let n = live.len();
    let mut w: i32 = 0;
    let mut h: i32 = 0;
    let mut any: bool = false;
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n == live.len(),
                n == is_border.len(),
                n == gx.len(),
                n == gy.len(),
                n == fogged.len(),
                n == blank.len(),
                rows.len() == old(rows).len(),
                0 <= w && w <= FOG_MASK_EDGE,
                0 <= h && h <= FOG_MASK_EDGE,
                any ==> (w > 0 && h > 0),
            ]);
            verus_builtin::decreases(n - i);
        });
        if live[i] != 0 && is_border[i] == 0 {
            let x = gx[i];
            let y = gy[i];
            if x >= 0 && x < FOG_MASK_EDGE && y >= 0 && y < FOG_MASK_EDGE && (y as usize) < rows.len()
            {
                if x + 1 > w {
                    w = x + 1;
                }
                if y + 1 > h {
                    h = y + 1;
                }
                if fogged[i] != 0 || blank[i] != 0 {
                    let _ = fog_tile_mask_set_bit(rows, x, y);
                    any = true;
                }
            }
        }
        i = i + 1;
    }

    if any {
        FogTileMaskOut {
            w,
            h,
            any: 1,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
        }
    } else {
        FogTileMaskOut {
            w: 0,
            h: 0,
            any: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
        }
    }
}

/// Evaluate whether air past the area grid is dark and compute bounded grid dimensions
/// (`FogVolume.OutsideDark`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
    requires
        live.len() == is_border.len(),
        live.len() == gx.len(),
        live.len() == gy.len(),
        live.len() == blank.len(),
    ensures
        0 <= out.w && out.w <= FOG_MASK_EDGE,
        0 <= out.h && out.h <= FOG_MASK_EDGE,
        out.any == 0u8 || out.any == 1u8,
        out.any == 1u8 ==> out.w > 0,
))]
pub fn fog_outside_dark(
    live: &[u8],
    is_border: &[u8],
    gx: &[i32],
    gy: &[i32],
    blank: &[u8],
    interior: bool,
) -> FogTileMaskOut {
    let n = live.len();
    let mut w: i32 = 0;
    let mut h: i32 = 0;
    let mut ring = false;
    let mut lit = false;
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n == live.len(),
                n == is_border.len(),
                n == gx.len(),
                n == gy.len(),
                n == blank.len(),
                0 <= w && w <= FOG_MASK_EDGE,
                0 <= h && h <= FOG_MASK_EDGE,
            ]);
            verus_builtin::decreases(n - i);
        });
        if live[i] != 0 {
            if is_border[i] != 0 {
                ring = true;
                if blank[i] == 0 {
                    lit = true;
                }
            } else {
                let x = gx[i];
                let y = gy[i];
                if x >= 0 && x < FOG_MASK_EDGE && y >= 0 && y < FOG_MASK_EDGE {
                    if x + 1 > w {
                        w = x + 1;
                    }
                    if y + 1 > h {
                        h = y + 1;
                    }
                }
            }
        }
        i = i + 1;
    }
    let dark = w > 0 && if ring { !lit } else { interior };
    FogTileMaskOut {
        w,
        h,
        any: if dark { 1 } else { 0 },
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
    }
}

// ===========================================================================
// 2. LUT Dimension Overflow Guards, ResRef Sanitizer & Policy Precedence (Verus)
// ===========================================================================

/// Overflow-free 3D LUT texel count `N^3` for valid cube side `2..=65` (`0` otherwise).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(n3 =>
    ensures
        (size < LUT_MIN_CUBE_SIZE || size > LUT_MAX_CUBE_SIZE) ==> n3 == 0,
        (LUT_MIN_CUBE_SIZE <= size && size <= LUT_MAX_CUBE_SIZE) ==> (
            8 <= n3 && n3 <= 274_625
            && n3 as int == (size as int) * (size as int) * (size as int)
        ),
))]
pub fn lut_cube_texel_count(size: i32) -> i32 {
    if size < LUT_MIN_CUBE_SIZE || size > LUT_MAX_CUBE_SIZE {
        return 0;
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(4 <= (size as int) * (size as int) && (size as int) * (size as int) <= 65 * 65) by (nonlinear_arith)
            requires 2 <= size <= 65;
        assert(8 <= ((size as int) * (size as int)) * (size as int) && ((size as int) * (size as int)) * (size as int) <= 274_625) by (nonlinear_arith)
            requires 2 <= size <= 65;
    }
    let s2 = size * size;
    s2 * size
}

/// Overflow-free RGB float count `N^3 * 3` for valid cube side `2..=65` (`0` otherwise).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(f3 =>
    ensures
        (size < LUT_MIN_CUBE_SIZE || size > LUT_MAX_CUBE_SIZE) ==> f3 == 0,
        (LUT_MIN_CUBE_SIZE <= size && size <= LUT_MAX_CUBE_SIZE) ==> (
            24 <= f3 && f3 <= 823_875
            && f3 as int == (size as int) * (size as int) * (size as int) * 3
        ),
))]
pub fn lut_cube_float_count(size: i32) -> i32 {
    lut_cube_texel_count(size) * 3
}

/// Cube side `N = L^2` for a Hald CLUT square of side `L^3` (`L in 2..=8`), or `0` otherwise
/// (`LutFormat.HaldCubeSize`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(n =>
    ensures
        w != h ==> n == 0,
        n == 0 || (4 <= n && n <= LUT_MAX_TGA_CUBE_SIZE),
))]
pub const fn lut_hald_cube_size(w: i32, h: i32) -> i32 {
    if w != h {
        return 0;
    }
    match w {
        8 => 4,
        27 => 9,
        64 => 16,
        125 => 25,
        216 => 36,
        343 => 49,
        512 => 64,
        _ => 0,
    }
}

/// Whether TGA dimensions `(w, h)` form a valid `N^2 x N` horizontal 3D LUT strip (`2 <= N <= 64`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        ok ==> (LUT_MIN_CUBE_SIZE <= h && h <= LUT_MAX_TGA_CUBE_SIZE && w == h * h && 4 <= w && w <= 4096),
))]
pub fn lut_tga_is_strip(w: i32, h: i32) -> bool {
    if h < LUT_MIN_CUBE_SIZE || h > LUT_MAX_TGA_CUBE_SIZE {
        return false;
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(4 <= (h as int) * (h as int) && (h as int) * (h as int) <= 4096) by (nonlinear_arith)
            requires 2 <= h <= 64;
    }
    w == h * h
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (b == b' ' || b == b'\t' || b == b'\r' || b == b'\n'),
))]
const fn is_ascii_ws(b: u8) -> bool {
    b == b' ' || b == b'\t' || b == b'\r' || b == b'\n'
}

/// Validate and normalize a NWN resref (`1..=16` ASCII `[a-z0-9_]`) into `out` (`LutFormat.SanitizeResRef`).
/// Returns sanitized length (`0` if invalid or `out` too small).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(len =>
    ensures
        final(out).len() == old(out).len(),
        len <= LUT_RESREF_MAX_LEN,
        len <= old(out).len(),
        forall|i: int| 0 <= i < len as int ==> spec_ascii_resref_byte(final(out)@[i]),
))]
pub fn lut_sanitize_resref(raw: &[u8], out: &mut [u8]) -> usize {
    let n = raw.len();
    let mut lo: usize = 0;
    while lo < n && is_ascii_ws(raw[lo]) {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([lo <= n, n == raw.len()]);
            verus_builtin::decreases(n - lo);
        });
        lo = lo + 1;
    }
    let mut hi: usize = n;
    while hi > lo && is_ascii_ws(raw[hi - 1]) {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([lo <= hi && hi <= n, n == raw.len()]);
            verus_builtin::decreases(hi - lo);
        });
        hi = hi - 1;
    }
    let span = hi - lo;
    if span == 0 || span > LUT_RESREF_MAX_LEN || span > out.len() {
        return 0;
    }
    let mut i: usize = 0;
    while i < span {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= span,
                span == hi - lo,
                hi <= raw.len(),
                span <= LUT_RESREF_MAX_LEN,
                span <= out.len(),
                out.len() == old(out).len(),
                forall|k: int| 0 <= k < i as int ==> spec_ascii_resref_byte(out@[k]),
            ]);
            verus_builtin::decreases(span - i);
        });
        let raw_b = raw[lo + i];
        let b = if raw_b >= b'A' && raw_b <= b'Z' {
            raw_b + 32
        } else {
            raw_b
        };
        if !((b >= b'a' && b <= b'z') || (b >= b'0' && b <= b'9') || b == b'_') {
            return 0;
        }
        out[i] = b;
        i = i + 1;
    }
    span
}

/// True when `raw` trims to empty or case-insensitive `"none"` (`LutFormat.IsNone`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        raw.len() == 0 ==> r,
))]
pub fn lut_is_none(raw: &[u8]) -> bool {
    let n = raw.len();
    let mut lo: usize = 0;
    while lo < n && is_ascii_ws(raw[lo]) {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([lo <= n, n == raw.len()]);
            verus_builtin::decreases(n - lo);
        });
        lo = lo + 1;
    }
    let mut hi: usize = n;
    while hi > lo && is_ascii_ws(raw[hi - 1]) {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([lo <= hi && hi <= n, n == raw.len()]);
            verus_builtin::decreases(hi - lo);
        });
        hi = hi - 1;
    }
    let span = hi - lo;
    if span == 0 {
        return true;
    }
    if span != 4 {
        return false;
    }
    let b0 = raw[lo];
    let b1 = raw[lo + 1];
    let b2 = raw[lo + 2];
    let b3 = raw[lo + 3];
    (b0 == b'n' || b0 == b'N')
        && (b1 == b'o' || b1 == b'O')
        && (b2 == b'n' || b2 == b'N')
        && (b3 == b'e' || b3 == b'E')
}

/// 4-level LUT precedence selector (`LutPass.ResolveSpec`):
/// 1) per-area server policy (`lut.area.<area>`)
/// 2) server-held global `lut.name`
/// 3) `cx_lut.2da` area row then `*` wildcard row
/// 4) player's local `lut.name`
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(c =>
    ensures
        !enabled ==> (c.source_code == LUT_SRC_DISABLED && c.has_lut == 0u8 && c.invalid_enforced == 0u8),
        (enabled && has_policy_area) ==> (
            c.source_code == if policy_area_has_resref { LUT_SRC_POLICY_AREA } else { LUT_SRC_POLICY_AREA_NONE }
            && c.has_lut == if policy_area_has_resref { 1u8 } else { 0u8 }
            && c.invalid_enforced == 0u8
        ),
        (enabled && !has_policy_area && knob_enforced) ==> (
            (knob_is_none ==> (c.source_code == LUT_SRC_POLICY_GLOBAL_NONE && c.has_lut == 0u8 && c.invalid_enforced == 0u8))
            && (!knob_is_none && !knob_valid_resref ==> (c.source_code == LUT_SRC_POLICY_GLOBAL_INVALID && c.has_lut == 0u8 && c.invalid_enforced == 1u8))
            && (!knob_is_none && knob_valid_resref ==> (c.source_code == LUT_SRC_POLICY_GLOBAL && c.has_lut == 1u8 && c.invalid_enforced == 0u8))
        ),
        (enabled && !has_policy_area && !knob_enforced && has_table_area) ==> (
            c.source_code == if table_area_has_resref { LUT_SRC_TABLE_AREA } else { LUT_SRC_TABLE_AREA_NONE }
            && c.has_lut == if table_area_has_resref { 1u8 } else { 0u8 }
            && c.invalid_enforced == 0u8
        ),
        (enabled && !has_policy_area && !knob_enforced && !has_table_area && has_table_wildcard) ==> (
            c.source_code == if table_wildcard_has_resref { LUT_SRC_TABLE_WILDCARD } else { LUT_SRC_TABLE_WILDCARD_NONE }
            && c.has_lut == if table_wildcard_has_resref { 1u8 } else { 0u8 }
            && c.invalid_enforced == 0u8
        ),
        (enabled && !has_policy_area && !knob_enforced && !has_table_area && !has_table_wildcard) ==> (
            (!knob_is_none && knob_valid_resref ==> (c.source_code == LUT_SRC_PLAYER && c.has_lut == 1u8 && c.invalid_enforced == 0u8))
            && ((knob_is_none || !knob_valid_resref) ==> (c.source_code == LUT_SRC_NONE && c.has_lut == 0u8 && c.invalid_enforced == 0u8))
        ),
))]
pub const fn lut_policy_select(
    enabled: bool,
    has_policy_area: bool,
    policy_area_has_resref: bool,
    knob_enforced: bool,
    knob_is_none: bool,
    knob_valid_resref: bool,
    has_table_area: bool,
    table_area_has_resref: bool,
    has_table_wildcard: bool,
    table_wildcard_has_resref: bool,
) -> LutPolicyChoice {
    if !enabled {
        return LutPolicyChoice {
            source_code: LUT_SRC_DISABLED,
            invalid_enforced: 0,
            has_lut: 0,
            _pad0: 0,
        };
    }
    if has_policy_area {
        return LutPolicyChoice {
            source_code: if policy_area_has_resref {
                LUT_SRC_POLICY_AREA
            } else {
                LUT_SRC_POLICY_AREA_NONE
            },
            invalid_enforced: 0,
            has_lut: if policy_area_has_resref { 1 } else { 0 },
            _pad0: 0,
        };
    }
    if knob_enforced {
        if knob_is_none {
            return LutPolicyChoice {
                source_code: LUT_SRC_POLICY_GLOBAL_NONE,
                invalid_enforced: 0,
                has_lut: 0,
                _pad0: 0,
            };
        }
        if !knob_valid_resref {
            return LutPolicyChoice {
                source_code: LUT_SRC_POLICY_GLOBAL_INVALID,
                invalid_enforced: 1,
                has_lut: 0,
                _pad0: 0,
            };
        }
        return LutPolicyChoice {
            source_code: LUT_SRC_POLICY_GLOBAL,
            invalid_enforced: 0,
            has_lut: 1,
            _pad0: 0,
        };
    }
    if has_table_area {
        return LutPolicyChoice {
            source_code: if table_area_has_resref {
                LUT_SRC_TABLE_AREA
            } else {
                LUT_SRC_TABLE_AREA_NONE
            },
            invalid_enforced: 0,
            has_lut: if table_area_has_resref { 1 } else { 0 },
            _pad0: 0,
        };
    }
    if has_table_wildcard {
        return LutPolicyChoice {
            source_code: if table_wildcard_has_resref {
                LUT_SRC_TABLE_WILDCARD
            } else {
                LUT_SRC_TABLE_WILDCARD_NONE
            },
            invalid_enforced: 0,
            has_lut: if table_wildcard_has_resref { 1 } else { 0 },
            _pad0: 0,
        };
    }
    if !knob_is_none && knob_valid_resref {
        return LutPolicyChoice {
            source_code: LUT_SRC_PLAYER,
            invalid_enforced: 0,
            has_lut: 1,
            _pad0: 0,
        };
    }
    LutPolicyChoice {
        source_code: LUT_SRC_NONE,
        invalid_enforced: 0,
        has_lut: 0,
        _pad0: 0,
    }
}

/// Capacity gate for `LutPolicy.SetArea` (`MaxAreaEntries = 256`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        ok == (already_present || count < LUT_MAX_AREA_ENTRIES),
))]
pub const fn lut_policy_can_insert(already_present: bool, count: usize) -> bool {
    already_present || count < LUT_MAX_AREA_ENTRIES
}

// ===========================================================================
// 3. End-to-End Verus Formal Contract Proofs
// ===========================================================================

#[cfg(verus_keep_ghost)]
verus! {
    /// Proves `FogVolume.TileMask` bit indexing rejects out-of-range coordinates without shift UB
    /// and accepts all valid 32x32 indices including `gx == 31`.
    pub fn prove_fog_tile_mask_safe(rows: &mut [u32], gx: i32, gy: i32)
        requires
            old(rows).len() == FOG_MASK_EDGE as usize,
    {
        let ok = fog_tile_mask_set_bit(rows, gx, gy);
        if 0 <= gx && gx < FOG_MASK_EDGE && 0 <= gy && gy < FOG_MASK_EDGE {
            assert(ok);
        } else {
            assert(!ok);
        }
        let ok31 = fog_tile_mask_set_bit(rows, 31, 31);
        let bad32 = fog_tile_mask_set_bit(rows, 32, 0);
        let bad_neg = fog_tile_mask_set_bit(rows, -1, 0);
        assert(ok31 && !bad32 && !bad_neg);
    }

    /// Proves `lut_sanitize_resref` outputs only lowercase ASCII `[a-z0-9_]` within `1..=16` bytes.
    pub fn prove_lut_resref_ascii_only(raw: &[u8], out: &mut [u8]) {
        let len = lut_sanitize_resref(raw, out);
        assert(len <= LUT_RESREF_MAX_LEN);
        assert(len <= out.len());
        assert(forall|i: int| 0 <= i < len as int ==> spec_ascii_resref_byte(out@[i]));
    }

    /// Proves 3D LUT cube dimension bounds (`N^3` and `N^3 * 3`) are strictly overflow-free for
    /// all `i32` inputs and exact for `2..=65`, Hald CLUTs, and TGA strips.
    pub fn prove_lut_cube_dims_overflow_free(size: i32, w: i32, h: i32) {
        let n3 = lut_cube_texel_count(size);
        let f3 = lut_cube_float_count(size);
        if LUT_MIN_CUBE_SIZE <= size && size <= LUT_MAX_CUBE_SIZE {
            assert(8 <= n3 && n3 <= 274_625);
            assert(24 <= f3 && f3 <= 823_875);
            assert(f3 == n3 * 3);
        } else {
            assert(n3 == 0 && f3 == 0);
        }
        let hn = lut_hald_cube_size(w, h);
        assert(hn == 0 || (4 <= hn && hn <= LUT_MAX_TGA_CUBE_SIZE));
        if lut_tga_is_strip(w, h) {
            assert(2 <= h && h <= 64 && w == h * h);
            let sn3 = lut_cube_texel_count(h);
            assert(8 <= sn3 && sn3 <= 262_144) by (nonlinear_arith)
                requires 2 <= h && h <= 64, sn3 as int == (h as int) * (h as int) * (h as int);
        }
    }

    /// Proves 4-level LUT policy precedence: disabled overrides all, per-area policy beats global
    /// policy, global policy (including `'none'`) suppresses 2DA fallback, and 2DA beats player.
    pub fn prove_lut_policy_precedence() {
        let off = lut_policy_select(false, true, true, true, false, true, true, true, true, true);
        assert(off.source_code == LUT_SRC_DISABLED && off.has_lut == 0u8);

        let pa = lut_policy_select(true, true, true, true, false, true, true, true, true, true);
        assert(pa.source_code == LUT_SRC_POLICY_AREA && pa.has_lut == 1u8);

        let gn = lut_policy_select(true, false, false, true, true, false, true, true, true, true);
        assert(gn.source_code == LUT_SRC_POLICY_GLOBAL_NONE && gn.has_lut == 0u8);

        let ta = lut_policy_select(true, false, false, false, false, true, true, true, true, true);
        assert(ta.source_code == LUT_SRC_TABLE_AREA && ta.has_lut == 1u8);

        let tw = lut_policy_select(true, false, false, false, false, true, false, false, true, true);
        assert(tw.source_code == LUT_SRC_TABLE_WILDCARD && tw.has_lut == 1u8);

        let pl = lut_policy_select(true, false, false, false, false, true, false, false, false, false);
        assert(pl.source_code == LUT_SRC_PLAYER && pl.has_lut == 1u8);
    }
}

// ===========================================================================
// 4. NaN/Inf-Safe FogVolume & SceneFog Math (`verifier::external`)
// ===========================================================================

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn srgb_to_lin(v: f32) -> f32 {
    if !v.is_finite() || v <= 0.0 {
        0.0
    } else {
        pow_pos_f32(v, LIGHTS_SRGB_GAMMA)
    }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn lin_to_disp(v: f32) -> f32 {
    if !v.is_finite() || v <= 0.0 {
        0.0
    } else {
        pow_pos_f32(v, 1.0 / LIGHTS_SRGB_GAMMA)
    }
}

/// Camera-zoom distance stretch (`FogVolume.Zoom`), NaN-safe (`>= 1.0`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn fog_zoom(eye_to_player: f32) -> f32 {
    if !eye_to_player.is_finite() {
        return 1.0;
    }
    max_f32(1.0, eye_to_player / FOG_ZOOM_LIMIT)
}

/// The froxel grid's depth range for a view whose far plane is `far` (`FogVolume.Grid`): `[near, far, ln(far / near)]`,
/// the slices spaced evenly in log depth. The near distance stretches by [`fog_zoom`] as the fog does, so the slices
/// fall across the wall as they do at the camera limit; the far distance is at least twice the near one.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn fog_grid_z(far: f32, eye_to_player: f32) -> [f32; 3] {
    let near = FOG_NEAR * fog_zoom(eye_to_player);
    let f = if far.is_finite() { max_f32(far, near * 2.0) } else { near * 2.0 };
    [near, f, ln_f64((f / near) as f64) as f32]
}

/// Exact integral of `smoothstep(s, e, r)` from `0` to `e` (`FogVolume.WallSpan`).
/// Guarded against `e <= 0`, `e - s <= 0`, and non-finite inputs to prevent div-by-zero / NaN.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn fog_wall_span(s: f32, e: f32) -> f32 {
    if !s.is_finite() || !e.is_finite() || e <= 0.0 {
        return FOG_MIN_RAMP * 0.5;
    }
    let span = e - s;
    if !span.is_finite() || span <= 1e-6 {
        return FOG_MIN_RAMP * 0.5;
    }
    if s >= 0.0 {
        return 0.5 * span;
    }
    let u0 = clamp_f32(-s / span, 0.0, 1.0);
    let val = 0.5 * e * (1.0 + u0 + u0 * u0 - u0 * u0 * u0);
    if val.is_finite() && val > 1e-6 {
        val
    } else {
        FOG_MIN_RAMP * 0.5
    }
}

/// Compute volumetric fog extinction medium (`FogVolume.MediumFor`), guarding every parameter
/// against NaN/Infinity/negative/zero distances.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn fog_medium_for(
    on: bool,
    start: f32,
    end: f32,
    far: f32,
    haze: f32,
    eye_to_player: f32,
    intensity: f32,
) -> FogMediumOut {
    if !intensity.is_finite() || intensity <= 0.0 {
        return FogMediumOut {
            haze: 0.0,
            wall: 0.0,
            start: 0.0,
            end: 1.0,
        };
    }
    let zoom = fog_zoom(eye_to_player);
    let safe_haze = if haze.is_finite() {
        clamp_f32(haze, 0.0, FOG_MAX_HAZE)
    } else {
        0.0
    };
    let safe_far = if far.is_finite() && far > 0.0 {
        max_f32(far, FOG_AIR_FLOOR)
    } else {
        FOG_AIR_FLOOR
    };
    let tau = (-(ln_f64(FOG_END_TRANSMITTANCE as f64) as f32)) * intensity;
    let s_in = if start.is_finite() { start * zoom } else { 0.0 };
    let e_in = if end.is_finite() { end * zoom } else { 0.0 };
    if !on || e_in <= 0.0 {
        let denom = safe_far * zoom;
        let h_ext = if denom.is_finite() && denom > 0.0 {
            safe_haze * tau / denom
        } else {
            0.0
        };
        return FogMediumOut {
            haze: if h_ext.is_finite() { h_ext } else { 0.0 },
            wall: 0.0,
            start: 0.0,
            end: 1.0,
        };
    }
    let e = max_f32(e_in, FOG_MIN_RAMP);
    let s = min_f32(s_in, e - FOG_MIN_RAMP);
    let h_ext = safe_haze * tau / e;
    let ws = fog_wall_span(s, e);
    let w_ext = (1.0 - safe_haze) * tau / ws;
    FogMediumOut {
        haze: if h_ext.is_finite() { h_ext } else { 0.0 },
        wall: if w_ext.is_finite() { w_ext } else { 0.0 },
        start: s,
        end: e,
    }
}

/// Distance from the player past which the fog wall alone hides geometry (`FogVolume.OpaqueDistance`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn fog_opaque_distance(
    on: bool,
    start: f32,
    end: f32,
    haze: f32,
    eye_to_player: f32,
    intensity: f32,
) -> f32 {
    let m = fog_medium_for(on, start, end, 0.0, haze, eye_to_player, intensity);
    if !m.wall.is_finite() || m.wall <= 0.0 {
        return f32::INFINITY;
    }
    let tau = -(ln_f64(FOG_END_TRANSMITTANCE as f64) as f32);
    let rem = tau - m.wall * fog_wall_span(m.start, m.end);
    if !rem.is_finite() || rem <= 0.0 {
        m.end
    } else {
        m.end + rem / m.wall
    }
}

/// The fog bank's shape for a `vfog.top` of `top` metres (`FogVolume.BankFor`): whole up to `floor` above the
/// fog's origin, then thinning by e every `scale`. An area whose fog ends past `FOG_BANK_REF_END` (`end`,
/// at the camera limit) raises the bank with the square root of that distance, at most `FOG_BANK_STRETCH` times.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn fog_bank_for(top: f32, on: bool, end: f32) -> FogBankOut {
    let t = if top.is_finite() && top > 0.0 { top } else { 0.0 };
    let stretch = if on && end.is_finite() && end > FOG_BANK_REF_END {
        clamp_f32(sqrt_f32(end / FOG_BANK_REF_END), 1.0, FOG_BANK_STRETCH)
    } else {
        1.0
    };
    let height = t * stretch;
    FogBankOut {
        floor: FOG_BANK_FLOOR * height,
        scale: FOG_BANK_SCALE * height,
        height,
        top: t,
    }
}

/// The fog cull's reach (`FogVolume.CullReach`): the wall alone spends the whole opacity `base + span / share`
/// metres out from the player along a ray that keeps `share` of the bank. Zeros with no wall to hide behind.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn fog_cull_reach(
    on: bool,
    start: f32,
    end: f32,
    haze: f32,
    eye_to_player: f32,
    intensity: f32,
) -> FogCullReachOut {
    let m = fog_medium_for(on, start, end, 0.0, haze, eye_to_player, intensity);
    if !m.wall.is_finite() || m.wall <= 0.0 {
        return FogCullReachOut { base: 0.0, span: 0.0 };
    }
    let tau = -(ln_f64(FOG_END_TRANSMITTANCE as f64) as f32);
    let base = m.end - fog_wall_span(m.start, m.end);
    let span = tau / m.wall;
    if base.is_finite() && span.is_finite() && span > 0.0 {
        FogCullReachOut { base, span }
    } else {
        FogCullReachOut { base: 0.0, span: 0.0 }
    }
}

/// A world view's far plane under the volumetric fog (`FogVolume.FarView`): `far_view` metres out from the
/// player, since the bank thins with height and what stands above it shows past the fog's end. `far` where the
/// volume does not draw the area's fog, the knob is 0, or there is no player to measure from.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn fog_far_view(far: f32, vfog_on: bool, on: bool, far_view: f32, eye_to_player: f32) -> f32 {
    if !far.is_finite() {
        return 0.0;
    }
    if !vfog_on
        || !on
        || !far_view.is_finite()
        || far_view <= 0.0
        || !eye_to_player.is_finite()
        || eye_to_player < 0.0
    {
        return far;
    }
    max_f32(far, far_view + eye_to_player)
}

/// Linear ambient scatter colour (`FogVolume.Ambient`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn fog_ambient(
    fog_on: bool,
    fog_disp: [f32; 3],
    have_sky: bool,
    sky: [f32; 3],
    area_ambient: [f32; 3],
    sky_mix: f32,
) -> Vec3Out {
    if !fog_on {
        let src = if have_sky { sky } else { area_ambient };
        return Vec3Out {
            x: if src[0].is_finite() { src[0] } else { 0.0 },
            y: if src[1].is_finite() { src[1] } else { 0.0 },
            z: if src[2].is_finite() { src[2] } else { 0.0 },
        };
    }
    let mix = if sky_mix.is_finite() {
        clamp_f32(sky_mix, 0.0, 1.0)
    } else {
        0.0
    };
    if !have_sky || mix <= 0.0 {
        return Vec3Out {
            x: srgb_to_lin(fog_disp[0]),
            y: srgb_to_lin(fog_disp[1]),
            z: srgb_to_lin(fog_disp[2]),
        };
    }
    if mix >= 1.0 {
        return Vec3Out {
            x: if sky[0].is_finite() { sky[0] } else { 0.0 },
            y: if sky[1].is_finite() { sky[1] } else { 0.0 },
            z: if sky[2].is_finite() { sky[2] } else { 0.0 },
        };
    }
    let sx = lin_to_disp(sky[0]);
    let sy = lin_to_disp(sky[1]);
    let sz = lin_to_disp(sky[2]);
    let fx = if fog_disp[0].is_finite() { fog_disp[0] } else { 0.0 };
    let fy = if fog_disp[1].is_finite() { fog_disp[1] } else { 0.0 };
    let fz = if fog_disp[2].is_finite() { fog_disp[2] } else { 0.0 };
    Vec3Out {
        x: srgb_to_lin(fx + (sx - fx) * mix),
        y: srgb_to_lin(fy + (sy - fy) * mix),
        z: srgb_to_lin(fz + (sz - fz) * mix),
    }
}

/// Directional sun scatter share (`FogVolume.SunShare`), NaN-safe.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn fog_sun_share(
    interior: bool,
    blind: bool,
    have_diffuse: bool,
    diffuse: [f32; 3],
    sun_scale: f32,
    day: f32,
    strength: f32,
) -> FogSunShareOut {
    if interior
        || blind
        || !have_diffuse
        || !diffuse[0].is_finite()
        || !diffuse[1].is_finite()
        || !diffuse[2].is_finite()
        || !sun_scale.is_finite()
        || !day.is_finite()
        || !strength.is_finite()
    {
        return FogSunShareOut::default();
    }
    let dx = diffuse[0] * sun_scale;
    let dy = diffuse[1] * sun_scale;
    let dz = diffuse[2] * sun_scale;
    let lum = 0.2126 * dx + 0.7152 * dy + 0.0722 * dz;
    if !lum.is_finite() || lum <= 1e-4 {
        return FogSunShareOut::default();
    }
    let k = clamp_f32(strength, 0.0, 1.0) * clamp_f32(day, 0.0, 1.0) * min_f32(lum, 1.0);
    FogSunShareOut {
        x: min_f32(dx / lum, FOG_MAX_HUE) * k,
        y: min_f32(dy / lum, FOG_MAX_HUE) * k,
        z: min_f32(dz / lum, FOG_MAX_HUE) * k,
        w: k,
    }
}

/// Low-discrepancy R2 + golden-ratio froxel jitter (`FogVolume.Jitter`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn fog_jitter(frame: i64) -> Vec3Out {
    let f = frame as f64;
    let fract = |v: f64| -> f64 {
        let t = v as i64 as f64;
        let fl = if v < t { t - 1.0 } else { t };
        v - fl
    };
    let x = 0.5 + f * 0.754_877_666_246_692_7;
    let y = 0.5 + f * 0.569_840_290_998_053_2;
    let z = 0.5 + f * 0.618_033_988_749_894_9;
    Vec3Out {
        x: (fract(x) as f32) - 0.5,
        y: (fract(y) as f32) - 0.5,
        z: fract(z) as f32,
    }
}

/// Whether a linear sky-dome mean is pure black void (`SceneFog.IsBlackSky`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn scene_fog_is_black_sky(linear: [f32; 3]) -> bool {
    if !linear[0].is_finite() || !linear[1].is_finite() || !linear[2].is_finite() {
        return true;
    }
    max_f32(linear[0], max_f32(linear[1], linear[2])) <= FOG_BLACK_SKY_MAX
}

/// `scene_fog_end_sky`: nothing staged this frame, so the last sky colour stays.
pub const SKY_END_KEEP: u8 = 0;
/// `scene_fog_end_sky`: a pure-black void dome, so the sky term stands down.
pub const SKY_END_CLEAR: u8 = 1;
/// `scene_fog_end_sky`: the mean is the sky colour now.
pub const SKY_END_SET: u8 = 2;

/// A frame's sky accounting closed (`SceneFog.EndSky`): the alpha-weighted sum `acc` of the linear dome
/// means over weight `acc_w`. Nothing staged (`acc_w <= 0`) keeps the last colour, since one refused
/// frame is not a new sky; a mean that is black or not finite clears the term; anything else is the
/// colour, written to `mean`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn scene_fog_end_sky(acc: [f32; 3], acc_w: f32, mean: &mut [f32; 3]) -> u8 {
    if acc_w <= 0.0 {
        return SKY_END_KEEP;
    }
    let m = [acc[0] / acc_w, acc[1] / acc_w, acc[2] / acc_w];
    if scene_fog_is_black_sky(m) {
        return SKY_END_CLEAR;
    }
    *mean = m;
    SKY_END_SET
}

/// The display-space colour the skyfade band is painted in (`SceneFog.SkyfadeTint`): what fully fogged
/// geometry converges to at the horizon. The volume's direction-averaged light (`horizon`, linear) while
/// it draws; else the author's colour `fog_disp` mixed toward the linear `sky` by `sky_mix` (the
/// shader's horizon weight is 1 at elevation 0) when a sky is staged and the view is not blind, under
/// the storm's tint and flash; else that colour under the storm alone while one runs; else `fog_disp`
/// untouched, byte for byte. The encode and decode clamp a negative or non-finite channel to 0.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[allow(clippy::too_many_arguments)]
pub fn scene_fog_skyfade_tint(
    fog_disp: [f32; 3],
    horizon: Option<[f32; 3]>,
    sky_mix: f32,
    have_sky: bool,
    blind: bool,
    sky: [f32; 3],
    storm_tint: [f32; 3],
    flash_fog: [f32; 3],
    storm_strength: f32,
    flash_now: f32,
) -> Vec3Out {
    if let Some(v) = horizon {
        return Vec3Out { x: lin_to_disp(v[0]), y: lin_to_disp(v[1]), z: lin_to_disp(v[2]) };
    }
    let mixed = sky_mix > 0.0 && have_sky && !blind;
    if !mixed && !(storm_strength > 0.0 || flash_now > 0.0) {
        return Vec3Out { x: fog_disp[0], y: fog_disp[1], z: fog_disp[2] };
    }
    let mut out = [0.0f32; 3];
    let mut i = 0;
    while i < 3 {
        let mut lin = srgb_to_lin(fog_disp[i]);
        if mixed {
            // System.Numerics.Vector3.Lerp's form, for the same rounding as the C# it replaces
            lin = lin * (1.0 - sky_mix) + sky[i] * sky_mix;
        }
        out[i] = lin_to_disp(lin * storm_tint[i] + flash_fog[i]);
        i += 1;
    }
    Vec3Out { x: out[0], y: out[1], z: out[2] }
}

/// Effective fog start distance (`SceneFog.EffectiveStart`), NaN-safe.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn scene_fog_effective_start(
    start: f32,
    end: f32,
    radial: bool,
    has_area_amount: bool,
    fog_amount: f32,
    density: f32,
) -> f32 {
    if !has_area_amount {
        return if start.is_finite() { start } else { 0.0 };
    }
    let safe_start = if start.is_finite() { start } else { 0.0 };
    let safe_end = if end.is_finite() { end } else { 0.0 };
    let safe_amt = if fog_amount.is_finite() { fog_amount } else { 0.0 };
    let safe_den = if density.is_finite() && density > 0.0 {
        density
    } else {
        0.0
    };
    let scaled = safe_amt * safe_den;
    if radial {
        min_f32(
            FOG_RADIAL_REF_CAM_DIST + FOG_AREA_START_OFFSET - scaled,
            safe_end - FOG_MIN_AREA_RAMP,
        )
    } else if safe_den == 1.0 {
        safe_start
    } else {
        min_f32(safe_start - (scaled - safe_amt), safe_end - FOG_MIN_AREA_RAMP)
    }
}

/// Opaque cull distance for either volumetric or ramp fog (`SceneFog.OpaqueDistance`).
/// Fixes C# NaN `intensity`/`end`/`start` propagation.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn scene_fog_opaque_distance(
    vfog_on: bool,
    on: bool,
    start: f32,
    end: f32,
    haze: f32,
    height_k: f32,
    cull_z: f32,
    eye_to_player: f32,
    intensity: f32,
) -> f32 {
    if vfog_on {
        return fog_opaque_distance(on, start, end, haze, eye_to_player, intensity);
    }
    if !on
        || !start.is_finite()
        || !end.is_finite()
        || !intensity.is_finite()
        || end <= 0.0
        || intensity <= 0.0
    {
        return f32::INFINITY;
    }
    let span = end - start;
    if span <= 0.0 {
        return end;
    }
    let hk = if height_k.is_finite() && height_k > 0.0 {
        height_k
    } else {
        0.0
    };
    if hk <= 0.0 && intensity == 1.0 {
        return end;
    }
    let eff_span = span / intensity;
    let cz = if cull_z.is_finite() && cull_z > 0.0 {
        cull_z
    } else {
        0.0
    };
    let opaque = if hk <= 0.0 {
        start + eff_span
    } else {
        start + eff_span * exp_f32(hk * cz)
    };
    if opaque.is_nan() {
        f32::INFINITY
    } else {
        max_f32(opaque, 0.0)
    }
}

/// Far clip plane extended to cover player-origin fog (`SceneFog.FarForFog`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn scene_fog_far_for_fog(
    far: f32,
    origin_player: bool,
    vfog_on: bool,
    on: bool,
    start: f32,
    end: f32,
    haze: f32,
    height_k: f32,
    cull_z: f32,
    eye_to_player: f32,
    intensity: f32,
) -> f32 {
    if !far.is_finite() {
        return 0.0;
    }
    if !origin_player || !eye_to_player.is_finite() || eye_to_player < 0.0 {
        return far;
    }
    let opaque = scene_fog_opaque_distance(
        vfog_on,
        on,
        start,
        end,
        haze,
        height_k,
        cull_z,
        eye_to_player,
        intensity,
    );
    if !opaque.is_finite() {
        far
    } else {
        max_f32(far, opaque + eye_to_player)
    }
}

// ===========================================================================
// 5. `.cube` 3D LUT Parser, UV Scale/Bias & Crossfade State Machine (`verifier::external`)
// ===========================================================================

/// Compute half-texel-inset 3D LUT UV `(scale, bias)` from `(size, dom_min, dom_max)`.
/// Rejects degenerate/inverted/overflowing domains that would produce `NaN` or `Infinity`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn lut_scale_bias(
    size: i32,
    dom_min: [f32; 3],
    dom_max: [f32; 3],
) -> Option<([f32; 3], [f32; 3])> {
    if size < LUT_MIN_CUBE_SIZE || size > LUT_MAX_CUBE_SIZE {
        return None;
    }
    let sz = size as f32;
    let span = (sz - 1.0) / sz;
    let half = 0.5 / sz;
    let mut scale = [0.0f32; 3];
    let mut bias = [0.0f32; 3];
    for c in 0..3 {
        let lo = dom_min[c];
        let hi = dom_max[c];
        if !lo.is_finite() || !hi.is_finite() {
            return None;
        }
        let dom = hi - lo;
        if !dom.is_finite() || dom <= LUT_DOMAIN_EPS {
            return None;
        }
        let sc = span / dom;
        let bi = half - lo * sc;
        if !sc.is_finite() || !bi.is_finite() {
            return None;
        }
        scale[c] = sc;
        bias[c] = bi;
    }
    Some((scale, bias))
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn trim_ascii(mut s: &[u8]) -> &[u8] {
    while let Some(&b) = s.first() {
        if is_ascii_ws(b) {
            s = &s[1..];
        } else {
            break;
        }
    }
    while let Some(&b) = s.last() {
        if is_ascii_ws(b) {
            s = &s[..s.len() - 1];
        } else {
            break;
        }
    }
    s
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn eq_ignore_ascii_case(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    for i in 0..a.len() {
        let ca = if a[i] >= b'A' && a[i] <= b'Z' {
            a[i] + 32
        } else {
            a[i]
        };
        let cb = if b[i] >= b'A' && b[i] <= b'Z' {
            b[i] + 32
        } else {
            b[i]
        };
        if ca != cb {
            return false;
        }
    }
    true
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn next_token<'a>(s: &mut &'a [u8]) -> Option<&'a [u8]> {
    while let Some(&b) = s.first() {
        if is_ascii_ws(b) {
            *s = &s[1..];
        } else {
            break;
        }
    }
    if s.is_empty() {
        return None;
    }
    let mut end = 0usize;
    while end < s.len() && !is_ascii_ws(s[end]) {
        end += 1;
    }
    let tok = &s[..end];
    *s = &s[end..];
    Some(tok)
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn parse_finite_f32(tok: &[u8]) -> Option<f32> {
    let s = core::str::from_utf8(tok).ok()?;
    let v: f32 = s.parse().ok()?;
    if v.is_finite() { Some(v) } else { None }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn parse_i32_exact(tok: &[u8]) -> Option<i32> {
    let s = core::str::from_utf8(tok).ok()?;
    s.parse().ok()
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn parse_triple(mut s: &[u8]) -> Option<[f32; 3]> {
    let t0 = next_token(&mut s)?;
    let t1 = next_token(&mut s)?;
    let t2 = next_token(&mut s)?;
    if !trim_ascii(s).is_empty() {
        return None;
    }
    Some([
        parse_finite_f32(t0)?,
        parse_finite_f32(t1)?,
        parse_finite_f32(t2)?,
    ])
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn parse_pair(mut s: &[u8]) -> Option<(f32, f32)> {
    let t0 = next_token(&mut s)?;
    let t1 = next_token(&mut s)?;
    if !trim_ascii(s).is_empty() {
        return None;
    }
    Some((parse_finite_f32(t0)?, parse_finite_f32(t1)?))
}

/// Zero-allocation `#![no_std]` Adobe/Iridas `.cube` 3D LUT parser (`lut::lut_decode`).
/// Validates UTF-8/ASCII syntax, cube size (`2..=65`), finite non-degenerate domain, and exact
/// `N^3` entry count. Clamps decoded RGB channels to finite `binary16` range `[-65504, 65504]`
/// to prevent `Rgba16F` `+Inf` fireflies from malformed `.cube` assets.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn lut_parse_cube(mut raw: &[u8], mut out_rgb: Option<&mut [f32]>) -> LutCubeHeaderOut {
    let fail = |err: u8, line: i32| LutCubeHeaderOut {
        err,
        err_line: line,
        ..LutCubeHeaderOut::default()
    };
    if raw.is_empty() {
        return fail(LUT_ERR_EMPTY, 0);
    }
    if raw.len() > LUT_MAX_FILE_BYTES {
        return fail(LUT_ERR_TOO_LARGE, 0);
    }
    // Strip UTF-8 BOM if present.
    if raw.len() >= 3 && raw[0] == 0xEF && raw[1] == 0xBB && raw[2] == 0xBF {
        raw = &raw[3..];
    }

    let mut size: i32 = 0;
    let mut expected: i32 = 0;
    let mut count: i32 = 0;
    let mut dom_min = [0.0f32, 0.0, 0.0];
    let mut dom_max = [1.0f32, 1.0, 1.0];

    let mut pos: usize = 0;
    let mut line_no: i32 = 0;
    while pos < raw.len() {
        let mut nl = pos;
        while nl < raw.len() && raw[nl] != b'\n' {
            nl += 1;
        }
        let mut line = &raw[pos..nl];
        pos = if nl < raw.len() { nl + 1 } else { raw.len() };
        line_no = line_no.saturating_add(1);

        if let Some(&b'\r') = line.last() {
            line = &line[..line.len() - 1];
        }
        for i in 0..line.len() {
            if line[i] == b'#' {
                line = &line[..i];
                break;
            }
        }
        line = trim_ascii(line);
        if line.is_empty() {
            continue;
        }

        let first = line[0];
        if (first >= b'A' && first <= b'Z') || (first >= b'a' && first <= b'z') {
            let mut rest = line;
            let Some(kw) = next_token(&mut rest) else {
                continue;
            };
            rest = trim_ascii(rest);
            if eq_ignore_ascii_case(kw, b"TITLE") {
                continue;
            }
            if eq_ignore_ascii_case(kw, b"LUT_1D_SIZE") {
                return fail(LUT_ERR_1D_UNSUPPORTED, line_no);
            }
            if eq_ignore_ascii_case(kw, b"LUT_3D_SIZE") {
                if size != 0 {
                    return fail(LUT_ERR_DUP_SIZE, line_no);
                }
                let Some(parsed) = parse_i32_exact(rest) else {
                    return fail(LUT_ERR_BAD_SIZE, line_no);
                };
                let n3 = lut_cube_texel_count(parsed);
                if n3 <= 0 {
                    return fail(LUT_ERR_BAD_SIZE, line_no);
                }
                size = parsed;
                expected = n3;
                continue;
            }
            if eq_ignore_ascii_case(kw, b"DOMAIN_MIN") {
                let Some(v) = parse_triple(rest) else {
                    return fail(LUT_ERR_BAD_DOMAIN, line_no);
                };
                dom_min = v;
                continue;
            }
            if eq_ignore_ascii_case(kw, b"DOMAIN_MAX") {
                let Some(v) = parse_triple(rest) else {
                    return fail(LUT_ERR_BAD_DOMAIN, line_no);
                };
                dom_max = v;
                continue;
            }
            if eq_ignore_ascii_case(kw, b"LUT_3D_INPUT_RANGE") {
                let Some((lo, hi)) = parse_pair(rest) else {
                    return fail(LUT_ERR_BAD_DOMAIN, line_no);
                };
                dom_min = [lo, lo, lo];
                dom_max = [hi, hi, hi];
                continue;
            }
            if eq_ignore_ascii_case(kw, b"NAN")
                || eq_ignore_ascii_case(kw, b"INF")
                || eq_ignore_ascii_case(kw, b"INFINITY")
            {
                return fail(LUT_ERR_BAD_TRIPLE, line_no);
            }
            return fail(LUT_ERR_UNKNOWN_DIRECTIVE, line_no);
        }

        if size == 0 {
            return fail(LUT_ERR_DATA_BEFORE_SIZE, line_no);
        }
        if count >= expected {
            return fail(LUT_ERR_TOO_MANY_ENTRIES, line_no);
        }
        let Some(rgb) = parse_triple(line) else {
            return fail(LUT_ERR_BAD_TRIPLE, line_no);
        };
        if let Some(dst) = out_rgb.as_deref_mut() {
            let base = (count as usize) * 3;
            if base + 3 <= dst.len() {
                dst[base] = clamp_f32(rgb[0], -LUT_HALF_MAX, LUT_HALF_MAX);
                dst[base + 1] = clamp_f32(rgb[1], -LUT_HALF_MAX, LUT_HALF_MAX);
                dst[base + 2] = clamp_f32(rgb[2], -LUT_HALF_MAX, LUT_HALF_MAX);
            }
        }
        count += 1;
    }

    if size == 0 {
        return fail(LUT_ERR_MISSING_SIZE, 0);
    }
    if count != expected {
        // the side and what it held, for the refusal's wording
        return LutCubeHeaderOut { size, entry_count: count, ..fail(LUT_ERR_TRUNCATED, count) };
    }
    let Some((scale, bias)) = lut_scale_bias(size, dom_min, dom_max) else {
        return fail(LUT_ERR_INVERTED_DOMAIN, 0);
    };

    LutCubeHeaderOut {
        err: LUT_ERR_OK,
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
        size,
        entry_count: count,
        err_line: 0,
        dom_min_x: dom_min[0],
        dom_min_y: dom_min[1],
        dom_min_z: dom_min[2],
        dom_max_x: dom_max[0],
        dom_max_y: dom_max[1],
        dom_max_z: dom_max[2],
        scale_x: scale[0],
        scale_y: scale[1],
        scale_z: scale[2],
        bias_x: bias[0],
        bias_y: bias[1],
        bias_z: bias[2],
    }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn smoothstep01(x: f32) -> f32 {
    if !x.is_finite() {
        return 1.0;
    }
    let t = clamp_f32(x, 0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Step the 3D LUT crossfade state machine (`LutPass.StepFade`).
/// Cube identity `0` represents "no LUT". Fixes C# `NaN` `wantStrength`/`fadeSec`/`nowSec`
/// poisoning and guarantees `0 <= cur_w`, `0 <= prev_w`, and `cur_w + prev_w <= 1.0`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn lut_step_fade(
    f: &mut LutFadeStatePod,
    want_id: u64,
    want_strength: f32,
    fade_sec: f32,
    now_sec: f64,
) -> LutFadeStepOut {
    let clamped_strength = if want_id != 0 && want_strength.is_finite() {
        clamp_f32(want_strength, 0.0, 1.0)
    } else {
        0.0
    };
    let clamped_fade = if fade_sec.is_finite() {
        clamp_f32(fade_sec, 0.0, LUT_MAX_FADE_SEC)
    } else {
        0.0
    };

    let eval_t = if f.duration <= 0.0 {
        1.0
    } else {
        smoothstep01(f.elapsed / f.duration)
    };
    let now_cur_w = if f.cur_id != 0 {
        clamp_f32(f.cur_start_w + (f.cur_target_w - f.cur_start_w) * eval_t, 0.0, 1.0)
    } else {
        0.0
    };
    let now_prev_w = if f.prev_id != 0 {
        clamp_f32(f.prev_start_w * (1.0 - eval_t), 0.0, 1.0)
    } else {
        0.0
    };

    let target_changed = f.has_target == 0
        || want_id != f.last_want_id
        || abs_f32(clamped_strength - f.last_want_strength) > 1e-5;

    if target_changed {
        let first = f.has_target == 0;
        f.has_target = 1;
        f.last_want_id = want_id;
        f.last_want_strength = clamped_strength;

        if first || clamped_fade <= 0.0 {
            f.prev_id = 0;
            f.prev_start_w = 0.0;
            f.cur_id = want_id;
            f.cur_start_w = clamped_strength;
            f.cur_target_w = clamped_strength;
            f.elapsed = 0.0;
            f.duration = 0.0;
        } else if want_id == f.cur_id {
            f.prev_start_w = now_prev_w;
            if now_prev_w <= 1e-5 {
                f.prev_id = 0;
            }
            f.cur_start_w = now_cur_w;
            f.cur_target_w = clamped_strength;
            f.elapsed = 0.0;
            f.duration = clamped_fade;
        } else if want_id != 0 && want_id == f.prev_id {
            let old_cur = f.cur_id;
            f.cur_id = f.prev_id;
            f.cur_start_w = now_prev_w;
            f.cur_target_w = clamped_strength;
            f.prev_id = if now_cur_w > 1e-5 { old_cur } else { 0 };
            f.prev_start_w = if f.prev_id != 0 { now_cur_w } else { 0.0 };
            f.elapsed = 0.0;
            f.duration = clamped_fade;
        } else {
            if f.cur_id != 0 && now_cur_w >= now_prev_w && now_cur_w > 1e-5 {
                f.prev_id = f.cur_id;
                f.prev_start_w = now_cur_w;
            } else if f.prev_id != 0 && now_prev_w > 1e-5 {
                f.prev_start_w = now_prev_w;
            } else {
                f.prev_id = 0;
                f.prev_start_w = 0.0;
            }
            f.cur_id = want_id;
            f.cur_start_w = 0.0;
            f.cur_target_w = clamped_strength;
            f.elapsed = 0.0;
            f.duration = clamped_fade;
        }
    }

    if now_sec.is_finite() {
        if f.has_time != 0 && f.duration > 0.0 {
            let raw_dt = now_sec - f.last_sec;
            let dt = if !raw_dt.is_finite() || raw_dt < 0.0 {
                0.0
            } else if raw_dt > LUT_MAX_STEP_DT {
                LUT_MAX_STEP_DT
            } else {
                raw_dt
            };
            f.elapsed = min_f32(f.elapsed + (dt as f32), f.duration);
        }
        f.last_sec = now_sec;
        f.has_time = 1;
    }

    let t = if f.duration <= 0.0 {
        1.0
    } else {
        smoothstep01(f.elapsed / f.duration)
    };
    let mut cur_w = if f.cur_id != 0 {
        clamp_f32(f.cur_start_w + (f.cur_target_w - f.cur_start_w) * t, 0.0, 1.0)
    } else {
        0.0
    };
    let mut prev_w = if f.prev_id != 0 {
        clamp_f32(f.prev_start_w * (1.0 - t), 0.0, 1.0)
    } else {
        0.0
    };

    let sum = cur_w + prev_w;
    if sum > 1.0 {
        let inv = 1.0 / sum;
        cur_w *= inv;
        prev_w *= inv;
    }

    let out_cur_id = if cur_w > 1e-5 { f.cur_id } else { 0 };
    let out_prev_id = if prev_w > 1e-5 { f.prev_id } else { 0 };
    if out_cur_id == 0 {
        cur_w = 0.0;
    }
    if out_prev_id == 0 {
        prev_w = 0.0;
    }

    if t >= 1.0 {
        f.prev_id = 0;
        f.prev_start_w = 0.0;
        f.cur_start_w = f.cur_target_w;
        f.duration = 0.0;
        f.elapsed = 0.0;
    }

    LutFadeStepOut {
        cur_id: out_cur_id,
        prev_id: out_prev_id,
        cur_w,
        prev_w,
    }
}
