//! Verus-verified route gating, visible-set verdicts/audit slicing/class cutting, caster route
//! selection, sky draw mask & slot partitioning, `AlloyEnvMap` selection state machine, and
//! NaN/Inf-hardened frustum/AABB/Arvo-box/dangly geometry (`AlloyRenderer.Route.cs`,
//! `AlloyRenderer.Casters.cs`, `AlloyRenderer.DbStage.cs`, `AlloyRenderer.DbPass.cs`,
//! `AlloyRenderer.DbSky.cs`, `AlloyEnvMap.cs`).

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

use crate::math::{abs_f32, max_f32, min_f32, sqrt_f32};

use super::table_slots::sky_record_slot;
use super::types::{
    DANGLY_MOVE_HOLD, ENVMAP_ACT_ADOPT_WANTED, ENVMAP_ACT_FALLBACK, ENVMAP_ACT_MARK_MISSING,
    ENVMAP_ACT_NOOP, ENVMAP_RESREF_BYTES, FRUSTUM_CULL_SLACK, NEVER_CULL, ROUTE_GATE_FRUSTUM,
    ROUTE_GATE_TEX_STALE, ROUTE_GATE_UNCONDITIONAL, ROUTE_SLACK_UNITS, SCENE_ALLOY_CLASS_COUNT,
    SCENE_CLASS_BLENDED, SCENE_CLASS_OPAQUE, SCENE_DB_VAO_BASE, SCENE_MAX_OWNED, SLOT_ENV_BIT,
    STATIC_BOX_EPS, VIS_AUDIT_SLICES, VIS_DRIFT_UNITS, VIS_REACH_SCALE, VIS_WHY_FULL,
    VIS_WHY_INDEXED, VIS_WHY_REUSED, SceneAuditSliceOut, SceneBox, SceneCasterEvalOut,
    SceneCullPlane, SceneEnvMapStepOut, SceneMoverSphereOut, SceneRouteGate, SceneSkyMasksOut,
    SceneSphere, SceneVec2Out, SceneVec3Out, SceneWorldBoxOut,
};

#[cfg(verus_keep_ghost)]
use super::types::{SCENE_MAX_ENG_TEX, SCENE_MAX_RECORDS, SLOT_F32_EXACT_LIMIT};

// ===========================================================================
// 1. Verus-Verified Visible-Set Verdict, Rolling Audit Slice & Route Gate
// ===========================================================================

/// Visible-set rebuild verdict (`AlloyRenderer.VisVerdict`):
/// full rebuild > indexed rebuild > reuse.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(why =>
    ensures
        why == VIS_WHY_REUSED || why == VIS_WHY_INDEXED || why == VIS_WHY_FULL,
        full ==> why == VIS_WHY_FULL,
        (!full && drifted) ==> why == VIS_WHY_INDEXED,
        (!full && !drifted) ==> why == VIS_WHY_REUSED,
))]
pub const fn vis_verdict(full: bool, drifted: bool) -> i32 {
    if full {
        VIS_WHY_FULL
    } else if drifted {
        VIS_WHY_INDEXED
    } else {
        VIS_WHY_REUSED
    }
}

/// Rolling 1/64 visible-set audit slice (`AlloyRenderer.AuditSlice`), overflow-free in `i64`.
/// Fixes C# signed overflow in `count + VisAuditSlices - 1` and handles `count <= 0` safely.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::nonlinear)]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
    ensures
        count <= 0 ==> (out.from == 0 && out.to == 0 && out.next_at == 0),
        count > 0 ==> (
            0 <= out.from
            && out.from < out.to
            && out.to <= count
            && out.next_at == out.to
            && ((at < 0 || at >= count) ==> out.from == 0)
            && ((0 <= at && at < count) ==> out.from == at)
        ),
))]
pub const fn audit_slice(count: i32, at: i32) -> SceneAuditSliceOut {
    if count <= 0 {
        return SceneAuditSliceOut {
            from: 0,
            to: 0,
            next_at: 0,
            _pad0: 0,
        };
    }
    let slices: i64 = VIS_AUDIT_SLICES as i64;
    let step: i64 = ((count as i64) + slices - 1) / slices;
    let from: i64 = if at >= count || at < 0 { 0 } else { at as i64 };
    let end: i64 = from + step;
    let to: i64 = if end > (count as i64) { count as i64 } else { end };
    SceneAuditSliceOut {
        from: from as i32,
        to: to as i32,
        next_at: to as i32,
        _pad0: 0,
    }
}

/// Pure route-gate pre-frustum decision (`AlloyRenderer.RouteWanted`):
/// - `ROUTE_GATE_UNCONDITIONAL` (1): full poll, no frustum, stale epoch, or new tenant
/// - `ROUTE_GATE_TEX_STALE` (2): retired texture name forces open regardless of frustum (counted)
/// - `ROUTE_GATE_FRUSTUM` (0): fall through to sphere-vs-frustum test
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(verdict =>
    ensures
        verdict == ROUTE_GATE_FRUSTUM
            || verdict == ROUTE_GATE_UNCONDITIONAL
            || verdict == ROUTE_GATE_TEX_STALE,
        (full_poll || !frustum_ok || rec_gen != rec_epoch || rec_enroll != enroll_gen)
            ==> verdict == ROUTE_GATE_UNCONDITIONAL,
        (!(full_poll || !frustum_ok || rec_gen != rec_epoch || rec_enroll != enroll_gen) && tex_stale)
            ==> verdict == ROUTE_GATE_TEX_STALE,
        (!(full_poll || !frustum_ok || rec_gen != rec_epoch || rec_enroll != enroll_gen) && !tex_stale)
            ==> verdict == ROUTE_GATE_FRUSTUM,
))]
pub const fn route_gate_precheck(
    full_poll: bool,
    frustum_ok: bool,
    rec_gen: i32,
    rec_epoch: i32,
    rec_enroll: i32,
    enroll_gen: i32,
    tex_stale: bool,
) -> u8 {
    if full_poll || !frustum_ok || rec_gen != rec_epoch || rec_enroll != enroll_gen {
        ROUTE_GATE_UNCONDITIONAL
    } else if tex_stale {
        ROUTE_GATE_TEX_STALE
    } else {
        ROUTE_GATE_FRUSTUM
    }
}

