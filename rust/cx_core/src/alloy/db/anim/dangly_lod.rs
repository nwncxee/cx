//! Verus-verified dangly path selection, power-of-two bone cell packing, wall collider budgets,
//! LOD band clamping, dynamic list growth, and NaN/Inf-safe dangly/LOD/viewgate/morph math
//! (`DbAnim.Dangly*.cs`, `DbAnim.Lod.cs`, `DbAnim.ViewGate.cs`, `DbAnim.Dyn.cs`).

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

use crate::alloy::sims::{
    DANGLY_CLASS_STATIC, Mat4F, QuatXyzw, Vec3F, Vec4F, anim_morph_frames,
};
use crate::math::{abs_f32, clamp_f32, cos_f32, max_f32, min_f32, sin_f32, sqrt_f32};

use super::types::*;

// ===========================================================================
// Verus-Verified Dangly, LOD & Dynamic Buffer Logic
// ===========================================================================

/// Select the motion path for one dangly part (`DbAnim.Dangly.ChooseDangly`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(path =>
    ensures
        path <= DANGLY_PATH_VANILLA,
        !has_rig ==> path == DANGLY_PATH_VANILLA,
        has_rig && cls == DANGLY_CLASS_STATIC ==> path == DANGLY_PATH_REST,
        has_rig && cls != DANGLY_CLASS_STATIC ==> (
            (path == DANGLY_PATH_RIGGED) <==> (auto_motion && kind_on && skinning && !posed)
        ),
))]
pub const fn dangly_choose_path(
    cls: u8,
    has_rig: bool,
    auto_motion: bool,
    kind_on: bool,
    skinning: bool,
    posed: bool,
) -> u8 {
    if !has_rig {
        return DANGLY_PATH_VANILLA;
    }
    if cls == DANGLY_CLASS_STATIC {
        return DANGLY_PATH_REST;
    }
    if auto_motion && kind_on && skinning && !posed {
        DANGLY_PATH_RIGGED
    } else {
        DANGLY_PATH_VANILLA
    }
}

/// Smallest power-of-two bone cell `>= 2` holding `bones`, or `0` if `bones <= 0 || bones > 64`
/// (`DbAnim.DanglyBones.DanglyCellFor`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(cell =>
    ensures
        (bones <= 0 || bones > ANIM_BONE_COUNT as i32) ==> cell == 0,
        (bones >= 1 && bones <= ANIM_BONE_COUNT as i32) ==> (
            spec_is_pow2_bone_cell(cell as int)
                && (bones as usize) <= cell
                && cell <= ANIM_BONE_COUNT
        ),
))]
pub const fn dangly_cell_for(bones: i32) -> usize {
    if bones <= 0 || bones > ANIM_BONE_COUNT as i32 {
        0
    } else if bones <= 2 {
        2
    } else if bones <= 4 {
        4
    } else if bones <= 8 {
        8
    } else if bones <= 16 {
        16
    } else if bones <= 32 {
        32
    } else {
        64
    }
}

/// Size-class index `log2(cell)` in `1..=6` for a valid dangly cell, or `0` (`DbAnim.DanglyBones`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(cls =>
    ensures
        cls < ANIM_DANGLY_CELL_CLASSES,
        spec_is_pow2_bone_cell(cell as int) ==> (1 <= cls && cls <= 6),
        !spec_is_pow2_bone_cell(cell as int) ==> cls == 0,
))]
pub const fn dangly_cell_class(cell: usize) -> usize {
    match cell {
        2 => 1,
        4 => 2,
        8 => 3,
        16 => 4,
        32 => 5,
        64 => 6,
        _ => 0,
    }
}

/// Number of cells carved out of one 64-bone DB slot (`DbAnim.DanglyBones.DanglyBoneAlloc`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(cnt =>
    requires
        spec_is_pow2_bone_cell(cell as int),
    ensures
        1 <= cnt && cnt <= 32,
        cnt * cell == ANIM_BONE_COUNT,
))]
pub const fn dangly_page_cell_count(cell: usize) -> usize {
    ANIM_BONE_COUNT / cell
}

