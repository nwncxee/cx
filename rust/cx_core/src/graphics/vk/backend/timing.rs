//! Timing, tally, stall, and depth range (`VkBackend.{Timing,Tally,Stall,DepthRange}`).

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

use super::types::*;

/// Safe non-underflowing GPU timestamp tick delta (`end >= begin ? end - begin : 0`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        end >= begin ==> r == end - begin,
        end < begin ==> r == 0,
))]
pub const fn vk_timestamp_delta_ticks(begin: u64, end: u64) -> u64 {
    if end >= begin { end - begin } else { 0 }
}

/// Convert timestamp pair to nanoseconds (`0.0` when `end < begin` or `tick_ns <= 0`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn vk_timestamp_delta_ns(begin: u64, end: u64, tick_ns: f64) -> f64 {
    if end < begin || !tick_ns.is_finite() || tick_ns <= 0.0 {
        0.0
    } else {
        (end - begin) as f64 * tick_ns
    }
}

/// Convert timestamp pair to milliseconds (`0.0` when `end < begin` or `tick_ns <= 0`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn vk_timestamp_delta_ms(begin: u64, end: u64, tick_ns: f64) -> f64 {
    vk_timestamp_delta_ns(begin, end, tick_ns) / 1_000_000.0
}

/// Convert Stopwatch ticks to milliseconds safely (`0.0` when `freq <= 0`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn vk_ticks_to_ms(ticks: i64, freq: i64) -> f64 {
    if freq <= 0 {
        0.0
    } else {
        (ticks as f64) * 1000.0 / (freq as f64)
    }
}

/// Begin one pass timestamp label (`VkBackend.BeginPassTimestamp`).
/// Proves emitted query indices always lie in `[0, MAX_TIMING_SLOTS * PASS_QUERIES_PER_SLOT)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        0 <= pass_slot && pass_slot < MAX_TIMING_SLOTS,
        0 <= old(st).pair_count && old(st).pair_count <= MAX_PASS_PAIRS,
        old(st).depth >= 0,
    ensures
        final(st).depth >= old(st).depth,
        final(st).pair_count == old(st).pair_count,
        r.emit == 0 || r.emit == 1,
        r.emit == 1 ==> (
            old(st).depth == 0
                && pass_timing
                && old(st).pair_count < MAX_PASS_PAIRS
                && final(st).active == 1
                && (r.query_index as int) == (pass_slot as int) * (PASS_QUERIES_PER_SLOT as int) + (old(st).pair_count as int) * 2
                && (r.query_index as int) + 1 < (MAX_TIMING_SLOTS as int) * (PASS_QUERIES_PER_SLOT as int)
        ),
        r.emit == 0 ==> final(st).active == old(st).active,
))]
pub fn vk_pass_ts_begin(pass_slot: i32, pass_timing: bool, st: &mut PassTsState) -> PassTsAction {
    let mut act = PassTsAction {
        query_index: 0,
        emit: 0,
        _pad: [0; 3],
    };
    if st.depth == 0 && pass_timing && st.pair_count < MAX_PASS_PAIRS {
        act.query_index = (pass_slot * PASS_QUERIES_PER_SLOT + st.pair_count * 2) as u32;
        act.emit = 1;
        st.active = 1;
    }
    if st.depth < i32::MAX {
        st.depth += 1;
    }
    act
}

/// End one pass timestamp label (`VkBackend.EndPassTimestamp`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        0 <= pass_slot && pass_slot < MAX_TIMING_SLOTS,
        0 <= old(st).pair_count && old(st).pair_count <= MAX_PASS_PAIRS,
        old(st).active != 0 ==> old(st).pair_count < MAX_PASS_PAIRS,
        old(st).depth >= 0,
    ensures
        final(st).depth >= 0,
        final(st).pair_count <= MAX_PASS_PAIRS,
        r.emit == 0 || r.emit == 1,
        old(st).depth == 0 ==> (
            r.emit == 0
                && final(st).depth == 0
                && final(st).pair_count == old(st).pair_count
                && final(st).active == old(st).active
        ),
        r.emit == 1 ==> (
            old(st).depth == 1
                && old(st).active != 0
                && final(st).active == 0
                && final(st).depth == 0
                && final(st).pair_count == old(st).pair_count + 1
                && (r.query_index as int) == (pass_slot as int) * (PASS_QUERIES_PER_SLOT as int) + (old(st).pair_count as int) * 2 + 1
                && (r.query_index as int) < (MAX_TIMING_SLOTS as int) * (PASS_QUERIES_PER_SLOT as int)
        ),
))]
pub fn vk_pass_ts_end(pass_slot: i32, st: &mut PassTsState) -> PassTsAction {
    let mut act = PassTsAction {
        query_index: 0,
        emit: 0,
        _pad: [0; 3],
    };
    if st.depth == 0 {
        return act;
    }
    st.depth -= 1;
    if st.depth == 0 && st.active != 0 {
        act.query_index = (pass_slot * PASS_QUERIES_PER_SLOT + st.pair_count * 2 + 1) as u32;
        act.emit = 1;
        st.pair_count += 1;
        st.active = 0;
    }
    act
}

