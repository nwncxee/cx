//! Pure TGA parser and decoder matching `managed/Alloy/RasterReader.Decode.cs`.
//!
//! Splits out-of-place decoding (`decode_tga`) from in-place BGR<->RGB byte swapping
//! (`decode_tga_in_place`) so Rust never constructs aliasing `&[u8]` / `&mut [u8]` references.
//! Verified in Verus for panic/OOB freedom, unbounded termination, and verdict invariants.

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const HEADER_LEN: usize = 18;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TGA_RLE_MAX: u64 = 0x0FFF_FFFF;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VERDICT_PIXELS: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VERDICT_REJECTS: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VERDICT_UNCHECKED: u8 = 2;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ERR_NONE: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ERR_TOO_SHORT_HEADER: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ERR_BAD_COLOR_MAP: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ERR_MAPPED_TOO_BIG: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ERR_MAPPED_INVALID: u8 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ERR_TRUE_COLOR_TOO_NARROW: u8 = 5;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ERR_ZERO_BPP: u8 = 6;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ERR_TRUNCATED_PIXELS: u8 = 7;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ERR_RLE_BAD_BPP: u8 = 8;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ERR_RLE_WRAPS_32: u8 = 9;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ERR_RLE_TOO_BIG: u8 = 10;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ERR_RLE_TRUNCATED: u8 = 11;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ERR_GREY_RLE_BAD_BPP: u8 = 12;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ERR_GREY_RLE_TOO_BIG: u8 = 13;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ERR_UNKNOWN_TYPE: u8 = 14;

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

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExTgaVerdict(TgaVerdict);

    #[verifier::external_type_specification]
    pub struct ExTgaErr(TgaErr);

    #[verifier::external_type_specification]
    pub struct ExTgaInfo(TgaInfo);
}

impl TgaInfo {
    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        ensures
            r.is_some() ==> (
                self.w >= 0 && self.h >= 0 && self.px >= 0
                && (r.unwrap() as int) == (self.w as int) * (self.h as int) * (self.px as int)
            ),
    ))]
    pub const fn bytes_usize(&self) -> Option<usize> {
        if self.w < 0 || self.h < 0 || self.px < 0 {
            return None;
        }
        let w = self.w as u64;
        let h = self.h as u64;
        let px = self.px as u64;
        #[cfg(verus_keep_ghost)]
        proof! {
            assert((w as int) * (h as int) <= (u64::MAX as int)) by (nonlinear_arith)
                requires 0 <= w <= (i32::MAX as u64), 0 <= h <= (i32::MAX as u64);
        }
        let wh = w * h;
        if px != 0 && wh > u64::MAX / px {
            return None;
        }
        #[cfg(verus_keep_ghost)]
        proof! {
            assert((wh as int) * (px as int) <= (u64::MAX as int)) by (nonlinear_arith)
                requires px == 0 || (px >= 1 && wh <= u64::MAX / px), 0 <= wh <= u64::MAX;
        }
        let prod = wh * px;
        if prod > usize::MAX as u64 {
            None
        } else {
            Some(prod as usize)
        }
    }

    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        ensures
            r == (self.img_type == 10 || self.img_type == 11),
    ))]
    pub const fn is_rle(&self) -> bool {
        self.img_type == 10 || self.img_type == 11
    }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        off + 2 <= b.len(),
    ensures
        true,
))]
fn read_u16_le(b: &[u8], off: usize) -> u16 {
    (b[off] as u16) | ((b[off + 1] as u16) << 8)
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        offset <= raw.len(),
    ensures
        true,
))]
fn rle_fits_from(raw: &[u8], offset: usize, n: usize, px: usize) -> bool {
    if px == 0 {
        return false;
    }
    let mut s: usize = offset;
    let mut d: usize = 0;
    while d < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                offset <= s && s <= raw.len(),
                d <= n,
                px >= 1,
            ]);
            verus_builtin::decreases(n - d);
        });
        if s >= raw.len() {
            return false;
        }
        let head = raw[s];
        let count = ((head & 0x7f) as usize) + 1;
        if count > usize::MAX / px {
            return false;
        }
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(1 <= (count as int) * (px as int) && (count as int) * (px as int) <= (usize::MAX as int)) by (nonlinear_arith)
                requires 1 <= count, 1 <= px, count <= usize::MAX / px;
        }
        let run = count * px;
        let step = if (head & 0x80) != 0 { px } else { run };
        if step > raw.len() - s - 1 {
            return false;
        }
        s = s + 1 + step;
        if run >= n - d {
            d = n;
        } else {
            d = d + run;
        }
    }
    true
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        offset <= raw.len(),
    ensures
        true,
))]
fn mapped_fits_from(raw: &[u8], offset: usize, n: usize, rle: bool, first: i32, len: i32) -> bool {
    if len < 0 {
        return false;
    }
    let len_u = len as u32;
    let mut s: usize = offset;
    let mut d: usize = 0;
    while d < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                offset <= s && s <= raw.len(),
                d <= n,
            ]);
            verus_builtin::decreases(n - d);
        });
        let (count, run) = if rle {
            if s >= raw.len() {
                return false;
            }
            let head = raw[s];
            s = s + 1;
            (((head & 0x7f) as usize) + 1, (head & 0x80) != 0)
        } else {
            (n - d, false)
        };
        let used = if run { 1usize } else { count };
        if used > raw.len() - s {
            return false;
        }
        let remain = n - d;
        let take = if count < remain { count } else { remain };
        if run {
            let idx = (raw[s] as i32).wrapping_sub(first) as u32;
            if idx >= len_u {
                return false;
            }
        } else {
            let mut k: usize = 0;
            while k < take {
                #[cfg(verus_keep_ghost)]
                verus_builtin_macros::verus_proof_expr!({
                    verus_builtin::invariant([
                        k <= take,
                        take <= count,
                        s + count <= raw.len(),
                    ]);
                    verus_builtin::decreases(take - k);
                });
                let idx = (raw[s + k] as i32).wrapping_sub(first) as u32;
                if idx >= len_u {
                    return false;
                }
                k = k + 1;
            }
        }
        d = d + take;
        s = s + used;
    }
    true
}

