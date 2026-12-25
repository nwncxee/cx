//! The Steam Audio mixer's pure pieces (docs/audio.md): the distance curves, the engine's variance draw, the NWN ->
//! Steam Audio axes and the listener frame, the resampler, the shelf and low-pass, capture with its gated loudness,
//! the duplicate and lockstep rules, the ring's lead, the underwater bus filter and the bus compressor's law.
//! No state, no I/O, no allocation outside [`decode_pcm`]: `cx_host::services::world::sound_core` owns both.

use alloc::vec::Vec;

use crate::math::{
    cos_f32, exp_f32, fmod_pos_f64, log10_f64, pow_f32, sin_f32, sqrt_f32,
};
use crate::services::sound::{CATEGORIES, pow10_f32};

/// Sound categories, in `CxaConfig::cat_gain_db` order: ambient loops, footsteps, combat, spells, voices, the rest.
pub const CAT_AMBIENT: usize = 0;
pub const CAT_FOOTSTEPS: usize = 1;
pub const CAT_COMBAT: usize = 2;
pub const CAT_SPELLS: usize = 3;
pub const CAT_VOICES: usize = 4;
pub const CAT_OTHER: usize = 5;
const _: () = assert!(CAT_OTHER + 1 == CATEGORIES);

/// The ring's capacity in frames. The render runs ahead of OpenAL on its own thread, so a slow frame is absorbed
/// instead of heard.
pub const RING_FRAMES: i32 = 32;
/// OpenAL Soft mixes at most this many samples in one pass (`BufferLineSize`, core/bufferline.h, 1.25.2).
pub const MIX_PASS: i32 = 1024;
pub const MAX_SLOTS: usize = 64;
pub const MAX_BLOBS: usize = 256;
/// Voices that may carry a per-source reflection simulation at once.
pub const MAX_REFL: usize = 4;
pub const MAX_ORDER: i32 = 2;
pub const MAX_AMBI: usize = ((MAX_ORDER + 1) * (MAX_ORDER + 1)) as usize;
pub const MAX_BUS_CH: usize = 8;
/// The reflection effects stay this long whatever "Reverb length" says. The convolution reads the effect's size, not
/// the frame's irSize, but the effect swaps its FIR with the simulator's on every IR update (steam-audio 4.8.1,
/// overlap_save_convolution_effect.cpp:234), so a later, longer effect would read past the shorter FIRs left behind.
pub const MAX_DURATION: f32 = 2.0;
/// The pathing bake's probe budget per area.
pub const MAX_PROBES: i32 = 1500;
/// The simulation traces from this far above a sound's position: the engine places a sound at its object's feet,
/// on the floor, where the floor (and a chest's own box) occluded it -- 35 dB off a sound in the open.
pub const SIM_LIFT: f32 = 1.0;
/// The character's ears above its position, as the engine's own listener has them (`UpdateSoundEngine`).
pub const EAR_HEIGHT: f32 = 1.8;
/// prioritygroups.2da row 17, `Player_Footsteps`: `PlayFootstep`'s group for the local player only (others take 16/18).
pub const GROUP_OWN_STEPS: i32 = 17;
/// The player's own footsteps sit under the ears: straight below, HRTF's notches colour them and place them
/// "somewhere", and up close the direct sound dominates the room. Half the spatial blend, half the room send.
pub const OWN_STEPS_BLEND: f32 = 0.5;
pub const OWN_STEPS_SEND: f32 = 0.5;
/// The bus compressor's threshold, -12 dBFS.
pub const COMP_THRESHOLD: f32 = 0.2512;

const TAU: f32 = 6.283_185_3;

#[inline]
pub fn clampf(x: f32, a: f32, b: f32) -> f32 {
    if x < a {
        a
    } else if x > b {
        b
    } else {
        x
    }
}

#[inline]
pub fn db2lin(db: f32) -> f32 {
    pow10_f32(db / 20.0)
}

/// NWN world (x east, y north, z up) -> Steam Audio (x right, y up, -z ahead): the same right-handed basis.
#[inline]
pub fn ipl_of(n: [f32; 3]) -> [f32; 3] {
    [n[0], n[2], -n[1]]
}

