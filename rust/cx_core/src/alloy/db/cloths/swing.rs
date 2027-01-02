//! How one part of cloth goes on in a frame.
//!
//! Cloth whose mesh was given joints ([`super::facts::Rig`]) swings by those, and the card moves its vertices as it does a skin's. Any other goes the way the
//! engine has it, vertex by vertex. So does a jointed one while an animation holds it off its rest, for the joints know nothing of that: the shape it
//! hung in is handed over, and it is given back once it hangs at rest again.

use alloc::boxed::Box;
use alloc::vec;

use super::cells::matrices;
use super::facts::{Hang, Rig, places, vecs};
use super::forms::DEFORM;
use super::{Hung, Models, Work};
use crate::alloy::db::anim::{DANGLY_PATH_REST, DANGLY_PATH_RIGGED, dangly_choose_path, dangly_fade_step, dangly_near_rest, dangly_posed_check, dangly_reach, skin_store_affine};
use crate::alloy::db::skins::{BONES, least, most, placed};
use crate::alloy::db::steps::{World, index};
use crate::alloy::db::transforms::math::turn_of;
use crate::alloy::db::transforms::{CREATURE, Mat, Quat, V3};
use crate::alloy::renderer_scene::next_dangly_prev_cap;
use crate::alloy::sims::{
    DANGLY_CLASS_JIGGLE, DANGLY_CLASS_STATIC, DANGLY_CLASS_SWAY, DANGLY_CLASS_SWING, DANGLY_MAX_BONES, DanglyStateHeader, DanglyStepParams, Mat4F, QuatXyzw, VANILLA_CONSTRAINT_MAX, VanillaStateHeader, Vec3F,
    dangly_joints_step, vanilla_dangly_run,
};
use crate::math::max_f32;

/// How long an animation has to hold a part at rest before its joints have it again: longer than one that idles takes to cross it.
const REST_HOLD: f32 = 0.5;
/// How long what the engine's way of swinging cannot reach of a shape that was handed over takes to be gone.
const HAND_OVER: f32 = 0.25;
/// So far up a tree it is asked whether an animation moves the part, and who wears it.
const TREE_DEEP: usize = 64;
const WORN_DEEP: usize = 8;

const NO_PLACE: Vec3F = Vec3F { x: 0.0, y: 0.0, z: 0.0 };
const NO_TURN: QuatXyzw = QuatXyzw { x: 0.0, y: 0.0, z: 0.0, w: 0.0 };
const NO_WORLD: Mat4F = Mat4F { m: [0.0; 16] };

/// Where the joints of a part are, and how fast.
pub struct Joints {
    pub head: DanglyStateHeader,
    pub x: Box<[Vec3F]>,
    pub v: Box<[Vec3F]>,
    /// As they were drawn last, and where they hang to.
    pub published: Box<[Vec3F]>,
    pub target: Box<[Vec3F]>,
}

impl Joints {
    fn new(n: usize) -> Self {
        let none = || vec![NO_PLACE; n].into_boxed_slice();
        let head = DanglyStateHeader {
            moved: 0.0, prev_scale: 1.0, prev_pos: NO_PLACE, prev_rot: NO_TURN, prev_world: NO_WORLD, inv_world: NO_WORLD, world_rot: NO_WORLD, world_rot_t: NO_WORLD, seeded: 0, has_world: 0, _pad: [0; 2],
        };
        Self { head, x: none(), v: none(), published: none(), target: none() }
    }
}

/// The same of a part that swings vertex by vertex: where each is, where it was a step before, and how fast it goes.
pub struct Stock {
    pub head: VanillaStateHeader,
    pub now: Box<[Vec3F]>,
    pub was: Box<[Vec3F]>,
    pub v: Box<[Vec3F]>,
}

impl Stock {
    fn new(n: usize) -> Self {
        let none = || vec![NO_PLACE; n].into_boxed_slice();
        Self { head: VanillaStateHeader { prev_pos: NO_PLACE, prev_rot: NO_TURN, acc: 0.0, seeded: 0, _pad: [0; 3] }, now: none(), was: none(), v: none() }
    }
}

/// How far each vertex of a shape that was handed over lies past where it may swing to, and how long that still shows.
pub struct Fade {
    pub past: Box<[Vec3F]>,
    pub left: f32,
}

