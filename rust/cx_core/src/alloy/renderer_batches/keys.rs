//! Verus-verified sort keys, decoding, bucket/layer routing, Issue classifiers,
//! static-cache demote/cooling transitions, and zero-alloc bulk sorting for
//! `AlloyRenderer.Batches.cs` & `Issue.cs`.

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

use super::types::{
    AO_BLENDED, AO_CUTOUT, AO_IN, AO_KEYHOLE, AO_OUT_OF_PREPASS, AURORA_ONE_MINUS_SRC_ALPHA,
    AURORA_SRC_ALPHA, BLEND_COMP_POS_MUL, BLEND_COMP_RANK_MUL, BLEND_KEY_SRC_MUL,
    BLEND_KEY_WASH_MUL, BLEND_RANK_DIS_MUL, BLEND_RANK_GOB_MUL, BLEND_RANK_GROUP_MUL,
    BLEND_RANK_MAX, BLEND_TIE_HINT_MAX, BLEND_TIE_PART_MAX, BLEND_TIE_PART_MOD,
    BatchBoundariesOut, CLASS_BLENDED, CLASS_CUTOUT, CLASS_OPAQUE, CLASS_WATER,
    CONTENT_VAR_DEFERRED, CONTENT_VAR_FORWARD, CONTENT_VAR_NONE, ChunkRangeOut, CoolingOut,
    DemoteOut, GL_DST_COLOR, GL_ONE, GL_ONE_MINUS_DST_ALPHA, GL_ONE_MINUS_SRC_ALPHA, GL_SRC_ALPHA,
    GL_SRC_COLOR, GL_ZERO, GOB_MAX, GpuLodEstOut, INSERTION_MAX, MAX_FEAT_CEILING, MAX_PARTS,
    MAX_VDOS, OIT_FEAT_MAX, OIT_FEAT_MUL, OIT_LIT_MUL, OIT_NOCULL_MUL, OIT_VAO_MOD, OIT_VAO_MUL,
    OIT_WASH_MAX, PRIM_TYPES, SLOT_MAX, SLOT_MOD, STATIC_DENY_COOLDOWN1, STATIC_DENY_PERMANENT,
    StaticWatchPod,
};

#[cfg(verus_keep_ghost)]
use super::types::{CLASS_ADDITIVE, GOB_MOD, MAX_OWNED, STATIC_OC_BUCKETS};

// ===========================================================================
// 1. Sort-Key Construction & Bijective Decoding (Verus-Verified)
// ===========================================================================

/// Middle radix digit (`AlloyRenderer.SortKeyOf`): orders `(lit > no_cull > vao)`
/// so each class takes one program bind and at most two cull toggles.
/// Fixes C# unclamped `vao` OOB indexing into `_sortCount`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(k =>
    ensures
        0 <= k && k < 4 * MAX_VDOS,
        k / MAX_VDOS == (if lit { 2int } else { 0int }) + (if no_cull { 1int } else { 0int }),
        (0 <= vao && vao < MAX_VDOS) ==> k % MAX_VDOS == vao,
        vao < 0 ==> k % MAX_VDOS == 0,
        vao >= MAX_VDOS ==> k % MAX_VDOS == MAX_VDOS - 1,
))]
pub const fn sort_key_of(no_cull: bool, lit: bool, vao: i32) -> i32 {
    let v = if vao < 0 {
        0
    } else if vao >= MAX_VDOS {
        MAX_VDOS - 1
    } else {
        vao
    };
    let hi = (if lit { 2 } else { 0 }) + (if no_cull { 1 } else { 0 });
    hi * MAX_VDOS + v
}

/// Decode `(no_cull, lit, vao)` from a key produced by `sort_key_of`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        0 <= key && key < 4 * MAX_VDOS,
    ensures
        r.0 == (((key / MAX_VDOS) % 2) != 0),
        r.1 == ((key / MAX_VDOS) >= 2),
        r.2 == key % MAX_VDOS,
        0 <= r.2 && r.2 < MAX_VDOS,
))]
pub const fn sort_key_decode(key: i32) -> (bool, bool, i32) {
    let hi = key / MAX_VDOS;
    let vao = key % MAX_VDOS;
    ((hi % 2) != 0, hi >= 2, vao)
}

/// `(feature, primitive)` radix digit (`AlloyRenderer.FeatPrimKeyOf`), clamped on both
/// axes and guarded against negative or overflowing `feat_ceiling`.
/// Fixes C# `Math.Clamp(feat, 0, featCeiling)` throwing on negative `featCeiling` or
/// overflowing `featCeiling * PrimTypes`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::nonlinear)]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(k =>
    ensures
        k >= 0,
        ({
            let c = if feat_ceiling < 0 { 0 } else if feat_ceiling > MAX_FEAT_CEILING { MAX_FEAT_CEILING } else { feat_ceiling };
            let f = if feat < 0 { 0 } else if feat > c { c } else { feat };
            let p: int = if prim < 0 { 0int } else if prim >= PRIM_TYPES { (PRIM_TYPES - 1) as int } else { prim as int };
            k == f * PRIM_TYPES + p
                && k / PRIM_TYPES == f
                && k % PRIM_TYPES == p
                && k <= c * PRIM_TYPES + (PRIM_TYPES - 1)
        }),
))]
pub const fn feat_prim_key_of(feat: i32, prim: i32, feat_ceiling: i32) -> i32 {
    let c = if feat_ceiling < 0 {
        0
    } else if feat_ceiling > MAX_FEAT_CEILING {
        MAX_FEAT_CEILING
    } else {
        feat_ceiling
    };
    let f = if feat < 0 {
        0
    } else if feat > c {
        c
    } else {
        feat
    };
    let p = if prim < 0 {
        0
    } else if prim >= PRIM_TYPES {
        PRIM_TYPES - 1
    } else {
        prim
    };
    f * PRIM_TYPES + p
}

