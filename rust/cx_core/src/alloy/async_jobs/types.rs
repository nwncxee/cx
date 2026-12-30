//! Shared constants, `#[repr(C)]` ABI-safe POD structs, Verus external type specifications,
//! and shared spec helpers for `alloy::async_jobs` (Phase 19 Slice 5).

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

// ===========================================================================
// 1. WaveAsync Constants (`managed/Alloy/WaveAsync.cs`)
// ===========================================================================

/// NWN resource type for `.wav` / `BMU V1.0` audio (`WaveAsync.WavResType`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WAVE_RES_TYPE: u16 = 4;

/// Exact byte length of the standard PCM RIFF/WAVE header (`WaveAsync.WavHeaderBytes`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WAVE_HEADER_BYTES: u32 = 46;

/// `RIFF` chunk payload overhead ahead of PCM bytes (`WAVE_HEADER_BYTES - 8 = 38`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WAVE_RIFF_OVERHEAD: u32 = 38;

/// Maximum bytes in a `CResRef` key (`WaveAsync.ResRefMax`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WAVE_RESREF_MAX: usize = 16;

/// Maximum decoded PCM bytes retained across the LRU cache (128 MiB).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WAVE_MAX_CACHE_BYTES: u64 = 128 * 1024 * 1024;

/// Sanity ceiling for a single decoded RIFF/WAVE buffer entering the cache (48 MiB).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WAVE_MAX_SINGLE_BYTES: u64 = 48 * 1024 * 1024;

/// Maximum raw PCM payload bytes in a single cached wave (`WAVE_MAX_SINGLE_BYTES - WAVE_HEADER_BYTES`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WAVE_MAX_PCM_BYTES: u32 = (48 * 1024 * 1024) - 46;

/// Minimum initial decode buffer capacity (64 KiB).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WAVE_MIN_DECODE_CAP: u64 = 64 * 1024;

/// Maximum PCM samples emitted by one MP3 frame (`WaveAsync.MaxSamplesPerFrame`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WAVE_MAX_SAMPLES_PER_FRAME: u32 = 1152;

/// Maximum safe sample rate so `sample_rate * 2 * 2 <= u32::MAX`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WAVE_MAX_SAMPLE_RATE: u32 = 0x3FFF_FFFF;

/// Little-endian FourCC tags (`BMU `, `V1.0`, `RIFF`, `WAVE`, `fmt `, `data`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WAVE_BMU_MAGIC0: u32 = 0x2055_4d42;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WAVE_BMU_MAGIC1: u32 = 0x302e_3156;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WAVE_RIFF_MAGIC: u32 = 0x4646_4952;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WAVE_WAVE_MAGIC: u32 = 0x4556_4157;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WAVE_FMT_MAGIC: u32 = 0x2074_6d66;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WAVE_DATA_MAGIC: u32 = 0x6174_6164;

/// `WaveAsync.PrepState` discriminants matching C# byte enum.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WAVE_PREP_READY: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WAVE_PREP_PLAIN: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WAVE_PREP_IN_FLIGHT: u8 = 2;

/// `WaveAsync` cache entry kind discriminants.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WAVE_ENTRY_ABSENT: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WAVE_ENTRY_IN_FLIGHT: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WAVE_ENTRY_PLAIN: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WAVE_ENTRY_DECODED: u8 = 3;

// ===========================================================================
// 2. SlotJobTable Constants (`managed/Alloy/SlotJobTable.cs`)
// ===========================================================================

/// Upper cap for `SlotJobTable` pending budget so arithmetic never overflows `u32`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SLOT_QUEUE_MAX_PENDING_CAP: u32 = 1_048_576;

/// Outcome of worker finishing a job against the current generation.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SLOT_FINISH_LIVE: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SLOT_FINISH_STALE: u8 = 0;

// ===========================================================================
// 3. ModelLoad & AreaKey Constants (`managed/Alloy/ModelLoad*.cs`)
// ===========================================================================

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MDL_RES_TYPE: u16 = 2002;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MDL_WRAPPER_BYTES: usize = 12;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MDL_SUPERMODEL_AT: usize = 0xa8;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MDL_SUPERMODEL_CHARS: usize = 64;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MDL_RESREF_CHARS: usize = 16;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MDL_MAX_HELD_BYTES: i64 = 64 * 1024 * 1024;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MDL_MAX_AGE_DRIPS: i64 = 900;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MDL_SWEEP_EVERY: i64 = 120;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MDL_MAX_FILE_BYTES: usize = 256 * 1024 * 1024;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const AREA_KEY_PLAIN_APPEARANCE_AT: u32 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const AREA_KEY_FNV_SEED: u64 = 14_695_981_039_346_656_037;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const AREA_KEY_FNV_PRIME: u64 = 1_099_511_628_211;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const AREA_KEY_VERSION_TAG: u32 = 2;

