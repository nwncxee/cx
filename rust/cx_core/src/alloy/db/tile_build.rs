//! Verus-verified `TileBuild`, `TileBuild.Stitch`, and `TileHlod` integer geometry,
//! index validation, tag encoding, settle state machine, and NaN/Inf-safe coordinate math
//! (`managed/Alloy/Db/TileBuild.cs`, `TileBuild.Stitch.cs`, `TileHlod.cs`).

use crate::math::{abs_f32, ceil_f32, floor_f32};

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

use super::types::{
    HlodChunkCoord, HlodSettleAction, HlodSettleState, HlodTagDecoded, TileGridCoord,
    TileOrientCosSin, TilePosF32, HLOD_CHUNK_MAX, HLOD_CHUNK_MIN, HLOD_MAX_BUCKET_VERTS,
    HLOD_MIN_CHUNK_TRIS, HLOD_MIN_SINGLE_MEMBER_TRIS, HLOD_SETTLE_FRAMES, HLOD_TAG_BASE,
    SAFE_MAX_POW2_I32, TILE_ENGINE_RING, TILE_HALF, TILE_LARGE_AREA, TILE_LARGE_RING, TILE_SIZE,
};

// ===========================================================================
// 3. TileBuild, TileBuild.Stitch & TileHlod (Verus-verified)
// ===========================================================================

/// Normalize tile orientation to `0..=3` (`orient & 3`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <= 3u8,
))]
pub fn tile_orient_norm(orient: i32) -> u8 {
    let m = (orient & 3) as u8;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((orient & 3i32) >= 0i32 && (orient & 3i32) <= 3i32) by (bit_vector);
    }
    m
}

/// Exact integer quarter-turn `(cos, sin)` about `+Z` (`orient 1` rotates `+X -> +Y`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.cos * r.cos + r.sin * r.sin == 1,
        (r.cos == 1 && r.sin == 0)
            || (r.cos == 0 && r.sin == 1)
            || (r.cos == -1 && r.sin == 0)
            || (r.cos == 0 && r.sin == -1),
))]
pub fn tile_orient_cos_sin(orient: i32) -> TileOrientCosSin {
    match tile_orient_norm(orient) {
        0 => TileOrientCosSin { cos: 1, sin: 0 },
        1 => TileOrientCosSin { cos: 0, sin: 1 },
        2 => TileOrientCosSin { cos: -1, sin: 0 },
        _ => TileOrientCosSin { cos: 0, sin: -1 },
    }
}

/// Border ring width in tiles for an area (`TileBuild.InitGrid`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ring =>
    ensures
        0 <= ring && ring <= TILE_ENGINE_RING,
        !border_enabled ==> ring == 0,
        border_enabled && (grid_w >= TILE_LARGE_AREA || grid_h >= TILE_LARGE_AREA) ==> ring <= TILE_LARGE_RING,
))]
pub const fn tile_ring_for_area(
    grid_w: i32,
    grid_h: i32,
    border_enabled: bool,
    area_border_ring: i32,
) -> i32 {
    if !border_enabled {
        return 0;
    }
    let mut r = if area_border_ring < 0 {
        0
    } else if area_border_ring > TILE_ENGINE_RING {
        TILE_ENGINE_RING
    } else {
        area_border_ring
    };
    if (grid_w >= TILE_LARGE_AREA || grid_h >= TILE_LARGE_AREA) && r > TILE_LARGE_RING {
        r = TILE_LARGE_RING;
    }
    r
}

