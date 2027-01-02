//! Verus-verified `DrawRecordBlock` (`CxDraw`, 72 floats / 288 bytes std430),
//! `PassBlock` (`CxPass`, 6000 bytes std140), `ParamRow` (`Ext2.Y` bit packing),
//! `RecordUploads` telemetry state machine, and dirty-record upload span planning.

use crate::alloy::db::kind;
use crate::math::{abs_f32, round_ties_even_f32};

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

use super::cut_census::{sat_add_i32, sat_add_i64};
use super::keys::pow_pos_f32;
use super::types::{
    AMB_FLOAT, DIF_FLOAT, DRAW_BYTES, DRAW_FLOATS, DRAW_STD430_ALIGN, DirtySpanPod, DrawRecordPod,
    EMI_FLOAT, EXT_FLOAT, EXT2_EXACT_F32_MAX, EXT2_FOOTPRINTS_MOD, EXT2_ORM_BIT, EXT2_UPPER_MUL,
    FEAT_FLOAT, FEAT_W_SHEET_BIT, FEAT_W_SNOW_STEP, FEAT_W_UVS_BIT, FOOTPRINT_DIRT, FOOTPRINT_MAX, FOOTPRINT_MUD, FOOTPRINT_OFF,
    FOOTPRINT_ON, FOOTPRINT_SAND, FOOTPRINT_SNOW, MODEL_FLOAT, NO_SNOW_BIT, NO_WET_BIT,
    PARAM_CUSTOM_SPECULAR_COLOR, PARAM_CX_CLEARCOAT, PARAM_CX_CLEARCOAT_ROUGHNESS,
    PARAM_CX_EMISSIVE_STRENGTH, PARAM_CX_FOOTPRINTS, PARAM_CX_METALLIC, PARAM_CX_ORM,
    PARAM_CX_RAIN_WETNESS, PARAM_CX_ROUGHNESS, PARAM_CX_SHEEN_COLOR, PARAM_CX_SHEEN_ROUGHNESS,
    PARAM_CX_SNOW_COVER, PARAM_KIND_FIRST, PARAM_METALLICNESS, PARAM_ROUGHNESS, PARAM_SPECULARITY, PASS_BYTES,
    PASS_MAX_CASCADES, PASS_MAX_CUBES, PB_AMB_WRAP, PB_AMBIENT, PB_ATTEN, PB_BORDER_BOX, PB_BORDER_COLOR,
    PB_BOUNCE, PB_BOUNDS, PB_DAY_DIM, PB_DIFFUSE, PB_DIR, PB_DYN_NEAR, PB_DYN_PAGE, PB_FADE, PB_FALLOFF, PB_FULL_MODEL,
    PB_GRID, PB_HOT, PB_LIGHT, PB_LIGHT_FLOOR, PB_LOCAL_FLOOR, PB_LOCAL_PCSS, PB_LOCAL_PLANE,
    PB_LOCAL_SOFT, PB_PROBE_GAIN, PB_PROBE_MIPS, PB_REACH, PB_RELEVANCE, PB_SCENE_ENV,
    PB_SEARCH_TAPS, PB_SH_BUDGET, PB_SHADE, PB_SHADE_MAP, PB_SHADE_SLOPE, PB_SSS, PB_SUN_BIAS, PB_SUN_CASCADES, PB_SUN_DYN, PB_SUN_FOCUS,
    PB_SUN_PENUM, PB_SUN_RADIUS, PB_SUN_TEXEL, PB_SUN_VP, PB_TILE, PB_WRAP, PB_WRAP_N, PB_Z,
    PBR_FLOAT, PREV_FLOAT, ParamRowPod, PassBlockFillIn, RECORD_WHOLE_COUNT, RECORD_WHOLE_GREW,
    RECORD_WHOLE_NONE, REVEAL_FLOAT, ROT_FLOAT, RecordFrameStatePod, RecordUploadTrackerPod,
    SHADE_SIDE, SHADE_TEXELS, SNOW_LESS_MAX, SNOW_LESS_SHIFT, SPC_FLOAT, UploadPlanOut, Vec3Pod, Vec4Pod,
};

#[cfg(verus_keep_ghost)]
use super::types::FOOTPRINT_AUTO;

/// Maximum record table capacity checked by `draw_record_slot_offset_bytes` and dirty-span coalescing.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_RECORD_CAP_CHECKED: i32 = 1_000_000;

// ===========================================================================
// 1. DrawRecordBlock & PassBlock Layout Contracts (Verus-Verified)
// ===========================================================================

/// Verifies `CxDraw` (`DrawRecordBlock`) 72-float / 288-byte std430 partition invariants:
/// exact stride, 16-byte alignment, contiguous non-overlapping regions, and `RevealFloat` inside `Ext`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        ok,
        DRAW_FLOATS == 72,
        DRAW_BYTES == 288,
        DRAW_BYTES % DRAW_STD430_ALIGN == 0,
        PREV_FLOAT == 44,
        EXT_FLOAT == 60,
        REVEAL_FLOAT == 71,
        MODEL_FLOAT + 16 == ROT_FLOAT,
        FEAT_FLOAT + 4 == PREV_FLOAT,
        PREV_FLOAT + 16 == EXT_FLOAT,
        EXT_FLOAT + 12 == DRAW_FLOATS,
        EXT_FLOAT <= REVEAL_FLOAT && REVEAL_FLOAT < DRAW_FLOATS,
))]
pub const fn draw_record_layout_valid() -> bool {
    DRAW_FLOATS == 72
        && DRAW_BYTES == DRAW_FLOATS * 4
        && (DRAW_BYTES % DRAW_STD430_ALIGN) == 0
        && MODEL_FLOAT == 0
        && ROT_FLOAT == MODEL_FLOAT + 16
        && AMB_FLOAT == ROT_FLOAT + 4
        && DIF_FLOAT == AMB_FLOAT + 4
        && EMI_FLOAT == DIF_FLOAT + 4
        && PBR_FLOAT == EMI_FLOAT + 4
        && SPC_FLOAT == PBR_FLOAT + 4
        && FEAT_FLOAT == SPC_FLOAT + 4
        && PREV_FLOAT == FEAT_FLOAT + 4
        && EXT_FLOAT == PREV_FLOAT + 16
        && EXT_FLOAT + 12 == DRAW_FLOATS
        && REVEAL_FLOAT == EXT_FLOAT + 11
}

/// Checked byte offset for record `slot` inside a `cap`-record SSBO (`slot * 288`), or `-1` if OOB.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::nonlinear)]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(off =>
    ensures
        (slot < 0 || cap <= 0 || cap > MAX_RECORD_CAP_CHECKED || slot >= cap) ==> off == -1,
        (0 <= slot && slot < cap && cap <= MAX_RECORD_CAP_CHECKED) ==> (
            off == (slot as i64) * (DRAW_BYTES as i64)
            && 0 <= off
            && off + (DRAW_BYTES as i64) <= (cap as i64) * (DRAW_BYTES as i64)
        ),
))]
pub const fn draw_record_slot_offset_bytes(slot: i32, cap: i32) -> i64 {
    if slot < 0 || cap <= 0 || cap > MAX_RECORD_CAP_CHECKED || slot >= cap {
        return -1;
    }
    (slot as i64) * (DRAW_BYTES as i64)
}

