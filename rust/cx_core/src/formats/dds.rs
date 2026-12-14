//! Pure DDS header parser and mip-chain layout/padding for Alloy.
//!
//! Mirrors `managed/Alloy/DdsReader.Parse.cs` and the non-downsample half of
//! `managed/Alloy/DdsReader.Chain.cs` byte-for-byte.
//! Verified in Verus for panic/OOB freedom, termination, and header/mip layout invariants.

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CONTAINER_LEGACY: i32 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CONTAINER_MS: i32 = 2;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LEGACY_HEADER: usize = 20;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MS_HEADER: usize = 128;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DX10_HEADER: usize = MS_HEADER + 20;

/// Largest side accepted (GL 4.6 minimum `MAX_TEXTURE_SIZE`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_SIDE: i32 = 16_384;
/// Deepest mip chain `MAX_SIDE` allows: 16384 down to 1 is 15 levels.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_LEVELS: usize = 15;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
const MS_HEIGHT: usize = 12;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
const MS_WIDTH: usize = 16;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
const MS_MIPS: usize = 28;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
const MS_FOURCC: usize = 84;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
const MS_CAPS2: usize = 112;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
const DX10_FORMAT: usize = 128;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
const DX10_DIM: usize = 132;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
const DX10_MISC: usize = 136;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
const DX10_ARRAY: usize = 140;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
const MAGIC_DDS: u32 = 0x2053_4444; // 'DDS '
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
const FOUR_DXT1: u32 = 0x3154_5844;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
const FOUR_DXT3: u32 = 0x3354_5844;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
const FOUR_DXT5: u32 = 0x3554_5844;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
const FOUR_ATI1: u32 = 0x3149_5441;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
const FOUR_ATI2: u32 = 0x3249_5441;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
const FOUR_BC4U: u32 = 0x5534_4342;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
const FOUR_BC4S: u32 = 0x5334_4342;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
const FOUR_BC5U: u32 = 0x5535_4342;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
const FOUR_BC5S: u32 = 0x5335_4342;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
const FOUR_DX10: u32 = 0x3031_5844;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
const CAPS2_CUBE: u32 = 0x200;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
const CAPS2_ALL_FACES: u32 = 0xFC00;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
const CAPS2_VOLUME: u32 = 0x0020_0000;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
const DIM_2D: u32 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
const MISC_CUBE: u32 = 0x4;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ERR_OK: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ERR_TOO_SHORT_HEADER: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ERR_TRUNCATED_MS: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ERR_VOLUME: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ERR_PARTIAL_CUBE: u8 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ERR_TRUNCATED_DX10: u8 = 5;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ERR_BAD_DXGI: u8 = 6;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ERR_BAD_DIM: u8 = 7;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ERR_ARRAY: u8 = 8;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ERR_BAD_FOURCC: u8 = 9;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ERR_BAD_LEGACY_CHANNELS: u8 = 10;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ERR_BAD_SIZE: u8 = 11;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ERR_NON_SQUARE_CUBE: u8 = 12;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ERR_TRUNCATED_LEVEL0: u8 = 13;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ERR_TRUNCATED_CUBE: u8 = 14;

/// Block-compressed formats recognised by Alloy.
#[repr(u8)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub enum DdsFmt {
    #[default]
    None = 0,
    Bc1 = 1,
    Bc2 = 2,
    Bc3 = 3,
    Bc4 = 4,
    Bc4S = 5,
    Bc5 = 6,
    Bc5S = 7,
    Bc6U = 8,
    Bc6S = 9,
    Bc7 = 10,
}

