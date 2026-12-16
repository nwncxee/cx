//! Verus-verified pure `#![no_std]` + `alloc` cores for Phase 19 Slice 2 (`AlloySceneBridge`):
//! - **`types.rs`**: Shared constants, frozen 24-bit float32-exact slot-mask layout, ownership/sky
//!   record bounds, `#[repr(C)]` ABI-safe POD structs, and Verus external type specifications.
//! - **`route.rs`**: Visible-set verdict & drift check, radix sort + class cut, rolling audit slice,
//!   frustum sphere/box checks, Arvo 18-mul world-box transform, caster route & admission
//!   classification, dangly accumulator, sky record partitioning/masks, and `AlloyEnvMap` selection.
//! - **`table_slots.rs`**: Frozen slot-mask composition (`< 1 << 24`, non-overlapping), ownership
//!   capacity/allocation/sky-block partitioning, 64-bit packed order key + radix sort + linear
//!   static/dynamic merge, open-addressed handle table + generation monotonicity/invalidation,
//!   and flat-span texture retirement/swap/zero-handle bulk scans.
//! - **`bones_motion.rs`**: Overflow-free bone capacity doubling, aligned bone float offsets,
//!   bone cell bounds/bitmasks, previous-frame bone slot coherence & batched publish, NaN-safe
//!   motion/velocity gating & teleport detection, and dangly prev-buffer growth.

#![allow(clippy::manual_range_contains, clippy::too_many_arguments)]

pub mod bones_motion;
pub mod route;
pub mod table_slots;
pub mod types;

pub use bones_motion::*;
pub use route::*;
pub use table_slots::*;
pub use types::*;

#[cfg(test)]
mod tests;
