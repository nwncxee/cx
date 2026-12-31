//! The compute dispatches, and the two full-screen pairs whose every term is a member of their pass's own block: what each
//! one's text is made of and what stands in for it when an override is lost. In two halves as the program table is:
//! [`resolve`] asks the resource chain and is the game thread's; [`translate`] is given plain text.

use alloc::borrow::ToOwned;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use super::edits::define;
use super::overrides::{self, Lookup, Source, Stage, blocks_safe};
use super::program::DeviceOpts;
use super::source::get;
use super::splice::{self, Ask};
use super::tokens::{self, Sizes};
use super::units::Units;
use super::{Log, stages};
use crate::alloy::core::renderer_contract::ac_record_safe;
use crate::alloy::pass::weather::REC_CAP;
use crate::graphics::vk::glsl::translator::PushTailMember;
use crate::graphics::vk::glsl::types::PUSH_FILL_INT;
use crate::graphics::vk::glsl::{GlslProgramOut, glsl_translate_compute, glsl_translate_graphics};

/// The floats a `CxDraw` and a `CxChart` record hold (the shim's `AlloyRenderer.DrawFloats`, `LightmapBake.RecFloats`).
pub const DRAW_FLOATS: i32 = 72;
pub const CHART_FLOATS: usize = 8;

/// Who a dispatch's log lines are from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Who {
    Renderer,
    Cull,
    Gather,
    Bloom,
    Ssao,
    Motion,
}

impl Who {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Renderer => "AlloyRenderer",
            Self::Cull => "CullPassVk",
            Self::Gather => "CasterGatherVk",
            Self::Bloom => "PostChainVk",
            Self::Ssao => "SsaoPassVk",
            Self::Motion => "MotionVectors",
        }
    }
}

/// A text in Vulkan GLSL, compiled as it stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Plain {
    /// The stage's file.
    File,
    /// It under a define.
    Defined(&'static str),
    /// Its sizes expanded, and this define given the workgroup's side.
    Sided(&'static str),
    /// The downsampler as the hi-Z, and with the base of its half-size form.
    HiZ,
    HiZHalf,
    CasterCull { layers: bool },
    HalfDepth,
    DryScan,
}

/// How a dispatch's text is come by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Made {
    /// As shipped.
    Plain(Plain),
    /// An override of the file in its place, or, when that does not build, the file. `counted`: a lost one counts as a
    /// pass's fallback.
    Chained { plain: Plain, counted: bool },
    /// The bloom's: an override has to take the workgroup's side and, where the levels are packed, their format.
    Bloom,
    /// An override held to the renderer's blocks and records, the chain's libraries, the vanilla splice, the sizes, and a
    /// translation. `define` on top, and `wave` too on a device with wave operations. `ggx`: it takes the prefilter's
    /// level from the push block. `told`: the log says what it declares once it is built.
    Held { define: &'static str, wave: &'static str, ggx: bool, told: bool },
    /// The grass's own dispatches, its scatter and its tufts: shipped, over the grass's units.
    Scatter,
    /// A pair, `file` its fragment stage, that may declare no loose uniform. `open`: content may override either stage.
    Pair { vs: &'static str, open: bool },
}

/// One dispatch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Dispatch {
    /// What the log and the device call it.
    pub label: &'static str,
    /// The stage's file without its extension, an overridable one's resref too; empty for a text of [`stages`].
    pub file: &'static str,
    pub who: Who,
    pub made: Made,
}

/// The define that compiles the walk's wave lockstep.
pub const WAVE: &str = "CX_WALK_WAVE 1";
/// The define that gives the air's march its blocks' side (the shim's `AirScene.DustDiv`).
pub const AIR_DIV: &str = "CX_AIR_DIV 4";

impl Dispatch {
    pub const fn plain(who: Who, label: &'static str, file: &'static str, plain: Plain) -> Self {
        Self { label, file, who, made: Made::Plain(plain) }
    }

    pub const fn held(label: &'static str, file: &'static str) -> Self {
        Self::defined(label, file, "", "")
    }

    pub const fn defined(label: &'static str, file: &'static str, define: &'static str, wave: &'static str) -> Self {
        Self { label, file, who: Who::Renderer, made: Made::Held { define, wave, ggx: false, told: true } }
    }

