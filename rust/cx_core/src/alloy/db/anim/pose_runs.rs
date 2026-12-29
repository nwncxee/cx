//! Verus-verified animation run-queue indexing, gates, controller bounds, inverse bindings,
//! behavior classification, and NaN/Inf-safe run-advance / sampling / look-at / behavior math
//! (`DbAnim.cs`, `DbAnim.Runs.cs`, `DbAnim.Pose.cs`, `DbAnim.PoseLayer.cs`,
//! `DbAnim.LookAt.cs`, `DbAnim.Behavior.cs`).

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

use crate::alloy::sims::{
    QuatWxyz, QuatXyzw, Vec3F, anim_key_sample, anim_slerp, behavior_nav_basis, behavior_quat_mul,
    behavior_quat_pitch, behavior_quat_roll, behavior_quat_yaw, behavior_yaw_of,
    behavior_yaw_pitch_roll,
};
use crate::math::{abs_f32, atan2_f32, clamp_f32, copy_sign_f32, min_f32, sqrt_f32};

use super::types::*;

// ===========================================================================
// Verus-Verified Run Queue, Gates, Controller Bounds & Bindings
// ===========================================================================

/// Compute flat run-pool slot index `block * ANIM_MAX_RUNS + k` with overflow proof.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(slot =>
    requires
        block < ANIM_MAX_BLOCKS,
        k < ANIM_MAX_RUNS,
    ensures
        slot == block * ANIM_MAX_RUNS + k,
        slot < ANIM_MAX_BLOCKS * ANIM_MAX_RUNS,
))]
pub const fn anim_slot_index(block: usize, k: usize) -> usize {
    block * ANIM_MAX_RUNS + k
}

/// Advance the global animation pass serial, skipping `0` (`DbAnim.NextPass`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(next =>
    ensures
        next != 0,
))]
pub const fn anim_next_pass(cur_frame: i32) -> i32 {
    if cur_frame == i32::MAX {
        i32::MIN
    } else if cur_frame == -1 {
        1
    } else {
        cur_frame + 1
    }
}

/// Evaluate the three animate gates in engine order (`DbAnim.Gates`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(allow =>
    ensures
        allow == ((!(scene_valid && !scene_anim_on && (obj_flags & OBJ_ANIM_FORCED) == 0))
            && (obj_flags & OBJ_ANIM_ANIMATING) != 0),
))]
pub const fn anim_gates_allow(scene_valid: bool, scene_anim_on: bool, obj_flags: u32) -> bool {
    if scene_valid && !scene_anim_on && (obj_flags & OBJ_ANIM_FORCED) == 0 {
        return false;
    }
    (obj_flags & OBJ_ANIM_ANIMATING) != 0
}

/// First run index without `AddIn | Queued` (`DbAnim.CurrentIndex`), or `-1`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    requires
        count <= flags.len(),
        count <= ANIM_MAX_RUNS,
    ensures
        -1 <= res && res < count as i32,
        res >= 0 ==> (flags@[res as int] & (RUN_FLAG_ADD_IN | RUN_FLAG_QUEUED)) == 0,
        res >= 0 ==> forall|j: int| 0 <= j < res as int ==>
            (flags@[j] & (RUN_FLAG_ADD_IN | RUN_FLAG_QUEUED)) != 0,
        res == -1 ==> forall|j: int| 0 <= j < count as int ==>
            (flags@[j] & (RUN_FLAG_ADD_IN | RUN_FLAG_QUEUED)) != 0,
))]
pub fn anim_current_index(flags: &[i32], count: usize) -> i32 {
    let mask = RUN_FLAG_ADD_IN | RUN_FLAG_QUEUED;
    let mut k: usize = 0;
    while k < count {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                k <= count,
                count <= flags.len(),
                count <= ANIM_MAX_RUNS,
                mask == (RUN_FLAG_ADD_IN | RUN_FLAG_QUEUED),
                forall|j: int| 0 <= j < k as int ==> (flags@[j] & mask) != 0,
            ]);
            verus_builtin::decreases(count - k);
        });
        if (flags[k] & mask) == 0 {
            return k as i32;
        }
        k += 1;
    }
    -1
}

/// Queue insertion index for a new run (`DbAnim.PlayAnimationCore`).
/// Add-in runs insert at `0`; normal/queued runs insert past leading add-ins (and past queued runs when not queued).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(idx =>
    requires
        count <= flags.len(),
        count <= ANIM_MAX_RUNS,
    ensures
        idx <= count,
        (new_flags & RUN_FLAG_ADD_IN) != 0 ==> idx == 0,
        idx < count && (new_flags & RUN_FLAG_ADD_IN) == 0 ==> (
            (flags@[idx as int] & RUN_FLAG_ADD_IN) == 0
                && ((new_flags & RUN_FLAG_QUEUED) != 0 || (flags@[idx as int] & RUN_FLAG_QUEUED) == 0)
        ),
))]
pub fn anim_insert_index(flags: &[i32], count: usize, new_flags: i32) -> usize {
    if (new_flags & RUN_FLAG_ADD_IN) != 0 {
        return 0;
    }
    let new_queued = (new_flags & RUN_FLAG_QUEUED) != 0;
    let mut idx: usize = 0;
    while idx < count {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                idx <= count,
                count <= flags.len(),
                count <= ANIM_MAX_RUNS,
                (new_flags & RUN_FLAG_ADD_IN) == 0,
                new_queued == ((new_flags & RUN_FLAG_QUEUED) != 0),
            ]);
            verus_builtin::decreases(count - idx);
        });
        let fl = flags[idx];
        if (fl & RUN_FLAG_ADD_IN) == 0 && (new_queued || (fl & RUN_FLAG_QUEUED) == 0) {
            return idx;
        }
        idx += 1;
    }
    idx
}

