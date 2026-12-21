//! The hosted chain's terms (C# `FbPostStage`): the content's `fsfbpostpr` run whole as one stage of the stack reads
//! the engine's feature terms under the engine's own names, the camera the chain projects through, and -- built from
//! a native stage -- that stage's frame terms and images. The values come from the shim's one producer
//! (`AlloyRenderer.FeatureTerms`, which the unported passes still upload from); this writes them by name into the
//! stage's block, each with the lane count the shim's own upload used.

use alloc::format;

use bytemuck::{Pod, Zeroable};
use cx_vk::types::{BufferBinding, BufferId, ImageBinding};

use crate::reflect::{Block, Loc, Reflected};

/// The shared feature terms' presence bits ([`FeatTerms::has`]): what the shim could read this frame. A term it could
/// not read is not written, as its own upload leaves it.
pub mod has {
    /// `m_shaderExposedRuntimeData`: `uTimeOfDay`, `uAreaWind`, `uAreaFlags`, `uCamPos`, `uCamFocus`, `uPlayerPos`,
    /// `uKeyholeCam`.
    pub const RUNTIME: u32 = 1;
    /// The float constant table: `uKeyholeDia`.
    pub const KEYHOLE: u32 = 2;
    /// All four constant tables: the spell-targeting shape.
    pub const TARGET: u32 = 4;
    /// The int, float and vec4 tables: the scriptable block.
    pub const SCRIPT: u32 = 8;
}

/// The scriptable block's slots of each kind (`scriptableInt1` .. `scriptableInt16` and so on).
pub const SCRIPTABLES: usize = 16;
/// The engine's target ints, `targetShape` .. `targetObjectType`.
const TARGET_INTS: [&str; 9] = [
    "targetShape",
    "targetShapeHarmsEnemies",
    "targetShapeHarmsAllies",
    "targetShapeHelpsAllies",
    "targetShapeIgnoresSelf",
    "targetShapeOriginOnSelf",
    "targetShapeSpellId",
    "targetShapeFeatId",
    "targetObjectType",
];

/// The engine's live world state every Alloy stage reads (C# mirror `RustAlloyFeatTerms`, 760 bytes): what
/// `AlloyRenderer.UploadFeatureTerms` uploads, as values. Matrices are the shim's raw row-major bytes.
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct FeatTerms {
    /// `uPixel`: the bound viewport's pixel terms.
    pub pixel: [f32; 3],
    /// `uFogParams`: enable, start, end, intensity over the ramp.
    pub fog: [f32; 4],
    /// `uFogColor`, linear.
    pub fog_color: [f32; 4],
    /// `uEyePos`.
    pub eye: [f32; 3],
    /// `uFogOrigin`: the origin, and 1 for radial fog.
    pub fog_origin: [f32; 4],
    /// `uFogSky`, `uFogSkyColor`, `uFogSun`, `uFogSunColor`.
    pub fog_sky: [f32; 3],
    pub fog_sky_color: [f32; 3],
    pub fog_sun: [f32; 4],
    pub fog_sun_color: [f32; 3],
    /// `uVFog`: the volume's mode (0 none), depth, near and inverse log spacing.
    pub vfog: [f32; 4],
    /// `uVFogVp`, written only while the volume draws (`vfog[0]` not 0).
    pub vfog_vp: [f32; 16],
    /// `uKeyholeDia`: min, max, the floor offset.
    pub keyhole_dia: [f32; 3],
    /// `targetShapeSizeX`, `targetShapeSizeY`, `targetShapeSpellRange`.
    pub target_size: [f32; 3],
    /// `targetShapeColour`, display space.
    pub target_colour: [f32; 4],
    /// `targetWorldCoords`.
    pub target_world: [f32; 3],
    /// `uAreaWind`, `uCamPos`, `uCamFocus`, `uPlayerPos`.
    pub wind: [f32; 3],
    pub cam: [f32; 3],
    pub cam_focus: [f32; 3],
    pub player: [f32; 3],
    /// `uKeyholeCam`: the camera's distance and pitch.
    pub keyhole_cam: [f32; 2],
    pub lod_bias: f32,
    /// `uNow`: the texture streamer's clock.
    pub now: f32,
    pub shader_quality: i32,
    /// `uTimeOfDay`, `uAreaFlags`.
    pub time: i32,
    pub flags: i32,
    /// The [`TARGET_INTS`], in order.
    pub target_int: [i32; 9],
    pub script_int: [i32; SCRIPTABLES],
    pub script_float: [f32; SCRIPTABLES],
    pub script_vec: [[f32; 4]; SCRIPTABLES],
    /// A [`has`] mask.
    pub has: u32,
    pub _pad: u32,
}

impl Default for FeatTerms {
    fn default() -> Self {
        Zeroable::zeroed()
    }
}

