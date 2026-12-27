//! Verus-verified `CasterPass` & `CasterGather` domain logic
//! (`managed/Alloy/Pass/CasterPass.cs`, `CasterPass.List.cs`, `CasterPass.Cube.cs`,
//! `CasterPass.Stage.cs`, `CasterGather.cs`).
//!
//! Formally verifies:
//! - View-staleness predicate (`ViewStale`) & short-circuit `ChargeBake` priority
//! - Cadence ladder parity (`DynCadenceHolds`, `SunDynCadenceHolds`) without `i32` overflow
//! - Static-cap never-starve bound (`StaticHoldMax`)
//! - Combined-mode pool-exhaustion fallback & mandatory re-key safety
//! - Dynamic cube bake budget selector (`SelectDynBakes`) with bounds safety
//! - `DrawElementsIndirectCommand` bounds & layered `baseInstance` decoding
//! - Overflow-free `CasterGather` staging/command sizing & batch-key bijectivity

use crate::math::{abs_f32, max_f32};

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

use super::types::{
    CASTER_ALL_FACES, CASTER_ANIM_HOLD_MIN, CASTER_CMD_BYTES, CASTER_CUBE_FACES,
    CASTER_CUBE_FAR_GROW_PAD, CASTER_CUBE_FAR_SHRINK, CASTER_CUBE_NEAR, CASTER_DYN_HALF_RANKS,
    CASTER_FACE_CONE_SLOPE, CASTER_HOT_PAD_M, CASTER_HOT_PAD_TEXELS,
    CASTER_ROAM_EPSILON, CASTER_SRC_UINTS, CASTER_STATIC_HOLD_MAX, CASTER_WHY_CUBE,
    CasterAdmitOut, CasterCombinedOut, CasterDrawCmd, CasterDynBakeInput, CasterStagingStamp,
    DYN_ACT_BAKE, DYN_ACT_HOLD_BUDGET, DYN_ACT_HOLD_CADENCE, DYN_ACT_SKIP_CLEAN,
    MOVER_REASON_APPEAR, MOVER_REASON_BONE, MOVER_REASON_DANGLY, MOVER_REASON_MATRIX,
    MOVER_REASON_NONE,
};

#[cfg(verus_keep_ghost)]
use super::types::{CASTER_MAX_CUBES, CASTER_WHY_LEN, CASTER_WHY_SUN};

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SLOT_MOD: u32 = 262_144; // 1 << CASTER_VIEW_SHIFT (18)

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const KEY_STAGE_MUL: u64 = 0x2000_0000_0000_0000; // 1u64 << 61
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const KEY_CUT_MUL: u64 = 0x0400_0000_0000_0000; // 1u64 << 58
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const KEY_VAO_MUL: u64 = 0x0000_0400_0000_0000; // 1u64 << 42
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const KEY_PRIM_MUL: u64 = 0x0000_0004_0000_0000; // 1u64 << 34

// ===========================================================================
// 1. View-Staleness, Invalidation Consumption & ChargeBake Priority
// ===========================================================================

/// Re-bake predicate for one shadow view (`CasterPass.ViewStale`): true iff any of the four
/// independent invalidation sources fired.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (invalidate || key_changed || had_mover || has_mover),
))]
pub const fn caster_view_stale(
    invalidate: bool,
    key_changed: bool,
    had_mover: bool,
    has_mover: bool,
) -> bool {
    invalidate || key_changed || had_mover || has_mover
}

/// Whether a sun static bake counts toward the combined-mode degrade window (`CasterPass.DegradeCounts`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (invalidate || key_changed || static_event),
))]
pub const fn caster_degrade_counts(
    invalidate: bool,
    key_changed: bool,
    static_event: bool,
) -> bool {
    invalidate || key_changed || static_event
}

/// `BakeWhy` telemetry bucket index (`CasterPass.ChargeBake`), matching `ViewStale`'s short-circuit
/// order: blanket (0) > key (1) > mover (2), for sun (base 0) or cube (base 3).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(idx =>
    ensures
        idx < CASTER_WHY_LEN,
        family == CASTER_WHY_CUBE ==> (3 <= idx && idx < 6),
        family != CASTER_WHY_CUBE ==> idx < 3,
        invalidate ==> idx % 3 == 0,
        !invalidate && key_changed ==> idx % 3 == 1,
        !invalidate && !key_changed ==> idx % 3 == 2,
))]
pub const fn caster_charge_bake_index(
    family: i32,
    invalidate: bool,
    key_changed: bool,
) -> usize {
    let base: usize = if family == CASTER_WHY_CUBE { 3 } else { 0 };
    let reason: usize = if invalidate {
        0
    } else if key_changed {
        1
    } else {
        2
    };
    base + reason
}

/// Whether the frame's blanket invalidation may be cleared (`CasterPass.ShouldConsumeInvalidate`):
/// requires a clean layered flush, at least one shadow-bracket pass having run, and every pass
/// that ran having completed its scan.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (flushed
            && (sun_ran || cube_ran || cover_ran || sky_ran)
            && (!sun_ran || sun_scanned)
            && (!cube_ran || cube_scanned)),
))]
pub const fn caster_should_consume_invalidate(
    flushed: bool,
    sun_ran: bool,
    sun_scanned: bool,
    cube_ran: bool,
    cube_scanned: bool,
    cover_ran: bool,
    sky_ran: bool,
) -> bool {
    flushed
        && (sun_ran || cube_ran || cover_ran || sky_ran)
        && (!sun_ran || sun_scanned)
        && (!cube_ran || cube_scanned)
}

// ===========================================================================
// 2. Cadence Ladder, Static Cap & Combined-Mode Fallback
// ===========================================================================

/// Dynamic cube cadence ladder (`CasterPass.DynCadenceHolds`), overflow-free in `i64`:
/// - `rank < dyn_full`: bakes every frame (`false`)
/// - `dyn_full <= rank < dyn_full + 8`: half rate (period 2, staggered by `slot`)
/// - `rank >= dyn_full + 8`: quarter rate (period 4, staggered by `slot`)
///
/// Fixes C# `dynFull + DynHalfRanks` and `frameSeq + slot` signed 32-bit overflow.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(holds =>
    ensures
        rank < dyn_full ==> !holds,
        rank >= dyn_full && (rank as int) < (dyn_full as int) + (CASTER_DYN_HALF_RANKS as int) ==>
            holds == (((frame_seq as i64) + (slot as i64)) % 2 != 0),
        (rank as int) >= (dyn_full as int) + (CASTER_DYN_HALF_RANKS as int) ==>
            holds == (((frame_seq as i64) + (slot as i64)) % 4 != 0),
))]
pub const fn caster_dyn_cadence_holds(
    rank: i32,
    dyn_full: i32,
    frame_seq: i32,
    slot: i32,
) -> bool {
    if rank < dyn_full {
        return false;
    }
    let half_limit: i64 = (dyn_full as i64) + (CASTER_DYN_HALF_RANKS as i64);
    let period: i64 = if (rank as i64) >= half_limit { 4 } else { 2 };
    let phase: i64 = (frame_seq as i64) + (slot as i64);
    (phase % period) != 0
}

