//! The stage of a pass over the live scene database ([`cx_core::alloy::db::stage`]).

use cx_core::alloy::db::scene_columns::{SceneTable, column_named};
use cx_core::alloy::db::stage::Scene;

use super::scene::scene;
use super::scene_tables::SceneRows;

const PART_OBJ: usize = column_named("PartObj", 4);
const OBJ_UNSEEN: usize = column_named("ObjUnseen", 8);
const OBJ_ROOT: usize = column_named("ObjRunRoot", 4);
const OBJ_ATTACH: usize = column_named("ObjAttachTo", 4);
const OBJ_FLAGS: usize = column_named("ObjFlags", 2);
const OBJ_SEAM: usize = column_named("ObjSeamFlags", 4);
const OBJ_TINT: usize = column_named("ObjTint", 16);
const OBJ_EMISSIVE: usize = column_named("ObjEmissive", 12);
const OBJ_SCENE: usize = column_named("ObjScene", 4);
const OBJ_VISIBLE: usize = column_named("ObjVisible", 1);
const OBJ_SPHERE: usize = column_named("ObjSphere", 16);
const OBJ_LOD_SHOWN: usize = column_named("ObjLodShown", 1);
const PART_WORLD: usize = column_named("PartWorld", 64);
const PART_ALPHA: usize = column_named("PartAlpha", 4);
const PART_FADE: usize = column_named("PartFade", 4);
const PART_SELF_ILLUM: usize = column_named("PartSelfIllum", 12);
const PART_REVEAL: usize = column_named("PartReveal", 4);
const PART_ENABLED: usize = column_named("PartEnabled", 1);
const PART_MERGED: usize = column_named("PartMerged", 1);
const PART_LOD_TREE: usize = column_named("PartLodTree", 1);
const SCENE_IS_WORLD: usize = column_named("SceneIsWorld", 1);

/// The scene database there is, which lives as long as the process.
pub fn live() -> Scene {
    let s = scene();
    of(&s.columns, |t| s.tables[t as usize], SceneTable::Parts.rows(), SceneTable::Objects.rows())
}

/// One of these columns, in the order of [`COLUMNS`](cx_core::alloy::db::scene_columns::COLUMNS), and tables, with so many rows.
pub fn of(columns: &[*mut u8], table: impl Fn(SceneTable) -> *mut SceneRows, parts: usize, objects: usize) -> Scene {
    // SAFETY: a table lives as long as its scene database, and this makes no reference that outlives the call.
    let record = |t| unsafe { (*table(t)).record() };
    Scene {
        parts: record(SceneTable::Parts),
        objects: record(SceneTable::Objects),
        part_count: parts,
        object_count: objects,
        part_obj: columns[PART_OBJ].cast(),
        obj_unseen: columns[OBJ_UNSEEN].cast(),
        obj_root: columns[OBJ_ROOT].cast(),
        obj_attach: columns[OBJ_ATTACH].cast(),
        obj_flags: columns[OBJ_FLAGS].cast(),
        obj_seam: columns[OBJ_SEAM].cast(),
        obj_tint: columns[OBJ_TINT].cast(),
        obj_emissive: columns[OBJ_EMISSIVE].cast(),
        obj_scene: columns[OBJ_SCENE].cast(),
        obj_visible: columns[OBJ_VISIBLE].cast(),
        obj_sphere: columns[OBJ_SPHERE].cast(),
        obj_lod_shown: columns[OBJ_LOD_SHOWN].cast(),
        part_world: columns[PART_WORLD].cast(),
        part_alpha: columns[PART_ALPHA].cast(),
        part_fade: columns[PART_FADE].cast(),
        part_self_illum: columns[PART_SELF_ILLUM].cast(),
        part_reveal: columns[PART_REVEAL].cast(),
        part_enabled: columns[PART_ENABLED].cast(),
        part_merged: columns[PART_MERGED].cast(),
        part_lod_tree: columns[PART_LOD_TREE].cast(),
        scenes: record(SceneTable::Scenes),
        scene_is_world: columns[SCENE_IS_WORLD].cast(),
    }
}