/// Encode `(dangly, uv_sets)` into integer `FeatW` (`DrawRecordBlock.EncodeFeatW`):
/// `(false, false) => 0`, `(false, true) => 2`, `(true, false) => -1`, `(true, true) => -3`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(v =>
    ensures
        (!dangly && !uv_sets) ==> v == 0,
        (!dangly && uv_sets) ==> v == 2,
        (dangly && !uv_sets) ==> v == -1,
        (dangly && uv_sets) ==> v == -3,
))]
pub const fn encode_feat_w_i32(dangly: bool, uv_sets: bool) -> i32 {
    let bits = (if dangly { 1 } else { 0 }) + (if uv_sets { FEAT_W_UVS_BIT } else { 0 });
    if dangly { -bits } else { bits }
}

/// Decode `(dangly, uv_sets)` from an integer `FeatW` value produced by `encode_feat_w_i32`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.0 == (val < 0),
        ({
            let a: int = if val < 0 {
                if val == i32::MIN { i32::MAX as int } else { -(val as int) }
            } else {
                val as int
            };
            r.1 == (((a / 2) % 2) != 0)
        }),
))]
pub const fn decode_feat_w_i32(val: i32) -> (bool, bool) {
    let dangly = val < 0;
    let abs_v = if val < 0 {
        if val == i32::MIN { i32::MAX } else { -val }
    } else {
        val
    };
    let uv_sets = ((abs_v / 2) % 2) != 0;
    (dangly, uv_sets)
}

/// Verifies all 43 `CxPass` (`PassBlock`) member byte offsets are strictly ordered,
/// non-overlapping, std140-aligned, and contained within `[0, PASS_BYTES = 6000)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        ok,
        PASS_BYTES == 6_000,
        PASS_BYTES % 16 == 0,
))]
pub const fn pass_block_layout_valid() -> bool {
    PASS_BYTES == 6_000
        && (PASS_BYTES % 16) == 0
        && PB_LIGHT == 0
        && PB_LIGHT + PASS_MAX_CUBES * 16 == PB_DYN_PAGE
        && PB_DYN_PAGE + PASS_MAX_CUBES * 16 == PB_FADE
        && PB_FADE + PASS_MAX_CUBES * 16 == PB_SUN_VP
        && PB_SUN_VP + PASS_MAX_CASCADES * 64 == PB_SUN_TEXEL
        && PB_SUN_TEXEL + 16 == PB_SUN_BIAS
        && PB_SUN_BIAS + 16 == PB_SUN_DYN
        && PB_SUN_DYN + 16 == PB_SUN_RADIUS
        && PB_SUN_RADIUS + 16 == PB_LOCAL_SOFT
        && PB_LOCAL_SOFT + 16 == PB_LOCAL_PCSS
        && PB_LOCAL_PCSS + 16 == PB_SUN_FOCUS
        && PB_SUN_FOCUS + 12 == PB_SUN_CASCADES
        && PB_SUN_CASCADES + 4 == PB_AMBIENT
        && PB_AMBIENT + 12 == PB_LOCAL_FLOOR
        && PB_LOCAL_FLOOR + 4 == PB_DIFFUSE
        && PB_DIFFUSE + 12 == PB_PROBE_MIPS
        && PB_PROBE_MIPS + 4 == PB_DIR
        && PB_DIR + 12 == PB_PROBE_GAIN
        && PB_PROBE_GAIN + 4 == PB_LOCAL_PLANE
        && PB_LOCAL_PLANE + 8 == PB_SCENE_ENV
        && PB_SCENE_ENV + 4 <= PB_TILE
        && (PB_TILE % 16) == 0
        && PB_TILE + 16 == PB_GRID
        && PB_GRID + 12 == PB_REACH
        && PB_REACH + 4 == PB_FALLOFF
        && PB_FALLOFF + 12 == PB_WRAP
        && PB_WRAP + 4 == PB_Z
        && PB_Z + 8 == PB_ATTEN
        && PB_ATTEN + 8 == PB_HOT
        && PB_HOT + 8 == PB_SSS
        && PB_SSS + 8 == PB_WRAP_N
        && PB_WRAP_N + 4 == PB_DAY_DIM
        && PB_DAY_DIM + 4 == PB_RELEVANCE
        && PB_RELEVANCE + 8 == PB_BOUNDS
        && PB_BOUNDS + 4 == PB_SH_BUDGET
        && PB_SH_BUDGET + 4 == PB_LIGHT_FLOOR
        && PB_LIGHT_FLOOR + 4 == PB_FULL_MODEL
        && PB_FULL_MODEL + 4 == PB_SUN_PENUM
        && PB_SUN_PENUM + 4 == PB_SEARCH_TAPS
        && PB_SEARCH_TAPS + 4 == PB_AMB_WRAP
        && PB_AMB_WRAP + 4 == PB_BOUNCE
        && PB_BOUNCE + 4 == PB_BORDER_BOX
        && (PB_BORDER_BOX % 16) == 0
        && PB_BORDER_BOX + 16 == PB_BORDER_COLOR
        && PB_BORDER_COLOR + 16 == PB_SHADE_MAP
        && PB_SHADE_MAP + 16 == PB_SHADE_SLOPE
        && PB_SHADE_SLOPE + 16 == PB_SHADE
        && PB_SHADE + SHADE_SIDE * SHADE_SIDE * 2 == PB_DYN_NEAR
        && PB_DYN_NEAR + PASS_MAX_CUBES * 4 == PASS_BYTES
}

// ===========================================================================
// 2. ParamRow `Ext2.Y` Bit-Packing (Verus-Verified)
// ===========================================================================

/// Sanitize an `Ext2.Y` integer flag word into the exact-`f32` non-negative integer domain `[0, 2^24 - 1]`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(c =>
    ensures
        0 <= c && c <= EXT2_EXACT_F32_MAX,
        (0 <= flags && flags <= EXT2_EXACT_F32_MAX) ==> c == flags,
        (flags < 0 || flags > EXT2_EXACT_F32_MAX) ==> c == 0,
))]
pub const fn param_ext2_sanitize_flags(flags: i32) -> i32 {
    if flags < 0 || flags > EXT2_EXACT_F32_MAX {
        0
    } else {
        flags
    }
}

/// Unpack `CxOrm` bit (bit 0) from `Ext2.Y` integer flags.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(on =>
    ensures
        ({
            let c = if flags < 0 || flags > EXT2_EXACT_F32_MAX { 0 } else { flags };
            on == ((c % 2) != 0)
        }),
))]
pub const fn param_ext2_unpack_orm(flags: i32) -> bool {
    let c = param_ext2_sanitize_flags(flags);
    (c % 2) != 0
}

/// Unpack `FootprintMode` (`0..=6`) from `Ext2.Y` bits 1..3, clamping corrupt value `7` to `Auto (0)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::nonlinear)]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(mode =>
    ensures
        mode <= FOOTPRINT_MAX,
        ({
            let c = if flags < 0 || flags > EXT2_EXACT_F32_MAX { 0 } else { flags };
            let m = ((c as int) / 2int) % (EXT2_FOOTPRINTS_MOD as int);
            (m <= FOOTPRINT_MAX as i32 ==> mode == m as u8)
            && (m > FOOTPRINT_MAX as i32 ==> mode == 0u8)
        }),
))]
pub const fn param_ext2_unpack_footprints(flags: i32) -> u8 {
    let c = param_ext2_sanitize_flags(flags);
    let m = (c / 2) % EXT2_FOOTPRINTS_MOD;
    if m > FOOTPRINT_MAX as i32 { 0 } else { m as u8 }
}

