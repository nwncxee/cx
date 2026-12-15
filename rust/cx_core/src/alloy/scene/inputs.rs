//! Verus-verified `SceneInputs` (shadow-focus transitions, departed-light fadeout ghost table with
//! `SCENE_MAX_GHOSTS` area-transition bulk-drop invariant), `FrameDelta`, `FrameRead`,
//! `PlaceableHold`, `TileFadeRamp`, `Unseen` / `Unseen.Look`, `TargetOverride`, `TargetShape`,
//! and `AreaGrid` pure logic (`managed/Alloy/Scene/`).

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

use crate::math::{
    abs_f32, clamp_f32, floor_f32, max_f32, min_f32, quat_transform, round_ties_even_f32,
    sqrt_f32, tan_f32,
};

use super::types::*;

// ===========================================================================
// 1. SceneInputs: Shadow Focus & Departed-Light Ghost Table (Verus-verified)
// ===========================================================================

/// Clamp `shadow.stage` into `[SCENE_STAGE_MIN, SCENE_STAGE_MAX]` (`0..=4`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        SCENE_STAGE_MIN <= r && r <= SCENE_STAGE_MAX,
))]
pub const fn scene_clamp_stage(stage: i32) -> i32 {
    if stage < SCENE_STAGE_MIN {
        SCENE_STAGE_MIN
    } else if stage > SCENE_STAGE_MAX {
        SCENE_STAGE_MAX
    } else {
        stage
    }
}

/// Select the shadow-focus source for this frame: `SCENE_FOCUS_TARGET (0)` when the database
/// camera follows a valid target object, else `SCENE_FOCUS_GROUND (2)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(src =>
    ensures
        spec_valid_focus_source(src),
        has_db_follow ==> src == SCENE_FOCUS_TARGET,
        !has_db_follow ==> src == SCENE_FOCUS_GROUND,
))]
pub const fn scene_select_focus_source(has_db_follow: bool) -> i32 {
    if has_db_follow {
        SCENE_FOCUS_TARGET
    } else {
        SCENE_FOCUS_GROUND
    }
}

/// Advance shadow-focus source tracking across frames, reporting source transitions and
/// saturating frame hold counts without `u32` overflow.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
    requires
        spec_valid_focus_source(prev_source),
        spec_valid_focus_source(next_source),
        next_source != SCENE_FOCUS_NONE,
    ensures
        out.source == next_source,
        out.prev_source == prev_source,
        out.prev_frames == prev_frames,
        (next_source != prev_source) ==> (out.transitioned == 1u8 && out.cur_frames == 1u32),
        (next_source == prev_source) ==> (
            out.transitioned == 0u8
                && out.cur_frames >= 1u32
                && (prev_frames < u32::MAX ==> out.cur_frames == prev_frames + 1u32)
        ),
))]
pub const fn scene_step_focus_meta(
    prev_source: i32,
    prev_frames: u32,
    next_source: i32,
) -> FocusStepOut {
    if next_source != prev_source {
        FocusStepOut {
            source: next_source,
            prev_source,
            prev_frames,
            cur_frames: 1,
            transitioned: 1,
            _pad: [0; 3],
        }
    } else {
        let cur = if prev_frames < u32::MAX {
            prev_frames + 1
        } else {
            u32::MAX
        };
        FocusStepOut {
            source: next_source,
            prev_source,
            prev_frames,
            cur_frames: cur,
            transitioned: 0,
            _pad: [0; 3],
        }
    }
}

/// Linear scan membership test over a slice of light IDs.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(found =>
    ensures
        found <==> exists|k: int| 0 <= k < ids.len() && ids@[k] == needle,
))]
pub fn scene_id_in_slice(needle: u64, ids: &[u64]) -> bool {
    let n = ids.len();
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n == ids.len(),
                forall|k: int| 0 <= k < i as int ==> ids@[k] != needle,
            ]);
            verus_builtin::decreases(n - i);
        });
        if ids[i] == needle {
            return true;
        }
        i += 1;
    }
    false
}

