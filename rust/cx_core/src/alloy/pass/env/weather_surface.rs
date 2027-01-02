//! Weather Surface, Tracks, Splash, Map, WetStep & Feet (`Weather.Surface`, `Weather.Tracks`,
//! `Weather.Splash`, `Weather.Map`, `Weather.WetStep`, `Weather.Feet`): Verus-verified exact-integer
//! track tile wrapping & tag bijections, dirty-row upload spans, foot splash ring wraparound,
//! surface/step classifiers, and NaN-safe surface integrators, map fit, and foot-contact kernels.

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

use crate::math::{abs_f32, ceil_f32, clamp_f32, floor_f32, max_f32, min_f32, sqrt_f32};

use super::snow_tread::track_depth_rim;
use super::types::*;

// ===========================================================================
// Verus-Verified Integer, Ring-Buffer & Coordinate Wrapping Core
// ===========================================================================

/// Exact integer floor-division by `TRACK_SIZE (1024)` for all `i32` coordinates.
/// Fixes the float32 precision OOB bug in `Weather.Tracks.FloorDiv` (`(int)MathF.Floor(g / 1024f)`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(tx =>
    ensures
        (tx as i64) * (TRACK_SIZE as i64) <= (g as i64),
        (g as i64) - (tx as i64) * (TRACK_SIZE as i64) < (TRACK_SIZE as i64),
))]
pub fn track_floor_div(g: i32) -> i32 {
    let g64 = g as i64;
    if g64 >= 0 {
        let g_u = g64 as u64;
        let q = g_u / 1024u64;
        #[cfg(verus_keep_ghost)]
        proof! {
            assert((q as i64) * 1024i64 <= g64 && g64 - (q as i64) * 1024i64 < 1024i64 && q <= i32::MAX as u64)
                by(nonlinear_arith)
                requires 0 <= g64 && g64 <= i32::MAX as i64, g_u == g64 as u64, q == g_u / 1024u64;
        }
        q as i32
    } else {
        let pos = (-g64) as u64;
        let q = pos / 1024u64;
        let r = pos % 1024u64;
        #[cfg(verus_keep_ghost)]
        proof! {
            assert((q as i64) * 1024i64 + (r as i64) == -g64 && r < 1024u64 && q <= 2_097_152u64)
                by(nonlinear_arith)
                requires 1u64 <= pos && pos <= 2_147_483_648u64, pos as i64 == -g64, q == pos / 1024u64, r == pos % 1024u64;
        }
        if r == 0 {
            (-(q as i64)) as i32
        } else {
            (-(q as i64) - 1) as i32
        }
    }
}

/// Map unwrapped texel coordinates `(gx, gy)` to exact tile repeat `(tx, ty)`, wrapped local
/// texel `(lx, ly)` in `[0, 1024)^2`, and flat buffer index `0..1_048_576`.
/// Overflow-free and OOB-free for ALL `gx, gy: i32`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.valid == 0u8 || r.valid == 1u8,
        0 <= r.lx && r.lx < TRACK_SIZE,
        0 <= r.ly && r.ly < TRACK_SIZE,
        r.index == r.ly * TRACK_SIZE + r.lx,
        0 <= r.index && (r.index as usize) < TRACK_CELLS,
        (r.tx as i64) * (TRACK_SIZE as i64) + (r.lx as i64) == (gx as i64),
        (r.ty as i64) * (TRACK_SIZE as i64) + (r.ly as i64) == (gy as i64),
        (r.valid == 1u8) <==> (spec_track_tile_in_range(r.tx) && spec_track_tile_in_range(r.ty)),
))]
pub fn track_texel_addr(gx: i32, gy: i32) -> TrackTexelAddr {
    let tx = track_floor_div(gx);
    let ty = track_floor_div(gy);
    let lx = ((gx as i64) - (tx as i64) * 1024i64) as i32;
    let ly = ((gy as i64) - (ty as i64) * 1024i64) as i32;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(0 <= ly * 1024i32 + lx && ly * 1024i32 + lx < 1024i32 * 1024i32) by(nonlinear_arith)
            requires 0 <= lx < 1024i32, 0 <= ly < 1024i32;
    }
    let valid = if tx >= -TRACK_TILE_BIAS
        && tx <= TRACK_TILE_MASK - TRACK_TILE_BIAS
        && ty >= -TRACK_TILE_BIAS
        && ty <= TRACK_TILE_MASK - TRACK_TILE_BIAS
    {
        1u8
    } else {
        0u8
    };
    TrackTexelAddr {
        valid,
        _pad: [0; 3],
        tx,
        ty,
        lx,
        ly,
        index: ly * TRACK_SIZE + lx,
    }
}

/// Pack signed tile repeat `(tx, ty)` (`-512..=511`) and `kind` (`0..=7`) into a 23-bit integer
/// (exact in IEEE-754 `f32`, matching `cx_wx_track.glsl`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(tag =>
    requires
        spec_track_tile_in_range(tx),
        spec_track_tile_in_range(ty),
    ensures
        tag < 8_388_608u32,
        ((tag & 1023u32) as i32) - TRACK_TILE_BIAS == tx,
        (((tag >> 10u32) & 1023u32) as i32) - TRACK_TILE_BIAS == ty,
        (((tag >> 20u32) & 7u32) as u8) == (kind & 7u8),
        kind <= 7u8 ==> (((tag >> 20u32) & 7u32) as u8) == kind,
))]
pub fn track_pack_tag_u32(tx: i32, ty: i32, kind: u8) -> u32 {
    let bx: u32 = (tx + TRACK_TILE_BIAS) as u32;
    let by: u32 = (ty + TRACK_TILE_BIAS) as u32;
    let k_low: u8 = kind & 7u8;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(k_low <= 7u8 && (kind <= 7u8 ==> k_low == kind)) by(bit_vector)
            requires k_low == (kind & 7u8);
    }
    let bk: u32 = k_low as u32;
    let tag: u32 = bx | (by << 10u32) | (bk << 20u32);
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(
            tag < 8_388_608u32
            && (tag & 1023u32) == bx
            && ((tag >> 10u32) & 1023u32) == by
            && ((tag >> 20u32) & 7u32) == bk
        ) by(bit_vector)
            requires
                bx <= 1023u32,
                by <= 1023u32,
                bk <= 7u32,
                tag == (bx | (by << 10u32) | (bk << 20u32));
    }
    tag
}

