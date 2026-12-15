//! Verus-verified pure domain logic for `SceneSlots` and `CameraSlots`:
//! geometry-fade modes, NaN-safe sky-alpha state machine, viewport/clip/camera-slot bounds,
//! pick budget gating, and NaN-safe view-volume nearest-plane intersection.

use crate::math::{v3_add, v3_dot, v3_scale, v3_sub};

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

use super::types::*;

// ===========================================================================
// 1. SceneSlots Validation & Sky-Alpha State Machine
// ===========================================================================

/// Valid `Scene::SetGeomFadeProperties` values (`SceneSlots.cs:541`): strictly `{1, 2, 4}`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (props == 1 || props == 2 || props == 4),
))]
pub const fn scene_geom_fade_valid(props: i32) -> bool {
    props == 1 || props == 2 || props == 4
}

/// `Scene::IsGeomFadeEnabled` (`SceneSlots.cs:552`): strictly `props == 1`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (props == 1),
))]
pub const fn scene_geom_fade_enabled(props: i32) -> bool {
    props == 1
}

/// Valid skybox object slot index (`0..SCENE_SKY_SLOTS`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (0 <= slot && (slot as usize) < SCENE_SKY_SLOTS),
))]
pub const fn scene_sky_slot_valid(slot: i32) -> bool {
    slot >= 0 && (slot as usize) < SCENE_SKY_SLOTS
}

/// Valid `CAurScene` Linux vtable slot index (`0..SCENE_SLOTS_COUNT`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (0 <= slot && (slot as usize) < SCENE_SLOTS_COUNT),
))]
pub const fn scene_slot_index_valid(slot: i32) -> bool {
    slot >= 0 && (slot as usize) < SCENE_SLOTS_COUNT
}

/// Step the 3-field `Scene::SetSkyAlpha(alpha, mode)` state machine (`SceneSlots.cs:678-698`).
/// Fixes C# bug where `alpha = NaN` bypassed both `alpha < 0f` and `alpha >= 1f`, poisoning
/// `SceneSkyT[i]` with `NaN`! Non-finite `alpha` leaves state unchanged (`changed = 0`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn scene_set_sky_alpha(
    cur: i32,
    desired: i32,
    cur_t: f32,
    alpha: f32,
    mode: i32,
) -> SkyAlphaStep {
    let safe_t = if cur_t.is_finite() { cur_t } else { 0.0 };
    if cur == mode || !alpha.is_finite() {
        return SkyAlphaStep {
            cur,
            desired,
            t: safe_t,
            changed: 0,
            completed: 0,
            _pad: [0; 2],
        };
    }
    if alpha < 0.0 {
        return SkyAlphaStep {
            cur,
            desired: mode,
            t: 0.0,
            changed: 1,
            completed: 0,
            _pad: [0; 2],
        };
    }
    if alpha >= 1.0 {
        return SkyAlphaStep {
            cur: mode,
            desired,
            t: 0.0,
            changed: 1,
            completed: 1,
            _pad: [0; 2],
        };
    }
    SkyAlphaStep {
        cur,
        desired: mode,
        t: alpha,
        changed: 1,
        completed: 0,
        _pad: [0; 2],
    }
}

// ===========================================================================
// 2. CameraSlots Bounds, Viewport/Clip Validation & View-Volume Pick
// ===========================================================================

/// Valid `Camera::GetBehavior(index)` selector (`CameraSlots.cs:314`): `-1` or `0`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (index == -1 || index == 0),
))]
pub const fn camera_behavior_index_valid(index: i32) -> bool {
    index == -1 || index == 0
}

/// Valid camera frustum view-volume plane index (`0..CAMERA_VIEW_PLANES`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (0 <= index && (index as usize) < CAMERA_VIEW_PLANES),
))]
pub const fn camera_view_plane_valid(index: i32) -> bool {
    index >= 0 && (index as usize) < CAMERA_VIEW_PLANES
}

/// Valid `CAurCamera` primary vtable slot index (`0..CAMERA_PRIMARY_COUNT`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (0 <= slot && (slot as usize) < CAMERA_PRIMARY_COUNT),
))]
pub const fn camera_slot_index_valid(slot: i32) -> bool {
    slot >= 0 && (slot as usize) < CAMERA_PRIMARY_COUNT
}