/// Absolute bone index of cell `cell_idx` inside page `slot`, proved strictly inside `[slot*64, (slot+1)*64)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(at =>
    requires
        0 <= slot && slot <= ANIM_MAX_BONE_SLOT,
        spec_is_pow2_bone_cell(cell as int),
        cell_idx < ANIM_BONE_COUNT / cell,
    ensures
        at == slot * (ANIM_BONE_COUNT as i32) + (cell_idx * cell) as i32,
        at >= slot * (ANIM_BONE_COUNT as i32),
        at + (cell as i32) <= slot * (ANIM_BONE_COUNT as i32) + (ANIM_BONE_COUNT as i32),
))]
pub fn dangly_page_cell_offset(slot: i32, cell: usize, cell_idx: usize) -> i32 {
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(
            cell_idx * cell + cell <= ANIM_BONE_COUNT
                && cell_idx * cell <= ANIM_BONE_COUNT
        ) by (nonlinear_arith)
            requires
                cell == 2 || cell == 4 || cell == 8 || cell == 16 || cell == 32 || cell == 64,
                cell_idx < ANIM_BONE_COUNT / cell;
        assert(
            0 <= (slot as int) * (ANIM_BONE_COUNT as int)
                && (slot as int) * (ANIM_BONE_COUNT as int) <= (ANIM_MAX_BONE_SLOT as int) * (ANIM_BONE_COUNT as int)
                && (ANIM_MAX_BONE_SLOT as int) * (ANIM_BONE_COUNT as int) + (ANIM_BONE_COUNT as int) <= i32::MAX as int
        ) by (nonlinear_arith)
            requires
                0 <= slot && slot <= ANIM_MAX_BONE_SLOT,
                ANIM_BONE_COUNT == 64,
                ANIM_MAX_BONE_SLOT == 33_554_430;
    }
    let page_base: i32 = slot * (ANIM_BONE_COUNT as i32);
    let off: usize = cell_idx * cell;
    page_base + (off as i32)
}

/// True iff an object qualifies as a static wall collider source (`DbAnim.DanglyWalls.WallSource`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        ok == (is_model && visible && !is_creature && !attached
            && (classification & (MODEL_CLASS_EFFECT | MODEL_CLASS_DOOR)) == 0),
))]
pub const fn dangly_wall_source_ok(
    is_model: bool,
    visible: bool,
    is_creature: bool,
    attached: bool,
    classification: u8,
) -> bool {
    is_model
        && visible
        && !is_creature
        && !attached
        && (classification & (MODEL_CLASS_EFFECT | MODEL_CLASS_DOOR)) == 0
}

/// Overflow-safe wall-gather budget window check (`DbAnim.DanglyWalls.WallBudgetLeft`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(plan =>
    ensures
        plan.allowed <= 1u8,
        plan.rolled <= 1u8,
        plan.rolled == 1u8 ==> (plan.next_window_at == now && plan.next_spent == 0),
        plan.rolled == 0u8 ==> (plan.next_window_at == window_at && plan.next_spent == spent),
        budget_ticks <= 0 ==> plan.allowed == 0u8,
))]
pub const fn dangly_wall_budget_check(
    now: i64,
    window_at: i64,
    spent: i64,
    window_ticks: i64,
    budget_ticks: i64,
) -> WallBudgetPlan {
    let should_roll = if window_ticks <= 0 {
        true
    } else if now < window_at {
        false
    } else if window_at >= 0 || now < 0 {
        now - window_at >= window_ticks
    } else {
        // window_at < 0 <= now and window_ticks > 0: `now - window_ticks` never overflows i64.
        now - window_ticks >= window_at
    };
    let (rolled, next_window_at, next_spent) = if should_roll {
        (1u8, now, 0i64)
    } else {
        (0u8, window_at, spent)
    };
    let allowed = if budget_ticks > 0 && next_spent < budget_ticks { 1u8 } else { 0u8 };
    WallBudgetPlan {
        allowed,
        rolled,
        _pad: [0; 6],
        next_window_at,
        next_spent,
    }
}

/// Number of LOD levels from alternate model presence (`DbAnim.Lod.LodModels`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(lv =>
    ensures
        1u8 <= lv && lv <= 3u8,
        has_level2 ==> lv == 3u8,
        !has_level2 && has_level1 ==> lv == 2u8,
        !has_level2 && !has_level1 ==> lv == 1u8,
))]
pub const fn lod_levels_from_flags(has_level1: bool, has_level2: bool) -> u8 {
    if has_level2 {
        3
    } else if has_level1 {
        2
    } else {
        1
    }
}

