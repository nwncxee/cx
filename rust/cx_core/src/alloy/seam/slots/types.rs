//! Constants, `#[repr(C)]` POD structs, and Verus specifications for `alloy::seam::slots`.

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

// ===========================================================================
// Constants
// ===========================================================================

/// Maximum attachments `Gob::AddAttachment` permits per parent (`ObjectSlots.AddAttachment`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OBJECT_ATTACH_MAX: usize = 16;

/// Maximum recursive depth for `ObjectSlots.Gather` (`GetAttachedGobs` cycle guard).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OBJECT_GATHER_DEPTH_MAX: usize = 16;

/// Hard ceiling for `PropagateScene` explicit carry stack capacity (`ObjectSlots.cs`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OBJECT_CARRY_MAX_CAP: usize = 1_048_576;

/// Number of `Gob::ScaleObject` channels (`0` and `1`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OBJECT_SCALE_CHANNELS: usize = 2;

/// Maximum valid `Gob::AttachToObject` mode (`0..=4`), matching `SceneDb.Attach*`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const OBJECT_ATTACH_MODE_MAX: u32 = 4;

/// Sentinel attach mode for unknown/out-of-range flags (`SceneDb.AttachNone`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const ATTACH_MODE_NONE: u8 = 255;

/// Default LOD switch distance (`ObjectFns.LodNoSwitch = 99999f`, "never switch").
pub const LOD_NO_SWITCH: f32 = 99_999.0;

/// Body/armor part slots in `CAPart.2da` and `CCAppearanceInfo` (`CreaturePrefetch.PartCount`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CREATURE_PART_COUNT: usize = 19;

/// Robe slot index in `CAPart.2da` (`CreaturePrefetch.RobePart`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CREATURE_ROBE_PART: usize = 18;

/// Invalid game object id sentinel (`CreaturePrefetch.InvalidObjectId`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CREATURE_INVALID_OBJ_ID: u32 = 0x7F00_0000;

/// Slots in the `CAurScene` interface (`SceneSlots.Count`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SCENE_SLOTS_COUNT: usize = 51;

/// Skybox object slots on a `Scene` (`SceneSlots.SetSkyBox`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SCENE_SKY_SLOTS: usize = 4;

/// Slots in `CAurCamera` interface and `Camera` primary vtable on Linux (`CameraSlots.cs`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CAMERA_SLOTS_COUNT: usize = 33;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CAMERA_PRIMARY_COUNT: usize = 41;

/// Frustum planes per camera (`SceneDb.ViewPlanes`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CAMERA_VIEW_PLANES: usize = 6;

/// Stack-allocated camera list capacity in `SceneSlots.Animate`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CAMERA_MAX_STACK: usize = 16;

/// Slots in `CAurString` interface (`StringSlots.cs`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STRING_SLOTS_COUNT: usize = 52;

/// Ring buffer slot count for `StringSlots.GetTextLine`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STRING_LINE_RING_SIZE: usize = 16;

/// Minimum native buffer capacity for a `GetTextLine` ring slot (`StringSlots.cs`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STRING_LINE_MIN_CAP: usize = 256;

/// Hard ceiling for a single `GetTextLine` native buffer (16 MiB) preventing `src_len + 1` overflow.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const STRING_LINE_MAX_CAP: usize = 16_777_216;

/// Per-part texture slot count (`PartSlots.Slots`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const PART_TEX_SLOTS: usize = 4;

/// Resref comparison width for material filter matching (`ShaderResource.ResRefBytes`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAT_RESREF_BYTES: usize = 16;

/// Tri-state byte tags for optional `.txi` sampler attributes (`TexSeam.Parse`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TXI_TRI_UNSET: i8 = -1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TXI_TRI_FALSE: i8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TXI_TRI_TRUE: i8 = 1;

/// `TexKind` tags matching `CX.Alloy.Db.TexKind`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TEX_KIND_AUTO: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TEX_KIND_PLAIN: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const TEX_KIND_PLT: u8 = 2;

/// `MaterialParams.ParamName` tags matching `CX.Alloy.Db.ParamName`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAT_PARAM_NONE: u8 = 0;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAT_PARAM_SPECULARITY: u8 = 1;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAT_PARAM_ROUGHNESS: u8 = 2;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAT_PARAM_METALLICNESS: u8 = 3;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAT_PARAM_CUSTOM_SPECULAR_COLOR: u8 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAT_PARAM_CX_METALLIC: u8 = 5;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAT_PARAM_CX_ROUGHNESS: u8 = 6;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAT_PARAM_CX_CLEARCOAT: u8 = 7;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAT_PARAM_CX_CLEARCOAT_ROUGHNESS: u8 = 8;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAT_PARAM_CX_SHEEN_COLOR: u8 = 9;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAT_PARAM_CX_SHEEN_ROUGHNESS: u8 = 10;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAT_PARAM_CX_EMISSIVE_STRENGTH: u8 = 11;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAT_PARAM_CX_ORM: u8 = 12;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAT_PARAM_CX_SNOW_COVER: u8 = 13;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAT_PARAM_CX_RAIN_WETNESS: u8 = 14;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAT_PARAM_CX_FOOTPRINTS: u8 = 15;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAT_PARAM_CX_SKIN: u8 = 16;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAT_PARAM_CX_SKIN_SOFTNESS: u8 = 17;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAT_PARAM_CX_THINNESS: u8 = 18;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAT_PARAM_CX_STRAND: u8 = 19;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAT_PARAM_CX_STRAND_ROUGHNESS: u8 = 20;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAT_PARAM_CX_STRAND_ANGLE: u8 = 21;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAT_PARAM_CX_STRAND_SECOND: u8 = 22;

// ===========================================================================
// `#[repr(C)]` FFI-Safe Structs
// ===========================================================================