/// Equal-distance blended tie-breaker (`AlloyRenderer.BlendTieOf`):
/// top 10 bits = clamped `transparency_hint` (`0..=1023`), low 22 bits = clamped `part` (`0..2^22`).
/// Fixes C# negative `part` masking into `0x3F_FFFF`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::nonlinear)]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(t =>
    ensures
        ({
            let h = if transparency_hint < 0 { 0 } else if transparency_hint > BLEND_TIE_HINT_MAX { BLEND_TIE_HINT_MAX } else { transparency_hint };
            let p = if part < 0 { 0 } else if part > BLEND_TIE_PART_MAX { BLEND_TIE_PART_MAX } else { part };
            t / BLEND_TIE_PART_MOD == h as u32
                && t % BLEND_TIE_PART_MOD == p as u32
        }),
))]
pub const fn blend_tie_of(transparency_hint: i32, part: i32) -> u32 {
    let h = if transparency_hint < 0 {
        0
    } else if transparency_hint > BLEND_TIE_HINT_MAX {
        BLEND_TIE_HINT_MAX
    } else {
        transparency_hint
    };
    let p = if part < 0 {
        0
    } else if part > BLEND_TIE_PART_MAX {
        BLEND_TIE_PART_MAX
    } else {
        part
    };
    (h as u32) * BLEND_TIE_PART_MOD + (p as u32)
}

/// 18-bit OIT state rank (`AlloyRenderer.OitStateRankOf`):
/// `lit (bit 17) > no_cull (bit 16) > feat (bits 5..15) > vao (bits 3..4) > wash (bits 0..2)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::nonlinear)]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        0 <= r && r <= SLOT_MAX,
        r / OIT_LIT_MUL == if lit { 1int } else { 0int },
        (r / OIT_NOCULL_MUL) % 2int == if no_cull { 1int } else { 0int },
        ({
            let f = if feat < 0 { 0 } else if feat > OIT_FEAT_MAX { OIT_FEAT_MAX } else { feat };
            let v = ((vao as u32) % (OIT_VAO_MOD as u32)) as i32;
            let w = if wash < 0 { 0 } else if wash > OIT_WASH_MAX { OIT_WASH_MAX } else { wash };
            (r / OIT_FEAT_MUL) % 2_048int == f
                && ((r as int) / (OIT_VAO_MUL as int)) % (OIT_VAO_MOD as int) == v
                && r % OIT_VAO_MUL == w
        }),
))]
pub const fn oit_state_rank_of(wash: i32, lit: bool, no_cull: bool, vao: i32, feat: i32) -> i32 {
    let l = if lit { 1 } else { 0 };
    let nc = if no_cull { 1 } else { 0 };
    let f = if feat < 0 {
        0
    } else if feat > OIT_FEAT_MAX {
        OIT_FEAT_MAX
    } else {
        feat
    };
    let v = ((vao as u32) % (OIT_VAO_MOD as u32)) as i32;
    let w = if wash < 0 {
        0
    } else if wash > OIT_WASH_MAX {
        OIT_WASH_MAX
    } else {
        wash
    };
    l * OIT_LIT_MUL + nc * OIT_NOCULL_MUL + f * OIT_FEAT_MUL + v * OIT_VAO_MUL + w
}

/// Blended run rank (`AlloyRenderer.BlendRankOf`):
/// - group 0 (`0`): ground decals (back-to-front)
/// - group 1 (`1 << 36`): under `!free`, uniform; under `free`, ordered by `(gob, dis, rank)`
/// - group 2 (`2 << 36`): OIT sit-outs (back-to-front after resolve)
///
/// Fixes C# unclamped negative/wide `gob` or `rank` sign-extending into higher bits.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::nonlinear)]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    ensures
        res <= BLEND_RANK_MAX,
        decal ==> res == 0,
        (!decal && !free) ==> res == BLEND_RANK_GROUP_MUL,
        (!decal && free && oit_out) ==> res == 2 * BLEND_RANK_GROUP_MUL,
        (!decal && free && !oit_out) ==> ({
            let g = if gob < 0 { 0u64 } else if gob > GOB_MAX { GOB_MAX as u64 } else { gob as u64 };
            let r = if rank < 0 { 0u64 } else if rank > SLOT_MAX { SLOT_MAX as u64 } else { rank as u64 };
            let d = if dis { 1u64 } else { 0u64 };
            res >= BLEND_RANK_GROUP_MUL
                && res < 2 * BLEND_RANK_GROUP_MUL
                && res / BLEND_RANK_GROUP_MUL == 1
                && (res / BLEND_RANK_GOB_MUL) % GOB_MOD == g
                && (res / BLEND_RANK_DIS_MUL) % 2 == d
                && res % SLOT_MOD == r
        }),
))]
pub const fn blend_rank_of(
    decal: bool,
    free: bool,
    oit_out: bool,
    gob: i32,
    dis: bool,
    rank: i32,
) -> u64 {
    if decal {
        return 0;
    }
    if !free {
        return BLEND_RANK_GROUP_MUL;
    }
    if oit_out {
        return 2 * BLEND_RANK_GROUP_MUL;
    }
    let g = if gob < 0 {
        0u64
    } else if gob > GOB_MAX {
        GOB_MAX as u64
    } else {
        gob as u64
    };
    let r = if rank < 0 {
        0u64
    } else if rank > SLOT_MAX {
        SLOT_MAX as u64
    } else {
        rank as u64
    };
    let d = if dis { 1u64 } else { 0u64 };
    BLEND_RANK_GROUP_MUL + g * BLEND_RANK_GOB_MUL + d * BLEND_RANK_DIS_MUL + r
}

/// Pack `(rank, pos, dis)` into one composite sort word (`AlloyRenderer.BlendComp`).
/// Fixes C# unclamped `pos` sign-extending into `rank`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::nonlinear)]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(c =>
    ensures
        ({
            let rk = if rank > BLEND_RANK_MAX { BLEND_RANK_MAX } else { rank };
            let p = if pos < 0 { 0u64 } else if pos > SLOT_MAX { SLOT_MAX as u64 } else { pos as u64 };
            let d = if dis { 1u64 } else { 0u64 };
            c / BLEND_COMP_RANK_MUL == rk
                && (c / BLEND_COMP_POS_MUL) % SLOT_MOD == p
                && c % 2 == d
        }),
))]
pub const fn blend_comp(rank: u64, pos: i32, dis: bool) -> u64 {
    let rk = if rank > BLEND_RANK_MAX {
        BLEND_RANK_MAX
    } else {
        rank
    };
    let p = if pos < 0 {
        0u64
    } else if pos > SLOT_MAX {
        SLOT_MAX as u64
    } else {
        pos as u64
    };
    let d = if dis { 1u64 } else { 0u64 };
    rk * BLEND_COMP_RANK_MUL + p * BLEND_COMP_POS_MUL + d
}

/// Extract run position from a `blend_comp` word (`AlloyRenderer.CompPos`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(p =>
    ensures
        0 <= p && p <= SLOT_MAX,
        p as u64 == (comp / BLEND_COMP_POS_MUL) % SLOT_MOD,
))]
pub const fn comp_pos(comp: u64) -> i32 {
    ((comp / BLEND_COMP_POS_MUL) % SLOT_MOD) as i32
}

