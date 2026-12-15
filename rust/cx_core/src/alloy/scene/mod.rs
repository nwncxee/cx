//! Verus-verified pure `#![no_std]` + `alloc` cores for Phase 18 Slice 3 (`alloy_scene_sim`):
//! - **SceneInputs & Helpers** (`inputs.rs`): shadow-focus selection/transitions, departed-light
//!   fadeout ghost table (`SCENE_MAX_GHOSTS` area-transition load-edge drop invariant),
//!   `FrameDelta`, `FrameRead`, `PlaceableHold`, `TileFadeRamp`, `Unseen`/`Unseen.Look`,
//!   `TargetOverride`, `TargetShape`, and `AreaGrid`.
//! - **EmitterSim** (`emitter_sim.rs`): mover selection, room conservation, xorshift32 RNG,
//!   overflow-safe `Want`/`FountainPlan`, `ViewRadiusOf`, explosion texture-wait deferral,
//!   bounce/splat kinematics, texture-hold counting, and resref dedup.
//! - **AlloyCamera & AlloyWind** (`camera_wind.rs`): OpenGL `[-1, 1]` perspective/ortho/view,
//!   overflow-free viewport scales, GUI/overlay depth ranges, 5-octave noise field, mirrored
//!   cell wrap, point-source gusts, and global wind evaluation.
//! - **AirScene & GroundMist.Db** (`air_scene.rs`): mote/ribbon/leaf/particle capacity & quality
//!   budgets, bounded trail/leaf accumulators, NaN-safe density/wrap/glow math, and Verus-verified
//!   dirty-slice coalescing & pack generation.
//! - **GuiCapture & GuiRec** (`gui_capture.rs`): strict ASCII lit-scene classifier, interleaved
//!   vertex stream decoder, staging alignment/bounds planner, and NUI/panel/overlay partitioning.

#![allow(clippy::manual_range_contains, clippy::too_many_arguments)]

pub mod air_scene;
pub mod camera_wind;
pub mod emitter_sim;
pub mod gui_capture;
pub mod inputs;
pub mod types;

pub use air_scene::*;
pub use camera_wind::*;
pub use emitter_sim::*;
pub use gui_capture::*;
pub use inputs::*;
pub use types::*;

#[cfg(test)]
mod tests;
