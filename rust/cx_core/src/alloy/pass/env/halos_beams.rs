//! Halos & Beams (`Halos`, `Halos.Fade`, `Beams`, `Beams.Db`):
//! Verus-verified flare chain element bounds, stable texture batch sorting, fixed-point fade
//! clamping & monotonicity, beam capacity gating, and NaN/zero-vector-safe halo & beam solvers.

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

use crate::math::{abs_f32, max_f32, min_f32, sqrt_f32};

use super::types::*;

// ===========================================================================
// Verus-Verified Integer, Batch-Sort & Capacity Core
// ===========================================================================

/// Authored flare element count (`Halos.Elements`): minimum of all four parallel arrays so a short
/// array never reads out of bounds.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(n =>
    ensures
        n <= tex_len && n <= size_len && n <= pos_len && n <= col_len,
        n == tex_len || n == size_len || n == pos_len || n == col_len,
))]
pub const fn halo_elements_count(
    tex_len: usize,
    size_len: usize,
    pos_len: usize,
    col_len: usize,
) -> usize {
    let a = if tex_len < size_len { tex_len } else { size_len };
    let b = if pos_len < col_len { pos_len } else { col_len };
    if a < b { a } else { b }
}

/// Overflow-safe doubling capacity planner for staged halo arrays (`Halos.Reserve`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(cap =>
    ensures
        cap >= want,
        cap >= current,
))]
pub const fn halo_reserve_cap(current: usize, want: usize) -> usize {
    if want <= current {
        return current;
    }
    if current <= usize::MAX / 2 {
        let doubled = current * 2;
        if doubled >= want { doubled } else { want }
    } else {
        want
    }
}

/// Fixed-point millisecond halo fade step (`[0, HALO_FADE_MILLIS_MAX (1000)]`).
/// Proves clamping to `[0, 1000]` and monotonicity toward `1000` (visible) or `0` (occluded).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(next =>
    requires
        0 <= cur_millis && cur_millis <= HALO_FADE_MILLIS_MAX,
        step_millis >= 0,
    ensures
        0 <= next && next <= HALO_FADE_MILLIS_MAX,
        visible ==> next >= cur_millis,
        !visible ==> next <= cur_millis,
))]
pub const fn halo_fade_step_millis(cur_millis: i32, visible: bool, step_millis: i32) -> i32 {
    if visible {
        let rem = HALO_FADE_MILLIS_MAX - cur_millis;
        if step_millis >= rem {
            HALO_FADE_MILLIS_MAX
        } else {
            cur_millis + step_millis
        }
    } else if step_millis >= cur_millis {
        0
    } else {
        cur_millis - step_millis
    }
}

/// Stable insertion sort of staged halo texture keys & parallel indices (`Halos.Batch`).
/// Proves `tex_keys[0..count]` is monotonically non-decreasing after sorting.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    requires
        count <= old(tex_keys).len(),
        count <= old(order).len(),
    ensures
        final(tex_keys).len() == old(tex_keys).len(),
        final(order).len() == old(order).len(),
        forall|a: int, b: int| 0 <= a < b < count as int ==> final(tex_keys)@[a] <= final(tex_keys)@[b],
))]
pub fn halo_batch_sort_indices(tex_keys: &mut [u32], order: &mut [usize], count: usize) {
    if count <= 1 {
        return;
    }
    let mut i: usize = 1;
    while i < count {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                1 <= i,
                i <= count,
                count <= tex_keys.len(),
                count <= order.len(),
                tex_keys.len() == old(tex_keys).len(),
                order.len() == old(order).len(),
                forall|a: int, b: int| 0 <= a < b < i as int ==> tex_keys@[a] <= tex_keys@[b],
            ]);
            verus_builtin::decreases(count - i);
        });
        let key = tex_keys[i];
        let ord = order[i];
        let mut j = i;
        while j > 0 && tex_keys[j - 1] > key {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    0 <= j,
                    j <= i,
                    i < count,
                    count <= tex_keys.len(),
                    count <= order.len(),
                    tex_keys.len() == old(tex_keys).len(),
                    order.len() == old(order).len(),
                    forall|a: int, b: int| 0 <= a && a < b && b < (j as int) ==> tex_keys@[a] <= tex_keys@[b],
                    forall|a: int, b: int| (j as int) < a && a < b && b <= (i as int) ==> tex_keys@[a] <= tex_keys@[b],
                    forall|a: int, b: int| 0 <= a && a < (j as int) && (j as int) < b && b <= (i as int) ==> tex_keys@[a] <= tex_keys@[b],
                    forall|b: int| (j as int) < b && b <= (i as int) ==> key < tex_keys@[b],
                ]);
                verus_builtin::decreases(j);
            });
            tex_keys[j] = tex_keys[j - 1];
            order[j] = order[j - 1];
            j -= 1;
        }
        tex_keys[j] = key;
        order[j] = ord;
        i += 1;
    }
}

