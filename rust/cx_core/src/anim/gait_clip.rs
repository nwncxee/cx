//! Offline/clip locomotion analyser and Verus-verified phase indexing
//! (`managed/Services/Anim/GaitClip.cs`).

use crate::math::{abs_f32, clamp_f32, max_f32, min_f32, sin_f32};
use crate::math::sqrt_f32;
use crate::math::floor_f32;
use crate::math::{v3_add, v3_dist, v3_dot, v3_len_sq, v3_scale, v3_sub};

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SAMPLES: usize = 64;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SAMPLE_LEN: usize = 65;

pub const VERDICT_WALK: u8 = 0;
pub const VERDICT_NO_LENGTH: u8 = 1;
pub const VERDICT_OFF_THE_GROUND: u8 = 2;
pub const VERDICT_NOT_UPRIGHT: u8 = 3;
pub const VERDICT_NO_STRIDE: u8 = 4;
pub const VERDICT_NO_STANCE: u8 = 5;

const LOOP_CLOSE: f32 = 0.05;
const GROUNDED: f32 = 0.25;
const UPRIGHT: f32 = 0.5;
const BAND: f32 = 0.06;
const MIN_SPEED: f32 = 0.2;
const SLIP: f32 = 0.4;
const MIN_DUTY: f32 = 0.15;
const MAX_DUTY: f32 = 0.85;
const GAP: usize = 2;
const MIN_RUN: usize = 4;
/// The most of its length a leg is stretched to on the ground, and the share of the hips' height given up for it.
const STRETCH: f32 = 0.985;
const SINK: f32 = 0.03;
/// How far off, as a share of the leg, a pose counts for each planted foot it holds in the air.
const LIFTED: f32 = 0.22;

const FOOTSTEP_EVENT: &[u8] = b"snd_footstep";

/// C-ABI fixed-layout digest of an analysed clip (`GaitClip`).
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct GaitClipData {
    pub verdict: u8,
    pub cyclic: u8,
    pub authored: u8,
    pub _pad0: u8,
    pub length: f32,
    pub speed: f32,
    pub dir: [f32; 3],
    pub leg_length: f32,
    pub floor_r: f32,
    pub floor_l: f32,
    pub duty_r: f32,
    pub duty_l: f32,
    pub down_r: f32,
    pub down_l: f32,
    pub land_r: [f32; 3],
    pub land_l: [f32; 3],
    pub up_r: f32,
    pub up_l: f32,
    pub swing_r: [f32; SAMPLE_LEN],
    pub swing_l: [f32; SAMPLE_LEN],
    pub contact_r: [u8; SAMPLE_LEN],
    pub contact_l: [u8; SAMPLE_LEN],
    pub _pad1: [u8; 2],
    pub ankle_r: [[f32; 3]; SAMPLE_LEN],
    pub ankle_l: [[f32; 3]; SAMPLE_LEN],
    /// Where the hips ride along `dir`, and how many times its own stride the clip's legs reach on the ground.
    pub mid: f32,
    pub reach: f32,
}

impl Default for GaitClipData {
    fn default() -> Self {
        Self {
            verdict: VERDICT_WALK,
            cyclic: 0,
            authored: 0,
            _pad0: 0,
            length: 0.0,
            speed: 0.0,
            dir: [0.0; 3],
            leg_length: 0.0,
            floor_r: 0.0,
            floor_l: 0.0,
            duty_r: 0.0,
            duty_l: 0.0,
            down_r: -1.0,
            down_l: -1.0,
            land_r: [0.0; 3],
            land_l: [0.0; 3],
            up_r: -1.0,
            up_l: -1.0,
            swing_r: [0.0; SAMPLE_LEN],
            swing_l: [0.0; SAMPLE_LEN],
            contact_r: [0; SAMPLE_LEN],
            contact_l: [0; SAMPLE_LEN],
            _pad1: [0; 2],
            ankle_r: [[0.0; 3]; SAMPLE_LEN],
            ankle_l: [[0.0; 3]; SAMPLE_LEN],
            mid: 0.0,
            reach: 1.0,
        }
    }
}

impl GaitClipData {
    #[inline]
    pub fn is_walk(&self) -> bool {
        self.verdict == VERDICT_WALK
    }

