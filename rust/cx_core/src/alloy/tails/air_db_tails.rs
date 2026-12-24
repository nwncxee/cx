//! Verus-verified Air & Db CPU tails (`AirNoise`, `AirScene.*`, `TileBuild.Plan`, `TileBuild.Fade`,
//! `TextFontBake`, `DbEmitterChannels`, `SeamDraw`).
//!
//! Formally verifies:
//! - `AirNoise` 3D index bounds & RG8 interleaving bounds
//! - `AirScene` drift spawn cap (`<= 16`), slot ring wrap (`< 192`), pollen pack bounds,
//!   overflow-free grid shift source bounds, and safe dark-tile bitmask indexing
//! - `TileBuild.Plan` 16-bit bucket vertex cap (`<= 65535`), strict pre-order parent DAG validity,
//!   and triangle index bounds
//! - `TextFontBake` overflow-free atlas byte sizing, in-place crop bounds, and power-of-two growth
//! - `DbEmitterChannels` 34-channel ID lookup (`< 34`), overflow-free slot offset, and block growth
//! - `SeamDraw` view lookup bounds & FNV-1a signature hashing

extern crate alloc;

use alloc::vec;

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

use crate::alloy::assets::tables::text_enhance_pixel;
use crate::alloy::pass::env::grass_hash;
use crate::alloy::scene::inputs::{tile_fade_box_above_plane, tile_fade_step};
use crate::alloy::sims::{AIR_PLACE_COASTAL, AIR_PLACE_DESERT, AIR_PLACE_FROST};
use crate::math::{
    abs_f32, atan2_f32, clamp_f32, cos_f32, exp_f32, floor_f32, max_f32, min_f32,
    round_ties_even_f32, sin_f32, sqrt_f32, v3_cross, v3_dot, v3_sub,
};

use super::core_math::pow_f32;
use super::cull_stage::stage_ring_grow_cap;
use super::types::*;

// Ambient layer sub-codes passed by `AirScene.Ambient.cs`
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const AIR_AMBIENT_SAND: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const AIR_AMBIENT_FROST: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const AIR_AMBIENT_EMBERS: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const AIR_AMBIENT_SPORES: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const AIR_AMBIENT_SPRAY: u8 = 4;

// ===========================================================================
// 1. Verus-Verified AirNoise, AirScene & Grid Shift Bounds
// ===========================================================================

/// 3D tiling noise linear texel index (`AirNoise.Idx`), proved `< AIR_NOISE_TEXELS (32768)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(idx =>
    requires
        x < AIR_NOISE_SIDE && y < AIR_NOISE_SIDE && z < AIR_NOISE_SIDE,
    ensures
        idx < AIR_NOISE_TEXELS,
))]
pub const fn air_noise_idx(x: usize, y: usize, z: usize) -> usize {
    (z * AIR_NOISE_SIDE + y) * AIR_NOISE_SIDE + x
}

/// Verified RG8 interleaving (`AirNoise.Interleave`), writing `2 * n` bytes cleanly without OOB.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(written =>
    ensures
        final(out_rg).len() == old(out_rg).len(),
        written <= r.len() && written <= g.len(),
        written * 2 <= old(out_rg).len(),
))]
pub fn air_noise_interleave(r: &[u8], g: &[u8], out_rg: &mut [u8]) -> usize {
    let min_rg = if r.len() < g.len() { r.len() } else { g.len() };
    let cap_pairs = out_rg.len() / 2;
    let n = if min_rg < cap_pairs { min_rg } else { cap_pairs };
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n <= r.len(),
                n <= g.len(),
                n * 2 <= out_rg.len(),
                out_rg.len() == old(out_rg).len(),
            ]);
            verus_builtin::decreases(n - i);
        });
        out_rg[i * 2] = r[i];
        out_rg[i * 2 + 1] = g[i];
        i += 1;
    }
    n
}

/// Bound per-frame spindrift spawns to `0..=AIR_DRIFT_MAX_SPAWNS (16)` (`AirScene.StepDrift`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(s =>
    ensures
        s <= AIR_DRIFT_MAX_SPAWNS,
        s <= AIR_MAX_DRIFT,
))]
pub const fn air_drift_spawn_budget(raw_due: i64) -> usize {
    if raw_due <= 0 {
        0
    } else if raw_due >= AIR_DRIFT_MAX_SPAWNS as i64 {
        AIR_DRIFT_MAX_SPAWNS
    } else {
        raw_due as usize
    }
}

/// Verified ring-advance for spindrift slot cursor (`0 <= r < AIR_MAX_DRIFT (192)`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(next =>
    ensures
        0 <= next && (next as usize) < AIR_MAX_DRIFT,
))]
pub const fn air_drift_next_slot(slot: i32) -> i32 {
    if slot < 0 || (slot as usize) >= AIR_MAX_DRIFT - 1 {
        0
    } else {
        slot + 1
    }
}

/// Verified pollen pack count bound (`AirScene.PackPollen`): never overflows `AIR_MAX_POLLEN` or `into_len - 1`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(max_grains =>
    ensures
        max_grains <= AIR_MAX_POLLEN,
        into_len == 0 ==> max_grains == 0,
        into_len >= 1 ==> max_grains + 1 <= into_len,
))]
pub const fn air_pollen_pack_cap(into_len: usize) -> usize {
    if into_len <= 1 {
        return 0;
    }
    let avail = into_len - 1;
    if avail > AIR_MAX_POLLEN {
        AIR_MAX_POLLEN
    } else {
        avail
    }
}

/// Overflow-free source cell index for 2D grid shift (`AirScene.Shift`).
/// Fixes C# signed `i32` overflow in `y + dy` / `x + dx` on huge corner teleports.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    requires
        1 <= side && side <= 256,
        x < side && y < side,
    ensures
        match res {
            Some(idx) => idx < side * side,
            None => true,
        },
))]
pub fn air_grid_shift_src(x: usize, y: usize, dx: i32, dy: i32, side: usize) -> Option<usize> {
    let px = (x as i64) + (dx as i64);
    let py = (y as i64) + (dy as i64);
    let s64 = side as i64;
    if px >= 0 && px < s64 && py >= 0 && py < s64 {
        let ux = px as usize;
        let uy = py as usize;
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(uy * side <= 65_536 && uy * side + ux < side * side && side * side <= 65_536) by(nonlinear_arith)
                requires 1 <= side && side <= 256, ux < side, uy < side;
        }
        Some(uy * side + ux)
    } else {
        None
    }
}

/// Verified interior dark-tile bitmask lookup (`AirScene.IsDarkTile`), guarding `gx >= 32`
/// against C# `int >> gx` 5-bit shift wraparound and out-of-bounds row reads.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(dark =>
    ensures
        dark_w <= 0 ==> !dark,
))]
pub fn air_is_dark_tile_cell(
    gx: i32,
    gy: i32,
    dark_w: i32,
    dark_h: i32,
    dark_outside: bool,
    rows: &[i32],
) -> bool {
    if dark_w <= 0 {
        return false;
    }
    if gx < 0 || gy < 0 || gx >= dark_w || gy >= dark_h {
        return dark_outside;
    }
    let ry = gy as usize;
    if ry >= rows.len() || gx >= 32 {
        return dark_outside;
    }
    let word = rows[ry] as u32;
    let sh = gx as u32;
    ((word >> sh) & 1u32) != 0
}

// ===========================================================================
// 2. Verus-Verified Db Bounds (`TileBuild.Plan`, `TextFontBake`, `DbEmitterChannels`, `SeamDraw`)
// ===========================================================================

/// Overflow-free 16-bit bucket vertex capacity test (`TileBuild.Plan`, `MaxBucketVerts = 65535`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(fits =>
    ensures
        fits <==> (cur_verts >= 0 && add_verts >= 0 && (cur_verts as int) + (add_verts as int) <= TILE_PLAN_MAX_BUCKET_VERTS as int),
))]
pub const fn tile_plan_bucket_fits(cur_verts: i32, add_verts: i32) -> bool {
    cur_verts >= 0
        && add_verts >= 0
        && (cur_verts as i64) + (add_verts as i64) <= (TILE_PLAN_MAX_BUCKET_VERTS as i64)
}

/// Strict pre-order DAG parent check (`TileBuild.NodeMatrices`): prevents cycles & forward refs.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        ok <==> (parent >= 0 && parent < node_idx),
))]
pub const fn tile_plan_node_parent_valid(parent: i32, node_idx: i32) -> bool {
    parent >= 0 && parent < node_idx
}

/// Triangle vertex-index bounds check (`TileBuild.Faces`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        ok <==> ((a as usize) < vert_count && (b as usize) < vert_count && (c as usize) < vert_count),
))]
pub const fn tile_plan_face_indices_valid(a: u32, b: u32, c: u32, vert_count: usize) -> bool {
    (a as usize) < vert_count && (b as usize) < vert_count && (c as usize) < vert_count
}

/// Overflow-free font atlas buffer byte size (`TextFontBake.Pack`). Returns `0` on invalid dims.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(bytes =>
    ensures
        (w < 1 || h < 1 || w > TEXT_BAKE_MAX_ATLAS_SIDE || h > TEXT_BAKE_MAX_ATLAS_SIDE || bpp < 1 || bpp > 4)
            ==> bytes == 0,
        (1 <= w && w <= TEXT_BAKE_MAX_ATLAS_SIDE && 1 <= h && h <= TEXT_BAKE_MAX_ATLAS_SIDE && 1 <= bpp && bpp <= 4)
            ==> (bytes == (w as i64) * (h as i64) * (bpp as i64) && bytes > 0 && bytes <= 8192i64 * 8192i64 * 4i64),
))]
pub fn text_bake_atlas_bytes(w: i32, h: i32, bpp: i32) -> i64 {
    if w < 1
        || h < 1
        || w > TEXT_BAKE_MAX_ATLAS_SIDE
        || h > TEXT_BAKE_MAX_ATLAS_SIDE
        || bpp < 1
        || bpp > 4
    {
        return 0;
    }
    let w64 = w as i64;
    let h64 = h as i64;
    let b64 = bpp as i64;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(1 <= w64 * h64 && w64 * h64 <= 8192i64 * 8192i64) by(nonlinear_arith)
            requires 1 <= w64 && w64 <= 8192, 1 <= h64 && h64 <= 8192;
        assert(1 <= (w64 * h64) * b64 && (w64 * h64) * b64 <= 8192i64 * 8192i64 * 4i64) by(nonlinear_arith)
            requires 1 <= w64 * h64 && w64 * h64 <= 8192i64 * 8192i64, 1 <= b64 && b64 <= 4;
    }
    (w64 * h64) * b64
}