/// The attenuation curve. 0 is what the engine asks OpenAL for (`AL_LINEAR_DISTANCE_CLAMPED`, reference 1 m, the
/// authored MinVolumeDist as the far end); 1 is -6 dB per doubling from the authored near radius (the
/// MaxVolumeDist that never reached AL), faded to silence over the last stretch of the far radius so a sound the
/// engine is about to cull does not pop out.
pub fn dist_gain(curve: i32, d: f32, near_d: f32, far_d: f32, rolloff: f32, taper: f32) -> f32 {
    let near_d = if near_d <= 0.0 { 1.0 } else { near_d };
    let far_d = if far_d <= 1.0 { 1.0 + 1e-3 } else { far_d };
    if curve == 0 {
        let dc = clampf(d, 1.0, far_d);
        return clampf(1.0 - (dc - 1.0) / (far_d - 1.0), 0.0, 1.0);
    }
    let dc = if d > near_d { d } else { near_d };
    let mut g = near_d / (near_d + rolloff * (dc - near_d));
    let t0 = taper * far_d;
    if taper < 1.0 && d > t0 && far_d > t0 {
        let x = clampf((d - t0) / (far_d - t0), 0.0, 1.0);
        g *= 1.0 - x * x * (3.0 - 2.0 * x);
    }
    clampf(g, 0.0, 1.0)
}

/// xorshift32; a zero state reseeds.
#[inline]
pub fn xs32(s: &mut u32) -> u32 {
    let mut x = *s;
    x ^= x << 13;
    x ^= x >> 17;
    x ^= x << 5;
    *s = if x != 0 { x } else { 0x9e37_79b9 };
    *s
}

/// Uniform in `[0, 1)`.
#[inline]
pub fn urand(s: &mut u32) -> f32 {
    (xs32(s) >> 8) as f32 * (1.0 / 16_777_216.0)
}

/// `CExoSoundSourceInternal::Play`'s own draw (@0x679590), which the OpenAL backend computes and never uses: half
/// the time down by up to v/2, half the time up by up to v.
pub fn variance_pitch(v: f32, s: &mut u32) -> f32 {
    if v <= 0.0 {
        return 1.0;
    }
    if xs32(s) & 1 != 0 { 1.0 + urand(s) * v } else { 1.0 - urand(s) * 0.5 * v }
}

#[inline]
fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

#[inline]
fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

#[inline]
fn len(a: [f32; 3]) -> f32 {
    sqrt_f32(dot(a, a))
}

/// Unit direction from the listener to the source in the listener's frame (x right, y up, -z ahead), from NWN
/// world vectors. Straight ahead when the source sits on the listener.
pub fn rel_dir(src: [f32; 3], lp: [f32; 3], at: [f32; 3], up: [f32; 3]) -> [f32; 3] {
    const AHEAD: [f32; 3] = [0.0, 0.0, -1.0];
    let d = [src[0] - lp[0], src[1] - lp[1], src[2] - lp[2]];
    let mut r = cross(at, up);
    let rl = len(r);
    if rl < 1e-6 {
        return AHEAD;
    }
    r = [r[0] / rl, r[1] / rl, r[2] / rl];
    let u = cross(r, at);
    let ul = len(u);
    let al = len(at);
    if ul < 1e-6 || al < 1e-6 {
        return AHEAD;
    }
    let x = dot(d, r);
    let y = dot(d, u) / ul;
    let z = -dot(d, at) / al;
    let l = sqrt_f32(x * x + y * y + z * z);
    if l < 1e-4 {
        return AHEAD;
    }
    [x / l, y / l, z / l]
}

/// Where the simulation listens from: the character's ears. The engine's listener stands a sixth of the way from
/// them to the camera, which in a tunnel is inside the wall or over the ceiling -- every sound then came through
/// masonry, by where the camera hung. Without a character (or a finite place for it) it is the engine's listener.
pub fn sim_ear(character: Option<[f32; 3]>, engine: [f32; 3]) -> [f32; 3] {
    match character {
        Some([x, y, z]) if x.is_finite() && y.is_finite() && z.is_finite() => [x, y, z + EAR_HEIGHT],
        _ => engine,
    }
}

/// The listener as Steam Audio's coordinate space (every vector already in Steam Audio's axes), orthonormalised.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct ListenerFrame {
    pub right: [f32; 3],
    pub up: [f32; 3],
    pub ahead: [f32; 3],
    pub origin: [f32; 3],
}

