//! Verus-verified `EmitterSim` step/source/move/detonate/hold/no-texture planners &
//! NaN/Inf-guarded particle kinematics (`managed/Alloy/Scene/EmitterSim*.cs`),
//! complementing `crate::alloy::sims::emitter_pool`.

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

use crate::math::{
    abs_f32, clamp_f32, max_f32, sqrt_f32, v3_add, v3_cross, v3_dot, v3_len_sq, v3_norm,
    v3_scale, v3_sub,
};

use super::types::*;

// ===========================================================================
// 1. Verus-Verified Planners, Room Conservation, RNG, Hold, & Dedup
// ===========================================================================

/// Select the emitter particle mover from `MdlNodeEmitter` flag bits (`EmitterSim.Open`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(m =>
    ensures
        m == EMIT_MOVE_STANDARD || m == EMIT_MOVE_BEZIER || m == EMIT_MOVE_GRAV,
        (flags & EMIT_FLAG_P2P) == 0 ==> m == EMIT_MOVE_STANDARD,
        ((flags & EMIT_FLAG_P2P) != 0 && (flags & EMIT_FLAG_P2P_SEL) != 0) ==> m == EMIT_MOVE_BEZIER,
        ((flags & EMIT_FLAG_P2P) != 0 && (flags & EMIT_FLAG_P2P_SEL) == 0) ==> m == EMIT_MOVE_GRAV,
))]
pub const fn emit_select_mover(flags: i32) -> i32 {
    if (flags & EMIT_FLAG_P2P) == 0 {
        EMIT_MOVE_STANDARD
    } else if (flags & EMIT_FLAG_P2P_SEL) != 0 {
        EMIT_MOVE_BEZIER
    } else {
        EMIT_MOVE_GRAV
    }
}

/// Clamp a birth burst against remaining block room (`EmitterSim.Room`), conserving
/// `admitted + lost == max(births, 0)` and guaranteeing `live + admitted <= cap`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
    requires
        cap >= 0,
        live >= 0,
    ensures
        out.admitted >= 0,
        out.lost >= 0,
        births <= 0 ==> (out.admitted == 0 && out.lost == 0),
        births > 0 ==> (out.admitted as int) + (out.lost as int) == (births as int),
        live <= cap ==> (live as int) + (out.admitted as int) <= (cap as int),
        live > cap ==> (out.admitted == 0 && (births > 0 ==> out.lost == births)),
))]
pub const fn emit_room(cap: i32, live: i32, births: i32) -> EmitRoomOut {
    if births <= 0 {
        return EmitRoomOut { admitted: 0, lost: 0 };
    }
    let room = if live >= cap { 0 } else { cap - live };
    if births <= room {
        EmitRoomOut {
            admitted: births,
            lost: 0,
        }
    } else {
        EmitRoomOut {
            admitted: room,
            lost: births - room,
        }
    }
}

/// `EmitterSim.Mix`: deterministic xorshift32 step, guaranteed non-zero.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r != 0u32,
))]
pub const fn emit_rng_mix(mut x: u32) -> u32 {
    x ^= x << 13;
    x ^= x >> 17;
    x ^= x << 5;
    if x == 0 { 0x0123_4567u32 } else { x }
}

/// `EmitterSim.Rnd`: advance xorshift32 and return a bounded value in `[0, n)` (or `0` if `n <= 0`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        *final(st) != 0u32,
        n <= 0 ==> r == 0,
        n > 0 ==> (0 <= r && r < n),
))]
pub fn emit_rnd(st: &mut u32, n: i32) -> i32 {
    let next = emit_rng_mix(*st);
    *st = next;
    if n <= 0 {
        0
    } else {
        (next % (n as u32)) as i32
    }
}

/// Recursion depth guard for `EmitterSim.RequestBursts` (`EmitterSim.Detonate.cs`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        ok <==> (depth >= 0 && cap > 0 && depth < cap),
))]
pub const fn emit_detonate_depth_ok(depth: i32, cap: i32) -> bool {
    depth >= 0 && cap > 0 && depth < cap
}