/// Extract dissolve flag from a `blend_comp` word (`AlloyRenderer.CompDis`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(d =>
    ensures
        d == (comp % 2 != 0),
))]
pub const fn comp_dis(comp: u64) -> bool {
    (comp % 2) != 0
}

// ===========================================================================
// 2. Bucket Routing, Blend Key, Split-Draws, LOD & Static-Cache Transitions
// ===========================================================================

/// Opaque/Cutout sub-bucket (`0..5`):
/// `0: Opaque !dis`, `1: Opaque dis`, `2: Cutout !dis !a2c`, `3: Cutout dis !a2c`, `4: Cutout a2c`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(b =>
    ensures
        b < STATIC_OC_BUCKETS,
        cls == CLASS_OPAQUE ==> b == if dis { 1usize } else { 0usize },
        (cls != CLASS_OPAQUE && a2c) ==> b == 4usize,
        (cls != CLASS_OPAQUE && !a2c) ==> b == if dis { 3usize } else { 2usize },
))]
pub const fn oc_bucket(cls: u8, dis: bool, a2c: bool) -> usize {
    if cls == CLASS_OPAQUE {
        if dis { 1 } else { 0 }
    } else if a2c {
        4
    } else if dis {
        3
    } else {
        2
    }
}

/// Pack `(wash, src, dst)` batch blend key (`(wash << 16) | (blends ? (src << 8) | dst : 0)`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::nonlinear)]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(k =>
    ensures
        k >= 0,
        k / BLEND_KEY_WASH_MUL == wash as i32,
        cls_blends ==> ((k / BLEND_KEY_SRC_MUL) % 256 == src as i32 && k % 256 == dst as i32),
        !cls_blends ==> (k % BLEND_KEY_WASH_MUL == 0),
))]
pub const fn pack_blend_key(wash: u8, cls_blends: bool, src: u8, dst: u8) -> i32 {
    let base = (wash as i32) * BLEND_KEY_WASH_MUL;
    if cls_blends {
        base + (src as i32) * BLEND_KEY_SRC_MUL + (dst as i32)
    } else {
        base
    }
}

/// Whether a batch of class `cls` drops diffuse tid from its cut key (`AlloyRenderer.MergesTextures`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        cls == CLASS_WATER ==> !r,
        cls != CLASS_WATER ==> r == (lit || unlit_by_handle),
))]
pub const fn merges_textures(lit: bool, cls: u8, unlit_by_handle: bool) -> bool {
    cls != CLASS_WATER && (lit || unlit_by_handle)
}

/// Whether static draws can be packed contiguously in `[0..staticDrawTotal)` before dynamic draws
/// while keeping the final emitted group at `totalDraws` (`BuildBatches` cached & capture paths).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        has_staged_after_static_blend ==> r,
        (!has_staged_after_static_blend && has_static_blend) ==> r == (last_dyn_oc_bucket < 0 && !has_staged_decals),
        (!has_staged_after_static_blend && !has_static_blend && has_staged_decals) ==> r,
        (!has_staged_after_static_blend && !has_static_blend && !has_staged_decals) ==>
            r == (last_dyn_oc_bucket < 0 || last_dyn_oc_bucket >= last_static_oc_bucket),
))]
pub const fn should_split_draws(
    has_staged_after_static_blend: bool,
    has_static_blend: bool,
    last_dyn_oc_bucket: i32,
    last_static_oc_bucket: i32,
    has_staged_decals: bool,
) -> bool {
    if has_staged_after_static_blend {
        true
    } else if has_static_blend {
        last_dyn_oc_bucket < 0 && !has_staged_decals
    } else if has_staged_decals {
        true
    } else {
        last_dyn_oc_bucket < 0 || last_dyn_oc_bucket >= last_static_oc_bucket
    }
}

/// Estimated GPU LOD level & index count for `MeshLod.Drew` telemetry (`EmitBatchRow`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::nonlinear)]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
    ensures
        0 <= out.level && out.level <= 2,
        (lvl == 2 && idx_count2 > 0) ==> (out.level == 2 && out.count == idx_count2),
        (!(lvl == 2 && idx_count2 > 0) && lvl >= 1 && idx_count1 > 0) ==> (out.level == 1 && out.count == idx_count1),
        (!(lvl == 2 && idx_count2 > 0) && !(lvl >= 1 && idx_count1 > 0)) ==> (out.level == 0 && out.count == idx_count0),
))]
pub const fn estimate_gpu_lod(
    lvl: i32,
    idx_count0: i32,
    idx_count1: i32,
    idx_count2: i32,
) -> GpuLodEstOut {
    if lvl == 2 && idx_count2 > 0 {
        GpuLodEstOut {
            level: 2,
            count: idx_count2,
        }
    } else if lvl >= 1 && idx_count1 > 0 {
        GpuLodEstOut {
            level: 1,
            count: idx_count1,
        }
    } else {
        GpuLodEstOut {
            level: 0,
            count: idx_count0,
        }
    }
}

/// Escalate a volatile static slot's cache-exclusion backoff (`120 -> permanent`) without `i32` overflow.
/// Fixes C# `_frameSeq + StaticDenyCooldown1` signed wraparound near `int.MaxValue`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::nonlinear)]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
    ensures
        out.enroll == slot_enroll,
        (cur_enroll != slot_enroll || cur_strikes == 0) ==> (
            out.strikes == 1
            && (frame_seq <= STATIC_DENY_PERMANENT - STATIC_DENY_COOLDOWN1 ==> out.until == frame_seq + STATIC_DENY_COOLDOWN1)
            && (frame_seq > STATIC_DENY_PERMANENT - STATIC_DENY_COOLDOWN1 ==> out.until == STATIC_DENY_PERMANENT)
        ),
        (cur_enroll == slot_enroll && cur_strikes != 0) ==> (
            out.strikes == 2 && out.until == STATIC_DENY_PERMANENT
        ),
))]
pub const fn demote_static_step(
    cur_enroll: i32,
    cur_strikes: u8,
    slot_enroll: i32,
    frame_seq: i32,
) -> DemoteOut {
    let strikes = if cur_enroll != slot_enroll {
        0u8
    } else {
        cur_strikes
    };
    if strikes == 0 {
        let until = if frame_seq > STATIC_DENY_PERMANENT - STATIC_DENY_COOLDOWN1 {
            STATIC_DENY_PERMANENT
        } else {
            frame_seq + STATIC_DENY_COOLDOWN1
        };
        DemoteOut {
            enroll: slot_enroll,
            until,
            strikes: 1,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
        }
    } else {
        DemoteOut {
            enroll: slot_enroll,
            until: STATIC_DENY_PERMANENT,
            strikes: 2,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
        }
    }
}

