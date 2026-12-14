//! Pure `#![no_std]` IEEE-754 scalar math primitives (external to Verus).

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

const PI: f32 = core::f32::consts::PI;

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn abs_f32(x: f32) -> f32 {
    f32::from_bits(x.to_bits() & 0x7fff_ffff)
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn min_f32(a: f32, b: f32) -> f32 {
    if a < b { a } else { b }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn max_f32(a: f32, b: f32) -> f32 {
    if a > b { a } else { b }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn clamp_f32(v: f32, lo: f32, hi: f32) -> f32 {
    if v < lo {
        lo
    } else if v > hi {
        hi
    } else {
        v
    }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn copy_sign_f32(mag: f32, sign: f32) -> f32 {
    f32::from_bits((mag.to_bits() & 0x7fff_ffff) | (sign.to_bits() & 0x8000_0000))
}

/// IEEE-754 single-precision floor matching `MathF.Floor` in `#![no_std]`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn floor_f32(x: f32) -> f32 {
    if !x.is_finite() || x >= 8_388_608.0 || x <= -8_388_608.0 {
        return x;
    }
    let trunc = (x as i32) as f32;
    if x < trunc { trunc - 1.0 } else { trunc }
}

/// IEEE-754 single-precision ceiling matching `MathF.Ceiling` in `#![no_std]`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn ceil_f32(x: f32) -> f32 {
    if !x.is_finite() {
        x
    } else {
        -floor_f32(-x)
    }
}

/// Exact IEEE-754 round-half-to-even matching C# `MathF.Round(float)`.
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn round_ties_even_f32(x: f32) -> f32 {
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

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn ieee_remainder_f32(x: f32, y: f32) -> f32 {
    x - y * round_ties_even_f32(x / y)
}

#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn sqrt_f64(x: f64) -> f64 {
    if x <= 0.0 {
        return 0.0;
    }
    let xf = x as f32;
    let mut g = f32::from_bits((xf.to_bits() >> 1) + 0x1fc0_0000) as f64;
    if g <= 0.0 {
        g = x;
    }
    for _ in 0..5 {
        g = 0.5 * (g + x / g);
    }
    g
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn sqrt_f32(x: f32) -> f32 {
    if x <= 0.0 {
        0.0
    } else {
        sqrt_f64(x as f64) as f32
    }
}

/// Pure `#![no_std]` `f64`-precision sine on finite inputs.
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn sin_f64(x: f64) -> f64 {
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
pub fn sin_f32(rad: f32) -> f32 {
    sin_f64(rad as f64) as f32
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn cos_f32(rad: f32) -> f32 {
    sin_f64(rad as f64 + core::f64::consts::FRAC_PI_2) as f32
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn tan_f32(x: f32) -> f32 {
    let c = cos_f32(x);
    if abs_f32(c) < 1e-12 {
        if sin_f32(x) >= 0.0 { 1e12 } else { -1e12 }
    } else {
        sin_f32(x) / c
    }
}

/// Pure `#![no_std]` `f64` `atan2(y, x)` using `pi/6` argument reduction (`|u| <= tan(pi/12) < 0.268`).
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn atan2_f32(y: f32, x: f32) -> f32 {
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

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn asin_f32(x: f32) -> f32 {
    let clamped = clamp_f32(x, -1.0, 1.0);
    if clamped >= 1.0 {
        PI * 0.5
    } else if clamped <= -1.0 {
        -PI * 0.5
    } else {
        atan2_f32(clamped, sqrt_f32(max_f32(0.0, 1.0 - clamped * clamped)))
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external_body)]
fn asin_small_f64(z: f64) -> f64 {
    let z2 = z * z;
    let mut term = z;
    let mut sum = z;
    let mut n = 1.0;
    while n <= 9.0 {
        let num = (2.0 * n - 1.0) * (2.0 * n - 1.0);
        let den = (2.0 * n) * (2.0 * n + 1.0);
        term *= z2 * (num / den);
        sum += term;
        n += 1.0;
    }
    sum
}

#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn acos_f32(x: f32) -> f32 {
    const PI64: f64 = core::f64::consts::PI;
    const FRAC_PI_2: f64 = core::f64::consts::FRAC_PI_2;
    let cx = if x <= -1.0 {
        -1.0
    } else if x >= 1.0 {
        1.0
    } else {
        x as f64
    };
    if cx < 0.0 {
        (PI64 - (acos_f32((-cx) as f32) as f64)) as f32
    } else if cx <= 0.5 {
        (FRAC_PI_2 - asin_small_f64(cx)) as f32
    } else {
        (2.0 * asin_small_f64(sqrt_f64((1.0 - cx) * 0.5))) as f32
    }
}

/// Pure `#![no_std]` `e^x` using range reduction `x = k * ln(2) + r` in `f64`.
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn exp_f32(x: f32) -> f32 {
    let xd = x as f64;
    if xd.is_nan() {
        return f32::NAN;
    }
    if xd > 89.0 {
        return f32::INFINITY;
    }
    if xd < -104.0 {
        return 0.0;
    }
    const LN2: f64 = core::f64::consts::LN_2;
    const INV_LN2: f64 = core::f64::consts::LOG2_E;
    let kf = xd * INV_LN2;
    let k = if kf >= 0.0 {
        (kf + 0.5) as i32
    } else {
        (kf - 0.5) as i32
    };
    let r = xd - (k as f64) * LN2;
    let mut sum = 1.0;
    let mut term = 1.0;
    let mut n = 1i32;
    while n <= 12 {
        term *= r / (n as f64);
        sum += term;
        n += 1;
    }
    let scaled = if k >= 0 {
        sum * f64::from_bits(((1023 + k) as u64) << 52)
    } else if k > -1023 {
        sum * f64::from_bits(((1023 + k) as u64) << 52)
    } else {
        0.0
    };
    scaled as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scalar_identities_hold() {
        assert_eq!(abs_f32(-3.5), 3.5);
        assert_eq!(floor_f32(-1.2), -2.0);
        assert_eq!(ceil_f32(-1.2), -1.0);
        assert_eq!(round_ties_even_f32(2.5), 2.0);
        assert_eq!(round_ties_even_f32(3.5), 4.0);
        assert!((sqrt_f32(9.0) - 3.0).abs() < 1e-6);
        assert!((sin_f32(core::f32::consts::FRAC_PI_2) - 1.0).abs() < 1e-6);
        assert!((cos_f32(0.0) - 1.0).abs() < 1e-6);
        assert!((acos_f32(0.0) - core::f32::consts::FRAC_PI_2).abs() < 1e-6);
        assert!((asin_f32(1.0) - core::f32::consts::FRAC_PI_2).abs() < 1e-6);
        assert!((exp_f32(0.0) - 1.0).abs() < 1e-6);
    }
}
