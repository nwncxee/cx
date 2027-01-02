//! Cloaks, hair, tails and banners that swing and keep out of the body that wears them and of the walls they hang at, and meshes that change their form.
//!
//! What is known of a part is in one place ([`Hung`]), from the frame in which it first swings until its object goes, has another tree, or is too far off
//! to be seen swinging. It goes on in the step of its object ([`Cloths::walk`]), by its joints or vertex by vertex ([`swing`]). Around it are the air
//! ([`air`]), the walls ([`walls`]) and the body it is worn on ([`body`], [`strands`]).
//!
//! C# states a model's cloth when it is asked for the model, takes and gives back what a moved mesh is drawn from ([`forms`]), and says by [`View`] what
//! the player has set.

use alloc::boxed::Box;
use alloc::vec::Vec;

use super::box_grid::BoxGrid;
use super::posing::Shapes;
use super::skins::Need;
use super::steps::{World, index};
use super::transforms::{One, Rows, V3};
use crate::alloy::core::world_impulses::WorldImpulsesCore;

mod air;
mod body;
mod cells;
mod facts;
mod forms;
mod near;
mod seen;
mod sieve;
mod sorted;
mod strands;
mod swing;
mod walls;

pub use air::{GUSTS, Wind};
pub use body::Body;
pub use cells::Cell;
pub use facts::{HangIn, NodeIn, RigIn};
pub use forms::{Form, Got, Said, said};
pub use near::{FACES, Faces, Hangs, Near, PAIRS, SKIN, VERTS, box_under, touch};
pub use seen::{Seen, Store};
pub use swing::{Fade, Joints, Stock, adds_up};
pub use walls::{Face, MESH_FACES, Shape, Wall};

use facts::Model;

/// What C# reads and writes of the whole.
#[derive(Debug)]
#[repr(C)]
pub struct View {
    // what C# says of the moment, and says again when it answers
    /// How much time the walk goes on by.
    pub dt: f32,
    /// Cloth swings; by joints; of each kind; keeps out of walls.
    pub enabled: u8,
    pub auto: u8,
    pub sway: u8,
    pub jiggle: u8,
    pub swing: u8,
    pub collide: u8,
    /// The card moves vertices by matrices.
    pub skinning: u8,
    /// The area has a roof.
    pub interior: u8,
    /// The wind is CX's own.
    pub wind_owned: u8,
    /// Blasts are felt; who walks leaves a wake.
    pub blasts: u8,
    pub wakes: u8,
    /// The renderer draws, and counts [`Self::frame`].
    pub armed: u8,
    pub wind_gain: f32,
    pub tilt: f32,
    pub cage: f32,
    pub strand: f32,
    /// How far a cloth moves before its shadow is drawn anew.
    pub still: f32,
    pub breeze: f32,
    /// How much cloth feels of a blast.
    pub cloth_gain: f32,
    pub frame: i32,
    // what a check holds: the air clock, when it is a number; the wall clock in ten-millionths of a second, unless it is below 0, and by how much it goes
    // on with each look at it
    pub pinned: f32,
    /// The walk that the air was taken in last.
    pub air_frame: i32,
    pub held_at: i64,
    pub held_each: i64,
    // the renderer's, by the place a part is drawn from: whose it is; the frame its vertices were kept in, and where and how many; how far it moved
    // since its shadow was drawn, and when that was
    pub seats: *const i32,
    pub was_at: *mut i32,
    pub was_first: *mut i32,
    pub was_count: *mut i32,
    pub moved_by: *mut f32,
    pub moved_at: *mut i32,
    /// By recipe the box of what it draws.
    pub boxes: *const [V3; 2],
    pub seats_n: i32,
    pub boxes_n: i32,
    /// The vertices that were kept, and in which frame.
    pub was: *const f32,
    pub was_n: i32,
    pub was_frame: i32,
    pub said: *const Said,
    pub said_n: i32,
    /// Gusts that objects made.
    pub stirred: i32,
    // counted until C# has said them
    pub parts: i32,
    pub verts: i32,
    pub swaying: i32,
    pub jiggling: i32,
    pub swinging: i32,
    pub stocked: i32,
    pub resting: i32,
    pub settled: i32,
    pub posed: i32,
    pub no_skin_range: i32,
    pub no_bone_range: i32,
    pub wall_parts: i32,
    pub gathers: i32,
    pub gathered: i32,
    pub wall_dropped: i32,
    pub wall_truncated: i32,
    pub strands: i32,
    pub capsules: i32,
    pub capsules_dropped: i32,
    pub bodies_kept: i32,
    pub morphs: i32,
    pub uv_morphs: i32,
    /// Vertices were moved so many times.
    pub produced: i32,
    /// Cells of matrices that are somebody's, and the most there ever were.
    pub cells: i32,
    pub cells_high: i32,
    /// Parts that have vertices of their own.
    pub forms: i32,
    pub ticks: i64,
    pub gather_ticks: i64,
    /// When the window began in which walls are looked for, and how much of it was spent.
    pub window_at: i64,
    pub window_spent: i64,
    /// By part how far from its rest its joints may take it, 0 when none do.
    pub reaches: *mut f32,
}

