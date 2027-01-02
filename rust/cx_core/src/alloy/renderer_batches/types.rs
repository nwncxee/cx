//! Shared constants, `#[repr(C)]` ABI-safe POD structs, and Verus external type
//! specifications for `alloy::renderer_batches` (Phase 19 Slice 1).
//!
//! Covers:
//! - `AlloyRenderer.Batches.cs` (sort keys, bucket routing, cut census, static cache, bulk sort)
//! - `AlloyRenderer.Uniforms.cs` & `PassBlock.cs` (`CxPass` std140 layout, fog & border packing)
//! - `DrawRecordBlock.cs` (`CxDraw` 72-float / 288-byte std430 record layout & `WritePerFrame`)
//! - `ParamRow.cs` (`Ext2.Y` ORM/footprints bit packing & parameter dispatch)
//! - `Issue.cs` (AO/OIT/content-variant/blend classifiers & draw-upload planning)
//! - `RecordUploads.cs` (record upload reason & telemetry state machine)

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

// ===========================================================================
// 1. Capacity, Class & Static-Cache Constants (Verus-visible)
// ===========================================================================

/// Maximum owned draw slots (`AlloyRenderer.MaxOwned`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_OWNED: i32 = 163_840;

/// Maximum distinct VDO/VAO buckets (`AlloyRenderer.MaxVdos`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_VDOS: i32 = 4_096;

/// Maximum material sort keys (`AlloyRenderer.MaxMats`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_MATS: i32 = 16_384;

/// Maximum map texture slots per draw record (`AlloyRenderer.MapSlots = TextureSlots.MapCount`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAP_SLOTS: usize = 7;

/// Maximum SceneDb objects (`SceneDb.MaxObjects = 1 << 16`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_OBJECTS: i32 = 65_536;

/// Maximum SceneDb parts (`SceneDb.MaxParts = 1 << 19`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_PARTS: i32 = 524_288;

/// Engine `primTypeTranslationTable` entry count (`AlloyRenderer.PrimTypes`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PRIM_TYPES: i32 = 7;

/// Initial `(feature, primitive)` bucket count (`AlloyRenderer.InitialFeatCount`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const INITIAL_FEAT_COUNT: i32 = 130;

/// Maximum safe `feat_ceiling` such that `(feat_ceiling + 1) * PRIM_TYPES - 1 <= i32::MAX`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_FEAT_CEILING: i32 = 306_783_377;

/// `AlloyClass` discriminants matching C# `AlloyClass` enum.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CLASS_OPAQUE: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CLASS_CUTOUT: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CLASS_BLENDED: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CLASS_WATER: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CLASS_ADDITIVE: u8 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CLASS_GLASS: u8 = 5;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CLASS_COUNT: u8 = 6;

/// Static cache bucket counts (`StaticOcBuckets`, `StaticBlendBucket`, `StaticCacheBuckets`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STATIC_OC_BUCKETS: usize = 5;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STATIC_BLEND_BUCKET: usize = 5;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STATIC_CACHE_BUCKETS: usize = 6;

/// Volatile static slot backoff constants (`StaticDenyCooldown1`, `StaticDenyPermanent`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STATIC_DENY_COOLDOWN1: i32 = 120;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STATIC_DENY_PERMANENT: i32 = i32::MAX;


// ===========================================================================
// 2. Sort-Key Bitfield Multipliers & Masks (Verus-visible)
// ===========================================================================

/// Bits of an enrollment rank or run position (`AlloyRenderer.SlotBits = 18`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SLOT_BITS: u32 = 18;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SLOT_MOD: u64 = 262_144; // 1 << 18
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SLOT_MAX: i32 = 262_143; // (1 << 18) - 1

/// Bits of an OIT object id (`index + 1`, `AlloyRenderer.GobBits = 17`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GOB_BITS: u32 = 17;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GOB_MOD: u64 = 131_072; // 1 << 17
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GOB_MAX: i32 = 131_071; // (1 << 17) - 1

/// `BlendRankOf` field multipliers (`GroupShift = 36`, `GobShift = 19`, `DisShift = 18`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BLEND_RANK_DIS_MUL: u64 = 262_144; // 1 << 18
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BLEND_RANK_GOB_MUL: u64 = 524_288; // 1 << 19
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BLEND_RANK_GROUP_MUL: u64 = 68_719_476_736; // 1 << 36
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BLEND_RANK_MAX: u64 = 2 * BLEND_RANK_GROUP_MUL; // 2 << 36