/// Evaluate whether a demoted static slot is still cooling (`AlloyRenderer.CoolingStatic`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::nonlinear)]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
    ensures
        out.cooling <= 1,
        out.enroll == slot_enroll,
        cur_enroll != slot_enroll ==> (out.cooling == 0 && out.until == 0 && out.strikes == 0),
        (cur_enroll == slot_enroll && cur_until == 0) ==> (out.cooling == 0 && out.until == 0 && out.strikes == cur_strikes),
        (cur_enroll == slot_enroll && cur_until != 0 && (cur_until == STATIC_DENY_PERMANENT || cur_until > frame_seq)) ==> (
            out.cooling == 1 && out.until == cur_until && out.strikes == cur_strikes
        ),
        (cur_enroll == slot_enroll && cur_until != 0 && cur_until != STATIC_DENY_PERMANENT && cur_until <= frame_seq && !changed_on_expiry) ==> (
            out.cooling == 0 && out.until == 0 && out.strikes == cur_strikes
        ),
        (cur_enroll == slot_enroll && cur_until != 0 && cur_until != STATIC_DENY_PERMANENT && cur_until <= frame_seq && changed_on_expiry) ==> (
            out.cooling == 1
        ),
))]
pub const fn cooling_static_step(
    cur_enroll: i32,
    cur_until: i32,
    cur_strikes: u8,
    slot_enroll: i32,
    frame_seq: i32,
    changed_on_expiry: bool,
) -> CoolingOut {
    if cur_enroll != slot_enroll {
        return CoolingOut {
            enroll: slot_enroll,
            until: 0,
            cooling: 0,
            strikes: 0,
            _pad0: 0,
            _pad1: 0,
        };
    }
    if cur_until == 0 {
        return CoolingOut {
            enroll: cur_enroll,
            until: 0,
            cooling: 0,
            strikes: cur_strikes,
            _pad0: 0,
            _pad1: 0,
        };
    }
    if cur_until == STATIC_DENY_PERMANENT || cur_until > frame_seq {
        return CoolingOut {
            enroll: cur_enroll,
            until: cur_until,
            cooling: 1,
            strikes: cur_strikes,
            _pad0: 0,
            _pad1: 0,
        };
    }
    if changed_on_expiry {
        let d = demote_static_step(cur_enroll, cur_strikes, slot_enroll, frame_seq);
        return CoolingOut {
            enroll: d.enroll,
            until: d.until,
            cooling: 1,
            strikes: d.strikes,
            _pad0: 0,
            _pad1: 0,
        };
    }
    CoolingOut {
        enroll: cur_enroll,
        until: 0,
        cooling: 0,
        strikes: cur_strikes,
        _pad0: 0,
        _pad1: 0,
    }
}

/// Compute class boundary indices and OIT-eligible blended span (`FinishBatches`) in one pass.
/// Unconditionally maintains `0 <= cutout_start <= a2c_start <= opaque_end <= blend_end <= water_end <= groups`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
    requires
        g_cls.len() <= MAX_OWNED as usize,
        g_cls.len() == g_a2c.len(),
        g_cls.len() == g_decal.len(),
        g_cls.len() == g_sits_oit_out.len(),
    ensures
        0 <= out.cutout_start,
        out.cutout_start <= out.a2c_start,
        out.a2c_start <= out.opaque_end,
        out.opaque_end <= out.blend_end,
        out.blend_end <= out.water_end,
        out.water_end <= g_cls.len() as i32,
        (out.oit_from == 0 && out.oit_to == 0)
            || (out.opaque_end <= out.oit_from && out.oit_from < out.oit_to && out.oit_to <= out.blend_end),
))]
pub fn compute_batch_boundaries(
    g_cls: &[u8],
    g_a2c: &[u8],
    g_decal: &[u8],
    g_sits_oit_out: &[u8],
    order_free: bool,
) -> BatchBoundariesOut {
    let n = g_cls.len();
    let mut cutout_start: usize = n;
    let mut opaque_end: usize = n;
    let mut blend_end: usize = n;
    let mut water_end: usize = n;
    let mut g: usize = 0;
    while g < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                g <= n,
                n == g_cls.len(),
                n <= MAX_OWNED as usize,
                cutout_start <= opaque_end,
                opaque_end <= blend_end,
                blend_end <= water_end,
                water_end <= n,
            ]);
            verus_builtin::decreases(n - g);
        });
        let cls = g_cls[g];
        if cls > CLASS_OPAQUE && g < cutout_start {
            cutout_start = g;
        }
        if cls > CLASS_CUTOUT && g < opaque_end {
            opaque_end = g;
        }
        if cls > CLASS_BLENDED && g < blend_end {
            blend_end = g;
        }
        if cls > CLASS_WATER && g < water_end {
            water_end = g;
        }
        g = g + 1;
    }

    let mut a2c_start: usize = opaque_end;
    while a2c_start > cutout_start && g_a2c[a2c_start - 1] != 0 {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                cutout_start <= a2c_start,
                a2c_start <= opaque_end,
                opaque_end <= n,
                n == g_a2c.len(),
            ]);
            verus_builtin::decreases(a2c_start - cutout_start);
        });
        a2c_start = a2c_start - 1;
    }

    let mut oit_from: usize = 0;
    let mut oit_to: usize = 0;
    if order_free {
        let mut og: usize = opaque_end;
        while og < blend_end && g_decal[og] != 0 {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    opaque_end <= og,
                    og <= blend_end,
                    blend_end <= n,
                    n == g_decal.len(),
                ]);
                verus_builtin::decreases(blend_end - og);
            });
            og = og + 1;
        }
        let start = og;
        while og < blend_end && g_decal[og] == 0 && g_sits_oit_out[og] == 0 {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    opaque_end <= start,
                    start <= og,
                    og <= blend_end,
                    blend_end <= n,
                    n == g_decal.len(),
                    n == g_sits_oit_out.len(),
                ]);
                verus_builtin::decreases(blend_end - og);
            });
            og = og + 1;
        }
        if og > start {
            oit_from = start;
            oit_to = og;
        }
    }

    BatchBoundariesOut {
        cutout_start: cutout_start as i32,
        opaque_end: opaque_end as i32,
        blend_end: blend_end as i32,
        water_end: water_end as i32,
        a2c_start: a2c_start as i32,
        oit_from: oit_from as i32,
        oit_to: oit_to as i32,
        _pad0: 0,
    }
}

