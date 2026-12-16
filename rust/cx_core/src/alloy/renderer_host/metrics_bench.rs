//! Verus-verified period-logging cadence, div-by-zero-safe metrics averages, `/alloy bench`
//! step state machine, `StaleAudit` cadence/bounds, `RspShim` invariants/period, and
//! acoustic triangle area filtering for `AlloyRendererHost`.

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

use super::types::{
    BENCH_ACT_BEGIN_MEASURE, BENCH_ACT_IDLE, BENCH_ACT_LOG_AND_FINISH, BENCH_ACT_LOG_AND_NEXT,
    BENCH_ACT_MEASURING, BENCH_ACT_SETTLING, BenchStepOut, BenchTickVerdict, BenchTopSavingsOut,
    PeriodCadenceOut, RENDERER_BENCH_MAX_STEPS, RENDERER_BENCH_SAVING_THRESH,
    RENDERER_FIRST_LOG_AT, RENDERER_LOG_EVERY, RENDERER_STALE_AUDIT_NAMED, RSP_ACT_PASS,
    RSP_ACT_SWALLOW, RspPeriodOut, StaleAuditTickOut,
};

// ===========================================================================
// 1. Period-Logging Cadence & Safe Metrics Division
// ===========================================================================

/// Advance the `[alloy]` period frame counter (`FirstLogAt = 120`, then `LogEvery = 900`).
/// Guarantees `report_frames >= 1` whenever `should_report == 1` (never divides by zero).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
    ensures
        out.should_report == 1u8 ==> (out.report_frames >= 1 && out.next_frames == 0 && out.next_logged_once == 1u8),
        out.should_report == 0u8 ==> (
            out.report_frames == 0
            && out.next_frames >= 1
            && out.next_frames < (if logged_once { RENDERER_LOG_EVERY } else { RENDERER_FIRST_LOG_AT })
            && out.next_logged_once == (if logged_once { 1u8 } else { 0u8 })
        ),
        (!logged_once && cur_frames == RENDERER_FIRST_LOG_AT - 1) ==> (out.should_report == 1u8 && out.report_frames == RENDERER_FIRST_LOG_AT),
        (logged_once && cur_frames == RENDERER_LOG_EVERY - 1) ==> (out.should_report == 1u8 && out.report_frames == RENDERER_LOG_EVERY),
))]
pub const fn renderer_period_cadence_step(cur_frames: i32, logged_once: bool) -> PeriodCadenceOut {
    let period = if logged_once {
        RENDERER_LOG_EVERY
    } else {
        RENDERER_FIRST_LOG_AT
    };
    let base = if cur_frames < 0 { 0 } else { cur_frames };
    let inc = if base == i32::MAX { i32::MAX } else { base + 1 };
    if inc >= period {
        PeriodCadenceOut {
            next_frames: 0,
            report_frames: inc,
            should_report: 1,
            next_logged_once: 1,
            _pad0: 0,
            _pad1: 0,
        }
    } else {
        PeriodCadenceOut {
            next_frames: inc,
            report_frames: 0,
            should_report: 0,
            next_logged_once: if logged_once { 1 } else { 0 },
            _pad0: 0,
            _pad1: 0,
        }
    }
}

/// Overflow- and div-by-zero-safe integer division (`denom <= 0` returns `0`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        denom <= 0 ==> r == 0,
        (num >= 0 && denom > 0) ==> (r >= 0 && r as int == (num as int) / (denom as int)),
))]
pub fn renderer_safe_div_i64(num: i64, denom: i64) -> i64 {
    if denom <= 0 {
        return 0;
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        if num >= 0 {
            assert(0 <= (num as int) / (denom as int) && (num as int) / (denom as int) <= num as int)
                by (nonlinear_arith)
                requires num >= 0, denom > 0;
        }
    }
    num / denom
}

/// Div-by-zero-safe per-frame float rate (`frames <= 0` returns `0.0`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn renderer_per_frame_rate(total: i64, frames: i32) -> f32 {
    if frames <= 0 {
        0.0
    } else {
        (total as f32) / (frames as f32)
    }
}

/// Div-by-zero-safe draws-per-batch average (`batches <= 0` returns `0.0`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn renderer_draws_per_batch(draws: i64, batches: i64) -> f32 {
    if batches <= 0 {
        0.0
    } else {
        (draws as f32) / (batches as f32)
    }
}

// ===========================================================================
// 2. `/alloy bench` State Machine (Verus-Verified Bounds & Transitions)
// ===========================================================================

