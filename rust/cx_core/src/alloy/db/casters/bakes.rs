//! Which views of the shadow maps a frame bakes: the sun's cascades ([`sun`]), the cubes of the lights nearby ([`cubes`]) and the
//! view the rain falls by ([`cover`]). What each layer was baked by is kept, and it is baked again when that says nothing true any more.
//!
//! A view that is to be baked is queued; whoever records the frame draws the queue. A layer nobody has to draw into is only cleared,
//! which the caller does at once ([`Ask::clear`]).

use super::{Casters, Kept};
use crate::alloy::async_jobs::jobs_lod::mesh_lod_shadow_thresholds;
use crate::alloy::pass::lighting::caster_pass::{caster_in_fit, caster_staging_stamp_matches_prev};
use crate::alloy::pass::lighting::types::{CASTER_MAX_CASCADES, CASTER_MAX_CUBES, CASTER_WHY_LEN, CasterStagingStamp as Stamp};

pub mod cover;
pub mod cubes;
pub mod sun;

pub const CASCADES: usize = CASTER_MAX_CASCADES;
pub const CUBES: usize = CASTER_MAX_CUBES;
/// Balls round what moves near a light, which the receiver asks before it looks into the light's page.
pub const BALLS: usize = 16;
/// Views of a frame. Past that one is refused, and its map stands down for the frame.
pub const QUEUE: usize = 1024;

/// The depth arrays.
pub mod maps {
    pub const SUN: u8 = 0;
    pub const SUN_MOVING: u8 = 1;
    pub const CUBES: u8 = 2;
    pub const CUBES_MOVING: u8 = 3;
    pub const SKY: u8 = 4;
    pub const LIGHTMAP: u8 = 5;
}

/// Who is drawn into a view.
pub mod sets {
    pub const ALL: u8 = 0;
    pub const STILL: u8 = 1;
    pub const MOVING: u8 = 2;
}

pub mod asks {
    /// Every view is baked again.
    pub const INVALIDATE: u32 = 1 << 0;
    /// The device took the frame's staging, and there is somebody in it.
    pub const STAGED: u32 = 1 << 1;
    pub const SELECTS: u32 = 1 << 2;
    /// The device has what a bake needs.
    pub const ARMED: u32 = 1 << 3;
    /// Shaders of a content pair are still being made.
    pub const PENDING: u32 = 1 << 4;
    /// What moves has maps of its own, and so has the sun.
    pub const SPLIT: u32 = 1 << 5;
    pub const SUN_SPLIT: u32 = 1 << 6;
    /// The maps of what moves are baked for a reason, and not in every frame.
    pub const EVENTS: u32 = 1 << 7;
    /// The camera left what they were culled by.
    pub const SEEN_ANEW: u32 = 1 << 8;
    /// The camera is known, so that a light it does not see is told.
    pub const CAMERA: u32 = 1 << 9;
    /// Shadows take the coarser meshes, and there are such.
    pub const DETAIL: u32 = 1 << 10;
    pub const LEVELS: u32 = 1 << 11;
}

/// What [`Ask::reserve`] answers beside 0, for no room.
pub mod reserved {
    /// The map had the room.
    pub const SAME: i32 = 1;
    /// Another map took its place. It has the cubes that are baked, and what is in the others nobody knows.
    pub const ANOTHER: i32 = 2;
}

