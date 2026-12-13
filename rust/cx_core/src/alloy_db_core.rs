//! Verus-verified pure `#![no_std]` + `alloc` cores for Phase 17 Slice 5 (`alloy_db`):
//! - `DbTriggers` & `EditSelect` (`managed/Alloy/Db/DbTriggers.cs`, `managed/Alloy/Db/EditSelect.cs`)
//! - `DoorFade` (`managed/Alloy/Scene/DoorFade.cs`)
//! - `TileBuild` / `TileBuild.Stitch` / `TileHlod`
//!   (`managed/Alloy/Db/TileBuild.cs`, `TileBuild.Stitch.cs`, `TileHlod.cs`)
//! - `DbLights` (`managed/Alloy/Db/DbLights.cs`, respecting `CxLightIsStatic` / bit 128)
//! - `TextObjects` & `TextSlots` (`managed/Alloy/Db/TextObjects.cs`, `TextSlots.cs`)
//!
//! All integer, index, capacity, bijection, allocator, and state-machine logic carries non-vacuous
//! Verus specifications (`cfg(verus_keep_ghost)`). IEEE-754 `f32`/`f64` math is cleanly separated
//! under `verifier::external` with explicit NaN/Inf/division-by-zero guards.

extern crate alloc;

use alloc::vec::Vec;

use crate::nui_scrollbars::floor_f32;
use crate::pose_math::{abs_f32, cos_f32, max_f32};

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

// ===========================================================================
// Verus-Verified Stateful Tables & Allocators
// ===========================================================================

/// Bounded trigger polygon registry (`DbTriggers`) with distinct non-null keys,
/// validated multiple-of-3 vertex counts, and monotonic version tracking.
#[derive(Clone, Debug)]
pub struct TriggerRegistry {
    pub ptrs: Vec<usize>,
    pub tri_verts: Vec<i32>,
    pub highlighted: Vec<bool>,
    pub cap: usize,
    pub version: u64,
}

/// Bijective door-fade cache index table (`DoorFade`) with area-epoch reset that guarantees
/// zero stale `obj_to_slot_plus1` entries survive door destruction or scene transitions.
#[derive(Clone, Debug)]
pub struct DoorFadeTable {
    pub slots_obj: Vec<usize>,
    pub obj_to_slot_plus1: Vec<usize>,
    pub active_count: usize,
    pub cap: usize,
    pub max_obj: usize,
    pub scene_epoch: u64,
}

/// Generational handle + freelist allocator (`TextSlots` / `TextObjects`) preventing
/// double-free corruption and ABA handle reuse across recycled text slots.
#[derive(Clone, Debug)]
pub struct TextSlotPool {
    pub cap: usize,
    pub gens: Vec<u16>,
    pub live: Vec<bool>,
    pub free_list: Vec<usize>,
    pub in_free: Vec<bool>,
    pub high: usize,
    pub live_count: usize,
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

    #[verifier::external_type_specification]
    pub struct ExTriggerRegistry(TriggerRegistry);

    #[verifier::external_type_specification]
    pub struct ExDoorFadeTable(DoorFadeTable);

    #[verifier::external_type_specification]
    pub struct ExTextSlotPool(TextSlotPool);

    pub open spec fn spec_clamp_i32(x: int, lo: int, hi: int) -> int {
        if x < lo { lo } else if x > hi { hi } else { x }
    }

    pub open spec fn spec_is_space_byte(b: u8) -> bool {
        b == b' ' || b == b'\t' || b == b'\n' || b == b'\r'
    }

    pub open spec fn trigger_reg_wf(r: &TriggerRegistry) -> bool {
        r.cap <= TRIGGER_MAX_SLOTS
            && r.ptrs@.len() <= r.cap as int
            && r.tri_verts@.len() == r.ptrs@.len()
            && r.highlighted@.len() == r.ptrs@.len()
            && (forall|i: int| 0 <= i < r.ptrs@.len() ==>
                (#[trigger] r.ptrs@[i]) != 0usize
                    && r.tri_verts@[i] >= 0i32
                    && r.tri_verts@[i] % 3i32 == 0i32)
            && (forall|a: int, b: int| 0 <= a < b < r.ptrs@.len() ==>
                (#[trigger] r.ptrs@[a]) != (#[trigger] r.ptrs@[b]))
    }

    pub proof fn lemma_trigger_reg_wf_push(
        old_r: &TriggerRegistry,
        new_r: &TriggerRegistry,
        ptr: usize,
        tv: i32,
        hl: bool,
    )
        requires
            trigger_reg_wf(old_r),
            new_r.cap == old_r.cap,
            old_r.ptrs@.len() < old_r.cap as int,
            ptr != 0usize,
            tv >= 0i32 && tv % 3i32 == 0i32,
            forall|k: int| 0 <= k < old_r.ptrs@.len() ==> old_r.ptrs@[k] != ptr,
            new_r.ptrs@ == old_r.ptrs@.push(ptr),
            new_r.tri_verts@ == old_r.tri_verts@.push(tv),
            new_r.highlighted@ == old_r.highlighted@.push(hl),
        ensures
            trigger_reg_wf(new_r),
    {
        let n = old_r.ptrs@.len();
        assert forall|i: int| 0 <= i < new_r.ptrs@.len() implies
            (#[trigger] new_r.ptrs@[i]) != 0usize
                && new_r.tri_verts@[i] >= 0i32
                && new_r.tri_verts@[i] % 3i32 == 0i32
        by {
            if i < n {
                assert(new_r.ptrs@[i] == old_r.ptrs@[i]);
                assert(new_r.tri_verts@[i] == old_r.tri_verts@[i]);
            } else {
                assert(i == n);
                assert(new_r.ptrs@[i] == ptr);
                assert(new_r.tri_verts@[i] == tv);
            }
        };
        assert forall|a: int, b: int| 0 <= a < b < new_r.ptrs@.len() implies
            (#[trigger] new_r.ptrs@[a]) != (#[trigger] new_r.ptrs@[b])
        by {
            if b < n {
                assert(new_r.ptrs@[a] == old_r.ptrs@[a]);
                assert(new_r.ptrs@[b] == old_r.ptrs@[b]);
            } else {
                assert(b == n);
                assert(new_r.ptrs@[a] == old_r.ptrs@[a]);
                assert(new_r.ptrs@[b] == ptr);
                assert(old_r.ptrs@[a] != ptr);
            }
        };
    }

    pub proof fn lemma_trigger_reg_wf_remove(
        old_r: &TriggerRegistry,
        new_r: &TriggerRegistry,
        idx: int,
    )
        requires
            trigger_reg_wf(old_r),
            new_r.cap == old_r.cap,
            0 <= idx < old_r.ptrs@.len(),
            new_r.ptrs@.len() == old_r.ptrs@.len() - 1,
            new_r.tri_verts@.len() == new_r.ptrs@.len(),
            new_r.highlighted@.len() == new_r.ptrs@.len(),
            forall|i: int| 0 <= i < new_r.ptrs@.len() ==> {
                let src: int = if idx < new_r.ptrs@.len() as int && i == idx { new_r.ptrs@.len() as int } else { i };
                (#[trigger] new_r.ptrs@[i]) == old_r.ptrs@[src]
                    && new_r.tri_verts@[i] == old_r.tri_verts@[src]
            },
        ensures
            trigger_reg_wf(new_r),
    {
        let last: int = new_r.ptrs@.len() as int;
        assert forall|i: int| 0 <= i < last implies
            (#[trigger] new_r.ptrs@[i]) != 0usize
                && new_r.tri_verts@[i] >= 0i32
                && new_r.tri_verts@[i] % 3i32 == 0i32
        by {
            let src = if idx < last && i == idx { last } else { i };
            assert(0 <= src < old_r.ptrs@.len());
            assert(new_r.ptrs@[i] == old_r.ptrs@[src]);
            assert(new_r.tri_verts@[i] == old_r.tri_verts@[src]);
            assert(old_r.ptrs@[src] != 0usize);
        };
        assert forall|a: int, b: int| 0 <= a < b < last implies
            (#[trigger] new_r.ptrs@[a]) != (#[trigger] new_r.ptrs@[b])
        by {
            let oa = if idx < last && a == idx { last } else { a };
            let ob = if idx < last && b == idx { last } else { b };
            assert(oa != ob);
            assert(0 <= oa < old_r.ptrs@.len());
            assert(0 <= ob < old_r.ptrs@.len());
            assert(new_r.ptrs@[a] == old_r.ptrs@[oa]);
            assert(new_r.ptrs@[b] == old_r.ptrs@[ob]);
            if oa < ob {
                assert(old_r.ptrs@[oa] != old_r.ptrs@[ob]);
            } else {
                assert(old_r.ptrs@[ob] != old_r.ptrs@[oa]);
            }
        };
    }

    pub open spec fn door_fade_table_wf(t: &DoorFadeTable) -> bool {
        t.cap <= DOOR_MAX_CACHE
            && t.max_obj <= DOOR_MAX_OBJECTS
            && t.slots_obj@.len() == t.active_count as int
            && t.active_count <= t.cap
            && t.obj_to_slot_plus1@.len() == t.max_obj as int
            && (forall|k: int| 0 <= k < t.active_count as int ==>
                (#[trigger] t.slots_obj@[k] as int) < t.max_obj as int
                    && t.obj_to_slot_plus1@[t.slots_obj@[k] as int] as int == k + 1)
            && (forall|o: int| 0 <= o < t.max_obj as int && (#[trigger] t.obj_to_slot_plus1@[o]) != 0usize ==> {
                let k = (t.obj_to_slot_plus1@[o] as int) - 1;
                0 <= k < t.active_count as int && t.slots_obj@[k] as int == o
            })
    }

    pub open spec fn count_live_bool(live: Seq<bool>, lo: int, hi: int) -> int
        decreases if hi > lo { hi - lo } else { 0 },
    {
        if hi <= lo {
            0
        } else {
            count_live_bool(live, lo, hi - 1) + if live[hi - 1] { 1int } else { 0int }
        }
    }

    pub proof fn lemma_count_live_bool_nonneg(live: Seq<bool>, lo: int, hi: int)
        requires
            0 <= lo <= hi <= live.len(),
        ensures
            count_live_bool(live, lo, hi) >= 0,
        decreases hi - lo,
    {
        if hi > lo {
            lemma_count_live_bool_nonneg(live, lo, hi - 1);
        }
    }

    pub proof fn lemma_count_live_bool_has_true(live: Seq<bool>, lo: int, hi: int, idx: int)
        requires
            0 <= lo <= idx < hi <= live.len(),
            live[idx],
        ensures
            count_live_bool(live, lo, hi) >= 1,
        decreases hi - lo,
    {
        if idx == hi - 1 {
            lemma_count_live_bool_nonneg(live, lo, hi - 1);
        } else {
            lemma_count_live_bool_has_true(live, lo, hi - 1, idx);
        }
    }

    pub proof fn lemma_count_live_bool_ext(a: Seq<bool>, b: Seq<bool>, lo: int, hi: int)
        requires
            0 <= lo <= hi <= a.len(),
            hi <= b.len(),
            forall|i: int| lo <= i < hi ==> a[i] == b[i],
        ensures
            count_live_bool(a, lo, hi) == count_live_bool(b, lo, hi),
        decreases hi - lo,
    {
        if hi > lo {
            lemma_count_live_bool_ext(a, b, lo, hi - 1);
        }
    }

    pub proof fn lemma_count_live_bool_update(live: Seq<bool>, lo: int, hi: int, idx: int, val: bool)
        requires
            0 <= lo <= idx < hi <= live.len(),
        ensures
            count_live_bool(live.update(idx, val), lo, hi)
                == count_live_bool(live, lo, hi)
                    + (if val { 1int } else { 0int })
                    - (if live[idx] { 1int } else { 0int }),
        decreases hi - lo,
    {
        let u = live.update(idx, val);
        if idx == hi - 1 {
            lemma_count_live_bool_ext(u, live, lo, hi - 1);
        } else {
            lemma_count_live_bool_update(live, lo, hi - 1, idx, val);
        }
    }

    pub open spec fn text_pool_wf(p: &TextSlotPool) -> bool {
        1 <= p.cap <= TEXT_POOL_MAX_CAP
            && 1 <= p.high <= p.cap
            && p.gens@.len() == p.cap as int
            && p.live@.len() == p.cap as int
            && p.in_free@.len() == p.cap as int
            && !p.live@[0]
            && !p.in_free@[0]
            && (forall|i: int| 1 <= i < p.high as int ==>
                !(p.live@[i] && p.in_free@[i])
                    && (p.live@[i] ==> p.gens@[i] >= 1u16)
                    && (p.in_free@[i] ==> p.gens@[i] >= 1u16))
            && (forall|i: int| p.high as int <= i < p.cap as int ==>
                !p.live@[i] && !p.in_free@[i])
            && (forall|k: int| 0 <= k < p.free_list@.len() ==> {
                let idx = #[trigger] p.free_list@[k] as int;
                1 <= idx < p.high as int && p.in_free@[idx]
            })
            && (forall|a: int, b: int| 0 <= a < b < p.free_list@.len() ==>
                p.free_list@[a] != p.free_list@[b])
            && (p.live_count as int) == count_live_bool(p.live@, 1, p.high as int)
            && (p.live_count as int) + p.free_list@.len() == (p.high as int) - 1
    }

    pub open spec fn spec_text_handle_valid(p: &TextSlotPool, h: u32) -> bool {
        let idx = (h & TEXT_HANDLE_INDEX_MASK) as int;
        let g = (h >> 16u32) as u16;
        1 <= idx < p.high as int && p.live@[idx] && p.gens@[idx] == g
    }
}

// ===========================================================================
// 1. DbTriggers & EditSelect (Verus-verified)
// ===========================================================================

/// Normalize raw engine `TriVerts` to a safe non-negative multiple of 3.
/// Fixes C# `DbTriggers.Add` crashing with `OverflowException` on negative `trig.TriVerts`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r >= 0,
        r % 3 == 0,
        raw_verts <= 0 ==> r == 0,
        raw_verts > 0 ==> r <= raw_verts && raw_verts - r < 3,
))]
pub const fn trigger_tri_vert_count(raw_verts: i32) -> i32 {
    if raw_verts <= 0 {
        0
    } else {
        (raw_verts / 3) * 3
    }
}

/// Whether a raycast `surface_mask` admits `HitTest.TriggerSurface` (bit 30).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == ((surface_mask & TRIGGER_SURFACE_BIT) != 0u64),
))]
pub const fn trigger_surface_admits(surface_mask: u64) -> bool {
    (surface_mask & TRIGGER_SURFACE_BIT) != 0u64
}

/// Allocate the next monotonic negative synthetic trigger pointer (`DbTriggers.AddForCheck`).
/// Fixes C# `-1 - _live.Count` pointer collisions after trigger removals.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        *old(counter) > i64::MIN,
    ensures
        *final(counter) == *old(counter) - 1,
        r == *final(counter),
        *old(counter) <= 0 ==> r < 0,
))]
pub fn trigger_next_synthetic_id(counter: &mut i64) -> i64 {
    *counter -= 1;
    *counter
}

/// Construct an empty bounded trigger registry.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        cap <= TRIGGER_MAX_SLOTS,
    ensures
        trigger_reg_wf(&r),
        r.cap == cap,
        r.ptrs@.len() == 0,
        r.version == 0,
))]
pub fn new_trigger_registry(cap: usize) -> TriggerRegistry {
    TriggerRegistry {
        ptrs: Vec::new(),
        tri_verts: Vec::new(),
        highlighted: Vec::new(),
        cap,
        version: 0,
    }
}

