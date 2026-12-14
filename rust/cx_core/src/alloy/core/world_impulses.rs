use crate::math::{abs_f32, atan2_f32, clamp_f32, exp_f32, floor_f32, max_f32, min_f32, sqrt_f32};

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

use super::content_stage::ac_to_ascii_lower;
use super::types::*;

// ===========================================================================
// 4. Verus-Verified WorldImpulses Integer / Ring-Slot Logic
// ===========================================================================

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
const fn wrap_mul_u32(a: u32, b: u32) -> u32 {
    a.wrapping_mul(b)
}

/// Case-insensitive ASCII FNV-1a 32-bit model hash (`WorldImpulses.ModelHash`): `0` for empty,
/// never `0` for non-empty (maps `0` -> `1`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(h =>
    ensures
        name.len() == 0 ==> h == 0u32,
        name.len() > 0 ==> h != 0u32,
))]
pub fn ac_imp_model_hash(name: &[u8]) -> u32 {
    let n = name.len();
    if n == 0 {
        return 0;
    }
    let mut h: u32 = 2_166_136_261;
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([i <= n, n == name.len()]);
            verus_builtin::decreases(n - i);
        });
        let c = ac_to_ascii_lower(name[i]) as u32;
        h = wrap_mul_u32(h ^ c, 16_777_619);
        i += 1;
    }
    if h == 0 {
        1
    } else {
        h
    }
}

/// Murmur3 32-bit finalizer mix (`WorldImpulses.HashPhase` integer core).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures r <= 0x00FF_FFFFu32,
))]
pub fn ac_imp_hash_phase_u24(seed: u32) -> u32 {
    let mut x = seed;
    x ^= x >> 16;
    x = wrap_mul_u32(x, 0x7FEB_352D);
    x ^= x >> 15;
    x = wrap_mul_u32(x, 0x846C_A68B);
    x ^= x >> 16;
    let r = x & 0x00FF_FFFFu32;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((x & 0x00FF_FFFFu32) <= 0x00FF_FFFFu32) by (bit_vector);
    }
    r
}

/// Choose a shockwave ring slot: first dead slot if any exists, else `oldest_idx` clamped to `< IMP_MAX_SLOTS`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(slot =>
    ensures
        slot < IMP_MAX_SLOTS,
        live[slot as int] == 0 || forall|k: int| 0 <= k < IMP_MAX_SLOTS as int ==> live[k] != 0,
))]
pub fn ac_imp_pick_wave_slot(live: &[u8; IMP_MAX_SLOTS], oldest_idx: usize) -> usize {
    let mut i: usize = 0;
    while i < IMP_MAX_SLOTS {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= IMP_MAX_SLOTS,
                forall|k: int| 0 <= k < i as int ==> live[k] != 0,
            ]);
            verus_builtin::decreases(IMP_MAX_SLOTS - i);
        });
        if live[i] == 0 {
            return i;
        }
        i += 1;
    }
    if oldest_idx < IMP_MAX_SLOTS {
        oldest_idx
    } else {
        0
    }
}

/// Choose a wake capsule ring slot: first dead slot, else `oldest_same` if valid, else `oldest_any` clamped.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(slot =>
    ensures
        slot < IMP_MAX_SLOTS,
        live[slot as int] == 0 || forall|k: int| 0 <= k < IMP_MAX_SLOTS as int ==> live[k] != 0,
))]
pub fn ac_imp_pick_wake_slot(
    live: &[u8; IMP_MAX_SLOTS],
    oldest_same: i32,
    oldest_any: usize,
) -> usize {
    let mut i: usize = 0;
    while i < IMP_MAX_SLOTS {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= IMP_MAX_SLOTS,
                forall|k: int| 0 <= k < i as int ==> live[k] != 0,
            ]);
            verus_builtin::decreases(IMP_MAX_SLOTS - i);
        });
        if live[i] == 0 {
            return i;
        }
        i += 1;
    }
    if oldest_same >= 0 && (oldest_same as usize) < IMP_MAX_SLOTS {
        oldest_same as usize
    } else if oldest_any < IMP_MAX_SLOTS {
        oldest_any
    } else {
        0
    }
}

/// Scene/frame transition action for `WorldImpulses.Frame`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(act =>
    ensures
        (cur_scene != req_scene) ==> act == IMP_FRAME_CLEAR_AND_STEP,
        (cur_scene == req_scene && cur_seq == req_frame) ==> act == IMP_FRAME_SKIP,
        (cur_scene == req_scene && cur_seq != req_frame) ==> act == IMP_FRAME_STEP,
        act <= IMP_FRAME_CLEAR_AND_STEP,
))]
pub const fn ac_imp_frame_action(
    cur_scene: u32,
    cur_seq: i32,
    req_scene: u32,
    req_frame: i32,
) -> u8 {
    if cur_scene != req_scene {
        IMP_FRAME_CLEAR_AND_STEP
    } else if cur_seq == req_frame {
        IMP_FRAME_SKIP
    } else {
        IMP_FRAME_STEP
    }
}

/// Count live slots in an 8-slot impulse ring.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(n =>
    ensures n <= IMP_MAX_SLOTS as u32,
))]
pub fn ac_imp_count_live(live: &[u8; IMP_MAX_SLOTS]) -> u32 {
    let mut n: u32 = 0;
    let mut i: usize = 0;
    while i < IMP_MAX_SLOTS {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([i <= IMP_MAX_SLOTS, n <= i as u32]);
            verus_builtin::decreases(IMP_MAX_SLOTS - i);
        });
        if live[i] != 0 {
            n += 1;
        }
        i += 1;
    }
    n
}

/// Compute safe pack output capacity `min(IMP_MAX_SLOTS, a, b, c, d, e)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(cap =>
    ensures
        cap <= IMP_MAX_SLOTS,
        cap <= a && cap <= b && cap <= c && cap <= d && cap <= e,
))]
pub const fn ac_imp_pack_cap(a: usize, b: usize, c: usize, d: usize, e: usize) -> usize {
    let mut m = IMP_MAX_SLOTS;
    if a < m {
        m = a;
    }
    if b < m {
        m = b;
    }
    if c < m {
        m = c;
    }
    if d < m {
        m = d;
    }
    if e < m {
        m = e;
    }
    m
}

