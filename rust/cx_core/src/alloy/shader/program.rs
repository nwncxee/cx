//! The program table: what each of the renderer's programs is made of ([`resolve`]) and how its text becomes Vulkan's
//! ([`translate`]). A request is in two halves. Resolving asks the resource chain and so is the game thread's; what it
//! gives is plain text, and translating that takes no [`Source`], so no thread can reach the engine from there.

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::String;

use super::Log;
use super::edits::{after_version, bindless, deferred, deferred_no_sun, define, instanced, without_sun_soft};
use super::overrides::{self, Source, Stage};
use super::source::get;
use super::splice::{self, Ask};
use super::surfaces::Surfaces;
use super::tokens::{self, Sizes};
use super::units::Units;
use crate::alloy::core::renderer_contract::{ac_flare_safe, ac_slot_safe};
use crate::graphics::vk::glsl::{GlslProgramOut, glsl_translate_graphics, glsl_translate_mesh};

/// A program by name, numbered as the shim's `ProgId` and, from [`Id::Halos`], its `ProgEffect` are.
#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Id {
    Fullbright,
    Lit,
    LitDeferred,
    LitBlended,
    LitOitFoliage,
    Depth,
    DepthKey,
    DepthFeat,
    FullbrightGlow,
    LitGlow,
    SkyDome,
    LitDeferredNoSun,
    LitDeferredNoSoft,
    Decal,
    Water,
    WaterFluid,
    FluidObs,
    SpillFloor,
    /// The colour of the ground from above, for the grass.
    GroundColour,
    HighlightMask,
    GlowOcclude,
    Motion,
    Grass,
    GrassBlade,
    /// The blades past the near ones, a triangle each: lit by their tuft where their vertices are made.
    GrassBladeFar,
    GrassDepth,
    GrassBladeDepth,
    GrassMotion,
    GrassBladeMotion,
    /// The lit pair's transmission twin: what a material declaring `CxTransmission` draws with.
    Glass,
    Halos,
    HighlightGlow,
    Beams,
    Particles,
    ParticleMotion,
    /// The particles of an emitter whose material asks for a look of its own (`CxEffect`).
    ParticleEffect,
    Rain,
    Snow,
    RainMesh,
    SnowMesh,
    Splashes,
    RainMotion,
    StormSky,
    StormBolts,
    AirParticles,
    AirRibbons,
    AirDustUp,
    FluidSplash,
    FluidUnderwater,
    /// The free fluids' parcels, into the velocity frame generation moves what it makes by.
    SpillMotion,
    /// Not a program: the lit pair ahead of its splice, which a content pair is made from.
    ContentLit,
    /// The layered shadow caster, and the one that punches a cutout's holes.
    CasterDepth,
    CasterMasked,
    /// The lightmap bake, with a geometry stage of its own.
    LightmapBake,
    /// The view of the prepass's ids.
    IdView,
    /// The near snow surface: its own vertices under the lit ground's deferred stage, and the depth it lays first.
    SnowSheet,
    SnowSheetDepth,
}

/// Every id, by its number.
pub const IDS: [Id; 57] = [
    Id::Fullbright,
    Id::Lit,
    Id::LitDeferred,
    Id::LitBlended,
    Id::LitOitFoliage,
    Id::Depth,
    Id::DepthKey,
    Id::DepthFeat,
    Id::FullbrightGlow,
    Id::LitGlow,
    Id::SkyDome,
    Id::LitDeferredNoSun,
    Id::LitDeferredNoSoft,
    Id::Decal,
    Id::Water,
    Id::WaterFluid,
    Id::FluidObs,
    Id::SpillFloor,
    Id::GroundColour,
    Id::HighlightMask,
    Id::GlowOcclude,
    Id::Motion,
    Id::Grass,
    Id::GrassBlade,
    Id::GrassBladeFar,
    Id::GrassDepth,
    Id::GrassBladeDepth,
    Id::GrassMotion,
    Id::GrassBladeMotion,
    Id::Glass,
    Id::Halos,
    Id::HighlightGlow,
    Id::Beams,
    Id::Particles,
    Id::ParticleMotion,
    Id::ParticleEffect,
    Id::Rain,
    Id::Snow,
    Id::RainMesh,
    Id::SnowMesh,
    Id::Splashes,
    Id::RainMotion,
    Id::StormSky,
    Id::StormBolts,
    Id::AirParticles,
    Id::AirRibbons,
    Id::AirDustUp,
    Id::FluidSplash,
    Id::FluidUnderwater,
    Id::SpillMotion,
    Id::ContentLit,
    Id::CasterDepth,
    Id::CasterMasked,
    Id::LightmapBake,
    Id::IdView,
    Id::SnowSheet,
    Id::SnowSheetDepth,
];