/// The scene as cloth needs it besides [`World`]. Whoever makes one says that the columns have as many rows as that says, that all of it lies there as
/// long as the cloths do, and that nobody else is in a call of any of it while they are.
#[derive(Clone, Copy)]
pub struct Place {
    pub obj_visible: *const u8,
    /// How strong a gust an object makes that moves in the wind.
    pub obj_gust: *const f32,
    /// `MODEL_CLASS_*` of an object's model.
    pub obj_class: *const u8,
    pub part_mesh: *const i32,
    pub part_recipe: *const i32,
    pub part_slot: *const i32,
    pub part_lo: *const V3,
    pub part_hi: *const V3,
    pub part_shape: *const *const Shape,
    pub grid: *const BoxGrid,
    pub wind: *mut Wind,
    pub impulses: *mut WorldImpulsesCore,
    /// Whether the card moves the vertices of a range of the arena by matrices.
    pub skinned: fn(i32) -> bool,
    /// Writes the places and the uv of a range's vertices.
    pub write: fn(i32, &[V3], Option<&[[f32; 2]]>) -> bool,
    pub ticks: fn() -> i64,
    /// Of those in a second.
    pub tick_rate: i64,
}

impl Place {
    // SAFETY of all of these: whoever made it says that it lies there.
    fn visible(&self, w: &World, o: usize) -> bool {
        o < w.x.object_count && unsafe { self.obj_visible.add(o).read() } != 0
    }

    fn class_of(&self, w: &World, o: usize) -> u8 {
        if o < w.x.object_count { unsafe { self.obj_class.add(o).read() } } else { 0 }
    }

    fn gust_of(&self, w: &World, o: usize) -> f32 {
        if o < w.x.object_count { unsafe { self.obj_gust.add(o).read() } } else { 0.0 }
    }

    fn mesh_of(&self, w: &World, p: usize) -> i32 {
        if p < w.x.part_count { unsafe { self.part_mesh.add(p).read() } } else { -1 }
    }

    fn recipe_of(&self, w: &World, p: usize) -> i32 {
        if p < w.x.part_count { unsafe { self.part_recipe.add(p).read() } } else { -1 }
    }

    fn slot_of(&self, w: &World, p: usize) -> i32 {
        if p < w.x.part_count { unsafe { self.part_slot.add(p).read() } } else { -1 }
    }

    fn part_box(&self, w: &World, p: usize) -> (V3, V3) {
        if p < w.x.part_count { unsafe { (self.part_lo.add(p).read(), self.part_hi.add(p).read()) } } else { ([0.0; 3], [0.0; 3]) }
    }

    fn shape(&self, w: &World, p: usize) -> Option<&Shape> {
        if p < w.x.part_count { unsafe { self.part_shape.add(p).read().as_ref() } } else { None }
    }

    fn grid(&self) -> Option<&BoxGrid> {
        unsafe { self.grid.as_ref() }
    }

    /// The wind, when it is CX's.
    fn wind(&self, v: &View) -> Option<&Wind> {
        if v.wind_owned == 0 { None } else { unsafe { self.wind.as_ref() } }
    }

