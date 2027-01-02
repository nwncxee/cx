//! The batches of a pass: its draws as they are issued, one behind the other, with a record of each for the GPU's cull, and which
//! run of them is one multidraw.
//!
//! A pass that looks at the same scene as the last one of its kind does not draw what stands still anew: those batches are kept
//! ([`keep`]), and what moves is laid between them. So a pass is routed here, for whoever keeps something knows whom to leave out:
//! [`Batches::again`] routes the rest when what is kept stands, and [`Batches::whole`] all of it when not. Behind the stage
//! [`Batches::build`] cuts what was staged into batches and writes the draws.
//!
//! The game thread makes every call. A worker of the stage that hung may go on writing rows, words and verdicts at any time: which
//! seats are drawn, and where the batches start, is therefore the route's and the cut's word ([`Pass`]), and a row's numbers only
//! go into draws, never into memory.

use alloc::vec;
use alloc::vec::Vec;
use core::sync::atomic::Ordering::Relaxed;

use super::arena::shared::{Head, Runs};
use super::cut::{self, Stretch, opens};
use super::kept::Kept;
use super::kind;
use super::order::CONTENT;
use super::recipe_class as cls;
use super::route::{self, Routed, Scene, flags as asks, traits};
use super::seats::SeatView;
use super::stage::{self, MAPS, NEVER_CULL, Row};
use crate::alloy::renderer_batches::types::{CUT_TERM_COUNT, CullSrcRecPod as Source};
use crate::alloy::renderer_batches::{compute_batch_boundaries, estimate_gpu_lod, sits_oit_out};
use crate::alloy::shader::surfaces::stained;

pub mod audit;
pub mod keep;
use keep::{BUCKETS, KeptPass, Turn};

/// Beside the arena format a batch's meshes lie in.
pub const ARENA_FORMAT: i32 = 1 << 22;
/// The sphere a level that draws a share of its cards is picked by, whatever the mesh's own.
const LEAF_RADIUS: f32 = 12.5;
/// A level's gain stands above its count in [`Source`].
const GAIN_SHIFT: u32 = 24;
const COUNT_MASK: u32 = (1 << GAIN_SHIFT) - 1;

/// Draws that lie next to each other and are issued as one multidraw. What it is cut on is what a multidraw cannot vary.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Batch {
    pub start: i32,
    pub len: i32,
    /// The arena format, with [`ARENA_FORMAT`].
    pub vao: i32,
    /// The diffuse of its first draw. Only a batch that is drawn with bound textures is cut on it.
    pub texture: i32,
    pub feat: i32,
    pub mode: u32,
    pub cls: u8,
    pub src: u8,
    pub dst: u8,
    pub wash: u8,
    pub lit: u8,
    pub dissolves: u8,
    pub no_cull: u8,
    /// A cut-out that is drawn to coverage.
    pub coverage: u8,
    pub decal: u8,
    /// One of its draws is wet from a swim or bloody ([`stained`]), and a program without that code may not draw it.
    pub stained: u8,
    /// What its draws are marked as, a [bit](super::kind::bit) for each kind among them.
    pub kinds: u8,
}

/// A draw that moved since the last frame, for the pass that writes how far.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Mover {
    pub draw: i32,
    /// How its depth is compared with what is there: [`EQUAL`] or [`NEARER`].
    pub test: u8,
}

/// The depth tests of a [`Mover`], as the graphics library numbers them; the depth is reversed.
pub const EQUAL: usize = 1;
pub const NEARER: usize = 3;

/// The copy of a mesh with a second set of coordinates, for the light that is baked: a row for each seat of the arena.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Chart {
    /// Of the mesh it was made for. Whoever has the seat now may be another.
    pub sig: u64,
    /// The range the copy lies in, 0 when there is none yet or none could be made.
    pub range: i32,
    /// The mesh was handed to who makes them.
    pub known: i32,
}

