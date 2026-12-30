//! Verus-verified `LightmapBake` area/hold/lights/pack/pages/stamps/step state machines
//! (`managed/Alloy/Pass/LightmapBake*.cs`), complementing `crate::alloy::pass::{bake_cache, lightmap_pack}`.
//!
//! Formally verifies:
//! - Hold termination (cap, idle presents/seconds, baseline, silent cap, disabled)
//! - Overflow-free drain-clock frame delta (fixing C# `frame - int.MinValue` wrap bug)
//! - Overflow-free `ClaimsIn` check and `PackOverBudget` `i128` comparison
//! - `BandRows` and `SliceEnd` strict forward progress & termination (fixing `w <= 0` div-by-zero & `i64` overflow)
//! - Area union rect validation & strict `.lmp` blob filename sanitization
//! - Bounded static-caster wait termination (`lm_held_wait_continues`) and dominant-phase selection

use crate::math::{clamp_f32, max_f32, round_ties_even_f32, v3_dist};

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

use super::types::{
    LM_AREA_BAND_BYTES, LM_BLOB_NAME_DIGITS, LM_BLOB_NAME_LEN, LM_BLOCK, LM_FNV_PRIME,
    LM_HELD_WAIT_EXTRA, LM_HOLD_CAP_SEC_I32, LM_HOLD_CAP_SECONDS, LM_HOLD_KEEP,
    LM_HOLD_READ_COPY_PER_FRAME, LM_HOLD_RELEASE_BASELINE, LM_HOLD_RELEASE_CAP,
    LM_HOLD_RELEASE_DISABLED, LM_HOLD_RELEASE_IDLE, LM_HOLD_RELEASE_NO_RECTS,
    LM_HOLD_RELEASE_SILENT_CAP, LM_IDLE_PRESENTS, LM_IDLE_SECONDS, LM_MAX_DRIFT_CLOSES,
    LM_MAX_PAGES, LM_MAX_REMOVAL_CLOSES, LM_MAX_TIERS, LM_OUTDOOR_GROUND,
    LM_PACK_BUDGET_MS_DEN, LM_PACK_BUDGET_MS_NUM, LM_PAGE_SIZE, LM_READ_COPY_PER_FRAME,
    LM_SHOW_DETAIL_MS, LM_SHOW_FEW, LM_TEXEL_BYTES, LmHoldEvalOut, LmShow,
};

// ===========================================================================
// 1. Loading-Screen Hold & Drain Clock (Verus-Verified)
// ===========================================================================

/// Whether a local bake hold can follow the engine's area load (`LightmapBake.HoldCanFollow`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (loaded_hooked && enabled && hold_seconds > 0),
))]
pub const fn lm_hold_can_follow(loaded_hooked: bool, enabled: bool, hold_seconds: i32) -> bool {
    loaded_hooked && enabled && hold_seconds > 0
}

/// An input event the hold's cover is asked about: a key other than Escape.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LM_COVER_KEY: u8 = 0;
/// ...Escape.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LM_COVER_ESCAPE: u8 = 1;
/// ...a mouse button going down.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LM_COVER_PRESS: u8 = 2;
/// ...a mouse button coming up.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LM_COVER_RELEASE: u8 = 3;
/// Verdict: the event is the engine's and the cover stays as it is.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LM_COVER_PASS: u8 = 0;
/// Verdict bit: the cover lifts.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LM_COVER_LIFT: u8 = 1;
/// Verdict bit: the event is spent on the cover and the engine never sees it.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LM_COVER_SPEND: u8 = 2;
/// Verdict: both bits, written out so the proof needs no bit arithmetic.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LM_COVER_LIFT_SPEND: u8 = 3;

/// What one input event does to the loading hold's cover (`LightmapBake.CoverInput`).
///
/// The cover hides a world the engine is already running, so it keeps no input from the engine while it
/// stays up: every event either lifts it or was never its to take. A key lifts it and goes on to the
/// engine (a held movement key drives at once). Escape and a press lift it and are spent, since they were
/// aimed at the cover. A release is spent exactly when its press was, so the engine sees no half of a click.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        kind == LM_COVER_RELEASE ==> r == (if press_spent { LM_COVER_SPEND } else { LM_COVER_PASS }),
        (kind != LM_COVER_RELEASE && !covering) ==> r == LM_COVER_PASS,
        (covering && (kind == LM_COVER_ESCAPE || kind == LM_COVER_PRESS)) ==> r == LM_COVER_LIFT_SPEND,
        (covering && kind != LM_COVER_RELEASE && kind != LM_COVER_ESCAPE && kind != LM_COVER_PRESS) ==> r == LM_COVER_LIFT,
        // a covered event that is not a release always lifts: nothing is withheld under a standing cover
        (covering && kind != LM_COVER_RELEASE) ==> (r == LM_COVER_LIFT || r == LM_COVER_LIFT_SPEND),
))]
pub const fn lm_cover_input(covering: bool, kind: u8, press_spent: bool) -> u8 {
    if kind == LM_COVER_RELEASE {
        if press_spent { LM_COVER_SPEND } else { LM_COVER_PASS }
    } else if !covering {
        LM_COVER_PASS
    } else if kind == LM_COVER_ESCAPE || kind == LM_COVER_PRESS {
        LM_COVER_LIFT_SPEND
    } else {
        LM_COVER_LIFT
    }
}