    #[inline]
    pub fn contact(&self, right: bool, phase: f32) -> bool {
        let x = phase_sample_pos(self.cyclic != 0, phase);
        let i = clamp_sample_index(floor_to_index(x));
        if right {
            self.contact_r[i] != 0
        } else {
            self.contact_l[i] != 0
        }
    }

    #[inline]
    pub fn swing(&self, right: bool, phase: f32) -> f32 {
        let x = phase_sample_pos(self.cyclic != 0, phase);
        let i = clamp_sample_index(floor_to_index(x));
        let u = if right { &self.swing_r } else { &self.swing_l };
        if i >= SAMPLES {
            u[SAMPLES]
        } else {
            let frac = x - (i as f32);
            u[i] + (u[i + 1] - u[i]) * frac
        }
    }

    /// The `right` ankle at `phase` (model frame) and its velocity per cycle, off the clip's own samples.
    pub fn ankle(&self, right: bool, phase: f32) -> ([f32; 3], [f32; 3]) {
        let p = if right { &self.ankle_r } else { &self.ankle_l };
        let cyclic = self.cyclic != 0;
        let x = phase_sample_pos(cyclic, phase);
        let i = clamp_sample_index(floor_to_index(x));
        let frac = x - (i as f32);
        let slope = |j: usize| {
            let (a, b, span) = if cyclic {
                ((j + SAMPLES - 1) % SAMPLES, (j + 1) % SAMPLES, 2.0)
            } else {
                let (a, b) = (j.saturating_sub(1), if j + 1 > SAMPLES { SAMPLES } else { j + 1 });
                (a, b, (b - a) as f32)
            };
            v3_scale(v3_sub(p[b], p[a]), (SAMPLES as f32) / span)
        };
        let j = if i + 1 > SAMPLES { SAMPLES } else { i + 1 };
        let mix = |a: [f32; 3], b: [f32; 3]| v3_add(a, v3_scale(v3_sub(b, a), frac));
        (mix(p[i], p[j]), mix(slope(i), slope(j)))
    }

    /// The phase whose ankles are nearest `r` and `l` (model frame), keeping a `planted` foot (right, left) on the
    /// ground where the clip can.
    pub fn nearest_phase(&self, r: [f32; 3], l: [f32; 3], planted: [bool; 2]) -> f32 {
        let lifted = LIFTED * self.leg_length;
        let mut best = 0usize;
        let mut least = f32::MAX;
        for i in 0..SAMPLES {
            let mut off = v3_len_sq(v3_sub(self.ankle_r[i], r)) + v3_len_sq(v3_sub(self.ankle_l[i], l));
            if planted[0] && self.contact_r[i] == 0 {
                off += lifted * lifted;
            }
            if planted[1] && self.contact_l[i] == 0 {
                off += lifted * lifted;
            }
            if off < least {
                least = off;
                best = i;
            }
        }
        (best as f32) / (SAMPLES as f32)
    }
}

#[inline]
fn phase_sample_pos(cyclic: bool, phase: f32) -> f32 {
    let p = if cyclic {
        phase - floor_f32(phase)
    } else {
        clamp_f32(phase, 0.0, 1.0)
    };
    clamp_f32(p, 0.0, 1.0) * (SAMPLES as f32)
}

#[inline]
fn floor_to_index(x: f32) -> usize {
    if !x.is_finite() || x <= 0.0 {
        0
    } else if x >= SAMPLES as f32 {
        SAMPLES
    } else {
        floor_f32(x) as usize
    }
}

/// Verus-verified clamp ensuring a phase sample lookup index stays within `[0, SAMPLES]`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    ensures
        res <= SAMPLES,
        raw <= SAMPLES ==> res == raw,
        raw > SAMPLES ==> res == SAMPLES,
))]
pub const fn clamp_sample_index(raw: usize) -> usize {
    if raw > SAMPLES {
        SAMPLES
    } else {
        raw
    }
}

