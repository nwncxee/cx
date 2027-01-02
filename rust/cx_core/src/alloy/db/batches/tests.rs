extern crate std;

use super::super::{cut, stage};
use super::flags::*;
use super::*;
use super::keep::answers::{KEPT, PREPARED};
use super::{keep::DISSOLVED_RING, route::flags as ask};
use crate::alloy::db::arena::shared::{Seen, Shared as Arena};
use crate::alloy::db::order::tests::N;
use crate::alloy::db::record_table::RecordTable;
use crate::alloy::db::route::tests::World;
use crate::alloy::db::stage::STAGED;
use core::cell::RefCell;
use core::sync::atomic::AtomicUsize;

pub(super) const SEEN: u32 = ask::PERSPECTIVE | ask::LISTED | ask::FREE | ask::GPU_CULL;
pub(super) const TRIANGLES: u32 = 4;
/// What the stage left out.
pub(super) const REFUSED: u8 = STAGED + 1;
/// Seats of the arena.
pub(super) const RANGES: usize = 64;

std::thread_local! {
    pub(super) static MARKED: RefCell<Vec<i32>> = const { RefCell::new(Vec::new()) };
}

/// A pass from the route to its draws. The stage is played: a slot's row is what [`Show::rows`] says.
pub(super) struct Show {
    pub(super) w: World,
    pub(super) b: Batches,
    /// Never keeps anything.
    pub(super) plain: Batches,
    pub(super) rows: Kept<[Row]>,
    pub(super) refused: Vec<usize>,
    pub(super) verdict: Kept<[u8]>,
    pub(super) row: Kept<[Row]>,
    pub(super) word: Kept<[u64]>,
    pub(super) textures: Kept<[i32]>,
    pub(super) maps: Kept<[[i32; MAPS]]>,
    pub(super) authored: Kept<[AtomicUsize]>,
    pub(super) ring: Kept<[i32]>,
    /// By object, what it rides and what it is: nothing.
    pub(super) rides: Kept<[u32]>,
    pub(super) seam: Kept<[u32]>,
    pub(super) arena: Arena,
    pub(super) levels: stage::Levels,
    pub(super) leaves: bool,
    pub(super) keys: keep::Keys,
    pub(super) clocks: keep::Clocks,
    pub(super) flags: u32,
    pub(super) asks: u32,
    pub(super) area: u64,
    /// Which of the kept passes a frame is.
    pub(super) kept: i32,
    /// How far the first plane lies from where it did.
    pub(super) turned: f32,
    /// Somebody is wet or bloody.
    pub(super) any_wet: bool,
    pub(super) was: Vec<Source>,
}

pub(super) struct Shown {
    pub(super) answer: i32,
    pub(super) did: Routed,
    pub(super) built: Built,
    pub(super) batch: Vec<Batch>,
    pub(super) source: Vec<Source>,
    pub(super) tasks: Vec<Task>,
}

impl Shown {
    pub(super) fn slots(&self) -> Vec<i32> {
        self.source.iter().map(|s| s.slot as i32).collect()
    }

    /// What is drawn, whatever its place and its batch.
    pub(super) fn drawn(&self) -> Vec<(u8, u32, u32, u32)> {
        let mut all: Vec<_> = self.source.iter().map(|s| (self.batch[s.batch as usize].cls, s.slot, s.index_count, s.base_vertex)).collect();
        all.sort();
        all
    }
}