impl Id {
    pub fn of(n: u32) -> Option<Self> {
        IDS.get(n as usize).copied()
    }

    /// Is there a text of this program for frames of surfaces `on`? The one with the soft sun in it needs its registers for
    /// that, and only without the rain does it run faster; what draws dry and rainy frames has no sun of its own.
    pub const fn takes(self, on: Surfaces) -> bool {
        match on {
            Surfaces::Any => true,
            Surfaces::Dry | Surfaces::Rain => matches!(self, Self::LitDeferredNoSun | Self::LitDeferredNoSoft),
            Surfaces::Snow => matches!(self, Self::LitDeferred | Self::LitDeferredNoSun | Self::LitDeferredNoSoft),
        }
    }
}

/// The attachments a program's fragment stage writes. Every program is built for all of its own; a stage cut down to
/// the target it is drawn into would be another variant, and another cache entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Targets(u8);

impl Targets {
    pub const ALL: Self = Self(0xff);
}

/// Which form of a program is asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Variant {
    pub targets: Targets,
    /// What the surfaces it draws wear, for a program that has a text for them ([`Id::takes`]).
    pub on: Surfaces,
}

impl Variant {
    pub const PLAIN: Self = Self { targets: Targets::ALL, on: Surfaces::Any };

    /// From the shim's word: the attachment mask, which has one value, and over it the surfaces.
    pub const fn of(word: u32) -> Option<Self> {
        match (word & 0xff, Surfaces::of(word >> 8)) {
            (0xff, Some(on)) => Some(Self { targets: Targets::ALL, on }),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Key {
    pub id: Id,
    pub variant: Variant,
}

impl Key {
    /// From the shim's words; `None` for a program there is none of.
    pub fn of(id: u32, variant: u32) -> Option<Self> {
        let key = Self { id: Id::of(id)?, variant: Variant::of(variant)? };
        key.id.takes(key.variant.on).then_some(key)
    }
}

/// How a program is asked for.
#[derive(Clone, Copy)]
pub struct Opts<'a> {
    /// The shipped stages, whatever overrides them. Regions of theirs still splice.
    pub embedded: bool,
    /// Hold the log lines back.
    pub quiet: bool,
    pub sizes: &'a Sizes,
}

/// What a device settles about a program's text.
#[derive(Clone, Copy, Debug, Default)]
pub struct DeviceOpts {
    /// Uniform blocks that can be are laid out `scalar`.
    pub scalar_blocks: bool,
}

/// A program's stages as GL would compile them. `task` is empty but for a mesh program, whose mesh stage is `vs`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ResolvedText {
    pub task: String,
    pub vs: String,
    /// The lightmap bake's geometry stage, Vulkan's already; empty for any other program.
    pub geom: String,
    pub fs: String,
    /// An override was read and stood down for the shipped stages, by a contract of this program's own.
    pub fell_back: bool,
}

/// Why a velocity program of the grass has no text.
pub const NO_SWAY: &str = "its vertex stage does not put last frame's blade back (an override without the sway's velocity arm)";

/// Why the far blades have no program of their own: they are drawn with the near ones'.
pub const NO_FAR: &str = "its stages do not light a blade by its tuft (an override without the far arm)";

/// Why the near snow surface has no program: it is shaded as the ground beside it is, or not drawn.
pub const NO_SHEET: &str = "its fragment stage does not shade a snow surface (an override without the CX_SNOW_SHEET arm)";
/// The define the near snow surface is shaded under.
const SHEET: &str = "CX_SNOW_SHEET";

/// The bindings `id`'s samplers take by name.
fn units(id: Id) -> BTreeMap<String, u32> {
    let table = match id {
        Id::CasterDepth | Id::CasterMasked => return [("uTex".into(), 0)].into(),
        Id::IdView => return [("uId".into(), 0)].into(),
        Id::Grass
        | Id::GrassBlade
        | Id::GrassBladeFar
        | Id::GrassDepth
        | Id::GrassBladeDepth
        | Id::GrassMotion
        | Id::GrassBladeMotion => Units::Grass,
        Id::Halos => Units::Halo,
        _ => Units::World,
    };
    table.table()
}

/// Does `id` keep GL's window depth: a shadow map's, or a stage with no depth of the world's to write?
fn gl_depth(id: Id) -> bool {
    matches!(id, Id::CasterDepth | Id::CasterMasked | Id::LightmapBake | Id::IdView)
}

/// Does `id` draw wash batches, and so add the batch's pull to its clip z? The colour phase's programs, the alpha-tested
/// depth stage (for blended front and back depth sweeps), the highlight mask and the glow's occluder. The prepass pushes
/// a zero pull.
fn pulled(id: Id) -> bool {
    matches!(
        id,
        Id::Fullbright
            | Id::Lit
            | Id::LitDeferred
            | Id::LitDeferredNoSun
            | Id::LitDeferredNoSoft
            | Id::LitBlended
            | Id::LitOitFoliage
            | Id::DepthFeat
            | Id::FullbrightGlow
            | Id::LitGlow
            | Id::HighlightMask
            | Id::GlowOcclude
    )
}

/// One of the table's stage pairs by resref.
#[derive(Clone, Copy)]
struct Files(&'static str, &'static str);

const FULLBRIGHT: Files = Files("cx_own_vs", "cx_own_fs");
const LIT: Files = Files("cx_ownlit_vs", "cx_ownlit_fs");
const WATER: Files = Files("cx_water_vs", "cx_water_fs");
const CARDS: Files = Files("cx_grass_vs", "cx_grass_fs");
const BLADES: Files = Files("cx_gblade_vs", "cx_gblade_fs");
const HALO: Files = Files("cx_halo_vs", "cx_halo_fs");
const RAIN: Files = Files("cx_weather_vs", "cx_rain_fs");
const SNOW: Files = Files("cx_weather_vs", "cx_snow_fs");
const RAIN_MESH: Files = Files("cx_wx_mesh", "cx_rain_fs");
const SNOW_MESH: Files = Files("cx_wx_mesh", "cx_snow_fs");
const SPLASH: Files = Files("cx_splash_vs", "cx_splash_fs");
const STORM: Files = Files("cx_storm_v", "cx_storm_f");
const PARTICLE: Files = Files("cx_part_v", "cx_part_f");

/// The define an unlit stage reflects a part's environment map under.
const REFLECTS: &str = "CX_UNLIT_ENV 1";
/// The define a glow-layer twin compiles under.
const GLOW: &str = "CX_GLOW_WRITE 1";
/// The define the far blades compile under.
const FAR: &str = "CX_GRASS_FAR";
/// The define a velocity program compiles under.
const MOTION: &str = "CX_MOTION 1";
/// The define that compiles the per-vertex light rig out of a depth or velocity variant's grass vertex stage, whose fragment
/// half never reads it: NVIDIA's pipeline compiler crashes eliminating the rig as dead.
const UNLIT: &str = "CX_GRASS_UNLIT 1";

struct Ctx<'a> {
    what: String,
    opts: Opts<'a>,
    chain: &'a mut dyn Source,
    log: &'a mut dyn Log,
}

