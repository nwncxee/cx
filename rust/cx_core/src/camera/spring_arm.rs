//! The spring arm: how far out from the character the camera may stand before static geometry is in the way, and how
//! it keeps off the floor. The caller casts the rays; here is where they go and what their hits mean.

use crate::math::{clamp_f32, max_f32, min_f32, sqrt_f32};

type V3 = [f32; 3];

/// How far to each side of the camera's own ray the four others run, so a corner beside it stops it too.
pub const ARM_RADIUS: f32 = 0.3;
/// Kept between the camera and the wall it stopped at.
pub const ARM_MARGIN: f32 = 0.3;
/// The camera never comes closer to the character than this part of its full distance.
const ARM_MIN: f32 = 0.05;
/// Seconds the way must stay clear before the camera moves back out, so a fence or a row of trunks does not pump it.
const ARM_HOLD: f32 = 0.3;
/// How fast it moves back out, per second.
const ARM_OUT: f32 = 4.0;
/// The least height of the camera over the floor under it.
pub const FLOOR_GAP: f32 = 0.3;
/// How far under a camera lower than the character a floor is still looked for.
const FLOOR_DEPTH: f32 = 50.0;

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: V3, b: V3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// The point `part` of the way from the pivot to the eye.
pub fn along(pivot: V3, eye: V3, part: f32) -> V3 {
    let d = sub(eye, pivot);
    [pivot[0] + d[0] * part, pivot[1] + d[1] * part, pivot[2] + d[2] * part]
}

/// Where the five rays from the pivot end: the camera, then a radius to each side, above and below it.
pub fn arm_ends(eye: V3, right: V3, up: V3) -> [V3; 5] {
    let at = |v: V3, r: f32| [eye[0] + v[0] * r, eye[1] + v[1] * r, eye[2] + v[2] * r];
    [eye, at(right, ARM_RADIUS), at(right, -ARM_RADIUS), at(up, ARM_RADIUS), at(up, -ARM_RADIUS)]
}

/// The part of its full distance the arm has with these hits: the nearest one measured along the arm, less the margin.
pub fn arm_part(pivot: V3, eye: V3, hits: &[Option<V3>; 5]) -> f32 {
    let arm = sub(eye, pivot);
    let len = sqrt_f32(dot(arm, arm));
    if !(len > ARM_MARGIN) {
        return 1.0;
    }
    let mut near = len;
    let mut met = false;
    for hit in hits.iter().flatten() {
        near = min_f32(near, dot(sub(*hit, pivot), arm) / len);
        met = true;
    }
    if met { clamp_f32((near - ARM_MARGIN) / len, ARM_MIN, 1.0) } else { 1.0 }
}

/// The arm's length over time: in at once, so the camera is never inside the wall, and out again slowly.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpringArm {
    part: f32,
    clear: f32,
}

impl SpringArm {
    pub const fn new() -> Self {
        Self { part: 1.0, clear: 0.0 }
    }

    /// The part of its distance the camera has this frame, when the geometry allows `allowed` of it.
    pub fn step(&mut self, allowed: f32, dt: f32, cut: bool) -> f32 {
        if cut || allowed <= self.part {
            *self = Self { part: allowed, clear: 0.0 };
        } else {
            self.clear += max_f32(dt, 0.0);
            if self.clear >= ARM_HOLD {
                let k = ARM_OUT * max_f32(dt, 0.0);
                self.part += (allowed - self.part) * (k / (1.0 + k));
            }
        }
        self.part
    }
}

impl Default for SpringArm {
    fn default() -> Self {
        Self::new()
    }
}

/// The ray that looks for the floor under the eye. An eye lower than the pivot may already be under the floor, so its ray
/// starts at the pivot's height; it also runs deep, since no floor at all there means [`own_floor_ray`].
pub fn floor_ray(pivot: V3, eye: V3) -> (V3, V3) {
    let deep = if eye[2] < pivot[2] { FLOOR_DEPTH } else { FLOOR_GAP };
    ([eye[0], eye[1], max_f32(eye[2], pivot[2])], [eye[0], eye[1], eye[2] - deep])
}

/// The ray to the floor the character stands on, for an eye lower than the pivot with no floor under it: past the edge of
/// the area, where it would look up through the ground. Over a drop there is a floor, and the eye may go down to it.
pub fn own_floor_ray(pivot: V3, eye: V3) -> Option<(V3, V3)> {
    if eye[2] < pivot[2] { Some((pivot, [pivot[0], pivot[1], pivot[2] - FLOOR_DEPTH])) } else { None }
}

/// The eye moved in along the arm to where it stands [`FLOOR_GAP`] over a floor at `floor_z`. A floor too near the
/// pivot's own height for that lifts the eye instead.
pub fn over_floor(pivot: V3, eye: V3, floor_z: f32) -> V3 {
    let least = floor_z + FLOOR_GAP;
    if eye[2] >= least {
        return eye;
    }
    let drop = pivot[2] - eye[2];
    let room = pivot[2] - least;
    if room > 0.0 && drop > 0.0 {
        let part = clamp_f32(room / drop, ARM_MIN, 1.0);
        let at = along(pivot, eye, part);
        return [at[0], at[1], max_f32(at[2], least)];
    }
    [eye[0], eye[1], least]
}

