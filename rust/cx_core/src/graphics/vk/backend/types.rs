//! Shared Vulkan backend constants, C-ABI structs, Verus specs, and bounds/format helpers.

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

/// What a pass that dilates a frame's depth and motion reads: FSR's pass, or frame generation's own.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct DilateInputs {
    /// The recording the pass goes into.
    pub recording: u64,
    pub render_w: i32,
    pub render_h: i32,
    /// The bits of the two factors on the motion.
    pub mv_scale_x: u32,
    pub mv_scale_y: u32,
    /// The images by id, each with the writes recorded into it by then.
    pub depth: u32,
    pub depth_writes: u32,
    pub motion: u32,
    pub motion_writes: u32,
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

#[verifier::external_type_specification]
pub struct ExDilateInputs(DilateInputs);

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