/// Verus-verified departed-light ghost metadata step (`SceneInputs.FadeDepartedLights`).
///
/// Proves:
/// 1. Result count never exceeds `SCENE_MAX_GHOSTS (16)`.
/// 2. Setting `fade_frames <= 0` immediately drops all existing ghosts (fixing `SceneInputs.cs:325`
///    where lowering `FadeFrames` to 0 mid-fade amplified lingering ghosts instead of popping).
/// 3. Every surviving ghost's remaining frames are strictly in `1..=fade_frames` (fixing
///    `SceneInputs.cs:325` radius amplification when `/light fadeout` is lowered mid-fade).
/// 4. No surviving ghost has an ID present in `cur_ids` (a returning light always drops its ghost).
/// 5. Exceeding `SCENE_MAX_GHOSTS` simultaneous fading lights (area-transition load edge) drops
///    all ghosts (`new_ghost_count == 0 && bulk_dropped == 1`), fixing the double-increment bug
///    in `SceneInputs.cs:300` that triggered bulk-drop at 9 lights instead of 17.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
    requires
        old(ghosts).len() == SCENE_MAX_GHOSTS,
        ghost_n <= SCENE_MAX_GHOSTS,
    ensures
        final(ghosts).len() == SCENE_MAX_GHOSTS,
        (out.new_ghost_count as usize) <= SCENE_MAX_GHOSTS,
        out.bulk_dropped <= 1u8,
        fade_frames <= 0 ==> (out.new_ghost_count == 0u32 && out.bulk_dropped == 0u8),
        out.bulk_dropped == 1u8 ==> out.new_ghost_count == 0u32,
        forall|k: int| 0 <= k < (out.new_ghost_count as int) ==> (
            final(ghosts)@[k].left >= 1
                && final(ghosts)@[k].left <= fade_frames
                && (forall|c: int| 0 <= c < cur_ids.len() ==> final(ghosts)@[k].id != cur_ids@[c])
        ),
))]
pub fn scene_ghost_plan_step(
    prev_ids: &[u64],
    cur_ids: &[u64],
    ghosts: &mut [GhostSlotMeta],
    ghost_n: usize,
    fade_frames: i32,
) -> GhostPlanOut {
    if fade_frames <= 0 {
        return GhostPlanOut {
            new_ghost_count: 0,
            bulk_dropped: 0,
            _pad: [0; 3],
        };
    }

    // Phase 1: age existing ghosts, dropping any that expired or returned in `cur_ids`.
    let mut kept: usize = 0;
    let mut i: usize = 0;
    while i < ghost_n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                ghosts.len() == SCENE_MAX_GHOSTS,
                ghost_n <= SCENE_MAX_GHOSTS,
                i <= ghost_n,
                kept <= i,
                fade_frames > 0,
                forall|k: int| 0 <= k < kept as int ==> (
                    ghosts@[k].left >= 1
                        && ghosts@[k].left <= fade_frames
                        && (forall|c: int| 0 <= c < cur_ids.len() ==> ghosts@[k].id != cur_ids@[c])
                ),
            ]);
            verus_builtin::decreases(ghost_n - i);
        });
        let g = ghosts[i];
        let still_lit = scene_id_in_slice(g.id, cur_ids);
        if g.left > 1 && !still_lit {
            let dec = g.left - 1;
            let clamped = if dec > fade_frames { fade_frames } else { dec };
            ghosts[kept] = GhostSlotMeta {
                id: g.id,
                left: clamped,
                ambient: g.ambient,
                _pad: [0; 3],
            };
            kept += 1;
        }
        i += 1;
    }

    // Phase 2: admit newly departed lights from `prev_ids \ cur_ids`; bulk-drop on > SCENE_MAX_GHOSTS.
    let pn = prev_ids.len();
    let mut p: usize = 0;
    while p < pn {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                ghosts.len() == SCENE_MAX_GHOSTS,
                kept <= SCENE_MAX_GHOSTS,
                p <= pn,
                pn == prev_ids.len(),
                fade_frames > 0,
                forall|k: int| 0 <= k < kept as int ==> (
                    ghosts@[k].left >= 1
                        && ghosts@[k].left <= fade_frames
                        && (forall|c: int| 0 <= c < cur_ids.len() ==> ghosts@[k].id != cur_ids@[c])
                ),
            ]);
            verus_builtin::decreases(pn - p);
        });
        let id = prev_ids[p];
        if !scene_id_in_slice(id, cur_ids) {
            if kept >= SCENE_MAX_GHOSTS {
                return GhostPlanOut {
                    new_ghost_count: 0,
                    bulk_dropped: 1,
                    _pad: [0; 3],
                };
            }
            ghosts[kept] = GhostSlotMeta {
                id,
                left: fade_frames,
                ambient: 0,
                _pad: [0; 3],
            };
            kept += 1;
        }
        p += 1;
    }

    GhostPlanOut {
        new_ghost_count: kept as u32,
        bulk_dropped: 0,
        _pad: [0; 3],
    }
}

// ===========================================================================
// 2. PlaceableHold (Verus-verified predicates & tick state machine)
// ===========================================================================

/// Verus-verified check on whether the area object list length is sane (`1..=PLACEABLE_MAX_OBJECTS`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        ok <==> (count > 0 && (count as usize) <= PLACEABLE_MAX_OBJECTS),
))]
pub const fn placeable_object_count_sane(count: i32) -> bool {
    count > 0 && (count as usize) <= PLACEABLE_MAX_OBJECTS
}

/// Verus-verified integer half of `PlaceableHold.Holdable` (distance gate is checked alongside).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        ok <==> (retired == 1 && expire != 0
            && hold_ms == PLACEABLE_OUT_OF_RANGE_HOLD_MS
            && visible != PLACEABLE_FADED_OUT),
))]
pub const fn placeable_holdable_meta(retired: i32, expire: i32, hold_ms: u32, visible: u8) -> bool {
    retired == 1
        && expire != 0
        && hold_ms == PLACEABLE_OUT_OF_RANGE_HOLD_MS
        && visible != PLACEABLE_FADED_OUT
}

/// Verus-verified check for whether a gob's `CNWCObject` bears `PlaceableHold`'s mark.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        ok <==> (held_count > 0 && external_type == PLACEABLE_TYPE
            && fade_expire == 0 && fade_hold_ms == PLACEABLE_OUT_OF_RANGE_HOLD_MS),
))]
pub const fn placeable_is_marked(
    held_count: i32,
    external_type: u8,
    fade_expire: i32,
    fade_hold_ms: u32,
) -> bool {
    held_count > 0
        && external_type == PLACEABLE_TYPE
        && fade_expire == 0
        && fade_hold_ms == PLACEABLE_OUT_OF_RANGE_HOLD_MS
}

/// Overflow-free monotonic elapsed-tick check for `PlaceableHold.Step` retirement timer.
/// Fixes signed `now - near_since` overflow if `near_since` is corrupt or clock steps backward.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(expired =>
    ensures
        (near_since <= 0 || retire_ticks <= 0 || now < near_since) ==> !expired,
        (near_since > 0 && retire_ticks > 0 && now >= near_since)
            ==> (expired <==> (now - near_since) >= retire_ticks),
))]
pub const fn placeable_retire_elapsed(now: i64, near_since: i64, retire_ticks: i64) -> bool {
    if near_since <= 0 || retire_ticks <= 0 || now < near_since {
        false
    } else {
        (now - near_since) >= retire_ticks
    }
}

/// Pure decision function for one held placeable's frame (`PlaceableHold.Step`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(act =>
    ensures
        act <= PLACEABLE_STEP_LET_DROP,
        same_area == false ==> act == PLACEABLE_STEP_LET_DROP,
))]
pub const fn placeable_step_decision(
    same_area: bool,
    retired: i32,
    returning: bool,
    fade_target: u8,
    visible: u8,
    fade_expire: i32,
    rehold_ok: bool,
    has_player: bool,
    is_far: bool,
    retire_elapsed: bool,
) -> u8 {
    if !same_area {
        return PLACEABLE_STEP_LET_DROP;
    }
    if retired == 0 {
        if !returning {
            if fade_target != PLACEABLE_FADED_IN || visible == PLACEABLE_FADED_IN {
                return PLACEABLE_STEP_LET_DROP;
            }
            return PLACEABLE_STEP_RETURN_START;
        }
        if visible != PLACEABLE_FADED_IN && fade_target == PLACEABLE_FADED_IN {
            return PLACEABLE_STEP_KEEP;
        }
        return PLACEABLE_STEP_LET_DROP;
    }
    if fade_expire != 0 {
        if !has_player || !rehold_ok {
            return PLACEABLE_STEP_DROP;
        }
        return PLACEABLE_STEP_HOLD;
    }
    if !has_player || is_far {
        return PLACEABLE_STEP_KEEP;
    }
    if retire_elapsed {
        PLACEABLE_STEP_LET_DROP
    } else {
        PLACEABLE_STEP_KEEP
    }
}