/// What a frame bakes by, for all of its passes.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Ask {
    /// Clears a layer of a map: 1 when it did, 0 when it did not, and below 0 when the device takes no bake any more.
    pub clear: extern "C" fn(i32, i32) -> i32,
    /// Makes room for so many cubes in the map of those that stand, and says as much: see [`reserved`], and below 0 when the device takes
    /// no bake any more. It may say of cubes that they are not baked.
    pub reserve: extern "C" fn(i32) -> i32,
    /// The lights that cast, by where they are, how far they reach and who they are.
    pub light_at: *const [f32; 3],
    pub light_reach: *const f32,
    pub light_id: *const isize,
    /// 1 for one that a creature, a spell or a door carries.
    pub light_carried: *const u8,
    pub lights: i32,
    /// See [`asks`].
    pub flags: u32,
    pub frame: i32,
    /// Texels of a side of the sun's maps, of a cube's, and of one for what moves.
    pub sun_size: i32,
    pub cube_size: i32,
    pub moving_size: i32,
    pub cascades: i32,
    /// Cubes there can be, and pages for what moves.
    pub cubes: i32,
    pub pages: i32,
    /// Where the shadows are wanted, and which way the sun shines.
    pub focus: [f32; 3],
    pub sun: [f32; 3],
    pub sun_reach: f32,
    /// Cascades that may be fitted anew in a frame, 0 for all, and the first whose map of what moves may wait a frame.
    pub fits: i32,
    pub sun_full: i32,
    /// A bit for each cascade that grass casts into.
    pub grass: u32,
    /// How far a light may be, 0 for any, and what lies nearer to one than this casts nothing: of what stands always, and of what moves
    /// where the light moves too.
    pub cube_reach: f32,
    pub near: f32,
    /// Frames a cube takes to come and go, and how many cubes are held back for those that go.
    pub fade: i32,
    pub fade_cubes: i32,
    /// Lights whose movers cast, by their rank, those of them whose pages do not wait, and cubes baked in a frame, 0 for all.
    pub ranks: i32,
    pub full: i32,
    pub most_cubes: i32,
    /// Frames a caster that stopped is still held to move.
    pub hold: i32,
    /// Where the coarser meshes begin.
    pub px1: f32,
    pub px2: f32,
    pub bias: f32,
    pub eye: [f32; 3],
    pub look_at: [f32; 3],
    pub fovy: f32,
    pub aspect: f32,
    pub eye_near: f32,
    pub eye_far: f32,
}

impl Ask {
    fn has(&self, flag: u32) -> bool {
        self.flags & flag != 0
    }
}

/// A view as the shaders read it.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Seen {
    pub vp: [f32; 16],
    pub focus: [f32; 3],
    pub reach: f32,
    pub dir: [f32; 3],
    pub along: f32,
    /// 1 when who casts on nothing the camera sees is left out, and 1 for a light's.
    pub receiver: f32,
    pub point: f32,
    pub set: f32,
    pub layer: f32,
    pub lod1: f32,
    pub lod2: f32,
    pub spare: [f32; 2],
}

/// Where a view of the queue is baked to.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Target {
    pub size: i32,
    pub layer: i32,
    pub map: u8,
    pub set: u8,
}

/// A view to be baked.
#[derive(Clone, Copy)]
pub(super) struct View<'a> {
    pub map: u8,
    pub size: i32,
    pub layer: i32,
    pub vp: &'a [f32; 16],
    pub dir: [f32; 3],
    pub focus: [f32; 3],
    pub reach: f32,
    pub margin: f32,
    pub point: bool,
    pub set: u8,
    pub receiver: bool,
    pub detail: bool,
}

/// A cube of a map, for its faces.
#[derive(Clone, Copy)]
pub(super) struct Face {
    pub map: u8,
    pub size: i32,
    pub cube: i32,
    pub at: [f32; 3],
    pub near: f32,
    pub far: f32,
    pub set: u8,
    pub receiver: bool,
}

/// What of the shadow maps the lit stage reads, a row to a cascade or a cube.
#[repr(C)]
pub struct Lit {
    pub cascade_vp: [[f32; 16]; CASCADES],
    /// Metres of a texel, of the depth, and of the fit.
    pub cascade_texel: [f32; CASCADES],
    pub cascade_range: [f32; CASCADES],
    pub cascade_fit: [f32; CASCADES],
    /// 1 where what moves has a map to be read.
    pub cascade_moving: [f32; CASCADES],
    /// Where the light was and how far it reached when its cube was baked, and who it is.
    pub cube: [[f32; 4]; CUBES],
    pub cube_id: [isize; CUBES],
    /// The page of what moves plus 1, 0 for none.
    pub cube_page: [f32; CUBES],
    /// The near plane that page was baked with.
    pub cube_near: [f32; CUBES],
    pub cube_fade: [f32; CUBES],
    /// Round what moves near the light; one of a radius below 0 is none.
    pub balls: [[f32; 4]; CUBES * BALLS],
}

