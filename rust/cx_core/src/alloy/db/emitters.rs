//! **The emitters**: which parts are one, and what an animation makes of each.
//!
//! An emitter states some thirty numbers that a track may drive, and two or three of them are driven, on a few emitters: such a one has a
//! [`Block`] of all of them from its first track on, which starts at what the model says and is blended from there. C# reads the list and
//! the blocks where they lie. A stage worker may do so late, so a block that was made stays memory for as long as the table lives.

use alloc::vec::Vec;
use core::ptr::null_mut;

use super::kept::Kept;
use crate::alloy::tails::{EMITTER_CHANNELS_COUNT, emitter_ch_blend, emitter_ch_of_type};

pub const CHANNELS: usize = EMITTER_CHANNELS_COUNT as usize;
/// Blocks that are made at once.
pub const CHUNK: usize = 128;

/// What a track may drive, by channel ([`emitter_ch_of_type`]).
pub type Block = [[f32; 4]; CHANNELS];

/// What came of a value.
pub mod wrote {
    pub const DONE: i32 = 0;
    /// The part has no block yet: [`super::Emitters::open`] makes one.
    pub const WANTS_BLOCK: i32 = 1;
    /// The track is no emitter's, or the part is none there can be.
    pub const REFUSED: i32 = 2;
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct Head {
    /// Values blended, values of a part there cannot be, and tracks of no emitter, since the session began.
    pub writes: i64,
    pub refused: i64,
    pub unknown: i64,
    /// Parts that are filed, and those of them (and of others) that have a block.
    pub count: i32,
    pub blocks: i32,
    /// One tick for each that came or went.
    pub rev: u32,
}

#[repr(C)]
pub struct View {
    pub head: *const Head,
    /// The parts that are filed, and by part its place among them and 1, 0 for none; and the same of its block.
    pub part: *const i32,
    pub index_of: *const i32,
    pub block_of: *const i32,
    /// The blocks, [`CHUNK`] to each pointer; null for those not made yet.
    pub chunks: *const *mut Block,
    pub parts: i32,
    pub chunk: i32,
}

pub struct Emitters {
    head: Kept<Head>,
    part: Kept<[i32]>,
    index_of: Kept<[i32]>,
    block_of: Kept<[i32]>,
    chunks: Kept<[*mut Block]>,
    /// By block: its part, and whether it is a burst, whose count is taken as it is and never blended.
    of: Vec<(i32, bool)>,
}

// SAFETY: the blocks are its own, and nothing in it is shared.
unsafe impl Send for Emitters {}

impl Drop for Emitters {
    fn drop(&mut self) {
        for c in self.chunks.iter().filter(|c| !c.is_null()) {
            // SAFETY: made in `open` as this box, and given back once.
            drop(unsafe { alloc::boxed::Box::from_raw(c.cast::<[Block; CHUNK]>()) });
        }
    }
}

impl Emitters {
    /// A table for parts below `parts`.
    pub fn new(parts: usize) -> Self {
        // SAFETY: zeros are numbers.
        let rows = || unsafe { Kept::zeroed(parts) };
        Self {
            head: Kept::new(Head { rev: 1, ..Head::default() }),
            part: rows(),
            index_of: rows(),
            block_of: rows(),
            chunks: Kept::all(null_mut(), parts.div_ceil(CHUNK)),
            of: Vec::new(),
        }
    }

    pub fn view(&self) -> View {
        View {
            head: self.head.lent(),
            part: self.part.lent(),
            index_of: self.index_of.lent(),
            block_of: self.block_of.lent(),
            chunks: self.chunks.lent(),
            parts: self.index_of.len() as i32,
            chunk: CHUNK as i32,
        }
    }

    /// The parts that are filed.
    pub fn parts(&self) -> &[i32] {
        &self.part[..self.head.count as usize]
    }

    pub fn rev(&self) -> u32 {
        self.head.rev
    }

    #[inline]
    pub fn has(&self, part: usize) -> bool {
        self.index_of.get(part).is_some_and(|k| *k != 0)
    }

    /// What an animation makes of `part`, when one drives it.
    #[inline]
    pub fn block_of(&self, part: usize) -> Option<&Block> {
        let b = (*self.block_of.get(part)? as usize).checked_sub(1)?;
        // SAFETY: as in `block`: a part's block is one of `of`.
        Some(unsafe { &*self.chunks[b / CHUNK].add(b % CHUNK) })
    }

    fn row(&self, part: i32) -> Option<usize> {
        usize::try_from(part).ok().filter(|p| *p < self.index_of.len())
    }

    /// Files `part`, once.
    pub fn file(&mut self, part: i32) {
        let Some(p) = self.row(part).filter(|p| self.index_of[*p] == 0) else { return };
        // each part is here once, so there is room
        self.part[self.head.count as usize] = part;
        self.head.count += 1;
        self.index_of[p] = self.head.count;
        self.head.rev = self.head.rev.wrapping_add(1);
    }