/// Validate `/alloy bench` arming parameters (bounded step count, positive settle & measure,
/// overflow-free `settle + measure`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (total_steps >= 1
            && total_steps <= RENDERER_BENCH_MAX_STEPS as i32
            && settle >= 1
            && measure >= 1
            && settle <= i32::MAX - measure),
))]
pub const fn bench_arm_valid(total_steps: i32, settle: i32, measure: i32) -> bool {
    total_steps >= 1
        && total_steps <= RENDERER_BENCH_MAX_STEPS as i32
        && settle >= 1
        && measure >= 1
        && settle <= i32::MAX - measure
}

/// Advance the `/alloy bench` step state machine by one presented frame.
/// Guarantees bounded step indices (`0 <= completed_step < total_steps`, `0 <= next_step < total_steps`
/// on continuation), exact warmup->measure transition at `settle`, and clean completion/abort.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
    ensures
        !active ==> (out.action == BENCH_ACT_IDLE && out.next_active == 0u8),
        out.action == BENCH_ACT_IDLE ==> out.next_active == 0u8,
        out.action == BENCH_ACT_BEGIN_MEASURE ==> (out.next_frame == settle && out.next_active == 1u8 && out.next_step == step),
        out.action == BENCH_ACT_LOG_AND_NEXT ==> (
            0 <= out.completed_step && out.completed_step < total_steps
            && out.next_step == out.completed_step + 1
            && out.next_step < total_steps
            && out.next_frame == 0
            && out.next_active == 1u8
        ),
        out.action == BENCH_ACT_LOG_AND_FINISH ==> (
            0 <= out.completed_step && out.completed_step < total_steps
            && out.next_step == total_steps
            && out.next_frame == 0
            && out.next_active == 0u8
        ),
))]
pub const fn bench_tick_step(
    active: bool,
    step: i32,
    total_steps: i32,
    frame: i32,
    settle: i32,
    measure: i32,
) -> BenchTickVerdict {
    if !active
        || !bench_arm_valid(total_steps, settle, measure)
        || step < 0
        || step >= total_steps
    {
        return BenchTickVerdict {
            completed_step: 0,
            next_step: 0,
            next_frame: 0,
            action: BENCH_ACT_IDLE,
            next_active: 0,
            _pad0: 0,
            _pad1: 0,
        };
    }

    let next_f = if frame < 0 {
        1
    } else if frame == i32::MAX {
        i32::MAX
    } else {
        frame + 1
    };

    if next_f < settle {
        return BenchTickVerdict {
            completed_step: step,
            next_step: step,
            next_frame: next_f,
            action: BENCH_ACT_SETTLING,
            next_active: 1,
            _pad0: 0,
            _pad1: 0,
        };
    }
    if next_f == settle {
        return BenchTickVerdict {
            completed_step: step,
            next_step: step,
            next_frame: next_f,
            action: BENCH_ACT_BEGIN_MEASURE,
            next_active: 1,
            _pad0: 0,
            _pad1: 0,
        };
    }
    let window_end = settle + measure;
    if next_f < window_end {
        return BenchTickVerdict {
            completed_step: step,
            next_step: step,
            next_frame: next_f,
            action: BENCH_ACT_MEASURING,
            next_active: 1,
            _pad0: 0,
            _pad1: 0,
        };
    }
    let next_step = step + 1;
    if next_step >= total_steps {
        BenchTickVerdict {
            completed_step: step,
            next_step: total_steps,
            next_frame: 0,
            action: BENCH_ACT_LOG_AND_FINISH,
            next_active: 0,
            _pad0: 0,
            _pad1: 0,
        }
    } else {
        BenchTickVerdict {
            completed_step: step,
            next_step,
            next_frame: 0,
            action: BENCH_ACT_LOG_AND_NEXT,
            next_active: 1,
            _pad0: 0,
            _pad1: 0,
        }
    }
}