pub const AREA_KEY_POS_QUANTUM: f32 = 0.01;
pub const AREA_KEY_ORIENT_QUANTUM: f32 = 1e-3;

/// `ModelLoad.OnLoadAreaEnd` area-key validation codes.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const AREA_KEY_OK: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const AREA_KEY_LOAD_FAILED: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const AREA_KEY_NO_AREA: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const AREA_KEY_NO_TILESET: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const AREA_KEY_TILE_BLOCK_OFF: u8 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const AREA_KEY_NO_TILE_KEY: u8 = 5;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const AREA_KEY_TILE_COUNT_MISMATCH: u8 = 6;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const AREA_KEY_OBJ_BLOCK_OFF: u8 = 7;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const AREA_KEY_NO_OBJ_KEY: u8 = 8;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const AREA_KEY_OBJ_COUNT_MISMATCH: u8 = 9;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const AREA_KEY_ATTEN_UNLATCHED: u8 = 10;

// ===========================================================================
// 4. ModelVerify Constants (`managed/Alloy/ModelVerify.cs`)
// ===========================================================================

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MODEL_VERIFY_NAME_CHARS: usize = 64;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MODEL_VERIFY_MAX_CHAIN: i32 = 64;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MODEL_VERIFY_MAX_ANIMS: i32 = 65_536;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MODEL_VERIFY_MAX_VERTS: i32 = 65_535;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MODEL_VERIFY_MAX_INDICES: i32 = 3_000_000;

pub const MODEL_VERIFY_SCALE_EPSILON: f32 = 1e-4;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MODEL_VERIFY_PASS: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MODEL_VERIFY_FAIL_FOUND: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MODEL_VERIFY_FAIL_SCALE: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MODEL_VERIFY_FAIL_MEMO: u8 = 3;

// ===========================================================================
// 5. MeshLod & MeshChart.Ledger Constants
// ===========================================================================

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MESH_LOD_LEVELS: usize = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MESH_LOD_MIN_TRIS: i32 = 48;

/// `CullBox.Max.W` flag bits shared with `cx_cull_c.glsl` and `CullPass`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CULL_BOX_FLAG_SMALL_PROP: u32 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CULL_BOX_FLAG_CHARACTER: u32 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CULL_BOX_FLAG_PLAYER: u32 = 4;

/// `"CXCH"` little-endian magic (`MeshChart.LedgerMagic`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CHART_LEDGER_MAGIC: u32 = 0x4843_5843;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CHART_LEDGER_MIN_VERSION: i32 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CHART_LEDGER_VERSION: i32 = 9;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CHART_HEADER_BYTES_V2: usize = 36;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CHART_HEADER_BYTES: usize = 44;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CHART_MAX_VERTS: i32 = 65_535;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CHART_MAX_INDICES: i32 = 16_777_215; // 16M indices (3 * 16M * 2 = 96 MiB < i32::MAX)
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CHART_BUDGET_PERCENT: u64 = 25;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CHART_MIN_BUDGET_BYTES: u64 = 16 * 1024 * 1024;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BAKE_MIN_BUDGET_BYTES: u64 = 48 * 1024 * 1024;
/// Free space the chart and bake cache leaves to everything else on its disk.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CHART_DISK_RESERVE: u64 = 2 * 1024 * 1024 * 1024;
/// Payload of the cache folder's saved tally (`chart_tally_encode`).
pub const CHART_TALLY_BYTES: usize = 28;
/// Bumped with the tally's layout or with which files it counts.
pub const CHART_TALLY_VERSION: u32 = 1;
/// How long a count of the folder is relied on. A client that was killed, an older CX and a folder changed by hand each
/// leave the tally a little off, and nothing else would put it right in a folder that stays under its limit.
pub const CHART_TALLY_GOOD_SECS: i64 = 30 * 86_400;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CHART_DESER_OK: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CHART_DESER_VERSION: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CHART_DESER_KEY: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CHART_DESER_TRUNCATION: u8 = 3;

