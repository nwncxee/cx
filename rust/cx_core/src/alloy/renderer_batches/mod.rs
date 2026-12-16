//! Phase 19 Slice 1 (`renderer_batches`): pure `#![no_std]` Verus-verified domain logic for
//! Alloy batching, sort-key construction & decoding, bucket/layer routing, cut-census
//! classification, `CxDraw`/`CxPass`/`ParamRow` packing, `Issue` classifiers, and
//! `RecordUploads` / dirty-span upload planning.

pub mod cut_census;
pub mod keys;
pub mod pack;
pub mod types;

pub use cut_census::*;
pub use keys::*;
pub use pack::*;
pub use types::*;

#[cfg(test)]
mod tests;
