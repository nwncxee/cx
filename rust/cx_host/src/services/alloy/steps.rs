//! What an animated object does in a frame, over the live scene database ([`cx_core::alloy::db::steps`]).

use cx_core::alloy::db::poses::Poses;
use cx_core::alloy::db::posing::{self, Posing};
use cx_core::alloy::db::scene_columns::column_named;
use cx_core::alloy::db::skins::Skins;
use cx_core::alloy::db::steps::World;
use cx_core::alloy::db::transforms::{self, Xforms};

use super::scene::scene;

const SCENE_ANIM_ON: usize = column_named("SceneAnimOn", 1);
const OBJ_SEAM_PREV: usize = column_named("ObjSeamPrevPos", 12);
const OBJ_MIST_PREV: usize = column_named("ObjMistPrev", 12);
const PART_ENABLED: usize = column_named("PartEnabled", 1);
const PART_BONE_BASE: usize = column_named("PartBoneBase", 4);

/// What the two other steps go over, which lives as long as the process, those two, the skins and the palettes.
pub fn live(x: transforms::World, p: posing::World, xforms: *mut Xforms, posing: *mut Posing, skins: *mut Skins, poses: *mut Poses) -> World {
    let s = scene();
    World {
        x,
        p,
        scene_anim_on: s.columns[SCENE_ANIM_ON].cast(),
        seam_prev: s.columns[OBJ_SEAM_PREV].cast(),
        mist_prev: s.columns[OBJ_MIST_PREV].cast(),
        xforms,
        posing,
        part_enabled: s.columns[PART_ENABLED].cast(),
        part_bone_base: s.columns[PART_BONE_BASE].cast(),
        skins,
        poses,
    }
}
