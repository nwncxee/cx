//! The route of a pass: which of the draw order's slots it draws, in which order, and what each is drawn as. A slot out of view is
//! left as it stands; one that dissolves, fades or blends goes to the end of its class or to the blended, whose order is by distance.
//!
//! A pass that keeps its still parts is routed twice: once whole, when its caller takes down what stands still, and from then on for
//! the parts that do not. Both write the same runs, so what was taken down fits between them.
//!
//! The game thread makes every call, and no worker is about.

use alloc::vec::Vec;
use core::slice::from_raw_parts as slice;
use core::sync::atomic::Ordering::Relaxed;

use super::box_grid::{Bounds, BoxGrid, Plane};
use super::db_table::INDEX_MASK;
use super::draw_recipe::MAX_RECIPES;
use super::order::{CONTENT, Order, has_box};
use super::seats::{Gate, OBJ_STATIC, SeatView};
use super::stage::{Columns, Record, Scene as Db};
use crate::alloy::renderer_batches::{
    blend_comp, blend_rank_of, blend_tie_of, comp_dis, comp_pos, cooling_static_step, float_to_desc_key, oc_bucket, oit_grouped,
    oit_state_rank_of, sits_oit_out, sort_u64_keys,
};
use crate::alloy::renderer_scene::{FRUSTUM_CULL_SLACK, NEVER_CULL, ROUTE_SLACK_UNITS};

mod visible;
pub use visible::{Audit, Books, Visible};

const OPAQUE: usize = 0;
const CUTOUT: usize = 1;
const BLENDED: usize = 2;
const WATER: usize = 3;
const ADDITIVE: usize = 4;
/// Runs of the opaque and the cut-out: each whole and dissolving, then the cut-outs drawn to coverage.
pub const SOLID: usize = 5;
/// Those, and the blended that stand still.
pub const RUNS: usize = SOLID + 1;
/// Still parts named to be routed again in each pass. Past it a pass walks its visible set.
pub const WAITING: usize = 2048;
/// Still parts that dissolve and are not taken down for it, before every one is.
const DISSOLVING: usize = 1024;
/// Movers, with those that wait, up to which none is asked whether it is in view: the GPU's cull does.
const UNASKED: usize = 2048;
const NEVER: i32 = i32::MAX;
const FLAG_CREATURE: u16 = 1;
const FLAG_SKY: u16 = 1 << 7;

/// What a pass is, in [`Pass::flags`].
pub mod flags {
    /// It has a frustum. Without one every slot is in view.
    pub const PERSPECTIVE: u32 = 1 << 0;
    /// Every slot is asked everything, to audit what is kept.
    pub const POLL: u32 = 1 << 1;
    /// It may walk a visible set, not every slot.
    pub const LISTED: u32 = 1 << 2;
    /// The visible set is brought up to date first.
    pub const PREPARE: u32 = 1 << 3;
    /// A texture retired under a slot nobody has looked at since.
    pub const STALE: u32 = 1 << 4;
    /// Blended parts are resolved without an order of their own.
    pub const FREE: u32 = 1 << 5;
    /// ... and an object that fades as a whole is resolved once.
    pub const DEDUPES: u32 = 1 << 6;
    /// The unlit sample by handle, as the lit do.
    pub const BY_HANDLE: u32 = 1 << 7;
    pub const GPU_CULL: u32 = 1 << 8;
    pub const ANY_WET: u32 = 1 << 9;
    pub const ANY_BOBS: u32 = 1 << 10;
    /// Somebody unseen is a silhouette that gives off light.
    pub const UNSEEN_GLOWS: u32 = 1 << 11;
    /// What the still parts did since the last taking down is known: one that moved in that time waits longer.
    pub const TRACKED: u32 = 1 << 12;
    /// What stands still is taken down for this pass, for the cache of its kept slots.
    pub const TAKE: u32 = 1 << 13;
    /// ... of the whole area, wherever the camera looks.
    pub const AREA: u32 = 1 << 14;
    /// What stands still was taken down: only the rest is routed.
    pub const KEPT: u32 = 1 << 15;
    /// The rest is the movers and those that wait, by name.
    pub const NAMED: u32 = 1 << 16;
    /// Blended parts were taken down too, and the rest of those is by name.
    pub const KEPT_BLENDED: u32 = 1 << 17;
    pub const NAMED_BLENDED: u32 = 1 << 18;
}

/// What a content pair's shaders make of a part, a byte to a feature.
pub mod traits {
    /// It does not dissolve before the camera.
    pub const WHOLE: u8 = 1;
    /// Its own body makes the alpha, so it sits out of the order-free resolve.
    pub const ALPHA: u8 = 2;
}

/// A slot that was taken down and moved after all is kept out for a while, or for the rest of the area. A row for each slot.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Cooling {
    pub enroll: *mut i32,
    pub strikes: *mut u8,
    /// The frame it is let in again.
    pub until: *mut i32,
}

