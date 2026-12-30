//! Verus-verified diagonal/footfall/upper-body pure decisions and bone/name matchers
//! (`Diagonal.cs`, `Footfall.cs`, `UpperBody.cs`, `RigMap.cs`, `PoseService.cs`).

use crate::math::{abs_f32, atan2_f32, clamp_f32, max_f32, min_f32};
use crate::math::{asin_f32, quat_mul, quat_transform, sqrt_f32};
use crate::anim::pose_math::smooth_cd;
use crate::math::{copy_sign_f32, ieee_remainder_f32, q_from_axis_angle, v3_cross, v3_dot};

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WALK: u16 = 2;
pub const WALK_BACK: u16 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RUN: u16 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WALK_FL: u16 = 0x54;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WALK_FR: u16 = 0x55;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RUN_FL: u16 = 0x56;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RUN_FR: u16 = 0x57;

pub const DIAGONAL_QUARTER: f32 = core::f32::consts::FRAC_PI_4;
pub const TURN_SHARE: f32 = 1.0 / 3.0;
pub const FALLBACK_STEP: f32 = 0.5;
pub const MIN_STEP: f32 = 0.15;
pub const MAX_STEP: f32 = 1.2;
pub const UPPER_SHARE: f32 = 0.2;
pub const MIN_BACK: f32 = 0.2;
pub const BACK_SIDE: f32 = 0.414;
pub const MIN_TURN: f32 = 1e-3;
pub const WALK_TURN: f32 = core::f32::consts::TAU;
pub const MAX_TWIST: f32 = core::f32::consts::FRAC_PI_3;

pub const FOOTFALL_MIN_GAP: f32 = 0.12;

pub const DEG: f32 = core::f32::consts::PI / 180.0;
pub const GRAVITY: f32 = 9.81;
pub const TURN_GAIN: f32 = 0.25;
pub const MAX_ROLL: f32 = 3.0 * DEG;
pub const ACCEL_GAIN: f32 = 0.25;
pub const MAX_PITCH: f32 = 3.0 * DEG;
pub const SLOPE_GAIN: f32 = 0.35;
pub const MAX_SLOPE: f32 = 8.0 * DEG;
pub const LEAN_TIME: f32 = 0.2;
pub const NECK_LEVEL: f32 = 0.5;
pub const NECK_WHIP: f32 = 0.5;
pub const MAX_AIM: f32 = 35.0 * DEG;
pub const MELEE_AIM: f32 = 0.5;
pub const AIM_TIME: f32 = 0.15;
pub const AIM_FADE: f32 = 0.2;
pub const HIT_HZ: f32 = 2.5;
pub const HIT_ZETA: f32 = 0.4;
pub const HIT_PEAK: f32 = 8.0 * DEG;
pub const HIT_LAUNCH: f32 = 1.6587;
pub const MAX_HIT: f32 = 25.0 * DEG;
pub const RESULT_CRIT: u8 = 3;
pub const OMEGA: f32 = core::f32::consts::TAU * HIT_HZ;
pub const LOOK_DEADZONE: f32 = 5.0 * DEG;
pub const TORSO_YAW: f32 = 0.2;
pub const NECK_YAW: f32 = 0.3;
pub const TORSO_PITCH: f32 = 0.1;
pub const NECK_PITCH: f32 = 0.3;
pub const LOOK_TIME: f32 = 0.3;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BONE_COUNT: usize = 16;

const DENIED_PREFIXES: [&[u8]; 21] = [
    b"sit",
    b"standup",
    b"kd",
    b"ckd",
    b"dead",
    b"cdead",
    b"die",
    b"gu",
    b"cgu",
    b"getlow",
    b"getmid",
    b"cgetmid",
    b"kneel",
    b"meditate",
    b"worship",
    b"mount",
    b"custom",
    b"appear",
    b"cappear",
    b"disappear",
    b"cdisappear",
];

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    ensures
        anim == 0x54 || anim == 0x55 ==> res == 2,
        anim == 0x56 || anim == 0x57 ==> res == 4,
        (anim != 0x54 && anim != 0x55 && anim != 0x56 && anim != 0x57) ==> res == anim,
))]
pub const fn diagonal_straight(anim: u16) -> u16 {
    if anim == WALK_FL || anim == WALK_FR {
        WALK
    } else if anim == RUN_FL || anim == RUN_FR {
        RUN
    } else {
        anim
    }
}

