//! Pure `#![no_std]` + `alloc` Verus-verified domain cores for Phase 18 Slice 5 (`alloy_pass_env`):
//! - **Weather & Storm** (`Weather`, `Weather.Storm`, `Weather.StormColor`, `Weather.Cover`,
//!   `Weather.Shelter`, `Weather.Esm`, `Weather.Draw`): Verus-verified weather row tables, storm
//!   segment/stroke/thunder budgets, shelter/ESM sizing, and NaN-safe storm/lightning/color kernels.
//! - **Weather Surface & Tracks** (`Weather.Surface`, `Weather.WetStep`, `Weather.Feet`,
//!   `Weather.Tracks`, `Weather.Splash`, `Weather.Map`): Verus-verified exact-integer track tile
//!   wrapping & tag bijections, dirty-row upload spans, foot splash ring wraparound, and NaN-safe
//!   wetness/snow/puddle integrators, map fit, and biped foot contact geometry.
//! - **Snow in an area** (`Weather.SnowArea`): how much lies, which drifts, what wind and how old, from the area and the
//!   module date, and what a server asks for instead.
//! - **Particles** (`Particles`, `Particles.Knobs`, `Particles.Motion`, `Particles.Tint`):
//!   Verus-verified coalescing record-span allocator, class-major draw grouping, depth-sort gating,
//!   tint grid indexing, `m_isTinted` lighting-mode routing, and NaN-safe billboard/UV-grid kernels.
//! - **Grass Field & Atlas** (`GrassField`, `GrassField.Bins`, `GrassField.Border`, `GrassField.Db`,
//!   `GrassField.Programs`, `GrassField.Push`, `GrassField.Samplers`, `GrassAtlas`): Verus-verified
//!   blade/record budgets, push-field & grass-mask bounds, 2x2 atlas rect partitioning, and NaN-safe
//!   cull/LOD/horizon/border/push/atlas kernels.
//! - **Halos & Beams** (`Halos`, `Halos.Fade`, `Beams`, `Beams.Db`): Verus-verified flare chain
//!   element bounds, stable texture batch sorting, beam capacity gating, fixed-point fade invariants,
//!   and NaN-safe flare tint/reach/fade and beam direction solvers.

#![allow(clippy::manual_range_contains, clippy::too_many_arguments)]

pub mod grass_field;
pub mod halos_beams;
pub mod particles;
#[cfg(not(verus_keep_ghost))]
pub mod snow_area;
#[cfg(not(verus_keep_ghost))]
pub mod snow_ground;
pub mod snow_tread;
pub mod types;
pub mod weather_storm;
pub mod weather_surface;

pub use grass_field::*;
pub use halos_beams::*;
pub use particles::*;
pub use snow_tread::*;
pub use types::*;
pub use weather_storm::*;
pub use weather_surface::*;

#[cfg(test)]
mod tests;
