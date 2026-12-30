use super::*;
use crate::alloy::db::box_grid::Bounds;
use crate::alloy::db::record_table::RecordTable;
use crate::alloy::db::scene_db::{DIRTY_ANIM, DIRTY_DEFORM};
use crate::alloy::db::seats::{Home, OBJ_TILE, Sizes};
use alloc::collections::BTreeMap;

const WORLD: u32 = 1;
const PANEL: u32 = 2;
const INDEX: u32 = 0xF_FFFF;

/// The scene database, small: what the seam writes, the fold reads.
struct Db {
    objects: RecordTable,
    parts: RecordTable,
    object: Vec<Object>,
    owner: Vec<u32>,
    recipe: Vec<i32>,
    /// The diffuse a part has of its own.
    own: Vec<u32>,
    seat: Vec<i32>,
}

impl Homes for Db {
    fn object_of(&self, part: usize) -> Home {
        let id = self.owner[part];
        let object = (id & INDEX) as usize;
        Home { object, lives: self.objects.valid(id), flags: self.object[object].flags }
    }
    fn seat_of(&self, part: usize) -> i32 {
        self.seat[part]
    }
    fn set_seat(&mut self, part: usize, slot: i32) {
        self.seat[part] = slot;
    }
}

impl Db {
    fn of(&self, of: Of) -> &RecordTable {
        if of == Of::Objects { &self.objects } else { &self.parts }
    }
}

impl Scene for Db {
    fn dirty(&self, of: Of, k: usize) -> Option<(usize, u32)> {
        self.of(of).dirty(k)
    }
    fn lives(&self, of: Of, row: usize) -> bool {
        self.of(of).live_at(row)
    }
    fn high(&self, of: Of) -> usize {
        self.of(of).head().high as usize
    }
    fn mark(&mut self, of: Of, row: usize, bits: u32) {
        (if of == Of::Objects { &mut self.objects } else { &mut self.parts }).mark(row, bits, |_| false);
    }
    fn marks(&self, of: Of) -> i64 {
        self.of(of).head().mark
    }
    fn marked_at(&self, of: Of, row: usize) -> i64 {
        self.of(of).marked_at(row)
    }
    fn take_dirty(&mut self, of: Of) {
        (if of == Of::Objects { &mut self.objects } else { &mut self.parts }).take_dirty();
    }
    fn object(&self, row: usize) -> Object {
        self.object[row]
    }
    fn recipe_of(&self, part: usize) -> i32 {
        self.recipe[part]
    }
    fn own_diffuse(&self, part: usize) -> u32 {
        self.own[part]
    }
    fn is_world(&self, id: u32) -> bool {
        id == WORLD
    }
}

/// What C# has written into a slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Drawn {
    part: i32,
    recipe: i32,
    staged: bool,
}

/// The renderer's side: it does what the lines say, and trips over one that finds something else in its slot than it says.
struct Host {
    db: Db,
    seats: Seats,
    grid: BoxGrid,
    fold: Fold,
    drawn: BTreeMap<i32, Drawn>,
    /// What each part's model offers, -1 for no geometry; and which recipes have theirs in memory.
    model: Vec<i32>,
    resident: Vec<bool>,
    log: Vec<Line>,
    pieces: usize,
    /// The line of this kind that comes first throws, with the frame, and with it all that is behind it in its piece.
    trips: Option<Do>,
    go: Go,
}

const OBJECTS: usize = 12;
const PARTS: usize = 64;
const RECIPES: usize = 6;

impl Host {
    fn new(slots: usize, waiting: usize) -> Self {
        Self::sized(OBJECTS, PARTS, slots, waiting)
    }

    fn sized(objects: usize, parts: usize, slots: usize, waiting: usize) -> Self {
        Self {
            db: Db {
                objects: RecordTable::new(objects, false, false),
                parts: RecordTable::new(parts, false, false),
                object: vec![Object::default(); objects],
                owner: vec![0; parts],
                recipe: vec![-1; parts],
                own: vec![0; parts],
                seat: vec![-1; parts],
            },
            seats: Seats::new(Sizes { slots, recipes: RECIPES, parts, objects }),
            grid: BoxGrid::new(objects, true),
            fold: Fold::new(objects, parts, waiting),
            drawn: BTreeMap::new(),
            model: vec![-1; parts],
            resident: vec![true; RECIPES],
            log: Vec::new(),
            pieces: 0,
            trips: None,
            go: Go::Begin,
        }
    }

    fn tables(&mut self) -> (&mut Fold, Tables<'_, Db>) {
        (&mut self.fold, Tables { seats: &mut self.seats, grid: &mut self.grid, db: &mut self.db })
    }

    fn doing(&mut self, l: Line) -> bool {
        let stands = self.drawn.get(&l.slot).copied();
        match l.what {
            Do::Vacate => {
                assert_eq!(stands.map(|d| d.part), Some(l.row), "{l:?} forgets another's");
                self.drawn.remove(&l.slot);
            }
            Do::Seat => {
                assert_eq!(stands, None, "{l:?} over somebody");
                self.drawn.insert(l.slot, Drawn { part: l.row, recipe: l.with, staged: false });
            }
            Do::Change => {
                assert_eq!(stands.map(|d| (d.part, d.recipe)), Some((l.row, l.with)), "{l:?}");
                self.drawn.insert(l.slot, Drawn { part: l.row, recipe: self.db.recipe[l.row as usize], staged: false });
            }
            Do::Stage => {
                let d = stands.unwrap_or_else(|| panic!("{l:?} of nobody"));
                assert_eq!((d.part, self.seats.tenant(l.slot as usize)), (l.row, (d.part, d.recipe)), "{l:?}");
                let staged = self.resident[d.recipe as usize];
                self.drawn.insert(l.slot, Drawn { staged, ..d });
                return staged;
            }
            Do::Unmade => {
                let p = l.row as usize;
                assert_eq!(self.db.recipe[p], -1);
                self.db.recipe[p] = self.model[p];
                let (fold, mut t) = self.tables();
                let lines = fold.made(&mut t, p, l.with as u32);
                return lines.into_iter().fold(true, |ok, l| self.doing(l) && ok);
            }
            Do::Recast => {
                for p in l.row..l.row + l.with {
                    let slot = self.db.seat[p as usize];
                    assert!(slot < 0 || self.drawn.get(&slot).is_some_and(|d| d.part == p), "{l:?} reads a seat before it is written");
                }
            }
            Do::Nothing | Do::Died | Do::Born | Do::Left | Do::Joined => {}
        }
        true
    }