/// What C# has for a pass. A column has a row for each slot or object there can be.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Pass {
    /// What is routed, by rank: the slot, the class it is drawn in, its alpha, whether it dissolves. Room for every slot.
    pub slot: *mut i32,
    pub cls: *mut u8,
    pub alpha: *mut f32,
    pub dissolves: *mut u8,
    pub columns: *const Columns,
    /// Who is drawn there, 0 for nobody.
    pub held: *const isize,
    pub lit: *const u8,
    /// Below 0 for one that is not posed.
    pub bone: *const i32,
    /// A cut-out that is drawn to coverage.
    pub coverage: *const u8,
    pub sphere: *const [f32; 4],
    pub record: *const Record,
    pub wet: *const u32,
    pub bobs: *const u8,
    /// A byte of [`traits`] for each feature the shaders have.
    pub traits: *const u8,
    /// A bit for each slot whose water the fluid draws, null for none.
    pub falls: *const u64,
    /// A bit for each slot that is taken down.
    pub kept: *const u64,
    /// The still ones that wait, as they stand in the order: solid, and blended.
    pub waiting: *const i32,
    pub waiting_blended: *const i32,
    pub cooling: Cooling,
    /// The scene database's mark clocks when something was last taken down.
    pub part_clock: i64,
    pub object_clock: i64,
    pub flags: u32,
    pub scene: u32,
    pub frame: i32,
    pub epoch: i32,
    /// Moves whenever a tenancy does.
    pub enroll: i32,
    /// The frame that last had dangly parts.
    pub dangly_frame: i32,
    pub features: i32,
    /// Words of `falls`.
    pub fall_words: i32,
    pub waiting_count: i32,
    pub waiting_blended_count: i32,
    /// Solid slots that were taken down, for the audit's mean.
    pub kept_count: i32,
    pub unseen_opacity: f32,
    pub eye: [f32; 3],
    pub planes: [Plane; 6],
}

/// What a pass came to. The lists are there until the next call.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Routed {
    pub count: i32,
    /// Where the solid that were not taken down end, and where the decals do that open the blended.
    pub solid: i32,
    pub decals: i32,
    /// Where each run starts and ends, of what is to be taken down and of the rest.
    pub still_from: [i32; RUNS],
    pub still_to: [i32; RUNS],
    pub from: [i32; SOLID],
    pub to: [i32; SOLID],
    /// Still slots that wait, as many as [`WAITING`]; the count is one more when there were more.
    pub waiting: *const i32,
    pub waiting_blended: *const i32,
    pub waiting_count: i32,
    pub waiting_blended_count: i32,
    /// Slots that cast and do not any more.
    pub uncast: *const i32,
    /// Content features somebody asked for, to be built.
    pub asked: *const i32,
    pub uncast_count: i32,
    pub asked_count: i32,
    pub in_view: i32,
    pub out: i32,
    /// Let in for a retired texture, wherever they are.
    pub stale: i32,
    pub foreign: i32,
    pub level: i32,
    pub unexplored: i32,
    /// Drawn blended for their alpha, and those of them that are to be taken down.
    pub fading: i32,
    pub fading_still: i32,
    /// Asked whether they dissolve, and refused for their shader or for being unlit.
    pub keyhole: i32,
    pub whole: i32,
    pub unlit: i32,
    /// The visible set was built.
    pub built: u8,
    pub audit: Audit,
}

/// A part's material, of which its place among parts at the same distance is read.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Material {
    pub colours: [[f32; 3]; 3],
    pub shininess: f32,
    /// `transparencyhint` of its model.
    pub hint: i32,
    pub rest: [u32; 4],
}

/// The scene database as the route reads it.
#[derive(Clone, Copy)]
pub struct Scene {
    pub db: Db,
    pub part_dissolve: *const f32,
    /// The slot a part sits in, below 0 for none.
    pub part_slot: *const i32,
    pub part_material: *const Material,
    pub obj_world: *const [f32; 16],
}

/// A blended part on its way.
#[derive(Clone, Copy)]
struct Blend {
    slot: i32,
    alpha: f32,
    /// How far from the eye, or below 0 for one that needs no such order.
    far: f32,
    tie: u32,
}

/// Lists that are filled anew in every pass, and keep their room.
#[derive(Default)]
struct Rooms {
    /// Slots of the solid runs, the top bit for one that dissolves.
    still: [Vec<u32>; SOLID],
    rest: [Vec<u32>; SOLID],
    still_blended: Vec<(u32, f32)>,
    blend: Vec<Blend>,
    blend_free: Vec<Blend>,
    far: Vec<(u64, u32)>,
    keys: Vec<u64>,
    work: Vec<u64>,
    waiting: Vec<i32>,
    waiting_blended: Vec<i32>,
    uncast: Vec<i32>,
    asked: Vec<i32>,
}

const DISSOLVES: u32 = 1 << 31;

/// One of a scene's slots that the pass may draw.
#[derive(Clone, Copy)]
struct Part {
    slot: usize,
    part: usize,
    object: usize,
    flags: u16,
}

/// How a slot was refused.
enum Not {
    /// Nobody is there, or it is out of view.
    Asked,
    /// Its object is gone or of another scene, or it is of another level. Still, by its object.
    There(bool),
}

pub struct Route {
    visible: Visible,
    rooms: Rooms,
    seats: SeatView,
    pub(super) scene: Scene,
    slots: usize,
}

// SAFETY: it owns its lists, and what it points to is the seats' and the scene's, which the game thread alone writes.
unsafe impl Send for Route {}

/// A pass under way.
struct Walk<'a> {
    p: &'a Pass,
    c: &'a Columns,
    s: &'a Scene,
    seats: &'a SeatView,
    order: &'a Order,
    to: &'a mut Rooms,
    n: Routed,
    /// No slot is asked whether it is in view.
    open: bool,
    slots: usize,
}

impl Route {
    /// # Safety
    /// What `seats` and `scene` point to is there for as long as the route, and nobody writes it during a call.
    pub unsafe fn over(seats: SeatView, scene: Scene) -> Self {
        let slots = usize::try_from(seats.slots).unwrap_or(0);
        Self { visible: Visible::new(slots), rooms: Rooms::default(), seats, scene, slots }
    }

    pub fn visible(&self) -> &Visible {
        &self.visible
    }

