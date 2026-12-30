//! A long session in small: textures come, go, are refused, reset and lost with the device, over a few slots that are
//! near the end of their generations. A model that knows only what was asked says what each call should have done.

use alloc::collections::{BTreeMap, BTreeSet, VecDeque};
use alloc::vec::Vec;

use super::*;
use crate::graphics::tex_table::{LAST_GEN, PEND_FLIGHT, PEND_NONE, PEND_WAITING, STATE_FAILED, STATE_IDLE, STATE_LOADING, STATE_RESIDENT, make_tex_id};
use crate::graphics::tex_work::{LANES, Landed, Lane, Moving, TexWork, Ticket};

const SLOTS: usize = 24;
const NAMES: usize = 40;
/// What a texture waits after each refusal in a row, in milliseconds.
const WAITS: [i64; 7] = [1000, 2000, 4000, 8000, 16_000, 32_000, 60_000];
const FIRST: usize = MAX_SLOTS - SLOTS;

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

#[derive(Clone, Copy, PartialEq, Debug)]
enum Is {
    Loading,
    Here,
    /// Asked again from this moment on, or never.
    Failed(Option<i64>),
}

/// What the model knows of one texture somebody has an id of, or that is kept in case.
#[derive(Clone, Copy, Debug)]
struct Texture {
    name: usize,
    refs: i32,
    revision: u32,
    is: Is,
    bytes: i64,
    /// Refusals since it last loaded, or since there may be room.
    tries: usize,
    /// Out of the index: goes with its last reference.
    detached: bool,
    /// It failed and loads again since, though it reads as failed.
    asked: bool,
}

#[derive(Clone, Copy)]
struct Job {
    id: u32,
    revision: u32,
    preview: bool,
    device: u32,
}

#[derive(Clone, Copy, PartialEq)]
enum Outcome {
    Image,
    Refused,
    NoFile,
    Locked,
}

struct Churn {
    t: TexSlots,
    w: TexWork,
    rng: Rng,
    now: i64,
    textures: BTreeMap<u32, Texture>,
    idle: VecDeque<u32>,
    /// Ids that were good once.
    dead: BTreeSet<u32>,
    /// The generation each open slot's next tenant gets.
    open: BTreeMap<usize, u32>,
    jobs: Vec<Job>,
    hands: Vec<Ticket>,
    tags: Vec<u32>,
    device: u32,
    /// What the present device has made and nobody has let go of.
    images: BTreeSet<u32>,
    handles: BTreeSet<u64>,
    /// What the records took each slot for when they last asked.
    coverage: [u8; SLOTS],
    last_image: u32,
    refused: usize,
    reloads: usize,
    again: usize,
}

fn name(k: usize) -> Vec<u16> {
    alloc::format!("tex{k}").encode_utf16().collect()
}

fn nobody(_: u32) -> bool {
    false
}

impl Churn {
    /// Every slot but the last few is out of use, and those have at most `lives` generations left.
    fn new(seed: u64, lives: usize) -> Self {
        let mut rng = Rng(seed);
        let mut t = TexSlots::new();
        let mut open = BTreeMap::new();
        t.book.table.high = FIRST;
        for i in FIRST..MAX_SLOTS {
            let left = rng.below(lives) as u32;
            t.book.table.slot_gen[i] = LAST_GEN - left;
            t.lent.slot_gen[i].set(LAST_GEN - left);
            open.insert(i, LAST_GEN - left);
        }
        t.settle();
        Self {
            t,
            w: TexWork::new(),
            rng,
            now: 1000,
            textures: BTreeMap::new(),
            idle: VecDeque::new(),
            dead: BTreeSet::new(),
            open,
            jobs: Vec::new(),
            hands: Vec::new(),
            tags: Vec::new(),
            device: 0,
            images: BTreeSet::new(),
            handles: BTreeSet::new(),
            coverage: [0; SLOTS],
            last_image: 0,
            refused: 0,
            reloads: 0,
            again: 0,
        }
    }

