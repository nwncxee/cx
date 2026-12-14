#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

use crate::graphics::tex_coverage::{CUTOUT_AT, OPAQUE_AT, is_soft};

/// The engine's `0.2` alpha discard as a byte: texels `<= HOLE_ALPHA` are holes.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const HOLE_ALPHA: u8 = 51;

/// First alpha value strictly past the cutout discard (`HOLE_ALPHA + 1`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PAST_CUT: u32 = 52;

/// Maximum mip chain depth supported by `ChainLayout` (covers up to `32768x32768`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_LEVELS: usize = 16;

/// Bytes per RGBA8 texel.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BPP: usize = 4;

/// Largest texture side supported for verified mip-chain layouts (`16384`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_SIDE: u32 = 16_384;

/// Maximum texels in level 0 (`16384 * 16384 = 268_435_456`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_TOP_TEXELS: u32 = 268_435_456;

/// Packed RGBA8 mip-chain layout produced by `chain_layout`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChainLayout {
    pub levels: u32,
    pub lw: [u32; MAX_LEVELS],
    pub lh: [u32; MAX_LEVELS],
    pub off: [u64; MAX_LEVELS],
    pub total: u64,
}

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExChainLayout(ChainLayout);

    pub open spec fn spec_next_dim(d: int) -> int {
        if d / 2 > 1 { d / 2 } else { 1 }
    }

    pub open spec fn spec_chain_bytes_rec(w: int, h: int, mips: bool) -> int
        decreases w + h,
    {
        if w <= 0 || h <= 0 {
            0
        } else {
            let cur = w * h * 4;
            if !mips || (w == 1 && h == 1) {
                cur
            } else {
                cur + spec_chain_bytes_rec(spec_next_dim(w), spec_next_dim(h), true)
            }
        }
    }

    impl ChainLayout {
        pub open spec fn wf(&self) -> bool {
            &&& (self.levels as int) <= 16
            &&& (self.levels == 0 ==> self.total == 0)
            &&& (self.levels > 0 ==> self.off[0] == 0)
            &&& (self.total as int) <= 17_179_869_184
            &&& forall|i: int| 0 <= i < (self.levels as int) ==> {
                &&& 1 <= (#[trigger] self.lw[i] as int) <= 16_384
                &&& 1 <= (self.lh[i] as int) <= 16_384
                &&& self.lw[i] <= self.lw[0]
                &&& self.lh[i] <= self.lh[0]
                &&& (self.off[i] as int) + (self.lw[i] as int) * (self.lh[i] as int) * 4 <= (self.total as int)
            }
            &&& forall|i: int| 0 <= i && i + 1 < (self.levels as int) ==>
                (#[trigger] self.off[i] as int) + (self.lw[i] as int) * (self.lh[i] as int) * 4
                    == (self.off[i + 1] as int)
            &&& (self.levels > 0 ==>
                (self.off[(self.levels - 1) as int] as int)
                    + (self.lw[(self.levels - 1) as int] as int)
                    * (self.lh[(self.levels - 1) as int] as int) * 4
                    == (self.total as int))
        }
    }

    pub open spec fn spec_has_holes_prefix(rgba: Seq<u8>, k: int) -> bool {
        exists|j: int| 0 <= j < k && (#[trigger] rgba[4 * j + 3] as int) <= 51
    }

    proof fn lemma_box_weighted_bound(c0: u32, a0: u32, c1: u32, a1: u32, c2: u32, a2: u32, c3: u32, a3: u32)
        requires
            c0 <= 255 && c1 <= 255 && c2 <= 255 && c3 <= 255,
            a0 <= 255 && a1 <= 255 && a2 <= 255 && a3 <= 255,
            a0 + a1 + a2 + a3 > 0,
        ensures
            ((c0 * a0 + c1 * a1 + c2 * a2 + c3 * a3 + (a0 + a1 + a2 + a3) / 2) / (a0 + a1 + a2 + a3)) <= 255,
    {
        let wa: int = (a0 as int) + (a1 as int) + (a2 as int) + (a3 as int);
        let num: int = (c0 as int) * (a0 as int) + (c1 as int) * (a1 as int)
            + (c2 as int) * (a2 as int) + (c3 as int) * (a3 as int);
        assert(num <= 255 * wa) by (nonlinear_arith)
            requires
                0 <= c0 <= 255 && 0 <= c1 <= 255 && 0 <= c2 <= 255 && 0 <= c3 <= 255,
                0 <= a0 <= 255 && 0 <= a1 <= 255 && 0 <= a2 <= 255 && 0 <= a3 <= 255,
                wa == (a0 as int) + (a1 as int) + (a2 as int) + (a3 as int),
                num == (c0 as int) * (a0 as int) + (c1 as int) * (a1 as int)
                    + (c2 as int) * (a2 as int) + (c3 as int) * (a3 as int);
        assert(num + wa / 2 < 256 * wa);
        assert((num + wa / 2) / wa <= 255) by (nonlinear_arith)
            requires wa > 0, num + wa / 2 < 256 * wa;
    }

    proof fn lemma_half_dim_decreases(w: u32, h: u32)
        requires
            w >= 1 && h >= 1,
            !(w == 1 && h == 1),
        ensures
            (if (w >> 1) > 1 { w >> 1 } else { 1 }) + (if (h >> 1) > 1 { h >> 1 } else { 1 }) < w + h,
            (w >> 1) == w / 2,
            (h >> 1) == h / 2,
    {
        assert((w >> 1) == w / 2) by (bit_vector);
        assert((h >> 1) == h / 2) by (bit_vector);
    }

    proof fn lemma_dim_mul_bound(w: u32, h: u32)
        requires
            1 <= w <= 16_384,
            1 <= h <= 16_384,
        ensures
            1 <= (w as int) * (h as int) <= 268_435_456,
            (w as int) * (h as int) * 4 <= 1_073_741_824,
    {
        assert((w as int) * (h as int) <= 268_435_456) by (nonlinear_arith)
            requires 1 <= (w as int) <= 16_384, 1 <= (h as int) <= 16_384;
        assert(1 <= (w as int) * (h as int)) by (nonlinear_arith)
            requires 1 <= (w as int), 1 <= (h as int);
    }

    proof fn lemma_chain_bytes_bound(w: int, h: int, mips: bool)
        requires
            1 <= w <= 16_384,
            1 <= h <= 16_384,
        ensures
            w * h * 4 <= spec_chain_bytes_rec(w, h, mips) <= w * h * 8,
        decreases w + h,
    {
        assert(w * h >= 1) by (nonlinear_arith) requires w >= 1, h >= 1;
        if !mips || (w == 1 && h == 1) {
            assert(w * h * 4 <= w * h * 8);
        } else {
            let nw = spec_next_dim(w);
            let nh = spec_next_dim(h);
            lemma_chain_bytes_bound(nw, nh, true);
            assert(nw * nh * 2 <= w * h) by (nonlinear_arith)
                requires
                    1 <= w <= 16_384,
                    1 <= h <= 16_384,
                    !(w == 1 && h == 1),
                    nw == (if w / 2 > 1 { w / 2 } else { 1 }),
                    nh == (if h / 2 > 1 { h / 2 } else { 1 });
        }
    }

    proof fn lemma_shr2_u8(v: u32)
        requires
            v <= 1022,
        ensures
            (v >> 2) <= 255,
    {
        assert((v >> 2) <= 255) by (bit_vector)
            requires v <= 1022;
    }

    proof fn lemma_mul_u8_u32(c: u32, a: u32)
        requires
            c <= 255,
            a <= 255,
        ensures
            c * a <= 65_025,
    {
        assert((c as int) * (a as int) <= 65_025) by (nonlinear_arith)
            requires 0 <= (c as int) <= 255, 0 <= (a as int) <= 255;
    }

    proof fn lemma_shr1_div2(v: usize)
        ensures
            (v >> 1) == v / 2,
            (v >> 1) <= v,
    {
        assert((v >> 1) == v / 2) by (bit_vector);
    }
}

/// RGBA8 byte size of the geometric mip chain from `w x h` down to `1x1` (or 1 level if `!mips`).
///
/// Mirrors `TexScan.ChainBytes`. Returns `0` for `w == 0 || h == 0` or sides above `MAX_SIDE`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ret =>
    ensures
        (w == 0 || h == 0 || w > MAX_SIDE || h > MAX_SIDE) ==> ret == 0,
        (1 <= w <= MAX_SIDE && 1 <= h <= MAX_SIDE) ==>
            (ret as int) == spec_chain_bytes_rec(w as int, h as int, mips)
            && ret >= (w as u64) * (h as u64) * 4,
))]
pub fn chain_bytes(w: u32, h: u32, mips: bool) -> u64 {
    if w == 0 || h == 0 || w > MAX_SIDE || h > MAX_SIDE {
        return 0;
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        lemma_dim_mul_bound(w, h);
        lemma_chain_bytes_bound(w as int, h as int, mips);
    }
    let mut cw = w;
    let mut ch = h;
    let mut total: u64 = 0;
    let mut done = false;
    while !done {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                1 <= cw <= MAX_SIDE,
                1 <= ch <= MAX_SIDE,
                1 <= w <= MAX_SIDE,
                1 <= h <= MAX_SIDE,
                spec_chain_bytes_rec(w as int, h as int, mips) <= 2_147_483_648int,
                spec_chain_bytes_rec(w as int, h as int, mips) >= (w as int) * (h as int) * 4,
                !done ==> (total as int) + spec_chain_bytes_rec(cw as int, ch as int, mips)
                    == spec_chain_bytes_rec(w as int, h as int, mips),
                done ==> (total as int) == spec_chain_bytes_rec(w as int, h as int, mips),
            ]);
            verus_builtin::decreases((if done { 0int } else { 1int }, (cw as int) + (ch as int)));
        });
        #[cfg(verus_keep_ghost)]
        proof! {
            lemma_dim_mul_bound(cw, ch);
            lemma_chain_bytes_bound(cw as int, ch as int, mips);
        }
        let level_bytes: u64 = (cw as u64) * (ch as u64) * 4;
        total += level_bytes;
        if !mips || (cw == 1 && ch == 1) {
            done = true;
        } else {
            #[cfg(verus_keep_ghost)]
            proof! {
                lemma_half_dim_decreases(cw, ch);
            }
            let nw = cw >> 1;
            let nh = ch >> 1;
            cw = if nw > 1 { nw } else { 1 };
            ch = if nh > 1 { nh } else { 1 };
        }
    }
    total
}

