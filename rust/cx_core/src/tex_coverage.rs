#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

/// Alpha at or below this is treated as transparent ("out") by coverage classification.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CUTOUT_AT: u8 = 2;

/// Alpha at or above this is treated as opaque ("in") by coverage classification.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OPAQUE_AT: u8 = 253;

/// Alpha at or below this counts as a cutout/shadow hole (`51 / 255 ~= 0.2`, matching `TexScan`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const HOLE_AT: u8 = 51;

/// Alpha strictly below this and above `HOLE_AT` counts as graded alpha (matching `TexScan`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GRADED_OPAQUE_AT: u8 = 245;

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

    pub open spec fn spec_alpha_is_hole(a: u8) -> bool {
        (a as int) <= 51
    }

    pub open spec fn spec_alpha_is_graded(a: u8) -> bool {
        51 < (a as int) && (a as int) < 245
    }

    pub open spec fn spec_quantize_u8(count: int, total: int) -> int {
        (count * 255 + total / 2) / total
    }

    pub open spec fn spec_pack_stats(verdict: u8, holes: u8, graded: u8) -> u32 {
        (verdict as u32) | (((holes as u32) << 8u32) | ((graded as u32) << 16u32))
    }

    pub open spec fn spec_min(a: int, b: int) -> int {
        if a <= b { a } else { b }
    }

    pub open spec fn spec_clip4(limit: int, b: int) -> int {
        spec_min(4, limit - b * 4)
    }

    pub open spec fn spec_rows_seen(w: int, h: int, by: int) -> int {
        spec_min(by * 4, h) * w
    }

    pub open spec fn spec_cols_seen(w: int, h: int, by: int, bx: int) -> int {
        spec_clip4(h, by) * spec_min(bx * 4, w)
    }

    pub open spec fn spec_in_block_seen(t: int, bw: int, bh: int) -> int {
        spec_min(t / 4, bh) * bw + if t / 4 < bh { spec_min(t % 4, bw) } else { 0 }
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

    /// Count of hole texels (`a <= HOLE_AT`) in prefix `[0, k)` of a strided raster.
    pub open spec fn spec_raster_holes_prefix(px: Seq<u8>, stride: int, k: int) -> int
        decreases k,
    {
        if k <= 0 {
            0
        } else {
            let prev = spec_raster_holes_prefix(px, stride, k - 1);
            let a = px[(k - 1) * stride + 3];
            if spec_alpha_is_hole(a) { prev + 1 } else { prev }
        }
    }

    /// Count of graded-alpha texels (`HOLE_AT < a < GRADED_OPAQUE_AT`) in prefix `[0, k)` of a strided raster.
    pub open spec fn spec_raster_graded_prefix(px: Seq<u8>, stride: int, k: int) -> int
        decreases k,
    {
        if k <= 0 {
            0
        } else {
            let prev = spec_raster_graded_prefix(px, stride, k - 1);
            let a = px[(k - 1) * stride + 3];
            if spec_alpha_is_graded(a) { prev + 1 } else { prev }
        }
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
            (t & 3usize) == (t % 4usize),
            (t >> 2usize) == (t / 4usize),
    {
        assert((t & 3usize) < 4usize) by (bit_vector) requires t < 16usize;
        assert((t >> 2usize) < 4usize) by (bit_vector) requires t < 16usize;
        assert((t >> 1usize) < 8usize) by (bit_vector) requires t < 16usize;
        assert((t & 3usize) == (t % 4usize)) by (bit_vector) requires t < 16usize;
        assert((t >> 2usize) == (t / 4usize)) by (bit_vector) requires t < 16usize;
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

    proof fn lemma_in_block_seen_zero(bw: int, bh: int)
        requires
            1 <= bw,
            1 <= bh,
        ensures
            spec_in_block_seen(0, bw, bh) == 0,
    {
        assert(0int / 4int == 0int && 0int % 4int == 0int);
        assert(spec_min(0int, bh) == 0int);
        assert(spec_min(0int, bw) == 0int);
        assert(0int * bw == 0int) by (nonlinear_arith);
    }

    proof fn lemma_in_block_seen_step(t: int, bw: int, bh: int)
        requires
            0 <= t < 16,
            1 <= bw <= 4,
            1 <= bh <= 4,
        ensures
            spec_in_block_seen(t + 1, bw, bh)
                == spec_in_block_seen(t, bw, bh) + if t % 4 < bw && t / 4 < bh { 1int } else { 0int },
    {
        if t % 4 < 3 {
            assert((t + 1) / 4 == t / 4 && (t + 1) % 4 == t % 4 + 1);
        } else {
            assert(t % 4 == 3 && (t + 1) / 4 == t / 4 + 1 && (t + 1) % 4 == 0);
            let r = t / 4;
            if r < bh {
                assert(spec_min(r, bh) == r);
                assert(spec_min(r + 1, bh) == r + 1);
                assert((r + 1) * bw == r * bw + bw) by (nonlinear_arith);
            }
        }
    }

    proof fn lemma_in_block_seen_end(bw: int, bh: int)
        requires
            1 <= bw <= 4,
            1 <= bh <= 4,
        ensures
            spec_in_block_seen(16, bw, bh) == bw * bh,
    {
        assert(bw * bh == bh * bw) by (nonlinear_arith);
    }

    proof fn lemma_in_block_seen_bound(t: int, bw: int, bh: int)
        requires
            0 <= t <= 16,
            1 <= bw <= 4,
            1 <= bh <= 4,
        ensures
            spec_in_block_seen(t, bw, bh) <= bw * bh,
    {
        if t / 4 < bh {
            assert(spec_min(t / 4, bh) <= bh - 1);
            assert(spec_min(t % 4, bw) <= bw);
            assert(spec_min(t / 4, bh) * bw + spec_min(t % 4, bw) <= bh * bw) by (nonlinear_arith)
                requires
                    spec_min(t / 4, bh) <= bh - 1,
                    spec_min(t % 4, bw) <= bw,
                    1 <= bw <= 4,
                    1 <= bh <= 4;
        }
        assert(bh * bw == bw * bh) by (nonlinear_arith);
    }

    proof fn lemma_cols_seen_step(w: int, h: int, by: int, bx: int)
        requires
            w >= 1,
            h >= 1,
            0 <= by < (h + 3) / 4,
            0 <= bx < (w + 3) / 4,
        ensures
            1 <= spec_clip4(w, bx) <= 4,
            1 <= spec_clip4(h, by) <= 4,
            spec_cols_seen(w, h, by, bx) + spec_clip4(w, bx) * spec_clip4(h, by)
                == spec_cols_seen(w, h, by, bx + 1),
            spec_rows_seen(w, h, by) + spec_cols_seen(w, h, by, bx + 1) <= w * h,
    {
        let bw_clip = spec_clip4(w, bx);
        let bh_clip = spec_clip4(h, by);
        assert(by * 4 < h);
        assert(bx * 4 < w);
        assert(spec_min(bx * 4, w) == bx * 4);
        assert(spec_min((bx + 1) * 4, w) == bx * 4 + bw_clip);
        assert(spec_min(by * 4, h) == by * 4);
        assert(bh_clip * (bx * 4) + bw_clip * bh_clip == bh_clip * (bx * 4 + bw_clip)) by (nonlinear_arith);
        assert((by * 4) * w + bh_clip * (bx * 4 + bw_clip) <= h * w) by (nonlinear_arith)
            requires
                by * 4 >= 0,
                bh_clip >= 1,
                by * 4 + bh_clip <= h,
                0 <= bx * 4 + bw_clip <= w;
        assert(h * w == w * h) by (nonlinear_arith);
    }

    proof fn lemma_rows_seen_step(w: int, h: int, by: int)
        requires
            w >= 1,
            h >= 1,
            0 <= by < (h + 3) / 4,
        ensures
            spec_rows_seen(w, h, by) + spec_cols_seen(w, h, by, (w + 3) / 4)
                == spec_rows_seen(w, h, by + 1),
    {
        let bw = (w + 3) / 4;
        let bh_clip = spec_clip4(h, by);
        assert(by * 4 < h);
        assert(bw * 4 >= w);
        assert(spec_min(bw * 4, w) == w);
        assert(spec_min(by * 4, h) == by * 4);
        assert(spec_min((by + 1) * 4, h) == by * 4 + bh_clip);
        assert((by * 4) * w + bh_clip * w == (by * 4 + bh_clip) * w) by (nonlinear_arith);
    }

    proof fn lemma_rows_seen_end(w: int, h: int)
        requires
            w >= 1,
            h >= 1,
        ensures
            spec_rows_seen(w, h, (h + 3) / 4) == w * h,
    {
        let bh = (h + 3) / 4;
        assert(bh * 4 >= h);
        assert(spec_min(bh * 4, h) == h);
        assert(h * w == w * h) by (nonlinear_arith);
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

/// Quantizes `count` out of `total` (`count <= total`, `total > 0`) to `[0..=255]` with rounding.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ret =>
    requires
        total > 0,
        count <= total,
    ensures
        (ret as int) == spec_quantize_u8(count as int, total as int),
))]
#[inline]
pub fn quantize_u8(count: u64, total: u64) -> u8 {
    let c = count as u128;
    let t = total as u128;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((c as int) * 255 <= (u128::MAX as int)) by (nonlinear_arith)
            requires 0 <= (c as int) <= (t as int), (t as int) <= (u64::MAX as int);
        assert((c as int) * 255 + (t as int) / 2 <= (u128::MAX as int)) by (nonlinear_arith)
            requires 0 <= (c as int) <= (t as int), (t as int) <= (u64::MAX as int);
        assert(0 <= ((c as int) * 255 + (t as int) / 2) / (t as int) <= 255) by (nonlinear_arith)
            requires 0 <= (c as int) <= (t as int), (t as int) > 0;
    }
    ((c * 255u128 + t / 2u128) / t) as u8
}

