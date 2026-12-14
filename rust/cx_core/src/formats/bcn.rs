//! CPU BC1/BC2/BC3/BC7 block codecs, unified BCn coverage classification,
//! BC3 cutout mip-chain rewrite, and `TexScan` pure pixel/DXT scanning kernels.
//!
//! Mirrors `managed/Alloy/BcnDecode.cs`, `managed/Alloy/BcnEncode.cs`,
//! `managed/Alloy/Db/TexCoverage.cs` (`OfBcn`), `managed/Alloy/Db/MipChain.cs` (`Dds`),
//! and the pure pixel/block kernels of `managed/Alloy/TexScan.cs` bit-for-bit.

use crate::formats::dds::DdsFmt;
use crate::graphics::mip_chain::{self, HOLE_ALPHA, MAX_SIDE};
use crate::graphics::tex_coverage::{
    self, pack_stats, quantize_u8, COV_BLENDED, COV_CUTOUT, COV_OPAQUE, COV_UNKNOWN, CUTOUT_AT,
    GRADED_OPAQUE_AT, HOLE_AT, MAX_RASTER_BYTES, OPAQUE_AT, SOFT_DENOM,
};

/// Texels at or below `MATTE_ALPHA` (`0.2 * 255`) stay out of BC1 colour-endpoint fitting.
pub const MATTE_ALPHA: u8 = 51;

/// Alpha at or above this counts as opaque for `TexScan.Result.Graded`.
pub const SCAN_OPAQUE_ALPHA: u8 = 248;

/// Output of `scan_raw` / `scan_dxt` / `scan_bcn_decoded` (written via out-pointer across FFI).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ScanStats {
    pub holes: f32,
    pub graded: f32,
    pub mean_r: f32,
    pub mean_g: f32,
    pub mean_b: f32,
    pub mean_ok: u8,
    pub _pad: [u8; 3],
}

/// Formats `BcnDecode` decodes (`Bc1`, `Bc2`, `Bc3`, `Bc7`).
#[inline]
pub fn decodes(fmt: u8) -> bool {
    fmt == DdsFmt::Bc1 as u8
        || fmt == DdsFmt::Bc2 as u8
        || fmt == DdsFmt::Bc3 as u8
        || fmt == DdsFmt::Bc7 as u8
}

/// Decoded bytes per pixel: `3` (RGB) for BC1, `4` (RGBA) for BC2/BC3/BC7.
#[inline]
pub fn pixel_bytes(fmt: u8) -> usize {
    if fmt == DdsFmt::Bc1 as u8 { 3 } else { 4 }
}

/// Compressed block byte size for a decodable format (`8` for BC1, `16` for BC2/BC3/BC7).
#[inline]
fn block_bytes_dec(fmt: u8) -> u32 {
    if fmt == DdsFmt::Bc1 as u8 { 8 } else { 16 }
}

// ============================================================================
// BC1 / BC2 / BC3 / BC7 Decoder
// ============================================================================

#[inline]
fn expand5(v: u32) -> u8 {
    ((v << 3) | (v >> 2)) as u8
}

#[inline]
fn expand6(v: u32) -> u8 {
    ((v << 2) | (v >> 4)) as u8
}

#[inline]
fn expand565(c: u16) -> [u8; 3] {
    let v = c as u32;
    [expand5(v >> 11), expand6((v >> 5) & 63), expand5(v & 31)]
}

#[inline]
fn third(num: u32, e0: u8, e1: u8) -> u8 {
    ((num * (e0 as u32) + (3 - num) * (e1 as u32)) / 3) as u8
}

#[inline]
fn half(e0: u8, e1: u8) -> u8 {
    (((e0 as u32) + (e1 as u32)) / 2) as u8
}

/// Decode one BC1 (8 bytes), BC2 (16 bytes), or BC3 (16 bytes) block into 16 RGBA8 texels.
#[inline]
pub fn decode_s3tc_block(block: &[u8], fmt: u8, tile: &mut [[u8; 4]; 16]) {
    let is_bc1 = fmt == DdsFmt::Bc1 as u8;
    let c = if is_bc1 { &block[0..8] } else { &block[8..16] };
    let c0 = u16::from_le_bytes([c[0], c[1]]);
    let c1 = u16::from_le_bytes([c[2], c[3]]);
    let e0 = expand565(c0);
    let e1 = expand565(c1);
    let four = !is_bc1 || c0 > c1;
    let pal: [[u8; 3]; 4] = [
        e0,
        e1,
        if four {
            [third(2, e0[0], e1[0]), third(2, e0[1], e1[1]), third(2, e0[2], e1[2])]
        } else {
            [half(e0[0], e1[0]), half(e0[1], e1[1]), half(e0[2], e1[2])]
        },
        if four {
            [third(1, e0[0], e1[0]), third(1, e0[1], e1[1]), third(1, e0[2], e1[2])]
        } else {
            [0, 0, 0]
        },
    ];
    let idx = u32::from_le_bytes([c[4], c[5], c[6], c[7]]);
    let is_bc3 = fmt == DdsFmt::Bc3 as u8;
    let is_bc2 = fmt == DdsFmt::Bc2 as u8;
    let ramp = if is_bc3 {
        tex_coverage::bc3_alpha_ramp(block[0], block[1])
    } else {
        [0u8; 8]
    };
    let abits = if is_bc3 {
        tex_coverage::bc3_alpha_bits(block, 0)
    } else {
        0u64
    };
    let a4 = if is_bc2 {
        u64::from_le_bytes([
            block[0], block[1], block[2], block[3], block[4], block[5], block[6], block[7],
        ])
    } else {
        0u64
    };
    for (t, out) in tile.iter_mut().enumerate() {
        let p = pal[((idx >> (2 * t)) & 3) as usize];
        let a = if is_bc3 {
            tex_coverage::bc3_alpha_at(&ramp, abits, t)
        } else if is_bc2 {
            (((a4 >> (4 * t)) & 15) * 17) as u8
        } else {
            255u8
        };
        *out = [p[0], p[1], p[2], a];
    }
}

/// BC7 mode table: `[subsets, part_bits, rot_bits, isel_bit, c_bits, a_bits, ep_pbit, sh_pbit, idx_bits, idx2_bits]`.
const BC7_MODES: [[u8; 10]; 8] = [
    [3, 4, 0, 0, 4, 0, 1, 0, 3, 0],
    [2, 6, 0, 0, 6, 0, 0, 1, 3, 0],
    [3, 6, 0, 0, 5, 0, 0, 0, 2, 0],
    [2, 6, 0, 0, 7, 0, 1, 0, 2, 0],
    [1, 0, 2, 1, 5, 6, 0, 0, 2, 3],
    [1, 0, 2, 0, 7, 8, 0, 0, 2, 2],
    [1, 0, 0, 0, 7, 7, 1, 0, 4, 0],
    [2, 6, 0, 0, 5, 5, 1, 0, 2, 0],
];

const BC7_PART2: [u16; 64] = [
    0xCCCC, 0x8888, 0xEEEE, 0xECC8, 0xC880, 0xFEEC, 0xFEC8, 0xEC80,
    0xC800, 0xFFEC, 0xFE80, 0xE800, 0xFFE8, 0xFF00, 0xFFF0, 0xF000,
    0xF710, 0x008E, 0x7100, 0x08CE, 0x008C, 0x7310, 0x3100, 0x8CCE,
    0x088C, 0x3110, 0x6666, 0x366C, 0x17E8, 0x0FF0, 0x718E, 0x399C,
    0xAAAA, 0xF0F0, 0x5A5A, 0x33CC, 0x3C3C, 0x55AA, 0x9696, 0xA55A,
    0x73CE, 0x13C8, 0x324C, 0x3BDC, 0x6996, 0xC33C, 0x9966, 0x0660,
    0x0272, 0x04E4, 0x4E40, 0x2720, 0xC936, 0x936C, 0x39C6, 0x639C,
    0x9336, 0x9CC6, 0x817E, 0xE718, 0xCCF0, 0x0FCC, 0x7744, 0xEE22,
];

