//! The standing list of who casts a shadow, and the staging of it that every shadow view of a frame draws from.
//!
//! The list is collected out of the draw order when the world of casters changed, and in the frames between it stands: only those
//! are looked at who may have changed since ([`list`]). What of it moves, came, or went names the views that are baked again
//! ([`clusters`] for the views of a light). The staging ([`staging`]) is the list in batches, a record a caster, and is kept as long
//! as the list is; a caster that starts to move changes a word of it, one that comes is put behind the others.
//!
//! The game thread makes every call. A worker of the stage that hung may go on writing the columns of a slot, the touched slots and
//! the queue of who is admitted at any time: a slot read there is looked up and never trusted, and the words of a column are
//! compared or go into a record, never into an address.

use alloc::vec::Vec;
use core::sync::atomic::Ordering::Relaxed;
use core::sync::atomic::{AtomicI32, AtomicU8, AtomicUsize};

use super::arena::shared::Head as Arena;
use super::db_table::INDEX_MASK;
use super::kept::Kept;
use super::recipes::SharedView as Recipes;
use super::seats::SeatView;
use super::stage::{Columns, NEVER_CULL, Scene};
use crate::alloy::pass::lighting::caster_pass::caster_faces_of;
use crate::alloy::pass::lighting::types::CASTER_ALL_FACES;
use crate::alloy::tails::cull_stage::caster_stage_event_faces_spheres;
use crate::alloy::tails::types::{CasterSrcRecPod as Source, MoverSpherePod as Sphere};
use crate::graphics::tex_slots::shared::{Cell, Shared as Textures};
use crate::graphics::tex_slots::slot_of;

mod audit;
pub mod bakes;
pub mod clusters;
pub mod list;
mod mask;
pub mod sort;
pub mod staging;

/// Casters that went, by the last sphere they had. Past that every view is baked again.
pub const GHOSTS: usize = 1024;
/// Textures that arrived since the casters were last looked at. Past that all of them are listed anew, and every view is baked again.
pub const ARRIVALS: usize = if cfg!(miri) { 64 } else { 4096 };
/// Rows turned off, and slots admitted, outside the shadow slot. Past either the list is collected again.
pub const QUEUED: usize = 4096;
/// Records of a standing staging that are sent one by one. Past that all are.
pub const TRACKED: usize = 512;
/// Casters whose mask changed that move within a standing staging.
pub const MOVES: usize = 64;
/// Records the source of the moving ones has room for.
pub const MOVING: usize = 8192;
/// Textures that are told apart in the period line's count.
const COUNTED: usize = 2048;
/// One frame in this many every staged word is looked at again.
const AUDIT_EVERY: i32 = 64;
/// The number of the arena's first format among the vertex sources a batch is told by.
pub const ARENA_VAO: i32 = 4096;
/// The last class that casts: opaque, cutout, blended.
pub(crate) const OPAQUE: u8 = 0;
pub(crate) const CUTOUT: u8 = 1;
pub(crate) const BLENDED: u8 = 2;
/// The bit of a slot's texture mask that says its alpha is how much it reflects.
const ENV_SLOT: i32 = 64;
/// Frames a cloth stays a mover after it was last measured to move.
const CLOTH_HOLD: i32 = 2;
/// `ShaderFeature.Skin`, and the first feature of a content pair, which poses its own.
const SKIN: i32 = 1;
const CONTENT: i32 = 2;
const FLAG_CREATURE: u16 = 1;
const HOPS: usize = 8;

/// What the shaders of a content pair make of a caster, a byte to a feature.
pub mod traits {
    /// Its caster twins are there, for one that is not blended and for one that is.
    pub const CASTS: u8 = 1 << 0;
    pub const CASTS_BLENDED: u8 = 1 << 1;
    /// It cuts, or it sets the alpha.
    pub const CUTS: u8 = 1 << 2;
    pub const ALPHA: u8 = 1 << 3;
}

