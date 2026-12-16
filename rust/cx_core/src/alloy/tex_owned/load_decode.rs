//! Verus-verified `DdsReader`, `OwnedTextures.Upload`/`Mips`, `TexLoad`, and `RasterReader`
//! classification, routing, mip/block sizing, and buffer-bounds validation.
//!
//! Formally verifies:
//! - DDS format classification (`textureFormatTranslationTable`, `EngineUploads`, `GlFormat`,
//!   `ChannelsOf`, `BlockBytes`, admitted-mask checks)
//! - Overflow-free BCn level size, full mip-chain sum, `Prepare` allocation size, and `Beyond`
//!   copy-span bounds
//! - Overflow-free `EngineLevels` termination, raw atlas cell rectangle bounds (`cx + cw <= w`,
//!   `cy + ch <= h`), cutout mip-chain bounds, and solid upload buffer sizing
//! - `TexLoad` container-kind priority race, PNG tiebreak, map-icon reservation/fit, preview
//!   eligibility, read-window bounds, sweep cadence/expiry, and raster tag offset bounds
//! - `RasterReader` TGA/PLT decode span checks and forced-uncompressed DDS unpack validation

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

#[cfg(verus_keep_ghost)]
use super::residency::lemma_mul_bound_i64;
use super::residency::validate_grid_cell;
use super::types::{
    DDS_CONTAINER_LEGACY, DDS_CONTAINER_MS, DDS_FMT_BC1, DDS_FMT_BC2, DDS_FMT_BC3, DDS_FMT_BC4,
    DDS_FMT_BC4S, DDS_FMT_BC5, DDS_FMT_BC5S, DDS_FMT_BC6S, DDS_FMT_BC6U, DDS_FMT_BC7, DDS_FMT_NONE,
    DDS_UPLOAD_NO_OWN, DDS_UPLOAD_NOT_ADMITTED, DDS_UPLOAD_NOT_PROBED, DDS_UPLOAD_OK,
    DECLINE_ENGINE_TOO, DECLINE_NONE, DECLINE_OVERSIZE, DECLINE_REFUSED,
    FORCED_BAD_CONTAINER, FORCED_BAD_FORMAT, FORCED_BAD_SIZE, FORCED_BAD_STRIDE, FORCED_OK,
    GL_CLAMP_TO_EDGE, GL_LINEAR, GL_LINEAR_MIPMAP_LINEAR, GL_NEAREST, GL_NEAREST_MIPMAP_NEAREST,
    GL_REPEAT, MAX_LEVELS, MAX_TEX_SIDE, OwnedSamplerPod, RASTER_TAG_AT, RasterForcedCheckOut,
    TEXLOAD_KIND_BIF, TEXLOAD_KIND_ERF, TEXLOAD_MAP_MAX_STORED, TEXLOAD_MAX_AGE_DRIPS,
    TEXLOAD_MAX_BYTES, TEXLOAD_MAX_HELD_BYTES, TEXLOAD_PREVIEW_MIN_STORED, TEXLOAD_SWEEP_EVERY,
    TGA_RLE_MAX, TGA_TAG_TAIL, UploadCellCheckOut,
};
#[cfg(verus_keep_ghost)]
use super::types::ENGINE_FORMAT_TABLE_LEN;

// ===========================================================================
// 1. DDS Format Classification & Overflow-Free Mip/Block Sizing
// ===========================================================================

/// `textureFormatTranslationTable` @0x12f5080 (Windows RVA 0xD8AD70, identical).
/// Out-of-bounds or slot 17 returns `0`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        (fi < 0 || (fi as usize) >= ENGINE_FORMAT_TABLE_LEN || fi == 17) ==> r == 0,
        fi == 7 ==> r == 0x83F0,
        fi == 8 ==> r == 0x83F3,
        fi == 14 ==> r == 0x8DBB,
        fi == 15 ==> r == 0x8DBD,
))]
pub const fn dds_engine_format(fi: i32) -> u32 {
    match fi {
        0 => 0x1908,
        1 => 0x1907,
        2 => 0x8227,
        3 => 0x1903,
        4 => 0x80E1,
        5 => 0x8225,
        6 => 0x8226,
        7 => 0x83F0,
        8 => 0x83F3,
        9 => 0x8056,
        10 => 0x84F9,
        11 => 0x1902,
        12 => 0x9274,
        13 => 0x9278,
        14 => 0x8DBB,
        15 => 0x8DBD,
        16 => 0x8C3A,
        _ => 0,
    }
}

/// Whether the engine's own `CreateTexture` table covers `fmt` (`Bc1`, `Bc3`, `Bc4`, `Bc5`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (fmt == DDS_FMT_BC1 || fmt == DDS_FMT_BC3 || fmt == DDS_FMT_BC4 || fmt == DDS_FMT_BC5),
))]
pub const fn dds_engine_uploads(fmt: u8) -> bool {
    fmt == DDS_FMT_BC1 || fmt == DDS_FMT_BC3 || fmt == DDS_FMT_BC4 || fmt == DDS_FMT_BC5
}

/// Engine channel count reported for `fmt` (`0..=4`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        0 <= r <= 4,
        fmt == DDS_FMT_NONE ==> r == 0,
        (1 <= fmt && fmt <= DDS_FMT_BC7) ==> 1 <= r <= 4,
))]
pub const fn dds_channels_of(fmt: u8) -> i32 {
    match fmt {
        DDS_FMT_BC1 => 3,
        DDS_FMT_BC4 | DDS_FMT_BC4S => 1,
        DDS_FMT_BC5 | DDS_FMT_BC5S => 2,
        DDS_FMT_NONE => 0,
        DDS_FMT_BC2 | DDS_FMT_BC3 | DDS_FMT_BC6U | DDS_FMT_BC6S | DDS_FMT_BC7 => 4,
        _ => 0,
    }
}