impl Show {
    pub(super) fn new() -> Self {
        let mut w = World::new();
        w.parts = Kept::new(RecordTable::new(32, false, true));
        w.objects = Kept::new(RecordTable::new(32, false, true));
        for _ in 1..N {
            w.parts.alloc();
            w.objects.alloc();
        }
        let arena = Arena::default();
        for id in 0..RANGES {
            arena.row_made(id);
        }
        let make = || {
            let mark = |range| MARKED.with(|m| m.borrow_mut().push(range));
            // SAFETY: all of it lives as long as the show, and what moves is named before each pass.
            unsafe { Batches::over(w.seated.seats.view(), w.route.scene, &raw const *arena, mark, RANGES) }
        };
        let (b, plain) = (make(), make());
        let rows = Kept::all(Row::default(), N);
        Self {
            b,
            plain,
            rows,
            refused: Vec::new(),
            verdict: Kept::all(0, N),
            row: Kept::all(Row::default(), N),
            word: Kept::all(0, N),
            textures: Kept::all(1, N),
            maps: Kept::all([0; MAPS], N),
            // SAFETY: numbers.
            authored: unsafe { Kept::zeroed(32) },
            ring: Kept::all(-1, DISSOLVED_RING),
            rides: Kept::all(0, 32),
            seam: Kept::all(0, 32),
            arena,
            levels: stage::Levels::default(),
            leaves: false,
            keys: keep::Keys::default(),
            clocks: keep::Clocks::default(),
            flags: AREA,
            asks: SEEN,
            area: 1,
            kept: 0,
            turned: 0.0,
            any_wet: false,
            was: Vec::new(),
            w,
        }
    }

    /// `part` sits down at `x`, with a mesh of its own.
    pub(super) fn sit(&mut self, part: usize, cls: u8, x: f32) -> usize {
        let i = self.w.sit(part, cls, x);
        self.rows[i] = Row { index_count: 300 + 3 * part as i32, index_at: 200 * part as isize, base_vertex: part as i32, tid: part as i32, mode: TRIANGLES, ..Row::default() };
        self.w.seated.at.lit[i] = 1;
        self.w.seated.at.feat[i] = [0.0; 4];
        self.maps[i] = [part as i32; MAPS];
        i
    }

    pub(super) fn seat(&self, part: usize) -> usize {
        self.w.seat(part)
    }

    /// The scene says that something of `part` is another.
    pub(super) fn mark(&mut self, part: usize) {
        let still = self.w.seated.db.flags[part] != 0;
        self.w.parts.mark(part, 1, |_| still);
    }

    pub(super) fn mark_object(&mut self, o: usize) {
        let still = self.w.seated.db.flags[o] != 0;
        self.w.objects.mark(o, 1, |_| still);
    }

    /// The stage of the ranks that were routed.
    pub(super) fn stage(&mut self, routed: i32) {
        for k in 0..routed as usize {
            let i = self.w.slot[k] as usize;
            let t = &self.w.seated.at;
            let (cls, feat) = (self.w.cls[k], t.feat[i][0] as i32);
            let r = Row {
                slot: i as i32,
                cls,
                dissolves: self.w.cut[k],
                lit: t.lit[i],
                no_cull: t.two_sided[i],
                wash: t.wash[i],
                decal: self.w.decal[i],
                src: self.w.src[i],
                dst: self.w.dst[i],
                feat,
                ..self.rows[i]
            };
            self.row[k] = r;
            self.word[k] = cut::word::of(&r);
            self.verdict[k] = if self.refused.contains(&i) { REFUSED } else { STAGED };
        }
    }

    /// One frame of a pass, in the game's order.
    pub(super) fn pass(&mut self, bare: bool) -> Shown {
        self.pass_with(bare, |_| {})
    }