/// One hosted draw's terms past the stage's own (C# mirror `RustAlloyHostTerms`, 1112 bytes).
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct HostTerms {
    pub feat: FeatTerms,
    /// `m_view` and `m_view_inv`.
    pub view: [f32; 16],
    pub view_inv: [f32; 16],
    /// `cxInvVp`, `cxPrevVp`: the main view's, read under [`HostTerms::native`].
    pub inv_vp: [f32; 16],
    pub prev_vp: [f32; 16],
    /// `pixelParams`: 1/w, 1/h, w/h of the target.
    pub pixel_params: [f32; 3],
    /// `clipParams`: near, far, 1 - near/far.
    pub clip: [f32; 3],
    /// `cxEye`.
    pub frame_eye: [f32; 3],
    /// `uNdcToView`: tan of half the vertical field of view.
    pub ndc_to_view: f32,
    /// `cxFrame`, `cxMain`, `cxFresh`, `cxView`, `cxOverlay`.
    pub frame: i32,
    pub main: i32,
    pub fresh: i32,
    pub view_size: [i32; 2],
    pub overlay: i32,
    /// 1: the program was built from the chain's native stage, whose frame terms these are; 0 leaves them unwritten.
    pub native: u32,
    /// The frame's `CxImpulses` block; null for none.
    pub impulses: BufferId,
    /// The engine block staged this frame; a null buffer for none (a program that reads it then sits out).
    pub engine: BufferBinding,
}

impl Default for HostTerms {
    fn default() -> Self {
        Zeroable::zeroed()
    }
}

/// What the hosted draw binds beyond the stack's images: the terms, and the native stage's own sampled and storage
/// images by binding.
#[derive(Clone, Copy)]
pub struct Hosted<'a> {
    pub terms: &'a HostTerms,
    pub own: &'a [ImageBinding],
    pub storage_images: &'a [ImageBinding],
}

/// Where the hosted terms sit in one program's block, resolved by name once after its load.
#[derive(Clone, Copy)]
pub(super) struct HostLocs {
    pixel: Loc,
    shader_quality: Loc,
    lod_bias: Loc,
    now: Loc,
    fog: [Loc; 4],
    fog_sky: [Loc; 4],
    vfog: Loc,
    vfog_vp: Loc,
    keyhole_dia: Loc,
    target_int: [Loc; 9],
    target_size: [Loc; 3],
    target_colour: Loc,
    target_world: Loc,
    script_int: [Loc; SCRIPTABLES],
    script_float: [Loc; SCRIPTABLES],
    script_vec: [Loc; SCRIPTABLES],
    time: Loc,
    wind: Loc,
    flags: Loc,
    cam: [Loc; 3],
    keyhole_cam: Loc,
    view: [Loc; 2],
    pixel_params: Loc,
    clip: Loc,
    ndc_to_view: Loc,
    frame: [Loc; 3],
    frame_vp: [Loc; 2],
    frame_eye: Loc,
    view_size: Loc,
    overlay: Loc,
}

impl HostLocs {
    pub(super) const NONE: Self = Self {
        pixel: Loc::NONE,
        shader_quality: Loc::NONE,
        lod_bias: Loc::NONE,
        now: Loc::NONE,
        fog: [Loc::NONE; 4],
        fog_sky: [Loc::NONE; 4],
        vfog: Loc::NONE,
        vfog_vp: Loc::NONE,
        keyhole_dia: Loc::NONE,
        target_int: [Loc::NONE; 9],
        target_size: [Loc::NONE; 3],
        target_colour: Loc::NONE,
        target_world: Loc::NONE,
        script_int: [Loc::NONE; SCRIPTABLES],
        script_float: [Loc::NONE; SCRIPTABLES],
        script_vec: [Loc::NONE; SCRIPTABLES],
        time: Loc::NONE,
        wind: Loc::NONE,
        flags: Loc::NONE,
        cam: [Loc::NONE; 3],
        keyhole_cam: Loc::NONE,
        view: [Loc::NONE; 2],
        pixel_params: Loc::NONE,
        clip: Loc::NONE,
        ndc_to_view: Loc::NONE,
        frame: [Loc::NONE; 3],
        frame_vp: [Loc::NONE; 2],
        frame_eye: Loc::NONE,
        view_size: Loc::NONE,
        overlay: Loc::NONE,
    };