/// [`ListenerFrame`] from NWN world vectors; a degenerate pair faces north with z up.
pub fn listener_frame(lp: [f32; 3], at: [f32; 3], up: [f32; 3]) -> ListenerFrame {
    let mut r = cross(at, up);
    let rl = len(r);
    let al = len(at);
    if rl < 1e-6 || al < 1e-6 {
        return ListenerFrame {
            right: ipl_of([1.0, 0.0, 0.0]),
            up: ipl_of([0.0, 0.0, 1.0]),
            ahead: ipl_of([0.0, 1.0, 0.0]),
            origin: ipl_of(lp),
        };
    }
    let a = [at[0] / al, at[1] / al, at[2] / al];
    r = [r[0] / rl, r[1] / rl, r[2] / rl];
    let u = cross(r, a);
    ListenerFrame { right: ipl_of(r), up: ipl_of(u), ahead: ipl_of(a), origin: ipl_of(lp) }
}

/// Catmull-Rom between samples; a looping voice wraps, a one-shot reads silence past its ends. `pos` is not
/// negative.
#[inline]
pub fn sample_at(p: &[f32], looped: bool, pos: f64) -> f32 {
    let n = p.len() as i64;
    if n == 0 {
        return 0.0;
    }
    let i = pos as i64;
    let t = (pos - i as f64) as f32;
    let mut s = [0.0f32; 4];
    let mut k = 0;
    while k < 4 {
        let mut j = i - 1 + k as i64;
        if looped {
            j %= n;
            if j < 0 {
                j += n;
            }
            s[k] = p[j as usize];
        } else {
            s[k] = if j < 0 || j >= n { 0.0 } else { p[j as usize] };
        }
        k += 1;
    }
    s[1] + 0.5
        * t
        * (s[2] - s[0]
            + t * (2.0 * s[0] - 5.0 * s[1] + 4.0 * s[2] - s[3] + t * (3.0 * (s[1] - s[2]) + s[3] - s[0])))
}

/// A transposed direct-form II biquad: coefficients and its two state words.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct Biquad {
    pub b0: f32,
    pub b1: f32,
    pub b2: f32,
    pub a1: f32,
    pub a2: f32,
    pub z1: f32,
    pub z2: f32,
}

impl Biquad {
    pub const ZERO: Biquad = Biquad { b0: 0.0, b1: 0.0, b2: 0.0, a1: 0.0, a2: 0.0, z1: 0.0, z2: 0.0 };

    /// RBJ high shelf, slope 1. Leaves the state alone.
    pub fn design_shelf(&mut self, fs: f32, f0: f32, gain_db: f32) {
        let a = pow10_f32(gain_db / 40.0);
        let w = 2.0 * 3.141_592_65 * f0 / fs;
        let (c, s) = (cos_f32(w), sin_f32(w));
        let alpha = s / 2.0 * sqrt_f32(2.0);
        let sa = 2.0 * sqrt_f32(a) * alpha;
        let a0 = (a + 1.0) - (a - 1.0) * c + sa;
        self.b0 = a * ((a + 1.0) + (a - 1.0) * c + sa) / a0;
        self.b1 = -2.0 * a * ((a - 1.0) + (a + 1.0) * c) / a0;
        self.b2 = a * ((a + 1.0) + (a - 1.0) * c - sa) / a0;
        self.a1 = 2.0 * ((a - 1.0) - (a + 1.0) * c) / a0;
        self.a2 = ((a + 1.0) - (a - 1.0) * c - sa) / a0;
    }

    /// RBJ 2nd-order Butterworth low-pass (Q = 1/sqrt(2)); leaves the state alone so cutoff sweeps stay click-free.
    pub fn design_lowpass(&mut self, fs: f32, f0: f32) {
        let fc = clampf(f0, 80.0, fs * 0.45);
        let w = 2.0 * 3.141_592_65 * fc / fs;
        let (c, s) = (cos_f32(w), sin_f32(w));
        let alpha = s * 0.707_106_78;
        let a0 = 1.0 + alpha;
        self.b0 = 0.5 * (1.0 - c) / a0;
        self.b1 = (1.0 - c) / a0;
        self.b2 = self.b0;
        self.a1 = -2.0 * c / a0;
        self.a2 = (1.0 - alpha) / a0;
    }

    #[inline]
    pub fn run(&mut self, x: f32) -> f32 {
        let y = self.b0 * x + self.z1;
        self.z1 = self.b1 * x - self.a1 * y + self.z2;
        self.z2 = self.b2 * x - self.a2 * y;
        y
    }

    #[inline]
    pub fn clear(&mut self) {
        self.z1 = 0.0;
        self.z2 = 0.0;
    }
}

/// prioritygroups.2da row -> category.
pub fn cat_of(group: i32) -> usize {
    match group {
        2..=5 => CAT_AMBIENT,
        16..=18 => CAT_FOOTSTEPS,
        12 | 13 => CAT_COMBAT,
        10 | 11 => CAT_SPELLS,
        6 | 7 | 14 | 15 => CAT_VOICES,
        _ => CAT_OTHER,
    }
}