/// BCn block byte size for an engine channel count: 8 for BC1/BC4 (ch 1 or 3), 16 otherwise.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == 8 || r == 16,
        (channels == 1 || channels == 3) ==> r == 8,
        (channels != 1 && channels != 3) ==> r == 16,
))]
pub const fn dds_block_bytes(channels: i32) -> i32 {
    if channels == 3 || channels == 1 { 8 } else { 16 }
}

/// GL internal format token for `fmt`, or `0` for unknown/`None`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        fmt == DDS_FMT_NONE ==> r == 0,
        (1 <= fmt && fmt <= DDS_FMT_BC7) ==> r != 0,
        fmt > DDS_FMT_BC7 ==> r == 0,
))]
pub const fn dds_gl_format(fmt: u8) -> u32 {
    match fmt {
        DDS_FMT_BC1 => 0x83F0,
        DDS_FMT_BC2 => 0x83F2,
        DDS_FMT_BC3 => 0x83F3,
        DDS_FMT_BC4 => 0x8DBB,
        DDS_FMT_BC4S => 0x8DBC,
        DDS_FMT_BC5 => 0x8DBD,
        DDS_FMT_BC5S => 0x8DBE,
        DDS_FMT_BC6S => 0x8E8E,
        DDS_FMT_BC6U => 0x8E8F,
        DDS_FMT_BC7 => 0x8E8C,
        _ => 0,
    }
}

/// Bitmask of Alloy-only DDS formats admitted under `textureCompressionBC`:
/// `Bc2 (2) | Bc4S (5) | Bc5S (7) | Bc6U (8) | Bc6S (9) | Bc7 (10)` = `0x07A4`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == 0x07A4,
))]
pub const fn dds_admitted_mask() -> i32 {
    4 + 32 + 128 + 256 + 512 + 1024
}

/// Check whether an Alloy-only DDS format `fmt` can be uploaded right now (`DdsReader.Uploadable`).
/// Returns `DDS_UPLOAD_OK` (0) or the specific refusal code (`1..=3`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <= DDS_UPLOAD_NOT_ADMITTED,
        !owns_uploads ==> r == DDS_UPLOAD_NO_OWN,
        owns_uploads && probed_mask < 0 ==> r == DDS_UPLOAD_NOT_PROBED,
        (owns_uploads && probed_mask >= 0 && fmt > DDS_FMT_BC7) ==> r == DDS_UPLOAD_NOT_ADMITTED,
))]
pub const fn dds_uploadable(fmt: u8, owns_uploads: bool, probed_mask: i32) -> u8 {
    if !owns_uploads {
        return DDS_UPLOAD_NO_OWN;
    }
    if probed_mask < 0 {
        return DDS_UPLOAD_NOT_PROBED;
    }
    if fmt > DDS_FMT_BC7 {
        return DDS_UPLOAD_NOT_ADMITTED;
    }
    let bit: i32 = 1i32 << (fmt as u32);
    if (probed_mask & bit) == 0 {
        DDS_UPLOAD_NOT_ADMITTED
    } else {
        DDS_UPLOAD_OK
    }
}

/// Overflow-free BCn mip-level byte size: `ceil(w/4) * ceil(h/4) * block_bytes(channels)`.
/// Returns `0` for invalid dimensions (`w <= 0 || h <= 0 || w > MAX_TEX_SIDE || h > MAX_TEX_SIDE`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        0 <= r <= 268_435_456,
        (w <= 0 || h <= 0 || w > MAX_TEX_SIDE || h > MAX_TEX_SIDE) ==> r == 0,
        (1 <= w <= MAX_TEX_SIDE && 1 <= h <= MAX_TEX_SIDE) ==> r >= 8,
))]
pub fn dds_level_size_checked(w: i32, h: i32, channels: i32) -> i64 {
    if w <= 0 || h <= 0 || w > MAX_TEX_SIDE || h > MAX_TEX_SIDE {
        return 0;
    }
    let bw: i64 = ((w as i64) + 3) / 4;
    let bh: i64 = ((h as i64) + 3) / 4;
    let blk: i64 = dds_block_bytes(channels) as i64;
    #[cfg(verus_keep_ghost)]
    proof! {
        lemma_mul_bound_i64(bw as int, bh as int, 4096, 4096);
    }
    let blocks: i64 = bw * bh;
    #[cfg(verus_keep_ghost)]
    proof! {
        lemma_mul_bound_i64(blocks as int, blk as int, 16_777_216, 16);
        assert(blocks * blk >= 8) by (nonlinear_arith)
            requires blocks >= 1, blk >= 8;
    }
    blocks * blk
}

/// Overflow-free byte sum of `levels` geometric BCn mip levels starting at `(w, h)`.
/// Returns `0` if inputs are out of range.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        0 <= r <= 4_294_967_296,
        (w <= 0 || h <= 0 || w > MAX_TEX_SIDE || h > MAX_TEX_SIDE || levels <= 0 || levels > MAX_LEVELS) ==> r == 0,
        (1 <= w <= MAX_TEX_SIDE && 1 <= h <= MAX_TEX_SIDE && 1 <= levels <= MAX_LEVELS) ==> r >= 8,
))]
pub fn dds_chain_bytes_checked(w: i32, h: i32, levels: i32, channels: i32) -> i64 {
    if w <= 0 || h <= 0 || w > MAX_TEX_SIDE || h > MAX_TEX_SIDE || levels <= 0 || levels > MAX_LEVELS
    {
        return 0;
    }
    let mut lw: i32 = w;
    let mut lh: i32 = h;
    let mut total: i64 = 0;
    let mut l: i32 = 0;
    while l < levels {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                0 <= l && l <= levels,
                levels <= MAX_LEVELS,
                1 <= lw && lw <= MAX_TEX_SIDE,
                1 <= lh && lh <= MAX_TEX_SIDE,
                0 <= total && total <= (l as i64) * 268_435_456,
                l > 0 ==> total >= 8,
            ]);
            verus_builtin::decreases(levels - l);
        });
        let sz = dds_level_size_checked(lw, lh, channels);
        total += sz;
        lw = if lw > 1 { lw / 2 } else { 1 };
        lh = if lh > 1 { lh / 2 } else { 1 };
        l += 1;
    }
    total
}

