#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

/// Alpha at or below this is treated as transparent ("out") by coverage classification.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CUTOUT_AT: u8 = 2;

/// Alpha at or above this is treated as opaque ("in") by coverage classification.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OPAQUE_AT: u8 = 253;

/// Denominator for the soft-alpha floor: a texture is `Blended` once more than
/// `1 / SOFT_DENOM` (0.5%) of its texels carry fractional alpha.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SOFT_DENOM: u64 = 200;

/// Coverage verdicts matching `CX.Alloy.Db.TexCoverage` (`byte`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const COV_UNKNOWN: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const COV_OPAQUE: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const COV_CUTOUT: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const COV_BLENDED: u8 = 3;

/// Maximum raster byte count accepted by `of_raster` / `of_bc2` / `of_bc3` (`i32::MAX`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_RASTER_BYTES: u64 = 2_147_483_647;

#[cfg(verus_keep_ghost)]
verus! {
    pub open spec fn spec_is_soft(soft: int, total: int) -> bool {
        soft > total / 200
    }

    pub open spec fn spec_alpha_is_out(a: u8) -> bool {
        (a as int) <= 2
    }

    pub open spec fn spec_alpha_is_soft(a: u8) -> bool {
        2 < (a as int) && (a as int) < 253
    }

    pub open spec fn spec_alpha_is_in(a: u8) -> bool {
        (a as int) >= 253
    }

    pub open spec fn spec_bc3_ramp_entry(a0: u8, a1: u8, i: int) -> u8 {
        if i == 0 {
            a0
        } else if i == 1 {
            a1
        } else if a0 > a1 {
            (((8 - i) * (a0 as int) + (i - 1) * (a1 as int)) / 7) as u8
        } else if i < 6 {
            (((6 - i) * (a0 as int) + (i - 1) * (a1 as int)) / 5) as u8
        } else if i == 6 {
            0u8
        } else {
            255u8
        }
    }

    pub open spec fn spec_block_grid(side: u32) -> int {
        ((side as int) + 3) / 4
    }

    pub open spec fn spec_bcn_level_size(w: u32, h: u32, block_bytes: u32) -> int {
        spec_block_grid(w) * spec_block_grid(h) * (block_bytes as int)
    }

    /// Count of fractional-alpha texels in prefix `[0, k)` of an RGBA/strided raster.
    pub open spec fn spec_raster_soft_prefix(px: Seq<u8>, stride: int, k: int) -> int
        decreases k,
    {
        if k <= 0 {
            0
        } else {
            let prev = spec_raster_soft_prefix(px, stride, k - 1);
            let a = px[(k - 1) * stride + 3];
            if spec_alpha_is_soft(a) { prev + 1 } else { prev }
        }
    }

    /// Whether any texel in prefix `[0, k)` of a strided raster has alpha `<= CUTOUT_AT`.
    pub open spec fn spec_raster_any_out_prefix(px: Seq<u8>, stride: int, k: int) -> bool {
        exists|j: int| 0 <= j < k && spec_alpha_is_out(#[trigger] px[j * stride + 3])
    }

    proof fn lemma_bc3_ramp_bounds(a0: u8, a1: u8, i: int)
        requires
            2 <= i < 8,
        ensures
            a0 > a1 ==> 0 <= ((8 - i) * (a0 as int) + (i - 1) * (a1 as int)) / 7 <= 255,
            (a0 <= a1 && i < 6) ==> 0 <= ((6 - i) * (a0 as int) + (i - 1) * (a1 as int)) / 5 <= 255,
    {
        if a0 > a1 {
            assert((8 - i) * (a0 as int) + (i - 1) * (a1 as int) <= 7 * 255) by (nonlinear_arith)
                requires 2 <= i < 8, 0 <= (a0 as int) <= 255, 0 <= (a1 as int) <= 255;
            assert(0 <= (8 - i) * (a0 as int) + (i - 1) * (a1 as int)) by (nonlinear_arith)
                requires 2 <= i < 8, 0 <= (a0 as int) <= 255, 0 <= (a1 as int) <= 255;
        } else if i < 6 {
            assert((6 - i) * (a0 as int) + (i - 1) * (a1 as int) <= 5 * 255) by (nonlinear_arith)
                requires 2 <= i < 6, 0 <= (a0 as int) <= 255, 0 <= (a1 as int) <= 255;
            assert(0 <= (6 - i) * (a0 as int) + (i - 1) * (a1 as int)) by (nonlinear_arith)
                requires 2 <= i < 6, 0 <= (a0 as int) <= 255, 0 <= (a1 as int) <= 255;
        }
    }

    proof fn lemma_mul_u32_fits_u64(a: u32, b: u32)
        ensures
            (a as int) * (b as int) <= (u64::MAX as int),
    {
        assert((a as int) * (b as int) <= (u64::MAX as int)) by (nonlinear_arith)
            requires 0 <= (a as int) <= (u32::MAX as int), 0 <= (b as int) <= (u32::MAX as int);
    }

    proof fn lemma_texel_bits(t: usize)
        requires
            t < 16,
        ensures
            (t & 3usize) < 4usize,
            (t >> 2usize) < 4usize,
            (t >> 1usize) < 8usize,
    {
        assert((t & 3usize) < 4usize) by (bit_vector) requires t < 16usize;
        assert((t >> 2usize) < 4usize) by (bit_vector) requires t < 16usize;
        assert((t >> 1usize) < 8usize) by (bit_vector) requires t < 16usize;
    }

    proof fn lemma_bc3_index_mask(bits: u64, shift: u32)
        requires
            shift <= 45,
        ensures
            ((bits >> shift) & 7u64) < 8u64,
    {
        assert(((bits >> shift) & 7u64) < 8u64) by (bit_vector);
    }

    proof fn lemma_bc2_nibble_scale(byte: u8, hi: bool)
        ensures
            (if hi { (byte >> 4) as u32 } else { (byte & 15u8) as u32 }) * 17u32 <= 255u32,
    {
        if hi {
            assert((byte >> 4) <= 15u8) by (bit_vector);
        } else {
            assert((byte & 15u8) <= 15u8) by (bit_vector);
        }
    }

    proof fn lemma_soft_prefix_monotone(px: Seq<u8>, stride: int, a: int, b: int)
        requires
            0 <= a <= b,
        ensures
            spec_raster_soft_prefix(px, stride, a) <= spec_raster_soft_prefix(px, stride, b),
        decreases b - a,
    {
        if a < b {
            lemma_soft_prefix_monotone(px, stride, a, b - 1);
        }
    }
}

/// Does `soft` fractional-alpha texels out of `total` cross the `1 / SOFT_DENOM` soft-alpha floor?
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ret =>
    ensures
        ret == spec_is_soft(soft as int, total as int),
))]
#[inline]
pub fn is_soft(soft: u64, total: u64) -> bool {
    soft > total / SOFT_DENOM
}