impl Ctx<'_> {
    /// The shipped stage `resref`.
    fn own(&mut self, resref: &str) -> String {
        get(&format!("{resref}.glsl"), self.log)
    }

    fn shipped(&mut self, f: Files) -> (String, String) {
        (self.own(f.0), self.own(f.1))
    }

    /// Pair `f` once the chain has had its say, and whether a stage override won either stage.
    fn pair(&mut self, f: Files, what: &str) -> (String, String, bool) {
        let (vs, fs) = self.shipped(f);
        if self.opts.embedded {
            return (vs, fs, false);
        }
        let (v, f) = (Stage { resref: f.0, embedded: &vs }, Stage { resref: f.1, embedded: &fs });
        let p = overrides::pair(v, f, self.chain, what, self.opts.quiet, self.log);
        (p.vs.unwrap_or(vs), p.fs.unwrap_or(fs), p.staged)
    }

    /// Stage `resref` once the chain has had its say, with no contract to keep.
    fn stage(&mut self, resref: &str) -> String {
        let over = if self.opts.embedded { None } else { self.chain.shd(resref).text() };
        match over {
            Some(o) => overrides::swap(&o, self.chain, self.log).unwrap_or(o),
            None => self.own(resref),
        }
    }

    /// `src` with the chain's libraries in it.
    fn libs(&mut self, src: String) -> String {
        if self.opts.embedded {
            return src;
        }
        overrides::swap(&src, self.chain, self.log).unwrap_or(src)
    }

    /// The lit pair after the stage overrides and the library swaps, ahead of the splice: what the lit programs and the
    /// content pairs start from. The pair comes first, since the bindless rewrite is a fact about both halves: it is
    /// made only when no override won either stage. A library swap (the silhouette look) keeps the shipped stages and so
    /// keeps the rewrite.
    fn lit(&mut self) -> (String, String) {
        if !self.opts.embedded && let Some(kept) = self.chain.lit_pair() {
            return kept;
        }
        let what = self.what.clone();
        let (vs, fs, staged) = self.pair(LIT, &what);
        let fs = if staged { fs } else { bindless(&vs, &fs) };
        if !self.opts.embedded {
            self.chain.keep_lit_pair(&vs, &fs);
        }
        (vs, fs)
    }

    /// A stage's compile-time text: the vanilla splice, then the sizes. `host` translates its content regions.
    fn finish(&mut self, src: &str, host: bool) -> String {
        let ask = Ask { what: &self.what, quiet: self.opts.quiet, from_content: true, host };
        let spliced = splice::splice(src, ask, self.chain, self.log);
        self.sized(spliced.as_ref().map_or(src, |s| &s.text))
    }

    fn sized(&self, src: &str) -> String {
        tokens::expand(src, self.opts.sizes)
    }

    /// The grass pair, back to the shipped text when an override still encodes to display space or draws no tufts. The cards' own text
    /// stands in from the file under their stage's.
    fn grass(&mut self, blades: bool) -> (String, String, bool) {
        let (f, what) = if blades { (BLADES, "GrassField Vulkan Blades") } else { (CARDS, "GrassField Vulkan Cards") };
        let (vs, fs, _) = self.pair(f, what);
        let linear = !fs.contains("CxRevert") && !fs.contains("CxSoftClip");
        // a blade stage has to count out its tuft: one written for a blade a record would make one blade of all its vertices
        let fits = if blades { vs.contains("uBlades") } else { ac_slot_safe(fs.as_bytes(), &[b"uTex"]) };
        if self.opts.embedded || (linear && fits) {
            return (vs, fs, false);
        }
        let vs = self.own(if blades { BLADES.0 } else { "cx_grass_v" });
        (vs, self.own(f.1), true)
    }
}

