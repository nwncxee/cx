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
    // The processor's root has the bits of the one below for every number in this range (all of them were compared). What is smaller comes out a
    // little greater there, and no number for infinity, as it always has.
    #[cfg(target_arch = "x86_64")]
    if (f32::MIN_POSITIVE..f32::INFINITY).contains(&x) {
        use core::arch::x86_64::{_mm_cvtss_f32, _mm_set_ss, _mm_sqrt_ss};
        // SAFETY: every x86-64 processor has SSE.
        return unsafe { _mm_cvtss_f32(_mm_sqrt_ss(_mm_set_ss(x))) };
    }
    if x <= 0.0 {
        0.0
    } else {
        sqrt_f64(x as f64) as f32
    }
}

/// An angle within a quarter of a turn of nought that has the sine of `x`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
fn within_a_quarter(x: f64) -> f64 {
    let tau = core::f64::consts::TAU;
    let pi = core::f64::consts::PI;
    let half_pi = core::f64::consts::FRAC_PI_2;
    let turns = x / tau;
    let turns_i = if turns >= 0.0 {
        (turns + 0.5) as i64 as f64
    } else {
        (turns - 0.5) as i64 as f64
    };
    let t = x - turns_i * tau;
    if t > half_pi {
        pi - t
    } else if t < -half_pi {
        -pi - t
    } else {
        t
    }
}