/// True iff every active non-queued run has finished blending in and is not fading out (`DbAnim.Settled`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(settled =>
    requires
        count <= flags.len(),
        count <= has_anim.len(),
        count <= blend_full.len(),
        count <= ANIM_MAX_RUNS,
    ensures
        settled <==> forall|k: int| 0 <= k < count as int ==> (
            has_anim@[k] == 0u8
                || (flags@[k] & RUN_FLAG_QUEUED) != 0
                || ((flags@[k] & RUN_FLAG_FADE_OUT) == 0 && blend_full@[k] != 0u8)
        ),
))]
pub fn anim_is_settled(flags: &[i32], has_anim: &[u8], blend_full: &[u8], count: usize) -> bool {
    let mut k: usize = 0;
    while k < count {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                k <= count,
                count <= flags.len(),
                count <= has_anim.len(),
                count <= blend_full.len(),
                count <= ANIM_MAX_RUNS,
                forall|j: int| 0 <= j < k as int ==> (
                    has_anim@[j] == 0u8
                        || (flags@[j] & RUN_FLAG_QUEUED) != 0
                        || ((flags@[j] & RUN_FLAG_FADE_OUT) == 0 && blend_full@[j] != 0u8)
                ),
            ]);
            verus_builtin::decreases(count - k);
        });
        if has_anim[k] != 0 {
            let fl = flags[k];
            if (fl & RUN_FLAG_QUEUED) == 0 {
                if (fl & RUN_FLAG_FADE_OUT) != 0 || blend_full[k] == 0 {
                    return false;
                }
            }
        }
        k += 1;
    }
    true
}

/// Overflow-safe multi-key controller buffer check (`DbAnim.Pose.Holds`).
/// Fixes C# negative `n` / `3 * cols` overflow hazards and proves linear and Bezier accesses stay in bounds.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        ok ==> (
            n > 0
                && min_cols >= 1
                && cols >= min_cols
                && (n as int) * ((if bezier { 3int } else { 1int }) * (cols as int)) <= values_len as int
        ),
))]
pub fn anim_controller_holds(
    n: usize,
    cols: usize,
    bezier: bool,
    values_len: usize,
    min_cols: usize,
) -> bool {
    if n == 0 || min_cols == 0 || cols < min_cols {
        return false;
    }
    let rows: usize = if bezier { 3 } else { 1 };
    if cols > values_len / rows {
        return false;
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(rows * cols <= values_len && rows * cols >= 1) by (nonlinear_arith)
            requires rows >= 1, cols >= 1, cols <= values_len / rows;
    }
    let stride = rows * cols;
    if n > values_len / stride {
        return false;
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((n as int) * (stride as int) <= values_len as int) by (nonlinear_arith)
            requires stride >= 1, n <= values_len / stride;
    }
    true
}

/// Build first-writer-wins inverse binding `model_node -> anim_node` (`DbAnim.Pose.Inverse`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    requires
        node_map.len() <= i32::MAX as usize,
    ensures
        final(inv_out)@.len() == old(inv_out)@.len(),
        forall|m: int| 0 <= m < final(inv_out)@.len() ==> (
            final(inv_out)@[m] == -1
                || (0 <= final(inv_out)@[m]
                    && (final(inv_out)@[m] as int) < node_map@.len()
                    && node_map@[final(inv_out)@[m] as int] == m)
        ),
))]
pub fn anim_build_inverse_binding(node_map: &[i32], inv_out: &mut [i32]) {
    let m_len = inv_out.len();
    let mut i: usize = 0;
    while i < m_len {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= m_len,
                m_len == inv_out@.len(),
                forall|k: int| 0 <= k < i as int ==> inv_out@[k] == -1,
            ]);
            verus_builtin::decreases(m_len - i);
        });
        inv_out[i] = -1;
        i += 1;
    }

    let a_len = node_map.len();
    let mut a: usize = 0;
    while a < a_len {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                a <= a_len,
                a_len == node_map@.len(),
                a_len <= i32::MAX as usize,
                m_len == inv_out@.len(),
                forall|m: int| 0 <= m < m_len as int ==> (
                    inv_out@[m] == -1
                        || (0 <= inv_out@[m]
                            && (inv_out@[m] as int) < a as int
                            && node_map@[inv_out@[m] as int] == m)
                ),
            ]);
            verus_builtin::decreases(a_len - a);
        });
        let n = node_map[a];
        if n >= 0 {
            let nu = n as usize;
            if nu < m_len && inv_out[nu] < 0 {
                inv_out[nu] = a as i32;
            }
        }
        a += 1;
    }
}

