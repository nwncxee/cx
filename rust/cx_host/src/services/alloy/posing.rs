//! The pose step over the live scene database ([`cx_core::alloy::db::posing`]).

use cx_core::alloy::db::emitters::Emitters;
use cx_core::alloy::db::posing::World;
use cx_core::alloy::db::scene_columns::{SceneTable, column_named};
use cx_core::alloy::db::transforms::Row;

use super::scene::scene;

const OBJ_MODEL: usize = column_named("ObjModelRow", 4);
const OBJ_PART_FIRST: usize = column_named("ObjPartFirst", 4);
const OBJ_PART_COUNT: usize = column_named("ObjPartCount", 4);
const OBJ_ATTACH_PART: usize = column_named("ObjAttachPart", 4);
const OBJ_FLAGS: usize = column_named("ObjFlags", 2);
const PIECE_HEAD: usize = column_named("ObjSeamAppendHead", 4);
const PIECE_NEXT: usize = column_named("ObjSeamAppendNext", 4);
const PART_OBJ: usize = column_named("PartObj", 4);
const PART_MODEL: usize = column_named("PartModelRow", 4);
const PART_NODE: usize = column_named("PartNode", 4);
const PART_MERGED: usize = column_named("PartMerged", 1);
const PART_KIND: usize = column_named("PartKindOf", 1);
const PART_POS: usize = column_named("PartPos", 12);
const PART_ROT: usize = column_named("PartRot", 16);
const PART_SCALE: usize = column_named("PartScale", 4);
const PART_ALPHA: usize = column_named("PartAlpha", 4);
const PART_SELF_ILLUM: usize = column_named("PartSelfIllum", 12);
const PART_LIT_COLOUR: usize = column_named("PartLitColour", 12);
const PART_LIT_RADIUS: usize = column_named("PartLitRadius", 4);
const PART_LIT_MUL: usize = column_named("PartLitMul", 4);
const PART_LIT_ANIM: usize = column_named("PartLitAnim", 1);

/// The scene database there is, which lives as long as the process, with what C# has a handle of: the numbers of the emitters, and the rows the
/// transform step has for the objects.
pub fn live(emitters: *mut Emitters, rows: *mut Row) -> World {
    let s = scene();
    let table = |t: SceneTable| {
        let rows = s.tables[t as usize];
        // SAFETY: a table lives as long as its scene database, and this makes no reference that outlives the call.
        unsafe { (*rows).record_mut() }
    };
    World {
        objects: table(SceneTable::Objects),
        parts: table(SceneTable::Parts),
        emitters,
        object_count: SceneTable::Objects.rows(),
        part_count: SceneTable::Parts.rows(),
        rows,
        obj_model: s.columns[OBJ_MODEL].cast(),
        obj_part_first: s.columns[OBJ_PART_FIRST].cast(),
        obj_part_count: s.columns[OBJ_PART_COUNT].cast(),
        obj_attach_part: s.columns[OBJ_ATTACH_PART].cast(),
        obj_flags: s.columns[OBJ_FLAGS].cast(),
        piece_head: s.columns[PIECE_HEAD].cast(),
        piece_next: s.columns[PIECE_NEXT].cast(),
        piece_counts: s.piece_counts(),
        part_obj: s.columns[PART_OBJ].cast(),
        part_model: s.columns[PART_MODEL].cast(),
        part_node: s.columns[PART_NODE].cast(),
        part_merged: s.columns[PART_MERGED].cast(),
        part_kind: s.columns[PART_KIND].cast(),
        part_pos: s.columns[PART_POS].cast(),
        part_rot: s.columns[PART_ROT].cast(),
        part_scale: s.columns[PART_SCALE].cast(),
        part_alpha: s.columns[PART_ALPHA].cast(),
        part_self_illum: s.columns[PART_SELF_ILLUM].cast(),
        part_lit_colour: s.columns[PART_LIT_COLOUR].cast(),
        part_lit_radius: s.columns[PART_LIT_RADIUS].cast(),
        part_lit_mul: s.columns[PART_LIT_MUL].cast(),
        part_lit_anim: s.columns[PART_LIT_ANIM].cast(),
    }
}