/// Pure `#![no_std]` `f64`-precision sine on finite inputs.
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn sin_f64(x: f64) -> f64 {
    if !x.is_finite() {
        return f64::NAN;
    }
    let t = within_a_quarter(x);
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

/// `x` rounded, or nothing when it lies so near the middle between two that one worked out another way could fall on the other side.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
fn rounded(x: f64) -> Option<f32> {
    const MIDDLE: u64 = 1 << 28;
    const NEAR: u64 = 64;
    let past = x.to_bits() & (2 * MIDDLE - 1);
    if past.wrapping_sub(MIDDLE - NEAR) <= 2 * NEAR { None } else { Some(x as f32) }
}

/// [`sin_f64`] rounded, to the same bits. Its nine terms hang on each other by nine divisions; here they are factors and go side by side.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
fn sin_rounded(x: f64) -> f32 {
    /// One over the faculty of 3, 5 and so on to 19, every other one below nought.
    const K: [f64; 9] = {
        let (mut k, mut by, mut n) = ([0.0; 9], 1.0, 0);
        while n < 9 {
            by *= -(((2 * n + 2) * (2 * n + 3)) as f64);
            k[n] = 1.0 / by;
            n += 1;
        }
        k
    };
    let t = within_a_quarter(x);
    if !(t > -2.0 && t < 2.0) {
        // (no number, or one of so many turns that they cannot be counted)
        return sin_f64(x) as f32;
    }
    let z = t * t;
    let z2 = z * z;
    let z4 = z2 * z2;
    let low = (K[0] + K[1] * z) + (K[2] + K[3] * z) * z2;
    let high = (K[4] + K[5] * z) + (K[6] + K[7] * z) * z2 + K[8] * z4;
    rounded(t + t * z * (low + high * z4)).unwrap_or_else(|| sin_f64(x) as f32)
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn sin_f32(rad: f32) -> f32 {
    sin_rounded(rad as f64)
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn cos_f32(rad: f32) -> f32 {
    sin_rounded(rad as f64 + core::f64::consts::FRAC_PI_2)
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
        let half = (1.0 - cx) * 0.5;
        // (the processor's root may be another in its last bit)
        #[cfg(target_arch = "x86_64")]
        {
            use core::arch::x86_64::{_mm_cvtsd_f64, _mm_set_sd, _mm_sqrt_pd};
            // SAFETY: every x86-64 processor has SSE2.
            let root = unsafe { _mm_cvtsd_f64(_mm_sqrt_pd(_mm_set_sd(half))) };
            if let Some(angle) = rounded(2.0 * asin_small_f64(root)) {
                return angle;
            }
        }
        (2.0 * asin_small_f64(sqrt_f64(half))) as f32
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

/// Pure `#![no_std]` natural logarithm in `f64`: `x = m * 2^e` with `m` in `[sqrt(1/2), sqrt(2))`, then the
/// `atanh` series of `(m - 1) / (m + 1)`. NaN for a negative or NaN input, `-inf` for zero.
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn ln_f64(x: f64) -> f64 {
    if x.is_nan() || x < 0.0 {
        return f64::NAN;
    }
    if x == 0.0 {
        return f64::NEG_INFINITY;
    }
    if x.is_infinite() {
        return f64::INFINITY;
    }
    let mut bits = x.to_bits();
    let mut e = ((bits >> 52) & 0x7ff) as i64;
    if e == 0 {
        // subnormal: scale into the normal range first
        bits = (x * 4_503_599_627_370_496.0).to_bits();
        e = ((bits >> 52) & 0x7ff) as i64 - 52;
    }
    let mut m = f64::from_bits((bits & 0x000f_ffff_ffff_ffff) | (1023u64 << 52));
    let mut k = e - 1023;
    if m > core::f64::consts::SQRT_2 {
        m *= 0.5;
        k += 1;
    }
    let s = (m - 1.0) / (m + 1.0);
    let s2 = s * s;
    let mut term = s;
    let mut sum = s;
    let mut n = 3i32;
    while n <= 25 {
        term *= s2;
        sum += term / (n as f64);
        n += 2;
    }
    2.0 * sum + (k as f64) * core::f64::consts::LN_2
}

/// Pure `#![no_std]` `e^x` in `f64`, range-reduced by `ln 2` (the same reduction as [`exp_f32`], at `f64` width).
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn exp_f64(x: f64) -> f64 {
    if x.is_nan() {
        return f64::NAN;
    }
    if x > 709.78 {
        return f64::INFINITY;
    }
    if x < -745.13 {
        return 0.0;
    }
    const LN2_HI: f64 = 6.931_471_803_691_238_164_90e-01;
    const LN2_LO: f64 = 1.908_214_929_270_587_700_02e-10;
    let kd = x * core::f64::consts::LOG2_E;
    let k = if kd >= 0.0 { (kd + 0.5) as i64 } else { (kd - 0.5) as i64 };
    let kf = k as f64;
    let r = (x - kf * LN2_HI) - kf * LN2_LO;
    let mut sum = 1.0f64;
    let mut term = 1.0f64;
    let mut i = 1i32;
    while i <= 13 {
        term *= r / (i as f64);
        sum += term;
        i += 1;
    }
    if k >= -1022 && k <= 1023 {
        sum * f64::from_bits(((k + 1023) as u64) << 52)
    } else if k < -1022 {
        let k2 = (k + 512).max(-1022);
        (sum * f64::from_bits(((-512i64 + 1023) as u64) << 52)) * f64::from_bits(((k2 + 1023) as u64) << 52)
    } else {
        f64::INFINITY
    }
}

/// Pure `#![no_std]` `x^y` for `x >= 0` (C's `powf` on that domain): `0^y` is 0 for a positive `y`, `x^0` is 1.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn pow_f32(x: f32, y: f32) -> f32 {
    if y == 0.0 {
        return 1.0;
    }
    if x.is_nan() || y.is_nan() || x < 0.0 {
        return f32::NAN;
    }
    if x == 0.0 {
        return if y > 0.0 { 0.0 } else { f32::INFINITY };
    }
    exp_f64((y as f64) * ln_f64(x as f64)) as f32
}

/// Pure `#![no_std]` base-10 logarithm in `f64`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn log10_f64(x: f64) -> f64 {
    ln_f64(x) * core::f64::consts::LOG10_E
}

/// `x - y * trunc(x / y)` for a non-negative `x` and a positive `y` (C's `fmod` on that domain), exact while
/// the quotient fits an `i64`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn fmod_pos_f64(x: f64, y: f64) -> f64 {
    if !(y > 0.0) || !(x >= 0.0) || !x.is_finite() {
        return 0.0;
    }
    if x < y {
        return x;
    }
    let q = (x / y) as i64;
    let mut r = x - (q as f64) * y;
    if r < 0.0 {
        r += y;
    }
    if r >= y {
        r -= y;
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The same number by its bits. Which bits "no number" has is not laid down, and Miri throws dice for them; the processor has always the same.
    fn same(a: f32, b: f32) -> bool {
        a.to_bits() == b.to_bits() || cfg!(miri) && a.is_nan() && b.is_nan()
    }

    /// What the processor says is what the general way comes to, at every size of number and at both ends of where it is asked.
    #[test]
    fn the_processors_root_has_the_same_bits() {
        let ends = [1, 0x007f_ffff, 0x0080_0000, 0x7f7f_ffff, 0x7f80_0000, 0x7fc0_0000, 0x8000_0000, 0xbf80_0000];
        for x in (0..0x7f80_0000).step_by(if cfg!(miri) { 9_999_991 } else { 9973 }).chain(ends).map(f32::from_bits) {
            let general = if x <= 0.0 { 0.0 } else { sqrt_f64(f64::from(x)) as f32 };
            assert!(same(sqrt_f32(x), general), "{x:e}");
        }
    }

    /// Each has the bits of the long way, which every number there is was compared for once; here some of every size are.
    #[test]
    fn what_goes_side_by_side_has_the_same_bits() {
        // (the first two are the only ones whose cosine is another when it is rounded so near the middle)
        let ends = [0x3a54_4395, 0xba54_4395, 0x6061_5cf6, 0xe061_5cf6, 0x7f7f_ffff, 0x7f80_0000, 0xff80_0000, 0x7fc0_0000, 0x3f80_0000, 0xbf80_0000];
        for x in (0..u32::MAX).step_by(if cfg!(miri) { 19_999_999 } else { 19_937 }).chain(ends).map(f32::from_bits) {
            let (wide, quarter) = (f64::from(x), core::f64::consts::FRAC_PI_2);
            assert!(same(sin_f32(x), sin_f64(wide) as f32), "the sine of {x:e}");
            assert!(same(cos_f32(x), sin_f64(wide + quarter) as f32), "the cosine of {x:e}");
            let to = clamp_f32(x, 0.0, 1.0);
            if to > 0.5 {
                let long = 2.0 * asin_small_f64(sqrt_f64((1.0 - f64::from(to)) * 0.5));
                assert_eq!(acos_f32(to).to_bits(), (long as f32).to_bits(), "the arc cosine of {to:e}");
            }
        }
    }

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

    /// Oracle: closed-form values (ln e = 1, ln 2, 2^10, 10^-0.3 from a table, log10 of powers of ten).
    #[test]
    fn logarithm_power_and_remainder() {
        assert!((ln_f64(core::f64::consts::E) - 1.0).abs() < 1e-14);
        assert!((ln_f64(2.0) - core::f64::consts::LN_2).abs() < 1e-15);
        assert!((ln_f64(1.0e-300) - (-690.775_527_898_213_7)).abs() < 1e-9);
        assert!(ln_f64(0.0) == f64::NEG_INFINITY && ln_f64(-1.0).is_nan());
        assert!((exp_f64(1.0) - core::f64::consts::E).abs() < 1e-14);
        assert!((pow_f32(2.0, 10.0) - 1024.0).abs() < 1e-3);
        assert!((pow_f32(10.0, -0.3) - 0.501_187_2).abs() < 1e-6);
        assert!((pow_f32(0.25, 0.5) - 0.5).abs() < 1e-7);
        assert_eq!(pow_f32(0.0, 0.72), 0.0);
        assert_eq!(pow_f32(7.0, 0.0), 1.0);
        assert!((log10_f64(1000.0) - 3.0).abs() < 1e-13);
        assert!((log10_f64(0.0625) - (-1.204_119_982_655_924_8)).abs() < 1e-13);
        assert!((fmod_pos_f64(1030.5, 1000.0) - 30.5).abs() < 1e-12);
        assert_eq!(fmod_pos_f64(3.0, 8.0), 3.0);
        assert_eq!(fmod_pos_f64(16.0, 8.0), 0.0);
    }
}