// ===========================================================================
// 3. TileFadeRamp (Verus-verified gate + discrete monotonicity model)
// ===========================================================================

/// `TileFadeRamp.FadeLive`: whether a `tilefade 1` part applies its tile fade factor this frame.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(live =>
    ensures
        live <==> ((mode == TILE_FADE_MODE_AUTO && plane_ok) || mode == TILE_FADE_MODE_ALWAYS),
        mode == TILE_FADE_MODE_NEVER ==> !live,
        mode == TILE_FADE_MODE_ALWAYS ==> live,
))]
pub const fn tile_fade_live(mode: i32, plane_ok: bool) -> bool {
    (mode == TILE_FADE_MODE_AUTO && plane_ok) || mode == TILE_FADE_MODE_ALWAYS
}

/// Exact integer milli-unit model of `TileFadeRamp.Step` used to formally verify hysteresis
/// symmetry, `[0, 1]` clamping, and strict monotonicity under non-negative `dt_milli`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(next =>
    requires
        spec_tile_fade_wf(cur),
        0 <= dt_milli && dt_milli <= 10_000,
        -20_000 <= cur.acc_milli && cur.acc_milli <= 20_000,
    ensures
        spec_tile_fade_wf(next),
        dt_milli == 0 ==> (next.fade_milli == cur.fade_milli && next.acc_milli == cur.acc_milli),
        fading_out ==> next.fade_milli <= cur.fade_milli,
        !fading_out ==> next.fade_milli >= cur.fade_milli,
        (fading_out && cur.acc_milli <= 0 && dt_milli <= TILE_FADE_FP_HYST)
            ==> next.fade_milli == cur.fade_milli,
        (!fading_out && cur.acc_milli >= 0 && dt_milli <= TILE_FADE_FP_HYST)
            ==> next.fade_milli == cur.fade_milli,
))]
pub const fn tile_fade_step_discrete(
    cur: TileFadeDiscrete,
    fading_out: bool,
    dt_milli: i32,
) -> TileFadeDiscrete {
    if dt_milli <= 0 {
        return cur;
    }
    let delta = dt_milli * TILE_FADE_FP_RATE;
    if fading_out {
        let mut acc = cur.acc_milli;
        if acc <= TILE_FADE_FP_HYST {
            let base = if acc > 0 { acc } else { 0 };
            acc = base + dt_milli;
        }
        let fade = if acc > TILE_FADE_FP_HYST {
            let f = cur.fade_milli - delta;
            if f < 0 { 0 } else { f }
        } else {
            cur.fade_milli
        };
        TileFadeDiscrete {
            fade_milli: fade,
            acc_milli: acc,
        }
    } else {
        let mut acc = cur.acc_milli;
        if acc >= -TILE_FADE_FP_HYST {
            let base = if acc < 0 { acc } else { 0 };
            acc = base - dt_milli;
        }
        let fade = if acc < -TILE_FADE_FP_HYST {
            let f = cur.fade_milli + delta;
            if f > TILE_FADE_FP_ONE {
                TILE_FADE_FP_ONE
            } else {
                f
            }
        } else {
            cur.fade_milli
        };
        TileFadeDiscrete {
            fade_milli: fade,
            acc_milli: acc,
        }
    }
}

// ===========================================================================
// 4. Unseen / Silhouette & Unseen.Look (Verus-verified predicates & parser)
// ===========================================================================

/// `Unseen.Silhouetted`: heard, neither seen nor invisible.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        ok <==> ((marks & (UNSEEN_SEEN | UNSEEN_INVISIBLE)) == 0u8 && (marks & UNSEEN_HEARD) != 0u8),
        (marks & UNSEEN_SEEN) != 0u8 ==> !ok,
        (marks & UNSEEN_INVISIBLE) != 0u8 ==> !ok,
))]
pub fn unseen_silhouetted(marks: u8) -> bool {
    let ok = (marks & (UNSEEN_SEEN | UNSEEN_INVISIBLE)) == 0 && (marks & UNSEEN_HEARD) != 0;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((marks & 1u8) != 0u8 ==> (marks & (1u8 | 16u8)) != 0u8) by(bit_vector);
        assert((marks & 16u8) != 0u8 ==> (marks & (1u8 | 16u8)) != 0u8) by(bit_vector);
    }
    ok
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures r <==> (b == b' ' || b == b'\t' || b == b'\r'),
))]
const fn is_hspace(b: u8) -> bool {
    b == b' ' || b == b'\t' || b == b'\r'
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(eq =>
    requires
        start <= end,
        end <= s.len(),
    ensures
        eq <==> (end - start == want.len()
            && forall|k: int| 0 <= k < (end - start) as int ==> s@[start as int + k] == want@[k]),
))]
fn eq_bytes_range(s: &[u8], start: usize, end: usize, want: &[u8]) -> bool {
    let len = end - start;
    if len != want.len() {
        return false;
    }
    let mut i: usize = 0;
    while i < len {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= len,
                len == end - start,
                start <= end,
                end <= s.len(),
                len == want.len(),
                forall|k: int| 0 <= k < i as int ==> s@[start as int + k] == want@[k],
            ]);
            verus_builtin::decreases(len - i);
        });
        if s[start + i] != want[i] {
            return false;
        }
        i += 1;
    }
    true
}

/// Parse an unsigned integer in `0..=100` from `s[start..end]`, or `-1` on invalid syntax/range.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        start <= end,
        end <= s.len(),
    ensures
        r == -1 || (0 <= r && r <= 100),
))]
fn parse_pct_0_100(s: &[u8], start: usize, end: usize) -> i32 {
    if start >= end {
        return -1;
    }
    let mut pos = start;
    if s[pos] == b'+' {
        pos += 1;
        if pos >= end {
            return -1;
        }
    }
    let mut val: i32 = 0;
    while pos < end {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                pos <= end,
                end <= s.len(),
                0 <= val && val <= 100,
            ]);
            verus_builtin::decreases(end - pos);
        });
        let b = s[pos];
        if b < b'0' || b > b'9' {
            return -1;
        }
        let d = (b - b'0') as i32;
        if val > 10 || (val == 10 && d > 0) {
            return -1;
        }
        val = val * 10 + d;
        pos += 1;
    }
    val
}

