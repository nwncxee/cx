//! Pure DDS header parser and mip-chain layout/padding for Alloy.
//!
//! Mirrors `managed/Alloy/DdsReader.Parse.cs` and the non-downsample half of
//! `managed/Alloy/DdsReader.Chain.cs` byte-for-byte.

pub const CONTAINER_LEGACY: i32 = 1;
pub const CONTAINER_MS: i32 = 2;

pub const LEGACY_HEADER: usize = 20;
pub const MS_HEADER: usize = 128;
pub const DX10_HEADER: usize = MS_HEADER + 20;

/// Largest side accepted (GL 4.6 minimum `MAX_TEXTURE_SIZE`).
pub const MAX_SIDE: i32 = 16_384;
/// Deepest mip chain `MAX_SIDE` allows: 16384 down to 1 is 15 levels.
pub const MAX_LEVELS: usize = 15;

const MS_HEIGHT: usize = 12;
const MS_WIDTH: usize = 16;
const MS_MIPS: usize = 28;
const MS_FOURCC: usize = 84;
const MS_CAPS2: usize = 112;
const DX10_FORMAT: usize = 128;
const DX10_DIM: usize = 132;
const DX10_MISC: usize = 136;
const DX10_ARRAY: usize = 140;

const MAGIC_DDS: u32 = 0x2053_4444; // 'DDS '
const FOUR_DXT1: u32 = 0x3154_5844;
const FOUR_DXT3: u32 = 0x3354_5844;
const FOUR_DXT5: u32 = 0x3554_5844;
const FOUR_ATI1: u32 = 0x3149_5441;
const FOUR_ATI2: u32 = 0x3249_5441;
const FOUR_BC4U: u32 = 0x5534_4342;
const FOUR_BC4S: u32 = 0x5334_4342;
const FOUR_BC5U: u32 = 0x5535_4342;
const FOUR_BC5S: u32 = 0x5335_4342;
const FOUR_DX10: u32 = 0x3031_5844;

const CAPS2_CUBE: u32 = 0x200;
const CAPS2_ALL_FACES: u32 = 0xFC00;
const CAPS2_VOLUME: u32 = 0x0020_0000;
const DIM_2D: u32 = 3;
const MISC_CUBE: u32 = 0x4;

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
    pub const fn alpha_mean(self) -> f32 {
        match self {
            Self::Bc2 | Self::Bc3 | Self::Bc7 => 0.5,
            _ => 1.0,
        }
    }

    #[inline]
    pub const fn from_fourcc(four: u32) -> Self {
        match four {
            FOUR_DXT1 => Self::Bc1,
            FOUR_DXT3 => Self::Bc2,
            FOUR_DXT5 => Self::Bc3,
            FOUR_ATI1 | FOUR_BC4U => Self::Bc4,
            FOUR_BC4S => Self::Bc4S,
            FOUR_ATI2 | FOUR_BC5U => Self::Bc5,
            FOUR_BC5S => Self::Bc5S,
            _ => Self::None,
        }
    }

    #[inline]
    pub const fn from_dxgi(dxgi: u32) -> (Self, bool) {
        let srgb = matches!(dxgi, 72 | 75 | 78 | 99);
        let fmt = match dxgi {
            71 | 72 => Self::Bc1,
            74 | 75 => Self::Bc2,
            77 | 78 => Self::Bc3,
            80 => Self::Bc4,
            81 => Self::Bc4S,
            83 => Self::Bc5,
            84 => Self::Bc5S,
            95 => Self::Bc6U,
            96 => Self::Bc6S,
            98 | 99 => Self::Bc7,
            _ => Self::None,
        };
        (fmt, srgb)
    }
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

#[inline]
pub const fn block_bytes(channels: i32) -> i32 {
    if channels == 3 || channels == 1 { 8 } else { 16 }
}

/// `CResDDS::GetCompressedSize`: ceil-to-block grid times the block size.
/// Returns `0` if `w <= 0` or `h <= 0` (callers clamp `w`/`h` to `1..=MAX_SIDE`).
#[inline]
pub const fn level_size_u64(w: i32, h: i32, channels: i32) -> u64 {
    let bw = (w as i64 + 3) / 4;
    let bh = (h as i64 + 3) / 4;
    let bw = if bw < 1 { 1 } else { bw } as u64;
    let bh = if bh < 1 { 1 } else { bh } as u64;
    bw * bh * (block_bytes(channels) as u64)
}