/// prioritygroups.2da's chat rows, whose length the game reads for timing: never pitched.
#[inline]
pub fn pitch_exempt(group: i32) -> bool {
    group == 6 || group == 7
}

/// Gain toward a category's loudness target, a fraction `strength` of the way, never more than 12 dB.
#[inline]
pub fn norm_db(loud_db: f32, target_db: f32, strength: f32) -> f32 {
    if loud_db <= -100.0 {
        return 0.0;
    }
    clampf((target_db - loud_db) * strength, -12.0, 12.0)
}

/// Two copies of one sound whose read positions are within `tol` samples play in lockstep: their waveforms add
/// in amplitude (4 copies +12 dB). A loop's positions compare around the wrap.
pub fn lockstep(a: f64, b: f64, frames: i32, looped: bool, tol: f64) -> bool {
    let mut d = if a > b { a - b } else { b - a };
    if looped && frames > 0 {
        let f = frames as f64;
        d = fmod_pos_f64(d, f);
        if d > f - d {
            d = f - d;
        }
    }
    d < tol
}

/// Frames of lead for a device period in samples: two passes of the mixer, each at least one [`MIX_PASS`] long, so
/// the ring survives one callback landing while the render is between frames. One frame of capacity stays free: a
/// reader mid-frame must not be overwritten.
pub fn ring_lead(frame: i32, period: i32) -> i32 {
    let pass = if period > MIX_PASS { period } else { MIX_PASS };
    let lead = ((2 * pass as i64 + frame as i64 - 1) / frame as i64) as i32;
    if lead > RING_FRAMES - 1 { RING_FRAMES - 1 } else { lead }
}

/// The engine's one-shot sample formats (`PlaySourceOn3DVoice`'s `alBufferData` calls).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum PcmFormat {
    Mono8,
    Mono16,
    Stereo8,
    Stereo16,
}

/// A captured sound: mono float in [-1, 1], its gated loudness and a content key.
#[derive(Clone, Debug, PartialEq)]
pub struct Pcm {
    pub samples: Vec<f32>,
    pub rate: i32,
    pub loud_db: f32,
    pub key: u64,
}

/// 128 MiB PCM ceiling (~12 min of 48 kHz stereo 16-bit).
pub const MAX_PCM_BYTES: usize = 128 * 1024 * 1024;

/// One of the engine's four formats to mono float, with a gated loudness (the mean power of the 50 ms blocks within
/// 30 dB of the loudest, so a tail of silence does not read as a quiet sound) and a content key (the same sound
/// decodes to the same bytes every play). `None` for an empty, oversized or rate-less buffer.
pub fn decode_pcm(fmt: PcmFormat, data: &[u8], rate: i32) -> Option<Pcm> {
    let (ch, bytes) = match fmt {
        PcmFormat::Mono8 => (1usize, 1usize),
        PcmFormat::Mono16 => (1, 2),
        PcmFormat::Stereo8 => (2, 1),
        PcmFormat::Stereo16 => (2, 2),
    };
    if data.is_empty() || data.len() > MAX_PCM_BYTES || rate <= 0 {
        return None;
    }
    let frames = data.len() / (ch * bytes);
    if frames == 0 || frames > i32::MAX as usize {
        return None;
    }
    let mut p: Vec<f32> = Vec::new();
    if p.try_reserve_exact(frames).is_err() {
        return None;
    }
    let mut i = 0;
    while i < frames {
        let mut acc = 0.0f32;
        let mut c = 0;
        while c < ch {
            let at = (i * ch + c) * bytes;
            acc += if bytes == 1 {
                (data[at] as f32 - 128.0) / 128.0
            } else {
                i16::from_le_bytes([data[at], data[at + 1]]) as f32 / 32768.0
            };
            c += 1;
        }
        p.push(acc / ch as f32);
        i += 1;
    }
    let block = if rate / 20 > 0 { (rate / 20) as usize } else { 1 };
    let nb = (frames - 1) / block + 1;
    let (mut peak, mut sum, mut kept) = (0.0f64, 0.0f64, 0usize);
    let mut pass = 0;
    while pass < 2 {
        let mut k = 0;
        while k < nb {
            let start = k * block;
            let end = if frames - start < block { frames } else { start + block };
            let mut e = 0.0f64;
            for v in &p[start..end] {
                e += (*v as f64) * (*v as f64);
            }
            e /= (end - start) as f64;
            if pass == 0 {
                if e > peak {
                    peak = e;
                }
            } else if e >= peak * 0.001 {
                sum += e;
                kept += 1;
            }
            k += 1;
        }
        pass += 1;
    }
    let loud_db = if kept > 0 && sum > 0.0 { (10.0 * log10_f64(sum / kept as f64)) as f32 } else { -120.0 };
    let mut h = 14_695_981_039_346_656_037u64 ^ frames as u64 ^ ((rate as u64) << 32);
    let step = if frames / 64 > 0 { frames / 64 } else { 1 };
    let mut i = 0;
    while i < frames {
        h = (h ^ p[i].to_bits() as u64).wrapping_mul(1_099_511_628_211);
        i += step;
    }
    Some(Pcm { samples: p, rate, loud_db, key: h })
}

