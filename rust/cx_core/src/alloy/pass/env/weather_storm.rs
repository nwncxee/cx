//! Weather & Storm (`Weather`, `Weather.Storm`, `Weather.StormColor`, `Weather.Cover`,
//! `Weather.Shelter`, `Weather.Esm`, `Weather.Draw`): Verus-verified row tables, storm budgets,
//! thunder queue slotting, shelter/ESM sizing, and NaN-safe lightning/mood/color-grading kernels.

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

use crate::math::{
    abs_f32, clamp_f32, cos_f32, exp_f32, max_f32, min_f32, sin_f32, sqrt_f32, v3_cross, v3_dist,
    v3_dot, v3_len,
};

use super::types::*;

// ===========================================================================
// Verus-Verified Integer & State-Machine Core
// ===========================================================================

/// Bounds-checked `weathertypes.2da` row -> weather kind lookup (`Weather.KindOf`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(k =>
    requires
        forall|i: int| 0 <= i < WEATHER_MAX_ROWS as int ==> spec_weather_kind_valid(kinds@[i]),
    ensures
        spec_weather_kind_valid(k),
        (row as usize) >= WEATHER_MAX_ROWS ==> k == WEATHER_KIND_NONE,
        (row as usize) < WEATHER_MAX_ROWS ==> k == kinds@[row as int],
))]
pub const fn weather_kind_of(kinds: &[u8; WEATHER_MAX_ROWS], row: u8) -> u8 {
    let idx = row as usize;
    if idx < WEATHER_MAX_ROWS {
        kinds[idx]
    } else {
        WEATHER_KIND_NONE
    }
}

/// Parse a comma-separated list of positive `weathertypes.2da` row indices (`1..32`) into `kinds`.
/// Preserves validity of all 32 entries and leaves row `0` untouched.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    requires
        spec_weather_kind_valid(kind),
        forall|i: int| 0 <= i < WEATHER_MAX_ROWS as int ==> spec_weather_kind_valid(old(kinds)@[i]),
    ensures
        forall|i: int| 0 <= i < WEATHER_MAX_ROWS as int ==> spec_weather_kind_valid(final(kinds)@[i]),
        final(kinds)@[0] == old(kinds)@[0],
))]
pub fn weather_parse_row_list(raw: &[u8], kind: u8, kinds: &mut [u8; WEATHER_MAX_ROWS]) {
    let n = raw.len();
    let mut pos: usize = 0;
    while pos < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                pos <= n,
                n == raw.len(),
                spec_weather_kind_valid(kind),
                forall|i: int| 0 <= i < WEATHER_MAX_ROWS as int ==> spec_weather_kind_valid(kinds@[i]),
                kinds@[0] == old(kinds)@[0],
            ]);
            verus_builtin::decreases(n - pos);
        });
        // Skip commas and ASCII whitespace.
        #[cfg(verus_keep_ghost)]
        let iter_start = pos;
        while pos < n && (raw[pos] == b',' || raw[pos] == b' ' || raw[pos] == b'\t' || raw[pos] == b'\r' || raw[pos] == b'\n') {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([iter_start <= pos, pos <= n, n == raw.len()]);
                verus_builtin::decreases(n - pos);
            });
            pos += 1;
        }
        if pos >= n {
            break;
        }
        let start = pos;
        let mut end = pos;
        while pos < n && raw[pos] != b',' {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    start < n,
                    raw@[start as int] != b',',
                    start <= end,
                    end <= pos,
                    pos <= n,
                    n == raw.len(),
                ]);
                verus_builtin::decreases(n - pos);
            });
            if raw[pos] != b' ' && raw[pos] != b'\t' && raw[pos] != b'\r' && raw[pos] != b'\n' {
                end = pos + 1;
            }
            pos += 1;
        }
        // Parse unsigned decimal digits in `raw[start..end]`.
        let mut ok = end > start;
        let mut val: u32 = 0;
        let mut i = start;
        while i < end {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([start <= i, i <= end, end <= n, n == raw.len(), val <= 100u32]);
                verus_builtin::decreases(end - i);
            });
            let b = raw[i];
            if b >= b'0' && b <= b'9' {
                let d = (b - b'0') as u32;
                if val < 10 {
                    val = val * 10 + d;
                } else {
                    val = 100;
                    ok = false;
                }
            } else {
                ok = false;
            }
            i += 1;
        }
        if ok && val > 0 && val < WEATHER_MAX_ROWS as u32 {
            kinds[val as usize] = kind;
        }
    }
}

/// Where precipitation draws under FSR or TAA (`Weather.DrawsWhere`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(site =>
    ensures
        fsr ==> site == WEATHER_SITE_AFTER_UPSCALE,
        (!fsr && taa) ==> site == WEATHER_SITE_AFTER_TAA,
        (!fsr && !taa) ==> site == WEATHER_SITE_SCENE,
))]
pub const fn weather_draws_where(fsr: bool, taa: bool) -> u8 {
    if fsr {
        WEATHER_SITE_AFTER_UPSCALE
    } else if taa {
        WEATHER_SITE_AFTER_TAA
    } else {
        WEATHER_SITE_SCENE
    }
}

/// Whether precipitation writes motion vectors (`Weather.MotionWanted`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        ok <==> (taa && !fsr && !late),
))]
pub const fn weather_motion_wanted(fsr: bool, taa: bool, late: bool) -> bool {
    taa && !fsr && !late
}

/// Bimodal snow field side clamped to `[0, WEATHER_SNOW_FIELD_MAX]` (`Weather.EsmSizeFor`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(s =>
    ensures
        0 <= s && s <= WEATHER_SNOW_FIELD_MAX,
        map_size <= 0 ==> s == 0,
        map_size > WEATHER_SNOW_FIELD_MAX ==> s == WEATHER_SNOW_FIELD_MAX,
        (0 < map_size && map_size <= WEATHER_SNOW_FIELD_MAX) ==> s == map_size,
))]
pub const fn weather_esm_size_for(map_size: i32) -> i32 {
    if map_size <= 0 {
        0
    } else if map_size > WEATHER_SNOW_FIELD_MAX {
        WEATHER_SNOW_FIELD_MAX
    } else {
        map_size
    }
}

