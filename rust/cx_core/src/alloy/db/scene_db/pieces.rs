//! Verus-verified record/slot range admission, `DbList` / `DbScene` / `DbFeed` / `SceneFeed` rules, and
//! `ContentTable` / `ContentRows` lane packing (`managed/Alloy/Db/SceneDb.cs`,
//! `DbScene.cs`, `DbFeed.cs`, `DbFeed.Records.cs`, `SceneFeed.cs`,
//! `ContentTable.cs`, `ContentRows.cs`).

use crate::math::sqrt_f32;

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

#[cfg(verus_keep_ghost)]
use super::types::spec_ceil_div_pos;
use super::types::{
    ContentLaneAddr, ContentSnapLayout, DbListMovePlan, PartRangeClamped, SceneLightAttenOut,
    SceneLightOwnerSlot, CONTENT_BLOCK_HEADER_BYTES, CONTENT_LANES, CONTENT_LANES_PER_MASK,
    CONTENT_MAX_ROWS, CONTENT_POOL_ENTRY_BYTES, CONTENT_ROW_BYTES, DIRTY_CREATED, DIRTY_DEFORM,
    DIRTY_MATERIAL, DIRTY_NONE, DIRTY_TEXTURE, DIRTY_TREE, DIRTY_XFORM, PARAM_KIND_BOOL,
    PARAM_KIND_FLOAT, PARAM_KIND_INT, PARAM_KIND_VEC4, SCENE_LIGHT_POINT_ATTEN,
    SCENE_LIGHT_POINT_RANGE, SCENE_LIGHT_ZERO_DIST,
};

// ===========================================================================
// 1. SceneDb / DbList / DbScene / DbFeed / SceneFeed Rules (Verus-verified)
// ===========================================================================

/// Overflow-safe clamping of an object's `[first, first + count)` part range to `[0, max_parts]`.
/// Fixes unchecked `first + count` overflow and negative-index OOB in `DbFeed`, `HitFeed`, `PartTree`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.bad == 0 || r.bad == 1,
        r.first >= 0,
        r.count >= 0,
        max_parts <= 0 ==> (r.first == 0 && r.count == 0),
        max_parts > 0 ==> (
            r.first <= max_parts
                && (r.first as int) + (r.count as int) <= max_parts as int
        ),
        (max_parts > 0 && 0 <= first && first < max_parts && count >= 0
            && (first as int) + (count as int) > max_parts as int) ==> (
                r.bad == 1 && r.first == first && r.count == max_parts - first
            ),
        (max_parts > 0 && 0 <= first && count >= 0
            && (first as int) + (count as int) <= max_parts as int) ==> (
                r.bad == 0 && r.first == first && r.count == count
            ),
))]
pub const fn clamp_part_range(first: i32, count: i32, max_parts: i32) -> PartRangeClamped {
    if max_parts <= 0 {
        let bad = if first != 0 || count != 0 { 1 } else { 0 };
        return PartRangeClamped {
            first: 0,
            count: 0,
            bad,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
        };
    }
    let end = (first as i64) + (count as i64);
    if first < 0 || count < 0 || end > (max_parts as i64) {
        if first < 0 || first >= max_parts {
            return PartRangeClamped {
                first: 0,
                count: 0,
                bad: 1,
                _pad0: 0,
                _pad1: 0,
                _pad2: 0,
            };
        }
        let avail = max_parts - first;
        let c = if count < 0 {
            0
        } else if count > avail {
            avail
        } else {
            count
        };
        return PartRangeClamped {
            first,
            count: c,
            bad: 1,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
        };
    }
    PartRangeClamped {
        first,
        count,
        bad: 0,
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
    }
}

/// Bounds check for `DbList.RemoveAt(at)` (fixes unchecked negative / OOB `RemoveAt` corrupting `Count`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        ok == (count > 0 && 0 <= at && at < count),
))]
pub const fn db_list_remove_in_bounds(at: i32, count: i32) -> bool {
    count > 0 && at >= 0 && at < count
}