    /// The visible set is built anew before it is walked again.
    pub fn forget(&mut self) {
        self.visible.forget();
    }

    /// Brings the visible set up to date alone, for a caller that has to know first whether it moved. True when it was built.
    ///
    /// # Safety
    /// As [`Self::pass`].
    pub unsafe fn prepare(&mut self, p: &Pass, order: &Order, grid: &mut BoxGrid) -> bool {
        // SAFETY: as said.
        unsafe { self.visible.prepare(p, order, grid, &self.seats) }
    }

    /// Routes a pass over the slots of `order`.
    ///
    /// # Safety
    /// `p`'s columns have a row for each slot and object there can be, its lists as many as it says, and each written list a row for
    /// every slot; `order` is of the seats and the scene this was made over.
    pub unsafe fn pass(&mut self, p: &Pass, order: &Order, grid: &mut BoxGrid) -> Routed {
        // SAFETY: as said, for all of it.
        unsafe {
            let built = p.has(flags::PREPARE) && self.visible.prepare(p, order, grid, &self.seats);
            self.rooms.clear();
            let mut w = Walk {
                p,
                c: &*p.columns,
                s: &self.scene,
                seats: &self.seats,
                order,
                to: &mut self.rooms,
                n: Routed { built: built.into(), ..Routed::nothing() },
                open: p.has(flags::POLL) || !p.has(flags::PERSPECTIVE),
                slots: self.slots,
            };
            let named = p.has(flags::KEPT | flags::AREA | flags::NAMED);
            let mut blended = false;
            if named {
                blended = w.named();
            } else if p.has(flags::TAKE | flags::AREA) {
                w.area();
                blended = p.has(flags::FREE);
            } else {
                w.solid(&self.visible);
                if p.has(flags::TAKE | flags::FREE) {
                    w.blended_to_take(&self.visible);
                    blended = true;
                }
            }
            let n = w.lay_solid();
            if !p.has(flags::AREA) || !(p.has(flags::TAKE) || p.has(flags::KEPT)) {
                w.n.audit = self.visible.audit(p, order, &self.seats, n as i32 + if p.has(flags::KEPT) { p.kept_count } else { 0 });
            }
            let n = w.lay_still_blended(n);
            if !blended {
                w.blended(&self.visible);
            }
            let n = w.lay_blended(n);
            let n = w.tail(&self.visible, WATER, n);
            w.n.count = w.tail(&self.visible, ADDITIVE, n) as i32;
            let mut n = w.n;
            let r = &self.rooms;
            (n.waiting, n.waiting_blended) = (r.waiting.as_ptr(), r.waiting_blended.as_ptr());
            (n.uncast, n.uncast_count) = (r.uncast.as_ptr(), r.uncast.len() as i32);
            (n.asked, n.asked_count) = (r.asked.as_ptr(), r.asked.len() as i32);
            n
        }
    }
}

impl Rooms {
    fn clear(&mut self) {
        self.still.iter_mut().chain(&mut self.rest).for_each(Vec::clear);
        self.still_blended.clear();
        self.blend.clear();
        self.blend_free.clear();
        self.waiting.clear();
        self.waiting_blended.clear();
        self.uncast.clear();
        self.asked.clear();
    }
}

impl Routed {
    pub fn nothing() -> Self {
        // SAFETY: numbers and pointers, for which all zeros is none.
        unsafe { core::mem::zeroed() }
    }
}

impl Pass {
    /// Whether it is all of `what`.
    #[inline]
    pub(super) fn has(&self, what: u32) -> bool {
        self.flags & what == what
    }
}

/// How far `at` is inside `p`; no number is on neither side.
#[inline]
fn inside(p: &Plane, at: &[f32; 3]) -> f32 {
    p.normal[0] * at[0] + p.normal[1] * at[1] + p.normal[2] * at[2] + p.offset
}

/// Is a sphere in the frustum of `planes`, with the route's slack and `extra`? One of no place is not.
#[inline]
pub(super) fn sphere_in_view(planes: &[Plane; 6], s: &[f32; 4], extra: f32) -> bool {
    if s[3] >= NEVER_CULL {
        return true;
    }
    let r = s[3] * FRUSTUM_CULL_SLACK + ROUTE_SLACK_UNITS + extra;
    let at = [s[0], s[1], s[2]];
    planes.iter().all(|p| inside(p, &at) >= -r)
}

/// Does the box say where all of the part is? Not one nobody filled, and not of a part that leaves it.
#[inline]
pub(super) fn binds(b: &Bounds, sphere: &[f32; 4]) -> bool {
    has_box(b) && sphere[3] < NEVER_CULL
}

#[inline]
fn bit(words: *const u64, i: usize) -> bool {
    // SAFETY: the callers have compared the slot with how many words there are.
    unsafe { words.add(i / 64).read() >> (i % 64) & 1 != 0 }
}

impl<'a> Walk<'a> {
    /// Does the pass touch slot `i` at all? Not one that is out of view and whose record stands.
    ///
    /// # Safety
    /// A slot of the tables; so for all here.
    #[inline]
    unsafe fn wanted(&mut self, i: usize) -> bool {
        if self.open {
            return true;
        }
        // SAFETY: as said.
        unsafe {
            let g: &Gate = &*self.seats.gate.add(i);
            if g.rec_gen.load(Relaxed) != self.p.epoch || g.rec_enroll.load(Relaxed) != g.enroll.load(Relaxed) {
                return true;
            }
            if g.tex_stale.load(Relaxed) != 0 {
                self.n.stale += 1;
                return true;
            }
            let seen = sphere_in_view(&self.p.planes, &*self.p.sphere.add(i), 0.0);
            if seen { self.n.in_view += 1 } else { self.n.out += 1 }
            seen
        }
    }