/// Parse a TGA buffer and classify it identically to `RasterReader.ParseTga`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(t =>
    ensures
        t.verdict == VERDICT_PIXELS ==> (
            t.px > 0
            && t.offset >= HEADER_LEN as i32
            && (t.offset as usize) <= raw.len()
            && t.w >= 0 && t.h >= 0
        ),
))]
pub fn parse_tga(raw: &[u8]) -> TgaInfo {
    let mut t = TgaInfo {
        w: 0,
        h: 0,
        img_type: 0,
        px: 0,
        offset: 0,
        cmap: 0,
        cmap_first: 0,
        cmap_len: 0,
        cmap_at: 0,
        verdict: VERDICT_PIXELS,
        err: ERR_NONE,
        cmap_type: 0,
        cmap_bits: 0,
        pixel_bits: 0,
        err_detail: 0,
        err_avail: 0,
    };
    if raw.len() < HEADER_LEN {
        t.verdict = VERDICT_UNCHECKED;
        t.err = ERR_TOO_SHORT_HEADER;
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

    let cmap_px = (cmap_bits >> 3) as usize;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((cmap_bits >> 3u8) <= 31u8) by (bit_vector);
        assert((pixel_bits >> 3u8) <= 31u8) by (bit_vector);
        assert((cmap_len as int) * (cmap_px as int) <= 65535 * 31) by (nonlinear_arith)
            requires 0 <= cmap_len <= 65535, 0 <= cmap_px <= 31;
        assert((width as int) * (height as int) <= 65535 * 65535) by (nonlinear_arith)
            requires 0 <= width <= 65535, 0 <= height <= 65535;
        assert(((width as int) * (height as int)) * (t.px as int) <= 65535 * 65535 * 31) by (nonlinear_arith)
            requires 0 <= (width as int) * (height as int) <= 65535 * 65535, 0 <= t.px <= 31;
    }
    let offset = HEADER_LEN + id_len + (cmap_len as usize) * cmap_px;
    t.offset = offset as i32;
    let mut bytes = (width as u64) * (height as u64) * (t.px as u64);

    match img_type {
        1 | 9 => {
            if cmap_type != 1 || pixel_bits != 8 || (cmap_bits != 24 && cmap_bits != 32) {
                t.verdict = VERDICT_UNCHECKED;
                t.err = ERR_BAD_COLOR_MAP;
                return t;
            }
            #[cfg(verus_keep_ghost)]
            proof! {
                assert((24u8 >> 3u8) == 3u8 && (32u8 >> 3u8) == 4u8) by (bit_vector);
            }
            t.cmap = (cmap_bits >> 3) as i32;
            t.px = t.cmap;
            t.cmap_first = cmap_first;
            t.cmap_len = cmap_len;
            t.cmap_at = (HEADER_LEN + id_len) as i32;
            #[cfg(verus_keep_ghost)]
            proof! {
                assert((width as int) * (height as int) <= 65535 * 65535) by (nonlinear_arith)
                    requires 0 <= width <= 65535, 0 <= height <= 65535;
                assert(((width as int) * (height as int)) * (t.px as int) <= 65535 * 65535 * 4) by (nonlinear_arith)
                    requires 0 <= (width as int) * (height as int) <= 65535 * 65535, 0 <= t.px <= 4;
            }
            bytes = (width as u64) * (height as u64) * (t.px as u64);
            if bytes > TGA_RLE_MAX {
                t.verdict = VERDICT_UNCHECKED;
                t.err = ERR_MAPPED_TOO_BIG;
                t.err_detail = bytes as i64;
                return t;
            }
            let pixels_n = (width as usize) * (height as usize);
            if raw.len() < offset
                || !mapped_fits_from(raw, offset, pixels_n, img_type == 9, cmap_first, cmap_len)
            {
                t.verdict = VERDICT_UNCHECKED;
                t.err = ERR_MAPPED_INVALID;
                return t;
            }
            t.verdict = VERDICT_PIXELS;
            t
        }
        2 | 3 => {
            if img_type != 3 && t.px < 3 {
                t.verdict = VERDICT_UNCHECKED;
                t.err = ERR_TRUE_COLOR_TOO_NARROW;
                return t;
            }
            if t.px == 0 {
                t.verdict = VERDICT_UNCHECKED;
                t.err = ERR_ZERO_BPP;
                return t;
            }
            let off_u64 = offset as u64;
            let end = if bytes <= u64::MAX - off_u64 {
                off_u64 + bytes
            } else {
                u64::MAX
            };
            if (raw.len() as u64) < end {
                t.verdict = VERDICT_UNCHECKED;
                t.err = ERR_TRUNCATED_PIXELS;
                t.err_avail = raw.len() as i64;
                t.err_detail = end as i64;
                return t;
            }
            t.verdict = VERDICT_PIXELS;
            t
        }
        10 => {
            if t.px != 3 && t.px != 4 {
                t.verdict = VERDICT_REJECTS;
                t.err = ERR_RLE_BAD_BPP;
                return t;
            }
            if bytes > u32::MAX as u64 {
                t.verdict = VERDICT_UNCHECKED;
                t.err = ERR_RLE_WRAPS_32;
                t.err_detail = bytes as i64;
                return t;
            }
            if bytes > TGA_RLE_MAX {
                t.verdict = VERDICT_REJECTS;
                t.err = ERR_RLE_TOO_BIG;
                t.err_detail = bytes as i64;
                return t;
            }
            if raw.len() < offset || !rle_fits_from(raw, offset, bytes as usize, t.px as usize) {
                t.verdict = VERDICT_UNCHECKED;
                t.err = ERR_RLE_TRUNCATED;
                return t;
            }
            t.verdict = VERDICT_PIXELS;
            t
        }
        11 => {
            if t.px != 1 {
                t.verdict = VERDICT_REJECTS;
                t.err = ERR_GREY_RLE_BAD_BPP;
                return t;
            }
            if bytes > TGA_RLE_MAX {
                t.verdict = VERDICT_REJECTS;
                t.err = ERR_GREY_RLE_TOO_BIG;
                t.err_detail = bytes as i64;
                return t;
            }
            if raw.len() < offset || !rle_fits_from(raw, offset, bytes as usize, 1) {
                t.verdict = VERDICT_UNCHECKED;
                t.err = ERR_RLE_TRUNCATED;
                return t;
            }
            t.verdict = VERDICT_PIXELS;
            t
        }
        _ => {
            t.verdict = VERDICT_REJECTS;
            t.err = ERR_UNKNOWN_TYPE;
            t
        }
    }
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    requires
        n <= dst.len(),
))]
fn swap_rb_prefix(dst: &mut [u8], n: usize, px: usize) {
    if px < 3 {
        return;
    }
    let mut i: usize = 0;
    while i < n && 2 < n - i {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n <= dst.len(),
                px >= 3,
            ]);
            verus_builtin::decreases(n - i);
        });
        let b0 = dst[i];
        let b2 = dst[i + 2];
        dst[i] = b2;
        dst[i + 2] = b0;
        if px > n - i {
            break;
        }
        i = i + px;
    }
}