impl DdsFmt {
    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        ensures
            0 <= r <= 4,
            self != DdsFmt::None ==> 1 <= r <= 4,
    ))]
    pub const fn channels(self) -> i32 {
        match self {
            Self::Bc1 => 3,
            Self::Bc4 | Self::Bc4S => 1,
            Self::Bc5 | Self::Bc5S => 2,
            Self::None => 0,
            Self::Bc2 | Self::Bc3 | Self::Bc6U | Self::Bc6S | Self::Bc7 => 4,
        }
    }

    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        ensures
            r <= 10,
    ))]
    pub const fn code(self) -> u8 {
        match self {
            Self::None => 0,
            Self::Bc1 => 1,
            Self::Bc2 => 2,
            Self::Bc3 => 3,
            Self::Bc4 => 4,
            Self::Bc4S => 5,
            Self::Bc5 => 6,
            Self::Bc5S => 7,
            Self::Bc6U => 8,
            Self::Bc6S => 9,
            Self::Bc7 => 10,
        }
    }

    #[inline]
    #[cfg_attr(verus_keep_ghost, verifier::external_body)]
    pub const fn alpha_mean(self) -> f32 {
        match self {
            Self::Bc2 | Self::Bc3 | Self::Bc7 => 0.5,
            _ => 1.0,
        }
    }

    #[inline]
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub const fn from_fourcc(four: u32) -> Self {
        dds_fmt_from_fourcc(four)
    }

    #[inline]
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub const fn from_dxgi(dxgi: u32) -> (Self, bool) {
        dds_fmt_from_dxgi(dxgi)
    }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        true,
))]
const fn dds_fmt_from_fourcc(four: u32) -> DdsFmt {
    match four {
        FOUR_DXT1 => DdsFmt::Bc1,
        FOUR_DXT3 => DdsFmt::Bc2,
        FOUR_DXT5 => DdsFmt::Bc3,
        FOUR_ATI1 | FOUR_BC4U => DdsFmt::Bc4,
        FOUR_BC4S => DdsFmt::Bc4S,
        FOUR_ATI2 | FOUR_BC5U => DdsFmt::Bc5,
        FOUR_BC5S => DdsFmt::Bc5S,
        _ => DdsFmt::None,
    }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        true,
))]
const fn dds_fmt_from_dxgi(dxgi: u32) -> (DdsFmt, bool) {
    let srgb = dxgi == 72 || dxgi == 75 || dxgi == 78 || dxgi == 99;
    let fmt = match dxgi {
        71 | 72 => DdsFmt::Bc1,
        74 | 75 => DdsFmt::Bc2,
        77 | 78 => DdsFmt::Bc3,
        80 => DdsFmt::Bc4,
        81 => DdsFmt::Bc4S,
        83 => DdsFmt::Bc5,
        84 => DdsFmt::Bc5S,
        95 => DdsFmt::Bc6U,
        96 => DdsFmt::Bc6S,
        98 | 99 => DdsFmt::Bc7,
        _ => DdsFmt::None,
    };
    (fmt, srgb)
}

/// Structured refusal reason matching `DdsReader.Parse` diagnostics.
#[repr(u8)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub enum DdsErr {
    #[default]
    Ok = 0,
    TooShortHeader = 1,
    TruncatedMs = 2,
    Volume = 3,
    PartialCube = 4,
    TruncatedDx10 = 5,
    BadDxgi = 6,
    BadDim = 7,
    Array = 8,
    BadFourCc = 9,
    BadLegacyChannels = 10,
    BadSize = 11,
    NonSquareCube = 12,
    TruncatedLevel0 = 13,
    TruncatedCube = 14,
}

/// Parsed DDS header and measured mip-chain layout.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct DdsInfo {
    pub container: i32,
    pub w: i32,
    pub h: i32,
    pub channels: i32,
    pub level0: i32,
    pub alpha_mean: f32,
    pub data_offset: i32,
    pub levels: i32,
    pub present: i32,
    pub faces: i32,
    pub chain_bytes: i64,
    pub face_stride: i64,
    pub format: u8,
    pub engine_reads: u8,
    pub srgb: u8,
    pub err: u8,
    /// Auxiliary diagnostic value (caps2, dxgi, dim, array, fourcc, or needed bytes).
    pub err_detail: u64,
    /// Available payload bytes for truncation diagnostics.
    pub err_avail: i64,
}

/// Position in the output buffer after copying stored mip levels.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct CopyState {
    pub copied_levels: i32,
    pub last_w: i32,
    pub last_h: i32,
    pub last_off: i64,
    pub next_off: i64,
}

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExDdsFmt(DdsFmt);

    #[verifier::external_type_specification]
    pub struct ExDdsErr(DdsErr);

    #[verifier::external_type_specification]
    pub struct ExDdsInfo(DdsInfo);

    #[verifier::external_type_specification]
    pub struct ExCopyState(CopyState);

    pub open spec fn spec_block_bytes(channels: int) -> int {
        if channels == 3 || channels == 1 { 8 } else { 16 }
    }

    pub open spec fn spec_level_size(w: int, h: int, channels: int) -> int {
        let bw_raw = (w + 3) / 4;
        let bh_raw = (h + 3) / 4;
        let bw = if bw_raw < 1 { 1 } else { bw_raw };
        let bh = if bh_raw < 1 { 1 } else { bh_raw };
        bw * bh * spec_block_bytes(channels)
    }

    proof fn lemma_level_size_bounds(w: i32, h: i32, channels: i32)
        requires
            1 <= w <= MAX_SIDE,
            1 <= h <= MAX_SIDE,
        ensures
            8 <= spec_level_size(w as int, h as int, channels as int),
            spec_level_size(w as int, h as int, channels as int) <= 4096 * 4096 * 16,
    {
        let bw = ((w as int) + 3) / 4;
        let bh = ((h as int) + 3) / 4;
        assert(1 <= bw <= 4096);
        assert(1 <= bh <= 4096);
        assert(bw * bh <= 4096 * 4096) by (nonlinear_arith)
            requires 1 <= bw <= 4096, 1 <= bh <= 4096;
        assert(1 <= bw * bh) by (nonlinear_arith)
            requires 1 <= bw <= 4096, 1 <= bh <= 4096;
    }

    proof fn lemma_half_dim(v: i32)
        requires
            1 <= v <= MAX_SIDE,
        ensures
            1 <= (if (v >> 1i32) < 1 { 1i32 } else { v >> 1i32 }),
            (if (v >> 1i32) < 1 { 1i32 } else { v >> 1i32 }) <= MAX_SIDE,
    {
        assert((v >> 1i32) == v / 2) by (bit_vector)
            requires 1i32 <= v <= 16_384i32;
    }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == spec_block_bytes(channels as int),
        r == 8 || r == 16,
))]
pub const fn block_bytes(channels: i32) -> i32 {
    if channels == 3 || channels == 1 { 8 } else { 16 }
}

