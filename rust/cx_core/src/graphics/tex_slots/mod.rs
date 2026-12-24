//! The texture registry's slots: which texture is where, under which generation, and all that hangs on it -- its name
//! and handle, its image revision, what its `.txi` and its pixels said, the parts that wait for it, and the queues whose
//! entries are slots. [`TexTable`] decides a slot's life; this is the one owner of the rest.
//!
//! One thread at a time is in here: whoever owns the slots locks them. Nothing here waits, calls out or touches the
//! device; a caller drains what is to be deleted ([`TexSlots::next_grave`], [`TexSlots::take_dying`]). What other threads
//! read without that lock is in [`shared`], which says why they may.

pub mod deps;
pub mod shared;

mod busy;
mod changes;
mod flipbook;
mod life;
mod refused;
mod sampler;
mod source;
#[cfg(test)]
mod churn;
#[cfg(test)]
mod tests;

use alloc::collections::VecDeque;
use alloc::vec::Vec;
use core::sync::atomic::Ordering;

use self::busy::BusyRetry;
use self::changes::CoverageChanges;
use self::deps::Deps;
use self::flipbook::Flipbook;
use self::refused::Refused;
use self::source::Source;
use self::shared::{Cell, Head, INBOX, Lent, Shared, count};
use super::tex_motion::{Held, Ripple};
use super::tex_table::{
    HASH_MASK, HASH_SIZE, MAX_SLOTS, PEND_FLIGHT, STATE_FAILED, STATE_FREE, STATE_RESIDENT, TexTable, hash_bucket,
};

pub use self::busy::BusyDue;
pub use self::flipbook::{FlipbookGrid, FlipbookStep, RippleDue};
pub use self::life::{Acquired, Arrival, Image, Reset};
pub use self::refused::{AGAIN_PER_FRAME, Failure, RETRY_FIRST_MS, RETRY_MOST_MS, UNREAD_MS};
pub use self::sampler::{CLAMP, MIPMAP, NEAREST, Sampler, SamplerWish};
pub use self::source::{Place, WorkerTxi};

/// Marks a part whose texture changed; false when no live part has that number.
pub type MarkPart<'a> = &'a mut dyn FnMut(u32) -> bool;

/// Atlas cells one name may have.
pub const MAX_CELLS: i32 = 0x1_0000;

/// The slot a texture id names, live or not.
pub fn slot_of(id: u32) -> usize {
    (id & 0xF_FFFF) as usize
}

/// Everything but the lent columns, so a check can put it aside in one move.
struct Book {
    table: TexTable,
    /// Each slot's resref as it was asked for, empty for a free one.
    names: Vec<Vec<u16>>,
    deps: Deps,
    /// Images and handles no slot keeps, for the device to end.
    graves: VecDeque<u32>,
    dying: VecDeque<u64>,
    /// Slots whose image is owed another sampler, or a handle.
    sampler: VecDeque<i32>,
    busy: Vec<BusyRetry>,
    refused: Refused,
    flipbooks: Vec<Option<Flipbook>>,
    /// Slots that may run a flipbook; one whose flipbook is gone drops off at the walk.
    cycling: Vec<i32>,
    ripples: Vec<Option<Held<Ripple>>>,
    /// As `cycling`, for the ripples.
    rippling: Vec<i32>,
    /// Where each slot's image is read from.
    sources: Vec<Option<Source>>,
    coverage: CoverageChanges,
    /// Ids whose arrival moved a caster's mask, and per slot the last one listed.
    stream: Vec<u32>,
    stream_noted: Vec<u32>,
}

impl Book {
    fn new() -> Self {
        Self {
            table: TexTable::new(),
            names: alloc::vec![Vec::new(); MAX_SLOTS],
            deps: Deps::new(MAX_SLOTS),
            graves: VecDeque::new(),
            dying: VecDeque::new(),
            sampler: VecDeque::new(),
            busy: Vec::new(),
            refused: Refused::new(),
            flipbooks: (0..MAX_SLOTS).map(|_| None).collect(),
            cycling: Vec::new(),
            ripples: (0..MAX_SLOTS).map(|_| None).collect(),
            rippling: Vec::new(),
            sources: (0..MAX_SLOTS).map(|_| None).collect(),
            coverage: CoverageChanges::new(),
            stream: Vec::new(),
            stream_noted: alloc::vec![0; MAX_SLOTS],
        }
    }
}

pub struct TexSlots {
    lent: Lent,
    book: Book,
}

/// What [`TexSlots::set_aside`] took.
pub struct SetAside {
    book: Book,
    columns: Lent,
    counts: Vec<i64>,
    mask_landed: i32,
}

impl Default for TexSlots {
    fn default() -> Self {
        Self::new()
    }
}