fn quat([x, y, z, w]: Quat) -> QuatXyzw {
    QuatXyzw { x, y, z, w }
}

fn vec(v: V3) -> Vec3F {
    vecs(&[v])[0]
}

fn place([.., x, y, z, _]: Mat) -> V3 {
    [x, y, z]
}

/// Who wears part `p`: the creature that it is of, or that whoever it is of hangs on.
pub(super) fn wearer(w: &World, p: usize) -> Option<u32> {
    let mut o = w.x.part_obj(p);
    for _ in 0..WORN_DEEP {
        if !w.x.lives(o) {
            return None;
        }
        if w.x.obj_flags(index(o)) & CREATURE != 0 {
            return Some(o);
        }
        o = w.x.obj_attach_to(index(o));
    }
    None
}

/// Whether an animation holds part `p` off its rest, or anything above it but the root: that moves all there is.
fn is_posed(w: &World, models: &Models, mut p: usize) -> bool {
    for _ in 0..TREE_DEEP {
        let Ok(up) = usize::try_from(w.x.part_parent(p)) else { return false };
        let Some(n) = models.of(w.p.part_model(p)).and_then(|m| m.node(w.p.part_node(p))) else { return false };
        if p >= w.p.part_count {
            return false;
        }
        if dangly_posed_check(quat(w.x.part_rot(p)), quat(n.turn), vec(w.x.part_pos(p)), vec(n.place)) {
            return true;
        }
        p = up;
    }
    false
}

impl Work {
    /// Which way cloth of that class goes, `rigged` when it has joints and `posed` when an animation has it.
    pub(super) fn path(&self, class: u8, rigged: bool, posed: bool) -> u8 {
        let view = &*self.view;
        let kind_on = match class {
            DANGLY_CLASS_SWAY => view.sway != 0,
            DANGLY_CLASS_JIGGLE => view.jiggle != 0,
            DANGLY_CLASS_SWING => view.swing != 0,
            _ => true,
        };
        dangly_choose_path(class, rigged, view.auto != 0, kind_on, view.skinning != 0, posed)
    }

    /// Part `p`, which `hang` tells of, goes on by [`super::View::dt`]. `near` says that walls may hold it, and `windy` that there is any wind where it is.
    pub(super) fn swing(&mut self, w: &World, models: &Models, p: usize, h: &mut Hung, hang: &Hang, near: &mut dyn FnMut() -> bool, windy: bool) {
        let (rigged, class) = (hang.rig.is_some(), hang.class());
        let posed = self.view.auto != 0 && rigged && class != DANGLY_CLASS_STATIC && self.is_held(w, models, p, h, hang);
        let path = self.path(class, rigged, posed);
        if path == DANGLY_PATH_REST {
            self.drop_stock(w, p, h);
            self.drop_rig(w, p, h);
            self.view.resting += 1;
            return;
        }
        if path == DANGLY_PATH_RIGGED
            && let Some(rig) = &hang.rig
            && self.by_joints(w, p, h, hang, rig, near, windy)
        {
            return;
        }
        self.view.posed += i32::from(posed);
        self.by_vertices(w, p, h, hang, windy);
    }

