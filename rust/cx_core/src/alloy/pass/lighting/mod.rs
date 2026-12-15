//! Phase 18 Slice 4 (`alloy_pass_light`): pure `#![no_std]` + `alloc` Verus-verified
//! domain logic for Alloy lighting, shadow caster passes, lightmap baking, volumetric/scene fog,
//! and 3D color LUTs.
//!
//! Covers:
//! - `CasterPass` & `CasterGather` (`managed/Alloy/Pass/CasterPass*.cs`, `CasterGather.cs`)
//! - `LightmapBake` (`managed/Alloy/Pass/LightmapBake*.cs`, complementing `bake_cache` & `lightmap_pack`)
//! - `AlloyLights` (`managed/Alloy/Pass/AlloyLights.cs`)
//! - `FogVolume` / `FogVolume.TileMask` / `SceneFog` (`managed/Alloy/Pass/FogVolume*.cs`, `SceneFog.cs`)
//! - `Lut` / `LutFormat` / `LutPass` / `LutPolicy` (`managed/Alloy/Pass/Lut*.cs`)

pub mod alloy_lights;
pub mod caster_pass;
pub mod fog_lut;
pub mod light_volume;
pub mod lightmap_bake;
pub mod types;

pub use alloy_lights::*;
pub use caster_pass::*;
pub use fog_lut::*;
pub use light_volume::*;
pub use lightmap_bake::*;
pub use types::*;

#[cfg(test)]
mod tests;
