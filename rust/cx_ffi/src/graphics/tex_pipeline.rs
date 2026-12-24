use cx_core::formats::bcn::{self, ScanStats};
use cx_core::graphics::mip_chain::{self, ChainLayout, MAX_LEVELS, MAX_SIDE};
use cx_core::graphics::tex_coverage;

use crate::{bytes_from_raw, bytes_from_raw_mut};

/// Unpack a BC3/BC4 alpha block into its 8-entry ramp (`ramp_out[0..8]`) and 48-bit index word (`*bits_out`).
///
/// # Safety
/// `ramp_out` must be writable for 8 bytes and `bits_out` must be writable; `block` must be valid for `block_len` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_bc3_alpha_block(
    block: *const u8,
    block_len: usize,
    ramp_out: *mut u8,
    bits_out: *mut u64,
) -> i32 {
    if ramp_out.is_null() || bits_out.is_null() || block_len < 8 || block.is_null() {
        return 0;
    }
    let slice = unsafe { bytes_from_raw(block, block_len) };
    let ramp = tex_coverage::bc3_alpha_ramp(slice[0], slice[1]);
    let bits = tex_coverage::bc3_alpha_bits(slice, 0);
    unsafe {
        core::ptr::copy_nonoverlapping(ramp.as_ptr(), ramp_out, 8);
        bits_out.write(bits);
    }
    1
}

/// Unpack level 0 of a BC1/BC2/BC3/BC7 image (`w x h`) into `dst`.
/// Returns `1` on success, `0` on unsupported format or insufficient buffers.
///
/// # Safety
/// `blocks` and `dst` must not overlap and must be valid for their respective lengths.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_bcn_unpack(
    blocks: *const u8,
    blocks_len: usize,
    w: u32,
    h: u32,
    fmt: u8,
    dst: *mut u8,
    dst_len: usize,
) -> i32 {
    let src = unsafe { bytes_from_raw(blocks, blocks_len) };
    let out = unsafe { bytes_from_raw_mut(dst, dst_len) };
    i32::from(bcn::unpack(src, w, h, fmt, out))
}

/// Encoded byte size of one BC1 (`bc3 == 0`) or BC3 (`bc3 != 0`) level (`0` on invalid/overflow).
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_bcn_level_size(w: u32, h: u32, bc3: u8) -> i32 {
    let bb = if bc3 != 0 { 16 } else { 8 };
    match tex_coverage::bcn_level_size(w, h, bb) {
        Some(v) if v <= i32::MAX as usize => v as i32,
        _ => 0,
    }
}

/// Encode one RGBA8 level (`w x h`) into BC1 (`bc3 == 0`) or BC3 (`bc3 != 0`).
/// Returns `1` on success, `0` on invalid arguments.
///
/// # Safety
/// `src` and `out` must not overlap and must be valid for their respective lengths.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_bcn_encode_level(
    src: *const u8,
    src_len: usize,
    w: u32,
    h: u32,
    bc3: u8,
    out: *mut u8,
    out_len: usize,
) -> i32 {
    let s = unsafe { bytes_from_raw(src, src_len) };
    let o = unsafe { bytes_from_raw_mut(out, out_len) };
    i32::from(bcn::encode_level(s, w, h, bc3 != 0, o))
}

/// Coverage verdict for a decoded raster (`stride` bytes per texel).
///
/// # Safety
/// When `px_len > 0`, `px` must be valid for `px_len` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_tex_cov_raster(
    px: *const u8,
    px_len: usize,
    w: u32,
    h: u32,
    stride: u32,
) -> u8 {
    let s = unsafe { bytes_from_raw(px, px_len) };
    tex_coverage::of_raster(s, w, h, stride)
}

/// Coverage verdict for a BCn level 0 (zero heap allocation for every format).
///
/// # Safety
/// When `blocks_len > 0`, `blocks` must be valid for `blocks_len` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_tex_cov_bcn(
    blocks: *const u8,
    blocks_len: usize,
    w: u32,
    h: u32,
    fmt: u8,
) -> u8 {
    let s = unsafe { bytes_from_raw(blocks, blocks_len) };
    bcn::coverage_of_bcn(s, w, h, fmt)
}