/// Whether both baseline bakes and fast-path textures have landed (`LightmapBake.BaselineReady`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (bake_ready && textures_in),
))]
pub const fn lm_baseline_ready(bake_ready: bool, textures_in: bool) -> bool {
    bake_ready && textures_in
}

/// Whether a silent hold has claimed at least half of the area plan's baseline rects (`LightmapBake.ClaimsIn`).
/// Uses `i64` to prevent signed `i32` overflow on `area_claimed * 2`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        !silent_hold ==> r,
        silent_hold ==> r == ((area_claimed as int) * 2 >= (area_base as int)),
))]
pub const fn lm_claims_in(silent_hold: bool, area_claimed: i32, area_base: i32) -> bool {
    if !silent_hold {
        return true;
    }
    (area_claimed as i64) * 2 >= (area_base as i64)
}

/// Frame-count arm of `LightmapBake.Drained`, overflow-free in `i64`.
/// Fixes C# `frame - int.MinValue` signed 32-bit wraparound bug.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        quiet_from == i32::MAX ==> !r,
        quiet_from != i32::MAX ==> r == ((frame as int) - (quiet_from as int) >= (window_frames as int)),
))]
pub const fn lm_drained_frames(frame: i32, quiet_from: i32, window_frames: i32) -> bool {
    if quiet_from == i32::MAX {
        return false;
    }
    (frame as i64) - (quiet_from as i64) >= (window_frames as i64)
}

/// Present-count arm of `LightmapBake.IdleOut`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (presents >= LM_IDLE_PRESENTS),
))]
pub const fn lm_idle_out_presents(presents: i32) -> bool {
    presents >= LM_IDLE_PRESENTS
}

/// Effective local hold cap clamped to `[0, LM_HOLD_CAP_SEC_I32]` (`LightmapBake.HoldCapSeconds`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        0 <= r && r <= LM_HOLD_CAP_SEC_I32,
        hold_seconds <= 0 ==> r == 0,
        hold_seconds >= LM_HOLD_CAP_SEC_I32 ==> r == LM_HOLD_CAP_SEC_I32,
))]
pub const fn lm_hold_cap_seconds_i32(hold_seconds: i32) -> i32 {
    if hold_seconds <= 0 {
        0
    } else if hold_seconds >= LM_HOLD_CAP_SEC_I32 {
        LM_HOLD_CAP_SEC_I32
    } else {
        hold_seconds
    }
}

/// Unified hold-step release evaluator (`LightmapBake.Hold.cs:314-319`).
/// Proves guaranteed termination under baseline completion, idle timeout, missing receiver source,
/// hard cap, disabled state, or silent-hold ceiling.
///
/// `waits`: the load's own wait for what is missing near the player keeps the picture (`services::load_wait`). None of the bake's
/// reasons ends a hold then, only the ceiling of every hold, `hard_cap_reached`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
    ensures
        out.should_release == 0u8 || out.should_release == 1u8,
        out.reason == (
            if waits { if hard_cap_reached { LM_HOLD_RELEASE_CAP } else { LM_HOLD_KEEP } }
            else if baseline_in { LM_HOLD_RELEASE_BASELINE }
            else if idle_under_hold && idle_out { LM_HOLD_RELEASE_IDLE }
            else if no_rect_source { LM_HOLD_RELEASE_NO_RECTS }
            else if cap_reached { LM_HOLD_RELEASE_CAP }
            else if !enabled { LM_HOLD_RELEASE_DISABLED }
            else if silent_hold && silent_cap_reached { LM_HOLD_RELEASE_SILENT_CAP }
            else { LM_HOLD_KEEP }
        ),
        out.should_release == if out.reason != LM_HOLD_KEEP { 1u8 } else { 0u8 },
))]
pub const fn lm_hold_step_verdict(
    baseline_in: bool,
    idle_under_hold: bool,
    idle_out: bool,
    no_rect_source: bool,
    cap_reached: bool,
    enabled: bool,
    silent_hold: bool,
    silent_cap_reached: bool,
    waits: bool,
    hard_cap_reached: bool,
) -> LmHoldEvalOut {
    let reason = if waits {
        if hard_cap_reached { LM_HOLD_RELEASE_CAP } else { LM_HOLD_KEEP }
    } else if baseline_in {
        LM_HOLD_RELEASE_BASELINE
    } else if idle_under_hold && idle_out {
        LM_HOLD_RELEASE_IDLE
    } else if no_rect_source {
        LM_HOLD_RELEASE_NO_RECTS
    } else if cap_reached {
        LM_HOLD_RELEASE_CAP
    } else if !enabled {
        LM_HOLD_RELEASE_DISABLED
    } else if silent_hold && silent_cap_reached {
        LM_HOLD_RELEASE_SILENT_CAP
    } else {
        LM_HOLD_KEEP
    };
    LmHoldEvalOut {
        should_release: if reason != LM_HOLD_KEEP { 1 } else { 0 },
        reason,
        _pad0: 0,
        _pad1: 0,
    }
}

