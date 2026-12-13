//! Verus-verified pure `#![no_std]` + `alloc` cores for Phase 17 Slice 2 (`alloy_core`):
//! - `ContentStage` / `ContentStage.Split` / `ContentStage.Text`: comment/preprocessor/brace/
//!   identifier-aware GLSL scanner, vertex/fragment/main splitter, directive & conditional branch
//!   settler, local-shadow unshadower, and stage classification (zero regex, linear-time scanning
//!   with Verus progress/bounds proofs).
//! - `VanillaShader`: splice marker scanner, include parser, depth-convention rewriter, stub
//!   validator, whole-stage transformer, and edge-cache invalidation.
//! - `ContentPrograms`: case-insensitive pair hashing, slot capacity/lookup bounds, region locator,
//!   stage state-machine verdicts, twin masks, and stock-pair classification.
//! - `WorldImpulses`: bounded 8-slot wave/wake ring buffer, eviction/coalescing slot selectors,
//!   NaN/Inf-guarded impulse envelopes, std140 UBO packing, and CPU cloth/particle/gust samplers.
//! - `RendererContract` & `RenderPasses`: depth/record/slot/flare/std140 contract checks, canonical
//!   49-pass lifecycle ordering/dependency validation, and `area_world` epoch invariants.

extern crate alloc;

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::area_world::slot_needs_reset;
use crate::camera_solve::sqrt_f32;
use crate::nui_scrollbars::floor_f32;
use crate::pose_math::{abs_f32, atan2_f32, clamp_f32, exp_f32, max_f32, min_f32};
use crate::vk_glsl_core::{BIND_SAMPLED, glsl_mask_comments, glsl_scan_opaques};

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

// ===========================================================================
// Constants (Verus-verified)
// ===========================================================================

/// Maximum resolved character length of a content stage (`ContentStage.MaxStageChars`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const AC_MAX_STAGE_CHARS: usize = 1 << 19;

/// Maximum parameter lanes a world content pair may take (`Db.ContentTable.ContentLanes`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const AC_MAX_LANES: usize = 1024;

/// Maximum parameter lanes a sky pair may take (`ContentStage.SkyMaxLanes`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const AC_SKY_MAX_LANES: usize = 64;

/// Engine 16-character ResRef ceiling (`ContentStage.ResRefChars`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const AC_RESREF_CHARS: usize = 16;

/// Include nesting and count ceilings (`ContentStage.MaxDepth`, `ContentStage.MaxIncludes`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const AC_MAX_INCLUDE_DEPTH: usize = 8;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const AC_MAX_INCLUDES: usize = 64;

/// Content uniform upload kinds (`ContentStage.ParamKind`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PARAM_FLOAT: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PARAM_INT: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PARAM_BOOL: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PARAM_VEC4: u8 = 3;

/// PBR map slot bit flags (`ContentStage.MapSlotBits`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAP_BIT_NORMAL: u32 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAP_BIT_SPEC: u32 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAP_BIT_ROUGH: u32 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAP_BIT_HEIGHT: u32 = 8;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAP_BIT_SELFILLUM: u32 = 16;

/// `DefinedCx` bit flags (`CX_ALLOY`, `CX_SELFILLUM`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CX_DEF_ALLOY: u32 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CX_DEF_SELFILLUM: u32 = 2;

/// `VanillaShader` splice marker kinds.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SPLICE_KIND_NONE: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SPLICE_KIND_BEGIN: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SPLICE_KIND_OVERRIDE: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SPLICE_KIND_MAIN: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SPLICE_KIND_CONTENT: u8 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SPLICE_KIND_CONTENT_VS: u8 = 5;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SPLICE_KIND_SKY: u8 = 6;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SPLICE_KIND_SKY_VS: u8 = 7;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SPLICE_KIND_SKIP: u8 = 8;

/// `ShaderFeature` / `ContentPrograms` constants.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SHADER_FEAT_NONE: i32 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SHADER_FEAT_SKIN: i32 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SHADER_FEAT_CONTENT0: i32 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CONTENT_INITIAL_CAP: usize = 128;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CONTENT_MAX_PAIRS: usize = 1 << 16;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CONTENT_VK_READY: u32 = u32::MAX;

/// `ContentPrograms.Twins` bitmask flags.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TWIN_BIT_DEFERRED: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TWIN_BIT_DEPTH: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TWIN_BIT_CASTER: u8 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TWIN_BIT_CASTER_LAYER: u8 = 8;

/// `WorldImpulses` ring slot capacity and wake kinds.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const IMP_MAX_SLOTS: usize = 8;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WAKE_KIND_WALKER: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WAKE_KIND_PROJECTILE: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const WAKE_KIND_COMBAT: u8 = 2;

/// `WorldImpulses.Frame` decision codes.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const IMP_FRAME_SKIP: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const IMP_FRAME_STEP: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const IMP_FRAME_CLEAR_AND_STEP: u8 = 2;

/// `WorldImpulses.Blast` outcome codes.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const IMP_BLAST_IGNORED: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const IMP_BLAST_COALESCED: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const IMP_BLAST_COALESCED_EXPANDED: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const IMP_BLAST_INSERTED: u8 = 3;

/// `RenderPasses` canonical registry size, revoke kinds, and order verdicts.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PASS_COUNT: usize = 49;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PASS_REVOKE_NONE: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PASS_REVOKE_EXPLICIT: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PASS_REVOKE_AREA_SCOPED: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PASS_REVOKE_NO_REVOKE: u8 = 3;

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PASS_ORDER_OK: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PASS_ORDER_EMPTY: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PASS_ORDER_DUPLICATE: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PASS_ORDER_MISSING_REVOKE: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PASS_ORDER_BAD_DEPENDENCY: u8 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PASS_ORDER_UNKNOWN_ID: u8 = 5;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PASS_ORDER_AREA_EPOCH_ZERO: u8 = 6;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PASS_ORDER_LEN_MISMATCH: u8 = 7;

// Canonical pass indices matching `RenderPasses.Register` order.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PASS_OWNEDTEX: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PASS_ENGINEPOOLS: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PASS_MESHLOD: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PASS_MESHCHART: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PASS_LIGHTMAP: u8 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PASS_WATER: u8 = 5;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PASS_EMITSIM: u8 = 15;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PASS_PARTICLES: u8 = 16;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PASS_RHI: u8 = 34;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PASS_AO: u8 = 35;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PASS_POSTSTACK: u8 = 36;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PASS_DRAW: u8 = 37;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PASS_SCENEDB: u8 = 41;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PASS_MESHARENA: u8 = 42;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PASS_MODELCACHE: u8 = 46;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PASS_DBANIM: u8 = 47;

pub const SHADOW_NAME: &str = "cxOwnFragmentColor";
pub const SHADOWED_NAME: &str = "FragmentColor";
pub const OWN_PREFIX: &str = "CxConOwn_";
pub const SELF_ILLUM_NAME: &str = "cxSelfIllum";
pub const GL_FRAG_Z: &str = "cxGlFragZ";
pub const PRE_FN: &str = "CxContentMain";
pub const POST_FN: &str = "CxContentPost";
pub const MAIN_ENTRY: &str = "CxVanMain";
pub const MAIN_OUT: &str = "CxVanOut";

/// Floating-point physics constants for `WorldImpulses`.
pub const IMP_MIN_WAVE_RADIUS: f32 = 1.25;
pub const IMP_WAVE_SCALE: f32 = 0.9;
pub const IMP_MIN_TARGET_R: f32 = 2.5;
pub const IMP_MAX_TARGET_R: f32 = 16.0;
pub const IMP_COALESCE_XY: f32 = 2.2;
pub const IMP_COALESCE_Z: f32 = 2.5;
pub const IMP_COALESCE_WINDOW: f32 = 0.35;
pub const IMP_OPEN_REACH_PAD: f32 = 3.5;
pub const IMP_CLOTH_WAVE_SPEED: f32 = 16.0;
pub const IMP_CLOTH_WAKE_SPEED: f32 = 8.5;
pub const IMP_PART_WAVE_SPEED: f32 = 9.5;
pub const IMP_PART_WAKE_SPEED: f32 = 4.5;
pub const IMP_HEAVY_HIT_THRESHOLD: f32 = 0.55;

const DROPPED_INCLUDES: &[&str] = &[
    "inc_common",
    "inc_uniforms",
    "inc_target",
    "inc_lighting",
    "inc_material",
    "inc_keyhole",
    "inc_fog",
    "inc_transform",
    "inc_envmap",
    "inc_random",
    "inc_tonemap",
    "inc_debug",
    "inc_displacement",
    "inc_framebuffer",
];

const PURE_ALPHA_CALLS: &[&str] = &[
    "if",
    "float",
    "int",
    "bool",
    "vec2",
    "vec3",
    "vec4",
    "mat3",
    "mat4",
    "texture",
    "texture2D",
    "clamp",
    "min",
    "max",
    "dot",
    "mix",
    "step",
    "smoothstep",
    "abs",
    "pow",
    "sqrt",
    "exp",
    "length",
    "normalize",
    "floor",
    "fract",
    "sin",
    "cos",
];

const STMT_KEYWORDS: &[&str] = &[
    "return", "else", "if", "for", "while", "do", "switch", "case", "discard", "break", "continue",
];

// ===========================================================================
// C-ABI Structs (Verus-verified integer/byte layouts)
// ===========================================================================

/// Parsed `(BUILD_VERSION, BUILD_REVISION)` from client build name (e.g. `"8193.37-17"`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct BuildVersion {
    pub version: i32,
    pub revision: i32,
}

/// Extracted stage facts from flat stage text (`ContentStage.TranslateText`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct StageFacts {
    pub has_main: u8,
    pub pass_builtins: u8,
    pub reads_plt: u8,
    pub reads_lights: u8,
    pub cuts: u8,
    pub no_keyhole: u8,
    pub self_illum: u8,
    pub writes_depth: u8,
    pub env_stage: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
    pub map_slot_bits: u32,
}

/// One `#include "name"` directive span inside a single line.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct IncludeSpan {
    pub found: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
    pub name_start: u32,
    pub name_len: u32,
}

/// One `// $VANILLA*` splice marker span in shader source.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct SpliceMarkerSpan {
    pub kind: u8,
    pub has_end: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub marker_at: u32,
    pub name_at: u32,
    pub eol: u32,
    pub end_at: u32,
    pub resref_start: u32,
    pub resref_len: u32,
    pub partner_start: u32,
    pub partner_len: u32,
}

/// Library region replacement span (`ContentPrograms.WithRegion`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct LibRegionSpan {
    pub found: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
    pub open_start: u32,
    pub close_end: u32,
}

/// Snapshot of a `ContentPrograms.Stage` state for Verus-verified predicate evaluation.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct ContentPairFlags {
    pub exists: u8,
    pub failed: u8,
    pub plain: u8,
    pub vs_stock: u8,
    pub cuts: u8,
    pub sets_alpha: u8,
    pub moves: u8,
    pub writes_depth: u8,
    pub water_wanted: u8,
    pub blend_wanted: u8,
    pub reads_plt: u8,
    pub no_keyhole: u8,
    pub facts_read: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
    pub fwd: u32,
    pub def: u32,
}

/// Verus-verified predicates over `ContentPairFlags`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct ContentPairVerdict {
    pub settled: u8,
    pub is_plain: u8,
    pub own_depth: u8,
    pub may_move: u8,
    pub may_alter_alpha: u8,
    pub is_forward_wanted: u8,
    pub has_deferred: u8,
    pub is_forward_only: u8,
}

/// Verus-verified `ContentPrograms.SelfCheckSettle` slot & flag plan.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct ContentSettlePlan {
    pub no_def: u8,
    pub own_depth: u8,
    pub moves: u8,
    pub _pad: u8,
    pub fwd: u32,
    pub def: u32,
    pub depth: u32,
    pub cast: u32,
    pub cast_layer: u32,
}

/// Outcome of `ac_validate_pass_order`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct PassOrderResult {
    pub code: u8,
    pub bad_pass_id: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub bad_index: u32,
}

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExBuildVersion(BuildVersion);

    #[verifier::external_type_specification]
    pub struct ExStageFacts(StageFacts);

    #[verifier::external_type_specification]
    pub struct ExIncludeSpan(IncludeSpan);

    #[verifier::external_type_specification]
    pub struct ExSpliceMarkerSpan(SpliceMarkerSpan);

    #[verifier::external_type_specification]
    pub struct ExLibRegionSpan(LibRegionSpan);

    #[verifier::external_type_specification]
    pub struct ExContentPairFlags(ContentPairFlags);

    #[verifier::external_type_specification]
    pub struct ExContentPairVerdict(ContentPairVerdict);

    #[verifier::external_type_specification]
    pub struct ExContentSettlePlan(ContentSettlePlan);

    #[verifier::external_type_specification]
    pub struct ExPassOrderResult(PassOrderResult);

    pub open spec fn spec_is_ident_start(b: u8) -> bool {
        (b >= b'A' && b <= b'Z') || (b >= b'a' && b <= b'z') || b == b'_'
    }

    pub open spec fn spec_is_ident_cont(b: u8) -> bool {
        spec_is_ident_start(b) || (b >= b'0' && b <= b'9')
    }

    pub open spec fn spec_is_ascii_ws(b: u8) -> bool {
        b == b' ' || b == b'\t' || b == b'\r' || b == b'\n'
    }

    pub open spec fn spec_pair_settled(f: ContentPairFlags) -> bool {
        f.exists != 0 && (f.failed != 0 || f.plain != 0 || f.fwd != 0)
    }

    pub open spec fn spec_pair_is_plain(f: ContentPairFlags) -> bool {
        f.exists == 0 || f.plain != 0 || f.failed != 0
    }

    pub open spec fn spec_revoke_valid(k: u8) -> bool {
        k == PASS_REVOKE_EXPLICIT || k == PASS_REVOKE_AREA_SCOPED || k == PASS_REVOKE_NO_REVOKE
    }
}

// ===========================================================================
// 1. Verus-Verified GLSL Byte Lexer & ContentStage Primitives
// ===========================================================================

/// True iff `b` may start a GLSL identifier (`[A-Za-z_]`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures r <==> spec_is_ident_start(b),
))]
pub const fn ac_is_ident_start(b: u8) -> bool {
    (b >= b'A' && b <= b'Z') || (b >= b'a' && b <= b'z') || b == b'_'
}

/// True iff `b` may continue a GLSL identifier (`[A-Za-z0-9_]`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures r <==> spec_is_ident_cont(b),
))]
pub const fn ac_is_ident_cont(b: u8) -> bool {
    ac_is_ident_start(b) || (b >= b'0' && b <= b'9')
}

/// True iff `b` is ASCII whitespace (`' '`, `'\t'`, `'\r'`, `'\n'`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures r <==> spec_is_ascii_ws(b),
))]
pub const fn ac_is_ascii_ws(b: u8) -> bool {
    b == b' ' || b == b'\t' || b == b'\r' || b == b'\n'
}

/// True iff `b` is an ASCII decimal digit (`'0'..='9'`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures r <==> (b >= b'0' && b <= b'9'),
))]
pub const fn ac_is_ascii_digit(b: u8) -> bool {
    b >= b'0' && b <= b'9'
}

/// ASCII lowercase fold (`'A'..='Z'` -> `'a'..='z'`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        (b >= b'A' && b <= b'Z') ==> r == b + 32u8,
        !(b >= b'A' && b <= b'Z') ==> r == b,
))]
pub const fn ac_to_ascii_lower(b: u8) -> u8 {
    if b >= b'A' && b <= b'Z' {
        b + 32
    } else {
        b
    }
}

/// True iff `b` is a GLSL vector swizzle letter (`r,g,b,a,x,y,z,w`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures r <==> (
        b == b'r' || b == b'g' || b == b'b' || b == b'a'
        || b == b'x' || b == b'y' || b == b'z' || b == b'w'
    ),
))]
pub const fn ac_is_swizzle_char(b: u8) -> bool {
    b == b'r'
        || b == b'g'
        || b == b'b'
        || b == b'a'
        || b == b'x'
        || b == b'y'
        || b == b'z'
        || b == b'w'
}

/// True iff `b` is an alpha swizzle channel (`a` or `w`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures r <==> (b == b'a' || b == b'w'),
))]
pub const fn ac_is_alpha_swizzle_char(b: u8) -> bool {
    b == b'a' || b == b'w'
}

/// Blank all GLSL `//` and `/* ... */` comments (including unclosed `/*` to EOF) to ASCII spaces
/// while preserving byte length and every `\n` byte position.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
    ensures
        out@.len() == src@.len(),
        forall|k: int| 0 <= k < src@.len() ==> (src@[k] == b'\n' ==> out@[k] == b'\n'),
))]
pub fn ac_blank_comments(src: &[u8]) -> Vec<u8> {
    glsl_mask_comments(src)
}

/// Find the closing `}` matching the opening `{` at `open` in comment-blanked `blank`, or `None`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    requires
        open < blank.len(),
        blank[open as int] == b'{',
    ensures
        res.is_some() ==> (
            open < res.unwrap()
            && res.unwrap() < blank.len()
            && blank[res.unwrap() as int] == b'}'
        ),
))]
pub fn ac_find_matching_brace(blank: &[u8], open: usize) -> Option<usize> {
    let n = blank.len();
    if open >= n || blank[open] != b'{' {
        return None;
    }
    let mut depth: usize = 0;
    let mut i: usize = open;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                open <= i <= n,
                n == blank.len(),
                blank[open as int] == b'{',
                depth <= i - open,
                i == open ==> depth == 0,
                i > open ==> depth >= 1,
            ]);
            verus_builtin::decreases(n - i);
        });
        let b = blank[i];
        if b == b'{' {
            depth += 1;
        } else if b == b'}' {
            if depth > 0 {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
        }
        i += 1;
    }
    None
}

/// True iff comment-blanked `blank` has equal counts of `{` and `}`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        blank.len() == 0 ==> r,
))]
pub fn ac_braces_balanced(blank: &[u8]) -> bool {
    let n = blank.len();
    let mut opens: usize = 0;
    let mut closes: usize = 0;
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n == blank.len(),
                opens <= i,
                closes <= i,
            ]);
            verus_builtin::decreases(n - i);
        });
        let b = blank[i];
        if b == b'{' {
            opens += 1;
        } else if b == b'}' {
            closes += 1;
        }
        i += 1;
    }
    opens == closes
}

/// Net `{` minus `}` delta of a single line (clamped to `[-i32::MAX, i32::MAX]`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        code.len() == 0 ==> r == 0,
        r >= -i32::MAX && r <= i32::MAX,
))]
pub fn ac_brace_delta(code: &[u8]) -> i32 {
    let n = code.len();
    let mut d: i32 = 0;
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n == code.len(),
                n == 0 ==> d == 0,
                d >= -i32::MAX && d <= i32::MAX,
            ]);
            verus_builtin::decreases(n - i);
        });
        let b = code[i];
        if b == b'{' {
            if d < i32::MAX {
                d += 1;
            }
        } else if b == b'}' {
            if d > -i32::MAX {
                d -= 1;
            }
        }
        i += 1;
    }
    d
}

/// Skip leading whitespace and `#...` preprocessor lines within `blank[s..e]`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        s <= e,
        e <= blank.len(),
    ensures
        s <= r <= e,
))]
pub fn ac_skip_ws_and_pp(blank: &[u8], s: usize, e: usize) -> usize {
    let mut cur = s;
    while cur < e {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                s <= cur <= e,
                e <= blank.len(),
            ]);
            verus_builtin::decreases(e - cur);
        });
        #[cfg(verus_keep_ghost)]
        let start_cur = cur;
        while cur < e && ac_is_ascii_ws(blank[cur]) {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    s <= start_cur <= cur <= e,
                    e <= blank.len(),
                ]);
                verus_builtin::decreases(e - cur);
            });
            cur += 1;
        }
        if cur >= e || blank[cur] != b'#' {
            return cur;
        }
        cur += 1;
        while cur < e && blank[cur] != b'\n' {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    s <= start_cur < cur <= e,
                    e <= blank.len(),
                ]);
                verus_builtin::decreases(e - cur);
            });
            cur += 1;
        }
    }
    cur
}

/// Locate the comma or semicolon ending a declarator starting at `name` (outside `()`/`[]`),
/// saturating paren/bracket depth at 0 so malformed inputs never underflow.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        name <= blank.len(),
    ensures
        name <= r <= blank.len(),
))]
pub fn ac_declarator_end(blank: &[u8], name: usize) -> usize {
    let n = blank.len();
    let mut depth: usize = 0;
    let mut i = name;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                name <= i <= n,
                n == blank.len(),
                depth <= i - name,
            ]);
            verus_builtin::decreases(n - i);
        });
        let c = blank[i];
        if c == b'(' || c == b'[' {
            depth += 1;
        } else if c == b')' || c == b']' {
            if depth > 0 {
                depth -= 1;
            }
        } else if depth == 0 && (c == b',' || c == b';') {
            return i;
        }
        i += 1;
    }
    n
}

/// Parse leading `<version>.<revision>` from a client build string (e.g. `"8193.37-17"`),
/// returning `(0, 0)` on malformed or overflowing decimal digits.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.version >= 0,
        r.revision >= 0,
        name.len() == 0 ==> (r.version == 0 && r.revision == 0),
))]
pub fn ac_parse_build_version(name: &[u8]) -> BuildVersion {
    let n = name.len();
    let mut i: usize = 0;
    let mut ver: i32 = 0;
    let mut ver_digits: usize = 0;
    while i < n && ac_is_ascii_digit(name[i]) {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n == name.len(),
                ver >= 0,
                ver_digits <= i,
            ]);
            verus_builtin::decreases(n - i);
        });
        let d = (name[i] - b'0') as i32;
        if ver > (i32::MAX - d) / 10 {
            return BuildVersion {
                version: 0,
                revision: 0,
            };
        }
        ver = ver * 10 + d;
        ver_digits += 1;
        i += 1;
    }
    if ver_digits == 0 || i >= n || name[i] != b'.' {
        return BuildVersion {
            version: 0,
            revision: 0,
        };
    }
    i += 1;
    let mut rev: i32 = 0;
    let mut rev_digits: usize = 0;
    while i < n && ac_is_ascii_digit(name[i]) {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n == name.len(),
                ver >= 0,
                rev >= 0,
                rev_digits <= i,
            ]);
            verus_builtin::decreases(n - i);
        });
        let d = (name[i] - b'0') as i32;
        if rev > (i32::MAX - d) / 10 {
            return BuildVersion {
                version: 0,
                revision: 0,
            };
        }
        rev = rev * 10 + d;
        rev_digits += 1;
        i += 1;
    }
    if rev_digits == 0 {
        return BuildVersion {
            version: 0,
            revision: 0,
        };
    }
    BuildVersion {
        version: ver,
        revision: rev,
    }
}

/// Include recursion/cycle/count guard (`ContentStage.Resolve`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        is_cycle ==> !ok,
        depth >= max_depth ==> !ok,
        count >= max_includes ==> !ok,
        ok <==> (!is_cycle && depth + 1 < max_depth && count < max_includes),
))]
pub const fn ac_include_allowed(
    depth: usize,
    count: usize,
    is_cycle: bool,
    max_depth: usize,
    max_includes: usize,
) -> bool {
    !is_cycle && depth < max_depth && depth + 1 < max_depth && count < max_includes
}

/// True iff `src[pos..end]` begins with `pat`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    requires
        pos <= end,
        end <= src.len(),
    ensures
        ok ==> pos + pat.len() <= end,
        ok ==> forall|k: int| 0 <= k < pat.len() ==> src[pos as int + k] == pat[k],
))]
pub fn ac_starts_with_range(src: &[u8], pos: usize, end: usize, pat: &[u8]) -> bool {
    let pn = pat.len();
    if pn > end - pos {
        return false;
    }
    let mut k: usize = 0;
    while k < pn {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                k <= pn,
                pos + pn <= end,
                end <= src.len(),
                pn == pat.len(),
                forall|j: int| 0 <= j < k as int ==> src[pos as int + j] == pat[j],
            ]);
            verus_builtin::decreases(pn - k);
        });
        if src[pos + k] != pat[k] {
            return false;
        }
        k += 1;
    }
    true
}

/// True iff `src[pos..]` begins with `pat`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    requires
        pos <= src.len(),
    ensures
        ok ==> pos + pat.len() <= src.len(),
        ok ==> forall|k: int| 0 <= k < pat.len() ==> src[pos as int + k] == pat[k],
))]
pub fn ac_starts_with_at(src: &[u8], pos: usize, pat: &[u8]) -> bool {
    ac_starts_with_range(src, pos, src.len(), pat)
}

/// Find first occurrence of `needle` in `haystack[from..]`, or `None`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    requires
        from <= haystack.len(),
    ensures
        needle.len() == 0 ==> res == Some(from),
        res.is_some() ==> (
            from <= res.unwrap()
            && res.unwrap() + needle.len() <= haystack.len()
        ),
))]
pub fn ac_find_subslice(haystack: &[u8], from: usize, needle: &[u8]) -> Option<usize> {
    let hn = haystack.len();
    let nn = needle.len();
    if nn == 0 {
        return Some(from);
    }
    if nn > hn - from {
        return None;
    }
    let last = hn - nn;
    let mut i = from;
    while i <= last {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                from <= i,
                nn >= 1,
                i <= last + 1,
                last == hn - nn,
                hn == haystack.len(),
                nn == needle.len(),
            ]);
            verus_builtin::decreases(last + 1 - i);
        });
        if ac_starts_with_at(haystack, i, needle) {
            return Some(i);
        }
        i += 1;
    }
    None
}

/// True iff `name` occurs in `src` as a whole ASCII identifier (`ShaderContract.HasIdent`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        name.len() == 0 ==> !ok,
        name.len() > src.len() ==> !ok,
))]
pub fn ac_has_ident(src: &[u8], name: &[u8]) -> bool {
    let sn = src.len();
    let nn = name.len();
    if nn == 0 || nn > sn {
        return false;
    }
    let last = sn - nn;
    let mut i: usize = 0;
    while i <= last {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                nn >= 1,
                i <= last + 1,
                last == sn - nn,
                sn == src.len(),
                nn == name.len(),
            ]);
            verus_builtin::decreases(last + 1 - i);
        });
        if ac_starts_with_at(src, i, name) {
            let left_ok = i == 0 || !ac_is_ident_cont(src[i - 1]);
            let right_ok = i + nn == sn || !ac_is_ident_cont(src[i + nn]);
            if left_ok && right_ok {
                return true;
            }
        }
        i += 1;
    }
    false
}

/// Helper: check `#define <macro_name> <digits>` on `buf[start..end]`, returning
/// `Some(parsed_value)` (`i32::MAX` on overflow) or `None`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    requires
        start <= end,
        end <= buf.len(),
    ensures
        res.is_some() ==> res.unwrap() >= 0,
))]
fn parse_define_uint_range(buf: &[u8], start: usize, end: usize, macro_name: &[u8]) -> Option<i32> {
    let mut i: usize = start;
    while i < end && (buf[i] == b' ' || buf[i] == b'\t') {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([start <= i <= end, end <= buf.len()]);
            verus_builtin::decreases(end - i);
        });
        i += 1;
    }
    if i >= end || buf[i] != b'#' {
        return None;
    }
    i += 1;
    while i < end && (buf[i] == b' ' || buf[i] == b'\t') {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([start < i <= end, end <= buf.len()]);
            verus_builtin::decreases(end - i);
        });
        i += 1;
    }
    if !ac_starts_with_range(buf, i, end, b"define") {
        return None;
    }
    i += 6;
    let ws0 = i;
    while i < end && (buf[i] == b' ' || buf[i] == b'\t') {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([ws0 <= i <= end, end <= buf.len()]);
            verus_builtin::decreases(end - i);
        });
        i += 1;
    }
    if i == ws0 || !ac_starts_with_range(buf, i, end, macro_name) {
        return None;
    }
    i += macro_name.len();
    let ws1 = i;
    while i < end && (buf[i] == b' ' || buf[i] == b'\t') {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([ws1 <= i <= end, end <= buf.len()]);
            verus_builtin::decreases(end - i);
        });
        i += 1;
    }
    if i == ws1 || i >= end || !ac_is_ascii_digit(buf[i]) {
        return None;
    }
    let mut val: i32 = 0;
    let mut overflow = false;
    while i < end && ac_is_ascii_digit(buf[i]) {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([ws1 < i <= end, end <= buf.len(), val >= 0]);
            verus_builtin::decreases(end - i);
        });
        let d = (buf[i] - b'0') as i32;
        if !overflow {
            if val > (i32::MAX - d) / 10 {
                overflow = true;
                val = i32::MAX;
            } else {
                val = val * 10 + d;
            }
        }
        i += 1;
    }
    if i < end && ac_is_ident_cont(buf[i]) {
        return None;
    }
    Some(val)
}

/// Helper: check `#define <macro_name>\b` on `buf[start..end]`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    requires
        start <= end,
        end <= buf.len(),
    ensures
        macro_name.len() == 0 ==> !ok,
))]
fn range_defines_macro(buf: &[u8], start: usize, end: usize, macro_name: &[u8]) -> bool {
    if macro_name.len() == 0 {
        return false;
    }
    let mut i: usize = start;
    while i < end && (buf[i] == b' ' || buf[i] == b'\t') {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([start <= i <= end, end <= buf.len()]);
            verus_builtin::decreases(end - i);
        });
        i += 1;
    }
    if i >= end || buf[i] != b'#' {
        return false;
    }
    i += 1;
    while i < end && (buf[i] == b' ' || buf[i] == b'\t') {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([start < i <= end, end <= buf.len()]);
            verus_builtin::decreases(end - i);
        });
        i += 1;
    }
    if !ac_starts_with_range(buf, i, end, b"define") {
        return false;
    }
    i += 6;
    let ws0 = i;
    while i < end && (buf[i] == b' ' || buf[i] == b'\t') {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([ws0 <= i <= end, end <= buf.len()]);
            verus_builtin::decreases(end - i);
        });
        i += 1;
    }
    if i == ws0 || !ac_starts_with_range(buf, i, end, macro_name) {
        return false;
    }
    let m_end = i + macro_name.len();
    m_end == end || !ac_is_ident_cont(buf[m_end])
}

/// Last `#define KEYHOLING <N>` value in comment-stripped `flat`, or `-1` when absent
/// (`i32::MAX` on overflow).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures r >= -1,
))]
pub fn ac_keyholing_value(flat: &[u8]) -> i32 {
    let n = flat.len();
    let mut last: i32 = -1;
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([i <= n, n == flat.len(), last >= -1]);
            verus_builtin::decreases(n - i);
        });
        let start = i;
        while i < n && flat[i] != b'\n' {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([start <= i <= n, n == flat.len()]);
                verus_builtin::decreases(n - i);
            });
            i += 1;
        }
        if let Some(v) = parse_define_uint_range(flat, start, i, b"KEYHOLING") {
            last = v;
        }
        if i < n {
            i += 1;
        }
    }
    last
}

/// 5-bit mask of PBR map slots explicitly enabled via `#define *_MAP 1` (`ContentStage.MapSlotBits`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(bits =>
    ensures bits <= 31u32,
))]
pub fn ac_map_slot_bits(flat: &[u8]) -> u32 {
    let n = flat.len();
    let mut norm_on = false;
    let mut spec_on = false;
    let mut rough_on = false;
    let mut height_on = false;
    let mut illum_on = false;
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([i <= n, n == flat.len()]);
            verus_builtin::decreases(n - i);
        });
        let start = i;
        while i < n && flat[i] != b'\n' {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([start <= i <= n, n == flat.len()]);
                verus_builtin::decreases(n - i);
            });
            i += 1;
        }
        if let Some(v) = parse_define_uint_range(flat, start, i, b"NORMAL_MAP") {
            norm_on = v == 1;
        }
        if let Some(v) = parse_define_uint_range(flat, start, i, b"SPECULAR_MAP") {
            spec_on = v == 1;
        }
        if let Some(v) = parse_define_uint_range(flat, start, i, b"ROUGHNESS_MAP") {
            rough_on = v == 1;
        }
        if let Some(v) = parse_define_uint_range(flat, start, i, b"HEIGHT_MAP") {
            height_on = v == 1;
        }
        if let Some(v) = parse_define_uint_range(flat, start, i, b"SELF_ILLUMINATION_MAP") {
            illum_on = v == 1;
        }
        if i < n {
            i += 1;
        }
    }
    let mut bits: u32 = 0;
    if norm_on {
        bits += MAP_BIT_NORMAL;
    }
    if spec_on {
        bits += MAP_BIT_SPEC;
    }
    if rough_on {
        bits += MAP_BIT_ROUGH;
    }
    if height_on {
        bits += MAP_BIT_HEIGHT;
    }
    if illum_on {
        bits += MAP_BIT_SELFILLUM;
    }
    bits
}

