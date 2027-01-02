//! **The pose of each part**: what an animation that plays on an object makes of its parts, and of those of the pieces it wears.
//!
//! C# says which animation, how far it is and how much of it counts ([`Request`]). Each part whose node the animation drives has its tracks
//! sampled and blended into what the part had: place, turn and size, the alpha and the glow of a mesh, the colour, reach and strength of a
//! light, any of the numbers of an emitter. A piece another model lends an object (a head, a cloak) takes what the animation has under the
//! node the piece hangs on.
//!
//! What only C# can do is asked for ([`ask`]): how an animation it has not stated yet goes and fits a model, for that goes by names, and the
//! shapes of a mesh that changes its form. The walk goes on where it stopped.

use alloc::vec::Vec;

use super::anim::{
    CTL_ALPHA, CTL_LIGHT_COLOR, CTL_LIGHT_MUL, CTL_LIGHT_RADIUS, CTL_ORIENTATION, CTL_POSITION, CTL_SCALE, CTL_SELF_ILLUM, PART_KIND_AABB, PART_KIND_ANIM_MESH, PART_KIND_DANGLY,
    PART_KIND_LIGHT, PART_KIND_MERGED, PART_KIND_MESH, PART_KIND_SKIN, anim_blend_quat, anim_blend_scalar, anim_blend_vec3,
};
use super::emitters::wrote;
use super::kept::Kept;
use super::piece_links::{WALK_CAP, Walk};
use super::transforms::{Quat, V3, flag};
use crate::alloy::sims::{QuatXyzw, Vec3F};

#[cfg(test)]
mod churn_tests;
mod curve;
mod sample;
#[cfg(test)]
pub(super) mod tests;
mod tracks;
mod world;

pub use tracks::{Held, LIMITS, Limits, NodeIn, Rest, ShapeIn, Shapes, TrackIn, Tracks};
pub(super) use world::index;
pub use world::{World, dirty};

/// Where the sine and its kin come from: to the last bit what C# had.
pub trait Maths {
    fn sin(x: f32) -> f32;
    fn cos(x: f32) -> f32;
    fn acos(x: f32) -> f32;
    fn atan2(y: f32, x: f32) -> f32;
}

/// `SceneDb.PartLitAnim`: which numbers of a light an animation wrote, and that one changes them for good.
mod lit {
    pub const COLOUR: u8 = 1;
    pub const RADIUS: u8 = 2;
    pub const MUL: u8 = 4;
    pub const KEYED: u8 = 8;
}

/// What C# is asked, in [`Head::ask`].
pub mod ask {
    pub const NOTHING: i32 = 0;
    /// To state how the animation of the request fits `model`, which object `obj` is of, or shows from afar when `far` is not 0; `fit` is its
    /// answer.
    pub const FIT: i32 = 1;
    /// The same of `model`, which the piece `obj` is of: it begins at the child of `node` of the animation that has its name, or at the
    /// animation's own beginning when that is below 0. 0 when the animation has nothing for it.
    pub const PIECE: i32 = 2;
    /// To give the mesh of part `part` the shape that node `node` of the animation has; `fit` is answered 1 when that changed anything.
    pub const MORPH: i32 = 3;
}

/// Which animation, on whom, how far it is, by how much its places are scaled, and how much of it counts.
#[derive(Clone, Copy, Debug, Default)]
#[repr(C)]
pub struct Request {
    /// The animation's id, or what it was last, or 0.
    pub anim: u64,
    pub obj: i32,
    /// The model the object shows from afar just now, or 0.
    pub far: u32,
    pub t: f32,
    pub scale: f32,
    pub w: f32,
    /// The walk over a scene that asks, each of which has another number.
    pub pass: u32,
    /// Places and turns go along the curve through the keys, and emitters are there to be driven.
    pub curved: u8,
    pub driven: u8,
    pub pad: [u8; 6],
}

#[derive(Clone, Copy, Debug, Default)]
#[repr(C)]
pub struct Question {
    pub fit: u64,
    pub obj: i32,
    pub part: i32,
    pub node: i32,
    pub far: i32,
    pub model: u32,
    pub pad: u32,
}