#[cfg(test)]
mod tests {
    use super::*;

    const PIVOT: V3 = [0.0, 0.0, 1.5];
    const EYE: V3 = [0.0, -10.0, 1.5];

    fn near(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-4
    }

    #[test]
    fn a_clear_arm_keeps_its_full_length() {
        assert_eq!(arm_part(PIVOT, EYE, &[None; 5]), 1.0);
    }

    #[test]
    fn the_nearest_hit_stops_the_arm_a_margin_short() {
        // Walls 6 m and 4 m out: 4 m less the 0.3 m margin, of 10 m.
        let hits = [Some([0.0, -6.0, 1.5]), None, Some([-0.1, -4.0, 1.5]), None, None];
        assert!(near(arm_part(PIVOT, EYE, &hits), 0.37));
    }

    #[test]
    fn a_wall_at_the_character_leaves_the_least_length() {
        assert!(near(arm_part(PIVOT, EYE, &[Some([0.0, -0.1, 1.5]); 5]), 0.05));
    }

    #[test]
    fn a_wall_right_behind_the_camera_keeps_the_margin() {
        assert!(near(arm_part(PIVOT, EYE, &[Some([0.0, -9.9, 1.5]), None, None, None, None]), 0.96));
    }

    #[test]
    fn an_arm_shorter_than_the_margin_or_not_a_number_is_left_alone() {
        let hit = [Some(PIVOT); 5];
        assert_eq!(arm_part(PIVOT, PIVOT, &hit), 1.0);
        assert_eq!(arm_part(PIVOT, [f32::NAN, 0.0, 0.0], &hit), 1.0);
    }

    #[test]
    fn the_ray_ends_stand_a_radius_around_the_eye() {
        let e = arm_ends(EYE, [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]);
        assert_eq!(e[0], EYE);
        assert!(near(e[1][0], 0.3) && near(e[2][0], -0.3) && near(e[3][2], 1.8) && near(e[4][2], 1.2));
    }

    #[test]
    fn the_arm_goes_in_at_once_waits_and_comes_out_slowly() {
        let mut a = SpringArm::new();
        assert_eq!(a.step(0.4, 0.016, false), 0.4);
        // Clear again: held for 0.3 s.
        assert_eq!(a.step(1.0, 0.1, false), 0.4);
        assert_eq!(a.step(1.0, 0.1, false), 0.4);
        // Then out, never past what is allowed.
        let mut last = 0.4;
        for _ in 0..200 {
            let p = a.step(1.0, 0.05, false);
            assert!(p >= last && p <= 1.0);
            last = p;
        }
        assert!(last > 0.99);
    }

    #[test]
    fn a_new_wall_starts_the_wait_again_and_a_cut_skips_it() {
        let mut a = SpringArm::new();
        a.step(0.4, 0.016, false);
        a.step(1.0, 0.25, false);
        assert_eq!(a.step(0.3, 0.016, false), 0.3);
        assert_eq!(a.step(1.0, 0.25, false), 0.3);
        assert_eq!(a.step(1.0, 0.016, true), 1.0);
    }

    #[test]
    fn a_camera_over_the_floor_is_not_moved() {
        assert_eq!(over_floor(PIVOT, [0.0, -3.0, 0.3], 0.0), [0.0, -3.0, 0.3]);
    }

    #[test]
    fn a_camera_under_the_floor_comes_in_along_the_arm_to_the_gap() {
        // From 1.5 m up, a camera 2 m down and 7 m out meets 0.3 m over the floor at 1.2 of 3.5 m of drop.
        let at = over_floor(PIVOT, [0.0, -7.0, -2.0], 0.0);
        assert!(near(at[2], 0.3) && near(at[1], -2.4) && near(at[0], 0.0));
    }

    #[test]
    fn a_floor_as_high_as_the_pivot_lifts_the_camera() {
        assert_eq!(over_floor(PIVOT, [0.0, -3.0, 1.0], 1.4), [0.0, -3.0, 1.4 + FLOOR_GAP]);
    }

    #[test]
    fn the_floor_ray_starts_over_a_camera_that_is_under_the_floor() {
        let (from, to) = floor_ray(PIVOT, [2.0, -3.0, -1.0]);
        assert_eq!((from, to), ([2.0, -3.0, 1.5], [2.0, -3.0, -51.0]));
        // One higher than the character needs only the floor right under it.
        let (from, to) = floor_ray(PIVOT, [2.0, -3.0, 4.0]);
        assert_eq!((from[2], to[2]), (4.0, 4.0 - FLOOR_GAP));
    }

    #[test]
    fn with_no_floor_under_it_a_low_camera_asks_for_the_characters_own() {
        assert_eq!(own_floor_ray(PIVOT, [0.0, -7.0, -2.0]), Some((PIVOT, [0.0, 0.0, -48.5])));
        assert_eq!(own_floor_ray(PIVOT, [0.0, -7.0, 1.5]), None);
    }
}
