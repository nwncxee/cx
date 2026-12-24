//! Depth of field's decisions (`cx_alloy::dof` records the dispatch and the depth reads; this is what it decides with):
//! the focus the stock `inc_postpr_dof`'s rules give, its easing over frames, the blur's scale in AMD's terms, and
//! where the Dynamic and Mouse focus read the depth. Which rule a frame takes and the texel clamp are Verus-specified;
//! the float terms are plain functions with tests.

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

use crate::math::scalar::{abs_f32, clamp_f32, cos_f32, exp_f32, max_f32, min_f32, sqrt_f32};

/// `dof.focus`'s values, the stock shader's `DOF_FOCUS_TYPE_*`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FOCUS_PLAYER: i32 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FOCUS_PITCH: i32 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FOCUS_DYNAMIC: i32 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FOCUS_MOUSE: i32 = 3;

/// The rule a frame's focus takes ([`rule`]): the camera's own distance, the pitch's reach, the depth under the
/// mouse, or the nearest of the depths read ahead.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RULE_CAMERA: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RULE_PITCH: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RULE_MOUSE: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RULE_AHEAD: u8 = 3;

/// The depths the Dynamic focus reads, one per request, as (up, left, right); the Mouse focus reads one texel thrice.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const READS: i32 = 3;

/// The stock shader's `fDOFMinDistance` and `fDOFMaxDistance`: its focus and its pixels' depth stay inside them.
pub const MIN_DISTANCE: f32 = 5.0;
pub const MAX_DISTANCE: f32 = 45.0;
/// The stock shader's offsets of the focus at a horizontal view, a vertical view, and past a read depth, in metres.
pub const HORIZONTAL_OFFSET: f32 = 2.5;
pub const VERTICAL_OFFSET: f32 = -1.0;
pub const READ_OFFSET: f32 = -1.0;
/// The blur's radius at the stock shader's confusion of 1, in half-size pixels per pixel of frame height: half its
/// `fDOFWidth` of 5 at its 1080 lines, out to its hexagon's outer taps at 0.866 of that width.
pub const BLUR_FRACTION: f32 = 0.5 * 0.866 * 5.0 / 1080.0;
/// The blur's limit as a fraction of the frame's height, which AMD halves for its half-size pixels: the stock
/// shader's cap of confusion at 1, so a higher amount reaches the widest blur sooner and never passes it.
pub const COC_LIMIT_FACTOR: f32 = 2.0 * BLUR_FRACTION;
/// How long the focus takes to cover about two thirds of a move, in seconds.
pub const EASE_SECONDS: f32 = 0.25;

/// The frame's focus inputs, in the stock shader's terms: the camera, and the depths read under the mouse and ahead
/// of it (C# `DepthOfField.Scene`, mirrored as `RustAlloyDofScene`, 28 bytes).
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct Scene {
    pub cam_dist: f32,
    pub pitch_deg: f32,
    pub mouse_depth: f32,
    pub ahead_u: f32,
    pub ahead_l: f32,
    pub ahead_r: f32,
    pub dialog: u8,
    pub cutscene: u8,
    pub _pad: [u8; 2],
}

/// The sharp band in metres, and the distance the blur is measured against (C# `DepthOfField.Band`, 12 bytes).
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct Band {
    pub near: f32,
    pub far: f32,
    pub reference: f32,
}

/// The `dof` group's settings the focus reads.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Knobs {
    /// `dof.focus`: one of `FOCUS_*`.
    pub focus: i32,
    /// `dof.deadzone`: the sharp band's depth, in metres.
    pub dead_zone: f32,
    /// `dof.neverblur`: the band always covers the character's true distance.
    pub never_blur: bool,
}