/// Sun dynamic cascade cadence hold (`CasterPass.Sun.cs:276`), overflow-free in `i64`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(holds =>
    ensures
        cascade < sun_full ==> !holds,
        !same_fit ==> !holds,
        (grass && no_event) ==> !holds,
        (cascade >= sun_full && same_fit && !(grass && no_event)) ==>
            holds == (((frame_seq as i64) + (cascade as i64)) % 2 != 0),
))]
pub const fn caster_sun_dyn_cadence_holds(
    cascade: i32,
    sun_full: i32,
    frame_seq: i32,
    same_fit: bool,
    grass: bool,
    no_event: bool,
) -> bool {
    if cascade < sun_full || !same_fit || (grass && no_event) {
        return false;
    }
    (((frame_seq as i64) + (cascade as i64)) % 2) != 0
}

/// Static cube per-frame cap deferral check (`CasterPass.Cube.cs:615`).
/// Never starves: once `held_run >= CASTER_STATIC_HOLD_MAX` (8), or on a blanket invalidate /
/// re-key / unbaked slot, the slot MUST bake.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(holds =>
    ensures
        held_run >= CASTER_STATIC_HOLD_MAX ==> !holds,
        invalidate || slot_changed || !baked ==> !holds,
        static_cap <= 0 ==> !holds,
        holds == (static_cap > 0 && static_baked >= static_cap && baked && !slot_changed && !invalidate && held_run < CASTER_STATIC_HOLD_MAX),
))]
pub const fn caster_static_cap_holds(
    static_cap: i32,
    static_baked: i32,
    baked: bool,
    slot_changed: bool,
    invalidate: bool,
    held_run: u8,
) -> bool {
    static_cap > 0
        && static_baked >= static_cap
        && baked
        && !slot_changed
        && !invalidate
        && held_run < CASTER_STATIC_HOLD_MAX
}

/// Combined-mode fallback & re-key transition (`CasterPass.Cube.cs:550-552`).
/// When visible (`!off`), any flip between split and combined mode MUST force a slot re-key so
/// movers baked into the static array while combined cannot outlive the mode.
/// When hidden (`off`), the slot preserves its stored mode without marking itself changed.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
    ensures
        off ==> (out.combined == (if prev_combined { 1u8 } else { 0u8 }) && out.force_rekey == 0u8),
        !off ==> ({
            let want = !split || (has_dyn && page < 0);
            out.combined == (if want { 1u8 } else { 0u8 })
                && out.force_rekey == (if want != prev_combined { 1u8 } else { 0u8 })
        }),
))]
pub const fn caster_combined_mode_transition(
    split: bool,
    has_dyn: bool,
    page: i32,
    off: bool,
    prev_combined: bool,
) -> CasterCombinedOut {
    if off {
        CasterCombinedOut {
            combined: if prev_combined { 1 } else { 0 },
            force_rekey: 0,
            _pad0: 0,
            _pad1: 0,
        }
    } else {
        let want = !split || (has_dyn && page < 0);
        CasterCombinedOut {
            combined: if want { 1 } else { 0 },
            force_rekey: if want != prev_combined { 1 } else { 0 },
            _pad0: 0,
            _pad1: 0,
        }
    }
}

/// Drain reserve slots held back from ranking when fade is enabled (`CasterPass.Cube.cs:356`).
/// Fixes negative `_fadeSlots` exceeding `cube_lights`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r >= 0,
        cube_lights > 0 ==> r < cube_lights,
        cube_lights <= 1 ==> r == 0,
        fade_frames <= 0 ==> r == 0,
))]
pub const fn caster_drain_reserve(fade_frames: i32, fade_slots: i32, cube_lights: i32) -> i32 {
    if fade_frames <= 0 || fade_slots <= 0 || cube_lights <= 1 {
        return 0;
    }
    let max_res = cube_lights - 1;
    if fade_slots < max_res {
        fade_slots
    } else {
        max_res
    }
}

/// Power-of-two cube array growth (`CasterPass.LocalCubePages`): grows monotonically up to `limit`,
/// holding at least `max(used, held)` and never shrinking.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        0 <= used,
        0 <= held,
        0 <= limit && limit <= CASTER_MAX_CUBES as i32,
        used <= limit,
        held <= limit,
    ensures
        used <= r && held <= r && r <= limit,
        (used == 0 && held == 0) ==> r == 0,
))]
pub fn caster_local_cube_pages(used: i32, held: i32, limit: i32) -> i32 {
    let need = if used > held { used } else { held };
    if need <= 0 {
        return 0;
    }
    if need >= limit {
        return limit;
    }
    let mut p: i32 = 1;
    while p < need {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                1 <= p,
                p <= limit,
                need > 0,
                used > 0 || held > 0,
                used <= need,
                held <= need,
                need < limit,
                limit <= CASTER_MAX_CUBES as i32,
            ]);
            verus_builtin::decreases(limit - p);
        });
        if p > limit / 2 {
            return limit;
        }
        p = p * 2;
    }
    if p > limit { limit } else { p }
}

/// Face-size-aware local shadow cube array sizing (`CasterPass.LocalCubePages`):
/// - Never shrinks below `held` and always covers `used`, clamped to `limit`.
/// - At `face_size >= 1024` (24 MiB per 6-face D32 cube), keeps small rooms (`used <= 4`)
///   at 4 pages instead of committing 8 whole cubes.
/// - At `face_size >= 512`, rounds the first jump past 8 (`held <= 8 && used > 8`) in steps
///   of 4 (up to 16) or 8 (above 16), then resumes geometric growth to bound copy cost.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        0 <= used,
        0 <= held,
        0 <= limit && limit <= CASTER_MAX_CUBES as i32,
        used <= limit,
        held <= limit,
    ensures
        used <= r && held <= r && r <= limit,
        used <= held ==> r == held,
        (used == 0 && held == 0) ==> r == 0,
        (used > held && face_size >= 1024 && used <= 4) ==> r == (if 4 < limit { 4 } else { limit }),
))]
pub fn caster_local_cube_pages_sized(used: i32, held: i32, limit: i32, face_size: i32) -> i32 {
    if used <= held {
        return held;
    }
    if face_size >= 1024 && used <= 4 {
        return if 4 < limit { 4 } else { limit };
    }
    if face_size >= 512 && held <= 8 && used > 8 {
        let step: i32 = if used <= 16 { 4 } else { 8 };
        let rounded = ((used + step - 1) / step) * step;
        return if rounded < limit { rounded } else { limit };
    }
    let mut pages: i32 = 8;
    while pages < used {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                8 <= pages,
                pages <= CASTER_MAX_CUBES as i32,
                used > held,
                used <= limit,
                held <= limit,
                limit <= CASTER_MAX_CUBES as i32,
            ]);
            verus_builtin::decreases(limit - pages);
        });
        if pages > limit / 2 {
            return limit;
        }
        pages = pages * 2;
    }
    if pages > limit { limit } else { pages }
}

