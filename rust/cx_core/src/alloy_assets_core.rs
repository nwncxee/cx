//! Verus-verified pure `#![no_std]` + `alloc` domain cores for Phase 17 Slice 1 (`alloy_assets`):
//! - `MdlTokens` (`managed/Alloy/Mdl/MdlTokens.cs`): separator/space classification, C-string NUL
//!   bounds, line/word scanners, sscanf `%d`/`%s`/`%f`-prefix lexers, bool/int/keyword classifiers.
//! - `MdlAscii` / `MdlPost` (`managed/Alloy/Mdl/MdlAscii.cs`, `MdlPost.cs`): overflow-free element
//!   caps & blob bounds, track width validation, 3-color parent-cycle breaking, `animroot` pruning,
//!   guarded libstdc++-compatible child introsort/insertion reorder, CSR face-vertex touch table,
//!   O(F) degenerate-face compaction, overflow-free skin bone-slot indexing, and pure `no_std`
//!   geometry helpers (normalize, AABB split plane, color packing, axis-angle quaternion).
//! - `NwSyncReader` (`managed/Alloy/NwSyncReader.cs`): SHA-1 40-hex validation, 64-bit shard key &
//!   160-bit pack key parsing, resref normalization, SQLite path classification & path-traversal
//!   validation, packability/enqueue policies, unaligned-safe NSYC+zstd header framing, and I/O
//!   priority background concurrency cap.
//! - `MaterialExtraSlots` (`managed/Alloy/MaterialExtraSlots.cs`): `.mtr` `texture11..14` and
//!   `parameter int CxSnowCover`/`CxRainWetness` lexer/parser and slot-mask validator verifying
//!   zero collision with frozen `ENV_SLOT = 64` or shift overflow.
//! - `RasterReader` / `ModelLoad.{Objects,Tiles}` (`managed/Alloy/RasterReader.cs`,
//!   `ModelLoad.Objects.cs`, `ModelLoad.Tiles.cs`): TGA post-classify & field agreement, PLT
//!   bounds/palette-height/overflow validation, byte diff scanner, static-placeable block state
//!   machine, and variable-stride tile message walker with exact FNV-1a area-key fold.

extern crate alloc;

use alloc::vec;
use alloc::vec::Vec;

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

use crate::camera_solve::sqrt_f32;
use crate::pose_math::{abs_f32, cos_f32, sin_f32};

// ===========================================================================
// Constants
// ===========================================================================

/// Maximum nodes one ASCII model may declare (`MdlAscii.MaxNodes`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MDL_MAX_NODES: usize = 65_536;

/// Maximum node hierarchy depth (`MdlBinary.MaxDepth`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MDL_MAX_DEPTH: usize = 256;

/// Maximum walkmesh AABB recursion depth (`MdlAscii.MaxAabbDepth`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MDL_MAX_AABB_DEPTH: usize = 128;

/// Maximum walkmesh AABB nodes (`MdlAscii.MaxAabbNodes`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MDL_MAX_AABB_NODES: usize = 262_144;

/// File controller IDs checked by `mdl_track_fits`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MDL_CTL_POSITION: i32 = 8;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MDL_CTL_ORIENTATION: i32 = 20;

/// `NodeKind` ordinals matching `CX.Alloy.Mdl.NodeKind`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MDL_NODE_DUMMY: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MDL_NODE_LIGHT: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MDL_NODE_EMITTER: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MDL_NODE_CAMERA: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MDL_NODE_REFERENCE: u8 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MDL_NODE_TRIMESH: u8 = 5;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MDL_NODE_SKIN: u8 = 6;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MDL_NODE_ANIMMESH: u8 = 7;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MDL_NODE_DANGLY: u8 = 8;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MDL_NODE_AABB: u8 = 9;

/// Top-level ASCII `.mdl` command ordinals (`MdlAscii.Command`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MDL_CMD_NONE: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MDL_CMD_NEWMODEL: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MDL_CMD_SETSUPERMODEL: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MDL_CMD_CLASSIFICATION: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MDL_CMD_SETANIMATIONSCALE: u8 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MDL_CMD_IGNOREFOG: u8 = 5;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MDL_CMD_BEGINMODELGEOM: u8 = 6;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MDL_CMD_BEGINWALKMESHGEOM: u8 = 7;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MDL_CMD_NEWANIM: u8 = 8;

/// libstdc++ `_S_threshold` for child introsort.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MDL_INTROSORT_THRESHOLD: usize = 16;

/// NWSync constants (`NwSyncReader.cs`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const NWSYNC_HEX_LEN: usize = 40;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const NWSYNC_RESREF_MAX: usize = 16;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const NWSYNC_MAX_SHARDS: usize = 64;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const NWSYNC_MAX_PLAIN: u32 = 256u32 << 20;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const NWSYNC_MAX_SMALL_MEDIA_PACK: i32 = 2i32 << 20;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const NSYC_MAGIC: u32 = 0x4359_534E; // 'NSYC' LE
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const NSYC_VERSION: u32 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const NSYC_PROVIDER_ZSTD: u32 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const NSYC_HEADER_BYTES: usize = 16;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const NSYC_ZSTD_SUB_BYTES: usize = 8;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const NSYC_TOTAL_HEADER: usize = 24;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const NWSYNC_DB_NONE: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const NWSYNC_DB_META: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const NWSYNC_DB_SHARD: u8 = 2;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const NSYC_ERR_OK: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const NSYC_ERR_SHORT: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const NSYC_ERR_HEADER: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const NSYC_ERR_PROVIDER: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const NSYC_ERR_PLAIN_SIZE: u8 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const NSYC_ERR_ZSTD_SUB: u8 = 5;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const NSYC_ERR_EMPTY_FRAME: u8 = 6;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const NWSYNC_HOLD_BG_CAP: i32 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const NWSYNC_PLAY_BG_CAP: i32 = 1;

/// NWSync packable restypes (`NwSyncReader.cs`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RESTYPE_TGA: u16 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RESTYPE_WAV: u16 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RESTYPE_PLT: u16 = 6;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RESTYPE_MDL: u16 = 2002;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RESTYPE_WOK: u16 = 2016;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RESTYPE_2DA: u16 = 2017;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RESTYPE_TXI: u16 = 2022;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RESTYPE_DWK: u16 = 2052;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RESTYPE_PWK: u16 = 2053;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RESTYPE_SSF: u16 = 2060;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RESTYPE_SHD: u16 = 2069;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RESTYPE_MTR: u16 = 2072;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RESTYPE_LOD: u16 = 2078;

/// `MaterialExtraSlots` constants (`MaterialExtraSlots.cs`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MTR_EXTRA_FIRST: u32 = 11;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MTR_EXTRA_COUNT: u32 = 4;
/// Frozen environment cubemap slot index: extra slots MUST remain strictly below `MTR_ENV_SLOT`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MTR_ENV_SLOT: u32 = 64;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MTR_NAME_MAX: usize = 16;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MTR_NAME_BUF: usize = 17;

/// Allowed extra-slot bitmask: bits 11..=14 (`0x7800`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MTR_EXTRA_VALID_MASK: u64 = 0x7800;

/// `.mtr` CX parameter kinds (`parameter int CxSnowCover|CxRainWetness <val>`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MTR_PARAM_NONE: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MTR_PARAM_CX_SNOW_COVER: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MTR_PARAM_CX_RAIN_WETNESS: u8 = 2;

/// `RasterReader` constants (`RasterReader.cs`, `RasterReader.Decode.cs`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RASTER_TGA_HEADER_LEN: usize = 18;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RASTER_TGA_TAG_TAIL: usize = 14;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RASTER_PLT_ROW_BYTES: usize = 1024;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RASTER_PLT_MAX_LAYERS: i32 = 15;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RASTER_LOG_CAP: i64 = 8;

/// `RasterReader` TGA post-classify reason codes.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RASTER_POST_OK: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RASTER_POST_NO_PIXELS: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RASTER_POST_ID_OVERRUN: u8 = 2;

/// `RasterReader` PrepareTga refusal codes.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RASTER_PREP_OK: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RASTER_PREP_NOT_PIXELS: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RASTER_PREP_BEYOND_NOT_OWNED: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RASTER_PREP_BAD_PX: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RASTER_PREP_EMPTY_OR_OVERFLOW: u8 = 4;

/// `RasterReader` PLT validation error codes.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RASTER_PLT_OK: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RASTER_PLT_BAD_DIMS: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RASTER_PLT_BAD_LAYERS: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RASTER_PLT_NEG_ROW: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RASTER_PLT_ROW_OOB: u8 = 4;

/// `ModelLoad.Objects` constants (`ModelLoad.Objects.cs`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OBJ_PLAIN_STRIDE: i32 = 30;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OBJ_PLAIN_APP_AT: i32 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OBJ_TYPED_STRIDE: i32 = 37;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OBJ_TYPED_APP_AT: i32 = 5;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OBJ_COUNT_BYTES: u32 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OBJ_MAX_RECORDS: u32 = 20_000;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OBJ_STAND_DOWN_LOG_CAP: i32 = 4;

/// Track step outcomes shared by `ModelLoad.Objects` and `ModelLoad.Tiles`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TRACK_MISMATCH: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TRACK_CONTINUE: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TRACK_COMPLETE: u8 = 2;

/// `ModelLoad.Tiles` constants (`ModelLoad.Tiles.cs`, `ModelLoad.AreaKey.cs`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TILE_INTS: u32 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TILE_FLAG_MASK: u32 = 0xFF;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_TILE_RECORDS: usize = 65_536;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FNV1A_SEED: u64 = 14695981039346656037;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FNV1A_PRIME: u64 = 1099511628211;

// ===========================================================================
// C-ABI Structs
// ===========================================================================

/// Trimmed line span returned by `mdl_next_line`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct MdlLineSpan {
    pub start: usize,
    pub end: usize,
    pub next_at: usize,
    pub dropped: u8,
    pub _pad: [u8; 7],
}

/// Word span returned by `mdl_word_at` and `mdl_scan_word`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct MdlWordSpan {
    pub start: usize,
    pub end: usize,
    pub found: u8,
    pub _pad: [u8; 7],
}

/// Integer scan result returned by `mdl_scan_int`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct MdlIntScan {
    pub value: i32,
    pub matched: u8,
    pub _pad: [u8; 3],
    pub next_at: usize,
}

/// Element cap outcome returned by `mdl_cap_elements`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct MdlCapResult {
    pub count: i32,
    pub clamped: u8,
    pub _pad: [u8; 3],
}

/// Parsed 160-bit `CachePack.PackKey` from 40 SHA-1 hex digits.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct NwSyncPackKey {
    pub a: u64,
    pub b: u64,
    pub c: u32,
    pub ok: u8,
    pub _pad: [u8; 3],
}

/// Validated NSYC + zstd framing header returned by `nwsync_validate_nsyc_header`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct NsycFrameInfo {
    pub err: u8,
    pub _pad: [u8; 3],
    pub magic: u32,
    pub version: u32,
    pub provider: u32,
    pub plain_size: u32,
    pub zstd_tag: u32,
    pub zstd_dict: u32,
    pub frame_offset: usize,
    pub frame_len: usize,
}

/// Parsed `.mtr` extra texture line span (`texture11..14 <resref>`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct MtrExtraSlotParse {
    pub matched: u8,
    pub slot_idx: u8,
    pub _pad: [u8; 2],
    pub slot_num: u32,
    pub name_start: usize,
    pub name_len: usize,
}

/// Parsed `.mtr` CX parameter line (`parameter int CxSnowCover|CxRainWetness <val>`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct MtrParamParse {
    pub kind: u8,
    pub _pad: [u8; 3],
    pub value: i32,
}

/// PLT composite input validation result returned by `raster_validate_plt_inputs`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct RasterPltCheck {
    pub ok: u8,
    pub err: u8,
    pub _pad: [u8; 2],
    pub pixel_count: i32,
    pub palette_bytes: i32,
    pub bad_layer_idx: i32,
    pub bad_row: i32,
    pub _pad2: i32,
}

/// Static-placeable shape match result (`ModelLoad.Shape`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct ObjShapeResult {
    pub ok: u8,
    pub _pad: [u8; 3],
    pub rec0: u32,
    pub count: u32,
    pub _pad2: u32,
}

/// Static-placeable read-ahead state (`ModelLoad.Objects.cs`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct ObjBlockState {
    pub rec0: u32,
    pub count: u32,
    pub stride: i32,
    pub appearance_at: i32,
    pub seen: i32,
    pub peeked: u8,
    pub block_off: u8,
    pub _pad: [u8; 2],
    pub stood: i32,
}

/// Tile walk outcome (`ModelLoad.Tiles.cs`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct TileWalkOutcome {
    pub ok: u8,
    pub _pad: [u8; 7],
    pub fold: u64,
}

/// Tile read-ahead state (`ModelLoad.Tiles.cs`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct TileBlockState {
    pub total: i32,
    pub seen: i32,
    pub peeked: u8,
    pub block_off: u8,
    pub _pad: [u8; 2],
    pub stood: i32,
}

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExMdlLineSpan(MdlLineSpan);

    #[verifier::external_type_specification]
    pub struct ExMdlWordSpan(MdlWordSpan);

    #[verifier::external_type_specification]
    pub struct ExMdlIntScan(MdlIntScan);

    #[verifier::external_type_specification]
    pub struct ExMdlCapResult(MdlCapResult);

    #[verifier::external_type_specification]
    pub struct ExNwSyncPackKey(NwSyncPackKey);

    #[verifier::external_type_specification]
    pub struct ExNsycFrameInfo(NsycFrameInfo);

    #[verifier::external_type_specification]
    pub struct ExMtrExtraSlotParse(MtrExtraSlotParse);

    #[verifier::external_type_specification]
    pub struct ExMtrParamParse(MtrParamParse);

    #[verifier::external_type_specification]
    pub struct ExRasterPltCheck(RasterPltCheck);

    #[verifier::external_type_specification]
    pub struct ExObjShapeResult(ObjShapeResult);

    #[verifier::external_type_specification]
    pub struct ExObjBlockState(ObjBlockState);

    #[verifier::external_type_specification]
    pub struct ExTileWalkOutcome(TileWalkOutcome);

    #[verifier::external_type_specification]
    pub struct ExTileBlockState(TileBlockState);

    pub open spec fn spec_ascii_lower(c: u8) -> u8 {
        if c >= b'A' && c <= b'Z' { (c + 32) as u8 } else { c }
    }

    pub open spec fn spec_is_sep(c: u8) -> bool {
        c == 0u8 || c == b'\t' || c == b'\n' || c == b'\r' || c == b' '
    }

    pub open spec fn spec_is_space(c: u8) -> bool {
        c == b' ' || (c >= 0x09u8 && c <= 0x0du8)
    }

    pub open spec fn spec_is_hex(c: u8) -> bool {
        (c >= b'0' && c <= b'9')
            || (c >= b'a' && c <= b'f')
            || (c >= b'A' && c <= b'F')
    }
}

// ===========================================================================
// Shared Byte & Bit Helpers (Verus-verified)
// ===========================================================================

#[cfg(verus_keep_ghost)]
verus! {
    pub open spec fn spec_u16_le(b: Seq<u8>, off: int) -> u16 {
        (b[off] as u16) | ((b[off + 1] as u16) << 8u16)
    }

    pub open spec fn spec_u32_le(b: Seq<u8>, off: int) -> u32 {
        (b[off] as u32)
            | ((b[off + 1] as u32) << 8u32)
            | ((b[off + 2] as u32) << 16u32)
            | ((b[off + 3] as u32) << 24u32)
    }

    pub open spec fn spec_i32_le(b: Seq<u8>, off: int) -> i32 {
        spec_u32_le(b, off) as i32
    }

    pub open spec fn spec_child_less(
        a: i32,
        b: i32,
        is_mesh: Seq<u8>,
        trans_hint: Seq<i32>,
    ) -> bool {
        let ma = a >= 0 && (a as int) < is_mesh.len() && is_mesh[a as int] != 0;
        let mb = b >= 0 && (b as int) < is_mesh.len() && is_mesh[b as int] != 0;
        if !ma && !mb {
            false
        } else if ma {
            mb && trans_hint[a as int] < trans_hint[b as int]
        } else {
            true
        }
    }

    pub open spec fn spec_is_path_sep(c: u8) -> bool {
        c == b'/' || c == b'\\'
    }

    pub open spec fn spec_no_dotdot_segment(path: Seq<u8>) -> bool {
        forall|s: int|
            0 <= s && s + 2 <= path.len()
            && (s == 0 || spec_is_path_sep(path[s - 1]))
            && (s + 2 == path.len() || spec_is_path_sep(path[s + 2]))
            ==> !(#[trigger] path[s] == b'.' && path[s + 1] == b'.')
    }

    pub open spec fn spec_cut_count(orig: Seq<i32>, cur: Seq<i32>, upto: int) -> int
        decreases upto
    {
        if upto <= 0 {
            0
        } else {
            let prev = spec_cut_count(orig, cur, upto - 1);
            if orig[upto - 1] != -1 && cur[upto - 1] == -1 {
                prev + 1
            } else {
                prev
            }
        }
    }

    proof fn lemma_cut_count_bounds(orig: Seq<i32>, cur: Seq<i32>, upto: int)
        requires
            0 <= upto <= orig.len(),
            orig.len() == cur.len(),
        ensures
            0 <= spec_cut_count(orig, cur, upto) <= upto,
        decreases upto
    {
        if upto > 0 {
            lemma_cut_count_bounds(orig, cur, upto - 1);
        }
    }

    proof fn lemma_cut_count_eq_init(orig: Seq<i32>, upto: int)
        requires
            0 <= upto <= orig.len(),
        ensures
            spec_cut_count(orig, orig, upto) == 0,
        decreases upto
    {
        if upto > 0 {
            lemma_cut_count_eq_init(orig, upto - 1);
        }
    }

    proof fn lemma_cut_count_update_to_neg1(orig: Seq<i32>, cur: Seq<i32>, idx: int, upto: int)
        requires
            0 <= idx < upto <= orig.len(),
            orig.len() == cur.len(),
            orig[idx] != -1,
            cur[idx] != -1,
        ensures
            spec_cut_count(orig, cur.update(idx, -1i32), upto)
                == spec_cut_count(orig, cur, upto) + 1,
        decreases upto
    {
        if upto - 1 == idx {
            lemma_cut_count_prefix_same(orig, cur, cur.update(idx, -1i32), idx);
        } else {
            lemma_cut_count_update_to_neg1(orig, cur, idx, upto - 1);
        }
    }

    proof fn lemma_cut_count_prefix_same(orig: Seq<i32>, a: Seq<i32>, b: Seq<i32>, upto: int)
        requires
            0 <= upto <= orig.len(),
            orig.len() == a.len(),
            orig.len() == b.len(),
            forall|k: int| 0 <= k < upto ==> a[k] == b[k],
        ensures
            spec_cut_count(orig, a, upto) == spec_cut_count(orig, b, upto),
        decreases upto
    {
        if upto > 0 {
            lemma_cut_count_prefix_same(orig, a, b, upto - 1);
        }
    }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        off + 2 <= b.len(),
    ensures
        r == spec_u16_le(b@, off as int),
))]
fn read_u16_le(b: &[u8], off: usize) -> u16 {
    (b[off] as u16) | ((b[off + 1] as u16) << 8)
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        off + 4 <= b.len(),
    ensures
        r == spec_u32_le(b@, off as int),
))]
fn read_u32_le(b: &[u8], off: usize) -> u32 {
    (b[off] as u32)
        | ((b[off + 1] as u32) << 8)
        | ((b[off + 2] as u32) << 16)
        | ((b[off + 3] as u32) << 24)
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        off + 4 <= b.len(),
    ensures
        r == spec_i32_le(b@, off as int),
))]
fn read_i32_le(b: &[u8], off: usize) -> i32 {
    read_u32_le(b, off) as i32
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <= 8,
))]
fn popcount_u8(x: u8) -> u32 {
    let mut c: u32 = 0;
    let mut bit: u32 = 0;
    while bit < 8 {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                bit <= 8,
                c <= bit,
            ]);
            verus_builtin::decreases(8 - bit);
        });
        if ((x >> bit) & 1) != 0 {
            c += 1;
        }
        bit += 1;
    }
    c
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
fn fnv1a_fold(h: u64, v: i64) -> u64 {
    (h ^ (v as u64)).wrapping_mul(FNV1A_PRIME)
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        at <= limit && limit <= s.len(),
    ensures
        r ==> limit - at >= 3,
))]
fn icase_at_3(s: &[u8], at: usize, limit: usize, c0: u8, c1: u8, c2: u8) -> bool {
    limit - at >= 3
        && mdl_ascii_lower(s[at]) == c0
        && mdl_ascii_lower(s[at + 1]) == c1
        && mdl_ascii_lower(s[at + 2]) == c2
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        at <= limit && limit <= s.len(),
    ensures
        r ==> limit - at >= 4,
))]
fn icase_at_4(s: &[u8], at: usize, limit: usize, c0: u8, c1: u8, c2: u8, c3: u8) -> bool {
    limit - at >= 4
        && mdl_ascii_lower(s[at]) == c0
        && mdl_ascii_lower(s[at + 1]) == c1
        && mdl_ascii_lower(s[at + 2]) == c2
        && mdl_ascii_lower(s[at + 3]) == c3
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        at <= limit && limit <= s.len(),
    ensures
        r ==> limit - at >= 5,
))]
fn icase_at_5(s: &[u8], at: usize, limit: usize, c0: u8, c1: u8, c2: u8, c3: u8, c4: u8) -> bool {
    limit - at >= 5
        && mdl_ascii_lower(s[at]) == c0
        && mdl_ascii_lower(s[at + 1]) == c1
        && mdl_ascii_lower(s[at + 2]) == c2
        && mdl_ascii_lower(s[at + 3]) == c3
        && mdl_ascii_lower(s[at + 4]) == c4
}