/// What a pass leaves for C# to do, in this order.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Task {
    /// One of [`tasks`].
    pub what: i32,
    pub slot: i32,
    pub range: i32,
}

pub mod tasks {
    /// `slot` drew the copy of `range` that takes baked light.
    pub const DREW: i32 = 0;
    /// Bucket `slot` of what is kept drew its own once more.
    pub const AGAIN: i32 = 1;
    /// `range` has no such copy and could do with one.
    pub const OFFER: i32 = 2;
    /// Somebody blends with the content feature `range`, and asks for its program.
    pub const ASK: i32 = 3;
}

/// What a pass is, in [`Pass::flags`].
pub mod flags {
    /// Nothing is kept and nothing taken down, and what is kept is left as it is.
    pub const BARE: u32 = 1 << 0;
    /// What stands still may be taken down for the whole area, wherever the camera looks.
    pub const AREA: u32 = 1 << 1;
    /// A worker of the stage hangs.
    pub const HUNG: u32 = 1 << 2;
    /// Every record is sent anew, or there are more seats than records.
    pub const UNSETTLED: u32 = 1 << 3;
    /// Meshes are with those who make their [`Chart`](super::Chart).
    pub const CHARTING: u32 = 1 << 4;
    /// A texture retired under a slot nobody has looked at since.
    pub const STALE: u32 = 1 << 5;
    /// Somebody is dimmed for not being seen.
    pub const UNSEEN: u32 = 1 << 6;
    /// Charted copies are drawn, and one may be asked for.
    pub const CHARTS: u32 = 1 << 7;
    pub const OFFERS: u32 = 1 << 8;
    /// Meshes have levels.
    pub const LEVELS: u32 = 1 << 9;
}

/// What a pass has. It is asked twice: before the route, and behind the stage, when some of it has moved.
#[repr(C)]
pub struct Pass {
    pub route: *const route::Pass,
    pub stage: *const stage::Pass,
    /// The textures of each slot.
    pub maps: *const [i32; MAPS],
    /// A bit for each slot whose water the fluid draws. Null for none.
    pub fluid: *const u64,
    /// The last parts that began to dissolve before the camera or ceased to, a ring by [`keep::Clocks::dissolve`].
    pub dissolved: *const i32,
    /// Moves with every area.
    pub area: u64,
    pub keys: keep::Keys,
    pub clocks: keep::Clocks,
    pub flags: u32,
    /// Which of the kept passes this one is, below 0 for neither.
    pub kept: i32,
    pub fluid_words: i32,
}

/// What a pass came to. `tasks` is there until the next.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Built {
    pub batches: i32,
    pub draws: i32,
    /// The first batch that is no opaque one, that is blended or behind, that is water, that glows, that is glass; and among the cut-outs
    /// the first that is drawn to coverage.
    pub cutouts: i32,
    pub blended: i32,
    pub water: i32,
    pub glows: i32,
    pub glass: i32,
    pub coverage: i32,
    /// The batches that are resolved without an order.
    pub free_from: i32,
    pub free_to: i32,
    pub movers: i32,
    /// The first draw whose record is another than in the last pass, below 0 when all stand.
    pub moved: i32,
    pub task_count: i32,
    pub tasks: *const Task,
    /// The build of what is kept that this pass is of, 0 for none; and it is new.
    pub kept: i32,
    pub taken: u8,
    pub posed: u8,
    pub dangly: u8,
    /// `spread` says something.
    pub spreads: u8,
    /// How far apart the middles of the solid parts are, and the largest of their spheres.
    pub spread: [f32; 4],
    /// Triangles by level, and those of charted copies.
    pub triangles: [i64; 3],
    pub charted: i64,
    pub two_sided: i64,
    pub gobs: i64,
    pub cull_cuts: i64,
    /// Solid parts that were drawn blended for their alpha and were not routed.
    pub fading: i64,
    /// How often each term cut a solid batch, and a blended one or what is behind those.
    pub by: [i64; CUT_TERM_COUNT],
    pub by_blended: [i64; CUT_TERM_COUNT],
}