/// Kind-scoped controller routing (`DbAnim.Pose.Control`, CX-120).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(v =>
    ensures
        v <= CTL_DISPATCH_CHANNEL,
        ctl_type == CTL_POSITION ==> v == CTL_DISPATCH_POSITION,
        ctl_type == CTL_ORIENTATION ==> v == CTL_DISPATCH_ORIENTATION,
        ctl_type == CTL_SCALE ==> v == CTL_DISPATCH_SCALE,
        ctl_type != CTL_POSITION && ctl_type != CTL_ORIENTATION && ctl_type != CTL_SCALE
            && part_kind == PART_KIND_EMITTER ==> v == CTL_DISPATCH_CHANNEL,
        ctl_type == CTL_LIGHT_RADIUS && part_kind == PART_KIND_LIGHT ==> v == CTL_DISPATCH_LIGHT_RADIUS,
        ctl_type == CTL_SELF_ILLUM && part_kind == PART_KIND_LIGHT ==> v == CTL_DISPATCH_LIGHT_UNCARRIED,
        ctl_type == CTL_SELF_ILLUM && part_kind == PART_KIND_MESH ==> v == CTL_DISPATCH_MESH_SELF_ILLUM,
        ctl_type == CTL_ALPHA && part_kind == PART_KIND_MESH ==> v == CTL_DISPATCH_MESH_ALPHA,
))]
pub const fn anim_control_dispatch(ctl_type: i32, part_kind: u8) -> u8 {
    match ctl_type {
        CTL_POSITION => CTL_DISPATCH_POSITION,
        CTL_ORIENTATION => CTL_DISPATCH_ORIENTATION,
        CTL_SCALE => CTL_DISPATCH_SCALE,
        _ => match part_kind {
            PART_KIND_EMITTER => CTL_DISPATCH_CHANNEL,
            PART_KIND_LIGHT => match ctl_type {
                CTL_LIGHT_COLOR => CTL_DISPATCH_LIGHT_COLOR,
                CTL_LIGHT_RADIUS => CTL_DISPATCH_LIGHT_RADIUS,
                CTL_LIGHT_MUL => CTL_DISPATCH_LIGHT_MUL,
                _ => CTL_DISPATCH_LIGHT_UNCARRIED,
            },
            PART_KIND_MESH
            | PART_KIND_SKIN
            | PART_KIND_DANGLY
            | PART_KIND_ANIM_MESH
            | PART_KIND_AABB
            | PART_KIND_MERGED => match ctl_type {
                CTL_ALPHA => CTL_DISPATCH_MESH_ALPHA,
                CTL_SELF_ILLUM => CTL_DISPATCH_MESH_SELF_ILLUM,
                _ => CTL_DISPATCH_CHANNEL,
            },
            _ => CTL_DISPATCH_CHANNEL,
        },
    }
}

/// True iff `kind` belongs to the `CAurBehaviorAttach*` family carrying `DieWithoutParent` (`DbAnim.Behavior.AttachFamily`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        ok == (kind >= BEH_KIND_ATTACH && kind <= BEH_KIND_CROSS_SCENE_ATTACH_OFFSET),
))]
pub const fn anim_behavior_is_attach_family(kind: i32) -> bool {
    kind >= BEH_KIND_ATTACH && kind <= BEH_KIND_CROSS_SCENE_ATTACH_OFFSET
}

/// True iff `kind` is a cross-scene GUI attach (`DbAnim.Behavior.IsCrossSceneAttach`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        ok == (kind == BEH_KIND_CROSS_SCENE_ATTACH || kind == BEH_KIND_CROSS_SCENE_ATTACH_OFFSET),
))]
pub const fn anim_behavior_is_cross_scene_attach(kind: i32) -> bool {
    kind == BEH_KIND_CROSS_SCENE_ATTACH || kind == BEH_KIND_CROSS_SCENE_ATTACH_OFFSET
}

/// True iff dependency recursion depth is within `ANIM_MAX_DEPTH (64)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        ok == (depth >= 0 && depth < ANIM_MAX_DEPTH),
))]
pub const fn anim_behavior_depth_ok(depth: i32) -> bool {
    depth >= 0 && depth < ANIM_MAX_DEPTH
}

// ===========================================================================
// Verus End-to-End Formal Contract Proofs
// ===========================================================================

#[cfg(verus_keep_ghost)]
verus! {
    /// Proves:
    /// 1. Run-pool slot addressing is strictly injective across distinct `(block, k)` pairs.
    /// 2. `anim_controller_holds` guarantees both linear and Bezier keyframe accesses remain strictly in-bounds.
    /// 3. `anim_next_pass` never produces sentinel `0`.
    /// 4. Kind-scoped controller dispatch separates colliding IDs (88, 100, 128) across Mesh/Light/Emitter.
    pub fn prove_pose_runs_invariants(
        b1: usize,
        k1: usize,
        b2: usize,
        k2: usize,
        n: usize,
        cols: usize,
        values_len: usize,
        idx: usize,
        cur_frame: i32,
    )
        requires
            b1 < ANIM_MAX_BLOCKS && k1 < ANIM_MAX_RUNS,
            b2 < ANIM_MAX_BLOCKS && k2 < ANIM_MAX_RUNS,
            b1 != b2 || k1 != k2,
            1 <= idx && idx < n,
    {
        let s1 = anim_slot_index(b1, k1);
        let s2 = anim_slot_index(b2, k2);
        assert(s1 != s2);

        let next = anim_next_pass(cur_frame);
        assert(next != 0);

        if anim_controller_holds(n, cols, true, values_len, 3) {
            proof {
                let st = 3int * (cols as int);
                let k = ((idx - 1) as int) * st;
                // Prove Bezier far-key IN-tangent + 2 stays strictly inside `values_len`.
                assert(k + st + (cols as int) + 2 < (values_len as int)) by (nonlinear_arith)
                    requires
                        cols >= 3,
                        1 <= idx && idx < n,
                        st == 3 * (cols as int),
                        k == ((idx - 1) as int) * st,
                        (n as int) * st <= values_len as int;
            }
        }

        // Colliding file IDs 88, 100, 128 dispatch strictly by PartKind.
        let d0 = anim_control_dispatch(CTL_LIGHT_RADIUS, PART_KIND_LIGHT);
        let d1 = anim_control_dispatch(CTL_LIGHT_RADIUS, PART_KIND_EMITTER);
        let d2 = anim_control_dispatch(CTL_SELF_ILLUM, PART_KIND_MESH);
        let d3 = anim_control_dispatch(CTL_SELF_ILLUM, PART_KIND_LIGHT);
        let d4 = anim_control_dispatch(CTL_ALPHA, PART_KIND_MESH);
        let d5 = anim_control_dispatch(CTL_ALPHA, PART_KIND_EMITTER);
        assert(d0 == CTL_DISPATCH_LIGHT_RADIUS && d1 == CTL_DISPATCH_CHANNEL);
        assert(d2 == CTL_DISPATCH_MESH_SELF_ILLUM && d3 == CTL_DISPATCH_LIGHT_UNCARRIED);
        assert(d4 == CTL_DISPATCH_MESH_ALPHA && d5 == CTL_DISPATCH_CHANNEL);
    }
}

