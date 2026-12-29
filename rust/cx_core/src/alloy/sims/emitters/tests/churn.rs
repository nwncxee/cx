//! Emitters come, go, rest, are handed on, burst, throw and are forgotten for many frames, against a model that knows whose each
//! particle is and when it has to die, what texture somebody holds, and which thrown object is still in the air.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::vec::Vec;

use super::super::step::EPSILON;
use super::super::vec3::{V3, ZERO, len, sub};
use super::{STILL, Std, frame, sim_of};
use crate::alloy::core::world_impulses::WorldImpulsesCore;
use crate::alloy::sims::emitter_pool::STALE_FRAMES;
use crate::alloy::sims::emitters::{Ask, CHUNK_BORN, Frame, Sim, flag, halt, mode};

const PARTS: usize = if cfg!(miri) { 12 } else { 40 };
/// Fewer than there are parts, so that the table is full now and then.
const SLOTS: usize = if cfg!(miri) { 8 } else { 24 };

pub struct Dice(u32);
impl Dice {
    pub fn new(seed: u32) -> Self {
        Self(seed)
    }
    fn next(&mut self) -> u32 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        self.0 >> 8
    }
    pub fn of(&mut self, n: u32) -> u32 {
        self.next() % n
    }
    pub fn one_in(&mut self, n: u32) -> bool {
        self.of(n) == 0
    }
    pub fn pick<T: Copy>(&mut self, of: &[T]) -> T {
        of[self.of(of.len() as u32) as usize]
    }
}

/// A particle: how old it is, how far up it has to be, and whether it lies.
#[derive(Clone, Copy, Debug, Default)]
struct Mote {
    age: f32,
    way: f32,
    lies: bool,
}

/// What the model knows of a tenant's particles.
#[derive(Clone, Debug, Default)]
struct Kin {
    /// The generation of the part they were born to.
    gen_: u32,
    ages: Vec<Mote>,
    /// Those of them that hit the ceiling in this frame, and how many asked for it.
    hits: Vec<usize>,
    casts: usize,
    /// The links of a bolt were placed anew in this frame.
    broken: bool,
    acc: f32,
    /// A burst was had, and is not again while it is asked for.
    burst: bool,
    wait: f32,
    tex: u32,
    chunk: bool,
}

/// An emitter of the scene: what its part is asked with.
#[derive(Clone, Debug)]
struct Lamp {
    gen_: u32,
    ask: Ask,
    /// Frames it is not looked at any more, and whether that is a rest in which its slot is kept.
    away: i32,
    rests: bool,
}

struct World {
    dice: Dice,
    sim: Sim,
    air: WorldImpulsesCore,
    lamps: BTreeMap<i32, Lamp>,
    gens: [u32; PARTS],
    kin: BTreeMap<i32, Kin>,
    /// When a slot was last looked at.
    seen: BTreeMap<i32, i32>,
    now: i32,
    /// Textures and thrown objects that somebody has.
    texes: BTreeSet<u32>,
    thrown: BTreeSet<u32>,
    names: u32,
    /// What came of it, so that a run that saw nothing is no success.
    did: [u32; 10],
}

/// The speed that tells whose a particle is.
fn speed(part: i32, gen_: u32) -> f32 {
    1.0 + part as f32 * 0.25 + (gen_ % 64) as f32 * 16.0
}

/// Where a bolt goes, and where whatever flies up from `a` meets a ceiling.
fn tip(part: i32) -> V3 {
    [3.0, part as f32, 10.0]
}
fn ceiling(a: &Ask) -> f32 {
    a.velocity * 0.7
}
/// A stone that lies is as thick as it is large.
const STONE: f32 = 0.5;

impl World {
    fn new(seed: u32) -> Self {
        Self {
            dice: Dice(seed), sim: sim_of(SLOTS, PARTS), air: WorldImpulsesCore::default(), lamps: BTreeMap::new(), gens: [0; PARTS], kin: BTreeMap::new(), seen: BTreeMap::new(), now: 0,
            texes: BTreeSet::new(), thrown: BTreeSet::new(), names: 0, did: [0; 10],
        }
    }

