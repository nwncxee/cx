//! A long session of casters that come, go, are handed on, move and change, against who should cast.

extern crate std;

use alloc::collections::{BTreeMap, BTreeSet};
use core::cell::RefCell;

use super::staging::stages;
use super::tests::{N, World, mesh};
use super::*;
use super::bakes::{Ask, asks, edges, maps, sets};
use crate::alloy::db::arena::layout::Fmt;
use crate::graphics::tex_coverage::{COV_CUTOUT, COV_OPAQUE, COV_UNKNOWN};

std::thread_local! {
    /// The layers that were cleared since they were last asked for.
    static CLEARED: RefCell<Vec<(u8, i32)>> = const { RefCell::new(Vec::new()) };
}

extern "C" fn clears(map: i32, layer: i32) -> i32 {
    CLEARED.with(|c| c.borrow_mut().push((map as u8, layer)));
    1
}

extern "C" fn has_room(_: i32) -> i32 {
    1
}

/// Who is in a layer of a map: slot, tenancy, place, and whether it has holes.
type Drawn = BTreeSet<(i32, i32, i32, bool)>;

/// What one slot casts: its tenancy, its sphere's place, its indices, and whether its batch cuts.
type Cast = (i32, i32, u32, bool);

struct Churn {
    w: World,
    seed: u64,
    touched: Vec<i32>,
    generation: i32,
    seen: BTreeMap<i32, Cast>,
    ask: Ask,
    /// By who they are: where, and how far they reach.
    lights: BTreeMap<isize, ([f32; 3], f32)>,
    /// The lights somebody carries.
    carried: BTreeSet<isize>,
    layers: BTreeMap<(u8, i32), Drawn>,
    /// How far from its light a layer began when it was drawn last.
    begins: BTreeMap<(u8, i32), f32>,
    dark: bool,
}

impl Churn {
    fn new(seed: u64) -> Self {
        let mut w = World::new();
        w.order = (0..N as i32).collect();
        (0..N).for_each(|i| w.held[i] = 0);
        w.casts.fill(0);
        let mut ask = super::bakes::tests::asked(clears, has_room);
        ask.flags = asks::STAGED | asks::SELECTS | asks::ARMED | asks::SPLIT | asks::SUN_SPLIT | asks::EVENTS;
        ask.focus = [100.0, 0.0, 0.0];
        Self {
            w, seed, touched: Vec::new(), generation: 1, seen: BTreeMap::new(), ask, lights: BTreeMap::new(), carried: BTreeSet::new(),
            layers: BTreeMap::new(), begins: BTreeMap::new(), dark: false,
        }
    }