/// `BlendComp` field multipliers (`rank << 19 | pos << 1 | dis`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BLEND_COMP_RANK_MUL: u64 = 524_288; // 1 << 19
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BLEND_COMP_POS_MUL: u64 = 2; // 1 << 1

/// `BlendTieOf` field constants (top 10 bits = `TransparencyHint`, low 22 bits = `part`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BLEND_TIE_HINT_MAX: i32 = 1_023;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BLEND_TIE_PART_MOD: u32 = 4_194_304; // 1 << 22
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BLEND_TIE_PART_MAX: i32 = 4_194_303; // (1 << 22) - 1

/// `OitStateRankOf` 18-bit packing multipliers (`lit > noCull > feat > vao > wash`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OIT_LIT_MUL: i32 = 131_072; // 1 << 17
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OIT_NOCULL_MUL: i32 = 65_536; // 1 << 16
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OIT_FEAT_MUL: i32 = 32; // 1 << 5
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OIT_FEAT_MAX: i32 = 2_047;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OIT_VAO_MUL: i32 = 8; // 1 << 3
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OIT_VAO_MOD: i32 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OIT_WASH_MAX: i32 = 7;

/// `PackBlendKey` byte-lane multipliers (`wash << 16 | src << 8 | dst`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BLEND_KEY_WASH_MUL: i32 = 65_536; // 1 << 16
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const BLEND_KEY_SRC_MUL: i32 = 256; // 1 << 8

// ===========================================================================
// 3. Cut-Census & Issue Constants (Verus-visible)
// ===========================================================================

/// Number of tracked batch-cut reasons (`Counters.CutTermCount = 11`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CUT_TERM_COUNT: usize = 11;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CUT_TERM_VAO: usize = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CUT_TERM_FEAT: usize = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CUT_TERM_DISSOLVE: usize = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CUT_TERM_BLEND: usize = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CUT_TERM_CULL: usize = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CUT_TERM_PRIM: usize = 5;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CUT_TERM_LIT: usize = 6;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CUT_TERM_TEX: usize = 7;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CUT_TERM_GOB: usize = 8;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CUT_TERM_A2C: usize = 9;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CUT_TERM_DECAL: usize = 10;

/// Bitmask covering all 11 valid cut-term bits (`(1 << 11) - 1 = 0x7FF`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CUT_MASK_ALL: u16 = 0x7FF;

/// Cut-census destination counter bucket discriminants.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CUT_BUCKET_NONE: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CUT_BUCKET_OPAQUE_CUTOUT: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CUT_BUCKET_BLENDED: u8 = 2;

/// `Issue.AoWhy` return codes.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const AO_IN: i32 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const AO_CUTOUT: i32 = -1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const AO_OUT_OF_PREPASS: i32 = -2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const AO_BLENDED: i32 = -3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const AO_KEYHOLE: i32 = -4;

/// Aurora blend-mode indices (`Issue.AuroraSrcAlpha`, etc.).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const AURORA_SRC_ALPHA: i32 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const AURORA_ONE_MINUS_SRC_ALPHA: i32 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const AURORA_ONE: i32 = 2;

/// GL blend-factor constants mapped by `Issue.BlendGl`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GL_ZERO: u32 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GL_ONE: u32 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GL_SRC_COLOR: u32 = 0x0300;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GL_SRC_ALPHA: u32 = 0x0302;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GL_ONE_MINUS_SRC_ALPHA: u32 = 0x0303;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GL_ONE_MINUS_DST_ALPHA: u32 = 0x0305;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GL_DST_COLOR: u32 = 0x0306;

/// `Issue.WorldContentVariant` return codes (`0 = null`, `1 = Deferred`, `2 = Forward`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CONTENT_VAR_NONE: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CONTENT_VAR_DEFERRED: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CONTENT_VAR_FORWARD: u8 = 2;

// ===========================================================================
// 4. DrawRecordBlock (`CxDraw`), ParamRow, PassBlock (`CxPass`) & RecordUploads
// ===========================================================================

/// `CxDraw` std430 stride: 72 floats = 288 bytes (16-byte aligned).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DRAW_FLOATS: usize = 72;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DRAW_BYTES: usize = 288;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DRAW_STD430_ALIGN: usize = 16;