/// `CResDDS::GetCompressedSize`: ceil-to-block grid times the block size.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        w <= MAX_SIDE,
        h <= MAX_SIDE,
    ensures
        (1 <= w && 1 <= h) ==> (r as int == spec_level_size(w as int, h as int, channels as int)
            && 8u64 <= r && r <= 268_435_456u64),
        r % (spec_block_bytes(channels as int) as u64) == 0,
))]
pub const fn level_size_u64(w: i32, h: i32, channels: i32) -> u64 {
    let bw = ((w as i64) + 3) / 4;
    let bh = ((h as i64) + 3) / 4;
    let bw_u = (if bw < 1 { 1 } else { bw }) as u64;
    let bh_u = (if bh < 1 { 1 } else { bh }) as u64;
    let bb = block_bytes(channels) as u64;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(1u64 <= bw_u && bw_u <= 4096u64);
        assert(1u64 <= bh_u && bh_u <= 4096u64);
        assert(1 <= (bw_u as int) * (bh_u as int) && (bw_u as int) * (bh_u as int) <= 16_777_216) by (nonlinear_arith)
            requires 1 <= bw_u <= 4096, 1 <= bh_u <= 4096;
        assert(8 <= ((bw_u as int) * (bh_u as int)) * (bb as int) && ((bw_u as int) * (bh_u as int)) * (bb as int) <= 268_435_456) by (nonlinear_arith)
            requires bb == 8u64 || bb == 16u64, 1 <= (bw_u as int) * (bh_u as int) <= 16_777_216;
        assert((((bw_u as int) * (bh_u as int)) * (bb as int)) % (bb as int) == 0) by (nonlinear_arith)
            requires bb == 8u64 || bb == 16u64, 1 <= (bw_u as int) * (bh_u as int) <= 16_777_216;
    }
    (bw_u * bh_u) * bb
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        off + 4 <= b.len(),
    ensures
        true,
))]
fn read_u32_le_inbounds(b: &[u8], off: usize) -> u32 {
    let b0 = b[off] as u32;
    let b1 = b[off + 1] as u32;
    let b2 = b[off + 2] as u32;
    let b3 = b[off + 3] as u32;
    b0 | (b1 << 8) | (b2 << 16) | (b3 << 24)
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
fn f32_from_bits(bits: u32) -> f32 {
    f32::from_bits(bits)
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
fn empty_info() -> DdsInfo {
    DdsInfo {
        faces: 1,
        ..DdsInfo::default()
    }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == 0u8 || r == 1u8,
))]
fn bool_u8(v: bool) -> u8 {
    if v { 1 } else { 0 }
}