#[cfg(verus_keep_ghost)]
verus! {
    /// At most one in `LM_SHOW_FEW` of `all`.
    pub open spec fn spec_lm_few(some: int, all: int) -> bool {
        some * (LM_SHOW_FEW as int) <= all
    }
}

/// Whether `some` of `all` surfaces are few enough to change on their own, by `LM_SHOW_FEW`: more of them at a time
/// show as a patchwork.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == spec_lm_few(some as int, all as int),
))]
pub const fn lm_few(some: i32, all: i32) -> bool {
    (some as i64) * LM_SHOW_FEW <= all as i64
}

/// One frame of an area's change from real-time to baked light (`LightmapBake.ShowStep`).
///
/// The two do not look alike, so an area that changed one surface at a time would show as squares. It changes as a
/// whole: `landed` of its surfaces have baked light and few are to get theirs (`coming`), and that holds for
/// `sweep_frames`, in which the bake is offered every surface there is. Then the detailed light round the player
/// has `LM_SHOW_DETAIL_MS` to be in as well (`detail_in`), because the baseline alone is as coarse as a texel a metre.
/// No step takes the baked light back.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        s.open != 0 ==> r == s,
        // never with a share of the area missing, nor before everything was offered
        (s.open == 0 && r.open != 0) ==> (
            landed > 0
            && spec_lm_few(coming as int, landed as int)
            && frame - s.busy_frame >= sweep_frames
        ),
        // and never kept back for longer than the detail may take
        (s.open == 0 && landed > 0 && spec_lm_few(coming as int, landed as int) && frame - s.busy_frame >= sweep_frames
            && (detail_in || now_ms - s.busy_ms >= LM_SHOW_DETAIL_MS)) ==> r.open != 0,
        // the wait starts over while the baseline is not in, and only then
        (s.open == 0 && !(landed > 0 && spec_lm_few(coming as int, landed as int))) ==> r.busy_frame == frame && r.busy_ms == now_ms,
        (landed > 0 && spec_lm_few(coming as int, landed as int)) ==> r.busy_frame == s.busy_frame && r.busy_ms == s.busy_ms,
))]
pub const fn lm_show_step(
    s: LmShow,
    landed: i32,
    coming: i32,
    detail_in: bool,
    frame: i32,
    now_ms: i64,
    sweep_frames: i32,
) -> LmShow {
    if s.open != 0 {
        return s;
    }
    if landed <= 0 || !lm_few(coming, landed) {
        return LmShow { busy_ms: now_ms, busy_frame: frame, open: 0, _pad0: 0, _pad1: 0, _pad2: 0 };
    }
    let swept = (frame as i64) - (s.busy_frame as i64) >= sweep_frames as i64;
    let waited = (now_ms as i128) - (s.busy_ms as i128) >= LM_SHOW_DETAIL_MS as i128;
    let open = swept && (detail_in || waited);
    LmShow { busy_ms: s.busy_ms, busy_frame: s.busy_frame, open: if open { 1 } else { 0 }, _pad0: 0, _pad1: 0, _pad2: 0 }
}

// ===========================================================================
// 2. Band Upload, Readback Slicing, Packing & Area Plan Bounds (Verus-Verified)
// ===========================================================================

