//! The bone palettes of what is posed: a slot of 64 matrices per posed part, or per page of small ones. The game thread solves a
//! pose into [`PoseView::solved`] and says so in [`PoseView::changed`]; once a pass [`Poses::pose`] puts what moved into the pair that
//! goes to the GPU, this frame's pose beside the last one's, and marks the lanes to send.
//!
//! A slot is its part's until the part gives it back: a shadow bake pairs the records of the last pass with this frame's palettes.
//!
//! The game thread makes every call and writes what C# writes. A stage worker reads the pair while that thread waits for it.

use alloc::boxed::Box;
use alloc::vec::Vec;
use core::cell::UnsafeCell;
use core::ops::Range;
use core::ptr;

use crate::alloy::renderer_scene::{alloc_bone_slot_pop_free, bone_bit_words, bone_publish_slot, copy_bone_mask, next_bone_cap};

/// Matrices in a slot.
pub const BONES: usize = 64;
/// Slots each half of the pair starts with, and slots a pose can be solved into at first.
const FIRST: i32 = 512;
const FIRST_SOLVED: i32 = 16;
/// The owner of a slot that is free.
pub const NOBODY: i32 = -1;

/// The words of a slot's matrices.
#[repr(C, align(16))]
#[derive(Clone, Copy)]
pub struct Palette(pub [u32; BONES * 16]);

/// Palettes that C# is lent between calls. They move only when they grow.
struct Lanes(Vec<UnsafeCell<Palette>>);

impl Lanes {
    fn len(&self) -> usize {
        self.0.len()
    }

    fn at(&self) -> *mut Palette {
        self.0.as_ptr().cast_mut().cast()
    }

    /// Memory for `slots`, of which there are no more until [`Self::grow`]. They move all the same.
    fn reserve(&mut self, slots: usize) -> bool {
        self.0.try_reserve_exact(slots.saturating_sub(self.len())).is_ok()
    }

    /// Room for `slots`, the new ones zero.
    fn grow(&mut self, slots: usize) {
        let more = slots.saturating_sub(self.len());
        self.0.extend((0..more).map(|_| UnsafeCell::new(Palette([0; BONES * 16]))));
    }

    #[inline]
    fn of(&mut self, slot: usize) -> &mut [u32; BONES * 16] {
        &mut self.0[slot].get_mut().0
    }
}

/// Which lanes of which slots: a bit per slot that has any, and its lanes.
struct Marks {
    slots: Vec<u64>,
    lanes: Vec<u64>,
}

impl Marks {
    const NONE: Self = Self { slots: Vec::new(), lanes: Vec::new() };

    /// As [`Lanes::reserve`].
    fn reserve(&mut self, slots: usize) -> bool {
        self.slots.try_reserve(slots.div_ceil(64).saturating_sub(self.slots.len())).is_ok()
            && self.lanes.try_reserve(slots.saturating_sub(self.lanes.len())).is_ok()
    }

    fn grow(&mut self, slots: usize) {
        self.slots.resize(self.slots.len().max(slots.div_ceil(64)), 0);
        self.lanes.resize(self.lanes.len().max(slots), 0);
    }

    #[inline]
    fn add(&mut self, slot: usize, lanes: u64) {
        if lanes != 0 {
            self.slots[slot / 64] |= 1 << (slot % 64);
            self.lanes[slot] |= lanes;
        }
    }

    #[inline]
    fn take(&mut self, slot: usize) -> u64 {
        self.slots[slot / 64] &= !(1 << (slot % 64));
        core::mem::take(&mut self.lanes[slot])
    }

    fn view(&mut self) -> MarksView {
        MarksView { slots: self.slots.as_mut_ptr(), lanes: self.lanes.as_mut_ptr() }
    }
}