/// Packed coverage verdict (`0..7`), quantized hole fraction (`8..15`), and graded
/// fraction (`16..23`) for a decoded raster (`stride` bytes per texel).
///
/// # Safety
/// When `px_len > 0`, `px` must be valid for `px_len` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_tex_cov_stats_raster(
    px: *const u8,
    px_len: usize,
    w: u32,
    h: u32,
    stride: u32,
) -> u32 {
    let s = unsafe { bytes_from_raw(px, px_len) };
    tex_coverage::of_raster_stats(s, w, h, stride)
}

/// Packed coverage verdict (`0..7`), quantized hole fraction (`8..15`), and graded
/// fraction (`16..23`) for a BCn level 0 (zero heap allocation for every format).
///
/// # Safety
/// When `blocks_len > 0`, `blocks` must be valid for `blocks_len` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_tex_cov_stats_bcn(
    blocks: *const u8,
    blocks_len: usize,
    w: u32,
    h: u32,
    fmt: u8,
) -> u32 {
    let s = unsafe { bytes_from_raw(blocks, blocks_len) };
    bcn::coverage_stats_of_bcn(s, w, h, fmt)
}

/// RGBA8 byte size of a geometric mip chain (`0` on invalid dimensions).
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_mip_chain_bytes(w: u32, h: u32, mips: u8) -> u64 {
    mip_chain::chain_bytes(w, h, mips != 0)
}

/// Lay out a geometric RGBA8 mip chain into `*out`. Returns the level count.
///
/// # Safety
/// `out` must be non-null and writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_mip_chain_layout(
    w: u32,
    h: u32,
    mips: u8,
    max_levels: u32,
    out: *mut ChainLayout,
) -> i32 {
    if out.is_null() {
        return 0;
    }
    let layout = mip_chain::chain_layout(w, h, mips != 0, max_levels as usize);
    let n = layout.levels as i32;
    unsafe { out.write(layout) };
    n
}

/// Returns `1` if any RGBA8 texel in `rgba` has alpha `<= 51`, else `0`.
///
/// # Safety
/// When `rgba_len > 0`, `rgba` must be valid for `rgba_len` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_mip_has_holes(rgba: *const u8, rgba_len: usize) -> i32 {
    let s = unsafe { bytes_from_raw(rgba, rgba_len) };
    i32::from(mip_chain::has_holes(s))
}

/// Build alpha-weighted box-filter mip levels `1..levels` in place inside `px`.
///
/// # Safety
/// `px` must be writable for `px_len` bytes; `lw`, `lh`, `off` must each be readable for `levels` entries.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_mip_build_levels(
    px: *mut u8,
    px_len: usize,
    levels: u32,
    lw: *const i32,
    lh: *const i32,
    off: *const i64,
) -> i32 {
    let n = levels as usize;
    if n < 2 || n > MAX_LEVELS || px.is_null() || lw.is_null() || lh.is_null() || off.is_null() {
        return i32::from(n == 1);
    }
    let chain = unsafe { bytes_from_raw_mut(px, px_len) };
    let w_slice = unsafe { core::slice::from_raw_parts(lw, n) };
    let h_slice = unsafe { core::slice::from_raw_parts(lh, n) };
    let o_slice = unsafe { core::slice::from_raw_parts(off, n) };
    for i in 1..n {
        let (sw, sh, dw, dh) = (w_slice[i - 1], h_slice[i - 1], w_slice[i], h_slice[i]);
        let (so, doff) = (o_slice[i - 1], o_slice[i]);
        if sw <= 0
            || sh <= 0
            || dw <= 0
            || dh <= 0
            || sw > MAX_SIDE as i32
            || sh > MAX_SIDE as i32
            || dw > MAX_SIDE as i32
            || dh > MAX_SIDE as i32
            || so < 0
            || doff < 0
        {
            return 0;
        }
        let sw_u = sw as usize;
        let sh_u = sh as usize;
        let dw_u = dw as usize;
        let dh_u = dh as usize;
        let so_u = so as usize;
        let do_u = doff as usize;
        let src_bytes = sw_u * sh_u * 4;
        let dst_bytes = dw_u * dh_u * 4;
        if so_u.checked_add(src_bytes).map_or(true, |end| end > do_u)
            || do_u.checked_add(dst_bytes).map_or(true, |end| end > chain.len())
        {
            return 0;
        }
        mip_chain::build_mip_level_in_chain(chain, so_u, sw_u, sh_u, do_u, dw_u, dh_u);
    }
    1
}