    /// What the last call let go is let go once.
    fn hear(&mut self) {
        for t in core::mem::take(&mut self.sim.released) {
            assert!(self.texes.remove(&t), "frame {}: texture {t} goes back twice", self.now);
        }
        for o in core::mem::take(&mut self.sim.freed) {
            assert!(self.thrown.remove(&o), "frame {}: object {o} goes twice", self.now);
        }
        self.sim.heard();
    }

    fn comes(&mut self, part: i32) {
        let d = &mut self.dice;
        let m = d.pick(&[mode::FOUNTAIN, mode::FOUNTAIN, mode::EXPLOSION, mode::SINGLE, mode::LIGHTNING]);
        self.gens[part as usize] += 1;
        let gen_ = self.gens[part as usize];
        let ask = Ask {
            part, mode: m, part_gen: gen_, owner_gen: d.of(4), obj: 1 + part as u32, scale: 1.0, part_scale: 1.0, has_owner: 1, world_rot: STILL, owner_rot: STILL, velocity: speed(part, gen_),
            birth_rate: d.pick(&[0.0, 1.0, 7.0, 30.0, 200.0]), life: d.pick(&[0.05, 0.4, 2.0, 5.0]), chunk: u8::from(m != mode::LIGHTNING && d.one_in(4)), wind_strength: if d.one_in(3) { 1.0 } else { 0.0 }, looped: 1,
            flags: if d.one_in(3) { flag::BOUNCE } else { 0 }, scene: 1, size_start: STONE, has_target: 1, target_pos: tip(part), target_rot: STILL, bolt_radius: 0.1, bolt_delay: d.pick(&[0.0, 0.05, 1.0]),
            ..Ask::default()
        };
        self.lamps.insert(part, Lamp { gen_, ask, away: 0, rests: false });
    }

    /// The scene goes on: who comes, goes, is handed on, is not looked at.
    fn happens(&mut self) {
        for part in 0..PARTS as i32 {
            let Some(l) = self.lamps.get_mut(&part) else {
                if self.dice.one_in(60) {
                    self.comes(part);
                }
                continue;
            };
            match self.dice.of(900) {
                0..=7 => {
                    self.lamps.remove(&part);
                    self.sim.begin(self.now);
                    self.sim.forget_part(part);
                    self.hear();
                    self.kin.remove(&part);
                    self.did[0] += 1;
                }
                // nobody told that it is another's now
                8..=10 => {
                    self.comes(part);
                    self.did[1] += 1;
                }
                11..=16 => (l.away, l.rests) = (self.dice.pick(&[1, 5, 60, 300, 700]), self.dice.one_in(2)),
                17..=40 => l.ask.birth_rate = self.dice.pick(&[0.0, 0.5, 3.0, 60.0, 900.0]),
                41..=60 => l.ask.life = self.dice.pick(&[0.0, 0.1, 1.0, 3.0]),
                61..=160 => l.ask.detonate ^= 1,
                161..=170 => l.ask.taken ^= 1,
                171..=180 => l.ask.faded ^= 1,
                181..=200 => l.ask.tex_pending ^= 1,
                201..=210 => l.ask.has_target ^= 1,
                _ => {}
            }
        }
    }

    /// What flies has met the ceiling, or not. Each that asks is one of `asks`' own, at the place it was.
    fn ceil(&mut self, asks: &[Ask]) {
        for c in &mut self.sim.casts {
            let a = &asks[c.ask as usize];
            let s = self.sim.answers[c.ask as usize].slot as usize;
            let slot = &self.sim.slots[s];
            let of = (0..slot.live).find(|&i| self.sim.index[(slot.base + i) as usize] as i32 == c.rec + 1);
            let i = of.unwrap_or_else(|| panic!("frame {}: record {} asks for part {}, whose it is not", self.now, c.rec, a.part)) as usize;
            let k = self.kin.entry(a.part).or_default();
            k.casts += 1;
            if c.was[2] <= ceiling(a) && ceiling(a) <= c.end[2] {
                (c.hit, c.point, c.normal) = (1, [c.was[0], c.was[1], ceiling(a)], [0.0, 0.0, 1.0]);
                k.hits.push(i);
            }
        }
    }