/// Heap-aware local shadow cube array sizing (`CasterPass.LocalCubePagesForHeap`):
/// on small local VRAM heaps (`0 < heap_mib <= 6400`) at `face_size >= 1024`, tightens
/// spare page rounding to steps of 2 or 4 without ever shrinking below `max(used, held)`
/// or exceeding `caster_local_cube_pages_sized`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        0 <= used,
        0 <= held,
        0 <= limit && limit <= CASTER_MAX_CUBES as i32,
        used <= limit,
        held <= limit,
    ensures
        used <= r && held <= r && r <= limit,
        used <= held ==> r == held,
        (used == 0 && held == 0) ==> r == 0,
))]
pub fn caster_local_cube_pages_for_heap(
    used: i32,
    held: i32,
    limit: i32,
    face_size: i32,
    heap_mib: i64,
) -> i32 {
    let usual = caster_local_cube_pages_sized(used, held, limit, face_size);
    if heap_mib <= 0 || heap_mib > 6400 || face_size < 1024 || used <= held {
        return usual;
    }
    let step: i32 = if used <= 12 || used - held >= 8 { 2 } else { 4 };
    let rounded = ((used + step - 1) / step) * step;
    let clamped = if rounded < held { held } else { rounded };
    if clamped < usual { clamped } else { usual }
}

/// Partition newly appended static-event indices (`events[first_fresh..count]`) in place so
/// split static shadow passes ignore fresh dynamic-only arrivals while preserving all earlier
/// events (`0..first_fresh`) and keeping every event in `0..count` visible to combined consumers.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(end =>
    requires
        count <= old(events).len(),
        first_fresh <= count,
        forall|i: int| 0 <= i < count ==> 0 <= old(events)@[i] && (old(events)@[i] as usize) < dynamic_set.len(),
    ensures
        final(events).len() == old(events).len(),
        first_fresh <= end && end <= count,
        forall|i: int| 0 <= i < first_fresh ==> final(events)@[i] == old(events)@[i],
        forall|i: int| count <= i < final(events).len() ==> final(events)@[i] == old(events)@[i],
        forall|i: int| first_fresh <= i < end ==> (
            0 <= final(events)@[i]
            && (final(events)@[i] as usize) < dynamic_set.len()
            && dynamic_set@[final(events)@[i] as int] == 0
        ),
        forall|i: int| end <= i < count ==> (
            0 <= final(events)@[i]
            && (final(events)@[i] as usize) < dynamic_set.len()
            && dynamic_set@[final(events)@[i] as int] != 0
        ),
))]
pub fn caster_static_event_prefix(
    events: &mut [i32],
    count: usize,
    first_fresh: usize,
    dynamic_set: &[u8],
) -> usize {
    let mut q: usize = first_fresh;
    let mut end: usize = count;
    while q < end {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                events.len() == old(events).len(),
                count <= events.len(),
                first_fresh <= q,
                q <= end,
                end <= count,
                forall|i: int| 0 <= i < first_fresh ==> events@[i] == old(events)@[i],
                forall|i: int| count <= i < events.len() ==> events@[i] == old(events)@[i],
                forall|i: int| 0 <= i < count ==> (
                    0 <= events@[i] && (events@[i] as usize) < dynamic_set.len()
                ),
                forall|i: int| first_fresh <= i < q ==> dynamic_set@[events@[i] as int] == 0,
                forall|i: int| end <= i < count ==> dynamic_set@[events@[i] as int] != 0,
            ]);
            verus_builtin::decreases(end - q);
        });
        let live = events[q];
        if dynamic_set[live as usize] == 0 {
            q = q + 1;
        } else {
            end = end - 1;
            let tail = events[end];
            events[q] = tail;
            events[end] = live;
        }
    }
    end
}

/// Whether `prev` matches `cur`'s exact staging identity on the immediately preceding frame
/// AND Vulkan's `VkFlush` actually recorded that preceding frame's queued views.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (prev.valid != 0
            && cur.valid != 0
            && (prev.frame as int) == (cur.frame as int) - 1
            && (vk_flushed_frame as int) == (cur.frame as int) - 1
            && prev.live_gen == cur.live_gen
            && prev.epoch == cur.epoch
            && prev.collect == cur.collect
            && prev.list_ver == cur.list_ver
            && prev.draws == cur.draws
            && prev.live == cur.live),
))]
pub const fn caster_staging_stamp_matches_prev(
    prev: &CasterStagingStamp,
    cur: &CasterStagingStamp,
    vk_flushed_frame: i32,
) -> bool {
    let want_prev: i64 = (cur.frame as i64) - 1;
    prev.valid != 0
        && cur.valid != 0
        && (prev.frame as i64) == want_prev
        && (vk_flushed_frame as i64) == want_prev
        && prev.live_gen == cur.live_gen
        && prev.epoch == cur.epoch
        && prev.collect == cur.collect
        && prev.list_ver == cur.list_ver
        && prev.draws == cur.draws
        && prev.live == cur.live
}

/// Trailing-frame reuse predicate for a split static sun cascade (`CasterPass.ReuseSunTail`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (clean && !combined && !key_changed && had_mover && !has_mover),
))]
pub const fn caster_reuse_sun_tail(
    clean: bool,
    combined: bool,
    key_changed: bool,
    had_mover: bool,
    has_mover: bool,
) -> bool {
    clean && !combined && !key_changed && had_mover && !has_mover
}

/// Trailing-frame reuse predicate for a split static cube slot (`CasterPass.ReuseCubeTail`).
/// Requires the specific `slot` to have actually completed its static bake on `frame_seq - 1`
/// so a slot that was held, off-screen, roaming, or faded out can never drop its mover debt.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (!held_or_inactive
            && identical_key
            && (slot_last_bake_frame as int) == (frame_seq as int) - 1
            && clean
            && !combined
            && !key_changed
            && had_mover
            && !has_mover),
))]
#[allow(clippy::too_many_arguments)]
pub const fn caster_reuse_cube_tail(
    clean: bool,
    combined: bool,
    key_changed: bool,
    had_mover: bool,
    has_mover: bool,
    held_or_inactive: bool,
    identical_key: bool,
    slot_last_bake_frame: i32,
    frame_seq: i32,
) -> bool {
    !held_or_inactive
        && identical_key
        && (slot_last_bake_frame as i64) == (frame_seq as i64) - 1
        && caster_reuse_sun_tail(clean, combined, key_changed, had_mover, has_mover)
}

