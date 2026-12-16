//! Verus-verified bone-slot capacity growth, aligned bone float offsets, bone-cell bounds,
//! previous-frame bone coherence, motion/velocity gating & teleport checks, and batched
//! bone-palette publish/copy routines (`AlloyRenderer.Bones.cs`, `AlloyRenderer.DbBones.cs`,
//! `AlloyRenderer.Motion.cs`).

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

use crate::math::abs_f32;

use super::types::{
    BONE_COUNT, BONE_FLOATS, CASTER_STEP, DANGLY_PREV_MAX_CAP, DANGLY_PREV_MIN_CAP,
    FIRST_DB_BONE_SLOTS, MAX_BONE_CAP, MOVE_STEP, MOVER_DEPTH_EQUAL, MOVER_DEPTH_NEARER_OR_EQUAL,
    SCENE_CLASS_BLENDED, SCENE_CLASS_CUTOUT, SCENE_CLASS_OPAQUE, SceneBoneCellOut,
    SceneBonePublishOut, SceneMoveLevelsOut, TELEPORT_DIST_SQ,
};

// ===========================================================================
// 1. Verus-Verified Bone Slot Capacity Doubling, Offsets & Cell Bounds
// ===========================================================================

/// Safe doubling capacity growth for bone stages (`EnsureBoneSlots` / `EnsureDbStage`).
///
/// Fixes C# signed 32-bit overflow & infinite loop in `while (cap < want) cap *= 2;` when
/// `want` exceeds `1 << 30`, and clamps below `MAX_BONE_CAP` (65,536 slots) so `slot * BONE_FLOATS`
/// never overflows `i32`. Returns `-1` if `want > MAX_BONE_CAP`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        want > MAX_BONE_CAP ==> r == -1,
        (0 <= want && want <= MAX_BONE_CAP) ==> (want <= r && r <= MAX_BONE_CAP),
        (want <= 0) ==> (0 <= r && r <= MAX_BONE_CAP),
        (0 <= cur_cap && cur_cap <= MAX_BONE_CAP && want <= cur_cap) ==> r == cur_cap,
        (0 <= cur_cap && cur_cap <= MAX_BONE_CAP && want <= MAX_BONE_CAP) ==> r >= cur_cap,
))]
pub fn next_bone_cap(want: i32, cur_cap: i32, init_cap: i32) -> i32 {
    if want > MAX_BONE_CAP {
        return -1;
    }
    let cur = if cur_cap <= 0 {
        0
    } else if cur_cap > MAX_BONE_CAP {
        MAX_BONE_CAP
    } else {
        cur_cap
    };
    if want <= cur {
        return cur;
    }
    let mut cap = if cur > 0 {
        cur
    } else if init_cap <= 0 {
        FIRST_DB_BONE_SLOTS
    } else if init_cap > MAX_BONE_CAP {
        MAX_BONE_CAP
    } else {
        init_cap
    };
    while cap < want {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                1 <= cap && cap <= MAX_BONE_CAP,
                cur < want && want <= MAX_BONE_CAP,
                cur <= cap,
                (0 <= cur_cap && cur_cap <= MAX_BONE_CAP) ==> cur == cur_cap,
            ]);
            verus_builtin::decreases(MAX_BONE_CAP - cap);
        });
        if cap > MAX_BONE_CAP / 2 {
            return MAX_BONE_CAP;
        }
        cap = cap * 2;
    }
    cap
}

/// Float offset into the bone SSBO for bone slot `slot` (`slot * BoneFloats`), or `-1` if out of bounds.
/// Proves exact `BONE_FLOATS` (1024) alignment and zero `i32` overflow across `[0, MAX_BONE_CAP)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(off =>
    ensures
        (0 <= slot && slot < MAX_BONE_CAP) ==> (
            off == slot * BONE_FLOATS
            && off >= 0
            && off % BONE_FLOATS == 0
            && off + BONE_FLOATS <= MAX_BONE_CAP * BONE_FLOATS
        ),
        !(0 <= slot && slot < MAX_BONE_CAP) ==> off == -1,
))]
pub const fn bone_offset_floats(slot: i32) -> i32 {
    if slot < 0 || slot >= MAX_BONE_CAP {
        return -1;
    }
    slot * BONE_FLOATS
}