impl TriggerRegistry {
    /// Construct an empty bounded trigger registry.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn new(cap: usize) -> Self {
        new_trigger_registry(cap)
    }

    /// Find `ptr` in the registry, returning its index or `self.ptrs.len()` if absent.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(idx =>
        requires
            trigger_reg_wf(self),
        ensures
            idx <= self.ptrs@.len(),
            idx < self.ptrs@.len() ==> self.ptrs@[idx as int] == ptr,
            idx == self.ptrs@.len() ==> forall|k: int| 0 <= k < self.ptrs@.len() ==> self.ptrs@[k] != ptr,
    ))]
    pub fn find(&self, ptr: usize) -> usize {
        let n = self.ptrs.len();
        let mut i: usize = 0;
        while i < n {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    i <= n,
                    n == self.ptrs@.len(),
                    forall|k: int| 0 <= k < i as int ==> self.ptrs@[k] != ptr,
                ]);
                verus_builtin::decreases(n - i);
            });
            if self.ptrs[i] == ptr {
                return i;
            }
            i += 1;
        }
        n
    }

    /// Insert or update a trigger entry (`ptr != 0`), normalizing `raw_verts` to a safe multiple of 3.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
        requires
            trigger_reg_wf(old(self)),
        ensures
            trigger_reg_wf(final(self)),
            final(self).cap == old(self).cap,
            ptr == 0 ==> !ok && final(self).ptrs@ == old(self).ptrs@,
            ok ==> exists|k: int| 0 <= k < final(self).ptrs@.len() && final(self).ptrs@[k] == ptr,
    ))]
    pub fn upsert(&mut self, ptr: usize, raw_verts: i32, highlight: bool) -> bool {
        if ptr == 0 {
            return false;
        }
        let tv = trigger_tri_vert_count(raw_verts);
        let idx = self.find(ptr);
        if idx < self.ptrs.len() {
            self.tri_verts[idx] = tv;
            self.highlighted[idx] = highlight;
            self.version = self.version.wrapping_add(1);
            #[cfg(verus_keep_ghost)]
            proof! {
                assert(self.ptrs@ == old(self).ptrs@);
                assert(self.ptrs@[idx as int] == ptr);
                assert forall|i: int| 0 <= i < self.ptrs@.len() implies
                    self.ptrs@[i] != 0usize
                        && self.tri_verts@[i] >= 0i32
                        && self.tri_verts@[i] % 3i32 == 0i32
                by {
                    if i == idx as int {
                        assert(self.tri_verts@[i] == tv);
                    } else {
                        assert(self.tri_verts@[i] == old(self).tri_verts@[i]);
                    }
                };
            }
            return true;
        }
        if self.ptrs.len() >= self.cap {
            return false;
        }
        #[cfg(verus_keep_ghost)]
        let new_idx = self.ptrs.len();
        self.ptrs.push(ptr);
        self.tri_verts.push(tv);
        self.highlighted.push(highlight);
        self.version = self.version.wrapping_add(1);
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(self.ptrs@[new_idx as int] == ptr);
            lemma_trigger_reg_wf_push(old(self), self, ptr, tv, highlight);
        }
        true
    }

    /// Remove a trigger by pointer (O(1) swap-remove), preserving distinctness and version monotonicity.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(removed =>
        requires
            trigger_reg_wf(old(self)),
        ensures
            trigger_reg_wf(final(self)),
            final(self).cap == old(self).cap,
            removed ==> final(self).ptrs@.len() + 1 == old(self).ptrs@.len(),
            !removed ==> final(self).ptrs@ == old(self).ptrs@,
            forall|k: int| 0 <= k < final(self).ptrs@.len() ==> final(self).ptrs@[k] != ptr,
    ))]
    pub fn remove(&mut self, ptr: usize) -> bool {
        let n = self.ptrs.len();
        let idx = self.find(ptr);
        if idx == n {
            return false;
        }
        let last = n - 1;
        if idx < last {
            let moved_ptr = self.ptrs[last];
            let moved_tv = self.tri_verts[last];
            let moved_hl = self.highlighted[last];
            self.ptrs[idx] = moved_ptr;
            self.tri_verts[idx] = moved_tv;
            self.highlighted[idx] = moved_hl;
        }
        let _ = self.ptrs.pop();
        let _ = self.tri_verts.pop();
        let _ = self.highlighted.pop();
        self.version = self.version.wrapping_add(1);
        #[cfg(verus_keep_ghost)]
        proof! {
            assert forall|i: int| 0 <= i < self.ptrs@.len() implies {
                let src: int = if (idx as int) < self.ptrs@.len() as int && i == idx as int { self.ptrs@.len() as int } else { i };
                (#[trigger] self.ptrs@[i]) == old(self).ptrs@[src]
                    && self.tri_verts@[i] == old(self).tri_verts@[src]
            } by {
                if idx < last && i == idx as int {
                    assert(self.ptrs@[i] == old(self).ptrs@[last as int]);
                    assert(self.tri_verts@[i] == old(self).tri_verts@[last as int]);
                } else {
                    assert(self.ptrs@[i] == old(self).ptrs@[i]);
                    assert(self.tri_verts@[i] == old(self).tri_verts@[i]);
                }
            };
            lemma_trigger_reg_wf_remove(old(self), self, idx as int);
            assert forall|k: int| 0 <= k < self.ptrs@.len() implies self.ptrs@[k] != ptr by {
                let src = if idx < last && k == idx as int { last as int } else { k };
                assert(src != idx as int);
                assert(self.ptrs@[k] == old(self).ptrs@[src]);
                assert(old(self).ptrs@[idx as int] == ptr);
                if src < idx as int {
                    assert(old(self).ptrs@[src] != old(self).ptrs@[idx as int]);
                } else {
                    assert(old(self).ptrs@[idx as int] != old(self).ptrs@[src]);
                }
            };
        }
        true
    }

    /// Toggle highlight state on a tracked trigger.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(found =>
        requires
            trigger_reg_wf(old(self)),
        ensures
            trigger_reg_wf(final(self)),
            final(self).ptrs@ == old(self).ptrs@,
            found ==> exists|k: int| 0 <= k < final(self).ptrs@.len()
                && final(self).ptrs@[k] == ptr
                && final(self).highlighted@[k] == enabled,
    ))]
    pub fn set_highlight(&mut self, ptr: usize, enabled: bool) -> bool {
        let idx = self.find(ptr);
        if idx == self.ptrs.len() {
            return false;
        }
        self.highlighted[idx] = enabled;
        self.version = self.version.wrapping_add(1);
        true
    }

    /// Clear all triggers on area/scene reset, bumping `version`.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            trigger_reg_wf(old(self)),
        ensures
            trigger_reg_wf(final(self)),
            final(self).cap == old(self).cap,
            final(self).ptrs@.len() == 0,
    ))]
    pub fn clear(&mut self) {
        self.ptrs = Vec::new();
        self.tri_verts = Vec::new();
        self.highlighted = Vec::new();
        self.version = self.version.wrapping_add(1);
    }
}

/// Platform backspace key code (`EditSelect.BackspaceKey`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(k =>
    ensures
        is_windows ==> k == VK_BACKSPACE_WIN,
        !is_windows ==> k == ENGINE_BACKSPACE_LINUX,
))]
pub const fn edit_backspace_key(is_windows: bool) -> i32 {
    if is_windows {
        VK_BACKSPACE_WIN
    } else {
        ENGINE_BACKSPACE_LINUX
    }
}

/// Clear a collapsed selection anchor (`EditSelect.ClearCollapsedAnchor`).
/// Clamps `anchor` against `max(total, 0)` before comparing to `caret`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        anchor < 0 ==> r == anchor,
        ({
            let t = if total > 0 { total } else { 0 };
            let eff = if anchor > t { t } else { anchor };
            anchor >= 0 && eff == caret ==> r == -1
        }),
        ({
            let t = if total > 0 { total } else { 0 };
            let eff = if anchor > t { t } else { anchor };
            anchor >= 0 && eff != caret ==> r == anchor
        }),
))]
pub const fn edit_clear_collapsed_anchor(anchor: i32, caret: i32, total: i32) -> i32 {
    if anchor < 0 {
        return anchor;
    }
    let t = if total > 0 { total } else { 0 };
    let eff = if anchor > t { t } else { anchor };
    if eff == caret { -1 } else { anchor }
}

/// Compute ordered selection range `[lo, hi)` clamped into `[0, max(total, 0)]`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.has_sel == 0 || r.has_sel == 1,
        r.has_sel == 1 ==> 0 <= r.lo && r.lo < r.hi && r.hi <= total,
        r.has_sel == 0 ==> r.lo == 0 && r.hi == 0,
))]
pub const fn edit_selection_range(anchor: i32, caret: i32, total: i32) -> EditSelectionRange {
    if total <= 0 || anchor < 0 {
        return EditSelectionRange {
            has_sel: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
            lo: 0,
            hi: 0,
        };
    }
    let a = if anchor > total { total } else { anchor };
    let c = if caret < 0 {
        0
    } else if caret > total {
        total
    } else {
        caret
    };
    if a == c {
        EditSelectionRange {
            has_sel: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
            lo: 0,
            hi: 0,
        }
    } else if a < c {
        EditSelectionRange {
            has_sel: 1,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
            lo: a,
            hi: c,
        }
    } else {
        EditSelectionRange {
            has_sel: 1,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
            lo: c,
            hi: a,
        }
    }
}

/// Saturating sum of line byte lengths (`EditSelect.Total`), fixing unchecked `int` overflow.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(total =>
    ensures
        total >= 0,
))]
pub fn edit_total_bytes(line_lens: &[i32]) -> i32 {
    let n = line_lens.len();
    let mut i: usize = 0;
    let mut sum: i32 = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n == line_lens.len(),
                sum >= 0,
            ]);
            verus_builtin::decreases(n - i);
        });
        let len = line_lens[i];
        if len > 0 {
            if sum > i32::MAX - len {
                sum = i32::MAX;
            } else {
                sum += len;
            }
        }
        i += 1;
    }
    sum
}

/// Convert `(caret_line, caret_col)` into a joined byte offset (`EditSelect.CaretAt`).
/// Fixes C# negative `caret_line` indexing crash (`d.Lines[line]`) and sum overflow.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(pos =>
    ensures
        pos >= 0,
))]
pub fn edit_caret_at(line_lens: &[i32], caret_line: i32, caret_col: i32) -> i32 {
    let n = line_lens.len();
    let line_clamped: usize = if caret_line <= 0 {
        0
    } else if (caret_line as usize) >= n {
        n
    } else {
        caret_line as usize
    };
    let mut pos: i32 = 0;
    let mut i: usize = 0;
    while i < line_clamped {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= line_clamped,
                line_clamped <= n,
                n == line_lens.len(),
                pos >= 0,
            ]);
            verus_builtin::decreases(line_clamped - i);
        });
        let len = line_lens[i];
        if len > 0 {
            if pos > i32::MAX - len {
                pos = i32::MAX;
            } else {
                pos += len;
            }
        }
        i += 1;
    }
    if line_clamped < n {
        let len = if line_lens[line_clamped] > 0 {
            line_lens[line_clamped]
        } else {
            0
        };
        let col = if caret_col < 0 {
            0
        } else if caret_col > len {
            len
        } else {
            caret_col
        };
        if pos > i32::MAX - col {
            pos = i32::MAX;
        } else {
            pos += col;
        }
    }
    pos
}

/// Map a joined byte offset back to `(line, col)` (`EditSelect.Locate`).
/// Matches `EditSelect.Locate` contract verbatim (including trailing `\n` opening line `n`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        line_lens.len() <= i32::MAX as usize,
    ensures
        0 <= r.line,
        r.line as usize <= line_lens.len(),
        r.col >= 0,
        line_lens.len() == 0 ==> r.line == 0 && r.col == 0,
        pos <= 0 ==> r.line == 0 && r.col == 0,
))]
pub fn edit_locate(line_lens: &[i32], last_ends_newline: bool, pos: i32) -> EditLineCol {
    let n = line_lens.len();
    if n == 0 || pos <= 0 {
        return EditLineCol { line: 0, col: 0 };
    }
    let mut rem: i32 = pos;
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                pos > 0,
                i <= n,
                n == line_lens.len(),
                n <= i32::MAX as usize,
                rem >= 0,
            ]);
            verus_builtin::decreases(n - i);
        });
        let len = if line_lens[i] > 0 { line_lens[i] } else { 0 };
        if rem < len {
            return EditLineCol {
                line: i as i32,
                col: rem,
            };
        }
        rem -= len;
        i += 1;
    }
    if last_ends_newline {
        EditLineCol {
            line: n as i32,
            col: 0,
        }
    } else {
        let last_len = if line_lens[n - 1] > 0 {
            line_lens[n - 1]
        } else {
            0
        };
        EditLineCol {
            line: (n - 1) as i32,
            col: last_len,
        }
    }
}

/// Whitespace predicate matching `EditSelect.Space` (`' '`, `'\t'`, `'\n'`, `'\r'`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == spec_is_space_byte(b),
))]
pub const fn edit_is_space_byte(b: u8) -> bool {
    b == b' ' || b == b'\t' || b == b'\n' || b == b'\r'
}

/// Move left to previous whitespace-delimited word boundary (`EditSelect.WordLeft`), clamping OOB `p`.
/// Fixes C# `IndexOutOfRangeException` when `p > s.Length`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        bytes.len() <= i32::MAX as usize,
    ensures
        0 <= r,
        r as usize <= bytes.len(),
        p <= 0 ==> r == 0,
        0 <= p && (p as usize) <= bytes.len() ==> r <= p,
))]
pub fn edit_word_left(bytes: &[u8], p: i32) -> i32 {
    let n = bytes.len();
    let mut idx: usize = if p <= 0 {
        0
    } else if (p as usize) > n {
        n
    } else {
        p as usize
    };
    while idx > 0 && edit_is_space_byte(bytes[idx - 1]) {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                idx <= n,
                n == bytes.len(),
                0 <= p && (p as usize) <= n ==> idx <= p as usize,
                p <= 0 ==> idx == 0,
            ]);
            verus_builtin::decreases(idx);
        });
        idx -= 1;
    }
    while idx > 0 && !edit_is_space_byte(bytes[idx - 1]) {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                idx <= n,
                n == bytes.len(),
                0 <= p && (p as usize) <= n ==> idx <= p as usize,
                p <= 0 ==> idx == 0,
            ]);
            verus_builtin::decreases(idx);
        });
        idx -= 1;
    }
    idx as i32
}

/// Move right to next whitespace-delimited word boundary (`EditSelect.WordRight`), clamping OOB `p`.
/// Fixes C# `IndexOutOfRangeException` when `p < 0`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        bytes.len() <= i32::MAX as usize,
    ensures
        0 <= r,
        r as usize <= bytes.len(),
        0 <= p && (p as usize) <= bytes.len() ==> r >= p,
))]
pub fn edit_word_right(bytes: &[u8], p: i32) -> i32 {
    let n = bytes.len();
    let mut idx: usize = if p <= 0 {
        0
    } else if (p as usize) > n {
        n
    } else {
        p as usize
    };
    while idx < n && edit_is_space_byte(bytes[idx]) {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                idx <= n,
                n == bytes.len(),
                0 <= p && (p as usize) <= n ==> idx >= p as usize,
            ]);
            verus_builtin::decreases(n - idx);
        });
        idx += 1;
    }
    while idx < n && !edit_is_space_byte(bytes[idx]) {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                idx <= n,
                n == bytes.len(),
                0 <= p && (p as usize) <= n ==> idx >= p as usize,
            ]);
            verus_builtin::decreases(n - idx);
        });
        idx += 1;
    }
    idx as i32
}

