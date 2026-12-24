//! A long session in small: models are asked for, read ahead, refused, reloaded, let go of and evicted over few names, while
//! places wear out after a handful of models. A plain list of what was asked says what each call should have answered; the
//! steps between the calls are the ones the game's side makes.

use alloc::collections::{BTreeMap, VecDeque};

use super::*;
use crate::alloy::assets::model_jobs::{ModelJobs, Verdict};

const NAMES: usize = 48;
const STEPS: usize = if cfg!(miri) { 1500 } else { 1_000_000 };
const LAST: u32 = 12;
const GRACE: i64 = 40;

struct Rng(u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 33) as usize % n
    }

    fn one_in(&mut self, n: usize) -> bool {
        self.below(n) == 0
    }
}

struct Model {
    name: usize,
    /// References the script holds, those of models below it among them.
    refs: i32,
    /// The frame its read-ahead began to hold it.
    unasked: Option<i64>,
    found: bool,
    sup: Option<ModelId>,
    bytes: i64,
}

impl Model {
    fn held(&self) -> i32 {
        self.refs + i32::from(self.unasked.is_some())
    }
}

struct Read {
    name: usize,
    world: u32,
    cancelled: bool,
    taken: bool,
}

struct Churn {
    s: ModelStore,
    j: ModelJobs,
    rng: Rng,
    models: BTreeMap<ModelId, Model>,
    idle: VecDeque<ModelId>,
    /// References the script took and will give back.
    mine: Vec<ModelId>,
    /// Ids that were good once: the last few.
    dead: VecDeque<ModelId>,
    reads: BTreeMap<i32, Read>,
    broken: [bool; NAMES],
    refused: BTreeMap<usize, i32>,
    chaining: Vec<ModelId>,
    world: u32,
    frame: i64,
    budget: i64,
    filed: i64,
    /// Models that were out of the index at a clear, which counts no eviction for them.
    uncounted: i64,
}

fn text(name: usize) -> [u8; 3] {
    [b'm', b'a' + (name / 26) as u8, b'a' + (name % 26) as u8]
}

/// Every third model has none above it; the others make chains, and the first few a cycle.
fn above(name: usize) -> Option<usize> {
    match name {
        0 => Some(3),
        3 => Some(5),
        5 => Some(0),
        n if n % 3 == 0 => None,
        n => Some(n / 2),
    }
}

impl Churn {
    fn named(&self, name: usize) -> Option<ModelId> {
        self.models.iter().find(|(_, m)| m.found && m.name == name).map(|(&id, _)| id)
    }

    fn idle_bytes(&self) -> i64 {
        self.idle.iter().map(|id| self.models[id].bytes).sum()
    }

    fn over(&self, budget: i64) -> ModelId {
        if self.idle_bytes() > budget { self.idle[0] } else { ModelId::NONE }
    }

    /// One reference less in the list: does the model leave now?
    fn drop_ref(&mut self, id: ModelId) -> bool {
        let m = self.models.get_mut(&id).unwrap();
        if m.held() == 0 {
            if m.found {
                self.idle.push_back(id);
            }
            return !m.found;
        }
        false
    }

    fn evict(&mut self, id: ModelId) {
        let m = self.models.remove(&id).unwrap();
        self.idle.retain(|&i| i != id);
        self.dead.push_back(id);
        if self.dead.len() > 32 {
            self.dead.pop_front();
        }
        assert_eq!(self.s.evict(id), Some(m.sup.unwrap_or_default()));
        if let Some(sup) = m.sup {
            self.release(sup, i64::MAX);
        }
    }

    fn release(&mut self, id: ModelId, budget: i64) {
        let m = self.models.get_mut(&id).unwrap();
        m.refs -= 1;
        let leaves = self.drop_ref(id);
        let victim = if leaves { id } else { self.over(budget) };
        assert_eq!(self.s.release(id, budget), Released { victim, gave: Gave::Back });
        if leaves {
            self.evict(id);
        }
        self.trim(budget);
    }

    fn trim(&mut self, budget: i64) {
        loop {
            let want = self.over(budget);
            assert_eq!(self.s.over(budget), want);
            if want.is_none() {
                return;
            }
            self.evict(want);
        }
    }

    fn add(&mut self, id: ModelId) {
        let m = self.models.get_mut(&id).unwrap();
        m.refs += 1;
        m.unasked = None;
        self.idle.retain(|&i| i != id);
    }