/// Verify `EmitterSim.HoldTextures` selection count: only taken slots (`part >= 0`) with a non-zero
/// texture id hold their texture against eviction.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(held =>
    requires
        tab_n <= parts.len(),
        tab_n <= texes.len(),
    ensures
        held <= tab_n,
))]
pub fn emit_hold_count_slots(parts: &[i32], texes: &[u32], tab_n: usize) -> usize {
    let mut held: usize = 0;
    let mut i: usize = 0;
    while i < tab_n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= tab_n,
                held <= i,
                tab_n <= parts.len(),
                tab_n <= texes.len(),
            ]);
            verus_builtin::decreases(tab_n - i);
        });
        if parts[i] >= 0 && texes[i] != 0 {
            held += 1;
        }
        i += 1;
    }
    held
}

/// Case-insensitive ASCII byte equality for `EmitterSim.NoTexture` resref deduplication.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(eq =>
    ensures
        eq <==> (a.len() == b.len()
            && forall|k: int| 0 <= k < a.len() ==> spec_ascii_lower(a@[k]) == spec_ascii_lower(b@[k])),
))]
pub fn emit_resref_eq_ci(a: &[u8], b: &[u8]) -> bool {
    let n = a.len();
    if n != b.len() {
        return false;
    }
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n == a.len(),
                n == b.len(),
                forall|k: int| 0 <= k < i as int ==> spec_ascii_lower(a@[k]) == spec_ascii_lower(b@[k]),
            ]);
            verus_builtin::decreases(n - i);
        });
        let ca = if a[i] >= b'A' && a[i] <= b'Z' { a[i] + 32 } else { a[i] };
        let cb = if b[i] >= b'A' && b[i] <= b'Z' { b[i] + 32 } else { b[i] };
        if ca != cb {
            return false;
        }
        i += 1;
    }
    true
}

/// Verus-verified `EmitterSim.Want` upper bound clamping helper (in `[1, EMIT_MAX_SLOTS]`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        1 <= r && r <= EMIT_MAX_SLOTS,
))]
pub const fn emit_clamp_want(raw: i64) -> i32 {
    if raw < 1 {
        1
    } else if raw > EMIT_MAX_SLOTS as i64 {
        EMIT_MAX_SLOTS
    } else {
        raw as i32
    }
}

// ===========================================================================
// 2. Float Kinematics & Planners (External to Verus, NaN/Inf-guarded)
// ===========================================================================

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn v3_from(a: [f32; 3]) -> Vec3F {
    Vec3F { x: a[0], y: a[1], z: a[2] }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn v3_to(v: Vec3F) -> [f32; 3] {
    [v.x, v.y, v.z]
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn v3_is_finite(v: Vec3F) -> bool {
    v.x.is_finite() && v.y.is_finite() && v.z.is_finite()
}

/// Overflow- and NaN-safe `EmitterSim.Want`: computes required block particle capacity in `[1, EMIT_MAX_SLOTS]`.
/// Fixes `EmitterSim.cs:1733-1744` where huge `rate * life` overflowed `i32` to negative and shrank to `1`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn emit_want_f32(mode: i32, rate: f32, life: f32, dt: f32) -> i32 {
    if mode == EMIT_MODE_SINGLE {
        return 1;
    }
    let r = if rate.is_finite() && rate > 0.0 {
        rate as f64
    } else {
        0.0
    };
    let l = if life.is_finite() && life > 0.0 {
        life as f64
    } else {
        0.0
    };
    let d = if dt.is_finite() && dt > 0.0 {
        dt as f64
    } else {
        0.0
    };
    let max_f = EMIT_MAX_SLOTS as f64;
    let raw_f = match mode {
        EMIT_MODE_LIGHTNING => r,
        EMIT_MODE_EXPLOSION => r + r * l + 1.0,
        _ => r * l + 2.0 + d * r,
    };
    if !raw_f.is_finite() || raw_f >= max_f {
        EMIT_MAX_SLOTS
    } else {
        emit_clamp_want(raw_f as i64)
    }
}

/// NaN/negative-travel-guarded `EmitterSim.ViewRadiusOf`.
/// Fixes `EmitterSim.Source.cs:648-659` where negative `vel + randVel + wind` produced a negative
/// cull radius and falsely culled in-view emitters.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn emit_view_radius_of(
    mass: f32,
    life: f32,
    vel: f32,
    rand_vel: f32,
    wind: f32,
    size_start_x: f32,
    size_end_x: f32,
    size_start_y: f32,
    size_end_y: f32,
    size_mid: f32,
    size_mid_y: f32,
) -> f32 {
    let m = if mass.is_finite() { mass } else { 0.0 };
    let l = if life.is_finite() && life > 0.0 { life } else { 0.0 };
    let v = if vel.is_finite() { vel } else { 0.0 };
    let rv = if rand_vel.is_finite() { rand_vel } else { 0.0 };
    let w = if wind.is_finite() && wind > 0.0 { wind } else { 0.0 };

    let accel = abs_f32(m * EMIT_GRAVITY);
    let travel = max_f32(0.0, accel * 0.5 * l * l + (v + rv + w) * l);

    let sx0 = if size_start_x.is_finite() { size_start_x } else { 0.0 };
    let sx1 = if size_end_x.is_finite() { size_end_x } else { 0.0 };
    let smx = if size_mid.is_finite() { size_mid } else { 0.0 };
    let sy0 = if size_start_y.is_finite() { size_start_y } else { 0.0 };
    let sy1 = if size_end_y.is_finite() { size_end_y } else { 0.0 };
    let smy = if size_mid_y.is_finite() { size_mid_y } else { 0.0 };

    let hx = max_f32(0.0, max_f32(smx, max_f32(sx1, sx0)) * 0.5);
    let mut hy = max_f32(0.0, max_f32(smy, max_f32(sy1, sy0)) * 0.5);
    if hy <= 0.0 {
        hy = hx;
    }
    let rad = travel + sqrt_f32(hx * hx + hy * hy);
    if rad.is_finite() && rad >= 0.0 {
        rad
    } else {
        EMIT_EFFECT_RADIUS
    }
}