/// First sample a foot lands on (`on[i]` after `!on[prev]`); `None` when absent.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    requires
        on.len() >= SAMPLES,
    ensures
        res matches Some(idx) ==> idx < SAMPLES,
))]
pub fn down_index(on: &[u8], cyclic: bool) -> Option<usize> {
    let start: usize = if cyclic { 0 } else { 1 };
    let mut i = start;
    #[cfg_attr(verus_keep_ghost, verifier::loop_isolation(false))]
    while i < SAMPLES {
        #[cfg(verus_keep_ghost)]
        decreases(SAMPLES - i);
        let prev = (i + SAMPLES - 1) % SAMPLES;
        if on[i] != 0 && on[prev] == 0 {
            return Some(i);
        }
        i += 1;
    }
    None
}

/// First sample a foot is in the air after a contact; `None` when absent.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    requires
        on.len() >= SAMPLES,
    ensures
        res matches Some(idx) ==> idx < SAMPLES,
))]
pub fn up_index(on: &[u8], cyclic: bool) -> Option<usize> {
    let start: usize = if cyclic { 0 } else { 1 };
    let mut i = start;
    #[cfg_attr(verus_keep_ghost, verifier::loop_isolation(false))]
    while i < SAMPLES {
        #[cfg(verus_keep_ghost)]
        decreases(SAMPLES - i);
        let prev = (i + SAMPLES - 1) % SAMPLES;
        if on[i] == 0 && on[prev] != 0 {
            return Some(i);
        }
        i += 1;
    }
    None
}

/// True when `name` matches `"snd_footstep"` ignoring ASCII case (stops at first NUL byte).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    ensures
        res ==> name.len() >= 12,
))]
pub fn is_footstep_event_name(name: &[u8]) -> bool {
    let target = b"snd_footstep";
    let mut n = 0usize;
    #[cfg_attr(verus_keep_ghost, verifier::loop_isolation(false))]
    while n < name.len() && name[n] != 0 {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([n <= name.len()]);
            verus_builtin::decreases(name.len() - n);
        });
        n += 1;
    }
    if n != target.len() {
        return false;
    }
    let mut i = 0usize;
    #[cfg_attr(verus_keep_ghost, verifier::loop_isolation(false))]
    while i < target.len() {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= target.len(),
                target.len() == 12,
                n == 12,
                n <= name.len(),
            ]);
            verus_builtin::decreases(target.len() - i);
        });
        if crate::anim::upper::ascii_lower(name[i]) != target[i] {
            return false;
        }
        i += 1;
    }
    true
}

/// Does an animation event name buffer (list of NUL-terminated UTF-8/ASCII names) contain `"snd_footstep"`?
pub fn has_footsteps_packed(buf: &[u8], count: usize) -> bool {
    let mut pos = 0usize;
    let mut seen = 0usize;
    while seen < count && pos < buf.len() {
        let mut end = pos;
        while end < buf.len() && buf[end] != 0 {
            end += 1;
        }
        let slice = &buf[pos..end];
        if slice.len() == FOOTSTEP_EVENT.len() && is_footstep_event_name(slice) {
            return true;
        }
        pos = end.saturating_add(1);
        seen += 1;
    }
    false
}

fn velocities(p: &[[f32; 3]; SAMPLE_LEN], cyclic: bool, length: f32) -> [[f32; 2]; SAMPLE_LEN] {
    let mut v = [[0.0f32; 2]; SAMPLE_LEN];
    let dt = length / (SAMPLES as f32);
    for i in 0..=SAMPLES {
        let (a, b, span) = if cyclic {
            ((i + SAMPLES - 1) % SAMPLES, (i + 1) % SAMPLES, 2.0 * dt)
        } else {
            let a = i.saturating_sub(1);
            let b = if i + 1 > SAMPLES { SAMPLES } else { i + 1 };
            (a, b, ((b - a) as f32) * dt)
        };
        let dx = p[b][0] - p[a][0];
        let dy = p[b][1] - p[a][1];
        v[i] = [dx / span, dy / span];
    }
    v
}

fn clean_runs(on: &mut [u8; SAMPLE_LEN], n: usize, cyclic: bool, value: u8, max_len: usize) {
    let mut start: Option<usize> = None;
    for (i, &val) in on.iter().take(n).enumerate() {
        if val == value {
            start = Some(i);
            break;
        }
    }
    let Some(s) = start else {
        return;
    };
    let mut k = 1usize;
    while k <= n {
        if !cyclic && s + k >= n {
            break;
        }
        let i = (s + k) % n;
        if on[i] == value {
            k += 1;
            continue;
        }
        let mut len = 0usize;
        while len < n && (cyclic || i + len < n) && on[(i + len) % n] != value {
            len += 1;
        }
        let bounded = cyclic || i + len < n;
        if len <= max_len && bounded {
            for j in 0..len {
                on[(i + j) % n] = value;
            }
        }
        k += len;
    }
}

