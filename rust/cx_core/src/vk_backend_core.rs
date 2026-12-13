//! Verus-verified pure `#![no_std]` domain cores for Phase 16 Slice 4 (`vk_backend_core`):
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
//! - **Upscale (FSR 3.1) & DoF (`VkBackend.Upscale`, `VkBackend.Dof`)**: prewarm/ready/replace
//!   decisions, FFX ring slot indexing, DoF subgroup/linear-depth capability gates, and parameter
//!   validation/clamping.

#![allow(clippy::manual_range_contains, clippy::too_many_arguments)]

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

// ===========================================================================
// Constants
// ===========================================================================

// ---- Vulkan numeric constants (matching Vortice.Vulkan / vulkan_core.h) ----

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VK_SUCCESS: i32 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VK_TIMEOUT: i32 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VK_ERROR_OUT_OF_HOST_MEMORY: i32 = -1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VK_ERROR_OUT_OF_DEVICE_MEMORY: i32 = -2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VK_ERROR_DEVICE_LOST: i32 = -4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VK_ERROR_SURFACE_LOST_KHR: i32 = -1_000_000_000;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VK_ERROR_NATIVE_WINDOW_IN_USE_KHR: i32 = -1_000_000_001;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VK_SUBOPTIMAL_KHR: i32 = 1_000_001_003;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VK_ERROR_OUT_OF_DATE_KHR: i32 = -1_000_001_004;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VK_PRESENT_MODE_IMMEDIATE: i32 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VK_PRESENT_MODE_MAILBOX: i32 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VK_PRESENT_MODE_FIFO: i32 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VK_PRESENT_MODE_FIFO_RELAXED: i32 = 3;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VK_FORMAT_R8G8B8A8_UNORM: i32 = 37;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VK_FORMAT_B8G8R8A8_UNORM: i32 = 44;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VK_COLOR_SPACE_SRGB_NONLINEAR: i32 = 0;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VK_IMAGE_USAGE_TRANSFER_DST_BIT: u32 = 0x0000_0002;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT: u32 = 0x0000_0010;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VK_IMAGE_LAYOUT_UNDEFINED: u32 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL: u32 = 5;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT: u32 = 0x0000_0001;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT: u32 = 0x0000_0002;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VK_MEMORY_PROPERTY_LAZILY_ALLOCATED_BIT: u32 = 0x0000_0010;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VK_MEMORY_HEAP_DEVICE_LOCAL_BIT: u32 = 0x0000_0001;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VK_WHOLE_SIZE: u64 = u64::MAX;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VK_PIPELINE_STAGE_2_ALL_TRANSFER: u64 = 0x0000_1000;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VK_ACCESS_2_TRANSFER_WRITE: u64 = 0x0000_1000;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VK_ACCESS_2_SHADER_SAMPLED_READ: u64 = 0x0000_0001_0000_0000;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VK_SUBGROUP_WANT_OPS: u32 = 0x0000_0001 | 0x0000_0002 | 0x0000_0004;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VK_SHADER_STAGE_COMPUTE_BIT: u32 = 0x0000_0020;

// ---- CX.Rhi enum values ----

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FMT_UNKNOWN: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FMT_R8: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FMT_RG8: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FMT_RGBA8: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FMT_RGBA8_SRGB: u8 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FMT_R16F: u8 = 5;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FMT_RG16F: u8 = 6;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FMT_RGBA16F: u8 = 7;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FMT_R32F: u8 = 8;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FMT_RG32F: u8 = 9;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FMT_RGBA32F: u8 = 10;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FMT_R32UI: u8 = 11;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FMT_RG32UI: u8 = 12;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FMT_RGBA32UI: u8 = 13;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FMT_R11G11B10F: u8 = 14;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FMT_R8UI: u8 = 15;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FMT_BGRA8: u8 = 16;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FMT_D16: u8 = 17;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FMT_D24: u8 = 18;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FMT_D24S8: u8 = 19;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FMT_D32F: u8 = 20;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FMT_D32FS8: u8 = 21;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FMT_BC1: u8 = 22;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FMT_BC1A: u8 = 23;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FMT_BC2: u8 = 24;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FMT_BC3: u8 = 25;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FMT_BC4: u8 = 26;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FMT_BC4S: u8 = 27;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FMT_BC5: u8 = 28;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FMT_BC5S: u8 = 29;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FMT_BC6U: u8 = 30;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FMT_BC6S: u8 = 31;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FMT_BC7: u8 = 32;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const IMAGE_KIND_TEX2D: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const IMAGE_KIND_TEX2D_ARRAY: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const IMAGE_KIND_CUBE: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const IMAGE_KIND_CUBE_ARRAY: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const IMAGE_KIND_TEX3D: u8 = 4;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const IMAGE_USE_COLOR_TARGET: u16 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const IMAGE_USE_DEPTH_TARGET: u16 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const IMAGE_USE_STORAGE: u16 = 8;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const IMAGE_USE_ASYNC: u16 = 128;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const IMAGE_USE_NO_SPILL: u16 = 256;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BUFFER_USE_VERTEX: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BUFFER_USE_INDEX: u8 = 2;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MEMORY_KIND_DEVICE: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MEMORY_KIND_UPLOAD: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MEMORY_KIND_READBACK: u8 = 2;

// ---- Latency constants ----

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VENDOR_NVIDIA: u32 = 0x10DE;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VENDOR_AMD: u32 = 0x1002;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LOW_LATENCY_NONE: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LOW_LATENCY_NV2: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LOW_LATENCY_AMD: u8 = 2;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LAT_SYNC_NOP: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LAT_SYNC_MARK_SWAP_STALE: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LAT_SYNC_APPLY_NV_MODE: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LAT_SYNC_SEND_AMD_OFF: u8 = 3;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LAT_BEFORE_NONE: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LAT_BEFORE_AMD_PRESENT: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LAT_BEFORE_NV_PRESENT_START: u8 = 2;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LAT_SLEEP_NOP: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LAT_SLEEP_NV_SIM_ONLY: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LAT_SLEEP_NV_SLEEP_AND_SIM: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LAT_SLEEP_AMD_INPUT: u8 = 3;

// ---- Present / Swapchain / Resize constants ----

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SWAP_MAX_WAITS: i32 = 600;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SWAP_IMAGES_DESIRED: u32 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SETTLE_FRAMES: i32 = 8;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SURFACE_OK: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SURFACE_NO_COLOR_ATTACHMENT: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SURFACE_NO_TRANSFER_DST: u8 = 2;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PRESENT_RESULT_OK: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PRESENT_RESULT_STALE: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PRESENT_RESULT_FAULT: u8 = 2;

// ---- Residency / Memory / Cache constants ----

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OVERFLOW_REFUSE: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OVERFLOW_SYSTEM_RAM: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MOVE_BACK_PERIOD: i64 = 300;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_MEMORY_HEAPS: usize = 16;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CACHE_HEADER_MIN_BYTES: usize = 32;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CACHE_HEADER_VERSION_ONE: u32 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CACHE_SAVE_SKIP: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CACHE_SAVE_PROCEED: u8 = 1;

// ---- Timing / Tally / Stall constants ----

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_TIMING_SLOTS: i32 = 16;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_PASS_PAIRS: i32 = 64;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PASS_QUERIES_PER_SLOT: i32 = 128;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TALLY_FEATURE_COUNT: i32 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TALLY_MISSED_NAMED: i32 = 5;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const HOLD_TRANS_NONE: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const HOLD_TRANS_LIFT: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const HOLD_TRANS_ENTER: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const HOLD_TRANS_ENTER_AND_CLOSE: u8 = 3;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STALL_VERDICT_TRANSFER: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STALL_VERDICT_ASYNC: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STALL_VERDICT_ACQUIRE: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STALL_VERDICT_GPU: u8 = 3;

// ---- Transfer / Copy / Readback constants ----

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ASYNC_STAGING_SOFT_CAP: u64 = 64u64 << 20;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const UPLOAD_ALIGN: u64 = 16;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_INLINE_UPDATE: i64 = 65_536;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STAGING_IDLE_SUBMITS: i64 = 120;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const COPY_SIZE_OK: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const COPY_SIZE_BLOCK_VS_TEXEL: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const COPY_SIZE_DIFF_BLOCKS: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const COPY_SIZE_DIFF_TEXELS: u8 = 3;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const REGION_OK: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const REGION_BAD_MIP: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const REGION_BAD_SLICE: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const REGION_BAD_LAYER: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const REGION_BAD_XY: u8 = 4;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WHEN_DONE_KEEP: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WHEN_DONE_FIRE_RAN: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WHEN_DONE_FIRE_NEVER_RAN: u8 = 2;

// ---- Upscale / DoF constants ----

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FFX_READY_REFUSED: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FFX_READY_KEEP: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FFX_READY_NEED_CREATE: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FFX_READY_NEED_REPLACE: u8 = 3;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DOF_OK: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DOF_NO_SUBGROUP_OPS: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DOF_NO_LINEAR_DEPTH: u8 = 2;

// ===========================================================================
// C-ABI Structs
// ===========================================================================

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct NvTimingAccum {
    pub last_present_id: u64,
    pub render_us_sum: u64,
    pub queue_us_sum: u64,
    pub sample_count: i32,
    pub _pad: i32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct BeginRenderSubmitPlan {
    pub sim_end_id: u64,
    pub new_frame_id: u64,
    pub emit_sim_end: u8,
    pub emit_render_start: u8,
    pub new_in_sim: u8,
    pub new_in_render: u8,
    pub _pad: [u8; 4],
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct BeforePresentPlan {
    pub present_id: u64,
    pub new_frame_id: u64,
    pub action: u8,
    pub new_amd_input_sent: u8,
    pub _pad: [u8; 6],
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct AfterPresentPlan {
    pub new_last_present_id: u64,
    pub new_poll_tick: i32,
    pub presented: u8,
    pub emit_present_end: u8,
    pub poll_timings: u8,
    pub _pad: u8,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct SleepPlan {
    pub new_frame_id: u64,
    pub next_sleep_val: u64,
    pub action: u8,
    pub _pad: [u8; 7],
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct NvModeApplied {
    pub new_min_present_id: u64,
    pub new_applied_mode: i32,
    pub reset_timings: u8,
    pub _pad: [u8; 3],
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct SurfaceExtentPlan {
    pub width: u32,
    pub height: u32,
    pub dictated: u8,
    pub empty: u8,
    pub _pad: [u8; 2],
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct FlipRowsResult {
    pub y: i32,
    pub h: i32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct SizeSettleState {
    pub want_a: i32,
    pub want_b: i32,
    pub want_c: i32,
    pub want_d: i32,
    pub held: i32,
    pub _pad: i32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct HeapLimitResult {
    pub card_bytes: i64,
    pub applied: u8,
    pub _pad: [u8; 7],
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct PassTsState {
    pub pair_count: i32,
    pub depth: i32,
    pub active: u8,
    pub _pad: [u8; 3],
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct FramePeakState {
    pub frame_bytes_mark: i64,
    pub frame_ticks_mark: i64,
    pub peak_bytes: i64,
    pub peak_ticks: i64,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct PassTsAction {
    pub query_index: u32,
    pub emit: u8,
    pub _pad: [u8; 3],
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct Fnv64TrimResult {
    pub hash: u64,
    pub trimmed_len: usize,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct TallyRecordPlan {
    pub inc_held: u8,
    pub inc_feat_held: u8,
    pub inc_feat_frame: u8,
    pub inc_frame: u8,
    pub inc_material: u8,
    pub inc_after_lift: u8,
    pub push_missed: u8,
    pub inc_others_after_lift: u8,
    pub push_others: u8,
    pub _pad: [u8; 3],
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct HandoverScope {
    pub src_stage: u64,
    pub src_access: u64,
    pub dst_stage: u64,
    pub dst_access: u64,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct CopyDstExtent {
    pub w: i32,
    pub h: i32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct ImageRegionCheck {
    pub lw: i32,
    pub lh: i32,
    pub ld: i32,
    pub eff_layers: i32,
    pub code: u8,
    pub _pad: [u8; 3],
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct ViewportFlipI32 {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

/// Float-precision depth range validation/clamp result (`VkBackend.DepthRange`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct DepthRangeF32 {
    pub min: f32,
    pub max: f32,
    pub valid: u8,
    pub _pad: [u8; 3],
}

/// Float-precision FSR parameter clamping result (`VkBackend.Upscale`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct FsrClampedParams {
    pub jitter_x: f32,
    pub jitter_y: f32,
    pub frame_ms: f32,
    pub fov_y: f32,
    pub sharpness: f32,
    pub reactive_scale: f32,
}

// ===========================================================================
// Verus External Type Specifications & Ghost Specs
// ===========================================================================

#[cfg(verus_keep_ghost)]
verus! {

#[verifier::external_type_specification]
pub struct ExNvTimingAccum(NvTimingAccum);

#[verifier::external_type_specification]
pub struct ExBeginRenderSubmitPlan(BeginRenderSubmitPlan);

#[verifier::external_type_specification]
pub struct ExBeforePresentPlan(BeforePresentPlan);

#[verifier::external_type_specification]
pub struct ExAfterPresentPlan(AfterPresentPlan);

#[verifier::external_type_specification]
pub struct ExSleepPlan(SleepPlan);

#[verifier::external_type_specification]
pub struct ExNvModeApplied(NvModeApplied);

#[verifier::external_type_specification]
pub struct ExSurfaceExtentPlan(SurfaceExtentPlan);

#[verifier::external_type_specification]
pub struct ExFlipRowsResult(FlipRowsResult);

#[verifier::external_type_specification]
pub struct ExSizeSettleState(SizeSettleState);

#[verifier::external_type_specification]
pub struct ExHeapLimitResult(HeapLimitResult);

#[verifier::external_type_specification]
pub struct ExPassTsState(PassTsState);

#[verifier::external_type_specification]
pub struct ExFramePeakState(FramePeakState);

#[verifier::external_type_specification]
pub struct ExPassTsAction(PassTsAction);

#[verifier::external_type_specification]
pub struct ExFnv64TrimResult(Fnv64TrimResult);

#[verifier::external_type_specification]
pub struct ExTallyRecordPlan(TallyRecordPlan);

#[verifier::external_type_specification]
pub struct ExHandoverScope(HandoverScope);

#[verifier::external_type_specification]
pub struct ExCopyDstExtent(CopyDstExtent);

#[verifier::external_type_specification]
pub struct ExImageRegionCheck(ImageRegionCheck);

#[verifier::external_type_specification]
pub struct ExViewportFlipI32(ViewportFlipI32);

pub open spec fn spec_inside_i64(at: int, n: int, size: int) -> bool {
    at >= 0 && n >= 0 && at <= size && n <= size - at
}

pub open spec fn spec_inside_i32(at: int, n: int, size: int) -> bool {
    at >= 0 && n >= 0 && at <= size && n <= size - at
}

pub open spec fn spec_inside_u64(at: int, n: int, size: int) -> bool {
    0 <= at && 0 <= n && at <= size && n <= size - at
}

pub open spec fn spec_is_depth_fmt(f: u8) -> bool {
    f == FMT_D16 || f == FMT_D24 || f == FMT_D24S8 || f == FMT_D32F || f == FMT_D32FS8
}

pub open spec fn spec_is_compressed_fmt(f: u8) -> bool {
    f >= FMT_BC1
}

pub open spec fn spec_is_transient_create_err(r: i32) -> bool {
    r == VK_ERROR_NATIVE_WINDOW_IN_USE_KHR
        || r == VK_ERROR_SURFACE_LOST_KHR
        || r == VK_ERROR_OUT_OF_DATE_KHR
}

pub open spec fn spec_is_ascii_digit(b: u8) -> bool {
    b'0' <= b && b <= b'9'
}

} // verus!

// ===========================================================================
// Shared Bounds & Format Helpers (Verus-verified)
// ===========================================================================

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> spec_inside_i64(at as int, n as int, size as int),
))]
pub const fn bounds_inside_i64(at: i64, n: i64, size: i64) -> bool {
    at >= 0 && n >= 0 && at <= size && n <= size - at
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> spec_inside_i32(at as int, n as int, size as int),
))]
pub const fn bounds_inside_i32(at: i32, n: i32, size: i32) -> bool {
    at >= 0 && n >= 0 && at <= size && n <= size - at
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> spec_inside_u64(at as int, n as int, size as int),
))]
pub const fn bounds_inside_u64(at: u64, n: u64, size: u64) -> bool {
    at <= size && n <= size - at
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r ==> spec_inside_i64(at as int, bytes as int, size as int),
))]
pub const fn bounds_in_words_i64(at: i64, bytes: i64, size: i64) -> bool {
    ((at | bytes) & 3) == 0 && bounds_inside_i64(at, bytes, size)
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> spec_is_depth_fmt(fmt),
))]
pub const fn fmt_is_depth(fmt: u8) -> bool {
    fmt == FMT_D16
        || fmt == FMT_D24
        || fmt == FMT_D24S8
        || fmt == FMT_D32F
        || fmt == FMT_D32FS8
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> spec_is_compressed_fmt(fmt),
))]
pub const fn fmt_is_compressed(fmt: u8) -> bool {
    fmt >= FMT_BC1
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == 8 || r == 16,
))]
pub const fn fmt_block_bytes(fmt: u8) -> i32 {
    if fmt == FMT_BC1 || fmt == FMT_BC1A || fmt == FMT_BC4 || fmt == FMT_BC4S {
        8
    } else {
        16
    }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == 1 || r == 2 || r == 4 || r == 8 || r == 16,
))]
pub const fn fmt_texel_bytes(fmt: u8) -> i32 {
    if fmt == FMT_R8 || fmt == FMT_R8UI {
        1
    } else if fmt == FMT_RG8 || fmt == FMT_R16F || fmt == FMT_D16 {
        2
    } else if fmt == FMT_RG16F
        || fmt == FMT_R32F
        || fmt == FMT_R32UI
        || fmt == FMT_RGBA8
        || fmt == FMT_RGBA8_SRGB
        || fmt == FMT_BGRA8
        || fmt == FMT_R11G11B10F
        || fmt == FMT_D24
        || fmt == FMT_D24S8
        || fmt == FMT_D32F
    {
        4
    } else if fmt == FMT_RGBA16F || fmt == FMT_RG32F || fmt == FMT_RG32UI || fmt == FMT_D32FS8 {
        8
    } else {
        16
    }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r >= 1 && r <= 16,
))]
pub const fn fmt_texel_or_block_bytes(fmt: u8) -> i32 {
    if fmt_is_compressed(fmt) {
        fmt_block_bytes(fmt)
    } else {
        fmt_texel_bytes(fmt)
    }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        layers >= 0,
        layers <= i32::MAX / 6,
    ensures
        kind == IMAGE_KIND_TEX3D ==> r == 1,
        (kind == IMAGE_KIND_CUBE || kind == IMAGE_KIND_CUBE_ARRAY) ==> r == layers * 6,
        (kind != IMAGE_KIND_TEX3D && kind != IMAGE_KIND_CUBE && kind != IMAGE_KIND_CUBE_ARRAY) ==> r == layers,
))]
pub const fn image_effective_layers(kind: u8, layers: i32) -> i32 {
    if kind == IMAGE_KIND_TEX3D {
        1
    } else if kind == IMAGE_KIND_CUBE || kind == IMAGE_KIND_CUBE_ARRAY {
        layers * 6
    } else {
        layers
    }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        dim >= 0,
        mip >= 0,
    ensures
        r >= 1,
        dim >= 1 ==> r <= dim,
        dim == 0 ==> r == 1,
))]
pub const fn mip_dim(dim: i32, mip: i32) -> i32 {
    if mip >= 31 || dim == 0 {
        1
    } else {
        let s = dim >> (mip as u32);
        if s > dim {
            dim
        } else if s > 1 {
            s
        } else {
            1
        }
    }
}

