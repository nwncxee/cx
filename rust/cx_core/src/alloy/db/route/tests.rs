use super::flags::*;
use super::*;
use crate::alloy::db::kept::Kept;
use crate::alloy::db::order::tests::{N, World as Seated};
use crate::alloy::db::record_table::RecordTable;
use crate::alloy::db::stage::Unseen;
use crate::alloy::renderer_scene::{SceneBox, VIS_DRIFT_UNITS, VIS_WHY_FULL, VIS_WHY_INDEXED, VIS_WHY_REUSED};
use alloc::vec;
use core::ptr::null;

pub const HERE: u32 = 7;
const FAR: f32 = 100.0;
/// A pair that makes its own alpha, and one that is not cut before the camera.
const OWN_ALPHA: f32 = 2.0;
const UNCUT: f32 = 3.0;
const ONCE: u32 = PERSPECTIVE | LISTED | PREPARE;
/// Every slot is walked.
const EVERY: u32 = PERSPECTIVE | PREPARE;

/// Everything a pass reads, a part an object, each `x` along the first axis; every fourth object moves.
pub struct World {
    pub seated: Seated,
    pub route: Route,
    pub parts: Kept<RecordTable>,
    pub objects: Kept<RecordTable>,
    pub part_obj: Kept<[u32]>,
    pub root: Kept<[u32]>,
    pub unseen: Kept<[Unseen]>,
    pub tint: Kept<[[f32; 4]]>,
    pub scene: Kept<[u32]>,
    pub shown: Kept<[u8]>,
    pub world: Kept<[[f32; 16]]>,
    pub through: Kept<[f32]>,
    pub fade: Kept<[f32]>,
    pub level: Kept<[u8]>,
    pub dissolve: Kept<[f32]>,
    pub material: Kept<[Material]>,
    pub sphere: Kept<[[f32; 4]]>,
    pub record: Kept<[Record]>,
    pub coverage: Kept<[u8]>,
    pub src: Kept<[u8]>,
    pub dst: Kept<[u8]>,
    pub decal: Kept<[u8]>,
    pub fading: Kept<[u8]>,
    pub cast_ok: Kept<[u8]>,
    pub dangly_at: Kept<[i32]>,
    pub moved_at: Kept<[i32]>,
    pub moves: Kept<[u8]>,
    pub middle: Kept<[f32]>,
    pub wet: Kept<[u32]>,
    pub bobs: Kept<[u8]>,
    pub falls: Kept<[u64]>,
    pub kept: Kept<[u64]>,
    pub waiting: [Kept<[i32]>; 2],
    pub counts: (i32, i32, i32),
    pub enroll: Kept<[i32]>,
    pub strikes: Kept<[u8]>,
    pub until: Kept<[i32]>,
    pub slot: Kept<[i32]>,
    pub cls: Kept<[u8]>,
    pub alpha: Kept<[f32]>,
    pub cut: Kept<[u8]>,
    pub columns: Kept<Columns>,
    pub traits: Kept<[u8; 5]>,
    pub x: f32,
    pub frame: i32,
    pub clocks: (i64, i64),
}

fn at(x: f32) -> [f32; 16] {
    let mut m = [0.0; 16];
    (m[0], m[5], m[10], m[15], m[12]) = (1.0, 1.0, 1.0, 1.0, x);
    m
}

/// From `x` on 50 units, wide and high enough for all there is.
fn looking(x: f32) -> [Plane; 6] {
    let p = |normal, offset| Plane { normal, offset };
    [
        p([1.0, 0.0, 0.0], -x),
        p([-1.0, 0.0, 0.0], x + 50.0),
        p([0.0, 1.0, 0.0], FAR),
        p([0.0, -1.0, 0.0], FAR),
        p([0.0, 0.0, 1.0], FAR),
        p([-1.0, 0.0, 0.0], x + FAR),
    ]
}

/// A pass as it is told: each run's slots as they are drawn, one that dissolves below zero.
#[derive(Debug, PartialEq, Default)]
struct Told {
    still: [Vec<i32>; RUNS],
    solid: [Vec<i32>; SOLID],
    /// The rest of the blended, the decals ahead; then water, and what glows.
    behind: [Vec<i32>; 3],
}