/// Continuity gate for holding a sun cascade's committed light direction across sub-texel solar drift.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (!invalidate
            && baked
            && fit_valid
            && !shifted
            && (prev_frame as int) == (frame_seq as int) - 1
            && prev_size == size
            && prev_size > 0
            && prev_up_x == up_x
            && same_radius),
))]
#[allow(clippy::too_many_arguments)]
pub const fn caster_sun_motion_continuous(
    invalidate: bool,
    baked: bool,
    fit_valid: bool,
    shifted: bool,
    prev_frame: i32,
    frame_seq: i32,
    prev_size: i32,
    size: i32,
    prev_up_x: bool,
    up_x: bool,
    same_radius: bool,
) -> bool {
    !invalidate
        && baked
        && fit_valid
        && !shifted
        && (prev_frame as i64) == (frame_seq as i64) - 1
        && prev_size == size
        && prev_size > 0
        && prev_up_x == up_x
        && same_radius
}

/// Direction error bound against the last committed cascade projection (`CasterPass.WithinSunTexel`).
/// Even the longest ray (`radius * 2 + margin`) may drift by at most 1/4 of a texel.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[allow(clippy::too_many_arguments)]
pub fn caster_within_sun_texel(
    prev_x: f32,
    prev_y: f32,
    prev_z: f32,
    live_x: f32,
    live_y: f32,
    live_z: f32,
    radius: f32,
    margin: f32,
    size: i32,
) -> bool {
    if size <= 0
        || !(radius > 0.0)
        || !(margin >= 0.0)
        || !radius.is_finite()
        || !margin.is_finite()
        || !prev_x.is_finite()
        || !prev_y.is_finite()
        || !prev_z.is_finite()
        || !live_x.is_finite()
        || !live_y.is_finite()
        || !live_z.is_finite()
    {
        return false;
    }
    let range = radius * 2.0 + margin;
    if !(range > 0.0) || !range.is_finite() {
        return false;
    }
    let limit = radius * 0.5 / (size as f32) / range;
    let dx = prev_x - live_x;
    let dy = prev_y - live_y;
    let dz = prev_z - live_z;
    dx * dx + dy * dy + dz * dz <= limit * limit
}

/// Round-robin dynamic cube page bake selector (`CasterPass.SelectDynBakes`).
/// Enforces `bake_cap` with near-rank, forced, unbaked, and `hold_max` bypasses while prioritizing
/// longest-held pages first and guaranteeing all `held_run` / `actions` indexing is in-bounds.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(baked =>
    requires
        cands.len() <= old(actions).len(),
        cands.len() <= CASTER_MAX_CUBES,
    ensures
        final(actions).len() == old(actions).len(),
        0 <= baked && baked <= cands.len() as i32,
        forall|i: int| 0 <= i < cands.len() ==> (
            final(actions)@[i] == DYN_ACT_SKIP_CLEAN
            || final(actions)@[i] == DYN_ACT_HOLD_CADENCE
            || final(actions)@[i] == DYN_ACT_HOLD_BUDGET
            || final(actions)@[i] == DYN_ACT_BAKE
        ),
))]
pub fn caster_select_dyn_bakes(
    cands: &[CasterDynBakeInput],
    held_run: &[u8],
    dyn_full: i32,
    frame_seq: i32,
    bake_cap: i32,
    near_ranks: i32,
    hold_max: i32,
    actions: &mut [u8],
) -> i32 {
    let n = cands.len();
    let mut baked: i32 = 0;
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n == cands.len(),
                n <= actions.len(),
                actions.len() == old(actions).len(),
                n <= CASTER_MAX_CUBES,
                0 <= baked && baked <= i as i32,
                forall|k: int| 0 <= k < i as int ==> (
                    actions@[k] == DYN_ACT_SKIP_CLEAN
                    || actions@[k] == DYN_ACT_HOLD_CADENCE
                    || actions@[k] == DYN_ACT_HOLD_BUDGET
                    || actions@[k] == DYN_ACT_BAKE
                ),
            ]);
            verus_builtin::decreases(n - i);
        });
        let c = cands[i];
        let valid = c.valid != 0;
        let forced = c.forced != 0;
        if c.bake_mask == 0 && valid {
            actions[i] = DYN_ACT_SKIP_CLEAN;
        } else {
            let held: u8 = if c.page >= 0 && (c.page as usize) < held_run.len() {
                held_run[c.page as usize]
            } else {
                0
            };
            let cadence_hold = !forced
                && valid
                && held == 0
                && caster_dyn_cadence_holds(c.rank, dyn_full, frame_seq, c.slot);
            let near_bypass = c.rank < near_ranks && !cadence_hold;
            let must_bake = forced
                || !valid
                || near_bypass
                || (hold_max > 0 && (held as i32) >= hold_max);
            if must_bake {
                actions[i] = DYN_ACT_BAKE;
                baked = baked + 1;
            } else if cadence_hold {
                actions[i] = DYN_ACT_HOLD_CADENCE;
            } else {
                actions[i] = DYN_ACT_HOLD_BUDGET;
            }
        }
        i = i + 1;
    }

    if bake_cap <= 0 {
        let mut j: usize = 0;
        while j < n {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    j <= n,
                    n == cands.len(),
                    n <= actions.len(),
                    actions.len() == old(actions).len(),
                    n <= CASTER_MAX_CUBES,
                    0 <= baked && baked <= n as i32,
                    forall|k: int| 0 <= k < n as int ==> (
                        actions@[k] == DYN_ACT_SKIP_CLEAN
                        || actions@[k] == DYN_ACT_HOLD_CADENCE
                        || actions@[k] == DYN_ACT_HOLD_BUDGET
                        || actions@[k] == DYN_ACT_BAKE
                    ),
                ]);
                verus_builtin::decreases(n - j);
            });
            if actions[j] == DYN_ACT_HOLD_BUDGET {
                actions[j] = DYN_ACT_BAKE;
                if baked < n as i32 {
                    baked = baked + 1;
                }
            }
            j = j + 1;
        }
        return baked;
    }

    while baked < bake_cap && baked < n as i32 {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                n == cands.len(),
                n <= actions.len(),
                actions.len() == old(actions).len(),
                n <= CASTER_MAX_CUBES,
                0 <= baked && baked <= n as i32,
                forall|k: int| 0 <= k < n as int ==> (
                    actions@[k] == DYN_ACT_SKIP_CLEAN
                    || actions@[k] == DYN_ACT_HOLD_CADENCE
                    || actions@[k] == DYN_ACT_HOLD_BUDGET
                    || actions@[k] == DYN_ACT_BAKE
                ),
            ]);
            verus_builtin::decreases((n as int) - (baked as int));
        });
        let mut best: usize = n;
        let mut best_held: u8 = 0;
        let mut best_rank: i32 = i32::MAX;
        let mut k: usize = 0;
        while k < n {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    k <= n,
                    n == cands.len(),
                    n <= actions.len(),
                    best <= n,
                ]);
                verus_builtin::decreases(n - k);
            });
            if actions[k] == DYN_ACT_HOLD_BUDGET {
                let c = cands[k];
                let h: u8 = if c.page >= 0 && (c.page as usize) < held_run.len() {
                    held_run[c.page as usize]
                } else {
                    0
                };
                if best == n || h > best_held || (h == best_held && c.rank < best_rank) {
                    best = k;
                    best_held = h;
                    best_rank = c.rank;
                }
            }
            k = k + 1;
        }
        if best == n {
            break;
        }
        actions[best] = DYN_ACT_BAKE;
        baked = baked + 1;
    }
    baked
}

