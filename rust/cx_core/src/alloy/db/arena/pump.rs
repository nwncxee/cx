//! The one place the device's buffers are filled from: a vertex buffer for each format and an index buffer, brought up to
//! the mirrors once a frame, span by dirty span. A high-water mark would not do, since a mesh placed in a freed gap
//! changes bytes below it.
//!
//! A buffer is made and destroyed by the caller with the arena's lock let go, as making one may evict textures and run
//! work that comes back here; an upload is only a copy and is made under it.
//!
//! Where the device has growing buffers, a store's is reserved once for every record the store may hold, and given memory
//! as records are placed. Elsewhere a buffer that is too short is replaced by a longer one, which is sent everything, and
//! needs room for both at once.

use alloc::vec;
use alloc::vec::Vec;
use core::sync::atomic::Ordering::Release;

use super::layout::{Bound, FORMATS, dist2, extent, sqrt};
use super::store::{Buffer, Space, Store};
use super::{Arena, DirtyStores, Range};
use crate::alloy::db::mesh_arena::DYN_DIRTY_CAP;

/// The bit of [`Arena::pump`]'s answer for ranges whose vertices moved. Those below are the stores, the index store last.
pub const DYN: u32 = 1 << (FORMATS + 1);
/// The index store's number.
pub const INDICES: usize = FORMATS;

pub(super) struct Device {
    /// Which device the buffers are on; 0 for none.
    pub key: u32,
    /// A refused grow is tried again from this frame on, the old buffer drawing until then.
    grow_at: i64,
    said: bool,
    moved: Vec<u32>,
}

impl Default for Device {
    fn default() -> Self {
        Self { key: 0, grow_at: 0, said: false, moved: vec![0; DYN_DIRTY_CAP] }
    }
}

/// What came of a new buffer.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Grown {
    /// To be destroyed: the one before, or the new one where its device is no longer the arena's. 0 for none.
    pub gone: u32,
    /// The first refusal of this device.
    pub say: u32,
}

/// Calls `$body` with `$s` the store numbered `$n`.
macro_rules! store {
    ($self:ident, $n:expr, $s:ident => $body:expr) => {
        match $self.verts.get_mut($n) {
            Some($s) => $body,
            None => {
                let $s = &mut $self.indices;
                $body
            }
        }
    };
}

fn needs<T: Copy + Default, S: Space>(s: &Store<T, S>) -> bool {
    s.high > 0 && (s.wants_buffer().is_some() || s.dirty.n > 0)
}

impl<S: Space> Arena<S> {
    /// Places the levels that came, and says what there is to do on `device` (0 for none): a bit for each store that
    /// wants a buffer or has something to send, and [`DYN`]. With work, [`Self::settle`] comes after it.
    pub fn pump(&mut self, device: u32) -> DirtyStores {
        self.drain_levels();
        if core::mem::take(&mut self.ask_refused) {
            // the next drain is called for it
            self.ask_again = true;
            self.note_pending();
        }
        if device == 0 {
            // what moved is in the mirror, and a new device is sent all of it
            self.book.drain_dyn_dirty(&mut self.device.moved);
            self.settle();
            return 0;
        }
        if device != self.device.key {
            // the lists on their way draw from the buffers of the device before, and nothing is sent to those any more
            self.give_back_all();
            self.forget_device();
            self.device.key = device;
            self.shared.device.store(device, Release);
            self.verts.iter_mut().for_each(Store::all_dirty);
            self.indices.all_dirty();
        }
        let mut work = u32::from(needs(&self.indices)) << INDICES;
        for (f, s) in self.verts.iter().enumerate() {
            work |= u32::from(needs(s)) << f;
        }
        if self.book.dyn_dirty_len() > 0 {
            work |= DYN;
        }
        if work == 0 {
            self.settle();
        }
        work
    }