impl Built {
    pub fn nothing() -> Self {
        // SAFETY: numbers and a pointer, for which all zeros is none.
        unsafe { core::mem::zeroed() }
    }
}

/// Where draws are.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Spread {
    lo: [f32; 3],
    hi: [f32; 3],
    radius: f32,
}

impl Spread {
    const NONE: Self = Self { lo: [f32::MAX; 3], hi: [f32::MIN; 3], radius: 0.0 };

    fn known(&self) -> bool {
        self.hi[0] >= self.lo[0]
    }

    #[inline]
    fn grow(&mut self, s: &[f32; 4]) {
        for k in 0..3 {
            self.lo[k] = least(self.lo[k], s[k]);
            self.hi[k] = most(self.hi[k], s[k]);
        }
        self.radius = most(self.radius, s[3]);
    }

    fn join(&mut self, o: &Self) {
        for k in 0..3 {
            self.lo[k] = least(self.lo[k], o.lo[k]);
            self.hi[k] = most(self.hi[k], o.hi[k]);
        }
        self.radius = most(self.radius, o.radius);
    }
}

/// The lesser of two; no number when one of them is none, so that a place nobody can say is not hidden by the others.
#[inline]
fn least(a: f32, b: f32) -> f32 {
    if a < b || a.is_nan() { a } else { b }
}

#[inline]
fn most(a: f32, b: f32) -> f32 {
    if a > b || a.is_nan() { a } else { b }
}

/// Where the next draw goes.
#[derive(Clone, Copy)]
struct Cursor {
    groups: usize,
    n: usize,
    /// The first draw that is another than in the last pass.
    moved: usize,
    spread: Spread,
}

/// What a draw came to.
#[derive(Clone, Copy, Default)]
struct Drawn {
    count: i32,
    range: i32,
    level: i32,
    /// The range of the charted copy it drew, 0 for its own.
    chart: i32,
}

/// The run a draw takes, and the coarse ones the GPU may take in its place.
struct Line {
    count: i32,
    first: u32,
    base: i32,
    coarse: [(i32, u32, u8); 2],
}

pub struct Batches {
    batch: Kept<[Batch]>,
    /// By draw, the slot whose record it reads.
    slot: Kept<[i32]>,
    source: Kept<[Source]>,
    mover: Kept<[Mover]>,
    chart: Kept<[Chart]>,
    kept: [KeptPass; 2],
    desk: keep::Desk,
    /// By rank, what the cut says of it.
    opens: Vec<u8>,
    stretches: Vec<Stretch>,
    tasks: Vec<Task>,
    /// Columns of the batches for whoever finds where the classes end.
    column: [Vec<u8>; 4],
    did: Routed,
    now: Built,
    last: Last,
    seats: SeatView,
    scene: Scene,
    arena: *const Head,
    /// Tells the arena that a kept batch draws a range.
    mark: fn(i32),
    slots: usize,
    audit: audit::Audit,
}

/// What [`Batches::source`] holds from the last pass.
#[derive(Clone, Copy, Default)]
struct Last {
    /// The kept pass it is of, by its build.
    build: i32,
    count: usize,
    split: bool,
}

// SAFETY: it owns its lists, and what it points to is the seats', the scene's and the arena's, of which it only reads what the game
// thread alone writes.
unsafe impl Send for Batches {}

/// Where C# reads and writes what is kept here, for as long as it lives.
#[repr(C)]
pub struct View {
    pub batch: *const Batch,
    /// C# lays the sky's draws behind the others.
    pub slot: *mut i32,
    pub source: *mut Source,
    pub mover: *mut Mover,
    /// C# says who has one.
    pub chart: *mut Chart,
    /// By kept pass, a bit for each slot it has.
    pub mask: [*const u64; 2],
    pub slots: i32,
    pub charts: i32,
}