/// Underwater camera dulling, one channel of the bus: a 24 dB/oct cascaded Butterworth low-pass whose cutoff and
/// make-down gain follow `u` (0 dry .. 1 submerged). The caller smooths `u` with [`underwater_smooth`].
pub fn underwater_channel(row: &mut [f32], rate: i32, u: f32, lp1: &mut Biquad, lp2: &mut Biquad) {
    let uc = clampf(u, 0.0, 1.0);
    let fc = 18000.0 * pow_f32(300.0 / 18000.0, pow_f32(uc, 0.72));
    let gain = 1.0 - 0.28 * uc;
    lp1.design_lowpass(rate as f32, fc);
    lp2.design_lowpass(rate as f32, fc);
    for v in row.iter_mut() {
        *v = lp2.run(lp1.run(*v)) * gain;
    }
}

/// Steps the smoothed underwater amount toward `target` over a 35 ms time constant for a frame of `n` samples.
/// Returns `(smoothed, active)`: inactive means the bus passes untouched and the filters' state should be cleared
/// when `smoothed` was not already zero.
pub fn underwater_smooth(smooth: f32, target: f32, n: i32, rate: i32) -> (f32, bool) {
    let k = 1.0 - exp_f32(-(n as f32) / (0.035 * rate as f32));
    let u = smooth + (target - smooth) * k;
    if u < 1e-4 && target < 1e-4 { (u, false) } else { (u, true) }
}

/// How much of a voice's room send survives its occlusion (1 in sight .. 0 fully behind geometry). The room's IR is
/// traced from the listener, so it knows nothing of the wall between them and the sound: a hidden sound that
/// excited the room at full level rang louder than its own muffled direct path. A floor stays, for what leaks
/// through and around.
#[inline]
pub fn room_send_occlusion(occlusion: f32) -> f32 {
    0.3 + 0.7 * clampf(occlusion, 0.0, 1.0)
}

/// Delays `buf` by `line.len()` samples through the ring `line` (read position `pos`, kept between calls). An empty
/// line passes the signal untouched.
pub fn delay_line(line: &mut [f32], pos: &mut usize, buf: &mut [f32]) {
    if line.is_empty() {
        return;
    }
    let mut p = if *pos < line.len() { *pos } else { 0 };
    for s in buf.iter_mut() {
        let out = line[p];
        line[p] = *s;
        *s = out;
        p += 1;
        if p == line.len() {
            p = 0;
        }
    }
    *pos = p;
}

/// The bus compressor's wanted gain for a sample peak: unity under -12 dBFS, 3:1 above.
#[inline]
pub fn compressor_want(peak: f32) -> f32 {
    if peak > COMP_THRESHOLD { pow_f32(peak / COMP_THRESHOLD, 1.0 / 3.0 - 1.0) } else { 1.0 }
}

/// One-pole coefficient `1 - e^(-n / (seconds * rate))` for a step of `n` samples.
#[inline]
pub fn smooth_k(n: f32, seconds: f32, rate: f32) -> f32 {
    1.0 - exp_f32(-n / (seconds * rate))
}

/// The looping voices' drift low-pass cutoff, wandering 8..16 kHz with the gain drift's phase.
#[inline]
pub fn drift_cutoff(lfo_phase: f32) -> f32 {
    11300.0 * pow_f32(2.0, 0.5 * sin_f32(lfo_phase * 0.7))
}

/// Advances an LFO phase by `rate_hz` over `n` samples, wrapped once past a turn.
#[inline]
pub fn lfo_advance(phase: f32, rate_hz: f32, n: i32, rate: i32) -> f32 {
    let p = phase + TAU * rate_hz * n as f32 / rate as f32;
    if p > TAU { p - TAU } else { p }
}