    /// Takes `part` out, the last one moving to its place, and its block with it. False for one that is not filed, whose block stays.
    pub fn drop_part(&mut self, part: i32) -> bool {
        let Some(p) = self.row(part).filter(|p| self.index_of[*p] != 0) else { return false };
        let (k, last) = (self.index_of[p] as usize - 1, self.head.count as usize - 1);
        let moved = self.part[last];
        self.part[k] = moved;
        self.index_of[moved as usize] = k as i32 + 1;
        self.index_of[p] = 0;
        self.head.count = last as i32;
        self.head.rev = self.head.rev.wrapping_add(1);
        self.forget(part);
        true
    }

    /// All are taken out. The list still reads as it was up to the count it had: whoever holds something for them goes through it once more.
    pub fn drop_all(&mut self) {
        for k in 0..self.head.count as usize {
            let p = self.part[k] as usize;
            self.index_of[p] = 0;
        }
        self.head.count = 0;
        self.head.rev = self.head.rev.wrapping_add(1);
    }

    fn block(&mut self, b: usize) -> &mut Block {
        // SAFETY: `b` is one of `of`, for which `open` made the chunk.
        unsafe { &mut *self.chunks[b / CHUNK].add(b % CHUNK) }
    }

    /// A track of controller `kind` has `value` for `part`, at `weight` between none and all of it: see [`wrote`].
    pub fn write(&mut self, part: i32, kind: i32, value: [f32; 4], weight: f32) -> i32 {
        let Ok(channel) = usize::try_from(emitter_ch_of_type(kind)) else {
            self.head.unknown += 1;
            return wrote::REFUSED;
        };
        let Some(p) = self.row(part) else {
            self.head.refused += 1;
            return wrote::REFUSED;
        };
        let Some(b) = (self.block_of[p] as usize).checked_sub(1) else { return wrote::WANTS_BLOCK };
        let burst = self.of[b].1;
        let at = &mut self.block(b)[channel];
        *at = emitter_ch_blend(*at, value, weight, burst, kind);
        self.head.writes += 1;
        wrote::DONE
    }

    /// Makes the block of `part`, which starts at `rest`.
    pub fn open(&mut self, part: i32, rest: &Block, burst: bool) {
        let Some(p) = self.row(part).filter(|p| self.block_of[*p] == 0) else { return };
        let b = self.of.len();
        if self.chunks[b / CHUNK].is_null() {
            // SAFETY: zeros are numbers.
            let made: alloc::boxed::Box<[Block; CHUNK]> = unsafe { alloc::boxed::Box::new_zeroed().assume_init() };
            self.chunks[b / CHUNK] = alloc::boxed::Box::into_raw(made).cast();
        }
        self.of.push((part, burst));
        *self.block(b) = *rest;
        self.block_of[p] = b as i32 + 1;
        self.head.blocks = b as i32 + 1;
    }

    /// The block of `part` goes, the last one moving to its place: whoever has the row next starts from its own model.
    pub fn forget(&mut self, part: i32) {
        let Some(p) = self.row(part) else { return };
        let Some(b) = (self.block_of[p] as usize).checked_sub(1) else { return };
        self.block_of[p] = 0;
        self.of.swap_remove(b);
        let last = self.of.len();
        if b != last {
            *self.block(b) = *self.block(last);
            let moved = self.of[b].0;
            self.block_of[moved as usize] = b as i32 + 1;
        }
        self.head.blocks = last as i32;
    }

    /// Every block goes, and the session's counts with them.
    pub fn forget_all(&mut self) {
        for k in 0..self.of.len() {
            let p = self.of[k].0 as usize;
            self.block_of[p] = 0;
        }
        self.of.clear();
        (self.head.blocks, self.head.writes, self.head.refused, self.head.unknown) = (0, 0, 0, 0);
    }
}

#[cfg(test)]
mod tests {
    use alloc::collections::BTreeMap;

    use super::*;

    const RATE: i32 = 88;
    const SPEED: i32 = 192;
    const PARTS: usize = if cfg!(miri) { 24 } else { 400 };

    /// What C# reads of a channel.
    fn read(v: &View, part: usize, kind: i32) -> Option<f32> {
        // SAFETY: the view of a table that lives.
        unsafe {
            let b = (*v.block_of.add(part) as usize).checked_sub(1)?;
            assert!(b < (*v.head).blocks as usize);
            Some((*(*v.chunks.add(b / CHUNK)).add(b % CHUNK))[emitter_ch_of_type(kind) as usize][0])
        }
    }

