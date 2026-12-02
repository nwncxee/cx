//! Pure-`no_std` trigonometry helpers and verified camera-drive decision logic (`CameraDriveService.cs`).

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

pub const WIRE_TENTHS: i32 = 3600;
const DEG_TO_RAD_F64: f64 = core::f64::consts::PI / 180.0;

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub(crate) fn abs_f32(x: f32) -> f32 {
    f32::from_bits(x.to_bits() & 0x7fff_ffff)
}

#[inline]
#[allow(dead_code)]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub(crate) fn min_f32(a: f32, b: f32) -> f32 {
    if a < b { a } else { b }
}

#[inline]
#[allow(dead_code)]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub(crate) fn max_f32(a: f32, b: f32) -> f32 {
    if a > b { a } else { b }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub(crate) fn clamp_f32(v: f32, lo: f32, hi: f32) -> f32 {
    if v < lo {
        lo
    } else if v > hi {
        hi
    } else {
        v
    }
}

/// Pure `no_std` `f64`-precision sine on finite inputs.
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub(crate) fn sin_f64(x: f64) -> f64 {
    if !x.is_finite() {
        return f64::NAN;
    }
    let tau = core::f64::consts::TAU;
    let pi = core::f64::consts::PI;
    let half_pi = core::f64::consts::FRAC_PI_2;
    let turns = x / tau;
    let turns_i = if turns >= 0.0 {
        (turns + 0.5) as i64 as f64
    } else {
        (turns - 0.5) as i64 as f64
    };
    let mut t = x - turns_i * tau;
    if t > half_pi {
        t = pi - t;
    } else if t < -half_pi {
        t = -pi - t;
    }
    let t2 = t * t;
    let mut sum = t;
    let mut term = t;
    let mut n = 1i32;
    while n <= 9 {
        let denom = ((2 * n) * (2 * n + 1)) as f64;
        term = -term * t2 / denom;
        sum += term;
        n += 1;
    }
    sum
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub(crate) fn sin_f32(rad: f32) -> f32 {
    sin_f64(rad as f64) as f32
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub(crate) fn cos_f32(rad: f32) -> f32 {
    sin_f64(rad as f64 + core::f64::consts::FRAC_PI_2) as f32
}

/// Pure `no_std` `sqrtf` using `f64` Newton-Raphson from `day_night::sqrt_f32` or direct bit seed.
#[inline]
#[allow(dead_code)]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub(crate) fn sqrt_f32(x: f32) -> f32 {
    crate::day_night::sqrt_f32(x)
}

/// Pure `no_std` `f64` `atan2(y, x)` using `pi/6` argument reduction (`|u| <= tan(pi/12) < 0.268`).
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub(crate) fn atan2_f32(y: f32, x: f32) -> f32 {
    let xf = x as f64;
    let yf = y as f64;
    if xf.is_nan() || yf.is_nan() {
        return f32::NAN;
    }
    if xf == 0.0 && yf == 0.0 {
        return 0.0;
    }
    let ax = if xf < 0.0 { -xf } else { xf };
    let ay = if yf < 0.0 { -yf } else { yf };
    let swap = ay > ax;
    let r = if swap { ax / ay } else { ay / ax };
    // atan(r) in [0, 1]: fold r > 0.267949 around pi/6
    const SQRT3: f64 = 1.732_050_807_568_877_2;
    const TAN_PI_12: f64 = 0.267_949_192_431_122_7;
    const FRAC_PI_6: f64 = 0.523_598_775_598_298_9;
    let (u, base) = if r > TAN_PI_12 {
        ((SQRT3 * r - 1.0) / (SQRT3 + r), FRAC_PI_6)
    } else {
        (r, 0.0)
    };
    let u2 = u * u;
    let mut sum = 0.0;
    let mut pow = u;
    let mut k = 0i32;
    while k < 10 {
        let coeff = if (k & 1) == 0 { 1.0 } else { -1.0 };
        sum += coeff * pow / ((2 * k + 1) as f64);
        pow *= u2;
        k += 1;
    }
    let mut q = base + sum;
    if swap {
        q = core::f64::consts::FRAC_PI_2 - q;
    }
    if xf < 0.0 {
        q = core::f64::consts::PI - q;
    }
    if yf < 0.0 {
        q = -q;
    }
    q as f32
}

/// Exact IEEE-754 round-half-to-even matching C# `MathF.Round(float)`.
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub(crate) fn round_ties_even_f32(x: f32) -> f32 {
    if !x.is_finite() {
        return x;
    }
    let ax = abs_f32(x);
    if ax >= 8_388_608.0 {
        return x;
    }
    let xd = x as f64;
    let trunc = xd as i64;
    let base = trunc as f64;
    let frac = if xd >= base { xd - base } else { base - xd };
    let rounded = if frac < 0.5 {
        trunc
    } else if frac > 0.5 {
        if x >= 0.0 { trunc + 1 } else { trunc - 1 }
    } else if trunc % 2 == 0 {
        trunc
    } else if x >= 0.0 {
        trunc + 1
    } else {
        trunc - 1
    };
    if rounded == 0 && x.is_sign_negative() {
        -0.0
    } else {
        rounded as f32
    }
}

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

#[cfg(test)]
mod tests {
    use super::*;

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