/// Resolve an absolute bone index (`_oBone[i]`) to a bone slot in `[0, bone_slots)`, or `-1`.
///
/// Fixes C# `PoseMovedNow(int bone)` bug where `bone = -1` divided to `s = -1 / 64 == 0`
/// (falsely reading slot 0) and `bone <= -64` indexed negative into `_boneStage.Span[s]`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(s =>
    ensures
        (bone_idx < 0 || bone_slots <= 0) ==> s == -1,
        s >= 0 ==> (0 <= s && s < bone_slots && s == bone_idx / BONE_COUNT),
        (bone_idx >= 0 && bone_slots > 0 && bone_idx / BONE_COUNT < bone_slots) ==> s == bone_idx / BONE_COUNT,
        (bone_idx >= 0 && bone_slots > 0 && bone_idx / BONE_COUNT >= bone_slots) ==> s == -1,
))]
pub const fn bone_slot_from_index(bone_idx: i32, bone_slots: i32) -> i32 {
    if bone_idx < 0 || bone_slots <= 0 {
        return -1;
    }
    let slot = bone_idx / BONE_COUNT;
    if slot >= bone_slots { -1 } else { slot }
}

/// Compute a 64-bit contiguous bitmask of `len` bits starting at `off` (`0 <= off < 64`,
/// `1 <= len`, `off + len <= 64`). External body for clean shift-free Z3 verification of callers.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(mask =>
    requires
        0 <= off && off < BONE_COUNT,
        1 <= len && off + len <= BONE_COUNT,
    ensures
        mask != 0u64,
        len == BONE_COUNT ==> mask == u64::MAX,
))]
pub const fn bone_cell_mask_bits(off: i32, len: i32) -> u64 {
    if len >= BONE_COUNT {
        u64::MAX
    } else {
        ((1u64 << (len as u32)) - 1u64) << (off as u32)
    }
}

/// Validate and clamp a bone cell slice `[at, at + count)` inside its containing 64-bone slot
/// (`AlloyRenderer.Cell` / `DbBoneSeedPrev`), returning slot index, in-slot offset, clamped length,
/// and exact 64-bone bitmask without shift UB.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
    ensures
        out.valid == 0u8 || out.valid == 1u8,
        out.valid == 1u8 ==> (
            0 <= out.slot && out.slot < stage_len
            && 0 <= out.off && out.off < BONE_COUNT
            && 1 <= out.len && out.off + out.len <= BONE_COUNT
            && out.cell_mask != 0u64
        ),
        (at < 0 || count <= 0 || stage_len <= 0) ==> out.valid == 0u8,
        out.valid == 0u8 ==> (out.len == 0 && out.cell_mask == 0u64),
))]
pub const fn bone_cell_range(at: i32, count: i32, stage_len: i32) -> SceneBoneCellOut {
    if at < 0 || count <= 0 || stage_len <= 0 {
        return SceneBoneCellOut {
            slot: -1,
            off: 0,
            len: 0,
            valid: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
            cell_mask: 0,
        };
    }
    let slot = at / BONE_COUNT;
    if slot >= stage_len {
        return SceneBoneCellOut {
            slot: -1,
            off: 0,
            len: 0,
            valid: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
            cell_mask: 0,
        };
    }
    let off = at % BONE_COUNT;
    let avail = BONE_COUNT - off;
    let len = if count < avail { count } else { avail };
    let cell_mask = bone_cell_mask_bits(off, len);
    SceneBoneCellOut {
        slot,
        off,
        len,
        valid: 1,
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
        cell_mask,
    }
}

/// Number of `u64` bitmap words needed for `cap` bone slots (`(cap + 63) >> 6`), overflow-free.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(words =>
    ensures
        cap <= 0 ==> words == 0,
        cap > 0 ==> (
            words >= 1
            && (words as int) * 64 >= cap as int
            && ((words as int) - 1) * 64 < cap as int
        ),
))]
pub const fn bone_bit_words(cap: i32) -> i32 {
    if cap <= 0 {
        return 0;
    }
    (((cap as i64) + 63) / 64) as i32
}