#[inline]
pub const fn diagonal_played(anim: i32, swapped: bool) -> i32 {
    if swapped {
        diagonal_straight(anim as u16) as i32
    } else {
        anim
    }
}

#[inline]
pub fn diagonal_target(anim: i32, swapped: bool, fwd: f32, side: f32) -> f32 {
    match anim as u16 {
        WALK_FL | RUN_FL if swapped => DIAGONAL_QUARTER,
        WALK_FR | RUN_FR if swapped => -DIAGONAL_QUARTER,
        WALK_BACK if -fwd > MIN_BACK && abs_f32(side) > BACK_SIDE * -fwd => {
            copy_sign_f32(DIAGONAL_QUARTER, side)
        }
        _ => 0.0,
    }
}

#[inline]
pub fn diagonal_lag(turn: f32, step: f32) -> f32 {
    clamp_f32(
        turn - ieee_remainder_f32(step, core::f32::consts::TAU),
        -MAX_TWIST,
        MAX_TWIST,
    )
}

#[inline]
pub fn diagonal_walked(step: f32, moving: bool, dt: f32) -> f32 {
    if moving {
        clamp_f32(step, -WALK_TURN * dt, WALK_TURN * dt)
    } else {
        0.0
    }
}

#[inline]
pub fn diagonal_step_time(present: bool, rate: f32, length: f32) -> f32 {
    if present && rate != 0.0 && length > 0.0 {
        clamp_f32(length / (2.0 * abs_f32(rate)), MIN_STEP, MAX_STEP)
    } else {
        FALLBACK_STEP
    }
}

#[inline]
pub fn diagonal_ease(
    turn: f32,
    v: f32,
    target: f32,
    snap: bool,
    dt: f32,
    step_time: f32,
) -> (f32, f32) {
    if snap {
        (target, 0.0)
    } else {
        smooth_cd(turn, v, target, dt, TURN_SHARE * step_time)
    }
}

#[inline]
pub fn footfall_due(since: f32, touched: bool, dt: f32) -> (f32, bool) {
    let next = since + dt;
    if !touched || next < FOOTFALL_MIN_GAP {
        (next, false)
    } else {
        (0.0, true)
    }
}

#[inline]
pub fn upper_magnitude(damage: i32, crit: bool) -> f32 {
    let base = HIT_PEAK * clamp_f32(0.5 + (damage as f32) / 20.0, 0.5, 1.6);
    if crit {
        base * 1.35
    } else {
        base
    }
}

#[inline]
pub fn upper_launch(push: [f32; 3], fwd: [f32; 3], right: [f32; 3], peak: f32) -> [f32; 2] {
    let axis = v3_cross([0.0, 0.0, 1.0], push);
    let scale = peak * OMEGA * HIT_LAUNCH;
    [v3_dot(axis, right) * scale, v3_dot(axis, fwd) * scale]
}

#[inline]
pub fn upper_lean_target(
    speed: f32,
    yaw_rate: f32,
    accel: f32,
    slope: f32,
    moving: bool,
    travel: [f32; 2],
) -> [f32; 2] {
    let roll = clamp_f32(atan2_f32(speed * yaw_rate, GRAVITY) * TURN_GAIN, -MAX_ROLL, MAX_ROLL);
    let mut pitch = min_f32(atan2_f32(max_f32(accel, 0.0), GRAVITY) * ACCEL_GAIN, MAX_PITCH);
    if moving {
        pitch += clamp_f32(atan2_f32(slope, 1.0) * SLOPE_GAIN, -MAX_SLOPE, MAX_SLOPE);
    }
    [-pitch * travel[0], pitch * travel[1] - roll]
}