/// Exact float offsets inside `DrawRecordBlock` (`CxDraw`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MODEL_FLOAT: usize = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ROT_FLOAT: usize = 16;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const AMB_FLOAT: usize = 20;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DIF_FLOAT: usize = 24;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const EMI_FLOAT: usize = 28;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PBR_FLOAT: usize = 32;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SPC_FLOAT: usize = 36;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FEAT_FLOAT: usize = 40;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PREV_FLOAT: usize = 44;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const EXT_FLOAT: usize = 60;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const REVEAL_FLOAT: usize = 71; // EXT_FLOAT + 11 (ext2.w)

/// `DrawRecordBlock.FeatWUvsBit`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FEAT_W_UVS_BIT: i32 = 2;
/// Where `FeatW` holds a material's [`SNOW_LESS_MAX`] steps, above its own two bits, and past them whether the part is a sheet
/// a tileset lays over its ground, which holds as little snow as a road.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FEAT_W_SNOW_STEP: i32 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FEAT_W_SHEET_BIT: i32 = 32;
/// `FeatW` bit 6: the draw's material opted in as a vertical wall decal (`CxWallDecal 1`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FEAT_W_WALL_DECAL_BIT: i32 = 64;

/// `ParamRow` bit-packing constants (`Ext2.Y`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const EXT2_ORM_BIT: i32 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const EXT2_FOOTPRINTS_MOD: i32 = 8;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const EXT2_UPPER_MUL: i32 = 16; // bits 4+ live above orm(bit 0) + footprints(bits 1..3)
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const EXT2_EXACT_F32_MAX: i32 = 16_777_215; // 2^24 - 1: largest contiguous exact f32 integer

/// `FootprintMode` discriminants (`0..=6`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FOOTPRINT_AUTO: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FOOTPRINT_OFF: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FOOTPRINT_ON: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FOOTPRINT_SNOW: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FOOTPRINT_SAND: u8 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FOOTPRINT_DIRT: u8 = 5;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FOOTPRINT_MUD: u8 = 6;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FOOTPRINT_MAX: u8 = 6;

/// Weather opt-out bits in `ParamRow.SlotFlags` (`AlloyRenderer.NoSnowBit`, `NoWetBit`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const NO_SNOW_BIT: i32 = 1 << 21;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const NO_WET_BIT: i32 = 1 << 22;
/// How many eighths less snow than open ground a material holds (`CxSnowCover`), in `ParamRow.SlotFlags` above the 24 bits
/// a record's slot mask has room for; a record carries them in `FeatW`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SNOW_LESS_SHIFT: i32 = 24;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SNOW_LESS_MAX: i32 = 7;
/// Material opt-in allowing a vertical sheet to enter `DecalLayer` (`parameter int CxWallDecal 1`).
/// Lives in `ParamRow.SlotFlags` above `SNOW_LESS` and never enters the 24-bit record slot mask.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WALL_DECAL_BIT: i32 = 1 << 27;

/// `ParamName` discriminants (`0..=15`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PARAM_NONE: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PARAM_SPECULARITY: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PARAM_ROUGHNESS: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PARAM_METALLICNESS: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PARAM_CUSTOM_SPECULAR_COLOR: u8 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PARAM_CX_METALLIC: u8 = 5;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PARAM_CX_ROUGHNESS: u8 = 6;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PARAM_CX_CLEARCOAT: u8 = 7;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PARAM_CX_CLEARCOAT_ROUGHNESS: u8 = 8;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PARAM_CX_SHEEN_COLOR: u8 = 9;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PARAM_CX_SHEEN_ROUGHNESS: u8 = 10;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PARAM_CX_EMISSIVE_STRENGTH: u8 = 11;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PARAM_CX_ORM: u8 = 12;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PARAM_CX_SNOW_COVER: u8 = 13;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PARAM_CX_RAIN_WETNESS: u8 = 14;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PARAM_CX_FOOTPRINTS: u8 = 15;

