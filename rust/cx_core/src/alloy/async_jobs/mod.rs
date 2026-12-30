//! Verus-verified pure `#![no_std]` + `alloc` domain cores for Phase 19 Slice 5
//! (`AlloyAsyncJobs` + `WaveAsync`):
//! - `WaveAsync` (`managed/Alloy/WaveAsync.cs`): `ResRefKey` canonicalization, `BMU V1.0`
//!   validation, 46-byte PCM RIFF/WAVE header construction & overflow proofs, bounded 128 MiB
//!   LRU cache capacity/eviction accounting, decode prepare state machine, and batched float->s16
//!   PCM conversion.
//! - `SlotJobTable` (`managed/Alloy/SlotJobTable.cs`): bijective `(slot, item)` key packing,
//!   generation/in-flight conservation state machine preventing stale pre-`Revoke` leakage, and
//!   batch slot key filtering.
//! - `ModelLoad` & `ModelLoad.AreaKey` (`managed/Alloy/ModelLoad*.cs`): MDL extension/supermodel
//!   extraction, overflow-free allocation & sweep checks, FNV-1a tileset fold, area-key validation,
//!   and zero-alloc streaming FIPS 180-4 SHA-256 area/placeable hashing.
//! - `ModelVerify` (`managed/Alloy/ModelVerify.cs`): bounded name/chain walks, Verus-verified
//!   mesh vertex/index & non-degeneracy checks, and NaN/Inf-rejecting scale verification.
//! - `MeshLod` & `MeshChart.Ledger` (`managed/Alloy/MeshLod.cs`, `MeshChart.Ledger.cs`):
//!   monotone LOD tier proofs, NaN-safe screen & shadow LOD pickers, overflow-free chart ledger
//!   header/size validation, budget/pruning planner, the saved tally that spares the cache folder's
//!   listing, and single-pass binary codec.
//! - `CubeStrip`, `MovieFrame`, & `FrameDiff` (`managed/Alloy/CubeStrip.cs`, `MovieFrame.cs`,
//!   `FrameDiff.cs`): invertible quarter-turn cube-strip math + fused zero-alloc sheet cut,
//!   GL unpack row layout + I420 Y/U/V plane stride/disjointness proofs + RGBA8 widening, and
//!   NaN/div-by-zero-hardened keyhole/ray-AABB/top-K/frame-diff comparison metrics.

pub mod jobs_lod;
pub mod types;
pub mod wave_cache;

pub use jobs_lod::*;
pub use types::*;
pub use wave_cache::*;

#[cfg(test)]
mod tests;
