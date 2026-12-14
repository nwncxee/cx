//! Shared constants and ABI-safe value types for `alloy::db`.

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

// ===========================================================================
// Constants
// ===========================================================================

/// `HitTest.TriggerSurface` bit index (30).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TRIGGER_SURFACE: u8 = 30;

/// Bitmask for `HitTest.TriggerSurface` (`1u64 << 30`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TRIGGER_SURFACE_BIT: u64 = 0x4000_0000;

/// Maximum tracked triggers in `TriggerRegistry`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TRIGGER_MAX_SLOTS: usize = 65_536;

/// `EditSelect` backspace key code on Windows (`VK_BACK`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VK_BACKSPACE_WIN: i32 = 0x08;

/// `EditSelect` backspace key code on Linux (`CGuiEdit::HandleKeyPress` takes `0x87`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ENGINE_BACKSPACE_LINUX: i32 = 0x87;

/// Safe maximum power-of-two capacity representable in signed 32-bit managed arrays (`1 << 30`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SAFE_MAX_POW2_I32: i32 = 1_073_741_824;

/// Maximum cached doors in `DoorFadeTable`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DOOR_MAX_CACHE: usize = 4096;

/// Maximum object indices tracked in `DoorFadeTable`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DOOR_MAX_OBJECTS: usize = 1_048_576;

/// `DoorFade.FadeSeconds`: seconds to fade between floor and opaque.
pub const DOOR_FADE_SECONDS: f32 = 0.3;

/// `DoorFade.OpaqueDot`: inward-face threshold for camera-inside-door check.
pub const DOOR_OPAQUE_DOT: f32 = 0.1;

/// `TileBuild.TileSize`: world metres per tile.
pub const TILE_SIZE: f32 = 10.0;

/// `TileBuild.TileHalf`: half a tile width (`5.0` m).
pub const TILE_HALF: f32 = 5.0;

/// `TileBuild.EngineRing`: default border ring width in tiles.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TILE_ENGINE_RING: i32 = 5;

/// `TileBuild.LargeArea`: area width/height threshold for reduced border ring.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TILE_LARGE_AREA: i32 = 20;

/// `TileBuild.LargeRing`: border ring width on large areas.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TILE_LARGE_RING: i32 = 3;

/// `TileHlod.MaxBucketVerts`: vertex cap per HLOD bucket (strictly below `u16::MAX`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const HLOD_MAX_BUCKET_VERTS: i32 = 65_000;

/// `TileHlod.MinChunkMembers`: minimum merged members to build a chunk proxy.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const HLOD_MIN_CHUNK_MEMBERS: i32 = 4;

/// `TileHlod.MinChunkTris`: minimum triangles across a multi-member chunk.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const HLOD_MIN_CHUNK_TRIS: i32 = 120;

/// `TileHlod.MinSingleMemberTris`: minimum triangles for a single large mesh proxy.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const HLOD_MIN_SINGLE_MEMBER_TRIS: i32 = 300;

/// `TileHlod.MinAreaChunks`: minimum qualifying chunks before enabling area HLOD.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const HLOD_MIN_AREA_CHUNKS: i32 = 4;

/// `TileHlod.SettleFrames`: consecutive stable static-generation frames before building HLOD.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const HLOD_SETTLE_FRAMES: i32 = 20;

/// Minimum encoded HLOD chunk coordinate (`-128`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const HLOD_CHUNK_MIN: i32 = -128;

/// Maximum encoded HLOD chunk coordinate (`127`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const HLOD_CHUNK_MAX: i32 = 127;

/// IEEE-754 `1.0f` bit pattern carrying the `CullPass.EncodeHlod` tag.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const HLOD_TAG_BASE: u32 = 0x3F80_0000;

/// `CxLightIsStatic` threshold in `cx_lightfrag.glsl` (`slot >= 128`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CX_LIGHT_STATIC_THRESHOLD: i32 = 128;

/// `AlloyLights.LightStatic` offset added to static non-ambient light slots (`256`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CX_LIGHT_STATIC: i32 = 256;

