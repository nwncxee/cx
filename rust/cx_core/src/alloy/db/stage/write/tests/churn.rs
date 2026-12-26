//! A long session of random changes, held after every pass to what each part has now: a word left behind by the last tenant of a
//! seat, by the frame before or by a change nobody marked would stay on the screen.

use super::super::fold::Seated;
use super::*;
use crate::alloy::scene::unseen_alpha;

const STEPS: usize = if cfg!(miri) { 150 } else { 1_000_000 };
/// Rows of the object table have so many generations: a session that used them up would end among the dead.
const DEATHS: usize = 4_000;

/// What C# has beside the columns, and what the GPU was sent.
struct Session {
    w: World,
    /// By slot: whose it is and what C# says of that one. The textures a record names, and what was sent of each table.
    facts: [u32; N],
    names: [u32; N],
    sent_names: [u32; N],
    sent: [Record; N],
    sent_bounds: [([f32; 4], [f32; 8], [f32; 4]); N],
    casts: [bool; N],
    /// When the slot was drawn or folded last, for which tenant and epoch, and its record's two places.
    last: [Option<Drawn>; N],
    deaths: usize,
    seed: u64,
    seen: [usize; SEEN],
}

#[derive(Clone, Copy)]
struct Drawn {
    of: (i32, i32),
    frame: i32,
    model: [f32; 16],
    prev: [f32; 16],
}

/// What a session has to have met to say anything.
#[derive(Clone, Copy, Debug)]
enum Met {
    Settled,
    Audited,
    Moved,
    HandedOn,
    Posed,
    Dead,
    Dimmed,
    Wet,
    Afloat,
    SecondPass,
    Folded,
}
const SEEN: usize = Met::Folded as usize + 1;

impl Session {
    fn new() -> Self {
        let mut w = world();
        w.rest.any_wet = 1;
        w.rest.any_bobs = 1;
        w.textures.fill(0);
        while w.parts.alloc() != 0 {}
        Self {
            w,
            facts: [0; N],
            names: [0; N],
            sent_names: [0; N],
            sent: [Record::default(); N],
            sent_bounds: [([0.0; 4], [0.0; 8], [0.0; 4]); N],
            casts: [false; N],
            last: [None; N],
            deaths: 0,
            seed: 0x9E37_79B9_7F4A_7C15,
            seen: [0; SEEN],
        }
    }

    fn roll(&mut self, n: usize) -> usize {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 7;
        self.seed ^= self.seed << 17;
        (self.seed >> 16) as usize % n
    }

    fn some(&mut self) -> f32 {
        [0.0, 0.25, 0.5, 1.0][self.roll(4)]
    }

    fn part(&self, slot: usize) -> usize {
        self.w.seats.tenant(slot).0 as usize
    }

    /// Something of a part, an object or a slot changes, and is marked as C# marks it.
    fn change(&mut self) {
        let slot = self.roll(N);
        let p = self.part(slot);
        let o = (self.w.part_obj[p] & INDEX_MASK) as usize;
        let v = self.some();
        let what = self.roll(22);
        let f = &mut self.w.full;
        match what {
            0..4 => {
                let by = [0.00002, 0.004, 0.5, 90.0][what];
                f.world[p][12] += if f.world[p][12] > 40.0 { -by } else { by };
            }
            4 => f.alpha[p] = v,
            5 => f.fade[p] = v,
            6 => f.self_illum[p][1] = v,
            7 => f.reveal[p] = v,
            8 => f.tint[o] = [v, 1.0, 0.5, 1.0 - v / 2.0],
            9 => f.emissive[o][2] = v,
            10 => f.enabled[p] ^= 1,
            11 => f.visible[o] ^= 1,
            12 => self.w.flags[o] ^= [TILE, STATIC, NO_SHADOW, FLAG_CREATURE][(v * 3.0) as usize],
            13 => self.w.root[o] = self.w.part_obj[1 + slot],
            // what no mark is made for
            14 => {
                self.w.unseen[o].amount = if v < 0.5 { 0.0 } else { v };
                self.w.unseen[o].on = u8::from(v == 1.0);
                return;
            }
            15 => return self.w.wet[o] = ((v * 4.0) as u32) << 6,
            16 => {
                (self.w.bobs[o], self.w.full.bob_up[o]) = (u8::from(v >= 0.5), v);
                return;
            }
            // an object is made with its detail models, or without
            17 => self.w.authored[o] = AtomicUsize::new(usize::from(v == 1.0)),
            18 => return self.w.rest.levels.eye[0] = v * 40.0,
            19 => return self.hand_on(slot),
            20 => {
                // a pose starts, stops, or goes from one palette to the other: the pass that solves it says so
                self.w.bone[slot] = [-1, 0, 64][(v * 3.0) as usize % 3];
                return;
            }
            _ => return self.rarely(slot),
        }
        if (8..10).contains(&what) || (11..14).contains(&what) || what == 17 {
            self.w.objects.mark(o, 1, |_| false);
        } else {
            self.w.parts.mark(p, 1, |_| false);
        }
    }

