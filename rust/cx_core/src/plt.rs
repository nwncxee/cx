//! Pure PLT (Palette Layered Texture) parser, RLE decoder, mip builder, and composite resolver.
//!
//! Mirrors `managed/Alloy/Db/PltImage.cs` and `RasterReader.Decode.cs` (`PltStrays`/`DecodePlt`).
//! Verified in Verus for panic/OOB freedom, unbounded termination, and bounds invariants.

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BYTES_PER_PIXEL: usize = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const HEADER_BYTES: usize = 24;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAGIC: u32 = 0x2054_4C50; // 'PLT '
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_SIDE: i32 = 0x2000; // 8192
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_FILE_LAYERS: i32 = 0x20; // 32
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LAYERS: usize = 10;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_LEVELS: usize = 14; // 8192 -> 1 is 14 levels
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PLT_ROW_BYTES: usize = 1024;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ERR_OK: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ERR_TOO_SHORT_HEADER: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ERR_BAD_MAGIC: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ERR_BAD_SIZE: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ERR_BAD_LAYERS: u8 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ERR_TRUNCATED_PAIRS: u8 = 5;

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

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExPltErr(PltErr);

    #[verifier::external_type_specification]
    pub struct ExPltHeader(PltHeader);

    #[verifier::external_type_specification]
    pub struct ExPltDecodeResult(PltDecodeResult);

    pub open spec fn spec_half(v: i32) -> i32 {
        if (v >> 1i32) < 1 { 1i32 } else { v >> 1i32 }
    }

    pub open spec fn spec_chain_texels(w: i32, h: i32, rem: usize) -> nat
        decreases rem,
    {
        if rem == 0 || w <= 0 || h <= 0 {
            0nat
        } else {
            ((w as nat) * (h as nat)) + spec_chain_texels(spec_half(w), spec_half(h), (rem - 1) as usize)
        }
    }

    proof fn lemma_half_side(v: i32)
        requires
            1 <= v <= MAX_SIDE,
        ensures
            1 <= spec_half(v) <= MAX_SIDE,
            spec_half(v) <= v,
            spec_half(v) as int == if (v as int / 2) < 1 { 1int } else { v as int / 2 },
    {
        assert((v >> 1i32) == v / 2) by (bit_vector)
            requires 1i32 <= v <= 0x2000i32;
    }

    proof fn lemma_mul_bounds(a: int, b: int, ma: int, mb: int)
        requires
            1 <= a <= ma,
            1 <= b <= mb,
        ensures
            1 <= a * b,
            a * b <= ma * mb,
    {
        assert(1 <= a * b && a * b <= ma * mb) by (nonlinear_arith)
            requires 1 <= a <= ma, 1 <= b <= mb;
    }

    proof fn lemma_chain_texels_upper(w: i32, h: i32, rem: usize)
        requires
            1 <= w <= MAX_SIDE,
            1 <= h <= MAX_SIDE,
            rem <= MAX_LEVELS,
        ensures
            spec_chain_texels(w, h, rem) <= (rem as nat) * (0x2000nat * 0x2000nat),
        decreases rem,
    {
        if rem > 0 {
            lemma_half_side(w);
            lemma_half_side(h);
            lemma_chain_texels_upper(spec_half(w), spec_half(h), (rem - 1) as usize);
            lemma_mul_bounds(w as int, h as int, 0x2000, 0x2000);
            assert(((rem - 1) as nat) * (0x2000nat * 0x2000nat) + (0x2000nat * 0x2000nat)
                == (rem as nat) * (0x2000nat * 0x2000nat)) by (nonlinear_arith)
                requires rem >= 1;
        }
    }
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
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == 0u8 || r == 1u8,
))]
fn bool_u8(v: bool) -> u8 {
    if v { 1 } else { 0 }
}

