//! The route of a pass over the live scene database ([`cx_core::alloy::db::route`]).

use cx_core::alloy::db::route::{Material, Scene};
use cx_core::alloy::db::scene_columns::column_named;

use super::scene::scene;
use super::stage;

const PART_DISSOLVE: usize = column_named("PartDissolve", 4);
const PART_SLOT: usize = column_named("PartSlot", 4);
const PART_MATERIAL: usize = column_named("PartMtl", size_of::<Material>());
const OBJ_WORLD: usize = column_named("ObjWorld", 64);

/// The scene database there is, which lives as long as the process.
pub fn live() -> Scene {
    let columns = &scene().columns;
    Scene {
        db: stage::live(),
        part_dissolve: columns[PART_DISSOLVE].cast(),
        part_slot: columns[PART_SLOT].cast(),
        part_material: columns[PART_MATERIAL].cast(),
        obj_world: columns[OBJ_WORLD].cast(),
    }
}