#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct Head {
    pub request: Request,
    pub question: Question,
    /// Who moved and is to be stepped from now on if there is anything to do on it, in this order.
    pub moved: *const i32,
    pub moved_n: i32,
    /// Whether anything changed, and whether anything of where a part of the object itself is did.
    pub wrote: i32,
    pub placed: i32,
    /// Counted until C# has said them: parts posed, tracks played, pieces posed, animations that drive no node, values on Bezier curves, values
    /// for emitters when nobody took them, values of lights that changed, tracks of lights that there is nothing for.
    pub posed: i32,
    pub controllers: i32,
    pub pieces: i32,
    pub unbound: i32,
    pub beziers: i32,
    pub untaken: i32,
    pub lit: i32,
    pub unlit: i32,
    /// How often something that is played had to be let go, as there is no room for all that is played: see [`Limits`].
    pub crammed: i32,
}

#[derive(Clone, Copy, PartialEq)]
enum Stage {
    Done,
    /// The object's own parts, then those of what it shows from afar.
    Own,
    Far,
    Pieces,
    Piece,
}

/// The parts of one model that one fit drives, up to the next.
#[derive(Clone, Copy, Default)]
struct Tree {
    fit: u64,
    model: u32,
    at: usize,
    end: usize,
    /// Its parts are not marked for having been posed: a thing that never moves is looked at again only when something of it changed.
    still: bool,
    wrote: bool,
    placed: bool,
}

struct Job {
    stage: Stage,
    /// A question was asked and has its answer now.
    asked: bool,
    tree: Tree,
    /// The fit of the object's own model.
    own: u64,
    walk: Option<Walk>,
    piece: u32,
}

/// C# has to answer before it goes on.
struct Halt(i32);

pub struct Posing {
    pub tracks: Tracks,
    head: Kept<Head>,
    moved: Kept<[i32]>,
    job: Job,
}

// SAFETY: the pointer in its head is to its own list, and nothing in it is shared.
unsafe impl Send for Posing {}

impl Default for Posing {
    fn default() -> Self {
        Self::new()
    }
}

impl Posing {
    pub fn new() -> Self {
        Self::within(LIMITS)
    }

    pub fn within(limits: Limits) -> Self {
        // SAFETY: zeros are numbers.
        let moved: Kept<[i32]> = unsafe { Kept::zeroed(WALK_CAP + 2) };
        let head = Head {
            request: Request::default(), question: Question::default(), moved: moved.lent(), moved_n: 0, wrote: 0, placed: 0, posed: 0, controllers: 0, pieces: 0, unbound: 0, beziers: 0,
            untaken: 0, lit: 0, unlit: 0, crammed: 0,
        };
        let job = Job { stage: Stage::Done, asked: false, tree: Tree::default(), own: 0, walk: None, piece: 0 };
        Self { tracks: Tracks::within(limits), head: Kept::new(head), moved, job }
    }

    /// Where C# finds the head for as long as this lives.
    pub fn head(&self) -> *mut Head {
        self.head.lent()
    }

    /// How animation `anim` fits `model`, which was asked: under the node that the question names, -1 for none. See [`Tracks::fit`].
    pub fn fit(&mut self, model: u32, anim: u64, drives: &[i32], bound: i32, nodes: usize, rests: &[Rest]) -> u64 {
        self.tracks.fit(model, anim, self.head.question.node, drives, bound, nodes, rests)
    }

    /// Poses by [`Head::request`]. What C# is asked ([`ask`]), or 0 when it is done.
    pub fn pose<M: Maths>(&mut self, w: &World) -> i32 {
        (self.head.moved_n, self.head.wrote, self.head.placed) = (0, 0, 0);
        self.tracks.begin(self.head.request.pass);
        self.job.stage = Stage::Own;
        self.job.asked = false;
        self.job.tree = Tree::default();
        self.go::<M>(w)
    }

    /// As [`Self::pose`], by this one.
    pub fn pose_by<M: Maths>(&mut self, w: &World, request: Request) -> i32 {
        self.head.request = request;
        self.pose::<M>(w)
    }

    /// What became of the last one that is done.
    pub fn done(&self) -> &Head {
        &self.head
    }

    /// The `k`th of who moved in it.
    pub fn moved_at(&self, k: usize) -> Option<usize> {
        usize::try_from(*self.moved[..self.head.moved_n as usize].get(k)?).ok()
    }