impl Pass {
    #[inline]
    fn has(&self, what: u32) -> bool {
        self.flags & what == what
    }
}

/// A pass and what it points to.
#[derive(Clone, Copy)]
struct At<'a> {
    p: &'a Pass,
    route: &'a route::Pass,
    stage: &'a stage::Pass,
    /// The GPU picks who is drawn and at which level, meshes have levels, and charted copies are drawn.
    gpu: bool,
    levels: bool,
    charts: bool,
    leaves: bool,
}

impl<'a> At<'a> {
    /// # Safety
    /// As [`Batches::build`].
    unsafe fn of(p: &'a Pass) -> Self {
        // SAFETY: as said.
        let (route, stage) = unsafe { (&*p.route, &*p.stage) };
        Self {
            p,
            route,
            stage,
            gpu: route.has(asks::GPU_CULL),
            levels: p.has(flags::LEVELS),
            charts: p.has(flags::CHARTS),
            leaves: stage.leaves != 0,
        }
    }
}

impl Batches {
    /// `charts` is how many seats the arena can have.
    ///
    /// # Safety
    /// What `seats`, `scene` and `arena` point to is there for as long as this, and nobody writes the first two during a call.
    pub unsafe fn over(seats: SeatView, scene: Scene, arena: *const Head, mark: fn(i32), charts: usize) -> Self {
        let slots = usize::try_from(seats.slots).unwrap_or(0);
        // SAFETY: all of these are of numbers alone.
        unsafe {
            Self {
                batch: Kept::zeroed(slots),
                slot: Kept::zeroed(slots),
                source: Kept::zeroed(slots),
                mover: Kept::zeroed(slots),
                chart: Kept::zeroed(charts),
                kept: [KeptPass::new(slots, scene.db.object_count), KeptPass::new(slots, scene.db.object_count)],
                desk: keep::Desk::new(scene.db.object_count),
                opens: vec![0; slots],
                stretches: Vec::new(),
                tasks: Vec::new(),
                column: Default::default(),
                did: Routed::nothing(),
                now: Built::nothing(),
                last: Last::default(),
                seats,
                scene,
                arena,
                mark,
                slots,
                audit: audit::Audit::default(),
            }
        }
    }

    pub fn view(&self) -> View {
        View {
            batch: self.batch.lent(),
            slot: self.slot.lent(),
            source: self.source.lent(),
            mover: self.mover.lent(),
            chart: self.chart.lent(),
            mask: [self.kept[0].mask(), self.kept[1].mask()],
            slots: self.slots as i32,
            charts: self.chart.len() as i32,
        }
    }

    /// Cuts what was staged of the pass that was routed last into batches and writes their draws.
    ///
    /// # Safety
    /// The route's and the stage's pass at `p` are those of that pass, whose lists nobody but a worker that hung writes meanwhile;
    /// their columns have a row for each slot, part and object there can be.
    pub unsafe fn build(&mut self, p: &Pass) -> Built {
        // SAFETY: as said.
        unsafe {
            self.cut(p);
            self.draw(p)
        }
    }

    /// The first half of [`Self::build`]: which draws open a batch.
    ///
    /// # Safety
    /// As there.
    pub unsafe fn cut(&mut self, p: &Pass) {
        // SAFETY: as said.
        let at = unsafe { At::of(p) };
        self.now = Built::nothing();
        let solid = self.lay_stretches();
        let s = at.stage;
        let pass = cut::Pass {
            verdict: s.verdict,
            slot: s.slot,
            word: s.word,
            row: s.row,
            opens: self.opens.as_mut_ptr(),
            coverage: at.route.coverage,
            maps: p.maps,
            fluid: p.fluid,
            stretches: self.stretches.as_mut_ptr(),
            stretch_count: self.stretches.len() as i32,
            ranks: self.did.count.min(self.slots as i32),
            slots: self.slots as i32,
            fluid_words: p.fluid_words,
            by_handle: at.route.has(asks::BY_HANDLE).into(),
        };
        // SAFETY: as said, and `opens` has a row for each slot, of which there are no fewer than ranks.
        unsafe { cut::cut(&pass) };
        for (k, s) in self.stretches.iter().enumerate() {
            self.now.cull_cuts += s.cull_cuts;
            let by = if k < solid { &mut self.now.by } else { &mut self.now.by_blended };
            by.iter_mut().zip(&s.by).for_each(|(to, n)| *to += n);
        }
    }

