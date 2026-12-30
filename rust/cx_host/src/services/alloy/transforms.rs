//! The transform step over the live scene database ([`cx_core::alloy::db::transforms`]).

use cx_core::alloy::db::scene_columns::{SceneTable, column_named};
use cx_core::alloy::db::transforms::{Shell, World};

use super::scene::scene;

const OBJ_POS: usize = column_named("ObjPos", 12);
const OBJ_ROT: usize = column_named("ObjRot", 16);
const OBJ_SCALE: usize = column_named("ObjScale", 4);
const OBJ_WORLD: usize = column_named("ObjWorld", 64);
const OBJ_SPHERE: usize = column_named("ObjSphere", 16);
const OBJ_ATTACH_TO: usize = column_named("ObjAttachTo", 4);
const OBJ_ATTACH_PART: usize = column_named("ObjAttachPart", 4);
const OBJ_ATTACH_MODE: usize = column_named("ObjAttachMode", 1);
const OBJ_PART_FIRST: usize = column_named("ObjPartFirst", 4);
const OBJ_PART_COUNT: usize = column_named("ObjPartCount", 4);
const OBJ_FLAGS: usize = column_named("ObjFlags", 2);
const OBJ_SEAM_FLAGS: usize = column_named("ObjSeamFlags", 4);
const OBJ_RUN_ROOT: usize = column_named("ObjRunRoot", 4);
const OBJ_SCENE: usize = column_named("ObjScene", 4);
const OBJ_KIND: usize = column_named("ObjKindOf", 1);
const OBJ_FACADE: usize = column_named("ObjFacade", 8);
const OBJ_LOD_SHOWN: usize = column_named("ObjLodShown", 1);
const OBJ_SEAM_PREV: usize = column_named("ObjSeamPrevPos", 12);
const OBJ_MIST_PREV: usize = column_named("ObjMistPrev", 12);
const KID_PARENT: usize = column_named("_kidParent", 4);
const TEXT_OFFSET: usize = column_named("TextPosOffset", 12);
const TEXT_BEHAVIOUR: usize = column_named("TextOffsetBehavior", 8);
const HIT_CLASS: usize = column_named("HitObjClass", 1);
const HIT_RADIUS: usize = column_named("HitObjSphereR", 4);
const PART_OBJ: usize = column_named("PartObj", 4);
const PART_PARENT: usize = column_named("PartParent", 4);
const PART_REF_OBJ: usize = column_named("PartRefObj", 4);
const PART_POS: usize = column_named("PartPos", 12);
const PART_ROT: usize = column_named("PartRot", 16);
const PART_SCALE: usize = column_named("PartScale", 4);
const PART_WORLD: usize = column_named("PartWorld", 64);
const SCENE_IS_WORLD: usize = column_named("SceneIsWorld", 1);

/// The scene database there is, which lives as long as the process, its objects' shells laid out as C# says.
pub fn live(shell: Shell) -> World {
    let s = scene();
    let table = |t: SceneTable| {
        let rows = s.tables[t as usize];
        // SAFETY: a table lives as long as its scene database, and this makes no reference that outlives the call.
        unsafe { (*rows).record_mut() }
    };
    World {
        objects: table(SceneTable::Objects),
        parts: table(SceneTable::Parts),
        scenes: table(SceneTable::Scenes),
        object_count: SceneTable::Objects.rows(),
        part_count: SceneTable::Parts.rows(),
        scene_count: SceneTable::Scenes.rows(),
        shell,
        obj_pos: s.columns[OBJ_POS].cast(),
        obj_rot: s.columns[OBJ_ROT].cast(),
        obj_scale: s.columns[OBJ_SCALE].cast(),
        obj_world: s.columns[OBJ_WORLD].cast(),
        obj_sphere: s.columns[OBJ_SPHERE].cast(),
        obj_attach_to: s.columns[OBJ_ATTACH_TO].cast(),
        obj_attach_part: s.columns[OBJ_ATTACH_PART].cast(),
        obj_attach_mode: s.columns[OBJ_ATTACH_MODE].cast(),
        obj_part_first: s.columns[OBJ_PART_FIRST].cast(),
        obj_part_count: s.columns[OBJ_PART_COUNT].cast(),
        obj_flags: s.columns[OBJ_FLAGS].cast(),
        obj_seam_flags: s.columns[OBJ_SEAM_FLAGS].cast(),
        obj_run_root: s.columns[OBJ_RUN_ROOT].cast(),
        obj_scene: s.columns[OBJ_SCENE].cast(),
        obj_kind: s.columns[OBJ_KIND].cast(),
        obj_facade: s.columns[OBJ_FACADE].cast(),
        obj_lod_shown: s.columns[OBJ_LOD_SHOWN].cast(),
        obj_seam_prev: s.columns[OBJ_SEAM_PREV].cast(),
        obj_mist_prev: s.columns[OBJ_MIST_PREV].cast(),
        kid_parent: s.columns[KID_PARENT].cast(),
        text_offset: s.columns[TEXT_OFFSET].cast(),
        text_behaviour: s.columns[TEXT_BEHAVIOUR].cast(),
        hit_class: s.columns[HIT_CLASS].cast(),
        hit_radius: s.columns[HIT_RADIUS].cast(),
        part_obj: s.columns[PART_OBJ].cast(),
        part_parent: s.columns[PART_PARENT].cast(),
        part_ref_obj: s.columns[PART_REF_OBJ].cast(),
        part_pos: s.columns[PART_POS].cast(),
        part_rot: s.columns[PART_ROT].cast(),
        part_scale: s.columns[PART_SCALE].cast(),
        part_world: s.columns[PART_WORLD].cast(),
        scene_is_world: s.columns[SCENE_IS_WORLD].cast(),
    }
}