/// Which rule the focus takes: a conversation, or Player outside a cutscene, holds the camera's distance; Pitch, or
/// any cutscene, the pitch's reach; then Mouse, and any other value the depths ahead (the stock shader's last case).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <= RULE_AHEAD,
        dialog ==> r == RULE_CAMERA,
        (!dialog && cutscene) ==> r == RULE_PITCH,
        (!dialog && !cutscene && focus == FOCUS_DYNAMIC) ==> r == RULE_AHEAD,
        r == RULE_MOUSE ==> focus == FOCUS_MOUSE,
))]
pub fn rule(focus: i32, dialog: bool, cutscene: bool) -> u8 {
    if dialog || (focus == FOCUS_PLAYER && !cutscene) {
        RULE_CAMERA
    } else if focus == FOCUS_PITCH || cutscene {
        RULE_PITCH
    } else if focus == FOCUS_MOUSE {
        RULE_MOUSE
    } else {
        RULE_AHEAD
    }
}

/// Does this frame read depths for the next one: only the Mouse and Dynamic focus do, and neither in a conversation or
/// a cutscene, which take other rules.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> ((focus == FOCUS_MOUSE || focus == FOCUS_DYNAMIC) && !dialog && !cutscene),
))]
pub fn reads_depths(focus: i32, dialog: bool, cutscene: bool) -> bool {
    (focus == FOCUS_MOUSE || focus == FOCUS_DYNAMIC) && !dialog && !cutscene
}

/// One texel coordinate on an `n`-texel side: `i` held inside it (0 for an empty side).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        n >= 1 ==> 0 <= r && r < n,
        n < 1 ==> r == 0,
        n >= 1 && 0 <= i && i < n ==> r == i,
))]
pub fn clamp_texel(i: i32, n: i32) -> i32 {
    if n < 1 {
        0
    } else if i < 0 {
        0
    } else if i >= n {
        n - 1
    } else {
        i
    }
}

/// The absolute cosine of a camera pitched `pitch_deg` degrees, as the stock shader takes it.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn pitch_cos(pitch_deg: f32) -> f32 {
    abs_f32(cos_f32(pitch_deg * core::f32::consts::PI / 180.0))
}

/// The distance the stock rules start from: pushed away at a horizontal view, pulled in at a vertical one. `pitch`
/// is [`pitch_cos`].
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn camera_focus(dist: f32, pitch: f32) -> f32 {
    dist + HORIZONTAL_OFFSET * sqrt_f32(1.0 - pitch * pitch) + pitch * VERTICAL_OFFSET
}

/// The focus the stock rules give for this frame. With `never_blur` (or in a cutscene) the band also covers the
/// character's true distance, where stock's covers the distance it offsets for the view, and the blur is measured
/// from the band's middle; else from its far edge. The band stays inside [`MIN_DISTANCE`, `MAX_DISTANCE`].
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn focus(s: &Scene, k: &Knobs) -> Band {
    let pitch = pitch_cos(s.pitch_deg);
    let cam = camera_focus(s.cam_dist, pitch);
    let cutscene = s.cutscene != 0;
    let mut far = match rule(k.focus, s.dialog != 0, cutscene) {
        RULE_CAMERA => cam,
        RULE_PITCH => min_f32(MAX_DISTANCE, cam / clamp_f32((pitch * 1.15 - 0.15) * 1.414, 0.01, 1.0)),
        RULE_MOUSE => s.mouse_depth - READ_OFFSET,
        _ => max_f32(max_f32(min_f32(s.ahead_l, s.ahead_r), s.ahead_u) + READ_OFFSET, cam),
    };
    let half = 0.5 * k.dead_zone;
    let mut near = far - half;
    far += half;
    let reference = if k.never_blur || cutscene {
        near = min_f32(near, min_f32(cam, s.cam_dist - half));
        far = max_f32(far, max_f32(cam, s.cam_dist + half));
        0.5 * (near + far)
    } else {
        far
    };
    Band {
        near: clamp_f32(near, MIN_DISTANCE, MAX_DISTANCE),
        far: clamp_f32(far, MIN_DISTANCE, MAX_DISTANCE),
        reference,
    }
}

/// How near a depth still counts under a band the player holds: a close-up focuses well inside [`MIN_DISTANCE`].
pub const HELD_MIN: f32 = 0.25;

/// The band a player holds: sharp `range` metres deep about `at` metres from the eye.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn held(at: f32, range: f32) -> Band {
    let half = 0.5 * range;
    Band {
        near: clamp_f32(at - half, HELD_MIN, MAX_DISTANCE),
        far: clamp_f32(at + half, HELD_MIN, MAX_DISTANCE),
        reference: max_f32(at, HELD_MIN),
    }
}