/// `CxPass` std140 UBO size and exact member byte offsets (`AlloyRenderer.PassBytes`, `Pb*`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PASS_BYTES: usize = 6_000;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PASS_MAX_CASCADES: usize = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PASS_MAX_CUBES: usize = 64;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PB_LIGHT: usize = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PB_DYN_PAGE: usize = 1024;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PB_FADE: usize = 2048;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PB_SUN_VP: usize = 3072;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PB_SUN_TEXEL: usize = 3328;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PB_SUN_BIAS: usize = 3344;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PB_SUN_DYN: usize = 3360;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PB_SUN_RADIUS: usize = 3376;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PB_LOCAL_SOFT: usize = 3392;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PB_LOCAL_PCSS: usize = 3408;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PB_SUN_FOCUS: usize = 3424;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PB_SUN_CASCADES: usize = 3436;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PB_AMBIENT: usize = 3440;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PB_LOCAL_FLOOR: usize = 3452;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PB_DIFFUSE: usize = 3456;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PB_PROBE_MIPS: usize = 3468;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PB_DIR: usize = 3472;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PB_PROBE_GAIN: usize = 3484;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PB_LOCAL_PLANE: usize = 3488;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PB_SCENE_ENV: usize = 3496;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PB_TILE: usize = 3504;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PB_GRID: usize = 3520;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PB_REACH: usize = 3532;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PB_FALLOFF: usize = 3536;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PB_WRAP: usize = 3548;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PB_Z: usize = 3552;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PB_ATTEN: usize = 3560;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PB_HOT: usize = 3568;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PB_SSS: usize = 3576;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PB_WRAP_N: usize = 3584;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PB_DAY_DIM: usize = 3588;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PB_RELEVANCE: usize = 3592;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PB_BOUNDS: usize = 3600;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PB_SH_BUDGET: usize = 3604;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PB_LIGHT_FLOOR: usize = 3608;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PB_FULL_MODEL: usize = 3612;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PB_SUN_PENUM: usize = 3616;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PB_SEARCH_TAPS: usize = 3620;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PB_AMB_WRAP: usize = 3624;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PB_BOUNCE: usize = 3628;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PB_BORDER_BOX: usize = 3632;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PB_BORDER_COLOR: usize = 3648;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PB_SHADE_MAP: usize = 3664;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PB_SHADE_SLOPE: usize = 3680;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PB_SHADE: usize = 3696;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PB_DYN_NEAR: usize = 5744;
/// The clouds' shadow grid is this many cells a side, and a stage's `cx_shade` image one row of texels taller: the last
/// row's first five hold the grid's place (`fill_shade`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SHADE_SIDE: usize = 32;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SHADE_TEXELS: usize = SHADE_SIDE * (SHADE_SIDE + 1);

/// `RecordWhole` discriminants (`RecordUploads.cs`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RECORD_WHOLE_NONE: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RECORD_WHOLE_FIRST: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RECORD_WHOLE_GREW: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RECORD_WHOLE_OWNERS: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RECORD_WHOLE_AREA_EDGE: u8 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RECORD_WHOLE_HANDLES: u8 = 5;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RECORD_WHOLE_DEVICE: u8 = 6;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RECORD_WHOLE_KNOB: u8 = 7;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RECORD_WHOLE_HANDOVER: u8 = 8;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RECORD_WHOLE_MARKS: u8 = 9;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const RECORD_WHOLE_COUNT: usize = 10;

/// Floating-point constants (used outside Verus specs).
pub const MOVE_STEP: f32 = 1e-4;
pub const CASTER_STEP: f32 = 1e-2;
pub const SRGB_GAMMA: f32 = 2.2;
pub const DEFAULT_AMBIENT: f32 = 0.25;

// ===========================================================================
// 5. ABI-Safe `#[repr(C)]` POD Types (Explicit Padding, Zero Uninit Bytes)
// ===========================================================================

/// All 13 batch-cut key terms packed for one-shot cut classification (40 bytes, align 8).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct BatchCutKeyPod {
    pub gob_key: i64,
    pub vao: i32,
    pub tex: i32,
    pub feat: i32,
    pub cls: i32,
    pub blend: i32,
    pub mode: u32,
    pub lit: u8,
    pub dis: u8,
    pub no_cull: u8,
    pub a2c: u8,
    pub decal: u8,
    /// Water that the fluid draws, not the stock program.
    pub fluid: u8,
    pub _pad1: u8,
    pub _pad2: u8,
}

/// Outcome of `classify_batch_cut` (8 bytes, align 2).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct BatchCutDecision {
    pub should_cut: u8,
    pub cull_only_cut: u8,
    pub census_bucket: u8,
    pub _pad0: u8,
    pub reason_mask: u16,
    pub _pad1: u16,
}

