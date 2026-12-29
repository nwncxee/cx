//! The post chain's integer and frame-order decisions (`cx_alloy::bloom` records the bloom; this is what it decides
//! with): the bloom chain's base size under `post.halfres`, its level sides and count, the compute tile, and the
//! render size and Halton jitter the TAA and FSR resolves share. The integer half is Verus-specified; the float
//! terms (render scale, jitter) are plain functions with tests.

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

use crate::math::scalar::round_ties_even_f32;

/// The bloom chain's deepest level count.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_LEVELS: i32 = 6;

/// A level keeps going while both its sides hold this many texels.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MIN_LEVEL_SIDE: i32 = 8;

/// TAA's jitter sequence length: Halton(2,3), eight points, then it repeats.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const JITTER_COUNT: i32 = 8;

/// Bloom level `i`'s side: `side` halved `i + 1` times, and never under one texel. A negative `i` reads as 0 and
/// halving stops at 31, past which every side is 1.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r >= 1,
        side >= 1 ==> r <= side,
))]
pub fn level(side: i32, i: i32) -> i32 {
    let n = if i < 0 {
        0
    } else if i > 30 {
        30
    } else {
        i
    };
    let mut s = side;
    let mut k: i32 = 0;
    while k <= n && s > 1 {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([0 <= k, k <= n + 1, n <= 30, side >= 1 ==> s <= side]);
            verus_builtin::decreases(n + 1 - k);
        });
        s /= 2;
        k += 1;
    }
    if s < 1 { 1 } else { s }
}

/// Half of a positive side, rounded up, written `m / 2 + m % 2` so `i32::MAX` cannot overflow; 0 for an empty side.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        m <= 0 ==> r == 0,
        m > 0 ==> (r > 0 && r <= m && r * 2 >= m && r * 2 - m <= 1),
))]
fn half_up(m: i32) -> i32 {
    if m <= 0 {
        return 0;
    }
    m / 2 + m % 2
}

/// One side of the bloom chain's base (the texel level 0 is a half of) under the quarter step: half the larger of
/// the input and the display, never above the input and never under 2.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r >= 2,
        src >= 2 ==> r <= src,
))]
fn quarter_side(src: i32, dst: i32) -> i32 {
    let h = half_up(if src > dst { src } else { dst });
    let m = if src < h { src } else { h };
    if m < 2 { 2 } else { m }
}

/// The bloom chain's base size for an `src` HDR input resolving into `dst`: the input itself, or, with
/// `post.halfres` on and the input or display past 1920x1080 (or upscaled into it, or upscaled at 1280 wide and
/// over), half the larger of the two, so level 0 is a quarter of the display per axis.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        !half ==> (r.0 == src_w && r.1 == src_h),
        (src_w >= 2 && src_h >= 2) ==> (r.0 <= src_w && r.1 <= src_h && r.0 >= 2 && r.1 >= 2),
))]
pub fn bloom_base_size(src_w: i32, src_h: i32, dst_w: i32, dst_h: i32, half: bool, upscaled: bool) -> (i32, i32) {
    if !half {
        return (src_w, src_h);
    }
    let quarter = src_w > 1920
        || src_h > 1080
        || dst_w > 1920
        || dst_h > 1080
        || dst_w > src_w
        || dst_h > src_h
        || (upscaled && src_w >= 1280);
    if !quarter {
        return (src_w, src_h);
    }
    (quarter_side(src_w, dst_w), quarter_side(src_h, dst_h))
}

/// How many bloom levels a `w` x `h` base gets: one more while both sides of the next keep
/// [`MIN_LEVEL_SIDE`] texels, at most [`MAX_LEVELS`], and at least one.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures 1 <= r && r <= 6,
))]
pub fn bloom_levels(w: i32, h: i32) -> i32 {
    let mut levels: i32 = 0;
    while levels < MAX_LEVELS {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([0 <= levels, levels <= 6]);
            verus_builtin::decreases(6 - levels);
        });
        let lw = level(w, levels);
        let lh = level(h, levels);
        if (if lw < lh { lw } else { lh }) < MIN_LEVEL_SIDE {
            break;
        }
        levels += 1;
    }
    if levels < 1 { 1 } else { levels }
}

/// The compute bloom's square tile side: 16 where the device runs 256 invocations to a group, else 8.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        (r == 8 || r == 16),
        r == 16 <==> max_invocations >= 256,
))]
pub fn bloom_group_for(max_invocations: u32) -> i32 {
    if max_invocations >= 256 { 16 } else { 8 }
}