    /// What `ask` does to its particles in `dt` seconds.
    fn lives(k: &mut Kin, a: &Ask, dt: f32) {
        if a.taken != 0 {
            k.ages.clear();
            return;
        }
        if a.faded != 0 {
            return;
        }
        let flies = |k: &mut Kin| {
            let up = k.ages.iter().filter(|p| !p.lies).count();
            assert_eq!(k.casts, if a.flags & flag::BOUNCE != 0 && dt > 0.0 { up } else { 0 }, "part {}: who flies asks what it meets", a.part);
            for p in k.ages.iter_mut().filter(|p| !p.lies) {
                p.way += a.velocity * dt;
            }
            for &i in &k.hits {
                let p = &mut k.ages[i];
                assert!(!core::mem::replace(&mut p.lies, true), "part {}: one that lies flies no more", a.part);
                p.way = ceiling(a) + 0.02 + if a.chunk != 0 { STONE } else { 0.0 };
            }
        };
        let older = |k: &mut Kin| {
            k.ages.retain(|p| p.age < a.life);
            for p in &mut k.ages {
                p.age += dt;
            }
            flies(k);
        };
        let births = match a.mode {
            mode::SINGLE => {
                if (a.birth_rate as i32) == 0 {
                    k.ages.clear();
                } else if k.ages.is_empty() {
                    k.ages.push(Mote::default());
                } else {
                    let p = &mut k.ages[0];
                    let age = p.age + dt;
                    p.age = if a.life > 0.0 && age > a.life { 0.0 } else { age };
                    flies(k);
                }
                0
            }
            mode::LIGHTNING => {
                k.ages.resize(if a.has_target != 0 { a.birth_rate as usize } else { 0 }, Mote::default());
                for p in &mut k.ages {
                    p.age += dt;
                }
                if !k.ages.is_empty() {
                    k.acc += dt;
                    if k.acc > a.bolt_delay {
                        k.broken = true;
                        if k.ages.len() > 1 {
                            k.acc = 0.0;
                        }
                    }
                }
                0
            }
            mode::FOUNTAIN => {
                older(k);
                if (a.birth_rate as i32) <= 0 {
                    0
                } else {
                    k.acc += dt;
                    if k.acc < 1.0 / a.birth_rate {
                        0
                    } else {
                        (core::mem::take(&mut k.acc) * a.birth_rate) as i32
                    }
                }
            }
            _ => {
                older(k);
                let ready = a.detonate != 0 && a.birth_rate as i32 > 0 && !k.burst;
                // a burst waits half a second at most for its texture
                if ready && a.chunk == 0 {
                    if a.tex_pending != 0 && k.wait + dt < 0.5 {
                        k.wait += dt;
                        return;
                    }
                    k.wait = 0.0;
                }
                let n = if a.detonate != 0 && !k.burst { a.birth_rate as i32 } else { 0 };
                k.burst = a.detonate != 0;
                n
            }
        };
        for _ in 0..births {
            k.ages.push(Mote::default());
        }
    }