    fn frame(&mut self) {
        self.log.clear();
        self.pieces = 0;
        if self.fold.tally.owed == 0 && self.db.objects.head().dirty_n + self.db.parts.head().dirty_n == 0 {
            return;
        }
        // what a frame that broke off has left is done first, and then this one
        let mut go = core::mem::replace(&mut self.go, Go::Begin);
        let mut left = go == Go::Resume;
        loop {
            let (fold, mut t) = self.tables();
            let more = fold.step(&mut t, go);
            let n = fold.lines().len();
            self.pieces += 1;
            let mut waits = false;
            for k in 0..n {
                let l = self.fold.lines()[k];
                if self.trips == Some(l.what) {
                    assert!(more, "nothing is left to walk");
                    (self.trips, self.go) = (None, Go::Resume);
                    return;
                }
                self.log.push(l);
                let ok = self.doing(l);
                self.fold.lines()[k].waits = (!ok).into();
                waits |= !ok;
            }
            go = if more || waits {
                Go::On
            } else if core::mem::take(&mut left) {
                Go::Begin
            } else {
                break;
            };
        }
        assert_eq!((self.db.objects.head().dirty_n, self.db.parts.head().dirty_n), (0, 0));
        for (slot, d) in &self.drawn {
            assert_eq!(self.seats.tenant(*slot as usize), (d.part, d.recipe));
        }
        assert_eq!(self.seats.books().live.get_i32(), self.drawn.len() as i32, "a seat nobody was told of");
        assert_eq!((self.seats.wrong(&self.db, 0, usize::MAX), self.seats.lost()), (None, 0));
    }

    /// What a whole pass of the audit finds, by name.
    fn audited(&self) -> Vec<(&'static str, i32)> {
        let mut a = audit::SeatAudit::default();
        let mut pass = |n| {
            while a.step(&self.seats, &self.fold, &self.grid, &self.db) < n {}
            (0..).map_while(|k| a.found(k)).filter(|f| f.1 != 0).collect::<Vec<_>>()
        };
        let first = pass(1);
        assert_eq!(pass(2), first, "a pass counts for itself");
        first
    }

    fn whats(&self) -> Vec<Do> {
        self.log.iter().map(|l| l.what).collect()
    }

    /// An object of `models.len()` parts, as the seam makes one.
    fn make(&mut self, scene: u32, flags: u16, models: &[i32]) -> Option<usize> {
        let id = self.db.objects.alloc();
        if id == 0 {
            return None;
        }
        let o = (id & INDEX) as usize;
        self.db.object[o] = Object { scene, first: 0, count: 0, flags, sphere: [5.0, 5.0, 0.0, 1.0] };
        self.db.mark(Of::Objects, o, DIRTY_CREATED);
        self.tree(o, id, models);
        Some(o)
    }

    fn tree(&mut self, o: usize, id: u32, models: &[i32]) {
        let Some(first) = self.db.parts.alloc_run(models.len()).filter(|_| !models.is_empty()) else {
            (self.db.object[o].first, self.db.object[o].count) = (0, 0);
            return;
        };
        (self.db.object[o].first, self.db.object[o].count) = (first as i32, models.len() as i32);
        for (p, m) in (first..).zip(models) {
            let (_, t) = self.tables();
            if let Some(l) = vacate(t.seats, t.db, p) {
                self.doing(l);
            }
            (self.db.owner[p], self.db.recipe[p], self.model[p]) = (id, -1, *m);
            self.db.mark(Of::Parts, p, DIRTY_CREATED);
        }
    }

    fn id(&self, o: usize) -> u32 {
        self.db.objects.gen_word(o) << 20 | o as u32
    }

    fn drop_tree(&mut self, o: usize) {
        let at = self.db.object[o];
        if at.count > 0 {
            assert!(self.db.parts.free_run(at.first as usize, |_| false));
        }
    }

    fn end(&mut self, o: usize) {
        self.drop_tree(o);
        assert!(self.db.objects.free(self.id(o), |_| false));
    }

    fn live(&self) -> Vec<usize> {
        (0..OBJECTS).filter(|&o| self.db.objects.live_at(o)).collect()
    }
}

trait Read {
    fn get_i32(&self) -> i32;
}

impl Read for core::sync::atomic::AtomicI32 {
    fn get_i32(&self) -> i32 {
        crate::graphics::tex_slots::shared::Cell::get(self)
    }
}

use Do::*;

#[test]
fn a_frame_in_order() {
    let mut h = Host::new(16, 8);
    h.frame();
    assert_eq!((h.log.len(), h.pieces), (0, 0), "a quiet frame is no call");

    let o = h.make(WORLD, 0, &[2, -1, 3]).unwrap();
    h.frame();
    assert_eq!(h.whats(), [Joined, Born, Unmade, Born, Unmade, Born, Unmade]);
    assert_eq!((h.pieces, h.drawn.len(), h.fold.tally().seated), (1, 2, 2));
    h.frame();
    assert_eq!((h.log.len(), h.pieces), (0, 0));

    // every part, the dummy asked again: one call
    h.db.mark(Of::Objects, o, DIRTY_XFORM);
    h.frame();
    assert_eq!((h.whats(), h.pieces, h.fold.tally().rewritten), ([Stage, Unmade, Stage].to_vec(), 1, 2));
    assert_eq!(h.log[0].how, 0);
    let first = h.db.object[o].first as usize;
    h.db.mark(Of::Parts, first, DIRTY_MATERIAL);
    h.db.mark(Of::Parts, first + 2, DIRTY_TREE);
    h.frame();
    assert_eq!(h.log.iter().map(|l| l.how).collect::<Vec<_>>(), [TEXTURES | VALUES, TEXTURES]);

    h.db.mark(Of::Objects, o, DIRTY_VISIBLE);
    h.frame();
    assert_eq!(h.log, [Line { what: Recast, row: first as i32, with: 3, ..Line::default() }]);
    h.db.recipe[first] = 5;
    h.db.mark(Of::Parts, first, DIRTY_MATERIAL);
    h.frame();
    assert_eq!((h.whats(), h.log[0].with), ([Change, Stage].to_vec(), 2));
    h.db.recipe[first] = -1;
    h.model[first] = -1;
    h.db.mark(Of::Parts, first, DIRTY_MATERIAL);
    h.frame();
    assert_eq!((h.whats(), h.drawn.len()), ([Unmade].to_vec(), 1), "a part that lost its recipe gives its seat up");

    h.db.object[o].scene = PANEL;
    h.db.mark(Of::Objects, o, DIRTY_MATERIAL);
    h.frame();
    assert_eq!(h.whats(), [Left, Joined, Unmade, Unmade, Vacate], "a panel's parts have no seat");
    assert_eq!((h.log[0].with, h.log[1].with), (WORLD as i32, PANEL as i32));
}

