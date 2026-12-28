//! A long session of casters that come, go, are handed on, move and change, against who should cast.

extern crate std;

use alloc::collections::{BTreeMap, BTreeSet};
use core::cell::RefCell;

use super::staging::stages;
use super::tests::{N, World, mesh};
use super::*;
use super::bakes::{Ask, asks, edges, maps, sets};
use crate::alloy::db::arena::layout::Fmt;
use crate::alloy::db::stage::write::caster_fades;
use crate::alloy::pass::lighting::caster_pass::caster_in_fit;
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

/// A caster as a layer of a map has it: slot and tenancy, where it stood and how large it is, the first index and the number of them,
/// and what cut it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Shadow {
    slot: i32,
    enroll: i32,
    /// In centimetres.
    at: i32,
    radius: i32,
    mesh: (u32, u32),
    /// The texture, the holes it is known to have, and the share of 60 it is there; of one that casts whole there is none.
    cut: Option<(i32, u8, u8)>,
    /// So small that it bakes nothing by moving, and among those that move.
    slight: bool,
}

type Drawn = BTreeSet<Shadow>;

/// Who is in a layer, and whether all are that it saw.
#[derive(Clone, Default)]
struct Layer {
    drawn: Drawn,
    all: bool,
}

/// What one slot casts: its tenancy, its sphere's place, its mesh, and its texture when its batch cuts.
type Cast = (i32, i32, (u32, u32), Option<i32>);

/// A map as it is read: of the sun or of the light with that number, and which cascade or face.
type Map = (bool, isize, i32);

/// A map that shows what is no more, and for how many frames it may.
struct Wrong {
    of: Map,
    waits: i32,
    over: Vec<Shadow>,
    lacks: Vec<Shadow>,
}