    // ---- the model ----

    fn found(&self, name: usize) -> Option<u32> {
        self.textures.iter().find(|(_, x)| x.name == name && !x.detached).map(|(&id, _)| id)
    }

    fn goes(&mut self, id: u32) {
        let went = self.textures.remove(&id);
        assert!(went.is_some() && self.dead.insert(id), "{id:x} goes twice");
        if went.is_some_and(|x| x.bytes != 0) {
            self.anew();
        }
        self.idle.retain(|&i| i != id);
        let (slot, generation) = (slot_of(id), id >> 20);
        if generation < LAST_GEN {
            self.open.insert(slot, generation + 1);
        }
    }

    /// There may be room: a refusal in a row counts as the first.
    fn anew(&mut self) {
        for x in self.textures.values_mut() {
            if let Is::Failed(Some(at)) = &mut x.is
                && x.tries != 0
            {
                *at += WAITS[0] - WAITS[(x.tries - 1).min(6)];
            }
            x.tries = 0;
        }
    }

    fn held(&mut self) -> Option<u32> {
        let ids: Vec<u32> = self.textures.iter().filter(|(_, x)| x.refs > 0).map(|(&id, _)| id).collect();
        if ids.is_empty() { None } else { Some(ids[self.rng.below(ids.len())]) }
    }

    // ---- what the caller does ----

    fn acquire(&mut self, k: usize) -> u32 {
        let had = self.found(k);
        // A job that outlived the refusal still answers for it.
        let on_its_way = had.is_some_and(|id| self.t.lent.pend[slot_of(id)].get() != PEND_NONE);
        let got = self.t.acquire(&name(k), 0, 0, false, self.now);
        if let Some(id) = had {
            assert_eq!(got.id, id, "tex{k} is here already");
            let x = self.textures.get_mut(&id).unwrap();
            x.refs += 1;
            if let Is::Failed(Some(at)) = x.is
                && self.now >= at
                && !on_its_way
            {
                assert_eq!(got.offer, 1, "a refusal that may be asked again is, {x:?}");
                x.is = Is::Loading;
            }
            self.idle.retain(|&i| i != id);
        } else {
            while self.open.is_empty()
                && let Some(&id) = self.idle.front()
            {
                self.goes(id);
            }
            if self.open.is_empty() {
                assert_eq!((got.id, got.refused), (0, 2), "no slot is left");
                self.refused += 1;
                return 0;
            }
            let (slot, generation) = (slot_of(got.id), got.id >> 20);
            assert_eq!(self.open.remove(&slot), Some(generation), "slot {slot} was not to be had, or not under {generation}");
            assert!(!self.dead.contains(&got.id) && got.offer == 1, "{:x} was good before", got.id);
            let x = Texture { name: k, refs: 1, revision: self.t.lent.revision[slot].get(), is: Is::Loading, bytes: 0, tries: 0, detached: false, asked: false };
            self.textures.insert(got.id, x);
        }
        if got.offer != 0 {
            self.enqueue(slot_of(got.id), true);
        }
        got.id
    }

    fn release(&mut self, id: u32) {
        self.t.release(id);
        let x = self.textures.get_mut(&id).unwrap();
        x.refs -= 1;
        if x.refs == 0 {
            if x.detached || matches!(x.is, Is::Failed(_)) {
                self.goes(id);
            } else {
                self.idle.push_back(id);
            }
        }
    }

    fn enqueue(&mut self, i: usize, first: bool) {
        if self.t.lent.pend[i].get() != PEND_NONE {
            return;
        }
        let fast = first && self.t.lent.preview[i].get() == 0;
        if !fast && !self.w.room() {
            self.t.set_pend(i, PEND_WAITING);
            self.wait(i);
            return;
        }
        self.offer(i, if fast { Lane::Fast } else { Lane::Full });
    }

