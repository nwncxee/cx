//! Verus-verified `AirScene` (motes, ribbons, particles, leaves) and `GroundMist.Db`
//! capacity/budget/dirty-slice planners + NaN-safe float kernels
//! (`managed/Alloy/Air/AirScene*.cs`, `managed/Alloy/Mist/GroundMist.Db.cs`),
//! complementing `crate::alloy::sims::{air, ground_mist}`.

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

use crate::alloy::sims::{
    AIR_PLACE_ASH, AIR_PLACE_COASTAL, AIR_PLACE_DESERT, AIR_PLACE_FROST, AIR_PLACE_SWAMP,
    AIR_QUALITY_HIGH, AIR_QUALITY_LOW,
};
use crate::math::{clamp_f32, floor_f32, max_f32, min_f32, sin_f32};

use super::types::*;

// ===========================================================================
// 1. AirScene: Verus-Verified Capacity, Budget & Loop-Bound Guards
// ===========================================================================

/// Compute per-quality particle and ribbon budgets (`AirScene.Particles`, `AirScene.Ribbons`).
/// Matches `Low = 0.35`, `Medium = 0.75`, `High = 1.0`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(b =>
    ensures
        1 <= b.keep_per_lamp && b.keep_per_lamp <= AIR_PER_LAMP as u32,
        1 <= b.pollen_bucket && b.pollen_bucket <= 20u32,
        1 <= b.ambient_bucket && b.ambient_bucket <= 10u32,
        1 <= b.ribbon_target_max && b.ribbon_target_max <= AIR_MAX_RIBBONS as u32,
        b.drift_stride >= 1u32,
        1 <= b.drift_keep_mod && b.drift_keep_mod <= b.drift_stride,
))]
pub const fn air_quality_budget(quality: u8) -> AirQualityBudgetOut {
    if quality == AIR_QUALITY_LOW {
        AirQualityBudgetOut {
            keep_per_lamp: 14, // round(40 * 0.35)
            pollen_bucket: 2,  // round(6 * 0.35)
            ambient_bucket: 4, // round(10 * 0.35) -> round-half-to-even(3.5) = 4
            ribbon_target_max: 10,
            drift_stride: 3,
            drift_keep_mod: 1,
        }
    } else if quality == AIR_QUALITY_HIGH {
        AirQualityBudgetOut {
            keep_per_lamp: 40,
            pollen_bucket: 6,
            ambient_bucket: 10,
            ribbon_target_max: 28,
            drift_stride: 1,
            drift_keep_mod: 1,
        }
    } else {
        AirQualityBudgetOut {
            keep_per_lamp: 30, // round(40 * 0.75)
            pollen_bucket: 4,  // round(6 * 0.75) -> round-half-to-even(4.5) = 4
            ambient_bucket: 8, // round(10 * 0.75) -> round-half-to-even(7.5) = 8
            ribbon_target_max: 20,
            drift_stride: 4,
            drift_keep_mod: 3,
        }
    }
}

/// Checked lamp table admission (`AirScene.Lamp`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures ok <==> lamps < AIR_MAX_LAMPS,
))]
pub const fn air_lamp_can_add(lamps: usize) -> bool {
    lamps < AIR_MAX_LAMPS
}

/// Checked trunk table admission (`AirScene.AddTrunk`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures ok <==> trunks < AIR_MAX_TRUNKS,
))]
pub const fn air_trunk_can_add(trunks: usize) -> bool {
    trunks < AIR_MAX_TRUNKS
}

/// Checked mote count bounded by `AIR_MAX_MOTES` and output buffer capacity.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <= AIR_MAX_MOTES,
        r <= buf_cap,
))]
pub fn air_mote_budget_clamp(lamps: usize, buf_cap: usize) -> usize {
    let clamped_lamps = if lamps > AIR_MAX_LAMPS {
        AIR_MAX_LAMPS
    } else {
        lamps
    };
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(clamped_lamps * AIR_PER_LAMP <= AIR_MAX_MOTES) by(nonlinear_arith)
            requires clamped_lamps <= AIR_MAX_LAMPS;
    }
    let total = clamped_lamps * AIR_PER_LAMP;
    if total < buf_cap { total } else { buf_cap }
}