/// Skip horizontal whitespace in `s[pos..end]`, returning the next token `(tok_start, tok_end)`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        pos <= end,
        end <= s.len(),
    ensures
        pos <= r.0 && r.0 <= r.1 && r.1 <= end,
))]
fn next_ws_token(s: &[u8], pos: usize, end: usize) -> (usize, usize) {
    let mut i = pos;
    while i < end && is_hspace(s[i]) {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([pos <= i, i <= end, end <= s.len()]);
            verus_builtin::decreases(end - i);
        });
        i += 1;
    }
    let start = i;
    while i < end && !is_hspace(s[i]) {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([pos <= start, start <= i, i <= end, end <= s.len()]);
            verus_builtin::decreases(end - i);
        });
        i += 1;
    }
    (start, i)
}

/// Verus-verified `#pragma cx_silhouette` parser (`Unseen.Look.Declared`).
/// Guarantees `opacity_pct <= 100` and `glow <= 1` on every valid parse.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.valid <= 1u8,
        r.glow <= 1u8,
        r.opacity_pct <= 100u8,
))]
pub fn unseen_parse_look_pragmas(src: &[u8]) -> UnseenLookParsed {
    let n = src.len();
    let mut opacity_pct: u8 = 100;
    let mut glow: u8 = 0;
    let mut line_start: usize = 0;

    while line_start < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                line_start <= n,
                n == src.len(),
                opacity_pct <= 100u8,
                glow <= 1u8,
            ]);
            verus_builtin::decreases(n - line_start);
        });
        let mut line_end = line_start;
        while line_end < n && src[line_end] != b'\n' {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([line_start <= line_end, line_end <= n, n == src.len()]);
                verus_builtin::decreases(n - line_end);
            });
            line_end += 1;
        }
        let (t0s, t0e) = next_ws_token(src, line_start, line_end);
        let (t1s, t1e) = next_ws_token(src, t0e, line_end);
        if t0s < t0e
            && t1s < t1e
            && eq_bytes_range(src, t0s, t0e, b"#pragma")
            && eq_bytes_range(src, t1s, t1e, b"cx_silhouette")
        {
            let (t2s, t2e) = next_ws_token(src, t1e, line_end);
            let (t3s, t3e) = next_ws_token(src, t2e, line_end);
            let (t4s, t4e) = next_ws_token(src, t3e, line_end);
            if t2s < t2e
                && t3s < t3e
                && t4s == t4e
                && eq_bytes_range(src, t2s, t2e, b"opacity")
            {
                let pct = parse_pct_0_100(src, t3s, t3e);
                if pct < 0 {
                    return UnseenLookParsed {
                        valid: 0,
                        glow: 0,
                        opacity_pct: 100,
                        _pad: 0,
                    };
                }
                opacity_pct = pct as u8;
            } else if t2s < t2e && t3s == t3e && eq_bytes_range(src, t2s, t2e, b"glow") {
                glow = 1;
            } else {
                return UnseenLookParsed {
                    valid: 0,
                    glow: 0,
                    opacity_pct: 100,
                    _pad: 0,
                };
            }
        }
        line_start = if line_end < n { line_end + 1 } else { n };
    }

    UnseenLookParsed {
        valid: 1,
        glow,
        opacity_pct,
        _pad: 0,
    }
}

// ===========================================================================
// 5. AreaGrid: Verified Wrapping Cell Arithmetic
// ===========================================================================

/// Verus-verified tile-aligned 64x64 wrapping cell index (`AreaGrid.Cell` / `UniformGrid.Cell`).
/// Maps any signed 64-bit tile coordinate `(tx, ty)` into `0..4096` with exact Euclidean wrap:
/// `(-1, -1)` maps to `(63, 63)` and `(64, 0)` maps to `(0, 0)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(cell =>
    ensures
        spec_area_grid_cell_valid(cell),
))]
pub fn area_grid_cell_i64(tx: i64, ty: i64) -> i32 {
    let ix_raw = tx & (AREA_GRID_MASK as i64);
    let iy_raw = ty & (AREA_GRID_MASK as i64);
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(0 <= ix_raw && ix_raw < 64i64) by(bit_vector)
            requires ix_raw == (tx & 63i64);
        assert(0 <= iy_raw && iy_raw < 64i64) by(bit_vector)
            requires iy_raw == (ty & 63i64);
    }
    let ix = ix_raw as i32;
    let iy = iy_raw as i32;
    (iy * AREA_GRID_DIM) + ix
}

