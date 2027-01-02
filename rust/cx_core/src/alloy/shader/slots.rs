//! The full-screen and interface programs, each in a slot of the pass that draws it: what a slot's text is made of, the
//! units its samplers take, and what is tried in turn when an override does not build ([`Ladder`]). In two halves as the
//! program table is: [`resolve`] asks the resource chain and is the game thread's; [`translate`] is given plain text.

use alloc::borrow::ToOwned;
use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use super::Log;
use super::edits::define;
use super::overrides::{self, Source, Stage};
use super::program::DeviceOpts;
use super::source::get;
use super::splice::{self, Ask};
use super::tokens::{self, Sizes};
use super::units::Units;
use crate::alloy::core::renderer_contract::ac_slot_safe;
use crate::graphics::vk::glsl::lexer::glsl_scan_opaques;
use crate::graphics::vk::glsl::translator::PushTailMember;
use crate::graphics::vk::glsl::types::{BIND_SAMPLED, PUSH_FILL_FLOAT, PUSH_FILL_INT};
use crate::graphics::vk::glsl::{GlslProgramOut, glsl_translate_graphics};

/// The full-screen triangle's vertex stage: the shipped one, and the one content may override.
const FULLSCREEN: &str = "cx_fullscreen_v";
const POST_VS: &str = "cx_post_vs";
const SHARPEN: &str = "cx_sharpen_fs";
const VIBRANCE: &str = "cx_vibrance_fs";

/// How a slot's text is come by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Made {
    /// As shipped, under a define when it has one.
    Shipped(&'static str),
    /// The chain's fragment stage over the chain's full-screen vertex stage. The first name is what the log calls the
    /// pair, the second what it says when the override is lost.
    Pair(&'static str, Lost),
    /// A stage of the post stack: a pair held to display space and to reading `uSrc`.
    Stage,
    /// The post stack's sharpen and vibrance in one, for a module that overrides neither.
    Fused,
    /// The shipped stages with the chain's libraries in them, back to the shipped libraries.
    Interface,
}

/// Who says that an override did not build.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lost {
    /// `PostChainVk`, by this name.
    Chain(&'static str),
    Smaa,
}

/// One slot's program.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Slot {
    pub label: &'static str,
    /// The two stages' files, without their extension; an overridable one's resref too.
    pub vs: &'static str,
    pub fs: &'static str,
    pub made: Made,
    /// The SMAA preset the text is made at, in place of the one the sizes hold.
    pub preset: Option<i32>,
    /// It takes the resolve's terms from the push block.
    pub tail: bool,
}

impl Slot {
    pub const fn shipped(label: &'static str, fs: &'static str) -> Self {
        Self::of(label, FULLSCREEN, fs, Made::Shipped(""))
    }

    pub const fn of(label: &'static str, vs: &'static str, fs: &'static str, made: Made) -> Self {
        Self { label, vs, fs, made, preset: None, tail: false }
    }

    pub const fn chain(label: &'static str, what: &'static str, fs: &'static str, named: &'static str) -> Self {
        Self::of(label, POST_VS, fs, Made::Pair(what, Lost::Chain(named)))
    }

    pub const fn stage(name: &'static str, fs: &'static str) -> Self {
        Self::of(name, POST_VS, fs, Made::Stage)
    }

    pub const fn smaa(edge: bool, preset: i32) -> Self {
        let (label, fs) = if edge { ("SMAA edges", "cx_smaaedge_fs") } else { ("SMAA weights", "cx_smaawgt_fs") };
        Self { preset: Some(preset), ..Self::of(label, POST_VS, fs, Made::Pair(label, Lost::Smaa)) }
    }

    pub const FUSED: Self = Self::of("sharpen+vibrance", FULLSCREEN, SHARPEN, Made::Fused);

    /// What the log and the device call it.
    pub fn name(&self) -> String {
        match self.made {
            Made::Interface => self.label.into(),
            Made::Stage | Made::Fused => format!("post stack {}", self.label),
            _ => format!("post {}", self.label),
        }
    }

    /// What a lost override is counted under.
    pub fn note(&self) -> String {
        match self.made {
            Made::Interface | Made::Pair(_, Lost::Smaa) => self.label.into(),
            _ => format!("post {}", self.label),
        }
    }

