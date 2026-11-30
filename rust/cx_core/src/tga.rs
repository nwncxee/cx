//! Pure TGA parser and decoder matching `managed/Alloy/RasterReader.Decode.cs`.
//!
//! Splits out-of-place decoding (`decode_tga`) from in-place BGR<->RGB byte swapping
//! (`decode_tga_in_place`) so Rust never constructs aliasing `&[u8]` / `&mut [u8]` references.

pub const HEADER_LEN: usize = 18;
pub const TGA_RLE_MAX: u64 = 0x0FFF_FFFF;

#[repr(u8)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub enum TgaVerdict {
    #[default]
    Pixels = 0,
    Rejects = 1,
    Unchecked = 2,
}

#[repr(u8)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub enum TgaErr {
    #[default]
    None = 0,
    TooShortHeader = 1,
    BadColorMap = 2,
    MappedTooBig = 3,
    MappedInvalid = 4,
    TrueColorTooNarrow = 5,
    ZeroBpp = 6,
    TruncatedPixels = 7,
    RleBadBpp = 8,
    RleWraps32 = 9,
    RleTooBig = 10,
    RleTruncated = 11,
    GreyRleBadBpp = 12,
    GreyRleTooBig = 13,
    UnknownType = 14,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct TgaInfo {
    pub w: i32,
    pub h: i32,
    pub img_type: i32,
    pub px: i32,
    pub offset: i32,
    pub cmap: i32,
    pub cmap_first: i32,
    pub cmap_len: i32,
    pub cmap_at: i32,
    pub verdict: u8,
    pub err: u8,
    pub cmap_type: u8,
    pub cmap_bits: u8,
    pub pixel_bits: u8,
    pub err_detail: i64,
    pub err_avail: i64,
}

impl TgaInfo {
    #[inline]
    pub const fn bytes_usize(&self) -> Option<usize> {
        if self.w < 0 || self.h < 0 || self.px < 0 {
            return None;
        }
        let prod = (self.w as u64) * (self.h as u64) * (self.px as u64);
        if prod > usize::MAX as u64 {
            None
        } else {
            Some(prod as usize)
        }
    }

    #[inline]
    pub const fn is_rle(&self) -> bool {
        self.img_type == 10 || self.img_type == 11
    }
}

#[inline]
fn read_u16_le(b: &[u8], off: usize) -> u16 {
    u16::from_le_bytes([b[off], b[off + 1]])
}

fn rle_fits(src: &[u8], n: usize, px: usize) -> bool {
    if px == 0 {
        return false;
    }
    let mut s: usize = 0;
    let mut d: usize = 0;
    while d < n {
        if s >= src.len() {
            return false;
        }
        let head = src[s];
        let count = (head & 0x7f) as usize + 1;
        let step = if (head & 0x80) != 0 {
            px
        } else {
            match count.checked_mul(px) {
                Some(v) => v,
                None => return false,
            }
        };
        let Some(next_s) = s.checked_add(1).and_then(|v| v.checked_add(step)) else {
            return false;
        };
        if next_s > src.len() {
            return false;
        }
        s = next_s;
        let run = match count.checked_mul(px) {
            Some(v) => v,
            None => return false,
        };
        d = d.saturating_add(run);
    }
    true
}

fn mapped_fits(src: &[u8], n: usize, rle: bool, first: i32, len: i32) -> bool {
    if len < 0 {
        return false;
    }
    let len_u = len as u32;
    let mut s: usize = 0;
    let mut d: usize = 0;
    while d < n {
        let (count, run) = if rle {
            if s >= src.len() {
                return false;
            }
            let head = src[s];
            s += 1;
            ((head & 0x7f) as usize + 1, (head & 0x80) != 0)
        } else {
            (n - d, false)
        };
        let used = if run { 1 } else { count };
        let Some(end) = s.checked_add(used) else {
            return false;
        };
        if end > src.len() {
            return false;
        }
        let take = count.min(n - d);
        if run {
            let idx = (src[s] as i32).wrapping_sub(first) as u32;
            if idx >= len_u {
                return false;
            }
        } else {
            for k in 0..take {
                let idx = (src[s + k] as i32).wrapping_sub(first) as u32;
                if idx >= len_u {
                    return false;
                }
            }
        }
        d += take;
        s = end;
    }
    true
}

