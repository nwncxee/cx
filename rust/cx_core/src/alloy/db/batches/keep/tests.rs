extern crate std;

mod meshes;

use super::super::super::{cut, stage};
use super::super::flags::*;
use super::super::*;
use super::answers::{KEPT, PREPARED};
use super::{Charted, DISSOLVED_RING, route::flags as ask};
use crate::alloy::db::arena::shared::{Seen, Shared as Arena};
use crate::alloy::db::order::tests::N;
use crate::alloy::db::record_table::{RecordTable, STATIC_RING};
use crate::alloy::db::route::tests::World;
use crate::alloy::db::stage::{STAGED, Unseen};
use core::cell::RefCell;
use core::sync::atomic::AtomicUsize;

const SEEN: u32 = ask::PERSPECTIVE | ask::LISTED | ask::FREE | ask::GPU_CULL;
const TRIANGLES: u32 = 4;
/// What the stage left out.
const REFUSED: u8 = STAGED + 1;
/// Seats of the arena.
const RANGES: usize = 64;

std::thread_local! {
    static MARKED: RefCell<Vec<i32>> = const { RefCell::new(Vec::new()) };
}

/// A pass from the route to its draws. The stage is played: a slot's row is what [`Show::rows`] says.
struct Show {
    w: World,
    b: Batches,
    /// Never keeps anything.
    plain: Batches,
    rows: Kept<[Row]>,
    refused: Vec<usize>,
    verdict: Kept<[u8]>,
    row: Kept<[Row]>,
    word: Kept<[u64]>,
    textures: Kept<[i32]>,
    maps: Kept<[[i32; MAPS]]>,
    authored: Kept<[AtomicUsize]>,
    ring: Kept<[i32]>,
    /// By object, what it rides and what it is: nothing.
    rides: Kept<[u32]>,
    seam: Kept<[u32]>,
    arena: Arena,
    levels: stage::Levels,
    leaves: bool,
    keys: keep::Keys,
    clocks: keep::Clocks,
    flags: u32,
    asks: u32,
    area: u64,
    /// Which of the kept passes a frame is.
    kept: i32,
    /// How far the first plane lies from where it did.
    turned: f32,
    was: Vec<Source>,
}

struct Shown {
    answer: i32,
    did: Routed,
    built: Built,
    batch: Vec<Batch>,
    source: Vec<Source>,
    tasks: Vec<Task>,
}

impl Shown {
    fn slots(&self) -> Vec<i32> {
        self.source.iter().map(|s| s.slot as i32).collect()
    }

    /// What is drawn, whatever its place and its batch.
    fn drawn(&self) -> Vec<(u8, u32, u32, u32)> {
        let mut all: Vec<_> = self.source.iter().map(|s| (self.batch[s.batch as usize].cls, s.slot, s.index_count, s.base_vertex)).collect();
        all.sort();
        all
    }
}