/// Workgroups of a `tile` (one [`bloom_group_for`] answers: 8 or 16) covering `n` texels along one side; 0 for an
/// empty side or any other tile.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        (n <= 0 || (tile != 8 && tile != 16)) ==> r == 0,
        (n > 0 && (tile == 8 || tile == 16)) ==> (r > 0 && r * tile >= n && (r - 1) * tile < n),
))]
pub fn bloom_groups(n: i32, tile: i32) -> i32 {
    if n <= 0 {
        return 0;
    }
    if tile == 16 {
        n / 16 + if n % 16 == 0 { 0 } else { 1 }
    } else if tile == 8 {
        n / 8 + if n % 8 == 0 { 0 } else { 1 }
    } else {
        0
    }
}

/// The world's render size for a `display` side at render `scale` (`post.scale` under FSR, else 1): rounded half
/// to even, as .NET's `MathF.Round` does, and never under one pixel.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn render_size(display: i32, scale: f32) -> i32 {
    let r = round_ties_even_f32(display as f32 * scale) as i32;
    if r < 1 { 1 } else { r }
}

/// The texture LOD bias every owned material sample takes at render `scale`: `log2(scale)`, so a frame rendered at
/// fewer pixels picks the mips the display footprint would have, clamped at 0 so supersampling keeps its detail.
/// A scale that is not a positive finite number takes none (C# answered -inf or NaN for one).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn lod_bias(scale: f32) -> f32 {
    if !scale.is_finite() || scale <= 0.0 || scale >= 1.0 {
        return 0.0;
    }
    crate::alloy::pass::env::types::log2_f32(scale)
}

/// The radical inverse of `i` in base `b`: Halton's `i`th point.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn halton(mut i: i32, b: i32) -> f32 {
    let (mut f, mut r) = (1.0f32, 0.0f32);
    while i > 0 {
        f /= b as f32;
        r += f * (i % b) as f32;
        i /= b;
    }
    r
}

/// Steps to a pixel the jitter keeps to: the rasteriser snaps a triangle's corners to this grid, so a jitter on it moves
/// every corner alike. One off it moves each by its own rounding, which tilts the triangle's depth another way each frame
/// and has two surfaces of one plane take turns in front.
pub const JITTER_GRID: f32 = 256.0;