/// Shelter cache side clamped to `[0, WEATHER_SHELTER_SIZE_MAX]`, or `0` when disabled.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(s =>
    ensures
        0 <= s && s <= WEATHER_SHELTER_SIZE_MAX,
        (!cache_on || map_size <= 0) ==> s == 0,
        (cache_on && map_size > WEATHER_SHELTER_SIZE_MAX) ==> s == WEATHER_SHELTER_SIZE_MAX,
))]
pub const fn weather_shelter_size_for(cache_on: bool, map_size: i32) -> i32 {
    if !cache_on || map_size <= 0 {
        0
    } else if map_size > WEATHER_SHELTER_SIZE_MAX {
        WEATHER_SHELTER_SIZE_MAX
    } else {
        map_size
    }
}

/// Clamp shelter edge tap count to `1..=WEATHER_EDGE_TAPS_MAX (12)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(t =>
    ensures
        1 <= t && t <= WEATHER_EDGE_TAPS_MAX,
))]
pub const fn weather_edge_taps_clamp(taps: i32) -> i32 {
    if taps < 1 {
        1
    } else if taps > WEATHER_EDGE_TAPS_MAX {
        WEATHER_EDGE_TAPS_MAX
    } else {
        taps
    }
}

/// Effective thunderstorm lightning chance clamped strictly to `0..=100` (`Weather.EffectiveStormChance`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(c =>
    ensures
        0 <= c && c <= 100,
        (override_chance > 0 && override_chance <= 100) ==> c == override_chance,
        override_chance > 100 ==> c == 100,
        (override_chance <= 0 && area_chance <= 100) ==> c == area_chance as i32,
))]
pub const fn storm_effective_chance(override_chance: i32, area_chance: u8) -> i32 {
    let raw = if override_chance > 0 {
        override_chance
    } else {
        area_chance as i32
    };
    if raw < 0 {
        0
    } else if raw > 100 {
        100
    } else {
        raw
    }
}

/// Xorshift32 PRNG step matching `Weather.NextU32` — always produces a non-zero state.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
    ensures
        out != 0u32,
))]
pub fn storm_next_u32(rng: u32) -> u32 {
    let x0: u32 = if rng == 0 { 0x9E37_79B9u32 } else { rng };
    let x1 = x0 ^ (x0 << 13u32);
    let x2 = x1 ^ (x1 >> 17u32);
    let x3 = x2 ^ (x2 << 5u32);
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(x1 != 0u32) by(bit_vector)
            requires x0 != 0u32, x1 == (x0 ^ (x0 << 13u32));
        assert(x2 != 0u32) by(bit_vector)
            requires x1 != 0u32, x2 == (x1 ^ (x1 >> 17u32));
        assert(x3 != 0u32) by(bit_vector)
            requires x2 != 0u32, x3 == (x2 ^ (x2 << 5u32));
    }
    x3
}

/// Clamp multi-stroke lightning return count into `2..=STORM_MAX_STROKES (4)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(s =>
    ensures
        2 <= s && s <= STORM_MAX_STROKES,
))]
pub const fn storm_clamp_stroke_count(raw: i32) -> usize {
    if raw < 2 {
        2
    } else if raw > STORM_MAX_STROKES as i32 {
        STORM_MAX_STROKES
    } else {
        raw as usize
    }
}

/// True iff another bolt segment fits inside the `STORM_MAX_SEGS (256)` cap.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        ok <==> count < STORM_MAX_SEGS,
))]
pub const fn storm_can_append_seg(count: usize) -> bool {
    count < STORM_MAX_SEGS
}

/// Checked segment counter increment bounded by `STORM_MAX_SEGS (256)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(next =>
    requires
        count <= STORM_MAX_SEGS,
    ensures
        next <= STORM_MAX_SEGS,
        count < STORM_MAX_SEGS ==> next == count + 1,
        count == STORM_MAX_SEGS ==> next == STORM_MAX_SEGS,
))]
pub const fn storm_seg_budget_next(count: usize) -> usize {
    if count < STORM_MAX_SEGS {
        count + 1
    } else {
        STORM_MAX_SEGS
    }
}

/// Find the first free slot (`active[i] == 0`) in the 4-entry thunder queue, or `-1` if full.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(slot =>
    ensures
        slot == -1 || (0 <= slot && (slot as usize) < STORM_THUNDER_CAP && active@[slot as int] == 0),
        slot == -1 ==> (forall|k: int| 0 <= k < STORM_THUNDER_CAP as int ==> active@[k] != 0),
))]
pub fn storm_thunder_slot_find(active: &[i32; STORM_THUNDER_CAP]) -> i32 {
    let mut i: usize = 0;
    while i < STORM_THUNDER_CAP {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= STORM_THUNDER_CAP,
                forall|k: int| 0 <= k < i as int ==> active@[k] != 0,
            ]);
            verus_builtin::decreases(STORM_THUNDER_CAP - i);
        });
        if active[i] == 0 {
            return i as i32;
        }
        i += 1;
    }
    -1
}

/// Cooldown tick step in integer milliseconds: guarantees monotonic decrease to `0`, never underflowing.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        rem_ms >= 0,
        dt_ms >= 0,
    ensures
        0 <= r && r <= rem_ms,
        dt_ms >= rem_ms ==> r == 0,
        dt_ms < rem_ms ==> r == rem_ms - dt_ms,
))]
pub const fn storm_cooldown_step_ms(rem_ms: i32, dt_ms: i32) -> i32 {
    if dt_ms >= rem_ms {
        0
    } else {
        rem_ms - dt_ms
    }
}

// ===========================================================================
// Verus End-to-End Proofs
// ===========================================================================