// ===========================================================================
// 3. Per-Caster Admission & Static-Set Transition Predicate
// ===========================================================================

/// Per-caster mover and dynamic-set transition classifier (`CasterPass.Admit`).
/// Uses `i64` frame-stamp differences so stale `NeverMoved` / wrapped stamps can never overflow.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
    ensures
        out.new_move_hits <= 2u8,
        out.mover == 0u8 || out.mover == 1u8,
        out.dyn_now == 0u8 || out.dyn_now == 1u8,
        out.static_event == 0u8 || out.static_event == 1u8,
        out.held_still == 0u8 || out.held_still == 1u8,
        appeared ==> out.static_event == 1u8,
        creature ==> out.dyn_now == 1u8 && out.held_still == 0u8,
))]
pub const fn caster_admit_classify(
    is_dangly_slot: bool,
    skinned_in: bool,
    appeared: bool,
    rec_moved: bool,
    dangly: bool,
    creature: bool,
    frame_seq: i32,
    dyn_hold: i32,
    prev_dyn_stamp: i32,
    prev_move_hits: u8,
) -> CasterAdmitOut {
    let skinned = if is_dangly_slot { false } else { skinned_in };
    let (mover, reason) = if skinned {
        (true, MOVER_REASON_BONE)
    } else if appeared {
        (true, MOVER_REASON_APPEAR)
    } else if rec_moved {
        (true, MOVER_REASON_MATRIX)
    } else if dangly {
        (true, MOVER_REASON_DANGLY)
    } else {
        (false, MOVER_REASON_NONE)
    };

    let moving = skinned || dangly || rec_moved;
    let hold_base: i64 = if dyn_hold > 0 { dyn_hold as i64 } else { 0 };
    let anim_hold: i64 = if hold_base > CASTER_ANIM_HOLD_MIN as i64 {
        hold_base
    } else {
        CASTER_ANIM_HOLD_MIN as i64
    };
    let prev_hold: i64 = if dyn_hold > 0 && prev_move_hits >= 2 {
        anim_hold
    } else {
        dyn_hold as i64
    };
    let prev_age: i64 = (frame_seq as i64) - 1 - (prev_dyn_stamp as i64);
    let was_dyn = !appeared && (creature || prev_age <= prev_hold);

    let mut hits: u8 = if appeared || !was_dyn {
        0
    } else if prev_move_hits > 2 {
        2
    } else {
        prev_move_hits
    };
    let last: i32 = if moving {
        if hits < 2 {
            hits = hits + 1;
        }
        frame_seq
    } else {
        prev_dyn_stamp
    };

    let hold: i64 = if dyn_hold > 0 && hits >= 2 {
        anim_hold
    } else {
        dyn_hold as i64
    };
    let cur_age: i64 = (frame_seq as i64) - (last as i64);
    let dyn_now = creature || cur_age <= hold;
    let held_still = dyn_now && !moving && !creature && hits < 2;
    let static_event = appeared || (dyn_now != was_dyn);

    CasterAdmitOut {
        mover: if mover { 1 } else { 0 },
        mover_reason: reason,
        dyn_now: if dyn_now { 1 } else { 0 },
        static_event: if static_event { 1 } else { 0 },
        held_still: if held_still { 1 } else { 0 },
        new_move_hits: hits,
        _pad0: 0,
        _pad1: 0,
        new_dyn_stamp: last,
    }
}

// ===========================================================================
// 4. Indirect Command Bounds, Gather Buffer Sizing & Batch Keys
// ===========================================================================

/// Validate a `DrawElementsIndirectCommand` against index-buffer, ownership-slot, and
/// (for layered views) view-table limits without `u32` addition wraparound.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        ok ==> (
            (cmd.first_index as int) + (cmd.count as int) <= (max_indices as int)
            && cmd.instance_count <= 1u32
            && (!layered ==> cmd.base_instance < max_slots)
            && (layered ==> (
                (cmd.base_instance % SLOT_MOD) < max_slots
                && (cmd.base_instance / SLOT_MOD) < max_views
            ))
        ),
))]
pub const fn caster_validate_indirect_cmd(
    cmd: &CasterDrawCmd,
    max_indices: u32,
    max_slots: u32,
    layered: bool,
    max_views: u32,
) -> bool {
    if cmd.instance_count > 1 {
        return false;
    }
    let end: u64 = (cmd.first_index as u64) + (cmd.count as u64);
    if end > (max_indices as u64) {
        return false;
    }
    if layered {
        let slot = cmd.base_instance % SLOT_MOD;
        let view = cmd.base_instance / SLOT_MOD;
        slot < max_slots && view < max_views
    } else {
        cmd.base_instance < max_slots
    }
}

/// Per-level triangle tally index in `CasterGather` count buffer (`groups + 1 + level`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        0 <= groups && groups <= 1_000_000,
        0 <= level && level < 3,
    ensures
        r == groups + 1 + level,
        r > groups,
))]
pub const fn caster_gather_tri_word(groups: i32, level: i32) -> i32 {
    groups + 1 + level
}

/// Overflow-checked total uints for `draw_n` `CasterGather` source records (`draw_n * 11`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.is_some() ==> r.unwrap() as int == (draw_n as int) * (CASTER_SRC_UINTS as int),
        r.is_none() ==> (draw_n as int) * (CASTER_SRC_UINTS as int) > usize::MAX as int,
))]
pub const fn caster_gather_src_uints(draw_n: usize) -> Option<usize> {
    if draw_n > usize::MAX / CASTER_SRC_UINTS {
        None
    } else {
        Some(draw_n * CASTER_SRC_UINTS)
    }
}

/// Overflow-checked byte size for `cmd_count` `DrawElementsIndirectCommand` entries (`cmd_count * 20`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.is_some() ==> r.unwrap() as int == (cmd_count as int) * (CASTER_CMD_BYTES as int),
        r.is_none() ==> (cmd_count as int) * (CASTER_CMD_BYTES as int) > usize::MAX as int,
))]
pub const fn caster_gather_cmd_bytes(cmd_count: usize) -> Option<usize> {
    if cmd_count > usize::MAX / CASTER_CMD_BYTES {
        None
    } else {
        Some(cmd_count * CASTER_CMD_BYTES)
    }
}