/// Validate `prefix_bytes + chain_bytes` for `DdsReader.Prepare` / `Reparse` native allocation.
/// Returns total allocation bytes in `(prefix_bytes, i32::MAX]`, or `0` on invalid/overflowing size.
///
/// Fixes C# `(int)info.ChainBytes` truncation bug on oversized/corrupt headers.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        0 <= r <= i32::MAX as i64,
        r > 0 ==> (
            prefix_bytes >= 0
            && chain_bytes > 0
            && r == (prefix_bytes as i64) + chain_bytes
            && chain_bytes <= i32::MAX as i64
        ),
))]
pub const fn dds_prepare_alloc_size(chain_bytes: i64, prefix_bytes: i32) -> i64 {
    if prefix_bytes < 0 || chain_bytes <= 0 {
        return 0;
    }
    let max_chain: i64 = (i32::MAX as i64) - (prefix_bytes as i64);
    if chain_bytes > max_chain {
        return 0;
    }
    (prefix_bytes as i64) + chain_bytes
}

/// Validate copy byte count for `DdsReader.Beyond` (both 2D padded chain and `ForUnpack` slice).
/// Returns exact payload byte count `n` (guaranteed `0 < n <= i32::MAX - prefix_bytes`, and when
/// `for_unpack` is true also guaranteed `data_offset + n <= raw_len`), or `0` if invalid.
///
/// Fixes C# `bytes.Slice(i.DataOffset, (int)n)` OOB crash and `5 * i.FaceStride + i.Level0` overflow.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(n =>
    ensures
        0 <= n <= i32::MAX as i64,
        n > 0 ==> (
            prefix_bytes >= 0
            && n + (prefix_bytes as i64) <= i32::MAX as i64
            && (!for_unpack || (data_offset >= 0 && (data_offset as i64) + n <= raw_len as i64))
        ),
))]
#[allow(clippy::too_many_arguments)]
pub const fn dds_beyond_copy_bytes(
    for_unpack: bool,
    faces: i32,
    chain_bytes: i64,
    face_stride: i64,
    level0: i32,
    data_offset: i32,
    raw_len: usize,
    prefix_bytes: i32,
) -> i64 {
    if prefix_bytes < 0 || data_offset < 0 || raw_len > (i32::MAX as usize) {
        return 0;
    }
    let max_n: i64 = (i32::MAX as i64) - (prefix_bytes as i64);
    let n: i64 = if !for_unpack {
        if chain_bytes <= 0 || chain_bytes > max_n {
            return 0;
        }
        chain_bytes
    } else if faces == 6 {
        if level0 <= 0 || face_stride < (level0 as i64) || face_stride > max_n / 6 {
            return 0;
        }
        let span = 5 * face_stride + (level0 as i64);
        if span <= 0 || span > max_n {
            return 0;
        }
        span
    } else if faces == 1 {
        if level0 <= 0 || (level0 as i64) > max_n {
            return 0;
        }
        level0 as i64
    } else {
        return 0;
    };
    if for_unpack && (data_offset as i64) + n > (raw_len as i64) {
        return 0;
    }
    n
}

// ===========================================================================
// 2. OwnedTextures.Upload & Mips Verification
// ===========================================================================

/// Compute engine sampler tokens (`GLRender::SetTextureParameters` @0x4ca180).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(s =>
    ensures
        s.aniso == if linear && mip { 1u8 } else { 0u8 },
        !mip ==> s.min == GL_NEAREST,
        mip && linear ==> s.min == GL_LINEAR_MIPMAP_LINEAR,
        mip && !linear ==> s.min == GL_NEAREST_MIPMAP_NEAREST,
        linear ==> s.mag == GL_LINEAR,
        !linear ==> s.mag == GL_NEAREST,
))]
pub const fn engine_sampler(clamp: i32, linear: bool, mip: bool) -> OwnedSamplerPod {
    OwnedSamplerPod {
        min: if mip {
            if linear {
                GL_LINEAR_MIPMAP_LINEAR
            } else {
                GL_NEAREST_MIPMAP_NEAREST
            }
        } else {
            GL_NEAREST
        },
        mag: if linear { GL_LINEAR } else { GL_NEAREST },
        wrap_s: if (clamp & 1) != 0 {
            GL_CLAMP_TO_EDGE
        } else {
            GL_REPEAT
        },
        wrap_t: if (clamp & 2) != 0 {
            GL_CLAMP_TO_EDGE
        } else {
            GL_REPEAT
        },
        wrap_r: if (clamp & 4) != 0 {
            GL_CLAMP_TO_EDGE
        } else {
            GL_REPEAT
        },
        aniso: if linear && mip { 1 } else { 0 },
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
    }
}