/// Unpack a 23-bit track tag into signed `(tx, ty)` in `-512..=511` and `kind` in `0..=7`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(u =>
    ensures
        spec_track_tile_in_range(u.tx),
        spec_track_tile_in_range(u.ty),
        u.kind <= 7u8,
        u.tx == ((tag & 1023u32) as i32) - TRACK_TILE_BIAS,
        u.ty == (((tag >> 10u32) & 1023u32) as i32) - TRACK_TILE_BIAS,
        u.kind == ((tag >> 20u32) & 7u32) as u8,
))]
pub fn track_unpack_tag_u32(tag: u32) -> TrackTagUnpacked {
    let bx = tag & 1023u32;
    let by = (tag >> 10u32) & 1023u32;
    let bk = (tag >> 20u32) & 7u32;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(bx <= 1023u32) by(bit_vector) requires bx == (tag & 1023u32);
        assert(by <= 1023u32) by(bit_vector) requires by == ((tag >> 10u32) & 1023u32);
        assert(bk <= 7u32) by(bit_vector) requires bk == ((tag >> 20u32) & 7u32);
    }
    TrackTagUnpacked {
        tx: (bx as i32) - TRACK_TILE_BIAS,
        ty: (by as i32) - TRACK_TILE_BIAS,
        kind: bk as u8,
        _pad: [0; 3],
    }
}

/// Map unwrapped dirty row range `[lo..=hi]` (or `all`) into up to two wrapped contiguous row spans
/// inside `0..size` (`Weather.TrackRowSpans`). Overflow-free for all `i32` inputs.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
    ensures
        spec_row_spans_valid(out, size as int),
        (size > 0 && all) ==> (out.y0 == 0 && out.h0 == size && out.y1 == 0 && out.h1 == 0),
        (size > 0 && !all && hi < lo) ==> (out.y0 == 0 && out.h0 == 0 && out.y1 == 0 && out.h1 == 0),
))]
pub fn track_row_spans(lo: i32, hi: i32, all: bool, size: i32) -> TrackRowSpanOut {
    if size <= 0 {
        return TrackRowSpanOut { y0: 0, h0: 0, y1: 0, h1: 0 };
    }
    if all {
        return TrackRowSpanOut { y0: 0, h0: size, y1: 0, h1: 0 };
    }
    if hi < lo {
        return TrackRowSpanOut { y0: 0, h0: 0, y1: 0, h1: 0 };
    }
    let size64 = size as i64;
    let count: i64 = (hi as i64) - (lo as i64) + 1;
    if count >= size64 {
        return TrackRowSpanOut { y0: 0, h0: size, y1: 0, h1: 0 };
    }
    let lo64 = lo as i64;
    let size_u = size64 as u64;
    let start: i32 = if lo64 >= 0 {
        let r = (lo64 as u64) % size_u;
        r as i32
    } else {
        let pos = (-lo64) as u64;
        let p = pos % size_u;
        if p == 0 {
            0
        } else {
            (size_u - p) as i32
        }
    };
    let n = count as i32;
    let avail = size - start;
    let first = if n < avail { n } else { avail };
    if n > first {
        TrackRowSpanOut {
            y0: start,
            h0: first,
            y1: 0,
            h1: n - first,
        }
    } else {
        TrackRowSpanOut {
            y0: start,
            h0: first,
            y1: 0,
            h1: 0,
        }
    }
}

/// Advance the `FOOT_MAX (16)` splash ring write cursor with wraparound (`Weather.ThrowSplash`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(next =>
    ensures
        next < FOOT_MAX,
        cur < FOOT_MAX - 1 ==> next == cur + 1,
        cur == FOOT_MAX - 1 ==> next == 0,
))]
pub const fn foot_ring_next(cur: usize) -> usize {
    if cur < FOOT_MAX - 1 {
        cur + 1
    } else if cur == FOOT_MAX - 1 {
        0
    } else {
        (cur % FOOT_MAX + 1) % FOOT_MAX
    }
}

/// Direct-mapped creature foot-parity bucket index (`0..SIDE_BUCKETS (64)`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(bucket =>
    ensures
        bucket < SIDE_BUCKETS,
))]
pub fn foot_side_bucket(id: u32) -> usize {
    let b = (id & 63u32) as usize;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((id & 63u32) < 64u32) by(bit_vector);
    }
    b
}

/// True iff creature footstep type puts feet on the ground (`Weather.Grounded`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        ({
            let t = if own_type != -1 { own_type } else { app_type };
            ok <==> (t != -1 && t != FOOT_NONE && t != FOOT_WING_A && t != FOOT_WING_B && t != FOOT_INVISIBLE_HORSE)
        }),
))]
pub const fn wet_step_grounded(own_type: i32, app_type: i32) -> bool {
    let t = if own_type != -1 { own_type } else { app_type };
    t != -1 && t != FOOT_NONE && t != FOOT_WING_A && t != FOOT_WING_B && t != FOOT_INVISIBLE_HORSE
}

/// Resolved `footstepsounds.2da` row (`Weather.StepRow`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(row =>
    ensures
        ({
            let r = if own_type != -1 { own_type } else { app_type };
            (r == -1 ==> row == -1)
                && (r != -1 && soft ==> row == SOFT_STEP_ROW)
                && (r != -1 && !soft ==> row == r)
        }),
))]
pub const fn wet_step_row(own_type: i32, app_type: i32, soft: bool) -> i32 {
    let row = if own_type != -1 { own_type } else { app_type };
    if row == -1 {
        -1
    } else if soft {
        SOFT_STEP_ROW
    } else {
        row
    }
}

