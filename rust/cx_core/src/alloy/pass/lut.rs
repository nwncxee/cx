//! The 3D colour LUT's decode and its device cache (`cx_alloy::lut` uploads and crossfades the volumes; the `.cube`
//! parser, the scale and bias and the crossfade are `lighting::fog_lut`'s): a `.txt` (`.cube`) or `.tga` (an
//! `N²×N` strip or a Hald CLUT square) asset decoded into the `Rgba16F` texels of an `N³` volume, where each TGA
//! pixel lands in the cube, and which of the device's cached volumes a cube takes. Verus-specified where it decides;
//! the decode loops are `verifier::external` and unit-tested, as the `.cube` parser is.

use alloc::vec::Vec;

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

use super::lighting::{
    LUT_ERR_OK, LUT_ERR_TOO_LARGE, LUT_MAX_FILE_BYTES, LutCubeHeaderOut, lut_cube_float_count, lut_cube_texel_count,
    lut_hald_cube_size, lut_parse_cube, lut_scale_bias, lut_tga_is_strip,
};
use crate::formats::tga::{HEADER_LEN, VERDICT_PIXELS, decode_tga, parse_tga};

/// 3D LUT volumes the device keeps resident (C# `LutPass.MaxGpuCache`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GPU_CACHE: usize = 8;

/// Bytes of one `Rgba16F` texel.
pub const TEXEL_BYTES: usize = 8;

/// What the asset is: `.cube` text (shipped as a `.txt` resource) or a `.tga`.
pub const KIND_CUBE: u8 = 0;
pub const KIND_TGA: u8 = 1;

/// [`LutDecodeOut::source`]: a `.cube`, a TGA strip, a TGA Hald CLUT.
pub const SRC_CUBE: u8 = 0;
pub const SRC_STRIP: u8 = 1;
pub const SRC_HALD: u8 = 2;

/// The TGA path's refusals, after the `.cube` parser's `LUT_ERR_*` (1..=13; `LUT_ERR_TOO_LARGE` is shared).
/// Shorter than the 18-byte header.
pub const LUT_ERR_TGA_SHORT: u8 = 20;
/// `formats::tga` refused it ([`LutDecodeOut::tga_err`] says why).
pub const LUT_ERR_TGA_INVALID: u8 = 21;
/// Not 24- or 32-bit ([`LutDecodeOut::bits`]).
pub const LUT_ERR_TGA_BPP: u8 = 22;
/// Neither an `N²×N` strip nor a Hald CLUT square ([`LutDecodeOut::w`], [`LutDecodeOut::h`]).
pub const LUT_ERR_TGA_DIMS: u8 = 23;
/// The pixels did not decode.
pub const LUT_ERR_TGA_DECODE: u8 = 24;
/// An unknown [`KIND_CUBE`]/[`KIND_TGA`] byte.
pub const LUT_ERR_KIND: u8 = 25;

/// The TGA descriptor's origin bits: rows run top-down, columns right-to-left.
pub const TGA_TOP: u8 = 0x20;
pub const TGA_RIGHT: u8 = 0x10;

/// One decode's answer (C# mirror `RustAlloyLutDecodeOut`, 48 bytes): on `err == 0` the cube's side, where it came
/// from and its sampling scale and bias; else why not.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct LutDecodeOut {
    pub err: u8,
    /// [`SRC_CUBE`], [`SRC_STRIP`] or [`SRC_HALD`].
    pub source: u8,
    /// `formats::tga::ERR_*` for [`LUT_ERR_TGA_INVALID`].
    pub tga_err: u8,
    pub _pad: u8,
    /// The `.cube` line a parse error is on (or the entries found, for a truncated one).
    pub err_line: i32,
    pub size: i32,
    pub w: i32,
    pub h: i32,
    /// The TGA's bits per pixel.
    pub bits: i32,
    pub scale: [f32; 3],
    pub bias: [f32; 3],
}

