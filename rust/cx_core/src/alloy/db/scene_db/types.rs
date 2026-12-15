//! Shared constants, `#[repr(C)]` ABI-safe value types, and Verus specifications
//! for Phase 18 Slice 1 (`alloy::db::scene_db`).

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

// ===========================================================================
// Constants (Verus-visible integers)
// ===========================================================================

/// `SceneDb.MaxScenes`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SCENE_MAX_SCENES: usize = 256;

/// `SceneDb.MaxObjects`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SCENE_MAX_OBJECTS: usize = 65_536;

/// `SceneDb.MaxParts`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SCENE_MAX_PARTS: usize = 524_288;

/// `SceneDb.MaxCameras`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SCENE_MAX_CAMERAS: usize = 512;

/// `DbId` index bit width (20 bits) and mask (`0x000F_FFFF`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DBID_INDEX_BITS: u32 = 20;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DBID_INDEX_MASK: u32 = 0x000F_FFFF;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DBID_GEN_MASK: u32 = 0x0FFF;

/// `SceneDb.PieceWalkCap`: hard cap on one owned-piece list walk.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PIECE_WALK_CAP: usize = 256;

/// `SceneDb.PieceDepthCap`: hard cap on recursive composition descent.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PIECE_DEPTH_CAP: usize = 8;

/// Maximum object slots supported by `PieceLinkTable`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PIECE_TABLE_MAX_CAP: usize = 65_536;

/// `PieceLinkTable::link` status codes.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PIECE_LINK_OK: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PIECE_LINK_DEAD: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PIECE_LINK_SELF: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PIECE_LINK_OWNER: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PIECE_LINK_CYCLE: u8 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PIECE_LINK_DUP_INDEX: u8 = 5;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PIECE_LINK_OOB: u8 = 6;

/// `Dirty` bitflags (`managed/Alloy/Db/SceneDb.cs`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DIRTY_NONE: u32 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DIRTY_XFORM: u32 = 1 << 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DIRTY_MATERIAL: u32 = 1 << 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DIRTY_VISIBLE: u32 = 1 << 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DIRTY_ANIM: u32 = 1 << 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DIRTY_TREE: u32 = 1 << 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DIRTY_TEXTURE: u32 = 1 << 5;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DIRTY_TEXT: u32 = 1 << 6;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DIRTY_CREATED: u32 = 1 << 7;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DIRTY_DESTROYED: u32 = 1 << 8;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DIRTY_DEFORM: u32 = 1 << 9;

/// `HitFeed.HitDirty`: object dirty bits that trigger hit-bounds refresh.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const DIRTY_HIT_MASK: u32 =
    DIRTY_XFORM | DIRTY_TREE | DIRTY_CREATED | DIRTY_VISIBLE | DIRTY_TEXT;

/// `DbFeed.MaxViews` / `RenderSnapshot.MaxViews`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FEED_MAX_VIEWS: usize = 64;

/// `DbFeed.MaxRetry`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FEED_MAX_RETRY: usize = 16_384;

/// `DbScene.MaxName` (63 bytes inside a 64-byte engine NUL-terminated buffer).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SCENE_MAX_NAME: usize = 63;

/// `ContentTable` sizing constants (`managed/Alloy/Db/ContentTable.cs`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CONTENT_INITIAL_ROWS: usize = 256;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CONTENT_SOFT_ROW_LIMIT: usize = 32_768;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CONTENT_MAX_ROWS: usize = 1_048_576;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CONTENT_LANES: i32 = 1024;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CONTENT_LANES_PER_MASK: i32 = 128;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CONTENT_MAX_POOL: usize = 16_777_216;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CONTENT_ROW_WORDS: usize = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CONTENT_BLOCK_HEADER_BYTES: usize = 16;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CONTENT_ROW_BYTES: usize = 48;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CONTENT_POOL_ENTRY_BYTES: usize = 16;

/// `ContentStage.ParamKind` discriminants (`ContentRows.Fits`): `Float = 0, Int = 1, Bool = 2, Vec4 = 3`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PARAM_KIND_FLOAT: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PARAM_KIND_INT: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PARAM_KIND_BOOL: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PARAM_KIND_VEC4: u8 = 3;

/// `PartTree` / `DbXform` traversal and merge caps.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PART_MAX_HOPS: usize = 64;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PART_MAX_REF_DEPTH: usize = 8;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PART_MERGE_VERTEX_CEILING: i32 = 65_535;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ATTACH_MAX_SNAP: usize = 256;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ATTACH_MAX_HOPS: usize = 8;

/// `HitTestService` / `HitTest` / `HitProbe` constants.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const HIT_LOG_EVERY: i32 = 900;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const HIT_CLASS_EFFECT: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const HIT_CLASS_TILE: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const HIT_CLASS_CHARACTER: u8 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const HIT_CLASS_DOOR: u8 = 8;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const HIT_PROBE_PICK: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const HIT_PROBE_GROUND: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const HIT_PROBE_RAY: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const HIT_SAFE_MAX_POOL_CAP: i32 = 1_073_741_824;