/// Compute the 8-entry BC3/BC4 alpha ramp from endpoints `(a0, a1)`.
///
/// Mirrors `BcnDecode.AlphaBlock` and `TexScan.ScanDxt` bit-for-bit.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ret =>
    ensures
        ret[0] == a0,
        ret[1] == a1,
        forall|i: int| 0 <= i < 8 ==> #[trigger] ret[i] == spec_bc3_ramp_entry(a0, a1, i),
        a0 <= a1 ==> ret[6] == 0u8 && ret[7] == 255u8,
))]
#[inline]
pub fn bc3_alpha_ramp(a0: u8, a1: u8) -> [u8; 8] {
    let mut ramp = [0u8; 8];
    ramp[0] = a0;
    ramp[1] = a1;
    let a0i = a0 as u32;
    let a1i = a1 as u32;
    if a0 > a1 {
        let mut i: usize = 2;
        while i < 8 {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    2 <= i <= 8,
                    a0 > a1,
                    a0i == a0 as u32,
                    a1i == a1 as u32,
                    ramp[0] == a0,
                    ramp[1] == a1,
                    forall|j: int| 0 <= j < (i as int) ==> #[trigger] ramp[j] == spec_bc3_ramp_entry(a0, a1, j),
                ]);
                verus_builtin::decreases(8 - i);
            });
            #[cfg(verus_keep_ghost)]
            proof! {
                lemma_bc3_ramp_bounds(a0, a1, i as int);
            }
            let w0 = (8 - i) as u32;
            let w1 = (i - 1) as u32;
            ramp[i] = ((w0 * a0i + w1 * a1i) / 7) as u8;
            i += 1;
        }
    } else {
        let mut i: usize = 2;
        while i < 6 {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    2 <= i <= 6,
                    a0 <= a1,
                    a0i == a0 as u32,
                    a1i == a1 as u32,
                    ramp[0] == a0,
                    ramp[1] == a1,
                    forall|j: int| 0 <= j < (i as int) ==> #[trigger] ramp[j] == spec_bc3_ramp_entry(a0, a1, j),
                ]);
                verus_builtin::decreases(6 - i);
            });
            #[cfg(verus_keep_ghost)]
            proof! {
                lemma_bc3_ramp_bounds(a0, a1, i as int);
            }
            let w0 = (6 - i) as u32;
            let w1 = (i - 1) as u32;
            ramp[i] = ((w0 * a0i + w1 * a1i) / 5) as u8;
            i += 1;
        }
        ramp[6] = 0;
        ramp[7] = 255;
    }
    ramp
}