/// Clamp chosen LOD level to `[0, levels - 1]` and force `0` when LOD is disabled (`DbAnim.Lod.LodChoose`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(lv =>
    ensures
        lv <= 2u8,
        !enabled ==> lv == 0u8,
        levels <= 1u8 ==> lv == 0u8,
        enabled && levels >= 1u8 ==> lv < levels,
))]
pub const fn lod_clamp_level(want: i32, levels: u8, enabled: bool) -> u8 {
    if !enabled || levels <= 1 || want <= 0 {
        return 0;
    }
    let max_lv: u8 = if levels >= 3 { 2 } else { levels - 1 };
    let w: u8 = if want >= 2 { 2 } else { want as u8 };
    if w > max_lv { max_lv } else { w }
}

/// Overflow-safe dynamic part list capacity doubling (`DbAnim.Dyn.DynTake`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(next =>
    requires
        max_parts > 0,
        max_parts <= ANIM_MAX_PARTS,
    ensures
        next <= max_parts,
        cur < max_parts ==> next > cur,
        cur >= max_parts ==> next == max_parts,
))]
pub const fn dyn_next_list_cap(cur: usize, max_parts: usize) -> usize {
    if cur >= max_parts {
        return max_parts;
    }
    let half = max_parts / 2;
    if cur == 0 {
        1
    } else if cur > half {
        max_parts
    } else {
        cur * 2
    }
}

// ===========================================================================
// Verus End-to-End Formal Contract Proofs
// ===========================================================================

#[cfg(verus_keep_ghost)]
verus! {
    /// Proves:
    /// 1. Every valid rig bone count `1..=64` maps to a power-of-two cell with class `1..=6`,
    ///    and every cell index in the page lies strictly inside `[slot*64, (slot+1)*64)` without overlap.
    /// 2. `dangly_choose_path` sends Static rigs to Rest and non-rig parts to Vanilla.
    /// 3. `lod_clamp_level` never exceeds `levels - 1` or `2`, and always resets to `0` when disabled.
    pub fn prove_dangly_lod_invariants(bones: i32, slot: i32, cell_idx: usize, want: i32, levels: u8)
        requires
            1 <= bones && bones <= ANIM_BONE_COUNT as i32,
            0 <= slot && slot <= ANIM_MAX_BONE_SLOT,
            1u8 <= levels && levels <= 3u8,
    {
        let cell = dangly_cell_for(bones);
        assert(spec_is_pow2_bone_cell(cell as int));
        assert(bones as usize <= cell && cell <= ANIM_BONE_COUNT);

        let cls = dangly_cell_class(cell);
        assert(1 <= cls && cls <= 6);

        let cnt = dangly_page_cell_count(cell);
        assert(cnt * cell == ANIM_BONE_COUNT);

        if cell_idx < cnt {
            let at = dangly_page_cell_offset(slot, cell, cell_idx);
            assert(at >= slot * 64);
            assert(at + (cell as i32) <= (slot + 1) * 64);
            if cell_idx + 1 < cnt {
                let at_next = dangly_page_cell_offset(slot, cell, cell_idx + 1);
                assert(at + (cell as i32) == at_next);
            }
        }

        let p_static = dangly_choose_path(DANGLY_CLASS_STATIC, true, true, true, true, false);
        let p_van = dangly_choose_path(3, false, true, true, true, false);
        assert(p_static == DANGLY_PATH_REST && p_van == DANGLY_PATH_VANILLA);

        let l_on = lod_clamp_level(want, levels, true);
        let l_off = lod_clamp_level(want, levels, false);
        assert(l_on < levels && l_on <= 2u8 && l_off == 0u8);
    }
}

// ===========================================================================
// NaN/Inf-Safe Float & Hash Kernels (`verifier::external`)
// ===========================================================================

/// FNV-1a 32-bit step for body collider topology hash (`DbAnim.DanglyBody.BodyTopologyHash`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub const fn dangly_body_hash_mix(h: u32, v: u32) -> u32 {
    h.wrapping_mul(FNV1A32_PRIME) ^ v
}

/// splitmix64 finalizer for per-part dynamic arena keys (`DbAnim.Dyn.Mix`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub const fn dyn_splitmix64(mut z: u64) -> u64 {
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