/// Overflow-safe growth capacity for `_dpStage` (`AlloyRenderer.NoteDanglyPrev`).
/// Fixes C# signed 32-bit overflow in `_dpUsed + outgoing.Length * 3` and `_dpStage.Length * 2`.
/// Returns `-1` on invalid or overflowing request.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(cap =>
    ensures
        (cur_used < 0 || add_verts < 0 || cur_cap < 0) ==> cap == -1,
        (cur_used >= 0 && add_verts >= 0 && cur_cap >= 0
            && (cur_used as int) + (add_verts as int) * 3 > DANGLY_PREV_MAX_CAP as int) ==> cap == -1,
        cap >= 0 ==> (
            (cap as int) >= (cur_used as int) + (add_verts as int) * 3
            && (cap <= DANGLY_PREV_MAX_CAP || cap == cur_cap)
        ),
))]
pub const fn next_dangly_prev_cap(cur_used: i32, add_verts: i32, cur_cap: i32) -> i32 {
    if cur_used < 0 || add_verts < 0 || cur_cap < 0 {
        return -1;
    }
    let need: i64 = (cur_used as i64) + (add_verts as i64) * 3;
    if need > DANGLY_PREV_MAX_CAP as i64 {
        return -1;
    }
    if need <= cur_cap as i64 {
        return cur_cap;
    }
    let doubled: i64 = (cur_cap as i64) * 2;
    let floor: i64 = if need > DANGLY_PREV_MIN_CAP as i64 {
        need
    } else {
        DANGLY_PREV_MIN_CAP as i64
    };
    let cand: i64 = if doubled > floor { doubled } else { floor };
    if cand > DANGLY_PREV_MAX_CAP as i64 {
        DANGLY_PREV_MAX_CAP
    } else {
        cand as i32
    }
}

// ===========================================================================
// 2. Verus-Verified Previous-Frame Bone Slot Coherence & Motion Gating
// ===========================================================================

/// Previous-frame bone slot coherence masks (`AlloyRenderer.DbBonePublish`):
/// - A fresh slot publishes all 64 bones into both halves (`changed = u64::MAX`, `carry = 0`,
///   `need_second = 0`) so its first frame never smears from a prior tenant.
/// - A steady slot merges `changed = diff_mask | seed_mask`, settles deferred second-half bones
///   only where untouched (`carry = pending_second & !changed`), and schedules second-half catchup
///   strictly for non-seeded diffs (`need_second = diff_mask & !seed_mask`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
    ensures
        out.any_write == 0u8 || out.any_write == 1u8,
        is_fresh ==> (
            out.diff_mask == u64::MAX
            && out.changed_mask == u64::MAX
            && out.carry_mask == 0u64
            && out.need_second_mask == 0u64
            && out.any_write == 1u8
        ),
        !is_fresh ==> (
            out.diff_mask == diff_mask
            && out.changed_mask == (diff_mask | seed_mask)
            && out.carry_mask == (pending_second & !(diff_mask | seed_mask))
            && out.need_second_mask == (diff_mask & !seed_mask)
        ),
))]
pub const fn bone_prev_frame_coherence(
    is_fresh: bool,
    seed_mask: u64,
    diff_mask: u64,
    pending_second: u64,
) -> SceneBonePublishOut {
    if is_fresh {
        return SceneBonePublishOut {
            diff_mask: u64::MAX,
            changed_mask: u64::MAX,
            carry_mask: 0,
            need_second_mask: 0,
            any_write: 1,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
            _pad3: 0,
        };
    }
    let changed = diff_mask | seed_mask;
    let carry = pending_second & !changed;
    let need_second = diff_mask & !seed_mask;
    let any_write = if changed != 0 || carry != 0 { 1 } else { 0 };
    SceneBonePublishOut {
        diff_mask,
        changed_mask: changed,
        carry_mask: carry,
        need_second_mask: need_second,
        any_write,
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
        _pad3: 0,
    }
}