/// A cascade, and what its maps were baked by.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Cascade {
    pub key: [f32; 16],
    pub moving_key: [f32; 16],
    /// The centre it is fitted round.
    pub centre: [f32; 3],
    /// How it was looked at in frame `at`.
    pub dir: [f32; 3],
    pub radius: f32,
    pub size: i32,
    pub at: i32,
    /// Bakes within the window.
    pub often: i32,
    pub up_x: u8,
    pub baked: u8,
    /// Somebody came or went in it in the last frame.
    pub event: u8,
    pub fitted: u8,
    /// Its map has what moves too; and it is to, for it is baked so often that two maps cost more than one.
    pub key_combined: u8,
    pub combined: u8,
    pub moving_baked: u8,
}

/// A cube, and what it was baked by.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Cube {
    /// The light, 0 for none.
    pub id: isize,
    pub at: [f32; 3],
    pub far: f32,
    /// Where the light was last, and the last two frames it moved in.
    pub was_at: [f32; 3],
    pub moved_at: i32,
    pub moved_before: i32,
    pub fade: f32,
    /// The frame its still ones were baked in, below 0 for none that counts.
    pub baked_at: i32,
    /// The page of what moves near it, below 0 for none.
    pub page: i32,
    pub baked: u8,
    /// Somebody came or went near it in the last frame.
    pub event: u8,
    /// Frames in a row its bake was put off.
    pub held: u8,
    /// Its light moves: the cube is empty, and all is in the page.
    pub roams: u8,
    /// No page was left: what moves is in the cube.
    pub combined: u8,
}

/// Six faces of what moves near one light.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Page {
    /// Its cube, below 0 for none.
    pub cube: i32,
    /// The faces somebody was in in the last frame.
    pub faces: i32,
    /// The near plane of the last whole bake, whomever it was for.
    pub near: f32,
    pub held: u8,
    pub baked: u8,
}

/// The view the rain falls by.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Cover {
    /// All zeros while it is not to be read.
    pub vp: [f32; 16],
    pub key: [f32; 16],
    pub centre: [f32; 3],
    /// The frame it was last good in, and last baked.
    pub at: i32,
    pub baked_at: i32,
    pub baked: u8,
    pub fitted: u8,
    pub up_x: u8,
    /// Somebody came since the last bake.
    pub came: u8,
}

/// Since the last period line; the last four since the start.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tally {
    /// Bakes of the sun and of the cubes by why: all are, its key, somebody moved.
    pub why: [i64; CASTER_WHY_LEN],
    pub baked: i64,
    pub stood: i64,
    pub unseen: i64,
    pub held: i64,
    pub roamed: i64,
    pub turnovers: i64,
    pub pages: i64,
    pub faces: i64,
    pub pages_held: i64,
    pub lights: i64,
    pub sun_baked: i64,
    pub sun_stood: i64,
    pub sun_moving: i64,
    pub sun_moving_held: i64,
    /// Somebody who only moves was in the fit; and an event was followed by nothing, for the sun and for a cube.
    pub sun_hits: i64,
    pub sun_tails: i64,
    pub cube_tails: i64,
    pub by_cascade: [i64; CASCADES],
    pub covers: i64,
    pub covers_held: i64,
    pub hot_cubes: i64,
    pub hot_balls: i64,
    pub hot_within: i64,
    pub hot_roams: i64,
}

/// The numbers of the maps. C# reads all of them, and writes what the frame around the passes does.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Shown {
    /// Views of the queue, and all that were asked for in the frame.
    pub queued: i32,
    pub views: i32,
    /// How many can be read, and since which frame.
    pub cascades: i32,
    pub cubes: i32,
    pub cascades_at: i32,
    pub cubes_at: i32,
    /// Moves with every writing of [`Lit::balls`].
    pub balls: i32,
    /// Frames of the window that bakes are counted in.
    pub window: i32,
    pub focus: [f32; 3],
    /// What the cubes were baked with for [`Ask::near`].
    pub near: f32,
    pub up_x: u8,
    /// A view was refused, for the queue was full.
    pub full: u8,
    /// The passes that ran in this frame, and those that came to their end.
    pub sun_ran: u8,
    pub sun_whole: u8,
    pub cubes_ran: u8,
    pub cubes_whole: u8,
    pub tally: Tally,
}