pub mod flags {
    /// Whoever is turned on or off has the list collected again.
    pub const FLIPS_COLLECT: u32 = 1 << 0;
    /// Every row is looked at in every frame.
    pub const REFRESH_ALL: u32 = 1 << 1;
    /// More slots were touched than were noted.
    pub const TOUCHED_MORE: u32 = 1 << 2;
    /// There is a program that cuts a caster by its texture.
    pub const MASKS: u32 = 1 << 3;
    /// Characters have mesh levels, and the player's own body has none.
    pub const CHARACTERS: u32 = 1 << 4;
    pub const PLAYER_WHOLE: u32 = 1 << 5;
    /// The moving ones have a source of their own.
    pub const MOVING_SOURCE: u32 = 1 << 6;
}

/// What a caster is cut on.
pub mod cuts {
    /// Its alpha says where its holes are, and no more: past the cut a leaf is as thick as a wall.
    pub const CUTOUT: u8 = 0;
    pub const ENV_ALPHA: u8 = 1;
    pub const COVERAGE: u8 = 2;
    /// Its alpha weighs: the draw blends by it, and its shadow is as thick as that.
    pub const GRADED: u8 = 3;
    /// Drawn by its content pair, whole or faded.
    pub const WHOLE: u8 = 4;
    pub const FADED: u8 = 5;
}

// The kinds that are cut by a texture are those the bake holds a block of uniforms for.
const _: () = assert!(cuts::WHOLE as i32 == crate::alloy::pass::caster_layers::CUT_KINDS && cuts::CUTOUT as i32 == crate::alloy::pass::caster_layers::CUT_HARD);

/// What a frame has. A column has a row for each slot there can be, or object.
#[repr(C)]
pub struct Pass {
    pub columns: *const Columns,
    /// Who is drawn there, 0 for nobody.
    pub held: *const isize,
    /// Below 0 for one that is not posed.
    pub bone: *const i32,
    pub slots: *const i32,
    /// A cutout drawn to coverage.
    pub coverage: *const u8,
    /// A cloth, and the renderer's frame that last measured it to move.
    pub cloth: *const u8,
    pub cloth_moved: *const i32,
    /// By object: the first detail model it ships, and the environment map the game named. Only whether there is one is read: the
    /// collector may move what it names at any time.
    pub authored: *const AtomicUsize,
    pub env_map: *const AtomicUsize,
    /// See [`traits`].
    pub traits: *const u8,
    /// The slots whose record changed since the last shadow slot. Workers write it.
    pub touched: *const AtomicI32,
    pub touched_count: i32,
    pub features: i32,
    /// The shadow pass's frame, and the renderer's.
    pub frame: i32,
    pub turn: i32,
    /// What a list is collected under.
    pub generation: i32,
    pub epoch: i32,
    pub hold: i32,
    pub least: f32,
    /// 0 for no masks, 1 for all, 2 for those of enough holes, below 0 for no caster that has one.
    pub mask: i32,
    pub mask_holes: f32,
    pub mask_graded: f32,
    pub mask_dither: i32,
    /// The root of the player's own body, 0 for none.
    pub player: i32,
    pub flags: u32,
}

impl Pass {
    fn has(&self, flag: u32) -> bool {
        self.flags & flag != 0
    }

    fn traits_of(&self, feature: i32) -> u8 {
        if feature < 0 || feature >= self.features {
            return 0;
        }
        // SAFETY: there is a byte for each feature, and `Casters`' callers vouch for the pass.
        unsafe { self.traits.add(feature as usize).read() }
    }
}

/// A row of the list. All of it is one cache line, for who looks at a caster reads most of it.
#[repr(C, align(64))]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Caster {
    /// In the world. A radius of [`NEVER_CULL`] for one whose place nobody knows.
    pub sphere: [f32; 4],
    pub slot: i32,
    /// The tenancy it was collected under. The slot may be somebody else's since.
    pub enroll: i32,
    /// Whose it is, by the root of the object; below 0 for nobody's.
    pub object: i32,
    /// Its diffuse, for the mask; 0 for none.
    pub texture: i32,
    pub count: i32,
    pub first: u32,
    pub base: u32,
    /// Its record in the staging, below 0 for none.
    pub staged: i32,
    /// The frame it was last looked at.
    pub seen: i32,
    /// The content pair that draws it, 0 for none.
    pub content: u16,
    pub format: u8,
    /// One of [`cuts`].
    pub cut: u8,
    pub cls: u8,
    pub faded: u8,
    /// Its slot casts nothing any more: it stays, and draws nothing.
    pub off: u8,
    /// It is of the moving ones.
    pub moves: u8,
    pub skinned: u8,
    /// Posed, or of a creature.
    pub creature: u8,
    /// Its staged words are to be written.
    pub noted: u8,
}