/// Overflow-free capacity plan for `AddAttachment` or `PropagateScene` carry stack.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct AttachCapResult {
    pub new_cap: usize,
    pub ok: u8,
    pub _pad: [u8; 7],
}

/// Finite-guarded two-channel scale update (`ObjectSlots.ApplyScale`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct ScaleChannelResult {
    pub ch0: f32,
    pub ch1: f32,
    pub final_scale: f32,
    pub ok: u8,
    pub _pad: [u8; 3],
}

/// Parsed `.lod` text spans and finite switch distances (`ObjectFns.ParseLod`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct LodParseResult {
    pub m0_start: usize,
    pub m0_len: usize,
    pub m1_start: usize,
    pub m1_len: usize,
    pub m2_start: usize,
    pub m2_len: usize,
    pub d1: f32,
    pub d2: f32,
    pub fields: u8,
    pub _pad: [u8; 7],
}

/// Symmetric left-to-right humanoid body-part resref match (`ObjectFns.TryTwinBodyPart`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct TwinBodyPartResult {
    pub side_idx: usize,
    pub rep_byte: u8,
    pub matched: u8,
    pub _pad: [u8; 6],
}

/// Decoded `CNWCCreature::SetAppearance` prefetch flags (`CreaturePrefetch.CollectModels`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct CreaturePrefetchFlags {
    pub want_base: u8,
    pub want_body: u8,
    pub want_head: u8,
    pub want_tail: u8,
    pub want_wing: u8,
    pub want_cloak: u8,
    pub _pad: [u8; 2],
}

/// Selected armor/body variation for one `CAPart` slot (`CreaturePrefetch.CollectModels`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct CreaturePartChoice {
    pub model_id: u16,
    pub emit: u8,
    pub _pad: u8,
}

/// Classification of an `ObjectTex.Replace` call.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct ObjectTexReplaceMode {
    pub is_plt: u8,
    pub use_mtr: u8,
    pub valid: u8,
    pub _pad: u8,
}

/// Two-pass part-override match outcome (`ModelHotReload.RestorePartOverrides`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct HotReloadPartMatch {
    pub snap_idx: i32,
    pub exact_lod: u8,
    pub matched: u8,
    pub _pad: [u8; 2],
}

/// Result of stepping the 3-field `Scene::SetSkyAlpha` state machine (`SceneSlots.cs`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct SkyAlphaStep {
    pub cur: i32,
    pub desired: i32,
    pub t: f32,
    pub changed: u8,
    pub completed: u8,
    pub _pad: [u8; 2],
}

/// Result of `Camera::HitCheckViewVolumeNearest` (`CameraSlots.cs`), guarded against NaN/Inf.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct CameraPickHit {
    pub rel_x: f32,
    pub rel_y: f32,
    pub rel_z: f32,
    pub depth: f32,
    pub found: u8,
    pub _pad: [u8; 3],
}

/// Validated camera viewport rectangle (`CameraSlots.SetViewPort`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct CameraViewportCheck {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub valid: u8,
    pub _pad: [u8; 3],
}

/// Validated camera clip range (`CameraSlots.SetClipDist`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct CameraClipCheck {
    pub near: f32,
    pub far: f32,
    pub valid: u8,
    pub _pad: [u8; 3],
}

/// Parsed `.txi` sampler fragment (`TexSeam.Parse`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct TxiSamplerParse {
    pub clamp: i8,
    pub nearest: i8,
    pub mipmap: i8,
    pub ok: u8,
    pub _pad: [u8; 4],
    pub unknown_start: usize,
    pub unknown_len: usize,
}

/// Classification of a `Gob::SetMaterialParam` call (`TexSeam.cs` `MaterialParams`).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct MatParamKind {
    pub param_id: u8,
    pub is_reset: u8,
    pub is_content: u8,
    pub _pad: u8,
}

/// Ring slot & native buffer capacity plan for `StringSlots.GetTextLine`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct LineRingSlotPlan {
    pub slot: usize,
    pub next: usize,
    pub alloc_cap: usize,
    pub ok: u8,
    pub _pad: [u8; 7],
}

// ===========================================================================
// Verus Specifications
// ===========================================================================

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExAttachCapResult(AttachCapResult);

    #[verifier::external_type_specification]
    pub struct ExScaleChannelResult(ScaleChannelResult);

    #[verifier::external_type_specification]
    pub struct ExLodParseResult(LodParseResult);

    #[verifier::external_type_specification]
    pub struct ExTwinBodyPartResult(TwinBodyPartResult);

    #[verifier::external_type_specification]
    pub struct ExCreaturePrefetchFlags(CreaturePrefetchFlags);

    #[verifier::external_type_specification]
    pub struct ExCreaturePartChoice(CreaturePartChoice);

    #[verifier::external_type_specification]
    pub struct ExObjectTexReplaceMode(ObjectTexReplaceMode);

    #[verifier::external_type_specification]
    pub struct ExHotReloadPartMatch(HotReloadPartMatch);

    #[verifier::external_type_specification]
    pub struct ExSkyAlphaStep(SkyAlphaStep);

    #[verifier::external_type_specification]
    pub struct ExCameraPickHit(CameraPickHit);

    #[verifier::external_type_specification]
    pub struct ExCameraViewportCheck(CameraViewportCheck);

    #[verifier::external_type_specification]
    pub struct ExCameraClipCheck(CameraClipCheck);

    #[verifier::external_type_specification]
    pub struct ExTxiSamplerParse(TxiSamplerParse);

    #[verifier::external_type_specification]
    pub struct ExMatParamKind(MatParamKind);

    #[verifier::external_type_specification]
    pub struct ExLineRingSlotPlan(LineRingSlotPlan);
}
