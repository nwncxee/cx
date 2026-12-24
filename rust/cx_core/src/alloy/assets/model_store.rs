//! What the model cache keeps and decides, over the verified [`ModelTable`]: which name is held, who holds it, what leaves
//! and in which order, how a supermodel chain settles, and which names no model came of.
//!
//! **Ids:** C# holds a [`ModelId`], never a slot: a place and how often it was given out. An id whose model left resolves to
//! nothing, for ever: a place whose count is full is not given out again.
//! **Steps:** the store calls nothing. What must be told to the holders of a model, or asked of the model source, is C#'s to
//! do between two calls, and any call may follow any other.
//! **Threads:** the game's.

use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use super::model_cache::{MAX_MODEL_BYTES, MAX_MODELS, ModelTable, strcasecmp_ascii};

/// A held model: its place in the low 16 bits, how often the place was given out in the next 24, and above them room for a
/// node of the model. 0 is no model.
#[repr(transparent)]
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default, Debug)]
pub struct ModelId(pub u64);

const PLACE_BITS: u32 = 16;
/// The most often one place is given out.
pub const LAST_GEN: u32 = (1 << 24) - 1;

impl ModelId {
    pub const NONE: Self = Self(0);

    const fn new(place: usize, generation: u32) -> Self {
        Self((generation as u64) << PLACE_BITS | place as u64)
    }

    pub const fn is_none(self) -> bool {
        self.0 == 0
    }

    pub const fn place(self) -> usize {
        (self.0 & 0xFFFF) as usize
    }

    const fn generation(self) -> u64 {
        self.0 >> PLACE_BITS
    }
}

/// The places ids name, and the table slot each stands for.
struct Places {
    /// The slot, and how often the place was given out. No slot while nothing is there.
    all: Vec<(Option<u32>, u32)>,
    free: Vec<u32>,
    last_gen: u32,
    worn: i64,
}

impl Places {
    fn take(&mut self, slot: usize) -> ModelId {
        let at = match self.free.pop() {
            Some(at) => at as usize,
            None if self.all.len() < MAX_MODELS => {
                self.all.push((None, 0));
                self.all.len() - 1
            }
            None => return ModelId::NONE,
        };
        let place = &mut self.all[at];
        *place = (Some(slot as u32), place.1 + 1);
        ModelId::new(at, place.1)
    }

    fn slot(&self, id: ModelId) -> Option<usize> {
        let &(slot, generation) = self.all.get(id.place())?;
        slot.filter(|_| u64::from(generation) == id.generation()).map(|s| s as usize)
    }

    fn give_back(&mut self, id: ModelId) {
        let place = &mut self.all[id.place()];
        place.0 = None;
        if place.1 < self.last_gen {
            self.free.push(id.place() as u32);
        } else {
            self.worn += 1;
        }
    }
}

/// The names no model came of, each with the number C# keeps its reason under.
#[derive(Default)]
struct Refusals {
    by_name: BTreeMap<Vec<u8>, i32>,
    free: Vec<i32>,
    seats: i32,
}

/// What the period line counts of the store, as C# reads it.
#[repr(C)]
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct ModelCounts {
    pub hits: i64,
    pub misses: i64,
    pub evicted: i64,
    /// A read-ahead of a model that is held.
    pub offer_hits: i64,
    /// Read-aheads nothing asked for in time.
    pub unasked: i64,
    pub over_release: i64,
    pub renamed: i64,
    pub cycles: i64,
    pub missing_supers: i64,
    /// Requests answered by a refusal that still holds.
    pub repeats: i64,
    /// Places that were given out as often as they can be.
    pub worn: i64,
}

/// What [`ModelStore::ask`] found.
#[repr(C)]
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Held {
    pub id: ModelId,
    /// The model's supermodel chain is not settled.
    pub unchained: u8,
}

/// What came of giving a reference back.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gave {
    /// The id names no model.
    Nothing = 0,
    /// The model had no reference to give.
    TooOften = 1,
    Back = 2,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Released {
    /// The model that is to leave now.
    pub victim: ModelId,
    pub gave: Gave,
}

#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Filing {
    Filed = 0,
    /// The name is held: two reads raced, and the first won.
    Already = 1,
    /// No room for one more.
    Full = 2,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Filed {
    pub id: ModelId,
    pub filing: Filing,
    /// The file states another name than it was asked for under.
    pub renamed: u8,
}

/// One model at the module edge.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    Done = 0,
    /// Nobody holds it: it is to leave now.
    Leaves = 1,
    /// Out of the index: it leaves with its last reference.
    Detached = 2,
}