#[inline]
pub fn upper_rotations(
    lean: [f32; 2],
    aim_pitch: f32,
    aim_w: f32,
    hit: [f32; 2],
    gated: bool,
) -> ([f32; 2], [f32; 2]) {
    let h = if gated { [0.0, 0.0] } else { hit };
    let aw = clamp_f32(aim_w, 0.0, 1.0);
    let torso = [lean[0] + aim_pitch * aw + h[0], lean[1] + h[1]];
    let neck = [-NECK_LEVEL * lean[0] + NECK_WHIP * h[0], -NECK_LEVEL * lean[1] + NECK_WHIP * h[1]];
    (torso, neck)
}

#[inline]
fn excess_angle(a: f32) -> f32 {
    if abs_f32(a) <= LOOK_DEADZONE {
        0.0
    } else {
        a - copy_sign_f32(LOOK_DEADZONE, a)
    }
}

#[inline]
pub fn upper_look_excess(head_local_xyzw: [f32; 4]) -> (bool, f32, f32) {
    let f = quat_transform(head_local_xyzw, [0.0, 1.0, 0.0]);
    let yaw = excess_angle(atan2_f32(-f[0], f[1]));
    let pitch = excess_angle(asin_f32(clamp_f32(f[2], -1.0, 1.0)));
    (yaw != 0.0 || pitch != 0.0, yaw, pitch)
}

#[inline]
pub fn upper_turn_quat(up: [f32; 3], side: [f32; 3], yaw: f32, pitch: f32) -> [f32; 4] {
    quat_mul(q_from_axis_angle(up, yaw), q_from_axis_angle(side, pitch))
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    ensures
        res == ((anim >= 0xc8 && anim <= 0xcd) || (anim >= 0x107 && anim <= 0x109)),
))]
pub const fn upper_is_attack(anim: i32) -> bool {
    (anim >= 0xc8 && anim <= 0xcd) || (anim >= 0x107 && anim <= 0x109)
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    ensures
        res == (anim == 2 || anim == 3 || anim == 4 || anim == 0x4e || anim == 0x4f || (anim >= 0x54 && anim <= 0x57)),
))]
pub const fn is_locomotion(anim: i32) -> bool {
    anim == 2
        || anim == 3
        || anim == 4
        || anim == 0x4e
        || anim == 0x4f
        || (anim >= 0x54 && anim <= 0x57)
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    ensures
        (b >= b'A' && b <= b'Z') ==> res == (b + 32) as u8,
        !(b >= b'A' && b <= b'Z') ==> res == b,
))]
pub const fn ascii_lower(b: u8) -> u8 {
    if b >= b'A' && b <= b'Z' {
        b + 32
    } else {
        b
    }
}

/// Pack up to 16 NUL-terminated ASCII-lowercased bytes into `(lo, hi)` cache key (`RigMap.Key`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub fn rig_key_bytes(s: &[u8]) -> (u64, u64) {
    let mut lo = 0u64;
    let mut hi = 0u64;
    let mut i = 0usize;
    let len = s.len();
    #[cfg_attr(verus_keep_ghost, verifier::loop_isolation(false))]
    while i < BONE_COUNT && i < len && s[i] != 0 {
        #[cfg(verus_keep_ghost)]
        decreases(BONE_COUNT - i);
        let c = ascii_lower(s[i]) as u64;
        if i < 8 {
            lo |= c << ((i * 8) as u64);
        } else {
            hi |= c << (((i - 8) * 8) as u64);
        }
        i += 1;
    }
    (lo, hi)
}

/// True when a NUL-delimited C string matches an ASCII-lowercase NUL-terminated pattern byte-for-byte.
#[inline]
pub fn name_matches_nul(name: &[u8], lit_with_nul: &[u8]) -> bool {
    if name.len() < lit_with_nul.len() {
        return false;
    }
    let mut i = 0usize;
    while i < lit_with_nul.len() {
        if ascii_lower(name[i]) != lit_with_nul[i] {
            return false;
        }
        i += 1;
    }
    true
}