/// Pack `CxOrm` bit (bit 0) into `Ext2.Y` flags without disturbing `Footprints` (bits 1..3) or upper bits.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::nonlinear)]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
    ensures
        0 <= out && out <= EXT2_EXACT_F32_MAX,
        out % 2 == if on { 1i32 } else { 0i32 },
        ({
            let c = if flags < 0 || flags > EXT2_EXACT_F32_MAX { 0 } else { flags };
            out / 2 == c / 2
        }),
))]
pub const fn param_ext2_pack_orm(flags: i32, on: bool) -> i32 {
    let c = param_ext2_sanitize_flags(flags);
    let hi = c / 2;
    hi * 2 + (if on { EXT2_ORM_BIT } else { 0 })
}

/// Pack `FootprintMode` (`0..=6`) into `Ext2.Y` bits 1..3 without disturbing `Orm` (bit 0) or upper bits.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::nonlinear)]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
    ensures
        0 <= out && out <= EXT2_EXACT_F32_MAX,
        ({
            let c = if flags < 0 || flags > EXT2_EXACT_F32_MAX { 0 } else { flags };
            let m = if mode > FOOTPRINT_MAX { FOOTPRINT_MAX as i32 } else { mode as i32 };
            out % 2 == c % 2
                && out / EXT2_UPPER_MUL == c / EXT2_UPPER_MUL
                && ((out as int) / 2int) % (EXT2_FOOTPRINTS_MOD as int) == m
        }),
))]
pub const fn param_ext2_pack_footprints(flags: i32, mode: u8) -> i32 {
    let c = param_ext2_sanitize_flags(flags);
    let orm = c % 2;
    let upper = c / EXT2_UPPER_MUL;
    let m = if mode > FOOTPRINT_MAX {
        FOOTPRINT_MAX as i32
    } else {
        mode as i32
    };
    upper * EXT2_UPPER_MUL + m * 2 + orm
}

// ===========================================================================
// 3. Draw Upload Planning, Dirty-Span Coalescing & RecordUploads (Verus-Verified)
// ===========================================================================

/// Plan one draw-record upload (`Issue.UploadDraws`): high-water GPU capacity never shrinks,
/// capacity addition never overflows `i32`, and out-of-range dirty counts promote to whole upload.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
    ensures
        out.cap >= 0,
        out.new_cap_gpu >= out.cap,
        cap_gpu >= 0 ==> out.new_cap_gpu >= cap_gpu,
        out.dirty_count >= 0,
        dirty_buf_len >= 0 ==> out.dirty_count <= dirty_buf_len,
        out.whole <= 1,
        dirty_all ==> out.whole == 1,
        (out.cap > (if cap_gpu < 0 { 0 } else { cap_gpu })) ==> out.whole == 1,
))]
pub const fn plan_draw_upload(
    own_cap: i32,
    max_sky_draws: i32,
    cap_gpu: i32,
    dirty_all: bool,
    dirty_n: i32,
    dirty_buf_len: i32,
) -> UploadPlanOut {
    let own = if own_cap < 0 { 0 } else { own_cap };
    let sky = if max_sky_draws < 0 { 0 } else { max_sky_draws };
    let cap = sat_add_i32(own, sky);
    let gpu = if cap_gpu < 0 { 0 } else { cap_gpu };
    let buf = if dirty_buf_len < 0 { 0 } else { dirty_buf_len };
    let marks_overflow = dirty_n < 0 || dirty_n > buf;
    let whole = dirty_all || cap > gpu || marks_overflow;
    let new_cap_gpu = if cap > gpu { cap } else { gpu };
    let dirty_count = if dirty_n <= 0 {
        0
    } else if dirty_n > buf {
        buf
    } else {
        dirty_n
    };
    UploadPlanOut {
        cap,
        new_cap_gpu,
        dirty_count,
        whole: if whole { 1 } else { 0 },
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
    }
}

/// Coalesce an ascending slice of valid record slot indices (`0 <= s < cap`) into minimal
/// strictly-ordered, non-overlapping `[start, start + count)` upload spans, merging gaps `<= max_gap`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(written =>
    requires
        0 <= cap && cap <= MAX_RECORD_CAP_CHECKED,
        0 <= max_gap && max_gap <= MAX_RECORD_CAP_CHECKED,
        sorted_slots.len() <= old(out_spans).len(),
        sorted_slots.len() <= MAX_RECORD_CAP_CHECKED as usize,
        forall|k: int| 0 <= k < sorted_slots.len() ==> (0 <= sorted_slots@[k] && sorted_slots@[k] < cap),
        forall|a: int, b: int| 0 <= a < b < sorted_slots.len() ==> sorted_slots@[a] <= sorted_slots@[b],
    ensures
        final(out_spans).len() == old(out_spans).len(),
        written <= sorted_slots.len(),
        sorted_slots.len() == 0 ==> written == 0,
        sorted_slots.len() > 0 ==> written >= 1,
        forall|r: int| 0 <= r < written as int ==> (
            0 <= final(out_spans)@[r].start
            && final(out_spans)@[r].count >= 1
            && final(out_spans)@[r].start + final(out_spans)@[r].count <= cap
        ),
        forall|r: int| 1 <= r < written as int ==>
            #[trigger] final(out_spans)@[r].start > final(out_spans)@[r - 1].start + final(out_spans)@[r - 1].count - 1,
))]
#[allow(unused_variables)]
pub fn coalesce_sorted_dirty_spans(
    sorted_slots: &[i32],
    cap: i32,
    max_gap: i32,
    out_spans: &mut [DirtySpanPod],
) -> usize {
    let n = sorted_slots.len();
    if n == 0 {
        return 0;
    }
    let mut runs: usize = 0;
    let mut run_start: i32 = sorted_slots[0];
    let mut run_end: i32 = run_start + 1;
    let mut k: usize = 1;
    while k < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                1 <= k && k <= n,
                n == sorted_slots.len(),
                n <= out_spans.len(),
                out_spans.len() == old(out_spans).len(),
                n <= MAX_RECORD_CAP_CHECKED as usize,
                0 <= cap && cap <= MAX_RECORD_CAP_CHECKED,
                0 <= max_gap && max_gap <= MAX_RECORD_CAP_CHECKED,
                runs < k,
                forall|m: int| 0 <= m < n as int ==> (0 <= sorted_slots@[m] && sorted_slots@[m] < cap),
                forall|a: int, b: int| 0 <= a < b < n as int ==> sorted_slots@[a] <= sorted_slots@[b],
                0 <= run_start && run_start < run_end && run_end <= cap,
                run_end - 1 == sorted_slots@[k as int - 1],
                runs > 0 ==> run_start > out_spans@[runs as int - 1].start + out_spans@[runs as int - 1].count - 1,
                forall|r: int| 0 <= r < runs as int ==> (
                    0 <= out_spans@[r].start
                    && out_spans@[r].count >= 1
                    && out_spans@[r].start + out_spans@[r].count <= cap
                ),
                forall|r: int| 1 <= r < runs as int ==>
                    #[trigger] out_spans@[r].start > out_spans@[r - 1].start + out_spans@[r - 1].count - 1,
            ]);
            verus_builtin::decreases(n - k);
        });
        let v = sorted_slots[k];
        if v < run_end {
            // duplicate slot: already covered
        } else if v - run_end <= max_gap {
            run_end = v + 1;
        } else {
            out_spans[runs] = DirtySpanPod {
                start: run_start,
                count: run_end - run_start,
            };
            runs = runs + 1;
            run_start = v;
            run_end = v + 1;
        }
        k = k + 1;
    }
    out_spans[runs] = DirtySpanPod {
        start: run_start,
        count: run_end - run_start,
    };
    runs + 1
}