    fn wait(&mut self, i: usize) {
        let s = self.t.lent();
        self.w.wait(make_tex_id(i, s.slot_gen[i].get()), s.revision[i].get());
    }

    fn offer(&mut self, i: usize, lane: Lane) {
        let s = self.t.lent();
        let (id, revision) = (make_tex_id(i, s.slot_gen[i].get()), s.revision[i].get());
        self.t.located(i, 1, lane != Lane::Urgent);
        let job = self.jobs.len() as i32;
        self.jobs.push(Job { id, revision, preview: lane == Lane::Fast, device: self.device });
        self.w.offer(Ticket { bytes: 1, queue_bytes: 1, id, revision, job, device: 0, lane, store: (job % 2) as u8 });
    }

    fn worker(&mut self) {
        if self.hands.len() < 3
            && let Some(t) = self.w.start(false, 1)
        {
            self.hands.push(t);
        }
        if !self.hands.is_empty() && self.rng.one_in(2) {
            let at = self.rng.below(self.hands.len());
            let t = self.hands.swap_remove(at);
            let present = self.jobs[t.job as usize].device == self.device;
            assert_eq!(self.w.hand_back(t), present, "a job of a lost device is let go of");
        }
    }

    fn drain(&mut self) {
        while !self.tags.is_empty() && self.rng.one_in(2) {
            let tag = self.tags.remove(0);
            let m = self.w.moved(tag).unwrap();
            self.w.publish(m.result);
        }
        self.w.begin_drain(false, false, 0, 100);
        for lane in LANES {
            while self.w.ready(lane, 0).is_some() {
                let Some(ticket) = self.w.take(lane, 0) else { break };
                let what = [Outcome::Refused, Outcome::NoFile, Outcome::Locked].get(self.rng.below(12)).copied();
                self.upload(ticket, what.unwrap_or(Outcome::Image));
            }
        }
    }

    fn upload(&mut self, ticket: Ticket, what: Outcome) {
        let job = self.jobs[ticket.job as usize];
        assert_eq!((job.id, job.revision, job.device), (ticket.id, ticket.revision, self.device), "a job of a lost device came through");
        if !self.t.current(job.id, job.revision) {
            return;
        }
        let mut l = Landed { id: job.id, revision: job.revision, note: -1, coverage: 1, preview: u8::from(job.preview), ..Landed::default() };
        if what == Outcome::Image {
            self.last_image += 1;
            l.name = self.last_image;
            l.handle = u64::from(l.name) + 1_000_000;
            l.bytes = 1 + self.rng.below(9) as i64;
            l.coverage = 1 + self.rng.below(3) as u8;
            self.images.insert(l.name);
            self.handles.insert(l.handle);
        } else {
            (l.failed, l.preview) = (1, 0);
            l.failure = match what {
                Outcome::Refused => Failure::NoRoom,
                Outcome::Locked => Failure::Unread,
                _ => Failure::ForGood,
            } as u8;
        }
        if self.rng.one_in(3) {
            let tag = self.w.next_tag();
            self.w.moves(tag, Moving { result: l, ..Moving::default() });
            self.tags.push(tag);
        } else {
            self.w.publish(l);
        }
    }