/// Parse header bytes `hdr` with total resource length `total_len`.
///
/// Split from [`parse_dds`] so Kani can symbolically verify all `total_len` values
/// with a 148-byte header buffer without allocating gigabytes of symbolic memory.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(info =>
    ensures
        info.err == ERR_OK ==> (
            1 <= info.w && info.w <= MAX_SIDE
            && 1 <= info.h && info.h <= MAX_SIDE
            && 1 <= info.levels && (info.levels as usize) <= MAX_LEVELS
            && 1 <= info.present && info.present <= info.levels
            && (info.faces == 1 || info.faces == 6)
            && (info.faces == 6 ==> info.w == info.h)
            && info.chain_bytes > 0
            && (info.data_offset == LEGACY_HEADER as i32
                || info.data_offset == MS_HEADER as i32
                || info.data_offset == DX10_HEADER as i32)
        ),
))]
pub fn parse_dds_with_len(hdr: &[u8], total_len: usize) -> DdsInfo {
    let mut info = empty_info();
    info.faces = 1;
    info.levels = 0;
    info.present = 0;
    info.err = ERR_OK;

    if total_len < LEGACY_HEADER || hdr.len() < LEGACY_HEADER {
        info.err = ERR_TOO_SHORT_HEADER;
        return info;
    }

    let first = read_u32_le_inbounds(hdr, 0);

    let mut stored: i32 = i32::MAX;
    if first == MAGIC_DDS {
        info.container = CONTAINER_MS;
        if total_len < MS_HEADER || hdr.len() < MS_HEADER {
            info.err = ERR_TRUNCATED_MS;
            return info;
        }
        let h = read_u32_le_inbounds(hdr, MS_HEIGHT) as i32;
        let w = read_u32_le_inbounds(hdr, MS_WIDTH) as i32;
        let four = read_u32_le_inbounds(hdr, MS_FOURCC);
        let caps2 = read_u32_le_inbounds(hdr, MS_CAPS2);
        let mips_raw = read_u32_le_inbounds(hdr, MS_MIPS) as i32;

        info.h = h;
        info.w = w;
        info.engine_reads = bool_u8(
            four == FOUR_DXT1 || four == FOUR_DXT5 || four == FOUR_ATI1 || four == FOUR_ATI2,
        );
        // DirectXTex rule (matches C# `Math.Max(1, (int)u32)` including signed wrap for >= 2^31).
        stored = if mips_raw < 1 { 1 } else { mips_raw };

        if (caps2 & CAPS2_VOLUME) != 0 {
            info.err = ERR_VOLUME;
            return info;
        }
        if (caps2 & CAPS2_CUBE) != 0 {
            if (caps2 & CAPS2_ALL_FACES) != CAPS2_ALL_FACES {
                info.err = ERR_PARTIAL_CUBE;
                info.err_detail = caps2 as u64;
                return info;
            }
            info.faces = 6;
        }

        info.data_offset = MS_HEADER as i32;
        let fmt = if four == FOUR_DX10 {
            if total_len < DX10_HEADER || hdr.len() < DX10_HEADER {
                info.err = ERR_TRUNCATED_DX10;
                return info;
            }
            let dxgi = read_u32_le_inbounds(hdr, DX10_FORMAT);
            let dim = read_u32_le_inbounds(hdr, DX10_DIM);
            let cube = (read_u32_le_inbounds(hdr, DX10_MISC) & MISC_CUBE) != 0;
            let array_raw = read_u32_le_inbounds(hdr, DX10_ARRAY);
            let array = if array_raw < 1 { 1 } else { array_raw };

            let (f, srgb) = dds_fmt_from_dxgi(dxgi);
            info.format = f.code();
            info.srgb = bool_u8(srgb);
            if f == DdsFmt::None {
                info.err = ERR_BAD_DXGI;
                info.err_detail = dxgi as u64;
                return info;
            }
            if dim != DIM_2D {
                info.err = ERR_BAD_DIM;
                info.err_detail = dim as u64;
                return info;
            }
            if array != 1 {
                info.err = ERR_ARRAY;
                info.err_detail = array as u64;
                return info;
            }
            info.faces = if cube { 6 } else { 1 };
            info.data_offset = DX10_HEADER as i32;
            f
        } else {
            let f = dds_fmt_from_fourcc(four);
            info.format = f.code();
            if f == DdsFmt::None {
                info.err = ERR_BAD_FOURCC;
                info.err_detail = four as u64;
                return info;
            }
            f
        };
        info.channels = fmt.channels();
        info.alpha_mean = fmt.alpha_mean();
    } else {
        info.container = CONTAINER_LEGACY;
        info.engine_reads = 1;
        info.w = first as i32;
        info.h = read_u32_le_inbounds(hdr, 4) as i32;
        info.channels = read_u32_le_inbounds(hdr, 8) as i32;
        if info.channels != 3 && info.channels != 4 {
            info.err = ERR_BAD_LEGACY_CHANNELS;
            return info;
        }
        info.format = if info.channels == 4 {
            DdsFmt::Bc3.code()
        } else {
            DdsFmt::Bc1.code()
        };
        info.data_offset = LEGACY_HEADER as i32;
        info.level0 = read_u32_le_inbounds(hdr, 12) as i32;
        info.alpha_mean = f32_from_bits(read_u32_le_inbounds(hdr, 16));
    }

    if info.w <= 0 || info.h <= 0 || info.w > MAX_SIDE || info.h > MAX_SIDE {
        info.engine_reads = 0;
        info.err = ERR_BAD_SIZE;
        return info;
    }
    if info.faces == 6 && info.w != info.h {
        info.engine_reads = 0;
        info.err = ERR_NON_SQUARE_CUBE;
        return info;
    }

    let l0_sz = level_size_u64(info.w, info.h, info.channels);
    if info.container == CONTAINER_MS {
        info.level0 = l0_sz as i32;
    }

    let data_off = info.data_offset as usize;
    let avail: u64 = if total_len >= data_off {
        (total_len - data_off) as u64
    } else {
        0u64
    };
    let mut off: u64 = 0;
    let mut face_stride: u64 = 0;
    let mut w = info.w;
    let mut h = info.h;

    let mut iter: usize = 0;
    while iter < MAX_LEVELS {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                iter <= MAX_LEVELS,
                info.levels == iter as i32,
                0 <= info.present && info.present <= info.levels,
                1 <= w && w <= MAX_SIDE,
                1 <= h && h <= MAX_SIDE,
                off <= (iter as u64) * 268_435_456u64,
                face_stride <= (iter as u64) * 268_435_456u64,
                iter > 0 ==> off >= 8u64,
                1 <= info.w && info.w <= MAX_SIDE,
                1 <= info.h && info.h <= MAX_SIDE,
                info.faces == 1 || info.faces == 6,
                info.faces == 6 ==> info.w == info.h,
                info.data_offset == LEGACY_HEADER as i32
                    || info.data_offset == MS_HEADER as i32
                    || info.data_offset == DX10_HEADER as i32,
            ]);
            verus_builtin::decreases(MAX_LEVELS - iter);
        });
        let sz = level_size_u64(w, h, info.channels);
        if info.levels < stored {
            face_stride = face_stride + sz;
        }
        let next_off = off + sz;
        if next_off <= avail && (info.faces == 1 || info.levels < stored) {
            info.present = info.present + 1;
        }
        off = next_off;
        info.levels = info.levels + 1;
        iter = iter + 1;
        if w == 1 && h == 1 {
            break;
        }
        #[cfg(verus_keep_ghost)]
        proof! {
            lemma_half_dim(w);
            lemma_half_dim(h);
        }
        w = if (w >> 1) < 1 { 1 } else { w >> 1 };
        h = if (h >> 1) < 1 { 1 } else { h >> 1 };
    }

    info.face_stride = face_stride as i64;
    info.chain_bytes = off as i64;

    if info.present == 0 {
        info.engine_reads = 0;
        info.err = ERR_TRUNCATED_LEVEL0;
        info.err_avail = avail as i64;
        info.err_detail = l0_sz;
        return info;
    }
    if info.faces == 6 {
        let need = face_stride * 5u64 + l0_sz;
        if avail < need {
            info.engine_reads = 0;
            info.err = ERR_TRUNCATED_CUBE;
            info.err_avail = avail as i64;
            info.err_detail = need;
            return info;
        }
    }

    info.err = ERR_OK;
    info
}