/// Bitmask of `CX_ALLOY` (bit 0) and `CX_SELFILLUM` (bit 1) `#define`d in `defs`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(mask =>
    ensures mask <= 3u32,
))]
pub fn ac_defined_cx_mask(defs: &[u8]) -> u32 {
    let n = defs.len();
    let mut has_alloy = false;
    let mut has_selfillum = false;
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([i <= n, n == defs.len()]);
            verus_builtin::decreases(n - i);
        });
        let start = i;
        while i < n && defs[i] != b'\n' {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([start <= i <= n, n == defs.len()]);
                verus_builtin::decreases(n - i);
            });
            i += 1;
        }
        if range_defines_macro(defs, start, i, b"CX_ALLOY") {
            has_alloy = true;
        }
        if range_defines_macro(defs, start, i, b"CX_SELFILLUM") {
            has_selfillum = true;
        }
        if i < n {
            i += 1;
        }
    }
    let mut mask: u32 = 0;
    if has_alloy {
        mask += CX_DEF_ALLOY;
    }
    if has_selfillum {
        mask += CX_DEF_SELFILLUM;
    }
    mask
}

/// True iff `buf[start..end]` (trimmed of ASCII whitespace) is `FragmentColor.a`, `FragmentColor.w`,
/// `gl_FragColor.a`, `gl_FragColor.w`, or `1` / `1.0*`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    requires
        start <= end,
        end <= buf.len(),
    ensures start == end ==> !ok,
))]
pub fn ac_is_own_alpha_range(buf: &[u8], start: usize, end: usize) -> bool {
    let mut s: usize = start;
    while s < end && ac_is_ascii_ws(buf[s]) {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([start <= s <= end, end <= buf.len()]);
            verus_builtin::decreases(end - s);
        });
        s += 1;
    }
    let mut e: usize = end;
    while e > s && ac_is_ascii_ws(buf[e - 1]) {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([s <= e <= end, end <= buf.len()]);
            verus_builtin::decreases(e - s);
        });
        e -= 1;
    }
    if s >= e {
        return false;
    }
    if buf[s] == b'1' {
        let mut k = s + 1;
        if k == e {
            return true;
        }
        if buf[k] == b'.' {
            k += 1;
            while k < e && buf[k] == b'0' {
                #[cfg(verus_keep_ghost)]
                verus_builtin_macros::verus_proof_expr!({
                    verus_builtin::invariant([s < k <= e, e <= buf.len()]);
                    verus_builtin::decreases(e - k);
                });
                k += 1;
            }
            return k == e;
        }
        return false;
    }
    let after_name = if ac_starts_with_range(buf, s, e, b"FragmentColor") {
        s + 13
    } else if ac_starts_with_range(buf, s, e, b"gl_FragColor") {
        s + 12
    } else {
        return false;
    };
    let mut k = after_name;
    while k < e && ac_is_ascii_ws(buf[k]) {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([after_name <= k <= e, e <= buf.len()]);
            verus_builtin::decreases(e - k);
        });
        k += 1;
    }
    if k >= e || buf[k] != b'.' {
        return false;
    }
    k += 1;
    while k < e && ac_is_ascii_ws(buf[k]) {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([k <= e, e <= buf.len()]);
            verus_builtin::decreases(e - k);
        });
        k += 1;
    }
    k < e && e - k == 1 && ac_is_alpha_swizzle_char(buf[k])
}

/// True iff the `vec4(` constructor whose interior starts at `at` is closed and its last
/// comma-separated argument preserves alpha (`FragmentColor.a`/`.w`, `gl_FragColor.a`/`.w`, or `1`/`1.0*`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        at >= flat.len() ==> !ok,
))]
pub fn ac_keeps_alpha(flat: &[u8], at: usize) -> bool {
    let n = flat.len();
    if at >= n {
        return false;
    }
    let mut depth: usize = 1;
    let mut has_comma = false;
    let mut last_comma: usize = at;
    let mut i: usize = at;
    while i < n && depth > 0 {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                at <= i <= n,
                n == flat.len(),
                has_comma ==> (at <= last_comma < i),
                depth <= 1 + (i - at),
            ]);
            verus_builtin::decreases(n - i);
        });
        let c = flat[i];
        if c == b'(' {
            if depth == usize::MAX {
                return false;
            }
            depth += 1;
        } else if c == b')' {
            depth -= 1;
        } else if c == b',' && depth == 1 {
            has_comma = true;
            last_comma = i;
        }
        i += 1;
    }
    if depth != 0 || !has_comma || i == 0 || last_comma + 1 > i - 1 {
        return false;
    }
    ac_is_own_alpha_range(flat, last_comma + 1, i - 1)
}

/// True iff `flat[at..]` begins with `\s*1(?:\.0*)?\s*\)` (stock `vec4(1.0)` opener).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures at >= flat.len() ==> !ok,
))]
pub fn ac_is_opener_rhs(flat: &[u8], at: usize) -> bool {
    let n = flat.len();
    if at >= n {
        return false;
    }
    let mut i = at;
    while i < n && ac_is_ascii_ws(flat[i]) {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([at <= i <= n, n == flat.len()]);
            verus_builtin::decreases(n - i);
        });
        i += 1;
    }
    if i >= n || flat[i] != b'1' {
        return false;
    }
    i += 1;
    if i < n && flat[i] == b'.' {
        i += 1;
        while i < n && flat[i] == b'0' {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([at <= i <= n, n == flat.len()]);
                verus_builtin::decreases(n - i);
            });
            i += 1;
        }
    }
    while i < n && ac_is_ascii_ws(flat[i]) {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([at <= i <= n, n == flat.len()]);
            verus_builtin::decreases(n - i);
        });
        i += 1;
    }
    i < n && flat[i] == b')'
}

/// Linear, zero-backtracking scan matching `ContentStage.WritesAlpha(flat)`.
/// Detects `(FragmentColor|gl_FragColor) = vec4(...)` (not `vec4(1.0)` and not preserving alpha)
/// or any write to a swizzle carrying `a` or `w` (`FragmentColor.a =`, `gl_FragColor.ar *=`, etc.).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(writes =>
    ensures flat.len() == 0 ==> !writes,
))]
pub fn ac_writes_alpha(flat: &[u8]) -> bool {
    let n = flat.len();
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([i <= n, n == flat.len()]);
            verus_builtin::decreases(n - i);
        });
        let left_ok = i == 0 || !ac_is_ident_cont(flat[i - 1]);
        let after_name = if left_ok && ac_starts_with_at(flat, i, b"FragmentColor") {
            let e = i + 13;
            if e == n || !ac_is_ident_cont(flat[e]) {
                Some(e)
            } else {
                None
            }
        } else if left_ok && ac_starts_with_at(flat, i, b"gl_FragColor") {
            let e = i + 12;
            if e == n || !ac_is_ident_cont(flat[e]) {
                Some(e)
            } else {
                None
            }
        } else {
            None
        };

        if let Some(pos0) = after_name {
            let mut k = pos0;
            while k < n && ac_is_ascii_ws(flat[k]) {
                #[cfg(verus_keep_ghost)]
                verus_builtin_macros::verus_proof_expr!({
                    verus_builtin::invariant([pos0 <= k <= n, n == flat.len()]);
                    verus_builtin::decreases(n - k);
                });
                k += 1;
            }
            if k < n && flat[k] == b'=' {
                // Full `= vec4(` write (must not be `==`).
                if k + 1 < n && flat[k + 1] != b'=' {
                    let mut p = k + 1;
                    while p < n && ac_is_ascii_ws(flat[p]) {
                        #[cfg(verus_keep_ghost)]
                        verus_builtin_macros::verus_proof_expr!({
                            verus_builtin::invariant([k < p <= n, n == flat.len()]);
                            verus_builtin::decreases(n - p);
                        });
                        p += 1;
                    }
                    if ac_starts_with_at(flat, p, b"vec4") {
                        let mut q = p + 4;
                        while q < n && ac_is_ascii_ws(flat[q]) {
                            #[cfg(verus_keep_ghost)]
                            verus_builtin_macros::verus_proof_expr!({
                                verus_builtin::invariant([p + 4 <= q <= n, n == flat.len()]);
                                verus_builtin::decreases(n - q);
                            });
                            q += 1;
                        }
                        if q < n && flat[q] == b'(' {
                            let arg_at = q + 1;
                            if !ac_is_opener_rhs(flat, arg_at) && !ac_keeps_alpha(flat, arg_at) {
                                return true;
                            }
                        }
                    }
                }
            } else if k < n && flat[k] == b'.' {
                // Swizzle write: `. [rgbaxyzw]{1..4} (containing a or w) [+|-|*|/]?= (?!=)`
                let mut p = k + 1;
                while p < n && ac_is_ascii_ws(flat[p]) {
                    #[cfg(verus_keep_ghost)]
                    verus_builtin_macros::verus_proof_expr!({
                        verus_builtin::invariant([k < p <= n, n == flat.len()]);
                        verus_builtin::decreases(n - p);
                    });
                    p += 1;
                }
                let sw_start = p;
                let mut has_aw = false;
                while p < n && p - sw_start < 4 && ac_is_swizzle_char(flat[p]) {
                    #[cfg(verus_keep_ghost)]
                    verus_builtin_macros::verus_proof_expr!({
                        verus_builtin::invariant([sw_start <= p <= n, p - sw_start <= 4, n == flat.len()]);
                        verus_builtin::decreases(4 - (p - sw_start));
                    });
                    if ac_is_alpha_swizzle_char(flat[p]) {
                        has_aw = true;
                    }
                    p += 1;
                }
                // Swizzle must have 1..=4 letters and NOT continue with another ident char.
                let sw_valid = has_aw && p > sw_start && (p == n || !ac_is_ident_cont(flat[p]));
                if sw_valid {
                    while p < n && ac_is_ascii_ws(flat[p]) {
                        #[cfg(verus_keep_ghost)]
                        verus_builtin_macros::verus_proof_expr!({
                            verus_builtin::invariant([sw_start < p <= n, n == flat.len()]);
                            verus_builtin::decreases(n - p);
                        });
                        p += 1;
                    }
                    if p < n {
                        let c = flat[p];
                        if c == b'=' {
                            if p + 1 == n || flat[p + 1] != b'=' {
                                return true;
                            }
                        } else if (c == b'+' || c == b'-' || c == b'*' || c == b'/')
                            && p + 1 < n
                            && flat[p + 1] == b'='
                            && (p + 2 == n || flat[p + 2] != b'=')
                        {
                            return true;
                        }
                    }
                }
            }
            i = pos0;
        } else {
            i += 1;
        }
    }
    false
}

/// True iff `flat` contains `#define ENVIRONMENT_MAP 1` or `#define NO_TEXTURE 1`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures flat.len() == 0 ==> !ok,
))]
pub fn ac_has_own_coverage_define(flat: &[u8]) -> bool {
    let n = flat.len();
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([i <= n, n == flat.len()]);
            verus_builtin::decreases(n - i);
        });
        let start = i;
        while i < n && flat[i] != b'\n' {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([start <= i <= n, n == flat.len()]);
                verus_builtin::decreases(n - i);
            });
            i += 1;
        }
        if let Some(v) = parse_define_uint_range(flat, start, i, b"ENVIRONMENT_MAP") {
            if v == 1 {
                return true;
            }
        }
        if let Some(v) = parse_define_uint_range(flat, start, i, b"NO_TEXTURE") {
            if v == 1 {
                return true;
            }
        }
        if i < n {
            i += 1;
        }
    }
    false
}

/// True iff `flat` contains `#define ENVIRONMENT_MAP 1`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures flat.len() == 0 ==> !ok,
))]
pub fn ac_has_env_stage_define(flat: &[u8]) -> bool {
    let n = flat.len();
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([i <= n, n == flat.len()]);
            verus_builtin::decreases(n - i);
        });
        let start = i;
        while i < n && flat[i] != b'\n' {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([start <= i <= n, n == flat.len()]);
                verus_builtin::decreases(n - i);
            });
            i += 1;
        }
        if let Some(v) = parse_define_uint_range(flat, start, i, b"ENVIRONMENT_MAP") {
            if v == 1 {
                return true;
            }
        }
        if i < n {
            i += 1;
        }
    }
    false
}

/// True iff `src` contains a `void main([void])` header.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures src.len() < 11 ==> !ok,
))]
pub fn ac_has_main_fn(src: &[u8]) -> bool {
    let n = src.len();
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([i <= n, n == src.len()]);
            verus_builtin::decreases(n - i);
        });
        if (i == 0 || !ac_is_ident_cont(src[i - 1])) && ac_starts_with_at(src, i, b"void") {
            let mut k = i + 4;
            let ws0 = k;
            while k < n && ac_is_ascii_ws(src[k]) {
                #[cfg(verus_keep_ghost)]
                verus_builtin_macros::verus_proof_expr!({
                    verus_builtin::invariant([ws0 <= k <= n, n == src.len()]);
                    verus_builtin::decreases(n - k);
                });
                k += 1;
            }
            if k > ws0 && ac_starts_with_at(src, k, b"main") {
                let mut p = k + 4;
                if p < n && !ac_is_ident_cont(src[p]) {
                    while p < n && ac_is_ascii_ws(src[p]) {
                        #[cfg(verus_keep_ghost)]
                        verus_builtin_macros::verus_proof_expr!({
                            verus_builtin::invariant([k + 4 <= p <= n, n == src.len()]);
                            verus_builtin::decreases(n - p);
                        });
                        p += 1;
                    }
                    if p < n && src[p] == b'(' {
                        p += 1;
                        while p < n && ac_is_ascii_ws(src[p]) {
                            #[cfg(verus_keep_ghost)]
                            verus_builtin_macros::verus_proof_expr!({
                                verus_builtin::invariant([k + 4 < p <= n, n == src.len()]);
                                verus_builtin::decreases(n - p);
                            });
                            p += 1;
                        }
                        if ac_starts_with_at(src, p, b"void")
                            && (p + 4 == n || !ac_is_ident_cont(src[p + 4]))
                        {
                            p += 4;
                            while p < n && ac_is_ascii_ws(src[p]) {
                                #[cfg(verus_keep_ghost)]
                                verus_builtin_macros::verus_proof_expr!({
                                    verus_builtin::invariant([k + 4 < p <= n, n == src.len()]);
                                    verus_builtin::decreases(n - p);
                                });
                                p += 1;
                            }
                        }
                        if p < n && src[p] == b')' {
                            return true;
                        }
                    }
                }
            }
        }
        i += 1;
    }
    false
}

/// True iff `flat` invokes `AlphaDiscard(`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures flat.len() < 13 ==> !ok,
))]
pub fn ac_has_alpha_discard_call(flat: &[u8]) -> bool {
    let n = flat.len();
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([i <= n, n == flat.len()]);
            verus_builtin::decreases(n - i);
        });
        if (i == 0 || !ac_is_ident_cont(flat[i - 1])) && ac_starts_with_at(flat, i, b"AlphaDiscard")
        {
            let mut p = i + 12;
            while p < n && ac_is_ascii_ws(flat[p]) {
                #[cfg(verus_keep_ghost)]
                verus_builtin_macros::verus_proof_expr!({
                    verus_builtin::invariant([i + 12 <= p <= n, n == flat.len()]);
                    verus_builtin::decreases(n - p);
                });
                p += 1;
            }
            if p < n && flat[p] == b'(' {
                return true;
            }
        }
        i += 1;
    }
    false
}

/// Extract all stage facts from comment-stripped `flat` and resolved `text` in one pass.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.map_slot_bits <= 31u32,
        !fragment ==> (r.reads_lights == 0 && r.cuts == 0 && r.no_keyhole == 0 && r.self_illum == 0 && r.writes_depth == 0),
        sky ==> r.writes_depth == 0,
))]
pub fn ac_stage_facts(text: &[u8], flat: &[u8], fragment: bool, sky: bool) -> StageFacts {
    let has_main = if ac_has_main_fn(text) { 1u8 } else { 0u8 };
    let pass_builtins = if !fragment
        && (ac_has_ident(flat, b"gl_Layer") || ac_has_ident(flat, b"gl_ViewportIndex"))
    {
        1u8
    } else {
        0u8
    };
    let reads_plt = if ac_has_ident(flat, b"PLTscheme") {
        1u8
    } else {
        0u8
    };
    let reads_lights = if fragment
        && (ac_has_ident(flat, b"numLights")
            || ac_has_ident(flat, b"lightPosition")
            || ac_has_ident(flat, b"lightColor")
            || ac_has_ident(flat, b"lightDiffuse")
            || ac_has_ident(flat, b"lightAmbient")
            || ac_has_ident(flat, b"lightQuadraticAtten"))
    {
        1u8
    } else {
        0u8
    };
    let cuts = if fragment
        && (ac_has_ident(flat, b"discard")
            || ac_has_alpha_discard_call(flat)
            || ac_writes_alpha(flat)
            || ac_has_own_coverage_define(flat))
    {
        1u8
    } else {
        0u8
    };
    let no_keyhole = if fragment && ac_keyholing_value(flat) == 0 {
        1u8
    } else {
        0u8
    };
    let self_illum = if fragment && ac_has_ident(flat, b"cxSelfIllum") {
        1u8
    } else {
        0u8
    };
    let writes_depth = if fragment && !sky && ac_has_ident(flat, b"gl_FragDepth") {
        1u8
    } else {
        0u8
    };
    let env_stage = if ac_has_env_stage_define(flat) {
        1u8
    } else {
        0u8
    };
    let map_slot_bits = ac_map_slot_bits(flat);
    StageFacts {
        has_main,
        pass_builtins,
        reads_plt,
        reads_lights,
        cuts,
        no_keyhole,
        self_illum,
        writes_depth,
        env_stage,
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
        map_slot_bits,
    }
}

// ===========================================================================
// 2. Verus-Verified VanillaShader Scanners
// ===========================================================================

/// Parse `#include "name"` on a single line (allowing optional spaces/tabs around `#` and `include`).
/// Rejects empty `""` names and proves all returned offsets stay within `line.len()`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.found != 0 ==> (
            r.name_len > 0
            && (r.name_start as usize) + (r.name_len as usize) <= line.len()
        ),
        r.found == 0 ==> (r.name_start == 0 && r.name_len == 0),
))]
pub fn ac_parse_include_line(line: &[u8]) -> IncludeSpan {
    let n = line.len();
    if n > u32::MAX as usize {
        return IncludeSpan {
            found: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
            name_start: 0,
            name_len: 0,
        };
    }
    let mut i: usize = 0;
    while i < n && (line[i] == b' ' || line[i] == b'\t') {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([i <= n, n == line.len()]);
            verus_builtin::decreases(n - i);
        });
        i += 1;
    }
    if i >= n || line[i] != b'#' {
        return IncludeSpan {
            found: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
            name_start: 0,
            name_len: 0,
        };
    }
    i += 1;
    while i < n && (line[i] == b' ' || line[i] == b'\t') {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([i <= n, n == line.len()]);
            verus_builtin::decreases(n - i);
        });
        i += 1;
    }
    if !ac_starts_with_at(line, i, b"include") {
        return IncludeSpan {
            found: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
            name_start: 0,
            name_len: 0,
        };
    }
    i += 7;
    if i < n && ac_is_ident_cont(line[i]) {
        return IncludeSpan {
            found: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
            name_start: 0,
            name_len: 0,
        };
    }
    while i < n && (line[i] == b' ' || line[i] == b'\t') {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([i <= n, n == line.len()]);
            verus_builtin::decreases(n - i);
        });
        i += 1;
    }
    if i >= n || line[i] != b'"' {
        return IncludeSpan {
            found: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
            name_start: 0,
            name_len: 0,
        };
    }
    let start = i + 1;
    let mut end = start;
    while end < n && line[end] != b'"' && line[end] != b'\n' && line[end] != b'\r' {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([start <= end <= n, n == line.len()]);
            verus_builtin::decreases(n - end);
        });
        end += 1;
    }
    if end >= n || line[end] != b'"' || end == start {
        return IncludeSpan {
            found: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
            name_start: 0,
            name_len: 0,
        };
    }
    IncludeSpan {
        found: 1,
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
        name_start: start as u32,
        name_len: (end - start) as u32,
    }
}

/// True iff `src` contains any `$VANILLA*` splice region marker (`VanillaShader.HasSplice`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures src.len() < 12 ==> !ok,
))]
pub fn ac_has_splice(src: &[u8]) -> bool {
    ac_find_subslice(src, 0, b"// $VANILLA ").is_some()
        || ac_find_subslice(src, 0, b"// $VANILLA-OVERRIDE ").is_some()
        || ac_find_subslice(src, 0, b"// $VANILLA-MAIN ").is_some()
        || ac_find_subslice(src, 0, b"// $VANILLA-CONTENT ").is_some()
        || ac_find_subslice(src, 0, b"// $VANILLA-CONTENT-VS ").is_some()
        || ac_find_subslice(src, 0, b"// $VANILLA-SKY ").is_some()
        || ac_find_subslice(src, 0, b"// $VANILLA-SKY-VS ").is_some()
}

/// True iff `ahead` declares `vec4 CxVanOut;` at line start (`VanillaShader.HasMainOut`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures ahead.len() < 14 ==> !ok,
))]
pub fn ac_has_main_out(ahead: &[u8]) -> bool {
    let n = ahead.len();
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([i <= n, n == ahead.len()]);
            verus_builtin::decreases(n - i);
        });
        let line_start = i;
        while i < n && ahead[i] != b'\n' {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([line_start <= i <= n, n == ahead.len()]);
                verus_builtin::decreases(n - i);
            });
            i += 1;
        }
        let line_end = i;
        let mut p = line_start;
        while p < line_end && ac_is_ascii_ws(ahead[p]) {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([line_start <= p <= line_end, line_end <= n, n == ahead.len()]);
                verus_builtin::decreases(line_end - p);
            });
            p += 1;
        }
        if ac_starts_with_range(ahead, p, line_end, b"vec4") {
            let mut q = p + 4;
            let ws0 = q;
            while q < line_end && ac_is_ascii_ws(ahead[q]) {
                #[cfg(verus_keep_ghost)]
                verus_builtin_macros::verus_proof_expr!({
                    verus_builtin::invariant([ws0 <= q <= line_end, line_end <= n, n == ahead.len()]);
                    verus_builtin::decreases(line_end - q);
                });
                q += 1;
            }
            if q > ws0 && ac_starts_with_range(ahead, q, line_end, b"CxVanOut") {
                let mut r = q + 8;
                while r < line_end && ac_is_ascii_ws(ahead[r]) {
                    #[cfg(verus_keep_ghost)]
                    verus_builtin_macros::verus_proof_expr!({
                        verus_builtin::invariant([q + 8 <= r <= line_end, line_end <= n, n == ahead.len()]);
                        verus_builtin::decreases(line_end - r);
                    });
                    r += 1;
                }
                if r < line_end && ahead[r] == b';' {
                    return true;
                }
            }
        }
        if i < n {
            i += 1;
        }
    }
    false
}

/// Scan the next `// $VANILLA*` marker starting at or after `from`.
/// Fixes two C# bugs in `VanillaShader.Splice`:
/// 1. Searches for `// $VANILLA-END` strictly after `eol + 1` (preventing `eol + 1 > end` panic).
/// 2. Trims ASCII whitespace including `\r`/`\t` when splitting `resref` and `partner` tokens.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        from <= src.len(),
        src.len() <= u32::MAX as usize,
    ensures
        r.kind <= SPLICE_KIND_SKIP,
        r.kind != SPLICE_KIND_NONE ==> (
            from <= (r.marker_at as usize)
            && (r.marker_at as usize) <= (r.name_at as usize)
            && (r.name_at as usize) <= (r.eol as usize)
            && (r.eol as usize) <= src.len()
            && (r.resref_start as usize) + (r.resref_len as usize) <= (r.eol as usize)
            && (r.partner_start as usize) + (r.partner_len as usize) <= (r.eol as usize)
        ),
        r.has_end != 0 ==> (
            (r.eol as usize) + 1 <= (r.end_at as usize)
            && (r.end_at as usize) <= src.len()
        ),
))]
pub fn ac_parse_splice_marker(src: &[u8], from: usize) -> SpliceMarkerSpan {
    let n = src.len();
    let mut cur = from;
    while cur < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([from <= cur <= n, n == src.len(), n <= u32::MAX as usize]);
            verus_builtin::decreases(n - cur);
        });
        let found = ac_find_subslice(src, cur, b"// $VANILLA");
        let at = match found {
            Some(p) => p,
            None => break,
        };
        let (kind, prefix_len): (u8, usize) = if ac_starts_with_at(src, at, b"// $VANILLA-SKY-VS ") {
            (SPLICE_KIND_SKY_VS, 19)
        } else if ac_starts_with_at(src, at, b"// $VANILLA-SKY ") {
            (SPLICE_KIND_SKY, 16)
        } else if ac_starts_with_at(src, at, b"// $VANILLA-CONTENT-VS ") {
            (SPLICE_KIND_CONTENT_VS, 23)
        } else if ac_starts_with_at(src, at, b"// $VANILLA-CONTENT ") {
            (SPLICE_KIND_CONTENT, 20)
        } else if ac_starts_with_at(src, at, b"// $VANILLA-MAIN ") {
            (SPLICE_KIND_MAIN, 17)
        } else if ac_starts_with_at(src, at, b"// $VANILLA-OVERRIDE ") {
            (SPLICE_KIND_OVERRIDE, 21)
        } else if ac_starts_with_at(src, at, b"// $VANILLA ") {
            (SPLICE_KIND_BEGIN, 12)
        } else if ac_starts_with_at(src, at, b"// $VANILLA-SKIP ") {
            (SPLICE_KIND_SKIP, 17)
        } else {
            cur = at + 11;
            continue;
        };

        let name_at = at + prefix_len;
        let mut eol = name_at;
        while eol < n && src[eol] != b'\n' {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([name_at <= eol <= n, n == src.len()]);
                verus_builtin::decreases(n - eol);
            });
            eol += 1;
        }

        // Extract first two whitespace-delimited tokens in `src[name_at..eol]`.
        let mut p = name_at;
        while p < eol && ac_is_ascii_ws(src[p]) {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([name_at <= p <= eol, eol <= n, n == src.len()]);
                verus_builtin::decreases(eol - p);
            });
            p += 1;
        }
        let r_start = p;
        while p < eol && !ac_is_ascii_ws(src[p]) {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([r_start <= p <= eol, eol <= n, n == src.len()]);
                verus_builtin::decreases(eol - p);
            });
            p += 1;
        }
        let r_len = p - r_start;

        while p < eol && ac_is_ascii_ws(src[p]) {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([r_start <= p <= eol, eol <= n, n == src.len()]);
                verus_builtin::decreases(eol - p);
            });
            p += 1;
        }
        let p_start = p;
        while p < eol && !ac_is_ascii_ws(src[p]) {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([p_start <= p <= eol, eol <= n, n == src.len()]);
                verus_builtin::decreases(eol - p);
            });
            p += 1;
        }
        let p_len = p - p_start;

        let (has_end, end_at) = if kind == SPLICE_KIND_SKIP || eol >= n {
            (0u8, 0u32)
        } else {
            match ac_find_subslice(src, eol + 1, b"// $VANILLA-END") {
                Some(ep) => (1u8, ep as u32),
                None => (0u8, 0u32),
            }
        };

        return SpliceMarkerSpan {
            kind,
            has_end,
            _pad0: 0,
            _pad1: 0,
            marker_at: at as u32,
            name_at: name_at as u32,
            eol: eol as u32,
            end_at,
            resref_start: r_start as u32,
            resref_len: r_len as u32,
            partner_start: p_start as u32,
            partner_len: p_len as u32,
        };
    }

    SpliceMarkerSpan {
        kind: SPLICE_KIND_NONE,
        has_end: 0,
        _pad0: 0,
        _pad1: 0,
        marker_at: 0,
        name_at: 0,
        eol: 0,
        end_at: 0,
        resref_start: 0,
        resref_len: 0,
        partner_start: 0,
        partner_len: 0,
    }
}

/// Edge-cache invalidation predicate (`VanillaShader.GetCachedEngineText`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(clear =>
    ensures clear <==> (cur_edge != req_edge),
))]
pub const fn ac_edge_cache_should_clear(cur_edge: i64, req_edge: i64) -> bool {
    cur_edge != req_edge
}

// ===========================================================================
// 3. Verus-Verified ContentPrograms Planner & Lookup Bounds
// ===========================================================================

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
const fn wrap_mul_u64(a: u64, b: u64) -> u64 {
    a.wrapping_mul(b)
}

#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
const fn wrap_mul_u32(a: u32, b: u32) -> u32 {
    a.wrapping_mul(b)
}

/// Case-insensitive ASCII FNV-1a 64-bit pair hash for `(vs + "\n" + fs)` (never returns `0`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(h =>
    ensures h != 0u64,
))]
pub fn ac_content_pair_hash(vs: &[u8], fs: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let vn = vs.len();
    let mut i: usize = 0;
    while i < vn {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([i <= vn, vn == vs.len()]);
            verus_builtin::decreases(vn - i);
        });
        let b = ac_to_ascii_lower(vs[i]) as u64;
        h = wrap_mul_u64(h ^ b, 0x0000_0100_0000_01b3);
        i += 1;
    }
    h = wrap_mul_u64(h ^ (b'\n' as u64), 0x0000_0100_0000_01b3);
    let fn_len = fs.len();
    let mut j: usize = 0;
    while j < fn_len {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([j <= fn_len, fn_len == fs.len()]);
            verus_builtin::decreases(fn_len - j);
        });
        let b = ac_to_ascii_lower(fs[j]) as u64;
        h = wrap_mul_u64(h ^ b, 0x0000_0100_0000_01b3);
        j += 1;
    }
    if h == 0 {
        1
    } else {
        h
    }
}

/// Overflow-safe capacity doubling for `ContentPrograms.RegistryState.ById`, capped at `max_content`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(next =>
    requires max_content > 0,
    ensures
        next <= max_content,
        cur_cap < max_content ==> next > cur_cap,
        cur_cap >= max_content ==> next == max_content,
))]
pub const fn ac_content_grow_cap(cur_cap: usize, max_content: usize) -> usize {
    if cur_cap >= max_content {
        max_content
    } else if cur_cap == 0 {
        if CONTENT_INITIAL_CAP < max_content {
            CONTENT_INITIAL_CAP
        } else {
            max_content
        }
    } else if cur_cap > max_content / 2 {
        max_content
    } else {
        cur_cap + cur_cap
    }
}

/// Map a feature id `feat` to a slot index in `[0, min(count, cap))`, or `-1` if out of range.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(idx =>
    requires
        content0 >= 0,
        max_content <= i32::MAX as usize - content0 as usize,
    ensures
        idx >= -1,
        idx >= 0 ==> (
            (idx as usize) < count
            && (idx as usize) < cap
            && (idx as usize) < max_content
            && feat == content0 + idx
        ),
        (feat < content0 || count == 0 || cap == 0) ==> idx == -1,
))]
pub const fn ac_content_slot_of_feat(
    feat: i32,
    content0: i32,
    max_content: usize,
    count: usize,
    cap: usize,
) -> i32 {
    if feat < content0 {
        return -1;
    }
    let rel = (feat - content0) as usize;
    if rel < max_content && rel < count && rel < cap {
        rel as i32
    } else {
        -1
    }
}

