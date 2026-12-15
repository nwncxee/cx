//! Verus-verified pure `#![no_std]` + `alloc` domain cores for Phase 18 Slice 6 (Alloy Assets Tables):
//! - `tex_registry`: `TexRegistry` (Arturo/Cycle/Native/core), `TexScan`, `TexStream`, `ResLocate`,
//!   `ModelFeed`, and `MtrFeed` policy, cycle/ripple stepping, overflow-free scan/path bounds, and queue caps.
//! - `plt_mtr`: `PltColors` / `PltImage` / `PltPalettes` / `PltVerify` row packing & palette composition
//!   bounds + `MtrDef` / `MtrParams` line classifier and NaN-safe parameter clamping.
//! - `text_fonts`: `TextFontBake` / `TextFontLoad` / `TextFonts` / `TextMarkup` / `TextQuads` termination-
//!   verified power-of-two/crop/atlas sizing, glyph UV/trim/enhance math, 16-entry markup ring, and quad budgets.
//! - `misc_services`: pure Verus-verified cores for `DebugStringService`, `DrawFunnelService`, and `MovieService`.

pub mod misc_services;
pub mod plt_mtr;
pub mod tex_registry;
pub mod text_fonts;
pub mod types;

pub use misc_services::*;
pub use plt_mtr::*;
pub use tex_registry::*;
pub use text_fonts::*;
pub use types::*;

#[cfg(test)]
mod tests;