/// True iff another volumetric beam fits inside `BEAMS_MAX (2048)` (`Beams.EnrollDb`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        ok <==> count < BEAMS_MAX,
))]
pub const fn beam_can_enroll(count: usize) -> bool {
    count < BEAMS_MAX
}

/// Clamp staged beam count into `0..=BEAMS_MAX (2048)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(c =>
    ensures
        c <= BEAMS_MAX,
        count <= BEAMS_MAX ==> c == count,
        count > BEAMS_MAX ==> c == BEAMS_MAX,
))]
pub const fn beam_clamp_staged(count: usize) -> usize {
    if count > BEAMS_MAX {
        BEAMS_MAX
    } else {
        count
    }
}

// ===========================================================================
// Verus End-to-End Proofs
// ===========================================================================

#[cfg(verus_keep_ghost)]
verus! {
    /// Proves `halo_elements_count` never exceeds any of the 4 authored arrays and `beam_can_enroll`
    /// / `beam_clamp_staged` enforce `BEAMS_MAX`.
    pub fn prove_halo_elements_and_beam_cap(
        tex_len: usize,
        size_len: usize,
        pos_len: usize,
        col_len: usize,
        beam_count: usize,
    ) -> (out: (usize, bool, usize))
        ensures
            out.0 <= tex_len && out.0 <= size_len && out.0 <= pos_len && out.0 <= col_len,
            out.1 <==> beam_count < BEAMS_MAX,
            out.2 <= BEAMS_MAX,
    {
        let n = halo_elements_count(tex_len, size_len, pos_len, col_len);
        let ok = beam_can_enroll(beam_count);
        let clamped = beam_clamp_staged(beam_count);
        (n, ok, clamped)
    }

    /// Proves repeated halo fade updates stay strictly within `[0, 1000]` and move monotonically.
    pub fn prove_halo_fade_step_monotonicity(
        cur_millis: i32,
        step_a: i32,
        step_b: i32,
    ) -> (out: (i32, i32))
        requires
            0 <= cur_millis && cur_millis <= HALO_FADE_MILLIS_MAX,
            step_a >= 0,
            step_b >= 0,
        ensures
            0 <= out.0 && out.0 <= HALO_FADE_MILLIS_MAX,
            out.0 >= cur_millis,
            0 <= out.1 && out.1 <= HALO_FADE_MILLIS_MAX,
            out.1 <= out.0,
    {
        let up = halo_fade_step_millis(cur_millis, true, step_a);
        let down = halo_fade_step_millis(up, false, step_b);
        (up, down)
    }
}

// ===========================================================================
// NaN-Safe Floating-Point Kernels (External to Verus)
// ===========================================================================

/// Frame fade travel step (`Halos.FadeStep`): `3.0 * max(dt, 0.02)`, fixing `NaN`/`+Inf` `dt` bugs.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
pub fn halo_fade_step(dt: f32) -> f32 {
    if !dt.is_finite() {
        if dt.is_infinite() && dt > 0.0 {
            return HALO_FLARE_RATE * 1000.0;
        }
        return HALO_FLARE_RATE * HALO_FLARE_DT_FLOOR;
    }
    let clamped_dt = if dt <= HALO_FLARE_DT_FLOOR {
        HALO_FLARE_DT_FLOOR
    } else if dt > 1000.0 {
        1000.0
    } else {
        dt
    };
    HALO_FLARE_RATE * clamped_dt
}