#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Chain {
    /// Settled, or being settled further down the stack.
    Settled = 0,
    /// The supermodel is to be asked for, and [`ModelStore::chain_end`] called whatever comes.
    Ask = 1,
    TooDeep = 2,
}

#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Link {
    Linked = 0,
    /// The model left meanwhile.
    Gone = 1,
    /// No supermodel came: the next request asks again.
    Missed = 2,
    /// No supermodel came for the last time.
    GaveUp = 3,
    Cycle = 4,
}

pub struct ModelStore {
    table: ModelTable,
    places: Places,
    /// By table slot: the id, and the supermodel it holds a reference to.
    ids: Vec<ModelId>,
    supers: Vec<ModelId>,
    refusals: Refusals,
    /// Frames, as the read-aheads' clock counts them.
    drip: i64,
    counts: ModelCounts,
}

impl Default for ModelStore {
    fn default() -> Self {
        Self::new()
    }
}

impl ModelStore {
    pub fn new() -> Self {
        Self::with_last_gen(LAST_GEN)
    }

    /// A store whose places are worn after `last_gen` models.
    pub(crate) fn with_last_gen(last_gen: u32) -> Self {
        Self {
            table: ModelTable::new(),
            places: Places { all: Vec::new(), free: Vec::new(), last_gen, worn: 0 },
            ids: Vec::new(),
            supers: Vec::new(),
            refusals: Refusals::default(),
            drip: 0,
            counts: ModelCounts::default(),
        }
    }

    // ---- what is held ----

    fn slot_named(&self, name: &[u8]) -> Option<usize> {
        let at = self.table.binary_search(name, 0, self.table.sorted.len() as i32 - 1);
        (at >= 0).then(|| self.table.sorted[at as usize])
    }

    fn slot(&self, id: ModelId) -> Option<usize> {
        self.places.slot(id)
    }

    /// The model of that name, or none. No reference is taken.
    pub fn find(&self, name: &[u8]) -> ModelId {
        self.slot_named(name).map_or(ModelId::NONE, |s| self.ids[s])
    }

    /// The model of that name with one reference more, counted as a hit or a miss.
    pub fn ask(&mut self, name: &[u8]) -> Option<Held> {
        let held = self.take(name);
        *(if held.is_some() { &mut self.counts.hits } else { &mut self.counts.misses }) += 1;
        held
    }

    /// As [`Self::ask`], for a model that was read for this request.
    pub fn take(&mut self, name: &[u8]) -> Option<Held> {
        let slot = self.slot_named(name)?;
        self.add(slot);
        Some(Held { id: self.ids[slot], unchained: u8::from(self.unsettled(slot)) })
    }

    fn add(&mut self, slot: usize) {
        if self.table.refs[slot] < i32::MAX {
            self.table.acquire_slot_ref(slot);
        }
    }

    pub fn add_ref(&mut self, id: ModelId) -> bool {
        let slot = self.slot(id);
        if let Some(slot) = slot {
            self.add(slot);
        }
        slot.is_some()
    }

    pub fn holds(&self, id: ModelId) -> bool {
        self.slot(id).is_some()
    }

    /// References to it; -1 when nothing is held under that id.
    pub fn refs(&self, id: ModelId) -> i32 {
        self.slot(id).map_or(-1, |s| self.table.refs[s])
    }

    pub fn depth(&self, id: ModelId) -> i32 {
        self.slot(id).map_or(-1, |s| self.table.depth[s])
    }

    /// Models a lookup finds.
    pub fn resident(&self) -> usize {
        self.table.sorted.len()
    }

    /// The `i`th of them by name.
    pub fn nth(&self, i: usize) -> ModelId {
        self.table.sorted.get(i).map_or(ModelId::NONE, |&s| self.ids[s])
    }

    /// Slots there are, and what is in one, found by a lookup or not.
    pub fn slots(&self) -> usize {
        self.ids.len()
    }

    pub fn in_slot(&self, slot: usize) -> ModelId {
        self.ids.get(slot).copied().unwrap_or_default()
    }

    /// Those with a reference.
    pub fn referenced(&self) -> usize {
        self.table.sorted.iter().filter(|&&s| self.table.refs[s] > 0).count()
    }

    pub fn bytes(&self) -> i64 {
        self.table.total_bytes
    }

    pub fn idle_bytes(&self) -> i64 {
        self.table.idle_bytes
    }

    /// Read-aheads nothing asked for yet.
    pub fn unasked(&self) -> i32 {
        self.table.loaders
    }

    pub fn counts(&self) -> ModelCounts {
        ModelCounts { worn: self.places.worn, ..self.counts }
    }