/// The pixel a TGA's `(x, y)` (top-left origin, `y` down) is stored at, for its descriptor's origin bits.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        x < w,
        y < h,
        (w as int) * (h as int) <= usize::MAX as int,
    ensures
        (r as int) < (w as int) * (h as int),
        (r as int) == (if top_down { y as int } else { h as int - 1 - y as int }) * (w as int)
            + (if right_to_left { w as int - 1 - x as int } else { x as int }),
))]
pub fn tga_src(x: usize, y: usize, w: usize, h: usize, top_down: bool, right_to_left: bool) -> usize {
    let row = if top_down { y } else { h - 1 - y };
    let col = if right_to_left { w - 1 - x } else { x };
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((row as int) * (w as int) + (col as int) < (w as int) * (h as int)) by (nonlinear_arith)
            requires row < h, col < w, w > 0;
        assert((row as int) * (w as int) <= (w as int) * (h as int)) by (nonlinear_arith)
            requires row < h, w > 0;
    }
    row * w + col
}

/// The column of the cube's `(b, r)` in an `N²×N` strip: the `b`th `N×N` tile, `r` across it.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(x =>
    requires
        b < n,
        r < n,
        n <= 64,
    ensures
        (x as int) < (n as int) * (n as int),
        (x as int) == (b as int) * (n as int) + (r as int),
))]
pub fn strip_col(b: usize, r: usize, n: usize) -> usize {
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((b as int) * (n as int) + (r as int) < (n as int) * (n as int)) by (nonlinear_arith)
            requires b < n, r < n;
        assert((b as int) * (n as int) <= 64 * 64) by (nonlinear_arith)
            requires b < n, n <= 64;
    }
    b * n + r
}

/// Which of the device's [`GPU_CACHE`] volumes cube `want` takes: `(slot, true)` where it is resident already,
/// else `(slot, false)` for the first empty slot (`ids` 0), else for the least recently used (the lowest `ages`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.0 < GPU_CACHE,
        r.1 ==> ids[r.0 as int] == want,
        !r.1 ==> forall|j: int| 0 <= j < GPU_CACHE as int ==> ids[j] != want,
))]
pub fn gpu_pick(ids: &[u32; GPU_CACHE], ages: &[u32; GPU_CACHE], want: u32) -> (usize, bool) {
    let mut i: usize = 0;
    while i < GPU_CACHE {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= GPU_CACHE,
                forall|j: int| 0 <= j < i as int ==> ids[j] != want,
            ]);
            verus_builtin::decreases(GPU_CACHE - i);
        });
        if ids[i] == want {
            return (i, true);
        }
        i = i + 1;
    }
    let mut pick: usize = 0;
    let mut k: usize = 0;
    while k < GPU_CACHE {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                k <= GPU_CACHE,
                pick < GPU_CACHE,
                forall|j: int| 0 <= j < GPU_CACHE as int ==> ids[j] != want,
            ]);
            verus_builtin::decreases(GPU_CACHE - k);
        });
        if ids[k] == 0 {
            return (k, false);
        }
        if ages[k] < ages[pick] {
            pick = k;
        }
        k = k + 1;
    }
    (pick, false)
}

/// The IEEE binary16 bits of `v`, rounded to nearest even as C#'s `(Half)` cast does: overflow is infinity, a value
/// below half the smallest subnormal is a signed zero, NaN stays NaN.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn half_bits(v: f32) -> u16 {
    let x = v.to_bits();
    let sign = ((x >> 16) & 0x8000) as u16;
    let exp = ((x >> 23) & 0xff) as i32;
    let man = x & 0x7f_ffff;
    if exp == 0xff {
        return sign | 0x7c00 | if man != 0 { 0x200 | (man >> 13) as u16 } else { 0 };
    }
    let e = exp - 127 + 15;
    if e >= 0x1f {
        return sign | 0x7c00;
    }
    if e <= 0 {
        if e < -10 {
            return sign;
        }
        let m = man | 0x80_0000;
        let shift = (14 - e) as u32;
        let kept = m >> shift;
        let rem = m & ((1u32 << shift) - 1);
        let halfway = 1u32 << (shift - 1);
        let up = rem > halfway || (rem == halfway && kept & 1 != 0);
        return sign | (kept + u32::from(up)) as u16;
    }
    let h = ((e as u32) << 10) | (man >> 13);
    let rem = man & 0x1fff;
    let up = rem > 0x1000 || (rem == 0x1000 && h & 1 != 0);
    // a carry out of the mantissa steps the exponent, and out of the top one is infinity: both are right
    sign | (h + u32::from(up)) as u16
}

