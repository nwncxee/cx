//! Air Area & Places (`Alloy/Air/AirArea`, `AirPlaces`): Verus-verified tile count/coordinate
//! arithmetic, terrain tag & place-name parsers, `cx.air.*` variable parsers, stock tileset tables,
//! biome precedence resolution, monotonic area-epoch state transitions, and float clamp helpers.

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

use crate::math::clamp_f32;
use crate::services::sound::{FLAG_INTERIOR, FLAG_NATURAL, FLAG_UNDERGROUND};

use super::types::*;

// ===========================================================================
// AirArea & AirPlaces (Verus-verified parsers, precedence, epochs)
// ===========================================================================

/// Checked area tile count (`tile_w * tile_h`) guarded against negative dimensions and i32 overflow.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        (tile_w <= 0 || tile_h <= 0 || tile_w > AIR_MAX_TILE_DIM || tile_h > AIR_MAX_TILE_DIM) ==> r == 0,
        (tile_w > 0 && tile_h > 0 && tile_w <= AIR_MAX_TILE_DIM && tile_h <= AIR_MAX_TILE_DIM)
            ==> (r == (tile_w as u32) * (tile_h as u32) && r <= (AIR_MAX_TILE_DIM as u32) * (AIR_MAX_TILE_DIM as u32)),
))]
pub fn air_tile_count(tile_w: i32, tile_h: i32) -> u32 {
    if tile_w <= 0 || tile_h <= 0 || tile_w > AIR_MAX_TILE_DIM || tile_h > AIR_MAX_TILE_DIM {
        return 0;
    }
    let w = tile_w as u32;
    let h = tile_h as u32;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(w <= 1024u32 && h <= 1024u32);
        assert(w * h <= 1024u32 * 1024u32) by(nonlinear_arith)
            requires w <= 1024u32, h <= 1024u32;
    }
    w * h
}

/// Map linear tile index `idx` into `(col, row)` for an area of width `tile_w > 0`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        tile_w > 0,
    ensures
        r.0 < tile_w,
        r.1 * tile_w + r.0 == idx,
))]
pub fn air_tile_coords(idx: u32, tile_w: u32) -> (u32, u32) {
    let col = idx % tile_w;
    let row = idx / tile_w;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(row * tile_w + col == idx) by(nonlinear_arith)
            requires tile_w > 0u32, col == idx % tile_w, row == idx / tile_w;
    }
    (col, row)
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == spec_ascii_lower(b),
))]
const fn ascii_lower(b: u8) -> u8 {
    if b >= b'A' && b <= b'Z' {
        b + 32
    } else {
        b
    }
}

/// ASCII case-insensitive equality of `a[start..end]` against an already-lowercase literal byte slice.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(eq =>
    requires
        start <= end,
        end <= a.len(),
    ensures
        eq <==> (end - start == lower_b.len()
            && forall|k: int| 0 <= k < (end - start) as int ==> spec_ascii_lower(a@[start as int + k]) == lower_b@[k]),
))]
fn eq_ascii_lower_range(a: &[u8], start: usize, end: usize, lower_b: &[u8]) -> bool {
    let len = end - start;
    if len != lower_b.len() {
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
                end <= a.len(),
                len == lower_b.len(),
                forall|k: int| 0 <= k < i as int ==> spec_ascii_lower(a@[start as int + k]) == lower_b@[k],
            ]);
            verus_builtin::decreases(len - i);
        });
        if ascii_lower(a[start + i]) != lower_b[i] {
            return false;
        }
        i += 1;
    }
    true
}

/// Strip ASCII spaces/tabs/CR/LF from both ends of `s`, returning `(lo, hi)` bounds.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.0 <= r.1 && r.1 <= s.len(),
))]
fn trim_ascii_bounds(s: &[u8]) -> (usize, usize) {
    let n = s.len();
    let mut lo: usize = 0;
    while lo < n && (s[lo] == b' ' || s[lo] == b'\t' || s[lo] == b'\r' || s[lo] == b'\n') {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([lo <= n, n == s.len()]);
            verus_builtin::decreases(n - lo);
        });
        lo += 1;
    }
    let mut hi: usize = n;
    while hi > lo && (s[hi - 1] == b' ' || s[hi - 1] == b'\t' || s[hi - 1] == b'\r' || s[hi - 1] == b'\n') {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([lo <= hi, hi <= n, n == s.len()]);
            verus_builtin::decreases(hi - lo);
        });
        hi -= 1;
    }
    (lo, hi)
}