#[cfg(verus_keep_ghost)]
verus! {
    /// Proves that appending any storm bolt segment respects `STORM_MAX_SEGS` (256)
    /// and that the worst-case forked tree (32 trunk + 8*8 branches + 8*2*4 twigs = 160) fits.
    pub fn prove_storm_seg_cap_never_overflows(count: usize) -> (next: usize)
        requires
            count <= STORM_MAX_SEGS,
        ensures
            next <= STORM_MAX_SEGS,
            (1usize << STORM_TRUNK_LEVELS) + 8usize * (1usize << STORM_BRANCH_LEVELS)
                + 8usize * 2usize * (1usize << STORM_TWIG_LEVELS) <= STORM_MAX_SEGS,
    {
        proof {
            assert((1usize << 5usize) == 32usize) by(bit_vector);
            assert((1usize << 3usize) == 8usize) by(bit_vector);
            assert((1usize << 2usize) == 4usize) by(bit_vector);
        }
        storm_seg_budget_next(count)
    }

    /// Proves storm chance clamping, stroke count clamping, and monotonic cooldown countdown.
    pub fn prove_storm_cooldown_and_chance_bounds(
        override_chance: i32,
        area_chance: u8,
        raw_strokes: i32,
        rem_ms: i32,
        dt_ms: i32,
    ) -> (out: (i32, usize, i32))
        requires
            rem_ms >= 0,
            dt_ms >= 0,
        ensures
            0 <= out.0 <= 100,
            2 <= out.1 <= STORM_MAX_STROKES,
            0 <= out.2 <= rem_ms,
    {
        let c = storm_effective_chance(override_chance, area_chance);
        let s = storm_clamp_stroke_count(raw_strokes);
        let r = storm_cooldown_step_ms(rem_ms, dt_ms);
        (c, s, r)
    }

    /// Proves `weather_kind_of` is total and valid for every byte row index `0..=255`.
    pub fn prove_weather_row_bounds(kinds: &[u8; WEATHER_MAX_ROWS], row: u8) -> (k: u8)
        requires
            forall|i: int| 0 <= i < WEATHER_MAX_ROWS as int ==> spec_weather_kind_valid(kinds@[i]),
        ensures
            spec_weather_kind_valid(k),
    {
        weather_kind_of(kinds, row)
    }
}

// ===========================================================================
// NaN-Safe Floating-Point Kernels (External to Verus)
// ===========================================================================

/// Normalize engine `SetWeather` percentage (`0..100`) to `0..1`, rejecting `NaN`/`Inf`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
pub fn weather_clamp_density_pct(raw_pct: f32) -> f32 {
    if !raw_pct.is_finite() || raw_pct <= 0.0 {
        0.0
    } else if raw_pct >= 100.0 {
        1.0
    } else {
        raw_pct / 100.0
    }
}

/// Far veil share in fog froxels (`Weather.VeilShare`), NaN-safe and strictly in `[0, 1]`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
pub fn weather_veil_share(active: bool, kind: u8, density: f32, density_scale: f32) -> f32 {
    if !active || kind == WEATHER_KIND_NONE || !density.is_finite() || density <= 0.0 || !density_scale.is_finite() {
        return 0.0;
    }
    let scale = if kind == WEATHER_KIND_SNOW { 0.5 } else { 1.0 };
    clamp01_finite(density * density_scale * scale)
}

/// Unit wind-tilted precipitation fall vector (`Weather.Tick`), safe on `NaN`/`Inf` wind.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
pub fn weather_compute_fall(wind: EnvVec2, wind_lean: f32) -> EnvVec3 {
    let lean = if wind_lean.is_finite() && wind_lean > 0.0 { wind_lean } else { 0.0 };
    let wx = if wind.x.is_finite() { clamp_f32(wind.x * lean, -1000.0, 1000.0) } else { 0.0 };
    let wy = if wind.y.is_finite() { clamp_f32(wind.y * lean, -1000.0, 1000.0) } else { 0.0 };
    let inv = 1.0 / sqrt_f32(wx * wx + wy * wy + 1.0);
    EnvVec3 {
        x: wx * inv,
        y: wy * inv,
        z: -inv,
    }
}

/// Advance wrapped precipitation fall phase & wobble clock (`Weather.Tick`).
/// Fixes NaN/negative-dt wrap poisoning via Euclidean modulo.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
pub fn weather_step_phase(phase: f64, wobble: f32, dt: f32, speed: f32) -> WeatherPhaseOut {
    let safe_phase = if phase.is_finite() { phase } else { 0.0 };
    let safe_wobble = if wobble.is_finite() { wobble } else { 0.0 };
    let safe_dt = if dt.is_finite() && dt > 0.0 { min_f32(dt, 0.25) } else { 0.0 };
    let safe_speed = if speed.is_finite() && speed > 0.0 { speed } else { 0.0 };
    WeatherPhaseOut {
        phase: wrap_f64(safe_phase + (safe_dt as f64) * (safe_speed as f64), WEATHER_PHASE_WRAP),
        wobble: wrap_f32(safe_wobble + safe_dt, WEATHER_WOBBLE_WRAP),
        _pad: 0,
    }
}