/// Program `key`'s stages as GL would compile them, or why there are none. Game thread, but for `opts.embedded` over a
/// chain that answers nothing.
pub fn resolve(key: Key, opts: Opts, chain: &mut dyn Source, log: &mut dyn Log) -> Result<ResolvedText, &'static str> {
    let id = key.id;
    let mut text = stages(id, &mut Ctx { what: label(id), opts, chain, log })?;
    if key.variant.on != Surfaces::Any {
        text.fs = key.variant.on.cut(&text.fs);
    }
    Ok(text)
}

/// What the log calls `id`.
fn label(id: Id) -> String {
    match id {
        Id::ContentLit => "VkPrograms content lit pair".into(),
        Id::LightmapBake => "LightmapBake vk bake".into(),
        _ => format!("VkPrograms {id:?}"),
    }
}

fn stages(id: Id, c: &mut Ctx) -> Result<ResolvedText, &'static str> {
    let pair = |vs, fs| Ok(ResolvedText { vs, fs, ..Default::default() });
    match id {
        Id::Fullbright | Id::FullbrightGlow | Id::SkyDome => {
            let what = c.what.clone();
            let (mut vs, mut fs, _) = c.pair(FULLBRIGHT, &what);
            // the sky dome's records live in the reserved block, which carries no handle row: its program keeps the bound
            // declaration and takes the unit the pass binds
            if id != Id::SkyDome {
                fs = bindless(&vs, &fs);
                // one half hands the other what it reflects, so an override written before either did keeps both without
                // it; a stage that is not read by handles has no map to reflect
                if fs.contains("#define uFlowTex ") && [&vs, &fs].iter().all(|t| t.contains("#ifdef CX_UNLIT_ENV")) {
                    (vs, fs) = (define(&vs, REFLECTS), define(&fs, REFLECTS));
                }
            }
            if id == Id::FullbrightGlow {
                fs = define(&fs, GLOW);
            }
            pair(c.finish(&vs, true), c.finish(&fs, true))
        }
        Id::Lit
        | Id::LitDeferred
        | Id::LitDeferredNoSun
        | Id::LitDeferredNoSoft
        | Id::LitBlended
        | Id::LitOitFoliage
        | Id::LitGlow
        | Id::Glass
        | Id::Decal => {
            let (vs, fs) = c.lit();
            let fs = lit_variant(id, fs);
            pair(c.finish(&vs, false), c.finish(&fs, false))
        }
        Id::ContentLit => {
            let (vs, fs) = c.lit();
            pair(vs, fs)
        }
        Id::Water => {
            let what = c.what.clone();
            let (vs, fs, _) = c.pair(WATER, &what);
            pair(c.finish(&vs, true), c.finish(&fs, true))
        }
        Id::SnowSheet => {
            let (_, fs) = c.lit();
            if !fs.contains(SHEET) {
                return Err(NO_SHEET);
            }
            let fs = define(&deferred(&fs), &format!("{SHEET} 1"));
            let vs = c.own("cx_snowsheet_v");
            pair(c.finish(&vs, true), c.finish(&fs, false))
        }
        Id::SnowSheetDepth => fixed(c, "cx_snowsheet_v", "cx_depth_f"),
        Id::WaterFluid => fixed(c, "cx_flwater_vs", "cx_flwater_fs"),
        Id::Motion => fixed(c, "cx_motion_v", "cx_motion_f"),
        Id::HighlightMask => fixed(c, "cx_depth_v", "cx_hilitemask_f"),
        Id::Depth => fixed(c, "cx_depth_v", "cx_depth_f"),
        Id::DepthKey => fixed(c, "cx_depthkey_v", "cx_depthkey_f"),
        Id::FluidObs | Id::SpillFloor | Id::GroundColour => {
            let fs = match id {
                Id::FluidObs => "cx_flobs_f",
                Id::SpillFloor => "cx_spfloor_f",
                _ => "cx_ground_f",
            };
            let (vs, fs) = c.shipped(Files("cx_flobs_v", fs));
            let fs = bindless(&vs, &fs);
            pair(c.finish(&vs, true), c.finish(&fs, true))
        }
        Id::GlowOcclude | Id::DepthFeat => {
            let (vs, _) = c.lit();
            let own = c.own(if id == Id::GlowOcclude { "cx_glowoccl_f" } else { "cx_depthfeat_f" });
            let fs = bindless(&vs, &own);
            let (vs, fs) = (c.libs(vs), c.libs(fs));
            pair(c.finish(&vs, true), c.finish(&fs, true))
        }
        Id::Grass | Id::GrassBlade => {
            let (vs, fs, fell_back) = c.grass(id == Id::GrassBlade);
            Ok(ResolvedText { vs: c.finish(&instanced(&vs), true), fs: c.finish(&fs, true), fell_back, ..Default::default() })
        }
        Id::GrassBladeFar => {
            let (vs, fs, fell_back) = c.grass(true);
            if !(vs.contains(FAR) && fs.contains(FAR)) {
                return Err(NO_FAR);
            }
            let far = |s: &str| define(s, &format!("{FAR} 1"));
            Ok(ResolvedText { vs: c.finish(&instanced(&far(&vs)), true), fs: c.finish(&far(&fs), true), fell_back, ..Default::default() })
        }
        Id::GrassDepth | Id::GrassBladeDepth | Id::GrassMotion | Id::GrassBladeMotion => {
            let blades = matches!(id, Id::GrassBladeDepth | Id::GrassBladeMotion);
            let motion = matches!(id, Id::GrassMotion | Id::GrassBladeMotion);
            // the colour pair's vertex text, so an override sways both alike
            let (vs, _, fell_back) = c.grass(blades);
            let mut fs = c.own(if blades { "cx_gblade_df" } else { "cx_grassdepth_f" });
            // An override without it links cleanly, writes nothing to the velocity outputs and leaves the camera's
            // field standing over every blade, which is the smear the sweep exists to remove. The terms are named, so
            // an override may restyle the sway as long as it says where last frame's is.
            if motion && !(vs.contains("CxGrassSway(CxPrevClock() * uWindSpeed, phase)") && vs.contains("vPrev = uPrevVP")) {
                return Err(NO_SWAY);
            }
            let mut vs = define(&vs, UNLIT);
            if motion {
                (vs, fs) = (define(&vs, MOTION), define(&fs, MOTION));
            }
            Ok(ResolvedText { vs: c.finish(&instanced(&vs), true), fs: c.finish(&fs, true), fell_back, ..Default::default() })
        }
        Id::LightmapBake => Ok(bake(c)),
        _ => Ok(effect(id, c)),
    }
}

