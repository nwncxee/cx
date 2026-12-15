//! Verus-verified pure `#![no_std]` + `alloc` cores for Phase 18 Slice 2 (`alloy_db_anim`):
//! - `DbAnim.cs`, `DbAnim.Runs.cs`, `DbAnim.Pose.cs`, `DbAnim.PoseLayer.cs`,
//!   `DbAnim.LookAt.cs`, `DbAnim.Behavior.cs` (`pose_runs`)
//! - `DbAnim.Weave.cs`, `DbAnim.Skin.cs`, `DbAnim.SkinNames.cs`, `DbAnim.Stitch.cs`,
//!   `DbAnim.Parts.cs` (`weave_skin`)
//! - `DbAnim.Dangly*.cs`, `DbAnim.Lod.cs`, `DbAnim.ViewGate.cs`, `DbAnim.Dyn.cs` (`dangly_lod`)
//! - `DbAnim.Events.cs`, `DbAnim.Rate.cs`, `DbAnim.Census.cs`, `DbAnim.Api.cs` (`events_rate`)
//!
//! All integer, index, palette, bitmask, window-disjointness, stride, and state-machine invariants
//! carry non-vacuous Verus specifications (`cfg(verus_keep_ghost)`). IEEE-754 `f32` math is cleanly
//! isolated under `verifier::external` with explicit NaN/Inf/zero-length/division-by-zero guards.

pub mod dangly_lod;
pub mod events_rate;
pub mod pose_runs;
pub mod types;
pub mod weave_skin;

pub use dangly_lod::*;
pub use events_rate::*;
pub use pose_runs::*;
pub use types::*;
pub use weave_skin::*;

#[cfg(test)]
mod tests;