// ===========================================================================
// NaN/Inf-Safe Float Kernels (`verifier::external`)
// ===========================================================================

/// Safe linear ramp step (`DbAnim.Ramp`), fixing NaN/Inf/negative `dt` poisoning.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn anim_ramp_step(cur: f32, target: f32, rate: f32, dt: f32) -> AnimRampOut {
    if !rate.is_finite() || rate <= 0.0 {
        return AnimRampOut {
            value: if cur.is_finite() { cur } else if target.is_finite() { target } else { 1.0 },
            rate: 0.0,
            changed: 0,
            _pad: [0; 3],
        };
    }
    if !target.is_finite() {
        return AnimRampOut {
            value: if cur.is_finite() { cur } else { 1.0 },
            rate: 0.0,
            changed: 0,
            _pad: [0; 3],
        };
    }
    if !cur.is_finite() {
        return AnimRampOut { value: target, rate: 0.0, changed: 1, _pad: [0; 3] };
    }
    if !dt.is_finite() || dt <= 0.0 {
        return AnimRampOut { value: cur, rate, changed: 0, _pad: [0; 3] };
    }
    let step = rate * dt;
    let diff = target - cur;
    let next = if !step.is_finite() || abs_f32(diff) <= step {
        target
    } else {
        cur + copy_sign_f32(step, diff)
    };
    let next_rate = if next == target { 0.0 } else { rate };
    let changed = if next != cur || next_rate != rate { 1 } else { 0 };
    AnimRampOut { value: next, rate: next_rate, changed, _pad: [0; 3] }
}

/// Safe visual-scale ramp initializer (`DbAnim.SetVisScale`), guarding NaN/Inf `scale`/`over`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn anim_vis_scale_setup(cur: f32, scale: f32, over: f32) -> AnimVisScaleOut {
    let safe_cur = if cur.is_finite() { cur } else { 1.0 };
    let safe_target = if scale.is_finite() { scale } else { safe_cur };
    if over.is_finite() && over > 0.0 {
        let rate = abs_f32(safe_target - safe_cur) / over;
        if rate.is_finite() && rate > 0.0 {
            return AnimVisScaleOut {
                value: safe_cur,
                target: safe_target,
                rate,
                immediate: 0,
                _pad: [0; 3],
            };
        }
    }
    AnimVisScaleOut {
        value: safe_target,
        target: safe_target,
        rate: 0.0,
        immediate: 1,
        _pad: [0; 3],
    }
}

/// Safe fade-time clamp into `[0, max(0, clip_len)]` (`DbAnim.PlayAnimationCore`), fixing NaN propagation.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn anim_clamp_fade(fade_time: f32, clip_len: f32) -> f32 {
    let len = if clip_len.is_finite() && clip_len > 0.0 { clip_len } else { 0.0 };
    if !fade_time.is_finite() || fade_time <= 0.0 {
        0.0
    } else {
        min_f32(fade_time, len)
    }
}

/// Starting playhead for a fresh run (`DbAnim.PlayAnimationCore`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn anim_play_init_time(speed: f32, clip_len: f32, fade: f32) -> f32 {
    let len = if clip_len.is_finite() && clip_len > 0.0 { clip_len } else { 0.0 };
    let mut t = if !speed.is_finite() || speed == 0.0 {
        0.0
    } else if speed < 0.0 {
        len + RUN_INIT_TIME_EPS
    } else {
        -RUN_INIT_TIME_EPS
    };
    if fade.is_finite() && fade != 0.0 {
        t = fade;
    }
    t
}

/// Rebind playhead against a hot-reloaded clip length (`DbAnim.RebindActiveRuns`), fixing NaN/%/negative len bugs.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn anim_rebind_time(cur_time: f32, cur_prev: f32, new_len: f32, is_loop: bool) -> AnimRebindOut {
    if !new_len.is_finite() || new_len <= 0.0 {
        return AnimRebindOut { time: 0.0, prev: 0.0 };
    }
    let st = if cur_time.is_finite() { cur_time } else { 0.0 };
    let sp = if cur_prev.is_finite() { cur_prev } else { 0.0 };
    if is_loop {
        if st < 0.0 {
            AnimRebindOut { time: 0.0, prev: 0.0 }
        } else {
            let t = st % new_len;
            let safe_t = if t.is_finite() { clamp_f32(t, 0.0, new_len) } else { 0.0 };
            AnimRebindOut { time: safe_t, prev: safe_t }
        }
    } else {
        AnimRebindOut {
            time: clamp_f32(st, 0.0, new_len),
            prev: clamp_f32(sp, 0.0, new_len),
        }
    }
}