/// The bake's per-rect terms on the push block: a light step is hundreds of draws, past what a loose block for each would
/// leave of the arena. In the push block's own words, in its order: the slot, the rect's origin and scale, the disc's floor,
/// the channel and the depth step.
const BAKE_PUSH: &str = "layout(push_constant) uniform CxBatch { int uDrawBase; float uAlphaCut; int uSsaoOn; float uAoDirect; \
int uDecal; int uSolid; int uOitGob; float uPull; };\n#define uBakeDepth (float(uSsaoOn) / 65536.0)\n";

fn bake(c: &mut Ctx) -> ResolvedText {
    let what = c.what.clone();
    let mut stage = |file: &str| {
        let own = c.own(file);
        let lib = if c.opts.embedded { None } else { overrides::lib(&own, c.chain, &what, c.opts.quiet, c.log) };
        c.finish(&lib.unwrap_or(own), true)
    };
    let (vs, geom, fs) = (stage("cx_bake_v"), stage("cx_bake_g"), stage("cx_bake_f"));
    let vs = vs.replace("uniform int uSlot;", "uniform int uDrawBase;\n#define uSlot uDrawBase\n").replace(
        "uniform vec4 uRect;",
        "uniform int uDecal;\nuniform int uSolid;\nuniform float uAlphaCut;\n\
         #define uRect vec4(float(uDecal), float(uSolid), uAlphaCut, 0.0)\n",
    );
    let fs = fs
        .replace("uniform int uBakeChan;", "uniform int uOitGob;\n#define uBakeChan uOitGob\n")
        .replace("uniform float uLocalSoftWorld;", "uniform float uAoDirect;\n#define uLocalSoftWorld uAoDirect\n");
    let geom = after_version(&geom.replace("uniform float uBakeDepth;", ""), BAKE_PUSH);
    ResolvedText { vs, geom, fs, ..Default::default() }
}