/// Packs coverage verdict (`0..7`), hole fraction (`8..15`), and graded fraction (`16..23`) into one `u32`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ret =>
    ensures
        ret == spec_pack_stats(verdict, holes, graded),
        (ret & 0xFFu32) == (verdict as u32),
        ((ret >> 8u32) & 0xFFu32) == (holes as u32),
        ((ret >> 16u32) & 0xFFu32) == (graded as u32),
))]
#[inline]
pub fn pack_stats(verdict: u8, holes: u8, graded: u8) -> u32 {
    let r = (verdict as u32) | (((holes as u32) << 8u32) | ((graded as u32) << 16u32));
    #[cfg(verus_keep_ghost)]
    proof! {
        let v = verdict as u32;
        let h = holes as u32;
        let g = graded as u32;
        assert(((v | ((h << 8u32) | (g << 16u32))) & 0xFFu32) == v) by (bit_vector)
            requires v < 256u32, h < 256u32, g < 256u32;
        assert((((v | ((h << 8u32) | (g << 16u32))) >> 8u32) & 0xFFu32) == h) by (bit_vector)
            requires v < 256u32, h < 256u32, g < 256u32;
        assert((((v | ((h << 8u32) | (g << 16u32))) >> 16u32) & 0xFFu32) == g) by (bit_vector)
            requires v < 256u32, h < 256u32, g < 256u32;
    }
    r
}

