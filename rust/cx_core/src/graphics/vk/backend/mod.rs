//! Verus-verified pure `#![no_std]` domain cores of the Vulkan backend:
//! - **Latency pacing (`VkBackend.Latency`)**: vendor/extension selection, monotonic present & submit
//!   IDs, NV hardware timing report accumulation, FPS-cap interval calculation, and sleep/marker/sync
//!   state transitions.
//! - **Present, Swapchain, Resize & Screen (`VkBackend.Present`, `VkBackend.Screen`)**: present-mode
//!   selection, swapchain extent clamping & image count, refusal-hold countdown, chain-fit checks,
//!   top-down scissor/viewport row flip, and resize settle/wobble debounce.
//! - **Residency, Memory & Pipeline Cache (`VkBackend.Residency`, `VkBackend.Memory`,
//!   `VkBackend.Cache`)**: memory priority & overflow policy, 80% move-back headroom gate, unified
//!   & lazy memory classification, tightly packed mip/image byte sizing, proportional MiB VRAM cap
//!   distribution, owner label normalization, and pipeline cache header & save gating.
//! - **Timing, Tally, Stall & DepthRange (`VkBackend.Timing`, `VkBackend.Tally`, `VkBackend.Stall`,
//!   `VkBackend.DepthRange`)**: pass timestamp query-slot state machine, FNV-1a label hashing, frame
//!   peak tracking, loading-hold & feature pipeline tally routing, stall-verdict priority, and
//!   depth-range validation.
//! - **Transfer, Copy & Readback (`VkBackend.Transfer`, `VkBackend.Copy`, `VkBackend.Readback`)**:
//!   async staging soft-cap checks, upload alignment, inline update gating, first-fill & handover
//!   planning, texel/block copy size compatibility, 2D/3D/array/cube region bounds & whole-mip
//!   coverage, alias full-init checks, and readback/WhenDone retirement rules.
//! - **Frame-generation pacing (`cx_vk::device::pacer`)**: the average time between real frames, and when a made and
//!   a real frame are shown.
//! - **Upscale (FSR 3.1) & DoF (`VkBackend.Upscale`, `VkBackend.Dof`)**: prewarm/ready/replace
//!   decisions, FFX ring slot indexing, DoF subgroup/linear-depth capability gates, and parameter
//!   validation/clamping.

#![allow(clippy::manual_range_contains, clippy::too_many_arguments)]

pub mod latency;
pub mod pacing;
pub mod present;
pub mod residency;
pub mod timing;
pub mod transfer;
pub mod types;
pub mod upscale;

pub use latency::*;
pub use pacing::*;
pub use present::*;
pub use residency::*;
pub use timing::*;
pub use transfer::*;
pub use types::*;
pub use upscale::*;

#[cfg(test)]
mod tests;