fn contacts(
    p: &[[f32; 3]; SAMPLE_LEN],
    v: &[[f32; 2]; SAMPLE_LEN],
    top: f32,
    stance: [f32; 2],
    cyclic: bool,
) -> [u8; SAMPLE_LEN] {
    let n = if cyclic { SAMPLES } else { SAMPLE_LEN };
    let mut on = [0u8; SAMPLE_LEN];
    let stance_len = sqrt_f32(stance[0] * stance[0] + stance[1] * stance[1]);
    let slip = SLIP * stance_len;
    for i in 0..n {
        let dx = v[i][0] - stance[0];
        let dy = v[i][1] - stance[1];
        let dv = sqrt_f32(dx * dx + dy * dy);
        on[i] = u8::from(p[i][2] <= top && dv <= slip);
    }
    clean_runs(&mut on, n, cyclic, 1, GAP);
    clean_runs(&mut on, n, cyclic, 0, MIN_RUN - 1);
    if cyclic {
        on[SAMPLES] = on[0];
    }
    on
}

fn duty(on: &[u8; SAMPLE_LEN]) -> f32 {
    let mut n = 0usize;
    for &c in on.iter().take(SAMPLES) {
        if c != 0 {
            n += 1;
        }
    }
    (n as f32) / (SAMPLES as f32)
}

fn swings(p: &[[f32; 3]; SAMPLE_LEN], on: &[u8; SAMPLE_LEN], cyclic: bool) -> [f32; SAMPLE_LEN] {
    let n = if cyclic { SAMPLES } else { SAMPLE_LEN };
    let mut u = [1.0f32; SAMPLE_LEN];
    let mut i = 0usize;
    while i < n {
        if on[i] != 0 {
            i += 1;
            continue;
        }
        let skip = if cyclic {
            let prev = (i + n - 1) % n;
            on[prev] == 0
        } else {
            i > 0 && on[i - 1] == 0
        };
        if skip {
            i += 1;
            continue;
        }
        let mut len = 0usize;
        while len < n && (cyclic || i + len < n) && on[(i + len) % n] == 0 {
            len += 1;
        }
        let has_lift = cyclic || i > 0;
        let land = i + len;
        let has_land = cyclic || land < n;
        let from = if has_lift {
            p[(i + n - 1) % n]
        } else {
            p[i]
        };
        let to = if has_land {
            p[land % n]
        } else {
            p[land.min(SAMPLES)]
        };
        let chord = [to[0] - from[0], to[1] - from[1]];
        let chord2 = chord[0] * chord[0] + chord[1] * chord[1];
        let mut best = 0.0f32;
        for j in 0..len {
            let s = (i + j) % n;
            let time = ((j as f32) + 1.0) / ((len as f32) + 1.0);
            let mut along = time;
            if chord2 > 1e-8 && has_lift && has_land {
                let dx = p[s][0] - from[0];
                let dy = p[s][1] - from[1];
                along = clamp_f32((dx * chord[0] + dy * chord[1]) / chord2, 0.0, 1.0);
            }
            best = max_f32(best, along);
            u[s] = best;
        }
        i += len;
    }
    if cyclic {
        u[SAMPLES] = u[0];
    }
    u
}

fn median_in_place(v: &mut [f32]) -> f32 {
    let n = v.len();
    if n == 0 {
        return 0.0;
    }
    for i in 1..n {
        let key = v[i];
        let mut j = i;
        while j > 0 && v[j - 1] > key {
            v[j] = v[j - 1];
            j -= 1;
        }
        v[j] = key;
    }
    let m = n / 2;
    if n % 2 == 1 {
        v[m]
    } else {
        0.5 * (v[m - 1] + v[m])
    }
}