/// Packed coverage verdict (`0..7`) plus quantized hole (`8..15`, `a <= 51`) and graded
/// (`16..23`, `51 < a < 245`) fractions for an RGBA/BGRA8 raster.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ret =>
    ensures
        (ret & 0xFFu32) == (COV_UNKNOWN as u32)
            || (ret & 0xFFu32) == (COV_OPAQUE as u32)
            || (ret & 0xFFu32) == (COV_CUTOUT as u32)
            || (ret & 0xFFu32) == (COV_BLENDED as u32),
        stride < 4 ==> ret == spec_pack_stats(COV_OPAQUE, 0, 0),
        (stride >= 4 && (w == 0 || h == 0)) ==> ret == spec_pack_stats(COV_UNKNOWN, 0, 0),
        (stride >= 4 && w > 0 && h > 0
            && (w as int) * (h as int) * (stride as int) > (px.len() as int))
            ==> ret == spec_pack_stats(COV_UNKNOWN, 0, 0),
        (stride >= 4 && w > 0 && h > 0
            && (w as int) * (h as int) * (stride as int) <= (px.len() as int))
            ==> {
                let n = (w as int) * (h as int);
                let total_soft = spec_raster_soft_prefix(px@, stride as int, n);
                let total_holes = spec_raster_holes_prefix(px@, stride as int, n);
                let total_graded = spec_raster_graded_prefix(px@, stride as int, n);
                let any_out = spec_raster_any_out_prefix(px@, stride as int, n);
                let v = if spec_is_soft(total_soft, n) {
                    COV_BLENDED
                } else if any_out {
                    COV_CUTOUT
                } else {
                    COV_OPAQUE
                };
                &&& ((ret & 0xFFu32) == (v as u32))
                &&& (((ret >> 8u32) & 0xFFu32) as int == spec_quantize_u8(total_holes, n))
                &&& (((ret >> 16u32) & 0xFFu32) as int == spec_quantize_u8(total_graded, n))
            },
))]
pub fn of_raster_stats(px: &[u8], w: u32, h: u32, stride: u32) -> u32 {
    if stride < 4 {
        return pack_stats(COV_OPAQUE, 0, 0);
    }
    if w == 0 || h == 0 {
        return pack_stats(COV_UNKNOWN, 0, 0);
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        lemma_mul_u32_fits_u64(w, h);
    }
    let n: u64 = (w as u64) * (h as u64);
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((n as int) > 0) by (nonlinear_arith)
            requires (w as int) > 0, (h as int) > 0, (n as int) == (w as int) * (h as int);
    }
    let stride64: u64 = stride as u64;
    let len64: u64 = px.len() as u64;
    let max_n = len64 / stride64;
    if n > max_n {
        #[cfg(verus_keep_ghost)]
        proof! {
            assert((n as int) * (stride64 as int) > (len64 as int)) by (nonlinear_arith)
                requires stride64 >= 4, max_n == len64 / stride64, n > max_n;
        }
        return pack_stats(COV_UNKNOWN, 0, 0);
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((n as int) * (stride64 as int) <= (len64 as int)) by (nonlinear_arith)
            requires stride64 >= 4, max_n == len64 / stride64, n <= max_n;
    }
    let limit: u64 = n / SOFT_DENOM;
    let mut any_out = false;
    let mut soft: u64 = 0;
    let mut holes: u64 = 0;
    let mut graded: u64 = 0;
    let mut i: u64 = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n == (w as u64) * (h as u64),
                n > 0,
                stride >= 4,
                stride64 == stride as u64,
                len64 == px.len() as u64,
                (n as int) * (stride as int) <= (px.len() as int),
                limit == n / SOFT_DENOM,
                (soft as int) == spec_raster_soft_prefix(px@, stride as int, i as int),
                (soft as int) <= (i as int),
                (holes as int) == spec_raster_holes_prefix(px@, stride as int, i as int),
                (holes as int) <= (i as int),
                (graded as int) == spec_raster_graded_prefix(px@, stride as int, i as int),
                (graded as int) <= (i as int),
                any_out == spec_raster_any_out_prefix(px@, stride as int, i as int),
            ]);
            verus_builtin::decreases(n - i);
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
        } else {
            any_out = true;
        }
        if a <= HOLE_AT {
            holes += 1;
        } else if a < GRADED_OPAQUE_AT {
            graded += 1;
        }
        i += 1;
    }
    let verdict = if soft > limit {
        COV_BLENDED
    } else if any_out {
        COV_CUTOUT
    } else {
        COV_OPAQUE
    };
    let h_u8 = quantize_u8(holes, n);
    let g_u8 = quantize_u8(graded, n);
    pack_stats(verdict, h_u8, g_u8)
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