    /// The line that says the override did not build.
    pub fn lost(&self) -> String {
        let l = self.label;
        match self.made {
            Made::Pair(_, Lost::Chain(named)) => {
                format!("PostChainVk: {named}'s override did not build (logged above) -- building the embedded stage")
            }
            Made::Pair(_, Lost::Smaa) => {
                format!("SmaaStage: {l}'s override did not build (logged above) -- falling back to the embedded stage")
            }
            Made::Stage | Made::Shipped(_) | Made::Fused => {
                format!("PostStack: the {l} override did not build on Vulkan (logged above) -- building the embedded stage")
            }
            Made::Interface => {
                format!("GuiPassVk: {l}'s shader override did not build (logged above) -- falling back to the embedded stage")
            }
        }
    }

    /// The slot's sizes under `sizes`.
    pub fn sizes(&self, sizes: &Sizes) -> Sizes {
        Sizes { aa: self.preset.unwrap_or(sizes.aa), ..*sizes }
    }
}

/// One text to offer the slot.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rung {
    pub vs: String,
    pub fs: String,
    /// There is no other text after it, so a refusal is for good.
    pub last: bool,
}

/// What a slot is offered, in turn until it takes one.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Ladder {
    pub rungs: Vec<Rung>,
    /// An override was read and stood down by the stage's own contract, ahead of any build.
    pub refused: bool,
}

/// The post stack's hosted stage, whose shipped text is made by the shim out of a content chain.
#[derive(Clone, Copy, Debug)]
pub struct Hosted<'a> {
    pub fs: &'a str,
    /// The images of the native stage it is built from, which its samplers may name; `None` without one, and then a
    /// refusal is for good.
    pub images: Option<&'a [StageImage<'a>]>,
}

/// The texts of `slot`, in the order they are tried. Empty for a slot that sits out this module: a fused stage one half of
/// which is overridden, or a hosted chain that breaks the stage's contract. Game thread.
pub fn resolve(slot: &Slot, hosted: Option<Hosted>, sizes: &Sizes, chain: &mut dyn Source, log: &mut dyn Log) -> Ladder {
    let one = |vs, fs| Ladder { rungs: vec![Rung { vs, fs, last: true }], refused: false };
    match slot.made {
        Made::Shipped(_) => {
            let (vs, fs) = shipped(slot, log);
            one(vs, fs)
        }
        Made::Fused => {
            let quiet = chain.hush(true);
            let stock = [SHARPEN, VIBRANCE, POST_VS].iter().all(|r| chain.shd(r).text().is_none());
            chain.hush(quiet);
            if !stock {
                return Ladder::default();
            }
            let (vs, fs) = shipped(slot, log);
            one(vs, fs)
        }
        Made::Pair(what, _) => {
            let own = shipped(slot, log);
            let (vs, fs, stock) = pair(slot, &own, chain, what, log);
            two(vs, fs, stock, own, true)
        }
        Made::Stage => stage(slot, hosted, chain, log),
        Made::Interface => {
            let live = interface(slot, false, sizes, chain, log);
            let own = interface(slot, true, sizes, chain, log);
            let stock = live == own;
            two(live.0, live.1, stock, own, true)
        }
    }
}

fn two(vs: String, fs: String, stock: bool, own: (String, String), last: bool) -> Ladder {
    let mut rungs = vec![Rung { vs, fs, last: stock && last }];
    if !stock {
        rungs.push(Rung { vs: own.0, fs: own.1, last });
    }
    Ladder { rungs, refused: false }
}

/// The slot's two stages as shipped, their sizes unexpanded.
pub fn shipped(slot: &Slot, log: &mut dyn Log) -> (String, String) {
    let mut own = |f: &str| get(&format!("{f}.glsl"), log);
    let (vs, fs) = (own(slot.vs), own(slot.fs));
    match slot.made {
        Made::Fused => (vs, fused(&mut own)),
        Made::Shipped(d) if !d.is_empty() => (vs, define(&fs, d)),
        _ => (vs, fs),
    }
}