    /// The blasts, when there are any and they are felt.
    fn impulses(&self, v: &View) -> Option<&WorldImpulsesCore> {
        if v.blasts == 0 { None } else { unsafe { self.impulses.as_ref() } }.filter(|c| c.any_waves != 0 || c.any_wakes != 0)
    }
}

/// What is known of a part that swings or has a form of its own.
#[derive(Default)]
pub struct Hung {
    /// An animation has it, and for how long that has held it at rest.
    pub held: bool,
    pub rest_for: f32,
    /// Its matrices.
    pub cell: Cell,
    pub joints: Option<Box<Joints>>,
    pub stock: Option<Box<Stock>>,
    pub fade: Option<Fade>,
    pub walls: Option<Box<Wall>>,
    pub body: Option<Box<Body>>,
    pub form: Option<Form>,
}

impl Hung {
    /// Nothing is known of it that would not be the same of any other.
    fn is_bare(&self) -> bool {
        !self.held && self.cell.n == 0 && self.joints.is_none() && self.stock.is_none() && self.walls.is_none() && self.body.is_none() && self.form.is_none()
    }
}

/// The cloth of every model that was stated, by the row of its id.
#[derive(Default)]
struct Models {
    of: Vec<Option<Box<Model>>>,
    /// Asked for in the call that is under way: none is asked for twice.
    asked: Vec<u32>,
}

impl Models {
    #[inline]
    fn of(&self, id: u32) -> Option<&Model> {
        self.of.get(index(id))?.as_deref().filter(|m| m.id == id && id != 0)
    }

    /// C# has to state model `id` first, unless it did or was asked already.
    #[inline]
    fn lacks(&self, id: u32) -> bool {
        id != 0 && self.of(id).is_none() && !self.asked.contains(&id)
    }
}

/// All but the models, which are read while this is worked on.
struct Work {
    view: One<View>,
    at: Place,
    /// By part, where it lies in `hung`, and one.
    rows: Rows<u32>,
    hung: Vec<Option<Box<Hung>>>,
    free: Vec<u32>,
    /// Emptied, for who is next.
    spare: Vec<Box<Hung>>,
    cells: cells::Cells,
    near: Box<Near>,
    /// What is made here takes the place of what a part had, which is the next one's. And what its wearer is made of.
    next: Box<Body>,
    offers: Vec<strands::Offer>,
    sieves: sieve::Sieves,
    found: Vec<i32>,
    hoisted: air::Hoisted,
    pass: i32,
    /// The vertices of this frame before they were moved.
    was: Vec<f32>,
    /// The parts that have forms, and how many there ever were.
    forms: Vec<u32>,
    forms_made: u32,
    said: Vec<Said>,
}

pub struct Cloths {
    models: Models,
    work: Work,
    /// Whose cloth went on, and how often that had been composed then.
    #[cfg(test)]
    pub(super) done: Vec<(usize, i32)>,
}

// SAFETY: the pointers in its view are to its own memory and to C#'s, and nothing in it is shared.
unsafe impl Send for Cloths {}

/// Entries kept for who is next, and room for the objects around a cloth.
const SPARE: usize = 64;
const FOUND: usize = 1024;

/// Whether walls may hold the cloth of an object, which its step knows: never, or unless it is too far off. Each time that one could be and is too far it is
/// counted.
#[derive(Clone, Copy, Debug, Default)]
pub struct Far {
    /// It is too far off to swing at all.
    pub rests: bool,
    pub no_walls: bool,
}

/// What a walk did besides.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Walked {
    /// Parts held at rest for they are far off; those that no wall held for it.
    pub rigid: i32,
    pub walls: i32,
}