/// Mip levels down to 1x1 (`SetTextureMipmapLevelParameters` MAX_LEVEL + 1).
///
/// Fixes C# infinite loop on negative `w | h` (arithmetic right shift on `-1`).
/// Formally proven to terminate with `1 <= levels <= 31`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(n =>
    ensures
        1 <= n <= 31,
        (w <= 0 || h <= 0) ==> n == 1,
        (w == 1 && h == 1) ==> n == 1,
))]
pub fn engine_levels(w: i32, h: i32) -> i32 {
    if w <= 0 || h <= 0 {
        return 1;
    }
    let mut v: i32 = if w >= h { w } else { h };
    let mut n: i32 = 1;
    while v > 1 && n < 31 {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                1 <= v,
                1 <= n && n <= 31,
                (w == 1 && h == 1) ==> (v == 1 && n == 1),
            ]);
            verus_builtin::decreases(v);
        });
        v /= 2;
        n += 1;
    }
    n
}

/// Whether `bpp` is a supported uncompressed texel width (`1..=4`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (1 <= bpp && bpp <= 4),
))]
pub const fn raw_bpp_valid(bpp: i32) -> bool {
    bpp >= 1 && bpp <= 4
}

/// Validate an uncompressed atlas cell upload (`OwnedTextures.UploadRaw`).
/// Proves cell rectangle `(cx, cy, cw, ch)` lies strictly inside `[0, w) x [0, h)`, `cw <= max_tex`,
/// `ch <= max_tex`, and `1 <= levels <= 31`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
    ensures
        out.ok <= 1,
        out.ok == 1 ==> (
            out.decline == DECLINE_NONE
            && out.cw > 0 && out.ch > 0
            && out.cx >= 0 && out.cy >= 0
            && (out.cx as int) + (out.cw as int) <= (w as int)
            && (out.cy as int) + (out.ch as int) <= (h as int)
            && out.cw <= max_tex && out.ch <= max_tex
            && 1 <= out.levels && out.levels <= 31
        ),
))]
#[allow(clippy::too_many_arguments)]
pub fn validate_upload_raw_cell(
    w: i32,
    h: i32,
    nx: i32,
    ny: i32,
    cell: i32,
    bpp: i32,
    max_tex: i32,
    mip: bool,
) -> UploadCellCheckOut {
    if w <= 0 || h <= 0 {
        return UploadCellCheckOut {
            cw: 0, ch: 0, cx: 0, cy: 0, levels: 0, ok: 0, decline: DECLINE_ENGINE_TOO, _pad0: 0, _pad1: 0,
        };
    }
    if !raw_bpp_valid(bpp) || !validate_grid_cell(nx, ny, cell) {
        return UploadCellCheckOut {
            cw: 0, ch: 0, cx: 0, cy: 0, levels: 0, ok: 0, decline: DECLINE_REFUSED, _pad0: 0, _pad1: 0,
        };
    }
    let cw = ((w as u32) / (nx as u32)) as i32;
    let ch = ((h as u32) / (ny as u32)) as i32;
    if cw <= 0 || ch <= 0 {
        return UploadCellCheckOut {
            cw: 0, ch: 0, cx: 0, cy: 0, levels: 0, ok: 0, decline: DECLINE_REFUSED, _pad0: 0, _pad1: 0,
        };
    }
    if max_tex <= 0 || cw > max_tex || ch > max_tex {
        return UploadCellCheckOut {
            cw, ch, cx: 0, cy: 0, levels: 0, ok: 0, decline: DECLINE_OVERSIZE, _pad0: 0, _pad1: 0,
        };
    }
    let col = ((cell as u32) % (nx as u32)) as i32;
    let row = ((cell as u32) / (nx as u32)) as i32;
    #[cfg(verus_keep_ghost)]
    proof! {
        lemma_cell_in_bounds(w as int, h as int, nx as int, ny as int, cell as int, cw as int, ch as int, col as int, row as int);
    }
    let cx = col * cw;
    let cy = row * ch;
    let levels = if mip { engine_levels(cw, ch) } else { 1 };
    UploadCellCheckOut {
        cw,
        ch,
        cx,
        cy,
        levels,
        ok: 1,
        decline: DECLINE_NONE,
        _pad0: 0,
        _pad1: 0,
    }
}

/// Validate level-0 RGBA8 byte size for `OwnedTextures.MirrorRasterChain`.
/// Returns `w * h * 4` in `(0, level0_len]`, or `0` if invalid/overflowing.
///
/// Fixes C# unchecked `int top = w * h * 4` signed overflow.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(top =>
    ensures
        0 <= top <= i32::MAX as i64,
        top > 0 ==> (
            levels >= 2
            && 1 <= w <= MAX_TEX_SIDE
            && 1 <= h <= MAX_TEX_SIDE
            && top == (w as i64) * (h as i64) * 4
            && (top as usize) <= level0_len
            && chain_bytes > 0
            && chain_bytes <= i32::MAX as i64
        ),
))]
pub fn validate_raster_chain_bounds(
    w: i32,
    h: i32,
    levels: i32,
    level0_len: usize,
    chain_bytes: i64,
) -> i64 {
    if levels < 2 || w <= 0 || h <= 0 || w > MAX_TEX_SIDE || h > MAX_TEX_SIDE {
        return 0;
    }
    if chain_bytes <= 0 || chain_bytes > (i32::MAX as i64) {
        return 0;
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        lemma_mul_bound_i64(w as int, h as int, MAX_TEX_SIDE as int, MAX_TEX_SIDE as int);
    }
    let top: i64 = (w as i64) * (h as i64) * 4;
    if (top as usize) > level0_len {
        return 0;
    }
    top
}