/// Phase-1 time advance & fade-out classification (`DbAnim.Advance`), NaN/Inf/zero-len safe.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn anim_advance_phase1(
    time: f32,
    rate: f32,
    blend: f32,
    flags: i32,
    done: u8,
    dt: f32,
    clip_len: f32,
) -> AnimAdvancePhase {
    let safe_len = if clip_len.is_finite() && clip_len > 0.0 { clip_len } else { 0.0 };
    let safe_time = if time.is_finite() { time } else { 0.0 };
    let safe_rate = if rate.is_finite() { rate } else { 0.0 };
    let safe_dt = if dt.is_finite() && dt > 0.0 { dt } else { 0.0 };
    let safe_blend = if blend.is_finite() { clamp_f32(blend, 0.0, 1.0) } else { 0.0 };

    let prev = safe_time;
    let t = safe_time + safe_dt * safe_rate;
    let t = if t.is_finite() { t } else { safe_time };

    if (flags & RUN_FLAG_FADE_OUT) == 0 {
        if t < 0.0 && safe_rate <= 0.0 {
            let wrap_ev = if (flags & RUN_FLAG_LOOP) != 0 { 1 } else { 0 };
            let wrapped = t + safe_len;
            let final_t = if wrapped < 0.0 { 0.0 } else { wrapped };
            return AnimAdvancePhase {
                prev,
                time: final_t,
                weight: safe_blend,
                blend: safe_blend,
                done,
                wrap_event: wrap_ev,
                need_start_queued: 0,
                remove_and_done: 0,
            };
        }
        if t <= safe_len || safe_rate < 0.0 {
            return AnimAdvancePhase {
                prev,
                time: t,
                weight: safe_blend,
                blend: safe_blend,
                done,
                wrap_event: 0,
                need_start_queued: 0,
                remove_and_done: 0,
            };
        }
        let wrap_ev = if (flags & RUN_FLAG_LOOP) != 0 { 2 } else { 0 };
        let mut rem = t - safe_len;
        if rem > safe_len {
            rem = safe_len;
        }
        return AnimAdvancePhase {
            prev,
            time: rem,
            weight: safe_blend,
            blend: safe_blend,
            done,
            wrap_event: wrap_ev,
            need_start_queued: 0,
            remove_and_done: 0,
        };
    }

    if done != 0 {
        return AnimAdvancePhase {
            prev,
            time: t,
            weight: 0.0,
            blend: safe_blend,
            done,
            wrap_event: 0,
            need_start_queued: 0,
            remove_and_done: 1,
        };
    }

    let mut out_t = t;
    let mut ramp = false;
    let mut w = 0.0;
    if t >= 0.0 || safe_rate > 0.0 {
        if t > safe_len && safe_rate >= 0.0 {
            out_t = safe_len;
        } else if (flags & RUN_FLAG_FADE_NOW) == 0 {
            w = safe_blend;
            ramp = true;
        }
    } else {
        out_t = 0.0;
    }

    AnimAdvancePhase {
        prev,
        time: out_t,
        weight: w,
        blend: safe_blend,
        done,
        wrap_event: 0,
        need_start_queued: if ramp { 0 } else { 1 },
        remove_and_done: 0,
    }
}

/// Fade-out decrement step executed after `StartQueued(k - 1)` (`DbAnim.Advance` lines 383-393).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn anim_advance_fade_decrement(blend: f32, fade: f32, dt: f32) -> AnimAdvancePhase {
    let safe_blend = if blend.is_finite() { clamp_f32(blend, 0.0, 1.0) } else { 0.0 };
    let safe_dt = if dt.is_finite() && dt > 0.0 { dt } else { 0.0 };
    let ft = if fade.is_finite() && fade > 0.0 { fade } else { 0.0 };
    let step = if ft <= 0.0 {
        2.0
    } else {
        let s = (safe_dt + safe_dt) / ft;
        if s.is_finite() { s } else { 2.0 }
    };
    let w = safe_blend - step;
    if !(w > 0.0) {
        if ft == 0.0 {
            AnimAdvancePhase {
                prev: 0.0,
                time: 0.0,
                weight: 1.0,
                blend: 1.0,
                done: 1,
                wrap_event: 0,
                need_start_queued: 0,
                remove_and_done: 0,
            }
        } else {
            AnimAdvancePhase {
                prev: 0.0,
                time: 0.0,
                weight: 0.0,
                blend: 0.0,
                done: 1,
                wrap_event: 0,
                need_start_queued: 0,
                remove_and_done: 0,
            }
        }
    } else {
        AnimAdvancePhase {
            prev: 0.0,
            time: 0.0,
            weight: w,
            blend: w,
            done: 0,
            wrap_event: 0,
            need_start_queued: 0,
            remove_and_done: 0,
        }
    }
}

/// Phase-2 blend weight ramp (`DbAnim.Advance` lines 399-413), NaN/negative-dt safe.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn anim_weight_ramp(w: f32, blend: f32, fade: f32, dt: f32, done: u8, flags: i32) -> AnimWeightRampOut {
    let safe_w = if w.is_finite() { clamp_f32(w, 0.0, 1.0) } else { 0.0 };
    let safe_blend = if blend.is_finite() { clamp_f32(blend, 0.0, 1.0) } else { 0.0 };
    if done != 0 || !(safe_w < 1.0) {
        return AnimWeightRampOut {
            weight: safe_w,
            blend: safe_blend,
            crossfaded: 0,
            evict_older: 0,
            _pad: [0; 2],
        };
    }
    let safe_dt = if dt.is_finite() && dt > 0.0 { dt } else { 0.0 };
    let step = if fade.is_finite() && fade > 0.0 {
        let s = safe_dt / fade;
        if s.is_finite() { s } else { 1.0 }
    } else {
        1.0
    };
    let next = safe_w + step;
    if next <= 1.0 {
        AnimWeightRampOut {
            weight: next,
            blend: next,
            crossfaded: 1,
            evict_older: 0,
            _pad: [0; 2],
        }
    } else {
        AnimWeightRampOut {
            weight: 1.0,
            blend: 1.0,
            crossfaded: 0,
            evict_older: if (flags & RUN_FLAG_ADD_IN) == 0 { 1 } else { 0 },
            _pad: [0; 2],
        }
    }
}

