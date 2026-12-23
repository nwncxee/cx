//! `#![no_std]` procedural leg, gait, settle, weight, mass, follow, and foot-placement core
//! (`Legs*.cs`, `StrideWarp.cs`, `Stride.cs`, `Settle.cs`, `FootPlacement.cs`, `Skating.cs`, `Gait.cs`,
//! `Weight.cs`, `Mass.cs`, `Follow.cs`, `Diagonal.Step`).

use crate::anim::gait_clip::GaitClipData;
use crate::anim::upper::{
    diagonal_ease, diagonal_lag, diagonal_step_time, diagonal_target, diagonal_walked,
    is_locomotion,
};
use crate::math::{abs_f32, atan2_f32, clamp_f32, cos_f32, max_f32, min_f32, sin_f32};
use crate::math::{quat_mul, quat_transform, sqrt_f32};
use crate::math::floor_f32;
use crate::anim::pose_math::{WOBBLE_MAX_STEPS, WOBBLE_STEP, arc_quat, quat_exp, quat_log, smooth_cd, smooth_cd_vec2, wobble_cd};
use crate::math::{QUAT_ID_XYZW, ceil_f32, ieee_remainder_f32, q_conj, q_from_axis_angle, q_norm, v3_add, v3_cross, v3_dist, v3_dot, v3_len, v3_len_sq, v3_scale, v3_sub};

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SAMPLES: usize = 4;

pub const FOOT_AGREE: f32 = 0.06;
pub const REACH: f32 = 0.97;
pub const MAX_DROP: f32 = 0.12;
pub const DROP_TIME: f32 = 0.06;
pub const STAND_FLOOR_TIME: f32 = 0.06;
pub const GAP_TIME: f32 = 0.25;
pub const GAP_MOVE: f32 = 0.05;
pub const GAP_TURN: f32 = 0.1;

pub const HOLD_SHARE: f32 = 0.12;
pub const YAW_CAP: f32 = 0.8;
pub const HOLD_SINK: f32 = 0.02;
pub const STEP_TIME: f32 = 0.2;
pub const STEP_LEAD: f32 = 0.15;
pub const STEP_LIFT: f32 = 0.04;
pub const AIM_FULL: f32 = 0.5;
pub const AIM_NONE: f32 = 0.9;
pub const SWING_END: f32 = 0.85;
pub const YAW_EASE: f32 = 0.3;
pub const LEFT_TIME: f32 = 0.15;
pub const MIN_TRAVEL: f32 = 0.1;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FOOTING_FRESH: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FOOTING_SWING: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FOOTING_HELD: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FOOTING_STEPPING: u8 = 3;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SETTLE_NONE: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SETTLE_WAITING: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SETTLE_FIRST: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SETTLE_SECOND: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SETTLE_EASING: u8 = 4;

const SETTLE_CATCH_GAP: f32 = 0.45;
const SETTLE_STEP_UP_TIME: f32 = 0.4;
const SETTLE_CATCH_TIME: f32 = 0.3;
const SETTLE_MAX_LIFT: f32 = 0.08;
const SETTLE_LIFT: f32 = 0.025;
const SETTLE_LIFT_FULL: f32 = 0.3;
const SETTLE_ADJUST: f32 = 0.1;
const SETTLE_EASE_TIME: f32 = 0.6;
const SETTLE_DONE: f32 = 0.002;
const SETTLE_TURN_STEP_TIME: f32 = 0.35;
const SETTLE_TURN_RATE: f32 = 0.6;
const SETTLE_TURN_SLACK: f32 = 0.08;
const SETTLE_TURN_WAIT: f32 = 0.3;

pub const RATE_MIN: f32 = 0.75;
pub const RATE_MAX: f32 = 1.35;
pub const STRIDE_MIN: f32 = 0.7;
pub const STRIDE_MAX: f32 = 1.4;
pub const WARP_MIN: f32 = 0.6;
pub const WARP_MAX: f32 = 1.6;
const BLENDED: f32 = 0.99;
const FRESH: f32 = 0.1;
const JUST_AFTER: f32 = 0.06;
const HELD_BACK: f32 = 0.5;
const SAME_LENGTH: f32 = 1e-3;

pub const FP_MIN_LIFT: f32 = 1e-4;
pub const FP_STAIR_GRADE: f32 = 0.2;
pub const FP_STAIR_WEIGHT: f32 = 0.5;
pub const FP_MOVE_SPEED: f32 = 0.5;
const FP_SMOOTH_TIME: f32 = 0.12;
const FP_SWING_TIME: f32 = 0.05;
const FP_MOVE_HOLD: f32 = 0.2;
const FP_GRADE_TIME: f32 = 0.2;
const FP_FADE_TIME: f32 = 0.25;

pub const GAIT_NONE: u8 = 0;
pub const GAIT_DRIVING: u8 = 1;
pub const GAIT_CLIENT_PATH: u8 = 2;
pub const GAIT_SERVER_PATH: u8 = 3;
pub const GAIT_FLOOR: f32 = 0.1;
pub const GAIT_SIDESTEP_RATE: f32 = 1600.0001;

const SKATING_MILLI: f32 = 1000.0;
const WEIGHT_MAX_CUE: f32 = 4.0;

const DIP_PER_ACCEL: f32 = 0.007;
const MAX_DIP: f32 = 0.06;
const LAND_FLOOR: f32 = 2.0;
const CLIMB_TIME: f32 = 0.1;
const DIP_HZ: f32 = 2.0;
const DIP_ZETA: f32 = 0.6;
const CHEST_HZ: f32 = 1.6;
const CHEST_ZETA: f32 = 0.5;
const LOADED_DIP: f32 = 1e-3;

const DEG: f32 = core::f32::consts::PI / 180.0;
const FOLLOW_HZ: f32 = 1.8;
const FOLLOW_ZETA: f32 = 0.45;
const FOLLOW_OMEGA: f32 = core::f32::consts::TAU * FOLLOW_HZ;
const FOLLOW_MAX_LAG: f32 = 7.0 * DEG;
pub const FOLLOW_FORE_SHARE: f32 = 0.5;
const FOLLOW_STEADY_TIME: f32 = 0.15;
pub const FOLLOW_STEADY_SHARE: f32 = 0.6;
const FOLLOW_MAX_STEADY: f32 = 12.0 * DEG;
const FOLLOW_FADE_TIME: f32 = 0.12;
pub const FOLLOW_MIN_LAG: f32 = 1e-3;
pub const FOLLOW_SHOWN_LAG: f32 = 0.5 * DEG;
pub const FOLLOW_SHOULDER_R: [f32; 3] = [0.201, -0.079, 0.35];
pub const FOLLOW_SHOULDER_L: [f32; 3] = [-0.201, -0.079, 0.35];
pub const FOLLOW_ARM_HANG: [f32; 3] = [0.0, 0.0, -0.4];

const DIAGONAL_FALLBACK_STEP: f32 = 0.5;
const DIAGONAL_MIN_TURN: f32 = 1e-3;

const POSE_MOTION_TIME: f32 = 0.15;
const POSE_ACCEL_TIME: f32 = 0.3;
const POSE_MIN_TRAVEL: f32 = 0.3;

// ---- C-ABI exact mirrors of C# Sequential structs (`Legs.Frame.cs`, `Legs.Foot.cs`, `StrideWarp.cs`, `FootPlacement.cs`) ----

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct LegKnobs {
    pub stride: u8,
    pub foot_ik: u8,
    pub max_slope: f32,
    pub lift: f32,
    pub mass: u8,
    pub diagonal: u8,
    pub pivot: u8,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct FloorSample {
    pub hit: u8,
    pub off: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct FootFloor {
    pub under: [FloorSample; SAMPLES],
    pub count: i32,
    pub land: FloorSample,
    pub new_f: u8,
    pub new_s: u8,
    pub slope_f: f32,
    pub slope_s: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct LegWalk {
    pub present: u8,
    pub weight: f32,
    pub strides: f32,
    pub dir: [f32; 3],
    pub lead_dir: [f32; 3],
    pub speed: f32,
    pub engine_rate: f32,
    pub rate: f32,
    pub phase: f32,
    pub length: f32,
    pub cyclic: u8,
    pub authored: u8,
    pub changed: u8,
    pub floor_r: f32,
    pub floor_l: f32,
    pub leg_length: f32,
    pub down_r: f32,
    pub down_l: f32,
    pub land_r: [f32; 3],
    pub land_l: [f32; 3],
    pub contact_r: u8,
    pub contact_l: u8,
    pub swing_r: f32,
    pub swing_l: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct LegFrame {
    pub dt: f32,
    pub snap: u8,
    pub gated: u8,
    pub tracked: u8,
    pub since: f32,
    pub knobs: LegKnobs,
    pub origin: [f32; 3],
    pub facing: [f32; 4],
    pub fwd_h: [f32; 3],
    pub right: [f32; 3],
    pub scale: f32,
    pub ground: f32,
    pub yaw_rate: f32,
    pub cue: f32,
    pub rise: f32,
    pub weight: f32,
    pub vel: [f32; 2],
    pub loco: u8,
    pub paced: u8,
    pub standing: u8,
    pub anim: i32,
    pub swapped: u8,
    pub hips: u8,
    pub r_ankle: [f32; 3],
    pub l_ankle: [f32; 3],
    pub r_thigh: [f32; 3],
    pub l_thigh: [f32; 3],
    pub walk: LegWalk,
    pub fade: f32,
    pub has_stance: u8,
    pub stance_r: [f32; 3],
    pub stance_l: [f32; 3],
    pub floor_r: FootFloor,
    pub floor_l: FootFloor,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Ahead {
    pub swing: u8,
    pub at: [f32; 2],
    pub u: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct LegPose {
    pub turned: u8,
    pub turn: f32,
    pub legs: [f32; 4],
    pub leg_fwd: [f32; 3],
    pub leg_fwd_h: [f32; 3],
    pub leg_right: [f32; 3],
    pub rate_next: f32,
    pub touchdown: u8,
    pub unvoiced: u8,
    pub landing: u8,
    pub ahead_r: Ahead,
    pub ahead_l: Ahead,
    pub warp_r: [f32; 3],
    pub warp_l: [f32; 3],
    pub foot_r: [f32; 3],
    pub foot_l: [f32; 3],
    pub drop: f32,
    pub body: f32,
    pub delta_r: [f32; 3],
    pub delta_l: [f32; 3],
    pub tilt_r: [f32; 4],
    pub tilt_l: [f32; 4],
    pub ik: u8,
    pub yaw_r: f32,
    pub yaw_l: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Footing {
    pub stage: u8,
    pub aired: u8,
    pub at: [f32; 2],
    pub to: [f32; 2],
    pub from: [f32; 2],
    pub landed: [f32; 2],
    pub heading: f32,
    pub off: [f32; 3],
    pub yaw: f32,
    pub off0: [f32; 3],
    pub yaw0: f32,
    pub u0: f32,
    pub aimed: f32,
    pub aim_u: f32,
    pub late: u8,
    pub far: f32,
    pub t: f32,
    pub t0: f32,
    pub most: f32,
    pub set: u8,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct HoldLimits {
    pub hip: [f32; 3],
    pub reach: f32,
    pub cap: f32,
    pub sink: f32,
    pub hold: f32,
    pub lift: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct LegState {
    pub turn: f32,
    pub turn_v: f32,
    pub heading: f32,
    pub footing_r: Footing,
    pub footing_l: Footing,
    pub planting: u8,
    pub drop: f32,
    pub drop_v: f32,
    pub leg_len: f32,
    pub floor: f32,
    pub floor_v: f32,
    pub turn_step: f32,
    pub left_r: [f32; 3],
    pub left_l: [f32; 3],
    pub left_vr: [f32; 3],
    pub left_vl: [f32; 3],
    pub seen: u8,
    pub seen_at: [f32; 3],
    pub seen_heading: f32,
    pub yaw_r: f32,
    pub yaw_l: f32,
    pub yaw_vr: f32,
    pub yaw_vl: f32,
    pub settle_loco: u8,
    pub settle_right: u8,
    pub settle_turn: u8,
    pub settle_spin: u8,
    pub settle_now: u8,
    pub settle_folded: u8,
    pub settle_stage: u8,
    pub settle_t: f32,
    pub settle_lift: f32,
    pub settle_step: f32,
    pub settle_from: [f32; 3],
    pub settle_hold: [f32; 3],
    pub settle_off: [f32; 2],
    pub settle_off_v: [f32; 2],
    pub settle_off_o: [f32; 2],
    pub settle_off_ov: [f32; 2],
    pub warp_r: [f32; 3],
    pub warp_l: [f32; 3],
    pub off_r: f32,
    pub vel_r: f32,
    pub off_l: f32,
    pub vel_l: f32,
    pub fr: f32,
    pub vfr: f32,
    pub sr: f32,
    pub vsr: f32,
    pub fl: f32,
    pub vfl: f32,
    pub sl: f32,
    pub vsl: f32,
    pub w: f32,
    pub vw: f32,
    pub dip: f32,
    pub dip_v: f32,
    pub climb: f32,
    pub climb_a: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct FootPlacementFeet {
    pub off_r: f32,
    pub off_l: f32,
    pub tilt_r: [f32; 4],
    pub tilt_l: [f32; 4],
}

/// Counts/extrema collected during one step so `cx_core` stays free of global state.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct LegCounters {
    pub settle_steps: i32,
    pub stairs: i32,
    pub mass_loaded: i32,
    pub warped: i32,
    pub planted: i32,
    pub released: i32,
    pub leftover: f32,
    pub max_drop: f32,
}

/// Sizes and landmark offsets exported for `LegsLayoutCheck` (`CXLG` ABI guarantee).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct LegLayoutInfo {
    pub leg_knobs_size: i32,
    pub floor_sample_size: i32,
    pub foot_floor_size: i32,
    pub leg_walk_size: i32,
    pub leg_frame_size: i32,
    pub ahead_size: i32,
    pub leg_pose_size: i32,
    pub footing_size: i32,
    pub hold_limits_size: i32,
    pub leg_state_size: i32,
    pub feet_size: i32,
    pub frame_walk_off: i32,
    pub frame_floor_r_off: i32,
    pub pose_yaw_r_off: i32,
    pub state_footing_r_off: i32,
    pub state_settle_stage_off: i32,
    pub state_climb_a_off: i32,
}

#[cfg(not(verus_keep_ghost))]
pub fn leg_layout_info() -> LegLayoutInfo {
    LegLayoutInfo {
        leg_knobs_size: core::mem::size_of::<LegKnobs>() as i32,
        floor_sample_size: core::mem::size_of::<FloorSample>() as i32,
        foot_floor_size: core::mem::size_of::<FootFloor>() as i32,
        leg_walk_size: core::mem::size_of::<LegWalk>() as i32,
        leg_frame_size: core::mem::size_of::<LegFrame>() as i32,
        ahead_size: core::mem::size_of::<Ahead>() as i32,
        leg_pose_size: core::mem::size_of::<LegPose>() as i32,
        footing_size: core::mem::size_of::<Footing>() as i32,
        hold_limits_size: core::mem::size_of::<HoldLimits>() as i32,
        leg_state_size: core::mem::size_of::<LegState>() as i32,
        feet_size: core::mem::size_of::<FootPlacementFeet>() as i32,
        frame_walk_off: core::mem::offset_of!(LegFrame, walk) as i32,
        frame_floor_r_off: core::mem::offset_of!(LegFrame, floor_r) as i32,
        pose_yaw_r_off: core::mem::offset_of!(LegPose, yaw_r) as i32,
        state_footing_r_off: core::mem::offset_of!(LegState, footing_r) as i32,
        state_settle_stage_off: core::mem::offset_of!(LegState, settle_stage) as i32,
        state_climb_a_off: core::mem::offset_of!(LegState, climb_a) as i32,
    }
}

#[inline]
pub fn foot_floor_first(ff: &FootFloor) -> FloorSample {
    if ff.count > 0 {
        ff.under[0]
    } else {
        FloorSample::default()
    }
}

/// Verus-verified bounded sample index selector for `FootFloor.Combine`.
/// Returns `None` when no valid hit sample exists within `[0, count.min(SAMPLES))`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    requires
        count >= 0,
    ensures
        res matches Some(idx) ==> idx < SAMPLES && idx < count as usize && hits[idx as int],
))]
pub fn foot_floor_best_hit_index(
    hits: [bool; SAMPLES],
    offs: [f32; SAMPLES],
    count: i32,
    tol: f32,
) -> Option<usize> {
    let n = if count < SAMPLES as i32 {
        count as usize
    } else {
        SAMPLES
    };
    let mut best: Option<usize> = None;
    let mut most: usize = 0;
    let mut i = 0usize;
    #[cfg_attr(verus_keep_ghost, verifier::loop_isolation(false))]
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n <= SAMPLES,
                n <= count as usize,
                best matches Some(b) ==> b < SAMPLES && b < count as usize && hits[b as int],
            ]);
            verus_builtin::decreases(n - i);
        });
        if hits[i] {
            let mut support = 0usize;
            let mut j = 0usize;
            #[cfg_attr(verus_keep_ghost, verifier::loop_isolation(false))]
            while j < n {
                #[cfg(verus_keep_ghost)]
                verus_builtin_macros::verus_proof_expr!({
                    verus_builtin::invariant([
                        j <= n,
                        support <= j,
                        i < n,
                        n <= SAMPLES,
                    ]);
                    verus_builtin::decreases(n - j);
                });
                if hits[j] && abs_f32(offs[j] - offs[i]) <= tol {
                    support += 1;
                }
                j += 1;
            }
            let take = match best {
                None => support > most,
                Some(b) => support > most || (support == most && offs[i] > offs[b]),
            };
            if take {
                best = Some(i);
                most = support;
            }
        }
        i += 1;
    }
    best
}

