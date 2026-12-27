//! What the arena says of itself to a reader that takes no lock: one [`Row`] a seat, and the [`Head`].
//!
//! The render thread and the threads that stage for it read rows while the game thread loads and frees meshes. A row is
//! guarded by its own sequence number (a seqlock), so a reader gets one tenant's words or takes them again, never half of each:
//!
//! - The writer holds the arena's lock, so there is one at a time. It makes `seq` odd, puts a release fence after that,
//!   writes the words, and stores the next even `seq` with release.
//! - A reader loads `seq` with acquire, reads the words, puts an acquire fence after them, and loads `seq` again. Two
//!   equal even numbers mean that no write began before its reads ended: had a word come from a later write, the pair
//!   of fences would show the reader that write's odd number at the least.
//!
//! x86-64 gives all of that for plain loads and stores; ARM64 needs the fences, and C# has them (`Volatile.Read`,
//! `Volatile.ReadBarrier`). Every word is an atomic here, so a read beside a write is defined.
//!
//! Rows live in pages that are made once and never move or go, so a pointer into one stays good. Where no page was made
//! yet there is [`Shared`]'s empty one, so a reader always finds a row and asks only whether it is the one it wants.

use alloc::boxed::Box;
use core::sync::atomic::{AtomicI32, AtomicPtr, AtomicU32, AtomicU64, Ordering::Relaxed, fence};
use core::sync::atomic::Ordering::{Acquire, Release};

use super::layout::{Bound, FORMATS, Fmt};

/// Rows a page holds, as a shift.
pub const PAGE_SHIFT: usize = 10;
/// Seats there can be.
pub const MAX_SEATS: usize = 1 << 20;
const PAGES: usize = MAX_SEATS >> PAGE_SHIFT;

/// A static batch draws the range ([`Row::words`]).
pub const STATIC: u32 = 1 << 24;

/// One range as a draw reads it. The first cache line is all a draw takes.
#[repr(C, align(64))]
#[derive(Default)]
pub struct Row {
    seq: AtomicU32,
    /// The tenant's id, 0 for none.
    id: AtomicU32,
    base: AtomicI32,
    count: [AtomicI32; 3],
    first: [AtomicI32; 3],
    /// Gain of level 1, gain of level 2, format, [`STATIC`]: a byte each from the lowest.
    words: AtomicU32,
    sig: AtomicU64,
    _hot: [u32; 4],
    bound: [AtomicU32; 10],
}

/// What a [`Row`] says.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Seen {
    pub id: u32,
    pub base: i32,
    pub count: [i32; 3],
    /// First index of each run.
    pub first: [i32; 3],
    pub gain: [u8; 2],
    pub fmt: Fmt,
    pub fixed: bool,
    pub sig: u64,
    pub bound: Bound,
}

/// What a draw takes of a [`Row`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Runs {
    pub base: i32,
    pub count: [i32; 3],
    pub first: [i32; 3],
    pub gain: [u8; 2],
    pub fixed: bool,
    pub sig: u64,
}

impl Runs {
    /// The run of level `lod`, or of the finest there is below it, and which that is. Not one that draws a share of its cards.
    #[inline]
    pub fn at(&self, lod: i32) -> (i32, i32, i32) {
        let k = if lod >= 2 && self.count[2] > 0 && self.gain[1] == 0 {
            2
        } else if lod >= 1 && self.count[1] > 0 && self.gain[0] == 0 {
            1
        } else {
            0
        };
        (self.count[k], self.first[k], k as i32)
    }
}

impl Row {
    /// Under the arena's lock.
    pub fn write(&self, v: &Seen) {
        let seq = self.seq.load(Relaxed);
        self.seq.store(seq.wrapping_add(1), Relaxed);
        fence(Release);
        self.id.store(v.id, Relaxed);
        self.base.store(v.base, Relaxed);
        for k in 0..3 {
            self.count[k].store(v.count[k], Relaxed);
            self.first[k].store(v.first[k], Relaxed);
        }
        let fixed = if v.fixed { STATIC } else { 0 };
        self.words.store(u32::from_le_bytes([v.gain[0], v.gain[1], v.fmt as u8, 0]) | fixed, Relaxed);
        self.sig.store(v.sig, Relaxed);
        let b = &v.bound;
        for (to, x) in self.bound.iter().zip(b.min.iter().chain(&b.max).chain(&b.center).chain([&b.radius])) {
            to.store(x.to_bits(), Relaxed);
        }
        self.seq.store(seq.wrapping_add(2), Release);
    }

    /// The format of the range `id`, or the plain one when nobody has it any more.
    #[inline]
    pub fn format(&self, id: u32) -> Fmt {
        loop {
            let seq = self.seq.load(Acquire);
            let (at, words) = (self.id.load(Relaxed), self.words.load(Relaxed));
            fence(Acquire);
            if seq & 1 == 0 && self.seq.load(Relaxed) == seq {
                return if at == id { Fmt::of(words.to_le_bytes()[2]) } else { Fmt::default() };
            }
            core::hint::spin_loop();
        }
    }

