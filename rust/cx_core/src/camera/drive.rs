//! Pure-`no_std` trigonometry helpers and verified camera-drive decision logic (`CameraDriveService.cs`).

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

pub const WIRE_TENTHS: i32 = 3600;
const DEG_TO_RAD_F64: f64 = core::f64::consts::PI / 180.0;

#[allow(unused_imports)]
pub(crate) use crate::math::{
    abs_f32, atan2_f32, clamp_f32, cos_f32, max_f32, min_f32, round_ties_even_f32, sin_f32,
    sin_f64, sqrt_f32,
};

/// Ground-plane right vector `q * +X` from engine quaternion `(x, y, z, w)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn quat_right(qx: f32, qy: f32, qz: f32, qw: f32) -> (f32, f32, f32) {
    (
        1.0 - 2.0 * (qy * qy + qz * qz),
        2.0 * (qx * qy + qw * qz),
        2.0 * (qx * qz - qw * qy),
    )
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn heading_deg(rx: f32, ry: f32, f: f32, s: f32) -> f32 {
    let x = -ry * f + rx * s;
    let y = rx * f + ry * s;
    let deg = ((atan2_f32(y, x) as f64) / DEG_TO_RAD_F64) as f32;
    if deg < 0.0 { deg + 360.0 } else { deg }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn tenths(deg: f32) -> i32 {
    let r = round_ties_even_f32(deg * 10.0) as i32;
    ((r % WIRE_TENTHS) + WIRE_TENTHS) % WIRE_TENTHS
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn heading_dir_xy(tenths_val: i32) -> (f32, f32) {
    let rad = ((tenths_val as f64) * 0.1 * DEG_TO_RAD_F64) as f32;
    (cos_f32(rad), sin_f32(rad))
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn slew(from: f32, to: f32, rate: f32, dt: f32) -> f32 {
    let mut d = to - from;
    d -= 360.0 * round_ties_even_f32(d / 360.0);
    if rate > 0.0 {
        d = clamp_f32(d, -rate * dt, rate * dt);
    }
    let h = from + d;
    if h < 0.0 {
        h + 360.0
    } else if h >= 360.0 {
        h - 360.0
    } else {
        h
    }
}

#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum DriveWhy {
    Active = 0,
    #[default]
    Idle = 1,
    Probe = 2,
    NoMode = 3,
    Off = 4,
    Gate = 5,
    NoCamera = 6,
    NoCreature = 7,
    NotDrivable = 8,
    Cancelled = 9,
    Free = 10,
    Master = 11,
    TurnOnly = 12,
}

#[cfg(verus_keep_ghost)]
verus! {

#[verifier::external_type_specification]
pub struct ExDriveWhy(DriveWhy);

} // verus!

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        f_pos ==> (r.0 == run && r.1 == walk),
        !f_pos && face ==> (r.0 == 0 && r.1 == 0),
        !f_pos && !face ==> (r.0 == 1 && r.1 == 0),
))]
pub const fn forward_slots(face: bool, f_pos: bool, run: i32, walk: i32) -> (i32, i32) {
    if f_pos {
        (run, walk)
    } else if face {
        (0, 0)
    } else {
        (1, 0)
    }
}

/// Returns `(f_sign, s_sign, turn_axis)` in `-1..=1`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        -1 <= r.0 && r.0 <= 1,
        -1 <= r.1 && r.1 <= 1,
        -1 <= r.2 && r.2 <= 1,
        !face ==> r.2 == 0,
))]
pub const fn key_axes(
    face: bool,
    fwd: i32,
    back: i32,
    turn_l: i32,
    turn_r: i32,
    strafe_l: i32,
    strafe_r: i32,
    walk: i32,
) -> (i8, i8, i8) {
    let f_plus: i8 = if (fwd | walk) != 0 { 1 } else { 0 };
    let f_minus: i8 = if back != 0 { 1 } else { 0 };
    let f = f_plus - f_minus;
    if face {
        let s_plus: i8 = if strafe_r != 0 { 1 } else { 0 };
        let s_minus: i8 = if strafe_l != 0 { 1 } else { 0 };
        let t_l: i8 = if turn_l != 0 { 1 } else { 0 };
        let t_r: i8 = if turn_r != 0 { 1 } else { 0 };
        (f, s_plus - s_minus, t_l - t_r)
    } else {
        let s_plus: i8 = if (turn_r | strafe_r) != 0 { 1 } else { 0 };
        let s_minus: i8 = if (turn_l | strafe_l) != 0 { 1 } else { 0 };
        (f, s_plus - s_minus, 0)
    }
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        !face ==> !r,
        face ==> (r <==> !(
            (locked && (strafe_l != 0 || strafe_r != 0))
            || ((locked || side_run) && (turn_l != 0 || turn_r != 0))
        )),
))]
pub const fn resolve_face_mode(
    face: bool,
    locked: bool,
    side_run: bool,
    turn_l: i32,
    turn_r: i32,
    strafe_l: i32,
    strafe_r: i32,
) -> bool {
    if !face {
        return false;
    }
    let sr = locked || side_run;
    let strafe = locked && (strafe_l != 0 || strafe_r != 0);
    let turn = sr && (turn_l != 0 || turn_r != 0);
    !(strafe || turn)
}