impl Show {
    fn new() -> Self {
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
            was: Vec::new(),
            w,
        }
    }

    /// `part` sits down at `x`, with a mesh of its own.
    fn sit(&mut self, part: usize, cls: u8, x: f32) -> usize {
        let i = self.w.sit(part, cls, x);
        self.rows[i] = Row { index_count: 300 + 3 * part as i32, index_at: 200 * part as isize, base_vertex: part as i32, tid: part as i32, mode: TRIANGLES, ..Row::default() };
        self.w.seated.at.lit[i] = 1;
        self.w.seated.at.feat[i] = [0.0; 4];
        self.maps[i] = [part as i32; MAPS];
        i
    }

    fn seat(&self, part: usize) -> usize {
        self.w.seat(part)
    }

    /// The scene says that something of `part` is another.
    fn mark(&mut self, part: usize) {
        let still = self.w.seated.db.flags[part] != 0;
        self.w.parts.mark(part, 1, |_| still);
    }

    fn mark_object(&mut self, o: usize) {
        let still = self.w.seated.db.flags[o] != 0;
        self.w.objects.mark(o, 1, |_| still);
    }

    /// The stage of the ranks that were routed.
    fn stage(&mut self, routed: i32) {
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
    fn pass(&mut self, bare: bool) -> Shown {
        self.pass_with(bare, |_| {})
    }

    /// The same; `late` comes between the cut and the draws, as a worker that hung may.
    fn pass_with(&mut self, bare: bool, late: impl FnOnce(&mut Self)) -> Shown {
        self.w.frame += 1;
        self.w.seated.step(5);
        let mut route = self.w.told(self.asks);
        route.planes[0].offset += self.turned;
        // SAFETY: numbers and pointers, of which those that are read are put in below.
        let mut stage: stage::Pass = unsafe { core::mem::zeroed() };
        (stage.slot, stage.verdict, stage.row, stage.word) = (self.w.slot.lent(), self.verdict.lent(), self.row.lent(), self.word.lent());
        (stage.sphere, stage.textures, stage.texture_serial) = (self.w.sphere.lent(), self.textures.lent(), 1);
        (stage.authored, stage.levels, stage.leaves) = (self.authored.lent(), self.levels, self.leaves.into());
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
    fn frame(&mut self) -> Shown {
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
    fn sound(&mut self, s: &Shown) {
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
    fn settle(&mut self) -> Shown {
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
fn each<T>(list: &[T], one: usize) -> &[T] {
    if cfg!(miri) { &list[one..=one] } else { list }
}

/// A part of each class, still and moving; every one is in view.
fn peopled() -> Show {
    let mut s = Show::new();
    for p in 1..20 {
        s.sit(p, (p % 5) as u8, 5.0 + p as f32);
    }
    s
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
fn meshed(s: &mut Show, id: u32, count: [i32; 3], gain: [u8; 2]) {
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

#[test]
fn what_stands_still_is_kept_and_only_the_rest_is_routed() {
    for area in [AREA, 0] {
        let mut s = peopled();
        s.flags = area;
        let first = s.frame();
        assert_eq!((first.answer, first.built.moved), (keep::answers::NO, 0));
        let kept = s.settle();
        assert_eq!((kept.built.kept, kept.built.taken), (1, 0));
        assert!(kept.did.count < first.did.count, "{} of {}", kept.did.count, first.did.count);
        let again = s.frame();
        assert_eq!((again.answer, again.built.moved, again.built.kept), (KEPT, -1, 1), "every draw stands");
        // one that moves is drawn anew, and those that stand still are not
        let mover = s.seat(4);
        s.rows[mover].base_vertex = 99;
        let moved = s.frame();
        let at = moved.source.iter().position(|d| d.slot == mover as u32).unwrap();
        assert_eq!((moved.answer, moved.built.moved as usize), (KEPT, at));
        // and one more, so that the end is another
        s.sit(20, 0, 9.0);
        if area == AREA {
            assert_eq!(s.frame().answer, KEPT, "a mover is nobody's who stands");
        }
    }
}

#[test]
fn a_pass_that_keeps_nothing_leaves_what_is_kept() {
    let mut s = peopled();
    s.settle();
    s.flags |= BARE;
    let bare = s.pass(false);
    assert_eq!((bare.answer, bare.built.kept, bare.built.moved), (0, 0, 0));
    s.flags &= !BARE;
    s.was = bare.source;
    let d = s.frame();
    assert_eq!((d.answer, d.built.moved), (KEPT, 0), "laid down anew, for another pass was drawn in between");
}

/// Everything that a pass is made of and no part says.
#[test]
#[cfg_attr(miri, ignore = "compares numbers in safe code, with a scene for each")]
fn every_key_by_itself_takes_down_anew() {
    type Turn = fn(&mut Show);
    let both: [(&str, Turn); 18] = [
        ("handles", |s| s.keys.handles += 1),
        ("world textures", |s| s.keys.world_textures += 1),
        ("scene", |s| s.keys.scene += 1),
        ("switches", |s| s.keys.switches ^= 4),
        ("epoch", |s| s.keys.epoch += 1),
        ("still", |s| s.keys.still += 1),
        ("falls", |s| s.keys.falls += 1),
        ("fluid", |s| s.keys.fluid += 1),
        ("order", |s| s.keys.order += 1),
        ("textures", |s| s.keys.textures += 1),
        ("charts", |s| s.keys.charts += 1),
        ("levels", |s| s.keys.levels += 1),
        ("ghost", |s| s.keys.ghost += 0.5),
        ("mirror", |s| s.keys.mirror += 0.5),
        ("the other kind", |s| s.flags ^= AREA),
        ("unsettled", |s| s.flags ^= UNSETTLED),
        ("charting", |s| s.flags ^= CHARTING),
        ("hung", |s| s.flags ^= HUNG),
    ];
    let area: [(&str, Turn); 2] = [("seats", |s| s.keys.area.seats += 1), ("order", |s| s.keys.area.order += 1)];
    let view: [(&str, Turn); 14] = [
        ("seats", |s| s.keys.view.seats += 1),
        ("tenancy", |s| s.keys.view.tenancy += 1),
        ("player", |s| s.keys.view.player += 1),
        ("scale", |s| s.keys.view.scale += 1.0),
        ("px1", |s| s.keys.view.px1 += 1.0),
        ("px2", |s| s.keys.view.px2 += 1.0),
        ("bias", |s| s.keys.view.bias += 1.0),
        ("char px1", |s| s.keys.view.char_px1 += 1.0),
        ("char px2", |s| s.keys.view.char_px2 += 1.0),
        ("switches", |s| s.keys.view.switches ^= 1),
        ("eye", |s| s.w.x += 0.001),
        ("planes", |s| s.w.x += 1.0),
        ("planes alone", |s| s.turned = 0.1),
        ("no number", |s| s.w.x = f32::NAN),
    ];
    let try_all = |kind: u32, turns: &[(&str, Turn)], stands: bool| {
        for (name, turn) in turns {
            let mut s = Show::new();
            for p in 1..8 {
                s.sit(p, (p % 3) as u8, 5.0 + p as f32);
            }
            s.flags = kind;
            s.settle();
            turn(&mut s);
            assert_eq!(s.pass(false).answer == KEPT, stands, "{name} of {kind}");
        }
    };
    try_all(AREA, &both, false);
    try_all(0, &both, false);
    try_all(AREA, &[("stale", |s| s.flags |= STALE)], false);
    try_all(AREA, &area, false);
    try_all(0, &area, true);
    try_all(0, &view, false);
    try_all(AREA, &view, true);
}

/// A scene of still parts that is kept; the pass after `turn` is answered, and who is out of what is kept then.
fn after(turn: impl FnOnce(&mut Show)) -> (Show, i32, Vec<usize>) {
    let mut s = Show::new();
    for p in 1..8 {
        s.sit(p, (p % 3) as u8, 5.0 + p as f32);
    }
    s.settle();
    turn(&mut s);
    let answer = s.frame().answer;
    let out = (1..8).filter(|&p| p % 4 != 0 && s.b.kept[0].mask[0] >> s.seat(p) & 1 == 0).collect();
    (s, answer, out)
}

#[test]
fn who_is_marked_is_kept_out_for_a_while_and_then_for_good() {
    let (mut s, answer, out) = after(|s| {
        let i = s.seat(3);
        s.rows[i].base_vertex = 77;
        s.mark(3);
    });
    assert_eq!((answer, out), (0, std::vec![3]), "the others are taken down anew without it");
    let i = s.seat(3);
    assert_eq!(s.settle().answer, KEPT);
    assert_eq!((s.b.gate(i).cooling().strikes, s.b.gate(i).cooling().until > s.w.frame && s.b.gate(i).cooling().until < i32::MAX), (1, true));
    s.w.frame = s.b.gate(i).cooling().until;
    s.keys.epoch += 1;
    s.settle();
    assert_eq!(s.b.kept[0].mask[0] >> i & 1, 1, "it stood still in the meantime");
    s.mark(3);
    assert_eq!(s.frame().answer, 0);
    assert_eq!((s.b.gate(i).cooling().strikes, s.b.gate(i).cooling().until), (2, i32::MAX));
    // the area is left, and nobody is kept out of the next
    s.area += 1;
    s.keys.epoch += 1;
    s.settle();
    assert_eq!((s.b.gate(i).cooling().until, s.b.kept[0].mask[0] >> i & 1), (0, 1));
}

#[test]
fn whatever_happens_to_a_part_or_its_object_is_seen() {
    type Turn = fn(&mut Show);
    let turns: [(&str, Turn); 9] = [
        ("marked object", |s| s.mark_object(3)),
        ("a mark long ago", |s| {
            s.mark(3);
            for _ in 0..=STATIC_RING {
                s.mark(21);
            }
        }),
        ("a mark of an object long ago", |s| {
            s.mark_object(3);
            for _ in 0..=STATIC_RING {
                s.mark_object(21);
            }
        }),
        ("shown", |s| {
            (s.w.shown[3], s.w.level[3]) = (1, 0);
            s.clocks.shown += 1;
        }),
        ("wet", |s| {
            s.w.wet[3] = 16;
            s.asks |= ask::ANY_WET;
            s.clocks.wet += 1;
        }),
        ("bobs", |s| {
            s.w.bobs[3] = 1;
            s.asks |= ask::ANY_BOBS;
            s.clocks.bobs += 1;
        }),
        ("unseen", |s| {
            s.w.unseen[3] = Unseen { amount: 0.5, on: 0 };
            s.flags |= UNSEEN;
        }),
        ("dissolves", |s| {
            s.w.dissolve[3] = 0.5;
            s.clocks.dissolve += 1;
            s.ring[s.clocks.dissolve as usize % DISSOLVED_RING] = 3;
        }),
        ("dissolves, long ago", |s| {
            s.w.dissolve[3] = 0.5;
            s.clocks.dissolve += DISSOLVED_RING as i32 + 1;
        }),
    ];
    for (name, turn) in each(&turns, 1) {
        let (s, answer, out) = after(turn);
        assert_eq!((answer, out), (0, std::vec![3]), "{name}");
        let good = name.starts_with("dissolves");
        assert_eq!(s.b.gate(s.seat(3)).cooling().until == i32::MAX, good, "{name}");
    }
    let stand: [(&str, Turn); 5] = [
        ("nothing", |_| {}),
        ("a mover", |s| s.mark(4)),
        ("a mover's object", |s| s.mark_object(4)),
        ("clocks alone", |s| {
            s.clocks.shown += 1;
            s.clocks.wet += 1;
            s.clocks.bobs += 1;
            s.asks |= ask::ANY_WET | ask::ANY_BOBS;
        }),
        ("a ring of nobody", |s| {
            s.clocks.dissolve += 3;
            for (k, part) in [(1, 31), (2, i32::MAX), (3, i32::MIN)] {
                s.ring[k] = part;
            }
        }),
    ];
    for (name, turn) in each(&stand, 4) {
        let (_, answer, out) = after(turn);
        assert_eq!((answer, out), (KEPT, std::vec![]), "{name}");
    }
}

#[test]
fn many_objects_marked_at_once_are_all_kept_out() {
    let (_, answer, out) = after(|s| {
        for o in [3, 21, 5, 4] {
            s.mark_object(o);
        }
    });
    assert_eq!((answer, out), (0, std::vec![3, 5]));
}

#[test]
fn who_is_kept_out_is_marked_for_nothing() {
    let (mut s, ..) = after(|s| s.mark(3));
    s.settle();
    s.mark(3);
    s.mark_object(3);
    assert_eq!(s.frame().answer, KEPT, "nothing that is kept is of it");
}

#[test]
fn only_a_part_that_begins_to_dissolve_or_ceases_to_is_drawn_otherwise() {
    let cross = |s: &mut Show, part: usize, to: f32| {
        s.w.dissolve[part] = to;
        s.clocks.dissolve += 1;
        s.ring[s.clocks.dissolve as usize % DISSOLVED_RING] = part as i32;
        s.frame().answer
    };
    let mut s = Show::new();
    for p in 1..8 {
        s.sit(p, 0, 5.0 + p as f32);
    }
    // in an area one that dissolves is not kept
    s.flags = 0;
    let i = s.seat(6);
    s.w.seated.at.feat[i][0] = 3.0;
    s.w.dissolve[3] = 0.5;
    s.settle();
    assert_eq!(cross(&mut s, 3, 0.25), KEPT, "it dissolves still");
    assert_eq!(cross(&mut s, 6, 0.25), KEPT, "a pair that is not cut");
    assert_ne!(cross(&mut s, 3, 1.0), KEPT);
    // all is taken down once more, and what dissolved then is not what does now
    s.b.forget();
    s.was.clear();
    s.settle();
    assert_ne!(cross(&mut s, 3, 0.5), KEPT);
}

#[test]
fn a_part_that_is_no_still_one_is_found_as_it_is_drawn() {
    let turns: [fn(&mut Row); 3] = [|r| r.moved = 1, |r| r.posed = 1, |r| r.dangly = 1];
    for turn in each(&turns, 0) {
        let mut s = peopled();
        let i = s.seat(1);
        turn(&mut s.rows[i]);
        s.frame();
        assert_eq!((s.b.kept[0].valid, s.b.gate(i).cooling().strikes), (false, 1));
        assert_eq!(s.settle().answer, KEPT);
    }
    let mut s = peopled();
    s.w.gate(s.seat(1)).tex_stale.store(1, Relaxed);
    s.frame();
    assert!(!s.b.kept[0].valid, "a texture of it retired");
}

#[test]
fn a_pass_with_a_texture_that_retired_is_not_kept() {
    let mut s = peopled();
    s.flags |= STALE;
    s.frame();
    assert!(!s.b.kept[0].valid, "one of somebody's did");
}

#[test]
fn a_view_stands_only_with_the_visible_set_it_was_taken_from() {
    let mut s = peopled();
    s.flags = 0;
    s.settle();
    assert_eq!(s.frame().answer, KEPT);
    s.w.route.forget();
    assert_eq!(s.frame().answer, PREPARED);
}

/// Two passes of a frame that are both kept take turns in the same lists.
#[test]
fn two_kept_passes_take_turns() {
    let mut s = peopled();
    s.settle();
    s.kept = 1;
    // the other draws less of it
    let i = s.seat(1);
    s.refused.push(i);
    s.settle();
    s.refused.clear();
    for k in [0, 1, 1, 0, 0] {
        s.kept = k;
        let d = s.pass(false);
        assert_eq!(d.answer, KEPT);
        s.sound(&d);
    }
}

#[test]
fn what_is_kept_moves_with_the_movers_before_it() {
    let mut s = Show::new();
    for (p, cls) in [(1, 0), (4, 0), (8, 0), (5, 1), (6, 1)] {
        s.sit(p, cls, 5.0 + p as f32);
        let i = s.seat(p);
        // a batch of its own
        s.rows[i].vao = p as i32;
    }
    assert_eq!(s.settle().slots().len(), 5);
    let mover = s.seat(8);
    for gone in [true, false, true, false] {
        s.refused.clear();
        if gone {
            s.refused.push(mover);
        }
        let d = s.frame();
        assert_eq!((d.answer, d.built.draws, d.built.batches), (KEPT, 5 - i32::from(gone), 5 - i32::from(gone)));
        assert!(d.built.moved >= 0);
    }
}

/// A draw behind the last pass's end is new, though it lies there from before.
#[test]
fn a_mover_that_comes_back_is_another_draw() {
    let mut s = peopled();
    s.settle();
    let last = s.frame().source.last().unwrap().slot as usize;
    s.refused.push(last);
    s.frame();
    s.refused.clear();
    let d = s.frame();
    assert!(d.answer == KEPT && d.built.moved >= 0 && d.built.moved < d.built.draws);
}

#[test]
fn a_part_without_bounds_says_nothing_of_how_far_apart_the_others_are() {
    let mut s = Show::new();
    for p in [1, 2, 3] {
        let i = s.sit(p, 0, p as f32);
        s.w.coverage[i] = 1;
    }
    let i = s.seat(3);
    s.w.sphere[i] = [900.0, 0.0, 0.0, NEVER_CULL];
    let d = s.pass(true);
    assert_eq!((d.built.spreads, d.built.spread, d.batch[0].coverage), (1, [1.0, 0.0, 0.0, 1.0], 0));
    s.settle();
}

#[test]
fn a_part_that_fades_is_counted_whether_it_is_kept_or_not() {
    let mut s = peopled();
    s.w.through[1] = 0.5;
    s.w.through[16] = 0.5;
    let d = s.settle();
    assert_eq!((d.built.fading, d.did.fading), (1, 1));
}

#[test]
fn a_part_that_goes_is_in_no_batch() {
    let mut s = peopled();
    s.settle();
    let i = s.seat(3);
    s.w.seated.go(3);
    s.mark(3);
    s.keys.area.seats += 1;
    // its slot is the next one's
    assert_eq!(s.sit(21, 0, 6.0), i);
    let d = s.frame();
    assert_eq!((d.answer, d.source.iter().find(|d| d.slot == i as u32).map(|d| d.base_vertex)), (0, Some(21)));
}

#[test]
fn who_has_no_textures_yet_is_kept_out_until_they_are_there() {
    let mut s = peopled();
    let i = s.seat(1);
    s.textures[i] = 0;
    let first = s.frame();
    assert_eq!((first.answer, first.built.taken, s.b.kept[0].valid), (0, 0, false));
    assert_eq!(s.settle().built.kept, 1);
    assert_eq!((s.b.kept[0].mask[0] >> i & 1, s.b.gate(i).cooling().strikes), (0, 0));
    s.textures[i] = 1;
    s.w.frame = s.b.gate(i).cooling().until;
    s.keys.textures += 1;
    s.settle();
    assert_eq!(s.b.kept[0].mask[0] >> i & 1, 1);
}

#[test]
fn what_is_kept_marks_its_meshes_and_draws_its_copies() {
    let mut s = Show::new();
    meshed(&mut s, 5, [60, 30, 12], [0, 0]);
    meshed(&mut s, 8, [63, 33, 15], [0, 0]);
    let i = s.sit(1, 0, 4.0);
    s.rows[i] = Row { range: 5, bakeable: 1, index_count: 60, index_at: 1000, mode: TRIANGLES, ..Row::default() };
    s.flags |= CHARTS | LEVELS;
    for b in [&mut s.b, &mut s.plain] {
        b.chart[5] = Chart { sig: 5, range: 8, known: 1 };
    }
    MARKED.with(|m| m.borrow_mut().clear());
    s.frame();
    assert_eq!(MARKED.with(|m| m.borrow().clone()), [5, 8]);
    let d = s.settle();
    assert_eq!((d.tasks, d.built.charted), (std::vec![Task { what: tasks::AGAIN, slot: 0, range: 0 }], 21));
    assert_eq!(s.b.charted(0, 0), [Charted { slot: i as i32, range: 5, count: 63 }]);
    assert!(s.b.charted(0, 9).is_empty() && s.b.charted(7, 0).is_empty());
}

#[test]
fn a_pass_that_asked_for_copies_is_let_go() {
    let mut s = peopled();
    s.settle();
    let was = s.b.desk.since;
    s.mark(1);
    s.frame();
    assert!(s.b.kept[0].valid);
    let builds = s.b.desk.builds;
    let since = s.b.desk.since;
    s.b.let_go();
    s.b.let_go();
    assert!(s.b.desk.since == was && since != was);
    assert_eq!((s.b.kept[0].valid, s.b.desk.builds), (false, builds - 1), "once");
    s.settle();
    s.b.forget();
    s.was.clear();
    assert_eq!(s.frame().answer, 0);
}

#[test]
fn everybody_is_let_in_again_to_the_last_seat() {
    let mut s = peopled();
    // the last seat of a still one that is kept
    let last = 17;
    let i = s.seat(last);
    assert!(i > N / 2);
    for change in [|s: &mut Show| s.area += 1, |s: &mut Show| s.b.forget()] {
        s.settle();
        s.mark(last);
        s.frame();
        assert!(s.b.gate(i).cooling().until > s.w.frame, "it is kept out");
        change(&mut s);
        s.keys.epoch += 1;
        s.frame();
        assert!((0..N).all(|i| s.b.gate(i).cooling().until == 0));
    }
}

#[test]
fn a_worker_that_hung_writes_what_it_will() {
    for &wild in each(&[i32::MIN, -1, N as i32, i32::MAX], 2) {
        for kept in [false, true] {
            let mut s = peopled();
            if kept {
                s.settle();
                s.keys.epoch += 1;
            }
            s.flags |= CHARTS | OFFERS | LEVELS;
            s.leaves = true;
            let d = s.pass_with(false, |s| {
                for k in 0..N {
                    s.verdict[k] ^= 1;
                    s.word[k] = u64::from(wild as u32) << 9;
                    s.row[k] = Row { slot: wild, range: wild, level: wild, index_count: wild, index_count1: wild, index_at: wild as isize, gain1: 200, bakeable: 1, lit: 1, base_only: k as u8 & 1, cls: k as u8, ..Row::default() };
                }
            });
            assert_eq!(d.built.draws, d.did.count);
            assert!(d.source.iter().all(|s| (s.slot as usize) < N && (s.batch as usize) < d.batch.len()));
        }
    }
}

#[test]
fn what_the_stage_left_out_is_not_drawn_and_not_kept() {
    let mut s = peopled();
    let i = s.seat(1);
    s.refused.push(i);
    let d = s.frame();
    assert!(!d.slots().contains(&(i as i32)));
    assert!(s.b.kept[0].valid && !s.b.kept[0].named, "it waits, and nobody has its name");
    s.refused.clear();
    let d = s.frame();
    assert!(d.answer == KEPT && d.slots().contains(&(i as i32)), "it is found by its place");
}

#[test]
fn a_table_that_is_full_is_drawn_whole() {
    let mut s = Show::new();
    for p in 1..N {
        s.sit(p, (p % 5) as u8, 5.0 + p as f32);
        let i = s.seat(p);
        // each a batch of its own
        s.rows[i].vao = p as i32;
    }
    let first = s.frame();
    assert_eq!((first.built.draws as usize, first.built.batches as usize), (N - 1, N - 1));
    let d = s.settle();
    assert_eq!((d.built.draws as usize, d.built.batches as usize), (N - 1, N - 1));
}

/// Parts come, go, move, fade and wait for textures, cameras turn, areas change; every frame is held against a pass that keeps nothing.
#[test]
fn a_long_session_draws_what_is_there() {
    let steps = if cfg!(miri) { 9 } else { 6000 };
    let mut s = peopled();
    let mut seed = 0x2545_F491_4F6C_DD1D_u64;
    let mut any = |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed >> 20) as usize % n
    };
    let (mut kept, mut stood) = (0, 0);
    for step in 0..steps {
        let p = 1 + any(N - 1);
        let here = s.w.seated.db.seat[p] >= 0;
        match any(24) {
            0 if here => {
                s.w.seated.go(p);
                s.mark(p);
                s.keys.area.seats += 1;
                s.keys.view.seats += 1;
            }
            0 | 1 if !here => {
                (s.w.fade[p], s.w.dissolve[p]) = (1.0, 1.0);
                let i = s.sit(p, any(5) as u8, 5.0 + any(40) as f32);
                (s.w.seated.at.two_sided[i], s.w.decal[i], s.textures[i]) = (0, 0, 1);
                s.w.seated.told();
                s.w.seated.still_moved();
                s.mark(p);
                s.keys.area.seats += 1;
                s.keys.view.seats += 1;
            }
            2 if here => {
                let i = s.seat(p);
                s.rows[i].base_vertex += 1;
                s.mark(p);
            }
            // one that stands still takes another seat for it
            3 if here && p % 4 == 0 => {
                s.w.stand(p, 5.0 + any(60) as f32);
                s.mark(p);
            }
            4 if here => {
                s.w.fade[p] = [1.0, 0.5, 0.0][any(3)];
                s.mark(p);
            }
            5 if here => {
                let i = s.seat(p);
                s.w.seated.at.two_sided[i] ^= 1;
                s.w.seated.told();
                s.w.seated.still_moved();
                s.mark(p);
            }
            6 => {
                s.w.dissolve[p] = if s.w.dissolve[p] < 1.0 { 1.0 } else { 0.25 };
                s.clocks.dissolve += 1;
                s.ring[s.clocks.dissolve as usize % DISSOLVED_RING] = p as i32;
            }
            7 if here => {
                let i = s.seat(p);
                s.textures[i] ^= 1;
                s.keys.textures += 1;
            }
            8 => s.w.x = any(3) as f32,
            9 => s.flags ^= AREA,
            10 if any(8) == 0 => s.area += 1,
            13 => s.kept ^= 1,
            11 if any(4) == 0 => s.b.let_go(),
            12 if here => {
                let i = s.seat(p);
                // only a mover's row is another without a mark
                if p % 4 == 0 {
                    s.rows[i].index_count += 3;
                }
            }
            _ => {}
        }
        let d = s.frame();
        kept += usize::from(d.answer == KEPT);
        stood += usize::from(d.built.moved < 0);
        assert!(d.built.draws as usize <= N, "step {step}");
    }
    assert!(cfg!(miri) || kept > steps / 8 && stood > 0, "{kept} kept and {stood} stood of {steps}");
    // everybody goes, and nobody is left behind
    for p in 1..N {
        if s.w.seated.db.seat[p] >= 0 {
            s.w.seated.go(p);
        }
    }
    s.keys.area.seats += 1;
    s.keys.view.seats += 1;
    for k in [0, 1] {
        s.kept = k;
        let d = s.frame();
        assert_eq!((d.built.draws, d.built.batches), (0, 0));
    }
    assert!(s.b.kept.iter().all(|k| !k.valid || k.watch.is_empty() && k.owner.is_empty() && k.mask[0] == 0));
}
