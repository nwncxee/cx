//! The colour cull's pure rules on Vulkan (`cx_alloy::cull`): its workgroups, the batch spans that rank-sort,
//! the phases' hi-Z and verdict modes, the pyramid's levels, and what part of the draw list a frame sends.

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

/// Draws one cull workgroup tests (`cx_cull_c.glsl`'s and `cx_cullsort_c.glsl`'s `local_size_x`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GROUP_SIZE: i32 = 64;

/// The pyramid stages' local size per axis, as `cx_hiz_c.glsl` declares it.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const HIZ_GROUP: i32 = 8;

/// The output sets (C# `CullPass.Phase*`): the prepass's (which writes the hi-Z verdicts), the colour pass's, the
/// retest's, and the planar mirror's, which is held only once a mirror asked for it.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PHASE_PREPASS: i32 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PHASE_COLOUR: i32 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PHASE_RETEST: i32 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PHASE_MIRROR: i32 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PHASES: i32 = 4;

/// The block's `uRej`: the hi-Z verdict buffer is ignored, written (the prepass's rejects), or read (the retest
/// draws only what the prepass rejected).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const REJ_OFF: i32 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const REJ_WRITE: i32 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const REJ_READ: i32 = 2;

/// `alloy.cull`: no cull, frustum and detail only, and those with the occlusion test.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MODE_OFF: i32 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MODE_HIZ: i32 = 2;

/// Unchanged bound slots bridged between two runs of moved ones: cheaper sent than an upload of their own.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BOUNDS_GAP: i32 = 16;

/// Changed bound indices one publish sorts in place; more and it scans the table against its mirror instead.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DIRTY_SCRATCH: i32 = 8192;

/// Cull workgroups covering `n` draws ([`GROUP_SIZE`] a group); 0 for none.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        n >= 0,
    ensures
        r >= 0,
        r * 64 >= n,
        r * 64 < n + 64,
))]
pub const fn groups(n: i32) -> i32 {
    n / GROUP_SIZE + if n % GROUP_SIZE == 0 { 0 } else { 1 }
}

/// Pyramid workgroups covering a level side of `n` texels ([`HIZ_GROUP`] a group); 0 for none.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        n >= 0,
    ensures
        r >= 0,
        r * 8 >= n,
        r * 8 < n + 8,
))]
pub const fn hiz_groups(n: i32) -> i32 {
    n / HIZ_GROUP + if n % HIZ_GROUP == 0 { 0 } else { 1 }
}

/// A staged frame's batch spans, each clamped into the frame's batches (C# `CullPassVk.Stage`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SortSpans {
    /// Batches below are opaque or cutout and compact directly.
    pub compact_below: i32,
    /// Batches from here on (water, additive) compact directly.
    pub sort_end: i32,
    /// Order-independent batches inside the sorted span, which compact directly too.
    pub no_sort_from: i32,
    pub no_sort_to: i32,
}

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExSortSpans(SortSpans);
}

/// The spans for `groups` batches: `sort_end` < 0 means every batch from `compact_below` on sorts.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        groups >= 0,
    ensures
        0 <= r.compact_below && r.compact_below <= groups,
        r.compact_below <= r.sort_end && r.sort_end <= groups,
        0 <= r.no_sort_from && r.no_sort_from <= r.no_sort_to && r.no_sort_to <= groups,
        sort_end < 0 ==> r.sort_end == groups,
))]
pub const fn sort_spans(groups: i32, compact_below: i32, no_sort_from: i32, no_sort_to: i32, sort_end: i32) -> SortSpans {
    let cb = clamp(compact_below, 0, groups);
    let se = if sort_end < 0 { groups } else { clamp(sort_end, cb, groups) };
    let nsf = clamp(no_sort_from, 0, groups);
    let nst = clamp(no_sort_to, nsf, groups);
    SortSpans { compact_below: cb, sort_end: se, no_sort_from: nsf, no_sort_to: nst }
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        lo <= hi,
    ensures
        lo <= r && r <= hi,
        lo <= v && v <= hi ==> r == v,
))]
const fn clamp(v: i32, lo: i32, hi: i32) -> i32 {
    if v < lo {
        lo
    } else if v > hi {
        hi
    } else {
        v
    }
}

/// Batch `g` rank-sorts back to front (`cx_cullsort_c.glsl`); false when the cull compacts it directly.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (g >= s.compact_below && g < s.sort_end && !(g >= s.no_sort_from && g < s.no_sort_to)),
))]
pub const fn is_sorted_batch(s: &SortSpans, g: i32) -> bool {
    g >= s.compact_below && g < s.sort_end && !(g >= s.no_sort_from && g < s.no_sort_to)
}