/// First-claim latch for `RecordUploads.Claim`: preserves first valid claim, sanitizes corrupt values.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(next =>
    ensures
        (next as usize) < RECORD_WHOLE_COUNT,
        (cur_why == RECORD_WHOLE_NONE && (why as usize) < RECORD_WHOLE_COUNT) ==> next == why,
        (cur_why != RECORD_WHOLE_NONE && (cur_why as usize) < RECORD_WHOLE_COUNT) ==> next == cur_why,
))]
pub const fn record_upload_claim(cur_why: u8, why: u8) -> u8 {
    let cur = if (cur_why as usize) < RECORD_WHOLE_COUNT {
        cur_why
    } else {
        RECORD_WHOLE_NONE
    };
    if cur == RECORD_WHOLE_NONE {
        if (why as usize) < RECORD_WHOLE_COUNT {
            why
        } else {
            RECORD_WHOLE_NONE
        }
    } else {
        cur
    }
}

/// Resolve the tally bucket index for a whole upload (`RecordUploads.NoteWhole`):
/// unclaimed (`None`) or out-of-range reasons map to `Grew` (`2`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(idx =>
    ensures
        1 <= idx && idx < RECORD_WHOLE_COUNT,
        (why == RECORD_WHOLE_NONE || (why as usize) >= RECORD_WHOLE_COUNT) ==> idx == RECORD_WHOLE_GREW as usize,
        (why != RECORD_WHOLE_NONE && (why as usize) < RECORD_WHOLE_COUNT) ==> idx == why as usize,
))]
pub const fn record_upload_whole_reason_index(why: u8) -> usize {
    if why == RECORD_WHOLE_NONE || (why as usize) >= RECORD_WHOLE_COUNT {
        RECORD_WHOLE_GREW as usize
    } else {
        why as usize
    }
}

/// Saturating non-negative mark accumulator (`RecordUploads.NoteMarks`).
/// Fixes C# negative `n` decrementing `Pending` and signed `i32` overflow wrapping negative.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(next =>
    ensures
        next >= 0,
        (pending >= 0 && n <= 0) ==> next == pending,
        (pending >= 0 && n > 0 && pending <= i32::MAX - n) ==> next == pending + n,
        (pending >= 0 && n > 0 && pending > i32::MAX - n) ==> next == i32::MAX,
))]
pub const fn record_upload_note_marks(pending: i32, n: i32) -> i32 {
    let p = if pending < 0 { 0 } else { pending };
    if n <= 0 {
        p
    } else {
        sat_add_i32(p, n)
    }
}

/// Fold `pending` marks into `(marks, marks_max)` and return the updated pair (`RecordUploads.TakePending`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
    ensures
        out.1 >= marks_max,
        pending >= 0 ==> out.1 >= pending,
))]
pub const fn record_upload_fold_pending(marks: i64, marks_max: i32, pending: i32) -> (i64, i32) {
    let p = if pending < 0 { 0 } else { pending };
    let next_marks = sat_add_i64(marks, p as i64);
    let next_max = if p > marks_max { p } else { marks_max };
    (next_marks, next_max)
}

/// Verus-verified whole-upload accounting step on unpacked state slices/scalars.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    requires
        old(wholes).len() >= RECORD_WHOLE_COUNT,
    ensures
        final(wholes).len() == old(wholes).len(),
        *final(why) == RECORD_WHOLE_NONE,
        *final(pending) == 0,
        *final(marks_max) >= *old(marks_max),
))]
pub fn record_upload_note_whole_parts(
    wholes: &mut [i64],
    whole_bytes: &mut i64,
    marks: &mut i64,
    marks_max: &mut i32,
    pending: &mut i32,
    why: &mut u8,
    bytes: i64,
) {
    let idx = record_upload_whole_reason_index(*why);
    wholes[idx] = sat_add_i64(wholes[idx], 1);
    let add_b = if bytes < 0 { 0 } else { bytes };
    *whole_bytes = sat_add_i64(*whole_bytes, add_b);
    *why = RECORD_WHOLE_NONE;
    let (nm, nmax) = record_upload_fold_pending(*marks, *marks_max, *pending);
    *marks = nm;
    *marks_max = nmax;
    *pending = 0;
}

/// Verus-verified delta-upload accounting step on unpacked state scalars.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    ensures
        *final(why) == RECORD_WHOLE_NONE,
        *final(pending) == 0,
        *final(marks_max) >= *old(marks_max),
))]
#[allow(clippy::too_many_arguments)]
pub fn record_upload_note_delta_parts(
    deltas: &mut i64,
    delta_runs: &mut i64,
    delta_bytes: &mut i64,
    marks: &mut i64,
    marks_max: &mut i32,
    pending: &mut i32,
    why: &mut u8,
    runs: i32,
    bytes: i64,
) {
    *deltas = sat_add_i64(*deltas, 1);
    let add_r = if runs < 0 { 0i64 } else { runs as i64 };
    let add_b = if bytes < 0 { 0 } else { bytes };
    *delta_runs = sat_add_i64(*delta_runs, add_r);
    *delta_bytes = sat_add_i64(*delta_bytes, add_b);
    *why = RECORD_WHOLE_NONE;
    let (nm, nmax) = record_upload_fold_pending(*marks, *marks_max, *pending);
    *marks = nm;
    *marks_max = nmax;
    *pending = 0;
}

// ===========================================================================
// 4. End-to-End Verus Formal Contract Proofs
// ===========================================================================

#[cfg(verus_keep_ghost)]
verus! {
    /// Proves `CxDraw` and `CxPass` layout contracts, `EncodeFeatW` bijectivity,
    /// `ParamRow.Ext2.Y` ORM/footprints non-interference, and `UploadDraws` high-water monotonicity.
    pub fn prove_pack_and_layout_contracts(
        flags: i32,
        on: bool,
        mode: u8,
        own_cap: i32,
        sky: i32,
        cap_gpu: i32,
    )
        requires
            0 <= flags && flags <= EXT2_EXACT_F32_MAX,
            mode <= FOOTPRINT_MAX,
            cap_gpu >= 0,
    {
        let draw_ok = draw_record_layout_valid();
        let pass_ok = pass_block_layout_valid();
        assert(draw_ok && pass_ok);

        // EncodeFeatW bijectivity on all 4 combinations.
        let e00 = encode_feat_w_i32(false, false);
        let e01 = encode_feat_w_i32(false, true);
        let e10 = encode_feat_w_i32(true, false);
        let e11 = encode_feat_w_i32(true, true);
        let d00 = decode_feat_w_i32(e00);
        let d01 = decode_feat_w_i32(e01);
        let d10 = decode_feat_w_i32(e10);
        let d11 = decode_feat_w_i32(e11);
        assert(d00 == (false, false));
        assert(d01 == (false, true));
        assert(d10 == (true, false));
        assert(d11 == (true, true));

        // ParamRow.Ext2.Y bit-packing non-interference & round-trip.
        let orig_fp = param_ext2_unpack_footprints(flags);
        let with_orm = param_ext2_pack_orm(flags, on);
        let got_orm1 = param_ext2_unpack_orm(with_orm);
        let got_fp1 = param_ext2_unpack_footprints(with_orm);
        assert(got_orm1 == on);
        assert(got_fp1 == orig_fp);

        let with_fp = param_ext2_pack_footprints(with_orm, mode);
        let got_orm2 = param_ext2_unpack_orm(with_fp);
        let got_fp2 = param_ext2_unpack_footprints(with_fp);
        assert(got_orm2 == on);
        assert(got_fp2 == mode);
        assert(got_fp2 <= FOOTPRINT_MAX);

        // UploadDraws high-water mark never shrinks.
        let plan = plan_draw_upload(own_cap, sky, cap_gpu, false, 0, 1024);
        assert(plan.new_cap_gpu >= cap_gpu);
        assert(plan.new_cap_gpu >= plan.cap);

        // RecordUploads first-claim latch holds.
        let c1 = record_upload_claim(RECORD_WHOLE_NONE, 3);
        let c2 = record_upload_claim(c1, 8);
        let idx_none = record_upload_whole_reason_index(RECORD_WHOLE_NONE);
        assert(c1 == 3u8 && c2 == 3u8);
        assert(idx_none == RECORD_WHOLE_GREW as usize);
        assert(FOOTPRINT_AUTO == 0u8);
    }
}

