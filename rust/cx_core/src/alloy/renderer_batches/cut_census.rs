//! Verus-verified batch-cut classification, cut-census tallying, and bulk
//! static-bucket `CullSrcRec` / group-start relocation (`AlloyRenderer.Batches.cs`).

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

use super::types::{
    BatchCutDecision, BatchCutKeyPod, CLASS_BLENDED, CLASS_CUTOUT, CUT_BUCKET_BLENDED,
    CUT_BUCKET_NONE, CUT_BUCKET_OPAQUE_CUTOUT, CUT_TERM_COUNT, CullSrcRecPod, LodTrisOut,
};

#[cfg(verus_keep_ghost)]
use super::types::{CLASS_OPAQUE, CLASS_WATER, CUT_MASK_ALL};

// ===========================================================================
// 1. Batch-Cut Classifier & Census Tally (Verus-Verified)
// ===========================================================================

/// Safe saturating `i64` addition without overflow.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(s =>
    ensures
        (b >= 0 && a > i64::MAX - b) ==> s == i64::MAX,
        (b < 0 && a < i64::MIN - b) ==> s == i64::MIN,
        (!(b >= 0 && a > i64::MAX - b) && !(b < 0 && a < i64::MIN - b)) ==> s == a + b,
))]
pub const fn sat_add_i64(a: i64, b: i64) -> i64 {
    if b >= 0 {
        if a > i64::MAX - b {
            i64::MAX
        } else {
            a + b
        }
    } else if a < i64::MIN - b {
        i64::MIN
    } else {
        a + b
    }
}

/// Safe saturating `i32` addition without overflow.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(s =>
    ensures
        (b >= 0 && a > i32::MAX - b) ==> s == i32::MAX,
        (b < 0 && a < i32::MIN - b) ==> s == i32::MIN,
        (!(b >= 0 && a > i32::MAX - b) && !(b < 0 && a < i32::MIN - b)) ==> s == a + b,
))]
pub const fn sat_add_i32(a: i32, b: i32) -> i32 {
    if b >= 0 {
        if a > i32::MAX - b {
            i32::MAX
        } else {
            a + b
        }
    } else if a < i32::MIN - b {
        i32::MIN
    } else {
        a + b
    }
}

/// Safe saturating `u32` subtraction by a non-negative `i32` delta.
/// Fixes C# `(uint)((int)r.Batch - g0)` underflow wrapping to `~4e9`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        delta <= 0 ==> r == v,
        (delta > 0 && (delta as u32) >= v) ==> r == 0,
        (delta > 0 && (delta as u32) < v) ==> r == v - (delta as u32),
))]
pub const fn sat_sub_u32_i32(v: u32, delta: i32) -> u32 {
    if delta <= 0 {
        v
    } else {
        let d = delta as u32;
        if d >= v { 0 } else { v - d }
    }
}

/// Safe saturating `u32` addition by a non-negative `i32` delta.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        delta <= 0 ==> r == v,
        (delta > 0 && v > u32::MAX - (delta as u32)) ==> r == u32::MAX,
        (delta > 0 && v <= u32::MAX - (delta as u32)) ==> r == v + (delta as u32),
))]
pub const fn sat_add_u32_i32(v: u32, delta: i32) -> u32 {
    if delta <= 0 {
        v
    } else {
        let d = delta as u32;
        if v > u32::MAX - d {
            u32::MAX
        } else {
            v + d
        }
    }
}