/// Hysteresis-latched cover bake direction (`Weather.CoverDir`), NaN-safe.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn weather_cover_dir_update(
    is_snow: bool,
    fall: EnvVec3,
    snow_angle_deg: f32,
    state: &mut CoverDirStatePod,
) -> EnvVec3 {
    let safe_fall = if v3_finite(fall) && (fall.x * fall.x + fall.y * fall.y + fall.z * fall.z) > 1e-8 {
        fall
    } else {
        EnvVec3 { x: 0.0, y: 0.0, z: -1.0 }
    };
    if !is_snow {
        let dot = safe_fall.x * state.rain_dir.x + safe_fall.y * state.rain_dir.y + safe_fall.z * state.rain_dir.z;
        if state.has_rain == 0 || !dot.is_finite() || dot < RAIN_DIR_COS_TOL {
            state.rain_dir = safe_fall;
            state.has_rain = 1;
        }
        return state.rain_dir;
    }
    let h_sq = safe_fall.x * safe_fall.x + safe_fall.y * safe_fall.y;
    let h = if h_sq < 1e-6 || !h_sq.is_finite() {
        EnvVec2 { x: 1.0, y: 0.0 }
    } else {
        let inv = 1.0 / sqrt_f32(h_sq);
        EnvVec2 { x: safe_fall.x * inv, y: safe_fall.y * inv }
    };
    let tilt = clamp_finite(snow_angle_deg, 0.0, 45.0, 3.0);
    let h_dot = h.x * state.snow_horiz.x + h.y * state.snow_horiz.y;
    if state.has_snow == 0
        || abs_f32(tilt - state.snow_tilt) > 0.01
        || !h_dot.is_finite()
        || h_dot < SNOW_DIR_COS_TOL
    {
        let a = tilt * core::f32::consts::PI / 180.0;
        let sa = sin_f32(a);
        let ca = cos_f32(a);
        state.snow_horiz = h;
        state.snow_tilt = tilt;
        state.has_snow = 1;
        state.snow_dir = EnvVec3 {
            x: h.x * sa,
            y: h.y * sa,
            z: -ca,
        };
    }
    state.snow_dir
}

/// Rain shelter bake uniform parameters (`Weather.ShelterParams`), NaN-safe.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
pub fn weather_shelter_params(cover_range: f32, cover_soft: f32, edge_break: f32) -> EnvVec4 {
    let radius = if cover_range.is_finite() && cover_range > 1.0 { cover_range } else { 1.0 };
    let soft = if cover_soft.is_finite() && cover_soft > 0.0 { cover_soft } else { 0.0 };
    let brk = clamp01_finite(edge_break);
    EnvVec4 {
        x: 0.5 / radius,
        y: max_f32(soft * EDGE_KERNEL_SHARE, EDGE_KERNEL_MIN_M),
        z: brk,
        w: 0.0,
    }
}

/// Advance smoothed storm strength in `[0, 1]` (`Weather.StepStorm`), fixing NaN/negative `dt` poisoning.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn storm_step_strength(
    strength: f32,
    active: bool,
    density: f32,
    chance: i32,
    dt: f32,
    instant_arrive: bool,
) -> f32 {
    let cur = clamp01_finite(strength);
    let d = clamp01_finite(density);
    let c = storm_effective_chance(chance, 0) as f32;
    let target = if active {
        clamp01_finite(d * (0.45 + 0.55 * (c / 100.0)))
    } else {
        0.0
    };
    if active && cur == 0.0 && instant_arrive {
        return target;
    }
    if !dt.is_finite() || dt <= 0.0 {
        return cur;
    }
    let tau = if target > cur { STORM_RAMP_IN_SEC } else { STORM_RAMP_OUT_SEC };
    let alpha = clamp01_finite(dt / tau);
    let mut next = cur + (target - cur) * alpha;
    if !next.is_finite() || (next < 0.001 && target == 0.0) {
        next = 0.0;
    }
    clamp01_finite(next)
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
fn srgb_to_linear_v3(disp: EnvVec3) -> EnvVec3 {
    EnvVec3 {
        x: pow_f32(max_f32(if disp.x.is_finite() { disp.x } else { 0.0 }, 0.0), SRGB_GAMMA),
        y: pow_f32(max_f32(if disp.y.is_finite() { disp.y } else { 0.0 }, 0.0), SRGB_GAMMA),
        z: pow_f32(max_f32(if disp.z.is_finite() { disp.z } else { 0.0 }, 0.0), SRGB_GAMMA),
    }
}

/// True iff display-space RGB is bright and saturated enough to count as a chromatic lightning tint.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
pub fn storm_is_chromatic(disp: EnvVec3) -> bool {
    if !v3_finite(disp) {
        return false;
    }
    let mx = max_f32(disp.x, max_f32(disp.y, disp.z));
    if mx <= MIN_TINT_BRIGHT {
        return false;
    }
    let mn = min_f32(disp.x, min_f32(disp.y, disp.z));
    (mx - mn) / mx > MIN_TINT_CHROMA
}

/// Derive incandescent peak and deep saturated tail colors from optional linear tint (`Weather.DeriveLightningPalette`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn storm_derive_lightning_palette(
    has_tint: bool,
    tint_linear: EnvVec3,
    snow: bool,
) -> StormPaletteOut {
    let default_peak = if snow {
        EnvVec3 { x: 0.84, y: 0.94, z: 1.0 }
    } else {
        EnvVec3 { x: 0.88, y: 0.93, z: 1.0 }
    };
    let default_tail = if snow {
        EnvVec3 { x: 0.42, y: 0.68, z: 1.0 }
    } else {
        EnvVec3 { x: 0.40, y: 0.56, z: 1.0 }
    };
    if !has_tint || !v3_finite(tint_linear) {
        return StormPaletteOut {
            peak: default_peak,
            tail: default_tail,
        };
    }
    let cx = max_f32(tint_linear.x, 0.0);
    let cy = max_f32(tint_linear.y, 0.0);
    let cz = max_f32(tint_linear.z, 0.0);
    let max_c = max_f32(cx, max_f32(cy, cz));
    if max_c <= 1e-4 {
        return StormPaletteOut {
            peak: EnvVec3 { x: 0.88, y: 0.93, z: 1.0 },
            tail: EnvVec3 { x: 0.40, y: 0.56, z: 1.0 },
        };
    }
    let pure = EnvVec3 {
        x: cx / max_c,
        y: cy / max_c,
        z: cz / max_c,
    };
    let one = EnvVec3 { x: 1.0, y: 1.0, z: 1.0 };
    let peak = lerp_v3(pure, one, 0.38);
    let deep = EnvVec3 {
        x: pow_f32(pure.x, 1.35),
        y: pow_f32(pure.y, 1.35),
        z: pow_f32(pure.z, 1.35),
    };
    let d_max = max_f32(deep.x, max_f32(deep.y, deep.z));
    let tail = if d_max > 1e-4 {
        EnvVec3 {
            x: deep.x / d_max,
            y: deep.y / d_max,
            z: deep.z / d_max,
        }
    } else {
        pure
    };
    StormPaletteOut { peak, tail }
}