    /// The second half: the draws, and what is kept or taken down of them.
    ///
    /// # Safety
    /// As [`Self::build`], behind [`Self::cut`].
    pub unsafe fn draw(&mut self, p: &Pass) -> Built {
        self.tasks.clear();
        // SAFETY: as said.
        unsafe {
            let at = At::of(p);
            let mut cur = Cursor { groups: 0, n: 0, moved: 0, spread: Spread::NONE };
            match self.desk.turn {
                Turn::Whole => {
                    self.run(&at, 0, self.did.count, &mut cur);
                    self.all_moved(&cur, 0, false);
                }
                Turn::Again(k) => self.draw_again(&at, k, &mut cur),
                Turn::Taking { kept, area } => self.draw_taking(&at, kept, area, &mut cur),
            }
            self.finish(&at, &cur)
        }
    }

    /// Notes that every draw is another than in the last pass.
    fn all_moved(&mut self, cur: &Cursor, build: i32, split: bool) {
        self.now.moved = if cur.n > 0 || self.last.count > 0 { 0 } else { -1 };
        self.last = Last { build, count: cur.n, split };
    }

    /// Draws the ranks `from..to` as they were staged.
    unsafe fn run(&mut self, at: &At, from: i32, to: i32, cur: &mut Cursor) {
        for k in from.max(0)..to.min(self.did.count) {
            // SAFETY: as [`Self::build`], for a rank of the pass.
            unsafe { self.one(at, k as usize, cur) };
        }
    }

    /// The same, and finds the first draw that is another than in the last pass.
    unsafe fn run_watched(&mut self, at: &At, from: i32, to: i32, cur: &mut Cursor) {
        for k in from.max(0)..to.min(self.did.count) {
            let n = cur.n;
            if cur.moved <= n || n >= self.slots {
                // SAFETY: as [`Self::run`].
                unsafe { self.one(at, k as usize, cur) };
                continue;
            }
            let was = self.source[n];
            // SAFETY: as above.
            unsafe { self.one(at, k as usize, cur) };
            if cur.n > n && (n >= self.last.count || self.source[n] != was) {
                cur.moved = n;
            }
        }
    }