/// The value of a binary16's bits: [`half_bits`] the other way, exact.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn half_f32(h: u16) -> f32 {
    let sign = u32::from(h & 0x8000) << 16;
    let (exp, man) = (u32::from(h >> 10 & 0x1f), u32::from(h & 0x3ff));
    let magnitude = match exp {
        // a subnormal counts in steps of 2^-24
        0 => return f32::from_bits((man as f32 * f32::from_bits(0x3380_0000)).to_bits() | sign),
        0x1f => 0x7f80_0000 | man << 13,
        _ => (exp + 112) << 23 | man << 13,
    };
    f32::from_bits(sign | magnitude)
}

/// One `Rgba16F` texel's bytes (little-endian halves, alpha 1).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub(super) fn put(out: &mut [u8], at: usize, rgb: [f32; 3]) {
    let o = at * TEXEL_BYTES;
    let h = [half_bits(rgb[0]), half_bits(rgb[1]), half_bits(rgb[2]), 0x3c00];
    for (c, v) in h.iter().enumerate() {
        out[o + 2 * c..o + 2 * c + 2].copy_from_slice(&v.to_le_bytes());
    }
}

/// Decodes one LUT asset into `texels` (`N³` `Rgba16F` texels, red fastest then green then blue; resized to fit,
/// emptied on a refusal). Cold: the game thread, once per asset.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn lut_decode(raw: &[u8], kind: u8, texels: &mut Vec<u8>) -> LutDecodeOut {
    texels.clear();
    let out = match kind {
        KIND_CUBE => decode_cube(raw, texels),
        KIND_TGA => decode_strip_or_hald(raw, texels),
        _ => LutDecodeOut { err: LUT_ERR_KIND, ..LutDecodeOut::default() },
    };
    if out.err != LUT_ERR_OK {
        texels.clear();
    }
    out
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn decode_cube(raw: &[u8], texels: &mut Vec<u8>) -> LutDecodeOut {
    let refused = |h: LutCubeHeaderOut| LutDecodeOut {
        err: h.err,
        err_line: h.err_line,
        size: h.size,
        ..LutDecodeOut::default()
    };
    let hdr = lut_parse_cube(raw, None);
    if hdr.err != LUT_ERR_OK {
        return refused(hdr);
    }
    let floats = lut_cube_float_count(hdr.size);
    if floats <= 0 {
        return refused(hdr);
    }
    let mut rgb = alloc::vec![0.0f32; floats as usize];
    let hdr = lut_parse_cube(raw, Some(&mut rgb));
    if hdr.err != LUT_ERR_OK {
        return refused(hdr);
    }
    let n3 = floats as usize / 3;
    texels.resize(n3 * TEXEL_BYTES, 0);
    for i in 0..n3 {
        put(texels, i, [rgb[3 * i], rgb[3 * i + 1], rgb[3 * i + 2]]);
    }
    LutDecodeOut {
        err: LUT_ERR_OK,
        source: SRC_CUBE,
        size: hdr.size,
        scale: [hdr.scale_x, hdr.scale_y, hdr.scale_z],
        bias: [hdr.bias_x, hdr.bias_y, hdr.bias_z],
        ..LutDecodeOut::default()
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn decode_strip_or_hald(raw: &[u8], texels: &mut Vec<u8>) -> LutDecodeOut {
    let fail = |err: u8| LutDecodeOut { err, ..LutDecodeOut::default() };
    if raw.len() < HEADER_LEN {
        return fail(LUT_ERR_TGA_SHORT);
    }
    if raw.len() > LUT_MAX_FILE_BYTES {
        return fail(LUT_ERR_TOO_LARGE);
    }
    let t = parse_tga(raw);
    let mut out = LutDecodeOut { w: t.w, h: t.h, bits: i32::from(t.pixel_bits), ..LutDecodeOut::default() };
    if t.verdict != VERDICT_PIXELS {
        out.err = LUT_ERR_TGA_INVALID;
        out.tga_err = t.err;
        return out;
    }
    if t.px != 3 && t.px != 4 {
        out.err = LUT_ERR_TGA_BPP;
        return out;
    }
    let strip = lut_tga_is_strip(t.w, t.h);
    let n = if strip { t.h } else { lut_hald_cube_size(t.w, t.h) };
    let texel_count = lut_cube_texel_count(n);
    if n == 0 || texel_count <= 0 {
        out.err = LUT_ERR_TGA_DIMS;
        return out;
    }
    let Some(bytes) = t.bytes_usize() else {
        out.err = LUT_ERR_TGA_DECODE;
        return out;
    };
    let mut px = alloc::vec![0u8; bytes];
    if !decode_tga(raw, &t, &mut px) {
        out.err = LUT_ERR_TGA_DECODE;
        return out;
    }
    let desc = raw[HEADER_LEN - 1];
    let (top_down, rtl) = (desc & TGA_TOP != 0, desc & TGA_RIGHT != 0);
    let (w, h, step) = (t.w as usize, t.h as usize, t.px as usize);
    texels.resize(texel_count as usize * TEXEL_BYTES, 0);
    let rgb = |i: usize| {
        let p = &px[i * step..i * step + 3];
        [f32::from(p[0]) * (1.0 / 255.0), f32::from(p[1]) * (1.0 / 255.0), f32::from(p[2]) * (1.0 / 255.0)]
    };
    if strip {
        let n = n as usize;
        for b in 0..n {
            for g in 0..n {
                for r in 0..n {
                    put(texels, b * n * n + g * n + r, rgb(tga_src(strip_col(b, r, n), g, w, h, top_down, rtl)));
                }
            }
        }
    } else {
        // a Hald CLUT holds the cube in scanline order: pixel y * w + x is texel y * w + x
        for y in 0..h {
            for x in 0..w {
                put(texels, y * w + x, rgb(tga_src(x, y, w, h, top_down, rtl)));
            }
        }
    }
    let Some((scale, bias)) = lut_scale_bias(n, [0.0; 3], [1.0; 3]) else {
        out.err = LUT_ERR_TGA_DIMS;
        return out;
    };
    out.source = if strip { SRC_STRIP } else { SRC_HALD };
    out.size = n;
    out.scale = scale;
    out.bias = bias;
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    /// The oracle for [`super::half_f32`], by the format's definition.
    fn half_by_hand(h: u16) -> f32 {
        let s = if h & 0x8000 != 0 { -1.0f64 } else { 1.0 };
        let e = i32::from((h >> 10) & 0x1f);
        let m = f64::from(h & 0x3ff);
        let v = match e {
            0 => m * 2f64.powi(-24),
            0x1f => f64::INFINITY,
            _ => (1.0 + m / 1024.0) * 2f64.powi(e - 15),
        };
        (s * v) as f32
    }

    fn texel(t: &[u8], i: usize) -> [f32; 4] {
        let mut c = [0.0; 4];
        for (k, v) in c.iter_mut().enumerate() {
            let o = i * TEXEL_BYTES + 2 * k;
            *v = half_f32(u16::from_le_bytes([t[o], t[o + 1]]));
        }
        c
    }

    #[test]
    fn half_bits_round_trips_every_half() {
        for h in 0..=u16::MAX {
            let is_nan = (h & 0x7c00) == 0x7c00 && (h & 0x3ff) != 0;
            if !is_nan {
                assert_eq!(half_f32(h), half_by_hand(h), "{h:#06x}");
                assert_eq!(half_bits(half_f32(h)), h, "{h:#06x}");
            }
        }
    }

    #[test]
    fn half_bits_rounds_ties_to_even() {
        // between each pair of neighbouring finite positive halves, the midpoint goes to the even one
        for h in 0u16..0x7bff {
            let mid = ((f64::from(half_f32(h)) + f64::from(half_f32(h + 1))) / 2.0) as f32;
            let want = if h & 1 == 0 { h } else { h + 1 };
            assert_eq!(half_bits(mid), want, "{h:#06x}");
        }
        assert_eq!(half_bits(65520.0), 0x7c00);
        assert_eq!(half_bits(1e9), 0x7c00);
        assert_eq!(half_bits(-1e9), 0xfc00);
        assert_eq!(half_bits(1e-9), 0);
        assert_eq!(half_bits(-0.0), 0x8000);
        assert_eq!(half_bits(f32::NAN) & 0x7c00, 0x7c00);
        assert_ne!(half_bits(f32::NAN) & 0x3ff, 0);
        assert_eq!(half_bits(1.0), 0x3c00);
        assert_eq!(half_bits(1.0 / 3.0), 0x3555);
    }

    #[test]
    fn tga_src_flips_by_origin() {
        assert_eq!(tga_src(1, 0, 4, 3, true, false), 1);
        assert_eq!(tga_src(1, 0, 4, 3, false, false), 9);
        assert_eq!(tga_src(1, 0, 4, 3, true, true), 2);
        assert_eq!(tga_src(1, 2, 4, 3, false, true), 2);
        assert_eq!(strip_col(2, 3, 4), 11);
    }

    #[test]
    fn gpu_pick_hits_then_fills_then_evicts_oldest() {
        let mut ids = [0u32; GPU_CACHE];
        let mut ages = [0u32; GPU_CACHE];
        ids[3] = 7;
        assert_eq!(gpu_pick(&ids, &ages, 7), (3, true));
        assert_eq!(gpu_pick(&ids, &ages, 9), (0, false));
        for (i, (id, age)) in ids.iter_mut().zip(ages.iter_mut()).enumerate() {
            *id = 10 + i as u32;
            *age = 100 - i as u32;
        }
        assert_eq!(gpu_pick(&ids, &ages, 9), (GPU_CACHE - 1, false));
        assert_eq!(gpu_pick(&ids, &ages, 12), (2, true));
    }

    /// A true-colour TGA holding `rgb(x, y)` at each top-left-origin pixel, stored in the descriptor's order.
    fn tga(w: usize, h: usize, bpp: u8, desc: u8, rgb: impl Fn(usize, usize) -> [u8; 3]) -> Vec<u8> {
        let step = usize::from(bpp / 8);
        let mut raw = vec![0u8; HEADER_LEN + w * h * step];
        raw[2] = 2;
        raw[12..14].copy_from_slice(&(w as u16).to_le_bytes());
        raw[14..16].copy_from_slice(&(h as u16).to_le_bytes());
        raw[16] = bpp;
        raw[17] = desc | if bpp == 32 { 8 } else { 0 };
        for y in 0..h {
            for x in 0..w {
                let at = HEADER_LEN + tga_src(x, y, w, h, desc & TGA_TOP != 0, desc & TGA_RIGHT != 0) * step;
                let [r, g, b] = rgb(x, y);
                raw[at..at + 3].copy_from_slice(&[b, g, r]);
                if step == 4 {
                    raw[at + 3] = 255;
                }
            }
        }
        raw
    }

    fn want(r: usize, g: usize, b: usize) -> [u8; 3] {
        [(r * 80) as u8, (g * 80) as u8, (b * 80) as u8]
    }

    fn check_cube(texels: &[u8], n: usize) {
        assert_eq!(texels.len(), n * n * n * TEXEL_BYTES);
        for b in 0..n {
            for g in 0..n {
                for r in 0..n {
                    let t = texel(texels, b * n * n + g * n + r);
                    let w = want(r, g, b);
                    for c in 0..3 {
                        assert_eq!(half_bits(t[c]), half_bits(f32::from(w[c]) / 255.0), "texel {r},{g},{b}");
                    }
                    assert_eq!(t[3], 1.0);
                }
            }
        }
    }

    #[test]
    fn decodes_a_strip_in_every_origin_and_depth() {
        let n = 4;
        for bpp in [24u8, 32] {
            for desc in [0, TGA_TOP, TGA_RIGHT, TGA_TOP | TGA_RIGHT] {
                let raw = tga(n * n, n, bpp, desc, |x, y| want(x % n, y, x / n));
                let mut t = Vec::new();
                let out = lut_decode(&raw, KIND_TGA, &mut t);
                assert_eq!(out.err, LUT_ERR_OK, "bpp {bpp} desc {desc:#x}");
                assert_eq!((out.source, out.size), (SRC_STRIP, n as i32));
                check_cube(&t, n);
                assert!((out.scale[0] - 0.75).abs() < 1e-6 && (out.bias[0] - 0.125).abs() < 1e-6);
            }
        }
    }

    #[test]
    fn decodes_a_hald_square_in_scanline_order() {
        let (w, n) = (8, 4);
        for desc in [0, TGA_TOP, TGA_RIGHT] {
            let raw = tga(w, w, 24, desc, |x, y| {
                let i = y * w + x;
                want(i % n, (i / n) % n, i / (n * n))
            });
            let mut t = Vec::new();
            let out = lut_decode(&raw, KIND_TGA, &mut t);
            assert_eq!(out.err, LUT_ERR_OK);
            assert_eq!((out.source, out.size), (SRC_HALD, n as i32));
            check_cube(&t, n);
        }
    }

    #[test]
    fn refuses_bad_tgas_and_empties_the_texels() {
        let mut t = vec![1u8; 4];
        assert_eq!(lut_decode(&[0u8; 10], KIND_TGA, &mut t).err, LUT_ERR_TGA_SHORT);
        assert!(t.is_empty());
        let grey = {
            let mut raw = tga(16, 4, 24, 0, |_, _| [0; 3]);
            raw[2] = 3;
            raw[16] = 8;
            raw
        };
        let out = lut_decode(&grey, KIND_TGA, &mut t);
        assert!(out.err == LUT_ERR_TGA_BPP || out.err == LUT_ERR_TGA_INVALID, "{out:?}");
        let odd = tga(10, 4, 24, 0, |_, _| [0; 3]);
        let out = lut_decode(&odd, KIND_TGA, &mut t);
        assert_eq!((out.err, out.w, out.h), (LUT_ERR_TGA_DIMS, 10, 4));
        let mut cut = tga(16, 4, 24, 0, |_, _| [0; 3]);
        cut.truncate(40);
        assert_eq!(lut_decode(&cut, KIND_TGA, &mut t).err, LUT_ERR_TGA_INVALID);
        assert_eq!(lut_decode(&cut, 9, &mut t).err, LUT_ERR_KIND);
        assert!(t.is_empty());
    }

    #[test]
    fn decodes_a_cube_with_its_domain() {
        let src = b"TITLE \"t\"\nLUT_3D_SIZE 2\nDOMAIN_MIN 0.2 0.2 0.2\nDOMAIN_MAX 0.8 0.8 0.8\n\
            0 0 0\n1 0 0\n0 1 0\n1 1 0\n0 0 1\n1 0 1\n0 1 1\n1 1 1\n";
        let mut t = Vec::new();
        let out = lut_decode(src, KIND_CUBE, &mut t);
        assert_eq!((out.err, out.source, out.size), (LUT_ERR_OK, SRC_CUBE, 2));
        assert_eq!(t.len(), 8 * TEXEL_BYTES);
        assert_eq!(texel(&t, 1), [1.0, 0.0, 0.0, 1.0]);
        assert_eq!(texel(&t, 6), [0.0, 1.0, 1.0, 1.0]);
        // span 1/2 over a 0.6 domain, half 1/4 less 0.2 of it
        assert!((out.scale[1] - 0.5 / 0.6).abs() < 1e-5 && (out.bias[2] - (0.25 - 0.2 * 0.5 / 0.6)).abs() < 1e-5);
        let bad = lut_decode(b"LUT_3D_SIZE 2\n0 0 0\n", KIND_CUBE, &mut t);
        assert_eq!((bad.err, bad.size, bad.err_line), (crate::alloy::pass::lighting::LUT_ERR_TRUNCATED, 2, 1));
        assert!(t.is_empty());
    }
}