    /// The part in slot `i`, when the scene has it at the level it is shown at.
    #[inline]
    unsafe fn part(&mut self, i: usize) -> Result<Part, Not> {
        // SAFETY: as [`Self::wanted`]; a part is compared with how many there are, and an object the table calls valid is one of its rows.
        unsafe {
            let db = &self.s.db;
            let Some(part) = usize::try_from((*self.seats.part.add(i)).load(Relaxed)).ok().filter(|&p| p < db.part_count) else {
                return Err(Not::Asked);
            };
            let id = db.part_obj.add(part).read();
            let object = (id & INDEX_MASK) as usize;
            if !(*db.objects).valid(id) {
                self.n.foreign += 1;
                self.uncast(i);
                return Err(Not::There(false));
            }
            let flags = db.obj_flags.add(object).read();
            let still = flags & OBJ_STATIC != 0;
            if db.obj_scene.add(object).read() != self.p.scene {
                self.n.foreign += 1;
                self.uncast(i);
                return Err(Not::There(still));
            }
            let tree = db.part_lod_tree.add(part).read();
            if tree != 0 && i32::from(tree) != i32::from(db.obj_lod_shown.add(object).read()) + 1 {
                self.n.level += 1;
                self.uncast(i);
                return Err(Not::There(still));
            }
            Ok(Part { slot: i, part, object, flags })
        }
    }

    unsafe fn uncast(&mut self, i: usize) {
        // SAFETY: as [`Self::wanted`].
        if unsafe { self.c.cast_ok.add(i).read() } != 0 {
            self.to.uncast.push(i as i32);
        }
    }

    /// The part in slot `i`, when the pass draws it by what the scene says of it.
    #[inline]
    unsafe fn live(&mut self, i: usize, unasked: bool) -> Option<Part> {
        // SAFETY: as [`Self::wanted`].
        unsafe {
            if self.p.held.add(i).read() == 0 || !unasked && !self.wanted(i) {
                return None;
            }
            self.part(i).ok()
        }
    }

    /// Does the fluid draw what falls in slot `i`?
    #[inline]
    fn falls(&self, i: usize) -> bool {
        !self.p.falls.is_null() && i / 64 < self.p.fall_words as usize && bit(self.p.falls, i)
    }

    #[inline]
    unsafe fn lit(&self, i: usize) -> bool {
        // SAFETY: as [`Self::wanted`].
        unsafe { self.p.lit.add(i).read() != 0 }
    }

    #[inline]
    unsafe fn feature(&self, i: usize) -> i32 {
        // SAFETY: as [`Self::wanted`].
        unsafe { (*self.c.feat.add(i))[0] as i32 }
    }

    fn has_trait(&self, feature: i32, what: u8) -> bool {
        // SAFETY: a feature `traits` has a byte for.
        (0..self.p.features).contains(&feature) && unsafe { self.p.traits.add(feature as usize).read() } & what != 0
    }

    /// The object's own alpha: the game's, or that of the silhouette it is part of.
    unsafe fn object_alpha(&self, part: &Part) -> f32 {
        // SAFETY: as [`Self::wanted`], of a part the scene has.
        unsafe {
            let db = &self.s.db;
            let alpha = (*db.obj_tint.add(part.object))[3];
            db.object_alpha(part.object, alpha, self.lit(part.slot), self.p.unseen_opacity, self.p.has(flags::UNSEEN_GLOWS))
        }
    }

    /// All of what a part is seen through by.
    unsafe fn alpha(&self, part: &Part) -> f32 {
        // SAFETY: as above.
        unsafe { self.s.db.part_alpha.add(part.part).read() * self.s.db.part_fade.add(part.part).read() * self.object_alpha(part) }
    }

    /// Does the part dissolve before the camera?
    #[inline]
    unsafe fn dissolves(&mut self, i: usize, part: usize) -> bool {
        // SAFETY: as above.
        unsafe {
            if self.has_trait(self.feature(i), traits::WHOLE) {
                self.n.whole += 1;
                return false;
            }
            if !self.lit(i) {
                self.n.unlit += 1;
                return false;
            }
            self.n.keyhole += 1;
            self.s.part_dissolve.add(part).read() < 1.0
        }
    }

    /// Is slot `i` left out of the order-free resolve, for a blend mode it does not know or a content pair that makes its own alpha?
    unsafe fn sits_out(&mut self, i: usize) -> bool {
        // SAFETY: as [`Self::wanted`].
        unsafe {
            let feature = self.feature(i);
            let content = self.lit(i) && (CONTENT..self.p.features).contains(&feature);
            // a pair is built once somebody asks for it
            if content && !self.to.asked.contains(&feature) {
                self.to.asked.push(feature);
            }
            sits_oit_out(content && self.has_trait(feature, traits::ALPHA), i32::from(self.c.src.add(i).read()), i32::from(self.c.dst.add(i).read()))
        }
    }

    /// How far from the eye a blended part is ordered at: by whom its object rides, or by its own middle where that one is gone.
    unsafe fn far(&self, part: &Part) -> f32 {
        // SAFETY: as [`Self::object_alpha`].
        unsafe {
            let db = &self.s.db;
            let id = db.obj_root.add(part.object).read();
            let at = if (*db.objects).valid(id) {
                let m = &*self.s.obj_world.add((id & INDEX_MASK) as usize);
                [m[12], m[13], m[14]]
            } else {
                let m = &*db.part_world.add(part.part);
                let (x, y, z) =
                    (self.c.centre_x.add(part.slot).read(), self.c.centre_y.add(part.slot).read(), self.c.centre_z.add(part.slot).read());
                [0, 1, 2].map(|k| x * m[k] + y * m[4 + k] + z * m[8 + k] + m[12 + k])
            };
            let d = [at[0] - self.p.eye[0], at[1] - self.p.eye[1], at[2] - self.p.eye[2]];
            d[0] * d[0] + d[1] * d[1] + d[2] * d[2]
        }
    }