/// Lay out a packed RGBA8 mip chain from `w x h` down to `1x1`, capped at `max_levels` (`<= MAX_LEVELS`).
///
/// Mirrors `TexScan.Chain`. Returns an empty layout (`levels == 0`) for invalid dimensions.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ret =>
    ensures
        ret.wf(),
        (ret.levels as usize) <= max_levels && (ret.levels as usize) <= MAX_LEVELS,
        (w == 0 || h == 0 || w > MAX_SIDE || h > MAX_SIDE || max_levels == 0) ==> ret.levels == 0,
        (1 <= w <= MAX_SIDE && 1 <= h <= MAX_SIDE && max_levels >= 1) ==> {
            &&& ret.levels >= 1
            &&& ret.lw[0] == w && ret.lh[0] == h && ret.off[0] == 0
            &&& (!mips ==> ret.levels == 1 && ret.total == (w as u64) * (h as u64) * 4)
        },
))]
pub fn chain_layout(w: u32, h: u32, mips: bool, max_levels: usize) -> ChainLayout {
    let mut out = ChainLayout {
        levels: 0,
        lw: [0; MAX_LEVELS],
        lh: [0; MAX_LEVELS],
        off: [0; MAX_LEVELS],
        total: 0,
    };
    if w == 0 || h == 0 || w > MAX_SIDE || h > MAX_SIDE || max_levels == 0 {
        return out;
    }
    let cap = if max_levels < MAX_LEVELS { max_levels } else { MAX_LEVELS };
    let mut cw = w;
    let mut ch = h;
    let mut n: usize = 0;
    let mut done = false;
    while n < cap && !done {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                n <= cap,
                cap <= MAX_LEVELS,
                cap <= max_levels,
                cap >= 1,
                out.levels == n as u32,
                out.wf(),
                1 <= cw <= w && w <= MAX_SIDE,
                1 <= ch <= h && h <= MAX_SIDE,
                out.total <= (n as u64) * 1_073_741_824u64,
                n == 0 ==> cw == w && ch == h && out.total == 0 && !done,
                n > 0 ==> out.lw[0] == w && out.lh[0] == h && out.off[0] == 0,
                done ==> n >= 1,
                !mips ==> (n == 0 || (n == 1 && done && out.total == (w as u64) * (h as u64) * 4)),
            ]);
            verus_builtin::decreases((cap - n, if done { 0int } else { 1int }));
        });
        #[cfg(verus_keep_ghost)]
        proof! {
            lemma_dim_mul_bound(cw, ch);
        }
        let level_bytes: u64 = (cw as u64) * (ch as u64) * 4;
        let prev_total = out.total;
        out.lw[n] = cw;
        out.lh[n] = ch;
        out.off[n] = prev_total;
        out.total = prev_total + level_bytes;
        n += 1;
        out.levels = n as u32;
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(out.lw[0] == w && out.lh[0] == h && out.off[0] == 0);
            assert(out.total <= (n as u64) * 1_073_741_824u64);
            assert(out.total <= 17_179_869_184u64);
            assert forall|i: int| 0 <= i < (out.levels as int) implies {
                &&& 1 <= (#[trigger] out.lw[i] as int) <= 16_384
                &&& 1 <= (out.lh[i] as int) <= 16_384
                &&& out.lw[i] <= out.lw[0]
                &&& out.lh[i] <= out.lh[0]
                &&& (out.off[i] as int) + (out.lw[i] as int) * (out.lh[i] as int) * 4 <= (out.total as int)
            } by {
                if i < (n as int) - 1 {
                    assert((out.off[i] as int) + (out.lw[i] as int) * (out.lh[i] as int) * 4 <= (prev_total as int));
                }
            };
            assert forall|i: int| 0 <= i && i + 1 < (out.levels as int) implies
                (#[trigger] out.off[i] as int) + (out.lw[i] as int) * (out.lh[i] as int) * 4
                    == (out.off[i + 1] as int) by {};
            assert(out.wf());
        }
        if !mips || (cw == 1 && ch == 1) {
            done = true;
        } else {
            #[cfg(verus_keep_ghost)]
            proof! {
                lemma_half_dim_decreases(cw, ch);
            }
            let nw = cw >> 1;
            let nh = ch >> 1;
            cw = if nw > 1 { nw } else { 1 };
            ch = if nh > 1 { nh } else { 1 };
        }
    }
    out
}