/// Cubic Bezier segment (`DbAnim.Pose.Bezier`), NaN-safe.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn anim_bezier_f32(p0: f32, out_t: f32, p3: f32, in_t: f32, t: f32) -> f32 {
    if !p0.is_finite() || !out_t.is_finite() || !p3.is_finite() || !in_t.is_finite() || !t.is_finite() {
        return if p0.is_finite() { p0 } else { 0.0 };
    }
    let u = 1.0 - t;
    let p1 = p0 + out_t;
    let p2 = p3 + in_t;
    p0 * u * u * u + 3.0 * p1 * u * u * t + 3.0 * p2 * u * t * t + p3 * t * t * t
}

/// Sample a scalar controller track (`DbAnim.Pose.SampleFloat`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn anim_sample_float(times: &[f32], values: &[f32], cols: usize, bezier: bool, t: f32) -> f32 {
    let n = times.len();
    if n == 0 || values.is_empty() {
        return 0.0;
    }
    if n == 1 {
        return if values[0].is_finite() { values[0] } else { 0.0 };
    }
    if !anim_controller_holds(n, cols, bezier, values.len(), 1) {
        return 0.0;
    }
    let st = (if bezier { 3 } else { 1 }) * cols;
    let key = anim_key_sample(times, if t.is_finite() { t } else { 0.0 });
    if key.idx <= 0 {
        return values[0];
    }
    if (key.idx as usize) >= n {
        return values[(n - 1) * st];
    }
    let k = ((key.idx as usize) - 1) * st;
    if bezier {
        anim_bezier_f32(values[k], values[k + 2 * cols], values[k + st], values[k + st + cols], key.alpha)
    } else if values[k] == values[k + st] {
        // Two equal keys are that key: the blend can miss it by a rounding step.
        values[k]
    } else {
        (1.0 - key.alpha) * values[k] + key.alpha * values[k + st]
    }
}

/// Sample a vector controller track (`DbAnim.Pose.SampleVector`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn anim_sample_vec3(times: &[f32], values: &[f32], cols: usize, bezier: bool, t: f32) -> Vec3F {
    let n = times.len();
    if n == 0 || values.len() < 3 {
        return Vec3F::default();
    }
    if n == 1 {
        return Vec3F { x: values[0], y: values[1], z: values[2] };
    }
    if !anim_controller_holds(n, cols, bezier, values.len(), 3) {
        return Vec3F::default();
    }
    let st = (if bezier { 3 } else { 1 }) * cols;
    let key = anim_key_sample(times, if t.is_finite() { t } else { 0.0 });
    if key.idx <= 0 {
        return Vec3F { x: values[0], y: values[1], z: values[2] };
    }
    if (key.idx as usize) >= n {
        let base = (n - 1) * st;
        return Vec3F { x: values[base], y: values[base + 1], z: values[base + 2] };
    }
    let k = ((key.idx as usize) - 1) * st;
    if bezier {
        let o = 2 * cols;
        let j = k + st;
        Vec3F {
            x: anim_bezier_f32(values[k], values[k + o], values[j], values[j + cols], key.alpha),
            y: anim_bezier_f32(values[k + 1], values[k + o + 1], values[j + 1], values[j + cols + 1], key.alpha),
            z: anim_bezier_f32(values[k + 2], values[k + o + 2], values[j + 2], values[j + cols + 2], key.alpha),
        }
    } else if values[k..k + 3] == values[k + st..k + st + 3] {
        Vec3F { x: values[k], y: values[k + 1], z: values[k + 2] }
    } else {
        let u = 1.0 - key.alpha;
        let a = key.alpha;
        Vec3F {
            x: values[k] * u + values[k + st] * a,
            y: values[k + 1] * u + values[k + st + 1] * a,
            z: values[k + 2] * u + values[k + st + 2] * a,
        }
    }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn safe_quat_xyzw(x: f32, y: f32, z: f32, w: f32) -> QuatXyzw {
    let lsq = x * x + y * y + z * z + w * w;
    if !lsq.is_finite() || !(lsq > 0.0) {
        QuatXyzw { x: 0.0, y: 0.0, z: 0.0, w: 1.0 }
    } else {
        QuatXyzw { x, y, z, w }
    }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn engine_slerp_xyzw(a: QuatXyzw, b: QuatXyzw, w: f32) -> QuatXyzw {
    let a = safe_quat_xyzw(a.x, a.y, a.z, a.w);
    let b = safe_quat_xyzw(b.x, b.y, b.z, b.w);
    let r = anim_slerp(
        QuatWxyz { w: a.w, x: a.x, y: a.y, z: a.z },
        QuatWxyz { w: b.w, x: b.x, y: b.y, z: b.z },
        w,
    );
    safe_quat_xyzw(r.x, r.y, r.z, r.w)
}

/// Sample a quaternion controller track (`DbAnim.Pose.SampleQuat`), guarding zero/NaN quaternions.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn anim_sample_quat(times: &[f32], values: &[f32], cols: usize, bezier: bool, t: f32) -> QuatXyzw {
    let id = QuatXyzw { x: 0.0, y: 0.0, z: 0.0, w: 1.0 };
    let n = times.len();
    if n == 0 || values.len() < 4 {
        return id;
    }
    if n == 1 {
        return safe_quat_xyzw(values[0], values[1], values[2], values[3]);
    }
    if !anim_controller_holds(n, cols, bezier, values.len(), 4) {
        return id;
    }
    let st = (if bezier { 3 } else { 1 }) * cols;
    let key = anim_key_sample(times, if t.is_finite() { t } else { 0.0 });
    if key.idx <= 0 {
        return safe_quat_xyzw(values[0], values[1], values[2], values[3]);
    }
    if (key.idx as usize) >= n {
        let base = (n - 1) * st;
        return safe_quat_xyzw(values[base], values[base + 1], values[base + 2], values[base + 3]);
    }
    let k = ((key.idx as usize) - 1) * st;
    engine_slerp_xyzw(
        QuatXyzw { x: values[k], y: values[k + 1], z: values[k + 2], w: values[k + 3] },
        QuatXyzw { x: values[k + st], y: values[k + st + 1], z: values[k + st + 2], w: values[k + st + 3] },
        key.alpha,
    )
}

