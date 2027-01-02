//! The stage of a pass over the draw seats: of the parts the route gave it, in ranks, who would write what it wrote last time is
//! given that row again, and the others are named for the full stage.
//!
//! # Who writes what
//! Between two passes the game thread alone is here. In a pass each worker calls [`Stage::share`] for its own share of the ranks,
//! which are cut by [`stage_chunk_bounds`] and never overlap, and the route puts a slot at one rank only. A share writes the
//! rows, verdicts and names of its ranks and the frame stamps of their slots; everything else it reads, and nobody writes that
//! before the last worker is done. The full stage writes a slot's [`Settled`] under the same rule.

use alloc::boxed::Box;
use core::cell::UnsafeCell;
use core::sync::atomic::AtomicUsize;
use core::sync::atomic::Ordering::Relaxed;

use crate::alloy::async_jobs::{mesh_lod_character_level, mesh_lod_level};
use crate::alloy::db::arena::layout::sqrt;
use crate::alloy::db::arena::shared::Head;
use crate::alloy::db::db_table::INDEX_MASK;
use crate::alloy::db::recipes::SharedView;
use crate::alloy::db::record_table::RecordTable;
use crate::alloy::db::seats::SeatView;
use crate::alloy::renderer_batches::stage_chunk_bounds;
use crate::alloy::renderer_scene::SceneBox;
use crate::alloy::scene::unseen_alpha;
use crate::alloy::sims::spill::blades::BLOOD;

pub mod audit;
pub mod write;
pub use write::{Glimpse, Todo, Wrote};

/// Classes up to this one settle: opaque, cutout and blended.
const LAST_SETTLING: u8 = 2;
/// One frame in this many a settled slot takes the full stage all the same, which tells of a writer that marked nothing.
const AUDIT_EVERY: i32 = 64;
/// A sphere this large is never culled and always drawn whole.
pub(super) const NEVER_CULL: f32 = 1e30;
/// Links of an attachment looked through for a character.
const HOPS: usize = 8;
const FLAG_CREATURE: u16 = 1;
const SEAM_CHARACTER: u32 = 1 << 3;

/// A part's draw record, as the shaders read it (`cx_drawrec.glsl`).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Record {
    pub model: [f32; 16],
    pub cos: f32,
    pub sin: f32,
    /// 1 where the keyhole cuts it, else 0; past them while it fades before the camera, for its shadow (`write::dissolve_word`).
    pub dissolve: f32,
    pub alpha: f32,
    /// The colour, then how far the height map's march starts off the surface.
    pub ambient: [f32; 4],
    /// The colour, then how deep that march goes.
    pub diffuse: [f32; 4],
    /// The light it gives off, then what kind of receiver it is.
    pub emissive: [f32; 4],
    pub pbr: [f32; 3],
    pub slots: f32,
    pub custom: [f32; 4],
    pub feat: [f32; 4],
    /// Where it stood in the last frame.
    pub prev: [f32; 16],
    /// The material's further terms; the second word of the last says how wet the part is, the fourth how hidden.
    pub ext: [[f32; 4]; 3],
}

/// A slot's material row.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Params {
    pub specularity: f32,
    pub roughness: f32,
    pub metallicness: f32,
    /// Bits the material sets in the record's slot mask.
    pub slot_flags: i32,
    pub custom: [f32; 4],
    pub ext: [[f32; 4]; 3],
    pub displacement: [f32; 2],
    pub glass: super::glass::Glass,
    pub look: super::glass::Look,
}

/// What the batch cut needs of one staged draw, at its rank.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Row {
    pub slot: i32,
    pub entry: i32,
    pub index_count: i32,
    pub base_vertex: i32,
    pub vao: i32,
    pub item: i32,
    pub tid: i32,
    pub slots: i32,
    pub feat: i32,
    pub blend: i32,
    /// The mesh level it draws at this frame.
    pub level: i32,
    pub range: i32,
    pub index_count1: i32,
    pub index_count2: i32,
    pub gain1: u8,
    pub gain2: u8,
    pub index_at: isize,
    pub index_at1: isize,
    pub index_at2: isize,
    pub mode: u32,
    pub gob: isize,
    pub cls: u8,
    pub src: u8,
    pub dst: u8,
    pub wash: u8,
    pub lit: u8,
    pub dissolves: u8,
    pub no_cull: u8,
    pub has_gob: u8,
    pub moved: u8,
    pub posed: u8,
    pub dangly: u8,
    pub decal: u8,
    pub precomputed: u8,
    /// It draws its whole mesh at every distance.
    pub base_only: u8,
    pub bakeable: u8,
    pub joins: u8,
    pub cuts: u8,
    /// What its material marks it as ([`super::kind`]), [`super::kind::NONE`] for glass and for one no light falls on.
    pub kind: u8,
}

