//! What is kept of a pass for the next one of its kind: the batches of what stands still, and what they were made of.
//!
//! They stand for as long as nothing they were made of moved. The pass's own terms are compared ([`Keys`]); of the parts themselves the
//! scene database says who was marked, in the order of the marks, so a pass asks about those alone. A part that was marked is kept out
//! for a while ([`super::Batches::demote`]) and drawn with what moves, or an area with one flickering lamp would be taken down in
//! every frame.

use alloc::vec;
use alloc::vec::Vec;

use super::super::box_grid::{BoxGrid, Plane};
use super::super::db_table::INDEX_MASK;
use super::super::kept::Kept;
use super::super::order::Order;
use super::super::record_table::STATIC_RING;
use super::super::seats::{Cooling, Gate};
use super::super::route::{self, Route, Routed, SOLID, WAITING, flags as asks, traits};
use super::super::stage::NEVER_CULL;
use super::{At, Batch, Batches, Built, Cursor, Pass, Source, Spread, Stretch, Task, flags, tasks};
use crate::alloy::renderer_batches::types::{CUT_TERM_COUNT, StaticWatchPod as Watch};
use crate::alloy::renderer_batches::{demote_static_step, order_watch_radix, relocate_cull_src, should_split_draws};
use core::slice::from_raw_parts as slice;
use core::sync::atomic::Ordering::Relaxed;

/// Runs that are kept: the solid ones, and the blended.
pub const BUCKETS: usize = SOLID + 1;
/// The bucket of the blended.
const BLENDED: usize = SOLID;
/// The parts that last began to dissolve before the camera or ceased to.
pub const DISSOLVED_RING: usize = 256;
/// Parts that the camera's keyhole crossed and that are kept out for the rest of the area for it; the others for a while.
const CROSSED: usize = 1024;
/// Frames a part whose textures are not there yet is kept out.
const COOLS: i32 = 120;
const NEVER: i32 = i32::MAX;

/// What a pass is made of that no part says. Two passes with the same can share what stands still.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Keys {
    /// How often all texture handles were wiped, and the textures of the world moved on the device.
    pub handles: i64,
    pub world_textures: i64,
    pub scene: u32,
    /// The switches it is drawn under, a bit for each.
    pub switches: u32,
    pub epoch: i32,
    pub still: i32,
    pub falls: i32,
    pub fluid: i32,
    /// How often the order was built from nothing.
    pub order: i32,
    pub textures: i32,
    /// How many charted copies came, and mesh levels for a range that is kept.
    pub charts: i32,
    pub levels: i32,
    pub ghost: f32,
    /// How high the mirror is, 0 for no mirror.
    pub mirror: f32,
    pub area: AreaKeys,
    pub view: ViewKeys,
}

/// The same, for what stands still in the whole area.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AreaKeys {
    pub seats: i32,
    /// How often the still ones were sorted.
    pub order: i32,
}

/// ... and for what stands still where the camera looks, who has to look there still.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ViewKeys {
    pub seats: i32,
    pub tenancy: i32,
    /// The build of the visible set. It is the route's to say.
    pub visible: i32,
    /// The root object of the player's own body.
    pub player: i32,
    pub scale: f32,
    pub px1: f32,
    pub px2: f32,
    pub bias: f32,
    pub char_px1: f32,
    pub char_px2: f32,
    pub switches: u32,
}

/// Clocks of what moves parts without marking them, or marks them behind them.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Clocks {
    /// The number of the last part in the ring of those that began to dissolve or ceased to.
    pub dissolve: i32,
    /// The detail models that objects show.
    pub shown: i32,
    pub wet: i32,
    pub bobs: i32,
}

/// The scene database's clocks.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Marks {
    parts: i64,
    objects: i64,
    still_parts: i64,
    still_objects: i64,
}

/// An object whose parts are kept.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Owner {
    pub object: i32,
    /// Whom it rides.
    pub root: i32,
    pub id: u32,
    pub shown: u8,
}

/// A draw that takes baked light.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Charted {
    pub slot: i32,
    pub range: i32,
    pub count: i32,
}

/// The batches of a run as they were taken down, counted from its own first draw and batch.
#[derive(Default)]
pub(super) struct Bucket {
    batch: Vec<Batch>,
    slot: Vec<i32>,
    source: Vec<Source>,
    /// By draw, the level it was counted with.
    level: Vec<u8>,
    charted: Vec<Charted>,
    chart_triangles: i64,
    triangles: [i64; 3],
    spread: Option<Spread>,
    cull_cuts: i64,
    two_sided: i64,
    gobs: i64,
    fading: i64,
    by: [i64; CUT_TERM_COUNT],
    /// The draw and the batch it began at when it was last drawn.
    at: (usize, usize),
}

/// One of the passes of a frame that are kept.
pub(super) struct KeptPass {
    valid: bool,
    /// It is of the whole area, not of one view.
    area: bool,
    /// The solid that wait are named, and so are the blended.
    named: bool,
    blended: bool,
    named_blended: bool,
    keys: Keys,
    clocks: Clocks,
    marks: Marks,
    eye: [f32; 3],
    planes: [Plane; 6],
    /// Where the last pass of its kind looked from, kept or not.
    last_view: Option<([f32; 3], [Plane; 6])>,
    /// What was routed beside it.
    routed: i32,
    build: i32,
    solid: i32,
    /// By part.
    watch: Vec<Watch>,
    owner: Vec<Owner>,
    waiting: Vec<i32>,
    waiting_blended: Vec<i32>,
    /// By slot: who is kept, and who of them dissolved. By object: whose parts are.
    mask: Kept<[u64]>,
    dissolved: Vec<u64>,
    owners: Vec<u64>,
    bucket: [Bucket; BUCKETS],
}