    /// What a draw of the range `id` takes, or `None` when nobody has it any more.
    #[inline]
    pub fn draw(&self, id: u32) -> Option<Runs> {
        loop {
            let seq = self.seq.load(Acquire);
            let at = self.id.load(Relaxed);
            let [g1, g2, _, flags] = self.words.load(Relaxed).to_le_bytes();
            let v = Runs {
                base: self.base.load(Relaxed),
                count: core::array::from_fn(|k| self.count[k].load(Relaxed)),
                first: core::array::from_fn(|k| self.first[k].load(Relaxed)),
                gain: [g1, g2],
                fixed: flags != 0,
                sig: self.sig.load(Relaxed),
            };
            fence(Acquire);
            if seq & 1 == 0 && self.seq.load(Relaxed) == seq {
                return (at == id && id != 0).then_some(v);
            }
            core::hint::spin_loop();
        }
    }

    /// As C# reads it: `None` while a write is on.
    pub fn read(&self) -> Option<Seen> {
        let seq = self.seq.load(Acquire);
        if seq & 1 != 0 {
            return None;
        }
        let [g1, g2, fmt, flags] = self.words.load(Relaxed).to_le_bytes();
        let f = |k: usize| f32::from_bits(self.bound[k].load(Relaxed));
        let v = Seen {
            id: self.id.load(Relaxed),
            base: self.base.load(Relaxed),
            count: core::array::from_fn(|k| self.count[k].load(Relaxed)),
            first: core::array::from_fn(|k| self.first[k].load(Relaxed)),
            gain: [g1, g2],
            fmt: Fmt::of(fmt),
            fixed: flags != 0,
            sig: self.sig.load(Relaxed),
            bound: Bound { min: [f(0), f(1), f(2)], max: [f(3), f(4), f(5)], center: [f(6), f(7), f(8)], radius: f(9) },
        };
        fence(Acquire);
        (self.seq.load(Relaxed) == seq).then_some(v)
    }
}

/// The arena's own words and the way to the rows.
#[repr(C)]
pub struct Head {
    /// Moves with anything that changes what a draw is told.
    pub epoch: AtomicI32,
    /// Moves when a place is free again: a mesh refused for room is not looked at before.
    pub reclaim_epoch: AtomicI32,
    /// Moves when LOD levels arrive.
    pub lod_epoch: AtomicI32,
    /// Moves when they arrive for a range a static batch draws.
    pub static_lod_epoch: AtomicI32,
    /// Ranges the charter may still be offered.
    pub unoffered: AtomicI32,
    /// Ranges let go and not collected yet.
    pub pending: AtomicI32,
    /// By format: vertices and indices are on the device.
    pub resident: [AtomicU32; FORMATS],
    /// Which device the buffers are on; 0 for none.
    pub device: AtomicU32,
    /// The device's vertex buffers by format, then its index buffer; 0 for none.
    pub buffers: [AtomicU32; FORMATS + 1],
    /// Never null.
    pages: [AtomicPtr<Row>; PAGES],
}

/// The memory a reader is lent, for as long as the arena lives.
pub struct Shared {
    /// From a box, and freed with this. Kept as a pointer: a box that moves takes back every pointer lent of what it holds.
    head: *mut Head,
    /// The page of nobody, never written: a whole boxed slice, as every page.
    empty: *mut Row,
}

// SAFETY: it owns its pages, which are atomics.
unsafe impl Send for Shared {}
// SAFETY: as above.
unsafe impl Sync for Shared {}

fn page() -> *mut Row {
    // SAFETY: a row is integers that are atomics, for which all zeroes is a value: the default one.
    let page: Box<[Row]> = unsafe { Box::new_zeroed_slice(1 << PAGE_SHIFT).assume_init() };
    Box::into_raw(page).cast()
}

impl Default for Shared {
    fn default() -> Self {
        let empty = page();
        Self {
            empty,
            head: Box::into_raw(Box::new(Head {
                epoch: AtomicI32::new(1),
                reclaim_epoch: AtomicI32::new(1),
                lod_epoch: AtomicI32::new(0),
                static_lod_epoch: AtomicI32::new(0),
                unoffered: AtomicI32::new(0),
                pending: AtomicI32::new(0),
                resident: Default::default(),
                device: AtomicU32::new(0),
                buffers: Default::default(),
                // SAFETY: an atomic pointer has the size and the values of a plain one.
                pages: unsafe { core::mem::transmute::<[*mut Row; PAGES], [AtomicPtr<Row>; PAGES]>([empty; PAGES]) },
            })),
        }
    }
}

impl core::ops::Deref for Shared {
    type Target = Head;
    fn deref(&self) -> &Head {
        // SAFETY: a box's memory, freed with `self` alone, and only ever shared.
        unsafe { &*self.head }
    }
}