    /// A stage of a pass that says itself what it takes: `ggx` as in [`Made::Held`].
    pub const fn untold(label: &'static str, file: &'static str, ggx: bool) -> Self {
        Self { label, file, who: Who::Renderer, made: Made::Held { define: "", wave: "", ggx, told: false } }
    }

    pub const fn chained(label: &'static str, file: &'static str, plain: Plain, counted: bool) -> Self {
        Self { label, file, who: Who::Renderer, made: Made::Chained { plain, counted } }
    }

    pub const fn pair(who: Who, label: &'static str, vs: &'static str, file: &'static str, open: bool) -> Self {
        Self { label, file, who, made: Made::Pair { vs, open } }
    }

    /// The defines it is built under at `at`, a line feed between two.
    fn defines(&self, at: At) -> String {
        let Made::Held { define, wave, .. } = self.made else { return String::new() };
        let define = if define == REC_CAP_DEFINE { format!("{define} {REC_CAP}u") } else { define.to_owned() };
        match (define.as_str(), if at.wave { wave } else { "" }) {
            (d, "") => d.into(),
            ("", w) => w.into(),
            (d, w) => format!("{d}\n{w}"),
        }
    }

    /// An override that does not compile is offered as an empty module rather than passed over.
    pub const fn offers_nothing(&self) -> bool {
        matches!(self.made, Made::Chained { .. } | Made::Bloom)
    }

    /// Losing an override counts as a pass's fallback.
    pub const fn counts(&self) -> bool {
        !matches!(self.made, Made::Chained { counted: false, .. })
    }

    /// The line that says the override did not build.
    pub fn lost(&self) -> String {
        let (who, label, file) = (self.who.name(), self.label, self.file);
        match self.made {
            Made::Chained { .. } => format!(
                "{who}: {label}'s {file} override did not build (logged above) -- building the embedded stage"
            ),
            Made::Bloom => format!(
                "{who}: the compute bloom's {file} override did not build (logged above) -- building the embedded stage"
            ),
            Made::Pair { .. } => {
                format!("{who}: {label}'s override did not build (logged above) -- falling back to the embedded stage")
            }
            _ => format!("{who}: {label}'s override did not build (logged above) -- building the embedded stage"),
        }
    }

    /// Why a pass that fills its own block alone cannot run a stage with loose uniforms.
    pub fn loose(&self, t: &GlslProgramOut) -> Option<String> {
        let first = t.loose.first().filter(|_| matches!(self.made, Made::Pair { .. }))?;
        let then = match self.who {
            Who::Motion => "the pass fills the CxMotionCam block alone",
            _ => "the pass fills the CxSsao block alone, so it stands down rather than draw with zeros",
        };
        Some(format!("declares {} loose uniforms ({} first) -- {then}", t.loose.len(), first.name))
    }
}

/// [`Made::Held`]'s define for the weather's cull, which [`REC_CAP`] finishes.
pub const REC_CAP_DEFINE: &str = "CX_WX_REC_CAP";

/// What a text is made at.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct At {
    /// The workgroup's side, for a text that takes one.
    pub side: u32,
    /// The device runs wave operations.
    pub wave: bool,
    /// The bloom's levels are packed.
    pub packed: bool,
}

/// How much of the resource chain a text may take.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum From {
    /// The override, where there is one.
    Chain,
    /// The shipped stage, over the libraries the chain holds.
    Shipped,
    /// Nothing of the chain's: what a warm-up's thread builds from.
    Embedded,
}

/// One text to build.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Text {
    /// A pair's vertex stage.
    pub vs: String,
    pub src: String,
    /// It is an override's: when it is lost, [`From::Shipped`] is next.
    pub over: bool,
    /// The author's own module, to stand in for the compile of `src` if it passes ([`super::authored`]).
    pub module: Option<Vec<u8>>,
}

/// A text, `None` when the shipped stage breaks a contract itself; and whether an override was read and stood down by the
/// stage's contract, ahead of any build.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Resolved {
    pub text: Option<Text>,
    pub stood_down: bool,
}

impl Resolved {
    fn of(src: String, over: bool) -> Self {
        Self { text: Some(Text { src, over, ..Text::default() }), stood_down: false }
    }
}