    /// The same; `late` comes between the cut and the draws, as a worker that hung may.
    pub(super) fn pass_with(&mut self, bare: bool, late: impl FnOnce(&mut Self)) -> Shown {
        self.w.frame += 1;
        self.w.seated.step(5);
        let mut route = self.w.told(self.asks);
        route.planes[0].offset += self.turned;
        // SAFETY: numbers and pointers, of which those that are read are put in below.
        let mut stage: stage::Pass = unsafe { core::mem::zeroed() };
        (stage.slot, stage.verdict, stage.row, stage.word) = (self.w.slot.lent(), self.verdict.lent(), self.row.lent(), self.word.lent());
        (stage.sphere, stage.textures, stage.texture_serial) = (self.w.sphere.lent(), self.textures.lent(), 1);
        (stage.authored, stage.levels, stage.leaves) = (self.authored.lent(), self.levels, self.leaves.into());
        (stage.record, stage.any_wet) = (self.w.record.lent(), self.any_wet.into());
        let mut keys = self.keys;
        keys.area.order += self.w.seated.order.books().still_keys;
        let p = Pass {
            route: &raw const route,
            stage: &raw const stage,
            maps: self.maps.lent(),
            fluid: core::ptr::null(),
            dissolved: self.ring.lent(),
            area: self.area,
            keys,
            clocks: self.clocks,
            flags: self.flags | if bare { BARE } else { 0 },
            kept: self.kept,
            fluid_words: 0,
        };
        let mut scene = self.w.route.scene;
        (scene.db.obj_attach, scene.db.obj_seam) = (self.rides.lent(), self.seam.lent());
        (self.b.scene, self.plain.scene) = (scene, scene);
        (self.b.arena, self.plain.arena) = (&raw const *self.arena, &raw const *self.arena);
        let mut did = Routed::nothing();
        // SAFETY: every column has a row for each slot, part or object.
        let answer = unsafe {
            let (w, b) = (&mut self.w, if bare { &mut self.plain } else { &mut self.b });
            let answer = b.again(&p, &mut w.route, &w.seated.order, &mut w.seated.grid, &mut did);
            if answer != KEPT {
                b.whole(&p, answer == PREPARED, &mut w.route, &w.seated.order, &mut w.seated.grid, &mut did);
            }
            answer
        };
        self.stage(did.count);
        // SAFETY: as above.
        unsafe { if bare { &mut self.plain } else { &mut self.b }.cut(&p) };
        late(self);
        let b = if bare { &mut self.plain } else { &mut self.b };
        // SAFETY: as above.
        let built = unsafe { b.draw(&p) };
        let n = built.draws as usize;
        let tasks = b.tasks.clone();
        assert_eq!(tasks.len(), built.task_count as usize);
        Shown { answer, did, built, batch: b.batch[..built.batches as usize].to_vec(), source: b.source[..n].to_vec(), tasks }
    }

    /// A frame whose draws are held against those of a pass that keeps nothing.
    pub(super) fn frame(&mut self) -> Shown {
        let s = self.pass(false);
        self.sound(&s);
        let plain = self.pass(true);
        // what is kept of an area is drawn wherever the camera looks
        let seen = |d: &(u8, u32, u32, u32)| {
            let x = self.w.sphere[d.1 as usize][0] - self.w.x;
            self.flags & AREA == 0 || x > -1.0 && x < 51.0
        };
        let (mut drawn, plain_drawn) = (s.drawn(), plain.drawn());
        let all = drawn.len();
        drawn.retain(|d| seen(d) || plain_drawn.contains(d));
        assert_eq!(drawn, plain_drawn, "all that is there is drawn, and as it is");
        if drawn.len() < all {
            return s;
        }
        let (a, b) = (&s.built, &plain.built);
        assert_eq!((a.triangles, a.charted, a.two_sided, a.gobs), (b.triangles, b.charted, b.two_sided, b.gobs));
        assert_eq!(a.fading + i64::from(s.did.fading), i64::from(plain.did.fading));
        assert_eq!((a.spreads, a.spread), (b.spreads, b.spread));
        s
    }

    /// Every draw is one of its batch, whose terms are its own, and those that are said to stand do.
    pub(super) fn sound(&mut self, s: &Shown) {
        let n = s.source.len();
        let mut covered = std::vec![0; n];
        for (g, b) in s.batch.iter().enumerate() {
            assert!(b.len > 0, "batch {g} draws nothing");
            for k in b.start as usize..(b.start + b.len) as usize {
                covered[k] += 1;
                let d = &s.source[k];
                let i = d.slot as usize;
                assert_eq!((d.batch as usize, d.out_base as i32, self.b.slot[k]), (g, b.start, i as i32));
                assert_eq!((b.lit, b.no_cull, b.decal), (self.w.seated.at.lit[i], self.w.seated.at.two_sided[i], self.w.decal[i]));
            }
        }
        assert!(covered.iter().all(|&c| c == 1), "one batch a draw");
        assert!(s.batch.windows(2).all(|g| g[0].cls <= g[1].cls), "a class behind the other");
        let stand = if s.built.moved < 0 { n } else { s.built.moved as usize };
        assert!(stand <= n && self.was.get(..stand) == Some(&s.source[..stand]), "{stand} stand");
        assert!(s.built.moved >= 0 || self.was.len() == n);
        self.was.clone_from(&s.source);
    }