    unsafe fn blend(&mut self, part: &Part, alpha: f32) {
        // SAFETY: as [`Self::object_alpha`].
        unsafe {
            let ordered = !self.p.has(flags::FREE) || self.c.decal.add(part.slot).read() != 0 || self.sits_out(part.slot);
            let far = if ordered { self.far(part) } else { -1.0 };
            let tie = blend_tie_of((*self.s.part_material.add(part.part)).hint, part.part as i32);
            let one = Blend { slot: part.slot as i32, alpha, far, tie };
            // without an order nobody's place matters but by state
            if self.p.has(flags::FREE) && far.is_sign_negative() { self.to.blend_free.push(one) } else { self.to.blend.push(one) }
        }
    }

    /// Routes a solid part into its run, or to the blended where something is seen through it. With `take`, one that stands still
    /// goes to those that are taken down.
    #[inline]
    unsafe fn solid_part(&mut self, part: &Part, cls: usize, take: bool) {
        // SAFETY: as [`Self::object_alpha`].
        unsafe {
            let i = part.slot;
            // while a tile or a door fades, its solid parts are drawn blended, as the engine does
            let fade = self.s.db.part_fade.add(part.part).read();
            if fade <= 0.0 {
                self.n.unexplored += 1;
                self.c.fading.add(i).write(1);
                return;
            }
            self.c.fading.add(i).write((fade < 1.0).into());
            let own = self.object_alpha(part);
            if own <= 0.0 {
                return;
            }
            let alpha = self.s.db.part_alpha.add(part.part).read() * fade * own;
            let dissolves = alpha >= 1.0 && self.dissolves(i, part.part);
            if alpha < 1.0 {
                self.n.fading += 1;
                self.blend(part, alpha);
                return;
            }
            let still = take && self.stands_still(part, fade, own);
            self.file(i, cls, dissolves, still);
        }
    }

    #[inline]
    unsafe fn file(&mut self, i: usize, cls: usize, dissolves: bool, still: bool) {
        // SAFETY: as [`Self::wanted`].
        let run = oc_bucket(cls as u8, dissolves, cls == CUTOUT && unsafe { self.p.coverage.add(i).read() } != 0);
        let to = if still { &mut self.to.still } else { &mut self.to.rest };
        to[run].push(i as u32 | if dissolves { DISSOLVES } else { 0 });
    }

    /// Will the part draw the same in the next pass, as far as anybody can tell?
    unsafe fn stands_still(&mut self, part: &Part, fade: f32, own: f32) -> bool {
        // SAFETY: as [`Self::object_alpha`].
        unsafe {
            let (i, p, c) = (part.slot, self.p, self.c);
            if part.flags & OBJ_STATIC == 0
                || part.flags & (FLAG_SKY | FLAG_CREATURE) != 0
                || p.bone.add(i).read() >= 0
                || fade != 1.0
                || !(own >= 1.0)
                || p.dangly_frame == p.frame && c.dangly_at.add(i).read() == p.frame
                || c.moved_at.add(i).read() == p.frame && c.moves.add(i).read() != 0
                || self.cools(part)
            {
                return false;
            }
            let root = self.s.db.root(part.object);
            !(p.has(flags::ANY_WET) && p.wet.add(root).read() != 0)
                && !(p.has(flags::ANY_BOBS) && p.bobs.add(root).read() != 0)
                && (*p.record.add(i)).ext[2][1] as i32 >> 4 == 0
        }
    }

    /// Was the part taken down before and moved, not long ago?
    unsafe fn cools(&mut self, part: &Part) -> bool {
        // SAFETY: as [`Self::object_alpha`].
        unsafe {
            let (i, p) = (part.slot, self.p);
            let k = &p.cooling;
            let enroll = (*self.seats.gate.add(i)).enroll.load(Relaxed);
            let (was, until) = (k.enroll.add(i).read(), k.until.add(i).read());
            if was == enroll && until == 0 {
                return false;
            }
            if was == enroll && (until == NEVER || until > p.frame) {
                return true;
            }
            let db = &self.s.db;
            let moved = was == enroll
                && p.has(flags::TRACKED)
                && ((*db.parts).marked_at(part.part) > p.part_clock || (*db.objects).marked_at(part.object) > p.object_clock);
            let now = cooling_static_step(was, until, k.strikes.add(i).read(), enroll, p.frame, moved);
            k.enroll.add(i).write(now.enroll);
            k.until.add(i).write(now.until);
            k.strikes.add(i).write(now.strikes);
            now.cooling != 0
        }
    }

