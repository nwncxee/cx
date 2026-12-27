//! The list of casters over the live scene database and texture registry ([`cx_core::alloy::db::casters`]).

use cx_core::alloy::db::scene_columns::column_named;
use cx_core::alloy::db::stage::Scene;
use cx_core::graphics::tex_slots::shared::Shared;

use super::scene::scene;
use super::{stage, textures};

const PART_TEXTURES: usize = column_named("PartTexId", 4);

/// The scene database there is, the registry's columns, and each part's own textures, all of which live as long as the process.
pub fn live() -> (Scene, *const Shared, *const [u32; 4]) {
    (stage::live(), textures::lent(), scene().columns[PART_TEXTURES].cast())
}