fn own(file: &str, log: &mut dyn Log) -> String {
    get(&format!("{file}.glsl"), log)
}

/// `plain` made of `src`, the stage's file or its override; `None` for a text it cannot be made of.
fn shaped(plain: Plain, src: String, at: At, sizes: &Sizes, log: &mut dyn Log) -> Option<String> {
    Some(match plain {
        Plain::File => src,
        Plain::Defined(d) => define(&src, d),
        Plain::Sided(d) => define(&tokens::expand(&src, sizes), &format!("{d} {}", at.side)),
        Plain::HiZ => define(&src, "CX_SPD_HIZ 1"),
        Plain::HiZHalf => return stages::half_base(&define(&src, "CX_SPD_HIZ 1")),
        Plain::CasterCull { layers } => stages::caster_cull(layers, log),
        Plain::HalfDepth => stages::HALF_DEPTH.into(),
        Plain::DryScan => stages::dry_scan(at.side),
    })
}

/// `d`'s text out of `from`. Game thread, but for [`From::Embedded`].
pub fn resolve(d: &Dispatch, at: At, from: From, sizes: &Sizes, chain: &mut dyn Source, log: &mut dyn Log) -> Resolved {
    match d.made {
        Made::Plain(plain) => {
            let src = if d.file.is_empty() { String::new() } else { own(d.file, log) };
            Resolved::of(shaped(plain, src, at, sizes, log).unwrap_or_default(), false)
        }
        Made::Chained { plain, .. } => {
            let over = if from == From::Chain { chain.shd(d.file).text() } else { None };
            if let Some(text) = over.and_then(|o| shaped(plain, o, at, sizes, log)) {
                return Resolved::of(text, true);
            }
            let src = own(d.file, log);
            Resolved::of(shaped(plain, src, at, sizes, log).unwrap_or_default(), false)
        }
        Made::Bloom => bloom(d, at, from, chain, log),
        Made::Held { .. } => held(d, at, from, sizes, chain, log),
        Made::Scatter => Resolved::of(tokens::expand(&own(d.file, log), sizes), false),
        Made::Pair { vs, open } => pair(d, vs, if open { from } else { From::Embedded }, chain, log),
    }
}

const BLOOM_GROUP: &str = "CX_BLOOM_GROUP";
const BLOOM_PACKED: &str = "CX_BLOOM_PACKED";

fn bloom(d: &Dispatch, at: At, from: From, chain: &mut dyn Source, log: &mut dyn Log) -> Resolved {
    let over = if from == From::Chain { chain.shd(d.file).text() } else { None };
    let why = over.as_ref().and_then(|o| {
        if !o.contains(BLOOM_GROUP) {
            Some((BLOOM_GROUP, "a group size of its own covers part of each level and leaves the rest unwritten, so"))
        } else if at.packed && !o.contains(BLOOM_PACKED) {
            let then = "the levels are packed on this device and a storage qualifier that disagrees with them stores \
                        nothing defined, so";
            Some((BLOOM_PACKED, then))
        } else {
            None
        }
    });
    if let Some((name, then)) = why {
        let (who, file) = (d.who.name(), d.file);
        log.always(&format!(
            "{who}: the compute bloom's {file} override names no {name} -- {then} the embedded stage builds"
        ));
    }
    let over = over.filter(|_| why.is_none());
    let is_over = over.is_some();
    let src = define(&over.unwrap_or_else(|| own(d.file, log)), &format!("{BLOOM_GROUP} {}", at.side));
    let src = if at.packed { define(&src, &format!("{BLOOM_PACKED} 1")) } else { src };
    Resolved { stood_down: why.is_some(), ..Resolved::of(src, is_over) }
}

/// Does `src`'s `name` record hold `floats` floats? A stage that declares none cannot disagree.
fn record_holds(src: &str, name: &str, floats: usize) -> bool {
    let Some(at) = src.find(&format!("struct {name}")) else { return true };
    let decl = &src[at..];
    let decl = &decl[..decl.find('}').unwrap_or(decl.len())];
    16 * decl.matches("mat4").count() + 4 * decl.matches("vec4").count() == floats
}

fn records_hold(src: &str) -> bool {
    ac_record_safe(src.as_bytes(), b"CxDraw", DRAW_FLOATS) && record_holds(src, "CxChart", CHART_FLOATS)
}