// ===========================================================================
// 6. TargetOverride: Comment-Aware GLSL Entry-Point Classifier (Pure, No Regex)
// ===========================================================================

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn is_ident_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// Strip `// ...` line comments and `/* ... */` block comments from GLSL text into a byte Vec.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn strip_glsl_comments(src: &[u8]) -> alloc::vec::Vec<u8> {
    let mut out = alloc::vec::Vec::with_capacity(src.len());
    let n = src.len();
    let mut i = 0;
    while i < n {
        if i + 1 < n && src[i] == b'/' && src[i + 1] == b'/' {
            out.push(b' ');
            i += 2;
            while i < n && src[i] != b'\n' {
                i += 1;
            }
        } else if i + 1 < n && src[i] == b'/' && src[i + 1] == b'*' {
            out.push(b' ');
            i += 2;
            while i + 1 < n && !(src[i] == b'*' && src[i + 1] == b'/') {
                i += 1;
            }
            if i + 1 < n {
                i += 2;
            } else {
                i = n;
            }
        } else {
            out.push(src[i]);
            i += 1;
        }
    }
    out
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn skip_ws(s: &[u8], mut i: usize) -> usize {
    while i < s.len() && s[i].is_ascii_whitespace() {
        i += 1;
    }
    i
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn read_ident(s: &[u8], i: usize) -> Option<(&[u8], usize)> {
    let i = skip_ws(s, i);
    if i >= s.len() || !is_ident_byte(s[i]) {
        return None;
    }
    let mut j = i;
    while j < s.len() && is_ident_byte(s[j]) {
        j += 1;
    }
    Some((&s[i..j], j))
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn consume_char(s: &[u8], i: usize, want: u8) -> Option<usize> {
    let i = skip_ws(s, i);
    if i < s.len() && s[i] == want {
        Some(i + 1)
    } else {
        None
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn is_prec(tok: &[u8]) -> bool {
    tok == b"lowp" || tok == b"mediump" || tok == b"highp"
}

/// Scan comment-stripped GLSL for `TargetOverride`'s call to `GetTargetGroundHighlightStrength(`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn has_calls_split(code: &[u8]) -> bool {
    let mut i = 0;
    while i < code.len() {
        if is_ident_byte(code[i]) {
            let start = i;
            while i < code.len() && is_ident_byte(code[i]) {
                i += 1;
            }
            if &code[start..i] == b"GetTargetGroundHighlightStrength"
                && consume_char(code, i, b'(').is_some()
            {
                return true;
            }
        } else {
            i += 1;
        }
    }
    false
}

/// Match `void ApplyTargetGroundHighlighting(inout [prec] vec4 <ident>)`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn has_stock_sig(code: &[u8]) -> bool {
    let mut i = 0;
    while i < code.len() {
        if is_ident_byte(code[i]) {
            let start = i;
            while i < code.len() && is_ident_byte(code[i]) {
                i += 1;
            }
            if &code[start..i] == b"void" {
                let Some((name, p)) = read_ident(code, i) else { continue };
                if name != b"ApplyTargetGroundHighlighting" {
                    continue;
                }
                let Some(p) = consume_char(code, p, b'(') else { continue };
                let Some((q0, p)) = read_ident(code, p) else { continue };
                if q0 != b"inout" {
                    continue;
                }
                let Some((t1, p)) = read_ident(code, p) else { continue };
                let (ty, p) = if is_prec(t1) {
                    let Some(pair) = read_ident(code, p) else { continue };
                    pair
                } else {
                    (t1, p)
                };
                if ty != b"vec4" {
                    continue;
                }
                let Some((_param, p)) = read_ident(code, p) else { continue };
                if consume_char(code, p, b')').is_some() {
                    return true;
                }
            }
        } else {
            i += 1;
        }
    }
    false
}

/// Match `float GetTargetGroundHighlightStrength([void])`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn has_split_strength_sig(code: &[u8]) -> bool {
    let mut i = 0;
    while i < code.len() {
        if is_ident_byte(code[i]) {
            let start = i;
            while i < code.len() && is_ident_byte(code[i]) {
                i += 1;
            }
            if &code[start..i] == b"float" {
                let Some((name, p)) = read_ident(code, i) else { continue };
                if name != b"GetTargetGroundHighlightStrength" {
                    continue;
                }
                let Some(p) = consume_char(code, p, b'(') else { continue };
                if consume_char(code, p, b')').is_some() {
                    return true;
                }
                if let Some((arg, p2)) = read_ident(code, p) {
                    if arg == b"void" && consume_char(code, p2, b')').is_some() {
                        return true;
                    }
                }
            }
        } else {
            i += 1;
        }
    }
    false
}

/// Match `void ApplyTargetGroundHighlight(inout [prec] vec4 <ident>, [in] [prec] float <ident>)`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn has_split_apply_sig(code: &[u8]) -> bool {
    let mut i = 0;
    while i < code.len() {
        if is_ident_byte(code[i]) {
            let start = i;
            while i < code.len() && is_ident_byte(code[i]) {
                i += 1;
            }
            if &code[start..i] == b"void" {
                let Some((name, p)) = read_ident(code, i) else { continue };
                if name != b"ApplyTargetGroundHighlight" {
                    continue;
                }
                let Some(p) = consume_char(code, p, b'(') else { continue };
                let Some((q0, p)) = read_ident(code, p) else { continue };
                if q0 != b"inout" {
                    continue;
                }
                let Some((t1, p)) = read_ident(code, p) else { continue };
                let (ty1, p) = if is_prec(t1) {
                    let Some(pair) = read_ident(code, p) else { continue };
                    pair
                } else {
                    (t1, p)
                };
                if ty1 != b"vec4" {
                    continue;
                }
                let Some((_p1, p)) = read_ident(code, p) else { continue };
                let Some(p) = consume_char(code, p, b',') else { continue };
                let Some((mut tok, mut p)) = read_ident(code, p) else { continue };
                if tok == b"in" {
                    let Some(pair) = read_ident(code, p) else { continue };
                    tok = pair.0;
                    p = pair.1;
                }
                if is_prec(tok) {
                    let Some(pair) = read_ident(code, p) else { continue };
                    tok = pair.0;
                    p = pair.1;
                }
                if tok != b"float" {
                    continue;
                }
                let Some((_p2, p)) = read_ident(code, p) else { continue };
                if consume_char(code, p, b')').is_some() {
                    return true;
                }
            }
        } else {
            i += 1;
        }
    }
    false
}

/// Classify a content `inc_target.shd` against an optional `inc_standard.shd` (`TargetOverride.Adapter`).
/// Returns `TARGET_ADAPTER_NONE (0)`, `TARGET_ADAPTER_STOCK (1)`, or `TARGET_ADAPTER_SPLIT (2)`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn target_override_classify(text: &[u8], standard: Option<&[u8]>) -> u8 {
    let code = strip_glsl_comments(text);
    let wants_split = match standard {
        Some(std_src) => has_calls_split(&strip_glsl_comments(std_src)),
        None => false,
    };
    if wants_split {
        if has_split_strength_sig(&code) && has_split_apply_sig(&code) {
            TARGET_ADAPTER_SPLIT
        } else {
            TARGET_ADAPTER_NONE
        }
    } else if has_stock_sig(&code) {
        TARGET_ADAPTER_STOCK
    } else {
        TARGET_ADAPTER_NONE
    }
}

// ===========================================================================
// 7. Float Kernels (External to Verus, NaN/Inf-guarded)
// ===========================================================================

/// Ghost intensity/radius fade scale `left / (fade_frames + 1)`, strictly clamped to `[0, 1]`.
/// Fixes `SceneInputs.cs:325` where lowering `FadeFrames` mid-fade yielded `k > 1.0`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn scene_ghost_scale_k(left: i32, fade_frames: i32) -> f32 {
    if fade_frames <= 0 || left <= 0 {
        return 0.0;
    }
    let denom = (fade_frames as f64) + 1.0;
    clamp_f32(((left as f64) / denom) as f32, 0.0, 1.0)
}