/// Rows uploaded in one 4 MiB band of a `w x h` union starting at `row` (`LightmapBake.BandRows`).
/// Fixes C# `w <= 0` divide-by-zero and `row >= h` non-progress bugs.
/// Proves strict forward progress (`1 <= r <= h - row`) whenever `w > 0 && 0 <= row < h`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        w <= LM_PAGE_SIZE,
        h <= LM_PAGE_SIZE,
    ensures
        (w <= 0 || h <= 0 || row < 0 || row >= h) ==> r == 0,
        (w > 0 && h > 0 && 0 <= row && row < h) ==> (
            1 <= r
            && r <= h - row
            && (r == h - row || r % LM_BLOCK == 0)
            && ((h - row) % (LM_BLOCK as int) == 0 ==> r % LM_BLOCK == 0)
        ),
))]
pub fn lm_band_rows(w: i32, h: i32, row: i32) -> i32 {
    if w <= 0 || h <= 0 || row < 0 || row >= h {
        return 0;
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(3 <= (w as int) * (LM_TEXEL_BYTES as int) && (w as int) * (LM_TEXEL_BYTES as int) <= 12_288)
            by (nonlinear_arith)
            requires 1 <= w && w <= 4096, LM_TEXEL_BYTES == 3;
    }
    let row_bytes: i64 = (w as i64) * (LM_TEXEL_BYTES as i64);
    let raw_rows: i64 = LM_AREA_BAND_BYTES / row_bytes;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(0 <= raw_rows && raw_rows <= LM_AREA_BAND_BYTES) by (nonlinear_arith)
            requires
                row_bytes >= 3,
                LM_AREA_BAND_BYTES == 4_194_304,
                raw_rows == LM_AREA_BAND_BYTES / row_bytes;
        assert(
            0 <= (raw_rows as int / LM_BLOCK as int) * (LM_BLOCK as int)
            && (raw_rows as int / LM_BLOCK as int) * (LM_BLOCK as int) <= raw_rows as int
            && ((raw_rows as int / LM_BLOCK as int) * (LM_BLOCK as int)) % (LM_BLOCK as int) == 0
        ) by (nonlinear_arith)
            requires
                0 <= raw_rows && raw_rows <= 4_194_304,
                LM_BLOCK == 4;
    }
    let aligned: i64 = (raw_rows / (LM_BLOCK as i64)) * (LM_BLOCK as i64);
    let band: i64 = if aligned < (LM_BLOCK as i64) {
        LM_BLOCK as i64
    } else {
        aligned
    };
    let rem: i64 = (h - row) as i64;
    if rem < band {
        rem as i32
    } else {
        band as i32
    }
}

/// Next byte cursor for a sliced readback copy (`LightmapBake.SliceEnd`).
/// Fixes C# `done + per` signed `i64` overflow and proves strict forward progress.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        0 <= done,
        0 <= total,
        0 <= per,
    ensures
        done <= total ==> (done <= r && r <= total),
        (done < total && per > 0) ==> r > done,
        done >= total ==> r == total,
))]
pub const fn lm_slice_end(done: i64, total: i64, per: i64) -> i64 {
    if done >= total {
        return total;
    }
    let rem = total - done;
    if per >= rem {
        total
    } else {
        done + per
    }
}

/// Per-frame readback copy slice budget (`LightmapBake.CopyPer`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r > 0,
        hold ==> r == LM_HOLD_READ_COPY_PER_FRAME,
        !hold ==> r == LM_READ_COPY_PER_FRAME,
))]
pub const fn lm_copy_per(hold: bool) -> i64 {
    if hold {
        LM_HOLD_READ_COPY_PER_FRAME
    } else {
        LM_READ_COPY_PER_FRAME
    }
}

/// Texels per metre a rect bakes at (`LightmapBake.RectDensity`): caps exterior tiles at 4.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        (!interior && tile) ==> r == (if knob < LM_OUTDOOR_GROUND { knob } else { LM_OUTDOOR_GROUND }),
        (interior || !tile) ==> r == knob,
))]
pub const fn lm_rect_density(knob: i32, interior: bool, tile: bool) -> i32 {
    if !interior && tile && knob > LM_OUTDOOR_GROUND {
        LM_OUTDOOR_GROUND
    } else {
        knob
    }
}

/// Whether `key` replaces the area's lowest-key diagnostic sample (`LightmapBake.KeySampleBeats`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (!have || key < held),
))]
pub const fn lm_key_sample_beats(have: bool, held: u64, key: u64) -> bool {
    !have || key < held
}

/// Whether a union table entry matches a rect's exact placement on its page (`LightmapBake.UnionPlaces`).
/// Uses `i64` additions so untrusted coordinates cannot overflow `i32`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (
            r_page == u_page
            && r_w == e_w
            && r_h == e_h
            && (r_x as int) == (u_x0 as int) + (e_x as int)
            && (r_y as int) == (u_y0 as int) + (e_y as int)
        ),
))]
pub const fn lm_union_places(
    u_page: i32,
    u_x0: i32,
    u_y0: i32,
    e_x: i32,
    e_y: i32,
    e_w: i32,
    e_h: i32,
    r_page: i32,
    r_x: i32,
    r_y: i32,
    r_w: i32,
    r_h: i32,
) -> bool {
    r_page == u_page
        && r_w == e_w
        && r_h == e_h
        && (r_x as i64) == (u_x0 as i64) + (e_x as i64)
        && (r_y as i64) == (u_y0 as i64) + (e_y as i64)
}

