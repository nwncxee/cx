//! Verus-verified pure `#![no_std]` + `alloc` domain cores for Phase 16 Slice 3:
//! - `Rhi/Bounds`: overflow-free range & word-alignment arithmetic (`managed/Rhi/Bounds.cs`).
//! - `LooseBlock`: std140 alignment, ring capacity, type classification, and member write bounds
//!   (`managed/Graphics/Vulkan/LooseBlock.cs`).
//! - `VkGlsl`: comment/whitespace scanner, identifier/integer lexer, opaque declaration scanner,
//!   and full GL 4.6 -> Vulkan 1.3 GLSL graphics/compute/mesh translator
//!   (`managed/Graphics/Vulkan/VkGlsl*.cs`).
//! - `VulkanToolchain`: API version packing/comparison, vendor classification, physical device
//!   ranking/scoring & UUID matching, required feature/extension/limit refusal checks,
//!   unresolved `#include` scanning, ASCII sanitization, worker clamping, and SPIR-V header validation
//!   (`managed/Graphics/Vulkan/VulkanToolchain.cs`).

pub mod bounds;
pub mod lexer;
pub mod loose_block;
pub mod toolchain;
pub mod translator;
pub mod types;

pub use bounds::*;
pub use lexer::*;
pub use loose_block::*;
pub use toolchain::*;
pub use translator::*;
pub use types::*;

#[cfg(test)]
mod tests;