    fn file(&mut self, l: Landed) {
        let i = slot_of(l.id);
        let had = self.textures.get(&l.id).copied();
        let stale = had.is_none_or(|x| x.revision != l.revision || x.is == Is::Here || l.failed != 0 && !x.asked && matches!(x.is, Is::Failed(_)));
        let what = self.t.arrive(l.id, l.revision, l.name, l.handle, l.failed != 0, l.preview != 0);
        assert_eq!(what == Arrival::Stale, stale, "{l:?} for {had:?}");
        if stale {
            return;
        }
        if l.failed != 0 {
            let why = Failure::of(l.failure);
            if why == Failure::Unread && self.t.wait_busy(l.id, l.revision, what == Arrival::FileUrgent, self.now) {
                return;
            }
            self.t.fail(i, why, self.now, &mut nobody);
            let x = self.textures.get_mut(&l.id).unwrap();
            (x.is, x.tries) = match why {
                Failure::NoRoom => (Is::Failed(Some(self.now + WAITS[x.tries.min(6)])), x.tries + 1),
                Failure::Unread => (Is::Failed(Some(self.now + WAITS[0])), 0),
                Failure::ForGood => (Is::Failed(None), 0),
            };
            x.asked = false;
            if x.refs == 0 {
                self.goes(l.id);
            }
            return;
        }
        self.t.end_busy(i);
        let image = Image { name: l.name, handle: l.handle, bytes: l.bytes, coverage: l.coverage, ..Image::default() };
        if l.preview != 0 {
            self.t.land_preview(l.id, &image, &mut nobody);
            if self.t.lent.urgent[i].get() == 0 {
                self.enqueue(i, true);
            }
            return;
        }
        self.t.land(l.id, &image, &mut nobody);
        let x = self.textures.get_mut(&l.id).unwrap();
        (x.is, x.bytes, x.tries, x.asked) = (Is::Here, l.bytes, 0, false);
        if x.refs == 0 {
            self.idle.retain(|&id| id != l.id);
            self.idle.push_back(l.id);
        }
    }

    fn tick(&mut self) {
        while let Some(l) = self.w.next_landed() {
            self.file(l);
        }
        let mut at = self.t.busy_waiting();
        while let Some(due) = self.t.next_busy(&mut at, self.now) {
            if due.urgent != 0 { self.promote(due.id) } else { self.enqueue(slot_of(due.id), false) }
        }
        let mut again = [0; AGAIN_PER_FRAME];
        let n = self.t.next_again(self.now, &mut again);
        for &id in &again[..n] {
            let x = self.textures.get_mut(&id).unwrap();
            assert!(x.refs > 0 && matches!(x.is, Is::Failed(Some(at)) if self.now >= at), "{id:x} is not due, {x:?}");
            assert_eq!(self.t.lent.pend[slot_of(id)].get(), PEND_NONE, "{id:x} is on its way already");
            x.asked = true;
            self.again += 1;
            self.enqueue(slot_of(id), false);
        }
        while let Some(id) = self.w.next_waiting() {
            let i = slot_of(id);
            if self.t.lent.pend[i].get() == PEND_WAITING {
                self.t.set_pend(i, PEND_NONE);
                self.enqueue(i, self.t.lent.state[i].get() != STATE_FAILED);
            }
        }
    }

    fn promote(&mut self, id: u32) {
        let on_its_way = self.t.lent.pend[slot_of(id)].get() != PEND_NONE;
        if self.t.promote(id, self.now) {
            let x = self.textures.get_mut(&id).unwrap();
            if let Is::Failed(at) = x.is {
                assert!(at.is_some_and(|at| on_its_way || self.now >= at), "asked again too early, {x:?}");
                x.asked = true;
            }
            self.offer(slot_of(id), Lane::Urgent);
        }
    }

    fn reset(&mut self, k: usize) {
        let Some(id) = self.found(k) else { return };
        let i = slot_of(id);
        let did = self.t.reset(i, &mut nobody);
        let x = self.textures.get_mut(&id).unwrap();
        if x.refs == 0 {
            assert_eq!(did, Reset::Retired);
            self.goes(id);
            return;
        }
        (x.is, x.bytes, x.tries, x.asked, x.revision) = (Is::Loading, 0, 0, false, x.revision.wrapping_add(1));
        if did == Reset::Queue {
            self.wait(i);
        }
    }

    fn module_edge(&mut self) {
        let went = self.idle.len() as i32;
        while let Some(&id) = self.idle.front() {
            self.goes(id);
        }
        let held = self.textures.values_mut().filter(|x| !x.detached).map(|x| x.detached = true).count() as i32;
        assert_eq!(self.t.module_edge(), (went, held));
    }

