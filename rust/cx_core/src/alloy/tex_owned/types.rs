//! Shared constants, `#[repr(C)]` ABI-safe POD structs (zero implicit padding), and Verus
//! external type specifications for `alloy::tex_owned` (Phase 19 Slice 4).

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

// ===========================================================================
// 1. OwnedTextures Residency, Cache, Retire, Borrow & Transcode Constants
// ===========================================================================

/// Low-bit mask storing the atlas cell index inside a 64-bit content key (`OwnedTextures.CellMask`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CELL_MASK: u64 = 0xFFFF;

/// Maximum atlas cells addressable in a content key (`CellMask + 1 = 65536`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_CELLS: i32 = 65_536;

/// Maximum cells accepted on the warm-cache hand-back path (`OwnedTextures.Cache.cs`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_WARM_CELLS: i32 = 4096;

/// Maximum mip-chain depth (`OwnedTextures.MaxLevels`: 16384 -> 1 is 15 levels; cap at 16).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_LEVELS: i32 = 16;

/// Maximum texture dimension supported by Alloy (`16384`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_TEX_SIDE: i32 = 16_384;

/// One mebibyte (`1024 * 1024`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ONE_MIB: i64 = 1_048_576;

/// Maximum `total_bytes` cap preventing signed 64-bit overflow across repeated additions (`1 TiB`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_BUDGET_BYTES: i64 = 1_099_511_627_776;

/// Frames a retired texture name is held before deletion (`OwnedTextures.DeferFrames`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DEFER_FRAMES: usize = 3;

/// Number of deferred ring buckets (`DEFER_FRAMES + 1 = 4`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DEFER_RING_LEN: usize = 4;

/// Engine `GLRender::m_boundTextures` stage count (`OwnedTextures.EngTexStages`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ENG_TEX_STAGES: usize = 16;

/// PLT kind marker (`OwnedTextures.PltMarker`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PLT_MARKER: i32 = 4;

/// Borrow shape discriminants matching `OwnedTextures.Borrow`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BORROW_FUNNEL: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BORROW_STOOD_DOWN: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BORROW_PRE_CONTEXT: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BORROW_OVERSIZE: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BORROW_REFUSED: u8 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BORROW_GRID: u8 = 5;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BORROW_KINDS: usize = 6;

/// Upload decline codes matching `OwnedTextures.Decline`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DECLINE_NONE: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DECLINE_OVERSIZE: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DECLINE_ENGINE_TOO: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DECLINE_REFUSED: u8 = 3;

/// Transcode policy constants (`OwnedTextures.Transcode.cs`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TRANSCODE_FLOOR: i32 = 16;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TRANS_QUEUE_CAP: i32 = 1024;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TRANS_PIXEL_CAP: i64 = 268_435_456; // 256 MiB
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BCN_FAIL_CAP: i32 = 3;
/// Maximum stale transcode jobs drained per frame without consuming live GPU upload budget.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_STALE_DRAIN_PER_FRAME: i32 = 64;

/// Quiet frames required before emitting an area upload census report (`OwnedTextures.CensusSettle`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CENSUS_SETTLE_FRAMES: i32 = 300;

/// 64-bit FNV-1a offset basis and prime.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FNV1A_BASIS: u64 = 0xCBF2_9CE4_8422_2325;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FNV1A_PRIME: u64 = 0x0100_0000_01B3;

// ===========================================================================
// 2. Engine GL Tokens & Vulkan Format / Sampler Codes
// ===========================================================================

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GL_NEAREST: i32 = 0x2600;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GL_LINEAR: i32 = 0x2601;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GL_NEAREST_MIPMAP_NEAREST: i32 = 0x2700;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GL_LINEAR_MIPMAP_NEAREST: i32 = 0x2701;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GL_NEAREST_MIPMAP_LINEAR: i32 = 0x2702;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GL_LINEAR_MIPMAP_LINEAR: i32 = 0x2703;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GL_CLAMP_TO_EDGE: i32 = 0x812F;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GL_REPEAT: i32 = 0x2901;

/// First synthetic Vulkan-only texture name (`VkTextures.FirstName = 0x4000_0000`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VK_FIRST_NAME: u32 = 0x4000_0000;
/// Highest safe synthetic Vulkan-only texture name (never wraps to 0 or below `VK_FIRST_NAME`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VK_MAX_NAME: u32 = 0xFFFF_FFFE;
/// Readback alignment between evicted mip levels (`VkTextures.LevelAlign = 16`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VK_LEVEL_ALIGN: i64 = 16;
/// High bit marking a record-table handle as Vulkan's (`1u64 << 63`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VK_HANDLE_BIT: u64 = 0x8000_0000_0000_0000;