// ===========================================================================
// 1. MdlTokens (`managed/Alloy/Mdl/MdlTokens.cs`) -- Verus-verified
// ===========================================================================

/// Separators `firstword` stops on: NUL, tab, LF, CR, space.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == spec_is_sep(c),
))]
pub const fn mdl_is_sep(c: u8) -> bool {
    c == 0 || c == b'\t' || c == b'\n' || c == b'\r' || c == b' '
}

/// Whitespace `sscanf` skips before a conversion and `%s` stops on.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == spec_is_space(c),
))]
pub const fn mdl_is_space(c: u8) -> bool {
    c == b' ' || (c >= 0x09 && c <= 0x0d)
}

/// ASCII lowercase conversion (`'A'..='Z'` -> `'a'..='z'`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == spec_ascii_lower(c),
))]
pub const fn mdl_ascii_lower(c: u8) -> u8 {
    if c >= b'A' && c <= b'Z' {
        c + 32
    } else {
        c
    }
}

/// Length up to the first NUL byte, or `s.len()` when no NUL is present (`MdlTok.Cstr`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <= s.len(),
        forall|k: int| 0 <= k < r as int ==> s@[k] != 0u8,
        r < s.len() ==> s@[r as int] == 0u8,
))]
pub fn mdl_cstr_len(s: &[u8]) -> usize {
    let n = s.len();
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n == s.len(),
                forall|k: int| 0 <= k < i as int ==> s@[k] != 0u8,
            ]);
            verus_builtin::decreases(n - i);
        });
        if s[i] == 0 {
            return i;
        }
        i += 1;
    }
    n
}

/// Next line of `data` from `at`, trimmed as `dofile` trims it (`MdlTok.NextLine`).
/// Safe for arbitrary `at` (clamped at `data.len()`). Strictly advances `next_at` whenever `at < data.len()`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.next_at <= data.len(),
        at < data.len() ==> r.next_at > at,
        r.start <= r.end && r.end <= data.len(),
        r.dropped == 0 ==> (r.start < r.end && data@[r.start as int] != b'#'),
))]
pub fn mdl_next_line(data: &[u8], at: usize) -> MdlLineSpan {
    let n = data.len();
    if at >= n {
        return MdlLineSpan {
            start: n,
            end: n,
            next_at: n,
            dropped: 1,
            _pad: [0; 7],
        };
    }
    let mut start = at;
    let mut end = start;
    while end < n && data[end] != b'\n' && data[end] != b'\r' {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                at <= end && end <= n,
                n == data.len(),
                start == at,
            ]);
            verus_builtin::decreases(n - end);
        });
        end += 1;
    }
    let mut after = end;
    while after < n && data[after] == b'\r' {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                end <= after && after <= n,
                n == data.len(),
                after > end || after == end,
            ]);
            verus_builtin::decreases(n - after);
        });
        after += 1;
    }
    if after < n && data[after] == b'\n' {
        after += 1;
    }
    while start < end && (data[start] == b' ' || data[start] == b'\t') {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                at <= start && start <= end && end <= n,
                n == data.len(),
            ]);
            verus_builtin::decreases(end - start);
        });
        start += 1;
    }
    while end > start && mdl_is_space(data[end - 1]) {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                start <= end && end <= n,
                n == data.len(),
            ]);
            verus_builtin::decreases(end - start);
        });
        end -= 1;
    }
    if start >= end || data[start] == b'#' {
        MdlLineSpan {
            start: end,
            end,
            next_at: after,
            dropped: 1,
            _pad: [0; 7],
        }
    } else {
        MdlLineSpan {
            start,
            end,
            next_at: after,
            dropped: 0,
            _pad: [0; 7],
        }
    }
}

/// End index of the line's first word (`MdlTok.First`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <= line.len(),
        forall|k: int| 0 <= k < r as int ==> !spec_is_sep(line@[k]),
))]
pub fn mdl_first_word_end(line: &[u8]) -> usize {
    let n = line.len();
    let mut i: usize = 0;
    while i < n && !mdl_is_sep(line[i]) {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n == line.len(),
                forall|k: int| 0 <= k < i as int ==> !spec_is_sep(line@[k]),
            ]);
            verus_builtin::decreases(n - i);
        });
        i += 1;
    }
    i
}

/// Leading spaces and tabs skipped (`MdlAscii.Skip` / `MaterialExtraSlots.SkipBlanks`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <= s.len(),
))]
pub fn mdl_skip_blanks(s: &[u8]) -> usize {
    let n = s.len();
    let mut i: usize = 0;
    while i < n && (s[i] == b' ' || s[i] == b'\t') {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n == s.len(),
            ]);
            verus_builtin::decreases(n - i);
        });
        i += 1;
    }
    i
}

/// Case-insensitive ASCII equality (`MdlTok.Is` / `strcasecmp`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(eq =>
    ensures
        eq <==> (a.len() == b.len()
            && forall|k: int| 0 <= k < a.len() as int ==> spec_ascii_lower(a@[k]) == spec_ascii_lower(b@[k])),
))]
pub fn mdl_eq_ascii_icase(a: &[u8], b: &[u8]) -> bool {
    let n = a.len();
    if n != b.len() {
        return false;
    }
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n == a.len(),
                n == b.len(),
                forall|k: int| 0 <= k < i as int ==> spec_ascii_lower(a@[k]) == spec_ascii_lower(b@[k]),
            ]);
            verus_builtin::decreases(n - i);
        });
        if mdl_ascii_lower(a[i]) != mdl_ascii_lower(b[i]) {
            return false;
        }
        i += 1;
    }
    true
}

/// Exact case-sensitive prefix match (`MdlAscii.Starts`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        ok ==> prefix.len() <= s.len(),
        ok <==> (prefix.len() <= s.len()
            && forall|k: int| 0 <= k < prefix.len() as int ==> s@[k] == prefix@[k]),
))]
pub fn mdl_starts_with_exact(s: &[u8], prefix: &[u8]) -> bool {
    let plen = prefix.len();
    if s.len() < plen {
        return false;
    }
    let mut i: usize = 0;
    while i < plen {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= plen,
                plen == prefix.len(),
                plen <= s.len(),
                forall|k: int| 0 <= k < i as int ==> s@[k] == prefix@[k],
            ]);
            verus_builtin::decreases(plen - i);
        });
        if s[i] != prefix[i] {
            return false;
        }
        i += 1;
    }
    true
}

/// Exact case-sensitive equality (`MdlAscii.Eq`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        ok <==> (a.len() == b.len() && forall|k: int| 0 <= k < a.len() as int ==> a@[k] == b@[k]),
))]
pub fn mdl_eq_exact(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && mdl_starts_with_exact(a, b)
}

/// Scan one `%s` whitespace-delimited word from `s` starting at `at` (stopping at NUL).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.start <= r.end && r.end <= s.len(),
        r.found != 0 ==> (r.start < r.end && r.start >= at),
))]
pub fn mdl_scan_word(s: &[u8], at: usize) -> MdlWordSpan {
    let limit = mdl_cstr_len(s);
    if at >= limit {
        return MdlWordSpan {
            start: limit,
            end: limit,
            found: 0,
            _pad: [0; 7],
        };
    }
    let mut cur = at;
    while cur < limit && mdl_is_space(s[cur]) {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                at <= cur && cur <= limit && limit <= s.len(),
            ]);
            verus_builtin::decreases(limit - cur);
        });
        cur += 1;
    }
    let start = cur;
    while cur < limit && !mdl_is_space(s[cur]) {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                at <= start && start <= cur && cur <= limit && limit <= s.len(),
            ]);
            verus_builtin::decreases(limit - cur);
        });
        cur += 1;
    }
    if cur == start {
        MdlWordSpan {
            start: cur,
            end: cur,
            found: 0,
            _pad: [0; 7],
        }
    } else {
        MdlWordSpan {
            start,
            end: cur,
            found: 1,
            _pad: [0; 7],
        }
    }
}

/// 0-based whitespace-delimited word of `s` (NUL-bounded; negative `idx` returns not-found).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        idx < 0 ==> r.found == 0,
        r.start <= r.end && r.end <= s.len(),
        r.found != 0 ==> r.start < r.end,
))]
pub fn mdl_word_at(s: &[u8], idx: i32) -> MdlWordSpan {
    if idx < 0 {
        return MdlWordSpan {
            start: 0,
            end: 0,
            found: 0,
            _pad: [0; 7],
        };
    }
    let limit = mdl_cstr_len(s);
    let mut at: usize = 0;
    let mut rem: i32 = idx;
    while at < limit {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                idx >= 0,
                at <= limit && limit <= s.len(),
                rem >= 0,
            ]);
            verus_builtin::decreases(limit - at);
        });
        #[cfg(verus_keep_ghost)]
        let start_at = at;
        while at < limit && mdl_is_space(s[at]) {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    start_at <= at && at <= limit && limit <= s.len(),
                ]);
                verus_builtin::decreases(limit - at);
            });
            at += 1;
        }
        if at >= limit {
            break;
        }
        let start = at;
        at += 1;
        while at < limit && !mdl_is_space(s[at]) {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    start_at <= start && start < at && at <= limit && limit <= s.len(),
                ]);
                verus_builtin::decreases(limit - at);
            });
            at += 1;
        }
        if rem == 0 {
            return MdlWordSpan {
                start,
                end: at,
                found: 1,
                _pad: [0; 7],
            };
        }
        rem -= 1;
    }
    MdlWordSpan {
        start: 0,
        end: 0,
        found: 0,
        _pad: [0; 7],
    }
}

/// Count whitespace-separated words before the first NUL (`MdlTok.Words`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(count =>
    ensures
        count <= s.len(),
))]
pub fn mdl_count_words(s: &[u8]) -> usize {
    let limit = mdl_cstr_len(s);
    let mut at: usize = 0;
    let mut count: usize = 0;
    while at < limit {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                at <= limit && limit <= s.len(),
                count <= at,
            ]);
            verus_builtin::decreases(limit - at);
        });
        #[cfg(verus_keep_ghost)]
        let start_at = at;
        while at < limit && mdl_is_space(s[at]) {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    start_at <= at && at <= limit && limit <= s.len(),
                    count <= at,
                ]);
                verus_builtin::decreases(limit - at);
            });
            at += 1;
        }
        if at >= limit {
            break;
        }
        #[cfg(verus_keep_ghost)]
        let start = at;
        at += 1;
        while at < limit && !mdl_is_space(s[at]) {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    start_at <= start && start < at && at <= limit && limit <= s.len(),
                    count <= start,
                ]);
                verus_builtin::decreases(limit - at);
            });
            at += 1;
        }
        count += 1;
    }
    count
}

/// Scan one `%d` signed 32-bit integer at `at` (NUL-bounded, saturating on overflow to `i32::MIN`/`i32::MAX`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.next_at <= s.len(),
        r.matched == 0 ==> r.value == old_val,
        (at <= s.len() && r.matched != 0) ==> r.next_at > at,
))]
pub fn mdl_scan_int(s: &[u8], at: usize, old_val: i32) -> MdlIntScan {
    let limit = mdl_cstr_len(s);
    if at >= limit {
        return MdlIntScan {
            value: old_val,
            matched: 0,
            _pad: [0; 3],
            next_at: if at <= s.len() { at } else { s.len() },
        };
    }
    let mut i = at;
    while i < limit && mdl_is_space(s[i]) {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                at <= i && i <= limit && limit <= s.len(),
            ]);
            verus_builtin::decreases(limit - i);
        });
        i += 1;
    }
    let mut neg = false;
    if i < limit && (s[i] == b'+' || s[i] == b'-') {
        neg = s[i] == b'-';
        i += 1;
    }
    let digits_start = i;
    let mut acc: u64 = 0;
    let max_mag: u64 = if neg { 2_147_483_648u64 } else { 2_147_483_647u64 };
    while i < limit && s[i] >= b'0' && s[i] <= b'9' {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                at <= digits_start && digits_start <= i && i <= limit && limit <= s.len(),
                acc <= max_mag,
                max_mag <= 2_147_483_648u64,
            ]);
            verus_builtin::decreases(limit - i);
        });
        let d = (s[i] - b'0') as u64;
        if acc < max_mag {
            let next = acc * 10 + d;
            acc = if next > max_mag { max_mag } else { next };
        }
        i += 1;
    }
    if i == digits_start {
        return MdlIntScan {
            value: old_val,
            matched: 0,
            _pad: [0; 3],
            next_at: at,
        };
    }
    let value: i32 = if neg {
        if acc >= 2_147_483_648u64 {
            i32::MIN
        } else {
            -(acc as i32)
        }
    } else {
        acc as i32
    };
    MdlIntScan {
        value,
        matched: 1,
        _pad: [0; 3],
        next_at: i,
    }
}

/// `MdlTok.Int(s, old)`: `%d`, else case-insensitive `"true"` -> `1` / `"false"` -> `0`, else `old`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        s.len() == 0 ==> r == old_val,
))]
pub fn mdl_parse_int_or_bool(s: &[u8], old_val: i32) -> i32 {
    let sc = mdl_scan_int(s, 0, old_val);
    if sc.matched != 0 {
        return sc.value;
    }
    let w = mdl_word_at(s, 0);
    if w.found == 0 {
        return old_val;
    }
    let wlen = w.end - w.start;
    if wlen == 4 && icase_at_4(s, w.start, w.end, b't', b'r', b'u', b'e') {
        1
    } else if wlen == 5 && icase_at_5(s, w.start, w.end, b'f', b'a', b'l', b's', b'e') {
        0
    } else {
        old_val
    }
}

/// `MdlTok.Bool(s, old)`: strictly `"true"`, `"1"`, `"false"`, `"0"` (case-insensitive whole word).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        s.len() == 0 ==> r == old_val,
))]
pub fn mdl_parse_bool(s: &[u8], old_val: bool) -> bool {
    let w = mdl_word_at(s, 0);
    if w.found == 0 {
        return old_val;
    }
    let wlen = w.end - w.start;
    if (wlen == 4 && icase_at_4(s, w.start, w.end, b't', b'r', b'u', b'e'))
        || (wlen == 1 && s[w.start] == b'1')
    {
        true
    } else if (wlen == 5 && icase_at_5(s, w.start, w.end, b'f', b'a', b'l', b's', b'e'))
        || (wlen == 1 && s[w.start] == b'0')
    {
        false
    } else {
        old_val
    }
}

/// Longest `strtof`-compatible float prefix end from `at` (NUL-bounded, overflow-free `MdlTok.FloatEnd`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(end =>
    ensures
        end <= s.len(),
        at <= s.len() ==> (at <= end && end <= s.len()),
))]
pub fn mdl_float_prefix_end(s: &[u8], at: usize) -> usize {
    let limit = mdl_cstr_len(s);
    if at >= limit {
        return if at <= s.len() { at } else { s.len() };
    }
    let mut i = at;
    if i < limit && (s[i] == b'+' || s[i] == b'-') {
        i += 1;
    }
    if limit - i >= 8
        && icase_at_4(s, i, limit, b'i', b'n', b'f', b'i')
        && icase_at_4(s, i + 4, limit, b'n', b'i', b't', b'y')
    {
        return i + 8;
    }
    if icase_at_3(s, i, limit, b'i', b'n', b'f') {
        return i + 3;
    }
    if icase_at_3(s, i, limit, b'n', b'a', b'n') {
        return i + 3;
    }
    let mut int_digits: usize = 0;
    while i < limit && s[i] >= b'0' && s[i] <= b'9' {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                at <= i && i <= limit && limit <= s.len(),
                int_digits <= i - at,
            ]);
            verus_builtin::decreases(limit - i);
        });
        i += 1;
        int_digits += 1;
    }
    let mut frac_digits: usize = 0;
    if i < limit && s[i] == b'.' {
        let dot = i;
        i += 1;
        while i < limit && s[i] >= b'0' && s[i] <= b'9' {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    at <= dot && dot < i && i <= limit && limit <= s.len(),
                    frac_digits <= i - dot,
                ]);
                verus_builtin::decreases(limit - i);
            });
            i += 1;
            frac_digits += 1;
        }
        if int_digits == 0 && frac_digits == 0 {
            i = dot;
        }
    }
    if int_digits == 0 && frac_digits == 0 {
        return at;
    }
    let mut mantissa = i;
    if i < limit && (s[i] == b'e' || s[i] == b'E') {
        i += 1;
        if i < limit && (s[i] == b'+' || s[i] == b'-') {
            i += 1;
        }
        let mut exp_digits: usize = 0;
        while i < limit && s[i] >= b'0' && s[i] <= b'9' {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    at <= mantissa && mantissa < i && i <= limit && limit <= s.len(),
                    exp_digits <= i - mantissa,
                ]);
                verus_builtin::decreases(limit - i);
            });
            i += 1;
            exp_digits += 1;
        }
        if exp_digits != 0 {
            mantissa = i;
        }
    }
    mantissa
}