impl World {
    pub fn new() -> Self {
        let seated = Seated::new();
        let (mut parts, mut objects) = (Kept::new(RecordTable::new(32, false, false)), Kept::new(RecordTable::new(32, false, false)));
        let mut part_obj = Kept::all(0, N);
        for _ in 1..N {
            let id = objects.alloc();
            part_obj[(id & INDEX_MASK) as usize] = id;
            parts.alloc();
        }
        let (root, fade, through) = (Kept::all(0, 32), Kept::all(1.0, 32), Kept::all(1.0, 32));
        let (tint, scene, shown, level) = (Kept::all([1.0; 4], 32), Kept::all(HERE, 32), Kept::all(0, 32), Kept::all(0, 32));
        let (unseen, world) = (Kept::all(Unseen::default(), 32), Kept::all(at(0.0), 32));
        let (dissolve, material) = (Kept::all(1.0, 32), Kept::all(Material::default(), 32));
        // SAFETY: a scene of zeros has no table and no column, and what is read is put in here.
        let mut db: Db = unsafe { core::mem::zeroed() };
        (db.parts, db.objects, db.part_count, db.object_count) = (null(), null(), N, 32);
        (db.part_obj, db.obj_root, db.obj_flags) = (part_obj.lent(), root.lent(), seated.db.flags.lent());
        (db.obj_unseen, db.obj_tint, db.obj_scene, db.obj_lod_shown) = (unseen.lent(), tint.lent(), scene.lent(), shown.lent());
        (db.part_world, db.part_alpha, db.part_fade, db.part_lod_tree) = (world.lent(), through.lent(), fade.lent(), level.lent());
        let scenes = Scene { db, part_dissolve: dissolve.lent(), part_slot: seated.db.seat.lent(), part_material: material.lent(), obj_world: world.lent() };
        // SAFETY: as above; the tables are named before each pass, for the world moves until then.
        let (route, columns) = unsafe { (Route::over(seated.seats.view(), scenes), core::mem::zeroed()) };
        Self {
            seated, route, parts, objects, part_obj, root, unseen, tint, scene, shown, world, through, fade, level, dissolve, material,
            sphere: Kept::all([0.0, 0.0, 0.0, 1.0], N),
            record: Kept::all(Record::default(), N),
            coverage: Kept::all(0, N),
            src: Kept::all(0, N),
            dst: Kept::all(1, N),
            decal: Kept::all(0, N),
            fading: Kept::all(0, N),
            cast_ok: Kept::all(1, N),
            dangly_at: Kept::all(0, N),
            moved_at: Kept::all(0, N),
            moves: Kept::all(0, N),
            middle: Kept::all(0.0, N),
            wet: Kept::all(0, 32),
            bobs: Kept::all(0, 32),
            falls: Kept::all(0, 1),
            kept: Kept::all(0, 1),
            waiting: [Kept::all(0, N), Kept::all(0, N)],
            counts: (0, 0, 0),
            enroll: Kept::all(0, N),
            strikes: Kept::all(0, N),
            until: Kept::all(0, N),
            slot: Kept::all(0, N),
            cls: Kept::all(0, N),
            alpha: Kept::all(0.0, N),
            cut: Kept::all(0, N),
            columns: Kept::new(columns),
            traits: Kept::new([0, 0, traits::ALPHA, traits::WHOLE, 0]),
            x: 0.0,
            frame: 1,
            clocks: (0, 0),
        }
    }

    /// `part` sits down at `x` with a record that was built.
    pub fn sit(&mut self, part: usize, cls: u8, x: f32) -> usize {
        let i = self.seated.sit(part, 0, cls);
        self.stand(part, x);
        self.built(i);
        i
    }

    pub fn stand(&mut self, part: usize, x: f32) {
        self.world[part] = at(x);
        if let Ok(i) = usize::try_from(self.seated.db.seat[part]) {
            self.sphere[i] = [x, 0.0, 0.0, 1.0];
            self.seated.at.bounds[i] = Bounds { min: [x - 1.0, -1.0, -1.0], max: [x + 1.0, 1.0, 1.0] };
        }
    }

    pub fn gate(&self, i: usize) -> &Gate {
        // SAFETY: a slot of the seats, whose gates are atomics.
        unsafe { &*self.seated.seats.view().gate.add(i) }
    }

    pub fn built(&self, i: usize) {
        self.gate(i).rec_gen.store(1, Relaxed);
        self.gate(i).rec_enroll.store(self.gate(i).enroll.load(Relaxed), Relaxed);
    }

    pub fn told(&mut self, asked: u32) -> Pass {
        let (s, t) = (&self.seated, &self.seated.at);
        let c = &mut *self.columns;
        (c.cls, c.src, c.dst, c.wash, c.decal) = (t.cls.lent(), self.src.lent(), self.dst.lent(), t.wash.lent(), self.decal.lent());
        (c.no_cull, c.moves, c.feat) = (t.two_sided.lent(), self.moves.lent(), t.feat.lent());
        (c.centre_x, c.centre_y, c.centre_z) = (self.middle.lent(), self.middle.lent(), self.middle.lent());
        (c.world_box, c.cast_ok, c.fading) = (t.bounds.lent().cast::<SceneBox>(), self.cast_ok.lent(), self.fading.lent());
        (c.moved_at, c.dangly_at) = (self.moved_at.lent(), self.dangly_at.lent());
        let db = &mut self.route.scene.db;
        (db.parts, db.objects) = (self.parts.lent(), self.objects.lent());
        Pass {
            slot: self.slot.lent(),
            cls: self.cls.lent(),
            alpha: self.alpha.lent(),
            dissolves: self.cut.lent(),
            columns: self.columns.lent(),
            held: t.held.lent(),
            lit: t.lit.lent(),
            bone: t.bone.lent(),
            coverage: self.coverage.lent(),
            sphere: self.sphere.lent(),
            record: self.record.lent(),
            wet: self.wet.lent(),
            bobs: self.bobs.lent(),
            traits: self.traits.lent().cast(),
            falls: if self.falls[0] == 0 { null() } else { self.falls.lent() },
            kept: self.kept.lent(),
            waiting: self.waiting[0].lent(),
            waiting_blended: self.waiting[1].lent(),
            cooling: Cooling { enroll: self.enroll.lent(), strikes: self.strikes.lent(), until: self.until.lent() },
            part_clock: self.clocks.0,
            object_clock: self.clocks.1,
            flags: asked,
            scene: HERE,
            frame: self.frame,
            epoch: 1,
            enroll: s.seats.books().tenancy.load(Relaxed),
            dangly_frame: self.frame,
            features: 5,
            fall_words: 1,
            waiting_count: self.counts.0,
            waiting_blended_count: self.counts.1,
            kept_count: self.counts.2,
            unseen_opacity: 1.0,
            eye: [self.x, 0.0, 0.0],
            planes: looking(self.x),
        }
    }