    /// Whether an animation has part `p`, from the frame in which it moves it until it hangs at rest again. What a creature wears never is.
    fn is_held(&mut self, w: &World, models: &Models, p: usize, h: &mut Hung, hang: &Hang) -> bool {
        h.held = 'held: {
            if wearer(w, p).is_some() {
                break 'held false;
            }
            if is_posed(w, models, p) {
                h.rest_for = 0.0;
                break 'held true;
            }
            if !h.held {
                break 'held false;
            }
            let dt = self.view.dt;
            if dt.is_finite() && dt > 0.0 {
                h.rest_for += dt;
            }
            // SAFETY: the model's own, which the part is of.
            h.rest_for < REST_HOLD || h.stock.as_ref().is_some_and(|s| s.head.seeded != 0 && !dangly_near_rest(&s.now, vecs(unsafe { hang.places.all() })))
        };
        h.held
    }

    /// Whether part `p` could be moved by its joints, into the matrices that the card moves its vertices by.
    #[expect(clippy::too_many_arguments, reason = "what its caller has of the part")]
    fn by_joints(&mut self, w: &World, p: usize, h: &mut Hung, hang: &Hang, rig: &Rig, near: &mut dyn FnMut() -> bool, windy: bool) -> bool {
        let bones = rig.bone_joint.len();
        let shared = self.at.mesh_of(w, p);
        if !rig.skinned || bones == 0 || shared < 0 || !(self.at.skinned)(shared) {
            self.drop_rig(w, p, h);
            self.view.no_skin_range += 1;
            return false;
        }
        let reach = dangly_reach(rig.shear, rig.arm, rig.cone, &rig.cap, self.view.cage);
        let Some(at) = self.cells.take(w, p, h, bones, reach, w.skin().is_quiet()) else {
            self.drop_rig(w, p, h);
            self.view.no_bone_range += 1;
            return false;
        };
        self.drop_stock(w, p, h);
        if h.joints.as_ref().is_none_or(|j| j.x.len() != rig.rest.len()) {
            h.joints = Some(Box::new(Joints::new(rig.rest.len())));
        }

        let world = w.x.part_world(p);
        let wearer = wearer(w, p);
        let (time, mean) = self.air(windy, self.pass);
        let point = self.push(place(world), windy);
        let collide = self.view.collide != 0 && near();
        let walled = self.walls(w, p, h, hang, rig, &world, collide);
        match wearer.filter(|_| rig.strand && self.view.strand > 0.0) {
            Some(_) => self.meets(h),
            None => h.body = None,
        }
        let view = &*self.view;
        let params = DanglyStepParams {
            part_world: Mat4F { m: world }, mean: vec(mean), point: vec(point), time, field: if windy { 1.0 } else { 0.0 }, dt: view.dt, wind_gain: view.wind_gain, tilt: view.tilt, cage: view.cage,
            strand_knob: view.strand, omega: rig.omega, zeta: rig.zeta, air_gain: rig.air, cone: rig.cone, rest_down: vec(rig.rest_down), hang: vec(rig.hang), class_id: rig.class, shear: rig.shear.into(),
            rig_strand: rig.strand.into(), worn: wearer.is_some().into(), columns: rig.columns, segments: rig.segments,
        };
        let (Some(j), cell) = (h.joints.as_deref_mut(), h.cell.n) else { return false };
        let mut to = [NO_WORLD; DANGLY_MAX_BONES];
        let to = &mut to[..bones.min(cell as usize).min(DANGLY_MAX_BONES)];
        let walls = h.walls.as_deref().filter(|_| walled).map(|w| &w.faces);
        let n = walls.map_or(0, |f| f.faces as usize);
        let body = h.body.as_deref();
        let moved = dangly_joints_step(
            &params, vecs(&rig.rest), &rig.parent, &rig.cap, vecs(&rig.drag_diag), vecs(&rig.drag_off), &rig.bone_joint, &mut j.head, &mut j.x, &mut j.v, &mut j.published, &mut j.target,
            walls.map_or(&[], |f| &f.plane), walls.map_or(&[], |f| &f.edges[0]), walls.map_or(&[], |f| &f.edges[1]), walls.map_or(&[], |f| &f.edges[2]), n, walls.map_or(&[], |f| &f.first),
            walls.map_or(&[], |f| &f.count), walls.map_or(&[], |f| &f.pair_face), walls.map_or(&[], |f| &f.pair_clear), walls.map_or(0, |f| f.pairs as usize), body.map_or(&[], |b| &b.a),
            body.map_or(&[], |b| &b.b), body.map_or(&[], |b| &b.r), body.map_or(0, |b| b.n), body.and_then(|b| b.sheet(rig)).as_ref(), to,
        );
        let far = j.head.moved;
        let view = &mut *self.view;
        view.parts += 1;
        match rig.class {
            DANGLY_CLASS_SWAY => view.swaying += 1,
            DANGLY_CLASS_JIGGLE => view.jiggling += 1,
            DANGLY_CLASS_SWING => view.swinging += 1,
            _ => {}
        }
        // in a cell that is new to it, where it was in the last frame is where it is now: else it would smear from what somebody else left there
        let fresh = w.bone_base(p) != at;
        w.put_bone_base(p, at);
        if !moved && !fresh {
            view.settled += 1;
            return true;
        }
        for (to, from) in matrices(w, at, cell).iter_mut().zip(to) {
            *to = skin_store_affine(from).m;
        }
        if fresh {
            let (slot, off) = (at as usize / BONES, at as usize % BONES);
            w.poses().seed(slot, off..off + cell as usize);
        }
        self.note_moved(w, p, if fresh { f32::INFINITY } else { far });
        w.p.mark_part(p, DEFORM);
        true
    }

    /// Part `p` goes the engine's way: its vertices are moved one by one.
    fn by_vertices(&mut self, w: &World, p: usize, h: &mut Hung, hang: &Hang, windy: bool) {
        // SAFETY: the model's own, which the part is of.
        let (rest, holds) = unsafe { (hang.places.all(), hang.constraints.all()) };
        let n = rest.len().min(holds.len());
        if n == 0 || !self.take_form(w, p, h, rest, hang.drawn) {
            self.drop_rig(w, p, h);
            return;
        }
        if h.stock.as_ref().is_none_or(|s| s.now.len() != rest.len()) {
            let mut s = Box::new(Stock::new(rest.len()));
            if let Some(rig) = &hang.rig
                && self.hand_over(w, p, h, hang, rig, n, &mut s)
                && let Some(f) = &mut h.form
            {
                f.now[..n].copy_from_slice(&s.now[..n]);
                fade(&mut h.fade, &mut f.now[..n], 0.0);
            }
            h.stock = Some(s);
        }
        self.drop_rig(w, p, h);
        let (Some(mut f), Some(s)) = (h.form.take(), h.stock.as_deref_mut()) else { return };
        let (world, dt) = (w.x.part_world(p), self.view.dt);
        // (its size is not in the turn: a turn of another length than one would scale all that is turned by it)
        let (at, turn) = (place(world), turn_of(&world));
        self.note_was(w, p, &f.now[..n]);
        let wind = self.wind(at, dt, windy);
        let far = vanilla_dangly_run(vecs(rest), holds, hang.displacement, hang.tightness, hang.period, &mut s.head, &mut s.now, &mut s.was, &mut s.v, vec(at), quat(turn), vec(wind), dt, &mut f.now[..n]);
        let far = max_f32(far, fade(&mut h.fade, &mut f.now[..n], dt));
        let view = &mut *self.view;
        view.parts += 1;
        view.stocked += 1;
        view.verts += n as i32;
        self.note_moved(w, p, far);
        if far > 0.0 {
            self.send_form(w, p, &mut f);
        }
        h.form = Some(f);
    }

    /// Begins `s` from the shape the joints of part `p` drew last, and from where it hung then. False when there is none.
    #[expect(clippy::too_many_arguments, reason = "what its caller has of the part")]
    fn hand_over(&mut self, w: &World, p: usize, h: &mut Hung, hang: &Hang, rig: &Rig, n: usize, s: &mut Stock) -> bool {
        let at = w.bone_base(p);
        let Some(j) = h.joints.as_deref().filter(|j| at >= 0 && j.head.seeded != 0 && rig.skinned) else { return false };
        let bones = &*matrices(w, at, rig.bone_joint.len() as i32);
        // SAFETY: the model's own, which the part is of.
        let (rest, holds, weights, slots) = unsafe { (hang.places.all(), hang.constraints.all(), rig.weights.all(), rig.bones.all()) };
        let n = n.min(weights.len()).min(slots.len() / 4);
        if bones.is_empty() || n == 0 {
            return false;
        }
        if h.fade.as_ref().is_none_or(|f| f.past.len() < n) {
            h.fade = Some(Fade { past: vec![NO_PLACE; n].into(), left: 0.0 });
        }
        let Some(fade) = &mut h.fade else { return false };
        fade.left = HAND_OVER;
        fade.past.fill(NO_PLACE);
        for v in 0..n {
            let mut at = [0.0; 3];
            for k in 0..4 {
                let (much, slot) = (weights[v][k], usize::from(slots[v * 4 + k]));
                if much > 0.0 && slot < bones.len() {
                    let to = placed(rest[v], &bones[slot]);
                    at = core::array::from_fn(|k| at[k] + to[k] * much);
                }
            }
            let hold = holds[v];
            let cap = if hold > 0.0 { max_f32(hang.displacement * (1.0 - hold / VANILLA_CONSTRAINT_MAX), 0.0) } else { 0.0 };
            let off = least(most(core::array::from_fn(|k| at[k] - rest[v][k]), [-cap; 3]), [cap; 3]);
            let seat: V3 = core::array::from_fn(|k| rest[v][k] + off[k]);
            (s.now[v], s.was[v], s.v[v]) = (vec(seat), vec(seat), NO_PLACE);
            fade.past[v] = vec(core::array::from_fn(|k| at[k] - seat[k]));
        }
        (s.head.prev_pos, s.head.prev_rot, s.head.acc, s.head.seeded) = (j.head.prev_pos, j.head.prev_rot, 0.0, 1);
        true
    }

    /// Part `p` has no joints any more: its matrices are the next one's.
    pub(super) fn drop_rig(&mut self, w: &World, p: usize, h: &mut Hung) {
        self.cells.give(w, p, h);
        (h.joints, h.walls, h.body) = (None, None, None);
    }

    /// Part `p` has no vertices of its own any more.
    pub(super) fn drop_stock(&mut self, w: &World, p: usize, h: &mut Hung) {
        h.fade = None;
        h.stock = None;
        self.drop_form(w, p, h, true);
    }

    // ---- what the renderer is to know ----

    /// The place part `p` is drawn from, when it has one.
    fn seat(&self, w: &World, p: usize) -> Option<usize> {
        let view = &*self.view;
        let i = usize::try_from(self.at.slot_of(w, p)).ok().filter(|&i| i < usize::try_from(view.seats_n).unwrap_or(0) && !view.seats.is_null())?;
        // SAFETY: C# says that there are as many, here and below.
        (unsafe { view.seats.add(i).read() } == p as i32).then_some(i)
    }

    /// Keeps the vertices `was` of part `p` as they are still drawn, for how far each moves until the next frame.
    pub(super) fn note_was(&mut self, w: &World, p: usize, was: &[Vec3F]) {
        let Some(i) = self.seat(w, p).filter(|_| self.view.armed != 0) else { return };
        let (v, floats) = (&mut *self.view, was.len() * 3);
        if v.was_frame != v.frame {
            (v.was_frame, v.was_n) = (v.frame, 0);
        }
        let cap = next_dangly_prev_cap(v.was_n, was.len() as i32, self.was.len() as i32);
        let Ok(cap) = usize::try_from(cap) else { return };
        if cap > self.was.len() {
            if self.was.try_reserve_exact(cap - self.was.len()).is_err() {
                return;
            }
            self.was.resize(cap, 0.0);
            v.was = self.was.as_ptr();
        }
        let at = v.was_n as usize;
        let Some(to) = self.was.get_mut(at..at + floats) else { return };
        for (to, from) in to.as_chunks_mut::<3>().0.iter_mut().zip(places(was)) {
            *to = *from;
        }
        // SAFETY: see `seat`.
        unsafe {
            v.was_at.add(i).write(v.frame);
            v.was_first.add(i).write(v.was_n);
            v.was_count.add(i).write(was.len() as i32);
        }
        v.was_n += floats as i32;
    }

    /// The vertices of part `p` moved by as much as `far` at most: its shadow is drawn anew once that adds up to more than [`super::View::still`].
    pub(super) fn note_moved(&mut self, w: &World, p: usize, far: f32) -> bool {
        let Some(i) = self.seat(w, p) else { return false };
        let v = &*self.view;
        // SAFETY: see `seat`.
        unsafe {
            let moved = adds_up(&mut *v.moved_by.add(i), far, v.still);
            if moved {
                v.moved_at.add(i).write(v.frame);
            }
            moved
        }
    }
}

/// Whether what moved by `far` once more has come further than `still` since this said so last.
pub fn adds_up(by: &mut f32, far: f32, still: f32) -> bool {
    if !by.is_finite() || *by < 0.0 {
        *by = 0.0;
    }
    if far.is_nan() || far <= 0.0 {
        return false;
    }
    if far.is_infinite() {
        *by = 0.0;
        return true;
    }
    *by += far;
    let moved = *by > if still.is_nan() || still < 0.0 { 0.0 } else { still };
    if moved {
        *by = 0.0;
    }
    moved
}

/// Adds to `to` what still shows of the shape it was handed, which is `dt` older then. By how much that moved it.
fn fade(f: &mut Option<Fade>, to: &mut [Vec3F], dt: f32) -> f32 {
    let Some(f) = f.as_mut().filter(|f| f.left > 0.0) else { return 0.0 };
    let out = dangly_fade_step(f.left, dt, &f.past, to);
    f.left = out.next_left;
    out.move_dist
}