/// Total batch-cut classifier (`EmitBatchRow` cut decision + 11-term reason mask + census bucket).
///
/// Proves:
/// - `should_cut == 1` iff `cur_groups <= 0`, `!same_slots`, or any of the 12 batch-key fields changed.
/// - `cull_only_cut == 1 ==> should_cut == 1 && cur_groups > 0`.
/// - `reason_mask <= CUT_MASK_ALL` (`0x7FF`, every set bit index `< CUT_TERM_COUNT = 11`).
/// - `census_bucket` is strictly in `{0 (None), 1 (Opaque/Cutout), 2 (Blended)}`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(d =>
    ensures
        d.should_cut <= 1,
        d.cull_only_cut <= 1,
        d.census_bucket <= CUT_BUCKET_BLENDED,
        d.reason_mask <= CUT_MASK_ALL,
        cur_groups <= 0 ==> (d.should_cut == 1 && d.cull_only_cut == 0 && d.census_bucket == CUT_BUCKET_NONE && d.reason_mask == 0),
        d.cull_only_cut == 1 ==> (d.should_cut == 1 && cur_groups > 0),
        d.should_cut == 0 ==> (d.cull_only_cut == 0 && d.census_bucket == CUT_BUCKET_NONE && d.reason_mask == 0),
        (cur_groups > 0 && next.cls != prev.cls) ==> (d.should_cut == 1 && d.census_bucket == CUT_BUCKET_NONE),
        (cur_groups > 0 && d.should_cut == 1 && next.cls == prev.cls && next.cls >= 0 && next.cls <= CLASS_CUTOUT as i32) ==>
            d.census_bucket == CUT_BUCKET_OPAQUE_CUTOUT,
        (cur_groups > 0 && d.should_cut == 1 && next.cls == prev.cls && next.cls == CLASS_BLENDED as i32) ==>
            d.census_bucket == CUT_BUCKET_BLENDED,
        (cur_groups > 0 && same_slots && *prev == *next) ==> d.should_cut == 0,
        (next.cls == CLASS_WATER as i32) ==> d.census_bucket == CUT_BUCKET_NONE,
))]
pub const fn classify_batch_cut(
    cur_groups: i32,
    prev: &BatchCutKeyPod,
    next: &BatchCutKeyPod,
    same_slots: bool,
) -> BatchCutDecision {
    if cur_groups <= 0 {
        return BatchCutDecision {
            should_cut: 1,
            cull_only_cut: 0,
            census_bucket: CUT_BUCKET_NONE,
            _pad0: 0,
            reason_mask: 0,
            _pad1: 0,
        };
    }

    let d_vao = next.vao != prev.vao;
    let d_feat = next.feat != prev.feat;
    let d_dis = next.dis != prev.dis;
    let d_blend = next.blend != prev.blend;
    let d_cull = next.no_cull != prev.no_cull;
    let d_prim = next.mode != prev.mode;
    let d_lit = next.lit != prev.lit;
    let d_tex = next.tex != prev.tex || !same_slots;
    let d_gob = next.gob_key != prev.gob_key;
    let d_a2c = next.a2c != prev.a2c;
    let d_decal = next.decal != prev.decal;
    let d_cls = next.cls != prev.cls;

    let should_cut = !same_slots
        || d_lit
        || d_vao
        || d_tex
        || d_prim
        || d_feat
        || d_dis
        || d_cls
        || d_blend
        || d_cull
        || d_gob
        || d_a2c
        || d_decal;

    if !should_cut {
        return BatchCutDecision {
            should_cut: 0,
            cull_only_cut: 0,
            census_bucket: CUT_BUCKET_NONE,
            _pad0: 0,
            reason_mask: 0,
            _pad1: 0,
        };
    }

    let cull_only = d_cull
        && same_slots
        && !d_lit
        && !d_vao
        && (next.tex == prev.tex)
        && !d_prim
        && !d_feat
        && !d_dis
        && !d_cls
        && !d_blend;

    let bucket = if d_cls || next.cls < 0 {
        CUT_BUCKET_NONE
    } else if next.cls <= CLASS_CUTOUT as i32 {
        CUT_BUCKET_OPAQUE_CUTOUT
    } else if next.cls == CLASS_BLENDED as i32 {
        CUT_BUCKET_BLENDED
    } else {
        CUT_BUCKET_NONE
    };

    let mask: u16 = (if d_vao { 1u16 } else { 0u16 })
        + (if d_feat { 2u16 } else { 0u16 })
        + (if d_dis { 4u16 } else { 0u16 })
        + (if d_blend { 8u16 } else { 0u16 })
        + (if d_cull { 16u16 } else { 0u16 })
        + (if d_prim { 32u16 } else { 0u16 })
        + (if d_lit { 64u16 } else { 0u16 })
        + (if d_tex { 128u16 } else { 0u16 })
        + (if d_gob { 256u16 } else { 0u16 })
        + (if d_a2c { 512u16 } else { 0u16 })
        + (if d_decal { 1024u16 } else { 0u16 });

    BatchCutDecision {
        should_cut: 1,
        cull_only_cut: if cull_only { 1 } else { 0 },
        census_bucket: bucket,
        _pad0: 0,
        reason_mask: mask,
        _pad1: 0,
    }
}