/// `DbCamera` / `FrameHoist` / `DbInputs` integer constants.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CAM_VIEW_PLANES: usize = 6;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CAM_DEPTH_WORLD: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CAM_DEPTH_GUI_BACK: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CAM_DEPTH_GUI_FRONT: u8 = 2;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FOG_PATH_NONE: i32 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FOG_PATH_AREA: i32 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FOG_PATH_COLUMNS: i32 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const FOG_PATH_SHELL: i32 = 3;

/// `DbInputs.Flicker` bitflags matching `DbAnim.LitRadius` (bit 1) and `DbAnim.LitMul` (bit 2).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LIT_ANIM_COLOR: u8 = 1 << 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LIT_ANIM_RADIUS: u8 = 1 << 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const LIT_ANIM_MUL: u8 = 1 << 2;

// ===========================================================================
// Float constants
// ===========================================================================

pub const HIT_EDGE_EPS: f32 = 1e-4;
pub const HIT_DEFAULT_MIN_DOOR_ALPHA: f32 = 0.25;
pub const PART_BBOX_GRID: f32 = 0.001;
pub const CAM_DEFAULT_NEAR: f32 = 0.1;
pub const CAM_DEFAULT_FAR: f32 = 100.0;
pub const CAM_DEFAULT_FOV: f32 = 45.0;
pub const CAM_ORTHO_UNITS_PER_PIXEL: f32 = 0.01;
pub const CAM_UPSCALE_EPS: f32 = 0.09;
pub const CAM_GUI_FRONT_NEAR: f32 = 0.0;
pub const CAM_GUI_FRONT_FAR: f32 = 0.02;
pub const CAM_GUI_BACK_NEAR: f32 = 0.021;
pub const CAM_GUI_BACK_FAR: f32 = 0.1;
pub const FLICKER_PULSE_SLACK: f32 = 0.02;
pub const SCENE_LIGHT_ZERO_DIST: f32 = 1e-6;
pub const SCENE_LIGHT_POINT_ATTEN: f32 = 0.9999;
pub const SCENE_LIGHT_POINT_RANGE: f32 = 0.01;

// ===========================================================================
// ABI-Safe Integer / Verus-Registered Value Types
// ===========================================================================

/// Clamped `[first, first + count)` part range within `[0, max_parts]`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct PartRangeClamped {
    pub first: i32,
    pub count: i32,
    pub bad: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
}

/// Bounded piece-list walk summary (`SceneDb.Pieces`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct PieceWalkOutcome {
    pub count: usize,
    pub capped: u8,
    pub ringed: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
    pub _pad3: u8,
    pub _pad4: u8,
    pub _pad5: u8,
}

/// Validated mask & pool indices for one lane of a `ContentTable` row.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct ContentLaneAddr {
    pub mask_entry: usize,
    pub mask_word: usize,
    pub lane_entry: usize,
    pub mask_bit: u32,
    pub valid: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
}

/// Overflow-checked byte layout of `ContentTable.Snapshot`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct ContentSnapLayout {
    pub row_count: usize,
    pub pool_entries: usize,
    pub total_bytes: usize,
    pub ok: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
    pub _pad3: u8,
    pub _pad4: u8,
    pub _pad5: u8,
    pub _pad6: u8,
}

/// Validated `(from, to)` indices for `DbList.MoveTo`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct DbListMovePlan {
    pub from: i32,
    pub to: i32,
    pub valid: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
}

/// Bounded subtree-ancestry check outcome (`PartTree.Under`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct PartUnderResult {
    pub under: u8,
    pub deep: u8,
    pub _pad0: u8,
    pub _pad1: u8,
}

/// Result of fitting an object's cell rectangle into a `HitTest.LayerGrid` window.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct HitCellFit {
    pub lx0: i32,
    pub ly0: i32,
    pub lx1: i32,
    pub ly1: i32,
    pub in_window: u8,
    pub fits: u8,
    pub _pad0: u8,
    pub _pad1: u8,
}

/// Incremental dirty-tail start cursor plan (`HitFeed.Sync`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct HitSyncPlan {
    pub start: i32,
    pub reset_cursors: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
}

/// Clipped viewport rectangle (`DbCamera.ClipToScreen`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct CamClipRect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

/// Double-buffered ping-pong snapshot state (`RenderSnapshot`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct SnapPingPong {
    pub building: u8,
    pub published: u8,
    pub has_published: u8,
    pub stopping: u8,
}

/// Resolved fog source path and enable bit (`FrameHoist.FoldFog`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct HoistFogSelect {
    pub path: i32,
    pub on: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
}