/// The focus a step of `dt` seconds nearer `target`, so a far move never jumps.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn ease(cur: &Band, target: &Band, dt: f32) -> Band {
    let k = 1.0 - exp_f32(-dt / EASE_SECONDS);
    Band {
        near: cur.near + (target.near - cur.near) * k,
        far: cur.far + (target.far - cur.far) * k,
        reference: cur.reference + (target.reference - cur.reference) * k,
    }
}

/// The blur's scale in AMD's terms (its circle of confusion per metre of depth past the band, in half-size pixels) for
/// a `height`-line frame at `dof.amount` `amount`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn coc_scale(amount: f32, reference: f32, height: i32) -> f32 {
    amount / reference * BLUR_FRACTION * height as f32
}

/// The texel at (`u`, `v`) of a `w` x `h` image, held inside it.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn texel(u: f32, v: f32, w: i32, h: i32) -> (i32, i32) {
    (clamp_texel((u * w as f32) as i32, w), clamp_texel((v * h as f32) as i32, h))
}

/// The three texels a frame reads on the `rw` x `rh` depth: under the mouse thrice for the Mouse focus (the mouse at
/// (`mx`, `my`) on the `dw` x `dh` display, rows from the bottom as the frame's rows run), else up, left and right
/// ahead of the character, the farther out the farther the camera's focus.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn read_points(focus: i32, s: &Scene, mx: i32, my: i32, dw: i32, dh: i32, rw: i32, rh: i32) -> [(i32, i32); 3] {
    if focus == FOCUS_MOUSE {
        let at = texel(mx as f32 / dw as f32, my as f32 / dh as f32, rw, rh);
        return [at; 3];
    }
    let pitch = pitch_cos(s.pitch_deg);
    let k = (0.5 + 0.5 * pitch) / camera_focus(s.cam_dist, pitch);
    let (v, h) = (0.53 + 0.9 * k, 0.05 * k);
    [texel(0.49 - h, v, rw, rh), texel(0.5, v, rw, rh), texel(0.51 + h, v, rw, rh)]
}