/// NaN-safe scalar blend (`DbAnim.Pose.Control`), clamping `w` to `[0, 1]`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn anim_blend_scalar(was: f32, target: f32, w: f32) -> f32 {
    if !w.is_finite() || w <= 0.0 {
        return was;
    }
    if w >= 1.0 {
        return target;
    }
    w * target + (1.0 - w) * was
}

/// NaN-safe Vec3 blend (`DbAnim.Pose.Control`), clamping `w` to `[0, 1]`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn anim_blend_vec3(was: Vec3F, target: Vec3F, w: f32) -> Vec3F {
    if !w.is_finite() || w <= 0.0 {
        return was;
    }
    if w >= 1.0 {
        return target;
    }
    let u = 1.0 - w;
    Vec3F {
        x: target.x * w + was.x * u,
        y: target.y * w + was.y * u,
        z: target.z * w + was.z * u,
    }
}

/// NaN-safe quaternion blend (`DbAnim.Pose.Control`), clamping `w` to `[0, 1]`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn anim_blend_quat(was: QuatXyzw, target: QuatXyzw, w: f32) -> QuatXyzw {
    if !w.is_finite() || w <= 0.0 {
        return was;
    }
    if w >= 1.0 {
        return safe_quat_xyzw(target.x, target.y, target.z, target.w);
    }
    engine_slerp_xyzw(was, target, w)
}

/// Sanitize look-at yaw/pitch limits and max distance (`DbAnim.LookAtBeginParts`), fixing NaN limits.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn lookat_sanitize_limits(yaw_deg: f32, pitch_deg: f32, max_dist: f32) -> LookAtLimits {
    let yaw_limit = if yaw_deg.is_finite() {
        min_f32(abs_f32(yaw_deg), LOOKAT_LIMIT_MAX_DEG)
    } else {
        0.0
    };
    let pitch_limit = if pitch_deg.is_finite() {
        min_f32(abs_f32(pitch_deg), LOOKAT_LIMIT_MAX_DEG)
    } else {
        0.0
    };
    let max_dist = if max_dist.is_finite() { abs_f32(max_dist) } else { 0.0 };
    LookAtLimits { yaw_limit, pitch_limit, max_dist }
}

/// Look-at easing step `clamp(dt / 0.25, 0, 1)` (`DbAnim.LookAtStep`), NaN-safe.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn lookat_ease(dt: f32) -> f32 {
    if !dt.is_finite() || dt <= 0.0 {
        0.0
    } else {
        clamp_f32(dt / LOOKAT_EASE_SECONDS, 0.0, 1.0)
    }
}

/// Direction `(x, y, z)` to `(yaw, pitch)` degrees (`+Y = 0 deg`), fixing NaN bypass in `DbAnim.LookAt.Angles`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn lookat_angles(d: Vec3F) -> LookAtAnglesOut {
    if !d.x.is_finite() || !d.y.is_finite() || !d.z.is_finite() {
        return LookAtAnglesOut { yaw: 0.0, pitch: 0.0, valid: 0, _pad: [0; 3] };
    }
    let len = sqrt_f32(d.x * d.x + d.y * d.y + d.z * d.z);
    if !(len >= LOOKAT_MIN_DIR_LEN) {
        return LookAtAnglesOut { yaw: 0.0, pitch: 0.0, valid: 0, _pad: [0; 3] };
    }
    let rad2deg = 180.0 / core::f32::consts::PI;
    let yaw = atan2_f32(-d.x, d.y) * rad2deg;
    let pitch = atan2_f32(d.z, sqrt_f32(d.x * d.x + d.y * d.y)) * rad2deg;
    LookAtAnglesOut { yaw, pitch, valid: 1, _pad: [0; 3] }
}