/// Validate an area-plan union rectangle (`LightmapAreaPlan.Deserialize`).
/// Fixes missing bounds/block-alignment checks in C# that allowed `u.W == 0` to reach `BandRows`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        ok ==> (
            0 <= page && page < layers && layers <= LM_MAX_PAGES
            && 0 <= x0 && 0 <= y0
            && 0 < w && 0 < h
            && x0 + w <= LM_PAGE_SIZE
            && y0 + h <= LM_PAGE_SIZE
            && x0 % LM_BLOCK == 0 && y0 % LM_BLOCK == 0
            && w % LM_BLOCK == 0 && h % LM_BLOCK == 0
        ),
))]
pub const fn lm_validate_area_union(
    page: i32,
    layers: i32,
    x0: i32,
    y0: i32,
    w: i32,
    h: i32,
) -> bool {
    if layers <= 0 || layers > LM_MAX_PAGES || page < 0 || page >= layers {
        return false;
    }
    if x0 < 0 || y0 < 0 || w <= 0 || h <= 0 || w > LM_PAGE_SIZE || h > LM_PAGE_SIZE {
        return false;
    }
    if x0 > LM_PAGE_SIZE - w || y0 > LM_PAGE_SIZE - h {
        return false;
    }
    x0 % LM_BLOCK == 0 && y0 % LM_BLOCK == 0 && w % LM_BLOCK == 0 && h % LM_BLOCK == 0
}

/// Overflow-safe readback byte count (`w * h * 3`), returning `0` for invalid dimensions.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(bytes =>
    ensures
        (w <= 0 || h <= 0 || w > LM_PAGE_SIZE || h > LM_PAGE_SIZE) ==> bytes == 0,
        (0 < w && w <= LM_PAGE_SIZE && 0 < h && h <= LM_PAGE_SIZE) ==> (
            bytes > 0
            && bytes as int == (w as int) * (h as int) * (LM_TEXEL_BYTES as int)
            && bytes <= 50_331_648
        ),
))]
pub fn lm_validate_readback_bytes(w: i32, h: i32) -> i64 {
    if w <= 0 || h <= 0 || w > LM_PAGE_SIZE || h > LM_PAGE_SIZE {
        return 0;
    }
    let w64 = w as i64;
    let h64 = h as i64;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(1 <= w64 * h64 && w64 * h64 <= 4096 * 4096) by (nonlinear_arith)
            requires 1 <= w64 <= 4096, 1 <= h64 <= 4096;
    }
    (w64 * h64) * (LM_TEXEL_BYTES as i64)
}

/// Strict blob filename validator (`LightmapAreaPlan.IsBlobName`): exactly 16 lowercase hex
/// digits followed by `.lmp` (blocks `..`, path separators, and uppercase drift).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        ok ==> (
            name.len() == LM_BLOB_NAME_LEN
            && name@[16] == b'.' && name@[17] == b'l' && name@[18] == b'm' && name@[19] == b'p'
            && forall|i: int| 0 <= i < LM_BLOB_NAME_DIGITS as int ==> (
                (name@[i] >= b'0' && name@[i] <= b'9') || (name@[i] >= b'a' && name@[i] <= b'f')
            )
        ),
))]
pub fn lm_is_blob_name(name: &[u8]) -> bool {
    if name.len() != LM_BLOB_NAME_LEN {
        return false;
    }
    if name[16] != b'.' || name[17] != b'l' || name[18] != b'm' || name[19] != b'p' {
        return false;
    }
    let mut i: usize = 0;
    while i < LM_BLOB_NAME_DIGITS {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= LM_BLOB_NAME_DIGITS,
                name.len() == LM_BLOB_NAME_LEN,
                forall|k: int| 0 <= k < i as int ==> (
                    (name@[k] >= b'0' && name@[k] <= b'9') || (name@[k] >= b'a' && name@[k] <= b'f')
                ),
            ]);
            verus_builtin::decreases(LM_BLOB_NAME_DIGITS - i);
        });
        let b = name[i];
        if !((b >= b'0' && b <= b'9') || (b >= b'a' && b <= b'f')) {
            return false;
        }
        i = i + 1;
    }
    true
}

/// Shift-UB-free distance-tier radius multiplier (`1 << clamp(tier, 0, LM_MAX_TIERS)`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        1 <= r && r <= 16,
        tier <= 0 ==> r == 1,
        tier == 1 ==> r == 2,
        tier == 2 ==> r == 4,
        tier == 3 ==> r == 8,
        tier >= 4 ==> r == 16,
))]
pub const fn lm_tier_radius_scale(tier: i32) -> i32 {
    if tier <= 0 {
        1
    } else if tier == 1 {
        2
    } else if tier == 2 {
        4
    } else if tier == 3 {
        8
    } else {
        16
    }
}