/// Monotonic non-overflowing epoch bump (saturates at `i32::MAX` rather than wrapping negative).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(next =>
    ensures
        epoch < 0 ==> next == 1,
        (epoch >= 0 && epoch < i32::MAX) ==> next == epoch + 1,
        epoch == i32::MAX ==> next == i32::MAX,
        next >= 1,
))]
pub const fn ac_epoch_bump(epoch: i32) -> i32 {
    if epoch < 0 {
        1
    } else if epoch < i32::MAX {
        epoch + 1
    } else {
        i32::MAX
    }
}

/// Evaluate all `ContentPrograms` routing & settling predicates from stage flags.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(v =>
    ensures
        (v.settled != 0) <==> spec_pair_settled(f),
        (v.is_plain != 0) <==> spec_pair_is_plain(f),
        f.exists == 0 ==> (
            v.settled == 0 && v.is_plain == 1 && v.own_depth == 0
            && v.may_move == 0 && v.may_alter_alpha == 0 && v.is_forward_wanted == 0
            && v.has_deferred == 0 && v.is_forward_only == 0
        ),
        (v.has_deferred != 0 && v.is_forward_only != 0) == false,
))]
pub const fn ac_content_pair_verdict(f: ContentPairFlags) -> ContentPairVerdict {
    if f.exists == 0 {
        return ContentPairVerdict {
            settled: 0,
            is_plain: 1,
            own_depth: 0,
            may_move: 0,
            may_alter_alpha: 0,
            is_forward_wanted: 0,
            has_deferred: 0,
            is_forward_only: 0,
        };
    }
    let settled_b = f.failed != 0 || f.plain != 0 || f.fwd != 0;
    let is_plain_b = f.plain != 0 || f.failed != 0;
    let own_depth_b = f.fwd != 0
        && (f.cuts != 0 || f.sets_alpha != 0 || f.moves != 0 || f.writes_depth != 0);
    let may_move_b = f.failed == 0 && f.vs_stock == 0;
    let may_alter_alpha_b = !settled_b || (f.fwd != 0 && (f.cuts != 0 || f.sets_alpha != 0));
    let is_forward_wanted_b = f.water_wanted != 0
        || (f.fwd != 0
            && (f.def == 0 || (f.blend_wanted != 0 && (f.cuts != 0 || f.sets_alpha != 0))));
    let has_deferred_b = f.fwd != 0 && f.def != 0;
    let is_forward_only_b = f.fwd != 0 && f.def == 0;
    ContentPairVerdict {
        settled: if settled_b { 1 } else { 0 },
        is_plain: if is_plain_b { 1 } else { 0 },
        own_depth: if own_depth_b { 1 } else { 0 },
        may_move: if may_move_b { 1 } else { 0 },
        may_alter_alpha: if may_alter_alpha_b { 1 } else { 0 },
        is_forward_wanted: if is_forward_wanted_b { 1 } else { 0 },
        has_deferred: if has_deferred_b { 1 } else { 0 },
        is_forward_only: if is_forward_only_b { 1 } else { 0 },
    }
}

/// Bitmask of twins (`TWIN_BIT_DEFERRED`..`TWIN_BIT_CASTER_LAYER`) required for a content pair.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(mask =>
    ensures
        mask <= 15u8,
        (!forward_only && lit_deferred && own_depth) ==> mask == 15u8,
        (!forward_only && lit_deferred && !own_depth) ==> mask == 1u8,
        ((forward_only || !lit_deferred) && own_depth) ==> mask == 14u8,
        ((forward_only || !lit_deferred) && !own_depth) ==> mask == 0u8,
))]
pub const fn ac_content_twin_mask(forward_only: bool, own_depth: bool, lit_deferred: bool) -> u8 {
    let d: u8 = if !forward_only && lit_deferred {
        TWIN_BIT_DEFERRED
    } else {
        0
    };
    let o: u8 = if own_depth {
        TWIN_BIT_DEPTH + TWIN_BIT_CASTER + TWIN_BIT_CASTER_LAYER
    } else {
        0
    };
    d + o
}

/// Compute `ContentPrograms.SelfCheckSettle` slot assignments and derived flags.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(p =>
    ensures
        (plain || failed) ==> (p.fwd == 0 && p.def == 0 && p.depth == 0 && p.cast == 0 && p.cast_layer == 0),
        (!plain && !failed) ==> p.fwd == CONTENT_VK_READY,
        (!plain && !failed && (forward_only || writes_depth)) ==> p.def == 0,
        (!plain && !failed && !forward_only && !writes_depth) ==> p.def == CONTENT_VK_READY,
))]
pub const fn ac_content_settle_plan(
    vs_stock: bool,
    cuts: bool,
    sets_alpha: bool,
    plain: bool,
    failed: bool,
    writes_depth: bool,
    forward_only: bool,
) -> ContentSettlePlan {
    let no_def = forward_only || writes_depth;
    let own_depth = cuts || sets_alpha || !vs_stock || writes_depth;
    if plain || failed {
        ContentSettlePlan {
            no_def: if no_def { 1 } else { 0 },
            own_depth: if own_depth { 1 } else { 0 },
            moves: if !vs_stock { 1 } else { 0 },
            _pad: 0,
            fwd: 0,
            def: 0,
            depth: 0,
            cast: 0,
            cast_layer: 0,
        }
    } else {
        ContentSettlePlan {
            no_def: if no_def { 1 } else { 0 },
            own_depth: if own_depth { 1 } else { 0 },
            moves: if !vs_stock { 1 } else { 0 },
            _pad: 0,
            fwd: CONTENT_VK_READY,
            def: if no_def { 0 } else { CONTENT_VK_READY },
            depth: if own_depth { CONTENT_VK_READY } else { 0 },
            cast: if own_depth { CONTENT_VK_READY } else { 0 },
            cast_layer: if own_depth { CONTENT_VK_READY } else { 0 },
        }
    }
}

/// Locate the `[open_mark .. close_mark]` library span in `lit` (`ContentPrograms.WithRegion`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        lit.len() <= u32::MAX as usize,
    ensures
        r.found != 0 ==> (
            (r.open_start as usize) + open_mark.len() <= (r.close_end as usize)
            && (r.close_end as usize) <= lit.len()
        ),
        r.found == 0 ==> (r.open_start == 0 && r.close_end == 0),
))]
pub fn ac_find_lib_region(lit: &[u8], open_mark: &[u8], close_mark: &[u8]) -> LibRegionSpan {
    if open_mark.len() == 0 || close_mark.len() == 0 {
        return LibRegionSpan {
            found: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
            open_start: 0,
            close_end: 0,
        };
    }
    let a = match ac_find_subslice(lit, 0, open_mark) {
        Some(p) => p,
        None => {
            return LibRegionSpan {
                found: 0,
                _pad0: 0,
                _pad1: 0,
                _pad2: 0,
                open_start: 0,
                close_end: 0,
            };
        }
    };
    let search_from = a + open_mark.len();
    let b = match ac_find_subslice(lit, search_from, close_mark) {
        Some(p) => p,
        None => {
            return LibRegionSpan {
                found: 0,
                _pad0: 0,
                _pad1: 0,
                _pad2: 0,
                open_start: 0,
                close_end: 0,
            };
        }
    };
    LibRegionSpan {
        found: 1,
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
        open_start: a as u32,
        close_end: (b + close_mark.len()) as u32,
    }
}

// ===========================================================================
// 4. Verus-Verified WorldImpulses Integer / Ring-Slot Logic
// ===========================================================================

/// Case-insensitive ASCII FNV-1a 32-bit model hash (`WorldImpulses.ModelHash`): `0` for empty,
/// never `0` for non-empty (maps `0` -> `1`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(h =>
    ensures
        name.len() == 0 ==> h == 0u32,
        name.len() > 0 ==> h != 0u32,
))]
pub fn ac_imp_model_hash(name: &[u8]) -> u32 {
    let n = name.len();
    if n == 0 {
        return 0;
    }
    let mut h: u32 = 2_166_136_261;
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([i <= n, n == name.len()]);
            verus_builtin::decreases(n - i);
        });
        let c = ac_to_ascii_lower(name[i]) as u32;
        h = wrap_mul_u32(h ^ c, 16_777_619);
        i += 1;
    }
    if h == 0 {
        1
    } else {
        h
    }
}

/// Murmur3 32-bit finalizer mix (`WorldImpulses.HashPhase` integer core).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures r <= 0x00FF_FFFFu32,
))]
pub fn ac_imp_hash_phase_u24(seed: u32) -> u32 {
    let mut x = seed;
    x ^= x >> 16;
    x = wrap_mul_u32(x, 0x7FEB_352D);
    x ^= x >> 15;
    x = wrap_mul_u32(x, 0x846C_A68B);
    x ^= x >> 16;
    let r = x & 0x00FF_FFFFu32;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((x & 0x00FF_FFFFu32) <= 0x00FF_FFFFu32) by (bit_vector);
    }
    r
}

/// Choose a shockwave ring slot: first dead slot if any exists, else `oldest_idx` clamped to `< IMP_MAX_SLOTS`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(slot =>
    ensures
        slot < IMP_MAX_SLOTS,
        live[slot as int] == 0 || forall|k: int| 0 <= k < IMP_MAX_SLOTS as int ==> live[k] != 0,
))]
pub fn ac_imp_pick_wave_slot(live: &[u8; IMP_MAX_SLOTS], oldest_idx: usize) -> usize {
    let mut i: usize = 0;
    while i < IMP_MAX_SLOTS {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= IMP_MAX_SLOTS,
                forall|k: int| 0 <= k < i as int ==> live[k] != 0,
            ]);
            verus_builtin::decreases(IMP_MAX_SLOTS - i);
        });
        if live[i] == 0 {
            return i;
        }
        i += 1;
    }
    if oldest_idx < IMP_MAX_SLOTS {
        oldest_idx
    } else {
        0
    }
}

/// Choose a wake capsule ring slot: first dead slot, else `oldest_same` if valid, else `oldest_any` clamped.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(slot =>
    ensures
        slot < IMP_MAX_SLOTS,
        live[slot as int] == 0 || forall|k: int| 0 <= k < IMP_MAX_SLOTS as int ==> live[k] != 0,
))]
pub fn ac_imp_pick_wake_slot(
    live: &[u8; IMP_MAX_SLOTS],
    oldest_same: i32,
    oldest_any: usize,
) -> usize {
    let mut i: usize = 0;
    while i < IMP_MAX_SLOTS {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= IMP_MAX_SLOTS,
                forall|k: int| 0 <= k < i as int ==> live[k] != 0,
            ]);
            verus_builtin::decreases(IMP_MAX_SLOTS - i);
        });
        if live[i] == 0 {
            return i;
        }
        i += 1;
    }
    if oldest_same >= 0 && (oldest_same as usize) < IMP_MAX_SLOTS {
        oldest_same as usize
    } else if oldest_any < IMP_MAX_SLOTS {
        oldest_any
    } else {
        0
    }
}

/// Scene/frame transition action for `WorldImpulses.Frame`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(act =>
    ensures
        (cur_scene != req_scene) ==> act == IMP_FRAME_CLEAR_AND_STEP,
        (cur_scene == req_scene && cur_seq == req_frame) ==> act == IMP_FRAME_SKIP,
        (cur_scene == req_scene && cur_seq != req_frame) ==> act == IMP_FRAME_STEP,
        act <= IMP_FRAME_CLEAR_AND_STEP,
))]
pub const fn ac_imp_frame_action(
    cur_scene: u32,
    cur_seq: i32,
    req_scene: u32,
    req_frame: i32,
) -> u8 {
    if cur_scene != req_scene {
        IMP_FRAME_CLEAR_AND_STEP
    } else if cur_seq == req_frame {
        IMP_FRAME_SKIP
    } else {
        IMP_FRAME_STEP
    }
}

/// Count live slots in an 8-slot impulse ring.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(n =>
    ensures n <= IMP_MAX_SLOTS as u32,
))]
pub fn ac_imp_count_live(live: &[u8; IMP_MAX_SLOTS]) -> u32 {
    let mut n: u32 = 0;
    let mut i: usize = 0;
    while i < IMP_MAX_SLOTS {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([i <= IMP_MAX_SLOTS, n <= i as u32]);
            verus_builtin::decreases(IMP_MAX_SLOTS - i);
        });
        if live[i] != 0 {
            n += 1;
        }
        i += 1;
    }
    n
}

/// Compute safe pack output capacity `min(IMP_MAX_SLOTS, a, b, c, d, e)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(cap =>
    ensures
        cap <= IMP_MAX_SLOTS,
        cap <= a && cap <= b && cap <= c && cap <= d && cap <= e,
))]
pub const fn ac_imp_pack_cap(a: usize, b: usize, c: usize, d: usize, e: usize) -> usize {
    let mut m = IMP_MAX_SLOTS;
    if a < m {
        m = a;
    }
    if b < m {
        m = b;
    }
    if c < m {
        m = c;
    }
    if d < m {
        m = d;
    }
    if e < m {
        m = e;
    }
    m
}

// ===========================================================================
// 5. Verus-Verified RendererContract & RenderPasses Ordering
// ===========================================================================

/// `RendererContract.DepthSafe`: checks `vs` carries `clip_expr` and `invariant gl_Position;`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        clip_expr.len() == 0 ==> !ok,
        vs.len() < 22 ==> !ok,
))]
pub fn ac_depth_safe(vs: &[u8], clip_expr: &[u8]) -> bool {
    if clip_expr.len() == 0 {
        return false;
    }
    ac_find_subslice(vs, 0, clip_expr).is_some()
        && ac_find_subslice(vs, 0, b"invariant gl_Position;").is_some()
}

/// Comment-aware, exact-token `struct <struct_name> { ... }` float-stride check (`RendererContract.RecordSafe`).
/// Counts `mat4` (16 floats) and `vec4` (4 floats) fields inside the struct body, ignoring comments
/// and other types such as `dmat4` or `ivec4`. Returns `true` if `src` does not declare the struct.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        struct_name.len() == 0 ==> !ok,
))]
pub fn ac_record_safe(src: &[u8], struct_name: &[u8], expected_floats: i32) -> bool {
    if struct_name.len() == 0 {
        return false;
    }
    let blank_vec = glsl_mask_comments(src);
    let blank = blank_vec.as_slice();
    let n = blank.len();
    let sn = struct_name.len();
    // Locate `struct <ws> <struct_name>\b`
    let mut body_start: Option<usize> = None;
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n == blank.len(),
                body_start.is_some() ==> body_start.unwrap() <= n,
            ]);
            verus_builtin::decreases(n - i);
        });
        if (i == 0 || !ac_is_ident_cont(blank[i - 1])) && ac_starts_with_at(blank, i, b"struct") {
            let mut p = i + 6;
            let ws0 = p;
            while p < n && ac_is_ascii_ws(blank[p]) {
                #[cfg(verus_keep_ghost)]
                verus_builtin_macros::verus_proof_expr!({
                    verus_builtin::invariant([ws0 <= p <= n, n == blank.len()]);
                    verus_builtin::decreases(n - p);
                });
                p += 1;
            }
            if p > ws0
                && sn <= n - p
                && ac_starts_with_at(blank, p, struct_name)
                && (p + sn == n || !ac_is_ident_cont(blank[p + sn]))
            {
                body_start = Some(p + sn);
                break;
            }
        }
        i += 1;
    }
    let start = match body_start {
        Some(p) => p,
        None => return true,
    };
    let mut end = start;
    while end < n && blank[end] != b'}' {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([start <= end <= n, n == blank.len()]);
            verus_builtin::decreases(n - end);
        });
        end += 1;
    }
    let mut floats: i32 = 0;
    let mut k = start;
    while k < end {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([start <= k <= end, end <= n, n == blank.len(), floats >= 0]);
            verus_builtin::decreases(end - k);
        });
        if ac_is_ident_start(blank[k]) {
            let tok_start = k;
            while k < end && ac_is_ident_cont(blank[k]) {
                #[cfg(verus_keep_ghost)]
                verus_builtin_macros::verus_proof_expr!({
                    verus_builtin::invariant([tok_start <= k <= end, end <= n, n == blank.len()]);
                    verus_builtin::decreases(end - k);
                });
                k += 1;
            }
            let tok_len = k - tok_start;
            if tok_len == 4 && ac_starts_with_at(blank, tok_start, b"mat4") {
                if floats > i32::MAX - 16 {
                    return false;
                }
                floats += 16;
            } else if tok_len == 4 && ac_starts_with_at(blank, tok_start, b"vec4") {
                if floats > i32::MAX - 4 {
                    return false;
                }
                floats += 4;
            }
        } else {
            k += 1;
        }
    }
    floats == expected_floats
}

/// Checked `RendererContract.PinnedEnd` accumulator step: ignores negative error offsets (`-1`, `-2`)
/// and saturates cleanly without signed integer overflow.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(next =>
    requires cur_end >= 0,
    ensures
        next >= cur_end,
        (offset < 0 || size < 0) ==> next == cur_end,
        (offset >= 0 && size >= 0 && offset <= i32::MAX - size && offset + size > cur_end) ==> next == offset + size,
))]
pub const fn ac_pinned_end_step(cur_end: i32, offset: i32, size: i32) -> i32 {
    if offset < 0 || size < 0 {
        return cur_end;
    }
    let end = if offset > i32::MAX - size {
        i32::MAX
    } else {
        offset + size
    };
    if end > cur_end {
        end
    } else {
        cur_end
    }
}

/// Check that every sampler name in `required` is declared as a `BIND_SAMPLED` opaque in `fs`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn ac_slot_safe(fs: &[u8], required: &[&[u8]]) -> bool {
    let opaques = glsl_scan_opaques(fs);
    for &req in required {
        let mut found = false;
        for sp in &opaques {
            if sp.bind_kind != BIND_SAMPLED {
                continue;
            }
            let s = sp.name_start as usize;
            let e = s.saturating_add(sp.name_len as usize);
            if e <= fs.len() && &fs[s..e] == req {
                found = true;
                break;
            }
        }
        if !found {
            return false;
        }
    }
    true
}

/// `RendererContract.FlareSafe`: verifies instance-index expression, `uniform int uTextured;`,
/// and `uFlare` sampled declaration.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn ac_flare_safe(vs: &[u8], fs: &[u8]) -> bool {
    ac_find_subslice(vs, 0, b"gl_BaseInstance + gl_InstanceID").is_some()
        && ac_find_subslice(fs, 0, b"uniform int uTextured;").is_some()
        && ac_slot_safe(fs, &[b"uFlare"])
}

/// Helper: check if `a` and `b` are case-insensitively equal ASCII slices.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(eq =>
    ensures
        a.len() != b.len() ==> !eq,
))]
fn ac_ascii_eq_ignore_case(a: &[u8], b: &[u8]) -> bool {
    let n = a.len();
    if n != b.len() {
        return false;
    }
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([i <= n, n == a.len(), n == b.len()]);
            verus_builtin::decreases(n - i);
        });
        if ac_to_ascii_lower(a[i]) != ac_to_ascii_lower(b[i]) {
            return false;
        }
        i += 1;
    }
    true
}

/// Lookup canonical pass ID `0..PASS_COUNT` by case-insensitive ASCII name, or `-1` if unknown.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(id =>
    ensures id == -1 || (id >= 0 && (id as usize) < PASS_COUNT),
))]
pub fn ac_pass_id_of_name(name: &[u8]) -> i32 {
    if ac_ascii_eq_ignore_case(name, b"ownedtex") {
        0
    } else if ac_ascii_eq_ignore_case(name, b"enginepools") {
        1
    } else if ac_ascii_eq_ignore_case(name, b"meshlod") {
        2
    } else if ac_ascii_eq_ignore_case(name, b"meshchart") {
        3
    } else if ac_ascii_eq_ignore_case(name, b"lightmap") {
        4
    } else if ac_ascii_eq_ignore_case(name, b"water") {
        5
    } else if ac_ascii_eq_ignore_case(name, b"ssr") {
        6
    } else if ac_ascii_eq_ignore_case(name, b"pose") {
        7
    } else if ac_ascii_eq_ignore_case(name, b"sky") {
        8
    } else if ac_ascii_eq_ignore_case(name, b"native") {
        9
    } else if ac_ascii_eq_ignore_case(name, b"tilefade") {
        10
    } else if ac_ascii_eq_ignore_case(name, b"grass") {
        11
    } else if ac_ascii_eq_ignore_case(name, b"border") {
        12
    } else if ac_ascii_eq_ignore_case(name, b"beams") {
        13
    } else if ac_ascii_eq_ignore_case(name, b"halos") {
        14
    } else if ac_ascii_eq_ignore_case(name, b"emitsim") {
        15
    } else if ac_ascii_eq_ignore_case(name, b"particles") {
        16
    } else if ac_ascii_eq_ignore_case(name, b"weather") {
        17
    } else if ac_ascii_eq_ignore_case(name, b"decals") {
        18
    } else if ac_ascii_eq_ignore_case(name, b"light") {
        19
    } else if ac_ascii_eq_ignore_case(name, b"probe") {
        20
    } else if ac_ascii_eq_ignore_case(name, b"fog") {
        21
    } else if ac_ascii_eq_ignore_case(name, b"vfog") {
        22
    } else if ac_ascii_eq_ignore_case(name, b"fsr") {
        23
    } else if ac_ascii_eq_ignore_case(name, b"dof") {
        24
    } else if ac_ascii_eq_ignore_case(name, b"post") {
        25
    } else if ac_ascii_eq_ignore_case(name, b"lut") {
        26
    } else if ac_ascii_eq_ignore_case(name, b"motion") {
        27
    } else if ac_ascii_eq_ignore_case(name, b"idtarget") {
        28
    } else if ac_ascii_eq_ignore_case(name, b"deferred") {
        29
    } else if ac_ascii_eq_ignore_case(name, b"defshadow") {
        30
    } else if ac_ascii_eq_ignore_case(name, b"a2c") {
        31
    } else if ac_ascii_eq_ignore_case(name, b"oit") {
        32
    } else if ac_ascii_eq_ignore_case(name, b"skyview") {
        33
    } else if ac_ascii_eq_ignore_case(name, b"rhi") {
        34
    } else if ac_ascii_eq_ignore_case(name, b"ao") {
        35
    } else if ac_ascii_eq_ignore_case(name, b"poststack") {
        36
    } else if ac_ascii_eq_ignore_case(name, b"draw") {
        37
    } else if ac_ascii_eq_ignore_case(name, b"nwsyncread") {
        38
    } else if ac_ascii_eq_ignore_case(name, b"waveasync") {
        39
    } else if ac_ascii_eq_ignore_case(name, b"view") {
        40
    } else if ac_ascii_eq_ignore_case(name, b"scenedb") {
        41
    } else if ac_ascii_eq_ignore_case(name, b"mesharena") {
        42
    } else if ac_ascii_eq_ignore_case(name, b"dbtiles") {
        43
    } else if ac_ascii_eq_ignore_case(name, b"texreg") {
        44
    } else if ac_ascii_eq_ignore_case(name, b"content") {
        45
    } else if ac_ascii_eq_ignore_case(name, b"modelcache") {
        46
    } else if ac_ascii_eq_ignore_case(name, b"dbanim") {
        47
    } else if ac_ascii_eq_ignore_case(name, b"mdlparse") {
        48
    } else {
        -1
    }
}

/// Helper: check mandatory ordering `before` precedes `after` whenever both are present.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    requires
        (before as usize) < PASS_COUNT,
        (after as usize) < PASS_COUNT,
    ensures
        ok <==> (!(pos[before as int] >= 0 && pos[after as int] >= 0) || pos[before as int] < pos[after as int]),
))]
fn dep_holds(pos: &[i32; PASS_COUNT], before: u8, after: u8) -> bool {
    let pa = pos[before as usize];
    let pb = pos[after as usize];
    if pa >= 0 && pb >= 0 {
        pa < pb
    } else {
        true
    }
}

/// Validate Alloy's `RenderPasses` registration sequence, revoke-policy completeness, `area_world`
/// non-zero epoch invariant, uniqueness, and mandatory lifecycle ordering edges:
/// - `emitsim < particles` (CX-86)
/// - `rhi < ao` and `rhi < poststack` (device drops before migrated passes rebuild)
/// - `water < draw` (FrameSnapshot attaches before draw/FrameGraph checks)
/// - `meshlod < meshchart < lightmap`
/// - `ownedtex < mesharena < modelcache`
/// - `scenedb < dbanim`
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    ensures
        area_epoch == 0u64 ==> res.code == PASS_ORDER_AREA_EPOCH_ZERO,
        (area_epoch > 0u64 && pass_ids.len() != revoke_kinds.len()) ==> res.code == PASS_ORDER_LEN_MISMATCH,
        (area_epoch > 0u64 && pass_ids.len() == revoke_kinds.len() && pass_ids.len() == 0) ==> res.code == PASS_ORDER_EMPTY,
        res.code <= PASS_ORDER_LEN_MISMATCH,
        res.code == PASS_ORDER_OK ==> (
            area_epoch > 0u64
            && pass_ids.len() > 0
            && pass_ids.len() == revoke_kinds.len()
            && (forall|k: int| 0 <= k < pass_ids.len() ==> (
                (pass_ids[k] as usize) < PASS_COUNT
                && spec_revoke_valid(revoke_kinds[k])
            ))
            && (forall|a: int, b: int| 0 <= a < b < pass_ids.len() ==> pass_ids[a] != pass_ids[b])
            && (forall|a: int, b: int| 0 <= a < pass_ids.len() && 0 <= b < pass_ids.len()
                && pass_ids[a] == PASS_EMITSIM && pass_ids[b] == PASS_PARTICLES ==> a < b)
            && (forall|a: int, b: int| 0 <= a < pass_ids.len() && 0 <= b < pass_ids.len()
                && pass_ids[a] == PASS_RHI && pass_ids[b] == PASS_AO ==> a < b)
            && (forall|a: int, b: int| 0 <= a < pass_ids.len() && 0 <= b < pass_ids.len()
                && pass_ids[a] == PASS_RHI && pass_ids[b] == PASS_POSTSTACK ==> a < b)
            && (forall|a: int, b: int| 0 <= a < pass_ids.len() && 0 <= b < pass_ids.len()
                && pass_ids[a] == PASS_WATER && pass_ids[b] == PASS_DRAW ==> a < b)
            && (forall|a: int, b: int| 0 <= a < pass_ids.len() && 0 <= b < pass_ids.len()
                && pass_ids[a] == PASS_MESHLOD && pass_ids[b] == PASS_MESHCHART ==> a < b)
            && (forall|a: int, b: int| 0 <= a < pass_ids.len() && 0 <= b < pass_ids.len()
                && pass_ids[a] == PASS_MESHCHART && pass_ids[b] == PASS_LIGHTMAP ==> a < b)
            && (forall|a: int, b: int| 0 <= a < pass_ids.len() && 0 <= b < pass_ids.len()
                && pass_ids[a] == PASS_OWNEDTEX && pass_ids[b] == PASS_MESHARENA ==> a < b)
            && (forall|a: int, b: int| 0 <= a < pass_ids.len() && 0 <= b < pass_ids.len()
                && pass_ids[a] == PASS_MESHARENA && pass_ids[b] == PASS_MODELCACHE ==> a < b)
            && (forall|a: int, b: int| 0 <= a < pass_ids.len() && 0 <= b < pass_ids.len()
                && pass_ids[a] == PASS_SCENEDB && pass_ids[b] == PASS_DBANIM ==> a < b)
        ),
))]
pub fn ac_validate_pass_order(
    pass_ids: &[u8],
    revoke_kinds: &[u8],
    area_epoch: u64,
) -> PassOrderResult {
    if area_epoch == 0 {
        return PassOrderResult {
            code: PASS_ORDER_AREA_EPOCH_ZERO,
            bad_pass_id: 0,
            _pad0: 0,
            _pad1: 0,
            bad_index: 0,
        };
    }
    // Verify area_world epoch reset contract holds for uninitialized slot 0 against active area_epoch.
    let _reset_uninit = slot_needs_reset(0, area_epoch);
    let n = pass_ids.len();
    if n != revoke_kinds.len() {
        return PassOrderResult {
            code: PASS_ORDER_LEN_MISMATCH,
            bad_pass_id: 0,
            _pad0: 0,
            _pad1: 0,
            bad_index: 0,
        };
    }
    if n == 0 {
        return PassOrderResult {
            code: PASS_ORDER_EMPTY,
            bad_pass_id: 0,
            _pad0: 0,
            _pad1: 0,
            bad_index: 0,
        };
    }
    let mut pos: [i32; PASS_COUNT] = [-1; PASS_COUNT];
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                area_epoch > 0u64,
                i <= n,
                n == pass_ids.len(),
                n == revoke_kinds.len(),
                forall|k: int| 0 <= k < i as int ==> (
                    (pass_ids[k] as usize) < PASS_COUNT
                    && spec_revoke_valid(revoke_kinds[k])
                    && (pos[pass_ids[k] as int] as int) == k
                ),
                forall|p: int| 0 <= p < PASS_COUNT as int ==> (
                    pos[p] == -1i32
                    || (0 <= pos[p] && (pos[p] as int) < i as int && (pass_ids[pos[p] as int] as int) == p)
                ),
                forall|a: int, b: int| 0 <= a < b < i as int ==> pass_ids[a] != pass_ids[b],
            ]);
            verus_builtin::decreases(n - i);
        });
        let pid = pass_ids[i];
        let idx_u32 = if i <= u32::MAX as usize {
            i as u32
        } else {
            u32::MAX
        };
        if (pid as usize) >= PASS_COUNT {
            return PassOrderResult {
                code: PASS_ORDER_UNKNOWN_ID,
                bad_pass_id: pid,
                _pad0: 0,
                _pad1: 0,
                bad_index: idx_u32,
            };
        }
        let rk = revoke_kinds[i];
        if rk != PASS_REVOKE_EXPLICIT
            && rk != PASS_REVOKE_AREA_SCOPED
            && rk != PASS_REVOKE_NO_REVOKE
        {
            return PassOrderResult {
                code: PASS_ORDER_MISSING_REVOKE,
                bad_pass_id: pid,
                _pad0: 0,
                _pad1: 0,
                bad_index: idx_u32,
            };
        }
        if pos[pid as usize] >= 0 {
            return PassOrderResult {
                code: PASS_ORDER_DUPLICATE,
                bad_pass_id: pid,
                _pad0: 0,
                _pad1: 0,
                bad_index: idx_u32,
            };
        }
        if i >= PASS_COUNT {
            return PassOrderResult {
                code: PASS_ORDER_DUPLICATE,
                bad_pass_id: pid,
                _pad0: 0,
                _pad1: 0,
                bad_index: idx_u32,
            };
        }
        #[cfg(verus_keep_ghost)]
        proof! {
            assert forall|a: int| 0 <= a < i as int implies pass_ids[a] != pid by {
                if pass_ids[a] == pid {
                    assert(pos[pid as int] as int == a);
                }
            };
        }
        pos[pid as usize] = i as i32;
        i += 1;
    }

    if !dep_holds(&pos, PASS_EMITSIM, PASS_PARTICLES) {
        return PassOrderResult {
            code: PASS_ORDER_BAD_DEPENDENCY,
            bad_pass_id: PASS_PARTICLES,
            _pad0: 0,
            _pad1: 0,
            bad_index: pos[PASS_PARTICLES as usize] as u32,
        };
    }
    if !dep_holds(&pos, PASS_RHI, PASS_AO) {
        return PassOrderResult {
            code: PASS_ORDER_BAD_DEPENDENCY,
            bad_pass_id: PASS_AO,
            _pad0: 0,
            _pad1: 0,
            bad_index: pos[PASS_AO as usize] as u32,
        };
    }
    if !dep_holds(&pos, PASS_RHI, PASS_POSTSTACK) {
        return PassOrderResult {
            code: PASS_ORDER_BAD_DEPENDENCY,
            bad_pass_id: PASS_POSTSTACK,
            _pad0: 0,
            _pad1: 0,
            bad_index: pos[PASS_POSTSTACK as usize] as u32,
        };
    }
    if !dep_holds(&pos, PASS_WATER, PASS_DRAW) {
        return PassOrderResult {
            code: PASS_ORDER_BAD_DEPENDENCY,
            bad_pass_id: PASS_DRAW,
            _pad0: 0,
            _pad1: 0,
            bad_index: pos[PASS_DRAW as usize] as u32,
        };
    }
    if !dep_holds(&pos, PASS_MESHLOD, PASS_MESHCHART) {
        return PassOrderResult {
            code: PASS_ORDER_BAD_DEPENDENCY,
            bad_pass_id: PASS_MESHCHART,
            _pad0: 0,
            _pad1: 0,
            bad_index: pos[PASS_MESHCHART as usize] as u32,
        };
    }
    if !dep_holds(&pos, PASS_MESHCHART, PASS_LIGHTMAP) {
        return PassOrderResult {
            code: PASS_ORDER_BAD_DEPENDENCY,
            bad_pass_id: PASS_LIGHTMAP,
            _pad0: 0,
            _pad1: 0,
            bad_index: pos[PASS_LIGHTMAP as usize] as u32,
        };
    }
    if !dep_holds(&pos, PASS_OWNEDTEX, PASS_MESHARENA) {
        return PassOrderResult {
            code: PASS_ORDER_BAD_DEPENDENCY,
            bad_pass_id: PASS_MESHARENA,
            _pad0: 0,
            _pad1: 0,
            bad_index: pos[PASS_MESHARENA as usize] as u32,
        };
    }
    if !dep_holds(&pos, PASS_MESHARENA, PASS_MODELCACHE) {
        return PassOrderResult {
            code: PASS_ORDER_BAD_DEPENDENCY,
            bad_pass_id: PASS_MODELCACHE,
            _pad0: 0,
            _pad1: 0,
            bad_index: pos[PASS_MODELCACHE as usize] as u32,
        };
    }
    if !dep_holds(&pos, PASS_SCENEDB, PASS_DBANIM) {
        return PassOrderResult {
            code: PASS_ORDER_BAD_DEPENDENCY,
            bad_pass_id: PASS_DBANIM,
            _pad0: 0,
            _pad1: 0,
            bad_index: pos[PASS_DBANIM as usize] as u32,
        };
    }

    PassOrderResult {
        code: PASS_ORDER_OK,
        bad_pass_id: 0,
        _pad0: 0,
        _pad1: 0,
        bad_index: 0,
    }
}