/// Unpack the 48-bit LSB-first alpha index word from a BC3/BC4 alpha block at `blocks[off .. off + 8]`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    requires
        off + 8 <= blocks.len(),
))]
#[inline]
pub fn bc3_alpha_bits(blocks: &[u8], off: usize) -> u64 {
    let mut bits: u64 = 0;
    let mut i: usize = 0;
    while i < 6 {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= 6,
                off + 8 <= blocks.len(),
            ]);
            verus_builtin::decreases(6 - i);
        });
        let b = blocks[off + 2 + i] as u64;
        let shift = (8 * i) as u32;
        bits |= b << shift;
        i += 1;
    }
    bits
}

/// Look up texel `t` (`0..16`) in a decoded BC3/BC4 alpha ramp and 48-bit index word.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ret =>
    requires
        t < 16,
    ensures
        ret == ramp[((bits >> ((3 * t) as u32)) & 7u64) as int],
))]
#[inline]
pub fn bc3_alpha_at(ramp: &[u8; 8], bits: u64, t: usize) -> u8 {
    let shift = (3 * t) as u32;
    #[cfg(verus_keep_ghost)]
    proof! {
        lemma_bc3_index_mask(bits, shift);
    }
    let idx = ((bits >> shift) & 7u64) as usize;
    ramp[idx]
}

/// Checked byte size of one BCn mip level: `ceil(w/4) * ceil(h/4) * block_bytes`.
///
/// Returns `None` if `w == 0`, `h == 0`, `block_bytes == 0`, or the result overflows `u64` or `usize`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ret =>
    ensures
        match ret {
            Some(sz) => w > 0 && h > 0 && block_bytes > 0
                && (sz as int) == spec_bcn_level_size(w, h, block_bytes)
                && (sz as int) > 0,
            None => w == 0 || h == 0 || block_bytes == 0
                || spec_bcn_level_size(w, h, block_bytes) > (usize::MAX as int),
        },
))]
#[inline]
pub fn bcn_level_size(w: u32, h: u32, block_bytes: u32) -> Option<usize> {
    if w == 0 || h == 0 || block_bytes == 0 {
        return None;
    }
    let bw = ((w as u64) + 3) / 4;
    let bh = ((h as u64) + 3) / 4;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((bw as int) * (bh as int) <= (u64::MAX as int)) by (nonlinear_arith)
            requires 1 <= (bw as int) <= 1_073_741_824, 1 <= (bh as int) <= 1_073_741_824;
        assert((bw as int) * (bh as int) >= 1) by (nonlinear_arith)
            requires (bw as int) >= 1, (bh as int) >= 1;
    }
    let blocks = bw * bh;
    let bb = block_bytes as u64;
    let limit = (usize::MAX as u64) / bb;
    if blocks > limit {
        #[cfg(verus_keep_ghost)]
        proof! {
            assert((blocks as int) * (bb as int) > (usize::MAX as int)) by (nonlinear_arith)
                requires bb > 0, limit == (usize::MAX as u64) / bb, blocks > limit;
        }
        return None;
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((blocks as int) * (bb as int) <= (usize::MAX as int)) by (nonlinear_arith)
            requires bb > 0, limit == (usize::MAX as u64) / bb, blocks <= limit;
        assert((blocks as int) * (bb as int) > 0) by (nonlinear_arith)
            requires blocks >= 1, bb >= 1;
    }
    let total = blocks * bb;
    Some(total as usize)
}