// ===========================================================================
// 1. Latency Pacing (`VkBackend.Latency`)
// ===========================================================================

/// Choose at most one low-latency extension from the device's vendor and verified extension/feature
/// matrix (`VkBackend.PickLowLatency`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == LOW_LATENCY_NONE || r == LOW_LATENCY_NV2 || r == LOW_LATENCY_AMD,
        r == LOW_LATENCY_NV2 ==> (has_nv_ext && has_present_id_ext && has_present_id_feature),
        r == LOW_LATENCY_AMD ==> (has_amd_ext && has_amd_feature),
        (vendor_id == VENDOR_AMD && has_amd_ext && has_amd_feature) ==> r == LOW_LATENCY_AMD,
        (vendor_id == VENDOR_NVIDIA && has_nv_ext && has_present_id_ext && has_present_id_feature) ==> r == LOW_LATENCY_NV2,
        (!(has_nv_ext && has_present_id_ext && has_present_id_feature) && !(has_amd_ext && has_amd_feature)) ==> r == LOW_LATENCY_NONE,
))]
pub const fn vk_pick_low_latency(
    vendor_id: u32,
    has_nv_ext: bool,
    has_present_id_ext: bool,
    has_present_id_feature: bool,
    has_amd_ext: bool,
    has_amd_feature: bool,
) -> u8 {
    let nv_ok = has_nv_ext && has_present_id_ext && has_present_id_feature;
    let amd_ok = has_amd_ext && has_amd_feature;
    if vendor_id == VENDOR_AMD {
        if amd_ok {
            LOW_LATENCY_AMD
        } else if nv_ok {
            LOW_LATENCY_NV2
        } else {
            LOW_LATENCY_NONE
        }
    } else if nv_ok {
        LOW_LATENCY_NV2
    } else if amd_ok {
        LOW_LATENCY_AMD
    } else {
        LOW_LATENCY_NONE
    }
}

/// Next strictly increasing non-zero `VkPresentIdKHR` value (`VkBackend.NextPresentId`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r >= 1,
        frame_id > last_present_id ==> r == frame_id,
        (frame_id <= last_present_id && last_present_id < u64::MAX) ==> r == last_present_id + 1,
        last_present_id < u64::MAX ==> r > last_present_id,
))]
pub const fn vk_next_present_id(frame_id: u64, last_present_id: u64) -> u64 {
    if frame_id > last_present_id {
        frame_id
    } else if last_present_id < u64::MAX {
        last_present_id + 1
    } else {
        u64::MAX
    }
}

/// Next monotonically non-decreasing non-zero `VkLatencySubmissionPresentIdNV` value
/// (`VkBackend.NextSubmitPresentId`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r >= 1,
        r >= last_submit_id,
        (frame_id >= last_submit_id && frame_id > 0) ==> r == frame_id,
))]
pub const fn vk_next_submit_present_id(frame_id: u64, last_submit_id: u64) -> u64 {
    if frame_id >= last_submit_id && frame_id > 0 {
        frame_id
    } else if last_submit_id > 1 {
        last_submit_id
    } else {
        1
    }
}

/// Minimum frame interval in microseconds for an FPS cap (`0` = uncapped).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        max_fps == 0 ==> r == 0,
        max_fps > 0 ==> r == 1_000_000u32 / max_fps,
))]
pub const fn vk_min_interval_us(max_fps: u32) -> u32 {
    if max_fps == 0 {
        0
    } else {
        1_000_000u32 / max_fps
    }
}

/// Fold one completed `VkLatencyTimingsFrameReportNV` into period accumulators without
/// double-counting, underflowing queue wait, or mixing pre-toggle frames
/// (`VkBackend.AccumulateNvTimingReport`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(accepted =>
    ensures
        (present_id == 0 || present_id <= old(acc).last_present_id || present_id <= min_present_id
            || sim_start_us == 0 || gpu_end_us <= sim_start_us) ==> (
            !accepted
                && final(acc).last_present_id == old(acc).last_present_id
                && final(acc).render_us_sum == old(acc).render_us_sum
                && final(acc).queue_us_sum == old(acc).queue_us_sum
                && final(acc).sample_count == old(acc).sample_count
        ),
        accepted ==> (
            final(acc).last_present_id == present_id
                && final(acc).last_present_id > old(acc).last_present_id
                && final(acc).last_present_id > min_present_id
                && final(acc).render_us_sum >= old(acc).render_us_sum
                && final(acc).queue_us_sum >= old(acc).queue_us_sum
                && (old(acc).sample_count < i32::MAX ==> final(acc).sample_count == old(acc).sample_count + 1)
        ),
))]
pub fn vk_accumulate_nv_timing(
    present_id: u64,
    sim_start_us: u64,
    render_submit_end_us: u64,
    gpu_start_us: u64,
    gpu_end_us: u64,
    min_present_id: u64,
    acc: &mut NvTimingAccum,
) -> bool {
    if present_id == 0 || present_id <= acc.last_present_id || present_id <= min_present_id {
        return false;
    }
    if sim_start_us == 0 || gpu_end_us <= sim_start_us {
        return false;
    }
    let render_us = gpu_end_us - sim_start_us;
    let queue_us = if render_submit_end_us > 0 && gpu_start_us > render_submit_end_us {
        gpu_start_us - render_submit_end_us
    } else {
        0
    };
    acc.last_present_id = present_id;
    acc.render_us_sum = if acc.render_us_sum <= u64::MAX - render_us {
        acc.render_us_sum + render_us
    } else {
        u64::MAX
    };
    acc.queue_us_sum = if acc.queue_us_sum <= u64::MAX - queue_us {
        acc.queue_us_sum + queue_us
    } else {
        u64::MAX
    };
    if acc.sample_count < i32::MAX {
        acc.sample_count += 1;
    }
    true
}

/// Decide the render-thread action when syncing the `alloy.lowlatency` knob (`VkBackend.SyncLowLatency`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == LAT_SYNC_NOP || r == LAT_SYNC_MARK_SWAP_STALE || r == LAT_SYNC_APPLY_NV_MODE || r == LAT_SYNC_SEND_AMD_OFF,
        kind == LOW_LATENCY_NONE ==> r == LAT_SYNC_NOP,
        (kind == LOW_LATENCY_NV2 && !has_swapchain) ==> r == LAT_SYNC_NOP,
        (kind == LOW_LATENCY_NV2 && has_swapchain && enabled && !swapchain_armed) ==> r == LAT_SYNC_MARK_SWAP_STALE,
        (kind == LOW_LATENCY_AMD && !enabled && applied_mode == 1) ==> r == LAT_SYNC_SEND_AMD_OFF,
))]
pub const fn vk_latency_sync_plan(
    kind: u8,
    enabled: bool,
    has_swapchain: bool,
    swapchain_armed: bool,
    applied_mode: i32,
) -> u8 {
    if kind == LOW_LATENCY_NONE {
        return LAT_SYNC_NOP;
    }
    if kind == LOW_LATENCY_NV2 {
        if !has_swapchain {
            return LAT_SYNC_NOP;
        }
        if enabled && !swapchain_armed {
            return LAT_SYNC_MARK_SWAP_STALE;
        }
        let want = if enabled { 1 } else { 0 };
        if swapchain_armed && applied_mode != want {
            return LAT_SYNC_APPLY_NV_MODE;
        }
        return LAT_SYNC_NOP;
    }
    if kind == LOW_LATENCY_AMD && !enabled && applied_mode == 1 {
        LAT_SYNC_SEND_AMD_OFF
    } else {
        LAT_SYNC_NOP
    }
}

/// Compute state updates after `vkSetLatencySleepModeNV` succeeds (`VkBackend.ApplyNvSleepMode`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.new_applied_mode == (if enabled { 1i32 } else { 0i32 }),
        r.reset_timings == 0 || r.reset_timings == 1,
        (applied_mode != -1 && applied_mode != r.new_applied_mode) <==> r.reset_timings == 1,
        r.reset_timings == 1 ==> r.new_min_present_id == frame_id,
))]
pub const fn vk_latency_nv_mode_applied(
    applied_mode: i32,
    enabled: bool,
    frame_id: u64,
) -> NvModeApplied {
    let want = if enabled { 1 } else { 0 };
    let changed = applied_mode != -1 && applied_mode != want;
    NvModeApplied {
        new_min_present_id: if changed { frame_id } else { 0 },
        new_applied_mode: want,
        reset_timings: if changed { 1 } else { 0 },
        _pad: [0; 3],
    }
}

/// Plan NV simulation-end & render-submit-start markers (`VkBackend.BeginRenderSubmit`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        !nv_swap_armed ==> (r.emit_sim_end == 0 && r.emit_render_start == 0),
        nv_swap_armed ==> (r.new_in_sim == 0 && r.new_in_render == 1),
        (nv_swap_armed && in_sim) ==> (r.emit_sim_end == 1 && r.sim_end_id == frame_id),
        (nv_swap_armed && !in_render) ==> r.emit_render_start == 1,
        (nv_swap_armed && in_render) ==> r.emit_render_start == 0,
))]
pub const fn vk_latency_begin_render_submit(
    nv_swap_armed: bool,
    in_sim: bool,
    in_render: bool,
    frame_id: u64,
    last_present_id: u64,
) -> BeginRenderSubmitPlan {
    if !nv_swap_armed {
        return BeginRenderSubmitPlan {
            sim_end_id: 0,
            new_frame_id: frame_id,
            emit_sim_end: 0,
            emit_render_start: 0,
            new_in_sim: if in_sim { 1 } else { 0 },
            new_in_render: if in_render { 1 } else { 0 },
            _pad: [0; 4],
        };
    }
    let emit_sim_end = if in_sim { 1u8 } else { 0u8 };
    let sim_end_id = if in_sim { frame_id } else { 0u64 };
    let next_fid = if !in_sim && !in_render {
        vk_next_present_id(frame_id, last_present_id)
    } else {
        frame_id
    };
    let emit_render_start = if !in_render { 1u8 } else { 0u8 };
    BeginRenderSubmitPlan {
        sim_end_id,
        new_frame_id: next_fid,
        emit_sim_end,
        emit_render_start,
        new_in_sim: 0,
        new_in_render: 1,
        _pad: [0; 4],
    }
}

/// Plan pre-present markers and `VkPresentIdKHR` (`VkBackend.BeforeQueuePresent`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.action == LAT_BEFORE_NONE || r.action == LAT_BEFORE_AMD_PRESENT || r.action == LAT_BEFORE_NV_PRESENT_START,
        r.action == LAT_BEFORE_NV_PRESENT_START ==> (r.present_id >= 1 && r.new_frame_id == r.present_id),
        r.action != LAT_BEFORE_NV_PRESENT_START ==> r.present_id == 0,
        r.action == LAT_BEFORE_AMD_PRESENT ==> r.new_amd_input_sent == 0,
))]
pub const fn vk_latency_before_present(
    kind: u8,
    enabled: bool,
    amd_input_sent: bool,
    nv_swap_armed: bool,
    frame_id: u64,
    last_present_id: u64,
) -> BeforePresentPlan {
    if kind == LOW_LATENCY_AMD && enabled && amd_input_sent {
        return BeforePresentPlan {
            present_id: 0,
            new_frame_id: frame_id,
            action: LAT_BEFORE_AMD_PRESENT,
            new_amd_input_sent: 0,
            _pad: [0; 6],
        };
    }
    if nv_swap_armed {
        let pid = vk_next_present_id(frame_id, last_present_id);
        return BeforePresentPlan {
            present_id: pid,
            new_frame_id: pid,
            action: LAT_BEFORE_NV_PRESENT_START,
            new_amd_input_sent: if amd_input_sent { 1 } else { 0 },
            _pad: [0; 6],
        };
    }
    BeforePresentPlan {
        present_id: 0,
        new_frame_id: frame_id,
        action: LAT_BEFORE_NONE,
        new_amd_input_sent: if amd_input_sent { 1 } else { 0 },
        _pad: [0; 6],
    }
}

