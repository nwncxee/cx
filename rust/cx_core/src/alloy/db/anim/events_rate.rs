//! Verus-verified animation event windows & wrap-around disjointness, rate-throttling stride/phase/
//! deferral state machine, census cause indexing, and NaN/Inf-safe event/rate float kernels
//! (`DbAnim.Events.cs`, `DbAnim.Rate.cs`, `DbAnim.Census.cs`, `DbAnim.Api.cs`).

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

use super::types::*;

// ===========================================================================
// Verus-Verified Event Guards, Window Predicates, Rate State Machine & Census
// ===========================================================================

/// True iff the event handler re-entry depth is below `ANIM_MAX_EVENT_DEPTH (16)` (`DbAnim.Events.EventFire`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        ok == (depth >= 0 && depth < ANIM_MAX_EVENT_DEPTH),
))]
pub const fn event_depth_can_enter(depth: i32) -> bool {
    depth >= 0 && depth < ANIM_MAX_EVENT_DEPTH
}

/// True iff another animation's event name set can be interned (`DbAnim.Events.Names`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        ok == (count < ANIM_MAX_ANIM_NAMES),
))]
pub const fn event_names_can_intern(count: usize) -> bool {
    count < ANIM_MAX_ANIM_NAMES
}

/// Clamp a native event/lifecycle name length to `ANIM_NAME_MAX - 1 (63)` bytes (`DbAnim.Events.AnimNames.Make`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(clamped =>
    ensures
        clamped < ANIM_NAME_MAX,
        len < ANIM_NAME_MAX ==> clamped == len,
        len >= ANIM_NAME_MAX ==> clamped == ANIM_NAME_MAX - 1,
))]
pub const fn event_name_clamp_len(len: usize) -> usize {
    if len < ANIM_NAME_MAX {
        len
    } else {
        ANIM_NAME_MAX - 1
    }
}

/// Half-open non-wrapping event window test on exact timestamps (`DbAnim.Events.FireWindow`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(hit =>
    ensures
        hit == spec_event_in_nonwrap(at as int, from as int, to as int, reverse),
))]
pub const fn event_in_nonwrap_i64(at: i64, from: i64, to: i64, reverse: bool) -> bool {
    if !reverse {
        from < at && at <= to
    } else {
        to <= at && at < from
    }
}

/// Tail half of a wrapping event window (`DbAnim.Events.FireEvents`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(hit =>
    ensures
        hit == spec_event_in_wrap_tail(at as int, from as int, reverse),
))]
pub const fn event_in_wrap_tail_i64(at: i64, from: i64, reverse: bool) -> bool {
    if !reverse {
        at > from
    } else {
        at < from
    }
}

/// Head half of a wrapping event window (`DbAnim.Events.FireEvents`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(hit =>
    ensures
        hit == spec_event_in_wrap_head(at as int, to as int, reverse),
))]
pub const fn event_in_wrap_head_i64(at: i64, to: i64, reverse: bool) -> bool {
    if !reverse {
        at <= to
    } else {
        at >= to
    }
}

/// Stride `{1, 2, 4, 8}` for distance/rank rate band (`DbAnim.Rate.RateStep`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(stride =>
    ensures
        spec_is_rate_stride(stride as int),
        band <= 0 ==> stride == 1u32,
        band == 1 ==> stride == ANIM_RATE_MID_STRIDE,
        band == 2 ==> stride == ANIM_RATE_FAR_STRIDE,
        band >= 3 ==> stride == ANIM_RATE_VERY_FAR_STRIDE,
))]
pub const fn rate_stride_for_band(band: i32) -> u32 {
    if band >= 3 {
        ANIM_RATE_VERY_FAR_STRIDE
    } else if band == 2 {
        ANIM_RATE_FAR_STRIDE
    } else if band == 1 {
        ANIM_RATE_MID_STRIDE
    } else {
        1
    }
}

/// Phase-due predicate `((pass + root_idx) & (stride - 1)) == 0` (`DbAnim.Rate.RateStep`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(due =>
    requires
        spec_is_rate_stride(stride as int),
    ensures
        stride == 1u32 ==> due,
))]
pub fn rate_phase_due(pass: i32, root_idx: i32, stride: u32) -> bool {
    let mask = (stride - 1) as i32;
    let a = pass & mask;
    let b = root_idx & mask;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(0i32 <= a && a <= 7i32 && 0i32 <= b && b <= 7i32) by (bit_vector)
            requires
                mask == 0i32 || mask == 1i32 || mask == 3i32 || mask == 7i32,
                a == (pass & mask),
                b == (root_idx & mask);
        if stride == 1u32 {
            assert(a == 0i32 && b == 0i32 && (((a + b) as i32) & mask) == 0i32) by (bit_vector)
                requires mask == 0i32, a == (pass & mask), b == (root_idx & mask);
        }
    }
    ((a + b) & mask) == 0
}