/// Classify a node-type keyword (`MdlAscii.TypeOf`), returning a `NodeKind` ordinal (`0..=9`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(k =>
    ensures
        k <= MDL_NODE_AABB,
))]
pub fn mdl_classify_node_kind(w: &[u8]) -> u8 {
    let n = w.len();
    if n == 6
        && mdl_ascii_lower(w[0]) == b'c'
        && mdl_ascii_lower(w[1]) == b'a'
        && mdl_ascii_lower(w[2]) == b'm'
        && mdl_ascii_lower(w[3]) == b'e'
        && mdl_ascii_lower(w[4]) == b'r'
        && mdl_ascii_lower(w[5]) == b'a'
    {
        MDL_NODE_CAMERA
    } else if n == 7
        && mdl_ascii_lower(w[0]) == b'e'
        && mdl_ascii_lower(w[1]) == b'm'
        && mdl_ascii_lower(w[2]) == b'i'
        && mdl_ascii_lower(w[3]) == b't'
        && mdl_ascii_lower(w[4]) == b't'
        && mdl_ascii_lower(w[5]) == b'e'
        && mdl_ascii_lower(w[6]) == b'r'
    {
        MDL_NODE_EMITTER
    } else if n == 5 && icase_at_5(w, 0, n, b'l', b'i', b'g', b'h', b't') {
        MDL_NODE_LIGHT
    } else if n == 7
        && icase_at_3(w, 0, n, b't', b'r', b'i')
        && icase_at_4(w, 3, n, b'm', b'e', b's', b'h')
    {
        MDL_NODE_TRIMESH
    } else if n == 8
        && icase_at_4(w, 0, n, b'a', b'n', b'i', b'm')
        && icase_at_4(w, 4, n, b'm', b'e', b's', b'h')
    {
        MDL_NODE_ANIMMESH
    } else if n == 10
        && icase_at_3(w, 0, n, b'd', b'a', b'n')
        && icase_at_3(w, 3, n, b'g', b'l', b'y')
        && icase_at_4(w, 6, n, b'm', b'e', b's', b'h')
    {
        MDL_NODE_DANGLY
    } else if n == 9
        && icase_at_5(w, 0, n, b'r', b'e', b'f', b'e', b'r')
        && icase_at_4(w, 5, n, b'e', b'n', b'c', b'e')
    {
        MDL_NODE_REFERENCE
    } else if n == 4 && icase_at_4(w, 0, n, b'a', b'a', b'b', b'b') {
        MDL_NODE_AABB
    } else if n == 4 && icase_at_4(w, 0, n, b's', b'k', b'i', b'n') {
        MDL_NODE_SKIN
    } else {
        MDL_NODE_DUMMY
    }
}

/// Classify a `classification` argument (`MdlAscii.Command`: tile=2, character=4, effect(s)=1, door=8).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(c =>
    ensures
        c == 0 || c == 1 || c == 2 || c == 4 || c == 8,
))]
pub fn mdl_classify_model_type(args: &[u8]) -> u8 {
    let n = args.len();
    if n == 4 && icase_at_4(args, 0, n, b't', b'i', b'l', b'e') {
        2
    } else if n == 9
        && icase_at_5(args, 0, n, b'c', b'h', b'a', b'r', b'a')
        && icase_at_4(args, 5, n, b'c', b't', b'e', b'r')
    {
        4
    } else if (n == 6 || (n == 7 && mdl_ascii_lower(args[6]) == b's'))
        && icase_at_3(args, 0, n, b'e', b'f', b'f')
        && icase_at_3(args, 3, n, b'e', b'c', b't')
    {
        1
    } else if n == 4 && icase_at_4(args, 0, n, b'd', b'o', b'o', b'r') {
        8
    } else {
        0
    }
}

/// Classify a `renderhint` string (`none`=1, `normalandspecmapped`=2, `normaltangents`=3, else 0).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(id =>
    ensures
        0 <= id && id <= 3,
))]
pub fn mdl_classify_render_hint(w: &[u8]) -> i32 {
    let n = w.len();
    if n == 19
        && icase_at_5(w, 0, n, b'n', b'o', b'r', b'm', b'a')
        && icase_at_4(w, 5, n, b'l', b'a', b'n', b'd')
        && icase_at_5(w, 9, n, b's', b'p', b'e', b'c', b'm')
        && icase_at_5(w, 14, n, b'a', b'p', b'p', b'e', b'd')
    {
        2
    } else if n == 14
        && icase_at_5(w, 0, n, b'n', b'o', b'r', b'm', b'a')
        && icase_at_5(w, 5, n, b'l', b't', b'a', b'n', b'g')
        && icase_at_4(w, 10, n, b'e', b'n', b't', b's')
    {
        3
    } else if n == 4 && icase_at_4(w, 0, n, b'n', b'o', b'n', b'e') {
        1
    } else {
        0
    }
}

/// Classify a case-sensitive top-level `.mdl` command (`MdlAscii.Command`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(cmd_id =>
    ensures
        cmd_id <= MDL_CMD_NEWANIM,
))]
pub fn mdl_classify_top_command(c: &[u8]) -> u8 {
    let n = c.len();
    if n == 8
        && c[0] == b'n' && c[1] == b'e' && c[2] == b'w' && c[3] == b'm'
        && c[4] == b'o' && c[5] == b'd' && c[6] == b'e' && c[7] == b'l'
    {
        MDL_CMD_NEWMODEL
    } else if n == 13
        && c[0] == b's' && c[1] == b'e' && c[2] == b't' && c[3] == b's'
        && c[4] == b'u' && c[5] == b'p' && c[6] == b'e' && c[7] == b'r'
        && c[8] == b'm' && c[9] == b'o' && c[10] == b'd' && c[11] == b'e' && c[12] == b'l'
    {
        MDL_CMD_SETSUPERMODEL
    } else if n == 14
        && c[0] == b'c' && c[1] == b'l' && c[2] == b'a' && c[3] == b's'
        && c[4] == b's' && c[5] == b'i' && c[6] == b'f' && c[7] == b'i'
        && c[8] == b'c' && c[9] == b'a' && c[10] == b't' && c[11] == b'i'
        && c[12] == b'o' && c[13] == b'n'
    {
        MDL_CMD_CLASSIFICATION
    } else if n == 17
        && c[0] == b's' && c[1] == b'e' && c[2] == b't' && c[3] == b'a'
        && c[4] == b'n' && c[5] == b'i' && c[6] == b'm' && c[7] == b'a'
        && c[8] == b't' && c[9] == b'i' && c[10] == b'o' && c[11] == b'n'
        && c[12] == b's' && c[13] == b'c' && c[14] == b'a' && c[15] == b'l' && c[16] == b'e'
    {
        MDL_CMD_SETANIMATIONSCALE
    } else if n == 9
        && c[0] == b'i' && c[1] == b'g' && c[2] == b'n' && c[3] == b'o'
        && c[4] == b'r' && c[5] == b'e' && c[6] == b'f' && c[7] == b'o' && c[8] == b'g'
    {
        MDL_CMD_IGNOREFOG
    } else if n == 14
        && c[0] == b'b' && c[1] == b'e' && c[2] == b'g' && c[3] == b'i'
        && c[4] == b'n' && c[5] == b'm' && c[6] == b'o' && c[7] == b'd'
        && c[8] == b'e' && c[9] == b'l' && c[10] == b'g' && c[11] == b'e'
        && c[12] == b'o' && c[13] == b'm'
    {
        MDL_CMD_BEGINMODELGEOM
    } else if n == 17
        && c[0] == b'b' && c[1] == b'e' && c[2] == b'g' && c[3] == b'i'
        && c[4] == b'n' && c[5] == b'w' && c[6] == b'a' && c[7] == b'l'
        && c[8] == b'k' && c[9] == b'm' && c[10] == b'e' && c[11] == b's'
        && c[12] == b'h' && c[13] == b'g' && c[14] == b'e' && c[15] == b'o' && c[16] == b'm'
    {
        MDL_CMD_BEGINWALKMESHGEOM
    } else if n == 7
        && c[0] == b'n' && c[1] == b'e' && c[2] == b'w' && c[3] == b'a'
        && c[4] == b'n' && c[5] == b'i' && c[6] == b'm'
    {
        MDL_CMD_NEWANIM
    } else {
        MDL_CMD_NONE
    }
}

// ===========================================================================
// 2. MdlAscii & MdlPost Structural Validators, Graph & Geometry Helpers
// ===========================================================================

/// Cap a declared ASCII array count against remaining bytes (`MdlAscii.Cap`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.count >= 0,
        declared <= 0 ==> (r.count == 0 && r.clamped == 0),
        declared > 0 ==> r.count <= declared,
        r.clamped == 0 || r.clamped == 1,
))]
pub fn mdl_cap_elements(
    declared: i32,
    remaining_bytes: usize,
    stride: i32,
    is_blob: bool,
) -> MdlCapResult {
    if declared <= 0 {
        return MdlCapResult {
            count: 0,
            clamped: 0,
            _pad: [0; 3],
        };
    }
    let room = remaining_bytes as u64;
    let eff_stride: u64 = if stride > 1 { stride as u64 } else { 1 };
    let most: u64 = if is_blob {
        room / eff_stride
    } else if room < u64::MAX {
        (room + 1) / 2
    } else {
        u64::MAX / 2
    };
    let dec_u = declared as u64;
    if dec_u <= most {
        MdlCapResult {
            count: declared,
            clamped: 0,
            _pad: [0; 3],
        }
    } else {
        let capped = if most > i32::MAX as u64 {
            i32::MAX
        } else {
            most as i32
        };
        MdlCapResult {
            count: capped,
            clamped: 1,
            _pad: [0; 3],
        }
    }
}

/// Overflow-free check that a raw blob of `count * stride` bytes fits inside `data_len` starting at `at`.
/// Fixes `MdlAscii.Blob` signed `long` wraparound when `n` is near `i64::MAX`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.is_some() ==> (at <= data_len && r.unwrap() <= data_len - at),
        (count < 0 || stride <= 0 || at > data_len) ==> r.is_none(),
))]
pub fn mdl_blob_slice_fits(at: usize, data_len: usize, count: i32, stride: i32) -> Option<usize> {
    if count < 0 || stride <= 0 || at > data_len {
        return None;
    }
    let c = count as u64;
    let s = stride as u64;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((c as int) * (s as int) <= (u64::MAX as int)) by (nonlinear_arith)
            requires 0 <= c <= (i32::MAX as u64), 1 <= s <= (i32::MAX as u64);
    }
    let need = c * s;
    let room = (data_len - at) as u64;
    if need > room || need > i32::MAX as u64 {
        None
    } else {
        Some(need as usize)
    }
}

/// Verify a parsed controller track's width and value array length (`MdlBinary.TrackFits`), overflow-free.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        key_count == 0 ==> ok,
        (key_count > 0 && columns < 0) ==> !ok,
        (key_count > 0 && ctl_type == MDL_CTL_POSITION && columns < 3) ==> !ok,
        (key_count > 0 && ctl_type == MDL_CTL_ORIENTATION && columns < 4) ==> !ok,
))]
pub fn mdl_track_fits(
    ctl_type: i32,
    columns: i32,
    bezier: bool,
    key_count: usize,
    value_count: usize,
) -> bool {
    if key_count == 0 {
        return true;
    }
    if columns < 0 {
        return false;
    }
    let mult: u64 = if bezier { 3 } else { 1 };
    let cols_u = columns as u64;
    let st = cols_u * mult;
    let keys_u = key_count as u64;
    if st > 0 && keys_u > u64::MAX / st {
        return false;
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(st == 0 || (keys_u as int) * (st as int) <= (u64::MAX as int)) by (nonlinear_arith)
            requires st == 0 || (st >= 1 && keys_u <= u64::MAX / st), 0 <= keys_u <= u64::MAX;
    }
    let needed = keys_u * st;
    if (value_count as u64) < needed {
        return false;
    }
    if ctl_type == MDL_CTL_POSITION && columns < 3 {
        return false;
    }
    if ctl_type == MDL_CTL_ORIENTATION && columns < 4 {
        return false;
    }
    true
}

/// Three-color cycle breaker over `parents[0..n]` (`MdlAscii.BreakParentCycles`).
/// Cuts back-edges (and any self-loop or out-of-range parent) to `-1`.
/// Returns the exact number of cut edges (`<= parents.len()`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(cuts =>
    requires
        parents.len() <= i32::MAX as usize,
    ensures
        final(parents).len() == old(parents).len(),
        cuts <= old(parents).len(),
        (cuts as int) == spec_cut_count(old(parents)@, final(parents)@, old(parents).len() as int),
        forall|k: int| 0 <= k < final(parents).len() as int ==>
            final(parents)@[k] == -1
                || (0 <= final(parents)@[k]
                    && (final(parents)@[k] as int) < final(parents).len() as int
                    && (final(parents)@[k] as int) != k),
))]
pub fn mdl_break_parent_cycles(parents: &mut [i32]) -> usize {
    let n = parents.len();
    if n == 0 {
        return 0;
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        lemma_cut_count_eq_init(old(parents)@, n as int);
    }
    let mut cuts: usize = 0;
    let mut idx: usize = 0;
    while idx < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                idx <= n,
                n == parents.len(),
                n == old(parents).len(),
                n <= i32::MAX as usize,
                cuts <= idx,
                (cuts as int) == spec_cut_count(old(parents)@, parents@, n as int),
                forall|k: int| 0 <= k < n as int ==>
                    (parents@[k] == old(parents)@[k] || parents@[k] == -1),
                forall|k: int| 0 <= k < idx as int ==>
                    parents@[k] == -1
                        || (0 <= parents@[k] && (parents@[k] as int) < n as int && (parents@[k] as int) != k),
            ]);
            verus_builtin::decreases(n - idx);
        });
        let p = parents[idx];
        if p < -1 || (p >= 0 && (p as usize) >= n) || (p >= 0 && (p as usize) == idx) {
            #[cfg(verus_keep_ghost)]
            proof! {
                assert(p != -1);
                assert(old(parents)@[idx as int] != -1);
                lemma_cut_count_update_to_neg1(old(parents)@, parents@, idx as int, n as int);
            }
            parents[idx] = -1;
            cuts += 1;
        }
        idx += 1;
    }

    let mut state: Vec<u8> = vec![0u8; n];
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n == parents.len(),
                n == old(parents).len(),
                n <= i32::MAX as usize,
                state.len() == n,
                cuts <= n,
                (cuts as int) == spec_cut_count(old(parents)@, parents@, n as int),
                forall|k: int| 0 <= k < n as int ==>
                    (parents@[k] == old(parents)@[k] || parents@[k] == -1),
                forall|k: int| 0 <= k < n as int ==>
                    parents@[k] == -1
                        || (0 <= parents@[k] && (parents@[k] as int) < n as int && (parents@[k] as int) != k),
            ]);
            verus_builtin::decreases(n - i);
        });
        let mut at: i32 = i as i32;
        let mut steps: usize = 0;
        while at >= 0 && (at as usize) < n && state[at as usize] == 0 && steps <= n {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    n == parents.len(),
                    n == old(parents).len(),
                    n <= i32::MAX as usize,
                    state.len() == n,
                    steps <= n + 1,
                    cuts <= n,
                    (cuts as int) == spec_cut_count(old(parents)@, parents@, n as int),
                    forall|k: int| 0 <= k < n as int ==>
                        (parents@[k] == old(parents)@[k] || parents@[k] == -1),
                    forall|k: int| 0 <= k < n as int ==>
                        parents@[k] == -1
                            || (0 <= parents@[k] && (parents@[k] as int) < n as int && (parents@[k] as int) != k),
                ]);
                verus_builtin::decreases(n + 1 - steps);
            });
            let u = at as usize;
            state[u] = 1;
            let up = parents[u];
            if up >= 0 && (up as usize) < n && state[up as usize] == 1 {
                #[cfg(verus_keep_ghost)]
                proof! {
                    assert(parents@[u as int] != -1);
                    assert(old(parents)@[u as int] != -1);
                    lemma_cut_count_update_to_neg1(old(parents)@, parents@, u as int, n as int);
                    lemma_cut_count_bounds(old(parents)@, parents@.update(u as int, -1i32), n as int);
                }
                parents[u] = -1;
                cuts += 1;
                break;
            }
            at = up;
            steps += 1;
        }
        let mut cur: i32 = i as i32;
        let mut mark_steps: usize = 0;
        while cur >= 0 && (cur as usize) < n && state[cur as usize] == 1 && mark_steps <= n {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    n == parents.len(),
                    n == old(parents).len(),
                    n <= i32::MAX as usize,
                    state.len() == n,
                    mark_steps <= n + 1,
                    cuts <= n,
                    (cuts as int) == spec_cut_count(old(parents)@, parents@, n as int),
                    forall|k: int| 0 <= k < n as int ==>
                        (parents@[k] == old(parents)@[k] || parents@[k] == -1),
                    forall|k: int| 0 <= k < n as int ==>
                        parents@[k] == -1
                            || (0 <= parents@[k] && (parents@[k] as int) < n as int && (parents@[k] as int) != k),
                ]);
                verus_builtin::decreases(n + 1 - mark_steps);
            });
            let u = cur as usize;
            state[u] = 2;
            cur = parents[u];
            mark_steps += 1;
        }
        i += 1;
    }
    cuts
}