#[test]
fn a_part_freed_and_made_within_a_frame() {
    let mut h = Host::new(16, 8);
    let a = h.make(WORLD, 0, &[1, 1]).unwrap();
    h.frame();
    let part = h.db.object[a].first;
    h.end(a);
    let b = h.make(WORLD, OBJ_STATIC, &[4, 4]).unwrap();
    assert_eq!((a, part), (b, h.db.object[b].first), "the same rows");
    h.frame();
    // the seam cut the seats when it made the parts again, so only the lights hear of the old ones
    assert_eq!(h.whats(), [Left, Died, Died, Joined, Died, Born, Unmade, Died, Born, Unmade]);
    assert_eq!((h.drawn.len(), h.fold.tally().recycled), (2, 3));
    // made and freed again before anyone looked
    h.end(b);
    let c = h.make(WORLD, 0, &[4, 4]).unwrap();
    h.end(c);
    h.frame();
    assert_eq!((h.drawn.len(), h.grid.counts().movers, h.fold.tally().seated), (0, 0, 0));
}

#[test]
fn a_line_that_reads_seats_is_done_before_they_move() {
    let mut h = Host::new(16, 8);
    let a = h.make(WORLD, 0, &[1]).unwrap();
    let b = h.make(WORLD, 0, &[2]).unwrap();
    h.frame();
    h.db.mark(Of::Objects, a, DIRTY_VISIBLE);
    h.end(b);
    h.frame();
    assert_eq!((h.whats(), h.pieces), ([Recast, Left, Vacate, Died, Died].to_vec(), 2));
    // a new part takes the seat that one leaves, and one that has its recipe already comes behind it
    let c = h.make(WORLD, 0, &[3]).unwrap();
    let d = h.make(WORLD, 0, &[3]).unwrap();
    let p = h.db.object[d].first as usize;
    h.db.recipe[p] = 3;
    h.frame();
    assert_eq!((h.whats(), h.pieces), ([Joined, Joined, Born, Unmade, Born, Seat, Stage].to_vec(), 2));
    assert_eq!([c, d].map(|o| h.db.seat[h.db.object[o].first as usize]), [1, 2], "in the order they were marked");
}

#[test]
fn who_waits_is_asked_until_it_lands() {
    let mut h = Host::new(16, 3);
    h.resident = vec![false; RECIPES];
    let a = h.make(WORLD, 0, &[0, 1, 2]).unwrap();
    h.frame();
    // refused, asked once more at the end of the frame, and that is all
    assert_eq!((h.pieces, h.whats()[7..].to_vec(), h.fold.tally().waiting), (3, [Stage, Stage, Stage].to_vec(), 3));
    h.resident[1] = true;
    h.frame();
    assert_eq!((h.pieces, h.log.len(), h.fold.tally().waiting), (2, 3, 2));
    h.end(a);
    h.frame();
    assert_eq!((h.fold.tally().waiting, h.fold.waits.iter().any(|w| *w)), (0, false));

    // one too many: it is counted once, and the four take turns
    h.make(WORLD, 0, &[0, 0, 2, 2]).unwrap();
    h.frame();
    let books = |h: &Host| (h.fold.tally().waiting, h.fold.tally().owed, h.fold.tally().overflow);
    assert_eq!(books(&h), (4, 4, 1), "the next frame has work though nobody marks a thing");
    h.fold.forget();
    assert_eq!(books(&h), (4, 4, 0));
    h.frame();
    assert_eq!((books(&h), h.whats()), ((4, 4, 0), [Stage; 3].to_vec()));
    h.resident = vec![true; RECIPES];
    h.frame();
    h.frame();
    assert_eq!((books(&h), h.drawn.values().filter(|d| !d.staged).count()), ((0, 0, 0), 0));
    h.frame();
    assert_eq!(h.log, []);
}

#[test]
fn who_waits_past_the_most_costs_a_settled_scene_nothing() {
    const ROOM: usize = 100;
    let mut h = Host::sized(8, 1024, 400, ROOM);
    h.resident[1] = false;
    let waits = h.make(WORLD, OBJ_STATIC, &[1; 300]).unwrap();
    h.make(WORLD, OBJ_STATIC, &[1, 1]).unwrap();
    h.frame();
    let settled = *h.fold.tally();
    assert_eq!((settled.waiting, settled.overflow), (302, 202));
    let mut asked = BTreeMap::new();
    for _ in 0..302 {
        h.frame();
        // as many are asked for as when none is too many, none of them as if its material had changed, and nothing else is done
        assert!(h.log.len() == ROOM && h.log.iter().all(|l| (l.what, l.how) == (Stage, WAITED)));
        for l in &h.log {
            *asked.entry(l.row).or_insert(0) += 1;
        }
        let t = *h.fold.tally();
        assert_eq!(t, Tally { seated: 0, released: 0, rewritten: 0, still_last: 0, ..settled });
    }
    assert!(asked.len() == 302 && asked.values().all(|&n| n == ROOM), "and each as often as the next");

    // the dead leave without a turn, and what lands is drawn when each has had one
    h.end(waits);
    h.frame();
    h.frame();
    assert_eq!((h.log.len(), h.fold.tally().waiting), (2, 2));
    h.resident[1] = true;
    h.frame();
    assert_eq!((h.drawn.len(), h.drawn.values().all(|d| d.staged), h.fold.tally().owed), (2, true, 0));
}