/// Class & OIT range boundaries computed by `FinishBatches` (32 bytes, align 4).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct BatchBoundariesOut {
    pub cutout_start: i32,
    pub opaque_end: i32,
    pub blend_end: i32,
    pub water_end: i32,
    pub a2c_start: i32,
    pub oit_from: i32,
    pub oit_to: i32,
    pub additive_end: i32,
}

/// Exact 72-float / 288-byte std430 `CxDraw` record matching C# `DrawRecordBlock`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct DrawRecordPod {
    pub model: [f32; 16],
    pub cos: f32,
    pub sin: f32,
    pub dissolve: f32,
    pub alpha: f32,
    pub amb_r: f32,
    pub amb_g: f32,
    pub amb_b: f32,
    pub amb_w: f32,
    pub dif_r: f32,
    pub dif_g: f32,
    pub dif_b: f32,
    pub dif_w: f32,
    pub emi_r: f32,
    pub emi_g: f32,
    pub emi_b: f32,
    pub emi_w: f32,
    pub pbr_r: f32,
    pub pbr_g: f32,
    pub pbr_b: f32,
    pub slots: f32,
    pub pbr_x: f32,
    pub pbr_y: f32,
    pub pbr_z: f32,
    pub pbr_w: f32,
    pub feat_x: f32,
    pub feat_y: f32,
    pub feat_z: f32,
    pub feat_w: f32,
    pub prev: [f32; 16],
    pub ext0: [f32; 4],
    pub ext1: [f32; 4],
    pub ext2: [f32; 4],
}

/// Per-frame record diff inputs matching `AlloyRenderer.RecordFrameState` (124 bytes, align 4).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct RecordFrameStatePod {
    pub model: [f32; 16],
    pub dissolve: f32,
    pub alpha: f32,
    pub amb_r: f32,
    pub amb_g: f32,
    pub amb_b: f32,
    pub dif_r: f32,
    pub dif_g: f32,
    pub dif_b: f32,
    pub emi_r: f32,
    pub emi_g: f32,
    pub emi_b: f32,
    pub slots: f32,
    pub feat_x: f32,
    pub feat_y: f32,
    pub has_model: u8,
    pub lit: u8,
    pub _pad0: u8,
    pub _pad1: u8,
}

/// Exact 10-uint / 40-byte `CullSrcRec` matching C# `CullSrcRec`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct CullSrcRecPod {
    pub index_count: u32,
    pub first_index: u32,
    pub base_vertex: u32,
    pub slot: u32,
    pub batch: u32,
    pub out_base: u32,
    pub index_count1: u32,
    pub first_index1: u32,
    pub index_count2: u32,
    pub first_index2: u32,
}

/// Static watch entry for `OrderWatch` radix sort (12 bytes, align 4).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct StaticWatchPod {
    pub slot: i32,
    pub part: i32,
    pub dissolve_lt1: u8,
    pub can_cut: u8,
    pub _pad0: u8,
    pub _pad1: u8,
}

/// Estimated GPU LOD level & index count (8 bytes).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct GpuLodEstOut {
    pub level: i32,
    pub count: i32,
}

/// Volatile static-slot demotion state transition (`DemoteStaticSlot`, 12 bytes).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct DemoteOut {
    pub enroll: i32,
    pub until: i32,
    pub strikes: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
}

/// Cooling check state transition (`CoolingStatic`, 12 bytes).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct CoolingOut {
    pub enroll: i32,
    pub until: i32,
    pub cooling: u8,
    pub strikes: u8,
    pub _pad0: u8,
    pub _pad1: u8,
}

/// Draw-record upload decision (`Issue.UploadDraws`, 16 bytes).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct UploadPlanOut {
    pub cap: i32,
    pub new_cap_gpu: i32,
    pub dirty_count: i32,
    pub whole: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
}

/// Contiguous dirty-record upload span `[start, start + count)` (8 bytes).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct DirtySpanPod {
    pub start: i32,
    pub count: i32,
}

/// POD tracker matching `RecordUploadState` (136 bytes, align 8).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct RecordUploadTrackerPod {
    pub wholes: [i64; RECORD_WHOLE_COUNT],
    pub whole_bytes: i64,
    pub deltas: i64,
    pub delta_runs: i64,
    pub delta_bytes: i64,
    pub marks: i64,
    pub pending: i32,
    pub marks_max: i32,
    pub why: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
    pub _pad3: u8,
    pub _pad4: u8,
    pub _pad5: u8,
    pub _pad6: u8,
}