const BC7_PART3: [u32; 64] = [
    0xAA685050, 0x6A5A5040, 0x5A5A4200, 0x5450A0A8, 0xA5A50000, 0xA0A05050, 0x5555A0A0, 0x5A5A5050,
    0xAA550000, 0xAA555500, 0xAAAA5500, 0x90909090, 0x94949494, 0xA4A4A4A4, 0xA9A59450, 0x2A0A4250,
    0xA5945040, 0x0A425054, 0xA5A5A500, 0x55A0A0A0, 0xA8A85454, 0x6A6A4040, 0xA4A45000, 0x1A1A0500,
    0x0050A4A4, 0xAAA59090, 0x14696914, 0x69691400, 0xA08585A0, 0xAA821414, 0x50A4A450, 0x6A5A0200,
    0xA9A58000, 0x5090A0A8, 0xA8A09050, 0x24242424, 0x00AA5500, 0x24924924, 0x24499224, 0x50A50A50,
    0x500AA550, 0xAAAA4444, 0x66660000, 0xA5A0A5A0, 0x50A050A0, 0x69286928, 0x44AAAA44, 0x66666600,
    0xAA444444, 0x54A854A8, 0x95809580, 0x96969600, 0xA85454A8, 0x80959580, 0xAA141414, 0x96960000,
    0xAAAA1414, 0xA05050A0, 0xA0A5A5A0, 0x96000000, 0x40804080, 0xA9A8A9A8, 0xAAAAAA44, 0x2A4A5254,
];

const BC7_ANCHOR2: [u8; 64] = [
    15, 15, 15, 15, 15, 15, 15, 15, 15, 15, 15, 15, 15, 15, 15, 15,
    15, 2, 8, 2, 2, 8, 8, 15, 2, 8, 2, 2, 8, 8, 2, 2,
    15, 15, 6, 8, 2, 8, 15, 15, 2, 8, 2, 2, 2, 15, 15, 6,
    6, 2, 6, 8, 15, 15, 2, 2, 15, 15, 15, 15, 15, 2, 2, 15,
];

const BC7_ANCHOR3A: [u8; 64] = [
    3, 3, 15, 15, 8, 3, 15, 15, 8, 8, 6, 6, 6, 5, 3, 3,
    3, 3, 8, 15, 3, 3, 6, 10, 5, 8, 8, 6, 8, 5, 15, 15,
    8, 15, 3, 5, 6, 10, 8, 15, 15, 3, 15, 5, 15, 15, 15, 15,
    3, 15, 5, 5, 5, 8, 5, 10, 5, 10, 8, 13, 15, 12, 3, 3,
];

const BC7_ANCHOR3B: [u8; 64] = [
    15, 8, 8, 3, 15, 15, 3, 8, 15, 15, 15, 15, 15, 15, 15, 8,
    15, 8, 15, 3, 15, 8, 15, 8, 3, 15, 6, 10, 15, 15, 10, 8,
    15, 3, 15, 10, 10, 8, 9, 10, 6, 15, 8, 15, 3, 6, 6, 8,
    15, 3, 15, 15, 15, 15, 15, 15, 15, 15, 15, 15, 3, 15, 15, 8,
];

const BC7_WEIGHTS2: [u32; 4] = [0, 21, 43, 64];
const BC7_WEIGHTS3: [u32; 8] = [0, 9, 18, 27, 37, 46, 55, 64];
const BC7_WEIGHTS4: [u32; 16] = [0, 4, 9, 13, 17, 21, 26, 30, 34, 38, 43, 47, 51, 55, 60, 64];

#[inline]
fn bc7_weight(bits: u8, i: usize) -> u32 {
    match bits {
        2 => BC7_WEIGHTS2[i & 3],
        3 => BC7_WEIGHTS3[i & 7],
        _ => BC7_WEIGHTS4[i & 15],
    }
}

#[inline]
fn bc7_bits(v: u128, pos: &mut u32, n: u32) -> u32 {
    if n == 0 {
        return 0;
    }
    let mask = ((1u32 << n) - 1) as u128;
    let r = ((v >> *pos) & mask) as u32;
    *pos += n;
    r
}

#[inline]
fn bc7_subset(ns: usize, part: usize, t: usize) -> usize {
    if ns == 1 {
        0
    } else if ns == 2 {
        ((BC7_PART2[part] >> t) & 1) as usize
    } else {
        ((BC7_PART3[part] >> (2 * t)) & 3) as usize
    }
}

#[inline]
fn bc7_is_anchor(ns: usize, part: usize, t: usize) -> bool {
    t == 0
        || (ns == 2 && t == BC7_ANCHOR2[part] as usize)
        || (ns == 3 && (t == BC7_ANCHOR3A[part] as usize || t == BC7_ANCHOR3B[part] as usize))
}

#[inline]
fn bc7_widen(x: u32, bits: u32) -> u32 {
    (x << (8 - bits)) | (x >> (2 * bits - 8))
}

#[inline]
fn bc7_blend(e0: u32, e1: u32, w: u32) -> u8 {
    ((e0 * (64 - w) + e1 * w + 32) >> 6) as u8
}

/// Decode one 16-byte BC7 block into 16 RGBA8 texels per BPTC (GL 4.6 appendix C.2).
///
/// Reserved mode-8 blocks (`block[0] == 0`) decode to `[0, 0, 0, 0]`.
#[inline]
pub fn decode_bc7_block(block: &[u8; 16], tile: &mut [[u8; 4]; 16]) {
    let mode = block[0].trailing_zeros() as usize;
    if mode >= 8 {
        *tile = [[0u8; 4]; 16];
        return;
    }
    let v = u128::from_le_bytes(*block);
    let m = &BC7_MODES[mode];
    let ns = m[0] as usize;
    let cb = m[4] as u32;
    let ab = m[5] as u32;
    let ib = m[8];
    let ib2 = m[9];
    let mut pos = (mode + 1) as u32;
    let part = bc7_bits(v, &mut pos, m[1] as u32) as usize;
    let rot = bc7_bits(v, &mut pos, m[2] as u32);
    let isel = bc7_bits(v, &mut pos, m[3] as u32);

    let mut ep = [[0u32; 4]; 6];
    let ends = ns * 2;
    for e in 0..ends {
        ep[e][0] = bc7_bits(v, &mut pos, cb);
    }
    for e in 0..ends {
        ep[e][1] = bc7_bits(v, &mut pos, cb);
    }
    for e in 0..ends {
        ep[e][2] = bc7_bits(v, &mut pos, cb);
    }
    for e in 0..ends {
        ep[e][3] = if ab > 0 { bc7_bits(v, &mut pos, ab) } else { 255 };
    }

    let mut cbits = cb;
    let mut abits = ab;
    if m[6] != 0 || m[7] != 0 {
        let mut p = [0u32; 6];
        if m[6] != 0 {
            for e in 0..ends {
                p[e] = bc7_bits(v, &mut pos, 1);
            }
        } else {
            for sub in 0..ns {
                let pb = bc7_bits(v, &mut pos, 1);
                p[sub * 2] = pb;
                p[sub * 2 + 1] = pb;
            }
        }
        for e in 0..ends {
            ep[e][0] = (ep[e][0] << 1) | p[e];
            ep[e][1] = (ep[e][1] << 1) | p[e];
            ep[e][2] = (ep[e][2] << 1) | p[e];
            if ab > 0 {
                ep[e][3] = (ep[e][3] << 1) | p[e];
            }
        }
        cbits += 1;
        if ab > 0 {
            abits += 1;
        }
    }

    for e in 0..ends {
        ep[e][0] = bc7_widen(ep[e][0], cbits);
        ep[e][1] = bc7_widen(ep[e][1], cbits);
        ep[e][2] = bc7_widen(ep[e][2], cbits);
        if ab > 0 {
            ep[e][3] = bc7_widen(ep[e][3], abits);
        }
    }

    let mut i1 = [0u8; 16];
    let mut i2 = [0u8; 16];
    for t in 0..16 {
        let bits_n = if bc7_is_anchor(ns, part, t) { ib - 1 } else { ib };
        i1[t] = bc7_bits(v, &mut pos, bits_n as u32) as u8;
    }
    if ib2 > 0 {
        for t in 0..16 {
            let bits_n = if t == 0 { ib2 - 1 } else { ib2 };
            i2[t] = bc7_bits(v, &mut pos, bits_n as u32) as u8;
        }
    }

    for t in 0..16 {
        let s = bc7_subset(ns, part, t);
        let (cw, aw) = if ib2 == 0 {
            let w = bc7_weight(ib, i1[t] as usize);
            (w, w)
        } else if isel == 0 {
            (bc7_weight(ib, i1[t] as usize), bc7_weight(ib2, i2[t] as usize))
        } else {
            (bc7_weight(ib2, i2[t] as usize), bc7_weight(ib, i1[t] as usize))
        };
        let lo = ep[s * 2];
        let hi = ep[s * 2 + 1];
        let r = bc7_blend(lo[0], hi[0], cw);
        let g = bc7_blend(lo[1], hi[1], cw);
        let b = bc7_blend(lo[2], hi[2], cw);
        let a = bc7_blend(lo[3], hi[3], aw);
        tile[t] = match rot {
            1 => [a, g, b, r],
            2 => [r, a, b, g],
            3 => [r, g, a, b],
            _ => [r, g, b, a],
        };
    }
}