    fn rarely(&mut self, slot: usize) {
        let p = self.part(slot);
        match self.roll(8) {
            0 => {
                // every record is asked again
                self.w.rest.epoch += 1;
            }
            1 | 2 => {
                // a texture came: each slot is asked its own by C#
                self.w.rest.serial += 1;
                self.names[slot] += 0x100;
            }
            3 => self.w.rest.level_epoch += 1,
            4 => self.w.rest.lighting ^= 1,
            5 | 6 => {
                let row = (self.w.part_obj[p] & INDEX_MASK) as usize;
                // the object dies, and another has its row at once or later
                let id = self.w.part_obj[p];
                if self.w.objects.valid(id) {
                    if self.deaths < DEATHS {
                        self.deaths += 1;
                        assert!(self.w.objects.free(id, |_| false));
                    }
                } else {
                    let new = self.w.objects.alloc();
                    self.w.part_obj.iter_mut().filter(|of| **of & INDEX_MASK == new & INDEX_MASK).for_each(|of| *of = new);
                }
                // who rides it rides another now, or nobody
                for o in 1..8 {
                    if o == row || self.w.root[o] & INDEX_MASK == row as u32 {
                        self.w.objects.mark(o, 1, |_| false);
                    }
                }
            }
            _ => self.w.full.poses[0][self.w.bone[slot].max(0) as usize / 64][7] += 1,
        }
    }

    /// The slot goes to a part that has none, in a frame of the last one's or not.
    fn hand_on(&mut self, slot: usize) {
        let taken: Vec<usize> = (0..N).map(|i| self.part(i)).collect();
        let free: Vec<usize> = (1..8).filter(|p| !taken.contains(p)).collect();
        let to = free[self.roll(free.len())];
        let (o, n) = (self.roll(N) + 1, self.roll(5) as i32);
        self.w.part_obj[to] = self.w.part_obj[o];
        self.w.seats.name(slot, to as i32, 1);
        let g = gate(&self.w, slot);
        g.enroll.store(g.enroll.load(Relaxed) + 1, Relaxed);
        g.tex_stale.store(1, Relaxed);
        let f = &mut self.w.full;
        (f.feat[slot], f.slots[slot], f.tid[slot]) = ([(n & 1) as f32, -1.0, n as f32, 0.0], 1 << n, 70 + n);
        (f.cls[slot], f.wash[slot], f.decal[slot], f.radius[slot]) = ((n % 3) as u8, (n & 1) as u8, u8::from(n == 4), n as f32);
        self.w.params[slot].roughness = n as f32;
        self.w.params[slot].slot_flags = n << 9;
        self.w.lit[slot] = u8::from(n != 3);
        (self.w.bone[slot], self.w.textures[slot]) = (-1, 0);
        self.facts[slot] = [0, facts::BARE, facts::GROUND, facts::DEFORMS, facts::JOINS][n as usize];
        self.w.parts.mark(to, 1, |_| false);
        self.met(Met::HandedOn);
    }

