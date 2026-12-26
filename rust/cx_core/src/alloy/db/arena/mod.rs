//! The arena of model-space meshes: every distinct mesh is on the device once, and all that draw it name its range.
//!
//! This is what the arena decides, with no device, lock or thread in it. Its owner (`cx_alloy::arena`) holds one behind
//! a lock, and lends [`shared::Head`] and its rows to those who read without it.
//!
//! A range is a seat of [`ArenaBook`], which holds who is alive, the holders, the generations, the content index and
//! the places on their way; what a range is made of is beside it, by seat. A range is found by content, so one mesh in
//! two models is one range. Its vertices are in the store of its format and its up to three index runs in the one all
//! formats share.
//!
//! A freed range's places are parked with the submit that may still draw them ([`Arena::drain`]) and go back to their
//! blocks once the device says that it has passed ([`Arena::passed`]).
//!
//! A range's id is its seat and the seat's generation. An id that outlived its range names nothing: what is asked with it
//! is refused, and counted where it would have changed something. A seat that has had its last generation is given up.

use alloc::vec;
use alloc::vec::Vec;
use core::sync::atomic::Ordering::{Relaxed, Release};

use super::mesh_arena::{ArenaBook, LAST_GENERATION, ParkedPlacement, RELEASE_NOT_LIVE, RELEASE_OVER, RELEASE_ZERO};
use layout::{Bound, FORMATS, Fmt, Mesh, dist2, sqrt};
use shared::{Row, Seen, Shared};
use shortcuts::{At, Key, Shortcuts};
use store::{Growth, Place, Space, Store};

pub mod layout;
mod levels;
pub mod mirror;
mod offers;
mod pump;
mod read;
pub mod shared;
pub mod shortcuts;
pub mod store;
#[cfg(test)]
mod tests;

pub use levels::LodJob;
pub use pump::{DYN, Grown, INDICES};
pub use read::{Counts, Parts, Shape, Sums, Words};

/// Stores with work for the device, a bit each.
pub type DirtyStores = u32;

/// Vertices one format may hold: 1.5 GiB of static ones, backed as they come. Heavy city areas of 8M triangles fit.
const MAX_VERTS: u64 = 1 << 25;
/// Vertices past which the models of areas left behind are let go.
const SOFT_VERTS: u64 = 1 << 23;
const MAX_INDICES: u64 = 128 << 20;
const SOFT_INDICES: u64 = 64 << 20;
/// 25 MiB of static vertices, and 8 MiB of indices.
const VERT_PAGE: u32 = 19;
const INDEX_PAGE: u32 = 22;
/// A buffer doubles up to its step and grows by it from there: on an 8 GiB GPU a doubling of hundreds of MiB finds no room.
const VERT_GROWTH: Growth = Growth { first: 1 << 17, step: 1 << 21 };
const INDEX_GROWTH: Growth = Growth { first: 1 << 19, step: 16 << 20 };
/// What a 16-bit index reaches. The engine counts a mesh's vertices in 16 bits, so no model file gets there.
const MAX_MESH_VERTS: usize = 65536;
/// Bits of an id that are the seat; those above are its generation.
pub const SEAT_BITS: u32 = 20;
const SEAT_MASK: i32 = (1 << SEAT_BITS) - 1;
pub use super::mesh_arena::MAX_RANGES;
const _: () = assert!(MAX_RANGES == 1 << SEAT_BITS && LAST_GENERATION < (1 << (31 - SEAT_BITS)) - 1);
/// Keeps the charter's own content keys apart from those of meshes: the two are hashed differently.
const CHARTED: u64 = 0x6368_6172_7465_6400;

/// Why a mesh has no range.
#[repr(u8)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Refusal {
    #[default]
    None,
    Empty,
    TooManyVerts,
    Section,
    Elements,
    Table,
    /// Refused before, and nothing was given back since.
    Again,
    NoBlock,
}
pub const REFUSALS: usize = Refusal::NoBlock as usize + 1;

/// One index run.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Run {
    pub first: usize,
    pub count: usize,
    /// For a leaf-card level, how much a draw must add in opacity to show a share of the cards; 0 for a plain one.
    pub gain: u8,
    place: Place,
}