/// Validate RGBA8 solid buffer byte size (`OwnedTextures.MirrorSolid`).
/// Returns `w * h * 4` in `(0, i32::MAX]`, or `0` if dimensions are invalid/oversize.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(bytes =>
    ensures
        bytes >= 0,
        bytes > 0 ==> (
            1 <= w <= MAX_TEX_SIDE
            && 1 <= h <= MAX_TEX_SIDE
            && w <= max_tex && h <= max_tex
            && (bytes as int) == (w as int) * (h as int) * 4
        ),
))]
pub fn validate_solid_bytes(w: i32, h: i32, max_tex: i32) -> i32 {
    if w <= 0 || h <= 0 || w > MAX_TEX_SIDE || h > MAX_TEX_SIDE || max_tex <= 0 || w > max_tex || h > max_tex {
        return 0;
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        lemma_mul_bound_i64(w as int, h as int, MAX_TEX_SIDE as int, MAX_TEX_SIDE as int);
    }
    let bytes: i64 = (w as i64) * (h as i64) * 4;
    bytes as i32
}

// ===========================================================================
// 3. TexLoad Priority Race, Map Budget, Read Window & Raster Tag Bounds
// ===========================================================================

/// Priority rank of a container kind (`CExoKeyTable.Kind`); smaller wins:
/// directory (2) > NWSync (5) > ERF/hak (3) > BIF (1).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        kind == 2 ==> r == 0,
        kind == 5 ==> r == 1,
        kind == 3 ==> r == 2,
        kind == 1 ==> r == 3,
        (kind != 2 && kind != 5 && kind != 3 && kind != 1) ==> r == i32::MAX,
))]
pub const fn texload_kind_rank(kind: i32) -> i32 {
    match kind {
        2 => 0,
        5 => 1,
        3 => 2,
        1 => 3,
        _ => i32::MAX,
    }
}

/// Format race verdict over the container kind each of `[KTX, DDS, 4PC, TGA]` was found in (`0` = absent).
/// Returns the winning index in `0..4`, or `-1` if none matched a known container kind.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        -1 <= r && r < 4,
))]
pub const fn texload_pick_format(k0: i32, k1: i32, k2: i32, k3: i32) -> i32 {
    let r0 = texload_kind_rank(k0);
    let r1 = texload_kind_rank(k1);
    let r2 = texload_kind_rank(k2);
    let r3 = texload_kind_rank(k3);
    let mut best_idx: i32 = -1;
    let mut best_rank: i32 = i32::MAX;
    if r0 < best_rank {
        best_rank = r0;
        best_idx = 0;
    }
    if r1 < best_rank {
        best_rank = r1;
        best_idx = 1;
    }
    if r2 < best_rank {
        best_rank = r2;
        best_idx = 2;
    }
    if r3 < best_rank {
        best_idx = 3;
    }
    best_idx
}

/// Whether a PNG key-table entry beats the current `TexLoad.Winner` entry (`OwnedTextures.SourceOf`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        win_rt == 0 ==> r,
))]
pub const fn texload_png_beats_winner(
    win_rt: u16,
    win_kind: i32,
    win_r2: u32,
    png_kind: i32,
    png_r2: u32,
) -> bool {
    if win_rt == 0 {
        return true;
    }
    let png_rank = texload_kind_rank(png_kind);
    let win_rank = texload_kind_rank(win_kind);
    png_rank < win_rank || (png_rank == win_rank && png_r2 > win_r2)
}

/// Reserve map-icon decode budget (`TexLoad.MapReservation`): `stored * 2 + 256` when `0 < stored <= 128 KiB`
/// and it fits within `budget`; else `0`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r >= 0,
        (stored <= 0 || stored > TEXLOAD_MAP_MAX_STORED) ==> r == 0,
        r > 0 ==> (r <= budget && r == stored * 2 + 256),
))]
pub const fn texload_map_reservation(stored: i32, budget: i32) -> i32 {
    if stored <= 0 || stored > TEXLOAD_MAP_MAX_STORED {
        return 0;
    }
    let bytes = stored * 2 + 256;
    if bytes <= budget { bytes } else { 0 }
}

/// Whether a parsed DDS fits inside a map-icon reservation limit (`TexLoad.MapFits` DDS branch).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        faces != 1 ==> !r,
        chain_bytes <= 0 ==> !r,
        r ==> (faces == 1 && chain_bytes > 0 && prefix_bytes >= 0 && chain_bytes + (prefix_bytes as i64) <= limit as i64),
))]
pub const fn texload_map_fits_dds(
    faces: i32,
    chain_bytes: i64,
    limit: i32,
    prefix_bytes: i32,
) -> bool {
    if faces != 1 || chain_bytes <= 0 || prefix_bytes < 0 || limit <= prefix_bytes {
        return false;
    }
    chain_bytes <= (limit as i64) - (prefix_bytes as i64)
}

/// Whether a parsed TGA fits inside a map-icon reservation limit (`TexLoad.MapFits` TGA branch).
/// Overflow-free via `i64`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        (w <= 0 || h <= 0 || px <= 0 || px > 4 || w > MAX_TEX_SIDE || h > MAX_TEX_SIDE) ==> !r,
        r ==> (
            1 <= w <= MAX_TEX_SIDE
            && 1 <= h <= MAX_TEX_SIDE
            && 1 <= px <= 4
            && (w as int) * (h as int) * (px as int) + (TGA_TAG_TAIL as int) <= (limit as int)
        ),
))]
pub fn texload_map_fits_tga(w: i32, h: i32, px: i32, limit: i32) -> bool {
    if w <= 0 || h <= 0 || px <= 0 || px > 4 || w > MAX_TEX_SIDE || h > MAX_TEX_SIDE {
        return false;
    }
    if (limit as i64) <= TGA_TAG_TAIL {
        return false;
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        lemma_mul_bound_i64(w as int, h as int, MAX_TEX_SIDE as int, MAX_TEX_SIDE as int);
    }
    let wh: i64 = (w as i64) * (h as i64);
    #[cfg(verus_keep_ghost)]
    proof! {
        lemma_mul_bound_i64(wh as int, px as int, 268_435_456, 4);
    }
    let bytes: i64 = wh * (px as i64);
    bytes <= (limit as i64) - TGA_TAG_TAIL
}