/// Unpack level 0 of a BC1/BC2/BC3/BC7 image (`w x h`) into `dst` (`3` bytes/px for BC1, `4` for rest).
///
/// Mirrors `BcnDecode.Unpack`. Returns `false` if format is unsupported or buffers are too small.
pub fn unpack(blocks: &[u8], w: u32, h: u32, fmt: u8, dst: &mut [u8]) -> bool {
    if !decodes(fmt) || w == 0 || h == 0 {
        return false;
    }
    let bbytes = block_bytes_dec(fmt);
    let need_src = match tex_coverage::bcn_level_size(w, h, bbytes) {
        Some(v) => v,
        None => return false,
    };
    let px = pixel_bytes(fmt);
    let need_dst = match (w as usize)
        .checked_mul(h as usize)
        .and_then(|n| n.checked_mul(px))
    {
        Some(v) => v,
        None => return false,
    };
    if blocks.len() < need_src || dst.len() < need_dst {
        return false;
    }
    let bw = ((w as usize) + 3) / 4;
    let bh = ((h as usize) + 3) / 4;
    let bsize = bbytes as usize;
    let is_bc7 = fmt == DdsFmt::Bc7 as u8;
    let w_us = w as usize;
    let h_us = h as usize;
    let mut tile = [[0u8; 4]; 16];

    for by in 0..bh {
        for bx in 0..bw {
            let boff = (by * bw + bx) * bsize;
            let b = &blocks[boff..boff + bsize];
            if is_bc7 {
                let arr: &[u8; 16] = b.try_into().unwrap();
                decode_bc7_block(arr, &mut tile);
            } else {
                decode_s3tc_block(b, fmt, &mut tile);
            }
            for t in 0..16 {
                let x = bx * 4 + (t & 3);
                let y = by * 4 + (t >> 2);
                if x >= w_us || y >= h_us {
                    continue;
                }
                let at = (y * w_us + x) * px;
                let c = tile[t];
                dst[at] = c[0];
                dst[at + 1] = c[1];
                dst[at + 2] = c[2];
                if px == 4 {
                    dst[at + 3] = c[3];
                }
            }
        }
    }
    true
}

// ============================================================================
// BC1 / BC3 / BC4 Encoder
// ============================================================================

#[inline]
fn to565(r: i32, g: i32, b: i32) -> u16 {
    (((r >> 3) << 11) | ((g >> 2) << 5) | (b >> 3)) as u16
}

/// Encode one 4x4 RGBA8 block into 8 bytes of BC1 (always 4-colour mode, matte alpha excluded).
#[inline]
pub fn encode_bc1_block(px: &[[u8; 4]; 16], dst: &mut [u8; 8]) {
    let mut r_min = 255i32;
    let mut g_min = 255i32;
    let mut b_min = 255i32;
    let mut r_max = 0i32;
    let mut g_max = 0i32;
    let mut b_max = 0i32;

    for pass in 0..2 {
        let mut seen = 0u32;
        for p in px {
            if pass == 0 && p[3] <= MATTE_ALPHA {
                continue;
            }
            seen += 1;
            let r = p[0] as i32;
            let g = p[1] as i32;
            let b = p[2] as i32;
            if r < r_min { r_min = r; }
            if r > r_max { r_max = r; }
            if g < g_min { g_min = g; }
            if g > g_max { g_max = g; }
            if b < b_min { b_min = b; }
            if b > b_max { b_max = b; }
        }
        if seen > 0 {
            break;
        }
    }

    let ir = (r_max - r_min) >> 4;
    let ig = (g_max - g_min) >> 4;
    let ib = (b_max - b_min) >> 4;
    r_min += ir;
    g_min += ig;
    b_min += ib;
    r_max -= ir;
    g_max -= ig;
    b_max -= ib;

    let mut c0 = to565(r_max, g_max, b_max);
    let mut c1 = to565(r_min, g_min, b_min);
    if c0 < c1 {
        core::mem::swap(&mut c0, &mut c1);
        core::mem::swap(&mut r_min, &mut r_max);
        core::mem::swap(&mut g_min, &mut g_max);
        core::mem::swap(&mut b_min, &mut b_max);
    }

    dst[0] = c0 as u8;
    dst[1] = (c0 >> 8) as u8;
    dst[2] = c1 as u8;
    dst[3] = (c1 >> 8) as u8;

    let mut idx = 0u32;
    if c0 != c1 {
        let dr = r_max - r_min;
        let dg = g_max - g_min;
        let db = b_max - b_min;
        let len = dr * dr + dg * dg + db * db;
        if len > 0 {
            for (i, p) in px.iter().enumerate() {
                let dot = (p[0] as i32 - r_min) * dr
                    + (p[1] as i32 - g_min) * dg
                    + (p[2] as i32 - b_min) * db;
                let t = ((dot * 3 + len / 2) / len).clamp(0, 3);
                let code: u32 = match t {
                    0 => 1,
                    1 => 3,
                    2 => 2,
                    _ => 0,
                };
                idx |= code << (i * 2);
            }
        }
    }
    dst[4] = idx as u8;
    dst[5] = (idx >> 8) as u8;
    dst[6] = (idx >> 16) as u8;
    dst[7] = (idx >> 24) as u8;
}

/// Encode one 4x4 RGBA8 block's alpha channel into 8 bytes of BC4 (8-value mode).
#[inline]
pub fn encode_bc4_block(px: &[[u8; 4]; 16], dst: &mut [u8; 8]) {
    let mut a_min = 255i32;
    let mut a_max = 0i32;
    for p in px {
        let a = p[3] as i32;
        if a < a_min { a_min = a; }
        if a > a_max { a_max = a; }
    }
    dst[0] = a_max as u8;
    dst[1] = a_min as u8;
    let mut idx = 0u64;
    if a_max != a_min {
        let d = a_max - a_min;
        for (i, p) in px.iter().enumerate() {
            let t = ((p[3] as i32 - a_min) * 7 + d / 2) / d;
            let code: u64 = if t == 0 {
                1
            } else if t == 7 {
                0
            } else {
                (8 - t) as u64
            };
            idx |= code << (i * 3);
        }
    }
    for b in 0..6 {
        dst[2 + b] = (idx >> (b * 8)) as u8;
    }
}