/// Whether grid cell `(gx, gy)` lies past the border `ring` around `[0, grid_w) x [0, grid_h)`.
/// Fixes C# `TileBuild.PastRing` signed overflow on `gx == i32::MIN` (`-gx` overflowed negative).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(past =>
    ensures
        ({
            let gx64 = gx as int;
            let gy64 = gy as int;
            let gw64 = if grid_w > 0 { grid_w as int } else { 0int };
            let gh64 = if grid_h > 0 { grid_h as int } else { 0int };
            let r64 = if ring > 0 { ring as int } else { 0int };
            let dx = if gx64 < 0 { -gx64 } else if gx64 >= gw64 { gx64 - gw64 + 1 } else { 0int };
            let dy = if gy64 < 0 { -gy64 } else if gy64 >= gh64 { gy64 - gh64 + 1 } else { 0int };
            past == (dx > r64 || dy > r64)
        }),
))]
pub const fn tile_past_ring(gx: i32, gy: i32, grid_w: i32, grid_h: i32, ring: i32) -> bool {
    let gx64 = gx as i64;
    let gy64 = gy as i64;
    let gw64 = if grid_w > 0 { grid_w as i64 } else { 0 };
    let gh64 = if grid_h > 0 { grid_h as i64 } else { 0 };
    let r64 = if ring > 0 { ring as i64 } else { 0 };
    let dx = if gx64 < 0 {
        -gx64
    } else if gx64 >= gw64 {
        gx64 - gw64 + 1
    } else {
        0
    };
    let dy = if gy64 < 0 {
        -gy64
    } else if gy64 >= gh64 {
        gy64 - gh64 + 1
    } else {
        0
    };
    dx > r64 || dy > r64
}

/// Map neighbor offset `(dx, dy)` in `[-1, 1] x [-1, 1]` to a flat slot `0..=8`, or `-1` if OOB.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(slot =>
    ensures
        (-1 <= dx && dx <= 1 && -1 <= dy && dy <= 1) ==> (0 <= slot && slot < 9),
        !( -1 <= dx && dx <= 1 && -1 <= dy && dy <= 1 ) ==> slot == -1,
))]
pub const fn stitch_neighbor_slot(dx: i32, dy: i32) -> i32 {
    if dx < -1 || dx > 1 || dy < -1 || dy > 1 {
        -1
    } else {
        (dy + 1) * 3 + (dx + 1)
    }
}

/// Overflow-checked neighbor tile coordinate `(gx + dx, gy + dy)` (`TileBuild.Stitch`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.valid == 0 || r.valid == 1,
        r.valid == 1 ==> (r.gx as int == gx as int + dx as int) && (r.gy as int == gy as int + dy as int),
))]
pub const fn stitch_neighbor_coord(gx: i32, gy: i32, dx: i32, dy: i32) -> TileGridCoord {
    let nx = (gx as i64) + (dx as i64);
    let ny = (gy as i64) + (dy as i64);
    if nx < (i32::MIN as i64)
        || nx > (i32::MAX as i64)
        || ny < (i32::MIN as i64)
        || ny > (i32::MAX as i64)
    {
        TileGridCoord {
            gx: 0,
            gy: 0,
            valid: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
        }
    } else {
        TileGridCoord {
            gx: nx as i32,
            gy: ny as i32,
            valid: 1,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
        }
    }
}

/// Validate a single triangle's vertex indices against `vert_count`.
/// Fixes C# `TileBuild.Stitch.CollectNeighborBoundaryEdges` unchecked `bIdx[(int)indices[k]]` crash.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        ok == ((i0 as usize) < vert_count && (i1 as usize) < vert_count && (i2 as usize) < vert_count),
))]
pub const fn stitch_validate_tri_indices(i0: u32, i1: u32, i2: u32, vert_count: usize) -> bool {
    (i0 as usize) < vert_count && (i1 as usize) < vert_count && (i2 as usize) < vert_count
}

/// Validate an entire index buffer against `vert_count` (also checks multiple-of-3 triangle framing).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        ok ==> (indices.len() % 3 == 0
            && forall|k: int| 0 <= k < indices.len() ==> (indices@[k] as usize) < vert_count),
))]
pub fn stitch_validate_index_buffer(indices: &[u32], vert_count: usize) -> bool {
    let n = indices.len();
    if n % 3 != 0 {
        return false;
    }
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n == indices.len(),
                forall|k: int| 0 <= k < i as int ==> (indices@[k] as usize) < vert_count,
            ]);
            verus_builtin::decreases(n - i);
        });
        if (indices[i] as usize) >= vert_count {
            return false;
        }
        i += 1;
    }
    true
}