pub fn foot_floor_combine(ff: &FootFloor, tol: f32) -> FloorSample {
    if ff.count <= 0 {
        return FloorSample::default();
    }
    let hits = [
        ff.under[0].hit != 0,
        ff.under[1].hit != 0,
        ff.under[2].hit != 0,
        ff.under[3].hit != 0,
    ];
    let offs = [
        ff.under[0].off,
        ff.under[1].off,
        ff.under[2].off,
        ff.under[3].off,
    ];
    match foot_floor_best_hit_index(hits, offs, ff.count, tol) {
        Some(idx) => ff.under[idx],
        None => foot_floor_first(ff),
    }
}

#[inline]
pub fn foot_floor_disagree(a: FloorSample, b: FloorSample, tol: f32) -> bool {
    a.hit != b.hit || (a.hit != 0 && abs_f32(a.off - b.off) > tol)
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    ensures
        res == (anim >= 0x18 && anim <= 0x1b),
))]
#[inline]
pub const fn skating_is_shuffle(anim: i32) -> bool {
    anim >= 0x18 && anim <= 0x1b
}

#[inline]
pub fn skating_speed(gap: f32, ms: u32, measured: f32) -> f32 {
    if ms == 0 {
        measured
    } else {
        gap * SKATING_MILLI / (ms as f32)
    }
}

/// Classifies creature rate kind for `WalkUpdateLocation`:
/// `0` = none, `1` = walk (`2, 3, 0x54, 0x55`), `2` = run (`4, 0x56, 0x57`), `3` = sidestep (`0x4e, 0x4f`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    ensures
        res <= 3,
        (anim == 2 || anim == 3 || anim == 0x54 || anim == 0x55) ==> res == 1,
        (anim == 4 || anim == 0x56 || anim == 0x57) ==> res == 2,
        (anim == 0x4e || anim == 0x4f) ==> res == 3,
))]
#[inline]
pub const fn gait_rate_kind(anim: i32) -> u8 {
    match anim {
        2 | 3 | 0x54 | 0x55 => 1,
        4 | 0x56 | 0x57 => 2,
        0x4e | 0x4f => 3,
        _ => 0,
    }
}

#[inline]
pub fn gait_accel(speed: f32, was: f32, ms: u32) -> f32 {
    if ms == 0 {
        0.0
    } else {
        (speed - was) * 1000.0 / (ms as f32)
    }
}

#[inline]
pub fn weight_cue(gait: u8, accel: f32, gait_accel_val: f32, reset: bool, dt: f32) -> f32 {
    if reset || !(dt > 0.0) {
        0.0
    } else {
        let raw = if gait == GAIT_NONE {
            accel
        } else {
            gait_accel_val
        };
        clamp_f32(raw, -WEIGHT_MAX_CUE, WEIGHT_MAX_CUE)
    }
}

#[inline]
pub fn mass_load(accel: f32, lift: f32) -> f32 {
    min_f32(
        DIP_PER_ACCEL * (abs_f32(accel) + max_f32(0.0, lift - LAND_FLOOR)),
        MAX_DIP,
    )
}

#[inline]
pub fn mass_settle(x: f32, v: f32, target: f32, hz: f32, zeta: f32, dt: f32) -> (f32, f32) {
    let y = x - target;
    let (ny, nv) = wobble_cd(y, v, core::f32::consts::TAU * hz, zeta, dt);
    (ny + target, nv)
}

#[inline]
pub fn mass_chest(lean: [f32; 2], v: [f32; 2], target: [f32; 2], dt: f32) -> ([f32; 2], [f32; 2]) {
    let (x0, v0) = mass_settle(lean[0], v[0], target[0], CHEST_HZ, CHEST_ZETA, dt);
    let (x1, v1) = mass_settle(lean[1], v[1], target[1], CHEST_HZ, CHEST_ZETA, dt);
    ([x0, x1], [v0, v1])
}

#[inline]
pub fn mass_advance(s: &mut LegState, cue: f32, rise: f32, scale: f32, dt: f32) -> f32 {
    let a = min_f32(1.0, dt / CLIMB_TIME);
    let climb = s.climb + (rise / dt - s.climb) * a;
    s.climb_a += ((climb - s.climb) / dt - s.climb_a) * a;
    s.climb = climb;
    let (nd, nv) = mass_settle(
        s.dip,
        s.dip_v,
        -scale * mass_load(cue, s.climb_a),
        DIP_HZ,
        DIP_ZETA,
        dt,
    );
    s.dip = nd;
    s.dip_v = nv;
    s.dip
}

pub fn mass_step(
    s: &mut LegState,
    cue: f32,
    rise: f32,
    scale: f32,
    on: bool,
    gated: bool,
    snap: bool,
    dt: f32,
    counters: &mut LegCounters,
) -> f32 {
    if !on || gated || snap {
        s.dip = 0.0;
        s.dip_v = 0.0;
        s.climb = 0.0;
        s.climb_a = 0.0;
        return 0.0;
    }
    if !(dt > 0.0) {
        return s.dip;
    }
    let dip = mass_advance(s, cue, rise, scale, dt);
    if dip < -LOADED_DIP {
        counters.mass_loaded += 1;
    }
    dip
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    ensures
        res == (anim == 0 || anim == 1 || (anim >= 0x50 && anim <= 0x53)
            || anim == 2 || anim == 3 || anim == 4 || anim == 0x4e || anim == 0x4f
            || (anim >= 0x54 && anim <= 0x57)),
))]
#[inline]
pub const fn transition_movement(anim: i32) -> bool {
    anim == 0 || anim == 1 || (anim >= 0x50 && anim <= 0x53) || is_locomotion(anim)
}

pub fn follow_trail(
    x: &mut [f32; 3],
    v: &mut [f32; 3],
    dw: [f32; 3],
    accel: [f32; 3],
    pivot: [f32; 3],
    hang: [f32; 3],
    dt: f32,
) {
    if !(dt > 0.0) || !dt.is_finite() {
        return;
    }
    let l = v3_len(hang);
    let d = v3_scale(hang, 1.0 / l);
    let turn = v3_sub(dw, v3_scale(d, v3_dot(d, dw)));
    let dv_turn = v3_add(turn, v3_scale(v3_cross(d, v3_cross(dw, pivot)), 1.0 / l));
    *v = v3_sub(*v, dv_turn);
    let push = v3_scale(v3_cross(d, accel), -1.0 / l);
    let nf = ceil_f32(dt / WOBBLE_STEP);
    if !(nf >= 1.0) || nf > (WOBBLE_MAX_STEPS as f32) {
        *x = [0.0; 3];
        *v = [0.0; 3];
        return;
    }
    let n = nf as usize;
    let h = dt / (n as f32);
    for _ in 0..n {
        let a = v3_sub(
            v3_sub(push, v3_scale(*x, FOLLOW_OMEGA * FOLLOW_OMEGA)),
            v3_scale(*v, 2.0 * FOLLOW_ZETA * FOLLOW_OMEGA),
        );
        *v = v3_add(*v, v3_scale(a, h));
        *x = v3_add(*x, v3_scale(*v, h));
    }
    let m = v3_len(*x);
    if m <= FOLLOW_MAX_LAG {
        return;
    }
    *x = v3_scale(*x, FOLLOW_MAX_LAG / m);
    let u = v3_scale(*x, 1.0 / FOLLOW_MAX_LAG);
    let outward = max_f32(0.0, v3_dot(*v, u));
    *v = v3_sub(*v, v3_scale(u, outward));
}

pub fn follow_steady(
    q: &mut [f32; 4],
    v: &mut [f32; 3],
    pose: [f32; 4],
    dt: f32,
) -> [f32; 3] {
    let mut lag = quat_log(quat_mul(*q, q_conj(pose)));
    if dt > 0.0 {
        for i in 0..3 {
            let (nx, nv) = smooth_cd(lag[i], v[i], 0.0, dt, FOLLOW_STEADY_TIME);
            lag[i] = nx;
            v[i] = nv;
        }
    }
    let m = v3_len(lag);
    if m > FOLLOW_MAX_STEADY {
        lag = v3_scale(lag, FOLLOW_MAX_STEADY / m);
        let u = v3_scale(lag, 1.0 / FOLLOW_MAX_STEADY);
        let outward = max_f32(0.0, v3_dot(*v, u));
        *v = v3_sub(*v, v3_scale(u, outward));
    }
    *q = q_norm(quat_mul(quat_exp(lag), pose));
    lag
}