    fn drain(&mut self) {
        while let Some(done) = self.j.next_done() {
            let read = self.reads.remove(&done.seat).expect("a seat that was no job's came back");
            assert!(read.taken);
            let want = match read {
                Read { cancelled: true, .. } => Verdict::Cancelled,
                Read { world, .. } if world != self.world => Verdict::Stale,
                _ => Verdict::File,
            };
            assert_eq!(done.verdict, want);
            if want == Verdict::File {
                self.publish(read.name);
            }
        }
    }

    fn publish(&mut self, name: usize) {
        if self.broken[name] {
            let seat = self.s.refuse(&text(name));
            assert_eq!(self.refused.insert(name, seat).unwrap_or(seat), seat);
            return;
        }
        let bytes = 1 + self.rng.below(100) as i64;
        let f = self.s.file(&text(name), b"", bytes);
        if self.named(name).is_some() {
            return assert_eq!(f.filing, Filing::Already);
        }
        assert_eq!(f.filing, Filing::Filed);
        assert!(!self.dead.contains(&f.id));
        self.filed += 1;
        let new = Model { name, refs: 0, unasked: Some(self.frame), found: true, sup: None, bytes };
        assert!(self.models.insert(f.id, new).is_none(), "an id was given out twice");
        if let Some(sup) = above(name) {
            self.offer(sup, false);
        }
    }

    fn offer(&mut self, name: usize, urgent: bool) {
        let held = self.named(name).is_some();
        assert_eq!(self.s.offer(&text(name)), held);
        if !held {
            self.begin(name, urgent);
        }
    }

    /// The seat that reads `name`, a new one unless it is being read or still refused.
    fn begin(&mut self, name: usize, urgent: bool) -> Option<i32> {
        let flying = self.reads.iter().find(|(_, r)| r.name == name && r.world == self.world && !r.cancelled).map(|(&s, _)| s);
        let joined = self.j.join(&text(name), urgent);
        assert_eq!(joined, flying);
        if flying.is_some() {
            return flying;
        }
        let refusal = self.s.refusal(&text(name));
        assert_eq!(refusal, self.refused.get(&name).copied().unwrap_or(-1));
        if refusal >= 0 {
            if self.broken[name] {
                self.s.repeat();
                return None;
            }
            assert_eq!(self.s.forgive(&text(name)), refusal);
            self.refused.remove(&name);
        }
        let seat = self.j.rent();
        self.j.queue(seat, &text(name), urgent);
        let new = Read { name, world: self.world, cancelled: false, taken: false };
        assert!(self.reads.insert(seat, new).is_none(), "a seat has two jobs");
        Some(seat)
    }

    fn take_job(&mut self) -> Option<i32> {
        let seat = self.j.take();
        assert_eq!(seat.is_some(), self.reads.values().any(|r| !r.taken));
        if let Some(seat) = seat {
            assert!(!core::mem::replace(&mut self.reads.get_mut(&seat).unwrap().taken, true), "a job was taken twice");
        }
        seat
    }

    fn acquire(&mut self, name: usize) -> Option<ModelId> {
        self.drain();
        let had = self.named(name);
        let held = self.s.ask(&text(name));
        assert_eq!(held.map(|h| h.id), had);
        let held = match held {
            Some(held) => held,
            None => {
                let seat = self.begin(name, true)?;
                while self.j.unread(seat) {
                    // Another worker may have had it all along
                    match self.take_job() {
                        Some(other) => self.j.finish(other),
                        None => self.j.finish(seat),
                    }
                }
                self.drain();
                let held = self.s.take(&text(name));
                assert_eq!(held.map(|h| h.id), self.named(name));
                held?
            }
        };
        self.add(held.id);
        if held.unchained != 0 {
            self.chain(held.id, above(name));
        }
        Some(held.id)
    }

    fn chain(&mut self, id: ModelId, sup: Option<usize>) {
        assert!(!self.chaining.contains(&id));
        let (what, slot) = self.s.chain_begin(id, sup.is_some());
        assert_eq!(what, if sup.is_some() { Chain::Ask } else { Chain::Settled });
        let Some(sup) = sup else { return };
        self.chaining.push(id);
        let came = self.acquire(sup);
        self.chaining.pop();
        self.s.chain_end(slot);
        let link = self.s.link(id, came.unwrap_or_default());
        let Some(came) = came else { return assert!(matches!(link, Link::Missed | Link::GaveUp)) };
        let mut up = Some(came);
        while let Some(at) = up.filter(|&at| at != id) {
            up = self.models[&at].sup;
        }
        assert_eq!(link, if up.is_some() { Link::Cycle } else { Link::Linked });
        if link == Link::Linked {
            self.models.get_mut(&id).unwrap().sup = Some(came);
        } else {
            self.release(came, i64::MAX);
        }
    }