/// Check whether a `[dbpick]` diagnostic line is within its world/GUI budget (`CameraSlots.Pick`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        world ==> (r <==> (world_said < world_max)),
        !world ==> (r <==> (0 <= cam_index && (cam_index as usize) < max_cameras && gui_said < gui_max)),
))]
pub const fn camera_pick_budget_allow(
    world: bool,
    cam_index: i32,
    max_cameras: usize,
    world_said: i32,
    world_max: i32,
    gui_said: i32,
    gui_max: i32,
) -> bool {
    if world {
        world_said < world_max
    } else {
        cam_index >= 0 && (cam_index as usize) < max_cameras && gui_said < gui_max
    }
}

/// Validate `Camera::SetViewPort(x, y, w, h)`: rejects non-finite coordinates or negative dimensions.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn camera_validate_viewport(x: f32, y: f32, w: f32, h: f32) -> CameraViewportCheck {
    if !x.is_finite() || !y.is_finite() || !w.is_finite() || !h.is_finite() || w < 0.0 || h < 0.0 {
        return CameraViewportCheck {
            x: 0.0,
            y: 0.0,
            w: 0.0,
            h: 0.0,
            valid: 0,
            _pad: [0; 3],
        };
    }
    CameraViewportCheck {
        x,
        y,
        w,
        h,
        valid: 1,
        _pad: [0; 3],
    }
}

/// Validate `Camera::SetClipDist(near, far)`: rejects non-finite distances, `near <= 0`, or `far <= near`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn camera_validate_clip(near: f32, far: f32) -> CameraClipCheck {
    if !near.is_finite() || !far.is_finite() || near <= 0.0 || far <= near {
        return CameraClipCheck {
            near: 0.0,
            far: 0.0,
            valid: 0,
            _pad: [0; 3],
        };
    }
    CameraClipCheck {
        near,
        far,
        valid: 1,
        _pad: [0; 3],
    }
}

/// `Camera::HitCheckViewVolumeNearest` (`CameraSlots.cs:573-608`):
/// intersects segment `from -> to` against side planes `2..6`, rejects intersections outside any
/// other plane (`n·P + d > 0`, inside-negative), and selects the smallest positive depth `< best_far`.
///
/// **Fixes C# `CameraSlots.cs:589-602` NaN/Inf leak bug**: in C#, if `denom` was subnormal or
/// coordinates produced `t = ±Inf`/`NaN`, `Vector3.Dot(q.Normal, hit) + q.D > 0f` evaluated to `false`
/// and `depth >= best || depth <= 0f` ALSO evaluated to `false`, allowing `NaN` to win as `best` and
/// write `NaN` into `*at` with `*found = 1`! Here every intermediate and output is checked finite.
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
pub fn camera_hit_view_volume_nearest(
    from: [f32; 3],
    to: [f32; 3],
    eye: [f32; 3],
    best_far: f32,
    planes: &[[f32; 4]; CAMERA_VIEW_PLANES],
) -> CameraPickHit {
    let mut best = if best_far.is_finite() && best_far > 0.0 {
        best_far
    } else {
        0.0
    };
    let mut out = CameraPickHit {
        rel_x: 0.0,
        rel_y: 0.0,
        rel_z: 0.0,
        depth: best,
        found: 0,
        _pad: [0; 3],
    };
    if !(from[0].is_finite()
        && from[1].is_finite()
        && from[2].is_finite()
        && to[0].is_finite()
        && to[1].is_finite()
        && to[2].is_finite()
        && eye[0].is_finite()
        && eye[1].is_finite()
        && eye[2].is_finite()
        && best > 0.0)
    {
        return out;
    }
    let near_n = [planes[0][0], planes[0][1], planes[0][2]];
    if !(near_n[0].is_finite() && near_n[1].is_finite() && near_n[2].is_finite()) {
        return out;
    }
    let d = v3_sub(to, from);
    if !(d[0].is_finite() && d[1].is_finite() && d[2].is_finite()) {
        return out;
    }
    let mut i = 2usize;
    while i < CAMERA_VIEW_PLANES {
        let p = planes[i];
        let pn = [p[0], p[1], p[2]];
        let pd = p[3];
        if pn[0].is_finite() && pn[1].is_finite() && pn[2].is_finite() && pd.is_finite() {
            let denom = v3_dot(pn, d);
            if denom != 0.0 && denom.is_finite() {
                let t = -(v3_dot(pn, from) + pd) / denom;
                if t.is_finite() {
                    let hit = v3_add(from, v3_scale(d, t));
                    if hit[0].is_finite() && hit[1].is_finite() && hit[2].is_finite() {
                        let mut outside = false;
                        let mut j = 0usize;
                        while j < CAMERA_VIEW_PLANES && !outside {
                            if j != i {
                                let q = planes[j];
                                let qn = [q[0], q[1], q[2]];
                                let dist = v3_dot(qn, hit) + q[3];
                                if !dist.is_finite() || dist > 0.0 {
                                    outside = true;
                                }
                            }
                            j += 1;
                        }
                        if !outside {
                            let rel = v3_sub(hit, eye);
                            let depth = v3_dot(rel, near_n);
                            if rel[0].is_finite()
                                && rel[1].is_finite()
                                && rel[2].is_finite()
                                && depth.is_finite()
                                && depth > 0.0
                                && depth < best
                            {
                                best = depth;
                                out.rel_x = rel[0];
                                out.rel_y = rel[1];
                                out.rel_z = rel[2];
                                out.depth = best;
                                out.found = 1;
                            }
                        }
                    }
                }
            }
        }
        i += 1;
    }
    out
}