    /// Nothing counted, and the read-aheads' clock at its start.
    pub fn reset_counts(&mut self) {
        self.counts = ModelCounts::default();
        self.drip = 0;
    }

    // ---- in ----

    /// Files a model that was read as `name`, held by its read-ahead. `stated` is the name its file gives.
    pub fn file(&mut self, name: &[u8], stated: &[u8], bytes: i64) -> Filed {
        let mut filed = Filed { id: ModelId::NONE, filing: Filing::Already, renamed: 0 };
        if self.slot_named(name).is_some() {
            return filed;
        }
        filed.renamed = u8::from(!stated.is_empty() && strcasecmp_ascii(stated, name) != 0);
        self.counts.renamed += i64::from(filed.renamed);
        filed.filing = Filing::Full;
        let slot = self.table.insert_model(name.to_vec(), bytes.clamp(0, MAX_MODEL_BYTES), self.drip);
        if slot < 0 {
            return filed;
        }
        let slot = slot as usize;
        filed.id = self.places.take(slot);
        if filed.id.is_none() {
            self.table.evict_slot(slot);
            return filed;
        }
        if slot >= self.ids.len() {
            self.ids.resize(slot + 1, ModelId::NONE);
            self.supers.resize(slot + 1, ModelId::NONE);
        }
        self.ids[slot] = filed.id;
        self.supers[slot] = ModelId::NONE;
        filed.filing = Filing::Filed;
        filed
    }

    // ---- out ----

    /// Gives one reference back. The victim is the model itself, when a reload or a module edge left it to its last holder, or
    /// else what no longer fits `budget`.
    pub fn release(&mut self, id: ModelId, budget: i64) -> Released {
        let Some(slot) = self.slot(id) else {
            self.counts.over_release += 1;
            return Released { victim: ModelId::NONE, gave: Gave::Nothing };
        };
        let was = self.table.del_ref(slot);
        self.counts.over_release += i64::from(was.over_release);
        Released {
            victim: if was.should_evict != 0 { id } else { self.over(budget) },
            gave: if was.over_release != 0 { Gave::TooOften } else { Gave::Back },
        }
    }

    /// The model that is to leave so that the unreferenced ones fit `budget`, or none.
    pub fn over(&self, budget: i64) -> ModelId {
        if self.table.idle_bytes > budget { self.least_recent() } else { ModelId::NONE }
    }

    /// The unreferenced model that was let go of first.
    pub fn least_recent(&self) -> ModelId {
        let slot = self.table.lru_victim();
        if slot < 0 { ModelId::NONE } else { self.ids[slot as usize] }
    }

    /// Lets a model go: its id is dead from here on. Returns the supermodel it held, whose reference the caller gives back once
    /// the holders know. `None` when the id names no model.
    pub fn evict(&mut self, id: ModelId) -> Option<ModelId> {
        let slot = self.slot(id)?;
        self.table.evict_slot(slot);
        self.places.give_back(id);
        self.ids[slot] = ModelId::NONE;
        self.counts.evicted += 1;
        // One that was given back too often may be gone, and another in its slot.
        let sup = core::mem::take(&mut self.supers[slot]);
        Some(if self.holds(sup) { sup } else { ModelId::NONE })
    }

    /// One frame. False when no read-ahead waits for a request and what is held fits `budget`.
    pub fn tick(&mut self, budget: i64) -> bool {
        self.drip += 1;
        self.table.loaders > 0 || self.table.idle_bytes > budget
    }

    /// Takes the reference of a read-ahead nothing asked for in `grace` frames: the model that is to leave with it, if any.
    /// `None` when there is no such read-ahead.
    pub fn retire(&mut self, grace: i64) -> Option<ModelId> {
        let slot = self.table.find_expired_loader(self.drip, grace);
        (slot >= 0).then(|| self.drop_read_ahead(slot as usize))
    }

    fn drop_read_ahead(&mut self, slot: usize) -> ModelId {
        self.counts.unasked += 1;
        let was = self.table.drop_loader_ref(slot);
        if was.should_evict != 0 { self.ids[slot] } else { ModelId::NONE }
    }

    /// The module edge, one model a call from the last name to the first. `at` starts at [`Self::resident`]. The victim leaves
    /// before the next call.
    pub fn module_edge(&mut self, at: &mut i32) -> (Edge, ModelId) {
        while *at > 0 {
            *at -= 1;
            let Some(&slot) = self.table.sorted.get(*at as usize) else { continue };
            if self.table.refs[slot] == 0 {
                return (Edge::Leaves, self.ids[slot]);
            }
            if self.table.detach_at(*at as usize) {
                return (Edge::Detached, ModelId::NONE);
            }
        }
        (Edge::Done, ModelId::NONE)
    }