/// Encode one RGBA8 level (`w x h`) into BC1 (`bc3 == false`) or BC3 (`bc3 == true`).
///
/// Mirrors `BcnEncode.EncodeLevel`. Returns `false` if dimensions or buffer sizes are invalid.
pub fn encode_level(src: &[u8], w: u32, h: u32, bc3: bool, out: &mut [u8]) -> bool {
    if w == 0 || h == 0 {
        return false;
    }
    let need_src = match (w as usize)
        .checked_mul(h as usize)
        .and_then(|n| n.checked_mul(4))
    {
        Some(v) => v,
        None => return false,
    };
    let need_out = match tex_coverage::bcn_level_size(w, h, if bc3 { 16 } else { 8 }) {
        Some(v) => v,
        None => return false,
    };
    if src.len() < need_src || out.len() < need_out {
        return false;
    }
    let w_us = w as usize;
    let h_us = h as usize;
    let mut px = [[0u8; 4]; 16];
    let mut o = 0usize;
    let mut by = 0usize;
    while by < h_us {
        let mut bx = 0usize;
        while bx < w_us {
            for y in 0..4 {
                let sy = (by + y).min(h_us - 1);
                for x in 0..4 {
                    let sx = (bx + x).min(w_us - 1);
                    let at = (sy * w_us + sx) * 4;
                    px[y * 4 + x] = [src[at], src[at + 1], src[at + 2], src[at + 3]];
                }
            }
            if bc3 {
                let blk: &mut [u8; 8] = (&mut out[o..o + 8]).try_into().unwrap();
                encode_bc4_block(&px, blk);
                o += 8;
            }
            let blk: &mut [u8; 8] = (&mut out[o..o + 8]).try_into().unwrap();
            encode_bc1_block(&px, blk);
            o += 8;
            bx += 4;
        }
        by += 4;
    }
    true
}

/// Encode only the RGB (BC1) half of each 16-byte BC3 block in `out`, leaving the existing
/// 8-byte BC4 alpha block of every tile untouched (preserves authored DDS mipmap alpha).
fn encode_bc3_rgb_only(src: &[u8], w: u32, h: u32, out: &mut [u8]) -> bool {
    if w == 0 || h == 0 {
        return false;
    }
    let need_src = match (w as usize)
        .checked_mul(h as usize)
        .and_then(|n| n.checked_mul(4))
    {
        Some(v) => v,
        None => return false,
    };
    let need_out = match tex_coverage::bcn_level_size(w, h, 16) {
        Some(v) => v,
        None => return false,
    };
    if src.len() < need_src || out.len() < need_out {
        return false;
    }
    let w_us = w as usize;
    let h_us = h as usize;
    let mut px = [[0u8; 4]; 16];
    let mut o = 0usize;
    let mut by = 0usize;
    while by < h_us {
        let mut bx = 0usize;
        while bx < w_us {
            for y in 0..4 {
                let sy = (by + y).min(h_us - 1);
                for x in 0..4 {
                    let sx = (bx + x).min(w_us - 1);
                    let at = (sy * w_us + sx) * 4;
                    px[y * 4 + x] = [src[at], src[at + 1], src[at + 2], src[at + 3]];
                }
            }
            o += 8;
            let blk: &mut [u8; 8] = (&mut out[o..o + 8]).try_into().unwrap();
            encode_bc1_block(&px, blk);
            o += 8;
            bx += 4;
        }
        by += 4;
    }
    true
}

// ============================================================================
// Unified BCn Coverage Verdict (zero heap allocation for every format)
// ============================================================================

/// Streaming BC7 alpha coverage verdict (64-byte stack tile, zero heap allocation).
fn of_bc7(blocks: &[u8], w: u32, h: u32) -> u8 {
    if w == 0 || h == 0 {
        return COV_UNKNOWN;
    }
    let n = (w as u64) * (h as u64);
    if n > MAX_RASTER_BYTES / 4 {
        return COV_UNKNOWN;
    }
    let need = match tex_coverage::bcn_level_size(w, h, 16) {
        Some(v) => v,
        None => return COV_UNKNOWN,
    };
    if blocks.len() < need {
        return COV_UNKNOWN;
    }
    let bw = ((w as usize) + 3) / 4;
    let bh = ((h as usize) + 3) / 4;
    let limit = n / SOFT_DENOM;
    let w_us = w as usize;
    let h_us = h as usize;
    let mut any_out = false;
    let mut soft = 0u64;
    let mut tile = [[0u8; 4]; 16];

    for by in 0..bh {
        for bx in 0..bw {
            let off = (by * bw + bx) * 16;
            let arr: &[u8; 16] = blocks[off..off + 16].try_into().unwrap();
            decode_bc7_block(arr, &mut tile);
            for t in 0..16 {
                let x = bx * 4 + (t & 3);
                let y = by * 4 + (t >> 2);
                if x >= w_us || y >= h_us {
                    continue;
                }
                let a = tile[t][3];
                if a >= OPAQUE_AT {
                    continue;
                }
                if a > CUTOUT_AT {
                    soft += 1;
                    if soft > limit {
                        return COV_BLENDED;
                    }
                    continue;
                }
                any_out = true;
            }
        }
    }
    if any_out { COV_CUTOUT } else { COV_OPAQUE }
}

/// Unified BCn coverage verdict matching `TexCoverageOf.OfBcn` with zero heap allocation.
pub fn coverage_of_bcn(blocks: &[u8], w: u32, h: u32, fmt: u8) -> u8 {
    match fmt {
        x if x == DdsFmt::Bc1 as u8
            || x == DdsFmt::Bc4 as u8
            || x == DdsFmt::Bc4S as u8
            || x == DdsFmt::Bc5 as u8
            || x == DdsFmt::Bc5S as u8
            || x == DdsFmt::Bc6U as u8
            || x == DdsFmt::Bc6S as u8 =>
        {
            COV_OPAQUE
        }
        x if x == DdsFmt::Bc2 as u8 => tex_coverage::of_bc2(blocks, w, h),
        x if x == DdsFmt::Bc3 as u8 => tex_coverage::of_bc3(blocks, w, h),
        x if x == DdsFmt::Bc7 as u8 => of_bc7(blocks, w, h),
        _ => COV_UNKNOWN,
    }
}

/// Streaming BC7 alpha coverage verdict plus quantized hole and graded fractions.
fn of_bc7_stats(blocks: &[u8], w: u32, h: u32) -> u32 {
    if w == 0 || h == 0 {
        return pack_stats(COV_UNKNOWN, 0, 0);
    }
    let n = (w as u64) * (h as u64);
    if n > MAX_RASTER_BYTES / 4 {
        return pack_stats(COV_UNKNOWN, 0, 0);
    }
    let need = match tex_coverage::bcn_level_size(w, h, 16) {
        Some(v) => v,
        None => return pack_stats(COV_UNKNOWN, 0, 0),
    };
    if blocks.len() < need {
        return pack_stats(COV_UNKNOWN, 0, 0);
    }
    let bw = ((w as usize) + 3) / 4;
    let bh = ((h as usize) + 3) / 4;
    let limit = n / SOFT_DENOM;
    let w_us = w as usize;
    let h_us = h as usize;
    let mut any_out = false;
    let mut soft = 0u64;
    let mut holes = 0u64;
    let mut graded = 0u64;
    let mut tile = [[0u8; 4]; 16];

    for by in 0..bh {
        for bx in 0..bw {
            let off = (by * bw + bx) * 16;
            let arr: &[u8; 16] = blocks[off..off + 16].try_into().unwrap();
            decode_bc7_block(arr, &mut tile);
            for t in 0..16 {
                let x = bx * 4 + (t & 3);
                let y = by * 4 + (t >> 2);
                if x >= w_us || y >= h_us {
                    continue;
                }
                let a = tile[t][3];
                if a >= OPAQUE_AT {
                    // opaque
                } else if a > CUTOUT_AT {
                    soft += 1;
                } else {
                    any_out = true;
                }
                if a <= HOLE_AT {
                    holes += 1;
                } else if a < GRADED_OPAQUE_AT {
                    graded += 1;
                }
            }
        }
    }
    let verdict = if soft > limit {
        COV_BLENDED
    } else if any_out {
        COV_CUTOUT
    } else {
        COV_OPAQUE
    };
    pack_stats(verdict, quantize_u8(holes, n), quantize_u8(graded, n))
}