/// Bounded wait predicate before opening a page bake (`LightmapBake.Step.cs:105`).
/// Clamps `dyn_hold_frames` to `[0, 600]` before adding `LM_HELD_WAIT_EXTRA` (6), preventing
/// `i32` overflow and guaranteeing animated props can never deadlock page baking.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(wait =>
    ensures
        wait_frames >= 600 + LM_HELD_WAIT_EXTRA ==> !wait,
        (held_still <= 0 && !collect_due) ==> !wait,
))]
pub const fn lm_held_wait_continues(
    held_still: i32,
    collect_due: bool,
    wait_frames: i32,
    dyn_hold_frames: i32,
) -> bool {
    if held_still <= 0 && !collect_due {
        return false;
    }
    let clamped = if dyn_hold_frames < 0 {
        0
    } else if dyn_hold_frames > 600 {
        600
    } else {
        dyn_hold_frames
    };
    wait_frames < clamped + LM_HELD_WAIT_EXTRA
}

/// Index of the dominant frame phase (`LightmapBake.Dominant`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(arg =>
    ensures
        ticks.len() == 0 ==> arg == 0,
        ticks.len() > 0 ==> (
            arg < ticks.len()
            && forall|j: int| 0 <= j < ticks.len() ==> ticks@[arg as int] >= ticks@[j]
        ),
))]
pub fn lm_dominant_phase(ticks: &[i64]) -> usize {
    let n = ticks.len();
    if n == 0 {
        return 0;
    }
    let mut arg: usize = 0;
    let mut i: usize = 1;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                1 <= i && i <= n,
                n == ticks.len(),
                arg < i,
                forall|j: int| 0 <= j < i as int ==> ticks@[arg as int] >= ticks@[j],
            ]);
            verus_builtin::decreases(n - i);
        });
        if ticks[i] > ticks[arg] {
            arg = i;
        }
        i = i + 1;
    }
    arg
}

/// Whether static-light drift or first-time removal may reopen the closed set (`LightmapBake.Reclose`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        fresh_removal ==> r == (removal_closes < LM_MAX_REMOVAL_CLOSES),
        !fresh_removal ==> r == (closes < LM_MAX_DRIFT_CLOSES),
))]
pub const fn lm_drift_can_reclose(
    fresh_removal: bool,
    closes: i32,
    removal_closes: i32,
) -> bool {
    if fresh_removal {
        removal_closes < LM_MAX_REMOVAL_CLOSES
    } else {
        closes < LM_MAX_DRIFT_CLOSES
    }
}

/// Whether `Pack` has exceeded its 2 ms frame budget outside the loading hold (`LightmapBake.PackOverBudget`).
/// Fixes C# `frequency <= 0` bug and uses exact `i128` cross-multiplication to prevent overflow.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(over =>
    ensures
        hold ==> !over,
        (frequency <= 0 || elapsed_ticks <= 0) ==> !over,
        (!hold && frequency > 0 && elapsed_ticks > 0) ==>
            over == ((elapsed_ticks as int) * (LM_PACK_BUDGET_MS_DEN as int) >= (LM_PACK_BUDGET_MS_NUM as int) * (frequency as int)),
))]
pub fn lm_pack_over_budget(elapsed_ticks: i64, frequency: i64, hold: bool) -> bool {
    if hold || frequency <= 0 || elapsed_ticks <= 0 {
        return false;
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(
            0 < (elapsed_ticks as int) * (LM_PACK_BUDGET_MS_DEN as int)
            && (elapsed_ticks as int) * (LM_PACK_BUDGET_MS_DEN as int) <= i128::MAX as int
        ) by (nonlinear_arith)
            requires 0 < elapsed_ticks && elapsed_ticks <= i64::MAX, LM_PACK_BUDGET_MS_DEN == 1000;
        assert(
            0 < (LM_PACK_BUDGET_MS_NUM as int) * (frequency as int)
            && (LM_PACK_BUDGET_MS_NUM as int) * (frequency as int) <= i128::MAX as int
        ) by (nonlinear_arith)
            requires 0 < frequency && frequency <= i64::MAX, LM_PACK_BUDGET_MS_NUM == 2;
    }
    let lhs: i128 = (elapsed_ticks as i128) * (LM_PACK_BUDGET_MS_DEN as i128);
    let rhs: i128 = (LM_PACK_BUDGET_MS_NUM as i128) * (frequency as i128);
    lhs >= rhs
}

// ===========================================================================
// 3. End-to-End Verus Formal Contract Proofs
// ===========================================================================