    fn pass(&mut self, asked: u32) -> (Told, Routed) {
        self.seated.step(5);
        let p = self.told(asked);
        // SAFETY: every column has a row for each slot, part or object.
        let n = unsafe { self.route.pass(&p, &self.seated.order, &mut self.seated.grid) };
        assert_eq!(n.still_to[..SOLID], n.from, "the still ones of a run open it");
        let of = |from: i32, to: i32| -> Vec<i32> {
            (from as usize..to as usize).map(|k| if self.cut[k] != 0 { !self.slot[k] } else { self.slot[k] }).collect()
        };
        let end = |from: i32, cls: u8| (from..n.count).find(|&k| self.cls[k as usize] > cls).unwrap_or(n.count);
        let start = n.still_to[SOLID];
        let (blended, water) = (end(start, 2), end(start, 3));
        for k in start..blended {
            assert_eq!(self.decal[self.slot[k as usize] as usize] != 0, k < n.decals, "the decals open the blended");
        }
        let told = Told {
            still: core::array::from_fn(|r| of(n.still_from[r], n.still_to[r])),
            solid: core::array::from_fn(|r| of(n.from[r], n.to[r])),
            behind: [of(start, blended), of(blended, water), of(water, n.count)],
        };
        (told, n)
    }

    fn whole(&mut self) -> Told {
        self.pass(ONCE | FREE).0
    }

    pub fn seat(&self, part: usize) -> usize {
        self.seated.db.seat[part] as usize
    }

    /// Takes down what stands still, as C# does: the slots a bucket holds, and who waits.
    fn take(&mut self, asked: u32) -> (Told, Routed) {
        let (told, n) = self.pass(asked | TAKE);
        self.kept[0] = 0;
        for &i in told.still.iter().flatten() {
            self.kept[0] |= 1 << if i < 0 { !i } else { i };
        }
        for (list, from, count) in [(0, n.waiting, n.waiting_count), (1, n.waiting_blended, n.waiting_blended_count)] {
            for k in 0..count as usize {
                // SAFETY: the list is as long as it says, and there until the next pass.
                self.waiting[list][k] = unsafe { *from.add(k) };
            }
        }
        self.counts = (n.waiting_count, n.waiting_blended_count, n.still_to[..SOLID].iter().zip(n.still_from).map(|(to, from)| to - from).sum());
        self.clocks = (self.parts.head().mark, self.objects.head().mark);
        (told, n)
    }
}

/// A part of each class, still and moving, in view and behind the camera.
fn peopled() -> World {
    let mut w = World::new();
    for p in 1..20 {
        w.sit(p, (p % 5) as u8, if p % 3 == 0 { -40.0 } else { p as f32 });
    }
    w
}

#[test]
fn a_part_is_routed_for_what_the_scene_says_of_it() {
    let mut w = World::new();
    let i = w.sit(1, 0, 10.0) as i32;
    let solid = |run: usize, i: i32| Told { solid: core::array::from_fn(|r| if r == run { vec![i] } else { vec![] }), ..Told::default() };
    let behind = |run: usize, i: i32| Told { behind: core::array::from_fn(|r| if r == run { vec![i] } else { vec![] }), ..Told::default() };
    assert_eq!(w.whole(), solid(0, i));
    let u = i as usize;
    // gone, of another scene, of another level: and it casts no more
    w.scene[1] = 8;
    let (told, n) = w.pass(ONCE);
    assert_eq!((told, n.foreign, n.uncast_count, unsafe { *n.uncast }), (Told::default(), 1, 1, i));
    w.cast_ok[u] = 0;
    assert_eq!(w.pass(ONCE).1.uncast_count, 0, "said once");
    (w.scene[1], w.level[1], w.shown[1]) = (HERE, 2, 0);
    assert_eq!((w.pass(ONCE).1.level, w.whole()), (1, Told::default()));
    w.shown[1] = 1;
    assert_eq!(w.whole(), solid(0, i));
    let id = w.part_obj[1];
    w.part_obj[1] = id ^ 1 << 30;
    assert_eq!((w.pass(ONCE).1.foreign, w.whole()), (1, Told::default()));
    w.part_obj[1] = id;
    // what it is seen through by
    w.fade[1] = 0.0;
    assert_eq!((w.pass(ONCE).1.unexplored, w.whole(), w.fading[u]), (1, Told::default(), 1));
    w.fade[1] = 0.5;
    let (told, n) = w.pass(ONCE);
    assert_eq!((told, n.fading, w.fading[u], w.alpha[0]), (behind(0, i), 1, 1, 0.5));
    (w.fade[1], w.through[1]) = (1.0, 0.25);
    assert_eq!((w.whole(), w.alpha[0], w.fading[u]), (behind(0, i), 0.25, 0));
    w.through[1] = f32::NAN;
    assert_eq!(w.whole(), solid(0, i), "no number is not below one");
    (w.through[1], w.tint[1][3]) = (1.0, 0.0);
    assert_eq!(w.whole(), Told::default());
    w.tint[1][3] = 1.0;
    // whom it rides is dimmed for not being seen
    w.unseen[2] = Unseen { amount: 1.0, on: 0 };
    w.tint[1][3] = 0.5;
    w.root[1] = w.part_obj[2];
    w.seated.at.lit[u] = 1;
    let dimmed = w.pass(ONCE).0;
    w.root[1] = 0;
    assert_ne!((dimmed, w.pass(ONCE).0), (behind(0, i), Told::default()));
    w.tint[1][3] = 1.0;
    // the camera's cut, and its three refusals
    w.dissolve[1] = 0.5;
    assert_eq!(w.whole(), solid(1, !i));
    w.seated.at.feat[u][0] = UNCUT;
    assert_eq!((w.whole(), w.pass(ONCE).1.whole), (solid(0, i), 1));
    w.seated.at.feat[u][0] = 0.0;
    w.seated.at.lit[u] = 0;
    assert_eq!((w.whole(), w.pass(ONCE).1.unlit), (solid(0, i), 1));
    // a cut-out, whole, cut and to coverage
    w.seated.at.lit[u] = 1;
    w.seated.at.cls[u] = 1;
    w.seated.still_moved();
    w.seated.told();
    assert_eq!(w.whole(), solid(3, !i));
    w.coverage[u] = 1;
    assert_eq!(w.whole(), solid(4, !i));
    w.dissolve[1] = 1.0;
    assert_eq!(w.whole(), solid(4, i));
    // the fluid draws it, and what is seen through as well
    let glass = w.sit(2, 2, 10.0);
    assert_ne!(w.whole(), solid(4, i));
    w.falls[0] = 1 << u | 1 << glass;
    assert_eq!(w.whole(), Told::default());
    w.falls[0] = 1 << glass;
    assert_eq!(w.whole(), solid(4, i));
    (w.seated.at.held[u], w.seated.at.held[glass]) = (0, 0);
    w.falls[0] = 0;
    assert_eq!(w.whole(), Told::default(), "nobody is there");
}