/// Encode a `CasterPass` batch sort key (`CasterPass.Stage.cs:181-183`).
/// Exact bit layout:
/// - bits 61..62: `stage & 3` (0=Solid, 1=Mask, 2=Content, 3=ContentBlend)
/// - bits 58..60: `cut & 7`
/// - bits 42..57: `vao & 0xffff`
/// - bits 34..41: `prim & 0xff`
/// - bits 32..33: strictly zero (spare window pinned by `KeySafe`)
/// - bits 0..31:  `payload as u32`
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::nonlinear)]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(k =>
    ensures
        k >= 0,
        (k as u64) / KEY_STAGE_MUL == ((stage as u32) % 4) as u64,
        ((k as u64) / KEY_CUT_MUL) % 8 == ((cut as u32) % 8) as u64,
        ((k as u64) / KEY_VAO_MUL) % 65_536 == ((vao as u32) % 65_536) as u64,
        ((k as u64) / KEY_PRIM_MUL) % 256 == ((prim as u32) % 256) as u64,
        ((k as u64) / 4_294_967_296u64) % 4 == 0u64,
        (k as u64) % 4_294_967_296u64 == (payload as u32) as u64,
))]
pub const fn caster_batch_key(stage: i32, cut: i32, vao: i32, prim: i32, payload: i32) -> i64 {
    let s = ((stage as u32) % 4) as u64;
    let c = ((cut as u32) % 8) as u64;
    let v = ((vao as u32) % 65_536) as u64;
    let p = ((prim as u32) % 256) as u64;
    let pl = (payload as u32) as u64;
    let bits: u64 =
        s * KEY_STAGE_MUL + c * KEY_CUT_MUL + v * KEY_VAO_MUL + p * KEY_PRIM_MUL + pl;
    bits as i64
}

/// Decode the 2-bit stage field (`0..=3`) from a `caster_batch_key`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(s =>
    requires
        key >= 0,
    ensures
        0 <= s && s <= 3,
        s as u64 == (key as u64) / KEY_STAGE_MUL,
))]
pub const fn caster_stage_of_key(key: i64) -> i32 {
    ((key as u64) / KEY_STAGE_MUL) as i32
}

/// Fold a slice of queued layer indices into minimal ascending contiguous `[first, first + count)`
/// clear runs (`CasterPass.ClearRuns`). Sorts `layers` in-place (insertion sort; small `<= 384`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(runs =>
    requires
        old(layers).len() <= 1_000_000,
        old(layers).len() <= old(out_first).len(),
        old(layers).len() <= old(out_count).len(),
        forall|k: int| 0 <= k < old(layers).len() ==> (0 <= old(layers)@[k] && old(layers)@[k] < 1_000_000),
    ensures
        final(layers).len() == old(layers).len(),
        final(out_first).len() == old(out_first).len(),
        final(out_count).len() == old(out_count).len(),
        runs <= old(layers).len(),
        old(layers).len() == 0 ==> runs == 0,
        old(layers).len() > 0 ==> runs >= 1,
        forall|r: int| 0 <= r < runs as int ==> (
            final(out_first)@[r] >= 0
            && final(out_count)@[r] >= 1
            && final(out_first)@[r] + final(out_count)@[r] <= 1_000_000 + old(layers).len() as int
        ),
        forall|r: int| 1 <= r < runs as int ==>
            #[trigger] final(out_first)@[r] > final(out_first)@[r - 1] + final(out_count)@[r - 1],
))]
pub fn caster_clear_runs(
    layers: &mut [i32],
    out_first: &mut [i32],
    out_count: &mut [i32],
) -> usize {
    let n = layers.len();
    if n == 0 {
        return 0;
    }
    // Insertion sort ascending
    let mut i: usize = 1;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                1 <= i && i <= n,
                n == layers.len(),
                n == old(layers).len(),
                n <= 1_000_000,
                forall|a: int, b: int| 0 <= a < b < i as int ==> layers@[a] <= layers@[b],
                forall|k: int| 0 <= k < n as int ==> (0 <= layers@[k] && layers@[k] < 1_000_000),
            ]);
            verus_builtin::decreases(n - i);
        });
        let val = layers[i];
        let mut j: usize = i;
        while j > 0 && layers[j - 1] > val {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    j <= i && i < n,
                    n == layers.len(),
                    0 <= val && val < 1_000_000,
                    forall|k: int| 0 <= k < n as int ==> (0 <= layers@[k] && layers@[k] < 1_000_000),
                    forall|a: int, b: int| 0 <= a < b < j as int ==> layers@[a] <= layers@[b],
                    forall|a: int, b: int| (j as int) < a < b <= i as int ==> layers@[a] <= layers@[b],
                    forall|a: int, b: int| 0 <= a < j as int && (j as int) < b <= i as int ==> layers@[a] <= layers@[b],
                    forall|b: int| (j as int) < b <= i as int ==> val < layers@[b],
                ]);
                verus_builtin::decreases(j);
            });
            layers[j] = layers[j - 1];
            j = j - 1;
        }
        layers[j] = val;
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(forall|a: int, b: int| 0 <= a < b <= i as int ==> layers@[a] <= layers@[b]);
        }
        i = i + 1;
    }

    let mut runs: usize = 0;
    let mut run_first = layers[0];
    let mut run_count: i32 = 1;
    let mut k: usize = 1;
    while k < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                1 <= k && k <= n,
                n == layers.len(),
                n == old(layers).len(),
                n <= 1_000_000,
                n <= out_first.len(),
                n <= out_count.len(),
                out_first.len() == old(out_first).len(),
                out_count.len() == old(out_count).len(),
                runs < k,
                forall|a: int, b: int| 0 <= a < b < n as int ==> layers@[a] <= layers@[b],
                forall|m: int| 0 <= m < n as int ==> (0 <= layers@[m] && layers@[m] < 1_000_000),
                0 <= run_first && run_first < 1_000_000,
                1 <= run_count && run_count <= k as i32,
                run_first + run_count - 1 == layers@[k as int - 1],
                runs > 0 ==> run_first > out_first@[runs as int - 1] + out_count@[runs as int - 1],
                forall|r: int| 0 <= r < runs as int ==> (
                    out_first@[r] >= 0
                    && out_count@[r] >= 1
                    && out_first@[r] + out_count@[r] <= 1_000_000 + n as int
                ),
                forall|r: int| 1 <= r < runs as int ==>
                    #[trigger] out_first@[r] > out_first@[r - 1] + out_count@[r - 1],
            ]);
            verus_builtin::decreases(n - k);
        });
        let v = layers[k];
        let last = run_first + run_count - 1;
        if v == last {
            // duplicate layer in sorted input: absorb into current run
        } else if v == last + 1 {
            run_count = run_count + 1;
        } else {
            out_first[runs] = run_first;
            out_count[runs] = run_count;
            runs = runs + 1;
            run_first = v;
            run_count = 1;
        }
        k = k + 1;
    }
    out_first[runs] = run_first;
    out_count[runs] = run_count;
    runs + 1
}