#[inline]
pub fn follow_in_world(lag: [f32; 3], fwd_h: [f32; 3], right: [f32; 3]) -> [f32; 4] {
    let r = [
        right[0] * lag[0] + fwd_h[0] * lag[1],
        right[1] * lag[0] + fwd_h[1] * lag[1],
        right[2] * lag[0] + fwd_h[2] * lag[1] + lag[2],
    ];
    quat_exp(r)
}

#[allow(clippy::too_many_arguments)]
pub fn follow_advance(
    spin: [f32; 3],
    accel: [f32; 3],
    live: bool,
    reset: bool,
    dt: f32,
    torso_spin: &mut [f32; 3],
    arm_r: &mut [f32; 3],
    arm_rv: &mut [f32; 3],
    arm_l: &mut [f32; 3],
    arm_lv: &mut [f32; 3],
    follow_w: &mut f32,
    follow_wv: &mut f32,
) {
    if reset {
        *torso_spin = spin;
        *arm_r = [0.0; 3];
        *arm_rv = [0.0; 3];
        *arm_l = [0.0; 3];
        *arm_lv = [0.0; 3];
        *follow_w = if live { 1.0 } else { 0.0 };
        *follow_wv = 0.0;
        return;
    }
    let mut dw = v3_sub(spin, *torso_spin);
    *torso_spin = spin;
    let (nw, nwv) = smooth_cd(*follow_w, *follow_wv, if live { 1.0 } else { 0.0 }, dt, FOLLOW_FADE_TIME);
    *follow_w = nw;
    *follow_wv = nwv;
    let eff_accel = if live {
        accel
    } else {
        dw = [0.0; 3];
        [0.0; 3]
    };
    follow_trail(arm_r, arm_rv, dw, eff_accel, FOLLOW_SHOULDER_R, FOLLOW_ARM_HANG, dt);
    follow_trail(arm_l, arm_lv, dw, eff_accel, FOLLOW_SHOULDER_L, FOLLOW_ARM_HANG, dt);
}

#[inline]
pub fn foot_swing_target(under: f32, land: f32, u: f32) -> f32 {
    let uc = clamp_f32(u, 0.0, 1.0);
    if land >= under {
        let inv = 1.0 - uc;
        under + (land - under) * (1.0 - inv * inv)
    } else {
        let w = clamp_f32(2.0 * uc - 1.0, 0.0, 1.0);
        under + (land - under) * w * w * (3.0 - 2.0 * w)
    }
}

#[inline]
pub fn foot_weight(grade: &mut f32, moving: &mut f32, moved: [f32; 3], dt: f32, scale: f32) -> f32 {
    if !(dt > 0.0) {
        return 1.0;
    }
    let run = sqrt_f32(moved[0] * moved[0] + moved[1] * moved[1]);
    if run >= FP_MOVE_SPEED * scale * dt {
        *moving = FP_MOVE_HOLD;
        *grade += (abs_f32(moved[2]) / run - *grade) * min_f32(1.0, dt / FP_GRADE_TIME);
    } else {
        *moving -= dt;
    }
    if *moving > 0.0 && *grade > FP_STAIR_GRADE {
        FP_STAIR_WEIGHT
    } else {
        1.0
    }
}

#[inline]
pub fn foot_tilt(fwd: [f32; 3], right: [f32; 3], f: f32, s: f32) -> [f32; 4] {
    if abs_f32(f) + abs_f32(s) < 1e-5 {
        QUAT_ID_XYZW
    } else {
        let target = [
            -f * fwd[0] - s * right[0],
            -f * fwd[1] - s * right[1],
            1.0 - f * fwd[2] - s * right[2],
        ];
        arc_quat([0.0, 0.0, 1.0], target)
    }
}

pub fn foot_ease(
    s: &mut LegState,
    f: &LegFrame,
    p: &LegPose,
    counters: &mut LegCounters,
) -> FootPlacementFeet {
    let (_, tr, _, tl) = legs_targets(f, p);
    let weight = if p.landing != 0 { 1.0 } else { f.weight };
    let (mut tfr, mut tsr, mut tfl, mut tsl) = (s.fr, s.sr, s.fl, s.sl);
    if legs_tilting(f) {
        if f.floor_r.new_f != 0 {
            tfr = f.floor_r.slope_f;
        }
        if f.floor_r.new_s != 0 {
            tsr = f.floor_r.slope_s;
        }
        if f.floor_l.new_f != 0 {
            tfl = f.floor_l.slope_f;
        }
        if f.floor_l.new_s != 0 {
            tsl = f.floor_l.slope_s;
        }
    } else {
        tfr = 0.0;
        tsr = 0.0;
        tfl = 0.0;
        tsl = 0.0;
    }
    if weight < 1.0 {
        counters.stairs += 1;
    }
    let dt = f.dt;
    if f.snap != 0 {
        s.w = weight;
        s.vw = 0.0;
        s.off_r = tr;
        s.off_l = tl;
        s.fr = tfr;
        s.sr = tsr;
        s.fl = tfl;
        s.sl = tsl;
        s.vel_r = 0.0;
        s.vel_l = 0.0;
        s.vfr = 0.0;
        s.vsr = 0.0;
        s.vfl = 0.0;
        s.vsl = 0.0;
    } else {
        if legs_placing(f) {
            s.off_r -= f.rise;
            s.off_l -= f.rise;
        }
        (s.off_r, s.vel_r) = smooth_cd(
            s.off_r,
            s.vel_r,
            tr,
            dt,
            if p.ahead_r.swing != 0 {
                FP_SWING_TIME
            } else {
                FP_SMOOTH_TIME
            },
        );
        (s.off_l, s.vel_l) = smooth_cd(
            s.off_l,
            s.vel_l,
            tl,
            dt,
            if p.ahead_l.swing != 0 {
                FP_SWING_TIME
            } else {
                FP_SMOOTH_TIME
            },
        );
        (s.fr, s.vfr) = smooth_cd(s.fr, s.vfr, tfr, dt, FP_SMOOTH_TIME);
        (s.sr, s.vsr) = smooth_cd(s.sr, s.vsr, tsr, dt, FP_SMOOTH_TIME);
        (s.fl, s.vfl) = smooth_cd(s.fl, s.vfl, tfl, dt, FP_SMOOTH_TIME);
        (s.sl, s.vsl) = smooth_cd(s.sl, s.vsl, tsl, dt, FP_SMOOTH_TIME);
        (s.w, s.vw) = smooth_cd(s.w, s.vw, weight, dt, FP_FADE_TIME);
    }
    let w = clamp_f32(s.w, 0.0, 1.0);
    FootPlacementFeet {
        off_r: s.off_r * w,
        off_l: s.off_l * w,
        tilt_r: foot_tilt(p.leg_fwd_h, p.leg_right, s.fr * w, s.sr * w),
        tilt_l: foot_tilt(p.leg_fwd_h, p.leg_right, s.fl * w, s.sl * w),
    }
}

#[inline]
pub fn stride_locked_time(
    own: f32,
    own_length: f32,
    body: f32,
    body_length: f32,
    lead: f32,
    looping: bool,
) -> f32 {
    if abs_f32(own_length - body_length) > SAME_LENGTH {
        return own;
    }
    let t = body - lead;
    if t < 0.0 && body_length > 0.0 && looping {
        t + body_length
    } else {
        max_f32(t, 0.0)
    }
}

#[inline]
fn wrap01(p: f32) -> f32 {
    p - floor_f32(p)
}

#[inline]
pub fn stride_ratio(paced: bool, speed: f32, clip_speed: f32, rate: f32) -> f32 {
    let played = abs_f32(rate);
    if paced && played > 1e-4 {
        clamp_f32(speed / clip_speed / played, WARP_MIN, WARP_MAX)
    } else {
        1.0
    }
}

#[inline]
pub fn stride_begun(time: f32, rate: f32, length: f32) -> bool {
    if rate < 0.0 {
        time >= (1.0 - FRESH) * length
    } else {
        time <= FRESH * length
    }
}

#[inline]
pub fn stride_played(on: bool, u: f32, back: bool) -> f32 {
    if on || !back { u } else { 1.0 - u }
}

#[inline]
pub fn stride_start(right_in_front: bool, down_r: f32, down_l: f32) -> f32 {
    wrap01((if right_in_front { down_r } else { down_l }) + JUST_AFTER)
}

#[inline]
pub fn stride_start_back(right_in_front: bool, up_r: f32, up_l: f32) -> f32 {
    wrap01((if right_in_front { up_r } else { up_l }) - JUST_AFTER)
}

/// The phase a walk that has just begun is taken up at, or none to leave it where it is. A body already `walking` takes
/// it up where its feet are, `r` and `l` (model frame), with the `planted` ones on the ground: a sidestep turned back
/// halfway carries on from there. One that stood starts as the foot in front has just landed.
pub fn stride_seed(
    clip: &GaitClipData,
    walking: bool,
    rate: f32,
    r: [f32; 3],
    l: [f32; 3],
    planted: [bool; 2],
) -> Option<f32> {
    if walking {
        return Some(clip.nearest_phase(r, l, planted));
    }
    let ahead = (r[0] - l[0]) * clip.dir[0] + (r[1] - l[1]) * clip.dir[1];
    if rate < 0.0 {
        (clip.up_r >= 0.0 && clip.up_l >= 0.0).then(|| stride_start_back(ahead <= 0.0, clip.up_r, clip.up_l))
    } else {
        (clip.down_r >= 0.0 && clip.down_l >= 0.0).then(|| stride_start(ahead >= 0.0, clip.down_r, clip.down_l))
    }
}

#[inline]
pub fn stride_seconds_to(phase: f32, down: f32, length: f32, rate: f32) -> f32 {
    wrap01(down - phase) * length / rate
}

#[inline]
pub fn stride_pace(k: f32) -> (f32, f32) {
    if !(k > 0.0) {
        return (1.0, 1.0);
    }
    let rate = clamp_f32(sqrt_f32(k), RATE_MIN, RATE_MAX);
    let stride = clamp_f32(k / rate, STRIDE_MIN, STRIDE_MAX);
    (k / stride, stride)
}

#[inline]
pub fn stride_rate_share(k: f32, engine: f32) -> f32 {
    max_f32(stride_pace(k).0 / engine, HELD_BACK)
}

#[inline]
pub fn stride_warp_ankle(a: [f32; 3], hip: [f32; 3], dir: [f32; 3], floor: f32, stride: f32, w: f32) -> [f32; 3] {
    let along = (a[0] - hip[0]) * dir[0] + (a[1] - hip[1]) * dir[1];
    let rx = dir[0] * (along * (stride - 1.0));
    let ry = dir[1] * (along * (stride - 1.0));
    let lift = (a[2] - floor) * (sqrt_f32(stride) - 1.0);
    [a[0] + w * rx, a[1] + w * ry, a[2] + w * lift]
}

#[inline]
pub fn stride_rebase(f: &mut Footing, u: f32) {
    if f.stage != FOOTING_SWING {
        return;
    }
    f.off0 = f.off;
    f.yaw0 = f.yaw;
    f.u0 = u;
    f.aim_u = u;
    f.late = if u >= SWING_END { 1 } else { 0 };
}

fn stride_limits(hip: [f32; 3], stretch: f32, leg: f32, scale: f32) -> HoldLimits {
    HoldLimits {
        hip,
        reach: max_f32(REACH * leg, stretch),
        cap: MAX_DROP * leg,
        sink: HOLD_SINK * leg,
        hold: HOLD_SHARE * leg,
        lift: STEP_LIFT * scale,
    }
}

fn stride_predict(
    on: bool,
    u: f32,
    down: f32,
    phase: f32,
    length: f32,
    rate: f32,
    at: [f32; 3],
    vel: [f32; 3],
) -> Ahead {
    if !(down >= 0.0) || on {
        return Ahead::default();
    }
    let dt = stride_seconds_to(phase, down, length, rate);
    let p = v3_add(at, v3_scale(vel, dt));
    Ahead {
        swing: 1,
        at: [p[0], p[1]],
        u,
    }
}

fn stride_plant(
    f: &mut Footing,
    on: bool,
    u: f32,
    p: [f32; 3],
    aim: [f32; 3],
    heading: f32,
    r: &HoldLimits,
    timed: bool,
    dt: f32,
    counters: &mut LegCounters,
) -> ([f32; 3], f32, bool) {
    if !timed {
        return (v3_add(f.off, aim), f.yaw, false);
    }
    let was = f.stage != FOOTING_SWING;
    let (off, yaw, down, let_go) = legs_hold(f, on, u, p, heading, r, dt, aim);
    if on {
        counters.planted += 1;
    }
    if let_go {
        counters.released += 1;
    }
    if was && !on {
        let len = sqrt_f32(f.off0[0] * f.off0[0] + f.off0[1] * f.off0[1] + f.off0[2] * f.off0[2]);
        counters.leftover = max_f32(counters.leftover, len);
    }
    (off, yaw, down)
}