#[test]
fn a_slot_out_of_view_is_asked_only_for_a_record_it_has_not_got() {
    let mut w = World::new();
    let i = w.sit(1, 0, -20.0);
    let count = |w: &mut World, f: u32| {
        let n = w.pass(f).1;
        (n.count, n.in_view, n.out, n.stale)
    };
    assert_eq!(count(&mut w, PERSPECTIVE), (0, 0, 1, 0));
    assert_eq!((count(&mut w, 0), count(&mut w, PERSPECTIVE | POLL)), ((1, 0, 0, 0), (1, 0, 0, 0)), "no frustum, and the audit of all");
    w.gate(i).tex_stale.store(1, Relaxed);
    assert_eq!(count(&mut w, PERSPECTIVE), (1, 0, 0, 1));
    w.gate(i).tex_stale.store(0, Relaxed);
    w.gate(i).rec_gen.store(0, Relaxed);
    assert_eq!(count(&mut w, PERSPECTIVE), (1, 0, 0, 0));
    w.built(i);
    w.gate(i).rec_enroll.fetch_add(1, Relaxed);
    assert_eq!(count(&mut w, PERSPECTIVE), (1, 0, 0, 0));
    w.built(i);
    // the slack is the route's, the reach that of a sphere that is scaled up
    for (x, r, seen) in [(-3.9, 1.0, 1), (-4.0 - FRUSTUM_CULL_SLACK, 1.0, 0), (-900.0, NEVER_CULL, 1), (f32::NAN, 1.0, 0), (10.0, f32::NAN, 0)] {
        w.sphere[i] = [x, 0.0, 0.0, r];
        assert_eq!(count(&mut w, PERSPECTIVE).0, seen, "at {x}, as wide as {r}");
    }
}

#[test]
fn the_visible_set_is_built_when_it_has_to_be() {
    let mut w = peopled();
    let why = |w: &mut World, f: u32| {
        let built = w.pass(f).1.built;
        // SAFETY: the route lives.
        let b = unsafe { *w.route.visible().books() };
        assert_eq!(built != 0, b.whole == 0 && b.why != VIS_WHY_REUSED);
        if b.whole != 0 { -1 } else { b.why }
    };
    assert_eq!([why(&mut w, ONCE), why(&mut w, ONCE)], [VIS_WHY_FULL, VIS_WHY_REUSED]);
    assert_eq!([why(&mut w, PREPARE | LISTED), why(&mut w, PREPARE | PERSPECTIVE), why(&mut w, ONCE | POLL)], [-1; 3]);
    assert_eq!(why(&mut w, ONCE), VIS_WHY_REUSED, "a pass that walks every slot leaves the set as it is");
    assert_eq!(why(&mut w, ONCE | STALE), VIS_WHY_FULL);
    w.x = VIS_DRIFT_UNITS - 1.0;
    assert_eq!(why(&mut w, ONCE), VIS_WHY_REUSED);
    w.x = VIS_DRIFT_UNITS + 1.0;
    assert_eq!([why(&mut w, ONCE), why(&mut w, ONCE)], [VIS_WHY_INDEXED, VIS_WHY_REUSED]);
    // a mover sits down: whoever sits down has no record; a class alone sorts the set anew
    w.sit(20, 0, 9.0);
    assert_eq!(why(&mut w, ONCE), VIS_WHY_FULL);
    let i = w.seat(5);
    w.seated.at.cls[i] = 1;
    w.seated.still_moved();
    w.seated.told();
    assert_eq!(why(&mut w, ONCE), VIS_WHY_REUSED);
    let of = |w: &World, c: usize| w.route.visible().class(c).to_vec();
    assert!(of(&w, 1).contains(&(i as i32)) && !of(&w, 0).contains(&(i as i32)));
    w.route.forget();
    assert_eq!(why(&mut w, ONCE), VIS_WHY_FULL);
}