impl KeptPass {
    pub(super) fn new(slots: usize, objects: usize) -> Self {
        Self {
            valid: false,
            area: false,
            named: false,
            blended: false,
            named_blended: false,
            keys: Keys::default(),
            clocks: Clocks::default(),
            marks: Marks::default(),
            eye: [0.0; 3],
            planes: [Plane::default(); 6],
            last_view: None,
            routed: 0,
            build: 0,
            solid: 0,
            watch: Vec::new(),
            owner: Vec::new(),
            waiting: Vec::new(),
            waiting_blended: Vec::new(),
            mask: Kept::all(0, slots.div_ceil(64)),
            dissolved: vec![0; slots.div_ceil(64)],
            owners: vec![0; objects.div_ceil(64)],
            bucket: Default::default(),
        }
    }

    pub(super) fn mask(&self) -> *const u64 {
        self.mask.lent()
    }

    /// The parts and the objects it watches, if it stands.
    pub(super) fn watched(&self) -> (&[Watch], &[Owner]) {
        if self.valid { (&self.watch, &self.owner) } else { (&[], &[]) }
    }

    /// How many slots it has.
    pub(super) fn seats(&self) -> usize {
        self.mask.iter().map(|w| w.count_ones() as usize).sum()
    }

    /// The draws of the runs that are not blended, and of all.
    fn drawn(&self, b: usize) -> usize {
        self.bucket[b].slot.len()
    }
}

/// What a pass is to what is kept.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Turn {
    /// Nothing is kept of it.
    Whole,
    /// It is laid between what is kept.
    Again(usize),
    /// It is taken down, for the area or for its view.
    Taking { kept: usize, area: bool },
}

/// What is kept beside the two passes.
pub(super) struct Desk {
    pub(super) turn: Turn,
    builds: i32,
    /// The build of the visible set that the pass was routed with.
    visible: i32,
    /// The scene and the area that parts are kept out of the kept passes for, and since when.
    scene: u32,
    area: u64,
    tracked: bool,
    since: (i64, i64),
    /// How many seats any pass can have kept out: the most that were ever handed out.
    seats: usize,
    /// By object, the search that last saw it.
    seen: Vec<u32>,
    search: u32,
    /// What the last taking down came to, until C# has asked for charted copies.
    fresh: Option<(usize, (i64, i64))>,
    // lists that keep their room
    watch: Vec<Watch>,
    owner: Vec<Owner>,
    retry: Vec<i32>,
    work: Vec<u64>,
}

impl Desk {
    pub(super) fn new(objects: usize) -> Self {
        Self {
            turn: Turn::Whole,
            builds: 0,
            visible: 0,
            scene: 0,
            area: 0,
            tracked: false,
            since: (0, 0),
            seats: 0,
            seen: vec![0; objects],
            search: 0,
            fresh: None,
            watch: Vec::new(),
            owner: Vec::new(),
            retry: Vec::new(),
            work: Vec::new(),
        }
    }

    /// A number no object was seen under yet.
    fn next_search(&mut self) -> u32 {
        self.search = self.search.wrapping_add(1);
        if self.search == 0 {
            self.seen.fill(0);
            self.search = 1;
        }
        self.search
    }
}

/// How a pass was answered.
pub mod answers {
    /// What is kept does not stand, or there is nothing: [`super::super::Batches::whole`] is next.
    pub const NO: i32 = 0;
    /// It stands, and the rest is routed.
    pub const KEPT: i32 = 1;
    /// It does not stand, and the visible set was brought up to date for the answer.
    pub const PREPARED: i32 = 2;
}

#[inline]
fn has(words: &[u64], i: usize) -> bool {
    words.get(i / 64).is_some_and(|w| w >> (i % 64) & 1 != 0)
}

#[inline]
fn set(words: &mut [u64], i: usize) {
    if let Some(w) = words.get_mut(i / 64) {
        *w |= 1 << (i % 64);
    }
}

/// Do the planes lie as `was` did, near `eye`?
fn same_planes(now: &[Plane; 6], was: &[Plane; 6], eye: &[f32; 3]) -> bool {
    let inside = |p: &Plane, at: [f32; 3]| p.normal[0] * at[0] + p.normal[1] * at[1] + p.normal[2] * at[2] + p.offset;
    let near = |k: usize| {
        let mut at = *eye;
        at[k] += 1.0;
        at
    };
    now.iter().zip(was).all(|(a, b)| {
        let (here, there) = (inside(a, *eye), inside(b, *eye));
        let turned = [0, 1, 2].map(|k| (inside(a, near(k)) - here) - (inside(b, near(k)) - there));
        // written so that no number is the same
        !((here - there).abs() > 0.05 || turned[0] * turned[0] + turned[1] * turned[1] + turned[2] * turned[2] > 1e-5)
    })
}