/// What a slot's last stage that rewrote nothing was asked with, and the row it wrote. The question is in a cache line of its own.
#[repr(C, align(64))]
pub struct Settled {
    /// The scene database's mark clocks when its pass began.
    pub part_clock: i64,
    pub object_clock: i64,
    pub epoch: i32,
    pub enroll: i32,
    pub part: i32,
    pub composed: i32,
    pub level_epoch: i32,
    pub valid: u8,
    /// The row's class and dissolve, beside the question they are part of.
    pub cls: u8,
    pub dissolves: u8,
    /// It is ground that a decal sheet lies on, which draws its whole mesh.
    pub ground: u8,
    /// The [`word`](crate::alloy::db::cut::word) of the row, which hangs on nothing that the camera moves.
    pub word: u64,
    pub row: RowCell,
}

#[repr(C, align(64))]
pub struct RowCell(pub Row);

/// How far a mesh level reaches.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Levels {
    pub eye: [f32; 3],
    /// Pixels a unit covers at a distance of one; 0 when every mesh draws whole.
    pub scale: f32,
    pub px1: f32,
    pub px2: f32,
    pub char_px1: f32,
    pub char_px2: f32,
    pub bias: f32,
    /// The root object of the player's own body, 0 for none.
    pub player: i32,
    pub on: u8,
    pub chars: u8,
    pub player_full: u8,
}

/// Everything C# has for a pass, the same for all its workers. A column has a row for each of `slots` or `objects`, a list of the
/// pass one for each of `routed`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Pass {
    /// The slot at each rank, the class it is drawn in and whether it dissolves.
    pub slot: *const i32,
    pub cls: *const u8,
    pub dissolves: *const u8,
    /// What a rank came to, whether it dissolves, its row; and the ranks left to the full stage, from the start of a share on:
    /// twice the rank, one more for a slot that is settled and audited.
    pub verdict: *mut u8,
    pub drawn_dissolving: *mut u8,
    pub row: *mut Row,
    /// What the row is cut into batches on ([`word`](crate::alloy::db::cut::word)).
    pub word: *mut u64,
    pub left: *mut i32,
    pub bone: *const i32,
    pub lit: *const u8,
    /// The texture serial each slot's names were resolved at, 0 when they were not final.
    pub textures: *const i32,
    pub record: *mut Record,
    pub params: *const Params,
    pub sphere: *mut [f32; 4],
    /// The frame each slot was last staged in, for the audit of stale records. Null unless that is armed.
    pub entered: *mut i64,
    /// By object: how often it was composed, its wetness (of one that rides on another, the blood on it), how it bobs on the water.
    pub composed: *const i32,
    pub wet: *const u32,
    pub bobs: *const u8,
    /// How high it has risen, or the matrix it rocks by.
    pub bob_up: *const f32,
    pub bob_by: *const [f32; 16],
    /// By object: the first of the detail models it ships, as C# refers to it. Only whether there is one is read here: the collector
    /// may move what it names at any time.
    pub authored: *const AtomicUsize,
    /// What the full stage reads and writes besides.
    pub columns: *const Columns,
    /// The parts C# resolved, from the start of a share on.
    pub todo: *mut Todo,
    /// Lists of the whole pass, two entries a rank: slots whose record is sent, casters that changed ([`touch`](write::touch)),
    /// slots whose bounds are sent.
    pub dirty: *mut i32,
    pub touched: *mut i32,
    pub bounds: *mut i32,
    /// The bone palettes of this frame and of the last.
    pub pose_now: *const Pose,
    pub pose_before: *const Pose,
    /// The scene database's mark clocks when the pass began.
    pub part_clock: i64,
    pub object_clock: i64,
    pub poses: i32,
    /// The frame that last had dangly parts.
    pub dangly_frame: i32,
    /// How the silhouette of somebody unseen looks.
    pub unseen_opacity: f32,
    pub unseen_glow: u8,
    /// A highlight is an outline alone.
    pub outline_only: u8,
    /// A mesh level may draw a share of its cards.
    pub leaves: u8,
    /// Somebody wants to know why records are written.
    pub track: u8,
    pub routed: i32,
    pub slots: i32,
    pub objects: i32,
    pub epoch: i32,
    pub frame: i32,
    pub texture_serial: i32,
    pub level_epoch: i32,
    pub any_wet: u8,
    pub any_bobs: u8,
    /// The pass has lights; without them a lit part is not drawn.
    pub lighting: u8,
    pub levels: Levels,
}