/// Close any unclosed pass timestamp label at command-buffer end
/// (`VkBackend.ClosePendingPassTimestamps`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        0 <= pass_slot && pass_slot < MAX_TIMING_SLOTS,
        0 <= old(st).pair_count && old(st).pair_count <= MAX_PASS_PAIRS,
        old(st).active != 0 ==> old(st).pair_count < MAX_PASS_PAIRS,
    ensures
        final(st).depth == 0,
        final(st).active == 0,
        final(st).pair_count <= MAX_PASS_PAIRS,
        (old(st).active != 0) <==> r.emit == 1,
))]
pub fn vk_pass_ts_close_pending(pass_slot: i32, st: &mut PassTsState) -> PassTsAction {
    let mut act = PassTsAction {
        query_index: 0,
        emit: 0,
        _pad: [0; 3],
    };
    if st.active != 0 {
        act.query_index = (pass_slot * PASS_QUERIES_PER_SLOT + st.pair_count * 2 + 1) as u32;
        act.emit = 1;
        st.pair_count += 1;
        st.active = 0;
    }
    st.depth = 0;
    act
}

/// Trim trailing NUL bytes and compute FNV-1a 64-bit hash (`VkBackend.InternPassLabel`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn vk_fnv1a_64_trim_nul(bytes: &[u8]) -> Fnv64TrimResult {
    let mut len = bytes.len();
    while len > 0 && bytes[len - 1] == 0 {
        len -= 1;
    }
    let mut h: u64 = 14_695_981_039_346_656_037u64;
    let mut i = 0usize;
    while i < len {
        h ^= bytes[i] as u64;
        h = h.wrapping_mul(1_099_511_628_211u64);
        i += 1;
    }
    Fnv64TrimResult {
        hash: h,
        trimmed_len: len,
    }
}

/// Update period per-frame peak upload bytes and peak translation ticks (`VkBackend.FrameTimed`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    ensures
        final(st).peak_bytes >= old(st).peak_bytes,
        final(st).peak_ticks >= old(st).peak_ticks,
        final(st).frame_ticks_mark == translate_ticks,
))]
pub fn vk_update_frame_peaks(
    inline_bytes: i64,
    staged_bytes: i64,
    translate_ticks: i64,
    st: &mut FramePeakState,
) {
    let bytes = if inline_bytes >= 0 && staged_bytes >= 0 {
        if inline_bytes <= i64::MAX - staged_bytes {
            inline_bytes + staged_bytes
        } else {
            i64::MAX
        }
    } else if inline_bytes < 0 && staged_bytes < 0 {
        if inline_bytes >= i64::MIN - staged_bytes {
            inline_bytes + staged_bytes
        } else {
            i64::MIN
        }
    } else {
        inline_bytes + staged_bytes
    };
    let delta_bytes = if bytes >= st.frame_bytes_mark {
        if st.frame_bytes_mark >= 0 || bytes <= i64::MAX + st.frame_bytes_mark {
            bytes - st.frame_bytes_mark
        } else {
            i64::MAX
        }
    } else {
        0
    };
    if delta_bytes > st.peak_bytes {
        st.peak_bytes = delta_bytes;
    }
    let delta_ticks = if translate_ticks >= st.frame_ticks_mark {
        if st.frame_ticks_mark >= 0 || translate_ticks <= i64::MAX + st.frame_ticks_mark {
            translate_ticks - st.frame_ticks_mark
        } else {
            i64::MAX
        }
    } else {
        0
    };
    if delta_ticks > st.peak_ticks {
        st.peak_ticks = delta_ticks;
    }
    st.frame_bytes_mark = bytes;
    st.frame_ticks_mark = translate_ticks;
}