    /// Every name in `p`. Cold: once per load of the hosted slot (the scriptable names are formatted here).
    pub(super) fn of(p: &Reflected) -> Self {
        let mut l = Self {
            pixel: p.loc("uPixel"),
            shader_quality: p.loc("uShaderQuality"),
            lod_bias: p.loc("uLodBias"),
            now: p.loc("uNow"),
            fog: ["uFogParams", "uFogColor", "uEyePos", "uFogOrigin"].map(|n| p.loc(n)),
            fog_sky: ["uFogSky", "uFogSkyColor", "uFogSun", "uFogSunColor"].map(|n| p.loc(n)),
            vfog: p.loc("uVFog"),
            vfog_vp: p.loc("uVFogVp"),
            keyhole_dia: p.loc("uKeyholeDia"),
            target_int: TARGET_INTS.map(|n| p.loc(n)),
            target_size: ["targetShapeSizeX", "targetShapeSizeY", "targetShapeSpellRange"].map(|n| p.loc(n)),
            target_colour: p.loc("targetShapeColour"),
            target_world: p.loc("targetWorldCoords"),
            time: p.loc("uTimeOfDay"),
            wind: p.loc("uAreaWind"),
            flags: p.loc("uAreaFlags"),
            cam: ["uCamPos", "uCamFocus", "uPlayerPos"].map(|n| p.loc(n)),
            keyhole_cam: p.loc("uKeyholeCam"),
            view: ["m_view", "m_view_inv"].map(|n| p.loc(n)),
            pixel_params: p.loc("pixelParams"),
            clip: p.loc("clipParams"),
            ndc_to_view: p.loc("uNdcToView"),
            frame: ["cxFrame", "cxMain", "cxFresh"].map(|n| p.loc(n)),
            frame_vp: ["cxInvVp", "cxPrevVp"].map(|n| p.loc(n)),
            frame_eye: p.loc("cxEye"),
            view_size: p.loc("cxView"),
            overlay: p.loc("cxOverlay"),
            ..Self::NONE
        };
        for i in 0..SCRIPTABLES {
            l.script_int[i] = p.loc(&format!("scriptableInt{}", i + 1));
            l.script_float[i] = p.loc(&format!("scriptableFloat{}", i + 1));
            l.script_vec[i] = p.loc(&format!("scriptableVec{}", i + 1));
        }
        l
    }

    /// `h` into the block, in the order and with the lanes of the shim's own upload. Hot: allocates nothing.
    pub(super) fn write(&self, b: &mut Block<'_>, h: &HostTerms) {
        let f = &h.feat;
        b.vec3(self.pixel, f.pixel);
        b.i32(self.shader_quality, f.shader_quality);
        b.f32(self.lod_bias, f.lod_bias);
        b.f32(self.now, f.now);
        b.vec4(self.fog[0], f.fog);
        b.vec4(self.fog[1], f.fog_color);
        b.vec3(self.fog[2], f.eye);
        b.vec4(self.fog[3], f.fog_origin);
        b.vec3(self.fog_sky[0], f.fog_sky);
        b.vec3(self.fog_sky[1], f.fog_sky_color);
        b.vec4(self.fog_sky[2], f.fog_sun);
        b.vec3(self.fog_sky[3], f.fog_sun_color);
        b.vec4(self.vfog, f.vfog);
        if f.vfog[0] != 0.0 {
            b.mat4(self.vfog_vp, &f.vfog_vp);
        }
        if f.has & has::KEYHOLE != 0 {
            b.vec3(self.keyhole_dia, f.keyhole_dia);
        }
        if f.has & has::TARGET != 0 {
            for (l, v) in self.target_int.iter().zip(f.target_int) {
                b.i32(*l, v);
            }
            for (l, v) in self.target_size.iter().zip(f.target_size) {
                b.f32(*l, v);
            }
            b.vec4(self.target_colour, f.target_colour);
            b.vec3(self.target_world, f.target_world);
        }
        if f.has & has::SCRIPT != 0 {
            for i in 0..SCRIPTABLES {
                b.i32(self.script_int[i], f.script_int[i]);
                b.f32(self.script_float[i], f.script_float[i]);
                b.vec4(self.script_vec[i], f.script_vec[i]);
            }
        }
        if f.has & has::RUNTIME != 0 {
            b.i32(self.time, f.time);
            b.vec3(self.wind, f.wind);
            b.i32(self.flags, f.flags);
            b.vec3(self.cam[0], f.cam);
            b.vec3(self.cam[1], f.cam_focus);
            b.vec3(self.cam[2], f.player);
            b.vec2(self.keyhole_cam, f.keyhole_cam);
        }
        b.mat4(self.view[0], &h.view);
        b.mat4(self.view[1], &h.view_inv);
        b.vec3(self.pixel_params, h.pixel_params);
        b.vec3(self.clip, h.clip);
        b.f32(self.ndc_to_view, h.ndc_to_view);
        if h.native != 0 {
            b.i32(self.frame[0], h.frame);
            b.i32(self.frame[1], h.main);
            b.i32(self.frame[2], h.fresh);
            b.mat4(self.frame_vp[0], &h.inv_vp);
            b.mat4(self.frame_vp[1], &h.prev_vp);
            b.vec3(self.frame_eye, h.frame_eye);
            b.ivec2(self.view_size, h.view_size);
            b.i32(self.overlay, h.overlay);
        }
    }
}