    fn retire(&mut self, grace: i64) {
        while let Some(victim) = self.s.retire(grace) {
            let found = &mut self.models.iter_mut().filter(|(_, m)| m.found && m.unasked.is_some_and(|at| self.frame - at >= grace));
            let (&id, m) = found.min_by_key(|(_, m)| m.name).expect("a read-ahead was let go of early");
            m.unasked = None;
            assert!(!self.drop_ref(id) && victim.is_none());
        }
        assert!(!self.models.values().any(|m| m.found && m.unasked.is_some_and(|at| self.frame - at >= grace)));
    }

    fn reload(&mut self, name: usize) {
        self.broken[name] = self.rng.one_in(4);
        assert_eq!(self.s.forgive(&text(name)), self.refused.remove(&name).unwrap_or(-1));
        let world = self.world;
        self.reads.values_mut().filter(|r| r.name == name && r.world == world && r.taken).for_each(|r| r.cancelled = true);
        self.j.cancel(&text(name));
        self.free_reads();
        let had = self.named(name);
        let was = self.s.reload(&text(name));
        assert_eq!(was.is_some(), had.is_some());
        let Some(id) = had else { return };
        let m = self.models.get_mut(&id).unwrap();
        if m.unasked.take().is_some() && m.refs == 0 {
            self.idle.push_back(id);
        }
        let m = self.models.get_mut(&id).unwrap();
        if m.refs == 0 {
            assert_eq!(was, Some(id));
            self.evict(id);
        } else {
            m.found = false;
            assert_eq!(was, Some(ModelId::NONE));
        }
    }

    /// Those the queues let go of: what no worker has.
    fn free_reads(&mut self) {
        let j = &self.j;
        self.reads.retain(|&seat, _| j.used(seat));
    }

    fn new_world(&mut self) {
        self.world += 1;
        self.s.forgive_all();
        self.refused.clear();
        self.j.abandon();
        self.free_reads();
        assert!(self.reads.values().all(|r| r.taken));
    }

    fn module_edge(&mut self) {
        self.retire(0);
        let mut names: Vec<(usize, ModelId)> = self.models.iter().filter(|(_, m)| m.found).map(|(&id, m)| (m.name, id)).collect();
        names.sort_unstable();
        let mut at = self.s.resident() as i32;
        while let Some((_, id)) = names.pop() {
            let idle = self.models[&id].refs == 0;
            assert_eq!(self.s.module_edge(&mut at), if idle { (Edge::Leaves, id) } else { (Edge::Detached, ModelId::NONE) });
            if idle {
                self.evict(id);
            } else {
                self.models.get_mut(&id).unwrap().found = false;
            }
        }
        assert_eq!(self.s.module_edge(&mut at).0, Edge::Done);
        assert!(self.idle.is_empty());
        self.new_world();
    }

    fn clear(&mut self) {
        self.uncounted += self.models.values().filter(|m| !m.found).count() as i64;
        self.s.clear();
        self.dead.extend(self.models.keys());
        while self.dead.len() > 32 {
            self.dead.pop_front();
        }
        self.models.clear();
        self.idle.clear();
        self.mine.clear();
        self.new_world();
    }

    fn audit(&self) {
        let mut found = 0;
        for (&id, m) in &self.models {
            assert_eq!(self.s.refs(id), m.held(), "{m_name}", m_name = m.name);
            assert_eq!(self.s.find(&text(m.name)) == id, m.found);
            found += usize::from(m.found);
        }
        assert_eq!(self.s.resident(), found);
        assert_eq!((0..self.s.slots()).filter(|&i| !self.s.in_slot(i).is_none()).count(), self.models.len());
        assert_eq!(self.s.bytes(), self.models.values().map(|m| m.bytes).sum::<i64>());
        assert_eq!(self.s.idle_bytes(), self.idle_bytes());
        assert_eq!(self.s.unasked() as usize, self.models.values().filter(|m| m.unasked.is_some()).count());
        assert_eq!(self.s.refusals(), self.refused.len());
        assert_eq!(self.j.seats(), self.reads.len());
        for &id in &self.dead {
            assert!(!self.s.holds(id) && self.s.refs(id) == -1, "a dead id came to life");
        }
        // A pin for every reference somebody has: the script's, and one a linked model
        let links = self.models.values().filter(|m| m.sup.is_some()).count();
        assert_eq!(self.models.values().map(|m| m.refs as usize).sum::<usize>(), self.mine.len() + links);
        assert!(self.j.entries() <= 2 * NAMES * 40, "the queues grow");
    }