/// Check if `haystack` starts with `prefix`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (haystack@.len() >= prefix@.len()
            && forall|k: int| 0 <= k < prefix@.len() ==> haystack@[k] == prefix@[k]),
))]
fn starts_with_bytes(haystack: &[u8], prefix: &[u8]) -> bool {
    let pn = prefix.len();
    if haystack.len() < pn {
        return false;
    }
    let mut i: usize = 0;
    while i < pn {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= pn,
                pn == prefix.len(),
                haystack.len() >= pn,
                forall|k: int| 0 <= k < i as int ==> haystack@[k] == prefix@[k],
            ]);
            verus_builtin::decreases(pn - i);
        });
        if haystack[i] != prefix[i] {
            return false;
        }
        i += 1;
    }
    true
}

/// Classify a pipeline label into one of the four `PipeFeatures` buckets (`0..4`), or `-1`
/// (`VkBackend.FeatureOf`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r >= -1 && r < TALLY_FEATURE_COUNT,
))]
pub fn vk_tally_feature_of(what: &[u8]) -> i32 {
    if starts_with_bytes(what, b"vk grass ") {
        0
    } else if starts_with_bytes(what, b"vk particles ") {
        1
    } else if starts_with_bytes(what, b"vk probe ") {
        2
    } else if starts_with_bytes(what, b"vk CX window ") {
        3
    } else {
        -1
    }
}

/// Loading-hold state transition (`VkBackend.UnderHold` setter).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == HOLD_TRANS_NONE || r == HOLD_TRANS_LIFT || r == HOLD_TRANS_ENTER || r == HOLD_TRANS_ENTER_AND_CLOSE,
        (was_under_hold == new_under_hold) <==> r == HOLD_TRANS_NONE,
        (was_under_hold && !new_under_hold) <==> r == HOLD_TRANS_LIFT,
        (!was_under_hold && new_under_hold && !has_lifted_at) <==> r == HOLD_TRANS_ENTER,
        (!was_under_hold && new_under_hold && has_lifted_at) <==> r == HOLD_TRANS_ENTER_AND_CLOSE,
))]
pub const fn vk_tally_hold_transition(
    was_under_hold: bool,
    new_under_hold: bool,
    has_lifted_at: bool,
) -> u8 {
    if was_under_hold && !new_under_hold {
        HOLD_TRANS_LIFT
    } else if !was_under_hold && new_under_hold {
        if has_lifted_at {
            HOLD_TRANS_ENTER_AND_CLOSE
        } else {
            HOLD_TRANS_ENTER
        }
    } else {
        HOLD_TRANS_NONE
    }
}

/// Decide counter increments & label captures for one compiled pipeline (`VkBackend.Tallied`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        under_hold ==> (r.inc_held == 1 && r.inc_frame == 0 && r.inc_material == 0 && r.inc_after_lift == 0 && r.inc_others_after_lift == 0),
        !under_hold ==> (r.inc_held == 0 && r.inc_frame == 1 && r.inc_feat_held == 0),
        r.push_missed == 1 ==> (missed_count < TALLY_MISSED_NAMED && r.inc_after_lift == 1),
        r.push_others == 1 ==> (others_count < TALLY_MISSED_NAMED && r.inc_others_after_lift == 1),
))]
pub const fn vk_tally_record_pipeline(
    under_hold: bool,
    in_window: bool,
    material: bool,
    feat: i32,
    missed_count: i32,
    others_count: i32,
) -> TallyRecordPlan {
    let has_feat = feat >= 0 && feat < TALLY_FEATURE_COUNT;
    if under_hold {
        return TallyRecordPlan {
            inc_held: 1,
            inc_feat_held: if has_feat { 1 } else { 0 },
            inc_feat_frame: 0,
            inc_frame: 0,
            inc_material: 0,
            inc_after_lift: 0,
            push_missed: 0,
            inc_others_after_lift: 0,
            push_others: 0,
            _pad: [0; 3],
        };
    }
    let inc_feat_frame = if has_feat && in_window { 1u8 } else { 0u8 };
    if !material {
        return TallyRecordPlan {
            inc_held: 0,
            inc_feat_held: 0,
            inc_feat_frame,
            inc_frame: 1,
            inc_material: 0,
            inc_after_lift: 0,
            push_missed: 0,
            inc_others_after_lift: if in_window { 1 } else { 0 },
            push_others: if in_window && others_count < TALLY_MISSED_NAMED {
                1
            } else {
                0
            },
            _pad: [0; 3],
        };
    }
    TallyRecordPlan {
        inc_held: 0,
        inc_feat_held: 0,
        inc_feat_frame,
        inc_frame: 1,
        inc_material: 1,
        inc_after_lift: if in_window { 1 } else { 0 },
        push_missed: if in_window && missed_count < TALLY_MISSED_NAMED {
            1
        } else {
            0
        },
        inc_others_after_lift: 0,
        push_others: 0,
        _pad: [0; 3],
    }
}

