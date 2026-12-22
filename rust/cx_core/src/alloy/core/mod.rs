//! Verus-verified pure `#![no_std]` + `alloc` cores for Phase 17 Slice 2 (`alloy_core`):
//! - `ContentStage` / `ContentStage.Split` / `ContentStage.Text`: comment/preprocessor/brace/
//!   identifier-aware GLSL scanner, vertex/fragment/main splitter, directive & conditional branch
//!   settler, local-shadow unshadower, and stage classification (zero regex, linear-time scanning
//!   with Verus progress/bounds proofs).
//! - `VanillaShader`: splice marker scanner, include parser, depth-convention rewriter, stub
//!   validator, whole-stage transformer, and edge-cache invalidation.
//! - `ContentPrograms`: case-insensitive pair hashing, slot capacity/lookup bounds, region locator,
//!   stage state-machine verdicts, twin masks, and stock-pair classification.
//! - `WorldImpulses`: bounded 8-slot wave/wake ring buffer, eviction/coalescing slot selectors,
//!   NaN/Inf-guarded impulse envelopes, std140 UBO packing, and CPU cloth/particle/gust samplers.
//! - `RendererContract` & `RenderPasses`: depth/record/slot/flare/std140 contract checks, canonical
//!   49-pass lifecycle ordering/dependency validation, and `area_world` epoch invariants.

pub mod content_pool;
pub mod content_programs;
pub mod content_stage;
mod inline_lighting;
pub mod renderer_contract;
pub mod types;
pub mod vanilla_shader;
pub mod world_impulses;

pub use content_programs::*;
pub use content_stage::*;
pub use renderer_contract::*;
pub use types::*;
pub use vanilla_shader::*;
pub use world_impulses::*;

#[cfg(test)]
mod tests;