/// Whether a moved draw joins the velocity sweep (`AlloyRenderer.MoverJoins`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(joins =>
    ensures
        (own_depth && own_vertex) ==> !joins,
        (cls == SCENE_CLASS_OPAQUE as i32 || cls == SCENE_CLASS_CUTOUT as i32) ==>
            joins == !(own_depth && own_vertex),
        cls == SCENE_CLASS_BLENDED as i32 ==>
            joins == ((hosted || (blend_depth && !own_depth)) && !(own_depth && own_vertex)),
        (cls != SCENE_CLASS_OPAQUE as i32
            && cls != SCENE_CLASS_CUTOUT as i32
            && cls != SCENE_CLASS_BLENDED as i32) ==> !joins,
))]
pub const fn mover_joins(
    cls: i32,
    own_depth: bool,
    own_vertex: bool,
    hosted: bool,
    blend_depth: bool,
) -> bool {
    let class_ok = cls == SCENE_CLASS_OPAQUE as i32
        || cls == SCENE_CLASS_CUTOUT as i32
        || (cls == SCENE_CLASS_BLENDED as i32 && (hosted || (blend_depth && !own_depth)));
    class_ok && !(own_depth && own_vertex)
}

/// Depth compare kind for the mover velocity sweep (`AlloyRenderer.MoverDepthOf`):
/// `MOVER_DEPTH_EQUAL` (1) for anything with holes/alpha coverage, else `MOVER_DEPTH_NEARER_OR_EQUAL` (0).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(kind =>
    ensures
        kind == MOVER_DEPTH_NEARER_OR_EQUAL || kind == MOVER_DEPTH_EQUAL,
        (cls != SCENE_CLASS_OPAQUE as i32 || own_coverage) ==> kind == MOVER_DEPTH_EQUAL,
        (cls == SCENE_CLASS_OPAQUE as i32 && !own_coverage) ==> kind == MOVER_DEPTH_NEARER_OR_EQUAL,
))]
pub const fn mover_depth_kind(cls: i32, own_coverage: bool) -> u8 {
    if cls != SCENE_CLASS_OPAQUE as i32 || own_coverage {
        MOVER_DEPTH_EQUAL
    } else {
        MOVER_DEPTH_NEARER_OR_EQUAL
    }
}

/// Whether ownership slot `i` is a velocity mover on `frame_seq` (`AlloyRenderer.SlotMoverNow`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        posed ==> r == ((mv_moved_at == frame_seq) || pose_moved),
        !posed ==> r == (dangly || ((mv_moved_at == frame_seq) && has_mx)),
))]
pub const fn slot_mover_now(
    mv_moved_at: i32,
    frame_seq: i32,
    posed: bool,
    pose_moved: bool,
    dangly: bool,
    has_mx: bool,
) -> bool {
    let mv = mv_moved_at == frame_seq;
    if posed {
        mv || pose_moved
    } else {
        dangly || (mv && has_mx)
    }
}

// ===========================================================================
// 3. Hot Batched Bone Publish, Palette Compare & NaN/Teleport Matrix Checks
// ===========================================================================

/// Bit-exact compare of two 64-matrix bone palettes (`AlloyRenderer.PaletteMoved`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn palette_moved(now: &[u32; BONE_FLOATS as usize], prev: &[u32; BONE_FLOATS as usize]) -> bool {
    now != prev
}

/// Copy only the 16-float (`64`-byte) matrices selected by `mask` from `src` to `dst`
/// (`AlloyRenderer.CopyBoneMask`), coalescing contiguous set bit runs into single `copy_from_slice`s.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn copy_bone_mask(
    dst: &mut [u32; BONE_FLOATS as usize],
    src: &[u32; BONE_FLOATS as usize],
    mut mask: u64,
) {
    if mask == u64::MAX {
        dst.copy_from_slice(src);
        return;
    }
    while mask != 0 {
        let lo = mask.trailing_zeros() as usize;
        let inv = !(mask >> lo);
        let len = if inv == 0 {
            (BONE_COUNT as usize) - lo
        } else {
            inv.trailing_zeros() as usize
        };
        let start = lo * 16;
        let end = (lo + len) * 16;
        dst[start..end].copy_from_slice(&src[start..end]);
        let next_bit = lo + len;
        if next_bit >= BONE_COUNT as usize {
            break;
        }
        mask &= u64::MAX << next_bit;
    }
}