/// Does any RGBA8 texel in `rgba` fall at or under `HOLE_ALPHA` (`<= 51`)?
///
/// Mirrors `MipChain.HasHoles`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ret =>
    ensures
        ret == spec_has_holes_prefix(rgba@, (rgba.len() / 4) as int),
))]
pub fn has_holes(rgba: &[u8]) -> bool {
    let n = rgba.len() / BPP;
    let mut i: usize = 0;
    let mut found = false;
    while i < n && !found {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n == rgba.len() / 4,
                found == spec_has_holes_prefix(rgba@, i as int),
            ]);
            verus_builtin::decreases((n - i, if found { 0int } else { 1int }));
        });
        if rgba[4 * i + 3] <= HOLE_ALPHA {
            found = true;
        }
        i += 1;
    }
    found
}

/// Count level-0 texels past the cutout (`A > 51`) and fractional-alpha texels (`2 < A < 253`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ret =>
    requires
        rgba.len() / 4 <= MAX_TOP_TEXELS as usize,
    ensures
        (ret.0 as usize) <= rgba.len() / 4,
        (ret.1 as usize) <= rgba.len() / 4,
))]
pub fn count_top_alpha(rgba: &[u8]) -> (u32, u32) {
    let n = rgba.len() / BPP;
    let mut kept: u32 = 0;
    let mut soft: u32 = 0;
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n == rgba.len() / 4,
                n <= MAX_TOP_TEXELS as usize,
                (kept as usize) <= i,
                (soft as usize) <= i,
            ]);
            verus_builtin::decreases(n - i);
        });
        let a = rgba[4 * i + 3];
        if a > HOLE_ALPHA {
            kept += 1;
        }
        if a > CUTOUT_AT && a < OPAQUE_AT {
            soft += 1;
        }
        i += 1;
    }
    (kept, soft)
}