/// The two bodies in one stage, sharpening first.
fn fused(own: &mut dyn FnMut(&str) -> String) -> String {
    let mut body = |file: &str, name: &str| own(file).replace("vec4 CxStage(", &format!("vec4 {name}("));
    let (sharp, vib) = (body("cx_sharpen_f", "CxSharpStage"), body("cx_vibrance_f", "CxVibStage"));
    let (head, main) = (own("cx_poststg_head"), own("cx_poststg_main"));
    format!("{head}\n{sharp}\n{vib}\nvec4 CxStage(vec4 c) {{ return CxVibStage(CxSharpStage(c)); }}\n{main}")
}

/// The pair once the chain has had its say, and whether it is the shipped one.
fn pair(slot: &Slot, own: &(String, String), chain: &mut dyn Source, what: &str, log: &mut dyn Log) -> (String, String, bool) {
    let (v, f) = (Stage { resref: slot.vs, embedded: &own.0 }, Stage { resref: slot.fs, embedded: &own.1 });
    let p = overrides::pair(v, f, chain, what, false, log);
    let stock = p.vs.is_none() && p.fs.is_none();
    (p.vs.unwrap_or_else(|| own.0.clone()), p.fs.unwrap_or_else(|| own.1.clone()), stock)
}

/// Display space in and out, over the stage before it.
fn stage_safe(fs: &str) -> bool {
    !fs.contains("CxLinear") && !fs.contains("CxEncode") && ac_slot_safe(fs.as_bytes(), &[b"uSrc"])
}

fn stage(slot: &Slot, hosted: Option<Hosted>, chain: &mut dyn Source, log: &mut dyn Log) -> Ladder {
    let mut own = shipped(slot, log);
    if let Some(h) = hosted {
        own.1 = h.fs.to_owned();
    }
    // while a native stage stands a refusal is not final: the chain is built again without it
    let last = hosted.is_none_or(|h| h.images.is_none());
    let name = slot.label;
    let (vs, fs, stock) = pair(slot, &own, chain, &format!("PostStack {name}"), log);
    if stage_safe(&fs) {
        return two(vs, fs, stock, own, last);
    }
    log.info(&format!(
        "PostStack: the {name} override is refused on Vulkan too -- it converts colour space or dropped uSrc"
    ));
    if hosted.is_some() && (stock || !stage_safe(&own.1)) {
        return Ladder { rungs: Vec::new(), refused: true };
    }
    Ladder { rungs: vec![Rung { vs: own.0, fs: own.1, last }], refused: true }
}

/// The interface's two stages as they are compiled: the chain's libraries unless `embedded`, the vanilla splice, the sizes.
fn interface(slot: &Slot, embedded: bool, sizes: &Sizes, chain: &mut dyn Source, log: &mut dyn Log) -> (String, String) {
    (interface_text(slot.vs, embedded, sizes, chain, log), interface_text(slot.fs, embedded, sizes, chain, log))
}

/// Interface file `file` as [`interface`] gives a slot's.
pub fn interface_text(file: &str, embedded: bool, sizes: &Sizes, chain: &mut dyn Source, log: &mut dyn Log) -> String {
    let what = format!("GuiPassVk {file}.glsl");
    let own = get(&format!("{file}.glsl"), log);
    let swapped = if embedded { None } else { overrides::lib(&own, chain, &what, false, log) };
    let text = swapped.unwrap_or(own);
    let ask = Ask { what: &what, quiet: false, from_content: true, host: true };
    let spliced = splice::splice(&text, ask, chain, log);
    tokens::expand(spliced.as_ref().map_or(&text, |s| &s.text), sizes)
}

/// How far in front of the frontmost layer a model view's solid part starts, as its weighted passes cut it.
const FRONT_CUT: &str = "0.5";

/// An interface fragment stage as a model view's front-distance (`front`) or accumulation pass: its body under another name,
/// with the pass's own `main` after it. `None` for a stage with no such body.
pub fn weighted(fs: &str, front: bool, sizes: &Sizes, chain: &mut dyn Source, log: &mut dyn Log) -> Option<String> {
    const MAIN: &str = "void main()";
    let at = fs.rfind(MAIN).filter(|_| fs.contains("out vec4 frag;"))?;
    let body = format!("{}void CxModelShade(){}", &fs[..at], &fs[at + MAIN.len()..])
        .replace("out vec4 frag;", "layout(location = 0) out vec4 frag;");
    let mut tail = interface_text(if front { "cx_mvfront" } else { "cx_mvoit" }, false, sizes, chain, log);
    if front {
        tail = tail.replace("CX_MODEL_FRONT_CUT", FRONT_CUT);
    }
    Some(format!("{body}\n{tail}"))
}

