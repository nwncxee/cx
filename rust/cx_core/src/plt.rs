//! Pure PLT (Palette Layered Texture) parser, RLE decoder, mip builder, and composite resolver.
//!
//! Mirrors `managed/Alloy/Db/PltImage.cs` and `RasterReader.Decode.cs` (`PltStrays`/`DecodePlt`).

pub const BYTES_PER_PIXEL: usize = 2;
pub const HEADER_BYTES: usize = 24;
pub const MAGIC: u32 = 0x2054_4C50; // 'PLT '
pub const MAX_SIDE: i32 = 0x2000; // 8192
pub const MAX_FILE_LAYERS: i32 = 0x20; // 32
pub const LAYERS: usize = 10;
pub const MAX_LEVELS: usize = 14; // 8192 -> 1 is 14 levels
pub const PLT_ROW_BYTES: usize = 1024;

#[repr(u8)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub enum PltErr {
    #[default]
    Ok = 0,
    TooShortHeader = 1,
    BadMagic = 2,
    BadSize = 3,
    BadLayers = 4,
    TruncatedPairs = 5,
    RleEndedEarly = 6,
    RleEndedOnRunByte = 7,
    RleLiteralOverrun = 8,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct PltHeader {
    pub w: i32,
    pub h: i32,
    pub layers: i32,
    pub rle: u8,
    pub err: u8,
    pub err_detail: i64,
    pub err_avail: i64,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct PltDecodeResult {
    pub err: u8,
    pub max_layer: u8,
    pub layer_mask: i32,
    pub err_detail: i64,
    pub err_avail: i64,
}

#[inline]
fn read_u32_le(b: &[u8], off: usize) -> Option<u32> {
    let end = off.checked_add(4)?;
    let s = b.get(off..end)?;
    Some(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

/// Bytes of an RG8 mip chain of `levels` levels from `w`x`h`.
pub fn chain_bytes(mut w: i32, mut h: i32, levels: i32) -> i64 {
    if w <= 0 || h <= 0 || w > MAX_SIDE || h > MAX_SIDE || levels <= 0 {
        return 0;
    }
    let lim = (levels as usize).min(MAX_LEVELS);
    let mut total: u64 = 0;
    for _ in 0..lim {
        total = total.saturating_add((w as u64) * (h as u64) * (BYTES_PER_PIXEL as u64));
        w = if (w >> 1) < 1 { 1 } else { w >> 1 };
        h = if (h >> 1) < 1 { 1 } else { h >> 1 };
    }
    total as i64
}

/// Parse PLT header bytes `hdr` with total resource length `total_len`.
pub fn parse_plt_with_len(hdr: &[u8], total_len: usize) -> PltHeader {
    let mut out = PltHeader::default();
    if total_len < HEADER_BYTES || hdr.len() < HEADER_BYTES {
        out.err = PltErr::TooShortHeader as u8;
        out.err_avail = total_len as i64;
        return out;
    }
    let magic = read_u32_le(hdr, 0).unwrap_or(0);
    if magic != MAGIC {
        out.err = PltErr::BadMagic as u8;
        return out;
    }
    let layers = read_u32_le(hdr, 8).unwrap_or(0) as i32;
    let rle = read_u32_le(hdr, 12).unwrap_or(0) != 0;
    let w = read_u32_le(hdr, 16).unwrap_or(0) as i32;
    let h = read_u32_le(hdr, 20).unwrap_or(0) as i32;
    out.w = w;
    out.h = h;
    out.layers = layers;
    out.rle = u8::from(rle);

    if w <= 0 || h <= 0 || w > MAX_SIDE || h > MAX_SIDE {
        out.err = PltErr::BadSize as u8;
        return out;
    }
    if layers <= 0 || layers > MAX_FILE_LAYERS {
        out.err = PltErr::BadLayers as u8;
        return out;
    }
    let want = (w as u64) * (h as u64) * (BYTES_PER_PIXEL as u64);
    let avail = (total_len - HEADER_BYTES) as u64;
    if !rle && avail < want {
        out.err = PltErr::TruncatedPairs as u8;
        out.err_avail = avail as i64;
        out.err_detail = want as i64;
        return out;
    }
    out.err = PltErr::Ok as u8;
    out
}

#[inline]
pub fn parse_plt(raw: &[u8]) -> PltHeader {
    parse_plt_with_len(raw, raw.len())
}

/// `CResPLT::ReadRLEPLT`: interleaved byte-level RLE decode into `dst`.
pub fn unrle(src: &[u8], dst: &mut [u8]) -> Result<(), (PltErr, i64, i64)> {
    let mut s: usize = 0;
    let mut d: usize = 0;
    while d < dst.len() {
        if s >= src.len() {
            return Err((PltErr::RleEndedEarly, d as i64, dst.len() as i64));
        }
        let ctl = src[s];
        s += 1;
        let remain = dst.len() - d;
        let count = ((ctl & 0x7f) as usize + 1).min(remain);
        if (ctl & 0x80) != 0 {
            if s >= src.len() {
                return Err((PltErr::RleEndedOnRunByte, d as i64, dst.len() as i64));
            }
            let val = src[s];
            s += 1;
            dst[d..d + count].fill(val);
        } else {
            let Some(end) = s.checked_add(count) else {
                return Err((PltErr::RleLiteralOverrun, count as i64, dst.len() as i64));
            };
            if end > src.len() {
                return Err((PltErr::RleLiteralOverrun, count as i64, dst.len() as i64));
            }
            dst[d..d + count].copy_from_slice(&src[s..end]);
            s = end;
        }
        d += count;
    }
    Ok(())
}

/// Bitmask of layers (< 10) referenced by `(intensity, layer)` pairs, plus the maximum layer seen.
pub fn layer_mask_and_max(pairs: &[u8]) -> (i32, u8) {
    let mut mask: i32 = 0;
    let mut max_layer: u8 = 0;
    let mut i = 1;
    while i < pairs.len() {
        let layer = pairs[i];
        if (layer as usize) < LAYERS {
            mask |= 1 << (layer as u32);
        }
        if layer > max_layer {
            max_layer = layer;
        }
        i += BYTES_PER_PIXEL;
    }
    (mask, max_layer)
}

#[inline]
fn reduce_2x2(
    a: (u8, u8),
    b: (u8, u8),
    c: (u8, u8),
    e: (u8, u8),
    parity: usize,
) -> (u8, u8) {
    let samples = [a, b, c, e];
    let mut best = a.1;
    let mut best_n = 0u32;
    for &( _, cand ) in &samples {
        let n = u32::from(a.1 == cand)
            + u32::from(b.1 == cand)
            + u32::from(c.1 == cand)
            + u32::from(e.1 == cand);
        if n > best_n {
            best = cand;
            best_n = n;
        } else if n == best_n && cand != best {
            let prefer = if cand < best { parity == 0 } else { parity != 0 };
            if prefer {
                best = cand;
            }
        }
    }
    let mut sum: u32 = 0;
    let mut cnt: u32 = 0;
    for &(inten, lay) in &samples {
        if lay == best {
            sum += inten as u32;
            cnt += 1;
        }
    }
    // `best` always matches at least one of the 4 samples, so `cnt >= 1`.
    let inten = ((sum + (cnt >> 1)) / cnt) as u8;
    (inten, best)
}

/// Build the PLT majority-layer / mean-intensity mip chain in place in `chain`.
pub fn build_mips(chain: &mut [u8], mut w: i32, mut h: i32, levels: i32) -> bool {
    if w <= 0 || h <= 0 || w > MAX_SIDE || h > MAX_SIDE || levels <= 0 {
        return false;
    }
    let need = chain_bytes(w, h, levels) as usize;
    if chain.len() < need {
        return false;
    }
    let lim = (levels as usize).min(MAX_LEVELS);
    let mut src_tex: usize = 0;
    for _ in 1..lim {
        let sw = w as usize;
        let sh = h as usize;
        w = if (w >> 1) < 1 { 1 } else { w >> 1 };
        h = if (h >> 1) < 1 { 1 } else { h >> 1 };
        let dw = w as usize;
        let dh = h as usize;
        let dst_tex = src_tex + sw * sh;
        for y in 0..dh {
            let y0 = y * 2;
            let y1 = (y0 + 1).min(sh - 1);
            for x in 0..dw {
                let x0 = x * 2;
                let x1 = (x0 + 1).min(sw - 1);
                let i00 = (src_tex + y0 * sw + x0) * 2;
                let i10 = (src_tex + y0 * sw + x1) * 2;
                let i01 = (src_tex + y1 * sw + x0) * 2;
                let i11 = (src_tex + y1 * sw + x1) * 2;
                let a = (chain[i00], chain[i00 + 1]);
                let b = (chain[i10], chain[i10 + 1]);
                let c = (chain[i01], chain[i01 + 1]);
                let e = (chain[i11], chain[i11 + 1]);
                let (inten, lay) = reduce_2x2(a, b, c, e, (x ^ y) & 1);
                let d_idx = (dst_tex + y * dw + x) * 2;
                chain[d_idx] = inten;
                chain[d_idx + 1] = lay;
            }
        }
        src_tex = dst_tex;
    }
    true
}

/// First pixel index in `pairs` whose layer is `>= layers`, or `-1`.
pub fn plt_strays(pairs: &[u8], layers: i32) -> i32 {
    let mut i = 1;
    while i < pairs.len() {
        if (pairs[i] as i32) >= layers {
            return (i >> 1) as i32;
        }
        i += BYTES_PER_PIXEL;
    }
    -1
}

/// `ImageDecode` composite: map each `(intensity, layer)` pair through `palette` and `rows` into `dst`.
/// Checks every index and row shift before dereferencing so oversized or negative rows never overflow.
pub fn decode_plt_composite(pairs: &[u8], palette: &[u8], rows: &[i32], dst: &mut [u32]) -> bool {
    let Some(need_pairs) = dst.len().checked_mul(BYTES_PER_PIXEL) else {
        return false;
    };
    if pairs.len() < need_pairs {
        return false;
    }
    for (i, out) in dst.iter_mut().enumerate() {
        let inten = pairs[2 * i] as usize;
        let layer = pairs[2 * i + 1] as usize;
        let Some(&row_raw) = rows.get(layer) else {
            return false;
        };
        if row_raw < 0 {
            return false;
        }
        let Some(row_off) = (row_raw as usize).checked_mul(PLT_ROW_BYTES) else {
            return false;
        };
        let Some(at) = row_off.checked_add(inten * 4) else {
            return false;
        };
        let Some(end) = at.checked_add(4) else {
            return false;
        };
        let Some(px) = palette.get(at..end) else {
            return false;
        };
        *out = u32::from_le_bytes([px[0], px[1], px[2], px[3]]);
    }
    true
}

/// Single-texel CPU resolve matching `PltImage.Resolve`.
pub fn resolve_texel(master: &[u8], rows: &[u16], intensity: u8, layer: u8) -> u32 {
    if rows.is_empty() {
        return 0;
    }
    let l = (layer as usize).min(rows.len() - 1);
    let at = ((rows[l] as usize) << 10) + (intensity as usize) * 4;
    match at.checked_add(4).and_then(|end| master.get(at..end)) {
        Some(px) => u32::from_le_bytes([px[0], px[1], px[2], px[3]]),
        None => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    fn make_plt(w: u32, h: u32, layers: u32, rle: u32, body: &[u8]) -> alloc::vec::Vec<u8> {
        let mut v = vec![0u8; HEADER_BYTES + body.len()];
        v[0..4].copy_from_slice(&MAGIC.to_le_bytes());
        v[8..12].copy_from_slice(&layers.to_le_bytes());
        v[12..16].copy_from_slice(&rle.to_le_bytes());
        v[16..20].copy_from_slice(&w.to_le_bytes());
        v[20..24].copy_from_slice(&h.to_le_bytes());
        v[HEADER_BYTES..].copy_from_slice(body);
        v
    }

    #[test]
    fn parse_and_edges() {
        assert_eq!(parse_plt(&[]).err, PltErr::TooShortHeader as u8);
        assert_eq!(parse_plt(&[0u8; 24]).err, PltErr::BadMagic as u8);
        assert_eq!(parse_plt(&make_plt(0, 1, 1, 0, &[])).err, PltErr::BadSize as u8);
        assert_eq!(parse_plt(&make_plt(8193, 1, 1, 0, &[])).err, PltErr::BadSize as u8);
        assert_eq!(parse_plt(&make_plt(1, 1, 33, 0, &[])).err, PltErr::BadLayers as u8);
        assert_eq!(parse_plt(&make_plt(2, 2, 1, 0, &[0; 6])).err, PltErr::TruncatedPairs as u8);
        let ok = parse_plt(&make_plt(2, 2, 10, 0, &[0; 8]));
        assert_eq!(ok.err, PltErr::Ok as u8);
        assert_eq!(chain_bytes(2, 2, 2), 10);
    }

    #[test]
    fn unrle_and_overshoot_clamp() {
        let mut dst = [0u8; 6];
        // run of 4 bytes of 0xAA, then literal 2 bytes [1, 2]
        assert!(unrle(&[0x83, 0xAA, 0x01, 1, 2], &mut dst).is_ok());
        assert_eq!(dst, [0xAA, 0xAA, 0xAA, 0xAA, 1, 2]);
        // overshoot run of 10 clamped to 4 bytes
        let mut small = [0u8; 4];
        assert!(unrle(&[0x89, 0x55], &mut small).is_ok());
        assert_eq!(small, [0x55; 4]);
        // truncated literal fails
        assert!(unrle(&[0x03, 1, 2], &mut small).is_err());
    }

    #[test]
    fn mips_majority_and_parity_tiebreak() {
        // 2x2 -> 1x1, parity 0: two layer-1 (inten 10, 30) and two layer-2 (inten 80, 100) -> lowest tied layer 1, mean 20
        let mut chain = vec![0u8; 10];
        chain[0..8].copy_from_slice(&[10, 1, 80, 2, 30, 1, 100, 2]);
        assert!(build_mips(&mut chain, 2, 2, 2));
        assert_eq!(&chain[8..10], &[20, 1]);
    }

    #[test]
    fn composite_and_strays() {
        let mut pal = vec![0u8; 2 * PLT_ROW_BYTES];
        pal[PLT_ROW_BYTES + 3 * 4..PLT_ROW_BYTES + 3 * 4 + 4].copy_from_slice(&0xAABB_CCDDu32.to_le_bytes());
        pal[5 * 4..5 * 4 + 4].copy_from_slice(&0x1122_3344u32.to_le_bytes());
        let mut out = [0u32; 2];
        assert_eq!(plt_strays(&[3, 0, 5, 1], 2), -1);
        assert_eq!(plt_strays(&[3, 0, 5, 2], 2), 1);
        assert!(decode_plt_composite(&[3, 0, 5, 1], &pal, &[1, 0], &mut out));
        assert_eq!(out, [0xAABB_CCDD, 0x1122_3344]);
        // Overflowing row index refused cleanly instead of panicking or overflowing i32 << 10.
        assert!(!decode_plt_composite(&[0, 0], &pal, &[i32::MAX], &mut out[..1]));
    }
}

#[cfg(kani)]
mod kani_proofs {
    use super::*;

    #[kani::proof]
    #[kani::unwind(16)]
    fn proof_plt_parse_all_headers() {
        let hdr: [u8; HEADER_BYTES] = kani::any();
        let hdr_len: usize = kani::any();
        kani::assume(hdr_len <= HEADER_BYTES);
        let total_len: usize = kani::any();
        kani::assume(total_len >= hdr_len);
        let h = parse_plt_with_len(&hdr[..hdr_len], total_len);
        if h.err == PltErr::Ok as u8 {
            assert!(h.w >= 1 && h.w <= MAX_SIDE);
            assert!(h.h >= 1 && h.h <= MAX_SIDE);
            assert!(h.layers >= 1 && h.layers <= MAX_FILE_LAYERS);
            let cb = chain_bytes(h.w, h.h, MAX_LEVELS as i32);
            assert!(cb > 0);
        }
    }

    #[kani::proof]
    #[kani::unwind(18)]
    fn proof_plt_unrle_bounded() {
        let src: [u8; 16] = kani::any();
        let src_len: usize = kani::any();
        kani::assume(src_len <= src.len());
        let mut dst = [0u8; 16];
        let dst_len: usize = kani::any();
        kani::assume(dst_len <= dst.len());
        let _ = unrle(&src[..src_len], &mut dst[..dst_len]);
    }

    #[kani::proof]
    #[kani::unwind(9)]
    fn proof_plt_composite_safe() {
        let pairs: [u8; 8] = kani::any();
        let rows: [i32; 4] = kani::any();
        let pal = [0u8; 2 * PLT_ROW_BYTES];
        let mut dst = [0u32; 4];
        let n: usize = kani::any();
        kani::assume(n <= 4);
        let _ = decode_plt_composite(&pairs[..n * 2], &pal, &rows, &mut dst[..n]);
    }
}