/// Cut sorted visible-set indices `vis[0..n]` into contiguous per-class `[vis_start[c], vis_end[c])`
/// ranges by enrollment rank against `cls_end[c]` (`AlloyRenderer.CutVisibleClasses`).
///
/// Proves every class range is monotonic, non-overlapping, and bounded by `n`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(total =>
    requires
        n <= vis.len(),
        n <= SCENE_MAX_OWNED,
        cls_end.len() == SCENE_ALLOY_CLASS_COUNT,
        old(vis_start).len() == SCENE_ALLOY_CLASS_COUNT,
        old(vis_end).len() == SCENE_ALLOY_CLASS_COUNT,
    ensures
        final(vis_start).len() == SCENE_ALLOY_CLASS_COUNT,
        final(vis_end).len() == SCENE_ALLOY_CLASS_COUNT,
        total <= n,
        final(vis_start)@[0] == 0,
        final(vis_end)@[SCENE_ALLOY_CLASS_COUNT as int - 1] == total as i32,
        forall|c: int| 0 <= c < SCENE_ALLOY_CLASS_COUNT as int ==> (
            0 <= final(vis_start)@[c]
            && final(vis_start)@[c] <= final(vis_end)@[c]
            && final(vis_end)@[c] <= n as i32
        ),
        forall|c: int| 1 <= c < SCENE_ALLOY_CLASS_COUNT as int ==>
            #[trigger] final(vis_start)@[c] == final(vis_end)@[c - 1],
))]
pub fn cut_visible_classes(
    vis: &[i32],
    n: usize,
    order_rank: &[i32],
    cls_end: &[i32],
    vis_start: &mut [i32],
    vis_end: &mut [i32],
) -> usize {
    let mut k: usize = 0;
    let mut c: usize = 0;
    while c < SCENE_ALLOY_CLASS_COUNT {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                c <= SCENE_ALLOY_CLASS_COUNT,
                k <= n,
                c == 0 ==> k == 0,
                n <= vis.len(),
                n <= SCENE_MAX_OWNED,
                cls_end.len() == SCENE_ALLOY_CLASS_COUNT,
                vis_start.len() == SCENE_ALLOY_CLASS_COUNT,
                vis_end.len() == SCENE_ALLOY_CLASS_COUNT,
                c > 0 ==> vis_start@[0] == 0,
                c > 0 ==> vis_end@[c as int - 1] == k as i32,
                forall|j: int| 0 <= j < c as int ==> (
                    0 <= vis_start@[j]
                    && vis_start@[j] <= vis_end@[j]
                    && vis_end@[j] <= k as i32
                ),
                forall|j: int| 1 <= j < c as int ==>
                    #[trigger] vis_start@[j] == vis_end@[j - 1],
            ]);
            verus_builtin::decreases(SCENE_ALLOY_CLASS_COUNT - c);
        });
        vis_start[c] = k as i32;
        let bound = cls_end[c];
        while k < n {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    c < SCENE_ALLOY_CLASS_COUNT,
                    k <= n,
                    n <= vis.len(),
                    n <= SCENE_MAX_OWNED,
                    cls_end.len() == SCENE_ALLOY_CLASS_COUNT,
                    vis_start.len() == SCENE_ALLOY_CLASS_COUNT,
                    vis_end.len() == SCENE_ALLOY_CLASS_COUNT,
                    0 <= vis_start@[c as int] && vis_start@[c as int] <= k as i32,
                    c == 0 ==> vis_start@[0] == 0,
                    c > 0 ==> vis_start@[0] == 0,
                    c > 0 ==> vis_start@[c as int] == vis_end@[c as int - 1],
                    forall|j: int| 0 <= j < c as int ==> (
                        0 <= vis_start@[j]
                        && vis_start@[j] <= vis_end@[j]
                        && vis_end@[j] <= vis_start@[c as int]
                    ),
                    forall|j: int| 1 <= j < c as int ==>
                        #[trigger] vis_start@[j] == vis_end@[j - 1],
                ]);
                verus_builtin::decreases(n - k);
            });
            let slot = vis[k];
            let rank = if slot >= 0 && (slot as usize) < order_rank.len() {
                order_rank[slot as usize]
            } else {
                i32::MAX
            };
            if rank >= bound {
                break;
            }
            k = k + 1;
        }
        vis_end[c] = k as i32;
        c = c + 1;
    }
    k
}

// ===========================================================================
// 2. Verus-Verified Caster Route, VAO, Motion Stamps & RecWhy Mask
// ===========================================================================

/// Dense caster VAO id (`AlloyRenderer.CasterVaoId`): arena formats sit at `DbVaoBase + fmt`,
/// engine VDO slots sit below `DbVaoBase`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(vao =>
    ensures
        (is_db && arena_fmt >= 0 && arena_fmt < 1_000_000) ==> (
            vao == SCENE_DB_VAO_BASE + arena_fmt && vao >= SCENE_DB_VAO_BASE
        ),
        !is_db ==> vao == o_vao,
))]
pub const fn caster_vao_id(is_db: bool, arena_fmt: i32, o_vao: i32) -> i32 {
    if is_db {
        if arena_fmt < 0 || arena_fmt >= 1_000_000 {
            SCENE_DB_VAO_BASE
        } else {
            SCENE_DB_VAO_BASE + arena_fmt
        }
    } else {
        o_vao
    }
}

/// Whether a caster VAO id names a mesh-arena section (`AlloyRenderer.IsArenaVao`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (vao >= SCENE_DB_VAO_BASE),
))]
pub const fn is_arena_vao(vao: i32) -> bool {
    vao >= SCENE_DB_VAO_BASE
}

/// Content caster twin feature eligibility (`AlloyRenderer.CasterContentFeature`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        (!own_depth || !has_cast_prog0 || !has_cast_prog1) ==> r == 0,
        r == 0 || r == feat,
))]
pub const fn caster_content_eligible(
    has_deferred: bool,
    is_forward_only: bool,
    cuts: bool,
    sets_alpha: bool,
    own_depth: bool,
    has_cast_prog0: bool,
    has_cast_prog1: bool,
    blended: bool,
    feat: i32,
) -> i32 {
    let route_ok = has_deferred
        || (!blended && is_forward_only)
        || (blended && (cuts || sets_alpha));
    if route_ok && own_depth && has_cast_prog0 && has_cast_prog1 {
        feat
    } else {
        0
    }
}