    /// Draws the part at `rank`, or nothing for one that was left out.
    ///
    /// # Safety
    /// As [`Self::build`], for a rank of the pass.
    #[inline]
    unsafe fn one(&mut self, at: &At, rank: usize, cur: &mut Cursor) -> Option<Drawn> {
        let says = *self.opens.get(rank)?;
        if says == opens::LEFT_OUT || cur.n >= self.slots {
            return None;
        }
        // SAFETY: a rank of the pass; the slot is compared with how many there are, and the row is taken once, for who may write it.
        let (i, r) = unsafe { (usize::try_from(at.stage.slot.add(rank).read()).ok().filter(|&i| i < self.slots)?, at.stage.row.add(rank).read()) };
        // SAFETY: a slot of the tables.
        let (line, drawn) = unsafe { self.line(at, i, &r) };
        if says != opens::NONE || cur.groups == 0 {
            // SAFETY: as above.
            let coverage = r.cls == cls::CUTOUT && unsafe { at.route.coverage.add(i).read() } != 0;
            self.batch[cur.groups] = Batch {
                start: cur.n as i32,
                len: 0,
                vao: r.vao | ARENA_FORMAT,
                texture: r.tid,
                feat: r.feat,
                mode: r.mode,
                cls: r.cls,
                src: r.src,
                dst: r.dst,
                wash: r.wash,
                lit: r.lit,
                dissolves: r.dissolves,
                no_cull: r.no_cull,
                coverage: coverage.into(),
                decal: r.decal,
                stained: 0,
                kinds: 0,
            };
            cur.groups += 1;
        }
        let (n, g) = (cur.n, cur.groups - 1);
        self.slot[n] = i as i32;
        if r.moved != 0 && r.joins != 0 {
            let test = if r.cls != cls::OPAQUE || r.cuts != 0 { EQUAL } else { NEARER };
            self.mover[self.now.movers as usize] = Mover { draw: n as i32, test: test as u8 };
            self.now.movers += 1;
            self.now.posed |= r.posed;
            self.now.dangly |= r.dangly;
        }
        let batch = &mut self.batch[g];
        batch.len += 1;
        batch.kinds |= kind::bit(r.kind & 3);
        // the word is the material's own in every record while nobody is wet or bloody
        // SAFETY: as above.
        if at.stage.any_wet != 0 && r.lit != 0 && stained(unsafe { (&raw const (*at.stage.record.add(i)).ext[2][1]).read() }) {
            batch.stained = 1;
        }
        let [(count1, first1, gain1), (count2, first2, gain2)] = line.coarse;
        let gained = |count: i32, gain: u8| count as u32 & COUNT_MASK | u32::from(gain) << GAIN_SHIFT;
        self.source[n] = Source {
            index_count: line.count as u32,
            first_index: line.first,
            base_vertex: line.base as u32,
            slot: i as u32,
            batch: g as u32,
            out_base: batch.start as u32,
            index_count1: gained(count1, gain1),
            first_index1: first1,
            index_count2: gained(count2, gain2),
            first_index2: first2,
        };
        if r.cls <= cls::CUTOUT {
            // SAFETY: as above.
            let sphere = unsafe { at.stage.sphere.add(i).read() };
            if sphere[3] < NEVER_CULL {
                cur.spread.grow(&sphere);
            }
        }
        self.now.two_sided += i64::from(r.no_cull);
        self.now.gobs += i64::from(r.has_gob);
        cur.n = n + 1;
        Some(drawn)
    }