/// Whether a `TexLocation` is eligible for a ranged preview mip-tail read (`TexLoadRead.ReadPreview`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == ((kind == TEXLOAD_KIND_ERF || kind == TEXLOAD_KIND_BIF)
            && !compressed
            && stored_size >= TEXLOAD_PREVIEW_MIN_STORED
            && side > 0),
))]
pub const fn texload_preview_eligible(
    kind: u8,
    compressed: bool,
    stored_size: i32,
    side: i32,
) -> bool {
    (kind == TEXLOAD_KIND_ERF || kind == TEXLOAD_KIND_BIF)
        && !compressed
        && stored_size >= TEXLOAD_PREVIEW_MIN_STORED
        && side > 0
}

/// Validate a file read window `(offset, stored_size)` against `file_len` and `TEXLOAD_MAX_BYTES`.
/// Returns positive byte count `want` guaranteed `0 < want <= TEXLOAD_MAX_BYTES` and
/// `0 <= offset && offset + want <= file_len`, or `0` on out-of-range/invalid input.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(want =>
    ensures
        0 <= want <= TEXLOAD_MAX_BYTES,
        want > 0 ==> (
            0 <= offset
            && offset <= file_len - (want as i64)
        ),
))]
pub const fn texload_validate_read_window(file_len: i64, offset: i64, stored_size: i32) -> i32 {
    if file_len <= 0 || offset < 0 || offset > file_len {
        return 0;
    }
    let want: i64 = if stored_size >= 0 {
        stored_size as i64
    } else if file_len > (TEXLOAD_MAX_BYTES as i64) {
        (TEXLOAD_MAX_BYTES as i64) + 1
    } else {
        file_len
    };
    if want <= 0 || want > (TEXLOAD_MAX_BYTES as i64) {
        return 0;
    }
    if offset > file_len - want {
        return 0;
    }
    want as i32
}

/// Overflow-free tag byte offset (`w * h * bpp + RASTER_TAG_AT`) for `TexLoad.FreeRaster` / `TagRaster`.
/// Returns `-1` when `bpp == 2` (4PC) or dimensions/bpp would overflow `i32` past `TGA_TAG_TAIL`.
///
/// Fixes C# 32-bit `(int)bytes + 4 + 2` overflow crash inside `[UnmanagedCallersOnly]` `OnRelease`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(off =>
    ensures
        off >= -1,
        bpp == 2 ==> off == -1,
        (w <= 0 || h <= 0 || bpp <= 0 || bpp > 4) ==> off == -1,
        off >= 0 ==> (
            (off as i64) + 2 <= i32::MAX as i64
            && (off as int) == (w as int) * (h as int) * (bpp as int) + (RASTER_TAG_AT as int)
        ),
))]
pub fn texload_raster_tag_offset(w: i32, h: i32, bpp: i32) -> i32 {
    if w <= 0 || h <= 0 || bpp <= 0 || bpp == 2 || bpp > 4 || w > MAX_TEX_SIDE || h > MAX_TEX_SIDE {
        return -1;
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        lemma_mul_bound_i64(w as int, h as int, MAX_TEX_SIDE as int, MAX_TEX_SIDE as int);
    }
    let wh: i64 = (w as i64) * (h as i64);
    #[cfg(verus_keep_ghost)]
    proof! {
        lemma_mul_bound_i64(wh as int, bpp as int, 268_435_456, 4);
    }
    let px_bytes: i64 = wh * (bpp as i64);
    if px_bytes > (i32::MAX as i64) - TGA_TAG_TAIL {
        return -1;
    }
    (px_bytes + RASTER_TAG_AT) as i32
}

/// Overflow-free byte count of a published `TexLoad` entry.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r >= 0,
))]
pub const fn texload_publish_bytes(
    is_tga: bool,
    tga_bytes: i64,
    prefix_bytes: i32,
    chain_bytes: i64,
) -> i64 {
    if is_tga {
        if tga_bytes < 0 || tga_bytes > i64::MAX - TGA_TAG_TAIL {
            0
        } else {
            tga_bytes + TGA_TAG_TAIL
        }
    } else if prefix_bytes < 0 || chain_bytes < 0 || chain_bytes > i64::MAX - (prefix_bytes as i64) {
        0
    } else {
        (prefix_bytes as i64) + chain_bytes
    }
}

/// Whether `TexLoad.Sweep` should scan entries on this drip tick:
/// `0` = skip, `1` = periodic age sweep, `2` = over-budget immediate sweep.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(mode =>
    ensures
        mode <= 2,
        (held <= 0 || count <= 0) ==> mode == 0,
        (held >= TEXLOAD_MAX_HELD_BYTES && count > 0) ==> mode == 2,
))]
pub const fn texload_should_sweep(held: i64, count: i32, drip: i64) -> u8 {
    if held <= 0 || count <= 0 {
        return 0;
    }
    if held >= TEXLOAD_MAX_HELD_BYTES {
        2
    } else if drip >= 0 && drip % TEXLOAD_SWEEP_EVERY == 0 {
        1
    } else {
        0
    }
}

/// Whether a filed `TexLoad` entry is expired under `over_budget` or `MaxAgeDrips`.
/// Overflow-free across the entire `i64` range.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        over_budget ==> r,
        !over_budget && drip < entry_drip ==> !r,
))]
pub const fn texload_entry_expired(over_budget: bool, drip: i64, entry_drip: i64) -> bool {
    if over_budget {
        return true;
    }
    if drip < entry_drip {
        return false;
    }
    if entry_drip <= i64::MAX - TEXLOAD_MAX_AGE_DRIPS {
        drip >= entry_drip + TEXLOAD_MAX_AGE_DRIPS
    } else {
        false
    }
}