pub fn stride_warp_step(
    s: &mut LegState,
    f: &LegFrame,
    p: &mut LegPose,
    counters: &mut LegCounters,
) -> ([f32; 3], [f32; 3]) {
    let mut d_r = [0.0f32; 3];
    let mut d_l = [0.0f32; 3];
    p.rate_next = 1.0;
    p.touchdown = 0;
    p.unvoiced = 0;
    p.landing = 0;
    let k = &f.walk;
    let off = f.gated != 0 || f.snap != 0;
    if off || f.knobs.stride == 0 || s.settle_stage != SETTLE_NONE || k.present == 0 {
        p.ahead_r = Ahead::default();
        p.ahead_l = Ahead::default();
        s.footing_r = Footing::default();
        s.footing_l = Footing::default();
        s.planting = 0;
        return (d_r, d_l);
    }
    let scale = f.scale;
    let speed = f.ground / scale;
    let weight = k.weight;
    let stride = k.strides / weight;
    let weight = min_f32(weight, 1.0);
    let back = k.rate < -1e-4;
    let mut dir = if v3_len_sq(k.dir) > 1e-8 {
        v3_scale(k.dir, 1.0 / v3_len(k.dir))
    } else {
        k.lead_dir
    };
    if back {
        dir = [-dir[0], -dir[1], -dir[2]];
    }
    let u_r = stride_played(k.contact_r != 0, k.swing_r, back);
    let u_l = stride_played(k.contact_l != 0, k.swing_l, back);
    let engine = abs_f32(k.engine_rate);
    if f.paced != 0 && engine > 1e-4 {
        p.rate_next = stride_rate_share(speed / k.speed, engine);
    }
    let phase = k.phase;
    if k.changed != 0 {
        stride_rebase(&mut s.footing_r, u_r);
        stride_rebase(&mut s.footing_l, u_l);
        s.footing_r.aired = 0;
        s.footing_l.aired = 0;
    }
    let ra = f.r_ankle;
    let la = f.l_ankle;
    let rt = f.r_thigh;
    let lt = f.l_thigh;
    let origin = f.origin;
    let legs = p.legs;
    let to_model = q_conj(legs);
    let mr = v3_scale(quat_transform(to_model, v3_sub(ra, origin)), 1.0 / scale);
    let ml = v3_scale(quat_transform(to_model, v3_sub(la, origin)), 1.0 / scale);
    let hip = v3_scale(
        v3_add(
            quat_transform(to_model, v3_sub(rt, origin)),
            quat_transform(to_model, v3_sub(lt, origin)),
        ),
        0.5 / scale,
    );
    d_r = v3_scale(
        quat_transform(
            legs,
            v3_sub(stride_warp_ankle(mr, hip, dir, k.floor_r, stride, weight), mr),
        ),
        scale,
    );
    d_l = v3_scale(
        quat_transform(
            legs,
            v3_sub(stride_warp_ankle(ml, hip, dir, k.floor_l, stride, weight), ml),
        ),
        scale,
    );
    let leg = k.leg_length * scale;
    let mut down_r = false;
    let mut down_l = false;
    if weight >= BLENDED {
        s.planting = 1;
    }
    if s.planting != 0 {
        let timed = k.cyclic != 0 || phase < 1.0;
        let heading = atan2_f32(p.leg_fwd_h[1], p.leg_fwd_h[0]);
        let line = quat_transform(legs, dir);
        let ra_w = v3_add(ra, d_r);
        let la_w = v3_add(la, d_l);
        let aim_r = if s.footing_r.stage == FOOTING_SWING {
            legs_aim(&mut s.footing_r, ra_w, origin, f.vel, line, u_r, scale)
        } else {
            [0.0; 3]
        };
        let aim_l = if s.footing_l.stage == FOOTING_SWING {
            legs_aim(&mut s.footing_l, la_w, origin, f.vel, line, u_l, scale)
        } else {
            [0.0; 3]
        };
        let r_lim = stride_limits(rt, legs_stretch(f, p, true), leg, scale);
        let l_lim = stride_limits(lt, legs_stretch(f, p, false), leg, scale);
        let (pr, yr, dr) = stride_plant(
            &mut s.footing_r,
            k.contact_r != 0,
            u_r,
            ra_w,
            aim_r,
            heading,
            &r_lim,
            timed,
            f.dt,
            counters,
        );
        let (pl, yl, dl) = stride_plant(
            &mut s.footing_l,
            k.contact_l != 0,
            u_l,
            la_w,
            aim_l,
            heading,
            &l_lim,
            timed,
            f.dt,
            counters,
        );
        d_r = v3_add(d_r, pr);
        d_l = v3_add(d_l, pl);
        p.yaw_r = yr;
        p.yaw_l = yl;
        down_r = dr;
        down_l = dl;
    }
    p.unvoiced = u8::from(k.authored == 0);
    p.touchdown = u8::from(down_r || down_l);
    let landing = f.paced != 0 && k.cyclic != 0 && k.rate > 1e-4;
    p.landing = u8::from(landing);
    if landing {
        let vel = v3_scale(quat_transform(legs, dir), f.ground);
        let lr = v3_add(
            v3_scale(
                quat_transform(
                    legs,
                    stride_warp_ankle(k.land_r, hip, dir, k.floor_r, stride, weight),
                ),
                scale,
            ),
            origin,
        );
        let ll = v3_add(
            v3_scale(
                quat_transform(
                    legs,
                    stride_warp_ankle(k.land_l, hip, dir, k.floor_l, stride, weight),
                ),
                scale,
            ),
            origin,
        );
        p.ahead_r = stride_predict(k.contact_r != 0, k.swing_r, k.down_r, phase, k.length, k.rate, lr, vel);
        p.ahead_l = stride_predict(k.contact_l != 0, k.swing_l, k.down_l, phase, k.length, k.rate, ll, vel);
    } else {
        p.ahead_r = Ahead::default();
        p.ahead_l = Ahead::default();
    }
    counters.warped += 1;
    (d_r, d_l)
}

#[inline]
pub fn settle_wants(s: &LegState, loco: bool, standing: bool, yaw_rate: f32) -> bool {
    s.settle_stage != SETTLE_NONE
        || (s.settle_loco != 0 && !loco)
        || (standing && abs_f32(yaw_rate) > SETTLE_TURN_RATE)
}

#[inline]
pub fn settle_fade(blend: f32, blend_time: f32, is_null: bool) -> f32 {
    if is_null || !(blend_time > 0.0) {
        0.0
    } else {
        max_f32(0.0, (1.0 - blend) * blend_time)
    }
}

#[inline]
fn settle_ease(u: f32) -> f32 {
    if u <= 0.0 {
        0.0
    } else if u >= 1.0 {
        1.0
    } else {
        u * u * (3.0 - 2.0 * u)
    }
}

#[inline]
fn flat(v: [f32; 3]) -> [f32; 3] {
    [v[0], v[1], 0.0]
}

#[inline]
pub fn settle_arc(from: [f32; 3], ankle: [f32; 3], u: f32, lift: f32) -> [f32; 3] {
    let d = v3_scale(v3_sub(from, ankle), 1.0 - settle_ease(u));
    [
        d[0],
        d[1],
        d[2] + lift * sin_f32(core::f32::consts::PI * clamp_f32(u, 0.0, 1.0)),
    ]
}

#[inline]
fn settle_lift_of(from: [f32; 3], to: [f32; 3], scale: f32) -> f32 {
    let dx = from[0] - to[0];
    let dy = from[1] - to[1];
    let d = sqrt_f32(dx * dx + dy * dy);
    scale * min_f32(SETTLE_MAX_LIFT, SETTLE_LIFT * d / (SETTLE_LIFT_FULL * scale))
}

/// Verus-verified stage/turn values written on settle stop.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    ensures
        res.0 == SETTLE_NONE && res.0 <= SETTLE_EASING && res.1 == 0,
))]
#[inline]
pub const fn settle_stop_state() -> (u8, u8) {
    (SETTLE_NONE, 0)
}

/// Verus-verified stage transition when a settle step lands.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    ensures
        res <= SETTLE_EASING,
        (is_turn && spin) ==> res == SETTLE_WAITING,
        (!(is_turn && spin) && stage == SETTLE_SECOND) ==> res == SETTLE_EASING,
        (!(is_turn && spin) && stage != SETTLE_SECOND && over_adjust) ==> res == SETTLE_SECOND,
        (!(is_turn && spin) && stage != SETTLE_SECOND && !over_adjust) ==> res == SETTLE_EASING,
))]
#[inline]
pub const fn settle_next_stage(stage: u8, is_turn: bool, spin: bool, over_adjust: bool) -> u8 {
    if is_turn && spin {
        SETTLE_WAITING
    } else if stage == SETTLE_SECOND {
        SETTLE_EASING
    } else if over_adjust {
        SETTLE_SECOND
    } else {
        SETTLE_EASING
    }
}

#[inline]
pub fn settle_stop(s: &mut LegState) {
    let (st, turn) = settle_stop_state();
    s.settle_stage = st;
    s.settle_turn = turn;
    s.settle_t = 0.0;
    s.settle_off = [0.0; 2];
    s.settle_off_v = [0.0; 2];
    s.settle_off_o = [0.0; 2];
    s.settle_off_ov = [0.0; 2];
}

fn settle_start(s: &mut LegState) {
    s.settle_stage = SETTLE_WAITING;
    s.settle_t = 0.0;
    s.settle_lift = 0.0;
    s.settle_off = [0.0; 2];
    s.settle_off_v = [0.0; 2];
    s.settle_off_o = [0.0; 2];
    s.settle_off_ov = [0.0; 2];
    s.settle_folded = 0;
}

fn settle_begin(
    s: &mut LegState,
    drawn_r: [f32; 3],
    drawn_l: [f32; 3],
    stance_r: [f32; 3],
    stance_l: [f32; 3],
    scale: f32,
) {
    let off_r = v3_len(flat(v3_sub(drawn_r, stance_r)));
    let off_l = v3_len(flat(v3_sub(drawn_l, stance_l)));
    let right = off_r >= off_l;
    let gap = max_f32(off_r, off_l) / scale;
    s.settle_right = u8::from(right);
    s.settle_from = if right { drawn_r } else { drawn_l };
    s.settle_hold = if right { drawn_l } else { drawn_r };
    // the first step leaves with the stop, under the engine's fade: waiting the fade out left the legs in the walk's
    // stride while the body already stood (#335)
    s.settle_now = 1;
    s.settle_step = if gap > SETTLE_CATCH_GAP { SETTLE_CATCH_TIME } else { SETTLE_STEP_UP_TIME };
    s.settle_turn = 0;
    settle_start(s);
}

fn settle_turn(s: &mut LegState, drawn_r: [f32; 3], drawn_l: [f32; 3], left: bool) {
    s.settle_right = u8::from(!left);
    s.settle_from = if left { drawn_l } else { drawn_r };
    s.settle_hold = if left { drawn_r } else { drawn_l };
    s.settle_now = 0;
    s.settle_step = SETTLE_TURN_STEP_TIME;
    s.settle_turn = 1;
    settle_start(s);
}

fn settle_advance(
    s: &mut LegState,
    landed: [f32; 3],
    stance: [f32; 3],
    scale: f32,
    counters: &mut LegCounters,
) {
    if s.settle_turn != 0 && s.settle_spin != 0 {
        s.settle_from = s.settle_hold;
        s.settle_hold = landed;
        s.settle_right = u8::from(s.settle_right == 0);
        s.settle_stage = settle_next_stage(s.settle_stage, true, true, false);
        s.settle_t = 0.0;
        s.settle_lift = 0.0;
        return;
    }
    if s.settle_stage == SETTLE_SECOND {
        s.settle_stage = settle_next_stage(s.settle_stage, false, false, false);
        return;
    }
    let flat_v = [s.settle_hold[0] - stance[0], s.settle_hold[1] - stance[1]];
    s.settle_right = u8::from(s.settle_right == 0);
    let over = sqrt_f32(flat_v[0] * flat_v[0] + flat_v[1] * flat_v[1]) > SETTLE_ADJUST * scale;
    s.settle_stage = settle_next_stage(s.settle_stage, false, false, over);
    if over {
        s.settle_from = [s.settle_hold[0], s.settle_hold[1], stance[2]];
        s.settle_lift = 0.0;
        s.settle_t = 0.0;
        counters.settle_steps += 1;
    } else {
        s.settle_off = flat_v;
        s.settle_off_v = [0.0; 2];
    }
}