/// Plan post-present marker, `last_present_id` advance, and periodic timing poll
/// (`VkBackend.AfterQueuePresent`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        (vk_result == VK_SUCCESS || vk_result == VK_SUBOPTIMAL_KHR) <==> r.presented == 1,
        (present_id != 0 && nv_swap_armed) <==> r.emit_present_end == 1,
        (present_id != 0 && r.presented == 1) ==> r.new_last_present_id == present_id,
        !(present_id != 0 && r.presented == 1) ==> r.new_last_present_id == last_present_id,
        r.poll_timings == 1 ==> (r.presented == 1 && nv_swap_armed && can_timings),
))]
pub const fn vk_latency_after_present(
    nv_swap_armed: bool,
    can_timings: bool,
    present_id: u64,
    vk_result: i32,
    last_present_id: u64,
    poll_tick: i32,
) -> AfterPresentPlan {
    let presented = vk_result == VK_SUCCESS || vk_result == VK_SUBOPTIMAL_KHR;
    let new_last_id = if present_id != 0 && presented {
        present_id
    } else {
        last_present_id
    };
    let emit_present_end = if present_id != 0 && nv_swap_armed {
        1u8
    } else {
        0u8
    };
    let (new_tick, poll_timings) = if presented && nv_swap_armed && can_timings {
        let next_tick = if poll_tick < i32::MAX {
            poll_tick + 1
        } else {
            0
        };
        (next_tick, if (next_tick & 31) == 0 { 1u8 } else { 0u8 })
    } else {
        (poll_tick, 0u8)
    };
    AfterPresentPlan {
        new_last_present_id: new_last_id,
        new_poll_tick: new_tick,
        presented: if presented { 1 } else { 0 },
        emit_present_end,
        poll_timings,
        _pad: 0,
    }
}

/// Plan post-present low-latency sleep & next frame ID (`VkBackend.LowLatencySleep`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.action == LAT_SLEEP_NOP
            || r.action == LAT_SLEEP_NV_SIM_ONLY
            || r.action == LAT_SLEEP_NV_SLEEP_AND_SIM
            || r.action == LAT_SLEEP_AMD_INPUT,
        (!swap_ready || !presented_since_sleep || kind == LOW_LATENCY_NONE) ==> r.action == LAT_SLEEP_NOP,
        (r.action == LAT_SLEEP_NV_SIM_ONLY || r.action == LAT_SLEEP_NV_SLEEP_AND_SIM) ==> r.new_frame_id >= 1,
        r.action == LAT_SLEEP_NV_SLEEP_AND_SIM ==> (sleep_val < u64::MAX ==> r.next_sleep_val == sleep_val + 1),
))]
pub const fn vk_latency_sleep_plan(
    kind: u8,
    low_latency: bool,
    swap_ready: bool,
    swapchain_armed: bool,
    nv_sleep_active: bool,
    presented_since_sleep: bool,
    frame_id: u64,
    last_present_id: u64,
    sleep_val: u64,
) -> SleepPlan {
    if kind == LOW_LATENCY_NONE || !swap_ready || !presented_since_sleep {
        return SleepPlan {
            new_frame_id: frame_id,
            next_sleep_val: sleep_val,
            action: LAT_SLEEP_NOP,
            _pad: [0; 7],
        };
    }
    if kind == LOW_LATENCY_NV2 {
        if !swapchain_armed {
            return SleepPlan {
                new_frame_id: frame_id,
                next_sleep_val: sleep_val,
                action: LAT_SLEEP_NOP,
                _pad: [0; 7],
            };
        }
        let bumped = if frame_id < u64::MAX {
            frame_id + 1
        } else {
            u64::MAX
        };
        let next_fid = vk_next_present_id(bumped, last_present_id);
        let next_sleep = if sleep_val < u64::MAX {
            sleep_val + 1
        } else {
            u64::MAX
        };
        return SleepPlan {
            new_frame_id: next_fid,
            next_sleep_val: if nv_sleep_active { next_sleep } else { sleep_val },
            action: if nv_sleep_active {
                LAT_SLEEP_NV_SLEEP_AND_SIM
            } else {
                LAT_SLEEP_NV_SIM_ONLY
            },
            _pad: [0; 7],
        };
    }
    if low_latency && kind == LOW_LATENCY_AMD {
        let next_fid = if frame_id < u64::MAX {
            frame_id + 1
        } else {
            u64::MAX
        };
        return SleepPlan {
            new_frame_id: next_fid,
            next_sleep_val: sleep_val,
            action: LAT_SLEEP_AMD_INPUT,
            _pad: [0; 7],
        };
    }
    SleepPlan {
        new_frame_id: frame_id,
        next_sleep_val: sleep_val,
        action: LAT_SLEEP_NOP,
        _pad: [0; 7],
    }
}

// ===========================================================================
// 2. Present, Swapchain, Resize & Screen (`VkBackend.Present`, `VkBackend.Screen`)
// ===========================================================================

/// Map engine swap interval (`0` off, `< 0` adaptive, `> 0` vsync) to `VkPresentModeKHR`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        interval == 0 ==> r == VK_PRESENT_MODE_IMMEDIATE,
        interval < 0 ==> r == VK_PRESENT_MODE_FIFO_RELAXED,
        interval > 0 ==> r == VK_PRESENT_MODE_FIFO,
))]
pub const fn vk_present_mode_for_interval(interval: i32) -> i32 {
    if interval == 0 {
        VK_PRESENT_MODE_IMMEDIATE
    } else if interval < 0 {
        VK_PRESENT_MODE_FIFO_RELAXED
    } else {
        VK_PRESENT_MODE_FIFO
    }
}

/// Select the actual surface present mode with Mailbox fallback for Immediate and FIFO universal
/// fallback (`VkBackend.MakeSwapchain`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        has_want ==> r == want,
        (!has_want && want == VK_PRESENT_MODE_IMMEDIATE && has_mailbox) ==> r == VK_PRESENT_MODE_MAILBOX,
        (!has_want && !(want == VK_PRESENT_MODE_IMMEDIATE && has_mailbox)) ==> r == VK_PRESENT_MODE_FIFO,
))]
pub const fn vk_select_present_mode(want: i32, has_want: bool, has_mailbox: bool) -> i32 {
    if has_want {
        want
    } else if want == VK_PRESENT_MODE_IMMEDIATE && has_mailbox {
        VK_PRESENT_MODE_MAILBOX
    } else {
        VK_PRESENT_MODE_FIFO
    }
}

/// Whether a swapchain create error holds for the session (`VkBackend.CreateRefusalHolds`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (waits >= SWAP_MAX_WAITS || !spec_is_transient_create_err(vk_result)),
))]
pub const fn vk_create_refusal_holds(vk_result: i32, waits: i32) -> bool {
    waits >= SWAP_MAX_WAITS
        || !(vk_result == VK_ERROR_NATIVE_WINDOW_IN_USE_KHR
            || vk_result == VK_ERROR_SURFACE_LOST_KHR
            || vk_result == VK_ERROR_OUT_OF_DATE_KHR)
}

/// Whether the existing swapchain still satisfies `(want_mode, want_w, want_h)`
/// (`VkBackend.ChainFits`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (live && !stale && have_mode == want_mode && (dictated || (have_w == want_w && have_h == want_h))),
))]
pub const fn vk_chain_fits(
    live: bool,
    stale: bool,
    dictated: bool,
    have_mode: i32,
    have_w: i32,
    have_h: i32,
    want_mode: i32,
    want_w: i32,
    want_h: i32,
) -> bool {
    live && !stale && have_mode == want_mode && (dictated || (have_w == want_w && have_h == want_h))
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        min_v <= max_v,
    ensures
        min_v <= r && r <= max_v,
))]
const fn clamp_i32_to_u32_range(want: i32, min_v: u32, max_v: u32) -> u32 {
    if want <= 0 {
        min_v
    } else {
        let u = want as u32;
        if u < min_v {
            min_v
        } else if u > max_v {
            max_v
        } else {
            u
        }
    }
}

/// Resolve swapchain extent from surface capabilities (`VkBackend.SurfaceExtent`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        (cur_w != u32::MAX) <==> (r.dictated == 1),
        (cur_w != u32::MAX) ==> (r.width == cur_w && r.height == cur_h),
        (cur_w == u32::MAX && min_w <= max_w) ==> (min_w <= r.width && r.width <= max_w),
        (cur_w == u32::MAX && min_h <= max_h) ==> (min_h <= r.height && r.height <= max_h),
        (r.width == 0 || r.height == 0) <==> (r.empty == 1),
))]
pub const fn vk_surface_extent(
    cur_w: u32,
    cur_h: u32,
    min_w: u32,
    min_h: u32,
    max_w: u32,
    max_h: u32,
    want_w: i32,
    want_h: i32,
) -> SurfaceExtentPlan {
    let dictated = cur_w != u32::MAX;
    let (w, h) = if dictated {
        (cur_w, cur_h)
    } else {
        let ew = if min_w <= max_w {
            clamp_i32_to_u32_range(want_w, min_w, max_w)
        } else {
            min_w
        };
        let eh = if min_h <= max_h {
            clamp_i32_to_u32_range(want_h, min_h, max_h)
        } else {
            min_h
        };
        (ew, eh)
    };
    let empty = if w == 0 || h == 0 { 1u8 } else { 0u8 };
    SurfaceExtentPlan {
        width: w,
        height: h,
        dictated: if dictated { 1 } else { 0 },
        empty,
        _pad: [0; 2],
    }
}

/// Swapchain image count clamped to `[min_image_count, max_image_count]` (with `0` meaning no
/// upper bound), aiming for `max(min_image_count + 1, desired)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        max_image_count != 0 ==> r <= max_image_count,
        (max_image_count == 0 && min_image_count < u32::MAX) ==> (r >= min_image_count + 1 && r >= desired),
        (max_image_count != 0 && min_image_count <= max_image_count) ==> r >= min_image_count,
))]
pub const fn vk_swapchain_image_count(
    min_image_count: u32,
    max_image_count: u32,
    desired: u32,
) -> u32 {
    let plus1 = if min_image_count < u32::MAX {
        min_image_count + 1
    } else {
        u32::MAX
    };
    let count = if plus1 > desired { plus1 } else { desired };
    if max_image_count != 0 && count > max_image_count {
        max_image_count
    } else {
        count
    }
}

/// Check surface usage flags for color attachment + transfer destination (`VkBackend.SurfaceRefusal`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == SURFACE_OK || r == SURFACE_NO_COLOR_ATTACHMENT || r == SURFACE_NO_TRANSFER_DST,
        ((usage_flags & VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT) == 0) <==> (r == SURFACE_NO_COLOR_ATTACHMENT),
        ((usage_flags & VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT) != 0 && (usage_flags & VK_IMAGE_USAGE_TRANSFER_DST_BIT) == 0)
            <==> (r == SURFACE_NO_TRANSFER_DST),
))]
pub const fn vk_surface_refusal(usage_flags: u32) -> u8 {
    if (usage_flags & VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT) == 0 {
        SURFACE_NO_COLOR_ATTACHMENT
    } else if (usage_flags & VK_IMAGE_USAGE_TRANSFER_DST_BIT) == 0 {
        SURFACE_NO_TRANSFER_DST
    } else {
        SURFACE_OK
    }
}

/// Classify `vkQueuePresentKHR` return code (`VkBackend.ShowScreen`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == PRESENT_RESULT_OK || r == PRESENT_RESULT_STALE || r == PRESENT_RESULT_FAULT,
        vk_result == VK_SUCCESS <==> r == PRESENT_RESULT_OK,
        (vk_result == VK_ERROR_OUT_OF_DATE_KHR || vk_result == VK_SUBOPTIMAL_KHR) <==> r == PRESENT_RESULT_STALE,
))]
pub const fn vk_present_result_action(vk_result: i32) -> u8 {
    if vk_result == VK_ERROR_OUT_OF_DATE_KHR || vk_result == VK_SUBOPTIMAL_KHR {
        PRESENT_RESULT_STALE
    } else if vk_result == VK_SUCCESS {
        PRESENT_RESULT_OK
    } else {
        PRESENT_RESULT_FAULT
    }
}

/// Whether a `(VkFormat, VkColorSpaceKHR)` pair is an acceptable 8-bit UNORM sRGB-nonlinear
/// swapchain surface format (`VkBackend.PickFormat`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> ((vk_format == VK_FORMAT_B8G8R8A8_UNORM || vk_format == VK_FORMAT_R8G8B8A8_UNORM)
            && color_space == VK_COLOR_SPACE_SRGB_NONLINEAR),
))]
pub const fn vk_surface_format_ok(vk_format: i32, color_space: i32) -> bool {
    (vk_format == VK_FORMAT_B8G8R8A8_UNORM || vk_format == VK_FORMAT_R8G8B8A8_UNORM)
        && color_space == VK_COLOR_SPACE_SRGB_NONLINEAR
}

/// Flip GL bottom-up scissor rows `[y, y + h)` into top-down rows of an image `height` tall,
/// clipped at row `0` (`VkBackend.FlipRows`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.y >= 0 && r.h >= 0,
        (height >= 0 && y >= 0 && h >= 0 && (y as i64) + (h as i64) <= (height as i64)) ==> (
            r.y as int == (height as int) - ((y as int) + (h as int)) && r.h == h
        ),
        (height >= 0 && y >= 0 && h >= 0 && (y as i64) <= (height as i64) && (y as i64) + (h as i64) > (height as i64)) ==> (
            r.y == 0 && r.h as int == (height as int) - (y as int)
        ),
))]
pub const fn vk_flip_rows(height: i32, y: i32, h: i32) -> FlipRowsResult {
    let hi = height as i64;
    let yi = y as i64;
    let h_len = h as i64;
    let top_raw = hi - (yi + h_len);
    let top = if top_raw > 0 { top_raw } else { 0 };
    let out_h_raw = hi - yi - top;
    let out_h = if out_h_raw > 0 { out_h_raw } else { 0 };
    let out_y_i32 = if top > i32::MAX as i64 {
        i32::MAX
    } else {
        top as i32
    };
    let out_h_i32 = if out_h > i32::MAX as i64 {
        i32::MAX
    } else {
        out_h as i32
    };
    FlipRowsResult {
        y: out_y_i32,
        h: out_h_i32,
    }
}

/// Compute viewport rectangle with optional top-down Y flip (`VkBackend.Viewport`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.x == x && r.w == w,
        flip_h == 0 ==> (r.y == y && r.h == h),
))]
pub const fn vk_viewport_flip(x: i32, y: i32, w: i32, h: i32, flip_h: i32) -> ViewportFlipI32 {
    if flip_h == 0 {
        ViewportFlipI32 { x, y, w, h }
    } else {
        let fy = (flip_h as i64) - (y as i64);
        let fh = -(h as i64);
        let fy_clamped = if fy > i32::MAX as i64 {
            i32::MAX
        } else if fy < i32::MIN as i64 {
            i32::MIN
        } else {
            fy as i32
        };
        let fh_clamped = if fh > i32::MAX as i64 {
            i32::MAX
        } else if fh < i32::MIN as i64 {
            i32::MIN
        } else {
            fh as i32
        };
        ViewportFlipI32 {
            x,
            y: fy_clamped,
            w,
            h: fh_clamped,
        }
    }
}