/// Advance a halo fade value strictly within `[0.0, 1.0]` toward `1.0` (visible) or `0.0` (occluded).
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
pub fn halo_fade_advance(cur: f32, visible: bool, dt: f32) -> f32 {
    let base = clamp01_finite(cur);
    let step = halo_fade_step(dt);
    let next = if visible { base + step } else { base - step };
    clamp01_finite(next)
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
fn halo_finite_channel(c: f32) -> f32 {
    if c > 0.0 {
        min_f32(c, HALO_MAX_TINT)
    } else {
        0.0
    }
}

/// Staged halo colour = `colour + shift`, floored at 0 and capped finite (`Halos.Tint`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
pub fn halo_tint(colour: EnvVec3, shift: EnvVec3) -> EnvVec3 {
    EnvVec3 {
        x: halo_finite_channel(colour.x + shift.x),
        y: halo_finite_channel(colour.y + shift.y),
        z: halo_finite_channel(colour.z + shift.z),
    }
}

/// Camera-to-light flare radius gate (`Halos.Reaches`).
/// Fixes negative `flare_radius` bug where `(-r)^2 > 0` falsely admitted lights.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
pub fn halo_reaches(has_camera: bool, pos: EnvVec3, cam_pos: EnvVec3, flare_radius: f32) -> bool {
    if !flare_radius.is_finite() || flare_radius < 0.0 {
        return false;
    }
    if !has_camera {
        return true;
    }
    if !v3_finite(pos) || !v3_finite(cam_pos) {
        return false;
    }
    let dx = pos.x - cam_pos.x;
    let dy = pos.y - cam_pos.y;
    let dz = pos.z - cam_pos.z;
    let d2 = dx * dx + dy * dy + dz * dz;
    let r2 = flare_radius * flare_radius;
    d2.is_finite() && r2.is_finite() && d2 <= r2
}

/// Population gate for flare lights (`Halos.Flares`), NaN-safe.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn halo_flares(
    has_colors: bool,
    has_textures: bool,
    dynamic: bool,
    affect_dynamic: bool,
    pos: EnvVec3,
    colour: EnvVec3,
    radius: f32,
    multiplier: f32,
    adj_radius: f32,
    focus: EnvVec3,
    fog_end: f32,
) -> bool {
    if !has_colors || !has_textures || (!dynamic && !affect_dynamic) {
        return false;
    }
    if !v3_finite(pos) || !v3_finite(colour) || !v3_finite(focus) {
        return false;
    }
    if !radius.is_finite() || !(radius > 0.0 && radius < DIRECTIONAL_RANGE) {
        return false;
    }
    if !multiplier.is_finite() || !(multiplier > 0.0) {
        return false;
    }
    if colour.x == 0.0 && colour.y == 0.0 && colour.z == 0.0 {
        return false;
    }
    if !adj_radius.is_finite() || adj_radius < 0.0 {
        return false;
    }
    let safe_fog = if fog_end.is_finite() { fog_end } else { 0.0 };
    let reach = adj_radius + max_f32(HALO_MIN_FOCUS_REACH, safe_fog);
    if !reach.is_finite() {
        return false;
    }
    let dx = pos.x - focus.x;
    let dy = pos.y - focus.y;
    let dz = pos.z - focus.z;
    let d2 = dx * dx + dy * dy + dz * dz;
    d2.is_finite() && d2 < reach * reach
}

/// Overflow-free, NaN-safe unit vector normalizer for beam extrusion directions.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn safe_normalize_v3(v: EnvVec3) -> Option<EnvVec3> {
    if !v3_finite(v) {
        return None;
    }
    let m = max_f32(abs_f32(v.x), max_f32(abs_f32(v.y), abs_f32(v.z)));
    if !(m > 1e-18) {
        return None;
    }
    let sx = v.x / m;
    let sy = v.y / m;
    let sz = v.z / m;
    let len = sqrt_f32(sx * sx + sy * sy + sz * sz);
    if !len.is_finite() || len <= 0.0 {
        return None;
    }
    let inv = 1.0 / len;
    let out = EnvVec3 { x: sx * inv, y: sy * inv, z: sz * inv };
    if v3_finite(out) { Some(out) } else { None }
}

/// Validated unit beam direction from `FrameInputs.SunDir` (`Beams.DirectionDb`).
/// Fixes NaN/Inf/zero-length/huge-overflow vector bugs.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn beam_direction_from_sun(has_sun: bool, sun_dir: EnvVec3) -> BeamDirOut {
    if !has_sun {
        return BeamDirOut::default();
    }
    match safe_normalize_v3(sun_dir) {
        Some(dir) => BeamDirOut { valid: 1, _pad: [0; 3], dir },
        None => BeamDirOut::default(),
    }
}

/// Validated negated unit beam direction from an engine `PartLight` (`Beams.DirectionOf`).
/// Fixes NaN/Inf/zero-length/huge-overflow vector bugs.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn beam_direction_of_light(
    valid_light: bool,
    range: f32,
    cast_shadows: i32,
    kind: i32,
    pos: EnvVec3,
) -> BeamDirOut {
    if !valid_light
        || !range.is_finite()
        || range < DIRECTIONAL_RANGE
        || cast_shadows == 0
        || kind != 0
    {
        return BeamDirOut::default();
    }
    match safe_normalize_v3(pos) {
        Some(n) => BeamDirOut {
            valid: 1,
            _pad: [0; 3],
            dir: EnvVec3 { x: -n.x, y: -n.y, z: -n.z },
        },
        None => BeamDirOut::default(),
    }
}

/// Sanitize engine `projectionalpha` value (`Beams.StageVk`), rejecting NaN/Inf.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
pub fn beam_sanitize_alpha(has_alpha: bool, raw_alpha: f32) -> f32 {
    if !has_alpha || !raw_alpha.is_finite() {
        BEAM_DEFAULT_ALPHA
    } else {
        min_f32(abs_f32(raw_alpha), 1.0)
    }
}