/// Bytes of an RG8 mip chain of `levels` levels from `w`x`h`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        (w_in <= 0 || h_in <= 0 || w_in > MAX_SIDE || h_in > MAX_SIDE || levels <= 0) ==> r == 0,
        (1 <= w_in <= MAX_SIDE && 1 <= h_in <= MAX_SIDE && levels > 0) ==> (
            r >= 2
            && (r as nat) == 2nat * spec_chain_texels(w_in, h_in, if (levels as usize) < MAX_LEVELS { levels as usize } else { MAX_LEVELS })
            && r <= (MAX_LEVELS as i64) * 0x2000i64 * 0x2000i64 * 2i64
        ),
))]
pub fn chain_bytes(w_in: i32, h_in: i32, levels: i32) -> i64 {
    if w_in <= 0 || h_in <= 0 || w_in > MAX_SIDE || h_in > MAX_SIDE || levels <= 0 {
        return 0;
    }
    let lim = if (levels as usize) < MAX_LEVELS {
        levels as usize
    } else {
        MAX_LEVELS
    };
    let mut w = w_in;
    let mut h = h_in;
    let mut total: u64 = 0;
    let mut i: usize = 0;
    while i < lim {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= lim,
                lim <= MAX_LEVELS,
                lim >= 1,
                1 <= w && w <= MAX_SIDE,
                1 <= h && h <= MAX_SIDE,
                total <= (i as u64) * 134_217_728u64,
                (total as nat) + 2nat * spec_chain_texels(w, h, (lim - i) as usize)
                    == 2nat * spec_chain_texels(w_in, h_in, lim),
                i > 0 ==> total >= 2u64,
            ]);
            verus_builtin::decreases(lim - i);
        });
        #[cfg(verus_keep_ghost)]
        proof! {
            lemma_mul_bounds(w as int, h as int, 0x2000, 0x2000);
            lemma_half_side(w);
            lemma_half_side(h);
            assert((i as int) * 134_217_728 + 134_217_728 == ((i + 1) as int) * 134_217_728) by (nonlinear_arith)
                requires i < MAX_LEVELS;
        }
        let level_bytes = (w as u64) * (h as u64) * (BYTES_PER_PIXEL as u64);
        total = total + level_bytes;
        w = if (w >> 1) < 1 { 1 } else { w >> 1 };
        h = if (h >> 1) < 1 { 1 } else { h >> 1 };
        i = i + 1;
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((lim as int) * 134_217_728 <= (MAX_LEVELS as int) * 134_217_728) by (nonlinear_arith)
            requires lim <= MAX_LEVELS;
    }
    total as i64
}

/// Parse PLT header bytes `hdr` with total resource length `total_len`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
    ensures
        out.err == ERR_OK ==> (
            1 <= out.w && out.w <= MAX_SIDE
            && 1 <= out.h && out.h <= MAX_SIDE
            && 1 <= out.layers && out.layers <= MAX_FILE_LAYERS
        ),
))]
pub fn parse_plt_with_len(hdr: &[u8], total_len: usize) -> PltHeader {
    let mut out = PltHeader {
        w: 0,
        h: 0,
        layers: 0,
        rle: 0,
        err: ERR_OK,
        err_detail: 0,
        err_avail: 0,
    };
    if total_len < HEADER_BYTES || hdr.len() < HEADER_BYTES {
        out.err = ERR_TOO_SHORT_HEADER;
        out.err_avail = total_len as i64;
        return out;
    }
    let magic = read_u32_le_inbounds(hdr, 0);
    if magic != MAGIC {
        out.err = ERR_BAD_MAGIC;
        return out;
    }
    let layers = read_u32_le_inbounds(hdr, 8) as i32;
    let rle = read_u32_le_inbounds(hdr, 12) != 0;
    let w = read_u32_le_inbounds(hdr, 16) as i32;
    let h = read_u32_le_inbounds(hdr, 20) as i32;
    out.w = w;
    out.h = h;
    out.layers = layers;
    out.rle = bool_u8(rle);

    if w <= 0 || h <= 0 || w > MAX_SIDE || h > MAX_SIDE {
        out.err = ERR_BAD_SIZE;
        return out;
    }
    if layers <= 0 || layers > MAX_FILE_LAYERS {
        out.err = ERR_BAD_LAYERS;
        return out;
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        lemma_mul_bounds(w as int, h as int, 0x2000, 0x2000);
    }
    let want = (w as u64) * (h as u64) * (BYTES_PER_PIXEL as u64);
    let avail = (total_len - HEADER_BYTES) as u64;
    if !rle && avail < want {
        out.err = ERR_TRUNCATED_PAIRS;
        out.err_avail = avail as i64;
        out.err_detail = want as i64;
        return out;
    }
    out.err = ERR_OK;
    out
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
    ensures
        out.err == ERR_OK ==> (
            1 <= out.w && out.w <= MAX_SIDE
            && 1 <= out.h && out.h <= MAX_SIDE
            && 1 <= out.layers && out.layers <= MAX_FILE_LAYERS
        ),
))]
pub fn parse_plt(raw: &[u8]) -> PltHeader {
    parse_plt_with_len(raw, raw.len())
}