/// Analyse one clip from `SAMPLES + 1` evenly spaced samples (`r`, `l`, `hip` in model space).
pub fn analyse(
    r: &[[f32; 3]; SAMPLE_LEN],
    l: &[[f32; 3]; SAMPLE_LEN],
    hip: &[[f32; 3]; SAMPLE_LEN],
    leg_length: f32,
    length: f32,
) -> GaitClipData {
    let mut c = GaitClipData {
        length,
        leg_length,
        ankle_r: *r,
        ankle_l: *l,
        ..GaitClipData::default()
    };
    if !(length > 0.0) || !(leg_length > 0.0) {
        c.verdict = VERDICT_NO_LENGTH;
        return c;
    }
    let close = LOOP_CLOSE * leg_length;
    c.cyclic = u8::from(
        v3_dist(r[0], r[SAMPLES]) < close
            && v3_dist(l[0], l[SAMPLES]) < close
            && v3_dist(hip[0], hip[SAMPLES]) < close,
    );
    let cyclic = c.cyclic != 0;
    c.floor_r = f32::MAX;
    c.floor_l = f32::MAX;
    for i in 0..=SAMPLES {
        c.floor_r = min_f32(c.floor_r, r[i][2]);
        c.floor_l = min_f32(c.floor_l, l[i][2]);
    }
    if min_f32(c.floor_r, c.floor_l) > GROUNDED * leg_length {
        c.verdict = VERDICT_OFF_THE_GROUND;
        return c;
    }
    let mut rise = [0.0f32; SAMPLE_LEN];
    for i in 0..=SAMPLES {
        rise[i] = hip[i][2] - min_f32(r[i][2], l[i][2]);
    }
    if median_in_place(&mut rise) < UPRIGHT * leg_length {
        c.verdict = VERDICT_NOT_UPRIGHT;
        return c;
    }
    let vr = velocities(r, cyclic, length);
    let vl = velocities(l, cyclic, length);
    let band = BAND * leg_length;
    let mut xs = [0.0f32; SAMPLE_LEN * 2];
    let mut ys = [0.0f32; SAMPLE_LEN * 2];
    let mut cnt = 0usize;
    for i in 0..=SAMPLES {
        if r[i][2] <= c.floor_r + band {
            xs[cnt] = vr[i][0];
            ys[cnt] = vr[i][1];
            cnt += 1;
        }
        if l[i][2] <= c.floor_l + band {
            xs[cnt] = vl[i][0];
            ys[cnt] = vl[i][1];
            cnt += 1;
        }
    }
    let stance = [
        median_in_place(&mut xs[..cnt]),
        median_in_place(&mut ys[..cnt]),
    ];
    c.speed = sqrt_f32(stance[0] * stance[0] + stance[1] * stance[1]);
    if !(c.speed >= MIN_SPEED * leg_length) {
        c.verdict = VERDICT_NO_STRIDE;
        return c;
    }
    c.dir = [-stance[0] / c.speed, -stance[1] / c.speed, 0.0];
    c.contact_r = contacts(r, &vr, c.floor_r + band, stance, cyclic);
    c.contact_l = contacts(l, &vl, c.floor_l + band, stance, cyclic);
    c.duty_r = duty(&c.contact_r);
    c.duty_l = duty(&c.contact_l);
    let stands = if cyclic {
        c.duty_r >= MIN_DUTY
            && c.duty_r <= MAX_DUTY
            && c.duty_l >= MIN_DUTY
            && c.duty_l <= MAX_DUTY
    } else {
        c.duty_r + c.duty_l > 0.0
    };
    if !stands {
        c.verdict = VERDICT_NO_STANCE;
        return c;
    }
    c.swing_r = swings(r, &c.contact_r, cyclic);
    c.swing_l = swings(l, &c.contact_l, cyclic);
    if let Some(dr) = down_index(&c.contact_r, cyclic) {
        c.down_r = (dr as f32) / (SAMPLES as f32);
        c.land_r = r[dr];
    }
    if let Some(dl) = down_index(&c.contact_l, cyclic) {
        c.down_l = (dl as f32) / (SAMPLES as f32);
        c.land_l = l[dl];
    }
    if let Some(ur) = up_index(&c.contact_r, cyclic) {
        c.up_r = (ur as f32) / (SAMPLES as f32);
    }
    if let Some(ul) = up_index(&c.contact_l, cyclic) {
        c.up_l = (ul as f32) / (SAMPLES as f32);
    }
    (c.mid, c.reach) = (mid_along(hip, c.dir), reach(&c, hip));
    c.verdict = VERDICT_WALK;
    c
}