    fn step(&mut self) {
        let name = self.rng.below(NAMES);
        match self.rng.below(100) {
            0..30 => {
                if let Some(id) = self.acquire(name) {
                    self.mine.push(id);
                }
            }
            30..62 if !self.mine.is_empty() => {
                let i = self.rng.below(self.mine.len());
                let id = self.mine.swap_remove(i);
                self.release(id, self.budget);
            }
            62..72 => {
                let urgent = self.rng.one_in(4);
                self.offer(name, urgent);
            }
            72..76 => {
                self.take_job();
            }
            76..80 => {
                let taken: Vec<i32> = self.reads.keys().copied().filter(|s| self.reads[s].taken && self.j.unread(*s)).collect();
                if !taken.is_empty() {
                    self.j.finish(taken[self.rng.below(taken.len())]);
                }
            }
            80..90 => {
                self.frame += 1;
                let work = self.s.tick(self.budget);
                assert_eq!(work, self.s.unasked() > 0 || self.idle_bytes() > self.budget);
                self.drain();
                self.retire(GRACE);
                self.trim(self.budget);
            }
            90..93 => self.reload(name),
            93 => self.budget = [0, 100, 500, 2000][self.rng.below(4)],
            94..96 if !self.mine.is_empty() => {
                let id = self.mine[self.rng.below(self.mine.len())];
                assert!(self.s.add_ref(id));
                self.add(id);
                self.mine.push(id);
            }
            96..99 if !self.dead.is_empty() => {
                let id = self.dead[self.rng.below(self.dead.len())];
                assert_eq!(self.s.release(id, 0), Released { victim: ModelId::NONE, gave: Gave::Nothing });
                assert!(!self.s.add_ref(id) && self.s.evict(id).is_none());
                assert_eq!(self.s.link(id, ModelId::NONE), Link::Gone);
            }
            99 if self.rng.one_in(8) => {
                if self.rng.one_in(8) { self.clear() } else { self.module_edge() }
            }
            _ => {}
        }
    }
}

#[test]
fn a_million_requests_leave_nothing_behind() {
    let mut c = Churn {
        s: ModelStore::with_last_gen(LAST),
        j: ModelJobs::new(),
        rng: Rng(0x9E37_79B9_7F4A_7C15),
        models: BTreeMap::new(),
        idle: VecDeque::new(),
        mine: Vec::new(),
        dead: VecDeque::new(),
        reads: BTreeMap::new(),
        broken: [false; NAMES],
        refused: BTreeMap::new(),
        chaining: Vec::new(),
        world: 0,
        frame: 0,
        budget: 500,
        filed: 0,
        uncounted: 0,
    };
    for i in 0..STEPS {
        c.step();
        if i % 16 == 0 {
            c.audit();
        }
    }
    // The session ends: everyone lets go, and a reload of every name takes back what is still said of it
    while let Some(id) = c.mine.pop() {
        c.release(id, 0);
    }
    for name in 0..NAMES {
        c.broken[name] = false;
        c.reload(name);
    }
    while let Some(seat) = c.take_job() {
        c.j.finish(seat);
    }
    let left: Vec<i32> = c.reads.keys().copied().collect();
    left.into_iter().for_each(|seat| c.j.finish(seat));
    c.drain();
    c.module_edge();
    c.audit();
    assert_eq!((c.models.len(), c.s.bytes(), c.s.unasked(), c.s.refusals(), c.j.seats(), c.j.finished()), (0, 0, 0, 0, 0, 0));
    assert_eq!(c.s.counts().evicted + c.uncounted, c.filed);
    if !cfg!(miri) {
        assert!(c.s.counts().worn > 100, "no place wore out: {:?}", c.s.counts());
    }
}