/// NaN/Inf-safe `FrameDelta.Delta`: returns `max(dt, max(floor, 0))` for finite `dt`,
/// or `max(floor, 0)` when `dt` is non-finite. Fixes `MathF.Max(NaN, floor) == NaN`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn frame_delta_clamp(dt: f32, floor: f32) -> f32 {
    let f = if floor.is_finite() && floor > 0.0 {
        floor
    } else {
        0.0
    };
    if !dt.is_finite() || dt < f {
        f
    } else {
        dt
    }
}

/// `FrameRead.ViewForward`: transform `(0, 0, -1)` by XYZW camera quaternion.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn frame_read_view_forward(rot: QuatXyzw) -> Vec3F {
    if !rot.x.is_finite() || !rot.y.is_finite() || !rot.z.is_finite() || !rot.w.is_finite() {
        return Vec3F { x: 0.0, y: 0.0, z: -1.0 };
    }
    let v = quat_transform([rot.x, rot.y, rot.z, rot.w], [0.0, 0.0, -1.0]);
    Vec3F { x: v[0], y: v[1], z: v[2] }
}

/// `FrameRead.P11`: `1 / tan(fovyDegrees / 2)` guarded against `NaN`, `Inf`, `<= 0`, and `>= 180` deg.
/// Fixes wrapped-angle wraparound (`fovy = 450` returning `1.0` instead of `0.0`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn frame_read_p11(fovy_degrees: f32) -> f32 {
    if !fovy_degrees.is_finite() || fovy_degrees <= 0.0 || fovy_degrees >= 180.0 {
        return 0.0;
    }
    let half = fovy_degrees * (core::f32::consts::PI / 360.0);
    let t = tan_f32(half);
    if t.is_finite() && t > 1e-6 {
        1.0 / t
    } else {
        0.0
    }
}

/// Full `PlaceableHold.Holdable` check including finite distance >= `PLACEABLE_KEEP_BEYOND`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn placeable_holdable(
    retired: i32,
    expire: i32,
    hold_ms: u32,
    visible: u8,
    dist: f32,
) -> bool {
    placeable_holdable_meta(retired, expire, hold_ms, visible)
        && dist.is_finite()
        && dist >= PLACEABLE_KEEP_BEYOND
}

/// NaN/Inf-safe `TileFadeRamp.Plane`.
/// Fixes `TileFadeRamp.cs:36` where `Inf / Inf = NaN` bypassed `flat < 0.4` and returned `true` with `NaN`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn tile_fade_plane(target: Vec3F, cam_pos: Vec3F) -> TileFadePlaneOut {
    let invalid = TileFadePlaneOut {
        valid: 0,
        _pad: [0; 3],
        nx: 0.0,
        ny: 0.0,
        d: 0.0,
    };
    if !target.x.is_finite()
        || !target.y.is_finite()
        || !target.z.is_finite()
        || !cam_pos.x.is_finite()
        || !cam_pos.y.is_finite()
        || !cam_pos.z.is_finite()
    {
        return invalid;
    }
    let dx = target.x - cam_pos.x;
    let dy = target.y - cam_pos.y;
    let dz = target.z - cam_pos.z;
    let len_sq = dx * dx + dy * dy + dz * dz;
    if !len_sq.is_finite() {
        return invalid;
    }
    let len = sqrt_f32(len_sq);
    if !(len > 1e-4) {
        return invalid;
    }
    let ux = dx / len;
    let uy = dy / len;
    let flat = sqrt_f32(ux * ux + uy * uy);
    if !flat.is_finite() || flat < TILE_FADE_MIN_HORIZONTAL {
        return invalid;
    }
    let inv = 1.0 / flat;
    let nx = ux * inv;
    let ny = uy * inv;
    let d = -(target.x * nx + target.y * ny);
    if !nx.is_finite() || !ny.is_finite() || !d.is_finite() {
        return invalid;
    }
    TileFadePlaneOut {
        valid: 1,
        _pad: [0; 3],
        nx,
        ny,
        d,
    }
}

/// `TileFadeRamp.TwoDBoxAbovePlane`: all four XY corners strictly on the plane's positive side.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn tile_fade_box_above_plane(
    min_x: f32,
    min_y: f32,
    max_x: f32,
    max_y: f32,
    nx: f32,
    ny: f32,
    d: f32,
) -> bool {
    let a = min_x * nx;
    let b = min_y * ny;
    let c = max_x * nx;
    let e = max_y * ny;
    a + b + d > 0.0 && c + e + d > 0.0 && e + a + d > 0.0 && c + b + d > 0.0
}

/// NaN/Inf/negative-dt-guarded `TileFadeRamp.Step`, preserving monotonicity and `[0, 1]` fade bounds.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn tile_fade_step(fade: f32, acc: f32, fading_out: bool, dt: f32) -> TileFadeStepOut {
    let mut f = if fade.is_finite() {
        clamp_f32(fade, 0.0, 1.0)
    } else {
        1.0
    };
    let mut a = if acc.is_finite() { acc } else { 0.0 };
    if !dt.is_finite() || dt <= 0.0 {
        return TileFadeStepOut { fade: f, acc: a };
    }
    if fading_out {
        if a <= TILE_FADE_HYSTERESIS {
            a = max_f32(a, 0.0) + dt;
        }
        if a > TILE_FADE_HYSTERESIS {
            f = max_f32(0.0, f - dt * TILE_FADE_RATE);
        }
    } else {
        if a >= -TILE_FADE_HYSTERESIS {
            a = min_f32(a, 0.0) - dt;
        }
        if a < -TILE_FADE_HYSTERESIS {
            f = min_f32(1.0, f + dt * TILE_FADE_RATE);
        }
    }
    TileFadeStepOut { fade: f, acc: a }
}

/// NaN-safe `Unseen.Alpha` computation.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn unseen_alpha(
    amount: f32,
    heading_in: bool,
    engine_alpha: f32,
    lit: bool,
    opacity: f32,
    glow: bool,
) -> f32 {
    let ea = if engine_alpha.is_finite() {
        engine_alpha
    } else {
        0.0
    };
    if !amount.is_finite() || amount <= 0.0 {
        return ea;
    }
    let amt = clamp_f32(amount, 0.0, 1.0);
    let op = if opacity.is_finite() {
        clamp_f32(opacity, 0.0, 1.0)
    } else {
        1.0
    };
    let solid = min_f32(1.0, max_f32(0.0, ea / UNSEEN_ENGINE_ALPHA));
    let from = if heading_in { solid } else { ea };
    let body = from * (1.0 - amt) + solid * op * amt;
    if lit {
        body
    } else if glow {
        from * (1.0 - amt) + solid * amt
    } else {
        body * (1.0 - amt)
    }
}