    fn frame(&mut self) {
        self.now += 1;
        self.happens();
        let steps = !self.dice.one_in(30);
        let dt = self.dice.pick(&[0.016, 0.016, 0.016, 0.033, 0.0, 0.004, 0.3]);
        let mut asks = Vec::new();
        for (&part, l) in &mut self.lamps {
            if l.away > 0 {
                l.away -= 1;
                if l.rests
                    && let Some(s) = self.sim.slots.iter_mut().find(|s| s.part == part && s.part_gen == l.gen_)
                {
                    s.seen = self.now;
                    self.seen.insert(part, self.now);
                }
                continue;
            }
            // a texture is held for whoever asks before it is known whether the slot has one
            l.ask.tex = 0;
            if self.dice.one_in(20) || self.kin.get(&part).is_none_or(|k| k.gen_ != l.gen_) {
                self.names += 1;
                l.ask.tex = self.names;
                self.texes.insert(self.names);
            }
            asks.push(l.ask);
        }
        let had: BTreeMap<i32, (u32, i32)> = self.sim.slots.iter().filter(|s| s.part >= 0).map(|s| (s.part, (s.part_gen, s.index))).collect();
        let cut = if self.dice.one_in(4) { self.dice.of(asks.len() as u32 + 1) as usize } else { asks.len() };
        let mut answers = Vec::new();
        for (n, some) in [&asks[..cut], &asks[cut..]].into_iter().enumerate() {
            let mut f = Frame { steps, first: n == 0, last: n == 1, ..frame(self.now, dt) };
            self.sim.begin(self.now);
            loop {
                match self.sim.run::<Std>(&f, Some(&mut self.air), some) {
                    halt::DONE => break,
                    halt::BLAST => self.did[2] += 1,
                    halt::CASTS => self.ceil(some),
                    why => panic!("nobody asks for {why}"),
                }
                self.hear();
                f = Frame { again: true, ..f };
            }
            self.hear();
            answers.extend(self.sim.answers.iter().copied());
        }
        assert_eq!(asks.len(), answers.len());
        // who has a slot now, whose it was, and what that did to its particles
        for (a, answer) in asks.iter().zip(&answers) {
            if answer.slot < 0 {
                self.did[3] += 1;
                assert_eq!(self.sim.slots.iter().filter(|s| s.part >= 0).count(), SLOTS, "frame {}: part {} was refused with room left", self.now, a.part);
                assert!(self.sim.slots.iter().all(|s| s.part != a.part), "a slot that is refused is nobody's");
                self.kin.remove(&a.part);
                continue;
            }
            let k = self.kin.entry(a.part).or_default();
            // one that rested may have made room for another before its turn came, and begins anew in another slot
            if k.gen_ != a.part_gen || had.get(&a.part) != Some(&(a.part_gen, answer.slot)) {
                assert_eq!(k.casts, 0, "part {}: nobody flies yet", a.part);
                *k = Kin { gen_: a.part_gen, chunk: a.chunk != 0, ..Kin::default() };
            }
            if k.tex == 0 {
                k.tex = a.tex;
            }
            self.seen.insert(a.part, self.now);
            k.broken = false;
            if steps {
                Self::lives(k, a, dt);
            }
            self.did[8] += u32::from(k.broken && k.ages.len() > 2);
            self.did[9] += k.hits.len() as u32;
            k.hits.clear();
            k.casts = 0;
        }
        self.agrees();
    }