/// Advance resize-hold / wobble debounce counter (`VkBackend.SizeSettle.Held`).
/// Any change in `(a, b, c, d)` resets the streak to `1`; returns `true` once `SETTLE_FRAMES`
/// consecutive frames ask for the same size.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ready =>
    ensures
        final(s).want_a == a && final(s).want_b == b && final(s).want_c == c && final(s).want_d == d,
        (old(s).want_a != a || old(s).want_b != b || old(s).want_c != c || old(s).want_d != d) ==> (
            final(s).held == 1 && !ready
        ),
        ready <==> final(s).held >= SETTLE_FRAMES,
))]
pub fn vk_size_settle_step(s: &mut SizeSettleState, a: i32, b: i32, c: i32, d: i32) -> bool {
    if s.want_a != a || s.want_b != b || s.want_c != c || s.want_d != d {
        s.want_a = a;
        s.want_b = b;
        s.want_c = c;
        s.want_d = d;
        s.held = 0;
    }
    if s.held < i32::MAX {
        s.held += 1;
    }
    s.held >= SETTLE_FRAMES
}

/// Reset resize settle streak when the active context's own size is requested again
/// (`VkBackend.SizeSettle.Clear`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    ensures
        final(s).held == 0,
))]
pub fn vk_size_settle_clear(s: &mut SizeSettleState) {
    s.held = 0;
}

// ===========================================================================
// 3. Residency, Memory & Pipeline Cache (`VkBackend.{Residency,Memory,Cache}`)
// ===========================================================================

/// True when an image's usage merits high VRAM residency priority (`VkBackend.PriorityOf`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> ((image_use & (IMAGE_USE_COLOR_TARGET | IMAGE_USE_DEPTH_TARGET | IMAGE_USE_STORAGE)) != 0),
))]
pub const fn vk_image_is_high_priority(image_use: u16) -> bool {
    (image_use & (IMAGE_USE_COLOR_TARGET | IMAGE_USE_DEPTH_TARGET | IMAGE_USE_STORAGE)) != 0
}

/// True when a buffer's memory kind merits high VRAM residency priority (`VkBackend.PriorityOf`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (memory_kind == MEMORY_KIND_DEVICE),
))]
pub const fn vk_buffer_is_high_priority(memory_kind: u8) -> bool {
    memory_kind == MEMORY_KIND_DEVICE
}

/// Overflow policy when device-local memory is exhausted for an image (`VkBackend.OverflowOf`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == OVERFLOW_REFUSE || r == OVERFLOW_SYSTEM_RAM,
        ((image_use & IMAGE_USE_NO_SPILL) != 0) ==> r == OVERFLOW_REFUSE,
))]
pub const fn vk_image_overflow_policy(image_use: u16) -> u8 {
    if (image_use & IMAGE_USE_NO_SPILL) == 0 && vk_image_is_high_priority(image_use) {
        OVERFLOW_SYSTEM_RAM
    } else {
        OVERFLOW_REFUSE
    }
}

/// Overflow policy when device-local memory is exhausted for a buffer (`VkBackend.OverflowOf`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == OVERFLOW_REFUSE || r == OVERFLOW_SYSTEM_RAM,
        ((buffer_use & (BUFFER_USE_VERTEX | BUFFER_USE_INDEX)) != 0) <==> r == OVERFLOW_REFUSE,
))]
pub const fn vk_buffer_overflow_policy(buffer_use: u8) -> u8 {
    if (buffer_use & (BUFFER_USE_VERTEX | BUFFER_USE_INDEX)) != 0 {
        OVERFLOW_REFUSE
    } else {
        OVERFLOW_SYSTEM_RAM
    }
}

/// True when `vk_result` reports heap exhaustion (`VkBackend.NoRoom`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (vk_result == VK_ERROR_OUT_OF_DEVICE_MEMORY || vk_result == VK_ERROR_OUT_OF_HOST_MEMORY),
))]
pub const fn vk_is_no_room_result(vk_result: i32) -> bool {
    vk_result == VK_ERROR_OUT_OF_DEVICE_MEMORY || vk_result == VK_ERROR_OUT_OF_HOST_MEMORY
}

/// Exact overflow-free 80% (`4/5`) headroom check: `device_block_bytes < 0.8 * device_local_size`
/// (`VkBackend.RoomToMoveBack`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        device_local_size <= 0 ==> !r,
        (device_local_size > 0 && device_block_bytes >= 0) ==> (
            r <==> (5 * (device_block_bytes as int) < 4 * (device_local_size as int))
        ),
))]
pub const fn vk_room_to_move_back(device_block_bytes: i64, device_local_size: i64) -> bool {
    if device_local_size <= 0 {
        return false;
    }
    if device_block_bytes < 0 {
        return true;
    }
    device_block_bytes < device_local_size - (device_local_size / 5)
}

/// Combined residency move-back trigger check (`VkBackend.MoveBackCheck`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        (!has_spilled || frame < next_move_back || device_local_size <= 0) ==> !r,
))]
pub const fn vk_should_try_move_back(
    has_spilled: bool,
    frame: i64,
    next_move_back: i64,
    device_block_bytes: i64,
    device_local_size: i64,
) -> bool {
    has_spilled
        && frame >= next_move_back
        && vk_room_to_move_back(device_block_bytes, device_local_size)
}

/// Next frame eligible for a move-back retry (`frame + MOVE_BACK_PERIOD`, saturating).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        frame <= i64::MAX - MOVE_BACK_PERIOD ==> r == frame + MOVE_BACK_PERIOD,
        frame > i64::MAX - MOVE_BACK_PERIOD ==> r == i64::MAX,
))]
pub const fn vk_next_move_back_frame(frame: i64) -> i64 {
    if frame <= i64::MAX - MOVE_BACK_PERIOD {
        frame + MOVE_BACK_PERIOD
    } else {
        i64::MAX
    }
}

/// True when every device-local memory type is also host-visible (integrated / unified memory)
/// (`VkBackend.UnifiedMemory`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (forall|i: int| 0 <= i < type_flags@.len() ==>
            !((type_flags@[i] & VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT) != 0
                && (type_flags@[i] & VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT) == 0)),
))]
pub fn vk_is_unified_memory(type_flags: &[u32]) -> bool {
    let n = type_flags.len();
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n == type_flags.len(),
                forall|k: int| 0 <= k < i as int ==>
                    !((type_flags@[k] & VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT) != 0
                        && (type_flags@[k] & VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT) == 0),
            ]);
            verus_builtin::decreases(n - i);
        });
        let f = type_flags[i];
        if (f & VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT) != 0
            && (f & VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT) == 0
        {
            return false;
        }
        i += 1;
    }
    true
}

/// True when any memory type supports `VK_MEMORY_PROPERTY_LAZILY_ALLOCATED_BIT`
/// (`VkBackend.HasLazyMemory`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (exists|i: int| 0 <= i < type_flags@.len()
            && (type_flags@[i] & VK_MEMORY_PROPERTY_LAZILY_ALLOCATED_BIT) != 0),
))]
pub fn vk_has_lazy_memory(type_flags: &[u32]) -> bool {
    let n = type_flags.len();
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n == type_flags.len(),
                forall|k: int| 0 <= k < i as int ==>
                    (type_flags@[k] & VK_MEMORY_PROPERTY_LAZILY_ALLOCATED_BIT) == 0,
            ]);
            verus_builtin::decreases(n - i);
        });
        if (type_flags[i] & VK_MEMORY_PROPERTY_LAZILY_ALLOCATED_BIT) != 0 {
            return true;
        }
        i += 1;
    }
    false
}

/// Tightly packed byte size of one mip of one layer (`VkBackend.LevelBytes`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        w >= 0 && h >= 0 && d >= 0 && mip >= 0,
        w <= 65_536 && h <= 65_536 && d <= 4_096,
    ensures
        r >= 1,
))]
pub fn vk_level_bytes(kind: u8, fmt: u8, w: i32, h: i32, d: i32, mip: i32) -> i64 {
    let lw = mip_dim(w, mip) as i64;
    let lh = mip_dim(h, mip) as i64;
    if fmt_is_compressed(fmt) {
        let bw = (lw + 3) / 4;
        let bh = (lh + 3) / 4;
        let bb = fmt_block_bytes(fmt) as i64;
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(1 <= bw <= 16_385 && 1 <= bh <= 16_385);
            assert(1 <= bw * bh <= 16_385i64 * 16_385i64) by(nonlinear_arith)
                requires 1 <= bw <= 16_385, 1 <= bh <= 16_385;
            assert(1 <= (bw * bh) * bb <= 16_385i64 * 16_385i64 * 16i64) by(nonlinear_arith)
                requires 1 <= bw * bh <= 16_385i64 * 16_385i64, 1 <= bb <= 16;
        }
        (bw * bh) * bb
    } else {
        let lz = if kind == IMAGE_KIND_TEX3D {
            mip_dim(d, mip) as i64
        } else {
            1
        };
        let tb = fmt_texel_bytes(fmt) as i64;
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(1 <= lw <= 65_536 && 1 <= lh <= 65_536 && 1 <= lz <= 4_096 && 1 <= tb <= 16);
            assert(1 <= lw * lh <= 65_536i64 * 65_536i64) by(nonlinear_arith)
                requires 1 <= lw <= 65_536, 1 <= lh <= 65_536;
            assert(1 <= (lw * lh) * lz <= 65_536i64 * 65_536i64 * 4_096i64) by(nonlinear_arith)
                requires 1 <= lw * lh <= 65_536i64 * 65_536i64, 1 <= lz <= 4_096;
            assert(1 <= ((lw * lh) * lz) * tb <= 65_536i64 * 65_536i64 * 4_096i64 * 16i64) by(nonlinear_arith)
                requires 1 <= (lw * lh) * lz <= 65_536i64 * 65_536i64 * 4_096i64, 1 <= tb <= 16;
        }
        ((lw * lh) * lz) * tb
    }
}

/// Tightly packed byte size of every mip, layer, and sample of an image (`VkBackend.ImageBytes`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        w >= 0 && h >= 0 && d >= 0 && mips >= 0 && mips <= 32,
        w <= 65_536 && h <= 65_536 && d <= 4_096,
        layers >= 0 && layers <= 16_384,
        samples >= 0 && samples <= 64,
    ensures
        r >= 0,
))]
pub fn vk_image_bytes(
    kind: u8,
    fmt: u8,
    w: i32,
    h: i32,
    d: i32,
    mips: i32,
    layers: i32,
    samples: i32,
) -> i64 {
    let mut sum: i64 = 0;
    let mut m: i32 = 0;
    while m < mips {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                0 <= m <= mips,
                mips <= 32,
                w >= 0 && h >= 0 && d >= 0,
                w <= 65_536 && h <= 65_536 && d <= 4_096,
                sum >= 0,
            ]);
            verus_builtin::decreases(mips - m);
        });
        let lb = vk_level_bytes(kind, fmt, w, h, d, m);
        sum = if sum <= i64::MAX - lb {
            sum + lb
        } else {
            i64::MAX
        };
        m += 1;
    }
    let eff_layers = image_effective_layers(kind, layers) as i64;
    let eff_samples = if samples > 1 { samples as i64 } else { 1 };
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(0 <= eff_layers <= 98_304 && 1 <= eff_samples <= 64);
        assert(0 <= eff_layers * eff_samples <= 98_304i64 * 64i64) by(nonlinear_arith)
            requires 0 <= eff_layers <= 98_304, 1 <= eff_samples <= 64;
    }
    let mult = eff_layers * eff_samples;
    if mult == 0 {
        0
    } else if sum <= i64::MAX / mult {
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(0 <= sum * mult <= i64::MAX) by(nonlinear_arith)
                requires 0 <= sum, 1 <= mult, sum <= i64::MAX / mult;
        }
        sum * mult
    } else {
        i64::MAX
    }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        card > 0,
        size <= card,
        cap <= card,
    ensures
        r <= cap,
))]
fn mul_div_mib_floor(cap: u64, size: u64, card: u64) -> u64 {
    let scaled = ((cap as u128) * (size as u128) / (card as u128)) as u64;
    (scaled >> 20) << 20
}

/// Distribute `cap_mib` MiB across device-local heaps proportionally in whole MiB, leaving
/// non-device-local heaps at `VK_WHOLE_SIZE` (`VkBackend.HeapLimits`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        heap_sizes@.len() == heap_flags@.len(),
        out_limits@.len() >= heap_sizes@.len(),
        heap_sizes@.len() <= MAX_MEMORY_HEAPS,
    ensures
        r.applied == 0 || r.applied == 1,
        cap_mib <= 0 ==> r.applied == 0,
        r.card_bytes >= 0,
))]
pub fn vk_compute_heap_limits(
    cap_mib: i64,
    heap_sizes: &[u64],
    heap_flags: &[u32],
    out_limits: &mut [u64],
) -> HeapLimitResult {
    if cap_mib <= 0 || cap_mib > (i64::MAX / 1_048_576i64) {
        return HeapLimitResult {
            card_bytes: 0,
            applied: 0,
            _pad: [0; 7],
        };
    }
    let n = heap_sizes.len();
    let mut card: u64 = 0;
    let mut last: i32 = -1;
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n == heap_sizes.len(),
                n == heap_flags.len(),
                n <= MAX_MEMORY_HEAPS,
                card <= i64::MAX as u64,
                last >= -1,
                last < i as int,
            ]);
            verus_builtin::decreases(n - i);
        });
        if (heap_flags[i] & VK_MEMORY_HEAP_DEVICE_LOCAL_BIT) != 0 {
            let sz = heap_sizes[i];
            let capped_sz = if sz <= i64::MAX as u64 { sz } else { i64::MAX as u64 };
            card = if card <= (i64::MAX as u64) - capped_sz {
                card + capped_sz
            } else {
                i64::MAX as u64
            };
            last = i as i32;
        }
        i += 1;
    }
    let cap: u64 = (cap_mib as u64) * 1_048_576u64;
    if last < 0 || cap >= card {
        return HeapLimitResult {
            card_bytes: card as i64,
            applied: 0,
            _pad: [0; 7],
        };
    }
    let out_len = out_limits.len();
    let mut given: u64 = 0;
    let mut j: usize = 0;
    while j < out_len {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                j <= out_len,
                out_len == out_limits.len(),
                out_len >= n,
                n == heap_sizes.len(),
                n == heap_flags.len(),
                n <= MAX_MEMORY_HEAPS,
                given <= cap,
                cap < card,
                card <= i64::MAX as u64,
                last >= 0,
                (last as usize) < n,
            ]);
            verus_builtin::decreases(out_len - j);
        });
        out_limits[j] = VK_WHOLE_SIZE;
        if j < n && (heap_flags[j] & VK_MEMORY_HEAP_DEVICE_LOCAL_BIT) != 0 {
            let rem = cap - given;
            let share = if j as i32 == last {
                rem
            } else {
                let sz_clamped = if heap_sizes[j] <= card { heap_sizes[j] } else { card };
                let s = mul_div_mib_floor(cap, sz_clamped, card);
                if s > rem { rem } else { s }
            };
            out_limits[j] = share;
            given += share;
        }
        j += 1;
    }
    HeapLimitResult {
        card_bytes: card as i64,
        applied: 1,
        _pad: [0; 7],
    }
}