// ===========================================================================
// 5. `#![no_std]` Float, DrawRecord, ParamRow, Uniforms & PassBlock Packing (`verifier::external`)
// ===========================================================================

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn finite_or_zero(x: f32) -> f32 {
    if x.is_finite() { x } else { 0.0 }
}

/// Encode `(dangly, uv_sets)` as `f32` (`DrawRecordBlock.EncodeFeatW`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn encode_feat_w(dangly: bool, uv_sets: bool) -> f32 {
    encode_feat_w_i32(dangly, uv_sets) as f32
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn same_f32_no_nan_churn(a: f32, b: f32) -> bool {
    a == b || (a.is_nan() && b.is_nan())
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn store_changed(dst: &mut f32, v: f32) -> bool {
    if same_f32_no_nan_churn(*dst, v) {
        return false;
    }
    *dst = v;
    true
}

/// Whether two 4x4 matrices differ by more than `step` on any element (`AlloyRenderer.Moved`).
/// Fixes C# NaN-element silently comparing as "not moved" when only one side is NaN.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn mat4_moved(a: &[f32; 16], b: &[f32; 16], step: f32) -> bool {
    let thresh = if step.is_finite() && step >= 0.0 {
        step
    } else {
        0.0
    };
    let mut k = 0usize;
    while k < 16 {
        let ak = a[k];
        let bk = b[k];
        if ak.is_nan() != bk.is_nan() {
            return true;
        }
        if !ak.is_nan() && abs_f32(ak - bk) > thresh {
            return true;
        }
        k += 1;
    }
    false
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn mat4_same(a: &[f32; 16], b: &[f32; 16]) -> bool {
    let mut k = 0usize;
    while k < 16 {
        if !same_f32_no_nan_churn(a[k], b[k]) {
            return false;
        }
        k += 1;
    }
    true
}

/// Diff & write per-frame fields into a `DrawRecordPod` (`AlloyRenderer.WritePerFrame`).
/// Returns `true` iff any field changed. Fixes C# NaN dirty-every-frame churn.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn write_per_frame(
    rec: &mut DrawRecordPod,
    f: &RecordFrameStatePod,
    roll: bool,
    fresh: bool,
) -> bool {
    let mut m = false;
    if f.has_model != 0 {
        if mat4_moved(&rec.model, &f.model, super::types::MOVE_STEP) {
            if roll {
                rec.prev = rec.model;
            }
            rec.model = f.model;
            m = true;
        } else if roll && !mat4_same(&rec.prev, &rec.model) {
            rec.prev = rec.model;
            m = true;
        }
        if fresh {
            rec.prev = f.model;
        }
    }
    m |= store_changed(&mut rec.dissolve, f.dissolve);
    m |= store_changed(&mut rec.alpha, f.alpha);
    if f.lit != 0 {
        m |= store_changed(&mut rec.amb_r, f.amb_r);
        m |= store_changed(&mut rec.amb_g, f.amb_g);
        m |= store_changed(&mut rec.amb_b, f.amb_b);
        m |= store_changed(&mut rec.emi_r, f.emi_r);
        m |= store_changed(&mut rec.emi_g, f.emi_g);
        m |= store_changed(&mut rec.emi_b, f.emi_b);
        m |= store_changed(&mut rec.slots, f.slots);
        m |= store_changed(&mut rec.dif_r, f.dif_r);
        m |= store_changed(&mut rec.dif_g, f.dif_g);
        m |= store_changed(&mut rec.dif_b, f.dif_b);
    }
    m |= store_changed(&mut rec.feat_x, f.feat_x);
    m |= store_changed(&mut rec.feat_y, f.feat_y);
    m
}

/// Convert `Ext2.Y` float into sanitized integer flags (`[0, 2^24 - 1]`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn ext2_y_to_flags(ext2_y: f32) -> i32 {
    if !ext2_y.is_finite() || ext2_y < 0.0 || ext2_y > (EXT2_EXACT_F32_MAX as f32) {
        return 0;
    }
    param_ext2_sanitize_flags(ext2_y as i32)
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn param_ext2_get_orm(ext2_y: f32) -> bool {
    param_ext2_unpack_orm(ext2_y_to_flags(ext2_y))
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn param_ext2_get_footprints(ext2_y: f32) -> u8 {
    param_ext2_unpack_footprints(ext2_y_to_flags(ext2_y))
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn param_ext2_set_orm(ext2_y: f32, on: bool) -> f32 {
    param_ext2_pack_orm(ext2_y_to_flags(ext2_y), on) as f32
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn param_ext2_set_footprints(ext2_y: f32, mode: u8) -> f32 {
    param_ext2_pack_footprints(ext2_y_to_flags(ext2_y), mode) as f32
}

/// Parse numeric `CxFootprints` parameter value (`0..5`) into `FootprintMode` (`1..6`).
/// Fixes C# `(int)MathF.Round(v)` overflowing to `int.MinValue` (returning `Off`) for `+Inf` / `>= 2^31`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn param_parse_footprint_value(v: f32) -> u8 {
    if v.is_nan() {
        return FOOTPRINT_OFF;
    }
    if v <= 0.0 {
        return FOOTPRINT_OFF;
    }
    if v >= 5.0 {
        return FOOTPRINT_MUD;
    }
    let n = round_ties_even_f32(v) as i32;
    match n {
        i32::MIN..=0 => FOOTPRINT_OFF,
        1 => FOOTPRINT_ON,
        2 => FOOTPRINT_SNOW,
        3 => FOOTPRINT_SAND,
        4 => FOOTPRINT_DIRT,
        _ => FOOTPRINT_MUD,
    }
}

/// `ParamRow.SlotFlags` with a material's `CxSnowCover` in it: 0 takes no snow at all, 1 and more (or no number) as much
/// as open ground, and a fraction between its share in eighths, never so little that it is none.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn param_snow_cover_flags(flags: i32, cover: f32) -> i32 {
    let clear = flags & !(NO_SNOW_BIT | (SNOW_LESS_MAX << SNOW_LESS_SHIFT));
    if cover <= 0.0 {
        return clear | NO_SNOW_BIT;
    }
    if cover.is_nan() || cover >= 1.0 {
        return clear;
    }
    let less = round_ties_even_f32((1.0 - cover) * 8.0) as i32;
    clear | (less.clamp(0, SNOW_LESS_MAX) << SNOW_LESS_SHIFT)
}

/// `FeatW` with how the part holds snow: the eighths its material holds less than open ground (`ParamRow.SlotFlags`), and
/// whether it is a sheet laid over the ground.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn feat_w_with_snow(feat_w: f32, slot_flags: i32, sheet: bool) -> f32 {
    let less = ((slot_flags >> SNOW_LESS_SHIFT) & SNOW_LESS_MAX) * FEAT_W_SNOW_STEP;
    let more = (less + if sheet { FEAT_W_SHEET_BIT } else { 0 }) as f32;
    if feat_w < 0.0 { feat_w - more } else { feat_w + more }
}

