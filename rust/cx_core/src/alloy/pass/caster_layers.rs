//! The layered caster bake's per-flush rules (`cx_alloy::caster::layers` records with them): the stride the
//! cut kinds' loose blocks sit apart at, the flag each kind's block carries for an alpha that is no blend weight, and how a target's queued
//! layers fold into the fewest depth clears. Verus-specified.

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

/// Cut kinds the cut block holds a loose block for: `Cutout`, `EnvAlpha`, `Coverage` and `Graded` (C# `CasterCut` 0..3;
/// the opaque kinds bind the solid stage, which reads no cut block).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CUT_KINDS: i32 = 4;

/// The hard cut-out (C# `CasterCut.Cutout`): past the cut the colour pass draws it solid, and a mip's alpha there is
/// the coverage-keeping rescale's, not an opacity.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CUT_HARD: i32 = 0;

/// The cut kind whose diffuse alpha is reflectivity (C# `CasterCut.EnvAlpha`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CUT_ENV_ALPHA: i32 = 1;

/// The widest stride the cut blocks take: a loose block of a few members at any uniform alignment a device
/// reports sits far under it, and the recording builds every kind's block on the stack.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CUT_STRIDE_MAX: i32 = 4096;

/// The narrowest a loose block is laid out at, and the least alignment its offsets take.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CUT_MIN: i32 = 16;

/// The stride between two cut kinds' loose blocks: the larger of the solid and masked programs' blocks (at least
/// [`CUT_MIN`]) rounded up to the device's uniform offset alignment (at least [`CUT_MIN`]). None for a negative
/// size or alignment, or past [`CUT_STRIDE_MAX`].
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        (plain < 0 || mask < 0 || align < 1 || plain > 4096 || mask > 4096 || align > 4096) ==> r.is_none(),
        r.is_some() ==> ({
            let a: int = if align > 16 { align as int } else { 16int };
            let s: int = if plain >= mask { if plain > 16 { plain as int } else { 16int } } else { if mask > 16 { mask as int } else { 16int } };
            r.unwrap() as int >= s && (r.unwrap() as int) < s + a && (r.unwrap() as int) % a == 0 && r.unwrap() <= 4096
        }),
))]
pub fn cut_stride(plain: i32, mask: i32, align: i32) -> Option<i32> {
    if plain < 0 || mask < 0 || align < 1 || plain > CUT_STRIDE_MAX || mask > CUT_STRIDE_MAX || align > CUT_STRIDE_MAX {
        return None;
    }
    let a = if align > CUT_MIN { align } else { CUT_MIN };
    let big = if plain >= mask { plain } else { mask };
    let s = if big > CUT_MIN { big } else { CUT_MIN };
    let t = s + a - 1;
    let q = t / a;
    #[cfg(verus_keep_ghost)]
    let m = t % a;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(0 <= m && m < a && q >= 0 && (t as int) == (q as int) * (a as int) + (m as int)) by (nonlinear_arith)
            requires t >= 0, a > 0, q == t / a, m == t % a;
        vstd::arithmetic::div_mod::lemma_mod_multiples_basic(q as int, a as int);
    }
    let r = q * a;
    if r > CUT_STRIDE_MAX { None } else { Some(r) }
}

/// The `uEnvAlpha` cut kind `kind`'s loose block carries: 1 where the diffuse alpha is no blend weight, so the dither
/// takes the record's fade alone ([`CUT_HARD`] and [`CUT_ENV_ALPHA`]), else 0.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (if kind == 0 || kind == 1 { 1i32 } else { 0i32 }),
))]
pub const fn cut_env(kind: i32) -> i32 {
    if kind == CUT_HARD || kind == CUT_ENV_ALPHA { 1 } else { 0 }
}

/// A queued layer repeats the one before it: it is cleared already.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CLEAR_SAME: u8 = 0;
/// A queued layer is the one past the open run: the run grows by it.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CLEAR_GROW: u8 = 1;
/// A queued layer past a gap (or the first): it opens a run, and the run before it is one clear.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CLEAR_OPEN: u8 = 2;