/// Coverage verdict for a decoded raster (`stride` bytes per texel, alpha at offset `+3`).
///
/// Mirrors `TexCoverageOf.OfRaster`:
/// - `stride < 4` => `COV_OPAQUE` (no alpha channel).
/// - `w == 0 || h == 0` or buffer shorter than `w * h * stride` => `COV_UNKNOWN`.
/// - More than `(w * h) / 200` fractional texels (`2 < a < 253`) => `COV_BLENDED`.
/// - Otherwise any texel with `a <= 2` => `COV_CUTOUT`; else `COV_OPAQUE`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ret =>
    ensures
        ret == COV_UNKNOWN || ret == COV_OPAQUE || ret == COV_CUTOUT || ret == COV_BLENDED,
        stride < 4 ==> ret == COV_OPAQUE,
        (stride >= 4 && (w == 0 || h == 0)) ==> ret == COV_UNKNOWN,
        (stride >= 4 && w > 0 && h > 0
            && (w as int) * (h as int) * (stride as int) > (px.len() as int))
            ==> ret == COV_UNKNOWN,
        (stride >= 4 && w > 0 && h > 0
            && (w as int) * (h as int) * (stride as int) <= (px.len() as int))
            ==> {
                let n = (w as int) * (h as int);
                let total_soft = spec_raster_soft_prefix(px@, stride as int, n);
                let any_out = spec_raster_any_out_prefix(px@, stride as int, n);
                &&& (ret == COV_BLENDED <==> spec_is_soft(total_soft, n))
                &&& (ret == COV_CUTOUT <==> (!spec_is_soft(total_soft, n) && any_out))
                &&& (ret == COV_OPAQUE <==> (!spec_is_soft(total_soft, n) && !any_out))
            },
))]
pub fn of_raster(px: &[u8], w: u32, h: u32, stride: u32) -> u8 {
    if stride < 4 {
        return COV_OPAQUE;
    }
    if w == 0 || h == 0 {
        return COV_UNKNOWN;
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        lemma_mul_u32_fits_u64(w, h);
    }
    let n: u64 = (w as u64) * (h as u64);
    let stride64: u64 = stride as u64;
    let len64: u64 = px.len() as u64;
    let max_n = len64 / stride64;
    if n > max_n {
        #[cfg(verus_keep_ghost)]
        proof! {
            assert((n as int) * (stride64 as int) > (len64 as int)) by (nonlinear_arith)
                requires stride64 >= 4, max_n == len64 / stride64, n > max_n;
        }
        return COV_UNKNOWN;
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((n as int) * (stride64 as int) <= (len64 as int)) by (nonlinear_arith)
            requires stride64 >= 4, max_n == len64 / stride64, n <= max_n;
    }
    let limit: u64 = n / SOFT_DENOM;
    let mut any_out = false;
    let mut soft: u64 = 0;
    let mut i: u64 = 0;
    let mut blended = false;
    while i < n && !blended {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n == (w as u64) * (h as u64),
                stride >= 4,
                stride64 == stride as u64,
                len64 == px.len() as u64,
                (n as int) * (stride as int) <= (px.len() as int),
                limit == n / SOFT_DENOM,
                (soft as int) == spec_raster_soft_prefix(px@, stride as int, i as int),
                (soft as int) <= (i as int),
                any_out == spec_raster_any_out_prefix(px@, stride as int, i as int),
                blended ==> soft > limit,
                !blended ==> soft <= limit,
            ]);
            verus_builtin::decreases((n - i, if blended { 0int } else { 1int }));
        });
        #[cfg(verus_keep_ghost)]
        proof! {
            assert((i as int) * (stride64 as int) + 3 < (n as int) * (stride64 as int)) by (nonlinear_arith)
                requires 0 <= (i as int) < (n as int), stride64 >= 4;
        }
        let idx = (i * stride64 + 3) as usize;
        let a = px[idx];
        if a >= OPAQUE_AT {
            // opaque
        } else if a > CUTOUT_AT {
            soft += 1;
            if soft > limit {
                blended = true;
            }
        } else {
            any_out = true;
        }
        i += 1;
    }
    if blended {
        #[cfg(verus_keep_ghost)]
        proof! {
            lemma_soft_prefix_monotone(px@, stride as int, i as int, n as int);
        }
        return COV_BLENDED;
    }
    if any_out { COV_CUTOUT } else { COV_OPAQUE }
}