/// Packed BCn coverage verdict (`0..7`) plus quantized hole (`8..15`) and graded (`16..23`) fractions.
///
/// Formats without an alpha channel (`Bc1`, `Bc4*`, `Bc5*`, `Bc6*`) report `COV_OPAQUE` with 0 holes/graded.
pub fn coverage_stats_of_bcn(blocks: &[u8], w: u32, h: u32, fmt: u8) -> u32 {
    match fmt {
        x if x == DdsFmt::Bc1 as u8
            || x == DdsFmt::Bc4 as u8
            || x == DdsFmt::Bc4S as u8
            || x == DdsFmt::Bc5 as u8
            || x == DdsFmt::Bc5S as u8
            || x == DdsFmt::Bc6U as u8
            || x == DdsFmt::Bc6S as u8 =>
        {
            pack_stats(COV_OPAQUE, 0, 0)
        }
        x if x == DdsFmt::Bc2 as u8 => tex_coverage::of_bc2_stats(blocks, w, h),
        x if x == DdsFmt::Bc3 as u8 => tex_coverage::of_bc3_stats(blocks, w, h),
        x if x == DdsFmt::Bc7 as u8 => of_bc7_stats(blocks, w, h),
        _ => pack_stats(COV_UNKNOWN, 0, 0),
    }
}

// ============================================================================
// BC3 Cutout Mip Chain Rewrite (`MipChain.Dds`)
// ============================================================================

/// Fast zero-alloc check: does BC3 level 0 have any in-bounds texel with `A <= HOLE_ALPHA`?
fn bc3_has_holes(blocks: &[u8], w: u32, h: u32) -> bool {
    let bw = ((w as usize) + 3) / 4;
    let bh = ((h as usize) + 3) / 4;
    let w_us = w as usize;
    let h_us = h as usize;
    for by in 0..bh {
        for bx in 0..bw {
            let off = (by * bw + bx) * 16;
            let ramp = tex_coverage::bc3_alpha_ramp(blocks[off], blocks[off + 1]);
            let bits = tex_coverage::bc3_alpha_bits(blocks, off);
            for t in 0..16 {
                let x = bx * 4 + (t & 3);
                let y = by * 4 + (t >> 2);
                if x < w_us && y < h_us && tex_coverage::bc3_alpha_at(&ramp, bits, t) <= HOLE_ALPHA {
                    return true;
                }
            }
        }
    }
    false
}

/// Level-0 texels past which `rewrite_bc3_mips` leaves the stored mips alone: the decoded RGBA chain is
/// 4/3 x 4 bytes per texel, so 8192x8192 already needs ~358 MB of scratch; `MAX_SIDE` squared would be ~1.4 GB.
pub const REWRITE_MAX_TEXELS: u64 = 8192 * 8192;

/// Whether a `w` x `h` level 0 is small enough to decode for a mip rewrite.
fn rewrite_fits(w: u32, h: u32) -> bool {
    (w as u64) * (h as u64) <= REWRITE_MAX_TEXELS
}

/// Rewrite levels `1..levels` of a stored BC3 mip chain in place when level 0 has alpha holes.
///
/// Mirrors `MipChain.Dds` (`Fmt.Bc3`): level 0 blocks stay untouched; returns `false` if no holes
/// or invalid inputs, or past `REWRITE_MAX_TEXELS`.
/// - When level 0 has binary alpha or `force_coverage` is true (`.txi` `blending punchthrough`),
///   both RGB (alpha-weighted, hole-filled) and alpha (coverage-preserved) are rewritten.
/// - Otherwise (anti-aliased / graded alpha without `punchthrough`), only the RGB halves of
///   levels `1..levels` are rewritten for halo-free edges; stored BC3 alpha blocks stay untouched
///   so authored coverage-preserving DDS mipmaps are never overwritten with box-filtered alpha.
pub fn rewrite_bc3_mips_opts(
    chain: &mut [u8],
    w: u32,
    h: u32,
    levels: u32,
    force_coverage: bool,
) -> bool {
    if levels < 2 || w == 0 || h == 0 || w > MAX_SIDE || h > MAX_SIDE || !rewrite_fits(w, h) {
        return false;
    }
    // Validate total BC3 bytes required for `levels` before doing any work.
    let mut need_bc3: usize = 0;
    let mut cw = w;
    let mut ch = h;
    for _ in 0..levels {
        let sz = match tex_coverage::bcn_level_size(cw, ch, 16) {
            Some(v) => v,
            None => return false,
        };
        need_bc3 = match need_bc3.checked_add(sz) {
            Some(v) => v,
            None => return false,
        };
        cw = (cw >> 1).max(1);
        ch = (ch >> 1).max(1);
    }
    if chain.len() < need_bc3 {
        return false;
    }
    let lvl0_bc3 = tex_coverage::bcn_level_size(w, h, 16).unwrap();
    if !bc3_has_holes(&chain[..lvl0_bc3], w, h) {
        return false;
    }

    let total_rgba = mip_chain::chain_bytes(w, h, true) as usize;
    let top_rgba = (w as usize) * (h as usize) * 4;
    // A failed reservation leaves the stored mips as they are, rather than aborting the process.
    let mut work: alloc::vec::Vec<u8> = alloc::vec::Vec::new();
    if work.try_reserve_exact(total_rgba).is_err() {
        return false;
    }
    work.resize(total_rgba, 0);
    if !unpack(&chain[..lvl0_bc3], w, h, DdsFmt::Bc3 as u8, &mut work[..top_rgba]) {
        return false;
    }
    let mode = mip_chain::build_cutout_chain_inplace_mode(&mut work, w, h, force_coverage);
    if mode == 0 {
        return false;
    }
    let rewrite_alpha = mode == 2;

    let mut from = top_rgba;
    let mut to = lvl0_bc3;
    let mut lw = (w >> 1).max(1);
    let mut lh = (h >> 1).max(1);
    for _ in 1..levels {
        let bytes = (lw as usize) * (lh as usize) * 4;
        let size = tex_coverage::bcn_level_size(lw, lh, 16).unwrap();
        if from + bytes > work.len() || to + size > chain.len() {
            return false;
        }
        if rewrite_alpha {
            encode_level(&work[from..from + bytes], lw, lh, true, &mut chain[to..to + size]);
        } else {
            encode_bc3_rgb_only(&work[from..from + bytes], lw, lh, &mut chain[to..to + size]);
        }
        from += bytes;
        to += size;
        lw = (lw >> 1).max(1);
        lh = (lh >> 1).max(1);
    }
    true
}

/// Rewrite levels `1..levels` of a stored BC3 mip chain in place with default binary-alpha rules.
pub fn rewrite_bc3_mips(chain: &mut [u8], w: u32, h: u32, levels: u32) -> bool {
    rewrite_bc3_mips_opts(chain, w, h, levels, false)
}

// ============================================================================
// Pure `TexScan` Kernels
// ============================================================================

/// Widen RGB (`bpp == 3`) or copy RGBA (`bpp == 4`) into RGBA8 (`dst`).
///
/// Mirrors `TexScan.Widen`.
pub fn widen_to_rgba(src: &[u8], bpp: u32, dst: &mut [u8]) -> bool {
    let pixels = dst.len() / 4;
    match bpp {
        4 => {
            let bytes = pixels * 4;
            if src.len() < bytes {
                return false;
            }
            dst[..bytes].copy_from_slice(&src[..bytes]);
            true
        }
        3 => {
            let bytes = pixels * 3;
            if src.len() < bytes {
                return false;
            }
            for i in 0..pixels {
                let s = i * 3;
                let d = i * 4;
                dst[d] = src[s];
                dst[d + 1] = src[s + 1];
                dst[d + 2] = src[s + 2];
                dst[d + 3] = 255;
            }
            true
        }
        _ => false,
    }
}