/// Some batch below `groups` sorts, so a set runs the rank-sort dispatch at all. Exact for spans
/// [`sort_spans`] made: false when the order-independent span covers the whole sorted one.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == ({
            let from = if s.compact_below > 0 { s.compact_below } else { 0 };
            let to = if s.sort_end < groups { s.sort_end } else { groups };
            from < to && !(s.no_sort_from <= from && s.no_sort_to >= to)
        }),
))]
pub const fn has_sorted_batches(s: &SortSpans, groups: i32) -> bool {
    let from = if s.compact_below > 0 { s.compact_below } else { 0 };
    let to = if s.sort_end < groups { s.sort_end } else { groups };
    from < to && !(s.no_sort_from <= from && s.no_sort_to >= to)
}

/// A phase's `uRej`: the prepass writes its rejects, the retest reads them, every other set ignores them.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        phase == 0 ==> r == 1,
        phase == 2 ==> r == 2,
        phase != 0 && phase != 2 ==> r == 0,
))]
pub const fn phase_rej(phase: i32) -> i32 {
    if phase == PHASE_PREPASS {
        REJ_WRITE
    } else if phase == PHASE_RETEST {
        REJ_READ
    } else {
        REJ_OFF
    }
}

/// A phase tests occlusion: asked to, with a pyramid standing that is the prior frame's for the prepass and this
/// frame's for every later set.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (occlude && pyramid && if phase == 0 { stale } else { fresh }),
))]
pub const fn phase_hiz(phase: i32, occlude: bool, pyramid: bool, stale: bool, fresh: bool) -> bool {
    occlude && pyramid && if phase == PHASE_PREPASS { stale } else { fresh }
}

/// The sets an upload sizes: the mirror's only once a mirror asked for it.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == if mirror_asked { 4i32 } else { 3i32 },
))]
pub const fn phases_held(mirror_asked: bool) -> i32 {
    if mirror_asked { PHASES } else { PHASE_MIRROR }
}

/// The pyramid's mip levels at `w` x `h` (each at least 1): down to 1x1.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        1 <= r && r <= 32,
))]
pub fn pyramid_levels(w: i32, h: i32) -> i32 {
    let w = if w < 1 { 1 } else { w };
    let h = if h < 1 { 1 } else { h };
    let mut levels = 1;
    while levels < 31 && ((w >> levels) > 0 || (h >> levels) > 0) {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([1 <= levels, levels <= 31]);
            verus_builtin::decreases(31 - levels);
        });
        levels += 1;
    }
    levels
}

/// Level `i`'s side of a pyramid `side` texels wide at level 0: never below 1.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        0 <= i && i < 32,
    ensures
        r >= 1,
))]
pub const fn level_side(side: i32, i: i32) -> i32 {
    let s = side >> i;
    if s < 1 { 1 } else { s }
}

/// The first draw record a frame sends: 0 for the whole list, `draw_n` for none. None changes when the caller
/// versions its list (`ver` >= 0), the buffer was not remade, and the version and length match the last upload;
/// only the tail from `dirty_from` goes when the list is the next version and grew or changed past it alone.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        draw_n >= 0,
        last_ver < i32::MAX,
    ensures
        0 <= r && r <= draw_n,
        ver < 0 || grown ==> r == 0,
        ver >= 0 && !grown && ver == last_ver && last_n == draw_n ==> r == draw_n,
))]
pub const fn src_from(ver: i32, grown: bool, last_ver: i32, last_n: i32, draw_n: i32, dirty_from: i32) -> i32 {
    if ver < 0 || grown {
        return 0;
    }
    if ver == last_ver && last_n == draw_n {
        return draw_n;
    }
    if dirty_from > 0 && dirty_from <= draw_n && last_ver >= 0 && ver == last_ver + 1 && last_n >= dirty_from {
        return dirty_from;
    }
    0
}

/// The detail thresholds the block carries, in pixels: full detail above the first, the lowest level below the
/// second (never above the first), both scaled by the bias. Zero for both when mesh detail is off.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn lod_px(on: bool, px1: f32, px2: f32, bias: f32) -> (f32, f32) {
    if !on {
        return (0.0, 0.0);
    }
    let bias = if bias > 0.01 { bias } else { 0.01 };
    let low = if px2 < px1 { px2 } else { px1 };
    (px1 / bias, low / bias)
}