fn same_eye(a: &[f32; 3], b: &[f32; 3]) -> bool {
    let d = [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    d[0] * d[0] + d[1] * d[1] + d[2] * d[2] <= 1e-8
}

impl Batches {
    /// Routes what is not kept of the pass, if what is kept of the last one of its kind stands; `did` is what came of it. One of
    /// [`answers`].
    ///
    /// # Safety
    /// As [`Route::pass`], of the route's pass at `p`; the rest of `p` is as [`Pass`] says.
    pub unsafe fn again(&mut self, p: &Pass, route: &mut Route, order: &Order, grid: &mut BoxGrid, did: &mut Routed) -> i32 {
        *did = Routed::nothing();
        self.desk.turn = Turn::Whole;
        let Some(at) = usize::try_from(p.kept).ok().filter(|&k| k < 2 && !p.has(flags::BARE)) else { return answers::NO };
        // SAFETY: as said.
        unsafe {
            let mut asked = self.asked(p);
            let want = p.has(flags::AREA);
            let k = &self.kept[at];
            // one of the whole area whose movers are all named walks no visible set
            let named = want && k.area && k.named;
            if named && p.has(flags::STALE) {
                return answers::NO;
            }
            let mut prepared = false;
            // whether one of a view stands hangs on when the visible set was built
            if k.valid && !named && !want && !k.area {
                did.built = route.prepare(&asked, order, grid).into();
                prepared = true;
            }
            let built = (*route.visible().books()).built;
            if p.has(flags::HUNG) || !self.stands(p, &asked, at, built) {
                return if prepared { answers::PREPARED } else { answers::NO };
            }
            let k = &self.kept[at];
            let mut also = |so: bool, what: u32| asked.flags |= if so { what } else { 0 };
            also(true, asks::KEPT);
            also(!named && !prepared, asks::PREPARE);
            also(k.area, asks::AREA);
            also(k.area && k.named, asks::NAMED);
            also(k.blended, asks::KEPT_BLENDED);
            also(k.blended && k.named_blended, asks::NAMED_BLENDED);
            (asked.kept, asked.kept_count) = (k.mask(), k.solid);
            (asked.waiting, asked.waiting_count) = (k.waiting.as_ptr(), k.waiting.len() as i32);
            (asked.waiting_blended, asked.waiting_blended_count) = (k.waiting_blended.as_ptr(), k.waiting_blended.len() as i32);
            let was = did.built;
            *did = route.pass(&asked, order, grid);
            did.built |= was;
            self.kept[at].routed = did.count;
            (self.did, self.desk.turn) = (*did, Turn::Again(at));
        }
        answers::KEPT
    }

    /// Routes all of the pass, whose still parts are to be taken down if it is one that is kept; `prepared` when [`Self::again`] has
    /// brought the visible set up to date.
    ///
    /// # Safety
    /// As [`Self::again`].
    pub unsafe fn whole(&mut self, p: &Pass, prepared: bool, route: &mut Route, order: &Order, grid: &mut BoxGrid, did: &mut Routed) {
        self.desk.turn = Turn::Whole;
        // SAFETY: as said.
        unsafe {
            let r = &*p.route;
            let settled = !p.has(flags::UNSETTLED) && !p.has(flags::CHARTING);
            if let Some(at) = usize::try_from(p.kept).ok().filter(|&k| k < 2) {
                let (bare, want) = (p.has(flags::BARE), p.has(flags::AREA));
                let k = &mut self.kept[at];
                let same = k.last_view.is_some_and(|(eye, planes)| same_eye(&r.eye, &eye) && same_planes(&r.planes, &planes, &r.eye));
                k.last_view = Some((r.eye, r.planes));
                let area = !bare && want && settled;
                if area || !want && !bare && same {
                    self.desk.turn = Turn::Taking { kept: at, area };
                } else if !bare {
                    k.valid = false;
                }
                // a preview or a reflection must not let go of who is kept out in the main scene
                self.desk.tracked = area && self.desk.scene == r.scene && self.desk.area == p.area;
                if area && !self.desk.tracked {
                    let marks = self.marks();
                    (self.desk.scene, self.desk.area) = (r.scene, p.area);
                    self.desk.since = (marks.parts, marks.objects);
                    self.let_in();
                }
            }
            let mut asked = self.asked(p);
            if !prepared {
                asked.flags |= asks::PREPARE;
            }
            if let Turn::Taking { area, .. } = self.desk.turn {
                asked.flags |= asks::TAKE | if area { asks::AREA } else { 0 };
            }
            *did = route.pass(&asked, order, grid);
            self.did = *did;
            self.desk.visible = (*route.visible().books()).built;
        }
    }

    /// Nobody is kept out. Seats behind the last that was handed out have never been, and their pages stay untouched.
    fn let_in(&mut self) {
        for i in 0..self.desk.seats {
            self.gate(i).cool(Cooling::default());
        }
    }

    fn gate(&self, i: usize) -> &Gate {
        assert!(i < self.slots);
        // SAFETY: the seats have a gate for each slot there can be, which is of atomics.
        unsafe { &*self.seats.gate.add(i) }
    }

    /// The route's pass as C# has it, with what only this knows.
    ///
    /// # Safety
    /// As [`Self::again`].
    unsafe fn asked(&mut self, p: &Pass) -> route::Pass {
        // SAFETY: as said.
        let (mut r, high) = unsafe { (*p.route, (*self.seats.books).high.load(Relaxed)) };
        self.desk.seats = self.desk.seats.max(usize::try_from(high).unwrap_or(0).min(self.slots));
        (r.part_clock, r.object_clock) = self.desk.since;
        r.flags |= if self.desk.tracked { asks::TRACKED } else { 0 } | if p.has(flags::STALE) { asks::STALE } else { 0 };
        r
    }

    fn marks(&self) -> Marks {
        // SAFETY: the scene's tables live as long as this.
        let (parts, objects) = unsafe { ((*self.scene.db.parts).head(), (*self.scene.db.objects).head()) };
        Marks { parts: parts.mark, objects: objects.mark, still_parts: parts.static_mark, still_objects: objects.static_mark }
    }

    /// Keeps the part in slot `i` out for a while; for the rest of the area when it was before.
    fn demote(&mut self, i: usize, frame: i32) {
        let Some(tenancy) = self.tenancy(i) else { return };
        let was = self.gate(i).cooling();
        let now = demote_static_step(was.enroll, was.strikes, tenancy, frame);
        self.gate(i).cool(Cooling { enroll: now.enroll, until: now.until, strikes: now.strikes });
    }

    /// The same for the rest of the area at once, so that a walk under roofs does not take the same tiles in and out.
    fn demote_for_good(&mut self, i: usize) {
        let Some(tenancy) = self.tenancy(i) else { return };
        self.gate(i).cool(Cooling { enroll: tenancy, until: NEVER, strikes: 2 });
    }

    fn tenancy(&self, i: usize) -> Option<i32> {
        (i < self.slots).then(|| self.gate(i).enroll.load(Relaxed))
    }

    /// Does the keyhole cut the part in slot `i` when it is before the camera?
    ///
    /// # Safety
    /// A slot of the tables.
    unsafe fn can_dissolve(&self, r: &route::Pass, i: usize) -> bool {
        // SAFETY: as said, and a feature there is a byte for.
        unsafe {
            let feature = (*(*r.columns).feat.add(i))[0] as i32;
            let whole = (0..r.features).contains(&feature) && r.traits.add(feature as usize).read() & traits::WHOLE != 0;
            r.lit.add(i).read() != 0 && !whole
        }
    }

    /// Does everything stand that `at` was made of? Who does not is kept out, so all of them are looked for.
    ///
    /// # Safety
    /// As [`Self::again`].
    unsafe fn stands(&mut self, p: &Pass, r: &route::Pass, at: usize, visible: i32) -> bool {
        let k = &self.kept[at];
        let (now, was) = (&p.keys, &k.keys);
        let view = ViewKeys { visible, ..now.view };
        let same = Keys { area: was.area, view: was.view, ..*now } == *was
            && if k.area {
                now.area == was.area
            } else {
                view == was.view && same_eye(&r.eye, &k.eye) && same_planes(&r.planes, &k.planes, &r.eye)
            };
        if !k.valid || k.area != p.has(flags::AREA) || !same || p.has(flags::UNSETTLED) || p.has(flags::CHARTING) {
            return false;
        }
        let marks = self.marks();
        // SAFETY: as said.
        unsafe {
            let owners = !self.owners_stand(p, r, at, &marks);
            let parts = !self.parts_stand(p, r, at, &marks);
            if owners || parts {
                return false;
            }
        }
        let k = &mut self.kept[at];
        k.marks = marks;
        k.clocks.dissolve = p.clocks.dissolve;
        if r.has(asks::ANY_WET) {
            k.clocks.wet = p.clocks.wet;
        }
        if r.has(asks::ANY_BOBS) {
            k.clocks.bobs = p.clocks.bobs;
        }
        k.clocks.shown = p.clocks.shown;
        true
    }

    /// Whether every object whose parts are kept is as it was.
    ///
    /// # Safety
    /// As [`Self::again`].
    unsafe fn owners_stand(&mut self, p: &Pass, r: &route::Pass, at: usize, marks: &Marks) -> bool {
        let k = &self.kept[at];
        let db = self.scene.db;
        let shown = p.clocks.shown != k.clocks.shown;
        let wet = r.has(asks::ANY_WET) && p.clocks.wet != k.clocks.wet;
        let bobs = r.has(asks::ANY_BOBS) && p.clocks.bobs != k.clocks.bobs;
        let unseen = p.has(flags::UNSEEN);
        let behind = marks.still_objects.wrapping_sub(k.marks.still_objects);
        let search = self.desk.next_search();
        let (mut first, mut many) = (None, false);
        let seen = &mut self.desk.seen;
        let mut dirty = |o: usize| {
            many |= first.is_some_and(|f| f != o);
            first = first.or(Some(o));
            seen[o] = search;
        };
        // SAFETY: an owner is an object that lived when it was taken down, and so is whom it rode.
        unsafe {
            let objects = &*db.objects;
            if shown || wet || bobs || unseen || behind as u64 > STATIC_RING as u64 {
                for w in &k.owner {
                    let (o, root) = (w.object as usize, w.root as usize);
                    let dimmed = || {
                        let u = db.obj_unseen.add(root).read();
                        u.amount != 0.0 || u.on != 0
                    };
                    if !objects.valid(w.id)
                        || shown && db.obj_lod_shown.add(o).read() != w.shown
                        || behind != 0 && objects.marked_at(o) > k.marks.objects
                        || wet && r.wet.add(root).read() != 0
                        || bobs && r.bobs.add(root).read() != 0
                        || unseen && dimmed()
                    {
                        dirty(o);
                    }
                }
            } else {
                for n in 1..=behind {
                    let row = objects.static_at(k.marks.still_objects.wrapping_add(n));
                    if let Some(o) = row.filter(|&o| has(&k.owners, o)) {
                        dirty(o);
                    }
                }
            }
        }
        let Some(first) = first else { return true };
        // a change to many objects must not look through all parts for each of them
        for w in 0..self.kept[at].watch.len() {
            let Watch { part, slot, .. } = self.kept[at].watch[w];
            // SAFETY: a part that lived when it was taken down is one of the scene's rows.
            let o = unsafe { db.part_obj.add(part as usize).read() & INDEX_MASK } as usize;
            if o == first || many && self.desk.seen.get(o) == Some(&search) {
                self.demote(slot as usize, r.frame);
            }
        }
        false
    }

    /// Whether every part that is kept is as it was.
    ///
    /// # Safety
    /// As [`Self::again`].
    unsafe fn parts_stand(&mut self, p: &Pass, r: &route::Pass, at: usize, marks: &Marks) -> bool {
        let k = &self.kept[at];
        let was = (k.marks, k.clocks.dissolve);
        let moved = marks.still_parts.wrapping_sub(was.0.still_parts) as u64;
        let crossed = p.clocks.dissolve.wrapping_sub(was.1) as u32;
        let mut out = k.waiting.len();
        let mut stands = true;
        // SAFETY: as said; a part is compared with how many there are, and a slot is one that is kept.
        unsafe {
            let parts = &*self.scene.db.parts;
            if moved <= STATIC_RING as u64 && crossed <= DISSOLVED_RING as u32 {
                for n in 1..=moved {
                    let Some(part) = parts.static_at(was.0.still_parts.wrapping_add(n as i64)) else { continue };
                    if let Some(i) = self.kept_slot(at, part) {
                        self.demote(i, r.frame);
                        stands = false;
                    }
                }
                for n in 1..=crossed {
                    let ring = was.1.wrapping_add(n as i32) as usize % DISSOLVED_RING;
                    let Ok(part) = usize::try_from(p.dissolved.add(ring).read()) else { continue };
                    let Some(i) = self.kept_slot(at, part) else { continue };
                    let now = self.scene.part_dissolve.add(part).read() < 1.0;
                    if now != has(&self.kept[at].dissolved, i) && self.can_dissolve(r, i) {
                        self.crossed(i, &mut out, r.frame);
                        stands = false;
                    }
                }
                return stands;
            }
            // further behind than the rings go
            for w in 0..self.kept[at].watch.len() {
                let Watch { slot, part, dissolve_lt1, can_cut, .. } = self.kept[at].watch[w];
                let (i, part) = (slot as usize, part as usize);
                let now = crossed != 0 && self.scene.part_dissolve.add(part).read() < 1.0;
                if crossed != 0 && now != (dissolve_lt1 != 0) && (can_cut != 0 || self.can_dissolve(r, i)) {
                    self.crossed(i, &mut out, r.frame);
                } else if moved != 0 && parts.marked_at(part) > was.0.parts {
                    self.demote(i, r.frame);
                } else {
                    continue;
                }
                stands = false;
            }
        }
        stands
    }

    /// The slot of `part`, if what is kept of `at` draws it.
    ///
    /// # Safety
    /// The scene's columns are there.
    unsafe fn kept_slot(&self, at: usize, part: usize) -> Option<usize> {
        if part >= self.scene.db.part_count {
            return None;
        }
        // SAFETY: a part of the scene.
        let slot = unsafe { self.scene.part_slot.add(part).read() };
        usize::try_from(slot).ok().filter(|&i| i < self.slots && has(&self.kept[at].mask, i))
    }

    /// Keeps out one that the keyhole crossed. `out` is how many are.
    fn crossed(&mut self, i: usize, out: &mut usize, frame: i32) {
        if *out < CROSSED {
            self.demote_for_good(i);
            *out += 1;
        } else {
            self.demote(i, frame);
        }
    }

    /// Lays out the stretches of the pass as they are drawn, and answers how many of them are solid.
    pub(super) fn lay_stretches(&mut self) -> usize {
        let d = &self.did;
        let to = &mut self.stretches;
        to.clear();
        let mut lay = |from: i32, to_: i32, fresh: bool| to.push(Stretch { from, to: to_, fresh: fresh.into(), ..Stretch::default() });
        match self.desk.turn {
            Turn::Whole => {
                lay(0, d.solid, false);
                lay(d.solid, d.count, false);
                1
            }
            Turn::Again(k) => {
                let k = &self.kept[k];
                for b in 0..SOLID {
                    lay(d.from[b], d.to[b], k.drawn(b) > 0);
                }
                lay(d.solid, d.decals, false);
                lay(d.decals, d.count, k.drawn(BLENDED) > 0);
                SOLID
            }
            // a still run, then the rest of its class; the decals, the still blended, and what is left
            Turn::Taking { .. } => {
                for b in 0..SOLID {
                    let still = d.still_to[b] > d.still_from[b];
                    lay(d.still_from[b], d.still_to[b], still);
                    lay(d.from[b], d.to[b], still);
                }
                let still = d.still_to[BLENDED] > d.still_from[BLENDED];
                lay(d.still_to[BLENDED], d.decals, false);
                lay(d.still_from[BLENDED], d.still_to[BLENDED], still);
                lay(d.decals, d.count, still);
                2 * SOLID
            }
        }
    }

    /// Draws a pass between what is kept of `k`. What is kept lies ahead of what moves wherever the last batch ends at the last draw all
    /// the same, so that the records of the one do not move with the number of the other.
    ///
    /// # Safety
    /// As [`Batches::build`].
    pub(super) unsafe fn draw_again(&mut self, at: &At, k: usize, cur: &mut Cursor) {
        let staged = |s: &Stretch| s.staged > 0;
        let kept: [usize; BUCKETS] = core::array::from_fn(|b| self.kept[k].drawn(b));
        let last = |any: &dyn Fn(usize) -> bool| (0..SOLID).rev().find(|&b| any(b)).map_or(-1, |b| b as i32);
        let (after, decals) = (staged(&self.stretches[SOLID + 1]), staged(&self.stretches[SOLID]));
        let split = should_split_draws(after, kept[BLENDED] > 0, last(&|b| staged(&self.stretches[b])), last(&|b| kept[b] > 0), decals);
        let build = self.kept[k].build;
        let same = self.last.build == build && self.last.split == split;
        cur.moved = if same { usize::MAX } else { 0 };
        let d = self.did;
        let mut still = 0;
        let mut rest = if split { kept.iter().sum() } else { 0 };
        // SAFETY: as said.
        unsafe {
            for b in 0..BUCKETS {
                if b == BLENDED {
                    self.run_at(split, &mut rest, cur, |t, cur| t.run_watched(at, d.solid, d.decals, cur));
                }
                if kept[b] > 0 {
                    self.run_at(split, &mut still, cur, |t, cur| t.lay_bucket(at, k, b, same, cur));
                }
                let (from, to) = if b == BLENDED { (d.decals, d.count) } else { (d.from[b], d.to[b]) };
                self.run_at(split, &mut rest, cur, |t, cur| t.run_watched(at, from, to, cur));
            }
        }
        if split {
            cur.n = rest.max(still);
        }
        self.now.moved = if cur.moved < cur.n {
            cur.moved as i32
        } else if cur.n != self.last.count {
            cur.n as i32
        } else {
            -1
        };
        self.last = super::Last { build, count: cur.n, split };
        self.now.kept = build;
    }

    /// Lets `draw` go on at `n`, where the draws of its kind are, and notes how far it came; or on where the others are.
    #[inline]
    fn run_at(&mut self, split: bool, n: &mut usize, cur: &mut Cursor, draw: impl FnOnce(&mut Self, &mut Cursor)) {
        if split {
            cur.n = *n;
        }
        draw(self, cur);
        if split {
            *n = cur.n;
        }
    }

    /// Lays bucket `b` of what is kept where the draws are now. With `same` the last pass was of it too, and most often it lies there.
    fn lay_bucket(&mut self, at: &At, k: usize, b: usize, same: bool, cur: &mut Cursor) {
        let u = &mut self.kept[k].bucket[b];
        let (n, g) = (cur.n, cur.groups);
        let (draws, groups) = (u.slot.len(), u.batch.len());
        if n + draws > self.slots || g + groups > self.slots {
            return;
        }
        let in_place = same && u.at.0 == n;
        if !(in_place && u.at.1 == g) {
            cur.moved = cur.moved.min(n);
            u.at = (n, g);
            for (to, is) in self.batch[g..].iter_mut().zip(&u.batch) {
                *to = Batch { start: is.start + n as i32, ..*is };
            }
            if !in_place {
                self.slot[n..n + draws].copy_from_slice(&u.slot);
            }
            relocate_cull_src(&u.source, &mut self.source[n..n + draws], g as i32, n as i32, in_place);
        }
        let now: &mut Built = &mut self.now;
        if at.charts && !u.charted.is_empty() {
            now.charted += u.chart_triangles;
            self.tasks.push(Task { what: tasks::AGAIN, slot: b as i32, range: 0 });
        }
        if at.levels {
            now.triangles.iter_mut().zip(&u.triangles).for_each(|(to, n)| *to += n);
        }
        if let Some(s) = &u.spread {
            cur.spread.join(s);
        }
        now.cull_cuts += u.cull_cuts;
        now.two_sided += u.two_sided;
        now.gobs += u.gobs;
        now.fading += u.fading;
        let by = if b == BLENDED { &mut now.by_blended } else { &mut now.by };
        by.iter_mut().zip(&u.by).for_each(|(to, n)| *to += n);
        (cur.n, cur.groups) = (n + draws, g + groups);
    }

    /// Draws a pass and takes down what stands still of it, for the next.
    ///
    /// # Safety
    /// As [`Batches::build`].
    pub(super) unsafe fn draw_taking(&mut self, at: &At, k: usize, area: bool, cur: &mut Cursor) {
        let d = self.did;
        let staged: Staged = self.staged();
        let split = should_split_draws(staged.after, staged.still[BLENDED] > 0, staged.last_rest, staged.last_still, staged.decals);
        let mut t = Taking {
            sound: !at.p.has(flags::UNSETTLED) && !at.p.has(flags::STALE),
            pending: 0,
            solid: 0,
            blended: 0,
            waiting: d.waiting_count as usize,
            waiting_blended: d.waiting_blended_count as usize,
            search: self.desk.next_search(),
        };
        self.desk.fresh = None;
        self.desk.watch.clear();
        self.desk.owner.clear();
        self.desk.retry.clear();
        let kept = &mut self.kept[k];
        kept.mask.fill(0);
        kept.dissolved.fill(0);
        kept.owners.fill(0);
        let mut still = 0;
        let mut rest = if split { staged.still.iter().sum() } else { 0 };
        // SAFETY: as said.
        unsafe {
            for b in 0..BUCKETS {
                if b == BLENDED {
                    self.run_at(split, &mut rest, cur, |t, cur| t.run(at, d.still_to[BLENDED], d.decals, cur));
                }
                self.kept[k].bucket[b].clear();
                if d.still_to[b] > d.still_from[b] {
                    self.run_at(split, &mut still, cur, |s, cur| s.take_bucket(at, k, b, &mut t, cur));
                }
                let (from, to) = if b == BLENDED { (d.decals, d.count) } else { (d.from[b], d.to[b]) };
                self.run_at(split, &mut rest, cur, |t, cur| t.run(at, from, to, cur));
            }
        }
        if split {
            cur.n = rest.max(still);
        }
        self.wait_for_textures(at, area, &t);
        if !t.sound || at.p.has(flags::CHARTING) {
            self.kept[k].valid = false;
            self.all_moved(cur, 0, false);
            return;
        }
        self.keep(at, k, area, &t);
        self.all_moved(cur, self.desk.builds, split);
        (self.now.kept, self.now.taken) = (self.desk.builds, 1);
    }

    /// What was staged of each stretch of a pass that is taken down.
    fn staged(&self) -> Staged {
        let n = |s: usize| self.stretches[s].staged as usize;
        let mut to = Staged { still: [0; BUCKETS], last_still: -1, last_rest: -1, decals: n(2 * SOLID) > 0, after: n(2 * SOLID + 2) > 0 };
        for b in 0..SOLID {
            to.still[b] = n(2 * b);
            if n(2 * b) > 0 {
                to.last_still = b as i32;
            }
            if n(2 * b + 1) > 0 {
                to.last_rest = b as i32;
            }
        }
        to.still[BLENDED] = n(2 * SOLID + 1);
        to
    }

    /// Draws the still ones of run `b` and takes them down, as long as nobody was found who does not stand still.
    ///
    /// # Safety
    /// As [`Batches::build`].
    unsafe fn take_bucket(&mut self, at: &At, k: usize, b: usize, t: &mut Taking, cur: &mut Cursor) {
        let d = self.did;
        let (n0, g0) = (cur.n, cur.groups);
        let (two_sided, gobs) = (self.now.two_sided, self.now.gobs);
        let mut spread = Spread::NONE;
        for rank in d.still_from[b].max(0) as usize..d.still_to[b].min(d.count).max(0) as usize {
            // SAFETY: a rank of the pass, whose slot is one of the tables when it is drawn.
            unsafe {
                let Some(drawn) = self.one(at, rank, cur) else {
                    // what was left out waits, and nobody has its name
                    t.waiting = WAITING + 1;
                    if b == BLENDED {
                        t.waiting_blended = WAITING + 1;
                    }
                    continue;
                };
                let i = self.slot[cur.n - 1] as usize;
                let row = at.stage.row.add(rank).read();
                let named_at = at.stage.textures.add(i).read();
                if row.moved | row.posed | row.dangly != 0 {
                    self.demote(i, at.route.frame);
                    t.sound = false;
                } else if named_at == 0 || named_at != at.stage.texture_serial || (*self.seats.gate.add(i)).tex_stale.load(Relaxed) != 0 {
                    if t.pending < WAITING {
                        self.desk.retry.push(i as i32);
                    }
                    t.pending += 1;
                    t.sound = false;
                }
                let Some(part) = self.part_of(i).filter(|_| t.sound) else {
                    t.sound = false;
                    continue;
                };
                let Some(o) = self.object_of(part) else {
                    t.sound = false;
                    continue;
                };
                for range in [drawn.range, drawn.chart] {
                    self.mark_range(range);
                }
                let dissolves = self.scene.part_dissolve.add(part).read() < 1.0;
                let can_cut = self.can_dissolve(at.route, i);
                self.desk.watch.push(Watch { slot: i as i32, part: part as i32, dissolve_lt1: dissolves.into(), can_cut: can_cut.into(), _pad0: 0, _pad1: 0 });
                let kept = &mut self.kept[k];
                if self.desk.seen[o] != t.search {
                    self.desk.seen[o] = t.search;
                    set(&mut kept.owners, o);
                    let db = &self.scene.db;
                    self.desk.owner.push(Owner {
                        object: o as i32,
                        root: db.root(o) as i32,
                        id: db.part_obj.add(part).read(),
                        shown: db.obj_lod_shown.add(o).read(),
                    });
                }
                set(&mut kept.mask, i);
                if dissolves {
                    set(&mut kept.dissolved, i);
                }
                let u = &mut kept.bucket[b];
                u.level.push(drawn.level.clamp(0, 255) as u8);
                if drawn.chart != 0 {
                    u.charted.push(Charted { slot: i as i32, range: drawn.range, count: drawn.count });
                    u.chart_triangles += i64::from(drawn.count.max(0) / 3);
                }
                if b == BLENDED {
                    t.blended += 1;
                    continue;
                }
                t.solid += 1;
                let sphere = at.stage.sphere.add(i).read();
                if sphere[3] < NEVER_CULL {
                    spread.grow(&sphere);
                }
            }
        }
        let u = &mut self.kept[k].bucket[b];
        if !t.sound || cur.groups == g0 {
            u.clear();
            return;
        }
        u.batch.extend(self.batch[g0..cur.groups].iter().map(|t| Batch { start: t.start - n0 as i32, ..*t }));
        u.slot.extend_from_slice(&self.slot[n0..cur.n]);
        u.source.extend(self.source[n0..cur.n].iter().map(|s| Source { batch: s.batch - g0 as u32, out_base: s.out_base - n0 as u32, ..*s }));
        for (s, &level) in u.source.iter().zip(&u.level) {
            if let Some(to) = u.triangles.get_mut(level as usize) {
                *to += i64::from((s.index_count as i32).max(0) / 3);
            }
        }
        // the blended have no part in how far apart the solid are
        u.spread = (b != BLENDED && spread.known()).then_some(spread);
        let cut = &self.stretches[if b == BLENDED { 2 * SOLID + 1 } else { 2 * b }];
        (u.cull_cuts, u.by) = (cut.cull_cuts, cut.by);
        (u.two_sided, u.gobs) = (self.now.two_sided - two_sided, self.now.gobs - gobs);
        u.fading = if b == BLENDED { d.fading_still.into() } else { 0 };
        u.at = (n0, g0);
    }

    fn mark_range(&self, range: i32) {
        // a range is marked for as long as it lives, so most are
        if range > 0 && self.runs(range).is_some_and(|v| !v.fixed) {
            (self.mark)(range);
        }
    }

    /// Those whose textures are not there yet are drawn with what moves for a while, which still asks for them. Not where an area streams
    /// in, for all of it would be kept out.
    fn wait_for_textures(&mut self, at: &At, area: bool, t: &Taking) {
        if !area || t.pending == 0 || t.pending > WAITING || t.waiting > WAITING - t.pending {
            return;
        }
        for k in 0..self.desk.retry.len() {
            let i = self.desk.retry[k] as usize;
            if let Some(tenancy) = self.tenancy(i) {
                let gate = self.gate(i);
                gate.cool(Cooling { enroll: tenancy, until: at.route.frame.wrapping_add(COOLS), ..gate.cooling() });
            }
        }
    }

    /// Notes what the pass that was taken down is made of.
    fn keep(&mut self, at: &At, k: usize, area: bool, t: &Taking) {
        let marks = self.marks();
        let free = at.route.has(asks::FREE);
        let (solid, blended) = (area && t.waiting <= WAITING, area && free && t.waiting_blended <= WAITING);
        let desk = &mut self.desk;
        let kept = &mut self.kept[k];
        desk.fresh = Some((k, desk.since));
        if area {
            desk.since = (marks.parts, marks.objects);
        }
        desk.builds = desk.builds.wrapping_add(1).max(1);
        let n = desk.watch.len();
        kept.watch.resize(n, Watch::default());
        if desk.work.len() < n {
            desk.work.resize(n, 0);
        }
        order_watch_radix(&desk.watch, &mut kept.watch, &mut desk.work[..n]);
        kept.owner.clear();
        kept.owner.extend_from_slice(&desk.owner);
        (kept.named, kept.named_blended) = (solid, blended);
        kept.waiting.clear();
        kept.waiting_blended.clear();
        if solid {
            kept.waiting.extend_from_slice(waits(&self.did, false));
        }
        if blended {
            kept.waiting_blended.extend_from_slice(waits(&self.did, true));
        }
        (kept.valid, kept.area, kept.blended) = (true, area, free);
        (kept.marks, kept.clocks) = (marks, at.p.clocks);
        kept.keys = at.p.keys;
        kept.keys.view.visible = desk.visible;
        (kept.eye, kept.planes) = (at.route.eye, at.route.planes);
        kept.solid = t.solid;
        kept.routed = self.did.count - t.solid - t.blended;
        kept.build = desk.builds;
    }

    /// The pass that was taken down last asked for charted copies, and drew without them. It is not kept, or the copies would come to
    /// nobody.
    pub fn let_go(&mut self) {
        let Some((k, since)) = self.desk.fresh.take() else { return };
        self.kept[k].valid = false;
        self.desk.since = since;
        self.desk.builds -= 1;
        (self.last.build, self.last.split) = (0, false);
    }

    /// Nothing is kept, and nobody is kept out.
    pub fn forget(&mut self) {
        for k in &mut self.kept {
            (k.valid, k.area, k.named, k.last_view) = (false, false, false, None);
            k.mask.fill(0);
        }
        self.let_in();
        let d = &mut self.desk;
        (d.scene, d.area, d.tracked, d.since, d.turn, d.fresh) = (0, 0, false, (0, 0), Turn::Whole, None);
        self.last = super::Last::default();
    }

    /// The draws of bucket `b` of the kept pass `k` that take baked light, there until the next pass.
    pub fn charted(&self, k: usize, b: usize) -> &[Charted] {
        self.kept.get(k).and_then(|k| k.bucket.get(b)).map_or(&[], |b| &b.charted)
    }
}

/// What a kept pass holds, for a check. The lists are there until the next call.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Holds {
    pub watch: *const Watch,
    pub owner: *const Owner,
    pub waiting: *const i32,
    pub waiting_blended: *const i32,
    pub dissolved: *const u64,
    pub watched: i32,
    pub owners: i32,
    pub waits: i32,
    pub waits_blended: i32,
    pub words: i32,
    pub routed: i32,
    pub build: i32,
    pub valid: u8,
    pub area: u8,
    pub named: u8,
    pub blended: u8,
    pub named_blended: u8,
}