/// Expand the contiguous whitespace or non-whitespace run covering `p` (`EditSelect.WordAt`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        bytes.len() <= i32::MAX as usize,
    ensures
        0 <= r.start,
        r.start <= r.end,
        r.end as usize <= bytes.len(),
        bytes.len() == 0 ==> r.start == 0 && r.end == 0,
        bytes.len() > 0 ==> r.start < r.end,
))]
pub fn edit_word_at(bytes: &[u8], p: i32) -> EditWordSpan {
    let n = bytes.len();
    if n == 0 {
        return EditWordSpan { start: 0, end: 0 };
    }
    let clamped: usize = if p <= 0 {
        0
    } else if (p as usize) >= n {
        n - 1
    } else {
        p as usize
    };
    let ws = edit_is_space_byte(bytes[clamped]);
    let mut lo: usize = clamped;
    while lo > 0 && edit_is_space_byte(bytes[lo - 1]) == ws {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                lo <= clamped,
                clamped < n,
                n == bytes.len(),
            ]);
            verus_builtin::decreases(lo);
        });
        lo -= 1;
    }
    let mut hi: usize = clamped + 1;
    while hi < n && edit_is_space_byte(bytes[hi]) == ws {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                clamped + 1 <= hi,
                hi <= n,
                n == bytes.len(),
            ]);
            verus_builtin::decreases(n - hi);
        });
        hi += 1;
    }
    EditWordSpan {
        start: lo as i32,
        end: hi as i32,
    }
}

/// Overflow-safe buffer growth for `EditSelect.Joined` (fixes `_joined.Length * 2` wrap).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r >= 0,
        need <= 0 ==> r == (if cur > 0 { cur } else { 0 }),
        need > 0 ==> r >= need,
))]
pub const fn edit_next_buf_cap(cur: i32, need: i32) -> i32 {
    let c = if cur > 0 { cur } else { 0 };
    if need <= 0 {
        return c;
    }
    if c >= need {
        return c;
    }
    let doubled = if c >= SAFE_MAX_POW2_I32 {
        i32::MAX
    } else {
        c * 2
    };
    if doubled >= need { doubled } else { need }
}

/// Reset selection state on edit-box focus change (`EditSelect.OnFocus`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    ensures
        final(st).anchor == -1,
        final(st).dragging == 0,
))]
pub fn edit_state_on_focus_change(st: &mut EditSelectState) {
    st.anchor = -1;
    st.dragging = 0;
}

/// Begin drag / shift-click selection on mouse down (`EditSelect.OnLMouseDown`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    requires
        caret >= 0,
    ensures
        final(st).dragging == 1,
        !shift ==> final(st).anchor == caret,
        shift && old(st).anchor < 0 ==> final(st).anchor == caret,
        shift && old(st).anchor >= 0 ==> final(st).anchor == old(st).anchor,
))]
pub fn edit_state_on_mouse_down(st: &mut EditSelectState, caret: i32, shift: bool) {
    if !shift || st.anchor < 0 {
        st.anchor = caret;
    }
    st.dragging = 1;
}

/// Finish drag on mouse up, collapsing anchor when effective anchor equals caret.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    ensures
        final(st).dragging == 0,
        ({
            let t = if total > 0 { total } else { 0 };
            let eff = if old(st).anchor > t { t } else { old(st).anchor };
            old(st).anchor >= 0 && eff == caret ==> final(st).anchor == -1
        }),
))]
pub fn edit_state_on_mouse_up(st: &mut EditSelectState, caret: i32, total: i32) {
    st.dragging = 0;
    st.anchor = edit_clear_collapsed_anchor(st.anchor, caret, total);
}

// ===========================================================================
// 2. DoorFade Table & Lifecycle (Verus-verified)
// ===========================================================================

/// Allocate an empty `DoorFadeTable` with bounded cache capacity and object index range.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(t =>
    requires
        cap <= DOOR_MAX_CACHE,
        max_obj <= DOOR_MAX_OBJECTS,
    ensures
        door_fade_table_wf(&t),
        t.cap == cap,
        t.max_obj == max_obj,
        t.active_count == 0,
        t.scene_epoch == 0,
))]
pub fn new_door_fade_table(cap: usize, max_obj: usize) -> DoorFadeTable {
    let obj_to_slot_plus1: Vec<usize> = alloc::vec![0usize; max_obj];
    DoorFadeTable {
        slots_obj: Vec::new(),
        obj_to_slot_plus1,
        active_count: 0,
        cap,
        max_obj,
        scene_epoch: 0,
    }
}

impl DoorFadeTable {
    /// Allocate an empty `DoorFadeTable` with bounded cache capacity and object index range.
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn new(cap: usize, max_obj: usize) -> Self {
        new_door_fade_table(cap, max_obj)
    }

    /// Look up the cache slot (`0..active_count`) of `obj`, or `usize::MAX` if not cached.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        requires
            door_fade_table_wf(self),
        ensures
            obj >= self.max_obj ==> r == usize::MAX,
            r != usize::MAX ==> (r as int) < self.active_count as int
                && self.slots_obj@[r as int] == obj
                && self.obj_to_slot_plus1@[obj as int] as int == (r as int) + 1,
            r == usize::MAX && obj < self.max_obj ==> self.obj_to_slot_plus1@[obj as int] == 0usize,
    ))]
    pub fn lookup(&self, obj: usize) -> usize {
        if obj >= self.max_obj {
            return usize::MAX;
        }
        let p1 = self.obj_to_slot_plus1[obj];
        if p1 == 0 {
            usize::MAX
        } else {
            p1 - 1
        }
    }

    /// Track `obj` in the cache table, returning its slot index (`< cap`) or `usize::MAX` if full/OOB.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(slot =>
        requires
            door_fade_table_wf(old(self)),
        ensures
            door_fade_table_wf(final(self)),
            final(self).cap == old(self).cap,
            final(self).max_obj == old(self).max_obj,
            final(self).scene_epoch == old(self).scene_epoch,
            slot != usize::MAX ==> (slot as int) < final(self).active_count as int
                && final(self).slots_obj@[slot as int] == obj
                && final(self).obj_to_slot_plus1@[obj as int] as int == (slot as int) + 1,
            (obj < old(self).max_obj && old(self).active_count < old(self).cap) ==> slot != usize::MAX,
    ))]
    pub fn track(&mut self, obj: usize) -> usize {
        if obj >= self.max_obj {
            return usize::MAX;
        }
        let existing = self.obj_to_slot_plus1[obj];
        if existing != 0 {
            return existing - 1;
        }
        if self.active_count >= self.cap {
            return usize::MAX;
        }
        let slot = self.active_count;
        self.slots_obj.push(obj);
        self.obj_to_slot_plus1[obj] = slot + 1;
        self.active_count = slot + 1;
        slot
    }

    /// Untrack a destroyed or evicted door in O(1) via swap-remove, leaving ZERO stale index mapping.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(removed =>
        requires
            door_fade_table_wf(old(self)),
        ensures
            door_fade_table_wf(final(self)),
            final(self).cap == old(self).cap,
            final(self).max_obj == old(self).max_obj,
            final(self).scene_epoch == old(self).scene_epoch,
            obj < final(self).max_obj ==> final(self).obj_to_slot_plus1@[obj as int] == 0usize,
            removed ==> final(self).active_count + 1 == old(self).active_count,
            !removed ==> final(self).active_count == old(self).active_count,
    ))]
    pub fn untrack(&mut self, obj: usize) -> bool {
        if obj >= self.max_obj {
            return false;
        }
        let p1 = self.obj_to_slot_plus1[obj];
        if p1 == 0 {
            return false;
        }
        let slot = p1 - 1;
        let last = self.active_count - 1;
        if slot < last {
            let moved_obj = self.slots_obj[last];
            #[cfg(verus_keep_ghost)]
            proof! {
                assert(self.obj_to_slot_plus1@[moved_obj as int] as int == (last as int) + 1);
                assert(self.obj_to_slot_plus1@[obj as int] as int == (slot as int) + 1);
                assert(moved_obj != obj);
            }
            self.slots_obj[slot] = moved_obj;
            self.obj_to_slot_plus1[moved_obj] = slot + 1;
        }
        let _ = self.slots_obj.pop();
        self.obj_to_slot_plus1[obj] = 0;
        self.active_count = last;
        true
    }

    /// Reset all tracked door cache mappings for a new scene/area epoch.
    /// Fixes C# `DoorFade.RebuildDoorList` stale `CacheIdxPlus1` leaks across door destruction / area transitions.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
        requires
            door_fade_table_wf(old(self)),
        ensures
            door_fade_table_wf(final(self)),
            final(self).cap == old(self).cap,
            final(self).max_obj == old(self).max_obj,
            final(self).active_count == 0,
            final(self).scene_epoch == new_epoch,
            forall|o: int| 0 <= o < final(self).max_obj as int ==> final(self).obj_to_slot_plus1@[o] == 0usize,
    ))]
    pub fn reset_for_scene(&mut self, new_epoch: u64) {
        let n = self.active_count;
        let mut i: usize = 0;
        while i < n {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    i <= n,
                    n == self.active_count,
                    self.slots_obj@.len() == n as int,
                    self.obj_to_slot_plus1@.len() == self.max_obj as int,
                    forall|k: int| 0 <= k < n as int ==> (self.slots_obj@[k] as int) < self.max_obj as int,
                    forall|k: int| 0 <= k < i as int ==> self.obj_to_slot_plus1@[self.slots_obj@[k] as int] == 0usize,
                    forall|k: int| i as int <= k < n as int ==> self.obj_to_slot_plus1@[self.slots_obj@[k] as int] as int == k + 1,
                    forall|o: int| 0 <= o < self.max_obj as int && self.obj_to_slot_plus1@[o] != 0usize ==> {
                        let k = (self.obj_to_slot_plus1@[o] as int) - 1;
                        i as int <= k < n as int && self.slots_obj@[k] as int == o
                    },
                ]);
                verus_builtin::decreases(n - i);
            });
            let o = self.slots_obj[i];
            self.obj_to_slot_plus1[o] = 0;
            i += 1;
        }
        self.slots_obj = Vec::new();
        self.active_count = 0;
        self.scene_epoch = new_epoch;
    }
}

/// Whether `DoorFade` must clear its door cache for a scene transition.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(changed =>
    ensures
        changed == (cur_scene != new_scene),
))]
pub const fn door_fade_scene_changed(cur_scene: i32, new_scene: i32) -> bool {
    cur_scene != new_scene
}

// ===========================================================================
// 3. TileBuild, TileBuild.Stitch & TileHlod (Verus-verified)
// ===========================================================================

/// Normalize tile orientation to `0..=3` (`orient & 3`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r <= 3u8,
))]
pub fn tile_orient_norm(orient: i32) -> u8 {
    let m = (orient & 3) as u8;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((orient & 3i32) >= 0i32 && (orient & 3i32) <= 3i32) by (bit_vector);
    }
    m
}

/// Exact integer quarter-turn `(cos, sin)` about `+Z` (`orient 1` rotates `+X -> +Y`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.cos * r.cos + r.sin * r.sin == 1,
        (r.cos == 1 && r.sin == 0)
            || (r.cos == 0 && r.sin == 1)
            || (r.cos == -1 && r.sin == 0)
            || (r.cos == 0 && r.sin == -1),
))]
pub fn tile_orient_cos_sin(orient: i32) -> TileOrientCosSin {
    match tile_orient_norm(orient) {
        0 => TileOrientCosSin { cos: 1, sin: 0 },
        1 => TileOrientCosSin { cos: 0, sin: 1 },
        2 => TileOrientCosSin { cos: -1, sin: 0 },
        _ => TileOrientCosSin { cos: 0, sin: -1 },
    }
}

/// Border ring width in tiles for an area (`TileBuild.InitGrid`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ring =>
    ensures
        0 <= ring && ring <= TILE_ENGINE_RING,
        !border_enabled ==> ring == 0,
        border_enabled && (grid_w >= TILE_LARGE_AREA || grid_h >= TILE_LARGE_AREA) ==> ring <= TILE_LARGE_RING,
))]
pub const fn tile_ring_for_area(
    grid_w: i32,
    grid_h: i32,
    border_enabled: bool,
    area_border_ring: i32,
) -> i32 {
    if !border_enabled {
        return 0;
    }
    let mut r = if area_border_ring < 0 {
        0
    } else if area_border_ring > TILE_ENGINE_RING {
        TILE_ENGINE_RING
    } else {
        area_border_ring
    };
    if (grid_w >= TILE_LARGE_AREA || grid_h >= TILE_LARGE_AREA) && r > TILE_LARGE_RING {
        r = TILE_LARGE_RING;
    }
    r
}

/// Whether grid cell `(gx, gy)` lies past the border `ring` around `[0, grid_w) x [0, grid_h)`.
/// Fixes C# `TileBuild.PastRing` signed overflow on `gx == i32::MIN` (`-gx` overflowed negative).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(past =>
    ensures
        ({
            let gx64 = gx as int;
            let gy64 = gy as int;
            let gw64 = if grid_w > 0 { grid_w as int } else { 0int };
            let gh64 = if grid_h > 0 { grid_h as int } else { 0int };
            let r64 = if ring > 0 { ring as int } else { 0int };
            let dx = if gx64 < 0 { -gx64 } else if gx64 >= gw64 { gx64 - gw64 + 1 } else { 0int };
            let dy = if gy64 < 0 { -gy64 } else if gy64 >= gh64 { gy64 - gh64 + 1 } else { 0int };
            past == (dx > r64 || dy > r64)
        }),
))]
pub const fn tile_past_ring(gx: i32, gy: i32, grid_w: i32, grid_h: i32, ring: i32) -> bool {
    let gx64 = gx as i64;
    let gy64 = gy as i64;
    let gw64 = if grid_w > 0 { grid_w as i64 } else { 0 };
    let gh64 = if grid_h > 0 { grid_h as i64 } else { 0 };
    let r64 = if ring > 0 { ring as i64 } else { 0 };
    let dx = if gx64 < 0 {
        -gx64
    } else if gx64 >= gw64 {
        gx64 - gw64 + 1
    } else {
        0
    };
    let dy = if gy64 < 0 {
        -gy64
    } else if gy64 >= gh64 {
        gy64 - gh64 + 1
    } else {
        0
    };
    dx > r64 || dy > r64
}

/// Map neighbor offset `(dx, dy)` in `[-1, 1] x [-1, 1]` to a flat slot `0..=8`, or `-1` if OOB.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(slot =>
    ensures
        (-1 <= dx && dx <= 1 && -1 <= dy && dy <= 1) ==> (0 <= slot && slot < 9),
        !( -1 <= dx && dx <= 1 && -1 <= dy && dy <= 1 ) ==> slot == -1,
))]
pub const fn stitch_neighbor_slot(dx: i32, dy: i32) -> i32 {
    if dx < -1 || dx > 1 || dy < -1 || dy > 1 {
        -1
    } else {
        (dy + 1) * 3 + (dx + 1)
    }
}

/// Overflow-checked neighbor tile coordinate `(gx + dx, gy + dy)` (`TileBuild.Stitch`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.valid == 0 || r.valid == 1,
        r.valid == 1 ==> (r.gx as int == gx as int + dx as int) && (r.gy as int == gy as int + dy as int),
))]
pub const fn stitch_neighbor_coord(gx: i32, gy: i32, dx: i32, dy: i32) -> TileGridCoord {
    let nx = (gx as i64) + (dx as i64);
    let ny = (gy as i64) + (dy as i64);
    if nx < (i32::MIN as i64)
        || nx > (i32::MAX as i64)
        || ny < (i32::MIN as i64)
        || ny > (i32::MAX as i64)
    {
        TileGridCoord {
            gx: 0,
            gy: 0,
            valid: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
        }
    } else {
        TileGridCoord {
            gx: nx as i32,
            gy: ny as i32,
            valid: 1,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
        }
    }
}