/// Resolved `CExoSound` priority group (`Weather.StepGroup`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(g =>
    ensures
        g == GROUP_PLAYER || g == GROUP_SMALL || g == GROUP_LARGE,
        is_player ==> g == GROUP_PLAYER,
        (!is_player && 1 <= size && size <= 3) ==> g == GROUP_SMALL,
        (!is_player && (size < 1 || size > 3)) ==> g == GROUP_LARGE,
))]
pub const fn wet_step_group(size: i32, is_player: bool) -> u8 {
    if is_player {
        GROUP_PLAYER
    } else if size >= 1 && size <= 3 {
        GROUP_SMALL
    } else {
        GROUP_LARGE
    }
}

/// True iff `surfacemat.2da` row `surface` is in the dry-sounding open-weather surface bitmask.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        (surface < 0 || surface >= 64) ==> !ok,
))]
pub fn wet_step_is_dry_surface(surface: i32) -> bool {
    if surface < 0 || surface >= 64 {
        return false;
    }
    let bit = 1u64 << (surface as u32);
    (DRY_SURFACES_MASK & bit) != 0
}

/// Choose weather footstep sound kind (`Weather.ChooseStep`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(k =>
    ensures
        k == STEP_KIND_ENGINE || k == STEP_KIND_PUDDLES || k == STEP_KIND_SNOW,
        !open ==> k == STEP_KIND_ENGINE,
))]
pub fn wet_step_choose(
    open: bool,
    surface: i32,
    snow_on: bool,
    snow_above: bool,
    wet_on: bool,
    wet_above: bool,
) -> u8 {
    if !open || !wet_step_is_dry_surface(surface) {
        return STEP_KIND_ENGINE;
    }
    if snow_on && snow_above {
        STEP_KIND_SNOW
    } else if wet_on && wet_above {
        STEP_KIND_PUDDLES
    } else {
        STEP_KIND_ENGINE
    }
}

/// Stock `surfacemat.2da` fallback print kind (`Weather.StockSurfacePrintKind`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(k =>
    ensures
        k == PRINT_KIND_DIRT || k == PRINT_KIND_MUD || k == PRINT_KIND_SNOW || k == PRINT_KIND_SAND || k == PRINT_KIND_NONE,
))]
pub const fn track_stock_surface_kind(surface: i32) -> u8 {
    if surface == 1 {
        PRINT_KIND_DIRT
    } else if surface == 13 {
        PRINT_KIND_MUD
    } else if surface == 19 {
        PRINT_KIND_SNOW
    } else if surface == 20 {
        PRINT_KIND_SAND
    } else {
        PRINT_KIND_NONE
    }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == spec_ascii_lower(b),
))]
const fn to_lower_ascii(b: u8) -> u8 {
    if b >= b'A' && b <= b'Z' {
        b + 32
    } else {
        b
    }
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(eq =>
    ensures
        true,
))]
fn eq_icase_2(s: &[u8], a: u8, b: u8) -> bool {
    s.len() == 2 && to_lower_ascii(s[0]) == a && to_lower_ascii(s[1]) == b
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(found =>
    requires
        needle.len() > 0,
    ensures
        text.len() < needle.len() ==> !found,
))]
fn contains_word_icase(text: &[u8], needle: &[u8]) -> bool {
    let tl = text.len();
    let nl = needle.len();
    if tl < nl {
        return false;
    }
    if tl == 4 && text[0] == b'*' && text[1] == b'*' && text[2] == b'*' && text[3] == b'*' {
        return false;
    }
    let limit = tl - nl;
    let mut i: usize = 0;
    while i <= limit {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= limit + 1,
                tl == text.len(),
                nl == needle.len(),
                nl > 0,
                limit == tl - nl,
                limit < usize::MAX,
            ]);
            verus_builtin::decreases(limit + 1 - i);
        });
        let mut j: usize = 0;
        let mut ok = true;
        while j < nl {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    j <= nl,
                    i <= limit,
                    tl == text.len(),
                    nl == needle.len(),
                    limit == tl - nl,
                ]);
                verus_builtin::decreases(nl - j);
            });
            if to_lower_ascii(text[i + j]) != needle[j] {
                ok = false;
                break;
            }
            j += 1;
        }
        if ok {
            return true;
        }
        i += 1;
    }
    false
}

/// Classify `surfacemat.2da` `(label, name, sound)` bytes into `PrintKind` (`Weather.ClassifySurfaceText`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(k =>
    ensures
        k == PRINT_KIND_SNOW || k == PRINT_KIND_SAND || k == PRINT_KIND_MUD || k == PRINT_KIND_DIRT || k == PRINT_KIND_NONE,
))]
pub fn track_classify_surface_text(label: &[u8], name: &[u8], sound: &[u8]) -> u8 {
    if eq_icase_2(sound, b's', b'w')
        || contains_word_icase(label, b"snow")
        || contains_word_icase(name, b"snow")
    {
        return PRINT_KIND_SNOW;
    }
    if eq_icase_2(sound, b's', b'd')
        || contains_word_icase(label, b"sand")
        || contains_word_icase(name, b"sand")
    {
        return PRINT_KIND_SAND;
    }
    if contains_word_icase(label, b"mud") || contains_word_icase(name, b"mud") {
        return PRINT_KIND_MUD;
    }
    if eq_icase_2(sound, b'd', b't')
        || contains_word_icase(label, b"dirt")
        || contains_word_icase(name, b"dirt")
    {
        return PRINT_KIND_DIRT;
    }
    PRINT_KIND_NONE
}