/// Apply one named material parameter to a `ParamRowPod` (`ParamRow.Set`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn param_row_set(row: &mut ParamRowPod, name: u8, v: f32) {
    match name {
        PARAM_SPECULARITY => row.specularity = v,
        PARAM_ROUGHNESS => row.roughness = v,
        PARAM_METALLICNESS => row.metallicness = v,
        PARAM_CUSTOM_SPECULAR_COLOR => row.custom_r = v,
        PARAM_CX_METALLIC => row.ext0[0] = v,
        PARAM_CX_ROUGHNESS => row.ext0[1] = v,
        PARAM_CX_CLEARCOAT => row.ext0[2] = v,
        PARAM_CX_CLEARCOAT_ROUGHNESS => row.ext0[3] = v,
        // the last number of these four also tells a surface that is no cloth, which neither word may make of it or take back
        PARAM_CX_SHEEN_COLOR if kind::of(&row.ext1) == kind::NONE => row.ext1[0] = v,
        PARAM_CX_SHEEN_ROUGHNESS if kind::of(&row.ext1) == kind::NONE => row.ext1[3] = if v > 1.0 { 1.0 } else { v },
        PARAM_CX_EMISSIVE_STRENGTH => row.ext2[0] = v,
        PARAM_CX_ORM => row.ext2[1] = param_ext2_set_orm(row.ext2[1], v.is_finite() && v > 0.5),
        PARAM_CX_SNOW_COVER => row.slot_flags = param_snow_cover_flags(row.slot_flags, v),
        PARAM_CX_RAIN_WETNESS => {
            if v.is_finite() && v < 0.5 {
                row.slot_flags |= NO_WET_BIT;
            } else {
                row.slot_flags &= !NO_WET_BIT;
            }
        }
        PARAM_CX_FOOTPRINTS => {
            let mode = param_parse_footprint_value(v);
            row.ext2[1] = param_ext2_set_footprints(row.ext2[1], mode);
        }
        PARAM_KIND_FIRST.. => {
            if let Some(w) = kind::WORDS.get((name - PARAM_KIND_FIRST) as usize) {
                kind::state(&mut row.ext1, w, v);
            }
        }
        _ => {}
    }
}

/// Unsorted dirty-slot coalescer: filters valid `[0, cap)`, sorts in-place, and delegates to
/// Verus-verified `coalesce_sorted_dirty_spans`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn coalesce_dirty_spans(
    dirty: &mut [i32],
    cap: i32,
    max_gap: i32,
    out_spans: &mut [DirtySpanPod],
) -> usize {
    if cap <= 0 || cap > MAX_RECORD_CAP_CHECKED || dirty.is_empty() || out_spans.is_empty() {
        return 0;
    }
    let gap = max_gap.clamp(0, MAX_RECORD_CAP_CHECKED);
    let mut valid_n = 0usize;
    for i in 0..dirty.len() {
        let s = dirty[i];
        if s >= 0 && s < cap {
            dirty[valid_n] = s;
            valid_n += 1;
        }
    }
    if valid_n == 0 {
        return 0;
    }
    dirty[..valid_n].sort_unstable();
    if valid_n <= out_spans.len() && valid_n <= MAX_RECORD_CAP_CHECKED as usize {
        coalesce_sorted_dirty_spans(&dirty[..valid_n], cap, gap, out_spans)
    } else {
        // Fallback when out_spans is smaller than valid_n: coalesce up to out_spans.len().
        let mut runs = 0usize;
        let mut run_start = dirty[0];
        let mut run_end = run_start + 1;
        for &v in &dirty[1..valid_n] {
            if v < run_end {
                continue;
            }
            if v - run_end <= gap {
                run_end = v + 1;
            } else {
                if runs >= out_spans.len() {
                    return runs;
                }
                out_spans[runs] = DirtySpanPod {
                    start: run_start,
                    count: run_end - run_start,
                };
                runs += 1;
                run_start = v;
                run_end = v + 1;
            }
        }
        if runs < out_spans.len() {
            out_spans[runs] = DirtySpanPod {
                start: run_start,
                count: run_end - run_start,
            };
            runs += 1;
        }
        runs
    }
}

/// Struct adapters for `RecordUploadTrackerPod` delegating to Verus-verified transitions.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn record_upload_note_whole(state: &mut RecordUploadTrackerPod, bytes: i64) {
    record_upload_note_whole_parts(
        &mut state.wholes,
        &mut state.whole_bytes,
        &mut state.marks,
        &mut state.marks_max,
        &mut state.pending,
        &mut state.why,
        bytes,
    );
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn record_upload_note_delta(state: &mut RecordUploadTrackerPod, runs: i32, bytes: i64) {
    record_upload_note_delta_parts(
        &mut state.deltas,
        &mut state.delta_runs,
        &mut state.delta_bytes,
        &mut state.marks,
        &mut state.marks_max,
        &mut state.pending,
        &mut state.why,
        runs,
        bytes,
    );
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn record_upload_reset_period(state: &mut RecordUploadTrackerPod) {
    state.wholes = [0i64; RECORD_WHOLE_COUNT];
    state.whole_bytes = 0;
    state.deltas = 0;
    state.delta_runs = 0;
    state.delta_bytes = 0;
    state.marks = 0;
    state.marks_max = 0;
    state.pending = 0;
}

// ===========================================================================
// 6. Uniforms & `CxPass` (`PassBlock`) Packing (`verifier::external`)
// ===========================================================================

/// Linearize display-space fog colour and apply storm tint/flash (`AlloyRenderer.UploadFogColour`).
/// Fixes C# NaN/Inf propagation through `MathF.Max`/`MathF.Pow`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn linearize_fog_color(
    src: Vec3Pod,
    capturing: bool,
    storm_tint: Vec3Pod,
    storm_flash: Vec3Pod,
    srgb_gamma: f32,
) -> Vec4Pod {
    let gamma = if srgb_gamma.is_finite() && srgb_gamma > 0.0 {
        srgb_gamma
    } else {
        super::types::SRGB_GAMMA
    };
    let mut lx = pow_pos_f32(if src.x.is_finite() && src.x > 0.0 { src.x } else { 0.0 }, gamma);
    let mut ly = pow_pos_f32(if src.y.is_finite() && src.y > 0.0 { src.y } else { 0.0 }, gamma);
    let mut lz = pow_pos_f32(if src.z.is_finite() && src.z > 0.0 { src.z } else { 0.0 }, gamma);
    if !capturing {
        lx = finite_or_zero(lx * finite_or_zero(storm_tint.x) + finite_or_zero(storm_flash.x));
        ly = finite_or_zero(ly * finite_or_zero(storm_tint.y) + finite_or_zero(storm_flash.y));
        lz = finite_or_zero(lz * finite_or_zero(storm_tint.z) + finite_or_zero(storm_flash.z));
    }
    Vec4Pod {
        x: lx,
        y: ly,
        z: lz,
        w: 1.0,
    }
}