/// Decoded `SceneFeed.LightOwner` target slot (`kind`: 0 = none, 1 = part, 2 = lit).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct SceneLightOwnerSlot {
    pub kind: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
    pub index: i32,
}

// ===========================================================================
// ABI-Safe Float Value Types (used by `verifier::external` functions)
// ===========================================================================

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct Vec3F32 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct Vec4F32 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub w: f32,
}

/// Row-major 4x4 matrix matching `System.Numerics.Matrix4x4` byte-for-byte.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct Mat4F32 {
    pub m: [f32; 16],
}

/// Axis-aligned bounding box with explicit validity flag (`valid == 1` iff finite & `min <= max`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct AabbF32 {
    pub min_x: f32,
    pub min_y: f32,
    pub min_z: f32,
    pub max_x: f32,
    pub max_y: f32,
    pub max_z: f32,
    pub valid: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
}

/// `HitTest.ClipSlab` output.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct HitSlabOut {
    pub hit: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
    pub t0: f32,
    pub t1: f32,
}

/// `HitTest.BoxFace` output (`code`: 0 miss, -1 inside, 1..=6 entry face).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct HitBoxFaceOut {
    pub code: i32,
    pub tx: f32,
    pub ty: f32,
    pub tz: f32,
    pub nx: f32,
    pub ny: f32,
    pub nz: f32,
}

/// `HitTest.PolyHit` / `GroundZero` / `TestTextQuad` hit point output.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct HitPointOut {
    pub hit: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
    pub hx: f32,
    pub hy: f32,
    pub hz: f32,
}

/// `DbCamera.Rect` output.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct CamRectF32 {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// `DbCamera.DepthRange` output.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct CamDepthRangeF32 {
    pub near: f32,
    pub far: f32,
}

/// `DbCamera.PickSegment` ortho output.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct CamPickSegOut {
    pub valid: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
    pub fx: f32,
    pub fy: f32,
    pub fz: f32,
    pub tx: f32,
    pub ty: f32,
    pub tz: f32,
}

/// `DbKeyhole.TryCorridorBounds` output.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct KeyholeCorridorOut {
    pub valid: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
    pub min_x: f32,
    pub max_x: f32,
    pub min_y: f32,
    pub max_y: f32,
    pub max_z: f32,
}

/// `DbInputs.IsPulse` output.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct FlickerPulseOut {
    pub is_pulse: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
    pub lo: f32,
    pub hi: f32,
}

/// `DbInputs.Flicker` evaluation output.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct FlickerEvalOut {
    pub flickered: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
    pub radius: f32,
    pub multiplier: f32,
    pub keep: f32,
    pub phase: f32,
    pub wave: f32,
}

/// `DbGui.ServerLanes` output.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct GuiServerLanesOut {
    pub amb_x: f32,
    pub amb_y: f32,
    pub amb_z: f32,
    pub amb_w: f32,
    pub col_x: f32,
    pub col_y: f32,
    pub col_z: f32,
    pub col_w: f32,
}

/// `SceneFeed.LightingAt` per-light attenuation output.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct SceneLightAttenOut {
    pub admit: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
    pub atten: f32,
}

// ===========================================================================
// Verus External Type Specifications & Shared Spec Helpers
// ===========================================================================

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExPartRangeClamped(PartRangeClamped);

    #[verifier::external_type_specification]
    pub struct ExPieceWalkOutcome(PieceWalkOutcome);

    #[verifier::external_type_specification]
    pub struct ExContentLaneAddr(ContentLaneAddr);

    #[verifier::external_type_specification]
    pub struct ExContentSnapLayout(ContentSnapLayout);

    #[verifier::external_type_specification]
    pub struct ExDbListMovePlan(DbListMovePlan);

    #[verifier::external_type_specification]
    pub struct ExPartUnderResult(PartUnderResult);

    #[verifier::external_type_specification]
    pub struct ExHitCellFit(HitCellFit);

    #[verifier::external_type_specification]
    pub struct ExHitSyncPlan(HitSyncPlan);

    #[verifier::external_type_specification]
    pub struct ExCamClipRect(CamClipRect);

    #[verifier::external_type_specification]
    pub struct ExSnapPingPong(SnapPingPong);

    #[verifier::external_type_specification]
    pub struct ExHoistFogSelect(HoistFogSelect);

    #[verifier::external_type_specification]
    pub struct ExSceneLightOwnerSlot(SceneLightOwnerSlot);

    pub open spec fn spec_min_int(a: int, b: int) -> int {
        if a <= b { a } else { b }
    }

    pub open spec fn spec_max_int(a: int, b: int) -> int {
        if a >= b { a } else { b }
    }

    pub open spec fn spec_dbid_index(id: u32) -> int {
        (id & DBID_INDEX_MASK) as int
    }

    pub open spec fn spec_ceil_div_pos(n: int, d: int) -> int {
        (n + d - 1) / d
    }
}