/// Comma-join two period-line clauses (`RenderPasses.Join`), returning `b` if `a` is empty,
/// `a` if `b` is empty, or `a + ", " + b`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(out =>
    requires
        a.len() <= usize::MAX / 2,
        b.len() <= usize::MAX / 2 - 2,
    ensures
        a.len() == 0 ==> out@.len() == b@.len(),
        (a.len() > 0 && b.len() == 0) ==> out@.len() == a@.len(),
        (a.len() > 0 && b.len() > 0) ==> out@.len() == a@.len() + b@.len() + 2,
))]
pub fn ac_join_clauses(a: &[u8], b: &[u8]) -> Vec<u8> {
    let al = a.len();
    let bl = b.len();
    if al == 0 {
        let mut out: Vec<u8> = Vec::with_capacity(bl);
        let mut i: usize = 0;
        while i < bl {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([i <= bl, bl == b.len(), out@.len() == i as int]);
                verus_builtin::decreases(bl - i);
            });
            out.push(b[i]);
            i += 1;
        }
        return out;
    }
    if bl == 0 {
        let mut out: Vec<u8> = Vec::with_capacity(al);
        let mut i: usize = 0;
        while i < al {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([i <= al, al == a.len(), out@.len() == i as int]);
                verus_builtin::decreases(al - i);
            });
            out.push(a[i]);
            i += 1;
        }
        return out;
    }
    let mut out: Vec<u8> = Vec::with_capacity(al + bl + 2);
    let mut i: usize = 0;
    while i < al {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([i <= al, al == a.len(), out@.len() == i as int]);
            verus_builtin::decreases(al - i);
        });
        out.push(a[i]);
        i += 1;
    }
    out.push(b',');
    out.push(b' ');
    let mut j: usize = 0;
    while j < bl {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                j <= bl,
                bl == b.len(),
                out@.len() == (al as int) + 2 + (j as int),
            ]);
            verus_builtin::decreases(bl - j);
        });
        out.push(b[j]);
        j += 1;
    }
    out
}

// ===========================================================================
// 6. Zero-Regex GLSL Stage Splitters & Transformers (`ContentStage` / `VanillaShader` / `Std140`)
// ===========================================================================

/// Result of `ac_split_main`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct SplitMainOut {
    pub text: String,
    pub post: bool,
    pub alpha_post: bool,
    pub unlit_post: bool,
    pub sets_alpha: bool,
    pub cuts: bool,
    pub notes: Vec<String>,
    pub refused: Option<String>,
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[derive(Clone, Debug)]
struct FnInfo {
    params: Vec<String>,
    body: String,
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[derive(Copy, Clone, Debug)]
struct CondFrame {
    ours: bool,
    parent: bool,
    on: bool,
    taken: bool,
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn is_keyword(s: &str) -> bool {
    STMT_KEYWORDS.contains(&s)
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn is_pure_alpha_call(s: &str) -> bool {
    PURE_ALPHA_CALLS.contains(&s)
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn is_glsl_scalar_or_vec_type(s: &str) -> bool {
    matches!(
        s,
        "float"
            | "int"
            | "uint"
            | "bool"
            | "vec2"
            | "vec3"
            | "vec4"
            | "ivec2"
            | "ivec3"
            | "ivec4"
            | "uvec2"
            | "uvec3"
            | "uvec4"
            | "bvec2"
            | "bvec3"
            | "bvec4"
            | "mat2"
            | "mat3"
            | "mat4"
    )
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn is_glsl_fn_ret_type(s: &str) -> bool {
    matches!(
        s,
        "void"
            | "float"
            | "double"
            | "int"
            | "uint"
            | "bool"
            | "vec2"
            | "vec3"
            | "vec4"
            | "ivec2"
            | "ivec3"
            | "ivec4"
            | "uvec2"
            | "uvec3"
            | "uvec4"
            | "bvec2"
            | "bvec3"
            | "bvec4"
            | "dvec2"
            | "dvec3"
            | "dvec4"
            | "mat2"
            | "mat3"
            | "mat4"
            | "mat2x2"
            | "mat2x3"
            | "mat2x4"
            | "mat3x2"
            | "mat3x3"
            | "mat3x4"
            | "mat4x2"
            | "mat4x3"
            | "mat4x4"
            | "dmat2"
            | "dmat3"
            | "dmat4"
            | "dmat2x2"
            | "dmat2x3"
            | "dmat2x4"
            | "dmat3x2"
            | "dmat3x3"
            | "dmat3x4"
            | "dmat4x2"
            | "dmat4x3"
            | "dmat4x4"
    )
}

/// Replace every `//...` and `/*...*/` (including unclosed `/*` to EOF) with a single space `" "`
/// (matching `ContentStage.Comments.Replace(text, " ")`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn ac_strip_comments_to_space(text: &str) -> String {
    let b = text.as_bytes();
    let n = b.len();
    let mut out = Vec::with_capacity(n);
    let mut i = 0usize;
    while i < n {
        if i + 1 < n && b[i] == b'/' && b[i + 1] == b'/' {
            out.push(b' ');
            i += 2;
            while i < n && b[i] != b'\n' {
                i += 1;
            }
        } else if i + 1 < n && b[i] == b'/' && b[i + 1] == b'*' {
            out.push(b' ');
            i += 2;
            while i + 1 < n && !(b[i] == b'*' && b[i + 1] == b'/') {
                i += 1;
            }
            if i + 1 < n {
                i += 2;
            } else {
                i = n;
            }
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| text.to_string())
}

/// Strip `#version` and `#extension` preprocessor lines (`ContentStage.Directive.Replace(text, "")`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn ac_strip_directives(text: &str) -> String {
    let b = text.as_bytes();
    let n = b.len();
    let mut out = Vec::with_capacity(n);
    let mut i = 0usize;
    while i < n {
        let start = i;
        while i < n && b[i] != b'\n' {
            i += 1;
        }
        let line = &b[start..i];
        let mut p = 0usize;
        while p < line.len() && (line[p] == b' ' || line[p] == b'\t') {
            p += 1;
        }
        let mut strip = false;
        if p < line.len() && line[p] == b'#' {
            p += 1;
            while p < line.len() && (line[p] == b' ' || line[p] == b'\t') {
                p += 1;
            }
            if ac_starts_with_at(line, p, b"version")
                && (p + 7 == line.len() || !ac_is_ident_cont(line[p + 7]))
            {
                strip = true;
            } else if ac_starts_with_at(line, p, b"extension")
                && (p + 9 == line.len() || !ac_is_ident_cont(line[p + 9]))
            {
                strip = true;
            }
        }
        if !strip {
            out.extend_from_slice(line);
        }
        if i < n {
            out.push(b'\n');
            i += 1;
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| text.to_string())
}

/// Strip comments from a single line, carrying `in_block` across lines (`ContentStage.StripLine`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn ac_strip_line_comments(line: &str, in_block: &mut bool) -> String {
    let b = line.as_bytes();
    let n = b.len();
    let mut out = Vec::with_capacity(n);
    let mut i = 0usize;
    while i < n {
        if *in_block {
            if i + 1 < n && b[i] == b'*' && b[i + 1] == b'/' {
                *in_block = false;
                i += 2;
            } else {
                i += 1;
            }
            continue;
        }
        if i + 1 < n && b[i] == b'/' && b[i + 1] == b'/' {
            break;
        }
        if i + 1 < n && b[i] == b'/' && b[i + 1] == b'*' {
            *in_block = true;
            i += 2;
            continue;
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_default()
}

/// Parse a preprocessor conditional directive line `^\s*#\s*(if|ifdef|ifndef|elif|else|endif)\b(.*)$`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn parse_cond_line(line: &str) -> Option<(&str, &str)> {
    let b = line.as_bytes();
    let n = b.len();
    let mut i = 0usize;
    while i < n && ac_is_ascii_ws(b[i]) {
        i += 1;
    }
    if i >= n || b[i] != b'#' {
        return None;
    }
    i += 1;
    while i < n && ac_is_ascii_ws(b[i]) {
        i += 1;
    }
    let w_start = i;
    while i < n && ac_is_ident_cont(b[i]) {
        i += 1;
    }
    let word = &line[w_start..i];
    if matches!(word, "if" | "ifdef" | "ifndef" | "elif" | "else" | "endif") {
        Some((word, &line[i..]))
    } else {
        None
    }
}

/// Strip `//...` and closed `/*...*/` comments from a conditional directive tail without dropping
/// trailing tokens after an inline block comment (fixing `#if defined(CX_ALLOY) /* c */ && FOO`).
/// Returns `None` if a block comment is unclosed on the line.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn strip_cond_comments(rest: &str) -> Option<String> {
    let b = rest.as_bytes();
    let n = b.len();
    let mut out = Vec::with_capacity(n);
    let mut i = 0usize;
    while i < n {
        if i + 1 < n && b[i] == b'/' && b[i + 1] == b'/' {
            break;
        }
        if i + 1 < n && b[i] == b'/' && b[i + 1] == b'*' {
            i += 2;
            let mut closed = false;
            while i + 1 < n {
                if b[i] == b'*' && b[i + 1] == b'/' {
                    i += 2;
                    closed = true;
                    break;
                }
                i += 1;
            }
            if !closed {
                return None;
            }
            out.push(b' ');
            continue;
        }
        out.push(b[i]);
        i += 1;
    }
    let s = core::str::from_utf8(&out).ok()?;
    Some(s.trim().to_string())
}

/// Update multi-line block-comment state across one line and return whether the line began inside `/*`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn advance_block_comment_line(line: &str, in_block: &mut bool) -> bool {
    let started_in_block = *in_block;
    let b = line.as_bytes();
    let n = b.len();
    let mut i = 0usize;
    while i < n {
        if *in_block {
            if i + 1 < n && b[i] == b'*' && b[i + 1] == b'/' {
                *in_block = false;
                i += 2;
            } else {
                i += 1;
            }
        } else if i + 1 < n && b[i] == b'/' && b[i + 1] == b'/' {
            break;
        } else if i + 1 < n && b[i] == b'/' && b[i + 1] == b'*' {
            *in_block = true;
            i += 2;
        } else {
            i += 1;
        }
    }
    started_in_block
}

/// Replace first `#<ws>elif\b` with `#<ws>if`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn replace_elif_with_if(line: &str) -> String {
    let b = line.as_bytes();
    let n = b.len();
    let mut i = 0usize;
    while i < n {
        if b[i] == b'#' {
            let mut p = i + 1;
            while p < n && ac_is_ascii_ws(b[p]) {
                p += 1;
            }
            if ac_starts_with_at(b, p, b"elif") && (p + 4 == n || !ac_is_ident_cont(b[p + 4])) {
                let mut out = String::with_capacity(line.len());
                out.push_str(&line[..p]);
                out.push_str("if");
                out.push_str(&line[p + 4..]);
                return out;
            }
        }
        i += 1;
    }
    line.to_string()
}

/// Evaluate `^\s*(?:\(\s*)?SHADER_TYPE\s*(==|!=)\s*([12])(?:\s*\))?\s*$` with balanced parens.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn eval_stage_type(rest: &str, fragment: bool) -> Option<bool> {
    let cleaned = strip_cond_comments(rest)?;
    let mut s = cleaned.as_str();
    if let Some(after_open) = s.strip_prefix('(') {
        s = after_open.strip_suffix(')')?.trim();
    } else if s.ends_with(')') {
        return None;
    }
    let s = s.strip_prefix("SHADER_TYPE")?.trim_start();
    let (eq, tail) = if let Some(t) = s.strip_prefix("==") {
        (true, t.trim_start())
    } else if let Some(t) = s.strip_prefix("!=") {
        (false, t.trim_start())
    } else {
        return None;
    };
    let want = match tail {
        "1" => 1,
        "2" => 2,
        _ => return None,
    };
    let cur = if fragment { 2 } else { 1 };
    Some(if eq { cur == want } else { cur != want })
}

/// Settle conditionals on `SHADER_TYPE` alone for vertex (`fragment = false`) or fragment (`true`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn ac_stage_branch(text: &str, fragment: bool) -> String {
    if !text.contains("SHADER_TYPE") {
        return text.to_string();
    }
    let mut lines: Vec<String> = text.split('\n').map(|s| s.to_string()).collect();
    let mut stack: Vec<CondFrame> = Vec::new();
    let mut in_block = false;
    for line in &mut lines {
        let active = stack.last().map(|c| c.on).unwrap_or(true);
        let started_in_block = advance_block_comment_line(line, &mut in_block);
        if started_in_block {
            if !active {
                line.clear();
            }
            continue;
        }
        let parsed = parse_cond_line(line).map(|(w, r)| (w.to_string(), r.to_string()));
        let (word, rest) = match parsed {
            Some(p) => p,
            None => {
                if !active {
                    line.clear();
                }
                continue;
            }
        };
        if word == "if" || word == "ifdef" || word == "ifndef" {
            let on = if word == "if" {
                eval_stage_type(&rest, fragment)
            } else {
                None
            };
            if let Some(st) = on {
                stack.push(CondFrame {
                    ours: true,
                    parent: active,
                    on: active && st,
                    taken: st,
                });
                line.clear();
            } else {
                stack.push(CondFrame {
                    ours: false,
                    parent: active,
                    on: active,
                    taken: false,
                });
                if !active {
                    line.clear();
                }
            }
            continue;
        }
        let c = match stack.last().copied() {
            Some(c) => c,
            None => return text.to_string(),
        };
        if word == "endif" {
            stack.pop();
        } else if c.ours && word == "else" {
            if let Some(top) = stack.last_mut() {
                top.on = c.parent && !c.taken;
                top.taken = true;
            }
        } else if c.ours && c.taken {
            if let Some(top) = stack.last_mut() {
                top.on = false;
            }
        } else if c.ours {
            if let Some(st) = eval_stage_type(&rest, fragment) {
                if let Some(top) = stack.last_mut() {
                    top.on = c.parent && st;
                    top.taken = st;
                }
            } else {
                if let Some(top) = stack.last_mut() {
                    *top = CondFrame {
                        ours: false,
                        parent: c.parent,
                        on: c.parent,
                        taken: false,
                    };
                }
                if c.parent {
                    *line = replace_elif_with_if(line);
                    continue;
                }
            }
        }
        if c.ours || !c.parent {
            line.clear();
        }
    }
    if stack.is_empty() {
        lines.join("\n")
    } else {
        text.to_string()
    }
}

/// Evaluate `defined(NAME)` / `!defined(NAME)` / `defined NAME` / `!defined NAME` against `cx_mask`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn eval_alloy_if(rest: &str, cx_mask: u32) -> Option<bool> {
    let cleaned = strip_cond_comments(rest)?;
    let s = cleaned.as_str();
    if s.is_empty() {
        return None;
    }
    let (neg, after_bang) = if let Some(t) = s.strip_prefix('!') {
        (true, t.trim_start())
    } else {
        (false, s)
    };
    let after_def = after_bang.strip_prefix("defined")?;
    let name = if let Some(inner) = after_def.trim_start().strip_prefix('(') {
        inner.strip_suffix(')')?.trim()
    } else {
        // Must have at least one whitespace between `defined` and `NAME`.
        if after_def.is_empty() || !ac_is_ascii_ws(after_def.as_bytes()[0]) {
            return None;
        }
        after_def.trim()
    };
    let known = match name {
        "CX_ALLOY" => (cx_mask & CX_DEF_ALLOY) != 0,
        "CX_SELFILLUM" => (cx_mask & CX_DEF_SELFILLUM) != 0,
        _ => false,
    };
    if known {
        Some(!neg)
    } else {
        None
    }
}

/// Evaluate `#ifdef NAME` / `#ifndef NAME` against `cx_mask`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn eval_alloy_ifdef(word: &str, rest: &str, cx_mask: u32) -> Option<bool> {
    let cleaned = strip_cond_comments(rest)?;
    let name = cleaned.as_str();
    let known = match name {
        "CX_ALLOY" => (cx_mask & CX_DEF_ALLOY) != 0,
        "CX_SELFILLUM" => (cx_mask & CX_DEF_SELFILLUM) != 0,
        _ => false,
    };
    if known {
        Some(word == "ifdef")
    } else {
        None
    }
}

/// Settle conditionals on `CX_ALLOY` / `CX_SELFILLUM` (`cx_mask`) as defined (`ContentStage.AlloyBranch`).
/// Also settles `#elif [!]defined(CX_*)` when a preceding CX branch was skipped (fixing a C# omission).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn ac_alloy_branch(text: &str, cx_mask: u32) -> String {
    let has_any = ((cx_mask & CX_DEF_ALLOY) != 0 && text.contains("CX_ALLOY"))
        || ((cx_mask & CX_DEF_SELFILLUM) != 0 && text.contains("CX_SELFILLUM"));
    if !has_any {
        return text.to_string();
    }
    let mut lines: Vec<String> = text.split('\n').map(|s| s.to_string()).collect();
    let mut stack: Vec<CondFrame> = Vec::new();
    let mut in_block = false;
    for line in &mut lines {
        let active = stack.last().map(|c| c.on).unwrap_or(true);
        let started_in_block = advance_block_comment_line(line, &mut in_block);
        if started_in_block {
            if !active {
                line.clear();
            }
            continue;
        }
        let parsed = parse_cond_line(line).map(|(w, r)| (w.to_string(), r.to_string()));
        let (word, rest) = match parsed {
            Some(p) => p,
            None => {
                if !active {
                    line.clear();
                }
                continue;
            }
        };
        if word == "if" || word == "ifdef" || word == "ifndef" {
            let on = if word == "if" {
                eval_alloy_if(&rest, cx_mask)
            } else {
                eval_alloy_ifdef(&word, &rest, cx_mask)
            };
            if let Some(cx) = on {
                stack.push(CondFrame {
                    ours: true,
                    parent: active,
                    on: active && cx,
                    taken: cx,
                });
                line.clear();
            } else {
                stack.push(CondFrame {
                    ours: false,
                    parent: active,
                    on: active,
                    taken: false,
                });
                if !active {
                    line.clear();
                }
            }
            continue;
        }
        let c = match stack.last().copied() {
            Some(c) => c,
            None => return text.to_string(),
        };
        if word == "endif" {
            stack.pop();
        } else if c.ours && word == "else" {
            if let Some(top) = stack.last_mut() {
                top.on = c.parent && !c.taken;
                top.taken = true;
            }
        } else if c.ours && c.taken {
            if let Some(top) = stack.last_mut() {
                top.on = false;
            }
        } else if c.ours {
            if let Some(cx) = eval_alloy_if(&rest, cx_mask) {
                if let Some(top) = stack.last_mut() {
                    top.on = c.parent && cx;
                    top.taken = cx;
                }
            } else {
                if let Some(top) = stack.last_mut() {
                    *top = CondFrame {
                        ours: false,
                        parent: c.parent,
                        on: c.parent,
                        taken: false,
                    };
                }
                if c.parent {
                    *line = replace_elif_with_if(line);
                    continue;
                }
            }
        }
        if c.ours || !c.parent {
            line.clear();
        }
    }
    if stack.is_empty() {
        lines.join("\n")
    } else {
        text.to_string()
    }
}

/// True iff `text` adds nothing to its stock counterpart (`ContentStage.StockShaped`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn ac_stock_shaped(text: &str, fragment: bool) -> bool {
    let code = ac_strip_comments_to_space(text);
    // 1. Check all `#include "..."` lines.
    let mut non_pp = String::with_capacity(code.len());
    for line in code.split('\n') {
        let trimmed = line.trim_start_matches([' ', '\t']);
        if trimmed.starts_with('#') {
            let inc = ac_parse_include_line(line.as_bytes());
            if inc.found != 0 {
                let s = inc.name_start as usize;
                let e = s + inc.name_len as usize;
                let name_lower = line[s..e].to_ascii_lowercase();
                if name_lower != "inc_standard"
                    && name_lower != "inc_scriptable"
                    && !DROPPED_INCLUDES.contains(&name_lower.as_str())
                {
                    return false;
                }
            }
            non_pp.push(' ');
            non_pp.push('\n');
        } else {
            non_pp.push_str(line);
            non_pp.push('\n');
        }
    }
    // 2. Match `^\s*void\s+main\s*\(\s*(?:void)?\s*\)\s*\{(.*)\}\s*$`.
    let trimmed = non_pp.trim();
    let rest = match trimmed.strip_prefix("void") {
        Some(r) if !r.is_empty() && ac_is_ascii_ws(r.as_bytes()[0]) => r.trim_start(),
        _ => return false,
    };
    let rest = match rest.strip_prefix("main") {
        Some(r) if r.is_empty() || !ac_is_ident_cont(r.as_bytes()[0]) => r.trim_start(),
        _ => return false,
    };
    let rest = match rest.strip_prefix('(') {
        Some(r) => r.trim_start(),
        None => return false,
    };
    let rest = if let Some(r) = rest.strip_prefix("void") {
        if r.is_empty() || !ac_is_ident_cont(r.as_bytes()[0]) {
            r.trim_start()
        } else {
            rest
        }
    } else {
        rest
    };
    let rest = match rest.strip_prefix(')') {
        Some(r) => r.trim_start(),
        None => return false,
    };
    let rest = match rest.strip_prefix('{') {
        Some(r) => r,
        None => return false,
    };
    let body = match rest.strip_suffix('}') {
        Some(r) => r,
        None => return false,
    };
    for stmt in body.split(';') {
        let compact: String = stmt.chars().filter(|c| !c.is_whitespace()).collect();
        if compact.is_empty() || compact == "ApplyStandardShader()" {
            continue;
        }
        if !fragment {
            return false;
        }
        if matches!(
            compact.as_str(),
            "SetupStandardShaderInputs()"
                | "FragmentColor=vec4(1.0)"
                | "FragmentColor=vec4(1)"
                | "FragmentColor=COLOR_WHITE"
                | "gl_FragColor=FragmentColor"
        ) {
            continue;
        }
        return false;
    }
    true
}

/// Combined stock-pair verdict (`ContentPrograms.StockPair`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn ac_is_stock_pair(
    has_native_vs: bool,
    has_native_fs: bool,
    vs_text: Option<&str>,
    fs_text: Option<&str>,
) -> bool {
    if has_native_vs || has_native_fs {
        return false;
    }
    match (vs_text, fs_text) {
        (Some(v), Some(f)) => ac_stock_shaped(v, false) && ac_stock_shaped(f, true),
        _ => false,
    }
}

/// True iff `blank[..open]` ends with `\bstruct\s+\w+\s*$`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn is_struct_body(blank: &[u8], open: usize) -> bool {
    let mut i = open;
    while i > 0 && ac_is_ascii_ws(blank[i - 1]) {
        i -= 1;
    }
    let name_end = i;
    while i > 0 && ac_is_ident_cont(blank[i - 1]) {
        i -= 1;
    }
    if i == name_end {
        return false;
    }
    let ws_end = i;
    while i > 0 && ac_is_ascii_ws(blank[i - 1]) {
        i -= 1;
    }
    if i == ws_end || i < 6 {
        return false;
    }
    let st = i - 6;
    ac_starts_with_at(blank, st, b"struct") && (st == 0 || !ac_is_ident_cont(blank[st - 1]))
}

/// True iff the comma at `comma` sits between two declarators of one declaration, not call args.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn in_declaration_at_comma(blank: &[u8], comma: usize) -> bool {
    let mut start = comma;
    while start > 0 {
        let c = blank[start - 1];
        if c == b';' || c == b'{' || c == b'}' {
            break;
        }
        start -= 1;
    }
    let head = &blank[start..comma];
    // Balanced parens in head.
    let mut opens = 0usize;
    let mut closes = 0usize;
    for &c in head {
        if c == b'(' {
            opens += 1;
        } else if c == b')' {
            closes += 1;
        }
    }
    if opens != closes {
        return false;
    }
    // Skip leading whitespace and preprocessor lines (`#ifdef FOO\nvec4 a = 1, FragmentColor = 2;`).
    let mut p = ac_skip_ws_and_pp(head, 0, head.len());
    while p < head.len() && ac_is_ascii_ws(head[p]) {
        p += 1;
    }
    loop {
        let tok_s = p;
        while p < head.len() && ac_is_ident_cont(head[p]) {
            p += 1;
        }
        if p == tok_s {
            return false;
        }
        let tok = core::str::from_utf8(&head[tok_s..p]).unwrap_or("");
        let ws_s = p;
        while p < head.len() && ac_is_ascii_ws(head[p]) {
            p += 1;
        }
        if p == ws_s {
            return false;
        }
        if matches!(tok, "const" | "highp" | "mediump" | "lowp") {
            continue;
        }
        return is_glsl_scalar_or_vec_type(tok) && p < head.len() && ac_is_ident_cont(head[p]);
    }
}

/// Scope end of a `FragmentColor` declaration at `at`: `(end, is_param)` or `None`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn shadow_scope(blank: &[u8], at: usize) -> Option<(usize, bool)> {
    let mut open: Vec<usize> = Vec::new();
    let mut paren: usize = 0;
    for (i, &c) in blank[..at].iter().enumerate() {
        if c == b'{' {
            open.push(i);
        } else if c == b'}' {
            open.pop();
        } else if open.is_empty() && c == b'(' {
            paren += 1;
        } else if open.is_empty() && c == b')' {
            if paren > 0 {
                paren -= 1;
            }
        }
    }
    if let Some(&top) = open.last() {
        if is_struct_body(blank, top) {
            return None;
        }
        return ac_find_matching_brace(blank, top).map(|end| (end, false));
    }
    if paren == 0 {
        return None;
    }
    let mut close = at;
    let mut depth = paren;
    while close < blank.len() && depth > 0 {
        if blank[close] == b'(' {
            depth += 1;
        } else if blank[close] == b')' {
            depth -= 1;
        }
        close += 1;
    }
    if depth != 0 {
        return None;
    }
    let mut body = close;
    while body < blank.len() && ac_is_ascii_ws(blank[body]) {
        body += 1;
    }
    if body < blank.len() && blank[body] == b'{' {
        ac_find_matching_brace(blank, body).map(|end| (end, true))
    } else {
        None
    }
}

/// Rename every local or parameter named `FragmentColor` to `cxOwnFragmentColor` within its scope
/// (`ContentStage.Unshadow`). Unbalanced braces return `text` unchanged.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn ac_unshadow(text: &str) -> String {
    let blank = ac_blank_comments(text.as_bytes());
    if !ac_braces_balanced(&blank) {
        return text.to_string();
    }
    let n = blank.len();
    let shadowed = SHADOWED_NAME.as_bytes();
    let slen = shadowed.len();
    let mut scopes: Vec<(usize, usize)> = Vec::new();

    // Find every `FragmentColor\b(?=\s*[=;,)\[])` preceded by either `<ShadowType>\s+` or `,\s*`.
    let mut i = 0usize;
    while i + slen <= n {
        if (i == 0 || !ac_is_ident_cont(blank[i - 1]))
            && ac_starts_with_at(&blank, i, shadowed)
            && (i + slen == n || !ac_is_ident_cont(blank[i + slen]))
        {
            // Lookahead `\s*[=;,)\[]`.
            let mut after = i + slen;
            while after < n && ac_is_ascii_ws(blank[after]) {
                after += 1;
            }
            let next_ok =
                after < n && matches!(blank[after], b'=' | b';' | b',' | b')' | b'[');
            if next_ok {
                // Lookbehind: skip whitespace before `i`.
                let mut prev = i;
                while prev > 0 && ac_is_ascii_ws(blank[prev - 1]) {
                    prev -= 1;
                }
                let match_at = if prev > 0 && blank[prev - 1] == b',' {
                    let comma = prev - 1;
                    if in_declaration_at_comma(&blank, comma) {
                        Some(comma)
                    } else {
                        None
                    }
                } else if prev < i {
                    // Must have at least one whitespace after type token.
                    let tok_end = prev;
                    let mut tok_start = tok_end;
                    while tok_start > 0 && ac_is_ident_cont(blank[tok_start - 1]) {
                        tok_start -= 1;
                    }
                    let tok = core::str::from_utf8(&blank[tok_start..tok_end]).unwrap_or("");
                    if is_glsl_scalar_or_vec_type(tok) {
                        Some(tok_start)
                    } else {
                        None
                    }
                } else {
                    None
                };

                if let Some(at) = match_at {
                    if let Some((end, is_param)) = shadow_scope(&blank, at) {
                        scopes.push((i, i));
                        let from = if is_param {
                            i
                        } else {
                            ac_declarator_end(&blank, i)
                        };
                        scopes.push((from, end));
                    }
                }
            }
            i += slen;
        } else {
            i += 1;
        }
    }

    if scopes.is_empty() {
        return text.to_string();
    }

    let mut out = String::with_capacity(text.len() + 32 * scopes.len());
    let mut cursor = 0usize;
    let mut p = 0usize;
    while p + slen <= n {
        if (p == 0 || (!ac_is_ident_cont(blank[p - 1]) && blank[p - 1] != b'.'))
            && ac_starts_with_at(&blank, p, shadowed)
            && (p + slen == n || !ac_is_ident_cont(blank[p + slen]))
        {
            if scopes.iter().any(|&(s, e)| p >= s && p <= e) {
                out.push_str(&text[cursor..p]);
                out.push_str(SHADOW_NAME);
                cursor = p + slen;
            }
            p += slen;
        } else {
            p += 1;
        }
    }
    out.push_str(&text[cursor..]);
    out
}