// ===========================================================================
// 4. RasterReader Decode & Forced-Uncompressed DDS Validation
// ===========================================================================

/// Overflow-free decoded byte count check for `RasterReader.DecodeTga` (`w * h * px <= dst_len`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(bytes =>
    ensures
        0 <= bytes <= i32::MAX as i64,
        bytes > 0 ==> (
            1 <= w <= MAX_TEX_SIDE
            && 1 <= h <= MAX_TEX_SIDE
            && 1 <= px <= 4
            && bytes == (w as i64) * (h as i64) * (px as i64)
            && (bytes as usize) <= dst_len
        ),
))]
pub fn raster_validate_tga_decode(w: i32, h: i32, px: i32, dst_len: usize) -> i64 {
    if w <= 0 || h <= 0 || px <= 0 || px > 4 || w > MAX_TEX_SIDE || h > MAX_TEX_SIDE {
        return 0;
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        lemma_mul_bound_i64(w as int, h as int, MAX_TEX_SIDE as int, MAX_TEX_SIDE as int);
    }
    let wh: i64 = (w as i64) * (h as i64);
    #[cfg(verus_keep_ghost)]
    proof! {
        lemma_mul_bound_i64(wh as int, px as int, 268_435_456, 4);
    }
    let bytes: i64 = wh * (px as i64);
    if (bytes as usize) > dst_len {
        return 0;
    }
    bytes
}

/// Bounds validation for `RasterReader.DecodePlt`: verifies `pairs_len >= 2 * dst_len`,
/// `rows_len <= 15`, and `palette_len` holds at least one row (`1024` bytes) when `dst_len > 0`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        ok ==> (
            dst_len <= (i32::MAX as usize) / 4
            && pairs_len >= dst_len * 2
            && rows_len <= 15
            && (dst_len == 0 || palette_len >= 1024)
        ),
))]
pub const fn raster_validate_plt_decode(
    pairs_len: usize,
    palette_len: usize,
    rows_len: usize,
    dst_len: usize,
) -> bool {
    if dst_len > (i32::MAX as usize) / 4 {
        return false;
    }
    if pairs_len < dst_len * 2 || rows_len > 15 {
        return false;
    }
    dst_len == 0 || palette_len >= 1024
}

/// Output bytes per unpacked pixel for BCn formats decoded by `RasterReader.Forced` (`Bc1`/`Bc2`/`Bc3`/`Bc7`).
/// Returns `0` for formats that `BcnDecode` does not unpack.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(px =>
    ensures
        px == 0 || px == 3 || px == 4,
        fmt == DDS_FMT_BC1 ==> px == 3,
        (fmt == DDS_FMT_BC2 || fmt == DDS_FMT_BC3 || fmt == DDS_FMT_BC7) ==> px == 4,
))]
pub const fn raster_bcn_unpack_px(fmt: u8) -> u8 {
    match fmt {
        DDS_FMT_BC1 => 3,
        DDS_FMT_BC2 | DDS_FMT_BC3 | DDS_FMT_BC7 => 4,
        _ => 0,
    }
}

