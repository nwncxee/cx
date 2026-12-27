//! The draw order over the live scene database ([`cx_core::alloy::db::order`]).

use cx_core::alloy::db::order::Scene;
use cx_core::alloy::db::scene_columns::{SceneTable, column_named};

use super::scene::scene;

const PART_OBJ: usize = column_named("PartObj", 4);
const OBJ_FLAGS: usize = column_named("ObjFlags", 2);

/// The scene database there is, which lives as long as the process.
pub fn live() -> Scene {
    let s = scene();
    Scene {
        part_obj: s.columns[PART_OBJ].cast(),
        obj_flags: s.columns[OBJ_FLAGS].cast(),
        parts: SceneTable::Parts.rows(),
        objects: SceneTable::Objects.rows(),
    }
}