#[cfg(verus_keep_ghost)]
verus! {
    /// Proves that `LightmapBake.Hold` always terminates once any exit condition (hard cap,
    /// idle presents, baseline complete, no rect source, disabled, or silent cap) fires.
    pub fn prove_lm_hold_termination(
        presents: i32,
        frame: i32,
        quiet_from: i32,
        window_frames: i32,
    ) {
        // Hard cap always forces release regardless of all other flags.
        let v_cap = lm_hold_step_verdict(false, false, false, false, true, true, false, false, false, false);
        assert(v_cap.should_release == 1u8 && v_cap.reason == LM_HOLD_RELEASE_CAP);

        // The load's wait outlasts every reason of the bake's, and not the ceiling.
        let v_wait = lm_hold_step_verdict(true, true, true, true, true, false, true, true, true, false);
        let v_hard = lm_hold_step_verdict(false, false, false, false, false, true, false, false, true, true);
        assert(v_wait.should_release == 0u8);
        assert(v_hard.should_release == 1u8 && v_hard.reason == LM_HOLD_RELEASE_CAP);

        // Idle presents >= LM_IDLE_PRESENTS while idle_under_hold forces release.
        if presents >= LM_IDLE_PRESENTS {
            let idle = lm_idle_out_presents(presents);
            assert(idle);
            let v_idle = lm_hold_step_verdict(false, true, idle, false, false, true, false, false, false, false);
            assert(v_idle.should_release == 1u8 && v_idle.reason == LM_HOLD_RELEASE_IDLE);
        }

        // Untouched drain clock (i32::MAX) never falsely drains; i32::MIN never wraps negative.
        let d_any = lm_drained_frames(frame, quiet_from, window_frames);
        if quiet_from == i32::MAX {
            assert(!d_any);
        }
        let d_max = lm_drained_frames(frame, i32::MAX, window_frames);
        assert(!d_max);
        if frame >= 0 && window_frames <= 1000 {
            let d_min = lm_drained_frames(frame, i32::MIN, window_frames);
            assert(d_min);
        }

        // Static-caster wait always terminates by frame 606.
        let wait_done = lm_held_wait_continues(100, true, 606, i32::MAX);
        assert(!wait_done);
    }

    /// Proves that `lm_band_rows` and `lm_slice_end` always make strict forward progress and
    /// never exceed the target extent or divide by zero.
    pub fn prove_lm_band_and_slice_progress(w: i32, h: i32, row: i32, done: i64, total: i64, per: i64)
        requires
            1 <= w && w <= LM_PAGE_SIZE,
            1 <= h && h <= LM_PAGE_SIZE,
            0 <= row && row < h,
            0 <= done && done < total,
            per > 0,
    {
        let step = lm_band_rows(w, h, row);
        assert(1 <= step && row + step <= h);
        // Zero/negative width safely returns 0 without dividing by zero.
        let z0 = lm_band_rows(0, h, row);
        let zn = lm_band_rows(-4, h, row);
        assert(z0 == 0 && zn == 0);

        let next = lm_slice_end(done, total, per);
        assert(done < next && next <= total);
    }

    /// Proves that validated area-plan unions have positive, overflow-free byte counts and
    /// strictly in-page block-aligned coordinates.
    pub fn prove_lm_union_bounds_safe(page: i32, layers: i32, x0: i32, y0: i32, w: i32, h: i32) {
        if lm_validate_area_union(page, layers, x0, y0, w, h) {
            let bytes = lm_validate_readback_bytes(w, h);
            assert(bytes > 0 && bytes <= 50_331_648);
            let step = lm_band_rows(w, h, 0);
            assert(1 <= step && step <= h);
        }
    }
}

// ===========================================================================
// 4. NaN/Inf-Safe Floating-Point & Hash Helpers (`verifier::external`)
// ===========================================================================

/// FNV-1a 64-bit step (`LightmapBake.Mix`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub const fn lm_fnv1a_mix(h: u64, v: i64) -> u64 {
    (h ^ (v as u64)).wrapping_mul(LM_FNV_PRIME)
}

/// Density-halved bake key (`LightmapBake.Halve`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub const fn lm_halve_key(key0: u64, halved: i32) -> u64 {
    if halved > 0 {
        lm_fnv1a_mix(key0, halved as i64)
    } else {
        key0
    }
}

/// Quantize a float by `step` (`LightmapBake.Q`), returning `0` on non-finite input or `step <= 0`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn lm_quantize(v: f32, step: f32) -> i64 {
    if !v.is_finite() || !step.is_finite() || step <= 0.0 {
        return 0;
    }
    let q = round_ties_even_f32(v / step);
    if !q.is_finite() {
        return 0;
    }
    q as i64
}

/// Effective local hold cap in seconds (`LightmapBake.HoldCapSeconds`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn lm_hold_cap_seconds(hold_seconds: i32) -> f32 {
    clamp_f32(hold_seconds as f32, 0.0, LM_HOLD_CAP_SECONDS)
}