// ===========================================================================
// 6. CubeStrip, MovieFrame & FrameDiff Constants
// ===========================================================================

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CUBE_STRIP_FACES: usize = 6;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CUBE_STRIP_MAX_EDGE: usize = 8_192;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CUBE_STRIP_MAX_PX: usize = 16;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MOVIE_MAX_DIM: i32 = 16_384;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MOVIE_RGB565_SELECTOR: i32 = 9;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GL_RGB: u32 = 0x1907;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GL_RGBA: u32 = 0x1908;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GL_UNSIGNED_BYTE: u32 = 0x1401;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GL_UNSIGNED_SHORT_5_6_5: u32 = 0x8363;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const KH_VERDICT_PUNCH: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const KH_VERDICT_NOT_ENABLED: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const KH_VERDICT_OFF_GE_ZERO: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const KH_VERDICT_FLOOR_CLAMP: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const KH_VERDICT_LEVEL_LOW: u8 = 4;

// ===========================================================================
// 7. ABI-Safe `#[repr(C)]` Value Types (Explicit Padding, Zero Gaps)
// ===========================================================================

/// Packed 16-byte ASCII lowercase `CResRef` key (`WaveAsync.ResRefKey`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct WaveResRefKey {
    pub lo: u64,
    pub hi: u64,
    pub len: u8,
    pub _pad: [u8; 7],
}

/// Validated 46-byte RIFF/WAVE header parameters.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct WaveRiffParamsOut {
    pub valid: u8,
    pub _pad0: u8,
    pub channels: u16,
    pub pcm_bytes: u32,
    pub riff_size: u32,
    pub sample_rate: u32,
    pub byte_rate: u32,
    pub block_align: u16,
    pub _pad1: u16,
    pub total_bytes: u64,
}

/// Pure `WaveAsync` prepare-state transition decision.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct WavePrepTransitionOut {
    pub prep_state: u8,
    pub need_locate: u8,
    pub mark_urgent: u8,
    pub _pad0: u8,
}

/// Probe result returned by `WaveAsyncRustService` on `SetResRef` / `Play` hot hooks.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct WaveProbeOut {
    pub prep_state: u8,
    pub need_locate: u8,
    pub upgraded_urgent: u8,
    pub _pad0: u8,
    pub generation: i32,
}

/// Metadata for a dequeued `WaveAsync` background decode job.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct WaveJobMetaOut {
    pub found: u8,
    pub loc_kind: u8,
    pub loc_compressed: u8,
    pub urgent: u8,
    pub loc_res_type: u16,
    pub _pad0: u16,
    pub key_lo: u64,
    pub key_hi: u64,
    pub loc_offset: i64,
    pub loc_table_id: u32,
    pub generation: i32,
    pub loc_stored_size: i32,
    pub loc_plain_size: i32,
    pub path_len: u32,
    pub _pad1: u32,
}

/// Telemetry & cache accounting snapshot for `WaveAsyncRustService`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct WaveTelemetrySnapshot {
    pub armed: u8,
    pub _pad: [u8; 3],
    pub generation: i32,
    pub edge: i64,
    pub cached_bytes: u64,
    pub entry_count: u64,
    pub queued_urgent: u64,
    pub queued_prefetch: u64,
    pub prefetched: u64,
    pub decoded: u64,
    pub plain_seen: u64,
    pub cache_hits: u64,
    pub sync_captured: u64,
    pub deferred_plays: u64,
    pub evicted: u64,
    pub decoded_bytes: u64,
}

/// Pure `SlotJobTable` generation and in-flight count conservation state.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct SlotQueueCounters {
    pub generation: u64,
    pub max_pending: u32,
    pub queued: u32,
    pub running: u32,
    pub completed: u32,
    pub stale_running: u32,
    pub _pad0: u32,
}

/// Validated `MeshChart.Ledger` binary header metadata.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct ChartLedgerHeaderOut {
    pub status: u8,
    pub has_lods: u8,
    pub _pad0: u16,
    pub version: i32,
    pub content: u64,
    pub expected_bytes: u64,
    pub hdr_bytes: i32,
    pub in_verts: i32,
    pub in_indices: i32,
    pub out_verts: i32,
    pub out0_n: i32,
    pub out1_n: i32,
    pub out2_n: i32,
    pub w: u16,
    pub h: u16,
}

/// Validated GL movie sub-texture row layout (`MovieFrame.MovieRows`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct MovieRowsOut {
    pub ok: u8,
    pub _pad0: [u8; 3],
    pub format: u32,
    pub ty: u32,
    pub bpp: i32,
    pub width: i32,
    pub height: i32,
    pub align: i32,
    pub pitch: i32,
    pub bytes: i64,
    pub rgba_bytes: i64,
}