#[test]
fn a_mark_asks_for_what_it_stands_for() {
    let mut h = Host::new(16, 8);
    let a = h.make(WORLD, 0, &[1, 1, 1]).unwrap();
    h.frame();
    let first = h.db.object[a].first as usize;
    let slot = |h: &Host, k: usize| h.db.seat[first + k];
    h.db.mark(Of::Parts, first, DIRTY_TEXTURE);
    h.frame();
    assert_eq!((h.whats(), h.log[0].how), ([Stage].to_vec(), TEXTURES));

    // a palette that moved is no news for a record, but for one that still waits for its mesh
    h.db.mark(Of::Parts, first, DIRTY_DEFORM);
    h.frame();
    assert_eq!(h.log, []);
    h.resident[1] = false;
    h.db.mark(Of::Parts, first, DIRTY_XFORM);
    h.frame();
    h.db.mark(Of::Parts, first, DIRTY_DEFORM);
    h.frame();
    assert_eq!(h.log.iter().map(|l| (l.what, l.how)).collect::<Vec<_>>(), [(Stage, 0), (Stage, WAITED)]);
    h.resident[1] = true;

    // freed and made again in one frame, and nobody cut its seat
    h.db.mark(Of::Parts, first + 1, DIRTY_DESTROYED | DIRTY_CREATED);
    h.frame();
    assert_eq!(h.whats(), [Vacate, Died, Born, Seat, Stage, Stage]);

    // a tree with fewer parts gives up the seats of the others
    let gone = [slot(&h, 1), slot(&h, 2)];
    h.db.object[a].count = 1;
    h.db.mark(Of::Objects, a, DIRTY_TREE);
    h.frame();
    assert_eq!((h.whats(), [h.log[0].slot, h.log[1].slot]), ([Vacate, Vacate, Stage].to_vec(), gone));

    // it leaves for a panel, goes on to another and comes back, and nothing else of it is marked
    let whats = [PANEL, PANEL + 1, WORLD].map(|scene| {
        h.db.object[a].scene = scene;
        h.db.mark(Of::Objects, a, DIRTY_ANIM);
        h.frame();
        h.whats()
    });
    assert_eq!(whats, [vec![Left, Joined, Vacate], vec![Left, Joined, Recast], vec![Left, Joined, Seat, Stage]]);

    // it dies and its row is another's before anyone looked: the seats of the first go, and not the second's
    let (id, was) = (h.id(a), slot(&h, 0));
    assert!(h.db.objects.free(id, |_| false));
    let b = h.make(WORLD, 0, &[2]).unwrap();
    assert!(a == b && h.db.object[b].first != first as i32);
    h.frame();
    assert_eq!((h.whats(), h.log[1].slot), ([Left, Vacate, Died, Joined, Born, Unmade].to_vec(), was));
}

#[test]
fn a_panels_parts_have_no_seat_and_a_worlds_all() {
    let mut h = Host::new(16, 8);
    let o = h.make(WORLD, 0, &[1, 2]).unwrap();
    h.frame();
    let first = h.db.object[o].first as usize;
    // `seated` is the one part with a seat as it goes, whatever brought that about
    let mut to = |scene, seated: usize| {
        let (_, t) = h.tables();
        let other = first + 1 - seated;
        let lines = [seat(t.seats, t.db, first + seated, 1 + seated as i32).unwrap().1, vacate(t.seats, t.db, other)];
        for l in lines.into_iter().flatten() {
            h.doing(l);
        }
        assert_eq!(h.drawn.len(), 1);
        h.db.object[o].scene = scene;
        h.db.mark(Of::Objects, o, DIRTY_VISIBLE);
        h.frame();
        h.drawn.len()
    };
    assert_eq!([to(PANEL, 0), to(WORLD, 0), to(PANEL, 1), to(WORLD, 1)], [0, 2, 0, 2]);
}

#[test]
fn a_still_object_is_filed_where_it_is() {
    let mut h = Host::new(16, 8);
    let box_at = |x: f32| Bounds { min: [x - 1.0, 4.0, -1.0], max: [x + 1.0, 6.0, 1.0] };
    let o = h.make(WORLD, OBJ_STATIC, &[1, 2]).unwrap();
    h.db.object[o].sphere[3] = 0.0;
    h.frame();
    assert_eq!((h.grid.counts().unboxed, h.fold.tally().still_parts), (1, 0), "it is not placed yet");
    h.db.object[o].sphere = [25.0, 5.0, 0.0, 1.0];
    h.db.mark(Of::Objects, o, DIRTY_ANIM);
    h.frame();
    let f = h.grid.filing(o as i32, &box_at(25.0));
    assert_eq!((h.grid.counts().unboxed, f.filed), (0, f.now), "any mark has it filed once it is");
    h.db.object[o].sphere[0] = 75.0;
    h.db.mark(Of::Objects, o, DIRTY_XFORM);
    h.frame();
    let f = h.grid.filing(o as i32, &box_at(75.0));
    assert_eq!(f.filed, f.now, "and again when it moved");
    // its parts are written again after their first frame, which a settled area never does
    h.db.mark(Of::Objects, o, DIRTY_MATERIAL);
    h.frame();
    let t = *h.fold.tally();
    assert_eq!((t.still_last, t.still_parts, t.still_objects, t.still_part_marks), (2, 2, 1, DIRTY_MATERIAL));
    h.db.mark(Of::Objects, o, DIRTY_VISIBLE);
    h.frame();
    assert_eq!((h.fold.tally().still_last, h.fold.tally().still_parts), (0, 2));
}