/// Resolve print kind combining `CxFootprints` MTR override, lying weather snow, and soft surface (`Weather.ResolvePrintKind`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(k =>
    ensures
        mtr_override == FOOTPRINT_MODE_OFF ==> k == PRINT_KIND_NONE,
        mtr_override == FOOTPRINT_MODE_SNOW ==> k == PRINT_KIND_SNOW,
        mtr_override == FOOTPRINT_MODE_SAND ==> k == PRINT_KIND_SAND,
        mtr_override == FOOTPRINT_MODE_DIRT ==> k == PRINT_KIND_DIRT,
        mtr_override == FOOTPRINT_MODE_MUD ==> k == PRINT_KIND_MUD,
))]
pub const fn track_resolve_print_kind(weather_snow: bool, surf_kind: u8, mtr_override: u8) -> u8 {
    if mtr_override == FOOTPRINT_MODE_OFF {
        return PRINT_KIND_NONE;
    }
    if mtr_override >= FOOTPRINT_MODE_ON {
        if mtr_override == FOOTPRINT_MODE_SNOW {
            return PRINT_KIND_SNOW;
        }
        if mtr_override == FOOTPRINT_MODE_SAND {
            return PRINT_KIND_SAND;
        }
        if mtr_override == FOOTPRINT_MODE_DIRT {
            return PRINT_KIND_DIRT;
        }
        if mtr_override == FOOTPRINT_MODE_MUD {
            return PRINT_KIND_MUD;
        }
        if weather_snow {
            return PRINT_KIND_SNOW;
        }
        if surf_kind != PRINT_KIND_NONE {
            return surf_kind;
        }
        return PRINT_KIND_SAND;
    }
    if surf_kind == PRINT_KIND_SNOW {
        PRINT_KIND_SNOW
    } else if weather_snow {
        PRINT_KIND_WEATHER_SNOW
    } else {
        surf_kind
    }
}

/// Clamp rain splash crown budget into `0..=MAX_SPLASHES (3000)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(c =>
    ensures
        0 <= c && c <= MAX_SPLASHES,
))]
pub const fn splash_clamp_count(raw: i32) -> i32 {
    if raw <= 0 {
        0
    } else if raw >= MAX_SPLASHES {
        MAX_SPLASHES
    } else {
        raw
    }
}

/// Clamp area wetness map side into `[MAP_SIZE_MIN (64), MAP_SIZE_MAX (512)]`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(s =>
    ensures
        MAP_SIZE_MIN <= s && s <= MAP_SIZE_MAX,
))]
pub const fn map_clamp_size(raw: i32) -> i32 {
    if raw < MAP_SIZE_MIN {
        MAP_SIZE_MIN
    } else if raw > MAP_SIZE_MAX {
        MAP_SIZE_MAX
    } else {
        raw
    }
}

// ===========================================================================
// Verus End-to-End Proofs
// ===========================================================================

#[cfg(verus_keep_ghost)]
verus! {
    /// Proves every `(gx, gy)` maps to an in-bounds flat index `0..1_048_576` and every in-range
    /// `(tx, ty, kind)` roundtrips losslessly through the 23-bit float32-exact tag.
    pub fn prove_track_addr_and_tag_roundtrip(
        gx: i32,
        gy: i32,
        tx: i32,
        ty: i32,
        kind: u8,
    ) -> (out: (TrackTexelAddr, TrackTagUnpacked))
        requires
            spec_track_tile_in_range(tx),
            spec_track_tile_in_range(ty),
            kind <= 7u8,
        ensures
            0 <= out.0.index && (out.0.index as usize) < TRACK_CELLS,
            out.1.tx == tx,
            out.1.ty == ty,
            out.1.kind == kind,
    {
        let addr = track_texel_addr(gx, gy);
        let packed = track_pack_tag_u32(tx, ty, kind);
        let unpacked = track_unpack_tag_u32(packed);
        (addr, unpacked)
    }

    /// Proves `track_row_spans` produces strictly in-bounds upload ranges for any `lo, hi, size`.
    pub fn prove_track_row_spans_in_bounds(
        lo: i32,
        hi: i32,
        all: bool,
        size: i32,
    ) -> (out: TrackRowSpanOut)
        ensures
            spec_row_spans_valid(out, size as int),
    {
        track_row_spans(lo, hi, all, size)
    }

    /// Proves foot splash ring advancement never escapes `0..FOOT_MAX` even after wraparound.
    pub fn prove_foot_ring_wraparound(cur: usize) -> (out: (usize, usize))
        ensures
            out.0 < FOOT_MAX,
            out.1 < FOOT_MAX,
    {
        let n1 = foot_ring_next(cur);
        let n2 = foot_ring_next(n1);
        (n1, n2)
    }
}

// ===========================================================================
// NaN-Safe Floating-Point Kernels (External to Verus)
// ===========================================================================

/// Advance surface wetness, snow cover, and puddle fill (`Weather.TickSurface`).
/// While something keeps snow on the ground (`snow_lies`) the cover eases to `snow_cover`, at the pace the snow falls or,
/// where a server holds the amount (`snow_told`), at full pace; otherwise it melts, three times as fast in rain.
/// Fixes NaN/negative `dt` and zero/negative `accum_sec`/`dry_sec`/`melt_sec` div-by-zero bugs.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn surface_tick_step(
    cur: SurfaceIntegrators,
    dt: f32,
    rain: bool,
    density: f32,
    accum_sec: f32,
    dry_sec: f32,
    melt_sec: f32,
    puddle_thresh: f32,
    snow_cover: f32,
    snow_lies: bool,
    snow_told: bool,
) -> SurfaceIntegrators {
    let mut wet = clamp01_finite(cur.wet);
    let mut sn = clamp01_finite(cur.snow);
    let mut pud = clamp01_finite(cur.puddle);
    if !dt.is_finite() || dt <= 0.0 {
        return SurfaceIntegrators { wet, snow: sn, puddle: pud };
    }
    let d = clamp01_finite(density);
    let accum = if accum_sec.is_finite() && accum_sec > 1e-3 { accum_sec } else { 1e-3 };
    let dry = if dry_sec.is_finite() && dry_sec > 1e-3 { dry_sec } else { 1e-3 };
    let melt = if melt_sec.is_finite() && melt_sec > 1e-3 { melt_sec } else { 1e-3 };
    let th = clamp_finite(puddle_thresh, 0.0, 1.0, 1.0);

    let dw = if rain { d / accum } else { -1.0 / dry };
    wet = clamp01_finite(wet + dw * dt);
    if snow_lies {
        let goal = clamp01_finite(snow_cover);
        sn = if sn < goal {
            min_f32(sn + (if snow_told { 1.0 } else { d }) / accum * dt, goal)
        } else {
            max_f32(sn - dt / accum, goal)
        };
    } else {
        sn = clamp01_finite(sn - (if rain { 3.0 } else { 1.0 }) / melt * dt);
    }
    let fill = if th < 1.0 && wet > th {
        (wet - th) / (1.0 - th) / accum
    } else {
        -0.5 / dry
    };
    pud = clamp01_finite(pud + fill * dt);
    SurfaceIntegrators { wet, snow: sn, puddle: pud }
}