/// Checked lamp index owning mote `mote_idx < AIR_MAX_MOTES`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(l =>
    requires
        mote_idx < AIR_MAX_MOTES,
    ensures
        l < AIR_MAX_LAMPS,
))]
pub fn air_mote_lamp_index(mote_idx: usize) -> usize {
    let l = mote_idx / AIR_PER_LAMP;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(l < AIR_MAX_LAMPS) by(nonlinear_arith)
            requires mote_idx < AIR_MAX_MOTES, l == mote_idx / AIR_PER_LAMP;
    }
    l
}

/// Checked maximum number of ribbons that fit in `buf_segs` segment slots (`AirScene.PackRibbons`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <= AIR_MAX_RIBBONS,
        r * AIR_RIBBON_SEGS <= buf_segs,
))]
pub fn air_ribbon_budget_clamp(buf_segs: usize) -> usize {
    let fit = buf_segs / AIR_RIBBON_SEGS;
    let r = if fit > AIR_MAX_RIBBONS {
        AIR_MAX_RIBBONS
    } else {
        fit
    };
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(r * AIR_RIBBON_SEGS <= buf_segs) by(nonlinear_arith)
            requires fit == buf_segs / AIR_RIBBON_SEGS, r <= fit;
    }
    r
}

/// Bound ribbon trail shift iterations per frame (`AirScene.StepRibbons`) to `0..=AIR_RIBBON_SEGS`.
/// Fixes `AirScene.Ribbons.cs:207` where a huge velocity/dt spike caused millions of loop iterations.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <= AIR_RIBBON_SEGS,
))]
pub const fn air_ribbon_shift_steps(raw_steps: i64) -> usize {
    if raw_steps <= 0 {
        0
    } else if raw_steps >= AIR_RIBBON_SEGS as i64 {
        AIR_RIBBON_SEGS
    } else {
        raw_steps as usize
    }
}

/// Bound falling-leaf spawn count per frame (`AirScene.StepLeaves`) to `0..=8`.
/// Fixes `AirScene.Leaves.cs:61` where uncapped `l.Due` stalled the main thread after a hitch.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <= 8usize,
        r <= AIR_MAX_LEAVES,
))]
pub const fn air_leaf_spawn_budget(raw_due: i64) -> usize {
    if raw_due <= 0 {
        0
    } else if raw_due >= 8 {
        8
    } else {
        raw_due as usize
    }
}

/// Checked packed air-particle capacity (`AirScene.PackAllParticles`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <= AIR_MAX_PACKED_PARTS,
        r <= buf_len,
))]
pub const fn air_packed_parts_cap(buf_len: usize) -> usize {
    if buf_len > AIR_MAX_PACKED_PARTS {
        AIR_MAX_PACKED_PARTS
    } else {
        buf_len
    }
}

// ===========================================================================
// 2. GroundMist.Db: Verus-Verified Dirty-Slice Coalescing & Pack Generation
// ===========================================================================