/// `EmitterSim.RadiusArm`: selects fixed effect radius, p2p target distance, or `max(ballistic, chunk_reach)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn emit_radius_arm(
    effect: bool,
    aimed: bool,
    target_dist: f32,
    ballistic: f32,
    chunk_reach: f32,
) -> f32 {
    if effect {
        EMIT_EFFECT_RADIUS
    } else if aimed {
        if target_dist.is_finite() && target_dist >= 0.0 {
            target_dist
        } else {
            0.0
        }
    } else {
        let b = if ballistic.is_finite() && ballistic >= 0.0 {
            ballistic
        } else {
            0.0
        };
        let c = if chunk_reach.is_finite() && chunk_reach >= 0.0 {
            chunk_reach
        } else {
            0.0
        };
        max_f32(b, c)
    }
}

/// NaN-safe `EmitterSim.ShouldDeferExplosionBurst`.
/// Fixes `EmitterSim.Step.cs:243` where `NaN` `dt` poisoned `tex_wait`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn emit_should_defer_explosion_burst(
    chunk: bool,
    asked: bool,
    birth_rate: i32,
    mode_clock: f32,
    tex_pending: bool,
    dt: f32,
    tex_wait: f32,
) -> EmitDeferOut {
    let cur_wait = if tex_wait.is_finite() && tex_wait >= 0.0 {
        tex_wait
    } else {
        0.0
    };
    if chunk || !asked || birth_rate <= 0 || !mode_clock.is_finite() || mode_clock >= 1.0 || !tex_pending
    {
        return EmitDeferOut {
            defer: 0,
            _pad: [0; 3],
            next_wait: cur_wait,
        };
    }
    let add = if dt.is_finite() && dt > 0.0 { dt } else { 0.0 };
    let next = cur_wait + add;
    EmitDeferOut {
        defer: u8::from(next < EMIT_EXPLOSION_TEX_WAIT_MAX),
        _pad: [0; 3],
        next_wait: next,
    }
}

/// `EmitterSim.Basis`: rebuild column-major 3x3 spawn basis `(bx, by, bz)` from WXYZ quaternion.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn emit_basis_from_quat(o: QuatWxyz) -> EmitBasisOut {
    if !o.w.is_finite() || !o.x.is_finite() || !o.y.is_finite() || !o.z.is_finite() {
        return EmitBasisOut {
            bx: Vec3F { x: 1.0, y: 0.0, z: 0.0 },
            by: Vec3F { x: 0.0, y: 1.0, z: 0.0 },
            bz: Vec3F { x: 0.0, y: 0.0, z: 1.0 },
        };
    }
    let (w, x, y, z) = (o.w, o.x, o.y, o.z);
    EmitBasisOut {
        bx: Vec3F {
            x: 1.0 - 2.0 * (y * y + z * z),
            y: 2.0 * (x * y + z * w),
            z: 2.0 * (x * z - w * y),
        },
        by: Vec3F {
            x: 2.0 * (x * y - z * w),
            y: 1.0 - 2.0 * (z * z + x * x),
            z: 2.0 * (y * z + w * x),
        },
        bz: Vec3F {
            x: 2.0 * (x * z + w * y),
            y: 2.0 * (y * z - w * x),
            z: 1.0 - 2.0 * (x * x + y * y),
        },
    }
}