/// Scope an animation tree to `root_idx` (`MdlAscii.PruneToAnimRoot`).
/// Marks descendants of `root_idx` in `out_keep`, marks ancestors of `root_idx` in `out_keep` + `out_clear_ctl`,
/// and populates `out_remap[i]` with `-1` or the compacted index `< kept_count`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(kept =>
    requires
        parents.len() <= i32::MAX as usize,
        out_keep.len() == parents.len(),
        out_clear_ctl.len() == parents.len(),
        out_remap.len() == parents.len(),
    ensures
        kept <= parents.len(),
        final(out_keep).len() == parents.len(),
        final(out_clear_ctl).len() == parents.len(),
        final(out_remap).len() == parents.len(),
        forall|k: int| 0 <= k < parents.len() as int ==>
            final(out_remap)@[k] == -1 || (0 <= final(out_remap)@[k] && (final(out_remap)@[k] as int) < kept as int),
))]
pub fn mdl_prune_to_anim_root(
    parents: &[i32],
    root_idx: i32,
    out_keep: &mut [u8],
    out_clear_ctl: &mut [u8],
    out_remap: &mut [i32],
) -> usize {
    let n = parents.len();
    let mut z: usize = 0;
    while z < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                z <= n,
                n == parents.len(),
                n <= i32::MAX as usize,
                out_keep.len() == n,
                out_clear_ctl.len() == n,
                out_remap.len() == n,
            ]);
            verus_builtin::decreases(n - z);
        });
        out_keep[z] = 0;
        out_clear_ctl[z] = 0;
        out_remap[z] = -1;
        z += 1;
    }
    if root_idx < 0 || (root_idx as usize) >= n {
        let mut i: usize = 0;
        while i < n {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    i <= n,
                    n == parents.len(),
                    n <= i32::MAX as usize,
                    out_keep.len() == n,
                    out_clear_ctl.len() == n,
                    out_remap.len() == n,
                    forall|k: int| 0 <= k < i as int ==>
                        out_remap@[k] == -1 || (0 <= out_remap@[k] && (out_remap@[k] as int) < n as int),
                ]);
                verus_builtin::decreases(n - i);
            });
            out_keep[i] = 1;
            out_remap[i] = i as i32;
            i += 1;
        }
        return n;
    }

    let r = root_idx as usize;
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n == parents.len(),
                n <= i32::MAX as usize,
                out_keep.len() == n,
                out_clear_ctl.len() == n,
                out_remap.len() == n,
            ]);
            verus_builtin::decreases(n - i);
        });
        let mut p: i32 = i as i32;
        let mut hops: usize = 0;
        while p >= 0 && (p as usize) < n && hops <= n {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    i < n,
                    hops <= n + 1,
                    n == parents.len(),
                    n <= i32::MAX as usize,
                    out_keep.len() == n,
                ]);
                verus_builtin::decreases(n + 1 - hops);
            });
            if (p as usize) == r {
                out_keep[i] = 1;
                break;
            }
            p = parents[p as usize];
            hops += 1;
        }
        i += 1;
    }

    let mut anc: i32 = parents[r];
    let mut hops: usize = 0;
    while anc >= 0 && (anc as usize) < n && hops <= n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                hops <= n + 1,
                n == parents.len(),
                n <= i32::MAX as usize,
                out_keep.len() == n,
                out_clear_ctl.len() == n,
            ]);
            verus_builtin::decreases(n + 1 - hops);
        });
        let u = anc as usize;
        out_keep[u] = 1;
        out_clear_ctl[u] = 1;
        anc = parents[u];
        hops += 1;
    }

    let mut kept: usize = 0;
    let mut k: usize = 0;
    while k < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                k <= n,
                kept <= k,
                n == parents.len(),
                n <= i32::MAX as usize,
                out_keep.len() == n,
                out_clear_ctl.len() == n,
                out_remap.len() == n,
                forall|j: int| 0 <= j < k as int ==>
                    out_remap@[j] == -1 || (0 <= out_remap@[j] && (out_remap@[j] as int) < kept as int),
            ]);
            verus_builtin::decreases(n - k);
        });
        if out_keep[k] != 0 {
            out_remap[k] = kept as i32;
            kept += 1;
        } else {
            out_remap[k] = -1;
        }
        k += 1;
    }
    kept
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        is_mesh.len() == trans_hint.len(),
    ensures
        r == spec_child_less(a, b, is_mesh@, trans_hint@),
))]
fn child_less(a: i32, b: i32, is_mesh: &[u8], trans_hint: &[i32]) -> bool {
    let ma = a >= 0 && (a as usize) < is_mesh.len() && is_mesh[a as usize] != 0;
    let mb = b >= 0 && (b as usize) < is_mesh.len() && is_mesh[b as usize] != 0;
    if !ma && !mb {
        return false;
    }
    if ma {
        mb && trans_hint[a as usize] < trans_hint[b as usize]
    } else {
        true
    }
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    requires
        i < a.len(),
        is_mesh.len() == trans_hint.len(),
    ensures
        final(a).len() == old(a).len(),
))]
fn guarded_linear_insert(a: &mut [i32], mut i: usize, is_mesh: &[u8], trans_hint: &[i32]) {
    let v = a[i];
    // Guard `i > 0` fixes the C# `MdlAscii.LinearInsert` out-of-bounds crash when introsort hits depth 0.
    while i > 0 && child_less(v, a[i - 1], is_mesh, trans_hint) {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i < a.len(),
                a.len() == old(a).len(),
                is_mesh.len() == trans_hint.len(),
            ]);
            verus_builtin::decreases(i);
        });
        a[i] = a[i - 1];
        i -= 1;
    }
    a[i] = v;
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    requires
        first <= last && last <= a.len(),
        is_mesh.len() == trans_hint.len(),
    ensures
        final(a).len() == old(a).len(),
))]
fn child_insertion_sort(a: &mut [i32], first: usize, last: usize, is_mesh: &[u8], trans_hint: &[i32]) {
    if first >= last {
        return;
    }
    let mut i = first + 1;
    while i < last {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                first < i && i <= last && last <= a.len(),
                a.len() == old(a).len(),
                is_mesh.len() == trans_hint.len(),
            ]);
            verus_builtin::decreases(last - i);
        });
        if child_less(a[i], a[first], is_mesh, trans_hint) {
            let v = a[i];
            let mut j = i;
            while j > first {
                #[cfg(verus_keep_ghost)]
                verus_builtin_macros::verus_proof_expr!({
                    verus_builtin::invariant([
                        first <= j && j <= i && i < last && last <= a.len(),
                        a.len() == old(a).len(),
                    ]);
                    verus_builtin::decreases(j - first);
                });
                a[j] = a[j - 1];
                j -= 1;
            }
            a[first] = v;
        } else {
            guarded_linear_insert(a, i, is_mesh, trans_hint);
        }
        i += 1;
    }
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    requires
        i < a.len(),
        j < a.len(),
    ensures
        final(a).len() == old(a).len(),
))]
fn swap_i32(a: &mut [i32], i: usize, j: usize) {
    let t = a[i];
    a[i] = a[j];
    a[j] = t;
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(cut =>
    requires
        first < last && last - first > 2 && last <= a.len(),
        is_mesh.len() == trans_hint.len(),
    ensures
        final(a).len() == old(a).len(),
        first < cut && cut <= last,
))]
fn child_partition_pivot(
    a: &mut [i32],
    first: usize,
    last: usize,
    is_mesh: &[u8],
    trans_hint: &[i32],
) -> usize {
    let mid = first + (last - first) / 2;
    let ia = first + 1;
    let ib = mid;
    let ic = last - 1;
    if child_less(a[ia], a[ib], is_mesh, trans_hint) {
        if child_less(a[ib], a[ic], is_mesh, trans_hint) {
            swap_i32(a, first, ib);
        } else if child_less(a[ia], a[ic], is_mesh, trans_hint) {
            swap_i32(a, first, ic);
        } else {
            swap_i32(a, first, ia);
        }
    } else if child_less(a[ia], a[ic], is_mesh, trans_hint) {
        swap_i32(a, first, ia);
    } else if child_less(a[ib], a[ic], is_mesh, trans_hint) {
        swap_i32(a, first, ic);
    } else {
        swap_i32(a, first, ib);
    }

    let pivot = first;
    let mut lo = first + 1;
    let mut hi = last;
    while lo < hi {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                pivot == first,
                first < lo && lo <= last,
                first < hi && hi <= last,
                last <= a.len(),
                a.len() == old(a).len(),
                is_mesh.len() == trans_hint.len(),
            ]);
            verus_builtin::decreases(hi - lo);
        });
        #[cfg(verus_keep_ghost)]
        let orig_lo = lo;
        #[cfg(verus_keep_ghost)]
        let orig_hi = hi;
        while lo < hi && child_less(a[lo], a[pivot], is_mesh, trans_hint) {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    pivot == first,
                    orig_lo <= lo && hi == orig_hi,
                    first < lo && lo <= hi && hi <= last && last <= a.len(),
                    first + 1 < hi,
                    a.len() == old(a).len(),
                    is_mesh.len() == trans_hint.len(),
                ]);
                verus_builtin::decreases(hi - lo);
            });
            lo += 1;
        }
        hi -= 1;
        while hi > lo && child_less(a[pivot], a[hi], is_mesh, trans_hint) {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    pivot == first,
                    orig_lo <= lo && hi < orig_hi,
                    first < lo && lo <= last,
                    first < hi && hi < last && last <= a.len(),
                    a.len() == old(a).len(),
                    is_mesh.len() == trans_hint.len(),
                ]);
                verus_builtin::decreases(hi);
            });
            hi -= 1;
        }
        if lo >= hi {
            return lo;
        }
        swap_i32(a, lo, hi);
        lo += 1;
    }
    lo
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    requires
        first <= last && last <= a.len(),
        is_mesh.len() == trans_hint.len(),
    ensures
        final(a).len() == old(a).len(),
    decreases depth_in,
))]
fn child_introsort(
    a: &mut [i32],
    first: usize,
    mut last: usize,
    depth_in: usize,
    is_mesh: &[u8],
    trans_hint: &[i32],
) {
    let mut depth = depth_in;
    while last > first && last - first > MDL_INTROSORT_THRESHOLD {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                depth <= depth_in,
                first <= last && last <= a.len(),
                a.len() == old(a).len(),
                is_mesh.len() == trans_hint.len(),
            ]);
            verus_builtin::decreases(depth);
        });
        if depth == 0 {
            return;
        }
        depth -= 1;
        let cut = child_partition_pivot(a, first, last, is_mesh, trans_hint);
        if cut < last {
            child_introsort(a, cut, last, depth, is_mesh, trans_hint);
        }
        last = cut;
    }
}

/// Floor of `log2(n)` for `n >= 1`, verified in Verus.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(lg =>
    requires
        n >= 1,
    ensures
        lg <= 64,
))]
fn floor_log2_usize(mut n: usize) -> usize {
    let mut lg: usize = 0;
    while n > 1 && lg < 64 {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                n >= 1,
                lg <= 64,
            ]);
            verus_builtin::decreases(n);
        });
        n /= 2;
        lg += 1;
    }
    lg
}

/// Reorder a node's child list matching `MdlNode::ReorderChildren` (`MdlAscii.ReorderKids`).
/// Only sorts when at least one mesh child has `transparency_hint >= 1`.
/// Uses guarded linear insertion so hostile inputs hitting `depth == 0` can never index `a[0 - 1]`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(sorted =>
    requires
        is_mesh.len() == trans_hint.len(),
    ensures
        final(children).len() == old(children).len(),
))]
pub fn mdl_reorder_children(
    children: &mut [i32],
    is_mesh: &[u8],
    trans_hint: &[i32],
) -> bool {
    let n = children.len();
    if n < 2 {
        return false;
    }
    let mut need_sort = false;
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n == children.len(),
                is_mesh.len() == trans_hint.len(),
            ]);
            verus_builtin::decreases(n - i);
        });
        let c = children[i];
        if c >= 0 && (c as usize) < is_mesh.len() && is_mesh[c as usize] != 0 && trans_hint[c as usize] >= 1 {
            need_sort = true;
            break;
        }
        i += 1;
    }
    if !need_sort {
        return false;
    }
    let depth = 2 * floor_log2_usize(n);
    child_introsort(children, 0, n, depth, is_mesh, trans_hint);
    if n <= MDL_INTROSORT_THRESHOLD {
        child_insertion_sort(children, 0, n, is_mesh, trans_hint);
    } else {
        child_insertion_sort(children, 0, MDL_INTROSORT_THRESHOLD, is_mesh, trans_hint);
        let mut k = MDL_INTROSORT_THRESHOLD;
        while k < n {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    MDL_INTROSORT_THRESHOLD <= k && k <= n,
                    n == children.len(),
                    n == old(children).len(),
                    is_mesh.len() == trans_hint.len(),
                ]);
                verus_builtin::decreases(n - k);
            });
            guarded_linear_insert(children, k, is_mesh, trans_hint);
            k += 1;
        }
    }
    true
}

/// Pass 1 of `MdlPost.BuildTouch`: count incident faces per vertex and compute prefix sums into `out_at`.
/// Returns `Some(total_entries)` when overflow-free, or `None` if `out_at.len() != verts + 1` or total overflows `i32`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    requires
        v0.len() == v1.len(),
        v1.len() == v2.len(),
    ensures
        final(out_at).len() == old(out_at).len(),
        res.is_some() ==> (
            old(out_at).len() == verts + 1
            && (res.unwrap() as int) == (final(out_at)@[verts as int] as int)
            && res.unwrap() <= i32::MAX as usize
        ),
))]
pub fn mdl_build_touch_counts(
    v0: &[i32],
    v1: &[i32],
    v2: &[i32],
    verts: usize,
    out_at: &mut [i32],
) -> Option<usize> {
    if verts > i32::MAX as usize || out_at.len() != verts + 1 {
        return None;
    }
    let fcount = v0.len();
    if fcount > (i32::MAX as usize) / 3 {
        return None;
    }
    let mut z: usize = 0;
    while z <= verts {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                z <= verts + 1,
                old(out_at).len() == verts + 1,
                out_at.len() == old(out_at).len(),
                forall|k: int| 0 <= k < z as int ==> out_at@[k] == 0,
            ]);
            verus_builtin::decreases(verts + 1 - z);
        });
        out_at[z] = 0;
        z += 1;
    }

    let mut i: usize = 0;
    while i < fcount {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= fcount,
                fcount == v0.len(),
                v0.len() == v1.len(),
                v1.len() == v2.len(),
                fcount <= (i32::MAX as usize) / 3,
                old(out_at).len() == verts + 1,
                out_at.len() == old(out_at).len(),
                out_at@[0] == 0,
                forall|k: int| 0 <= k <= verts as int ==> 0 <= out_at@[k] && (out_at@[k] as int) <= 3 * (i as int),
            ]);
            verus_builtin::decreases(fcount - i);
        });
        let a = v0[i];
        let b = v1[i];
        let c = v2[i];
        if a >= 0 && (a as usize) < verts {
            let ua = a as usize;
            out_at[ua + 1] += 1;
        }
        if b >= 0 && (b as usize) < verts {
            let ub = b as usize;
            out_at[ub + 1] += 1;
        }
        if c >= 0 && (c as usize) < verts {
            let uc = c as usize;
            out_at[uc + 1] += 1;
        }
        i += 1;
    }

    let mut running: usize = 0;
    let mut v: usize = 0;
    while v < verts {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                v <= verts,
                old(out_at).len() == verts + 1,
                out_at.len() == old(out_at).len(),
                running <= i32::MAX as usize,
                out_at@[v as int] >= 0,
                (out_at@[v as int] as int) == (running as int),
                forall|k: int| v as int + 1 <= k <= verts as int ==> out_at@[k] >= 0,
            ]);
            verus_builtin::decreases(verts - v);
        });
        let add = out_at[v + 1] as usize;
        if add > (i32::MAX as usize) - running {
            return None;
        }
        running += add;
        out_at[v + 1] = running as i32;
        v += 1;
    }
    Some(running)
}

/// Pass 2 of `MdlPost.BuildTouch`: fill CSR face-index runs (deduplicating repeated corners per face)
/// and pad unused tails with `-1`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    requires
        v0.len() == v1.len(),
        v1.len() == v2.len(),
    ensures
        final(out_list).len() == old(out_list).len(),
))]
pub fn mdl_build_touch_fill(
    v0: &[i32],
    v1: &[i32],
    v2: &[i32],
    verts: usize,
    at: &[i32],
    out_list: &mut [i32],
) -> bool {
    if verts > i32::MAX as usize || at.len() != verts + 1 {
        return false;
    }
    let fcount = v0.len();
    if fcount > i32::MAX as usize {
        return false;
    }
    let mut chk: usize = 0;
    while chk < verts {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                chk <= verts,
                at.len() == verts + 1,
                forall|k: int| 0 <= k < chk as int ==>
                    0 <= #[trigger] at@[k] && at@[k] <= at@[k + 1] && (at@[k + 1] as usize) <= out_list.len(),
            ]);
            verus_builtin::decreases(verts - chk);
        });
        if at[chk] < 0 || at[chk + 1] < at[chk] || (at[chk + 1] as usize) > out_list.len() {
            return false;
        }
        chk += 1;
    }

    let mut fill: Vec<usize> = vec![0usize; verts];
    let mut i: usize = 0;
    while i < fcount {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= fcount,
                fcount == v0.len(),
                v0.len() == v1.len(),
                v1.len() == v2.len(),
                fcount <= i32::MAX as usize,
                at.len() == verts + 1,
                fill.len() == verts,
                out_list.len() == old(out_list).len(),
                forall|k: int| 0 <= k < verts as int ==>
                    0 <= #[trigger] at@[k] && at@[k] <= at@[k + 1] && (at@[k + 1] as usize) <= out_list.len(),
                forall|k: int| 0 <= k < verts as int ==>
                    #[trigger] fill@[k] <= (at@[k + 1] - at@[k]) as usize,
            ]);
            verus_builtin::decreases(fcount - i);
        });
        let mut c: usize = 0;
        while c < 3 {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    c <= 3,
                    i < fcount && fcount <= i32::MAX as usize,
                    fcount == v0.len(),
                    v0.len() == v1.len(),
                    v1.len() == v2.len(),
                    at.len() == verts + 1,
                    fill.len() == verts,
                    out_list.len() == old(out_list).len(),
                    forall|k: int| 0 <= k < verts as int ==>
                        0 <= #[trigger] at@[k] && at@[k] <= at@[k + 1] && (at@[k + 1] as usize) <= out_list.len(),
                    forall|k: int| 0 <= k < verts as int ==>
                        #[trigger] fill@[k] <= (at@[k + 1] - at@[k]) as usize,
                ]);
                verus_builtin::decreases(3 - c);
            });
            let v = if c == 0 {
                v0[i]
            } else if c == 1 {
                v1[i]
            } else {
                v2[i]
            };
            if v >= 0 && (v as usize) < verts {
                let uv = v as usize;
                let base = at[uv] as usize;
                let end = at[uv + 1] as usize;
                let used = fill[uv];
                if used < end - base {
                    let slot = base + used;
                    if used == 0 || out_list[slot - 1] != (i as i32) {
                        out_list[slot] = i as i32;
                        fill[uv] = used + 1;
                    }
                }
            }
            c += 1;
        }
        i += 1;
    }

    let mut v: usize = 0;
    while v < verts {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                v <= verts,
                at.len() == verts + 1,
                fill.len() == verts,
                out_list.len() == old(out_list).len(),
                forall|k: int| 0 <= k < verts as int ==>
                    0 <= #[trigger] at@[k] && at@[k] <= at@[k + 1] && (at@[k + 1] as usize) <= out_list.len(),
                forall|k: int| 0 <= k < verts as int ==>
                    #[trigger] fill@[k] <= (at@[k + 1] - at@[k]) as usize,
            ]);
            verus_builtin::decreases(verts - v);
        });
        let base = at[v] as usize;
        let end = at[v + 1] as usize;
        let mut k = base + fill[v];
        while k < end {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    k <= end && end <= out_list.len(),
                    out_list.len() == old(out_list).len(),
                ]);
                verus_builtin::decreases(end - k);
            });
            out_list[k] = -1;
            k += 1;
        }
        v += 1;
    }
    true
}

/// O(F) compaction of non-degenerate faces (`v0 != v1 && v1 != v2 && v0 != v2`).
/// Fixes the O(F^2) `List.RemoveAt` DoS in `MdlPost.Mesh`.
/// Writes surviving face indices (in ascending order) into `out_keep_indices` and returns count kept.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(kept =>
    requires
        v0.len() == v1.len(),
        v1.len() == v2.len(),
        out_keep_indices.len() >= v0.len(),
        v0.len() <= i32::MAX as usize,
    ensures
        kept <= v0.len(),
        final(out_keep_indices).len() == old(out_keep_indices).len(),
        forall|k: int| 0 <= k < kept as int ==> {
            let idx = (#[trigger] final(out_keep_indices)@[k]) as int;
            0 <= idx && idx < v0.len() as int
                && v0@[idx] != v1@[idx] && v1@[idx] != v2@[idx] && v0@[idx] != v2@[idx]
        },
        forall|a: int, b: int| 0 <= a < b < kept as int ==>
            final(out_keep_indices)@[a] < final(out_keep_indices)@[b],
))]
pub fn mdl_purge_degenerate_faces(
    v0: &[i32],
    v1: &[i32],
    v2: &[i32],
    out_keep_indices: &mut [i32],
) -> usize {
    let n = v0.len();
    let mut kept: usize = 0;
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                kept <= i,
                n == v0.len(),
                v0.len() == v1.len(),
                v1.len() == v2.len(),
                out_keep_indices.len() >= n,
                out_keep_indices.len() == old(out_keep_indices).len(),
                n <= i32::MAX as usize,
                forall|k: int| 0 <= k < kept as int ==> {
                    let idx = (#[trigger] out_keep_indices@[k]) as int;
                    0 <= idx && idx < i as int
                        && v0@[idx] != v1@[idx] && v1@[idx] != v2@[idx] && v0@[idx] != v2@[idx]
                },
                forall|a: int, b: int| 0 <= a < b < kept as int ==>
                    out_keep_indices@[a] < out_keep_indices@[b],
            ]);
            verus_builtin::decreases(n - i);
        });
        let a = v0[i];
        let b = v1[i];
        let c = v2[i];
        if a != b && b != c && a != c {
            out_keep_indices[kept] = i as i32;
            kept += 1;
        }
        i += 1;
    }
    kept
}