/// Exact round-to-nearest-even (banker's rounding) of `(kept / top_texels) * level_texels`.
///
/// Mirrors `(int)Math.Round(((double)kept / top.Length) * level.Length)` in exact integer math.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ret =>
    requires
        top_texels > 0,
        top_texels <= MAX_TOP_TEXELS,
        kept <= top_texels,
        level_texels <= top_texels,
    ensures
        ret <= level_texels,
))]
pub fn banker_round_target(kept: u32, level_texels: u32, top_texels: u32) -> u32 {
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((kept as int) * (level_texels as int) <= (u64::MAX as int)) by (nonlinear_arith)
            requires 0 <= (kept as int) <= (u32::MAX as int), 0 <= (level_texels as int) <= (u32::MAX as int);
    }
    let num: u64 = (kept as u64) * (level_texels as u64);
    let den: u64 = top_texels as u64;
    let q: u64 = num / den;
    let r: u64 = num % den;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(num <= (level_texels as u64) * den) by (nonlinear_arith)
            requires kept <= top_texels, num == (kept as u64) * (level_texels as u64), den == top_texels as u64;
        assert(q <= level_texels as u64) by (nonlinear_arith)
            requires den > 0, num <= (level_texels as u64) * den, q == num / den;
        assert(q == level_texels as u64 ==> r == 0) by (nonlinear_arith)
            requires den > 0, num <= (level_texels as u64) * den, q == num / den, r == num % den;
    }
    let twice_r: u64 = r * 2;
    let round_up = twice_r > den || (twice_r == den && (q & 1) == 1);
    let ans = if round_up { q + 1 } else { q };
    ans as u32
}