/// `EmitterSim.QuatZ`: local Z launch axis of a WXYZ quaternion.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn emit_quat_z(q: QuatWxyz) -> Vec3F {
    if !q.w.is_finite() || !q.x.is_finite() || !q.y.is_finite() || !q.z.is_finite() {
        return Vec3F { x: 0.0, y: 0.0, z: 1.0 };
    }
    Vec3F {
        x: 2.0 * (q.x * q.z + q.w * q.y),
        y: 2.0 * (q.y * q.z - q.w * q.x),
        z: 1.0 - 2.0 * (q.x * q.x + q.y * q.y),
    }
}

/// `EmitterSim.Roll`: advance roll angle wrapped into `[-EMIT_TWO_PI, EMIT_TWO_PI]`.
/// Fixes `EmitterSim.Step.cs:563-564` single-subtraction failure on huge `rate * dt` and NaN propagation.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn emit_roll_step(roll: f32, rate: f32, dt: f32) -> f32 {
    let base = if roll.is_finite() { roll } else { 0.0 };
    if !rate.is_finite() || !dt.is_finite() || rate == 0.0 || dt == 0.0 {
        return base;
    }
    let mut r = base + rate * dt;
    if !r.is_finite() {
        return 0.0;
    }
    if r > EMIT_TWO_PI || r < -EMIT_TWO_PI {
        let turns = crate::math::floor_f32(r / EMIT_TWO_PI);
        r -= turns * EMIT_TWO_PI;
        if r > EMIT_TWO_PI {
            r -= EMIT_TWO_PI;
        } else if r < -EMIT_TWO_PI {
            r += EMIT_TWO_PI;
        }
    }
    r
}

/// NaN/negative-dt-safe `EmitterSim.Blur` trail position lerp.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn emit_blur_lerp(prev_pos: Vec3F, pos: Vec3F, blur_len: f32, dt: f32) -> Vec3F {
    if !v3_is_finite(prev_pos) || !v3_is_finite(pos) {
        return if v3_is_finite(pos) { pos } else { Vec3F::default() };
    }
    if !blur_len.is_finite() || blur_len <= 0.0 || !dt.is_finite() || dt <= 0.0 {
        return prev_pos;
    }
    let t = clamp_f32(dt / blur_len, 0.0, 1.0);
    let it = 1.0 - t;
    Vec3F {
        x: prev_pos.x * it + pos.x * t,
        y: prev_pos.y * it + pos.y * t,
        z: prev_pos.z * it + pos.z * t,
    }
}

/// Overflow- and NaN-safe time-metered fountain birth planner (`EmitterSim.FountainBirth`).
/// Returns `(room_out, next_acc)` where `room_out.admitted <= max(cap - live, 0)`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn emit_fountain_plan(
    spawn_acc: f32,
    rate: f32,
    dt: f32,
    cap: i32,
    live: i32,
) -> (EmitRoomOut, f32) {
    let cur_acc = if spawn_acc.is_finite() && spawn_acc >= 0.0 {
        spawn_acc
    } else {
        0.0
    };
    if !rate.is_finite() || rate < 1.0 {
        return (EmitRoomOut { admitted: 0, lost: 0 }, cur_acc);
    }
    let step_dt = if dt.is_finite() && dt > 0.0 { dt } else { 0.0 };
    let acc = cur_acc + step_dt;
    let spacing = 1.0 / rate;
    if acc < spacing {
        return (EmitRoomOut { admitted: 0, lost: 0 }, acc);
    }
    let raw_f = (acc as f64) * (rate as f64);
    let raw_births = if !raw_f.is_finite() || raw_f >= (EMIT_MAX_SLOTS as f64) {
        EMIT_MAX_SLOTS
    } else if raw_f <= 0.0 {
        0
    } else {
        raw_f as i32
    };
    let room = emit_room(if cap > 0 { cap } else { 0 }, if live > 0 { live } else { 0 }, raw_births);
    (room, 0.0)
}

