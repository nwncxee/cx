//! The scene as the step has it: what the pose step and the transform step have of it, and those two.

use crate::alloy::db::cloths::Cloths;
use crate::alloy::db::poses::Poses;
use crate::alloy::db::posing::{self, Posing};
use crate::alloy::db::skins::Skins;
use crate::alloy::db::transforms::{self, V3, Xforms};

pub(in crate::alloy::db) use posing::index;
pub(super) use transforms::CREATURE;

/// Whoever makes one says of [`Self::x`] and [`Self::p`] what each of them wants said, that both are of one scene, that the columns beside them
/// have as many rows, and that nobody else is in a call of [`Self::xforms`], [`Self::posing`], [`Self::skins`], [`Self::cloths`] or
/// [`Self::poses`] while this is used.
#[derive(Clone, Copy)]
pub struct World {
    pub x: transforms::World,
    pub p: posing::World,
    pub scene_anim_on: *const u8,
    /// Where an object was when the wind and the mist last heard of it.
    pub seam_prev: *mut V3,
    pub mist_prev: *mut V3,
    pub xforms: *mut Xforms,
    pub posing: *mut Posing,
    pub part_enabled: *const u8,
    /// The first of a part's matrices among all there are, below 0 when it has none.
    pub part_bone_base: *mut i32,
    pub skins: *mut Skins,
    pub cloths: *mut Cloths,
    pub poses: *mut Poses,
}

/// How far up a tree its root is looked for: as far as C# goes down one for a name (`SceneDb.PieceDepthCap`).
const TREE_DEEP: usize = 8;

impl World {
    // SAFETY of all of these: whoever made it says that it lies there; what is made of a pointer here is used up before the next is.
    #[inline(always)]
    pub(in crate::alloy::db) fn xf(&self) -> &mut Xforms {
        unsafe { &mut *self.xforms }
    }

    #[inline(always)]
    pub(super) fn pose(&self) -> &mut Posing {
        unsafe { &mut *self.posing }
    }

    #[inline(always)]
    pub(in crate::alloy::db) fn skin(&self) -> &mut Skins {
        unsafe { &mut *self.skins }
    }

    #[inline(always)]
    pub(in crate::alloy::db) fn cloth(&self) -> &mut Cloths {
        unsafe { &mut *self.cloths }
    }

    #[inline(always)]
    pub(in crate::alloy::db) fn poses(&self) -> &mut Poses {
        unsafe { &mut *self.poses }
    }

    #[inline(always)]
    pub(in crate::alloy::db) fn part_enabled(&self, p: usize) -> bool {
        p < self.p.part_count && unsafe { self.part_enabled.add(p).read() } != 0
    }

    #[inline(always)]
    pub(in crate::alloy::db) fn bone_base(&self, p: usize) -> i32 {
        if p < self.p.part_count { unsafe { self.part_bone_base.add(p).read() } } else { -1 }
    }

    #[inline(always)]
    pub(in crate::alloy::db) fn put_bone_base(&self, p: usize, at: i32) {
        if p < self.p.part_count {
            unsafe { self.part_bone_base.add(p).write(at) };
        }
    }

    #[inline(always)]
    pub(super) fn unflag(&self, i: usize, less: u32) {
        if i < self.p.object_count {
            unsafe { (*self.p.rows.add(i)).flags &= !less };
        }
    }

    #[inline(always)]
    pub(super) fn marked(&self, i: usize, m: u8) -> bool {
        i < self.p.object_count && unsafe { (*self.p.rows.add(i)).marks } & m != 0
    }

    pub(super) fn vis_scale(&self, i: usize) -> f32 {
        if i < self.p.object_count { unsafe { (*self.p.rows.add(i)).vis_scale } } else { 1.0 }
    }

    pub(super) fn put_vis_scale(&self, i: usize, s: f32) {
        if i < self.p.object_count {
            unsafe { (*self.p.rows.add(i)).vis_scale = s };
        }
    }

    #[inline(always)]
    pub(super) fn seam_prev(&self, i: usize) -> V3 {
        if i < self.x.object_count { unsafe { self.seam_prev.add(i).read() } } else { [0.0; 3] }
    }

    #[inline(always)]
    pub(super) fn mist_prev(&self, i: usize) -> V3 {
        if i < self.x.object_count { unsafe { self.mist_prev.add(i).read() } } else { [0.0; 3] }
    }

    pub(super) fn put_seam_prev(&self, i: usize, v: V3) {
        if i < self.x.object_count {
            unsafe { self.seam_prev.add(i).write(v) };
        }
    }

    pub(super) fn put_mist_prev(&self, i: usize, v: V3) {
        if i < self.x.object_count {
            unsafe { self.mist_prev.add(i).write(v) };
        }
    }

    #[inline(always)]
    pub(super) fn in_wind(&self, i: usize) -> bool {
        self.x.obj_seam_flags(i) & transforms::WIND != 0
    }

    /// Where object `i` was composed.
    #[inline(always)]
    pub(super) fn place(&self, i: usize) -> V3 {
        if i < self.x.object_count {
            // the last row alone, of the four
            unsafe { self.x.obj_world.add(i).cast::<[f32; 4]>().add(3).cast::<V3>().read() }
        } else {
            [0.0; 3]
        }
    }

    /// Object `i` is so large or so far away that a box around it may have no size that is a number.
    pub(super) fn beyond_measure(&self, i: usize) -> bool {
        const FAR: f32 = 1e18;
        self.x.obj_world(i).iter().any(|v| !(v.abs() < FAR))
    }

    /// The scene of object `i`, when there is one.
    #[inline(always)]
    pub(super) fn scene_of(&self, i: usize) -> Option<usize> {
        let s = self.x.obj_scene(i);
        self.x.scenes().valid(s).then(|| posing::index(s))
    }

    pub(super) fn scene_plays(&self, s: usize) -> bool {
        s < self.x.scene_count && unsafe { self.scene_anim_on.add(s).read() } != 0
    }

    /// The object whose tree object `i` is a piece of, or itself.
    pub(in crate::alloy::db) fn tree_root(&self, mut i: usize) -> usize {
        for _ in 0..TREE_DEEP {
            let up = self.x.obj_attach_to(i);
            if self.x.obj_seam_flags(i) & self.x.shell.piece == 0 || !self.x.lives(up) {
                break;
            }
            i = posing::index(up);
        }
        i
    }
}