/// Area wetness map square fit (`Weather.MapFit`). Fixes `+Inf` span and `NaN` texelsPerMetre bugs.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn map_fit(extent: EnvVec2, texels_per_metre: f32) -> MapFitOut {
    if !v2_finite(extent) {
        return MapFitOut { size: 0, tpm: 0.0 };
    }
    let span = max_f32(extent.x, extent.y);
    if !(span > 0.0) {
        return MapFitOut { size: 0, tpm: 0.0 };
    }
    let req_tpm = if texels_per_metre.is_finite() && texels_per_metre > 0.1 {
        texels_per_metre
    } else {
        0.1
    };
    let raw_f = ceil_f32(span * req_tpm);
    let raw_i = if !raw_f.is_finite() || raw_f >= (MAP_SIZE_MAX as f32) {
        MAP_SIZE_MAX
    } else if raw_f <= (MAP_SIZE_MIN as f32) {
        MAP_SIZE_MIN
    } else {
        raw_f as i32
    };
    let size = map_clamp_size(raw_i);
    MapFitOut {
        size,
        tpm: (size as f32) / span,
    }
}

/// Bounded soak reflectance multiplier (`Weather.SoakFactor`), floored at `SOAK_FLOOR (0.45)`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn map_soak_factor(lum: f32, k: f32) -> f32 {
    if !k.is_finite() || k <= 0.0 {
        return 1.0;
    }
    let clum = clamp_finite(lum, 1e-3, 0.999, 0.5);
    let k_max = log2_f32(SOAK_FLOOR) / log2_f32(clum);
    let eff_k = if k_max.is_finite() { min_f32(k, k_max) } else { k };
    let out = pow_f32(clum, eff_k);
    if out.is_finite() {
        clamp_f32(out, SOAK_FLOOR, 1.0)
    } else {
        SOAK_FLOOR
    }
}

/// Requested rain splash crown count (`Weather.SplashWanted`), guarded against NaN/overflow/negative.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn splash_wanted(
    impacts: f32,
    is_rain: bool,
    density: f32,
    max_count: i32,
    density_scale: f32,
) -> i32 {
    if !is_rain
        || max_count <= 0
        || !impacts.is_finite()
        || impacts <= 0.0
        || !density.is_finite()
        || density <= 0.0
        || !density_scale.is_finite()
        || density_scale <= 0.0
    {
        return 0;
    }
    let prod = (max_count as f64)
        * (SPLASH_SHARE as f64)
        * (impacts as f64)
        * (density as f64)
        * (density_scale as f64);
    if !prod.is_finite() || prod <= 0.0 {
        return 0;
    }
    let raw = if prod >= (MAX_SPLASHES as f64) {
        MAX_SPLASHES
    } else {
        prod as i32
    };
    splash_clamp_count(raw)
}

/// Advance splash clock wrapped on whole lifetimes (`Weather.SplashTick`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
pub fn splash_tick(splash_t: f32, dt: f32) -> f32 {
    let wrap = SPLASH_LIFE_SEC * (SPLASH_WRAP_SLICES as f32);
    let cur = if splash_t.is_finite() && splash_t >= 0.0 { splash_t } else { 0.0 };
    let safe_dt = if dt.is_finite() && dt > 0.0 { dt } else { 0.0 };
    wrap_f32(cur + safe_dt, wrap)
}

/// Fold disc centre into smoothed velocity (`Weather.SplashVelocity`), fixing NaN poisoning.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn splash_velocity_step(state: &mut SplashVelState, c: EnvVec2, splash_t: f32) -> EnvVec2 {
    if !v2_finite(c) || !splash_t.is_finite() {
        state.vel = EnvVec2::default();
        return state.vel;
    }
    if !v2_finite(state.vel) {
        state.vel = EnvVec2::default();
    }
    let wrap = SPLASH_LIFE_SEC * (SPLASH_WRAP_SLICES as f32);
    let mut dt = splash_t - state.was_t;
    if dt < 0.0 {
        dt += wrap;
    }
    if state.was_t >= 0.0 && v2_finite(state.was_c) && dt > 1e-4 && dt < 0.5 {
        let vx = (c.x - state.was_c.x) / dt;
        let vy = (c.y - state.was_c.y) / dt;
        let speed = sqrt_f32(vx * vx + vy * vy);
        if !speed.is_finite() || speed > SPLASH_VEL_MAX {
            state.vel = EnvVec2::default();
        } else {
            let alpha = clamp01_finite(dt / SPLASH_VEL_TAU);
            state.vel = EnvVec2 {
                x: lerp_f32(state.vel.x, vx, alpha),
                y: lerp_f32(state.vel.y, vy, alpha),
            };
        }
    } else if dt >= 0.5 || !dt.is_finite() {
        state.vel = EnvVec2::default();
    }
    state.was_c = c;
    state.was_t = splash_t;
    state.vel
}

