//! What a hanging cloth may blow against: the faces of whatever stands around it and stays where it was placed, which is never a creature, anything
//! that is worn or held, a door or an effect.
//!
//! They are looked for once the cloth has hung in one place for a while, and again now and then, for something may have been placed there since.
//! Where the cloth moves, none hold it.

use alloc::boxed::Box;

use super::facts::{Hang, Rig, vecs};
use super::near::{Faces, Hangs, box_under, touch};
use super::sieve::{box_of, corners};
use super::{Hung, Place, Work};
use crate::alloy::db::anim::{dangly_part_box_touches, dangly_sphere_touches_aabb, dangly_wall_budget_check, dangly_wall_pose_held, dangly_wall_source_ok};
use crate::alloy::db::box_grid::Plane;
use crate::alloy::db::skins::{Many, inverse, placed};
use crate::alloy::db::steps::{World, index};
use crate::alloy::db::transforms::{CREATURE, Mat, V3};
use crate::alloy::sims::{DANGLY_CLASS_SWING, Mat4F, Vec4F};

/// How long a cloth hangs still before its walls are looked for, and how long they stand, in seconds.
const HOLD: f64 = 0.5;
const STAND: f64 = 10.0;
/// So much time may be spent in so long a window; then nobody else's are looked for in it. In the first frames of an area all ask at once.
const BUDGET: f64 = 0.0005;
const WINDOW: f64 = 1.0 / 60.0;
/// Faces that one mesh may offer.
pub const MESH_FACES: usize = 8192;

/// `ObjKind.Model` and `PartKind.Mesh`.
const MODEL: u8 = 1;
const MESH: u8 = 1;

/// A face of a mesh as C# keeps it; only its corners count here.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct Face {
    pub v: [i32; 3],
    pub rest: [i32; 9],
}

/// The mesh a part is drawn with, which C# keeps there for as long as the part has it.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct Shape {
    pub faces: Many<Face>,
    pub places: Many<V3>,
    pub lo: V3,
    pub hi: V3,
    /// It is there to be seen.
    pub drawn: i32,
    /// No other mesh ever has this number, nor this one once any of these is another; 0 is none.
    pub stamp: u64,
}

pub struct Wall {
    pub faces: Faces,
    /// Where the cloth hung in the last frame, and when its walls are looked for next.
    seen: Mat,
    pub due: i64,
    pub ready: bool,
}

/// Whether a box is one, and not a single point.
fn has_size(lo: V3, hi: V3) -> bool {
    (0..3).all(|k| lo[k] <= hi[k]) && lo != hi
}

impl Work {
    fn seconds(&self, s: f64) -> i64 {
        (s * self.at.tick_rate as f64) as i64
    }

    /// What the cloth of part `p`, which hangs at `world`, keeps clear of in this frame is in [`Hung::walls`] then, and ready, or there is nothing.
    /// None when `on` is not said, when it is not one that hangs, and off the world.
    pub(super) fn walls(&mut self, w: &World, p: usize, h: &mut Hung, hang: &Hang, rig: &Rig, world: &Mat, on: bool) -> bool {
        let obj = w.x.part_obj(p);
        let scene = if on && rig.class == DANGLY_CLASS_SWING && w.x.lives(obj) { w.x.obj_scene(index(obj)) } else { 0 };
        if !w.x.scenes().valid(scene) || w.x.scene_is_world(index(scene)) == 0 {
            h.walls = None;
            return false;
        }
        let now = self.ticks();
        let hold = now.wrapping_add(self.seconds(HOLD));
        let Some(wall) = &mut h.walls else {
            h.walls = Some(Box::new(Wall { faces: Faces::NONE, seen: *world, due: hold, ready: false }));
            return false;
        };
        if !dangly_wall_pose_held(&Mat4F { m: wall.seen }, &Mat4F { m: *world }) {
            (wall.seen, wall.ready, wall.due) = (*world, false, hold);
            return false;
        }
        if now >= wall.due && self.time_is_left(now) {
            self.look(w, p, hang, rig, world, scene, wall);
            wall.ready = true;
            wall.due = now.wrapping_add(self.seconds(STAND));
            let spent = self.ticks().wrapping_sub(now);
            let view = &mut *self.view;
            view.window_spent = view.window_spent.wrapping_add(spent);
            view.gather_ticks = view.gather_ticks.wrapping_add(spent);
            view.gathers += 1;
            view.gathered += wall.faces.faces;
            view.wall_dropped += self.near.dropped;
        }
        self.view.wall_parts += i32::from(wall.ready);
        wall.ready
    }

    /// The window opens with the first who asks after the last one closed.
    fn time_is_left(&mut self, now: i64) -> bool {
        let plan = dangly_wall_budget_check(now, self.view.window_at, self.view.window_spent, self.seconds(WINDOW), self.seconds(BUDGET));
        (self.view.window_at, self.view.window_spent) = (plan.next_window_at, plan.next_spent);
        plan.allowed != 0
    }

    fn look(&mut self, w: &World, p: usize, hang: &Hang, rig: &Rig, world: &Mat, scene: u32, wall: &mut Wall) {
        // SAFETY: the model's own, which the part is of.
        let (verts, weights, bones) = unsafe { (hang.places.all(), rig.weights.all(), rig.bones.all()) };
        let c = Hangs { rest: &rig.rest, parent: &rig.parent, bone_joint: &rig.bone_joint, verts, weights: if rig.skinned { weights } else { &[] }, bones };
        if self.near.begin(&c, world) {
            self.surroundings(w, p, scene);
        }
        self.near.finish(&mut wall.faces);
    }