    fn met(&mut self, what: Met) {
        self.seen[what as usize] += 1;
    }

    /// One pass over some of the slots in some order, in one to three shares, taken in some order.
    fn pass(&mut self, settled: Stage, again: bool) -> Stage {
        if again {
            self.met(Met::SecondPass);
        } else {
            self.w.rest.frame += 1;
            let [now, before] = &mut self.w.full.poses;
            before.clone_from(now);
            self.fold();
        }
        let mut slots: Vec<i32> = (0..N as i32).collect();
        (0..N).for_each(|k| slots.swap(k, k + (self.seed as usize >> k) % (N - k)));
        slots.truncate(N - self.roll(3) / 2);
        for (k, &i) in slots.iter().enumerate() {
            let p = self.part(i as usize);
            let o = (self.w.part_obj[p] & INDEX_MASK) as usize;
            let faded = self.w.full.alpha[p] * self.w.full.fade[p] * self.opacity(o, self.w.lit[i as usize] != 0) < 1.0;
            let cls = self.w.full.cls[i as usize];
            self.w.cls[k] = if faded && cls < 2 { 2 } else { cls };
            self.w.dissolves[k] = u8::from(self.w.full.reveal[p] == 0.25);
        }
        self.w.slot = slots;
        self.w.verdict.fill(9);
        // the tables may have been written since: whoever reads them takes them anew
        let mut stage = Stage { settled: settled.settled, ..self.w.over() };
        let (part_clock, object_clock) = (self.w.parts.head().mark, self.w.objects.head().mark);
        let p = Pass { part_clock, object_clock, ..self.w.pass() };
        // SAFETY: the columns of this world, which are not taken anew in this pass.
        let columns = unsafe { *p.columns };
        let p = Pass { columns: &raw const columns, ..p };
        let shares = self.roll(3) as i32 + 1;
        let first = self.roll(3) as i32;
        let mut sent = Vec::new();
        for w in (0..shares).map(|w| (w + first) % shares) {
            self.w.lend(&mut stage);
            // SAFETY: a pass of this world, a share at a time.
            let share = unsafe { stage.share(&p, w, shares) };
            self.seen[Met::Settled as usize] += share.settled as usize;
            let from = share.from as usize;
            let mut n = 0;
            for k in from..from + share.left as usize {
                // SAFETY: a rank of the share, and the list it left.
                let one = unsafe { p.left.add(k).read() };
                let Some(todo) = self.resolve(&p, one >> 1, one & 1 != 0) else { continue };
                // SAFETY: room for each rank of the share.
                unsafe { p.todo.add(from + n).write(todo) };
                n += 1;
            }
            self.w.lend(&mut stage);
            // SAFETY: what was just named, of this share.
            let did = unsafe { stage.write(&p, from as i32, n as i32) };
            assert_eq!(did.misses, 0, "a settled part changed and nobody said so, frame {}", p.frame);
            // SAFETY: a share's piece of each list, as long as it says.
            let list = |of: *const i32, n: i32| unsafe { core::slice::from_raw_parts(of.add(2 * from), n as usize) }.to_vec();
            sent.push((list(p.dirty, did.dirty), list(p.touched, did.touched), list(p.bounds, did.bounds)));
        }
        for (dirty, touched, bounds) in sent {
            self.take(&dirty, &touched, &bounds);
        }
        self.holds(&mut stage, &p);
        stage
    }