/// Match `name` (up to NUL) against `rig` of 16 lowercase NUL-terminated names, returning `0..16` or `-1`.
pub fn bone_index(name: &[u8], rig: &[&[u8]; BONE_COUNT]) -> i32 {
    let mut i = 0usize;
    while i < BONE_COUNT {
        if !rig[i].is_empty() && name_matches_nul(name, rig[i]) {
            return i as i32;
        }
        i += 1;
    }
    -1
}

/// A clip that swims, whatever it starts with: the feet hang in the water and stand on no floor.
const DENIED_SUFFIX: &[u8] = b"_swim";

/// True when animation name `name` (up to its NUL, if it has one) begins with any denied pose-layer prefix or ends in
/// the swim suffix (`PoseService.Denied`).
pub fn is_denied_name(name: &[u8]) -> bool {
    let mut end = 0usize;
    while end < name.len() && name[end] != 0 {
        end += 1;
    }
    if name[..end]
        .last_chunk::<{ DENIED_SUFFIX.len() }>()
        .is_some_and(|tail| tail.eq_ignore_ascii_case(DENIED_SUFFIX))
    {
        return true;
    }
    for &prefix in &DENIED_PREFIXES {
        if name.len() >= prefix.len() {
            let mut i = 0usize;
            while i < prefix.len() && ascii_lower(name[i]) == prefix[i] {
                i += 1;
            }
            if i == prefix.len() {
                return true;
            }
        }
    }
    false
}

/// Clamp and return the upper-body flinch peak vector (`UpperBody.Step`).
#[inline]
pub fn clamp_hit_vec2(hit: [f32; 2]) -> [f32; 2] {
    let len_sq = hit[0] * hit[0] + hit[1] * hit[1];
    if len_sq > MAX_HIT * MAX_HIT {
        let s = MAX_HIT / sqrt_f32(len_sq);
        [hit[0] * s, hit[1] * s]
    } else {
        hit
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diagonal_and_footfall_match_selfchecks() {
        assert_eq!(diagonal_straight(WALK_FL), WALK);
        assert_eq!(diagonal_straight(WALK_FR), WALK);
        assert_eq!(diagonal_straight(RUN_FL), RUN);
        assert_eq!(diagonal_straight(RUN_FR), RUN);
        assert_eq!(diagonal_straight(0x4e), 0x4e);

        let mut since = FOOTFALL_MIN_GAP;
        let dt = 1.0 / 60.0;
        let mut n = 0;
        for i in 0..600 {
            let (ns, fire) = footfall_due(since, i % 30 == 0 || i % 30 == 2, dt);
            since = ns;
            if fire {
                n += 1;
            }
        }
        assert_eq!(n, 20);
    }

    #[test]
    fn upper_body_lean_and_rig_key() {
        let top_f = upper_lean_target(2.0, 0.0, 0.0, 0.2, true, [1.0, 0.0]);
        assert!(top_f[0] < -0.02);
        let zero = upper_lean_target(0.0, 0.0, 3.0, 0.2, true, [0.0, 0.0]);
        assert_eq!(zero, [0.0, 0.0]);

        assert_eq!(rig_key_bytes(b"A_BA\0garbage"), rig_key_bytes(b"a_ba"));
        assert!(is_denied_name(b"SITLOOP\0"));
        assert!(!is_denied_name(b"cwalk\0"));
        assert!(is_denied_name(b"pause1_swim\0"));
        assert!(is_denied_name(b"1hslashL_Swim"));
        assert!(!is_denied_name(b"swim_pause1\0"));
        assert!(!is_denied_name(b"swim\0"));
        assert!(!is_denied_name(b"walk\0_swim"));
        assert!(upper_is_attack(0xc8));
        assert!(!upper_is_attack(2));
    }
}