/// Compute one alpha-weighted 2x2 box-filter mip level inside `chain` from `src_off` to `dst_off`.
///
/// Mirrors `TexScan.BuildMips` bit-for-bit, proving disjointness, zero OOB, and zero divide-by-zero.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    requires
        sw >= 1 && sw <= MAX_SIDE as usize,
        sh >= 1 && sh <= MAX_SIDE as usize,
        dw >= 1 && dw <= MAX_SIDE as usize,
        dh >= 1 && dh <= MAX_SIDE as usize,
        src_off + sw * sh * 4 <= dst_off,
        dst_off + dw * dh * 4 <= old(chain).len(),
    ensures
        final(chain).len() == old(chain).len(),
        forall|k: int| 0 <= k < (dst_off as int) ==> final(chain)[k] == old(chain)[k],
        forall|k: int| (dst_off + dw * dh * 4) as int <= k < (old(chain).len() as int)
            ==> final(chain)[k] == old(chain)[k],
))]
pub fn build_mip_level_in_chain(
    chain: &mut [u8],
    src_off: usize,
    sw: usize,
    sh: usize,
    dst_off: usize,
    dw: usize,
    dh: usize,
) {
    let mut y: usize = 0;
    while y < dh {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                y <= dh,
                sw >= 1 && sw <= MAX_SIDE as usize,
                sh >= 1 && sh <= MAX_SIDE as usize,
                dw >= 1 && dw <= MAX_SIDE as usize,
                dh >= 1 && dh <= MAX_SIDE as usize,
                src_off + sw * sh * 4 <= dst_off,
                dst_off + dw * dh * 4 <= chain.len(),
                chain.len() == old(chain).len(),
                forall|k: int| 0 <= k < (dst_off as int) ==> chain[k] == old(chain)[k],
                forall|k: int| (dst_off + dw * dh * 4) as int <= k < (chain.len() as int)
                    ==> chain[k] == old(chain)[k],
            ]);
            verus_builtin::decreases(dh - y);
        });
        let y0 = if y * 2 < sh - 1 { y * 2 } else { sh - 1 };
        let y1 = if y * 2 + 1 < sh - 1 { y * 2 + 1 } else { sh - 1 };
        let mut x: usize = 0;
        while x < dw {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    y < dh,
                    x <= dw,
                    y0 < sh,
                    y1 < sh,
                    sw >= 1 && sw <= MAX_SIDE as usize,
                    sh >= 1 && sh <= MAX_SIDE as usize,
                    dw >= 1 && dw <= MAX_SIDE as usize,
                    dh >= 1 && dh <= MAX_SIDE as usize,
                    src_off + sw * sh * 4 <= dst_off,
                    dst_off + dw * dh * 4 <= chain.len(),
                    chain.len() == old(chain).len(),
                    forall|k: int| 0 <= k < (dst_off as int) ==> chain[k] == old(chain)[k],
                    forall|k: int| (dst_off + dw * dh * 4) as int <= k < (chain.len() as int)
                        ==> chain[k] == old(chain)[k],
                ]);
                verus_builtin::decreases(dw - x);
            });
            let x0 = if x * 2 < sw - 1 { x * 2 } else { sw - 1 };
            let x1 = if x * 2 + 1 < sw - 1 { x * 2 + 1 } else { sw - 1 };
            #[cfg(verus_keep_ghost)]
            proof! {
                assert(y0 * sw + x0 < sw * sh) by (nonlinear_arith)
                    requires y0 < sh, x0 < sw;
                assert(y0 * sw + x1 < sw * sh) by (nonlinear_arith)
                    requires y0 < sh, x1 < sw;
                assert(y1 * sw + x0 < sw * sh) by (nonlinear_arith)
                    requires y1 < sh, x0 < sw;
                assert(y1 * sw + x1 < sw * sh) by (nonlinear_arith)
                    requires y1 < sh, x1 < sw;
                assert(y * dw + x < dw * dh) by (nonlinear_arith)
                    requires y < dh, x < dw;
            }
            let o00 = src_off + (y0 * sw + x0) * 4;
            let o01 = src_off + (y0 * sw + x1) * 4;
            let o10 = src_off + (y1 * sw + x0) * 4;
            let o11 = src_off + (y1 * sw + x1) * 4;
            let dst = dst_off + (y * dw + x) * 4;

            let a00 = chain[o00 + 3] as u32;
            let a01 = chain[o01 + 3] as u32;
            let a10 = chain[o10 + 3] as u32;
            let a11 = chain[o11 + 3] as u32;
            let wa = a00 + a01 + a10 + a11;

            let mut k: usize = 0;
            while k < 3 {
                #[cfg(verus_keep_ghost)]
                verus_builtin_macros::verus_proof_expr!({
                    verus_builtin::invariant([
                        k <= 3,
                        o00 + 4 <= dst_off,
                        o01 + 4 <= dst_off,
                        o10 + 4 <= dst_off,
                        o11 + 4 <= dst_off,
                        dst >= dst_off,
                        dst + 4 <= dst_off + dw * dh * 4,
                        dst_off + dw * dh * 4 <= chain.len(),
                        chain.len() == old(chain).len(),
                        a00 <= 255 && a01 <= 255 && a10 <= 255 && a11 <= 255,
                        wa == a00 + a01 + a10 + a11,
                        forall|m: int| 0 <= m < (dst_off as int) ==> chain[m] == old(chain)[m],
                        forall|m: int| (dst_off + dw * dh * 4) as int <= m < (chain.len() as int)
                            ==> chain[m] == old(chain)[m],
                    ]);
                    verus_builtin::decreases(3 - k);
                });
                let c00 = chain[o00 + k] as u32;
                let c01 = chain[o01 + k] as u32;
                let c10 = chain[o10 + k] as u32;
                let c11 = chain[o11 + k] as u32;
                let out_c = if wa == 0 {
                    let s = c00 + c01 + c10 + c11 + 2;
                    #[cfg(verus_keep_ghost)]
                    proof! {
                        lemma_shr2_u8(s);
                    }
                    (s >> 2) as u8
                } else {
                    #[cfg(verus_keep_ghost)]
                    proof! {
                        lemma_mul_u8_u32(c00, a00);
                        lemma_mul_u8_u32(c01, a01);
                        lemma_mul_u8_u32(c10, a10);
                        lemma_mul_u8_u32(c11, a11);
                        lemma_box_weighted_bound(c00, a00, c01, a01, c10, a10, c11, a11);
                    }
                    ((c00 * a00 + c01 * a01 + c10 * a10 + c11 * a11 + wa / 2) / wa) as u8
                };
                chain[dst + k] = out_c;
                k += 1;
            }
            let sa = wa + 2;
            #[cfg(verus_keep_ghost)]
            proof! {
                lemma_shr2_u8(sa);
            }
            chain[dst + 3] = (sa >> 2) as u8;
            x += 1;
        }
        y += 1;
    }
}