    /// The slots a pass walks of a class.
    fn list<'v>(&self, v: &'v Visible, cls: usize) -> &'v [i32]
    where
        'a: 'v,
    {
        if v.is_whole() { self.order.class(cls) } else { v.class(cls) }
    }

    /// The solid classes of what the pass walks, but for what was taken down.
    unsafe fn solid(&mut self, v: &Visible) {
        let (kept, take) = (self.p.has(flags::KEPT), self.p.has(flags::TAKE));
        for cls in [OPAQUE, CUTOUT] {
            // SAFETY: the slots of the order and of the visible set are the tables'.
            unsafe {
                for &slot in self.list(v, cls) {
                    let i = slot as usize;
                    if kept && bit(self.p.kept, i) {
                        continue;
                    }
                    let Some(part) = self.live(i, false) else { continue };
                    if !kept && self.falls(i) {
                        continue;
                    }
                    self.solid_part(&part, cls, take);
                }
            }
        }
    }

    /// The blended of what the pass walks, but for what was taken down.
    unsafe fn blended(&mut self, v: &Visible) {
        let kept = self.p.has(flags::KEPT | flags::KEPT_BLENDED);
        // SAFETY: as [`Self::solid`].
        unsafe {
            for &slot in self.tail_list(v, BLENDED) {
                let i = slot as usize;
                if kept && bit(self.p.kept, i) || self.falls(i) {
                    continue;
                }
                if let Some(part) = self.live(i, false) {
                    let alpha = self.alpha(&part);
                    self.blend(&part, alpha);
                }
            }
        }
    }

    /// The same, with those that stand still set aside to be taken down.
    unsafe fn blended_to_take(&mut self, v: &Visible) {
        // SAFETY: as [`Self::solid`].
        unsafe {
            for &slot in self.list(v, BLENDED) {
                let i = slot as usize;
                let Some(part) = self.live(i, false) else { continue };
                if self.falls(i) {
                    continue;
                }
                let (fade, own) = (self.s.db.part_fade.add(part.part).read(), self.object_alpha(&part));
                let alpha = self.s.db.part_alpha.add(part.part).read() * fade * own;
                if self.blend_stands_still(&part, fade, own) {
                    let dissolves = self.dissolves(i, part.part);
                    self.keep_blended(i, alpha, dissolves);
                } else {
                    self.blend(&part, alpha);
                }
            }
        }
    }

    unsafe fn blend_stands_still(&mut self, part: &Part, fade: f32, own: f32) -> bool {
        // SAFETY: as [`Self::object_alpha`].
        unsafe {
            self.c.decal.add(part.slot).read() == 0
                && !self.sits_out(part.slot)
                && self.s.db.part_alpha.add(part.part).read() > 0.0
                && self.stands_still(part, fade, own)
        }
    }

    fn keep_blended(&mut self, i: usize, alpha: f32, dissolves: bool) {
        self.to.still_blended.push((i as u32 | if dissolves { DISSOLVES } else { 0 }, alpha));
    }

    fn wait(&mut self, i: usize) {
        if self.n.waiting_count <= WAITING as i32 {
            if self.n.waiting_count < WAITING as i32 {
                self.to.waiting.push(i as i32);
            }
            self.n.waiting_count += 1;
        }
    }

    fn wait_blended(&mut self, i: usize) {
        if self.n.waiting_blended_count <= WAITING as i32 {
            if self.n.waiting_blended_count < WAITING as i32 {
                self.to.waiting_blended.push(i as i32);
            }
            self.n.waiting_blended_count += 1;
        }
    }

    /// Every slot of the area: those that stand still to be taken down wherever they are, the rest as the camera has it.
    unsafe fn area(&mut self) {
        let movers = self.order.books().moving as usize;
        let unasked = self.p.has(flags::GPU_CULL) && movers <= UNASKED;
        let order = self.order;
        // SAFETY: as [`Self::solid`].
        unsafe {
            for cls in [OPAQUE, CUTOUT] {
                for &slot in order.class(cls) {
                    self.area_solid(slot as usize, cls, unasked, movers);
                }
            }
            if self.p.has(flags::FREE) {
                for &slot in order.class(BLENDED) {
                    self.area_blended(slot as usize);
                }
            }
        }
    }

    #[inline]
    unsafe fn area_solid(&mut self, i: usize, cls: usize, unasked: bool, movers: usize) {
        // SAFETY: as [`Self::solid`].
        unsafe {
            if self.p.held.add(i).read() == 0 || self.falls(i) {
                return;
            }
            let part = match self.part(i) {
                Ok(part) => part,
                Err(Not::There(true)) => return self.wait(i),
                Err(_) => return,
            };
            let still = part.flags & OBJ_STATIC != 0;
            if !still || part.flags & FLAG_SKY != 0 {
                if still {
                    self.wait(i);
                }
                if unasked || self.wanted(i) {
                    self.solid_part(&part, cls, false);
                }
                return;
            }
            let fade = self.s.db.part_fade.add(part.part).read();
            if fade <= 0.0 {
                self.wait(i);
                self.n.unexplored += 1;
                self.c.fading.add(i).write(1);
                return;
            }
            self.c.fading.add(i).write((fade < 1.0).into());
            let own = self.object_alpha(&part);
            if own <= 0.0 {
                return self.wait(i);
            }
            let through = self.s.db.part_alpha.add(part.part).read();
            let alpha = through * fade * own;
            if alpha < 1.0 {
                let ordered = !self.p.has(flags::FREE) || self.c.decal.add(i).read() != 0 || self.sits_out(i);
                if !ordered && through > 0.0 && self.stands_still(&part, fade, own) {
                    let dissolves = self.dissolves(i, part.part);
                    if !dissolves || self.n.waiting_count >= DISSOLVING as i32 {
                        self.n.fading += 1;
                        self.n.fading_still += 1;
                        return self.keep_blended(i, alpha, dissolves);
                    }
                }
                self.wait(i);
                if self.wanted(i) {
                    self.n.fading += 1;
                    self.blend(&part, alpha);
                }
                return;
            }
            let dissolves = self.dissolves(i, part.part);
            if self.stands_still(&part, fade, own) && (!dissolves || self.n.waiting_count >= DISSOLVING as i32) {
                return self.file(i, cls, dissolves, true);
            }
            self.wait(i);
            if unasked && movers + self.n.waiting_count as usize <= UNASKED || self.wanted(i) {
                self.file(i, cls, dissolves, false);
            }
        }
    }

    unsafe fn area_blended(&mut self, i: usize) {
        // SAFETY: as [`Self::solid`].
        unsafe {
            if self.p.held.add(i).read() == 0 || self.falls(i) {
                return;
            }
            let part = match self.part(i) {
                Ok(part) => part,
                Err(Not::There(true)) => return self.wait_blended(i),
                Err(_) => return,
            };
            if part.flags & OBJ_STATIC != 0 && part.flags & FLAG_SKY == 0 {
                let (fade, own) = (self.s.db.part_fade.add(part.part).read(), self.object_alpha(&part));
                let alpha = self.s.db.part_alpha.add(part.part).read() * fade * own;
                if self.blend_stands_still(&part, fade, own) {
                    let dissolves = self.dissolves(i, part.part);
                    if !dissolves || self.n.waiting_blended_count >= DISSOLVING as i32 {
                        return self.keep_blended(i, alpha, dissolves);
                    }
                }
                self.wait_blended(i);
                if self.wanted(i) {
                    self.blend(&part, alpha);
                }
                return;
            }
            if part.flags & OBJ_STATIC != 0 {
                self.wait_blended(i);
            }
            if self.wanted(i) {
                let alpha = self.alpha(&part);
                self.blend(&part, alpha);
            }
        }
    }

    /// The movers and those that wait, each list as it stands in the order, merged by it. True when the blended were among them.
    unsafe fn named(&mut self) -> bool {
        let order = self.order;
        let b = order.books();
        let (movers, rank) = (order.moving(), order.rank());
        // SAFETY: the lists are as long as the pass says.
        let (waiting, blended) = unsafe {
            let of = |at: *const i32, n: i32| if n > 0 { slice(at, n as usize) } else { &[][..] };
            (of(self.p.waiting, self.p.waiting_count), of(self.p.waiting_blended, self.p.waiting_blended_count))
        };
        let unasked = self.p.has(flags::GPU_CULL) && movers.len() + waiting.len() <= UNASKED;
        let mut m = 0;
        let mut next = |from: &mut usize, others: &[i32], end: i32| -> Option<usize> {
            let at = |list: &[i32], k: usize| list.get(k).map_or(i32::MAX, |&s| rank.get(s as usize).copied().unwrap_or(i32::MAX));
            let (a, b) = (at(movers, m), at(others, *from));
            if a < end && a <= b {
                m += 1;
                return Some(movers[m - 1] as usize);
            }
            (b < end).then(|| {
                *from += 1;
                others[*from - 1] as usize
            })
        };
        // SAFETY: the slots of the order are the tables', and one that waits is compared with how many there are.
        unsafe {
            let mut w = 0;
            for cls in [OPAQUE, CUTOUT] {
                while let Some(i) = next(&mut w, waiting, b.to[cls]) {
                    if i < self.slots && let Some(part) = self.live(i, unasked) {
                        self.solid_part(&part, cls, false);
                    }
                }
            }
            if !self.p.has(flags::KEPT_BLENDED | flags::NAMED_BLENDED) {
                return false;
            }
            let mut w = 0;
            while let Some(i) = next(&mut w, blended, b.to[BLENDED]) {
                if i < self.slots && let Some(part) = self.live(i, false) {
                    let alpha = self.alpha(&part);
                    self.blend(&part, alpha);
                }
            }
        }
        true
    }

    /// Writes what is drawn at rank `n`, and answers the next. There is a rank for each slot, and no more for a list from C# that
    /// names one twice.
    #[inline]
    unsafe fn put(&self, n: usize, slot: u32, cls: usize, alpha: f32) -> usize {
        let p = self.p;
        if n >= self.slots {
            return n;
        }
        // SAFETY: the lists have a row for each slot.
        unsafe {
            p.slot.add(n).write((slot & !DISSOLVES) as i32);
            p.cls.add(n).write(cls as u8);
            p.alpha.add(n).write(alpha);
            p.dissolves.add(n).write((slot & DISSOLVES != 0).into());
        }
        n + 1
    }

    /// Lays the solid runs behind one another, each still one before the rest of its own. Where the next rank is.
    unsafe fn lay_solid(&mut self) -> usize {
        let mut n = 0;
        for run in 0..SOLID {
            let cls = if run < 2 { OPAQUE } else { CUTOUT };
            for still in [true, false] {
                let from = n;
                let list = if still { &self.to.still[run] } else { &self.to.rest[run] };
                for &slot in list {
                    // SAFETY: see there.
                    n = unsafe { self.put(n, slot, cls, 1.0) };
                }
                let (from_to, to_to) = if still { (&mut self.n.still_from[run], &mut self.n.still_to[run]) } else { (&mut self.n.from[run], &mut self.n.to[run]) };
                (*from_to, *to_to) = (from as i32, n as i32);
            }
        }
        self.n.solid = n as i32;
        n
    }

    /// Lays the blended that are to be taken down, by state.
    unsafe fn lay_still_blended(&mut self, mut n: usize) -> usize {
        self.n.still_from[SOLID] = n as i32;
        let mut keys = core::mem::take(&mut self.to.keys);
        keys.clear();
        for at in 0..self.to.still_blended.len() {
            let slot = self.to.still_blended[at].0;
            let dissolves = slot & DISSOLVES != 0;
            // SAFETY: a slot that was routed.
            let rank = unsafe { self.blend_rank((slot & !DISSOLVES) as usize, dissolves, true) };
            keys.push(blend_comp(rank, at as i32, dissolves));
        }
        self.sort(&mut keys);
        for &key in &keys {
            let (slot, alpha) = self.to.still_blended[comp_pos(key) as usize];
            // SAFETY: see there.
            n = unsafe { self.put(n, slot, BLENDED, alpha) };
        }
        self.to.keys = keys;
        self.n.still_to[SOLID] = n as i32;
        n
    }

    fn sort(&mut self, keys: &mut [u64]) {
        let work = &mut self.to.work;
        if work.len() < keys.len() {
            work.resize(keys.len().next_power_of_two(), 0);
        }
        sort_u64_keys(keys, work);
    }

    /// A blended slot's place above its distance: decals open the run; without an order of their own the rest go by what a batch is
    /// cut on, and those that sit the resolve out come last.
    unsafe fn blend_rank(&mut self, i: usize, dissolves: bool, free: bool) -> u64 {
        // SAFETY: as [`Self::wanted`].
        unsafe {
            let decal = self.c.decal.add(i).read() != 0;
            let out = free && !decal && self.sits_out(i);
            let by_state = free && !decal && !out;
            let layer = if by_state && self.p.has(flags::DEDUPES) { self.layer(i) } else { 0 };
            let (lit, rank) = (self.lit(i), self.order.rank()[i]);
            let rank = if by_state && (lit || self.p.has(flags::BY_HANDLE)) {
                let recipe = usize::try_from((*self.seats.recipe.add(i)).load(Relaxed)).ok().filter(|&r| r < MAX_RECIPES);
                let format = recipe.map_or(0, |r| self.order.format_of(r));
                oit_state_rank_of(i32::from(self.c.wash.add(i).read()), lit, self.c.no_cull.add(i).read() != 0, format, self.feature(i))
            } else {
                rank
            };
            blend_rank_of(decal, free, out, layer, dissolves, rank)
        }
    }

    /// The object whose parts are resolved as one layer with slot `i`'s, one past its row; 0 when it is a layer by itself.
    unsafe fn layer(&self, i: usize) -> i32 {
        // SAFETY: a slot that was routed, whose part the scene has.
        unsafe {
            let db = &self.s.db;
            let part = (*self.seats.part.add(i)).load(Relaxed) as usize;
            let object = (db.part_obj.add(part).read() & INDEX_MASK) as usize;
            let root = db.obj_root.add(object).read();
            let splits = matches!(self.c.wash.add(i).read(), 2..=4);
            let own = self.object_alpha(&Part { slot: i, part, object, flags: 0 });
            if (*db.objects).valid(root) && oit_grouped(own, false, splits) { (root & INDEX_MASK) as i32 + 1 } else { 0 }
        }
    }

    /// Lays the blended that are routed: the decals from the farthest on, then the rest. Where the next rank is.
    unsafe fn lay_blended(&mut self, mut n: usize) -> usize {
        self.n.decals = n as i32;
        let free = self.p.has(flags::FREE);
        // from the farthest on, one hint before another at the same distance, and else as they came
        let mut far = core::mem::take(&mut self.to.far);
        far.clear();
        far.extend(self.to.blend.iter().enumerate().map(|(at, b)| (u64::from(float_to_desc_key(b.far)) << 32 | u64::from(b.tie), at as u32)));
        far.sort_unstable();
        let mut keys = core::mem::take(&mut self.to.keys);
        keys.clear();
        let ordered = far.len();
        for at in 0..ordered + self.to.blend_free.len() {
            let one = if at < ordered { self.to.blend[far[at].1 as usize] } else { self.to.blend_free[at - ordered] };
            let i = one.slot as usize;
            // SAFETY: a slot that was routed, whose part the scene has.
            unsafe {
                let dissolves = self.dissolves(i, (*self.seats.part.add(i)).load(Relaxed) as usize);
                keys.push(blend_comp(self.blend_rank(i, dissolves, free), at as i32, dissolves));
            }
        }
        self.sort(&mut keys);
        for &key in &keys {
            let at = comp_pos(key) as usize;
            let one = if at < ordered { self.to.blend[far[at].1 as usize] } else { self.to.blend_free[at - ordered] };
            // SAFETY: see there, and a slot that was routed.
            unsafe {
                n = self.put(n, one.slot as u32 | if comp_dis(key) { DISSOLVES } else { 0 }, BLENDED, one.alpha);
                if self.c.decal.add(one.slot as usize).read() != 0 {
                    self.n.decals = n as i32;
                }
            }
        }
        (self.to.far, self.to.keys) = (far, keys);
        n
    }

    /// What a pass walks of a class behind the solid ones: all of it, where nobody has built it a visible set.
    fn tail_list<'v>(&self, v: &'v Visible, cls: usize) -> &'v [i32]
    where
        'a: 'v,
    {
        if self.p.has(flags::KEPT | flags::AREA | flags::NAMED) { self.order.class(cls) } else { self.list(v, cls) }
    }

    /// Water and what glows, as they stand in the order: no two of a class lie so that another order would show.
    unsafe fn tail(&mut self, v: &Visible, cls: usize, mut n: usize) -> usize {
        // SAFETY: as [`Self::solid`].
        unsafe {
            for &slot in self.tail_list(v, cls) {
                if let Some(part) = self.live(slot as usize, false) {
                    n = self.put(n, slot as u32, cls, self.alpha(&part));
                }
            }
        }
        n
    }
}

#[cfg(test)]
pub(super) mod tests;