/// Bit in `uImpCounts.w` marking packed wake `slot` as a walking-creature wake.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(bit =>
    requires slot < IMP_MAX_SLOTS,
    ensures
        bit != 0i32,
        (bit & IMP_FLAG_AIR_WAVES) == 0i32,
))]
pub const fn ac_imp_walker_wake_bit(slot: usize) -> i32 {
    let bit = 1i32 << (IMP_FLAG_WALKER_WAKE_SHIFT + slot as u32);
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(
            (1i32 << (8u32 + (slot as u32))) != 0i32
                && ((1i32 << (8u32 + (slot as u32))) & 1i32) == 0i32
        ) by (bit_vector)
            requires (slot as u32) < 8u32;
    }
    bit
}

// ===========================================================================
// 7. NaN/Inf-Guarded WorldImpulses Physics Core (`WorldImpulses.cs`)
// ===========================================================================

/// Evaluated shockwave envelope (`WorldImpulses.WaveEnvelope`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct WaveEnvelopeOut {
    pub r_front: f32,
    pub cavity: f32,
    pub crest: f32,
    pub glow: f32,
}

/// Outcome of `imp_blast`, telling C# whether to sample walkmesh reach for a slot.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct BlastOutcome {
    pub action: u8,
    pub slot: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub center: [f32; 3],
    pub reach_max_dist: f32,
}

/// Heavy combat hit wave request emitted by `imp_combat_hit`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct HeavyWaveReq {
    pub emit_wave: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
    pub radius: f32,
    pub strength: f32,
}

/// std140-packed `ImpulseBlock` matching `cx_impulses.glsl` & C# `ImpulseBlock` byte-for-byte.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct ImpulseBlockRaw {
    pub counts: [i32; 4],
    pub scale: [f32; 4],
    pub wave_pos: [[f32; 4]; IMP_MAX_SLOTS],
    pub wave_param: [[f32; 4]; IMP_MAX_SLOTS],
    pub wave_tint: [[f32; 4]; IMP_MAX_SLOTS],
    pub wave_reach_a: [[f32; 4]; IMP_MAX_SLOTS],
    pub wave_reach_b: [[f32; 4]; IMP_MAX_SLOTS],
    pub prev_wave_pos: [[f32; 4]; IMP_MAX_SLOTS],
    pub prev_wave_param: [[f32; 4]; IMP_MAX_SLOTS],
    pub wake_start: [[f32; 4]; IMP_MAX_SLOTS],
    pub wake_end: [[f32; 4]; IMP_MAX_SLOTS],
    pub wake_tint: [[f32; 4]; IMP_MAX_SLOTS],
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
impl Default for ImpulseBlockRaw {
    fn default() -> Self {
        Self {
            counts: [0; 4],
            scale: [0.0; 4],
            wave_pos: [[0.0; 4]; IMP_MAX_SLOTS],
            wave_param: [[0.0; 4]; IMP_MAX_SLOTS],
            wave_tint: [[0.0; 4]; IMP_MAX_SLOTS],
            wave_reach_a: [[0.0; 4]; IMP_MAX_SLOTS],
            wave_reach_b: [[0.0; 4]; IMP_MAX_SLOTS],
            prev_wave_pos: [[0.0; 4]; IMP_MAX_SLOTS],
            prev_wave_param: [[0.0; 4]; IMP_MAX_SLOTS],
            wake_start: [[0.0; 4]; IMP_MAX_SLOTS],
            wake_end: [[0.0; 4]; IMP_MAX_SLOTS],
            wake_tint: [[0.0; 4]; IMP_MAX_SLOTS],
        }
    }
}