#[test]
fn the_set_has_whatever_may_come_into_view_while_it_stands() {
    let mut w = World::new();
    let margin = -(FRUSTUM_CULL_SLACK + ROUTE_SLACK_UNITS + VIS_DRIFT_UNITS * 0.5);
    // in view, behind, just behind, a mover behind, one that is nowhere, one that may leave its box, one with no record; and one in
    // the cell of two that are not in view
    for (p, x) in [(1, 9.0), (2, -18.9), (3, margin), (4, -90.0), (5, -90.0), (6, -18.9), (7, -90.0), (9, -10.9)] {
        w.sit(p, 0, x);
    }
    let (nowhere, wide, new) = (w.seat(5), w.seat(6), w.seat(7));
    w.seated.at.bounds[nowhere] = Bounds::default();
    w.sphere[wide][3] = NEVER_CULL;
    w.gate(new).rec_gen.store(0, Relaxed);
    let has = |w: &World| [1, 2, 3, 4, 5, 6, 7, 9].map(|p| w.route.visible().class(0).contains(&(w.seat(p) as i32)));
    w.pass(ONCE);
    assert_eq!(has(&w), [true, false, true, true, false, true, true, true], "asked slot by slot");
    // out of the drift and back: from the index, which has no record's word and trims by the box
    w.x = 60.0;
    w.pass(ONCE);
    w.x = 0.0;
    w.pass(ONCE);
    assert_eq!(has(&w), [true, false, true, true, true, true, false, true], "from the index");
    // SAFETY: the route lives.
    let b = unsafe { *w.route.visible().books() };
    assert_eq!((b.why, b.builds, b.count, b.trimmed), (VIS_WHY_INDEXED, 3, 6, 1));
}

#[test]
fn the_audit_finds_a_slot_the_set_has_lost() {
    let mut w = peopled();
    w.pass(ONCE);
    let i = w.seat(1);
    assert!((0..if cfg!(miri) { 19 } else { 80 }).all(|_| w.pass(ONCE).1.audit.missed == 0));
    // it walks into view past the set: a part that flickers. The audit comes by once in a round
    let hidden = w.seat(9);
    w.sphere[hidden][0] = 20.0;
    w.seated.at.bounds[hidden] = Bounds { min: [19.0, 0.0, 0.0], max: [21.0, 1.0, 1.0] };
    let found: Vec<_> = (0..19).map(|_| w.pass(ONCE).1.audit).filter(|a| a.missed != 0).collect();
    assert_eq!(found.len(), 1);
    assert_eq!((found[0].missed, found[0].first, found[0].to - found[0].from), (1, hidden as i32, 1));
    // out of view by its own box, it is counted and no miss
    w.seated.at.bounds[hidden] = Bounds { min: [-50.0, 0.0, 0.0], max: [-49.0, 1.0, 1.0] };
    assert!((0..19).all(|_| w.pass(ONCE).1.audit.missed == 0));
    let b = w.route.visible().books();
    // SAFETY: the route lives, and nobody else is about between two passes.
    assert_eq!(unsafe { ((*b).misses, (*b).box_only, (*b).collapses) }, (1, 1, 0));
    // far fewer than usual: all of the order at once
    // SAFETY: as above.
    unsafe { (*b).mean = 1601 };
    let a = w.pass(ONCE).1.audit;
    assert_eq!((a.collapsed, a.from, a.to, w.route.visible().class(0).contains(&(i as i32))), (1, 0, 19, false));
    // the set before had it and the one there is does not
    // SAFETY: as above.
    unsafe { (*b).mean = 0 };
    w.x = 30.0;
    w.pass(ONCE);
    let walks = w.seat(2);
    w.sphere[walks][0] = 35.0;
    w.seated.at.bounds[walks] = Bounds { min: [34.0, 0.0, 0.0], max: [36.0, 1.0, 1.0] };
    let found: Vec<_> = (0..19).map(|_| w.pass(ONCE).1.audit).filter(|a| a.missed != 0).map(|a| a.first).collect();
    assert_eq!(found, [walks as i32]);
}