    /// Every slot is as the model has it, and the pool is whole.
    fn agrees(&mut self) {
        let now = self.now;
        let held: BTreeMap<i32, usize> = self.sim.slots.iter().enumerate().filter(|(_, s)| s.part >= 0).map(|(k, s)| (s.part, k)).collect();
        // who was not looked at for long may be gone, or make room when all are taken; nobody else, and nobody stays for good
        // a slot's turn comes once in so many frames as there are slots, and passes when the frame rests or another slot was just added
        let (seen, turn) = (&self.seen, STALE_FRAMES + SLOTS as i32 * 6);
        let mut left = 0;
        self.kin.retain(|part, k| {
            let ago = now - seen[part];
            if held.get(part).is_some_and(|&s| self.sim.slots[s].part_gen == k.gen_) {
                assert!(ago <= turn, "frame {now}: part {part} is kept for {ago} frames");
                return true;
            }
            left += 1;
            assert!(ago > STALE_FRAMES || (ago > 1 && held.len() == SLOTS), "frame {now}: part {part} lost its slot after {ago} frames");
            false
        });
        self.did[4] += left;
        assert_eq!(self.sim.held as usize, held.len(), "frame {now}: slots that are said to be somebody's");
        assert!(self.kin.keys().eq(held.keys()), "frame {now}: {:?} have slots and {:?} should", held.keys(), self.kin.keys());
        let (mut texes, mut thrown, mut records) = (BTreeSet::new(), BTreeSet::new(), BTreeSet::new());
        assert!((0..self.sim.pool.tab_n).all(|s| self.sim.sound(s)) && self.sim.tell.astray == 0);
        for (part, &s) in &held {
            let (slot, k) = (self.sim.slots[s], &self.kin[part]);
            assert_eq!(slot.live as usize, k.ages.len(), "frame {now}: part {part} {k:?}");
            assert_eq!(slot.tex, k.tex, "frame {now}: part {part}");
            if slot.tex != 0 {
                texes.insert(slot.tex);
            }
            for i in 0..slot.cap {
                let r = self.sim.index[(slot.base + i) as usize] as usize - 1;
                assert!(records.insert(r), "frame {now}: record {r} is in two places");
                if i < slot.live {
                    let (p, Mote { age, way, lies }) = (self.sim.records[r], k.ages[i as usize]);
                    assert_eq!(p.age, age, "frame {now}: particle {i} of part {part}");
                    assert_eq!(p.splat != 0, lies, "frame {now}: particle {i} of part {part}");
                    if slot.mode == mode::LIGHTNING {
                        let to = tip(*part);
                        assert_eq!(p.vel, ZERO, "frame {now}: a link flies nowhere");
                        assert!(len::<Std>(p.pos) + len::<Std>(sub(p.pos, to)) < len::<Std>(to) + 4.0, "frame {now}: link {i} of part {part} is at {:?}", p.pos);
                        if k.broken && (i == 0 || i == slot.live - 1) {
                            assert_eq!(p.pos, if i == slot.live - 1 { to } else { ZERO }, "frame {now}: a bolt of part {part} goes from it to what it aims at");
                        }
                        continue;
                    }
                    if lies {
                        assert!(p.vel == ZERO && (p.pos[2] - way).abs() < 1e-3, "frame {now}: particle {i} of part {part} lies at {way}: {p:?}");
                    } else {
                        assert!((p.vel[2] - speed(*part, k.gen_)).abs() < EPSILON, "frame {now}: particle {i} of part {part} is another's: {p:?}");
                        assert!((p.pos[2] - way).abs() < 0.01 + way * 1e-4, "frame {now}: particle {i} of part {part} is at {} and not at {way}", p.pos[2]);
                    }
                }
                if !k.chunk {
                    assert!(self.sim.chunk_obj.get(r).is_none_or(|&o| o == 0), "a sprite throws nothing");
                    continue;
                }
                // C# makes the object of who was born, and lets go that of who died
                let (Some(o), Some(fl)) = (self.sim.chunk_obj.get_mut(r), self.sim.chunk_flags.get_mut(r)) else {
                    // the table grows with the first step of a thrower, and a frame that rests opens one without a step
                    assert!(i >= slot.live, "frame {now}: particle {i} of part {part} has no place for its object");
                    continue;
                };
                if (i >= slot.live || *fl & CHUNK_BORN != 0) && *o != 0 {
                    assert!(self.thrown.remove(o));
                    *o = 0;
                }
                if i < slot.live && *fl & CHUNK_BORN != 0 {
                    self.names += 1;
                    *o = self.names;
                    self.thrown.insert(*o);
                    self.did[5] += 1;
                }
                *fl = u8::from(*o != 0);
                if *o != 0 {
                    assert!(thrown.insert(*o));
                } else {
                    assert!(i >= slot.live, "frame {now}: particle {i} of part {part} has no object");
                }
            }
        }
        assert_eq!(texes, self.texes, "frame {now}: textures nobody holds");
        assert_eq!(thrown, self.thrown, "frame {now}: objects nobody throws");
        assert_eq!(self.sim.index.iter().filter(|&&e| e != 0).count(), records.len(), "frame {now}: entries of no block");
        self.did[6] = self.did[6].max(records.len() as u32);
        self.did[7] = self.did[7].max(self.sim.index.len() as u32);
    }
}

#[test]
fn everybody_has_their_own_particles_until_they_die() {
    let (runs, frames) = if cfg!(miri) { (1, 40) } else { (3, 2500) };
    for seed in 0..runs {
        let mut w = World::new(71 + seed * 1013);
        for _ in 0..frames {
            w.frame();
        }
        if !cfg!(miri) {
            assert!(w.did.iter().all(|&n| n > 0), "seed {seed}: {:?} of gone, handed on, blasts, refused, forgotten, thrown, the most there were, their room, bolts and hits", w.did);
            assert!(w.did[7] <= w.did[6] * 4 + 64, "seed {seed}: the arena grows without a bound: {:?}", w.did);
        }
        // who is left goes, and nothing of them stays
        w.sim.begin(w.now);
        for part in 0..PARTS as i32 {
            w.sim.forget_part(part);
        }
        w.hear();
        assert!(w.texes.is_empty() && w.thrown.is_empty() && w.sim.index.iter().all(|&e| e == 0));
        assert_eq!((w.sim.chunk_obj.iter().filter(|&&o| o != 0).count(), w.sim.pool.slot_of_part.iter().filter(|&&s| s != 0).count()), (0, 0));
    }
}