    /// Goes on with the answer in [`Head::question`].
    pub fn answered<M: Maths>(&mut self, w: &World) -> i32 {
        if self.job.stage == Stage::Done {
            return ask::NOTHING;
        }
        self.job.asked = true;
        self.go::<M>(w)
    }

    fn go<M: Maths>(&mut self, w: &World) -> i32 {
        match self.on::<M>(w) {
            Ok(()) => {
                self.job.stage = Stage::Done;
                self.head.crammed = self.tracks.crammed;
                ask::NOTHING
            }
            Err(Halt(what)) => what,
        }
    }

    fn on<M: Maths>(&mut self, w: &World) -> Result<(), Halt> {
        let Some(i) = usize::try_from(self.head.request.obj).ok().filter(|&i| i < w.object_count) else { return Ok(()) };
        if self.job.stage == Stage::Own {
            let model = w.obj_model(i);
            if self.job.tree.fit == 0 {
                if model == 0 || w.parts_of(i).is_empty() {
                    return Ok(());
                }
                let Some(fit) = self.fit_of(i, model, false)? else {
                    self.head.unbound += 1;
                    return Ok(());
                };
                self.job.own = fit;
                self.begin(w, i, fit, model, w.obj_flags(i) & world::STATIC != 0);
            }
            self.tree::<M>(w)?;
            self.take(true);
            self.job.stage = Stage::Far;
        }
        if self.job.stage == Stage::Far {
            let far = self.head.request.far;
            if far != 0 && far != w.obj_model(i) {
                if self.job.tree.fit == 0 {
                    match self.fit_of(i, far, true)? {
                        Some(fit) => self.begin(w, i, fit, far, w.obj_flags(i) & world::STATIC != 0),
                        None => self.job.tree = Tree::default(),
                    }
                }
                if self.job.tree.fit != 0 {
                    self.tree::<M>(w)?;
                    self.take(true);
                }
            }
            if self.head.placed != 0 {
                w.flag(i, flag::MOVED);
                w.mark_object(i, dirty::XFORM);
                self.tell(i);
            }
            if self.head.wrote == 0 && w.flags(i) & flag::POSE_OWED == 0 {
                return Ok(());
            }
            self.job.walk = Some(w.links().pieces(i as u32));
            self.job.stage = Stage::Pieces;
        }
        loop {
            if self.job.stage == Stage::Pieces {
                let Some(piece) = self.job.walk.as_mut().and_then(|walk| walk.step(&mut w.links())) else { return Ok(()) };
                self.job.piece = piece;
                self.job.tree = Tree::default();
                self.job.stage = Stage::Piece;
            }
            let c = world::index(self.job.piece);
            if self.job.tree.fit == 0 {
                let model = w.obj_model(c);
                let fit = if model == 0 || w.parts_of(c).is_empty() { None } else { self.piece_fit(w, i, c, model)? };
                let Some(fit) = fit else {
                    self.job.stage = Stage::Pieces;
                    continue;
                };
                self.begin(w, c, fit, model, false);
            }
            self.tree::<M>(w)?;
            if self.job.tree.wrote {
                self.head.pieces += 1;
                if self.job.tree.placed {
                    w.flag(c, flag::MOVED);
                    w.mark_object(c, dirty::XFORM | dirty::ANIM);
                    self.tell(c);
                }
            }
            self.take(false);
            self.job.stage = Stage::Pieces;
        }
    }

    fn tell(&mut self, i: usize) {
        let n = self.head.moved_n as usize;
        if let Some(to) = self.moved.get_mut(n) {
            *to = i as i32;
            self.head.moved_n += 1;
        }
    }

    fn begin(&mut self, w: &World, i: usize, fit: u64, model: u32, still: bool) {
        let of = w.parts_of(i);
        self.job.tree = Tree { fit, model, at: of.start, end: of.end, still, wrote: false, placed: false };
    }

    /// What became of the tree that is done.
    fn take(&mut self, own: bool) {
        let tree = core::mem::take(&mut self.job.tree);
        self.head.wrote |= i32::from(tree.wrote);
        self.head.placed |= i32::from(own && tree.placed);
    }

    /// The answer, when one was asked for.
    fn answer(&mut self) -> Option<u64> {
        core::mem::take(&mut self.job.asked).then_some(self.head.question.fit)
    }