/// What one of its buckets holds.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct BucketHolds {
    pub batch: *const Batch,
    pub slot: *const i32,
    pub source: *const Source,
    pub level: *const u8,
    pub charted: *const Charted,
    pub batches: i32,
    pub draws: i32,
    pub charts: i32,
    pub first_batch: i32,
    pub first_draw: i32,
    pub spreads: u8,
    pub lo: [f32; 3],
    pub hi: [f32; 3],
    pub radius: f32,
    pub triangles: [i64; 3],
    pub chart_triangles: i64,
    pub cull_cuts: i64,
    pub two_sided: i64,
    pub gobs: i64,
    pub fading: i64,
    pub by: [i64; CUT_TERM_COUNT],
}

impl Batches {
    /// What the kept pass `k` holds.
    pub fn holds(&self, k: usize) -> Option<Holds> {
        let k = self.kept.get(k)?;
        Some(Holds {
            watch: k.watch.as_ptr(),
            owner: k.owner.as_ptr(),
            waiting: k.waiting.as_ptr(),
            waiting_blended: k.waiting_blended.as_ptr(),
            dissolved: k.dissolved.as_ptr(),
            watched: k.watch.len() as i32,
            owners: k.owner.len() as i32,
            waits: k.waiting.len() as i32,
            waits_blended: k.waiting_blended.len() as i32,
            words: k.dissolved.len() as i32,
            routed: k.routed,
            build: k.build,
            valid: k.valid.into(),
            area: k.area.into(),
            named: k.named.into(),
            blended: k.blended.into(),
            named_blended: k.named_blended.into(),
        })
    }