/// Validated I420 planar Y/U/V buffer layout (`MovieFrame` planar stride & offset check).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct MovieI420LayoutOut {
    pub ok: u8,
    pub _pad0: [u8; 3],
    pub chroma_w: u32,
    pub chroma_h: u32,
    pub _pad1: u32,
    pub y_bytes: u64,
    pub u_bytes: u64,
    pub v_bytes: u64,
    pub total_bytes: u64,
}

/// `FrameDiff` pass-trigger gate state transition.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct FrameDiffGateOut {
    pub should_dump: u8,
    pub done: u8,
    pub _pad0: [u8; 6],
    pub pass_count: i64,
}

/// Shadow LOD threshold pair (`MeshLod.ShadowThresholds`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct MeshLodShadowThreshOut {
    pub r1: f32,
    pub r2: f32,
}

/// Effective GPU cull LOD thresholds (`CullPassVk.Stage` / `MeshLod.CullThresholds`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct MeshLodCullThreshOut {
    pub lod_px1: f32,
    pub lod_px2: f32,
    pub char_lod_px1: f32,
    pub char_lod_px2: f32,
    pub player_full: i32,
}

/// CPU keyhole terms verdict (`FrameDiff.KeyholeTerms`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct FrameDiffKeyholeTermsOut {
    pub off: f32,
    pub floor_term: f32,
    pub off_ok: u8,
    pub floor_ok: u8,
    pub aperture_ok: u8,
    pub _pad0: u8,
}

/// CPU keyhole probe evaluation (`FrameDiff.KeyholeColumn`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct FrameDiffKeyholeProbeOut {
    pub off: f32,
    pub rad: f32,
    pub world_z: f32,
    pub floor_term: f32,
    pub lvl: f32,
    pub punch: u8,
    pub verdict: u8,
    pub _pad0: u16,
}

/// Centre-ray AABB slab intersection result (`FrameDiff.CentreRayHits`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct FrameDiffRayHitOut {
    pub hit: u8,
    pub _pad0: [u8; 3],
    pub t: f32,
}

/// NaN/Inf-guarded frame-diff comparison metrics (`FrameDiff`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct FrameDiffMetricsOut {
    pub valid_count: u64,
    pub nan_count: u64,
    pub max_abs: f32,
    pub mean_abs: f32,
    pub rmse: f32,
    pub _pad0: u32,
}

// ===========================================================================
// 8. Verus External Type Specifications & Shared Spec Helpers
// ===========================================================================

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExWaveResRefKey(WaveResRefKey);

    #[verifier::external_type_specification]
    pub struct ExWaveRiffParamsOut(WaveRiffParamsOut);

    #[verifier::external_type_specification]
    pub struct ExWavePrepTransitionOut(WavePrepTransitionOut);

    #[verifier::external_type_specification]
    pub struct ExSlotQueueCounters(SlotQueueCounters);

    #[verifier::external_type_specification]
    pub struct ExChartLedgerHeaderOut(ChartLedgerHeaderOut);

    #[verifier::external_type_specification]
    pub struct ExMovieRowsOut(MovieRowsOut);

    #[verifier::external_type_specification]
    pub struct ExMovieI420LayoutOut(MovieI420LayoutOut);

    #[verifier::external_type_specification]
    pub struct ExFrameDiffGateOut(FrameDiffGateOut);

    pub open spec fn spec_ascii_lower(c: u8) -> u8 {
        if c >= b'A' && c <= b'Z' {
            (c + 32u8) as u8
        } else {
            c
        }
    }

    pub open spec fn spec_is_ascii_upper(c: u8) -> bool {
        c >= b'A' && c <= b'Z'
    }

    pub open spec fn spec_cube_slot(face: usize) -> usize {
        if face == 0 { 1usize }
        else if face == 1 { 0usize }
        else { face }
    }

    pub open spec fn spec_cube_turns(face: usize) -> u32 {
        if face == 0 { 1u32 }
        else if face == 1 { 3u32 }
        else if face == 2 { 0u32 }
        else if face == 3 { 2u32 }
        else if face == 4 { 2u32 }
        else { 0u32 }
    }

    pub open spec fn spec_lod_tier(metric: u64, t1: u64, t2: u64) -> u8 {
        let t2_eff = if t2 <= t1 { t2 } else { t1 };
        if metric >= t1 {
            0u8
        } else if metric >= t2_eff {
            1u8
        } else {
            2u8
        }
    }

    pub open spec fn spec_ranges_disjoint(a_start: int, a_len: int, b_start: int, b_len: int) -> bool {
        a_start + a_len <= b_start || b_start + b_len <= a_start
    }
}