/// Pack 3D quantized cell coordinates `(ix, iy, iz)` into a 63-bit key (21 bits per axis),
/// matching `TileBuild.Stitch.CellKey3D` / `CellKey3DOffset`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(key =>
    ensures
        key >= 0,
        ((key >> 42i64) & 0x1F_FFFFi64) == ((ix as i64) & 0x1F_FFFFi64),
        ((key >> 21i64) & 0x1F_FFFFi64) == ((iy as i64) & 0x1F_FFFFi64),
        (key & 0x1F_FFFFi64) == ((iz as i64) & 0x1F_FFFFi64),
))]
pub fn stitch_cell_key_3d_i64(ix: i32, iy: i32, iz: i32) -> i64 {
    let x = ((ix as i64) & 0x1F_FFFFi64) << 42;
    let y = ((iy as i64) & 0x1F_FFFFi64) << 21;
    let z = (iz as i64) & 0x1F_FFFFi64;
    let key = x | y | z;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(
            key >= 0i64
                && ((key >> 42i64) & 0x1F_FFFFi64) == ((ix as i64) & 0x1F_FFFFi64)
                && ((key >> 21i64) & 0x1F_FFFFi64) == ((iy as i64) & 0x1F_FFFFi64)
                && (key & 0x1F_FFFFi64) == ((iz as i64) & 0x1F_FFFFi64)
        ) by (bit_vector)
            requires
                x == (((ix as i64) & 0x1F_FFFFi64) << 42i64),
                y == (((iy as i64) & 0x1F_FFFFi64) << 21i64),
                z == ((iz as i64) & 0x1F_FFFFi64),
                key == (x | y | z);
    }
    key
}

/// Pack HLOD chunk coordinates `(cx, cy)` (clamped to `[-128, 127]`) into a 16-bit key.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(key =>
    ensures
        0 <= key && key < 65_536,
        HLOD_CHUNK_MIN <= cx && cx <= HLOD_CHUNK_MAX && HLOD_CHUNK_MIN <= cy && cy <= HLOD_CHUNK_MAX ==>
            key == (cy + 128) * 256 + (cx + 128),
))]
pub const fn hlod_chunk_key_pack(cx: i32, cy: i32) -> i32 {
    let x = if cx < HLOD_CHUNK_MIN {
        HLOD_CHUNK_MIN
    } else if cx > HLOD_CHUNK_MAX {
        HLOD_CHUNK_MAX
    } else {
        cx
    };
    let y = if cy < HLOD_CHUNK_MIN {
        HLOD_CHUNK_MIN
    } else if cy > HLOD_CHUNK_MAX {
        HLOD_CHUNK_MAX
    } else {
        cy
    };
    (y + 128) * 256 + (x + 128)
}

/// Unpack a 16-bit HLOD chunk key back into `(cx, cy) in [-128, 127]`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(c =>
    requires
        0 <= key && key < 65_536,
    ensures
        HLOD_CHUNK_MIN <= c.cx && c.cx <= HLOD_CHUNK_MAX,
        HLOD_CHUNK_MIN <= c.cy && c.cy <= HLOD_CHUNK_MAX,
        (c.cy + 128) * 256 + (c.cx + 128) == key,
))]
pub const fn hlod_chunk_key_unpack(key: i32) -> HlodChunkCoord {
    HlodChunkCoord {
        cx: (key % 256) - 128,
        cy: (key / 256) - 128,
    }
}