/// The metres from the eye a read depth `got` stands for, through the decode (`a`, `b`) of
/// `tails::core_math::world_depth_decode`; none for a read that gives no distance (the far plane, a zero decode),
/// which keeps the last one.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn metres(a: f32, b: f32, got: f32) -> Option<f32> {
    let m = a / (got + b);
    if m.is_finite() && m > 0.0 { Some(m) } else { None }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PITCHED: Scene = Scene {
        cam_dist: 8.0,
        pitch_deg: 70.0,
        mouse_depth: 0.0,
        ahead_u: 20.0,
        ahead_l: 18.0,
        ahead_r: 25.0,
        dialog: 0,
        cutscene: 0,
        _pad: [0; 2],
    };

    fn knobs(focus: i32) -> Knobs {
        Knobs { focus, dead_zone: 3.0, never_blur: false }
    }

    fn near_to(b: Band, near: f32, far: f32) -> bool {
        (b.near - near).abs() < 0.02 && (b.far - far).abs() < 0.02
    }

    // Oracle: `inc_postpr_dof` worked by hand at a camera 8 m away pitched 70 degrees, where the view's offset makes
    // that 10.007 m and the pitch rule 29.09 m, with a dead zone of 3 m (the C# `FocusRulesSelfCheck`).
    #[test]
    fn the_stock_rules_by_hand() {
        assert!(near_to(focus(&PITCHED, &knobs(FOCUS_PLAYER)), 8.51, 11.51));
        assert!(near_to(focus(&PITCHED, &knobs(FOCUS_PITCH)), 27.59, 30.59));
        assert!(near_to(focus(&PITCHED, &knobs(FOCUS_DYNAMIC)), 17.5, 20.5));
        assert!(near_to(focus(&Scene { pitch_deg: 90.0, ..PITCHED }, &knobs(FOCUS_PITCH)), 43.5, 45.0));
        assert!(near_to(focus(&Scene { cutscene: 1, ..PITCHED }, &knobs(FOCUS_MOUSE)), 6.5, 30.59));
    }

    #[test]
    fn the_mouse_focus_sits_past_the_depth_read() {
        let s = Scene { mouse_depth: 9.5, ..PITCHED };
        let b = focus(&s, &knobs(FOCUS_MOUSE));
        assert!(near_to(b, 9.0, 12.0) && (b.reference - 12.0).abs() < 1e-5);
    }

    #[test]
    fn keeping_the_player_sharp_widens_the_band_to_the_character() {
        let k = Knobs { never_blur: true, ..knobs(FOCUS_PITCH) };
        let b = focus(&PITCHED, &k);
        assert!(near_to(b, 6.5, 30.59));
        assert!((b.reference - 0.5 * (6.5 + 30.59)).abs() < 0.02);
        let d = focus(&Scene { dialog: 1, ..PITCHED }, &knobs(FOCUS_MOUSE));
        assert!(near_to(d, 8.51, 11.51));
    }

    #[test]
    fn the_pitch_rule_looks_farther_the_lower_the_camera() {
        let at = |deg: f32| focus(&Scene { pitch_deg: deg, ..PITCHED }, &knobs(FOCUS_PITCH)).far;
        assert!(at(80.0) > at(20.0));
    }

    #[test]
    fn rules_follow_the_stock_order() {
        assert_eq!(rule(FOCUS_PLAYER, false, false), RULE_CAMERA);
        assert_eq!(rule(FOCUS_PLAYER, false, true), RULE_PITCH);
        assert_eq!(rule(FOCUS_MOUSE, true, true), RULE_CAMERA);
        assert_eq!(rule(FOCUS_MOUSE, false, false), RULE_MOUSE);
        assert_eq!(rule(FOCUS_DYNAMIC, false, false), RULE_AHEAD);
        assert_eq!(rule(7, false, false), RULE_AHEAD);
        assert!(reads_depths(FOCUS_MOUSE, false, false) && reads_depths(FOCUS_DYNAMIC, false, false));
        assert!(!reads_depths(FOCUS_PITCH, false, false) && !reads_depths(FOCUS_MOUSE, true, false));
        assert!(!reads_depths(FOCUS_DYNAMIC, false, true));
    }

    #[test]
    fn easing_covers_two_thirds_in_its_time_and_holds_a_settled_band() {
        let (a, b) = (Band { near: 0.0, far: 0.0, reference: 0.0 }, Band { near: 3.0, far: 6.0, reference: 9.0 });
        let e = ease(&a, &b, EASE_SECONDS);
        assert!((e.far - 6.0 * (1.0 - (-1.0f32).exp())).abs() < 1e-4);
        assert_eq!(ease(&b, &b, 0.016), b);
        assert_eq!(ease(&a, &b, 0.0), a);
    }

    #[test]
    fn the_blur_scale_follows_the_stock_width() {
        assert!((coc_scale(1.0, 10.0, 1080) - 0.2165).abs() < 1e-4);
        assert!((COC_LIMIT_FACTOR * 1080.0 - 4.33).abs() < 1e-3);
    }

    #[test]
    fn texels_stay_on_the_image() {
        assert_eq!(texel(0.5, 0.5, 100, 50), (50, 25));
        assert_eq!(texel(-1.0, 2.0, 100, 50), (0, 49));
        assert_eq!(texel(f32::NAN, 1.0, 100, 50), (0, 49));
        assert_eq!(clamp_texel(5, 0), 0);
        let s = PITCHED;
        assert_eq!(read_points(FOCUS_MOUSE, &s, 320, 120, 640, 480, 320, 240), [(160, 60); 3]);
        let [u, l, r] = read_points(FOCUS_DYNAMIC, &s, 0, 0, 640, 480, 1000, 1000);
        assert!(u.0 < l.0 && l.0 < r.0 && u.1 == l.1 && l.1 == r.1 && u.1 > 530);
    }

    #[test]
    fn a_read_with_no_distance_keeps_the_last() {
        assert_eq!(metres(10.0, 0.5, 0.5), Some(10.0));
        assert_eq!(metres(0.0, 0.0, 0.0), None);
        assert_eq!(metres(10.0, -0.5, 0.5), None);
    }
}