impl Head {
    /// Seat `i`'s row, which says nobody until somebody was seated near it.
    pub fn row(&self, i: usize) -> &Row {
        let page = self.pages[(i & (MAX_SEATS - 1)) >> PAGE_SHIFT].load(Acquire);
        // SAFETY: a page is a whole boxed slice of `1 << PAGE_SHIFT` rows, and is freed with the head's owner alone.
        unsafe { &*page.add(i & ((1 << PAGE_SHIFT) - 1)) }
    }

    /// Whether a mesh has the range `id` now. True while its row is being written: only a dead id is told for sure.
    pub fn names(&self, id: u32) -> bool {
        id != 0 && self.row(id as usize).read().is_none_or(|v| v.id == id)
    }
}

impl Shared {
    /// Seat `i`'s row, in a page of its own from here on. Under the arena's lock.
    pub fn row_made(&self, i: usize) -> &Row {
        let slot = &self.pages[i >> PAGE_SHIFT];
        if slot.load(Relaxed) == self.empty {
            slot.store(page(), Release);
        }
        self.row(i)
    }
}

impl Drop for Shared {
    fn drop(&mut self) {
        // SAFETY: the box `default` made, and nobody can hold what it lent past the owner.
        let head = unsafe { Box::from_raw(self.head) };
        let made = head.pages.iter().map(|p| p.load(Relaxed)).filter(|p| *p != self.empty);
        for page in made.chain([self.empty]) {
            // SAFETY: `page` made it from a box of this length, and nobody can hold a row past the owner.
            drop(unsafe { Box::from_raw(core::ptr::slice_from_raw_parts_mut(page, 1 << PAGE_SHIFT)) });
        }
    }
}

const _: () = assert!(size_of::<Row>() == 128 && core::mem::offset_of!(Row, bound) == 64);

#[cfg(test)]
mod tests {
    use super::*;

    fn seen(n: i32) -> Seen {
        let v = [n as f32; 3];
        Seen {
            id: n as u32,
            base: n,
            count: [n; 3],
            first: [n; 3],
            gain: [n as u8; 2],
            fmt: Fmt::of(n as u8 & 3),
            fixed: n & 1 != 0,
            sig: n as u64,
            bound: Bound { min: v, max: v, center: v, radius: n as f32 },
        }
    }

    /// Two threads on one row: whatever a reader gets is one write's, and later reads never go back.
    #[test]
    fn a_reader_beside_the_writer_gets_one_tenant_whole() {
        let shared = Shared::default();
        let row = shared.row_made(5);
        let writes = if cfg!(miri) { 60 } else { 200_000 };
        std::thread::scope(|s| {
            s.spawn(|| (1..=writes).for_each(|n| row.write(&seen(n))));
            for _ in 0..2 {
                s.spawn(|| {
                    let mut last = 0;
                    while last < writes {
                        if let Some(v) = row.read() {
                            assert_eq!(v, seen(v.base), "a torn row");
                            assert!(v.base >= last);
                            last = v.base;
                        }
                        std::thread::yield_now();
                    }
                });
            }
        });
    }

    #[test]
    fn a_row_says_nobody_until_its_seat_is_taken() {
        let shared = Shared::default();
        assert_eq!([3000, MAX_SEATS].map(|i| shared.row(i).read()), [Some(Seen::default()); 2]);
        shared.row_made(3000).write(&seen(9));
        assert_eq!(shared.row(3000).read(), Some(seen(9)));
        assert_eq!(shared.row(100 + (1 << PAGE_SHIFT)).read(), Some(Seen::default()), "the empty page was written");
        assert_eq!([9, 3000, 0].map(|id| shared.names(id)), [false; 3]);
        let id = 3000 | 7 << 20;
        shared.row_made(3000).write(&Seen { id, ..seen(9) });
        assert_eq!([id, 3000, 3000 | 6 << 20, 3001].map(|id| shared.names(id)), [true, false, false, false]);
        let runs = Runs { base: 9, count: [9; 3], first: [9; 3], gain: [9; 2], fixed: true, sig: 9 };
        assert_eq!([id, 3000].map(|id| shared.row(id as usize).draw(id)), [Some(runs), None]);
        assert_eq!(shared.row(0).draw(0), None, "no range is nobody's");
    }

    #[test]
    fn a_level_there_is_not_is_drawn_by_the_finer_one() {
        let runs = |count, gain| Runs { count, first: [10, 20, 30], gain, ..Runs::default() };
        let at = |r: Runs| [0, 1, 2, 3].map(|lod| r.at(lod));
        let (whole, half, fifth) = ((12, 10, 0), (6, 20, 1), (3, 30, 2));
        assert_eq!(at(runs([12, 6, 3], [0; 2])), [whole, half, fifth, fifth]);
        assert_eq!(at(runs([12, 6, 0], [0; 2])), [whole, half, half, half]);
        assert_eq!(at(runs([12, 0, 3], [0; 2])), [whole, whole, fifth, fifth]);
        assert_eq!(at(runs([12, 6, 3], [7, 0])), [whole, whole, fifth, fifth], "a share of the cards");
        assert_eq!(at(runs([12, 6, 3], [7, 7])), [whole; 4]);
    }
}