#[test]
fn each_fault_is_found_as_itself() {
    fn found(spoil: impl Fn(&mut Host, usize)) -> Vec<(&'static str, i32)> {
        let mut h = Host::new(16, 8);
        let a = h.make(WORLD, 0, &[1, 1]).unwrap();
        let b = h.make(WORLD, OBJ_STATIC, &[2]).unwrap();
        let c = h.make(PANEL, 0, &[3]).unwrap();
        h.frame();
        h.end(b);
        h.frame();
        assert_eq!((h.audited(), h.db.recipe[h.db.object[c].first as usize]), (vec![], 3), "a sound one, with a panel's part in no seat");
        let first = h.db.object[a].first as usize;
        spoil(&mut h, first);
        h.audited()
    }
    let one = |what| vec![(what, 1)];
    let counts = |h: &Host| {
        let b = h.seats.books();
        crate::alloy::db::seats::Counts { high: b.high.get_i32(), live: b.live.get_i32(), free: b.free.get_i32(), avail: 0 }
    };
    assert_eq!(found(|h, p| h.seats.name(h.db.seat[p] as usize, p as i32, 5)), one("seats out of order"));
    // freed and nobody folds it: its seat stays, and still draws it
    assert_eq!(found(|h, p| assert!(h.db.parts.free(h.db.parts.gen_word(p) << 20 | p as u32, |_| false))), one("seats of dead parts"));
    assert_eq!(found(|h, p| h.db.seat[p] = 2), [("seats out of order", 1), ("parts in a seat not theirs", 1)]);
    assert_eq!(
        found(|h, p| {
            vacate(&mut h.seats, &mut h.db, p);
        }),
        one("parts nobody seats")
    );
    assert_eq!(found(|h, _| h.seats.count(crate::alloy::db::seats::Counts { free: 0, ..counts(h) })), one("seats neither free nor taken"));
    assert_eq!(found(|h, _| h.seats.name(2, 9, -1)), [("seats out of order", 1), ("seats of dead parts", 1), ("free seats taken", 1)]);
    assert_eq!(found(|h, p| h.grid.remove(h.db.object_of(p).object as i32)), one("objects in no grid"));
    assert_eq!(found(|h, p| h.grid.add_unboxed(h.db.object_of(p).object as i32 + 1).unwrap()), one("dead objects in the grid"));
}

#[test]
fn a_long_list_comes_in_pieces() {
    let mut h = Host::sized(4, 2 * PIECE, PIECE, 8);
    h.make(WORLD, 0, &vec![1; PIECE - 1]).unwrap();
    h.frame();
    assert_eq!((h.log.len(), h.pieces), (2 * PIECE - 1, 2));
    assert_eq!((h.drawn.len(), h.fold.tally().seated), (PIECE - 1, PIECE as i32 - 1));
}

#[test]
fn who_found_no_seat_gets_one_when_it_is_free() {
    let mut h = Host::new(3, 8);
    let a = h.make(WORLD, 0, &[1, 1]).unwrap();
    let b = h.make(WORLD, 0, &[2, 2, 2]).unwrap();
    h.frame();
    let late = h.db.object[b].first + 1;
    assert_eq!((h.drawn.len(), &h.fold.unseated[..]), (3, &[late, late + 1][..]));
    // marked while it stands there, it stands there once
    h.db.mark(Of::Parts, late as usize, DIRTY_XFORM);
    h.frame();
    assert_eq!((h.log.len(), h.fold.unseated.len()), (0, 2));
    h.end(a);
    h.frame();
    assert_eq!((h.drawn.len(), h.fold.unseated.len()), (1, 2), "the seats came free in this frame's fold");
    h.frame();
    assert_eq!((h.whats(), h.drawn.len(), h.fold.unseated.len()), ([Seat, Stage, Seat, Stage].to_vec(), 3, 0));
    assert!(h.log.iter().all(|l| l.what != Stage || l.how == TEXTURES));

    // the same two are turned away a second time, and stand there again
    h.db.object[b].scene = PANEL;
    h.db.mark(Of::Objects, b, DIRTY_VISIBLE);
    h.db.mark(Of::Parts, late as usize, DIRTY_MATERIAL);
    h.db.mark(Of::Parts, late as usize + 1, DIRTY_MATERIAL);
    h.frame();
    let c = h.make(WORLD, 0, &[1, 1]).unwrap();
    h.frame();
    h.db.object[b].scene = WORLD;
    h.db.mark(Of::Objects, b, DIRTY_VISIBLE);
    h.frame();
    assert_eq!((h.drawn.len(), &h.fold.unseated[..], h.fold.tally().owed), (3, &[late, late + 1][..], 2));
    h.end(c);
    h.frame();
    h.frame();
    assert_eq!((h.drawn.len(), h.fold.tally().owed), (3, 0));
}

#[test]
fn the_dead_in_line_use_up_no_seat() {
    /// Frames until the last in line is drawn from the one seat there is, with `dead` parts before it that died in line.
    fn frames(dead: &[usize]) -> usize {
        let mut h = Host::sized(24, 1 << 16, 1, 8);
        let sits = h.make(WORLD, 0, &[1]).unwrap();
        let die: Vec<usize> = dead.iter().map(|n| h.make(WORLD, 0, &vec![1; *n]).unwrap()).collect();
        let last = h.make(WORLD, 0, &[2]).unwrap();
        h.frame();
        assert_eq!(h.fold.unseated.len(), dead.iter().sum::<usize>() + 1);
        for o in die.into_iter().chain([sits]) {
            h.end(o);
        }
        let part = h.db.object[last].first as usize;
        (1..).find(|_| {
            h.frame();
            h.db.seat[part] >= 0
        })
        .unwrap()
    }
    // the seat comes free in the first frame's fold
    assert_eq!((frames(&[]), frames(&[100])), (2, 2));
    // the bound on what one frame looks at: the first look ends one short of the live part, the second begins with it
    assert_eq!((frames(&[LOOKED / 4; 4]), frames(&[LOOKED / 4 - 1; 4])), (3, 2));
}