/// Validates in-place horizontal atlas row compaction (`TextFontBake.Pack`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        ok ==> (1 <= crop_w && crop_w <= w && 1 <= h && h <= TEXT_BAKE_MAX_ATLAS_SIDE && w <= TEXT_BAKE_MAX_ATLAS_SIDE),
))]
pub const fn text_bake_crop_bounds_valid(w: i32, h: i32, crop_w: i32) -> bool {
    1 <= crop_w && crop_w <= w && w <= TEXT_BAKE_MAX_ATLAS_SIDE && 1 <= h && h <= TEXT_BAKE_MAX_ATLAS_SIDE
}

/// Overflow-safe atlas height doubling (`TextFontBake.Pack`: `h <<= 1`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(next =>
    requires
        1 <= max_h && max_h <= TEXT_BAKE_MAX_ATLAS_SIDE,
    ensures
        1 <= next && next <= max_h,
        (1 <= h && h < max_h) ==> next > h,
))]
pub const fn text_bake_next_height(h: i32, max_h: i32) -> i32 {
    if h < 1 {
        1
    } else if h >= max_h {
        max_h
    } else {
        let d = (h as i64) * 2i64;
        if d > max_h as i64 { max_h } else { d as i32 }
    }
}

/// Overflow-free content-edge key (`TextFontBake.FollowContent`), never colliding with `i64::MIN`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(k =>
    ensures
        k != i64::MIN,
))]
pub fn text_bake_content_key(content_edge: i64, in_module: bool) -> i64 {
    let bit: i64 = if in_module { 1 } else { 0 };
    let masked = content_edge & 0x3FFF_FFFF_FFFF_FFFFi64;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(0i64 <= (content_edge & 0x3FFF_FFFF_FFFF_FFFFi64)
            && (content_edge & 0x3FFF_FFFF_FFFF_FFFFi64) <= 0x3FFF_FFFF_FFFF_FFFFi64) by(bit_vector);
    }
    let raw = masked * 2i64 + bit;
    if raw == i64::MIN { 0 } else { raw }
}

/// Map MDL controller ID (`80..452`) to `DbEmitterChannels` channel index `0..33`, or `-1`
/// if not an emitter channel (`DbEmitterChannels.ChannelOf`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ch =>
    ensures
        ch == -1 || (0 <= ch && ch < EMITTER_CHANNELS_COUNT),
))]
pub const fn emitter_ch_of_type(ctl_type: i32) -> i32 {
    match ctl_type {
        80 => 0,   // EmAlphaEnd
        84 => 1,   // EmAlphaStart
        88 => 2,   // EmBirthRate
        92 => 3,   // EmBounceCo
        96 => 4,   // EmColorEnd
        108 => 5,  // EmColorStart
        120 => 6,  // EmCombineTime
        124 => 7,  // EmDrag
        128 => 8,  // EmFps
        132 => 9,  // EmFrameEnd
        136 => 10, // EmFrameStart
        140 => 11, // EmGrav
        144 => 12, // EmLifeExp
        148 => 13, // EmMass
        152 => 14, // EmP2PBezier2
        156 => 15, // EmP2PBezier3
        160 => 16, // EmParticleRot
        164 => 17, // EmRandVel
        168 => 18, // EmSizeStart
        172 => 19, // EmSizeEnd
        176 => 20, // EmSizeStartY
        180 => 21, // EmSizeEndY
        184 => 22, // EmSpread
        188 => 23, // EmThreshold
        192 => 24, // EmVelocity
        196 => 25, // EmXSize
        200 => 26, // EmYSize
        204 => 27, // EmBlurLength
        208 => 28, // EmLightningDelay
        212 => 29, // EmLightningRadius
        216 => 30, // EmLightningScale
        228 => 31, // EmDetonate
        448 => 32, // EmAlphaMid
        452 => 33, // EmColorMid
        _ => -1,
    }
}

/// Verified flat slot index `block * 34 + ch` for `DbEmitterChannels`, or `-1` if out of bounds.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(off =>
    requires
        0 <= block_count && block_count <= EMITTER_MAX_BLOCKS,
    ensures
        off == -1 || (0 <= off && off < block_count * EMITTER_CHANNELS_COUNT),
        (0 <= block && block < block_count && 0 <= ch && ch < EMITTER_CHANNELS_COUNT)
            ==> off == block * EMITTER_CHANNELS_COUNT + ch,
))]
pub fn emitter_ch_slot_offset(block: i32, ch: i32, block_count: i32) -> i32 {
    if block < 0 || block >= block_count || ch < 0 || ch >= EMITTER_CHANNELS_COUNT {
        return -1;
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(block * EMITTER_CHANNELS_COUNT + ch < block_count * EMITTER_CHANNELS_COUNT)
            by(nonlinear_arith)
            requires 0 <= block && block < block_count, 0 <= ch && ch < EMITTER_CHANNELS_COUNT,
                     block_count <= EMITTER_MAX_BLOCKS;
    }
    block * EMITTER_CHANNELS_COUNT + ch
}

/// Overflow-free emitter channel block table growth (`DbEmitterChannels.BlockFor`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(next =>
    requires
        1 <= max_blocks && max_blocks <= EMITTER_MAX_BLOCKS,
    ensures
        1 <= next && next <= max_blocks,
))]
pub fn emitter_ch_grow_blocks(cur_cap: i32, max_blocks: i32) -> i32 {
    let want = if cur_cap < 1 {
        1
    } else if cur_cap >= max_blocks {
        max_blocks
    } else {
        cur_cap + 1
    };
    stage_ring_grow_cap(cur_cap, want, max_blocks)
}

/// Verified view-list lookup (`SeamDraw.PerView`), returning matching index or `-1`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(idx =>
    requires
        scene_vals.len() == cam_vals.len(),
        scene_vals.len() <= i32::MAX as usize,
    ensures
        idx == -1 || (
            0 <= idx && (idx as usize) < scene_vals.len()
            && scene_vals@[idx as int] == want_scene
            && cam_vals@[idx as int] == want_cam
        ),
))]
pub fn seam_draw_find_view(
    scene_vals: &[u32],
    cam_vals: &[u32],
    want_scene: u32,
    want_cam: u32,
) -> i32 {
    let n = scene_vals.len();
    let mut k: usize = 0;
    while k < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                k <= n,
                n == scene_vals.len(),
                n == cam_vals.len(),
                n <= i32::MAX as usize,
            ]);
            verus_builtin::decreases(n - k);
        });
        if scene_vals[k] == want_scene && cam_vals[k] == want_cam {
            return k as i32;
        }
        k += 1;
    }
    -1
}