/// Coverage verdict for a BC2 level 0 directly from its 4-bit alpha blocks (zero scratch allocation).
///
/// Each 16-byte BC2 block begins with 8 bytes of 16 little-endian 4-bit alpha nibbles;
/// each nibble widens by `* 17`, matching `BcnDecode.S3tc`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ret =>
    ensures
        ret == COV_UNKNOWN || ret == COV_OPAQUE || ret == COV_CUTOUT || ret == COV_BLENDED,
        (w == 0 || h == 0) ==> ret == COV_UNKNOWN,
))]
pub fn of_bc2(blocks: &[u8], w: u32, h: u32) -> u8 {
    if w == 0 || h == 0 {
        return COV_UNKNOWN;
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        lemma_mul_u32_fits_u64(w, h);
    }
    let n: u64 = (w as u64) * (h as u64);
    if n > MAX_RASTER_BYTES / 4 {
        return COV_UNKNOWN;
    }
    let need = match bcn_level_size(w, h, 16) {
        Some(v) => v,
        None => return COV_UNKNOWN,
    };
    if blocks.len() < need {
        return COV_UNKNOWN;
    }
    let bw: u64 = ((w as u64) + 3) / 4;
    let bh: u64 = ((h as u64) + 3) / 4;
    let limit: u64 = n / SOFT_DENOM;
    let mut any_out = false;
    let mut soft: u64 = 0;
    let mut by: u64 = 0;
    while by < bh {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                by <= bh,
                bw == ((w as u64) + 3) / 4,
                bh == ((h as u64) + 3) / 4,
                (bw as int) * (bh as int) * 16 == (need as int),
                blocks.len() >= need,
                soft <= limit,
                limit == n / SOFT_DENOM,
                n == (w as u64) * (h as u64),
                n <= MAX_RASTER_BYTES / 4,
            ]);
            verus_builtin::decreases(bh - by);
        });
        let mut bx: u64 = 0;
        while bx < bw {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    by < bh,
                    bx <= bw,
                    bw == ((w as u64) + 3) / 4,
                    bh == ((h as u64) + 3) / 4,
                    (bw as int) * (bh as int) * 16 == (need as int),
                    blocks.len() >= need,
                    soft <= limit,
                    limit == n / SOFT_DENOM,
                    n == (w as u64) * (h as u64),
                    n <= MAX_RASTER_BYTES / 4,
                ]);
                verus_builtin::decreases(bw - bx);
            });
            #[cfg(verus_keep_ghost)]
            proof! {
                assert((by as int) * (bw as int) + (bx as int) < (bw as int) * (bh as int)) by (nonlinear_arith)
                    requires 0 <= (by as int) < (bh as int), 0 <= (bx as int) < (bw as int);
            }
            let block_off = ((by * bw + bx) * 16) as usize;
            let mut t: usize = 0;
            while t < 16 {
                #[cfg(verus_keep_ghost)]
                verus_builtin_macros::verus_proof_expr!({
                    verus_builtin::invariant([
                        t <= 16,
                        bx < bw,
                        by < bh,
                        bw == ((w as u64) + 3) / 4,
                        bh == ((h as u64) + 3) / 4,
                        block_off + 16 <= blocks.len(),
                        soft <= limit,
                        limit == n / SOFT_DENOM,
                        n <= MAX_RASTER_BYTES / 4,
                    ]);
                    verus_builtin::decreases(16 - t);
                });
                #[cfg(verus_keep_ghost)]
                proof! {
                    lemma_texel_bits(t);
                }
                let tx = (t & 3) as u64;
                let ty = (t >> 2) as u64;
                if bx * 4 + tx < (w as u64) && by * 4 + ty < (h as u64) {
                    let byte = blocks[block_off + (t >> 1)];
                    let hi = (t & 1) != 0;
                    #[cfg(verus_keep_ghost)]
                    proof! {
                        lemma_bc2_nibble_scale(byte, hi);
                    }
                    let nib: u32 = if hi { (byte >> 4) as u32 } else { (byte & 15u8) as u32 };
                    let a = (nib * 17u32) as u8;
                    if a >= OPAQUE_AT {
                        // opaque
                    } else if a > CUTOUT_AT {
                        soft += 1;
                        if soft > limit {
                            return COV_BLENDED;
                        }
                    } else {
                        any_out = true;
                    }
                }
                t += 1;
            }
            bx += 1;
        }
        by += 1;
    }
    if any_out { COV_CUTOUT } else { COV_OPAQUE }
}