/// Encode `CullPass.EncodeHlod` float bits (`0x3F800000 | (mode << 16) | ((cy+128) << 8) | (cx+128)`).
/// Returns `0` for `mode == 0` or invalid `mode > 2`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(bits =>
    ensures
        (mode == 0u8 || mode > 2u8) ==> bits == 0u32,
        (mode == 1u8 || mode == 2u8) ==> (
            bits >= HLOD_TAG_BASE + 65_536u32
                && bits < HLOD_TAG_BASE + 3u32 * 65_536u32
        ),
        (mode == 1u8 || mode == 2u8)
            && HLOD_CHUNK_MIN <= cx && cx <= HLOD_CHUNK_MAX
            && HLOD_CHUNK_MIN <= cy && cy <= HLOD_CHUNK_MAX ==>
            bits as int == HLOD_TAG_BASE as int
                + (mode as int) * 65_536
                + (cy as int + 128) * 256
                + (cx as int + 128),
))]
pub const fn hlod_tag_encode_bits(cx: i32, cy: i32, mode: u8) -> u32 {
    if mode == 0 || mode > 2 {
        return 0;
    }
    let key = hlod_chunk_key_pack(cx, cy) as u32;
    HLOD_TAG_BASE + (mode as u32) * 65_536u32 + key
}

/// Decode `CullPass.DecodeHlod` float bits back into `(mode, cx, cy)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.valid == 0 || r.valid == 1,
        (bits >= HLOD_TAG_BASE + 65_536u32 && bits < HLOD_TAG_BASE + 3u32 * 65_536u32) ==> r.valid == 1,
        r.valid == 1 ==> (
            (r.mode == 1u8 || r.mode == 2u8)
                && HLOD_CHUNK_MIN <= r.cx && r.cx <= HLOD_CHUNK_MAX
                && HLOD_CHUNK_MIN <= r.cy && r.cy <= HLOD_CHUNK_MAX
                && bits as int == HLOD_TAG_BASE as int
                    + (r.mode as int) * 65_536
                    + (r.cy as int + 128) * 256
                    + (r.cx as int + 128)
        ),
        r.valid == 0 ==> r.mode == 0u8 && r.cx == 0 && r.cy == 0,
))]
pub const fn hlod_tag_decode_bits(bits: u32) -> HlodTagDecoded {
    if bits < HLOD_TAG_BASE + 65_536u32 || bits >= HLOD_TAG_BASE + 3u32 * 65_536u32 {
        return HlodTagDecoded {
            mode: 0,
            valid: 0,
            _pad0: 0,
            _pad1: 0,
            cx: 0,
            cy: 0,
        };
    }
    let payload = bits - HLOD_TAG_BASE;
    let mode = (payload / 65_536u32) as u8;
    let key = (payload % 65_536u32) as i32;
    let coord = hlod_chunk_key_unpack(key);
    HlodTagDecoded {
        mode,
        valid: 1,
        _pad0: 0,
        _pad1: 0,
        cx: coord.cx,
        cy: coord.cy,
    }
}

/// Whether an HLOD chunk bucket meets `TileHlod.AcceptBucket` thresholds.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        ok == (total_tris >= HLOD_MIN_CHUNK_TRIS
            && (member_count >= 2 || (member_count >= 1 && total_tris >= HLOD_MIN_SINGLE_MEMBER_TRIS))),
))]
pub const fn hlod_accept_bucket(member_count: i32, total_tris: i32) -> bool {
    total_tris >= HLOD_MIN_CHUNK_TRIS
        && (member_count >= 2 || (member_count >= 1 && total_tris >= HLOD_MIN_SINGLE_MEMBER_TRIS))
}

/// Whether adding `(add_verts, add_tris)` fits in an HLOD bucket without exceeding
/// `HLOD_MAX_BUCKET_VERTS` (`< 65536` for `u16` indices) or overflowing `total_tris * 3`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        ok ==> (cur_verts >= 0 && add_verts >= 0 && cur_tris >= 0 && add_tris >= 0
            && (cur_verts as int) + (add_verts as int) <= HLOD_MAX_BUCKET_VERTS as int
            && ((cur_tris as int) + (add_tris as int)) * 3 <= i32::MAX as int),
))]
pub const fn hlod_bucket_can_add(
    cur_verts: i32,
    add_verts: i32,
    cur_tris: i32,
    add_tris: i32,
) -> bool {
    if cur_verts < 0 || add_verts < 0 || cur_tris < 0 || add_tris < 0 {
        return false;
    }
    let v_sum = (cur_verts as i64) + (add_verts as i64);
    let t_sum = (cur_tris as i64) + (add_tris as i64);
    v_sum <= (HLOD_MAX_BUCKET_VERTS as i64) && t_sum * 3 <= (i32::MAX as i64)
}