/// A run of indices to file, and its gain.
#[derive(Clone, Copy, Default)]
pub struct RunIn<'a> {
    pub indices: &'a [u16],
    pub gain: u8,
}

#[derive(Default)]
struct Range {
    fmt: Fmt,
    base: usize,
    verts: usize,
    place: Place,
    runs: [Run; 3],
    bound: Bound,
    /// [`Mesh::room`] of a mesh the charter may ask for, whose levels it cuts anew; empty for one on its own.
    room: Vec<f32>,
    /// The charter's own output.
    charted: bool,
    offered: bool,
    /// A part the bake may take draws it.
    bake: bool,
    /// A static batch draws it: levels that come late are told to the batches.
    fixed: bool,
    /// Meshes with a shortcut to it, or that had one. The first is a moving range's own.
    keys: Vec<Key>,
}

impl Range {
    fn offerable(&self) -> bool {
        self.bake && !self.charted && !self.offered && !self.fmt.skinned() && self.runs[0].count >= 3 && self.verts > 0
    }
    fn indices(&self) -> i64 {
        self.runs.iter().map(|r| r.count as i64).sum()
    }
}

/// Smaller limits, for checks.
#[derive(Clone, Copy, Default)]
pub struct Caps {
    pub verts: Option<u32>,
    pub indices: Option<u32>,
    pub ranges: Option<u32>,
}

/// What a look for a mesh found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Found {
    /// Its range, with one more holder.
    Range(i32),
    Refused(Refusal),
    /// Not here yet: file it.
    Not,
}

/// The range just filed, or why there is none.
pub type Filed = Result<i32, Refusal>;

pub struct Arena<S> {
    book: ArenaBook,
    ranges: Vec<Range>,
    verts: [Store<f32, S>; FORMATS],
    indices: Store<u16, S>,
    shortcuts: Shortcuts,
    levels: levels::Levels,
    device: pump::Device,
    shared: Shared,
    /// The device refused an ask. The next pump turns that into `ask_again`, and the drain after it asks again for all that
    /// waits: once a frame, however often one drains.
    ask_refused: bool,
    ask_again: bool,
    live: Live,
    pub counts: Counts,
    pub caps: Caps,
}

/// What ranges with holders take, which says when to let models go: a free counts at once, not when its submit has passed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Live {
    pub indices: i64,
    pub verts: [i64; FORMATS],
}

fn vert_stores<S: Space>(caps: Caps) -> [Store<f32, S>; FORMATS] {
    let cap = caps.verts.map_or(MAX_VERTS, u64::from);
    layout::STRIDE.map(|stride| Store::new(stride, VERT_PAGE, cap, VERT_GROWTH))
}
fn index_store<S: Space>(caps: Caps) -> Store<u16, S> {
    Store::new(1, INDEX_PAGE, caps.indices.map_or(MAX_INDICES, u64::from), INDEX_GROWTH)
}

impl<S: Space> Default for Arena<S> {
    fn default() -> Self {
        let caps = Caps::default();
        Self {
            book: ArenaBook::new(),
            ranges: vec![],
            verts: vert_stores(caps),
            indices: index_store(caps),
            shortcuts: Shortcuts::default(),
            levels: levels::Levels::default(),
            device: pump::Device::default(),
            shared: Shared::default(),
            ask_refused: false,
            ask_again: false,
            live: Live::default(),
            counts: Counts::default(),
            caps,
        }
    }
}

impl<S: Space> Arena<S> {
    /// What readers are lent. It stays where it is for as long as the arena lives.
    pub fn shared(&self) -> &Shared {
        &self.shared
    }

    // ---- who is who ----

    /// The seat of a range that is alive.
    fn seat(&self, range: i32) -> Option<usize> {
        let i = (range & SEAT_MASK) as usize;
        (range > 0 && self.book.is_live(i) && self.id(i) == range).then_some(i)
    }
    /// The same for a call that changes something, which counts an id that outlived its range.
    fn seat_or_count(&mut self, range: i32) -> Option<usize> {
        let seat = self.seat(range);
        self.counts.stale += i32::from(seat.is_none() && range > 0);
        seat
    }
    fn id(&self, seat: usize) -> i32 {
        seat as i32 | (self.book.gen_of(seat) << SEAT_BITS) as i32
    }
    fn where_is(&self, seat: usize) -> At {
        At { seat: seat as u32, generation: self.book.gen_of(seat) }
    }
    /// The seat, if its tenant is still the one of `at`.
    fn still(&self, at: At) -> Option<usize> {
        let i = at.seat as usize;
        (self.book.is_live(i) && self.book.gen_of(i) == at.generation).then_some(i)
    }
    /// Which mesh a seat holds: its content, and the generation in the top bits.
    fn sig(&self, seat: usize) -> u64 {
        self.book.content_of(seat) ^ u64::from(self.book.gen_of(seat)) << 48
    }