/// Parse a TGA buffer and classify it identically to `RasterReader.ParseTga`.
pub fn parse_tga(raw: &[u8]) -> TgaInfo {
    let mut t = TgaInfo::default();
    if raw.len() < HEADER_LEN {
        t.verdict = TgaVerdict::Unchecked as u8;
        t.err = TgaErr::TooShortHeader as u8;
        t.err_avail = raw.len() as i64;
        return t;
    }

    let id_len = raw[0] as usize;
    let cmap_type = raw[1];
    let img_type = raw[2] as i32;
    let cmap_first = read_u16_le(raw, 3) as i32;
    let cmap_len = read_u16_le(raw, 5) as i32;
    let cmap_bits = raw[7];
    let width = read_u16_le(raw, 12) as i32;
    let height = read_u16_le(raw, 14) as i32;
    let pixel_bits = raw[16];

    t.img_type = img_type;
    t.w = width;
    t.h = height;
    t.px = (pixel_bits >> 3) as i32;
    t.cmap_type = cmap_type;
    t.cmap_bits = cmap_bits;
    t.pixel_bits = pixel_bits;

    let offset = HEADER_LEN + id_len + (cmap_len as usize) * ((cmap_bits >> 3) as usize);
    t.offset = offset as i32;
    let mut bytes = (width as u64) * (height as u64) * (t.px as u64);

    match img_type {
        1 | 9 => {
            if cmap_type != 1 || pixel_bits != 8 || (cmap_bits != 24 && cmap_bits != 32) {
                t.verdict = TgaVerdict::Unchecked as u8;
                t.err = TgaErr::BadColorMap as u8;
                return t;
            }
            t.cmap = (cmap_bits >> 3) as i32;
            t.px = t.cmap;
            t.cmap_first = cmap_first;
            t.cmap_len = cmap_len;
            t.cmap_at = (HEADER_LEN + id_len) as i32;
            bytes = (width as u64) * (height as u64) * (t.px as u64);
            if bytes > TGA_RLE_MAX {
                t.verdict = TgaVerdict::Unchecked as u8;
                t.err = TgaErr::MappedTooBig as u8;
                t.err_detail = bytes as i64;
                return t;
            }
            let pixels_n = (width as usize) * (height as usize);
            if raw.len() < offset
                || !mapped_fits(&raw[offset..], pixels_n, img_type == 9, cmap_first, cmap_len)
            {
                t.verdict = TgaVerdict::Unchecked as u8;
                t.err = TgaErr::MappedInvalid as u8;
                return t;
            }
            t.verdict = TgaVerdict::Pixels as u8;
            t
        }
        2 | 3 => {
            if img_type != 3 && t.px < 3 {
                t.verdict = TgaVerdict::Unchecked as u8;
                t.err = TgaErr::TrueColorTooNarrow as u8;
                return t;
            }
            if t.px == 0 {
                t.verdict = TgaVerdict::Unchecked as u8;
                t.err = TgaErr::ZeroBpp as u8;
                return t;
            }
            let end = (offset as u64).saturating_add(bytes);
            if (raw.len() as u64) < end {
                t.verdict = TgaVerdict::Unchecked as u8;
                t.err = TgaErr::TruncatedPixels as u8;
                t.err_avail = raw.len() as i64;
                t.err_detail = end as i64;
                return t;
            }
            t.verdict = TgaVerdict::Pixels as u8;
            t
        }
        10 => {
            if t.px != 3 && t.px != 4 {
                t.verdict = TgaVerdict::Rejects as u8;
                t.err = TgaErr::RleBadBpp as u8;
                return t;
            }
            if bytes > u32::MAX as u64 {
                t.verdict = TgaVerdict::Unchecked as u8;
                t.err = TgaErr::RleWraps32 as u8;
                t.err_detail = bytes as i64;
                return t;
            }
            if bytes > TGA_RLE_MAX {
                t.verdict = TgaVerdict::Rejects as u8;
                t.err = TgaErr::RleTooBig as u8;
                t.err_detail = bytes as i64;
                return t;
            }
            if raw.len() < offset || !rle_fits(&raw[offset..], bytes as usize, t.px as usize) {
                t.verdict = TgaVerdict::Unchecked as u8;
                t.err = TgaErr::RleTruncated as u8;
                return t;
            }
            t.verdict = TgaVerdict::Pixels as u8;
            t
        }
        11 => {
            if t.px != 1 {
                t.verdict = TgaVerdict::Rejects as u8;
                t.err = TgaErr::GreyRleBadBpp as u8;
                return t;
            }
            if bytes > TGA_RLE_MAX {
                t.verdict = TgaVerdict::Rejects as u8;
                t.err = TgaErr::GreyRleTooBig as u8;
                t.err_detail = bytes as i64;
                return t;
            }
            if raw.len() < offset || !rle_fits(&raw[offset..], bytes as usize, 1) {
                t.verdict = TgaVerdict::Unchecked as u8;
                t.err = TgaErr::RleTruncated as u8;
                return t;
            }
            t.verdict = TgaVerdict::Pixels as u8;
            t
        }
        _ => {
            t.verdict = TgaVerdict::Rejects as u8;
            t.err = TgaErr::UnknownType as u8;
            t
        }
    }
}