/// Replace `gl_FragColor` and `gl_FragData[0]` with `target`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn replace_frag_out(text: &str, target: &str) -> String {
    let b = text.as_bytes();
    let n = b.len();
    let mut out = String::with_capacity(n + 32);
    let mut cursor = 0usize;
    let mut i = 0usize;
    while i < n {
        let left_ok = i == 0 || !ac_is_ident_cont(b[i - 1]);
        if left_ok
            && ac_starts_with_at(b, i, b"gl_FragColor")
            && (i + 12 == n || !ac_is_ident_cont(b[i + 12]))
        {
            out.push_str(&text[cursor..i]);
            out.push_str(target);
            i += 12;
            cursor = i;
            continue;
        }
        if left_ok
            && ac_starts_with_at(b, i, b"gl_FragData")
            && (i + 11 == n || !ac_is_ident_cont(b[i + 11]))
        {
            let mut p = i + 11;
            while p < n && ac_is_ascii_ws(b[p]) {
                p += 1;
            }
            if p < n && b[p] == b'[' {
                p += 1;
                while p < n && ac_is_ascii_ws(b[p]) {
                    p += 1;
                }
                if p < n && b[p] == b'0' {
                    p += 1;
                    while p < n && ac_is_ascii_ws(b[p]) {
                        p += 1;
                    }
                    if p < n && b[p] == b']' {
                        out.push_str(&text[cursor..i]);
                        out.push_str(target);
                        i = p + 1;
                        cursor = i;
                        continue;
                    }
                }
            }
        }
        i += 1;
    }
    out.push_str(&text[cursor..]);
    out
}

/// Redirect `gl_FragColor`/`gl_FragData[0]` to `target` (or `FragmentColor`), unshadowing locals first.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn ac_to_working_colour(text: &str, target: Option<&str>) -> String {
    let unshadowed = ac_unshadow(text);
    replace_frag_out(&unshadowed, target.unwrap_or(SHADOWED_NAME))
}

/// Rewrite every `ident[expr]` to `call_prefix + expr + ")"` (`ContentStage.Indexed`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn ac_indexed_rewrite(text: &str, ident: &str, call_prefix: &str) -> String {
    let b = text.as_bytes();
    let id = ident.as_bytes();
    let n = b.len();
    let id_len = id.len();
    if id_len == 0 {
        return text.to_string();
    }
    let mut out = String::with_capacity(n + 32);
    let mut pos = 0usize;
    let mut i = 0usize;
    while i + id_len < n {
        if (i == 0 || !ac_is_ident_cont(b[i - 1])) && ac_starts_with_at(b, i, id) {
            let mut p = i + id_len;
            while p < n && ac_is_ascii_ws(b[p]) {
                p += 1;
            }
            if p < n && b[p] == b'[' {
                let open_end = p + 1;
                let mut depth = 1usize;
                let mut k = open_end;
                while k < n && depth > 0 {
                    if b[k] == b'[' {
                        depth += 1;
                    } else if b[k] == b']' {
                        depth -= 1;
                    }
                    k += 1;
                }
                if depth != 0 {
                    break;
                }
                out.push_str(&text[pos..i]);
                out.push_str(call_prefix);
                out.push_str(&text[open_end..k - 1]);
                out.push(')');
                pos = k;
                i = k;
                continue;
            }
        }
        i += 1;
    }
    out.push_str(&text[pos..]);
    out
}

/// Extract function definition/prototype names at line start (`ContentStage.FnDef`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn extract_fn_def_names(text: &str) -> Vec<String> {
    let stripped = ac_strip_comments_to_space(text);
    let mut names = Vec::new();
    let mut seen = BTreeSet::new();
    for line in stripped.split('\n') {
        let b = line.as_bytes();
        let n = b.len();
        let mut p = 0usize;
        while p < n && (b[p] == b' ' || b[p] == b'\t') {
            p += 1;
        }
        // Skip optional `(lowp|mediump|highp|const)\s+` qualifiers.
        let ret_ty = loop {
            let s = p;
            while p < n && ac_is_ident_cont(b[p]) {
                p += 1;
            }
            if p == s {
                break "";
            }
            let tok = &line[s..p];
            let ws = p;
            while p < n && ac_is_ascii_ws(b[p]) {
                p += 1;
            }
            if p == ws {
                break "";
            }
            if matches!(tok, "lowp" | "mediump" | "highp" | "const") {
                continue;
            }
            break tok;
        };
        if !is_glsl_fn_ret_type(ret_ty) {
            continue;
        }
        let name_s = p;
        while p < n && ac_is_ident_cont(b[p]) {
            p += 1;
        }
        if p == name_s {
            continue;
        }
        let name = &line[name_s..p];
        while p < n && ac_is_ascii_ws(b[p]) {
            p += 1;
        }
        if p < n && b[p] == b'(' {
            if seen.insert(name.to_string()) {
                names.push(name.to_string());
            }
        }
    }
    names
}

/// Replace whole-word identifier `from` with `to` in `text`.
/// When `skip_member` is true, ignores `.from` member accesses.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn replace_word(text: &str, from: &str, to: &str, skip_member: bool) -> String {
    let b = text.as_bytes();
    let f = from.as_bytes();
    let n = b.len();
    let fl = f.len();
    if fl == 0 || fl > n {
        return text.to_string();
    }
    let mut out = String::with_capacity(n + 32);
    let mut cursor = 0usize;
    let mut i = 0usize;
    while i + fl <= n {
        let left_ok = i == 0
            || (!ac_is_ident_cont(b[i - 1]) && (!skip_member || b[i - 1] != b'.'));
        if left_ok
            && ac_starts_with_at(b, i, f)
            && (i + fl == n || !ac_is_ident_cont(b[i + fl]))
        {
            out.push_str(&text[cursor..i]);
            out.push_str(to);
            i += fl;
            cursor = i;
        } else {
            i += 1;
        }
    }
    out.push_str(&text[cursor..]);
    out
}

/// Rename functions defined in both `text` and `ahead` under `CxConOwn_` (`ContentStage.OwnCopies`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn ac_own_copies(text: &str, ahead: &str) -> String {
    if ahead.is_empty() {
        return text.to_string();
    }
    let have: BTreeSet<String> = extract_fn_def_names(ahead).into_iter().collect();
    let mut cur = text.to_string();
    for f in extract_fn_def_names(&cur) {
        if have.contains(&f) {
            let mut renamed = String::with_capacity(OWN_PREFIX.len() + f.len());
            renamed.push_str(OWN_PREFIX);
            renamed.push_str(&f);
            cur = replace_word(&cur, &f, &renamed, false);
        }
    }
    cur
}

/// Split top-level statements inside `blank[from..to]` (saturating `depth`/`paren` at 0).
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn split_statements(blank: &[u8], from: usize, to: usize) -> Vec<(usize, usize)> {
    let mut list = Vec::new();
    let mut depth = 0usize;
    let mut paren = 0usize;
    let mut start = from;
    let mut i = from;
    while i < to {
        let c = blank[i];
        if c == b'(' {
            paren += 1;
        } else if c == b')' {
            if paren > 0 {
                paren -= 1;
            }
        } else if c == b'{' {
            depth += 1;
        } else if c == b'}' {
            if depth > 0 {
                depth -= 1;
                if depth == 0 && paren == 0 {
                    list.push((ac_skip_ws_and_pp(blank, start, i + 1), i + 1));
                    start = i + 1;
                }
            }
        } else if c == b';' && depth == 0 && paren == 0 {
            list.push((ac_skip_ws_and_pp(blank, start, i + 1), i + 1));
            start = i + 1;
        }
        i += 1;
    }
    list
}

/// Split comma-separated segments outside `()`/`[]` (saturating depth at 0).
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn split_top_commas(text: &str) -> Vec<String> {
    let b = text.as_bytes();
    let mut list = Vec::new();
    let mut depth = 0usize;
    let mut start = 0usize;
    for (i, &c) in b.iter().enumerate() {
        if c == b'(' || c == b'[' {
            depth += 1;
        } else if c == b')' || c == b']' {
            if depth > 0 {
                depth -= 1;
            }
        } else if c == b',' && depth == 0 {
            list.push(text[start..i].trim().to_string());
            start = i + 1;
        }
    }
    list.push(text[start..].trim().to_string());
    list
}

/// Remove `FragmentColor = FragmentColor;` hand-offs (`ContentStage.HandOff`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn strip_handoff(text: &str) -> String {
    let b = text.as_bytes();
    let n = b.len();
    let mut out = String::with_capacity(n);
    let mut cursor = 0usize;
    let mut i = 0usize;
    while i < n {
        if (i == 0 || !ac_is_ident_cont(b[i - 1]))
            && ac_starts_with_at(b, i, b"FragmentColor")
            && (i + 13 == n || !ac_is_ident_cont(b[i + 13]))
        {
            let mut p = i + 13;
            while p < n && ac_is_ascii_ws(b[p]) {
                p += 1;
            }
            if p < n && b[p] == b'=' {
                p += 1;
                while p < n && ac_is_ascii_ws(b[p]) {
                    p += 1;
                }
                if ac_starts_with_at(b, p, b"FragmentColor")
                    && (p + 13 == n || !ac_is_ident_cont(b[p + 13]))
                {
                    p += 13;
                    while p < n && ac_is_ascii_ws(b[p]) {
                        p += 1;
                    }
                    if p < n && b[p] == b';' {
                        out.push_str(&text[cursor..i]);
                        i = p + 1;
                        cursor = i;
                        continue;
                    }
                }
            }
        }
        i += 1;
    }
    out.push_str(&text[cursor..]);
    out
}

/// Check if `blank[from..to]` does anything beyond `FragmentColor = FragmentColor;`, preprocessor
/// lines, whitespace, semicolons, and braces (`ContentStage.EditsAfter`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn edits_after(blank: &str, from: usize, to: usize) -> bool {
    let tail = strip_handoff(&blank[from..to]);
    for line in tail.split('\n') {
        let trimmed = line.trim_start_matches([' ', '\t']);
        if trimmed.starts_with('#') {
            continue;
        }
        if !trimmed
            .trim_matches([' ', '\t', '\r', '\n', ';', '{', '}'])
            .is_empty()
        {
            return true;
        }
    }
    false
}