/// Packed coverage verdict (`0..7`) plus quantized hole (`8..15`) and graded (`16..23`)
/// fractions for a BC2 level 0 directly from its 4-bit alpha blocks.
#[cfg_attr(not(verus_keep_ghost), allow(unused_variables, unused_assignments))]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ret =>
    ensures
        (ret & 0xFFu32) == (COV_UNKNOWN as u32)
            || (ret & 0xFFu32) == (COV_OPAQUE as u32)
            || (ret & 0xFFu32) == (COV_CUTOUT as u32)
            || (ret & 0xFFu32) == (COV_BLENDED as u32),
        (w == 0 || h == 0) ==> ret == spec_pack_stats(COV_UNKNOWN, 0, 0),
))]
pub fn of_bc2_stats(blocks: &[u8], w: u32, h: u32) -> u32 {
    if w == 0 || h == 0 {
        return pack_stats(COV_UNKNOWN, 0, 0);
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        lemma_mul_u32_fits_u64(w, h);
    }
    let n: u64 = (w as u64) * (h as u64);
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((n as int) > 0) by (nonlinear_arith)
            requires (w as int) > 0, (h as int) > 0, (n as int) == (w as int) * (h as int);
    }
    if n > MAX_RASTER_BYTES / 4 {
        return pack_stats(COV_UNKNOWN, 0, 0);
    }
    let need = match bcn_level_size(w, h, 16) {
        Some(v) => v,
        None => return pack_stats(COV_UNKNOWN, 0, 0),
    };
    if blocks.len() < need {
        return pack_stats(COV_UNKNOWN, 0, 0);
    }
    let bw: u64 = ((w as u64) + 3) / 4;
    let bh: u64 = ((h as u64) + 3) / 4;
    let limit: u64 = n / SOFT_DENOM;
    let mut any_out = false;
    let mut soft: u64 = 0;
    let mut holes: u64 = 0;
    let mut graded: u64 = 0;
    let mut seen: u64 = 0;
    let mut by: u64 = 0;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(spec_rows_seen(w as int, h as int, 0) == 0) by (nonlinear_arith);
    }
    while by < bh {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                w >= 1,
                h >= 1,
                by <= bh,
                bw == ((w as u64) + 3) / 4,
                bh == ((h as u64) + 3) / 4,
                (bw as int) * (bh as int) * 16 == (need as int),
                blocks.len() >= need,
                n == (w as u64) * (h as u64),
                1 <= n <= MAX_RASTER_BYTES / 4,
                limit == n / SOFT_DENOM,
                (seen as int) == spec_rows_seen(w as int, h as int, by as int),
                seen <= n,
                soft <= seen,
                holes <= seen,
                graded <= seen,
            ]);
            verus_builtin::decreases(bh - by);
        });
        let mut bx: u64 = 0;
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(spec_cols_seen(w as int, h as int, by as int, 0) == 0) by (nonlinear_arith);
        }
        while bx < bw {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    w >= 1,
                    h >= 1,
                    by < bh,
                    bx <= bw,
                    bw == ((w as u64) + 3) / 4,
                    bh == ((h as u64) + 3) / 4,
                    (bw as int) * (bh as int) * 16 == (need as int),
                    blocks.len() >= need,
                    n == (w as u64) * (h as u64),
                    1 <= n <= MAX_RASTER_BYTES / 4,
                    limit == n / SOFT_DENOM,
                    (seen as int)
                        == spec_rows_seen(w as int, h as int, by as int)
                            + spec_cols_seen(w as int, h as int, by as int, bx as int),
                    seen <= n,
                    soft <= seen,
                    holes <= seen,
                    graded <= seen,
                ]);
                verus_builtin::decreases(bw - bx);
            });
            #[cfg(verus_keep_ghost)]
            proof! {
                assert((by as int) * (bw as int) + (bx as int) < (bw as int) * (bh as int)) by (nonlinear_arith)
                    requires 0 <= (by as int) < (bh as int), 0 <= (bx as int) < (bw as int);
                lemma_cols_seen_step(w as int, h as int, by as int, bx as int);
                lemma_in_block_seen_zero(spec_clip4(w as int, bx as int), spec_clip4(h as int, by as int));
            }
            let block_off = ((by * bw + bx) * 16) as usize;
            let mut t: usize = 0;
            while t < 16 {
                #[cfg(verus_keep_ghost)]
                verus_builtin_macros::verus_proof_expr!({
                    verus_builtin::invariant([
                        w >= 1,
                        h >= 1,
                        t <= 16,
                        bx < bw,
                        by < bh,
                        bw == ((w as u64) + 3) / 4,
                        bh == ((h as u64) + 3) / 4,
                        block_off + 16 <= blocks.len(),
                        n == (w as u64) * (h as u64),
                        1 <= n <= MAX_RASTER_BYTES / 4,
                        limit == n / SOFT_DENOM,
                        1 <= spec_clip4(w as int, bx as int) <= 4,
                        1 <= spec_clip4(h as int, by as int) <= 4,
                        spec_rows_seen(w as int, h as int, by as int)
                            + spec_cols_seen(w as int, h as int, by as int, bx as int + 1)
                            <= (n as int),
                        (seen as int)
                            == spec_rows_seen(w as int, h as int, by as int)
                                + spec_cols_seen(w as int, h as int, by as int, bx as int)
                                + spec_in_block_seen(
                                    t as int,
                                    spec_clip4(w as int, bx as int),
                                    spec_clip4(h as int, by as int),
                                ),
                        seen <= n,
                        soft <= seen,
                        holes <= seen,
                        graded <= seen,
                    ]);
                    verus_builtin::decreases(16 - t);
                });
                #[cfg(verus_keep_ghost)]
                proof! {
                    lemma_texel_bits(t);
                    lemma_cols_seen_step(w as int, h as int, by as int, bx as int);
                    lemma_in_block_seen_step(
                        t as int,
                        spec_clip4(w as int, bx as int),
                        spec_clip4(h as int, by as int),
                    );
                    lemma_in_block_seen_bound(
                        (t + 1) as int,
                        spec_clip4(w as int, bx as int),
                        spec_clip4(h as int, by as int),
                    );
                }
                let tx = (t & 3) as u64;
                let ty = (t >> 2) as u64;
                if bx * 4 + tx < (w as u64) && by * 4 + ty < (h as u64) {
                    seen += 1;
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
                    } else {
                        any_out = true;
                    }
                    if a <= HOLE_AT {
                        holes += 1;
                    } else if a < GRADED_OPAQUE_AT {
                        graded += 1;
                    }
                }
                t += 1;
            }
            #[cfg(verus_keep_ghost)]
            proof! {
                lemma_in_block_seen_end(
                    spec_clip4(w as int, bx as int),
                    spec_clip4(h as int, by as int),
                );
                lemma_cols_seen_step(w as int, h as int, by as int, bx as int);
            }
            bx += 1;
        }
        #[cfg(verus_keep_ghost)]
        proof! {
            lemma_rows_seen_step(w as int, h as int, by as int);
        }
        by += 1;
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        lemma_rows_seen_end(w as int, h as int);
    }
    let verdict = if soft > limit {
        COV_BLENDED
    } else if any_out {
        COV_CUTOUT
    } else {
        COV_OPAQUE
    };
    pack_stats(verdict, quantize_u8(holes, n), quantize_u8(graded, n))
}