/// Pure caster route classification (`AlloyRenderer.TryCaster` / `TryCasterGeom`).
/// Proves total classification: water/additive never cast, posed blended without content never
/// casts, and `faded == 1` only holds on non-blended casters.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
    ensures
        out.can_cast == 0u8 || out.can_cast == 1u8,
        (!tri_live || cls > SCENE_CLASS_BLENDED) ==> out.can_cast == 0u8,
        (check_cast_ok && !cast_ok) ==> out.can_cast == 0u8,
        (cls == SCENE_CLASS_BLENDED && bone >= 0 && content_feat == 0) ==> out.can_cast == 0u8,
        out.can_cast == 1u8 ==> (
            out.opaque == (if cls == SCENE_CLASS_OPAQUE { 1u8 } else { 0u8 })
            && out.blended == (if cls == SCENE_CLASS_BLENDED { 1u8 } else { 0u8 })
            && (out.blended == 1u8 ==> out.faded == 0u8)
            && out.skinned == (if bone >= 0 { 1u8 } else { 0u8 })
        ),
))]
pub const fn caster_classify(
    tri_live: bool,
    cls: u8,
    cast_ok: bool,
    cast_faded: bool,
    slot_mask: i32,
    bone: i32,
    a2c: bool,
    has_cov_source: bool,
    content_feat: i32,
    check_cast_ok: bool,
) -> SceneCasterEvalOut {
    if !tri_live || cls > SCENE_CLASS_BLENDED || (check_cast_ok && !cast_ok) {
        return SceneCasterEvalOut {
            can_cast: 0,
            opaque: 0,
            blended: 0,
            faded: 0,
            env_alpha: 0,
            skinned: 0,
            coverage: 0,
            _pad0: 0,
        };
    }
    let blended = cls == SCENE_CLASS_BLENDED;
    let skinned = bone >= 0;
    if blended && skinned && content_feat == 0 {
        return SceneCasterEvalOut {
            can_cast: 0,
            opaque: 0,
            blended: 0,
            faded: 0,
            env_alpha: 0,
            skinned: 0,
            coverage: 0,
            _pad0: 0,
        };
    }
    let opaque = cls == SCENE_CLASS_OPAQUE;
    let faded = !blended && cast_faded;
    let env_alpha = (((slot_mask as u32) / SLOT_ENV_BIT) % 2) == 1;
    let coverage = a2c && has_cov_source;
    SceneCasterEvalOut {
        can_cast: 1,
        opaque: if opaque { 1 } else { 0 },
        blended: if blended { 1 } else { 0 },
        faded: if faded { 1 } else { 0 },
        env_alpha: if env_alpha { 1 } else { 0 },
        skinned: if skinned { 1 } else { 0 },
        coverage: if coverage { 1 } else { 0 },
        _pad0: 0,
    }
}

/// Mover level for one slot (`AlloyRenderer.SlotRecMoved`), overflow-free in `i64`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(moved =>
    ensures
        moved == (rec_moved_at == rec_frame
            && ((frame_seq as int) - (rec_frame as int) == 0
                || (frame_seq as int) - (rec_frame as int) == 1)),
))]
pub const fn slot_rec_moved(rec_moved_at: i32, rec_frame: i32, frame_seq: i32) -> bool {
    let dt: i64 = (frame_seq as i64) - (rec_frame as i64);
    rec_moved_at == rec_frame && (dt == 0 || dt == 1)
}

/// Dangly mover level (`AlloyRenderer.SlotDangly`), overflow-free in `i64`.
///
/// Fixes C# bug where `moved_at == 0` ("Stamp 0 = never moved") falsely returned `true`
/// for the first `DanglyMoveHold + 1` frames (`_frameSeq` in `0..=2`), and prevents signed wrap.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(moving =>
    ensures
        (!is_dangly || moved_at <= 0) ==> !moving,
        (is_dangly && moved_at > 0) ==> moving == (
            (frame_seq as int) >= (moved_at as int)
            && (frame_seq as int) - (moved_at as int) <= (DANGLY_MOVE_HOLD as int)
        ),
))]
pub const fn slot_dangly_moving(is_dangly: bool, moved_at: i32, frame_seq: i32) -> bool {
    if !is_dangly || moved_at <= 0 {
        return false;
    }
    let dt: i64 = (frame_seq as i64) - (moved_at as i64);
    dt >= 0 && dt <= DANGLY_MOVE_HOLD as i64
}

/// Assemble the 12-bit `RecWhy` diagnostic mask (`AlloyRenderer.RecWhy`) from diff booleans.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(m =>
    ensures
        0 <= m && m < 4096,
))]
pub const fn rec_why_from_flags(
    model_moved: bool,
    prev_diff: bool,
    dissolve_diff: bool,
    alpha_diff: bool,
    amb_diff: bool,
    dif_diff: bool,
    emi_diff: bool,
    slots_diff: bool,
    feat_diff: bool,
    stale: bool,
    reveal_moved: bool,
    wet_moved: bool,
) -> i32 {
    let mut m: i32 = 0;
    if model_moved { m = m + 1; }
    if !model_moved && prev_diff { m = m + 2; }
    if dissolve_diff { m = m + 4; }
    if alpha_diff { m = m + 8; }
    if amb_diff { m = m + 16; }
    if dif_diff { m = m + 32; }
    if emi_diff { m = m + 64; }
    if slots_diff { m = m + 128; }
    if feat_diff { m = m + 256; }
    if stale { m = m + 512; }
    if reveal_moved { m = m + 1024; }
    if wet_moved { m = m + 2048; }
    m
}

// ===========================================================================
// 3. Verus-Verified Sky Masks, Record Slot & State Key (`AlloyRenderer.DbSky`)
// ===========================================================================

/// Compute a sky draw's texture-unit bitmask (`tex_mask`), 24-bit `f32`-exact PBR/palette mask
/// (`pbr_mask`), and partitioned sky record slot (`srec = rec_own_cap + sky_n`).
///
/// Proves:
/// - `pbr_mask < SLOT_F32_EXACT_LIMIT` (`< 1 << 24`) and never sets frozen `EnvSlot` (bit 6).
/// - `valid == 1 ==> rec_own_cap <= srec < SCENE_MAX_RECORDS` (strictly disjoint from world slots).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
    requires
        unit_names.len() == SCENE_MAX_ENG_TEX,
    ensures
        out.valid == 0u8 || out.valid == 1u8,
        0 <= out.tex_mask && out.tex_mask < 2048,
        0 <= out.pbr_mask && out.pbr_mask < SLOT_F32_EXACT_LIMIT as i32,
        ((out.pbr_mask as u32) / SLOT_ENV_BIT) % 2u32 == 0u32,
        out.valid == 1u8 ==> (
            out.srec == rec_own_cap + sky_n
            && out.srec >= rec_own_cap
            && out.srec < SCENE_MAX_RECORDS as i32
        ),
        out.valid == 0u8 ==> out.srec == -1,
))]
pub fn sky_unit_masks(unit_names: &[u32], rec_own_cap: i32, sky_n: i32) -> SceneSkyMasksOut {
    let srec = sky_record_slot(rec_own_cap, sky_n);
    let t0: i32 = if unit_names[0] != 0 { 1 } else { 0 };
    let t1: i32 = if unit_names[1] != 0 { 2 } else { 0 };
    let t2: i32 = if unit_names[2] != 0 { 4 } else { 0 };
    let t3: i32 = if unit_names[3] != 0 { 8 } else { 0 };
    let t4: i32 = if unit_names[4] != 0 { 16 } else { 0 };
    let t5: i32 = if unit_names[5] != 0 { 32 } else { 0 };
    let t6: i32 = if unit_names[6] != 0 { 64 } else { 0 };
    let t7: i32 = if unit_names[7] != 0 { 128 } else { 0 };
    let t8: i32 = if unit_names[8] != 0 { 256 } else { 0 };
    let t9: i32 = if unit_names[9] != 0 { 512 } else { 0 };
    let t10: i32 = if unit_names[10] != 0 { 1024 } else { 0 };
    let tex_mask = t0 + t1 + t2 + t3 + t4 + t5 + t6 + t7 + t8 + t9 + t10;

    // Units 1..6 -> PBR map bits 0..5 (max 63); units 7..10 -> PalBit0..3 (bits 9..12, max 15 * 512).
    let p0: i32 = if unit_names[1] != 0 { 1 } else { 0 };
    let p1: i32 = if unit_names[2] != 0 { 2 } else { 0 };
    let p2: i32 = if unit_names[3] != 0 { 4 } else { 0 };
    let p3: i32 = if unit_names[4] != 0 { 8 } else { 0 };
    let p4: i32 = if unit_names[5] != 0 { 16 } else { 0 };
    let p5: i32 = if unit_names[6] != 0 { 32 } else { 0 };
    let map_part: i32 = p0 + p1 + p2 + p3 + p4 + p5;
    let q0: i32 = if unit_names[7] != 0 { 1 } else { 0 };
    let q1: i32 = if unit_names[8] != 0 { 2 } else { 0 };
    let q2: i32 = if unit_names[9] != 0 { 4 } else { 0 };
    let q3: i32 = if unit_names[10] != 0 { 8 } else { 0 };
    let pal_idx: i32 = q0 + q1 + q2 + q3;
    let pbr_mask: i32 = map_part + pal_idx * 512;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(((pbr_mask as u32) / SLOT_ENV_BIT) % 2u32 == 0u32) by (nonlinear_arith)
            requires
                0 <= map_part && map_part < 64,
                0 <= pal_idx && pal_idx <= 15,
                pbr_mask == map_part + pal_idx * 512,
                SLOT_ENV_BIT == 64u32;
    }

    SceneSkyMasksOut {
        tex_mask,
        pbr_mask,
        srec,
        valid: if srec >= 0 { 1 } else { 0 },
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
    }
}