/// `CResPLT::ReadRLEPLT`: interleaved byte-level RLE decode into `dst`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        true,
))]
pub fn unrle(src: &[u8], dst: &mut [u8]) -> Result<(), (PltErr, i64, i64)> {
    let mut s: usize = 0;
    let mut d: usize = 0;
    let dst_len = dst.len();
    while d < dst_len {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                d <= dst_len,
                dst_len == dst.len(),
                s <= src.len(),
            ]);
            verus_builtin::decreases(dst_len - d);
        });
        if s >= src.len() {
            return Err((PltErr::RleEndedEarly, d as i64, dst_len as i64));
        }
        let ctl = src[s];
        s = s + 1;
        let remain = dst_len - d;
        let raw_count = ((ctl & 0x7f) as usize) + 1;
        let count = if raw_count < remain { raw_count } else { remain };
        if (ctl & 0x80) != 0 {
            if s >= src.len() {
                return Err((PltErr::RleEndedOnRunByte, d as i64, dst_len as i64));
            }
            let val = src[s];
            s = s + 1;
            let mut k: usize = 0;
            while k < count {
                #[cfg(verus_keep_ghost)]
                verus_builtin_macros::verus_proof_expr!({
                    verus_builtin::invariant([
                        k <= count,
                        d + count <= dst.len(),
                        dst.len() == dst_len,
                    ]);
                    verus_builtin::decreases(count - k);
                });
                dst[d + k] = val;
                k = k + 1;
            }
        } else {
            if count > src.len() - s {
                return Err((PltErr::RleLiteralOverrun, count as i64, dst_len as i64));
            }
            let mut k: usize = 0;
            while k < count {
                #[cfg(verus_keep_ghost)]
                verus_builtin_macros::verus_proof_expr!({
                    verus_builtin::invariant([
                        k <= count,
                        s + count <= src.len(),
                        d + count <= dst.len(),
                        dst.len() == dst_len,
                    ]);
                    verus_builtin::decreases(count - k);
                });
                dst[d + k] = src[s + k];
                k = k + 1;
            }
            s = s + count;
        }
        d = d + count;
    }
    Ok(())
}