/// In-place decode for an uncompressed, non-colour-mapped TGA whose pixels already sit in `pixels`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        true,
))]
pub fn decode_tga_in_place(pixels: &mut [u8], t: &TgaInfo) -> bool {
    if t.verdict != VERDICT_PIXELS || t.cmap != 0 || t.is_rle() {
        return false;
    }
    let n = match t.bytes_usize() {
        Some(v) => v,
        None => return false,
    };
    if pixels.len() < n || t.px <= 0 {
        return false;
    }
    if t.img_type != 3 && t.img_type != 11 {
        swap_rb_prefix(pixels, n, t.px as usize);
    }
    true
}

/// Out-of-place decode of a validated `TgaVerdict::Pixels` TGA into caller-owned `dst`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        true,
))]
pub fn decode_tga(raw: &[u8], t: &TgaInfo, dst: &mut [u8]) -> bool {
    if t.verdict != VERDICT_PIXELS || t.px <= 0 || t.offset < 0 {
        return false;
    }
    let n = match t.bytes_usize() {
        Some(v) => v,
        None => return false,
    };
    if dst.len() < n {
        return false;
    }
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
        let cmap_len_u = t.cmap_len as usize;
        if cmap_len_u > usize::MAX / px {
            return false;
        }
        #[cfg(verus_keep_ghost)]
        proof! {
            assert((cmap_len_u as int) * (px as int) <= (usize::MAX as int)) by (nonlinear_arith)
                requires 1 <= px, cmap_len_u <= usize::MAX / px;
            assert((t.w as int) * (t.h as int) <= (n as int)) by (nonlinear_arith)
                requires t.w >= 0, t.h >= 0, px >= 1, (n as int) == (t.w as int) * (t.h as int) * (px as int);
        }
        let cmap_bytes = cmap_len_u * px;
        if cmap_at > raw.len() || cmap_bytes > raw.len() - cmap_at {
            return false;
        }
        let total_px = (t.w as usize) * (t.h as usize);
        let mut s: usize = offset;
        let mut p: usize = 0;
        let mut d: usize = 0;
        while p < total_px {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    p <= total_px,
                    d == p * px,
                    total_px * px == n,
                    n <= dst.len(),
                    offset <= s && s <= raw.len(),
                    cmap_at + cmap_len_u * px <= raw.len(),
                    px >= 1,
                    cmap_len_u == t.cmap_len as usize,
                ]);
                verus_builtin::decreases(total_px - p);
            });
            let (count, run) = if t.img_type == 9 {
                if s >= raw.len() {
                    return false;
                }
                let head = raw[s];
                s = s + 1;
                (((head & 0x7f) as usize) + 1, (head & 0x80) != 0)
            } else {
                (total_px - p, false)
            };
            let remain_px = total_px - p;
            let take = if count < remain_px { count } else { remain_px };
            let mut k: usize = 0;
            while k < take {
                #[cfg(verus_keep_ghost)]
                verus_builtin_macros::verus_proof_expr!({
                    verus_builtin::invariant([
                        k <= take,
                        p <= total_px,
                        take <= total_px - p,
                        d == (p + k) * px,
                        total_px * px == n,
                        n <= dst.len(),
                        cmap_at + cmap_len_u * px <= raw.len(),
                        px >= 1,
                        cmap_len_u == t.cmap_len as usize,
                    ]);
                    verus_builtin::decreases(take - k);
                });
                let src_idx = if run {
                    s
                } else {
                    if k > raw.len() || s > raw.len() - k {
                        return false;
                    }
                    s + k
                };
                if src_idx >= raw.len() {
                    return false;
                }
                let entry = raw[src_idx];
                let idx = (entry as i32).wrapping_sub(t.cmap_first);
                if idx < 0 || idx >= t.cmap_len {
                    return false;
                }
                let idx_u = idx as usize;
                #[cfg(verus_keep_ghost)]
                proof! {
                    assert(idx_u * px + px <= cmap_len_u * px) by (nonlinear_arith)
                        requires idx_u < cmap_len_u, px >= 1;
                    assert((p + k) * px + px <= total_px * px) by (nonlinear_arith)
                        requires p + k < total_px, px >= 1;
                }
                let m_at = cmap_at + idx_u * px;
                let mut b: usize = 0;
                while b < px {
                    #[cfg(verus_keep_ghost)]
                    verus_builtin_macros::verus_proof_expr!({
                        verus_builtin::invariant([
                            b <= px,
                            m_at + px <= raw.len(),
                            d + px <= dst.len(),
                            n <= dst.len(),
                        ]);
                        verus_builtin::decreases(px - b);
                    });
                    dst[d + b] = raw[m_at + b];
                    b = b + 1;
                }
                #[cfg(verus_keep_ghost)]
                proof! {
                    assert((p + k) * px + px == (p + k + 1) * px) by (nonlinear_arith)
                        requires px >= 1;
                }
                d = d + px;
                k = k + 1;
            }
            p = p + take;
            let used = if run { 1usize } else { count };
            if used > raw.len() - s {
                return false;
            }
            s = s + used;
        }
    } else if !t.is_rle() {
        if n > raw.len() - offset {
            return false;
        }
        let mut k: usize = 0;
        while k < n {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    k <= n,
                    offset + n <= raw.len(),
                    n <= dst.len(),
                ]);
                verus_builtin::decreases(n - k);
            });
            dst[k] = raw[offset + k];
            k = k + 1;
        }
    } else {
        let mut s: usize = offset;
        let mut d: usize = 0;
        while d < n {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    d <= n,
                    n <= dst.len(),
                    offset <= s && s <= raw.len(),
                    px >= 1,
                ]);
                verus_builtin::decreases(n - d);
            });
            if s >= raw.len() {
                return false;
            }
            let head = raw[s];
            let count = ((head & 0x7f) as usize) + 1;
            if count > usize::MAX / px {
                return false;
            }
            #[cfg(verus_keep_ghost)]
            proof! {
                assert(1 <= (count as int) * (px as int) && (count as int) * (px as int) <= (usize::MAX as int)) by (nonlinear_arith)
                    requires 1 <= count, 1 <= px, count <= usize::MAX / px;
            }
            let run = count * px;
            if (head & 0x80) != 0 {
                if px > raw.len() - s - 1 {
                    return false;
                }
                let px_start = s + 1;
                #[allow(unused_variables)]
                let d0 = d;
                let mut k: usize = 0;
                while k < run && d < n {
                    #[cfg(verus_keep_ghost)]
                    verus_builtin_macros::verus_proof_expr!({
                        verus_builtin::invariant([
                            k <= run,
                            d0 <= d && d <= n,
                            k > 0 ==> d > d0,
                            n <= dst.len(),
                            px >= 1,
                            run >= 1,
                            px_start + px <= raw.len(),
                        ]);
                        verus_builtin::decreases(n - d);
                    });
                    let remain = n - d;
                    let c = if px < remain { px } else { remain };
                    let mut j: usize = 0;
                    while j < c {
                        #[cfg(verus_keep_ghost)]
                        verus_builtin_macros::verus_proof_expr!({
                            verus_builtin::invariant([
                                j <= c,
                                c <= px,
                                px_start + px <= raw.len(),
                                d + c <= dst.len(),
                                n <= dst.len(),
                            ]);
                            verus_builtin::decreases(c - j);
                        });
                        dst[d + j] = raw[px_start + j];
                        j = j + 1;
                    }
                    k = if px > run - k { run } else { k + px };
                    d = d + c;
                }
                s = px_start + px;
            } else {
                let remain = n - d;
                let c = if run < remain { run } else { remain };
                if c > raw.len() - s - 1 {
                    return false;
                }
                let src_start = s + 1;
                let mut j: usize = 0;
                while j < c {
                    #[cfg(verus_keep_ghost)]
                    verus_builtin_macros::verus_proof_expr!({
                        verus_builtin::invariant([
                            j <= c,
                            src_start + c <= raw.len(),
                            d + c <= dst.len(),
                            n <= dst.len(),
                        ]);
                        verus_builtin::decreases(c - j);
                    });
                    dst[d + j] = raw[src_start + j];
                    j = j + 1;
                }
                d = d + c;
                if run > raw.len() - src_start {
                    return false;
                }
                s = src_start + run;
            }
        }
    }

    if t.img_type != 3 && t.img_type != 11 {
        swap_rb_prefix(dst, n, px);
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