/// Coverage verdict for a BC3 level 0 directly from its alpha blocks (zero scratch allocation).
///
/// Mirrors `TexCoverageOf.OfBc3` bit-for-bit.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ret =>
    ensures
        ret == COV_UNKNOWN || ret == COV_OPAQUE || ret == COV_CUTOUT || ret == COV_BLENDED,
        (w == 0 || h == 0) ==> ret == COV_UNKNOWN,
))]
pub fn of_bc3(blocks: &[u8], w: u32, h: u32) -> u8 {
    if w == 0 || h == 0 {
        return COV_UNKNOWN;
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        lemma_mul_u32_fits_u64(w, h);
    }
    let n: u64 = (w as u64) * (h as u64);
    if n > MAX_RASTER_BYTES / 4 {
        return COV_UNKNOWN;
    }
    let need = match bcn_level_size(w, h, 16) {
        Some(v) => v,
        None => return COV_UNKNOWN,
    };
    if blocks.len() < need {
        return COV_UNKNOWN;
    }
    let bw: u64 = ((w as u64) + 3) / 4;
    let bh: u64 = ((h as u64) + 3) / 4;
    let limit: u64 = n / SOFT_DENOM;
    let mut any_out = false;
    let mut soft: u64 = 0;
    let mut by: u64 = 0;
    while by < bh {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                by <= bh,
                bw == ((w as u64) + 3) / 4,
                bh == ((h as u64) + 3) / 4,
                (bw as int) * (bh as int) * 16 == (need as int),
                blocks.len() >= need,
                soft <= limit,
                limit == n / SOFT_DENOM,
                n == (w as u64) * (h as u64),
                n <= MAX_RASTER_BYTES / 4,
            ]);
            verus_builtin::decreases(bh - by);
        });
        let mut bx: u64 = 0;
        while bx < bw {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    by < bh,
                    bx <= bw,
                    bw == ((w as u64) + 3) / 4,
                    bh == ((h as u64) + 3) / 4,
                    (bw as int) * (bh as int) * 16 == (need as int),
                    blocks.len() >= need,
                    soft <= limit,
                    limit == n / SOFT_DENOM,
                    n == (w as u64) * (h as u64),
                    n <= MAX_RASTER_BYTES / 4,
                ]);
                verus_builtin::decreases(bw - bx);
            });
            #[cfg(verus_keep_ghost)]
            proof! {
                assert((by as int) * (bw as int) + (bx as int) < (bw as int) * (bh as int)) by (nonlinear_arith)
                    requires 0 <= (by as int) < (bh as int), 0 <= (bx as int) < (bw as int);
            }
            let block_off = ((by * bw + bx) * 16) as usize;
            let ramp = bc3_alpha_ramp(blocks[block_off], blocks[block_off + 1]);
            let bits = bc3_alpha_bits(blocks, block_off);
            let mut t: usize = 0;
            while t < 16 {
                #[cfg(verus_keep_ghost)]
                verus_builtin_macros::verus_proof_expr!({
                    verus_builtin::invariant([
                        t <= 16,
                        bx < bw,
                        by < bh,
                        bw == ((w as u64) + 3) / 4,
                        bh == ((h as u64) + 3) / 4,
                        soft <= limit,
                        limit == n / SOFT_DENOM,
                        n <= MAX_RASTER_BYTES / 4,
                    ]);
                    verus_builtin::decreases(16 - t);
                });
                #[cfg(verus_keep_ghost)]
                proof! {
                    lemma_texel_bits(t);
                }
                let tx = (t & 3) as u64;
                let ty = (t >> 2) as u64;
                if bx * 4 + tx < (w as u64) && by * 4 + ty < (h as u64) {
                    let a = bc3_alpha_at(&ramp, bits, t);
                    if a >= OPAQUE_AT {
                        // opaque
                    } else if a > CUTOUT_AT {
                        soft += 1;
                        if soft > limit {
                            return COV_BLENDED;
                        }
                    } else {
                        any_out = true;
                    }
                }
                t += 1;
            }
            bx += 1;
        }
        by += 1;
    }
    if any_out { COV_CUTOUT } else { COV_OPAQUE }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    fn rgba_from_alphas(alphas: &[u8]) -> alloc::vec::Vec<u8> {
        let mut b = vec![0u8; alphas.len() * 4];
        for (i, &a) in alphas.iter().enumerate() {
            b[i * 4 + 3] = a;
        }
        b
    }

    #[test]
    fn raster_verdicts_and_tolerances() {
        assert_eq!(of_raster(&rgba_from_alphas(&[255, 255, 255, 255]), 2, 2, 4), COV_OPAQUE);
        assert_eq!(of_raster(&rgba_from_alphas(&[255, 0, 255, 0]), 2, 2, 4), COV_CUTOUT);
        assert_eq!(of_raster(&rgba_from_alphas(&[255, 128, 255, 255]), 2, 2, 4), COV_BLENDED);
        assert_eq!(of_raster(&rgba_from_alphas(&[255, 254, 253, 2]), 2, 2, 4), COV_CUTOUT);
        assert_eq!(of_raster(&rgba_from_alphas(&[255, 252, 255, 255]), 2, 2, 4), COV_BLENDED);
        assert_eq!(of_raster(&rgba_from_alphas(&[3, 3, 3, 3]), 2, 2, 4), COV_BLENDED);
        assert_eq!(of_raster(&[0u8; 4], 2, 2, 1), COV_OPAQUE);
        assert_eq!(of_raster(&[0u8; 12], 2, 2, 3), COV_OPAQUE);
        assert_eq!(of_raster(&rgba_from_alphas(&[255]), 4, 4, 4), COV_UNKNOWN);
        assert_eq!(of_raster(&[], 0, 4, 4), COV_UNKNOWN);

        let mut noisy = vec![0u8; 32 * 32];
        for a in &mut noisy[512..] {
            *a = 255;
        }
        noisy[0] = 128;
        assert_eq!(of_raster(&rgba_from_alphas(&noisy), 32, 32, 4), COV_CUTOUT);
        for a in &mut noisy[..10] {
            *a = 128;
        }
        assert_eq!(of_raster(&rgba_from_alphas(&noisy), 32, 32, 4), COV_BLENDED);
    }

    #[test]
    fn bc2_and_bc3_verdicts() {
        let mut bc2 = [0u8; 16];
        bc2[..8].fill(0xFF);
        assert_eq!(of_bc2(&bc2, 4, 4), COV_OPAQUE);
        bc2[0] = 0x0F;
        assert_eq!(of_bc2(&bc2, 4, 4), COV_CUTOUT);
        bc2[0] = 0x8F;
        assert_eq!(of_bc2(&bc2, 4, 4), COV_BLENDED);
        // Non-4x4 edge clipping: 1x1 only looks at texel 0 (low nibble of byte 0).
        bc2[0] = 0x8F; // texel 0 = 0xF (255), texel 1 = 0x8 (136)
        assert_eq!(of_bc2(&bc2, 1, 1), COV_OPAQUE);

        let mut bc3 = [0u8; 16];
        bc3[0] = 255;
        bc3[1] = 255;
        assert_eq!(of_bc3(&bc3, 4, 4), COV_OPAQUE);
        bc3[0] = 255;
        bc3[1] = 0;
        bc3[2..8].copy_from_slice(&[0x49, 0x92, 0x24, 0x49, 0x92, 0x24]);
        assert_eq!(of_bc3(&bc3, 4, 4), COV_CUTOUT);
        bc3[2..8].copy_from_slice(&[0x92, 0x24, 0x49, 0x92, 0x24, 0x49]);
        assert_eq!(of_bc3(&bc3, 4, 4), COV_BLENDED);
        assert_eq!(of_bc3(&[0u8; 4], 4, 4), COV_UNKNOWN);
    }
}