/// Batched per-slot DB bone publish (`AlloyRenderer.DbBonePublish` inner body):
/// handles fresh slot initialization, idle fast-exit, per-bone bit-exact diff + copy,
/// cell seeding, and deferred second-half catchup in a single zero-allocation Rust call.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn bone_publish_slot(
    now: &[u32; BONE_FLOATS as usize],
    prev: &mut [u32; BONE_FLOATS as usize],
    dst_prev: &mut [u32; BONE_FLOATS as usize],
    dst_curr: &mut [u32; BONE_FLOATS as usize],
    is_fresh: bool,
    rolled: bool,
    catchup: bool,
    seed_mask: u64,
    pending_second: u64,
) -> SceneBonePublishOut {
    if is_fresh {
        prev.copy_from_slice(now);
        dst_prev.copy_from_slice(now);
        dst_curr.copy_from_slice(now);
        return bone_prev_frame_coherence(true, 0, u64::MAX, 0);
    }

    if seed_mask == 0 && !palette_moved(now, prev) {
        if pending_second != 0 {
            if catchup {
                copy_bone_mask(dst_prev, prev, pending_second);
            } else {
                copy_bone_mask(dst_curr, prev, pending_second);
            }
        }
        return SceneBonePublishOut {
            diff_mask: 0,
            changed_mask: 0,
            carry_mask: pending_second,
            need_second_mask: 0,
            any_write: u8::from(pending_second != 0),
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
            _pad3: 0,
        };
    }

    let mut diff: u64 = 0;
    for k in 0..(BONE_COUNT as usize) {
        let base = k * 16;
        let end = base + 16;
        if now[base..end] == prev[base..end] {
            continue;
        }
        diff |= 1u64 << k;
        if rolled {
            dst_prev[base..end].copy_from_slice(&prev[base..end]);
        }
        dst_curr[base..end].copy_from_slice(&now[base..end]);
        prev[base..end].copy_from_slice(&now[base..end]);
    }

    if seed_mask != 0 {
        copy_bone_mask(dst_prev, now, seed_mask);
        copy_bone_mask(dst_curr, now, seed_mask);
        copy_bone_mask(prev, now, seed_mask);
    }

    let out = bone_prev_frame_coherence(false, seed_mask, diff, pending_second);
    if out.carry_mask != 0 {
        if catchup {
            copy_bone_mask(dst_prev, prev, out.carry_mask);
        } else {
            copy_bone_mask(dst_curr, prev, out.carry_mask);
        }
    }
    out
}

/// Find the lowest free bone slot `< bone_top` in `free_bits`, clearing its bit on hit (`-1` if none).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn alloc_bone_slot_pop_free(free_bits: &mut [u64], bone_top: i32) -> i32 {
    if bone_top <= 0 {
        return -1;
    }
    let words = (bone_bit_words(bone_top) as usize).min(free_bits.len());
    for (w, word) in free_bits[..words].iter_mut().enumerate() {
        let mask = *word;
        if mask == 0 {
            continue;
        }
        let bit = mask.trailing_zeros() as i32;
        let s = ((w as i32) << 6) + bit;
        if s >= bone_top {
            break;
        }
        *word = mask & (mask - 1);
        return s;
    }
    -1
}

/// NaN/Inf-hardened matrix difference predicate (`AlloyRenderer.Moved`):
/// returns `true` if any element differs by more than `step` OR if either matrix contains NaN/Inf.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn matrix_moved(a: &[f32; 16], b: &[f32; 16], step: f32) -> bool {
    let s = if step.is_finite() && step >= 0.0 { step } else { 0.0 };
    for k in 0..16 {
        let x = a[k];
        let y = b[k];
        if !x.is_finite() || !y.is_finite() || abs_f32(x - y) > s {
            return true;
        }
    }
    false
}