/// Overflow-free `v * 4 + slot` index into `SkinDef.BoneIndices` (`MdlPost.Bone` / `CompactSkin`).
/// Fixes C# signed 32-bit `v * 4 + k` wraparound OOB read on hostile vertex indices.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.is_some() ==> (
            vert_idx >= 0 && slot >= 0 && slot < 4
            && (r.unwrap() as int) == (vert_idx as int) * 4 + (slot as int)
            && r.unwrap() < bone_indices_len
        ),
        (vert_idx < 0 || slot < 0 || slot >= 4) ==> r.is_none(),
))]
pub const fn mdl_skin_bone_slot_index(
    vert_idx: i32,
    slot: i32,
    bone_indices_len: usize,
) -> Option<usize> {
    if vert_idx < 0 || slot < 0 || slot >= 4 {
        return None;
    }
    let idx_u64 = (vert_idx as u64) * 4 + (slot as u64);
    if idx_u64 >= bone_indices_len as u64 || idx_u64 > usize::MAX as u64 {
        None
    } else {
        Some(idx_u64 as usize)
    }
}

/// Pure `no_std` engine-exact `Vector::Normalize` (`MdlPost.Normalize`).
/// Leaves length^2 within `[0.99999, 1.00001]` untouched, maps zero (or non-finite) to `(1, 0, 0)`,
/// and scales by `sqrt(1 / len2)` to match engine rounding.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn mdl_normalize_vec3(v: [f32; 3]) -> [f32; 3] {
    let len2 = v[0] * v[0] + v[1] * v[1] + v[2] * v[2];
    if !len2.is_finite() {
        return [1.0, 0.0, 0.0];
    }
    if len2 == 1.0 || (len2 >= 0.99999 && len2 <= 1.00001) {
        return v;
    }
    if len2 == 0.0 {
        return [1.0, 0.0, 0.0];
    }
    let s = sqrt_f32(1.0 / len2);
    if !s.is_finite() {
        return [1.0, 0.0, 0.0];
    }
    [v[0] * s, v[1] * s, v[2] * s]
}

/// Pure `no_std` walkmesh AABB split-plane derivation (`MdlAscii.DerivePlane`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn mdl_derive_aabb_plane(
    c0_min: [f32; 3],
    c0_max: [f32; 3],
    c1_min: [f32; 3],
    c1_max: [f32; 3],
) -> i32 {
    let dx = (c1_min[0] + c1_max[0]) - (c0_min[0] + c0_max[0]);
    let dy = (c1_min[1] + c1_max[1]) - (c0_min[1] + c0_max[1]);
    let dz = (c1_min[2] + c1_max[2]) - (c0_min[2] + c0_max[2]);
    let ax = abs_f32(dx);
    let ay = abs_f32(dy);
    let az = abs_f32(dz);
    if ax > ay && ax > az {
        if dx > 0.0 { 1 } else { 8 }
    } else if ay > az {
        if dy > 0.0 { 2 } else { 0x10 }
    } else if dz > 0.0 {
        4
    } else {
        0x20
    }
}

/// Pure `no_std` axis-angle to quaternion conversion (`MdlAscii.AxisAngle`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn mdl_axis_angle_to_quat(x: f32, y: f32, z: f32, angle: f32) -> [f32; 4] {
    let half = angle * 0.5;
    let s = sin_f32(half);
    let c = cos_f32(half);
    let n = mdl_normalize_vec3([x, y, z]);
    [n[0] * s, n[1] * s, n[2] * s, c]
}

/// Pure `no_std` vertex color packing (`MdlPost.Pack`: `0xff000000 | B<<16 | G<<8 | R`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn mdl_pack_color_rgb(c: [f32; 3]) -> u32 {
    #[inline]
    fn round8(f: f32) -> u32 {
        if !f.is_finite() {
            return 0;
        }
        let scaled = f * 255.0 + 0.5;
        let clamped = if scaled < -2_147_483_648.0 {
            -2_147_483_648.0
        } else if scaled > 2_147_483_520.0 {
            2_147_483_520.0
        } else {
            scaled
        };
        ((clamped as i32) & 0xFF) as u32
    }
    0xFF00_0000u32 | (round8(c[2]) << 16) | (round8(c[1]) << 8) | round8(c[0])
}

// ===========================================================================
// 3. NwSyncReader Validators & Framing (`managed/Alloy/NwSyncReader.cs`)
// ===========================================================================

/// Decode a single ASCII hex digit into `0..=15`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.is_some() <==> spec_is_hex(c),
        r.is_some() ==> r.unwrap() < 16,
))]
pub const fn nwsync_hex_nibble(c: u8) -> Option<u8> {
    if c >= b'0' && c <= b'9' {
        Some(c - b'0')
    } else if c >= b'a' && c <= b'f' {
        Some(c - b'a' + 10)
    } else if c >= b'A' && c <= b'F' {
        Some(c - b'A' + 10)
    } else {
        None
    }
}

/// Validate a 40-character ASCII hex SHA-1 digest (fixes unchecked `NwSyncReader.ReadHex`/`Open`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        ok <==> (s.len() == NWSYNC_HEX_LEN && forall|k: int| 0 <= k < NWSYNC_HEX_LEN as int ==> spec_is_hex(s@[k])),
))]
pub fn nwsync_is_valid_sha1_hex(s: &[u8]) -> bool {
    if s.len() != NWSYNC_HEX_LEN {
        return false;
    }
    let mut i: usize = 0;
    while i < NWSYNC_HEX_LEN {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= NWSYNC_HEX_LEN,
                s.len() == NWSYNC_HEX_LEN,
                forall|k: int| 0 <= k < i as int ==> spec_is_hex(s@[k]),
            ]);
            verus_builtin::decreases(NWSYNC_HEX_LEN - i);
        });
        if nwsync_hex_nibble(s[i]).is_none() {
            return false;
        }
        i += 1;
    }
    true
}

/// Pack the first 16 ASCII hex digits of a SHA-1 into a 64-bit shard-index key (`NwSyncReader.ShaKey`),
/// rejecting non-hex bytes rather than silently miscomputing.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        s.len() < 16 ==> r.is_none(),
        r.is_some() ==> (s.len() >= 16 && forall|k: int| 0 <= k < 16 ==> spec_is_hex(s@[k])),
))]
pub fn nwsync_sha1_prefix_u64(s: &[u8]) -> Option<u64> {
    if s.len() < 16 {
        return None;
    }
    let mut k: u64 = 0;
    let mut i: usize = 0;
    while i < 16 {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= 16,
                s.len() >= 16,
                forall|j: int| 0 <= j < i as int ==> spec_is_hex(s@[j]),
            ]);
            verus_builtin::decreases(16 - i);
        });
        let nib = match nwsync_hex_nibble(s[i]) {
            Some(d) => d as u64,
            None => return None,
        };
        k = (k << 4) | nib;
        i += 1;
    }
    Some(k)
}

/// Parse all 40 ASCII hex digits of a SHA-1 into a 160-bit `NwSyncPackKey` (`NwSyncReader.TryParsePackKey`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        (r.ok != 0) <==> (s.len() >= NWSYNC_HEX_LEN && forall|k: int| 0 <= k < NWSYNC_HEX_LEN as int ==> spec_is_hex(s@[k])),
))]
pub fn nwsync_parse_pack_key(s: &[u8]) -> NwSyncPackKey {
    if s.len() < NWSYNC_HEX_LEN {
        return NwSyncPackKey {
            a: 0,
            b: 0,
            c: 0,
            ok: 0,
            _pad: [0; 3],
        };
    }
    let mut a: u64 = 0;
    let mut b: u64 = 0;
    let mut c: u32 = 0;
    let mut i: usize = 0;
    while i < NWSYNC_HEX_LEN {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= NWSYNC_HEX_LEN,
                s.len() >= NWSYNC_HEX_LEN,
                forall|j: int| 0 <= j < i as int ==> spec_is_hex(s@[j]),
            ]);
            verus_builtin::decreases(NWSYNC_HEX_LEN - i);
        });
        let nib = match nwsync_hex_nibble(s[i]) {
            Some(d) => d,
            None => {
                return NwSyncPackKey {
                    a: 0,
                    b: 0,
                    c: 0,
                    ok: 0,
                    _pad: [0; 3],
                };
            }
        };
        if i < 16 {
            a = (a << 4) | (nib as u64);
        } else if i < 32 {
            b = (b << 4) | (nib as u64);
        } else {
            c = (c << 4) | (nib as u32);
        }
        i += 1;
    }
    NwSyncPackKey {
        a,
        b,
        c,
        ok: 1,
        _pad: [0; 3],
    }
}

/// Normalize a resref for NWSync binary-collated lookup: length in `1..=16`, stop at first NUL,
/// ASCII-lowercase into `dst`. Returns normalized length (`0` = invalid/empty).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(rn =>
    requires
        dst.len() >= NWSYNC_RESREF_MAX,
    ensures
        rn <= NWSYNC_RESREF_MAX,
        final(dst).len() == old(dst).len(),
        (src.len() == 0 || src.len() > NWSYNC_RESREF_MAX) ==> rn == 0,
        rn > 0 ==> (rn <= src.len()
            && forall|k: int| 0 <= k < rn as int ==> final(dst)@[k] == spec_ascii_lower(src@[k]) && src@[k] != 0u8),
))]
pub fn nwsync_normalize_resref(src: &[u8], dst: &mut [u8]) -> usize {
    if src.is_empty() || src.len() > NWSYNC_RESREF_MAX {
        return 0;
    }
    let n = src.len();
    let mut i: usize = 0;
    while i < n && src[i] != 0 {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n == src.len(),
                n <= NWSYNC_RESREF_MAX,
                dst.len() >= NWSYNC_RESREF_MAX,
                dst.len() == old(dst).len(),
                forall|k: int| 0 <= k < i as int ==> dst@[k] == spec_ascii_lower(src@[k]) && src@[k] != 0u8,
            ]);
            verus_builtin::decreases(n - i);
        });
        dst[i] = mdl_ascii_lower(src[i]);
        i += 1;
    }
    i
}

/// Classify a SQLite path as `NWSYNC_DB_META` (`nwsyncmeta.sqlite3`), `NWSYNC_DB_SHARD`
/// (`nwsyncdata_<digits>.sqlite3`), or `NWSYNC_DB_NONE` (`NwSyncReader.ClassifySqlitePath`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(kind =>
    ensures
        kind == NWSYNC_DB_NONE || kind == NWSYNC_DB_META || kind == NWSYNC_DB_SHARD,
))]
pub fn nwsync_classify_sqlite_path(path: &[u8]) -> u8 {
    let limit = mdl_cstr_len(path);
    let mut start: usize = 0;
    let mut idx = limit;
    while idx > 0 {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                idx <= limit && limit <= path.len(),
                start <= limit,
            ]);
            verus_builtin::decreases(idx);
        });
        idx -= 1;
        let c = path[idx];
        if c == b'/' || c == b'\\' {
            start = idx + 1;
            break;
        }
    }
    let name_len = limit - start;
    // ".sqlite3" suffix (8 bytes) is common to both meta and shard names.
    if name_len < 18 {
        return NWSYNC_DB_NONE;
    }
    let suf = limit - 8;
    let has_sqlite3 = icase_at_4(path, suf, limit, b'.', b's', b'q', b'l')
        && icase_at_4(path, suf + 4, limit, b'i', b't', b'e', b'3');
    if !has_sqlite3 {
        return NWSYNC_DB_NONE;
    }
    // Check "nwsync" prefix (6 bytes)
    let has_nwsync = icase_at_3(path, start, limit, b'n', b'w', b's')
        && icase_at_3(path, start + 3, limit, b'y', b'n', b'c');
    if !has_nwsync {
        return NWSYNC_DB_NONE;
    }
    // "nwsyncmeta.sqlite3" (6 + 4 + 8 = 18)
    if name_len == 18 && icase_at_4(path, start + 6, limit, b'm', b'e', b't', b'a') {
        return NWSYNC_DB_META;
    }
    // "nwsyncdata_<digits>.sqlite3" (6 + 5 + 1+ + 8 > 19)
    if name_len > 19 && icase_at_5(path, start + 6, limit, b'd', b'a', b't', b'a', b'_') {
        let mut p = start + 11;
        while p < suf {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    start + 11 <= p && p <= suf && suf <= limit && limit <= path.len(),
                ]);
                verus_builtin::decreases(suf - p);
            });
            if path[p] < b'0' || path[p] > b'9' {
                return NWSYNC_DB_NONE;
            }
            p += 1;
        }
        return NWSYNC_DB_SHARD;
    }
    NWSYNC_DB_NONE
}

/// Reject path traversal, NULs, absolute paths, and Windows drive prefixes in untrusted relative paths.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(safe =>
    ensures
        path.len() == 0 ==> !safe,
        safe ==> (forall|k: int| 0 <= k < path.len() as int ==> path@[k] != 0u8),
        safe ==> (path@[0] != b'/' && path@[0] != b'\\'),
        safe ==> (path.len() < 2 || path@[1] != b':'),
        safe ==> spec_no_dotdot_segment(path@),
))]
pub fn nwsync_is_safe_rel_path(path: &[u8]) -> bool {
    let n = path.len();
    if n == 0 {
        return false;
    }
    if path[0] == b'/' || path[0] == b'\\' {
        return false;
    }
    if n >= 2 && path[1] == b':' {
        return false;
    }
    let mut i: usize = 0;
    let mut seg_start: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                seg_start <= i,
                n == path.len(),
                seg_start == 0 || spec_is_path_sep(path@[seg_start as int - 1]),
                forall|k: int| 0 <= k < i as int ==> path@[k] != 0u8,
                forall|k: int| seg_start as int <= k < i as int ==> !spec_is_path_sep(path@[k]),
                forall|s: int|
                    0 <= s && s + 2 < i as int
                    && (s == 0 || spec_is_path_sep(path@[s - 1]))
                    && spec_is_path_sep(path@[s + 2])
                    ==> !(#[trigger] path@[s] == b'.' && path@[s + 1] == b'.'),
            ]);
            verus_builtin::decreases(n - i);
        });
        let c = path[i];
        if c == 0 {
            return false;
        }
        if c == b'/' || c == b'\\' {
            let seg_len = i - seg_start;
            if seg_len == 2 && path[seg_start] == b'.' && path[seg_start + 1] == b'.' {
                return false;
            }
            seg_start = i + 1;
        }
        i += 1;
    }
    let tail_len = n - seg_start;
    if tail_len == 2 && path[seg_start] == b'.' && path[seg_start + 1] == b'.' {
        return false;
    }
    true
}

/// Whether a foreground NWSync read of `restype` should probe `CachePack` (`NwSyncReader.IsPackableResType`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        background ==> !ok,
))]
pub const fn nwsync_is_packable_restype(restype: u16, background: bool) -> bool {
    if background {
        return false;
    }
    restype == RESTYPE_MDL
        || restype == RESTYPE_MTR
        || restype == RESTYPE_WOK
        || restype == RESTYPE_DWK
        || restype == RESTYPE_PWK
        || restype == RESTYPE_SHD
        || restype == RESTYPE_TXI
        || restype == RESTYPE_2DA
        || restype == RESTYPE_SSF
        || restype == RESTYPE_LOD
        || restype == RESTYPE_WAV
        || restype == RESTYPE_TGA
        || restype == RESTYPE_PLT
}

/// Whether a fetched NWSync blob should be queued into `CachePack` (`NwSyncReader.ShouldEnqueuePack`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        background ==> !ok,
        blob_len <= 0 ==> !ok,
        blob_len > max_record_bytes ==> !ok,
))]
pub const fn nwsync_should_enqueue_pack(
    restype: u16,
    blob_len: i32,
    max_record_bytes: i32,
    background: bool,
) -> bool {
    if blob_len <= 0 || blob_len > max_record_bytes || !nwsync_is_packable_restype(restype, background) {
        return false;
    }
    if (restype == RESTYPE_WAV || restype == RESTYPE_TGA || restype == RESTYPE_PLT)
        && blob_len > NWSYNC_MAX_SMALL_MEDIA_PACK
    {
        return false;
    }
    true
}

/// Unaligned-safe validation of an NSYC + zstd framed blob (`NwSyncReader.Unframe`).
/// Fixes unaligned struct pointer cast AND rejects 0-byte frames before allocating `plain_size` bytes.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(info =>
    ensures
        blob.len() < NSYC_TOTAL_HEADER ==> info.err == NSYC_ERR_SHORT,
        info.err == NSYC_ERR_OK ==> (
            info.magic == NSYC_MAGIC
            && info.version == NSYC_VERSION
            && info.provider == NSYC_PROVIDER_ZSTD
            && info.plain_size >= 1
            && info.plain_size <= NWSYNC_MAX_PLAIN
            && info.zstd_tag == 1
            && info.zstd_dict == 0
            && info.frame_offset == NSYC_TOTAL_HEADER
            && info.frame_len > 0
            && info.frame_offset + info.frame_len == blob.len()
        ),
))]
pub fn nwsync_validate_nsyc_header(blob: &[u8]) -> NsycFrameInfo {
    if blob.len() < NSYC_TOTAL_HEADER {
        return NsycFrameInfo {
            err: NSYC_ERR_SHORT,
            _pad: [0; 3],
            magic: 0,
            version: 0,
            provider: 0,
            plain_size: 0,
            zstd_tag: 0,
            zstd_dict: 0,
            frame_offset: 0,
            frame_len: 0,
        };
    }
    let magic = read_u32_le(blob, 0);
    let version = read_u32_le(blob, 4);
    let provider = read_u32_le(blob, 8);
    let plain_size = read_u32_le(blob, 12);
    let zstd_tag = read_u32_le(blob, 16);
    let zstd_dict = read_u32_le(blob, 20);
    let mut info = NsycFrameInfo {
        err: NSYC_ERR_OK,
        _pad: [0; 3],
        magic,
        version,
        provider,
        plain_size,
        zstd_tag,
        zstd_dict,
        frame_offset: NSYC_TOTAL_HEADER,
        frame_len: blob.len() - NSYC_TOTAL_HEADER,
    };
    if magic != NSYC_MAGIC || version != NSYC_VERSION {
        info.err = NSYC_ERR_HEADER;
        return info;
    }
    if provider != NSYC_PROVIDER_ZSTD {
        info.err = NSYC_ERR_PROVIDER;
        return info;
    }
    if plain_size == 0 || plain_size > NWSYNC_MAX_PLAIN {
        info.err = NSYC_ERR_PLAIN_SIZE;
        return info;
    }
    if zstd_tag != 1 || zstd_dict != 0 {
        info.err = NSYC_ERR_ZSTD_SUB;
        return info;
    }
    if info.frame_len == 0 {
        info.err = NSYC_ERR_EMPTY_FRAME;
        return info;
    }
    info
}

/// Effective concurrent background I/O permit cap (`NwSyncReader.IoPriorityState.EffectiveBgCap`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(cap =>
    ensures
        cap >= 1,
        override_cap > 0 ==> cap == override_cap,
        (override_cap <= 0 && hold) ==> cap == NWSYNC_HOLD_BG_CAP,
        (override_cap <= 0 && !hold) ==> cap == NWSYNC_PLAY_BG_CAP,
))]
pub const fn nwsync_effective_bg_cap(override_cap: i32, hold: bool) -> i32 {
    if override_cap > 0 {
        override_cap
    } else if hold {
        NWSYNC_HOLD_BG_CAP
    } else {
        NWSYNC_PLAY_BG_CAP
    }
}