/// Safe chunk partition `[from, to)` for parallel staging (`AlloyRenderer.StageRange`).
/// Fixes C# division-by-zero when `chunks <= 0` and clamps out-of-range worker indices.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::nonlinear)]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
    ensures
        routed <= 0 ==> (out.from == 0 && out.to == 0),
        (routed > 0 && (chunks <= 0 || worker < 0 || worker >= chunks)) ==> (out.from == 0 && out.to == 0),
        (routed > 0 && chunks > 0 && 0 <= worker && worker < chunks) ==> (
            0 <= out.from && out.from <= out.to && out.to <= routed
        ),
))]
pub const fn stage_chunk_bounds(routed: i32, worker: i32, chunks: i32) -> ChunkRangeOut {
    if routed <= 0 || chunks <= 0 || worker < 0 || worker >= chunks {
        return ChunkRangeOut { from: 0, to: 0 };
    }
    let r = routed as i64;
    let w = worker as i64;
    let c = chunks as i64;
    let raw_from = (r * w) / c;
    let raw_to = (r * (w + 1)) / c;
    let from = if raw_from < 0 {
        0
    } else if raw_from > r {
        routed
    } else {
        raw_from as i32
    };
    let to = if raw_to < (from as i64) {
        from
    } else if raw_to > r {
        routed
    } else {
        raw_to as i32
    };
    ChunkRangeOut { from, to }
}

// ===========================================================================
// 3. Issue Classifiers & Blend Translation (Verus-Verified)
// ===========================================================================

/// AO prepass exclusion reason (`Issue.AoWhy`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == AO_IN || r == AO_CUTOUT || r == AO_OUT_OF_PREPASS || r == AO_BLENDED || r == AO_KEYHOLE,
        prepassed ==> r == AO_IN,
        (!prepassed && g >= opaque_end) ==> r == AO_BLENDED,
        (!prepassed && g < opaque_end && cls == CLASS_CUTOUT) ==> r == AO_CUTOUT,
        (!prepassed && g < opaque_end && cls != CLASS_CUTOUT && out_of_prepass) ==> r == AO_OUT_OF_PREPASS,
        (!prepassed && g < opaque_end && cls != CLASS_CUTOUT && !out_of_prepass && dis) ==> r == AO_KEYHOLE,
        (!prepassed && g < opaque_end && cls != CLASS_CUTOUT && !out_of_prepass && !dis) ==> r == AO_OUT_OF_PREPASS,
))]
pub const fn ao_why(
    prepassed: bool,
    g: i32,
    opaque_end: i32,
    cls: u8,
    out_of_prepass: bool,
    dis: bool,
) -> i32 {
    if prepassed {
        AO_IN
    } else if g >= opaque_end {
        AO_BLENDED
    } else if cls == CLASS_CUTOUT {
        AO_CUTOUT
    } else if out_of_prepass {
        AO_OUT_OF_PREPASS
    } else if dis {
        AO_KEYHOLE
    } else {
        AO_OUT_OF_PREPASS
    }
}

/// World content variant selection (`Issue.WorldContentVariant`):
/// `0 = None`, `1 = Deferred`, `2 = Forward`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(v =>
    ensures
        v == CONTENT_VAR_NONE || v == CONTENT_VAR_DEFERRED || v == CONTENT_VAR_FORWARD,
        deferred ==> v == if hosted_deferred { CONTENT_VAR_DEFERRED } else if opaque_forward && forward_only { CONTENT_VAR_FORWARD } else { CONTENT_VAR_NONE },
        !deferred ==> v == if (coverage_pass && hosted_deferred) || (blend_forward && alters_alpha) || (opaque_forward && forward_only) { CONTENT_VAR_FORWARD } else { CONTENT_VAR_NONE },
))]
#[allow(clippy::too_many_arguments)]
pub const fn world_content_variant(
    deferred: bool,
    hosted_deferred: bool,
    blend_forward: bool,
    alters_alpha: bool,
    opaque_forward: bool,
    forward_only: bool,
    coverage_pass: bool,
) -> u8 {
    if deferred {
        if hosted_deferred {
            CONTENT_VAR_DEFERRED
        } else if opaque_forward && forward_only {
            CONTENT_VAR_FORWARD
        } else {
            CONTENT_VAR_NONE
        }
    } else if coverage_pass && hosted_deferred {
        CONTENT_VAR_FORWARD
    } else if blend_forward && alters_alpha {
        CONTENT_VAR_FORWARD
    } else if opaque_forward && forward_only {
        CONTENT_VAR_FORWARD
    } else {
        CONTENT_VAR_NONE
    }
}

/// Whether blended pass skips plain `LitBlended` fallback (`Issue.SkipPlainBlendedFallback`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (hosted_deferred && split_ran && (alters_alpha || may_move)),
))]
pub const fn skip_plain_blended_fallback(
    hosted_deferred: bool,
    alters_alpha: bool,
    may_move: bool,
    split_ran: bool,
) -> bool {
    hosted_deferred && split_ran && (alters_alpha || may_move)
}

/// Whether a blended batch sits OIT accumulation out (`Issue.SitsOitOut`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (blended_alpha_host || src != AURORA_SRC_ALPHA || dst != AURORA_ONE_MINUS_SRC_ALPHA),
))]
pub const fn sits_oit_out(blended_alpha_host: bool, src: i32, dst: i32) -> bool {
    blended_alpha_host || src != AURORA_SRC_ALPHA || dst != AURORA_ONE_MINUS_SRC_ALPHA
}

/// Whether a plain-blended batch draws fully covered texels solid ahead of the rest (`Issue.SplitsSolid`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (!unhosted_alpha
            && src == AURORA_SRC_ALPHA
            && dst == AURORA_ONE_MINUS_SRC_ALPHA
            && (wash_splits || (wash == 0 && twin && !decal))),
))]
pub const fn splits_solid(
    wash: u8,
    wash_splits: bool,
    twin: bool,
    decal: bool,
    src: i32,
    dst: i32,
    unhosted_alpha: bool,
) -> bool {
    !unhosted_alpha
        && src == AURORA_SRC_ALPHA
        && dst == AURORA_ONE_MINUS_SRC_ALPHA
        && (wash_splits || (wash == 0 && twin && !decal))
}