/// Index of the largest device-local heap, or `-1` if none exists (`VkBackend.LargestHeap`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        heap_sizes@.len() == heap_flags@.len(),
        heap_sizes@.len() <= MAX_MEMORY_HEAPS,
    ensures
        r >= -1 && r < heap_sizes@.len() as int,
        r >= 0 ==> (heap_flags@[r as int] & VK_MEMORY_HEAP_DEVICE_LOCAL_BIT) != 0,
))]
pub fn vk_largest_device_local_heap(heap_sizes: &[u64], heap_flags: &[u32]) -> i32 {
    let n = heap_sizes.len();
    let mut best: i32 = -1;
    let mut best_sz: u64 = 0;
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n == heap_sizes.len(),
                n == heap_flags.len(),
                n <= MAX_MEMORY_HEAPS,
                best >= -1 && best < i as int,
                best >= 0 ==> (heap_flags@[best as int] & VK_MEMORY_HEAP_DEVICE_LOCAL_BIT) != 0,
            ]);
            verus_builtin::decreases(n - i);
        });
        if (heap_flags[i] & VK_MEMORY_HEAP_DEVICE_LOCAL_BIT) != 0 && heap_sizes[i] > best_sz {
            best_sz = heap_sizes[i];
            best = i as i32;
        }
        i += 1;
    }
    best
}

/// Normalize an allocation label for VRAM owner grouping (`VkBackend.Owners`):
/// labels starting with `"tex "` collapse to `"tex"`; all other labels drop ASCII digits.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(written =>
    ensures
        written <= old(out)@.len(),
        written <= label@.len(),
))]
pub fn vk_normalize_owner_label(label: &[u8], out: &mut [u8]) -> usize {
    if label.len() >= 4
        && label[0] == b't'
        && label[1] == b'e'
        && label[2] == b'x'
        && label[3] == b' '
    {
        if out.len() < 3 {
            return 0;
        }
        out[0] = b't';
        out[1] = b'e';
        out[2] = b'x';
        return 3;
    }
    let n = label.len();
    let cap = out.len();
    let mut i: usize = 0;
    let mut w: usize = 0;
    while i < n && w < cap {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                w <= i,
                w <= cap,
                n == label.len(),
                cap == out.len(),
            ]);
            verus_builtin::decreases(n - i);
        });
        let b = label[i];
        if !(b >= b'0' && b <= b'9') {
            out[w] = b;
            w += 1;
        }
        i += 1;
    }
    w
}

/// Validate a standard Vulkan `VkPipelineCacheHeaderVersionOne` blob header (32 bytes):
/// checks header length >= 32, header version == 1, vendor ID, device ID, and 16-byte UUID.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        data@.len() < CACHE_HEADER_MIN_BYTES ==> !r,
))]
pub fn vk_pipeline_cache_header_valid(
    data: &[u8],
    expected_vendor: u32,
    expected_device: u32,
    expected_uuid: &[u8; 16],
) -> bool {
    if data.len() < CACHE_HEADER_MIN_BYTES {
        return false;
    }
    let hdr_size = (data[0] as u32)
        | ((data[1] as u32) << 8)
        | ((data[2] as u32) << 16)
        | ((data[3] as u32) << 24);
    let hdr_ver = (data[4] as u32)
        | ((data[5] as u32) << 8)
        | ((data[6] as u32) << 16)
        | ((data[7] as u32) << 24);
    let vendor = (data[8] as u32)
        | ((data[9] as u32) << 8)
        | ((data[10] as u32) << 16)
        | ((data[11] as u32) << 24);
    let device = (data[12] as u32)
        | ((data[13] as u32) << 8)
        | ((data[14] as u32) << 16)
        | ((data[15] as u32) << 24);
    if hdr_size < CACHE_HEADER_MIN_BYTES as u32
        || hdr_ver != CACHE_HEADER_VERSION_ONE
        || vendor != expected_vendor
        || device != expected_device
    {
        return false;
    }
    let mut i: usize = 0;
    while i < 16 {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= 16,
                data.len() >= CACHE_HEADER_MIN_BYTES,
            ]);
            verus_builtin::decreases(16 - i);
        });
        if data[16 + i] != expected_uuid[i] {
            return false;
        }
        i += 1;
    }
    true
}

/// Pre-query dirty/busy gate for `VkBackend.SavePipelineCache`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == CACHE_SAVE_SKIP || r == CACHE_SAVE_PROCEED,
        (!dirty || !has_cache || (!wait && writer_alive)) <==> r == CACHE_SAVE_SKIP,
))]
pub const fn vk_pipeline_cache_can_start_save(
    dirty: bool,
    has_cache: bool,
    wait: bool,
    writer_alive: bool,
) -> u8 {
    if !dirty || !has_cache || (!wait && writer_alive) {
        CACHE_SAVE_SKIP
    } else {
        CACHE_SAVE_PROCEED
    }
}

/// Size-threshold gate for `vkGetPipelineCacheData` byte count (`0 < n <= i32::MAX`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (data_size > 0 && data_size <= i32::MAX as usize),
))]
pub const fn vk_pipeline_cache_size_valid(data_size: usize) -> bool {
    data_size > 0 && data_size <= i32::MAX as usize
}

// ===========================================================================
// 4. Timing, Tally, Stall & DepthRange (`VkBackend.{Timing,Tally,Stall,DepthRange}`)
// ===========================================================================

/// Safe non-underflowing GPU timestamp tick delta (`end >= begin ? end - begin : 0`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        end >= begin ==> r == end - begin,
        end < begin ==> r == 0,
))]
pub const fn vk_timestamp_delta_ticks(begin: u64, end: u64) -> u64 {
    if end >= begin { end - begin } else { 0 }
}

/// Convert timestamp pair to nanoseconds (`0.0` when `end < begin` or `tick_ns <= 0`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn vk_timestamp_delta_ns(begin: u64, end: u64, tick_ns: f64) -> f64 {
    if end < begin || !tick_ns.is_finite() || tick_ns <= 0.0 {
        0.0
    } else {
        (end - begin) as f64 * tick_ns
    }
}

/// Convert timestamp pair to milliseconds (`0.0` when `end < begin` or `tick_ns <= 0`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn vk_timestamp_delta_ms(begin: u64, end: u64, tick_ns: f64) -> f64 {
    vk_timestamp_delta_ns(begin, end, tick_ns) / 1_000_000.0
}

/// Convert Stopwatch ticks to milliseconds safely (`0.0` when `freq <= 0`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn vk_ticks_to_ms(ticks: i64, freq: i64) -> f64 {
    if freq <= 0 {
        0.0
    } else {
        (ticks as f64) * 1000.0 / (freq as f64)
    }
}

/// Begin one pass timestamp label (`VkBackend.BeginPassTimestamp`).
/// Proves emitted query indices always lie in `[0, MAX_TIMING_SLOTS * PASS_QUERIES_PER_SLOT)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        0 <= pass_slot && pass_slot < MAX_TIMING_SLOTS,
        0 <= old(st).pair_count && old(st).pair_count <= MAX_PASS_PAIRS,
        old(st).depth >= 0,
    ensures
        final(st).depth >= old(st).depth,
        final(st).pair_count == old(st).pair_count,
        r.emit == 0 || r.emit == 1,
        r.emit == 1 ==> (
            old(st).depth == 0
                && pass_timing
                && old(st).pair_count < MAX_PASS_PAIRS
                && final(st).active == 1
                && (r.query_index as int) == (pass_slot as int) * (PASS_QUERIES_PER_SLOT as int) + (old(st).pair_count as int) * 2
                && (r.query_index as int) + 1 < (MAX_TIMING_SLOTS as int) * (PASS_QUERIES_PER_SLOT as int)
        ),
        r.emit == 0 ==> final(st).active == old(st).active,
))]
pub fn vk_pass_ts_begin(pass_slot: i32, pass_timing: bool, st: &mut PassTsState) -> PassTsAction {
    let mut act = PassTsAction {
        query_index: 0,
        emit: 0,
        _pad: [0; 3],
    };
    if st.depth == 0 && pass_timing && st.pair_count < MAX_PASS_PAIRS {
        act.query_index = (pass_slot * PASS_QUERIES_PER_SLOT + st.pair_count * 2) as u32;
        act.emit = 1;
        st.active = 1;
    }
    if st.depth < i32::MAX {
        st.depth += 1;
    }
    act
}

/// End one pass timestamp label (`VkBackend.EndPassTimestamp`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        0 <= pass_slot && pass_slot < MAX_TIMING_SLOTS,
        0 <= old(st).pair_count && old(st).pair_count <= MAX_PASS_PAIRS,
        old(st).active != 0 ==> old(st).pair_count < MAX_PASS_PAIRS,
        old(st).depth >= 0,
    ensures
        final(st).depth >= 0,
        final(st).pair_count <= MAX_PASS_PAIRS,
        r.emit == 0 || r.emit == 1,
        old(st).depth == 0 ==> (
            r.emit == 0
                && final(st).depth == 0
                && final(st).pair_count == old(st).pair_count
                && final(st).active == old(st).active
        ),
        r.emit == 1 ==> (
            old(st).depth == 1
                && old(st).active != 0
                && final(st).active == 0
                && final(st).depth == 0
                && final(st).pair_count == old(st).pair_count + 1
                && (r.query_index as int) == (pass_slot as int) * (PASS_QUERIES_PER_SLOT as int) + (old(st).pair_count as int) * 2 + 1
                && (r.query_index as int) < (MAX_TIMING_SLOTS as int) * (PASS_QUERIES_PER_SLOT as int)
        ),
))]
pub fn vk_pass_ts_end(pass_slot: i32, st: &mut PassTsState) -> PassTsAction {
    let mut act = PassTsAction {
        query_index: 0,
        emit: 0,
        _pad: [0; 3],
    };
    if st.depth == 0 {
        return act;
    }
    st.depth -= 1;
    if st.depth == 0 && st.active != 0 {
        act.query_index = (pass_slot * PASS_QUERIES_PER_SLOT + st.pair_count * 2 + 1) as u32;
        act.emit = 1;
        st.pair_count += 1;
        st.active = 0;
    }
    act
}

/// Close any unclosed pass timestamp label at command-buffer end
/// (`VkBackend.ClosePendingPassTimestamps`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        0 <= pass_slot && pass_slot < MAX_TIMING_SLOTS,
        0 <= old(st).pair_count && old(st).pair_count <= MAX_PASS_PAIRS,
        old(st).active != 0 ==> old(st).pair_count < MAX_PASS_PAIRS,
    ensures
        final(st).depth == 0,
        final(st).active == 0,
        final(st).pair_count <= MAX_PASS_PAIRS,
        (old(st).active != 0) <==> r.emit == 1,
))]
pub fn vk_pass_ts_close_pending(pass_slot: i32, st: &mut PassTsState) -> PassTsAction {
    let mut act = PassTsAction {
        query_index: 0,
        emit: 0,
        _pad: [0; 3],
    };
    if st.active != 0 {
        act.query_index = (pass_slot * PASS_QUERIES_PER_SLOT + st.pair_count * 2 + 1) as u32;
        act.emit = 1;
        st.pair_count += 1;
        st.active = 0;
    }
    st.depth = 0;
    act
}

/// Trim trailing NUL bytes and compute FNV-1a 64-bit hash (`VkBackend.InternPassLabel`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn vk_fnv1a_64_trim_nul(bytes: &[u8]) -> Fnv64TrimResult {
    let mut len = bytes.len();
    while len > 0 && bytes[len - 1] == 0 {
        len -= 1;
    }
    let mut h: u64 = 14_695_981_039_346_656_037u64;
    let mut i = 0usize;
    while i < len {
        h ^= bytes[i] as u64;
        h = h.wrapping_mul(1_099_511_628_211u64);
        i += 1;
    }
    Fnv64TrimResult {
        hash: h,
        trimmed_len: len,
    }
}

/// Update period per-frame peak upload bytes and peak translation ticks (`VkBackend.FrameTimed`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    ensures
        final(st).peak_bytes >= old(st).peak_bytes,
        final(st).peak_ticks >= old(st).peak_ticks,
        final(st).frame_ticks_mark == translate_ticks,
))]
pub fn vk_update_frame_peaks(
    inline_bytes: i64,
    staged_bytes: i64,
    translate_ticks: i64,
    st: &mut FramePeakState,
) {
    let bytes = if inline_bytes >= 0 && staged_bytes >= 0 {
        if inline_bytes <= i64::MAX - staged_bytes {
            inline_bytes + staged_bytes
        } else {
            i64::MAX
        }
    } else if inline_bytes < 0 && staged_bytes < 0 {
        if inline_bytes >= i64::MIN - staged_bytes {
            inline_bytes + staged_bytes
        } else {
            i64::MIN
        }
    } else {
        inline_bytes + staged_bytes
    };
    let delta_bytes = if bytes >= st.frame_bytes_mark {
        if st.frame_bytes_mark >= 0 || bytes <= i64::MAX + st.frame_bytes_mark {
            bytes - st.frame_bytes_mark
        } else {
            i64::MAX
        }
    } else {
        0
    };
    if delta_bytes > st.peak_bytes {
        st.peak_bytes = delta_bytes;
    }
    let delta_ticks = if translate_ticks >= st.frame_ticks_mark {
        if st.frame_ticks_mark >= 0 || translate_ticks <= i64::MAX + st.frame_ticks_mark {
            translate_ticks - st.frame_ticks_mark
        } else {
            i64::MAX
        }
    } else {
        0
    };
    if delta_ticks > st.peak_ticks {
        st.peak_ticks = delta_ticks;
    }
    st.frame_bytes_mark = bytes;
    st.frame_ticks_mark = translate_ticks;
}

/// Check if `haystack` starts with `prefix`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (haystack@.len() >= prefix@.len()
            && forall|k: int| 0 <= k < prefix@.len() ==> haystack@[k] == prefix@[k]),
))]
fn starts_with_bytes(haystack: &[u8], prefix: &[u8]) -> bool {
    let pn = prefix.len();
    if haystack.len() < pn {
        return false;
    }
    let mut i: usize = 0;
    while i < pn {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= pn,
                pn == prefix.len(),
                haystack.len() >= pn,
                forall|k: int| 0 <= k < i as int ==> haystack@[k] == prefix@[k],
            ]);
            verus_builtin::decreases(pn - i);
        });
        if haystack[i] != prefix[i] {
            return false;
        }
        i += 1;
    }
    true
}

/// Classify a pipeline label into one of the four `PipeFeatures` buckets (`0..4`), or `-1`
/// (`VkBackend.FeatureOf`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r >= -1 && r < TALLY_FEATURE_COUNT,
))]
pub fn vk_tally_feature_of(what: &[u8]) -> i32 {
    if starts_with_bytes(what, b"vk grass ") {
        0
    } else if starts_with_bytes(what, b"vk particles ") {
        1
    } else if starts_with_bytes(what, b"vk probe ") {
        2
    } else if starts_with_bytes(what, b"vk CX window ") {
        3
    } else {
        -1
    }
}

/// Loading-hold state transition (`VkBackend.UnderHold` setter).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == HOLD_TRANS_NONE || r == HOLD_TRANS_LIFT || r == HOLD_TRANS_ENTER || r == HOLD_TRANS_ENTER_AND_CLOSE,
        (was_under_hold == new_under_hold) <==> r == HOLD_TRANS_NONE,
        (was_under_hold && !new_under_hold) <==> r == HOLD_TRANS_LIFT,
        (!was_under_hold && new_under_hold && !has_lifted_at) <==> r == HOLD_TRANS_ENTER,
        (!was_under_hold && new_under_hold && has_lifted_at) <==> r == HOLD_TRANS_ENTER_AND_CLOSE,
))]
pub const fn vk_tally_hold_transition(
    was_under_hold: bool,
    new_under_hold: bool,
    has_lifted_at: bool,
) -> u8 {
    if was_under_hold && !new_under_hold {
        HOLD_TRANS_LIFT
    } else if !was_under_hold && new_under_hold {
        if has_lifted_at {
            HOLD_TRANS_ENTER_AND_CLOSE
        } else {
            HOLD_TRANS_ENTER
        }
    } else {
        HOLD_TRANS_NONE
    }
}

