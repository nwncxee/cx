//! Phase 18 Slice 1 (`alloy_db_scene`): pure `#![no_std]` + `alloc` Verus-verified domain
//! cores for the Alloy scene database, hit-testing, part trees, transforms, camera, keyhole,
//! flicker, GUI, render snapshots, frame hoist, and content tables.

pub mod hit_test;
pub mod inputs_camera;
pub mod pieces;
pub mod types;
pub mod xform;

pub use hit_test::*;
pub use inputs_camera::*;
pub use pieces::*;
pub use types::*;
pub use xform::*;

#[cfg(test)]
mod tests;