/// Validate a single triangle's vertex indices against `vert_count`.
/// Fixes C# `TileBuild.Stitch.CollectNeighborBoundaryEdges` unchecked `bIdx[(int)indices[k]]` crash.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        ok == ((i0 as usize) < vert_count && (i1 as usize) < vert_count && (i2 as usize) < vert_count),
))]
pub const fn stitch_validate_tri_indices(i0: u32, i1: u32, i2: u32, vert_count: usize) -> bool {
    (i0 as usize) < vert_count && (i1 as usize) < vert_count && (i2 as usize) < vert_count
}

/// Validate an entire index buffer against `vert_count` (also checks multiple-of-3 triangle framing).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        ok ==> (indices.len() % 3 == 0
            && forall|k: int| 0 <= k < indices.len() ==> (indices@[k] as usize) < vert_count),
))]
pub fn stitch_validate_index_buffer(indices: &[u32], vert_count: usize) -> bool {
    let n = indices.len();
    if n % 3 != 0 {
        return false;
    }
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n == indices.len(),
                forall|k: int| 0 <= k < i as int ==> (indices@[k] as usize) < vert_count,
            ]);
            verus_builtin::decreases(n - i);
        });
        if (indices[i] as usize) >= vert_count {
            return false;
        }
        i += 1;
    }
    true
}

/// Pack 3D quantized cell coordinates `(ix, iy, iz)` into a 63-bit key (21 bits per axis),
/// matching `TileBuild.Stitch.CellKey3D` / `CellKey3DOffset`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(key =>
    ensures
        key >= 0,
        ((key >> 42i64) & 0x1F_FFFFi64) == ((ix as i64) & 0x1F_FFFFi64),
        ((key >> 21i64) & 0x1F_FFFFi64) == ((iy as i64) & 0x1F_FFFFi64),
        (key & 0x1F_FFFFi64) == ((iz as i64) & 0x1F_FFFFi64),
))]
pub fn stitch_cell_key_3d_i64(ix: i32, iy: i32, iz: i32) -> i64 {
    let x = ((ix as i64) & 0x1F_FFFFi64) << 42;
    let y = ((iy as i64) & 0x1F_FFFFi64) << 21;
    let z = (iz as i64) & 0x1F_FFFFi64;
    let key = x | y | z;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(
            key >= 0i64
                && ((key >> 42i64) & 0x1F_FFFFi64) == ((ix as i64) & 0x1F_FFFFi64)
                && ((key >> 21i64) & 0x1F_FFFFi64) == ((iy as i64) & 0x1F_FFFFi64)
                && (key & 0x1F_FFFFi64) == ((iz as i64) & 0x1F_FFFFi64)
        ) by (bit_vector)
            requires
                x == (((ix as i64) & 0x1F_FFFFi64) << 42i64),
                y == (((iy as i64) & 0x1F_FFFFi64) << 21i64),
                z == ((iz as i64) & 0x1F_FFFFi64),
                key == (x | y | z);
    }
    key
}

/// Pack HLOD chunk coordinates `(cx, cy)` (clamped to `[-128, 127]`) into a 16-bit key.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(key =>
    ensures
        0 <= key && key < 65_536,
        HLOD_CHUNK_MIN <= cx && cx <= HLOD_CHUNK_MAX && HLOD_CHUNK_MIN <= cy && cy <= HLOD_CHUNK_MAX ==>
            key == (cy + 128) * 256 + (cx + 128),
))]
pub const fn hlod_chunk_key_pack(cx: i32, cy: i32) -> i32 {
    let x = if cx < HLOD_CHUNK_MIN {
        HLOD_CHUNK_MIN
    } else if cx > HLOD_CHUNK_MAX {
        HLOD_CHUNK_MAX
    } else {
        cx
    };
    let y = if cy < HLOD_CHUNK_MIN {
        HLOD_CHUNK_MIN
    } else if cy > HLOD_CHUNK_MAX {
        HLOD_CHUNK_MAX
    } else {
        cy
    };
    (y + 128) * 256 + (x + 128)
}

/// Unpack a 16-bit HLOD chunk key back into `(cx, cy) in [-128, 127]`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(c =>
    requires
        0 <= key && key < 65_536,
    ensures
        HLOD_CHUNK_MIN <= c.cx && c.cx <= HLOD_CHUNK_MAX,
        HLOD_CHUNK_MIN <= c.cy && c.cy <= HLOD_CHUNK_MAX,
        (c.cy + 128) * 256 + (c.cx + 128) == key,
))]
pub const fn hlod_chunk_key_unpack(key: i32) -> HlodChunkCoord {
    HlodChunkCoord {
        cx: (key % 256) - 128,
        cy: (key / 256) - 128,
    }
}

/// Encode `CullPass.EncodeHlod` float bits (`0x3F800000 | (mode << 16) | ((cy+128) << 8) | (cx+128)`).
/// Returns `0` for `mode == 0` or invalid `mode > 2`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(bits =>
    ensures
        (mode == 0u8 || mode > 2u8) ==> bits == 0u32,
        (mode == 1u8 || mode == 2u8) ==> (
            bits >= HLOD_TAG_BASE + 65_536u32
                && bits < HLOD_TAG_BASE + 3u32 * 65_536u32
        ),
        (mode == 1u8 || mode == 2u8)
            && HLOD_CHUNK_MIN <= cx && cx <= HLOD_CHUNK_MAX
            && HLOD_CHUNK_MIN <= cy && cy <= HLOD_CHUNK_MAX ==>
            bits as int == HLOD_TAG_BASE as int
                + (mode as int) * 65_536
                + (cy as int + 128) * 256
                + (cx as int + 128),
))]
pub const fn hlod_tag_encode_bits(cx: i32, cy: i32, mode: u8) -> u32 {
    if mode == 0 || mode > 2 {
        return 0;
    }
    let key = hlod_chunk_key_pack(cx, cy) as u32;
    HLOD_TAG_BASE + (mode as u32) * 65_536u32 + key
}

/// Decode `CullPass.DecodeHlod` float bits back into `(mode, cx, cy)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.valid == 0 || r.valid == 1,
        (bits >= HLOD_TAG_BASE + 65_536u32 && bits < HLOD_TAG_BASE + 3u32 * 65_536u32) ==> r.valid == 1,
        r.valid == 1 ==> (
            (r.mode == 1u8 || r.mode == 2u8)
                && HLOD_CHUNK_MIN <= r.cx && r.cx <= HLOD_CHUNK_MAX
                && HLOD_CHUNK_MIN <= r.cy && r.cy <= HLOD_CHUNK_MAX
                && bits as int == HLOD_TAG_BASE as int
                    + (r.mode as int) * 65_536
                    + (r.cy as int + 128) * 256
                    + (r.cx as int + 128)
        ),
        r.valid == 0 ==> r.mode == 0u8 && r.cx == 0 && r.cy == 0,
))]
pub const fn hlod_tag_decode_bits(bits: u32) -> HlodTagDecoded {
    if bits < HLOD_TAG_BASE + 65_536u32 || bits >= HLOD_TAG_BASE + 3u32 * 65_536u32 {
        return HlodTagDecoded {
            mode: 0,
            valid: 0,
            _pad0: 0,
            _pad1: 0,
            cx: 0,
            cy: 0,
        };
    }
    let payload = bits - HLOD_TAG_BASE;
    let mode = (payload / 65_536u32) as u8;
    let key = (payload % 65_536u32) as i32;
    let coord = hlod_chunk_key_unpack(key);
    HlodTagDecoded {
        mode,
        valid: 1,
        _pad0: 0,
        _pad1: 0,
        cx: coord.cx,
        cy: coord.cy,
    }
}

/// Whether an HLOD chunk bucket meets `TileHlod.AcceptBucket` thresholds.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        ok == (total_tris >= HLOD_MIN_CHUNK_TRIS
            && (member_count >= 2 || (member_count >= 1 && total_tris >= HLOD_MIN_SINGLE_MEMBER_TRIS))),
))]
pub const fn hlod_accept_bucket(member_count: i32, total_tris: i32) -> bool {
    total_tris >= HLOD_MIN_CHUNK_TRIS
        && (member_count >= 2 || (member_count >= 1 && total_tris >= HLOD_MIN_SINGLE_MEMBER_TRIS))
}

/// Whether adding `(add_verts, add_tris)` fits in an HLOD bucket without exceeding
/// `HLOD_MAX_BUCKET_VERTS` (`< 65536` for `u16` indices) or overflowing `total_tris * 3`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        ok ==> (cur_verts >= 0 && add_verts >= 0 && cur_tris >= 0 && add_tris >= 0
            && (cur_verts as int) + (add_verts as int) <= HLOD_MAX_BUCKET_VERTS as int
            && ((cur_tris as int) + (add_tris as int)) * 3 <= i32::MAX as int),
))]
pub const fn hlod_bucket_can_add(
    cur_verts: i32,
    add_verts: i32,
    cur_tris: i32,
    add_tris: i32,
) -> bool {
    if cur_verts < 0 || add_verts < 0 || cur_tris < 0 || add_tris < 0 {
        return false;
    }
    let v_sum = (cur_verts as i64) + (add_verts as i64);
    let t_sum = (cur_tris as i64) + (add_tris as i64);
    v_sum <= (HLOD_MAX_BUCKET_VERTS as i64) && t_sum * 3 <= (i32::MAX as i64)
}

/// Overflow-free power-of-two capacity growth (`TileHlod.NextCap`).
/// Fixes C# infinite loop when `need > (1 << 30)` or `cur < 0` due to signed `int` wrap.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r >= 0,
        need <= 0 ==> r == (if cur > 0 { cur } else { 0 }),
        need > 0 ==> r >= need,
        0 < need && need <= SAFE_MAX_POW2_I32 && cur <= SAFE_MAX_POW2_I32 ==> r <= SAFE_MAX_POW2_I32,
))]
pub fn hlod_next_cap(cur: i32, need: i32) -> i32 {
    let c = if cur > 0 { cur } else { 0 };
    if need <= 0 {
        return c;
    }
    if c >= need {
        return c;
    }
    if need > SAFE_MAX_POW2_I32 {
        return need;
    }
    let mut cap: i32 = if c > 0 { c } else { 1 };
    while cap < need {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                1 <= cap,
                cap <= SAFE_MAX_POW2_I32,
                need <= SAFE_MAX_POW2_I32,
            ]);
            verus_builtin::decreases(SAFE_MAX_POW2_I32 - cap);
        });
        if cap > SAFE_MAX_POW2_I32 / 2 {
            cap = SAFE_MAX_POW2_I32;
        } else {
            cap *= 2;
        }
    }
    cap
}

/// Step the HLOD settle-frame state machine by one frame (`TileHlod.SettleFrames == 20`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(act =>
    ensures
        act.should_build == 0 || act.should_build == 1,
        act.should_clear == 0 || act.should_clear == 1,
        !(act.should_build == 1 && act.should_clear == 1),
        !enabled ==> act.should_clear == 1 && act.should_build == 0 && final(st).stable_frames == 0,
        final(st).stable_frames >= 0,
        act.next_stable_frames == final(st).stable_frames,
))]
pub fn hlod_settle_step(
    st: &mut HlodSettleState,
    static_gen: i32,
    enabled: bool,
) -> HlodSettleAction {
    if !enabled {
        st.stable_frames = 0;
        st.built_for_gen = -1;
        return HlodSettleAction {
            should_build: 0,
            should_clear: 1,
            _pad0: 0,
            _pad1: 0,
            next_stable_frames: 0,
        };
    }
    if static_gen != st.last_static_gen {
        st.last_static_gen = static_gen;
        st.stable_frames = 0;
        return HlodSettleAction {
            should_build: 0,
            should_clear: 0,
            _pad0: 0,
            _pad1: 0,
            next_stable_frames: 0,
        };
    }
    if st.stable_frames < 0 {
        st.stable_frames = 0;
    } else if st.stable_frames < HLOD_SETTLE_FRAMES {
        st.stable_frames += 1;
    }
    let build = st.stable_frames >= HLOD_SETTLE_FRAMES && st.built_for_gen != static_gen;
    if build {
        st.built_for_gen = static_gen;
    }
    HlodSettleAction {
        should_build: if build { 1 } else { 0 },
        should_clear: 0,
        _pad0: 0,
        _pad1: 0,
        next_stable_frames: st.stable_frames,
    }
}

// ===========================================================================
// 4. DbLights & CxLightIsStatic / Bit 128 Contract (Verus-verified)
// ===========================================================================

/// Encode light cube slot, static flag, ambient flag, and lightmap set index into the shader
/// slot word (`AlloyLights.cs:752-754`, `cx_lightfrag.glsl:416-428`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(w =>
    requires
        LIGHT_SLOT_NONE <= slot && slot <= LIGHT_SLOT_MAX,
        LIGHT_SET_MIN <= set_index && set_index <= LIGHT_SET_MAX,
    ensures
        is_ambient ==> w == LIGHT_SLOT_AMBIENT && w < CX_LIGHT_STATIC_THRESHOLD,
        !is_ambient && is_static ==> w >= CX_LIGHT_STATIC_THRESHOLD
            && w == slot + CX_LIGHT_STATIC + CX_LIGHT_SET * (set_index + 1),
        !is_ambient && !is_static ==> w == slot && w < CX_LIGHT_STATIC_THRESHOLD,
))]
pub const fn light_pack_slot_word(
    slot: i32,
    is_static: bool,
    is_ambient: bool,
    set_index: i32,
) -> i32 {
    if is_ambient {
        LIGHT_SLOT_AMBIENT
    } else if is_static {
        slot + CX_LIGHT_STATIC + CX_LIGHT_SET * (set_index + 1)
    } else {
        slot
    }
}

/// Shader `CxLightIsStatic(w)` predicate (`w >= 128`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (w >= CX_LIGHT_STATIC_THRESHOLD),
))]
pub const fn light_is_static_word(w: i32) -> bool {
    w >= CX_LIGHT_STATIC_THRESHOLD
}

/// Decode `CxLightIsStatic`, `CxLightSet`, and `CxLightSlot` from the packed shader slot word.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(d =>
    ensures
        d.is_static == (if w >= CX_LIGHT_STATIC_THRESHOLD { 1u8 } else { 0u8 }),
        d.is_ambient == (if w == LIGHT_SLOT_AMBIENT { 1u8 } else { 0u8 }),
        w < CX_LIGHT_STATIC_THRESHOLD ==> d.slot == w && d.set_index == -1,
        w >= CX_LIGHT_STATIC_THRESHOLD ==> (
            (d.set_index as int) == ((w as int) - (CX_LIGHT_STATIC_THRESHOLD as int)) / (CX_LIGHT_SET as int) - 1
                && (d.slot as int) == (w as int) - (CX_LIGHT_STATIC as int) - (CX_LIGHT_SET as int) * ((d.set_index as int) + 1)
        ),
))]
pub const fn light_decode_slot_word(w: i32) -> LightSlotDecoded {
    if w >= CX_LIGHT_STATIC_THRESHOLD {
        let set_index = (w - CX_LIGHT_STATIC_THRESHOLD) / CX_LIGHT_SET - 1;
        let slot = w - CX_LIGHT_STATIC - CX_LIGHT_SET * (set_index + 1);
        LightSlotDecoded {
            is_static: 1,
            is_ambient: 0,
            _pad0: 0,
            _pad1: 0,
            slot,
            set_index,
        }
    } else if w == LIGHT_SLOT_AMBIENT {
        LightSlotDecoded {
            is_static: 0,
            is_ambient: 1,
            _pad0: 0,
            _pad1: 0,
            slot: LIGHT_SLOT_AMBIENT,
            set_index: -1,
        }
    } else {
        LightSlotDecoded {
            is_static: 0,
            is_ambient: 0,
            _pad0: 0,
            _pad1: 0,
            slot: w,
            set_index: -1,
        }
    }
}