/// Decide counter increments & label captures for one compiled pipeline (`VkBackend.Tallied`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        under_hold ==> (r.inc_held == 1 && r.inc_frame == 0 && r.inc_material == 0 && r.inc_after_lift == 0 && r.inc_others_after_lift == 0),
        !under_hold ==> (r.inc_held == 0 && r.inc_frame == 1 && r.inc_feat_held == 0),
        r.push_missed == 1 ==> (missed_count < TALLY_MISSED_NAMED && r.inc_after_lift == 1),
        r.push_others == 1 ==> (others_count < TALLY_MISSED_NAMED && r.inc_others_after_lift == 1),
))]
pub const fn vk_tally_record_pipeline(
    under_hold: bool,
    in_window: bool,
    material: bool,
    feat: i32,
    missed_count: i32,
    others_count: i32,
) -> TallyRecordPlan {
    let has_feat = feat >= 0 && feat < TALLY_FEATURE_COUNT;
    if under_hold {
        return TallyRecordPlan {
            inc_held: 1,
            inc_feat_held: if has_feat { 1 } else { 0 },
            inc_feat_frame: 0,
            inc_frame: 0,
            inc_material: 0,
            inc_after_lift: 0,
            push_missed: 0,
            inc_others_after_lift: 0,
            push_others: 0,
            _pad: [0; 3],
        };
    }
    let inc_feat_frame = if has_feat && in_window { 1u8 } else { 0u8 };
    if !material {
        return TallyRecordPlan {
            inc_held: 0,
            inc_feat_held: 0,
            inc_feat_frame,
            inc_frame: 1,
            inc_material: 0,
            inc_after_lift: 0,
            push_missed: 0,
            inc_others_after_lift: if in_window { 1 } else { 0 },
            push_others: if in_window && others_count < TALLY_MISSED_NAMED {
                1
            } else {
                0
            },
            _pad: [0; 3],
        };
    }
    TallyRecordPlan {
        inc_held: 0,
        inc_feat_held: 0,
        inc_feat_frame,
        inc_frame: 1,
        inc_material: 1,
        inc_after_lift: if in_window { 1 } else { 0 },
        push_missed: if in_window && missed_count < TALLY_MISSED_NAMED {
            1
        } else {
            0
        },
        inc_others_after_lift: 0,
        push_others: 0,
        _pad: [0; 3],
    }
}

/// Classify what holds a graphics-queue submit back (`VkBackend.StallVerdict`):
/// strict priority Transfer > Async > Acquire > GPU.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == STALL_VERDICT_TRANSFER
            || r == STALL_VERDICT_ASYNC
            || r == STALL_VERDICT_ACQUIRE
            || r == STALL_VERDICT_GPU,
        (transfer_wait > transfer_done) <==> r == STALL_VERDICT_TRANSFER,
        (transfer_wait <= transfer_done && async_wait > async_done) <==> r == STALL_VERDICT_ASYNC,
        (transfer_wait <= transfer_done && async_wait <= async_done && acquire) <==> r == STALL_VERDICT_ACQUIRE,
        (transfer_wait <= transfer_done && async_wait <= async_done && !acquire) <==> r == STALL_VERDICT_GPU,
))]
pub const fn vk_stall_verdict(
    transfer_wait: i64,
    async_wait: i64,
    acquire: bool,
    async_done: i64,
    transfer_done: i64,
) -> u8 {
    if transfer_wait > transfer_done {
        STALL_VERDICT_TRANSFER
    } else if async_wait > async_done {
        STALL_VERDICT_ASYNC
    } else if acquire {
        STALL_VERDICT_ACQUIRE
    } else {
        STALL_VERDICT_GPU
    }
}

/// Whether a recorded `SubmitNote` is still unfinished given graphics timeline value `done`
/// (`VkBackend.SayStall`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        value != 0 ==> (r <==> value > done),
        value == 0 ==> (r <==> after >= done),
))]
pub const fn vk_stall_note_pending(value: i64, after: i64, done: i64) -> bool {
    if value != 0 {
        value > done
    } else {
        after >= done
    }
}

/// Earliest ring sequence index to scan in a stall ring of capacity `ring_cap`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        ring_cap > 0,
    ensures
        r >= 0,
        count > ring_cap ==> r == count - ring_cap,
        count <= ring_cap ==> r == 0,
))]
pub const fn vk_stall_ring_start(count: i64, ring_cap: i64) -> i64 {
    if count > ring_cap {
        count - ring_cap
    } else {
        0
    }
}

/// Validate and clamp a Vulkan viewport depth range to `[0.0, 1.0]` (`VkBackend.DepthRange`).
/// Both GL (`0..1`) and reversed-Z (`min >= max` or `min == max`) ranges within `[0.0, 1.0]`
/// pass through unchanged with `valid = 1`; NaN or out-of-range values clamp into `[0.0, 1.0]`
/// with `valid = 0`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn vk_depth_range_clamp(min_d: f32, max_d: f32) -> DepthRangeF32 {
    let min_ok = min_d.is_finite() && (0.0..=1.0).contains(&min_d);
    let max_ok = max_d.is_finite() && (0.0..=1.0).contains(&max_d);
    let cmin = if min_d.is_finite() { min_d.clamp(0.0, 1.0) } else { 0.0 };
    let cmax = if max_d.is_finite() { max_d.clamp(0.0, 1.0) } else { 1.0 };
    DepthRangeF32 {
        min: cmin,
        max: cmax,
        valid: if min_ok && max_ok { 1 } else { 0 },
        _pad: [0; 3],
    }
}

// ===========================================================================
// 5. Transfer, Copy & Readback (`VkBackend.{Transfer,Copy,Readback}`)
// ===========================================================================

/// True when the async transfer staging lane can accept `want_bytes` without blocking
/// (`VkBackend.HasAsyncStagingRoom`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        !has_transfer ==> !r,
        (has_transfer && in_flight_count == 0 && open_block_count == 0) ==> r,
        (has_transfer && (in_flight_count > 0 || open_block_count > 0) && want_bytes >= 0) ==> (
            r <==> ((in_flight_bytes as int) + (open_bytes as int) + (want_bytes as int) <= (ASYNC_STAGING_SOFT_CAP as int))
        ),
))]
pub const fn vk_has_async_staging_room(
    has_transfer: bool,
    in_flight_count: usize,
    open_block_count: usize,
    in_flight_bytes: u64,
    open_bytes: u64,
    want_bytes: i64,
) -> bool {
    if !has_transfer {
        return false;
    }
    if in_flight_count == 0 && open_block_count == 0 {
        return true;
    }
    let want = if want_bytes > 0 { want_bytes as u64 } else { 0 };
    if in_flight_bytes > ASYNC_STAGING_SOFT_CAP {
        return false;
    }
    let rem1 = ASYNC_STAGING_SOFT_CAP - in_flight_bytes;
    if open_bytes > rem1 {
        return false;
    }
    let rem2 = rem1 - open_bytes;
    want <= rem2
}

/// Advance a staging-block bump cursor by `len` bytes aligned up to `UPLOAD_ALIGN` (16 bytes)
/// (`VkBackend.StageAsync` / `VkBackend.Stage`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        ((at as int) + (len as int) + 15 <= u64::MAX as int) ==> (
            r >= at + len
                && (r % UPLOAD_ALIGN) == 0
                && r < at + len + UPLOAD_ALIGN
        ),
))]
pub const fn vk_align_upload_cursor(at: u64, len: u64) -> u64 {
    if at > u64::MAX - len {
        return u64::MAX;
    }
    let end = at + len;
    let mask = UPLOAD_ALIGN - 1;
    if end > u64::MAX - mask {
        u64::MAX
    } else {
        ((end + mask) / UPLOAD_ALIGN) * UPLOAD_ALIGN
    }
}

/// True when a buffer update qualifies for inline `vkCmdUpdateBuffer` (`0 < bytes <= 65536`,
/// 4-byte aligned size & offset).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (bytes > 0 && bytes <= MAX_INLINE_UPDATE && offset >= 0 && ((bytes | offset) & 3) == 0),
))]
pub const fn vk_use_inline_buffer_update(offset: i64, bytes: i64) -> bool {
    bytes > 0 && bytes <= MAX_INLINE_UPDATE && offset >= 0 && ((bytes | offset) & 3) == 0
}

/// True when an image may enter the async streaming transfer queue (`VkBackend.UploadAsync`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (!has_group && (image_use & IMAGE_USE_ASYNC) == 0 && !spec_is_depth_fmt(fmt) && layout == VK_IMAGE_LAYOUT_UNDEFINED),
))]
pub const fn vk_async_upload_image_eligible(
    has_group: bool,
    image_use: u16,
    fmt: u8,
    layout: u32,
) -> bool {
    !has_group
        && (image_use & IMAGE_USE_ASYNC) == 0
        && !fmt_is_depth(fmt)
        && layout == VK_IMAGE_LAYOUT_UNDEFINED
}

/// True when a pending sync upload is eligible to ship on the dedicated transfer queue
/// (`VkBackend.FirstFill`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        is_mips ==> !r,
        (!is_mips && is_buffer) ==> (r <==> (buf_found && buf_epoch < 0 && buf_memory != MEMORY_KIND_READBACK)),
        (!is_mips && !is_buffer) ==> (r <==> (
            !img_mipped && img_found && img_layout == VK_IMAGE_LAYOUT_UNDEFINED
                && (img_use & IMAGE_USE_ASYNC) == 0 && !spec_is_depth_fmt(img_fmt)
        )),
))]
pub const fn vk_first_fill_eligible(
    is_mips: bool,
    is_buffer: bool,
    buf_found: bool,
    buf_epoch: i64,
    buf_memory: u8,
    img_mipped: bool,
    img_found: bool,
    img_layout: u32,
    img_use: u16,
    img_fmt: u8,
) -> bool {
    if is_mips {
        return false;
    }
    if is_buffer {
        return buf_found && buf_epoch < 0 && buf_memory != MEMORY_KIND_READBACK;
    }
    !img_mipped
        && img_found
        && img_layout == VK_IMAGE_LAYOUT_UNDEFINED
        && (img_use & IMAGE_USE_ASYNC) == 0
        && !fmt_is_depth(img_fmt)
}

/// True when a spare staging block has sat idle for at least `STAGING_IDLE_SUBMITS` submits
/// (`VkBackend.TrimAsyncStaging`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        (submits >= spare_at && (submits as int) - (spare_at as int) >= STAGING_IDLE_SUBMITS as int) <==> r,
))]
pub const fn vk_staging_spare_idle(submits: i64, spare_at: i64) -> bool {
    if submits < spare_at {
        false
    } else if spare_at >= 0 || submits <= i64::MAX + spare_at {
        submits - spare_at >= STAGING_IDLE_SUBMITS
    } else {
        true
    }
}

/// Underflow-safe subtraction when retiring an async transfer batch's staging bytes
/// (`VkBackend.PollAsyncTransfers`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        in_flight >= block_bytes ==> r == in_flight - block_bytes,
        in_flight < block_bytes ==> r == 0,
))]
pub const fn vk_async_inflight_bytes_sub(in_flight: u64, block_bytes: u64) -> u64 {
    if in_flight >= block_bytes {
        in_flight - block_bytes
    } else {
        0
    }
}

/// Stage/access scope for queue-family transfer->graphics ownership handover
/// (`VkBackend.Handover`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        !acquire ==> (r.src_stage == VK_PIPELINE_STAGE_2_ALL_TRANSFER
            && r.src_access == VK_ACCESS_2_TRANSFER_WRITE
            && r.dst_stage == 0 && r.dst_access == 0),
        (acquire && settled_layout == VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL) ==> (
            r.src_stage == 0 && r.src_access == 0
                && r.dst_stage == (shader_stages | mesh_stages)
                && r.dst_access == VK_ACCESS_2_SHADER_SAMPLED_READ
        ),
        (acquire && settled_layout != VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL) ==> (
            r.src_stage == 0 && r.src_access == 0
                && r.dst_stage == VK_PIPELINE_STAGE_2_ALL_TRANSFER
                && r.dst_access == VK_ACCESS_2_TRANSFER_WRITE
        ),
))]
pub const fn vk_handover_barrier_scope(
    acquire: bool,
    settled_layout: u32,
    shader_stages: u64,
    mesh_stages: u64,
) -> HandoverScope {
    if !acquire {
        HandoverScope {
            src_stage: VK_PIPELINE_STAGE_2_ALL_TRANSFER,
            src_access: VK_ACCESS_2_TRANSFER_WRITE,
            dst_stage: 0,
            dst_access: 0,
        }
    } else if settled_layout == VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL {
        HandoverScope {
            src_stage: 0,
            src_access: 0,
            dst_stage: shader_stages | mesh_stages,
            dst_access: VK_ACCESS_2_SHADER_SAMPLED_READ,
        }
    } else {
        HandoverScope {
            src_stage: 0,
            src_access: 0,
            dst_stage: VK_PIPELINE_STAGE_2_ALL_TRANSFER,
            dst_access: VK_ACCESS_2_TRANSFER_WRITE,
        }
    }
}

/// Classify texel-for-texel format size compatibility (`VkBackend.CopySizeMismatch`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == COPY_SIZE_OK || r == COPY_SIZE_BLOCK_VS_TEXEL || r == COPY_SIZE_DIFF_BLOCKS || r == COPY_SIZE_DIFF_TEXELS,
))]
pub const fn vk_copy_size_mismatch(src_fmt: u8, dst_fmt: u8) -> u8 {
    if fmt_texel_or_block_bytes(src_fmt) == fmt_texel_or_block_bytes(dst_fmt) {
        COPY_SIZE_OK
    } else if fmt_is_compressed(src_fmt) != fmt_is_compressed(dst_fmt) {
        COPY_SIZE_BLOCK_VS_TEXEL
    } else if fmt_is_compressed(src_fmt) {
        COPY_SIZE_DIFF_BLOCKS
    } else {
        COPY_SIZE_DIFF_TEXELS
    }
}

/// Convert copy extent from source texel space to destination texel space for block-compressed <->
/// uncompressed size-compatible copies (`VkBackend.CopyImg`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        (spec_is_compressed_fmt(src_fmt) == spec_is_compressed_fmt(dst_fmt)) ==> (r.w == w && r.h == h),
))]
pub const fn vk_copy_dst_extent(src_fmt: u8, dst_fmt: u8, w: i32, h: i32) -> CopyDstExtent {
    let sc = fmt_is_compressed(src_fmt);
    let dc = fmt_is_compressed(dst_fmt);
    let dw = if sc == dc {
        w
    } else if dc {
        if w > i32::MAX / 4 {
            i32::MAX
        } else if w < i32::MIN / 4 {
            i32::MIN
        } else {
            w * 4
        }
    } else {
        w / 4
    };
    let dh = if sc == dc {
        h
    } else if dc {
        if h > i32::MAX / 4 {
            i32::MAX
        } else if h < i32::MIN / 4 {
            i32::MIN
        } else {
            h * 4
        }
    } else {
        h / 4
    };
    CopyDstExtent { w: dw, h: dh }
}