    /// A frame that takes down what stands still, and one that is laid between.
    pub(super) fn settle(&mut self) -> Shown {
        for _ in 0..4 {
            let s = self.frame();
            if s.answer == KEPT {
                return s;
            }
        }
        panic!("nothing is kept of a scene that stands still");
    }
}

/// All of `list`, or `one` of it for Miri, which takes seconds to lay out a scene.
pub(super) fn each<T>(list: &[T], one: usize) -> &[T] {
    if cfg!(miri) { &list[one..=one] } else { list }
}

/// A part of each class, still and moving; every one is in view.
pub(super) fn peopled() -> Show {
    let mut s = Show::new();
    for p in 1..20 {
        s.sit(p, (p % 5) as u8, 5.0 + p as f32);
    }
    s
}

#[test]
fn water_what_glows_and_glass_are_drawn_in_that_order_and_each_says_where_it_begins() {
    let mut s = Show::new();
    let i = [(1, 5), (2, 4), (3, 3), (4, 5), (5, 0)].map(|(part, cls)| s.sit(part, cls, part as f32));
    s.w.seated.told();
    let d = s.pass(true);
    assert_eq!(d.batch.iter().map(|b| b.cls).collect::<Vec<_>>(), [0, 3, 4, 5, 5]);
    assert_eq!(d.slots()[..3], [i[4], i[2], i[1]].map(|i| i as i32));
    assert_eq!((d.built.blended, d.built.water, d.built.glows, d.built.glass, d.built.batches), (1, 1, 2, 3, 5));
}

#[test]
fn draws_that_agree_are_one_batch_which_says_what_they_agree_in() {
    let mut s = Show::new();
    let i: [usize; 4] = core::array::from_fn(|k| s.sit(k + 1, 1, k as f32));
    for k in 0..3 {
        s.rows[i[k]].vao = 2;
    }
    s.rows[i[3]].vao = 3;
    s.w.coverage[i[3]] = 1;
    s.w.seated.at.two_sided[i[3]] = 1;
    s.w.seated.told();
    let d = s.pass(true);
    let [one, two] = d.batch[..] else { panic!("{:?}", d.batch) };
    let slots = d.slots();
    let first = Batch {
        start: 0,
        len: 3,
        vao: ARENA_FORMAT | 2,
        texture: s.rows[slots[0] as usize].tid,
        feat: 0,
        mode: TRIANGLES,
        cls: 1,
        src: 0,
        dst: 1,
        wash: 0,
        lit: 1,
        dissolves: 0,
        no_cull: 0,
        coverage: 0,
        decal: 0,
        stained: 0,
        kinds: 0,
    };
    assert_eq!(one, first);
    assert_eq!(two, Batch { start: 3, len: 1, vao: ARENA_FORMAT | 3, texture: s.rows[i[3]].tid, no_cull: 1, coverage: 1, ..first });
    let n = &d.built;
    assert_eq!((n.batches, n.draws, n.cutouts, n.coverage, n.blended, n.water, n.glows), (2, 4, 0, 1, 2, 2, 2));
    assert_eq!((n.two_sided, n.spreads, n.spread), (1, 1, [3.0, 0.0, 0.0, 1.0]));
    let r = s.rows[slots[1] as usize];
    let want = Source { index_count: r.index_count as u32, first_index: r.index_at as u32 / 2, base_vertex: r.base_vertex as u32, slot: slots[1] as u32, ..Source::default() };
    assert_eq!(d.source[1], want);
    // drawn with bound textures, each is a batch
    for k in i {
        s.w.seated.at.lit[k] = 0;
    }
    s.w.seated.told();
    assert_eq!(s.pass(true).batch.len(), 4);
    s.asks |= ask::BY_HANDLE;
    assert_eq!(s.pass(true).batch.len(), 2);
}