impl Cloths {
    /// For `parts` parts.
    pub fn new(parts: usize, at: Place) -> Self {
        // SAFETY: numbers, and pointers that are null until C# says where its columns lie.
        let mut view: View = unsafe { core::mem::zeroed() };
        (view.pinned, view.held_at, view.air_frame, view.was_frame) = (f32::NAN, -1, -1, -1);
        let cells = cells::Cells::new(parts);
        view.reaches = cells.reach.lent();
        let work = Work {
            view: One::new(view),
            at,
            rows: Rows::new(parts),
            hung: Vec::new(),
            free: Vec::new(),
            spare: Vec::new(),
            cells,
            near: Box::default(),
            next: Box::new(Body::NONE),
            offers: Vec::new(),
            sieves: sieve::Sieves::default(),
            found: alloc::vec![0; FOUND],
            hoisted: air::Hoisted::default(),
            pass: 0,
            was: Vec::new(),
            forms: Vec::new(),
            forms_made: 0,
            said: Vec::with_capacity(16),
        };
        Self {
            models: Models::default(),
            work,
            #[cfg(test)]
            done: Vec::new(),
        }
    }

    /// Where C# finds its view; `self` stays where it is from now on.
    pub fn view(&mut self) -> *mut View {
        self.work.view.lent()
    }

    // ---- models ----

    /// States what model `id` says of its cloth.
    ///
    /// # Safety
    /// Everything that is handed over lies there, and what is the model's own for as long as anything in the scene is of it.
    pub unsafe fn state(&mut self, id: u32, nodes: &[NodeIn], hangs: &[HangIn]) {
        if id == 0 {
            return;
        }
        let (at, all) = (index(id), &mut self.models.of);
        if at >= all.len() {
            all.resize_with(at + 1, || None);
        }
        // SAFETY: the caller's.
        all[at] = Some(Box::new(unsafe { Model::new(id, nodes, hangs) }));
    }

    /// Model `id` is another than what was stated.
    pub fn forget(&mut self, id: u32) {
        if self.models.of(id).is_some() {
            self.models.of[index(id)] = None;
        }
    }

    /// C# is asked for a model. When it does not state that one, nothing of it swings.
    pub fn wants(&mut self, n: Need) {
        self.models.asked.push(n.model);
    }

    /// A call is done or given up: what was not stated in it is asked for in the next.
    pub fn asks_anew(&mut self) {
        self.models.asked.clear();
    }

    // ---- what comes of it ----

    /// C# heard all that it was told.
    pub fn heard(&mut self) {
        self.work.said.clear();
        self.work.show();
    }

    /// What C# got for form `n` of part `p`: see [`said::TAKE`]. False when nobody has that any more, and it is C#'s to give back.
    pub fn ranged(&mut self, p: usize, n: u32, got: Got) -> bool {
        self.work.ranged(p, n, got)
    }

    /// Object `i` went from `was` to `now` in the wind.
    pub fn stirs(&mut self, w: &World, i: usize, was: V3, now: V3) {
        let strength = self.work.at.gust_of(w, i);
        self.work.stirs(was, now, strength);
    }

    /// Somebody walked from `was` to `now`.
    pub fn wakes(&mut self, was: V3, now: V3) {
        self.work.wakes(was, now);
    }

    /// The air clock in walk `pass` and the wind of the area, in metres a second and as strong as cloth has it, for what swings by other rules.
    pub fn air(&mut self, pass: i32) -> (f32, V3) {
        let (clock, mean) = self.work.air(true, pass);
        (clock, mean.map(|c| c * self.work.view.wind_gain))
    }

    /// What is known of part `p`.
    pub fn part(&self, p: usize) -> Option<&Hung> {
        let at = (*self.work.rows.get(p)? as usize).checked_sub(1)?;
        self.work.hung.get(at)?.as_deref()
    }

    /// How many matrices of a slot it shares with others part `p` has for its own, 0 for none.
    #[inline]
    pub fn cell_of(&self, p: usize) -> i32 {
        self.part(p).map_or(0, |h| h.cell.n)
    }

    /// What is wrong about part `p`: it is gone and has something here still; its matrices lie in a slot that was not cut for cloth, or are not those
    /// it is drawn by, or its form stands elsewhere in the list than it says. For the audit.
    pub fn amiss(&self, w: &World, p: usize) -> [bool; 2] {
        let Some(h) = self.part(p) else { return [false; 2] };
        let (at, cell) = (usize::try_from(h.cell.at).unwrap_or(0), h.cell);
        let cut = cell.n == 0 || (w.poses().owner_of(at / crate::alloy::db::skins::BONES) == crate::alloy::db::skins::OWNER && w.bone_base(p) == cell.at);
        let listed = h.form.as_ref().is_none_or(|f| f.is_listed(&self.work.forms, p));
        [!w.p.part_lives(p), !cut || !listed]
    }