/// What queued layer `layer` does to a target's clears, its layers taken in ascending order: the open run
/// (when `open`) covers `first .. first + count` and its last layer is the one before this. A layer
/// inside the run is [`CLEAR_SAME`], the one right past it [`CLEAR_GROW`], any other [`CLEAR_OPEN`]. The run's end
/// is taken wide, so a run reaching `i32::MAX` cannot wrap into a layer it does not touch.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        !open ==> r == 2,
        open && first <= layer && (layer as int) < (first as int) + (count as int) ==> r == 0,
        open && first <= layer && (layer as int) == (first as int) + (count as int) ==> r == 1,
        open && !(first <= layer && (layer as int) <= (first as int) + (count as int)) ==> r == 2,
))]
pub const fn clear_step(open: bool, first: i32, count: i32, layer: i32) -> u8 {
    if !open || layer < first {
        return CLEAR_OPEN;
    }
    let end = first as i64 + count as i64;
    if (layer as i64) < end {
        CLEAR_SAME
    } else if layer as i64 == end {
        CLEAR_GROW
    } else {
        CLEAR_OPEN
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_stride_takes_the_larger_block_rounded_to_the_alignment() {
        assert_eq!(cut_stride(0, 0, 1), Some(16), "two empty blocks still take the least stride");
        assert_eq!(cut_stride(20, 36, 16), Some(48));
        assert_eq!(cut_stride(20, 36, 256), Some(256));
        assert_eq!(cut_stride(260, 12, 256), Some(512));
        assert_eq!(cut_stride(64, 64, 64), Some(64), "an aligned block keeps its size");
        assert_eq!(cut_stride(4000, 0, 256), Some(4096), "the widest stride");
        assert_eq!(cut_stride(4000, 0, 3000), None, "past the stack's block");
        assert_eq!(cut_stride(-1, 0, 16), None);
        assert_eq!(cut_stride(0, 0, 0), None);
    }

    #[test]
    fn the_stride_is_the_power_of_two_mask_the_shim_rounded_with() {
        for align in [1, 4, 16, 32, 64, 128, 256, 1024] {
            for big in 0..600 {
                let a = align.max(16);
                let want = (big.max(16) + a - 1) & !(a - 1);
                assert_eq!(cut_stride(big, big / 2, align), (want <= CUT_STRIDE_MAX).then_some(want), "align {align}, block {big}");
            }
        }
    }

    #[test]
    fn the_kinds_whose_alpha_is_no_blend_weight_carry_the_flag() {
        assert_eq!([cut_env(0), cut_env(1), cut_env(2), cut_env(3)], [1, 1, 0, 0], "a leaf and a mirror; not coverage, not glass");
    }

    #[test]
    fn sorted_layers_fold_into_runs() {
        let fold = |layers: &[i32]| {
            let mut runs: alloc::vec::Vec<(i32, i32)> = alloc::vec::Vec::new();
            for &l in layers {
                let open = !runs.is_empty();
                let (f, c) = runs.last().copied().unwrap_or((0, 0));
                match clear_step(open, f, c, l) {
                    CLEAR_SAME => {}
                    CLEAR_GROW => runs.last_mut().unwrap().1 += 1,
                    _ => runs.push((l, 1)),
                }
            }
            runs
        };
        assert_eq!(fold(&[0, 1, 2, 5, 5, 6, 9]), [(0, 3), (5, 2), (9, 1)]);
        assert_eq!(fold(&[3, 3, 3]), [(3, 1)]);
        assert_eq!(fold(&[]), []);
        assert_eq!(fold(&[i32::MAX - 1, i32::MAX]), [(i32::MAX - 1, 2)]);
        assert_eq!(clear_step(true, i32::MAX, 1, i32::MIN), CLEAR_OPEN, "a run at the top does not wrap to the bottom");
    }
}