/// Match a `.set` terrain tag against `want_lower` (case-insensitive, stripping one optional trailing `+`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        tag.len() == 0 ==> !ok,
))]
pub fn air_terrain_matches(tag: &[u8], want_lower: &[u8]) -> bool {
    let n = tag.len();
    if n == 0 {
        return false;
    }
    let end = if tag[n - 1] == b'+' { n - 1 } else { n };
    eq_ascii_lower_range(tag, 0, end, want_lower)
}

/// Classify a tile corner terrain tag (`trees`/`forest` -> bit 0, `desert` -> bit 1,
/// `swamp`/`marsh`/`bog`/`mire` -> bit 2, `lava` -> bit 3, `water` -> bit 4, `snow` -> bit 5).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(bits =>
    ensures
        bits <= 63u8,
))]
pub fn air_classify_corner_tag(tag: &[u8]) -> u8 {
    let mut bits: u8 = 0;
    if air_terrain_matches(tag, b"trees") || air_terrain_matches(tag, b"forest") {
        bits += 1u8;
    }
    if air_terrain_matches(tag, b"desert") {
        bits += 2u8;
    }
    if air_terrain_matches(tag, b"swamp")
        || air_terrain_matches(tag, b"marsh")
        || air_terrain_matches(tag, b"bog")
        || air_terrain_matches(tag, b"mire")
    {
        bits += 4u8;
    }
    if air_terrain_matches(tag, b"lava") {
        bits += 8u8;
    }
    if air_terrain_matches(tag, b"water") {
        bits += 16u8;
    }
    if air_terrain_matches(tag, b"snow") {
        bits += 32u8;
    }
    bits
}

/// True iff an edge terrain tag marks adjacent outdoor water (`stream`, `river`, `dock`, `sandbank`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        tag.len() == 0 ==> !ok,
))]
pub fn air_is_water_edge_tag(tag: &[u8]) -> bool {
    air_terrain_matches(tag, b"stream")
        || air_terrain_matches(tag, b"river")
        || air_terrain_matches(tag, b"dock")
        || air_terrain_matches(tag, b"sandbank")
}

/// Parse an `air.place` / `cx_airplace.2da` place token (ASCII case-insensitive, whitespace trimmed).
/// Returns `0..=9` for concrete `AirPlace`, `AIR_TOKEN_WINTER (10)` for `"winter"`,
/// `AIR_TOKEN_AUTO (11)` for `"auto"`, or `AIR_TOKEN_UNKNOWN (255)`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r < AIR_PLACE_COUNT || r == AIR_TOKEN_WINTER || r == AIR_TOKEN_AUTO || r == AIR_TOKEN_UNKNOWN,
))]
pub fn air_parse_place_token(raw: &[u8]) -> u8 {
    let (lo, hi) = trim_ascii_bounds(raw);
    if eq_ascii_lower_range(raw, lo, hi, b"none") {
        AIR_PLACE_NONE
    } else if eq_ascii_lower_range(raw, lo, hi, b"crypt") {
        AIR_PLACE_CRYPT
    } else if eq_ascii_lower_range(raw, lo, hi, b"city") {
        AIR_PLACE_CITY
    } else if eq_ascii_lower_range(raw, lo, hi, b"forest") {
        AIR_PLACE_FOREST
    } else if eq_ascii_lower_range(raw, lo, hi, b"meadow") {
        AIR_PLACE_MEADOW
    } else if eq_ascii_lower_range(raw, lo, hi, b"desert") {
        AIR_PLACE_DESERT
    } else if eq_ascii_lower_range(raw, lo, hi, b"frost") {
        AIR_PLACE_FROST
    } else if eq_ascii_lower_range(raw, lo, hi, b"ash") {
        AIR_PLACE_ASH
    } else if eq_ascii_lower_range(raw, lo, hi, b"swamp") {
        AIR_PLACE_SWAMP
    } else if eq_ascii_lower_range(raw, lo, hi, b"coastal") {
        AIR_PLACE_COASTAL
    } else if eq_ascii_lower_range(raw, lo, hi, b"winter") {
        AIR_TOKEN_WINTER
    } else if eq_ascii_lower_range(raw, lo, hi, b"auto") {
        AIR_TOKEN_AUTO
    } else {
        AIR_TOKEN_UNKNOWN
    }
}