/// Classify what holds a graphics-queue submit back (`VkBackend.StallVerdict`):
/// strict priority Transfer > Async > Acquire > GPU.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == STALL_VERDICT_TRANSFER
            || r == STALL_VERDICT_ASYNC
            || r == STALL_VERDICT_ACQUIRE
            || r == STALL_VERDICT_GPU,
        (transfer_wait > transfer_done) <==> r == STALL_VERDICT_TRANSFER,
        (transfer_wait <= transfer_done && async_wait > async_done) <==> r == STALL_VERDICT_ASYNC,
        (transfer_wait <= transfer_done && async_wait <= async_done && acquire) <==> r == STALL_VERDICT_ACQUIRE,
        (transfer_wait <= transfer_done && async_wait <= async_done && !acquire) <==> r == STALL_VERDICT_GPU,
))]
pub const fn vk_stall_verdict(
    transfer_wait: i64,
    async_wait: i64,
    acquire: bool,
    async_done: i64,
    transfer_done: i64,
) -> u8 {
    if transfer_wait > transfer_done {
        STALL_VERDICT_TRANSFER
    } else if async_wait > async_done {
        STALL_VERDICT_ASYNC
    } else if acquire {
        STALL_VERDICT_ACQUIRE
    } else {
        STALL_VERDICT_GPU
    }
}

/// Whether a recorded `SubmitNote` is still unfinished given graphics timeline value `done`
/// (`VkBackend.SayStall`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        value != 0 ==> (r <==> value > done),
        value == 0 ==> (r <==> after >= done),
))]
pub const fn vk_stall_note_pending(value: i64, after: i64, done: i64) -> bool {
    if value != 0 {
        value > done
    } else {
        after >= done
    }
}

/// Earliest ring sequence index to scan in a stall ring of capacity `ring_cap`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        ring_cap > 0,
    ensures
        r >= 0,
        count > ring_cap ==> r == count - ring_cap,
        count <= ring_cap ==> r == 0,
))]
pub const fn vk_stall_ring_start(count: i64, ring_cap: i64) -> i64 {
    if count > ring_cap {
        count - ring_cap
    } else {
        0
    }
}

/// Validate and clamp a Vulkan viewport depth range to `[0.0, 1.0]` (`VkBackend.DepthRange`).
/// Both GL (`0..1`) and reversed-Z (`min >= max` or `min == max`) ranges within `[0.0, 1.0]`
/// pass through unchanged with `valid = 1`; NaN or out-of-range values clamp into `[0.0, 1.0]`
/// with `valid = 0`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn vk_depth_range_clamp(min_d: f32, max_d: f32) -> DepthRangeF32 {
    let min_ok = min_d.is_finite() && (0.0..=1.0).contains(&min_d);
    let max_ok = max_d.is_finite() && (0.0..=1.0).contains(&max_d);
    let cmin = if min_d.is_finite() { min_d.clamp(0.0, 1.0) } else { 0.0 };
    let cmax = if max_d.is_finite() { max_d.clamp(0.0, 1.0) } else { 1.0 };
    DepthRangeF32 {
        min: cmin,
        max: cmax,
        valid: if min_ok && max_ok { 1 } else { 0 },
        _pad: [0; 3],
    }
}