/// Rig maximum excursion reach (`DbAnim.DanglyBones.DanglyReach`), NaN/negative-safe.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn dangly_reach(is_shear: bool, arm: f32, cone: f32, joint_caps: &[f32], cage: f32) -> f32 {
    if !is_shear {
        if !arm.is_finite() || !cone.is_finite() || arm <= 0.0 || cone <= 0.0 {
            return 0.0;
        }
        let s = sin_f32(0.5 * clamp_f32(cone, 0.0, core::f32::consts::PI));
        let r = 2.0 * arm * s;
        return if r.is_finite() && r > 0.0 { r } else { 0.0 };
    }
    if !cage.is_finite() || cage <= 0.0 {
        return 0.0;
    }
    let mut r = 0.0f32;
    let mut j = 0;
    while j < joint_caps.len() {
        let c = joint_caps[j];
        if c.is_finite() && c > r {
            r = c;
        }
        j += 1;
    }
    let out = r * cage;
    if out.is_finite() && out > 0.0 { out } else { 0.0 }
}

/// Single-node posed check (`DbAnim.Dangly.DanglyPosed`), fixing NaN bypass (non-finite => posed).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn dangly_posed_check(part_rot: QuatXyzw, rest_rot: QuatXyzw, part_pos: Vec3F, rest_pos: Vec3F) -> bool {
    let dot = part_rot.x * rest_rot.x
        + part_rot.y * rest_rot.y
        + part_rot.z * rest_rot.z
        + part_rot.w * rest_rot.w;
    if !dot.is_finite() || abs_f32(dot) < DANGLY_POSE_COS_HALF {
        return true;
    }
    let dx = part_pos.x - rest_pos.x;
    let dy = part_pos.y - rest_pos.y;
    let dz = part_pos.z - rest_pos.z;
    let dsq = dx * dx + dy * dy + dz * dz;
    if !dsq.is_finite() || dsq > DANGLY_POSE_MOVE * DANGLY_POSE_MOVE {
        return true;
    }
    false
}

/// True iff every vertex hangs within `DANGLY_POSE_SETTLE` of rest (`DbAnim.Dangly.DanglyNearRest`),
/// fixing C# NaN bypass where a blown-up NaN mesh falsely passed `dsq > eps == false`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn dangly_near_rest(cur: &[Vec3F], rest: &[Vec3F]) -> bool {
    let n = if cur.len() < rest.len() { cur.len() } else { rest.len() };
    let thresh_sq = DANGLY_POSE_SETTLE * DANGLY_POSE_SETTLE;
    let mut i = 0;
    while i < n {
        let dx = cur[i].x - rest[i].x;
        let dy = cur[i].y - rest[i].y;
        let dz = cur[i].z - rest[i].z;
        let dsq = dx * dx + dy * dy + dz * dz;
        if !dsq.is_finite() || dsq > thresh_sq {
            return false;
        }
        i += 1;
    }
    true
}

/// Hand-over excess fade-out step (`DbAnim.Dangly.DanglyFadeOut`), NaN-safe.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn dangly_fade_step(left: f32, dt: f32, excess: &[Vec3F], dst: &mut [Vec3F]) -> DanglyFadeOut {
    if !left.is_finite() || !(left > 0.0) {
        return DanglyFadeOut { next_left: 0.0, move_dist: 0.0 };
    }
    let before = left / DANGLY_HANDOVER_FADE;
    let next_left = if dt.is_finite() && dt > 0.0 {
        max_f32(left - dt, 0.0)
    } else {
        left
    };
    let k = next_left / DANGLY_HANDOVER_FADE;
    let n = if dst.len() < excess.len() { dst.len() } else { excess.len() };
    let mut far = 0.0f32;
    let mut i = 0;
    while i < n {
        let e = excess[i];
        if e.x.is_finite() && e.y.is_finite() && e.z.is_finite() {
            dst[i].x += e.x * k;
            dst[i].y += e.y * k;
            dst[i].z += e.z * k;
            let len = sqrt_f32(e.x * e.x + e.y * e.y + e.z * e.z);
            if len.is_finite() && len > far {
                far = len;
            }
        }
        i += 1;
    }
    let delta = max_f32(before - k, 0.0);
    DanglyFadeOut {
        next_left,
        move_dist: far * delta,
    }
}