/// Validate a 2D/3D/array/cube image subresource copy block against the image dimensions
/// (`VkBackend.Inside`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        img_w >= 0 && img_h >= 0 && img_d >= 0,
        layers >= 0 && layers <= i32::MAX / 6,
    ensures
        r.code == REGION_OK
            || r.code == REGION_BAD_MIP
            || r.code == REGION_BAD_SLICE
            || r.code == REGION_BAD_LAYER
            || r.code == REGION_BAD_XY,
        r.code == REGION_OK ==> (
            mip >= 0 && mip < mips
                && spec_inside_i32(x as int, w as int, r.lw as int)
                && spec_inside_i32(y as int, h as int, r.lh as int)
                && (kind == IMAGE_KIND_TEX3D ==> spec_inside_i32(z as int, d as int, r.ld as int))
                && (kind != IMAGE_KIND_TEX3D ==> (z >= 0 && z < r.eff_layers && d == 1))
        ),
))]
pub const fn vk_image_region_inside(
    kind: u8,
    img_w: i32,
    img_h: i32,
    img_d: i32,
    mips: i32,
    layers: i32,
    mip: i32,
    x: i32,
    y: i32,
    z: i32,
    w: i32,
    h: i32,
    d: i32,
) -> ImageRegionCheck {
    if mip < 0 || mip >= mips {
        return ImageRegionCheck {
            lw: 0,
            lh: 0,
            ld: 0,
            eff_layers: 0,
            code: REGION_BAD_MIP,
            _pad: [0; 3],
        };
    }
    let eff_layers = image_effective_layers(kind, layers);
    let lw = mip_dim(img_w, mip);
    let lh = mip_dim(img_h, mip);
    let ld = if kind == IMAGE_KIND_TEX3D {
        mip_dim(img_d, mip)
    } else {
        1
    };
    if kind == IMAGE_KIND_TEX3D {
        if !bounds_inside_i32(z, d, ld) {
            return ImageRegionCheck {
                lw,
                lh,
                ld,
                eff_layers,
                code: REGION_BAD_SLICE,
                _pad: [0; 3],
            };
        }
    } else if z < 0 || z >= eff_layers || d != 1 {
        return ImageRegionCheck {
            lw,
            lh,
            ld,
            eff_layers,
            code: REGION_BAD_LAYER,
            _pad: [0; 3],
        };
    }
    if !bounds_inside_i32(x, w, lw) || !bounds_inside_i32(y, h, lh) {
        return ImageRegionCheck {
            lw,
            lh,
            ld,
            eff_layers,
            code: REGION_BAD_XY,
            _pad: [0; 3],
        };
    }
    ImageRegionCheck {
        lw,
        lh,
        ld,
        eff_layers,
        code: REGION_OK,
        _pad: [0; 3],
    }
}

/// True when the destination region covers every texel of `mip` (and every slice for 3D)
/// (`VkBackend.CoversWholeMip`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        img_w >= 0 && img_h >= 0 && img_d >= 0 && mip >= 0,
    ensures
        r ==> (x == 0 && y == 0),
))]
pub const fn vk_covers_whole_mip(
    kind: u8,
    img_w: i32,
    img_h: i32,
    img_d: i32,
    mip: i32,
    x: i32,
    y: i32,
    z: i32,
    w: i32,
    h: i32,
    d: i32,
) -> bool {
    let lw = mip_dim(img_w, mip);
    let lh = mip_dim(img_h, mip);
    let ld = if kind == IMAGE_KIND_TEX3D {
        mip_dim(img_d, mip)
    } else {
        1
    };
    x == 0
        && y == 0
        && w == lw
        && h == lh
        && (kind != IMAGE_KIND_TEX3D || (z == 0 && d == ld))
}

/// True when an aliased destination image requires full-mip initialization before a partial write
/// (`VkBackend.NeedsFullAliasInit`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (has_group && (group_owner != member_id || layout == VK_IMAGE_LAYOUT_UNDEFINED)),
))]
pub const fn vk_needs_full_alias_init(
    has_group: bool,
    group_owner: u32,
    member_id: u32,
    layout: u32,
) -> bool {
    has_group && (group_owner != member_id || layout == VK_IMAGE_LAYOUT_UNDEFINED)
}

/// True when a blit should use linear filtering (depth blits always force nearest)
/// (`VkBackend.BlitImg`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (requested_linear && !spec_is_depth_fmt(src_fmt)),
))]
pub const fn vk_blit_filter_is_linear(requested_linear: bool, src_fmt: u8) -> bool {
    requested_linear && !fmt_is_depth(src_fmt)
}

/// Validate depth-array layer range for `Op.ClearDepthLayers` (`VkBackend.ClearDepthLayersImg`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (layer_count > 0 && spec_inside_i32(first_layer as int, layer_count as int, total_layers as int)),
))]
pub const fn vk_clear_depth_layers_valid(
    first_layer: i32,
    layer_count: i32,
    total_layers: i32,
) -> bool {
    layer_count > 0 && bounds_inside_i32(first_layer, layer_count, total_layers)
}

/// Validate host readback slice bounds (`VkBackend.ReadMapped`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (memory_kind == MEMORY_KIND_READBACK && spec_inside_i64(offset as int, dst_len as int, buf_bytes as int)),
))]
pub const fn vk_read_mapped_valid(
    memory_kind: u8,
    offset: i64,
    dst_len: i64,
    buf_bytes: i64,
) -> bool {
    memory_kind == MEMORY_KIND_READBACK && bounds_inside_i64(offset, dst_len, buf_bytes)
}

/// Validate word-aligned buffer-to-buffer copy ranges (`VkBackend.CopyBuf`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r ==> (bytes > 0
            && spec_inside_i64(src_offset as int, bytes as int, src_bytes as int)
            && spec_inside_i64(dst_offset as int, bytes as int, dst_bytes as int)),
))]
pub const fn vk_copy_buf_range_valid(
    src_offset: i64,
    dst_offset: i64,
    bytes: i64,
    src_bytes: i64,
    dst_bytes: i64,
) -> bool {
    bytes > 0
        && bounds_in_words_i64(src_offset, bytes, src_bytes)
        && bounds_in_words_i64(dst_offset, bytes, dst_bytes)
}

/// Compute timeline stamp for a list's `WhenDone` callbacks (`VkBackend.CarryWhenDone`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        (ran && !on_async_lane) ==> r == submits,
        !(ran && !on_async_lane) ==> r == -1,
))]
pub const fn vk_when_done_stamp(ran: bool, on_async_lane: bool, submits: i64) -> i64 {
    if ran && !on_async_lane { submits } else { -1 }
}

/// Decide whether a queued `WhenDone` callback stays queued, fires as ran, or fires as never-ran
/// (`VkBackend.RunWhenDone`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == WHEN_DONE_KEEP || r == WHEN_DONE_FIRE_RAN || r == WHEN_DONE_FIRE_NEVER_RAN,
        (at < 0) <==> r == WHEN_DONE_FIRE_NEVER_RAN,
        (at >= 0 && at <= completed) <==> r == WHEN_DONE_FIRE_RAN,
        (at >= 0 && at > completed) <==> r == WHEN_DONE_KEEP,
))]
pub const fn vk_when_done_decision(at: i64, completed: i64) -> u8 {
    if at < 0 {
        WHEN_DONE_FIRE_NEVER_RAN
    } else if at <= completed {
        WHEN_DONE_FIRE_RAN
    } else {
        WHEN_DONE_KEEP
    }
}

// ===========================================================================
// 6. Upscale (FSR 3.1) & DoF (`VkBackend.Upscale`, `VkBackend.Dof`)
// ===========================================================================

/// True when `PrewarmFsr` should kick off background context creation (`VkBackend.PrewarmFsr`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (max_w > 0 && max_h > 0 && disp_w > 0 && disp_h > 0 && !has_ctx && !has_refusal && !has_warm_thread),
))]
pub const fn vk_fsr_prewarm_allowed(
    max_w: i32,
    max_h: i32,
    disp_w: i32,
    disp_h: i32,
    has_ctx: bool,
    has_refusal: bool,
    has_warm_thread: bool,
) -> bool {
    max_w > 0 && max_h > 0 && disp_w > 0 && disp_h > 0 && !has_ctx && !has_refusal && !has_warm_thread
}

/// Decide lifecycle state transition for an FSR or DoF context (`VkBackend.FsrReady` / `DofReady`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == FFX_READY_REFUSED || r == FFX_READY_KEEP || r == FFX_READY_NEED_CREATE || r == FFX_READY_NEED_REPLACE,
        has_refusal <==> r == FFX_READY_REFUSED,
        (!has_refusal && has_ctx && cur_a == want_a && cur_b == want_b && cur_c == want_c && cur_d == want_d) <==> r == FFX_READY_KEEP,
        (!has_refusal && !has_ctx) <==> r == FFX_READY_NEED_CREATE,
))]
pub const fn vk_ffx_ready_decision(
    has_refusal: bool,
    has_ctx: bool,
    cur_a: i32,
    cur_b: i32,
    cur_c: i32,
    cur_d: i32,
    want_a: i32,
    want_b: i32,
    want_c: i32,
    want_d: i32,
) -> u8 {
    if has_refusal {
        FFX_READY_REFUSED
    } else if has_ctx && cur_a == want_a && cur_b == want_b && cur_c == want_c && cur_d == want_d {
        FFX_READY_KEEP
    } else if has_ctx {
        FFX_READY_NEED_REPLACE
    } else {
        FFX_READY_NEED_CREATE
    }
}

/// True when a prewarmed FSR context matches the requested sizes (`VkBackend.FsrReady`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (!has_ctx && warm_max_w == want_max_w && warm_max_h == want_max_h
            && warm_disp_w == want_disp_w && warm_disp_h == want_disp_h),
))]
pub const fn vk_fsr_warm_matches(
    has_ctx: bool,
    warm_max_w: i32,
    warm_max_h: i32,
    warm_disp_w: i32,
    warm_disp_h: i32,
    want_max_w: i32,
    want_max_h: i32,
    want_disp_w: i32,
    want_disp_h: i32,
) -> bool {
    !has_ctx
        && warm_max_w == want_max_w
        && warm_max_h == want_max_h
        && warm_disp_w == want_disp_w
        && warm_disp_h == want_disp_h
}

/// Compute FFX constant/descriptor ring slot index (`dispatches % ring_len`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        dispatches >= 0,
        ring_len > 0,
    ensures
        0 <= r && r < ring_len,
))]
pub const fn vk_ffx_ring_slot(dispatches: i64, ring_len: i32) -> i32 {
    (dispatches % (ring_len as i64)) as i32
}

/// Validate FSR render-to-display resolution relation (`0 < render <= display`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> (render_w > 0 && render_h > 0 && disp_w > 0 && disp_h > 0
            && render_w <= disp_w && render_h <= disp_h),
))]
pub const fn vk_fsr_render_display_valid(
    render_w: i32,
    render_h: i32,
    disp_w: i32,
    disp_h: i32,
) -> bool {
    render_w > 0 && render_h > 0 && disp_w > 0 && disp_h > 0 && render_w <= disp_w && render_h <= disp_h
}

/// Classify FidelityFX DoF device capability refusal (`VkBackend.DofRefusalOf`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == DOF_OK || r == DOF_NO_SUBGROUP_OPS || r == DOF_NO_LINEAR_DEPTH,
        !waves <==> r == DOF_NO_SUBGROUP_OPS,
        (waves && !linear_depth) <==> r == DOF_NO_LINEAR_DEPTH,
        (waves && linear_depth) <==> r == DOF_OK,
))]
pub const fn vk_dof_refusal(waves: bool, linear_depth: bool) -> u8 {
    if !waves {
        DOF_NO_SUBGROUP_OPS
    } else if !linear_depth {
        DOF_NO_LINEAR_DEPTH
    } else {
        DOF_OK
    }
}

/// True when Vulkan 1.1 subgroup properties satisfy DoF compute requirements
/// (`VkBackend.DofDeviceRefusal`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <==> ((subgroup_ops & VK_SUBGROUP_WANT_OPS) == VK_SUBGROUP_WANT_OPS
            && (subgroup_stages & VK_SHADER_STAGE_COMPUTE_BIT) != 0),
))]
pub const fn vk_dof_subgroup_caps_ok(subgroup_ops: u32, subgroup_stages: u32) -> bool {
    (subgroup_ops & VK_SUBGROUP_WANT_OPS) == VK_SUBGROUP_WANT_OPS
        && (subgroup_stages & VK_SHADER_STAGE_COMPUTE_BIT) != 0
}

/// Clamp FSR dispatch parameters into safe finite ranges (`VkBackend.Upscale`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn vk_fsr_clamp_params(
    jitter_x: f32,
    jitter_y: f32,
    frame_ms: f32,
    fov_y: f32,
    sharpness: f32,
    reactive_scale: f32,
) -> FsrClampedParams {
    let clamp = |v: f32, lo: f32, hi: f32, def: f32| -> f32 {
        if v.is_finite() { v.clamp(lo, hi) } else { def }
    };
    FsrClampedParams {
        jitter_x: clamp(jitter_x, -0.5, 0.5, 0.0),
        jitter_y: clamp(jitter_y, -0.5, 0.5, 0.0),
        frame_ms: clamp(frame_ms, 0.01, 1000.0, 16.6667),
        fov_y: clamp(fov_y, 0.01, 3.13, 1.0472),
        sharpness: clamp(sharpness, 0.0, 1.0, 0.0),
        reactive_scale: clamp(reactive_scale, 0.0, 1.0, 1.0),
    }
}

/// Validate FidelityFX DoF CoC, focus band, and depth decode bounds (`VkBackend.Dof`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn vk_dof_params_valid(
    coc_scale: f32,
    focus_near: f32,
    focus_far: f32,
    depth_min: f32,
    depth_max: f32,
) -> bool {
    coc_scale.is_finite()
        && focus_near.is_finite()
        && focus_far.is_finite()
        && depth_min.is_finite()
        && depth_max.is_finite()
        && coc_scale >= 0.0
        && focus_near >= 0.0
        && focus_far >= focus_near
        && depth_min >= 0.0
        && depth_max > depth_min
}