// ===========================================================================
// 3. AirNoise 3D Tiling Field (`managed/Alloy/Air/AirNoise.cs`)
// ===========================================================================

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn air_noise_ease(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn air_noise_lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn air_noise_lattice(cells: usize, i: usize, j: usize, k: usize, seed_salt: u32) -> f32 {
    let mut h = (i as u32).wrapping_mul(73_856_093)
        ^ (j as u32).wrapping_mul(19_349_663)
        ^ (k as u32).wrapping_mul(83_492_791)
        ^ (cells as u32).wrapping_mul(2_654_435_761)
        ^ seed_salt;
    h ^= h >> 16;
    h = h.wrapping_mul(0x7feb_352d);
    h ^= h >> 15;
    h = h.wrapping_mul(0x846c_a68b);
    h ^= h >> 16;
    ((h & 0x00ff_ffff) as f32) / (0x00ff_ffffu32 as f32)
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn air_noise_accumulate(sum: &mut [f32], cells: usize, weight: f32, seed_salt: u32) {
    let per = (AIR_NOISE_SIDE as f32) / (cells as f32);
    let mut z = 0usize;
    while z < AIR_NOISE_SIDE {
        let fz = (z as f32) / per;
        let iz = fz as usize;
        let w = air_noise_ease(fz - (iz as f32));
        let z0 = iz % cells;
        let z1 = (iz + 1) % cells;
        let mut y = 0usize;
        while y < AIR_NOISE_SIDE {
            let fy = (y as f32) / per;
            let iy = fy as usize;
            let v = air_noise_ease(fy - (iy as f32));
            let y0 = iy % cells;
            let y1 = (iy + 1) % cells;
            let mut x = 0usize;
            while x < AIR_NOISE_SIDE {
                let fx = (x as f32) / per;
                let ix = fx as usize;
                let u = air_noise_ease(fx - (ix as f32));
                let x0 = ix % cells;
                let x1 = (ix + 1) % cells;
                let c000 = air_noise_lattice(cells, x0, y0, z0, seed_salt);
                let c100 = air_noise_lattice(cells, x1, y0, z0, seed_salt);
                let c010 = air_noise_lattice(cells, x0, y1, z0, seed_salt);
                let c110 = air_noise_lattice(cells, x1, y1, z0, seed_salt);
                let c001 = air_noise_lattice(cells, x0, y0, z1, seed_salt);
                let c101 = air_noise_lattice(cells, x1, y0, z1, seed_salt);
                let c011 = air_noise_lattice(cells, x0, y1, z1, seed_salt);
                let c111 = air_noise_lattice(cells, x1, y1, z1, seed_salt);
                let x00 = air_noise_lerp(c000, c100, u);
                let x10 = air_noise_lerp(c010, c110, u);
                let x01 = air_noise_lerp(c001, c101, u);
                let x11 = air_noise_lerp(c011, c111, u);
                let val = air_noise_lerp(air_noise_lerp(x00, x10, v), air_noise_lerp(x01, x11, v), w);
                sum[air_noise_idx(x, y, z)] += weight * val;
                x += 1;
            }
            y += 1;
        }
        z += 1;
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn air_noise_normalize(sum: &[f32], out: &mut [u8]) {
    let mut lo = f32::MAX;
    let mut hi = f32::MIN;
    let mut i = 0usize;
    while i < AIR_NOISE_TEXELS {
        let v = sum[i];
        lo = min_f32(lo, v);
        hi = max_f32(hi, v);
        i += 1;
    }
    let span = max_f32(hi - lo, 1e-6);
    i = 0;
    while i < AIR_NOISE_TEXELS {
        let r = round_ties_even_f32((sum[i] - lo) / span * 255.0);
        out[i] = clamp_f32(r, 0.0, 255.0) as u8;
        i += 1;
    }
}

/// Build primary R, warp G, and interleaved RG8 32x32x32 3D noise textures in one call (`AirNoise`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn air_noise_build_all(out_r: &mut [u8], out_g: &mut [u8], out_rg: &mut [u8]) -> bool {
    if out_r.len() < AIR_NOISE_TEXELS
        || out_g.len() < AIR_NOISE_TEXELS
        || out_rg.len() < AIR_NOISE_RG_BYTES
    {
        return false;
    }
    let mut sum = vec![0.0f32; AIR_NOISE_TEXELS];
    air_noise_accumulate(&mut sum, 4, 0.55, 0);
    air_noise_accumulate(&mut sum, 8, 0.30, 0);
    air_noise_accumulate(&mut sum, 16, 0.15, 0);
    air_noise_normalize(&sum, out_r);

    let mut i = 0usize;
    while i < AIR_NOISE_TEXELS {
        sum[i] = 0.0;
        i += 1;
    }
    air_noise_accumulate(&mut sum, 4, 0.48, 0x9E37_79B9);
    air_noise_accumulate(&mut sum, 8, 0.28, 0x9E37_79B9);
    air_noise_accumulate(&mut sum, 16, 0.16, 0x9E37_79B9);
    air_noise_accumulate(&mut sum, 32, 0.08, 0x9E37_79B9);
    i = 0;
    while i < AIR_NOISE_TEXELS {
        let v = sum[i];
        let ridge = 1.0 - abs_f32(2.0 * v - 1.0);
        sum[i] = v * 0.72 + ridge * 0.28;
        i += 1;
    }
    air_noise_normalize(&sum, out_g);
    air_noise_interleave(&out_r[..AIR_NOISE_TEXELS], &out_g[..AIR_NOISE_TEXELS], out_rg);
    true
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn air_noise_axis(t: f32) -> (usize, usize, f32) {
    if !t.is_finite() {
        return (0, 0, 0.0);
    }
    let wrapped = t - floor_f32(t);
    let s = wrapped * (AIR_NOISE_SIDE as f32) - 0.5;
    let f = floor_f32(s);
    let mut a = (f as i32) % (AIR_NOISE_SIDE as i32);
    if a < 0 {
        a += AIR_NOISE_SIDE as i32;
    }
    let au = a as usize;
    (au, (au + 1) % AIR_NOISE_SIDE, clamp_f32(s - f, 0.0, 1.0))
}

/// Trilinear wrapped lookup matching `AirNoise.SampleField`, hardened against NaN/Inf/huge coords.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn air_noise_sample(field: &[u8], u: f32, v: f32, w: f32) -> f32 {
    if field.len() < AIR_NOISE_TEXELS {
        return 0.0;
    }
    let (x0, x1, fx) = air_noise_axis(u);
    let (y0, y1, fy) = air_noise_axis(v);
    let (z0, z1, fz) = air_noise_axis(w);
    let at = |x: usize, y: usize, z: usize| (field[air_noise_idx(x, y, z)] as f32) / 255.0;
    let a = air_noise_lerp(
        air_noise_lerp(at(x0, y0, z0), at(x1, y0, z0), fx),
        air_noise_lerp(at(x0, y1, z0), at(x1, y1, z0), fx),
        fy,
    );
    let b = air_noise_lerp(
        air_noise_lerp(at(x0, y0, z1), at(x1, y0, z1), fx),
        air_noise_lerp(at(x0, y1, z1), at(x1, y1, z1), fx),
        fy,
    );
    air_noise_lerp(a, b, fz)
}

// ===========================================================================
// 4. AirScene Hot-Path Stepping (Wind, Follow, NightMist, Pollen, Ambient, Drift)
// ===========================================================================

const AIR_WAVE_FREQ: f32 = 0.32;
const AIR_CALM: f32 = 0.05;
const AIR_WANDER: f32 = 0.1;
const AIR_RATE_LO: f32 = 0.25;
const AIR_RATE_HI: f32 = 0.6;
const AIR_FOLLOW_TAU: f32 = 1.0;
const AIR_RACE_PER_SPEED: f32 = 3.0;
const AIR_RACE_TAU: f32 = 0.15;
const AIR_KICK_TAU: f32 = 2.0;
const AIR_MOTE_FADE_IN: f32 = 1.0;
const AIR_POLLEN_HALF: f32 = 22.0;
const AIR_POLLEN_EDGE: f32 = 0.35;
const AIR_POLLEN_LOW: f32 = 0.35;
const AIR_POLLEN_HIGH: f32 = 7.0;
const AIR_POLLEN_SETTLE: f32 = 3.0;
const AIR_POLLEN_SALT: u32 = 0x5BD1_E995;
const AIR_AMBIENT_HALF: f32 = 24.0;
const AIR_AMBIENT_SALT: u32 = 0x3C6E_F372;
const AIR_DRIFT_SALT: u32 = 0x94D0_49BB;
const AIR_BASE_MIST: f32 = 0.3;
const AIR_MIST_HOLD_SHARE: f32 = 0.20;
const AIR_MAX_MIST_DEPTH: f32 = 0.42;
const AIR_PLACED_SHARE: f32 = 0.25;
const AIR_CREEP: f32 = 2.0;
const AIR_CREEP_REACH: f32 = 6.0;
const AIR_DUSK_TAU: f32 = 60.0;
const AIR_DAWNED: f32 = 1e-3;
const AIR_SQRT2: f32 = 1.414_213_56;

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn air_hash(key: u32, n: u32) -> f32 {
    let h = grass_hash(key.wrapping_add(n.wrapping_mul(0x632B_E5AB)));
    ((h >> 8) as f32) * (1.0 / 16_777_216.0)
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn air_rate(h: f32) -> f32 {
    AIR_RATE_LO + (AIR_RATE_HI - AIR_RATE_LO) * h
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn air_wrap_span(v: f32, min_v: f32, span: f32) -> f32 {
    if !v.is_finite() || !min_v.is_finite() || !span.is_finite() || span <= 0.0 {
        return if min_v.is_finite() { min_v } else { 0.0 };
    }
    let off = v - min_v;
    let r = min_v + (off - span * floor_f32(off / span));
    if r.is_finite() { r } else { min_v }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn air_edge_fade(px: f32, py: f32, feet_x: f32, feet_y: f32, half: f32, edge: f32) -> f32 {
    if !px.is_finite() || !py.is_finite() || !feet_x.is_finite() || !feet_y.is_finite()
        || !(half > 0.0) || !(edge > 0.0)
    {
        return 0.0;
    }
    let dx = px - feet_x;
    let dy = py - feet_y;
    (half - sqrt_f32(dx * dx + dy * dy)) / (edge * half)
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn air_col_lookup(floor: &[f32], laid: bool, ox: i32, oy: i32, x: f32, y: f32) -> i32 {
    if !laid || !x.is_finite() || !y.is_finite() || floor.len() < AIR_GRID_CELLS {
        return -1;
    }
    let fx = floor_f32(x) as i64 - (ox as i64);
    let fy = floor_f32(y) as i64 - (oy as i64);
    if fx < 0 || fx >= AIR_GRID_SIDE as i64 || fy < 0 || fy >= AIR_GRID_SIDE as i64 {
        return -1;
    }
    let c = (fy as usize) * AIR_GRID_SIDE + (fx as usize);
    if floor[c].is_nan() { -1 } else { c as i32 }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn air_turn_z(v: [f32; 3], by: f32) -> [f32; 3] {
    if by == 0.0 || !by.is_finite() {
        return v;
    }
    let s = sin_f32(by);
    let c = cos_f32(by);
    [v[0] * c - v[1] * s, v[0] * s + v[1] * c, v[2]]
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn air_float_grain(
    pos: &mut [f32; 3],
    vel: &mut [f32; 3],
    kick: &mut [f32; 3],
    spin: f32,
    phase: [f32; 3],
    rate: [f32; 3],
    clock: f32,
    air: [f32; 3],
    follow: f32,
    fade: f32,
    dt: f32,
) {
    let wx = rate[0] * clock + phase[0];
    let wy = rate[1] * clock + phase[1];
    let wz = rate[2] * clock + phase[2];
    let own_x = AIR_WANDER * sin_f32(wx);
    let own_y = AIR_WANDER * sin_f32(wy);
    let own_z = AIR_WANDER * 0.5 * sin_f32(wz);
    vel[0] += (air[0] + own_x - vel[0]) * follow;
    vel[1] += (air[1] + own_y - vel[1]) * follow;
    vel[2] += (air[2] + own_z - vel[2]) * follow;
    let turned = air_turn_z(*kick, spin * dt);
    kick[0] = turned[0] * fade;
    kick[1] = turned[1] * fade;
    kick[2] = turned[2] * fade;
    pos[0] += (vel[0] + kick[0]) * dt;
    pos[1] += (vel[1] + kick[1]) * dt;
    pos[2] += (vel[2] + kick[2]) * dt;
}

/// Advance coherent wind wave (`AirScene.StepWindWave`), NaN/Inf-guarded.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn air_step_wind_wave(
    w: &mut AirWindWavePod,
    dt: f32,
    wind_x: f32,
    wind_y: f32,
    active: bool,
    front_live: bool,
    front_strength: f32,
) {
    w.prev_dir_x = w.dir_x;
    w.prev_dir_y = w.dir_y;
    w.prev_phase = w.phase;
    w.prev_amp = w.amp;
    if !dt.is_finite() || dt <= 0.0 {
        return;
    }
    let wx = if wind_x.is_finite() { wind_x } else { 0.0 };
    let wy = if wind_y.is_finite() { wind_y } else { 0.0 };
    let speed = sqrt_f32(wx * wx + wy * wy);
    if !active || !speed.is_finite() || speed <= AIR_CALM {
        let decay = exp_f32(-dt * 2.5);
        w.amp = if w.amp.is_finite() { w.amp * decay } else { 0.0 };
        if w.amp < 1e-4 {
            w.amp = 0.0;
            w.dir_x = 0.0;
            w.dir_y = 0.0;
        }
        return;
    }
    let dx = wx / speed;
    let dy = wy / speed;
    let cur_lsq = w.dir_x * w.dir_x + w.dir_y * w.dir_y;
    if !cur_lsq.is_finite() || cur_lsq < 1e-4 {
        w.dir_x = dx;
        w.dir_y = dy;
    } else {
        let cur_ang = atan2_f32(w.dir_y, w.dir_x);
        let dst_ang = atan2_f32(dy, dx);
        let mut diff = dst_ang - cur_ang;
        if diff > core::f32::consts::PI {
            diff -= core::f32::consts::TAU;
        } else if diff < -core::f32::consts::PI {
            diff += core::f32::consts::TAU;
        }
        let turn = 1.0 - exp_f32(-dt * 2.5);
        let ang = cur_ang + diff * turn;
        w.dir_x = cos_f32(ang);
        w.dir_y = sin_f32(ang);
    }
    let clock_mod = core::f32::consts::TAU * 256.0;
    let phase_mod = core::f32::consts::TAU * 64.0;
    let cur_clock = if w.clock.is_finite() { w.clock } else { 0.0 };
    let cur_phase = if w.phase.is_finite() { w.phase } else { 0.0 };
    let nc = cur_clock + dt;
    w.clock = nc - clock_mod * floor_f32(nc / clock_mod);
    let np = cur_phase + dt * (1.2 + speed * 0.55);
    w.phase = np - phase_mod * floor_f32(np / phase_mod);

    let breath = 0.55 + 0.30 * sin_f32(w.clock * 0.85) + 0.15 * sin_f32(w.clock * 0.37 + 1.3);
    let fs = if front_live && front_strength.is_finite() {
        0.35 * clamp_f32(front_strength, 0.0, 1.5)
    } else {
        0.0
    };
    let target_amp = clamp_f32(clamp_f32(speed / 2.2, 0.12, 1.0) * breath + fs, 0.0, 1.25);
    let ramp = 1.0 - exp_f32(-dt * 2.2);
    let cur_amp = if w.amp.is_finite() { w.amp } else { 0.0 };
    w.amp = cur_amp + (target_amp - cur_amp) * ramp;
}

/// Coherent wind-wave crest surge at `(x, y)` (`AirScene.WaveSurgeAt`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn air_wave_surge_raw(
    amp: f32,
    dir_x: f32,
    dir_y: f32,
    phase: f32,
    x: f32,
    y: f32,
    gust_mask: f32,
) -> f32 {
    if !(amp > 0.0) || !(gust_mask > 0.0) || !x.is_finite() || !y.is_finite() {
        return 0.0;
    }
    let u = 0.5 + 0.5 * sin_f32((x * dir_x + y * dir_y) * AIR_WAVE_FREQ - phase);
    amp * (u * u) * gust_mask
}

/// In-place 64x64 column grid shift (`AirScene.Shift`), overflow-free on extreme `(dx, dy)`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn air_grid_shift_f32(a: &mut [f32], dx: i32, dy: i32, none: f32) {
    if (dx == 0 && dy == 0) || a.len() < AIR_GRID_CELLS {
        return;
    }
    let mut j = 0usize;
    while j < AIR_GRID_SIDE {
        let y = if dy >= 0 { j } else { AIR_GRID_SIDE - 1 - j };
        let row = y * AIR_GRID_SIDE;
        let mut i = 0usize;
        while i < AIR_GRID_SIDE {
            let x = if dx >= 0 { i } else { AIR_GRID_SIDE - 1 - i };
            a[row + x] = match air_grid_shift_src(x, y, dx, dy, AIR_GRID_SIDE) {
                Some(src_idx) => a[src_idx],
                None => none,
            };
            i += 1;
        }
        j += 1;
    }
}

/// Full 2-pass chamfer distance + night-mist rest layout (`AirScene.LayMistRest`) in one call.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn air_lay_mist_rest(
    floor: &[f32],
    wet: &[u8],
    spare: &mut [f32],
    mist_rest: &mut [f32],
    fx0: i32,
    fx1: i32,
    fy0: i32,
    fy1: i32,
    swamp: bool,
    hold_raw: f32,
) -> AirGridBoxOut {
    let empty = AirGridBoxOut {
        x0: AIR_GRID_SIDE as i32,
        x1: -1,
        y0: AIR_GRID_SIDE as i32,
        y1: -1,
    };
    if floor.len() < AIR_GRID_CELLS
        || wet.len() < AIR_GRID_CELLS
        || spare.len() < AIR_GRID_CELLS
        || mist_rest.len() < AIR_GRID_CELLS
        || fx0 > fx1
        || fy0 > fy1
        || fx0 < 0
        || fy0 < 0
        || fx1 >= AIR_GRID_SIDE as i32
        || fy1 >= AIR_GRID_SIDE as i32
    {
        return empty;
    }
    let bx0 = if fx0 > 0 { (fx0 - 1) as usize } else { 0 };
    let bx1 = if fx1 + 1 < AIR_GRID_SIDE as i32 {
        (fx1 + 1) as usize
    } else {
        AIR_GRID_SIDE - 1
    };
    let by0 = if fy0 > 0 { (fy0 - 1) as usize } else { 0 };
    let by1 = if fy1 + 1 < AIR_GRID_SIDE as i32 {
        (fy1 + 1) as usize
    } else {
        AIR_GRID_SIDE - 1
    };
    let mut y = by0;
    while y <= by1 {
        let row = y * AIR_GRID_SIDE;
        let mut x = bx0;
        while x <= bx1 {
            spare[row + x] = f32::INFINITY;
            x += 1;
        }
        y += 1;
    }
    let ux0 = fx0 as usize;
    let ux1 = fx1 as usize;
    let uy0 = fy0 as usize;
    let uy1 = fy1 as usize;
    y = uy0;
    while y <= uy1 {
        let row = y * AIR_GRID_SIDE;
        let mut x = ux0;
        while x <= ux1 {
            if wet[row + x] != 0 {
                spare[row + x] = 0.0;
            }
            x += 1;
        }
        y += 1;
    }
    let near = |d: &[f32], gx: i32, gy: i32| -> f32 {
        if gx >= 0 && gx < AIR_GRID_SIDE as i32 && gy >= 0 && gy < AIR_GRID_SIDE as i32 {
            d[(gy as usize) * AIR_GRID_SIDE + (gx as usize)]
        } else {
            f32::INFINITY
        }
    };
    let reach = |d: &mut [f32], gx: i32, gy: i32, side: i32| {
        let c = (gy as usize) * AIR_GRID_SIDE + (gx as usize);
        if floor[c].is_nan() {
            return;
        }
        let mut best = d[c];
        best = min_f32(best, near(d, gx + side, gy) + 1.0);
        best = min_f32(best, near(d, gx, gy + side) + 1.0);
        best = min_f32(best, near(d, gx + side, gy + side) + AIR_SQRT2);
        best = min_f32(best, near(d, gx - side, gy + side) + AIR_SQRT2);
        d[c] = best;
    };
    let mut yi = fy0;
    while yi <= fy1 {
        let mut xi = fx0;
        while xi <= fx1 {
            reach(spare, xi, yi, -1);
            xi += 1;
        }
        yi += 1;
    }
    yi = fy1;
    while yi >= fy0 {
        let mut xi = fx1;
        while xi >= fx0 {
            reach(spare, xi, yi, 1);
            xi -= 1;
        }
        yi -= 1;
    }
    let h_in = if hold_raw.is_finite() { hold_raw } else { 1.0 };
    let hold = 1.0 + AIR_MIST_HOLD_SHARE * (h_in - 1.0);
    let lay = min_f32(AIR_BASE_MIST * (if swamp { 1.15 } else { 1.0 }) * hold, AIR_MAX_MIST_DEPTH);
    let dry = if swamp {
        min_f32(AIR_BASE_MIST * 0.48 * hold, AIR_MAX_MIST_DEPTH)
    } else {
        0.0
    };
    let mut mx0 = AIR_GRID_SIDE as i32;
    let mut mx1 = -1i32;
    let mut my0 = AIR_GRID_SIDE as i32;
    let mut my1 = -1i32;
    y = uy0;
    while y <= uy1 {
        let row = y * AIR_GRID_SIDE;
        let mut x = ux0;
        while x <= ux1 {
            let c = row + x;
            if floor[c].is_nan() {
                mist_rest[c] = 0.0;
            } else {
                let dc = spare[c];
                let near_v = if dc <= AIR_CREEP_REACH {
                    lay * exp_f32(-dc / AIR_CREEP)
                } else {
                    0.0
                };
                let v = max_f32(dry, near_v);
                mist_rest[c] = v;
                if v > 0.0 {
                    let xi = x as i32;
                    let yi2 = y as i32;
                    if xi < mx0 { mx0 = xi; }
                    if xi > mx1 { mx1 = xi; }
                    if yi2 < my0 { my0 = yi2; }
                    if yi2 > my1 { my1 = yi2; }
                }
            }
            x += 1;
        }
        y += 1;
    }
    y = by0;
    while y <= by1 {
        let row = y * AIR_GRID_SIDE;
        let mut x = bx0;
        while x <= bx1 {
            spare[row + x] = 0.0;
            x += 1;
        }
        y += 1;
    }
    AirGridBoxOut {
        x0: mx0,
        x1: mx1,
        y0: my0,
        y1: my1,
    }
}

/// Bilinear semi-Lagrangian night-mist advection (`AirScene.Carry`) in one call.
/// Fixes C# `i32` overflow when `by` is non-finite or very large.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn air_carry_mist(
    floor: &[f32],
    from: &[f32],
    to: &mut [f32],
    fx0: i32,
    fx1: i32,
    fy0: i32,
    fy1: i32,
    mx0: i32,
    mx1: i32,
    my0: i32,
    my1: i32,
    by_x: f32,
    by_y: f32,
) -> AirGridBoxOut {
    let empty = AirGridBoxOut {
        x0: AIR_GRID_SIDE as i32,
        x1: -1,
        y0: AIR_GRID_SIDE as i32,
        y1: -1,
    };
    if floor.len() < AIR_GRID_CELLS
        || from.len() < AIR_GRID_CELLS
        || to.len() < AIR_GRID_CELLS
        || !by_x.is_finite()
        || !by_y.is_finite()
        || fx0 > fx1
        || mx0 > mx1
    {
        return empty;
    }
    let dx0_f = floor_f32(-by_x);
    let dy0_f = floor_f32(-by_y);
    if !dx0_f.is_finite() || !dy0_f.is_finite() || abs_f32(dx0_f) > 1e6 || abs_f32(dy0_f) > 1e6 {
        return empty;
    }
    let dx0 = dx0_f as i64;
    let dy0 = dy0_f as i64;
    let fx = -by_x - dx0_f;
    let fy = -by_y - dy0_f;
    let cx0 = (fx0 as i64).max((mx0 as i64) - dx0 - 1).max(0);
    let cx1 = (fx1 as i64).min((mx1 as i64) - dx0).min((AIR_GRID_SIDE - 1) as i64);
    let cy0 = (fy0 as i64).max((my0 as i64) - dy0 - 1).max(0);
    let cy1 = (fy1 as i64).min((my1 as i64) - dy0).min((AIR_GRID_SIDE - 1) as i64);
    let mut nx0 = AIR_GRID_SIDE as i32;
    let mut nx1 = -1i32;
    let mut ny0 = AIR_GRID_SIDE as i32;
    let mut ny1 = -1i32;
    let mut y = cy0;
    while y <= cy1 {
        let row = (y as usize) * AIR_GRID_SIDE;
        let y0 = y + dy0;
        let y0_in = y0 >= 0 && y0 < AIR_GRID_SIDE as i64;
        let y1_in = y0 + 1 >= 0 && y0 + 1 < AIR_GRID_SIDE as i64;
        let r0 = if y0_in { (y0 as usize) * AIR_GRID_SIDE } else { 0 };
        let r1 = if y1_in { ((y0 + 1) as usize) * AIR_GRID_SIDE } else { 0 };
        let mut x = cx0;
        while x <= cx1 {
            let c = row + (x as usize);
            if floor[c].is_nan() {
                to[c] = 0.0;
            } else {
                let x0 = x + dx0;
                let x0_in = x0 >= 0 && x0 < AIR_GRID_SIDE as i64;
                let x1_in = x0 + 1 >= 0 && x0 + 1 < AIR_GRID_SIDE as i64;
                let ux0 = if x0_in { x0 as usize } else { 0 };
                let ux1 = if x1_in { (x0 + 1) as usize } else { 0 };
                let a00 = if y0_in && x0_in { from[r0 + ux0] } else { 0.0 };
                let a10 = if y0_in && x1_in { from[r0 + ux1] } else { 0.0 };
                let a01 = if y1_in && x0_in { from[r1 + ux0] } else { 0.0 };
                let a11 = if y1_in && x1_in { from[r1 + ux1] } else { 0.0 };
                let low = a00 + fx * (a10 - a00);
                let high = a01 + fx * (a11 - a01);
                let v = low + fy * (high - low);
                to[c] = v;
                if v > 0.0 {
                    let xi = x as i32;
                    let yi = y as i32;
                    if xi < nx0 { nx0 = xi; }
                    if xi > nx1 { nx1 = xi; }
                    if yi < ny0 { ny0 = yi; }
                    if yi > ny1 { ny1 = yi; }
                }
            }
            x += 1;
        }
        y += 1;
    }
    AirGridBoxOut {
        x0: nx0,
        x1: nx1,
        y0: ny0,
        y1: ny1,
    }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn air_step_dusk(dusk: f32, target_full: bool, dt: f32) -> f32 {
    let was = if dusk.is_finite() { clamp_f32(dusk, 0.0, 1.0) } else { 0.0 };
    if !dt.is_finite() || dt <= 0.0 {
        return was;
    }
    let to = if target_full { 1.0 } else { 0.0 };
    if abs_f32(to - was) < AIR_DAWNED {
        to
    } else {
        was + (to - was) * (1.0 - exp_f32(-dt / AIR_DUSK_TAU))
    }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn air_mist_shown(
    mist_on: bool,
    dusk: f32,
    mist: f32,
    gap: f32,
    laid: f32,
    source_depth: f32,
) -> f32 {
    if !mist_on {
        return 0.0;
    }
    let d = if dusk.is_finite() { clamp_f32(dusk, 0.0, 1.0) } else { 0.0 };
    let m = if mist.is_finite() { max_f32(mist, 0.0) } else { 0.0 };
    let g = if gap.is_finite() { clamp_f32(gap, 0.0, 1.0) } else { 0.0 };
    let l = if laid.is_finite() && source_depth.is_finite() {
        min_f32(max_f32(laid, 0.0), max_f32(source_depth, 0.0))
    } else {
        0.0
    };
    min_f32(d * m * (1.0 - g) + AIR_PLACED_SHARE * l, AIR_MAX_MIST_DEPTH)
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn air_init_grain(
    i: usize,
    key: u32,
    p: [f32; 3],
    clock: f32,
    pos: &mut [[f32; 3]],
    vel: &mut [[f32; 3]],
    kick: &mut [[f32; 3]],
    spin: &mut [f32],
    phase: &mut [[f32; 3]],
    rate: &mut [[f32; 3]],
    dark: &mut [u8],
    born: &mut [f32],
) {
    pos[i] = p;
    vel[i] = [0.0, 0.0, 0.0];
    kick[i] = [0.0, 0.0, 0.0];
    spin[i] = 0.0;
    phase[i] = [
        core::f32::consts::TAU * air_hash(key, 3),
        core::f32::consts::TAU * air_hash(key, 4),
        core::f32::consts::TAU * air_hash(key, 5),
    ];
    rate[i] = [
        air_rate(air_hash(key, 6)),
        air_rate(air_hash(key, 7)),
        air_rate(air_hash(key, 8)),
    ];
    dark[i] = 0;
    born[i] = clock;
}

/// Batched `AirScene.SeedPollen` over all `AIR_MAX_POLLEN` grains in one call.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn air_seed_pollen(
    feet_x: f32,
    feet_y: f32,
    clock: f32,
    laid: bool,
    ox: i32,
    oy: i32,
    floor: &[f32],
    pos: &mut [[f32; 3]],
    vel: &mut [[f32; 3]],
    kick: &mut [[f32; 3]],
    spin: &mut [f32],
    phase: &mut [[f32; 3]],
    rate: &mut [[f32; 3]],
    dark: &mut [u8],
    births: &mut [u32],
    born: &mut [f32],
    home_up: &mut [f32],
) {
    let n = AIR_MAX_POLLEN
        .min(pos.len())
        .min(vel.len())
        .min(kick.len())
        .min(spin.len())
        .min(phase.len())
        .min(rate.len())
        .min(dark.len())
        .min(births.len())
        .min(born.len())
        .min(home_up.len());
    let mut i = 0usize;
    while i < n {
        let b = births[i];
        births[i] = b.wrapping_add(1);
        let key = ((i as u32).wrapping_mul(0x9E37_79B1) ^ b.wrapping_mul(0x85EB_CA77)) ^ AIR_POLLEN_SALT;
        let x = feet_x + AIR_POLLEN_HALF * (2.0 * air_hash(key, 0) - 1.0);
        let y = feet_y + AIR_POLLEN_HALF * (2.0 * air_hash(key, 1) - 1.0);
        let hu = AIR_POLLEN_LOW + (AIR_POLLEN_HIGH - AIR_POLLEN_LOW) * pow_f32(air_hash(key, 2), 1.45);
        home_up[i] = hu;
        let c = air_col_lookup(floor, laid, ox, oy, x, y);
        let z = (if c >= 0 { floor[c as usize] } else { 0.0 }) + hu;
        air_init_grain(i, key, [x, y, z], clock, pos, vel, kick, spin, phase, rate, dark, born);
        dark[i] = if c < 0 { 1 } else { 0 };
        i += 1;
    }
}

/// Batched `AirScene.StepPollen` over all 2048 grains in one FFI call (zero allocations).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn air_step_pollen(
    params: &AirGrainStepParams,
    floor: &[f32],
    gust_masks: Option<&[f32]>,
    pos: &mut [[f32; 3]],
    vel: &mut [[f32; 3]],
    kick: &mut [[f32; 3]],
    spin: &[f32],
    phase: &[[f32; 3]],
    rate: &[[f32; 3]],
    dark: &mut [u8],
    home_up: &[f32],
) {
    if !params.dt.is_finite() || params.dt <= 0.0 {
        return;
    }
    let n = AIR_MAX_POLLEN
        .min(pos.len())
        .min(vel.len())
        .min(kick.len())
        .min(spin.len())
        .min(phase.len())
        .min(rate.len())
        .min(dark.len())
        .min(home_up.len());
    let front_live = params.front_live != 0;
    let laid = params.laid != 0;
    let air_x = params.drift_x + if front_live { params.front_dir_x * (AIR_RACE_PER_SPEED * params.front_strength) } else { 0.0 };
    let air_y = params.drift_y + if front_live { params.front_dir_y * (AIR_RACE_PER_SPEED * params.front_strength) } else { 0.0 };
    let follow = 1.0 - exp_f32(-params.dt / if front_live { AIR_RACE_TAU } else { AIR_FOLLOW_TAU });
    let fade = exp_f32(-params.dt / AIR_KICK_TAU);
    let wave_on = params.wave_amp > 0.0;
    let inv_settle = 1.0 / AIR_POLLEN_SETTLE;
    let span = 2.0 * AIR_POLLEN_HALF;
    let min_x = params.feet_x - AIR_POLLEN_HALF;
    let min_y = params.feet_y - AIR_POLLEN_HALF;
    let mut i = 0usize;
    while i < n {
        let p0 = pos[i];
        let c = air_col_lookup(floor, laid, params.ox, params.oy, p0[0], p0[1]);
        let home = if c >= 0 { (floor[c as usize] + home_up[i] - p0[2]) * inv_settle } else { 0.0 };
        let drive = if wave_on {
            let gm = match gust_masks {
                Some(gm_s) if i < gm_s.len() => gm_s[i],
                _ => 1.0,
            };
            let surge = air_wave_surge_raw(
                params.wave_amp,
                params.wave_dir_x,
                params.wave_dir_y,
                params.wave_phase,
                p0[0],
                p0[1],
                gm,
            );
            [
                air_x + params.wave_dir_x * (surge * 0.65),
                air_y + params.wave_dir_y * (surge * 0.65),
                home + surge * 0.14,
            ]
        } else {
            [air_x, air_y, home]
        };
        air_float_grain(
            &mut pos[i],
            &mut vel[i],
            &mut kick[i],
            spin[i],
            phase[i],
            rate[i],
            params.clock,
            drive,
            follow,
            fade,
            params.dt,
        );
        let mut p = pos[i];
        let wx = air_wrap_span(p[0], min_x, span);
        let wy = air_wrap_span(p[1], min_y, span);
        let wrapped = abs_f32(wx - p[0]) > 1.0 || abs_f32(wy - p[1]) > 1.0;
        if wrapped {
            p[0] = wx;
            p[1] = wy;
        }
        let nc = air_col_lookup(floor, laid, params.ox, params.oy, p[0], p[1]);
        if wrapped && nc >= 0 {
            p[2] = floor[nc as usize] + home_up[i];
        }
        pos[i] = p;
        dark[i] = if nc < 0 { 1 } else { 0 };
        i += 1;
    }
}

/// Batched `AirScene.PackPollen` into `into` (`[count, 0, 0, 0]` header + lit pollen records).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn air_pack_pollen(
    clock: f32,
    feet_x: f32,
    feet_y: f32,
    pos: &[[f32; 3]],
    dark: &[u8],
    born: &[f32],
    into: &mut [[f32; 4]],
) -> i32 {
    if into.is_empty() {
        return 0;
    }
    let max_out = air_pollen_pack_cap(into.len());
    let src_n = AIR_MAX_POLLEN.min(pos.len()).min(dark.len()).min(born.len());
    let mut n = 0usize;
    let mut i = 0usize;
    while i < src_n && n < max_out {
        if dark[i] == 0 {
            let p = pos[i];
            let edge = air_edge_fade(p[0], p[1], feet_x, feet_y, AIR_POLLEN_HALF, AIR_POLLEN_EDGE);
            let glow = clamp_f32(min_f32((clock - born[i]) / AIR_MOTE_FADE_IN, edge), 0.0, 1.0);
            n += 1;
            into[n] = [p[0], p[1], p[2], glow];
        }
        i += 1;
    }
    into[0] = [n as f32, 0.0, 0.0, 0.0];
    (n + 1) as i32
}

/// Batched `AirScene.SeedAmbient` over all 512 ambient grains in one call.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn air_seed_ambient(
    layer: u8,
    feet_x: f32,
    feet_y: f32,
    clock: f32,
    laid: bool,
    indoors: bool,
    night: bool,
    ox: i32,
    oy: i32,
    dark_w: i32,
    dark_h: i32,
    dark_outside: bool,
    dark_rows: &[i32],
    floor: &[f32],
    pos: &mut [[f32; 3]],
    vel: &mut [[f32; 3]],
    kick: &mut [[f32; 3]],
    spin: &mut [f32],
    phase: &mut [[f32; 3]],
    rate: &mut [[f32; 3]],
    dark: &mut [u8],
    births: &mut [u32],
    born: &mut [f32],
    home_up: &mut [f32],
    variant: &mut [u8],
) {
    let n = AIR_MAX_AMBIENT
        .min(pos.len())
        .min(vel.len())
        .min(kick.len())
        .min(spin.len())
        .min(phase.len())
        .min(rate.len())
        .min(dark.len())
        .min(births.len())
        .min(born.len())
        .min(home_up.len())
        .min(variant.len());
    let mut i = 0usize;
    while i < n {
        let b = births[i];
        births[i] = b.wrapping_add(1);
        let key = ((i as u32).wrapping_mul(0x9E37_79B1) ^ b.wrapping_mul(0x85EB_CA77)) ^ AIR_AMBIENT_SALT;
        let x = feet_x + AIR_AMBIENT_HALF * (2.0 * air_hash(key, 0) - 1.0);
        let y = feet_y + AIR_AMBIENT_HALF * (2.0 * air_hash(key, 1) - 1.0);
        let h = air_hash(key, 2);
        let kd = air_hash(key, 9);
        let (v, hu) = match layer {
            AIR_AMBIENT_SAND => (
                if kd < 0.70 { 0u8 } else { 1u8 },
                0.08 + 2.72 * pow_f32(h, 2.2),
            ),
            AIR_AMBIENT_FROST => (if kd < 0.65 { 0u8 } else { 1u8 }, 0.25 + 7.25 * h),
            AIR_AMBIENT_EMBERS => {
                if kd < 0.45 {
                    (0u8, 0.15 + 5.80 * h)
                } else {
                    (1u8, 0.30 + 6.20 * h)
                }
            }
            AIR_AMBIENT_SPORES => {
                if !indoors && night && (i & 3) == 0 {
                    (1u8, 0.45 + 2.35 * h)
                } else {
                    (0u8, 0.25 + 4.25 * h)
                }
            }
            _ => (0u8, 0.20 + 4.80 * pow_f32(h, 1.3)),
        };
        variant[i] = v;
        home_up[i] = hu;
        let c = air_col_lookup(floor, laid, ox, oy, x, y);
        let z = (if c >= 0 { floor[c as usize] } else { 0.0 }) + hu;
        air_init_grain(i, key, [x, y, z], clock, pos, vel, kick, spin, phase, rate, dark, born);
        let gx = floor_f32(x * 0.1) as i32;
        let gy = floor_f32(y * 0.1) as i32;
        let is_dark = c < 0 || (indoors && air_is_dark_tile_cell(gx, gy, dark_w, dark_h, dark_outside, dark_rows));
        dark[i] = if is_dark { 1 } else { 0 };
        i += 1;
    }
}

/// Batched `AirScene.StepAmbient` over all 512 ambient preset grains in one FFI call.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn air_step_ambient(
    params: &AirGrainStepParams,
    floor: &[f32],
    dark_rows: &[i32],
    gust_masks: Option<&[f32]>,
    pos: &mut [[f32; 3]],
    vel: &mut [[f32; 3]],
    kick: &mut [[f32; 3]],
    spin: &[f32],
    phase: &[[f32; 3]],
    rate: &[[f32; 3]],
    dark: &mut [u8],
    born: &mut [f32],
    home_up: &[f32],
    variant: &[u8],
) {
    if !params.dt.is_finite() || params.dt <= 0.0 {
        return;
    }
    let n = AIR_MAX_AMBIENT
        .min(pos.len())
        .min(vel.len())
        .min(kick.len())
        .min(spin.len())
        .min(phase.len())
        .min(rate.len())
        .min(dark.len())
        .min(born.len())
        .min(home_up.len())
        .min(variant.len());
    let front_live = params.front_live != 0;
    let laid = params.laid != 0;
    let indoors = params.indoors != 0;
    let dark_outside = params.dark_outside != 0;
    let fvx = if front_live { params.front_dir_x * (AIR_RACE_PER_SPEED * params.front_strength) } else { 0.0 };
    let fvy = if front_live { params.front_dir_y * (AIR_RACE_PER_SPEED * params.front_strength) } else { 0.0 };
    let follow = 1.0 - exp_f32(-params.dt / if front_live { AIR_RACE_TAU } else { AIR_FOLLOW_TAU });
    let fade = exp_f32(-params.dt / AIR_KICK_TAU);
    let wave_on = params.wave_amp > 0.0;
    let base_sand = [params.drift_x * 1.45 + params.wind_dir_x * 0.35 + fvx, params.drift_y * 1.45 + params.wind_dir_y * 0.35 + fvy];
    let base_frost = [params.drift_x * 1.15 + fvx, params.drift_y * 1.15 + fvy];
    let lat = [-params.wind_dir_y, params.wind_dir_x];
    let base_e0 = [params.drift_x * 0.90 + fvx, params.drift_y * 0.90 + fvy];
    let base_e1 = [params.drift_x * 0.85 + fvx, params.drift_y * 0.85 + fvy];
    let base_s0 = [params.drift_x * 0.55 + fvx * 0.65, params.drift_y * 0.55 + fvy * 0.65];
    let base_s1 = [params.drift_x * 0.25 + fvx * 0.35, params.drift_y * 0.25 + fvy * 0.35];
    let base_spray = [params.drift_x * 1.35 + params.wind_dir_x * 0.45 + fvx, params.drift_y * 1.35 + params.wind_dir_y * 0.45 + fvy];
    let frost_clk = params.clock * 1.8;
    let e0_clk = params.clock * 2.2;
    let e1_clk = params.clock * 1.3;
    let sp_clk = params.clock * 1.4;
    let inv_tau = 1.0 / core::f32::consts::TAU;
    let span = 2.0 * AIR_AMBIENT_HALF;
    let min_x = params.feet_x - AIR_AMBIENT_HALF;
    let min_y = params.feet_y - AIR_AMBIENT_HALF;

    let mut i = 0usize;
    while i < n {
        let p0 = pos[i];
        let c = air_col_lookup(floor, laid, params.ox, params.oy, p0[0], p0[1]);
        let fl = if c >= 0 { floor[c as usize] } else { 0.0 };
        let seed = phase[i][0] * inv_tau;
        let v = variant[i];
        let gm = match gust_masks {
            Some(gm_s) if i < gm_s.len() => gm_s[i],
            _ => 1.0,
        };
        let air = match params.layer {
            AIR_AMBIENT_SAND => {
                let home_z = if c >= 0 { (fl + home_up[i] - p0[2]) * 0.45 } else { 0.0 };
                let surge = if wave_on {
                    air_wave_surge_raw(params.wave_amp, params.wave_dir_x, params.wave_dir_y, params.wave_phase, p0[0], p0[1], gm)
                } else { 0.0 };
                [
                    base_sand[0] + params.wave_dir_x * (surge * 1.1),
                    base_sand[1] + params.wave_dir_y * (surge * 1.1),
                    home_z + surge * 0.08,
                ]
            }
            AIR_AMBIENT_FROST => {
                let fall = -(0.28 + 0.27 * seed);
                let flutter = sin_f32(frost_clk + phase[i][1]) * 0.18;
                let mut xy0 = base_frost[0] + lat[0] * flutter;
                let mut xy1 = base_frost[1] + lat[1] * flutter;
                if wave_on {
                    let surge = air_wave_surge_raw(params.wave_amp, params.wave_dir_x, params.wave_dir_y, params.wave_phase, p0[0], p0[1], gm);
                    xy0 += params.wave_dir_x * (surge * 0.7);
                    xy1 += params.wave_dir_y * (surge * 0.7);
                }
                [xy0, xy1, fall]
            }
            AIR_AMBIENT_EMBERS => {
                if v == 0 {
                    let a = e0_clk + phase[i][1];
                    [
                        base_e0[0] + cos_f32(a) * 0.24,
                        base_e0[1] + sin_f32(a) * 0.24,
                        0.35 + 0.50 * seed,
                    ]
                } else {
                    let sway = sin_f32(e1_clk + phase[i][1]) * 0.22;
                    [base_e1[0] + sway, base_e1[1] + 0.5 * sway, -(0.12 + 0.16 * seed)]
                }
            }
            AIR_AMBIENT_SPORES => {
                if v == 1 {
                    let home_z = if c >= 0 {
                        (fl + home_up[i] + 0.35 * sin_f32(sp_clk + phase[i][2]) - p0[2]) * 0.65
                    } else { 0.0 };
                    [base_s1[0], base_s1[1], home_z]
                } else {
                    let home_z = if c >= 0 { (fl + home_up[i] - p0[2]) * 0.35 } else { 0.0 };
                    [base_s0[0], base_s0[1], home_z]
                }
            }
            _ => {
                let surge = if wave_on {
                    air_wave_surge_raw(params.wave_amp, params.wave_dir_x, params.wave_dir_y, params.wave_phase, p0[0], p0[1], gm)
                } else { 0.0 };
                [
                    base_spray[0] + params.wave_dir_x * (surge * 0.9),
                    base_spray[1] + params.wave_dir_y * (surge * 0.9),
                    -0.18 + surge * 0.10,
                ]
            }
        };
        air_float_grain(
            &mut pos[i],
            &mut vel[i],
            &mut kick[i],
            spin[i],
            phase[i],
            rate[i],
            params.clock,
            air,
            follow,
            fade,
            params.dt,
        );
        let mut p = pos[i];
        let wx = air_wrap_span(p[0], min_x, span);
        let wy = air_wrap_span(p[1], min_y, span);
        let wrapped = abs_f32(wx - p[0]) > 1.0 || abs_f32(wy - p[1]) > 1.0;
        if wrapped {
            p[0] = wx;
            p[1] = wy;
        }
        let nc = air_col_lookup(floor, laid, params.ox, params.oy, p[0], p[1]);
        if nc >= 0 {
            let nf = floor[nc as usize];
            if wrapped {
                p[2] = nf + home_up[i];
            }
            if params.layer == AIR_AMBIENT_FROST && p[2] < nf + 0.12 {
                p[2] = nf + 5.5 + 2.0 * seed;
                born[i] = params.clock;
            } else if params.layer == AIR_AMBIENT_EMBERS && v == 0 && p[2] > nf + 6.5 {
                p[2] = nf + 0.15 + 0.60 * seed;
                born[i] = params.clock;
            } else if params.layer == AIR_AMBIENT_EMBERS && v == 1 && p[2] < nf + 0.12 {
                p[2] = nf + 5.0 + 1.8 * seed;
                born[i] = params.clock;
            } else if params.layer == AIR_AMBIENT_SPRAY && p[2] < nf + 0.15 {
                p[2] = nf + 3.2 + 1.8 * seed;
                born[i] = params.clock;
            } else if p[2] < nf + 0.06 {
                p[2] = nf + 0.06;
            }
        }
        pos[i] = p;
        let gx = floor_f32(p[0] * 0.1) as i32;
        let gy = floor_f32(p[1] * 0.1) as i32;
        let is_dark = nc < 0 || (indoors && air_is_dark_tile_cell(gx, gy, params.dark_w, params.dark_h, dark_outside, dark_rows));
        dark[i] = if is_dark { 1 } else { 0 };
        i += 1;
    }
}

/// Batched `AirScene.StepDrift` (spawn + integrate) in one FFI call, with Verus-bounded spawn cap (`<= 16`).
/// `gust_mask` is how much of the wind reaches a world XY (`WorldImpulses.GustMaskAt`, 1 where no impulse plays): it
/// is asked where a streak is about to be born as well as where the live ones are, so none starts in a blast's calm.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn air_step_drift(
    params: &AirDriftStepParams,
    floor: &[f32],
    gust_mask: impl Fn([f32; 2]) -> f32,
    pos: &mut [[f32; 3]],
    vel: &mut [[f32; 3]],
    age: &mut [f32],
    life: &mut [f32],
    seed: &mut [f32],
    live: &mut [u8],
) -> AirDriftStepOut {
    let dt = if params.dt.is_finite() && params.dt > 0.0 { params.dt } else { 0.0 };
    let n = AIR_MAX_DRIFT
        .min(pos.len())
        .min(vel.len())
        .min(age.len())
        .min(life.len())
        .min(seed.len())
        .min(live.len());
    let min_wind = if params.place == AIR_PLACE_DESERT
        || params.place == AIR_PLACE_FROST
        || params.place == AIR_PLACE_COASTAL
    {
        0.20
    } else {
        0.40
    };
    let wdir_lsq = params.wave_dir_x * params.wave_dir_x + params.wave_dir_y * params.wave_dir_y;
    let (dir_x, dir_y) = if wdir_lsq > 1e-4 {
        (params.wave_dir_x, params.wave_dir_y)
    } else if params.speed > 1e-4 && params.speed.is_finite() {
        (params.wind_x / params.speed, params.wind_y / params.speed)
    } else {
        (params.dir_x, params.dir_y)
    };
    let lat_x = -dir_y;
    let lat_y = dir_x;
    let front_live = params.front_live != 0;
    let laid = params.laid != 0;
    let mut intensity = clamp_f32((params.speed - min_wind + 0.05) / 1.8, 0.20, 1.0);
    if front_live {
        intensity = max_f32(intensity, 0.90);
    }
    let spawn_rate = 85.0 * intensity;
    let cur_due = if params.due.is_finite() && params.due >= 0.0 {
        min_f32(params.due, AIR_DRIFT_MAX_SPAWNS as f32)
    } else {
        0.0
    };
    let next_due = min_f32(cur_due + dt * spawn_rate, AIR_DRIFT_MAX_SPAWNS as f32);
    let spawns = air_drift_spawn_budget(floor_f32(next_due) as i64);
    let rem_due = max_f32(0.0, next_due - (spawns as f32));

    let mut next_slot = if params.next_slot >= 0 && (params.next_slot as usize) < n {
        params.next_slot
    } else {
        0
    };
    let mut births = params.births;
    let low_skim = params.place == AIR_PLACE_DESERT || params.place == AIR_PLACE_FROST;

    let mut sp = 0usize;
    while sp < spawns && n > 0 {
        let mut tries = 0usize;
        while tries < 8 {
            let slot = (next_slot as usize) % n;
            next_slot = air_drift_next_slot(slot as i32);
            if live[slot] == 0 {
                births = births.wrapping_add(1);
                let key = ((slot as u32).wrapping_mul(0x9E37_79B1) ^ births.wrapping_mul(0x85EB_CA77)) ^ AIR_DRIFT_SALT;
                let along = -24.0 + 46.0 * air_hash(key, 0);
                let side = (air_hash(key, 1) - 0.5) * 48.0;
                let wx = params.feet_x + dir_x * along + lat_x * side;
                let wy = params.feet_y + dir_y * along + lat_y * side;
                let c = air_col_lookup(floor, laid, params.ox, params.oy, wx, wy);
                if c < 0 {
                    break;
                }
                if gust_mask([wx, wy]) < 0.5 {
                    tries += 1;
                    continue;
                }
                let z_off = if low_skim {
                    0.15 + 3.2 * pow_f32(air_hash(key, 2), 1.6)
                } else {
                    0.35 + 6.5 * pow_f32(air_hash(key, 2), 1.35)
                };
                live[slot] = 1;
                pos[slot] = [wx, wy, floor[c as usize] + z_off];
                vel[slot] = [params.wind_x * 1.4, params.wind_y * 1.4, 0.0];
                age[slot] = 0.0;
                life[slot] = 0.55 + 0.65 * air_hash(key, 3);
                seed[slot] = air_hash(key, 4);
                break;
            }
            tries += 1;
        }
        sp += 1;
    }

    let mut any = 0u8;
    let blend = min_f32(1.0, dt * 6.0);
    let mut i = 0usize;
    while i < n {
        if live[i] != 0 {
            let p0 = pos[i];
            let gm = gust_mask([p0[0], p0[1]]);
            let age_rate = if gm < 0.35 { 1.0 + 4.0 * (1.0 - gm) } else { 1.0 };
            let na = age[i] + dt * age_rate;
            if na >= life[i] {
                live[i] = 0;
            } else {
                age[i] = na;
                let surge = air_wave_surge_raw(
                    params.wave_amp,
                    params.wave_dir_x,
                    params.wave_dir_y,
                    params.wave_phase,
                    p0[0],
                    p0[1],
                    gm,
                );
                let fx = params.wind_x * 1.55
                    + dir_x * (surge * 2.2)
                    + if front_live { params.front_dir_x * (params.front_strength * 2.6 * gm) } else { 0.0 };
                let fy = params.wind_y * 1.55
                    + dir_y * (surge * 2.2)
                    + if front_live { params.front_dir_y * (params.front_strength * 2.6 * gm) } else { 0.0 };
                let swirl = sin_f32(na * 4.2 + seed[i] * core::f32::consts::TAU);
                let tvx = fx + lat_x * (swirl * 0.45);
                let tvy = fy + lat_y * (swirl * 0.45);
                let tvz = 0.25 * cos_f32(na * 3.3 + seed[i] * 11.0);
                vel[i][0] += (tvx - vel[i][0]) * blend;
                vel[i][1] += (tvy - vel[i][1]) * blend;
                vel[i][2] += (tvz - vel[i][2]) * blend;
                let mut p = [
                    p0[0] + vel[i][0] * dt,
                    p0[1] + vel[i][1] * dt,
                    p0[2] + vel[i][2] * dt,
                ];
                let c = air_col_lookup(floor, laid, params.ox, params.oy, p[0], p[1]);
                let dx = p[0] - params.feet_x;
                let dy = p[1] - params.feet_y;
                if c < 0 || dx * dx + dy * dy > 36.0 * 36.0 {
                    live[i] = 0;
                } else {
                    if p[2] < floor[c as usize] + 0.15 {
                        p[2] = floor[c as usize] + 0.15;
                    }
                    pos[i] = p;
                    any = 1;
                }
            }
        }
        i += 1;
    }

    AirDriftStepOut {
        due: rem_due,
        next_slot,
        births,
        any,
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
    }
}

/// Batched `AirScene.DeflectDriftBlast`, fixing C# `Vector3.Normalize(0)` NaN poisoning!
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn air_deflect_drift_blast(
    at: [f32; 3],
    radius: f32,
    pos: &[[f32; 3]],
    vel: &mut [[f32; 3]],
    live: &[u8],
) {
    if !radius.is_finite() || !(radius > 0.0) || !at[0].is_finite() || !at[1].is_finite() || !at[2].is_finite() {
        return;
    }
    let n = AIR_MAX_DRIFT.min(pos.len()).min(vel.len()).min(live.len());
    let mut i = 0usize;
    while i < n {
        if live[i] != 0 {
            let ox = pos[i][0] - at[0];
            let oy = pos[i][1] - at[1];
            let oz = pos[i][2] - at[2];
            let dist = sqrt_f32(ox * ox + oy * oy + oz * oz);
            if dist.is_finite() && dist < radius && dist >= 1e-4 {
                let bx = ox;
                let by = oy;
                let bz = oz + 0.25 * radius;
                let blen = sqrt_f32(bx * bx + by * by + bz * bz);
                if blen.is_finite() && blen > 1e-6 {
                    let mag = 7.5 * (1.0 - dist / radius) / blen;
                    vel[i][0] += bx * mag;
                    vel[i][1] += by * mag;
                    vel[i][2] += bz * mag;
                }
            }
        }
        i += 1;
    }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn air_vec3_finite(x: f32, y: f32, z: f32) -> bool {
    x.is_finite() && y.is_finite() && z.is_finite()
}

// ===========================================================================
// 5. Db Kernels (`TileBuild.Plan`, `TileBuild.Fade`, `TextFontBake`, `DbEmitterChannels`, `SeamDraw`)
// ===========================================================================

/// Bounds-checked merged-mesh face plane builder (`TileBuild.Faces`).
/// Fixes C# unchecked index access and zero-area normal NaN propagation.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn tile_plan_build_faces(
    positions: &[[f32; 3]],
    indices: &[u32],
    out_faces: &mut [TileFaceOut],
) -> usize {
    let tris = (indices.len() / 3).min(out_faces.len());
    let vlen = positions.len();
    let mut t = 0usize;
    while t < tris {
        let a = indices[t * 3];
        let b = indices[t * 3 + 1];
        let c = indices[t * 3 + 2];
        if tile_plan_face_indices_valid(a, b, c, vlen) {
            let pa = positions[a as usize];
            let pb = positions[b as usize];
            let pc = positions[c as usize];
            let cross = v3_cross(v3_sub(pb, pa), v3_sub(pc, pa));
            let len = sqrt_f32(v3_dot(cross, cross));
            let n = if len.is_finite() && len > 1e-12 {
                [cross[0] / len, cross[1] / len, cross[2] / len]
            } else {
                [0.0, 0.0, 1.0]
            };
            let dist = -v3_dot(n, pa);
            out_faces[t] = TileFaceOut {
                v0: a as i32,
                v1: b as i32,
                v2: c as i32,
                nx: n[0],
                ny: n[1],
                nz: n[2],
                dist: if dist.is_finite() { dist } else { 0.0 },
                valid: 1,
                _pad0: 0,
                _pad1: 0,
                _pad2: 0,
            };
        } else {
            out_faces[t] = TileFaceOut {
                v0: 0,
                v1: 0,
                v2: 0,
                nx: 0.0,
                ny: 0.0,
                nz: 1.0,
                dist: 0.0,
                valid: 0,
                _pad0: 0,
                _pad1: 0,
                _pad2: 0,
            };
        }
        t += 1;
    }
    tris
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn tile_fade_box_behind(
    lo: [f32; 3],
    hi: [f32; 3],
    eye: [f32; 3],
    fwd: [f32; 3],
) -> bool {
    if !lo[0].is_finite() || !hi[0].is_finite() || lo[0] > hi[0] || lo[1] > hi[1] || lo[2] > hi[2] {
        return false;
    }
    let best = (if fwd[0] > 0.0 { hi[0] } else { lo[0] }) * fwd[0]
        + (if fwd[1] > 0.0 { hi[1] } else { lo[1] }) * fwd[1]
        + (if fwd[2] > 0.0 { hi[2] } else { lo[2] }) * fwd[2]
        - (fwd[0] * eye[0] + fwd[1] * eye[1] + fwd[2] * eye[2]);
    best < 0.0
}

/// Batched per-active-tile roof-fade and fog-of-war reveal stepper (`TileBuild.TickFade`).
/// Fixes C# negative/NaN `dt` moving `TileReveal` backward or into NaN!
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn tile_fade_tick_batch(
    p: &TileFadeBatchParams,
    active: &[i32],
    tile_bmin: &[[f32; 3]],
    tile_bmax: &[[f32; 3]],
    tile_box_n: &[u8],
    box_lo: &[[f32; 3]],
    box_hi: &[[f32; 3]],
    tile_fogged: &[u8],
    tile_fade: &mut [f32],
    tile_fade_acc: &mut [f32],
    tile_reveal: &mut [f32],
) -> TileFadeBatchStats {
    let dt = if p.dt.is_finite() && p.dt > 0.0 { p.dt } else { 0.0 };
    let live = p.live != 0;
    let always = p.always != 0;
    let cull = p.cull != 0;
    let stride = if p.box_stride > 0 { p.box_stride as usize } else { 0 };
    let eye = [p.cam_x, p.cam_y, p.cam_z];
    let fwd = [p.fwd_x, p.fwd_y, p.fwd_z];
    let table_len = tile_bmin
        .len()
        .min(tile_bmax.len())
        .min(tile_box_n.len())
        .min(tile_fogged.len())
        .min(tile_fade.len())
        .min(tile_fade_acc.len())
        .min(tile_reveal.len());
    let boxes_len = box_lo.len().min(box_hi.len());

    let mut stats = TileFadeBatchStats::default();
    let mut k = 0usize;
    while k < active.len() {
        let ti = active[k];
        if ti >= 0 && (ti as usize) < table_len {
            let t = ti as usize;
            let nb = tile_box_n[t];
            let in_view = !cull || !tile_fade_box_behind(tile_bmin[t], tile_bmax[t], eye, fwd);
            if live && in_view {
                if nb > 0 {
                    stats.classified += 1;
                }
                let mut fading_out = always && nb > 0;
                if !always && nb > 0 && stride > 0 {
                    if let Some(base_at) = t.checked_mul(stride) {
                        let nb_u = (nb as usize).min(stride);
                        let mut f = 0usize;
                        while f < nb_u {
                            let bi = base_at + f;
                            if bi < boxes_len {
                                let lo = box_lo[bi];
                                let hi = box_hi[bi];
                                if !tile_fade_box_above_plane(lo[0], lo[1], hi[0], hi[1], p.nx, p.ny, p.d) {
                                    fading_out = true;
                                    break;
                                }
                            }
                            f += 1;
                        }
                    }
                }
                if fading_out {
                    stats.fading_out += 1;
                }
                let step = tile_fade_step(tile_fade[t], tile_fade_acc[t], fading_out, dt);
                tile_fade[t] = step.fade;
                tile_fade_acc[t] = step.acc;
            } else if !live && tile_fade[t] != 1.0 {
                tile_fade[t] = 1.0;
                tile_fade_acc[t] = 0.0;
            }

            let cur_rev = if tile_reveal[t].is_finite() {
                clamp_f32(tile_reveal[t], 0.0, 1.0)
            } else {
                1.0
            };
            let want = if tile_fogged[t] != 0 { 0.0 } else { 1.0 };
            if cur_rev != want && dt > 0.0 {
                let step = dt * 4.0;
                tile_reveal[t] = if want > cur_rev {
                    min_f32(want, cur_rev + step)
                } else {
                    max_f32(want, cur_rev - step)
                };
            } else {
                tile_reveal[t] = cur_rev;
            }

            if tile_fade[t] < 1.0 {
                stats.fading += 1;
            }
            if tile_reveal[t] < 1.0 {
                stats.veiled += 1;
            }
        }
        k += 1;
    }
    stats
}

/// Batched in-place horizontal row crop + 3x3 outline enhance + RGBA8 expansion (`TextFontBake.Pack`).
/// Eliminates hundreds of thousands of per-pixel P/Invoke calls during TTF font baking!
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn text_bake_crop_enhance_rgba(
    cov: &mut [u8],
    w: usize,
    h: usize,
    crop_w: usize,
    contrast: f32,
    out_bright: f32,
    out_opacity: f32,
    out_rgba: &mut [u8],
) -> bool {
    if !text_bake_crop_bounds_valid(w as i32, h as i32, crop_w as i32) {
        return false;
    }
    let src_total = match w.checked_mul(h) {
        Some(v) if v <= cov.len() => v,
        _ => return false,
    };
    let total = match crop_w.checked_mul(h) {
        Some(v) if v <= src_total => v,
        _ => return false,
    };
    let rgba_need = match total.checked_mul(4) {
        Some(v) if v <= out_rgba.len() => v,
        _ => return false,
    };
    let _ = rgba_need;

    if crop_w != w {
        let mut y = 0usize;
        while y < h {
            let dst = y * crop_w;
            let src = y * w;
            let mut x = 0usize;
            while x < crop_w {
                cov[dst + x] = cov[src + x];
                x += 1;
            }
            y += 1;
        }
    }
    let cropped = &cov[..total];
    let mut i = 0usize;
    while i < total {
        let ep = text_enhance_pixel(cropped, crop_w, i, contrast, out_bright, out_opacity);
        let o = i * 4;
        out_rgba[o] = ep.lum;
        out_rgba[o + 1] = ep.lum;
        out_rgba[o + 2] = ep.lum;
        out_rgba[o + 3] = ep.alpha;
        i += 1;
    }
    true
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn text_bake_scale_changed(baked_scale: f32, live_scale: f32) -> bool {
    if !baked_scale.is_finite() || !live_scale.is_finite() {
        return true;
    }
    abs_f32(baked_scale - live_scale) >= 0.09
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn text_bake_gui_scale(raw: f32) -> (f32, f32) {
    let s = if raw.is_finite() && raw >= 1.0 { raw } else { 1.0 };
    (s, 0.01 / s)
}

/// NaN/weight-clamped emitter channel blend/snap (`DbEmitterChannels.Write`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn emitter_ch_blend(
    cur: [f32; 4],
    target: [f32; 4],
    weight: f32,
    is_explosion: bool,
    ctl_type: i32,
) -> [f32; 4] {
    if !weight.is_finite() || weight <= 0.0 {
        return cur;
    }
    let snap = weight >= 1.0
        || (is_explosion && (ctl_type == CTL_EM_BIRTH_RATE || ctl_type == CTL_EM_DETONATE));
    if snap {
        target
    } else {
        let w = clamp_f32(weight, 0.0, 1.0);
        [
            cur[0] + (target[0] - cur[0]) * w,
            cur[1] + (target[1] - cur[1]) * w,
            cur[2] + (target[2] - cur[2]) * w,
            cur[3] + (target[3] - cur[3]) * w,
        ]
    }
}

/// World-view tripwire FNV-1a signature (`SeamDraw.SayWorldViews`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn seam_draw_world_views_sig(
    world_flags: &[u8],
    scene_vals: &[u32],
    cam_vals: &[u32],
    cam_has_rect: &[u8],
) -> SeamWorldViewSigOut {
    let n = world_flags
        .len()
        .min(scene_vals.len())
        .min(cam_vals.len())
        .min(cam_has_rect.len());
    let mut world_count: i32 = 0;
    let mut odd = false;
    let mut sig: u64 = 14_695_981_039_346_656_037u64;
    let mut k = 0usize;
    while k < n {
        if world_flags[k] != 0 {
            world_count += 1;
            if cam_has_rect[k] != 0 {
                odd = true;
            }
            sig = (sig ^ (cam_vals[k] as u64)).wrapping_mul(1_099_511_628_211u64);
            sig = (sig ^ (scene_vals[k] as u64)).wrapping_mul(1_099_511_628_211u64);
        }
        k += 1;
    }
    if world_count > 1 {
        odd = true;
    }
    if !odd {
        sig = 0;
    }
    SeamWorldViewSigOut {
        sig,
        world_count,
        odd: if odd { 1 } else { 0 },
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
    }
}

/// `[dbviews]` order FNV-1a signature (`SeamDraw.DrawViews`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn seam_draw_order_sig(scene_vals: &[u32], whys: &[u8]) -> u64 {
    let n = scene_vals.len().min(whys.len());
    let mut sig: u64 = 14_695_981_039_346_656_037u64;
    let mut k = 0usize;
    while k < n {
        sig = (sig ^ (scene_vals[k] as u64)).wrapping_mul(1_099_511_628_211u64);
        sig = (sig ^ (whys[k] as u64)).wrapping_mul(1_099_511_628_211u64);
        k += 1;
    }
    sig
}

// ===========================================================================
// 6. End-to-End Verus Proof Lemma
// ===========================================================================

#[cfg(verus_keep_ghost)]
verus! {
    /// Proves Air drift/pollen/noise bounds, TileBuild 16-bit bucket cap, TextFontBake atlas
    /// overflow-free sizing, and DbEmitterChannels 34-channel slot bounds.
    pub fn prove_air_and_db_tail_invariants(
        raw_due: i64,
        slot: i32,
        into_len: usize,
        w: i32,
        h: i32,
        ctl_type: i32,
        block: i32,
        block_count: i32,
    )
        requires
            1 <= w && w <= TEXT_BAKE_MAX_ATLAS_SIDE,
            1 <= h && h <= TEXT_BAKE_MAX_ATLAS_SIDE,
            0 <= block_count && block_count <= EMITTER_MAX_BLOCKS,
    {
        let sp = air_drift_spawn_budget(raw_due);
        assert(sp <= AIR_DRIFT_MAX_SPAWNS);
        let ns = air_drift_next_slot(slot);
        assert(0 <= ns && (ns as usize) < AIR_MAX_DRIFT);
        let pcap = air_pollen_pack_cap(into_len);
        assert(pcap <= AIR_MAX_POLLEN);

        let rgba_bytes = text_bake_atlas_bytes(w, h, 4);
        assert(rgba_bytes == (w as i64) * (h as i64) * 4i64 && rgba_bytes > 0);

        let ch = emitter_ch_of_type(ctl_type);
        if ch >= 0 {
            assert(ch < EMITTER_CHANNELS_COUNT);
            let off = emitter_ch_slot_offset(block, ch, block_count);
            assert(off == -1 || (0 <= off && off < block_count * EMITTER_CHANNELS_COUNT));
        }
    }
}