/// This frame's projection jitter in NDC for a `w` x `h` render: Halton(2,3) over `phases` frames (index from 1,
/// so the first point is not the origin), centred on zero, at most half a render pixel either way, on [`JITTER_GRID`].
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn jitter(seq: i32, w: i32, h: i32, phases: i32) -> (f32, f32) {
    let i = (seq & 0x7fff_ffff) % if phases > 1 { phases } else { 1 } + 1;
    let px = |h: f32| round_ties_even_f32((h - 0.5) * JITTER_GRID) / JITTER_GRID;
    let jx = px(halton(i, 2)) * 2.0 / (if w > 1 { w } else { 1 }) as f32;
    let jy = px(halton(i, 3)) * 2.0 / (if h > 1 { h } else { 1 }) as f32;
    (jx, jy)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_lod_bias_is_log2_of_the_scale_below_one_and_none_above() {
        assert!((lod_bias(0.67) + 0.5778).abs() < 1e-3, "{}", lod_bias(0.67));
        assert!((lod_bias(0.25) + 2.0).abs() < 1e-4, "{}", lod_bias(0.25));
        assert!((lod_bias(0.5) + 1.0).abs() < 1e-4);
        for s in [1.0, 1.5, 2.0, 0.0, -1.0, f32::NAN, f32::INFINITY] {
            assert_eq!(lod_bias(s), 0.0, "{s}");
        }
    }

    #[test]
    fn levels_halve_and_floor_at_one() {
        assert_eq!(level(1, 0), 1);
        assert_eq!(level(4, 2), 1);
        assert_eq!(level(64, 1), 16);
        assert_eq!(level(1920, 0), 960);
        assert_eq!(level(1921, 0), 960);
        assert_eq!(level(-8, 0), 1);
        assert_eq!(level(i32::MAX, 40), 1);
        assert_eq!(level(i32::MAX, 29), i32::MAX >> 30);
    }

    #[test]
    fn level_count_keeps_eight_texels() {
        assert_eq!(bloom_levels(4096, 4096), 6);
        assert_eq!(bloom_levels(64, 64), 3);
        assert_eq!(bloom_levels(8, 8), 1);
        assert_eq!(bloom_levels(0, 0), 1);
        assert_eq!(bloom_levels(1920, 16), 1);
    }

    #[test]
    fn base_size_steps_to_quarter_past_1080p() {
        assert_eq!(bloom_base_size(1920, 1080, 1920, 1080, true, false), (1920, 1080));
        assert_eq!(bloom_base_size(2544, 1378, 2544, 1378, true, false), (1272, 689));
        assert_eq!(bloom_base_size(1920, 1080, 1920, 1080, true, true), (960, 540));
        assert_eq!(bloom_base_size(320, 180, 320, 180, true, false), (320, 180));
        assert_eq!(bloom_base_size(2544, 1378, 2544, 1378, false, true), (2544, 1378));
        // an upscaled input: half the display, never above the input
        assert_eq!(bloom_base_size(1280, 720, 2560, 1440, true, true), (1280, 720));
        assert_eq!(bloom_base_size(1715, 965, 2560, 1440, true, true), (1280, 720));
        assert_eq!(bloom_base_size(1, 1, 4000, 4000, true, false), (2, 2));
    }

    #[test]
    fn tiles_follow_the_device() {
        assert_eq!(bloom_group_for(128), 8);
        assert_eq!(bloom_group_for(1024), 16);
        assert!(bloom_group_for(128) * bloom_group_for(128) <= 128);
        assert_eq!(bloom_groups(0, 8), 0);
        assert_eq!(bloom_groups(9, 8), 2);
        assert_eq!(bloom_groups(960, 16), 60);
        assert_eq!(bloom_groups(i32::MAX, 16), i32::MAX / 16 + 1);
        assert_eq!(bloom_groups(9, 4), 0);
    }

    #[test]
    fn render_size_rounds_half_to_even() {
        assert_eq!(render_size(2560, 0.67), 1715);
        assert_eq!(render_size(1, 0.67), 1);
        assert_eq!(render_size(2560, 1.0), 2560);
        assert_eq!(render_size(1920, 0.25), 480);
        assert_eq!(render_size(1013, 0.25), 253);
        assert_eq!(render_size(10, 0.25), 2);
        assert_eq!(render_size(0, 1.0), 1);
    }

    #[test]
    fn jitter_is_centred_and_repeats() {
        let (mut sx, mut sy) = (0.0f32, 0.0f32);
        for f in 0..JITTER_COUNT {
            let (jx, jy) = jitter(f, 1000, 500, JITTER_COUNT);
            assert!(jx.abs() <= 1.0 / 1000.0 + 1e-7 && jy.abs() <= 1.0 / 500.0 + 1e-7);
            sx += jx;
            sy += jy;
        }
        assert!(sx.abs() * 500.0 / JITTER_COUNT as f32 <= 0.1 && sy.abs() * 250.0 / JITTER_COUNT as f32 <= 0.1);
        assert_eq!(jitter(0, 1000, 500, JITTER_COUNT), jitter(JITTER_COUNT, 1000, 500, JITTER_COUNT));
        // the first point is Halton index 1: (0.5, 1/3), whose y is 42.67 steps under the centre
        let (jx, jy) = jitter(0, 2, 3, JITTER_COUNT);
        assert_eq!(jx, 0.0);
        assert!((jy + 43.0 / 256.0 * 2.0 / 3.0).abs() < 1e-7);
        // a negative sequence number masks into range rather than indexing below 1
        assert_eq!(jitter(i32::MIN, 1000, 500, JITTER_COUNT), jitter(0, 1000, 500, JITTER_COUNT));
        assert_eq!(jitter(5, 1000, 500, 0), jitter(0, 1000, 500, 1));
    }

    #[test]
    fn jitter_keeps_to_the_rasterisers_grid_and_still_spreads() {
        for (w, h, phases) in [(1280, 720, JITTER_COUNT), (1707, 960, 18), (853, 480, 72)] {
            let at = |f| {
                let (jx, jy) = jitter(f, w, h, phases);
                (jx * w as f32 * 0.5 * JITTER_GRID, jy * h as f32 * 0.5 * JITTER_GRID)
            };
            for f in 0..phases {
                let (x, y) = at(f);
                assert!((x - x.round()).abs() < 1e-3 && (y - y.round()).abs() < 1e-3, "{f}: {x}, {y}");
                assert!(x.abs() <= 128.0 && y.abs() <= 128.0);
                for g in 0..f {
                    assert_ne!((x.round(), y.round()), (at(g).0.round(), at(g).1.round()), "{f} and {g} of {phases}");
                }
            }
        }
    }
}