/// Clamp `(yaw, pitch)` to look-at limits and ease `cur_rot` toward target orientation (`DbAnim.LookAtStep`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn lookat_step_rot(
    cur_rot: QuatXyzw,
    yaw_deg: f32,
    pitch_deg: f32,
    yaw_limit: f32,
    pitch_limit: f32,
    ease: f32,
) -> QuatXyzw {
    let lim_y = if yaw_limit.is_finite() && yaw_limit >= 0.0 {
        min_f32(yaw_limit, LOOKAT_LIMIT_MAX_DEG)
    } else {
        0.0
    };
    let lim_p = if pitch_limit.is_finite() && pitch_limit >= 0.0 {
        min_f32(pitch_limit, LOOKAT_LIMIT_MAX_DEG)
    } else {
        0.0
    };
    let y = if yaw_deg.is_finite() { clamp_f32(yaw_deg, -lim_y, lim_y) } else { 0.0 };
    let p = if pitch_deg.is_finite() { clamp_f32(pitch_deg, -lim_p, lim_p) } else { 0.0 };
    let e = if ease.is_finite() { clamp_f32(ease, 0.0, 1.0) } else { 0.0 };
    let q = behavior_quat_mul(
        behavior_yaw_pitch_roll(y, 0.0, 0.0),
        behavior_yaw_pitch_roll(0.0, p, 0.0),
    );
    engine_slerp_xyzw(cur_rot, QuatXyzw { x: q.x, y: q.y, z: q.z, w: q.w }, e)
}

/// Ending look-at fade step (`DbAnim.LookAtStep`), fixing NaN `dt` sticking forever.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn lookat_fade_step(weight: f32, dt: f32) -> LookAtFadeOut {
    if !weight.is_finite() || weight <= 0.0 {
        return LookAtFadeOut { weight: 0.0, finished: 1, _pad: [0; 3] };
    }
    let next = weight - lookat_ease(dt);
    if !(next > 0.0) {
        LookAtFadeOut { weight: 0.0, finished: 1, _pad: [0; 3] }
    } else {
        LookAtFadeOut { weight: next, finished: 0, _pad: [0; 3] }
    }
}

/// Free-fly navigate solver (`DbAnim.Behavior.Navigate`), NaN/Inf-safe.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn behavior_navigate_step(
    pos: Vec3F,
    rot: QuatXyzw,
    yaw_rate: f32,
    pitch_rate: f32,
    forward: f32,
    strafe: f32,
    dt: f32,
) -> BehaviorPoseOut {
    if !dt.is_finite() || !pos.x.is_finite() || !pos.y.is_finite() || !pos.z.is_finite() {
        return BehaviorPoseOut { pos, rot, changed: 0, _pad: [0; 3] };
    }
    let q = QuatWxyz { w: rot.w, x: rot.x, y: rot.y, z: rot.z };
    let mut yaw = behavior_quat_yaw(q);
    let mut pitch = behavior_quat_pitch(q);
    let roll = behavior_quat_roll(q);
    if yaw_rate.is_finite() {
        yaw += yaw_rate * dt;
    }
    if pitch_rate.is_finite() {
        pitch += pitch_rate * dt;
    }
    if !(pitch > 0.0) {
        pitch = 0.0;
    }
    let basis = behavior_nav_basis(yaw);
    let mut p = pos;
    if forward.is_finite() && forward != 0.0 {
        p.x += basis.forward.x * forward * dt;
        p.y += basis.forward.y * forward * dt;
    }
    if strafe.is_finite() && strafe != 0.0 {
        p.x += basis.right.x * (strafe * dt);
        p.y += basis.right.y * (strafe * dt);
        p.z += basis.right.z * (strafe * dt);
    }
    let out_q = behavior_yaw_pitch_roll(yaw, pitch, roll);
    BehaviorPoseOut {
        pos: p,
        rot: QuatXyzw { x: out_q.x, y: out_q.y, z: out_q.z, w: out_q.w },
        changed: 1,
        _pad: [0; 3],
    }
}

/// 2D XY spring camera (`DbAnim.Behavior.OnAStick`), NaN/zero-stick safe.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn behavior_on_a_stick_step(
    cam: Vec3F,
    tgt: Vec3F,
    height: f32,
    stick: f32,
    gain: f32,
    pitch: f32,
    mode: i32,
    dir: Vec3F,
    dt: f32,
) -> BehaviorPoseOut {
    let noop = BehaviorPoseOut {
        pos: cam,
        rot: QuatXyzw { x: 0.0, y: 0.0, z: 0.0, w: 1.0 },
        changed: 0,
        _pad: [0; 3],
    };
    if !dt.is_finite()
        || !stick.is_finite()
        || stick == 0.0
        || !height.is_finite()
        || !gain.is_finite()
        || !pitch.is_finite()
        || !cam.x.is_finite()
        || !cam.y.is_finite()
        || !tgt.x.is_finite()
        || !tgt.y.is_finite()
    {
        return noop;
    }
    let dx = tgt.x - cam.x;
    let dy = tgt.y - cam.y;
    let len = sqrt_f32(dx * dx + dy * dy);
    if !(len > 0.0) || !len.is_finite() {
        return noop;
    }
    let push = (len - stick) / stick * dt * gain;
    let mut want = Vec3F {
        x: cam.x + dx / len * push,
        y: cam.y + dy / len * push,
        z: height,
    };
    let mut aim = Vec3F { x: dx, y: dy, z: 0.0 };
    if mode != 0 && dir.x.is_finite() && dir.y.is_finite() && dir.z.is_finite() {
        let dir_len = sqrt_f32(dir.x * dir.x + dir.y * dir.y + dir.z * dir.z);
        if dir_len > 0.0 {
            let bx = tgt.x - want.x;
            let by = tgt.y - want.y;
            let back = sqrt_f32(bx * bx + by * by);
            want = Vec3F {
                x: tgt.x - back * dir.x,
                y: tgt.y - back * dir.y,
                z: height,
            };
            aim = dir;
        }
    }
    let q = behavior_yaw_pitch_roll(behavior_yaw_of(aim), pitch, 0.0);
    BehaviorPoseOut {
        pos: want,
        rot: QuatXyzw { x: q.x, y: q.y, z: q.z, w: q.w },
        changed: 1,
        _pad: [0; 3],
    }
}