/// Overflow-free power-of-two capacity growth (`TileHlod.NextCap`).
/// Fixes C# infinite loop when `need > (1 << 30)` or `cur < 0` due to signed `int` wrap.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r >= 0,
        need <= 0 ==> r == (if cur > 0 { cur } else { 0 }),
        need > 0 ==> r >= need,
        0 < need && need <= SAFE_MAX_POW2_I32 && cur <= SAFE_MAX_POW2_I32 ==> r <= SAFE_MAX_POW2_I32,
))]
pub fn hlod_next_cap(cur: i32, need: i32) -> i32 {
    let c = if cur > 0 { cur } else { 0 };
    if need <= 0 {
        return c;
    }
    if c >= need {
        return c;
    }
    if need > SAFE_MAX_POW2_I32 {
        return need;
    }
    let mut cap: i32 = if c > 0 { c } else { 1 };
    while cap < need {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                1 <= cap,
                cap <= SAFE_MAX_POW2_I32,
                need <= SAFE_MAX_POW2_I32,
            ]);
            verus_builtin::decreases(SAFE_MAX_POW2_I32 - cap);
        });
        if cap > SAFE_MAX_POW2_I32 / 2 {
            cap = SAFE_MAX_POW2_I32;
        } else {
            cap *= 2;
        }
    }
    cap
}

/// Step the HLOD settle-frame state machine by one frame (`TileHlod.SettleFrames == 20`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(act =>
    ensures
        act.should_build == 0 || act.should_build == 1,
        act.should_clear == 0 || act.should_clear == 1,
        !(act.should_build == 1 && act.should_clear == 1),
        !enabled ==> act.should_clear == 1 && act.should_build == 0 && final(st).stable_frames == 0,
        final(st).stable_frames >= 0,
        act.next_stable_frames == final(st).stable_frames,
))]
pub fn hlod_settle_step(
    st: &mut HlodSettleState,
    static_gen: i32,
    enabled: bool,
) -> HlodSettleAction {
    if !enabled {
        st.stable_frames = 0;
        st.built_for_gen = -1;
        return HlodSettleAction {
            should_build: 0,
            should_clear: 1,
            _pad0: 0,
            _pad1: 0,
            next_stable_frames: 0,
        };
    }
    if static_gen != st.last_static_gen {
        st.last_static_gen = static_gen;
        st.stable_frames = 0;
        return HlodSettleAction {
            should_build: 0,
            should_clear: 0,
            _pad0: 0,
            _pad1: 0,
            next_stable_frames: 0,
        };
    }
    if st.stable_frames < 0 {
        st.stable_frames = 0;
    } else if st.stable_frames < HLOD_SETTLE_FRAMES {
        st.stable_frames += 1;
    }
    let build = st.stable_frames >= HLOD_SETTLE_FRAMES && st.built_for_gen != static_gen;
    if build {
        st.built_for_gen = static_gen;
    }
    HlodSettleAction {
        should_build: if build { 1 } else { 0 },
        should_clear: 0,
        _pad0: 0,
        _pad1: 0,
        next_stable_frames: st.stable_frames,
    }
}

// ===========================================================================
// Verus End-to-End Formal Contract Proof
// ===========================================================================