/// Apply an 11-bit `reason_mask` to a `CUT_TERM_COUNT`-element counter slice (saturating, zero OOB).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    requires
        old(counts).len() >= CUT_TERM_COUNT,
    ensures
        final(counts).len() == old(counts).len(),
))]
pub fn apply_cut_census(counts: &mut [i64], mask: u16) {
    let mut m: u16 = mask;
    let mut t: usize = 0;
    while t < CUT_TERM_COUNT {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                t <= CUT_TERM_COUNT,
                counts.len() == old(counts).len(),
                counts.len() >= CUT_TERM_COUNT,
            ]);
            verus_builtin::decreases(CUT_TERM_COUNT - t);
        });
        if (m % 2) != 0 {
            counts[t] = sat_add_i64(counts[t], 1);
        }
        m = m / 2;
        t = t + 1;
    }
}

/// Saturating elementwise accumulation `dst[t] += src[t]` over all `CUT_TERM_COUNT` terms.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    requires
        old(dst).len() >= CUT_TERM_COUNT,
        src.len() >= CUT_TERM_COUNT,
    ensures
        final(dst).len() == old(dst).len(),
))]
pub fn add_cut_census_slices(dst: &mut [i64], src: &[i64]) {
    let mut t: usize = 0;
    while t < CUT_TERM_COUNT {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                t <= CUT_TERM_COUNT,
                dst.len() == old(dst).len(),
                dst.len() >= CUT_TERM_COUNT,
                src.len() >= CUT_TERM_COUNT,
            ]);
            verus_builtin::decreases(CUT_TERM_COUNT - t);
        });
        dst[t] = sat_add_i64(dst[t], src[t]);
        t = t + 1;
    }
}

/// Non-negative diff `out[t] = max(0, cur[t] - base[t])` over all `CUT_TERM_COUNT` terms.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    requires
        old(out).len() >= CUT_TERM_COUNT,
        cur.len() >= CUT_TERM_COUNT,
        base.len() >= CUT_TERM_COUNT,
    ensures
        final(out).len() == old(out).len(),
        forall|k: int| 0 <= k < CUT_TERM_COUNT as int ==> final(out)@[k] >= 0,
))]
pub fn diff_cut_census_slices(out: &mut [i64], cur: &[i64], base: &[i64]) {
    let mut t: usize = 0;
    while t < CUT_TERM_COUNT {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                t <= CUT_TERM_COUNT,
                out.len() == old(out).len(),
                out.len() >= CUT_TERM_COUNT,
                cur.len() >= CUT_TERM_COUNT,
                base.len() >= CUT_TERM_COUNT,
                forall|k: int| 0 <= k < t as int ==> out@[k] >= 0,
            ]);
            verus_builtin::decreases(CUT_TERM_COUNT - t);
        });
        let c = cur[t];
        let b = base[t];
        let diff = if c <= b {
            0
        } else if b < 0 && c > i64::MAX + b {
            i64::MAX
        } else {
            c - b
        };
        out[t] = diff;
        t = t + 1;
    }
}

// ===========================================================================
// 2. Bulk Static-Bucket Relocation & LOD Triangle Tally (Verus-Verified)
// ===========================================================================