/// Stock tileset default place token matching `AirPlaces.Defaults`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r < AIR_PLACE_COUNT || r == AIR_TOKEN_WINTER || r == AIR_TOKEN_UNKNOWN,
))]
pub fn air_default_tileset_token(tileset: &[u8]) -> u8 {
    let (lo, hi) = trim_ascii_bounds(tileset);
    if eq_ascii_lower_range(tileset, lo, hi, b"tcn01") || eq_ascii_lower_range(tileset, lo, hi, b"tcm02") {
        AIR_PLACE_CITY
    } else if eq_ascii_lower_range(tileset, lo, hi, b"ttd01") {
        AIR_PLACE_DESERT
    } else if eq_ascii_lower_range(tileset, lo, hi, b"tti01") {
        AIR_PLACE_FROST
    } else if eq_ascii_lower_range(tileset, lo, hi, b"tii01") {
        AIR_PLACE_ASH
    } else if eq_ascii_lower_range(tileset, lo, hi, b"tds01") {
        AIR_PLACE_SWAMP
    } else if eq_ascii_lower_range(tileset, lo, hi, b"tss13") {
        AIR_PLACE_COASTAL
    } else if eq_ascii_lower_range(tileset, lo, hi, b"tin01")
        || eq_ascii_lower_range(tileset, lo, hi, b"tni01")
        || eq_ascii_lower_range(tileset, lo, hi, b"tic01")
        || eq_ascii_lower_range(tileset, lo, hi, b"tni02")
        || eq_ascii_lower_range(tileset, lo, hi, b"twc03")
        || eq_ascii_lower_range(tileset, lo, hi, b"tsw01")
        || eq_ascii_lower_range(tileset, lo, hi, b"dag01")
    {
        AIR_PLACE_NONE
    } else if eq_ascii_lower_range(tileset, lo, hi, b"trs02") {
        AIR_TOKEN_WINTER
    } else {
        AIR_TOKEN_UNKNOWN
    }
}

/// True iff `tileset` is one of the 8 stock subterranean/crypt/cave tilesets (`AirPlaces.CryptTilesets`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        tileset.len() == 0 ==> !ok,
))]
pub fn air_is_crypt_tileset(tileset: &[u8]) -> bool {
    let (lo, hi) = trim_ascii_bounds(tileset);
    if lo == hi {
        return false;
    }
    eq_ascii_lower_range(tileset, lo, hi, b"tdc01")
        || eq_ascii_lower_range(tileset, lo, hi, b"tde01")
        || eq_ascii_lower_range(tileset, lo, hi, b"tdm01")
        || eq_ascii_lower_range(tileset, lo, hi, b"tdr01")
        || eq_ascii_lower_range(tileset, lo, hi, b"tdt01")
        || eq_ascii_lower_range(tileset, lo, hi, b"tdb01")
        || eq_ascii_lower_range(tileset, lo, hi, b"tdi01")
        || eq_ascii_lower_range(tileset, lo, hi, b"ttu01")
}

/// True iff ARE flags represent an indoor area (`FlagInterior | FlagUnderground`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> spec_air_is_indoor(flags),
))]
pub const fn air_is_indoor(flags: u32) -> bool {
    (flags & (FLAG_INTERIOR | FLAG_UNDERGROUND)) != 0
}

/// True iff ARE flags classify as cave rock (`SoundScene.Material(flags) == SoundScene.CaveRock`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> spec_air_is_cave(flags),
))]
pub const fn air_is_cave(flags: u32) -> bool {
    (flags & FLAG_NATURAL) != 0 && (flags & (FLAG_INTERIOR | FLAG_UNDERGROUND)) != 0
}