/// True iff object's dangly parts should hang rigid at rest (`DbAnim.Rate.RateRestsDangly`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(rest =>
    ensures
        rest == (rate_on && band >= 2u8),
))]
pub const fn rate_rests_dangly(rate_on: bool, band: u8) -> bool {
    rate_on && band >= 2
}

/// Clamp rate band index into `0..=3`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(clamped =>
    ensures
        clamped <= 3u8,
        band <= 0 ==> clamped == 0u8,
        band >= 3 ==> clamped == 3u8,
        0 < band && band < 3 ==> clamped == band as u8,
))]
pub const fn rate_band_clamp(band: i32) -> u8 {
    if band <= 0 {
        0
    } else if band >= 3 {
        3
    } else {
        band as u8
    }
}

/// Verus-verified deferral & off-phase overdue flush budget decision (`DbAnim.Rate.RateStep`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(act =>
    requires
        spec_is_rate_stride(stride as int),
    ensures
        act <= RATE_ACT_RUN_CHARGE_OVERDUE,
        (stride == 1u32 || phase_due) ==> act == RATE_ACT_RUN,
        (stride > 1u32 && !phase_due && due == 0 && !overdue_same_pass) ==> act == RATE_ACT_RUN_CHARGE_OVERDUE,
        (stride > 1u32 && !phase_due && due != 0 && held_le_max) ==> act == RATE_ACT_DEFER,
        (stride > 1u32 && !phase_due && due != 0 && !held_le_max && !held_le_hard) ==> act == RATE_ACT_RUN,
        (stride > 1u32 && !phase_due && due != 0 && !held_le_max && held_le_hard && !overdue_same_pass
            && overdue_flushes >= ANIM_RATE_MAX_OVERDUE_FLUSHES) ==> act == RATE_ACT_DEFER,
        (stride > 1u32 && !phase_due && due != 0 && !held_le_max && held_le_hard && !overdue_same_pass
            && overdue_flushes < ANIM_RATE_MAX_OVERDUE_FLUSHES) ==> act == RATE_ACT_RUN_CHARGE_OVERDUE,
))]
pub const fn rate_defer_decision(
    stride: u32,
    due: i32,
    phase_due: bool,
    held_le_max: bool,
    held_le_hard: bool,
    overdue_same_pass: bool,
    overdue_flushes: i32,
) -> u8 {
    if stride <= 1 || phase_due {
        return RATE_ACT_RUN;
    }
    if due == 0 {
        if !overdue_same_pass {
            return RATE_ACT_RUN_CHARGE_OVERDUE;
        }
        return RATE_ACT_RUN;
    }
    if held_le_max {
        return RATE_ACT_DEFER;
    }
    if held_le_hard && !overdue_same_pass {
        if overdue_flushes < ANIM_RATE_MAX_OVERDUE_FLUSHES {
            return RATE_ACT_RUN_CHARGE_OVERDUE;
        }
        return RATE_ACT_DEFER;
    }
    RATE_ACT_RUN
}

/// Validate and clamp a `ComposeCause` discriminant into `0..ANIM_COMPOSE_CAUSE_COUNT (6)` (`DbAnim.Census.cs`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(idx =>
    ensures
        idx < ANIM_COMPOSE_CAUSE_COUNT,
        (0 <= cause && (cause as usize) < ANIM_COMPOSE_CAUSE_COUNT) ==> idx == cause as usize,
        (cause < 0 || (cause as usize) >= ANIM_COMPOSE_CAUSE_COUNT) ==> idx == 0,
))]
pub const fn census_cause_index(cause: i32) -> usize {
    if cause >= 0 && (cause as usize) < ANIM_COMPOSE_CAUSE_COUNT {
        cause as usize
    } else {
        0
    }
}

// ===========================================================================
// Verus End-to-End Formal Contract Proofs
// ===========================================================================

