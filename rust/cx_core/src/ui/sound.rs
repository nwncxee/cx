//! Verus-verified UI sound routing and deterministic `#![no_std]` mono 16-bit PCM synthesis
//! replacing stock NWN's smooching `gui_open`/`gui_close` cues with crisp, dry hardwood/slate
//! mechanical click cues tuned to match `gui_button`/`gui_check`/`gui_select`.

use alloc::vec;
use alloc::vec::Vec;

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SAMPLE_RATE: i32 = 44_100;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RES_TYPE_WAV: u16 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const KIND_BIF: u8 = 1;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CUE_NONE: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CUE_OPEN: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CUE_CLOSE: u8 = 2;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ACTION_PLAY_RAW: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ACTION_SUBSTITUTE_OPEN: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ACTION_SUBSTITUTE_CLOSE: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ACTION_SUPPRESS: u8 = 3;

pub const OPEN_SAMPLES: usize = 2469; // 56 ms @ 44.1 kHz
pub const CLOSE_SAMPLES: usize = 2205; // 50 ms @ 44.1 kHz

const OPEN_TARGET_PEAK: f64 = 0.58;
const CLOSE_TARGET_PEAK: f64 = 0.48;
const FADE_IN_SAMPLES: usize = 17; // 0.4 ms @ 44.1 kHz
const FADE_OUT_SAMPLES: usize = 352; // 8.0 ms @ 44.1 kHz
const DC_HIGHPASS_HZ: f64 = 180.0;
const BUTTERWORTH_Q: f64 = 0.707_106_781_186_547_6;

const OPEN_SEED: u32 = 0x5333_4F50; // "S3OP"
const CLOSE_SEED: u32 = 0x5333_434C; // "S3CL"
const NON_ZERO_XOR: u32 = 0x9E37_79B9;
const MANTISSA_MASK: u32 = 0x00FF_FFFF;
const MANTISSA_HALF: f64 = 8_388_608.0;

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        (b >= b'A' && b <= b'Z') ==> r == (b + 32) as u8,
        (b < b'A' || b > b'Z') ==> r == b,
))]
fn ascii_lower(b: u8) -> u8 {
    if b >= b'A' && b <= b'Z' { b + 32 } else { b }
}

/// Classify a GUI sound resref (ASCII case-insensitive) into `CUE_OPEN`, `CUE_CLOSE`, or `CUE_NONE`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == CUE_NONE || r == CUE_OPEN || r == CUE_CLOSE,
        (resref@.len() != 8 && resref@.len() != 9) ==> r == CUE_NONE,
))]
pub fn classify_ui_cue(resref: &[u8]) -> u8 {
    let n = resref.len();
    if n == 8 {
        if ascii_lower(resref[0]) == b'g'
            && ascii_lower(resref[1]) == b'u'
            && ascii_lower(resref[2]) == b'i'
            && ascii_lower(resref[3]) == b'_'
            && ascii_lower(resref[4]) == b'o'
            && ascii_lower(resref[5]) == b'p'
            && ascii_lower(resref[6]) == b'e'
            && ascii_lower(resref[7]) == b'n'
        {
            return CUE_OPEN;
        }
    } else if n == 9 {
        if ascii_lower(resref[0]) == b'g'
            && ascii_lower(resref[1]) == b'u'
            && ascii_lower(resref[2]) == b'i'
            && ascii_lower(resref[3]) == b'_'
            && ascii_lower(resref[4]) == b'c'
            && ascii_lower(resref[5]) == b'l'
            && ascii_lower(resref[6]) == b'o'
            && ascii_lower(resref[7]) == b's'
            && ascii_lower(resref[8]) == b'e'
        {
            return CUE_CLOSE;
        }
    }
    CUE_NONE
}

/// True when `CExoResMan` resolves the `.wav` from an override, hak, or NWSync rather than stock BIF.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures r <==> (winning_kind != 0 && winning_kind != KIND_BIF),
))]
pub fn has_content_override(winning_kind: u8) -> bool {
    winning_kind != 0 && winning_kind != KIND_BIF
}

