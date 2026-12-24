//! How a slot's image is sampled. A bindless handle freezes its sampler, so a change is a wish the device's side of the
//! frame grants with a copy and a new handle.

use super::shared::{Cell, count};
use super::{TexSlots, slot_of};
use crate::graphics::tex_table::{STATE_FREE, STATE_IDLE, STATE_RESIDENT};

pub const CLAMP: u8 = 1;
pub const NEAREST: u8 = 2;
pub const MIPMAP: u8 = 4;
pub(super) const ALL_AXES: u8 = CLAMP | NEAREST | MIPMAP;

/// The three words, a bit each: clamp, nearest, mipmap.
#[repr(transparent)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Sampler(pub u8);

/// An image to copy with another sampler.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct SamplerWish {
    pub slot: i32,
    pub name: u32,
    pub sampler: u8,
}

impl TexSlots {
    fn axes(&self, i: usize) -> [(u8, &core::sync::atomic::AtomicU8); 3] {
        let s = &*self.lent;
        [(CLAMP, &s.clamp[i]), (NEAREST, &s.nearest[i]), (MIPMAP, &s.mipmap[i])]
    }

    pub fn sampler_of(&self, i: usize) -> Sampler {
        Sampler(self.axes(i).iter().fold(0, |b, (bit, c)| b | if c.get() != 0 { *bit } else { 0 }))
    }

    /// Writes the axes of `which`; true when one moved.
    fn write_axes(&self, i: usize, which: u8, to: Sampler) -> bool {
        let mut moved = false;
        for (bit, c) in self.axes(i) {
            let v = u8::from(to.0 & bit != 0);
            if which & bit != 0 && c.get() != v {
                c.set(v);
                moved = true;
            }
        }
        moved
    }

    /// What a texture's own `.txi` says of the axes of `which`: those an object set stay.
    pub fn txi_words(&self, i: usize, which: u8, to: Sampler) {
        self.write_axes(i, which & !self.lent.overrides[i].get(), to);
    }

    /// An object asks for the axes of `which`. True when the image is owed another sampler for it.
    pub fn request_sampler(&mut self, id: u32, which: u8, to: Sampler) -> bool {
        if !self.valid(id) {
            return false;
        }
        let i = slot_of(id);
        self.lent.overrides[i].set(self.lent.overrides[i].get() | which);
        if !self.write_axes(i, which, to) {
            return false;
        }
        self.lent.wish[i].set(1);
        self.book.sampler.push_back(i as i32);
        count(&self.lent.head.counts.sampler_asks);
        self.settle();
        true
    }

    /// The next wish an image can be copied for, of the `*left` still to look at. An idle slot keeps its wish for the
    /// acquire that wakes it, and one not uploaded yet for its upload.
    pub fn next_wish(&mut self, left: &mut i32) -> Option<SamplerWish> {
        let mut found = None;
        while *left > 0 && found.is_none() {
            let Some(slot) = self.book.sampler.pop_front() else { break };
            *left -= 1;
            let i = slot as usize;
            let t = &self.book.table;
            let name = self.lent.name[i].get();
            if self.lent.wish[i].get() == 0 || matches!(t.state[i], STATE_FREE | STATE_IDLE) || t.refs[i] <= 0 || name == 0 {
                continue;
            }
            self.lent.wish[i].set(0);
            found = Some(SamplerWish { slot, name, sampler: self.sampler_of(i).0 });
        }
        self.settle();
        found
    }

    /// The device could not copy an image it still has: the slot asks again.
    pub fn wish_again(&mut self, i: usize, name: u32) {
        let t = &self.book.table;
        if t.state[i] != STATE_FREE && self.lent.name[i].get() == name && self.lent.wish[i].get() == 0 {
            self.lent.wish[i].set(1);
            if t.state[i] == STATE_RESIDENT && t.refs[i] > 0 {
                self.book.sampler.push_back(i as i32);
            }
            self.settle();
        }
    }

    /// Slot `i` moves from image `name` to its copy, unless a reset or the last release came first: then the copy is
    /// freed. `old` is the handle the device knows `name` by, for a slot that holds none.
    pub fn take_copy(&mut self, i: usize, name: u32, copy: u32, handle: u64, old: u64) -> bool {
        let same = self.lent.name[i].get() == name;
        let took = self.book.table.publish_clone(i, same, handle != 0);
        if took {
            let had = self.lent.handle[i].get();
            self.drop_value(if had != 0 { had } else { old });
            self.book.graves.push_back(name);
            self.lent.name[i].set(copy);
            self.lent.handle[i].set(handle);
            count(&self.lent.head.counts.sampler_done);
            if handle != 0 {
                count(&self.lent.head.counts.mints);
            }
            self.publish(i);
            self.invalidate();
        } else {
            self.drop_value(handle);
            self.book.graves.push_back(copy);
        }
        self.settle();
        took
    }
}