/// Whether a light record qualifies as a static lightmap source (`DbLights.IsStaticLightSource`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == (is_tile && !dynamic && !ambient_only && !lens_flare && !shadow_caster),
))]
pub const fn light_static_source_eligible(
    is_tile: bool,
    dynamic: bool,
    ambient_only: bool,
    lens_flare: bool,
    shadow_caster: bool,
) -> bool {
    is_tile && !dynamic && !ambient_only && !lens_flare && !shadow_caster
}

/// Whether the periodic full-table resync is due (`DbLights.ResyncPeriod`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(due =>
    ensures
        due == (since_resync >= LIGHT_RESYNC_PERIOD),
))]
pub const fn light_resync_due(since_resync: i32) -> bool {
    since_resync >= LIGHT_RESYNC_PERIOD
}

/// Adaptive per-froxel light bin cap (`AlloyLights.EffectiveBinCapFor`), bounded in `[16, 256]`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(cap =>
    ensures
        16 <= cap && cap <= 256,
))]
pub const fn light_effective_bin_cap(configured: i32, light_count: i32, prev_cap: i32) -> i32 {
    if configured > 0 {
        if configured < 16 {
            16
        } else if configured > 256 {
            256
        } else {
            configured
        }
    } else {
        let want = if light_count <= 32 {
            32
        } else if light_count <= 64 {
            64
        } else if light_count <= 128 {
            128
        } else {
            256
        };
        if prev_cap >= 16 && prev_cap <= 256 && want < prev_cap {
            // Hysteresis: hold previous cap until light count drops well below step boundary.
            if light_count > (prev_cap / 2) {
                prev_cap
            } else {
                want
            }
        } else {
            want
        }
    }
}

// ===========================================================================
// 5. TextObjects & TextSlots (Verus-verified)
// ===========================================================================

/// Advance a 16-bit slot generation counter without ever landing on `0` or staying equal to `g`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r >= 1u16,
        r != g,
))]
pub const fn text_next_gen(g: u16) -> u16 {
    if g == 0 || g == u16::MAX {
        1
    } else {
        g + 1
    }
}

/// Pack `(idx, generation)` into a non-zero generational handle `((generation << 16) | idx)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(h =>
    requires
        1 <= idx && idx < TEXT_POOL_MAX_CAP,
        generation >= 1u16,
    ensures
        (h & TEXT_HANDLE_INDEX_MASK) == idx as u32,
        (h >> 16u32) == generation as u32,
        h != 0u32,
))]
pub fn text_make_handle(idx: usize, generation: u16) -> u32 {
    let i32_part = idx as u32;
    let g32_part = (generation as u32) << 16u32;
    let h = g32_part | i32_part;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((h & 0x0000_FFFFu32) == i32_part) by (bit_vector)
            requires i32_part >= 1u32, i32_part < 0x1_0000u32, g32_part == ((generation as u32) << 16u32), h == (g32_part | i32_part);
        assert((h >> 16u32) == (generation as u32)) by (bit_vector)
            requires i32_part >= 1u32, i32_part < 0x1_0000u32, g32_part == ((generation as u32) << 16u32), h == (g32_part | i32_part);
        assert(h != 0u32) by (bit_vector)
            requires i32_part >= 1u32, i32_part < 0x1_0000u32, g32_part == ((generation as u32) << 16u32), h == (g32_part | i32_part);
    }
    h
}

/// Construct a generational text-slot pool of capacity `cap` (`1 <= cap <= 65536`; slot 0 is null).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(p =>
    requires
        1 <= cap && cap <= TEXT_POOL_MAX_CAP,
    ensures
        text_pool_wf(&p),
        p.cap == cap,
        p.high == 1,
        p.live_count == 0,
))]
pub fn new_text_slot_pool(cap: usize) -> TextSlotPool {
    let gens: Vec<u16> = alloc::vec![0u16; cap];
    let live: Vec<bool> = alloc::vec![false; cap];
    let in_free: Vec<bool> = alloc::vec![false; cap];
    TextSlotPool {
        cap,
        gens,
        live,
        free_list: Vec::new(),
        in_free,
        high: 1,
        live_count: 0,
    }
}

impl TextSlotPool {
    /// Construct a generational text-slot pool of capacity `cap` (`1 <= cap <= 65536`; slot 0 is null).
    #[cfg_attr(verus_keep_ghost, verifier::external)]
    pub fn new(cap: usize) -> Self {
        new_text_slot_pool(cap)
    }

    /// Check whether generational handle `h` refers to a currently live slot.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
        requires
            text_pool_wf(self),
        ensures
            ok == spec_text_handle_valid(self, h),
    ))]
    pub fn valid(&self, h: u32) -> bool {
        let idx = (h & TEXT_HANDLE_INDEX_MASK) as usize;
        if idx == 0 || idx >= self.high {
            return false;
        }
        let g = (h >> 16u32) as u16;
        self.live[idx] && self.gens[idx] == g
    }

    /// Allocate a slot handle (reusing from `free_list` first, then advancing `high`), or `0` if full.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(h =>
        requires
            text_pool_wf(old(self)),
        ensures
            text_pool_wf(final(self)),
            final(self).cap == old(self).cap,
            final(self).high >= old(self).high,
            forall|i: int| 1 <= i < old(self).high as int && old(self).gens@[i] >= 1u16 ==>
                final(self).gens@[i] == old(self).gens@[i],
            h == 0u32 ==> final(self).live_count == old(self).live_count,
            (old(self).free_list@.len() > 0 || old(self).high < old(self).cap) ==> h != 0u32,
            h != 0u32 ==> (
                spec_text_handle_valid(final(self), h)
                    && final(self).live_count == old(self).live_count + 1
            ),
    ))]
    pub fn alloc(&mut self) -> u32 {
        if let Some(idx) = self.free_list.pop() {
            self.in_free[idx] = false;
            self.live[idx] = true;
            #[cfg(verus_keep_ghost)]
            proof! {
                lemma_count_live_bool_update(old(self).live@, 1, self.high as int, idx as int, true);
            }
            let g = if self.gens[idx] == 0 {
                let ng = text_next_gen(0);
                self.gens[idx] = ng;
                ng
            } else {
                self.gens[idx]
            };
            self.live_count += 1;
            return text_make_handle(idx, g);
        }
        if self.high >= self.cap {
            return 0;
        }
        let idx = self.high;
        self.high += 1;
        let g = text_next_gen(self.gens[idx]);
        self.gens[idx] = g;
        self.live[idx] = true;
        #[cfg(verus_keep_ghost)]
        proof! {
            lemma_count_live_bool_ext(self.live@, old(self).live@, 1, idx as int);
        }
        self.live_count += 1;
        text_make_handle(idx, g)
    }

    /// Free handle `h`, bumping its slot's generation so double-free and stale/ABA reuse are rejected.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(freed =>
        requires
            text_pool_wf(old(self)),
        ensures
            text_pool_wf(final(self)),
            final(self).cap == old(self).cap,
            final(self).high == old(self).high,
            freed == spec_text_handle_valid(old(self), h),
            !spec_text_handle_valid(final(self), h),
            freed ==> final(self).live_count + 1 == old(self).live_count,
            !freed ==> final(self).live_count == old(self).live_count && final(self).gens@ == old(self).gens@,
            freed ==> {
                let idx = (h & TEXT_HANDLE_INDEX_MASK) as int;
                final(self).gens@[idx] != old(self).gens@[idx]
                    && final(self).gens@[idx] >= 1u16
            },
    ))]
    pub fn free(&mut self, h: u32) -> bool {
        if !self.valid(h) {
            return false;
        }
        let idx = (h & TEXT_HANDLE_INDEX_MASK) as usize;
        #[cfg(verus_keep_ghost)]
        proof! {
            lemma_count_live_bool_has_true(old(self).live@, 1, self.high as int, idx as int);
        }
        self.live[idx] = false;
        #[cfg(verus_keep_ghost)]
        proof! {
            lemma_count_live_bool_update(old(self).live@, 1, self.high as int, idx as int, false);
        }
        self.gens[idx] = text_next_gen(self.gens[idx]);
        self.in_free[idx] = true;
        self.free_list.push(idx);
        self.live_count -= 1;
        true
    }
}

/// Normalize `maxLines` (`TextObjects.Reset`: `< 0` means `1 << 20`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r >= 0,
        max_lines < 0 ==> r == TEXT_DEFAULT_MAX_LINES,
        max_lines >= 0 ==> r == max_lines,
))]
pub const fn text_max_lines_norm(max_lines: i32) -> i32 {
    if max_lines < 0 {
        TEXT_DEFAULT_MAX_LINES
    } else {
        max_lines
    }
}

/// Overflow-checked quad vertex count (`glyph_count * 6`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.ok == 0 || r.ok == 1,
        r.ok == 1 ==> r.verts == glyph_count * TEXT_VERTS_PER_QUAD,
        r.ok == 0 ==> r.verts == 0,
))]
pub const fn text_quad_vert_count(glyph_count: usize) -> TextQuadBounds {
    if glyph_count > usize::MAX / TEXT_VERTS_PER_QUAD {
        TextQuadBounds {
            verts: 0,
            ok: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
            _pad3: 0,
            _pad4: 0,
            _pad5: 0,
            _pad6: 0,
        }
    } else {
        TextQuadBounds {
            verts: glyph_count * TEXT_VERTS_PER_QUAD,
            ok: 1,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
            _pad3: 0,
            _pad4: 0,
            _pad5: 0,
            _pad6: 0,
        }
    }
}

/// Overflow-safe colour-table float length `(index + 1) * 4` (`TextObjects.SetIndexedColour`),
/// returning `0` if `index < 0` or `index > TEXT_MAX_COLOR_INDEX`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(len =>
    ensures
        len >= 0,
        (index < 0 || index > TEXT_MAX_COLOR_INDEX) ==> len == 0,
        (0 <= index && index <= TEXT_MAX_COLOR_INDEX) ==> len == (index + 1) * 4,
))]
pub const fn text_indexed_color_len(index: i32) -> i32 {
    if index < 0 || index > TEXT_MAX_COLOR_INDEX {
        0
    } else {
        (index + 1) * 4
    }
}

/// Overflow-free power-of-two capacity (`>= 4`) for `TextSlots.ItemArray`.
/// Fixes C# infinite loop (`while (cap < n) cap <<= 1`) when `n > (1 << 30)`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(cap =>
    ensures
        cap >= 4,
        n > 0 ==> cap >= n,
        n <= SAFE_MAX_POW2_I32 ==> cap <= SAFE_MAX_POW2_I32,
))]
pub fn text_item_array_cap(n: i32) -> i32 {
    if n <= 4 {
        return 4;
    }
    if n > SAFE_MAX_POW2_I32 {
        return n;
    }
    let mut cap: i32 = 4;
    while cap < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                4 <= cap,
                cap <= SAFE_MAX_POW2_I32,
                n <= SAFE_MAX_POW2_I32,
            ]);
            verus_builtin::decreases(SAFE_MAX_POW2_I32 - cap);
        });
        if cap > SAFE_MAX_POW2_I32 / 2 {
            cap = SAFE_MAX_POW2_I32;
        } else {
            cap *= 2;
        }
    }
    cap
}

/// Atomically validate a 1-based sentinel permutation (`TextSlots.ApplyItemOrder`) BEFORE mutating
/// `d.Lines`, fixing the C# partial-corruption bug on duplicate sentinels.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        sentinels.len() <= isize::MAX as usize,
        seen_scratch.len() >= sentinels.len(),
    ensures
        r.valid == 0 || r.valid == 1,
        r.moved == 0 || r.moved == 1,
        r.valid == 0 ==> r.moved == 0,
        r.valid == 1 ==> (
            (forall|k: int| 0 <= k < sentinels.len() ==>
                1 <= sentinels@[k] as int && sentinels@[k] as int <= sentinels.len() as int)
            && (forall|a: int, b: int| 0 <= a < b < sentinels.len() ==>
                sentinels@[a] != sentinels@[b])
            && (r.moved == 0u8 <==> (forall|k: int| 0 <= k < sentinels.len() ==> sentinels@[k] as int == k + 1))
        ),
))]
pub fn text_validate_permutation(sentinels: &[isize], seen_scratch: &mut [u8]) -> TextPermVerdict {
    let n = sentinels.len();
    let mut z: usize = 0;
    while z < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                z <= n,
                n == sentinels.len(),
                seen_scratch.len() >= n,
                forall|k: int| 0 <= k < z as int ==> seen_scratch@[k] == 0u8,
            ]);
            verus_builtin::decreases(n - z);
        });
        seen_scratch[z] = 0;
        z += 1;
    }
    let mut moved: u8 = 0;
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n == sentinels.len(),
                seen_scratch.len() >= n,
                moved == 0u8 || moved == 1u8,
                forall|k: int| 0 <= k < i as int ==>
                    1 <= sentinels@[k] as int && sentinels@[k] as int <= n as int,
                forall|k: int| 0 <= k < i as int ==>
                    seen_scratch@[(sentinels@[k] as int) - 1] != 0u8,
                forall|a: int, b: int| 0 <= a < b < i as int ==>
                    sentinels@[a] != sentinels@[b],
                moved == 0u8 <==> (forall|k: int| 0 <= k < i as int ==> sentinels@[k] as int == k + 1),
            ]);
            verus_builtin::decreases(n - i);
        });
        let s = sentinels[i];
        if s < 1 || (s as usize) > n {
            return TextPermVerdict {
                valid: 0,
                moved: 0,
                _pad0: 0,
                _pad1: 0,
            };
        }
        let idx = (s as usize) - 1;
        if seen_scratch[idx] != 0 {
            return TextPermVerdict {
                valid: 0,
                moved: 0,
                _pad0: 0,
                _pad1: 0,
            };
        }
        #[cfg(verus_keep_ghost)]
        proof! {
            assert forall|a: int| 0 <= a < i as int implies sentinels@[a] != s by {
                if sentinels@[a] == s {
                    assert(seen_scratch@[idx as int] != 0u8);
                }
            };
        }
        seen_scratch[idx] = 1;
        if idx != i {
            moved = 1;
        }
        i += 1;
    }
    TextPermVerdict {
        valid: 1,
        moved,
        _pad0: 0,
        _pad1: 0,
    }
}

/// Bounds check for line indices (`TextObjects.WrapLines` / `UnWrapLines`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        ok == (0 <= at && at < count),
))]
pub const fn text_index_in_bounds(at: i32, count: i32) -> bool {
    at >= 0 && at < count
}