#[test]
fn a_batch_says_when_one_of_its_draws_is_wet_or_bloody() {
    let mut s = Show::new();
    let i: [usize; 4] = core::array::from_fn(|k| s.sit(k + 1, 0, k as f32));
    s.w.seated.at.two_sided[i[3]] = 1;
    s.w.seated.told();
    let mut said = |any: bool, lit: u8, word: f32| {
        s.any_wet = any;
        s.w.record[i[1]].ext[2][1] = word;
        i.iter().for_each(|&k| s.w.seated.at.lit[k] = lit);
        s.w.seated.told();
        s.pass(true).batch.iter().map(|b| (b.len, b.stained)).collect::<Vec<_>>()
    };
    for (word, stained) in [(0.0, 0), (15.0, 0), (16.0, 1), (-1.0, 1), (0.0, 0)] {
        assert_eq!(said(true, 1, word), [(3, stained), (1, 0)], "{word}");
    }
    assert_eq!(said(false, 1, 16.0), [(3, 0), (1, 0)], "nobody is, and the record is written anew before it is drawn");
    assert!(said(true, 0, 16.0).iter().all(|b| b.1 == 0), "a program that has no light does not read it");
}

/// A batch holds draws of several kinds, and names each that is among them.
#[test]
fn a_batch_names_the_kinds_of_its_draws() {
    let mut s = Show::new();
    let i: [usize; 4] = core::array::from_fn(|k| s.sit(k + 1, 0, k as f32));
    s.w.seated.at.two_sided[i[3]] = 1;
    s.w.seated.told();
    let mut named = |kinds: [u8; 4]| {
        i.iter().zip(kinds).for_each(|(&k, kind)| s.rows[k].kind = kind);
        s.pass(true).batch.iter().map(|b| (b.len, b.kinds)).collect::<Vec<_>>()
    };
    assert_eq!(named([0; 4]), [(3, 0), (1, 0)]);
    assert_eq!(named([0, 2, 0, 0]), [(3, 2), (1, 0)]);
    assert_eq!(named([3, 2, 0, 3]), [(3, 6), (1, 4)]);
    assert_eq!(named([0; 4]), [(3, 0), (1, 0)]);
}

#[test]
fn the_order_free_batches_are_a_run_and_their_programs_are_asked_for_once() {
    let mut s = Show::new();
    // two pairs, one of them twice; a pair that makes its own alpha, and a blend that is not plain
    for (p, feat, dst) in [(1, 0.0, 1), (2, 4.0, 1), (3, 4.0, 1), (5, 2.0, 1), (6, 0.0, 5), (7, 4.0, 1)] {
        let i = s.sit(p, 2, p as f32);
        s.w.seated.at.feat[i][0] = feat;
        s.w.dst[i] = dst;
        s.w.seated.at.two_sided[i] = (p == 7).into();
    }
    s.w.seated.told();
    let d = s.pass(true);
    let feats: Vec<_> = d.batch.iter().map(|b| (b.feat, b.len)).collect();
    assert_eq!(feats[..3], [(0, 1), (4, 2), (4, 1)]);
    assert_eq!((d.batch.len(), d.built.blended, d.built.free_from, d.built.free_to), (5, 0, 0, 3));
    let mut asked: Vec<_> = d.tasks.iter().map(|t| (t.what, t.range)).collect();
    asked.sort();
    assert_eq!(asked, [(tasks::ASK, 2), (tasks::ASK, 4)]);
    s.asks &= !ask::FREE;
    let d = s.pass(true);
    assert_eq!((d.built.free_from, d.built.free_to, d.tasks.len()), (0, 0, 0));
}