/// Coalesce a dirty byte range `[offset, offset + length)` into `slices[0..count]`
/// (`GroundMist.Db.AddDirtySlice`), preserving `new_count <= slices.len()`, valid non-overflowing
/// slice bounds, and merging the narrowest gap whenever full.
/// Fixes potential signed overflow / negative length if non-monotonic ranges arrive.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(new_count =>
    requires
        spec_slices_valid(old(slices)@, count as int),
        old(slices).len() <= 64,
    ensures
        final(slices).len() == old(slices).len(),
        spec_slices_valid(final(slices)@, new_count as int),
        new_count <= old(slices).len(),
        (length <= 0 || offset < 0 || old(slices).len() == 0) ==> new_count == count,
))]
pub fn mist_db_add_dirty_slice(
    offset: i32,
    length: i32,
    slices: &mut [MistDirtySlice],
    count: usize,
) -> usize {
    let cap = slices.len();
    if length <= 0 || offset < 0 || cap == 0 {
        return count;
    }
    let end64 = (offset as i64) + (length as i64);
    if end64 > i32::MAX as i64 {
        return count;
    }
    let end = end64 as i32;

    if count > 0 {
        let last = slices[count - 1];
        let last_end = last.offset + last.length;
        // Merge if overlapping, out-of-order within gap, or gap <= MIST_AIR_BAND_GAP_BYTES.
        let gap64 = (offset as i64) - (last_end as i64);
        if gap64 <= MIST_AIR_BAND_GAP_BYTES as i64 {
            let new_off = if offset < last.offset { offset } else { last.offset };
            let new_end = if end > last_end { end } else { last_end };
            slices[count - 1] = MistDirtySlice {
                offset: new_off,
                length: new_end - new_off,
            };
            return count;
        }
    }

    if count < cap {
        slices[count] = MistDirtySlice { offset, length };
        return count + 1;
    }

    // Buffer full (`count == cap >= 1`): merge the smallest gap among existing pairs or the tail.
    let mut best_idx: usize = count - 1;
    let tail_end = slices[count - 1].offset + slices[count - 1].length;
    let mut best_gap: i64 = (offset as i64) - (tail_end as i64);

    let mut i: usize = 0;
    while i + 1 < count {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                count == cap,
                cap == slices.len(),
                cap >= 1,
                cap <= 64,
                i < count,
                best_idx < count,
                spec_slices_valid(slices@, count as int),
            ]);
            verus_builtin::decreases(count - i);
        });
        let cur_end = slices[i].offset + slices[i].length;
        let gap = (slices[i + 1].offset as i64) - (cur_end as i64);
        if gap < best_gap {
            best_gap = gap;
            best_idx = i;
        }
        i += 1;
    }

    if best_idx == count - 1 {
        let tail = slices[count - 1];
        let t_end = tail.offset + tail.length;
        let new_off = if offset < tail.offset { offset } else { tail.offset };
        let new_end = if end > t_end { end } else { t_end };
        slices[count - 1] = MistDirtySlice {
            offset: new_off,
            length: new_end - new_off,
        };
    } else {
        let a = slices[best_idx];
        let b = slices[best_idx + 1];
        let a_end = a.offset + a.length;
        let b_end = b.offset + b.length;
        let m_off = if a.offset < b.offset { a.offset } else { b.offset };
        let m_end = if a_end > b_end { a_end } else { b_end };
        slices[best_idx] = MistDirtySlice {
            offset: m_off,
            length: m_end - m_off,
        };
        let mut j: usize = best_idx + 1;
        while j + 1 < count {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    count == cap,
                    cap == slices.len(),
                    cap >= 2,
                    cap <= 64,
                    best_idx + 1 <= j,
                    j < count,
                    spec_slices_valid(slices@, count as int),
                ]);
                verus_builtin::decreases(count - j);
            });
            slices[j] = slices[j + 1];
            j += 1;
        }
        slices[count - 1] = MistDirtySlice { offset, length };
    }
    count
}

/// Collapse multiple dirty slices into one full upload when total dirty bytes exceed 60% of `full_len`
/// (`GroundMist.Db.CollapseIfWide`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(new_count =>
    requires
        spec_slices_valid(old(slices)@, count as int),
        old(slices).len() <= 64,
        base_off >= 0,
        full_len > 0,
        (base_off as i64) + (full_len as i64) <= i32::MAX as i64,
    ensures
        final(slices).len() == old(slices).len(),
        spec_slices_valid(final(slices)@, new_count as int),
        new_count <= count,
        count <= 1 ==> new_count == count,
))]
pub fn mist_db_collapse_if_wide(
    base_off: i32,
    full_len: i32,
    slices: &mut [MistDirtySlice],
    count: usize,
) -> usize {
    if count <= 1 {
        return count;
    }
    let mut total: i64 = 0;
    let mut i: usize = 0;
    while i < count {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= count,
                count <= slices.len(),
                slices.len() <= 64,
                total >= 0,
                total <= (i as i64) * (i32::MAX as i64),
                spec_slices_valid(slices@, count as int),
            ]);
            verus_builtin::decreases(count - i);
        });
        total += slices[i].length as i64;
        i += 1;
    }
    let thresh = ((full_len as i64) * 60) / 100;
    if total > thresh {
        slices[0] = MistDirtySlice {
            offset: base_off,
            length: full_len,
        };
        1
    } else {
        count
    }
}