/// What a bake went by in the frame before, so that this one can tell whether it changed.
#[derive(Default)]
struct Before {
    sun: Stamp,
    cubes: Stamp,
    /// The last frame whose views were recorded, below 0 for none.
    recorded: i32,
}

pub(super) struct Bakes {
    /// The device refused in the middle of a pass, and is asked no more in it.
    refused: bool,
    /// The cubes that were told of the frame's events, a bit each.
    heard: u64,
    pub shown: Kept<Shown>,
    pub lit: Kept<Lit>,
    pub cascade: Kept<[Cascade]>,
    pub cube: Kept<[Cube]>,
    pub page: Kept<[Page]>,
    pub cover: Kept<Cover>,
    pub seen: Kept<[Seen]>,
    pub target: Kept<[Target]>,
    before: Before,
}

/// Where C# reads and writes the maps' numbers.
#[repr(C)]
pub struct BakesView {
    pub shown: *mut Shown,
    pub cascade_vp: *mut [f32; 16],
    pub cascade_texel: *mut f32,
    pub cascade_range: *mut f32,
    pub cascade_fit: *mut f32,
    pub cascade_moving: *mut f32,
    pub cube_lit: *mut [f32; 4],
    pub cube_id: *mut isize,
    pub cube_page: *mut f32,
    pub cube_near: *mut f32,
    pub cube_fade: *mut f32,
    pub balls: *mut [f32; 4],
    pub cascade: *mut Cascade,
    pub cube: *mut Cube,
    pub page: *mut Page,
    pub cover: *mut Cover,
    pub seen: *const Seen,
    pub target: *const Target,
    pub cascades_most: i32,
    pub cubes_most: i32,
    pub balls_most: i32,
    pub views_most: i32,
}

/// A bit each in [`Bakes::heard`].
const _: () = assert!(CUBES <= u64::BITS as usize);

/// Six bits, or as many as there are faces.
pub(super) const FACES: i32 = 6;

impl Shown {
    fn none() -> Self {
        Self { cascades_at: -1, cubes_at: -1, ..Self::default() }
    }
}

impl Bakes {
    pub fn new() -> Self {
        // SAFETY: rows of numbers, for which all zeros is a value.
        let (lit, seen, target) = unsafe { (Kept::<Lit>::zeros(), Kept::zeroed(QUEUE), Kept::zeroed(QUEUE)) };
        Self {
            refused: false,
            heard: 0,
            shown: Kept::new(Shown::none()),
            lit,
            cascade: Kept::all(Cascade::default(), CASCADES),
            cube: Kept::all(Cube { page: -1, baked_at: -1, ..Cube::default() }, CUBES),
            page: Kept::all(Page { cube: -1, ..Page::default() }, CUBES),
            cover: Kept::new(Cover { at: -1, ..Cover::default() }),
            seen,
            target,
            before: Before { recorded: -1, ..Before::default() },
        }
    }

    pub fn view(&self) -> BakesView {
        let lit = self.lit.lent();
        // SAFETY: places in a struct that is there.
        unsafe {
            BakesView {
                shown: self.shown.lent(),
                cascade_vp: (&raw mut (*lit).cascade_vp).cast(),
                cascade_texel: (&raw mut (*lit).cascade_texel).cast(),
                cascade_range: (&raw mut (*lit).cascade_range).cast(),
                cascade_fit: (&raw mut (*lit).cascade_fit).cast(),
                cascade_moving: (&raw mut (*lit).cascade_moving).cast(),
                cube_lit: (&raw mut (*lit).cube).cast(),
                cube_id: (&raw mut (*lit).cube_id).cast(),
                cube_page: (&raw mut (*lit).cube_page).cast(),
                cube_near: (&raw mut (*lit).cube_near).cast(),
                cube_fade: (&raw mut (*lit).cube_fade).cast(),
                balls: (&raw mut (*lit).balls).cast(),
                cascade: self.cascade.lent(),
                cube: self.cube.lent(),
                page: self.page.lent(),
                cover: self.cover.lent(),
                seen: self.seen.lent(),
                target: self.target.lent(),
                cascades_most: CASCADES as i32,
                cubes_most: CUBES as i32,
                balls_most: (CUBES * BALLS) as i32,
                views_most: QUEUE as i32,
            }
        }
    }