/// True when CX owns camera yaw for this frame and must suppress the engine's built-in
/// chase/driving recenter (tab-target aim pursuit, auto-recenter, or active keyboard turning
/// under `face = true`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (has_aim || recenter_on || turn_axis != 0),
))]
pub const fn should_suppress_engine_chase(
    has_aim: bool,
    recenter_on: bool,
    turn_axis: i32,
) -> bool {
    has_aim || recenter_on || turn_axis != 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn face_mode_turns_on_ad_and_strafes_on_qe() {
        // With face = true (Chase & Driving defaults): A/D turn (turn_axis), Q/E strafe (s).
        assert_eq!(key_axes(true, 0, 0, 1, 0, 0, 0, 0), (0, 0, 1));
        assert_eq!(key_axes(true, 0, 0, 0, 1, 0, 0, 0), (0, 0, -1));
        assert_eq!(key_axes(true, 0, 0, 0, 0, 1, 0, 0), (0, -1, 0));
        assert_eq!(key_axes(true, 0, 0, 0, 0, 0, 1, 0), (0, 1, 0));
        assert_eq!(key_axes(true, 1, 0, 1, 0, 0, 0, 0), (1, 0, 1));

        // With face = false: A/D merge into sideways run (s) with no turn_axis.
        assert_eq!(key_axes(false, 0, 0, 1, 0, 0, 0, 0), (0, -1, 0));
        assert_eq!(key_axes(false, 0, 0, 0, 1, 0, 0, 0), (0, 1, 0));

        // Drive Mode Forward (walk) alone moves forward and cancels with back.
        assert_eq!(key_axes(true, 0, 0, 0, 0, 0, 0, 1), (1, 0, 0));
        assert_eq!(key_axes(true, 0, 1, 0, 0, 0, 0, 1), (0, 0, 0));
    }

    #[test]
    fn suppress_engine_chase_honors_keyboard_turn_with_recenter_off() {
        assert!(!should_suppress_engine_chase(false, false, 0));
        assert!(should_suppress_engine_chase(false, false, 1));
        assert!(should_suppress_engine_chase(false, false, -1));
        assert!(should_suppress_engine_chase(true, false, 0));
        assert!(should_suppress_engine_chase(false, true, 0));
    }

    #[test]
    fn camera_drive_maths_and_slots_match_selfcheck() {
        let t = |rx: f32, ry: f32, f: f32, s: f32| tenths(heading_deg(rx, ry, f, s));
        assert_eq!(t(1.0, 0.0, 1.0, 0.0), 900);
        assert_eq!(t(1.0, 0.0, -1.0, 0.0), 2700);
        assert_eq!(t(1.0, 0.0, 0.0, 1.0), 0);
        assert_eq!(t(1.0, 0.0, 0.0, -1.0), 1800);
        assert_eq!(t(1.0, 0.0, 1.0, 1.0), 450);
        assert_eq!(t(0.0, 1.0, 1.0, 0.0), 1800);
        assert_eq!(tenths(slew(350.0, 10.0, 540.0, 0.01)), 3554);
        assert_eq!(tenths(slew(10.0, 350.0, 540.0, 0.01)), 46);
        assert_eq!(slew(10.0, 350.0, 0.0, 0.01), 350.0);
        assert_eq!(slew(90.0, 270.0, 540.0, 1.0), 270.0);
        assert_eq!(forward_slots(false, true, 0, 1), (0, 1));
        assert_eq!(forward_slots(true, true, 0, 1), (0, 1));
        assert_eq!(forward_slots(false, true, 1, 0), (1, 0));
        assert_eq!(forward_slots(true, true, 1, 0), (1, 0));
        assert_eq!(forward_slots(false, true, 1, 1), (1, 1));
        assert_eq!(forward_slots(true, true, 1, 1), (1, 1));
        assert_eq!(forward_slots(false, false, 0, 0), (1, 0));
        assert_eq!(forward_slots(true, false, 0, 0), (0, 0));
        assert_eq!(forward_slots(true, false, 0, 0), (0, 0));
        assert_eq!(forward_slots(false, false, 1, 1), (1, 0));

        assert_eq!(round_ties_even_f32(2.5), 2.0);
        assert_eq!(round_ties_even_f32(3.5), 4.0);
        assert_eq!(round_ties_even_f32(-2.5), -2.0);
        assert_eq!(round_ties_even_f32(-3.5), -4.0);
    }
}