/// Scan a raw raster sub-rect `(x0, y0, cw, ch)` with row `stride` and `bpp` (`1..=4`).
///
/// Mirrors `TexScan.ScanRaw` bit-for-bit.
pub fn scan_raw(
    px: &[u8],
    stride: usize,
    bpp: u32,
    x0: u32,
    y0: u32,
    cw: u32,
    ch: u32,
    cut: i32,
) -> ScanStats {
    if cw == 0 || ch == 0 || bpp == 0 || bpp > 4 {
        return ScanStats::default();
    }
    let bpp_us = bpp as usize;
    let cw_us = cw as usize;
    let ch_us = ch as usize;
    let x0_us = x0 as usize;
    let y0_us = y0 as usize;
    let last_row = match y0_us.checked_add(ch_us - 1) {
        Some(v) => v,
        None => return ScanStats::default(),
    };
    let last_end = match last_row
        .checked_mul(stride)
        .and_then(|r| r.checked_add((x0_us + cw_us).checked_mul(bpp_us)?))
    {
        Some(v) => v,
        None => return ScanStats::default(),
    };
    if last_end > px.len() {
        return ScanStats::default();
    }

    let mut dropped = 0u64;
    let mut graded = 0u64;
    if bpp == 4 {
        for y in 0..ch_us {
            let row_off = (y0_us + y) * stride + x0_us * 4;
            for x in 0..cw_us {
                let a = px[row_off + x * 4 + 3] as i32;
                if a < cut {
                    dropped += 1;
                } else if a < SCAN_OPAQUE_ALPHA as i32 {
                    graded += 1;
                }
            }
        }
    }

    let total_px = (cw as u64 * ch as u64) as f32;
    let mut stats = ScanStats {
        holes: dropped as f32 / total_px,
        graded: graded as f32 / total_px,
        ..ScanStats::default()
    };

    let step = (cw_us.max(ch_us) / 64).max(1);
    let mut rs = 0u64;
    let mut gs = 0u64;
    let mut bs = 0u64;
    let mut n = 0u64;
    let mut y = 0usize;
    while y < ch_us {
        let row_off = (y0_us + y) * stride;
        let mut x = 0usize;
        while x < cw_us {
            let off = row_off + (x0_us + x) * bpp_us;
            if bpp >= 3 {
                rs += px[off] as u64;
                gs += px[off + 1] as u64;
                bs += px[off + 2] as u64;
            } else {
                let v = px[off] as u64;
                rs += v;
                gs += v;
                bs += v;
            }
            n += 1;
            x += step;
        }
        y += step;
    }
    if n > 0 {
        let denom = 255.0f32 * (n as f32);
        stats.mean_r = rs as f32 / denom;
        stats.mean_g = gs as f32 / denom;
        stats.mean_b = bs as f32 / denom;
        stats.mean_ok = 1;
    }
    stats
}

/// Scan a DXT1 (`dxt5 == false`) or DXT5 (`dxt5 == true`) level 0 for holes, graded alpha, and endpoint mean.
///
/// Mirrors `TexScan.ScanDxt` bit-for-bit.
pub fn scan_dxt(data: &[u8], w: u32, h: u32, dxt5: bool, cut: i32) -> ScanStats {
    if w == 0 || h == 0 {
        return ScanStats::default();
    }
    let bbytes: u32 = if dxt5 { 16 } else { 8 };
    let need = match tex_coverage::bcn_level_size(w, h, bbytes) {
        Some(v) => v,
        None => return ScanStats::default(),
    };
    if data.len() < need {
        return ScanStats::default();
    }
    let bw = ((w as usize) + 3) / 4;
    let bh = ((h as usize) + 3) / 4;
    let bsize = bbytes as usize;
    let w_us = w as usize;
    let h_us = h as usize;
    let mut dropped = 0u64;
    let mut graded = 0u64;
    let mut rs = 0u64;
    let mut gs = 0u64;
    let mut bs = 0u64;

    for by in 0..bh {
        for bx in 0..bw {
            let off = (by * bw + bx) * bsize;
            let b = &data[off..off + bsize];
            let c = if dxt5 { &b[8..16] } else { b };
            let c0 = u16::from_le_bytes([c[0], c[1]]) as u32;
            let c1 = u16::from_le_bytes([c[2], c[3]]) as u32;
            let idx = u32::from_le_bytes([c[4], c[5], c[6], c[7]]);
            rs += expand5(c0 >> 11) as u64 + expand5(c1 >> 11) as u64;
            gs += expand6((c0 >> 5) & 63) as u64 + expand6((c1 >> 5) & 63) as u64;
            bs += expand5(c0 & 31) as u64 + expand5(c1 & 31) as u64;

            let ramp = if dxt5 {
                tex_coverage::bc3_alpha_ramp(b[0], b[1])
            } else {
                [0u8; 8]
            };
            let abits = if dxt5 {
                tex_coverage::bc3_alpha_bits(b, 0)
            } else {
                0u64
            };

            for t in 0..16 {
                let x = bx * 4 + (t & 3);
                let y = by * 4 + (t >> 2);
                if x >= w_us || y >= h_us {
                    continue;
                }
                let a: i32 = if dxt5 {
                    tex_coverage::bc3_alpha_at(&ramp, abits, t) as i32
                } else if c0 <= c1 && ((idx >> (2 * t)) & 3) == 3 {
                    0
                } else {
                    255
                };
                if a < cut {
                    dropped += 1;
                } else if a < SCAN_OPAQUE_ALPHA as i32 {
                    graded += 1;
                }
            }
        }
    }

    let blocks = (bw as u64) * (bh as u64);
    let total_px = (w as u64 * h as u64) as f32;
    let mut stats = ScanStats {
        holes: dropped as f32 / total_px,
        graded: graded as f32 / total_px,
        ..ScanStats::default()
    };
    if blocks > 0 {
        let denom = 510.0f32 * (blocks as f32);
        stats.mean_r = rs as f32 / denom;
        stats.mean_g = gs as f32 / denom;
        stats.mean_b = bs as f32 / denom;
        stats.mean_ok = 1;
    }
    stats
}

