//! The loose blocks of the effects: the sky, the storm, the weather, the water, the grass, the air, the sprites and what
//! moves them, the lightmap's bake, and a native stage's own passes. A stage's terms are one struct the
//! shim gathers whole, and [`effects!`] is the one list of what each term is called and written as: it makes the struct,
//! its names and its writer. One call fills a block ([`super::fill::FillState::effect`]), or a compute stage's and its set
//! ([`super::dispatch::DispatchState::effect`]).
//!
//! **Tolerance.** As [`super::fill`]: a name the program lacks takes nothing, one an author retyped the value converted, said
//! once. A term marked `if` a bit is written only under that bit of its struct's `has`.
//!
//! **Lifetime.** A kind's names are resolved at a program's first fill of that kind and go with the program.
//! **Thread:** the game's.

use alloc::format;
use alloc::vec::Vec;

use bytemuck::{Pod, Zeroable};

use super::dispatch::DARK_ROWS;
use super::feat::{FeatLocs, FeatTerms, NativeLocs, NativeTerms};
use crate::reflect::{Block, Loc, Loose};

/// Which of the engine's live world state a stage takes beside its own terms.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Feat {
    None,
    /// The scene's fog alone, by a stage that declares it: one that does not is handed none.
    Fog,
    All,
}

/// One effect's terms (C# mirror `RustAlloy*Terms`): every struct [`effects!`] makes is one, and nothing else.
pub trait Effect: Pod {
    /// The kind the shim names it by.
    const KIND: u32;
    const FEAT: Feat;
    /// The members a draw has of its own, and the words of each ([`super::fill::FillState::effect_each`]).
    const OWN: &'static [(&'static str, usize)];

    /// Hands `each` the name of every place [`Self::write`] is given, in order.
    fn names(each: &mut dyn FnMut(&str));

    /// The terms into the zeroed block, `at` their places. Hot: allocates nothing.
    fn write(&self, b: &mut Block<'_>, at: &[Loc]);
}

/// The footfalls that throw water at once (C# `Weather.FootMax`).
pub const FEET: usize = 16;

/// A field's type by the writer it goes through.
macro_rules! lane {
    (f32) => { f32 };
    (vec2) => { [f32; 2] };
    (vec3) => { [f32; 3] };
    (vec4) => { [f32; 4] };
    (mat4) => { [f32; 16] };
    (i32) => { i32 };
    (ivec2) => { [i32; 2] };
    (ivec3) => { [i32; 3] };
    (ivec4) => { [i32; 4] };
    (each_vec4 $n:tt) => { [[f32; 4]; $n] };
    (each_i32 $n:tt) => { [i32; $n] };
    (u32) => { u32 };
    (u32 $n:tt) => { [u32; $n] };
}

/// The writes: a matrix and an array go by reference.
macro_rules! put {
    ($b:ident, $at:expr, $v:expr, mat4) => { $b.mat4($at, &$v) };
    ($b:ident, $at:expr, $v:expr, each_vec4 $n:tt) => { $b.each_vec4($at, &$v) };
    ($b:ident, $at:expr, $v:expr, each_i32 $n:tt) => { $b.each_i32($at, &$v) };
    ($b:ident, $at:expr, $v:expr, $w:ident) => { $b.$w($at, $v) };
}