/// The slots whose bit is set in `word`, the `w`th.
fn each(w: usize, mut word: u64) -> impl Iterator<Item = usize> {
    core::iter::from_fn(move || {
        (word != 0).then(|| {
            let slot = w * 64 + word.trailing_zeros() as usize;
            word &= word - 1;
            slot
        })
    })
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct MarksView {
    pub slots: *const u64,
    pub lanes: *const u64,
}

/// Where C# finds it all. It stays where it is; what it points to moves when a table grows and when the pair turns over.
#[repr(C)]
pub struct PoseView {
    /// The pair: this frame's palettes, and the last frame's.
    pub now: *mut Palette,
    pub before: *mut Palette,
    /// What the game thread solved, and the bit it sets for a slot it wrote.
    pub solved: *mut Palette,
    pub changed: *mut u64,
    /// By slot, whose it is: [`NOBODY`]'s, or what [`Poses::take`] was told.
    pub owner: *const i32,
    /// Lanes to send into this frame's block: those that moved, and those that moved the frame before, which that block has not seen.
    pub moved: MarksView,
    pub moved_before: MarksView,
    /// Lanes whose last pose was set anew, to send into the last frame's block.
    pub anew: MarksView,
    /// Lanes that half of the pair which is written next has yet to get.
    pub owed: MarksView,
    /// Slots there is room for in the pair, and slots a pose can be solved into.
    pub slots: i32,
    pub solvable: i32,
    /// One past the highest slot that is somebody's.
    pub top: i32,
}

/// How a pose pass runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Turn {
    /// The first of a frame: the pair turns over.
    Over,
    /// Another one of the same frame: what was this frame's pose stays so.
    Again,
    /// A check's own, on a pair that does not turn: what is owed goes to the last frame's half.
    Still,
}

pub struct Poses {
    now: Lanes,
    before: Lanes,
    solved: Lanes,
    /// What was solved when it was published last.
    published: Lanes,
    changed: Vec<UnsafeCell<u64>>,
    owner: Vec<i32>,
    free: Vec<u64>,
    /// Slots taken and not published yet: their first pose is their past too.
    new: Vec<u64>,
    live: usize,
    top: usize,
    moved: Marks,
    moved_before: Marks,
    anew: Marks,
    owed: Marks,
    /// Lanes whose past is to be what was solved.
    seeded: Marks,
    /// From a box, and freed with this: C# reads it between calls.
    view: *mut PoseView,
}

impl Default for Poses {
    fn default() -> Self {
        let none = || MarksView { slots: ptr::null(), lanes: ptr::null() };
        Self {
            now: Lanes(Vec::new()),
            before: Lanes(Vec::new()),
            solved: Lanes(Vec::new()),
            published: Lanes(Vec::new()),
            changed: Vec::new(),
            owner: Vec::new(),
            free: Vec::new(),
            new: Vec::new(),
            live: 0,
            top: 0,
            moved: Marks::NONE,
            moved_before: Marks::NONE,
            anew: Marks::NONE,
            owed: Marks::NONE,
            seeded: Marks::NONE,
            view: Box::into_raw(Box::new(PoseView {
                now: ptr::null_mut(),
                before: ptr::null_mut(),
                solved: ptr::null_mut(),
                changed: ptr::null_mut(),
                owner: ptr::null(),
                moved: none(),
                moved_before: none(),
                anew: none(),
                owed: none(),
                slots: 0,
                solvable: 0,
                top: 0,
            })),
        }
    }
}

impl Drop for Poses {
    fn drop(&mut self) {
        // SAFETY: made by `Box::into_raw` in `default` and freed here alone.
        drop(unsafe { Box::from_raw(self.view) });
    }
}

impl Poses {
    pub fn view(&self) -> *const PoseView {
        self.view
    }

    /// For a check: as a session begins, every slot nobody's. The view stays where it is.
    pub fn empty(&mut self) {
        let mut fresh = Self::default();
        core::mem::swap(&mut fresh.view, &mut self.view);
        *self = fresh;
        self.show();
    }

    fn show(&mut self) {
        let v = PoseView {
            now: self.now.at(),
            before: self.before.at(),
            solved: self.solved.at(),
            changed: self.changed.as_ptr().cast_mut().cast(),
            owner: self.owner.as_ptr(),
            moved: self.moved.view(),
            moved_before: self.moved_before.view(),
            anew: self.anew.view(),
            owed: self.owed.view(),
            slots: self.now.len() as i32,
            solvable: self.solved.len() as i32,
            top: self.top as i32,
        };
        // SAFETY: the box of `default`, which nobody holds a reference to during a call.
        unsafe { self.view.write(v) };
    }