    /// The fold stages who it likes ahead of the first pass, in a run or two: what it wrote is sent, and who casts does so at once.
    fn fold(&mut self) {
        for _ in 0..self.roll(3) {
            let mut seats = Vec::new();
            for slot in 0..N {
                // one whose pose began or ended is left to the stage, which alone measures it anew
                let same_pose = self.w.record[slot].feat[1] == self.w.bone[slot] as f32;
                if self.roll(2) == 0 && same_pose && self.w.objects.valid(self.w.part_obj[self.part(slot)]) {
                    let f = &self.w.full;
                    seats.push(Seated { slot: slot as i32, facts: self.facts[slot], feat: f.feat[slot][0] as i32, slack: 0.0, maps: f.slots[slot] });
                }
            }
            let p = self.w.pass();
            let stage = self.w.over();
            // SAFETY: the columns of this world, with two entries for each slot on every list.
            let did = unsafe { stage.fold(&p, seats.as_ptr(), seats.len()) };
            // SAFETY: a list as long as it says.
            let list = |of: *const i32, n: i32| unsafe { core::slice::from_raw_parts(of, n as usize) }.to_vec();
            let (dirty, touched, bounds) = (list(p.dirty, did.dirty), list(p.touched, did.touched), list(p.bounds, did.bounds));
            self.take(&dirty, &touched, &bounds);
            for one in seats {
                let i = one.slot as usize;
                let (part, why) = (self.part(i), (i, self.w.rest.frame));
                let o = (self.w.part_obj[part] & INDEX_MASK) as usize;
                assert_eq!(self.sent[i], self.w.record[i], "{why:?}: the fold wrote it and did not send it");
                assert_eq!(self.sent_bounds[i], self.bounds(i), "{why:?}: its bounds changed and were not sent");
                assert_eq!((self.w.full.cast_ok[i] != 0, self.casts[i]), (self.casts_now(i, part, o), self.w.full.cast_ok[i] != 0), "{why:?}");
                let r = self.w.record[i];
                self.past(&p, i, &r, false);
                self.met(Met::Folded);
            }
        }
    }

    /// What C# does for a part a share left, on the way to the full stage.
    fn resolve(&mut self, p: &Pass, rank: i32, settled: bool) -> Option<Todo> {
        let slot = self.w.slot[rank as usize] as usize;
        if self.w.lit[slot] != 0 && p.lighting == 0 {
            return None;
        }
        let mut todo = Todo { rank, facts: self.facts[slot], feat: self.w.full.feat[slot][0] as i32, ..Todo::default() };
        if settled {
            todo.facts |= facts::SETTLED;
            self.met(Met::Audited);
        }
        // SAFETY: C#'s own column of the slot, between two calls.
        let stamp = unsafe { &mut *p.textures.cast_mut().add(slot) };
        if *stamp != p.texture_serial {
            *stamp = p.texture_serial;
            let name = self.names[slot] & !0xFF | self.part(slot) as u32;
            if self.names[slot] != name || self.sent_names[slot] != name {
                self.names[slot] = name;
                todo.facts |= facts::RENAMED;
            }
        }
        if !self.w.objects.valid(self.w.part_obj[self.part(slot)]) {
            self.met(Met::Dead);
            todo.facts |= facts::NOT_DRAWN;
            return (todo.facts & facts::RENAMED != 0).then_some(todo);
        }
        Some(todo)
    }

    /// The game thread's part: what is on the lists is sent, and who casts is noted.
    fn take(&mut self, dirty: &[i32], touched: &[i32], bounds: &[i32]) {
        for &i in dirty {
            let i = i as usize;
            (self.sent[i], self.sent_names[i]) = (self.w.record[i], self.names[i]);
        }
        for &i in bounds {
            self.sent_bounds[i as usize] = self.bounds(i as usize);
        }
        for &t in touched {
            if t & touch::FLIPPED != 0 {
                self.casts[(t >> touch::SHIFT) as usize] = t & touch::CASTS != 0;
            }
        }
    }

    fn bounds(&self, i: usize) -> ([f32; 4], [f32; 8], [f32; 4]) {
        (self.w.sphere[i], self.w.full.cull_box[i], self.w.full.cast_sphere[i])
    }