    /// Part `p` has `n` matrices of a slot it shares.
    #[cfg(test)]
    pub(super) fn cut(&mut self, p: usize, n: i32) {
        self.work.with(p, |_, h| h.cell.n = n);
    }

    /// The vertices `was` of part `p` are what it is still drawn with, for how far each moves until the next frame.
    pub fn note_was(&mut self, w: &World, p: usize, was: &[V3]) {
        self.work.note_was(w, p, facts::vecs(was));
    }

    /// The vertices of part `p` moved by as much as `far` at most. Whether its shadow is drawn anew for it.
    pub fn note_moved(&mut self, w: &World, p: usize, far: f32) -> bool {
        self.work.note_moved(w, p, far)
    }

    // ---- who comes and goes ----

    /// The `n` parts from `first` on are another object's from now on, or nobody's.
    pub fn gone(&mut self, w: &World, first: usize, n: usize) {
        // (from the last form that was made on, in which order C# gives their places back)
        let work = &mut self.work;
        // (who says more than there are has every part there is walked, and no more)
        let them = first..first.saturating_add(n).min(work.rows.len());
        for k in (0..work.forms.len()).rev() {
            if let Some(p) = work.forms.get(k).map(|&p| p as usize).filter(|p| them.contains(p)) {
                work.with(p, |work, h| work.drop_form(w, p, h, false));
            }
        }
        for p in them {
            if work.rows.get(p).is_some_and(|&at| at != 0) {
                work.with(p, |work, h| {
                    work.drop_rig(w, p, h);
                    *h = Hung::default();
                });
            }
        }
        work.show();
    }

    /// Row `p` has another part from now on, which may sit where the last one sat.
    pub fn recycled(&mut self, w: &World, p: usize) {
        let work = &mut self.work;
        if work.rows.get(p).is_some_and(|&at| at != 0) {
            work.with(p, |work, h| {
                work.drop_rig(w, p, h);
                work.drop_stock(w, p, h);
                *h = Hung::default();
            });
            work.show();
        }
    }

    /// The renderer lost all matrices there were: whoever had some takes others in the next frame.
    pub fn lose(&mut self, w: &World) {
        let work = &mut self.work;
        for p in 0..work.rows.len() {
            if work.rows[p] != 0 {
                work.with(p, |work, h| {
                    if h.cell.n != 0 {
                        work.cells.reach[p] = 0.0;
                        (h.cell, h.joints) = (Cell::default(), None);
                        w.put_bone_base(p, -1);
                    }
                });
            }
        }
        work.cells.lose(w);
        work.show();
    }

    // ---- a step ----

    /// The cloth of object `i` goes on, in walk `pass`. Or the model that C# has to state before anything of it does.
    pub fn walk(&mut self, w: &World, i: usize, pass: i32, far: Far) -> Result<Walked, Need> {
        let (models, work) = (&mut self.models, &mut self.work);
        let parts = w.x.parts_of(i);
        if let Some(p) = parts.clone().find(|&p| models.lacks(w.p.part_model(p))) {
            return Err(Need { model: w.p.part_model(p), part: p as i32, obj: i as i32 });
        }
        work.pass = pass;
        let (view, rests) = (&*work.view, far.rests);
        let (on, stands) = (view.enabled != 0 && !rests, view.dt <= 0.0);
        if on
            && !stands
            && let Err(need) = work.bodies(w, models, parts.clone())
        {
            // (the skins asked for it, and who is of one that C# does not state has none)
            w.skin().wants(need);
            return Err(need);
        }
        w.skin().asks_anew();
        models.asked.clear();
        #[cfg(test)]
        self.done.push((i, w.xf().composed_of(i)));
        let mut out = Walked::default();
        if on && stands {
            return Ok(out);
        }
        let scene = w.x.obj_scene(i);
        let windy = w.x.scenes().valid(scene) && w.x.scene_is_world(index(scene)) != 0;
        let since = if on { (work.at.ticks)() } else { 0 };
        for p in parts {
            let Some(model) = models.of(w.p.part_model(p)) else { continue };
            let node = w.p.part_node(p);
            if !model.node(node).is_some_and(|n| n.swings) {
                continue;
            }
            if !on {
                // it hangs as it was made, and not as it swung last
                if work.rows[p] != 0 {
                    work.with(p, |work, h| {
                        work.drop_rig(w, p, h);
                        work.drop_stock(w, p, h);
                    });
                }
                out.rigid += i32::from(rests);
                continue;
            }
            if !w.part_enabled(p) || w.p.part_merged(p) != 0 {
                continue;
            }
            let Some(hang) = model.hang(node) else { continue };
            let mut near = || {
                out.walls += i32::from(far.no_walls);
                !far.no_walls
            };
            work.with(p, |work, h| work.swing(w, models, p, h, hang, &mut near, windy));
        }
        if on {
            let took = (work.at.ticks)().wrapping_sub(since);
            work.view.ticks = work.view.ticks.wrapping_add(took);
        }
        work.show();
        Ok(out)
    }