/// For a check: copy `rgba` into `chain[0..w*h*4]` and build the full cutout mip chain.
/// Returns `1` if built, `0` if invalid or level 0 has no holes.
///
/// # Safety
/// `rgba` and `chain` must not overlap and must be valid for their respective lengths.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_mip_build_copy(
    rgba: *const u8,
    rgba_len: usize,
    w: u32,
    h: u32,
    chain: *mut u8,
    chain_len: usize,
    force_coverage: u8,
) -> i32 {
    if w == 0 || h == 0 || w > MAX_SIDE || h > MAX_SIDE {
        return 0;
    }
    let top_bytes = (w as usize) * (h as usize) * 4;
    let src = unsafe { bytes_from_raw(rgba, rgba_len) };
    let dst = unsafe { bytes_from_raw_mut(chain, chain_len) };
    if src.len() < top_bytes || dst.len() < top_bytes {
        return 0;
    }
    if !mip_chain::has_holes(&src[..top_bytes]) {
        return 0;
    }
    dst[..top_bytes].copy_from_slice(&src[..top_bytes]);
    i32::from(mip_chain::build_cutout_chain_inplace_mode(dst, w, h, force_coverage != 0) != 0)
}

/// Build the full cutout mip chain in place (level 0 already at front of `chain`).
/// Returns `1` if rebuilt, `0` if invalid or level 0 has no holes.
///
/// # Safety
/// `chain` must be valid for `chain_len` writable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_mip_build_inplace(
    chain: *mut u8,
    chain_len: usize,
    w: u32,
    h: u32,
    force_coverage: u8,
) -> i32 {
    let dst = unsafe { bytes_from_raw_mut(chain, chain_len) };
    i32::from(mip_chain::build_cutout_chain_inplace_mode(dst, w, h, force_coverage != 0) != 0)
}

/// Rewrite levels `1..levels` of a stored BC3 mip chain in place when level 0 has alpha holes.
/// Returns `1` if rewritten, `0` if kept as stored.
///
/// # Safety
/// `chain` must be valid for `chain_len` writable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_mip_rewrite_bc3(
    chain: *mut u8,
    chain_len: usize,
    w: u32,
    h: u32,
    levels: u32,
    force_coverage: u8,
) -> i32 {
    let dst = unsafe { bytes_from_raw_mut(chain, chain_len) };
    i32::from(bcn::rewrite_bc3_mips_opts(dst, w, h, levels, force_coverage != 0))
}

/// Widen RGB (`bpp == 3`) or copy RGBA (`bpp == 4`) into `dst` (RGBA8).
///
/// # Safety
/// `src` and `dst` must not overlap and must be valid for their respective lengths.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_tex_widen(
    src: *const u8,
    src_len: usize,
    bpp: u32,
    dst: *mut u8,
    dst_len: usize,
) -> i32 {
    let s = unsafe { bytes_from_raw(src, src_len) };
    let d = unsafe { bytes_from_raw_mut(dst, dst_len) };
    i32::from(bcn::widen_to_rgba(s, bpp, d))
}

/// Scan a raw raster sub-rect into `*out`.
///
/// # Safety
/// `out` must be non-null and writable; `px` must be valid for `px_len` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_tex_scan_raw(
    px: *const u8,
    px_len: usize,
    stride: usize,
    bpp: u32,
    x0: u32,
    y0: u32,
    cw: u32,
    ch: u32,
    cut: i32,
    out: *mut ScanStats,
) -> i32 {
    if out.is_null() {
        return 0;
    }
    let s = unsafe { bytes_from_raw(px, px_len) };
    let stats = bcn::scan_raw(s, stride, bpp, x0, y0, cw, ch, cut);
    unsafe { out.write(stats) };
    1
}