/// Evaluate multi-stroke return-stroke envelope and coherent world/sky/fog illumination (`Weather.EvaluateLighting`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn storm_evaluate_lighting(input: &StormEvalIn, strokes: &[StormStrokeDef]) -> StormEvalOut {
    let strength = clamp01_finite(input.strength);
    let storm_mood = clamp_finite(input.storm_mood, 0.0, 1.0, 0.0);
    let mood = strength * storm_mood;
    let one = EnvVec3 { x: 1.0, y: 1.0, z: 1.0 };
    let sun_dim = 1.0 - 0.42 * mood;
    let ambient_tint = lerp_v3(one, EnvVec3 { x: 0.76, y: 0.84, z: 0.96 }, 0.34 * mood);
    let fog_tint = lerp_v3(one, EnvVec3 { x: 0.72, y: 0.80, z: 0.93 }, 0.28 * mood);

    let pal = storm_derive_lightning_palette(input.has_tint != 0, input.tint_linear, input.is_snow != 0);
    if input.strike_active == 0 {
        return StormEvalOut {
            sun_dim,
            flash_intensity: 0.0,
            bolt_intensity: 0.0,
            sky_flash_intensity: 0.0,
            afterglow_share: 0.0,
            ambient_tint,
            fog_tint,
            flash_color: pal.peak,
            flash_tail_color: pal.tail,
            flash_ambient: EnvVec3::default(),
            flash_diffuse: EnvVec3::default(),
            flash_fog: EnvVec3::default(),
        };
    }

    let age = if input.strike_age.is_finite() && input.strike_age > 0.0 { input.strike_age } else { 0.0 };
    let dur = if input.strike_duration.is_finite() && input.strike_duration > 0.0 {
        input.strike_duration
    } else {
        0.5
    };
    let leader = if age < 0.03 {
        0.14 * sin_f32(age / 0.03 * core::f32::consts::PI)
    } else {
        0.0
    };
    let mut flash = leader;
    let mut bolt = leader * 0.55;
    let scount = strokes.len().min(STORM_MAX_STROKES);
    for st in strokes.iter().take(scount) {
        if !st.start.is_finite() || !st.peak.is_finite() || age < st.start {
            continue;
        }
        let dt = age - st.start;
        let rise = clamp01_finite(dt / 0.008);
        let peak = max_f32(st.peak, 0.0);
        let f_tau = if st.flash_tau.is_finite() && st.flash_tau > 1e-4 { st.flash_tau } else { 0.05 };
        let b_tau = if st.bolt_tau.is_finite() && st.bolt_tau > 1e-4 { st.bolt_tau } else { 0.07 };
        let f = peak * rise * exp_f32(-dt / f_tau);
        let b = peak * rise * exp_f32(-dt / b_tau);
        if f.is_finite() {
            flash = max_f32(flash, f);
        }
        if b.is_finite() {
            bolt = max_f32(bolt, b);
        }
    }

    let tail_fade = 1.0 - smoothstep_f32(dur - 0.08, dur, age);
    flash *= tail_fade;
    bolt *= tail_fade;

    let dist = if input.strike_distance.is_finite() && input.strike_distance > 0.0 {
        input.strike_distance
    } else {
        65.0
    };
    let dist_atten = 1.0 / (1.0 + pow_f32(max_f32(dist - 35.0, 0.0) / 85.0, 1.45));
    let is_sheet = input.strike_is_sheet != 0;
    let sheet_world_scale = if is_sheet { 0.58 } else { 1.0 };
    let flash_dial = if input.storm_flash.is_finite() && input.storm_flash > 0.0 {
        input.storm_flash
    } else {
        0.0
    };

    let cool_t = 1.0 - clamp01_finite(flash * 1.25);
    let flash_color = lerp_v3(pal.peak, pal.tail, cool_t);
    let world_flash = flash * dist_atten * sheet_world_scale * flash_dial;
    let bolt_intensity = bolt * (0.35 + 0.65 * min_f32(flash_dial, 1.5));
    let sky_flash_intensity =
        flash * (if is_sheet { 1.15 } else { 1.0 }) * (0.30 + 0.70 * dist_atten) * min_f32(flash_dial, 1.6);

    StormEvalOut {
        sun_dim,
        flash_intensity: world_flash,
        bolt_intensity,
        sky_flash_intensity,
        afterglow_share: cool_t,
        ambient_tint,
        fog_tint,
        flash_color,
        flash_tail_color: pal.tail,
        flash_ambient: EnvVec3 {
            x: flash_color.x * (world_flash * 0.52),
            y: flash_color.y * (world_flash * 0.52),
            z: flash_color.z * (world_flash * 0.52),
        },
        flash_diffuse: EnvVec3 {
            x: flash_color.x * (world_flash * 1.35),
            y: flash_color.y * (world_flash * 1.35),
            z: flash_color.z * (world_flash * 1.35),
        },
        flash_fog: EnvVec3 {
            x: flash_color.x * (world_flash * 0.38),
            y: flash_color.y * (world_flash * 0.38),
            z: flash_color.z * (world_flash * 0.38),
        },
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn eq_icase_ascii(a: &[u8], lower_lit: &[u8]) -> bool {
    if a.len() != lower_lit.len() {
        return false;
    }
    for i in 0..a.len() {
        let b = a[i];
        let lb = if b >= b'A' && b <= b'Z' { b + 32 } else { b };
        if lb != lower_lit[i] {
            return false;
        }
    }
    true
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn trim_ws(s: &[u8]) -> &[u8] {
    let mut lo = 0;
    let mut hi = s.len();
    while lo < hi && s[lo].is_ascii_whitespace() {
        lo += 1;
    }
    while hi > lo && s[hi - 1].is_ascii_whitespace() {
        hi -= 1;
    }
    &s[lo..hi]
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn hex_nibble(b: u8) -> Option<u32> {
    match b {
        b'0'..=b'9' => Some((b - b'0') as u32),
        b'a'..=b'f' => Some((b - b'a' + 10) as u32),
        b'A'..=b'F' => Some((b - b'A' + 10) as u32),
        _ => None,
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn parse_f32_simple(s: &[u8]) -> Option<f32> {
    let s = trim_ws(s);
    if s.is_empty() || s.len() > 32 {
        return None;
    }
    let st = core::str::from_utf8(s).ok()?;
    let v = st.parse::<f32>().ok()?;
    if v.is_finite() { Some(v) } else { None }
}

/// Parse `weather.stormcolor` text (`auto`, named preset, `#RRGGBB`, `#RGB`, or `r,g,b`) into linear RGB.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn storm_try_parse_color(raw: &[u8]) -> StormColorParsed {
    let none = StormColorParsed::default();
    let s = trim_ws(raw);
    if s.is_empty() || eq_icase_ascii(s, b"auto") || eq_icase_ascii(s, b"default") {
        return none;
    }

    let named: Option<EnvVec3> = if eq_icase_ascii(s, b"blue") {
        Some(EnvVec3 { x: 0.45, y: 0.68, z: 1.0 })
    } else if eq_icase_ascii(s, b"cyan") || eq_icase_ascii(s, b"ice") || eq_icase_ascii(s, b"teal") {
        Some(EnvVec3 { x: 0.30, y: 0.92, z: 1.0 })
    } else if eq_icase_ascii(s, b"red") || eq_icase_ascii(s, b"crimson") || eq_icase_ascii(s, b"blood") {
        Some(EnvVec3 { x: 1.0, y: 0.18, z: 0.12 })
    } else if eq_icase_ascii(s, b"orange") || eq_icase_ascii(s, b"fire") {
        Some(EnvVec3 { x: 1.0, y: 0.48, z: 0.12 })
    } else if eq_icase_ascii(s, b"gold") || eq_icase_ascii(s, b"amber") || eq_icase_ascii(s, b"yellow") {
        Some(EnvVec3 { x: 1.0, y: 0.80, z: 0.22 })
    } else if eq_icase_ascii(s, b"green")
        || eq_icase_ascii(s, b"fel")
        || eq_icase_ascii(s, b"emerald")
        || eq_icase_ascii(s, b"acid")
    {
        Some(EnvVec3 { x: 0.22, y: 1.0, z: 0.34 })
    } else if eq_icase_ascii(s, b"purple") || eq_icase_ascii(s, b"violet") || eq_icase_ascii(s, b"shadow") {
        Some(EnvVec3 { x: 0.68, y: 0.28, z: 1.0 })
    } else if eq_icase_ascii(s, b"magenta") || eq_icase_ascii(s, b"pink") {
        Some(EnvVec3 { x: 1.0, y: 0.25, z: 0.82 })
    } else if eq_icase_ascii(s, b"white") {
        Some(EnvVec3 { x: 1.0, y: 1.0, z: 1.0 })
    } else {
        None
    };
    if let Some(nc) = named {
        return StormColorParsed {
            valid: 1,
            _pad: [0; 3],
            linear: srgb_to_linear_v3(nc),
        };
    }

    // Hex (#RRGGBB, RRGGBB, #RGB)
    let hex = if s[0] == b'#' { &s[1..] } else { s };
    if hex.len() == 6 {
        let mut val = 0u32;
        let mut ok = true;
        for &b in hex {
            if let Some(d) = hex_nibble(b) {
                val = (val << 4) | d;
            } else {
                ok = false;
                break;
            }
        }
        if ok {
            let disp = EnvVec3 {
                x: (((val >> 16) & 0xFF) as f32) / 255.0,
                y: (((val >> 8) & 0xFF) as f32) / 255.0,
                z: ((val & 0xFF) as f32) / 255.0,
            };
            if max_f32(disp.x, max_f32(disp.y, disp.z)) <= 0.01 {
                return none;
            }
            return StormColorParsed {
                valid: 1,
                _pad: [0; 3],
                linear: srgb_to_linear_v3(disp),
            };
        }
    } else if hex.len() == 3 {
        let mut val = 0u32;
        let mut ok = true;
        for &b in hex {
            if let Some(d) = hex_nibble(b) {
                val = (val << 4) | d;
            } else {
                ok = false;
                break;
            }
        }
        if ok {
            let disp = EnvVec3 {
                x: (((val >> 8) & 0xF) as f32) / 15.0,
                y: (((val >> 4) & 0xF) as f32) / 15.0,
                z: ((val & 0xF) as f32) / 15.0,
            };
            if max_f32(disp.x, max_f32(disp.y, disp.z)) <= 0.01 {
                return none;
            }
            return StormColorParsed {
                valid: 1,
                _pad: [0; 3],
                linear: srgb_to_linear_v3(disp),
            };
        }
    }

    // Comma-separated RGB (0..1 or 0..255)
    let mut parts: [&[u8]; 4] = [&[]; 4];
    let mut pc = 0usize;
    let mut cur_start = 0usize;
    for i in 0..=s.len() {
        if i == s.len() || s[i] == b',' {
            let tok = trim_ws(&s[cur_start..i]);
            if !tok.is_empty() {
                if pc < 4 {
                    parts[pc] = tok;
                }
                pc += 1;
            }
            cur_start = i + 1;
        }
    }
    if pc == 3 {
        if let (Some(mut r), Some(mut g), Some(mut b)) = (
            parse_f32_simple(parts[0]),
            parse_f32_simple(parts[1]),
            parse_f32_simple(parts[2]),
        ) {
            if r > 1.0 || g > 1.0 || b > 1.0 {
                r /= 255.0;
                g /= 255.0;
                b /= 255.0;
            }
            let disp = EnvVec3 {
                x: clamp01_finite(r),
                y: clamp01_finite(g),
                z: clamp01_finite(b),
            };
            if max_f32(disp.x, max_f32(disp.y, disp.z)) <= 0.01 {
                return none;
            }
            return StormColorParsed {
                valid: 1,
                _pad: [0; 3],
                linear: srgb_to_linear_v3(disp),
            };
        }
    }

    none
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
fn next_float(rng: &mut u32) -> f32 {
    *rng = storm_next_u32(*rng);
    ((*rng & 0x00FF_FFFFu32) as f32) * (1.0 / 16_777_216.0)
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
fn append_seg(
    segs: &mut [StormSegRec],
    count: &mut usize,
    a: EnvVec3,
    wa: f32,
    b: EnvVec3,
    wb: f32,
    bright: f32,
    order: f32,
    along: f32,
    seed: f32,
) {
    if *count >= segs.len() || !storm_can_append_seg(*count) {
        return;
    }
    segs[*count] = StormSegRec {
        pos_width_a: EnvVec4 { x: a.x, y: a.y, z: a.z, w: wa },
        pos_width_b: EnvVec4 { x: b.x, y: b.y, z: b.z, w: wb },
        meta: EnvVec4 { x: bright, y: order, z: along, w: seed },
    };
    *count += 1;
}

/// Midpoint-displacement fractal polyline builder (`Weather.SubdividePolyline`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn storm_subdivide_polyline(
    rng: &mut u32,
    pts: &mut [EnvVec3],
    levels: usize,
    a: EnvVec3,
    b: EnvVec3,
    disp: f32,
) {
    if levels > STORM_TRUNK_LEVELS {
        return;
    }
    let n = 1usize << levels;
    if pts.len() <= n || !v3_finite(a) || !v3_finite(b) {
        return;
    }
    pts[0] = a;
    pts[n] = b;
    let raw = [b.x - a.x, b.y - a.y, b.z - a.z];
    let alen = v3_len(raw);
    let axis = if alen > 1e-4 && alen.is_finite() {
        [raw[0] / alen, raw[1] / alen, raw[2] / alen]
    } else {
        [0.0, 0.0, 1.0]
    };
    let ref_up = if abs_f32(axis[2]) < 0.92 { [0.0, 0.0, 1.0] } else { [1.0, 0.0, 0.0] };
    let sa_raw = v3_cross(axis, ref_up);
    let sa_len = v3_len(sa_raw);
    let side_a = if sa_len > 1e-6 {
        [sa_raw[0] / sa_len, sa_raw[1] / sa_len, sa_raw[2] / sa_len]
    } else {
        [1.0, 0.0, 0.0]
    };
    let side_b = v3_cross(axis, side_a);
    let mut amp = if disp.is_finite() && disp >= 0.0 { disp } else { 0.0 };
    let mut step = n;
    while step >= 2 {
        let half = step >> 1;
        let mut i = 0;
        while i < n {
            let p0 = pts[i];
            let p1 = pts[i + step];
            let mx = (p0.x + p1.x) * 0.5;
            let my = (p0.y + p1.y) * 0.5;
            let mz = (p0.z + p1.z) * 0.5;
            let rx = (next_float(rng) - 0.5) * 2.0 * amp;
            let ry = (next_float(rng) - 0.5) * 2.0 * amp;
            let rz = (next_float(rng) - 0.5) * 0.35 * amp;
            pts[i + half] = EnvVec3 {
                x: mx + side_a[0] * rx + side_b[0] * ry + axis[0] * rz,
                y: my + side_a[1] * rx + side_b[1] * ry + axis[1] * rz,
                z: mz + side_a[2] * rx + side_b[2] * ry + axis[2] * rz,
            };
            i += step;
        }
        amp *= 0.54;
        step >>= 1;
    }
    let _ = v3_dot(side_a, side_b);
}

/// Generate a cloud-to-ground forked lightning tree (`Weather.BuildForkedBolt`), zero-alloc.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn storm_build_forked_bolt(
    rng: &mut u32,
    top: EnvVec3,
    bottom: EnvVec3,
    dist: f32,
    segs: &mut [StormSegRec],
) -> usize {
    if !v3_finite(top) || !v3_finite(bottom) || segs.is_empty() {
        return 0;
    }
    let safe_dist = if dist.is_finite() && dist > 0.0 { dist } else { 50.0 };
    let trunk_len = v3_dist([top.x, top.y, top.z], [bottom.x, bottom.y, bottom.z]);
    let base_width = max_f32(0.28, safe_dist * 0.0044);
    let mut trunk_pts = [EnvVec3::default(); (1 << STORM_TRUNK_LEVELS) + 1];
    let mut branch_pts = [EnvVec3::default(); (1 << STORM_BRANCH_LEVELS) + 1];
    let mut twig_pts = [EnvVec3::default(); (1 << STORM_TWIG_LEVELS) + 1];
    let mut count = 0usize;

    storm_subdivide_polyline(rng, &mut trunk_pts, STORM_TRUNK_LEVELS, top, bottom, trunk_len * 0.17);
    let trunk_count = 1usize << STORM_TRUNK_LEVELS;
    for i in 0..trunk_count {
        let t0 = (i as f32) / (trunk_count as f32);
        let t1 = ((i + 1) as f32) / (trunk_count as f32);
        let w0 = base_width * (1.10 - 0.35 * t0);
        let w1 = base_width * (1.10 - 0.35 * t1);
        let seed = next_float(rng);
        append_seg(segs, &mut count, trunk_pts[i], w0, trunk_pts[i + 1], w1, 1.0, 0.0, t0, seed);
    }

    let branches = 5usize + (next_float(rng) * 4.0) as usize;
    for _ in 0..branches {
        let node = 3usize + (next_float(rng) * ((trunk_count - 9) as f32)) as usize;
        let start = trunk_pts[node.min(trunk_count)];
        let frac = (node as f32) / (trunk_count as f32);
        let len = trunk_len * (0.24 + next_float(rng) * 0.24) * (1.05 - 0.45 * frac);
        let az = next_float(rng) * core::f32::consts::TAU;
        let down = -(0.58 + next_float(rng) * 0.30);
        let horiz = sqrt_f32(max_f32(1.0 - down * down, 0.05));
        let end = EnvVec3 {
            x: start.x + cos_f32(az) * horiz * len,
            y: start.y + sin_f32(az) * horiz * len,
            z: start.z + down * len,
        };
        storm_subdivide_polyline(rng, &mut branch_pts, STORM_BRANCH_LEVELS, start, end, len * 0.22);
        let b_count = 1usize << STORM_BRANCH_LEVELS;
        let b_width = base_width * (0.48 + next_float(rng) * 0.16);
        let b_bright = 0.62 + next_float(rng) * 0.26;
        for i in 0..b_count {
            let u0 = (i as f32) / (b_count as f32);
            let u1 = ((i + 1) as f32) / (b_count as f32);
            let seed = next_float(rng);
            append_seg(
                segs,
                &mut count,
                branch_pts[i],
                b_width * (1.0 - 0.68 * u0),
                branch_pts[i + 1],
                b_width * (1.0 - 0.68 * u1),
                b_bright * (1.0 - 0.62 * u0),
                1.0,
                u0,
                seed,
            );
        }

        let twigs = 1usize + usize::from(next_float(rng) < 0.55);
        for _ in 0..twigs {
            let b_node = 1usize + (next_float(rng) * ((b_count - 3) as f32)) as usize;
            let t_start = branch_pts[b_node.min(b_count)];
            let t_len = len * (0.28 + next_float(rng) * 0.25);
            let t_az = az + (if next_float(rng) < 0.5 { -1.0 } else { 1.0 }) * (0.45 + next_float(rng) * 0.65);
            let t_down = -(0.45 + next_float(rng) * 0.40);
            let t_horiz = sqrt_f32(max_f32(1.0 - t_down * t_down, 0.05));
            let t_end = EnvVec3 {
                x: t_start.x + cos_f32(t_az) * t_horiz * t_len,
                y: t_start.y + sin_f32(t_az) * t_horiz * t_len,
                z: t_start.z + t_down * t_len,
            };
            storm_subdivide_polyline(rng, &mut twig_pts, STORM_TWIG_LEVELS, t_start, t_end, t_len * 0.24);
            let t_count = 1usize << STORM_TWIG_LEVELS;
            let t_width = b_width * 0.45;
            for i in 0..t_count {
                let v0 = (i as f32) / (t_count as f32);
                let v1 = ((i + 1) as f32) / (t_count as f32);
                let seed = next_float(rng);
                append_seg(
                    segs,
                    &mut count,
                    twig_pts[i],
                    t_width * (1.0 - 0.72 * v0),
                    twig_pts[i + 1],
                    t_width * (1.0 - 0.72 * v1),
                    0.44 * (1.0 - 0.65 * v0),
                    2.0,
                    v0,
                    seed,
                );
            }
        }
    }
    count
}

/// Generate a high-altitude horizontal cloud crawler (`Weather.BuildCloudCrawler`), zero-alloc.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn storm_build_cloud_crawler(
    rng: &mut u32,
    p0: EnvVec3,
    p1: EnvVec3,
    dist: f32,
    segs: &mut [StormSegRec],
) -> usize {
    if !v3_finite(p0) || !v3_finite(p1) || segs.is_empty() {
        return 0;
    }
    let safe_dist = if dist.is_finite() && dist > 0.0 { dist } else { 65.0 };
    let len = v3_dist([p0.x, p0.y, p0.z], [p1.x, p1.y, p1.z]);
    let base_width = max_f32(0.24, safe_dist * 0.0038);
    let mut main_pts = [EnvVec3::default(); (1 << (STORM_TRUNK_LEVELS - 1)) + 1];
    let mut branch_pts = [EnvVec3::default(); (1 << (STORM_BRANCH_LEVELS - 1)) + 1];
    let mut count = 0usize;

    storm_subdivide_polyline(rng, &mut main_pts, STORM_TRUNK_LEVELS - 1, p0, p1, len * 0.20);
    let main_count = 1usize << (STORM_TRUNK_LEVELS - 1);
    for i in 0..main_count {
        let t0 = (i as f32) / (main_count as f32);
        let t1 = ((i + 1) as f32) / (main_count as f32);
        let env0 = sin_f32(t0 * core::f32::consts::PI);
        let env1 = sin_f32(t1 * core::f32::consts::PI);
        let seed = next_float(rng);
        append_seg(
            segs,
            &mut count,
            main_pts[i],
            base_width * (0.35 + 0.65 * env0),
            main_pts[i + 1],
            base_width * (0.35 + 0.65 * env1),
            0.55 * (0.35 + 0.65 * env0),
            1.0,
            t0,
            seed,
        );
    }

    let branches = 3usize + (next_float(rng) * 3.0) as usize;
    for _ in 0..branches {
        let node = 2usize + (next_float(rng) * ((main_count - 4) as f32)) as usize;
        let start = main_pts[node.min(main_count)];
        let az = next_float(rng) * core::f32::consts::TAU;
        let b_len = len * (0.18 + next_float(rng) * 0.20);
        let end = EnvVec3 {
            x: start.x + cos_f32(az) * b_len,
            y: start.y + sin_f32(az) * b_len,
            z: start.z + (next_float(rng) - 0.65) * b_len * 0.35,
        };
        storm_subdivide_polyline(rng, &mut branch_pts, STORM_BRANCH_LEVELS - 1, start, end, b_len * 0.24);
        let b_count = 1usize << (STORM_BRANCH_LEVELS - 1);
        for i in 0..b_count {
            let u0 = (i as f32) / (b_count as f32);
            let u1 = ((i + 1) as f32) / (b_count as f32);
            let seed = next_float(rng);
            append_seg(
                segs,
                &mut count,
                branch_pts[i],
                base_width * 0.42 * (1.0 - 0.7 * u0),
                branch_pts[i + 1],
                base_width * 0.42 * (1.0 - 0.7 * u1),
                0.36 * (1.0 - 0.7 * u0),
                2.0,
                u0,
                seed,
            );
        }
    }
    count
}