    /// A fit that is there, whose animation drives something.
    fn usable(&mut self, fit: u64) -> Option<u64> {
        (self.tracks.both(fit)?.0.bound > 0).then_some(fit)
    }

    fn fit_of(&mut self, i: usize, model: u32, far: bool) -> Result<Option<u64>, Halt> {
        if let Some(fit) = self.answer() {
            return Ok(self.usable(fit));
        }
        if let Some(fit) = self.tracks.find(model, self.head.request.anim, -1) {
            return Ok(self.usable(fit));
        }
        self.head.question = Question { obj: i as i32, node: -1, far: far.into(), model, ..Question::default() };
        Err(Halt(ask::FIT))
    }

    /// How the animation fits piece `c` of object `i`: it takes what the node it hangs on has below it, and all of it on the root.
    fn piece_fit(&mut self, w: &World, i: usize, c: usize, model: u32) -> Result<Option<u64>, Halt> {
        let answer = self.answer();
        let Some(on) = usize::try_from(w.obj_attach_part(c)).ok().filter(|&p| p < w.part_count && w.part_model(p) == w.obj_model(i)) else { return Ok(None) };
        let node = w.part_node(on);
        let own = self.job.own;
        let Some((fit, _)) = self.tracks.both(own) else { return Ok(None) };
        let under = match usize::try_from(node).ok().and_then(|n| fit.drives.get(n)) {
            _ if node == 0 => -1,
            Some(&a) if a >= 0 => a,
            _ => return Ok(None),
        };
        let anim = fit.anim;
        if let Some(theirs) = answer {
            if theirs == 0 {
                self.tracks.nothing(model, anim, under);
            }
            return Ok(self.usable(theirs));
        }
        if let Some(theirs) = self.tracks.find(model, anim, under) {
            return Ok(self.usable(theirs));
        }
        self.head.question = Question { obj: c as i32, node: under, model, ..Question::default() };
        Err(Halt(ask::PIECE))
    }

    /// Poses the parts of [`Job::tree`] that are left.
    fn tree<M: Maths>(&mut self, w: &World) -> Result<(), Halt> {
        let request = self.head.request;
        let mut morphed = self.answer();
        let mut tree = self.job.tree;
        let head = &mut *self.head;
        let Some((fit, anim)) = self.tracks.both(tree.fit) else { return Ok(()) };
        while tree.at < tree.end {
            let p = tree.at;
            // whether it is drawn is not asked: what hangs on a part that is not has a place all the same. A part that was drawn into another is
            // none any more, and one of another model has its own fit.
            if w.part_merged(p) != 0 || w.part_model(p) != tree.model {
                tree.at += 1;
                continue;
            }
            let node = w.part_node(p);
            let Some(a) = usize::try_from(node).ok().and_then(|n| usize::try_from(*fit.drives.get(n)?).ok()) else {
                tree.at += 1;
                continue;
            };
            let of = anim.nodes[a];
            if of.morphs {
                if !(request.w > 0.0) {
                    tree.at += 1;
                    continue;
                }
                if morphed.is_none() {
                    head.question = Question { part: p as i32, node: a as i32, ..Question::default() };
                    self.job.tree = tree;
                    return Err(Halt(ask::MORPH));
                }
            }
            let mut on = On { w, head: &mut *head, keys: &mut anim.keys, fit: &*fit, request: &request, p, node, wrote: morphed.take().is_some_and(|m| m != 0), placed: false };
            for k in of.first as usize..(of.first + of.n) as usize {
                on.control::<M>(k);
            }
            let (wrote, placed) = (on.wrote, on.placed);
            head.controllers = head.controllers.wrapping_add(of.n as i32);
            tree.at += 1;
            if !wrote {
                continue;
            }
            head.posed += 1;
            tree.wrote = true;
            tree.placed |= placed;
            if placed && !tree.still {
                w.mark_part(p, dirty::ANIM);
            }
        }
        self.job.tree = tree;
        Ok(())
    }

    /// Has `of` give the mesh of the part it was asked for the shape it has now: which of them there are, when it is, and how much of it counts. Whether that
    /// changed anything is the answer to [`ask::MORPH`], unless it cannot be said yet.
    pub fn shape<E>(&mut self, w: &World, of: impl FnOnce(usize, &Shapes, f32, f32) -> Result<bool, E>) -> Result<(), E> {
        let (q, r) = (self.head.question, self.head.request);
        self.head.question.fit = 0;
        let Ok(p) = usize::try_from(q.part) else { return Ok(()) };
        if let Some(shapes) = self.tracks.anim(r.anim).and_then(|a| a.shapes(q.node)).filter(|_| p < w.part_count) {
            self.head.question.fit = of(p, shapes, r.t, r.w)?.into();
        }
        Ok(())
    }