const _: () = assert!(size_of::<Caster>() == 64);

/// What is known of a slot, whether it is in the list or not.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Seat {
    /// Its row in the list of collect `of`.
    pub row: i32,
    pub of: i32,
    /// The frames it was last cast in, and last moved.
    pub cast_at: i32,
    pub moved_at: i32,
    /// The tenancy it was last cast for: another's is not this one's.
    pub enroll: i32,
    /// How many frames in a row, up to two.
    pub moves: u8,
}

/// Records that one draw takes.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Batch {
    pub key: i64,
    pub start: i32,
    pub len: i32,
    /// How many of them move.
    pub moving: i32,
    /// The arena's format, from [`ARENA_VAO`] on.
    pub vao: i32,
    pub content: i32,
    /// One of [`stages`](staging::stages).
    pub stage: u8,
    pub cut: u8,
    /// A bit for each of the [`sets`](bakes::sets) whose views may draw somebody of it.
    pub sets: u8,
}

/// The numbers of the list and the staging, and what the period line says. C# reads all of it, and writes `invalidate`, `drawn`,
/// `list`, the queues' lengths and, once a period, the counts.
#[repr(C)]
#[derive(Default)]
pub struct Head {
    /// Rows of the list.
    pub count: i32,
    /// Of those in this frame: who moved or came, who is of the moving ones, who came or changed between the two, and the ghosts.
    pub movers: i32,
    pub moving: i32,
    pub events: i32,
    pub ghosts: i32,
    /// Of `events` those that the still ones' views have to know of.
    pub still_events: i32,
    /// Casters that stand, and are held among the moving ones for a while.
    pub held: i32,
    /// Spheres of who moves, and of who moved or came, by object.
    pub moving_spheres: i32,
    pub event_spheres: i32,
    /// Which collect the list is, 0 for none yet, and what it was collected under.
    pub collect: i32,
    pub generation: i32,
    pub epoch: i32,
    /// The frame the list was last collected or refreshed, and last collected.
    pub fresh_at: i32,
    pub collected_at: i32,
    /// Moves when the staging has to be made anew though the list stands.
    pub list: i32,
    /// Slots cast from in the last frame.
    pub before: i32,
    /// Records of the staging, tombstones among them, and the batches.
    pub staged: i32,
    pub batches: i32,
    pub masked: i32,
    pub creatures: i32,
    /// Rows of the list the staging is of, below 0 when it is not known.
    pub staged_rows: i32,
    pub tombstones: i32,
    pub tails: i32,
    /// The collect and the list the staging is of.
    pub staged_collect: i32,
    pub staged_list: i32,
    /// Records the frame's draws read, as far as the device took them.
    pub drawn: i32,
    /// Rows that were turned off since the last refresh.
    pub offs: i32,
    pub offs_more: u8,
    /// Every view is baked again.
    pub invalidate: u8,
    pub counts: Counts,
}

/// How many slots were admitted since the last refresh. Workers count, so it is no part of the [`Head`].
#[repr(C)]
#[derive(Default)]
pub struct Admitted {
    /// Past [`QUEUED`] too.
    pub count: AtomicI32,
    pub more: AtomicU8,
}