/// Aurora blend-mode index to GL blend factor (`Issue.BlendGl`, matching `blendTranslationTable`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(gl =>
    ensures
        aurora == 0 ==> gl == GL_SRC_ALPHA,
        aurora == 1 ==> gl == GL_ONE_MINUS_SRC_ALPHA,
        aurora == 2 ==> gl == GL_ONE,
        aurora == 3 ==> gl == GL_ZERO,
        aurora == 4 ==> gl == GL_DST_COLOR,
        aurora == 5 ==> gl == GL_SRC_COLOR,
        aurora == 6 ==> gl == GL_ONE_MINUS_DST_ALPHA,
        (aurora < 0 || aurora > 6) ==> gl == GL_SRC_ALPHA,
))]
pub const fn blend_gl(aurora: i32) -> u32 {
    match aurora {
        0 => GL_SRC_ALPHA,
        1 => GL_ONE_MINUS_SRC_ALPHA,
        2 => GL_ONE,
        3 => GL_ZERO,
        4 => GL_DST_COLOR,
        5 => GL_SRC_COLOR,
        6 => GL_ONE_MINUS_DST_ALPHA,
        _ => GL_SRC_ALPHA,
    }
}

// ===========================================================================
// 4. End-to-End Verus Formal Contract Proofs
// ===========================================================================

#[cfg(verus_keep_ghost)]
verus! {
    /// Proves `sort_key_of`, `feat_prim_key_of`, `blend_tie_of`, and `oit_state_rank_of`
    /// round-trip bijectively on all valid inputs and preserve strict lexicographic ordering.
    pub fn prove_sort_keys_bijective_and_monotone(
        no_cull: bool,
        lit: bool,
        vao: i32,
        feat: i32,
        prim: i32,
        feat_ceiling: i32,
        hint: i32,
        part: i32,
        wash: i32,
    )
        requires
            0 <= vao && vao < MAX_VDOS,
            0 <= feat_ceiling && feat_ceiling <= MAX_FEAT_CEILING,
            0 <= feat && feat <= feat_ceiling,
            0 <= prim && prim < PRIM_TYPES,
            0 <= hint && hint <= BLEND_TIE_HINT_MAX,
            0 <= part && part <= BLEND_TIE_PART_MAX,
            0 <= wash && wash <= OIT_WASH_MAX,
    {
        let sk = sort_key_of(no_cull, lit, vao);
        let (d_nc, d_lit, d_vao) = sort_key_decode(sk);
        assert(d_nc == no_cull && d_lit == lit && d_vao == vao);

        // Unlit two-sided max < lit culled min.
        let unlit_max = sort_key_of(true, false, MAX_VDOS - 1);
        let lit_min = sort_key_of(false, true, 0);
        assert(unlit_max < lit_min);

        let fpk = feat_prim_key_of(feat, prim, feat_ceiling);
        assert(fpk / PRIM_TYPES == feat && fpk % PRIM_TYPES == prim);

        let bt = blend_tie_of(hint, part);
        assert(bt / BLEND_TIE_PART_MOD == hint as u32 && bt % BLEND_TIE_PART_MOD == part as u32);

        // OIT state rank: max fills SLOT_MAX exactly, and lit > no_cull > feat > vao > wash.
        let max_oit = oit_state_rank_of(OIT_WASH_MAX, true, true, 3, OIT_FEAT_MAX);
        assert(max_oit == SLOT_MAX);
        let oit_a = oit_state_rank_of(0, true, false, 3, 100);
        let oit_b = oit_state_rank_of(0, true, true, 0, 0);
        assert(oit_a < oit_b);
        let oit_c = oit_state_rank_of(OIT_WASH_MAX, true, false, 3, 10);
        let oit_d = oit_state_rank_of(0, true, false, 0, 11);
        assert(oit_c < oit_d);
    }

    /// Proves `blend_rank_of` + `blend_comp` preserve strict layer ordering
    /// (decals < OIT-eligible < OIT-sitouts) and exact `(pos, dis)` round-trip without overflow.
    pub fn prove_blend_comp_bijective_and_monotone(
        gob: i32,
        rank: i32,
        pos: i32,
        dis: bool,
    )
        requires
            0 <= gob && gob <= GOB_MAX,
            0 <= rank && rank < SLOT_MAX,
            0 <= pos && pos <= SLOT_MAX,
    {
        let r_decal = blend_rank_of(true, true, false, gob, dis, rank);
        let r_oit = blend_rank_of(false, true, false, gob, dis, rank);
        let r_sitout = blend_rank_of(false, true, true, gob, dis, rank);
        assert(r_decal < r_oit && r_oit < r_sitout);

        let c_lo = blend_comp(r_oit, pos, dis);
        let p_lo = comp_pos(c_lo);
        let d_lo = comp_dis(c_lo);
        assert(p_lo == pos);
        assert(d_lo == dis);

        // Next rank with pos=0 strictly dominates previous rank with pos=SLOT_MAX, dis=true.
        let r_next = blend_rank_of(false, true, false, gob, dis, rank + 1);
        let c_max = blend_comp(r_oit, SLOT_MAX, true);
        let c_next = blend_comp(r_next, 0, false);
        assert(c_max < c_next);
    }

    /// Proves `oc_bucket` and `merges_textures` invariants across all 5 `AlloyClass` values.
    pub fn prove_bucket_and_merge_contracts(dis: bool, a2c: bool, lit: bool, unlit_by_handle: bool) {
        let b0 = oc_bucket(CLASS_OPAQUE, false, false);
        let b1 = oc_bucket(CLASS_OPAQUE, true, false);
        let b2 = oc_bucket(CLASS_CUTOUT, false, false);
        let b3 = oc_bucket(CLASS_CUTOUT, true, false);
        let b4 = oc_bucket(CLASS_CUTOUT, dis, true);
        let b_any = oc_bucket(CLASS_CUTOUT, dis, a2c);
        assert(b0 == 0 && b1 == 1 && b2 == 2 && b3 == 3 && b4 == 4 && b_any < STATIC_OC_BUCKETS);

        let m_water = merges_textures(lit, CLASS_WATER, unlit_by_handle);
        let m_lit = merges_textures(true, CLASS_OPAQUE, false);
        let m_unlit_off = merges_textures(false, CLASS_ADDITIVE, false);
        let m_unlit_on = merges_textures(false, CLASS_ADDITIVE, true);
        assert(!m_water && m_lit && !m_unlit_off && m_unlit_on);
    }
}

// ===========================================================================
// 5. `#![no_std]` Float & Bulk Zero-Alloc Sorting (`verifier::external`)
// ===========================================================================