/// An interface fragment stage a model view's weighted passes can be made from: it writes `frag` from the interface's record.
pub fn is_model(fs: &str) -> bool {
    fs.contains("out vec4 frag;") && fs.contains("uGui[")
}

/// The first unit a content stage's own unbound sampler takes: past every unit the renderer names.
const CONTENT_UNIT_BASE: u32 = 40;

/// The samplers `fs` declares without a binding, in order: the names the host owes a unit.
fn unbound(fs: &str) -> Vec<&str> {
    glsl_scan_opaques(fs.as_bytes())
        .iter()
        .filter(|o| o.has_binding == 0 && o.bind_kind == BIND_SAMPLED)
        .filter_map(|o| fs.get(o.name_start as usize..(o.name_start + o.name_len) as usize))
        .collect()
}

/// The post programs' units, plus one of its own for every sampler `fs` declares without a binding and the table does not
/// name: a content chain's.
pub fn units_for(fs: &str) -> BTreeMap<String, u32> {
    let mut units = Units::Post.table();
    let mut next = CONTENT_UNIT_BASE;
    for name in unbound(fs) {
        if !units.contains_key(name) {
            units.insert(name.into(), next);
            next += 1;
        }
    }
    units
}

/// Two samplers `fs` declares that the post table puts on one unit, as "uA and uB on unit n". Two on one unit read whichever
/// image binds last.
pub fn shared_unit(fs: &str) -> Option<String> {
    let units = Units::Post.table();
    let mut seen: BTreeMap<u32, &str> = BTreeMap::new();
    for name in unbound(fs) {
        let Some(&u) = units.get(name) else { continue };
        if let Some(other) = seen.insert(u, name).filter(|&o| o != name) {
            return Some(format!("{other} and {name} on unit {u}"));
        }
    }
    None
}

/// An image a native stage declares.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StageImage<'a> {
    pub name: &'a str,
    /// Last frame's half is kept, and read as `<name>_prev`.
    pub history: bool,
    pub volume: bool,
}

/// The first sampled unit of the stage images (the shim's `TextureSlots.ResourceBase`), and the end of the sampled range.
pub const STAGE_UNIT_BASE: u32 = 36;
const STAGE_UNIT_END: u32 = 48;

/// `units` with a binding of its own for every one of `images` that `text` declares: a sampler from [`STAGE_UNIT_BASE`], past
/// the units `text` itself names (a stage hosted in the lit one shares them with the snow's), an image below `storage`. Images go first, so a name a pass writes keeps its image unit though a library's preprocessed-out
/// sampler declares it earlier. `Err` says why a declaration cannot be met.
pub fn stage_units(
    mut units: BTreeMap<String, u32>,
    text: &str,
    images: &[StageImage],
    storage: u32,
) -> Result<BTreeMap<String, u32>, String> {
    let opaques = glsl_scan_opaques(text.as_bytes());
    let at = |start: u32, len: u32| text.get(start as usize..(start + len) as usize).unwrap_or("");
    let mut taken: Vec<&str> = Vec::new();
    let claimed = |unit: u32| opaques.iter().any(|o| o.has_binding != 0 && o.binding == unit && !at(o.type_start, o.type_len).starts_with("image"));
    let room = (STAGE_UNIT_BASE..STAGE_UNIT_END).filter(|&u| !claimed(u)).count();
    let (mut tex, mut img) = (STAGE_UNIT_BASE, 0);
    for storing in [true, false] {
        for o in &opaques {
            let (ty, name) = (at(o.type_start, o.type_len), at(o.name_start, o.name_len));
            if ty.starts_with("image") != storing || !matches!(ty, "sampler2D" | "sampler3D" | "image2D" | "image3D") {
                continue;
            }
            let named = |i: &&StageImage| i.name == name || name.strip_suffix("_prev") == Some(i.name);
            let Some(im) = images.iter().find(named) else { continue };
            if taken.contains(&name) {
                continue;
            }
            taken.push(name);
            if im.name != name && !im.history {
                return Err(format!("the program reads `{name}`, but `{}` is not declared `history`", im.name));
            }
            let volume = ty.ends_with("3D");
            if volume != im.volume {
                let (a, b) = (if volume { "3D" } else { "2D" }, if im.volume { "3d" } else { "2d" });
                return Err(format!("`{name}` is declared {a} but its cx_image is {b}"));
            }
            while !storing && claimed(tex) {
                tex += 1;
            }
            let next = if storing { &mut img } else { &mut tex };
            if storing && *next >= storage {
                return Err(format!("more than {storage} image units are needed"));
            }
            if !storing && *next >= STAGE_UNIT_END {
                return Err(format!("more than {room} stage samplers are needed on Vulkan"));
            }
            units.insert(name.into(), *next);
            *next += 1;
        }
    }
    Ok(units)
}