/// Pack scene fog `(enable, start, end, intensity/(end-start))` (`AlloyRenderer.PackFog`).
/// Fixes C# `NaN`/`Inf` propagation and subnormal `span` producing `±Infinity`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn pack_fog(fog_on: bool, intensity: f32, start: f32, end: f32) -> Vec4Pod {
    let safe_int = if intensity.is_finite() && intensity > 0.0 {
        intensity
    } else {
        0.0
    };
    let safe_start = finite_or_zero(start);
    let safe_end = finite_or_zero(end);
    let on = fog_on && safe_int > 0.0;
    let span = safe_end - safe_start;
    let inv = if on && span.is_finite() && span != 0.0 {
        finite_or_zero(safe_int / span)
    } else {
        0.0
    };
    Vec4Pod {
        x: if on { 1.0 } else { 0.0 },
        y: safe_start,
        z: safe_end,
        w: inv,
    }
}

/// Vanilla `AurGetTileColor()` multiplier (`AlloyRenderer.VanillaBorderColor`).
/// Fixes C# NaN/Inf propagation through `MathF.Max`/`MathF.Pow`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn vanilla_border_color(
    has_diffuse: bool,
    linear_diffuse: Vec3Pod,
    srgb_gamma: f32,
) -> Vec3Pod {
    if !has_diffuse {
        return Vec3Pod {
            x: 1.0,
            y: 1.0,
            z: 1.0,
        };
    }
    let gamma = if srgb_gamma.is_finite() && srgb_gamma > 0.0 {
        srgb_gamma
    } else {
        super::types::SRGB_GAMMA
    };
    let inv_gamma = 1.0 / gamma;
    Vec3Pod {
        x: pow_pos_f32(
            if linear_diffuse.x.is_finite() && linear_diffuse.x > 0.0 {
                linear_diffuse.x
            } else {
                0.0
            },
            inv_gamma,
        ) * 0.5,
        y: pow_pos_f32(
            if linear_diffuse.y.is_finite() && linear_diffuse.y > 0.0 {
                linear_diffuse.y
            } else {
                0.0
            },
            inv_gamma,
        ) * 0.5,
        z: pow_pos_f32(
            if linear_diffuse.z.is_finite() && linear_diffuse.z > 0.0 {
                linear_diffuse.z
            } else {
                0.0
            },
            inv_gamma,
        ) * 0.5,
    }
}