fn settle_pose(
    s: &mut LegState,
    r_ankle: [f32; 3],
    l_ankle: [f32; 3],
    r_stance: [f32; 3],
    l_stance: [f32; 3],
    fade: f32,
    scale: f32,
    dt: f32,
    counters: &mut LegCounters,
) -> ([f32; 3], [f32; 3]) {
    let right = s.settle_right != 0;
    let acting = if right { r_ankle } else { l_ankle };
    let other = if right { l_ankle } else { r_ankle };
    let to = flat(v3_sub(if right { r_stance } else { l_stance }, acting));
    let to_other = flat(v3_sub(if right { l_stance } else { r_stance }, other));
    let step: [f32; 3];
    let hold: [f32; 3];
    match s.settle_stage {
        SETTLE_WAITING => {
            s.settle_t += dt;
            let cur_step = flat(v3_sub(s.settle_from, acting));
            let cur_hold = flat(v3_sub(s.settle_hold, other));
            let go = if s.settle_turn != 0 {
                s.settle_t >= SETTLE_TURN_WAIT
                    || v3_len(cur_step) > SETTLE_TURN_SLACK * scale
                    || v3_len(cur_hold) > SETTLE_TURN_SLACK * scale
            } else {
                s.settle_now != 0
            };
            if dt > 0.0 && go {
                s.settle_from = v3_add(acting, cur_step);
                s.settle_stage = SETTLE_FIRST;
                s.settle_t = 0.0;
                counters.settle_steps += 1;
            }
            step = cur_step;
            hold = cur_hold;
        }
        SETTLE_FIRST | SETTLE_SECOND => {
            s.settle_t += dt;
            let u = min_f32(1.0, s.settle_t / s.settle_step);
            let target = v3_add(acting, to);
            s.settle_lift = max_f32(s.settle_lift, settle_lift_of(s.settle_from, target, scale));
            step = v3_add(settle_arc(s.settle_from, target, u, s.settle_lift), to);
            hold = if s.settle_stage == SETTLE_FIRST {
                flat(v3_sub(s.settle_hold, other))
            } else {
                to_other
            };
            if u >= 1.0 && dt > 0.0 {
                settle_advance(s, target, v3_add(other, to_other), scale, counters);
            }
        }
        _ => {
            if fade <= 0.0 && s.settle_folded == 0 {
                s.settle_off[0] += to[0];
                s.settle_off[1] += to[1];
                s.settle_off_o = [to_other[0], to_other[1]];
                s.settle_folded = 1;
            }
            (s.settle_off, s.settle_off_v) =
                smooth_cd_vec2(s.settle_off, s.settle_off_v, [0.0, 0.0], dt, SETTLE_EASE_TIME);
            if s.settle_folded != 0 {
                (s.settle_off_o, s.settle_off_ov) = smooth_cd_vec2(
                    s.settle_off_o,
                    s.settle_off_ov,
                    [0.0, 0.0],
                    dt,
                    SETTLE_EASE_TIME,
                );
            }
            let off = [s.settle_off[0], s.settle_off[1], 0.0];
            let off_o = [s.settle_off_o[0], s.settle_off_o[1], 0.0];
            step = if s.settle_folded != 0 {
                off
            } else {
                v3_add(to, off)
            };
            hold = if s.settle_folded != 0 {
                off_o
            } else {
                to_other
            };
            let done = SETTLE_DONE * SETTLE_DONE * scale * scale;
            let len_sq = s.settle_off[0] * s.settle_off[0] + s.settle_off[1] * s.settle_off[1];
            let len_o_sq =
                s.settle_off_o[0] * s.settle_off_o[0] + s.settle_off_o[1] * s.settle_off_o[1];
            if s.settle_folded != 0 && len_sq < done && len_o_sq < done {
                s.settle_off = [0.0; 2];
                s.settle_off_o = [0.0; 2];
                s.settle_stage = SETTLE_NONE;
            }
        }
    }
    if right { (step, hold) } else { (hold, step) }
}

fn settle_handed(f: &mut Footing, off: [f32; 3], yaw: f32) {
    *f = Footing {
        off,
        yaw,
        ..Footing::default()
    };
}

fn settle_hand(
    s: &mut LegState,
    r_ankle: [f32; 3],
    l_ankle: [f32; 3],
    r_stance: [f32; 3],
    l_stance: [f32; 3],
    fade: f32,
    scale: f32,
    counters: &mut LegCounters,
) -> ([f32; 3], [f32; 3]) {
    let (mut dr, mut dl) = settle_pose(
        s,
        r_ankle,
        l_ankle,
        r_stance,
        l_stance,
        fade,
        scale,
        0.0,
        counters,
    );
    s.settle_turn = 0;
    settle_handed(&mut s.footing_r, [dr[0], dr[1], 0.0], s.yaw_r);
    settle_handed(&mut s.footing_l, [dl[0], dl[1], 0.0], s.yaw_l);
    s.left_r[2] += dr[2];
    s.left_l[2] += dl[2];
    dr[2] = 0.0;
    dl[2] = 0.0;
    s.planting = 1;
    s.settle_stage = SETTLE_NONE;
    s.settle_t = 0.0;
    s.settle_off = [0.0; 2];
    s.settle_off_v = [0.0; 2];
    s.settle_off_o = [0.0; 2];
    s.settle_off_ov = [0.0; 2];
    (dr, dl)
}

#[allow(clippy::too_many_arguments)]
pub fn settle_feet(
    s: &mut LegState,
    on: bool,
    loco: bool,
    r_ankle: [f32; 3],
    l_ankle: [f32; 3],
    r_stance: [f32; 3],
    l_stance: [f32; 3],
    fade: f32,
    standing: bool,
    yaw_rate: f32,
    scale: f32,
    dt: f32,
    counters: &mut LegCounters,
) -> ([f32; 3], [f32; 3]) {
    let was_loco = s.settle_loco != 0;
    s.settle_loco = u8::from(loco);
    s.settle_spin = u8::from(standing && abs_f32(yaw_rate) > SETTLE_TURN_RATE);
    if s.settle_stage == SETTLE_NONE {
        if !on || loco {
            return ([0.0; 3], [0.0; 3]);
        }
        if was_loco {
            settle_begin(s, r_ankle, l_ankle, r_stance, l_stance, scale);
        } else if s.settle_spin != 0 {
            settle_turn(s, r_ankle, l_ankle, yaw_rate > 0.0);
        } else {
            return ([0.0; 3], [0.0; 3]);
        }
    } else if !on || loco {
        return settle_hand(
            s,
            r_ankle,
            l_ankle,
            r_stance,
            l_stance,
            fade,
            scale,
            counters,
        );
    }
    settle_pose(
        s, r_ankle, l_ankle, r_stance, l_stance, fade, scale, dt, counters,
    )
}

pub fn diagonal_step(s: &mut LegState, f: &LegFrame) -> bool {
    let fwd_h = f.fwd_h;
    let right = f.right;
    let anim = f.anim;
    let target = if f.knobs.diagonal != 0 && f.hips != 0 {
        diagonal_target(
            anim,
            f.swapped != 0,
            f.vel[0] * fwd_h[0] + f.vel[1] * fwd_h[1],
            f.vel[0] * right[0] + f.vel[1] * right[1],
        )
    } else {
        0.0
    };
    let heading = atan2_f32(fwd_h[1], fwd_h[0]);
    let step = if f.tracked != 0 && f.snap == 0 {
        ieee_remainder_f32(heading - s.heading, core::f32::consts::TAU)
    } else {
        0.0
    };
    let moving = is_locomotion(anim);
    if f.knobs.pivot != 0 && f.hips != 0 && step != 0.0 && transition_movement(anim) {
        s.turn = diagonal_lag(s.turn, step - diagonal_walked(step, moving, f.dt));
    }
    s.heading = heading;
    let st = if s.turn_step > 0.0 {
        s.turn_step
    } else {
        DIAGONAL_FALLBACK_STEP
    };
    (s.turn, s.turn_v) = diagonal_ease(s.turn, s.turn_v, target, f.snap != 0, f.dt, st);
    abs_f32(s.turn) > DIAGONAL_MIN_TURN
}

#[inline]
pub fn legs_axes(adj: [f32; 4]) -> ([f32; 3], [f32; 3], [f32; 3]) {
    let fwd = quat_transform(adj, [0.0, 1.0, 0.0]);
    let h2 = fwd[0] * fwd[0] + fwd[1] * fwd[1];
    let fwd_h = if h2 > 1e-8 {
        let inv = 1.0 / sqrt_f32(h2);
        [fwd[0] * inv, fwd[1] * inv, 0.0]
    } else {
        [0.0, 1.0, 0.0]
    };
    let right = [fwd_h[1], -fwd_h[0], 0.0];
    (fwd, fwd_h, right)
}

#[inline]
pub fn legs_placing(f: &LegFrame) -> bool {
    f.knobs.foot_ik != 0 && f.gated == 0
}

#[inline]
pub fn legs_tilting(f: &LegFrame) -> bool {
    legs_placing(f) && f.knobs.max_slope > 1e-4
}

pub fn legs_targets(f: &LegFrame, p: &LegPose) -> (bool, f32, bool, f32) {
    if !legs_placing(f) {
        return (false, 0.0, false, 0.0);
    }
    let tol = FOOT_AGREE * f.scale;
    let r = foot_floor_combine(&f.floor_r, tol);
    let l = foot_floor_combine(&f.floor_l, tol);
    let hr = r.hit != 0;
    let hl = l.hit != 0;
    let mut tr = if hr { r.off } else { 0.0 };
    let mut tl = if hl { l.off } else { 0.0 };
    if !hr && hl {
        tr = tl;
    } else if hr && !hl {
        tl = tr;
    }
    if p.ahead_r.swing != 0 && f.floor_r.land.hit != 0 {
        tr = foot_swing_target(tr, f.floor_r.land.off, p.ahead_r.u);
    }
    if p.ahead_l.swing != 0 && f.floor_l.land.hit != 0 {
        tl = foot_swing_target(tl, f.floor_l.land.off, p.ahead_l.u);
    }
    (hr, tr, hl, tl)
}

#[inline]
pub fn legs_spread(floor: f32, lift: f32, off_r: &mut f32, off_l: &mut f32) {
    let down = 0.5 * lift;
    let up = lift - clamp_f32(floor - min_f32(*off_r, *off_l), 0.0, down);
    *off_r = floor + clamp_f32(*off_r - floor, -down, up);
    *off_l = floor + clamp_f32(*off_l - floor, -down, up);
}

#[inline]
pub fn legs_gap(unseen: f32, moved: f32, turned: f32, scale: f32) -> bool {
    unseen > GAP_TIME && (moved > GAP_MOVE * scale || abs_f32(turned) > GAP_TURN)
}

#[inline]
pub fn legs_need(d: [f32; 3], reach: f32, cap: f32) -> f32 {
    let h2 = d[0] * d[0] + d[1] * d[1];
    if h2 >= reach * reach {
        return cap;
    }
    let drop = clamp_f32(-d[2] - sqrt_f32(reach * reach - h2), 0.0, cap);
    if drop > FP_MIN_LIFT { drop } else { 0.0 }
}

#[inline]
pub fn legs_stretch(f: &LegFrame, p: &LegPose, right: bool) -> f32 {
    let thigh = if right { f.r_thigh } else { f.l_thigh };
    let now = v3_dist(if right { f.r_ankle } else { f.l_ankle }, thigh);
    if f.walk.present == 0 {
        return now;
    }
    let hip = v3_scale(
        quat_transform(q_conj(p.legs), v3_sub(thigh, f.origin)),
        1.0 / f.scale,
    );
    let land = if right { f.walk.land_r } else { f.walk.land_l };
    max_f32(now, v3_dist(land, hip) * f.scale)
}

fn legs_ground(s: &mut LegState, f: &LegFrame, p: &LegPose, off_r: f32, off_l: f32) -> f32 {
    let low = min_f32(off_r, off_l);
    if f.snap != 0 || f.gated != 0 {
        s.floor = low;
        s.floor_v = 0.0;
        return low;
    }
    if !(f.dt > 0.0) {
        return s.floor;
    }
    let mut target = low;
    let mut time = STAND_FLOOR_TIME;
    if p.landing != 0 {
        let r = p.ahead_r.swing == 0;
        let l = p.ahead_l.swing == 0;
        target = if r && l {
            low
        } else if r {
            off_r
        } else if l {
            off_l
        } else {
            s.floor
        };
        time = s.turn_step;
    }
    (s.floor, s.floor_v) = smooth_cd(s.floor, s.floor_v, target, f.dt, time);
    s.floor
}

pub fn legs_pelvis(s: &mut LegState, f: &LegFrame, p: &LegPose, up_r: f32, up_l: f32) -> f32 {
    if f.gated != 0 || f.snap != 0 {
        s.drop = 0.0;
        s.drop_v = 0.0;
        return 0.0;
    }
    if !(f.dt > 0.0) {
        return if s.drop > FP_MIN_LIFT { s.drop } else { 0.0 };
    }
    if f.walk.present != 0 {
        s.leg_len = f.walk.leg_length * f.scale;
    }
    let (mut ur, mut ul) = (up_r, up_l);
    if p.landing != 0 {
        ur = max_f32(ur, 0.0);
        ul = max_f32(ul, 0.0);
    }
    let anim_r = v3_sub(f.r_ankle, f.r_thigh);
    let anim_l = v3_sub(f.l_ankle, f.l_thigh);
    let len_r = legs_stretch(f, p, true);
    let len_l = legs_stretch(f, p, false);
    let leg = max_f32(s.leg_len, max_f32(len_r, len_l));
    let cap = MAX_DROP * leg;
    let reach_r = max_f32(REACH * leg, len_r);
    let reach_l = max_f32(REACH * leg, len_l);
    let need_r = legs_need(
        [anim_r[0] + p.warp_r[0], anim_r[1] + p.warp_r[1], anim_r[2] + p.warp_r[2] + ur],
        reach_r,
        cap,
    );
    let need_l = legs_need(
        [anim_l[0] + p.warp_l[0], anim_l[1] + p.warp_l[1], anim_l[2] + p.warp_l[2] + ul],
        reach_l,
        cap,
    );
    (s.drop, s.drop_v) = smooth_cd(s.drop, s.drop_v, max_f32(need_r, need_l), f.dt, DROP_TIME);
    if s.drop > FP_MIN_LIFT { s.drop } else { 0.0 }
}