    /// The growing buffer store `n` has; 0 for none, or one that is made again to grow.
    pub fn growing(&mut self, n: usize) -> u32 {
        store!(self, n, s => if s.buffer.grows { s.buffer.id } else { 0 })
    }
    /// The bytes to reserve for store `n` before it has a buffer; 0 once it has one.
    pub fn reserve(&mut self, n: usize) -> i64 {
        store!(self, n, s => if s.buffer.id == 0 { s.whole() } else { 0 })
    }
    /// The bytes a growing buffer of store `n` has to have memory for.
    pub fn reach(&mut self, n: usize) -> i64 {
        store!(self, n, s => s.reach())
    }
    /// Growing buffer `id` of store `n` has memory for `bytes`. Short of what the store wants, it is asked again from
    /// `retry_at` on. True for the first time that happens on this device.
    pub fn backed(&mut self, n: usize, device: u32, id: u32, bytes: i64, retry_at: i64) -> bool {
        if device != self.device.key {
            return false;
        }
        let short = store!(self, n, s => {
            s.back_buffer(id, bytes);
            s.wants_buffer().is_some()
        });
        // with no memory at all there is nothing to draw from yet
        self.shared.buffers[n].store(if bytes > 0 { id } else { 0 }, Release);
        if short {
            self.device.grow_at = retry_at;
        }
        short && !core::mem::replace(&mut self.device.said, true)
    }
    /// The bytes of the buffer store `n` wants on `device` in `frame`; 0 for none.
    pub fn grow(&mut self, n: usize, device: u32, frame: i64) -> i64 {
        if device != self.device.key {
            return 0;
        }
        let at = self.device.grow_at;
        store!(self, n, s => s.wants_buffer().filter(|_| s.buffer.capacity == 0 || frame >= at).unwrap_or(0))
    }
    /// Buffer `id` was made for store `n`, or refused (0): the old one draws on, and in `retry` frames it is tried again.
    pub fn grew(&mut self, n: usize, device: u32, id: u32, bytes: i64, retry_at: i64) -> Grown {
        if device != self.device.key {
            return Grown { gone: id, say: 0 };
        }
        if id == 0 {
            self.device.grow_at = retry_at;
            return Grown { gone: 0, say: u32::from(!core::mem::replace(&mut self.device.said, true)) };
        }
        let gone = store!(self, n, s => s.give_buffer(id, bytes));
        self.shared.buffers[n].store(id, Release);
        Grown { gone, say: 0 }
    }
    /// Sends what is dirty in store `n` through `up(buffer, byte offset, bytes)`, which says whether it went.
    pub fn send(&mut self, n: usize, device: u32, up: &mut dyn FnMut(u32, i64, &[u8]) -> bool) {
        if device == self.device.key {
            store!(self, n, s => {
                let id = s.buffer.id;
                if id != 0 {
                    s.send_dirty(&mut |at, bytes| up(id, at, bytes));
                }
            });
        }
    }
    /// Sends the ranges whose vertices moved. One whose store is not on the device yet goes with the store.
    pub fn send_moved(&mut self, device: u32, up: &mut dyn FnMut(u32, i64, &[u8]) -> bool) {
        let n = self.book.drain_dyn_dirty(&mut self.device.moved);
        for k in 0..n {
            let seat = self.device.moved[k] as usize;
            if !self.book.is_live(seat) || device != self.device.key {
                continue;
            }
            let r = &self.ranges[seat];
            let (base, verts, s) = (r.base, r.verts, &mut self.verts[r.fmt as usize]);
            let Buffer { id, capacity, filled, .. } = s.buffer;
            if id == 0 || !filled || capacity < base + verts {
                continue;
            }
            if s.send(base, verts, &mut |at, bytes| up(id, at, bytes)) {
                self.counts.dyn_uploads += 1;
                self.counts.dyn_bytes += verts as i64 * s.record_bytes();
            } else {
                s.touch(base, verts);
            }
        }
    }
    /// After a pump: a format draws once its vertices and the indices are on the device.
    pub fn settle(&mut self) {
        let on = |b: Buffer| b.id != 0 && b.filled;
        let resident = self.verts.each_ref().map(|s| on(s.buffer) && on(self.indices.buffer));
        self.set_resident(resident);
    }
    fn set_resident(&self, resident: [bool; FORMATS]) {
        let mut changed = false;
        for (now, is) in self.shared.resident.iter().zip(resident) {
            changed |= now.swap(u32::from(is), Release) != u32::from(is);
        }
        if changed {
            self.publish_all();
        }
    }

    /// The buffers are nobody's from here on: their device went, and they with it.
    pub fn forget_device(&mut self) {
        self.verts.iter_mut().for_each(|s| s.buffer = Buffer::default());
        self.indices.buffer = Buffer::default();
        self.device = Device { moved: core::mem::take(&mut self.device.moved), ..Device { key: 0, grow_at: 0, said: false, moved: Vec::new() } };
        self.shared.device.store(0, Release);
        self.shared.buffers.iter().for_each(|b| b.store(0, Release));
    }
    /// The device is lost, and every list that drew went with it. What is placed stays, and goes up whole to the next.
    pub fn lost(&mut self) {
        self.forget_device();
        self.give_back_all();
        self.shared.resident.iter().for_each(|r| r.store(0, Release));
        self.verts.iter_mut().for_each(Store::all_dirty);
        self.indices.all_dirty();
        self.publish_all();
    }
    /// For a check of a reader that waits for the device: `fmt` reads as if it were there.
    pub fn fake_resident(&mut self, fmt: usize) {
        self.shared.resident[fmt].store(1, Release);
        self.publish_all();
    }

    /// Moves the first vertices of `range`, a range one instance owns, and with `uv` their UVs. False when it is not there or shorter.
    pub fn write_moving(&mut self, range: i32, positions: &[[f32; 3]], uv: Option<&[[f32; 2]]>) -> bool {
        let Some(seat) = self.seat_or_count(range) else { return false };
        let r = &mut self.ranges[seat];
        if positions.is_empty() || positions.len() > r.verts {
            return false;
        }
        let (stride, mirror) = (r.fmt.stride(), &mut self.verts[r.fmt as usize].mirror);
        let mut i = 0;
        while i < positions.len() {
            for v in mirror.segment_mut(r.base + i, (positions.len() - i) * stride).chunks_exact_mut(stride) {
                v[..3].copy_from_slice(&positions[i]);
                if let Some(uv) = uv {
                    v[6..8].copy_from_slice(&uv[i]);
                }
                i += 1;
            }
        }
        // the box of the pose it is in, not of the one it was made in
        let (min, max) = extent(positions);
        let bound = Bound::of_box(min, max);
        r.bound = Bound { radius: sqrt(dist2(bound.center, max)), ..bound };
        // no epoch moves: what a cached draw keeps of a range is where it lies, and that stands
        self.write_row(seat);
        if !self.book.enqueue_dyn_dirty(seat) {
            // too many moved this frame to list each: it goes with its store's spans
            let Range { fmt, base, verts, .. } = self.ranges[seat];
            self.verts[fmt as usize].touch(base, verts);
        }
        true
    }
}