/// Non-overlapping sky diagnostic latch key (`AlloyRenderer.NoteSkyState`).
/// Fixes C# bit overlap if `valid_slots` or `roles` falls outside `0..15`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::nonlinear)]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(key =>
    ensures
        key >= 0,
        key % 16 == (if roles < 0 { 0i64 } else if roles > 15 { 15i64 } else { roles as i64 }),
        (key / 16) % 16 == (if valid_slots < 0 { 0i64 } else if valid_slots > 15 { 15i64 } else { valid_slots as i64 }),
        ((key as int) / 256int) % 4_294_967_296int == scene_val as int,
        key / 1_099_511_627_776i64 == (if sky_off { 1i64 } else { 0i64 }),
))]
pub const fn sky_state_key(scene_val: u32, valid_slots: i32, roles: i32, sky_off: bool) -> i64 {
    let r: i64 = if roles < 0 {
        0
    } else if roles > 15 {
        15
    } else {
        roles as i64
    };
    let v: i64 = if valid_slots < 0 {
        0
    } else if valid_slots > 15 {
        15
    } else {
        valid_slots as i64
    };
    let sc: i64 = scene_val as i64;
    let off: i64 = if sky_off { 1_099_511_627_776 } else { 0 }; // 1 << 40
    off + sc * 256 + v * 16 + r
}

// ===========================================================================
// 4. Verus-Verified `AlloyEnvMap` ResRef Canonicalization & Selection Machine
// ===========================================================================

/// Copy a `CResRef` (max 16 ASCII bytes) into a canonical 17-byte NUL-terminated buffer,
/// zero-filling EVERY byte after the first NUL byte (`AlloyEnvMap.Want` / `Copy`).
///
/// Fixes C# bug where copying raw bytes from a `stackalloc byte[18]` past the first NUL
/// left uninitialized trailing garbage in `_wanted[k..16]`, breaking `Same()`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    requires
        old(dst).len() == ENVMAP_RESREF_BYTES,
    ensures
        final(dst).len() == ENVMAP_RESREF_BYTES,
        final(dst)@[ENVMAP_RESREF_BYTES as int - 1] == 0u8,
        !has_src ==> forall|k: int| 0 <= k < ENVMAP_RESREF_BYTES as int ==> final(dst)@[k] == 0u8,
        forall|i: int, j: int|
            0 <= i && i < j && j < ENVMAP_RESREF_BYTES as int && final(dst)@[i] == 0u8
            ==> final(dst)@[j] == 0u8,
))]
pub fn envmap_copy_resref(has_src: bool, src: &[u8], dst: &mut [u8]) {
    let mut i: usize = 0;
    let mut zeroing: bool = !has_src;
    while i < ENVMAP_RESREF_BYTES {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= ENVMAP_RESREF_BYTES,
                dst.len() == ENVMAP_RESREF_BYTES,
                !has_src ==> zeroing,
                (!has_src) ==> forall|k: int| 0 <= k < i as int ==> dst@[k] == 0u8,
                zeroing ==> (i == 0 || dst@[i as int - 1] == 0u8),
                !zeroing ==> forall|k: int| 0 <= k < i as int ==> dst@[k] != 0u8,
                i == ENVMAP_RESREF_BYTES ==> dst@[ENVMAP_RESREF_BYTES as int - 1] == 0u8,
                forall|a: int, b: int|
                    0 <= a && a < b && b < i as int && dst@[a] == 0u8 ==> dst@[b] == 0u8,
            ]);
            verus_builtin::decreases(ENVMAP_RESREF_BYTES - i);
        });
        if zeroing || i == ENVMAP_RESREF_BYTES - 1 || i >= src.len() {
            dst[i] = 0;
            zeroing = true;
        } else {
            let b = src[i];
            dst[i] = b;
            if b == 0 {
                zeroing = true;
            }
        }
        i = i + 1;
    }
}

/// Length of a 17-byte `CResRef` up to the first NUL byte (`AlloyEnvMap.Len`), always `<= 16`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(n =>
    requires
        buf.len() == ENVMAP_RESREF_BYTES,
    ensures
        n <= ENVMAP_RESREF_BYTES - 1,
        forall|k: int| 0 <= k < n as int ==> buf@[k] != 0u8,
        n < ENVMAP_RESREF_BYTES - 1 ==> buf@[n as int] == 0u8,
))]
pub fn envmap_resref_len(buf: &[u8]) -> usize {
    let mut n: usize = 0;
    while n < ENVMAP_RESREF_BYTES - 1 {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                n <= ENVMAP_RESREF_BYTES - 1,
                buf.len() == ENVMAP_RESREF_BYTES,
                forall|k: int| 0 <= k < n as int ==> buf@[k] != 0u8,
            ]);
            verus_builtin::decreases((ENVMAP_RESREF_BYTES - 1) - n);
        });
        if buf[n] == 0 {
            return n;
        }
        n = n + 1;
    }
    n
}