/// Since the last period line.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Counts {
    pub listed: i64,
    pub movers: i64,
    pub ghosts: i64,
    pub visited: i64,
    pub touched: i64,
    pub collects: i64,
    /// Movers by why they are: posed, came, by their matrix, a cloth.
    pub posed: i64,
    pub came: i64,
    pub turned: i64,
    pub cloths: i64,
    /// Casters without a place, without a record, movers that are nowhere.
    pub degenerate: i64,
    pub no_record: i64,
    pub not_finite: i64,
    pub masked: i64,
    pub no_texture: i64,
    pub no_program: i64,
    pub textures: i64,
    pub textures_cut: i64,
    pub audits: i64,
    pub stale: i64,
    pub dynamic_only: i64,
    /// Frames the moving ones had a source of their own and the records in it, those in which they were too many for it, or more than
    /// half; its audits, and what they found missing and too much.
    pub sourced: i64,
    pub sourced_records: i64,
    pub over: i64,
    pub half: i64,
    pub source_audits: i64,
    pub source_missed: i64,
    pub source_extra: i64,
    /// The radii of who moved by its matrix, together and the largest, and whose that is, below 0 for nobody's.
    pub turned_radius: f32,
    pub turned_most: f32,
    pub turned_most_slot: i32,
}

/// How a frame came by its list.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Did {
    pub how: i32,
    /// Of this frame: casters that came, those that changed between the still and the moving, and who moved.
    pub came: i32,
    pub flips: i32,
    pub movers: i32,
}

/// See [`Did::how`].
pub mod how {
    /// It stood, or took who came.
    pub const REFRESHED: i32 = 0;
    pub const ADMITTED: i32 = 1;
    /// It was collected: for the world, for the records' epoch, for a frame that was left out, or for a caster that got a skeleton.
    pub const WORLD: i32 = 2;
    pub const EPOCH: i32 = 3;
    pub const LATE: i32 = 4;
    pub const POSED: i32 = 5;
}

/// What the list makes of one slot, for a check.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Says {
    /// Indices of the two coarser runs of its mesh, 0 for none.
    pub count1: u32,
    pub count2: u32,
    pub content: u16,
    /// There is something to cast.
    pub casts: u8,
    pub blended: u8,
    pub skinned: u8,
}

impl Head {
    fn unlisted() -> Self {
        Self {
            generation: -1,
            epoch: -1,
            fresh_at: -1,
            collected_at: -1,
            staged_collect: -1,
            staged_rows: -1,
            invalidate: 1,
            counts: Counts::none(),
            ..Self::default()
        }
    }
}

pub struct Casters {
    head: Kept<Head>,
    rows: Kept<[Caster]>,
    seats: Kept<[Seat]>,
    movers: Kept<[i32]>,
    moving: Kept<[i32]>,
    events: Kept<[i32]>,
    ghosts: Kept<[Sphere]>,
    /// Which of the ghosts were of the moving ones alone.
    ghost_moved: Kept<[u8]>,
    /// The slight ones of the ghosts that moved, which the maps of what moves do not ask for.
    ghost_slight: Kept<[u8]>,
    /// More of the moving ones went on than there is room for: each map of theirs is baked.
    stirred: bool,
    offs: Kept<[i32]>,
    /// The slots that were admitted, which workers write too.
    admits: Kept<[AtomicI32]>,
    admitted: Kept<Admitted>,
    source: Kept<[Source]>,
    moving_source: Kept<[Source]>,
    /// By record: its key, and its row, below 0 for a tombstone.
    key: Kept<[i64]>,
    row_of: Kept<[i32]>,
    batches: Kept<[Batch]>,
    clusters: clusters::Clusters,
    bakes: bakes::Bakes,
    audit: audit::Audit,
    /// The rows of the last frame, as the views have them, and those that moved in it.
    before: Vec<Caster>,
    moved_before: Vec<i32>,
    /// By slot: the mesh range it was last cast with.
    mesh: Kept<[i32]>,
    /// Where those stood that moved in the last frame and in this one.
    trail: Vec<Sphere>,
    /// Rows that changed among the moving ones, which nobody else has to know of.
    alone: Vec<i32>,
    visits: Vec<i32>,
    /// Rows whose staged words are to be written.
    noted: Vec<i32>,
    /// The frame that was staged last.
    staged_at: i32,
    changes: staging::Changes,
    /// Textures that arrived and may cut a caster otherwise.
    arrived: Vec<u32>,
    /// Textures that were counted: by the name of one a caster is cut by, and by the number of one a slot that was left had.
    counted: Vec<i32>,
    counted_left: Vec<i32>,
    of: Over,
    slots: usize,
}