// ===========================================================================
// Unit Tests
// ===========================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn latency_pick_vendor_and_feature_matrix() {
        // NVIDIA (0x10DE)
        assert_eq!(vk_pick_low_latency(0x10DE, true, true, true, false, false), LOW_LATENCY_NV2);
        assert_eq!(vk_pick_low_latency(0x10DE, true, false, false, false, false), LOW_LATENCY_NONE);
        assert_eq!(vk_pick_low_latency(0x10DE, true, true, false, false, false), LOW_LATENCY_NONE);

        // AMD (0x1002)
        assert_eq!(vk_pick_low_latency(0x1002, false, false, false, true, true), LOW_LATENCY_AMD);
        assert_eq!(vk_pick_low_latency(0x1002, false, false, false, true, false), LOW_LATENCY_NONE);

        // Dual extension preference
        assert_eq!(vk_pick_low_latency(0x10DE, true, true, true, true, true), LOW_LATENCY_NV2);
        assert_eq!(vk_pick_low_latency(0x1002, true, true, true, true, true), LOW_LATENCY_AMD);
        assert_eq!(vk_pick_low_latency(0x1002, true, true, true, true, false), LOW_LATENCY_NV2);

        // Unusual / integrated / software GPUs
        for vid in [0x8086u32, 0x106B, 0x5143, 0x10005] {
            assert_eq!(vk_pick_low_latency(vid, false, false, false, false, false), LOW_LATENCY_NONE);
        }
        assert_eq!(vk_pick_low_latency(0x8086, true, true, false, true, false), LOW_LATENCY_NONE);
        assert_eq!(vk_pick_low_latency(0x8086, false, false, false, true, true), LOW_LATENCY_AMD);
    }

    #[test]
    fn latency_ids_timings_and_plans() {
        assert_eq!(vk_next_present_id(1, 0), 1);
        assert_eq!(vk_next_present_id(5, 4), 5);
        assert_eq!(vk_next_present_id(5, 5), 6);
        assert_eq!(vk_next_present_id(3, 10), 11);
        assert_eq!(vk_next_present_id(0, 0), 1);

        assert_eq!(vk_next_submit_present_id(1, 0), 1);
        assert_eq!(vk_next_submit_present_id(5, 5), 5);
        assert_eq!(vk_next_submit_present_id(6, 5), 6);
        assert_eq!(vk_next_submit_present_id(4, 5), 5);
        assert_eq!(vk_next_submit_present_id(0, 0), 1);

        assert_eq!(vk_min_interval_us(0), 0);
        assert_eq!(vk_min_interval_us(60), 16_666);
        assert_eq!(vk_min_interval_us(120), 8_333);

        // Mirrors LatencySelfCheck timing report sequence
        let mut acc = NvTimingAccum::default();
        assert!(!vk_accumulate_nv_timing(10, 1000, 3000, 5000, 13000, 10, &mut acc));
        assert_eq!(acc.sample_count, 0);
        assert_eq!(acc.last_present_id, 0);

        assert!(vk_accumulate_nv_timing(11, 1000, 3000, 5000, 13000, 10, &mut acc));
        assert!(!vk_accumulate_nv_timing(11, 1000, 3000, 5000, 13000, 10, &mut acc));
        assert!(!vk_accumulate_nv_timing(12, 20000, 22000, 0, 0, 10, &mut acc));
        assert_eq!((acc.sample_count, acc.last_present_id, acc.render_us_sum, acc.queue_us_sum), (1, 11, 12000, 2000));

        assert!(vk_accumulate_nv_timing(12, 20000, 23000, 22500, 30000, 10, &mut acc));
        assert_eq!((acc.sample_count, acc.last_present_id, acc.render_us_sum, acc.queue_us_sum), (2, 12, 22000, 2000));

        // Sync/marker/sleep state transitions
        assert_eq!(vk_latency_sync_plan(LOW_LATENCY_NV2, true, true, false, -1), LAT_SYNC_MARK_SWAP_STALE);
        assert_eq!(vk_latency_sync_plan(LOW_LATENCY_NV2, true, true, true, 0), LAT_SYNC_APPLY_NV_MODE);
        assert_eq!(vk_latency_sync_plan(LOW_LATENCY_AMD, false, true, false, 1), LAT_SYNC_SEND_AMD_OFF);

        let ap = vk_latency_after_present(true, true, 7, VK_SUCCESS, 6, 31);
        assert_eq!((ap.presented, ap.emit_present_end, ap.poll_timings, ap.new_last_present_id, ap.new_poll_tick), (1, 1, 1, 7, 32));

        let sp = vk_latency_sleep_plan(LOW_LATENCY_NV2, true, true, true, true, true, 7, 7, 10);
        assert_eq!((sp.action, sp.new_frame_id, sp.next_sleep_val), (LAT_SLEEP_NV_SLEEP_AND_SIM, 8, 11));
    }

    #[test]
    fn swapchain_present_screen_and_settle() {
        assert_eq!(vk_present_mode_for_interval(0), VK_PRESENT_MODE_IMMEDIATE);
        assert_eq!(vk_present_mode_for_interval(-1), VK_PRESENT_MODE_FIFO_RELAXED);
        assert_eq!(vk_present_mode_for_interval(1), VK_PRESENT_MODE_FIFO);

        assert_eq!(vk_select_present_mode(VK_PRESENT_MODE_IMMEDIATE, false, true), VK_PRESENT_MODE_MAILBOX);
        assert_eq!(vk_select_present_mode(VK_PRESENT_MODE_IMMEDIATE, false, false), VK_PRESENT_MODE_FIFO);
        assert_eq!(vk_select_present_mode(VK_PRESENT_MODE_FIFO_RELAXED, true, true), VK_PRESENT_MODE_FIFO_RELAXED);

        // Mirrors SwapApprovedExamples.SelfCheck
        let tiled = vk_surface_extent(2544, 1378, 1, 1, 4096, 4096, 2560, 1440);
        assert_eq!((tiled.dictated, tiled.width, tiled.height, tiled.empty), (1, 2544, 1378, 0));
        let open_clamped = vk_surface_extent(u32::MAX, u32::MAX, 640, 480, 1600, 900, 1920, 1080);
        assert_eq!((open_clamped.dictated, open_clamped.width, open_clamped.height), (0, 1600, 900));
        let open_inside = vk_surface_extent(u32::MAX, u32::MAX, 640, 480, 1600, 900, 800, 600);
        assert_eq!((open_inside.width, open_inside.height), (800, 600));

        assert!(vk_chain_fits(true, false, true, VK_PRESENT_MODE_FIFO, 2544, 1378, VK_PRESENT_MODE_FIFO, 2560, 1440));
        assert!(!vk_chain_fits(true, true, true, VK_PRESENT_MODE_FIFO, 2544, 1378, VK_PRESENT_MODE_FIFO, 2560, 1440));
        assert!(!vk_chain_fits(true, false, true, VK_PRESENT_MODE_FIFO, 2544, 1378, VK_PRESENT_MODE_IMMEDIATE, 2544, 1378));
        assert!(!vk_chain_fits(true, false, false, VK_PRESENT_MODE_FIFO, 1280, 720, VK_PRESENT_MODE_FIFO, 1920, 1080));
        assert!(!vk_chain_fits(false, false, true, VK_PRESENT_MODE_FIFO, 2544, 1378, VK_PRESENT_MODE_FIFO, 2544, 1378));

        assert!(!vk_create_refusal_holds(VK_ERROR_NATIVE_WINDOW_IN_USE_KHR, 0));
        assert!(!vk_create_refusal_holds(VK_ERROR_SURFACE_LOST_KHR, 0));
        assert!(!vk_create_refusal_holds(VK_ERROR_OUT_OF_DATE_KHR, 0));
        assert!(vk_create_refusal_holds(VK_ERROR_OUT_OF_HOST_MEMORY, 0));
        assert!(vk_create_refusal_holds(VK_ERROR_NATIVE_WINDOW_IN_USE_KHR, 600));
        assert!(!vk_create_refusal_holds(VK_ERROR_NATIVE_WINDOW_IN_USE_KHR, 599));

        assert_eq!(vk_surface_refusal(VK_IMAGE_USAGE_TRANSFER_DST_BIT), SURFACE_NO_COLOR_ATTACHMENT);
        assert_eq!(vk_surface_refusal(VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT), SURFACE_NO_TRANSFER_DST);
        assert_eq!(vk_surface_refusal(VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT | VK_IMAGE_USAGE_TRANSFER_DST_BIT), SURFACE_OK);

        // Mirrors Screen.SelfCheck FlipRows
        assert_eq!(vk_flip_rows(4, 0, 2), FlipRowsResult { y: 2, h: 2 });
        assert_eq!(vk_flip_rows(4, 3, 1), FlipRowsResult { y: 0, h: 1 });
        assert_eq!(vk_flip_rows(4, 2, 5), FlipRowsResult { y: 0, h: 2 });

        // Mirrors ResizeWobble.SelfCheck & ResizeApprovedExamples
        let mut s = SizeSettleState::default();
        for _ in 0..5 {
            assert!(!vk_size_settle_step(&mut s, 1200, 800, 0, 0));
        }
        vk_size_settle_clear(&mut s);
        for _ in 0..5 {
            assert!(!vk_size_settle_step(&mut s, 1200, 800, 0, 0));
        }
        assert!(!vk_size_settle_step(&mut s, 1200, 800, 0, 0)); // 6
        assert!(!vk_size_settle_step(&mut s, 1200, 800, 0, 0)); // 7
        assert!(vk_size_settle_step(&mut s, 1200, 800, 0, 0)); // 8
    }

    #[test]
    fn residency_memory_and_cache() {
        assert!(vk_room_to_move_back(799, 1000));
        assert!(!vk_room_to_move_back(800, 1000));
        assert!(!vk_room_to_move_back(0, 0));
        assert!(vk_should_try_move_back(true, 300, 300, 700, 1000));
        assert!(!vk_should_try_move_back(true, 299, 300, 700, 1000));

        assert!(vk_is_unified_memory(&[VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT | VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT]));
        assert!(!vk_is_unified_memory(&[VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT]));
        assert!(vk_has_lazy_memory(&[0, VK_MEMORY_PROPERTY_LAZILY_ALLOCATED_BIT]));
        assert!(!vk_has_lazy_memory(&[VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT]));

        // Proportional VRAM cap distribution across 2 device-local heaps + 1 host heap
        let sizes = [6u64 << 30, 2u64 << 30, 16u64 << 30];
        let flags = [VK_MEMORY_HEAP_DEVICE_LOCAL_BIT, VK_MEMORY_HEAP_DEVICE_LOCAL_BIT, 0];
        let mut limits = [0u64; 16];
        let res = vk_compute_heap_limits(4096, &sizes, &flags, &mut limits);
        assert_eq!(res.applied, 1);
        assert_eq!(res.card_bytes, (8i64 << 30));
        assert_eq!(limits[0], 3072u64 << 20);
        assert_eq!(limits[1], 1024u64 << 20);
        assert_eq!(limits[2], VK_WHOLE_SIZE);

        let mut out = [0u8; 32];
        let n1 = vk_normalize_owner_label(b"tex wood01", &mut out);
        assert_eq!(&out[..n1], b"tex");
        let n2 = vk_normalize_owner_label(b"shadow 03", &mut out);
        assert_eq!(&out[..n2], b"shadow ");

        // Pipeline cache header validation
        let mut hdr = [0u8; 32];
        hdr[0..4].copy_from_slice(&32u32.to_le_bytes());
        hdr[4..8].copy_from_slice(&1u32.to_le_bytes());
        hdr[8..12].copy_from_slice(&0x10DEu32.to_le_bytes());
        hdr[12..16].copy_from_slice(&0x2684u32.to_le_bytes());
        let uuid = [1u8, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16];
        hdr[16..32].copy_from_slice(&uuid);
        assert!(vk_pipeline_cache_header_valid(&hdr, 0x10DE, 0x2684, &uuid));
        assert!(!vk_pipeline_cache_header_valid(&hdr, 0x1002, 0x2684, &uuid));
        assert!(!vk_pipeline_cache_header_valid(&hdr[..16], 0x10DE, 0x2684, &uuid));
    }

    #[test]
    fn timing_tally_stall_and_depth_range() {
        let mut ts = PassTsState::default();
        let b0 = vk_pass_ts_begin(2, true, &mut ts);
        assert_eq!((b0.emit, b0.query_index, ts.depth, ts.active), (1, 256, 1, 1));
        let b1 = vk_pass_ts_begin(2, true, &mut ts);
        assert_eq!((b1.emit, ts.depth, ts.active), (0, 2, 1));
        let e1 = vk_pass_ts_end(2, &mut ts);
        assert_eq!((e1.emit, ts.pair_count, ts.depth, ts.active), (0, 0, 1, 1));
        let e0 = vk_pass_ts_end(2, &mut ts);
        assert_eq!((e0.emit, e0.query_index, ts.pair_count, ts.depth, ts.active), (1, 257, 1, 0, 0));

        let mut pk = FramePeakState::default();
        vk_update_frame_peaks(4608, 98304, 1000, &mut pk);
        assert_eq!((pk.peak_bytes, pk.peak_ticks), (102912, 1000));
        vk_update_frame_peaks(4864, 98304, 1400, &mut pk);
        assert_eq!((pk.peak_bytes, pk.peak_ticks), (102912, 1000));

        assert_eq!(vk_tally_feature_of(b"vk grass base"), 0);
        assert_eq!(vk_tally_feature_of(b"vk particles smoke"), 1);
        assert_eq!(vk_tally_feature_of(b"vk probe sky"), 2);
        assert_eq!(vk_tally_feature_of(b"vk CX window hud"), 3);
        assert_eq!(vk_tally_feature_of(b"vk terrain"), -1);

        // Mirrors StallSelfCheck
        assert_eq!(vk_stall_verdict(7, 4, true, 4, 6), STALL_VERDICT_TRANSFER);
        assert_eq!(vk_stall_verdict(7, 4, true, 3, 7), STALL_VERDICT_ASYNC);
        assert_eq!(vk_stall_verdict(7, 4, true, 4, 7), STALL_VERDICT_ACQUIRE);
        assert_eq!(vk_stall_verdict(0, 0, false, 0, 0), STALL_VERDICT_GPU);

        let dr_ok = vk_depth_range_clamp(0.0, 1.0);
        assert_eq!((dr_ok.valid, dr_ok.min, dr_ok.max), (1, 0.0, 1.0));
        let dr_rev = vk_depth_range_clamp(1.0, 0.0);
        assert_eq!((dr_rev.valid, dr_rev.min, dr_rev.max), (1, 1.0, 0.0));
        let dr_bad = vk_depth_range_clamp(-0.5, f32::NAN);
        assert_eq!((dr_bad.valid, dr_bad.min, dr_bad.max), (0, 0.0, 1.0));
    }

    #[test]
    fn transfer_copy_readback_and_ffx() {
        assert!(vk_has_async_staging_room(true, 0, 0, 0, 0, 128 << 20));
        assert!(!vk_has_async_staging_room(false, 0, 0, 0, 0, 1024));
        assert!(vk_has_async_staging_room(true, 1, 0, 32 << 20, 16 << 20, 16 << 20));
        assert!(!vk_has_async_staging_room(true, 1, 0, 32 << 20, 16 << 20, (16 << 20) + 1));

        assert_eq!(vk_align_upload_cursor(0, 1), 16);
        assert_eq!(vk_align_upload_cursor(16, 16), 32);
        assert!(vk_use_inline_buffer_update(0, 65_536));
        assert!(!vk_use_inline_buffer_update(0, 65_540));
        assert!(!vk_use_inline_buffer_update(2, 16));

        assert_eq!(vk_copy_size_mismatch(FMT_RGBA8, FMT_R32F), COPY_SIZE_OK);
        assert_eq!(vk_copy_size_mismatch(FMT_BC1, FMT_RG32UI), COPY_SIZE_OK);
        assert_eq!(vk_copy_size_mismatch(FMT_BC1, FMT_RGBA8), COPY_SIZE_BLOCK_VS_TEXEL);
        assert_eq!(vk_copy_size_mismatch(FMT_BC1, FMT_BC7), COPY_SIZE_DIFF_BLOCKS);
        assert_eq!(vk_copy_size_mismatch(FMT_R8, FMT_RGBA8), COPY_SIZE_DIFF_TEXELS);

        let reg = vk_image_region_inside(IMAGE_KIND_TEX2D, 64, 64, 1, 4, 1, 1, 0, 0, 0, 32, 32, 1);
        assert_eq!((reg.code, reg.lw, reg.lh), (REGION_OK, 32, 32));
        let bad_xy = vk_image_region_inside(IMAGE_KIND_TEX2D, 64, 64, 1, 4, 1, 1, 1, 0, 0, 32, 32, 1);
        assert_eq!(bad_xy.code, REGION_BAD_XY);

        assert!(vk_covers_whole_mip(IMAGE_KIND_TEX2D, 64, 64, 1, 1, 0, 0, 0, 32, 32, 1));
        assert!(!vk_covers_whole_mip(IMAGE_KIND_TEX2D, 64, 64, 1, 1, 1, 0, 0, 31, 32, 1));

        assert_eq!(vk_when_done_decision(5, 5), WHEN_DONE_FIRE_RAN);
        assert_eq!(vk_when_done_decision(6, 5), WHEN_DONE_KEEP);
        assert_eq!(vk_when_done_decision(-1, 5), WHEN_DONE_FIRE_NEVER_RAN);

        assert_eq!(vk_dof_refusal(false, true), DOF_NO_SUBGROUP_OPS);
        assert_eq!(vk_dof_refusal(true, false), DOF_NO_LINEAR_DEPTH);
        assert_eq!(vk_dof_refusal(true, true), DOF_OK);
        assert_eq!(vk_ffx_ring_slot(7, 3), 1);
        assert!(vk_fsr_render_display_valid(1280, 720, 2560, 1440));
        assert!(!vk_fsr_render_display_valid(2560, 1440, 1280, 720));
        assert!(vk_dof_params_valid(1.0, 2.0, 10.0, 0.1, 100.0));
        assert!(!vk_dof_params_valid(-1.0, 2.0, 10.0, 0.1, 100.0));
    }
}
