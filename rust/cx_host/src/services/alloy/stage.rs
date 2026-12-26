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
    }
}