#[test]
fn the_farthest_is_drawn_first_and_equals_by_their_hint() {
    let mut w = World::new();
    // 1 and 5 as far as each other, 2 and 3 too; the hint says who of them is first, then the part
    for (p, x, hint) in [(1, 30.0, 2), (2, 9.0, 1), (3, 9.0, 0), (5, 30.0, 2), (6, 40.0, 9), (7, 9.0, 1), (9, 1.0, -5)] {
        w.sit(p, 2, x);
        w.material[p].hint = hint;
    }
    let by_part = |w: &World, told: &[i32]| -> Vec<usize> { told.iter().map(|&i| (1..N).find(|&p| w.seated.db.seat[p] == i).unwrap()).collect() };
    let told = w.pass(ONCE).0.behind[0].clone();
    assert_eq!(by_part(&w, &told), [6, 1, 5, 3, 2, 7, 9]);
    // each takes its alpha along
    for p in [1, 5, 9] {
        w.through[p] = p as f32 / 10.0;
    }
    w.pass(ONCE);
    assert_eq!(w.alpha.iter().take(7).copied().collect::<Vec<_>>(), [1.0, 0.1, 0.5, 1.0, 1.0, 1.0, 0.9]);
    // an object goes by whom it rides; without one by the middle of its own mesh; one that is nowhere is last
    w.root[9] = w.part_obj[6];
    w.world[2] = at(f32::NAN);
    let told = w.pass(ONCE).0.behind[0].clone();
    assert_eq!(by_part(&w, &told), [9, 6, 1, 5, 3, 7, 2]);
    // many: by distance, and as they came in where hint and part say nothing
    let mut w = World::new();
    for p in 1..N {
        w.sit(p, 2, (p * 7 % 5) as f32);
    }
    let told = w.pass(ONCE).0.behind[0].clone();
    let far: Vec<_> = by_part(&w, &told).iter().map(|p| (4 - p * 7 % 5, *p)).collect();
    assert!(far.is_sorted() && far.len() == N - 1, "{far:?}");
}

/// The order of the blended beyond their distance, a word an entry: decal, sits out, object, cut and rank.
#[test]
fn decals_open_the_blended_and_who_sits_out_closes_them() {
    let run = [
        (false, false, 0, false, 50),
        (true, false, 0, false, 900),
        (false, true, 0, false, 10),
        (false, false, 0, false, 20),
        (false, false, 7, false, 5),
        (true, false, 0, false, 3),
        (false, false, 0, true, 1),
        (false, true, 0, false, 400),
        (false, false, 7, false, 2),
        (false, false, 1 << 16, true, (1 << 18) - 1),
    ];
    let order = |free: bool| {
        let mut keys: Vec<u64> =
            run.iter().enumerate().map(|(at, &(d, o, g, c, r))| blend_comp(blend_rank_of(d, free, o, g, c, r), at as i32, c)).collect();
        keys.sort();
        keys.iter().map(|&k| if comp_dis(k) { !comp_pos(k) } else { comp_pos(k) }).collect::<Vec<_>>()
    };
    assert_eq!(order(true), [1, 5, 3, 0, !6, 8, 4, !9, 2, 7]);
    assert_eq!(order(false), [1, 5, 0, 2, 3, 4, !6, 7, 8, !9]);
    // the same of slots: a decal, a pair of its own alpha, another blend mode, and by state the rest
    let mut w = World::new();
    let i: Vec<usize> = (1..8).map(|p| w.sit(p, 2, p as f32)).collect();
    for &k in &i {
        w.seated.at.lit[k] = 1;
    }
    w.decal[i[0]] = 1;
    w.decal[i[3]] = 1;
    w.seated.at.feat[i[1]][0] = OWN_ALPHA;
    w.src[i[4]] = 1;
    w.dissolve[3] = 0.0;
    w.seated.at.two_sided[i[5]] = 1;
    let s = |k: usize| i[k] as i32;
    let (told, n) = w.pass(ONCE | FREE);
    assert_eq!(told.behind[0], [s(3), s(0), s(6), s(5), !s(2), s(4), s(1)]);
    assert_eq!((n.asked_count, unsafe { *n.asked }), (1, OWN_ALPHA as i32), "somebody draws the pair");
    assert_eq!(w.pass(ONCE).0.behind[0], [s(3), s(0), s(6), s(5), s(4), !s(2), s(1)], "by distance alone");
    // its shader is not built, or it is not lit: it is resolved as the others are
    w.traits[2] = 0;
    assert_eq!(w.pass(ONCE | FREE).0.behind[0].last(), Some(&s(4)));
    w.traits[2] = traits::ALPHA;
    w.seated.at.lit[i[1]] = 0;
    assert_eq!((w.pass(ONCE | FREE).0.behind[0].last(), w.pass(ONCE | FREE).1.asked_count), (Some(&s(4)), 0));
    // an object that fades as a whole is one layer, by its row, behind what is no such layer
    w.seated.at.lit[i[1]] = 1;
    (w.tint[6][3], w.tint[7][3]) = (0.5, 0.5);
    (w.root[6], w.root[7]) = (w.part_obj[6], w.part_obj[6]);
    assert_eq!(w.pass(ONCE | FREE | DEDUPES).0.behind[0], [s(3), s(0), !s(2), s(6), s(5), s(4), s(1)]);
}

#[test]
fn who_was_taken_down_and_moved_waits_and_then_for_good() {
    let mut w = World::new();
    let i = w.sit(1, 0, 5.0);
    let still = |w: &mut World| w.take(ONCE | TRACKED).0.still[0].len();
    assert_eq!(still(&mut w), 1);
    let gate = w.gate(i).enroll.load(Relaxed);
    // C# found that it moved: out for a while
    (w.enroll[i], w.strikes[i], w.until[i]) = (gate, 1, w.frame + 3);
    assert_eq!(still(&mut w), 0);
    w.frame += 3;
    assert_eq!((still(&mut w), w.until[i], w.strikes[i]), (1, 0, 1), "it stood still in the meantime");
    // it moves in the very frame it would be let in
    w.until[i] = w.frame;
    w.parts.mark(1, 1, |_| true);
    assert_eq!((still(&mut w), w.strikes[i]), (0, 2));
    assert!(w.until[i] > w.frame);
    w.until[i] = NEVER;
    w.frame += 1 << 20;
    assert_eq!(still(&mut w), 0);
    // the slot is handed on: what it was kept out for is not this one's
    w.seated.go(1);
    assert_eq!(w.sit(2, 0, 5.0), i);
    assert_eq!((still(&mut w), w.until[i], w.strikes[i]), (1, 0, 0));
}

