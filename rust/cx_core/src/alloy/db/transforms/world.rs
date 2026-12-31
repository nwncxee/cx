//! The scene as the transform step has it: columns and tables, each where it lies.

use super::math::{Mat, Quat, V3};
use crate::alloy::db::db_table::INDEX_MASK;
use crate::alloy::db::record_table::RecordTable;

pub const CREATURE: u16 = 1;
pub const STATIC: u16 = 1 << 2;
/// `SeamFlag.Wind` and `SeamFlag.Composed`.
pub const WIND: u32 = 1 << 2;

/// How far into the shell of an object the game reads what it is told by, place and turn, `w` first, and which behaviour it put there. The shell
/// is C#'s own block, laid out as the engine's object.
#[derive(Clone, Copy, Debug, Default)]
#[repr(C)]
pub struct Shell {
    pub behaviour: i32,
    pub pos: i32,
    pub rot: i32,
    /// `SeamFlag.Composed`: an object that is a piece of its carrier's tree.
    pub piece: u32,
}

/// Whoever makes one says that all of it lies there as long as it is used, that columns have [`Self::object_count`], [`Self::part_count`] and
/// [`Self::scene_count`] rows, that a shell is one, and that the thread that calls is the only one that writes any of it but for the matrices
/// of parts a stage worker has.
#[derive(Clone, Copy)]
pub struct World {
    pub objects: *mut RecordTable,
    pub parts: *mut RecordTable,
    pub scenes: *const RecordTable,
    pub object_count: usize,
    pub part_count: usize,
    pub scene_count: usize,
    pub shell: Shell,
    pub obj_pos: *mut V3,
    pub obj_rot: *mut Quat,
    pub obj_scale: *const f32,
    pub obj_world: *mut Mat,
    pub obj_sphere: *mut [f32; 4],
    pub obj_attach_to: *const u32,
    pub obj_attach_part: *const i32,
    pub obj_attach_mode: *const u8,
    pub obj_part_first: *const i32,
    pub obj_part_count: *const i32,
    pub obj_flags: *const u16,
    pub obj_seam_flags: *const u32,
    pub obj_run_root: *const u32,
    pub obj_scene: *const u32,
    pub obj_kind: *const u8,
    pub obj_facade: *const usize,
    pub obj_lod_shown: *mut u8,
    pub obj_seam_prev: *const V3,
    pub obj_mist_prev: *const V3,
    pub kid_parent: *const u32,
    pub text_offset: *const V3,
    pub text_behaviour: *mut usize,
    pub hit_class: *const u8,
    pub hit_radius: *const f32,
    pub part_obj: *const u32,
    pub part_parent: *const i32,
    pub part_ref_obj: *const u32,
    pub part_pos: *const V3,
    pub part_rot: *const Quat,
    pub part_scale: *const f32,
    pub part_world: *mut Mat,
    pub scene_is_world: *const u8,
}

#[inline]
pub fn index(id: u32) -> usize {
    (id & INDEX_MASK) as usize
}