/// Viewport pixel parameters `(1/w, 1/h, w/h)` (`FeatureTerms`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn pack_pixel_params(vp_w: i32, vp_h: i32) -> Vec3Pod {
    let w = if vp_w > 0 { vp_w as f32 } else { 1.0 };
    let h = if vp_h > 0 { vp_h as f32 } else { 1.0 };
    Vec3Pod {
        x: 1.0 / w,
        y: 1.0 / h,
        z: w / h,
    }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn put_f32(blk: &mut [u8], off: usize, v: f32) {
    blk[off..off + 4].copy_from_slice(&v.to_ne_bytes());
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn put_i32(blk: &mut [u8], off: usize, v: i32) {
    blk[off..off + 4].copy_from_slice(&v.to_ne_bytes());
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn put_vec3(blk: &mut [u8], off: usize, x: f32, y: f32, z: f32) {
    put_f32(blk, off, x);
    put_f32(blk, off + 4, y);
    put_f32(blk, off + 8, z);
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn put_vec4(blk: &mut [u8], off: usize, x: f32, y: f32, z: f32, w: f32) {
    put_f32(blk, off, x);
    put_f32(blk, off + 4, y);
    put_f32(blk, off + 8, z);
    put_f32(blk, off + 12, w);
}

/// Exact golden-ratio temporal phase in `[0, 1)` without `f32` precision loss or negative `% 1f`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn golden_phase(frame_seq: i32) -> f32 {
    let p = ((frame_seq as u32) as f64) * 0.618_034_f64;
    let fl = (p as u64) as f64;
    let frac = p - fl;
    let res = frac as f32;
    if res.is_finite() && res >= 0.0 && res < 1.0 {
        res
    } else {
        0.0
    }
}

/// The clouds' shadow grid (`uCloudMap`, `uCloudSlope`, `uCloudShade`) from a stage's `cx_shade` texels, row by row: the
/// cells' shares, then a row of the world x and y of cell (0, 0), cells per metre, and the metres its light walks
/// sideways per metre up. Anything short, not finite or without a cell size leaves the block's grid off.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn fill_shade(blk: &mut [u8], texels: &[f32]) {
    const CELLS: usize = SHADE_SIDE * SHADE_SIDE;
    if blk.len() < PASS_BYTES || texels.len() < SHADE_TEXELS {
        return;
    }
    let place = &texels[CELLS..CELLS + 5];
    if place.iter().any(|v| !v.is_finite()) || place[2] <= 0.0 {
        return;
    }
    for (cell, v) in blk[PB_SHADE..PB_DYN_NEAR].chunks_exact_mut(2).zip(&texels[..CELLS]) {
        let share = if v.is_finite() { v.clamp(0.0, 1.0) } else { 1.0 };
        cell.copy_from_slice(&((share * 65535.0 + 0.5) as u16).to_ne_bytes());
    }
    put_vec4(blk, PB_SHADE_MAP, place[0], place[1], place[2], 0.0);
    put_vec4(blk, PB_SHADE_SLOPE, place[3], place[4], 0.0, 0.0);
}

/// Fill the `CxPass` (`PassBlock`, 6000-byte std140) staging block (`AlloyRenderer.FillPassBlock`).
///
/// Hardens against C# unchecked `CascadeCount`/`CubeCount` overflow, `CubeFaceSize <= 0` div-by-zero,
/// subnormal `range`/`lodScale` Infinity, and `frameSeq * 0.618034f % 1f` precision loss / negative wrap.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[allow(clippy::too_many_arguments)]
pub fn fill_pass_block_bytes(
    blk: &mut [u8],
    inp: &PassBlockFillIn,
    sun_vp: &[f32],
    sun_texel: &[f32],
    sun_range: &[f32],
    sun_dyn: &[f32],
    sun_radius: &[f32],
    cube_lights: &[f32],
    cube_dyn_page: &[f32],
    cube_dyn_near: &[f32],
    cube_fade: &[f32],
    shade: &[f32],
) -> bool {
    if blk.len() < PASS_BYTES {
        return false;
    }
    fill_shade(blk, shade);

    let mut amb = if inp.has_area_ambient != 0 {
        [
            finite_or_zero(inp.area_ambient[0] * inp.ambient_scale),
            finite_or_zero(inp.area_ambient[1] * inp.ambient_scale),
            finite_or_zero(inp.area_ambient[2] * inp.ambient_scale),
        ]
    } else {
        let d = finite_or_zero(inp.default_ambient);
        [d, d, d]
    };
    let mut dif = if inp.has_area_diffuse != 0 {
        [
            finite_or_zero(inp.area_diffuse[0] * inp.sun_scale),
            finite_or_zero(inp.area_diffuse[1] * inp.sun_scale),
            finite_or_zero(inp.area_diffuse[2] * inp.sun_scale),
        ]
    } else {
        [0.0, 0.0, 0.0]
    };
    let dir = if inp.has_area_diffuse != 0 {
        [
            finite_or_zero(inp.area_diffuse_dir[0]),
            finite_or_zero(inp.area_diffuse_dir[1]),
            finite_or_zero(inp.area_diffuse_dir[2]),
        ]
    } else {
        [0.0, 0.0, 1.0]
    };

    if inp.capturing == 0 {
        amb[0] = finite_or_zero(amb[0] * inp.storm_ambient_tint[0] + inp.storm_flash_ambient[0]);
        amb[1] = finite_or_zero(amb[1] * inp.storm_ambient_tint[1] + inp.storm_flash_ambient[1]);
        amb[2] = finite_or_zero(amb[2] * inp.storm_ambient_tint[2] + inp.storm_flash_ambient[2]);
        dif[0] = finite_or_zero(dif[0] * inp.storm_sun_dim + inp.storm_flash_diffuse[0]);
        dif[1] = finite_or_zero(dif[1] * inp.storm_sun_dim + inp.storm_flash_diffuse[1]);
        dif[2] = finite_or_zero(dif[2] * inp.storm_sun_dim + inp.storm_flash_diffuse[2]);
    }
    put_vec3(blk, PB_AMBIENT, amb[0], amb[1], amb[2]);
    put_vec3(blk, PB_DIFFUSE, dif[0], dif[1], dif[2]);
    put_vec3(blk, PB_DIR, dir[0], dir[1], dir[2]);

    if inp.cascades_fresh != 0 {
        let max_by_slices = (sun_vp.len() / 16)
            .min(sun_texel.len())
            .min(sun_range.len())
            .min(sun_radius.len())
            .min(PASS_MAX_CASCADES);
        let n = inp.cascade_count.clamp(0, max_by_slices as i32) as usize;
        for i in 0..n {
            put_f32(blk, PB_SUN_TEXEL + i * 4, finite_or_zero(sun_texel[i]));
            let r = sun_range[i];
            let bias = if r.is_finite() && r > 0.0 {
                finite_or_zero(inp.sun_world_bias / r)
            } else {
                0.0
            };
            put_f32(blk, PB_SUN_BIAS + i * 4, bias);
            put_f32(blk, PB_SUN_RADIUS + i * 4, finite_or_zero(sun_radius[i]));
        }
        for k in 0..(n * 16) {
            put_f32(blk, PB_SUN_VP + k * 4, finite_or_zero(sun_vp[k]));
        }
        let dyn_n = sun_dyn.len().min(PASS_MAX_CASCADES);
        for i in 0..dyn_n {
            put_f32(blk, PB_SUN_DYN + i * 4, finite_or_zero(sun_dyn[i]));
        }
        put_vec3(
            blk,
            PB_SUN_FOCUS,
            finite_or_zero(inp.sun_focus[0]),
            finite_or_zero(inp.sun_focus[1]),
            finite_or_zero(inp.sun_focus[2]),
        );
        put_i32(blk, PB_SUN_CASCADES, n as i32);
    }

    put_f32(blk, PB_LOCAL_FLOOR, finite_or_zero(inp.local_floor));
    put_vec4(
        blk,
        PB_LOCAL_PCSS,
        if inp.raw_search != 0 {
            finite_or_zero(inp.shadow_source)
        } else {
            0.0
        },
        if inp.taa_live != 0 {
            golden_phase(inp.frame_seq)
        } else {
            0.0
        },
        finite_or_zero(inp.shadow_taps),
        finite_or_zero(inp.shadow_dist),
    );
    put_f32(
        blk,
        PB_SUN_PENUM,
        if inp.raw_search != 0 {
            finite_or_zero(inp.sun_penum_scale)
        } else {
            0.0
        },
    );
    put_f32(blk, PB_SEARCH_TAPS, finite_or_zero(inp.search_taps));
    put_f32(blk, PB_AMB_WRAP, finite_or_zero(inp.ambient_wrap));
    put_f32(blk, PB_BOUNCE, finite_or_zero(inp.bounce));
    let disc_z = if inp.lod_scale.is_finite() && inp.lod_scale > 0.0 {
        finite_or_zero(inp.shadow_disc_px / inp.lod_scale)
    } else {
        0.0
    };
    put_vec4(
        blk,
        PB_LOCAL_SOFT,
        finite_or_zero(inp.shadow_soft),
        finite_or_zero(inp.shadow_near_world),
        disc_z,
        finite_or_zero(inp.shadow_cap),
    );
    put_f32(blk, PB_SH_BUDGET, finite_or_zero(inp.sh_budget));
    put_f32(blk, PB_LIGHT_FLOOR, finite_or_zero(inp.light_floor));
    put_f32(blk, PB_FULL_MODEL, finite_or_zero(inp.full_model));

    if inp.cubes_fresh != 0 {
        let max_by_slices = (cube_lights.len() / 4)
            .min(cube_dyn_page.len())
            .min(cube_dyn_near.len())
            .min(cube_fade.len())
            .min(PASS_MAX_CUBES);
        let n = inp.cube_count.clamp(0, max_by_slices as i32) as usize;
        for i in 0..n {
            let base = i * 4;
            put_vec4(
                blk,
                PB_LIGHT + i * 16,
                finite_or_zero(cube_lights[base]),
                finite_or_zero(cube_lights[base + 1]),
                finite_or_zero(cube_lights[base + 2]),
                finite_or_zero(cube_lights[base + 3]),
            );
            put_f32(blk, PB_DYN_PAGE + i * 16, finite_or_zero(cube_dyn_page[i]));
            put_f32(blk, PB_DYN_NEAR + i * 4, finite_or_zero(cube_dyn_near[i]));
            put_f32(blk, PB_FADE + i * 16, finite_or_zero(cube_fade[i]));
        }
        let inv_face = if inp.cube_face_size.is_finite() && inp.cube_face_size > 0.0 {
            finite_or_zero(1.0 / inp.cube_face_size)
        } else {
            0.0
        };
        put_f32(blk, PB_LOCAL_PLANE, finite_or_zero(inp.cube_near_plane));
        put_f32(blk, PB_LOCAL_PLANE + 4, inv_face);
    }

    put_f32(
        blk,
        PB_PROBE_MIPS,
        if inp.probe_live != 0 {
            finite_or_zero(inp.probe_mips)
        } else {
            0.0
        },
    );
    put_f32(blk, PB_PROBE_GAIN, finite_or_zero(inp.probe_gain));
    put_i32(blk, PB_SCENE_ENV, if inp.scene_env != 0 { 1 } else { 0 });

    let border_mode = if inp.has_border != 0 {
        if inp.border_fade != 0 { 2.0 } else { 1.0 }
    } else {
        0.0
    };
    put_vec4(
        blk,
        PB_BORDER_BOX,
        finite_or_zero(inp.area_extent_x),
        finite_or_zero(inp.area_extent_y),
        border_mode,
        if inp.border_indoors != 0 { 1.0 } else { 0.0 },
    );
    let bc = vanilla_border_color(
        inp.has_area_diffuse != 0,
        Vec3Pod {
            x: inp.area_diffuse[0],
            y: inp.area_diffuse[1],
            z: inp.area_diffuse[2],
        },
        inp.srgb_gamma,
    );
    put_vec4(
        blk,
        PB_BORDER_COLOR,
        bc.x,
        bc.y,
        bc.z,
        if inp.capturing != 0 {
            0.0
        } else {
            finite_or_zero(inp.far_dist)
        },
    );

    true
}