#[inline]
pub fn legs_lift(f: &mut Footing, u: f32) {
    f.stage = FOOTING_SWING;
    f.off0 = f.off;
    f.yaw0 = f.yaw;
    f.u0 = u;
    f.aimed = 0.0;
    f.aim_u = u;
    f.late = u8::from(u >= SWING_END);
}

#[inline]
fn footing_remaining(u: f32, u0: f32) -> f32 {
    let span = SWING_END - u0;
    if span <= 1e-4 {
        1.0
    } else {
        let w = clamp_f32((u - u0) / span, 0.0, 1.0);
        1.0 - w * w * (3.0 - 2.0 * w)
    }
}

#[inline]
fn footing_bound(v: [f32; 2], most: f32) -> [f32; 2] {
    let l = sqrt_f32(v[0] * v[0] + v[1] * v[1]);
    if l > most && l > 0.0 {
        let s = most / l;
        [v[0] * s, v[1] * s]
    } else {
        v
    }
}

#[inline]
fn footing_wrap(a: f32) -> f32 {
    ieee_remainder_f32(a, core::f32::consts::TAU)
}

fn footing_breaks(f: &Footing, p: [f32; 3], r: &HoldLimits) -> bool {
    let ox = f.off[0];
    let oy = f.off[1];
    let dx = ox - f.landed[0];
    let dy = oy - f.landed[1];
    let most = max_f32(r.hold, f.far);
    if ox * ox + oy * oy > most * most || dx * dx + dy * dy > r.hold * r.hold || abs_f32(f.yaw) > YAW_CAP {
        return true;
    }
    let held = legs_need([f.at[0] - r.hip[0], f.at[1] - r.hip[1], p[2] - r.hip[2]], r.reach, r.cap);
    let anim = legs_need(v3_sub(p, r.hip), r.reach, r.cap);
    held > anim + r.sink
}

/// How far a swing is turned from the clip's line toward the travel `off` radians from it. The travel read here is
/// smoothed (`POSE_MOTION_TIME`), so one far from the clip's line is mostly the direction the body has just left: the clip
/// changed with the keys and the travel has not caught up. Turning a foot round the body after it threw the legs across
/// each other on every quick change of direction (#335), so the aim is whole up to `AIM_FULL` and gone by `AIM_NONE`.
fn aim_turn(off: f32) -> f32 {
    off * clamp_f32((AIM_NONE - abs_f32(off)) / (AIM_NONE - AIM_FULL), 0.0, 1.0)
}

pub fn legs_aim(
    f: &mut Footing,
    p: [f32; 3],
    origin: [f32; 3],
    vel: [f32; 2],
    legs: [f32; 3],
    u: f32,
    scale: f32,
) -> [f32; 3] {
    let mut turn = 0.0;
    let vel_sq = vel[0] * vel[0] + vel[1] * vel[1];
    let legs_sq = legs[0] * legs[0] + legs[1] * legs[1];
    if vel_sq >= MIN_TRAVEL * MIN_TRAVEL * scale * scale && legs_sq >= 1e-8 {
        turn = aim_turn(footing_wrap(atan2_f32(vel[1], vel[0]) - atan2_f32(legs[1], legs[0])));
    }
    let left = SWING_END - f.aim_u;
    let alpha = if left > 1e-4 {
        clamp_f32((u - f.aim_u) / left, 0.0, 1.0)
    } else if f.late != 0 {
        0.0
    } else {
        1.0
    };
    f.aimed += (turn - f.aimed) * alpha;
    f.aim_u = max_f32(f.aim_u, u);
    let c = cos_f32(f.aimed);
    let sn = sin_f32(f.aimed);
    let rx = p[0] - origin[0];
    let ry = p[1] - origin[1];
    [rx * c - ry * sn - rx, rx * sn + ry * c - ry, 0.0]
}

#[allow(clippy::too_many_arguments)]
pub fn legs_hold(
    f: &mut Footing,
    on: bool,
    u: f32,
    p: [f32; 3],
    heading: f32,
    r: &HoldLimits,
    dt: f32,
    aim: [f32; 3],
) -> ([f32; 3], f32, bool, bool) {
    let mut down = false;
    let mut let_go = false;
    let q = [p[0], p[1]];
    let aired = f.aired != 0;
    f.aired = u8::from(!on);
    if !on && f.stage != FOOTING_SWING {
        legs_lift(f, u);
    }
    if on && f.stage == FOOTING_FRESH {
        f.stage = FOOTING_HELD;
        f.landed = [f.off[0], f.off[1]];
        f.far = sqrt_f32(f.landed[0] * f.landed[0] + f.landed[1] * f.landed[1]);
        f.at = [q[0] + f.landed[0], q[1] + f.landed[1]];
        f.heading = heading + f.yaw;
    }
    if f.stage == FOOTING_SWING {
        if on {
            f.stage = FOOTING_HELD;
            f.landed = [f.off[0], f.off[1]];
            f.at = [q[0] + f.landed[0] + aim[0], q[1] + f.landed[1] + aim[1]];
            let dx = f.at[0] - q[0];
            let dy = f.at[1] - q[1];
            f.far = sqrt_f32(dx * dx + dy * dy);
            f.heading = heading + f.yaw;
            down = aired;
        } else {
            let rest = footing_remaining(u, f.u0);
            f.off = v3_scale(f.off0, rest);
            f.yaw = f.yaw0 * rest;
            return (v3_add(f.off, aim), f.yaw, down, let_go);
        }
    }
    if f.stage == FOOTING_HELD {
        f.off = [f.at[0] - q[0], f.at[1] - q[1], 0.0];
        f.yaw = footing_wrap(f.heading - heading);
        if !footing_breaks(f, p, r) {
            return (f.off, f.yaw, down, let_go);
        }
        let_go = true;
        f.stage = FOOTING_STEPPING;
        f.most = max_f32(r.hold, f.far);
        f.set = 0;
        f.from = q;
        f.t = 0.0;
        f.t0 = dt;
    }
    f.t += dt;
    let s = f.t / STEP_TIME;
    let hw = clamp_f32((s - STEP_LEAD) / (1.0 - 2.0 * STEP_LEAD), 0.0, 1.0);
    let h = hw * hw * (3.0 - 2.0 * hw);
    if h >= 1.0 && f.set == 0 {
        let seen = f.t - f.t0;
        if seen > 0.0 {
            let mul = max_f32(1.0 - s, 0.0) * STEP_TIME / seen;
            f.to = [q[0] + (q[0] - f.from[0]) * mul, q[1] + (q[1] - f.from[1]) * mul];
        } else {
            f.to = q;
        }
        f.set = 1;
    }
    let dest = if f.set != 0 { f.to } else { q };
    let lx = f.at[0] + (dest[0] - f.at[0]) * h - q[0];
    let ly = f.at[1] + (dest[1] - f.at[1]) * h - q[1];
    let off = footing_bound([lx, ly], f.most);
    f.off = [off[0], off[1], r.lift * sin_f32(core::f32::consts::PI * min_f32(s, 1.0))];
    f.yaw = footing_wrap(f.heading - heading) * (1.0 - h);
    if s >= 1.0 {
        f.stage = FOOTING_HELD;
        f.at = [q[0] + off[0], q[1] + off[1]];
        f.landed = [0.0; 2];
        f.far = sqrt_f32(off[0] * off[0] + off[1] * off[1]);
        f.heading = heading;
        f.off = [off[0], off[1], 0.0];
        f.yaw = 0.0;
    }
    (f.off, f.yaw, down, let_go)
}

fn legs_forget(s: &mut LegState, loco: bool) {
    settle_stop(s);
    s.settle_loco = u8::from(loco);
    s.footing_r = Footing::default();
    s.footing_l = Footing::default();
    s.warp_r = [0.0; 3];
    s.warp_l = [0.0; 3];
    s.left_r = [0.0; 3];
    s.left_l = [0.0; 3];
    s.left_vr = [0.0; 3];
    s.left_vl = [0.0; 3];
    s.planting = 0;
    s.yaw_r = 0.0;
    s.yaw_l = 0.0;
    s.yaw_vr = 0.0;
    s.yaw_vl = 0.0;
}

fn ease_out_vec3(x: &mut [f32; 3], v: &mut [f32; 3], dt: f32) {
    for i in 0..3 {
        let (nx, nv) = smooth_cd(x[i], v[i], 0.0, dt, LEFT_TIME);
        x[i] = nx;
        v[i] = nv;
    }
}

fn carry_yaw(s: &mut LegState, p: &mut LegPose, dt: f32) {
    if s.planting != 0 {
        s.yaw_r = p.yaw_r;
        s.yaw_l = p.yaw_l;
        s.yaw_vr = 0.0;
        s.yaw_vl = 0.0;
        return;
    }
    (s.yaw_r, s.yaw_vr) = smooth_cd(s.yaw_r, s.yaw_vr, 0.0, dt, YAW_EASE);
    (s.yaw_l, s.yaw_vl) = smooth_cd(s.yaw_l, s.yaw_vl, 0.0, dt, YAW_EASE);
    p.yaw_r = s.yaw_r;
    p.yaw_l = s.yaw_l;
}

pub fn legs_turn(s: &mut LegState, f: &LegFrame, p: &mut LegPose) {
    *p = LegPose {
        rate_next: 1.0,
        tilt_r: QUAT_ID_XYZW,
        tilt_l: QUAT_ID_XYZW,
        ..LegPose::default()
    };
    let turned = diagonal_step(s, f);
    p.turned = u8::from(turned);
    p.turn = s.turn;
    p.legs = f.facing;
    if turned {
        p.legs = quat_mul(p.legs, q_from_axis_angle([0.0, 0.0, 1.0], s.turn));
    }
    (p.leg_fwd, p.leg_fwd_h, p.leg_right) = legs_axes(p.legs);
}

pub fn legs_stride(s: &mut LegState, f: &LegFrame, p: &mut LegPose, counters: &mut LegCounters) {
    let heading = atan2_f32(f.fwd_h[1], f.fwd_h[0]);
    let fresh = f.snap != 0
        || (s.seen != 0
            && legs_gap(
                f.since - f.dt,
                v3_len(flat(v3_sub(f.origin, s.seen_at))),
                ieee_remainder_f32(heading - s.seen_heading, core::f32::consts::TAU),
                f.scale,
            ));
    s.seen = 1;
    s.seen_at = f.origin;
    s.seen_heading = heading;
    if fresh {
        legs_forget(s, f.loco != 0);
    }
    let planted = s.planting != 0;
    let stop = s.settle_loco != 0 && f.loco == 0;
    let (mut warp_r, mut warp_l) = stride_warp_step(s, f, p, counters);
    if stop {
        warp_r = s.warp_r;
        warp_l = s.warp_l;
        s.left_r[2] += warp_r[2];
        s.left_l[2] += warp_l[2];
        warp_r[2] = 0.0;
        warp_l[2] = 0.0;
    } else if planted && s.planting == 0 && !fresh {
        s.left_r = v3_add(s.left_r, s.warp_r);
        s.left_l = v3_add(s.left_l, s.warp_l);
    }
    s.warp_r = warp_r;
    s.warp_l = warp_l;
    let r_stance = if f.has_stance != 0 {
        f.stance_r
    } else {
        v3_add(f.r_ankle, warp_r)
    };
    let l_stance = if f.has_stance != 0 {
        f.stance_l
    } else {
        v3_add(f.l_ankle, warp_l)
    };
    let settling = s.settle_stage != SETTLE_NONE;
    let (set_r, set_l) = settle_feet(
        s,
        f.knobs.stride != 0 && f.gated == 0 && !fresh,
        f.loco != 0,
        v3_add(f.r_ankle, warp_r),
        v3_add(f.l_ankle, warp_l),
        r_stance,
        l_stance,
        f.fade,
        f.standing != 0,
        f.yaw_rate,
        f.scale,
        f.dt,
        counters,
    );
    ease_out_vec3(&mut s.left_r, &mut s.left_vr, f.dt);
    ease_out_vec3(&mut s.left_l, &mut s.left_vl, f.dt);
    warp_r = v3_add(v3_add(warp_r, set_r), s.left_r);
    warp_l = v3_add(v3_add(warp_l, set_l), s.left_l);
    p.warp_r = warp_r;
    p.warp_l = warp_l;
    p.foot_r = v3_add(f.r_ankle, warp_r);
    p.foot_l = v3_add(f.l_ankle, warp_l);
    if settling && s.settle_stage == SETTLE_NONE && s.planting != 0 {
        p.yaw_r = s.footing_r.yaw;
        p.yaw_l = s.footing_l.yaw;
    }
    carry_yaw(s, p, f.dt);
    s.turn_step = diagonal_step_time(f.walk.present != 0, f.walk.rate, f.walk.length);
}