/// `AlloyLights.LightSetStride` stride per lightmap set (`512`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CX_LIGHT_SET: i32 = 512;

/// `FrameInputs.AmbientSlot` (`-2`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LIGHT_SLOT_AMBIENT: i32 = -2;

/// Light has no local shadow cube slot (`-1`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LIGHT_SLOT_NONE: i32 = -1;

/// Maximum dynamic/static local cube slot representable below `CX_LIGHT_STATIC_THRESHOLD`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LIGHT_SLOT_MAX: i32 = 127;

/// Minimum lightmap set index (`-1` = unbaked/no set).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LIGHT_SET_MIN: i32 = -1;

/// Maximum lightmap set index without `i32` overflow in `slot + 256 + 512 * (set + 1)`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LIGHT_SET_MAX: i32 = 32_766;

/// `DbLights` resync interval in frames.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LIGHT_RESYNC_PERIOD: i32 = 120;

/// `DbLights` admission verdict codes.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LIGHT_ADMIT_REJECT: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LIGHT_ADMIT_LOCAL: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LIGHT_ADMIT_DIR: u8 = 2;

/// `AlloyLights.SrgbGamma` (`2.2`).
pub const LIGHT_SRGB_GAMMA: f32 = 2.2;

/// FNV-1a 64-bit offset basis (`DbLights.DynamicSignature`).
pub const LIGHT_FNV1A_OFFSET: u64 = 14_695_981_039_346_656_037;

/// FNV-1a 64-bit prime (`DbLights.DynamicSignature`).
pub const LIGHT_FNV1A_PRIME: u64 = 1_099_511_628_211;

/// Maximum slots in `TextSlotPool` (16-bit index field).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TEXT_POOL_MAX_CAP: usize = 65_536;

/// Mask extracting slot index from a `TextSlotPool` generational handle.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TEXT_HANDLE_INDEX_MASK: u32 = 0x0000_FFFF;

/// Default unlimited `TextDoc.MaxLines` (`1 << 20`, matching `TextObjects.Reset`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TEXT_DEFAULT_MAX_LINES: i32 = 1_048_576;

/// Maximum indexed text colour entry (`4095`, preventing `(index + 1) * 4` overflow).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TEXT_MAX_COLOR_INDEX: i32 = 4095;

/// Vertices per text glyph quad (2 triangles = 6 vertices).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TEXT_VERTS_PER_QUAD: usize = 6;

// ===========================================================================
// ABI-Safe Value Types
// ===========================================================================

/// Ordered selection byte range (`EditSelect`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct EditSelectionRange {
    pub has_sel: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
    pub lo: i32,
    pub hi: i32,
}

/// `(line, col)` document coordinate (`EditSelect.Locate`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct EditLineCol {
    pub line: i32,
    pub col: i32,
}

/// `[start, end)` word byte span (`EditSelect.WordAt`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct EditWordSpan {
    pub start: i32,
    pub end: i32,
}

/// Selection interaction state (`EditSelect`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct EditSelectState {
    pub anchor: i32,
    pub dragging: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
}

/// Exact integer quarter-turn `(cos, sin)` about `+Z` (`TileBuild`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct TileOrientCosSin {
    pub cos: i32,
    pub sin: i32,
}

/// Grid coordinate result with explicit validity flag (`TileBuild`, `TileBuild.Stitch`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct TileGridCoord {
    pub gx: i32,
    pub gy: i32,
    pub valid: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
}

/// Unpacked HLOD chunk coordinates (`TileHlod`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct HlodChunkCoord {
    pub cx: i32,
    pub cy: i32,
}

/// Decoded `CullPass.EncodeHlod` / `DecodeHlod` bitfield.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct HlodTagDecoded {
    pub mode: u8,
    pub valid: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub cx: i32,
    pub cy: i32,
}

/// HLOD static-generation settle state (`TileHlod`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct HlodSettleState {
    pub last_static_gen: i32,
    pub stable_frames: i32,
    pub built_for_gen: i32,
}