    fn device_lost(&mut self) {
        self.w.device_lost();
        self.device += 1;
        self.tags.clear();
        self.images.clear();
        self.handles.clear();
        let mut again = Vec::new();
        self.t.context_lost(|i| again.push(i as usize));
        for id in self.textures.iter().filter(|(_, x)| x.refs == 0).map(|(&id, _)| id).collect::<Vec<_>>() {
            self.goes(id);
        }
        for x in self.textures.values_mut() {
            (x.is, x.bytes, x.tries, x.asked) = (Is::Loading, 0, 0, false);
        }
        again.sort_unstable();
        let mut held: Vec<usize> = self.textures.keys().map(|&id| slot_of(id)).collect();
        held.sort_unstable();
        assert_eq!(again, held, "each texture in use loads again, once");
        for &i in &again {
            self.wait(i);
        }
        self.reloads += again.len();
        assert_eq!(self.w.in_flight(), again.len() as i32, "and nothing else is on its way");
    }

    fn trim(&mut self, bytes: i64) {
        self.t.trim(bytes);
        while self.textures.values().map(|x| x.bytes).sum::<i64>() > bytes
            && let Some(&id) = self.idle.front()
        {
            self.goes(id);
        }
    }

    fn forget(&mut self, k: usize) {
        let id = self.found(k).filter(|id| self.textures[id].refs == 0);
        assert_eq!(self.t.forget(&name(k), 0), id.is_some());
        if let Some(id) = id {
            self.goes(id);
        }
    }

    // ---- what must hold ----

    /// The device's part of a frame: it deletes what the slots let go of, and the records hear what changed class.
    fn frame(&mut self) {
        while let Some(image) = self.t.next_grave() {
            assert!(self.images.remove(&image), "image {image} is deleted twice, or another device's");
        }
        let mut dying = [0; 8];
        loop {
            let n = self.t.take_dying(&mut dying);
            for h in &dying[..n] {
                assert!(self.handles.remove(h), "handle {h} dies twice, or was another device's");
            }
            if n == 0 {
                break;
            }
        }
        let mut listed = [0; SLOTS];
        let n = self.t.take_coverage(&mut listed);
        for (k, knew) in self.coverage.iter_mut().enumerate() {
            let is = self.t.lent.coverage[FIRST + k].get();
            assert!(*knew == is || n < 0 || listed[..n as usize].contains(&((FIRST + k) as i32)), "nobody heard of slot {}", FIRST + k);
            *knew = is;
        }
    }

    fn check(&mut self) {
        for (&id, x) in &self.textures {
            let (i, s) = (slot_of(id), self.t.lent());
            let state = match x.is {
                Is::Failed(_) => STATE_FAILED,
                _ if x.refs == 0 => STATE_IDLE,
                Is::Loading => STATE_LOADING,
                Is::Here => STATE_RESIDENT,
            };
            assert!(self.t.valid(id) && self.t.agrees(i), "{id:x} {x:?}");
            assert_eq!((s.state[i].get(), s.refs[i].get(), s.revision[i].get(), s.bytes[i].get()), (state, x.refs, x.revision, x.bytes), "{id:x} {x:?}");
            assert_eq!(s.detached[i].get() != 0, x.detached);
            assert!(s.name[i].get() == 0 || self.images.contains(&s.name[i].get()), "{id:x} draws an image that is gone");
            assert!(s.handle[i].get() == 0 || self.handles.contains(&s.handle[i].get()), "{id:x} draws a handle that is gone");
        }
        for &id in self.dead.iter().rev().take(64) {
            assert!(!self.t.valid(id), "{id:x} is good again");
        }
        let h = &self.t.lent.head;
        assert_eq!(h.live.get() as usize, self.textures.len());
        assert_eq!(h.resident_bytes.get() + h.idle_bytes.get(), self.textures.values().map(|x| x.bytes).sum::<i64>());
        assert_eq!(h.counts.worn.get() as usize, SLOTS - self.open.len() - self.textures.len());
    }