#[cfg(verus_keep_ghost)]
verus! {
    /// Proves critical animation event & rate invariants end-to-end:
    /// 1. Forward and reverse wrap-around split windows `(tail, head)` are STRICTLY DISJOINT
    ///    (no event timestamp can ever double-fire across a loop wrap).
    /// 2. Consecutive non-wrapping forward steps `(t0, t1]` and `(t1, t2]` are disjoint and
    ///    partition `(t0, t2]` (no double-fire on boundary `t1`, no missed event).
    /// 3. `rate_stride_for_band` always yields a power-of-two stride in `{1, 2, 4, 8}`, band 0 is
    ///    always phase-due, and overdue objects past `MaxHeldHard` are NEVER starved.
    pub fn prove_events_rate_invariants(
        at: i64,
        t0: i64,
        t1: i64,
        t2: i64,
        band: i32,
        pass: i32,
        root_idx: i32,
        overdue_flushes: i32,
    )
        requires
            t0 <= t1 && t1 <= t2,
    {
        // 1a. Forward wrap disjointness (`t2 > t0` => from = t2, to = t0).
        if t2 > t0 {
            let in_tail = event_in_wrap_tail_i64(at, t2, false);
            let in_head = event_in_wrap_head_i64(at, t0, false);
            assert(!(in_tail && in_head));
        }

        // 1b. Reverse wrap disjointness (`t0 < t2` => from = t0, to = t2).
        if t0 < t2 {
            let in_tail = event_in_wrap_tail_i64(at, t0, true);
            let in_head = event_in_wrap_head_i64(at, t2, true);
            assert(!(in_tail && in_head));
        }

        // 2. Consecutive forward steps `(t0, t1]` and `(t1, t2]` are disjoint & complete.
        let s1 = event_in_nonwrap_i64(at, t0, t1, false);
        let s2 = event_in_nonwrap_i64(at, t1, t2, false);
        let combined = event_in_nonwrap_i64(at, t0, t2, false);
        assert(!(s1 && s2));
        assert((s1 || s2) <==> combined);
        let at_start = event_in_nonwrap_i64(t0, t0, t1, false);
        assert(!at_start);

        // 3. Rate stride, band-0 always due, hard-ceiling anti-starvation.
        let stride = rate_stride_for_band(band);
        assert(spec_is_rate_stride(stride as int));
        let due1 = rate_phase_due(pass, root_idx, 1);
        let act_over = rate_defer_decision(stride, 1, false, false, false, false, overdue_flushes);
        assert(due1 && act_over != RATE_ACT_DEFER);
    }
}

// ===========================================================================
// NaN/Inf-Safe Float Event & Rate Kernels (`verifier::external`)
// ===========================================================================

/// Collect matching event indices in exact engine order (`DbAnim.Events.FireEvents`/`FireWindow`),
/// eliminating the `+/-1e9` sentinel cutoff and guarding `NaN` timestamps.
/// Returns the number of indices written into `out_indices`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn event_collect_window(
    times: &[f32],
    from: f32,
    to: f32,
    reverse: bool,
    out_indices: &mut [u32],
) -> usize {
    if times.is_empty() || out_indices.is_empty() || !from.is_finite() || !to.is_finite() {
        return 0;
    }
    let n = times.len();
    let cap = out_indices.len();
    let mut written: usize = 0;

    if !reverse {
        if from > to {
            // Wrap forward: tail `(from, +inf)`, then head `(-inf, to]`.
            let mut i = 0;
            while i < n && written < cap {
                let at = times[i];
                if at.is_finite() && at > from {
                    out_indices[written] = i as u32;
                    written += 1;
                }
                i += 1;
            }
            let mut i = 0;
            while i < n && written < cap {
                let at = times[i];
                if at.is_finite() && at <= to {
                    out_indices[written] = i as u32;
                    written += 1;
                }
                i += 1;
            }
        } else {
            let mut i = 0;
            while i < n && written < cap {
                let at = times[i];
                if at.is_finite() && from < at && at <= to {
                    out_indices[written] = i as u32;
                    written += 1;
                }
                i += 1;
            }
        }
    } else if from < to {
        // Wrap reverse: tail `(-inf, from)`, then head `[to, +inf)` in descending index order.
        let mut i = n;
        while i > 0 && written < cap {
            i -= 1;
            let at = times[i];
            if at.is_finite() && at < from {
                out_indices[written] = i as u32;
                written += 1;
            }
        }
        let mut i = n;
        while i > 0 && written < cap {
            i -= 1;
            let at = times[i];
            if at.is_finite() && at >= to {
                out_indices[written] = i as u32;
                written += 1;
            }
        }
    } else {
        let mut i = n;
        while i > 0 && written < cap {
            i -= 1;
            let at = times[i];
            if at.is_finite() && to <= at && at < from {
                out_indices[written] = i as u32;
                written += 1;
            }
        }
    }
    written
}