fn mid_along(hip: &[[f32; 3]; SAMPLE_LEN], dir: [f32; 3]) -> f32 {
    let mut sum = 0.0;
    for h in hip.iter().take(SAMPLES) {
        sum += v3_dot(*h, dir);
    }
    sum / (SAMPLES as f32)
}

/// How many times its own length a stride can be before a leg on the ground runs out (`STRETCH` of it), the hips
/// `SINK` lower; at least 1, the clip's own.
fn reach(c: &GaitClipData, hip: &[[f32; 3]; SAMPLE_LEN]) -> f32 {
    let leg = STRETCH * c.leg_length;
    let mut most = f32::MAX;
    for i in 0..SAMPLES {
        for (on, p) in [(c.contact_r[i], c.ankle_r[i]), (c.contact_l[i], c.ankle_l[i])] {
            let d = v3_sub(p, hip[i]);
            let along = v3_dot(d, c.dir);
            let rise = (1.0 - SINK) * d[2];
            let far = abs_f32(along);
            if on != 0 && far > 0.05 * c.leg_length {
                most = min_f32(most, sqrt_f32(max_f32(leg * leg - rise * rise, 0.0)) / far);
            }
        }
    }
    if most < 1.0 || most == f32::MAX { 1.0 } else { most }
}

/// Synthetic foot trajectory matching `GaitClip.SyntheticFoot` (used by core unit tests & FFI checks).
pub fn synthetic_foot(phase: f32, x: f32, floor: f32, speed: f32, lift: f32) -> [f32; 3] {
    const DOWN: f32 = 0.6;
    let q = phase - floor_f32(phase);
    let half = speed * DOWN * 0.5;
    if q < DOWN {
        [x, half - speed * q, floor]
    } else {
        let w = (q - DOWN) / (1.0 - DOWN);
        [
            x,
            -half + 2.0 * half * w * w * (3.0 - 2.0 * w),
            floor + lift * sin_f32(core::f32::consts::PI * w),
        ]
    }
}