#[test]
fn what_may_draw_otherwise_in_the_next_pass_is_not_taken_down() {
    type Turn = fn(&mut World, usize, bool);
    let not: [(&str, Turn); 11] = [
        ("moves", |w, _, on| w.seated.db.flags[1] = if on { 0 } else { OBJ_STATIC }),
        ("is the sky's", |w, _, on| w.seated.db.flags[1] = if on { OBJ_STATIC | FLAG_SKY } else { OBJ_STATIC }),
        ("is a creature's", |w, _, on| w.seated.db.flags[1] = if on { OBJ_STATIC | FLAG_CREATURE } else { OBJ_STATIC }),
        ("is posed", |w, i, on| w.seated.at.bone[i] = if on { 0 } else { -1 }),
        ("is explored", |w, _, on| w.fade[1] = if on { 0.999 } else { 1.0 }),
        ("rides a wet one", |w, _, on| w.wet[2] = on.into()),
        ("rides one that bobs", |w, _, on| w.bobs[2] = on.into()),
        ("has a wet record", |w, i, on| w.record[i].ext[2][1] = if on { 16.0 } else { 15.0 }),
        ("swings", |w, i, on| w.dangly_at[i] = if on { w.frame } else { 0 }),
        ("moved just now", |w, i, on| {
            w.moves[i] = 1;
            w.moved_at[i] = w.frame - i32::from(!on);
        }),
        ("fades", |w, _, on| w.tint[1][3] = if on { 0.5 } else { 1.0 }),
    ];
    let mut w = World::new();
    let i = w.sit(1, 0, 5.0);
    w.root[1] = w.part_obj[2];
    for asked in [ONCE, ONCE | AREA, ONCE | FREE, ONCE | AREA | FREE] {
        for (what, turn) in not {
            assert_eq!(w.take(asked | ANY_WET | ANY_BOBS).0.still[0], [i as i32], "before it {what}");
            turn(&mut w, i, true);
            w.seated.still_moved();
            w.seated.told();
            let (told, _) = w.take(asked | ANY_WET | ANY_BOBS);
            assert!(told.still.iter().all(Vec::is_empty), "it {what}: {told:?}");
            assert!(told.solid[0].len() + told.behind[0].len() == 1, "it {what} and is drawn");
            turn(&mut w, i, false);
            w.seated.still_moved();
            w.seated.told();
        }
    }
    // cut before the camera, it is not taken down with the whole area, where it would be cut wherever the camera goes
    w.dissolve[1] = 0.0;
    w.seated.at.lit[i] = 1;
    assert_eq!(w.take(ONCE).0.still[1], [!(i as i32)]);
    assert_eq!((w.take(ONCE | AREA).0.still[1].len(), w.counts.0), (0, 1));
    // of a level that is not shown now, or of another scene: it waits, for it may be back
    (w.dissolve[1], w.level[1], w.shown[1]) = (1.0, 2, 0);
    assert_eq!((w.take(ONCE | AREA).0, w.counts.0, w.waiting[0][0]), (Told::default(), 1, i as i32));
    (w.level[1], w.scene[1]) = (0, 8);
    assert_eq!((w.take(ONCE | AREA).0, w.counts.0), (Told::default(), 1));
}

/// What a kept pass draws besides its buckets, with those of them that are in view, is what a whole pass draws.
fn same_as_whole(w: &mut World, taken: &Told, asked: u32, what: &str) {
    let mut rest = w.pass(asked | FREE | KEPT).0;
    let whole = w.pass(EVERY | FREE).0;
    let slot = |i: i32| (if i < 0 { !i } else { i }) as usize;
    // a bucket draws all it has; one with no record is routed wherever it is
    let seen = |i: &&i32| w.gate(slot(**i)).rec_gen.load(Relaxed) != 1 || sphere_in_view(&looking(w.x), &w.sphere[slot(**i)], 0.0);
    let rank = |i: &i32| w.seated.order.rank()[slot(*i)];
    for run in 0..SOLID {
        assert!(rest.solid[run].is_sorted_by_key(rank), "{what}: run {run} as the order has it");
        let mut all: Vec<i32> = taken.still[run].iter().filter(seen).chain(&rest.solid[run]).copied().collect();
        all.sort_by_key(rank);
        assert_eq!(all, whole.solid[run], "{what}: run {run}");
    }
    rest.behind[0].extend(taken.still[SOLID].iter().filter(seen));
    for (mut a, mut b) in rest.behind.into_iter().zip(whole.behind) {
        a.sort();
        b.sort();
        assert_eq!(a, b, "{what}");
    }
}