/// Plan `TopLine` / `VisibleLines` after `DeleteLine(at)` (`TextObjects.DeleteLine`).
/// Fixes C# negative `VisibleLines` when `top > new_line_count` and signed `VisibleLines + top` overflow.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(p =>
    requires
        new_line_count >= 0,
    ensures
        0 <= p.top_line && p.top_line <= new_line_count,
        0 <= p.visible_lines,
        (p.top_line as int) + (p.visible_lines as int) <= new_line_count as int,
))]
pub const fn text_delete_line_scroll_fixup(
    at: i32,
    new_line_count: i32,
    cur_top: i32,
    cur_visible: i32,
) -> TextScrollPlan {
    let mut top: i64 = cur_top as i64;
    if at >= 0 && (at as i64) < top {
        top -= 1;
    }
    if top < 0 {
        top = 0;
    }
    let n64 = new_line_count as i64;
    if top > n64 {
        top = n64;
    }
    let avail = n64 - top;
    let vis64 = if cur_visible < 0 {
        0
    } else if (cur_visible as i64) > avail {
        avail
    } else {
        cur_visible as i64
    };
    TextScrollPlan {
        top_line: top as i32,
        visible_lines: vis64 as i32,
    }
}

/// Overflow-safe clamped range for `TextSlots.DeleteTextAtCaret` (fixes `len < col + count` wrap).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(p =>
    ensures
        p.delete_whole_line == 0 || p.delete_whole_line == 1,
        0 <= p.start,
        0 <= p.count,
        line_len <= 0 ==> p.start == 0 && p.count == 0,
        line_len > 0 ==> p.start <= line_len && (p.start as int) + (p.count as int) <= line_len as int,
        p.delete_whole_line == 1 ==> p.start == 0 && p.count == (if line_len > 0 { line_len } else { 0 }),
))]
pub const fn text_delete_at_caret_clamp(line_len: i32, col: i32, count: i32) -> TextDeletePlan {
    let len = if line_len > 0 { line_len } else { 0 };
    let start = if col < 0 {
        0
    } else if col > len {
        len
    } else {
        col
    };
    let rem = len - start;
    let clamped_count = if count <= 0 {
        0
    } else if count > rem {
        rem
    } else {
        count
    };
    let whole = start == 0 && clamped_count == len;
    TextDeletePlan {
        start,
        count: clamped_count,
        delete_whole_line: if whole { 1 } else { 0 },
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
    }
}

/// Iterative caret column walk across wrapped/newline lines (`TextSlots.SetCaretColumnPos`).
/// Replaces unbounded recursion and fixes negative `start_line` crash.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        line_lens.len() == ends_newline.len(),
        line_lens.len() <= i32::MAX as usize,
    ensures
        r.valid == 0 || r.valid == 1,
        r.valid == 1 ==> 0 <= r.line && (r.line as usize) <= line_lens.len() && r.col >= 0,
))]
pub fn text_caret_column_walk(
    line_lens: &[i32],
    ends_newline: &[u8],
    start_line: i32,
    column: i32,
    max_lines: i32,
) -> TextCaretWalkResult {
    let n = line_lens.len();
    if start_line < 0 {
        return TextCaretWalkResult {
            line: 0,
            col: 0,
            valid: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
        };
    }
    if (start_line as usize) >= n {
        let clamped_line = if start_line < (n as i32) {
            start_line
        } else {
            n as i32
        };
        return TextCaretWalkResult {
            line: clamped_line,
            col: 0,
            valid: 1,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
        };
    }
    let mut line: usize = start_line as usize;
    let mut col: i64 = column as i64;
    // Walk backward if col < 0 (bounded by `line` steps).
    while col < 0 {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                line < n,
                n == line_lens.len(),
                n == ends_newline.len(),
                n <= i32::MAX as usize,
                col >= i32::MIN as i64,
            ]);
            verus_builtin::decreases(line);
        });
        if line == 0 {
            return TextCaretWalkResult {
                line: 0,
                col: 0,
                valid: 0,
                _pad0: 0,
                _pad1: 0,
                _pad2: 0,
            };
        }
        line -= 1;
        let prev_len = if line_lens[line] > 0 {
            line_lens[line] as i64
        } else {
            0
        };
        col += prev_len;
    }
    // Walk forward while past end of current line (bounded by `n - line` steps).
    while line < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                line <= n,
                n == line_lens.len(),
                n == ends_newline.len(),
                n <= i32::MAX as usize,
                col >= 0,
            ]);
            verus_builtin::decreases(n - line);
        });
        let len_i32 = if line_lens[line] > 0 {
            line_lens[line]
        } else {
            0
        };
        let len = len_i32 as i64;
        let has_nl = ends_newline[line] != 0;
        let past = col > len || (col == len && col > 0 && has_nl);
        if !past {
            return TextCaretWalkResult {
                line: line as i32,
                col: col as i32,
                valid: 1,
                _pad0: 0,
                _pad1: 0,
                _pad2: 0,
            };
        }
        let next_line = line + 1;
        if next_line == n {
            if has_nl && (n as i32) < max_lines {
                return TextCaretWalkResult {
                    line: n as i32,
                    col: 0,
                    valid: 1,
                    _pad0: 0,
                    _pad1: 0,
                    _pad2: 0,
                };
            } else {
                return TextCaretWalkResult {
                    line: line as i32,
                    col: len_i32,
                    valid: 1,
                    _pad0: 0,
                    _pad1: 0,
                    _pad2: 0,
                };
            }
        }
        col -= len;
        line = next_line;
    }
    TextCaretWalkResult {
        line: n as i32,
        col: 0,
        valid: 1,
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
    }
}

// ===========================================================================
// Verus End-to-End Formal Contract Proofs
// ===========================================================================

#[cfg(verus_keep_ghost)]
verus! {
    /// Proves bijective round-trip of `light_pack_slot_word` / `light_decode_slot_word`
    /// and the `CxLightIsStatic` (bit 128) invariant across all valid slots and sets.
    pub fn prove_light_slot_word_roundtrip(
        slot: i32,
        is_static: bool,
        is_ambient: bool,
        set_index: i32,
    )
        requires
            LIGHT_SLOT_NONE <= slot && slot <= LIGHT_SLOT_MAX,
            LIGHT_SET_MIN <= set_index && set_index <= LIGHT_SET_MAX,
    {
        let w = light_pack_slot_word(slot, is_static, is_ambient, set_index);
        let d = light_decode_slot_word(w);
        let is_st = light_is_static_word(w);
        if is_ambient {
            assert(!is_st);
            assert(d.is_static == 0u8);
            assert(d.is_ambient == 1u8);
            assert(d.slot == LIGHT_SLOT_AMBIENT);
        } else if is_static {
            assert(is_st);
            assert(d.is_static == 1u8);
            assert(d.is_ambient == 0u8);
            assert(d.set_index == set_index);
            assert(d.slot == slot);
        } else {
            assert(!is_st);
            assert(d.is_static == 0u8);
            assert(d.is_ambient == 0u8);
            assert(d.slot == slot);
            assert(d.set_index == -1);
        }
    }

    /// Proves bijective round-trip of `hlod_chunk_key_pack`/`unpack` and `hlod_tag_encode`/`decode`.
    pub fn prove_hlod_tag_roundtrip(cx: i32, cy: i32, mode: u8)
        requires
            HLOD_CHUNK_MIN <= cx && cx <= HLOD_CHUNK_MAX,
            HLOD_CHUNK_MIN <= cy && cy <= HLOD_CHUNK_MAX,
            mode == 1u8 || mode == 2u8,
    {
        let k = hlod_chunk_key_pack(cx, cy);
        let u = hlod_chunk_key_unpack(k);
        assert(u.cx == cx && u.cy == cy);

        let bits = hlod_tag_encode_bits(cx, cy, mode);
        let dec = hlod_tag_decode_bits(bits);
        assert(dec.valid == 1u8);
        assert(dec.mode == mode);
        assert(dec.cx == cx);
        assert(dec.cy == cy);
    }

    /// Proves `TextSlotPool` rejects double-free and prevents ABA handle reuse on recycled slots.
    pub fn prove_text_slot_pool_aba_and_double_free() {
        let mut p = new_text_slot_pool(8);
        let h1 = p.alloc();
        assert(h1 != 0u32);
        let v1 = p.valid(h1);
        assert(v1);
        assert(p.live_count == 1);

        let f1 = p.free(h1);
        assert(f1);
        let v1_after = p.valid(h1);
        assert(!v1_after);
        assert(p.live_count == 0);

        let f2 = p.free(h1);
        assert(!f2);
        assert(p.live_count == 0);

        let h2 = p.alloc();
        assert(h2 != 0u32);
        let v2 = p.valid(h2);
        let v1_aba = p.valid(h1);
        assert(v2);
        assert(!v1_aba);
        assert(h2 != h1);
    }

    /// Proves `DoorFadeTable` area-transition reset wipes every stale object-to-slot mapping.
    pub fn prove_door_fade_area_reset_no_stale_alias() {
        let mut t = new_door_fade_table(16, 64);
        let s1 = t.track(7);
        assert(s1 != usize::MAX);
        let l1 = t.lookup(7);
        assert(l1 == s1);
        t.reset_for_scene(2);
        assert(t.active_count == 0);
        assert(t.scene_epoch == 2);
        let l2 = t.lookup(7);
        assert(l2 == usize::MAX);
    }
}

// ===========================================================================
// 6. NaN/Inf-Safe Float Math (`verifier::external`)
// ===========================================================================

/// Sanitize trigger highlight height (`DbTriggers.OnSetHighlight`): finite `abs(h)`, else `0.0`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn trigger_sanitize_height(height: f32) -> f32 {
    if height.is_finite() {
        abs_f32(height)
    } else {
        0.0
    }
}

/// NaN-safe Moller-Trumbore segment-vs-triangle test (`DbTriggers.Segment`).
/// Fixes C# bug where NaN inputs satisfied all `<`/`>` guards and returned `hit = true` with NaN coords.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[allow(clippy::too_many_arguments)]
pub fn trigger_segment_tri(
    ax: f32,
    ay: f32,
    az: f32,
    bx: f32,
    by: f32,
    bz: f32,
    v0x: f32,
    v0y: f32,
    v0z: f32,
    v1x: f32,
    v1y: f32,
    v1z: f32,
    v2x: f32,
    v2y: f32,
    v2z: f32,
    eps: f32,
) -> TriggerHitF32 {
    let miss = TriggerHitF32::default();
    if !ax.is_finite()
        || !ay.is_finite()
        || !az.is_finite()
        || !bx.is_finite()
        || !by.is_finite()
        || !bz.is_finite()
        || !v0x.is_finite()
        || !v0y.is_finite()
        || !v0z.is_finite()
        || !v1x.is_finite()
        || !v1y.is_finite()
        || !v1z.is_finite()
        || !v2x.is_finite()
        || !v2y.is_finite()
        || !v2z.is_finite()
        || !eps.is_finite()
        || eps < 0.0
    {
        return miss;
    }
    let dx = bx - ax;
    let dy = by - ay;
    let dz = bz - az;
    let e1x = v1x - v0x;
    let e1y = v1y - v0y;
    let e1z = v1z - v0z;
    let e2x = v2x - v0x;
    let e2y = v2y - v0y;
    let e2z = v2z - v0z;

    // p = d x e2
    let px = dy * e2z - dz * e2y;
    let py = dz * e2x - dx * e2z;
    let pz = dx * e2y - dy * e2x;
    let det = e1x * px + e1y * py + e1z * pz;
    if !(det.is_finite() && abs_f32(det) >= 1e-12) {
        return miss;
    }
    let inv = 1.0 / det;
    let sx = ax - v0x;
    let sy = ay - v0y;
    let sz = az - v0z;
    let u = (sx * px + sy * py + sz * pz) * inv;
    if !(u >= -eps && u <= 1.0 + eps) {
        return miss;
    }
    // q = s x e1
    let qx = sy * e1z - sz * e1y;
    let qy = sz * e1x - sx * e1z;
    let qz = sx * e1y - sy * e1x;
    let v = (dx * qx + dy * qy + dz * qz) * inv;
    if !(v >= -eps && u + v <= 1.0 + eps) {
        return miss;
    }
    let t = (e2x * qx + e2y * qy + e2z * qz) * inv;
    if !(t >= 0.0 && t <= 1.0) {
        return miss;
    }
    let hx = ax + dx * t;
    let hy = ay + dy * t;
    let hz = az + dz * t;
    if !hx.is_finite() || !hy.is_finite() || !hz.is_finite() {
        return miss;
    }
    TriggerHitF32 {
        hit: 1,
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
        t,
        hx,
        hy,
        hz,
    }
}

/// NaN-safe segment-vs-triangle-soup test (`DbTriggers.Segment`), returning the closest hit on `[a, b]`.
/// `verts` holds flat `[x0, y0, z0, x1, y1, z1, ...]` (9 floats per triangle).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn trigger_segment_mesh(a: [f32; 3], b: [f32; 3], verts: &[f32], eps: f32) -> TriggerHitF32 {
    let mut best = TriggerHitF32::default();
    let mut best_t = 2.0f32;
    let tri_floats = (verts.len() / 9) * 9;
    let mut i = 0usize;
    while i < tri_floats {
        let h = trigger_segment_tri(
            a[0],
            a[1],
            a[2],
            b[0],
            b[1],
            b[2],
            verts[i],
            verts[i + 1],
            verts[i + 2],
            verts[i + 3],
            verts[i + 4],
            verts[i + 5],
            verts[i + 6],
            verts[i + 7],
            verts[i + 8],
            eps,
        );
        if h.hit != 0 && h.t < best_t {
            best_t = h.t;
            best = h;
        }
        i += 9;
    }
    best
}

/// NaN/Inf-safe `DoorFade.Clamp(alpha, floor)`.
/// Preserves exact `DoorFade.SelfCheck` precedence (cap at `1.0` first, then `floor` wins),
/// while recovering cleanly to `max(floor, 0.0)` when `alpha` is NaN/Inf.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn door_fade_clamp(alpha: f32, floor: f32) -> f32 {
    let f = if floor.is_finite() { floor } else { 0.0 };
    if !alpha.is_finite() {
        return max_f32(f, 0.0);
    }
    let capped = if alpha < 1.0 { alpha } else { 1.0 };
    if capped > f { capped } else { f }
}

/// Advance door fade alpha smoothly toward `1.0` (opaque) or `floor` (faded) over `dt` seconds.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn door_fade_step(alpha: f32, dt: f32, opaque: bool, floor: f32) -> f32 {
    let cur = door_fade_clamp(alpha, floor);
    let safe_dt = if dt.is_finite() && dt > 0.0 {
        if dt > 1.0 { 1.0 } else { dt }
    } else {
        0.0
    };
    let delta = safe_dt / DOOR_FADE_SECONDS;
    let next = if opaque { cur + delta } else { cur - delta };
    door_fade_clamp(next, floor)
}