    /// The file behind `name` is another now: no lookup finds the model from here on. The victim is the model, when nobody holds
    /// it. `None` when the name is not held.
    pub fn reload(&mut self, name: &[u8]) -> Option<ModelId> {
        let slot = self.slot_named(name)?;
        if self.table.loader[slot] {
            self.drop_read_ahead(slot);
        }
        if self.table.refs[slot] == 0 {
            return Some(self.ids[slot]);
        }
        let at = self.table.sorted.iter().position(|&s| s == slot)?;
        self.table.detach_at(at);
        Some(ModelId::NONE)
    }

    /// Everything goes at once, references and all; every id is dead.
    pub fn clear(&mut self) {
        self.counts.evicted += self.table.sorted.len() as i64;
        for id in self.ids.drain(..).filter(|id| !id.is_none()) {
            self.places.give_back(id);
        }
        self.supers.clear();
        self.table.clear();
    }

    // ---- supermodel chains ----

    fn unsettled(&self, slot: usize) -> bool {
        !self.table.chained[slot] && !self.table.chaining[slot]
    }

    /// Is the chain of a held model still to be settled?
    pub fn unchained(&self, id: ModelId) -> bool {
        self.slot(id).is_some_and(|s| self.unsettled(s))
    }

    /// Starts to settle a chain. Beside the answer, what [`Self::chain_end`] takes.
    pub fn chain_begin(&mut self, id: ModelId, has_super: bool) -> (Chain, i32) {
        let Some(slot) = self.slot(id) else { return (Chain::Settled, -1) };
        if !has_super {
            self.table.mark_chain_root(slot);
            return (Chain::Settled, -1);
        }
        match self.table.begin_chain(slot).action {
            0 => (Chain::Settled, -1),
            1 => (Chain::Ask, slot as i32),
            _ => {
                self.counts.cycles += 1;
                (Chain::TooDeep, -1)
            }
        }
    }

    /// The supermodel was asked for, whatever came.
    pub fn chain_end(&mut self, slot: i32) {
        if slot >= 0 && (slot as usize) < self.table.live.len() && self.table.chaining_depth > 0 {
            self.table.end_chain_guard(slot as usize);
        }
    }

    /// Links a model to the supermodel that came. Only [`Link::Linked`] keeps the supermodel's reference; after any other answer
    /// it is the caller's to give back.
    pub fn link(&mut self, id: ModelId, sup: ModelId) -> Link {
        let Some(slot) = self.slot(id) else { return Link::Gone };
        let Some(above) = self.slot(sup) else {
            self.counts.missing_supers += 1;
            return if self.table.record_chain_miss(slot) { Link::GaveUp } else { Link::Missed };
        };
        if self.table.link_super(slot, above).cycle != 0 {
            self.counts.cycles += 1;
            return Link::Cycle;
        }
        self.supers[slot] = sup;
        Link::Linked
    }

    // ---- names no model came of ----

    /// A read-ahead of a held model is counted, and there is nothing to read.
    pub fn offer(&mut self, name: &[u8]) -> bool {
        let held = self.slot_named(name).is_some();
        self.counts.offer_hits += i64::from(held);
        held
    }

    /// The number the refusal of that name is kept under, or -1.
    pub fn refusal(&self, name: &[u8]) -> i32 {
        self.refusals.by_name.get(name).copied().unwrap_or(-1)
    }

    /// Remembers that no model came of that name: the number to keep the reason under, the old one if there was one.
    pub fn refuse(&mut self, name: &[u8]) -> i32 {
        let r = &mut self.refusals;
        if let Some(&seat) = r.by_name.get(name) {
            return seat;
        }
        let seat = r.free.pop().unwrap_or_else(|| {
            r.seats += 1;
            r.seats - 1
        });
        r.by_name.insert(name.to_vec(), seat);
        seat
    }

    /// The refusal still held for one request more.
    pub fn repeat(&mut self) {
        self.counts.repeats += 1;
    }

    /// The name may be read again. The number that is free now, or -1.
    pub fn forgive(&mut self, name: &[u8]) -> i32 {
        let seat = self.refusals.by_name.remove(name).unwrap_or(-1);
        if seat >= 0 {
            self.refusals.free.push(seat);
        }
        seat
    }

    /// Every name may be read again; no number is in use.
    pub fn forgive_all(&mut self) {
        self.refusals = Refusals::default();
    }

    pub fn refusals(&self) -> usize {
        self.refusals.by_name.len()
    }
}

#[cfg(test)]
mod tests;