/// Synthetic 1 s biped cycle matching `GaitClip.Synthetic`.
pub fn synthetic_clip(hip_z: f32, floor: f32, speed: f32, lift: f32) -> GaitClipData {
    let mut r = [[0.0f32; 3]; SAMPLE_LEN];
    let mut l = [[0.0f32; 3]; SAMPLE_LEN];
    let mut h = [[0.0f32; 3]; SAMPLE_LEN];
    for i in 0..=SAMPLES {
        let phase = (i as f32) / (SAMPLES as f32);
        h[i] = [0.0, 0.0, hip_z];
        r[i] = synthetic_foot(phase, 0.1, floor, speed, lift);
        l[i] = synthetic_foot(phase + 0.5, -0.1, floor, speed, lift);
    }
    analyse(&r, &l, &h, 0.9, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::{abs_f32, cos_f32};

    /// The synthetic walk's own curve is its oracle: where a foot is and how fast, and how far its stride can be stretched.
    /// Worked by hand: the 0.9 leg to 0.985 of itself, the hip 0.77 over the ankle and 0.03 of that lower, reaches 0.478, and
    /// the clip puts a foot 0.45 out.
    #[test]
    fn a_clip_says_how_far_its_legs_reach() {
        let walk = synthetic_clip(0.85, 0.08, 1.5, 0.12);
        for (q, v) in [(0.2f32, -1.5f32), (0.45, -1.5), (0.8, 1.5 * 0.9 / 0.4)] {
            let (at, vel) = walk.ankle(true, q);
            assert!(v3_dist(at, synthetic_foot(q, 0.1, 0.08, 1.5, 0.12)) < 2e-3, "at {q}: {at:?}");
            assert!(abs_f32(vel[1] - v) < 0.02 * abs_f32(v), "at {q}: {} along, not {v}", vel[1]);
        }
        assert!(abs_f32(walk.reach - 0.478 / 0.45) < 0.03 && abs_f32(walk.mid) < 1e-5, "{} of the stride, {}", walk.reach, walk.mid);
    }

    #[test]
    fn gait_clip_selfcheck_cases() {
        let walk = synthetic_clip(0.85, 0.08, 1.5, 0.12);
        assert!(walk.is_walk());
        assert_eq!(walk.cyclic, 1);
        assert!(abs_f32(walk.speed - 1.5) < 0.03);
        assert!(walk.dir[1] > 0.999);
        assert!(abs_f32(walk.duty_r - 0.6) < 0.04);
        assert!(abs_f32(walk.duty_l - 0.6) < 0.04);
        assert!(walk.contact(true, 0.3));
        assert!(!walk.contact(true, 0.8));
        assert!(walk.contact(false, 0.8));
        assert!(!walk.contact(false, 0.3));
        assert!(walk.contact(true, 1.3));
        assert!(abs_f32(walk.swing(true, 0.8) - 0.5) < 0.03);
        assert!(abs_f32(walk.floor_r - 0.08) < 1e-4);

        let edge = 3.0 / (SAMPLES as f32);
        assert!(walk.down_r >= 0.0 && min_f32(walk.down_r, 1.0 - walk.down_r) < edge);
        assert!(abs_f32(walk.down_l - 0.5) < edge);
        assert!(abs_f32(walk.land_r[1] - 0.45) < 0.06);
        assert!(abs_f32(walk.land_l[1] - 0.45) < 0.06);
        assert!(abs_f32(walk.land_r[2] - 0.08) < 1e-3);
        assert!(abs_f32(walk.land_l[0] + 0.1) < 1e-4);

        assert!(is_footstep_event_name(b"SND_FOOTSTEP\0"));
        assert!(!is_footstep_event_name(b"hit\0"));
        assert!(has_footsteps_packed(b"foo\0SND_FOOTSTEP\0bar\0", 3));
        assert!(!has_footsteps_packed(b"hit\0", 1));
        assert!(!has_footsteps_packed(b"", 0));

        assert_eq!(synthetic_clip(0.4, 0.08, 1.5, 0.12).verdict, VERDICT_NOT_UPRIGHT);
        assert_eq!(synthetic_clip(2.35, 1.5, 1.5, 0.12).verdict, VERDICT_OFF_THE_GROUND);
        assert_eq!(synthetic_clip(0.85, 0.08, 0.0, 0.0).verdict, VERDICT_NO_STRIDE);

        let mut r = [[0.0f32; 3]; SAMPLE_LEN];
        let mut l = [[0.0f32; 3]; SAMPLE_LEN];
        let mut h = [[0.0f32; 3]; SAMPLE_LEN];
        for i in 0..=SAMPLES {
            let a = core::f32::consts::TAU * (i as f32) / (SAMPLES as f32);
            h[i] = [0.0, 0.0, 0.3];
            r[i] = [0.1, -0.5 + 0.05 * cos_f32(a), 0.3 + 0.1 * sin_f32(a)];
            l[i] = [-0.1, -0.5 - 0.05 * cos_f32(a), 0.3 - 0.1 * sin_f32(a)];
        }
        assert_eq!(analyse(&r, &l, &h, 0.9, 1.0).verdict, VERDICT_NOT_UPRIGHT);
    }

    /// Oracle: the phase each pose was taken at, and the synthetic walk's own stance (right 0 to 0.6, left 0.5 to 1.1).
    #[test]
    fn a_pose_finds_its_own_phase_and_keeps_its_planted_foot() {
        let walk = synthetic_clip(0.85, 0.08, 1.5, 0.12);
        for i in 0..SAMPLES {
            let phase = (i as f32) / (SAMPLES as f32);
            let r = synthetic_foot(phase, 0.1, 0.08, 1.5, 0.12);
            let l = synthetic_foot(phase + 0.5, -0.1, 0.08, 1.5, 0.12);
            assert!(abs_f32(walk.nearest_phase(r, l, [false; 2]) - phase) < 1e-4, "phase {phase}");
        }
        // Both ankles level and side by side fit either passing pose; the planted foot says which.
        let (r, l) = ([0.1, 0.0, 0.12], [-0.1, 0.0, 0.12]);
        let right = walk.nearest_phase(r, l, [true, false]);
        let left = walk.nearest_phase(r, l, [false, true]);
        assert!(walk.contact(true, right) && !walk.contact(false, right), "right planted at {right}");
        assert!(walk.contact(false, left) && !walk.contact(true, left), "left planted at {left}");
    }
}
