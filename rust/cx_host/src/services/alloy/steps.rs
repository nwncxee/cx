//! What an animated object does in a frame, over the live scene database ([`cx_core::alloy::db::steps`]).

use cx_core::alloy::core::world_impulses::WorldImpulsesCore;
use cx_core::alloy::db::box_grid::BoxGrid;
use cx_core::alloy::db::cloths::{Cloths, Place, Wind};
use cx_core::alloy::db::poses::Poses;
use cx_core::alloy::db::posing::{self, Posing};
use cx_core::alloy::db::scene_columns::column_named;
use cx_core::alloy::db::skins::Skins;
use cx_core::alloy::db::steps::World;
use cx_core::alloy::db::transforms::{self, Xforms};

use super::scene::scene;
use crate::platform::clock::{monotonic_ticks, tick_frequency};

const SCENE_ANIM_ON: usize = column_named("SceneAnimOn", 1);
const OBJ_SEAM_PREV: usize = column_named("ObjSeamPrevPos", 12);
const OBJ_MIST_PREV: usize = column_named("ObjMistPrev", 12);
const PART_ENABLED: usize = column_named("PartEnabled", 1);
const PART_BONE_BASE: usize = column_named("PartBoneBase", 4);

const OBJ_VISIBLE: usize = column_named("ObjVisible", 1);
const OBJ_GUST: usize = column_named("ObjSeamWind", 4);
const OBJ_CLASS: usize = column_named("ObjModelClass", 1);
const PART_MESH: usize = column_named("PartMesh", 4);
const PART_RECIPE: usize = column_named("PartRecipe", 4);
const PART_SLOT: usize = column_named("PartSlot", 4);
const PART_LO: usize = column_named("PartBMin", 12);
const PART_HI: usize = column_named("PartBMax", 12);
const PART_SHAPE: usize = column_named("PartShape", 8);

/// Where cloth hangs: the scene there is, and what C# has a handle of, all of which lives as long as the process.
pub fn hangs(grid: *const BoxGrid, wind: *mut Wind, impulses: *mut WorldImpulsesCore, skinned: fn(i32) -> bool, write: fn(i32, &[[f32; 3]], Option<&[[f32; 2]]>) -> bool) -> Place {
    let s = scene();
    Place {
        obj_visible: s.columns[OBJ_VISIBLE].cast(),
        obj_gust: s.columns[OBJ_GUST].cast(),
        obj_class: s.columns[OBJ_CLASS].cast(),
        part_mesh: s.columns[PART_MESH].cast(),
        part_recipe: s.columns[PART_RECIPE].cast(),
        part_slot: s.columns[PART_SLOT].cast(),
        part_lo: s.columns[PART_LO].cast(),
        part_hi: s.columns[PART_HI].cast(),
        part_shape: s.columns[PART_SHAPE].cast(),
        grid,
        wind,
        impulses,
        skinned,
        write,
        ticks: monotonic_ticks,
        tick_rate: tick_frequency(),
    }
}

/// What the two other steps go over, which lives as long as the process, those two, the skins, the cloth and the palettes.
pub fn live(x: transforms::World, p: posing::World, xforms: *mut Xforms, posing: *mut Posing, skins: *mut Skins, cloths: *mut Cloths, poses: *mut Poses) -> World {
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
        cloths,
        poses,
    }
}