/// Validate and normalize `(at, to)` for `DbList.MoveTo` (`managed/Alloy/Db/SceneDb.cs`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.valid == 0 || r.valid == 1,
        r.valid == 1 ==> (count > 0 && 0 <= r.from && r.from < count && 0 <= r.to && r.to < count),
        r.valid == 0 ==> (r.from == 0 && r.to == 0),
))]
pub const fn db_list_move_plan(at: i32, to: i32, count: i32) -> DbListMovePlan {
    if count <= 0 || at < 0 || at >= count {
        return DbListMovePlan {
            from: 0,
            to: 0,
            valid: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
        };
    }
    let adjusted = if to > at { to - 1 } else { to };
    let last = count - 1;
    let clamped = if adjusted < 0 {
        0
    } else if adjusted > last {
        last
    } else {
        adjusted
    };
    DbListMovePlan {
        from: at,
        to: clamped,
        valid: 1,
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
    }
}

/// Compute the prefix length for `DbScene.UniqueName` so `prefix + suffix` always fits in `max_len`.
/// Fixes infinite loop in C# `DbScene.UniqueName` when `name.Length >= 63` (where `Clip(name + k)`
/// discarded `k` and looped forever!).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(prefix_len =>
    ensures
        prefix_len <= base_len,
        prefix_len <= max_len,
        suffix_len <= max_len ==> prefix_len + suffix_len <= max_len,
        suffix_len > max_len ==> prefix_len == 0,
))]
pub const fn scene_unique_name_prefix_len(
    base_len: usize,
    suffix_len: usize,
    max_len: usize,
) -> usize {
    if suffix_len >= max_len {
        return 0;
    }
    let avail = max_len - suffix_len;
    if base_len <= avail {
        base_len
    } else {
        avail
    }
}

/// Dirty mask fanned from an object down to its parts (`DbFeed.FoldObjects`).
/// Never passes `DIRTY_VISIBLE` or `DIRTY_ANIM`; omits `DIRTY_XFORM` for static objects.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(pass =>
    ensures
        (pass & super::types::DIRTY_VISIBLE) == 0u32,
        (pass & super::types::DIRTY_ANIM) == 0u32,
        is_static ==> (pass & DIRTY_XFORM) == 0u32,
))]
pub fn feed_object_pass_mask(dirty: u32, is_static: bool) -> u32 {
    let base = DIRTY_CREATED | DIRTY_MATERIAL | DIRTY_TEXTURE | DIRTY_TREE;
    let mask = if is_static { base } else { base | DIRTY_XFORM };
    let pass = dirty & mask;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(
            (pass & super::types::DIRTY_VISIBLE) == 0u32
                && (pass & super::types::DIRTY_ANIM) == 0u32
                && (is_static ==> (pass & DIRTY_XFORM) == 0u32)
        ) by (bit_vector)
            requires
                base == (DIRTY_CREATED | DIRTY_MATERIAL | DIRTY_TEXTURE | DIRTY_TREE),
                mask == (if is_static { base } else { base | DIRTY_XFORM }),
                pass == (dirty & mask);
    }
    pass
}

/// Whether `DbFeed.FoldParts` may skip restaging a part carrying only `Dirty.Deform`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(skip =>
    ensures
        skip == ((dirty & !DIRTY_DEFORM) == DIRTY_NONE && recipe >= 0 && slot >= 0 && !retrying),
))]
pub const fn feed_part_deform_skip(dirty: u32, recipe: i32, slot: i32, retrying: bool) -> bool {
    (dirty & !DIRTY_DEFORM) == DIRTY_NONE && recipe >= 0 && slot >= 0 && !retrying
}

/// Whether `DbFeed.RequestView` / `RenderSnapshot.RequestView` admits another view this frame.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        ok == (view_count < max_views),
))]
pub const fn feed_view_admit(view_count: usize, max_views: usize) -> bool {
    view_count < max_views
}

/// Whether `DbFeed.Retry` can enqueue a part onto the retry list without overflowing `max_retry`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        ok == (!already_retrying && retry_count < max_retry),
))]
pub const fn feed_retry_can_push(
    retry_count: usize,
    max_retry: usize,
    already_retrying: bool,
) -> bool {
    !already_retrying && retry_count < max_retry
}