/// What the list is over.
pub struct Over {
    pub seats: SeatView,
    pub scene: Scene,
    pub recipes: Recipes,
    pub arena: *const Arena,
    pub textures: *const Textures,
    /// The texture a part has in place of its recipe's, four to a part, 0 for none.
    pub part_textures: *const [u32; 4],
}

// SAFETY: it owns its lists, and what it points to is the seats', the scene's, the recipes', the arena's and the registry's, of which
// it only reads what the game thread alone writes, or atomics.
unsafe impl Send for Casters {}

/// Where C# reads and writes what is kept here, for as long as it lives.
#[repr(C)]
pub struct View {
    pub head: *mut Head,
    pub rows: *mut Caster,
    pub seats: *mut Seat,
    pub movers: *const i32,
    pub moving: *const i32,
    pub events: *const i32,
    pub ghosts: *const Sphere,
    pub ghost_moved: *const u8,
    pub offs: *mut i32,
    pub admits: *const AtomicI32,
    pub admitted: *const Admitted,
    pub source: *const Source,
    pub moving_source: *const Source,
    pub key: *const i64,
    pub row_of: *const i32,
    pub batches: *const Batch,
    pub moving_spheres: *const Sphere,
    pub event_spheres: *const Sphere,
    pub slots: i32,
    pub ghosts_most: i32,
    pub queued_most: i32,
    pub moving_most: i32,
}

/// What a slot casts, before anybody asks where its mesh lies.
struct Facts {
    sphere: [f32; 4],
    part: usize,
    recipe: i32,
    content: u16,
    cls: u8,
    faded: bool,
    coverage: bool,
    env: bool,
    skinned: bool,
    cloth: bool,
    turned: bool,
}

/// Where the mesh of a caster lies.
#[derive(Clone, Copy, PartialEq)]
struct Lies {
    mesh: i32,
    format: u8,
    count: i32,
    first: u32,
    base: u32,
}

impl Casters {
    /// # Safety
    /// What `of` points to is there for as long as this, with a row for each slot, part, object and recipe there can be, and nobody
    /// but a worker of the stage writes it during a call.
    pub unsafe fn over(of: Over) -> Self {
        let n = usize::try_from(of.seats.slots).unwrap_or(0);
        let objects = of.scene.object_count;
        // SAFETY: rows of numbers, for which all zeros is a value.
        unsafe {
            Self {
                head: Kept::new(Head::unlisted()),
                rows: Kept::zeroed(n),
                seats: Kept::zeroed(n),
                movers: Kept::zeroed(n),
                moving: Kept::zeroed(n),
                events: Kept::zeroed(n),
                ghosts: Kept::zeroed(GHOSTS),
                ghost_moved: Kept::zeroed(GHOSTS),
                ghost_slight: Kept::zeroed(GHOSTS),
                stirred: false,
                offs: Kept::zeroed(QUEUED),
                admits: Kept::zeroed(QUEUED),
                admitted: Kept::new(Admitted::default()),
                source: Kept::zeroed(n),
                moving_source: Kept::zeroed(MOVING),
                key: Kept::zeroed(n),
                row_of: Kept::zeroed(n),
                batches: Kept::zeroed(n),
                clusters: clusters::Clusters::new(objects, n),
                bakes: bakes::Bakes::new(),
                audit: audit::Audit::default(),
                before: Vec::new(),
                mesh: Kept::zeroed(n),
                trail: Vec::new(),
                alone: Vec::new(),
                moved_before: Vec::new(),
                visits: Vec::new(),
                noted: Vec::new(),
                staged_at: i32::MIN,
                changes: staging::Changes::default(),
                arrived: Vec::new(),
                counted: alloc::vec![0; COUNTED],
                counted_left: alloc::vec![0; COUNTED],
                of,
                slots: n,
            }
        }
    }