/// A caster that does not fade.
const WHOLE: u8 = 60;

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
    layers: BTreeMap<(u8, i32), Layer>,
    /// How far from its light a layer began when it was drawn last.
    begins: BTreeMap<(u8, i32), f32>,
    dark: bool,
    /// By slot, of 60: how much of it is there, and how much there is to be.
    alpha: [u8; N],
    fades_to: [u8; N],
    /// Frames in a row that a cascade, and a face of a light, showed what is no more.
    late: BTreeMap<Map, i32>,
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
        // Whose maps wait for their turn, how many pages there are, and how long one that stopped is held to move.
        let of = |k: u64, n: u64| (seed >> 32 >> k) % n;
        (ask.sun_full, ask.cascades, ask.full) = ([2, 0, 1][of(0, 3) as usize], 2 + of(1, 3) as i32, [64, 0][of(2, 2) as usize]);
        (ask.pages, ask.hold) = ([2, 1, 4][of(3, 3) as usize], [2, 30][of(4, 2) as usize]);
        w.pass.hold = ask.hold;
        Self {
            w, seed, touched: Vec::new(), generation: 1, seen: BTreeMap::new(), ask, lights: BTreeMap::new(), carried: BTreeSet::new(),
            layers: BTreeMap::new(), begins: BTreeMap::new(), dark: false, alpha: [WHOLE; N], fades_to: [WHOLE; N], late: BTreeMap::new(),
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
        let (at, look) = (self.any(200) as f32, self.any(4) as u8);
        self.w.sphere[i] = [at, 0.0, 0.0, [0.25, 1.0, 1.0, 2.0, 5.0, 9.5][self.any(6) as usize]];
        self.w.flags[1 + i] = if self.any(5) == 0 { FLAG_CREATURE } else { 0 };
        self.shaped(i, if look == 3 { Fmt::Skinned } else { Fmt::Static });
        self.w.cls[i] = if look == 1 { CUTOUT } else { OPAQUE };
        self.wears(i, look);
        (self.alpha[i], self.fades_to[i], self.w.faded[i]) = (WHOLE, WHOLE, 0);
        self.turn(i, true);
    }

    /// One of three meshes, two of which have as many indices.
    fn shaped(&mut self, i: usize, fmt: Fmt) {
        let id = 1 + (i + N * self.any(3) as usize) as i32;
        mesh(&self.w.meshes, id, [3 + id / N as i32 / 2, 0, 0], fmt);
        self.w.draws(i, id);
    }

    /// The next of its textures. What is known of one that is worn changes only when it arrives.
    fn wears(&mut self, i: usize, look: u8) {
        let at = 1 + (self.w.wears(i).max(1) - 1 + N) / N % 16 * N + i;
        self.w.texture(i, at, [COV_OPAQUE, COV_CUTOUT, COV_UNKNOWN, COV_CUTOUT][look as usize], 200, 0);
    }

    /// Whoever writes a slot's columns anew says so, or has the list made anew.
    fn told_of(&mut self, i: usize) {
        match self.any(4) {
            0 => self.w.pass.epoch += 1,
            1 => self.w.list.drop_list(),
            _ => self.touched.push(i as i32),
        }
        self.generation += 1;
    }

    /// Slot `i`'s record is built in frame `turn`.
    fn written(&mut self, i: usize, turn: i32) {
        self.w.moves_at(i, turn);
        self.touched.push(i as i32);
    }

    /// Those that fade do so by a step, which the stage writes.
    fn fades(&mut self, turn: i32) {
        for i in 0..N {
            let (was, to) = (self.alpha[i], self.fades_to[i]);
            if was == to || self.w.held[i] == 0 {
                continue;
            }
            let now = if was < to { was + 1 } else { was - 1 };
            self.alpha[i] = now;
            let part = |a: u8| f32::from(a) / f32::from(WHOLE);
            if caster_fades(false, 1.0, part(was), part(now)) {
                self.written(i, turn);
            }
            self.touched.push(i as i32);
            if (was < WHOLE) != (now < WHOLE) {
                self.w.faded[i] = (now < WHOLE).into();
                self.generation += 1;
            }
        }
    }

    /// One thing that happens, ahead of the shadow slot or behind it.
    fn happens(&mut self, turn: i32) {
        let i = self.any(N as u64) as usize;
        match self.any(24) {
            0 | 1 => self.leaves(i),
            2..=4 => self.sits(i),
            5 | 6 if self.w.held[i] != 0 => self.turn(i, false),
            7 | 8 if self.w.held[i] != 0 => self.turn(i, true),
            9 | 10 => {
                self.w.sphere[i][0] = self.any(200) as f32;
                self.written(i, turn);
            }
            // it walks, by less than it is wide
            11 | 12 => {
                let step = [-3.0, -1.0, -0.25, 0.25, 1.0, 3.0][self.any(6) as usize];
                self.w.sphere[i][0] += step;
                self.written(i, turn);
            }
            13 => {
                // the holes of its texture arrive
                let at = self.w.wears(i);
                let coverage = if self.any(2) == 0 { COV_OPAQUE } else { COV_CUTOUT };
                let id = self.w.texture(i, at, coverage, 200, 0);
                self.w.list.arrived(id);
            }
            14 | 15 if self.w.held[i] != 0 => {
                self.shaped(i, Fmt::Static);
                self.told_of(i);
            }
            16 | 17 if self.w.held[i] != 0 => {
                let look = self.any(4) as u8;
                self.w.cls[i] = if look == 1 { CUTOUT } else { OPAQUE };
                self.wears(i, look);
                self.told_of(i);
            }
            18 | 19 => self.fades_to[i] = [0, 20, 30, 55, WHOLE, WHOLE][self.any(6) as usize].max(1),
            // a worker that hung is still writing
            20 => self.touched.extend([-1, i32::MAX, N as i32]),
            _ => {}
        }
    }

    /// Who should cast, by the world alone.
    fn should(&self) -> BTreeMap<i32, Cast> {
        let w = &self.w;
        let on = (0..N).filter(|i| w.held[*i] != 0 && w.casts[*i] != 0);
        on.map(|i| {
            // SAFETY: a slot of the world, and a row that was made.
            let (enroll, seen) = unsafe { ((*w.seats.view().gate.add(i)).enroll.load(Relaxed), w.meshes.row_made(w.drawn_by(i)).read().unwrap()) };
            let cut = w.textures.coverage[w.wears(i)].get() != COV_OPAQUE || self.alpha[i] < WHOLE;
            let mesh = (seen.first[0] as u32, seen.count[0] as u32);
            (i as i32, (enroll, (w.sphere[i][0] * 100.0) as i32, mesh, cut.then(|| 1 << 20 | w.wears(i) as i32)))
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
                let cut = (b.stage == stages::MASK).then_some(row.texture);
                let cast = (row.enroll, (row.sphere[0] * 100.0) as i32, (r.first_index, r.index_count), cut);
                assert!(all.insert(r.slot as i32, cast).is_none(), "slot {} is drawn twice", r.slot);
                assert_eq!((row.staged as usize, row.off, row.slot), (d, 0, r.slot as i32));
            }
            assert_eq!(moving, b.moving);
        }
        all
    }

    fn frame(&mut self, n: i32) {
        self.fades(self.w.pass.turn + 1);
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
            4 => self.w.pass.epoch += 1,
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
            14 => {
                // it is baked all the time, or no longer
                let c = &mut self.w.list.bakes.cascade[self.seed as usize % 4];
                c.combined ^= 1;
            }
            10 => {
                self.w.list.edge(edges::LOST);
                self.w.list.recorded(-1);
                self.w.list.head.invalidate = 1;
                let nobody = Shadow { slot: -1, enroll: 0, at: 0, radius: 0, mesh: (0, 0), cut: None, slight: false };
                self.layers.values_mut().for_each(|l| _ = l.drawn.insert(nobody));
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
        cleared.into_iter().for_each(|l| _ = self.layers.insert(l, Layer::default()));
        let b = &self.w.list.bakes;
        for q in first as usize..s.queued as usize {
            let (to, v) = (b.target[q], b.seen[q]);
            let drawn = self.drawn(to.set, |s| match v.point != 0.0 {
                true => in_face(v.focus, v.reach, to.layer % 6, s),
                false => in_cascade(v.focus, v.reach, v.along, s),
            });
            self.layers.insert((to.map, to.layer), Layer { drawn, all: to.set == sets::ALL });
            self.begins.insert((to.map, to.layer), v.begins());
        }
        let mut wrong = Vec::new();
        // A map that had no room stands down for the frame. The next one has to know.
        if first != 0 {
            self.late.clear();
            return;
        }
        if sun {
            for i in 0..s.cascades {
                let c = b.cascade[i as usize];
                let has = [Some((maps::SUN, i)), (b.lit.cascade_moving[i as usize] > 0.0).then_some((maps::SUN_MOVING, i))];
                // The outer ones wait for a frame.
                let waits = i32::from(i >= self.ask.sun_full);
                let along = c.radius + self.ask.sun_reach;
                wrong.extend(self.stale((true, 0, i), has, waits, |s| in_cascade(c.centre, c.radius, along, s)));
            }
        }
        // Those of an earlier frame are not read.
        for j in 0..if s.cubes_at == self.ask.frame { s.cubes } else { 0 } {
            let ([x, y, z, far], id, page) = (b.lit.cube[j as usize], b.lit.cube_id[j as usize], b.lit.cube_page[j as usize] as i32);
            // One that fades has what it had.
            if self.lights.contains_key(&id) {
                for f in 0..6 {
                    let has = [Some((maps::CUBES, 6 * j + f)), (page > 0).then(|| (maps::CUBES_MOVING, 6 * (page - 1) + f))];
                    // A page is baked in one of two frames, and may then find no room for four.
                    let waits = if self.ask.full > 0 { 0 } else { 5 };
                    wrong.extend(self.stale((false, id, f), has, waits, |s| in_face([x, y, z], far, f, s)));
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
        let mut late = BTreeMap::new();
        for w in wrong {
            let since = self.late.get(&w.of).map_or(1, |n| n + 1);
            assert!(since <= w.waits, "frame {n}: {:?} has had {:?} too much and lacked {:?}, for {since}", w.of, w.over, w.lacks);
            late.insert(w.of, since);
        }
        self.late = late;
    }

    /// What the maps `has` show of `of` that is not so now, when there is any of it.
    fn stale(&self, of: Map, has: [Option<(u8, i32)>; 2], waits: i32, sees: impl Fn([f32; 4]) -> bool) -> Option<Wrong> {
        let layers = || has.iter().flatten().filter_map(|l| self.layers.get(l).map(|d| (l.0, d)));
        let whole = layers().any(|(_, l)| l.all);
        // One that is slight and moves may stay where it began to in the maps of what moves, but in no other.
        let moving = |map: u8| map == maps::SUN_MOVING || map == maps::CUBES_MOVING;
        let shown = |map: u8, d: &Shadow| whole || !(moving(map) && d.slight);
        let plain = |d: Shadow| Shadow { slight: false, ..d };
        let has: Drawn = layers().flat_map(|(m, l)| l.drawn.iter().filter(move |d| shown(m, d)).copied()).map(plain).collect();
        let should: Drawn = self.drawn(sets::ALL, sees).into_iter().filter(|d| whole || !d.slight).map(plain).collect();
        let but = |a: &Drawn, b: &Drawn| a.difference(b).copied().collect::<Vec<_>>();
        (has != should).then(|| Wrong { of, waits, over: but(&has, &should), lacks: but(&should, &has) })
    }

    /// Whom a view of `set` draws of those that stand where it sees.
    fn drawn(&self, set: u8, sees: impl Fn([f32; 4]) -> bool) -> Drawn {
        let l = &self.w.list;
        let mut to = Drawn::new();
        for d in 0..l.head.staged as usize {
            let r = l.source[d];
            if r.index_count == 0 || set == sets::STILL && r.set_flag != 0 || set == sets::MOVING && r.set_flag == 0 {
                continue;
            }
            let row = l.rows[l.row_of[d] as usize];
            if sees(row.sphere) {
                let cuts = l.batches[r.batch as usize].stage == stages::MASK;
                let i = row.slot as usize;
                to.insert(Shadow {
                    slot: row.slot,
                    enroll: row.enroll,
                    at: (row.sphere[0] * 100.0) as i32,
                    radius: (row.sphere[3] * 100.0) as i32,
                    mesh: (r.first_index, r.index_count),
                    cut: cuts.then(|| (row.texture, self.w.textures.coverage[self.w.wears(i)].get(), self.alpha[i])),
                    slight: r.set_flag != 0 && row.creature == 0 && row.sphere[3] < self.w.pass.least,
                });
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
                assert!(ghosts.contains(&(was.1 / 100)), "frame {n}: slot {slot} went from {} and nobody is told", was.1);
            }
        }
        for (slot, is) in now {
            if self.seen.get(slot).is_none_or(|was| was.0 != is.0) {
                assert!(events.contains(slot), "frame {n}: slot {slot} came and nobody is told; it is {is:?}, was {:?}, events {events:?}, ghosts {ghosts:?}, seat {:?}, {:?} {}", self.seen.get(slot), l.seats[*slot as usize], l.head.collected_at, self.w.pass.frame);
            }
        }
    }
}

/// Is the ball in face `f` of the cube of a light at `at`?
fn in_face(at: [f32; 3], far: f32, f: i32, [x, y, z, r]: [f32; 4]) -> bool {
    caster_faces_of(at, far, x, y, z, r) >> f & 1 != 0
}

/// Is the ball in the cylinder of a cascade, whose sun shines straight down?
fn in_cascade(at: [f32; 3], radius: f32, along: f32, [x, y, z, r]: [f32; 4]) -> bool {
    caster_in_fit(x - at[0], y - at[1], z - at[2], r, [0.0, 0.0, -1.0], radius, along)
}

/// Nobody casts who is gone, nobody who is there does not, and the maps show both; in a long session nothing grows.
fn sessions(seeds: core::ops::Range<u64>, frames: i32) {
    for seed in seeds {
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
        let most = [
            l.before.capacity(), l.moved_before.capacity(), l.visits.capacity(), l.noted.capacity(), l.arrived.capacity(), l.trail.capacity(),
            l.alone.capacity(),
        ];
        assert!(most.iter().all(|n| *n <= 4 * N), "{most:?}");
    }
}

/// Four at a time, so that they run beside each other.
macro_rules! sessions {
    ($($name:ident $at:literal)*) => {
        $(#[test]
        fn $name() {
            if cfg!(miri) { sessions($at..$at + 1, 8) } else { sessions($at..$at + 10, 4000) }
        })*
    };
}
sessions!(a_long_session 1 a_second_one 11 a_third 21 a_fourth 31);