fn swap_rb_in_place(dst: &mut [u8], px: usize) {
    if px < 3 {
        return;
    }
    let mut i = 0;
    while i + 2 < dst.len() {
        dst.swap(i, i + 2);
        i += px;
    }
}

/// In-place decode for an uncompressed, non-colour-mapped TGA whose pixels already sit in `pixels`.
pub fn decode_tga_in_place(pixels: &mut [u8], t: &TgaInfo) -> bool {
    if t.verdict != TgaVerdict::Pixels as u8 || t.cmap != 0 || t.is_rle() {
        return false;
    }
    let Some(n) = t.bytes_usize() else {
        return false;
    };
    if pixels.len() < n || t.px <= 0 {
        return false;
    }
    if t.img_type != 3 && t.img_type != 11 {
        swap_rb_in_place(&mut pixels[..n], t.px as usize);
    }
    true
}

/// Out-of-place decode of a validated `TgaVerdict::Pixels` TGA into caller-owned `dst`.
pub fn decode_tga(raw: &[u8], t: &TgaInfo, dst: &mut [u8]) -> bool {
    if t.verdict != TgaVerdict::Pixels as u8 || t.px <= 0 || t.offset < 0 {
        return false;
    }
    let Some(n) = t.bytes_usize() else {
        return false;
    };
    if dst.len() < n {
        return false;
    }
    let dst = &mut dst[..n];
    let px = t.px as usize;
    let offset = t.offset as usize;
    if raw.len() < offset {
        return false;
    }

    if t.cmap != 0 {
        if t.cmap_at < 0 || t.cmap_len < 0 {
            return false;
        }
        let cmap_at = t.cmap_at as usize;
        let Some(cmap_bytes) = (t.cmap_len as usize).checked_mul(px) else {
            return false;
        };
        let Some(cmap_end) = cmap_at.checked_add(cmap_bytes) else {
            return false;
        };
        let Some(map) = raw.get(cmap_at..cmap_end) else {
            return false;
        };
        let src = &raw[offset..];
        let total_px = (t.w as usize) * (t.h as usize);
        let mut s: usize = 0;
        let mut p: usize = 0;
        let mut d: usize = 0;
        while p < total_px {
            let (count, run) = if t.img_type == 9 {
                let Some(&head) = src.get(s) else { return false };
                s += 1;
                ((head & 0x7f) as usize + 1, (head & 0x80) != 0)
            } else {
                (total_px - p, false)
            };
            let take = count.min(total_px - p);
            for k in 0..take {
                let Some(&entry) = src.get(if run { s } else { s + k }) else {
                    return false;
                };
                let idx = (entry as i32).wrapping_sub(t.cmap_first);
                if idx < 0 || idx >= t.cmap_len {
                    return false;
                }
                let m_at = (idx as usize) * px;
                dst[d..d + px].copy_from_slice(&map[m_at..m_at + px]);
                p += 1;
                d += px;
            }
            let used = if run { 1 } else { count };
            s = match s.checked_add(used) {
                Some(v) => v,
                None => return false,
            };
        }
    } else if !t.is_rle() {
        let Some(end) = offset.checked_add(n) else {
            return false;
        };
        let Some(src) = raw.get(offset..end) else {
            return false;
        };
        dst.copy_from_slice(src);
    } else {
        let src = &raw[offset..];
        let mut s: usize = 0;
        let mut d: usize = 0;
        while d < n {
            let Some(&head) = src.get(s) else { return false };
            let count = (head & 0x7f) as usize + 1;
            let Some(run) = count.checked_mul(px) else {
                return false;
            };
            if (head & 0x80) != 0 {
                let Some(end_px) = s.checked_add(1).and_then(|v| v.checked_add(px)) else {
                    return false;
                };
                let Some(pixel) = src.get(s + 1..end_px) else {
                    return false;
                };
                let mut k = 0;
                while k < run && d < n {
                    let c = px.min(n - d);
                    dst[d..d + c].copy_from_slice(&pixel[..c]);
                    k += px;
                    d += c;
                }
                s = end_px;
            } else {
                let c = run.min(n - d);
                let Some(end_copy) = s.checked_add(1).and_then(|v| v.checked_add(c)) else {
                    return false;
                };
                let Some(slice) = src.get(s + 1..end_copy) else {
                    return false;
                };
                dst[d..d + c].copy_from_slice(slice);
                d += c;
                s = match s.checked_add(1).and_then(|v| v.checked_add(run)) {
                    Some(v) => v,
                    None => return false,
                };
            }
        }
    }

    if t.img_type != 3 && t.img_type != 11 {
        swap_rb_in_place(dst, px);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    fn make_tga(img_type: u8, w: u16, h: u16, bits: u8, id_len: u8, body: &[u8]) -> alloc::vec::Vec<u8> {
        let mut b = vec![0u8; HEADER_LEN + id_len as usize + body.len()];
        b[0] = id_len;
        b[2] = img_type;
        b[12..14].copy_from_slice(&w.to_le_bytes());
        b[14..16].copy_from_slice(&h.to_le_bytes());
        b[16] = bits;
        b[HEADER_LEN + id_len as usize..].copy_from_slice(body);
        b
    }

    #[test]
    fn tga_uncompressed_and_in_place() {
        let mut f = make_tga(2, 2, 1, 24, 1, &[1, 2, 3, 4, 5, 6]);
        let t = parse_tga(&f);
        assert_eq!(t.verdict, TgaVerdict::Pixels as u8);
        let mut out = vec![0u8; t.bytes_usize().unwrap()];
        assert!(decode_tga(&f, &t, &mut out));
        assert_eq!(out, [3, 2, 1, 6, 5, 4]);
        let off = t.offset as usize;
        assert!(decode_tga_in_place(&mut f[off..off + 6], &t));
        assert_eq!(&f[off..off + 6], &[3, 2, 1, 6, 5, 4]);
    }

    #[test]
    fn tga_rle_clipped_and_mapped() {
        let f = make_tga(10, 1, 2, 24, 0, &[0x83, 1, 2, 3]);
        let t = parse_tga(&f);
        assert_eq!(t.verdict, TgaVerdict::Pixels as u8);
        let mut out = vec![0u8; 6];
        assert!(decode_tga(&f, &t, &mut out));
        assert_eq!(out, [3, 2, 1, 3, 2, 1]);

        let mut mapped = make_tga(9, 3, 1, 8, 0, &[1, 2, 3, 4, 5, 6, 0x81, 3, 0x00, 2]);
        mapped[1] = 1;
        mapped[3] = 2;
        mapped[5] = 2;
        mapped[7] = 24;
        let tm = parse_tga(&mapped);
        assert_eq!(tm.verdict, TgaVerdict::Pixels as u8);
        let mut outm = vec![0u8; 9];
        assert!(decode_tga(&mapped, &tm, &mut outm));
        assert_eq!(outm, [6, 5, 4, 6, 5, 4, 3, 2, 1]);
    }

    #[test]
    fn tga_rejects_and_unchecked() {
        assert_eq!(parse_tga(&[]).verdict, TgaVerdict::Unchecked as u8);
        assert_eq!(parse_tga(&make_tga(5, 1, 1, 24, 0, &[1, 2, 3])).verdict, TgaVerdict::Rejects as u8);
        assert_eq!(parse_tga(&make_tga(10, 1, 1, 8, 0, &[0x00, 1])).verdict, TgaVerdict::Rejects as u8);
        assert_eq!(parse_tga(&make_tga(11, 1, 1, 16, 0, &[0x80, 1, 2])).verdict, TgaVerdict::Rejects as u8);
    }
}

#[cfg(kani)]
mod kani_proofs {
    use super::*;

    #[kani::proof]
    #[kani::unwind(10)]
    fn proof_tga_parse_bounded() {
        let raw: [u8; HEADER_LEN + 8] = kani::any();
        let len: usize = kani::any();
        kani::assume(len <= raw.len());
        let t = parse_tga(&raw[..len]);
        if t.verdict == TgaVerdict::Pixels as u8 {
            assert!(t.px > 0 && t.offset >= HEADER_LEN as i32);
        }
    }

    #[kani::proof]
    #[kani::unwind(8)]
    fn proof_tga_decode_and_inplace_bounded() {
        let mut raw: [u8; HEADER_LEN + 6] = kani::any();
        let len: usize = kani::any();
        kani::assume(len <= raw.len());
        let t = parse_tga(&raw[..len]);
        if t.verdict == TgaVerdict::Pixels as u8 {
            if let Some(n) = t.bytes_usize() {
                if n <= 6 {
                    let mut dst = [0u8; 6];
                    assert!(decode_tga(&raw[..len], &t, &mut dst[..n]));
                    if !t.is_rle() && t.cmap == 0 {
                        let off = t.offset as usize;
                        assert!(decode_tga_in_place(&mut raw[off..off + n], &t));
                    }
                }
            }
        }
    }
}
