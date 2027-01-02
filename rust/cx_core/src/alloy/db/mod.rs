//! Verus-verified pure `#![no_std]` + `alloc` cores for Phase 17 Slice 5 (`alloy_db`):
//! - `DbTriggers` & `EditSelect` (`managed/Alloy/Db/DbTriggers.cs`, `managed/Alloy/Db/EditSelect.cs`)
//! - `DoorFade` (`managed/Alloy/Scene/DoorFade.cs`)
//! - `TileBuild` / `TileBuild.Stitch` / `TileHlod`
//!   (`managed/Alloy/Db/TileBuild.cs`, `TileBuild.Stitch.cs`, `TileHlod.cs`)
//! - `DbLights` (`managed/Alloy/Db/DbLights.cs`, respecting `CxLightIsStatic` / bit 128)
//! - `TextObjects` & `TextSlots` (`managed/Alloy/Db/TextObjects.cs`, `TextSlots.cs`)
//!
//! All integer, index, capacity, bijection, allocator, and state-machine logic carries non-vacuous
//! Verus specifications (`cfg(verus_keep_ghost)`). IEEE-754 `f32`/`f64` math is cleanly separated
//! under `verifier::external` with explicit NaN/Inf/division-by-zero guards.

pub mod anim;
pub mod arena;
#[cfg(not(verus_keep_ghost))]
pub mod batches;
#[cfg(not(verus_keep_ghost))]
pub mod box_grid;
#[cfg(not(verus_keep_ghost))]
pub mod casters;
#[cfg(not(verus_keep_ghost))]
pub mod chains;
#[cfg(not(verus_keep_ghost))]
pub mod cloths;
#[cfg(not(verus_keep_ghost))]
pub mod colours;
#[cfg(not(verus_keep_ghost))]
pub mod content_rows;
#[cfg(not(verus_keep_ghost))]
pub mod content_table;
#[cfg(not(verus_keep_ghost))]
pub mod cut;
pub mod db_table;
pub mod draw_recipe;
#[cfg(not(verus_keep_ghost))]
pub mod emitter_models;
#[cfg(not(verus_keep_ghost))]
pub mod emitters;
#[cfg(not(verus_keep_ghost))]
pub mod fold;
pub mod glass;
pub mod kind;
pub mod hit_grid;
#[cfg(not(verus_keep_ghost))]
pub mod kept;
pub mod mesh_arena;
pub mod mesh_bvh;
#[cfg(not(verus_keep_ghost))]
pub mod order;
pub mod piece_links;
#[cfg(not(verus_keep_ghost))]
pub mod poses;
#[cfg(not(verus_keep_ghost))]
pub mod posing;
#[cfg(not(verus_keep_ghost))]
pub mod recipe_class;
#[cfg(not(verus_keep_ghost))]
pub mod recipes;
pub mod record_table;
#[cfg(not(verus_keep_ghost))]
pub mod rig;
#[cfg(not(verus_keep_ghost))]
pub mod route;
pub mod scene_columns;
pub mod scene_db;
#[cfg(not(verus_keep_ghost))]
pub mod seats;
#[cfg(not(verus_keep_ghost))]
pub mod sends;
#[cfg(not(verus_keep_ghost))]
pub mod stage;
#[cfg(not(verus_keep_ghost))]
pub mod stand_in;
#[cfg(not(verus_keep_ghost))]
pub mod skins;
#[cfg(not(verus_keep_ghost))]
pub mod steps;
#[cfg(not(verus_keep_ghost))]
pub mod transforms;
pub mod uniform_grid;

pub mod door_fade;
pub mod lights;
pub mod text_slots;
pub mod tile_build;
pub mod triggers_edit;
pub mod types;

pub use door_fade::*;
pub use lights::*;
pub use text_slots::*;
pub use tile_build::*;
pub use triggers_edit::*;
pub use types::*;

#[cfg(test)]
mod tests;