    /// The place, turn and scale that node `node` of animation `anim` has at `t`, each where it drives one: 1, 2 and 4 say which.
    pub fn sample<M: Maths>(&mut self, anim: u64, node: i32, t: f32, scale: f32, curved: bool, to: (&mut V3, &mut Quat, &mut f32)) -> i32 {
        let Some(anim) = self.tracks.anim(anim) else { return 0 };
        let Some(&of) = usize::try_from(node).ok().and_then(|n| anim.nodes.get(n)) else { return 0 };
        let mut has = 0;
        for k in of.first as usize..(of.first + of.n) as usize {
            match anim.keys.tracks[k].kind {
                CTL_POSITION => {
                    *to.0 = anim.keys.vector(k, t, curved, &mut self.head.beziers).map(|c| c * scale);
                    has |= 1;
                }
                CTL_ORIENTATION => {
                    *to.1 = anim.keys.turn::<M>(k, t, curved);
                    has |= 2;
                }
                CTL_SCALE => {
                    *to.2 = anim.keys.number(k, t, &mut self.head.beziers);
                    has |= 4;
                }
                _ => {}
            }
        }
        has
    }
}

/// One part that is posed.
struct On<'a> {
    w: &'a World,
    head: &'a mut Head,
    keys: &'a mut sample::Keys,
    fit: &'a tracks::Fit,
    request: &'a Request,
    p: usize,
    node: i32,
    wrote: bool,
    placed: bool,
}

#[inline(always)]
fn blend3(was: V3, to: V3, w: f32) -> V3 {
    let of = |[x, y, z]: V3| Vec3F { x, y, z };
    let v = anim_blend_vec3(of(was), of(to), w);
    [v.x, v.y, v.z]
}

#[inline(always)]
fn blend4(was: Quat, to: Quat, w: f32) -> Quat {
    let of = |[x, y, z, w]: Quat| QuatXyzw { x, y, z, w };
    let q = anim_blend_quat(of(was), of(to), w);
    [q.x, q.y, q.z, q.w]
}

