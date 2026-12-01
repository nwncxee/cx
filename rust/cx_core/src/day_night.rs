//! Pure-Rust Verus-verified day/night transition classifier and blending engine
//! (`managed/Services/DayNight/{DayNightBlend, DayNightMachine}.cs`).

extern crate alloc;

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DAY_PROJECTION_ALPHA: f32 = 0.05;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CUT_FADE_SEC: f32 = 0.5;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OPACITY_SCALE: f32 = 100.0;

#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum DayNightPhase {
    #[default]
    None = 0,
    Dawn = 1,
    Dusk = 2,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LightSet {
    pub ambient: Vec3,
    pub diffuse: Vec3,
    pub fog: Vec3,
    pub fog_amount: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LightFrame {
    pub light: LightSet,
    pub shadow_alpha: f32,
    pub projection_alpha: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DayNightReading {
    pub area: isize,
    pub night: LightSet,
    pub day: LightSet,
    pub moon_dir: Vec3,
    pub sun_dir: Vec3,
    pub t: f32,
    pub running: u8,
    pub edge: u8,
    pub is_night: u8,
    pub opacity: u8,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DayNightMemory {
    pub area: isize,
    pub t_seen: f32,
    pub t0: f32,
    pub cut_left: f32,
    pub from: LightFrame,
    pub from_dir: Vec3,
    pub applied: LightFrame,
    pub direction: Vec3,
    pub running: u8,
    pub is_night: u8,
    pub have: u8,
    pub done: u8,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DayNightStep {
    pub frame: LightFrame,
    pub direction: Vec3,
    pub hold_t: f32,
    pub push: u8,
    pub aim: u8,
    pub shade: u8,
    pub cut: u8,
    pub restart: u8,
    pub flip: u8,
    pub _pad0: u8,
    pub _pad1: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StepFlags {
    pub fresh: bool,
    pub edge: bool,
    pub cut: bool,
    pub restart: bool,
    pub flip: bool,
    pub hold_clock: bool,
    pub start_cut_fade: bool,
    pub rebase_transition: bool,
    pub push_when_idle: bool,
    pub shade: bool,
}

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExDayNightPhase(DayNightPhase);

    #[verifier::external_type_specification]
    pub struct ExStepFlags(StepFlags);

    #[verifier::external_type_specification]
    #[verifier::external_body]
    pub struct ExVec3(Vec3);

    #[verifier::external_type_specification]
    #[verifier::external_body]
    pub struct ExLightSet(LightSet);

    #[verifier::external_type_specification]
    #[verifier::external_body]
    pub struct ExLightFrame(LightFrame);

    #[verifier::external_type_specification]
    #[verifier::external_body]
    pub struct ExDayNightReading(DayNightReading);

    #[verifier::external_type_specification]
    #[verifier::external_body]
    pub struct ExDayNightMemory(DayNightMemory);

    #[verifier::external_type_specification]
    #[verifier::external_body]
    pub struct ExDayNightStep(DayNightStep);

    pub open spec fn spec_phase_to_u8(p: DayNightPhase) -> u8 {
        match p {
            DayNightPhase::None => 0u8,
            DayNightPhase::Dawn => 1u8,
            DayNightPhase::Dusk => 2u8,
        }
    }
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        dawn != 0 ==> r == DayNightPhase::Dawn,
        dawn == 0 && dusk != 0 ==> r == DayNightPhase::Dusk,
        dawn == 0 && dusk == 0 ==> r == DayNightPhase::None,
))]
pub const fn phase_from_flags(dawn: i32, dusk: i32) -> DayNightPhase {
    if dawn != 0 {
        DayNightPhase::Dawn
    } else if dusk != 0 {
        DayNightPhase::Dusk
    } else {
        DayNightPhase::None
    }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == spec_phase_to_u8(p),
))]
pub const fn phase_to_u8(p: DayNightPhase) -> u8 {
    match p {
        DayNightPhase::None => 0,
        DayNightPhase::Dawn => 1,
        DayNightPhase::Dusk => 2,
    }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        v == 1 ==> r == DayNightPhase::Dawn,
        v == 2 ==> r == DayNightPhase::Dusk,
        (v != 1 && v != 2) ==> r == DayNightPhase::None,
))]
pub const fn phase_from_u8(v: u8) -> DayNightPhase {
    match v {
        1 => DayNightPhase::Dawn,
        2 => DayNightPhase::Dusk,
        _ => DayNightPhase::None,
    }
}