    /// What bucket `b` of it holds.
    pub fn bucket(&self, k: usize, b: usize) -> Option<BucketHolds> {
        let u = self.kept.get(k)?.bucket.get(b)?;
        let s = u.spread.unwrap_or(Spread::NONE);
        Some(BucketHolds {
            batch: u.batch.as_ptr(),
            slot: u.slot.as_ptr(),
            source: u.source.as_ptr(),
            level: u.level.as_ptr(),
            charted: u.charted.as_ptr(),
            batches: u.batch.len() as i32,
            draws: u.slot.len() as i32,
            charts: u.charted.len() as i32,
            first_batch: u.at.1 as i32,
            first_draw: u.at.0 as i32,
            spreads: u.spread.is_some().into(),
            lo: s.lo,
            hi: s.hi,
            radius: s.radius,
            triangles: u.triangles,
            chart_triangles: u.chart_triangles,
            cull_cuts: u.cull_cuts,
            two_sided: u.two_sided,
            gobs: u.gobs,
            fading: u.fading,
            by: u.by,
        })
    }
}

/// Those that stand still and wait, as the route answered: a list that is there until its next call.
fn waits(did: &Routed, blended: bool) -> &[i32] {
    let (at, n) = if blended { (did.waiting_blended, did.waiting_blended_count) } else { (did.waiting, did.waiting_count) };
    if at.is_null() {
        return &[];
    }
    // SAFETY: the count is of the list, or one more than the longest there is.
    unsafe { slice(at, n.clamp(0, WAITING as i32) as usize) }
}

/// What a pass that is taken down has staged.
struct Staged {
    still: [usize; BUCKETS],
    last_still: i32,
    last_rest: i32,
    decals: bool,
    after: bool,
}

/// How far a pass has come that is taken down.
struct Taking {
    /// Everybody so far stands still.
    sound: bool,
    /// Those whose textures are not there yet.
    pending: usize,
    solid: i32,
    blended: i32,
    /// Those that stand still and wait.
    waiting: usize,
    waiting_blended: usize,
    search: u32,
}

impl Bucket {
    fn clear(&mut self) {
        self.batch.clear();
        self.slot.clear();
        self.source.clear();
        self.level.clear();
        self.charted.clear();
        (self.chart_triangles, self.triangles, self.spread) = (0, [0; 3], None);
        (self.cull_cuts, self.two_sided, self.gobs, self.fading, self.by) = (0, 0, 0, 0, [0; CUT_TERM_COUNT]);
    }
}

#[cfg(test)]
mod tests;