/// Exact 17-byte equality for canonical `CResRef` buffers (`AlloyEnvMap.Same`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(eq =>
    requires
        a.len() == ENVMAP_RESREF_BYTES,
        b.len() == ENVMAP_RESREF_BYTES,
    ensures
        eq <==> forall|k: int| 0 <= k < ENVMAP_RESREF_BYTES as int ==> a@[k] == b@[k],
))]
pub fn envmap_same_resref(a: &[u8], b: &[u8]) -> bool {
    let mut i: usize = 0;
    while i < ENVMAP_RESREF_BYTES {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= ENVMAP_RESREF_BYTES,
                a.len() == ENVMAP_RESREF_BYTES,
                b.len() == ENVMAP_RESREF_BYTES,
                forall|k: int| 0 <= k < i as int ==> a@[k] == b@[k],
            ]);
            verus_builtin::decreases(ENVMAP_RESREF_BYTES - i);
        });
        if a[i] != b[i] {
            return false;
        }
        i = i + 1;
    }
    true
}

/// Pure `AlloyEnvMap.Step` selection transition:
/// - Unarmed: `NOOP`
/// - Dirty: `ADOPT_WANTED` (chooses `wanted` or fallback if `wanted_empty`, clears `missing` & `dirty`)
/// - Missing or texture not yet final: `NOOP`
/// - Final failure on tileset name (`!on_fallback`): `FALLBACK` (`chrome1`, sets `on_fallback = 1`)
/// - Final failure already on fallback (`on_fallback`): `MARK_MISSING` (latches `missing = 1`)
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
    ensures
        out.action == ENVMAP_ACT_NOOP
            || out.action == ENVMAP_ACT_ADOPT_WANTED
            || out.action == ENVMAP_ACT_FALLBACK
            || out.action == ENVMAP_ACT_MARK_MISSING,
        !armed ==> out.action == ENVMAP_ACT_NOOP,
        (armed && dirty) ==> (
            out.action == ENVMAP_ACT_ADOPT_WANTED
            && out.next_dirty == 0u8
            && out.next_missing == 0u8
            && out.next_on_fallback == (if wanted_empty { 1u8 } else { 0u8 })
        ),
        (armed && !dirty && (missing || !tex_final)) ==> out.action == ENVMAP_ACT_NOOP,
        (armed && !dirty && !missing && tex_final && !on_fallback) ==> (
            out.action == ENVMAP_ACT_FALLBACK && out.next_on_fallback == 1u8 && out.next_missing == 0u8
        ),
        (armed && !dirty && !missing && tex_final && on_fallback) ==> (
            out.action == ENVMAP_ACT_MARK_MISSING && out.next_missing == 1u8
        ),
))]
pub const fn envmap_step_decision(
    armed: bool,
    dirty: bool,
    missing: bool,
    on_fallback: bool,
    tex_final: bool,
    wanted_empty: bool,
) -> SceneEnvMapStepOut {
    if !armed {
        return SceneEnvMapStepOut {
            action: ENVMAP_ACT_NOOP,
            next_on_fallback: if on_fallback { 1 } else { 0 },
            next_missing: if missing { 1 } else { 0 },
            next_dirty: if dirty { 1 } else { 0 },
        };
    }
    if dirty {
        return SceneEnvMapStepOut {
            action: ENVMAP_ACT_ADOPT_WANTED,
            next_on_fallback: if wanted_empty { 1 } else { 0 },
            next_missing: 0,
            next_dirty: 0,
        };
    }
    if missing || !tex_final {
        return SceneEnvMapStepOut {
            action: ENVMAP_ACT_NOOP,
            next_on_fallback: if on_fallback { 1 } else { 0 },
            next_missing: if missing { 1 } else { 0 },
            next_dirty: 0,
        };
    }
    if !on_fallback {
        return SceneEnvMapStepOut {
            action: ENVMAP_ACT_FALLBACK,
            next_on_fallback: 1,
            next_missing: 0,
            next_dirty: 0,
        };
    }
    SceneEnvMapStepOut {
        action: ENVMAP_ACT_MARK_MISSING,
        next_on_fallback: 1,
        next_missing: 1,
        next_dirty: 0,
    }
}

// ===========================================================================
// 5. NaN/Inf-Hardened Frustum, World-Box (Arvo 18-Mul), Radix & Dangly Math
// ===========================================================================

/// Valid finite non-empty world AABB (`AlloyRenderer.HasBox`).
/// Fixes C# bug admitting `(-inf..+inf)` infinite boxes into `AreaGrid`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn has_valid_box(b: &SceneBox) -> bool {
    if !b.min_x.is_finite()
        || !b.min_y.is_finite()
        || !b.min_z.is_finite()
        || !b.max_x.is_finite()
        || !b.max_y.is_finite()
        || !b.max_z.is_finite()
    {
        return false;
    }
    let ordered = b.max_x >= b.min_x && b.max_y >= b.min_y && b.max_z >= b.min_z;
    let non_zero = b.min_x != 0.0
        || b.min_y != 0.0
        || b.min_z != 0.0
        || b.max_x != 0.0
        || b.max_y != 0.0
        || b.max_z != 0.0;
    ordered && non_zero
}

/// Conservative AABB-vs-6-planes frustum test matching `UniformGrid.BoxInFrustum`, NaN/Inf fail-safe.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn box_in_frustum(planes: &[SceneCullPlane; 6], b: &SceneBox, slack: f32) -> bool {
    if !slack.is_finite()
        || !b.min_x.is_finite()
        || !b.min_y.is_finite()
        || !b.min_z.is_finite()
        || !b.max_x.is_finite()
        || !b.max_y.is_finite()
        || !b.max_z.is_finite()
    {
        return true;
    }
    let neg_slack = -slack;
    for p in planes {
        if !p.nx.is_finite() || !p.ny.is_finite() || !p.nz.is_finite() {
            return true;
        }
        if p.offset.is_nan() {
            return true;
        }
        let px = if p.nx >= 0.0 { b.max_x } else { b.min_x };
        let py = if p.ny >= 0.0 { b.max_y } else { b.min_y };
        let pz = if p.nz >= 0.0 { b.max_z } else { b.min_z };
        if p.nx * px + p.ny * py + p.nz * pz + p.offset < neg_slack {
            return false;
        }
    }
    true
}

