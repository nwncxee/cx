//! The engine's live world state as every Alloy stage reads it, by the engine's own names, and a native stage's frame terms:
//! the values as the shim reads them, where a program keeps them, and the one writer of each.
//!
//! **Thread:** the game's.

use alloc::format;

use bytemuck::{Pod, Zeroable};

use crate::reflect::{Block, Loc};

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
/// `AlloyRenderer.FeatureTerms` gathers. Matrices are the shim's raw row-major bytes.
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

/// Where the [`FeatTerms`] sit in one program's block, resolved by name once after its load.
#[derive(Clone, Copy)]
pub struct FeatLocs {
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
}

impl FeatLocs {
    pub const NONE: Self = Self {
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
    };

    /// Every name, found by `loc`. Cold: once per program (the scriptable names are formatted here).
    pub fn of(loc: &dyn Fn(&str) -> Loc) -> Self {
        let mut l = Self {
            pixel: loc("uPixel"),
            shader_quality: loc("uShaderQuality"),
            lod_bias: loc("uLodBias"),
            now: loc("uNow"),
            fog: ["uFogParams", "uFogColor", "uEyePos", "uFogOrigin"].map(|n| loc(n)),
            fog_sky: ["uFogSky", "uFogSkyColor", "uFogSun", "uFogSunColor"].map(|n| loc(n)),
            vfog: loc("uVFog"),
            vfog_vp: loc("uVFogVp"),
            keyhole_dia: loc("uKeyholeDia"),
            target_int: TARGET_INTS.map(|n| loc(n)),
            target_size: ["targetShapeSizeX", "targetShapeSizeY", "targetShapeSpellRange"].map(|n| loc(n)),
            target_colour: loc("targetShapeColour"),
            target_world: loc("targetWorldCoords"),
            time: loc("uTimeOfDay"),
            wind: loc("uAreaWind"),
            flags: loc("uAreaFlags"),
            cam: ["uCamPos", "uCamFocus", "uPlayerPos"].map(|n| loc(n)),
            keyhole_cam: loc("uKeyholeCam"),
            ..Self::NONE
        };
        for i in 0..SCRIPTABLES {
            l.script_int[i] = loc(&format!("scriptableInt{}", i + 1));
            l.script_float[i] = loc(&format!("scriptableFloat{}", i + 1));
            l.script_vec[i] = loc(&format!("scriptableVec{}", i + 1));
        }
        l
    }

    /// `f` into the block, in the order and with the lanes of the shim's own upload. Hot: allocates nothing.
    pub fn write(&self, b: &mut Block<'_>, f: &FeatTerms) {
        b.vec3(self.pixel, f.pixel);
        b.i32(self.shader_quality, f.shader_quality);
        b.f32(self.lod_bias, f.lod_bias);
        b.f32(self.now, f.now);
        self.write_fog(b, f);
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
    }

    /// Does the program fog itself: `uFogParams` is what says so.
    pub fn fogs(&self) -> bool {
        self.fog[0].found()
    }

    /// The scene's fog alone: every stage that fogs takes all of it, or two would fog one fragment differently.
    pub fn write_fog(&self, b: &mut Block<'_>, f: &FeatTerms) {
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
    }

    /// Without the constant tables the shim writes the shape's own "nothing to draw" ([`has::TARGET`] clear): a zero into
    /// the object type, then the shape. The block is zero already; a retyped member is said all the same.
    pub fn write_no_target(&self, b: &mut Block<'_>, f: &FeatTerms) {
        if f.has & has::TARGET == 0 {
            b.i32(self.target_int[8], 0);
            b.i32(self.target_int[0], 0);
        }
    }
}

/// A native stage's frame terms (C# mirror `RustAlloyNativeTerms`, 164 bytes): `cxInvVp`, `cxPrevVp`, `cxEye`, `cxFrame`,
/// `cxMain`, `cxFresh`, `cxView`, `cxOverlay`.
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
#[repr(C)]
pub struct NativeTerms {
    pub inv_vp: [f32; 16],
    pub prev_vp: [f32; 16],
    pub eye: [f32; 3],
    pub frame: i32,
    pub main: i32,
    pub fresh: i32,
    pub view: [i32; 2],
    pub overlay: i32,
}

/// Where the [`NativeTerms`] sit in one program's block.
#[derive(Clone, Copy)]
pub struct NativeLocs {
    frame: [Loc; 3],
    vp: [Loc; 2],
    eye: Loc,
    view: Loc,
    overlay: Loc,
}

impl NativeLocs {
    pub const NONE: Self =
        Self { frame: [Loc::NONE; 3], vp: [Loc::NONE; 2], eye: Loc::NONE, view: Loc::NONE, overlay: Loc::NONE };

    /// What a stage calls them, in [`Self::at`]'s order.
    pub const NAMES: [&str; 8] = ["cxFrame", "cxMain", "cxFresh", "cxInvVp", "cxPrevVp", "cxEye", "cxView", "cxOverlay"];

    pub fn of(loc: &dyn Fn(&str) -> Loc) -> Self {
        Self::at(Self::NAMES.map(loc))
    }

    pub fn at([frame, main, fresh, inv_vp, prev_vp, eye, view, overlay]: [Loc; 8]) -> Self {
        Self { frame: [frame, main, fresh], vp: [inv_vp, prev_vp], eye, view, overlay }
    }

    pub fn write(&self, b: &mut Block<'_>, t: &NativeTerms) {
        b.i32(self.frame[0], t.frame);
        b.i32(self.frame[1], t.main);
        b.i32(self.frame[2], t.fresh);
        b.mat4(self.vp[0], &t.inv_vp);
        b.mat4(self.vp[1], &t.prev_vp);
        b.vec3(self.eye, t.eye);
        b.ivec2(self.view, t.view);
        b.i32(self.overlay, t.overlay);
    }
}