/// A bone palette, whose words are only compared.
pub type Pose = [u32; 1024];

/// The columns of the slots that the full stage has to itself, which stay where they are for good.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Columns {
    pub cls: *const u8,
    pub src: *const u8,
    pub dst: *const u8,
    pub wash: *const u8,
    pub decal: *const u8,
    pub no_cull: *const u8,
    /// It moves with its matrix.
    pub moves: *const u8,
    pub entry: *const i32,
    pub feat: *const [f32; 4],
    pub cos: *const f32,
    pub sin: *const f32,
    /// What C# resolved: the texture, the mask of the maps that are bound, and the draw's place in the arena.
    pub tid: *const i32,
    pub slots: *const i32,
    pub index_at: *const isize,
    pub index_count: *const i32,
    pub base_vertex: *const i32,
    /// The mesh's own sphere, for the cull and for a shadow.
    pub centre_x: *const f32,
    pub centre_y: *const f32,
    pub centre_z: *const f32,
    pub radius: *const f32,
    pub box_x: *const f32,
    pub box_y: *const f32,
    pub box_z: *const f32,
    pub box_radius: *const f32,
    pub world_box: *mut SceneBox,
    /// The box the cull reads, with a tag behind either corner.
    pub cull_box: *mut [f32; 8],
    pub cast_sphere: *mut [f32; 4],
    pub cast_slack: *mut f32,
    /// Where the slot stood when its shadow was last to be baked, and the frame that was in.
    pub cast_model: *mut [f32; 16],
    pub cast_moved_at: *mut i32,
    pub cast_ok: *mut u8,
    pub cast_faded: *mut u8,
    pub fading: *mut u8,
    /// What the fold last asked whether the slot casts with; 0 asks anew.
    pub cast_key: *mut u32,
    pub moved_at: *mut i32,
    /// The frame a dangly part's last pose is of.
    pub dangly_at: *const i32,
}

/// The scene database as the stage reads it. The columns have a row for every part or object there can be.
#[derive(Clone, Copy)]
pub struct Scene {
    pub parts: *const RecordTable,
    pub objects: *const RecordTable,
    pub part_count: usize,
    pub object_count: usize,
    pub part_obj: *const u32,
    pub obj_unseen: *const Unseen,
    pub obj_root: *const u32,
    pub obj_attach: *const u32,
    pub obj_flags: *const u16,
    pub obj_seam: *const u32,
    pub obj_tint: *const [f32; 4],
    pub obj_emissive: *const [f32; 3],
    pub obj_scene: *const u32,
    pub obj_visible: *const u8,
    pub obj_sphere: *const [f32; 4],
    pub obj_lod_shown: *const u8,
    pub part_world: *const [f32; 16],
    pub part_alpha: *const f32,
    pub part_fade: *const f32,
    pub part_self_illum: *const [f32; 3],
    pub part_reveal: *const f32,
    pub part_enabled: *const u8,
    pub part_merged: *const u8,
    pub part_lod_tree: *const u8,
    pub scenes: *const RecordTable,
    pub scene_is_world: *const u8,
}

impl Scene {
    /// Whom object `o` rides, itself for one that rides nobody.
    ///
    /// # Safety
    /// An object of the scene.
    pub(super) unsafe fn root(&self, o: usize) -> usize {
        // SAFETY: as said; an id the table calls valid names a row of it.
        unsafe {
            let id = self.obj_root.add(o).read();
            if (*self.objects).valid(id) { (id & INDEX_MASK) as usize } else { o }
        }
    }