/// How often the list of marked rows was taken, and how long it is.
#[inline(always)]
pub fn list_mark(t: &RecordTable) -> i64 {
    i64::from(t.head().takes) << 32 | i64::from(t.head().dirty_n)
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
    columns!(object_count: obj_pos: V3, obj_rot: Quat, obj_scale: f32, obj_world: Mat, obj_sphere: [f32; 4], obj_attach_to: u32, obj_attach_part: i32, obj_attach_mode: u8, obj_part_first: i32, obj_part_count: i32, obj_flags: u16, obj_seam_flags: u32, obj_run_root: u32, obj_scene: u32, obj_kind: u8, obj_facade: usize, obj_lod_shown: u8, obj_seam_prev: V3, obj_mist_prev: V3, kid_parent: u32, text_offset: V3, text_behaviour: usize, hit_class: u8, hit_radius: f32);
    columns!(part_count: part_obj: u32, part_parent: i32, part_ref_obj: u32, part_pos: V3, part_rot: Quat, part_scale: f32, part_world: Mat);
    columns!(scene_count: scene_is_world: u8);
    writes!(object_count: put_pos obj_pos: V3, put_rot obj_rot: Quat, put_world obj_world: Mat, put_sphere obj_sphere: [f32; 4], put_lod_shown obj_lod_shown: u8, put_text_behaviour text_behaviour: usize);
    writes!(part_count: put_part_world part_world: Mat);

    // SAFETY, all of these: whoever made the `World` says that it lies there and that nobody else has it now; none is held across another.
    #[inline(always)]
    pub fn objects(&self) -> &RecordTable {
        unsafe { &*self.objects }
    }
    #[inline(always)]
    pub fn parts(&self) -> &RecordTable {
        unsafe { &*self.parts }
    }
    #[inline(always)]
    pub fn scenes(&self) -> &RecordTable {
        unsafe { &*self.scenes }
    }

    pub fn mark_object(&self, i: usize, d: u32) {
        unsafe { (*self.objects).mark(i, d, |i| self.obj_flags(i) & STATIC != 0) };
    }

    pub fn mark_part(&self, p: usize, d: u32) {
        unsafe { (*self.parts).mark(p, d, |p| self.obj_flags(index(self.part_obj(p))) & STATIC != 0) };
    }

    /// The list of marked objects as one number: the same one, and nothing was marked since.
    #[inline(always)]
    pub fn marked(&self) -> i64 {
        list_mark(self.objects())
    }

    #[inline(always)]
    pub fn lives(&self, obj: u32) -> bool {
        self.objects().valid(obj)
    }

    /// The part of a row, when there is one.
    #[inline(always)]
    pub fn live_part(&self, p: i32) -> Option<usize> {
        usize::try_from(p).ok().filter(|&p| p < self.part_count && self.parts().live_at(p))
    }

    /// The row of the part `id` names, while that is the part it named.
    #[inline(always)]
    pub fn part_of_id(&self, id: u32) -> Option<usize> {
        self.parts().valid(id).then_some(index(id)).filter(|&p| p < self.part_count)
    }

    /// The rows of the parts of object `i`.
    #[inline(always)]
    pub fn parts_of(&self, i: usize) -> core::ops::Range<usize> {
        let first = usize::try_from(self.obj_part_first(i)).unwrap_or(self.part_count);
        let n = usize::try_from(self.obj_part_count(i)).unwrap_or(0);
        first.min(self.part_count)..first.saturating_add(n).min(self.part_count)
    }

    /// The behaviour the game put on object `i` itself.
    #[inline(always)]
    pub fn behaviour(&self, i: usize) -> usize {
        let shell = self.obj_facade(i);
        if shell == 0 {
            return 0;
        }
        // SAFETY: the shell of a row is one or none, and the place in it is C#'s.
        unsafe { (shell as *const u8).offset(self.shell.behaviour as isize).cast::<usize>().read_unaligned() }
    }

    /// The game is told where object `i` is and how it is turned.
    pub fn tell(&self, i: usize, pos: V3, [x, y, z, w]: Quat) {
        let shell = self.obj_facade(i);
        if shell != 0 {
            // SAFETY: as above.
            unsafe {
                (shell as *mut u8).offset(self.shell.pos as isize).cast::<V3>().write_unaligned(pos);
                (shell as *mut u8).offset(self.shell.rot as isize).cast::<Quat>().write_unaligned([w, x, y, z]);
            }
        }
    }

    /// Whether object `i` is part of the tree of whoever it is attached to, and not only referred to by it.
    #[inline(always)]
    pub fn is_piece(&self, i: usize) -> bool {
        if self.obj_seam_flags(i) & self.shell.piece == 0 {
            return false;
        }
        let a = usize::try_from(self.obj_attach_part(i)).unwrap_or(usize::MAX);
        a >= self.part_count || self.part_ref_obj(a) != self.objects().id_at(i)
    }

    /// Whether object `i` is a creature that nobody carries.
    #[inline(always)]
    pub fn walks(&self, i: usize) -> bool {
        self.obj_flags(i) & CREATURE != 0 && !self.is_piece(i) && self.obj_attach_to(i) == 0 && self.kid_parent(i) == 0
    }
}