/// SQLite busy/locked result classifier (`SQLITE_BUSY = 5` or `SQLITE_LOCKED = 6`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (rc == 5 || rc == 6),
))]
pub const fn nwsync_is_sqlite_busy(rc: i32) -> bool {
    rc == 5 || rc == 6
}

// ===========================================================================
// 4. MaterialExtraSlots Lexer, Parameter Parser & Slot-Mask Validator
// ===========================================================================

/// Parse one `.mtr` line for extender-owned extra texture slots (`texture11..texture14 <resref>`).
/// Formally guarantees `slot_idx < MTR_EXTRA_COUNT`, `slot_num < MTR_ENV_SLOT` (never collides with
/// frozen `EnvSlot = 64`), `name_len <= MTR_NAME_MAX`, and `name_start + name_len <= line.len()`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
    ensures
        out.matched == 0 || out.matched == 1,
        out.matched != 0 ==> (
            (out.slot_idx as u32) < MTR_EXTRA_COUNT
            && out.slot_num == MTR_EXTRA_FIRST + (out.slot_idx as u32)
            && out.slot_num < MTR_ENV_SLOT
            && out.name_len <= MTR_NAME_MAX
            && out.name_start + out.name_len <= line.len()
        ),
))]
pub fn mtr_parse_extra_texture_line(line: &[u8]) -> MtrExtraSlotParse {
    let empty = MtrExtraSlotParse {
        matched: 0,
        slot_idx: 0,
        _pad: [0; 2],
        slot_num: 0,
        name_start: 0,
        name_len: 0,
    };
    let limit = mdl_cstr_len(line);
    let mut p: usize = 0;
    while p < limit && (line[p] == b' ' || line[p] == b'\t') {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                p <= limit && limit <= line.len(),
            ]);
            verus_builtin::decreases(limit - p);
        });
        p += 1;
    }
    // Match "texture" (7 bytes), case-insensitive ASCII.
    if limit - p < 7
        || !icase_at_4(line, p, limit, b't', b'e', b'x', b't')
        || !icase_at_3(line, p + 4, limit, b'u', b'r', b'e')
    {
        return empty;
    }
    p += 7;
    let mut n: u32 = 0;
    let mut digits: usize = 0;
    while digits < 3 && p < limit && line[p] >= b'0' && line[p] <= b'9' {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                digits <= 3,
                p <= limit && limit <= line.len(),
                digits == 0 ==> n == 0,
                digits == 1 ==> n <= 9,
                digits == 2 ==> n <= 99,
                digits == 3 ==> n <= 999,
            ]);
            verus_builtin::decreases(3 - digits);
        });
        n = n * 10 + ((line[p] - b'0') as u32);
        p += 1;
        digits += 1;
    }
    if digits == 0 {
        return empty;
    }
    if p < limit && line[p] != b' ' && line[p] != b'\t' && line[p] != b'\r' && line[p] != b'\n' {
        return empty;
    }
    if n < MTR_EXTRA_FIRST || n >= MTR_EXTRA_FIRST + MTR_EXTRA_COUNT {
        return empty;
    }
    let slot_idx = (n - MTR_EXTRA_FIRST) as u8;
    while p < limit && (line[p] == b' ' || line[p] == b'\t') {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                p <= limit && limit <= line.len(),
            ]);
            verus_builtin::decreases(limit - p);
        });
        p += 1;
    }
    let name_start = p;
    let mut len: usize = 0;
    while len < MTR_NAME_MAX && p < limit && line[p] > b' ' {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                len <= MTR_NAME_MAX,
                p == name_start + len,
                p <= limit && limit <= line.len(),
            ]);
            verus_builtin::decreases(MTR_NAME_MAX - len);
        });
        len += 1;
        p += 1;
    }
    MtrExtraSlotParse {
        matched: 1,
        slot_idx,
        _pad: [0; 2],
        slot_num: n,
        name_start,
        name_len: len,
    }
}

/// Parse `.mtr` CX integer parameter declarations:
/// `parameter int CxSnowCover <int>` and `parameter int CxRainWetness <int>`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
    ensures
        out.kind == MTR_PARAM_NONE
            || out.kind == MTR_PARAM_CX_SNOW_COVER
            || out.kind == MTR_PARAM_CX_RAIN_WETNESS,
))]
pub fn mtr_parse_cx_parameter_line(line: &[u8]) -> MtrParamParse {
    let empty = MtrParamParse {
        kind: MTR_PARAM_NONE,
        _pad: [0; 3],
        value: 0,
    };
    let w0 = mdl_word_at(line, 0);
    if w0.found == 0
        || (w0.end - w0.start) != 9
        || !icase_at_5(line, w0.start, w0.end, b'p', b'a', b'r', b'a', b'm')
        || !icase_at_4(line, w0.start + 5, w0.end, b'e', b't', b'e', b'r')
    {
        return empty;
    }
    let w1 = mdl_word_at(line, 1);
    if w1.found == 0
        || (w1.end - w1.start) != 3
        || !icase_at_3(line, w1.start, w1.end, b'i', b'n', b't')
    {
        return empty;
    }
    let w2 = mdl_word_at(line, 2);
    if w2.found == 0 {
        return empty;
    }
    let name_len = w2.end - w2.start;
    let kind = if name_len == 11
        && icase_at_4(line, w2.start, w2.end, b'c', b'x', b's', b'n')
        && icase_at_4(line, w2.start + 4, w2.end, b'o', b'w', b'c', b'o')
        && icase_at_3(line, w2.start + 8, w2.end, b'v', b'e', b'r')
    {
        MTR_PARAM_CX_SNOW_COVER
    } else if name_len == 13
        && icase_at_4(line, w2.start, w2.end, b'c', b'x', b'r', b'a')
        && icase_at_5(line, w2.start + 4, w2.end, b'i', b'n', b'w', b'e', b't')
        && icase_at_4(line, w2.start + 9, w2.end, b'n', b'e', b's', b's')
    {
        MTR_PARAM_CX_RAIN_WETNESS
    } else {
        return empty;
    };
    let val = mdl_scan_int(line, w2.end, 0);
    if val.matched == 0 {
        return empty;
    }
    MtrParamParse {
        kind,
        _pad: [0; 3],
        value: val.value,
    }
}

/// Compute the bitmask bit for an extender-owned extra texture slot, proving:
/// - `slot_num` is in `MTR_EXTRA_FIRST..MTR_EXTRA_FIRST + MTR_EXTRA_COUNT` (`11..=14`)
/// - `slot_num < MTR_ENV_SLOT` (`64`), guaranteeing zero collision with frozen `EnvSlot = 64` and zero shift UB
/// - resulting bit lies strictly within `MTR_EXTRA_VALID_MASK`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(bit =>
    ensures
        bit.is_some() <==> (MTR_EXTRA_FIRST <= slot_num && slot_num < MTR_EXTRA_FIRST + MTR_EXTRA_COUNT),
        slot_num >= MTR_ENV_SLOT ==> bit.is_none(),
        slot_num < MTR_EXTRA_FIRST ==> bit.is_none(),
        bit.is_some() ==> (bit.unwrap() != 0 && (bit.unwrap() & !MTR_EXTRA_VALID_MASK) == 0),
))]
pub const fn mtr_slot_bit_checked(slot_num: u32) -> Option<u64> {
    if slot_num < MTR_EXTRA_FIRST || slot_num >= MTR_EXTRA_FIRST + MTR_EXTRA_COUNT {
        return None;
    }
    let b = 1u64 << slot_num;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((1u64 << slot_num) != 0 && ((1u64 << slot_num) & !0x7800u64) == 0) by (bit_vector)
            requires 11u32 <= slot_num && slot_num < 15u32;
    }
    Some(b)
}

/// Add a validated extra-slot bit into `mask`, refusing if `mask` already has invalid bits or `slot_num` is out of range.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    ensures
        res.is_some() <==> (
            (mask & !MTR_EXTRA_VALID_MASK) == 0
                && MTR_EXTRA_FIRST <= slot_num
                && slot_num < MTR_EXTRA_FIRST + MTR_EXTRA_COUNT
        ),
        res.is_some() ==> ((res.unwrap() & !MTR_EXTRA_VALID_MASK) == 0),
        slot_num >= MTR_ENV_SLOT ==> res.is_none(),
))]
pub const fn mtr_slot_mask_add(mask: u64, slot_num: u32) -> Option<u64> {
    if (mask & !MTR_EXTRA_VALID_MASK) != 0 {
        return None;
    }
    match mtr_slot_bit_checked(slot_num) {
        Some(b) => {
            let next = mask | b;
            #[cfg(verus_keep_ghost)]
            proof! {
                assert(((mask | b) & !0x7800u64) == 0) by (bit_vector)
                    requires (mask & !0x7800u64) == 0, (b & !0x7800u64) == 0;
            }
            Some(next)
        }
        None => None,
    }
}

/// Check whether `mask` contains only valid extender-owned extra slots (`11..=14`), never engine slots or `EnvSlot`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        ok == ((mask & !MTR_EXTRA_VALID_MASK) == 0),
))]
pub const fn mtr_slot_mask_valid(mask: u64) -> bool {
    (mask & !MTR_EXTRA_VALID_MASK) == 0
}

// ===========================================================================
// 5. RasterReader, ModelLoad.Objects & ModelLoad.Tiles Policy / State Machines
// ===========================================================================

/// Post-parse TGA classification checks (`RasterReader.Classify`):
/// rejects zero-pixel dimensions and image-id offsets that overrun `file_len`.
/// Returns `RASTER_POST_OK`, `RASTER_POST_NO_PIXELS`, or `RASTER_POST_ID_OVERRUN`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(code =>
    ensures
        code == RASTER_POST_OK || code == RASTER_POST_NO_PIXELS || code == RASTER_POST_ID_OVERRUN,
        code == RASTER_POST_OK ==> (
            w > 0 && h > 0 && px > 0 && (RASTER_TGA_HEADER_LEN + (id_len as usize)) <= file_len
        ),
))]
pub fn raster_tga_post_classify(
    w: i32,
    h: i32,
    px: i32,
    id_len: u8,
    file_len: usize,
) -> u8 {
    if w <= 0 || h <= 0 || px <= 0 {
        return RASTER_POST_NO_PIXELS;
    }
    let wu = w as u64;
    let hu = h as u64;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((wu as int) * (hu as int) <= (u64::MAX as int)) by (nonlinear_arith)
            requires 1 <= wu <= (i32::MAX as u64), 1 <= hu <= (i32::MAX as u64);
    }
    let wh = wu * hu;
    let px_u = px as u64;
    if wh > (i32::MAX as u64) / px_u {
        return RASTER_POST_NO_PIXELS;
    }
    let cmap_off = RASTER_TGA_HEADER_LEN + (id_len as usize);
    if cmap_off > file_len {
        return RASTER_POST_ID_OVERRUN;
    }
    RASTER_POST_OK
}

/// Pure `CResTGA` field-agreement check (`RasterReader.FieldsAgree`).
#[inline]
#[allow(clippy::too_many_arguments)]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        !header_eq ==> !ok,
        parsed != 1 ==> !ok,
))]
pub const fn raster_tga_fields_agree(
    header_eq: bool,
    cmap_off: i64,
    expected_cmap_off: i32,
    parsed: i32,
    img_type: i32,
    tga_size: i32,
    tga_src_size: i32,
    tga_compressed: i32,
    tga_owned: i32,
    tga_color_mapped: i32,
    px_off: i64,
    file_len: i32,
    t_bytes: i32,
    t_offset: i32,
) -> bool {
    if !header_eq || cmap_off != (expected_cmap_off as i64) || parsed != 1 {
        return false;
    }
    let tail_len = (file_len as i64) - (t_offset as i64);
    if img_type == 10 {
        tga_size == t_bytes
            && (tga_src_size as i64) == tail_len
            && tga_compressed == 1
            && tga_owned == 1
    } else {
        (tga_size as i64) == tail_len
            && px_off == (t_offset as i64)
            && tga_compressed == 0
            && tga_owned == 0
            && tga_color_mapped == 0
    }
}

/// Worker-side TGA eligibility check (`RasterReader.PrepareTga`), fixing missing `bytes <= 0` and
/// `bytes + TgaTagTail` overflow checks.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(code =>
    ensures
        code == RASTER_PREP_OK ==> (
            verdict == 0
            && (!beyond || own)
            && (px == 1 || px == 3 || px == 4)
            && w > 0 && h > 0
        ),
))]
pub fn raster_prepare_tga_eligible(
    verdict: u8,
    beyond: bool,
    own: bool,
    px: i32,
    w: i32,
    h: i32,
) -> u8 {
    if verdict != 0 {
        return RASTER_PREP_NOT_PIXELS;
    }
    if beyond && !own {
        return RASTER_PREP_BEYOND_NOT_OWNED;
    }
    if px != 1 && px != 3 && px != 4 {
        return RASTER_PREP_BAD_PX;
    }
    if w <= 0 || h <= 0 {
        return RASTER_PREP_EMPTY_OR_OVERFLOW;
    }
    let wu = w as u64;
    let hu = h as u64;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((wu as int) * (hu as int) <= (u64::MAX as int)) by (nonlinear_arith)
            requires 1 <= wu <= (i32::MAX as u64), 1 <= hu <= (i32::MAX as u64);
    }
    let wh = wu * hu;
    let max_bytes = (i32::MAX as u64) - (RASTER_TGA_TAG_TAIL as u64);
    let px_u = px as u64;
    if wh > max_bytes / px_u {
        return RASTER_PREP_EMPTY_OR_OVERFLOW;
    }
    RASTER_PREP_OK
}

/// Validate PLT composite inputs (`RasterReader.Decode`), fixing:
/// - negative `layers`
/// - ignored `palette_height` upper bound
/// - signed `int` overflow of `(top + 1) * 1024`
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    ensures
        res.ok != 0 ==> (
            w > 0 && h > 0
            && 0 <= layers && layers <= RASTER_PLT_MAX_LAYERS
            && (layers as usize) <= rows.len()
            && res.pixel_count > 0
            && res.pixel_count <= i32::MAX / 4
            && res.palette_bytes >= RASTER_PLT_ROW_BYTES as i32
            && res.palette_bytes <= i32::MAX
            && res.err == RASTER_PLT_OK
        ),
))]
pub fn raster_validate_plt_inputs(
    w: i32,
    h: i32,
    palette_height: i32,
    rows: &[i32],
    layers: i32,
) -> RasterPltCheck {
    if w <= 0 || h <= 0 {
        return RasterPltCheck {
            ok: 0,
            err: RASTER_PLT_BAD_DIMS,
            _pad: [0; 2],
            pixel_count: 0,
            palette_bytes: 0,
            bad_layer_idx: -1,
            bad_row: 0,
            _pad2: 0,
        };
    }
    let wu = w as u64;
    let hu = h as u64;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((wu as int) * (hu as int) <= (u64::MAX as int)) by (nonlinear_arith)
            requires 1 <= wu <= (i32::MAX as u64), 1 <= hu <= (i32::MAX as u64);
    }
    let wh = wu * hu;
    let max_px = (i32::MAX / 4) as u64;
    if wh == 0 || wh > max_px {
        return RasterPltCheck {
            ok: 0,
            err: RASTER_PLT_BAD_DIMS,
            _pad: [0; 2],
            pixel_count: 0,
            palette_bytes: 0,
            bad_layer_idx: -1,
            bad_row: 0,
            _pad2: 0,
        };
    }
    if layers < 0 || layers > RASTER_PLT_MAX_LAYERS || (layers as usize) > rows.len() {
        return RasterPltCheck {
            ok: 0,
            err: RASTER_PLT_BAD_LAYERS,
            _pad: [0; 2],
            pixel_count: 0,
            palette_bytes: 0,
            bad_layer_idx: -1,
            bad_row: 0,
            _pad2: 0,
        };
    }
    let n_layers = layers as usize;
    let max_top_for_i32 = (i32::MAX / (RASTER_PLT_ROW_BYTES as i32)) - 1;
    let mut top: i32 = 0;
    let mut i: usize = 0;
    while i < n_layers {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n_layers,
                n_layers <= rows.len(),
                0 <= top && top <= max_top_for_i32,
            ]);
            verus_builtin::decreases(n_layers - i);
        });
        let r = rows[i];
        if r < 0 {
            return RasterPltCheck {
                ok: 0,
                err: RASTER_PLT_NEG_ROW,
                _pad: [0; 2],
                pixel_count: 0,
                palette_bytes: 0,
                bad_layer_idx: i as i32,
                bad_row: r,
                _pad2: 0,
            };
        }
        if (palette_height > 0 && r >= palette_height) || r > max_top_for_i32 {
            return RasterPltCheck {
                ok: 0,
                err: RASTER_PLT_ROW_OOB,
                _pad: [0; 2],
                pixel_count: 0,
                palette_bytes: 0,
                bad_layer_idx: i as i32,
                bad_row: r,
                _pad2: 0,
            };
        }
        if r > top {
            top = r;
        }
        i += 1;
    }
    let palette_bytes = (top + 1) * (RASTER_PLT_ROW_BYTES as i32);
    RasterPltCheck {
        ok: 1,
        err: RASTER_PLT_OK,
        _pad: [0; 2],
        pixel_count: wh as i32,
        palette_bytes,
        bad_layer_idx: -1,
        bad_row: 0,
        _pad2: 0,
    }
}

/// First differing byte index between `a` and `b` (`RasterReader.FirstDiff`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(idx =>
    ensures
        idx <= a.len() && idx <= b.len(),
        forall|k: int| 0 <= k < idx as int ==> a@[k] == b@[k],
        (idx < a.len() && idx < b.len()) ==> a@[idx as int] != b@[idx as int],
))]
pub fn raster_first_diff(a: &[u8], b: &[u8]) -> usize {
    let n = if a.len() < b.len() { a.len() } else { b.len() };
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n <= a.len() && n <= b.len(),
                forall|k: int| 0 <= k < i as int ==> a@[k] == b@[k],
            ]);
            verus_builtin::decreases(n - i);
        });
        if a[i] != b[i] {
            return i;
        }
        i += 1;
    }
    n
}

// ---- ModelLoad.Objects ----

/// Reset per-block object read-ahead fields while preserving `block_off` and `stood`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    ensures
        final(st).peeked == 0,
        final(st).seen == 0,
        final(st).count == 0,
        final(st).rec0 == 0,
        final(st).stride == 0,
        final(st).appearance_at == 0,
        final(st).block_off == old(st).block_off,
        final(st).stood == old(st).stood,
))]
pub fn obj_block_reset(st: &mut ObjBlockState) {
    st.peeked = 0;
    st.seen = 0;
    st.count = 0;
    st.rec0 = 0;
    st.stride = 0;
    st.appearance_at = 0;
}

/// Stand down the static-placeable read-ahead for the current area (`ModelLoad.Stand`).
/// Saturates `stood` to avoid signed wraparound and returns `true` iff the stand-down should be logged.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(should_log =>
    ensures
        final(st).block_off == 1,
        final(st).peeked == 0,
        final(st).stood >= old(st).stood,
        should_log == (old(st).stood < OBJ_STAND_DOWN_LOG_CAP),
))]
pub fn obj_stand_down(st: &mut ObjBlockState) -> bool {
    obj_block_reset(st);
    st.block_off = 1;
    let should_log = st.stood < OBJ_STAND_DOWN_LOG_CAP;
    if st.stood < i32::MAX {
        st.stood += 1;
    }
    should_log
}