/// A non-negative knob value, as the block takes it (a NaN reads as 0).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn non_negative(v: f32) -> f32 {
    if v > 0.0 { v } else { 0.0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_workgroup_takes_64_draws_and_a_pyramid_tile_8_texels() {
        assert_eq!((groups(0), groups(1), groups(64), groups(65)), (0, 1, 1, 2));
        assert_eq!((hiz_groups(1), hiz_groups(9)), (1, 2));
    }

    #[test]
    fn the_spans_clamp_into_the_frame_and_a_negative_end_sorts_to_the_last_batch() {
        assert_eq!(sort_spans(3, 2, 0, 0, -1), SortSpans { compact_below: 2, sort_end: 3, no_sort_from: 0, no_sort_to: 0 });
        assert_eq!(sort_spans(3, 9, 5, 1, 1), SortSpans { compact_below: 3, sort_end: 3, no_sort_from: 3, no_sort_to: 3 });
        assert_eq!(sort_spans(4, -2, 1, 2, 2), SortSpans { compact_below: 0, sort_end: 2, no_sort_from: 1, no_sort_to: 2 });
    }

    #[test]
    fn order_independent_batches_skip_the_sort() {
        // 0 opaque, 1 OIT, 2 additive (the C# OitNoSortDeviceCheck's spans)
        let s = SortSpans { compact_below: 1, sort_end: 2, no_sort_from: 1, no_sort_to: 2 };
        assert!(!has_sorted_batches(&s, 3) && !is_sorted_batch(&s, 1) && !is_sorted_batch(&s, 2));
        let s = SortSpans { compact_below: 1, sort_end: 3, no_sort_from: 1, no_sort_to: 2 };
        assert!(has_sorted_batches(&s, 3) && is_sorted_batch(&s, 2) && !is_sorted_batch(&s, 0));
    }

    #[test]
    fn the_prepass_writes_verdicts_against_the_stale_pyramid_and_the_retest_reads_them() {
        assert_eq!((phase_rej(PHASE_PREPASS), phase_rej(PHASE_RETEST), phase_rej(PHASE_COLOUR), phase_rej(PHASE_MIRROR)), (1, 2, 0, 0));
        assert!(phase_hiz(PHASE_PREPASS, true, true, true, false));
        assert!(!phase_hiz(PHASE_COLOUR, true, true, true, false));
        assert!(phase_hiz(PHASE_RETEST, true, true, false, true));
        assert!(!phase_hiz(PHASE_COLOUR, true, false, true, true));
        assert!(!phase_hiz(PHASE_COLOUR, false, true, true, true));
    }

    #[test]
    fn the_pyramid_runs_down_to_one_texel() {
        assert_eq!((pyramid_levels(1, 1), pyramid_levels(32, 32), pyramid_levels(960, 540), pyramid_levels(0, -3)), (1, 6, 10, 1));
        assert_eq!((level_side(32, 0), level_side(32, 5), level_side(32, 9), level_side(3, 1)), (32, 1, 1, 1));
    }

    #[test]
    fn a_versioned_list_sends_nothing_its_tail_or_everything() {
        assert_eq!(src_from(-1, false, 4, 10, 10, 0), 0, "unversioned: whole");
        assert_eq!(src_from(5, true, 5, 10, 10, 0), 0, "remade: whole");
        assert_eq!(src_from(5, false, 5, 10, 10, 0), 10, "same version and length: nothing");
        assert_eq!(src_from(6, false, 5, 10, 12, 10), 10, "next version grown past 10: the tail");
        assert_eq!(src_from(6, false, 5, 8, 12, 10), 0, "the old list did not reach the tail: whole");
        assert_eq!(src_from(7, false, 5, 10, 12, 10), 0, "a version skipped: whole");
    }

    #[test]
    fn detail_thresholds_follow_the_bias_and_never_cross() {
        assert_eq!(lod_px(false, 550.0, 240.0, 1.0), (0.0, 0.0));
        assert_eq!(lod_px(true, 550.0, 240.0, 0.5), (1100.0, 480.0));
        assert_eq!(lod_px(true, 200.0, 240.0, 1.0), (200.0, 200.0));
        assert_eq!(lod_px(true, 100.0, 50.0, 0.0), (10000.0, 5000.0));
        assert_eq!((non_negative(-1.0), non_negative(f32::NAN), non_negative(2.5)), (0.0, 0.0, 2.5));
    }
}