impl On<'_> {
    fn number(&mut self, k: usize) -> f32 {
        self.keys.number(k, self.request.t, &mut self.head.beziers)
    }

    fn vector(&mut self, k: usize, t: f32) -> V3 {
        self.keys.vector(k, t, self.request.curved != 0, &mut self.head.beziers)
    }

    /// Track `k` of the node. Place, turn and scale are the same on every part. Any other number names another thing by the kind of the part:
    /// 88 is how far a light reaches and how many particles an emitter throws, 100 how a mesh glows and how far a light stands off, 128 the
    /// alpha of a mesh and the pictures an emitter shows a second.
    #[inline(always)]
    fn control<M: Maths>(&mut self, k: usize) {
        let (w, p, weight) = (self.w, self.p, self.request.w);
        let kind = self.keys.tracks[k].kind;
        match kind {
            CTL_POSITION => {
                let to = self.vector(k, self.request.t).map(|c| c * self.request.scale);
                let was = w.part_pos(p);
                let now = blend3(was, to, weight);
                if now != was {
                    w.put_pos(p, now);
                    (self.wrote, self.placed) = (true, true);
                }
            }
            CTL_ORIENTATION => {
                let to = self.keys.turn::<M>(k, self.request.t, self.request.curved != 0);
                let was = w.part_rot(p);
                let now = blend4(was, to, weight);
                if now != was {
                    w.put_rot(p, now);
                    (self.wrote, self.placed) = (true, true);
                }
            }
            CTL_SCALE => {
                let to = self.number(k);
                let was = w.part_scale(p);
                let now = anim_blend_scalar(was, to, weight);
                if now != was {
                    w.put_scale(p, now);
                    (self.wrote, self.placed) = (true, true);
                }
            }
            _ => match w.part_kind(p) {
                PART_KIND_LIGHT => self.light(k, kind),
                PART_KIND_MESH | PART_KIND_SKIN | PART_KIND_DANGLY | PART_KIND_ANIM_MESH | PART_KIND_AABB | PART_KIND_MERGED => match kind {
                    CTL_ALPHA => {
                        let to = self.number(k);
                        let was = w.part_alpha(p);
                        let now = anim_blend_scalar(was, to, weight);
                        if now != was {
                            w.put_alpha(p, now);
                            w.mark_part(p, dirty::MATERIAL);
                            self.wrote = true;
                        }
                    }
                    CTL_SELF_ILLUM => {
                        let to = self.vector(k, self.request.t);
                        let was = w.part_self_illum(p);
                        let now = blend3(was, to, weight);
                        if now != was {
                            w.put_self_illum(p, now);
                            w.mark_part(p, dirty::MATERIAL);
                            self.wrote = true;
                        }
                    }
                    _ => self.channel::<M>(k, kind),
                },
                _ => self.channel::<M>(k, kind),
            },
        }
    }

    #[cold]
    #[inline(never)]
    fn light(&mut self, k: usize, kind: i32) {
        let (w, p, weight) = (self.w, self.p, self.request.w);
        let varies = self.keys.tracks[k].varies != 0;
        let was_flags = w.part_lit_anim(p);
        let own = match kind {
            CTL_LIGHT_COLOR => lit::COLOUR,
            CTL_LIGHT_RADIUS => lit::RADIUS,
            CTL_LIGHT_MUL => lit::MUL,
            _ => {
                self.head.unlit += 1;
                return;
            }
        };
        let flags = was_flags | own | if varies { lit::KEYED } else { 0 };
        let had = was_flags & own != 0;
        let moved = if own == lit::COLOUR {
            let was = if had { w.part_lit_colour(p) } else { self.fit.rest(self.node).colour };
            // the curve through equal keys misses them by a rounding step
            let to = self.vector(k, if varies { self.request.t } else { 0.0 });
            let now = blend3(was, to, weight);
            if flags == was_flags && now == was {
                return;
            }
            w.put_lit_colour(p, now);
            now != was
        } else {
            let radius = own == lit::RADIUS;
            let rest = self.fit.rest(self.node);
            let was = match (had, radius) {
                (true, true) => w.part_lit_radius(p),
                (true, false) => w.part_lit_mul(p),
                (false, true) => rest.radius,
                (false, false) => rest.mul,
            };
            let to = self.number(k);
            let now = anim_blend_scalar(was, to, weight);
            if flags == was_flags && now == was {
                return;
            }
            if radius { w.put_lit_radius(p, now) } else { w.put_lit_mul(p, now) }
            now != was
        };
        w.put_lit_anim(p, flags);
        if moved || (flags ^ was_flags) & lit::KEYED != 0 {
            w.mark_part(p, dirty::MATERIAL);
            self.head.lit += 1;
        }
        self.wrote = true;
    }

    /// A track that no column of the parts has a place for: a number of an emitter.
    #[cold]
    #[inline(never)]
    fn channel<M: Maths>(&mut self, k: usize, kind: i32) {
        if self.request.driven == 0 {
            self.head.untaken += 1;
            return;
        }
        let value = match self.keys.tracks[k].columns {
            1 => [self.number(k), 0.0, 0.0, 0.0],
            3 => {
                let [x, y, z] = self.vector(k, self.request.t);
                [x, y, z, 0.0]
            }
            4 => self.keys.turn::<M>(k, self.request.t, self.request.curved != 0),
            _ => return,
        };
        // SAFETY: whoever made the `World` says that nobody else has the table now.
        let emitters = unsafe { &mut *self.w.emitters };
        let part = self.p as i32;
        let mut did = emitters.write(part, kind, value, self.request.w);
        if did == wrote::WANTS_BLOCK {
            let rest = self.fit.rest(self.node);
            emitters.open(part, &rest.block, rest.burst != 0);
            did = emitters.write(part, kind, value, self.request.w);
        }
        if did == wrote::DONE && self.w.part_lives(self.p) {
            self.w.mark_part(self.p, dirty::MATERIAL);
        }
    }
}

/// The ids of all that moved, for checks.
impl Posing {
    pub fn moved(&self) -> Vec<i32> {
        self.moved[..self.head.moved_n as usize].to_vec()
    }
}