    /// Gives the mesh of part `p` the form that `shapes` have at `t`, by as much as `much`. Whether that changed anything; or the model that C# has to
    /// state first.
    pub fn morph(&mut self, w: &World, p: usize, shapes: &Shapes, t: f32, much: f32) -> Result<bool, Need> {
        let (models, work) = (&mut self.models, &mut self.work);
        if p >= w.p.part_count {
            return Ok(false);
        }
        let id = w.p.part_model(p);
        if models.lacks(id) {
            return Err(Need { model: id, part: p as i32, obj: -1 });
        }
        models.asked.clear();
        let Some(node) = models.of(id).and_then(|m| m.node(w.p.part_node(p))) else { return Ok(false) };
        // SAFETY: the model's own, which the part is of.
        let rest = unsafe { (node.places.all(), node.uv.all(), node.drawn) };
        let moved = work.with(p, |work, h| work.morph(w, p, h, rest, shapes, t, much));
        work.show();
        Ok(moved)
    }
}

impl Work {
    /// The wall clock, in [`Place::tick_rate`].
    fn ticks(&mut self) -> i64 {
        let v = &mut *self.view;
        if v.held_at < 0 {
            return (self.at.ticks)();
        }
        v.held_at = v.held_at.wrapping_add(v.held_each);
        v.held_at.wrapping_mul(self.at.tick_rate / 10_000_000)
    }

    fn at_part(&mut self, p: usize) -> Option<&mut Hung> {
        let at = (*self.rows.get(p)? as usize).checked_sub(1)?;
        self.hung.get_mut(at)?.as_deref_mut()
    }

    /// Has `f` work on what is known of part `p`, which is forgotten when nothing is left of it.
    fn with<R>(&mut self, p: usize, f: impl FnOnce(&mut Self, &mut Hung) -> R) -> R {
        let at = (self.rows[p] as usize).checked_sub(1);
        let mut h = at.and_then(|at| self.hung[at].take()).or_else(|| self.spare.pop()).unwrap_or_default();
        let out = f(self, &mut h);
        if !h.is_bare() {
            let at = at.or_else(|| self.free.pop().map(|k| k as usize)).unwrap_or_else(|| {
                self.hung.push(None);
                self.hung.len() - 1
            });
            self.rows[p] = at as u32 + 1;
            self.hung[at] = Some(h);
            return out;
        }
        if let Some(at) = at {
            self.rows[p] = 0;
            self.free.push(at as u32);
        }
        if self.spare.len() < SPARE {
            *h = Hung::default();
            self.spare.push(h);
        }
        out
    }

    fn say(&mut self, s: Said) {
        self.said.push(s);
    }

    /// What C# finds in its view after a call.
    fn show(&mut self) {
        let v = &mut *self.view;
        (v.said, v.said_n) = (self.said.as_ptr(), self.said.len() as i32);
        (v.cells, v.cells_high, v.forms) = (self.cells.live, self.cells.high, self.forms.len() as i32);
    }
}

#[cfg(test)]
pub(super) mod tests;