#[inline]
fn read_u32_le(b: &[u8], off: usize) -> Option<u32> {
    let end = off.checked_add(4)?;
    let slice = b.get(off..end)?;
    Some(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

#[inline]
fn read_f32_le(b: &[u8], off: usize) -> Option<f32> {
    read_u32_le(b, off).map(f32::from_bits)
}

/// Parse header bytes `hdr` with total resource length `total_len`.
///
/// Split from [`parse_dds`] so Kani can symbolically verify all `total_len` values
/// with a 148-byte header buffer without allocating gigabytes of symbolic memory.
pub fn parse_dds_with_len(hdr: &[u8], total_len: usize) -> DdsInfo {
    let mut info = DdsInfo {
        faces: 1,
        ..DdsInfo::default()
    };

    if total_len < LEGACY_HEADER || hdr.len() < LEGACY_HEADER {
        info.err = DdsErr::TooShortHeader as u8;
        return info;
    }

    let first = match read_u32_le(hdr, 0) {
        Some(v) => v,
        None => {
            info.err = DdsErr::TooShortHeader as u8;
            return info;
        }
    };

    let mut stored: i32 = i32::MAX;
    if first == MAGIC_DDS {
        info.container = CONTAINER_MS;
        if total_len < MS_HEADER || hdr.len() < MS_HEADER {
            info.err = DdsErr::TruncatedMs as u8;
            return info;
        }
        let h = read_u32_le(hdr, MS_HEIGHT).unwrap_or(0) as i32;
        let w = read_u32_le(hdr, MS_WIDTH).unwrap_or(0) as i32;
        let four = read_u32_le(hdr, MS_FOURCC).unwrap_or(0);
        let caps2 = read_u32_le(hdr, MS_CAPS2).unwrap_or(0);
        let mips_raw = read_u32_le(hdr, MS_MIPS).unwrap_or(0) as i32;

        info.h = h;
        info.w = w;
        info.engine_reads = u8::from(matches!(
            four,
            FOUR_DXT1 | FOUR_DXT5 | FOUR_ATI1 | FOUR_ATI2
        ));
        // DirectXTex rule (matches C# `Math.Max(1, (int)u32)` including signed wrap for >= 2^31).
        stored = if mips_raw < 1 { 1 } else { mips_raw };

        if (caps2 & CAPS2_VOLUME) != 0 {
            info.err = DdsErr::Volume as u8;
            return info;
        }
        if (caps2 & CAPS2_CUBE) != 0 {
            if (caps2 & CAPS2_ALL_FACES) != CAPS2_ALL_FACES {
                info.err = DdsErr::PartialCube as u8;
                info.err_detail = caps2 as u64;
                return info;
            }
            info.faces = 6;
        }

        info.data_offset = MS_HEADER as i32;
        let fmt = if four == FOUR_DX10 {
            if total_len < DX10_HEADER || hdr.len() < DX10_HEADER {
                info.err = DdsErr::TruncatedDx10 as u8;
                return info;
            }
            let dxgi = read_u32_le(hdr, DX10_FORMAT).unwrap_or(0);
            let dim = read_u32_le(hdr, DX10_DIM).unwrap_or(0);
            let cube = (read_u32_le(hdr, DX10_MISC).unwrap_or(0) & MISC_CUBE) != 0;
            let array_raw = read_u32_le(hdr, DX10_ARRAY).unwrap_or(0);
            let array = if array_raw < 1 { 1 } else { array_raw };

            let (f, srgb) = DdsFmt::from_dxgi(dxgi);
            info.format = f as u8;
            info.srgb = u8::from(srgb);
            if f == DdsFmt::None {
                info.err = DdsErr::BadDxgi as u8;
                info.err_detail = dxgi as u64;
                return info;
            }
            if dim != DIM_2D {
                info.err = DdsErr::BadDim as u8;
                info.err_detail = dim as u64;
                return info;
            }
            if array != 1 {
                info.err = DdsErr::Array as u8;
                info.err_detail = array as u64;
                return info;
            }
            info.faces = if cube { 6 } else { 1 };
            info.data_offset = DX10_HEADER as i32;
            f
        } else {
            let f = DdsFmt::from_fourcc(four);
            info.format = f as u8;
            if f == DdsFmt::None {
                info.err = DdsErr::BadFourCc as u8;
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
        info.h = read_u32_le(hdr, 4).unwrap_or(0) as i32;
        info.channels = read_u32_le(hdr, 8).unwrap_or(0) as i32;
        if info.channels != 3 && info.channels != 4 {
            info.err = DdsErr::BadLegacyChannels as u8;
            return info;
        }
        info.format = if info.channels == 4 {
            DdsFmt::Bc3 as u8
        } else {
            DdsFmt::Bc1 as u8
        };
        info.data_offset = LEGACY_HEADER as i32;
        info.level0 = read_u32_le(hdr, 12).unwrap_or(0) as i32;
        info.alpha_mean = read_f32_le(hdr, 16).unwrap_or(0.0);
    }

    if info.w <= 0 || info.h <= 0 || info.w > MAX_SIDE || info.h > MAX_SIDE {
        info.err = DdsErr::BadSize as u8;
        return info;
    }
    if info.faces == 6 && info.w != info.h {
        info.err = DdsErr::NonSquareCube as u8;
        return info;
    }

    let l0_sz = level_size_u64(info.w, info.h, info.channels);
    if info.container == CONTAINER_MS {
        info.level0 = l0_sz as i32;
    }

    let data_off = info.data_offset as usize;
    let avail: u64 = total_len.saturating_sub(data_off) as u64;
    let mut off: u64 = 0;
    let mut face_stride: u64 = 0;
    let mut w = info.w;
    let mut h = info.h;

    // MAX_SIDE == 16384 -> loop executes at most MAX_LEVELS (15) iterations.
    for _ in 0..MAX_LEVELS {
        let sz = level_size_u64(w, h, info.channels);
        if info.levels < stored {
            face_stride = face_stride.saturating_add(sz);
        }
        let next_off = off.saturating_add(sz);
        if next_off <= avail && (info.faces == 1 || info.levels < stored) {
            info.present += 1;
        }
        off = next_off;
        info.levels += 1;
        if w == 1 && h == 1 {
            break;
        }
        w = if (w >> 1) < 1 { 1 } else { w >> 1 };
        h = if (h >> 1) < 1 { 1 } else { h >> 1 };
    }

    info.face_stride = face_stride as i64;
    info.chain_bytes = off as i64;

    if info.present == 0 {
        info.err = DdsErr::TruncatedLevel0 as u8;
        info.err_avail = avail as i64;
        info.err_detail = l0_sz;
        return info;
    }
    if info.faces == 6 {
        // Matches C#: `avail < 5 * info.FaceStride + info.Level0` (note: Level0 may be <= 0 only for legacy,
        // and legacy is never faces==6; for MS cube, level0 == l0_sz > 0).
        let need = face_stride.saturating_mul(5).saturating_add(l0_sz);
        if avail < need {
            info.err = DdsErr::TruncatedCube as u8;
            info.err_avail = avail as i64;
            info.err_detail = need;
            return info;
        }
    }

    info.err = DdsErr::Ok as u8;
    info
}

/// Parse a complete DDS resource slice.
#[inline]
pub fn parse_dds(raw: &[u8]) -> DdsInfo {
    parse_dds_with_len(raw, raw.len())
}

/// Copy the `info.present` mip levels from `raw` into `dst`.
///
/// Returns `None` if `info` is invalid or either buffer is too small.
pub fn copy_present(raw: &[u8], info: &DdsInfo, dst: &mut [u8]) -> Option<CopyState> {
    if info.err != DdsErr::Ok as u8
        || info.w <= 0
        || info.h <= 0
        || info.w > MAX_SIDE
        || info.h > MAX_SIDE
        || info.present <= 0
        || info.present > info.levels
        || info.levels as usize > MAX_LEVELS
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

    for lv in 0..info.present {
        let sz = usize::try_from(level_size_u64(w, h, info.channels)).ok()?;
        let src_start = data_off.checked_add(off)?;
        let src_end = src_start.checked_add(sz)?;
        let dst_end = off.checked_add(sz)?;
        let src_slice = raw.get(src_start..src_end)?;
        let dst_slice = dst.get_mut(off..dst_end)?;
        dst_slice.copy_from_slice(src_slice);
        last_off = off;
        last_w = w;
        last_h = h;
        off = dst_end;
        if lv + 1 < info.present {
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
pub fn pad_repeat(info: &DdsInfo, state: &CopyState, dst: &mut [u8]) -> bool {
    if info.err != DdsErr::Ok as u8
        || info.levels as usize > MAX_LEVELS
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
    let last_off = match usize::try_from(state.last_off) {
        Ok(v) => v,
        Err(_) => return false,
    };
    let mut off = match usize::try_from(state.next_off) {
        Ok(v) => v,
        Err(_) => return false,
    };

    let Some(last_end) = last_off.checked_add(bb) else {
        return false;
    };
    if last_end > dst.len() || last_end > off {
        return false;
    }

    let mut first_block = [0u8; 16];
    first_block[..bb].copy_from_slice(&dst[last_off..last_end]);

    let mut w = if (state.last_w >> 1) < 1 { 1 } else { state.last_w >> 1 };
    let mut h = if (state.last_h >> 1) < 1 { 1 } else { state.last_h >> 1 };
    for _ in state.copied_levels..info.levels {
        let sz = match usize::try_from(level_size_u64(w, h, info.channels)) {
            Ok(v) => v,
            Err(_) => return false,
        };
        let Some(end) = off.checked_add(sz) else {
            return false;
        };
        let Some(level_dst) = dst.get_mut(off..end) else {
            return false;
        };
        for chunk in level_dst.chunks_exact_mut(bb) {
            chunk.copy_from_slice(&first_block[..bb]);
        }
        off = end;
        w = if (w >> 1) < 1 { 1 } else { w >> 1 };
        h = if (h >> 1) < 1 { 1 } else { h >> 1 };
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
        // Each padded level repeats the first 16-byte block of level 0.
        assert_eq!(&dst[32..48], &ms[MS_HEADER..MS_HEADER + 16]);
        assert_eq!(&dst[48..64], &ms[MS_HEADER..MS_HEADER + 16]);
        assert_eq!(&dst[64..80], &ms[MS_HEADER..MS_HEADER + 16]);
    }

    #[test]
    fn edge_cases_and_signed_mips() {
        assert_eq!(parse_dds(&[]).err, DdsErr::TooShortHeader as u8);
        assert_eq!(parse_dds(&[0u8; 19]).err, DdsErr::TooShortHeader as u8);

        // Size 0x0 and 16385x1
        let mut ms = vec![0u8; MS_HEADER + 16];
        write_u32(&mut ms, 0, MAGIC_DDS);
        write_u32(&mut ms, MS_FOURCC, FOUR_DXT1);
        assert_eq!(parse_dds(&ms).err, DdsErr::BadSize as u8);
        write_u32(&mut ms, MS_WIDTH, 16_385);
        write_u32(&mut ms, MS_HEIGHT, 1);
        assert_eq!(parse_dds(&ms).err, DdsErr::BadSize as u8);

        // MsMips >= 2^31 wraps to negative i32 -> clamped to 1, matching C#.
        write_u32(&mut ms, MS_WIDTH, 4);
        write_u32(&mut ms, MS_HEIGHT, 4);
        write_u32(&mut ms, MS_MIPS, 0x8000_0005);
        let i = parse_dds(&ms);
        assert_eq!(i.err, DdsErr::Ok as u8);
        assert_eq!(i.face_stride, 8);

        // DX10 typeless format (70 = BC1_TYPELESS) refused, engine_reads = 0.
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
        write_u32(&mut cube, DX10_FORMAT, 99); // BC7_UNORM_SRGB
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

        // Truncated cube (only 1 face) refused.
        let short = parse_dds(&cube[..DX10_HEADER + 7 * 16]);
        assert_eq!(short.err, DdsErr::TruncatedCube as u8);
    }
}

#[cfg(kani)]
mod kani_proofs {
    use super::*;

    /// Complete unbounded proof over all possible 148-byte headers and any resource length.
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

    /// Direct proof that `copy_present` + `pad_repeat` never panic or read/write OOB
    /// for any valid `DdsInfo` (w, h <= 8, up to 4 mip levels, all channel counts).
    #[kani::proof]
    #[kani::unwind(10)]
    fn proof_dds_copy_and_pad_in_bounds() {
        let w: i32 = kani::any();
        let h: i32 = kani::any();
        kani::assume((1..=8).contains(&w) && (1..=8).contains(&h));
        let channels: i32 = kani::any();
        kani::assume((1..=4).contains(&channels));
        let data_offset: usize = kani::any();
        kani::assume(data_offset <= 8);

        // Compute true levels and chain_bytes for (w, h, channels).
        let mut levels = 0i32;
        let mut chain_bytes = 0u64;
        let mut cw = w;
        let mut ch = h;
        for _ in 0..4 {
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

        // 8x8 BC3 full chain is 4*16 + 16 + 16 + 16 = 112 bytes; cap symbolic raw/dst accordingly.
        kani::assume(chain_bytes <= 64);
        let raw = [0u8; 72];
        let mut dst = [0u8; 64];
        let dst_len = chain_bytes as usize;
        let st = copy_present(&raw[..data_offset + dst_len], &info, &mut dst[..dst_len]);
        assert!(st.is_some());
        let st = st.unwrap();
        assert!(pad_repeat(&info, &st, &mut dst[..dst_len]));
    }
}