    // ---- the published rows ----

    fn write_row(&self, seat: usize) {
        let row: &Row = self.shared.row_made(seat);
        if !self.book.is_live(seat) {
            row.write(&Seen::default());
            return;
        }
        let r = &self.ranges[seat];
        row.write(&Seen {
            id: self.id(seat) as u32,
            base: r.base as i32,
            count: r.runs.map(|r| r.count as i32),
            first: r.runs.map(|r| r.first as i32),
            gain: [1, 2].map(|k| if r.runs[k].count > 0 { r.runs[k].gain } else { 0 }),
            fmt: r.fmt,
            fixed: r.fixed,
            sig: self.sig(seat),
            bound: r.bound,
        });
    }
    fn publish(&self, seat: usize) {
        self.write_row(seat);
        self.shared.epoch.fetch_add(1, Release);
    }
    fn publish_all(&self) {
        for seat in 1..self.book.high() {
            self.write_row(seat);
        }
        self.shared.epoch.fetch_add(1, Release);
    }

    // ---- holders ----

    fn count_live(&mut self, seat: usize, sign: i64) {
        let r = &self.ranges[seat];
        self.live.verts[r.fmt as usize] += sign * r.verts as i64;
        self.live.indices += sign * r.indices();
    }
    fn vert_bytes(&self, seat: usize) -> i64 {
        (self.ranges[seat].verts * self.ranges[seat].fmt.stride() * size_of::<f32>()) as i64
    }

    fn hold(&mut self, seat: usize) -> bool {
        let first = self.book.refs_of(seat) == 0;
        if !self.book.add_ref(seat) {
            return false;
        }
        if first {
            self.count_live(seat, 1);
        }
        self.counts.unshared += self.vert_bytes(seat);
        true
    }
    /// One more holder, and `key` is one of those that lead here.
    fn take(&mut self, seat: usize, key: &mut Key) -> i32 {
        if self.hold(seat) {
            *key = self.shortcuts.known(*key);
            self.list(seat, *key);
            self.shortcuts.set(*key, self.where_is(seat));
        }
        self.id(seat)
    }
    fn list(&mut self, seat: usize, key: Key) {
        if !self.ranges[seat].keys.contains(&key) {
            self.ranges[seat].keys.push(key);
            self.shortcuts.listed(key);
        }
    }

    /// One more holder of `range`.
    pub fn add_ref(&mut self, range: i32) {
        if let Some(seat) = self.seat_or_count(range) {
            self.hold(seat);
        }
    }

    /// One fewer. The last one's range goes with the next [`Self::drain`]. False when it had none left to let go.
    pub fn release(&mut self, range: i32) -> bool {
        let Some(seat) = self.seat_or_count(range) else { return true };
        let was = self.book.release(seat);
        self.note_pending();
        if was == RELEASE_OVER || was == RELEASE_NOT_LIVE {
            return was != RELEASE_OVER;
        }
        if was == RELEASE_ZERO {
            self.count_live(seat, -1);
        }
        self.counts.unshared -= self.vert_bytes(seat);
        true
    }

    /// Whether a [`Self::drain`] has work: ranges let go, or an ask the device refused, which is made again.
    fn note_pending(&self) {
        let n = self.book.pending_free_len().max(usize::from(self.ask_again));
        self.shared.pending.store(n as i32, Release);
    }

    // ---- a mesh comes ----

    pub fn refuse(&mut self, why: Refusal) -> Refusal {
        self.counts.refused[why as usize] += 1;
        why
    }