/// Streaming zero-alloc scan of a decodable BCn image (BC1/BC2/BC3/BC7), bit-exact with `Unpack` + `ScanRaw`.
pub fn scan_bcn_decoded(blocks: &[u8], w: u32, h: u32, fmt: u8, cut: i32) -> Option<ScanStats> {
    if !decodes(fmt) || w == 0 || h == 0 {
        return None;
    }
    let bbytes = block_bytes_dec(fmt);
    let need = tex_coverage::bcn_level_size(w, h, bbytes)?;
    if blocks.len() < need {
        return None;
    }
    let bw = ((w as usize) + 3) / 4;
    let bh = ((h as usize) + 3) / 4;
    let bsize = bbytes as usize;
    let is_bc7 = fmt == DdsFmt::Bc7 as u8;
    let has_alpha = pixel_bytes(fmt) == 4;
    let w_us = w as usize;
    let h_us = h as usize;
    let step = (w_us.max(h_us) / 64).max(1);

    let mut dropped = 0u64;
    let mut graded = 0u64;
    let mut rs = 0u64;
    let mut gs = 0u64;
    let mut bs = 0u64;
    let mut n = 0u64;
    let mut tile = [[0u8; 4]; 16];

    for by in 0..bh {
        for bx in 0..bw {
            let off = (by * bw + bx) * bsize;
            let b = &blocks[off..off + bsize];
            if is_bc7 {
                let arr: &[u8; 16] = b.try_into().unwrap();
                decode_bc7_block(arr, &mut tile);
            } else {
                decode_s3tc_block(b, fmt, &mut tile);
            }
            for t in 0..16 {
                let x = bx * 4 + (t & 3);
                let y = by * 4 + (t >> 2);
                if x >= w_us || y >= h_us {
                    continue;
                }
                let c = tile[t];
                if has_alpha {
                    let a = c[3] as i32;
                    if a < cut {
                        dropped += 1;
                    } else if a < SCAN_OPAQUE_ALPHA as i32 {
                        graded += 1;
                    }
                }
                if x % step == 0 && y % step == 0 {
                    rs += c[0] as u64;
                    gs += c[1] as u64;
                    bs += c[2] as u64;
                    n += 1;
                }
            }
        }
    }

    let total_px = (w as u64 * h as u64) as f32;
    let mut stats = ScanStats {
        holes: dropped as f32 / total_px,
        graded: graded as f32 / total_px,
        ..ScanStats::default()
    };
    if n > 0 {
        let denom = 255.0f32 * (n as f32);
        stats.mean_r = rs as f32 / denom;
        stats.mean_g = gs as f32 / denom;
        stats.mean_b = bs as f32 / denom;
        stats.mean_ok = 1;
    }
    Some(stats)
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    #[test]
    fn s3tc_and_bc7_unpack() {
        // BC1 3-colour mode (c0 = 0 <= c1 = 0xFFFF): texel 0 idx=1 (white), texel 1 idx=2 (grey 127)
        let mut rgb = [0u8; 6];
        assert!(unpack(&[0, 0, 0xFF, 0xFF, 0b1001, 0, 0, 0], 2, 1, DdsFmt::Bc1 as u8, &mut rgb));
        assert_eq!(rgb, [255, 255, 255, 127, 127, 127]);

        // BC3 alpha=0 on index 1, colour=white
        let mut rgba = [0u8; 4];
        assert!(unpack(
            &[255, 0, 1, 0, 0, 0, 0, 0, 0xFF, 0xFF, 0, 0, 0, 0, 0, 0],
            1,
            1,
            DdsFmt::Bc3 as u8,
            &mut rgba
        ));
        assert_eq!(rgba, [255, 255, 255, 0]);

        // BC2 nibble 7 -> 7 * 17 = 119
        assert!(unpack(
            &[7, 0, 0, 0, 0, 0, 0, 0, 0xFF, 0xFF, 0, 0, 0, 0, 0, 0],
            1,
            1,
            DdsFmt::Bc2 as u8,
            &mut rgba
        ));
        assert_eq!(rgba, [255, 255, 255, 119]);

        // BC7 reserved mode 8 (byte 0 == 0) -> transparent black
        let mut quad = [1u8; 64];
        assert!(unpack(&[0u8; 16], 4, 4, DdsFmt::Bc7 as u8, &mut quad));
        assert!(quad.iter().all(|&b| b == 0));

        // BC7 mode 6 (bit 6 set, 1 subset, 7+1 bit RGBA endpoints)
        let mut blk = [0u8; 16];
        blk[0] = 0x40; // mode 6
        // All zero endpoints & pbits -> black transparent
        let mut out = [99u8; 64];
        assert!(unpack(&blk, 4, 4, DdsFmt::Bc7 as u8, &mut out));
        assert!(out.iter().all(|&b| b == 0));
        assert_eq!(coverage_of_bcn(&blk, 4, 4, DdsFmt::Bc7 as u8), COV_CUTOUT);

        // Exercise all 8 BC7 modes (0..7) on arbitrary bit patterns for Miri/UB coverage
        for mode in 0u8..8u8 {
            let mut b = [0xA5u8; 16];
            b[0] = (1u8 << mode) | (0xFFu8.wrapping_shl(mode as u32 + 1) & 0xAA);
            let mut tile = [[0u8; 4]; 16];
            decode_bc7_block(&b, &mut tile);
        }
    }

    #[test]
    fn bc3_encode_decode_roundtrip_and_matte() {
        // Solid colour + solid alpha
        let mut src = vec![0u8; 64];
        for i in 0..16 {
            src[i * 4..i * 4 + 4].copy_from_slice(&[96, 160, 224, 200]);
        }
        let mut blk = [0u8; 16];
        assert!(encode_level(&src, 4, 4, true, &mut blk));
        let mut dec = [0u8; 64];
        assert!(unpack(&blk, 4, 4, DdsFmt::Bc3 as u8, &mut dec));
        for i in 0..16 {
            assert_eq!(dec[i * 4 + 3], 200);
            assert!((dec[i * 4] as i32 - 96).abs() <= 8);
            assert!((dec[i * 4 + 1] as i32 - 160).abs() <= 4);
            assert!((dec[i * 4 + 2] as i32 - 224).abs() <= 8);
        }

        // Matte alpha exclusion: half dark leaf (40, a=255), half white matte (255, a=0)
        for i in 0..16 {
            let leaf = i < 8;
            let v = if leaf { 40 } else { 255 };
            let a = if leaf { 255 } else { 0 };
            src[i * 4..i * 4 + 4].copy_from_slice(&[v, v, v, a]);
        }
        assert!(encode_level(&src, 4, 4, true, &mut blk));
        assert!(unpack(&blk, 4, 4, DdsFmt::Bc3 as u8, &mut dec));
        for i in 0..8 {
            assert!(dec[i * 4] < 80, "white matte leaked into leaf texel {i}: {}", dec[i * 4]);
        }
    }

    #[test]
    fn scan_bcn_matches_unpack_plus_scan_raw() {
        let mut src = vec![0u8; 10 * 6 * 4];
        for y in 0..6 {
            for x in 0..10 {
                let i = (y * 10 + x) * 4;
                src[i] = ((x * 25) & 255) as u8;
                src[i + 1] = ((y * 40) & 255) as u8;
                src[i + 2] = 120;
                src[i + 3] = if (x + y) % 3 == 0 { 0 } else { 255 };
            }
        }
        let sz = tex_coverage::bcn_level_size(10, 6, 16).unwrap();
        let mut bc3 = vec![0u8; sz];
        assert!(encode_level(&src, 10, 6, true, &mut bc3));

        let mut unpacked = vec![0u8; 10 * 6 * 4];
        assert!(unpack(&bc3, 10, 6, DdsFmt::Bc3 as u8, &mut unpacked));
        let expected = scan_raw(&unpacked, 10 * 4, 4, 0, 0, 10, 6, 51);
        let streamed = scan_bcn_decoded(&bc3, 10, 6, DdsFmt::Bc3 as u8, 51).unwrap();
        assert_eq!(expected, streamed);
    }

    #[test]
    fn rewrite_bc3_mips_refuses_huge_level0() {
        assert!(rewrite_fits(8192, 8192));
        assert!(rewrite_fits(16_384, 4096));
        assert!(!rewrite_fits(16_384, 16_384));
        assert!(!rewrite_fits(8193, 8192));
        // Refused before the chain is even looked at: no 1.4 GB scratch for a 16384^2 claim.
        let mut chain = vec![0u8; 64];
        assert!(!rewrite_bc3_mips(&mut chain, 16_384, 16_384, 15));
    }

    #[test]
    fn rewrite_bc3_mips_preserves_leaf_colour() {
        const SIDE: u32 = 16;
        let mut sheet = vec![0u8; (SIDE * SIDE * 4) as usize];
        for y in 0..SIDE {
            for x in 0..SIDE {
                let i = ((y * SIDE + x) * 4) as usize;
                if (x + y) % 3 == 0 {
                    sheet[i..i + 4].copy_from_slice(&[73, 51, 25, 255]);
                } else {
                    sheet[i..i + 4].copy_from_slice(&[166, 160, 130, 0]);
                }
            }
        }
        // Build stored BC3 chain (5 levels: 16, 8, 4, 2, 1)
        let mut total = 0usize;
        let mut w = SIDE;
        for _ in 0..5 {
            total += tex_coverage::bcn_level_size(w, w, 16).unwrap();
            w = (w >> 1).max(1);
        }
        let mut dds = vec![0u8; total];
        let lvl0 = tex_coverage::bcn_level_size(SIDE, SIDE, 16).unwrap();
        assert!(encode_level(&sheet, SIDE, SIDE, true, &mut dds[..lvl0]));
        assert!(rewrite_bc3_mips(&mut dds, SIDE, SIDE, 5));

        // Verify level 1 (8x8) kept texels did not pick up pale matte red (166)
        let lvl1 = tex_coverage::bcn_level_size(8, 8, 16).unwrap();
        let mut dec1 = vec![0u8; 8 * 8 * 4];
        assert!(unpack(&dds[lvl0..lvl0 + lvl1], 8, 8, DdsFmt::Bc3 as u8, &mut dec1));
        for i in 0..64 {
            if dec1[i * 4 + 3] > HOLE_ALPHA {
                assert!(dec1[i * 4] <= 83, "pale matte leaked into mip 1: red={}", dec1[i * 4]);
            }
        }
    }

    #[test]
    fn rewrite_bc3_mips_preserves_authored_soft_alpha_and_supports_punchthrough() {
        const SIDE: u32 = 16;
        // Sparse anti-aliased leaf cluster on one branch region: > 0.5% soft edges and ~15%
        // coverage so plain box mips drop well below HOLE_ALPHA while punchthrough preserves it.
        let mut sheet = vec![0u8; (SIDE * SIDE * 4) as usize];
        for y in 0..SIDE {
            for x in 0..SIDE {
                let i = ((y * SIDE + x) * 4) as usize;
                let a = if x < 10 && y < 10 && (x + y) % 3 == 0 {
                    255
                } else if x < 10 && y < 10 && (x + y) % 3 == 1 && (x % 2 == 0) {
                    140 // anti-aliased edge (> 0.5% of texels)
                } else {
                    0
                };
                if a > 0 {
                    sheet[i..i + 4].copy_from_slice(&[60, 120, 40, a]);
                } else {
                    sheet[i..i + 4].copy_from_slice(&[200, 200, 200, 0]);
                }
            }
        }
        let mut total = 0usize;
        let mut w = SIDE;
        for _ in 0..5 {
            total += tex_coverage::bcn_level_size(w, w, 16).unwrap();
            w = (w >> 1).max(1);
        }
        let lvl0 = tex_coverage::bcn_level_size(SIDE, SIDE, 16).unwrap();
        let lvl1 = tex_coverage::bcn_level_size(8, 8, 16).unwrap();

        // Build DDS with authored coverage-preserving alpha in mip 1 (explicitly boosted to 200).
        let mut authored_mip1 = vec![0u8; 8 * 8 * 4];
        for px in authored_mip1.chunks_exact_mut(4) {
            px.copy_from_slice(&[200, 200, 200, 200]);
        }
        let mut dds = vec![0u8; total];
        assert!(encode_level(&sheet, SIDE, SIDE, true, &mut dds[..lvl0]));
        assert!(encode_level(&authored_mip1, 8, 8, true, &mut dds[lvl0..lvl0 + lvl1]));
        let saved_alpha_blocks: alloc::vec::Vec<[u8; 8]> = dds[lvl0..lvl0 + lvl1]
            .chunks_exact(16)
            .map(|blk| blk[..8].try_into().unwrap())
            .collect();

        // Non-punchthrough soft-alpha DDS: RGB is rewritten halo-free, stored alpha blocks stay bit-identical.
        let mut dds_soft = dds.clone();
        assert!(rewrite_bc3_mips_opts(&mut dds_soft, SIDE, SIDE, 5, false));
        let after_alpha_blocks: alloc::vec::Vec<[u8; 8]> = dds_soft[lvl0..lvl0 + lvl1]
            .chunks_exact(16)
            .map(|blk| blk[..8].try_into().unwrap())
            .collect();
        assert_eq!(saved_alpha_blocks, after_alpha_blocks, "authored BC3 mip alpha was overwritten");
        let mut dec1 = vec![0u8; 8 * 8 * 4];
        assert!(unpack(&dds_soft[lvl0..lvl0 + lvl1], 8, 8, DdsFmt::Bc3 as u8, &mut dec1));
        assert!(dec1[0] <= 75, "RGB halo bleed was not rewritten for soft-alpha DDS: red={}", dec1[0]);

        // Explicit punchthrough (.txi `blending punchthrough`): forces coverage preservation across all mips.
        let mut dds_punch = dds;
        assert!(rewrite_bc3_mips_opts(&mut dds_punch, SIDE, SIDE, 5, true));
        let lvl2_off = lvl0 + lvl1;
        let lvl2 = tex_coverage::bcn_level_size(4, 4, 16).unwrap();
        let mut dec2 = vec![0u8; 4 * 4 * 4];
        assert!(unpack(&dds_punch[lvl2_off..lvl2_off + lvl2], 4, 4, DdsFmt::Bc3 as u8, &mut dec2));
        let kept2 = dec2.chunks_exact(4).filter(|p| p[3] > HOLE_ALPHA).count();
        assert!(kept2 > 0, "punchthrough BC3 mip 2 lost all leaf coverage");
    }

    #[test]
    fn bcn_stats_match_unpacked_raster_stats() {
        for fmt in [
            DdsFmt::Bc1 as u8,
            DdsFmt::Bc4 as u8,
            DdsFmt::Bc4S as u8,
            DdsFmt::Bc5 as u8,
            DdsFmt::Bc5S as u8,
            DdsFmt::Bc6U as u8,
            DdsFmt::Bc6S as u8,
        ] {
            assert_eq!(coverage_stats_of_bcn(&[], 4, 4, fmt), COV_OPAQUE as u32);
        }
        assert_eq!(coverage_stats_of_bcn(&[], 4, 4, 255), COV_UNKNOWN as u32);

        let mut bc7 = [0u8; 16];
        bc7[0] = 0x40; // mode 6 transparent black
        assert_eq!(
            coverage_stats_of_bcn(&bc7, 4, 4, DdsFmt::Bc7 as u8),
            pack_stats(COV_CUTOUT, 255, 0)
        );
        assert_eq!(coverage_stats_of_bcn(&[0u8; 4], 4, 4, DdsFmt::Bc7 as u8), COV_UNKNOWN as u32);

        // Compare streamed BC3/BC2 stats against unpack + of_raster_stats on non-multiple-of-4 dims.
        let mut src = vec![0u8; 9 * 5 * 4];
        for i in 0..45 {
            src[i * 4 + 3] = match i % 4 {
                0 => 0,
                1 => 140,
                _ => 255,
            };
        }
        let sz = tex_coverage::bcn_level_size(9, 5, 16).unwrap();
        let mut bc3 = vec![0u8; sz];
        assert!(encode_level(&src, 9, 5, true, &mut bc3));
        let mut dec = vec![0u8; 9 * 5 * 4];
        assert!(unpack(&bc3, 9, 5, DdsFmt::Bc3 as u8, &mut dec));
        assert_eq!(
            coverage_stats_of_bcn(&bc3, 9, 5, DdsFmt::Bc3 as u8),
            tex_coverage::of_raster_stats(&dec, 9, 5, 4)
        );

        let mut bc2 = vec![0xFFu8; sz];
        for blk in bc2.chunks_exact_mut(16) {
            blk[0] = 0x08; // texel 0 = 0x8 (136 graded), texel 1 = 0x0 (hole)
        }
        assert!(unpack(&bc2, 9, 5, DdsFmt::Bc2 as u8, &mut dec));
        assert_eq!(
            coverage_stats_of_bcn(&bc2, 9, 5, DdsFmt::Bc2 as u8),
            tex_coverage::of_raster_stats(&dec, 9, 5, 4)
        );
    }
}