/// Scan a DXT1 (`dxt5 == 0`) or DXT5 (`dxt5 != 0`) level 0 into `*out`.
///
/// # Safety
/// `out` must be non-null and writable; `data` must be valid for `data_len` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_tex_scan_dxt(
    data: *const u8,
    data_len: usize,
    w: u32,
    h: u32,
    dxt5: u8,
    cut: i32,
    out: *mut ScanStats,
) -> i32 {
    if out.is_null() {
        return 0;
    }
    let s = unsafe { bytes_from_raw(data, data_len) };
    let stats = bcn::scan_dxt(s, w, h, dxt5 != 0, cut);
    unsafe { out.write(stats) };
    1
}

/// Streaming zero-alloc scan of a decodable BCn image (BC1/BC2/BC3/BC7) into `*out`.
/// Returns `1` on success, `0` on unsupported format or truncated data.
///
/// # Safety
/// `out` must be non-null and writable; `blocks` must be valid for `blocks_len` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_tex_scan_bcn(
    blocks: *const u8,
    blocks_len: usize,
    w: u32,
    h: u32,
    fmt: u8,
    cut: i32,
    out: *mut ScanStats,
) -> i32 {
    if out.is_null() {
        return 0;
    }
    let s = unsafe { bytes_from_raw(blocks, blocks_len) };
    match bcn::scan_bcn_decoded(s, w, h, fmt, cut) {
        Some(stats) => {
            unsafe { out.write(stats) };
            1
        }
        None => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;
    use cx_core::formats::dds::DdsFmt;

    #[test]
    fn ffi_roundtrip() {
        let mut rgba = vec![0u8; 64];
        for i in 0..16 {
            rgba[i * 4..i * 4 + 4].copy_from_slice(&[80, 140, 200, if i < 8 { 255 } else { 0 }]);
        }
        assert_eq!(cxrs_bcn_level_size(4, 4, 1), 16);
        let mut bc3 = [0u8; 16];
        let ok = unsafe {
            cxrs_bcn_encode_level(rgba.as_ptr(), rgba.len(), 4, 4, 1, bc3.as_mut_ptr(), bc3.len())
        };
        assert_eq!(ok, 1);

        let cov = unsafe { cxrs_tex_cov_bcn(bc3.as_ptr(), bc3.len(), 4, 4, DdsFmt::Bc3 as u8) };
        assert_eq!(cov, tex_coverage::COV_CUTOUT);

        let r_stats = unsafe { cxrs_tex_cov_stats_raster(rgba.as_ptr(), rgba.len(), 4, 4, 4) };
        assert_eq!(r_stats, tex_coverage::pack_stats(tex_coverage::COV_CUTOUT, 128, 0));
        let b_stats = unsafe { cxrs_tex_cov_stats_bcn(bc3.as_ptr(), bc3.len(), 4, 4, DdsFmt::Bc3 as u8) };
        assert_eq!(b_stats, tex_coverage::pack_stats(tex_coverage::COV_CUTOUT, 128, 0));

        let mut ramp = [0u8; 8];
        let mut bits = 0u64;
        let ok_a = unsafe { cxrs_bc3_alpha_block(bc3.as_ptr(), bc3.len(), ramp.as_mut_ptr(), &mut bits) };
        assert_eq!(ok_a, 1);

        let mut dec = [0u8; 64];
        let ok_u = unsafe {
            cxrs_bcn_unpack(bc3.as_ptr(), bc3.len(), 4, 4, DdsFmt::Bc3 as u8, dec.as_mut_ptr(), dec.len())
        };
        assert_eq!(ok_u, 1);

        let mut stats = ScanStats::default();
        let ok_s = unsafe {
            cxrs_tex_scan_bcn(bc3.as_ptr(), bc3.len(), 4, 4, DdsFmt::Bc3 as u8, 51, &mut stats)
        };
        assert_eq!(ok_s, 1);
        assert_eq!(stats.mean_ok, 1);
        assert!((stats.holes - 0.5).abs() < 1e-6);

        let total = cxrs_mip_chain_bytes(4, 4, 1) as usize;
        let mut chain = vec![0u8; total];
        let ok_m = unsafe {
            cxrs_mip_build_copy(rgba.as_ptr(), rgba.len(), 4, 4, chain.as_mut_ptr(), chain.len(), 0)
        };
        assert_eq!(ok_m, 1);
        assert_eq!(unsafe { cxrs_mip_has_holes(rgba.as_ptr(), rgba.len()) }, 1);
    }
}
