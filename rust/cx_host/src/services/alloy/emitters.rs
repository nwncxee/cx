//! The emitters' walk over the live scene database ([`cx_core::alloy::sims::emitters`]).

use cx_core::alloy::db::emitter_models::Models;
use cx_core::alloy::db::emitters::Emitters;
use cx_core::alloy::db::scene_columns::{SceneTable, column_named};
use cx_core::alloy::sims::emitters::World;

use super::scene::scene;
use super::textures;

const PART_OBJ: usize = column_named("PartObj", 4);
const PART_MODEL: usize = column_named("PartModelRow", 4);
const PART_NODE: usize = column_named("PartNode", 4);
const PART_PARENT: usize = column_named("PartParent", 4);
const PART_KIND: usize = column_named("PartKindOf", 1);
const PART_REF_OBJ: usize = column_named("PartRefObj", 4);
const PART_DETONATE: usize = column_named("PartDetonate", 1);
const PART_SCALE: usize = column_named("PartScale", 4);
const PART_WORLD: usize = column_named("PartWorld", 64);
const PART_FADE: usize = column_named("PartFade", 4);
const PART_REVEAL: usize = column_named("PartReveal", 4);
const OBJ_SCENE: usize = column_named("ObjScene", 4);
const OBJ_MODEL: usize = column_named("ObjModelRow", 4);
const OBJ_VISIBLE: usize = column_named("ObjVisible", 1);
const OBJ_FLAGS: usize = column_named("ObjFlags", 2);
const OBJ_WORLD: usize = column_named("ObjWorld", 64);
const OBJ_ROT: usize = column_named("ObjRot", 16);
const OBJ_SPHERE: usize = column_named("ObjSphere", 16);
const OBJ_PART_FIRST: usize = column_named("ObjPartFirst", 4);
const OBJ_PART_COUNT: usize = column_named("ObjPartCount", 4);
const OBJ_ATTACH_PART: usize = column_named("ObjAttachPart", 4);
const OBJ_RUN_ROOT: usize = column_named("ObjRunRoot", 4);
const KID_PARENT: usize = column_named("_kidParent", 4);

/// The scene database there is, which lives as long as the process, with what C# has a handle of: who is an emitter, what the models say, and how
/// often each object was composed.
pub fn live(emitters: *const Emitters, models: *mut Models, composed: *const i32) -> World {
    let s = scene();
    // SAFETY: a table lives as long as its scene database, and this makes no reference that outlives the call.
    let table = |t: SceneTable| unsafe { (*s.tables[t as usize]).record() };
    World {
        parts: table(SceneTable::Parts),
        objects: table(SceneTable::Objects),
        scenes: table(SceneTable::Scenes),
        emitters,
        models,
        textures: textures::lent(),
        part_count: SceneTable::Parts.rows(),
        object_count: SceneTable::Objects.rows(),
        composed,
        part_obj: s.columns[PART_OBJ].cast(),
        part_model: s.columns[PART_MODEL].cast(),
        part_node: s.columns[PART_NODE].cast(),
        part_parent: s.columns[PART_PARENT].cast(),
        part_kind: s.columns[PART_KIND].cast(),
        part_ref_obj: s.columns[PART_REF_OBJ].cast(),
        part_detonate: s.columns[PART_DETONATE].cast(),
        part_scale: s.columns[PART_SCALE].cast(),
        part_world: s.columns[PART_WORLD].cast(),
        part_fade: s.columns[PART_FADE].cast(),
        part_reveal: s.columns[PART_REVEAL].cast(),
        obj_scene: s.columns[OBJ_SCENE].cast(),
        obj_model: s.columns[OBJ_MODEL].cast(),
        obj_visible: s.columns[OBJ_VISIBLE].cast(),
        obj_flags: s.columns[OBJ_FLAGS].cast(),
        obj_world: s.columns[OBJ_WORLD].cast(),
        obj_rot: s.columns[OBJ_ROT].cast(),
        obj_sphere: s.columns[OBJ_SPHERE].cast(),
        obj_part_first: s.columns[OBJ_PART_FIRST].cast(),
        obj_part_count: s.columns[OBJ_PART_COUNT].cast(),
        obj_attach_part: s.columns[OBJ_ATTACH_PART].cast(),
        obj_run_root: s.columns[OBJ_RUN_ROOT].cast(),
        kid_parent: s.columns[KID_PARENT].cast(),
    }
}
