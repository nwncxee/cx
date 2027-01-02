//! Verus-verified pure `#![no_std]` + `alloc` cores for Phase 17 Slice 3 (`alloy_sims`):
//! - **Dangly Physics** (`Alloy/Physics/DanglyRig*`, `DanglyJoints`, `DanglyColliders`,
//!   `DanglyAir`, `VanillaDangly`, `DanglyBody`): Verus-verified rig grid/topology/index/substep/
//!   collider/capsule bounds + NaN-safe `#![no_std]` Verlet/joint/collider/wind/vanilla solvers.
//! - **Air Area & Places** (`Alloy/Air/AirArea`, `AirPlaces`): Verus-verified tile count/coordinate
//!   arithmetic, terrain tag & place-name parsers, `cx.air.*` variable parsers, stock tileset tables,
//!   biome precedence resolution, and monotonic area-epoch state transitions.
//! - **Ground Mist** (`Alloy/Mist/GroundMist`, `GroundMist.Air`): Verus-verified grid cell/fine
//!   indexing, dirty-box clamping & expansion, shift-source bounds, emitter budget, visual-triangle
//!   span overflow guard, air substep clamping, stamp wraparound, and NaN-safe simulation kernels.
//! - **Behavior & Anim** (`Alloy/Behavior/BehaviorMath`, `BehaviorSolvers`, `Alloy/Anim/AnimKeys`,
//!   `AnimHierarchy`): Verus-verified sorted keyframe binary search, morph frame selection, bounded
//!   cycle-free hierarchy traversal, viewport span clamping, and exact-parity quaternion/solver math.

#![allow(clippy::manual_range_contains, clippy::too_many_arguments)]

pub mod body_drips;
#[cfg(not(verus_keep_ghost))]
pub mod cloak;
pub mod emitter_pool;
#[cfg(not(verus_keep_ghost))]
pub mod emitters;
#[cfg(not(verus_keep_ghost))]
pub mod sheet;
pub mod fluid_hull;
pub mod fluid_water;
pub mod spill;
pub mod water_grid;
pub mod waterfall;

pub mod air;
pub mod anim_behavior;
pub mod dangly;
pub mod foot_dust;
pub mod ground_mist;
pub mod types;

pub use air::*;
pub use anim_behavior::*;
pub use dangly::*;
pub use foot_dust::*;
pub use ground_mist::*;
pub use types::*;

#[cfg(test)]
mod tests;