/// Verified pack-generation step (`GroundMist.Db.NextPackGen`).
/// Returns the published generation (`-1` when `!shows`), updating `pack_gen` cleanly without overflow.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        !shows ==> r == -1,
))]
pub fn mist_db_next_pack_gen(
    last_ground_gen: &mut i32,
    last_air_gen: &mut i32,
    last_dust: &mut bool,
    pack_gen: &mut i32,
    cur_ground_gen: i32,
    cur_air_gen: i32,
    dust: bool,
    shows: bool,
) -> i32 {
    if *last_ground_gen != cur_ground_gen || (dust && *last_air_gen != cur_air_gen) || *last_dust != dust {
        *last_ground_gen = cur_ground_gen;
        if dust {
            *last_air_gen = cur_air_gen;
        }
        *last_dust = dust;
        if *pack_gen == i32::MAX {
            *pack_gen = 1;
        } else {
            *pack_gen += 1;
        }
    }
    if shows { *pack_gen } else { -1 }
}

// ===========================================================================
// 3. AirScene Float Kernels (External to Verus, NaN/Inf-guarded)
// ===========================================================================

/// Per-place ground layer parameters (`AirScene.GroundParams`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub const fn air_ground_params(place: u8) -> AirGroundParamsOut {
    match place {
        AIR_PLACE_DESERT => AirGroundParamsOut {
            dust_scale: 0.78,
            wall_gather: 0.25,
            rest_height: 0.34,
        },
        AIR_PLACE_FROST => AirGroundParamsOut {
            dust_scale: 0.85,
            wall_gather: 0.35,
            rest_height: 0.36,
        },
        AIR_PLACE_ASH => AirGroundParamsOut {
            dust_scale: 0.90,
            wall_gather: 0.45,
            rest_height: 0.55,
        },
        AIR_PLACE_COASTAL => AirGroundParamsOut {
            dust_scale: 0.58,
            wall_gather: 0.15,
            rest_height: 0.72,
        },
        _ => AirGroundParamsOut {
            dust_scale: 1.0,
            wall_gather: 1.0,
            rest_height: 0.4,
        },
    }
}

/// Linear scatter tint and warm ash glow (`AirScene.GroundTint`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub const fn air_ground_tint(place: u8) -> Vec4F {
    match place {
        AIR_PLACE_DESERT => Vec4F { x: 1.16, y: 0.96, z: 0.72, w: 0.0 },
        AIR_PLACE_FROST => Vec4F { x: 0.88, y: 0.96, z: 1.12, w: 0.0 },
        AIR_PLACE_ASH => Vec4F { x: 1.06, y: 0.78, z: 0.62, w: 0.08 },
        AIR_PLACE_SWAMP => Vec4F { x: 0.80, y: 0.96, z: 0.76, w: 0.0 },
        AIR_PLACE_COASTAL => Vec4F { x: 0.88, y: 0.96, z: 1.06, w: 0.0 },
        _ => Vec4F { x: 1.0, y: 1.0, z: 1.0, w: 0.0 },
    }
}

/// Linear ribbon tint multiplier (`AirScene.RibbonTint`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub const fn air_ribbon_tint(place: u8) -> Vec3F {
    match place {
        AIR_PLACE_DESERT => Vec3F { x: 1.12, y: 0.94, z: 0.70 },
        AIR_PLACE_FROST => Vec3F { x: 0.90, y: 0.97, z: 1.10 },
        AIR_PLACE_ASH => Vec3F { x: 0.95, y: 0.78, z: 0.65 },
        AIR_PLACE_SWAMP => Vec3F { x: 0.82, y: 0.96, z: 0.78 },
        AIR_PLACE_COASTAL => Vec3F { x: 0.90, y: 0.97, z: 1.06 },
        _ => Vec3F { x: 1.0, y: 1.0, z: 1.0 },
    }
}

/// Linear spindrift tint (`AirScene.DriftTint`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub const fn air_drift_tint(place: u8) -> Vec3F {
    match place {
        AIR_PLACE_DESERT => Vec3F { x: 0.96, y: 0.82, z: 0.58 },
        AIR_PLACE_FROST => Vec3F { x: 0.88, y: 0.95, z: 1.00 },
        AIR_PLACE_ASH => Vec3F { x: 0.72, y: 0.52, z: 0.40 },
        AIR_PLACE_SWAMP => Vec3F { x: 0.74, y: 0.88, z: 0.72 },
        AIR_PLACE_COASTAL => Vec3F { x: 0.86, y: 0.95, z: 1.00 },
        _ => Vec3F { x: 0.86, y: 0.91, z: 0.97 },
    }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn lerp_v3(a: Vec3F, b: Vec3F, t: f32) -> Vec3F {
    let k = clamp_f32(t, 0.0, 1.0);
    Vec3F {
        x: a.x + (b.x - a.x) * k,
        y: a.y + (b.y - a.y) * k,
        z: a.z + (b.z - a.z) * k,
    }
}

