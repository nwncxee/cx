//! Where the draws of a pass are cut into batches. One batch is one multidraw: its draws lie next to each other in the order and
//! agree in class, program, state and, where the program has no handles to sample by, in every texture.

use core::ptr::null;

use super::recipe_class as cls;
use super::stage::{MAPS, Row, STAGED};
use crate::alloy::renderer_batches::types::{BatchCutKeyPod, CUT_TERM_COUNT};
use crate::alloy::renderer_batches::{apply_cut_census, classify_batch_cut};

/// The texture of a batch whose draws bring their own.
const ANY_TEXTURE: i32 = -2;

/// What [`Pass::opens`] says of a draw.
pub mod opens {
    /// It joins the batch before it.
    pub const NONE: u8 = 0;
    /// It opens one that spans every texture, or one that is drawn with its own.
    pub const MERGED: u8 = 1;
    pub const BOUND: u8 = 2;
}

/// Ranks that are drawn behind one another.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Stretch {
    pub from: i32,
    pub to: i32,
    /// Answered: the ranks of it that are drawn, and the batches they open.
    pub staged: i32,
    pub batches: i32,
    /// Batches that are cut for their culling alone.
    pub cull_cuts: i64,
    /// How often each term cut one, where the class stayed as it was.
    pub by: [i64; CUT_TERM_COUNT],
    /// Something else is drawn before it, so its first draw opens a batch and no term is to blame.
    pub fresh: u8,
}

/// What a pass has for the cut: lists by rank and columns by slot.
#[repr(C)]
pub struct Pass {
    pub verdict: *const u8,
    pub row: *const Row,
    /// Written for every rank that is drawn: one of [`opens`].
    pub opens: *mut u8,
    /// A cut-out that is drawn to coverage.
    pub coverage: *const u8,
    /// The [`MAPS`] textures of each slot.
    pub maps: *const [i32; MAPS],
    /// A bit for each slot whose water the fluid draws. Null for none.
    pub fluid: *const u64,
    pub stretches: *mut Stretch,
    pub stretch_count: i32,
    pub ranks: i32,
    pub slots: i32,
    pub fluid_words: i32,
    /// The unlit sample by handle, as the lit do.
    pub by_handle: u8,
}

/// The batch that is open.
struct Open {
    key: [u64; KEY_WORDS],
    /// Its first draw's textures, null where they are not looked at.
    maps: *const [i32; MAPS],
}

const KEY_WORDS: usize = size_of::<BatchCutKeyPod>() / 8;

fn words(key: BatchCutKeyPod) -> [u64; KEY_WORDS] {
    // SAFETY: the key is as many words of plain numbers and has no padding.
    unsafe { core::mem::transmute(key) }
}

fn key_of(words: [u64; KEY_WORDS]) -> BatchCutKeyPod {
    // SAFETY: as [`words`], and every number is a valid one.
    unsafe { core::mem::transmute(words) }
}

impl Pass {
    /// Does a draw leave its textures out of what it is cut on? Water is drawn with bound ones however it samples.
    fn merges(&self, row: &Row) -> bool {
        row.cls != cls::WATER && (row.lit != 0 || self.by_handle != 0)
    }

    /// Its key, and its textures where those are a part of it.
    ///
    /// # Safety
    /// As [`cut`].
    #[inline]
    unsafe fn key(&self, row: &Row) -> Open {
        let merges = self.merges(row);
        let slot = usize::try_from(row.slot).ok().filter(|&i| i < self.slots.max(0) as usize);
        // SAFETY: the slot is one of the columns', and a word of the fluid's is looked at only where there is one.
        let (coverage, fluid, maps) = unsafe {
            slot.map_or((0, 0, null()), |i| {
                (
                    if row.cls == cls::CUTOUT { self.coverage.add(i).read() } else { 0 },
                    u8::from(
                        row.cls == cls::WATER
                            && !self.fluid.is_null()
                            && i / 64 < self.fluid_words.max(0) as usize
                            && self.fluid.add(i / 64).read() >> (i % 64) & 1 != 0,
                    ),
                    if merges { null() } else { self.maps.add(i) },
                )
            })
        };
        let key = BatchCutKeyPod {
            gob_key: row.gob as i64,
            vao: row.vao,
            tex: if merges { ANY_TEXTURE } else { row.tid },
            feat: row.feat,
            cls: i32::from(row.cls),
            blend: row.blend,
            mode: row.mode,
            lit: row.lit,
            dis: row.dissolves,
            no_cull: row.no_cull,
            a2c: coverage,
            decal: row.decal,
            fluid,
            _pad1: 0,
            _pad2: 0,
        };
        Open { key: words(key), maps }
    }
}

/// Do two draws that are drawn with their own textures have the same?
///
/// # Safety
/// Each is null or a row of the maps.
#[inline]
unsafe fn same_maps(a: *const [i32; MAPS], b: *const [i32; MAPS]) -> bool {
    // SAFETY: as said.
    b.is_null() || !a.is_null() && (a == b || unsafe { *a == *b })
}

/// Cuts the stretches of a pass, one behind the other.
///
/// # Safety
/// The lists of `p` have `ranks` rows and its columns `slots`; nobody else writes them meanwhile, and the rows are the stage's.
pub unsafe fn cut(p: &Pass) {
    let mut open: Option<Open> = None;
    for at in 0..p.stretch_count.max(0) as usize {
        // SAFETY: there are as many.
        let s = unsafe { &mut *p.stretches.add(at) };
        *s = Stretch { from: s.from, to: s.to, fresh: s.fresh, ..Stretch::default() };
        if s.fresh != 0 {
            open = None;
        }
        for k in s.from.max(0)..s.to.min(p.ranks) {
            let k = k as usize;
            // SAFETY: a rank of the lists.
            unsafe {
                if p.verdict.add(k).read() != STAGED {
                    continue;
                }
                s.staged += 1;
                let next = p.key(&*p.row.add(k));
                let says = match &open {
                    Some(was) if was.key == next.key && same_maps(was.maps, next.maps) => opens::NONE,
                    was => {
                        if let Some(was) = was {
                            let same = same_maps(was.maps, next.maps);
                            let why = classify_batch_cut(1, &key_of(was.key), &key_of(next.key), same);
                            s.cull_cuts += i64::from(why.cull_only_cut);
                            if why.census_bucket != 0 {
                                apply_cut_census(&mut s.by, why.reason_mask);
                            }
                        }
                        s.batches += 1;
                        if next.maps.is_null() { opens::MERGED } else { opens::BOUND }
                    }
                };
                p.opens.add(k).write(says);
                if says != opens::NONE {
                    open = Some(next);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests;