    pub fn holds(&self, slot: usize) -> bool {
        self.owner.get(slot).is_some_and(|&o| o != NOBODY)
    }

    /// Room for `slots` in the pair and in every table beside it, or in none: the halves change places, and one that had more room than
    /// the tables would let a slot in that they do not have. False when there is no memory; what was there may have moved even so.
    fn room(&mut self, slots: usize) -> bool {
        if slots <= self.now.len() {
            return true;
        }
        let cap = next_bone_cap(slots as i32, self.now.len() as i32, FIRST);
        let Ok(cap) = usize::try_from(cap) else { return false };
        let words = bone_bit_words(cap as i32) as usize;
        let marks = [&mut self.moved, &mut self.moved_before, &mut self.anew, &mut self.owed, &mut self.seeded];
        let there = self.before.reserve(cap)
            && self.now.reserve(cap)
            && self.changed.try_reserve(words.saturating_sub(self.changed.len())).is_ok()
            && self.owner.try_reserve(cap.saturating_sub(self.owner.len())).is_ok()
            && [&mut self.free, &mut self.new].into_iter().all(|bits| bits.try_reserve(words.saturating_sub(bits.len())).is_ok())
            && marks.into_iter().all(|m| m.reserve(cap));
        if !there {
            return false;
        }
        self.before.grow(cap);
        self.now.grow(cap);
        self.changed.resize_with(words, || UnsafeCell::new(0));
        self.owner.resize(cap, NOBODY);
        for bits in [&mut self.free, &mut self.new] {
            bits.resize(words, 0);
        }
        for m in [&mut self.moved, &mut self.moved_before, &mut self.anew, &mut self.owed, &mut self.seeded] {
            m.grow(cap);
        }
        true
    }

    /// Whose `slot` is, [`NOBODY`] for a free one and one there is no room for.
    pub fn owner_of(&self, slot: usize) -> i32 {
        self.owner.get(slot).copied().unwrap_or(NOBODY)
    }

    /// Where the pose of `slot` is solved, which is published with the next [`Self::pose`]. `None` when there is no room for it.
    pub fn solve(&mut self, slot: usize) -> Option<&mut Palette> {
        if slot >= self.solved.len() && !self.solvable(slot.checked_add(1)?) {
            return None;
        }
        *self.changed[slot / 64].get_mut() |= 1 << (slot % 64);
        Some(self.solved.0[slot].get_mut())
    }

    /// Room to solve a pose into the first `slots`. A slot past the pair's room has none.
    pub fn solvable(&mut self, slots: usize) -> bool {
        if slots <= self.solved.len() {
            return true;
        }
        let Ok(want) = i32::try_from(slots) else { return false };
        let Ok(cap) = usize::try_from(next_bone_cap(want, self.solved.len() as i32, FIRST_SOLVED)) else { return false };
        let there = self.room(cap) && self.published.reserve(cap) && self.solved.reserve(cap);
        if there {
            self.published.grow(cap);
            self.solved.grow(cap);
        }
        self.show();
        there
    }

    /// A slot for `owner`, the lowest free one; `None` when there is no memory for another.
    pub fn take(&mut self, owner: i32) -> Option<usize> {
        if owner == NOBODY {
            return None;
        }
        let slot = match usize::try_from(alloc_bone_slot_pop_free(&mut self.free, self.top as i32)) {
            Ok(slot) => slot,
            Err(_) => {
                if !self.room(self.top + 1) {
                    self.show();
                    return None;
                }
                self.top += 1;
                self.top - 1
            }
        };
        let bit = 1 << (slot % 64);
        self.owner[slot] = owner;
        self.live += 1;
        if !self.solvable(slot + 1) {
            self.give(slot);
            return None;
        }
        self.new[slot / 64] |= bit;
        *self.changed[slot / 64].get_mut() |= bit;
        self.show();
        Some(slot)
    }