    fn surroundings(&mut self, w: &World, p: usize, scene: u32) {
        let (lo, hi) = (self.near.lo, self.near.hi);
        if let Some(grid) = self.at.grid().filter(|g| {
            let c = g.counts();
            c.filed + c.movers + c.unboxed > 0
        }) {
            let plane = |k: usize, s: f32, offset: f32| {
                let mut normal = [0.0; 3];
                normal[k] = s;
                Plane { normal, offset }
            };
            let planes = core::array::from_fn(|k| if k % 2 == 0 { plane(k / 2, 1.0, -lo[k / 2]) } else { plane(k / 2, -1.0, hi[k / 2]) });
            let mut n = grid.query(&planes, 0.0, &mut self.found, 0);
            if n >= self.found.len() && self.found.len() < w.x.object_count {
                self.found.resize(w.x.object_count, 0);
                n = grid.query(&planes, 0.0, &mut self.found, 0);
            }
            for k in 0..n {
                if self.near.full() {
                    self.near.dropped += 1;
                    break;
                }
                if let Ok(o) = usize::try_from(self.found[k]) {
                    self.object(w, p, o, scene);
                }
            }
            return;
        }
        // nothing is filed yet
        for o in 0..w.x.object_count.min(w.x.objects().head().high as usize) {
            if self.near.full() {
                self.near.dropped += 1;
                break;
            }
            self.object(w, p, o, scene);
        }
    }

    /// The faces of object `o`, if it is one of scene `scene` that a cloth may rest against.
    fn object(&mut self, w: &World, p: usize, o: usize, scene: u32) {
        if !w.x.objects().live_at(o) || w.x.obj_scene(o) != scene || !is_wall(w, &self.at, o) {
            return;
        }
        let s = w.x.obj_sphere(o);
        let (lo, hi) = (self.near.lo, self.near.hi);
        if !(s[3] > 0.0) || !dangly_sphere_touches_aabb(Vec4F { x: s[0], y: s[1], z: s[2], w: s[3] }, vecs(&[lo])[0], vecs(&[hi])[0]) {
            return;
        }
        for q in w.x.parts_of(o) {
            if self.near.full() {
                self.near.dropped += 1;
                break;
            }
            if q != p {
                self.mesh(w, q);
            }
        }
    }

    /// The box of what part `q` is drawn by, which may be more than its mesh.
    fn drawn_box(&self, w: &World, q: usize) -> Option<(V3, V3)> {
        let v = &*self.view;
        let k = usize::try_from(self.at.recipe_of(w, q)).ok().filter(|&k| k < usize::try_from(v.boxes_n).unwrap_or(0) && !v.boxes.is_null())?;
        // SAFETY: C# says that there are as many.
        let [lo, hi] = unsafe { v.boxes.add(k).read() };
        Some((lo, hi))
    }

    /// Offers the faces of part `q` that the cloth may reach, seen from in front as they go round against the clock.
    fn mesh(&mut self, w: &World, q: usize) {
        if !w.part_enabled(q) || w.p.part_merged(q) != 0 || w.p.part_kind(q) != MESH {
            return;
        }
        let Some(shape) = self.at.shape(w, q).filter(|s| s.drawn != 0) else { return };
        // SAFETY: C# keeps both for as long as the part has its mesh.
        let (faces, places) = unsafe { (shape.faces.all(), shape.places.all()) };
        if faces.is_empty() {
            return;
        }
        let world = w.x.part_world(q);
        let (b_lo, b_hi) = self.drawn_box(w, q).unwrap_or((shape.lo, shape.hi));
        let near = &mut *self.near;
        let boxed = has_size(b_lo, b_hi);
        if boxed && !dangly_part_box_touches(vecs(&[b_lo])[0], vecs(&[b_hi])[0], &Mat4F { m: world }, vecs(&[near.lo])[0], vecs(&[near.hi])[0]) {
            return;
        }
        let Some(back) = inverse(&world) else { return };
        let (lo, hi) = box_under(near.lo, near.hi, &back);
        if boxed && !(0..3).all(|k| !(hi[k] < b_lo[k]) && !(lo[k] > b_hi[k])) {
            return;
        }
        let mirrored = determinant(&world) < 0.0;
        let mut offered = 0;
        self.sieves.through(shape.stamp, faces, places, (shape.lo, shape.hi), (lo, hi), |f| {
            let Some(at) = faces.get(f).and_then(|f| corners(f, places)) else { return true };
            let (from, to) = box_of(at);
            if !touch(from, to, lo, hi) {
                return true;
            }
            if offered == MESH_FACES {
                self.view.wall_truncated += 1;
                return false;
            }
            offered += 1;
            if near.full() {
                // (those left are counted)
                near.dropped += 1;
                return true;
            }
            let [a, b, c] = at.map(|v| placed(v, &world));
            if mirrored { near.offer(a, c, b) } else { near.offer(a, b, c) }
            true
        });
    }
}

fn is_wall(w: &World, at: &Place, o: usize) -> bool {
    dangly_wall_source_ok(w.x.obj_kind(o) == MODEL, at.visible(w, o), w.x.obj_flags(o) & CREATURE != 0, w.x.obj_attach_to(o) != 0, at.class_of(w, o))
}

/// `Matrix4x4.GetDeterminant`.
fn determinant(m: &Mat) -> f32 {
    let [a, b, c, d, e, f, g, h, i, j, k, l, mm, n, o, p] = *m;
    let (kp_lo, jp_ln, jo_kn) = (k * p - l * o, j * p - l * n, j * o - k * n);
    let (ip_lm, io_km, in_jm) = (i * p - l * mm, i * o - k * mm, i * n - j * mm);
    a * (f * kp_lo - g * jp_ln + h * jo_kn) - b * (e * kp_lo - g * ip_lm + h * io_km) + c * (e * jp_ln - f * ip_lm + h * in_jm) - d * (e * jo_kn - f * io_km + g * in_jm)
}