    fn any(&mut self, n: u64) -> u64 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 7;
        self.seed ^= self.seed << 17;
        self.seed % n
    }

    /// `AlloyRenderer.SetCastOk`: who is told that a slot begins or stops to cast.
    fn turn(&mut self, i: usize, on: bool) {
        if (self.w.casts[i] != 0) == on {
            return;
        }
        self.w.casts[i] = on.into();
        let list = &mut self.w.list;
        let Seat { row, of, .. } = list.seats[i];
        if !on {
            if list.head.collect > 0 && of == list.head.collect && row < list.head.count {
                let n = list.head.offs as usize;
                list.offs[n] = row;
                list.head.offs += 1;
            }
        } else if list.listed(i) {
            self.touched.push(i as i32);
        } else {
            let n = list.admitted.count.fetch_add(1, Relaxed) as usize;
            list.admits[n].store(i as i32, Relaxed);
            self.generation += 1;
        }
    }

    fn enroll(&mut self, i: usize) {
        // SAFETY: a slot of the world.
        let gate = unsafe { &(*self.w.seats.view().gate.add(i)).enroll };
        gate.store(gate.load(Relaxed) + 1, Relaxed);
    }

    /// The part that sits at `i` goes.
    fn leaves(&mut self, i: usize) {
        self.turn(i, false);
        self.w.held[i] = 0;
        self.enroll(i);
    }

    /// Another sits down there, with a mesh, a place and a look of its own.
    fn sits(&mut self, i: usize) {
        self.leaves(i);
        self.w.held[i] = 1;
        let (at, count, look) = (self.any(200) as f32, 3 + self.any(50) as i32, self.any(4) as u8);
        self.w.sphere[i] = [at, 0.0, 0.0, 1.0];
        mesh(&self.w.meshes, i as i32 + 1, [count, 0, 0], if look == 3 { Fmt::Skinned } else { Fmt::Static });
        self.w.cls[i] = if look == 1 { CUTOUT } else { OPAQUE };
        self.w.texture(i, 1 + i, [COV_OPAQUE, COV_CUTOUT, COV_UNKNOWN, COV_CUTOUT][look as usize], 200, 0);
        self.turn(i, true);
    }

    /// One thing that happens, ahead of the shadow slot or behind it.
    fn happens(&mut self, turn: i32) {
        let i = self.any(N as u64) as usize;
        match self.any(16) {
            0 | 1 => self.leaves(i),
            2..=4 => self.sits(i),
            5 | 6 if self.w.held[i] != 0 => self.turn(i, false),
            7 | 8 if self.w.held[i] != 0 => self.turn(i, true),
            9..=11 => {
                self.w.sphere[i][0] = self.any(200) as f32;
                self.w.moves_at(i, turn);
                self.touched.push(i as i32);
            }
            12 => {
                // the holes of its texture arrive
                let coverage = if self.any(2) == 0 { COV_OPAQUE } else { COV_CUTOUT };
                let id = self.w.texture(i, 1 + i, coverage, 200, 0);
                self.w.list.arrived(id);
            }
            13 => {
                // its mesh lies elsewhere
                let count = 3 + self.any(50) as i32;
                mesh(&self.w.meshes, i as i32 + 1, [count, 0, 0], Fmt::Static);
                self.touched.push(i as i32);
                self.generation += 1;
            }
            // a worker that hung is still writing
            14 => self.touched.extend([-1, i32::MAX, N as i32]),
            _ => {}
        }
    }

    /// Who should cast, by the world alone.
    fn should(&self) -> BTreeMap<i32, Cast> {
        let w = &self.w;
        let on = (0..N).filter(|i| w.held[*i] != 0 && w.casts[*i] != 0);
        on.map(|i| {
            // SAFETY: a slot of the world, and a row that was made.
            let (enroll, seen) = unsafe { ((*w.seats.view().gate.add(i)).enroll.load(Relaxed), w.meshes.row_made(i + 1).read().unwrap()) };
            (i as i32, (enroll, w.sphere[i][0] as i32, seen.count[0] as u32, w.textures.coverage[1 + i].get() != COV_OPAQUE))
        })
        .collect()
    }

    /// Who does, by the records a view would draw.
    fn does(&self) -> BTreeMap<i32, Cast> {
        let l = &self.w.list;
        let mut all = BTreeMap::new();
        for b in &l.batches[..l.head.batches as usize] {
            let mut moving = 0;
            for d in b.start as usize..(b.start + b.len) as usize {
                let r = l.source[d];
                moving += r.set_flag as i32;
                if r.index_count == 0 {
                    continue;
                }
                let row = l.rows[l.row_of[d] as usize];
                let cast = (row.enroll, row.sphere[0] as i32, r.index_count, b.stage == stages::MASK);
                assert!(all.insert(r.slot as i32, cast).is_none(), "slot {} is drawn twice", r.slot);
                assert_eq!((row.staged as usize, row.off, row.slot), (d, 0, r.slot as i32));
            }
            assert_eq!(moving, b.moving);
        }
        all
    }

    fn frame(&mut self, n: i32) {
        for _ in 0..self.any(4) {
            self.happens(self.w.pass.turn + 1);
        }
        match self.any(40) {
            0 => self.w.list.drop_list(),
            // the world goes away, and another begins
            1 => {
                self.w.list.release();
                self.w.list.edge(edges::RELEASE);
            }
            3 => {
                self.w.list.edge(edges::WORLD);
                self.w.list.head.invalidate = 1;
            }
            // a frame that has no shadow slot
            2 => self.w.pass.frame += 1,
            _ => {}
        }
        self.w.pass.generation = self.generation;
        let touched = core::mem::take(&mut self.touched);
        let did = self.w.next(&touched);
        let staged = self.w.stage();
        // SAFETY: the pass it was brought up to date with.
        unsafe { self.w.list.audit_all(&self.w.pass) };
        let wrong: Vec<_> = (0..).map_while(|k| self.w.list.audited(k)).filter(|f| f.1 != 0).collect();
        assert!(wrong.is_empty(), "frame {n}: {wrong:?}");
        let (now, should) = (self.does(), self.should());
        assert_eq!(now, should, "frame {n}, {did:?}");
        assert_eq!(staged.count, self.w.list.head.staged);
        self.told(n, &now);
        self.seen = now;
        self.bakes(n);
        for _ in 0..self.any(4) {
            self.happens(self.w.pass.turn);
        }
    }

    /// What light and focus do.
    fn shines(&mut self) {
        let id = 1 + self.any(6) as isize;
        match self.any(24) {
            0 | 1 => _ = self.lights.remove(&id),
            2..=4 => {
                let x = self.any(200) as f32;
                self.lights.entry(id).or_insert(([x, 0.0, 2.0], 12.0));
            }
            5 | 6 => {
                if let Some(l) = self.lights.get_mut(&id) {
                    l.0[0] += 1.0;
                }
            }
            7 => {
                let far = 6.0 + self.any(12) as f32;
                if let Some(l) = self.lights.get_mut(&id) {
                    l.1 = far;
                }
            }
            11 | 12 => {
                if !self.carried.remove(&id) {
                    self.carried.insert(id);
                }
            }
            13 if self.any(8) == 0 => self.ask.near = [0.3, 1.0, 2.0][self.any(3) as usize],
            8 | 9 => self.ask.focus[0] = self.any(200) as f32,
            // what was recorded is lost, and the maps with it
            10 => {
                self.w.list.edge(edges::LOST);
                self.w.list.recorded(-1);
                self.w.list.head.invalidate = 1;
                self.layers.values_mut().for_each(|l| _ = l.insert((-1, 0, 0, false)));
            }
            _ => {}
        }
    }

    /// The frame's bakes, and what the lit stage reads after them: whoever casts now, and nobody else.
    fn bakes(&mut self, n: i32) {
        self.shines();
        let out = self.any(30) == 0;
        let (at, reach): (Vec<_>, Vec<_>) = self.lights.values().copied().unzip();
        // All of them go out for a frame, now and then.
        let id: Vec<_> = self.lights.keys().copied().filter(|_| !out).collect();
        let carried: Vec<_> = self.lights.keys().map(|l| u8::from(self.carried.contains(l))).collect();
        (self.ask.light_at, self.ask.light_reach, self.ask.light_id) = (at.as_ptr(), reach.as_ptr(), id.as_ptr());
        self.ask.light_carried = carried.as_ptr();
        (self.ask.lights, self.ask.frame) = (id.len() as i32, self.w.pass.frame);
        // The sun sets now and then, and with the light everything is baked again (`CasterPass.OnPassSlot`).
        let sun = self.any(30) != 0;
        if sun && self.dark {
            self.w.list.head.invalidate = 1;
        }
        self.dark = !sun;
        let all = self.w.list.head.invalidate != 0;
        self.ask.flags = if all { self.ask.flags | asks::INVALIDATE } else { self.ask.flags & !asks::INVALIDATE };
        // The queue is full after a few views, now and then.
        let first = if self.any(12) == 0 { super::bakes::QUEUE as i32 - self.any(14) as i32 } else { 0 };
        let s = &mut self.w.list.bakes.shown;
        (s.queued, s.sun_ran, s.cubes_ran) = (first, 0, 0);
        if sun {
            self.w.list.bake_sun(&self.ask);
        }
        self.w.list.bake_cubes(&self.ask);
        self.w.list.passed(&self.ask, true);
        let s = *self.w.list.bakes.shown;
        if s.sun_ran | s.cubes_ran != 0 && (s.sun_ran == 0 || s.sun_whole != 0) && (s.cubes_ran == 0 || s.cubes_whole != 0) {
            if all {
                self.w.list.edge(edges::SPENT);
            }
            self.w.list.head.invalidate = 0;
        }
        self.w.list.recorded(self.ask.frame);

        let cleared = CLEARED.with(|c| core::mem::take(&mut *c.borrow_mut()));
        cleared.into_iter().for_each(|l| _ = self.layers.insert(l, Drawn::new()));
        let b = &self.w.list.bakes;
        for q in first as usize..s.queued as usize {
            let (to, v) = (b.target[q], b.seen[q]);
            let drawn = self.drawn(to.set, |x| match v.point != 0.0 {
                true => in_face(v.focus, v.reach, to.layer % 6, x),
                false => (x - v.focus[0]).abs() <= v.reach + 1.0,
            });
            self.layers.insert((to.map, to.layer), drawn);
            self.begins.insert((to.map, to.layer), v.begins());
        }
        // A map that had no room stands down for the frame. The next one has to know.
        if first != 0 {
            return;
        }
        if sun {
            for i in 0..s.cascades {
                let c = b.cascade[i as usize];
                let should = self.drawn(sets::ALL, |x| (x - c.centre[0]).abs() <= c.radius + 1.0);
                let has = self.both((maps::SUN, i), (b.lit.cascade_moving[i as usize] > 0.0).then_some((maps::SUN_MOVING, i)));
                let [has, should] = [has, should].map(|d| within(d, |x| (x - c.centre[0]).abs() <= c.radius - 1.0));
                assert_eq!(has, should, "frame {n}: cascade {i} at {}", c.centre[0]);
            }
        }
        // Those of an earlier frame are not read.
        for j in 0..if s.cubes_at == self.ask.frame { s.cubes } else { 0 } {
            let ([x, y, z, far], id, page) = (b.lit.cube[j as usize], b.lit.cube_id[j as usize], b.lit.cube_page[j as usize] as i32);
            // One that fades has what it had.
            if self.lights.contains_key(&id) {
                for f in 0..6 {
                    let should = self.drawn(sets::ALL, |at| in_face([x, y, z], far, f, at));
                    let has = self.both((maps::CUBES, 6 * j + f), (page > 0).then(|| (maps::CUBES_MOVING, 6 * (page - 1) + f)));
                    let [has, should] = [has, should].map(|d| within(d, |at| (at - x) * (at - x) + z * z <= (far - 1.0) * (far - 1.0)));
                    assert_eq!(has, should, "frame {n}: face {f} of cube {j}, light {id} at {x} to {far}, page {page}");
                    if page > 0 {
                        // It is read by what it was drawn with, and that is what is wanted of it now.
                        let (read, drawn) = (b.lit.cube_near[j as usize], self.begins[&(maps::CUBES_MOVING, 6 * (page - 1) + f)]);
                        let held = self.carried.contains(&id) || b.cube[j as usize].roams != 0;
                        let want = if held { self.ask.near } else { 0.3 };
                        assert!((drawn - read).abs() < 1e-3 && read == want, "frame {n}: face {f} of page {page}, {drawn} read as {read}, not {want}");
                    }
                }
            }
        }
    }

    fn both(&self, a: (u8, i32), b: Option<(u8, i32)>) -> Drawn {
        let of = |l: &(u8, i32)| self.layers.get(l).cloned().unwrap_or_default();
        of(&a).into_iter().chain(b.iter().flat_map(|b| of(b))).collect()
    }

    /// Whom a view of `set` draws of those that stand where it sees.
    fn drawn(&self, set: u8, sees: impl Fn(f32) -> bool) -> Drawn {
        let l = &self.w.list;
        let mut to = Drawn::new();
        for d in 0..l.head.staged as usize {
            let r = l.source[d];
            if r.index_count == 0 || set == sets::STILL && r.set_flag != 0 || set == sets::MOVING && r.set_flag == 0 {
                continue;
            }
            let row = l.rows[l.row_of[d] as usize];
            if sees(row.sphere[0]) {
                to.insert((row.slot, row.enroll, row.sphere[0] as i32, l.batches[r.batch as usize].stage == stages::MASK));
            }
        }
        to
    }

    /// Whoever came or went since the last frame is among those the views are told of.
    fn told(&self, n: i32, now: &BTreeMap<i32, Cast>) {
        let l = &self.w.list;
        if l.head.invalidate != 0 {
            return;
        }
        let ghosts: BTreeSet<i32> = l.ghosts[..l.head.ghosts as usize].iter().map(|g| g.cx as i32).collect();
        let events = self.w.who()[2].clone();
        for (slot, was) in &self.seen {
            if now.get(slot).is_none_or(|is| is.0 != was.0) {
                assert!(ghosts.contains(&was.1), "frame {n}: slot {slot} went from {} and nobody is told", was.1);
            }
        }
        for (slot, is) in now {
            if self.seen.get(slot).is_none_or(|was| was.0 != is.0) {
                assert!(events.contains(slot), "frame {n}: slot {slot} came and nobody is told; it is {is:?}, was {:?}, events {events:?}, ghosts {ghosts:?}, seat {:?}, {:?} {}", self.seen.get(slot), l.seats[*slot as usize], l.head.collected_at, self.w.pass.frame);
            }
        }
    }
}