    fn drive(t: &mut Emitters, part: i32, kind: i32, x: f32, weight: f32, rest: f32, burst: bool) -> i32 {
        let v = [x, 0.0, 0.0, 0.0];
        match t.write(part, kind, v, weight) {
            wrote::WANTS_BLOCK => {
                t.open(part, &[[rest, 0.0, 0.0, 0.0]; CHANNELS], burst);
                t.write(part, kind, v, weight)
            }
            did => did,
        }
    }

    #[test]
    fn a_track_blends_from_what_the_model_says() {
        let mut t = Emitters::new(8);
        let v = t.view();
        assert_eq!((drive(&mut t, 3, SPEED, 15.0, 0.5, 5.0, false), read(&v, 3, SPEED), read(&v, 3, RATE)), (wrote::DONE, Some(10.0), Some(5.0)));
        assert_eq!(read(&v, 4, SPEED), None);
        // a burst counts whole sprites, and has none of it at no weight
        drive(&mut t, 4, RATE, 1.0, 0.0, 0.0, true);
        assert_eq!(read(&v, 4, RATE), Some(0.0));
        drive(&mut t, 4, RATE, 1.0, 0.01, 0.0, true);
        drive(&mut t, 4, SPEED, 1.0, 0.25, 0.0, true);
        assert_eq!((read(&v, 4, RATE), read(&v, 4, SPEED)), (Some(1.0), Some(0.25)));
        // the last moves to the place of the first, and is a burst still
        t.forget(3);
        drive(&mut t, 4, RATE, 2.0, 0.01, 0.0, true);
        assert_eq!((read(&v, 3, RATE), read(&v, 4, RATE)), (None, Some(2.0)));
        for (part, kind) in [(3, 0), (-1, RATE), (8, RATE)] {
            assert_eq!(t.write(part, kind, [1.0; 4], 1.0), wrote::REFUSED);
        }
        (t.open(-1, &[[0.0; 4]; CHANNELS], false), t.open(8, &[[0.0; 4]; CHANNELS], false), t.forget(-1), t.forget(8));
        assert_eq!(*t.head, Head { writes: 5, refused: 2, unknown: 1, count: 0, blocks: 1, rev: 1 });
        t.forget_all();
        assert_eq!((read(&v, 4, RATE), *t.head), (None, Head { rev: 1, ..Head::default() }));
    }

    /// Emitters come, are driven and go in any order; a model keeps what each was driven to, and nobody has what another left.
    #[test]
    fn a_long_session_leaves_nothing_to_the_next() {
        let mut t = Emitters::new(PARTS);
        let v = t.view();
        let (mut model, mut seed) = (BTreeMap::<usize, (Option<f32>, bool)>::new(), 77u64);
        let mut roll = |n: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed >> 16) as usize % n
        };
        let mut first: *mut Block = null_mut();
        for step in 0..if cfg!(miri) { 150 } else { 40_000 } {
            let p = roll(PARTS);
            let was = (t.head.rev, model.contains_key(&p));
            // more come than go at first, and then more go
            match roll(if step / 5000 % 2 == 0 { 9 } else { 4 }) {
                0 => {
                    assert_eq!(t.drop_part(p as i32), model.remove(&p).is_some());
                }
                1 | 5 | 6 => {
                    t.file(p as i32);
                    model.entry(p).or_insert((None, p % 3 == 0));
                }
                _ => {
                    if let Some((at, burst)) = model.get_mut(&p) {
                        let (x, w, rest) = (roll(9) as f32, [0.25, 0.5, 1.0][roll(3)], p as f32);
                        assert_eq!(drive(&mut t, p as i32, RATE, x, w, rest, *burst), wrote::DONE);
                        let was = at.unwrap_or(rest);
                        *at = Some(if *burst || w == 1.0 { x } else { was + (x - was) * w });
                    }
                }
            }
            // whoever keeps a list of them hears of each that comes or goes, and of nothing else
            assert_eq!(t.head.rev, was.0 + u32::from(was.1 != model.contains_key(&p)));
            assert_eq!((t.head.count as usize, t.head.blocks as usize), (model.len(), model.values().filter(|m| m.0.is_some()).count()));
            if first.is_null() {
                // SAFETY: the view of a table that lives.
                first = unsafe { *v.chunks };
            }
            if step % 50 == 0 {
                for p in 0..PARTS {
                    assert_eq!(read(&v, p, RATE), model.get(&p).and_then(|m| m.0), "part {p}");
                    // SAFETY: as above.
                    let k = unsafe { *v.index_of.add(p) } as usize;
                    assert_eq!(k != 0, model.contains_key(&p));
                    assert!(k == 0 || t.part[k - 1] == p as i32);
                }
            }
        }
        // SAFETY: as above.
        assert_eq!(unsafe { *v.chunks }, first, "no block has moved");
        t.drop_all();
        t.forget_all();
        assert_eq!((t.head.count, t.head.blocks), (0, 0));
        assert!((0..PARTS).all(|p| t.index_of[p] == 0 && t.block_of[p] == 0));
    }
}