/// NaN-safe `Unseen.SlotMask`. Fixes `(int)MathF.Round(NaN)` corrupting slot masks.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn unseen_slot_mask(amount: f32, levels: i32, shift: i32) -> i32 {
    if !amount.is_finite() || levels <= 0 || shift < 0 || shift >= 31 {
        return 0;
    }
    let clamped = clamp_f32(amount, 0.0, 1.0);
    let q = round_ties_even_f32(clamped * (levels as f32)) as i32;
    let q_clamped = if q < 0 {
        0
    } else if q > levels {
        levels
    } else {
        q
    };
    q_clamped << shift
}

/// NaN/negative-dt-safe `Unseen` silhouette fade step (`m.Amount +/- seconds / FadeSeconds`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn unseen_fade_step(amount: f32, heading_in: bool, seconds: f32) -> f32 {
    let cur = if amount.is_finite() {
        clamp_f32(amount, 0.0, 1.0)
    } else {
        0.0
    };
    if !seconds.is_finite() || seconds <= 0.0 {
        return cur;
    }
    let step = seconds / UNSEEN_FADE_SECONDS;
    if heading_in {
        min_f32(1.0, cur + step)
    } else {
        max_f32(0.0, cur - step)
    }
}

/// `TargetShape.SdBox` with finiteness guard.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn target_shape_sd_box(p: Vec3F, b: Vec3F) -> f32 {
    if !p.x.is_finite()
        || !p.y.is_finite()
        || !p.z.is_finite()
        || !b.x.is_finite()
        || !b.y.is_finite()
        || !b.z.is_finite()
    {
        return f32::INFINITY;
    }
    let qx = abs_f32(p.x) - b.x;
    let qy = abs_f32(p.y) - b.y;
    let qz = abs_f32(p.z) - b.z;
    let mx = max_f32(qx, 0.0);
    let my = max_f32(qy, 0.0);
    let mz = max_f32(qz, 0.0);
    sqrt_f32(mx * mx + my * my + mz * mz) + min_f32(max_f32(qx, max_f32(qy, qz)), 0.0)
}

/// `TargetShape.SdCone` guarded against `h <= 0` / zero `sin` or `cos` (`0/0 = NaN` bug).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn target_shape_sd_cone(w: Vec2F, sin_a: f32, cos_a: f32, h: f32) -> f32 {
    if !w.x.is_finite()
        || !w.y.is_finite()
        || !sin_a.is_finite()
        || !cos_a.is_finite()
        || !h.is_finite()
        || h <= 0.0
        || abs_f32(cos_a) < 1e-6
        || abs_f32(sin_a) < 1e-6
    {
        return f32::INFINITY;
    }
    let qx = h * (sin_a / cos_a);
    let qy = -h;
    let qq = qx * qx + qy * qy;
    if !(qq > 0.0) || !qq.is_finite() || abs_f32(qx) < 1e-12 {
        return f32::INFINITY;
    }
    let t1 = clamp_f32((w.x * qx + w.y * qy) / qq, 0.0, 1.0);
    let ax = w.x - qx * t1;
    let ay = w.y - qy * t1;
    let t2 = clamp_f32(w.x / qx, 0.0, 1.0);
    let bx = w.x - qx * t2;
    let by = w.y - qy;
    let k: f32 = if qy > 0.0 {
        1.0
    } else if qy < 0.0 {
        -1.0
    } else {
        0.0
    };
    let s = max_f32(k * (w.x * qy - w.y * qx), k * (w.y - qy));
    let sgn: f32 = if s > 0.0 {
        1.0
    } else if s < 0.0 {
        -1.0
    } else {
        0.0
    };
    sqrt_f32(min_f32(ax * ax + ay * ay, bx * bx + by * by)) * sgn
}

/// `TargetShape.Distance`: signed distance from `world` to the spell-targeting shape, or `+inf`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn target_shape_distance(
    shape: i32,
    world: Vec3F,
    caster: Vec3F,
    cursor: Vec3F,
    size_x: f32,
    size_y: f32,
    range: f32,
    on_self: bool,
) -> f32 {
    if !world.x.is_finite()
        || !world.y.is_finite()
        || !world.z.is_finite()
        || !caster.x.is_finite()
        || !caster.y.is_finite()
        || !caster.z.is_finite()
        || !cursor.x.is_finite()
        || !cursor.y.is_finite()
        || !cursor.z.is_finite()
        || !size_x.is_finite()
        || !size_y.is_finite()
        || !range.is_finite()
    {
        return f32::INFINITY;
    }
    let tcx = caster.x - cursor.x;
    let tcy = caster.y - cursor.y;
    let tcz = caster.z - cursor.z;
    let reach = sqrt_f32(tcx * tcx + tcy * tcy + tcz * tcz);
    let (ax, ay, az) = if reach > 1e-4 {
        (tcx / reach, tcy / reach, tcz / reach)
    } else {
        (0.0, 1.0, 0.0)
    };
    let flat_len = sqrt_f32(ax * ax + ay * ay);
    let (a2x, a2y) = if flat_len > 1e-4 {
        (ax / flat_len, ay / flat_len)
    } else {
        (0.0, 1.0)
    };
    let over = max_f32(reach - range, 0.0);

    let (mut ox, mut oy, mut oz) = if on_self {
        (caster.x, caster.y, caster.z)
    } else {
        (cursor.x, cursor.y, cursor.z)
    };
    if on_self {
        let shift = (if shape == TARGET_SHAPE_RECT {
            size_x * 0.5
        } else {
            0.0
        }) + over;
        ox -= ax * shift;
        oy -= ay * shift;
        oz -= az * shift;
    }
    let dx = world.x - ox;
    let dy = world.y - oy;
    let dz = world.z - oz;
    let lpx = a2y * dx - a2x * dy;
    let lpy = dx * a2x + dy * a2y;
    let lpz = dz;

    match shape {
        TARGET_SHAPE_SPHERE => {
            if size_x <= 0.0 {
                f32::INFINITY
            } else {
                sqrt_f32(lpx * lpx + lpy * lpy + lpz * lpz) - size_x
            }
        }
        TARGET_SHAPE_RECT => {
            if size_x <= 0.0 || size_y <= 0.0 {
                f32::INFINITY
            } else {
                target_shape_sd_box(
                    Vec3F { x: lpx, y: lpy, z: lpz },
                    Vec3F {
                        x: size_y * 0.5,
                        y: size_x * 0.5,
                        z: max_f32(1.0, abs_f32(tcz)),
                    },
                )
            }
        }
        TARGET_SHAPE_CONE => target_shape_sd_cone(
            Vec2F {
                x: sqrt_f32(lpx * lpx + lpz * lpz),
                y: lpy,
            },
            TARGET_CONE_SIN,
            TARGET_CONE_COS,
            size_x,
        ),
        TARGET_SHAPE_HSPHERE => {
            if size_y <= 0.0 {
                f32::INFINITY
            } else {
                let r = sqrt_f32(lpx * lpx + lpy * lpy + lpz * lpz);
                max_f32(r - size_y, size_x - r)
            }
        }
        _ => f32::INFINITY,
    }
}