/// Parse a complete DDS resource slice.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(info =>
    ensures
        info.err == ERR_OK ==> (
            1 <= info.w && info.w <= MAX_SIDE
            && 1 <= info.h && info.h <= MAX_SIDE
            && 1 <= info.levels && (info.levels as usize) <= MAX_LEVELS
            && 1 <= info.present && info.present <= info.levels
            && (info.faces == 1 || info.faces == 6)
            && info.chain_bytes > 0
        ),
))]
pub fn parse_dds(raw: &[u8]) -> DdsInfo {
    parse_dds_with_len(raw, raw.len())
}

/// Copy the `info.present` mip levels from `raw` into `dst`.
///
/// Returns `None` if `info` is invalid or either buffer is too small.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.is_some() ==> (
            r.unwrap().copied_levels == info.present
            && 1 <= r.unwrap().last_w && r.unwrap().last_w <= MAX_SIDE
            && 1 <= r.unwrap().last_h && r.unwrap().last_h <= MAX_SIDE
            && 0 <= r.unwrap().last_off
            && r.unwrap().last_off < r.unwrap().next_off
            && (r.unwrap().next_off as usize) <= old(dst).len()
        ),
))]
pub fn copy_present(raw: &[u8], info: &DdsInfo, dst: &mut [u8]) -> Option<CopyState> {
    if info.err != ERR_OK
        || info.w <= 0
        || info.h <= 0
        || info.w > MAX_SIDE
        || info.h > MAX_SIDE
        || info.present <= 0
        || info.present > info.levels
        || (info.levels as usize) > MAX_LEVELS
        || info.data_offset < 0
    {
        return None;
    }
    let data_off = info.data_offset as usize;
    let mut off: usize = 0;
    let mut last_off: usize = 0;
    let mut last_w = info.w;
    let mut last_h = info.h;
    let mut w = info.w;
    let mut h = info.h;

    let mut lv: i32 = 0;
    while lv < info.present {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                0 <= lv && lv <= info.present,
                info.present <= info.levels,
                (info.levels as usize) <= MAX_LEVELS,
                1 <= w && w <= MAX_SIDE,
                1 <= h && h <= MAX_SIDE,
                1 <= last_w && last_w <= MAX_SIDE,
                1 <= last_h && last_h <= MAX_SIDE,
                dst.len() == old(dst).len(),
                off <= dst.len(),
                last_off <= off,
                lv > 0 ==> last_off < off,
                off <= (lv as usize) * 268_435_456usize,
            ]);
            verus_builtin::decreases(info.present - lv);
        });
        let sz_u64 = level_size_u64(w, h, info.channels);
        if sz_u64 > (usize::MAX as u64) {
            return None;
        }
        let sz = sz_u64 as usize;
        if data_off > raw.len() || off > raw.len() - data_off {
            return None;
        }
        let src_start = data_off + off;
        if sz > raw.len() - src_start || sz > dst.len() - off {
            return None;
        }
        let mut k: usize = 0;
        while k < sz {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    k <= sz,
                    src_start + sz <= raw.len(),
                    off + sz <= dst.len(),
                    dst.len() == old(dst).len(),
                ]);
                verus_builtin::decreases(sz - k);
            });
            dst[off + k] = raw[src_start + k];
            k = k + 1;
        }
        last_off = off;
        last_w = w;
        last_h = h;
        off = off + sz;
        lv = lv + 1;
        if lv < info.present {
            #[cfg(verus_keep_ghost)]
            proof! {
                lemma_half_dim(w);
                lemma_half_dim(h);
            }
            w = if (w >> 1) < 1 { 1 } else { w >> 1 };
            h = if (h >> 1) < 1 { 1 } else { h >> 1 };
        }
    }

    Some(CopyState {
        copied_levels: info.present,
        last_w,
        last_h,
        last_off: last_off as i64,
        next_off: off as i64,
    })
}