    fn clear(&mut self, a: &Ask, map: u8, layer: i32) -> bool {
        let did = (a.clear)(map.into(), layer);
        self.refused |= did < 0;
        did > 0
    }

    fn reserve(&mut self, a: &Ask, cubes: usize) -> bool {
        let did = (a.reserve)(cubes as i32);
        self.refused |= did < 0;
        if did == reserved::ANOTHER {
            // The cube of a light that moves was cleared in the map before, and is baked in neither: it is to be cleared in this one.
            self.cube.iter_mut().for_each(|c| c.roams = 0);
        }
        did > 0
    }

    /// Bakes one view: queues it, or clears its layer when nobody casts. False when nothing came of it, and it is not to be read.
    pub fn bake(&mut self, a: &Ask, v: View) -> bool {
        if !a.has(asks::STAGED) {
            return false;
        }
        self.shown.views += 1;
        if !a.has(asks::SELECTS) {
            // Nobody casts, and that is what the layer has to say.
            return self.clear(a, v.map, v.layer);
        }
        let texel = if !v.detail || !a.has(asks::DETAIL) {
            0.0
        } else if v.point {
            // The face of a cube is two wide at a distance of one.
            2.0 / v.size as f32
        } else {
            2.0 * v.reach / v.size as f32
        };
        let lod = mesh_lod_shadow_thresholds(a.has(asks::LEVELS), texel, a.px1, a.px2, a.bias);
        let k = self.shown.queued as usize;
        if !a.has(asks::ARMED) || self.refused || k >= QUEUE {
            self.shown.full = 1;
            return false;
        }
        self.seen[k] = Seen {
            vp: *v.vp,
            focus: v.focus,
            reach: v.reach,
            dir: v.dir,
            along: v.reach + v.margin,
            receiver: f32::from(u8::from(v.receiver)),
            point: f32::from(u8::from(v.point)),
            set: f32::from(v.set),
            layer: v.layer as f32,
            lod1: lod.r1,
            lod2: lod.r2,
            spare: [0.0; 2],
        };
        self.target[k] = Target { size: v.size, layer: v.layer, map: v.map, set: v.set };
        self.shown.queued += 1;
        true
    }

    /// Cube `j` lost its light: whoever takes it next takes nothing over.
    pub fn free_cube(&mut self, j: usize) {
        let c = &mut self.cube[j];
        self.shown.tally.turnovers += i64::from(c.id != 0);
        let page = core::mem::replace(&mut c.page, -1);
        (c.fade, c.id, c.baked, c.event, c.combined, c.baked_at) = (0.0, 0, 0, 0, 0, -1);
        self.free_page(page);
    }

    pub fn free_page(&mut self, page: i32) {
        if let Some(p) = usize::try_from(page).ok().and_then(|p| self.page.get_mut(p)) {
            (p.cube, p.held) = (-1, 0);
        }
    }

    pub fn free_pages(&mut self) {
        for c in &mut *self.cube {
            c.page = -1;
        }
        for p in &mut *self.page {
            p.cube = -1;
        }
    }
}

/// Something that happens to all of the maps at once.
pub mod edges {
    /// The world went away, and nothing of it is to be read.
    pub const RELEASE: u8 = 0;
    /// Another world begins: no light of the old one fades into it.
    pub const WORLD: u8 = 1;
    /// What the frame's views were recorded into is not to be read: every map is baked again.
    pub const LOST: u8 = 2;
    /// The frame was baked whole. A pass that did not run bakes everything when it runs again.
    pub const SPENT: u8 = 3;
    /// The camera left what the maps of what moves were culled by, and a pass that did not run did not hear of it.
    pub const UNSEEN: u8 = 4;
    /// The cubes are drawn at another size.
    pub const RESIZED: u8 = 5;
    /// As before the first frame. A check asks.
    pub const FORGET: u8 = 6;
}