    pub fn view(&self) -> View {
        View {
            head: self.head.lent(),
            rows: self.rows.lent(),
            seats: self.seats.lent(),
            movers: self.movers.lent(),
            moving: self.moving.lent(),
            events: self.events.lent(),
            ghosts: self.ghosts.lent(),
            ghost_moved: self.ghost_moved.lent(),
            offs: self.offs.lent(),
            admits: self.admits.lent(),
            admitted: self.admitted.lent(),
            source: self.source.lent(),
            moving_source: self.moving_source.lent(),
            key: self.key.lent(),
            row_of: self.row_of.lent(),
            batches: self.batches.lent(),
            moving_spheres: self.clusters.moving.lent(),
            event_spheres: self.clusters.events.lent(),
            slots: self.slots as i32,
            ghosts_most: GHOSTS as i32,
            queued_most: QUEUED as i32,
            moving_most: MOVING as i32,
        }
    }

    pub fn head(&self) -> &Head {
        &self.head
    }

    /// Texture `id` arrived, and may cut its casters otherwise than while it was on its way.
    pub fn arrived(&mut self, id: u32) {
        if id == 0 || self.arrived.contains(&id) {
            return;
        }
        if self.arrived.len() == ARRIVALS {
            self.arrived.clear();
            self.drop_list();
            self.head.invalidate = 1;
        }
        self.arrived.push(id);
    }

    /// Whether `id` arrived and nobody looked for its casters since; with `forget`, nobody is to any more.
    pub fn awaits(&mut self, id: u32, forget: bool) -> bool {
        let at = self.arrived.iter().position(|v| *v == id);
        if let (Some(at), true) = (at, forget) {
            self.arrived.swap_remove(at);
        }
        at.is_some()
    }

    /// Nobody is listed any more, and the next frame collects.
    pub fn drop_list(&mut self) {
        (self.head.count, self.head.generation) = (0, -1);
        self.none_admitted();
        self.head.staged_rows = -1;
        self.changes.reset(&mut self.head);
    }

    /// The world went away: nobody cast in the last frame, and every view is baked again.
    pub fn release(&mut self) {
        let h = &mut *self.head;
        (h.count, h.generation, h.before, h.movers, h.ghosts, h.invalidate) = (0, -1, 0, 0, 0, 1);
        self.counted_left.fill(0);
    }

    /// As before the first frame, where the lists are. What is counted goes on.
    pub fn forget(&mut self) {
        *self.head = Head { counts: self.head.counts, ..Head::unlisted() };
        self.none_admitted();
        self.rows.fill(Caster::default());
        self.seats.fill(Seat::default());
        self.source.fill(Source::default());
        self.ghost_moved.fill(0);
        self.ghost_slight.fill(0);
        self.stirred = false;
        self.before.clear();
        self.staged_at = i32::MIN;
        self.trail.clear();
        for v in [&mut self.moved_before, &mut self.visits, &mut self.noted, &mut self.alone] {
            v.clear();
        }
        self.changes = staging::Changes::default();
        self.arrived.clear();
        self.counted.fill(0);
        self.counted_left.fill(0);
    }

    /// What `slot` casts, whether or not it may. A check asks; nothing is counted.
    ///
    /// # Safety
    /// As [`Casters::refresh`].
    pub unsafe fn says(&mut self, p: &Pass, slot: i32) -> Says {
        let Some(slot) = usize::try_from(slot).ok().filter(|s| *s < self.slots) else { return Says::default() };
        let counts = self.head.counts;
        let facts = self.facts(p, slot);
        self.head.counts = counts;
        let [(count1, _), (count2, _)] = self.levels(p, slot);
        facts.map_or(Says { count1, count2, ..Says::default() }, |f| Says {
            count1,
            count2,
            content: f.content,
            casts: 1,
            blended: u8::from(f.cls == BLENDED),
            skinned: f.skinned.into(),
        })
    }