/// Decode `FrameInputs.AreaLightId` raw `IntPtr` into part (`kind == 1`) or light (`kind == 2`) slot.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        0 < max_parts && max_parts <= i32::MAX as i64,
        0 < max_lights && max_lights <= i32::MAX as i64,
        max_parts <= i64::MAX - max_lights - 1,
    ensures
        r.kind <= 2u8,
        r.kind == 1u8 ==> (0 <= r.index && (r.index as i64) < max_parts),
        r.kind == 2u8 ==> (0 <= r.index && (r.index as i64) < max_lights),
        r.kind == 0u8 ==> r.index == -1,
))]
pub const fn scene_light_owner_slot(
    raw_id: i64,
    max_parts: i64,
    max_lights: i64,
) -> SceneLightOwnerSlot {
    if raw_id >= 1 && raw_id <= max_parts {
        return SceneLightOwnerSlot {
            kind: 1,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
            index: (raw_id - 1) as i32,
        };
    }
    if raw_id > max_parts {
        let lit = raw_id - (max_parts + 1);
        if lit >= 0 && lit < max_lights {
            return SceneLightOwnerSlot {
                kind: 2,
                _pad0: 0,
                _pad1: 0,
                _pad2: 0,
                index: lit as i32,
            };
        }
    }
    SceneLightOwnerSlot {
        kind: 0,
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
        index: -1,
    }
}

// ===========================================================================
// 2. ContentTable & ContentRows Lane Packing (Verus-verified)
// ===========================================================================

/// Pool entries required for a row with `lanes` parameters: `ceil(lanes / 128)` mask entries + `lanes`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(span =>
    ensures
        lanes <= 0 ==> span == 0,
        lanes > 0 && lanes <= CONTENT_LANES ==> (
            span == spec_ceil_div_pos(lanes as int, CONTENT_LANES_PER_MASK as int) + lanes as int
                && span > lanes
                && span <= CONTENT_LANES + 8
        ),
        lanes > CONTENT_LANES ==> span == 1032,
))]
pub const fn content_span_of(lanes: i32) -> i32 {
    if lanes <= 0 {
        return 0;
    }
    let n = if lanes > CONTENT_LANES {
        CONTENT_LANES
    } else {
        lanes
    };
    let masks = (n + CONTENT_LANES_PER_MASK - 1) / CONTENT_LANES_PER_MASK;
    masks + n
}

/// Bounds-checked mask word, bit, and pool lane address for `ContentTable.LaneAt`.
/// Fixes unchecked pool indexing in `ContentTable.LaneAt(row, lane)` when `CpAt`/`CpLanes` exceed `pool_len`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.valid == 0 || r.valid == 1,
        (0 <= lane && (lane as u32) < cp_n && lane < CONTENT_LANES
            && (cp_at as usize) <= pool_len
            && ((((lane as u32) / (CONTENT_LANES_PER_MASK as u32)) as usize) < pool_len - (cp_at as usize))
            && (cp_lanes as usize) <= pool_len
            && ((lane as usize) < pool_len - (cp_lanes as usize))) ==> r.valid == 1,
        r.valid == 1 ==> (
            lane >= 0
                && (lane as u32) < cp_n
                && r.mask_entry < pool_len
                && r.mask_word < 4
                && r.lane_entry < pool_len
                && r.mask_bit != 0u32
        ),
        r.valid == 0 ==> (r.mask_entry == 0 && r.mask_word == 0 && r.lane_entry == 0 && r.mask_bit == 0u32),
))]
pub fn content_lane_addr(
    lane: i32,
    cp_n: u32,
    cp_at: u32,
    cp_lanes: u32,
    pool_len: usize,
) -> ContentLaneAddr {
    if lane < 0 || (lane as u32) >= cp_n || lane >= CONTENT_LANES {
        return ContentLaneAddr {
            mask_entry: 0,
            mask_word: 0,
            lane_entry: 0,
            mask_bit: 0,
            valid: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
        };
    }
    let lane_u = lane as u32;
    let mask_off = (lane_u / (CONTENT_LANES_PER_MASK as u32)) as usize;
    let word_u = (lane_u / 32u32) & 3u32;
    let bit_shift = lane_u & 31u32;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(word_u < 4u32 && bit_shift < 32u32 && (1u32 << bit_shift) != 0u32) by (bit_vector)
            requires
                word_u == ((lane_u / 32u32) & 3u32),
                bit_shift == (lane_u & 31u32);
    }
    let mask_bit = 1u32 << bit_shift;
    let cp_at_u = cp_at as usize;
    let cp_lanes_u = cp_lanes as usize;
    let lane_us = lane_u as usize;
    if cp_at_u > pool_len
        || mask_off >= pool_len - cp_at_u
        || cp_lanes_u > pool_len
        || lane_us >= pool_len - cp_lanes_u
    {
        return ContentLaneAddr {
            mask_entry: 0,
            mask_word: 0,
            lane_entry: 0,
            mask_bit: 0,
            valid: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
        };
    }
    ContentLaneAddr {
        mask_entry: cp_at_u + mask_off,
        mask_word: word_u as usize,
        lane_entry: cp_lanes_u + lane_us,
        mask_bit,
        valid: 1,
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
    }
}