/// Those of `all` whose middle is where the light reaches. One that leaves by a step is told of where it is, and may stay in a map
/// where the light ends.
fn within(all: Drawn, reaches: impl Fn(f32) -> bool) -> Drawn {
    all.into_iter().filter(|d| reaches(d.2 as f32)).collect()
}

/// Is a caster at `x` in face `f` of the cube of a light at `at`?
fn in_face(at: [f32; 3], far: f32, f: i32, x: f32) -> bool {
    crate::alloy::pass::lighting::caster_pass::caster_faces_of(at, far, x, 0.0, 0.0, 1.0) >> f & 1 != 0
}

/// Nobody casts who is gone, nobody who is there does not, and the views hear of both; in a long session nothing grows.
#[test]
fn a_long_session() {
    let (sessions, frames) = if cfg!(miri) { (1, 20) } else { (40, 4000) };
    for seed in 1..=sessions {
        let mut c = Churn::new(0x9E37_79B9_7F4A_7C15 ^ seed << 32);
        (0..frames).for_each(|n| c.frame(n));
        (0..N).for_each(|i| c.leaves(i));
        (0..4).for_each(|n| {
            c.w.pass.generation = c.generation;
            c.w.next(&[]);
            c.w.stage();
            assert!(c.does().is_empty(), "session {seed}, {n} frames after everybody left");
        });
        let l = &c.w.list;
        assert!(l.arrived.is_empty() && l.head.ghosts == 0 && l.head.moving == 0);
        let most = [l.before.capacity(), l.moved_before.capacity(), l.visits.capacity(), l.noted.capacity(), l.arrived.capacity()];
        assert!(most.iter().all(|n| *n <= 4 * N), "{most:?}");
    }
}
