#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

use crate::alloy::db::kind;

// ===========================================================================
// Constants (Verus-verified)
// ===========================================================================

/// Maximum resolved character length of a content stage.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const AC_MAX_STAGE_CHARS: usize = 1 << 19;

/// Maximum parameter lanes a world content pair may take (`Db.ContentTable.ContentLanes`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const AC_MAX_LANES: usize = 1024;

/// Maximum parameter lanes a sky pair may take (`ContentStage.SkyMaxLanes`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const AC_SKY_MAX_LANES: usize = 64;

/// Engine 16-character ResRef ceiling.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const AC_RESREF_CHARS: usize = 16;

/// Include nesting and count ceilings.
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

/// PBR map slot bit flags.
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

/// One thing the content environment offers a stage past the stock one. Bit `i` of a capability mask is row `i` of
/// [`CX_CAPS`].
#[cfg_attr(verus_keep_ghost, verifier::external)]
#[derive(Clone, Copy, Debug)]
pub struct CxCap {
    /// The macro the environment defines where it has the capability: a stage's conditionals on it are settled by that.
    pub name: &'static str,
    /// The environment's globals behind it. A stage uses the capability where it names one.
    pub globals: &'static [&'static str],
    /// `CX_CONTENT_<define>` tells the host of a half that uses it.
    pub define: &'static str,
    /// What sets those globals ahead of the half's body, a statement in the environment's own names; empty where its host does.
    pub seed: &'static str,
    /// The kind of layer a half that uses it writes into the G-buffer, the pixel's own ([`crate::alloy::db::kind`]).
    pub kind: u8,
}

/// The capabilities, a row each, or a row for every group of globals a host is told of apart under one macro.
/// `tools/content_stage.py`'s `CX_CAPS` holds the same rows in the same order.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub const CX_CAPS: &[CxCap] = &[
    CxCap { name: "CX_ALLOY", globals: &[], define: "", seed: "", kind: kind::NONE },
    CxCap { name: "CX_SELFILLUM", globals: &["cxSelfIllum"], define: "SELFILLUM", seed: "cxSelfIllum = vec3(0.0);", kind: kind::NONE },
    CxCap { name: "CX_AO", globals: &["cxAo"], define: "AO", seed: "cxAo = CxHostAo;", kind: kind::NONE },
    CxCap { name: "CX_LAYERS", globals: &["cxSheenColor", "cxSheenRoughness"], define: "SHEEN", seed: "", kind: kind::CLOTH },
    CxCap { name: "CX_LAYERS", globals: &["cxClearcoat", "cxClearcoatRoughness"], define: "COAT", seed: "", kind: kind::NONE },
    CxCap {
        name: "CX_STRANDS",
        globals: &["cxStrandStrength", "cxStrandRoughness", "cxStrandAngle", "cxStrandSecond"],
        define: "STRAND",
        seed: "",
        kind: kind::STRAND,
    },
    CxCap { name: "CX_SKIN", globals: &["cxSkin", "cxSkinSoftness", "cxThinness"], define: "SKIN", seed: "", kind: kind::SKIN },
];

/// The bits of [`CX_CAPS`]' first rows, which code names.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CX_DEF_ALLOY: u32 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CX_DEF_SELFILLUM: u32 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CX_DEF_AO: u32 = 4;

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

/// `ImpulseBlockRaw.counts[3]` flag bits (`uImpCounts.w` in `cx_impulses.glsl`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const IMP_FLAG_AIR_WAVES: i32 = 1;
/// Bit shift in `uImpCounts.w` for the 8-bit walker-wake mask (bit `8 + n` = packed wake `n` is a walker).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const IMP_FLAG_WALKER_WAKE_SHIFT: u32 = 8;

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
pub const GL_FRAG_Z: &str = "cxGlFragZ";
pub const PRE_FN: &str = "CxContentMain";
pub const POST_FN: &str = "CxContentPost";
/// The stage's whole `main`, where both halves run it: one that calls `ComputeLighting()` itself.
pub const RUN_FN: &str = "CxContentRun";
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

pub(super) const DROPPED_INCLUDES: &[&str] = &[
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

pub(super) const PURE_ALPHA_CALLS: &[&str] = &[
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

pub(super) const STMT_KEYWORDS: &[&str] = &[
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

/// Extracted stage facts from flat stage text.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct StageFacts {
    pub has_main: u8,
    pub pass_builtins: u8,
    pub reads_plt: u8,
    pub reads_lights: u8,
    pub cuts: u8,
    pub no_keyhole: u8,
    pub writes_depth: u8,
    pub env_stage: u8,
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

/// Library region replacement span.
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
    pub cover_wanted: u8,
    /// Its fragment half hands back a surface and an alpha: nothing lit, added or replaced after the lighting call.
    pub surface_only: u8,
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
    /// May its own body write the ground decal layer (`ContentVariant.Decal`)?
    pub writes_decal: u8,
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