/// An area's acoustic material: every scene triangle's absorption/scattering/transmission (Steam Audio's bands),
/// and how much longer and deeper its reverb runs than the knobs' (a hard, closed space rings past both).
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct AcMat {
    pub name: &'static str,
    pub absorption: [f32; 3],
    pub scattering: f32,
    pub transmission: [f32; 3],
    pub tail: f32,
    pub bounces: f32,
}

/// By the scene's material index. 0 is phonon.h's "generic"; 1 its "brick"; 2 bare rock, barely absorbing low and
/// rough (scattering), its highs dulled as a real cave's are (a bright rock tail rang like sheet metal, live) --
/// no phonon.h preset is that: its "rock" is 0.13/0.20/0.24, a softer surface than brick.
pub const AC_MATS: [AcMat; 3] = [
    AcMat { name: "generic", absorption: [0.10, 0.20, 0.30], scattering: 0.05, transmission: [0.100, 0.050, 0.030], tail: 1.0, bounces: 1.0 },
    AcMat { name: "masonry", absorption: [0.03, 0.04, 0.07], scattering: 0.05, transmission: [0.015, 0.015, 0.015], tail: 1.5, bounces: 2.0 },
    AcMat { name: "cave rock", absorption: [0.03, 0.06, 0.15], scattering: 0.70, transmission: [0.015, 0.002, 0.001], tail: 2.0, bounces: 3.0 },
];