/// Which face of local AABB `[min, max]` the segment `a -> b` enters (`DoorFade.BoxEnterFace`).
/// Returns `-1` if `a` is inside, `0` on miss/NaN, or `1..=6` (`-x, +x, -y, +y, -z, +z`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[allow(clippy::too_many_arguments)]
pub fn door_box_enter_face(
    ax: f32,
    ay: f32,
    az: f32,
    bx: f32,
    by: f32,
    bz: f32,
    minx: f32,
    miny: f32,
    minz: f32,
    maxx: f32,
    maxy: f32,
    maxz: f32,
) -> i32 {
    if !ax.is_finite()
        || !ay.is_finite()
        || !az.is_finite()
        || !bx.is_finite()
        || !by.is_finite()
        || !bz.is_finite()
        || !minx.is_finite()
        || !miny.is_finite()
        || !minz.is_finite()
        || !maxx.is_finite()
        || !maxy.is_finite()
        || !maxz.is_finite()
    {
        return 0;
    }
    if ax >= minx && ax <= maxx && ay >= miny && ay <= maxy && az >= minz && az <= maxz {
        return -1;
    }
    let cross = |pa: f32, pb: f32, plane: f32, u0: f32, u1: f32, umin: f32, umax: f32, v0: f32, v1: f32, vmin: f32, vmax: f32| -> bool {
        let d = pb - pa;
        if !d.is_finite() || abs_f32(d) < 1e-12 {
            return false;
        }
        let t = (plane - pa) / d;
        if !(t >= 0.0 && t <= 1.0) {
            return false;
        }
        let u = u0 + t * (u1 - u0);
        let v = v0 + t * (v1 - v0);
        u >= umin && u <= umax && v >= vmin && v <= vmax
    };
    if ax < minx && bx >= minx && cross(ax, bx, minx, ay, by, miny, maxy, az, bz, minz, maxz) {
        return 1;
    }
    if ax > maxx && bx <= maxx && cross(ax, bx, maxx, ay, by, miny, maxy, az, bz, minz, maxz) {
        return 2;
    }
    if ay < miny && by >= miny && cross(ay, by, miny, ax, bx, minx, maxx, az, bz, minz, maxz) {
        return 3;
    }
    if ay > maxy && by <= maxy && cross(ay, by, maxy, ax, bx, minx, maxx, az, bz, minz, maxz) {
        return 4;
    }
    if az < minz && bz >= minz && cross(az, bz, minz, ax, bx, minx, maxx, ay, by, miny, maxy) {
        return 5;
    }
    if az > maxz && bz <= maxz && cross(az, bz, maxz, ax, bx, minx, maxx, ay, by, miny, maxy) {
        return 6;
    }
    0
}

/// Whether a door stays opaque for a camera->target sightline (`DoorFade.Opaque`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[allow(clippy::too_many_arguments)]
pub fn door_opaque(
    ax: f32,
    ay: f32,
    az: f32,
    bx: f32,
    by: f32,
    bz: f32,
    minx: f32,
    miny: f32,
    minz: f32,
    maxx: f32,
    maxy: f32,
    maxz: f32,
    nx: f32,
    ny: f32,
    nz: f32,
    has_norm: bool,
) -> bool {
    let face = door_box_enter_face(ax, ay, az, bx, by, bz, minx, miny, minz, maxx, maxy, maxz);
    if face == 0 {
        return true;
    }
    if face < 0 {
        return false;
    }
    if !has_norm || !nx.is_finite() || !ny.is_finite() || !nz.is_finite() {
        return false;
    }
    let dot = match face {
        1 => -nx,
        2 => nx,
        3 => -ny,
        4 => ny,
        5 => -nz,
        6 => nz,
        _ => 0.0,
    };
    dot < -DOOR_OPAQUE_DOT
}

/// Tile centre in world XY (`TileBuild.CellPos`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn tile_cell_pos(gx: i32, gy: i32) -> TilePosF32 {
    TilePosF32 {
        x: (gx as f32) * TILE_SIZE + TILE_HALF,
        y: (gy as f32) * TILE_SIZE + TILE_HALF,
    }
}

/// World XY -> tile grid cell (`TileBuild.Cell`), rejecting NaN/Inf/out-of-i32-range coords.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn tile_cell_from_pos(wx: f32, wy: f32) -> TileGridCoord {
    if !wx.is_finite() || !wy.is_finite() {
        return TileGridCoord {
            gx: 0,
            gy: 0,
            valid: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
        };
    }
    let fx = floor_f32((wx - TILE_HALF) / TILE_SIZE + 0.5);
    let fy = floor_f32((wy - TILE_HALF) / TILE_SIZE + 0.5);
    if !fx.is_finite()
        || !fy.is_finite()
        || fx < (i32::MIN as f32)
        || fx > 2_147_483_520.0f32
        || fy < (i32::MIN as f32)
        || fy > 2_147_483_520.0f32
    {
        return TileGridCoord {
            gx: 0,
            gy: 0,
            valid: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
        };
    }
    TileGridCoord {
        gx: fx as i32,
        gy: fy as i32,
        valid: 1,
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
    }
}

/// NaN-safe tile perimeter test (`TileBuild.Stitch.OnTilePerimeter`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn stitch_on_perimeter(lx: f32, ly: f32, eps: f32) -> bool {
    if !lx.is_finite() || !ly.is_finite() || !eps.is_finite() || eps < 0.0 {
        return false;
    }
    let ax = abs_f32(lx);
    let ay = abs_f32(ly);
    if ax > TILE_HALF + eps || ay > TILE_HALF + eps {
        return false;
    }
    abs_f32(ax - TILE_HALF) <= eps || abs_f32(ay - TILE_HALF) <= eps
}

/// NaN/overflow-safe 3D quantized cell key (`TileBuild.Stitch.CellKey3D`, matching `CellKey3DOffset`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn stitch_cell_key_3d(x: f32, y: f32, z: f32, cell_size: f32) -> i64 {
    let quant = |v: f32| -> i32 {
        if !v.is_finite() || !cell_size.is_finite() || cell_size <= 0.0 {
            return 1 << 20;
        }
        let s = floor_f32(v / cell_size);
        if !s.is_finite() {
            return 1 << 20;
        }
        let biased = s + 1_048_576.0f32;
        if biased < 0.0 {
            0
        } else if biased > 2_097_151.0 {
            2_097_151
        } else {
            biased as i32
        }
    };
    stitch_cell_key_3d_i64(quant(x), quant(y), quant(z))
}

/// FNV-1a 64-bit step (`DbLights.Mix`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub const fn light_fnv1a_mix(h: u64, v: u64) -> u64 {
    (h ^ v).wrapping_mul(LIGHT_FNV1A_PRIME)
}

/// NaN-safe light admission classifier (`DbLights.Admit`).
/// Fixes C# NaN bypass where `NaN <= 0` and `NaN >= DirectionalRange` both evaluated false.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn light_classify_admit(
    enabled: bool,
    range: f32,
    inten: f32,
    r: f32,
    g: f32,
    b: f32,
    dir_range: f32,
) -> u8 {
    if !enabled
        || !range.is_finite()
        || !inten.is_finite()
        || !r.is_finite()
        || !g.is_finite()
        || !b.is_finite()
        || !dir_range.is_finite()
    {
        return LIGHT_ADMIT_REJECT;
    }
    if range >= dir_range {
        return LIGHT_ADMIT_DIR;
    }
    if range <= 0.0 || inten <= 0.0 || (r == 0.0 && g == 0.0 && b == 0.0) {
        return LIGHT_ADMIT_REJECT;
    }
    LIGHT_ADMIT_LOCAL
}

/// NaN-safe negative-light predicate (`DbLights.Subtracts`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn light_subtracts(r: f32, g: f32, b: f32) -> bool {
    (r.is_finite() && r < 0.0) || (g.is_finite() && g < 0.0) || (b.is_finite() && b < 0.0)
}

/// NaN-safe non-negative channel clamp (`DbLights.AreaTerm`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn light_area_term_clamp(v: f32) -> f32 {
    if v.is_finite() && v > 0.0 { v } else { 0.0 }
}

/// `#![no_std]` high-precision `ln(x)` for positive finite `f64` via range reduction + atanh series.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn ln_f64(x: f64) -> f64 {
    if !x.is_finite() || x <= 0.0 {
        return 0.0;
    }
    let bits = x.to_bits();
    let exp = ((bits >> 52) & 0x7FF) as i32 - 1023;
    let mant_bits = (bits & 0x000F_FFFF_FFFF_FFFFu64) | (1023u64 << 52);
    let mut m = f64::from_bits(mant_bits);
    let mut k = exp as f64;
    if m > 1.414_213_562_373_095_1 {
        m *= 0.5;
        k += 1.0;
    }
    let y = (m - 1.0) / (m + 1.0);
    let y2 = y * y;
    let mut term = y;
    let mut sum = y;
    let mut d = 3.0;
    while d <= 15.0 {
        term *= y2;
        sum += term / d;
        d += 2.0;
    }
    2.0 * sum + k * core::f64::consts::LN_2
}

/// `#![no_std]` high-precision `exp(x)` for finite `f64` via `2^k * exp(r)` range reduction.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn exp_f64(x: f64) -> f64 {
    if !x.is_finite() {
        return 0.0;
    }
    if x < -700.0 {
        return 0.0;
    }
    if x > 700.0 {
        return f64::MAX;
    }
    let inv_ln2 = core::f64::consts::LOG2_E;
    let kf = x * inv_ln2;
    let k = if kf >= 0.0 {
        (kf + 0.5) as i32
    } else {
        (kf - 0.5) as i32
    };
    let r = x - (k as f64) * core::f64::consts::LN_2;
    let mut sum = 1.0;
    let mut term = 1.0;
    let mut i = 1.0;
    while i <= 12.0 {
        term *= r / i;
        sum += term;
        i += 1.0;
    }
    let scale_exp = (k + 1023).clamp(1, 2046) as u64;
    sum * f64::from_bits(scale_exp << 52)
}

/// `#![no_std]` positive-base `pow_f32(base, exp)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn pow_pos_f32(base: f32, exp: f32) -> f32 {
    if !base.is_finite() || !exp.is_finite() || base <= 0.0 {
        return 0.0;
    }
    if base == 1.0 || exp == 0.0 {
        return 1.0;
    }
    exp_f64((exp as f64) * ln_f64(base as f64)) as f32
}

/// Engine `GetLightAdjustedRadius` / `GetLightAdjustedColor` (`DbLights.Adjust`) with NaN/Inf guards.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn light_adjust(
    range: f32,
    inten: f32,
    radius_mult: f32,
    overbright_scale: f32,
    r: f32,
    g: f32,
    b: f32,
) -> LightAdjustedF32 {
    if !range.is_finite()
        || !inten.is_finite()
        || !radius_mult.is_finite()
        || !overbright_scale.is_finite()
        || !r.is_finite()
        || !g.is_finite()
        || !b.is_finite()
    {
        return LightAdjustedF32::default();
    }
    let maxc = max_f32(r, max_f32(g, b));
    let mut adj_r = range * inten * radius_mult;
    let mut out_r = r;
    let mut out_g = g;
    let mut out_b = b;
    if maxc > 1.0 {
        adj_r *= maxc;
        let boost = max_f32(1.0 + (maxc - 1.0) * overbright_scale, 0.0);
        let k = if boost <= 0.0 {
            0.0
        } else if boost == 1.0 {
            1.0 / maxc
        } else {
            pow_pos_f32(boost, 1.0 / LIGHT_SRGB_GAMMA) / maxc
        };
        out_r *= k;
        out_g *= k;
        out_b *= k;
    }
    if !adj_r.is_finite() || !out_r.is_finite() || !out_g.is_finite() || !out_b.is_finite() {
        return LightAdjustedF32::default();
    }
    LightAdjustedF32 {
        adj_radius: adj_r,
        r: out_r,
        g: out_g,
        b: out_b,
    }
}

/// Sanitize `TextObjects.SetGuiToPixel` input (fixes C# accepting `+Infinity`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn text_gui_to_pixel_valid(v: f32) -> bool {
    v.is_finite() && v > 0.0
}

/// `TextObjects.AlignToPixel`: `floor(v / gui_to_pixel + 0.5) * gui_to_pixel` with NaN/Inf safety.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn text_align_to_pixel(v: f32, gui_to_pixel: f32) -> f32 {
    if !v.is_finite() || !gui_to_pixel.is_finite() || gui_to_pixel <= 0.0 {
        return 0.0;
    }
    let out = floor_f32(v / gui_to_pixel + 0.5) * gui_to_pixel;
    if out.is_finite() { out } else { 0.0 }
}

/// `TextObjects.CaretAlpha`: `0.25 * cos(2*pi*(ms % 1000)/1000) + 0.75` in `[0.5, 1.0]`.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn text_caret_alpha(milliseconds: u32) -> f32 {
    let phase_ms = (milliseconds % 1000) as f32;
    let rad = core::f32::consts::TAU * (phase_ms / 1000.0);
    let a = cos_f32(rad) * 0.25 + 0.75;
    if !a.is_finite() {
        0.75
    } else if a < 0.5 {
        0.5
    } else if a > 1.0 {
        1.0
    } else {
        a
    }
}