impl TexSlots {
    pub fn new() -> Self {
        let mut t = Self { lent: Lent::new(), book: Book::new() };
        t.lent.head.invalidate_serial.set(1);
        t.settle();
        t
    }

    pub fn lent(&self) -> &Shared {
        &self.lent
    }

    fn head(&self) -> &Head {
        &self.lent.head
    }

    // ---- what is read ----

    pub fn valid(&self, id: u32) -> bool {
        self.book.table.valid(id)
    }

    /// Is this the image the slot still wants: the same tenant, and no reset since?
    pub fn current(&self, id: u32, revision: u32) -> bool {
        self.book.table.current_image(id, revision)
    }

    /// A live slot's whole image is here, not a preview's.
    fn landed(&self, i: usize) -> bool {
        self.lent.name[i].get() != 0 && !self.book.table.preview[i]
    }

    pub fn name_of(&self, i: usize) -> &[u16] {
        self.book.names.get(i).map_or(&[], |n| n)
    }

    /// The image a referenced, landed slot draws, else 0.
    fn live_name(&self, i: usize) -> u32 {
        let t = &self.book.table;
        if t.state[i] == STATE_RESIDENT && t.refs[i] > 0 && !t.preview[i] { self.lent.name[i].get() } else { 0 }
    }

    pub fn waits_for(&mut self, i: usize) -> impl Iterator<Item = u32> + '_ {
        self.take_inbox();
        self.book.deps.of(i)
    }

    pub fn slots_short(&self, want: i32) -> bool {
        self.book.table.slots_short(want)
    }

    /// Do the lent columns say what the table does?
    pub fn agrees(&self, i: usize) -> bool {
        let (t, s) = (&self.book.table, &*self.lent);
        (s.slot_gen[i].get(), s.state[i].get(), s.refs[i].get(), s.bytes[i].get())
            == (t.slot_gen[i], t.state[i], t.refs[i], t.bytes[i])
            && (s.pend[i].get(), s.revision[i].get()) == (t.pend[i], t.image_revision[i])
            && (s.name[i].get() != 0, s.handle[i].get() != 0) == (t.has_name[i], t.has_handle[i])
            && s.head.table_serial.get() == t.table_serial
    }

    // ---- what is published ----

    /// Slot `i`'s own words, after the table moved it.
    fn publish(&self, i: usize) {
        let (t, s) = (&self.book.table, &*self.lent);
        s.slot_gen[i].set(t.slot_gen[i]);
        s.revision[i].set(t.image_revision[i]);
        s.refs[i].set(t.refs[i]);
        s.bytes[i].set(t.bytes[i]);
        s.pend[i].set(t.pend[i]);
        s.detached[i].set(u8::from(t.detached[i]));
        s.preview[i].set(u8::from(t.preview[i]));
        s.state[i].set(t.state[i]);
    }

    /// The head, at the end of a call. The serial goes last, after every column it speaks for.
    fn settle(&mut self) {
        let (b, h) = (&self.book, &self.lent.head);
        let t = &b.table;
        h.high.store(t.high as i32, Ordering::Release);
        h.live.set(t.live as i32);
        h.idle_head.set(t.idle.head);
        h.idle_tail.set(t.idle.tail);
        h.resident_bytes.set(t.resident_bytes);
        h.idle_bytes.set(t.idle_bytes);
        h.peak_bytes.set(t.peak_bytes);
        h.graves.set(b.graves.len() as i32);
        h.dying.set(b.dying.len() as i32);
        h.sampler.set(b.sampler.len() as i32);
        h.cycling.set(b.cycling.len() as i32);
        h.rippling.set(b.rippling.len() as i32);
        h.cov_changed.set(b.coverage.pending());
        h.stream_changed.set(b.stream.len() as i32);
        h.table_serial.store(t.table_serial, Ordering::Release);
    }

    /// An already settled slot's handle or validity changed. A new slot, an arrival and a last release never say so:
    /// what waits carries no stamp, and an idle slot has no reader.
    fn invalidate(&self) {
        let s = &self.head().invalidate_serial;
        s.store(s.get().wrapping_add(1), Ordering::Release);
    }

    // ---- the parts that wait ----

    /// Takes the parts the game thread left. Whatever ends a list comes through here first, so a part is told of its own
    /// slot's tenant. No other call does: a full inbox costs tens of microseconds and a set that grows milliseconds, and a
    /// decode worker would wait that long for the slots. Only the game thread's calls may, since the inbox has no lock.
    pub fn take_inbox(&mut self) {
        let n = self.head().inbox.get().clamp(0, INBOX as i32) as usize;
        for k in 0..n {
            let (id, part) = (self.lent.inbox[2 * k].get(), self.lent.inbox[2 * k + 1].get());
            let i = slot_of(id);
            if i < MAX_SLOTS && !self.book.deps.add(i, part) {
                count(&self.head().counts.dep_overflow);
            }
        }
        if n != 0 {
            self.head().inbox.set(0);
        }
    }

    /// Tells every part that waits for slot `i` and ends the list.
    pub fn tell(&mut self, i: usize, mark: MarkPart<'_>) {
        self.take_inbox();
        let marks = &self.lent.head.counts.marks;
        self.book.deps.take(i, |p| {
            if mark(p) {
                count(marks);
            }
        });
    }

    // ---- what the device ends ----

    /// A handle no slot keeps. A record may still hold its value, so it is cleared out of them before it goes.
    fn drop_value(&mut self, handle: u64) {
        if handle != 0 {
            self.book.dying.push_back(handle);
        }
    }

    /// An upload no slot takes.
    fn discard(&mut self, name: u32, handle: u64) {
        self.drop_value(handle);
        if name != 0 {
            self.book.graves.push_back(name);
        }
    }

    /// The slot's image and handle, if it has them, to the queues.
    fn bury(&mut self, i: usize) {
        let (name, handle) = (self.lent.name[i].get(), self.lent.handle[i].get());
        self.discard(name, handle);
        self.lent.name[i].set(0);
        self.lent.handle[i].set(0);
    }

    pub fn next_grave(&mut self) -> Option<u32> {
        let name = self.book.graves.pop_front();
        self.settle();
        name
    }

    /// The first handles that died, up to `out`'s length.
    pub fn take_dying(&mut self, out: &mut [u64]) -> usize {
        let n = out.len().min(self.book.dying.len());
        for (to, handle) in out.iter_mut().zip(self.book.dying.drain(..n)) {
            *to = handle;
        }
        self.settle();
        n
    }

    // ---- for a check ----

    /// Empties the registry and hands back what it held. The serials run on, since readers elsewhere compare them.
    pub fn set_aside(&mut self) -> SetAside {
        self.take_inbox();
        let (columns, serial) = (Lent::new(), self.book.table.table_serial);
        columns.copy_columns(&self.lent);
        self.lent.copy_columns(&Lent::new());
        let book = core::mem::replace(&mut self.book, Book::new());
        self.book.table.table_serial = serial.wrapping_add(1);
        let mask_landed = self.head().mask_landed.get();
        self.head().mask_landed.set(0);
        self.settle();
        SetAside { book, columns, counts: self.head().counts.all().map(Cell::get).collect(), mask_landed }
    }

    pub fn put_back(&mut self, had: SetAside) {
        let serial = self.book.table.table_serial;
        self.head().inbox.set(0);
        self.lent.copy_columns(&had.columns);
        self.book = had.book;
        self.book.table.table_serial = serial.wrapping_add(1);
        for (c, was) in self.head().counts.all().zip(had.counts) {
            c.set(was);
        }
        self.head().mask_landed.set(had.mask_landed);
        self.settle();
    }

    /// Gives a slot an image and handle no upload made.
    pub fn plant(&mut self, i: usize, name: u32, handle: u64) {
        let (had_name, had_handle) = (name != 0, handle != 0);
        self.book.table.has_name[i] = had_name;
        self.book.table.has_handle[i] = had_handle;
        self.lent.name[i].set(name);
        self.lent.handle[i].set(handle);
    }

    /// Has a slot no texture took read as landed, in the lent columns alone; with no colour it reads as free again.
    pub fn show(&self, i: usize, mean: Option<[f32; 3]>) {
        let s = &*self.lent;
        s.name[i].set(u32::from(mean.is_some()));
        self.write_mean(i, mean);
        s.state[i].set(if mean.is_some() { STATE_RESIDENT } else { STATE_FREE });
    }

    pub fn rewind_to(&mut self, mark: usize) -> bool {
        let ok = self.book.table.rewind_to(mark);
        self.settle();
        ok
    }

    /// The queues by number, for a check to read: graves, dying, sampler, cycling, coverage, stream, busy, rippling.
    pub fn listed(&self, which: usize, mut each: impl FnMut(u64)) {
        let b = &self.book;
        match which {
            0 => b.graves.iter().for_each(|n| each(u64::from(*n))),
            1 => b.dying.iter().for_each(|h| each(*h)),
            2 => b.sampler.iter().for_each(|i| each(*i as u64)),
            3 => b.cycling.iter().for_each(|i| each(*i as u64)),
            4 => b.coverage.slots().iter().for_each(|i| each(*i as u64)),
            5 => b.stream.iter().for_each(|id| each(u64::from(*id))),
            6 => b.busy.iter().for_each(|e| {
                each(u64::from(e.id) << 32 | u64::from(e.revision));
                each(e.due_ms as u64);
            }),
            7 => b.rippling.iter().for_each(|i| each(*i as u64)),
            _ => {}
        }
    }
}