/// Stable ABI format codes translated to/from `CX.Rhi.Format` in thin C# glue.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VK_FMT_UNKNOWN: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VK_FMT_R8: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VK_FMT_RG8: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VK_FMT_RGBA8: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VK_FMT_BC1: u8 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VK_FMT_BC1A: u8 = 5;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VK_FMT_BC2: u8 = 6;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VK_FMT_BC3: u8 = 7;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VK_FMT_BC4: u8 = 8;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VK_FMT_BC4S: u8 = 9;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VK_FMT_BC5: u8 = 10;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VK_FMT_BC5S: u8 = 11;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VK_FMT_BC6U: u8 = 12;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VK_FMT_BC6S: u8 = 13;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VK_FMT_BC7: u8 = 14;

/// Stable ABI filter/mip/wrap codes for `VkSamplerDescPod`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VK_FILTER_NEAREST: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VK_FILTER_LINEAR: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VK_MIP_NONE: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VK_MIP_NEAREST: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VK_MIP_LINEAR: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VK_WRAP_REPEAT: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VK_WRAP_CLAMP: u8 = 1;

// ===========================================================================
// 3. DDS, TexLoad & RasterReader Constants
// ===========================================================================

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DDS_CONTAINER_LEGACY: i32 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DDS_CONTAINER_MS: i32 = 2;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DDS_FMT_NONE: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DDS_FMT_BC1: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DDS_FMT_BC2: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DDS_FMT_BC3: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DDS_FMT_BC4: u8 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DDS_FMT_BC4S: u8 = 5;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DDS_FMT_BC5: u8 = 6;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DDS_FMT_BC5S: u8 = 7;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DDS_FMT_BC6U: u8 = 8;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DDS_FMT_BC6S: u8 = 9;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DDS_FMT_BC7: u8 = 10;

/// Uploadability refusal codes for `DdsReader.Uploadable`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DDS_UPLOAD_OK: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DDS_UPLOAD_NO_OWN: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DDS_UPLOAD_NOT_PROBED: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DDS_UPLOAD_NOT_ADMITTED: u8 = 3;

/// `TexLoad` container kinds & restypes.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TEXLOAD_KIND_BIF: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TEXLOAD_KIND_ERF: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TEXLOAD_KIND_LOOSE: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TEXLOAD_KIND_NWSYNC: u8 = 5;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TEXLOAD_RT_KTX: u16 = 0x0819;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TEXLOAD_RT_DDS: u16 = 0x07F1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TEXLOAD_RT_PC4: u16 = 0x080B;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TEXLOAD_RT_TGA: u16 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TEXLOAD_RT_PNG: u16 = 2080;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TEXLOAD_MAX_BYTES: i32 = 268_435_456; // 256 MiB
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TEXLOAD_MAP_MAX_STORED: i32 = 131_072; // 128 KiB
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TEXLOAD_PREVIEW_MIN_STORED: i32 = 524_288; // 512 KiB
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TEXLOAD_MAX_HELD_BYTES: i64 = 536_870_912; // 512 MiB
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TEXLOAD_MAX_AGE_DRIPS: i64 = 900;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TEXLOAD_SWEEP_EVERY: i64 = 120;

/// Raster tag / TGA forced-unpack limits.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TGA_TAG_TAIL: i64 = 14;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RASTER_TAG_AT: i64 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TGA_RLE_MAX: i64 = 0x0FFF_FFFF;

/// Forced DDS unpack refusal reason codes (`RasterReader.Forced.cs`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FORCED_OK: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FORCED_BAD_CONTAINER: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FORCED_BAD_FORMAT: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FORCED_BAD_SIZE: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FORCED_BAD_STRIDE: u8 = 4;

/// Number of entries in `textureFormatTranslationTable`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ENGINE_FORMAT_TABLE_LEN: usize = 18;

// ===========================================================================
// 4. ABI-Safe POD Structs (Explicit Zero-Gap Padding)
// ===========================================================================

/// Verus-verified budget transition output (`total`, `peak`, `idle`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct BudgetTransitionOut {
    pub total_bytes: i64,
    pub peak_bytes: i64,
    pub idle_bytes: i64,
}

/// Defer-ring slot indices (`write_slot`, `due_slot`) for one `Drain` tick.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct DeferRingSlotsOut {
    pub write_slot: u32,
    pub due_slot: u32,
}

/// Verified per-step transcode drip decision (prevents stale-job starvation).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct TranscodeDripStepOut {
    pub should_continue: u8,
    pub charge_upload: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub new_spent: i32,
    pub new_stale: i32,
}