/// Fill RGB of hole texels (`A <= HOLE_ALPHA`) in level `dst_off` (`w x h`) from coarser level `above_off` (`aw x ah`).
///
/// Non-hole texels are untouched; hole texels keep their original alpha and take RGB from `above`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    requires
        w >= 1 && w <= MAX_SIDE as usize,
        h >= 1 && h <= MAX_SIDE as usize,
        aw >= 1 && aw <= MAX_SIDE as usize,
        ah >= 1 && ah <= MAX_SIDE as usize,
        dst_off + w * h * 4 <= above_off,
        above_off + aw * ah * 4 <= old(chain).len(),
    ensures
        final(chain).len() == old(chain).len(),
        forall|k: int| 0 <= k < (dst_off as int) ==> final(chain)[k] == old(chain)[k],
        forall|k: int| (dst_off + w * h * 4) as int <= k < (old(chain).len() as int)
            ==> final(chain)[k] == old(chain)[k],
))]
pub fn fill_holes_level_in_chain(
    chain: &mut [u8],
    dst_off: usize,
    w: usize,
    h: usize,
    above_off: usize,
    aw: usize,
    ah: usize,
) {
    let mut y: usize = 0;
    while y < h {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                y <= h,
                w >= 1 && w <= MAX_SIDE as usize,
                h >= 1 && h <= MAX_SIDE as usize,
                aw >= 1 && aw <= MAX_SIDE as usize,
                ah >= 1 && ah <= MAX_SIDE as usize,
                dst_off + w * h * 4 <= above_off,
                above_off + aw * ah * 4 <= chain.len(),
                chain.len() == old(chain).len(),
                forall|k: int| 0 <= k < (dst_off as int) ==> chain[k] == old(chain)[k],
                forall|k: int| (dst_off + w * h * 4) as int <= k < (chain.len() as int)
                    ==> chain[k] == old(chain)[k],
            ]);
            verus_builtin::decreases(h - y);
        });
        #[cfg(verus_keep_ghost)]
        proof! {
            lemma_shr1_div2(y);
        }
        let ay_raw = y >> 1;
        let ay = if ay_raw < ah - 1 { ay_raw } else { ah - 1 };
        let mut x: usize = 0;
        while x < w {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    y < h,
                    x <= w,
                    ay < ah,
                    w >= 1 && w <= MAX_SIDE as usize,
                    h >= 1 && h <= MAX_SIDE as usize,
                    aw >= 1 && aw <= MAX_SIDE as usize,
                    ah >= 1 && ah <= MAX_SIDE as usize,
                    dst_off + w * h * 4 <= above_off,
                    above_off + aw * ah * 4 <= chain.len(),
                    chain.len() == old(chain).len(),
                    forall|k: int| 0 <= k < (dst_off as int) ==> chain[k] == old(chain)[k],
                    forall|k: int| (dst_off + w * h * 4) as int <= k < (chain.len() as int)
                        ==> chain[k] == old(chain)[k],
                ]);
                verus_builtin::decreases(w - x);
            });
            #[cfg(verus_keep_ghost)]
            proof! {
                assert(y * w + x < w * h) by (nonlinear_arith)
                    requires y < h, x < w;
            }
            let at = dst_off + (y * w + x) * 4;
            if chain[at + 3] <= HOLE_ALPHA {
                #[cfg(verus_keep_ghost)]
                proof! {
                    lemma_shr1_div2(x);
                }
                let ax_raw = x >> 1;
                let ax = if ax_raw < aw - 1 { ax_raw } else { aw - 1 };
                #[cfg(verus_keep_ghost)]
                proof! {
                    assert(ay * aw + ax < aw * ah) by (nonlinear_arith)
                        requires ay < ah, ax < aw;
                }
                let src = above_off + (ay * aw + ax) * 4;
                let r = chain[src];
                let g = chain[src + 1];
                let b = chain[src + 2];
                chain[at] = r;
                chain[at + 1] = g;
                chain[at + 2] = b;
            }
            x += 1;
        }
        y += 1;
    }
}

/// Choose the histogram alpha threshold `edge` (`1 <= edge <= 256`) whose kept count best matches `want`.
///
/// Mirrors `MipChain.KeepCoverage`'s histogram walk without unsigned underflow or divide-by-zero.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ret =>
    ensures
        1 <= ret <= 256,
))]
pub fn keep_coverage_edge(hist: &[u32; 256], want: u32) -> u32 {
    let mut have: u64 = 0;
    let want64: u64 = want as u64;
    let mut edge: u32 = 256;
    let mut a: usize = 255;
    let mut stopped = false;
    while a >= 1 && have < want64 && !stopped {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                1 <= a <= 255,
                1 <= edge <= 256,
                have <= (if stopped { 256 - a } else { 255 - a }) as u64 * (u32::MAX as u64),
            ]);
            verus_builtin::decreases((a, if stopped { 0int } else { 1int }));
        });
        let next = have + (hist[a] as u64);
        if next > want64 && (want64 - have) < (next - want64) {
            stopped = true;
        } else {
            have = next;
            edge = a as u32;
            if a == 1 {
                stopped = true;
            } else {
                a -= 1;
            }
        }
    }
    edge
}

/// Rescale alpha in `chain[off .. off + texels * 4]` so `want` texels stand past the cutout threshold.
///
/// Preserves RGB channels and guarantees no divide-by-zero (`1 <= edge <= 256`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    requires
        texels <= MAX_TOP_TEXELS as usize,
        off + texels * 4 <= old(chain).len(),
    ensures
        final(chain).len() == old(chain).len(),
        forall|k: int| 0 <= k < (off as int) ==> final(chain)[k] == old(chain)[k],
        forall|k: int| (off + texels * 4) as int <= k < (old(chain).len() as int)
            ==> final(chain)[k] == old(chain)[k],
))]
pub fn keep_coverage_slice(chain: &mut [u8], off: usize, texels: usize, want: u32) {
    let mut hist = [0u32; 256];
    let mut i: usize = 0;
    while i < texels {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= texels,
                texels <= MAX_TOP_TEXELS as usize,
                off + texels * 4 <= chain.len(),
                forall|b: int| 0 <= b < 256 ==> (hist[b] as usize) <= i,
            ]);
            verus_builtin::decreases(texels - i);
        });
        let a = chain[off + i * 4 + 3] as usize;
        hist[a] += 1;
        i += 1;
    }
    let edge = keep_coverage_edge(&hist, want);
    let mut j: usize = 0;
    while j < texels {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                j <= texels,
                texels <= MAX_TOP_TEXELS as usize,
                off + texels * 4 <= chain.len(),
                chain.len() == old(chain).len(),
                1 <= edge <= 256,
                forall|k: int| 0 <= k < (off as int) ==> chain[k] == old(chain)[k],
                forall|k: int| (off + texels * 4) as int <= k < (chain.len() as int)
                    ==> chain[k] == old(chain)[k],
            ]);
            verus_builtin::decreases(texels - j);
        });
        let idx = off + j * 4 + 3;
        let a = chain[idx] as u32;
        let scaled = (a * PAST_CUT) / edge;
        chain[idx] = if scaled > 255 { 255u8 } else { scaled as u8 };
        j += 1;
    }
}