/// Any unit vector perpendicular to `v` (`EmitterSim.Perp`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn emit_perp(v: Vec3F) -> Vec3F {
    let a = if abs_f32(v.x) <= abs_f32(v.y) && abs_f32(v.x) <= abs_f32(v.z) {
        [1.0, 0.0, 0.0]
    } else if abs_f32(v.y) <= abs_f32(v.z) {
        [0.0, 1.0, 0.0]
    } else {
        [0.0, 0.0, 1.0]
    };
    v3_from(v3_norm(v3_cross(v3_to(v), a)))
}

/// Shortest WXYZ quaternion carrying unit `from` onto unit `to` (`EmitterSim.RotationArc`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn emit_rotation_arc(from: Vec3F, to: Vec3F) -> QuatWxyz {
    if !v3_is_finite(from) || !v3_is_finite(to) {
        return QuatWxyz { w: 1.0, x: 0.0, y: 0.0, z: 0.0 };
    }
    let f = v3_to(from);
    let t = v3_to(to);
    let d = v3_dot(f, t);
    if !d.is_finite() || d >= 1.0 - 1e-6 {
        return QuatWxyz { w: 1.0, x: 0.0, y: 0.0, z: 0.0 };
    }
    if d <= -1.0 + 1e-6 {
        let any = emit_perp(from);
        return QuatWxyz { w: 0.0, x: any.x, y: any.y, z: any.z };
    }
    let c = v3_cross(f, t);
    let s = sqrt_f32(2.0 * (1.0 + d));
    if !(s > 1e-12) {
        return QuatWxyz { w: 1.0, x: 0.0, y: 0.0, z: 0.0 };
    }
    QuatWxyz {
        w: s * 0.5,
        x: c[0] / s,
        y: c[1] / s,
        z: c[2] / s,
    }
}

/// Closest point on segment `a..b` to `p` (`EmitterSim.Nearest`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn emit_nearest_on_segment(a: Vec3F, b: Vec3F, p: Vec3F) -> Vec3F {
    if !v3_is_finite(a) || !v3_is_finite(b) || !v3_is_finite(p) {
        return if v3_is_finite(a) { a } else { Vec3F::default() };
    }
    let ab = v3_sub(v3_to(b), v3_to(a));
    let len = v3_len_sq(ab);
    if !(len > 0.0) || !len.is_finite() {
        return a;
    }
    let t = clamp_f32(v3_dot(v3_sub(v3_to(p), v3_to(a)), ab) / len, 0.0, 1.0);
    v3_from(v3_add(v3_to(a), v3_scale(ab, t)))
}

/// NaN-safe standard bounce reflection, damping, and landing (`EmitterSim.LandStandard`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn emit_land_standard(
    co: f32,
    chunk: bool,
    size_start: f32,
    pos: Vec3F,
    vel: Vec3F,
    n_in: Vec3F,
    dt: f32,
) -> EmitBounceOut {
    let p0 = if v3_is_finite(pos) { pos } else { Vec3F::default() };
    let v0 = if v3_is_finite(vel) { vel } else { Vec3F::default() };
    let n = if v3_is_finite(n_in) && v3_len_sq(v3_to(n_in)) > 1e-12 {
        n_in
    } else {
        Vec3F { x: 0.0, y: 0.0, z: 1.0 }
    };
    let co_safe = if co.is_finite() { co } else { 0.0 };
    let sz_safe = if size_start.is_finite() { size_start } else { 0.0 };

    let (new_vel, land) = if co_safe == 0.0 {
        (Vec3F::default(), true)
    } else {
        let k = if dt.is_finite() && dt > 0.0 {
            clamp_f32(EMIT_DT_REF / dt, EMIT_MIN_BOUNCE_SCALE, 1.0)
        } else {
            1.0
        };
        let nv = v3_dot(v3_to(n), v3_to(v0));
        let rx = v0.x - 2.0 * nv * n.x;
        let ry = v0.y - 2.0 * nv * n.y;
        let rz = v0.z - 2.0 * nv * n.z;
        let v = Vec3F {
            x: rx * EMIT_BOUNCE_LOSS,
            y: ry * EMIT_BOUNCE_LOSS,
            z: rz * EMIT_BOUNCE_LOSS * co_safe * k,
        };
        let lsq = v3_len_sq(v3_to(v));
        (v, !lsq.is_finite() || lsq < EMIT_LAND_SPEED_SQ)
    };

    if !land {
        return EmitBounceOut {
            pos: v3_from(v3_add(v3_to(p0), v3_scale(v3_to(n), EMIT_BOUNCE_BIAS))),
            vel: new_vel,
            quat: QuatWxyz { w: 1.0, x: 0.0, y: 0.0, z: 0.0 },
            splat_normal: Vec3F::default(),
            landed: 0,
            _pad: [0; 3],
        };
    }

    let lift = EMIT_LAND_LIFT + if chunk { sz_safe } else { 0.0 };
    EmitBounceOut {
        pos: v3_from(v3_add(v3_to(p0), v3_scale(v3_to(n), lift))),
        vel: new_vel,
        quat: emit_rotation_arc(Vec3F { x: 0.0, y: 0.0, z: 1.0 }, n),
        splat_normal: n,
        landed: 1,
        _pad: [0; 3],
    }
}