/// Verified state transition verdict for retiring a single engine/owned name.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct OwnedRetireActionOut {
    pub keep_name: u8,
    pub pass_to_driver: u8,
    pub mark_idle: u8,
    pub discard_res: u8,
    pub forget_only: u8,
    pub queue_handle_drop: u8,
    pub queue_vk_forget: u8,
    pub _pad0: u8,
}

/// One resource row in `OwnedTextures._res`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct OwnedResEntryPod {
    pub key: u64,
    pub bytes: i64,
    pub owned: u32,
    pub generation: u32,
    pub idle: i32,
    pub _pad0: i32,
}

/// One index row in `OwnedTextures._index`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct OwnedIndexEntryPod {
    pub key: u64,
    pub etid: i32,
    pub _pad0: i32,
}

/// Result of `OwnedTextures.Draw(engineTid)`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct OwnedDrawOut {
    pub tex_id: i32,
    pub borrowed_new: u8,
    pub borrow_kind: u8,
    pub _pad0: u8,
    pub _pad1: u8,
}

/// Result of `OwnedTextures.Replace(...)`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct OwnedReplaceOut {
    pub old_owned: u32,
    pub new_gen: u32,
    pub new_idle: i32,
    pub had_old: u8,
    pub swapped: u8,
    pub _pad0: u8,
    pub _pad1: u8,
}

/// Counts returned by `OwnedTextures.FilterRetire`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct OwnedFilterRetireOut {
    pub kept: u32,
    pub pass_count: u32,
}

/// Counts returned by `OwnedTextures.Drain` prepare phase.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct OwnedDrainCountsOut {
    pub due_count: u32,
    pub due_vk_count: u32,
    pub evicted_count: u32,
    pub had_work: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
}

/// Counts returned by `OwnedTextures.DropDeadHandles` prepare phase.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct OwnedDropHandlesCountsOut {
    pub pending_count: u32,
    pub handles_count: u32,
    pub forget_count: u32,
    pub any: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
}

/// Post-build warm metadata (`OwnedTextures.TexMeta` + `TexSource`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct OwnedTexMetaPod {
    pub w: i32,
    pub h: i32,
    pub bpp: i32,
    pub compressed: i32,
    pub num_x: i32,
    pub num_y: i32,
    pub alpha: f32,
    pub r0: u32,
    pub r1: u32,
    pub r2: u32,
    pub r3: u32,
    pub res_type: u16,
    pub _pad0: u16,
}

/// Cutout hole/graded-alpha fractions (`OwnedTextures.Stat`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct OwnedTexStatPod {
    pub holes: f32,
    pub graded: f32,
}

/// Snapshot of area upload census counters.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct OwnedCensusSnap {
    pub raw_bytes: i64,
    pub bcn_bytes: i64,
    pub saved_bytes: i64,
    pub grid_bytes: i64,
    pub raw: i32,
    pub bcn: i32,
    pub trans: i32,
    pub grid: i32,
    pub grid_cells: i32,
    pub last_upload: i32,
    pub reported: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
    pub _pad3: i32,
}

/// Snapshot of transcode pipeline counters & knobs.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct OwnedTransSnap {
    pub done: i64,
    pub dropped: i64,
    pub stale: i64,
    pub failed: i64,
    pub pixel_bytes: i64,
    pub in_flight: i32,
    pub ctx: i32,
    pub bcn_fails: i32,
    pub budget: i32,
    pub bcn_active: u8,
    pub bcn_wanted: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: i32,
}

/// Full telemetry snapshot of `OwnedTextures` residency state.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct OwnedStatsSnap {
    pub total_bytes: i64,
    pub peak_bytes: i64,
    pub idle_bytes: i64,
    pub retired: i64,
    pub cache_hits: i64,
    pub cache_misses: i64,
    pub cache_evicted: i64,
    pub cache_kept: i64,
    pub cache_flushes: i64,
    pub index_stale: i64,
    pub single_uploads: i64,
    pub dds_fmt_uploads: i64,
    pub dds_fmt_failed: i64,
    pub plt_forced: i64,
    pub empty_count: i64,
    pub cutout_chains: i64,
    pub uploads: i32,
    pub reuploads: i32,
    pub peak_count: i32,
    pub res_count: i32,
    pub borrowed_count: i32,
    pub meta_count: i32,
    pub drip_frame: i32,
    pub pre_ctx: i32,
}

/// Engine sampler tokens (`OwnedTextures.Sampler`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct OwnedSamplerPod {
    pub min: i32,
    pub mag: i32,
    pub wrap_s: i32,
    pub wrap_t: i32,
    pub wrap_r: i32,
    pub aniso: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
}

/// Translated Vulkan sampler description (`VkTextures.Sampler`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct VkSamplerDescPod {
    pub aniso: f32,
    pub min: u8,
    pub mag: u8,
    pub mip: u8,
    pub wrap_s: u8,
    pub wrap_t: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
}