    /// The range `key` leads to, with one more holder.
    pub fn again(&mut self, key: &mut Key, skinned: bool) -> Option<i32> {
        let at = self.shortcuts.at(*key)?;
        let Some(seat) = self.still(at) else {
            self.shortcuts.unmap(*key);
            return None;
        };
        // the same mesh drawn with and without its bones is two ranges
        (self.ranges[seat].fmt.skinned() == skinned).then(|| self.take(seat, key))
    }

    /// Whether a mesh of this many vertices and indices could ever be held. `refused_at` is what [`Self::file`] left with it.
    pub fn check(&mut self, verts: usize, indices: usize, refused_at: i32) -> Result<(), Refusal> {
        let why = if indices < 3 || verts == 0 {
            Refusal::Empty
        } else if verts > MAX_MESH_VERTS {
            Refusal::TooManyVerts
        } else if refused_at == self.reclaim_epoch() {
            Refusal::Again
        } else {
            return Ok(());
        };
        Err(self.refuse(why))
    }
    pub fn reclaim_epoch(&self) -> i32 {
        self.shared.reclaim_epoch.load(Relaxed)
    }

    /// The range that holds this content, with one more holder.
    pub fn same(&mut self, content: (u64, u64), verts: usize, indices: usize, key: &mut Key) -> Option<i32> {
        let seat = self.book.lookup_content(content.0, content.1, verts as u32, indices as u32) as usize;
        (seat != 0).then(|| self.take(seat, key))
    }