/// How far out `rel` lies in a print's outline, 1 on it: toe and heel lobes smoothly joined across the arch.
/// `PRINT_RADIUS_NONE` for an outline with no size.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn track_print_radius(rel: EnvVec2, heading: EnvVec2, shape: &PrintShapePod) -> f32 {
    if !v2_finite(rel)
        || !v2_finite(heading)
        || !shape.toe_len.is_finite()
        || !shape.toe_wide.is_finite()
        || shape.toe_len <= 1e-6
        || shape.toe_wide <= 1e-6
    {
        return PRINT_RADIUS_NONE;
    }
    let along = rel.x * heading.x + rel.y * heading.y;
    let across = heading.y * rel.x - heading.x * rel.y;
    let lobe = |a: f32, c: f32, len: f32, wide: f32| -> f32 {
        let al = a / len;
        let cw = c / wide;
        sqrt_f32(al * al + cw * cw)
    };
    let mut r = lobe(along - shape.toe_at, across, shape.toe_len, shape.toe_wide);
    if (shape.toe_at != shape.heel_at || shape.toe_len != shape.heel_len || shape.toe_wide != shape.heel_wide)
        && shape.heel_len.is_finite()
        && shape.heel_wide.is_finite()
        && shape.heel_len > 1e-6
        && shape.heel_wide > 1e-6
    {
        let r_heel = lobe(along - shape.heel_at, across, shape.heel_len, shape.heel_wide);
        let blend = clamp01_finite(0.5 + 0.5 * (r_heel - r) / PRINT_ARCH_SMOOTH);
        r = r_heel + (r - r_heel) * blend - PRINT_ARCH_SMOOTH * blend * (1.0 - blend);
    }
    r
}

/// Footprint sole/pad depth in `0..=1` (`Weather.PrintDepth`), its wall sloping over the outer 60% of the outline.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn track_print_depth(rel: EnvVec2, heading: EnvVec2, shape: &PrintShapePod) -> f32 {
    1.0 - smoothstep_f32(PRINT_FLAT_RADIUS, 1.0, track_print_radius(rel, heading, shape))
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
pub fn track_pack_tag_f32(tx: i32, ty: i32, kind: u8) -> f32 {
    if tx < -TRACK_TILE_BIAS
        || tx > TRACK_TILE_MASK - TRACK_TILE_BIAS
        || ty < -TRACK_TILE_BIAS
        || ty > TRACK_TILE_MASK - TRACK_TILE_BIAS
    {
        let bx = ((tx.wrapping_add(TRACK_TILE_BIAS)) & TRACK_TILE_MASK) as u32;
        let by = ((ty.wrapping_add(TRACK_TILE_BIAS)) & TRACK_TILE_MASK) as u32;
        let bk = (kind & 7u8) as u32;
        return (bx | (by << 10) | (bk << 20)) as f32;
    }
    track_pack_tag_u32(tx, ty, kind) as f32
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
pub fn track_unpack_tag_f32(tag_float: f32) -> TrackTagUnpacked {
    let raw = if tag_float.is_finite() && tag_float >= 0.0 && tag_float < 16_777_216.0 {
        tag_float as u32
    } else {
        0u32
    };
    track_unpack_tag_u32(raw)
}

/// How much of the print in texel `e` has not filled in yet, 0..1, on the clock of its kind.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn track_texel_left(e: &TrackTexelPod, clock: &TrackClockPod) -> f32 {
    if !e.depth.is_finite() || e.depth <= 0.0 || !e.stamp.is_finite() {
        return 0.0;
    }
    let age = if track_unpack_tag_f32(e.tag).kind == PRINT_KIND_WEATHER_SNOW {
        clock.snow_fill - e.stamp
    } else {
        (clock.now - e.stamp) * max_f32(clock.rate, 0.0)
    };
    if age.is_finite() {
        clamp01_finite(1.0 - age)
    } else {
        0.0
    }
}

/// True when `e` was pressed at tile `(tx, ty)`, on the floor at height `world_z`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
pub fn track_texel_at(e: &TrackTexelPod, tx: i32, ty: i32, world_z: f32) -> bool {
    let u = track_unpack_tag_f32(e.tag);
    u.tx == tx && u.ty == ty && abs_f32(world_z - e.foot_z) <= TRACK_Z_TOL
}

/// What track texel `e` shows at tile `(tx, ty)` and height `world_z` (`Weather.TexelShows`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn track_texel_shows(
    e: &TrackTexelPod,
    tx: i32,
    ty: i32,
    world_z: f32,
    clock: &TrackClockPod,
) -> f32 {
    let left = track_texel_left(e, clock);
    if left <= 0.0 || !track_texel_at(e, tx, ty, world_z) {
        return 0.0;
    }
    track_depth_rim(e.depth).0 * left
}

/// Whether a foot at height `foot_z` may take texel `e` at `(gx, gy)`: always on its own tile and floor, and elsewhere
/// when that print has filled in or lies farther from `focus`, so a step one period away never erases the trail at the
/// player's feet.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn track_texel_may_take(
    e: &TrackTexelPod,
    addr: &TrackTexelAddr,
    gx: i32,
    gy: i32,
    foot_z: f32,
    clock: &TrackClockPod,
    focus: EnvVec2,
) -> bool {
    if track_texel_left(e, clock) <= 0.0
        || !e.foot_z.is_finite()
        || track_texel_at(e, addr.tx, addr.ty, foot_z)
    {
        return true;
    }
    let old = track_unpack_tag_f32(e.tag);
    let far2 = |x: i32, y: i32| -> f32 {
        let tpm = (TRACK_SIZE as f32) / TRACK_PERIOD_M;
        let dx = ((x as f32) + 0.5) / tpm - focus.x;
        let dy = ((y as f32) + 0.5) / tpm - focus.y;
        dx * dx + dy * dy
    };
    far2(old.tx * TRACK_SIZE + addr.lx, old.ty * TRACK_SIZE + addr.ly) > far2(gx, gy)
}