/// Single-pass two-tier matrix motion + teleport + NaN classification (`AlloyRenderer.MoveLevels`).
///
/// Computes both `caster_moved` (`> 1e-2`) and `mover_moved` (`> 1e-4`) in ONE 16-float loop
/// (halving matrix work vs two separate `Moved()` calls), flags `non_finite` if any element in
/// either matrix is NaN/Inf, and flags `teleported` when translation jumps past `TELEPORT_DIST_SQ`
/// (`50 m`) or `was` was non-finite so callers can snap `prev = model` and avoid TAA velocity smears.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn move_levels(was: &[f32; 16], now: &[f32; 16]) -> SceneMoveLevelsOut {
    let mut max_diff = 0.0f32;
    let mut non_finite = false;
    let mut was_non_finite = false;
    for k in 0..16 {
        let x = was[k];
        let y = now[k];
        if !x.is_finite() {
            was_non_finite = true;
            non_finite = true;
        }
        if !y.is_finite() {
            non_finite = true;
        }
        let d = abs_f32(x - y);
        if d > max_diff {
            max_diff = d;
        }
    }
    if non_finite {
        return SceneMoveLevelsOut {
            caster_moved: 1,
            mover_moved: 1,
            teleported: u8::from(was_non_finite),
            non_finite: 1,
        };
    }
    // Row-major System.Numerics Matrix4x4 stores translation in M41..M43 (indices 12, 13, 14).
    let dx = now[12] - was[12];
    let dy = now[13] - was[13];
    let dz = now[14] - was[14];
    let dist_sq = dx * dx + dy * dy + dz * dz;
    let teleported = !dist_sq.is_finite() || dist_sq > TELEPORT_DIST_SQ;
    SceneMoveLevelsOut {
        caster_moved: u8::from(max_diff > CASTER_STEP),
        mover_moved: u8::from(max_diff > MOVE_STEP),
        teleported: u8::from(teleported),
        non_finite: 0,
    }
}

// ===========================================================================
// 4. Verus Proof Lemmas
// ===========================================================================

#[cfg(verus_keep_ghost)]
verus! {
    /// Proves bone slot capacity doubling never overflows and bone offsets stay aligned & in `i32`.
    pub fn prove_bone_cap_and_offset_safety(want: i32, cur_cap: i32, init_cap: i32, slot: i32)
        requires
            0 <= want && want <= MAX_BONE_CAP,
            0 <= cur_cap && cur_cap <= MAX_BONE_CAP,
            0 <= slot && slot < want,
    {
        let cap = next_bone_cap(want, cur_cap, init_cap);
        assert(want <= cap && cap <= MAX_BONE_CAP);
        assert(cap >= cur_cap);
        assert(slot < cap);
        let off = bone_offset_floats(slot);
        assert(off == slot * BONE_FLOATS);
        assert(off >= 0 && off % BONE_FLOATS == 0);
        let words = bone_bit_words(cap);
        assert(words * 64 >= cap);
    }

    /// Proves negative bone indices never map to slot 0 and previous-frame coherence masks are exact.
    pub fn prove_bone_index_and_prev_coherence(
        bone_slots: i32,
        seed_mask: u64,
        diff_mask: u64,
        pending_second: u64,
    )
        requires
            bone_slots > 0,
    {
        let neg1 = bone_slot_from_index(-1, bone_slots);
        let neg64 = bone_slot_from_index(-64, bone_slots);
        assert(neg1 == -1 && neg64 == -1);
        let fresh = bone_prev_frame_coherence(true, seed_mask, diff_mask, pending_second);
        assert(fresh.changed_mask == u64::MAX && fresh.carry_mask == 0u64 && fresh.need_second_mask == 0u64);
        let steady = bone_prev_frame_coherence(false, seed_mask, diff_mask, pending_second);
        assert(steady.changed_mask == (diff_mask | seed_mask));
        assert(steady.carry_mask == (pending_second & !(diff_mask | seed_mask)));
        assert(steady.need_second_mask == (diff_mask & !seed_mask));
    }
}
