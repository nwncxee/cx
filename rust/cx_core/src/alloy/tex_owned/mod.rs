//! Verus-verified pure `#![no_std]` domain cores for Phase 19 Slice 4 (`AlloyTexOwned`):
//! - `OwnedTextures` residency, byte-budget accounting, retire/defer-ring state machine,
//!   eviction/transcode drip scheduling, FNV-1a content keys, PLT hold policy, and census settling
//! - `VkTextures` synthetic name range, handle bijection, level alignment, format/sampler mapping,
//!   eviction/restore eligibility, and bounds-verified cell packer
//! - `DdsReader` / `OwnedTextures.Upload` / `OwnedTextures.Mips` format tables, mip/block sizing,
//!   and copy-bounds validation
//! - `TexLoad` / `RasterReader` priority race, map-icon budgets, read-window & raster-tag bounds,
//!   and forced-uncompressed DDS unpack validation

pub mod load_decode;
pub mod residency;
pub mod types;

pub use load_decode::*;
pub use residency::*;
pub use types::*;

#[cfg(test)]
mod tests;