/// Packed coverage verdict (`0..7`) plus quantized hole (`8..15`) and graded (`16..23`)
/// fractions for a BC3 level 0 directly from its alpha blocks.
#[cfg_attr(not(verus_keep_ghost), allow(unused_variables, unused_assignments))]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ret =>
    ensures
        (ret & 0xFFu32) == (COV_UNKNOWN as u32)
            || (ret & 0xFFu32) == (COV_OPAQUE as u32)
            || (ret & 0xFFu32) == (COV_CUTOUT as u32)
            || (ret & 0xFFu32) == (COV_BLENDED as u32),
        (w == 0 || h == 0) ==> ret == spec_pack_stats(COV_UNKNOWN, 0, 0),
))]
pub fn of_bc3_stats(blocks: &[u8], w: u32, h: u32) -> u32 {
    if w == 0 || h == 0 {
        return pack_stats(COV_UNKNOWN, 0, 0);
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        lemma_mul_u32_fits_u64(w, h);
    }
    let n: u64 = (w as u64) * (h as u64);
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((n as int) > 0) by (nonlinear_arith)
            requires (w as int) > 0, (h as int) > 0, (n as int) == (w as int) * (h as int);
    }
    if n > MAX_RASTER_BYTES / 4 {
        return pack_stats(COV_UNKNOWN, 0, 0);
    }
    let need = match bcn_level_size(w, h, 16) {
        Some(v) => v,
        None => return pack_stats(COV_UNKNOWN, 0, 0),
    };
    if blocks.len() < need {
        return pack_stats(COV_UNKNOWN, 0, 0);
    }
    let bw: u64 = ((w as u64) + 3) / 4;
    let bh: u64 = ((h as u64) + 3) / 4;
    let limit: u64 = n / SOFT_DENOM;
    let mut any_out = false;
    let mut soft: u64 = 0;
    let mut holes: u64 = 0;
    let mut graded: u64 = 0;
    let mut seen: u64 = 0;
    let mut by: u64 = 0;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(spec_rows_seen(w as int, h as int, 0) == 0) by (nonlinear_arith);
    }
    while by < bh {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                w >= 1,
                h >= 1,
                by <= bh,
                bw == ((w as u64) + 3) / 4,
                bh == ((h as u64) + 3) / 4,
                (bw as int) * (bh as int) * 16 == (need as int),
                blocks.len() >= need,
                n == (w as u64) * (h as u64),
                1 <= n <= MAX_RASTER_BYTES / 4,
                limit == n / SOFT_DENOM,
                (seen as int) == spec_rows_seen(w as int, h as int, by as int),
                seen <= n,
                soft <= seen,
                holes <= seen,
                graded <= seen,
            ]);
            verus_builtin::decreases(bh - by);
        });
        let mut bx: u64 = 0;
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(spec_cols_seen(w as int, h as int, by as int, 0) == 0) by (nonlinear_arith);
        }
        while bx < bw {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    w >= 1,
                    h >= 1,
                    by < bh,
                    bx <= bw,
                    bw == ((w as u64) + 3) / 4,
                    bh == ((h as u64) + 3) / 4,
                    (bw as int) * (bh as int) * 16 == (need as int),
                    blocks.len() >= need,
                    n == (w as u64) * (h as u64),
                    1 <= n <= MAX_RASTER_BYTES / 4,
                    limit == n / SOFT_DENOM,
                    (seen as int)
                        == spec_rows_seen(w as int, h as int, by as int)
                            + spec_cols_seen(w as int, h as int, by as int, bx as int),
                    seen <= n,
                    soft <= seen,
                    holes <= seen,
                    graded <= seen,
                ]);
                verus_builtin::decreases(bw - bx);
            });
            #[cfg(verus_keep_ghost)]
            proof! {
                assert((by as int) * (bw as int) + (bx as int) < (bw as int) * (bh as int)) by (nonlinear_arith)
                    requires 0 <= (by as int) < (bh as int), 0 <= (bx as int) < (bw as int);
                lemma_cols_seen_step(w as int, h as int, by as int, bx as int);
                lemma_in_block_seen_zero(spec_clip4(w as int, bx as int), spec_clip4(h as int, by as int));
            }
            let block_off = ((by * bw + bx) * 16) as usize;
            let ramp = bc3_alpha_ramp(blocks[block_off], blocks[block_off + 1]);
            let bits = bc3_alpha_bits(blocks, block_off);
            let mut t: usize = 0;
            while t < 16 {
                #[cfg(verus_keep_ghost)]
                verus_builtin_macros::verus_proof_expr!({
                    verus_builtin::invariant([
                        w >= 1,
                        h >= 1,
                        t <= 16,
                        bx < bw,
                        by < bh,
                        bw == ((w as u64) + 3) / 4,
                        bh == ((h as u64) + 3) / 4,
                        block_off + 16 <= blocks.len(),
                        n == (w as u64) * (h as u64),
                        1 <= n <= MAX_RASTER_BYTES / 4,
                        limit == n / SOFT_DENOM,
                        1 <= spec_clip4(w as int, bx as int) <= 4,
                        1 <= spec_clip4(h as int, by as int) <= 4,
                        spec_rows_seen(w as int, h as int, by as int)
                            + spec_cols_seen(w as int, h as int, by as int, bx as int + 1)
                            <= (n as int),
                        (seen as int)
                            == spec_rows_seen(w as int, h as int, by as int)
                                + spec_cols_seen(w as int, h as int, by as int, bx as int)
                                + spec_in_block_seen(
                                    t as int,
                                    spec_clip4(w as int, bx as int),
                                    spec_clip4(h as int, by as int),
                                ),
                        seen <= n,
                        soft <= seen,
                        holes <= seen,
                        graded <= seen,
                    ]);
                    verus_builtin::decreases(16 - t);
                });
                #[cfg(verus_keep_ghost)]
                proof! {
                    lemma_texel_bits(t);
                    lemma_cols_seen_step(w as int, h as int, by as int, bx as int);
                    lemma_in_block_seen_step(
                        t as int,
                        spec_clip4(w as int, bx as int),
                        spec_clip4(h as int, by as int),
                    );
                    lemma_in_block_seen_bound(
                        (t + 1) as int,
                        spec_clip4(w as int, bx as int),
                        spec_clip4(h as int, by as int),
                    );
                }
                let tx = (t & 3) as u64;
                let ty = (t >> 2) as u64;
                if bx * 4 + tx < (w as u64) && by * 4 + ty < (h as u64) {
                    seen += 1;
                    let a = bc3_alpha_at(&ramp, bits, t);
                    if a >= OPAQUE_AT {
                        // opaque
                    } else if a > CUTOUT_AT {
                        soft += 1;
                    } else {
                        any_out = true;
                    }
                    if a <= HOLE_AT {
                        holes += 1;
                    } else if a < GRADED_OPAQUE_AT {
                        graded += 1;
                    }
                }
                t += 1;
            }
            #[cfg(verus_keep_ghost)]
            proof! {
                lemma_in_block_seen_end(
                    spec_clip4(w as int, bx as int),
                    spec_clip4(h as int, by as int),
                );
                lemma_cols_seen_step(w as int, h as int, by as int, bx as int);
            }
            bx += 1;
        }
        #[cfg(verus_keep_ghost)]
        proof! {
            lemma_rows_seen_step(w as int, h as int, by as int);
        }
        by += 1;
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        lemma_rows_seen_end(w as int, h as int);
    }
    let verdict = if soft > limit {
        COV_BLENDED
    } else if any_out {
        COV_CUTOUT
    } else {
        COV_OPAQUE
    };
    pack_stats(verdict, quantize_u8(holes, n), quantize_u8(graded, n))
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

    fn unpack_stats(s: u32) -> (u8, u8, u8) {
        ((s & 0xFF) as u8, ((s >> 8) & 0xFF) as u8, ((s >> 16) & 0xFF) as u8)
    }

    #[test]
    fn raster_stats_fractions() {
        assert_eq!(unpack_stats(of_raster_stats(&[0u8; 12], 2, 2, 3)), (COV_OPAQUE, 0, 0));
        assert_eq!(unpack_stats(of_raster_stats(&[], 0, 4, 4)), (COV_UNKNOWN, 0, 0));
        assert_eq!(unpack_stats(of_raster_stats(&rgba_from_alphas(&[255]), 4, 4, 4)), (COV_UNKNOWN, 0, 0));

        assert_eq!(
            unpack_stats(of_raster_stats(&rgba_from_alphas(&[255, 0, 255, 0]), 2, 2, 4)),
            (COV_CUTOUT, 128, 0)
        );
        assert_eq!(
            unpack_stats(of_raster_stats(&rgba_from_alphas(&[255, 51, 52, 244]), 2, 2, 4)),
            (COV_BLENDED, 64, 128)
        );
        assert_eq!(
            unpack_stats(of_raster_stats(&rgba_from_alphas(&[245, 255, 255, 255]), 2, 2, 4)),
            (COV_BLENDED, 0, 0)
        );
        assert_eq!(
            unpack_stats(of_raster_stats(&rgba_from_alphas(&[128; 16]), 4, 4, 4)),
            (COV_BLENDED, 0, 255)
        );

        let mut leaf = vec![255u8; 100];
        leaf[..25].fill(0);
        assert_eq!(unpack_stats(of_raster_stats(&rgba_from_alphas(&leaf), 10, 10, 4)), (COV_CUTOUT, 64, 0));
    }

    #[test]
    fn bc2_and_bc3_stats() {
        let mut bc2 = [0u8; 16];
        bc2[..8].fill(0xFF);
        assert_eq!(unpack_stats(of_bc2_stats(&bc2, 4, 4)), (COV_OPAQUE, 0, 0));
        // 8 texels 0 (hole), 8 texels 0xF (opaque).
        bc2[..4].fill(0x00);
        assert_eq!(unpack_stats(of_bc2_stats(&bc2, 4, 4)), (COV_CUTOUT, 128, 0));
        bc2[..8].fill(0x88);
        assert_eq!(unpack_stats(of_bc2_stats(&bc2, 4, 4)), (COV_BLENDED, 0, 255));
        bc2[0] = 0x8F;
        assert_eq!(unpack_stats(of_bc2_stats(&bc2, 1, 1)), (COV_OPAQUE, 0, 0));

        let mut bc3 = [0u8; 16];
        bc3[0] = 255;
        bc3[1] = 255;
        assert_eq!(unpack_stats(of_bc3_stats(&bc3, 4, 4)), (COV_OPAQUE, 0, 0));

        bc3[0] = 255;
        bc3[1] = 0;
        let half_zero_bits: u64 = (0..8).fold(0u64, |acc, t| acc | (1u64 << (t * 3)));
        bc3[2..8].copy_from_slice(&half_zero_bits.to_le_bytes()[..6]);
        assert_eq!(unpack_stats(of_bc3_stats(&bc3, 4, 4)), (COV_CUTOUT, 128, 0));

        // 3x3 clip: mark row 0 (t=0,1,2) + padded texels (t=3,7,11,12,13,14,15) as holes -> 3/9 = 85.
        let clip_bits: u64 = [0usize, 1, 2, 3, 7, 11, 12, 13, 14, 15]
            .into_iter()
            .fold(0u64, |acc, t| acc | (1u64 << (t * 3)));
        bc3[2..8].copy_from_slice(&clip_bits.to_le_bytes()[..6]);
        assert_eq!(unpack_stats(of_bc3_stats(&bc3, 3, 3)), (COV_CUTOUT, 85, 0));

        bc3[0] = 200;
        bc3[1] = 100;
        bc3[2..8].fill(0);
        assert_eq!(unpack_stats(of_bc3_stats(&bc3, 4, 4)), (COV_BLENDED, 0, 255));
        assert_eq!(unpack_stats(of_bc3_stats(&[0u8; 4], 4, 4)), (COV_UNKNOWN, 0, 0));
    }
}
