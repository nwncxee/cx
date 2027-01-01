//! What an animated object does in a frame, over the live scene database ([`cx_core::alloy::db::steps`]).

use cx_core::alloy::db::posing::{self, Posing};
use cx_core::alloy::db::scene_columns::column_named;
use cx_core::alloy::db::steps::World;
use cx_core::alloy::db::transforms::{self, Xforms};

use super::scene::scene;

const SCENE_ANIM_ON: usize = column_named("SceneAnimOn", 1);
const OBJ_SEAM_PREV: usize = column_named("ObjSeamPrevPos", 12);
const OBJ_MIST_PREV: usize = column_named("ObjMistPrev", 12);

/// What the two other steps go over, which lives as long as the process, and those two.
pub fn live(x: transforms::World, p: posing::World, xforms: *mut Xforms, posing: *mut Posing) -> World {
    let s = scene();
    World { x, p, scene_anim_on: s.columns[SCENE_ANIM_ON].cast(), seam_prev: s.columns[OBJ_SEAM_PREV].cast(), mist_prev: s.columns[OBJ_MIST_PREV].cast(), xforms, posing }
}