/// Overflow-free static-placeable block shape check (`ModelLoad.Shape`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    ensures
        res.ok == 0 || res.ok == 1,
        res.ok != 0 ==> (
            stride >= 2 && app_at >= 0 && app_at <= stride - 2
            && res.count >= 1 && res.count <= OBJ_MAX_RECORDS
            && (res.rec0 as u64) + (res.count as u64) * (stride as u64) <= buf.len() as u64
        ),
))]
pub fn obj_shape_match(
    buf: &[u8],
    cursor: u32,
    appearance: u16,
    stride: i32,
    app_at: i32,
) -> ObjShapeResult {
    let fail = ObjShapeResult {
        ok: 0,
        _pad: [0; 3],
        rec0: 0,
        count: 0,
        _pad2: 0,
    };
    if stride < 2 || app_at < 0 || app_at > stride - 2 {
        return fail;
    }
    let len = buf.len() as u64;
    let cur = cursor as u64;
    let stride_u = stride as u64;
    let min_cur = stride_u + (OBJ_COUNT_BYTES as u64);
    if cur > len || cur < min_cur {
        return fail;
    }
    let rec0 = cur - stride_u;
    let app_off = rec0 + (app_at as u64);
    if app_off + 2 > len || app_off > usize::MAX as u64 - 2 {
        return fail;
    }
    if read_u16_le(buf, app_off as usize) != appearance {
        return fail;
    }
    let cnt_off = rec0 - (OBJ_COUNT_BYTES as u64);
    let count = read_u16_le(buf, cnt_off as usize) as u32;
    if count == 0 || count > OBJ_MAX_RECORDS {
        return fail;
    }
    let cnt_u = count as u64;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((cnt_u as int) * (stride_u as int) <= (u64::MAX as int)) by (nonlinear_arith)
            requires 1 <= cnt_u <= (OBJ_MAX_RECORDS as u64), 2 <= stride_u <= (i32::MAX as u64);
    }
    let total_bytes = cnt_u * stride_u;
    if total_bytes > len - rec0 {
        return fail;
    }
    ObjShapeResult {
        ok: 1,
        _pad: [0; 3],
        rec0: rec0 as u32,
        count,
        _pad2: 0,
    }
}

/// Read record `k`'s `u16` appearance from a validated static-placeable block, overflow-free.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    ensures
        (stride <= 0 || app_at < 0) ==> res.is_none(),
))]
pub fn obj_record_appearance(
    buf: &[u8],
    rec0: u32,
    k: u32,
    stride: i32,
    app_at: i32,
) -> Option<u16> {
    if stride <= 0 || app_at < 0 {
        return None;
    }
    let ku = k as u64;
    let su = stride as u64;
    let ru = rec0 as u64;
    let au = app_at as u64;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((ru as int) + (ku as int) * (su as int) + (au as int) + 2 <= (u64::MAX as int)) by (nonlinear_arith)
            requires
                0 <= ru <= (u32::MAX as u64),
                0 <= ku <= (u32::MAX as u64),
                1 <= su <= (i32::MAX as u64),
                0 <= au <= (i32::MAX as u64);
    }
    let off = ru + ku * su + au;
    if off + 2 > buf.len() as u64 || off > usize::MAX as u64 - 2 {
        return None;
    }
    Some(read_u16_le(buf, off as usize))
}

/// Advance static-placeable verification by one record (`ModelLoad.Track`).
/// Fixes C# 32-bit `at + CountBytes` wraparound check by using 64-bit bounds arithmetic.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    ensures
        res == TRACK_MISMATCH || res == TRACK_CONTINUE || res == TRACK_COMPLETE,
        res == TRACK_COMPLETE ==> final(st).peeked == 0,
))]
pub fn obj_track_step(st: &mut ObjBlockState, buf: &[u8], appearance: u16) -> u8 {
    if st.peeked == 0 || st.count == 0 || st.seen < 0 || st.seen == i32::MAX {
        return TRACK_MISMATCH;
    }
    st.seen += 1;
    let seen_u = st.seen as u32;
    if seen_u >= st.count {
        return TRACK_MISMATCH;
    }
    match obj_record_appearance(buf, st.rec0, seen_u, st.stride, st.appearance_at) {
        Some(got) if got == appearance => {
            if seen_u == st.count - 1 {
                obj_block_reset(st);
                TRACK_COMPLETE
            } else {
                TRACK_CONTINUE
            }
        }
        _ => TRACK_MISMATCH,
    }
}

// ---- ModelLoad.Tiles ----

/// Validate area tile grid dimensions (`ModelLoad.Tiles.PeekTiles`), fixing `(-w) * (-h) > 0`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    ensures
        (width <= 0 || height <= 0) ==> res.is_none(),
        res.is_some() ==> (
            width > 0 && height > 0
            && res.unwrap() >= 1
            && res.unwrap() <= MAX_TILE_RECORDS
            && (res.unwrap() as int) == (width as int) * (height as int)
        ),
))]
pub fn tiles_grid_count(width: i32, height: i32) -> Option<usize> {
    if width <= 0 || height <= 0 {
        return None;
    }
    let w = width as u64;
    let h = height as u64;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((w as int) * (h as int) <= (u64::MAX as int)) by (nonlinear_arith)
            requires 1 <= w <= (i32::MAX as u64), 1 <= h <= (i32::MAX as u64);
    }
    let grid = w * h;
    if grid == 0 || grid > MAX_TILE_RECORDS as u64 {
        None
    } else {
        Some(grid as usize)
    }
}

/// Walk `count` variable-stride tile records from `buf` anchored at `cursor` (`ModelLoad.WalkTiles`),
/// validating `cursor <= buf.len()` (fixing C# missing upper bound!), positive `count`/`tile_count`,
/// every tile id `< tile_count`, and returning the exact FNV-1a area-key fold.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
    ensures
        final(out_ids).len() == old(out_ids).len(),
        out.ok == 0 || out.ok == 1,
        (count <= 0 || count as usize > MAX_TILE_RECORDS || tile_count <= 0) ==> out.ok == 0,
        (cursor as usize > buf.len()) ==> out.ok == 0,
        out.ok != 0 ==> (count > 0 && (count as usize) <= old(out_ids).len()),
        out.ok == 1 ==> (forall|j: int| 0 <= j < count as int ==>
            0 <= final(out_ids)@[j] && final(out_ids)@[j] < tile_count),
))]
pub fn tiles_walk(
    buf: &[u8],
    cursor: u32,
    first_id: i32,
    typed: bool,
    count: i32,
    tile_count: i32,
    out_ids: &mut [i32],
) -> TileWalkOutcome {
    let fail = TileWalkOutcome {
        ok: 0,
        _pad: [0; 7],
        fold: 0,
    };
    if count <= 0 || tile_count <= 0 {
        return fail;
    }
    let n = count as usize;
    if n > MAX_TILE_RECORDS || n > out_ids.len() {
        return fail;
    }
    let ty: u64 = if typed { 1 } else { 0 };
    let step: u64 = 4 + ty;
    let ints: u64 = (TILE_INTS as u64) * step;
    let word: u64 = 2 + ty;
    let len = buf.len() as u64;
    let cur = cursor as u64;
    if cur > len || cur < ints {
        return fail;
    }
    let mut p: u64 = cur - ints;
    if p + ty + 4 > len || p > usize::MAX as u64 - 16 {
        return fail;
    }
    if read_i32_le(buf, (p + ty) as usize) != first_id {
        return fail;
    }
    let mut fold: u64 = FNV1A_SEED;
    let mut k: usize = 0;
    while k < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                fail.ok == 0,
                count > 0 && (count as usize) <= MAX_TILE_RECORDS && tile_count > 0,
                (cursor as usize) <= buf.len(),
                k <= n,
                n == count as usize,
                n <= out_ids.len(),
                out_ids.len() == old(out_ids).len(),
                p <= len,
                len == buf.len() as u64,
                ty <= 1,
                step == 4 + ty,
                ints == 3 * step,
                word == 2 + ty,
                forall|j: int| 0 <= j < k as int ==> 0 <= out_ids@[j] && out_ids@[j] < tile_count,
            ]);
            verus_builtin::decreases(n - k);
        });
        if ints + word > len - p {
            return fail;
        }
        let pu = p as usize;
        let tyu = ty as usize;
        let stepu = step as usize;
        let t = read_i32_le(buf, pu + tyu);
        if t < 0 || t >= tile_count {
            return fail;
        }
        out_ids[k] = t;
        let orient = read_i32_le(buf, pu + stepu + tyu);
        let height = read_i32_le(buf, pu + 2 * stepu + tyu);
        fold = fnv1a_fold(fnv1a_fold(fnv1a_fold(fold, t as i64), orient as i64), height as i64);
        p += ints;
        let flags_raw = read_u16_le(buf, (p as usize) + tyu);
        let flags_byte = (flags_raw & (TILE_FLAG_MASK as u16)) as u8;
        let flags_u32 = flags_byte as u32;
        fold = fnv1a_fold(fold, flags_u32 as i64);
        let pc = popcount_u8(flags_byte) as u64;
        let extra = if ty == 0 { pc } else { pc + pc };
        let advance = word + extra;
        if advance > len - p {
            return fail;
        }
        p += advance;
        k += 1;
    }
    TileWalkOutcome {
        ok: 1,
        _pad: [0; 7],
        fold,
    }
}

/// Reset per-area tile block tracking state while preserving `block_off` and `stood`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    ensures
        final(st).peeked == 0,
        final(st).seen == 0,
        final(st).total == 0,
        final(st).block_off == old(st).block_off,
        final(st).stood == old(st).stood,
))]
pub fn tile_block_reset(st: &mut TileBlockState) {
    st.peeked = 0;
    st.seen = 0;
    st.total = 0;
}

/// Stand down tile read-ahead for the current area (`ModelLoad.StandTile`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(should_log =>
    ensures
        final(st).block_off == 1,
        final(st).peeked == 0,
        final(st).stood >= old(st).stood,
        should_log == (old(st).stood < OBJ_STAND_DOWN_LOG_CAP),
))]
pub fn tile_stand_down(st: &mut TileBlockState) -> bool {
    tile_block_reset(st);
    st.block_off = 1;
    let should_log = st.stood < OBJ_STAND_DOWN_LOG_CAP;
    if st.stood < i32::MAX {
        st.stood += 1;
    }
    should_log
}

/// Advance tile verification by one record (`ModelLoad.TrackTile`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    ensures
        res == TRACK_MISMATCH || res == TRACK_CONTINUE || res == TRACK_COMPLETE,
        res == TRACK_COMPLETE ==> final(st).peeked == 0,
))]
pub fn tile_track_step(st: &mut TileBlockState, ids: &[i32], id: i32) -> u8 {
    if st.peeked == 0 || st.total <= 0 || st.seen < 0 || st.seen == i32::MAX {
        return TRACK_MISMATCH;
    }
    st.seen += 1;
    let seen_u = st.seen as usize;
    if st.seen >= st.total || seen_u >= ids.len() || ids[seen_u] != id {
        return TRACK_MISMATCH;
    }
    if st.seen == st.total - 1 {
        tile_block_reset(st);
        TRACK_COMPLETE
    } else {
        TRACK_CONTINUE
    }
}

#[cfg(verus_keep_ghost)]
verus! {
    /// Proof that extender extra texture slots `11..=14` never collide with frozen `ENV_SLOT = 64`
    /// or engine slots `0..=10`, and that `mtr_slot_mask_add` preserves `mtr_slot_mask_valid`.
    pub fn prove_mtr_extra_slots_disjoint_from_env_slot() {
        assert(MTR_EXTRA_FIRST + MTR_EXTRA_COUNT <= MTR_ENV_SLOT);
        let b11 = mtr_slot_bit_checked(11);
        let b14 = mtr_slot_bit_checked(14);
        let b10 = mtr_slot_bit_checked(10);
        let b15 = mtr_slot_bit_checked(15);
        let b64 = mtr_slot_bit_checked(MTR_ENV_SLOT);
        assert(b11.is_some());
        assert(b14.is_some());
        assert(b10.is_none());
        assert(b15.is_none());
        assert(b64.is_none());
        assert((0u64 & !0x7800u64) == 0u64) by (bit_vector);
        let m1 = mtr_slot_mask_add(0, 11);
        assert(m1.is_some());
        let ok1 = mtr_slot_mask_valid(m1.unwrap());
        assert(ok1);
        let m2 = mtr_slot_mask_add(m1.unwrap(), MTR_ENV_SLOT);
        assert(m2.is_none());
    }
}