impl Casters {
    pub fn bakes(&self) -> BakesView {
        self.bakes.view()
    }

    /// The sky as it is seen from straight above, every still caster in all its detail.
    pub fn bake_sky(&mut self, a: &Ask, vp: &[f32; 16], centre: [f32; 3], reach: f32, size: i32) -> bool {
        self.bakes.refused = false;
        let view = View {
            map: maps::SKY, size, layer: 0, vp, dir: [0.0, 0.0, -1.0], focus: centre, reach, margin: reach,
            point: false, set: sets::STILL, receiver: false, detail: false,
        };
        self.bakes.bake(a, view)
    }

    /// Cube `slot` of the lightmap's own, round a light at `at`.
    pub fn bake_lightmap(&mut self, a: &Ask, at: [f32; 3], near: f32, far: f32, size: i32, slot: i32) -> bool {
        self.bakes.refused = false;
        let cube = Face { map: maps::LIGHTMAP, size, cube: slot, at, near, far, set: sets::STILL, receiver: false };
        (0..FACES).all(|f| self.bakes.face(a, &cube, f))
    }

    pub fn edge(&mut self, what: u8) {
        let b = &mut self.bakes;
        match what {
            edges::RELEASE => {
                for c in &mut *b.cascade {
                    (c.baked, c.event, c.fitted, c.combined, c.often, c.moving_baked) = (0, 0, 0, 0, 0, 0);
                    (c.dir, c.radius, c.size, c.at, c.up_x) = ([0.0; 3], 0.0, 0, 0, 0);
                }
                for c in &mut *b.cube {
                    (c.baked, c.event, c.id, c.combined, c.baked_at) = (0, 0, 0, 0, -1);
                }
                b.free_pages();
                (b.lit.cube_page, b.lit.cascade_moving) = ([0.0; CUBES], [0.0; CASCADES]);
                (b.shown.window, b.shown.cascades, b.shown.cubes) = (0, 0, 0);
                b.before = Before { recorded: -1, ..Before::default() };
            }
            edges::WORLD => {
                for j in 0..CUBES {
                    b.free_cube(j);
                    b.cube[j].roams = 0;
                }
                for p in &mut *b.page {
                    p.baked = 0;
                }
                (b.lit.cube_page, b.shown.cubes) = ([0.0; CUBES], 0);
            }
            edges::LOST => {
                (b.shown.cascades, b.shown.cubes, b.shown.sun_whole, b.shown.cubes_whole) = (0, 0, 0, 0);
                (b.lit.cube_page, b.lit.cascade_moving) = ([0.0; CUBES], [0.0; CASCADES]);
            }
            edges::SPENT => {
                if b.shown.sun_ran == 0 {
                    for c in &mut *b.cascade {
                        (c.baked, c.moving_baked) = (0, 0);
                        (c.dir, c.radius, c.size, c.at, c.up_x) = ([0.0; 3], 0.0, 0, 0, 0);
                    }
                    b.lit.cascade_moving = [0.0; CASCADES];
                }
                if b.shown.cubes_ran == 0 {
                    for c in &mut *b.cube {
                        (c.baked, c.baked_at, c.roams) = (0, -1, 0);
                    }
                    for p in &mut *b.page {
                        (p.baked, p.held) = (0, 0);
                    }
                    b.lit.cube_page = [0.0; CUBES];
                }
            }
            edges::UNSEEN => {
                if b.shown.sun_ran == 0 {
                    for c in &mut *b.cascade {
                        c.moving_baked = 0;
                    }
                }
                if b.shown.cubes_ran == 0 {
                    for p in &mut *b.page {
                        (p.baked, p.held) = (0, 0);
                    }
                }
            }
            edges::RESIZED => {
                // It equals nothing, so the next cubes are all baked.
                b.shown.near = f32::NAN;
                for p in &mut *b.page {
                    (p.baked, p.held) = (0, 0);
                }
            }
            _ => {
                let mut new = Bakes::new();
                // Where the lists are, C# reads them.
                // What was counted since the start stays, but for why.
                new.shown.tally = Tally { why: [0; 6], ..b.shown.tally };
                (*b.shown, *b.cover, b.before) = (*new.shown, *new.cover, new.before);
                b.cascade.copy_from_slice(&new.cascade);
                b.cube.copy_from_slice(&new.cube);
                b.page.copy_from_slice(&new.page);
                core::mem::swap(&mut *b.lit, &mut *new.lit);
            }
        }
    }