/// Adaptive distance multiplier for `alloy.animdist` from active in-view creature count (`DbAnim.Rate.ChooseCrowdScale`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn rate_choose_crowd_scale(active_creatures: i32) -> f32 {
    if active_creatures <= ANIM_CROWD_SOFT_START {
        return 1.0;
    }
    if active_creatures >= ANIM_CROWD_FULL_AT {
        return RATE_CROWD_MIN_SCALE;
    }
    let t = ((active_creatures - ANIM_CROWD_SOFT_START) as f32)
        / ((ANIM_CROWD_FULL_AT - ANIM_CROWD_SOFT_START) as f32);
    1.0 - t * (1.0 - RATE_CROWD_MIN_SCALE)
}

/// In-place zero-alloc heapsort over finite `f32` values (`#![no_std]`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn sort_finite_f32(a: &mut [f32]) {
    let n = a.len();
    if n < 2 {
        return;
    }
    // Build max-heap.
    let mut start = n / 2;
    while start > 0 {
        start -= 1;
        sift_down(a, start, n);
    }
    // Extract elements in ascending order.
    let mut end = n;
    while end > 1 {
        end -= 1;
        a.swap(0, end);
        sift_down(a, 0, end);
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn sift_down(a: &mut [f32], mut root: usize, end: usize) {
    loop {
        let left = root * 2 + 1;
        if left >= end {
            break;
        }
        let right = left + 1;
        let mut swap = root;
        if a[swap] < a[left] {
            swap = left;
        }
        if right < end && a[swap] < a[right] {
            swap = right;
        }
        if swap == root {
            break;
        }
        a.swap(root, swap);
        root = swap;
    }
}

/// Sort finite non-negative creature squared distances in-place and compute the 1/1, 1/2, 1/4 rank cutoffs
/// (`DbAnim.Rate.ComputeRankCutoffs`). Fixes C# NaN sorting distortion by filtering non-finite/negative values first.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn rate_compute_rank_cutoffs(dist_sq: &mut [f32]) -> RateRankCutoffs {
    // Compact finite non-negative distances to `[0..valid]`.
    let mut valid: usize = 0;
    let mut i: usize = 0;
    while i < dist_sq.len() {
        let v = dist_sq[i];
        if v.is_finite() && v >= 0.0 {
            dist_sq[valid] = v;
            valid += 1;
        }
        i += 1;
    }
    if valid <= ANIM_RANK_BAND1_MAX {
        return RateRankCutoffs {
            rank1_max_sq: f32::INFINITY,
            rank2_max_sq: f32::INFINITY,
            rank4_max_sq: f32::INFINITY,
        };
    }
    sort_finite_f32(&mut dist_sq[..valid]);
    RateRankCutoffs {
        rank1_max_sq: dist_sq[ANIM_RANK_BAND1_MAX - 1],
        rank2_max_sq: if valid > ANIM_RANK_BAND2_MAX {
            dist_sq[ANIM_RANK_BAND2_MAX - 1]
        } else {
            f32::INFINITY
        },
        rank4_max_sq: if valid > ANIM_RANK_BAND4_MAX {
            dist_sq[ANIM_RANK_BAND4_MAX - 1]
        } else {
            f32::INFINITY
        },
    }
}

/// Three-band rate ladder (1/1, 1/2, 1/4) with single-step transitions and 15% hysteresis (`DbAnim.Rate.ChooseRateBand`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn rate_choose_band3(dist: f32, near: f32, far: f32, cur: i32) -> i32 {
    if !near.is_finite()
        || !far.is_finite()
        || !dist.is_finite()
        || !(near > 0.0)
        || !(far > near)
        || !(dist >= 0.0)
    {
        return 0;
    }
    if cur < 0 || cur > 2 {
        return 0;
    }
    let plain = if dist > far {
        2
    } else if dist > near {
        1
    } else {
        0
    };
    if plain == cur {
        return cur;
    }
    let up = 1.0 + RATE_BAND_HYST;
    if plain > cur {
        let edge = if cur == 0 { near } else { far };
        if dist > edge * up { cur + 1 } else { cur }
    } else {
        let down_edge = if cur == 1 { near } else { far };
        if dist * up < down_edge { cur - 1 } else { cur }
    }
}