/// Build levels `1..layout.levels` in place using `build_mip_level_in_chain`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    requires
        layout.wf(),
        layout.total <= (old(chain).len() as u64),
    ensures
        final(chain).len() == old(chain).len(),
))]
pub fn build_mips_in_chain(chain: &mut [u8], layout: &ChainLayout) {
    let levels = layout.levels as usize;
    if levels < 2 {
        return;
    }
    let mut i: usize = 1;
    while i < levels {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                1 <= i <= levels,
                levels == layout.levels as usize,
                layout.wf(),
                layout.total <= (chain.len() as u64),
                chain.len() == old(chain).len(),
            ]);
            verus_builtin::decreases(levels - i);
        });
        let sw = layout.lw[i - 1] as usize;
        let sh = layout.lh[i - 1] as usize;
        let dw = layout.lw[i] as usize;
        let dh = layout.lh[i] as usize;
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(layout.off[(i - 1) as int] <= layout.total);
            assert(layout.off[i as int] <= layout.total);
            assert((layout.off[(i - 1) as int] as int) + (sw as int) * (sh as int) * 4 == (layout.off[i as int] as int));
            assert((layout.off[i as int] as int) + (dw as int) * (dh as int) * 4 <= (layout.total as int));
        }
        let src_off = layout.off[i - 1] as usize;
        let dst_off = layout.off[i] as usize;
        build_mip_level_in_chain(chain, src_off, sw, sh, dst_off, dw, dh);
        i += 1;
    }
}

/// Build the full cutout mip chain in place (level 0 already sits at `chain[0 .. w*h*4]`).
///
/// Mirrors `MipChain.Chained` + `MipChain.Build`:
/// - Returns `0` (leaving `chain` untouched) if dimensions are invalid, buffer is too short,
///   or level 0 has no holes (`A <= 51`).
/// - Otherwise builds alpha-weighted mips, fills hole RGB from coarser levels top-down, and
///   rescales alpha coverage on levels `1..levels` when `force_coverage` is set (e.g. `.txi`
///   `blending punchthrough`) or level 0 has binary alpha.
/// - Returns `2` when alpha coverage was rescaled (`keep_coverage_slice`), or `1` when only
///   alpha-weighted RGB + hole fill ran (box-filtered alpha).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ret =>
    ensures
        final(chain).len() == old(chain).len(),
))]
pub fn build_cutout_chain_inplace_mode(
    chain: &mut [u8],
    w: u32,
    h: u32,
    force_coverage: bool,
) -> u8 {
    if w == 0 || h == 0 || w > MAX_SIDE || h > MAX_SIDE {
        return 0;
    }
    let layout = chain_layout(w, h, true, MAX_LEVELS);
    if layout.levels == 0 || layout.total > (chain.len() as u64) {
        return 0;
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        lemma_dim_mul_bound(w, h);
    }
    let top_texels: u32 = w * h;
    let top_bytes: usize = (top_texels as usize) * BPP;
    if !has_holes(&chain[0..top_bytes]) {
        return 0;
    }
    let (kept, soft) = count_top_alpha(&chain[0..top_bytes]);
    let keep_cov = force_coverage || !is_soft(soft as u64, top_texels as u64);

    build_mips_in_chain(chain, &layout);

    let levels = layout.levels as usize;
    if levels >= 2 {
        let mut l: usize = levels - 2;
        let mut done = false;
        while !done {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    l + 1 < levels,
                    levels == layout.levels as usize,
                    layout.wf(),
                    layout.total <= (chain.len() as u64),
                    chain.len() == old(chain).len(),
                ]);
                verus_builtin::decreases((if done { 0int } else { 1int }, l));
            });
            let lw = layout.lw[l] as usize;
            let lh = layout.lh[l] as usize;
            let aw = layout.lw[l + 1] as usize;
            let ah = layout.lh[l + 1] as usize;
            #[cfg(verus_keep_ghost)]
            proof! {
                assert(layout.off[l as int] <= layout.total);
                assert(layout.off[(l + 1) as int] <= layout.total);
                assert((layout.off[l as int] as int) + (lw as int) * (lh as int) * 4 == (layout.off[(l + 1) as int] as int));
                assert((layout.off[(l + 1) as int] as int) + (aw as int) * (ah as int) * 4 <= (layout.total as int));
            }
            let dst_off = layout.off[l] as usize;
            let above_off = layout.off[l + 1] as usize;
            fill_holes_level_in_chain(chain, dst_off, lw, lh, above_off, aw, ah);
            if l == 0 {
                done = true;
            } else {
                l -= 1;
            }
        }
    }

    if keep_cov && levels >= 2 {
        let mut l: usize = 1;
        while l < levels {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    1 <= l <= levels,
                    levels == layout.levels as usize,
                    layout.wf(),
                    layout.total <= (chain.len() as u64),
                    chain.len() == old(chain).len(),
                    top_texels == w * h,
                    top_texels > 0 && top_texels <= MAX_TOP_TEXELS,
                    kept <= top_texels,
                    layout.lw[0] == w && layout.lh[0] == h,
                ]);
                verus_builtin::decreases(levels - l);
            });
            #[cfg(verus_keep_ghost)]
            proof! {
                lemma_dim_mul_bound(layout.lw[l as int], layout.lh[l as int]);
                assert((layout.lw[l as int] as int) * (layout.lh[l as int] as int) <= (w as int) * (h as int)) by (nonlinear_arith)
                    requires
                        1 <= (layout.lw[l as int] as int) <= (w as int),
                        1 <= (layout.lh[l as int] as int) <= (h as int);
                assert(layout.off[l as int] <= layout.total);
                assert((layout.off[l as int] as int) + (layout.lw[l as int] as int) * (layout.lh[l as int] as int) * 4
                    <= (layout.total as int));
            }
            let off = layout.off[l] as usize;
            let level_texels = layout.lw[l] * layout.lh[l];
            let want = banker_round_target(kept, level_texels, top_texels);
            keep_coverage_slice(chain, off, level_texels as usize, want);
            l += 1;
        }
        return 2;
    }

    1
}