/// Mean area/breeze wind vector (`DbAnim.Dangly.DanglyMean`), NaN-safe.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn dangly_mean_wind(
    windy: bool,
    interior: bool,
    base_x: f32,
    base_y: f32,
    breeze: f32,
    clock: f32,
    speed_per_unit: f32,
) -> Vec3F {
    if !windy || !speed_per_unit.is_finite() {
        return Vec3F::default();
    }
    let area = if base_x.is_finite() && base_y.is_finite() {
        sqrt_f32(base_x * base_x + base_y * base_y)
    } else {
        0.0
    };
    let b = if !interior && breeze.is_finite() && breeze > 0.0 { breeze } else { 0.0 };
    let units = max_f32(area, b);
    if !(units > 0.0) || !units.is_finite() {
        return Vec3F::default();
    }
    let (dx, dy) = if area > 1e-4 {
        (base_x / area, base_y / area)
    } else {
        let t = if clock.is_finite() { clock * DANGLY_BREEZE_TURN } else { 0.0 };
        (cos_f32(t), sin_f32(t))
    };
    let scale = units * speed_per_unit;
    Vec3F { x: dx * scale, y: dy * scale, z: 0.0 }
}

/// Element-wise pose-held check (`DbAnim.DanglyWalls.WallPoseHeld`), fixing NaN bypass.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn dangly_wall_pose_held(a: &Mat4F, b: &Mat4F) -> bool {
    let mut i = 0;
    while i < 16 {
        let va = a.m[i];
        let vb = b.m[i];
        if !va.is_finite() || !vb.is_finite() || abs_f32(va - vb) > DANGLY_WALL_POSE_SLACK {
            return false;
        }
        i += 1;
    }
    true
}

/// Sphere-AABB intersection test (`DbAnim.DanglyWalls.SphereTouches`), NaN-safe.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn dangly_sphere_touches_aabb(s: Vec4F, lo: Vec3F, hi: Vec3F) -> bool {
    if !s.x.is_finite()
        || !s.y.is_finite()
        || !s.z.is_finite()
        || !s.w.is_finite()
        || !(s.w > 0.0)
        || !lo.x.is_finite()
        || !lo.y.is_finite()
        || !lo.z.is_finite()
        || !hi.x.is_finite()
        || !hi.y.is_finite()
        || !hi.z.is_finite()
    {
        return false;
    }
    let dx = max_f32(0.0, max_f32(lo.x - s.x, s.x - hi.x));
    let dy = max_f32(0.0, max_f32(lo.y - s.y, s.y - hi.y));
    let dz = max_f32(0.0, max_f32(lo.z - s.z, s.z - hi.z));
    dx * dx + dy * dy + dz * dz <= s.w * s.w
}

/// Fast conservative world-AABB test of model box `bmin..bmax` placed by `w` against `lo..hi`
/// (`DbAnim.DanglyWalls.PartBoxTouches`), NaN and inverted-box safe.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn dangly_part_box_touches(bmin: Vec3F, bmax: Vec3F, w: &Mat4F, lo: Vec3F, hi: Vec3F) -> bool {
    if !bmin.x.is_finite()
        || !bmin.y.is_finite()
        || !bmin.z.is_finite()
        || !bmax.x.is_finite()
        || !bmax.y.is_finite()
        || !bmax.z.is_finite()
        || !lo.x.is_finite()
        || !lo.y.is_finite()
        || !lo.z.is_finite()
        || !hi.x.is_finite()
        || !hi.y.is_finite()
        || !hi.z.is_finite()
        || bmin.x > bmax.x
        || bmin.y > bmax.y
        || bmin.z > bmax.z
    {
        return false;
    }
    let mut i = 0;
    while i < 16 {
        if !w.m[i].is_finite() {
            return false;
        }
        i += 1;
    }
    let cx = (bmin.x + bmax.x) * 0.5;
    let cy = (bmin.y + bmax.y) * 0.5;
    let cz = (bmin.z + bmax.z) * 0.5;
    let hx = (bmax.x - bmin.x) * 0.5;
    let hy = (bmax.y - bmin.y) * 0.5;
    let hz = (bmax.z - bmin.z) * 0.5;
    let wcx = cx * w.m[0] + cy * w.m[4] + cz * w.m[8] + w.m[12];
    let wcy = cx * w.m[1] + cy * w.m[5] + cz * w.m[9] + w.m[13];
    let wcz = cx * w.m[2] + cy * w.m[6] + cz * w.m[10] + w.m[14];
    let ex = abs_f32(w.m[0]) * hx + abs_f32(w.m[4]) * hy + abs_f32(w.m[8]) * hz;
    let ey = abs_f32(w.m[1]) * hx + abs_f32(w.m[5]) * hy + abs_f32(w.m[9]) * hz;
    let ez = abs_f32(w.m[2]) * hx + abs_f32(w.m[6]) * hy + abs_f32(w.m[10]) * hz;
    wcx - ex <= hi.x
        && wcx + ex >= lo.x
        && wcy - ey <= hi.y
        && wcy + ey >= lo.y
        && wcz - ez <= hi.z
        && wcz + ez >= lo.z
}