/// Fill the remaining missing mip levels (`state.copied_levels..info.levels`) by repeating the
/// first BCn block of the last present mip level.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        true,
))]
pub fn pad_repeat(info: &DdsInfo, state: &CopyState, dst: &mut [u8]) -> bool {
    if info.err != ERR_OK
        || info.levels < 0
        || (info.levels as usize) > MAX_LEVELS
        || state.copied_levels < 0
        || state.copied_levels > info.levels
        || state.last_w <= 0
        || state.last_h <= 0
        || state.last_w > MAX_SIDE
        || state.last_h > MAX_SIDE
        || state.last_off < 0
        || state.next_off < state.last_off
    {
        return false;
    }
    if state.copied_levels == info.levels {
        return true;
    }

    let bb = block_bytes(info.channels) as usize;
    if (state.last_off as u64) > (usize::MAX as u64) || (state.next_off as u64) > (usize::MAX as u64) {
        return false;
    }
    let last_off = state.last_off as usize;
    let mut off = state.next_off as usize;

    if last_off > dst.len() || bb > dst.len() - last_off {
        return false;
    }
    let last_end = last_off + bb;
    if last_end > off || off > dst.len() {
        return false;
    }

    let mut first_block = [0u8; 16];
    let mut b: usize = 0;
    while b < bb {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                b <= bb,
                bb == 8 || bb == 16,
                last_off + bb <= dst.len(),
            ]);
            verus_builtin::decreases(bb - b);
        });
        first_block[b] = dst[last_off + b];
        b = b + 1;
    }

    #[cfg(verus_keep_ghost)]
    proof! {
        lemma_half_dim(state.last_w);
        lemma_half_dim(state.last_h);
    }
    let mut w = if (state.last_w >> 1) < 1 { 1 } else { state.last_w >> 1 };
    let mut h = if (state.last_h >> 1) < 1 { 1 } else { state.last_h >> 1 };
    let mut lv = state.copied_levels;
    while lv < info.levels {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                0 <= lv && lv <= info.levels,
                (info.levels as usize) <= MAX_LEVELS,
                1 <= w && w <= MAX_SIDE,
                1 <= h && h <= MAX_SIDE,
                bb == 8 || bb == 16,
                bb == spec_block_bytes(info.channels as int) as usize,
                off <= dst.len(),
            ]);
            verus_builtin::decreases(info.levels - lv);
        });
        let sz_u64 = level_size_u64(w, h, info.channels);
        if sz_u64 > (usize::MAX as u64) {
            return false;
        }
        let sz = sz_u64 as usize;
        if sz > dst.len() - off {
            return false;
        }
        let end = off + sz;
        let mut pos = off;
        while pos <= end && bb <= end - pos {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    off <= pos && pos <= end,
                    end <= dst.len(),
                    bb == 8 || bb == 16,
                ]);
                verus_builtin::decreases(end - pos);
            });
            let mut j: usize = 0;
            while j < bb {
                #[cfg(verus_keep_ghost)]
                verus_builtin_macros::verus_proof_expr!({
                    verus_builtin::invariant([
                        j <= bb,
                        bb == 8 || bb == 16,
                        pos + bb <= end,
                        end <= dst.len(),
                    ]);
                    verus_builtin::decreases(bb - j);
                });
                dst[pos + j] = first_block[j];
                j = j + 1;
            }
            pos = pos + bb;
        }
        off = end;
        #[cfg(verus_keep_ghost)]
        proof! {
            lemma_half_dim(w);
            lemma_half_dim(h);
        }
        w = if (w >> 1) < 1 { 1 } else { w >> 1 };
        h = if (h >> 1) < 1 { 1 } else { h >> 1 };
        lv = lv + 1;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    fn write_u32(buf: &mut [u8], off: usize, v: u32) {
        buf[off..off + 4].copy_from_slice(&v.to_le_bytes());
    }

    #[test]
    fn legacy_8x8_dxt1_full_chain() {
        let mut leg = vec![0u8; LEGACY_HEADER + 56];
        write_u32(&mut leg, 0, 8);
        write_u32(&mut leg, 4, 8);
        write_u32(&mut leg, 8, 3);
        write_u32(&mut leg, 12, 32);
        write_u32(&mut leg, 16, 0.75f32.to_bits());
        let i = parse_dds(&leg);
        assert_eq!(i.err, DdsErr::Ok as u8);
        assert_eq!(i.container, CONTAINER_LEGACY);
        assert_eq!(i.w, 8);
        assert_eq!(i.h, 8);
        assert_eq!(i.levels, 4);
        assert_eq!(i.present, 4);
        assert_eq!(i.level0, 32);
        assert_eq!(i.chain_bytes, 56);
        assert_eq!(i.alpha_mean, 0.75);
        assert_eq!(i.data_offset, LEGACY_HEADER as i32);
        assert_eq!(i.engine_reads, 1);
    }

    #[test]
    fn ms_partial_chain_and_pad_repeat() {
        let mut ms = vec![0u8; MS_HEADER + 32];
        write_u32(&mut ms, 0, MAGIC_DDS);
        write_u32(&mut ms, MS_HEIGHT, 4);
        write_u32(&mut ms, MS_WIDTH, 8);
        write_u32(&mut ms, MS_FOURCC, FOUR_DXT5);
        for k in 0..32 {
            ms[MS_HEADER + k] = (k + 1) as u8;
        }
        let i = parse_dds(&ms);
        assert_eq!(i.err, DdsErr::Ok as u8);
        assert_eq!(i.levels, 4);
        assert_eq!(i.present, 1);
        assert_eq!(i.chain_bytes, 32 + 16 * 3);
        assert_eq!(i.alpha_mean, 0.5);

        let mut dst = vec![0u8; i.chain_bytes as usize];
        let st = copy_present(&ms, &i, &mut dst).expect("copy_present");
        assert_eq!(st.copied_levels, 1);
        assert_eq!(st.last_off, 0);
        assert_eq!(st.next_off, 32);
        assert!(pad_repeat(&i, &st, &mut dst));
        assert_eq!(&dst[0..32], &ms[MS_HEADER..MS_HEADER + 32]);
        assert_eq!(&dst[32..48], &ms[MS_HEADER..MS_HEADER + 16]);
        assert_eq!(&dst[48..64], &ms[MS_HEADER..MS_HEADER + 16]);
        assert_eq!(&dst[64..80], &ms[MS_HEADER..MS_HEADER + 16]);
    }

    #[test]
    fn edge_cases_and_signed_mips() {
        assert_eq!(parse_dds(&[]).err, DdsErr::TooShortHeader as u8);
        assert_eq!(parse_dds(&[0u8; 19]).err, DdsErr::TooShortHeader as u8);

        let mut ms = vec![0u8; MS_HEADER + 16];
        write_u32(&mut ms, 0, MAGIC_DDS);
        write_u32(&mut ms, MS_FOURCC, FOUR_DXT1);
        assert_eq!(parse_dds(&ms).err, DdsErr::BadSize as u8);
        write_u32(&mut ms, MS_WIDTH, 16_385);
        write_u32(&mut ms, MS_HEIGHT, 1);
        assert_eq!(parse_dds(&ms).err, DdsErr::BadSize as u8);

        write_u32(&mut ms, MS_WIDTH, 4);
        write_u32(&mut ms, MS_HEIGHT, 4);
        write_u32(&mut ms, MS_MIPS, 0x8000_0005);
        let i = parse_dds(&ms);
        assert_eq!(i.err, DdsErr::Ok as u8);
        assert_eq!(i.face_stride, 8);

        let mut dx = vec![0u8; DX10_HEADER + 16];
        write_u32(&mut dx, 0, MAGIC_DDS);
        write_u32(&mut dx, MS_WIDTH, 4);
        write_u32(&mut dx, MS_HEIGHT, 4);
        write_u32(&mut dx, MS_FOURCC, FOUR_DX10);
        write_u32(&mut dx, DX10_FORMAT, 70);
        write_u32(&mut dx, DX10_DIM, DIM_2D);
        write_u32(&mut dx, DX10_ARRAY, 1);
        let r = parse_dds(&dx);
        assert_eq!(r.err, DdsErr::BadDxgi as u8);
        assert_eq!(r.engine_reads, 0);
    }

    #[test]
    fn dx10_cube_and_partial_cube() {
        let mut cube = vec![0u8; DX10_HEADER + 6 * 7 * 16];
        write_u32(&mut cube, 0, MAGIC_DDS);
        write_u32(&mut cube, MS_WIDTH, 8);
        write_u32(&mut cube, MS_HEIGHT, 8);
        write_u32(&mut cube, MS_MIPS, 4);
        write_u32(&mut cube, MS_FOURCC, FOUR_DX10);
        write_u32(&mut cube, DX10_FORMAT, 99);
        write_u32(&mut cube, DX10_DIM, DIM_2D);
        write_u32(&mut cube, DX10_MISC, MISC_CUBE);
        write_u32(&mut cube, DX10_ARRAY, 1);
        let cu = parse_dds(&cube);
        assert_eq!(cu.err, DdsErr::Ok as u8);
        assert_eq!(cu.faces, 6);
        assert_eq!(cu.face_stride, 7 * 16);
        assert_eq!(cu.present, 4);
        assert_eq!(cu.srgb, 1);
        assert_eq!(cu.format, DdsFmt::Bc7 as u8);

        let short = parse_dds(&cube[..DX10_HEADER + 7 * 16]);
        assert_eq!(short.err, DdsErr::TruncatedCube as u8);
    }
}