    /// The faces of the cube of a light at `at` that somebody who moved or came is in: by the spheres of the frame, by the events
    /// from `from` on, and by the ghosts when they are `asked`.
    pub fn faces(&self, at: [f32; 3], far: f32, from: i32, asked: bool) -> i32 {
        let h = &*self.head;
        let n = |n: i32, of: usize| usize::try_from(n).unwrap_or(0).min(of);
        if self.stirred {
            return CASTER_ALL_FACES;
        }
        let mut faces = caster_stage_event_faces_spheres(at, far, &self.clusters.events[..n(h.event_spheres, self.slots)], 0);
        for i in self.events[..n(h.events, self.slots)].iter().skip(usize::try_from(from).unwrap_or(0)) {
            if faces == CASTER_ALL_FACES {
                break;
            }
            let [x, y, z, r] = self.rows[*i as usize].sphere;
            faces |= caster_faces_of(at, far, x, y, z, r);
        }
        if asked { caster_stage_event_faces_spheres(at, far, &self.ghosts[..n(h.ghosts, GHOSTS)], faces) } else { faces }
    }

    fn none_admitted(&mut self) {
        self.admitted.count.store(0, Relaxed);
        self.admitted.more.store(0, Relaxed);
    }

    /// Rows of the list, as many as there can be at most.
    fn count(&self) -> usize {
        usize::try_from(self.head.count).unwrap_or(0).min(self.slots)
    }

    /// Is `slot` in the list, under the tenancy it has now?
    fn listed(&self, slot: usize) -> bool {
        let seat = self.seats[slot];
        self.head.collect > 0
            && seat.of == self.head.collect
            && (0..self.head.count).contains(&seat.row)
            && self.rows.get(seat.row as usize).is_some_and(|r| r.enroll == self.enroll(slot))
    }

    fn enroll(&self, slot: usize) -> i32 {
        debug_assert!(slot < self.slots);
        // SAFETY: a slot there is; `over`'s caller vouches for the seats.
        unsafe { (*self.of.seats.gate.add(slot)).enroll.load(Relaxed) }
    }

    fn part(&self, slot: usize) -> Option<usize> {
        debug_assert!(slot < self.slots);
        // SAFETY: as above.
        let part = unsafe { (*self.of.seats.part.add(slot)).load(Relaxed) };
        usize::try_from(part).ok().filter(|p| *p < self.of.scene.part_count)
    }

    fn recipe(&self, slot: usize) -> i32 {
        // SAFETY: as above.
        unsafe { (*self.of.seats.recipe.add(slot)).load(Relaxed) }
    }

    fn arena(&self) -> &Arena {
        // SAFETY: `over`'s caller vouches for it.
        unsafe { &*self.of.arena }
    }

    /// The mesh range recipe `r` draws, -1 for none.
    fn range(&self, r: i32) -> i32 {
        if (0..self.of.seats.recipes).contains(&r) {
            // SAFETY: a recipe there can be.
            unsafe { (*self.of.recipes.range.add(r as usize)).get() }
        } else {
            -1
        }
    }

    /// Where the whole mesh of recipe `r` lies; `None` without one.
    fn lies(&self, r: i32) -> Option<Lies> {
        let range = self.range(r);
        let row = self.arena().row(usize::try_from(range).ok()?);
        let runs = row.draw(range as u32)?;
        (runs.count[0] > 0).then(|| Lies {
            mesh: range,
            format: row.format(range as u32) as u8,
            count: runs.count[0],
            first: runs.first[0] as u32,
            base: runs.base as u32,
        })
    }

    /// The sphere of `slot` as a caster is taken by: one whose place nobody knows is in every view.
    fn sphere(&mut self, p: &Pass, slot: usize) -> [f32; 4] {
        let s = Self::stored(p, slot);
        if s[3].is_finite() && s[3] > 0.0 && s[..3].iter().all(|x| x.is_finite()) {
            return s;
        }
        self.head.counts.degenerate += 1;
        [0.0, 0.0, 0.0, NEVER_CULL]
    }

    /// The last sphere written for `slot`, whoever has it.
    fn stored(p: &Pass, slot: usize) -> [f32; 4] {
        // SAFETY: a slot there is; whoever calls with `p` vouches for its columns.
        unsafe { (*p.columns).cast_sphere.add(slot).read() }
    }