/// Rebase a snapshotted static bucket's `CullSrcRecPod` batch/out_base offsets by `(-g0, -d0)`
/// and tally per-LOD triangles in one pass (`SnapshotStaticBucket`).
/// Fixes C# unchecked uint subtraction underflow and negative `IdxCount` triangle subtraction.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
    requires
        old(src).len() == d_count.len(),
        old(src).len() == d_lvl.len(),
    ensures
        final(src).len() == old(src).len(),
        out.lod0 >= 0 && out.lod1 >= 0 && out.lod2 >= 0,
))]
pub fn rebase_cull_src_and_tris(
    src: &mut [CullSrcRecPod],
    d_count: &[i32],
    d_lvl: &[u8],
    g0: i32,
    d0: i32,
) -> LodTrisOut {
    let n = src.len();
    let mut lt0: i32 = 0;
    let mut lt1: i32 = 0;
    let mut lt2: i32 = 0;
    let mut d: usize = 0;
    while d < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                d <= n,
                n == src.len(),
                n == old(src).len(),
                n == d_count.len(),
                n == d_lvl.len(),
                lt0 >= 0,
                lt1 >= 0,
                lt2 >= 0,
            ]);
            verus_builtin::decreases(n - d);
        });
        let mut r = src[d];
        r.batch = sat_sub_u32_i32(r.batch, g0);
        r.out_base = sat_sub_u32_i32(r.out_base, d0);
        src[d] = r;
        let cnt = d_count[d];
        let tris = if cnt > 0 { cnt / 3 } else { 0 };
        let lv = d_lvl[d];
        if lv == 0 {
            lt0 = sat_add_i32(lt0, tris);
        } else if lv == 1 {
            lt1 = sat_add_i32(lt1, tris);
        } else if lv == 2 {
            lt2 = sat_add_i32(lt2, tris);
        }
        d = d + 1;
    }
    LodTrisOut {
        lod0: lt0,
        lod1: lt1,
        lod2: lt2,
        _pad0: 0,
    }
}

/// Bulk relocate cached static `CullSrcRecPod` entries into destination `[0..src.len())`
/// adding `(g0, d0)` (or patching `batch` only when `batch_only` holds for in-place draws).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    requires
        src.len() <= old(dst).len(),
    ensures
        final(dst).len() == old(dst).len(),
))]
pub fn relocate_cull_src(
    src: &[CullSrcRecPod],
    dst: &mut [CullSrcRecPod],
    g0: i32,
    d0: i32,
    batch_only: bool,
) {
    let n = src.len();
    let mut d: usize = 0;
    while d < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                d <= n,
                n == src.len(),
                n <= dst.len(),
                dst.len() == old(dst).len(),
            ]);
            verus_builtin::decreases(n - d);
        });
        if batch_only {
            let mut cur = dst[d];
            cur.batch = sat_add_u32_i32(src[d].batch, g0);
            dst[d] = cur;
        } else {
            let mut r = src[d];
            r.batch = sat_add_u32_i32(r.batch, g0);
            r.out_base = sat_add_u32_i32(r.out_base, d0);
            dst[d] = r;
        }
        d = d + 1;
    }
}

/// Bulk copy + saturating offset for `_gStart` slices during static-bucket snapshot/replay.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    requires
        src.len() <= old(dst).len(),
    ensures
        final(dst).len() == old(dst).len(),
))]
pub fn offset_i32_slice(src: &[i32], dst: &mut [i32], delta: i32) {
    let n = src.len();
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n == src.len(),
                n <= dst.len(),
                dst.len() == old(dst).len(),
            ]);
            verus_builtin::decreases(n - i);
        });
        dst[i] = sat_add_i32(src[i], delta);
        i = i + 1;
    }
}

// ===========================================================================
// 3. End-to-End Verus Formal Contract Proofs
// ===========================================================================

#[cfg(verus_keep_ghost)]
verus! {
    /// Proves cut-classifier totality, exact mask ceiling `< (1 << CUT_TERM_COUNT)`,
    /// first-group boundary safety, and class-transition bucket suppression.
    pub fn prove_cut_census_totality_and_bounds(prev: BatchCutKeyPod, next: BatchCutKeyPod, same_slots: bool) {
        let first = classify_batch_cut(0, &prev, &next, same_slots);
        assert(first.should_cut == 1u8);
        assert(first.cull_only_cut == 0u8);
        assert(first.census_bucket == CUT_BUCKET_NONE);
        assert(first.reason_mask == 0u16);

        let same = classify_batch_cut(1, &prev, &prev, true);
        assert(same.should_cut == 0u8);
        assert(same.reason_mask == 0u16);

        let step = classify_batch_cut(1, &prev, &next, same_slots);
        assert(step.reason_mask <= CUT_MASK_ALL);
        assert(step.census_bucket <= CUT_BUCKET_BLENDED);
        if prev.cls == CLASS_WATER as i32 && next.cls == CLASS_WATER as i32 {
            assert(step.census_bucket == CUT_BUCKET_NONE);
        }
        if prev.cls == CLASS_OPAQUE as i32 && next.cls == CLASS_CUTOUT as i32 {
            assert(step.should_cut == 1u8 && step.census_bucket == CUT_BUCKET_NONE);
        }
    }
}