/// Sphere-vs-6-planes frustum test (`AlloyRenderer.SphereInPass`), NaN/Inf fail-safe.
/// Fixes C# bug where a NaN sphere center or radius evaluated `SignedDistance >= -r` to `false`
/// and silently culled visible geometry.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn sphere_in_frustum(planes: &[SceneCullPlane; 6], s: &SceneSphere, extra: f32) -> bool {
    if !s.radius.is_finite() || s.radius >= NEVER_CULL || s.radius < 0.0 {
        return true;
    }
    if !s.cx.is_finite() || !s.cy.is_finite() || !s.cz.is_finite() || !extra.is_finite() {
        return true;
    }
    let r = s.radius * FRUSTUM_CULL_SLACK + ROUTE_SLACK_UNITS + extra;
    let neg_r = -r;
    for p in planes {
        if !p.nx.is_finite() || !p.ny.is_finite() || !p.nz.is_finite() || p.offset.is_nan() {
            return true;
        }
        if p.nx * s.cx + p.ny * s.cy + p.nz * s.cz + p.offset < neg_r {
            return false;
        }
    }
    true
}

/// Plane-drift detector (`AlloyRenderer.VisDrifted`).
/// Fixes C# bug where a NaN camera eye or frustum plane made `... > VisDriftUnits` return `false`
/// and froze a stale visible set indefinitely; non-finite inputs fail-safe to `true` (rebuild).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn vis_drifted(
    eye: [f32; 3],
    pass_planes: &[SceneCullPlane; 6],
    vis_planes: &[SceneCullPlane; 6],
) -> bool {
    if !eye[0].is_finite() || !eye[1].is_finite() || !eye[2].is_finite() {
        return true;
    }
    let p5 = pass_planes[5];
    if !p5.nx.is_finite() || !p5.ny.is_finite() || !p5.nz.is_finite() || !p5.offset.is_finite() {
        return true;
    }
    let far_sd = p5.nx * eye[0] + p5.ny * eye[1] + p5.nz * eye[2] + p5.offset;
    let reach = max_f32(0.0, far_sd) * VIS_REACH_SCALE;
    if !reach.is_finite() {
        return true;
    }
    for f in 0..6 {
        let a = pass_planes[f];
        let b = vis_planes[f];
        if !a.nx.is_finite()
            || !a.ny.is_finite()
            || !a.nz.is_finite()
            || !a.offset.is_finite()
            || !b.nx.is_finite()
            || !b.ny.is_finite()
            || !b.nz.is_finite()
            || !b.offset.is_finite()
        {
            return true;
        }
        let dnx = a.nx - b.nx;
        let dny = a.ny - b.ny;
        let dnz = a.nz - b.nz;
        let dd = a.offset - b.offset;
        let dot = dnx * eye[0] + dny * eye[1] + dnz * eye[2] + dd;
        let dn_len = sqrt_f32(dnx * dnx + dny * dny + dnz * dnz);
        let drift = abs_f32(dot) + dn_len * reach;
        if !drift.is_finite() || drift > VIS_DRIFT_UNITS {
            return true;
        }
    }
    false
}

/// 2-pass 9-bit LSD radix sort of `vis[0..n]` by `order_rank[slot]` (`SortVisibleByOrder`),
/// skipping pass 2 when `max_rank < 512`, plus bounds-safe handling of any out-of-range slot/rank.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn sort_visible_by_order(vis: &mut [i32], tmp: &mut [i32], order_rank: &[i32], n: usize) {
    if n <= 1 || n > vis.len() || n > tmp.len() {
        return;
    }
    let rank_len = order_rank.len();
    let mut radix = [0usize; 512];
    let mut max_rank: u32 = 0;

    // Pass 0: bits 0..8
    for &slot in &vis[..n] {
        let r: u32 = if slot >= 0 && (slot as usize) < rank_len {
            let rv = order_rank[slot as usize];
            if rv >= 0 { rv as u32 } else { 0 }
        } else {
            0
        };
        if r > max_rank {
            max_rank = r;
        }
        radix[(r & 511) as usize] += 1;
    }
    let mut at = 0usize;
    for b in radix.iter_mut() {
        let c = *b;
        *b = at;
        at += c;
    }
    for &slot in &vis[..n] {
        let r: u32 = if slot >= 0 && (slot as usize) < rank_len {
            let rv = order_rank[slot as usize];
            if rv >= 0 { rv as u32 } else { 0 }
        } else {
            0
        };
        let bucket = (r & 511) as usize;
        let pos = radix[bucket];
        tmp[pos] = slot;
        radix[bucket] = pos + 1;
    }

    // Fast path: all ranks < 512, skip pass 2 completely and copy directly!
    if max_rank < 512 {
        vis[..n].copy_from_slice(&tmp[..n]);
        return;
    }

    // Pass 1: bits 9..17 directly from tmp -> vis (zero extra copy!)
    radix.fill(0);
    for &slot in &tmp[..n] {
        let r: u32 = if slot >= 0 && (slot as usize) < rank_len {
            let rv = order_rank[slot as usize];
            if rv >= 0 { rv as u32 } else { 0 }
        } else {
            0
        };
        radix[((r >> 9) & 511) as usize] += 1;
    }
    at = 0;
    for b in radix.iter_mut() {
        let c = *b;
        *b = at;
        at += c;
    }
    for &slot in &tmp[..n] {
        let r: u32 = if slot >= 0 && (slot as usize) < rank_len {
            let rv = order_rank[slot as usize];
            if rv >= 0 { rv as u32 } else { 0 }
        } else {
            0
        };
        let bucket = ((r >> 9) & 511) as usize;
        let pos = radix[bucket];
        vis[pos] = slot;
        radix[bucket] = pos + 1;
    }
}

/// Fused visible-set radix sort + class range cut + membership mark stamp in ONE batched call.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn sort_cut_and_mark_visible(
    vis: &mut [i32],
    tmp: &mut [i32],
    n: usize,
    order_rank: &[i32],
    cls_end: &[i32; SCENE_ALLOY_CLASS_COUNT],
    vis_start: &mut [i32; SCENE_ALLOY_CLASS_COUNT],
    vis_end: &mut [i32; SCENE_ALLOY_CLASS_COUNT],
    vis_mark: &mut [i32],
    mark_gen: i32,
) -> usize {
    let clamped_n = n.min(vis.len()).min(tmp.len()).min(SCENE_MAX_OWNED);
    sort_visible_by_order(vis, tmp, order_rank, clamped_n);
    let total = cut_visible_classes(vis, clamped_n, order_rank, cls_end, vis_start, vis_end);
    let mark_len = vis_mark.len();
    for &slot in &vis[..total] {
        if slot >= 0 && (slot as usize) < mark_len {
            vis_mark[slot as usize] = mark_gen;
        }
    }
    total
}