#[test]
fn who_stands_in_line_is_seated_before_who_came_later() {
    /// Frames until a part is drawn that found all of `seats` taken, while each frame `turnover` parts die and as many are born. Born
    /// `after`, they take the rows of the dead, and the seam cuts the seats of those itself; born before, the fold does it.
    fn frames(seats: usize, turnover: usize, after: bool) -> usize {
        let mut h = Host::new(seats, 8);
        let mut old: VecDeque<usize> = (0..seats).map(|_| h.make(WORLD, 0, &[1]).unwrap()).collect();
        let waits = h.make(WORLD, 0, &[2]).unwrap();
        h.frame();
        let part = h.db.object[waits].first as usize;
        assert!(h.db.seat[part] < 0);
        let seated = |_: &usize| {
            let dead: Vec<usize> = old.drain(..turnover).collect();
            if after {
                dead.iter().for_each(|&o| h.end(o));
            }
            old.extend((0..turnover).map(|_| h.make(WORLD, 0, &[3]).unwrap()));
            if !after {
                dead.iter().for_each(|&o| h.end(o));
            }
            h.frame();
            assert_eq!((h.fold.kept, h.fold.turn.iter().any(|t| *t)), (0, false));
            h.db.seat[part] >= 0
        };
        (1..100).find(seated).expect("it waits for ever")
    }
    assert_eq!([frames(1, 1, true), frames(3, 1, true), frames(3, 2, true)], [1, 1, 1]);
    // the fold frees the seat after it called who stands in line, so that is the next frame's
    assert_eq!([frames(1, 1, false), frames(3, 1, false), frames(3, 2, false)], [2, 2, 2]);
}

#[test]
fn a_kept_seat_is_given_back_whatever_becomes_of_who_it_was_kept_for() {
    // `a` leaves the seat, `b` is called, and a newborn behind it finds the seat kept; then something happens to `b`
    fn after(then: impl Fn(&mut Host, usize, usize)) -> (Host, usize, usize) {
        let mut h = Host::new(1, 8);
        let a = h.make(WORLD, 0, &[1]).unwrap();
        let b = h.make(WORLD, 0, &[2]).unwrap();
        h.frame();
        h.end(a);
        h.frame();
        assert_eq!((h.drawn.len(), h.fold.unseated.len()), (0, 1));
        let new = h.make(WORLD, 0, &[3]).unwrap();
        let p = h.db.object[b].first as usize;
        then(&mut h, b, p);
        (h, b, new)
    }
    let drawn = |h: &Host| h.drawn.values().map(|d| d.recipe).collect::<Vec<_>>();
    let sound = |h: &Host| assert_eq!((h.fold.kept, h.fold.turn.iter().any(|t| *t), h.fold.tally().owed), (0, false, 0));

    let (h, ..) = after(|h, _, _| h.frame());
    assert_eq!((drawn(&h), h.fold.unseated.len()), (vec![2], 1));
    assert_eq!(h.seats.books().refused.get_i32(), 2, "who found it kept was turned away as from a full table");
    // it dies, goes to a panel or is offered no recipe in the frame that calls it: the newborn has the seat a frame later
    for k in 0..3 {
        let (mut h, b, _) = after(|h, b, p| match k {
            0 => h.end(b),
            1 => {
                h.db.object[b].scene = PANEL;
                h.db.mark(Of::Objects, b, DIRTY_VISIBLE);
            }
            _ => (h.db.recipe[p], h.model[p]) = (-1, -1),
        });
        h.frame();
        h.frame();
        assert_eq!((drawn(&h), h.db.objects.live_at(b)), (vec![3], k != 0), "{k}");
        sound(&h);
    }
    // the frame that called it breaks off before its turn, and it dies, or does not, before the next goes on
    for dies in [false, true] {
        let (mut h, b, new) = after(|h, _, _| {
            h.trips = Some(Unmade);
            // a line that reads seats, so that the walk stops there with the call open
            h.make(WORLD, 0, &[-1]).unwrap();
        });
        let q = h.db.object[new].first as usize;
        h.db.recipe[q] = 3;
        h.frame();
        assert_eq!((h.fold.kept, h.go), (1, Go::Resume), "it is still to come");
        if dies {
            h.end(b);
        }
        h.frame();
        h.frame();
        assert_eq!(drawn(&h), [if dies { 3 } else { 2 }]);
        assert_eq!((h.fold.kept, h.fold.turn.iter().any(|t| *t)), (0, false));
        // and when it is given up for good
        let (mut h, ..) = after(|h, _, _| h.trips = Some(Born));
        h.make(WORLD, 0, &[-1]).unwrap();
        h.frame();
        h.go = Go::Begin;
        h.frame();
        h.frame();
        assert_eq!((h.fold.kept, h.fold.turn.iter().any(|t| *t), h.drawn.len()), (0, false, 1));
    }
    // somebody was seated by hand in what was kept: it stands in line again, and nothing is counted below none
    let (mut h, ..) = after(|h, _, _| {
        let hand = h.make(WORLD, 0, &[4]).unwrap();
        let p = h.db.object[hand].first as usize;
        h.db.recipe[p] = 4;
        let (_, t) = h.tables();
        let l = seat(t.seats, t.db, p, 4).unwrap().1.unwrap();
        h.doing(l);
    });
    h.frame();
    assert_eq!((drawn(&h), h.fold.kept, h.fold.unseated.len()), (vec![4], 0, 2));
}

#[test]
fn who_went_to_a_panel_in_line_uses_up_no_seat() {
    let mut h = Host::new(1, 8);
    let a = h.make(WORLD, 0, &[1]).unwrap();
    let b = h.make(WORLD, 0, &[2]).unwrap();
    let c = h.make(WORLD, 0, &[3]).unwrap();
    h.frame();
    h.db.object[b].scene = PANEL;
    h.db.mark(Of::Objects, b, DIRTY_ANIM);
    h.end(a);
    h.frame();
    h.frame();
    assert_eq!((h.drawn.values().map(|d| d.recipe).collect::<Vec<_>>(), h.fold.tally().owed), (vec![3], 0));
    h.end(c);
    h.db.object[b].scene = WORLD;
    h.db.mark(Of::Objects, b, DIRTY_ANIM);
    h.frame();
    h.frame();
    assert_eq!(h.drawn.values().map(|d| d.recipe).collect::<Vec<_>>(), [2], "and it is seated when it comes back");
}