/// `Name = KIND n, Feat [, also module] [, each [..]] { field: writer [n] = "uniform" [if bit], .. ; field: type, .. }`: the
/// terms, what each is called, and after the semicolon what the terms carry that is no uniform of its own. The module takes
/// the names and the writes a list cannot say; `each` names what a draw has of its own.
macro_rules! effects {
    ($( $(#[$m:meta])* $name:ident = $kind:ident $id:literal, $feat:ident $(, also $also:ident)? $(, each [ $( ($own:literal, $words:literal) ),* ])? {
        $( $f:ident : $w:ident $([$n:tt])? = $u:literal $(if $bit:literal)? ),* $(,)? $(; $( $(#[$xm:meta])* $x:ident : $xw:ident $([$xn:tt])? ),* $(,)? )?
    } )*) => {
        /// The kinds as the shim names them.
        pub mod kind {
            $( pub const $kind: u32 = $id; )*
            /// A native stage's own pass, whose terms are the stage's frame ([`super::NativeTerms`]).
            pub const STAGE_PASS: u32 = 30;
        }
        $(
            $(#[$m])*
            #[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
            #[repr(C)]
            pub struct $name {
                $( pub $f: lane!($w $($n)?), )*
                $( $( $(#[$xm])* pub $x: lane!($xw $($xn)?), )* )?
            }

            impl Effect for $name {
                const KIND: u32 = $id;
                const FEAT: Feat = Feat::$feat;
                const OWN: &'static [(&'static str, usize)] = &[ $( $( ($own, $words) ),* )? ];

                fn names(each: &mut dyn FnMut(&str)) {
                    $( each($u); )*
                    $( $also::names(each); )?
                }

                fn write(&self, b: &mut Block<'_>, at: &[Loc]) {
                    let mut l = at.iter().copied();
                    let mut next = || l.next().unwrap_or_default();
                    $( {
                        let at = next();
                        $( if self.has & $bit != 0 )? { put!(b, at, self.$f, $w $($n)?); }
                    } )*
                    $( $also::write(self, b, &mut next); )?
                }
            }
        )*
        /// Every kind, by number.
        static KINDS: &[Kind] = &[$( Kind::of::<$name>(), )* Kind::of::<NativeTerms>()];
    };
}

effects! {
    /// A sky dome.
    SkyTerms = SKY 0, All, also sky_lanes {
        vp: mat4 = "uVP",
        view_inv: mat4 = "uViewInv",
        global: vec4 = "globalColor",
        tint: vec3 = "uTint",
        sky_fog: f32 = "uSkyFog",
        viz: i32 = "uViz",
        capture: i32 = "uCapture",
        tex_mask: i32 = "uSkyTexMask",
        noise_bound: i32 = "uSkyNoiseBound";
        /// A bit a lane the pair's parameters fill, and one a lane the material sets.
        lanes_used: u32 [2], lanes_on: u32 [2], lanes: each_vec4 [64],
    }

    /// The storm's clouds and its flash over the scene.
    StormSkyTerms = STORM_SKY 1, None {
        inv_vp: mat4 = "uStormInvVp",
        proj: mat4 = "uProj",
        params: vec4 = "uStormParams",
        flash_dir: vec4 = "uFlashDir",
        sky_grade: vec4 = "uSkyGrade",
        eye: vec3 = "uEyePos",
        flash_color: vec3 = "uFlashColor",
        flash_tail: vec3 = "uFlashTail",
        wind_drift: vec2 = "uWindDrift",
        sky_tone: i32 = "uSkyTone",
        mode: i32 = "uStormMode",
    }

    /// The storm's bolts.
    StormBoltTerms = STORM_BOLT 2, None {
        view: mat4 = "uView",
        proj: mat4 = "uProj",
        params: vec4 = "uStormBolt",
        sky_grade: vec4 = "uSkyGrade",
        eye: vec3 = "uEyePos",
        flash_color: vec3 = "uFlashColor",
        flash_tail: vec3 = "uFlashTail",
        screen: vec2 = "uScreen",
        sky_tone: i32 = "uSkyTone",
        far: i32 = "uBoltFar",
    }

    /// One light shaft's volume.
    BeamTerms = BEAM 3, None {
        model: mat4 = "uModel",
        view: mat4 = "uView",
        proj: mat4 = "uProj",
        src: vec4 = "uProjSrc",
        color: vec4 = "uColor",
        z_clip: f32 = "uZClip",
    }

    /// The light halos, with an authored flare or without.
    HaloTerms = HALO 4, None {
        view: mat4 = "uView",
        proj: mat4 = "uProj",
        gain: f32 = "uGain",
        viz: i32 = "uViz",
        textured: i32 = "uTextured",
    }

    /// The highlight's glow quads.
    GlowTerms = GLOW 5, None {
        view: mat4 = "uView",
        proj: mat4 = "uProj",
        view_rect: vec4 = "uViewRect",
        unjitter: vec2 = "uUnjitter",
        mask_on: f32 = "uMaskOn",
    }

    /// A highlighted group's mask.
    MaskTerms = MASK 6, None {
        vp: mat4 = "uVP",
        color: vec3 = "uColor",
    }

    /// The movers' velocity.
    MoverTerms = MOVER 7, None {
        vp: mat4 = "uVP",
        prev_vp: mat4 = "uPrevVP",
        jitter: vec2 = "uJitter",
        size: vec2 = "uSize",
        dangly: ivec2 = "uDangly",
    }

    /// A particle layer's groups. `uEmissive` is each group's own ([`super::fill::FillState::effect_each`]); the last three are a
    /// lit group's alone.
    ParticleTerms = PARTICLE 8, Fog, each [("uEmissive", 1)] {
        view: mat4 = "uView",
        proj: mat4 = "uProj",
        eye: vec3 = "uEye",
        emissive: f32 = "uEmissive",
        additive: i32 = "uAdditive",
        react: i32 = "uReactOn",
        lit: i32 = "uLit",
        viz: i32 = "uViz",
        soft: i32 = "uSoftOn",
        cubes: i32 = "uLocalCubes" if 1,
        sun_media: f32 = "uSunMedia" if 1,
        local_media: f32 = "uLocalMedia" if 1;
        has: u32,
    }

    /// The particles' velocity.
    ParticleMotionTerms = PARTICLE_MOTION 9, None {
        view: mat4 = "uView",
        proj: mat4 = "uProj",
        prev_vp: mat4 = "uPrevVP",
        eye: vec3 = "uEye",
        jitter: vec2 = "uJitter",
        size: vec2 = "uSize",
        additive: i32 = "uAdditive",
    }

    /// A field of rain, snow or drips: its draw, the cull's walk of it, both at once through task and mesh stages, and its
    /// velocity. What only some of them read goes by a bit of `has`: 1 a draw's screen, 2 the walk, 4 the velocity's two
    /// cameras, 8 the light it falls through.
    WeatherTerms = WEATHER 10, None {
        view: mat4 = "uView",
        proj: mat4 = "uProj",
        cover_vp: mat4 = "uCoverVp",
        vp: mat4 = "uVp" if 4,
        prev_vp: mat4 = "uPrevVP" if 4,
        eye: vec3 = "uEye",
        centre: vec3 = "uCentre",
        fall: vec3 = "uFall",
        tint: vec3 = "uTint",
        extent: vec2 = "uBox",
        quad: vec2 = "uQuad",
        jitter: vec2 = "uJitter" if 4,
        size: vec2 = "uSize" if 4,
        screen: vec2 = "uScreen" if 1,
        phase: f32 = "uPhase",
        time: f32 = "uTime",
        drift: f32 = "uDrift",
        alpha: f32 = "uAlpha",
        soft: f32 = "uSoft",
        back: f32 = "uBack",
        cover_layer: f32 = "uCoverLayer",
        cover_soft: f32 = "uCoverSoft",
        speed: f32 = "uSpeed",
        blur: f32 = "uBlur",
        px_scale: f32 = "uPxScale",
        fall_step: f32 = "uFallStep" if 2,
        kind: i32 = "uKind",
        viz: i32 = "uViz",
        lit: i32 = "uLit",
        count: i32 = "uCount" if 2,
        slot: i32 = "uSlot" if 2,
        cubes: i32 = "uLocalCubes" if 8;
        has: u32,
    }

    /// The rain's and the footfalls' crowns: 1 of `has` is a stage that finds where they land (the draw does too when no
    /// compute stage ran ahead of it), 2 the draw, 4 that compute stage.
    SplashTerms = SPLASH 11, None {
        view: mat4 = "uView",
        proj: mat4 = "uProj",
        cover_vp: mat4 = "uCoverVp" if 1,
        cover_vp_inv: mat4 = "uCoverVpInv" if 1,
        clock: vec4 = "uSplashP",
        map_xf: vec4 = "uWxMapXf" if 1,
        map_p: vec4 = "uWxMapP" if 1,
        foot: each_vec4 [FEET] = "uFoot" if 1,
        eye: vec3 = "uEye",
        centre: vec3 = "uSplashC" if 1,
        tint: vec3 = "uTint",
        velocity: vec2 = "uSplashV" if 1,
        foot_wet: vec2 = "uFootW" if 1,
        screen: vec2 = "uScreen" if 2,
        alpha: f32 = "uAlpha",
        rain: i32 = "uSplashRain",
        lit: i32 = "uLit",
        cubes: i32 = "uLocalCubes",
        late: i32 = "uLate" if 2,
        stand_on: i32 = "uStandOn" if 2,
        pre: i32 = "uSplashPre" if 2,
        viz: i32 = "uViz" if 2,
        crowns: i32 = "uSplashCrowns" if 4,
        pre_viz: i32 = "uWxViz" if 4;
        has: u32,
    }

    /// The snow field's downsample of the cover.
    SnowDownTerms = SNOW_DOWN 12, None {
        size: ivec2 = "uSize",
        gap: f32 = "uGap",
    }

    /// One axis of the snow field's blur.
    SnowBlurTerms = SNOW_BLUR 13, None {
        size: ivec2 = "uSize",
        axis: ivec2 = "uAxis",
        params: vec4 = "uParams",
    }

    /// The wetness map's step over time.
    WetStepTerms = WET_STEP 14, None {
        map_size: ivec2 = "uMapSize",
        step: vec4 = "uStep",
        fill: vec4 = "uFill",
    }

    /// The cover bake scattered into the wetness map.
    WetScatterTerms = WET_SCATTER 15, None {
        cover_vp: mat4 = "uCoverVp",
        cover_vp_inv: mat4 = "uCoverVpInv",
        map_xf: vec4 = "uMapXf",
        map_size: ivec2 = "uMapSize",
        rect_min: ivec2 = "uRectMin",
        basin: vec2 = "uBasin",
    }

    /// The shelter cache's bake.
    ShelterTerms = SHELTER 16, None {
        cover_vp: mat4 = "uCoverVp",
        cover_vp_inv: mat4 = "uCoverVpInv",
        edge: vec4 = "uEdge",
        size: ivec2 = "uSize",
        hollow: f32 = "uHollow",
    }

    /// The weather's noise tile.
    WeatherNoiseTerms = WEATHER_NOISE 17, None {
        size: i32 = "uSize",
    }

    /// The puddles' ripple tile.
    RippleTerms = RIPPLE 18, None {
        time_of_day: i32 = "uTimeOfDay",
        size: i32 = "uSize",
        rate: f32 = "uRate",
    }

    /// The water's surface: the stock stage, or under 1 of `has` the fluid's, whose flow and matter are each draw's own.
    WaterTerms = WATER 19, All, each [("uFlFlow", 4), ("uFlFlowTune", 4), ("uFlMatter", 4)] {
        vp: mat4 = "uVP",
        view: mat4 = "uView",
        proj: mat4 = "uProj",
        flow: vec4 = "uFlFlow" if 1,
        tune: vec4 = "uFlFlowTune" if 1,
        matter: vec4 = "uFlMatter" if 1,
        near_far: vec2 = "uNearFar",
        splash: f32 = "uSplash",
        viz: i32 = "uViz",
        env_ok: i32 = "uEnvOk",
        cubes: i32 = "uLocalCubes",
        capture: i32 = "uCapture" if 1;
        has: u32,
    }

    /// The fluid's splashes and drips. 1 of `has` is the velocity's: last frame's camera, the target's size and the time since.
    FluidSplashTerms = FLUID_SPLASH 20, All {
        vp: mat4 = "uVP",
        view: mat4 = "uView",
        prev_vp: mat4 = "uPrevVP" if 1,
        cam_right: vec3 = "uCamRight",
        cam_up: vec3 = "uCamUp",
        near_far: vec2 = "uNearFar",
        size: vec2 = "uSize" if 1,
        since: f32 = "uSince" if 1,
        cubes: i32 = "uLocalCubes",
        sun_media: f32 = "uSunMedia";
        has: u32,
    }

    /// The lens under water, and wet above it.
    LensTerms = LENS 21, None {
        inv_vp: mat4 = "uInvVp",
        params: vec4 = "uUnderParams",
        eye: vec3 = "uEye",
        tint: vec3 = "uUnderTint",
        cam_right: vec3 = "uUnderCamRight",
        cam_up: vec3 = "uUnderCamUp",
        near_far: vec2 = "uNearFar",
    }

    /// The grass: its blades' draws, and its cards', whose material's colours are each slot's own. 1 of `has` is a colour draw,
    /// 2 the velocity's last frame.
    GrassTerms = GRASS 22, All, each [("uMatDiffuse", 3), ("uMatAmbient", 3)] {
        vp: mat4 = "uVP",
        cover_vp: mat4 = "uCoverVp" if 1,
        sky_vp: mat4 = "uSkyVp" if 1,
        prev_vp: mat4 = "uPrevVP" if 2,
        lod: vec4 = "uLod",
        gust: vec4 = "uAirGust",
        gust_prev: vec4 = "uAirGustPrev" if 2,
        look: vec4 = "uLook" if 1,
        map_xf: vec4 = "uWxMapXf" if 1,
        map_p: vec4 = "uWxMapP" if 1,
        cover_layer: vec4 = "uCoverLayer" if 1,
        edge: vec4 = "uWxEdge" if 1,
        cover_esm: vec4 = "uCoverEsmP" if 1,
        sky_term: vec4 = "uSkyTerm" if 1,
        terrain_at: vec4 = "uTerrainAt" if 1,
        push_window: vec3 = "uPushWindow",
        fade: vec2 = "uFade",
        snow: vec2 = "uSnow",
        terrain_z: vec2 = "uTerrainZ" if 1,
        jitter: vec2 = "uJitter" if 2,
        size: vec2 = "uSize" if 2,
        tuft: f32 = "uTuft",
        tuft_keep: f32 = "uTuftKeep",
        width: f32 = "uWidth",
        cast_width: f32 = "uCastWidth",
        wind_gain: f32 = "uWindGain",
        wind_speed: f32 = "uWindSpeed",
        cut: f32 = "uEdge",
        push_gain: f32 = "uPushGain",
        shade: f32 = "uShade" if 1,
        root_ao: f32 = "uRootAo" if 1,
        ground_tint: f32 = "uGroundTint" if 1,
        cache: f32 = "uWxCache" if 1,
        vertex_lit: i32 = "uVLit",
        cast: i32 = "uCast",
        frame: i32 = "uFrame",
        segments: i32 = "uSegments",
        blades: i32 = "uBlades",
        ground_on: i32 = "uGroundOn",
        soft_edge: i32 = "uSoftEdge",
        ground_viz: i32 = "uGroundViz" if 1,
        viz: i32 = "uViz" if 1,
        lit: i32 = "uLit" if 1,
        cubes: i32 = "uLocalCubes" if 1,
        prev_time: i32 = "uPrevTimeOfDay" if 2;
        has: u32,
    }

    /// The grass's scatter: every patch in view, then the clamp of what it counted (`uClamp` the materials it walks).
    GrassScatterTerms = GRASS_SCATTER 23, None {
        cover_vp: mat4 = "uCoverVp",
        planes: each_vec4 [6] = "uPlanes",
        lod: vec4 = "uLod",
        cover_esm: vec4 = "uCoverEsmP",
        snow_area: vec4 = "uSnowArea",
        snow_map_xf: vec4 = "uSnowMapXf",
        snow_form: vec4 = "uSnowForm",
        eye: vec3 = "uEyePos",
        push_window: vec3 = "uPushWindow",
        fade: vec2 = "uFade",
        clump: vec2 = "uClump",
        snow_lies: vec2 = "uSnowLies",
        blade_cap: ivec2 = "uBladeCap",
        snow_thin: f32 = "uSnowThin",
        near: f32 = "uNear",
        tuft_keep: f32 = "uTuftKeep",
        clamp: i32 = "uClamp",
    }

    /// The air's ribbons and its particles.
    AirTerms = AIR 24, All {
        view: mat4 = "uView",
        proj: mat4 = "uProj",
        material: vec4 = "uMaterial",
        ribbon_tint: vec3 = "uAirRibbonTint",
        light_occ: vec2 = "uLightOcc",
        local_media: f32 = "uLocalMedia",
        sun_media: f32 = "uSunMedia",
        lm_movers: i32 = "uLmMovers",
        cubes: i32 = "uLocalCubes",
        indoors: i32 = "uIndoors",
        soft: i32 = "uSoftOn",
    }

    /// The air's dust, marched.
    AirDustTerms = AIR_DUST 25, Fog {
        hidden: each_i32 [DARK_ROWS] = "uAirHidden",
        material: vec4 = "uMaterial",
        wind: vec4 = "uAirWindDir",
        place_tint: vec4 = "uAirPlaceTint",
        bounds: vec4 = "uAirBoundsXY",
        tiles: ivec3 = "uAirTiles",
        light_occ: vec2 = "uLightOcc",
        local_media: f32 = "uLocalMedia",
        sun_media: f32 = "uSunMedia",
        lm_movers: i32 = "uLmMovers",
        cubes: i32 = "uLocalCubes",
    }

    /// A step of the lightmap's bake: one light of a page, or its coverage.
    BakeTerms = BAKE 26, None {
        light: vec4 = "uBakeLight",
        color: vec3 = "uBakeColor",
        mode: i32 = "uBakeMode",
        cube: i32 = "uBakeCube",
        cubes: i32 = "uLocalCubes",
    }

    /// A band of a baked page into its blocks.
    BakeEncodeTerms = BAKE_ENCODE 27, None {
        region: ivec4 = "uRegion",
        layer: i32 = "uPageLayer",
        band_x: i32 = "uBandX",
    }

    /// The groups of particles whose material gives them a look (`cx_core::formats::mtr::effect::Look`), whose six lanes are each
    /// group's own; the last three are a lit pass's alone.
    ParticleEffectTerms = PARTICLE_EFFECT 28, Fog, each [("uFxBody", 4), ("uFxHeat", 4), ("uFxErode", 4), ("uFxSoot", 4), ("uFxChurn", 4), ("uFxVolume", 4)] {
        view: mat4 = "uView",
        proj: mat4 = "uProj",
        eye: vec3 = "uEye",
        haze: i32 = "uFxHaze",
        lit: i32 = "uLit",
        viz: i32 = "uViz",
        soft: i32 = "uSoftOn",
        cubes: i32 = "uLocalCubes" if 1,
        sun_media: f32 = "uSunMedia" if 1,
        local_media: f32 = "uLocalMedia" if 1;
        has: u32,
    }

    /// The near snow surface's vertices: where it lies (`cx_core::alloy::pass::snow_sheet::SheetPlan`, member for member), then
    /// the weather's terms as the lit stage takes them.
    SnowSheetTerms = SNOW_SHEET 29, None {
        grid: each_vec4 [2] = "uSheetGrid",
        focus: vec4 = "uSheetFocus",
        area: vec4 = "uSheetArea",
        water: each_vec4 [4] = "uSheetWaterBox",
        water_z: vec4 = "uSheetWaterZ",
        items: each_vec4 [64] = "uSheetItem",
        item_z: each_vec4 [16] = "uSheetItemZ",
        count: ivec2 = "uSheetCount",
        cover_vp: mat4 = "uCoverVp",
        cover_inv: mat4 = "uCoverVpInv",
        weather: vec4 = "uWeather",
        snow_look: vec4 = "uSnowLook",
        snow_light: vec4 = "uSnowLight",
        snow_pom: vec4 = "uSnowPom",
        cover_layer: vec4 = "uCoverLayer",
        edge: vec4 = "uWxEdge",
        run: vec4 = "uWxRun",
        track_bounds: vec4 = "uTrackBounds",
        cover_esm: vec4 = "uCoverEsmP",
        snow_area: vec4 = "uSnowArea",
        snow_map: vec4 = "uSnowMapXf",
        snow_form: vec4 = "uSnowForm",
        eye: vec3 = "uEyePos",
        cache: f32 = "uWxCache",
    }
}

/// A content sky's own parameters, a value and a switch a lane.
mod sky_lanes {
    use super::*;

    pub fn names(each: &mut dyn FnMut(&str)) {
        for i in 0..64 {
            each(&format!("cxSkyOn{i}"));
            each(&format!("cxSkyP{i}"));
        }
    }

    pub fn write(t: &SkyTerms, b: &mut Block<'_>, next: &mut dyn FnMut() -> Loc) {
        let bit = |m: &[u32; 2], i: usize| m[i / 32] >> (i % 32) & 1;
        for (i, v) in t.lanes.iter().enumerate() {
            let (on, val) = (next(), next());
            if bit(&t.lanes_used, i) != 0 {
                b.i32(on, bit(&t.lanes_on, i) as i32);
                b.vec4(val, *v);
            }
        }
    }
}

impl Effect for NativeTerms {
    const KIND: u32 = kind::STAGE_PASS;
    const FEAT: Feat = Feat::All;
    const OWN: &'static [(&'static str, usize)] = &[];

    fn names(each: &mut dyn FnMut(&str)) {
        NativeLocs::NAMES.iter().for_each(|n| each(n));
    }

    fn write(&self, b: &mut Block<'_>, at: &[Loc]) {
        if let Ok(at) = <[Loc; 8]>::try_from(at) {
            NativeLocs::at(at).write(b, self);
        }
    }
}

struct Kind {
    id: u32,
    bytes: usize,
    feat: Feat,
    own: &'static [(&'static str, usize)],
    names: fn(&mut dyn FnMut(&str)),
    write: fn(&[u8], &mut Block<'_>, &[Loc]),
}

impl Kind {
    const fn of<T: Effect>() -> Self {
        Self { id: T::KIND, bytes: size_of::<T>(), feat: T::FEAT, own: T::OWN, names: T::names, write: write_of::<T> }
    }
}

/// `terms` is `size_of::<T>()` bytes: [`Resolved::write`] checked it.
fn write_of<T: Effect>(terms: &[u8], b: &mut Block<'_>, at: &[Loc]) {
    bytemuck::pod_read_unaligned::<T>(terms).write(b, at);
}

/// The size of `kind`'s terms, 0 for none.
pub fn bytes_of(kind: u32) -> usize {
    KINDS.iter().find(|k| k.id == kind).map_or(0, |k| k.bytes)
}

/// What one fill reads.
#[derive(Clone, Copy)]
pub struct Call<'a> {
    pub kind: u32,
    /// The kind's struct, as bytes.
    pub terms: &'a [u8],
    /// Needed by a kind that takes any of it.
    pub feat: Option<&'a FeatTerms>,
    /// A program built from a native stage takes that stage's frame terms.
    pub native: Option<&'a NativeTerms>,
}

/// Where one program keeps a kind's terms.
pub struct Resolved {
    kind: &'static Kind,
    at: Vec<Loc>,
    feat: FeatLocs,
    native: NativeLocs,
    /// Where [`Effect::OWN`] sits.
    own: Vec<Loc>,
}

impl Resolved {
    /// `None` for no kind. Cold: once per program and kind.
    pub fn of(kind: u32, p: &Loose) -> Option<Self> {
        let kind = KINDS.iter().find(|k| k.id == kind)?;
        let mut at = Vec::new();
        (kind.names)(&mut |n| at.push(p.loc(n)));
        let (feat, native) = (FeatLocs::of(&|n| p.loc(n)), NativeLocs::of(&|n| p.loc(n)));
        Some(Self { kind, at, feat, native, own: kind.own.iter().map(|(n, _)| p.loc(n)).collect() })
    }

    /// `c` into `p`'s zeroed block, its names resolved in `kept` at the first call of its kind. `None` for a call its kind
    /// refuses. Hot: allocates nothing past the first.
    pub fn fill<'p>(kept: &mut Option<Self>, p: &'p mut Loose, c: &Call<'_>) -> Option<&'p [u8]> {
        if kept.as_ref().is_none_or(|e| e.kind.id != c.kind) {
            *kept = Self::of(c.kind, p);
        }
        let e = kept.as_ref().filter(|e| e.takes(c))?;
        Some(p.write(|b| e.write(b, c)))
    }

    /// How many words a draw has of its own.
    pub fn own_words(&self) -> usize {
        self.kind.own.iter().map(|&(_, n)| n).sum()
    }

    /// One draw's own members, [`Self::own_words`] of them, over a block already filled.
    pub fn write_own(&self, b: &mut Block<'_>, mut words: &[f32]) {
        for (&at, &(_, n)) in self.own.iter().zip(self.kind.own) {
            let (v, rest) = words.split_at(n.min(words.len()));
            words = rest;
            if let &[x] = v {
                b.f32(at, x);
            } else if let Ok(v) = <[f32; 3]>::try_from(v) {
                b.vec3(at, v);
            } else if let Ok(v) = <[f32; 4]>::try_from(v) {
                b.vec4(at, v);
            }
        }
    }

    /// Is `c` everything the kind reads?
    pub fn takes(&self, c: &Call<'_>) -> bool {
        let whole = match self.kind.feat {
            Feat::None => true,
            Feat::Fog => c.feat.is_some() || !self.feat.fogs(),
            Feat::All => c.feat.is_some(),
        };
        whole && c.terms.len() == self.kind.bytes
    }

    /// `c`, which the kind [`Self::takes`], into the zeroed block. Hot: allocates nothing.
    pub fn write(&self, b: &mut Block<'_>, c: &Call<'_>) {
        (self.kind.write)(c.terms, b, &self.at);
        match (self.kind.feat, c.feat) {
            (Feat::All, Some(f)) => {
                self.feat.write(b, f);
                self.feat.write_no_target(b, f);
            }
            (Feat::Fog, Some(f)) => self.feat.write_fog(b, f),
            _ => {}
        }
        if let Some(n) = c.native {
            self.native.write(b, n);
        }
    }
}

#[cfg(test)]
mod tests;
