//! Verus-verified pure `#![no_std]` + `alloc` domain cores for Phase 19 Slice 6 (`AlloyTails`):
//! - **Pass & Pool (`cull_stage.rs`)**: `CullPass` (HLOD bit bijection, record packing, dispatch
//!   groups, buffer sizing, Gribb-Hartmann frustum planes/sphere/AABB tests), `CasterPass.Stage`
//!   (batch-idle predicate, dynamic-source copy/audit, incremental budgets, bounded texture-mask
//!   census, batched cube/sun event scans), `StageResources` (grammar/units/extents/mips/bytes),
//!   and `StagePool` (clamped chunks `<= MaxChunks`, disjoint partitioning, doubling cap growth).
//! - **Core (`core_math.rs`)**: `FrameGraph` (ordering & transient lifetime/aliasing intervals),
//!   `FrameInputs` & `PassRegistry` guards, `Std140` (alignment/stride/member offset calculator),
//!   `ShaderSource` (budgets & `#include` scanner), `ShaderBinary` (SPIR-V validator), `TextureSlots`
//!   (bracket-wide unit-range disjointness & collision detector), `ShadowMath`, `SkyMath`, and
//!   `WorldDepth` (ADR 0053 reversed-Z folds & linearization).
//! - **Air & Db (`air_db_tails.rs`)**: `AirNoise` (32^3 tiling RG8 builder & sampler), `AirScene.*`
//!   (batched `Ambient`, `NightMist`, `Pollen`, `Drift`, `Wind`, `Follow`, `Waves`), `TileBuild.Plan`
//!   & `TileBuild.Fade`, `TextFontBake` (batched crop+enhance RGBA), `DbEmitterChannels`, and `SeamDraw`.

#![allow(clippy::manual_range_contains, clippy::too_many_arguments)]

pub mod air_db_tails;
pub mod core_math;
pub mod cull_stage;
pub mod types;

pub use air_db_tails::*;
pub use core_math::*;
pub use cull_stage::*;
pub use types::*;

#[cfg(test)]
mod tests;