/// Bitmask of layers (< 10) referenced by `(intensity, layer)` pairs, plus the maximum layer seen.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        true,
))]
pub fn layer_mask_and_max(pairs: &[u8]) -> (i32, u8) {
    let mut mask: i32 = 0;
    let mut max_layer: u8 = 0;
    let mut i: usize = 1;
    while i < pairs.len() {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                1 <= i,
                i <= pairs.len() + 1,
            ]);
            verus_builtin::decreases(pairs.len() + 1 - i);
        });
        let layer = pairs[i];
        if (layer as usize) < LAYERS {
            mask = mask | (1i32 << (layer as u32));
        }
        if layer > max_layer {
            max_layer = layer;
        }
        if pairs.len() - i <= BYTES_PER_PIXEL {
            break;
        }
        i = i + BYTES_PER_PIXEL;
    }
    (mask, max_layer)
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        true,
))]
fn reduce_2x2(
    a: (u8, u8),
    b: (u8, u8),
    c: (u8, u8),
    e: (u8, u8),
    parity: usize,
) -> (u8, u8) {
    let s0 = a;
    let s1 = b;
    let s2 = c;
    let s3 = e;
    let mut best = s0.1;
    let mut best_n: u32 = 0;
    let mut idx: usize = 0;
    while idx < 4 {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                idx <= 4,
                best_n <= 4,
                idx > 0 ==> best_n >= 1,
                best == s0.1 || best == s1.1 || best == s2.1 || best == s3.1,
            ]);
            verus_builtin::decreases(4 - idx);
        });
        let cand = if idx == 0 {
            s0.1
        } else if idx == 1 {
            s1.1
        } else if idx == 2 {
            s2.1
        } else {
            s3.1
        };
        let n = (if s0.1 == cand { 1u32 } else { 0u32 })
            + (if s1.1 == cand { 1u32 } else { 0u32 })
            + (if s2.1 == cand { 1u32 } else { 0u32 })
            + (if s3.1 == cand { 1u32 } else { 0u32 });
        if n > best_n {
            best = cand;
            best_n = n;
        } else if n == best_n && cand != best {
            let prefer = if cand < best { parity == 0 } else { parity != 0 };
            if prefer {
                best = cand;
            }
        }
        idx = idx + 1;
    }
    let mut sum: u32 = 0;
    let mut cnt: u32 = 0;
    if s0.1 == best { sum = sum + (s0.0 as u32); cnt = cnt + 1; }
    if s1.1 == best { sum = sum + (s1.0 as u32); cnt = cnt + 1; }
    if s2.1 == best { sum = sum + (s2.0 as u32); cnt = cnt + 1; }
    if s3.1 == best { sum = sum + (s3.0 as u32); cnt = cnt + 1; }
    // `best` is one of s0.1..s3.1, so `1 <= cnt <= 4` and `sum <= 4 * 255`.
    let inten = ((sum + (cnt / 2)) / cnt) as u8;
    (inten, best)
}

