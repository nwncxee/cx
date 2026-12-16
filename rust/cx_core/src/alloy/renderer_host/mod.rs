//! Phase 19 Slice 3 (`AlloyRendererHost`): pure `#![no_std]` Verus-verified domain logic for
//! `AlloyRenderer`, `ScreenOwner`, `PresentTarget`, `StaleAudit`, and `RspShim`.
//!
//! Covers:
//! - Monotonic overflow-safe `PassGen` & `FrameSeq` clocks
//! - ADR 0010 / 0033 stand-down & `EndFrame` edge-state transitions
//! - Period-logging cadence (`FirstLogAt = 120`, `LogEvery = 900`) & div-by-zero-safe metrics
//! - `/alloy bench` step state machine & NaN-safe top-savings selector
//! - `ScreenOwner` / `PresentTarget` resolution, clamping & clear classification
//! - `StaleAudit` cadence/bounds & `RspShim` invariants/period classification
//! - NaN-safe VRAM sampling, probe-light settle, coverage rect clamping & acoustic triangle filtering

pub mod frame_ctl;
pub mod metrics_bench;
pub mod types;

pub use frame_ctl::*;
pub use metrics_bench::*;
pub use types::*;

#[cfg(test)]
mod tests;