    /// The frame's views were recorded, or were not to be.
    pub fn recorded(&mut self, frame: i32) {
        if frame >= 0 {
            self.bakes.before.recorded = frame;
        } else {
            self.bakes.before = Before { recorded: -1, ..Before::default() };
        }
    }

    /// The passes of the frame are done: what they went by is kept for the next, when it was `sound`: the views were queued, and the
    /// list stood.
    pub fn passed(&mut self, a: &Ask, sound: bool) {
        self.tell_cubes(a);
        let now = self.stamp(a.frame);
        let base = sound && self.steady(a);
        let b = &mut self.bakes;
        let (sun, cubes) =
            (b.shown.sun_ran != 0 && b.shown.sun_whole != 0, b.shown.cubes_ran != 0 && b.shown.cubes_whole != 0);
        let events = self.head.events > 0;
        let keep = |it: bool| if base && it { now } else { Stamp::default() };
        (b.before.sun, b.before.cubes) = (keep(sun && events), keep(cubes && events));
    }

    fn stamp(&self, frame: i32) -> Stamp {
        let h = &*self.head;
        Stamp {
            frame,
            live_gen: h.generation,
            epoch: h.epoch,
            collect: h.collect,
            list_ver: h.list,
            draws: h.staged,
            live: h.count,
            valid: 1,
            ..Stamp::default()
        }
    }

    /// The staging is of the list, and no pair's shaders are on their way.
    fn steady(&self, a: &Ask) -> bool {
        a.has(asks::STAGED)
            && !a.has(asks::INVALIDATE)
            && !a.has(asks::PENDING)
            && self.staging_stands()
    }

    /// The staging is the last frame's, word for word.
    fn unchanged(&self) -> bool {
        self.changes.records.is_empty() && !self.changes.more
    }

    fn follows(&self, was: impl Fn(&Before) -> &Stamp, frame: i32) -> bool {
        let b = &self.bakes.before;
        caster_staging_stamp_matches_prev(was(b), &self.stamp(frame), b.recorded)
    }

    /// Events the views of the still ones have to know of.
    fn still_events(&self, a: &Ask) -> usize {
        let h = &*self.head;
        self.within(if a.has(asks::STAGED) { h.still_events } else { h.events })
    }

    fn within(&self, n: i32) -> usize {
        usize::try_from(n).unwrap_or(0).min(self.slots)
    }

    /// Is somebody of `rows` in the fit round `f`?
    fn any_in(&self, rows: &[i32], f: &Fit) -> bool {
        rows.iter().any(|i| {
            let [x, y, z, r] = self.rows[*i as usize].sphere;
            f.holds(x, y, z, r)
        })
    }
}

/// The cylinder along the light that a view of the sun or of the rain sees.
#[derive(Clone, Copy)]
struct Fit {
    centre: [f32; 3],
    dir: [f32; 3],
    radius: f32,
    margin: f32,
}

impl Fit {
    #[inline(always)]
    fn holds(&self, x: f32, y: f32, z: f32, r: f32) -> bool {
        let c = self.centre;
        caster_in_fit(x - c[0], y - c[1], z - c[2], r, self.dir, self.radius, self.radius + self.margin)
    }
}

fn far2(a: [f32; 3], b: [f32; 3]) -> f32 {
    let (x, y, z) = (a[0] - b[0], a[1] - b[1], a[2] - b[2]);
    x * x + y * y + z * z
}

#[cfg(test)]
pub(super) mod tests;