/// Build the full cutout mip chain in place with default binary-alpha coverage preservation.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ret =>
    ensures
        final(chain).len() == old(chain).len(),
))]
pub fn build_cutout_chain_inplace(chain: &mut [u8], w: u32, h: u32) -> bool {
    build_cutout_chain_inplace_mode(chain, w, h, false) != 0
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    #[test]
    fn chain_layout_and_bytes() {
        let l = chain_layout(8, 2, true, MAX_LEVELS);
        assert_eq!(l.levels, 4);
        assert_eq!((l.lw[0], l.lh[0]), (8, 2));
        assert_eq!((l.lw[3], l.lh[3]), (1, 1));
        assert_eq!(l.total, (16 + 4 + 2 + 1) * 4);
        assert_eq!(chain_bytes(8, 2, true), l.total);
        assert_eq!(chain_layout(64, 64, false, MAX_LEVELS).levels, 1);
    }

    #[test]
    fn alpha_weighted_box_mip() {
        let mut buf = vec![0u8; (4 + 1) * 4];
        for i in 0..4 {
            buf[i * 4] = (i * 85) as u8;
            buf[i * 4 + 1] = 255;
            buf[i * 4 + 2] = 0;
            buf[i * 4 + 3] = 255;
        }
        let l = chain_layout(2, 2, true, MAX_LEVELS);
        build_mips_in_chain(&mut buf, &l);
        assert_eq!(&buf[16..20], &[128, 255, 0, 255]);

        // Transparent black texel must not darken covered RGB.
        for i in 0..3 {
            buf[i * 4..i * 4 + 4].copy_from_slice(&[200, 100, 0, 255]);
        }
        buf[12..16].copy_from_slice(&[0, 0, 0, 0]);
        build_mips_in_chain(&mut buf, &l);
        assert_eq!(&buf[16..20], &[200, 100, 0, 191]);
    }

    #[test]
    fn cutout_chain_hole_fill_and_coverage() {
        let total = chain_bytes(8, 8, true) as usize;
        let mut leaf = vec![0u8; total];
        for i in 0..64 {
            leaf[i * 4..i * 4 + 4].copy_from_slice(&[200, 200, 200, 0]);
        }
        leaf[0..4].copy_from_slice(&[10, 20, 30, 255]);

        let mut soft = leaf.clone();
        soft[4..8].copy_from_slice(&[10, 20, 30, 150]);

        assert!(build_cutout_chain_inplace(&mut leaf, 8, 8));
        assert_eq!(&leaf[0..4], &[10, 20, 30, 255]);
        // Level 1 texel 0 sits right after the 64 level-0 texels.
        assert_eq!(&leaf[64 * 4..64 * 4 + 3], &[10, 20, 30]);
        assert_ne!(leaf[64 * 4 + 3], 64); // binary alpha rescaled

        assert!(build_cutout_chain_inplace(&mut soft, 8, 8));
        assert_eq!(soft[64 * 4 + 3], 101); // fractional alpha kept box mean

        let mut punch = leaf.clone();
        punch[4..8].copy_from_slice(&[10, 20, 30, 150]);
        assert_eq!(build_cutout_chain_inplace_mode(&mut punch, 8, 8, true), 2);
        assert_ne!(punch[64 * 4 + 3], 101); // punchthrough forces coverage rescale even with soft edge

        let mut stone = vec![0u8; total];
        for i in 0..64 {
            stone[i * 4..i * 4 + 4].copy_from_slice(&[90, 90, 90, 255]);
        }
        assert!(!build_cutout_chain_inplace(&mut stone, 8, 8));
    }
}