#[cfg(kani)]
mod kani_proofs {
    use super::*;

    #[kani::proof]
    #[kani::unwind(16)]
    fn proof_dds_parse_all_headers() {
        let hdr: [u8; DX10_HEADER] = kani::any();
        let hdr_len: usize = kani::any();
        kani::assume(hdr_len <= DX10_HEADER);
        let total_len: usize = kani::any();
        kani::assume(total_len >= hdr_len);

        let info = parse_dds_with_len(&hdr[..hdr_len], total_len);
        if info.err == DdsErr::Ok as u8 {
            assert!(info.w >= 1 && info.w <= MAX_SIDE);
            assert!(info.h >= 1 && info.h <= MAX_SIDE);
            assert!(info.levels >= 1 && (info.levels as usize) <= MAX_LEVELS);
            assert!(info.present >= 1 && info.present <= info.levels);
            assert!(info.faces == 1 || info.faces == 6);
            assert!(info.chain_bytes > 0);
            assert!(info.data_offset == LEGACY_HEADER as i32
                || info.data_offset == MS_HEADER as i32
                || info.data_offset == DX10_HEADER as i32);
        }
    }

    #[kani::proof]
    #[kani::unwind(8)]
    fn proof_dds_copy_and_pad_in_bounds() {
        let w: i32 = kani::any();
        let h: i32 = kani::any();
        kani::assume((1..=4).contains(&w) && (1..=4).contains(&h));
        let channels: i32 = kani::any();
        kani::assume((1..=4).contains(&channels));
        let data_offset: usize = kani::any();
        kani::assume(data_offset <= 4);

        let mut levels = 0i32;
        let mut chain_bytes = 0u64;
        let mut cw = w;
        let mut ch = h;
        for _ in 0..3 {
            chain_bytes += level_size_u64(cw, ch, channels);
            levels += 1;
            if cw == 1 && ch == 1 {
                break;
            }
            cw = if (cw >> 1) < 1 { 1 } else { cw >> 1 };
            ch = if (ch >> 1) < 1 { 1 } else { ch >> 1 };
        }
        let present: i32 = kani::any();
        kani::assume(present >= 1 && present <= levels);

        let info = DdsInfo {
            container: CONTAINER_MS,
            w,
            h,
            channels,
            data_offset: data_offset as i32,
            levels,
            present,
            faces: 1,
            chain_bytes: chain_bytes as i64,
            err: DdsErr::Ok as u8,
            ..DdsInfo::default()
        };

        let raw = [0u8; 52];
        let mut dst = [0u8; 48];
        let dst_len = chain_bytes as usize;
        let st = copy_present(&raw[..data_offset + dst_len], &info, &mut dst[..dst_len]);
        assert!(st.is_some());
        let st = st.unwrap();
        assert!(pad_repeat(&info, &st, &mut dst[..dst_len]));
    }
}