/// Replace `FragmentColor = vec4(FragmentColor.rgb,` -> `cxHeld = vec4(` and `FragmentColor.a` -> `cxHeld`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn rewrite_alpha_only_held(post: &str) -> String {
    let stripped = strip_handoff(post);
    // Pass 1: `FragmentColor\s*=\s*vec4\s*\(\s*FragmentColor\s*\.\s*rgb\s*,` -> `cxHeld = vec4(`
    let b = stripped.as_bytes();
    let n = b.len();
    let mut mid = String::with_capacity(n);
    let mut cursor = 0usize;
    let mut i = 0usize;
    while i < n {
        if (i == 0 || !ac_is_ident_cont(b[i - 1]))
            && ac_starts_with_at(b, i, b"FragmentColor")
            && (i + 13 == n || !ac_is_ident_cont(b[i + 13]))
        {
            let mut p = i + 13;
            while p < n && ac_is_ascii_ws(b[p]) {
                p += 1;
            }
            if p < n && b[p] == b'=' {
                p += 1;
                while p < n && ac_is_ascii_ws(b[p]) {
                    p += 1;
                }
                if ac_starts_with_at(b, p, b"vec4")
                    && (p + 4 == n || !ac_is_ident_cont(b[p + 4]))
                {
                    p += 4;
                    while p < n && ac_is_ascii_ws(b[p]) {
                        p += 1;
                    }
                    if p < n && b[p] == b'(' {
                        p += 1;
                        while p < n && ac_is_ascii_ws(b[p]) {
                            p += 1;
                        }
                        if ac_starts_with_at(b, p, b"FragmentColor")
                            && (p + 13 == n || !ac_is_ident_cont(b[p + 13]))
                        {
                            p += 13;
                            while p < n && ac_is_ascii_ws(b[p]) {
                                p += 1;
                            }
                            if p < n && b[p] == b'.' {
                                p += 1;
                                while p < n && ac_is_ascii_ws(b[p]) {
                                    p += 1;
                                }
                                if ac_starts_with_at(b, p, b"rgb")
                                    && (p + 3 == n || !ac_is_ident_cont(b[p + 3]))
                                {
                                    p += 3;
                                    while p < n && ac_is_ascii_ws(b[p]) {
                                        p += 1;
                                    }
                                    if p < n && b[p] == b',' {
                                        mid.push_str(&stripped[cursor..i]);
                                        mid.push_str("cxHeld = vec4(");
                                        i = p + 1;
                                        cursor = i;
                                        continue;
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        i += 1;
    }
    mid.push_str(&stripped[cursor..]);

    // Pass 2: `FragmentColor\s*\.\s*a\b` -> `cxHeld`
    let b = mid.as_bytes();
    let n = b.len();
    let mut out = String::with_capacity(n);
    cursor = 0;
    i = 0;
    while i < n {
        if (i == 0 || !ac_is_ident_cont(b[i - 1]))
            && ac_starts_with_at(b, i, b"FragmentColor")
            && (i + 13 == n || !ac_is_ident_cont(b[i + 13]))
        {
            let mut p = i + 13;
            while p < n && ac_is_ascii_ws(b[p]) {
                p += 1;
            }
            if p < n && b[p] == b'.' {
                p += 1;
                while p < n && ac_is_ascii_ws(b[p]) {
                    p += 1;
                }
                if p < n && b[p] == b'a' && (p + 1 == n || !ac_is_ident_cont(b[p + 1])) {
                    out.push_str(&mid[cursor..i]);
                    out.push_str("cxHeld");
                    i = p + 1;
                    cursor = i;
                    continue;
                }
            }
        }
        i += 1;
    }
    out.push_str(&mid[cursor..]);
    out
}

/// `ContentStage.AlphaOnly`: true iff `post` touches nothing but alpha, its own locals, and pure GLSL calls.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn is_alpha_only(post: &str) -> bool {
    let held = rewrite_alpha_only_held(post);
    if ac_has_ident(held.as_bytes(), b"FragmentColor") {
        return false;
    }
    let b = held.as_bytes();
    let n = b.len();
    // Collect local variable declarations: `(float|int|uint|bool|vec[234]|mat[234])\s+([A-Za-z_]\w*)`
    let mut locals: BTreeSet<&str> = BTreeSet::new();
    locals.insert("cxHeld");
    let mut i = 0usize;
    while i < n {
        if ac_is_ident_start(b[i]) {
            let ts = i;
            while i < n && ac_is_ident_cont(b[i]) {
                i += 1;
            }
            let tok = &held[ts..i];
            if matches!(
                tok,
                "float"
                    | "int"
                    | "uint"
                    | "bool"
                    | "vec2"
                    | "vec3"
                    | "vec4"
                    | "mat2"
                    | "mat3"
                    | "mat4"
            ) {
                let mut p = i;
                while p < n && ac_is_ascii_ws(b[p]) {
                    p += 1;
                }
                if p > i && p < n && ac_is_ident_start(b[p]) {
                    let ns = p;
                    while p < n && ac_is_ident_cont(b[p]) {
                        p += 1;
                    }
                    locals.insert(&held[ns..p]);
                }
            }
        } else {
            i += 1;
        }
    }
    // Check all assignments (`ident (.w | [...])? [+|-|*|/]?=(?!=)`) target locals,
    // and all calls (`ident(`) are in `PURE_ALPHA_CALLS`.
    i = 0;
    while i < n {
        if ac_is_ident_start(b[i]) {
            let s = i;
            while i < n && ac_is_ident_cont(b[i]) {
                i += 1;
            }
            let name = &held[s..i];
            let mut p = i;
            while p < n && ac_is_ascii_ws(b[p]) {
                p += 1;
            }
            if p < n && b[p] == b'(' {
                if !is_pure_alpha_call(name) {
                    return false;
                }
            } else {
                // Optional `.field` or `[...]`
                let mut q = p;
                if q < n && b[q] == b'.' {
                    q += 1;
                    while q < n && ac_is_ascii_ws(b[q]) {
                        q += 1;
                    }
                    let fs = q;
                    while q < n && ac_is_ident_cont(b[q]) {
                        q += 1;
                    }
                    if q > fs {
                        while q < n && ac_is_ascii_ws(b[q]) {
                            q += 1;
                        }
                    } else {
                        q = p;
                    }
                } else if q < n && b[q] == b'[' {
                    q += 1;
                    while q < n && b[q] != b']' {
                        q += 1;
                    }
                    if q < n && b[q] == b']' {
                        q += 1;
                        while q < n && ac_is_ascii_ws(b[q]) {
                            q += 1;
                        }
                    } else {
                        q = p;
                    }
                }
                if q < n {
                    let is_assign = (b[q] == b'=' && (q + 1 == n || b[q + 1] != b'='))
                        || ((b[q] == b'+' || b[q] == b'-' || b[q] == b'*' || b[q] == b'/')
                            && q + 1 < n
                            && b[q + 1] == b'='
                            && (q + 2 == n || b[q + 2] != b'='));
                    if is_assign && !locals.contains(name) {
                        return false;
                    }
                }
            }
        } else {
            i += 1;
        }
    }
    true
}

/// Extract all top-level function definitions from comment-blanked `blank` (`ContentStage.TopLevelFunctions`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn top_level_functions(blank: &str) -> BTreeMap<String, Vec<FnInfo>> {
    let b = blank.as_bytes();
    let n = b.len();
    let mut map: BTreeMap<String, Vec<FnInfo>> = BTreeMap::new();
    let mut depth = 0usize;
    let mut i = 0usize;
    while i < n {
        let line_start = i;
        let line_depth = depth;
        while i < n && b[i] != b'\n' {
            if b[i] == b'{' {
                depth += 1;
            } else if b[i] == b'}' && depth > 0 {
                depth -= 1;
            }
            i += 1;
        }
        let line_end = i;
        if line_depth == 0 {
            // Try `^[ \t]*(?:(?:lowp|mediump|highp)\s+)?[A-Za-z_]\w*\s+([A-Za-z_]\w*)\s*\(([^)]*)\)\s*\{`
            let mut p = line_start;
            while p < line_end && (b[p] == b' ' || b[p] == b'\t') {
                p += 1;
            }
            if p < line_end && ac_is_ident_start(b[p]) {
                let t0s = p;
                while p < line_end && ac_is_ident_cont(b[p]) {
                    p += 1;
                }
                let t0 = &blank[t0s..p];
                let ws0 = p;
                while p < n && ac_is_ascii_ws(b[p]) {
                    p += 1;
                }
                if p > ws0 {
                    if matches!(t0, "lowp" | "mediump" | "highp") {
                        let t1s = p;
                        while p < n && ac_is_ident_cont(b[p]) {
                            p += 1;
                        }
                        if p > t1s {
                            let ws1 = p;
                            while p < n && ac_is_ascii_ws(b[p]) {
                                p += 1;
                            }
                            if p == ws1 {
                                p = n;
                            }
                        } else {
                            p = n;
                        }
                    }
                    if p < n && ac_is_ident_start(b[p]) {
                        let ns = p;
                        while p < n && ac_is_ident_cont(b[p]) {
                            p += 1;
                        }
                        let name = &blank[ns..p];
                        if name != PRE_FN && !is_keyword(name) {
                            while p < n && ac_is_ascii_ws(b[p]) {
                                p += 1;
                            }
                            if p < n && b[p] == b'(' {
                                let ps_start = p + 1;
                                p = ps_start;
                                while p < n && b[p] != b')' {
                                    p += 1;
                                }
                                if p < n && b[p] == b')' {
                                    let ps_end = p;
                                    p += 1;
                                    while p < n && ac_is_ascii_ws(b[p]) {
                                        p += 1;
                                    }
                                    if p < n && b[p] == b'{' {
                                        if let Some(close) = ac_find_matching_brace(b, p) {
                                            let mut ps = split_top_commas(&blank[ps_start..ps_end]);
                                            if ps.len() == 1
                                                && (ps[0].is_empty() || ps[0] == "void")
                                            {
                                                ps.clear();
                                            }
                                            map.entry(name.to_string()).or_default().push(FnInfo {
                                                params: ps,
                                                body: blank[p + 1..close].to_string(),
                                            });
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        if i < n {
            i += 1;
        }
    }
    map
}

/// Collect all identifiers (excluding `.member`) in `span`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn collect_idents(span: &str) -> BTreeSet<String> {
    let b = span.as_bytes();
    let n = b.len();
    let mut set = BTreeSet::new();
    let mut i = 0usize;
    while i < n {
        if ac_is_ident_start(b[i]) && (i == 0 || (!ac_is_ident_cont(b[i - 1]) && b[i - 1] != b'.'))
        {
            let s = i;
            while i < n && ac_is_ident_cont(b[i]) {
                i += 1;
            }
            set.insert(span[s..i].to_string());
        } else {
            i += 1;
        }
    }
    set
}

/// True iff `span` uses `target` as a non-member identifier.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn uses_target_ident(span: &str, target: &str) -> bool {
    let b = span.as_bytes();
    let t = target.as_bytes();
    let n = b.len();
    let tl = t.len();
    if tl == 0 || tl > n {
        return false;
    }
    let mut i = 0usize;
    while i + tl <= n {
        if (i == 0 || (!ac_is_ident_cont(b[i - 1]) && b[i - 1] != b'.'))
            && ac_starts_with_at(b, i, t)
            && (i + tl == n || !ac_is_ident_cont(b[i + tl]))
        {
            return true;
        }
        i += 1;
    }
    false
}

/// Collect all function call names `ident(` in `span`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn collect_call_names(span: &str) -> Vec<String> {
    let b = span.as_bytes();
    let n = b.len();
    let mut calls = Vec::new();
    let mut i = 0usize;
    while i < n {
        if ac_is_ident_start(b[i]) {
            let s = i;
            while i < n && ac_is_ident_cont(b[i]) {
                i += 1;
            }
            let mut p = i;
            while p < n && ac_is_ascii_ws(b[p]) {
                p += 1;
            }
            if p < n && b[p] == b'(' {
                calls.push(span[s..i].to_string());
            }
        } else {
            i += 1;
        }
    }
    calls
}

/// Iterative worklist computing every function reading global `FragmentColor` directly or transitively
/// (`ContentStage.FragmentReaders`, safe for 6,000+ deep call chains without stack recursion).
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn fragment_readers(fns: &BTreeMap<String, Vec<FnInfo>>) -> BTreeSet<String> {
    let mut readers = BTreeSet::new();
    readers.insert("ApplyStandardShader".to_string());
    readers.insert("SetupStandardShaderInputs".to_string());
    let mut work: Vec<String> = readers.iter().cloned().collect();
    let mut callers: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (name, ovs) in fns {
        for ov in ovs {
            if uses_target_ident(&ov.body, SHADOWED_NAME) && readers.insert(name.clone()) {
                work.push(name.clone());
            }
            for callee in collect_call_names(&ov.body) {
                if is_keyword(&callee) {
                    continue;
                }
                callers.entry(callee).or_default().push(name.clone());
            }
        }
    }
    while let Some(cur) = work.pop() {
        if let Some(up) = callers.get(&cur) {
            for caller in up {
                if readers.insert(caller.clone()) {
                    work.push(caller.clone());
                }
            }
        }
    }
    readers
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn calls_fragment_reader(span: &str, readers: &BTreeSet<String>) -> bool {
    collect_call_names(span)
        .iter()
        .any(|c| readers.contains(c))
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn has_cond_directive(body: &str) -> bool {
    body.split('\n').any(|l| parse_cond_line(l).is_some())
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn parse_top_call(st: &str) -> Option<(String, Vec<String>)> {
    let b = st.as_bytes();
    let n = b.len();
    if n == 0 || !ac_is_ident_start(b[0]) {
        return None;
    }
    let mut p = 0usize;
    while p < n && ac_is_ident_cont(b[p]) {
        p += 1;
    }
    let fn_name = &st[..p];
    if is_keyword(fn_name) {
        return None;
    }
    while p < n && ac_is_ascii_ws(b[p]) {
        p += 1;
    }
    if p >= n || b[p] != b'(' {
        return None;
    }
    let open = p;
    let mut depth = 1usize;
    let mut i = open + 1;
    while i < n && depth > 0 {
        if b[i] == b'(' {
            depth += 1;
        } else if b[i] == b')' {
            depth -= 1;
        }
        i += 1;
    }
    if depth != 0 || st[i..].trim() != ";" {
        return None;
    }
    let inside = st[open + 1..i - 1].trim();
    let args = if inside.is_empty() {
        Vec::new()
    } else {
        split_top_commas(inside)
    };
    Some((fn_name.to_string(), args))
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn parse_out_vec4_param(param: &str) -> Option<String> {
    let s = param.trim();
    let rest = if let Some(r) = s.strip_prefix("inout") {
        r
    } else if let Some(r) = s.strip_prefix("out") {
        r
    } else {
        return None;
    };
    if rest.is_empty() || !ac_is_ascii_ws(rest.as_bytes()[0]) {
        return None;
    }
    let mut rest = rest.trim_start();
    for prec in ["lowp", "mediump", "highp"] {
        if let Some(r) = rest.strip_prefix(prec) {
            if !r.is_empty() && ac_is_ascii_ws(r.as_bytes()[0]) {
                rest = r.trim_start();
                break;
            }
        }
    }
    let rest = rest.strip_prefix("vec4")?;
    if rest.is_empty() || !ac_is_ascii_ws(rest.as_bytes()[0]) {
        return None;
    }
    let name = rest.trim();
    if name.is_empty()
        || !ac_is_ident_start(name.as_bytes()[0])
        || !name.bytes().all(ac_is_ident_cont)
    {
        return None;
    }
    Some(name.to_string())
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn is_opaque_vec4_rhs(rhs: &str) -> bool {
    let b = rhs.as_bytes();
    let n = b.len();
    if !ac_starts_with_at(b, 0, b"vec4") {
        return false;
    }
    let mut p = 4usize;
    while p < n && ac_is_ascii_ws(b[p]) {
        p += 1;
    }
    if p >= n || b[p] != b'(' {
        return false;
    }
    let open = p;
    let mut depth = 1usize;
    let mut i = open + 1;
    while i < n && depth > 0 {
        if b[i] == b'(' {
            depth += 1;
        } else if b[i] == b')' {
            depth -= 1;
        }
        i += 1;
    }
    if depth != 0 || i != n {
        return false;
    }
    ac_is_opener_rhs(b, open + 1) || ac_keeps_alpha(b, open + 1)
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn parse_direct_assign<'a>(st: &'a str, target: &str) -> Option<&'a str> {
    let rest = st.strip_prefix(target)?;
    if !rest.is_empty() && ac_is_ident_cont(rest.as_bytes()[0]) {
        return None;
    }
    let rest = rest.trim_start();
    let rest = rest.strip_prefix('=')?;
    if rest.starts_with('=') {
        return None;
    }
    let body = rest.trim_end().strip_suffix(';')?;
    Some(body.trim())
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn alters_target_alpha(st: &str, target: &str) -> bool {
    let b = st.as_bytes();
    let t = target.as_bytes();
    let n = b.len();
    let tl = t.len();
    if n == 0 || tl == 0 {
        return false;
    }
    // Check swizzle write on `target` carrying `a` or `w`.
    let mut i = 0usize;
    while i + tl <= n {
        if (i == 0 || (!ac_is_ident_cont(b[i - 1]) && b[i - 1] != b'.'))
            && ac_starts_with_at(b, i, t)
            && (i + tl == n || !ac_is_ident_cont(b[i + tl]))
        {
            let mut p = i + tl;
            while p < n && ac_is_ascii_ws(b[p]) {
                p += 1;
            }
            if p < n && b[p] == b'.' {
                p += 1;
                while p < n && ac_is_ascii_ws(b[p]) {
                    p += 1;
                }
                let sw_s = p;
                let mut has_aw = false;
                while p < n && ac_is_swizzle_char(b[p]) {
                    if ac_is_alpha_swizzle_char(b[p]) {
                        has_aw = true;
                    }
                    p += 1;
                }
                if has_aw && p > sw_s && (p == n || !ac_is_ident_cont(b[p])) {
                    while p < n && ac_is_ascii_ws(b[p]) {
                        p += 1;
                    }
                    if p < n {
                        let is_assign = (b[p] == b'=' && (p + 1 == n || b[p + 1] != b'='))
                            || (matches!(b[p], b'+' | b'-' | b'*' | b'/')
                                && p + 1 < n
                                && b[p + 1] == b'='
                                && (p + 2 == n || b[p + 2] != b'='));
                        if is_assign {
                            return true;
                        }
                    }
                }
            }
            i += tl;
        } else {
            i += 1;
        }
    }
    if b[n - 1] != b';' {
        return false;
    }
    // Check assignment `(?<!\.)\b<target>\s*=(?!=)\s*(.+);\s*$`
    i = 0;
    while i + tl <= n {
        if (i == 0 || (!ac_is_ident_cont(b[i - 1]) && b[i - 1] != b'.'))
            && ac_starts_with_at(b, i, t)
            && (i + tl == n || !ac_is_ident_cont(b[i + tl]))
        {
            let mut p = i + tl;
            while p < n && ac_is_ascii_ws(b[p]) {
                p += 1;
            }
            if p < n && b[p] == b'=' && (p + 1 == n || b[p + 1] != b'=') {
                let rhs = st[p + 1..n - 1].trim();
                if !is_opaque_vec4_rhs(rhs) {
                    return true;
                }
            }
            i += tl;
        } else {
            i += 1;
        }
    }
    false
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn overwrites_target(
    body: &str,
    target: &str,
    fns: &BTreeMap<String, Vec<FnInfo>>,
    readers: &BTreeSet<String>,
    is_global_fc: bool,
    cuts_alpha: &mut bool,
) -> bool {
    *cuts_alpha = false;
    if has_cond_directive(body) {
        return false;
    }
    let owned_code = if is_global_fc {
        strip_handoff(body)
    } else {
        body.to_string()
    };
    let stmts = split_statements(owned_code.as_bytes(), 0, owned_code.len());
    let mut written = false;
    for (s, e) in stmts {
        let st = owned_code[s..e].trim();
        if st.is_empty() || st == ";" {
            continue;
        }
        if !written {
            if let Some(rhs) = parse_direct_assign(st, target) {
                if uses_target_ident(rhs, target)
                    || (!is_global_fc && uses_target_ident(rhs, SHADOWED_NAME))
                    || calls_fragment_reader(rhs, readers)
                {
                    return false;
                }
                *cuts_alpha = !is_opaque_vec4_rhs(rhs);
                written = true;
                continue;
            }
            if is_global_fc {
                if let Some((fn_name, args)) = parse_top_call(st) {
                    let mut fc_idx: Option<usize> = None;
                    let mut arg_bad = false;
                    for (idx, a) in args.iter().enumerate() {
                        let at = a.trim();
                        if at == SHADOWED_NAME {
                            if fc_idx.is_some() {
                                arg_bad = true;
                                break;
                            }
                            fc_idx = Some(idx);
                        } else if uses_target_ident(at, SHADOWED_NAME)
                            || calls_fragment_reader(at, readers)
                        {
                            arg_bad = true;
                            break;
                        }
                    }
                    if let Some(fci) = fc_idx {
                        let ovs = match fns.get(&fn_name) {
                            Some(v) if !arg_bad => v,
                            _ => return false,
                        };
                        let mut matched = 0usize;
                        let mut any_cuts = false;
                        for ov in ovs {
                            if ov.params.len() != args.len() {
                                continue;
                            }
                            matched += 1;
                            let pname = match parse_out_vec4_param(&ov.params[fci]) {
                                Some(n) => n,
                                None => return false,
                            };
                            if uses_target_ident(&ov.body, SHADOWED_NAME)
                                || calls_fragment_reader(&ov.body, readers)
                            {
                                return false;
                            }
                            let mut ov_cuts = false;
                            if !overwrites_target(
                                &ov.body,
                                &pname,
                                fns,
                                readers,
                                false,
                                &mut ov_cuts,
                            ) {
                                return false;
                            }
                            any_cuts |= ov_cuts;
                        }
                        if matched == 0 {
                            return false;
                        }
                        *cuts_alpha = any_cuts;
                        written = true;
                        continue;
                    }
                }
            }
            if ac_has_ident(st.as_bytes(), b"return")
                || uses_target_ident(st, target)
                || (!is_global_fc && uses_target_ident(st, SHADOWED_NAME))
                || calls_fragment_reader(st, readers)
            {
                return false;
            }
        } else if alters_target_alpha(st, target) {
            *cuts_alpha = true;
        }
    }
    written
}

/// Find `void CxContentMain()` header in `blank`, returning `(start, end)`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn find_pre_fn_head(blank: &str) -> Option<(usize, usize)> {
    let b = blank.as_bytes();
    let n = b.len();
    let mut i = 0usize;
    while i < n {
        if (i == 0 || !ac_is_ident_cont(b[i - 1])) && ac_starts_with_at(b, i, b"void") {
            let mut p = i + 4;
            let ws0 = p;
            while p < n && ac_is_ascii_ws(b[p]) {
                p += 1;
            }
            if p > ws0
                && ac_starts_with_at(b, p, PRE_FN.as_bytes())
                && (p + PRE_FN.len() == n || !ac_is_ident_cont(b[p + PRE_FN.len()]))
            {
                p += PRE_FN.len();
                while p < n && ac_is_ascii_ws(b[p]) {
                    p += 1;
                }
                if p < n && b[p] == b'(' {
                    p += 1;
                    while p < n && ac_is_ascii_ws(b[p]) {
                        p += 1;
                    }
                    if p < n && b[p] == b')' {
                        return Some((i, p + 1));
                    }
                }
            }
        }
        i += 1;
    }
    None
}

/// Find first `ApplyStandardShader()` in `span`, returning `(start, end_after_paren)`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn find_apply_call_any(span: &str) -> Option<(usize, usize)> {
    let b = span.as_bytes();
    let n = b.len();
    let target = b"ApplyStandardShader";
    let tl = target.len();
    let mut i = 0usize;
    while i + tl <= n {
        if (i == 0 || !ac_is_ident_cont(b[i - 1]))
            && ac_starts_with_at(b, i, target)
            && (i + tl == n || !ac_is_ident_cont(b[i + tl]))
        {
            let mut p = i + tl;
            while p < n && ac_is_ascii_ws(b[p]) {
                p += 1;
            }
            if p < n && b[p] == b'(' {
                p += 1;
                while p < n && ac_is_ascii_ws(b[p]) {
                    p += 1;
                }
                if p < n && b[p] == b')' {
                    return Some((i, p + 1));
                }
            }
            i += tl;
        } else {
            i += 1;
        }
    }
    None
}

/// True iff `stmt` (already trimmed on the right) is exactly `ApplyStandardShader();`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn is_exact_apply_stmt(stmt: &str) -> bool {
    let trimmed = stmt.trim_end();
    if let Some((0, after_paren)) = find_apply_call_any(trimmed) {
        let rest = trimmed[after_paren..].trim_start();
        rest == ";"
    } else {
        false
    }
}

/// Parse a local variable declaration statement anchored at start of `stmt` (`ContentStage.LocalDecl`).
/// Returns `(prefix, type_name, declarator_list, decl_end_len)`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn parse_local_decl<'a>(stmt: &'a str) -> Option<(&'a str, &'a str, &'a str, usize)> {
    let trimmed = stmt.trim_end();
    if !trimmed.ends_with(';') {
        return None;
    }
    let body = &trimmed[..trimmed.len() - 1];
    let b = body.as_bytes();
    let n = b.len();
    let mut p = 0usize;
    // Skip zero or more `(const|lowp|mediump|highp)\s+`
    let mut prefix_end = 0usize;
    loop {
        let s = p;
        while p < n && ac_is_ident_cont(b[p]) {
            p += 1;
        }
        if p == s {
            return None;
        }
        let tok = &body[s..p];
        let ws = p;
        while p < n && ac_is_ascii_ws(b[p]) {
            p += 1;
        }
        if p == ws {
            return None;
        }
        if matches!(tok, "const" | "lowp" | "mediump" | "highp") {
            prefix_end = p;
            continue;
        }
        if is_keyword(tok) || !ac_is_ident_start(tok.as_bytes()[0]) {
            return None;
        }
        // `tok` is the type; rest must begin with an identifier (declarator name) followed by
        // optional `[...]`, then either end, `=`, or `,`.
        let list_start = p;
        if p >= n || !ac_is_ident_start(b[p]) {
            return None;
        }
        while p < n && ac_is_ident_cont(b[p]) {
            p += 1;
        }
        while p < n && ac_is_ascii_ws(b[p]) {
            p += 1;
        }
        if p < n && b[p] == b'[' {
            p += 1;
            while p < n && b[p] != b']' {
                p += 1;
            }
            if p >= n || b[p] != b']' {
                return None;
            }
            p += 1;
            while p < n && ac_is_ascii_ws(b[p]) {
                p += 1;
            }
        }
        if p < n && b[p] != b'=' && b[p] != b',' {
            return None;
        }
        return Some((&body[..prefix_end], tok, &body[list_start..], trimmed.len()));
    }
}

/// Parse one declarator `name [arr] [= init]` (`ContentStage.Declarator`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn parse_declarator(part: &str) -> Option<(String, Option<String>, Option<String>)> {
    let s = part.trim();
    let b = s.as_bytes();
    let n = b.len();
    if n == 0 || !ac_is_ident_start(b[0]) {
        return None;
    }
    let mut p = 0usize;
    while p < n && ac_is_ident_cont(b[p]) {
        p += 1;
    }
    let name = s[..p].to_string();
    while p < n && ac_is_ascii_ws(b[p]) {
        p += 1;
    }
    let arr = if p < n && b[p] == b'[' {
        let a_s = p;
        while p < n && b[p] != b']' {
            p += 1;
        }
        if p >= n {
            return None;
        }
        p += 1;
        let res = Some(s[a_s..p].to_string());
        while p < n && ac_is_ascii_ws(b[p]) {
            p += 1;
        }
        res
    } else {
        None
    };
    let init = if p < n {
        if b[p] != b'=' {
            return None;
        }
        Some(s[p + 1..].trim().to_string())
    } else {
        None
    };
    Some((name, arr, init))
}

/// Split a fragment half's `CxContentMain()` at its top-level `ApplyStandardShader()` call,
/// classifying `Post`, `AlphaPost`, `UnlitPost`, `SetsAlpha`, `Cuts` and hoisting locals shared
/// with the post body (`ContentStage.SplitMain`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn ac_split_main(text: &str, reads_lights: bool, writes_depth: bool) -> SplitMainOut {
    let mut out = SplitMainOut {
        text: text.to_string(),
        ..SplitMainOut::default()
    };
    let blank_bytes = ac_blank_comments(text.as_bytes());
    let blank = match core::str::from_utf8(&blank_bytes) {
        Ok(s) => s,
        Err(_) => return out,
    };
    let (head_start, head_end) = match find_pre_fn_head(blank) {
        Some(h) => h,
        None => return out,
    };
    let open = match blank[head_end..].find('{') {
        Some(off) => head_end + off,
        None => {
            out.refused = Some("its main() has no closing brace".to_string());
            return out;
        }
    };
    let close = match ac_find_matching_brace(&blank_bytes, open) {
        Some(c) => c,
        None => {
            out.refused = Some("its main() has no closing brace".to_string());
            return out;
        }
    };
    let b0 = open + 1;
    let stmts = split_statements(&blank_bytes, b0, close);
    let mut apply: Option<(usize, usize)> = None;
    for &(s, e) in &stmts {
        if is_exact_apply_stmt(&blank[s..e]) {
            apply = Some((s, e));
            break;
        }
    }
    let nested_call = find_apply_call_any(&blank[b0..close]);
    if apply.is_none() {
        if let Some((_, nested_end)) = nested_call {
            if edits_after(blank, b0 + nested_end, close) {
                out.notes.push(
                    "edits its colour after an ApplyStandardShader() it makes inside a block, which under Alloy lands on the surface colour before the lighting"
                        .to_string(),
                );
            }
            return out;
        }
    }
    if let Some((_, apply_end)) = apply {
        if !edits_after(blank, apply_end, close) {
            return out;
        }
    }

    let (post_from, pre_to) = match apply {
        Some((s, e)) => (e, s),
        None => (b0, b0),
    };
    out.post = true;
    out.alpha_post = apply.is_some() && is_alpha_only(&blank[post_from..close]);
    let mut unlit_cuts = false;
    if apply.is_some() && !out.alpha_post && !reads_lights && !writes_depth {
        let fns = top_level_functions(blank);
        let readers = fragment_readers(&fns);
        out.unlit_post = overwrites_target(
            &blank[post_from..close],
            SHADOWED_NAME,
            &fns,
            &readers,
            true,
            &mut unlit_cuts,
        );
    }
    out.sets_alpha =
        out.alpha_post || out.unlit_post || ac_writes_alpha(blank[post_from..close].as_bytes());
    if unlit_cuts {
        out.cuts = true;
    }
    if apply.is_none() {
        out.notes.push(
            "never calls ApplyStandardShader(), so it lights itself: its colour is drawn as it leaves it"
                .to_string(),
        );
    }

    let used = collect_idents(&blank[post_from..close]);
    let mut hoist: Vec<(String, String, Option<String>)> = Vec::new();
    let mut pre = String::new();
    let mut at = b0;
    for &(s, e) in &stmts {
        if e > pre_to {
            break;
        }
        let Some((prefix, ty, decl_list, decl_len)) = parse_local_decl(&blank[s..e]) else {
            continue;
        };
        // Bail out if ANY declarator fails to parse (e.g. multi-dim array `b[2][2]`) so we never
        // silently delete unparsed declarators when rewriting a multi-declarator statement.
        let Some(items) = split_top_commas(decl_list)
            .into_iter()
            .map(|p| parse_declarator(&p))
            .collect::<Option<Vec<_>>>()
        else {
            continue;
        };
        if !items.iter().any(|(name, _, _)| used.contains(name)) {
            continue;
        }
        pre.push_str(&text[at..s]);
        let mut keep: Vec<String> = Vec::new();
        for (name, arr, init) in items {
            if !used.contains(&name) {
                let mut k = name;
                if let Some(a) = arr {
                    k.push_str(&a);
                }
                if let Some(iv) = init {
                    k.push_str(" = ");
                    k.push_str(&iv);
                }
                keep.push(k);
                continue;
            }
            hoist.push((ty.to_string(), name.clone(), arr));
            if let Some(iv) = init {
                pre.push_str("cxHoist_");
                pre.push_str(&name);
                pre.push_str(" = ");
                pre.push_str(&iv);
                pre.push_str("; ");
            }
        }
        if !keep.is_empty() {
            pre.push_str(prefix);
            pre.push_str(ty);
            pre.push(' ');
            pre.push_str(&keep.join(", "));
            pre.push(';');
        }
        at = s + decl_len;
    }
    pre.push_str(&text[at..pre_to]);
    let mut pre_text = pre;
    let mut post_text = text[post_from..close].to_string();
    for (_, name, _) in &hoist {
        let mut hn = String::with_capacity(8 + name.len());
        hn.push_str("cxHoist_");
        hn.push_str(name);
        pre_text = replace_word(&pre_text, name, &hn, true);
        post_text = replace_word(&post_text, name, &hn, true);
    }

    let mut sb = String::with_capacity(text.len() + 256);
    sb.push_str(&text[..head_start]);
    for (ty, name, arr) in &hoist {
        sb.push_str(ty);
        sb.push_str(" cxHoist_");
        sb.push_str(name);
        if let Some(a) = arr {
            sb.push_str(a);
        }
        sb.push_str(";\n");
    }
    sb.push_str("void ");
    sb.push_str(PRE_FN);
    sb.push_str("()\n{");
    sb.push_str(&pre_text);
    sb.push_str("\n}\nvoid ");
    sb.push_str(POST_FN);
    sb.push_str("()\n{");
    sb.push_str(&post_text);
    sb.push_str("\n}");
    sb.push_str(&text[close + 1..]);
    out.text = sb;
    out
}

/// Rewrite GL window depth reads (`texFBDepth`, `gl_FragCoord.z`) for reversed-Z (`VanillaShader.GlDepth`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn ac_gl_depth(text: &str) -> String {
    let b = text.as_bytes();
    let n = b.len();
    let mut out = String::with_capacity(n + 32);
    let mut cursor = 0usize;
    let mut i = 0usize;
    while i < n {
        let left_ok = i == 0 || !ac_is_ident_cont(b[i - 1]);
        if left_ok {
            // Check `(texture2D|texture|textureLod|texelFetch)\s*\(\s*texFBDepth\s*,`
            let fn_match: Option<(usize, &str)> = if ac_starts_with_at(b, i, b"texture2D")
                && (i + 9 == n || !ac_is_ident_cont(b[i + 9]))
            {
                Some((i + 9, "CxGlDepth(texFBDepth,"))
            } else if ac_starts_with_at(b, i, b"textureLod")
                && (i + 10 == n || !ac_is_ident_cont(b[i + 10]))
            {
                Some((i + 10, "CxGlDepthLod(texFBDepth,"))
            } else if ac_starts_with_at(b, i, b"texelFetch")
                && (i + 10 == n || !ac_is_ident_cont(b[i + 10]))
            {
                Some((i + 10, "CxGlDepthFetch(texFBDepth,"))
            } else if ac_starts_with_at(b, i, b"texture")
                && (i + 7 == n || !ac_is_ident_cont(b[i + 7]))
            {
                Some((i + 7, "CxGlDepth(texFBDepth,"))
            } else {
                None
            };
            if let Some((after_fn, repl)) = fn_match {
                let mut p = after_fn;
                while p < n && ac_is_ascii_ws(b[p]) {
                    p += 1;
                }
                if p < n && b[p] == b'(' {
                    p += 1;
                    while p < n && ac_is_ascii_ws(b[p]) {
                        p += 1;
                    }
                    if ac_starts_with_at(b, p, b"texFBDepth")
                        && (p + 10 == n || !ac_is_ident_cont(b[p + 10]))
                    {
                        p += 10;
                        while p < n && ac_is_ascii_ws(b[p]) {
                            p += 1;
                        }
                        if p < n && b[p] == b',' {
                            out.push_str(&text[cursor..i]);
                            out.push_str(repl);
                            i = p + 1;
                            cursor = i;
                            continue;
                        }
                    }
                }
            }
            // Check `gl_FragCoord\s*\.\s*z\b`
            if ac_starts_with_at(b, i, b"gl_FragCoord")
                && (i + 12 == n || !ac_is_ident_cont(b[i + 12]))
            {
                let mut p = i + 12;
                while p < n && ac_is_ascii_ws(b[p]) {
                    p += 1;
                }
                if p < n && b[p] == b'.' {
                    p += 1;
                    while p < n && ac_is_ascii_ws(b[p]) {
                        p += 1;
                    }
                    if p < n && b[p] == b'z' && (p + 1 == n || !ac_is_ident_cont(b[p + 1])) {
                        out.push_str(&text[cursor..i]);
                        out.push_str(GL_FRAG_Z);
                        i = p + 1;
                        cursor = i;
                        continue;
                    }
                }
            }
        }
        i += 1;
    }
    out.push_str(&text[cursor..]);
    out
}

/// Validate that every function defined in `stub` appears as `<name>(` in comment-blanked `text`
/// (`VanillaShader.Validate`). Returns `Some(missing_fn_name)` or `None` when valid.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn ac_validate_stub(text: &str, stub: &str) -> Option<String> {
    let blank_text = ac_blank_comments(text.as_bytes());
    let blank_str = core::str::from_utf8(&blank_text).unwrap_or(text);
    let calls: BTreeSet<String> = collect_call_names(blank_str).into_iter().collect();

    // StubFn: `(?m)^\s*(?:\w+\s+)+(\w+)\s*\([^)]*\)\s*\{`
    for line in stub.split('\n') {
        let b = line.as_bytes();
        let n = b.len();
        let mut p = 0usize;
        while p < n && ac_is_ascii_ws(b[p]) {
            p += 1;
        }
        let mut words: Vec<&str> = Vec::new();
        while p < n && ac_is_ident_cont(b[p]) {
            let s = p;
            while p < n && ac_is_ident_cont(b[p]) {
                p += 1;
            }
            words.push(&line[s..p]);
            let ws = p;
            while p < n && ac_is_ascii_ws(b[p]) {
                p += 1;
            }
            if p < n && b[p] == b'(' {
                break;
            }
            if p == ws {
                words.clear();
                break;
            }
        }
        if words.len() < 2 || p >= n || b[p] != b'(' {
            continue;
        }
        let fn_name = words[words.len() - 1];
        p += 1;
        while p < n && b[p] != b')' {
            p += 1;
        }
        if p >= n || b[p] != b')' {
            continue;
        }
        p += 1;
        while p < n && ac_is_ascii_ws(b[p]) {
            p += 1;
        }
        if p < n && b[p] == b'{' && !calls.contains(fn_name) {
            return Some(fn_name.to_string());
        }
    }
    None
}

/// Extract `#define <name>` macro names in order (deduplicated).
#[cfg_attr(verus_keep_ghost, verifier::external)]
fn extract_own_defines(src: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen = BTreeSet::new();
    for line in src.split('\n') {
        let b = line.as_bytes();
        let n = b.len();
        let mut p = 0usize;
        while p < n && (b[p] == b' ' || b[p] == b'\t') {
            p += 1;
        }
        if p >= n || b[p] != b'#' {
            continue;
        }
        p += 1;
        while p < n && (b[p] == b' ' || b[p] == b'\t') {
            p += 1;
        }
        if !ac_starts_with_at(b, p, b"define") {
            continue;
        }
        p += 6;
        let ws = p;
        while p < n && (b[p] == b' ' || b[p] == b'\t') {
            p += 1;
        }
        if p == ws {
            continue;
        }
        let ns = p;
        while p < n && ac_is_ident_cont(b[p]) {
            p += 1;
        }
        if p > ns {
            let name = line[ns..p].to_string();
            if seen.insert(name.clone()) {
                out.push(name);
            }
        }
    }
    out
}

/// Transform a resolved `$VANILLA-MAIN` shader body (`VanillaShader.MainText` post-include core).
/// Returns `None` if `text` has no `void main([void])`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn ac_main_text_transform(text: &str, stock: &str, env: &str) -> Option<String> {
    if !ac_has_main_fn(text.as_bytes()) {
        return None;
    }
    // 1. Rename first `void main([void])` -> `void CxVanMain()`.
    let b = text.as_bytes();
    let n = b.len();
    let mut renamed = String::with_capacity(n + 32);
    let mut did_rename = false;
    let mut i = 0usize;
    while i < n {
        if !did_rename && (i == 0 || !ac_is_ident_cont(b[i - 1])) && ac_starts_with_at(b, i, b"void")
        {
            let mut k = i + 4;
            let ws0 = k;
            while k < n && ac_is_ascii_ws(b[k]) {
                k += 1;
            }
            if k > ws0 && ac_starts_with_at(b, k, b"main") {
                let mut p = k + 4;
                if p < n && !ac_is_ident_cont(b[p]) {
                    while p < n && ac_is_ascii_ws(b[p]) {
                        p += 1;
                    }
                    if p < n && b[p] == b'(' {
                        p += 1;
                        while p < n && ac_is_ascii_ws(b[p]) {
                            p += 1;
                        }
                        if ac_starts_with_at(b, p, b"void")
                            && (p + 4 == n || !ac_is_ident_cont(b[p + 4]))
                        {
                            p += 4;
                            while p < n && ac_is_ascii_ws(b[p]) {
                                p += 1;
                            }
                        }
                        if p < n && b[p] == b')' {
                            renamed.push_str(&text[..i]);
                            renamed.push_str("void ");
                            renamed.push_str(MAIN_ENTRY);
                            renamed.push_str("()");
                            renamed.push_str(&text[p + 1..]);
                            did_rename = true;
                            break;
                        }
                    }
                }
            }
        }
        i += 1;
    }
    let mut cur = if did_rename {
        renamed
    } else {
        text.to_string()
    };

    // 2. Redirect fragment output to `CxVanOut` (if `env` declares it) or working colour.
    cur = if ac_has_main_out(env.as_bytes()) {
        replace_frag_out(&cur, MAIN_OUT)
    } else {
        ac_to_working_colour(&cur, None)
    };

    // 3. Strip `uniform ... <macro> [= ...];` lines where `<macro>` is defined in `env`,
    //    and strip `#define (fNDCToView|fPixelToDistanceCoeffModifier|fFOV)` lines if defined in `env`.
    let env_defs: BTreeSet<String> = extract_own_defines(env).into_iter().collect();
    let mut env_fov: BTreeSet<String> = BTreeSet::new();
    for name in ["fNDCToView", "fPixelToDistanceCoeffModifier", "fFOV"] {
        if env_defs.contains(name) {
            env_fov.insert(name.to_string());
        }
    }

    let mut filtered = String::with_capacity(cur.len());
    let cur_bytes = cur.as_bytes();
    let cn = cur_bytes.len();
    let mut pos = 0usize;
    while pos < cn {
        let line_start = pos;
        while pos < cn && cur_bytes[pos] != b'\n' {
            pos += 1;
        }
        let line_end = pos;
        let has_nl = pos < cn;
        if has_nl {
            pos += 1;
        }
        let line = &cur[line_start..line_end];
        let trimmed = line.trim_start_matches([' ', '\t']);

        let mut drop_line = false;
        if !env_defs.is_empty() && trimmed.starts_with("uniform") {
            let after_u = &trimmed[7..];
            if !after_u.is_empty() && !ac_is_ident_cont(after_u.as_bytes()[0]) {
                // Find `;` on this line, look before any `=` for the declared identifier.
                if let Some(semi) = after_u.find(';') {
                    let before_semi = &after_u[..semi];
                    let before_eq = match before_semi.find('=') {
                        Some(eq) => &before_semi[..eq],
                        None => before_semi,
                    };
                    let before_eq_trim = before_eq.trim_end_matches([' ', '\t']);
                    let bb = before_eq_trim.as_bytes();
                    let mut ns = bb.len();
                    while ns > 0 && ac_is_ident_cont(bb[ns - 1]) {
                        ns -= 1;
                    }
                    if ns < bb.len() {
                        let decl_name = &before_eq_trim[ns..];
                        if env_defs.contains(decl_name) {
                            drop_line = true;
                        }
                    }
                }
            }
        }
        if !drop_line && !env_fov.is_empty() && trimmed.starts_with('#') {
            let lb = line.as_bytes();
            for fov in &env_fov {
                if range_defines_macro(lb, 0, lb.len(), fov.as_bytes()) {
                    drop_line = true;
                    break;
                }
            }
        }
        if !drop_line {
            filtered.push_str(line);
            if has_nl {
                filtered.push('\n');
            }
        }
    }

    // 4. Bracket with `#undef` for `stock`'s own defines (excluding `env_fov`).
    let own: Vec<String> = extract_own_defines(stock)
        .into_iter()
        .filter(|n| !env_fov.contains(n))
        .collect();
    let mut sb = String::with_capacity(filtered.len() + 512);
    for name in &own {
        sb.push_str("#undef ");
        sb.push_str(name);
        sb.push('\n');
    }
    sb.push_str(&filtered);
    sb.push('\n');
    for name in &own {
        sb.push_str("#undef ");
        sb.push_str(name);
        sb.push('\n');
    }
    Some(sb)
}

/// Extract normalized `layout(...)uniform<block>{...` stripping both `//` and `/* ... */` comments
/// and all whitespace (`Std140.Members`, fixing C# block-comment blindness).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn ac_std140_members(src: &str, block: &str) -> Option<String> {
    if block.is_empty() {
        return None;
    }
    let blank_bytes = ac_blank_comments(src.as_bytes());
    let blank = core::str::from_utf8(&blank_bytes).ok()?;
    let needle = {
        let mut s = String::with_capacity(8 + block.len());
        s.push_str("uniform ");
        s.push_str(block);
        s
    };
    let mut from = 0usize;
    let at = loop {
        let rel = blank[from..].find(&needle)?;
        let idx = from + rel;
        let after = idx + needle.len();
        if after >= blank.len() || !ac_is_ident_cont(blank.as_bytes()[after]) {
            break idx;
        }
        from = idx + 1;
    };
    let start = match blank[..at].rfind('\n') {
        Some(nl) => nl + 1,
        None => 0,
    };
    let end = match blank[at..].find("};") {
        Some(rel) => at + rel,
        None => blank.len(),
    };
    let mut out = String::with_capacity(end - start);
    for ch in blank[start..end].chars() {
        if !ch.is_whitespace() {
            out.push(ch);
        }
    }
    Some(out)
}

/// Extract `u<Upper>*` member names from a normalized `ac_std140_members` body (`Std140.Names`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn ac_std140_member_names(members: &str) -> Vec<String> {
    let mut names = Vec::new();
    let Some(brace) = members.find('{') else {
        return names;
    };
    for m in members[brace + 1..].split(';') {
        if m.is_empty() {
            continue;
        }
        let mb = m.as_bytes();
        let mut u = 0usize;
        while u + 1 < mb.len() && !(mb[u] == b'u' && mb[u + 1].is_ascii_uppercase()) {
            u += 1;
        }
        if u + 1 >= mb.len() {
            continue;
        }
        let end = m.find('[').unwrap_or(m.len());
        if u < end {
            names.push(m[u..end].to_string());
        }
    }
    names
}

/// `RendererContract.PassSafe`: checks `CxPass` declaration matches reference `cx_pass.glsl`,
/// or `src` names none of `uLocalLight`/`uSunVp`/`uAreaAmbient`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn ac_pass_safe(src: &str, ref_cx_pass: &str) -> bool {
    if let Some(got) = ac_std140_members(src, "CxPass") {
        return Some(got) == ac_std140_members(ref_cx_pass, "CxPass");
    }
    let sb = src.as_bytes();
    !ac_has_ident(sb, b"uLocalLight")
        && !ac_has_ident(sb, b"uSunVp")
        && !ac_has_ident(sb, b"uAreaAmbient")
}

/// `RendererContract.BlockSafe`: checks `block` matches `ref_lib`, or (when `embedded` declares
/// `block`) none of its member names appear loose in `src`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn ac_block_safe(embedded: &str, src: &str, block: &str, ref_lib: &str) -> bool {
    let want = ac_std140_members(ref_lib, block);
    if let Some(got) = ac_std140_members(src, block) {
        return Some(got) == want;
    }
    let Some(want_body) = want else {
        return true;
    };
    if ac_std140_members(embedded, block).is_none() {
        return true;
    }
    let sb = src.as_bytes();
    for m in ac_std140_member_names(&want_body) {
        if ac_has_ident(sb, m.as_bytes()) {
            return false;
        }
    }
    true
}

// ===========================================================================
// 7. NaN/Inf-Guarded WorldImpulses Physics Core (`WorldImpulses.cs`)
// ===========================================================================

/// Evaluated shockwave envelope (`WorldImpulses.WaveEnvelope`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct WaveEnvelopeOut {
    pub r_front: f32,
    pub cavity: f32,
    pub crest: f32,
    pub glow: f32,
}

/// Outcome of `imp_blast`, telling C# whether to sample walkmesh reach for a slot.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct BlastOutcome {
    pub action: u8,
    pub slot: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub center: [f32; 3],
    pub reach_max_dist: f32,
}

/// Heavy combat hit wave request emitted by `imp_combat_hit`.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct HeavyWaveReq {
    pub emit_wave: u8,
    pub _pad0: u8,
    pub _pad1: u8,
    pub _pad2: u8,
    pub radius: f32,
    pub strength: f32,
}

/// std140-packed `ImpulseBlock` matching `cx_impulses.glsl` & C# `ImpulseBlock` byte-for-byte.
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct ImpulseBlockRaw {
    pub counts: [i32; 4],
    pub scale: [f32; 4],
    pub wave_pos: [[f32; 4]; IMP_MAX_SLOTS],
    pub wave_param: [[f32; 4]; IMP_MAX_SLOTS],
    pub wave_tint: [[f32; 4]; IMP_MAX_SLOTS],
    pub wave_reach_a: [[f32; 4]; IMP_MAX_SLOTS],
    pub wave_reach_b: [[f32; 4]; IMP_MAX_SLOTS],
    pub prev_wave_pos: [[f32; 4]; IMP_MAX_SLOTS],
    pub prev_wave_param: [[f32; 4]; IMP_MAX_SLOTS],
    pub wake_start: [[f32; 4]; IMP_MAX_SLOTS],
    pub wake_end: [[f32; 4]; IMP_MAX_SLOTS],
    pub wake_tint: [[f32; 4]; IMP_MAX_SLOTS],
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
impl Default for ImpulseBlockRaw {
    fn default() -> Self {
        Self {
            counts: [0; 4],
            scale: [0.0; 4],
            wave_pos: [[0.0; 4]; IMP_MAX_SLOTS],
            wave_param: [[0.0; 4]; IMP_MAX_SLOTS],
            wave_tint: [[0.0; 4]; IMP_MAX_SLOTS],
            wave_reach_a: [[0.0; 4]; IMP_MAX_SLOTS],
            wave_reach_b: [[0.0; 4]; IMP_MAX_SLOTS],
            prev_wave_pos: [[0.0; 4]; IMP_MAX_SLOTS],
            prev_wave_param: [[0.0; 4]; IMP_MAX_SLOTS],
            wake_start: [[0.0; 4]; IMP_MAX_SLOTS],
            wake_end: [[0.0; 4]; IMP_MAX_SLOTS],
            wake_tint: [[0.0; 4]; IMP_MAX_SLOTS],
        }
    }
}

/// Complete fixed-size POD state of `WorldImpulses` (zero heap allocations, hot-path safe).
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct WorldImpulsesCore {
    pub scene: u32,
    pub seq: i32,
    pub births: u32,
    pub prev_wave_count: i32,
    pub frame_managed: u8,
    pub any_waves: u8,
    pub any_wakes: u8,
    pub _pad0: u8,
    pub _pad1: u32,
    pub total_blasts: i64,
    pub total_wakes: i64,
    pub total_combat: i64,

    pub center: [[f32; 3]; IMP_MAX_SLOTS],
    pub target_r: [f32; IMP_MAX_SLOTS],
    pub elapsed: [f32; IMP_MAX_SLOTS],
    pub phase: [f32; IMP_MAX_SLOTS],
    pub glow_scale: [f32; IMP_MAX_SLOTS],
    pub strength: [f32; IMP_MAX_SLOTS],
    pub tint: [[f32; 3]; IMP_MAX_SLOTS],
    pub reach_a: [[f32; 4]; IMP_MAX_SLOTS],
    pub reach_b: [[f32; 4]; IMP_MAX_SLOTS],
    pub source_obj: [u32; IMP_MAX_SLOTS],
    pub source_model: [u32; IMP_MAX_SLOTS],
    pub live: [u8; IMP_MAX_SLOTS],

    pub prev_wave_pos: [[f32; 4]; IMP_MAX_SLOTS],
    pub prev_wave_param: [[f32; 4]; IMP_MAX_SLOTS],

    pub wake_start: [[f32; 3]; IMP_MAX_SLOTS],
    pub wake_end: [[f32; 3]; IMP_MAX_SLOTS],
    pub wake_radius: [f32; IMP_MAX_SLOTS],
    pub wake_age: [f32; IMP_MAX_SLOTS],
    pub wake_life: [f32; IMP_MAX_SLOTS],
    pub wake_crest: [f32; IMP_MAX_SLOTS],
    pub wake_strength: [f32; IMP_MAX_SLOTS],
    pub wake_tint: [[f32; 3]; IMP_MAX_SLOTS],
    pub wake_kind: [u8; IMP_MAX_SLOTS],
    pub wake_live: [u8; IMP_MAX_SLOTS],
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
impl Default for WorldImpulsesCore {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
fn finite3(v: [f32; 3]) -> bool {
    v[0].is_finite() && v[1].is_finite() && v[2].is_finite()
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
fn finite2(v: [f32; 2]) -> bool {
    v[0].is_finite() && v[1].is_finite()
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
fn sanitize_clamp(v: f32, lo: f32, hi: f32, default_val: f32) -> f32 {
    if v.is_finite() {
        clamp_f32(v, lo, hi)
    } else {
        default_val
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
fn linearize_tint(srgb: [f32; 3]) -> [f32; 3] {
    let r = if srgb[0].is_finite() {
        max_f32(srgb[0], 0.0)
    } else {
        0.0
    };
    let g = if srgb[1].is_finite() {
        max_f32(srgb[1], 0.0)
    } else {
        0.0
    };
    let b = if srgb[2].is_finite() {
        max_f32(srgb[2], 0.0)
    } else {
        0.0
    };
    [r * r, g * g, b * b]
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
fn has_finite_tint(srgb: [f32; 3]) -> bool {
    (srgb[0].is_finite() && srgb[0] > 1e-3)
        || (srgb[1].is_finite() && srgb[1] > 1e-3)
        || (srgb[2].is_finite() && srgb[2] > 1e-3)
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn ln_f64_pos(x: f64) -> f64 {
    let bits = x.to_bits();
    let mut e = ((bits >> 52) & 0x7FF) as i32 - 1023;
    let mut m = f64::from_bits((bits & 0x000F_FFFF_FFFF_FFFF) | (1023u64 << 52));
    if m > core::f64::consts::SQRT_2 {
        m *= 0.5;
        e += 1;
    }
    let y = (m - 1.0) / (m + 1.0);
    let y2 = y * y;
    let mut term = y;
    let mut sum = y;
    let mut k = 3.0;
    while k <= 15.0 {
        term *= y2;
        sum += term / k;
        k += 2.0;
    }
    2.0 * sum + (e as f64) * core::f64::consts::LN_2
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn exp_f64_inner(xd: f64) -> f64 {
    if xd > 700.0 {
        return f64::INFINITY;
    }
    if xd < -740.0 {
        return 0.0;
    }
    let kf = xd * core::f64::consts::LOG2_E;
    let k = if kf >= 0.0 {
        (kf + 0.5) as i32
    } else {
        (kf - 0.5) as i32
    };
    let r = xd - (k as f64) * core::f64::consts::LN_2;
    let mut sum = 1.0;
    let mut term = 1.0;
    let mut n = 1i32;
    while n <= 14 {
        term *= r / (n as f64);
        sum += term;
        n += 1;
    }
    if k > -1023 && k < 1024 {
        sum * f64::from_bits(((1023 + k) as u64) << 52)
    } else if k >= 1024 {
        f64::INFINITY
    } else {
        0.0
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn pow_065_f32(u: f32) -> f32 {
    if !u.is_finite() || u <= 0.0 {
        return 0.0;
    }
    if u == 1.0 {
        return 1.0;
    }
    exp_f64_inner(0.65 * ln_f64_pos(u as f64)) as f32
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
fn smooth_step_f32(e0: f32, e1: f32, x: f32) -> f32 {
    let t = clamp_f32((x - e0) / max_f32(e1 - e0, 1e-6), 0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
#[inline]
fn lane8(a: [f32; 4], b: [f32; 4], k: usize) -> f32 {
    match k {
        0 => a[0],
        1 => a[1],
        2 => a[2],
        3 => a[3],
        4 => b[0],
        5 => b[1],
        6 => b[2],
        _ => b[3],
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn sample_reach(a: [f32; 4], b: [f32; 4], dx: f32, dy: f32) -> f32 {
    if dx * dx + dy * dy < 1e-8 {
        return a[0];
    }
    let mut ang = atan2_f32(dy, dx);
    if ang < 0.0 {
        ang += core::f32::consts::TAU;
    }
    let f = ang * (8.0 / core::f32::consts::TAU);
    let fl = floor_f32(f);
    let k0 = ((fl as i32) & 7) as usize;
    let k1 = (k0 + 1) & 7;
    let t = f - fl;
    let r0 = lane8(a, b, k0);
    let r1 = lane8(a, b, k1);
    r0 + (r1 - r0) * t
}

/// Evaluate shockwave front radius, cavity, crest, and glow (`WorldImpulses.WaveEnvelope`),
/// guarding against negative/non-finite inputs so outputs are always finite and non-negative.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn ac_imp_wave_envelope(elapsed: f32, target_r: f32) -> WaveEnvelopeOut {
    let el = if elapsed.is_finite() && elapsed > 0.0 {
        elapsed
    } else {
        0.0
    };
    let tr = if target_r.is_finite() && target_r > 0.01 {
        target_r
    } else {
        IMP_MIN_TARGET_R
    };
    let expand_tau = 0.14 + 0.012 * tr;
    let expand_u = clamp_f32(1.0 - exp_f32(-(el + 0.02) / expand_tau), 0.0, 1.0);
    let coast = 1.0 + 0.14 * (1.0 - exp_f32(-el / 1.4));
    let r_front = tr * (0.06 + 0.94 * pow_065_f32(expand_u)) * coast;

    let ramp_c = 0.45 + 0.55 * clamp_f32(el / 0.035, 0.0, 1.0);
    let refill_tau = 1.25 + 0.07 * tr;
    let cavity = ramp_c * exp_f32(-max_f32(el - 0.85, 0.0) / refill_tau);

    let ramp_r = 0.40 + 0.60 * clamp_f32(el / 0.045, 0.0, 1.0);
    let crest = ramp_r * exp_f32(-el / (1.05 + 0.04 * tr));

    let glow = (0.65 + 0.35 * clamp_f32(el / 0.03, 0.0, 1.0)) * exp_f32(-el / 0.52);
    WaveEnvelopeOut {
        r_front,
        cavity,
        crest,
        glow,
    }
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
fn wave_decay(elapsed: f32, target_r: f32) -> (f32, f32) {
    let el = if elapsed.is_finite() && elapsed > 0.0 {
        elapsed
    } else {
        0.0
    };
    let tr = if target_r.is_finite() && target_r > 0.01 {
        target_r
    } else {
        IMP_MIN_TARGET_R
    };
    let ramp_c = 0.45 + 0.55 * clamp_f32(el / 0.035, 0.0, 1.0);
    let refill_tau = 1.25 + 0.07 * tr;
    let cavity = ramp_c * exp_f32(-max_f32(el - 0.85, 0.0) / refill_tau);

    let ramp_r = 0.40 + 0.60 * clamp_f32(el / 0.045, 0.0, 1.0);
    let crest = ramp_r * exp_f32(-el / (1.05 + 0.04 * tr));
    (cavity, crest)
}

#[cfg_attr(verus_keep_ghost, verifier::external)]
impl WorldImpulsesCore {
    pub const fn new() -> Self {
        Self {
            scene: 0,
            seq: -1,
            births: 0,
            prev_wave_count: 0,
            frame_managed: 0,
            any_waves: 0,
            any_wakes: 0,
            _pad0: 0,
            _pad1: 0,
            total_blasts: 0,
            total_wakes: 0,
            total_combat: 0,
            center: [[0.0; 3]; IMP_MAX_SLOTS],
            target_r: [0.0; IMP_MAX_SLOTS],
            elapsed: [0.0; IMP_MAX_SLOTS],
            phase: [0.0; IMP_MAX_SLOTS],
            glow_scale: [0.0; IMP_MAX_SLOTS],
            strength: [0.0; IMP_MAX_SLOTS],
            tint: [[0.0; 3]; IMP_MAX_SLOTS],
            reach_a: [[0.0; 4]; IMP_MAX_SLOTS],
            reach_b: [[0.0; 4]; IMP_MAX_SLOTS],
            source_obj: [0; IMP_MAX_SLOTS],
            source_model: [0; IMP_MAX_SLOTS],
            live: [0; IMP_MAX_SLOTS],
            prev_wave_pos: [[0.0; 4]; IMP_MAX_SLOTS],
            prev_wave_param: [[0.0; 4]; IMP_MAX_SLOTS],
            wake_start: [[0.0; 3]; IMP_MAX_SLOTS],
            wake_end: [[0.0; 3]; IMP_MAX_SLOTS],
            wake_radius: [0.0; IMP_MAX_SLOTS],
            wake_age: [0.0; IMP_MAX_SLOTS],
            wake_life: [0.0; IMP_MAX_SLOTS],
            wake_crest: [0.0; IMP_MAX_SLOTS],
            wake_strength: [0.0; IMP_MAX_SLOTS],
            wake_tint: [[0.0; 3]; IMP_MAX_SLOTS],
            wake_kind: [0; IMP_MAX_SLOTS],
            wake_live: [0; IMP_MAX_SLOTS],
        }
    }

    pub fn clear_active(&mut self) {
        self.live = [0; IMP_MAX_SLOTS];
        self.wake_live = [0; IMP_MAX_SLOTS];
        self.any_waves = 0;
        self.any_wakes = 0;
        self.prev_wave_count = 0;
    }

    pub fn frame_step(&mut self, enabled: bool, scene: u32, frame: i32, dt: f32) {
        self.frame_managed = 1;
        let act = ac_imp_frame_action(self.scene, self.seq, scene, frame);
        if act == IMP_FRAME_SKIP {
            return;
        }
        if act == IMP_FRAME_CLEAR_AND_STEP {
            self.clear_active();
            self.scene = scene;
        }
        self.seq = frame;
        self.step(enabled, dt);
    }

    /// Advance all live shockwaves & wakes by `dt` seconds (NaN/Inf/non-positive `dt` ignored).
    pub fn step(&mut self, enabled: bool, dt: f32) {
        if !enabled {
            self.clear_active();
            return;
        }
        if !(dt.is_finite() && dt > 0.0) {
            return;
        }
        let mut prev_n = 0usize;
        if self.any_waves != 0 {
            for i in 0..IMP_MAX_SLOTS {
                if self.live[i] == 0 {
                    continue;
                }
                let env = ac_imp_wave_envelope(self.elapsed[i], self.target_r[i]);
                let c = self.center[i];
                self.prev_wave_pos[prev_n] = [c[0], c[1], c[2], env.r_front];
                self.prev_wave_param[prev_n] =
                    [self.target_r[i], env.cavity, env.crest, self.strength[i]];
                prev_n += 1;
            }
        }
        self.prev_wave_count = prev_n as i32;

        if self.any_waves == 0 && self.any_wakes == 0 {
            return;
        }

        if self.any_waves != 0 {
            let mut any = false;
            for i in 0..IMP_MAX_SLOTS {
                if self.live[i] == 0 {
                    continue;
                }
                let el = self.elapsed[i] + dt;
                self.elapsed[i] = el;
                let (cavity, crest) = wave_decay(el, self.target_r[i]);
                if cavity < 0.015 && crest < 0.015 {
                    self.live[i] = 0;
                } else {
                    any = true;
                }
            }
            self.any_waves = u8::from(any);
        }

        if self.any_wakes != 0 {
            let mut any = false;
            for i in 0..IMP_MAX_SLOTS {
                if self.wake_live[i] == 0 {
                    continue;
                }
                let age = self.wake_age[i] + dt;
                if age >= self.wake_life[i] || !age.is_finite() {
                    self.wake_live[i] = 0;
                } else {
                    self.wake_age[i] = age;
                    any = true;
                }
            }
            self.any_wakes = u8::from(any);
        }
    }

    /// Enqueue or coalesce a shockwave (`WorldImpulses.Blast`). Sanitizes NaN/Inf in all parameters.
    #[allow(clippy::too_many_arguments)]
    pub fn blast(
        &mut self,
        enabled: bool,
        at: [f32; 3],
        floor_z: f32,
        radius: f32,
        tint_srgb: [f32; 3],
        glow_scale: f32,
        strength: f32,
        source_obj: u32,
        source_model: u32,
    ) -> BlastOutcome {
        if !enabled
            || !radius.is_finite()
            || radius < IMP_MIN_WAVE_RADIUS
            || !strength.is_finite()
            || strength <= 0.0
            || !finite3(at)
        {
            return BlastOutcome::default();
        }
        let center = if floor_z.is_finite() && abs_f32(at[2] - floor_z) <= 2.5 {
            [at[0], at[1], floor_z]
        } else {
            at
        };
        let target_r = clamp_f32(radius * IMP_WAVE_SCALE, IMP_MIN_TARGET_R, IMP_MAX_TARGET_R);
        let str_val = clamp_f32(strength, 0.05, 2.0);
        let has_tint = has_finite_tint(tint_srgb);
        let linear_tint = if has_tint {
            linearize_tint(tint_srgb)
        } else {
            [0.45, 0.55, 0.72]
        };
        let scale = if has_tint {
            sanitize_clamp(glow_scale, 0.05, 1.5, 0.25)
        } else {
            sanitize_clamp(glow_scale, 0.1, 0.25, 0.25)
        };
        let max_dist = target_r + IMP_OPEN_REACH_PAD;

        for i in 0..IMP_MAX_SLOTS {
            if self.live[i] == 0 || self.elapsed[i] >= IMP_COALESCE_WINDOW {
                continue;
            }
            let c = self.center[i];
            let dx = c[0] - center[0];
            let dy = c[1] - center[1];
            if dx * dx + dy * dy > IMP_COALESCE_XY * IMP_COALESCE_XY
                || abs_f32(c[2] - center[2]) > IMP_COALESCE_Z
            {
                continue;
            }
            let mut expanded = false;
            if target_r > self.target_r[i] {
                self.target_r[i] = target_r;
                self.reach_a[i] = [max_dist; 4];
                self.reach_b[i] = [max_dist; 4];
                expanded = true;
            }
            if str_val > self.strength[i] {
                self.strength[i] = str_val;
            }
            if self.source_obj[i] == 0 && source_obj != 0 {
                self.source_obj[i] = source_obj;
            }
            if self.source_model[i] == 0 && source_model != 0 {
                self.source_model[i] = source_model;
            }
            let old_lum = self.glow_scale[i]
                * (self.tint[i][0] + self.tint[i][1] + self.tint[i][2]);
            let new_lum = scale * (linear_tint[0] + linear_tint[1] + linear_tint[2]);
            if has_tint && (scale > self.glow_scale[i] || new_lum > old_lum) {
                self.tint[i] = linear_tint;
                self.glow_scale[i] = scale;
            }
            return BlastOutcome {
                action: if expanded {
                    IMP_BLAST_COALESCED_EXPANDED
                } else {
                    IMP_BLAST_COALESCED
                },
                slot: i as u8,
                _pad0: 0,
                _pad1: 0,
                center,
                reach_max_dist: max_dist,
            };
        }

        let mut oldest_idx = 0usize;
        let mut oldest_elapsed = -1.0f32;
        for i in 0..IMP_MAX_SLOTS {
            if self.live[i] != 0 && self.elapsed[i] > oldest_elapsed {
                oldest_elapsed = self.elapsed[i];
                oldest_idx = i;
            }
        }
        let slot = ac_imp_pick_wave_slot(&self.live, oldest_idx);
        self.births = self.births.wrapping_add(1);
        let seed = ((slot as u32).wrapping_mul(0x9E37_79B1))
            ^ (self.births.wrapping_mul(0x85EB_CA77));
        self.live[slot] = 1;
        self.center[slot] = center;
        self.target_r[slot] = target_r;
        self.elapsed[slot] = 0.0;
        self.phase[slot] =
            (ac_imp_hash_phase_u24(seed) as f32) * (1.0 / 16_777_216.0) * core::f32::consts::TAU;
        self.glow_scale[slot] = scale;
        self.strength[slot] = str_val;
        self.tint[slot] = linear_tint;
        self.source_obj[slot] = source_obj;
        self.source_model[slot] = source_model;
        self.reach_a[slot] = [max_dist; 4];
        self.reach_b[slot] = [max_dist; 4];
        self.any_waves = 1;
        self.total_blasts = self.total_blasts.saturating_add(1);
        BlastOutcome {
            action: IMP_BLAST_INSERTED,
            slot: slot as u8,
            _pad0: 0,
            _pad1: 0,
            center,
            reach_max_dist: max_dist,
        }
    }

    pub fn set_wave_reach(&mut self, slot: usize, reach_a: [f32; 4], reach_b: [f32; 4]) {
        if slot < IMP_MAX_SLOTS {
            self.reach_a[slot] = reach_a;
            self.reach_b[slot] = reach_b;
        }
    }

    /// Record or coalesce a continuous wake capsule (`WorldImpulses.AddWake`).
    #[allow(clippy::too_many_arguments)]
    pub fn add_wake(
        &mut self,
        enabled: bool,
        was: [f32; 3],
        now: [f32; 3],
        radius: f32,
        life: f32,
        tint_srgb: [f32; 3],
        crest_boost: f32,
        strength: f32,
        kind: u8,
        max_jump: f32,
    ) -> bool {
        if !enabled
            || !finite3(was)
            || !finite3(now)
            || !radius.is_finite()
            || radius <= 0.0
            || !life.is_finite()
            || life <= 0.0
            || !crest_boost.is_finite()
            || !strength.is_finite()
            || strength <= 0.0
            || !max_jump.is_finite()
        {
            return false;
        }
        let sx = now[0] - was[0];
        let sy = now[1] - was[1];
        let step_len = sqrt_f32(sx * sx + sy * sy);
        if !(step_len >= 1e-3 && step_len <= max_jump) {
            return false;
        }
        let has_tint = has_finite_tint(tint_srgb);
        let linear_tint = if has_tint {
            linearize_tint(tint_srgb)
        } else {
            [0.0, 0.0, 0.0]
        };
        let join_dist2 = if kind == WAKE_KIND_PROJECTILE {
            0.9 * 0.9
        } else {
            0.45 * 0.45
        };
        let max_seg_len = if kind == WAKE_KIND_PROJECTILE {
            3.5
        } else {
            1.6
        };

        if kind != WAKE_KIND_COMBAT {
            for i in 0..IMP_MAX_SLOTS {
                if self.wake_live[i] == 0 || self.wake_kind[i] != kind {
                    continue;
                }
                let ex = self.wake_end[i][0] - was[0];
                let ey = self.wake_end[i][1] - was[1];
                let ez = self.wake_end[i][2] - was[2];
                if ex * ex + ey * ey + ez * ez > join_dist2 {
                    continue;
                }
                let gx = now[0] - self.wake_start[i][0];
                let gy = now[1] - self.wake_start[i][1];
                if sqrt_f32(gx * gx + gy * gy) > max_seg_len {
                    continue;
                }
                let px = self.wake_end[i][0] - self.wake_start[i][0];
                let py = self.wake_end[i][1] - self.wake_start[i][1];
                let prev_len = sqrt_f32(px * px + py * py);
                if prev_len > 0.35 {
                    let dot = (px / prev_len) * (sx / step_len) + (py / prev_len) * (sy / step_len);
                    if dot <= 0.65 {
                        continue;
                    }
                }
                self.wake_end[i] = now;
                self.wake_age[i] = 0.0;
                self.wake_life[i] = life;
                self.wake_radius[i] = max_f32(self.wake_radius[i], radius);
                self.wake_crest[i] = max_f32(self.wake_crest[i], crest_boost);
                self.wake_strength[i] = max_f32(self.wake_strength[i], strength);
                if has_tint {
                    self.wake_tint[i] = linear_tint;
                }
                return true;
            }
        }

        let mut oldest_same = -1.0f32;
        let mut oldest_any = -1.0f32;
        let mut oldest_same_idx: i32 = -1;
        let mut oldest_any_idx: usize = 0;
        for i in 0..IMP_MAX_SLOTS {
            if self.wake_live[i] == 0 {
                continue;
            }
            let norm_age = self.wake_age[i] / max_f32(self.wake_life[i], 0.01);
            if norm_age > oldest_any {
                oldest_any = norm_age;
                oldest_any_idx = i;
            }
            if self.wake_kind[i] == kind && norm_age > oldest_same {
                oldest_same = norm_age;
                oldest_same_idx = i as i32;
            }
        }
        let slot = ac_imp_pick_wake_slot(&self.wake_live, oldest_same_idx, oldest_any_idx);
        self.wake_live[slot] = 1;
        self.wake_start[slot] = was;
        self.wake_end[slot] = now;
        self.wake_radius[slot] = radius;
        self.wake_age[slot] = 0.0;
        self.wake_life[slot] = life;
        self.wake_crest[slot] = crest_boost;
        self.wake_strength[slot] = strength;
        self.wake_tint[slot] = linear_tint;
        self.wake_kind[slot] = kind;
        self.any_wakes = 1;
        self.total_wakes = self.total_wakes.saturating_add(1);
        true
    }

    /// Emit combat hit wake + optional heavy-hit wave request (`WorldImpulses.CombatHit`).
    pub fn combat_hit(
        &mut self,
        enabled: bool,
        combat_on: bool,
        at: [f32; 3],
        push_dir: [f32; 2],
        mag: f32,
        max_jump: f32,
    ) -> HeavyWaveReq {
        if !enabled || !combat_on || !mag.is_finite() || mag <= 0.05 || !finite3(at) {
            return HeavyWaveReq::default();
        }
        let clamped = clamp_f32(mag, 0.1, 2.0);
        let dir = if finite2(push_dir) {
            let l2 = push_dir[0] * push_dir[0] + push_dir[1] * push_dir[1];
            if l2 > 1e-6 && l2.is_finite() {
                let inv = 1.0 / sqrt_f32(l2);
                [push_dir[0] * inv, push_dir[1] * inv]
            } else {
                [1.0, 0.0]
            }
        } else {
            [1.0, 0.0]
        };
        let span = 0.6 + 0.7 * min_f32(clamped, 1.5);
        let start = [at[0] - dir[0] * 0.25, at[1] - dir[1] * 0.25, at[2] + 0.75];
        let end = [at[0] + dir[0] * span, at[1] + dir[1] * span, at[2] + 0.75];
        let radius = 0.95 + 0.45 * min_f32(clamped, 1.5);
        let life = 0.35 + 0.25 * min_f32(clamped, 1.5);
        let str_val = min_f32(0.45 + 0.5 * clamped, 1.25);
        self.add_wake(
            enabled,
            start,
            end,
            radius,
            life,
            [0.0; 3],
            0.55,
            str_val,
            WAKE_KIND_COMBAT,
            max_jump,
        );
        self.total_combat = self.total_combat.saturating_add(1);
        if clamped >= IMP_HEAVY_HIT_THRESHOLD {
            HeavyWaveReq {
                emit_wave: 1,
                _pad0: 0,
                _pad1: 0,
                _pad2: 0,
                radius: clamp_f32(1.6 + 1.4 * clamped, IMP_MIN_WAVE_RADIUS, 4.2),
                strength: clamp_f32(0.28 + 0.38 * clamped, 0.25, 0.85),
            }
        } else {
            HeavyWaveReq::default()
        }
    }

    /// Emit weapon swing cleave wake (`WorldImpulses.WeaponSwing`).
    pub fn weapon_swing(
        &mut self,
        enabled: bool,
        combat_on: bool,
        origin: [f32; 3],
        fwd: [f32; 2],
        reach: f32,
        max_jump: f32,
    ) -> bool {
        if !enabled
            || !combat_on
            || !finite3(origin)
            || !finite2(fwd)
            || !reach.is_finite()
            || reach <= 0.0
        {
            return false;
        }
        let l2 = fwd[0] * fwd[0] + fwd[1] * fwd[1];
        if !(l2 >= 1e-6 && l2.is_finite()) {
            return false;
        }
        let inv = 1.0 / sqrt_f32(l2);
        let dir = [fwd[0] * inv, fwd[1] * inv];
        let perp = [-dir[1], dir[0]];
        let mid = [
            origin[0] + dir[0] * (reach * 0.65),
            origin[1] + dir[1] * (reach * 0.65),
            origin[2] + 0.9,
        ];
        let a = [
            mid[0] - perp[0] * (reach * 0.45),
            mid[1] - perp[1] * (reach * 0.45),
            mid[2],
        ];
        let b = [
            mid[0] + perp[0] * (reach * 0.45),
            mid[1] + perp[1] * (reach * 0.45),
            mid[2],
        ];
        let ok = self.add_wake(
            enabled,
            a,
            b,
            0.85,
            0.28,
            [0.0; 3],
            0.35,
            0.42,
            WAKE_KIND_COMBAT,
            max_jump,
        );
        self.total_combat = self.total_combat.saturating_add(1);
        ok
    }

    /// Pack live waves into separate output arrays (`WorldImpulses.PackWaves`).
    pub fn pack_waves(
        &self,
        enabled: bool,
        pos: &mut [[f32; 4]],
        param: &mut [[f32; 4]],
        tint: &mut [[f32; 4]],
        reach_a: &mut [[f32; 4]],
        reach_b: &mut [[f32; 4]],
    ) -> usize {
        if !enabled || self.any_waves == 0 {
            return 0;
        }
        let cap = ac_imp_pack_cap(
            pos.len(),
            param.len(),
            tint.len(),
            reach_a.len(),
            reach_b.len(),
        );
        let mut n = 0usize;
        for i in 0..IMP_MAX_SLOTS {
            if n >= cap {
                break;
            }
            if self.live[i] == 0 {
                continue;
            }
            let env = ac_imp_wave_envelope(self.elapsed[i], self.target_r[i]);
            let c = self.center[i];
            let k = env.glow * 3.0 * self.glow_scale[i];
            pos[n] = [c[0], c[1], c[2], env.r_front];
            param[n] = [self.target_r[i], env.cavity, env.crest, self.phase[i]];
            tint[n] = [
                self.tint[i][0] * k,
                self.tint[i][1] * k,
                self.tint[i][2] * k,
                self.strength[i],
            ];
            reach_a[n] = self.reach_a[i];
            reach_b[n] = self.reach_b[i];
            n += 1;
        }
        n
    }

    /// Pack live wakes into separate output arrays (`WorldImpulses.PackWakes`).
    pub fn pack_wakes(
        &self,
        enabled: bool,
        start: &mut [[f32; 4]],
        end: &mut [[f32; 4]],
        tint: &mut [[f32; 4]],
    ) -> usize {
        if !enabled || self.any_wakes == 0 {
            return 0;
        }
        let cap = ac_imp_pack_cap(start.len(), end.len(), tint.len(), IMP_MAX_SLOTS, IMP_MAX_SLOTS);
        let mut n = 0usize;
        for i in 0..IMP_MAX_SLOTS {
            if n >= cap {
                break;
            }
            if self.wake_live[i] == 0 {
                continue;
            }
            let u = clamp_f32(self.wake_age[i] / max_f32(self.wake_life[i], 0.01), 0.0, 1.0);
            let d = 1.0 - u;
            let sd = sqrt_f32(d);
            let strength = d * sd * self.wake_strength[i];
            let glow_fade = (d * d) * sqrt_f32(sd) * 0.9;
            start[n] = [
                self.wake_start[i][0],
                self.wake_start[i][1],
                self.wake_start[i][2],
                self.wake_radius[i],
            ];
            end[n] = [
                self.wake_end[i][0],
                self.wake_end[i][1],
                self.wake_end[i][2],
                strength,
            ];
            tint[n] = [
                self.wake_tint[i][0] * glow_fade,
                self.wake_tint[i][1] * glow_fade,
                self.wake_tint[i][2] * glow_fade,
                self.wake_crest[i],
            ];
            n += 1;
        }
        n
    }

    /// Pack the complete std140 `ImpulseBlockRaw` (`WorldImpulses.PackBlock`).
    pub fn pack_block(
        &self,
        enabled: bool,
        master_strength: f32,
        grass: f32,
        water: f32,
        weather: f32,
        air_waves_on: bool,
    ) -> ImpulseBlockRaw {
        let mut b = ImpulseBlockRaw::default();
        let master = if enabled && master_strength.is_finite() {
            master_strength
        } else {
            0.0
        };
        if master <= 0.0 {
            return b;
        }
        let wn = self.pack_waves(
            enabled,
            &mut b.wave_pos,
            &mut b.wave_param,
            &mut b.wave_tint,
            &mut b.wave_reach_a,
            &mut b.wave_reach_b,
        );
        let kn = self.pack_wakes(enabled, &mut b.wake_start, &mut b.wake_end, &mut b.wake_tint);
        let pwn = if self.prev_wave_count <= 0 {
            0
        } else if (self.prev_wave_count as usize) > IMP_MAX_SLOTS {
            IMP_MAX_SLOTS
        } else {
            self.prev_wave_count as usize
        };
        for i in 0..pwn {
            b.prev_wave_pos[i] = self.prev_wave_pos[i];
            b.prev_wave_param[i] = self.prev_wave_param[i];
        }
        let flags = i32::from(air_waves_on);
        b.counts = [wn as i32, kn as i32, pwn as i32, flags];
        let g = if grass.is_finite() { grass } else { 0.0 };
        let w = if water.is_finite() { water } else { 0.0 };
        let wx = if weather.is_finite() { weather } else { 0.0 };
        b.scale = [master, master * g, master * w, master * wx];
        b
    }

    /// Evaluate CPU velocity field (`WorldImpulses.SampleField`). NaN/Inf-guarded.
    pub fn sample_field(
        &self,
        at: [f32; 3],
        wave_speed: f32,
        wake_speed: f32,
        include_walkers: bool,
        exclude_obj: u32,
        exclude_model: u32,
    ) -> [f32; 3] {
        if !finite3(at) || !wave_speed.is_finite() || !wake_speed.is_finite() {
            return [0.0, 0.0, 0.0];
        }
        let mut total = [0.0f32; 3];
        if self.any_waves != 0 && wave_speed > 0.0 {
            for i in 0..IMP_MAX_SLOTS {
                if self.live[i] == 0 {
                    continue;
                }
                if exclude_obj != 0 && self.source_obj[i] == exclude_obj {
                    continue;
                }
                if exclude_model != 0 && self.source_model[i] == exclude_model {
                    continue;
                }
                let dx = at[0] - self.center[i][0];
                let dy = at[1] - self.center[i][1];
                let dz = abs_f32(at[2] - self.center[i][2]);
                if dz > 5.5 {
                    continue;
                }
                let r2 = dx * dx + dy * dy;
                let env = ac_imp_wave_envelope(self.elapsed[i], self.target_r[i]);
                let outer = env.r_front + 3.2;
                if r2 >= outer * outer {
                    continue;
                }
                let dist = sqrt_f32(max_f32(r2, 1e-8));
                let max_reach = sample_reach(self.reach_a[i], self.reach_b[i], dx, dy);
                if dist > max_reach + 0.6 {
                    continue;
                }
                let z_gate = 1.0 - smooth_step_f32(2.5, 5.5, dz);
                let wall_gate = 1.0 - smooth_step_f32(max_reach - 0.35, max_reach + 0.55, dist);
                let band_w = max_f32(1.35, env.r_front * 0.28);
                let cd = (dist - env.r_front) / band_w;
                let ring = exp_f32(-cd * cd);
                let inner = if dist < env.r_front {
                    (1.0 - dist / max_f32(env.r_front, 0.25)) * 0.35
                } else {
                    0.0
                };
                let mag = wave_speed
                    * self.strength[i]
                    * z_gate
                    * wall_gate
                    * (env.crest * ring + env.cavity * inner);
                if !mag.is_finite() || mag <= 1e-4 {
                    continue;
                }
                let (dir_x, dir_y) = if dist > 1e-3 {
                    (dx / dist, dy / dist)
                } else {
                    (1.0, 0.0)
                };
                total[0] += dir_x * mag;
                total[1] += dir_y * mag;
                total[2] += mag * (0.28 * ring);
            }
        }
        if self.any_wakes != 0 && wake_speed > 0.0 {
            for i in 0..IMP_MAX_SLOTS {
                if self.wake_live[i] == 0 {
                    continue;
                }
                if !include_walkers && self.wake_kind[i] == WAKE_KIND_WALKER {
                    continue;
                }
                let a = self.wake_start[i];
                let b = self.wake_end[i];
                let r = self.wake_radius[i] + 0.8;
                let min_x = min_f32(a[0], b[0]) - r;
                let max_x = max_f32(a[0], b[0]) + r;
                let min_y = min_f32(a[1], b[1]) - r;
                let max_y = max_f32(a[1], b[1]) + r;
                if at[0] < min_x || at[0] > max_x || at[1] < min_y || at[1] > max_y {
                    continue;
                }
                let ab = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
                let len2 = ab[0] * ab[0] + ab[1] * ab[1] + ab[2] * ab[2];
                let t = if len2 > 1e-6 {
                    let dot =
                        (at[0] - a[0]) * ab[0] + (at[1] - a[1]) * ab[1] + (at[2] - a[2]) * ab[2];
                    clamp_f32(dot / len2, 0.0, 1.0)
                } else {
                    1.0
                };
                let off = [
                    at[0] - (a[0] + ab[0] * t),
                    at[1] - (a[1] + ab[1] * t),
                    at[2] - (a[2] + ab[2] * t),
                ];
                let d2 = off[0] * off[0] + off[1] * off[1] + off[2] * off[2];
                if d2 >= r * r {
                    continue;
                }
                let u = clamp_f32(self.wake_age[i] / max_f32(self.wake_life[i], 0.01), 0.0, 1.0);
                let age_fade = (1.0 - u) * sqrt_f32(1.0 - u);
                let dist = sqrt_f32(max_f32(d2, 1e-8));
                let fall = 1.0 - dist / r;
                let mag = wake_speed * self.wake_strength[i] * age_fade * fall * fall;
                if !mag.is_finite() {
                    continue;
                }
                let radial = if dist > 1e-3 {
                    [off[0] / dist, off[1] / dist, off[2] / dist]
                } else {
                    [0.0, 0.0, 1.0]
                };
                let along = if len2 > 1e-6 {
                    let inv = 1.0 / sqrt_f32(len2);
                    [ab[0] * inv, ab[1] * inv, ab[2] * inv]
                } else {
                    [0.0, 0.0, 0.0]
                };
                total[0] += (radial[0] * 0.65 + along[0] * 0.55) * mag;
                total[1] += (radial[1] * 0.65 + along[1] * 0.55) * mag;
                total[2] += (radial[2] * 0.65 + along[2] * 0.55 + 0.15) * mag;
            }
        }
        total
    }

    /// Ambient Air wind-gust availability at world XY (`WorldImpulses.GustMaskAt`). NaN-guarded.
    pub fn gust_mask_at(&self, enabled: bool, master_strength: f32, xy: [f32; 2]) -> f32 {
        if !enabled
            || !master_strength.is_finite()
            || master_strength <= 0.0
            || !finite2(xy)
            || (self.any_waves == 0 && self.any_wakes == 0)
        {
            return 1.0;
        }
        let mut keep = 1.0f32;
        let master = clamp_f32(master_strength, 0.0, 2.0);
        if self.any_waves != 0 {
            for i in 0..IMP_MAX_SLOTS {
                if self.live[i] == 0 {
                    continue;
                }
                let c = self.center[i];
                let env = ac_imp_wave_envelope(self.elapsed[i], self.target_r[i]);
                let zone = max_f32(env.r_front, self.target_r[i]) + 3.5;
                let dx = xy[0] - c[0];
                let dy = xy[1] - c[1];
                let d2 = dx * dx + dy * dy;
                if d2 >= zone * zone {
                    continue;
                }
                let dist = sqrt_f32(d2);
                let spatial = 1.0 - smooth_step_f32(zone * 0.55, zone, dist);
                let active = clamp_f32(
                    max_f32(env.cavity, env.crest) * self.strength[i] * master * 1.6,
                    0.0,
                    1.0,
                );
                keep *= 1.0 - spatial * active;
                if keep <= 1e-3 {
                    return 0.0;
                }
            }
        }
        if self.any_wakes != 0 {
            for i in 0..IMP_MAX_SLOTS {
                if self.wake_live[i] == 0 || self.wake_kind[i] == WAKE_KIND_WALKER {
                    continue;
                }
                let a = self.wake_start[i];
                let b = self.wake_end[i];
                let zone = self.wake_radius[i] + 2.5;
                let abx = b[0] - a[0];
                let aby = b[1] - a[1];
                let len2 = abx * abx + aby * aby;
                let t = if len2 > 1e-6 {
                    clamp_f32(((xy[0] - a[0]) * abx + (xy[1] - a[1]) * aby) / len2, 0.0, 1.0)
                } else {
                    1.0
                };
                let dx = xy[0] - (a[0] + abx * t);
                let dy = xy[1] - (a[1] + aby * t);
                let d2 = dx * dx + dy * dy;
                if d2 >= zone * zone {
                    continue;
                }
                let dist = sqrt_f32(d2);
                let u = clamp_f32(self.wake_age[i] / max_f32(self.wake_life[i], 0.01), 0.0, 1.0);
                let fade = (1.0 - u) * sqrt_f32(1.0 - u);
                let spatial = 1.0 - smooth_step_f32(zone * 0.45, zone, dist);
                let active = clamp_f32(fade * self.wake_strength[i] * master * 1.4, 0.0, 1.0);
                keep *= 1.0 - spatial * active;
                if keep <= 1e-3 {
                    return 0.0;
                }
            }
        }
        keep
    }
}

// ===========================================================================
// Verus Symbolic Proof Checks
// ===========================================================================

#[cfg(verus_keep_ghost)]
verus! {
    pub fn prove_content_verdict_and_pass_order_invariants() {
        // Non-existent pair is always plain and unsettled.
        let missing = ContentPairFlags {
            exists: 0,
            failed: 0,
            plain: 0,
            vs_stock: 0,
            cuts: 1,
            sets_alpha: 1,
            moves: 1,
            writes_depth: 1,
            water_wanted: 1,
            blend_wanted: 1,
            reads_plt: 1,
            no_keyhole: 1,
            facts_read: 1,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
            fwd: CONTENT_VK_READY,
            def: CONTENT_VK_READY,
        };
        let mv = ac_content_pair_verdict(missing);
        assert(mv.is_plain == 1);
        assert(mv.settled == 0);
        assert(mv.has_deferred == 0);
        assert(mv.is_forward_only == 0);

        // Twin mask never sets deferred when forward_only is true.
        let m1 = ac_content_twin_mask(true, true, true);
        assert(m1 == 14u8);

        // Epoch bump is strictly positive even at negative or max inputs.
        let eb_neg = ac_epoch_bump(-5i32);
        let eb_zero = ac_epoch_bump(0i32);
        let eb_max = ac_epoch_bump(i32::MAX);
        assert(eb_neg == 1i32);
        assert(eb_zero == 1i32);
        assert(eb_max == i32::MAX);

        // Zero area_epoch always fails pass order validation.
        let ids: [u8; 2] = [PASS_EMITSIM, PASS_PARTICLES];
        let rev: [u8; 2] = [PASS_REVOKE_EXPLICIT, PASS_REVOKE_EXPLICIT];
        let bad = ac_validate_pass_order(ids.as_slice(), rev.as_slice(), 0);
        assert(bad.code == PASS_ORDER_AREA_EPOCH_ZERO);
    }
}

// ===========================================================================
// Unit Tests (including adversarial & fixture parity tests)
// ===========================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    #[test]
    fn blank_comments_preserves_length_newlines_and_handles_unclosed_and_nul() {
        let src = b"a /* b\nc */ d // e\nf /* unclosed \0 tail";
        let blank = ac_blank_comments(src);
        assert_eq!(blank.len(), src.len());
        for (i, &b) in src.iter().enumerate() {
            if b == b'\n' {
                assert_eq!(blank[i], b'\n');
            }
        }
        assert!(blank.ends_with(b"            "));
        // Unclosed comment in strip_to_space collapses to one space in linear time.
        let s = ac_strip_comments_to_space("a /* b */ c // d\ne /* f");
        assert_eq!(s, "a   c  \ne  ");
    }

    #[test]
    fn parse_build_version_handles_valid_malformed_and_overflow() {
        assert_eq!(
            ac_parse_build_version(b"8193.37-17"),
            BuildVersion {
                version: 8193,
                revision: 37
            }
        );
        assert_eq!(
            ac_parse_build_version(b"99999999999.1"),
            BuildVersion {
                version: 0,
                revision: 0
            }
        );
        assert_eq!(
            ac_parse_build_version(b"8193."),
            BuildVersion {
                version: 0,
                revision: 0
            }
        );
        assert_eq!(
            ac_parse_build_version(b""),
            BuildVersion {
                version: 0,
                revision: 0
            }
        );
    }

    #[test]
    fn keyholing_and_map_slot_bits_match_fixtures() {
        assert_eq!(ac_keyholing_value(b"#define KEYHOLING 0\n"), 0);
        assert_eq!(ac_keyholing_value(b"#define KEYHOLING 99999999999\n"), i32::MAX);
        assert_eq!(ac_keyholing_value(b"void main() {}"), -1);
        assert_eq!(
            ac_map_slot_bits(b"#define NORMAL_MAP 1\n#define SPECULAR_MAP 1\n"),
            MAP_BIT_NORMAL | MAP_BIT_SPEC
        );
        assert_eq!(
            ac_map_slot_bits(b"#define NORMAL_MAP 1\n#define NORMAL_MAP 0\n"),
            0
        );
    }

    #[test]
    fn writes_alpha_and_keeps_alpha_survive_hostile_inputs() {
        let open = b"gl_FragColor = vec4(0.0, 0.0,";
        let at = open.len() - 9; // after `vec4(`
        assert!(!ac_keeps_alpha(open, at));
        let mut long_swizzle = b"FragmentColor.".to_vec();
        long_swizzle.extend(core::iter::repeat_n(b'a', 1 << 16));
        assert!(!ac_writes_alpha(&long_swizzle));
        assert!(ac_writes_alpha(b"FragmentColor . ar *= x;"));
        assert!(!ac_writes_alpha(b"FragmentColor.a == 1.0"));
        assert!(!ac_writes_alpha(b"gl_FragColor.xyz = v;"));
        assert!(!ac_writes_alpha(b"FragmentColor = vec4(1.0);"));
        assert!(!ac_writes_alpha(b"gl_FragColor = vec4(col, FragmentColor.a);"));
        assert!(ac_writes_alpha(b"gl_FragColor = vec4(FragmentColor.rgb, 0.5);"));
    }

    #[test]
    fn alloy_branch_and_stage_branch_match_selfcheck_fixtures() {
        let nest = "a\n#ifndef CX_ALLOY\n#ifdef CX_ALLOY\nb\n#else\nc\n#endif\n#if X\nd\n#endif\n#else\ne\n#ifndef CX_ALLOY\nf\n#elif Y\ng\n#else\nh\n#endif\n#endif\ni";
        let kept = "a\n\n\n\n\n\n\n\n\n\n\ne\n\n\n#if Y\ng\n#else\nh\n#endif\n\ni";
        assert_eq!(ac_alloy_branch(nest, CX_DEF_ALLOY | CX_DEF_SELFILLUM), kept);
        assert_eq!(
            ac_alloy_branch("#if defined(CX_ALLOY) && FOO\nx\n#endif\n", CX_DEF_ALLOY),
            "#if defined(CX_ALLOY) && FOO\nx\n#endif\n"
        );
        assert_eq!(
            ac_alloy_branch("#ifdef CX_ALLOY\nx\n", CX_DEF_ALLOY),
            "#ifdef CX_ALLOY\nx\n"
        );
        // Bug fix verification: `#elif defined(CX_ALLOY)` after `#ifndef CX_ALLOY` settles cleanly.
        assert_eq!(
            ac_alloy_branch("#ifndef CX_ALLOY\nold\n#elif defined(CX_ALLOY)\nnew\n#endif", CX_DEF_ALLOY),
            "\n\n\nnew\n"
        );
        // StageBranch dual-stage include.
        let dual = "#if SHADER_TYPE == 1\nvs_code\n#else\nfs_code\n#endif";
        assert_eq!(ac_stage_branch(dual, false), "\nvs_code\n\n\n");
        assert_eq!(ac_stage_branch(dual, true), "\n\n\nfs_code\n");
    }

    #[test]
    fn stock_shaped_matches_stock_vs_and_fs() {
        let stock_vs = "// header\n#define SHADER_TYPE 1\n#define NORMAL_MAP 1\n#include \"inc_standard\"\nvoid main ()\n{\n    ApplyStandardShader();\n}\n";
        let stock_fs = "#define SHADER_TYPE 2\n#define NORMAL_MAP 1\n#include \"inc_standard\"\nvoid main ()\n{\n    FragmentColor = vec4(1.0);\n    SetupStandardShaderInputs();\n    ApplyStandardShader();\n    gl_FragColor = FragmentColor;\n}\n";
        assert!(ac_stock_shaped(stock_vs, false));
        assert!(ac_stock_shaped(stock_fs, true));
        assert!(!ac_stock_shaped(
            &stock_fs.replace("inc_standard", "my_inc"),
            true
        ));
        assert!(!ac_stock_shaped(
            &stock_fs.replace("ApplyStandardShader();", "ApplyStandardShader();\n    FragmentColor.r = 1.0;"),
            true
        ));
    }

    #[test]
    fn unshadow_matches_approved_examples_e5_to_e13() {
        // E5 local
        let e5 = "void main()\n{\n    vec4 FragmentColor = vec4(0.25, 0.5, 0.75, 1.0);\n    gl_FragColor = FragmentColor;\n}\n";
        let r5 = ac_to_working_colour(e5, None);
        assert!(r5.contains("vec4 cxOwnFragmentColor = vec4(0.25, 0.5, 0.75, 1.0);"));
        assert!(r5.contains("FragmentColor = cxOwnFragmentColor;"));

        // E6 param
        let e6 = "void Hand(vec4 FragmentColor)\n{\n    gl_FragColor = FragmentColor;\n}\n";
        let r6 = ac_to_working_colour(e6, None);
        assert!(r6.contains("void Hand(vec4 cxOwnFragmentColor)"));
        assert!(r6.contains("FragmentColor = cxOwnFragmentColor;"));

        // E8 unbalanced braces
        let e8 = "void main()\n{\n    vec4 FragmentColor = vec4(1.0);\n}\n}\n";
        assert_eq!(ac_unshadow(e8), e8);

        // E9 struct member untouched
        let e9 = "struct Layer { vec4 FragmentColor; float w; };\nvoid main() { Layer l; gl_FragColor = l.FragmentColor; }\n";
        let r9 = ac_to_working_colour(e9, None);
        assert!(r9.contains("struct Layer { vec4 FragmentColor; float w; };"));
        assert!(r9.contains("FragmentColor = l.FragmentColor;"));

        // E10 multi-declarator
        let e10 = "void main()\n{\n    vec4 tint = vec4(1.0), FragmentColor = vec4(0.25);\n    gl_FragColor = FragmentColor * tint;\n}\n";
        let r10 = ac_to_working_colour(e10, None);
        assert!(r10.contains("vec4 tint = vec4(1.0), cxOwnFragmentColor = vec4(0.25);"));
        assert!(r10.contains("FragmentColor = cxOwnFragmentColor * tint;"));

        // E11 initializer reads global
        let e11 = "void main()\n{\n    vec4 FragmentColor = FragmentColor * vec4(1.1);\n    gl_FragColor = FragmentColor;\n}\n";
        let r11 = ac_to_working_colour(e11, None);
        assert!(r11.contains("vec4 cxOwnFragmentColor = FragmentColor * vec4(1.1);"));
        assert!(r11.contains("FragmentColor = cxOwnFragmentColor;"));

        // E12 call argument untouched
        let e12 = "void main()\n{\n    vec4 c = mix(vec4(0.0), FragmentColor, 0.5);\n    gl_FragColor = c;\n}\n";
        let r12 = ac_to_working_colour(e12, None);
        assert!(!r12.contains(SHADOW_NAME));

        // E13 struct member read into local FragmentColor
        let e13 = "struct Layer { vec4 FragmentColor; };\nvoid main()\n{\n    Layer l;\n    vec4 FragmentColor = l.FragmentColor;\n    gl_FragColor = FragmentColor;\n}\n";
        let r13 = ac_to_working_colour(e13, None);
        assert!(r13.contains("vec4 cxOwnFragmentColor = l.FragmentColor;"));
        assert!(r13.contains("FragmentColor = cxOwnFragmentColor;"));
    }

    #[test]
    fn split_main_handles_post_hoist_alpha_unlit_and_deep_call_chain() {
        // Post hoist
        let post_src = "void CxContentMain()\n{\n    FragmentColor = vec4(1.0);\n    SetupStandardShaderInputs();\n    float glow = 0.5, other = 1.0;\n    FragmentColor.rgb *= other;\n    ApplyStandardShader();\n    FragmentColor.rgb += vec3(glow);\n    FragmentColor = FragmentColor;\n}\n";
        let r = ac_split_main(post_src, true, false);
        assert!(r.refused.is_none());
        assert!(r.post && !r.alpha_post && !r.unlit_post);
        assert!(r.text.contains("float cxHoist_glow;"));
        assert!(r.text.contains("cxHoist_glow = 0.5;"));
        assert!(r.text.contains("float other = 1.0;"));
        assert!(r.text.contains("FragmentColor.rgb += vec3(cxHoist_glow);"));

        // Alpha-only post
        let alpha_src = "void CxContentMain()\n{\n    ApplyStandardShader();\n    FragmentColor = vec4(FragmentColor.rgb, 0.5);\n}\n";
        let ra = ac_split_main(alpha_src, false, false);
        assert!(ra.post && ra.alpha_post && ra.sets_alpha && !ra.unlit_post);

        // Unlit inout helper overwrite
        let unlit_src = "void mainImage(inout vec4 fragColor)\n{\n    fragColor = vec4(vec3(0.5), 1.0);\n}\nvoid CxContentMain()\n{\n    ApplyStandardShader();\n    mainImage(FragmentColor);\n    FragmentColor = FragmentColor;\n}\n";
        let ru = ac_split_main(unlit_src, false, false);
        assert!(ru.post && !ru.alpha_post && ru.unlit_post && ru.sets_alpha && !ru.cuts);

        // Unlit with non-1.0 alpha marks cuts
        let cut_src = "void Paint(out vec4 fragColor) { fragColor = vec4(1.0, 0.2, 0.8, fFade); }\nvoid CxContentMain()\n{\n    ApplyStandardShader();\n    Paint(FragmentColor);\n}\n";
        let rc = ac_split_main(cut_src, false, false);
        assert!(rc.post && rc.unlit_post && rc.sets_alpha && rc.cuts);

        // 200-deep call chain iterative worklist
        let mut chain_read = String::from("float c200() { return FragmentColor.r; }\n");
        let mut chain_own = String::from("float c200() { return 0.5; }\n");
        for i in (0..200).rev() {
            let line = alloc::format!("float c{}() {{ return c{}(); }}\n", i, i + 1);
            chain_read.push_str(&line);
            chain_own.push_str(&line);
        }
        let main_tail = "void CxContentMain()\n{\n    ApplyStandardShader();\n    FragmentColor = vec4(c0());\n}\n";
        chain_read.push_str(main_tail);
        chain_own.push_str(main_tail);
        assert!(!ac_split_main(&chain_read, false, false).unlit_post);
        assert!(ac_split_main(&chain_own, false, false).unlit_post);

        // Whole stage without ApplyStandardShader
        let whole_src = "void CxContentMain()\n{\n    FragmentColor = vec4(1.0, 0.0, 0.0, 1.0);\n}\n";
        let rw = ac_split_main(whole_src, false, false);
        assert!(rw.post && !rw.cuts && !rw.sets_alpha);
        assert!(rw.text.contains("void CxContentMain()\n{\n}"));

        // Unclosed main refuses gracefully
        let bad = "void CxContentMain() { float x = 1.0;";
        assert!(ac_split_main(bad, false, false).refused.is_some());
    }

    #[test]
    fn splice_marker_fixes_same_line_end_and_crlf_bugs() {
        // Same-line END must not produce end_at < eol + 1 (C# threw ArgumentOutOfRangeException).
        let hostile = b"// $VANILLA foo // $VANILLA-END\nstub\n";
        let sp = ac_parse_splice_marker(hostile, 0);
        assert_eq!(sp.kind, SPLICE_KIND_BEGIN);
        assert_eq!(sp.has_end, 0);

        // CRLF line endings trim `\r` off resref/partner cleanly.
        let crlf = b"head\r\n// $VANILLA-CONTENT fs_a vs_b\r\nstub\r\n// $VANILLA-END\r\n";
        let sp2 = ac_parse_splice_marker(crlf, 0);
        assert_eq!(sp2.kind, SPLICE_KIND_CONTENT);
        assert_eq!(sp2.has_end, 1);
        assert_eq!(
            &crlf[sp2.resref_start as usize..(sp2.resref_start + sp2.resref_len) as usize],
            b"fs_a"
        );
        assert_eq!(
            &crlf[sp2.partner_start as usize..(sp2.partner_start + sp2.partner_len) as usize],
            b"vs_b"
        );
    }

    #[test]
    fn world_impulses_nan_guards_coalesce_evict_and_expire() {
        let mut core = WorldImpulsesCore::new();
        // NaN/Inf inputs dropped cleanly.
        assert_eq!(
            core.blast(true, [0.0; 3], f32::NAN, f32::NAN, [0.0; 3], 1.0, 1.0, 0, 0)
                .action,
            IMP_BLAST_IGNORED
        );
        assert_eq!(
            core.blast(
                true,
                [f32::INFINITY, 0.0, 0.0],
                f32::NAN,
                6.0,
                [0.0; 3],
                1.0,
                1.0,
                0,
                0
            )
            .action,
            IMP_BLAST_IGNORED
        );
        // NaN glowScale and tint channel sanitized instead of poisoning ring!
        let b0 = core.blast(
            true,
            [0.0, 0.0, 0.0],
            f32::NAN,
            6.0,
            [1.0, f32::NAN, 0.2],
            f32::NAN,
            1.0,
            0x42,
            ac_imp_model_hash(b"VFX_ICE"),
        );
        assert_eq!(b0.action, IMP_BLAST_INSERTED);
        let blk = core.pack_block(true, 1.0, 1.0, 1.0, 1.0, false);
        assert_eq!(blk.counts[0], 1);
        assert!(blk.wave_tint[0][0].is_finite() && blk.wave_tint[0][1].is_finite());

        // Step(NaN) must not corrupt active wave into zombie.
        core.step(true, f32::NAN);
        assert_eq!(ac_imp_count_live(&core.live), 1);
        assert_eq!(core.elapsed[0], 0.0);

        // Monotonic expansion and previous-frame snapshot.
        let r0 = blk.wave_pos[0][3];
        core.step(true, 0.12);
        let blk1 = core.pack_block(true, 1.0, 1.0, 1.0, 1.0, false);
        assert_eq!(blk1.counts[2], 1);
        assert!((blk1.prev_wave_pos[0][3] - r0).abs() < 1e-4);
        assert!(blk1.wave_pos[0][3] > r0);

        // Source self-exclusion + NaN query guard.
        let near = [blk1.wave_pos[0][3], 0.0, 0.5];
        let v_self = core.sample_field(near, 9.5, 4.5, true, 0x42, 0);
        assert_eq!(v_self, [0.0, 0.0, 0.0]);
        let v_other = core.sample_field(near, 9.5, 4.5, true, 0x99, 0);
        assert!(v_other[0] > 0.5);
        assert_eq!(
            core.sample_field([f32::NAN, 0.0, 0.0], 9.5, 4.5, true, 0, 0),
            [0.0, 0.0, 0.0]
        );
        assert_eq!(core.gust_mask_at(true, 1.0, [f32::NAN, 0.0]), 1.0);
        assert!(core.gust_mask_at(true, 1.0, [blk1.wave_pos[0][3] * 0.5, 0.0]) < 0.25);

        // Ring eviction caps at IMP_MAX_SLOTS (8).
        for i in 0..12 {
            core.blast(
                true,
                [-60.0 + (i as f32) * 12.0, 0.0, 0.0],
                f32::NAN,
                5.0,
                [0.0; 3],
                0.25,
                1.0,
                0,
                0,
            );
        }
        assert_eq!(ac_imp_count_live(&core.live), IMP_MAX_SLOTS as u32);

        // Expiry after 10 seconds clears all waves cleanly.
        for _ in 0..40 {
            core.step(true, 0.25);
        }
        assert_eq!(ac_imp_count_live(&core.live), 0);
    }

    #[test]
    fn renderer_contract_and_pass_order_validation() {
        // RecordSafe ignores comments and non-matching types like dmat4/ivec4.
        let ok_rec = b"struct CxDraw { /* mat4 fake; */ mat4 model; vec4 rot; ivec4 extra; };";
        assert!(ac_record_safe(ok_rec, b"CxDraw", 20));
        assert!(!ac_record_safe(ok_rec, b"CxDraw", 72));
        assert!(ac_record_safe(b"void main() {}", b"CxDraw", 72));

        // Std140 members strips block comments cleanly.
        let blk = "layout(std140, binding = 0) uniform CxPass {\n /* comment */ vec4 uLocalLight[64];\n};";
        assert_eq!(
            ac_std140_members(blk, "CxPass").as_deref(),
            Some("layout(std140,binding=0)uniformCxPass{vec4uLocalLight[64];")
        );

        // SlotSafe via vk_glsl_core::glsl_scan_opaques.
        assert!(ac_slot_safe(
            b"uniform sampler2D uA, uSrc;\nvoid main() {}",
            &[b"uSrc"]
        ));
        assert!(!ac_slot_safe(
            b"/* uniform sampler2D uSrc; */\nvoid main() {}",
            &[b"uSrc"]
        ));
        assert!(!ac_slot_safe(
            b"layout(binding = 0, rgba8) uniform image2D uSrc;\nvoid main() {}",
            &[b"uSrc"]
        ));

        // Canonical 49-pass order passes validation.
        let mut ids = Vec::with_capacity(PASS_COUNT);
        let mut revs = Vec::with_capacity(PASS_COUNT);
        for i in 0..PASS_COUNT {
            ids.push(i as u8);
            revs.push(PASS_REVOKE_EXPLICIT);
        }
        assert_eq!(ac_validate_pass_order(&ids, &revs, 1).code, PASS_ORDER_OK);
        // Swapping particles ahead of emitsim fails dependency check.
        ids.swap(PASS_EMITSIM as usize, PASS_PARTICLES as usize);
        assert_eq!(
            ac_validate_pass_order(&ids, &revs, 1).code,
            PASS_ORDER_BAD_DEPENDENCY
        );
        // Missing revoke fails.
        let bad_rev = vec![PASS_REVOKE_NONE; 1];
        assert_eq!(
            ac_validate_pass_order(&[PASS_OWNEDTEX], &bad_rev, 1).code,
            PASS_ORDER_MISSING_REVOKE
        );
        // Zero area epoch fails.
        assert_eq!(
            ac_validate_pass_order(&[PASS_OWNEDTEX], &[PASS_REVOKE_NO_REVOKE], 0).code,
            PASS_ORDER_AREA_EPOCH_ZERO
        );
    }

    #[test]
    fn compound_if_with_inline_comment_and_multidecl_hoist_preserve_semantics() {
        // Compound #if with inline /* comment */ must NOT truncate trailing `&& defined(FOO)`.
        let compound = "#if defined(CX_ALLOY) /* alloy */ && defined(FOO)\nfloat x = 1.0;\n#endif\n";
        assert_eq!(ac_alloy_branch(compound, CX_DEF_ALLOY), compound);

        let compound_stage = "#if SHADER_TYPE == 1 /* vs */ && defined(BAR)\nfloat x = 1.0;\n#endif\n";
        assert_eq!(ac_stage_branch(compound_stage, false), compound_stage);

        // Unbalanced parens in SHADER_TYPE must NOT be treated as valid stage guard.
        let unbalanced = "#if (SHADER_TYPE == 1\nfloat x = 1.0;\n#endif\n";
        assert_eq!(ac_stage_branch(unbalanced, false), unbalanced);

        // Directives inside /* ... */ block comments must NOT corrupt the #if stack.
        let commented = "/*\n#ifdef CX_ALLOY\n*/\n#ifdef CX_ALLOY\nfloat ok = 1.0;\n#endif\n";
        let settled = ac_alloy_branch(commented, CX_DEF_ALLOY);
        assert!(settled.contains("float ok = 1.0;"));
        assert!(settled.contains("/*"));
        assert!(settled.contains("*/"));

        // Unshadow multi-declarator preceded by #ifdef line still detects declaration.
        let unsh = "void f() {\n#ifdef FOO\nvec4 a = vec4(0.0), FragmentColor = vec4(1.0);\n#endif\n}\n";
        let out_unsh = ac_unshadow(unsh);
        assert!(out_unsh.contains(SHADOW_NAME));

        // SplitMain must NOT silently drop unparseable multi-dim array declarator `b[2][2]`.
        let multi = "void CxContentMain() {\n    float a = 1.0, b[2][2];\n    ApplyStandardShader();\n    FragmentColor.rgb += vec3(a);\n}\n";
        let sp = ac_split_main(multi, false, false);
        assert!(sp.text.contains("b[2][2]"), "unparseable declarator was silently dropped: {}", sp.text);
    }

    #[test]
    fn world_impulses_coalescing_eviction_combat_and_frame_edges() {
        let mut imp = WorldImpulsesCore::new();
        // Wave coalescing within window & radius, plus expansion when larger.
        let r1 = imp.blast(true, [0.0, 0.0, 0.0], 2.0, 5.0, [1.0, 1.0, 1.0], 0.5, 1.0, 10, 100);
        assert_eq!(r1.action, IMP_BLAST_INSERTED);
        let r2 = imp.blast(true, [0.2, 0.0, 0.0], 1.5, 4.0, [1.0, 1.0, 1.0], 0.5, 1.0, 11, 101);
        assert_eq!(r2.action, IMP_BLAST_COALESCED);
        let r3 = imp.blast(true, [0.1, 0.0, 0.0], 2.5, 9.0, [1.0, 1.0, 1.0], 0.5, 1.0, 12, 102);
        assert_eq!(r3.action, IMP_BLAST_COALESCED_EXPANDED);

        // NaN / Inf / <=0 dt must be a no-op (never poison active elapsed timers).
        imp.step(true, f32::NAN);
        imp.step(true, f32::INFINITY);
        imp.step(true, 0.0);
        imp.step(true, -0.5);
        assert_eq!(ac_imp_count_live(&imp.live), 1);

        // Fill remaining wave slots with staggered ages and confirm oldest slot is evicted.
        for k in 1..IMP_MAX_SLOTS {
            imp.step(true, 0.05);
            let res = imp.blast(true, [(k as f32) * 10.0, 0.0, 0.0], 1.0, 5.0, [1.0; 3], 0.5, 1.0, k as u32, k as u32);
            assert_eq!(res.action, IMP_BLAST_INSERTED);
        }
        assert_eq!(ac_imp_count_live(&imp.live), IMP_MAX_SLOTS as u32);
        let ev = imp.blast(true, [200.0, 0.0, 0.0], 1.0, 5.0, [1.0; 3], 0.5, 1.0, 99, 999);
        assert_eq!(ev.action, IMP_BLAST_INSERTED);
        assert_eq!(ev.slot, 0); // slot 0 was the oldest!

        // Combat hit below vs above heavy threshold + weapon swing NaN/zero direction guards.
        let light = imp.combat_hit(true, true, [0.0; 3], [1.0, 0.0], 0.3, 4.0);
        assert_eq!(light.emit_wave, 0);
        let heavy = imp.combat_hit(true, true, [0.0; 3], [0.0, 0.0], 0.9, 4.0);
        assert_eq!(heavy.emit_wave, 1);
        assert!(imp.weapon_swing(true, true, [0.0; 3], [1.0, 0.0], 2.0, 4.0));
        assert!(!imp.weapon_swing(true, true, [f32::NAN, 0.0, 0.0], [1.0, 0.0], 2.0, 4.0));

        // Frame step duplicate skip + scene change clears all active waves/wakes.
        assert_eq!(ac_imp_frame_action(1, 99, 1, 100), IMP_FRAME_STEP);
        assert_eq!(ac_imp_frame_action(1, 100, 1, 100), IMP_FRAME_SKIP);
        assert_eq!(ac_imp_frame_action(1, 100, 2, 100), IMP_FRAME_CLEAR_AND_STEP);
        imp.clear_active();
        assert_eq!(ac_imp_count_live(&imp.live), 0);
        assert_eq!(ac_imp_count_live(&imp.wake_live), 0);
    }
}