/// Overflow-safe 64-row-aligned capacity growth (`ContentTable.GrowRowsLocked`).
/// Fixes `(target + 63) & ~63` signed overflow in C#.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(cap =>
    requires
        max_rows <= CONTENT_MAX_ROWS,
        max_rows % 64 == 0,
        cur_len <= max_rows,
    ensures
        cap >= cur_len,
        cap <= max_rows,
        cap % 64 == 0 || cap == cur_len,
))]
pub const fn content_grow_rows_cap(cur_len: usize, target: usize, max_rows: usize) -> usize {
    if target <= cur_len {
        return cur_len;
    }
    let clamped = if target > max_rows { max_rows } else { target };
    let rem = clamped % 64;
    let aligned = if rem == 0 {
        clamped
    } else if clamped <= max_rows - (64 - rem) {
        clamped + (64 - rem)
    } else {
        max_rows
    };
    if aligned < cur_len { cur_len } else { aligned }
}

/// Overflow-checked byte layout for `ContentTable.Snapshot`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.ok == 0 || r.ok == 1,
        r.ok == 1 ==> (
            r.row_count == row_count
                && r.pool_entries >= 1
                && r.total_bytes == CONTENT_BLOCK_HEADER_BYTES
                    + r.row_count * CONTENT_ROW_BYTES
                    + r.pool_entries * CONTENT_POOL_ENTRY_BYTES
                && r.total_bytes <= i32::MAX as usize
        ),
))]
pub const fn content_snapshot_layout(row_count: usize, pool_top: usize) -> ContentSnapLayout {
    let pool = if pool_top == 0 { 1 } else { pool_top };
    if row_count > CONTENT_MAX_ROWS || pool > super::types::CONTENT_MAX_POOL {
        return ContentSnapLayout {
            row_count: 0,
            pool_entries: 0,
            total_bytes: 0,
            ok: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
            _pad3: 0,
            _pad4: 0,
            _pad5: 0,
            _pad6: 0,
        };
    }
    let total = CONTENT_BLOCK_HEADER_BYTES
        + row_count * CONTENT_ROW_BYTES
        + pool * CONTENT_POOL_ENTRY_BYTES;
    if total > i32::MAX as usize {
        return ContentSnapLayout {
            row_count: 0,
            pool_entries: 0,
            total_bytes: 0,
            ok: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
            _pad3: 0,
            _pad4: 0,
            _pad5: 0,
            _pad6: 0,
        };
    }
    ContentSnapLayout {
        row_count,
        pool_entries: pool,
        total_bytes: total,
        ok: 1,
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
        _pad3: 0,
        _pad4: 0,
        _pad5: 0,
        _pad6: 0,
    }
}

/// Eviction pressure predicate (`ContentTable.Short(share)`), overflow-safe on all `i32` inputs.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(short =>
    ensures
        share <= 0 ==> !short,
))]
pub const fn content_short_pressure(
    used: i32,
    limit: i32,
    pool_top: i32,
    max_pool: i32,
    share: i32,
) -> bool {
    if share <= 0 {
        return false;
    }
    let lim = if limit < 0 { 0i64 } else { limit as i64 };
    let u = if used < 0 { 0i64 } else { used as i64 };
    let mp = if max_pool < 0 { 0i64 } else { max_pool as i64 };
    let pt = if pool_top < 0 { 0i64 } else { pool_top as i64 };
    let sh = share as i64;
    let row_thresh = if lim / sh > 1 { lim / sh } else { 1 };
    let pool_thresh = if mp / sh > 1 { mp / sh } else { 1 };
    (lim - u) < row_thresh || (mp - pt) < pool_thresh
}