/// Two-threshold single-step LOD selector with squared distance hysteresis (`DbAnim.Lod.ChooseLod`).
/// Fixes NaN `d2`/`near`/`far`/`hyst` and negative `hyst` bugs while matching every `LodChoice` SelfCheck row.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn lod_choose(
    d2: f32,
    near: f32,
    far: f32,
    cur: i32,
    enabled: bool,
    scale_factor: f32,
    hyst: f32,
    has_alternate: bool,
) -> i32 {
    if !enabled
        || !has_alternate
        || !d2.is_finite()
        || d2 < 0.0
        || !scale_factor.is_finite()
        || !(scale_factor > 0.0)
        || !near.is_finite()
        || !far.is_finite()
    {
        return cur;
    }
    if cur < 0 || cur > 2 {
        return cur;
    }
    let safe_hyst = if hyst.is_finite() && hyst >= 0.0 { hyst } else { 0.0 };
    let t1 = near * scale_factor;
    let t2 = far * scale_factor;
    let t1sq = t1 * t1;
    let t2sq = t2 * t2;
    let plain = if d2 > t2sq {
        2
    } else if d2 > t1sq {
        1
    } else {
        0
    };
    if plain == cur {
        return cur;
    }
    let up = (1.0 + safe_hyst) * (1.0 + safe_hyst);
    if plain > cur {
        let bound = if cur == 0 { t1sq } else { t2sq };
        if d2 > bound * up { cur + 1 } else { cur }
    } else {
        let down = if cur == 1 { t1sq } else { t2sq };
        if d2 * up < down { cur - 1 } else { cur }
    }
}

/// Sun-shadow projection run length for frustum view gating (`DbAnim.ViewGate.ReachesView`), NaN-safe.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn viewgate_sun_shadow_run(longest_shadow: f32, radius: f32, sun_z: f32) -> f32 {
    if !longest_shadow.is_finite()
        || longest_shadow <= 0.0
        || !radius.is_finite()
        || !sun_z.is_finite()
    {
        return 0.0;
    }
    let r = max_f32(radius, 0.0);
    let denom = max_f32(-sun_z, 1e-3);
    min_f32(longest_shadow, (2.0 * r + VIEWGATE_SHADOW_DROP) / denom)
}

/// AnimMesh morph frame + alpha planner (`DbAnim.Dyn.Morph`).
/// Reuses Verus-verified `anim_morph_frames` and fixes TWO real C# bugs:
/// 1. `period == 0` with `vf >= 2` previously set `lerp = true` and computed `t / 0.0f` (`NaN`/`Inf`).
/// 2. Large `t / period` overflowed `(int)` to `i32::MIN`, clamping to frame `0` with huge extrapolation `alpha`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn dyn_morph_plan(t: f32, period: f32, vf: i32, tf: i32) -> DynMorphPlan {
    if !period.is_finite() || !(period > 0.0) || !t.is_finite() || t <= 0.0 {
        return DynMorphPlan {
            pos_frame: 0,
            uv_frame: 0,
            pos_alpha: 0.0,
            uv_alpha: 0.0,
            lerp_pos: 0,
            lerp_uv: 0,
            _pad: [0; 2],
        };
    }
    let raw = t / period;
    let max_f = if vf > tf { vf } else { tf };
    let max_f = if max_f > 0 { max_f } else { 0 };
    let frame: i32 = if !raw.is_finite() || raw >= (max_f as f32) {
        max_f
    } else if raw < 0.0 {
        0
    } else {
        raw as i32
    };
    let mf = anim_morph_frames(frame, vf, tf);
    let pos_alpha = if mf.lerp_pos != 0 {
        clamp_f32(raw - (mf.pos_frame as f32), 0.0, 1.0)
    } else {
        0.0
    };
    let uv_alpha = if mf.lerp_uv != 0 {
        clamp_f32(raw - (mf.uv_frame as f32), 0.0, 1.0)
    } else {
        0.0
    };
    DynMorphPlan {
        pos_frame: mf.pos_frame,
        uv_frame: mf.uv_frame,
        pos_alpha,
        uv_alpha,
        lerp_pos: mf.lerp_pos,
        lerp_uv: mf.lerp_uv,
        _pad: [0; 2],
    }
}