/// Stamp one unwrapped texel `(gx, gy)` into the `1024^2` track buffer (`Weather.StampTexel`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn track_stamp_texel(
    texels: &mut [TrackTexelPod],
    gx: i32,
    gy: i32,
    depth: f32,
    clock: &TrackClockPod,
    focus: EnvVec2,
    foot_z: f32,
    kind: u8,
    lo: &mut i32,
    hi: &mut i32,
) -> bool {
    if texels.len() < TRACK_CELLS
        || !depth.is_finite()
        || depth <= 0.0
        || !clock.now.is_finite()
        || !clock.rate.is_finite()
        || !foot_z.is_finite()
        || !v2_finite(focus)
    {
        return false;
    }
    let addr = track_texel_addr(gx, gy);
    if addr.valid == 0 {
        return false;
    }
    let idx = addr.index as usize;
    let e = texels[idx];
    if depth < track_texel_shows(&e, addr.tx, addr.ty, foot_z, clock)
        || !track_texel_may_take(&e, &addr, gx, gy, foot_z, clock, focus)
    {
        return false;
    }
    texels[idx] = TrackTexelPod {
        depth: min_f32(depth, 1.0),
        stamp: clock.now,
        tag: track_pack_tag_f32(addr.tx, addr.ty, kind),
        foot_z,
    };
    if gy < *lo {
        *lo = gy;
    }
    if gy > *hi {
        *hi = gy;
    }
    true
}

/// Metres from the foot's centre past which no lobe of `shape` reaches.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn track_shape_reach(shape: &PrintShapePod) -> f32 {
    max_f32(
        max_f32(shape.toe_at + shape.toe_len, shape.heel_len - shape.heel_at),
        max_f32(shape.toe_wide, shape.heel_wide),
    )
}

/// Stamp a full `PrintShapePod` into the `1024^2` track field (`Weather.Print`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn track_print_shape(
    texels: &mut [TrackTexelPod],
    at: EnvVec2,
    heading: EnvVec2,
    clock: &TrackClockPod,
    focus: EnvVec2,
    shape: &PrintShapePod,
    foot_z: f32,
    kind: u8,
    lo: &mut i32,
    hi: &mut i32,
) {
    if texels.len() < TRACK_CELLS || !v2_finite(at) || !v2_finite(heading) || !v2_finite(focus) {
        return;
    }
    let reach = track_shape_reach(shape);
    if !reach.is_finite() || reach <= 0.0 {
        return;
    }
    let tpm = (TRACK_SIZE as f32) / TRACK_PERIOD_M;
    let cx_f = floor_f32(at.x * tpm);
    let cy_f = floor_f32(at.y * tpm);
    if !cx_f.is_finite() || !cy_f.is_finite() || abs_f32(cx_f) > 5e5 || abs_f32(cy_f) > 5e5 {
        return;
    }
    let cx = cx_f as i32;
    let cy = cy_f as i32;
    let r = min_f32(ceil_f32(reach * tpm) + 1.0, 256.0) as i32;
    let mut gy = cy - r;
    while gy <= cy + r {
        let mut gx = cx - r;
        while gx <= cx + r {
            let rel = EnvVec2 {
                x: ((gx as f32) + 0.5) / tpm - at.x,
                y: ((gy as f32) + 0.5) / tpm - at.y,
            };
            let d = track_print_depth(rel, heading, shape);
            if d > 0.01 {
                let _ = track_stamp_texel(texels, gx, gy, d, clock, focus, foot_z, kind, lo, hi);
            }
            gx += 1;
        }
        gy += 1;
    }
}

/// Compact live wet footfall splash ring entries into `out_live` with `w = age` (`Weather.FootLive`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn track_foot_live(
    ring: &[EnvVec4],
    now: f32,
    foot_splash_on: bool,
    out_live: &mut [EnvVec4],
) -> usize {
    if !foot_splash_on || !now.is_finite() {
        return 0;
    }
    let max_age = FOOT_LIFE_SEC + FOOT_STAGGER_SEC;
    let cap = ring.len().min(FOOT_MAX).min(out_live.len());
    let mut n = 0usize;
    for item in ring.iter().take(cap) {
        if !item.w.is_finite() {
            continue;
        }
        let age = now - item.w;
        if age >= 0.0 && age < max_age {
            out_live[n] = EnvVec4 {
                x: item.x,
                y: item.y,
                z: item.z,
                w: age,
            };
            n += 1;
        }
    }
    n
}

/// Mark planted feet along the flattest valid ground line (`Weather.Feet.Plant`), NaN-safe.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn feet_plant(feet: &mut [FootPod], centre: f32, ground: f32) -> bool {
    if feet.is_empty() || !centre.is_finite() || !ground.is_finite() {
        for f in feet.iter_mut() {
            f.down = 0;
        }
        return false;
    }
    let grade_of = |feet: &[FootPod], c: isize| -> Option<f32> {
        if c < 0 {
            return Some(0.0);
        }
        let f = feet[c as usize];
        if !f.along.is_finite() || !f.low.is_finite() {
            return None;
        }
        let run = f.along - centre;
        if abs_f32(run) < GRADE_RUN_MIN {
            return None;
        }
        let g = (f.low - ground) / run;
        if g.is_finite() && abs_f32(g) <= GRADE_MAX {
            Some(g)
        } else {
            None
        }
    };
    let planted_count = |feet: &[FootPod], g: f32| -> i32 {
        let mut n = 0i32;
        for f in feet {
            if !f.along.is_finite() || !f.low.is_finite() {
                return 0;
            }
            let over = f.low - ground - g * (f.along - centre);
            if over < -PLANTED_TOL {
                return 0;
            }
            if over < PLANTED_TOL {
                n += 1;
            }
        }
        n
    };
    let len = feet.len() as isize;
    let mut most = 0i32;
    let mut c: isize = -1;
    while c < len {
        if let Some(g) = grade_of(feet, c) {
            let cnt = planted_count(feet, g);
            if cnt > most {
                most = cnt;
            }
        }
        c += 1;
    }
    let need = if most < STANCE_FEET { most } else { STANCE_FEET };
    let mut found = false;
    let mut best_grade = 0.0f32;
    c = -1;
    while c < len && need > 0 {
        if let Some(g) = grade_of(feet, c) {
            if planted_count(feet, g) >= need && (!found || abs_f32(g) < abs_f32(best_grade)) {
                found = true;
                best_grade = g;
            }
        }
        c += 1;
    }
    if found {
        for f in feet.iter_mut() {
            let ok = f.low.is_finite()
                && f.along.is_finite()
                && (f.low - ground - best_grade * (f.along - centre)) < PLANTED_TOL;
            f.down = u8::from(ok);
        }
        return true;
    }
    let mut low = f32::MAX;
    for f in feet.iter() {
        if f.low.is_finite() && f.low < low {
            low = f.low;
        }
    }
    if low == f32::MAX || abs_f32(low - ground) > GROUND_DRIFT_MAX {
        for f in feet.iter_mut() {
            f.down = 0;
        }
        return false;
    }
    for f in feet.iter_mut() {
        f.down = u8::from(f.low.is_finite() && (f.low - low) < PLANTED_TOL);
    }
    true
}