/// Decide how a UI sound request routes: raw `PlayGuiSound`, synthesized PCM substitution, or silence.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        shutting_down ==> r == ACTION_SUPPRESS,
        (!shutting_down && cue != CUE_OPEN && cue != CUE_CLOSE) ==> r == ACTION_PLAY_RAW,
        (!shutting_down && (cue == CUE_OPEN || cue == CUE_CLOSE)
            && (use_stock || (winning_kind != 0 && winning_kind != KIND_BIF))) ==> r == ACTION_PLAY_RAW,
        (!shutting_down && cue == CUE_OPEN && !use_stock
            && (winning_kind == 0 || winning_kind == KIND_BIF) && shim_live) ==> r == ACTION_SUBSTITUTE_OPEN,
        (!shutting_down && cue == CUE_CLOSE && !use_stock
            && (winning_kind == 0 || winning_kind == KIND_BIF) && shim_live) ==> r == ACTION_SUBSTITUTE_CLOSE,
        (!shutting_down && (cue == CUE_OPEN || cue == CUE_CLOSE) && !use_stock
            && (winning_kind == 0 || winning_kind == KIND_BIF) && !shim_live) ==> r == ACTION_SUPPRESS,
))]
pub fn decide_ui_sound(
    cue: u8,
    winning_kind: u8,
    shim_live: bool,
    shutting_down: bool,
    use_stock: bool,
) -> u8 {
    if shutting_down {
        return ACTION_SUPPRESS;
    }
    if cue != CUE_OPEN && cue != CUE_CLOSE {
        return ACTION_PLAY_RAW;
    }
    if use_stock || has_content_override(winning_kind) {
        return ACTION_PLAY_RAW;
    }
    if !shim_live {
        return ACTION_SUPPRESS;
    }
    if cue == CUE_OPEN {
        ACTION_SUBSTITUTE_OPEN
    } else {
        ACTION_SUBSTITUTE_CLOSE
    }
}

#[cfg(not(verus_keep_ghost))]
fn cos_f64(x: f64) -> f64 {
    crate::camera::drive::sin_f64(x + core::f64::consts::FRAC_PI_2)
}

#[cfg(test)]
fn sqrt_f64(x: f64) -> f64 {
    if x <= 0.0 || !x.is_finite() {
        return if x == 0.0 { 0.0 } else { f64::NAN };
    }
    let bits = x.to_bits();
    let seed_bits = (bits >> 1) + (1023u64 << 51);
    let mut g = f64::from_bits(seed_bits);
    let mut i = 0;
    while i < 8 {
        g = 0.5 * (g + x / g);
        i += 1;
    }
    g
}

#[cfg(not(verus_keep_ghost))]
fn abs_f64(x: f64) -> f64 {
    if x < 0.0 { -x } else { x }
}

#[cfg(not(verus_keep_ghost))]
fn round_to_i16(s: f64) -> i16 {
    let clamped = if s < -1.0 {
        -1.0
    } else if s > 1.0 {
        1.0
    } else {
        s
    };
    let scaled = clamped * 32767.0;
    if scaled >= 0.0 {
        (scaled + 0.5) as i16
    } else {
        (scaled - 0.5) as i16
    }
}

#[cfg(not(verus_keep_ghost))]
struct Biquad {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
    x1: f64,
    x2: f64,
    y1: f64,
    y2: f64,
}

#[cfg(not(verus_keep_ghost))]
impl Biquad {
    fn new(b0: f64, b1: f64, b2: f64, a0: f64, a1: f64, a2: f64) -> Self {
        Self {
            b0: b0 / a0,
            b1: b1 / a0,
            b2: b2 / a0,
            a1: a1 / a0,
            a2: a2 / a0,
            x1: 0.0,
            x2: 0.0,
            y1: 0.0,
            y2: 0.0,
        }
    }