    /// Every slot of the pass draws what its part is now.
    fn holds(&mut self, stage: &mut Stage, p: &Pass) {
        for rank in 0..self.w.slot.len() {
            let i = self.w.slot[rank] as usize;
            let part = self.part(i);
            let o = (self.w.part_obj[part] & INDEX_MASK) as usize;
            let alive = self.w.objects.valid(self.w.part_obj[part]);
            let drawn = alive && (self.w.lit[i] == 0 || p.lighting != 0);
            assert_eq!(self.w.verdict[rank] == STAGED, drawn, "slot {i} in frame {}", p.frame);
            if !drawn {
                continue;
            }
            let why = (i, part, p.frame);
            let r = self.w.record[i];
            assert_eq!((self.sent[i], self.sent_names[i]), (r, self.names[i]), "{why:?}: it changed and was not sent");
            assert_eq!(self.names[i] as usize & 0xFF, part, "{why:?}: another's textures");
            assert_eq!(self.sent_bounds[i], self.bounds(i), "{why:?}: its bounds changed and were not sent");
            self.words(p, rank, i, part, o, &r);
            self.past(p, i, &r, true);
            assert_eq!((self.w.full.cast_ok[i] != 0, self.casts[i]), (self.casts_now(i, part, o), self.w.full.cast_ok[i] != 0), "{why:?}");

            // the row of who settled is the one a full stage gives
            let facts = self.facts[i];
            let at = At { rank, slot: i, part, recipe: 1, object: o, lit: self.w.lit[i] != 0, posed: self.w.bone[i] >= 0 };
            self.w.lend(stage);
            // SAFETY: a part of this pass, and nobody writes.
            let row = unsafe { stage.row(p, &*p.columns, at, &Todo { facts, ..Todo::default() }, self.w.cls[rank], self.w.dissolves[rank] != 0) };
            assert_eq!(self.w.row[rank], row, "{why:?}");
            for (is, what) in [(row.moved != 0, Met::Moved), (row.posed != 0, Met::Posed), (self.dim(o) > 0.0, Met::Dimmed)] {
                if is {
                    self.met(what);
                }
            }
        }
    }

    fn root(&self, o: usize) -> usize {
        let id = self.w.root[o];
        if self.w.objects.valid(id) { (id & INDEX_MASK) as usize } else { o }
    }

    fn dim(&self, o: usize) -> f32 {
        self.w.unseen[self.root(o)].amount
    }

    fn opacity(&self, o: usize, lit: bool) -> f32 {
        let (tint, d) = (self.w.full.tint[o][3], self.w.unseen[self.root(o)]);
        if d.amount > 0.0 { unseen_alpha(d.amount, d.on != 0, tint, lit, 0.5, false) } else { tint }
    }

