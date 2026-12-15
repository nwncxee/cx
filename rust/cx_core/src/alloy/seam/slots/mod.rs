//! Verus-verified pure `#![no_std]` + `alloc` domain cores for Phase 18 Slice 6 (Alloy Seam Slots):
//! - `ObjectSlots` / `ObjectSlots.Xform` / `ObjectFns` / `ObjectTex` / `CreaturePrefetch` /
//!   `ModelHotReload`: attach mode & growth caps, finite scale channels, left-to-right body-part
//!   twin matching, `.lod` parsing, creature prefetch flag/variation selection, texture-replace
//!   classification, and two-pass hot-reload part-override matching.
//! - `SceneSlots` & `CameraSlots`: geometry-fade mode gating, NaN-safe sky-alpha transitions,
//!   viewport/clip validation, pick budget gating, and NaN-safe view-volume nearest-plane intersection.
//! - `TexSeam` & `StringSlots`: `.txi` sampler attribute parser, material parameter classifier,
//!   16-byte resref matcher, and overflow-free `GetTextLine` native ring slot planning.

pub mod object_slots;
pub mod scene_camera_slots;
pub mod tex_string_slots;
pub mod types;

pub use object_slots::*;
pub use scene_camera_slots::*;
pub use tex_string_slots::*;
pub use types::*;

#[cfg(test)]
mod tests;