    fn band_pass(fc: f64, q: f64) -> Self {
        let w0 = core::f64::consts::TAU * fc / (SAMPLE_RATE as f64);
        let cw = cos_f64(w0);
        let sw = crate::camera::drive::sin_f64(w0);
        let a = sw / (2.0 * q);
        Self::new(a, 0.0, -a, 1.0 + a, -2.0 * cw, 1.0 - a)
    }

    fn high_pass(fc: f64, q: f64) -> Self {
        let w0 = core::f64::consts::TAU * fc / (SAMPLE_RATE as f64);
        let cw = cos_f64(w0);
        let sw = crate::camera::drive::sin_f64(w0);
        let a = sw / (2.0 * q);
        Self::new(
            (1.0 + cw) * 0.5,
            -(1.0 + cw),
            (1.0 + cw) * 0.5,
            1.0 + a,
            -2.0 * cw,
            1.0 - a,
        )
    }

    fn step(&mut self, x: f64) -> f64 {
        let y = self.b0 * x + self.b1 * self.x1 + self.b2 * self.x2
            - self.a1 * self.y1
            - self.a2 * self.y2;
        self.x2 = self.x1;
        self.x1 = x;
        self.y2 = self.y1;
        self.y1 = y;
        y
    }
}

#[cfg(not(verus_keep_ghost))]
struct NoiseRng {
    s: u32,
}

#[cfg(not(verus_keep_ghost))]
impl NoiseRng {
    fn new(seed: u32) -> Self {
        Self {
            s: if seed != 0 { seed } else { NON_ZERO_XOR },
        }
    }

    fn next_f64(&mut self) -> f64 {
        let mut x = self.s;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.s = if x != 0 { x } else { NON_ZERO_XOR };
        ((self.s & MANTISSA_MASK) as f64 / MANTISSA_HALF) - 1.0
    }
}

#[cfg(not(verus_keep_ghost))]
fn edge_fade(i: usize, n: usize) -> f64 {
    let mut g = 1.0;
    if FADE_IN_SAMPLES > 0 && i < FADE_IN_SAMPLES {
        g *= (i as f64) / (FADE_IN_SAMPLES as f64);
    }
    if FADE_OUT_SAMPLES > 0 && i >= n - FADE_OUT_SAMPLES {
        g *= ((n - 1 - i) as f64) / (FADE_OUT_SAMPLES as f64);
    }
    if g > 0.0 { g } else { 0.0 }
}

/// Synthesize the 56 ms window-open cue (crisp hardwood/slate mechanical unlatch click).
#[cfg(not(verus_keep_ghost))]
pub fn synthesize_open() -> Vec<i16> {
    synthesize(true)
}

/// Synthesize the 50 ms window-close cue (warm muted hardwood mechanical seat).
#[cfg(not(verus_keep_ghost))]
pub fn synthesize_close() -> Vec<i16> {
    synthesize(false)
}