/// Parsed DDS header info stored in `DdsReader._answers`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct DdsInfoPod {
    pub chain_bytes: i64,
    pub face_stride: i64,
    pub container: i32,
    pub w: i32,
    pub h: i32,
    pub channels: i32,
    pub level0: i32,
    pub data_offset: i32,
    pub levels: i32,
    pub present: i32,
    pub faces: i32,
    pub alpha_mean: f32,
    pub format: u8,
    pub engine_reads: u8,
    pub srgb: u8,
    pub _pad0: u8,
    pub _pad1: i32,
}

/// CPU residency entry for one `VkTextures` mirrored texture name.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct VkTexEntryMetaPod {
    pub bytes: i64,
    pub drawn: i64,
    pub retry_at: i64,
    pub gl: u32,
    pub image_id: u32,
    pub handle: u32,
    pub sampler_id: u32,
    pub w: i32,
    pub h: i32,
    pub mips: i32,
    pub aniso: f32,
    pub fmt: u8,
    pub grey: u8,
    pub gen_mips: u8,
    pub wanted: u8,
    pub min: u8,
    pub mag: u8,
    pub mip: u8,
    pub wrap_s: u8,
    pub wrap_t: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
    pub _pad3: i32,
}

/// Snapshot of `VkTextures` residency statistics and generation clocks.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct VkTexStatsSnap {
    pub mirrored: i64,
    pub refused: i64,
    pub evictions: i64,
    pub generation: i64,
    pub mutate_gen: i64,
    pub world_mutate_gen: i64,
    pub by_name_count: i32,
    pub parked_count: i32,
}

/// One eviction victim selected by `VkTextures.EvictIdle`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct VkEvictCandidatePod {
    pub bytes: i64,
    pub readback_off: i64,
    pub gl: u32,
    pub image_id: u32,
    pub handle: u32,
    pub w: i32,
    pub h: i32,
    pub mips: i32,
    pub fmt: u8,
    pub grey: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: i32,
}

/// Verified raw-cell upload validation output (`OwnedTextures.UploadRaw`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct UploadCellCheckOut {
    pub cw: i32,
    pub ch: i32,
    pub cx: i32,
    pub cy: i32,
    pub levels: i32,
    pub ok: u8,
    pub decline: u8,
    pub _pad0: u8,
    pub _pad1: u8,
}

/// Verified uncompressed cell-packer bounds output (`VkTextures.PackInto`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct PackCheckOut {
    pub dst_bytes: i32,
    pub src_min_bytes: i32,
    pub ok: u8,
    pub out_px: u8,
    pub vk_fmt: u8,
    pub _pad0: u8,
}

/// Verified forced-uncompressed DDS unpack validation output (`RasterReader.Forced.Unpack`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct RasterForcedCheckOut {
    pub face_bytes: i32,
    pub total_bytes: i32,
    pub level0_bytes: i32,
    pub src_span_bytes: i32,
    pub ok: u8,
    pub faces: u8,
    pub px: u8,
    pub reason: u8,
}

// ===========================================================================
// 5. Verus External Type Specifications & Shared Spec Helpers
// ===========================================================================

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExBudgetTransitionOut(BudgetTransitionOut);

    #[verifier::external_type_specification]
    pub struct ExDeferRingSlotsOut(DeferRingSlotsOut);

    #[verifier::external_type_specification]
    pub struct ExTranscodeDripStepOut(TranscodeDripStepOut);

    #[verifier::external_type_specification]
    pub struct ExOwnedRetireActionOut(OwnedRetireActionOut);

    #[verifier::external_type_specification]
    pub struct ExOwnedSamplerPod(OwnedSamplerPod);

    #[verifier::external_type_specification]
    pub struct ExUploadCellCheckOut(UploadCellCheckOut);

    #[verifier::external_type_specification]
    pub struct ExPackCheckOut(PackCheckOut);

    #[verifier::external_type_specification]
    pub struct ExRasterForcedCheckOut(RasterForcedCheckOut);

    pub open spec fn spec_budget_wf(total: i64, peak: i64, idle: i64) -> bool {
        0 <= idle && idle <= total && total <= peak && peak <= MAX_BUDGET_BYTES
    }

    pub open spec fn spec_clamp_budget(v: int) -> int {
        if v < 0 {
            0
        } else if v > MAX_BUDGET_BYTES as int {
            MAX_BUDGET_BYTES as int
        } else {
            v
        }
    }

    pub open spec fn spec_max_i64(a: int, b: int) -> int {
        if a >= b { a } else { b }
    }

    pub open spec fn spec_min_i64(a: int, b: int) -> int {
        if a <= b { a } else { b }
    }
}