pub fn legs_place(s: &mut LegState, f: &LegFrame, p: &mut LegPose, counters: &mut LegCounters) {
    let mut feet = foot_ease(s, f, p, counters);
    let floor = legs_ground(s, f, p, feet.off_r, feet.off_l);
    let cap = f.knobs.lift * f.scale;
    legs_spread(floor, cap, &mut feet.off_r, &mut feet.off_l);
    p.drop = legs_pelvis(s, f, p, feet.off_r - floor, feet.off_l - floor);
    if p.drop > counters.max_drop {
        counters.max_drop = p.drop;
    }
    let body = floor
        + mass_step(
            s,
            f.cue,
            f.rise,
            f.scale,
            f.knobs.mass != 0,
            f.gated != 0,
            f.snap != 0,
            f.dt,
            counters,
        )
        - p.drop;
    p.body = body;
    p.tilt_r = feet.tilt_r;
    p.tilt_l = feet.tilt_l;
    let ik = f.gated == 0
        && (abs_f32(feet.off_r - body) + abs_f32(feet.off_l - body) > FP_MIN_LIFT
            || feet.tilt_r != QUAT_ID_XYZW
            || feet.tilt_l != QUAT_ID_XYZW
            || v3_len_sq(p.warp_r) + v3_len_sq(p.warp_l) > FP_MIN_LIFT * FP_MIN_LIFT
            || abs_f32(p.yaw_r) + abs_f32(p.yaw_l) > FP_MIN_LIFT);
    p.ik = u8::from(ik);
    p.delta_r = [p.warp_r[0], p.warp_r[1], p.warp_r[2] + min_f32(feet.off_r - body, cap)];
    p.delta_l = [p.warp_l[0], p.warp_l[1], p.warp_l[2] + min_f32(feet.off_l - body, cap)];
}

pub fn legs_step(s: &mut LegState, f: &LegFrame, p: &mut LegPose, counters: &mut LegCounters) {
    legs_turn(s, f, p);
    legs_stride(s, f, p, counters);
    legs_place(s, f, p, counters);
}