    fn step(&mut self) {
        match self.rng.below(100) {
            0..=24 => {
                let k = self.rng.below(NAMES);
                self.acquire(k);
            }
            25..=44 => {
                if let Some(id) = self.held() {
                    self.release(id);
                }
            }
            45..=64 => self.worker(),
            65..=74 => self.drain(),
            75..=86 => self.tick(),
            87..=89 => {
                let k = self.rng.below(NAMES);
                self.reset(k);
            }
            90..=92 => {
                if let Some(id) = self.held() {
                    self.promote(id);
                }
            }
            93 => {
                let k = self.rng.below(NAMES);
                self.forget(k);
            }
            94 => {
                let most = self.rng.below(100) as i64;
                self.trim(most);
            }
            95 if self.rng.one_in(3) => self.module_edge(),
            96 if self.rng.one_in(3) => self.device_lost(),
            _ => self.now += self.rng.below(1500) as i64,
        }
        self.check();
        if self.rng.one_in(8) {
            self.frame();
        }
    }

    /// Nobody asks for anything: all that is on its way comes in, and every refused texture comes back by itself.
    fn settle_down(&mut self) {
        for _ in 0..400 {
            self.now += WAITS[6];
            while let Some(t) = self.w.start(true, 2) {
                self.hands.push(t);
            }
            for t in core::mem::take(&mut self.hands) {
                self.w.hand_back(t);
            }
            for tag in core::mem::take(&mut self.tags) {
                let m = self.w.moved(tag).unwrap();
                self.w.publish(m.result);
            }
            self.w.begin_drain(true, false, 0, 0);
            for lane in LANES {
                while self.w.ready(lane, 0).is_some() {
                    let ticket = self.w.take(lane, 0).unwrap();
                    self.upload(ticket, Outcome::Image);
                }
            }
            self.tick();
            self.check();
            self.frame();
            if self.w.in_flight() == 0 && self.w.fast_in_flight() == 0 && self.t.busy_waiting() == 0 && self.tags.is_empty()
                && !self.textures.values().any(|x| matches!(x.is, Is::Failed(Some(_))))
            {
                break;
            }
        }
        for (id, x) in &self.textures {
            assert!(matches!(x.is, Is::Here | Is::Failed(None)), "{id:x} never came: {x:?}, pend {}", self.t.lent.pend[slot_of(*id)].get());
            assert_ne!(self.t.lent.pend[slot_of(*id)].get(), PEND_FLIGHT);
        }
        let drawn: BTreeSet<u32> = self.textures.keys().map(|&id| self.t.lent.name[slot_of(id)].get()).filter(|&n| n != 0).collect();
        assert_eq!(self.images, drawn, "an image nobody draws and nobody deletes");
        let drawn: BTreeSet<u64> = self.textures.keys().map(|&id| self.t.lent.handle[slot_of(id)].get()).filter(|&n| n != 0).collect();
        assert_eq!(self.handles, drawn, "a handle nobody draws with and nobody ends");
    }
}

#[test]
#[cfg_attr(miri, ignore = "Miri looks at all the lent memory at each read of it, for minutes; the small tests cover the unsafe part")]
fn a_long_session_leaves_no_texture_image_or_slot_behind() {
    let (rounds, steps) = (200, 4000);
    let (mut refused, mut reloads, mut worn, mut again) = (0, 0, 0, 0);
    for seed in 1..=rounds {
        let mut c = Churn::new(0x9E37_79B9_7F4A_7C15_u64.wrapping_mul(seed), if seed % 2 == 0 { 6 } else { 200 });
        for _ in 0..steps {
            c.step();
        }
        c.settle_down();
        refused += c.refused;
        reloads += c.reloads;
        again += c.again;
        worn += c.t.lent.head.counts.worn.get();
    }
    assert!(refused > 1000 && reloads > 1000 && worn > 1000 && again > 500, "{refused} refused, {reloads} reloads, {worn} worn, {again} loaded again");
}