// ===========================================================================
// Unit Tests
// ===========================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mdl_tokens_next_line_and_words_match_selfcheck() {
        let d = b"  hello 1 2\n# dropped\n\n\tworld\r\n";
        let l0 = mdl_next_line(d, 0);
        assert_eq!(l0.dropped, 0);
        let s0 = &d[l0.start..l0.end];
        assert_eq!(&s0[..mdl_first_word_end(s0)], b"hello");

        let l1 = mdl_next_line(d, l0.next_at);
        assert_eq!(l1.dropped, 1);
        let l2 = mdl_next_line(d, l1.next_at);
        assert_eq!(l2.dropped, 1);
        let l3 = mdl_next_line(d, l2.next_at);
        assert_eq!(l3.dropped, 0);
        assert_eq!(&d[l3.start..l3.end], b"world");
        assert_eq!(l3.next_at, d.len());

        let l4 = mdl_next_line(d, d.len() + 10);
        assert_eq!(l4.dropped, 1);
        assert_eq!(l4.next_at, d.len());

        assert_eq!(mdl_count_words(b" a  b\tc "), 3);
        assert_eq!(mdl_count_words(b"a\0 b c"), 1);
        assert_eq!(mdl_word_at(b"a\0b", 1).found, 0);
        assert_eq!(mdl_word_at(b"a b", -1).found, 0);
    }

    #[test]
    fn mdl_tokens_int_bool_float_prefix_and_classifiers() {
        assert_eq!(mdl_parse_int_or_bool(b"3.7", 9), 3);
        assert_eq!(mdl_parse_int_or_bool(b"tRuE", 9), 1);
        assert_eq!(mdl_parse_int_or_bool(b"FaLsE", 9), 0);
        assert_eq!(mdl_parse_int_or_bool(b"maybe", 9), 9);

        let pos_ov = mdl_scan_int(b"999999999999999999999", 0, 7);
        assert_eq!(pos_ov.matched, 1);
        assert_eq!(pos_ov.value, i32::MAX);
        let neg_ov = mdl_scan_int(b"-999999999999999999999", 0, 7);
        assert_eq!(neg_ov.matched, 1);
        assert_eq!(neg_ov.value, i32::MIN);
        let min_exact = mdl_scan_int(b"-2147483648", 0, 7);
        assert_eq!(min_exact.matched, 1);
        assert_eq!(min_exact.value, i32::MIN);

        assert!(mdl_parse_bool(b"yes", true));
        assert!(!mdl_parse_bool(b"yes", false));
        assert!(mdl_parse_bool(b"TRUE", false));
        assert!(mdl_parse_bool(b"1", false));
        assert!(!mdl_parse_bool(b"0", true));

        assert_eq!(mdl_float_prefix_end(b"1.5abc", 0), 3);
        assert_eq!(mdl_float_prefix_end(b"1.#INF", 0), 2);
        assert_eq!(mdl_float_prefix_end(b"1e", 0), 1);
        assert_eq!(mdl_float_prefix_end(b"2e2", 0), 3);
        assert_eq!(mdl_float_prefix_end(b".", 0), 0);
        assert_eq!(mdl_float_prefix_end(b".5", 0), 2);
        assert_eq!(mdl_float_prefix_end(b"-infinityX", 0), 9);

        assert_eq!(mdl_classify_node_kind(b"TriMesh"), MDL_NODE_TRIMESH);
        assert_eq!(mdl_classify_node_kind(b"DANGLYMESH"), MDL_NODE_DANGLY);
        assert_eq!(mdl_classify_node_kind(b"aabb"), MDL_NODE_AABB);
        assert_eq!(mdl_classify_node_kind(b"unknown"), MDL_NODE_DUMMY);

        assert_eq!(mdl_classify_model_type(b"Tile"), 2);
        assert_eq!(mdl_classify_model_type(b"Character"), 4);
        assert_eq!(mdl_classify_model_type(b"effects"), 1);
        assert_eq!(mdl_classify_model_type(b"DOOR"), 8);
        assert_eq!(mdl_classify_model_type(b"tile extra"), 0);

        assert_eq!(mdl_classify_render_hint(b"NormalAndSpecMapped"), 2);
        assert_eq!(mdl_classify_render_hint(b"normaltangents"), 3);
        assert_eq!(mdl_classify_render_hint(b"none"), 1);
        assert_eq!(mdl_classify_render_hint(b"other"), 0);

        assert_eq!(mdl_classify_top_command(b"newmodel"), MDL_CMD_NEWMODEL);
        assert_eq!(mdl_classify_top_command(b"NEWMODEL"), MDL_CMD_NONE);
        assert_eq!(mdl_classify_top_command(b"beginwalkmeshgeom"), MDL_CMD_BEGINWALKMESHGEOM);
    }

    #[test]
    fn mdl_ascii_graph_cycle_prune_reorder_and_bounds() {
        assert_eq!(mdl_blob_slice_fits(10, 100, i32::MAX, 16), None);
        assert_eq!(mdl_blob_slice_fits(10, 100, 5, 16), Some(80));
        assert_eq!(mdl_blob_slice_fits(21, 100, 5, 16), None);

        let c = mdl_cap_elements(2_000_000_000, 100, 12, false);
        assert_eq!(c.clamped, 1);
        assert_eq!(c.count, 50);

        assert!(!mdl_track_fits(MDL_CTL_POSITION, 1, false, 2, 2));
        assert!(mdl_track_fits(MDL_CTL_POSITION, 3, false, 2, 6));
        assert!(!mdl_track_fits(MDL_CTL_ORIENTATION, 3, false, 1, 3));
        assert!(mdl_track_fits(MDL_CTL_ORIENTATION, 4, true, 1, 12));

        let mut parents = [-1, 2, 1, 99];
        let cuts = mdl_break_parent_cycles(&mut parents);
        assert!(cuts >= 2);
        assert_eq!(parents[0], -1);
        assert_eq!(parents[3], -1);
        for i in 0..parents.len() {
            let mut cur = i as i32;
            let mut hops = 0;
            while cur >= 0 && hops <= parents.len() {
                cur = parents[cur as usize];
                hops += 1;
            }
            assert!(cur < 0);
        }

        let ap = [-1, 0, 1, 2, 0];
        let mut keep = [0u8; 5];
        let mut clear = [0u8; 5];
        let mut remap = [0i32; 5];
        let kept = mdl_prune_to_anim_root(&ap, 2, &mut keep, &mut clear, &mut remap);
        assert_eq!(kept, 4);
        assert_eq!(keep, [1, 1, 1, 1, 0]);
        assert_eq!(clear, [1, 1, 0, 0, 0]);
        assert_eq!(remap, [0, 1, 2, 3, -1]);

        let is_mesh = [0u8, 1, 0, 1, 1];
        let trans = [0, 2, 0, 0, 5];
        let mut kids = [1, 2, 4, 3, 0];
        assert!(mdl_reorder_children(&mut kids, &is_mesh, &trans));
        assert_eq!(is_mesh[kids[0] as usize], 0);
        assert_eq!(is_mesh[kids[1] as usize], 0);
        assert_eq!(kids[2], 3);
        assert_eq!(kids[3], 1);
        assert_eq!(kids[4], 4);

        let mut big_mesh = vec![1u8; 64];
        big_mesh[63] = 0;
        let mut big_trans: Vec<i32> = (0..64).rev().collect();
        big_trans[0] = 100;
        let mut big_kids: Vec<i32> = (0..64).collect();
        assert!(mdl_reorder_children(&mut big_kids, &big_mesh, &big_trans));
        assert_eq!(big_kids[0], 63);
    }

    #[test]
    fn mdl_post_touch_degenerate_bone_and_math() {
        let v0 = [0, 0, 1];
        let v1 = [1, 2, 1];
        let v2 = [2, 3, 2];
        let mut at = [0i32; 5];
        let total = mdl_build_touch_counts(&v0, &v1, &v2, 4, &mut at).unwrap();
        let mut list = vec![0i32; total];
        assert!(mdl_build_touch_fill(&v0, &v1, &v2, 4, &at, &mut list));
        assert_eq!(list[at[1] as usize], 0);
        assert_eq!(list[at[1] as usize + 1], 2);
        assert_eq!(list[at[1] as usize + 2], -1);

        let mut keep = [0i32; 3];
        let kept = mdl_purge_degenerate_faces(&v0, &v1, &v2, &mut keep);
        assert_eq!(kept, 2);
        assert_eq!(&keep[..kept], &[0, 1]);

        assert_eq!(mdl_skin_bone_slot_index(0x4000_0000, 0, 16), None);
        assert_eq!(mdl_skin_bone_slot_index(0x2000_0000, 0, 16), None);
        assert_eq!(mdl_skin_bone_slot_index(-1, 0, 16), None);
        assert_eq!(mdl_skin_bone_slot_index(2, 3, 16), Some(11));
        assert_eq!(mdl_skin_bone_slot_index(4, 0, 16), None);

        let near_unit = mdl_normalize_vec3([1.000001, 0.0, 0.0]);
        assert!((near_unit[0] - 1.000001).abs() < 1e-7);
        assert_eq!(mdl_normalize_vec3([0.0, 0.0, 0.0]), [1.0, 0.0, 0.0]);
        assert_eq!(mdl_normalize_vec3([f32::NAN, 0.0, 0.0]), [1.0, 0.0, 0.0]);

        assert_eq!(mdl_pack_color_rgb([1.0, 0.5, 0.0]), 0xFF00_80FF);
        let q = mdl_axis_angle_to_quat(0.0, 0.0, 1.0, 0.0);
        assert!((q[3] - 1.0).abs() < 1e-6 && q[2].abs() < 1e-6);
    }

    #[test]
    fn nwsync_validation_framing_and_path_safety() {
        let valid_sha = b"0123456789abcdef0123456789ABCDEF01234567";
        assert!(nwsync_is_valid_sha1_hex(valid_sha));
        assert!(!nwsync_is_valid_sha1_hex(b"0123456789abcdef0123456789ABCDEF0123456g"));
        assert!(!nwsync_is_valid_sha1_hex(b"short"));
        assert_eq!(nwsync_sha1_prefix_u64(valid_sha), Some(0x0123_4567_89AB_CDEF));
        let pk = nwsync_parse_pack_key(valid_sha);
        assert_eq!(pk.ok, 1);
        assert_eq!(pk.a, 0x0123_4567_89AB_CDEF);
        assert_eq!(pk.b, 0x0123_4567_89AB_CDEF);
        assert_eq!(pk.c, 0x0123_4567);

        let mut rr = [0u8; 16];
        assert_eq!(nwsync_normalize_resref(b"CX_Check", &mut rr), 8);
        assert_eq!(&rr[..8], b"cx_check");
        assert_eq!(nwsync_normalize_resref(b"abc\0DEF", &mut rr), 3);
        assert_eq!(&rr[..3], b"abc");
        assert_eq!(nwsync_normalize_resref(b"0123456789abcdefX", &mut rr), 0);

        assert_eq!(nwsync_classify_sqlite_path(b"/var/nwn/nwsync/nwsyncmeta.sqlite3"), NWSYNC_DB_META);
        assert_eq!(nwsync_classify_sqlite_path(b"D:\\nwn\\nwsync\\NWSYNCMETA.SQLITE3"), NWSYNC_DB_META);
        assert_eq!(nwsync_classify_sqlite_path(b"/tmp/nwsync/nwsyncdata_0.sqlite3"), NWSYNC_DB_SHARD);
        assert_eq!(nwsync_classify_sqlite_path(b"D:\\nwsync\\nwsyncdata_12.sqlite3"), NWSYNC_DB_SHARD);
        assert_eq!(nwsync_classify_sqlite_path(b"/tmp/nwsync/nwsyncdata_0.sqlite3-wal"), NWSYNC_DB_NONE);
        assert_eq!(nwsync_classify_sqlite_path(b"/tmp/nwsync/nwsyncdata_x.sqlite3"), NWSYNC_DB_NONE);

        assert!(nwsync_is_safe_rel_path(b"nwsyncdata_0.sqlite3"));
        assert!(nwsync_is_safe_rel_path(b"sub/file..txt"));
        assert!(!nwsync_is_safe_rel_path(b"../escape.sqlite3"));
        assert!(!nwsync_is_safe_rel_path(b"a\\..\\b"));
        assert!(!nwsync_is_safe_rel_path(b"/abs/path"));
        assert!(!nwsync_is_safe_rel_path(b"C:\\abs\\path"));
        assert!(!nwsync_is_safe_rel_path(b"bad\0nul"));

        let mut blob = [0u8; 28];
        blob[0..4].copy_from_slice(&NSYC_MAGIC.to_le_bytes());
        blob[4..8].copy_from_slice(&NSYC_VERSION.to_le_bytes());
        blob[8..12].copy_from_slice(&NSYC_PROVIDER_ZSTD.to_le_bytes());
        blob[12..16].copy_from_slice(&96u32.to_le_bytes());
        blob[16..20].copy_from_slice(&1u32.to_le_bytes());
        blob[20..24].copy_from_slice(&0u32.to_le_bytes());
        let ok = nwsync_validate_nsyc_header(&blob);
        assert_eq!(ok.err, NSYC_ERR_OK);
        assert_eq!(ok.plain_size, 96);
        assert_eq!(ok.frame_offset, 24);
        assert_eq!(ok.frame_len, 4);

        assert_eq!(nwsync_validate_nsyc_header(&blob[..24]).err, NSYC_ERR_EMPTY_FRAME);
        assert_eq!(nwsync_validate_nsyc_header(&blob[..23]).err, NSYC_ERR_SHORT);

        blob[12..16].copy_from_slice(&(-1i32 as u32).to_le_bytes());
        assert_eq!(nwsync_validate_nsyc_header(&blob).err, NSYC_ERR_PLAIN_SIZE);
    }

    #[test]
    fn mtr_extra_slots_and_parameters_disjoint_from_env_slot() {
        let l1 = b"texture11 plc_ao";
        let p1 = mtr_parse_extra_texture_line(l1);
        assert_eq!(p1.matched, 1);
        assert_eq!(p1.slot_num, 11);
        assert_eq!(p1.slot_idx, 0);
        assert_eq!(&l1[p1.name_start..p1.name_start + p1.name_len], b"plc_ao");

        let l2 = b"  Texture12\tbar_ao  trailing";
        let p2 = mtr_parse_extra_texture_line(l2);
        assert_eq!(p2.matched, 1);
        assert_eq!(p2.slot_num, 12);
        assert_eq!(&l2[p2.name_start..p2.name_start + p2.name_len], b"bar_ao");

        assert_eq!(mtr_parse_extra_texture_line(b"texture9 engine_owned").matched, 0);
        assert_eq!(mtr_parse_extra_texture_line(b"texture100 too_far").matched, 0);
        assert_eq!(mtr_parse_extra_texture_line(b"texture11x junk").matched, 0);
        assert_eq!(mtr_parse_extra_texture_line(b"texture64 env_collision").matched, 0);

        let l4 = b"texture14 0123456789abcdefXYZ";
        let p4 = mtr_parse_extra_texture_line(l4);
        assert_eq!(p4.matched, 1);
        assert_eq!(p4.slot_num, 14);
        assert_eq!(p4.name_len, 16);
        assert_eq!(&l4[p4.name_start..p4.name_start + p4.name_len], b"0123456789abcdef");

        let snow = mtr_parse_cx_parameter_line(b"  parameter int CxSnowCover 1 ");
        assert_eq!(snow.kind, MTR_PARAM_CX_SNOW_COVER);
        assert_eq!(snow.value, 1);
        let rain = mtr_parse_cx_parameter_line(b"parameter INT cxrainwetness 2");
        assert_eq!(rain.kind, MTR_PARAM_CX_RAIN_WETNESS);
        assert_eq!(rain.value, 2);
        assert_eq!(mtr_parse_cx_parameter_line(b"parameter float CxSnowCover 1.0").kind, MTR_PARAM_NONE);

        let m = mtr_slot_mask_add(0, 11).unwrap();
        let m = mtr_slot_mask_add(m, 14).unwrap();
        assert!(mtr_slot_mask_valid(m));
        assert_eq!(mtr_slot_mask_add(m, MTR_ENV_SLOT), None);
        assert_eq!(mtr_slot_mask_add(m, 10), None);
        assert_eq!(mtr_slot_mask_add(m, 15), None);
        assert!(!mtr_slot_mask_valid(1u64 << 0));
    }

    #[test]
    fn raster_obj_and_tiles_validators() {
        let rows = [1, 0];
        let ok = raster_validate_plt_inputs(16, 16, 4, &rows, 2);
        assert_eq!(ok.ok, 1);
        assert_eq!(ok.pixel_count, 256);
        assert_eq!(ok.palette_bytes, 2048);

        assert_eq!(raster_validate_plt_inputs(16, 16, 2, &[2, 0], 2).err, RASTER_PLT_ROW_OOB);
        assert_eq!(raster_validate_plt_inputs(16, 16, 0, &[0x0040_0000], 1).err, RASTER_PLT_ROW_OOB);
        assert_eq!(raster_validate_plt_inputs(16, 16, 4, &rows, -1).err, RASTER_PLT_BAD_LAYERS);
        assert_eq!(raster_validate_plt_inputs(16, 16, 4, &[-1], 1).err, RASTER_PLT_NEG_ROW);

        assert_eq!(raster_first_diff(b"abcd", b"abXd"), 2);
        assert_eq!(raster_first_diff(b"abc", b"abc"), 3);

        let mut bs = vec![0u8; 8 + 2 + 3 * OBJ_PLAIN_STRIDE as usize];
        let rec0: u32 = 10;
        bs[8..10].copy_from_slice(&3u16.to_le_bytes());
        let kinds = [1234u16, 77u16, 1234u16];
        for (k, &kind) in kinds.iter().enumerate() {
            let off = rec0 as usize + k * OBJ_PLAIN_STRIDE as usize + OBJ_PLAIN_APP_AT as usize;
            bs[off..off + 2].copy_from_slice(&kind.to_le_bytes());
        }
        let cursor = rec0 + OBJ_PLAIN_STRIDE as u32;
        let sm = obj_shape_match(&bs, cursor, 1234, OBJ_PLAIN_STRIDE, OBJ_PLAIN_APP_AT);
        assert_eq!(sm.ok, 1);
        assert_eq!(sm.rec0, rec0);
        assert_eq!(sm.count, 3);

        let mut st = ObjBlockState {
            rec0: sm.rec0,
            count: sm.count,
            stride: OBJ_PLAIN_STRIDE,
            appearance_at: OBJ_PLAIN_APP_AT,
            seen: 0,
            peeked: 1,
            block_off: 0,
            _pad: [0; 2],
            stood: 0,
        };
        assert_eq!(obj_track_step(&mut st, &bs, 77), TRACK_CONTINUE);
        assert_eq!(obj_track_step(&mut st, &bs, 1234), TRACK_COMPLETE);
        assert_eq!(st.peeked, 0);

        assert_eq!(tiles_grid_count(-4, -4), None);
        assert_eq!(tiles_grid_count(32, 32), Some(1024));

        let flags = [0x0000u16, 0x00ff, 0x0081, 0x1234];
        let ids = [17i32, 0, 499, 42];
        let mut tb = vec![0u8; 8];
        for k in 0..4 {
            tb.extend_from_slice(&ids[k].to_le_bytes());
            tb.extend_from_slice(&0i32.to_le_bytes());
            tb.extend_from_slice(&0i32.to_le_bytes());
            tb.extend_from_slice(&flags[k].to_le_bytes());
            let extra = flags[k].to_le_bytes()[0].count_ones() as usize;
            tb.resize(tb.len() + extra, 0);
        }
        let mut out_ids = [0i32; 4];
        let res = tiles_walk(&tb, 8 + 12, 17, false, 4, 500, &mut out_ids);
        assert_eq!(res.ok, 1);
        assert_eq!(out_ids, ids);
        assert_eq!(tiles_walk(&tb, (tb.len() + 100) as u32, 17, false, 4, 500, &mut out_ids).ok, 0);
    }

    #[test]
    fn mdl_break_cycles_all_topologies_nwsync_all_errors_and_raster_tga_helpers() {
        // Parent cycle topologies: empty, self-loop, 3-cycle, lasso, i32::MIN.
        let mut empty: [i32; 0] = [];
        assert_eq!(mdl_break_parent_cycles(&mut empty), 0);

        let mut self_loop = [0i32];
        assert_eq!(mdl_break_parent_cycles(&mut self_loop), 1);
        assert_eq!(self_loop, [-1]);

        let mut tri_cycle = [1i32, 2, 0];
        assert_eq!(mdl_break_parent_cycles(&mut tri_cycle), 1);
        assert!(tri_cycle.contains(&-1));

        let mut lasso = [1i32, 2, 1];
        assert_eq!(mdl_break_parent_cycles(&mut lasso), 1);
        for i in 0..lasso.len() {
            assert_ne!(lasso[i], i as i32);
        }

        let mut extreme = [i32::MIN, i32::MAX, 2];
        assert_eq!(mdl_break_parent_cycles(&mut extreme), 3);
        assert_eq!(extreme, [-1, -1, -1]);

        // Path traversal mixed separators, tails, Windows relative drive letter.
        assert!(!nwsync_is_safe_rel_path(b""));
        assert!(!nwsync_is_safe_rel_path(b".."));
        assert!(!nwsync_is_safe_rel_path(b"a/.."));
        assert!(!nwsync_is_safe_rel_path(b"a\\.."));
        assert!(!nwsync_is_safe_rel_path(b"a/..\\b"));
        assert!(!nwsync_is_safe_rel_path(b"a\\../b"));
        assert!(!nwsync_is_safe_rel_path(b"C:rel"));
        assert!(!nwsync_is_safe_rel_path(b"a/\0b"));
        assert!(nwsync_is_safe_rel_path(b"a/.../b"));
        assert!(nwsync_is_safe_rel_path(b"sub/dir/file.dat"));

        // nwsync_should_enqueue_pack boundaries.
        assert!(nwsync_should_enqueue_pack(RESTYPE_MDL, 128, 1024, false));
        assert!(!nwsync_should_enqueue_pack(RESTYPE_MDL, 128, 1024, true)); // background
        assert!(!nwsync_should_enqueue_pack(RESTYPE_MDL, 0, 1024, false)); // empty
        assert!(!nwsync_should_enqueue_pack(RESTYPE_MDL, -5, 1024, false)); // negative
        assert!(!nwsync_should_enqueue_pack(RESTYPE_MDL, 1025, 1024, false)); // over cap
        assert!(!nwsync_should_enqueue_pack(0xFFFF, 128, 1024, false)); // non-packable

        // nwsync_validate_nsyc_header: every error branch + unaligned slice (&buf[1..]).
        let make_hdr = |magic: u32, ver: u32, prov: u32, plain: i32, flags: u32, extra: usize| -> Vec<u8> {
            let mut b = vec![0u8; 24 + extra];
            b[0..4].copy_from_slice(&magic.to_le_bytes());
            b[4..8].copy_from_slice(&ver.to_le_bytes());
            b[8..12].copy_from_slice(&prov.to_le_bytes());
            b[12..16].copy_from_slice(&(plain as u32).to_le_bytes());
            b[16..20].copy_from_slice(&flags.to_le_bytes());
            b
        };
        assert_eq!(nwsync_validate_nsyc_header(&make_hdr(0xDEAD_BEEF, NSYC_VERSION, NSYC_PROVIDER_ZSTD, 64, 1, 4)).err, NSYC_ERR_HEADER);
        assert_eq!(nwsync_validate_nsyc_header(&make_hdr(NSYC_MAGIC, 99, NSYC_PROVIDER_ZSTD, 64, 1, 4)).err, NSYC_ERR_HEADER);
        assert_eq!(nwsync_validate_nsyc_header(&make_hdr(NSYC_MAGIC, NSYC_VERSION, 0x1234_5678, 64, 1, 4)).err, NSYC_ERR_PROVIDER);
        assert_eq!(nwsync_validate_nsyc_header(&make_hdr(NSYC_MAGIC, NSYC_VERSION, NSYC_PROVIDER_ZSTD, 0, 1, 4)).err, NSYC_ERR_PLAIN_SIZE);
        assert_eq!(nwsync_validate_nsyc_header(&make_hdr(NSYC_MAGIC, NSYC_VERSION, NSYC_PROVIDER_ZSTD, 64, 0, 4)).err, NSYC_ERR_ZSTD_SUB);
        // Unaligned offset (&padded[1..]) succeeds identically.
        let good = make_hdr(NSYC_MAGIC, NSYC_VERSION, NSYC_PROVIDER_ZSTD, 128, 1, 8);
        let mut padded = vec![0xAAu8];
        padded.extend_from_slice(&good);
        let unaligned_ok = nwsync_validate_nsyc_header(&padded[1..]);
        assert_eq!(unaligned_ok.err, NSYC_ERR_OK);
        assert_eq!(unaligned_ok.plain_size, 128);
        assert_eq!(unaligned_ok.frame_len, 8);

        // Raster TGA helpers: post_classify, fields_agree, prepare_tga_eligible.
        assert_eq!(raster_tga_post_classify(0, 16, 4, 0, 18 + 64), RASTER_POST_NO_PIXELS);
        assert_eq!(raster_tga_post_classify(16, 16, 0, 0, 18 + 512), RASTER_POST_NO_PIXELS);
        assert_eq!(raster_tga_post_classify(16, 16, 4, 250, 18 + 10), RASTER_POST_ID_OVERRUN);
        assert_eq!(raster_tga_post_classify(16, 16, 4, 0, 18 + 16 * 16 * 4), RASTER_POST_OK);
        assert_eq!(raster_tga_post_classify(16, 16, 3, 2, 18 + 2 + 16 * 16 * 3), RASTER_POST_OK);

        assert!(raster_tga_fields_agree(true, 18, 18, 1, 2, 1024, 0, 0, 0, 0, 18, 1042, 1024, 18));
        assert!(raster_tga_fields_agree(true, 18, 18, 1, 10, 1024, 1024, 1, 1, 0, 0, 1042, 1024, 18));
        assert!(!raster_tga_fields_agree(false, 18, 18, 1, 2, 1024, 0, 0, 0, 0, 18, 1042, 1024, 18));
        assert!(!raster_tga_fields_agree(true, 18, 18, 1, 2, 1024, 0, 1, 0, 0, 18, 1042, 1024, 18));

        assert_eq!(raster_prepare_tga_eligible(0, false, false, 4, 16, 16), RASTER_PREP_OK);
        assert_eq!(raster_prepare_tga_eligible(1, false, false, 4, 16, 16), RASTER_PREP_NOT_PIXELS);
        assert_eq!(raster_prepare_tga_eligible(0, true, false, 4, 16, 16), RASTER_PREP_BEYOND_NOT_OWNED);
        assert_eq!(raster_prepare_tga_eligible(0, false, false, 2, 16, 16), RASTER_PREP_BAD_PX);
        assert_eq!(raster_prepare_tga_eligible(0, false, false, 4, 0, 16), RASTER_PREP_EMPTY_OR_OVERFLOW);
    }
}
