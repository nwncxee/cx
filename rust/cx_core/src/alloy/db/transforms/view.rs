//! Who is out of the world's view, and so not posed: neither it nor a shadow of it can land there.

use super::math::{V3, add, apart, sub};
use super::world::{World, index};
use super::{Xforms, flag, model};
use crate::alloy::tails::types::CullPlanePod;
use crate::alloy::db::anim::dangly_lod::viewgate_sun_shadow_run;
use crate::alloy::pass::lighting::types::CASTER_MAX_CUBES;
use crate::alloy::tails::core_math::{shadow_cube_reaches, shadow_reaches, shadow_receiver_planes};

/// The view objects are held against.
#[derive(Clone, Copy)]
#[repr(C)]
pub struct Gate {
    /// Near, far and the four sides, looking in.
    pub planes: [CullPlanePod; 6],
    /// Where the sun shines to, and how long its longest shadow is: nought without a sun.
    pub sun: V3,
    pub longest: f32,
    pub on: i32,
    /// The lamps whose light reaches the view: where, and how far.
    pub lamps_n: i32,
    pub lamps: [[f32; 4]; CASTER_MAX_CUBES],
}

/// The camera of a walk, its angles in degrees, and what throws shadows.
#[derive(Clone, Copy, Debug, Default)]
#[repr(C)]
pub struct Looks {
    pub pos: V3,
    pub fwd: V3,
    pub fovy: f32,
    pub aspect: f32,
    pub near: f32,
    pub far: f32,
    pub sun: V3,
    /// Nought without a sun.
    pub longest: f32,
}

impl Gate {
    const PLANE: CullPlanePod = CullPlanePod { nx: 0.0, ny: 0.0, nz: 0.0, offset: 0.0 };
    pub(super) const NONE: Self = Self { planes: [Self::PLANE; 6], sun: [0.0; 3], longest: 0.0, on: 0, lamps_n: 0, lamps: [[0.0; 4]; CASTER_MAX_CUBES] };

    /// Holds objects against `v` from now on, with no lamp.
    pub fn look(&mut self, v: &Looks) {
        self.planes = shadow_receiver_planes(v.pos, v.fwd, v.fovy, v.aspect, v.near, v.far, 0.0);
        self.sun = v.sun;
        self.longest = if v.sun[2] < 0.0 { v.longest } else { 0.0 };
        self.lamps_n = 0;
        self.on = 1;
    }

    /// Takes the first of the `lamps` that can shade the view, by the tests the cube shadows claim a place with. `far` is how far from `focus` one
    /// may be, any distance when it is not above nought.
    pub fn light(&mut self, focus: V3, far: f32, lamps: impl Iterator<Item = (V3, f32)>) {
        let far = if far > 0.0 { far * far } else { f32::INFINITY };
        self.lamps_n = 0;
        for (p, reach) in lamps {
            if self.lamps_n as usize == self.lamps.len() {
                break;
            }
            if apart(p, focus) > far || !shadow_reaches(&self.planes, p, reach, p, reach) {
                continue;
            }
            self.lamps[self.lamps_n as usize] = [p[0], p[1], p[2], reach];
            self.lamps_n += 1;
        }
    }

    /// Whether a ball, or a shadow the sun or a lamp casts of it, can land in the view.
    pub fn reached(&self, c: V3, r: f32) -> bool {
        let run = viewgate_sun_shadow_run(self.longest, r, self.sun[2]);
        if shadow_reaches(&self.planes, c, r, add(c, self.sun.map(|s| s * run)), r) {
            return true;
        }
        let lamps = &self.lamps[..(self.lamps_n.max(0) as usize).min(self.lamps.len())];
        lamps.iter().any(|&[x, y, z, reach]| {
            let touch = reach + r;
            let d = sub(c, [x, y, z]);
            d[0] * d[0] + d[1] * d[1] + d[2] * d[2] < touch * touch && shadow_cube_reaches(&self.planes, c, r, [x, y, z], reach)
        })
    }
}

impl Xforms {
    /// Whether object `i` sits a step out. What is attached asks whoever carries it, so that a weapon stays with its body. One that owes its first
    /// pose never does; nor one whose lamp moves, which the caller knows.
    pub fn out_of_view(&self, w: &World, i: usize) -> bool {
        let r = &self.rows[i];
        if self.gate.on == 0 || r.flags & flag::POSE_OWED != 0 || r.model != model::SOME {
            return false;
        }
        let scene = w.obj_scene(i);
        if !w.scenes().valid(scene) || w.scene_is_world(index(scene)) == 0 {
            return false;
        }
        let root = w.obj_run_root(i);
        let [x, y, z, r] = w.obj_sphere(if w.lives(root) { index(root) } else { i });
        r > 0.0 && !self.gate.reached([x, y, z], r)
    }
}
