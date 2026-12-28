//! The light rig over the live scene database ([`cx_core::alloy::db::rig`]).

use cx_core::alloy::db::rig::Scene;
use cx_core::alloy::db::scene_columns::{SceneTable, column_named};

use super::scene::scene;

const PART_OBJ: usize = column_named("PartObj", 4);
const PART_WORLD: usize = column_named("PartWorld", 64);
const PART_LIT: usize = column_named("PartLit", 4);
const PART_LIT_ANIM: usize = column_named("PartLitAnim", 1);
const PART_LIT_COLOUR: usize = column_named("PartLitColour", 12);
const PART_LIT_RADIUS: usize = column_named("PartLitRadius", 4);
const PART_LIT_MUL: usize = column_named("PartLitMul", 4);
const OBJ_VISIBLE: usize = column_named("ObjVisible", 1);
const OBJ_FLAGS: usize = column_named("ObjFlags", 2);
const OBJ_SCENE: usize = column_named("ObjScene", 4);
const OBJ_ATTACH_TO: usize = column_named("ObjAttachTo", 4);
const LIT_OBJ: usize = column_named("LitObj", 4);
const LIT_PART: usize = column_named("LitPart", 4);
const LIT_TILE: usize = column_named("LitTile", 4);
const LIT_POS: usize = column_named("LitPos", 12);
const LIT_COLOUR: usize = column_named("LitColour", 12);
const LIT_RANGE: usize = column_named("LitRange", 4);
const LIT_MULTIPLIER: usize = column_named("LitMultiplier", 4);
const LIT_SHADOW: usize = column_named("LitShadow", 1);
const LIT_AMBIENT_ONLY: usize = column_named("LitAmbientOnly", 1);
const TILE_LIGHT_IDS: usize = column_named("TileLightIds", 4);

/// The scene database there is, which lives as long as the process.
pub fn live() -> Scene {
    let s = scene();
    // SAFETY: a table lives as long as its scene database, and this makes no reference that outlives the call.
    let table = |t: SceneTable| unsafe { (*s.tables[t as usize]).record() };
    Scene {
        parts: table(SceneTable::Parts),
        objects: table(SceneTable::Objects),
        lights: table(SceneTable::Lights),
        tiles: table(SceneTable::Tiles),
        scenes: table(SceneTable::Scenes),
        part_count: SceneTable::Parts.rows(),
        object_count: SceneTable::Objects.rows(),
        light_count: SceneTable::Lights.rows(),
        part_obj: s.columns[PART_OBJ].cast(),
        part_world: s.columns[PART_WORLD].cast(),
        part_lit: s.columns[PART_LIT].cast(),
        part_lit_anim: s.columns[PART_LIT_ANIM].cast(),
        part_lit_colour: s.columns[PART_LIT_COLOUR].cast(),
        part_lit_radius: s.columns[PART_LIT_RADIUS].cast(),
        part_lit_mul: s.columns[PART_LIT_MUL].cast(),
        obj_visible: s.columns[OBJ_VISIBLE].cast(),
        obj_flags: s.columns[OBJ_FLAGS].cast(),
        obj_scene: s.columns[OBJ_SCENE].cast(),
        obj_attach_to: s.columns[OBJ_ATTACH_TO].cast(),
        lit_obj: s.columns[LIT_OBJ].cast(),
        lit_part: s.columns[LIT_PART].cast(),
        lit_tile: s.columns[LIT_TILE].cast(),
        lit_pos: s.columns[LIT_POS].cast(),
        lit_colour: s.columns[LIT_COLOUR].cast(),
        lit_range: s.columns[LIT_RANGE].cast(),
        lit_multiplier: s.columns[LIT_MULTIPLIER].cast(),
        lit_shadow: s.columns[LIT_SHADOW].cast(),
        lit_ambient_only: s.columns[LIT_AMBIENT_ONLY].cast(),
        tile_light_ids: s.columns[TILE_LIGHT_IDS].cast(),
    }
}