/// Resolve the place inferred solely from an area's terrain features (`AirPlaces.Featured`).
/// Uses overflow-free half-threshold test `k >= total - k` instead of `k * 2 >= total`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(place =>
    ensures
        place < AIR_PLACE_COUNT,
        summary.has_lava != 0 ==> place == AIR_PLACE_ASH,
        (summary.has_lava == 0 && spec_air_is_indoor(flags))
            ==> (place == AIR_PLACE_CRYPT || place == AIR_PLACE_NONE),
        (summary.has_lava == 0 && !spec_air_is_indoor(flags) && summary.tile_count == 0)
            ==> place == AIR_PLACE_MEADOW,
))]
pub fn air_resolve_featured(
    flags: u32,
    is_crypt_tileset: bool,
    summary: &AirTileSummary,
) -> u8 {
    if summary.has_lava != 0 {
        return AIR_PLACE_ASH;
    }
    if air_is_indoor(flags) {
        let underground_or_natural = (flags & (FLAG_UNDERGROUND | FLAG_NATURAL)) != 0;
        return if underground_or_natural || is_crypt_tileset {
            AIR_PLACE_CRYPT
        } else {
            AIR_PLACE_NONE
        };
    }
    let count = summary.tile_count;
    if count == 0 {
        return AIR_PLACE_MEADOW;
    }
    if summary.tree_tiles >= count || summary.tree_tiles >= count - summary.tree_tiles {
        return AIR_PLACE_FOREST;
    }
    if summary.desert_tiles >= count || summary.desert_tiles >= count - summary.desert_tiles {
        return AIR_PLACE_DESERT;
    }
    if summary.swamp_tiles >= count || summary.swamp_tiles >= count - summary.swamp_tiles {
        return AIR_PLACE_SWAMP;
    }
    AIR_PLACE_MEADOW
}

/// Resolve an area's complete `AirLook` with strict precedence:
/// `held_token (if enforced & concrete) > table_token (if concrete) > featured`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.place < AIR_PLACE_COUNT,
        r.winter <= 1u8,
        r.water <= 1u8,
        r.cave <= 1u8,
        (held_enforced && held_token < AIR_PLACE_COUNT) ==> r.place == held_token,
        (!(held_enforced && held_token < AIR_PLACE_COUNT) && table_token < AIR_PLACE_COUNT)
            ==> r.place == table_token,
        (table_token == AIR_TOKEN_WINTER || summary.has_snow != 0) <==> r.winter == 1u8,
        (!spec_air_is_indoor(flags) && (summary.has_water_corner != 0 || summary.has_water_edge != 0))
            <==> r.water == 1u8,
        spec_air_is_cave(flags) <==> r.cave == 1u8,
))]
pub fn air_resolve_look(
    flags: u32,
    is_crypt_tileset: bool,
    held_enforced: bool,
    held_token: u8,
    table_token: u8,
    summary: &AirTileSummary,
) -> AirLookResult {
    let indoor = air_is_indoor(flags);
    let cave = if air_is_cave(flags) { 1u8 } else { 0u8 };
    let water = if !indoor && (summary.has_water_corner != 0 || summary.has_water_edge != 0) {
        1u8
    } else {
        0u8
    };
    let winter = if table_token == AIR_TOKEN_WINTER || summary.has_snow != 0 {
        1u8
    } else {
        0u8
    };
    let place = if held_enforced && held_token < AIR_PLACE_COUNT {
        held_token
    } else if table_token < AIR_PLACE_COUNT {
        table_token
    } else {
        air_resolve_featured(flags, is_crypt_tileset, summary)
    };
    AirLookResult {
        place,
        winter,
        water,
        cave,
    }
}