    /// Files `mesh`, whose content is `content` and whose index runs are `runs`. Where it is refused for room, the answer
    /// stands until [`Self::reclaim_epoch`] moves.
    /// With `later`, its levels wait to be cut ([`Self::next_job`]).
    pub fn file(&mut self, mesh: &Mesh<'_>, content: (u64, u64), runs: [RunIn<'_>; 3], later: bool, key: &mut Key) -> Filed {
        // another thread may have filed the same content while this one ordered the indices
        if let Some(r) = self.same(content, mesh.positions.len(), mesh.indices.len(), key) {
            return Ok(r);
        }
        let seat = self.build(mesh, content, runs, key)?;
        self.shortcuts.set(*key, self.where_is(seat));
        if later {
            self.levels.waiting.push_back(LodJob::new(self.where_is(seat), mesh, runs[0].indices));
        }
        Ok(self.id(seat))
    }

    /// A range of its own for `mesh`, whose vertices one instance moves: found by `unique`, so none other is given it.
    pub fn moving(&mut self, mesh: &Mesh<'_>, unique: u64, key: &mut Key) -> Filed {
        let seat = self.book.lookup_key(unique) as usize;
        if seat != 0 {
            if self.ranges[seat].keys.first() == Some(key) {
                self.hold(seat);
                return Ok(self.id(seat));
            }
            // a part's number has gone to a part of another model
            self.counts.rebuilt += 1;
        }
        self.check(mesh.positions.len(), mesh.indices.len(), 0)?;
        let indices: Vec<u16> = mesh.indices.iter().map(|i| *i as u16).collect();
        let seat = self.build(mesh, (unique, 0), [RunIn { indices: &indices, gain: 0 }, RunIn::default(), RunIn::default()], key)?;
        Ok(self.id(seat))
    }

    fn build(&mut self, mesh: &Mesh<'_>, content: (u64, u64), runs: [RunIn<'_>; 3], key: &mut Key) -> Result<usize, Refusal> {
        let (verts, fmt) = (mesh.positions.len(), mesh.fmt());
        let (seat, place, base) = self.seat_for(fmt, verts)?;
        if mesh.normals.len() >= verts {
            self.counts.welded += 1;
        } else {
            self.counts.no_normals += 1;
        }
        let (stride, store) = (fmt.stride(), &mut self.verts[fmt as usize]);
        let mut i = 0;
        while i < verts {
            for out in store.mirror.segment_mut(base + i, (verts - i) * stride).chunks_exact_mut(stride) {
                mesh.write_vertex(i, fmt, out);
                i += 1;
            }
        }
        self.ranges[seat] = Range {
            fmt,
            base,
            verts,
            place,
            bound: Bound::of_points(mesh.positions),
            room: if fmt.skinned() { vec![] } else { mesh.whole_room().to_vec() },
            ..Range::default()
        };
        self.finish(seat, content, runs, mesh.indices.len())?;
        *key = self.shortcuts.known(*key);
        self.list(seat, *key);
        Ok(seat)
    }

    /// A range of vertices that are laid out already: the charter's, whose chart UVs split vertices.
    pub fn file_raw(&mut self, content: u64, fmt: Fmt, vertices: &[f32], runs: [RunIn<'_>; 3], box_: ([f32; 3], [f32; 3])) -> Filed {
        let (verts, indices) = (vertices.len() / fmt.stride(), runs[0].indices.len());
        let seat = self.book.lookup_content(content ^ CHARTED, content, verts as u32, indices as u32) as usize;
        if seat != 0 {
            self.hold(seat);
            return Ok(self.id(seat));
        }
        self.check(verts, indices, 0)?;
        let (seat, place, base) = self.seat_for(fmt, verts)?;
        self.verts[fmt as usize].mirror.write(base, vertices);
        let bound = Bound::of_box(box_.0, box_.1);
        self.ranges[seat] = Range {
            fmt,
            base,
            verts,
            place,
            bound: Bound { radius: sqrt(dist2(bound.min, bound.max)) * 0.5, ..bound },
            charted: true,
            offered: true,
            ..Range::default()
        };
        self.finish(seat, (content ^ CHARTED, content), runs, indices)?;
        Ok(self.id(seat))
    }
    /// The same content filed before, with one more holder.
    pub fn same_raw(&mut self, content: u64, verts: usize, indices: usize) -> Option<i32> {
        // a miss is counted where the content is filed
        let counted = self.book.collisions;
        let seat = self.book.lookup_content(content ^ CHARTED, content, verts as u32, indices as u32) as usize;
        self.book.collisions = counted;
        (seat != 0).then(|| {
            self.hold(seat);
            self.id(seat)
        })
    }

    /// A seat, and room for `verts` vertices, backed here.
    fn seat_for(&mut self, fmt: Fmt, verts: usize) -> Result<(usize, Place, usize), Refusal> {
        let store = &mut self.verts[fmt as usize];
        let Some((place, base)) = store.place(verts) else {
            let why = if store.has_space() { Refusal::Section } else { Refusal::NoBlock };
            return Err(self.refuse(why));
        };
        let Some(seat) = self.new_seat() else {
            self.verts[fmt as usize].unplace(place);
            return Err(self.refuse(Refusal::Table));
        };
        self.verts[fmt as usize].back(base + verts);
        Ok((seat, place, base))
    }
    fn new_seat(&mut self) -> Option<usize> {
        let most = self.caps.ranges.map_or(usize::MAX, |n| n as usize);
        if self.book.high() > most && self.book.live_count() >= most {
            return None;
        }
        let seat = self.book.alloc_slot() as usize;
        if seat == 0 {
            return None;
        }
        if self.ranges.len() <= seat {
            self.ranges.resize_with(seat + 1, Range::default);
        }
        Some(seat)
    }

    /// Places the runs of a range whose vertices are in the mirror, and files it.
    fn finish(&mut self, seat: usize, content: (u64, u64), runs: [RunIn<'_>; 3], indices: usize) -> Result<(), Refusal> {
        let Some(full) = self.place_run(runs[0]) else {
            let r = core::mem::take(&mut self.ranges[seat]);
            self.verts[r.fmt as usize].unplace(r.place);
            self.book.abort_slot(seat);
            let why = if self.indices.has_space() { Refusal::Elements } else { Refusal::NoBlock };
            return Err(self.refuse(why));
        };
        let (fmt, base, verts) = (self.ranges[seat].fmt, self.ranges[seat].base, self.ranges[seat].verts);
        // only now: a refused mesh leaves nothing to send
        self.verts[fmt as usize].placed(base, verts);
        self.ranges[seat].runs = [full, self.place_level(runs[1]), self.place_level(runs[2])];
        self.keep_refused(seat, [runs[1], runs[2]]);
        self.book.commit_content(seat, content.0, content.1, verts as u32, indices as u32);
        self.count_live(seat, 1);
        self.counts.acquired += 1;
        self.counts.unshared += self.vert_bytes(seat);
        self.publish(seat);
        Ok(())
    }
    /// `None` where there is no room, or nothing to place.
    fn place_run(&mut self, run: RunIn<'_>) -> Option<Run> {
        let count = run.indices.len();
        let (place, first) = self.indices.place(count)?;
        self.indices.back(first + count);
        self.indices.mirror.write(first, run.indices);
        self.indices.placed(first, count);
        Some(Run { first, count, gain: run.gain, place })
    }
    /// A mesh whose level finds no room draws the one before it.
    fn place_level(&mut self, run: RunIn<'_>) -> Run {
        self.place_run(run).unwrap_or(Run { gain: run.gain, ..Run::default() })
    }

    // ---- a mesh goes ----

    /// The mesh of `key` leaves memory. The holders its range has all the same, when no other mesh leads to it: it was let
    /// go too early.
    pub fn forget(&mut self, key: Key) -> Option<u32> {
        let seat = self.forget_mesh(key)?;
        let refs = self.book.refs_of(seat);
        let held = self.ranges[seat].keys.is_empty() && refs > 0;
        self.counts.held_past_eviction += i32::from(held);
        held.then_some(refs)
    }
    /// The same of a mesh whose holders are nobody's concern. The seat it led to, if that is still its range's.
    pub fn forget_mesh(&mut self, key: Key) -> Option<usize> {
        let at = self.shortcuts.unmap(key)?;
        let seat = self.still(at)?;
        self.unlist(seat, key);
        Some(seat)
    }
    /// Whether the mesh of `key` has a way here.
    pub fn leads(&self, key: Key) -> bool {
        self.shortcuts.at(key).is_some()
    }
    fn unlist(&mut self, seat: usize, key: Key) {
        if let Some(k) = self.ranges[seat].keys.iter().position(|k| *k == key) {
            self.ranges[seat].keys.remove(k);
            self.shortcuts.unlisted(key);
        }
    }

    /// Frees the ranges nobody holds. Their places wait for `stamp`, the submit that may still draw them, or go back at
    /// once with a stamp below zero. An answer is an ask: the device is to call [`Self::passed`] with it once `stamp`
    /// has passed, and this is to be called again for the rest.
    pub fn drain(&mut self, stamp: i64) -> Option<i32> {
        let mut one = [0];
        while self.book.drain_frees(&mut one) == 1 {
            let seat = one[0] as usize;
            let r = core::mem::take(&mut self.ranges[seat]);
            if r.offerable() {
                self.shared.unoffered.fetch_sub(1, Relaxed);
            }
            let f = &self.book.flight;
            let stamp = if f.by_hand() { f.now_stamp() } else { stamp };
            let [full, one, two] = r.runs.map(|r| r.place.0);
            let parked = self.book.flight.park(stamp, r.fmt as u8, r.place.0, full, one, two);
            if parked.immediate != 0 {
                self.give_back(r.fmt, [r.place.0, full, one, two]);
            }
            for key in r.keys {
                if self.shortcuts.at(key).is_some_and(|at| at.seat as usize == seat) {
                    self.shortcuts.unmap(key);
                }
                self.shortcuts.unlisted(key);
            }
            self.counts.freed += 1;
            self.publish(seat);
            if parked.need_ask != 0 {
                self.shared.pending.store(self.book.pending_free_len() as i32, Relaxed);
                return Some(parked.ask_gen);
            }
        }
        self.shared.pending.store(0, Relaxed);
        let again = core::mem::take(&mut self.ask_again) && stamp >= 0;
        if again { self.book.flight.ask_again(stamp) } else { None }
    }

    /// The device's answer to an ask: its submit has passed, or (`ran` false) it could not be asked. That says nothing of
    /// the submit, so the places wait on, and the next frame asks again. A device that has gone gives them back through
    /// [`Self::lost`].
    pub fn passed(&mut self, ask: i32, ran: bool) {
        let mut stamp = 0;
        if self.book.flight.resolve_ask(ask, ran, &mut stamp) {
            if ran {
                self.give_back_up_to(stamp);
            } else {
                self.ask_refused = true;
            }
        }
    }
    /// Nothing that was recorded is on its way.
    fn give_back_all(&mut self) {
        self.give_back_up_to(i64::MAX);
        self.book.flight.clear_asks();
        (self.ask_refused, self.ask_again) = (false, false);
    }
    fn give_back_up_to(&mut self, done: i64) {
        let mut some = [ParkedPlacement { stamp: 0, va: 0, ia0: 0, ia1: 0, ia2: 0, fmt: 0, _pad: [0; 7] }; 64];
        loop {
            let n = self.book.flight.reclaim_up_to(done, &mut some);
            if n == 0 {
                return;
            }
            for p in &some[..n] {
                self.give_back(Fmt::of(p.fmt), [p.va, p.ia0, p.ia1, p.ia2]);
            }
        }
    }
    fn give_back(&mut self, fmt: Fmt, places: [u64; 4]) {
        if places == [0; 4] {
            return;
        }
        self.verts[fmt as usize].unplace(Place(places[0]));
        for run in &places[1..] {
            self.indices.unplace(Place(*run));
        }
        self.shared.reclaim_epoch.fetch_add(1, Relaxed);
    }

    /// Places on their way.
    pub fn parked(&self) -> usize {
        self.book.flight.parked_len()
    }
    /// At an area's edge, after a [`Self::drain`]. The bytes of host memory let go; `None` when places still wait, and the
    /// device is to be waited for first. `done` is then the last submit that has passed, or `i64::MAX` when no list is
    /// being recorded: one that is may name what was let go while it was, and goes out later.
    pub fn edge(&mut self, done: Option<i64>) -> Option<i64> {
        match done {
            Some(i64::MAX) => self.give_back_all(),
            Some(done) => self.give_back_up_to(done),
            None if self.parked() > 0 => return None,
            None => {}
        }
        Some(self.trim())
    }
    fn trim(&mut self) -> i64 {
        let (mut ends, mut last) = ([0; FORMATS], 0);
        for seat in (1..self.book.high()).filter(|s| self.book.is_live(*s)) {
            let r = &self.ranges[seat];
            let end = &mut ends[r.fmt as usize];
            *end = (*end).max(r.base + r.verts);
            last = r.runs.iter().filter(|r| r.count > 0).fold(last, |last, r| last.max(r.first + r.count));
        }
        let vertices: i64 = self.verts.iter_mut().zip(ends).map(|(s, end)| s.trim(end)).sum();
        self.indices.trim(last) + vertices
    }

    /// Back to an empty session. Not while anything is held: the number of holders is the answer then.
    pub fn reset(&mut self) -> Result<(), u64> {
        if self.book.total_refs() > 0 {
            return Err(self.book.total_refs());
        }
        let high = self.book.high();
        self.book.reset();
        self.ranges.clear();
        self.shortcuts.clear();
        self.levels = levels::Levels::default();
        // the device's buffers stay, for what comes next
        let buffers = self.verts.each_ref().map(|s| s.buffer);
        self.verts = vert_stores(self.caps);
        self.verts.iter_mut().zip(buffers).for_each(|(s, b)| s.buffer = b);
        let buffer = self.indices.buffer;
        self.indices = index_store(self.caps);
        self.indices.buffer = buffer;
        self.live = Live::default();
        self.counts = self.counts.of_moving();
        for seat in 1..high {
            self.write_row(seat);
        }
        let s = &self.shared;
        s.unoffered.store(0, Relaxed);
        s.pending.store(0, Relaxed);
        for n in [&s.epoch, &s.reclaim_epoch, &s.lod_epoch, &s.static_lod_epoch] {
            n.fetch_add(1, Relaxed);
        }
        s.resident.iter().for_each(|r| r.store(0, Relaxed));
        Ok(())
    }

    // ---- how full ----

    /// Whether live ranges leave less than one part in `share` of what is to be used free.
    pub fn short(&self, share: i64) -> bool {
        share > 0 && self.any_past(|cap| cap - cap / share)
    }
    /// Whether they take more than one part in `share` of it.
    pub fn above_share(&self, share: i64) -> bool {
        share > 0 && self.any_past(|cap| cap / share)
    }
    fn any_past(&self, limit: impl Fn(i64) -> i64) -> bool {
        self.live.indices > limit(self.indices.cap.min(SOFT_INDICES) as i64)
            || (0..FORMATS).any(|f| self.live.verts[f] > limit(self.verts[f].cap.min(SOFT_VERTS) as i64))
    }
    pub fn live(&self) -> Live {
        self.live
    }
}