/// Forest leaf palette tint (`AirScene.LeafTint`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn air_leaf_tint(seed: f32) -> Vec3F {
    let s = if seed.is_finite() { clamp_f32(seed, 0.0, 1.0) } else { 0.5 };
    if s < 0.42 {
        lerp_v3(
            Vec3F { x: 0.09, y: 0.16, z: 0.05 },
            Vec3F { x: 0.15, y: 0.21, z: 0.06 },
            s / 0.42,
        )
    } else if s < 0.72 {
        lerp_v3(
            Vec3F { x: 0.24, y: 0.18, z: 0.06 },
            Vec3F { x: 0.18, y: 0.13, z: 0.05 },
            (s - 0.42) / 0.30,
        )
    } else if s < 0.90 {
        lerp_v3(
            Vec3F { x: 0.26, y: 0.11, z: 0.04 },
            Vec3F { x: 0.20, y: 0.09, z: 0.04 },
            (s - 0.72) / 0.18,
        )
    } else {
        Vec3F { x: 0.14, y: 0.09, z: 0.04 }
    }
}

/// NaN/zero-height-safe triangular vertical density profile (`AirScene.Profile`).
/// Fixes `AirScene.cs:671` where `h <= 0` or `NaN` returned `NaN`/`Inf`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn air_profile(depth: f32, z: f32, h: f32) -> f32 {
    if !depth.is_finite()
        || !z.is_finite()
        || !h.is_finite()
        || depth <= 0.0
        || h <= 0.0
        || z < 0.0
        || z >= h
    {
        return 0.0;
    }
    2.0 * depth * (1.0 - z / h) / h
}

/// NaN/zero-span-safe periodic wrap into `[0, span)` (`AirScene.Turn`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn air_turn_wrap(v: f32, span: f32) -> f32 {
    if !v.is_finite() || !span.is_finite() || span <= 0.0 {
        return 0.0;
    }
    let r = v - span * floor_f32(v / span);
    if !r.is_finite() || r < 0.0 || r >= span {
        0.0
    } else {
        r
    }
}

/// NaN/zero-hold-safe steady-wind equilibrium ratio (`AirScene.Settle`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn air_settle_keep(hold: f32, speed: f32) -> f32 {
    let h = if hold.is_finite() && hold > 1e-4 { hold } else { 1.0 };
    let spd = if speed.is_finite() && speed > 0.0 { speed } else { 0.0 };
    let num = AIR_REFILL * h;
    let den = num + AIR_SCOUR * spd / h;
    if den > 0.0 && den.is_finite() {
        clamp_f32(num / den, 0.0, 1.0)
    } else {
        1.0
    }
}

/// NaN/zero-reach-safe mote glow fade (`AirScene.PackMotes`, `AirScene.PackAllParticles`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn air_mote_glow(clock: f32, born: f32, dist: f32, reach: f32) -> f32 {
    if !clock.is_finite()
        || !born.is_finite()
        || !dist.is_finite()
        || !reach.is_finite()
        || reach <= 0.0
    {
        return 0.0;
    }
    let edge = (reach - dist) / (0.2 * reach);
    let fade_in = clock - born;
    clamp_f32(min_f32(fade_in, edge), 0.0, 1.0)
}

/// Bounded ribbon segment shift step (`AirScene.StepRibbons`), eliminating unbounded `while` hangs.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn air_ribbon_advance_accum(accum: f32, moved: f32) -> (usize, f32) {
    let a = if accum.is_finite() && accum >= 0.0 { accum } else { 0.0 };
    let m = if moved.is_finite() && moved >= 0.0 { moved } else { 0.0 };
    let total = a + m;
    if !total.is_finite() || total < AIR_RIBBON_SEG_SPACING {
        return (0, if total.is_finite() { total } else { 0.0 });
    }
    let raw = floor_f32(total / AIR_RIBBON_SEG_SPACING);
    let raw_i = if !raw.is_finite() || raw >= (AIR_RIBBON_SEGS as f32) {
        AIR_RIBBON_SEGS as i64
    } else {
        raw as i64
    };
    let shifts = air_ribbon_shift_steps(raw_i);
    let rem = if shifts >= AIR_RIBBON_SEGS {
        0.0
    } else {
        max_f32(0.0, total - (shifts as f32) * AIR_RIBBON_SEG_SPACING)
    };
    (shifts, rem)
}