    fn words(&mut self, p: &Pass, rank: usize, i: usize, part: usize, o: usize, r: &Record) {
        let why = (i, part, p.frame);
        let root = self.root(o);
        let (f, m, lit) = (&self.w.full, &self.w.params[i], self.w.lit[i] != 0);
        let mut world = f.world[part];
        world[14] += if self.w.bobs[root] != 0 { f.bob_up[root] } else { 0.0 };
        let far = r.model.iter().zip(world).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
        assert!(far <= 1.01e-4, "{why:?}: it is drawn {far} off its place");
        assert_eq!(r.alpha, f.alpha[part] * f.fade[part] * self.opacity(o, lit), "{why:?}");
        assert_eq!(r.dissolve, f32::from(self.w.dissolves[rank]), "{why:?}");
        let bone = self.w.bone[i];
        assert_eq!(r.feat, [f.feat[i][0], bone as f32, f.feat[i][2], 2.0], "{why:?}: another's bones");
        assert_eq!((r.cos, r.sin, r.ext[2][3]), (0.5, 0.25, 1.0 - f.reveal[part]), "{why:?}");
        let reach = if bone >= 0 || f.radius[i] <= 0.0 || self.facts[i] & facts::DEFORMS != 0 { NEVER_CULL } else { f.radius[i] };
        assert_eq!(self.w.sphere[i][3], reach, "{why:?}");
        if lit {
            let tint = f.tint[o];
            let ambient = core::array::from_fn(|k| if k < 3 { LIT[k] * tint[k] } else { m.displacement[0] });
            let diffuse = core::array::from_fn(|k| if k < 3 { 2.0 * LIT[k] * tint[k] } else { m.displacement[1] });
            assert_eq!((r.ambient, r.diffuse, r.pbr), (ambient, diffuse, [m.specularity, m.roughness, m.metallicness]), "{why:?}");
            let glow: [f32; 3] = core::array::from_fn(|k| f.self_illum[part][k] + f.emissive[o][k]);
            assert_eq!(r.emissive[..3], glow, "{why:?}");
            let bare = self.facts[i] & facts::BARE != 0 && self.w.cls[rank] == BLENDED;
            let dim = unseen_slot_mask(self.dim(o), 255, 13);
            assert_eq!(r.slots as i32, (f.slots[i] | m.slot_flags | dim | if bare { NO_SHADOW_BIT } else { 0 }) & SLOT_BITS, "{why:?}");
            assert_eq!(r.ext[2][1], if self.w.wet[root] == 0 { 5.0 } else { (5 | self.w.wet[root]) as f32 }, "{why:?}: another's water");
        }
        let (wet, afloat) = (lit && self.w.wet[root] != 0, self.w.bobs[root] != 0);
        self.seen[Met::Wet as usize] += usize::from(wet);
        self.seen[Met::Afloat as usize] += usize::from(afloat);
    }

    /// Where a part was is where it was drawn last, if it was in the frame before and is the same; a newcomer was where it is.
    /// So was who jumped, for the stage; the fold takes a jump for a step.
    fn past(&mut self, p: &Pass, i: usize, r: &Record, knows_jumps: bool) {
        let of = (gate(&self.w, i).enroll.load(Relaxed), p.epoch);
        let want = match self.last[i] {
            Some(had) if had.of == of => {
                let jumped = knows_jumps && (12..15).map(|k| r.model[k] - had.model[k]).map(|d| d * d).sum::<f32>() > 2500.0;
                match (jumped, had.frame == p.frame) {
                    (true, _) => r.model,
                    (false, true) => had.prev,
                    (false, false) => had.model,
                }
            }
            _ => r.model,
        };
        // A record asked anew over less than a step keeps its place and takes the new one for its past, until the next frame.
        let off = r.prev.iter().zip(want).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
        assert!(off <= 1.01e-4, "slot {i} in frame {}: it was {off} from there before", p.frame);
        self.last[i] = Some(Drawn { of, frame: p.frame, model: r.model, prev: r.prev });
    }

    /// Whether the part casts, asked of what it is.
    fn casts_now(&self, i: usize, part: usize, o: usize) -> bool {
        let f = &self.w.full;
        let there = f.visible[o] != 0 && f.enabled[part] != 0 && self.w.flags[o] & NO_SHADOW == 0;
        let alpha = f.alpha[part] * self.opacity(o, self.w.lit[i] != 0);
        let looks = f.cls[i] < BLENDED || self.w.bone[i] < 0;
        there && looks && f.decal[i] == 0 && f.fade[part] == 1.0 && alpha > 0.0
    }
}

#[test]
fn a_long_session_draws_what_is_there() {
    let mut s = Session::new();
    let mut stage = stage_of(&s.w);
    // SAFETY: slots of the stage: nobody settled yet.
    (0..N).for_each(|i| unsafe { (*stage.settled().add(i)).valid = 0 });
    let mut step = 0;
    while step < STEPS {
        for _ in 0..s.roll(7) {
            s.change();
            step += 1;
        }
        let again = s.roll(8) == 0;
        stage = s.pass(stage, again);
    }
    assert!(cfg!(miri) || s.seen.iter().all(|&n| n > 100), "{:?}", s.seen);
}