    /// The mesh level that a sphere where `sphere` is, but `radius` wide, earns at the pass's eye, by the measure for characters when
    /// `part` is one's.
    ///
    /// # Safety
    /// A part of the scene.
    // Asked for every part of the stage and of the batches: left to itself the compiler carries its arguments through the stage's loops.
    #[inline(always)]
    pub(super) unsafe fn level(&self, l: &Levels, sphere: &[f32; 4], radius: f32, part: usize) -> i32 {
        let [x, y, z, r] = *sphere;
        if l.on == 0 || l.scale <= 0.0 || r >= NEVER_CULL {
            return 0;
        }
        let (dx, dy, dz) = (x - l.eye[0], y - l.eye[1], z - l.eye[2]);
        let far = sqrt(dx * dx + dy * dy + dz * dz);
        // SAFETY: as said.
        match unsafe { self.character(part, l.player) } {
            None => mesh_lod_level(radius, far, l.scale, l.px1, l.px2, l.bias),
            Some(own) => {
                mesh_lod_character_level(radius, far, l.scale, l.chars != 0, l.player_full != 0, own, l.char_px1, l.char_px2, l.bias)
            }
        }
    }

    /// Is `part` a character's or something it wears, and is that one the player's own, whose root is `player`?
    ///
    /// # Safety
    /// A part of the scene.
    #[inline(always)]
    pub(super) unsafe fn character(&self, part: usize, player: i32) -> Option<bool> {
        // SAFETY: an id the table calls valid names a row of it.
        unsafe {
            let objects = &*self.objects;
            let of = |id: u32| objects.valid(id).then_some((id & INDEX_MASK) as usize);
            let own = |o: usize| player > 0 && o == player as usize;
            let is = |o: usize| self.obj_flags.add(o).read() & FLAG_CREATURE != 0 || self.obj_seam.add(o).read() & SEAM_CHARACTER != 0;
            let mut at = of(self.part_obj.add(part).read())?;
            let mut any = false;
            if let Some(root) = of(self.obj_root.add(at).read()) {
                if own(root) {
                    return Some(true);
                }
                any = is(root);
            }
            for _ in 0..HOPS {
                if own(at) {
                    return Some(true);
                }
                any |= is(at);
                let Some(next) = of(self.obj_attach.add(at).read()) else { break };
                at = next;
            }
            any.then_some(false)
        }
    }

    /// The alpha object `o` draws with, from the game's `alpha`: that of the silhouette it is part of, if it is part of one.
    ///
    /// # Safety
    /// An object of the scene.
    pub(super) unsafe fn object_alpha(&self, o: usize, alpha: f32, lit: bool, opacity: f32, glows: bool) -> f32 {
        // SAFETY: as said.
        let d = unsafe { self.obj_unseen.add(self.root(o)).read() };
        if d.amount <= 0.0 { alpha } else { unseen_alpha(d.amount, d.on != 0, alpha, lit, opacity, glows) }
    }
}

/// How much an object is dimmed for not being seen.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Unseen {
    pub amount: f32,
    pub on: u8,
}

/// What a share did: where its names start, how many there are, and how many it settled.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Shared {
    pub from: i32,
    pub left: i32,
    pub settled: i32,
}

pub const STAGED: u8 = 1;
/// The textures of a slot.
pub const MAPS: usize = 7;

pub struct Stage {
    /// By slot. Zeroed pages until somebody settles there.
    settled: Box<[UnsafeCell<Settled>]>,
    seats: SeatView,
    scene: Scene,
    recipes: SharedView,
    arena: *const Head,
    audit: audit::StageAudit,
}

// SAFETY: see the module's text for who writes what.
unsafe impl Sync for Stage {}

impl Stage {
    /// # Safety
    /// What `seats`, `scene`, `recipes` and `arena` point to is there for as long as the stage, and nobody writes it while a share is
    /// under way but for a gate's frame stamp.
    pub unsafe fn over(seats: SeatView, scene: Scene, recipes: SharedView, arena: *const Head) -> Self {
        let n = usize::try_from(seats.slots).unwrap_or(0);
        // SAFETY: all zeros is a slot that settled at nothing.
        Self { settled: unsafe { Box::new_zeroed_slice(n).assume_init() }, seats, scene, recipes, arena, audit: audit::StageAudit::default() }
    }