    fn casts(p: &Pass, slot: usize) -> bool {
        // SAFETY: as above.
        unsafe { (*p.columns).cast_ok.add(slot).read() != 0 }
    }

    fn cloth(p: &Pass, slot: usize) -> bool {
        // SAFETY: as above.
        unsafe { p.cloth.add(slot).read() != 0 }
    }

    fn skinned(p: &Pass, slot: usize) -> bool {
        // SAFETY: as above.
        unsafe { p.bone.add(slot).read() >= 0 }
    }

    /// Was the cloth in `slot` measured to move lately?
    fn sways(p: &Pass, slot: usize) -> bool {
        // SAFETY: as above.
        Self::cloth(p, slot) && p.turn.wrapping_sub(unsafe { p.cloth_moved.add(slot).read() }) <= CLOTH_HOLD
    }

    /// Did the last build of `slot`'s record move something, in the last frame or in this?
    fn turned(&self, p: &Pass, slot: usize) -> bool {
        // SAFETY: as above.
        let (moved, at) =
            unsafe { ((*p.columns).cast_moved_at.add(slot).read(), (*self.of.seats.gate.add(slot)).rec_frame.load(Relaxed)) };
        moved == at && (at == p.turn.wrapping_sub(1) || at == p.turn)
    }

    /// Whom `part` is of: the creature it belongs to, or the root of its object.
    fn owner(&self, part: usize) -> (i32, bool) {
        let s = &self.of.scene;
        // SAFETY: a part there is, and an id the table calls valid names a row.
        unsafe {
            let valid = |id: u32| (*s.objects).valid(id).then_some((id & INDEX_MASK) as usize);
            let Some(own) = valid(s.part_obj.add(part).read()) else { return (-1, false) };
            let mut at = Some(own);
            for _ in 0..HOPS {
                let Some(o) = at else { break };
                if s.obj_flags.add(o).read() & FLAG_CREATURE != 0 {
                    return (o as i32, true);
                }
                at = valid(s.obj_attach.add(o).read());
            }
            (s.root(own) as i32, false)
        }
    }

    /// What `slot` casts, whether or not it may; `None` for one that has nothing to cast.
    fn facts(&mut self, p: &Pass, slot: usize) -> Option<Facts> {
        // SAFETY: a slot there is; whoever calls with `p` vouches for its columns.
        let (held, cls, feature, slots, coverage, faded) = unsafe {
            let c = &*p.columns;
            (
                p.held.add(slot).read(),
                c.cls.add(slot).read(),
                (*c.feat.add(slot))[0] as i32,
                p.slots.add(slot).read(),
                p.coverage.add(slot).read() != 0,
                c.cast_faded.add(slot).read() != 0,
            )
        };
        if held == 0 || cls > BLENDED {
            return None;
        }
        let skinned = Self::skinned(p, slot);
        let feature = if skinned && feature < CONTENT { SKIN } else { feature };
        let does = p.traits_of(feature);
        let blended = cls == BLENDED;
        let casts = does & if blended { traits::CASTS_BLENDED } else { traits::CASTS } != 0;
        let content = if casts { u16::try_from(feature).unwrap_or(0) } else { 0 };
        if blended && skinned && content == 0 {
            return None;
        }
        let sphere = self.sphere(p, slot);
        // Nobody sits there: it has no mesh either.
        let part = self.part(slot)?;
        Some(Facts {
            sphere,
            part,
            recipe: self.recipe(slot),
            content,
            cls,
            faded: !blended && faded,
            coverage: cls == CUTOUT && coverage && does & traits::CUTS == 0,
            env: slots & ENV_SLOT != 0,
            skinned,
            cloth: Self::sways(p, slot),
            turned: self.turned(p, slot),
        })
    }
}

#[cfg(test)]
mod churn_tests;
#[cfg(test)]
mod tests;

impl Counts {
    pub const fn none() -> Self {
        // SAFETY: numbers, for which all zeros is a value.
        let none: Self = unsafe { core::mem::zeroed() };
        Self { turned_most_slot: -1, ..none }
    }
}