/// Compute div-by-zero- and NaN-safe timing/FPS/scene-mover rates for one finished bench step.
#[allow(clippy::too_many_arguments)]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn bench_compute_metrics(
    verdict: BenchTickVerdict,
    now_ticks: i64,
    t0_ticks: i64,
    freq: i64,
    measure: i32,
    base_frame_ms: f64,
    hot_delta: i64,
    sph_delta: i64,
    eng_delta: i64,
    mov_delta: i64,
) -> BenchStepOut {
    let dt = now_ticks.saturating_sub(t0_ticks);
    let dt_clamped = if dt < 0 { 0 } else { dt };
    let frame_ms = if freq > 0 && measure > 0 {
        let raw = (dt_clamped as f64) * 1000.0 / (freq as f64) / (measure as f64);
        if raw.is_finite() && raw >= 0.0 { raw } else { 0.0 }
    } else {
        0.0
    };
    let fps = if frame_ms > 1e-6 {
        1000.0 / frame_ms
    } else {
        0.0
    };
    let eff_base = if verdict.completed_step == 0 {
        frame_ms
    } else if base_frame_ms.is_finite() {
        base_frame_ms
    } else {
        0.0
    };
    let delta_ms = frame_ms - eff_base;
    let inv_m = if measure > 0 { 1.0 / (measure as f64) } else { 0.0 };
    BenchStepOut {
        frame_ms,
        fps,
        delta_ms,
        hot_per_frame: (hot_delta as f64) * inv_m,
        sph_per_frame: (sph_delta as f64) * inv_m,
        eng_per_frame: (eng_delta as f64) * inv_m,
        mov_per_frame: (mov_delta as f64) * inv_m,
        completed_step: verdict.completed_step,
        next_step: verdict.next_step,
        next_frame: verdict.next_frame,
        action: verdict.action,
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
    }
}

/// Non-mutating, NaN-safe selection of the top 3 wall frame-time savings (`saved[1..count]`,
/// strictly `< -0.05` ms). Fixes C# `NaN >= -0.05 == false` bug and avoids mutating `saved`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn bench_top_savings(saved: &[f64], count: usize) -> BenchTopSavingsOut {
    let n = count.min(saved.len());
    let mut idxs = [-1i32; 3];
    let mut vals = [0.0f64; 3];
    let mut found = 0usize;
    while found < 3 {
        let mut best: i32 = -1;
        let mut best_val: f64 = 0.0;
        let mut i = 1usize;
        while i < n {
            let v = saved[i];
            let already = (found > 0 && idxs[0] == i as i32)
                || (found > 1 && idxs[1] == i as i32);
            if !already && v.is_finite() && v < RENDERER_BENCH_SAVING_THRESH {
                if best < 0 || v < best_val {
                    best = i as i32;
                    best_val = v;
                }
            }
            i += 1;
        }
        if best < 0 {
            break;
        }
        idxs[found] = best;
        vals[found] = best_val;
        found += 1;
    }
    BenchTopSavingsOut {
        val0: vals[0],
        val1: vals[1],
        val2: vals[2],
        count: found as i32,
        idx0: idxs[0],
        idx1: idxs[1],
        idx2: idxs[2],
    }
}

/// Compute elapsed minutes for a bench run safely (never NaN/Inf/negative).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn bench_elapsed_minutes(now_ticks: i64, start_ticks: i64, freq: i64) -> f64 {
    if freq <= 0 {
        return 0.0;
    }
    let dt = now_ticks.saturating_sub(start_ticks);
    if dt <= 0 {
        return 0.0;
    }
    let mins = (dt as f64) / (freq as f64) / 60.0;
    if mins.is_finite() && mins >= 0.0 { mins } else { 0.0 }
}

// ===========================================================================
// 3. StaleAudit Cadence, Bounds & NaN-Safe Comparison
// ===========================================================================

/// Advance `StaleAudit` frame counter and decide whether an audit runs on this frame.
/// Safe against `period <= 0` (disabled) and `i64::MAX` overflow.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
    ensures
        period <= 0 ==> (out.should_audit == 0u8 && out.next_frame == cur_frame),
        period > 0 ==> (
            out.next_frame >= 1
            && (out.should_audit == 1u8 <==> out.next_frame % (period as i64) == 0)
        ),
))]
pub const fn stale_audit_tick_step(period: i32, cur_frame: i64) -> StaleAuditTickOut {
    if period <= 0 {
        return StaleAuditTickOut {
            next_frame: cur_frame,
            should_audit: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
            _pad3: 0,
            _pad4: 0,
            _pad5: 0,
            _pad6: 0,
        };
    }
    let nf = if cur_frame < 0 || cur_frame == i64::MAX {
        1
    } else {
        cur_frame + 1
    };
    let should = if nf % (period as i64) == 0 { 1 } else { 0 };
    StaleAuditTickOut {
        next_frame: nf,
        should_audit: should,
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
        _pad3: 0,
        _pad4: 0,
        _pad5: 0,
        _pad6: 0,
    }
}

/// Safe copy / slot bound for `StaleMirrorRecords` & `StaleMirrorHandles`:
/// `min(max(cap, 0), dst_len, src_len)`. Fixes negative `cap` and `cap > array.Length` crashes!
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <= dst_len,
        r <= src_len,
        cap <= 0 ==> r == 0,
        cap > 0 ==> r <= cap as usize,
))]
pub const fn stale_audit_mirror_limit(cap: i32, dst_len: usize, src_len: usize) -> usize {
    if cap <= 0 {
        return 0;
    }
    let c = cap as usize;
    let m1 = if c < dst_len { c } else { dst_len };
    if m1 < src_len { m1 } else { src_len }
}