#[test]
fn a_mark_made_after_a_frame_broke_off_is_not_lost() {
    // a part before the break: the third takes another recipe, so the walk stops there, and the dummy's line throws
    let mut h = Host::new(16, 8);
    let o = h.make(WORLD, 0, &[2, -1, 3]).unwrap();
    h.frame();
    let first = h.db.object[o].first as usize;
    h.db.recipe[first + 2] = 4;
    h.db.mark(Of::Objects, o, DIRTY_MATERIAL);
    h.trips = Some(Unmade);
    h.frame();
    assert_eq!((h.whats(), h.db.parts.head().dirty_n), ([Stage].to_vec(), 3));
    h.db.recipe[first] = 5;
    h.db.mark(Of::Parts, first, DIRTY_MATERIAL);
    h.frame();
    assert_eq!(h.whats(), [Change, Stage, Change, Stage], "the rest, and the one that was marked again");
    assert_eq!((h.log[0].with, h.log[2].with, h.drawn[&h.db.seat[first]].recipe), (3, 2, 5));
    h.frame();
    assert_eq!(h.pieces, 0, "and it is over");

    // objects before it: one that came to life in that frame, one on the row of another, one that was there, and one that nobody marks again
    let mut h = Host::new(16, 8);
    let o = h.make(WORLD, 0, &[2, -1, 3]).unwrap();
    let again = h.make(WORLD, 0, &[1]).unwrap();
    let other = h.make(WORLD, 0, &[1]).unwrap();
    let idle = h.make(WORLD, 0, &[1]).unwrap();
    h.frame();
    h.end(again);
    h.db.mark(Of::Objects, o, DIRTY_VISIBLE);
    h.db.mark(Of::Objects, idle, DIRTY_XFORM);
    let again = h.make(WORLD, 0, &[2]).unwrap();
    let new = h.make(WORLD, 0, &[2]).unwrap();
    h.db.mark(Of::Objects, other, DIRTY_TREE);
    h.trips = Some(Recast);
    h.frame();
    assert_eq!((h.whats().contains(&Recast), h.db.objects.head().dirty_n), (false, 5));
    for o in [o, new, again] {
        h.db.object[o].scene = PANEL;
        h.db.mark(Of::Objects, o, DIRTY_VISIBLE);
    }
    h.frame();
    let mut drawn: Vec<u32> = h.drawn.values().map(|d| h.db.owner[d.part as usize]).collect();
    drawn.sort_unstable();
    assert_eq!(drawn, [h.id(other), h.id(idle)], "the panel's have no seat");
    let said = |what, o: usize| h.log.iter().filter(|l| (l.what, l.row, l.with) == (what, o as i32, WORLD as i32)).count();
    assert_eq!([said(Left, o), said(Left, new), said(Joined, new)], [1, 1, 0], "each leaves the world once, and nobody joins it anew");
    let part = h.db.object[idle].first;
    let staged: Vec<u8> = h.log.iter().filter(|l| l.what == Stage && l.row == part).map(|l| l.how).collect();
    assert_eq!(staged, [0], "and who was not marked again is folded once");
}

#[test]
fn a_range_past_the_table_is_counted_and_not_walked() {
    let mut h = Host::new(16, 8);
    let o = h.make(WORLD, 0, &[1]).unwrap();
    h.db.object[o].count = i32::MAX;
    h.frame();
    assert_eq!(h.fold.tally().bad_ranges, 1);
    assert_eq!(h.fold.made(&mut Tables { seats: &mut h.seats, grid: &mut h.grid, db: &mut h.db }, PARTS, 0), [Line::default(); 2]);
}

#[test]
fn what_is_missing_near_the_player_is_named_once_and_the_nearest_first() {
    use crate::alloy::db::recipe_class::{Diffuse, Routes};
    use crate::alloy::db::recipes::{Key, Recipes, Terms};
    let mut recipes = Recipes::new();
    // recipe r draws with texture r + 1, and all with a normal map that is on its way as well
    for r in 0..RECIPES {
        assert_eq!(recipes.take(Key { model: 1, node_key: r as i32 }, None, false), Some(r));
        let mut t = Terms::default();
        (t.textures[0], t.textures[1]) = (r as u32 + 1, 99);
        recipes.fill(r, &t, &[], Diffuse::default(), Routes { bumpy_water: false, glass: false });
    }
    let mut h = Host::new(5, 8);
    let mut put = |scene, x: f32, models: &[i32]| {
        let o = h.make(scene, 0, models).unwrap();
        h.db.object[o].sphere = [100.0 + x, 0.0, 0.0, 2.0];
    };
    put(WORLD, -20.0, &[0, 1]);
    put(WORLD, 7.0, &[1, -1, 2]);
    put(PANEL, 0.0, &[3]);
    put(WORLD, 32.5, &[4]);
    // the table has no seat left for this one: it is not drawn
    put(WORLD, 1.0, &[5]);
    h.frame();
    let look = |h: &Host, at: f32| {
        let mut out = vec![near::Missing { id: 7, away: 0.0 }];
        near::missing(&h.db, &h.seats, &recipes, |id| id != 3, [at, 0.0, 0.0], &mut out);
        out.iter().map(|m| (m.id, m.away)).collect::<Vec<_>>()
    };
    assert_eq!(look(&h, 100.0), [(2, 5.0), (1, 18.0)], "3 is in, 4 is a panel's, 5 is 30.5 m away");
    assert_eq!(look(&h, 101.0), [(2, 4.0), (1, 19.0), (5, 29.5)]);
    assert_eq!(look(&h, 81.0), [(1, 0.0), (2, 0.0)], "inside a ball");
    let gone = h.live()[0];
    h.end(gone);
    h.frame();
    assert_eq!(look(&h, 81.0)[0], (2, 24.0));

    // of the three parts that are left there, the first draws with 2 and the last with 3, unless they have a texture of their own
    let first = h.db.object[h.live()[0]].first as usize;
    let mut with = |own: [u32; 2]| {
        [h.db.own[first], h.db.own[first + 2]] = own;
        look(&h, 100.0)
    };
    assert_eq!(with([0, 0]), [(2, 5.0)]);
    assert_eq!(with([8, 0]), [(8, 5.0)], "2 is drawn nowhere");
    assert!(with([3, 0]).is_empty(), "its own is in, whether or not its recipe's is");
    assert_eq!(with([3, 8]), [(8, 5.0)], "and its own is on its way where its recipe's is in");
}