/// Port of `PoseService.Motion`.
#[allow(clippy::too_many_arguments)]
pub fn pose_motion(
    moved: [f32; 3],
    fwd_h: [f32; 3],
    snap: bool,
    dt: f32,
    speed: &mut f32,
    accel: &mut f32,
    yaw: &mut f32,
    yaw_rate: &mut f32,
    slope: &mut f32,
    path_rate: &mut f32,
    travel_yaw: &mut f32,
    travel_known: &mut u8,
    vel: &mut [f32; 2],
) {
    let next_yaw = atan2_f32(fwd_h[1], fwd_h[0]);
    if snap || !(dt > 0.0) {
        *yaw = next_yaw;
        *yaw_rate = 0.0;
        *accel = 0.0;
        *speed = 0.0;
        *slope = 0.0;
        *path_rate = 0.0;
        *vel = [0.0, 0.0];
        *travel_known = 0;
        return;
    }
    let a = min_f32(1.0, dt / POSE_MOTION_TIME);
    vel[0] += (moved[0] / dt - vel[0]) * a;
    vel[1] += (moved[1] / dt - vel[1]) * a;
    let run = sqrt_f32(moved[0] * moved[0] + moved[1] * moved[1]);
    let next_speed = *speed + (run / dt - *speed) * a;
    *accel += ((next_speed - *speed) / dt - *accel) * min_f32(1.0, dt / POSE_ACCEL_TIME);
    *speed = next_speed;
    let mut turn = next_yaw - *yaw;
    if turn > core::f32::consts::PI {
        turn -= core::f32::consts::TAU;
    } else if turn < -core::f32::consts::PI {
        turn += core::f32::consts::TAU;
    }
    *yaw_rate += (turn / dt - *yaw_rate) * a;
    *yaw = next_yaw;
    let slow = min_f32(1.0, dt / POSE_ACCEL_TIME);
    let mut path = 0.0f32;
    if vel[0] * vel[0] + vel[1] * vel[1] > POSE_MIN_TRAVEL * POSE_MIN_TRAVEL {
        let h = atan2_f32(vel[1], vel[0]);
        if *travel_known != 0 {
            let mut dp = h - *travel_yaw;
            if dp > core::f32::consts::PI {
                dp -= core::f32::consts::TAU;
            } else if dp < -core::f32::consts::PI {
                dp += core::f32::consts::TAU;
            }
            path = dp / dt;
        }
        *travel_yaw = h;
        *travel_known = 1;
    } else {
        *travel_known = 0;
    }
    *path_rate += (path - *path_rate) * slow;
    if run > 1e-4 {
        *slope += (moved[2] / run - *slope) * a;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::anim::gait_clip::{SAMPLE_LEN, analyse, synthetic_clip, synthetic_foot};

    #[test]
    fn foot_floor_combine_and_disagree_match_selfchecks() {
        let mut ff = FootFloor::default();
        assert_eq!(foot_floor_combine(&ff, 0.06).hit, 0);
        ff.under[0] = FloorSample { hit: 1, off: -0.4 };
        ff.under[1] = FloorSample { hit: 1, off: 0.0 };
        ff.under[2] = FloorSample { hit: 1, off: 0.0 };
        ff.under[3] = FloorSample { hit: 1, off: 0.0 };
        ff.count = 4;
        let combined = foot_floor_combine(&ff, 0.06);
        assert_eq!(combined.hit, 1);
        assert!(abs_f32(combined.off) < 1e-6);

        let a = FloorSample { hit: 1, off: 0.0 };
        assert!(!foot_floor_disagree(a, FloorSample { hit: 1, off: 0.05 }, 0.06));
        assert!(foot_floor_disagree(a, FloorSample { hit: 1, off: 0.07 }, 0.06));
        assert!(foot_floor_disagree(a, FloorSample { hit: 0, off: 0.0 }, 0.06));
        assert!(!foot_floor_disagree(
            FloorSample { hit: 0, off: 0.0 },
            FloorSample { hit: 0, off: 0.5 },
            0.06
        ));
    }

    #[test]
    fn skating_gait_weight_and_mass_checks() {
        assert!(skating_is_shuffle(0x18) && skating_is_shuffle(0x1b));
        assert!(!skating_is_shuffle(0x17) && !skating_is_shuffle(2));
        assert!(abs_f32(skating_speed(0.6, 512, 9.0) - 1.171875) < 1e-4);
        assert!(abs_f32(skating_speed(0.6, 0, 9.0) - 9.0) < 1e-4);

        let up = gait_accel(0.3, 0.2, 50);
        assert!(up > 0.0 && abs_f32(up - 2.0) < 0.01);
        assert_eq!(gait_accel(2.0, 2.0, 7), 0.0);
        assert_eq!(weight_cue(GAIT_DRIVING, 3.0, 0.0, false, 1.0 / 60.0), 0.0);
        assert_eq!(weight_cue(GAIT_NONE, 3.0, 0.0, false, 1.0 / 60.0), 3.0);
        assert_eq!(weight_cue(GAIT_SERVER_PATH, 0.0, 8.0, false, 1.0 / 60.0), 4.0);

        let mut d = LegState::default();
        let mut land = 0.0f32;
        let dt = 1.0 / 60.0;
        for i in 0..180 {
            let t = (i as f32) * dt;
            let dip = mass_advance(&mut d, 0.0, if t < 1.5 { -dt } else { 0.0 }, 1.0, dt);
            if t >= 1.5 {
                land = min_f32(land, dip);
            }
        }
        assert!(land < -0.005);
    }

    #[test]
    fn settle_stride_warp_and_legs_checks() {
        let mut s = LegState {
            settle_loco: 1,
            ..LegState::default()
        };
        let dt = 1.0 / 60.0;
        let fade = 1.0f32;
        let r0 = [0.5, -0.12, 0.0];
        let l0 = [-0.4, 0.12, 0.0];
        let rs = [0.02, -0.12, 0.0];
        let ls = [-0.02, 0.12, 0.0];
        let mut c = LegCounters::default();
        let mut ended = false;
        for i in 0..240 {
            let t = (i as f32) * dt;
            let w = min_f32(1.0, t / fade);
            let ra = [r0[0] + (rs[0] - r0[0]) * w, r0[1] + (rs[1] - r0[1]) * w, 0.0];
            let la = [l0[0] + (ls[0] - l0[0]) * w, l0[1] + (ls[1] - l0[1]) * w, 0.0];
            let _ = settle_feet(&mut s, true, false, ra, la, rs, ls, max_f32(0.0, fade - t), false, 0.0, 1.0, dt, &mut c);
            if s.settle_stage == SETTLE_NONE {
                ended = true;
                break;
            }
        }
        assert!(ended && c.settle_steps == 2);

        let walk = synthetic_clip(0.85, 0.08, 1.5, 0.12);
        assert!(walk.is_walk());
        let mut leg_s = LegState::default();
        let mut worst = 0.0f32;
        let mut body = 0.0f32;
        let mut touchdowns = 0i32;
        for n in 0..240 {
            let t = (n as f32) * dt;
            let phase = t - floor_f32(t);
            let origin = [0.0, 1.5 * t, 0.0];
            let ra = v3_add(origin, synthetic_foot(phase, 0.1, 0.08, 1.5, 0.12));
            let la = v3_add(origin, synthetic_foot(phase + 0.5, -0.1, 0.08, 1.5, 0.12));
            let mut ff = FootFloor::default();
            ff.under[0] = FloorSample { hit: 1, off: 0.0 };
            ff.count = 1;
            ff.land = FloorSample { hit: 1, off: 0.0 };
            ff.new_f = 1;
            ff.new_s = 1;
            let f = LegFrame {
                dt,
                tracked: u8::from(n > 0),
                knobs: LegKnobs {
                    stride: 1,
                    foot_ik: 1,
                    max_slope: 0.5,
                    lift: 0.25,
                    mass: 1,
                    ..LegKnobs::default()
                },
                origin,
                facing: QUAT_ID_XYZW,
                fwd_h: [0.0, 1.0, 0.0],
                right: [1.0, 0.0, 0.0],
                scale: 1.0,
                ground: 1.5,
                weight: 1.0,
                vel: [0.0, 1.5],
                loco: 1,
                paced: 1,
                hips: 1,
                r_ankle: ra,
                l_ankle: la,
                r_thigh: v3_add(origin, [0.1, 0.0, 0.85]),
                l_thigh: v3_add(origin, [-0.1, 0.0, 0.85]),
                walk: LegWalk {
                    present: 1,
                    weight: 1.0,
                    strides: 1.0,
                    dir: [0.0, 1.0, 0.0],
                    lead_dir: [0.0, 1.0, 0.0],
                    speed: 1.5,
                    engine_rate: 1.0,
                    rate: 1.0,
                    phase,
                    length: 1.0,
                    cyclic: 1,
                    authored: 1,
                    changed: u8::from(n == 0),
                    floor_r: 0.08,
                    floor_l: 0.08,
                    leg_length: 0.9,
                    down_r: 0.0,
                    down_l: 0.5,
                    land_r: [0.1, 0.45, 0.08],
                    land_l: [-0.1, 0.45, 0.08],
                    contact_r: u8::from(walk.contact(true, phase)),
                    contact_l: u8::from(walk.contact(false, phase)),
                    swing_r: walk.swing(true, phase),
                    swing_l: walk.swing(false, phase),
                },
                floor_r: ff,
                floor_l: ff,
                ..LegFrame::default()
            };
            let mut p = LegPose::default();
            legs_step(&mut leg_s, &f, &mut p, &mut c);
            worst = max_f32(worst, max_f32(v3_len(p.delta_r), v3_len(p.delta_l)));
            body = max_f32(body, abs_f32(p.body));
            if p.touchdown != 0 {
                touchdowns += 1;
            }
            assert_eq!(p.ik, 0);
        }
        assert!(leg_s.planting != 0 && touchdowns >= 6 && worst < 1e-4 && body < 1e-6);
    }

    /// The synthetic walk (feet 0.1 either side, a 1 s cycle, 1.5 units/s) driven through the whole leg solve, for the
    /// move the C# rig does not cover: a direction that flips faster than a step.
    struct Rig {
        s: LegState,
        c: LegCounters,
        p: LegPose,
        t: f32,
        origin: [f32; 3],
        vel: [f32; 2],
        r: [f32; 3],
        l: [f32; 3],
        anim_r: [f32; 3],
        anim_l: [f32; 3],
        clip: [f32; 2],
    }

    const RIG_DT: f32 = 1.0 / 60.0;

    impl Rig {
        fn new() -> Self {
            Rig {
                s: LegState::default(),
                c: LegCounters::default(),
                p: LegPose { rate_next: 1.0, ..LegPose::default() },
                t: 0.0,
                origin: [0.0; 3],
                vel: [0.0, 1.5],
                r: [0.0; 3],
                l: [0.0; 3],
                anim_r: [0.0; 3],
                anim_l: [0.0; 3],
                clip: [0.0; 2],
            }
        }

        fn frame(&self) -> LegFrame {
            let mut ff = FootFloor::default();
            ff.under[0] = FloorSample { hit: 1, off: 0.0 };
            ff.count = 1;
            ff.land = FloorSample { hit: 1, off: 0.0 };
            ff.new_f = 1;
            ff.new_s = 1;
            LegFrame {
                dt: RIG_DT,
                tracked: u8::from(self.t > 0.0),
                knobs: LegKnobs {
                    stride: 1,
                    foot_ik: 1,
                    max_slope: 0.5,
                    lift: 0.25,
                    mass: 1,
                    diagonal: 1,
                    pivot: 1,
                    ..LegKnobs::default()
                },
                origin: self.origin,
                facing: QUAT_ID_XYZW,
                fwd_h: [0.0, 1.0, 0.0],
                right: [1.0, 0.0, 0.0],
                scale: 1.0,
                weight: 1.0,
                hips: 1,
                floor_r: ff,
                floor_l: ff,
                ..LegFrame::default()
            }
        }

        /// One frame travelling along `dir` on a clip whose own travel is `clip` (model frame): a walk, a sidestep. The
        /// travel the solve reads is smoothed as `pose_motion` smooths it.
        fn step(&mut self, anim: u16, dir: [f32; 2], clip: [f32; 2]) {
            let a = RIG_DT / POSE_MOTION_TIME;
            for i in 0..2 {
                self.vel[i] += (1.5 * dir[i] - self.vel[i]) * a;
                self.origin[i] += 1.5 * dir[i] * RIG_DT;
            }
            let walk = synthetic_clip(0.85, 0.08, 1.5, 0.12);
            let phase = self.t - floor_f32(self.t);
            let mut f = self.frame();
            f.ground = 1.5;
            f.vel = self.vel;
            f.loco = 1;
            f.paced = 1;
            f.anim = i32::from(anim);
            f.swapped = 1;
            let mut p = LegPose::default();
            legs_turn(&mut self.s, &f, &mut p);
            let at = |v: [f32; 3]| v3_add(self.origin, quat_transform(p.legs, v));
            let foot = |q: f32, side: f32| {
                let v = synthetic_foot(q, 0.0, 0.08, 1.5, 0.12);
                at([side + clip[0] * v[1], clip[1] * v[1], v[2]])
            };
            f.r_ankle = foot(phase, 0.1);
            f.l_ankle = foot(phase + 0.5, -0.1);
            f.r_thigh = at([0.1, 0.0, 0.85]);
            f.l_thigh = at([-0.1, 0.0, 0.85]);
            f.walk = LegWalk {
                present: 1,
                weight: 1.0,
                strides: 1.0,
                dir: [clip[0], clip[1], 0.0],
                lead_dir: [clip[0], clip[1], 0.0],
                speed: 1.5,
                engine_rate: 1.0,
                rate: 1.0,
                phase,
                length: 1.0,
                cyclic: 1,
                authored: 1,
                changed: u8::from(self.clip != clip),
                floor_r: 0.08,
                floor_l: 0.08,
                leg_length: 0.9,
                down_r: 0.0,
                down_l: 0.5,
                land_r: [0.1, 0.45, 0.08],
                land_l: [-0.1, 0.45, 0.08],
                contact_r: u8::from(walk.contact(true, phase)),
                contact_l: u8::from(walk.contact(false, phase)),
                swing_r: walk.swing(true, phase),
                swing_l: walk.swing(false, phase),
            };
            self.clip = clip;
            self.anim_r = v3_sub(f.r_ankle, self.origin);
            self.anim_l = v3_sub(f.l_ankle, self.origin);
            self.finish(f, p);
        }

        fn finish(&mut self, f: LegFrame, mut p: LegPose) {
            legs_stride(&mut self.s, &f, &mut p, &mut self.c);
            legs_place(&mut self.s, &f, &mut p, &mut self.c);
            self.r = v3_sub(v3_add(f.r_ankle, p.delta_r), self.origin);
            self.l = v3_sub(v3_add(f.l_ankle, p.delta_l), self.origin);
            self.p = p;
            self.t += RIG_DT;
        }
    }

    /// #335: keys that flip the travel faster than a step (Q, A, Q, A) keep every foot near its animation. Oracle: the
    /// synthetic clips' own feet; a held foot may trail its animation by `HOLD_SHARE` of the 0.9 leg, 0.108.
    #[test]
    fn quick_direction_flips_do_not_throw_the_legs() {
        let left = (0x4e, [-1.0, 0.0]);
        let cases: [((u16, [f32; 2]), f32); 4] =
            [((0x4f, [1.0, 0.0]), 0.11), ((2, [0.0, 1.0]), 0.28), ((3, [0.0, -1.0]), 0.28), ((4, [0.0, 1.0]), 0.28)];
        for (other, most) in cases {
            for period in [0.12f32, 0.2, 0.33, 0.5] {
                let mut worst = 0.0f32;
                for start in 0..10 {
                    let mut r = Rig::new();
                    while r.t < 4.0 {
                        let turns = ((r.t + start as f32 * 0.1) / period) as i32;
                        let (anim, dir) = if turns & 1 == 0 { left } else { other };
                        r.step(anim, dir, dir);
                        if r.t > 1.0 {
                            worst = max_f32(worst, v3_len(flat(v3_sub(r.r, r.anim_r))));
                            worst = max_f32(worst, v3_len(flat(v3_sub(r.l, r.anim_l))));
                        }
                    }
                }
                assert!(worst < most, "anim {} every {period} s: a foot {worst} off its animation", other.0);
            }
        }
    }

    const STRAFE: f32 = 1.6;
    const STRAFE_LENGTH: f32 = 0.5;
    const STRAFE_FADE: f32 = 0.2;

    /// A sidestep toward `dir` (1 right, -1 left) timed as the game's own: a 0.5 s cycle whose feet close to 0.22 apart
    /// and open to 1.18.
    fn strafe_feet(dir: f32, phase: f32) -> ([f32; 3], [f32; 3]) {
        let foot = |q: f32, side: f32| {
            let v = synthetic_foot(q, 0.0, 0.08, STRAFE * STRAFE_LENGTH, 0.12);
            [side + dir * v[1], 0.0, v[2]]
        };
        (foot(phase, 0.35), foot(phase + 0.5, -0.35))
    }

    fn strafe_clip(dir: f32) -> GaitClipData {
        let mut r = [[0.0f32; 3]; SAMPLE_LEN];
        let mut l = r;
        for i in 0..SAMPLE_LEN {
            (r[i], l[i]) = strafe_feet(dir, i as f32 / (SAMPLE_LEN - 1) as f32);
        }
        analyse(&r, &l, &[[0.0, 0.0, 0.85]; SAMPLE_LEN], 0.9, STRAFE_LENGTH)
    }

    /// Sidesteps left and right by turns every `period` as the game plays them -- the run before is gone at once, the new
    /// one fades in over 0.2 s from the pose on screen -- through `stride_seed` and the leg solve. The least and the most
    /// the feet are apart after the first second.
    fn strafe_by_turns(period: f32, dt: f32) -> (f32, f32) {
        let clips = [strafe_clip(-1.0), strafe_clip(1.0)];
        assert!(clips.iter().all(|c| c.is_walk() && abs_f32(c.speed - STRAFE) < 0.05));
        let mut rig = Rig::new();
        let (mut r, mut l) = ([0.1, 0.0, 0.08], [-0.1, 0.0, 0.08]);
        let (mut on, mut time, mut fade) = (usize::MAX, 0.0f32, 0.0f32);
        let (mut least, mut most) = (f32::MAX, f32::MIN);
        for i in 0..(5.0 / dt) as i32 {
            let t = i as f32 * dt;
            let k = ((t / period) as usize) & 1;
            let (was, changed) = (on, k != on);
            if changed {
                (on, time, fade) = (k, 0.0, 0.0);
            }
            let (clip, dir) = (&clips[k], k as f32 * 2.0 - 1.0);
            time = (time + dt * rig.p.rate_next) % STRAFE_LENGTH;
            fade = min_f32(1.0, fade + dt / STRAFE_FADE);
            let (cr, cl) = strafe_feet(dir, time / STRAFE_LENGTH);
            r = v3_add(r, v3_scale(v3_sub(cr, r), fade));
            l = v3_add(l, v3_scale(v3_sub(cl, l), fade));
            rig.origin[0] += STRAFE * dir * dt;
            rig.vel[0] += (STRAFE * dir - rig.vel[0]) * dt / POSE_MOTION_TIME;
            let at = |v: [f32; 3]| v3_add(rig.origin, v);
            let phase = time / STRAFE_LENGTH;
            let mut f = rig.frame();
            (f.dt, f.ground, f.vel, f.loco, f.paced) = (dt, STRAFE, rig.vel, 1, 1);
            (f.r_ankle, f.l_ankle) = (at(r), at(l));
            (f.r_thigh, f.l_thigh) = (at([0.1, 0.0, 0.85]), at([-0.1, 0.0, 0.85]));
            f.anim = if k == 0 { 0x4e } else { 0x4f };
            f.walk = LegWalk {
                present: 1,
                weight: fade,
                strides: fade * stride_ratio(true, STRAFE, clip.speed, rig.p.rate_next),
                dir: v3_scale(clip.dir, fade),
                lead_dir: clip.dir,
                speed: clip.speed,
                engine_rate: 1.0,
                rate: rig.p.rate_next,
                phase,
                length: clip.length,
                cyclic: clip.cyclic,
                authored: 1,
                changed: u8::from(changed),
                floor_r: clip.floor_r,
                floor_l: clip.floor_l,
                leg_length: clip.leg_length,
                down_r: clip.down_r,
                down_l: clip.down_l,
                land_r: clip.land_r,
                land_l: clip.land_l,
                contact_r: u8::from(clip.contact(true, phase)),
                contact_l: u8::from(clip.contact(false, phase)),
                swing_r: clip.swing(true, phase),
                swing_l: clip.swing(false, phase),
            };
            let on_ground = |s: u8| s == FOOTING_HELD || s == FOOTING_STEPPING;
            let planted = [on_ground(rig.s.footing_r.stage), on_ground(rig.s.footing_l.stage)];
            let mut p = LegPose::default();
            legs_turn(&mut rig.s, &f, &mut p);
            rig.finish(f, p);
            if changed {
                time = stride_seed(clip, was != usize::MAX, 1.0, r, l, planted).unwrap() * STRAFE_LENGTH;
            }
            if t > 1.0 {
                least = min_f32(least, rig.r[0] - rig.l[0]);
                most = max_f32(most, rig.r[0] - rig.l[0]);
            }
        }
        (least, most)
    }

    /// Q and E by turns keep the legs stepping: they close and open instead of standing still under the body. Oracle: the
    /// distance the body goes between two presses, which one planted foot alone would open the legs by.
    #[test]
    fn quick_strafes_open_and_close_the_legs() {
        for fps in [30.0f32, 60.0, 120.0, 240.0] {
            for period in [0.12f32, 0.2, 0.33, 0.5] {
                let (least, most) = strafe_by_turns(period, 1.0 / fps);
                let goes = min_f32(STRAFE * period, 0.96);
                assert!(most - least > goes, "every {period} s at {fps}: {least} to {most} apart, the body goes {goes}");
            }
        }
    }

    /// #335: a stop puts its first foot in the air at once, wherever the walk left it, and both feet end on the stance.
    /// Oracle: the hand-placed walk and stance spots, their gaps 0.16 and 0.4.
    #[test]
    fn a_stop_steps_at_once() {
        for reach in [0.16f32, 0.4] {
            let mut s = LegState { settle_loco: 1, ..LegState::default() };
            let mut c = LegCounters::default();
            let (rs, ls) = ([0.1, 0.0, 0.0], [-0.1, 0.0, 0.0]);
            let mut lifted = f32::NAN;
            let mut done = f32::NAN;
            for i in 0..240 {
                let t = i as f32 * RIG_DT;
                let w = min_f32(1.0, t / 0.7);
                let ra = [0.1, reach * (1.0 - w), 0.0];
                let la = [-0.1, -0.5 * reach * (1.0 - w), 0.0];
                let fade = max_f32(0.0, 0.7 - t);
                let (dr, _) = settle_feet(&mut s, true, false, ra, la, rs, ls, fade, false, 0.0, 1.0, RIG_DT, &mut c);
                if lifted.is_nan() && dr[2] > 1e-3 {
                    lifted = t;
                }
                if s.settle_stage == SETTLE_NONE {
                    done = t;
                    break;
                }
            }
            assert!(lifted <= 0.1, "a stop {reach} off its stance lifts its foot after {lifted} s");
            assert!(done < 2.5, "a stop {reach} off its stance ends after {done} s");
        }
    }

    #[test]
    fn follow_checks() {
        let mut arm_r = [0.0; 3];
        let mut arm_rv = [0.0; 3];
        let mut arm_l = [0.0; 3];
        let mut arm_lv = [0.0; 3];
        let mut spin = [0.0; 3];
        let mut w = 0.0;
        let mut wv = 0.0;
        let dt = 1.0 / 60.0;
        follow_advance(
            [0.0, 0.0, 0.0],
            [0.0, 0.0, 0.0],
            true,
            true,
            dt,
            &mut spin,
            &mut arm_r,
            &mut arm_rv,
            &mut arm_l,
            &mut arm_lv,
            &mut w,
            &mut wv,
        );
        follow_advance(
            [0.0, 0.0, 200.0],
            [0.0, 0.0, 0.0],
            true,
            false,
            dt,
            &mut spin,
            &mut arm_r,
            &mut arm_rv,
            &mut arm_l,
            &mut arm_lv,
            &mut w,
            &mut wv,
        );
        assert!(v3_len(arm_r) <= FOLLOW_MAX_LAG + 1e-4 && v3_len(arm_r) > 0.5 * FOLLOW_MAX_LAG);

    }
}