/// Full overflow & buffer-span validation for `RasterReader.Forced.Unpack`.
///
/// Fixes C# bugs:
/// - Rejects `faces == 0` or `faces` other than `1` or `6`.
/// - Verifies `face_stride >= l0` and `5 * face_stride + level0_hdr <= i32::MAX` for cube DDS.
/// - Verifies `eng_sz >= l0` when unparsed (`!parsed`) so `BcnDecode.Unpack` never reads past engine's buffer.
/// - Proves `face_bytes`, `total_bytes`, `total_bytes + TGA_TAG_TAIL`, `level0_bytes`, and `src_span_bytes`
///   all fit cleanly in `i32` without overflow.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
    ensures
        out.ok <= 1,
        out.ok == 1 ==> (
            out.reason == FORCED_OK
            && (out.faces == 1 || out.faces == 6)
            && (out.px == 3 || out.px == 4)
            && out.face_bytes > 0
            && out.total_bytes > 0
            && (out.total_bytes as i64) + TGA_TAG_TAIL <= i32::MAX as i64
            && out.level0_bytes >= 8
            && out.src_span_bytes >= out.level0_bytes
        ),
))]
#[allow(clippy::too_many_arguments)]
pub fn raster_validate_forced_unpack(
    container: i32,
    fmt: u8,
    dw: i32,
    dh: i32,
    parsed: bool,
    cube: bool,
    parsed_faces: i32,
    face_stride: i64,
    level0_hdr: i32,
    eng_sz: i32,
) -> RasterForcedCheckOut {
    if container != DDS_CONTAINER_LEGACY && container != DDS_CONTAINER_MS {
        return RasterForcedCheckOut {
            face_bytes: 0, total_bytes: 0, level0_bytes: 0, src_span_bytes: 0,
            ok: 0, faces: 0, px: 0, reason: FORCED_BAD_CONTAINER,
        };
    }
    let px = raster_bcn_unpack_px(fmt);
    if px == 0 {
        return RasterForcedCheckOut {
            face_bytes: 0, total_bytes: 0, level0_bytes: 0, src_span_bytes: 0,
            ok: 0, faces: 0, px: 0, reason: FORCED_BAD_FORMAT,
        };
    }
    let faces: i32 = if parsed && cube { parsed_faces } else { 1 };
    if faces != 1 && faces != 6 {
        return RasterForcedCheckOut {
            face_bytes: 0, total_bytes: 0, level0_bytes: 0, src_span_bytes: 0,
            ok: 0, faces: 0, px, reason: FORCED_BAD_SIZE,
        };
    }
    if dw <= 0 || dh <= 0 || dw > MAX_TEX_SIDE || dh > MAX_TEX_SIDE {
        return RasterForcedCheckOut {
            face_bytes: 0, total_bytes: 0, level0_bytes: 0, src_span_bytes: 0,
            ok: 0, faces: faces as u8, px, reason: FORCED_BAD_SIZE,
        };
    }
    if faces == 6 && dw != dh {
        return RasterForcedCheckOut {
            face_bytes: 0, total_bytes: 0, level0_bytes: 0, src_span_bytes: 0,
            ok: 0, faces: faces as u8, px, reason: FORCED_BAD_SIZE,
        };
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        lemma_mul_bound_i64(dw as int, dh as int, MAX_TEX_SIDE as int, MAX_TEX_SIDE as int);
    }
    let wh: i64 = (dw as i64) * (dh as i64);
    #[cfg(verus_keep_ghost)]
    proof! {
        lemma_mul_bound_i64(wh as int, faces as int, 268_435_456, 6);
        lemma_mul_bound_i64(wh as int, px as int, 268_435_456, 4);
    }
    let texels_total: i64 = wh * (faces as i64);
    if texels_total > TGA_RLE_MAX / 4 {
        return RasterForcedCheckOut {
            face_bytes: 0, total_bytes: 0, level0_bytes: 0, src_span_bytes: 0,
            ok: 0, faces: faces as u8, px, reason: FORCED_BAD_SIZE,
        };
    }
    let face_bytes_64: i64 = wh * (px as i64);
    #[cfg(verus_keep_ghost)]
    proof! {
        lemma_mul_bound_i64(texels_total as int, px as int, (TGA_RLE_MAX / 4) as int, 4);
    }
    let total_bytes_64: i64 = texels_total * (px as i64);
    if face_bytes_64 <= 0
        || face_bytes_64 > (i32::MAX as i64)
        || total_bytes_64 <= 0
        || total_bytes_64 > (i32::MAX as i64) - TGA_TAG_TAIL
    {
        return RasterForcedCheckOut {
            face_bytes: 0, total_bytes: 0, level0_bytes: 0, src_span_bytes: 0,
            ok: 0, faces: faces as u8, px, reason: FORCED_BAD_SIZE,
        };
    }
    let ch = dds_channels_of(fmt);
    let l0 = dds_level_size_checked(dw, dh, ch);
    if l0 <= 0 || l0 > (i32::MAX as i64) {
        return RasterForcedCheckOut {
            face_bytes: 0, total_bytes: 0, level0_bytes: 0, src_span_bytes: 0,
            ok: 0, faces: faces as u8, px, reason: FORCED_BAD_SIZE,
        };
    }
    let src_span: i64 = if faces == 6 {
        if face_stride < l0 || (level0_hdr as i64) < l0 || face_stride > (i32::MAX as i64) / 6 {
            return RasterForcedCheckOut {
                face_bytes: 0, total_bytes: 0, level0_bytes: 0, src_span_bytes: 0,
                ok: 0, faces: faces as u8, px, reason: FORCED_BAD_STRIDE,
            };
        }
        let s = 5 * face_stride + (level0_hdr as i64);
        if s < l0 || s > (i32::MAX as i64) {
            return RasterForcedCheckOut {
                face_bytes: 0, total_bytes: 0, level0_bytes: 0, src_span_bytes: 0,
                ok: 0, faces: faces as u8, px, reason: FORCED_BAD_STRIDE,
            };
        }
        s
    } else {
        if !parsed && (eng_sz as i64) < l0 {
            return RasterForcedCheckOut {
                face_bytes: 0, total_bytes: 0, level0_bytes: 0, src_span_bytes: 0,
                ok: 0, faces: faces as u8, px, reason: FORCED_BAD_STRIDE,
            };
        }
        l0
    };
    RasterForcedCheckOut {
        face_bytes: face_bytes_64 as i32,
        total_bytes: total_bytes_64 as i32,
        level0_bytes: l0 as i32,
        src_span_bytes: src_span as i32,
        ok: 1,
        faces: faces as u8,
        px,
        reason: FORCED_OK,
    }
}

// ===========================================================================
// 5. Verus Proof Lemmas
// ===========================================================================

#[cfg(verus_keep_ghost)]
verus! {
    proof fn lemma_cell_in_bounds(
        w: int,
        h: int,
        nx: int,
        ny: int,
        cell: int,
        cw: int,
        ch: int,
        col: int,
        row: int,
    )
        requires
            w > 0 && h > 0,
            nx > 0 && ny > 0,
            0 <= cell && cell < nx * ny,
            cw == w / nx && cw > 0,
            ch == h / ny && ch > 0,
            col == cell % nx,
            row == cell / nx,
        ensures
            0 <= col * cw,
            col * cw + cw <= w,
            0 <= row * ch,
            row * ch + ch <= h,
    {
        assert(0 <= col && col < nx) by (nonlinear_arith)
            requires nx > 0, cell >= 0, col == cell % nx;
        assert(0 <= row && row < ny) by (nonlinear_arith)
            requires nx > 0, ny > 0, 0 <= cell < nx * ny, row == cell / nx;
        assert(nx * cw <= w) by (nonlinear_arith)
            requires w > 0, nx > 0, cw == w / nx;
        assert(ny * ch <= h) by (nonlinear_arith)
            requires h > 0, ny > 0, ch == h / ny;
        assert(0 <= col * cw && col * cw + cw <= nx * cw) by (nonlinear_arith)
            requires 0 <= col < nx, cw > 0;
        assert(0 <= row * ch && row * ch + ch <= ny * ch) by (nonlinear_arith)
            requires 0 <= row < ny, ch > 0;
    }
}