/// A pair nothing overrides.
fn fixed(c: &mut Ctx, vs: &'static str, fs: &'static str) -> Result<ResolvedText, &'static str> {
    let (vs, fs) = c.shipped(Files(vs, fs));
    Ok(ResolvedText { vs: c.finish(&vs, true), fs: c.finish(&fs, true), ..Default::default() })
}

fn lit_variant(id: Id, fs: String) -> String {
    match id {
        Id::LitDeferred => deferred(&fs),
        Id::LitDeferredNoSun => deferred_no_sun(&fs),
        Id::LitDeferredNoSoft => deferred(&without_sun_soft(&fs)),
        Id::LitOitFoliage => define(&without_sun_soft(&fs), "CX_OIT_FOLIAGE 1"),
        Id::LitBlended | Id::LitGlow | Id::Glass => {
            let lean = define(&define(&without_sun_soft(&fs), "CX_NO_HOT 1"), "CX_BLENDED_LIT 1");
            match id {
                Id::LitGlow => define(&lean, GLOW),
                Id::Glass => define(&lean, "CX_GLASS 1"),
                _ => lean,
            }
        }
        Id::Decal => define(&fs, "CX_DECAL_WRITE 1"),
        _ => fs,
    }
}

/// The effects' draws: they take their sizes and splice nothing.
fn effect(id: Id, c: &mut Ctx) -> ResolvedText {
    let mut out = ResolvedText::default();
    (out.vs, out.fs) = match id {
        Id::Halos => {
            let (vs, fs, _) = c.pair(HALO, "Halos");
            // an override from before the element chain
            out.fell_back = !c.opts.embedded && !ac_flare_safe(vs.as_bytes(), fs.as_bytes());
            if out.fell_back { c.shipped(HALO) } else { (vs, fs) }
        }
        Id::Rain | Id::Snow => {
            let (vs, fs, _) = c.pair(if id == Id::Snow { SNOW } else { RAIN }, "Weather");
            (vs, fs)
        }
        Id::RainMesh | Id::SnowMesh => {
            out.task = c.stage("cx_wx_task");
            let (ms, fs, _) = c.pair(if id == Id::SnowMesh { SNOW_MESH } else { RAIN_MESH }, "Weather mesh");
            (ms, fs)
        }
        Id::Splashes => {
            let (vs, fs, _) = c.pair(SPLASH, "Weather splash");
            (vs, fs)
        }
        Id::RainMotion => {
            let (vs, _, _) = c.pair(RAIN, "Weather");
            (define(&vs, MOTION), c.own("cx_wx_mot_f"))
        }
        Id::StormSky => (c.own("cx_post_vs"), c.stage("cx_stormsky_f")),
        Id::StormBolts => {
            let (vs, fs, _) = c.pair(STORM, "Storm bolts");
            (vs, fs)
        }
        Id::ParticleMotion => {
            let (vs, fs) = c.shipped(PARTICLE);
            (define(&vs, MOTION), define(&fs, MOTION))
        }
        Id::ParticleEffect => c.shipped(Files("cx_partfx_v", "cx_partfx_f")),
        Id::AirDustUp => {
            let (vs, fs) = c.shipped(Files("cx_fullscreen_v", "cx_airdustup"));
            (vs, define(&fs, AIR_DIV))
        }
        Id::CasterDepth => c.shipped(Files("cx_castlayer_v", "cx_cast_f")),
        Id::CasterMasked => {
            let (vs, fs) = c.shipped(Files("cx_castlaymask_v", "cx_castmask_f"));
            let fs = bindless(&vs, &fs);
            (vs, fs)
        }
        Id::IdView => c.shipped(Files("cx_fullscreen_v", "cx_idviz_f")),
        Id::HighlightGlow => c.shipped(Files("cx_gobglow_v", "cx_gobglow_f")),
        Id::Beams => c.shipped(Files("cx_beamdb_v", "cx_beam_f")),
        Id::AirParticles => c.shipped(Files("cx_airpart_v", "cx_airpart_f")),
        Id::AirRibbons => c.shipped(Files("cx_airribbon_v", "cx_airribbon_f")),
        Id::FluidSplash => c.shipped(Files("cx_flpart_vs", "cx_flpart_fs")),
        Id::SpillMotion => {
            let (vs, fs) = c.shipped(Files("cx_flpart_vs", "cx_flpart_mot_f"));
            (define(&vs, MOTION), fs)
        }
        Id::FluidUnderwater => c.shipped(Files("cx_post_vs", "cx_flunder_fs")),
        _ => c.shipped(PARTICLE),
    };
    for stage in [&mut out.task, &mut out.vs, &mut out.fs] {
        *stage = c.sized(stage);
    }
    out
}

/// How much coarser than the screen the air's dust is, as the stages that read it are told.
const AIR_DIV: &str = "CX_AIR_DIV 4";

/// `text` as Vulkan GLSL: its loose uniforms in a block, its samplers on the units `key`'s program binds, its depth the
/// world's reversed one but for a program that keeps GL's. A geometry stage is Vulkan's as it is resolved. Any thread.
pub fn translate(key: Key, text: &ResolvedText, device: DeviceOpts) -> GlslProgramOut {
    let units = units(key.id);
    if matches!(key.id, Id::RainMesh | Id::SnowMesh) {
        return glsl_translate_mesh(&text.task, &text.vs, &text.fs, &units, device.scalar_blocks);
    }
    glsl_translate_graphics(&text.vs, &text.fs, &units, gl_depth(key.id), &[], 0, pulled(key.id), device.scalar_blocks)
}