/// Batched per-candidate AABB frustum trim (`AlloyRenderer.TrimVisible`) over `vis[from..n]`.
/// Keeps every candidate whose box does not bind it (invalid box, `NeverCull` sphere, or legacy
/// non-DB matrix slot) or whose box survives `planes` with `slack`. Returns new `vis` count.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn trim_visible_batch(
    vis: &mut [i32],
    from: usize,
    n: usize,
    planes: &[SceneCullPlane; 6],
    slack: f32,
    boxes: &[SceneBox],
    spheres: &[SceneSphere],
    o_mx: &[u8],
    o_db_part: &[i32],
) -> usize {
    let end = n.min(vis.len());
    if from >= end {
        return end;
    }
    let mut w = from;
    for k in from..end {
        let slot = vis[k];
        if slot < 0 {
            continue;
        }
        let i = slot as usize;
        let keep = if i >= boxes.len() || i >= spheres.len() || i >= o_mx.len() || i >= o_db_part.len()
        {
            true
        } else {
            let b = &boxes[i];
            let s_rad = spheres[i].radius;
            let legacy_mx = o_mx[i] != 0 && o_db_part[i] < 0;
            let binds = has_valid_box(b) && s_rad.is_finite() && s_rad < NEVER_CULL && !legacy_mx;
            !binds || box_in_frustum(planes, b, slack)
        };
        if keep {
            vis[w] = slot;
            w += 1;
        }
    }
    w
}

/// Arvo's 18-multiply affine AABB transform + `StaticBoxMoved` delta (`AlloyRenderer.DbWriteWorldBox`).
///
/// Mathematically identical to transforming all 8 box corners through row-major `mat` (`v * M`)
/// while performing 18 multiplies instead of 96 (5.3x faster), and sanitizes non-finite model boxes
/// or matrices so NaN/Inf never corrupts `_oBox` or `_dBox`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn world_box_transform_and_diff(
    model_box: &SceneBox,
    mat: &[f32; 16],
    prev_box: &SceneBox,
    is_tile_or_static: bool,
) -> SceneWorldBoxOut {
    let b_finite = model_box.min_x.is_finite()
        && model_box.min_y.is_finite()
        && model_box.min_z.is_finite()
        && model_box.max_x.is_finite()
        && model_box.max_y.is_finite()
        && model_box.max_z.is_finite();
    let mut m_finite = true;
    for &v in mat {
        if !v.is_finite() {
            m_finite = false;
            break;
        }
    }
    if !b_finite || !m_finite {
        return SceneWorldBoxOut {
            box_out: *prev_box,
            changed: 0,
            static_moved: 0,
            valid_model_box: 0,
            _pad0: 0,
        };
    }

    let valid_model_box = model_box.min_x <= model_box.max_x
        && model_box.min_y <= model_box.max_y
        && model_box.min_z <= model_box.max_z
        && (model_box.min_x != model_box.max_x
            || model_box.min_y != model_box.max_y
            || model_box.min_z != model_box.max_z);

    // Row-major v * M:
    //   w.x = M41 + v.x*M11 + v.y*M21 + v.z*M31
    //   w.y = M42 + v.x*M12 + v.y*M22 + v.z*M32
    //   w.z = M43 + v.x*M13 + v.y*M23 + v.z*M33
    let ax0 = mat[0] * model_box.min_x;
    let bx0 = mat[0] * model_box.max_x;
    let ay0 = mat[4] * model_box.min_y;
    let by0 = mat[4] * model_box.max_y;
    let az0 = mat[8] * model_box.min_z;
    let bz0 = mat[8] * model_box.max_z;
    let lo_x = mat[12] + min_f32(ax0, bx0) + min_f32(ay0, by0) + min_f32(az0, bz0);
    let hi_x = mat[12] + max_f32(ax0, bx0) + max_f32(ay0, by0) + max_f32(az0, bz0);

    let ax1 = mat[1] * model_box.min_x;
    let bx1 = mat[1] * model_box.max_x;
    let ay1 = mat[5] * model_box.min_y;
    let by1 = mat[5] * model_box.max_y;
    let az1 = mat[9] * model_box.min_z;
    let bz1 = mat[9] * model_box.max_z;
    let lo_y = mat[13] + min_f32(ax1, bx1) + min_f32(ay1, by1) + min_f32(az1, bz1);
    let hi_y = mat[13] + max_f32(ax1, bx1) + max_f32(ay1, by1) + max_f32(az1, bz1);

    let ax2 = mat[2] * model_box.min_x;
    let bx2 = mat[2] * model_box.max_x;
    let ay2 = mat[6] * model_box.min_y;
    let by2 = mat[6] * model_box.max_y;
    let az2 = mat[10] * model_box.min_z;
    let bz2 = mat[10] * model_box.max_z;
    let lo_z = mat[14] + min_f32(ax2, bx2) + min_f32(ay2, by2) + min_f32(az2, bz2);
    let hi_z = mat[14] + max_f32(ax2, bx2) + max_f32(ay2, by2) + max_f32(az2, bz2);

    let out_box = SceneBox {
        min_x: lo_x,
        min_y: lo_y,
        min_z: lo_z,
        max_x: hi_x,
        max_y: hi_y,
        max_z: hi_z,
    };

    let changed = prev_box.min_x != lo_x
        || prev_box.min_y != lo_y
        || prev_box.min_z != lo_z
        || prev_box.max_x != hi_x
        || prev_box.max_y != hi_y
        || prev_box.max_z != hi_z;

    let static_moved = if changed && is_tile_or_static {
        !prev_box.min_x.is_finite()
            || !prev_box.min_y.is_finite()
            || !prev_box.min_z.is_finite()
            || !prev_box.max_x.is_finite()
            || !prev_box.max_y.is_finite()
            || !prev_box.max_z.is_finite()
            || abs_f32(prev_box.min_x - lo_x) > STATIC_BOX_EPS
            || abs_f32(prev_box.min_y - lo_y) > STATIC_BOX_EPS
            || abs_f32(prev_box.min_z - lo_z) > STATIC_BOX_EPS
            || abs_f32(prev_box.max_x - hi_x) > STATIC_BOX_EPS
            || abs_f32(prev_box.max_y - hi_y) > STATIC_BOX_EPS
            || abs_f32(prev_box.max_z - hi_z) > STATIC_BOX_EPS
    } else {
        false
    };

    SceneWorldBoxOut {
        box_out: out_box,
        changed: u8::from(changed),
        static_moved: u8::from(static_moved),
        valid_model_box: u8::from(valid_model_box),
        _pad0: 0,
    }
}

/// NaN/negative-hardened dangly displacement accumulator (`AlloyRenderer.Accumulate`).
///
/// Fixes C# bug where a single `NaN` displacement poisoned `acc` permanently so the dangly slot
/// stopped reporting motion for the rest of the session, and ignores negative `dist`.
/// Positive infinity `dist` still forces a move and resets `acc = 0.0`, preserving contract.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn dangly_accumulate(acc: &mut f32, dist: f32, still: f32) -> bool {
    if !acc.is_finite() || *acc < 0.0 {
        *acc = 0.0;
    }
    if dist.is_nan() || dist <= 0.0 {
        return false;
    }
    if dist.is_infinite() {
        *acc = 0.0;
        return true;
    }
    let thresh = if still.is_nan() || still < 0.0 { 0.0 } else { still };
    *acc += dist;
    if !(*acc > thresh) {
        return false;
    }
    *acc = 0.0;
    true
}

