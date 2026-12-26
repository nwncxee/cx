//! Verus-verified pure `#![no_std]` + `alloc` domain cores for Phase 17 Slice 1 (`alloy_assets`):
//! - `mdl_tokens` (for [`crate::formats::mdl`]): separator/space classification, C-string NUL
//!   bounds, word scanners, sscanf `%d`/`%s`/`%f`-prefix lexers, bool/int/keyword classifiers.
//! - `mdl_ascii` (for [`crate::formats::mdl`]): overflow-free element caps, track width validation,
//!   `animroot` pruning, guarded libstdc++-compatible child introsort/insertion reorder, CSR
//!   face-vertex touch table, O(F) degenerate-face compaction, and pure `no_std` geometry helpers
//!   (normalize, AABB split plane, color packing, axis-angle quaternion).
//! - `NwSyncReader` (`managed/Alloy/NwSyncReader.cs`): SHA-1 40-hex validation, 64-bit shard key &
//!   160-bit pack key parsing, resref normalization, SQLite path classification & path-traversal
//!   validation, packability/enqueue policies, unaligned-safe NSYC+zstd header framing, and I/O
//!   priority background concurrency cap.
//! - `MaterialExtraSlots` (`managed/Alloy/MaterialExtraSlots.cs`): `.mtr` `texture11..14` and
//!   `parameter int CxSnowCover`/`CxRainWetness` lexer/parser and slot-mask validator verifying
//!   zero collision with frozen `ENV_SLOT = 64` or shift overflow.
//! - `RasterReader` / `ModelLoad.{Objects,Tiles}` (`managed/Alloy/RasterReader.cs`,
//!   `ModelLoad.Objects.cs`, `ModelLoad.Tiles.cs`): TGA post-classify & field agreement, PLT
//!   bounds/palette-height/overflow validation, byte diff scanner, static-placeable block state
//!   machine, and variable-stride tile message walker with exact FNV-1a area-key fold.

pub mod material_slots;
pub mod mdl_ascii;
pub mod mdl_tokens;
pub mod model_cache;
pub mod model_load;
#[cfg(not(verus_keep_ghost))]
pub mod model_jobs;
#[cfg(not(verus_keep_ghost))]
pub mod model_store;
pub mod nwsync;
#[cfg(not(verus_keep_ghost))]
pub mod leafcut;
#[cfg(not(verus_keep_ghost))]
pub mod levels;
#[cfg(not(verus_keep_ghost))]
pub mod simplify;
pub mod tables;
pub mod types;

pub use material_slots::*;
pub use mdl_ascii::*;
pub use mdl_tokens::*;
pub use model_load::*;
pub use nwsync::*;
pub use types::*;

#[cfg(test)]
mod tests;
