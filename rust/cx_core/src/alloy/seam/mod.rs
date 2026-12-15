//! Verus-verified pure `#![no_std]` + `alloc` domain cores for Phase 17 Slice 4 (Alloy Aurora Seam):
//! - `SeamShell` & `PartShell` quarantine clock, FIFO ring buffer, overflow/hold policy, and
//!   generational/state-transition guards (`managed/Alloy/Seam/SeamShell.cs`, `PartShell.cs`).
//! - Vtable table layout, per-OS slot validation, address-point bitmap bounds, registry conflict
//!   checks, and all-or-nothing boot factory readiness (`SeamRegistry.cs`, `Facade.cs`,
//!   `Facade.Vtables.cs`, `SeamService.cs`).
//! - Refusal/census power-of-2 throttling, period clock, collision-free dangling-call key packing,
//!   and `SeamHit` / `VisualXform` overflow-free capacity & finite-float validation
//!   (`SeamHit.cs`, `VisualXform.cs`).

pub mod hit_xform;
pub mod quarantine;
pub mod slots;
pub mod types;
pub mod vtables;

pub use hit_xform::*;
pub use quarantine::*;
pub use types::*;
pub use vtables::*;

#[cfg(test)]
mod tests;