    pub fn settled(&self) -> *mut Settled {
        self.settled.as_ptr().cast_mut().cast()
    }

    /// Stages worker `w`'s share of `chunks` of the ranks `p` has.
    ///
    /// # Safety
    /// `p`'s lists and columns are as [`Pass`] says, each slot is at one rank at most, and no two calls at once have the same `w`.
    pub unsafe fn share(&self, p: &Pass, w: i32, chunks: i32) -> Shared {
        let cut = stage_chunk_bounds(p.routed, w, chunks);
        let mut did = Shared { from: cut.from, ..Shared::default() };
        for k in cut.from..cut.to {
            let rank = k as usize;
            // SAFETY: a rank of the pass. What a share writes there is this worker's.
            unsafe {
                let slot = p.slot.add(rank).read();
                let settled = self.settled_at(p, rank, slot);
                if settled && (slot.wrapping_add(p.frame)) & (AUDIT_EVERY - 1) != 0 {
                    self.again(p, rank, slot as usize);
                    did.settled += 1;
                } else {
                    p.left.add((cut.from + did.left) as usize).write(k << 1 | i32::from(settled));
                    did.left += 1;
                }
            }
        }
        did
    }

    /// Would the full stage of `slot` at `rank` rewrite nothing? What it reads of a part is written beside a mark of the part or of
    /// its object, but for the dimming of the unseen; the rest is behind the epoch and the textures' serial.
    ///
    /// # Safety
    /// As [`Self::share`], for a rank of the pass.
    unsafe fn settled_at(&self, p: &Pass, rank: usize, slot: i32) -> bool {
        let Some(i) = usize::try_from(slot).ok().filter(|&i| i < self.settled.len() && slot < p.slots) else { return false };
        // SAFETY: a slot both tables have; the part and the object are compared with how many there are before they are used.
        unsafe {
            let s = &*self.settled[i].get();
            if s.valid == 0 || s.cls > LAST_SETTLING || s.cls != p.cls.add(rank).read() {
                return false;
            }
            let part = (*self.seats.part.add(i)).load(Relaxed);
            let gate = &*self.seats.gate.add(i);
            let (Ok(row), enroll) = (usize::try_from(part), gate.enroll.load(Relaxed)) else { return false };
            if s.part != part
                || row >= self.scene.part_count
                || (*self.seats.recipe.add(i)).load(Relaxed) < 0
                || s.dissolves != p.dissolves.add(rank).read()
                || s.epoch != p.epoch
                || gate.rec_gen.load(Relaxed) != p.epoch
                || s.enroll != enroll
                || gate.rec_enroll.load(Relaxed) != enroll
                || p.texture_serial == 0
                || p.textures.add(i).read() != p.texture_serial
                || p.bone.add(i).read() >= 0
                || s.level_epoch != p.level_epoch
            {
                return false;
            }
            let lit = p.lit.add(i).read() != 0;
            let o = (self.scene.part_obj.add(row).read() & INDEX_MASK) as usize;
            if o >= self.scene.object_count || o >= p.objects as usize || lit && p.lighting == 0 {
                return false;
            }
            !self.dimmed(o)
                && s.composed == p.composed.add(o).read()
                && (*self.scene.parts).marked_at(row) <= s.part_clock
                && (*self.scene.objects).marked_at(o) <= s.object_clock
                && self.dry(p, i, o, lit)
        }
    }

    /// Does the record of slot `i` have the water on its object `o`, and does the object lie still?
    ///
    /// # Safety
    /// A slot and an object that `p` and the scene have.
    unsafe fn dry(&self, p: &Pass, i: usize, o: usize, lit: bool) -> bool {
        // SAFETY: as above; the root is an object of the table when it is valid.
        unsafe {
            let has = (*p.record.add(i)).ext[2][1];
            if p.any_wet == 0 && p.any_bobs == 0 && (!lit || (has as i32) >> 4 == 0) {
                return true;
            }
            if self.afloat(p, o) {
                return false;
            }
            let wet = if p.any_wet != 0 { self.water(p, o) } else { 0 };
            !lit || p.any_wet == 0 && (has as i32) >> 4 == 0 || has == wetted((*p.params.add(i)).ext[2][1], wet)
        }
    }