/// Parse `cx.air.quality` variable value (`low`, `medium`, `high`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == AIR_QUALITY_LOW
            || r == AIR_QUALITY_MEDIUM
            || r == AIR_QUALITY_HIGH
            || r == AIR_QUALITY_INVALID,
))]
pub fn air_parse_cx_quality(raw: &[u8]) -> u8 {
    let (lo, hi) = trim_ascii_bounds(raw);
    if eq_ascii_lower_range(raw, lo, hi, b"low") {
        AIR_QUALITY_LOW
    } else if eq_ascii_lower_range(raw, lo, hi, b"medium") {
        AIR_QUALITY_MEDIUM
    } else if eq_ascii_lower_range(raw, lo, hi, b"high") {
        AIR_QUALITY_HIGH
    } else {
        AIR_QUALITY_INVALID
    }
}

/// Parse a `cx.air.*` boolean variable (`1`/`true`/`on`/`yes` -> `1`, `0`/`false`/`off`/`no` -> `0`, else `255`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == 0u8 || r == 1u8 || r == 255u8,
))]
pub fn air_parse_cx_bool(raw: &[u8]) -> u8 {
    let (lo, hi) = trim_ascii_bounds(raw);
    if eq_ascii_lower_range(raw, lo, hi, b"1")
        || eq_ascii_lower_range(raw, lo, hi, b"true")
        || eq_ascii_lower_range(raw, lo, hi, b"on")
        || eq_ascii_lower_range(raw, lo, hi, b"yes")
    {
        1
    } else if eq_ascii_lower_range(raw, lo, hi, b"0")
        || eq_ascii_lower_range(raw, lo, hi, b"false")
        || eq_ascii_lower_range(raw, lo, hi, b"off")
        || eq_ascii_lower_range(raw, lo, hi, b"no")
    {
        0
    } else {
        255
    }
}

/// Construct a fresh `AirAreaEpochState` starting at epoch `1` (`has_loaded == 0`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(st =>
    ensures
        st.epoch == 1u64,
        st.has_loaded == 0u8,
        st.table_ready == 0u8,
        st.flags == 0u32,
        st.tile_count == 0u32,
        st.trunk_count == 0u32,
))]
pub const fn air_epoch_state_new() -> AirAreaEpochState {
    AirAreaEpochState {
        epoch: 1,
        has_loaded: 0,
        table_ready: 0,
        _pad: [0; 2],
        flags: 0,
        tile_count: 0,
        trunk_count: 0,
    }
}

/// Transition `AirAreaEpochState` on area enter: advances epoch strictly (below `u64::MAX`),
/// sets `has_loaded = 1`, and records the new area's metadata.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ep =>
    requires
        old(st).epoch > 0u64,
        old(st).epoch < u64::MAX,
    ensures
        final(st).epoch == old(st).epoch + 1u64,
        final(st).has_loaded == 1u8,
        final(st).table_ready == old(st).table_ready,
        final(st).flags == flags,
        final(st).tile_count == tile_count,
        final(st).trunk_count == trunk_count,
        ep == final(st).epoch,
))]
pub fn air_epoch_enter(
    st: &mut AirAreaEpochState,
    flags: u32,
    tile_count: u32,
    trunk_count: u32,
) -> u64 {
    st.epoch += 1;
    st.has_loaded = 1;
    st.flags = flags;
    st.tile_count = tile_count;
    st.trunk_count = trunk_count;
    st.epoch
}

/// Reset `AirAreaEpochState` on area edge/leave: clears per-area fields and advances epoch.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ep =>
    requires
        old(st).epoch > 0u64,
        old(st).epoch < u64::MAX,
    ensures
        final(st).epoch == old(st).epoch + 1u64,
        final(st).has_loaded == 0u8,
        final(st).flags == 0u32,
        final(st).tile_count == 0u32,
        final(st).trunk_count == 0u32,
        ep == final(st).epoch,
))]
pub fn air_epoch_reset(st: &mut AirAreaEpochState) -> u64 {
    st.epoch += 1;
    st.has_loaded = 0;
    st.flags = 0;
    st.tile_count = 0;
    st.trunk_count = 0;
    st.epoch
}

// ===========================================================================
// Air Float Helper (External to Verus)
// ===========================================================================

/// Clamp `cx.air.dust` into `[0.0, 2.0]` (NaN/Inf -> default `1.0`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn air_clamp_dust(v: f32) -> f32 {
    if v.is_finite() { clamp_f32(v, 0.0, 2.0) } else { 1.0 }
}