/// Bounds guard for a single dirty slot index in `StaleMirrorRecords` / `StaleMirrorHandles`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (slot >= 0 && (slot as usize) < limit),
))]
pub const fn stale_audit_slot_in_bounds(slot: i32, limit: usize) -> bool {
    slot >= 0 && (slot as usize) < limit
}

/// Whether a mismatched slot should emit a detailed `StaleAudit` log line.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (!already_said && total_mismatch <= RENDERER_STALE_AUDIT_NAMED),
))]
pub const fn stale_audit_should_log_slot(already_said: bool, total_mismatch: i64) -> bool {
    !already_said && total_mismatch <= RENDERER_STALE_AUDIT_NAMED
}

/// NaN-aware float difference for `StaleAuditSlot` (two NaNs do not falsely trigger stale alarm).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn stale_audit_floats_differ(cpu: f32, gpu: f32) -> bool {
    if cpu.is_nan() && gpu.is_nan() {
        false
    } else {
        cpu != gpu
    }
}

// ===========================================================================
// 4. RspShim Classification, Invariants & Period Cadence
// ===========================================================================

/// Verify `RspShim` chain priority and distinct Scene vtable slot invariants.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (swallow_prio > draw_stats_prio && bin_slot != emitter_slot),
))]
pub const fn rsp_shim_invariants_ok(
    swallow_prio: i32,
    draw_stats_prio: i32,
    bin_slot: i32,
    emitter_slot: i32,
) -> bool {
    swallow_prio > draw_stats_prio && bin_slot != emitter_slot
}

/// Classify a 3D draw funnel call (`RenderVertexData` or `RenderVertexStreamData`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (if armed && !engine_frame { RSP_ACT_SWALLOW } else { RSP_ACT_PASS }),
))]
pub const fn rsp_shim_draw_action(armed: bool, engine_frame: bool) -> u8 {
    if armed && !engine_frame {
        RSP_ACT_SWALLOW
    } else {
        RSP_ACT_PASS
    }
}

/// Advance `RspShim.Period` cadence (`LogEvery = 900`) and compute div-by-zero-safe swallowed/frame.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
    ensures
        out.should_report == 1u8 ==> (
            out.frames >= RENDERER_LOG_EVERY as i64
            && out.frames > 0
            && out.swallowed_per_frame >= 0
            && out.passed >= 0
        ),
        out.should_report == 0u8 ==> (
            out.frames >= 1 && out.frames < RENDERER_LOG_EVERY as i64
        ),
))]
pub fn rsp_shim_period_step(
    cur_frames: i64,
    swallowed: i64,
    passed: i64,
    borrowed: i32,
    last_ref_tex: i32,
) -> RspPeriodOut {
    let nf = if cur_frames < 0 || cur_frames == i64::MAX {
        1
    } else {
        cur_frames + 1
    };
    if nf < RENDERER_LOG_EVERY as i64 {
        return RspPeriodOut {
            frames: nf,
            swallowed_per_frame: 0,
            passed: 0,
            borrowed_delta: 0,
            should_report: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
        };
    }
    let sw = if swallowed <= 0 {
        0
    } else {
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(0 <= (swallowed as int) / (nf as int) && (swallowed as int) / (nf as int) <= swallowed as int)
                by (nonlinear_arith)
                requires swallowed > 0, nf > 0;
        }
        swallowed / nf
    };
    let ps = if passed < 0 { 0 } else { passed };
    let bdiff: i64 = (borrowed as i64) - (last_ref_tex as i64);
    let borrowed_delta: i32 = if bdiff > i32::MAX as i64 {
        i32::MAX
    } else if bdiff < i32::MIN as i64 {
        i32::MIN
    } else {
        bdiff as i32
    };
    RspPeriodOut {
        frames: nf,
        swallowed_per_frame: sw,
        passed: ps,
        borrowed_delta,
        should_report: 1,
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
    }
}

// ===========================================================================
// 5. Acoustic Triangle Filter (NaN-Safe)
// ===========================================================================

/// True iff triangle area is finite and at least `max(min_area, 0)` (rejects NaN/Inf triangles!).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn acoustic_tri_passes(area: f32, min_area: f32) -> bool {
    if !area.is_finite() {
        return false;
    }
    let floor = if min_area.is_finite() && min_area > 0.0 {
        min_area
    } else {
        0.0
    };
    area >= floor
}