/// The knobs as the installed scene's material stretches them: `(duration, bounces)`.
pub fn ac_tune(duration: f32, bounces: i32, mat: usize) -> (f32, i32) {
    let a = &AC_MATS[if mat < AC_MATS.len() { mat } else { 0 }];
    let d = duration * a.tail;
    (if d < MAX_DURATION { d } else { MAX_DURATION }, (bounces as f32 * a.bounces) as i32)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(a: f32, b: f32, e: f32) -> bool {
        (a - b).abs() <= e
    }

    /// Oracle: hand-worked values of the two curves (the engine's linear clamp from 1 m, and -6 dB per doubling).
    #[test]
    fn distance_curves() {
        assert!(near(dist_gain(0, 0.5, 3.0, 30.0, 1.0, 1.0), 1.0, 1e-5));
        assert!(near(dist_gain(0, 15.0, 3.0, 30.0, 1.0, 1.0), 1.0 - 14.0 / 29.0, 1e-5));
        assert_eq!(dist_gain(0, 40.0, 3.0, 30.0, 1.0, 1.0), 0.0);
        assert!(near(dist_gain(1, 2.0, 3.0, 30.0, 1.0, 1.0), 1.0, 1e-5));
        assert!(near(dist_gain(1, 6.0, 3.0, 30.0, 1.0, 1.0), 0.5, 1e-5));
        assert!(near(dist_gain(1, 15.0, 3.0, 30.0, 1.0, 1.0), 0.2, 1e-5));
        assert_eq!(dist_gain(1, 30.0, 3.0, 30.0, 1.0, 0.75), 0.0);
        // 22 m is before the taper's start at 22.5 m: the plain inverse curve, 3 / (3 + 19)
        assert!(near(dist_gain(1, 22.0, 3.0, 30.0, 1.0, 0.75), 3.0 / 22.0, 1e-6));
    }

    /// Oracle: the engine's range, [1 - v/2, 1 + v].
    #[test]
    fn variance_draw_spans_the_engines_range() {
        let mut rng = 7u32;
        let (mut lo, mut hi) = (9.0f32, 0.0f32);
        for _ in 0..20000 {
            let p = variance_pitch(0.3, &mut rng);
            lo = lo.min(p);
            hi = hi.max(p);
        }
        assert!(lo >= 0.85 - 1e-4 && lo < 0.86 && hi <= 1.3 + 1e-4 && hi > 1.29);
        assert_eq!(variance_pitch(0.0, &mut rng), 1.0);
    }

    /// Oracle: compass directions written by hand (facing north, east is right, north is ahead, up is up).
    #[test]
    fn axes_and_listener_frame() {
        assert_eq!(ipl_of([1.0, 2.0, 3.0]), [1.0, 3.0, -2.0]);
        let (lp, at, up) = ([10.0, 10.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]);
        let d = rel_dir([20.0, 10.0, 0.0], lp, at, up);
        assert!(near(d[0], 1.0, 1e-5) && near(d[1], 0.0, 1e-5) && near(d[2], 0.0, 1e-5));
        assert!(near(rel_dir([10.0, 20.0, 0.0], lp, at, up)[2], -1.0, 1e-5));
        assert!(near(rel_dir([10.0, 10.0, 5.0], lp, at, up)[1], 1.0, 1e-5));
        // facing east, the northern source is on the left
        assert!(near(rel_dir([10.0, 20.0, 0.0], lp, [1.0, 0.0, 0.0], up)[0], -1.0, 1e-5));
        assert_eq!(rel_dir(lp, lp, at, up), [0.0, 0.0, -1.0]);
        let cs = listener_frame(lp, at, up);
        assert!(near(cs.right[0], 1.0, 1e-5) && near(cs.up[1], 1.0, 1e-5) && near(cs.ahead[2], -1.0, 1e-5));
        assert_eq!(cs.origin, [10.0, 0.0, -10.0]);
        // a degenerate pair falls back to north with z up, the same basis
        assert_eq!(listener_frame(lp, [0.0, 0.0, 1.0], up), cs);
    }

    /// Oracle: by hand -- the engine's own 1.8 m over the character's feet, wherever the camera pulls its listener.
    #[test]
    fn the_simulation_listens_from_the_characters_head() {
        let engine = [13.0, 20.0, 4.5];
        assert_eq!(sim_ear(Some([10.0, 20.0, 1.0]), engine), [10.0, 20.0, 2.8]);
        assert_eq!(sim_ear(None, engine), engine);
        assert_eq!(sim_ear(Some([10.0, f32::NAN, 1.0]), engine), engine);
    }

    /// Oracle: a straight line, which a cubic through its samples reproduces exactly.
    #[test]
    fn resampler() {
        let ramp = [0.0, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0];
        assert!(near(sample_at(&ramp, false, 3.5), 3.5, 1e-5));
        assert!(near(sample_at(&ramp, true, 8.0), 0.0, 1e-5));
        assert_eq!(sample_at(&ramp, false, 20.0), 0.0);
        assert_eq!(sample_at(&[], true, 1.0), 0.0);
    }

    /// Oracle: a shelf's gain is 1 at DC and its design gain at Nyquist (-6 dB = 0.5012).
    #[test]
    fn shelf_leaves_dc_and_moves_nyquist() {
        let mut q = Biquad::ZERO;
        q.design_shelf(48000.0, 5000.0, -6.0);
        assert!(near((q.b0 + q.b1 + q.b2) / (1.0 + q.a1 + q.a2), 1.0, 1e-3));
        assert!(near((q.b0 - q.b1 + q.b2) / (1.0 - q.a1 + q.a2), 0.501_187_2, 1e-3));
    }

    /// Oracle: hand-built buffers (a constant 0.25 is -12.04 dB; unsigned 8-bit silence is 128).
    #[test]
    fn capture_decodes_and_measures() {
        let mut pcm = [0u8; 800];
        for i in 0..200 {
            pcm[i * 4..i * 4 + 2].copy_from_slice(&16384i16.to_le_bytes());
        }
        let b = decode_pcm(PcmFormat::Stereo16, &pcm, 1000).expect("stereo16 decodes");
        assert!(b.samples.len() == 200 && near(b.samples[0], 0.25, 1e-5));
        assert!(near(b.loud_db, -12.041_2, 0.01));
        assert_eq!(decode_pcm(PcmFormat::Stereo16, &pcm, 1000).expect("again").key, b.key);
        let m8 = decode_pcm(PcmFormat::Mono8, &[128, 255, 0, 128], 8000).expect("mono8 decodes");
        assert!(near(m8.samples[0], 0.0, 1e-6) && m8.samples[2] == -1.0);
        assert!(decode_pcm(PcmFormat::Mono16, &[], 8000).is_none());
        assert!(decode_pcm(PcmFormat::Mono16, &[0, 0], 0).is_none());
        // a sound is as loud as its loud part: a tail of silence four times its length does not quieten it
        let mut tail = [0u8; 2000];
        for i in 0..200 {
            tail[i * 2..i * 2 + 2].copy_from_slice(&8192i16.to_le_bytes());
        }
        let t = decode_pcm(PcmFormat::Mono16, &tail, 1000).expect("mono16 decodes");
        assert!(near(t.loud_db, -12.041_2, 0.01));
    }

    /// Oracle: literals.
    #[test]
    fn loudness_lockstep_and_categories() {
        assert!(near(norm_db(-30.0, -20.0, 0.5), 5.0, 1e-5) && near(norm_db(-60.0, -20.0, 1.0), 12.0, 1e-5));
        assert_eq!(norm_db(-120.0, -20.0, 1.0), 0.0);
        assert!(lockstep(100.0, 150.0, 1000, false, 100.0) && !lockstep(100.0, 400.0, 1000, false, 100.0));
        assert!(lockstep(990.0, 20.0, 1000, true, 100.0) && !lockstep(990.0, 20.0, 1000, false, 100.0));
        assert!(cat_of(3) == CAT_AMBIENT && cat_of(17) == CAT_FOOTSTEPS && cat_of(13) == CAT_COMBAT && cat_of(21) == CAT_OTHER);
        assert!(cat_of(10) == CAT_SPELLS && cat_of(14) == CAT_VOICES);
        assert!(pitch_exempt(6) && pitch_exempt(7) && !pitch_exempt(13));
    }

    /// Oracle: hand-worked literals (two mixer passes' worth of frames).
    #[test]
    fn ring_lead_is_two_mix_passes() {
        assert!(ring_lead(512, 480) == 4 && ring_lead(512, 1024) == 4);
        assert_eq!(ring_lead(512, 2048), 8);
        assert_eq!(ring_lead(1024, 1024), 2);
        assert_eq!(ring_lead(512, 1_000_000), 31);
    }

    /// Oracle: a 24 dB/oct low-pass at 300 Hz passes 100 Hz and takes 6 kHz down by far more than 36 dB.
    #[test]
    fn underwater_low_pass() {
        let peak = |hz: f32| {
            let mut buf = [0.0f32; 1024];
            for (n, v) in buf.iter_mut().enumerate() {
                *v = sin_f32(TAU * hz * n as f32 / 48000.0);
            }
            let (mut a, mut b) = (Biquad::ZERO, Biquad::ZERO);
            underwater_channel(&mut buf, 48000, 1.0, &mut a, &mut b);
            buf[512..].iter().fold(0.0f32, |m, v| m.max(v.abs()))
        };
        assert!(peak(100.0) > 0.65 && peak(6000.0) < 0.015);
        assert_eq!(underwater_smooth(0.0, 0.0, 512, 48000), (0.0, false));
        let (u, on) = underwater_smooth(0.0, 1.0, 512, 48000);
        assert!(on && u > 0.2 && u < 0.3);
    }

    /// Oracle: 3:1 above -12 dBFS, so a peak 12 dB over the threshold comes down by 8 dB.
    #[test]
    fn compressor_law() {
        assert_eq!(compressor_want(0.1), 1.0);
        assert!(near(compressor_want(1.0), 0.398_1, 2e-3));
    }

    /// Oracle: the material table's own multipliers, applied by hand.
    #[test]
    fn material_stretches_the_knobs() {
        assert_eq!(ac_tune(1.0, 16, 0), (1.0, 16));
        assert_eq!(ac_tune(1.0, 16, 1), (1.5, 32));
        assert_eq!(ac_tune(1.5, 16, 2), (2.0, 48));
        assert_eq!(ac_tune(1.0, 16, 9), (1.0, 16));
    }

    /// Oracle: by hand -- an impulse at sample 1 of the first block comes out at sample 1 + 3, across the block edge.
    #[test]
    fn the_delay_line_shifts_by_its_length_across_blocks() {
        let mut line = [0.0f32; 3];
        let mut pos = 0;
        let mut a = [0.0, 1.0, 0.0, 0.0];
        delay_line(&mut line, &mut pos, &mut a);
        assert_eq!(a, [0.0; 4]);
        let mut b = [0.0, 0.0, 0.0, 0.0];
        delay_line(&mut line, &mut pos, &mut b);
        assert_eq!(b, [1.0, 0.0, 0.0, 0.0]);
        let mut c = [0.5, 0.25];
        delay_line(&mut [], &mut pos, &mut c);
        assert_eq!(c, [0.5, 0.25], "no line, no delay");
    }

    /// Oracle: the two ends and the midpoint by hand: 0.3, 1.0, 0.3 + 0.35.
    #[test]
    fn an_occluded_voice_sends_less_to_the_room() {
        assert!((room_send_occlusion(0.0) - 0.3).abs() < 1e-6);
        assert!((room_send_occlusion(1.0) - 1.0).abs() < 1e-6);
        assert!((room_send_occlusion(0.5) - 0.65).abs() < 1e-6);
        assert!((room_send_occlusion(7.0) - 1.0).abs() < 1e-6);
    }
}