/// Action returned by one frame step of `hlod_settle_step`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct HlodSettleAction {
    pub should_build: u8,
    pub should_clear: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub next_stable_frames: i32,
}

/// Decoded `CxLightIsStatic` / `CxLightSet` / `CxLightSlot` word (`DbLights` / `AlloyLights`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct LightSlotDecoded {
    pub is_static: u8,
    pub is_ambient: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub slot: i32,
    pub set_index: i32,
}

/// Scroll top/visible plan (`TextObjects.ScrollToLine`, `TextObjects.DeleteLine`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct TextScrollPlan {
    pub top_line: i32,
    pub visible_lines: i32,
}

/// Overflow-safe clamped delete plan (`TextSlots.DeleteTextAtCaret`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct TextDeletePlan {
    pub start: i32,
    pub count: i32,
    pub delete_whole_line: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
}

/// Iterative caret column walk result (`TextSlots.SetCaretColumnPos`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct TextCaretWalkResult {
    pub line: i32,
    pub col: i32,
    pub valid: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
}

/// Atomic permutation validation outcome (`TextSlots.ApplyItemOrder`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct TextPermVerdict {
    pub valid: u8,
    pub moved: u8,
    pub _pad0: u8,
    pub _pad1: u8,
}

/// Overflow-checked glyph-to-vertex count (`TextObjects`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct TextQuadBounds {
    pub verts: usize,
    pub ok: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
    pub _pad3: u8,
    pub _pad4: u8,
    pub _pad5: u8,
    pub _pad6: u8,
}

/// Float-valued ray-triangle / segment-mesh hit result (`DbTriggers.Segment`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct TriggerHitF32 {
    pub hit: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
    pub t: f32,
    pub hx: f32,
    pub hy: f32,
    pub hz: f32,
}

/// Float-valued light radius/colour adjustment result (`DbLights.Adjust`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct LightAdjustedF32 {
    pub adj_radius: f32,
    pub r: f32,
    pub g: f32,
    pub b: f32,
}

/// Float-valued 2D tile centre position (`TileBuild.CellPos`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct TilePosF32 {
    pub x: f32,
    pub y: f32,
}

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExEditSelectionRange(EditSelectionRange);

    #[verifier::external_type_specification]
    pub struct ExEditLineCol(EditLineCol);

    #[verifier::external_type_specification]
    pub struct ExEditWordSpan(EditWordSpan);

    #[verifier::external_type_specification]
    pub struct ExEditSelectState(EditSelectState);

    #[verifier::external_type_specification]
    pub struct ExTileOrientCosSin(TileOrientCosSin);

    #[verifier::external_type_specification]
    pub struct ExTileGridCoord(TileGridCoord);

    #[verifier::external_type_specification]
    pub struct ExHlodChunkCoord(HlodChunkCoord);

    #[verifier::external_type_specification]
    pub struct ExHlodTagDecoded(HlodTagDecoded);

    #[verifier::external_type_specification]
    pub struct ExHlodSettleState(HlodSettleState);

    #[verifier::external_type_specification]
    pub struct ExHlodSettleAction(HlodSettleAction);

    #[verifier::external_type_specification]
    pub struct ExLightSlotDecoded(LightSlotDecoded);

    #[verifier::external_type_specification]
    pub struct ExTextScrollPlan(TextScrollPlan);

    #[verifier::external_type_specification]
    pub struct ExTextDeletePlan(TextDeletePlan);

    #[verifier::external_type_specification]
    pub struct ExTextCaretWalkResult(TextCaretWalkResult);

    #[verifier::external_type_specification]
    pub struct ExTextPermVerdict(TextPermVerdict);

    #[verifier::external_type_specification]
    pub struct ExTextQuadBounds(TextQuadBounds);

    pub open spec fn spec_clamp_i32(x: int, lo: int, hi: int) -> int {
        if x < lo { lo } else if x > hi { hi } else { x }
    }
}