/// Objects come, go, change and move in every order for many frames, on few rows, and after each frame a slot holds what the
/// database says and nothing its last tenant left.
#[test]
fn no_slot_keeps_what_its_last_part_left() {
    const FRAMES: usize = if cfg!(miri) { 60 } else { 120_000 };
    for (slots, waiting) in [(PARTS, PARTS), (9, 4)] {
        let mut h = Host::new(slots, waiting);
        let ample = slots == PARTS;
        let mut rng = 0xf01d_u64;
        let mut roll = |n: usize| {
            rng = rng.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            (rng >> 33) as usize % n
        };
        let mut most = 0;
        // who stood in line before the frame, in order
        let mut line: Vec<(i32, u32)> = Vec::new();
        for f in 0..FRAMES {
            for _ in 0..roll(6) {
                let live = h.live();
                let some = if live.is_empty() { usize::MAX } else { live[roll(live.len())] };
                let models: Vec<i32> = (0..1 + roll(7)).map(|_| (roll(RECIPES + 2) as i32 - 2).max(-1)).collect();
                match roll(12) {
                    0..3 if live.len() < OBJECTS - 2 => {
                        let scene = if roll(6) == 0 { PANEL } else { WORLD };
                        h.make(scene, [0, OBJ_STATIC, OBJ_STATIC | OBJ_TILE][roll(3)], &models);
                    }
                    r if live.is_empty() => h.resident[r % RECIPES] ^= true,
                    0..5 => h.end(some),
                    5 => {
                        h.drop_tree(some);
                        h.tree(some, h.id(some), &models);
                        h.db.mark(Of::Objects, some, DIRTY_TREE);
                    }
                    6 => {
                        h.db.object[some].scene ^= WORLD ^ PANEL;
                        h.db.mark(Of::Objects, some, if roll(2) == 0 { DIRTY_VISIBLE } else { DIRTY_MATERIAL });
                    }
                    r @ (7 | 8) if h.db.object[some].count > 0 => {
                        let p = h.db.object[some].first as usize + roll(h.db.object[some].count as usize);
                        h.db.recipe[p] = if r == 7 { roll(RECIPES) as i32 } else { -1 };
                        h.db.mark(Of::Parts, p, DIRTY_MATERIAL);
                    }
                    9 => {
                        let r = roll(RECIPES);
                        h.resident[r] ^= true;
                    }
                    _ => h.db.mark(Of::Objects, some, 1 << roll(7)),
                }
            }
            // one whose row is another's by now, or that lost its recipe, stands there anew
            let rows = h.fold.unseated.clone();
            line.retain(|&(p, id)| h.db.parts.gen_word(p as usize) == id && h.db.recipe[p as usize] >= 0);
            h.frame();
            most = most.max(h.drawn.len());
            assert_eq!((h.fold.kept, h.fold.turn.iter().any(|t| *t)), (0, false), "frame {f}: a seat is kept for nobody");
            // whoever still stands there does so in the same order and before everyone who came in this frame
            let before: Vec<i32> = line.iter().map(|l| l.0).filter(|p| h.fold.unseated.contains(p)).collect();
            let anew = |l: &&Line| l.what == Seat && !rows.contains(&l.row);
            assert!(before.is_empty() || h.log.iter().find(anew).is_none(), "frame {f}: one that came later was seated before {before:?}");
            // (a row used again keeps the place its last tenant had)
            let stood: Vec<i32> = h.fold.unseated.iter().filter(|p| line.iter().any(|l| l.0 == **p)).copied().collect();
            assert_eq!(stood, before, "frame {f}: the line changed its order");
            line = h.fold.unseated.iter().map(|&p| (p, h.db.parts.gen_word(p as usize))).collect();
            if f % 64 == 0 {
                assert_eq!(h.audited(), [], "frame {f}");
            }
            assert!(h.fold.waits.iter().filter(|w| **w).count() == h.fold.waiting.len() + h.fold.over.len());
            assert!(h.fold.waiting.len() <= waiting && h.fold.over.len() <= PARTS);
            for d in h.drawn.values() {
                let p = d.part as usize;
                assert!(h.db.parts.live_at(p), "frame {f}: a dead part is drawn");
                assert_eq!(d.recipe, h.db.recipe[p], "frame {f}");
                assert_eq!(h.db.object(h.db.object_of(p).object).scene, WORLD, "frame {f}: a panel's part has a seat");
                assert!(d.staged || h.fold.waits[p], "frame {f}: part {p} is not staged and nobody asks again");
            }
            assert!(h.fold.unseated.len() <= PARTS && (!ample || h.fold.unseated.is_empty()));
            for p in (0..PARTS).filter(|&p| h.db.parts.live_at(p) && h.db.recipe[p] >= 0) {
                let world = h.db.object(h.db.object_of(p).object).scene == WORLD;
                assert!(!world || h.fold.stands[p] || h.db.seat[p] >= 0 || h.fold.filed[h.db.object_of(p).object].scene != WORLD, "frame {f}: part {p} has no seat");
            }
        }
        for o in h.live() {
            h.end(o);
        }
        h.frame();
        assert_eq!(h.audited(), []);
        let left = (h.drawn.len(), h.fold.waiting.len() + h.fold.over.len(), h.seats.lost(), h.grid.counts());
        assert_eq!((left.0, left.1, left.2, left.3.filed + left.3.movers + left.3.unboxed), (0, 0, 0, 0));
        assert!(ample || most == slots || cfg!(miri), "the small table never ran full: {most}");
    }
}