/// Exact 184-byte `ParamRow` POD matching C# `ParamRow`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct ParamRowPod {
    pub specularity: f32,
    pub roughness: f32,
    pub metallicness: f32,
    pub slot_flags: i32,
    pub custom_r: f32,
    pub custom_g: f32,
    pub custom_b: f32,
    pub custom_declared: f32,
    pub ext0: [f32; 4],
    pub ext1: [f32; 4],
    pub ext2: [f32; 4],
    pub displacement_offset: f32,
    pub displacement_multiplier: f32,
    /// `cx_core::alloy::db::glass::Glass`, all 0 for a material that is none.
    pub glass: [[f32; 4]; 2],
    /// `cx_core::alloy::db::glass::Look`, all 0 for a material that states none of it.
    pub look: [[f32; 4]; 4],
}

/// 3D float vector out-struct (12 bytes).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct Vec3Pod {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

/// 4D float vector out-struct (16 bytes).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct Vec4Pod {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub w: f32,
}

/// Scalar/vector inputs for bulk `FillPassBlock` (224 bytes, align 4, zero gaps).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct PassBlockFillIn {
    pub area_ambient: [f32; 3],
    pub ambient_scale: f32,
    pub area_diffuse: [f32; 3],
    pub sun_scale: f32,
    pub area_diffuse_dir: [f32; 3],
    pub default_ambient: f32,
    pub storm_ambient_tint: [f32; 3],
    pub storm_sun_dim: f32,
    pub storm_flash_ambient: [f32; 3],
    pub sun_world_bias: f32,
    pub storm_flash_diffuse: [f32; 3],
    pub local_floor: f32,
    pub sun_focus: [f32; 3],
    pub shadow_source: f32,
    pub shadow_taps: f32,
    pub shadow_dist: f32,
    pub sun_penum_scale: f32,
    pub search_taps: f32,
    pub lod_scale: f32,
    pub shadow_disc_px: f32,
    pub shadow_soft: f32,
    pub shadow_near_world: f32,
    pub shadow_cap: f32,
    pub sh_budget: f32,
    pub light_floor: f32,
    pub full_model: f32,
    pub cube_near_plane: f32,
    pub cube_face_size: f32,
    pub probe_mips: f32,
    pub probe_gain: f32,
    pub area_extent_x: f32,
    pub area_extent_y: f32,
    pub far_dist: f32,
    pub srgb_gamma: f32,
    pub ambient_wrap: f32,
    pub bounce: f32,
    pub frame_seq: i32,
    pub cascade_count: i32,
    pub cube_count: i32,
    pub has_area_ambient: u8,
    pub has_area_diffuse: u8,
    pub capturing: u8,
    pub cascades_fresh: u8,
    pub cubes_fresh: u8,
    pub raw_search: u8,
    pub taa_live: u8,
    pub probe_live: u8,
    pub scene_env: u8,
    pub has_border: u8,
    pub border_fade: u8,
    pub border_indoors: u8,
}

/// Chunk `[from, to)` partition for parallel staging (`StageRange`, 8 bytes).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct ChunkRangeOut {
    pub from: i32,
    pub to: i32,
}

// ===========================================================================
// 6. Verus External Type Specifications
// ===========================================================================

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExBatchCutKeyPod(BatchCutKeyPod);

    #[verifier::external_type_specification]
    pub struct ExBatchCutDecision(BatchCutDecision);

    #[verifier::external_type_specification]
    pub struct ExBatchBoundariesOut(BatchBoundariesOut);

    #[verifier::external_type_specification]
    pub struct ExCullSrcRecPod(CullSrcRecPod);

    #[verifier::external_type_specification]
    pub struct ExStaticWatchPod(StaticWatchPod);

    #[verifier::external_type_specification]
    pub struct ExGpuLodEstOut(GpuLodEstOut);

    #[verifier::external_type_specification]
    pub struct ExDemoteOut(DemoteOut);

    #[verifier::external_type_specification]
    pub struct ExCoolingOut(CoolingOut);

    #[verifier::external_type_specification]
    pub struct ExUploadPlanOut(UploadPlanOut);

    #[verifier::external_type_specification]
    pub struct ExDirtySpanPod(DirtySpanPod);

    #[verifier::external_type_specification]
    pub struct ExRecordUploadTrackerPod(RecordUploadTrackerPod);

    #[verifier::external_type_specification]
    pub struct ExChunkRangeOut(ChunkRangeOut);
}