#[test]
fn a_mover_is_drawn_again_and_its_depth_is_the_one_it_left() {
    let mut s = Show::new();
    let i = s.sit(4, 0, 4.0);
    let mut test = |cls: u8, r: Row| {
        s.w.seated.at.cls[i] = cls;
        s.w.seated.told();
        s.rows[i] = r;
        let d = s.pass(true);
        (d.built.movers == 1).then(|| (s.plain.mover[0], d.built.posed, d.built.dangly))
    };
    let r = Row { moved: 1, joins: 1, mode: TRIANGLES, index_count: 3, ..Row::default() };
    let with = |test: usize| Mover { draw: 0, test: test as u8 };
    assert_eq!(test(0, r), Some((with(NEARER), 0, 0)));
    assert_eq!(test(0, Row { cuts: 1, posed: 1, ..r }), Some((with(EQUAL), 1, 0)), "it cuts in the prepass");
    assert_eq!(test(1, Row { dangly: 1, ..r }), Some((with(EQUAL), 0, 1)));
    assert_eq!(test(0, Row { moved: 0, ..r }), None);
    assert_eq!(test(0, Row { joins: 0, ..r }), None);
}

/// Range `id` of three levels, at 100 times its number.
pub(super) fn meshed(s: &mut Show, id: u32, count: [i32; 3], gain: [u8; 2]) {
    let first = core::array::from_fn(|k| 100 * id as i32 + 10 * k as i32);
    s.arena.row_made(id as usize).write(&Seen { id, count, first, gain, base: 7 * id as i32, sig: u64::from(id), ..Seen::default() });
}

#[test]
fn a_level_is_the_gpus_pick_or_the_rows() {
    let mut s = Show::new();
    meshed(&mut s, 5, [60, 30, 12], [0, 0]);
    let i = s.sit(1, 0, 40.0);
    s.flags |= LEVELS;
    let row = Row { range: 5, level: 1, index_count: 60, index_at: 1000, index_count1: 30, index_at1: 1020, index_count2: 12, index_at2: 1040, mode: TRIANGLES, ..Row::default() };
    s.rows[i] = row;
    let runs = |d: &Shown| {
        let s = d.source[0];
        ([s.index_count, s.first_index, s.base_vertex], [s.index_count1, s.first_index1], [s.index_count2, s.first_index2])
    };
    let d = s.pass(true);
    assert_eq!(runs(&d), ([60, 500, 0], [30, 510], [12, 520]), "the GPU has all three");
    assert_eq!(d.built.triangles, [0, 10, 0]);
    // the level is the row's
    for (level, want, triangles) in [(0, [60, 500, 0], [20, 0, 0]), (1, [30, 510, 35], [0, 10, 0]), (2, [12, 520, 35], [0, 0, 4])] {
        s.asks &= !ask::GPU_CULL;
        s.rows[i].level = level;
        let d = s.pass(true);
        assert_eq!((runs(&d), d.built.triangles), ((want, [0, 0], [0, 0]), triangles), "level {level}");
    }
    // nobody has the range any more, or there never was one: what the row says is drawn
    for range in [5 | 1 << 20, 9, -1, i32::MAX, i32::MIN] {
        s.rows[i].range = range;
        assert_eq!(runs(&s.pass(true)).0, [60, 500, 0], "range {range}");
    }
    s.asks |= ask::GPU_CULL;
    s.rows[i] = Row { base_only: 1, level: 0, ..row };
    assert_eq!(runs(&s.pass(true)), ([60, 500, 0], [0, 0], [0, 0]), "its whole mesh at every distance");
    s.flags &= !LEVELS;
    assert_eq!(s.pass(true).built.triangles, [0; 3]);
}