/// Exact uniform-type admission rule (`ContentRows.Fits`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(fits =>
    ensures
        count < 1 ==> !fits,
        is_int && count >= 1 ==> fits == (kind == PARAM_KIND_INT || kind == PARAM_KIND_BOOL),
        !is_int && count == 1 ==> fits == (kind == PARAM_KIND_FLOAT || kind == PARAM_KIND_BOOL),
        !is_int && count > 1 ==> fits == (kind == PARAM_KIND_VEC4),
))]
pub const fn content_param_fits(kind: u8, is_int: bool, count: i32) -> bool {
    if count < 1 {
        return false;
    }
    if is_int {
        kind == PARAM_KIND_INT || kind == PARAM_KIND_BOOL
    } else if count == 1 {
        kind == PARAM_KIND_FLOAT || kind == PARAM_KIND_BOOL
    } else {
        kind == PARAM_KIND_VEC4
    }
}

// ===========================================================================
// Verus End-to-End Formal Contract Proofs
// ===========================================================================

#[cfg(verus_keep_ghost)]
verus! {
    /// Proves `content_span_of`, `content_lane_addr`, `clamp_part_range`, and
    /// `scene_unique_name_prefix_len` satisfy all bounds invariants.
    pub fn prove_content_lane_and_range_bounds() {
        let s0 = content_span_of(0);
        let s1 = content_span_of(1);
        let s128 = content_span_of(128);
        let s129 = content_span_of(129);
        let s1024 = content_span_of(1024);
        assert(s0 == 0 && s1 == 2 && s128 == 129 && s129 == 131 && s1024 == 1032);

        let addr = content_lane_addr(130, 131, 10, 12, 200);
        assert(addr.valid == 1u8);
        assert(addr.mask_entry < 200);
        assert(addr.mask_word < 4);
        assert(addr.lane_entry < 200);
        assert(addr.mask_bit != 0u32);

        let r = clamp_part_range(100, 50, 120);
        assert(r.bad == 1u8 && r.first == 100 && r.count == 20);

        let pref = scene_unique_name_prefix_len(63, 2, 63);
        assert(pref + 2 <= 63);
    }
}

// ===========================================================================
// NaN/Inf-Safe Float Helpers (`verifier::external`)
// ===========================================================================

/// NaN/negative-range-safe per-light linear attenuation (`SceneFeed.LightingAt`).
/// Fixes C# bug where `r < 0` gave positive `1 - d / r > 1` and NaN coords poisoned the sum.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn scene_light_atten(dx: f32, dy: f32, dz: f32, range: f32) -> SceneLightAttenOut {
    if !dx.is_finite() || !dy.is_finite() || !dz.is_finite() || !range.is_finite() || range < 0.0 {
        return SceneLightAttenOut {
            admit: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
            atten: 0.0,
        };
    }
    let dsq = (dx as f64) * (dx as f64) + (dy as f64) * (dy as f64) + (dz as f64) * (dz as f64);
    let d = if dsq <= 0.0 {
        0.0f32
    } else if dsq.is_finite() {
        sqrt_f32(dsq as f32)
    } else {
        return SceneLightAttenOut {
            admit: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
            atten: 0.0,
        };
    };
    let a = if d == 0.0 {
        if range > 0.0 {
            1.0 - SCENE_LIGHT_ZERO_DIST / range
        } else {
            SCENE_LIGHT_POINT_ATTEN
        }
    } else {
        let eff_r = if range > 0.0 { range } else { SCENE_LIGHT_POINT_RANGE };
        1.0 - d / eff_r
    };
    if !a.is_finite() || a < 0.0 {
        SceneLightAttenOut {
            admit: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
            atten: 0.0,
        }
    } else {
        SceneLightAttenOut {
            admit: 1,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
            atten: a,
        }
    }
}
