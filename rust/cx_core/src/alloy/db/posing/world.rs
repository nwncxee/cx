//! The scene as the pose step has it: columns and tables, each where it lies.

use crate::alloy::db::db_table::INDEX_MASK;
use crate::alloy::db::emitters::Emitters;
use crate::alloy::db::piece_links::{LinkRows, Links, PieceCounts};
use crate::alloy::db::record_table::RecordTable;
use crate::alloy::db::transforms::{Quat, Row, V3};

pub const STATIC: u16 = 1 << 2;

/// `Dirty`, as far as a pose marks.
pub mod dirty {
    pub const XFORM: u32 = 1;
    pub const MATERIAL: u32 = 1 << 1;
    pub const ANIM: u32 = 1 << 3;
}

/// Whoever makes one says that all of it lies there as long as it is used, that columns have [`Self::object_count`] and [`Self::part_count`]
/// rows, and that the thread that calls is the only one that writes any of it.
#[derive(Clone, Copy)]
pub struct World {
    pub objects: *mut RecordTable,
    pub parts: *mut RecordTable,
    pub emitters: *mut Emitters,
    pub object_count: usize,
    pub part_count: usize,
    /// The transform step's, for its marks.
    pub rows: *mut Row,
    pub obj_model: *const u32,
    pub obj_part_first: *const i32,
    pub obj_part_count: *const i32,
    pub obj_attach_part: *const i32,
    pub obj_flags: *const u16,
    pub piece_head: *const u32,
    pub piece_next: *const u32,
    pub piece_counts: *mut PieceCounts,
    pub part_obj: *const u32,
    pub part_model: *const u32,
    pub part_node: *const i32,
    pub part_merged: *const u8,
    pub part_kind: *const u8,
    pub part_pos: *mut V3,
    pub part_rot: *mut Quat,
    pub part_scale: *mut f32,
    pub part_alpha: *mut f32,
    pub part_self_illum: *mut V3,
    pub part_lit_colour: *mut V3,
    pub part_lit_radius: *mut f32,
    pub part_lit_mul: *mut f32,
    pub part_lit_anim: *mut u8,
}

#[inline(always)]
pub const fn index(id: u32) -> usize {
    (id & INDEX_MASK) as usize
}

macro_rules! columns {
    ($count:ident: $($name:ident: $t:ty),*) => { $(
        #[inline(always)]
        pub fn $name(&self, i: usize) -> $t {
            if i < self.$count {
                // SAFETY: a column of a `World` has its rows.
                unsafe { self.$name.add(i).read() }
            } else {
                <$t>::default()
            }
        }
    )* };
}

macro_rules! writes {
    ($count:ident: $($set:ident $name:ident: $t:ty),*) => { $(
        #[inline(always)]
        pub fn $set(&self, i: usize, v: $t) {
            if i < self.$count {
                // SAFETY: as above, and it is the caller's to write.
                unsafe { self.$name.add(i).write(v) };
            }
        }
    )* };
}

impl World {
    columns!(object_count: obj_model: u32, obj_part_first: i32, obj_part_count: i32, obj_attach_part: i32, obj_flags: u16, piece_head: u32, piece_next: u32);
    columns!(part_count: part_obj: u32, part_model: u32, part_node: i32, part_merged: u8, part_kind: u8, part_pos: V3, part_rot: Quat, part_scale: f32, part_alpha: f32, part_self_illum: V3, part_lit_colour: V3, part_lit_radius: f32, part_lit_mul: f32, part_lit_anim: u8);
    writes!(part_count: put_pos part_pos: V3, put_rot part_rot: Quat, put_scale part_scale: f32, put_alpha part_alpha: f32, put_self_illum part_self_illum: V3, put_lit_colour part_lit_colour: V3, put_lit_radius part_lit_radius: f32, put_lit_mul part_lit_mul: f32, put_lit_anim part_lit_anim: u8);

    #[inline(always)]
    pub fn flags(&self, i: usize) -> u32 {
        if i < self.object_count {
            // SAFETY: the transform step has a row for each object.
            unsafe { (*self.rows.add(i)).flags }
        } else {
            0
        }
    }

    #[inline(always)]
    pub fn flag(&self, i: usize, more: u32) {
        if i < self.object_count {
            // SAFETY: as above.
            unsafe { (*self.rows.add(i)).flags |= more };
        }
    }

    pub fn mark_object(&self, i: usize, d: u32) {
        // SAFETY, this and the next three: whoever made the `World` says that it lies there and that nobody else has it now.
        unsafe { (*self.objects).mark(i, d, |i| self.obj_flags(i) & STATIC != 0) };
    }

    pub fn mark_part(&self, p: usize, d: u32) {
        unsafe { (*self.parts).mark(p, d, |p| self.obj_flags(index(self.part_obj(p))) & STATIC != 0) };
    }

    pub fn part_lives(&self, p: usize) -> bool {
        unsafe { (*self.parts).live_at(p) }
    }

    pub fn object_lives(&self, id: u32) -> bool {
        unsafe { (*self.objects).valid(id) }
    }

    /// The lists of pieces, to walk them.
    pub fn links(&self) -> Links<'_, Self> {
        // SAFETY: as above, and nothing else of a walk holds the counts.
        Links { rows: *self, counts: unsafe { &mut *self.piece_counts } }
    }

    /// The rows of the parts of object `i`.
    #[inline(always)]
    pub fn parts_of(&self, i: usize) -> core::ops::Range<usize> {
        let first = usize::try_from(self.obj_part_first(i)).unwrap_or(self.part_count);
        let n = usize::try_from(self.obj_part_count(i)).unwrap_or(0);
        first.min(self.part_count)..first.saturating_add(n).min(self.part_count)
    }
}

/// Nobody links or takes off a piece here.
impl LinkRows for World {
    fn rows(&self) -> usize {
        self.object_count
    }
    fn valid(&self, id: u32) -> bool {
        self.object_lives(id)
    }
    fn head(&self, i: usize) -> u32 {
        self.piece_head(i)
    }
    fn next(&self, i: usize) -> u32 {
        self.piece_next(i)
    }
    fn owner(&self, _: usize) -> u32 {
        0
    }
    fn set_head(&mut self, _: usize, _: u32) {}
    fn set_next(&mut self, _: usize, _: u32) {}
    fn set_owner(&mut self, _: usize, _: u32) {}
}
