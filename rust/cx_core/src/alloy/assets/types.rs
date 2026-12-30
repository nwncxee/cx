#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

// ===========================================================================
// Constants
// ===========================================================================

/// Maximum nodes one ASCII model may declare.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MDL_MAX_NODES: usize = 65_536;

/// Maximum node hierarchy depth.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MDL_MAX_DEPTH: usize = 256;

/// Maximum walkmesh AABB recursion depth.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MDL_MAX_AABB_DEPTH: usize = 128;

/// Maximum walkmesh AABB nodes.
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

/// Top-level ASCII `.mdl` command ordinals.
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

/// Background readers of the store at once while an area loads. Measured with 634 textures of a real store beside an engine
/// that asks for a model every 5 ms, on a disk that gives 125 MiB/s: three that give way to it between two requests bring 115
/// MiB/s and one brings 99, and the engine's reads take 5 ms instead of 0.7, against 20 beside six that do not give way. A disk
/// of 600 MiB/s gives one reader half of that.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const NWSYNC_LOAD_BG_CAP: i32 = 3;
/// And in play, so that a read the game waits for finds the disk with one request before it at most.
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

/// One step of a SQLite rowid lookup (`sqlite_rowid_step`).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SqlitePageStep {
    /// `SQLITE_STEP_NONE`, `SQLITE_STEP_CHILD` or `SQLITE_STEP_FOUND`.
    pub kind: u32,
    /// The child page to read next, or the row's first overflow page (0 when it has none).
    pub page: u32,
    /// How many overflow pages the row has.
    pub pages: u32,
}

/// The lookup ended without the row: it is absent, or the page did not parse.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SQLITE_STEP_NONE: u32 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SQLITE_STEP_CHILD: u32 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SQLITE_STEP_FOUND: u32 = 2;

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

    pub(super) proof fn lemma_cut_count_bounds(orig: Seq<i32>, cur: Seq<i32>, upto: int)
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

    pub(super) proof fn lemma_cut_count_eq_init(orig: Seq<i32>, upto: int)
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

    pub(super) proof fn lemma_cut_count_update_to_neg1(orig: Seq<i32>, cur: Seq<i32>, idx: int, upto: int)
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
pub(super) fn read_u16_le(b: &[u8], off: usize) -> u16 {
    (b[off] as u16) | ((b[off + 1] as u16) << 8)
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        off + 4 <= b.len(),
    ensures
        r == spec_u32_le(b@, off as int),
))]
pub(super) fn read_u32_le(b: &[u8], off: usize) -> u32 {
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
pub(super) fn read_i32_le(b: &[u8], off: usize) -> i32 {
    read_u32_le(b, off) as i32
}

#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <= 8,
))]
pub(super) fn popcount_u8(x: u8) -> u32 {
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
pub(super) fn fnv1a_fold(h: u64, v: i64) -> u64 {
    (h ^ (v as u64)).wrapping_mul(FNV1A_PRIME)
}