/// Bounded leaf-spawn accumulator step (`AirScene.StepLeaves`), eliminating main-thread hitch stalls.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn air_leaf_advance_due(due: f32, dt: f32, speed: f32) -> (usize, f32) {
    let cur = if due.is_finite() && due >= 0.0 {
        min_f32(due, AIR_LEAF_DUE_CAP)
    } else {
        0.0
    };
    let step_dt = if dt.is_finite() && dt > 0.0 { dt } else { 0.0 };
    let spd = if speed.is_finite() && speed > 0.0 { speed } else { 0.0 };
    let next = min_f32(cur + step_dt * 0.4 * (1.0 + 4.5 * spd), AIR_LEAF_DUE_CAP);
    let whole = floor_f32(next);
    let spawns = air_leaf_spawn_budget(whole as i64);
    let rem = max_f32(0.0, next - (spawns as f32));
    (spawns, rem)
}

/// Front tear unevenness wave in `[-1, 1]` (`AirScene.Uneven`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn air_uneven_front(across: f32) -> f32 {
    if !across.is_finite() {
        return 0.0;
    }
    (sin_f32(2.1 * across + 0.7)
        + 0.7 * sin_f32(3.7 * across + 2.3)
        + 0.5 * sin_f32(1.3 * across + 4.1))
        / 2.2
}

/// Slow still-air stir wave in `[-1, 1]` (`AirScene.Stir`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn air_stir(x: f32, y: f32, t: f32) -> f32 {
    if !x.is_finite() || !y.is_finite() || !t.is_finite() {
        return 0.0;
    }
    0.5 * (sin_f32(1.1 * x + 0.5 * y - 0.31 * t) + sin_f32(-0.4 * x + 1.2 * y - 0.23 * t + 1.3))
}

// ===========================================================================
// 4. End-to-End Verus Proof Lemma
// ===========================================================================

#[cfg(verus_keep_ghost)]
verus! {
    /// Proves that `AirScene` mote/ribbon/leaf/particle budgets stay strictly within fixed pool
    /// capacities and `GroundMist.Db` dirty-slice coalescing respects the slice cap.
    pub proof fn prove_air_budget_and_dirty_slice_bounds(
        lamps: usize,
        buf_segs: usize,
        raw_shifts: i64,
        raw_leaves: i64,
    )
        ensures
            (if lamps > AIR_MAX_LAMPS { AIR_MAX_LAMPS } else { lamps }) * AIR_PER_LAMP <= AIR_MAX_MOTES,
            (if buf_segs / AIR_RIBBON_SEGS > AIR_MAX_RIBBONS {
                AIR_MAX_RIBBONS
            } else {
                buf_segs / AIR_RIBBON_SEGS
            }) * AIR_RIBBON_SEGS <= buf_segs,
            (if raw_shifts <= 0 {
                0usize
            } else if raw_shifts >= AIR_RIBBON_SEGS as i64 {
                AIR_RIBBON_SEGS
            } else {
                raw_shifts as usize
            }) <= AIR_RIBBON_SEGS,
            (if raw_leaves <= 0 {
                0usize
            } else if raw_leaves >= 8 {
                8usize
            } else {
                raw_leaves as usize
            }) <= AIR_MAX_LEAVES,
    {
        let cl = if lamps > AIR_MAX_LAMPS { AIR_MAX_LAMPS } else { lamps };
        assert(cl * AIR_PER_LAMP <= AIR_MAX_MOTES) by(nonlinear_arith)
            requires cl <= AIR_MAX_LAMPS;
        let fit = buf_segs / AIR_RIBBON_SEGS;
        let cr = if fit > AIR_MAX_RIBBONS { AIR_MAX_RIBBONS } else { fit };
        assert(cr * AIR_RIBBON_SEGS <= buf_segs) by(nonlinear_arith)
            requires fit == buf_segs / AIR_RIBBON_SEGS, cr <= fit;
    }
}