/// Full two-arm drain verdict (`LightmapBake.Drained`): frames OR wall-clock seconds.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn lm_drained(
    frame: i32,
    quiet_from: i32,
    window_frames: i32,
    since: f32,
    window_seconds: f32,
) -> bool {
    if quiet_from == i32::MAX {
        return false;
    }
    if lm_drained_frames(frame, quiet_from, window_frames) {
        return true;
    }
    since.is_finite() && window_seconds.is_finite() && since >= window_seconds
}

/// Full two-arm idle exit verdict (`LightmapBake.IdleOut`): presents OR wall-clock seconds.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn lm_idle_out(presents: i32, since: f32) -> bool {
    lm_idle_out_presents(presents) || (since.is_finite() && since >= LM_IDLE_SECONDS)
}

/// Progress bar fraction across chart (phase 0) and page (phase 1) phases (`LightmapBake.BakeFraction`).
/// Guaranteed in `[0.0, 1.0]` and never `NaN`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn lm_bake_fraction(phase: i32, n: i32, m: i32) -> f32 {
    let p = if phase <= 0 { 0.0 } else { 1.0 };
    let frac = if m > 0 {
        clamp_f32((n as f32) / (m as f32), 0.0, 1.0)
    } else {
        0.0
    };
    (p + frac) * 0.5
}

/// Finest distance tier holding a rect at distance `dist` (`LightmapBake.DesiredTier`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn lm_desired_tier(dist: f32, near: f32, baseline: i32) -> i32 {
    let base = if baseline < 0 {
        0
    } else if baseline >= LM_MAX_TIERS {
        LM_MAX_TIERS - 1
    } else {
        baseline
    };
    if !dist.is_finite() || !near.is_finite() || near <= 0.0 {
        return base;
    }
    let mut t: i32 = 0;
    while t < base && dist > near * (lm_tier_radius_scale(t) as f32) {
        t += 1;
    }
    t
}

/// Metres of one ring round the player (`lm_pack_ring`): a street's width, so that what is close is packed before what is
/// not, with enough rects in each ring to fill its shelves.
pub const LM_PACK_RING: f32 = 10.0;

/// Which ring round the player a rect at distance `dist` packs in (`LightmapBake.SortToPack`): `-1` for the baseline,
/// which goes before all of them. A distance that is none comes last.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn lm_pack_ring(dist: f32, tier: i32, baseline: i32) -> i32 {
    if tier >= baseline {
        -1
    } else if dist.is_finite() {
        (dist / LM_PACK_RING) as i32
    } else {
        i32::MAX
    }
}

/// Whether sphere `(c, r)` reaches into window `(centre, radius)` (`LightmapBake.InWindow`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn lm_in_window(c: [f32; 3], r: f32, centre: [f32; 3], radius: f32) -> bool {
    if !c[0].is_finite()
        || !c[1].is_finite()
        || !c[2].is_finite()
        || !r.is_finite()
        || !centre[0].is_finite()
        || !centre[1].is_finite()
        || !centre[2].is_finite()
        || !radius.is_finite()
    {
        return false;
    }
    let d = v3_dist(c, centre);
    d - max_f32(r, 0.0) <= radius
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cover_keeps_no_input_from_the_engine() {
        let lift_spend = LM_COVER_LIFT_SPEND;
        assert_eq!(lift_spend, LM_COVER_LIFT | LM_COVER_SPEND);
        // under a standing cover every event but a release lifts it
        assert_eq!(lm_cover_input(true, LM_COVER_KEY, false), LM_COVER_LIFT);
        assert_eq!(lm_cover_input(true, LM_COVER_ESCAPE, false), lift_spend);
        assert_eq!(lm_cover_input(true, LM_COVER_PRESS, false), lift_spend);
        // a release follows its press, cover or no cover
        for covering in [false, true] {
            assert_eq!(lm_cover_input(covering, LM_COVER_RELEASE, true), LM_COVER_SPEND);
            assert_eq!(lm_cover_input(covering, LM_COVER_RELEASE, false), LM_COVER_PASS);
        }
        // with no cover (none raised, or a silent hold) nothing is taken
        for kind in [LM_COVER_KEY, LM_COVER_ESCAPE, LM_COVER_PRESS] {
            for spent in [false, true] {
                assert_eq!(lm_cover_input(false, kind, spent), LM_COVER_PASS);
            }
        }
        assert!(lm_hold_can_follow(true, true, 3));
        assert!(!lm_hold_can_follow(false, true, 3));
        assert!(!lm_hold_can_follow(true, false, 3));
        assert!(!lm_hold_can_follow(true, true, 0));
    }
}