    /// `slot` is nobody's again. What its lanes hold stays, and nobody reads it.
    pub fn give(&mut self, slot: usize) {
        if !self.holds(slot) {
            return;
        }
        let bit = 1 << (slot % 64);
        self.live -= 1;
        self.owner[slot] = NOBODY;
        self.new[slot / 64] &= !bit;
        self.free[slot / 64] |= bit;
        *self.changed[slot / 64].get_mut() &= !bit;
        for m in [&mut self.moved, &mut self.moved_before, &mut self.anew, &mut self.owed, &mut self.seeded] {
            m.take(slot);
        }
        while self.top > 0 && !self.holds(self.top - 1) {
            self.top -= 1;
            self.free[self.top / 64] &= !(1 << (self.top % 64));
        }
        self.show();
    }

    /// The matrices of `lanes` in `slot` have no past but what was solved now: a part that moves into a slot in use.
    pub fn seed(&mut self, slot: usize, lanes: Range<usize>) {
        if slot >= self.solved.len() || lanes.is_empty() || lanes.end > BONES {
            return;
        }
        let words = lanes.start * 16..lanes.end * 16;
        self.published.of(slot)[words.clone()].copy_from_slice(&self.solved.of(slot)[words]);
        *self.changed[slot / 64].get_mut() |= 1 << (slot % 64);
        self.seeded.add(slot, u64::MAX >> (BONES - lanes.len()) << lanes.start);
        self.show();
    }

    fn words(&self) -> usize {
        self.top.div_ceil(64)
    }

    /// Puts what was solved since the last pass into the pair and marks what is to be sent.
    pub fn pose(&mut self, turn: Turn) {
        if turn == Turn::Over {
            core::mem::swap(&mut self.now, &mut self.before);
        }
        if turn != Turn::Again {
            self.settle(turn);
        }
        if self.live != 0 {
            self.publish(turn);
        }
        self.show();
    }

    /// What moved in the last pass and not again since gets into the other half of the pair.
    fn settle(&mut self, turn: Turn) {
        for w in 0..self.words() {
            let quiet = self.owed.slots[w] & !*self.changed[w].get_mut();
            for slot in each(w, quiet) {
                let lanes = self.owed.take(slot);
                if turn == Turn::Over {
                    copy_bone_mask(self.now.of(slot), self.before.of(slot), lanes);
                } else {
                    copy_bone_mask(self.before.of(slot), self.now.of(slot), lanes);
                }
            }
        }
    }

    fn publish(&mut self, turn: Turn) {
        let rolled = turn != Turn::Again;
        for w in 0..self.words() {
            for slot in each(w, core::mem::take(self.changed[w].get_mut())) {
                let owed = if rolled { self.owed.take(slot) } else { 0 };
                let seeded = self.seeded.take(slot);
                if slot >= self.solved.len() || !self.holds(slot) {
                    continue;
                }
                let bit = 1 << (slot % 64);
                let new = self.new[w] & bit != 0;
                self.new[w] &= !bit;
                let did = bone_publish_slot(
                    self.solved.of(slot),
                    self.published.of(slot),
                    self.before.of(slot),
                    self.now.of(slot),
                    new,
                    rolled,
                    turn == Turn::Still,
                    seeded,
                    owed,
                );
                if new {
                    self.moved.add(slot, u64::MAX);
                    self.anew.add(slot, u64::MAX);
                    continue;
                }
                self.anew.add(slot, seeded);
                self.moved.add(slot, did.changed_mask);
                self.owed.add(slot, did.need_second_mask);
            }
        }
    }

    /// Everything marked was sent. What moved goes into the next frame's block too, but for what both blocks got.
    pub fn sent(&mut self) {
        for w in 0..self.moved.slots.len() {
            for slot in each(w, self.moved.slots[w] | self.moved_before.slots[w] | self.anew.slots[w]) {
                self.moved_before.take(slot);
                let (moved, anew) = (self.moved.take(slot), self.anew.take(slot));
                self.moved_before.add(slot, moved & !(anew & !self.owed.lanes[slot]));
            }
        }
    }
}

#[cfg(test)]
mod tests;