/// Closest point in XY on triangle `(a, b, c)` returning `(d2, interpolated_z)` (`Weather.Feet.ClosestPointOnTri2D`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn feet_closest_point_on_tri_2d(
    px: f32,
    py: f32,
    a: EnvVec3,
    b: EnvVec3,
    c: EnvVec3,
) -> ClosestTriOut {
    if !px.is_finite() || !py.is_finite() || !v3_finite(a) || !v3_finite(b) || !v3_finite(c) {
        return ClosestTriOut { d2: f32::MAX, z: 0.0 };
    }
    let closest_seg = |p0: EnvVec3, p1: EnvVec3| -> ClosestTriOut {
        let ex = p1.x - p0.x;
        let ey = p1.y - p0.y;
        let len_sq = ex * ex + ey * ey;
        if len_sq <= 1e-12 {
            let dx0 = px - p0.x;
            let dy0 = py - p0.y;
            return ClosestTriOut {
                d2: dx0 * dx0 + dy0 * dy0,
                z: min_f32(p0.z, p1.z),
            };
        }
        let t = clamp01_finite(((px - p0.x) * ex + (py - p0.y) * ey) / len_sq);
        let dx = px - (p0.x + ex * t);
        let dy = py - (p0.y + ey * t);
        ClosestTriOut {
            d2: dx * dx + dy * dy,
            z: p0.z + (p1.z - p0.z) * t,
        }
    };

    let abx = b.x - a.x;
    let aby = b.y - a.y;
    let acx = c.x - a.x;
    let acy = c.y - a.y;
    if abs_f32(abx * acy - aby * acx) < 1e-9 {
        let mut best = closest_seg(a, b);
        let bc = closest_seg(b, c);
        if bc.d2 < best.d2 - 1e-9 || (abs_f32(bc.d2 - best.d2) <= 1e-9 && bc.z < best.z) {
            best = bc;
        }
        let ca = closest_seg(c, a);
        if ca.d2 < best.d2 - 1e-9 || (abs_f32(ca.d2 - best.d2) <= 1e-9 && ca.z < best.z) {
            best = ca;
        }
        return best;
    }

    let apx = px - a.x;
    let apy = py - a.y;
    let d1 = abx * apx + aby * apy;
    let d2v = acx * apx + acy * apy;
    if d1 <= 0.0 && d2v <= 0.0 {
        return ClosestTriOut { d2: apx * apx + apy * apy, z: a.z };
    }

    let bpx = px - b.x;
    let bpy = py - b.y;
    let d3 = abx * bpx + aby * bpy;
    let d4 = acx * bpx + acy * bpy;
    if d3 >= 0.0 && d4 <= d3 {
        return ClosestTriOut { d2: bpx * bpx + bpy * bpy, z: b.z };
    }

    let vc = d1 * d4 - d3 * d2v;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        let v = if d1 != d3 { d1 / (d1 - d3) } else { 0.0 };
        let dx = px - (a.x + v * abx);
        let dy = py - (a.y + v * aby);
        return ClosestTriOut { d2: dx * dx + dy * dy, z: a.z + v * (b.z - a.z) };
    }

    let cpx = px - c.x;
    let cpy = py - c.y;
    let d5 = abx * cpx + aby * cpy;
    let d6 = acx * cpx + acy * cpy;
    if d6 >= 0.0 && d5 <= d6 {
        return ClosestTriOut { d2: cpx * cpx + cpy * cpy, z: c.z };
    }

    let vb = d5 * d2v - d1 * d6;
    if vb <= 0.0 && d2v >= 0.0 && d6 <= 0.0 {
        let w = if d2v != d6 { d2v / (d2v - d6) } else { 0.0 };
        let dx = px - (a.x + w * acx);
        let dy = py - (a.y + w * acy);
        return ClosestTriOut { d2: dx * dx + dy * dy, z: a.z + w * (c.z - a.z) };
    }

    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        let denom_edge = (d4 - d3) + (d5 - d6);
        let w = if denom_edge != 0.0 { (d4 - d3) / denom_edge } else { 0.0 };
        let dx = px - (b.x + w * (c.x - b.x));
        let dy = py - (b.y + w * (c.y - b.y));
        return ClosestTriOut { d2: dx * dx + dy * dy, z: b.z + w * (c.z - b.z) };
    }

    let denom = va + vb + vc;
    if denom <= 1e-12 || !denom.is_finite() {
        return ClosestTriOut {
            d2: apx * apx + apy * apy,
            z: min_f32(a.z, min_f32(b.z, c.z)),
        };
    }
    let inv = 1.0 / denom;
    let bv = vb * inv;
    let bw = vc * inv;
    let bu = 1.0 - bv - bw;
    ClosestTriOut {
        d2: 0.0,
        z: bu * a.z + bv * b.z + bw * c.z,
    }
}