/// NaN-safe P2P bounce reflection and landing (`EmitterSim.LandP2p`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn emit_land_p2p(
    co: f32,
    chunk: bool,
    size_start: f32,
    pos: Vec3F,
    vel: Vec3F,
    n_in: Vec3F,
) -> EmitBounceOut {
    let p0 = if v3_is_finite(pos) { pos } else { Vec3F::default() };
    let v0 = if v3_is_finite(vel) { vel } else { Vec3F::default() };
    let n = if v3_is_finite(n_in) && v3_len_sq(v3_to(n_in)) > 1e-12 {
        n_in
    } else {
        Vec3F { x: 0.0, y: 0.0, z: 1.0 }
    };
    let co_safe = if co.is_finite() { co } else { 0.0 };
    let sz_safe = if size_start.is_finite() { size_start } else { 0.0 };

    let nv = v3_dot(v3_to(n), v3_to(v0));
    let v = Vec3F {
        x: (v0.x - 2.0 * nv * n.x) * co_safe,
        y: (v0.y - 2.0 * nv * n.y) * co_safe,
        z: (v0.z - 2.0 * nv * n.z) * co_safe,
    };
    let lsq = v3_len_sq(v3_to(v));
    let land = !lsq.is_finite() || lsq < EMIT_LAND_SPEED_SQ;
    let mut lift = EMIT_P2P_HIT_LIFT;
    if land {
        lift += EMIT_LAND_LIFT;
    }
    if chunk {
        lift += sz_safe;
    }
    EmitBounceOut {
        pos: v3_from(v3_add(v3_to(p0), v3_scale(v3_to(n), lift))),
        vel: v,
        quat: if land {
            emit_rotation_arc(Vec3F { x: 0.0, y: 0.0, z: 1.0 }, n)
        } else {
            QuatWxyz { w: 1.0, x: 0.0, y: 0.0, z: 0.0 }
        },
        splat_normal: if land { n } else { Vec3F::default() },
        landed: u8::from(land),
        _pad: [0; 3],
    }
}

// ===========================================================================
// 3. End-to-End Verus Proof Lemma
// ===========================================================================

#[cfg(verus_keep_ghost)]
verus! {
    /// Proves particle room conservation for any emitter step: `admitted + lost == births`,
    /// `live + admitted <= cap`, and `emit_clamp_want` stays inside `[1, EMIT_MAX_SLOTS]`.
    pub proof fn prove_emitter_room_conservation(cap: i32, live: i32, births: i32, raw_want: i64)
        requires
            cap >= 0,
            0 <= live <= cap,
            births >= 0,
        ensures
            ({
                let room: int = (cap as int) - (live as int);
                let admitted: int = if (births as int) <= room { births as int } else { room };
                let lost: int = (births as int) - admitted;
                admitted >= 0
                    && lost >= 0
                    && (admitted as int) + (lost as int) == (births as int)
                    && (live as int) + (admitted as int) <= (cap as int)
            }),
            ({
                let w = if raw_want < 1 { 1i32 } else if raw_want > EMIT_MAX_SLOTS as i64 { EMIT_MAX_SLOTS } else { raw_want as i32 };
                1 <= w && w <= EMIT_MAX_SLOTS
            }),
    {
    }
}