// ===========================================================================
// 5. End-to-End Verus Formal Contract Proofs
// ===========================================================================

#[cfg(verus_keep_ghost)]
verus! {
    /// Proves cadence ladder parity (full, half-rate period 2, quarter-rate period 4) and
    /// never-starve static-cap holding (`StaticHoldMax = 8`).
    pub fn prove_caster_cadence_and_never_starve(
        rank: i32,
        dyn_full: i32,
        frame_seq: i32,
        slot: i32,
        static_cap: i32,
        static_baked: i32,
    )
        requires
            frame_seq <= i32::MAX - 4,
            frame_seq >= i32::MIN + 4,
    {
        // Full-rate ranks never hold on any frame.
        if rank < dyn_full {
            let f0 = caster_dyn_cadence_holds(rank, dyn_full, frame_seq, slot);
            let f1 = caster_dyn_cadence_holds(rank, dyn_full, frame_seq + 1, slot);
            assert(!f0 && !f1);
        } else if (rank as i64) < (dyn_full as i64) + (CASTER_DYN_HALF_RANKS as i64) {
            // Half-rate ranks: across any 2 consecutive frames, exactly one holds and one bakes.
            let h0 = caster_dyn_cadence_holds(rank, dyn_full, frame_seq, slot);
            let h1 = caster_dyn_cadence_holds(rank, dyn_full, frame_seq + 1, slot);
            assert(h0 != h1);
        } else {
            // Quarter-rate ranks: across any 4 consecutive frames, at least one bakes.
            let h0 = caster_dyn_cadence_holds(rank, dyn_full, frame_seq, slot);
            let h1 = caster_dyn_cadence_holds(rank, dyn_full, frame_seq + 1, slot);
            let h2 = caster_dyn_cadence_holds(rank, dyn_full, frame_seq + 2, slot);
            let h3 = caster_dyn_cadence_holds(rank, dyn_full, frame_seq + 3, slot);
            assert(!h0 || !h1 || !h2 || !h3);
        }

        // Static cap never starves past CASTER_STATIC_HOLD_MAX and never holds on re-key/blanket.
        let s_max = caster_static_cap_holds(static_cap, static_baked, true, false, false, CASTER_STATIC_HOLD_MAX);
        let s_key = caster_static_cap_holds(static_cap, static_baked, true, true, false, 0);
        let s_inv = caster_static_cap_holds(static_cap, static_baked, true, false, true, 0);
        let s_unb = caster_static_cap_holds(static_cap, static_baked, false, false, false, 0);
        assert(!s_max && !s_key && !s_inv && !s_unb);

        // ChargeBake priority: blanket > key > mover, always in 0..6.
        let w0 = caster_charge_bake_index(CASTER_WHY_SUN, true, true);
        let w1 = caster_charge_bake_index(CASTER_WHY_SUN, false, true);
        let w2 = caster_charge_bake_index(CASTER_WHY_SUN, false, false);
        let w3 = caster_charge_bake_index(CASTER_WHY_CUBE, true, false);
        let w4 = caster_charge_bake_index(CASTER_WHY_CUBE, false, true);
        let w5 = caster_charge_bake_index(CASTER_WHY_CUBE, false, false);
        assert(w0 == 0 && w1 == 1 && w2 == 2 && w3 == 3 && w4 == 4 && w5 == 5);
    }

    /// Proves combined-mode transition re-key safety: any visible transition between split and
    /// combined forces a slot re-key, while hidden slots never flap.
    pub fn prove_caster_combined_rekey_safety(
        split: bool,
        has_dyn: bool,
        page: i32,
        prev_combined: bool,
    ) {
        let vis = caster_combined_mode_transition(split, has_dyn, page, false, prev_combined);
        let hid = caster_combined_mode_transition(split, has_dyn, page, true, prev_combined);

        // Pool exhaustion with movers under split must fall back to combined.
        if split && has_dyn && page < 0 {
            assert(vis.combined == 1u8);
            if !prev_combined {
                assert(vis.force_rekey == 1u8);
            }
        }
        // Pool recovery (split + page >= 0) leaves combined and forces re-key so static page sheds movers.
        if split && page >= 0 && prev_combined {
            assert(vis.combined == 0u8);
            assert(vis.force_rekey == 1u8);
        }
        // Hidden slot keeps stored mode and never re-keys.
        assert(hid.force_rekey == 0u8);
        assert(hid.combined == (if prev_combined { 1u8 } else { 0u8 }));
    }

    /// Proves `caster_batch_key` round-trip, zero spare bits, and strict stage ordering.
    pub fn prove_caster_batch_key_roundtrip(cut: i32, vao: i32, prim: i32, payload: i32) {
        let k0 = caster_batch_key(0, cut, vao, prim, payload);
        let k1 = caster_batch_key(1, cut, vao, prim, payload);
        let k2 = caster_batch_key(2, cut, vao, prim, payload);
        let k3 = caster_batch_key(3, cut, vao, prim, payload);
        let s0 = caster_stage_of_key(k0);
        let s1 = caster_stage_of_key(k1);
        let s2 = caster_stage_of_key(k2);
        let s3 = caster_stage_of_key(k3);
        assert(s0 == 0 && s1 == 1 && s2 == 2 && s3 == 3);
        assert(k0 < k1 && k1 < k2 && k2 < k3);
    }

    /// Proves `caster_validate_indirect_cmd` rejects wraparound index ranges and OOB slot/view indices.
    pub fn prove_caster_indirect_cmd_bounds(
        first_index: u32,
        count: u32,
        max_indices: u32,
        slot: u32,
        view: u32,
        max_slots: u32,
        max_views: u32,
    )
        requires
            slot < SLOT_MOD,
            view < 4096u32,
    {
        let packed = slot + view * SLOT_MOD;
        let cmd = CasterDrawCmd {
            count,
            instance_count: 1,
            first_index,
            base_vertex: 0,
            base_instance: packed,
        };
        let ok = caster_validate_indirect_cmd(&cmd, max_indices, max_slots, true, max_views);
        if ok {
            assert((first_index as int) + (count as int) <= (max_indices as int));
            assert(slot < max_slots);
            assert(view < max_views);
        }
    }
}

// ===========================================================================
// 6. NaN/Inf-Safe Floating-Point Geometry (`verifier::external`)
// ===========================================================================