#[cfg(verus_keep_ghost)]
verus! {
    /// Proves bijective round-trip of `hlod_chunk_key_pack`/`unpack` and `hlod_tag_encode`/`decode`.
    pub fn prove_hlod_tag_roundtrip(cx: i32, cy: i32, mode: u8)
        requires
            HLOD_CHUNK_MIN <= cx && cx <= HLOD_CHUNK_MAX,
            HLOD_CHUNK_MIN <= cy && cy <= HLOD_CHUNK_MAX,
            mode == 1u8 || mode == 2u8,
    {
        let k = hlod_chunk_key_pack(cx, cy);
        let u = hlod_chunk_key_unpack(k);
        assert(u.cx == cx && u.cy == cy);

        let bits = hlod_tag_encode_bits(cx, cy, mode);
        let dec = hlod_tag_decode_bits(bits);
        assert(dec.valid == 1u8);
        assert(dec.mode == mode);
        assert(dec.cx == cx);
        assert(dec.cy == cy);
    }
}

// ===========================================================================
// NaN/Inf-Safe Float Math (`verifier::external`)
// ===========================================================================

/// Tile centre in world XY (`TileBuild.CellPos`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn tile_cell_pos(gx: i32, gy: i32) -> TilePosF32 {
    TilePosF32 {
        x: (gx as f32) * TILE_SIZE + TILE_HALF,
        y: (gy as f32) * TILE_SIZE + TILE_HALF,
    }
}

/// World XY -> tile grid cell (`TileBuild.Cell`), rejecting NaN/Inf/out-of-i32-range coords.
/// A point exactly on a grid line names the LOWER cell, as the engine's `SceneBSPGetTileData` does:
/// `BSPFitSphere` @0x5b25b0 descends to the low child when the split plane (normal +axis, offset minus the
/// split coordinate) evaluates to zero. A placeable whose origin is a tile corner depends on it.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn tile_cell_from_pos(wx: f32, wy: f32) -> TileGridCoord {
    if !wx.is_finite() || !wy.is_finite() {
        return TileGridCoord {
            gx: 0,
            gy: 0,
            valid: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
        };
    }
    let fx = ceil_f32((wx - TILE_HALF) / TILE_SIZE + 0.5) - 1.0;
    let fy = ceil_f32((wy - TILE_HALF) / TILE_SIZE + 0.5) - 1.0;
    if !fx.is_finite()
        || !fy.is_finite()
        || fx < (i32::MIN as f32)
        || fx > 2_147_483_520.0f32
        || fy < (i32::MIN as f32)
        || fy > 2_147_483_520.0f32
    {
        return TileGridCoord {
            gx: 0,
            gy: 0,
            valid: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
        };
    }
    TileGridCoord {
        gx: fx as i32,
        gy: fy as i32,
        valid: 1,
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
    }
}

/// NaN-safe tile perimeter test (`TileBuild.Stitch.OnTilePerimeter`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn stitch_on_perimeter(lx: f32, ly: f32, eps: f32) -> bool {
    if !lx.is_finite() || !ly.is_finite() || !eps.is_finite() || eps < 0.0 {
        return false;
    }
    let ax = abs_f32(lx);
    let ay = abs_f32(ly);
    if ax > TILE_HALF + eps || ay > TILE_HALF + eps {
        return false;
    }
    abs_f32(ax - TILE_HALF) <= eps || abs_f32(ay - TILE_HALF) <= eps
}

/// NaN/overflow-safe 3D quantized cell key (`TileBuild.Stitch.CellKey3D`, matching `CellKey3DOffset`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn stitch_cell_key_3d(x: f32, y: f32, z: f32, cell_size: f32) -> i64 {
    let quant = |v: f32| -> i32 {
        if !v.is_finite() || !cell_size.is_finite() || cell_size <= 0.0 {
            return 1 << 20;
        }
        let s = floor_f32(v / cell_size);
        if !s.is_finite() {
            return 1 << 20;
        }
        let biased = s + 1_048_576.0f32;
        if biased < 0.0 {
            0
        } else if biased > 2_097_151.0 {
            2_097_151
        } else {
            biased as i32
        }
    };
    stitch_cell_key_3d_i64(quant(x), quant(y), quant(z))
}