// ===========================================================================
// Unit Tests
// ===========================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trigger_registry_and_segment_nan_safety() {
        assert_eq!(trigger_tri_vert_count(-9), 0);
        assert_eq!(trigger_tri_vert_count(i32::MIN), 0);
        assert_eq!(trigger_tri_vert_count(0), 0);
        assert_eq!(trigger_tri_vert_count(5), 3);
        assert_eq!(trigger_tri_vert_count(9), 9);

        assert!(trigger_surface_admits(TRIGGER_SURFACE_BIT));
        assert!(!trigger_surface_admits(0));
        assert!(!trigger_surface_admits(TRIGGER_SURFACE_BIT - 1));

        let mut syn = 0i64;
        assert_eq!(trigger_next_synthetic_id(&mut syn), -1);
        assert_eq!(trigger_next_synthetic_id(&mut syn), -2);

        let mut reg = TriggerRegistry::new(2);
        assert!(!reg.upsert(0, 6, false));
        assert!(reg.upsert(0x100, -5, false));
        assert_eq!(reg.tri_verts[0], 0);
        assert!(reg.upsert(0x200, 7, true));
        assert_eq!(reg.tri_verts[1], 6);
        assert!(!reg.upsert(0x300, 3, false)); // at capacity
        assert!(reg.set_highlight(0x100, true));
        assert!(reg.remove(0x100));
        assert!(!reg.remove(0x100));
        assert_eq!(reg.ptrs.len(), 1);
        assert_eq!(reg.ptrs[0], 0x200);
        reg.clear();
        assert!(reg.ptrs.is_empty());

        // Sanitize NaN/Inf height.
        assert_eq!(trigger_sanitize_height(f32::NAN), 0.0);
        assert_eq!(trigger_sanitize_height(f32::INFINITY), 0.0);
        assert_eq!(trigger_sanitize_height(-3.5), 3.5);

        // Segment hit vs unit triangle in z=0 plane.
        let tri = [0.0f32, 0.0, 0.0, 2.0, 0.0, 0.0, 0.0, 2.0, 0.0];
        let h = trigger_segment_mesh([0.5, 0.5, 1.0], [0.5, 0.5, -1.0], &tri, 1e-4);
        assert_eq!(h.hit, 1);
        assert!((h.t - 0.5).abs() < 1e-5);
        assert!(h.hz.abs() < 1e-5);

        // Degenerate triangle & NaN endpoint must NEVER hit (fixes C# bug).
        let degen = [0.0f32, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
        assert_eq!(
            trigger_segment_mesh([0.0, 0.0, 1.0], [0.0, 0.0, -1.0], &degen, 1e-4).hit,
            0
        );
        assert_eq!(
            trigger_segment_mesh([f32::NAN, 0.5, 1.0], [0.5, 0.5, -1.0], &tri, 1e-4).hit,
            0
        );
    }

    #[test]
    fn edit_select_bounds_and_word_navigation() {
        assert_eq!(edit_backspace_key(true), 0x08);
        assert_eq!(edit_backspace_key(false), 0x87);

        assert_eq!(edit_clear_collapsed_anchor(5, 5, 10), -1);
        assert_eq!(edit_clear_collapsed_anchor(12, 10, 10), -1);
        assert_eq!(edit_clear_collapsed_anchor(12, 5, 10), 12);
        assert_eq!(edit_clear_collapsed_anchor(3, 5, 10), 3);
        assert_eq!(edit_clear_collapsed_anchor(-1, 5, 10), -1);

        let sel = edit_selection_range(7, 2, 10);
        assert_eq!(sel.has_sel, 1);
        assert_eq!((sel.lo, sel.hi), (2, 7));
        assert_eq!(edit_selection_range(4, 4, 10).has_sel, 0);

        // Overflow-safe total & negative caret_line guard (fixes C# crashes).
        assert_eq!(edit_total_bytes(&[i32::MAX, 10]), i32::MAX);
        assert_eq!(edit_caret_at(&[4, 5], -3, 2), 2);
        assert_eq!(edit_caret_at(&[4, 5], 1, 3), 7);
        assert_eq!(edit_caret_at(&[4, 5], 99, 3), 9);

        // Locate with and without trailing newline.
        assert_eq!(edit_locate(&[4, 5], true, 9), EditLineCol { line: 2, col: 0 });
        assert_eq!(edit_locate(&[4, 5], false, 9), EditLineCol { line: 1, col: 5 });
        assert_eq!(edit_locate(&[4, 5], false, 4), EditLineCol { line: 1, col: 0 });
        assert_eq!(edit_locate(&[], false, 5), EditLineCol { line: 0, col: 0 });

        // Whitespace-delimited word navigation with OOB inputs clamped cleanly.
        let s = b"hello world_2!";
        assert_eq!(edit_word_left(s, 999), 6);
        assert_eq!(edit_word_left(s, 6), 0);
        assert_eq!(edit_word_right(s, -5), 5);
        assert_eq!(edit_word_right(s, 5), 14);
        assert_eq!(edit_word_at(s, 7), EditWordSpan { start: 6, end: 14 });
        assert_eq!(edit_word_at(b"", 0), EditWordSpan { start: 0, end: 0 });

        // Buffer doubling without overflow.
        assert_eq!(edit_next_buf_cap(SAFE_MAX_POW2_I32, SAFE_MAX_POW2_I32 + 5), i32::MAX);
    }

    #[test]
    fn door_fade_table_area_reset_and_nan_clamp() {
        let mut t = DoorFadeTable::new(4, 32);
        let s0 = t.track(10);
        let s1 = t.track(20);
        assert_eq!((s0, s1), (0, 1));
        assert_eq!(t.lookup(10), 0);
        assert!(t.untrack(10));
        assert_eq!(t.lookup(10), usize::MAX);
        // 20 swapped down into slot 0 cleanly.
        assert_eq!(t.lookup(20), 0);

        // Area transition wipes all stale slots.
        t.reset_for_scene(42);
        assert_eq!(t.active_count, 0);
        assert_eq!(t.scene_epoch, 42);
        assert_eq!(t.lookup(20), usize::MAX);

        // DoorFade.SelfCheck Clamp precedence + NaN recovery.
        assert_eq!(door_fade_clamp(0.5, 1.5), 1.5);
        assert_eq!(door_fade_clamp(1.2, 0.25), 1.0);
        assert_eq!(door_fade_clamp(0.1, 0.25), 0.25);
        assert_eq!(door_fade_clamp(f32::NAN, 0.25), 0.25);
        assert_eq!(door_fade_clamp(f32::INFINITY, 0.25), 0.25);

        // BoxEnterFace contract.
        assert_eq!(
            door_box_enter_face(0.0, 0.0, 0.0, 2.0, 0.0, 0.0, -1.0, -1.0, -1.0, 1.0, 1.0, 1.0),
            -1
        );
        assert_eq!(
            door_box_enter_face(-2.0, 0.0, 0.0, 0.0, 0.0, 0.0, -1.0, -1.0, -1.0, 1.0, 1.0, 1.0),
            1
        );
        assert_eq!(
            door_box_enter_face(f32::NAN, 0.0, 0.0, 0.0, 0.0, 0.0, -1.0, -1.0, -1.0, 1.0, 1.0, 1.0),
            0
        );
    }

    #[test]
    fn tile_stitch_and_hlod_overflow_guards() {
        assert_eq!(tile_orient_norm(-1), 3);
        assert_eq!(tile_orient_cos_sin(1), TileOrientCosSin { cos: 0, sin: 1 });
        assert_eq!(tile_ring_for_area(16, 16, true, 5), 5);
        assert_eq!(tile_ring_for_area(16, 16, true, 15), 5);
        assert_eq!(tile_ring_for_area(20, 8, true, 5), 3);
        assert_eq!(tile_ring_for_area(20, 20, true, 2), 2);
        assert_eq!(tile_ring_for_area(20, 20, false, 7), 0);

        // Fixes C# i32::MIN signed negation overflow!
        assert!(tile_past_ring(i32::MIN, 0, 8, 8, 5));
        assert!(tile_past_ring(i32::MAX, 0, 0, 0, 5));
        assert!(!tile_past_ring(-5, 0, 8, 8, 5));
        assert!(tile_past_ring(-6, 0, 8, 8, 5));
        assert!(!tile_past_ring(12, 0, 8, 8, 5));
        assert!(tile_past_ring(13, 0, 8, 8, 5));

        assert_eq!(tile_cell_from_pos(f32::NAN, 5.0).valid, 0);
        let c = tile_cell_from_pos(-0.1, 10.1);
        assert_eq!((c.valid, c.gx, c.gy), (1, -1, 1));

        // Stitch bounds & overflow checks.
        assert_eq!(stitch_neighbor_coord(i32::MAX, 0, 1, 0).valid, 0);
        assert!(!stitch_validate_tri_indices(0, 1, 5, 5));
        assert!(stitch_validate_tri_indices(0, 1, 4, 5));
        assert!(!stitch_validate_index_buffer(&[0, 1, 2, 3], 4));
        assert!(stitch_validate_index_buffer(&[0, 1, 2], 4));

        // HLOD tag round-trip & NextCap overflow fix (no infinite loop!).
        let bits = hlod_tag_encode_bits(-12, 34, 2);
        let dec = hlod_tag_decode_bits(bits);
        assert_eq!((dec.valid, dec.mode, dec.cx, dec.cy), (1, 2, -12, 34));
        assert_eq!(hlod_tag_decode_bits(0).valid, 0);

        assert_eq!(hlod_next_cap(-4, 10), 16);
        assert_eq!(hlod_next_cap(16, SAFE_MAX_POW2_I32 + 17), SAFE_MAX_POW2_I32 + 17);
        assert!(!hlod_bucket_can_add(65_000, 1, 100, 1));
        assert!(!hlod_bucket_can_add(10, 10, i32::MAX / 3, 1));

        let mut st = HlodSettleState {
            last_static_gen: 1,
            stable_frames: 0,
            built_for_gen: -1,
        };
        for _ in 0..19 {
            assert_eq!(hlod_settle_step(&mut st, 1, true).should_build, 0);
        }
        assert_eq!(hlod_settle_step(&mut st, 1, true).should_build, 1);
        assert_eq!(hlod_settle_step(&mut st, 1, true).should_build, 0);
        assert_eq!(hlod_settle_step(&mut st, 1, false).should_clear, 1);
    }

    #[test]
    fn db_lights_static_bit128_and_nan_rejection() {
        // CxLightIsStatic / bit 128 round-trip for dynamic, ambient, and static sets.
        let dyn_w = light_pack_slot_word(5, false, false, -1);
        assert!(!light_is_static_word(dyn_w));
        let d0 = light_decode_slot_word(dyn_w);
        assert_eq!((d0.is_static, d0.is_ambient, d0.slot, d0.set_index), (0, 0, 5, -1));

        let amb_w = light_pack_slot_word(-1, true, true, 3);
        assert!(!light_is_static_word(amb_w));
        let d1 = light_decode_slot_word(amb_w);
        assert_eq!((d1.is_static, d1.is_ambient, d1.slot), (0, 1, -2));

        let st_w = light_pack_slot_word(7, true, false, 4);
        assert!(light_is_static_word(st_w));
        let d2 = light_decode_slot_word(st_w);
        assert_eq!((d2.is_static, d2.is_ambient, d2.slot, d2.set_index), (1, 0, 7, 4));

        // NaN light rejection (fixes C# admission bug).
        assert_eq!(light_classify_admit(true, f32::NAN, 1.0, 1.0, 1.0, 1.0, 500.0), LIGHT_ADMIT_REJECT);
        assert_eq!(light_classify_admit(true, 10.0, f32::NAN, 1.0, 1.0, 1.0, 500.0), LIGHT_ADMIT_REJECT);
        assert_eq!(light_classify_admit(true, 600.0, 1.0, 1.0, 1.0, 1.0, 500.0), LIGHT_ADMIT_DIR);
        assert_eq!(light_classify_admit(true, 10.0, 1.0, 1.0, 0.0, 0.0, 500.0), LIGHT_ADMIT_LOCAL);
        assert_eq!(light_area_term_clamp(f32::NAN), 0.0);

        // Overbright Adjust contract.
        let adj = light_adjust(10.0, 1.0, 1.0, 0.0, 2.0, 1.0, 0.5);
        assert!((adj.adj_radius - 20.0).abs() < 1e-5);
        assert!((adj.r - 1.0).abs() < 1e-5);
        assert!((adj.g - 0.5).abs() < 1e-5);
        assert!((adj.b - 0.25).abs() < 1e-5);
    }

    #[test]
    fn text_slot_pool_permutation_and_overflow_guards() {
        let mut pool = TextSlotPool::new(4);
        let h1 = pool.alloc();
        let h2 = pool.alloc();
        let h3 = pool.alloc();
        assert_eq!(pool.alloc(), 0); // slot 0 is null, so 3 usable slots
        assert!(pool.valid(h1));
        assert!(pool.free(h2));
        assert!(!pool.free(h2)); // double-free rejected
        let h2_new = pool.alloc();
        assert_ne!(h2_new, 0);
        assert_ne!(h2_new, h2); // ABA prevented
        assert!(!pool.valid(h2));
        assert!(pool.valid(h2_new));
        assert!(pool.valid(h1) && pool.valid(h3));

        // Atomic permutation validation rejects duplicates before mutating anything.
        let mut scratch = [0u8; 4];
        let dup = text_validate_permutation(&[2, 2, 1], &mut scratch);
        assert_eq!((dup.valid, dup.moved), (0, 0));
        let ok = text_validate_permutation(&[3, 1, 2], &mut scratch);
        assert_eq!((ok.valid, ok.moved), (1, 1));
        let id = text_validate_permutation(&[1, 2, 3], &mut scratch);
        assert_eq!((id.valid, id.moved), (1, 0));

        // Overflow fixes.
        assert_eq!(text_item_array_cap(SAFE_MAX_POW2_I32 + 5), SAFE_MAX_POW2_I32 + 5);
        assert_eq!(text_quad_vert_count(usize::MAX).ok, 0);
        assert_eq!(text_indexed_color_len(i32::MAX), 0);
        assert_eq!(text_indexed_color_len(3), 16);

        let del = text_delete_at_caret_clamp(10, 4, i32::MAX);
        assert_eq!((del.start, del.count, del.delete_whole_line), (4, 6, 0));

        let sc = text_delete_line_scroll_fixup(0, 2, 5, 10);
        assert_eq!((sc.top_line, sc.visible_lines), (2, 0));

        // Iterative caret walk (no stack overflow, handles negative start_line).
        assert_eq!(text_caret_column_walk(&[4, 4], &[1, 0], -1, 0, 10).valid, 0);
        let w = text_caret_column_walk(&[4, 4], &[1, 0], 0, 6, 10);
        assert_eq!((w.valid, w.line, w.col), (1, 1, 2));
        let w_nl = text_caret_column_walk(&[4], &[1], 0, 4, 10);
        assert_eq!((w_nl.valid, w_nl.line, w_nl.col), (1, 1, 0));

        // GuiToPixel rejects +Inf.
        assert!(!text_gui_to_pixel_valid(f32::INFINITY));
        assert!(!text_gui_to_pixel_valid(f32::NAN));
        assert!(text_gui_to_pixel_valid(0.01));
        assert!((text_align_to_pixel(0.016, 0.01) - 0.02).abs() < 1e-5);
        let a = text_caret_alpha(500);
        assert!((a - 0.5).abs() < 1e-4);
    }

    #[test]
    fn text_slot_pool_full_u16_gen_wraparound_never_emits_zero_and_keeps_aba() {
        let mut pool = TextSlotPool::new(2); // slot 0 null, slot 1 usable
        assert!(!pool.valid(0));
        assert!(!pool.free(0));
        assert!(!pool.valid(0x0001_0000)); // slot 0 with non-zero gen
        assert!(!pool.valid(0x0001_0009)); // OOB slot

        let mut prev_h = 0u32;
        for cycle in 1u32..=65_536u32 {
            let h = pool.alloc();
            assert_ne!(h, 0, "cycle {cycle} emitted zero handle");
            let idx = h & TEXT_HANDLE_INDEX_MASK;
            let gen_val = (h >> 16) as u16;
            assert_eq!(idx, 1);
            assert_ne!(gen_val, 0, "cycle {cycle} emitted zero generation");
            if cycle == 65_535 {
                assert_eq!(gen_val, 65_535);
            } else if cycle == 65_536 {
                assert_eq!(gen_val, 1);
            }
            assert!(pool.valid(h));
            if prev_h != 0 && prev_h != h {
                assert!(!pool.valid(prev_h));
            }
            assert_eq!(pool.live_count, 1);
            assert!(pool.free(h));
            assert!(!pool.valid(h));
            assert!(!pool.free(h)); // double-free rejected
            assert_eq!(pool.live_count, 0);
            prev_h = h;
        }
        // Capacity 1 has zero usable slots.
        let mut empty_pool = TextSlotPool::new(1);
        assert_eq!(empty_pool.alloc(), 0);
    }

    #[test]
    fn door_fade_table_and_trigger_registry_swap_remove_torture() {
        // DoorFadeTable: full cap, idempotent track, swap-remove first/middle/last/only, area reset.
        let mut t = DoorFadeTable::new(4, 32);
        let objs = [3usize, 7, 11, 19];
        for (i, &o) in objs.iter().enumerate() {
            assert_eq!(t.track(o), i);
        }
        assert_eq!(t.track(23), usize::MAX); // full
        assert_eq!(t.track(7), 1); // idempotent
        // Untrack middle (7), first (3), last, only — verify bijection after every step.
        for &rm in &[7usize, 3, 19, 11] {
            assert!(t.untrack(rm));
            assert!(!t.untrack(rm));
            assert_eq!(t.lookup(rm), usize::MAX);
            for k in 0..t.active_count {
                let o = t.slots_obj[k];
                assert_eq!(t.lookup(o), k);
            }
        }
        assert_eq!(t.active_count, 0);
        // Re-track, then area-reset wipes all.
        let _ = t.track(5);
        t.reset_for_scene(99);
        assert_eq!(t.active_count, 0);
        assert_eq!(t.lookup(5), usize::MAX);

        // TriggerRegistry: full cap in-place update + swap-remove alignment of tri_verts/highlighted.
        let mut reg = TriggerRegistry::new(3);
        assert!(reg.upsert(0x100, 9, false));
        assert!(reg.upsert(0x200, 15, true));
        assert!(reg.upsert(0x300, 21, false));
        assert!(!reg.upsert(0x400, 6, false)); // full
        assert!(reg.upsert(0x200, 18, false)); // in-place update succeeds even when full
        // Remove middle (0x200) -> 0x300 swaps into slot 1 with tri_verts=21!
        assert!(reg.remove(0x200));
        let idx300 = reg.find(0x300);
        assert!(idx300 < reg.ptrs.len());
        assert_eq!(reg.tri_verts[idx300], 21);
        assert!(!reg.highlighted[idx300]);
        assert!(reg.remove(0x100)); // remove first
        assert!(reg.remove(0x300)); // remove only
        assert_eq!(reg.ptrs.len(), 0);
        assert!(!reg.set_highlight(0x999, true));
    }
}
