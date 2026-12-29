//! One store of the arena: the host's copy of a device buffer, the block that places elements in it, how far the
//! placements reach, and the spans the next pump sends.

use super::mirror::Mirror;
use crate::graphics::dirty_spans::DirtySpans;

/// What places elements: a free list over a number of them, and no memory.
pub trait Space: Sized {
    /// One over `size` elements; `None` when there is none to be had.
    fn make(size: u64) -> Option<Self>;
    /// Room for `n`: a handle that is never 0, and the first element.
    fn place(&mut self, n: u32) -> Option<(u64, u32)>;
    /// Gives a place back, once.
    fn free(&mut self, handle: u64);
    /// Elements placed.
    fn used(&self) -> u64;
}

/// A place in a store: its handle, 0 for none.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Place(pub u64);

/// How a store's host copy and its device buffer grow, in records.
#[derive(Clone, Copy)]
pub struct Growth {
    pub first: usize,
    /// Doubles up to here, then grows by it.
    pub step: usize,
}

/// The device's copy of a store.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Buffer {
    /// 0 for none.
    pub id: u32,
    /// Records it has room for.
    pub capacity: usize,
    /// It was sent something: until then nothing of it can draw.
    pub filled: bool,
    /// It was reserved whole and is given memory from the front: it is never made again, and what was sent stays.
    pub grows: bool,
}

pub struct Store<T, S> {
    pub mirror: Mirror<T>,
    /// Records the block is made over.
    pub cap: u64,
    growth: Growth,
    space: Option<S>,
    /// No block was to be had: asked once, never again.
    refused: bool,
    /// One past the highest record placed: how far the mirror and the device buffer must cover.
    pub high: usize,
    pub dirty: DirtySpans,
    pub buffer: Buffer,
}

impl<T: Copy + Default, S: Space> Store<T, S> {
    pub fn new(stride: usize, page_shift: u32, cap: u64, growth: Growth) -> Self {
        Self {
            mirror: Mirror::new(stride, page_shift),
            cap,
            growth,
            space: None,
            refused: false,
            high: 0,
            dirty: DirtySpans::new(),
            buffer: Buffer::default(),
        }
    }

    pub fn has_space(&self) -> bool {
        self.space.is_some()
    }
    pub fn used(&self) -> u64 {
        self.space.as_ref().map_or(0, S::used)
    }
    /// Bytes of the elements placed.
    pub fn used_bytes(&self) -> i64 {
        self.used() as i64 * self.record_bytes()
    }
    pub fn record_bytes(&self) -> i64 {
        (self.mirror.stride() * size_of::<T>()) as i64
    }

    /// Room for `n` records. The block is made with the first asked for.
    pub fn place(&mut self, n: usize) -> Option<(Place, usize)> {
        if self.space.is_none() && !self.refused {
            self.space = S::make(self.cap);
            self.refused = self.space.is_none();
        }
        let (handle, at) = self.space.as_mut()?.place(u32::try_from(n).ok().filter(|n| *n > 0)?)?;
        Some((Place(handle), at as usize))
    }
    pub fn unplace(&mut self, at: Place) {
        if let (Some(s), true) = (self.space.as_mut(), at.0 != 0) {
            s.free(at.0);
        }
    }

    /// Backs the first `needed` records. The reservation, which is what the device buffer is made with, grows in steps.
    pub fn back(&mut self, needed: usize) {
        let stride = self.mirror.stride();
        if self.mirror.len() >= needed * stride {
            return;
        }
        let mut cap = match self.mirror.reserved() / stride {
            0 => self.growth.first,
            c => c,
        };
        while cap < needed {
            cap += cap.min(self.growth.step);
        }
        self.mirror.ensure(needed, cap.min(self.cap as usize));
    }

    /// `n` records at `at` hold what the device has not.
    pub fn touch(&mut self, at: usize, n: usize) {
        self.dirty.add(at as i32, (at + n) as i32);
    }
    /// The same, newly placed.
    pub fn placed(&mut self, at: usize, n: usize) {
        self.high = self.high.max(at + n);
        self.touch(at, n);
    }
    /// The device holds nothing of it.
    pub fn all_dirty(&mut self) {
        self.dirty.all(self.high as i32);
    }

    /// Bytes to make a buffer of, or to back a growing one to, when the one there is ends before the last record placed.
    /// A buffer that has to be made again is made with room to spare; one that grows takes what it needs.
    pub fn wants_buffer(&self) -> Option<i64> {
        let bytes = if self.buffer.grows { self.reach() } else { (self.mirror.reserved() * size_of::<T>()) as i64 };
        (self.high > 0 && self.buffer.capacity < self.high).then_some(bytes)
    }
    /// Bytes to the end of the last record placed.
    pub fn reach(&self) -> i64 {
        self.high as i64 * self.record_bytes()
    }
    /// Bytes of every record the block is made over: what a growing buffer reserves.
    pub fn whole(&self) -> i64 {
        self.cap as i64 * self.record_bytes()
    }
    /// The growing buffer `id` has memory for `bytes`. What was sent stays, and the records it now reaches are to be sent.
    pub fn back_buffer(&mut self, id: u32, bytes: i64) {
        let capacity = (bytes / self.record_bytes()) as usize;
        let was = if self.buffer.id == id { self.buffer.capacity } else { 0 };
        self.buffer = Buffer { id, capacity, filled: was > 0 && self.buffer.filled, grows: true };
        if capacity > was && self.high > was {
            self.touch(was, self.high - was);
        }
    }
    /// The device's copy is `id` from here on, of `bytes`. The one before is the answer.
    pub fn give_buffer(&mut self, id: u32, bytes: i64) -> u32 {
        let was = self.buffer.id;
        self.buffer = Buffer { id, capacity: (bytes / self.record_bytes()) as usize, filled: false, grows: false };
        self.all_dirty();
        was
    }

    /// Sends `n` records from `at` on, page by page, until `up(byte offset, bytes)` refuses one.
    pub fn send(&self, at: usize, n: usize, up: &mut impl FnMut(i64, &[u8]) -> bool) -> bool {
        self.mirror.pieces(at, n).all(|(from, piece)| up(from as i64 * self.record_bytes(), bytes_of(piece)))
    }
    /// Sends what is dirty as far as the buffer reaches. A span that is refused stays dirty.
    pub fn send_dirty(&mut self, up: &mut impl FnMut(i64, &[u8]) -> bool) {
        let mut unsent = 0;
        for k in 0..self.dirty.n as usize {
            let (from, to) = (self.dirty.from[k] as usize, (self.dirty.to[k] as usize).min(self.buffer.capacity));
            if to <= from {
                continue;
            }
            if self.send(from, to - from, up) {
                self.buffer.filled = true;
            } else {
                self.dirty.keep(unsent, k);
                unsent += 1;
            }
        }
        self.dirty.cut(unsent as u32);
    }

    /// Lets go of host pages past the first `used` records, and says how many bytes went. A store with writes on their way
    /// keeps all it would send again.
    pub fn trim(&mut self, used: usize) -> i64 {
        if self.dirty.n != 0 || used > self.high {
            return 0;
        }
        let gone = self.mirror.trim(used);
        if gone > 0 {
            self.high = used;
        }
        (gone * size_of::<T>()) as i64
    }
}

/// The memory of `s`, as it is sent. For the elements of the arena's stores, `f32` and `u16`, which have no gaps.
fn bytes_of<T: Copy>(s: &[T]) -> &[u8] {
    // SAFETY: every byte of such an element is initialised, and the slice covers them all.
    unsafe { core::slice::from_raw_parts(s.as_ptr().cast(), size_of_val(s)) }
}