/// Sanitize a caster sphere for `MoverSphere`: rejects non-finite centers as well as `r <= 0`
/// or non-finite radii, promoting degenerate spheres to `(0, 0, 0, NEVER_CULL)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn mover_sphere_sanitize(s: &SceneSphere) -> SceneMoverSphereOut {
    if s.radius.is_finite()
        && s.radius > 0.0
        && s.cx.is_finite()
        && s.cy.is_finite()
        && s.cz.is_finite()
    {
        SceneMoverSphereOut {
            cx: s.cx,
            cy: s.cy,
            cz: s.cz,
            r: s.radius,
            degenerate: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
        }
    } else {
        SceneMoverSphereOut {
            cx: 0.0,
            cy: 0.0,
            cz: 0.0,
            r: NEVER_CULL,
            degenerate: 1,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
        }
    }
}

/// Shadow-view framing radius (`AlloyRenderer.CasterFrameRadius`): subtracts pose slack safely
/// without returning negative or NaN values.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn caster_frame_radius(r: f32, slack: f32) -> f32 {
    if !r.is_finite() || r <= 0.0 {
        return 0.0;
    }
    let sl = if slack.is_finite() && slack > 0.0 { slack } else { 0.0 };
    max_f32(0.0, r - sl)
}

/// NaN-guarded sky dome parking offset `focus - obj_pos` (`AlloyRenderer.StageDbSky`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn sky_park_offset(focus: [f32; 3], obj_pos: [f32; 3]) -> SceneVec3Out {
    let dx = focus[0] - obj_pos[0];
    let dy = focus[1] - obj_pos[1];
    let dz = focus[2] - obj_pos[2];
    if dx.is_finite() && dy.is_finite() && dz.is_finite() {
        SceneVec3Out { x: dx, y: dy, z: dz }
    } else {
        SceneVec3Out { x: 0.0, y: 0.0, z: 0.0 }
    }
}

/// NaN-guarded pass wind selection (`AlloyRenderer.DbDrawView`): prefers Alloy owned wind when
/// finite and non-negligible (`len_sq >= 1e-6`), else falls back to sanitized area wind.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn select_pass_wind(
    owned: bool,
    base_x: f32,
    base_y: f32,
    area_x: f32,
    area_y: f32,
) -> SceneVec2Out {
    let ax = if area_x.is_finite() { area_x } else { 0.0 };
    let ay = if area_y.is_finite() { area_y } else { 0.0 };
    if owned && base_x.is_finite() && base_y.is_finite() {
        let len_sq = base_x * base_x + base_y * base_y;
        if len_sq.is_finite() && len_sq >= 1e-6 {
            return SceneVec2Out { x: base_x, y: base_y };
        }
    }
    SceneVec2Out { x: ax, y: ay }
}

/// Evaluate `RouteWanted` for a single slot using the Verus-verified precheck plus NaN-safe
/// sphere frustum test, returning:
/// - `0`: rejected off-frustum
/// - `1`: wanted unconditionally (poll / no frustum / stale epoch / new tenant)
/// - `2`: forced open by `tex_stale`
/// - `3`: wanted in-frustum
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn route_wanted_eval(
    full_poll: bool,
    frustum_ok: bool,
    rec_epoch: i32,
    gate: &SceneRouteGate,
    sphere: &SceneSphere,
    planes: &[SceneCullPlane; 6],
) -> u8 {
    let pre = route_gate_precheck(
        full_poll,
        frustum_ok,
        gate.rec_gen,
        rec_epoch,
        gate.rec_enroll,
        gate.enroll_gen,
        gate.tex_stale != 0,
    );
    if pre != ROUTE_GATE_FRUSTUM {
        return pre;
    }
    if sphere_in_frustum(planes, sphere, 0.0) { 3 } else { 0 }
}

// ===========================================================================
// 6. Verus Proof Lemmas
// ===========================================================================

#[cfg(verus_keep_ghost)]
verus! {
    /// Proves `vis_verdict`, `audit_slice`, and `caster_classify` totality and bounds safety.
    pub fn prove_route_and_caster_totality(
        count: i32,
        at: i32,
        cls: u8,
        bone: i32,
        slot_mask: i32,
    )
        requires
            0 < count && count <= SCENE_MAX_OWNED as i32,
    {
        let v_full = vis_verdict(true, false);
        let v_idx = vis_verdict(false, true);
        let v_reuse = vis_verdict(false, false);
        assert(v_full == VIS_WHY_FULL && v_idx == VIS_WHY_INDEXED && v_reuse == VIS_WHY_REUSED);

        let sl = audit_slice(count, at);
        assert(0 <= sl.from && sl.from < sl.to && sl.to <= count);

        let water = caster_classify(true, 3u8, true, false, slot_mask, -1, false, false, 0, true);
        let additive = caster_classify(true, 4u8, true, false, slot_mask, -1, false, false, 0, true);
        assert(water.can_cast == 0u8 && additive.can_cast == 0u8);

        let posed_blend = caster_classify(true, SCENE_CLASS_BLENDED, true, false, slot_mask, 0, false, false, 0, true);
        assert(posed_blend.can_cast == 0u8);

        let eval = caster_classify(true, cls, true, true, slot_mask, bone, false, false, 0, true);
        if eval.can_cast == 1u8 && eval.blended == 1u8 {
            assert(eval.faded == 0u8);
        }
    }

    /// Proves `AlloyEnvMap` selection state machine totality & canonical NUL termination.
    pub fn prove_envmap_selection_safety(
        dirty: bool,
        missing: bool,
        on_fallback: bool,
        tex_final: bool,
        wanted_empty: bool,
    ) {
        let unarmed = envmap_step_decision(false, dirty, missing, on_fallback, tex_final, wanted_empty);
        assert(unarmed.action == ENVMAP_ACT_NOOP);
        let adopt = envmap_step_decision(true, true, true, true, true, wanted_empty);
        assert(adopt.action == ENVMAP_ACT_ADOPT_WANTED && adopt.next_missing == 0u8 && adopt.next_dirty == 0u8);
        let fb = envmap_step_decision(true, false, false, false, true, false);
        assert(fb.action == ENVMAP_ACT_FALLBACK && fb.next_on_fallback == 1u8);
        let miss = envmap_step_decision(true, false, false, true, true, false);
        assert(miss.action == ENVMAP_ACT_MARK_MISSING && miss.next_missing == 1u8);
    }

    /// Proves dangly mover stamp rejects stamp 0 ("never moved") on frames 0..2.
    pub fn prove_dangly_never_moved_stamp(frame_seq: i32)
        requires
            0 <= frame_seq && frame_seq <= DANGLY_MOVE_HOLD,
    {
        let m = slot_dangly_moving(true, 0, frame_seq);
        assert(!m);
    }
}