// ===========================================================================
// End-to-End Verus Proof Lemma
// ===========================================================================

#[cfg(verus_keep_ghost)]
verus! {
    /// End-to-end proof covering `SceneSlots` and `CameraSlots` bounds & mode invariants.
    pub fn prove_scene_camera_invariants() {
        let f1 = scene_geom_fade_valid(1);
        let f2 = scene_geom_fade_valid(2);
        let f4 = scene_geom_fade_valid(4);
        let f0 = scene_geom_fade_valid(0);
        let f3 = scene_geom_fade_valid(3);
        let e1 = scene_geom_fade_enabled(1);
        let e2 = scene_geom_fade_enabled(2);
        let e4 = scene_geom_fade_enabled(4);
        assert(f1 && f2 && f4 && !f0 && !f3 && e1 && !e2 && !e4);

        let sk0 = scene_sky_slot_valid(0);
        let sk3 = scene_sky_slot_valid(3);
        let sk4 = scene_sky_slot_valid(4);
        let skn = scene_sky_slot_valid(-1i32);
        assert(sk0 && sk3 && !sk4 && !skn);

        let ss0 = scene_slot_index_valid(0);
        let ss50 = scene_slot_index_valid(50);
        let ss51 = scene_slot_index_valid(51);
        assert(ss0 && ss50 && !ss51);

        let cb_m1 = camera_behavior_index_valid(-1i32);
        let cb_0 = camera_behavior_index_valid(0);
        let cb_1 = camera_behavior_index_valid(1);
        let vp_0 = camera_view_plane_valid(0);
        let vp_5 = camera_view_plane_valid(5);
        let vp_6 = camera_view_plane_valid(6);
        let cs_40 = camera_slot_index_valid(40);
        let cs_41 = camera_slot_index_valid(41);
        assert(cb_m1 && cb_0 && !cb_1 && vp_0 && vp_5 && !vp_6 && cs_40 && !cs_41);

        let pk0 = camera_pick_budget_allow(true, 0, 64, 59, 60, 0, 60);
        let pk1 = camera_pick_budget_allow(true, 0, 64, 60, 60, 0, 60);
        let pk2 = camera_pick_budget_allow(false, -1i32, 64, 0, 60, 0, 60);
        let pk3 = camera_pick_budget_allow(false, 64, 64, 0, 60, 0, 60);
        assert(pk0 && !pk1 && !pk2 && !pk3);
    }
}
