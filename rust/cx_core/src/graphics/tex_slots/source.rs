//! Where a slot's file came from, so that a later look at the resource tables can tell whether it still would.

use super::{Sampler, TexSlots, slot_of};
use alloc::vec::Vec;

/// A loose file, whose stamp counts: the others change with their container.
const KIND_LOOSE: u8 = 3;

/// A located file as a caller speaks of it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Place<'a> {
    pub kind: u8,
    pub res_type: u16,
    pub table: u32,
    pub offset: i64,
    pub stored: i32,
    pub plain: i32,
    /// The container's path, or the file's own.
    pub path: &'a [u16],
    /// A loose file's age and size in one number.
    pub stamp: i64,
}

impl Place<'_> {
    /// The same bytes, as far as can be told without reading them.
    pub fn same(&self, other: &Place<'_>) -> bool {
        let stamp = if self.kind == KIND_LOOSE { other.stamp } else { self.stamp };
        *self == Place { stamp, ..*other }
    }
}

/// A [`Place`] a slot keeps.
pub(super) struct Source {
    of: Place<'static>,
    path: Vec<u16>,
    /// The `.txi` sent the load down the uncompressed path.
    raw: bool,
}

/// The `.txi` words a decode worker read: the sampler's `which` axes to `sampler`, and the material's.
#[derive(Clone, Copy)]
pub struct WorkerTxi {
    pub which: u8,
    pub sampler: Sampler,
    pub blend: u8,
    pub decal: bool,
}

impl TexSlots {
    /// Slot `i` loads from here.
    pub fn set_source(&mut self, i: usize, from: Place<'_>, raw: bool) {
        self.book.sources[i] = Some(Source { of: Place { path: &[], ..from }, path: from.path.to_vec(), raw });
    }

    /// Whether what slot `i` loaded went the uncompressed path; `None` when it loaded nothing yet.
    pub fn source_raw(&self, i: usize) -> Option<bool> {
        self.book.sources[i].as_ref().map(|s| s.raw)
    }

    /// Would slot `i` load the same bytes from `now`?
    pub fn same_source(&self, i: usize, now: &Place<'_>) -> bool {
        self.book.sources[i].as_ref().is_some_and(|s| Place { path: &s.path, ..s.of }.same(now))
    }

    /// Slot `i`'s source, for a check.
    pub fn source_at(&self, i: usize) -> Option<Place<'_>> {
        self.book.sources[i].as_ref().map(|s| Place { path: &s.path, ..s.of })
    }

    /// Does the slot still want this image, and has it none but a preview?
    pub fn wants(&self, id: u32, revision: u32) -> bool {
        self.current(id, revision) && !self.landed(slot_of(id))
    }

    /// All of a texture's `.txi`, read by a decode worker, and with `raw` the file it loads from instead. The sampler to load
    /// it with, or `None` for an image the slot no longer wants, which changes nothing.
    pub fn worker_txi(&mut self, id: u32, revision: u32, txi: WorkerTxi, raw: Option<Place<'_>>) -> Option<Sampler> {
        if !self.wants(id, revision) {
            return None;
        }
        let i = slot_of(id);
        self.txi_words(i, txi.which, txi.sampler);
        if self.write_material(i, txi.blend, txi.decal) {
            self.note_coverage(i);
            self.book.table.bump_serial();
            self.settle();
        }
        if let Some(from) = raw {
            self.set_source(i, from, true);
        }
        Some(self.sampler_of(i))
    }
}