/// Four-band rate ladder (1/1, 1/2, 1/4, 1/8) with single-step transitions and 15% hysteresis (`DbAnim.Rate.ChooseRateBand4`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn rate_choose_band4(dist: f32, near: f32, far: f32, very_far: f32, cur: i32) -> i32 {
    if !near.is_finite()
        || !far.is_finite()
        || !very_far.is_finite()
        || !dist.is_finite()
        || !(near > 0.0)
        || !(far > near)
        || !(very_far > far)
        || !(dist >= 0.0)
    {
        return 0;
    }
    if cur < 0 || cur > 3 {
        return 0;
    }
    let plain = if dist > very_far {
        3
    } else if dist > far {
        2
    } else if dist > near {
        1
    } else {
        0
    };
    if plain == cur {
        return cur;
    }
    let up = 1.0 + RATE_BAND_HYST;
    if plain > cur {
        let edge = if cur == 0 {
            near
        } else if cur == 1 {
            far
        } else {
            very_far
        };
        if dist > edge * up { cur + 1 } else { cur }
    } else {
        let down_edge = if cur == 1 {
            near
        } else if cur == 2 {
            far
        } else {
            very_far
        };
        if dist * up < down_edge { cur - 1 } else { cur }
    }
}

/// Four-band rank ladder over squared distances with squared 15% hysteresis (`DbAnim.Rate.ChooseRankBand`).
/// Preserves `+Infinity` cutoffs while treating `NaN` cutoffs safely as `+Infinity`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn rate_choose_rank_band(
    dist_sq: f32,
    rank1_max_sq: f32,
    rank2_max_sq: f32,
    rank4_max_sq: f32,
    mut cur: i32,
) -> i32 {
    if !dist_sq.is_finite() || !(dist_sq >= 0.0) {
        return 0;
    }
    if cur < 0 || cur > 3 {
        cur = 0;
    }
    let r1 = if rank1_max_sq.is_nan() { f32::INFINITY } else { rank1_max_sq };
    let r2 = if rank2_max_sq.is_nan() { f32::INFINITY } else { rank2_max_sq };
    let r4 = if rank4_max_sq.is_nan() { f32::INFINITY } else { rank4_max_sq };

    let plain = if dist_sq > r4 {
        3
    } else if dist_sq > r2 {
        2
    } else if dist_sq > r1 {
        1
    } else {
        0
    };
    if plain == cur {
        return cur;
    }
    if plain > cur {
        let up_edge = if cur == 0 {
            r1
        } else if cur == 1 {
            r2
        } else {
            r4
        };
        if dist_sq > up_edge * RATE_RANK_HYST_SQ { cur + 1 } else { cur }
    } else {
        let down_edge = if cur == 1 {
            r1
        } else if cur == 2 {
            r2
        } else {
            r4
        };
        if dist_sq * RATE_RANK_HYST_SQ < down_edge { cur - 1 } else { cur }
    }
}

/// Combined distance + closest-N creature rank rate ladder (`DbAnim.Rate.ChooseEffectiveRateBand`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[allow(clippy::too_many_arguments)]
pub fn rate_choose_effective_band(
    dist: f32,
    near: f32,
    far: f32,
    very_far: f32,
    rank_dist_sq: f32,
    rank1_max_sq: f32,
    rank2_max_sq: f32,
    rank4_max_sq: f32,
    is_creature: bool,
    is_player: bool,
    cur: i32,
) -> i32 {
    if is_player
        || !near.is_finite()
        || !far.is_finite()
        || !very_far.is_finite()
        || !(near > 0.0)
        || !(far > near)
        || !(very_far > far)
    {
        return 0;
    }
    let dist_band = rate_choose_band4(dist, near, far, very_far, cur);
    if !is_creature {
        return dist_band;
    }
    let rank_band = rate_choose_rank_band(rank_dist_sq, rank1_max_sq, rank2_max_sq, rank4_max_sq, cur);
    if dist_band >= rank_band { dist_band } else { rank_band }
}

/// Full rate-step deferral and time accumulator (`DbAnim.Rate.RateStep`), fixing NaN/negative `dt` poisoning.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn rate_step_time(
    dt: f32,
    held: f32,
    band: i32,
    due: i32,
    pass: i32,
    root_idx: i32,
    overdue_same_pass: bool,
    overdue_flushes: i32,
) -> RateStepOut {
    let safe_dt = if dt.is_finite() && dt > 0.0 { dt } else { 0.0 };
    let safe_held = if held.is_finite() && held > 0.0 { held } else { 0.0 };
    let total = safe_held + safe_dt;
    let stride = rate_stride_for_band(band);
    let phase_due = rate_phase_due(pass, root_idx, stride);
    let action = rate_defer_decision(
        stride,
        due,
        phase_due,
        total <= RATE_MAX_HELD,
        total <= RATE_MAX_HELD_HARD,
        overdue_same_pass,
        overdue_flushes,
    );
    if action == RATE_ACT_DEFER {
        RateStepOut {
            step_dt: -1.0,
            next_held: total,
            action,
            _pad: [0; 3],
        }
    } else {
        RateStepOut {
            step_dt: total,
            next_held: 0.0,
            action,
            _pad: [0; 3],
        }
    }
}