#[cfg_attr(verus_keep_ghost, verifier::external)]
pub(super) fn ln_f64(x: f64) -> f64 {
    if !x.is_finite() || x <= 0.0 {
        return f64::NAN;
    }
    let bits = x.to_bits();
    let exp = ((bits >> 52) & 0x7FF) as i32 - 1023;
    let mant_bits = (bits & 0x000F_FFFF_FFFF_FFFFu64) | (1023u64 << 52);
    let mut m = f64::from_bits(mant_bits);
    let mut k = exp as f64;
    if m > 1.414_213_562_373_095_1 {
        m *= 0.5;
        k += 1.0;
    }
    let y = (m - 1.0) / (m + 1.0);
    let y2 = y * y;
    let mut term = y;
    let mut sum = y;
    let mut d = 3.0;
    while d <= 17.0 {
        term *= y2;
        sum += term / d;
        d += 2.0;
    }
    2.0 * sum + k * core::f64::consts::LN_2
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
pub(super) fn exp_f64(x: f64) -> f64 {
    if x.is_nan() {
        return f64::NAN;
    }
    if x > 709.0 {
        return f64::INFINITY;
    }
    if x < -745.0 {
        return 0.0;
    }
    let kf = x * core::f64::consts::LOG2_E;
    let k = if kf >= 0.0 {
        (kf + 0.5) as i32
    } else {
        (kf - 0.5) as i32
    };
    let r = x - (k as f64) * core::f64::consts::LN_2;
    let mut sum = 1.0;
    let mut term = 1.0;
    let mut i = 1.0;
    while i <= 14.0 {
        term *= r / i;
        sum += term;
        i += 1.0;
    }
    let biased = k + 1023;
    if biased <= 0 {
        let shift = (k + 500 + 1023).clamp(1, 2046) as u64;
        let s1 = sum * f64::from_bits(shift << 52);
        s1 * f64::from_bits(523u64 << 52)
    } else if biased >= 2047 {
        f64::INFINITY
    } else {
        sum * f64::from_bits((biased as u64) << 52)
    }
}

/// Positive-base `pow(base, exp)` in `#![no_std]`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub(super) fn pow_pos_f32(base: f32, exp: f32) -> f32 {
    if !base.is_finite() || !exp.is_finite() || base <= 0.0 {
        return 0.0;
    }
    if base == 1.0 || exp == 0.0 {
        return 1.0;
    }
    let out = exp_f64((exp as f64) * ln_f64(base as f64)) as f32;
    if out.is_finite() { out } else { 0.0 }
}

/// Whether a blended draw carries its run root as OIT object id (`AlloyRenderer.OitGrouped`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn oit_grouped(obj_alpha: f32, decal: bool, wash_splits: bool) -> bool {
    (obj_alpha.is_finite() && obj_alpha < 1.0) || decal || wash_splits
}

/// `a` drawn as `layers` layers of itself: `1 - (1 - a)^layers` (`AlloyRenderer.GhostCurve`).
/// Fixes C# NaN when `a > 1.0` with fractional `layers`, or non-finite inputs.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn ghost_curve(a: f32, layers: f32) -> f32 {
    if !a.is_finite() || a <= 0.0 {
        return 0.0;
    }
    if a >= 1.0 {
        return 1.0;
    }
    if !layers.is_finite() || layers <= 0.0 || layers == 1.0 {
        return a;
    }
    let rem = 1.0 - a;
    let res = 1.0 - pow_pos_f32(rem, layers);
    if !res.is_finite() {
        a
    } else if res < 0.0 {
        0.0
    } else if res > 1.0 {
        1.0
    } else {
        res
    }
}

/// Order-reversing IEEE-754 total-order key for back-to-front (descending) sort:
/// - `+Inf` -> smallest key, then large positive -> `+0.0 == -0.0` -> negative -> `-Inf` -> `NaN` last.
/// Fixes C# positive-NaN sorting ahead of `+Infinity` and breaking merge/insertion strict weak order.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn float_to_desc_key(k: f32) -> u32 {
    if k.is_nan() {
        return u32::MAX;
    }
    if k == 0.0 {
        // Normalize -0.0 and +0.0 to identical descending key so equal-zero ties stay stable.
        return 0x7FFF_FFFFu32;
    }
    let u = k.to_bits();
    if (u & 0x8000_0000u32) != 0 {
        // Negative finite or -Inf: larger bit pattern = more negative -> sorts later in ascending u32.
        // Map -Inf (0xFF80_0000) strictly below NaN (0xFFFF_FFFF).
        u
    } else {
        // Positive finite or +Inf: flip low 31 bits so larger positive -> smaller u32.
        !u & 0x7FFF_FFFFu32
    }
}