/// Complete fixed-size POD state of `WorldImpulses` (zero heap allocations, hot-path safe).
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct WorldImpulsesCore {
    pub scene: u32,
    pub seq: i32,
    pub births: u32,
    pub prev_wave_count: i32,
    pub frame_managed: u8,
    pub any_waves: u8,
    pub any_wakes: u8,
    pub _pad0: u8,
    pub _pad1: u32,
    pub total_blasts: i64,
    pub total_wakes: i64,
    pub total_combat: i64,

    pub center: [[f32; 3]; IMP_MAX_SLOTS],
    pub target_r: [f32; IMP_MAX_SLOTS],
    pub elapsed: [f32; IMP_MAX_SLOTS],
    pub phase: [f32; IMP_MAX_SLOTS],
    pub glow_scale: [f32; IMP_MAX_SLOTS],
    pub strength: [f32; IMP_MAX_SLOTS],
    pub tint: [[f32; 3]; IMP_MAX_SLOTS],
    pub reach_a: [[f32; 4]; IMP_MAX_SLOTS],
    pub reach_b: [[f32; 4]; IMP_MAX_SLOTS],
    pub source_obj: [u32; IMP_MAX_SLOTS],
    pub source_model: [u32; IMP_MAX_SLOTS],
    pub live: [u8; IMP_MAX_SLOTS],

    pub prev_wave_pos: [[f32; 4]; IMP_MAX_SLOTS],
    pub prev_wave_param: [[f32; 4]; IMP_MAX_SLOTS],

    pub wake_start: [[f32; 3]; IMP_MAX_SLOTS],
    pub wake_end: [[f32; 3]; IMP_MAX_SLOTS],
    pub wake_radius: [f32; IMP_MAX_SLOTS],
    pub wake_age: [f32; IMP_MAX_SLOTS],
    pub wake_life: [f32; IMP_MAX_SLOTS],
    pub wake_crest: [f32; IMP_MAX_SLOTS],
    pub wake_strength: [f32; IMP_MAX_SLOTS],
    pub wake_tint: [[f32; 3]; IMP_MAX_SLOTS],
    pub wake_kind: [u8; IMP_MAX_SLOTS],
    pub wake_live: [u8; IMP_MAX_SLOTS],
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
impl Default for WorldImpulsesCore {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
fn finite3(v: [f32; 3]) -> bool {
    v[0].is_finite() && v[1].is_finite() && v[2].is_finite()
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
fn finite2(v: [f32; 2]) -> bool {
    v[0].is_finite() && v[1].is_finite()
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
fn sanitize_clamp(v: f32, lo: f32, hi: f32, default_val: f32) -> f32 {
    if v.is_finite() {
        clamp_f32(v, lo, hi)
    } else {
        default_val
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
fn linearize_tint(srgb: [f32; 3]) -> [f32; 3] {
    let r = if srgb[0].is_finite() {
        max_f32(srgb[0], 0.0)
    } else {
        0.0
    };
    let g = if srgb[1].is_finite() {
        max_f32(srgb[1], 0.0)
    } else {
        0.0
    };
    let b = if srgb[2].is_finite() {
        max_f32(srgb[2], 0.0)
    } else {
        0.0
    };
    [r * r, g * g, b * b]
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
fn has_finite_tint(srgb: [f32; 3]) -> bool {
    (srgb[0].is_finite() && srgb[0] > 1e-3)
        || (srgb[1].is_finite() && srgb[1] > 1e-3)
        || (srgb[2].is_finite() && srgb[2] > 1e-3)
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn ln_f64_pos(x: f64) -> f64 {
    let bits = x.to_bits();
    let mut e = ((bits >> 52) & 0x7FF) as i32 - 1023;
    let mut m = f64::from_bits((bits & 0x000F_FFFF_FFFF_FFFF) | (1023u64 << 52));
    if m > core::f64::consts::SQRT_2 {
        m *= 0.5;
        e += 1;
    }
    let y = (m - 1.0) / (m + 1.0);
    let y2 = y * y;
    let mut term = y;
    let mut sum = y;
    let mut k = 3.0;
    while k <= 15.0 {
        term *= y2;
        sum += term / k;
        k += 2.0;
    }
    2.0 * sum + (e as f64) * core::f64::consts::LN_2
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn exp_f64_inner(xd: f64) -> f64 {
    if xd > 700.0 {
        return f64::INFINITY;
    }
    if xd < -740.0 {
        return 0.0;
    }
    let kf = xd * core::f64::consts::LOG2_E;
    let k = if kf >= 0.0 {
        (kf + 0.5) as i32
    } else {
        (kf - 0.5) as i32
    };
    let r = xd - (k as f64) * core::f64::consts::LN_2;
    let mut sum = 1.0;
    let mut term = 1.0;
    let mut n = 1i32;
    while n <= 14 {
        term *= r / (n as f64);
        sum += term;
        n += 1;
    }
    if k > -1023 && k < 1024 {
        sum * f64::from_bits(((1023 + k) as u64) << 52)
    } else if k >= 1024 {
        f64::INFINITY
    } else {
        0.0
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn pow_065_f32(u: f32) -> f32 {
    if !u.is_finite() || u <= 0.0 {
        return 0.0;
    }
    if u == 1.0 {
        return 1.0;
    }
    exp_f64_inner(0.65 * ln_f64_pos(u as f64)) as f32
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
fn smooth_step_f32(e0: f32, e1: f32, x: f32) -> f32 {
    let t = clamp_f32((x - e0) / max_f32(e1 - e0, 1e-6), 0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
fn lane8(a: [f32; 4], b: [f32; 4], k: usize) -> f32 {
    match k {
        0 => a[0],
        1 => a[1],
        2 => a[2],
        3 => a[3],
        4 => b[0],
        5 => b[1],
        6 => b[2],
        _ => b[3],
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn sample_reach(a: [f32; 4], b: [f32; 4], dx: f32, dy: f32) -> f32 {
    if dx * dx + dy * dy < 1e-8 {
        return a[0];
    }
    let mut ang = atan2_f32(dy, dx);
    if ang < 0.0 {
        ang += core::f32::consts::TAU;
    }
    let f = ang * (8.0 / core::f32::consts::TAU);
    let fl = floor_f32(f);
    let k0 = ((fl as i32) & 7) as usize;
    let k1 = (k0 + 1) & 7;
    let t = f - fl;
    let r0 = lane8(a, b, k0);
    let r1 = lane8(a, b, k1);
    r0 + (r1 - r0) * t
}

/// Evaluate shockwave front radius, cavity, crest, and glow (`WorldImpulses.WaveEnvelope`),
/// guarding against negative/non-finite inputs so outputs are always finite and non-negative.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn ac_imp_wave_envelope(elapsed: f32, target_r: f32) -> WaveEnvelopeOut {
    let el = if elapsed.is_finite() && elapsed > 0.0 {
        elapsed
    } else {
        0.0
    };
    let tr = if target_r.is_finite() && target_r > 0.01 {
        target_r
    } else {
        IMP_MIN_TARGET_R
    };
    let expand_tau = 0.14 + 0.012 * tr;
    let expand_u = clamp_f32(1.0 - exp_f32(-(el + 0.02) / expand_tau), 0.0, 1.0);
    let coast = 1.0 + 0.14 * (1.0 - exp_f32(-el / 1.4));
    let r_front = tr * (0.06 + 0.94 * pow_065_f32(expand_u)) * coast;

    let ramp_c = 0.45 + 0.55 * clamp_f32(el / 0.035, 0.0, 1.0);
    let refill_tau = 1.25 + 0.07 * tr;
    let cavity = ramp_c * exp_f32(-max_f32(el - 0.85, 0.0) / refill_tau);

    let ramp_r = 0.40 + 0.60 * clamp_f32(el / 0.045, 0.0, 1.0);
    let crest = ramp_r * exp_f32(-el / (1.05 + 0.04 * tr));

    let glow = (0.65 + 0.35 * clamp_f32(el / 0.03, 0.0, 1.0)) * exp_f32(-el / 0.52);
    WaveEnvelopeOut {
        r_front,
        cavity,
        crest,
        glow,
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn wave_decay(elapsed: f32, target_r: f32) -> (f32, f32) {
    let el = if elapsed.is_finite() && elapsed > 0.0 {
        elapsed
    } else {
        0.0
    };
    let tr = if target_r.is_finite() && target_r > 0.01 {
        target_r
    } else {
        IMP_MIN_TARGET_R
    };
    let ramp_c = 0.45 + 0.55 * clamp_f32(el / 0.035, 0.0, 1.0);
    let refill_tau = 1.25 + 0.07 * tr;
    let cavity = ramp_c * exp_f32(-max_f32(el - 0.85, 0.0) / refill_tau);

    let ramp_r = 0.40 + 0.60 * clamp_f32(el / 0.045, 0.0, 1.0);
    let crest = ramp_r * exp_f32(-el / (1.05 + 0.04 * tr));
    (cavity, crest)
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
impl WorldImpulsesCore {
    pub const fn new() -> Self {
        Self {
            scene: 0,
            seq: -1,
            births: 0,
            prev_wave_count: 0,
            frame_managed: 0,
            any_waves: 0,
            any_wakes: 0,
            _pad0: 0,
            _pad1: 0,
            total_blasts: 0,
            total_wakes: 0,
            total_combat: 0,
            center: [[0.0; 3]; IMP_MAX_SLOTS],
            target_r: [0.0; IMP_MAX_SLOTS],
            elapsed: [0.0; IMP_MAX_SLOTS],
            phase: [0.0; IMP_MAX_SLOTS],
            glow_scale: [0.0; IMP_MAX_SLOTS],
            strength: [0.0; IMP_MAX_SLOTS],
            tint: [[0.0; 3]; IMP_MAX_SLOTS],
            reach_a: [[0.0; 4]; IMP_MAX_SLOTS],
            reach_b: [[0.0; 4]; IMP_MAX_SLOTS],
            source_obj: [0; IMP_MAX_SLOTS],
            source_model: [0; IMP_MAX_SLOTS],
            live: [0; IMP_MAX_SLOTS],
            prev_wave_pos: [[0.0; 4]; IMP_MAX_SLOTS],
            prev_wave_param: [[0.0; 4]; IMP_MAX_SLOTS],
            wake_start: [[0.0; 3]; IMP_MAX_SLOTS],
            wake_end: [[0.0; 3]; IMP_MAX_SLOTS],
            wake_radius: [0.0; IMP_MAX_SLOTS],
            wake_age: [0.0; IMP_MAX_SLOTS],
            wake_life: [0.0; IMP_MAX_SLOTS],
            wake_crest: [0.0; IMP_MAX_SLOTS],
            wake_strength: [0.0; IMP_MAX_SLOTS],
            wake_tint: [[0.0; 3]; IMP_MAX_SLOTS],
            wake_kind: [0; IMP_MAX_SLOTS],
            wake_live: [0; IMP_MAX_SLOTS],
        }
    }

    pub fn clear_active(&mut self) {
        self.live = [0; IMP_MAX_SLOTS];
        self.wake_live = [0; IMP_MAX_SLOTS];
        self.any_waves = 0;
        self.any_wakes = 0;
        self.prev_wave_count = 0;
    }

    pub fn frame_step(&mut self, enabled: bool, scene: u32, frame: i32, dt: f32) {
        self.frame_managed = 1;
        let act = ac_imp_frame_action(self.scene, self.seq, scene, frame);
        if act == IMP_FRAME_SKIP {
            return;
        }
        if act == IMP_FRAME_CLEAR_AND_STEP {
            self.clear_active();
            self.scene = scene;
        }
        self.seq = frame;
        self.step(enabled, dt);
    }

    /// Advance all live shockwaves & wakes by `dt` seconds (NaN/Inf/non-positive `dt` ignored).
    pub fn step(&mut self, enabled: bool, dt: f32) {
        if !enabled {
            self.clear_active();
            return;
        }
        if !(dt.is_finite() && dt > 0.0) {
            return;
        }
        let mut prev_n = 0usize;
        if self.any_waves != 0 {
            for i in 0..IMP_MAX_SLOTS {
                if self.live[i] == 0 {
                    continue;
                }
                let env = ac_imp_wave_envelope(self.elapsed[i], self.target_r[i]);
                let c = self.center[i];
                self.prev_wave_pos[prev_n] = [c[0], c[1], c[2], env.r_front];
                self.prev_wave_param[prev_n] =
                    [self.target_r[i], env.cavity, env.crest, self.strength[i]];
                prev_n += 1;
            }
        }
        self.prev_wave_count = prev_n as i32;

        if self.any_waves == 0 && self.any_wakes == 0 {
            return;
        }

        if self.any_waves != 0 {
            let mut any = false;
            for i in 0..IMP_MAX_SLOTS {
                if self.live[i] == 0 {
                    continue;
                }
                let el = self.elapsed[i] + dt;
                self.elapsed[i] = el;
                let (cavity, crest) = wave_decay(el, self.target_r[i]);
                if cavity < 0.015 && crest < 0.015 {
                    self.live[i] = 0;
                } else {
                    any = true;
                }
            }
            self.any_waves = u8::from(any);
        }

        if self.any_wakes != 0 {
            let mut any = false;
            for i in 0..IMP_MAX_SLOTS {
                if self.wake_live[i] == 0 {
                    continue;
                }
                let age = self.wake_age[i] + dt;
                if age >= self.wake_life[i] || !age.is_finite() {
                    self.wake_live[i] = 0;
                } else {
                    self.wake_age[i] = age;
                    any = true;
                }
            }
            self.any_wakes = u8::from(any);
        }
    }

    /// Enqueue or coalesce a shockwave (`WorldImpulses.Blast`). Sanitizes NaN/Inf in all parameters.
    #[allow(clippy::too_many_arguments)]
    pub fn blast(
        &mut self,
        enabled: bool,
        at: [f32; 3],
        floor_z: f32,
        radius: f32,
        tint_srgb: [f32; 3],
        glow_scale: f32,
        strength: f32,
        source_obj: u32,
        source_model: u32,
    ) -> BlastOutcome {
        if !enabled
            || !radius.is_finite()
            || radius < IMP_MIN_WAVE_RADIUS
            || !strength.is_finite()
            || strength <= 0.0
            || !finite3(at)
        {
            return BlastOutcome::default();
        }
        let center = if floor_z.is_finite() && abs_f32(at[2] - floor_z) <= 2.5 {
            [at[0], at[1], floor_z]
        } else {
            at
        };
        let target_r = clamp_f32(radius * IMP_WAVE_SCALE, IMP_MIN_TARGET_R, IMP_MAX_TARGET_R);
        let str_val = clamp_f32(strength, 0.05, 2.0);
        let has_tint = has_finite_tint(tint_srgb);
        let linear_tint = if has_tint {
            linearize_tint(tint_srgb)
        } else {
            [0.45, 0.55, 0.72]
        };
        let scale = if has_tint {
            sanitize_clamp(glow_scale, 0.05, 1.5, 0.25)
        } else {
            sanitize_clamp(glow_scale, 0.1, 0.25, 0.25)
        };
        let max_dist = target_r + IMP_OPEN_REACH_PAD;

        for i in 0..IMP_MAX_SLOTS {
            if self.live[i] == 0 || self.elapsed[i] >= IMP_COALESCE_WINDOW {
                continue;
            }
            let c = self.center[i];
            let dx = c[0] - center[0];
            let dy = c[1] - center[1];
            if dx * dx + dy * dy > IMP_COALESCE_XY * IMP_COALESCE_XY
                || abs_f32(c[2] - center[2]) > IMP_COALESCE_Z
            {
                continue;
            }
            let mut expanded = false;
            if target_r > self.target_r[i] {
                self.target_r[i] = target_r;
                self.reach_a[i] = [max_dist; 4];
                self.reach_b[i] = [max_dist; 4];
                expanded = true;
            }
            if str_val > self.strength[i] {
                self.strength[i] = str_val;
            }
            if self.source_obj[i] == 0 && source_obj != 0 {
                self.source_obj[i] = source_obj;
            }
            if self.source_model[i] == 0 && source_model != 0 {
                self.source_model[i] = source_model;
            }
            let old_lum = self.glow_scale[i]
                * (self.tint[i][0] + self.tint[i][1] + self.tint[i][2]);
            let new_lum = scale * (linear_tint[0] + linear_tint[1] + linear_tint[2]);
            if has_tint && (scale > self.glow_scale[i] || new_lum > old_lum) {
                self.tint[i] = linear_tint;
                self.glow_scale[i] = scale;
            }
            return BlastOutcome {
                action: if expanded {
                    IMP_BLAST_COALESCED_EXPANDED
                } else {
                    IMP_BLAST_COALESCED
                },
                slot: i as u8,
                _pad0: 0,
                _pad1: 0,
                center,
                reach_max_dist: max_dist,
            };
        }

        let mut oldest_idx = 0usize;
        let mut oldest_elapsed = -1.0f32;
        for i in 0..IMP_MAX_SLOTS {
            if self.live[i] != 0 && self.elapsed[i] > oldest_elapsed {
                oldest_elapsed = self.elapsed[i];
                oldest_idx = i;
            }
        }
        let slot = ac_imp_pick_wave_slot(&self.live, oldest_idx);
        self.births = self.births.wrapping_add(1);
        let seed = ((slot as u32).wrapping_mul(0x9E37_79B1))
            ^ (self.births.wrapping_mul(0x85EB_CA77));
        self.live[slot] = 1;
        self.center[slot] = center;
        self.target_r[slot] = target_r;
        self.elapsed[slot] = 0.0;
        self.phase[slot] =
            (ac_imp_hash_phase_u24(seed) as f32) * (1.0 / 16_777_216.0) * core::f32::consts::TAU;
        self.glow_scale[slot] = scale;
        self.strength[slot] = str_val;
        self.tint[slot] = linear_tint;
        self.source_obj[slot] = source_obj;
        self.source_model[slot] = source_model;
        self.reach_a[slot] = [max_dist; 4];
        self.reach_b[slot] = [max_dist; 4];
        self.any_waves = 1;
        self.total_blasts = self.total_blasts.saturating_add(1);
        BlastOutcome {
            action: IMP_BLAST_INSERTED,
            slot: slot as u8,
            _pad0: 0,
            _pad1: 0,
            center,
            reach_max_dist: max_dist,
        }
    }

    pub fn set_wave_reach(&mut self, slot: usize, reach_a: [f32; 4], reach_b: [f32; 4]) {
        if slot < IMP_MAX_SLOTS {
            self.reach_a[slot] = reach_a;
            self.reach_b[slot] = reach_b;
        }
    }

    /// Record or coalesce a continuous wake capsule (`WorldImpulses.AddWake`).
    #[allow(clippy::too_many_arguments)]
    pub fn add_wake(
        &mut self,
        enabled: bool,
        was: [f32; 3],
        now: [f32; 3],
        radius: f32,
        life: f32,
        tint_srgb: [f32; 3],
        crest_boost: f32,
        strength: f32,
        kind: u8,
        max_jump: f32,
    ) -> bool {
        if !enabled
            || !finite3(was)
            || !finite3(now)
            || !radius.is_finite()
            || radius <= 0.0
            || !life.is_finite()
            || life <= 0.0
            || !crest_boost.is_finite()
            || !strength.is_finite()
            || strength <= 0.0
            || !max_jump.is_finite()
        {
            return false;
        }
        let sx = now[0] - was[0];
        let sy = now[1] - was[1];
        let step_len = sqrt_f32(sx * sx + sy * sy);
        if !(step_len >= 1e-3 && step_len <= max_jump) {
            return false;
        }
        let has_tint = has_finite_tint(tint_srgb);
        let linear_tint = if has_tint {
            linearize_tint(tint_srgb)
        } else {
            [0.0, 0.0, 0.0]
        };
        let join_dist2 = if kind == WAKE_KIND_PROJECTILE {
            0.9 * 0.9
        } else {
            0.45 * 0.45
        };
        let max_seg_len = if kind == WAKE_KIND_PROJECTILE {
            3.5
        } else {
            1.6
        };

        if kind != WAKE_KIND_COMBAT {
            for i in 0..IMP_MAX_SLOTS {
                if self.wake_live[i] == 0 || self.wake_kind[i] != kind {
                    continue;
                }
                let ex = self.wake_end[i][0] - was[0];
                let ey = self.wake_end[i][1] - was[1];
                let ez = self.wake_end[i][2] - was[2];
                if ex * ex + ey * ey + ez * ez > join_dist2 {
                    continue;
                }
                let gx = now[0] - self.wake_start[i][0];
                let gy = now[1] - self.wake_start[i][1];
                if sqrt_f32(gx * gx + gy * gy) > max_seg_len {
                    continue;
                }
                let px = self.wake_end[i][0] - self.wake_start[i][0];
                let py = self.wake_end[i][1] - self.wake_start[i][1];
                let prev_len = sqrt_f32(px * px + py * py);
                if prev_len > 0.35 {
                    let dot = (px / prev_len) * (sx / step_len) + (py / prev_len) * (sy / step_len);
                    if dot <= 0.65 {
                        continue;
                    }
                }
                self.wake_end[i] = now;
                self.wake_age[i] = 0.0;
                self.wake_life[i] = life;
                self.wake_radius[i] = max_f32(self.wake_radius[i], radius);
                self.wake_crest[i] = max_f32(self.wake_crest[i], crest_boost);
                self.wake_strength[i] = max_f32(self.wake_strength[i], strength);
                if has_tint {
                    self.wake_tint[i] = linear_tint;
                }
                return true;
            }
        }

        let mut oldest_same = -1.0f32;
        let mut oldest_any = -1.0f32;
        let mut oldest_same_idx: i32 = -1;
        let mut oldest_any_idx: usize = 0;
        for i in 0..IMP_MAX_SLOTS {
            if self.wake_live[i] == 0 {
                continue;
            }
            let norm_age = self.wake_age[i] / max_f32(self.wake_life[i], 0.01);
            if norm_age > oldest_any {
                oldest_any = norm_age;
                oldest_any_idx = i;
            }
            if self.wake_kind[i] == kind && norm_age > oldest_same {
                oldest_same = norm_age;
                oldest_same_idx = i as i32;
            }
        }
        let slot = ac_imp_pick_wake_slot(&self.wake_live, oldest_same_idx, oldest_any_idx);
        self.wake_live[slot] = 1;
        self.wake_start[slot] = was;
        self.wake_end[slot] = now;
        self.wake_radius[slot] = radius;
        self.wake_age[slot] = 0.0;
        self.wake_life[slot] = life;
        self.wake_crest[slot] = crest_boost;
        self.wake_strength[slot] = strength;
        self.wake_tint[slot] = linear_tint;
        self.wake_kind[slot] = kind;
        self.any_wakes = 1;
        self.total_wakes = self.total_wakes.saturating_add(1);
        true
    }

    /// Emit combat hit wake + optional heavy-hit wave request (`WorldImpulses.CombatHit`).
    pub fn combat_hit(
        &mut self,
        enabled: bool,
        combat_on: bool,
        at: [f32; 3],
        push_dir: [f32; 2],
        mag: f32,
        max_jump: f32,
    ) -> HeavyWaveReq {
        if !enabled || !combat_on || !mag.is_finite() || mag <= 0.05 || !finite3(at) {
            return HeavyWaveReq::default();
        }
        let clamped = clamp_f32(mag, 0.1, 2.0);
        let dir = if finite2(push_dir) {
            let l2 = push_dir[0] * push_dir[0] + push_dir[1] * push_dir[1];
            if l2 > 1e-6 && l2.is_finite() {
                let inv = 1.0 / sqrt_f32(l2);
                [push_dir[0] * inv, push_dir[1] * inv]
            } else {
                [1.0, 0.0]
            }
        } else {
            [1.0, 0.0]
        };
        let span = 0.6 + 0.7 * min_f32(clamped, 1.5);
        let start = [at[0] - dir[0] * 0.25, at[1] - dir[1] * 0.25, at[2] + 0.75];
        let end = [at[0] + dir[0] * span, at[1] + dir[1] * span, at[2] + 0.75];
        let radius = 0.95 + 0.45 * min_f32(clamped, 1.5);
        let life = 0.35 + 0.25 * min_f32(clamped, 1.5);
        let str_val = min_f32(0.45 + 0.5 * clamped, 1.25);
        self.add_wake(
            enabled,
            start,
            end,
            radius,
            life,
            [0.0; 3],
            0.55,
            str_val,
            WAKE_KIND_COMBAT,
            max_jump,
        );
        self.total_combat = self.total_combat.saturating_add(1);
        if clamped >= IMP_HEAVY_HIT_THRESHOLD {
            HeavyWaveReq {
                emit_wave: 1,
                _pad0: 0,
                _pad1: 0,
                _pad2: 0,
                radius: clamp_f32(1.6 + 1.4 * clamped, IMP_MIN_WAVE_RADIUS, 4.2),
                strength: clamp_f32(0.28 + 0.38 * clamped, 0.25, 0.85),
            }
        } else {
            HeavyWaveReq::default()
        }
    }

    /// Emit weapon swing cleave wake (`WorldImpulses.WeaponSwing`).
    pub fn weapon_swing(
        &mut self,
        enabled: bool,
        combat_on: bool,
        origin: [f32; 3],
        fwd: [f32; 2],
        reach: f32,
        max_jump: f32,
    ) -> bool {
        if !enabled
            || !combat_on
            || !finite3(origin)
            || !finite2(fwd)
            || !reach.is_finite()
            || reach <= 0.0
        {
            return false;
        }
        let l2 = fwd[0] * fwd[0] + fwd[1] * fwd[1];
        if !(l2 >= 1e-6 && l2.is_finite()) {
            return false;
        }
        let inv = 1.0 / sqrt_f32(l2);
        let dir = [fwd[0] * inv, fwd[1] * inv];
        let perp = [-dir[1], dir[0]];
        let mid = [
            origin[0] + dir[0] * (reach * 0.65),
            origin[1] + dir[1] * (reach * 0.65),
            origin[2] + 0.9,
        ];
        let a = [
            mid[0] - perp[0] * (reach * 0.45),
            mid[1] - perp[1] * (reach * 0.45),
            mid[2],
        ];
        let b = [
            mid[0] + perp[0] * (reach * 0.45),
            mid[1] + perp[1] * (reach * 0.45),
            mid[2],
        ];
        let ok = self.add_wake(
            enabled,
            a,
            b,
            0.85,
            0.28,
            [0.0; 3],
            0.35,
            0.42,
            WAKE_KIND_COMBAT,
            max_jump,
        );
        self.total_combat = self.total_combat.saturating_add(1);
        ok
    }

    /// Pack live waves into separate output arrays (`WorldImpulses.PackWaves`).
    pub fn pack_waves(
        &self,
        enabled: bool,
        pos: &mut [[f32; 4]],
        param: &mut [[f32; 4]],
        tint: &mut [[f32; 4]],
        reach_a: &mut [[f32; 4]],
        reach_b: &mut [[f32; 4]],
    ) -> usize {
        if !enabled || self.any_waves == 0 {
            return 0;
        }
        let cap = ac_imp_pack_cap(
            pos.len(),
            param.len(),
            tint.len(),
            reach_a.len(),
            reach_b.len(),
        );
        let mut n = 0usize;
        for i in 0..IMP_MAX_SLOTS {
            if n >= cap {
                break;
            }
            if self.live[i] == 0 {
                continue;
            }
            let env = ac_imp_wave_envelope(self.elapsed[i], self.target_r[i]);
            let c = self.center[i];
            let k = env.glow * 3.0 * self.glow_scale[i];
            pos[n] = [c[0], c[1], c[2], env.r_front];
            param[n] = [self.target_r[i], env.cavity, env.crest, self.phase[i]];
            tint[n] = [
                self.tint[i][0] * k,
                self.tint[i][1] * k,
                self.tint[i][2] * k,
                self.strength[i],
            ];
            reach_a[n] = self.reach_a[i];
            reach_b[n] = self.reach_b[i];
            n += 1;
        }
        n
    }

    /// Pack live wakes into separate output arrays (`WorldImpulses.PackWakes`), returning `(count, walker_mask)`
    /// where `walker_mask` sets bit `8 + n` for each packed wake `n` emitted by a walking creature.
    fn pack_wakes_with_mask(
        &self,
        enabled: bool,
        start: &mut [[f32; 4]],
        end: &mut [[f32; 4]],
        tint: &mut [[f32; 4]],
    ) -> (usize, i32) {
        if !enabled || self.any_wakes == 0 {
            return (0, 0);
        }
        let cap = ac_imp_pack_cap(start.len(), end.len(), tint.len(), IMP_MAX_SLOTS, IMP_MAX_SLOTS);
        let mut n = 0usize;
        let mut walker_mask = 0i32;
        for i in 0..IMP_MAX_SLOTS {
            if n >= cap {
                break;
            }
            if self.wake_live[i] == 0 {
                continue;
            }
            let u = clamp_f32(self.wake_age[i] / max_f32(self.wake_life[i], 0.01), 0.0, 1.0);
            let d = 1.0 - u;
            let sd = sqrt_f32(d);
            let strength = d * sd * self.wake_strength[i];
            let glow_fade = (d * d) * sqrt_f32(sd) * 0.9;
            start[n] = [
                self.wake_start[i][0],
                self.wake_start[i][1],
                self.wake_start[i][2],
                self.wake_radius[i],
            ];
            end[n] = [
                self.wake_end[i][0],
                self.wake_end[i][1],
                self.wake_end[i][2],
                strength,
            ];
            tint[n] = [
                self.wake_tint[i][0] * glow_fade,
                self.wake_tint[i][1] * glow_fade,
                self.wake_tint[i][2] * glow_fade,
                self.wake_crest[i],
            ];
            if self.wake_kind[i] == WAKE_KIND_WALKER {
                walker_mask |= ac_imp_walker_wake_bit(n);
            }
            n += 1;
        }
        (n, walker_mask)
    }

    /// Pack live wakes into separate output arrays (`WorldImpulses.PackWakes`).
    pub fn pack_wakes(
        &self,
        enabled: bool,
        start: &mut [[f32; 4]],
        end: &mut [[f32; 4]],
        tint: &mut [[f32; 4]],
    ) -> usize {
        self.pack_wakes_with_mask(enabled, start, end, tint).0
    }

    /// Pack the complete std140 `ImpulseBlockRaw` (`WorldImpulses.PackBlock`).
    pub fn pack_block(
        &self,
        enabled: bool,
        master_strength: f32,
        grass: f32,
        water: f32,
        weather: f32,
        air_waves_on: bool,
    ) -> ImpulseBlockRaw {
        let mut b = ImpulseBlockRaw::default();
        let master = if enabled && master_strength.is_finite() {
            master_strength
        } else {
            0.0
        };
        if master <= 0.0 {
            return b;
        }
        let wn = self.pack_waves(
            enabled,
            &mut b.wave_pos,
            &mut b.wave_param,
            &mut b.wave_tint,
            &mut b.wave_reach_a,
            &mut b.wave_reach_b,
        );
        let (kn, walker_mask) = self.pack_wakes_with_mask(
            enabled,
            &mut b.wake_start,
            &mut b.wake_end,
            &mut b.wake_tint,
        );
        let pwn = if self.prev_wave_count <= 0 {
            0
        } else if (self.prev_wave_count as usize) > IMP_MAX_SLOTS {
            IMP_MAX_SLOTS
        } else {
            self.prev_wave_count as usize
        };
        for i in 0..pwn {
            b.prev_wave_pos[i] = self.prev_wave_pos[i];
            b.prev_wave_param[i] = self.prev_wave_param[i];
        }
        let flags = (if air_waves_on { IMP_FLAG_AIR_WAVES } else { 0 }) | walker_mask;
        b.counts = [wn as i32, kn as i32, pwn as i32, flags];
        let g = if grass.is_finite() { grass } else { 0.0 };
        let w = if water.is_finite() { water } else { 0.0 };
        let wx = if weather.is_finite() { weather } else { 0.0 };
        b.scale = [master, master * g, master * w, master * wx];
        b
    }

    /// Evaluate CPU velocity field (`WorldImpulses.SampleField`). NaN/Inf-guarded.
    pub fn sample_field(
        &self,
        at: [f32; 3],
        wave_speed: f32,
        wake_speed: f32,
        include_walkers: bool,
        exclude_obj: u32,
        exclude_model: u32,
    ) -> [f32; 3] {
        if !finite3(at) || !wave_speed.is_finite() || !wake_speed.is_finite() {
            return [0.0, 0.0, 0.0];
        }
        let mut total = [0.0f32; 3];
        if self.any_waves != 0 && wave_speed > 0.0 {
            for i in 0..IMP_MAX_SLOTS {
                if self.live[i] == 0 {
                    continue;
                }
                if exclude_obj != 0 && self.source_obj[i] == exclude_obj {
                    continue;
                }
                if exclude_model != 0 && self.source_model[i] == exclude_model {
                    continue;
                }
                let dx = at[0] - self.center[i][0];
                let dy = at[1] - self.center[i][1];
                let dz = abs_f32(at[2] - self.center[i][2]);
                if dz > 5.5 {
                    continue;
                }
                let r2 = dx * dx + dy * dy;
                let env = ac_imp_wave_envelope(self.elapsed[i], self.target_r[i]);
                let outer = env.r_front + 3.2;
                if r2 >= outer * outer {
                    continue;
                }
                let dist = sqrt_f32(max_f32(r2, 1e-8));
                let max_reach = sample_reach(self.reach_a[i], self.reach_b[i], dx, dy);
                if dist > max_reach + 0.6 {
                    continue;
                }
                let z_gate = 1.0 - smooth_step_f32(2.5, 5.5, dz);
                let wall_gate = 1.0 - smooth_step_f32(max_reach - 0.35, max_reach + 0.55, dist);
                let band_w = max_f32(1.35, env.r_front * 0.28);
                let cd = (dist - env.r_front) / band_w;
                let ring = exp_f32(-cd * cd);
                let inner = if dist < env.r_front {
                    (1.0 - dist / max_f32(env.r_front, 0.25)) * 0.35
                } else {
                    0.0
                };
                let mag = wave_speed
                    * self.strength[i]
                    * z_gate
                    * wall_gate
                    * (env.crest * ring + env.cavity * inner);
                if !mag.is_finite() || mag <= 1e-4 {
                    continue;
                }
                let (dir_x, dir_y) = if dist > 1e-3 {
                    (dx / dist, dy / dist)
                } else {
                    (1.0, 0.0)
                };
                total[0] += dir_x * mag;
                total[1] += dir_y * mag;
                total[2] += mag * (0.28 * ring);
            }
        }
        if self.any_wakes != 0 && wake_speed > 0.0 {
            for i in 0..IMP_MAX_SLOTS {
                if self.wake_live[i] == 0 {
                    continue;
                }
                if !include_walkers && self.wake_kind[i] == WAKE_KIND_WALKER {
                    continue;
                }
                let a = self.wake_start[i];
                let b = self.wake_end[i];
                let r = self.wake_radius[i] + 0.8;
                let min_x = min_f32(a[0], b[0]) - r;
                let max_x = max_f32(a[0], b[0]) + r;
                let min_y = min_f32(a[1], b[1]) - r;
                let max_y = max_f32(a[1], b[1]) + r;
                if at[0] < min_x || at[0] > max_x || at[1] < min_y || at[1] > max_y {
                    continue;
                }
                let ab = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
                let len2 = ab[0] * ab[0] + ab[1] * ab[1] + ab[2] * ab[2];
                let t = if len2 > 1e-6 {
                    let dot =
                        (at[0] - a[0]) * ab[0] + (at[1] - a[1]) * ab[1] + (at[2] - a[2]) * ab[2];
                    clamp_f32(dot / len2, 0.0, 1.0)
                } else {
                    1.0
                };
                let off = [
                    at[0] - (a[0] + ab[0] * t),
                    at[1] - (a[1] + ab[1] * t),
                    at[2] - (a[2] + ab[2] * t),
                ];
                let d2 = off[0] * off[0] + off[1] * off[1] + off[2] * off[2];
                if d2 >= r * r {
                    continue;
                }
                let u = clamp_f32(self.wake_age[i] / max_f32(self.wake_life[i], 0.01), 0.0, 1.0);
                let age_fade = (1.0 - u) * sqrt_f32(1.0 - u);
                let dist = sqrt_f32(max_f32(d2, 1e-8));
                let fall = 1.0 - dist / r;
                let mag = wake_speed * self.wake_strength[i] * age_fade * fall * fall;
                if !mag.is_finite() {
                    continue;
                }
                let radial = if dist > 1e-3 {
                    [off[0] / dist, off[1] / dist, off[2] / dist]
                } else {
                    [0.0, 0.0, 1.0]
                };
                let along = if len2 > 1e-6 {
                    let inv = 1.0 / sqrt_f32(len2);
                    [ab[0] * inv, ab[1] * inv, ab[2] * inv]
                } else {
                    [0.0, 0.0, 0.0]
                };
                total[0] += (radial[0] * 0.65 + along[0] * 0.55) * mag;
                total[1] += (radial[1] * 0.65 + along[1] * 0.55) * mag;
                total[2] += (radial[2] * 0.65 + along[2] * 0.55 + 0.15) * mag;
            }
        }
        total
    }

    /// Ambient Air wind-gust availability at world XY (`WorldImpulses.GustMaskAt`). NaN-guarded.
    pub fn gust_mask_at(&self, enabled: bool, master_strength: f32, xy: [f32; 2]) -> f32 {
        if !enabled
            || !master_strength.is_finite()
            || master_strength <= 0.0
            || !finite2(xy)
            || (self.any_waves == 0 && self.any_wakes == 0)
        {
            return 1.0;
        }
        let mut keep = 1.0f32;
        let master = clamp_f32(master_strength, 0.0, 2.0);
        if self.any_waves != 0 {
            for i in 0..IMP_MAX_SLOTS {
                if self.live[i] == 0 {
                    continue;
                }
                let c = self.center[i];
                let env = ac_imp_wave_envelope(self.elapsed[i], self.target_r[i]);
                let zone = max_f32(env.r_front, self.target_r[i]) + 3.5;
                let dx = xy[0] - c[0];
                let dy = xy[1] - c[1];
                let d2 = dx * dx + dy * dy;
                if d2 >= zone * zone {
                    continue;
                }
                let dist = sqrt_f32(d2);
                let spatial = 1.0 - smooth_step_f32(zone * 0.55, zone, dist);
                let active = clamp_f32(
                    max_f32(env.cavity, env.crest) * self.strength[i] * master * 1.6,
                    0.0,
                    1.0,
                );
                keep *= 1.0 - spatial * active;
                if keep <= 1e-3 {
                    return 0.0;
                }
            }
        }
        if self.any_wakes != 0 {
            for i in 0..IMP_MAX_SLOTS {
                if self.wake_live[i] == 0 || self.wake_kind[i] == WAKE_KIND_WALKER {
                    continue;
                }
                let a = self.wake_start[i];
                let b = self.wake_end[i];
                let zone = self.wake_radius[i] + 2.5;
                let abx = b[0] - a[0];
                let aby = b[1] - a[1];
                let len2 = abx * abx + aby * aby;
                let t = if len2 > 1e-6 {
                    clamp_f32(((xy[0] - a[0]) * abx + (xy[1] - a[1]) * aby) / len2, 0.0, 1.0)
                } else {
                    1.0
                };
                let dx = xy[0] - (a[0] + abx * t);
                let dy = xy[1] - (a[1] + aby * t);
                let d2 = dx * dx + dy * dy;
                if d2 >= zone * zone {
                    continue;
                }
                let dist = sqrt_f32(d2);
                let u = clamp_f32(self.wake_age[i] / max_f32(self.wake_life[i], 0.01), 0.0, 1.0);
                let fade = (1.0 - u) * sqrt_f32(1.0 - u);
                let spatial = 1.0 - smooth_step_f32(zone * 0.45, zone, dist);
                let active = clamp_f32(fade * self.wake_strength[i] * master * 1.4, 0.0, 1.0);
                keep *= 1.0 - spatial * active;
                if keep <= 1e-3 {
                    return 0.0;
                }
            }
        }
        keep
    }
}