    /// The runs that slot `i` draws, by its row.
    ///
    /// # Safety
    /// As [`Self::one`], for a slot of the tables.
    #[inline]
    unsafe fn line(&mut self, at: &At, i: usize, r: &Row) -> (Line, Drawn) {
        let half = |bytes: isize| (bytes >> 1) as u32;
        let mut line = Line { count: r.index_count, first: half(r.index_at), base: r.base_vertex, coarse: [(0, 0, 0); 2] };
        let mut did = Drawn { count: 0, range: r.range, level: 0, chart: 0 };
        let leaves = at.leaves && r.cls == cls::BLENDED && r.lit != 0 && r.feat < CONTENT;
        // the GPU picks the level, or it is picked here
        let theirs = at.gpu && r.base_only == 0;
        let chart = if at.charts && r.bakeable != 0 { self.chart(at, i, r.range, if theirs { 0 } else { r.level }) } else { None };
        if let Some((runs, own, level)) = chart {
            let (count, first, _) = runs.at(level);
            (line.count, line.first, line.base) = (count, first as u32, runs.base);
            (did.chart, did.level) = (own, level);
            self.now.charted += i64::from(count / 3);
        }
        if theirs {
            line.coarse = match &chart {
                Some((runs, ..)) => coarse(runs, leaves),
                None => [(r.index_count1, half(r.index_at1), r.gain1), (r.index_count2, half(r.index_at2), r.gain2)],
            };
            if at.levels {
                // one that draws a share of its cards is picked by distance alone, as the GPU does
                // SAFETY: as said.
                let level = if line.coarse[0].2 | line.coarse[1].2 != 0 { unsafe { self.leaf_level(at, i) } } else { r.level };
                let guess = estimate_gpu_lod(level, line.count, line.coarse[0].0, line.coarse[1].0);
                self.tally(guess.level, guess.count);
                did.level = guess.level;
            }
        } else {
            if chart.is_none()
                && r.level > 0
                && let Some(runs) = self.runs(r.range)
            {
                let (count, first, level) = runs.at(r.level);
                if count > 0 {
                    (line.count, line.first, line.base, did.level) = (count, first as u32, runs.base, level);
                }
            }
            // Ground that a decal sheet lies on draws its whole mesh, for a simpler one would lift it over the sheet. A level that draws a
            // share of its cards moves no vertex, so a crown that stands on such ground still thins; not a model with levels of its own.
            // SAFETY: as said.
            if at.levels && at.gpu && r.range >= 0 && leaves && !unsafe { self.authored(at, i) } {
                let runs = chart.map(|c| c.0).or_else(|| self.runs(r.range));
                line.coarse = runs.map_or([(0, 0, 0); 2], |v| coarse(&v, true)).map(|c| if c.2 == 0 { (0, 0, 0) } else { c });
                let [one, two] = line.coarse;
                if one.2 | two.2 != 0 {
                    // SAFETY: as said.
                    match unsafe { self.leaf_level(at, i) } {
                        2 if two.0 > 0 => (did.level, _) = (2, self.tally(2, two.0)),
                        1 | 2 if one.0 > 0 => (did.level, _) = (1, self.tally(1, one.0)),
                        _ => self.tally(did.level, line.count),
                    }
                } else {
                    self.tally(did.level, line.count);
                }
            } else if at.levels {
                self.tally(did.level, line.count);
            }
        }
        did.count = line.count;
        (line, did)
    }

    fn tally(&mut self, level: i32, indices: i32) {
        if let Some(to) = usize::try_from(level).ok().and_then(|k| self.now.triangles.get_mut(k)) {
            *to += i64::from(indices.max(0) / 3);
        }
    }

    /// What the range has, unless nobody has it any more.
    #[inline]
    fn runs(&self, range: i32) -> Option<Runs> {
        let id = u32::try_from(range).ok()?;
        // SAFETY: the arena lives as long as this, and finds a row for every number.
        unsafe { (*self.arena).row(id as usize).draw(id) }
    }

    /// The charted copy of `range` with the level that is drawn of it, for slot `i`, whose light it takes. Asks for one where nobody did.
    #[inline]
    fn chart(&mut self, at: &At, i: usize, range: i32, level: i32) -> Option<(Runs, i32, i32)> {
        let id = u32::try_from(range).ok()?;
        let is = *self.chart.get(id as usize & (self.chart.len().max(1) - 1))?;
        let sig = self.runs(range).map_or(0, |v| v.sig);
        let there = is.known != 0 && is.sig == sig;
        if there && is.range > 0 && let Some(runs) = self.runs(is.range) {
            let (count, _, level) = runs.at(level);
            if count > 0 {
                self.tasks.push(Task { what: tasks::DREW, slot: i as i32, range });
                return Some((runs, is.range, level));
            }
        }
        if !there && at.p.has(flags::OFFERS) {
            self.tasks.push(Task { what: tasks::OFFER, slot: i as i32, range });
        }
        None
    }

    /// The level that the GPU picks for slot `i` by its distance alone.
    ///
    /// # Safety
    /// As [`Self::line`].
    unsafe fn leaf_level(&self, at: &At, i: usize) -> i32 {
        // SAFETY: a part is compared with how many there are.
        unsafe {
            let Some(part) = self.part_of(i) else { return 0 };
            self.scene.db.level(&at.stage.levels, &at.stage.sphere.add(i).read(), LEAF_RADIUS, part)
        }
    }