/// The image units a draw's stage may write.
pub const DRAW_STORAGE: u32 = 6;

/// The resolve's own push members, in the order of the struct that fills them.
const RESOLVE_TAIL: [(&str, u8); 15] = [
    ("uSkyRaw", PUSH_FILL_INT),
    ("uSkyBare", PUSH_FILL_INT),
    ("uSkyCover", PUSH_FILL_INT),
    ("uSkyFogged", PUSH_FILL_INT),
    ("uStrength", PUSH_FILL_FLOAT),
    ("uMode", PUSH_FILL_INT),
    ("uKnee", PUSH_FILL_FLOAT),
    ("uExposure", PUSH_FILL_FLOAT),
    ("uAcesMix", PUSH_FILL_FLOAT),
    ("uDither", PUSH_FILL_FLOAT),
    ("uViz", PUSH_FILL_INT),
    ("uOverlayOn", PUSH_FILL_INT),
    ("uGlowOn", PUSH_FILL_INT),
    ("uGamma", PUSH_FILL_FLOAT),
    ("uVibrance", PUSH_FILL_FLOAT),
];

/// The bytes the resolve's push members take.
pub const RESOLVE_TAIL_BYTES: usize = RESOLVE_TAIL.len() * 4;

fn resolve_tail() -> Vec<PushTailMember<'static>> {
    let member = |(i, &(name, fill_kind)): (usize, &(&'static str, u8))| {
        let ty = if fill_kind == PUSH_FILL_INT { "int" } else { "float" };
        PushTailMember { glsl_type: ty, name, at: i as i32 * 4, fill_kind, fill_name: ty }
    };
    RESOLVE_TAIL.iter().enumerate().map(member).collect()
}

/// One of `slot`'s texts as Vulkan GLSL, drawn with GL's own depth, over `images` when it is built from a native stage. `Err`
/// when the units its samplers need cannot be given. Any thread.
pub fn translate(
    slot: &Slot,
    rung: &Rung,
    images: &[StageImage],
    sizes: &Sizes,
    device: DeviceOpts,
    log: &mut dyn Log,
) -> Result<GlslProgramOut, String> {
    if slot.made == Made::Interface {
        // the coverage seed has the one sampler any of them leaves unbound
        let units = if slot.fs == COVER_SEED { [(String::from("uDepth"), 0)].into() } else { BTreeMap::new() };
        return Ok(plain(&rung.vs, &rung.fs, &units, device));
    }
    let sizes = slot.sizes(sizes);
    let (vs, fs) = (tokens::expand(&rung.vs, &sizes), tokens::expand(&rung.fs, &sizes));
    if let Some(clash) = shared_unit(&fs) {
        log.always(&format!("PostChainVk: {} puts {clash} -- BOTH read whichever image binds last", slot.name()));
    }
    let units = stage_units(units_for(&fs), &fs, images, DRAW_STORAGE)?;
    let (tail, bytes) = if slot.tail { (resolve_tail(), RESOLVE_TAIL_BYTES as i32) } else { (Vec::new(), 0) };
    Ok(glsl_translate_graphics(&vs, &fs, &units, true, &tail, bytes, false, device.scalar_blocks))
}

/// The fragment stage that seeds a coverage layer's depth.
pub const COVER_SEED: &str = "cx_a2cseed_f";

/// A pair under GL's own depth with nothing of the renderer's added to it.
pub fn plain(vs: &str, fs: &str, units: &BTreeMap<String, u32>, device: DeviceOpts) -> GlslProgramOut {
    glsl_translate_graphics(vs, fs, units, true, &[], 0, false, device.scalar_blocks)
}