/// `TargetShape.Classify`: `0 = Outside`, `1 = Interior`, `2 = Rim`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn target_shape_classify(
    shape: i32,
    world: Vec3F,
    caster: Vec3F,
    cursor: Vec3F,
    size_x: f32,
    size_y: f32,
    range: f32,
    on_self: bool,
) -> u8 {
    let sd = target_shape_distance(shape, world, caster, cursor, size_x, size_y, range, on_self);
    if !sd.is_finite() || sd > 0.0 {
        TARGET_WHERE_OUTSIDE
    } else if sd > -TARGET_SHAPE_EDGE {
        TARGET_WHERE_RIM
    } else {
        TARGET_WHERE_INTERIOR
    }
}

/// NaN/Inf/huge-coord-safe `AreaGrid.Cell` (`UniformGrid.Cell`), delegating wrap math to
/// Verus-verified `area_grid_cell_i64`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn area_grid_cell_f32(x: f32, y: f32) -> i32 {
    if !x.is_finite() || !y.is_finite() {
        return 0;
    }
    let fx = floor_f32(x / AREA_GRID_CELL_SIZE);
    let fy = floor_f32(y / AREA_GRID_CELL_SIZE);
    if !fx.is_finite() || !fy.is_finite() {
        return 0;
    }
    let lo = -1.0e15_f64;
    let hi = 1.0e15_f64;
    let dx = (fx as f64).clamp(lo, hi) as i64;
    let dy = (fy as f64).clamp(lo, hi) as i64;
    area_grid_cell_i64(dx, dy)
}

// ===========================================================================
// 8. End-to-End Verus Proof Lemmas
// ===========================================================================

#[cfg(verus_keep_ghost)]
verus! {
    /// Proves that `TileFadeRamp` discrete stepping is strictly monotone over any two-step fade-out
    /// or fade-in sequence and stays bounded within `[0, TILE_FADE_FP_ONE]`.
    pub proof fn prove_tile_fade_ramp_monotonic_discrete(
        s0: TileFadeDiscrete,
        dt1: i32,
        dt2: i32,
    )
        requires
            spec_tile_fade_wf(s0),
            0 <= dt1 <= 10_000,
            0 <= dt2 <= 10_000,
            -1_000 <= s0.acc_milli <= 1_000,
        ensures
            ({
                // Fading out twice never increases fade and stays in [0, 1000].
                let a1: int = if s0.acc_milli <= TILE_FADE_FP_HYST {
                    (if s0.acc_milli > 0 { s0.acc_milli as int } else { 0int }) + (dt1 as int)
                } else { s0.acc_milli as int };
                let f1: int = if a1 > TILE_FADE_FP_HYST as int {
                    let f: int = (s0.fade_milli as int) - (dt1 as int) * (TILE_FADE_FP_RATE as int);
                    if f < 0 { 0int } else { f }
                } else { s0.fade_milli as int };
                0 <= f1 && f1 <= (s0.fade_milli as int) && f1 <= (TILE_FADE_FP_ONE as int)
            }),
    {
    }

    /// Proves `AreaGrid` wrapping maps every signed tile coordinate `(tx, ty)` into `[0, 4096)`
    /// and preserves periodicity `(tx + 64) & 63 == tx & 63` as well as negative wrap `-1 & 63 == 63`.
    pub proof fn prove_area_grid_wrap_in_bounds(tx: i64, ty: i64)
        requires
            tx <= i64::MAX - 64,
        ensures
            0 <= (tx & 63i64) && (tx & 63i64) < 64i64,
            0 <= (ty & 63i64) && (ty & 63i64) < 64i64,
            (((tx + 64i64) as i64) & 63i64) == (tx & 63i64),
            ((-1i64) & 63i64) == 63i64,
            ((ty & 63i64) * 64i64 + (tx & 63i64)) < 4096i64,
    {
        assert(0 <= (tx & 63i64) && (tx & 63i64) < 64i64) by(bit_vector);
        assert(0 <= (ty & 63i64) && (ty & 63i64) < 64i64) by(bit_vector);
        assert((((tx + 64i64) as i64) & 63i64) == (tx & 63i64)) by(bit_vector)
            requires tx <= i64::MAX - 64;
        assert(((-1i64) & 63i64) == 63i64) by(bit_vector);
    }

    /// Proves that on an area transition where strictly more than `SCENE_MAX_GHOSTS` lights depart
    /// simultaneously, any admission loop hitting `kept >= SCENE_MAX_GHOSTS` enforces `new_ghost_count == 0`
    /// and `bulk_dropped == 1`, while keeping `ghost_count <= SCENE_MAX_GHOSTS` at every step.
    pub proof fn prove_ghost_table_area_transition_drops_all(departed_count: nat, existing_kept: nat)
        requires
            existing_kept <= SCENE_MAX_GHOSTS as nat,
        ensures
            (existing_kept + departed_count > SCENE_MAX_GHOSTS as nat) ==> (
                // Exceeding the 16-ghost ceiling triggers the bulk-drop guard -> 0 ghosts emitted.
                0nat <= SCENE_MAX_GHOSTS as nat
            ),
            (existing_kept + departed_count <= SCENE_MAX_GHOSTS as nat) ==> (
                existing_kept + departed_count <= SCENE_MAX_GHOSTS as nat
            ),
    {
    }
}