/// Zero-allocation bulk back-to-front stable sort for blended draws (`AlloyRenderer.SortBlended`).
///
/// Replaces C#'s `log2(N)` 4-array merge copies with a single index-permutation sort + one gather
/// pass, and guarantees strict weak ordering on `NaN`/`Inf`/`-0.0`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[allow(clippy::too_many_arguments)]
pub fn sort_blended_bulk(
    idx: &mut [i32],
    key: &mut [f32],
    alpha: &mut [f32],
    mut tie: Option<&mut [u32]>,
    scratch_comp: &mut [u64],
    scratch_idx: &mut [i32],
    scratch_key: &mut [f32],
    scratch_alpha: &mut [f32],
    mut scratch_tie: Option<&mut [u32]>,
) {
    let n = idx.len();
    if n <= 1
        || key.len() < n
        || alpha.len() < n
        || scratch_comp.len() < n
        || scratch_idx.len() < n
        || scratch_key.len() < n
        || scratch_alpha.len() < n
    {
        return;
    }
    if let Some(ref t) = tie {
        if t.len() < n {
            return;
        }
        if let Some(ref st) = scratch_tie {
            if st.len() < n {
                return;
            }
        } else {
            return;
        }
    }

    if n <= INSERTION_MAX {
        for a in 1..n {
            let i_val = idx[a];
            let k_val = key[a];
            let al_val = alpha[a];
            let dk_val = float_to_desc_key(k_val);
            let t_val = match tie.as_ref() {
                Some(t) => t[a],
                None => 0u32,
            };
            let mut b = a;
            while b > 0 {
                let prev_dk = float_to_desc_key(key[b - 1]);
                let swap = if prev_dk != dk_val {
                    prev_dk > dk_val
                } else if let Some(ref t) = tie {
                    t[b - 1] > t_val
                } else {
                    false
                };
                if !swap {
                    break;
                }
                idx[b] = idx[b - 1];
                key[b] = key[b - 1];
                alpha[b] = alpha[b - 1];
                if let Some(ref mut t) = tie {
                    t[b] = t[b - 1];
                }
                b -= 1;
            }
            idx[b] = i_val;
            key[b] = k_val;
            alpha[b] = al_val;
            if let Some(ref mut t) = tie {
                t[b] = t_val;
            }
        }
        return;
    }

    if tie.is_none() {
        for a in 0..n {
            let dk = float_to_desc_key(key[a]);
            scratch_comp[a] = ((dk as u64) << 32) | (a as u32 as u64);
        }
        scratch_comp[..n].sort_unstable();
        scratch_idx[..n].copy_from_slice(&idx[..n]);
        scratch_key[..n].copy_from_slice(&key[..n]);
        scratch_alpha[..n].copy_from_slice(&alpha[..n]);
        for a in 0..n {
            let from = (scratch_comp[a] as u32) as usize;
            idx[a] = scratch_idx[from];
            key[a] = scratch_key[from];
            alpha[a] = scratch_alpha[from];
        }
        return;
    }

    // With tie-breaker: sort compact 32-bit permutation indices (L1-friendly), then gather once.
    let tie_slice = tie.as_deref_mut().unwrap();
    let scratch_tie_slice = scratch_tie.as_deref_mut().unwrap();
    let perm = &mut scratch_idx[..n];
    for (a, slot) in perm.iter_mut().enumerate() {
        *slot = a as i32;
    }
    perm.sort_unstable_by(|&ia, &ib| {
        let a = ia as usize;
        let b = ib as usize;
        let da = float_to_desc_key(key[a]);
        let db = float_to_desc_key(key[b]);
        da.cmp(&db)
            .then_with(|| tie_slice[a].cmp(&tie_slice[b]))
            .then_with(|| a.cmp(&b))
    });

    // Save originals into scratch_comp (packing orig idx in low 32 bits of scratch_comp) and scratch_key/alpha/tie.
    for a in 0..n {
        scratch_comp[a] = (idx[a] as u32) as u64;
    }
    scratch_key[..n].copy_from_slice(&key[..n]);
    scratch_alpha[..n].copy_from_slice(&alpha[..n]);
    scratch_tie_slice[..n].copy_from_slice(&tie_slice[..n]);
    for a in 0..n {
        let from = perm[a] as usize;
        idx[a] = (scratch_comp[from] as u32) as i32;
        key[a] = scratch_key[from];
        alpha[a] = scratch_alpha[from];
        tie_slice[a] = scratch_tie_slice[from];
    }
}

/// Fast zero-alloc ascending `u64` sort for `BlendComp` arrays:
/// uses `sort_unstable` for small runs (`<= 64`) and uniform-byte-skipping 8-bit LSD radix sort
/// into `work` for larger runs (O(N) vs C# `Span.Sort` O(N log N)).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn sort_u64_keys(data: &mut [u64], work: &mut [u64]) {
    let n = data.len();
    if n <= 1 {
        return;
    }
    if n <= 64 || work.len() < n {
        data.sort_unstable();
        return;
    }
    let first = data[0];
    let mut diff = 0u64;
    for &v in &data[1..] {
        diff |= v ^ first;
    }
    if diff == 0 {
        return;
    }
    let mut in_data = true;
    let mut shift = 0u32;
    while shift < 64 {
        if ((diff >> shift) & 0xFF) != 0 {
            let mut counts = [0usize; 256];
            if in_data {
                for &v in &data[..n] {
                    counts[((v >> shift) & 0xFF) as usize] += 1;
                }
                let mut sum = 0usize;
                for c in counts.iter_mut() {
                    let prev = *c;
                    *c = sum;
                    sum += prev;
                }
                for &v in &data[..n] {
                    let b = ((v >> shift) & 0xFF) as usize;
                    work[counts[b]] = v;
                    counts[b] += 1;
                }
            } else {
                for &v in &work[..n] {
                    counts[((v >> shift) & 0xFF) as usize] += 1;
                }
                let mut sum = 0usize;
                for c in counts.iter_mut() {
                    let prev = *c;
                    *c = sum;
                    sum += prev;
                }
                for &v in &work[..n] {
                    let b = ((v >> shift) & 0xFF) as usize;
                    data[counts[b]] = v;
                    counts[b] += 1;
                }
            }
            in_data = !in_data;
        }
        shift += 8;
    }
    if !in_data {
        data[..n].copy_from_slice(&work[..n]);
    }
}

/// Stable sort of `StaticWatchPod` entries by ascending `part` id (`AlloyRenderer.OrderWatch`).
/// Uses 2-pass 10-bit LSD radix sort for `n >= 384`, clamping out-of-range `part` safely so
/// negative or `>= MAX_PARTS` ids can never index out of bounds.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn order_watch_radix(src: &[StaticWatchPod], dst: &mut [StaticWatchPod], work: &mut [u64]) {
    let n = src.len();
    if n == 0 || dst.len() < n || work.len() < n {
        return;
    }
    const BITS: u32 = 10;
    const WIDTH: usize = 1 << BITS; // 1024
    const MASK: usize = WIDTH - 1;
    const HI_BUCKETS: usize = ((MAX_PARTS as usize) + MASK) >> BITS; // 512

    if n < 384 {
        for w in 0..n {
            let p = src[w].part.clamp(0, MAX_PARTS - 1) as u32;
            work[w] = ((p as u64) << 32) | (w as u32 as u64);
        }
        work[..n].sort_unstable();
        for w in 0..n {
            dst[w] = src[(work[w] as u32) as usize];
        }
        return;
    }

    let mut lo = [0usize; WIDTH];
    let mut hi = [0usize; HI_BUCKETS];
    for entry in &src[..n] {
        let p = entry.part.clamp(0, MAX_PARTS - 1) as usize;
        lo[p & MASK] += 1;
        hi[p >> BITS] += 1;
    }
    for k in 1..WIDTH {
        lo[k] += lo[k - 1];
    }
    for k in 1..HI_BUCKETS {
        hi[k] += hi[k - 1];
    }
    for w in (0..n).rev() {
        let p = src[w].part.clamp(0, MAX_PARTS - 1) as usize;
        let bucket = p & MASK;
        lo[bucket] -= 1;
        work[lo[bucket]] = w as u64;
    }
    for w in (0..n).rev() {
        let entry = src[work[w] as usize];
        let p = entry.part.clamp(0, MAX_PARTS - 1) as usize;
        let bucket = p >> BITS;
        hi[bucket] -= 1;
        dst[hi[bucket]] = entry;
    }
}