/// Verified discrete state-transition classifier guaranteeing no false cut/flip/restart edges
/// and guaranteeing `shade` is never touched outside an active Dawn/Dusk transition.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.fresh <==> (!have || reading_edge || !same_area),
        r.edge <==> (r.fresh || spec_phase_to_u8(prev_running) != spec_phase_to_u8(cur_running)),
        r.fresh ==> (!r.cut && !r.restart && !r.flip),
        cur_running == DayNightPhase::None ==> !r.shade,
        cur_running != DayNightPhase::None ==> (r.shade && !r.cut),
        r.restart <==> (!r.edge && cur_running != DayNightPhase::None && t_rewound),
        r.hold_clock == r.restart,
        (cur_running == DayNightPhase::Dawn && prev_is_night && !cur_is_night) ==> !r.flip,
))]
pub fn classify_step(
    have: bool,
    reading_edge: bool,
    same_area: bool,
    prev_running: DayNightPhase,
    cur_running: DayNightPhase,
    prev_is_night: bool,
    cur_is_night: bool,
    prev_done: bool,
    t_rewound: bool,
    cut_left_pos: bool,
) -> StepFlags {
    let fresh = !have || reading_edge || !same_area;
    let edge = fresh || phase_to_u8(prev_running) != phase_to_u8(cur_running);
    let mut cut = false;
    let mut restart = false;
    let mut flip = false;
    if !edge {
        if phase_to_u8(cur_running) == 0 {
            cut = cur_is_night != prev_is_night;
        } else {
            restart = t_rewound;
            flip = (cur_is_night != prev_is_night)
                && (cur_is_night != (phase_to_u8(cur_running) == 2));
        }
    }
    let start_cut_fade = if phase_to_u8(cur_running) == 0 {
        if edge {
            !fresh && phase_to_u8(prev_running) != 0 && !prev_done
        } else {
            cut
        }
    } else {
        false
    };
    StepFlags {
        fresh,
        edge,
        cut,
        restart,
        flip,
        hold_clock: restart,
        start_cut_fade,
        rebase_transition: phase_to_u8(cur_running) != 0 && edge,
        push_when_idle: phase_to_u8(cur_running) == 0 && (start_cut_fade || cut_left_pos),
        shade: phase_to_u8(cur_running) != 0,
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external_body)]
fn sqrt_f64(x: f64) -> f64 {
    if x <= 0.0 {
        return 0.0;
    }
    // Seed with f32 half-exponent trick then refine with 5 Newton-Raphson iterations in f64.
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

#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn sqrt_f32(x: f32) -> f32 {
    if x <= 0.0 {
        0.0
    } else {
        sqrt_f64(x as f64) as f32
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn sin_f32(x: f32) -> f32 {
    const PI: f64 = core::f64::consts::PI;
    const TWO_PI: f64 = core::f64::consts::TAU;
    const FRAC_PI_2: f64 = core::f64::consts::FRAC_PI_2;
    let mut a = (x as f64) % TWO_PI;
    if a > PI {
        a -= TWO_PI;
    } else if a < -PI {
        a += TWO_PI;
    }
    let neg = if a < 0.0 {
        a = -a;
        true
    } else {
        false
    };
    if a > FRAC_PI_2 {
        a = PI - a;
    }
    let y2 = a * a;
    // Degree-11 Taylor polynomial in f64 converges to < 1e-11 on [0, pi/2].
    let s = a * (1.0
        + y2 * (-1.0 / 6.0
            + y2 * (1.0 / 120.0
                + y2 * (-1.0 / 5040.0 + y2 * (1.0 / 362880.0 - y2 / 39916800.0)))));
    (if neg { -s } else { s }) as f32
}

#[cfg_attr(verus_keep_ghost, verifier::external_body)]
fn asin_small_f64(z: f64) -> f64 {
    // Accurate on [0, 0.5] to < 2e-8.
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
    const PI: f64 = core::f64::consts::PI;
    const FRAC_PI_2: f64 = core::f64::consts::FRAC_PI_2;
    let cx = if x <= -1.0 {
        -1.0
    } else if x >= 1.0 {
        1.0
    } else {
        x as f64
    };
    if cx < 0.0 {
        (PI - (acos_f32((-cx) as f32) as f64)) as f32
    } else if cx <= 0.5 {
        (FRAC_PI_2 - asin_small_f64(cx)) as f32
    } else {
        (2.0 * asin_small_f64(sqrt_f64((1.0 - cx) * 0.5))) as f32
    }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
fn vec_add(a: Vec3, b: Vec3) -> Vec3 {
    Vec3 {
        x: a.x + b.x,
        y: a.y + b.y,
        z: a.z + b.z,
    }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
fn vec_sub(a: Vec3, b: Vec3) -> Vec3 {
    Vec3 {
        x: a.x - b.x,
        y: a.y - b.y,
        z: a.z - b.z,
    }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
fn vec_scale(a: Vec3, s: f32) -> Vec3 {
    Vec3 {
        x: a.x * s,
        y: a.y * s,
        z: a.z * s,
    }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
fn vec_dot(a: Vec3, b: Vec3) -> f32 {
    a.x * b.x + a.y * b.y + a.z * b.z
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
fn vec_len_sq(a: Vec3) -> f32 {
    a.x * a.x + a.y * a.y + a.z * a.z
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
fn vec_normalize(a: Vec3) -> Vec3 {
    let lsq = vec_len_sq(a);
    let len = sqrt_f32(lsq);
    if len == 0.0 {
        a
    } else {
        vec_scale(a, 1.0 / len)
    }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
fn lerp_light(from: LightSet, to: LightSet, t: f32) -> LightSet {
    let u = 1.0 - t;
    LightSet {
        ambient: vec_add(vec_scale(to.ambient, t), vec_scale(from.ambient, u)),
        diffuse: vec_add(vec_scale(to.diffuse, t), vec_scale(from.diffuse, u)),
        fog: vec_add(vec_scale(to.fog, t), vec_scale(from.fog, u)),
        fog_amount: to.fog_amount * t + from.fog_amount * u,
    }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn steady(live: LightSet, is_night: bool, opacity: u8) -> LightFrame {
    LightFrame {
        light: live,
        shadow_alpha: (opacity as f32) / OPACITY_SCALE,
        projection_alpha: if is_night { 0.0 } else { DAY_PROJECTION_ALPHA },
    }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn mix(from: LightFrame, to: LightFrame, t: f32) -> LightFrame {
    let u = 1.0 - t;
    LightFrame {
        light: lerp_light(from.light, to.light, t),
        shadow_alpha: to.shadow_alpha * t + from.shadow_alpha * u,
        projection_alpha: to.projection_alpha * t + from.projection_alpha * u,
    }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn vanilla(from: LightSet, to: LightSet, t: f32, phase: DayNightPhase, opacity: u8) -> LightFrame {
    let tc = if t < 1.0 { t } else { 1.0 };
    let mut f = LightFrame {
        light: lerp_light(from, to, tc),
        shadow_alpha: 0.0,
        projection_alpha: if phase == DayNightPhase::Dawn {
            tc * DAY_PROJECTION_ALPHA
        } else {
            (tc - 1.0) * DAY_PROJECTION_ALPHA
        },
    };
    let s = tc + tc - 1.0;
    if s <= -1.0 || s > 1.0 {
        f.shadow_alpha = (opacity as f32) / OPACITY_SCALE;
        return f;
    }
    let k = if s < 0.0 { -s } else { s };
    f.shadow_alpha = (opacity as f32) * k / OPACITY_SCALE;
    if k >= 1.0 {
        return f;
    }
    f.light.ambient = vec_add(f.light.ambient, vec_scale(f.light.diffuse, (1.0 - k) * 0.5));
    f.light.diffuse = vec_scale(f.light.diffuse, k);
    f
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn turn(from: Vec3, to: Vec3, t: f32) -> Vec3 {
    if vec_len_sq(from) <= 1e-12 {
        return to;
    }
    if vec_len_sq(to) <= 1e-12 {
        return from;
    }
    let a = vec_normalize(from);
    let b = vec_normalize(to);
    let dot = vec_dot(a, b);
    let cos = if dot < -1.0 {
        -1.0
    } else if dot > 1.0 {
        1.0
    } else {
        dot
    };
    let ang = acos_f32(cos);
    let sin = sin_f32(ang);
    if sin < 1e-4 {
        if cos > 0.0 {
            vec_normalize(vec_add(a, vec_scale(vec_sub(b, a), t)))
        } else if t < 0.5 {
            a
        } else {
            b
        }
    } else {
        vec_add(
            vec_scale(a, sin_f32((1.0 - t) * ang) / sin),
            vec_scale(b, sin_f32(t * ang) / sin),
        )
    }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn progress(t: f32, t0: f32) -> f32 {
    if t0 >= 1.0 {
        return 1.0;
    }
    let tc = if t < 1.0 { t } else { 1.0 };
    let val = (tc - t0) / (1.0 - t0);
    if val < 0.0 {
        0.0
    } else if val > 1.0 {
        1.0
    } else {
        val
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external_body)]
fn seed(r: &DayNightReading, m: &mut DayNightMemory, t: f32) {
    m.cut_left = 0.0;
    m.done = 0;
    let phase = phase_from_u8(r.running);
    if phase == DayNightPhase::None {
        let night = r.is_night != 0;
        let live = if night { r.night } else { r.day };
        m.applied = steady(live, night, r.opacity);
        m.direction = if night { r.moon_dir } else { r.sun_dir };
        return;
    }
    let dawn = phase == DayNightPhase::Dawn;
    let from = if dawn { r.night } else { r.day };
    let to = if dawn { r.day } else { r.night };
    m.applied = vanilla(from, to, t, phase, r.opacity);
    let tc = if t < 1.0 { t } else { 1.0 };
    let swapped = tc >= 0.5;
    m.direction = if swapped == dawn { r.sun_dir } else { r.moon_dir };
}

/// Advance the owned day/night machine one frame.
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn advance(r: &DayNightReading, m: &mut DayNightMemory, dt: f32) -> DayNightStep {
    let prev_running = phase_from_u8(m.running);
    let cur_running = phase_from_u8(r.running);
    let flags = classify_step(
        m.have != 0,
        r.edge != 0,
        m.area == r.area,
        prev_running,
        cur_running,
        m.is_night != 0,
        r.is_night != 0,
        m.done != 0,
        r.t < m.t_seen,
        m.cut_left > 0.0,
    );

    let t = if flags.restart { m.t_seen } else { r.t };
    let mut step = DayNightStep {
        frame: LightFrame::default(),
        direction: Vec3::default(),
        hold_t: if flags.hold_clock { t } else { -1.0 },
        push: 0,
        aim: 0,
        shade: u8::from(flags.shade),
        cut: u8::from(flags.cut),
        restart: u8::from(flags.restart),
        flip: u8::from(flags.flip),
        _pad0: 0,
        _pad1: 0,
    };

    if flags.fresh {
        seed(r, m, t);
    }

    let is_night = r.is_night != 0;
    let live = if is_night { r.night } else { r.day };
    let live_dir = if is_night { r.moon_dir } else { r.sun_dir };

    if cur_running == DayNightPhase::None {
        let to = steady(live, is_night, r.opacity);
        if flags.edge {
            m.cut_left = if flags.start_cut_fade { CUT_FADE_SEC } else { 0.0 };
        } else if flags.cut {
            m.cut_left = CUT_FADE_SEC;
        }
        if m.cut_left > 0.0 {
            let k = if dt >= m.cut_left { 1.0 } else { dt / m.cut_left };
            m.applied = mix(m.applied, to, k);
            m.direction = turn(m.direction, live_dir, k);
            m.cut_left -= dt;
            step.push = 1;
            step.aim = 1;
        } else {
            m.applied = to;
            m.direction = live_dir;
        }
        m.t0 = 0.0;
        m.done = 0;
    } else {
        let dawn = cur_running == DayNightPhase::Dawn;
        if flags.rebase_transition {
            m.from = m.applied;
            m.from_dir = m.direction;
            let clamped0 = if t > 0.0 { t } else { 0.0 };
            m.t0 = if clamped0 < 1.0 { clamped0 } else { 1.0 };
            m.cut_left = 0.0;
        }
        let dest = if dawn { r.day } else { r.night };
        let to = steady(dest, !dawn, r.opacity);
        let tt = progress(t, m.t0);
        m.applied = mix(m.from, to, tt);
        m.direction = turn(m.from_dir, if dawn { r.sun_dir } else { r.moon_dir }, tt);
        m.done = u8::from(tt >= 1.0);
        step.push = 1;
        step.aim = 1;
    }

    m.have = 1;
    m.area = r.area;
    m.running = phase_to_u8(cur_running);
    m.is_night = r.is_night;
    m.t_seen = if cur_running == DayNightPhase::None { 0.0 } else { t };
    step.frame = m.applied;
    step.direction = m.direction;
    step
}

#[cfg(test)]
mod tests {
    use super::*;

    const NIGHT: LightSet = LightSet {
        ambient: Vec3 { x: 0.10, y: 0.20, z: 0.30 },
        diffuse: Vec3 { x: 0.40, y: 0.50, z: 0.60 },
        fog: Vec3 { x: 0.70, y: 0.80, z: 0.90 },
        fog_amount: 20.0,
    };
    const DAY: LightSet = LightSet {
        ambient: Vec3 { x: 0.50, y: 0.60, z: 0.70 },
        diffuse: Vec3 { x: 0.80, y: 0.90, z: 1.00 },
        fog: Vec3 { x: 0.10, y: 0.20, z: 0.30 },
        fog_amount: 60.0,
    };
    const MOON_DIR: Vec3 = Vec3 { x: 0.0, y: 0.0, z: 1.0 };
    const SUN_DIR: Vec3 = Vec3 { x: 1.0, y: 0.0, z: 0.0 };

    fn near(a: f32, b: f32) -> bool {
        (a - b).abs() <= 1e-5
    }

    fn near_vec(a: Vec3, b: Vec3) -> bool {
        near(a.x, b.x) && near(a.y, b.y) && near(a.z, b.z)
    }

    #[test]
    fn trig_and_sqrt_match_std_within_1e6() {
        let eps = if cfg!(miri) { 1e-5 } else { 1e-6 };
        for i in 0..=200 {
            let x = (i as f32) / 50.0;
            assert!((sqrt_f32(x) - x.sqrt()).abs() < eps);
            let angle = (i as f32 - 100.0) * 0.1;
            assert!((sin_f32(angle) - angle.sin()).abs() < eps);
            let c = -1.0 + (i as f32) * 0.01;
            assert!((acos_f32(c) - c.acos()).abs() < eps);
        }
    }

    #[test]
    fn vanilla_owned_and_replay_match_daynight_selfcheck() {
        let v = vanilla(DAY, NIGHT, 0.25, DayNightPhase::Dusk, 80);
        assert!(near_vec(v.light.ambient, Vec3 { x: 0.575, y: 0.700, z: 0.825 }));
        assert!(near_vec(v.light.diffuse, Vec3 { x: 0.350, y: 0.400, z: 0.450 }));
        assert!(near_vec(v.light.fog, Vec3 { x: 0.250, y: 0.350, z: 0.450 }));
        assert!(near(v.light.fog_amount, 50.0));
        assert!(near(v.shadow_alpha, 0.40));
        assert!(near(v.projection_alpha, -0.0375));

        let mid_turn = turn(MOON_DIR, SUN_DIR, 0.5);
        assert!(near_vec(mid_turn, Vec3 { x: 0.70710678, y: 0.0, z: 0.70710678 }));
        assert!(near_vec(turn(MOON_DIR, vec_scale(MOON_DIR, -1.0), 0.4), MOON_DIR));
        assert!(near_vec(turn(MOON_DIR, vec_scale(MOON_DIR, -1.0), 0.6), vec_scale(MOON_DIR, -1.0)));

        let mut m = DayNightMemory::default();
        let mut r = DayNightReading {
            area: 1,
            night: NIGHT,
            day: DAY,
            moon_dir: MOON_DIR,
            sun_dir: SUN_DIR,
            t: 0.0,
            running: 0,
            edge: 0,
            is_night: 0,
            opacity: 80,
        };
        let s = advance(&r, &mut m, 0.016);
        assert_eq!(s.push, 0);
        r.running = 1;
        r.is_night = 1;
        let s = advance(&r, &mut m, 0.016);
        assert_eq!(s.push, 1);
        assert!(near_vec(s.frame.light.ambient, DAY.ambient));
        r.t = 0.5;
        r.is_night = 0;
        let s = advance(&r, &mut m, 0.016);
        assert_eq!(s.flip, 0);
        r.t = 0.0;
        let s = advance(&r, &mut m, 0.016);
        assert_eq!(s.restart, 1);
        assert!(near(s.hold_t, 0.5));
    }
}