    /// The word over a part of object `o`: the blood on the object itself, or the water on whom it rides.
    ///
    /// # Safety
    /// An object of the scene, and a pass that has words.
    unsafe fn water(&self, p: &Pass, o: usize) -> u32 {
        // SAFETY: as said, and the root is an object of the table.
        unsafe {
            let of = |o: usize| if o < p.objects as usize { p.wet.add(o).read() } else { 0 };
            let own = of(o);
            if own & BLOOD != 0 { own } else { of(self.root(o)) }
        }
    }

    /// Does object `o` rock on the water or ride on the snow, or whom it rides?
    ///
    /// # Safety
    /// An object of the scene.
    unsafe fn afloat(&self, p: &Pass, o: usize) -> bool {
        // SAFETY: as said, and one the pass has.
        p.any_bobs != 0 && unsafe { [o, self.root(o)].into_iter().any(|o| o < p.objects as usize && p.bobs.add(o).read() != 0) }
    }

    /// Is object `o`, or whom it rides, a silhouette or about to be one?
    ///
    /// # Safety
    /// An object of the scene.
    unsafe fn dimmed(&self, o: usize) -> bool {
        // SAFETY: as said.
        let unseen = unsafe { self.scene.obj_unseen.add(self.root(o)).read() };
        unseen.amount != 0.0 || unseen.on != 0
    }

    /// Whom object `o` rides, itself for one that rides nobody.
    ///
    /// # Safety
    /// An object of the scene.
    unsafe fn root(&self, o: usize) -> usize {
        // SAFETY: as said.
        unsafe { self.scene.root(o) }
    }

    /// The row slot `i` settled with, at `rank`, with only what the camera moves done anew.
    ///
    /// # Safety
    /// As [`Self::settled_at`], which said yes.
    unsafe fn again(&self, p: &Pass, rank: usize, i: usize) {
        // SAFETY: as there; the rank's row, verdict and dissolve are this worker's to write.
        unsafe {
            let s = &*self.settled[i].get();
            let mut row = s.row.0;
            row.level = if self.whole(p, s) { 0 } else { self.level(p, i, s.part as usize) };
            p.row.add(rank).write(row);
            p.word.add(rank).write(s.word);
            p.drawn_dissolving.add(rank).write(row.dissolves);
            p.verdict.add(rank).write(STAGED);
            if !p.entered.is_null() {
                p.entered.add(i).write(i64::from(p.frame));
            }
            (*self.seats.gate.add(i)).rec_frame.store(p.frame, Relaxed);
        }
    }

    /// Does the part that settled as `s` draw its whole mesh at every distance? The detail models of its object are asked for anew:
    /// they come and go without a mark.
    ///
    /// # Safety
    /// As [`Self::again`].
    unsafe fn whole(&self, p: &Pass, s: &Settled) -> bool {
        // SAFETY: as there, which compared the part and its object with how many there are.
        unsafe {
            let id = self.scene.part_obj.add(s.part as usize).read();
            (*self.scene.objects).valid(id)
                && (s.ground != 0 || (*p.authored.add((id & INDEX_MASK) as usize)).load(Relaxed) != 0)
        }
    }

    /// The mesh level the sphere of slot `i` earns at the pass's eye, by the measure for characters when `part` is one's.
    ///
    /// # Safety
    /// A slot of `p` and a part of the scene.
    unsafe fn level(&self, p: &Pass, i: usize, part: usize) -> i32 {
        // SAFETY: as said.
        unsafe {
            let sphere = p.sphere.add(i).read();
            self.scene.level(&p.levels, &sphere, sphere[3], part)
        }
    }
}

/// The word of a record that says how wet it is: `base`'s low four bits, which the material set, under the water on its object,
/// or below zero under the blood on it.
fn wetted(base: f32, wet: u32) -> f32 {
    if wet == 0 {
        return base;
    }
    let word = ((base as i32 as u32 & 0xF) | wet & !BLOOD) as f32;
    if wet & BLOOD == 0 { word } else { -word }
}

#[cfg(test)]
mod tests;