/// Directional-cascade staleness volume test (`CasterPass.InFit`).
/// Non-finite inputs return `true` (err toward stale rather than freezing a shadow).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn caster_in_fit(
    dx: f32,
    dy: f32,
    dz: f32,
    r: f32,
    dir: [f32; 3],
    reach: f32,
    along: f32,
) -> bool {
    if !dx.is_finite()
        || !dy.is_finite()
        || !dz.is_finite()
        || !r.is_finite()
        || !dir[0].is_finite()
        || !dir[1].is_finite()
        || !dir[2].is_finite()
        || !reach.is_finite()
        || !along.is_finite()
    {
        return true;
    }
    let rr = max_f32(r, 0.0);
    let t = dx * dir[0] + dy * dir[1] + dz * dir[2];
    let px = dx - t * dir[0];
    let py = dy - t * dir[1];
    let pz = dz - t * dir[2];
    let bound = reach + rr;
    px * px + py * py + pz * pz <= bound * bound && abs_f32(t) <= along + rr
}

/// Conservative 90-degree cube-face cone cull (`CasterPass.FaceCulls`).
/// Uses `CASTER_FACE_CONE_SLOPE = 1.4143` (just above `sqrt(2)`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn caster_face_culls(d_sq: f32, t: f32, r: f32) -> bool {
    if !d_sq.is_finite() || !t.is_finite() || !r.is_finite() || r < 0.0 || d_sq < 0.0 {
        return true;
    }
    if t < -r {
        return true;
    }
    let lim = t * CASTER_FACE_CONE_SLOPE + 2.0 * r;
    lim < 0.0 || (d_sq - t * t) > lim * lim
}

/// Conservative 90-degree cube-face event cull matching `CasterPass.EventFaceCulls`:
/// combines the apex cone test with the 4-plane side test (2x outward margin over GPU `cx_recvcull.glsl`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn caster_event_face_culls(d_sq: f32, t: f32, r: f32, major: f32) -> bool {
    caster_face_culls(d_sq, t, r)
        || (t > 0.0 && major > t + CASTER_FACE_CONE_SLOPE * r + 0.002 + 0.00002 * major)
}

/// 6-bit face mask of a cube at `pos` with reach `far` overlapped by sphere `(cx, cy, cz, r)`
/// (`CasterPass.FacesOf`). Returns `0..=CASTER_ALL_FACES` (0 on non-finite or out-of-reach).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn caster_faces_of(pos: [f32; 3], far: f32, cx: f32, cy: f32, cz: f32, r: f32) -> i32 {
    if !pos[0].is_finite()
        || !pos[1].is_finite()
        || !pos[2].is_finite()
        || !far.is_finite()
        || !cx.is_finite()
        || !cy.is_finite()
        || !cz.is_finite()
        || !r.is_finite()
        || far < 0.0
        || r < 0.0
    {
        return 0;
    }
    let dx = cx - pos[0];
    let dy = cy - pos[1];
    let dz = cz - pos[2];
    let dd = dx * dx + dy * dy + dz * dz;
    let mr = far + r;
    if dd > mr * mr {
        return 0;
    }
    let major = abs_f32(dx).max(abs_f32(dy)).max(abs_f32(dz));
    let mut m: i32 = 0;
    if !caster_event_face_culls(dd, dx, r, major) {
        m |= 1;
    }
    if !caster_event_face_culls(dd, -dx, r, major) {
        m |= 2;
    }
    if !caster_event_face_culls(dd, dy, r, major) {
        m |= 4;
    }
    if !caster_event_face_culls(dd, -dy, r, major) {
        m |= 8;
    }
    if !caster_event_face_culls(dd, dz, r, major) {
        m |= 16;
    }
    if !caster_event_face_culls(dd, -dz, r, major) {
        m |= 32;
    }
    m & CASTER_ALL_FACES
}

/// NaN-safe cube static key-change predicate (`CasterPass.CubeKeyChanged`).
/// Fixes C# bug where NaN `pos`/`far`/`key_far` compared false and silently froze a stale cube.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn caster_cube_key_changed(
    baked: bool,
    key_id: usize,
    key_pos: [f32; 3],
    key_far: f32,
    id: usize,
    pos: [f32; 3],
    far: f32,
) -> bool {
    if !baked || key_id != id {
        return true;
    }
    if !key_pos[0].is_finite()
        || !key_pos[1].is_finite()
        || !key_pos[2].is_finite()
        || !key_far.is_finite()
        || !pos[0].is_finite()
        || !pos[1].is_finite()
        || !pos[2].is_finite()
        || !far.is_finite()
    {
        return true;
    }
    if far > key_far || far < key_far * CASTER_CUBE_FAR_SHRINK {
        return true;
    }
    let dx = key_pos[0] - pos[0];
    let dy = key_pos[1] - pos[1];
    let dz = key_pos[2] - pos[2];
    dx * dx + dy * dy + dz * dz > CASTER_ROAM_EPSILON * CASTER_ROAM_EPSILON
}

/// Far plane for baking a static cube with growth headroom & shrink hysteresis (`CasterPass.CubeBakeFar`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn caster_cube_bake_far(
    baked: bool,
    key_id: usize,
    key_far: f32,
    id: usize,
    far: f32,
) -> f32 {
    let safe_far = if far.is_finite() && far > 0.0 { far } else { 0.0 };
    if !baked || key_id != id || !key_far.is_finite() || key_far <= 0.0 {
        return safe_far;
    }
    if safe_far > key_far {
        safe_far * CASTER_CUBE_FAR_GROW_PAD
    } else if safe_far < key_far * CASTER_CUBE_FAR_SHRINK {
        safe_far
    } else {
        key_far
    }
}

/// Near plane of a light's dynamic page (`CasterPass.CubeDynNear`). `static_near` keeps the lamp round a flame out of the
/// still cube. What moves is no part of a lamp that stands by itself, so its page records from `CASTER_CUBE_NEAR` on; the
/// page of a light that moves or is carried (`held`) has its own holder in it and keeps `static_near`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn caster_dyn_page_near(static_near: f32, held: bool) -> f32 {
    if held && static_near.is_finite() && static_near > CASTER_CUBE_NEAR {
        static_near
    } else {
        CASTER_CUBE_NEAR
    }
}

/// Dynamic-page hot-path sphere slack (`CasterPass.HotPad`), guarded against `cube_dyn_size <= 0`
/// and negative/NaN distance.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn caster_hot_pad(d: f32, cube_dyn_size: i32) -> f32 {
    let safe_d = if d.is_finite() && d > 0.0 { d } else { 0.0 };
    let size = if cube_dyn_size > 0 {
        cube_dyn_size as f32
    } else {
        256.0
    };
    CASTER_HOT_PAD_M + (2.0 * CASTER_HOT_PAD_TEXELS / size) * safe_d
}

/// Bitmask test for whether cube face `face` (`0..6`) is set in `mask`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(set =>
    ensures
        (face < 0 || face >= CASTER_CUBE_FACES) ==> !set,
))]
pub const fn caster_face_bit_set(mask: i32, face: i32) -> bool {
    if face < 0 || face >= CASTER_CUBE_FACES {
        return false;
    }
    (((mask as u32) >> (face as u32)) & 1u32) != 0
}