    /// Does the object of slot `i` ship detail models of its own?
    ///
    /// # Safety
    /// As [`Self::line`].
    unsafe fn authored(&self, at: &At, i: usize) -> bool {
        // SAFETY: as above, and an id the table calls valid names a row of it.
        unsafe {
            let Some(o) = self.part_of(i).and_then(|part| self.object_of(part)) else { return false };
            (*at.stage.authored.add(o)).load(Relaxed) != 0
        }
    }

    /// The part in slot `i`, if the scene has it.
    ///
    /// # Safety
    /// A slot of the tables.
    unsafe fn part_of(&self, i: usize) -> Option<usize> {
        // SAFETY: as said.
        let part = unsafe { (*self.seats.part.add(i)).load(Relaxed) };
        usize::try_from(part).ok().filter(|&p| p < self.scene.db.part_count)
    }

    /// The object of `part`, if it lives.
    ///
    /// # Safety
    /// A part of the scene.
    unsafe fn object_of(&self, part: usize) -> Option<usize> {
        // SAFETY: as said.
        unsafe {
            let id = self.scene.db.part_obj.add(part).read();
            (*self.scene.db.objects).valid(id).then_some((id & super::db_table::INDEX_MASK) as usize)
        }
    }

    /// Where the classes end, and what else a pass says of itself.
    ///
    /// # Safety
    /// As [`Self::build`].
    unsafe fn finish(&mut self, at: &At, cur: &Cursor) -> Built {
        let free = at.route.has(asks::FREE);
        let [classes, coverage, decals, out] = &mut self.column;
        for c in [&mut *classes, coverage, decals, out] {
            c.clear();
        }
        let mut asked = -1;
        for b in &self.batch[..cur.groups] {
            classes.push(b.cls);
            coverage.push(b.coverage);
            decals.push(b.decal);
            let mut sits = false;
            if free && b.cls == cls::BLENDED {
                let content = b.lit != 0 && (CONTENT..at.route.features).contains(&b.feat);
                if content && asked != b.feat {
                    asked = b.feat;
                    self.tasks.push(Task { what: tasks::ASK, slot: 0, range: b.feat });
                }
                // SAFETY: `traits` has a byte for each feature.
                let own = content && unsafe { at.route.traits.add(b.feat as usize).read() } & traits::ALPHA != 0;
                sits = sits_oit_out(own, b.src.into(), b.dst.into());
            }
            out.push(sits.into());
        }
        let ends = compute_batch_boundaries(classes, coverage, decals, out, free);
        let n = &mut self.now;
        (n.batches, n.draws) = (cur.groups as i32, cur.n as i32);
        (n.cutouts, n.blended, n.water, n.glows, n.glass, n.coverage) =
            (ends.cutout_start, ends.opaque_end, ends.blend_end, ends.water_end, ends.additive_end, ends.a2c_start);
        (n.free_from, n.free_to) = (ends.oit_from, ends.oit_to);
        if cur.spread.known() {
            let s = &cur.spread;
            n.spreads = 1;
            n.spread = [s.hi[0] - s.lo[0], s.hi[1] - s.lo[1], s.hi[2] - s.lo[2], s.radius];
        }
        (n.tasks, n.task_count) = (self.tasks.as_ptr(), self.tasks.len() as i32);
        *n
    }
}

/// The two coarse runs of a mesh for the GPU's own pick, without those that draw a share of their cards for who may not take one.
fn coarse(v: &Runs, leaves: bool) -> [(i32, u32, u8); 2] {
    [0, 1].map(|k| if leaves || v.gain[k] == 0 { (v.count[k + 1], v.first[k + 1] as u32, v.gain[k]) } else { (0, 0, 0) })
}

const _: () = assert!(size_of::<Batch>() == 36 && BUCKETS == route::RUNS);

#[cfg(test)]
mod tests;