fn held(d: &Dispatch, at: At, from: From, sizes: &Sizes, chain: &mut dyn Source, log: &mut dyn Log) -> Resolved {
    let label = d.label;
    let own = own(d.file, log);
    let defines = d.defines(at);
    let (mut over, mut module) = (None, None);
    if from == From::Chain {
        match chain.shd(d.file) {
            // a module is for the stage as shipped: these two defines leave its contract as it was
            Lookup::Module if matches!(defines.as_str(), "" | WAVE | AIR_DIV) => module = chain.module(d.file),
            found => over = found.text(),
        }
    }
    let mut libs = |src: &str, log: &mut dyn Log| {
        if from == From::Embedded { None } else { overrides::swap(src, chain, log) }.unwrap_or_else(|| src.into())
    };
    let mut src = libs(over.as_deref().unwrap_or(&own), log);
    let mut stood_down = false;
    if over.is_some() {
        let why = if !blocks_safe(&own, &src, log) {
            Some("reads a uniform block's terms outside the block")
        } else if !records_hold(&src) {
            Some("declares a CxDraw or CxChart record older than the extender's")
        } else {
            None
        };
        if let Some(why) = why {
            log.always(&format!("AlloyRenderer: {label}'s override {why} -- building the embedded stage"));
            src = libs(&own, log);
            (over, stood_down) = (None, true);
        }
    }
    if over.is_none() && !records_hold(&src) {
        log.always(&format!("AlloyRenderer: {label}'s CxDraw or CxChart record disagrees with the extender's"));
        return Resolved { text: None, stood_down };
    }
    if !defines.is_empty() {
        src = define(&src, &defines.replace('\n', "\n#define "));
    }
    let ask = Ask { what: label, quiet: false, from_content: true, host: true };
    let src = tokens::expand(splice::splice(&src, ask, chain, log).as_ref().map_or(&src, |s| &s.text), sizes);
    Resolved { text: Some(Text { src, over: over.is_some(), module, ..Text::default() }), stood_down }
}

fn pair(d: &Dispatch, vs: &str, from: From, chain: &mut dyn Source, log: &mut dyn Log) -> Resolved {
    let mut text = Text { vs: own(vs, log), src: own(d.file, log), ..Text::default() };
    if from == From::Chain {
        let (v, f) = (Stage { resref: vs, embedded: &text.vs }, Stage { resref: d.file, embedded: &text.src });
        let p = overrides::pair(v, f, chain, d.label, false, log);
        text.over = p.vs.is_some() || p.fs.is_some();
        text.vs = p.vs.unwrap_or(text.vs);
        text.src = p.fs.unwrap_or(text.src);
    }
    if from != From::Embedded {
        // the module stands in for the fragment stage under either vertex stage
        let quiet = chain.hush(true);
        if chain.shd(d.file) == Lookup::Module {
            text.module = chain.module(d.file);
        }
        chain.hush(quiet);
    }
    Resolved { text: Some(text), stood_down: false }
}

/// `text` as Vulkan GLSL, in `cs`, or `vs` and `fs` for a pair. Any thread.
pub fn translate(d: &Dispatch, text: &Text, device: DeviceOpts) -> GlslProgramOut {
    let compute = |units: Units, tail: &[PushTailMember]| {
        glsl_translate_compute(&text.src, &units.table(), tail, tail.len() as i32 * 4, device.scalar_blocks)
    };
    match d.made {
        Made::Held { ggx, .. } => compute(Units::World, if ggx { &GGX_TAIL } else { &[] }),
        Made::Scatter => compute(Units::Grass, &[]),
        Made::Pair { .. } => {
            glsl_translate_graphics(&text.vs, &text.src, &Units::World.table(), true, &[], 0, false, device.scalar_blocks)
        }
        _ => GlslProgramOut { cs: text.src.clone(), ..GlslProgramOut::default() },
    }
}

/// The GGX prefilter's push block: the level a dispatch writes, the one term that differs along the chain.
const GGX_TAIL: [PushTailMember<'static>; 1] =
    [PushTailMember { glsl_type: "int", name: "uLevel", at: 0, fill_kind: PUSH_FILL_INT, fill_name: "int" }];