#[test]
fn who_waits_and_who_moves_are_drawn_as_the_order_has_them() {
    let mut w = World::new();
    for (feature, part) in [(1, 4), (2, 1), (3, 8), (4, 2)] {
        for cls in [OPAQUE, BLENDED] {
            let part = part + if cls == OPAQUE { 0 } else { 12 };
            let i = w.sit(part, cls as u8, 5.0);
            w.seated.at.feat[i][0] = feature as f32;
            // the still ones are of a level that is not shown now
            w.level[part] = if part % 4 == 0 { 0 } else { 2 };
        }
    }
    let taken = w.take(ONCE | AREA | FREE).0;
    assert_eq!((w.counts.0, w.counts.1, taken.still.iter().flatten().count()), (2, 2, 0));
    w.level.fill(0);
    assert_eq!(w.pass(ONCE | AREA | FREE | KEPT | KEPT_BLENDED | NAMED | NAMED_BLENDED).0.solid[0], [4, 1, 8, 2].map(|p| w.seat(p) as i32));
    same_as_whole(&mut w, &taken, ONCE & !PREPARE | AREA | KEPT_BLENDED | NAMED | NAMED_BLENDED, "by name");
}

/// Parts come, go, move, fade and are cut before a camera that walks; a pass from kept slots draws what a pass from nothing does, and
/// the set it walks has whoever is in view.
#[test]
fn a_long_session_routes_what_is_there() {
    let mut w = World::new();
    w.traits[2] = 0;
    let mut seed = 0x2545_f491_u32;
    let mut roll = move |n: u32| {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed % n
    };
    let (mut ways, mut replays) = ([0; 3], 0);
    for round in 0..if cfg!(miri) { 5 } else { 3000 } {
        w.frame += 1;
        for _ in 0..roll(5) {
            let part = 1 + roll(N as u32 - 1) as usize;
            if w.seated.db.seat[part] < 0 {
                let i = w.sit(part, roll(5) as u8, roll(120) as f32 - 60.0);
                w.seated.at.lit[i] = roll(4).min(1) as u8;
                w.seated.at.feat[i][0] = roll(5) as f32;
                (w.coverage[i], w.decal[i]) = (roll(2) as u8, (roll(6) == 0).into());
                w.seated.still_moved();
                if roll(4) == 0 {
                    w.gate(i).rec_gen.store(0, Relaxed);
                }
                continue;
            }
            let i = w.seat(part);
            match roll(8) {
                0 | 1 => w.seated.go(part),
                2 if part % 4 == 0 => {
                    let x = roll(120) as f32 - 60.0;
                    w.world[part] = at(x);
                    w.sphere[i][0] = x;
                }
                3 => w.fade[part] = [0.0, 0.5, 1.0, 1.0][roll(4) as usize],
                4 => w.tint[part][3] = [0.0, 0.5, 1.0, 1.0][roll(4) as usize],
                5 => w.dissolve[part] = roll(3).min(1) as f32,
                6 => w.level[part] = roll(4) as u8 / 3,
                _ => {
                    w.seated.at.cls[i] = roll(5) as u8;
                    w.seated.still_moved();
                    w.seated.told();
                }
            }
        }
        w.x = (w.x + roll(5) as f32 * 3.0) % 60.0;
        let listed = w.pass(ONCE | FREE).0;
        // SAFETY: the route lives.
        ways[unsafe { (*w.route.visible().books()).why as usize }] += 1;
        let every = w.pass(EVERY | FREE).0;
        assert_eq!(listed, every, "round {round}: the set has whoever is in view");
        for asked in [ONCE, ONCE | AREA] {
            let taken = w.take(asked | FREE).0;
            let named = if asked & AREA != 0 { NAMED | NAMED_BLENDED } else { 0 };
            same_as_whole(&mut w, &taken, asked | KEPT_BLENDED, "walked");
            if named != 0 {
                // the camera turned since
                let was = core::mem::replace(&mut w.x, roll(60) as f32 - 60.0);
                same_as_whole(&mut w, &taken, asked & !PREPARE | KEPT_BLENDED | named, "by name");
                w.x = was;
                replays += taken.still.iter().flatten().count();
            }
        }
        for i in 0..N {
            w.gate(i).rec_gen.store(1, Relaxed);
            w.gate(i).rec_enroll.store(w.gate(i).enroll.load(Relaxed), Relaxed);
        }
    }
    assert!(cfg!(miri) || ways.iter().all(|&n| n > 100) && replays > 1000, "{ways:?}, {replays}");
    (1..N).for_each(|p| w.seated.go(p));
    let (told, n) = w.take(ONCE | AREA | FREE);
    assert_eq!((told, n.count, n.waiting_count, n.waiting_blended_count), (Told::default(), 0, 0, 0));
    assert_eq!(w.route.visible().class(0).len(), 0);
}

#[test]
fn a_list_of_the_callers_that_is_wrong_draws_no_slot_there_is_not() {
    let mut w = peopled();
    w.pass(ONCE);
    for bad in [[-1, 5000, 3, 3], [i32::MAX, i32::MIN, 0, 23]] {
        w.waiting[0][..4].copy_from_slice(&bad);
        w.waiting[1][..4].copy_from_slice(&bad);
        w.counts = (4, 4, 0);
        let n = w.pass(PERSPECTIVE | FREE | KEPT | AREA | NAMED | KEPT_BLENDED | NAMED_BLENDED).1;
        assert!(n.count as usize <= N && w.slot.iter().take(n.count as usize).all(|&i| (0..N as i32).contains(&i)));
    }
}