/// Build the PLT majority-layer / mean-intensity mip chain in place in `chain`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        true,
))]
pub fn build_mips(chain: &mut [u8], w_in: i32, h_in: i32, levels: i32) -> bool {
    if w_in <= 0 || h_in <= 0 || w_in > MAX_SIDE || h_in > MAX_SIDE || levels <= 0 {
        return false;
    }
    let need_i64 = chain_bytes(w_in, h_in, levels);
    if need_i64 < 0 || (need_i64 as u64) > (usize::MAX as u64) {
        return false;
    }
    let need = need_i64 as usize;
    if chain.len() < need {
        return false;
    }
    let lim = if (levels as usize) < MAX_LEVELS {
        levels as usize
    } else {
        MAX_LEVELS
    };
    let mut w = w_in;
    let mut h = h_in;
    let mut src_tex: usize = 0;
    let mut lv: usize = 1;
    while lv < lim {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                1 <= lv && lv <= lim,
                lim <= MAX_LEVELS,
                1 <= w && w <= MAX_SIDE,
                1 <= h && h <= MAX_SIDE,
                (need as nat) <= (chain.len() as nat),
                chain.len() == old(chain).len(),
                (src_tex as nat) + spec_chain_texels(w, h, (lim - lv + 1) as usize) == spec_chain_texels(w_in, h_in, lim),
                (need as nat) == 2nat * spec_chain_texels(w_in, h_in, lim),
            ]);
            verus_builtin::decreases(lim - lv);
        });
        let sw = w as usize;
        let sh = h as usize;
        #[cfg(verus_keep_ghost)]
        proof! {
            lemma_half_side(w);
            lemma_half_side(h);
            lemma_mul_bounds(sw as int, sh as int, 0x2000, 0x2000);
        }
        let nw = if (w >> 1) < 1 { 1 } else { w >> 1 };
        let nh = if (h >> 1) < 1 { 1 } else { h >> 1 };
        let dw = nw as usize;
        let dh = nh as usize;
        let dst_tex = src_tex + sw * sh;
        #[cfg(verus_keep_ghost)]
        proof! {
            lemma_mul_bounds(dw as int, dh as int, 0x2000, 0x2000);
            assert(nw == spec_half(w) && nh == spec_half(h));
            assert(spec_chain_texels(w, h, (lim - lv + 1) as usize)
                == (sw as nat) * (sh as nat) + spec_chain_texels(nw, nh, (lim - lv) as usize));
            assert(spec_chain_texels(nw, nh, (lim - lv) as usize) >= (dw as nat) * (dh as nat));
            assert(2 * (dst_tex + dw * dh) <= chain.len());
            assert(dw == 1 || 2 * dw <= sw) by (nonlinear_arith)
                requires 1 <= sw <= 0x2000, dw == if (sw / 2) < 1 { 1 } else { sw / 2 };
            assert(dh == 1 || 2 * dh <= sh) by (nonlinear_arith)
                requires 1 <= sh <= 0x2000, dh == if (sh / 2) < 1 { 1 } else { sh / 2 };
        }
        w = nw;
        h = nh;
        let mut y: usize = 0;
        while y < dh {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    y <= dh,
                    1 <= sw && sw <= 0x2000,
                    1 <= sh && sh <= 0x2000,
                    1 <= dw && dw <= 0x2000,
                    1 <= dh && dh <= 0x2000,
                    dw == 1 || 2 * dw <= sw,
                    dh == 1 || 2 * dh <= sh,
                    dst_tex == src_tex + sw * sh,
                    chain.len() == old(chain).len(),
                    2 * (dst_tex + dw * dh) <= chain.len(),
                ]);
                verus_builtin::decreases(dh - y);
            });
            let y0 = y * 2;
            let y1 = if y0 + 1 < sh - 1 { y0 + 1 } else { sh - 1 };
            let mut x: usize = 0;
            while x < dw {
                #[cfg(verus_keep_ghost)]
                verus_builtin_macros::verus_proof_expr!({
                    verus_builtin::invariant([
                        x <= dw,
                        y < dh,
                        y0 < sh,
                        y1 < sh,
                        1 <= sw && sw <= 0x2000,
                        1 <= sh && sh <= 0x2000,
                        1 <= dw && dw <= 0x2000,
                        1 <= dh && dh <= 0x2000,
                        dw == 1 || 2 * dw <= sw,
                        dst_tex == src_tex + sw * sh,
                        chain.len() == old(chain).len(),
                        2 * (dst_tex + dw * dh) <= chain.len(),
                    ]);
                    verus_builtin::decreases(dw - x);
                });
                let x0 = x * 2;
                let x1 = if x0 + 1 < sw - 1 { x0 + 1 } else { sw - 1 };
                #[cfg(verus_keep_ghost)]
                proof! {
                    assert(y0 * sw + x0 < sw * sh) by (nonlinear_arith)
                        requires y0 < sh, x0 < sw, 1 <= sw <= 0x2000, 1 <= sh <= 0x2000;
                    assert(y0 * sw + x1 < sw * sh) by (nonlinear_arith)
                        requires y0 < sh, x1 < sw, 1 <= sw <= 0x2000, 1 <= sh <= 0x2000;
                    assert(y1 * sw + x0 < sw * sh) by (nonlinear_arith)
                        requires y1 < sh, x0 < sw, 1 <= sw <= 0x2000, 1 <= sh <= 0x2000;
                    assert(y1 * sw + x1 < sw * sh) by (nonlinear_arith)
                        requires y1 < sh, x1 < sw, 1 <= sw <= 0x2000, 1 <= sh <= 0x2000;
                    assert(y * dw + x < dw * dh) by (nonlinear_arith)
                        requires y < dh, x < dw, 1 <= dw <= 0x2000, 1 <= dh <= 0x2000;
                }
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
                x = x + 1;
            }
            y = y + 1;
        }
        src_tex = dst_tex;
        lv = lv + 1;
    }
    true
}