#[test]
fn a_crown_on_ground_thins_and_nothing_else_there_does() {
    let mut s = Show::new();
    meshed(&mut s, 5, [60, 30, 12], [9, 0]);
    let i = s.sit(1, 2, 40.0);
    s.flags |= LEVELS;
    s.leaves = true;
    s.rows[i] = Row { range: 5, base_only: 1, index_count: 60, index_at: 1000, mode: TRIANGLES, ..Row::default() };
    let far = |s: &mut Show| {
        let d = s.pass(true);
        (d.source[0].index_count1, d.source[0].index_count2, d.built.triangles)
    };
    assert_eq!(far(&mut s), (30 | 9 << 24, 0, [20, 0, 0]), "the level with a share of its cards alone");
    // far enough for the coarsest, which it has not got: the one before it
    s.levels = stage::Levels { scale: 1.0, px1: 1e6, px2: 1e6, bias: 1.0, on: 1, ..stage::Levels::default() };
    assert_eq!(far(&mut s).2, [0, 10, 0]);
    s.authored[1].store(1, Relaxed);
    assert_eq!(far(&mut s), (0, 0, [20, 0, 0]), "a model with levels of its own");
    s.authored[1].store(0, Relaxed);
    s.leaves = false;
    assert_eq!(far(&mut s), (0, 0, [20, 0, 0]));
    s.leaves = true;
    // where the GPU picks, one that draws a share of its cards is picked by its distance alone, whatever the row says
    let row = s.rows[i];
    s.rows[i] = Row { base_only: 0, level: 0, index_count1: 30, gain1: 9, ..row };
    assert_eq!(far(&mut s), (30 | 9 << 24, 0, [0, 10, 0]));
    s.rows[i] = Row { gain1: 0, ..s.rows[i] };
    assert_eq!(far(&mut s), (30, 0, [20, 0, 0]));
    s.rows[i] = row;
    s.w.seated.at.cls[i] = 0;
    s.w.seated.told();
    s.w.seated.still_moved();
    assert_eq!(far(&mut s), (0, 0, [20, 0, 0]), "no card");
}

#[test]
fn a_charted_copy_is_drawn_where_it_is_of_the_mesh() {
    let mut s = Show::new();
    meshed(&mut s, 5, [60, 30, 12], [0, 0]);
    meshed(&mut s, 8, [63, 33, 15], [0, 9]);
    let i = s.sit(1, 0, 4.0);
    s.rows[i] = Row { range: 5, bakeable: 1, level: 1, index_count: 60, index_at: 1000, mode: TRIANGLES, ..Row::default() };
    s.flags |= CHARTS;
    let task = |what| std::vec![Task { what, slot: i as i32, range: 5 }];
    let told = |s: &mut Show, c: Chart| {
        for b in [&mut s.b, &mut s.plain] {
            b.chart[5] = c;
        }
        let d = s.pass(true);
        (d.source[0].index_count, d.source[0].index_count1, d.source[0].base_vertex, d.built.charted, d.tasks)
    };
    let own = |tasks| (60, 0, 0, 0, tasks);
    assert_eq!(told(&mut s, Chart::default()), own(std::vec![]), "nobody may ask");
    s.flags |= OFFERS;
    assert_eq!(told(&mut s, Chart::default()), own(task(tasks::OFFER)));
    let there = Chart { sig: 5, range: 8, known: 1 };
    assert_eq!(told(&mut s, there), (63, 33, 56, 21, task(tasks::DREW)));
    assert_eq!(told(&mut s, Chart { range: 0, ..there }), own(std::vec![]), "it is being made, or cannot be");
    assert_eq!(told(&mut s, Chart { sig: 6, ..there }), own(task(tasks::OFFER)), "of whoever had the seat before");
    assert_eq!(told(&mut s, Chart { range: 9, ..there }), own(std::vec![]), "the copy is gone");
    told(&mut s, there);
    assert_eq!(s.plain.source[0].index_count2, 0, "no share of its cards for who has none");
    s.asks &= !ask::GPU_CULL;
    assert_eq!(told(&mut s, there).0, 33, "the row's level");
    s.asks |= ask::GPU_CULL;
    s.flags &= !CHARTS;
    assert_eq!(told(&mut s, there), own(std::vec![]));
}