#[cfg(not(verus_keep_ghost))]
fn synthesize(is_open: bool) -> Vec<i16> {
    let n = if is_open { OPEN_SAMPLES } else { CLOSE_SAMPLES };
    let mut buf = vec![0.0f64; n];
    let mut rng = NoiseRng::new(if is_open { OPEN_SEED } else { CLOSE_SEED });

    // Parallel high-Q inharmonic wood/slate resonators excited by a ~1.5 ms mallet impulse:
    // crisp dry mechanical impact with zero sustained broadband noise.
    let mut hp_dc = Biquad::high_pass(DC_HIGHPASS_HZ, BUTTERWORTH_Q);
    let mut peak = 0.0f64;
    let sr = SAMPLE_RATE as f64;

    if is_open {
        let mut r1 = [
            (Biquad::band_pass(1040.0, 7.5), 1.00),
            (Biquad::band_pass(1620.0, 8.0), 0.95),
            (Biquad::band_pass(2480.0, 7.0), 0.80),
            (Biquad::band_pass(3920.0, 5.5), 0.65),
            (Biquad::band_pass(5450.0, 4.5), 0.45),
        ];
        let mut r2 = [
            (Biquad::band_pass(1380.0, 8.5), 0.65),
            (Biquad::band_pass(2290.0, 8.0), 0.55),
            (Biquad::band_pass(4250.0, 5.0), 0.40),
        ];
        let t2_off = 0.012;
        for (i, slot) in buf.iter_mut().enumerate() {
            let t = (i as f64) / sr;
            let w1 = rng.next_f64();
            let w2 = rng.next_f64();
            let imp1 = (w1 + if i < 6 { 0.6 } else { 0.0 }) * crate::services::sound::exp_f64(-t * 1600.0);
            let dt = t - t2_off;
            let imp2 = if dt >= 0.0 {
                (w2 + if dt < 0.00015 { 0.4 } else { 0.0 })
                    * crate::services::sound::exp_f64(-dt * 1500.0)
            } else {
                0.0
            };
            let mut y = 0.0;
            for (b, g) in &mut r1 {
                y += b.step(imp1) * *g;
            }
            for (b, g) in &mut r2 {
                y += b.step(imp2) * *g;
            }
            let shaped = hp_dc.step(y) * edge_fade(i, n);
            *slot = shaped;
            let ay = abs_f64(shaped);
            if ay > peak {
                peak = ay;
            }
        }
    } else {
        let mut r1 = [
            (Biquad::band_pass(490.0, 6.5), 1.20),
            (Biquad::band_pass(860.0, 7.0), 0.95),
            (Biquad::band_pass(1420.0, 6.5), 0.65),
            (Biquad::band_pass(2380.0, 5.0), 0.35),
        ];
        let mut r2 = [
            (Biquad::band_pass(360.0, 6.0), 0.80),
            (Biquad::band_pass(680.0, 7.0), 0.55),
            (Biquad::band_pass(1190.0, 6.0), 0.30),
        ];
        let t2_off = 0.010;
        for (i, slot) in buf.iter_mut().enumerate() {
            let t = (i as f64) / sr;
            let w1 = rng.next_f64();
            let w2 = rng.next_f64();
            let imp1 = (w1 + if i < 6 { 0.6 } else { 0.0 }) * crate::services::sound::exp_f64(-t * 1600.0);
            let dt = t - t2_off;
            let imp2 = if dt >= 0.0 {
                (w2 + if dt < 0.00015 { 0.4 } else { 0.0 })
                    * crate::services::sound::exp_f64(-dt * 1500.0)
            } else {
                0.0
            };
            let mut y = 0.0;
            for (b, g) in &mut r1 {
                y += b.step(imp1) * *g;
            }
            for (b, g) in &mut r2 {
                y += b.step(imp2) * *g;
            }
            let shaped = hp_dc.step(y) * edge_fade(i, n);
            *slot = shaped;
            let ay = abs_f64(shaped);
            if ay > peak {
                peak = ay;
            }
        }
    }

    let target_peak = if is_open { OPEN_TARGET_PEAK } else { CLOSE_TARGET_PEAK };
    let gain = if peak > 1e-9 { target_peak / peak } else { 0.0 };

    let mut pcm = Vec::with_capacity(n);
    for &sample in &buf {
        pcm.push(round_to_i16(sample * gain));
    }
    pcm
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classify_case_insensitive_open_close_only() {
        assert_eq!(classify_ui_cue(b"gui_open"), CUE_OPEN);
        assert_eq!(classify_ui_cue(b"GUI_OPEN"), CUE_OPEN);
        assert_eq!(classify_ui_cue(b"Gui_Open"), CUE_OPEN);
        assert_eq!(classify_ui_cue(b"gui_close"), CUE_CLOSE);
        assert_eq!(classify_ui_cue(b"GUI_CLOSE"), CUE_CLOSE);
        assert_eq!(classify_ui_cue(b"gui_button"), CUE_NONE);
        assert_eq!(classify_ui_cue(b"gui_select"), CUE_NONE);
        assert_eq!(classify_ui_cue(b"gui_open2"), CUE_NONE);
        assert_eq!(classify_ui_cue(b""), CUE_NONE);
    }

    #[test]
    fn decide_ui_sound_matrix() {
        assert!(!has_content_override(0));
        assert!(!has_content_override(KIND_BIF));
        assert!(has_content_override(2));
        assert!(has_content_override(3));
        assert!(has_content_override(5));

        assert_eq!(decide_ui_sound(CUE_OPEN, KIND_BIF, true, true, false), ACTION_SUPPRESS);
        assert_eq!(decide_ui_sound(CUE_OPEN, KIND_BIF, true, true, true), ACTION_SUPPRESS);
        assert_eq!(decide_ui_sound(CUE_NONE, KIND_BIF, true, true, false), ACTION_SUPPRESS);
        assert_eq!(decide_ui_sound(CUE_NONE, KIND_BIF, false, false, false), ACTION_PLAY_RAW);
        assert_eq!(decide_ui_sound(CUE_OPEN, KIND_BIF, true, false, false), ACTION_SUBSTITUTE_OPEN);
        assert_eq!(decide_ui_sound(CUE_CLOSE, KIND_BIF, true, false, false), ACTION_SUBSTITUTE_CLOSE);
        assert_eq!(decide_ui_sound(CUE_OPEN, 0, true, false, false), ACTION_SUBSTITUTE_OPEN);
        assert_eq!(decide_ui_sound(CUE_OPEN, 3, true, false, false), ACTION_PLAY_RAW);
        assert_eq!(decide_ui_sound(CUE_CLOSE, 5, true, false, false), ACTION_PLAY_RAW);
        assert_eq!(decide_ui_sound(CUE_OPEN, KIND_BIF, false, false, false), ACTION_SUPPRESS);
        assert_eq!(decide_ui_sound(CUE_CLOSE, KIND_BIF, false, false, false), ACTION_SUPPRESS);
        assert_eq!(decide_ui_sound(CUE_OPEN, KIND_BIF, true, false, true), ACTION_PLAY_RAW);
        assert_eq!(decide_ui_sound(CUE_CLOSE, KIND_BIF, true, false, true), ACTION_PLAY_RAW);
        assert_eq!(decide_ui_sound(CUE_OPEN, KIND_BIF, false, false, true), ACTION_PLAY_RAW);
        assert_eq!(decide_ui_sound(CUE_CLOSE, 0, false, false, true), ACTION_PLAY_RAW);
    }

    fn check_cue_wave(pcm: &[i16], expected_len: usize) {
        assert_eq!(pcm.len(), expected_len);
        let mut peak = 0i32;
        let mut sum_sq = 0.0f64;
        for &s in pcm {
            let a = (s as i32).abs();
            if a > peak {
                peak = a;
            }
            let f = (s as f64) / 32768.0;
            sum_sq += f * f;
        }
        let rms = sqrt_f64(sum_sq / (pcm.len() as f64));
        let peak_norm = (peak as f64) / 32768.0;
        assert!(
            (0.40..=0.65).contains(&peak_norm),
            "peak out of crisp unclipped GUI band: {peak_norm}"
        );
        assert!(
            (0.035..=0.095).contains(&rms),
            "RMS out of subtle GUI band: {rms}"
        );
        assert_eq!(pcm[0], 0, "leading sample must be zero");
        assert!(
            (pcm[pcm.len() - 1] as i32).abs() <= 2,
            "trailing sample must be quiet: {}",
            pcm[pcm.len() - 1]
        );
    }

    #[test]
    fn synthesized_open_and_close_are_deterministic_distinct_and_clean() {
        let open = synthesize_open();
        let close = synthesize_close();
        check_cue_wave(&open, OPEN_SAMPLES);
        check_cue_wave(&close, CLOSE_SAMPLES);
        assert_eq!(open, synthesize_open());
        assert_eq!(close, synthesize_close());
        assert_ne!(&open[..CLOSE_SAMPLES], &close[..]);
    }
}