/// First pixel index in `pairs` whose layer is `>= layers`, or `-1`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        true,
))]
pub fn plt_strays(pairs: &[u8], layers: i32) -> i32 {
    let mut i: usize = 1;
    while i < pairs.len() {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                1 <= i,
                i <= pairs.len() + 1,
            ]);
            verus_builtin::decreases(pairs.len() + 1 - i);
        });
        if (pairs[i] as i32) >= layers {
            return (i >> 1) as i32;
        }
        if pairs.len() - i <= BYTES_PER_PIXEL {
            break;
        }
        i = i + BYTES_PER_PIXEL;
    }
    -1
}

/// `ImageDecode` composite: map each `(intensity, layer)` pair through `palette` and `rows` into `dst`.
/// Checks every index and row shift before dereferencing so oversized or negative rows never overflow.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        true,
))]
pub fn decode_plt_composite(pairs: &[u8], palette: &[u8], rows: &[i32], dst: &mut [u32]) -> bool {
    if dst.len() > pairs.len() / BYTES_PER_PIXEL {
        return false;
    }
    let n = dst.len();
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n == dst.len(),
                n * 2 <= pairs.len(),
            ]);
            verus_builtin::decreases(n - i);
        });
        let inten = pairs[2 * i] as usize;
        let layer = pairs[2 * i + 1] as usize;
        if layer >= rows.len() {
            return false;
        }
        let row_raw = rows[layer];
        if row_raw < 0 {
            return false;
        }
        let row_u = row_raw as usize;
        if row_u > usize::MAX / PLT_ROW_BYTES {
            return false;
        }
        let row_off = row_u * PLT_ROW_BYTES;
        let inten_off = inten * 4;
        if row_off > palette.len() || inten_off > palette.len() - row_off {
            return false;
        }
        let at = row_off + inten_off;
        if 4 > palette.len() - at {
            return false;
        }
        dst[i] = read_u32_le_inbounds(palette, at);
        i = i + 1;
    }
    true
}

/// Single-texel CPU resolve matching `PltImage.Resolve`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        true,
))]
pub fn resolve_texel(master: &[u8], rows: &[u16], intensity: u8, layer: u8) -> u32 {
    if rows.is_empty() {
        return 0;
    }
    let last = rows.len() - 1;
    let l = if (layer as usize) < last { layer as usize } else { last };
    let row_off = (rows[l] as usize) * PLT_ROW_BYTES;
    let at = row_off + (intensity as usize) * 4;
    if at <= master.len() && 4 <= master.len() - at {
        read_u32_le_inbounds(master, at)
    } else {
        0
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
        assert!(unrle(&[0x83, 0xAA, 0x01, 1, 2], &mut dst).is_ok());
        assert_eq!(dst, [0xAA, 0xAA, 0xAA, 0xAA, 1, 2]);
        let mut small = [0u8; 4];
        assert!(unrle(&[0x89, 0x55], &mut small).is_ok());
        assert_eq!(small, [0x55; 4]);
        assert!(unrle(&[0x03, 1, 2], &mut small).is_err());
    }

    #[test]
    fn mips_majority_and_parity_tiebreak() {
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
    #[kani::unwind(10)]
    fn proof_plt_unrle_bounded() {
        let src: [u8; 8] = kani::any();
        let src_len: usize = kani::any();
        kani::assume(src_len <= src.len());
        let mut dst = [0u8; 8];
        let dst_len: usize = kani::any();
        kani::assume(dst_len <= dst.len());
        let _ = unrle(&src[..src_len], &mut dst[..dst_len]);
    }

    #[kani::proof]
    #[kani::unwind(5)]
    fn proof_plt_composite_safe() {
        let pairs: [u8; 4] = kani::any();
        let rows: [i32; 4] = kani::any();
        let pal = [0u8; 2 * PLT_ROW_BYTES];
        let mut dst = [0u32; 2];
        let n: usize = kani::any();
        kani::assume(n <= 2);
        let _ = decode_plt_composite(&pairs[..n * 2], &pal, &rows, &mut dst[..n]);
    }
}
